# spext-sync-server：SPEXT 同步的参考服务端

一个可执行文件，数据存在一个 SQLite 文件里。它只存**密文**、记录 id（一串哈希）、版本号、设备 id、删除标记和序号，
看不到词库、历史、模式里的任何内容，也拿不到解密的密钥。协议见 [`docs/sync-protocol.md`](../docs/sync-protocol.md)。

> 本仓库**没有**部署任何公共服务器。下面是自己部署的办法。

## 编译

```bash
cd server
cargo build --release          # 产物 target/release/spext-sync-server（约 3 MB，已 strip）
cargo test                     # 服务端自己的测试、协议一致性、端到端、随机化
```

## 直接运行

```bash
./spext-sync-server --listen 127.0.0.1:8787 --db /var/lib/spext-sync/spext-sync.db
```

| 参数                  | 环境变量                         | 默认              | 说明                                                                                                                                              |
| --------------------- | -------------------------------- | ----------------- | ------------------------------------------------------------------------------------------------------------------------------------------------- |
| `--listen`            | `SPEXT_SYNC_LISTEN`              | `127.0.0.1:8787`  | 监听地址。只在本机，前面放 HTTPS 反向代理。不设邀请码时**只肯**监听回环地址，见下                                                                 |
| `--db`                | `SPEXT_SYNC_DB`                  | `./spext-sync.db` | 数据库文件（旁边会有 `-wal`、`-shm`）                                                                                                             |
| `--invite`            | `SPEXT_SYNC_INVITE`              | 不设              | 设了以后，**新建**同步空间要带这个邀请码（已有空间加设备不用）。公网上建议设                                                                      |
| `--open-registration` | `SPEXT_SYNC_OPEN_REGISTRATION=1` | 关                | 不设邀请码又对外监听（不是 127.0.0.1，例如 Docker 里的 `0.0.0.0`）时必须加这个才启动：任何能连上的人都能建同步空间、占你的存储                    |
| `--trust-proxy`       | `SPEXT_SYNC_TRUST_PROXY=1`       | 关                | 在反向代理后面时打开：用 `X-Forwarded-For` 最后一个地址当客户端 IP（按 IP 限流用）。代理必须**覆盖**这个头（见 nginx 样例），并且服务端只让代理连 |
| `--max-spaces`        |                                  | 1000              | 最多多少个同步空间                                                                                                                                |
| `--quota-mb`          |                                  | 512               | 每个同步空间的存储上限（MB）；另有 200 万条的条数上限                                                                                             |
| `--rate`              |                                  | 600               | 每个同步空间每分钟最多几个请求，超了回 429 + `Retry-After`                                                                                        |
| `--max-devices`       |                                  | 32                | 每个同步空间最多几台设备（不算已撤销的；连撤销的一共最多 4 倍）                                                                                   |
| `--spaces-per-hour`   |                                  | 10                | 每个 IP 每小时最多新建几个同步空间                                                                                                                |
| `--max-connections`   |                                  | 512               | 同时最多几条连接，满了新连接直接关掉                                                                                                              |

其他固定的限制：一个请求体最大 4 MB，一条记录最大 256 KB，一次最多推 500 条、拉 1000 条；
同一个 IP 10 分钟内认证失败 30 次后，到窗口结束前这个 IP **又失败的**请求回 429（凭证对的照常通过，同一个出口 IP 后面的其他人不受影响）；
推送的版本号超前服务器时间一天以上的整批拒收（400 `clock_ahead`）；一条连接最长 10 分钟；关闭的同步空间最多留 10 倍 `--max-spaces` 个，
满了删最早关闭的。客户端从 `GET /v1/info` 读到这些限制，自己按它分批。

**开放注册**：没设 `--invite` 时，任何能连上服务端的人都能建同步空间。所以没设邀请码时服务端只肯监听回环地址
（前面的反向代理决定谁能连）；要对外监听又不设邀请码，必须加 `--open-registration`，启动时会打一行 `WARNING`。

启动后第一行输出是 `spext-sync-server listening on http://地址`。收到 SIGTERM / Ctrl-C 后不再接新连接并退出（正在处理的请求被打断；数据库按事务写，不会写坏，客户端会重试）。
`GET /healthz` 回 `{"ok":true}`，给负载均衡、监控用。

### systemd

