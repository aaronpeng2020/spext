import {
  createExecutionContext,
  createScheduledController,
  env,
  waitOnExecutionContext,
} from "cloudflare:test";
import { describe, expect, it } from "vitest";
import worker from "../src/index";
import { Conflict, guard, guardedBatch } from "../src/db";
import { stats } from "../src/service";
import {
  b64,
  call,
  config,
  Device,
  fetchRaw,
  freshIp,
  hlc,
  NOW,
  randomHex,
  randomToken,
} from "./helpers";

describe("64-bit versions", () => {
  it("round-trip exactly through D1, including values near 2^62 and 2^63−1", async () => {
    // 「现在」放到很远的将来，这些版本号才不算超前（协议 §4 的上界）
    const now = 2 ** 47 + 5;
    const cfg = config();
    const d = await Device.create({ cfg });
    const vers = [
      (1n << 53n) + 1n, // Number 表示不了
      (1n << 62n) - 1n,
      1n << 62n,
      (1n << 62n) + 12345n,
      (1n << 63n) - 1n,
    ].map(String);
    const rids = vers.map(() => randomHex());
    const r = await d.push(
      vers.map((ver, i) => ({ rid: rids[i]!, ver })),
      { now },
    );
    expect(r.status).toBe(200);
    expect(r.body.results.map((x: { status: string }) => x.status)).toEqual(
      vers.map(() => "stored"),
    );
    const p = await d.pull(0, 100, { now });
    expect(p.body.records.map((x: { ver: string }) => x.ver)).toEqual(vers);
    // 库里存的是 INTEGER，值和文本完全一致
    for (const v of vers) {
      const row = await env.DB.prepare(
        "SELECT typeof(ver) AS t, CAST(ver AS TEXT) AS s, ver = CAST(?2 AS INTEGER) AS eq FROM records WHERE space = (SELECT num FROM spaces WHERE id = ?1) AND ver = CAST(?2 AS INTEGER)",
      )
        .bind(d.space, v)
        .first<{ t: string; s: string; eq: number }>();
      expect(row).toEqual({ t: "integer", s: v, eq: 1 });
    }
    // 比较也按 64 位整数：差 1 的两个大版本号分得清
    const rid = randomHex();
    const big = (1n << 62n) + 1n;
    expect(
      (await d.push([{ rid, ver: String(big) }], { now })).body.results[0]
        .status,
    ).toBe("stored");
    expect(
      (await d.push([{ rid, ver: String(big - 1n) }], { now })).body.results[0]
        .status,
    ).toBe("stale");
    expect(
      (await d.push([{ rid, ver: String(big + 1n) }], { now })).body.results[0]
        .status,
    ).toBe("stored");
    expect(
      (await d.push([{ rid, ver: String(big + 1n) }], { now })).body.results[0]
        .status,
    ).toBe("duplicate");
  });

  it("refuses versions more than a day ahead of the server clock as a whole batch", async () => {
    const d = await Device.create();
    const r = await d.push([
      { rid: randomHex(), ver: hlc(NOW + 3_600_000) },
      { rid: randomHex(), ver: hlc(NOW + 86_400_001) },
    ]);
    expect([r.status, r.body.error]).toEqual([400, "clock_ahead"]);
    expect((await d.status()).body.head).toBe(0);
  });
});

