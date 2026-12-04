#!/usr/bin/env bash
# 在本机起一个 Worker（wrangler dev 的本地模式，D1 用临时目录里的本地 SQLite），只听 127.0.0.1，
# 设好 SPEXT_SYNC_TEST_SERVER / SPEXT_SYNC_TEST_INVITE 后执行给的命令，结束时按进程号停掉 Worker 并确认它退出了。
# 不登录 Cloudflare、不碰任何远程资源。
#
#   scripts/with-local-worker.sh                       # 默认：跑一致性测试
#   scripts/with-local-worker.sh <命令> [参数…]         # 例如规模测试
#
# 端口默认 8797（不用 wrangler 的默认 8787，免得和别的项目撞上），可用 SPEXT_WORKERS_PORT 改。
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
repo="$(cd "$here/../.." && pwd)"
port="${SPEXT_WORKERS_PORT:-8797}"
inspector="${SPEXT_WORKERS_INSPECTOR_PORT:-$((port + 500))}"
invite="local-test-invite"
state="$(mktemp -d "${TMPDIR:-/tmp}/spext-workers.XXXXXX")"
log="$state/wrangler.log"
wrangler="$here/node_modules/.bin/wrangler"
export WRANGLER_SEND_METRICS=false

if curl -s -o /dev/null "http://127.0.0.1:$port/" 2>/dev/null; then
  echo "port $port is already in use; set SPEXT_WORKERS_PORT" >&2
  exit 1
fi

cd "$here"
"$wrangler" d1 migrations apply spext-sync --local --persist-to "$state" >"$state/migrate.log" 2>&1 ||
  { cat "$state/migrate.log" >&2; exit 1; }

# 一致性测试会建二十来个空间、都从 127.0.0.1 来：放宽空间数和每小时建空间的限速（和对参考服务端跑时加 --spaces-per-hour 一样）
"$wrangler" dev --local --ip 127.0.0.1 --port "$port" --inspector-ip 127.0.0.1 --inspector-port "$inspector" \
  --persist-to "$state" --show-interactive-dev-session=false --log-level warn \
  --var "INVITE:$invite" --var MAX_SPACES:1000 --var SPACES_PER_IP_PER_HOUR:1000 ${SPEXT_WORKERS_EXTRA_VARS:-} \
  >"$log" 2>&1 &
pid=$!

stop() {
  if kill -0 "$pid" 2>/dev/null; then
    kill -TERM "$pid" 2>/dev/null || true
    for _ in $(seq 1 50); do
      kill -0 "$pid" 2>/dev/null || break
      sleep 0.2
    done
    kill -0 "$pid" 2>/dev/null && kill -KILL "$pid" 2>/dev/null || true
  fi
  # 确认端口已经没人听了（wrangler 退出时会带走它起的 workerd）
  for _ in $(seq 1 50); do
    curl -s -o /dev/null "http://127.0.0.1:$port/healthz" 2>/dev/null || break
    sleep 0.2
  done
  if curl -s -o /dev/null "http://127.0.0.1:$port/healthz" 2>/dev/null; then
    echo "warning: something still listens on 127.0.0.1:$port after stopping wrangler (pid $pid)" >&2
  else
    echo "local worker (pid $pid) stopped" >&2
  fi
  rm -rf "$state"
}
trap stop EXIT

for i in $(seq 1 150); do
  if curl -sf "http://127.0.0.1:$port/healthz" >/dev/null 2>&1; then break; fi
  if ! kill -0 "$pid" 2>/dev/null; then
    cat "$log" >&2
    echo "wrangler dev exited early" >&2
    exit 1
  fi
  if [ "$i" = 150 ]; then
    cat "$log" >&2
    echo "local worker did not come up on 127.0.0.1:$port" >&2
    exit 1
  fi
  sleep 0.2
done
echo "local worker (pid $pid) on http://127.0.0.1:$port" >&2

export SPEXT_SYNC_TEST_SERVER="http://127.0.0.1:$port"
export SPEXT_SYNC_TEST_INVITE="$invite"
export SPEXT_WORKERS_STATE="$state"
status=0
if [ "$#" -eq 0 ]; then
  (cd "$repo/crates/spext-sync" && cargo test --test conformance -- --nocapture) || status=$?
else
  "$@" || status=$?
fi
if [ "$status" -ne 0 ]; then
  echo "--- wrangler log (last 40 lines) ---" >&2
  tail -40 "$log" >&2
fi
exit "$status"
