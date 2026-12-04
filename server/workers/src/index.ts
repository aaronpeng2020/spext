// SPEXT 同步服务端的 Cloudflare Workers 版（D1 存储）。协议：docs/sync-protocol.md；Rust 参考实现：server/。

import { type Env, loadConfig } from "./config";
import { pruneRate } from "./db";
import { ApiError, errorResponse, handle } from "./service";

export type { Env } from "./config";

/** 读请求体，最多 `max` 字节；超了返回 null。先看 Content-Length，不等发完就拒。 */
async function readBody(req: Request, max: number): Promise<Uint8Array | null> {
  const declared = req.headers.get("content-length");
  if (declared !== null && /^[0-9]+$/.test(declared) && Number(declared) > max)
    return null;
  if (!req.body) return new Uint8Array(0);
  const reader = req.body.getReader();
  const chunks: Uint8Array[] = [];
  let total = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    total += value.byteLength;
    if (total > max) {
      await reader.cancel();
      return null;
    }
    chunks.push(value);
  }
  const out = new Uint8Array(total);
  let off = 0;
  for (const c of chunks) {
    out.set(c, off);
    off += c.byteLength;
  }
  return out;
}

export async function serve(
  request: Request,
  env: Env,
  now: number,
): Promise<Response> {
  const cfg = loadConfig(env);
  const body = await readBody(request, cfg.limits.max_body_bytes);
  if (body === null)
    return errorResponse(
      new ApiError(413, "payload_too_large", "request body too large"),
    );
  const url = new URL(request.url);
  return handle(
    env.DB,
    cfg,
    {
      method: request.method,
      path: url.pathname,
      query: url.search.startsWith("?") ? url.search.slice(1) : url.search,
      headers: request.headers,
      body,
      // Cloudflare 自己填的来源地址，客户端伪造不了（它会覆盖请求里带的同名头）
      ip: request.headers.get("cf-connecting-ip") ?? "unknown",
    },
    now,
  );
}

export default {
  fetch(request: Request, env: Env): Promise<Response> {
    return serve(request, env, Date.now());
  },
  // 每小时清一次过期的限流窗口
  async scheduled(
    _controller: ScheduledController,
    env: Env,
    _ctx: ExecutionContext,
  ): Promise<void> {
    await pruneRate(env.DB, Date.now());
  },
} satisfies ExportedHandler<Env>;
