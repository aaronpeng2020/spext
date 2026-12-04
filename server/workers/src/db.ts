// D1 的读写。所有查询都用参数绑定，所有关于记录和设备的查询都带空间条件。
//
// 并发和原子性（依据见 docs/m5.md「Workers 版服务端」）：
// - D1 的 batch() 在一个 SQLite 事务里按顺序执行，任何一句出错整批不生效；一个库是单线程的，一次只执行一个查询 / 一批。
// - D1 没有跨调用的交互式事务（不能 BEGIN、读、算、再写、COMMIT），两次调用之间别的请求可能写进来。
// - 所以写入用乐观并发：先读一批（一个事务里的一致快照），在 JS 里照参考服务端的逻辑算出结果，
//   再发一批写；写的第一句是「守卫」：决定结果的状态（空间是否关闭、设备是否撤销、这批涉及的记录）变了，
//   它就往 cas_guard 插一个 NULL，违反 NOT NULL，整批回滚，调用方重读重算。
// - 推送的序号不在 JS 里算：写入那一批里先 `head = head + k`，记录的序号按「新 head − k + 第几条」现算。
//   一批在一个事务里执行、库又是单线程的，两台设备同时推送拿到的是两段不重叠、首尾相接的序号；
//   推的是不同的记录时守卫不会触发，不用重试。配额也在这一批里按提交时的用量再查一次（quota_guard）。

export class Conflict extends Error {
  constructor() {
    super("concurrent write; retry");
  }
}

/** 守卫语句：`cond` 为真（状态变了）时让整批失败。 */
export function guard(
  db: D1Database,
  cond: string,
  ...params: unknown[]
): D1PreparedStatement {
  return db
    .prepare(`INSERT INTO cas_guard (x) SELECT NULL WHERE ${cond}`)
    .bind(...params);
}

/** 写入那一批里按提交时的用量查配额，超了（quota_guard 插 NULL）。 */
export class QuotaExceeded extends Error {
  constructor() {
    super("quota exceeded");
  }
}

/** 执行一批带守卫的写；守卫触发时抛 [`Conflict`]，配额守卫触发时抛 [`QuotaExceeded`]。都是整批回滚。 */
export async function guardedBatch(
  db: D1Database,
  stmts: D1PreparedStatement[],
): Promise<D1Result[]> {
  try {
    return await db.batch(stmts);
  } catch (e) {
    const msg = String(e instanceof Error ? e.message : e);
    if (msg.includes("cas_guard")) throw new Conflict();
    if (msg.includes("quota_guard")) throw new QuotaExceeded();
    throw e;
  }
}

export interface SpaceRow {
  /** 空间编号：records 表里用它（key 的高位） */
  num: number;
  auth_hash: string;
  closed: number;
  head: number;
  bytes: number;
  records: number;
  tombstones: number;
}

export function selectSpace(
  db: D1Database,
  space: string,
): D1PreparedStatement {
  return db
    .prepare(
      "SELECT num, auth_hash, closed, head, bytes, records, tombstones FROM spaces WHERE id = ?1",
    )
    .bind(space);
}

export interface DeviceRow {
  id: string;
  info: string;
  created_at: number;
  last_seen: number;
  revoked: number;
}

export function selectDevice(
  db: D1Database,
  space: string,
  device: string,
): D1PreparedStatement {
  return db
    .prepare(
      "SELECT id, info, created_at, last_seen, revoked FROM devices WHERE space = ?1 AND id = ?2",
    )
    .bind(space, device);
}

export function selectDevices(
  db: D1Database,
  space: string,
): D1PreparedStatement {
  return db
    .prepare(
      "SELECT id, info, created_at, last_seen, revoked FROM devices WHERE space = ?1 ORDER BY created_at, id",
    )
    .bind(space);
}

// ---- 限流 ----
//
// 固定窗口计数，存在 D1 的 rate 表里（和参考服务端 limiter.rs 的语义一样）：窗口里已经到上限就「挡住」并且不再计数
// （挡住时不写库，免得被挡的请求还在消耗写入额度）；窗口过了从 1 重新数。

export interface Hit {
  blocked: boolean;
  /** 挡住时要等几秒 */
  retryAfter: number;
}

/** 这一次算不算超了；没超就记一次。返回两句，放进调用方的 batch 里（第二句读窗口开始时间）。 */
export function rateStatements(
  db: D1Database,
  key: string,
  now: number,
  windowMs: number,
  limit: number,
): [D1PreparedStatement, D1PreparedStatement] {
  return [
    db
      .prepare(
        `INSERT INTO rate (key, start, n) VALUES (?1, ?2, 1)
         ON CONFLICT(key) DO UPDATE SET
           n = CASE WHEN ?2 - start >= ?3 THEN 1 ELSE n + 1 END,
           start = CASE WHEN ?2 - start >= ?3 THEN ?2 ELSE start END
         WHERE ?2 - start >= ?3 OR n < ?4
         RETURNING n`,
      )
      .bind(key, now, windowMs, limit),
    db.prepare("SELECT start FROM rate WHERE key = ?1").bind(key),
  ];
}

/** 解读 [`rateStatements`] 的两个结果。 */
export function rateResult(
  hit: D1Result,
  start: D1Result,
  now: number,
  windowMs: number,
): Hit {
  if (hit.results.length > 0) return { blocked: false, retryAfter: 0 };
  const s = (start.results[0] as { start?: number } | undefined)?.start ?? now;
  return {
    blocked: true,
    retryAfter: Math.max(1, Math.ceil((s + windowMs - now) / 1000)),
  };
}

export async function rateHit(
  db: D1Database,
  key: string,
  now: number,
  windowMs: number,
  limit: number,
): Promise<Hit> {
  const [a, b] = await db.batch(rateStatements(db, key, now, windowMs, limit));
  return rateResult(a!, b!, now, windowMs);
}

/** 清掉过期的限流窗口（定时任务调；最长的窗口是一小时）。 */
export async function pruneRate(db: D1Database, now: number): Promise<number> {
  const r = await db
    .prepare("DELETE FROM rate WHERE start < ?1")
    .bind(now - 3_600_000)
    .run();
  return r.meta.changes ?? 0;
}
