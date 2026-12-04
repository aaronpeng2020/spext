import { cloudflareTest, readD1Migrations } from "@cloudflare/vitest-plugin";
import { defineConfig } from "vitest/config";

// 测试跑在本机的 Workers 运行时（Miniflare / workerd）里，D1 是本地 SQLite，不连 Cloudflare。
export default defineConfig(async () => {
  const migrations = await readD1Migrations("migrations");
  return {
    plugins: [
      cloudflareTest({
        wrangler: { configPath: "./wrangler.jsonc" },
        miniflare: {
          // 测试会建很多空间：默认的 20 个不够
          bindings: {
            TEST_MIGRATIONS: migrations,
            INVITE: "test-invite",
            MAX_SPACES: "100000",
          },
        },
      }),
    ],
    test: { setupFiles: ["./test/apply-migrations.ts"] },
  };
});
