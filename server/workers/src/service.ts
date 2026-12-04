// 请求处理：路由、认证、限流、配额。逻辑照 Rust 参考服务端 server/src/service.rs，协议见 docs/sync-protocol.md。

import {
  canonicalBase64Len,
  constantTimeEqual,
  decodeBase64UrlNoPad,
  fromHex,
  ipKey,
  isId,
  parseVerString,
  sha256,
  toHex,
  tooFarAhead,
  VER_MAX,
} from "./codec";
import { type Config, inviteRequired } from "./config";
import {
  Conflict,
  type DeviceRow,
  QuotaExceeded,
  guard,
  guardedBatch,
  rateHit,
  rateResult,
  rateStatements,
  selectDevice,
  selectDevices,
  selectSpace,
  type SpaceRow,
} from "./db";

export const SERVER_NAME = "spext-sync-workers/0.1.0";
const MINUTE = 60_000;
const AUTH_WINDOW = 10 * MINUTE;
const CREATE_WINDOW = 60 * MINUTE;
/** 乐观并发最多重试几次（每次都是别的请求刚好在读和写之间改了同一批记录） */
const MAX_ATTEMPTS = 8;

/** 一个空间的序号上限（records.key 的低 40 位） */
const SEQ_LIMIT = 1n << 40n;

/** 计数（测试用）：守卫触发、重读重算了几次。 */
export const stats = { conflicts: 0 };

export class ApiError extends Error {
  constructor(
    public status: number,
    public code: string,
    message = "",
    public retryAfter?: number,
  ) {
    super(message);
  }
}

const bad = (msg: string) => new ApiError(400, "bad_request", msg);

export function json(
  status: number,
  body: unknown,
  retryAfter?: number,
): Response {
  const headers: Record<string, string> = {
    "Content-Type": "application/json",
    "Cache-Control": "no-store",
  };
  if (retryAfter !== undefined) headers["Retry-After"] = String(retryAfter);
  return new Response(JSON.stringify(body), { status, headers });
}

export function errorResponse(e: ApiError): Response {
  return json(e.status, { error: e.code, message: e.message }, e.retryAfter);
}

export interface Req {
  method: string;
  /** 路径（不含查询串） */
  path: string;
  /** 查询串（不含 `?`），不做百分号解码（和参考服务端一样） */
  query: string;
  headers: Headers;
  /** 请求体（已经按 max_body_bytes 截过） */
  body: Uint8Array;
  ip: string;
}

interface Ctx {
  db: D1Database;
  cfg: Config;
  req: Req;
  now: number;
}

type Route =
  | { kind: "status" }
  | { kind: "close" }
  | { kind: "register"; device: string }
  | { kind: "devices" }
  | { kind: "revoke"; device: string }
  | { kind: "push" }
  | { kind: "pull" };

/** 和 Rust 的 `query_param` 一样：第一个 `name=…`，不解码。 */
function queryParam(query: string, name: string): string | undefined {
  for (const p of query.split("&")) {
    const i = p.indexOf("=");
    if (i >= 0 && p.slice(0, i) === name) return p.slice(i + 1);
  }
  return undefined;
}

export function info(cfg: Config) {
  return {
    protocols: [1],
    server: SERVER_NAME,
    limits: cfg.limits,
    invite_required: inviteRequired(cfg),
  };
}

export async function handle(
  db: D1Database,
  cfg: Config,
  req: Req,
  now: number,
): Promise<Response> {
  try {
    return await route({ db, cfg, req, now });
  } catch (e) {
    if (e instanceof ApiError) return errorResponse(e);
    if (e instanceof Conflict) {
      return errorResponse(new ApiError(503, "server_error", "busy; retry", 1));
    }
    // 不把数据库的报错原文给客户端（里面可能有表结构）
    console.error(
      "unhandled error",
      e instanceof Error ? e.message : String(e),
    );
    return errorResponse(new ApiError(500, "server_error", "database error"));
  }
}

