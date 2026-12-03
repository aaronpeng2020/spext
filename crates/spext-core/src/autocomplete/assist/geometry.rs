//! 光标位置和灰字窗口的位置。
//!
//! 坐标系约定：本模块的「屏幕坐标」一律是**左上原点、y 向下、单位是点**（macOS 辅助功能接口、
//! Windows 的屏幕坐标都是这样；macOS 原点在主屏左上角）。macOS 画窗口用的 AppKit 坐标（左下原点、
//! y 向上）由 [`to_bottom_left`] 换算。多显示器、不同缩放都按点算，不用管像素。

/// 屏幕上的矩形（左上原点、y 向下）。
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    pub fn new(x: f64, y: f64, w: f64, h: f64) -> Self {
        Self { x, y, w, h }
    }

    fn finite(&self) -> bool {
        self.x.is_finite() && self.y.is_finite() && self.w.is_finite() && self.h.is_finite()
    }

    pub fn contains_point(&self, x: f64, y: f64) -> bool {
        x >= self.x && x <= self.x + self.w && y >= self.y && y <= self.y + self.h
    }

    /// 向四周放宽 `m` 点。
    pub fn inflate(&self, m: f64) -> Rect {
        Rect::new(self.x - m, self.y - m, self.w + 2.0 * m, self.h + 2.0 * m)
    }
}

/// 光标位置是怎么拿到的。
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CaretSource {
    /// 长度 0 的范围直接给了矩形（精确）
    Exact,
    /// 光标前一个字的右边缘（推导）
    PrevChar,
    /// 光标后一个字的左边缘（推导，光标在开头时）
    NextChar,
    /// 只有输入框的位置（估计，不画内联灰字）
    Estimated,
}

impl CaretSource {
    /// 位置可信到可以把灰字画在光标后面。
    pub fn inline(self) -> bool {
        self != CaretSource::Estimated
    }

    pub fn code(self) -> &'static str {
        match self {
            Self::Exact => "exact",
            Self::PrevChar => "prev_char",
            Self::NextChar => "next_char",
            Self::Estimated => "estimated",
        }
    }
}

/// 光标：一条宽度 0 的竖线。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Caret {
    pub rect: Rect,
    pub source: CaretSource,
}

/// 有的应用对长度 0 的范围返回 (0,0,0,0) 或高度为 0 的矩形。
pub fn usable(r: &Rect) -> bool {
    r.finite() && r.h > 1.0 && r.h < 400.0 && r.w >= 0.0 && !(r.x == 0.0 && r.y == 0.0)
}

/// 精确矩形和推导矩形差太多时不信精确的（TabType 的经验：有的应用对长度 0 的范围给的是行首或别处）。
const MAX_DISAGREEMENT: f64 = 24.0;
/// 光标落在输入框外超过这么多点就不信（TabType 的经验）。
const OUTSIDE_FIELD: f64 = 20.0;

/// 依次尝试：长度 0 的范围 → 前一个字的右边缘 → 后一个字的左边缘 → 输入框左下角。
pub fn pick_caret(
    zero: Option<Rect>,
    prev: Option<Rect>,
    next: Option<Rect>,
    field: Option<Rect>,
) -> Option<Caret> {
    let field_ok = field.filter(|f| f.finite() && f.w > 0.0 && f.h > 0.0);
    let inside = |r: &Rect| match field_ok {
        Some(f) => f
            .inflate(OUTSIDE_FIELD)
            .contains_point(r.x, r.y + r.h / 2.0),
        None => true,
    };
    let prev_edge = prev
        .filter(usable)
        .map(|r| Rect {
            x: r.x + r.w,
            w: 0.0,
            ..r
        })
        .filter(inside);
    if let Some(r) = zero.filter(usable).filter(inside) {
        let agrees = prev_edge.is_none_or(|p| {
            (p.x - r.x).abs() <= MAX_DISAGREEMENT && (p.y - r.y).abs() <= MAX_DISAGREEMENT
        });
        if agrees {
            return Some(Caret {
                rect: Rect { w: 0.0, ..r },
                source: CaretSource::Exact,
            });
        }
    }
    if let Some(r) = prev_edge {
        return Some(Caret {
            rect: r,
            source: CaretSource::PrevChar,
        });
    }
    if let Some(r) = next.filter(usable).filter(inside) {
        return Some(Caret {
            rect: Rect { w: 0.0, ..r },
            source: CaretSource::NextChar,
        });
    }
    let f = field_ok?;
    // 估计：单行框取框内左侧、一行高；多行框取左下角
    let line = f.h.clamp(12.0, 22.0);
    Some(Caret {
        rect: Rect::new(f.x + 4.0, f.y + f.h - line, 0.0, line),
        source: CaretSource::Estimated,
    })
}

