# SPEXT 同步参考服务端。在仓库根目录构建（要用到 crates/spext-sync）：
#   docker build -f server/Dockerfile -t spext-sync-server .
#   docker run -d --name spext-sync -p 127.0.0.1:8787:8787 -v spext-sync-data:/data spext-sync-server
# 只存密文。对外要放在 HTTPS 反向代理后面，见 server/README.md。

FROM rust:1-slim-bookworm AS build
WORKDIR /src
COPY crates/spext-sync crates/spext-sync
# 只是 server 的开发依赖，cargo 解析依赖时要找得到
COPY crates/spext-core crates/spext-core
COPY server server
RUN cd server && cargo build --release --locked --bin spext-sync-server

FROM debian:bookworm-slim
RUN useradd --system --uid 10001 --home-dir /data spext \
    && mkdir -p /data && chown spext /data
COPY --from=build /src/server/target/release/spext-sync-server /usr/local/bin/spext-sync-server
USER spext
VOLUME /data
ENV SPEXT_SYNC_LISTEN=0.0.0.0:8787 \
    SPEXT_SYNC_DB=/data/spext-sync.db
EXPOSE 8787
STOPSIGNAL SIGTERM
ENTRYPOINT ["/usr/local/bin/spext-sync-server"]