async function route(c: Ctx): Promise<Response> {
  const segs = c.req.path.replace(/^\/+|\/+$/g, "").split("/");
  const m = c.req.method;
  if (segs.length === 1 && segs[0] === "healthz")
    return json(200, { ok: true });
  if (segs.length === 2 && segs[0] === "v1" && segs[1] === "info") {
    if (m !== "GET") throw new ApiError(405, "method_not_allowed");
    return json(200, info(c.cfg));
  }
  if (segs.length >= 3 && segs[0] === "v1" && segs[1] === "spaces") {
    const space = segs[2]!;
    if (!isId(space)) throw new ApiError(404, "not_found", "bad space id");
    return spaceRequest(c, space, segs.slice(3));
  }
  throw new ApiError(404, "not_found", "no such endpoint");
}

function matchRoute(m: string, rest: string[]): Route {
  const [a, b] = rest;
  if (rest.length === 0) {
    if (m === "GET") return { kind: "status" };
    if (m === "DELETE") return { kind: "close" };
  } else if (rest.length === 1 && a === "devices") {
    if (m === "GET") return { kind: "devices" };
  } else if (rest.length === 2 && a === "devices") {
    if (m === "PUT") return { kind: "register", device: b! };
    if (m === "DELETE") return { kind: "revoke", device: b! };
  } else if (rest.length === 1 && a === "push") {
    if (m === "POST") return { kind: "push" };
  } else if (rest.length === 1 && a === "pull") {
    if (m === "GET") return { kind: "pull" };
  } else {
    throw new ApiError(404, "not_found", "no such endpoint");
  }
  throw new ApiError(405, "method_not_allowed");
}

/** `Authorization: Bearer <base64url(32 字节)>` → 32 字节，否则 null。 */
function token(req: Req): Uint8Array | null {
  const h = req.headers.get("authorization");
  if (!h || !h.startsWith("Bearer ")) return null;
  const raw = decodeBase64UrlNoPad(h.slice(7).trim());
  return raw && raw.length === 32 ? raw : null;
}

/** 认证失败（凭证、邀请码）：记一次；这个来源失败太多了就回 429 代替。只罚失败的请求，凭证对的照常放行。 */
async function failed(c: Ctx, resp: ApiError): Promise<ApiError> {
  const hit = await rateHit(
    c.db,
    `a:${ipKey(c.req.ip)}`,
    c.now,
    AUTH_WINDOW,
    c.cfg.authFailuresPerIp,
  );
  if (hit.blocked)
    return new ApiError(
      429,
      "rate_limited",
      "too many failed attempts",
      hit.retryAfter,
    );
  return resp;
}

const unauthorized = (c: Ctx) =>
  failed(c, new ApiError(401, "unauthorized", "bad credentials"));

async function spaceRequest(
  c: Ctx,
  space: string,
  rest: string[],
): Promise<Response> {
  const r = matchRoute(c.req.method, rest);
  const tok = token(c.req);
  if (!tok) throw await unauthorized(c);
  const tokenHash = await sha256(tok);
  // 注册可能和别的请求撞上（同时新建同一个空间、同时注册同一台设备）：守卫触发时从头再来一遍
  for (let attempt = 0; ; attempt++) {
    try {
      return await authorized(c, space, r, tokenHash);
    } catch (e) {
      if (
        !(e instanceof Conflict) ||
        r.kind !== "register" ||
        attempt + 1 >= MAX_ATTEMPTS
      )
        throw e;
    }
  }
}

