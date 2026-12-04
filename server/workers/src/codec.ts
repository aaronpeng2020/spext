// 线上格式的小工具：id、版本号、base64、哈希、来源 IP。和 Rust 参考服务端（server/、crates/spext-sync/src/protocol.rs）的判断一致。

const B64 = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
const B64URL =
  "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/** 2^63 − 1：协议允许的最大版本号。 */
export const VER_MAX = (1n << 63n) - 1n;
/** 版本号的毫秒部分最多超前服务器时间这么多（协议 §4）。 */
export const MAX_FUTURE_MS = 24n * 3600n * 1000n;

/** 32 位小写十六进制（空间 id、设备 id、记录 id）。 */
export function isId(s: unknown): s is string {
  return typeof s === "string" && /^[0-9a-f]{32}$/.test(s);
}

/**
 * 线上的版本号：十进制字符串，1～20 位数字，不超过 u64（Rust 那边反序列化就拒绝的，这里也当格式错）。
 * 返回 BigInt；不合格返回 null。0 和超过 2^63−1 的另外由调用方按「超出范围」拒绝。
 */
export function parseVerString(s: unknown): bigint | null {
  if (typeof s !== "string" || !/^[0-9]{1,20}$/.test(s)) return null;
  const v = BigInt(s);
  return v > 0xffff_ffff_ffff_ffffn ? null : v;
}

/** 版本号超前服务器时间一天以上（协议 §4，和 spext_sync::hlc::too_far_ahead 一样）。 */
export function tooFarAhead(ver: bigint, nowMs: number): boolean {
  return ver >> 16n > BigInt(Math.trunc(nowMs)) + MAX_FUTURE_MS;
}

/**
 * 标准 base64（带补齐）且是规范写法（补齐的位是 0）时返回解码后的字节数，否则 null。
 * 和 Rust `base64::engine::general_purpose::STANDARD` 的解码规则一样，所以原样存下的文本就是 Rust 解码再编码的结果。
 */
export function canonicalBase64Len(s: string): number | null {
  if (s.length % 4 !== 0 || !/^[A-Za-z0-9+/]*={0,2}$/.test(s)) return null;
  const pad = s.endsWith("==") ? 2 : s.endsWith("=") ? 1 : 0;
  if (pad > 0) {
    const last = B64.indexOf(s.charAt(s.length - pad - 1));
    if ((last & (pad === 2 ? 0x0f : 0x03)) !== 0) return null;
  }
  return (s.length / 4) * 3 - pad;
}

/** base64url、不带补齐、规范写法（Rust `URL_SAFE_NO_PAD`）。不合格返回 null。 */
export function decodeBase64UrlNoPad(s: string): Uint8Array | null {
  if (!/^[A-Za-z0-9_-]*$/.test(s) || s.length % 4 === 1) return null;
  const out = new Uint8Array(Math.floor((s.length * 6) / 8));
  let acc = 0;
  let bits = 0;
  let j = 0;
  for (let i = 0; i < s.length; i++) {
    // 只留低 14 位：每轮最多剩 7 位、再加 6 位
    acc = ((acc << 6) | B64URL.indexOf(s.charAt(i))) & 0x3fff;
    bits += 6;
    if (bits >= 8) {
      bits -= 8;
      out[j++] = (acc >> bits) & 0xff;
    }
  }
  // 剩下的位必须是 0（不然同一个值有几种写法）
  if ((acc & ((1 << bits) - 1)) !== 0) return null;
  return out;
}

export function toHex(b: ArrayBuffer | Uint8Array): string {
  const u = b instanceof Uint8Array ? b : new Uint8Array(b);
  let s = "";
  for (const x of u) s += x.toString(16).padStart(2, "0");
  return s;
}

export async function sha256(data: Uint8Array | string): Promise<Uint8Array> {
  const bytes =
    typeof data === "string" ? new TextEncoder().encode(data) : data;
  return new Uint8Array(await crypto.subtle.digest("SHA-256", bytes));
}

/** 等长字节串的常数时间比较（Workers 运行时自带 `crypto.subtle.timingSafeEqual`）。 */
export function constantTimeEqual(a: Uint8Array, b: Uint8Array): boolean {
  if (a.length !== b.length) return false;
  return crypto.subtle.timingSafeEqual(a, b);
}

export function fromHex(s: string): Uint8Array {
  const out = new Uint8Array(s.length >> 1);
  for (let i = 0; i < out.length; i++)
    out[i] = parseInt(s.slice(2 * i, 2 * i + 2), 16);
  return out;
}

/**
 * 限流用的来源键：IPv4 原样；IPv6 取前 64 位（一个用户 / 一条宽带通常拿到整个 /64，按单个地址限流挡不住换地址）；
 * IPv4 映射的 IPv6（::ffff:1.2.3.4）当 IPv4。看不懂的原样用。
 */
export function ipKey(ip: string): string {
  if (!ip.includes(":")) return ip;
  const groups = expandIPv6(ip);
  if (!groups) return ip;
  if (groups.v4) return groups.v4;
  return groups.hextets.slice(0, 4).join(":") + "::/64";
}

function expandIPv6(ip: string): { hextets: string[]; v4?: string } | null {
  let s = ip.toLowerCase();
  const zone = s.indexOf("%");
  if (zone >= 0) s = s.slice(0, zone);
  let v4: string | undefined;
  const lastColon = s.lastIndexOf(":");
  if (s.slice(lastColon + 1).includes(".")) {
    v4 = s.slice(lastColon + 1);
    s = s.slice(0, lastColon + 1) + "0:0";
  }
  const halves = s.split("::");
  if (halves.length > 2) return null;
  const head = halves[0] ? halves[0].split(":") : [];
  const tail = halves.length === 2 && halves[1] ? halves[1].split(":") : [];
  const missing = 8 - head.length - tail.length;
  if (missing < 0 || (halves.length === 1 && missing !== 0)) return null;
  const all = [...head, ...Array<string>(missing).fill("0"), ...tail];
  if (!all.every((h) => /^[0-9a-f]{1,4}$/.test(h))) return null;
  const hextets = all.map((h) => h.padStart(4, "0"));
  // ::ffff:a.b.c.d
  if (
    v4 &&
    hextets.slice(0, 5).every((h) => h === "0000") &&
    hextets[5] === "ffff"
  ) {
    return { hextets, v4 };
  }
  return { hextets };
}
