# SPEXT 同步服务端：Cloudflare Workers + D1 版

和 [`server/`](../README.md) 的 Rust 参考服务端实现**同一个协议**（[`docs/sync-protocol.md`](../../docs/sync-protocol.md)），
给不想自己维护机器的人用：部署在你自己的 Cloudflare 账号里，用免费额度就够一个人或一家人用。
它只存**密文**、记录 id、版本号、设备 id、删除标记、序号和凭证的哈希，拿不到解密的密钥。

> 本仓库**没有**部署任何公共服务器。下面是部署到你自己账号的办法，所有远程操作都要你自己执行。

## 部署

需要：一个 Cloudflare 账号（免费的就行）、Node.js 22 以上。下面的命令都在 `server/workers/` 目录里执行。

```bash
cd server/workers
npm ci                                   # 装依赖（wrangler 等，只装在这个目录里）
npx wrangler login                       # 浏览器里登录你的 Cloudflare 账号

# 1. 建 D1 数据库。--location 是主库放在哪个区域的提示：用户主要在中国大陆、东亚就选 apac
npx wrangler d1 create spext-sync --location apac
#    把输出里的 database_id 填进 wrangler.jsonc 的 d1_databases[0].database_id（替换全 0 的占位符）

# 2. 建表
npx wrangler d1 migrations apply spext-sync --remote

# 3. 设邀请码（新建同步空间时要带它；已有空间加设备不用）。随便生成一个长的：
openssl rand -base64 24
npx wrangler secret put INVITE           # 粘贴上面生成的邀请码

# 4. 部署
npx wrangler deploy                      # 打出 https://spext-sync.<你的子域>.workers.dev
curl https://spext-sync.<你的子域>.workers.dev/v1/info   # 应该看到 {"protocols":[1],...,"invite_required":true}
```

然后在 SPEXT 的同步设置里填服务器地址和邀请码。

**不设邀请码就建不了新空间**：没有 `INVITE` 时，Worker 拒绝新建同步空间（403 `invite_required`，`/v1/info` 里 `invite_required: true`）。
这和参考服务端「不能默认让任何人来占空间」的原则一致——Workers 一部署就在公网上，没有「只听本机」这种状态。
真要开放注册（任何知道地址的人都能建空间、用你的 D1 额度，**不推荐**），把 `wrangler.jsonc` 里的 `OPEN_REGISTRATION` 改成 `"true"` 再部署。

### 用自己的域名（中国大陆用户必看）

`*.workers.dev` 在中国大陆经常连不上或很慢。建议绑一个自己的域名：

1. 域名要托管在 Cloudflare 上（在 Cloudflare 添加站点、把域名的 NS 改到 Cloudflare，免费版就行）。
2. 部署时带上自定义域名（Cloudflare 会自动建 DNS 记录和 HTTPS 证书）：

   ```bash
   npx wrangler deploy --domain sync.example.com
   ```

   或者写进 `wrangler.jsonc` 一劳永逸，同时关掉 `workers.dev` 地址：

   ```jsonc
   "routes": [{ "pattern": "sync.example.com", "custom_domain": true }],
   "workers_dev": false,
   ```

   也可以在 Cloudflare 控制台：Workers & Pages → spext-sync → Settings → Domains & Routes → Add → Custom domain。

3. SPEXT 里的服务器地址填 `https://sync.example.com`。

【推断】绑了自己的域名以后，中国大陆访问仍然走 Cloudflare 的海外节点（没有 ICP 备案用不了 Cloudflare 的中国网络），
速度看线路，不保证稳定；只是不会像 `workers.dev` 那样整个域名被挡。

### 配置

`wrangler.jsonc` 的 `vars`（改完 `npx wrangler deploy` 生效）：