describe("concurrency and atomicity", () => {
  it("a guarded batch rolls back every statement when the guard fires", async () => {
    const d = await Device.create();
    const db = env.DB;
    await expect(
      guardedBatch(db, [
        db
          .prepare("UPDATE spaces SET head = head + 100 WHERE id = ?1")
          .bind(d.space),
        guard(db, "1 = 1"),
      ]),
    ).rejects.toBeInstanceOf(Conflict);
    expect((await d.status()).body.head).toBe(0);
    // 守卫不触发时照常提交
    await guardedBatch(db, [
      guard(db, "1 = 0"),
      db
        .prepare("UPDATE spaces SET head = head + 0 WHERE id = ?1")
        .bind(d.space),
    ]);
  });

  it("a failing statement in the middle of a batch undoes the earlier ones", async () => {
    const d = await Device.create();
    const db = env.DB;
    await expect(
      db.batch([
        db.prepare("UPDATE spaces SET head = 7 WHERE id = ?1").bind(d.space),
        db
          .prepare(
            "INSERT INTO devices (space, id, info, created_at, last_seen) VALUES (?1, ?2, 'x', 0, 0)",
          )
          .bind(d.space, d.device),
      ]),
    ).rejects.toThrow();
    expect((await d.status()).body.head).toBe(0);
  });

  it("devices pushing at the same time get distinct, gap-free sequence numbers", async () => {
    const a = await Device.create();
    const others = Array.from({ length: 5 }, () => a.sibling());
    for (const o of others) expect((await o.register()).status).toBe(200);
    const devices = [a, ...others];
    const per = 4;
    const batches = devices.flatMap((d) =>
      Array.from({ length: per }, (_, i) =>
        d.push(
          Array.from({ length: 3 }, (_, j) => ({
            rid: randomHex(),
            ver: String(1 + i * 3 + j),
          })),
        ),
      ),
    );
    const before = stats.conflicts;
    const results = await Promise.all(batches);
    for (const r of results) expect(r.status, JSON.stringify(r.body)).toBe(200);
    // 推的是不同的记录：守卫一次都不触发，不用重试
    expect(stats.conflicts - before).toBe(0);
    const seqs = results
      .flatMap((r) => r.body.results.map((x: { seq: number }) => x.seq))
      .sort((x, y) => x - y);
    const n = devices.length * per * 3;
    expect(seqs).toEqual(Array.from({ length: n }, (_, i) => i + 1));
    // 每个请求自己的序号是连续的（一批在一个事务里拿号）
    for (const r of results) {
      const s = r.body.results.map((x: { seq: number }) => x.seq);
      expect(s).toEqual([s[0], s[0] + 1, s[0] + 2]);
    }
    const p = await a.pull(0, 1000);
    expect(p.body.records.length).toBe(n);
    expect(p.body.head).toBe(n);
    const st = await a.status();
    expect([st.body.head, st.body.records]).toEqual([n, n]);
  });

  it("concurrent writes to the same record keep the (ver, device) maximum", async () => {
    const a = await Device.create();
    const others = Array.from({ length: 4 }, () => a.sibling());
    for (const o of others) await o.register();
    const all = [a, ...others];
    const rid = randomHex();
    const rs = await Promise.all(
      all.map((d, i) => d.push([{ rid, ver: String(10 + (i % 2)) }])),
    );
    for (const r of rs) expect(r.status).toBe(200);
    const winner = all
      .map((d, i) => ({ dev: d.device, ver: 10 + (i % 2) }))
      .sort(
        (x, y) => x.ver - y.ver || (x.dev < y.dev ? -1 : x.dev > y.dev ? 1 : 0),
      )
      .pop()!;
    const p = await a.pull(0, 10);
    expect(p.body.records.length).toBe(1);
    expect([p.body.records[0].ver, p.body.records[0].device]).toEqual([
      String(winner.ver),
      winner.dev,
    ]);
    const st = await a.status();
    expect(st.body.records).toBe(1);
    // 存下的那几次各拿了一个号，head 等于存下的次数
    const stored = rs.filter(
      (r) => r.body.results[0].status === "stored",
    ).length;
    expect(st.body.head).toBe(stored);
  });

  it("random concurrent pushes to overlapping records converge and keep seqs gap-free", async () => {
    const a = await Device.create();
    const devs = [a, ...Array.from({ length: 3 }, () => a.sibling())];
    for (const d of devs.slice(1)) await d.register();
    const rids = Array.from({ length: 12 }, () => randomHex());
    let seed = 42;
    const rnd = (n: number) => {
      seed = (seed * 1103515245 + 12345) & 0x7fffffff;
      return seed % n;
    };
    const sent: { rid: string; ver: number; dev: string }[] = [];
    const before = stats.conflicts;
    const rs = await Promise.all(
      Array.from({ length: 30 }, () => {
        const d = devs[rnd(devs.length)]!;
        const recs = Array.from({ length: 1 + rnd(5) }, () => ({
          rid: rids[rnd(rids.length)]!,
          ver: String(1 + rnd(6)),
        }));
        for (const r of recs)
          sent.push({ rid: r.rid, ver: Number(r.ver), dev: d.device });
        return d.push(recs);
      }),
    );
    for (const r of rs) expect(r.status, JSON.stringify(r.body)).toBe(200);
    const stored = rs.flatMap((r) =>
      r.body.results
        .filter((x: { status: string }) => x.status === "stored")
        .map((x: { seq: number }) => x.seq),
    );
    stored.sort((x: number, y: number) => x - y);
    const st = await a.status();
    expect(stored).toEqual(
      Array.from({ length: st.body.head }, (_, i) => i + 1),
    );
    // 每个 rid 留下的是发过的 (ver, device) 里最大的
    const p = await a.pull(0, 1000);
    for (const rec of p.body.records as {
      rid: string;
      ver: string;
      device: string;
    }[]) {
      const best = sent
        .filter((x) => x.rid === rec.rid)
        .sort(
          (x, y) =>
            x.ver - y.ver || (x.dev < y.dev ? -1 : x.dev > y.dev ? 1 : 0),
        )
        .pop()!;
      expect([rec.ver, rec.device]).toEqual([String(best.ver), best.dev]);
    }
    expect(p.body.records.length).toBe(new Set(sent.map((x) => x.rid)).size);
    // 这种写同一批记录的并发才会触发守卫（记一下，好知道重试真的走到了）
    console.log(`conflicts retried: ${stats.conflicts - before}`);
  });

  it("concurrent pushes cannot overshoot the quota together", async () => {
    const cfg = config({ QUOTA_BYTES: "1000" });
    const a = await Device.create({ cfg });
    const b = a.sibling();
    await b.register();
    // 每批 600 字节：单独都不超，加起来超
    const batch = () => [
      { rid: randomHex(), ver: "1", blob: b64("y".repeat(600)) },
    ];
    const rs = await Promise.all([
      a.push(batch()),
      b.push(batch()),
      a.push(batch()),
      b.push(batch()),
    ]);
    const codes = rs.map((r) => r.status).sort();
    expect(codes).toEqual([200, 507, 507, 507]);
    const st = await a.status();
    expect([st.body.bytes, st.body.records, st.body.head]).toEqual([600, 1, 1]);
  });

  it("the same rid twice in one push is processed in order", async () => {
    const d = await Device.create();
    const rid = randomHex();
    const r = await d.push([
      { rid, ver: "5" },
      { rid, ver: "4" },
      { rid, ver: "6", deleted: true },
      { rid, ver: "6", deleted: true },
    ]);
    expect(
      r.body.results.map((x: { status: string; seq: number }) => [
        x.status,
        x.seq,
      ]),
    ).toEqual([
      ["stored", 1],
      ["stale", 1],
      ["stored", 2],
      ["duplicate", 2],
    ]);
    const st = await d.status();
    expect([st.body.head, st.body.records, st.body.tombstones]).toEqual([
      2, 1, 1,
    ]);
  });

  it("closing a space while another device pushes leaves nothing behind", async () => {
    const a = await Device.create();
    const b = a.sibling();
    await b.register();
    const pushes = Array.from({ length: 5 }, () =>
      b.push([{ rid: randomHex(), ver: "1" }]),
    );
    const closed = a.req("DELETE", "");
    const rs = await Promise.all([...pushes, closed]);
    for (const r of rs) expect([200, 410, 403]).toContain(r.status);
    const left = await env.DB.prepare(
      "SELECT COUNT(*) AS n FROM records WHERE space = (SELECT num FROM spaces WHERE id = ?1)",
    )
      .bind(a.space)
      .first<{ n: number }>();
    expect(left!.n).toBe(0);
    expect((await b.pull()).status).toBe(410);
  });
});

