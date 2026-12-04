// 配置：wrangler.jsonc 的 vars（明文）和 secret（邀请码）。没设的用默认值；低于协议下限的抬到下限。

export interface Env {
  DB: D1Database;
  /** 邀请码（`wrangler secret put INVITE`）。设了就要求新建同步空间时带 `Spext-Invite` */
  INVITE?: string;
  /** "true"：没设邀请码时也允许任何人新建同步空间（不推荐）。默认不允许：没邀请码就建不了新空间 */
  OPEN_REGISTRATION?: string;
  MAX_SPACES?: string;
  MAX_CLOSED_SPACES?: string;
  SPACES_PER_IP_PER_HOUR?: string;
  AUTH_FAILURES_PER_IP?: string;
  RATE_PER_MINUTE?: string;
  MAX_BODY_BYTES?: string;
  MAX_RECORD_BYTES?: string;
  MAX_PUSH_RECORDS?: string;
  MAX_PULL_RECORDS?: string;
  MAX_DEVICES?: string;
  QUOTA_BYTES?: string;
  QUOTA_RECORDS?: string;
}

/** `/v1/info` 里的 `limits`（协议 §5.1）。 */
export interface Limits {
  max_body_bytes: number;
  max_record_bytes: number;
  max_push_records: number;
  max_pull_records: number;
  max_devices: number;
  quota_bytes: number;
  quota_records: number;
  rate_per_minute: number;
}

export interface Config {
  limits: Limits;
  invite: string | null;
  /** 没设邀请码时允许开放注册 */
  openRegistration: boolean;
  maxSpaces: number;
  maxClosedSpaces: number;
  spacesPerIpPerHour: number;
  authFailuresPerIp: number;
  maxDeviceInfo: number;
}

/**
 * 默认值。和 Rust 参考服务端的差别都是因为 Workers 免费版的限制（docs/m5.md「Workers 版服务端」有估算）：
 * - 请求体 1 MiB、一次推送 100 条、一次拉取 200 条：免费版每个请求 10 ms CPU，解析 / 生成 JSON 的量要小；
 *   1 MiB 和 100 条正好是协议允许的下限。
 * - 每个空间 128 MiB、50 万条：D1 免费版一个库最多 500 MB（密文按 base64 存，要多占三分之一）。
 * - 开着的空间 20 个：给自己和家人用。
 */
export const DEFAULTS = {
  max_body_bytes: 1 << 20,
  max_record_bytes: 256 << 10,
  max_push_records: 100,
  max_pull_records: 200,
  max_devices: 32,
  quota_bytes: 128 << 20,
  quota_records: 500_000,
  rate_per_minute: 600,
  maxSpaces: 20,
  maxClosedSpaces: 1000,
  spacesPerIpPerHour: 10,
  authFailuresPerIp: 30,
} as const;

/** 协议 §5.1 的下限：服务端必须至少支持这些。 */
const MIN = {
  max_body_bytes: 1 << 20,
  max_record_bytes: 64 << 10,
  max_push_records: 100,
  max_pull_records: 100,
} as const;

function int(
  v: string | undefined,
  def: number,
  min = 1,
  max = Number.MAX_SAFE_INTEGER,
): number {
  if (v === undefined || v.trim() === "") return def;
  const n = Number(v);
  if (!Number.isSafeInteger(n)) return def;
  return Math.min(Math.max(n, min), max);
}

export function loadConfig(env: Env): Config {
  const maxBody = int(
    env.MAX_BODY_BYTES,
    DEFAULTS.max_body_bytes,
    MIN.max_body_bytes,
    64 << 20,
  );
  const limits: Limits = {
    max_body_bytes: maxBody,
    // 单条不超过请求体（否则单条上限没有意义）
    max_record_bytes: Math.min(
      int(
        env.MAX_RECORD_BYTES,
        DEFAULTS.max_record_bytes,
        MIN.max_record_bytes,
      ),
      maxBody,
    ),
    max_push_records: int(
      env.MAX_PUSH_RECORDS,
      DEFAULTS.max_push_records,
      MIN.max_push_records,
      10_000,
    ),
    max_pull_records: int(
      env.MAX_PULL_RECORDS,
      DEFAULTS.max_pull_records,
      MIN.max_pull_records,
      10_000,
    ),
    max_devices: int(env.MAX_DEVICES, DEFAULTS.max_devices, 1, 1000),
    quota_bytes: int(env.QUOTA_BYTES, DEFAULTS.quota_bytes),
    quota_records: int(env.QUOTA_RECORDS, DEFAULTS.quota_records),
    rate_per_minute: int(env.RATE_PER_MINUTE, DEFAULTS.rate_per_minute),
  };
  const invite = env.INVITE && env.INVITE.length > 0 ? env.INVITE : null;
  return {
    limits,
    invite,
    openRegistration: env.OPEN_REGISTRATION === "true",
    maxSpaces: int(env.MAX_SPACES, DEFAULTS.maxSpaces),
    maxClosedSpaces: int(env.MAX_CLOSED_SPACES, DEFAULTS.maxClosedSpaces),
    spacesPerIpPerHour: int(
      env.SPACES_PER_IP_PER_HOUR,
      DEFAULTS.spacesPerIpPerHour,
    ),
    authFailuresPerIp: int(
      env.AUTH_FAILURES_PER_IP,
      DEFAULTS.authFailuresPerIp,
    ),
    maxDeviceInfo: 4096,
  };
}

/** 新建同步空间要不要邀请码：设了邀请码，或者没设又没明确打开开放注册（这时谁都建不了）。 */
export function inviteRequired(c: Config): boolean {
  return c.invite !== null || !c.openRegistration;
}
