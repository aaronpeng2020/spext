// 每种请求在 D1 里读、写多少行（D1 按这个计费 / 算免费额度）。用本地 D1 返回的 meta.rows_read / rows_written 实测，
// 结果写进 docs/m5.md「Workers 版服务端」的额度估算。
import { env } from "cloudflare:test";
import { describe, expect, it } from "vitest";
import { handle } from "../src/service";
import { b64, config, NOW, randomHex, randomToken } from "./helpers";

interface Meter {
  read: number;
  written: number;
  calls: number;
}

/** 包一层 D1：数每次调用返回的 rows_read / rows_written 和到 D1 的往返次数。 */
function metered(db: D1Database): { db: D1Database; m: Meter } {
  const m: Meter = { read: 0, written: 0, calls: 0 };
  const add = (
    meta: { rows_read?: number; rows_written?: number } | undefined,
  ) => {
    m.read += meta?.rows_read ?? 0;
    m.written += meta?.rows_written ?? 0;
  };
  const real = new WeakMap<object, D1PreparedStatement>();
  const wrap = (st: D1PreparedStatement): D1PreparedStatement => {
    const p = new Proxy(st, {
      get(t, k) {
        if (k === "bind") return (...a: unknown[]) => wrap(t.bind(...a));
        if (k === "first")
          return async () => {
            m.calls += 1;
            const r = await t.all();
            add(r.meta);
            return r.results[0] ?? null;
          };
        if (k === "run" || k === "all")
          return async () => {
            m.calls += 1;
            const r = await t.all();
            add(r.meta);
            return r;
          };
        const v = Reflect.get(t, k) as unknown;
        return typeof v === "function" ? v.bind(t) : v;
      },
    });
    real.set(p, st);
    return p;
  };
  const proxy = {
    prepare: (q: string) => wrap(db.prepare(q)),
    batch: async (sts: D1PreparedStatement[]) => {
      m.calls += 1;
      const rs = await db.batch(sts.map((s) => real.get(s) ?? s));
      for (const r of rs) add(r.meta);
      return rs;
    },
  } as unknown as D1Database;
  return { db: proxy, m };
}

describe("D1 rows read / written per request (local mode)", () => {
  it("measures the common requests", async () => {
    const cfg = config();
    const space = randomHex();
    const auth = randomToken();
    const device = randomHex();
    const ip = "192.0.2.77";
    let now = NOW;
    const run = async (
      method: string,
      rest: string,
      body?: unknown,
      extra: Record<string, string> = {},
    ) => {
      const { db, m } = metered(env.DB);
      now += 61_000; // 每次都过一分钟：最近出现时间每次都要写（最坏情况），限流窗口也每次重开
      const r = await handle(
        db,
        cfg,
        {
          method,
          path: `/v1/spaces/${space}${rest.split("?")[0]}`,
          query: rest.includes("?") ? rest.split("?")[1]! : "",
          headers: new Headers({
            Authorization: `Bearer ${auth}`,
            "Spext-Device": device,
            ...extra,
          }),
          body: new TextEncoder().encode(
            body === undefined ? "" : JSON.stringify(body),
          ),
          ip,
        },
        now,
      );
      expect(r.status, `${method} ${rest}: ${await r.clone().text()}`).toBe(
        200,
      );
      return m;
    };
    const rows: Record<string, Meter> = {};
    rows["register (new space)"] = await run(
      "PUT",
      `/devices/${device}`,
      { info: b64("info") },
      { "Spext-Invite": "test-invite" },
    );
    const blob = b64("x".repeat(1000)); // 和真实的一条差不多大
    const rids = Array.from({ length: 100 }, () => randomHex());
    rows["push 100 new"] = await run("POST", "/push", {
      records: rids.map((rid) => ({ rid, ver: "1", deleted: false, blob })),
    });
    rows["push 100 updates"] = await run("POST", "/push", {
      records: rids.map((rid) => ({ rid, ver: "2", deleted: false, blob })),
    });
    rows["push 100 duplicates"] = await run("POST", "/push", {
      records: rids.map((rid) => ({ rid, ver: "2", deleted: false, blob })),
    });
    rows["push 1 update"] = await run("POST", "/push", {
      records: [{ rid: rids[0], ver: "3", deleted: false, blob }],
    });
    rows["pull 100"] = await run("GET", "/pull?after=0&limit=200");
    rows["pull nothing new"] = await run("GET", "/pull?after=201&limit=200");
    rows["status"] = await run("GET", "");
    rows["devices"] = await run("GET", "/devices");
    for (const [k, v] of Object.entries(rows)) {
      console.log(
        `${k.padEnd(22)} read ${String(v.read).padStart(4)}  written ${String(v.written).padStart(4)}  D1 calls ${v.calls}`,
      );
    }

    // 新存一条 ≈ 写 2 行（表 + records_rid），外加每次请求固定的几行（限流计数、最近出现时间、空间的用量）
    expect(rows["push 100 new"]!.written).toBeLessThanOrEqual(2 * 100 + 5);
    expect(rows["push 100 updates"]!.written).toBeLessThanOrEqual(3 * 100 + 5);
    expect(rows["push 100 duplicates"]!.written).toBeLessThanOrEqual(5);
    // 拉一页读的行数 ≈ 这一页的条数
    expect(rows["pull 100"]!.read).toBeLessThanOrEqual(100 + 10);
    expect(rows["pull nothing new"]!.read).toBeLessThanOrEqual(10);
    // 到 D1 的往返：推送 3 次（认证、限流 + 快照、写），拉取 2 次
    expect(rows["push 100 new"]!.calls).toBe(3);
    expect(rows["pull 100"]!.calls).toBe(2);
  });
});