describe("rate limits", () => {
  it("only failing requests are blocked after repeated auth failures", async () => {
    const cfg = config({ AUTH_FAILURES_PER_IP: "3" });
    const d = await Device.create({ cfg });
    const wrong = new Device(d.space, randomToken(), d.device, d.ip, cfg);
    for (let i = 0; i < 3; i++) expect((await wrong.pull()).status).toBe(401);
    const blocked = await wrong.pull();
    expect([blocked.status, blocked.body.error]).toEqual([429, "rate_limited"]);
    expect(Number(blocked.retryAfter)).toBeGreaterThan(0);
    expect(Number(blocked.retryAfter)).toBeLessThanOrEqual(600);
    // 同一个来源、凭证对的照常放行
    expect((await d.pull()).status).toBe(200);
    // 别的来源不受影响
    expect(
      (
        await new Device(
          d.space,
          randomToken(),
          d.device,
          freshIp(),
          cfg,
        ).pull()
      ).status,
    ).toBe(401);
    // 窗口（10 分钟）过了重新数
    expect((await wrong.pull(0, 10, { now: NOW + 600_000 })).status).toBe(401);
  });

  it("wrong invite codes count as auth failures", async () => {
    const cfg = config({ AUTH_FAILURES_PER_IP: "2" });
    const ip = freshIp();
    for (let i = 0; i < 2; i++) {
      const r = await new Device(
        randomHex(),
        randomToken(),
        randomHex(),
        ip,
        cfg,
      ).register("nope");
      expect([r.status, r.body.error]).toEqual([403, "invite_required"]);
    }
    const r = await new Device(
      randomHex(),
      randomToken(),
      randomHex(),
      ip,
      cfg,
    ).register("nope");
    expect(r.status).toBe(429);
    // 邀请码对的照常能建
    expect(
      (
        await new Device(
          randomHex(),
          randomToken(),
          randomHex(),
          ip,
          cfg,
        ).register()
      ).status,
    ).toBe(200);
  });

  it("requests per space per minute", async () => {
    const cfg = config({ RATE_PER_MINUTE: "5" });
    const d = await Device.create({ cfg }); // 注册算 1 次
    for (let i = 0; i < 4; i++) expect((await d.pull()).status).toBe(200);
    const r = await d.pull();
    expect([r.status, r.body.error]).toEqual([429, "rate_limited"]);
    expect(Number(r.retryAfter)).toBeGreaterThanOrEqual(1);
    expect((await d.pull(0, 10, { now: NOW + 60_000 })).status).toBe(200);
  });

  it("new spaces per IP per hour", async () => {
    const cfg = config({ SPACES_PER_IP_PER_HOUR: "2" });
    const ip = freshIp();
    for (let i = 0; i < 2; i++) await Device.create({ cfg, ip });
    const d = new Device(randomHex(), randomToken(), randomHex(), ip, cfg);
    const r = await d.register();
    expect([r.status, r.body.error]).toEqual([429, "rate_limited"]);
    expect(
      (await d.register("test-invite", { now: NOW + 3_600_000 })).status,
    ).toBe(200);
    // 已有空间加设备不算建空间
    expect((await d.sibling().register()).status).toBe(200);
  });

  it("the scheduled job prunes expired rate windows", async () => {
    const db = env.DB;
    await db
      .prepare(
        "INSERT INTO rate (key, start, n) VALUES ('a:old', ?1, 3), ('a:new', ?2, 3)",
      )
      .bind(Date.now() - 7_200_000, Date.now())
      .run();
    const ctx = createExecutionContext();
    await worker.scheduled(createScheduledController(), env, ctx);
    await waitOnExecutionContext(ctx);
    const keys = await db
      .prepare("SELECT key FROM rate WHERE key IN ('a:old', 'a:new')")
      .all<{ key: string }>();
    expect(keys.results.map((r) => r.key)).toEqual(["a:new"]);
  });
});