async function authorized(
  c: Ctx,
  space: string,
  r: Route,
  tokenHash: Uint8Array,
): Promise<Response> {
  const existing = (await selectSpace(c.db, space).first<SpaceRow>()) ?? null;
  if (existing) {
    if (!constantTimeEqual(fromHex(existing.auth_hash), tokenHash))
      throw await unauthorized(c);
    if (existing.closed)
      throw new ApiError(410, "space_closed", "this sync space was closed");
  } else if (r.kind !== "register") {
    // 只有注册设备能新建同步空间；别的请求对不存在的空间一律当凭证错
    throw await unauthorized(c);
  }
  const [hitKey, hitStart] = rateStatements(
    c.db,
    `s:${space}`,
    c.now,
    MINUTE,
    c.cfg.limits.rate_per_minute,
  );
  if (r.kind === "register") {
    const [a, b] = await c.db.batch([hitKey, hitStart]);
    const hit = rateResult(a!, b!, c.now, MINUTE);
    if (hit.blocked)
      throw new ApiError(
        429,
        "rate_limited",
        "too many requests",
        hit.retryAfter,
      );
    return register(c, space, r.device, existing, tokenHash);
  }
  // 其余请求要求设备已注册、没被撤销；顺手更新最近出现时间（一分钟内只写一次）
  const device = c.req.headers.get("spext-device") ?? "";
  if (!isId(device)) {
    // 和参考服务端一样，这种请求也算进每分钟的请求数
    const [a, b] = await c.db.batch([hitKey, hitStart]);
    const hit = rateResult(a!, b!, c.now, MINUTE);
    if (hit.blocked)
      throw new ApiError(
        429,
        "rate_limited",
        "too many requests",
        hit.retryAfter,
      );
    throw bad("missing or malformed device id");
  }
  // 推送、拉取是最常见的请求：把它们要读的（推送前的快照、拉取的那一页）和限流、设备检查放进同一批，
  // 少一次到 D1 的往返（Worker 在离用户近的机房，D1 在一个固定的区域，每次往返都要算上这段距离）。
  // 请求体 / 查询串的格式错误先记下，等设备检查完再报（错误的先后和参考服务端一样）
  let pushRecs: PushRec[] | ApiError | null = null;
  let pullQ: PullQuery | ApiError | null = null;
  let extra: D1PreparedStatement[] = [];
  if (r.kind === "push") {
    pushRecs = deferred(() => parsePush(c.req.body, c.cfg, c.now));
    if (!(pushRecs instanceof ApiError))
      extra = snapshotStatements(c.db, space, existing!.num, device, pushRecs);
  } else if (r.kind === "pull") {
    pullQ = deferred(() => parsePull(c));
    if (!(pullQ instanceof ApiError))
      extra = pullStatements(c.db, space, existing!.num, pullQ);
  }
  const [a, b, d, , ...rest] = await c.db.batch([
    hitKey,
    hitStart,
    selectDevice(c.db, space, device),
    c.db
      .prepare(
        "UPDATE devices SET last_seen = ?3 WHERE space = ?1 AND id = ?2 AND revoked = 0 AND last_seen < ?3 - 60000",
      )
      .bind(space, device, c.now),
    ...extra,
  ]);
  const hit = rateResult(a!, b!, c.now, MINUTE);
  if (hit.blocked)
    throw new ApiError(
      429,
      "rate_limited",
      "too many requests",
      hit.retryAfter,
    );
  const dev = d!.results[0] as DeviceRow | undefined;
  if (!dev)
    throw new ApiError(403, "device_unknown", "device is not registered");
  if (dev.revoked)
    throw new ApiError(403, "device_revoked", "device was revoked");
  switch (r.kind) {
    case "status":
      return status(c, space);
    case "close":
      return close(c, space, existing!.num);
    case "devices":
      return devicesResponse(c, space);
    case "revoke":
      return revoke(c, space, r.device);
    case "push":
      if (pushRecs instanceof ApiError) throw pushRecs;
      return push(c, space, existing!.num, device, pushRecs!, rest);
    case "pull":
      if (pullQ instanceof ApiError) throw pullQ;
      return pullResponse(c, pullQ!, rest);
  }
}

/** 跑 `f`，它抛的 ApiError 当返回值（之后再报）。 */
function deferred<T>(f: () => T): T | ApiError {
  try {
    return f();
  } catch (e) {
    if (e instanceof ApiError) return e;
    throw e;
  }
}

async function devicesResponse(
  c: Ctx,
  space: string,
  prefix: D1PreparedStatement[] = [],
): Promise<Response> {
  const res = await c.db.batch([
    ...prefix,
    selectDevices(c.db, space),
    c.db.prepare("SELECT head FROM spaces WHERE id = ?1").bind(space),
  ]);
  const devs = res[prefix.length]!.results as unknown as DeviceRow[];
  const head =
    (res[prefix.length + 1]!.results[0] as { head?: number } | undefined)
      ?.head ?? 0;
  return json(200, {
    devices: devs.map((d) => ({
      id: d.id,
      info: d.info,
      created_at: d.created_at,
      last_seen: d.last_seen,
      revoked: d.revoked !== 0,
    })),
    head,
    server_time: c.now,
  });
}

