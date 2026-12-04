// 同步页的纯逻辑（M5 工作包 2）：状态和错误码到文案、加入同步的状态机、预览里要提醒的事。
// 不碰 Tauri，`bun run test:spext` 直接断言（src/spext/spext.test.ts）。
import type {
  JoinPreviewView,
  SpextEntryExtra,
  SyncErrorView,
  SyncView,
} from "@/bindings";

/** 后端发的事件（src-tauri/src/spext/sync/mod.rs）。 */
export const SYNC_STATUS_EVENT = "spext-sync-status";
export const SYNC_CHANGED_EVENT = "spext-sync-changed";

/** 部署说明（用户文档）。 */
export const SETUP_DOC_URL =
  "https://github.com/aaronpeng2020/spext/blob/main/docs/sync-setup.md";

/** 本机和服务器的时间差超过这么多提示校时（和后端的 CLOCK_SKEW_WARN_MS 一样）。 */
export const CLOCK_SKEW_WARN_MS = 5 * 60 * 1000;

/** 后端会给的错误码（`service.rs` 的 `error_code` 和请求里的几种），每个都要有文案。 */
export const ERROR_CODES = [
  "not_configured",
  "unauthorized",
  "revoked",
  "space_closed",
  "invite_required",
  "quota",
  "protocol",
  "cancelled",
  "network",
  "rate_limited",
  "server_error",
  "server_refused",
  "bad_response",
  "db",
  "docs",
  "bad_server",
  "clock_ahead",
  "server_full",
  "server_rewound",
  "key_unavailable",
  "key_store_failed",
  "wrong_space",
  "bad_code",
  "bad_link",
  "already_enabled",
  "no_pending_join",
  "not_running",
  "unexpected",
] as const;

/** 永久性错误里，告诉用户怎么处理的（`spext.sync.fix.<code>`）。 */
export const FIX_CODES = [
  "unauthorized",
  "revoked",
  "space_closed",
  "invite_required",
  "quota",
  "protocol",
  "bad_server",
  "clock_ahead",
  "server_full",
  "server_rewound",
  "bad_response",
  "key_unavailable",
] as const;

export const errorKey = (code: string): string =>
  (ERROR_CODES as readonly string[]).includes(code)
    ? `spext.sync.errors.${code}`
    : "spext.sync.errors.unknown";

export const fixKey = (code: string): string | null =>
  (FIX_CODES as readonly string[]).includes(code)
    ? `spext.sync.fix.${code}`
    : null;

/** 同步页顶部的一句状态。 */
export type StatusLine =
  | { key: string; tone: "ok" | "busy" | "warn" | "error" | "off" }
  | { key: string; tone: "ok"; at: number };

export const statusLine = (v: SyncView): StatusLine => {
  switch (v.state) {
    case "off":
      return { key: "spext.sync.status.off", tone: "off" };
    case "syncing":
      return { key: "spext.sync.status.syncing", tone: "busy" };
    case "retrying":
      return { key: "spext.sync.status.retrying", tone: "warn" };
    case "stopped":
      return { key: "spext.sync.status.stopped", tone: "error" };
    case "key_unavailable":
      return { key: "spext.sync.status.keyUnavailable", tone: "error" };
    default:
      return v.last_sync_ms != null
        ? { key: "spext.sync.status.syncedAt", tone: "ok", at: v.last_sync_ms }
        : { key: "spext.sync.status.notYet", tone: "ok" };
  }
};

/** 开着同步（含出错、读不到密钥）：显示「开着」的界面。 */
export const isEnabled = (v: SyncView): boolean => v.state !== "off";

/** 时间差超过 5 分钟提示校时。 */
export const clockSkewWarning = (v: SyncView): boolean =>
  Math.abs(v.clock_skew_ms) > CLOCK_SKEW_WARN_MS;

/** 换密钥后旧的同步空间还没关掉：丢失的设备还能读到旧数据。 */
export const oldSpaceWarning = (v: SyncView): boolean => v.old_spaces_open > 0;

/** 预览里要提醒的事（文案键）。 */
export const previewWarnings = (p: JoinPreviewView): string[] => {
  const out: string[] = [];
  if (!p.secure) out.push("spext.sync.join.insecure");
  if (p.same_space) out.push("spext.sync.join.sameSpace");
  else if (p.local_records > 0) out.push("spext.sync.join.willUpload");
  return out;
};