describe("quotas and limits", () => {
  it("over-quota pushes store nothing; shrinking pushes still go through", async () => {
    const cfg = config({ QUOTA_BYTES: "100", QUOTA_RECORDS: "3" });
    const d = await Device.create({ cfg });
    const rid = randomHex();
    const blob = (n: number) => b64("x".repeat(n));
    expect((await d.push([{ rid, ver: "1", blob: blob(90) }])).status).toBe(
      200,
    );
    const over = await d.push([
      { rid: randomHex(), ver: "1", blob: blob(5) },
      { rid: randomHex(), ver: "1", blob: blob(6) },
    ]);
    expect([over.status, over.body.error]).toEqual([507, "quota_exceeded"]);
    let st = await d.status();
    expect([st.body.head, st.body.bytes, st.body.records]).toEqual([1, 90, 1]);
    // 改小的那条照样能存
    expect((await d.push([{ rid, ver: "2", blob: blob(10) }])).status).toBe(
      200,
    );
    // 条数上限
    expect(
      (
        await d.push([
          { rid: randomHex(), ver: "1" },
          { rid: randomHex(), ver: "1" },
        ])
      ).status,
    ).toBe(200);
    expect((await d.push([{ rid: randomHex(), ver: "1" }])).body.error).toBe(
      "quota_exceeded",
    );
    st = await d.status();
    expect([
      st.body.records,
      st.body.quota_bytes,
      st.body.quota_records,
    ]).toEqual([3, 100, 3]);
  });

  it("device limit counts only devices that are not revoked, with a cap on all devices", async () => {
    const cfg = config({ MAX_DEVICES: "2" });
    const a = await Device.create({ cfg });
    const b = a.sibling();
    expect((await b.register()).status).toBe(200);
    const c = a.sibling();
    expect((await c.register()).body.error).toBe("too_many_devices");
    // 撤销一台后能再加；撤销的那台不能用同一个 id 回来
    expect((await a.req("DELETE", `/devices/${b.device}`)).status).toBe(200);
    expect((await b.register()).body.error).toBe("device_revoked");
    expect((await c.register()).status).toBe(200);
    // 连撤销的一共不超过 4 倍（8 台）
    await a.req("DELETE", `/devices/${c.device}`);
    let total = 3;
    for (;;) {
      const n = a.sibling();
      const r = await n.register();
      if (r.status !== 200) {
        expect(r.body.error).toBe("too_many_devices");
        break;
      }
      total += 1;
      await a.req("DELETE", `/devices/${n.device}`);
    }
    expect(total).toBe(8);
  });

  it("bodies over the limit are refused before parsing", async () => {
    const d = await Device.create();
    const cfg = config();
    const big = "x".repeat(cfg.limits.max_body_bytes + 1);
    const r = await fetchRaw(`/v1/spaces/${d.space}/push`, {
      method: "POST",
      headers: d.headers(),
      body: big,
    });
    expect(r.status).toBe(413);
    expect(((await r.json()) as { error: string }).error).toBe(
      "payload_too_large",
    );
    // 不带 Content-Length 的流也一样
    const stream = new ReadableStream({
      start(ctrl) {
        for (let i = 0; i < 3; i++)
          ctrl.enqueue(new Uint8Array(cfg.limits.max_body_bytes / 2));
        ctrl.close();
      },
    });
    const r2 = await fetchRaw(`/v1/spaces/${d.space}/push`, {
      method: "POST",
      headers: d.headers(),
      body: stream,
    });
    expect(r2.status).toBe(413);
  });
});