function parseJson(body: Uint8Array): unknown {
  try {
    return JSON.parse(
      new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(body),
    );
  } catch {
    throw bad("malformed body");
  }
}

const isObject = (v: unknown): v is Record<string, unknown> =>
  typeof v === "object" && v !== null && !Array.isArray(v);

async function register(
  c: Ctx,
  space: string,
  device: string,
  existing: SpaceRow | null,
  tokenHash: Uint8Array,
): Promise<Response> {
  // 路径里的 id 格式不对：404（协议 §5）
  if (!isId(device)) throw new ApiError(404, "not_found", "no such device");
  const body = parseJson(c.req.body);
  if (!isObject(body) || typeof body.info !== "string")
    throw bad("malformed body");
  const info = body.info;
  const infoLen = canonicalBase64Len(info);
  if (infoLen === null) throw bad("device info is not base64");
  if (infoLen > c.cfg.maxDeviceInfo)
    throw new ApiError(413, "payload_too_large", "device info too large");
  const db = c.db;
  const stmts: D1PreparedStatement[] = [];
  if (!existing) {
    await checkInvite(c);
    const open = await db
      .prepare("SELECT COUNT(*) AS n FROM spaces WHERE closed = 0")
      .first<{ n: number }>();
    if ((open?.n ?? 0) >= c.cfg.maxSpaces)
      throw new ApiError(507, "too_many_spaces", "this server is full");
    const hit = await rateHit(
      db,
      `c:${ipKey(c.req.ip)}`,
      c.now,
      CREATE_WINDOW,
      c.cfg.spacesPerIpPerHour,
    );
    if (hit.blocked)
      throw new ApiError(
        429,
        "rate_limited",
        "too many new sync spaces",
        hit.retryAfter,
      );
    stmts.push(
      // 别的请求刚好先建了这个空间，或者空间数刚好满了：整批不做，重来
      guard(
        db,
        "EXISTS (SELECT 1 FROM spaces WHERE id = ?1) OR (SELECT COUNT(*) FROM spaces WHERE closed = 0) >= ?2",
        space,
        c.cfg.maxSpaces,
      ),
      // 建了又关、关了又建：关闭的空间那一行也有上限，满了删掉最早关闭的
      db
        .prepare(
          `DELETE FROM spaces WHERE closed = 1 AND id NOT IN
             (SELECT id FROM spaces WHERE closed = 1 ORDER BY closed_at DESC, id DESC LIMIT ?1)`,
        )
        .bind(Math.max(0, c.cfg.maxClosedSpaces - 1)),
      db
        .prepare(
          "INSERT INTO spaces (id, num, auth_hash, created_at) VALUES (?1, (SELECT COALESCE(MAX(num), 0) + 1 FROM spaces), ?2, ?3)",
        )
        .bind(space, toHex(tokenHash), c.now),
    );
  } else {
    const [d, counts] = await db.batch([
      selectDevice(db, space, device),
      db
        .prepare(
          "SELECT COALESCE(SUM(revoked = 0), 0) AS active, COUNT(*) AS total FROM devices WHERE space = ?1",
        )
        .bind(space),
    ]);
    const dev = d!.results[0] as DeviceRow | undefined;
    if (dev?.revoked)
      throw new ApiError(403, "device_revoked", "device was revoked");
    const open =
      "NOT EXISTS (SELECT 1 FROM spaces WHERE id = ?1 AND closed = 0)";
    if (dev) {
      // 已注册：更新设备信息（幂等）。守卫：读完以后空间被关了、设备被撤销了
      stmts.push(
        guard(
          db,
          `${open} OR EXISTS (SELECT 1 FROM devices WHERE space = ?1 AND id = ?2 AND revoked = 1)`,
          space,
          device,
        ),
      );
    } else {
      // 上限只算没撤销的设备；撤销的那一行留着（不然它能重新注册），另外总数（含撤销）不超过上限的 4 倍
      const { active, total } = counts!.results[0] as {
        active: number;
        total: number;
      };
      const max = c.cfg.limits.max_devices;
      if (active >= max || total >= max * 4) {
        throw new ApiError(
          403,
          "too_many_devices",
          "too many devices in this sync space",
        );
      }
      stmts.push(
        guard(
          db,
          `${open} OR EXISTS (SELECT 1 FROM devices WHERE space = ?1 AND id = ?2)
             OR (SELECT COUNT(*) FROM devices WHERE space = ?1 AND revoked = 0) >= ?3
             OR (SELECT COUNT(*) FROM devices WHERE space = ?1) >= ?4`,
          space,
          device,
          max,
          max * 4,
        ),
      );
    }
  }
  stmts.push(
    db
      .prepare(
        `INSERT INTO devices (space, id, info, created_at, last_seen) VALUES (?1, ?2, ?3, ?4, ?4)
         ON CONFLICT(space, id) DO UPDATE SET info = excluded.info, last_seen = excluded.last_seen`,
      )
      .bind(space, device, info, c.now),
  );
  await guardedBatch(db, stmts);
  return devicesResponse(c, space);
}