/** 历史页：没有录音时显示哪句话。 */
export const noAudioKey = (extra?: Pick<SpextEntryExtra, "remote">): string =>
  extra?.remote ? "spext.sync.history.remote" : "spext.history.audioGone";

/** 同步合并进来的集合里有历史：历史页要刷新。 */
export const syncChangedHistory = (colls: string[]): boolean =>
  colls.some((c) => c === "entry" || c === "entry_edit");

/** 同步合并进来的集合里有模式或提示词：模式页、设置要刷新。 */
export const syncChangedSettings = (colls: string[]): boolean =>
  colls.some((c) => c === "mode" || c === "prompt");

/** 服务器地址：只允许 https://，或者回环地址的 http://；打开了「不安全」开关时也允许别的 http://。 */
export const serverAddressProblem = (
  server: string,
  allowInsecure: boolean,
): "empty" | "scheme" | "insecure" | null => {
  const s = server.trim();
  if (!s) return "empty";
  let url: URL;
  try {
    url = new URL(s);
  } catch {
    return "scheme";
  }
  if (url.protocol === "https:") return null;
  if (url.protocol !== "http:") return "scheme";
  const host = url.hostname.replace(/^\[|\]$/g, "");
  // 和后端一样：只认 localhost、整个 127.0.0.0/8 的 IPv4 地址、::1
  const loopback =
    host === "localhost" ||
    host === "::1" ||
    /^127(\.(25[0-5]|2[0-4]\d|1?\d?\d)){3}$/.test(host);
  return loopback || allowInsecure ? null : "insecure";
};

/** 粘贴进来的是配对链接还是同步码（同步码要另外填服务器地址）。 */
export const pastedKind = (text: string): "link" | "code" | "unknown" => {
  const t = text.trim();
  if (t.startsWith("spext://sync/join?")) return "link";
  if (/^SPEXT1-/i.test(t)) return "code";
  return "unknown";
};

// ---------------------------------------------------------------------------
// 加入已有的同步：输入 → 预览 → 确认 → 加入中 → 完成；任何一步出错回到能改的那一步。
// 安全审查的要求：不经过预览不能加入（`confirm` 只在 `preview` 这一步有效）。
// ---------------------------------------------------------------------------

export type JoinState =
  | { step: "input" }
  | { step: "previewing" }
  | { step: "preview"; preview: JoinPreviewView; uploadExisting: boolean }
  | { step: "joining"; preview: JoinPreviewView }
  | { step: "done" }
  | {
      step: "error";
      error: SyncErrorView;
      /** 回到哪一步 */
      back: "input" | "preview";
      preview?: JoinPreviewView;
    };

export type JoinAction =
  | { type: "submit" }
  | { type: "previewed"; preview: JoinPreviewView }
  | { type: "toggleUpload"; uploadExisting: boolean }
  | { type: "confirm" }
  | { type: "joined" }
  | { type: "failed"; error: SyncErrorView }
  | { type: "back" }
  | { type: "cancel" };

export const JOIN_START: JoinState = { step: "input" };

export const joinReducer = (s: JoinState, a: JoinAction): JoinState => {
  switch (a.type) {
    case "submit":
      return s.step === "input" ? { step: "previewing" } : s;
    case "previewed":
      // 默认上传本机已有的数据（和别的设备合并）；用户可以取消勾选
      return s.step === "previewing"
        ? { step: "preview", preview: a.preview, uploadExisting: true }
        : s;
    case "toggleUpload":
      return s.step === "preview"
        ? { ...s, uploadExisting: a.uploadExisting }
        : s;
    case "confirm":
      return s.step === "preview" ? { step: "joining", preview: s.preview } : s;
    case "joined":
      return s.step === "joining" ? { step: "done" } : s;
    case "failed":
      if (s.step === "previewing")
        return { step: "error", error: a.error, back: "input" };
      if (s.step === "joining")
        return {
          step: "error",
          error: a.error,
          // 加入失败时后端已经退回到没开同步的状态，预览要重新做
          back: "input",
          preview: s.preview,
        };
      return s;
    case "back":
      return s.step === "error" ? { step: "input" } : s;
    case "cancel":
      return s.step === "joining" ? s : { step: "input" };
  }
};

/** 这一步能不能点「加入」。 */
export const canConfirmJoin = (s: JoinState): boolean => s.step === "preview";