describe("malformed requests", () => {
  it("are 400 and store nothing", async () => {
    const d = await Device.create();
    const rid = randomHex();
    const rec = (o: Record<string, unknown>) =>
      JSON.stringify({
        records: [{ rid, ver: "1", deleted: false, blob: "eA==", ...o }],
      });
    const bodies: [string, string | Uint8Array][] = [
      ["not json", "{"],
      ["empty", ""],
      ["no records", "{}"],
      ["records not array", '{"records":{}}'],
      ["BOM", "﻿" + rec({})],
      ["invalid utf-8", new Uint8Array([0x7b, 0xff, 0x7d])],
      ["bad rid", rec({ rid: "xyz" })],
      ["upper-case rid", rec({ rid: rid.toUpperCase() })],
      ["ver 0", rec({ ver: "0" })],
      ["numeric ver", rec({ ver: 1 })],
      ["negative ver", rec({ ver: "-1" })],
      ["ver > 2^63-1", rec({ ver: "9223372036854775808" })],
      ["ver > 2^64-1", rec({ ver: "18446744073709551616" })],
      [
        "missing deleted",
        JSON.stringify({ records: [{ rid, ver: "1", blob: "eA==" }] }),
      ],
      ["deleted not bool", rec({ deleted: 0 })],
      ["blob not base64", rec({ blob: "!!" })],
      ["blob not canonical", rec({ blob: "eB==" })],
      ["blob unpadded", rec({ blob: "eA" })],
      ["empty blob", rec({ blob: "" })],
      ["record is null", '{"records":[null]}'],
    ];
    for (const [what, body] of bodies) {
      const r = await d.req("POST", "/push", { rawBody: body });
      expect([what, r.status, r.body.error]).toEqual([
        what,
        400,
        "bad_request",
      ]);
    }
    for (const q of [
      "after=abc",
      "after=-1",
      "after=1.5",
      "limit=x",
      "limit=4294967296",
      "after=18446744073709551616",
    ]) {
      const r = await d.req("GET", `/pull?${q}`);
      expect([q, r.status]).toEqual([q, 400]);
    }
    // limit 超过上限按上限，after 很大就是空的
    expect((await d.req("GET", "/pull?limit=4294967295")).status).toBe(200);
    expect(
      (await d.req("GET", "/pull?after=18446744073709551615")).body.records,
    ).toEqual([]);
    for (const h of ["", "not-an-id", randomHex().toUpperCase()]) {
      const r = await d.req("GET", "/pull", { headers: { "Spext-Device": h } });
      expect([h, r.status]).toEqual([h, 400]);
    }
    const reg = await d.req("PUT", `/devices/${randomHex()}`, {
      rawBody: "{}",
    });
    expect(reg.status).toBe(400);
    const regBad = await d.req("PUT", `/devices/${randomHex()}`, {
      body: { info: "!!" },
    });
    expect(regBad.status).toBe(400);
    const regBig = await d.req("PUT", `/devices/${randomHex()}`, {
      body: { info: b64("x".repeat(4097)) },
    });
    expect(regBig.status).toBe(413);
    expect((await d.status()).body.head).toBe(0);
  });

  it("routing, methods and credentials", async () => {
    const d = await Device.create();
    expect((await call("/v1/nope")).status).toBe(404);
    expect((await call("/v1/info", { method: "POST" })).status).toBe(405);
    expect((await call("/healthz")).body).toEqual({ ok: true });
    expect((await d.req("PATCH", "/push")).status).toBe(405);
    expect((await d.req("GET", "/whatever")).status).toBe(404);
    expect(
      (await call(`/v1/spaces/${d.space.toUpperCase()}/pull`)).status,
    ).toBe(404);
    // 凭证格式
    for (const auth of [
      "",
      "Bearer",
      `Basic ${d.auth}`,
      `Bearer ${d.auth}=`,
      `bearer ${d.auth}`,
      `Bearer ${d.auth.slice(1)}`,
    ]) {
      const r = await call(`/v1/spaces/${d.space}/pull`, {
        headers: { Authorization: auth, "Spext-Device": d.device },
      });
      expect([auth, r.status]).toEqual([auth, 401]);
    }
    expect((await d.pull()).status).toBe(200);
  });
});