async function checkInvite(c: Ctx): Promise<void> {
  const cfg = c.cfg;
  if (cfg.invite === null) {
    if (cfg.openRegistration) return;
    // 没设邀请码又没明确打开开放注册：谁都不能新建（不能默认让任何人来占空间）
    throw new ApiError(
      403,
      "invite_required",
      "this server has no invite code configured; the operator must set the INVITE secret (or OPEN_REGISTRATION)",
    );
  }
  const given = c.req.headers.get("spext-invite");
  const ok =
    given !== null &&
    constantTimeEqual(await sha256(given), await sha256(cfg.invite));
  if (!ok) {
    throw await failed(
      c,
      new ApiError(
        403,
        "invite_required",
        "an invite code is required to create a sync space",
      ),
    );
  }
}

async function status(c: Ctx, space: string): Promise<Response> {
  const [s, n] = await c.db.batch([
    selectSpace(c.db, space),
    c.db
      .prepare("SELECT COUNT(*) AS n FROM devices WHERE space = ?1")
      .bind(space),
  ]);
  const row = s!.results[0] as SpaceRow | undefined;
  if (!row) throw new ApiError(500, "server_error", "space vanished");
  return json(200, {
    head: row.head,
    records: row.records,
    tombstones: row.tombstones,
    bytes: row.bytes,
    devices: (n!.results[0] as { n: number }).n,
    quota_bytes: c.cfg.limits.quota_bytes,
    quota_records: c.cfg.limits.quota_records,
    server_time: c.now,
  });
}

async function close(c: Ctx, space: string, num: number): Promise<Response> {
  // 一个事务：删记录、删设备、标成永久关闭（head 不动）。之后用这把钥匙的请求都回 410
  await c.db.batch([
    c.db.prepare("DELETE FROM records WHERE space = ?1").bind(num),
    c.db.prepare("DELETE FROM devices WHERE space = ?1").bind(space),
    c.db
      .prepare(
        "UPDATE spaces SET closed = 1, closed_at = ?2, bytes = 0, records = 0, tombstones = 0 WHERE id = ?1",
      )
      .bind(space, c.now),
  ]);
  return json(200, { closed: true });
}

async function revoke(
  c: Ctx,
  space: string,
  target: string,
): Promise<Response> {
  if (!isId(target)) throw new ApiError(404, "not_found", "no such device");
  const [u] = await c.db.batch([
    c.db
      .prepare("UPDATE devices SET revoked = 1 WHERE space = ?1 AND id = ?2")
      .bind(space, target),
  ]);
  if (!u!.meta.changes) throw new ApiError(404, "not_found", "no such device");
  return devicesResponse(c, space);
}

interface PushRec {
  rid: string;
  ver: bigint;
  deleted: boolean;
  blob: string;
  size: number;
}