| 变量                     | 默认      | 说明                                                                     |
| ------------------------ | --------- | ------------------------------------------------------------------------ |
| `INVITE`（secret）       | 不设      | 邀请码。用 `wrangler secret put INVITE` 设，不要写进 `vars`              |
| `OPEN_REGISTRATION`      | `"false"` | `"true"`：没设邀请码时也允许任何人建空间（不推荐）                       |
| `MAX_SPACES`             | 20        | 最多几个开着的同步空间（一个同步密钥一个）                               |
| `SPACES_PER_IP_PER_HOUR` | 10        | 每个来源每小时最多新建几个空间                                           |
| `AUTH_FAILURES_PER_IP`   | 30        | 每个来源 10 分钟内认证失败（凭证、邀请码）几次后，**又失败的**请求回 429 |
| `RATE_PER_MINUTE`        | 600       | 每个同步空间每分钟最多几个请求                                           |
| `MAX_BODY_BYTES`         | 1048576   | 一个请求体最大字节数（协议下限 1 MiB）                                   |
| `MAX_RECORD_BYTES`       | 262144    | 一条记录的密文最大字节数                                                 |
| `MAX_PUSH_RECORDS`       | 100       | 一次最多推几条（协议下限 100）                                           |
| `MAX_PULL_RECORDS`       | 200       | 一次最多拉几条                                                           |
| `MAX_DEVICES`            | 32        | 每个空间最多几台设备（不算撤销的；连撤销的一共最多 4 倍）                |
| `QUOTA_BYTES`            | 134217728 | 每个空间的存储上限（密文字节数，128 MiB）                                |
| `QUOTA_RECORDS`          | 500000    | 每个空间最多几条记录（含删除标记）                                       |

请求体、批量比 Rust 版小，是因为免费版每个请求只有 10 ms CPU（见下面「免费额度」）。用 Workers 付费版的可以放宽到
和参考服务端一样（`MAX_BODY_BYTES` 4194304、`MAX_PUSH_RECORDS` 500、`MAX_PULL_RECORDS` 1000），首次同步的请求数少一大半。
低于协议下限的值会被抬到下限。客户端从 `GET /v1/info` 读这些限制，自己按它分批。

## 升级

```bash
git pull
cd server/workers
npm ci
npx wrangler d1 migrations apply spext-sync --remote   # 有新的建表迁移才会执行，没有就什么都不做
npx wrangler deploy
```

升级不影响已有数据和已配对的设备。

## 备份、恢复、清空

```bash
# 备份：导出成 SQL 文件（里面是密文、设备 id、凭证的哈希；没有密钥也解不开，但有元数据，见下）
npx wrangler d1 export spext-sync --remote --output spext-sync-backup.sql

# 恢复到某个时间点（D1 自带的 Time Travel：免费版能回到 7 天内、付费版 30 天内的任何时刻）
npx wrangler d1 time-travel info spext-sync
npx wrangler d1 time-travel restore spext-sync --timestamp 2026-12-01T08:00:00Z
```

从备份恢复以后，客户端会发现服务端「回退」了，自动把本机的数据重新推一遍（协议 §5.5），不会丢数据，删掉的东西也不会复活。

**清空**：

- 只清一个同步空间：在 SPEXT 里「退出同步并清空服务端」（或换密钥，旧空间会被清空关闭）。之后用那把旧密钥的请求一律 410。
- 整个服务端都不要了：`npx wrangler delete`（删 Worker），`npx wrangler d1 delete spext-sync`（删库）。

【读文档】D1 的 Time Travel 会把改动历史留 7 天（免费版）/ 30 天（付费版）：清空、关闭空间以后，密文在这段时间里仍然能被
账号的主人恢复出来（没有密钥照样解不开）。参考服务端用 SQLite 的 `secure_delete` 把删掉的密文立刻清零，这一点 Workers 版做不到。

## 免费额度够用到什么规模

