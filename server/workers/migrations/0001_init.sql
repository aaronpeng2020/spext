-- SPEXT 同步服务端（Workers + D1）的表。和 server/src/store.rs 的表一一对应，差别：
-- * 密文按收到的标准 base64 文本存（blob TEXT），另存解码后的字节数（size）。拉取时原样返回，不用在 Worker 里重新编码（省 CPU）。
-- * 版本号 ver 是 INTEGER（64 位），进出一律经过文本：写入 CAST(? AS INTEGER)，读出 CAST(ver AS TEXT)，JS 里不经过 Number。
-- * D1 按「写了几行」计费 / 算免费额度，每个索引多算一行，所以索引尽量少：小表用 WITHOUT ROWID（主键就是聚簇索引）；
--   records 的行大（密文约 1.4 KB），用普通的 rowid 表（WITHOUT ROWID 的行超过约 1000 字节就溢出、每条多占一整页，
--   5 万条时库是 242 MB 而不是 80 MB），主键 key =（空间编号 << 40）| 序号：拉取按主键的范围读，不用另建序号索引；
--   按 rid 找记录走 records_rid。新存一条记录写 2 行（表 + records_rid）。
-- * rate 是限流计数（认证失败、建空间、每个空间每分钟的请求），cas_guard 是写入批次的乐观并发检查（见 src/db.ts）。

CREATE TABLE spaces (
    id TEXT PRIMARY KEY,
    num INTEGER NOT NULL UNIQUE CHECK (num > 0 AND num < 4194304),  -- 空间编号，records.key 的高位
    auth_hash TEXT NOT NULL,           -- SHA-256(auth) 的十六进制，比较时常数时间
    created_at INTEGER NOT NULL,
    closed INTEGER NOT NULL DEFAULT 0,
    closed_at INTEGER NOT NULL DEFAULT 0,
    head INTEGER NOT NULL DEFAULT 0,
    bytes INTEGER NOT NULL DEFAULT 0,
    records INTEGER NOT NULL DEFAULT 0,
    tombstones INTEGER NOT NULL DEFAULT 0
) WITHOUT ROWID;

CREATE TABLE devices (
    space TEXT NOT NULL,
    id TEXT NOT NULL,
    info TEXT NOT NULL,                -- 加密的设备信息，标准 base64
    created_at INTEGER NOT NULL,
    last_seen INTEGER NOT NULL,
    revoked INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (space, id)
) WITHOUT ROWID;

CREATE TABLE records (
    key INTEGER PRIMARY KEY,           -- (空间编号 << 40) | 序号
    space INTEGER NOT NULL,            -- 空间编号（spaces.num）
    rid TEXT NOT NULL,
    ver INTEGER NOT NULL,
    device TEXT NOT NULL,
    deleted INTEGER NOT NULL,
    size INTEGER NOT NULL,             -- 密文解码后的字节数（配额按它算）
    blob TEXT NOT NULL,                -- 密文，标准 base64（带补齐）
    CHECK ((key >> 40) = space)        -- 序号不会溢出到别的空间
);
CREATE UNIQUE INDEX records_rid ON records (space, rid);

CREATE TABLE rate (
    key TEXT PRIMARY KEY,              -- "s:<空间>"、"a:<IP>"、"c:<IP>"
    start INTEGER NOT NULL,            -- 窗口开始（毫秒）
    n INTEGER NOT NULL
) WITHOUT ROWID;

-- 永远是空的。写入批次的第一句在「读到的状态已经变了」时往这里插 NULL，违反 NOT NULL，整批回滚。
CREATE TABLE cas_guard (x INTEGER NOT NULL);
-- 同上，推送那一批里按提交时的用量查配额，超了往这里插 NULL。
CREATE TABLE quota_guard (x INTEGER NOT NULL);
