import { env } from "cloudflare:test";
import { type Env, loadConfig, type Config } from "../src/config";
import { serve } from "../src/index";
import { handle } from "../src/service";

/** 2026-06 左右的毫秒时间：测试里的「现在」。 */
export const NOW = 1_780_000_000_000;

export function config(over: Partial<Env> = {}): Config {
  return loadConfig({ ...env, ...over } as Env);
}

export function randomHex(): string {
  const b = crypto.getRandomValues(new Uint8Array(16));
  return [...b].map((x) => x.toString(16).padStart(2, "0")).join("");
}

export function randomToken(): string {
  const b = crypto.getRandomValues(new Uint8Array(32));
  return btoa(String.fromCharCode(...b))
    .replace(/\+/g, "-")
    .replace(/\//g, "_")
    .replace(/=+$/, "");
}

export const b64 = (s: string) => btoa(s);

/** HLC：毫秒 << 16 | 计数 */
export const hlc = (ms: number, counter = 0) =>
  ((BigInt(ms) << 16n) | BigInt(counter)).toString();

let ipCounter = 0;
/** 每个测试用不同的来源地址，限流计数互不影响。 */
export function freshIp(): string {
  ipCounter += 1;
  return `198.51.${(ipCounter >> 8) & 255}.${ipCounter & 255}`;
}

export interface Res {
  status: number;
  body: any; // eslint-disable-line @typescript-eslint/no-explicit-any
  retryAfter: string | null;
}

export interface CallOpts {
  method?: string;
  body?: unknown;
  rawBody?: Uint8Array | string;
  headers?: Record<string, string>;
  now?: number;
  cfg?: Config;
  ip?: string;
}

/** 直接调 handle（可以指定「现在」和配置）。 */
export async function call(path: string, o: CallOpts = {}): Promise<Res> {
  const [p, q = ""] = path.split("?");
  const raw =
    o.rawBody !== undefined
      ? typeof o.rawBody === "string"
        ? new TextEncoder().encode(o.rawBody)
        : o.rawBody
      : o.body !== undefined
        ? new TextEncoder().encode(JSON.stringify(o.body))
        : new Uint8Array(0);
  const r = await handle(
    env.DB,
    o.cfg ?? config(),
    {
      method: o.method ?? "GET",
      path: p!,
      query: q,
      headers: new Headers(o.headers ?? {}),
      body: raw,
      ip: o.ip ?? "203.0.113.1",
    },
    o.now ?? NOW,
  );
  return {
    status: r.status,
    body: await r.json(),
    retryAfter: r.headers.get("Retry-After"),
  };
}

/** 走完整的 fetch 入口（含请求体上限）。 */
export async function fetchRaw(
  path: string,
  init: RequestInit = {},
  now = NOW,
): Promise<Response> {
  return serve(
    new Request(`http://local.test${path}`, init),
    env as unknown as Env,
    now,
  );
}

/** 一个同步空间里的一台设备。 */
export class Device {
  constructor(
    public space: string,
    public auth: string,
    public device: string = randomHex(),
    public ip: string = freshIp(),
    public cfg?: Config,
  ) {}

  static async create(
    o: { cfg?: Config; ip?: string; invite?: string | null } = {},
  ): Promise<Device> {
    const d = new Device(
      randomHex(),
      randomToken(),
      randomHex(),
      o.ip ?? freshIp(),
      o.cfg,
    );
    const r = await d.register(
      o.invite === undefined ? "test-invite" : o.invite,
    );
    if (r.status !== 200)
      throw new Error(`register: ${r.status} ${JSON.stringify(r.body)}`);
    return d;
  }

  /** 同一个空间的另一台设备（还没注册）。 */
  sibling(): Device {
    return new Device(this.space, this.auth, randomHex(), this.ip, this.cfg);
  }

  headers(extra: Record<string, string> = {}): Record<string, string> {
    return {
      Authorization: `Bearer ${this.auth}`,
      "Spext-Device": this.device,
      ...extra,
    };
  }

  req(method: string, rest: string, o: CallOpts = {}): Promise<Res> {
    return call(`/v1/spaces/${this.space}${rest}`, {
      method,
      cfg: this.cfg,
      ip: this.ip,
      ...o,
      headers: this.headers(o.headers),
    });
  }

  register(
    invite: string | null = "test-invite",
    o: CallOpts = {},
  ): Promise<Res> {
    return this.req("PUT", `/devices/${this.device}`, {
      body: { info: b64("device-info") },
      headers: invite === null ? {} : { "Spext-Invite": invite },
      ...o,
    });
  }

  push(
    records: { rid: string; ver: string; deleted?: boolean; blob?: string }[],
    o: CallOpts = {},
  ): Promise<Res> {
    return this.req("POST", "/push", {
      body: {
        records: records.map((r) => ({
          rid: r.rid,
          ver: r.ver,
          deleted: r.deleted ?? false,
          blob: r.blob ?? b64(`blob-${r.rid}-${r.ver}`),
        })),
      },
      ...o,
    });
  }

  pull(after = 0, limit = 1000, o: CallOpts = {}): Promise<Res> {
    return this.req("GET", `/pull?after=${after}&limit=${limit}`, o);
  }

  status(o: CallOpts = {}): Promise<Res> {
    return this.req("GET", "", o);
  }
}