按 `docs/m5.md` 的规模测试（5 万条历史 + 3000 个词，共 54,650 条记录，首次上传约 51 MB）。详细的推算在
[`docs/m5.md`「Workers 版服务端」](../../docs/m5.md#workers-版服务端)。

| 免费额度（每天，UTC 0 点清零） | 5 万条历史的首次同步（上传 + 一台新设备全量下载）  | 日常（3 台设备，每台每分钟同步一次，每天改 200 条） |
| ------------------------------ | -------------------------------------------------- | --------------------------------------------------- |
| Worker 请求 10 万次            | 约 830 次                                          | 约 4,500 次                                         |
| D1 写入 10 万行                | **约 11.2 万行**（超了，见下）                     | 约 1 万行                                           |
| D1 读取 500 万行               | 约 28 万行                                         | 约 3.5 万行                                         |
| D1 存储 5 GB（单库 500 MB）    | 约 73 MB                                           | 每条约 1.3 KB                                       |
| 每个请求 10 ms CPU             | 本机解析一批 100 条 0.4 ms；【推断】线上几毫秒以内 | 更少                                                |

- **一天最多首次上传约 4.9 万条记录**（每条约写 2 行）。历史多于这个数的，第一天传不完：D1 写入额度用完后到 UTC 0 点（北京时间 8 点）前，
  这个账号的 D1 查询都会失败（客户端收到 500，按退避重试），第二天接着传，已经传上去的不用重传。一般用户的历史远少于 5 万条。
  不想等的可以开 Workers 付费版（写入额度按月算、大得多，见 Cloudflare 的 D1 价格页）。
- 一个 D1 库最多 500 MB（免费版）：5 万条历史大约占 73 MB，够 5～6 个这么大的同步空间。每个空间默认上限 128 MiB。
- 日常增量很小：一次没有改动的同步是 1 个请求、写 1～2 行（限流计数、设备最近出现时间，后者一分钟最多写一次）。

## 服务端（也就是 Cloudflare）能看到什么

和协议 §3.5 一样：同步空间 id、设备数和设备 id、每条记录的 rid、版本号里的**毫秒级修改时间**、密文长度、请求的时间和频率、来源 IP。
看不到任何词条、历史、模式、设备名的内容。另外：

- Cloudflare 终止 HTTPS，所以它（和能登录你 Cloudflare 账号的人）能看到请求里的访问凭证（`Authorization`），
  拿着它能删、扣、乱写这个空间（写进去的东西别的设备解不开、会拒收），但**读不到内容**——加密密钥从不离开设备。
- 限流表里存来源 IP（IPv6 按 /64）和时间，最长约 2 小时，定时任务每小时清一次过期的。
- Worker 只在出错时打一行日志（不含请求内容）；Cloudflare 自己的请求日志里有 URL（含空间 id）。
- 删除的密文在 Time Travel 里还留 7 / 30 天（见上）。

## 开发和测试

全部在本机跑，不连 Cloudflare、不需要登录：

```bash
npm ci
npm run check                     # 类型检查、ESLint、Prettier、Worker 自己的测试（vitest，跑在本地的 Workers 运行时里）
npm run conformance               # 用 wrangler dev 的本地模式起 Worker（127.0.0.1:8797），跑协议一致性测试（要 Rust）
scripts/with-local-worker.sh <命令>   # 起本地 Worker、设好 SPEXT_SYNC_TEST_SERVER / SPEXT_SYNC_TEST_INVITE 再跑别的命令
```

两台设备的规模测试（Rust 引擎 + 本地 Worker）：

```bash
cd server
SPEXT_WORKERS_EXTRA_VARS="--var RATE_PER_MINUTE:100000" workers/scripts/with-local-worker.sh sh -c \
  'SPEXT_SYNC_SCALE_SERVER=$SPEXT_SYNC_TEST_SERVER SPEXT_SYNC_SCALE_INVITE=$SPEXT_SYNC_TEST_INVITE \
   cargo test --release --test scale scale_50k -- --ignored --nocapture'
```

代码：`src/index.ts`（入口、请求体上限、定时任务）、`src/service.ts`（路由、认证、注册、推送、拉取）、`src/db.ts`（守卫和限流的 SQL）、
`src/codec.ts`（id、版本号、base64、IP）、`src/config.ts`（配置和默认值）、`migrations/`（建表）。