/// 灰字字号：读得到输入框的字号就用（夹在 9～48），读不到按光标高度估（× 0.78，夹在 11～28）。
pub fn font_size(read: Option<f64>, caret_h: f64) -> f64 {
    match read.filter(|s| s.is_finite() && *s > 0.0) {
        Some(s) => s.clamp(9.0, 48.0),
        None => (caret_h * 0.78).clamp(11.0, 28.0),
    }
}

/// 灰字窗口左上角（屏幕坐标）。内联时紧贴光标右边、竖直居中对齐光标；估计位置时放在光标那一行的下面。
/// 然后夹进光标所在的屏幕（`screens` 是各屏幕的可见区域；找不到就不夹）。
pub fn ghost_origin(caret: &Caret, size: (f64, f64), screens: &[Rect]) -> (f64, f64) {
    let (w, h) = size;
    let r = caret.rect;
    let (mut x, mut y) = if caret.source.inline() {
        (r.x + 1.0, r.y + r.h / 2.0 - h / 2.0)
    } else {
        (r.x, r.y + r.h + 2.0)
    };
    let screen = screens
        .iter()
        .find(|s| s.contains_point(r.x, r.y + r.h / 2.0))
        .or_else(|| {
            // 光标在两块屏幕的缝上或外面：挑离它最近的
            screens.iter().min_by(|a, b| {
                dist(a, r.x, r.y)
                    .partial_cmp(&dist(b, r.x, r.y))
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
        });
    if let Some(s) = screen {
        x = x.min(s.x + s.w - w).max(s.x);
        y = y.min(s.y + s.h - h).max(s.y);
    }
    (x, y)
}

fn dist(r: &Rect, x: f64, y: f64) -> f64 {
    let dx = (r.x - x).max(0.0).max(x - (r.x + r.w));
    let dy = (r.y - y).max(0.0).max(y - (r.y + r.h));
    dx * dx + dy * dy
}

/// 屏幕坐标（左上原点）的一点 → macOS AppKit 坐标（主屏左下原点、y 向上）。`top` 是窗口顶边，
/// 返回窗口左下角。`primary_h` 是主屏高度。
pub fn to_bottom_left(x: f64, top: f64, height: f64, primary_h: f64) -> (f64, f64) {
    (x, primary_h - top - height)
}

/// AppKit 坐标的矩形（左下原点）→ 屏幕坐标（左上原点）。macOS 用来换算 `NSScreen` 的可见区域。
pub fn from_bottom_left(r: Rect, primary_h: f64) -> Rect {
    Rect::new(r.x, primary_h - r.y - r.h, r.w, r.h)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caret_fallbacks() {
        let prev = Rect::new(100.0, 200.0, 14.0, 18.0);
        let c = pick_caret(Some(Rect::default()), Some(prev), None, None).unwrap();
        assert_eq!(c.source, CaretSource::PrevChar);
        assert_eq!(c.rect.x, 114.0);
        assert_eq!(c.rect.w, 0.0);

        let zero = Rect::new(114.0, 200.0, 0.0, 18.0);
        let c = pick_caret(Some(zero), Some(prev), None, None).unwrap();
        assert_eq!(c.source, CaretSource::Exact);

        let next = Rect::new(10.0, 50.0, 9.0, 16.0);
        let c = pick_caret(None, None, Some(next), None).unwrap();
        assert_eq!((c.source, c.rect.x), (CaretSource::NextChar, 10.0));

        let field = Rect::new(10.0, 20.0, 300.0, 30.0);
        let c = pick_caret(None, None, None, Some(field)).unwrap();
        assert_eq!(c.source, CaretSource::Estimated);
        assert!(!c.source.inline());
        assert_eq!(c.rect.y + c.rect.h, 50.0);

        assert!(pick_caret(None, None, None, None).is_none());
        assert!(pick_caret(None, None, None, Some(Rect::default())).is_none());
    }

    #[test]
    fn distrusts_exact_rect_far_from_previous_char() {
        // 长度 0 的范围给了行首（x=10），前一个字在 x=300：信前一个字
        let zero = Rect::new(10.0, 200.0, 0.0, 18.0);
        let prev = Rect::new(286.0, 200.0, 14.0, 18.0);
        let c = pick_caret(Some(zero), Some(prev), None, None).unwrap();
        assert_eq!(c.source, CaretSource::PrevChar);
        assert_eq!(c.rect.x, 300.0);
    }

    #[test]
    fn drops_carets_outside_the_field() {
        let field = Rect::new(100.0, 100.0, 200.0, 30.0);
        let far = Rect::new(900.0, 900.0, 0.0, 18.0);
        let c = pick_caret(Some(far), None, None, Some(field)).unwrap();
        assert_eq!(c.source, CaretSource::Estimated);
        // 框外 20 点以内的算数
        let near = Rect::new(310.0, 105.0, 0.0, 18.0);
        assert_eq!(
            pick_caret(Some(near), None, None, Some(field))
                .unwrap()
                .source,
            CaretSource::Exact
        );
    }

    #[test]
    fn rejects_garbage_rects() {
        assert!(!usable(&Rect::new(f64::NAN, 1.0, 0.0, 10.0)));
        assert!(!usable(&Rect::new(5.0, 5.0, 0.0, 0.5)));
        assert!(!usable(&Rect::new(5.0, 5.0, 0.0, 1000.0)));
        assert!(!usable(&Rect::new(0.0, 0.0, 0.0, 18.0)));
        assert!(usable(&Rect::new(-1200.0, 300.0, 0.0, 18.0)));
    }

    #[test]
    fn font_sizes() {
        assert_eq!(font_size(Some(13.0), 40.0), 13.0);
        assert_eq!(font_size(Some(200.0), 10.0), 48.0);
        assert!((font_size(None, 20.0) - 15.6).abs() < 1e-9);
        assert_eq!(font_size(None, 4.0), 11.0);
        assert_eq!(font_size(Some(f64::NAN), 100.0), 28.0);
    }

    #[test]
    fn ghost_follows_caret_and_stays_on_its_screen() {
        let main = Rect::new(0.0, 0.0, 1440.0, 900.0);
        // 左边一块副屏（坐标是负的）
        let left = Rect::new(-1920.0, -180.0, 1920.0, 1080.0);
        let screens = [main, left];
        let caret = Caret {
            rect: Rect::new(100.0, 200.0, 0.0, 20.0),
            source: CaretSource::Exact,
        };
        assert_eq!(ghost_origin(&caret, (80.0, 24.0), &screens), (101.0, 198.0));
        // 靠近右边缘：往左挪进屏幕
        let edge = Caret {
            rect: Rect::new(1430.0, 200.0, 0.0, 20.0),
            ..caret
        };
        assert_eq!(ghost_origin(&edge, (80.0, 24.0), &screens).0, 1360.0);
        // 副屏上：夹在副屏里，不会跑到主屏
        let on_left = Caret {
            rect: Rect::new(-10.0, 880.0, 0.0, 20.0),
            ..caret
        };
        let (x, y) = ghost_origin(&on_left, (80.0, 24.0), &screens);
        assert_eq!(x, -80.0);
        assert!(y + 24.0 <= 900.0);
        // 估计的位置：放在那一行下面
        let est = Caret {
            rect: Rect::new(10.0, 40.0, 0.0, 20.0),
            source: CaretSource::Estimated,
        };
        assert_eq!(ghost_origin(&est, (80.0, 24.0), &screens), (10.0, 62.0));
        // 没有屏幕信息：不夹
        assert_eq!(ghost_origin(&edge, (80.0, 24.0), &[]), (1431.0, 198.0));
    }

    #[test]
    fn coordinate_flip() {
        // 主屏高 1000，窗口顶边在 y=100、高 24：AppKit 里左下角 y = 876
        assert_eq!(to_bottom_left(50.0, 100.0, 24.0, 1000.0), (50.0, 876.0));
        // 主屏上方的副屏（AppKit 里 y=1000 起、高 1080）：屏幕坐标里 y=-1080
        let r = from_bottom_left(Rect::new(0.0, 1000.0, 1920.0, 1080.0), 1000.0);
        assert_eq!(r, Rect::new(0.0, -1080.0, 1920.0, 1080.0));
    }
}