```ini
# /etc/systemd/system/spext-sync.service
[Unit]
Description=SPEXT sync server
After=network.target

[Service]
User=spext-sync
ExecStart=/usr/local/bin/spext-sync-server --listen 127.0.0.1:8787 --db /var/lib/spext-sync/spext-sync.db --trust-proxy
Environment=SPEXT_SYNC_INVITE=换成你自己的邀请码
Restart=on-failure
StateDirectory=spext-sync
NoNewPrivileges=true
ProtectSystem=strict
ProtectHome=true
PrivateTmp=true

[Install]
WantedBy=multi-user.target
```

## Docker

在**仓库根目录**构建（要用到 `crates/spext-sync`）：

```bash
docker build -f server/Dockerfile -t spext-sync-server .
docker run -d --name spext-sync --restart unless-stopped \
  -p 127.0.0.1:8787:8787 \
  -v spext-sync-data:/data \
  -e SPEXT_SYNC_INVITE=换成你自己的邀请码 \
  -e SPEXT_SYNC_TRUST_PROXY=1 \
  spext-sync-server
```

容器里监听 `0.0.0.0:8787`，数据在卷 `/data/spext-sync.db`，以非 root 用户运行。端口只映射到宿主机的 127.0.0.1，由宿主机上的反向代理对外。
因为容器里监听的不是回环地址，**不设 `SPEXT_SYNC_INVITE` 时容器不会启动**；确实要开放注册的，加 `-e SPEXT_SYNC_OPEN_REGISTRATION=1`。

## 反向代理和 HTTPS

服务端本身只说 HTTP。**对外一定要走 HTTPS**：凭证（`Authorization: Bearer …`）虽然不能解密数据，
但被人截到就能往你的同步空间里塞垃圾、删你的密文（数据还在各台设备上，但同步会被搅乱）。

### Caddy（自动申请证书）

```caddyfile
sync.example.com {
    request_body {
        max_size 5MB
    }
    reverse_proxy 127.0.0.1:8787
}
```

### nginx

```nginx
server {
    listen 443 ssl http2;
    server_name sync.example.com;
    ssl_certificate     /etc/letsencrypt/live/sync.example.com/fullchain.pem;
    ssl_certificate_key /etc/letsencrypt/live/sync.example.com/privkey.pem;

    client_max_body_size 5m;
    location / {
        proxy_pass http://127.0.0.1:8787;
        proxy_set_header X-Forwarded-For $remote_addr;   # 覆盖，不要用 $proxy_add_x_forwarded_for
        proxy_read_timeout 120s;
    }
}
```

然后在 SPEXT 的同步设置里把服务器地址填成 `https://sync.example.com`。

## 备份、恢复、迁移

- 备份：`sqlite3 /var/lib/spext-sync/spext-sync.db ".backup /backup/spext-sync-$(date +%F).db"`（在线做，不用停服务）。
  备份里也只有密文。服务端开了 `secure_delete`，关闭同步空间后删掉的密文不留在库文件和 WAL 里；但**备份里的还在**，按你的保留策略删旧备份。
- 从备份恢复：停服务、换回文件、启动。比备份新的那部分丢了也没关系：客户端发现服务端的序号比自己记的还小、
  或者自己记下的那一条（锚）换了，会把本机的全部数据重新推一遍（删除标记也一起推，删掉的东西不会复活）。
- 换服务器：在新服务器上起好服务，客户端改地址后重新配对；或者把数据库文件拷过去，地址不变（改 DNS）。

## 它防什么、不防什么

服务端只存密文和这些元数据：同步空间 id（从密钥派生，猜不出密钥）、凭证的 SHA-256、设备 id、
每条记录的 id（带密钥的哈希，看不出是哪个词）、版本号（里面有毫秒时间）、删除标记、密文长度（按 64 字节补齐）、
请求时间和 IP。完整的威胁模型见 [`docs/sync-protocol.md`](../docs/sync-protocol.md) 的「威胁模型」一节。

服务端自己能挡的：别的同步空间的凭证访问不到你的空间（每个请求按空间核对凭证，常数时间比较）；
超大请求、超频、超配额、乱七八糟的请求体都被拒绝；认证失败多的 IP 又失败的请求被暂时挡掉；
每个 IP 建同步空间有限速，开着的、关了的空间数、同时连接数都有上限，限流表本身也有上限；版本号不能超前服务器时间一天以上。
它挡不住的：有服务器 root 权限的人删掉、扣下或回滚你的密文（数据不会泄露，但同步可能停在旧状态，各台设备上的数据不受影响）。
