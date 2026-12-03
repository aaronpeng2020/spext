// 联想诊断的类型：和 crates/spext-core/src/autocomplete/assist/control.rs 的 `Diagnostics` 对应。
// 后端经 get_autocomplete_diagnostics 给 JSON 文本（只在内存里，不写日志）。

export type InsertVerify =
  | { kind: "ok" }
  | { kind: "partial"; chars: number }
  | { kind: "unchanged" }
  | { kind: "changed" };

export interface InsertReport {
  text: string;
  method: "keys" | "paste";
  verify: InsertVerify;
  rolled_back: boolean;
  error: string | null;
  ms: number;
}

export interface RecentOutcome {
  at_ms: number;
  app: string;
  outcome: string;
  ms: number | null;
}

export interface Diagnostics {
  at_ms: number;
  app_name: string;
  app_id: string;
  pid: number;
  role: string;
  before_tail: string;
  before_chars: number;
  after_has_text: boolean;
  caret: [number, number, number] | null;
  caret_source: string | null;
  font_size: number | null;
  composing: boolean;
  composing_signal: string;
  input_source: string;
  ime_cjk: boolean;
  secure_input: boolean;
  outcome: string;
  suggestion: string | null;
  confidence: number | null;
  wait_ms: number | null;
  read_ms: number | null;
  request_ms: number | null;
  first_piece_ms: number | null;
  key_to_show_ms: number | null;
  insert: InsertReport | null;
  recent: RecentOutcome[];
}

export const parseDiagnostics = (json: string | null): Diagnostics | null => {
  if (!json) return null;
  try {
    return JSON.parse(json) as Diagnostics;
  } catch {
    return null;
  }
};

/** 键名（和后端 `Binding` 的 snake_case 一致）。 */
export const ACCEPT_KEYS = ["tab", "right_arrow", "alt_right", "cmd_right"];
export const WORD_KEYS = [...ACCEPT_KEYS, "off"];
