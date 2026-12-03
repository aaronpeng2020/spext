//! 联想补全接到真实的输入框上（M3 工作包 2，设计见 docs/m3.md「工作包 2」）：和平台无关的部分。
//!
//! - [`keys`]：按键模型、接受键、拦截回调里「吞还是放」的决定（[`keys::Gate`]，只有几个原子量）；
//! - [`control`]：状态机（打字 → 停顿 → 读上下文 → 请求 → 显示 → 接受 / 按词接受 / 吃前缀 / 丢弃 / Esc）；
//! - [`policy`]：哪些应用、哪些输入框、什么时候不工作；输入法组字的推断；
//! - [`geometry`]：光标位置的几级退路、灰字窗口的位置；
//! - [`insert`]：写入方式的选择、写入后的校验；
//! - [`runner`]：工作线程，把上面串起来。
//!
//! 平台只实现四个 trait：[`ContextReader`]（读输入框）、[`GhostView`]（画灰字）、[`KeyInterceptor`]
//! （拦截按键）、[`TextWriter`]（写入）。续写引擎经 [`Completer`] 接进来，这里不知道 Tauri。

pub mod control;
pub mod geometry;
pub mod insert;
pub mod keys;
pub mod policy;
pub mod runner;

pub use geometry::{Caret, CaretSource, Rect};
pub use insert::{InsertMethod, Verify};
pub use keys::{Binding, Decision, Gate, Key, KeyEvent, Mods};
pub use policy::{InputSource, Skip};

use super::HideReason;

/// 一个应用。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AppInfo {
    /// 标识：macOS 是 bundle id，Windows 是可执行文件名
    pub id: String,
    /// 给人看的名字
    pub name: String,
    pub pid: i64,
}

/// 焦点元素是什么。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FieldKind {
    /// 文字输入框
    Text,
    /// 密码框（文字不读）
    Password,
    /// 别的（按钮、列表……）
    #[default]
    Other,
}

/// 一次读到的输入框。
#[derive(Debug, Clone, Default)]
pub struct Field {
    pub app: AppInfo,
    /// 同一个输入框两次读到的值相同（macOS：元素的 CFHash）
    pub field_id: u64,
    pub kind: FieldKind,
    /// 原始的角色（诊断用，例如 `AXTextArea/`）
    pub role: String,
    /// 光标前的文字（可能只是末尾一段）
    pub before: String,
    /// 光标后到这一行结束的文字
    pub after_line: String,
    /// 选中了几个字
    pub selection_len: usize,
    pub caret: Option<Caret>,
    /// 输入框报的组字状态：`Some(true)` 正在组字，`Some(false)` 没有，`None` 输入框不报
    pub marked: Option<bool>,
    /// 读到的字号（点）
    pub font_size: Option<f64>,
    /// 读这一次花了多少毫秒
    pub read_ms: f64,
}

/// 交给续写引擎的请求。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Request {
    pub before: String,
    pub after: Option<String>,
    pub app: Option<String>,
}

/// 引擎给的联想。
#[derive(Debug, Clone, PartialEq)]
pub struct Offer {
    pub text: String,
    /// 按词接受的切分，首尾相接就是 `text`
    pub words: Vec<String>,
    pub confidence: f32,
}

/// 引擎的回答。
#[derive(Debug, Clone, PartialEq)]
pub struct Proposal {
    pub result: Result<Offer, HideReason>,
    /// 从调用到返回
    pub total_ms: f64,
    /// 请求发出到第一个片段
    pub first_piece_ms: Option<f64>,
}

/// 要画的灰字。
#[derive(Debug, Clone, PartialEq)]
pub struct Ghost {
    pub text: String,
    pub caret: Caret,
    /// 字号（点），已经按读到的或估的定好
    pub font_size: f64,
}

/// 读输入框。实现要自己限时（macOS 的辅助功能调用设了 0.25 秒超时），读不到就返回 `Err`。
pub trait ContextReader: Send {
    /// 前台应用。拿不到返回 `None`。
    fn focused_app(&mut self) -> Option<AppInfo>;
    /// 焦点输入框（`focused_app` 通过检查之后才调）。密码框只报 `FieldKind::Password`，不读文字。
    /// `max_before` 是光标前最多读多少个字。
    fn read_field(&mut self, max_before: usize) -> Result<Field, Skip>;
    /// 当前输入源（macOS 的 TIS 要在主线程读，实现自己派发）。
    fn input_source(&mut self) -> InputSource;
    /// 有应用开了安全输入。
    fn secure_input(&mut self) -> bool;
    /// 设置变了（macOS：Chrome / Electron 的辅助功能开关）。
    fn configure(&mut self, _cfg: &control::Config) {}
    /// 停止时：撤销对别的应用做过的改动（macOS：把设过的 Chrome 改回去）。
    fn shutdown(&mut self) {}
}

/// 画灰字。实现要不抢焦点、鼠标穿透，并且自己处理线程（macOS 的 AppKit 只能在主线程）。
pub trait GhostView: Send {
    fn show(&mut self, ghost: &Ghost);
    fn hide(&mut self);
}

/// 拦截按键。实现在自己的线程上跑系统的拦截，每个按键调 [`KeySink`] 的方法，按它的返回值吞或放。
pub trait KeyInterceptor: Send {
    /// 开始拦截。失败（没权限等）返回说明。
    fn start(&mut self, sink: runner::KeySink) -> Result<(), String>;
    /// 停止并拆掉拦截（可以重复调用）。
    fn stop(&mut self);
    /// 运行中每隔几秒调一次（和权限检查一起）：确认拦截还在，不在就重装。
    /// Windows 的低级钩子回调超时会被系统静默摘掉，要靠这里发现；macOS 系统会通知，不用做什么。
    fn maintain(&mut self) {}
}

/// 写入焦点输入框。
pub trait TextWriter: Send {
    fn insert(&mut self, text: &str, method: InsertMethod) -> Result<(), String>;
    /// 删掉光标前 `chars` 个字（只用来撤回被吞了一截的写入）。
    fn delete_backward(&mut self, chars: usize) -> Result<(), String>;
    /// 补发一个按键（被拦截吞掉、但这时已经没有联想可接受时，把用户的键还给应用）。
    fn press(&mut self, key: Binding) -> Result<(), String>;
}

/// 续写引擎（`src-tauri` 里是工作包 1 的 `prewarm` / `suggest` / `cancel` / `accepted`）。
pub trait Completer: Send + Sync {
    /// 不阻塞：后台把前文算进缓存。
    fn prewarm(&self, req: &Request);
    /// 阻塞几十毫秒（在请求线程里调）。
    fn suggest(&self, req: &Request) -> Proposal;
    /// 取消进行中的 `suggest`（它立刻返回 `Cancelled`）。
    fn cancel(&self);
    /// 用户接受了（整段或一个词）。
    fn accepted(&self, req: &Request, text: &str);
}