/** 解析并检查推送的请求体。检查顺序和参考服务端一样（先整体格式，再条数，再逐条）。 */
export function parsePush(
  body: Uint8Array,
  cfg: Config,
  now: number,
): PushRec[] {
  const v = parseJson(body);
  if (!isObject(v) || !Array.isArray(v.records)) throw bad("malformed body");
  const raw = v.records as unknown[];
  const vers: bigint[] = [];
  for (const r of raw) {
    if (
      !isObject(r) ||
      typeof r.rid !== "string" ||
      typeof r.deleted !== "boolean" ||
      typeof r.blob !== "string"
    ) {
      throw bad("malformed body");
    }
    const ver = parseVerString(r.ver);
    if (ver === null) throw bad("malformed body");
    vers.push(ver);
  }
  const l = cfg.limits;
  if (raw.length > l.max_push_records) {
    throw new ApiError(
      413,
      "payload_too_large",
      "too many records in one push",
    );
  }
  return raw.map((x, i) => {
    const r = x as { rid: string; deleted: boolean; blob: string };
    const ver = vers[i]!;
    if (!isId(r.rid)) throw bad("malformed rid");
    if (ver === 0n || ver > VER_MAX) throw bad("ver out of range");
    // 版本号的毫秒部分不能超前服务器时间一天以上（协议 §4）
    if (tooFarAhead(ver, now)) {
      throw new ApiError(
        400,
        "clock_ahead",
        "ver is too far ahead of the server time; check the device clock",
      );
    }
    const size = canonicalBase64Len(r.blob);
    if (size === null) throw bad("blob is not base64");
    if (size === 0) throw bad("empty blob");
    if (size > l.max_record_bytes)
      throw new ApiError(413, "payload_too_large", "record too large");
    return { rid: r.rid, ver, deleted: r.deleted, blob: r.blob, size };
  });
}

interface Existing {
  ver: bigint;
  device: string;
  seq: number;
  size: number;
  deleted: boolean;
}

/** (ver, device) 的字典序比较。 */
function cmp(aVer: bigint, aDev: string, bVer: bigint, bDev: string): number {
  if (aVer !== bVer) return aVer < bVer ? -1 : 1;
  return aDev === bDev ? 0 : aDev < bDev ? -1 : 1;
}

/** 推送前的一致快照：空间、本设备、这批涉及的记录（同一批里读，是同一时刻的）。 */
function snapshotStatements(
  db: D1Database,
  space: string,
  num: number,
  device: string,
  recs: PushRec[],
): D1PreparedStatement[] {
  return [
    selectSpace(db, space),
    selectDevice(db, space, device),
    db
      .prepare(
        `SELECT rid, CAST(ver AS TEXT) AS ver, device, key - (space << 40) AS seq, size, deleted FROM records
         WHERE space = ?1 AND rid IN (SELECT value FROM json_each(?2))`,
      )
      .bind(num, JSON.stringify([...new Set(recs.map((r) => r.rid))])),
  ];
}