describe("registration policy", () => {
  it("without an invite code, nobody can create a space unless open registration is set", async () => {
    const closed = config({ INVITE: "" });
    const info = await call("/v1/info", { cfg: closed });
    expect(info.body.invite_required).toBe(true);
    const r = await new Device(
      randomHex(),
      randomToken(),
      randomHex(),
      freshIp(),
      closed,
    ).register(null);
    expect([r.status, r.body.error]).toEqual([403, "invite_required"]);
    expect(r.body.message).toMatch(/INVITE/);
    const open = config({ INVITE: "", OPEN_REGISTRATION: "true" });
    expect((await call("/v1/info", { cfg: open })).body.invite_required).toBe(
      false,
    );
    expect(
      (
        await new Device(
          randomHex(),
          randomToken(),
          randomHex(),
          freshIp(),
          open,
        ).register(null)
      ).status,
    ).toBe(200);
    // 已有的空间加设备不要邀请码
    const d = await Device.create();
    expect(
      (
        await new Device(d.space, d.auth, randomHex(), d.ip, closed).register(
          null,
        )
      ).status,
    ).toBe(200);
  });

  it("info reports the Workers limits", async () => {
    const r = await call("/v1/info");
    expect(r.body).toMatchObject({
      protocols: [1],
      invite_required: true,
      limits: {
        max_body_bytes: 1 << 20,
        max_push_records: 100,
        max_pull_records: 200,
        max_record_bytes: 256 << 10,
      },
    });
    // 低于协议下限的配置会被抬到下限
    const low = config({
      MAX_BODY_BYTES: "10",
      MAX_PUSH_RECORDS: "1",
      MAX_PULL_RECORDS: "1",
      MAX_RECORD_BYTES: "1",
    });
    expect(low.limits).toMatchObject({
      max_body_bytes: 1 << 20,
      max_push_records: 100,
      max_pull_records: 100,
      max_record_bytes: 64 << 10,
    });
  });

  it("the number of open spaces is capped and closed spaces are purged oldest first", async () => {
    // 这个测试文件里已经建了不少空间：上限按现在开着的个数算
    const db = env.DB;
    const open = (await db
      .prepare("SELECT COUNT(*) AS n FROM spaces WHERE closed = 0")
      .first<{ n: number }>())!.n;
    const cfg = config({
      MAX_SPACES: String(open + 1),
      SPACES_PER_IP_PER_HOUR: "100",
      MAX_CLOSED_SPACES: "2",
    });
    const ip = freshIp();
    const a = await Device.create({ cfg, ip });
    const full = await new Device(
      randomHex(),
      randomToken(),
      randomHex(),
      ip,
      cfg,
    ).register();
    expect([full.status, full.body.error]).toEqual([507, "too_many_spaces"]);
    // 关掉一个就又能建；关闭的空间只留最近的 2 个（加上这次建的时候留 1 个）
    const closedSpaces: Device[] = [a];
    expect((await a.req("DELETE", "")).status).toBe(200);
    for (let i = 0; i < 3; i++) {
      const d = await Device.create({ cfg, ip });
      expect((await d.req("DELETE", "", { now: NOW + i + 1 })).status).toBe(
        200,
      );
      closedSpaces.push(d);
    }
    const closedCount = (await db
      .prepare("SELECT COUNT(*) AS n FROM spaces WHERE closed = 1")
      .first<{ n: number }>())!.n;
    expect(closedCount).toBeLessThanOrEqual(2);
    // 最后关的那个还在、还是 410
    expect((await closedSpaces[3]!.pull()).status).toBe(410);
  });

  it("only ciphertext, ids and the credential hash are stored", async () => {
    const d = await Device.create();
    await d.push([{ rid: randomHex(), ver: "1", blob: b64("ciphertext") }]);
    const s = await env.DB.prepare("SELECT * FROM spaces WHERE id = ?1")
      .bind(d.space)
      .first<Record<string, unknown>>();
    expect(JSON.stringify(s)).not.toContain(d.auth);
    expect(String(s!.auth_hash)).toMatch(/^[0-9a-f]{64}$/);
  });
});