async function push(
  c: Ctx,
  space: string,
  num: number,
  device: string,
  recs: PushRec[],
  firstSnapshot: D1Result[],
): Promise<Response> {
  const db = c.db;
  const rids = [...new Set(recs.map((r) => r.rid))];
  const l = c.cfg.limits;
  for (let attempt = 0; attempt < MAX_ATTEMPTS; attempt++) {
    if (attempt > 0) await backoff(attempt);
    const [s, d, ex] =
      attempt === 0
        ? firstSnapshot
        : await db.batch(snapshotStatements(db, space, num, device, recs));
    const sp = s!.results[0] as SpaceRow | undefined;
    if (!sp || sp.closed)
      throw new ApiError(410, "space_closed", "this sync space was closed");
    const dev = d!.results[0] as DeviceRow | undefined;
    if (!dev)
      throw new ApiError(403, "device_unknown", "device is not registered");
    if (dev.revoked)
      throw new ApiError(403, "device_revoked", "device was revoked");
    const cur = new Map<string, Existing>();
    for (const row of ex!.results as {
      rid: string;
      ver: string;
      device: string;
      seq: number;
      size: number;
      deleted: number;
    }[]) {
      cur.set(row.rid, {
        ver: BigInt(row.ver),
        device: row.device,
        seq: row.seq,
        size: row.size,
        deleted: row.deleted !== 0,
      });
    }
    // 守卫要比对的：这批涉及的每个 rid 在快照里的序号（没有就是 null）。一条记录每次被改都换新序号，序号没变就是没被改过
    const seen = JSON.stringify(
      rids.map((rid) => ({ rid, seq: cur.get(rid)?.seq ?? null })),
    );
    // 照参考服务端逐条处理：同一个请求里同一个 rid 出现多次，后面的和前面的比。
    // 存下的第 k 条（从 1 数）拿序号「提交时的 head + k」：真正的序号在写入那一批里由 SQL 现算，
    // 所以别的设备同时推送别的记录不会让这一批失败，也不会撞号。先用 0 当 head 记相对的偏移
    let k = 0;
    let dbytes = 0;
    let drecords = 0;
    let dtomb = 0;
    const results: {
      rid: string;
      status: string;
      seq: number;
      rel: boolean;
    }[] = [];
    const writes = new Map<
      string,
      {
        rid: string;
        k: number;
        ver: string;
        deleted: number;
        size: number;
        blob: string;
      }
    >();
    for (const r of recs) {
      const e = cur.get(r.rid);
      if (e) {
        const o = cmp(r.ver, device, e.ver, e.device);
        if (o === 0) {
          results.push({
            rid: r.rid,
            status: "duplicate",
            seq: e.seq,
            rel: e.seq < 0,
          });
          continue;
        }
        if (o < 0) {
          results.push({
            rid: r.rid,
            status: "stale",
            seq: e.seq,
            rel: e.seq < 0,
          });
          continue;
        }
        dbytes += r.size - e.size;
        dtomb += (r.deleted ? 1 : 0) - (e.deleted ? 1 : 0);
      } else {
        dbytes += r.size;
        drecords += 1;
        dtomb += r.deleted ? 1 : 0;
      }
      k += 1;
      // 这批里存下的用负数暂记「第几条」，提交后换成真的序号
      cur.set(r.rid, {
        ver: r.ver,
        device,
        seq: -k,
        size: r.size,
        deleted: r.deleted,
      });
      writes.set(r.rid, {
        rid: r.rid,
        k,
        ver: r.ver.toString(),
        deleted: r.deleted ? 1 : 0,
        size: r.size,
        blob: r.blob,
      });
      results.push({ rid: r.rid, status: "stored", seq: -k, rel: true });
    }
    // 超配额：整批不存（这一批让总量变小的不算超）。这里先按快照挡一次；写入那一批里还会按提交时的用量再查一次
    if (
      (dbytes > 0 && sp.bytes + dbytes > l.quota_bytes) ||
      (drecords > 0 && sp.records + drecords > l.quota_records)
    ) {
      throw new ApiError(507, "quota_exceeded", "storage quota exceeded");
    }
    const out = (head: number) =>
      json(200, {
        results: results.map((x) => ({
          rid: x.rid,
          status: x.status,
          // 第 j 条（暂记成 −j）的序号是 head − k + j
          seq: x.rel ? head - k - x.seq : x.seq,
        })),
        head,
        server_time: c.now,
      });
    if (k === 0) return out(sp.head);
    let res: D1Result[];
    try {
      res = await guardedBatch(db, [
        // 读完以后：空间被关了、设备被撤销了、这批涉及的记录被别人改了 → 整批不做，重读重算
        guard(
          db,
          `NOT EXISTS (SELECT 1 FROM spaces WHERE id = ?1 AND closed = 0)
             OR NOT EXISTS (SELECT 1 FROM devices WHERE space = ?1 AND id = ?2 AND revoked = 0)
             OR EXISTS (SELECT 1 FROM json_each(?3) AS j
                        LEFT JOIN records AS r ON r.space = ?4 AND r.rid = json_extract(j.value, '$.rid')
                        WHERE r.key - (r.space << 40) IS NOT json_extract(j.value, '$.seq'))`,
          space,
          device,
          seen,
          num,
        ),
        // 拿号、记用量：head 往前挪 k
        db
          .prepare(
            `UPDATE spaces SET head = head + ?2, bytes = bytes + ?3, records = records + ?4, tombstones = tombstones + ?5
             WHERE id = ?1 RETURNING head`,
          )
          .bind(space, k, dbytes, drecords, dtomb),
        // 按提交时的用量再查配额（别的设备可能同时推了）
        db
          .prepare(
            `INSERT INTO quota_guard (x) SELECT NULL FROM spaces
             WHERE id = ?1 AND ((?2 > 0 AND bytes > ?3) OR (?4 > 0 AND records > ?5))`,
          )
          .bind(space, dbytes, l.quota_bytes, drecords, l.quota_records),
        // 版本号经过文本写入（CAST），不经过 JS 的 Number；序号 = 新 head − k + 第几条
        db
          .prepare(
            `INSERT INTO records (key, space, rid, ver, device, deleted, size, blob)
             SELECT (?5 << 40) + h.head - ?3 + json_extract(j.value, '$.k'),
                    ?5, json_extract(j.value, '$.rid'),
                    CAST(json_extract(j.value, '$.ver') AS INTEGER), ?2, json_extract(j.value, '$.deleted'),
                    json_extract(j.value, '$.size'), json_extract(j.value, '$.blob')
             FROM (SELECT head FROM spaces WHERE id = ?1) AS h, json_each(?4) AS j WHERE true
             ON CONFLICT(space, rid) DO UPDATE SET key = excluded.key, ver = excluded.ver, device = excluded.device,
               deleted = excluded.deleted, size = excluded.size, blob = excluded.blob`,
          )
          .bind(space, device, k, JSON.stringify([...writes.values()]), num),
      ]);
    } catch (e) {
      if (e instanceof Conflict) {
        stats.conflicts += 1;
        continue;
      }
      if (e instanceof QuotaExceeded)
        throw new ApiError(507, "quota_exceeded", "storage quota exceeded");
      throw e;
    }
    const head = (res[1]!.results[0] as { head: number }).head;
    return out(head);
  }
  throw new Conflict();
}

/** 重试前等一小会儿（随机，免得几个请求一直同时重来）。等待不算 CPU 时间。 */
function backoff(attempt: number): Promise<void> {
  return new Promise((r) =>
    setTimeout(r, Math.random() * 5 * 2 ** Math.min(attempt, 5)),
  );
}

/** 查询串里的非负整数（和 Rust `str::parse::<u64>` 一样：可以带 `+`，不能有别的字符）。 */
function parseUint(v: string, max: bigint): bigint | null {
  if (!/^\+?[0-9]+$/.test(v)) return null;
  const n = BigInt(v.replace(/^\+/, ""));
  return n > max ? null : n;
}

interface PullQuery {
  after: number;
  limit: number;
}

function parsePull(c: Ctx): PullQuery {
  const a = queryParam(c.req.query, "after");
  let after = 0n;
  if (a !== undefined) {
    const n = parseUint(a, 0xffff_ffff_ffff_ffffn);
    if (n === null) throw bad("after must be a number");
    after = n;
  }
  const max = c.cfg.limits.max_pull_records;
  let limit = max;
  const lq = queryParam(c.req.query, "limit");
  if (lq !== undefined) {
    const n = parseUint(lq, 0xffff_ffffn);
    if (n === null) throw bad("limit must be a number");
    limit = Math.min(Math.max(Number(n), 1), max);
  }
  // 序号不超过 2^40（records.key 里的位数），更大的 after 一律什么都拉不到
  return {
    after: after > SEQ_LIMIT ? Number(SEQ_LIMIT) : Number(after),
    limit,
  };
}

/** 拉取：head 和这一页记录在同一批里读，两者是同一时刻的。 */
function pullStatements(
  db: D1Database,
  space: string,
  num: number,
  q: PullQuery,
): D1PreparedStatement[] {
  return [
    db.prepare("SELECT head FROM spaces WHERE id = ?1").bind(space),
    db
      .prepare(
        `SELECT key - (space << 40) AS seq, rid, CAST(ver AS TEXT) AS ver, device, deleted, blob FROM records
         WHERE key > (?1 << 40) + ?2 AND key < ((?1 + 1) << 40) AND +space = ?1 ORDER BY key LIMIT ?3`,
      )
      .bind(num, q.after, q.limit + 1),
  ];
}

function pullResponse(c: Ctx, q: PullQuery, res: D1Result[]): Response {
  const [h, rows] = res;
  const limit = q.limit;
  const list = rows!.results as {
    seq: number;
    rid: string;
    ver: string;
    device: string;
    deleted: number;
    blob: string;
  }[];
  const more = list.length > limit;
  if (more) list.length = limit;
  return json(200, {
    records: list.map((r) => ({
      seq: r.seq,
      rid: r.rid,
      ver: r.ver,
      device: r.device,
      deleted: r.deleted !== 0,
      blob: r.blob,
    })),
    head: (h!.results[0] as { head?: number } | undefined)?.head ?? 0,
    more,
    server_time: c.now,
  });
}
