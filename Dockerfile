# 运行态镜像：只装二进制，不编译。
#
# 约定：构建前先在宿主机完成前端构建与 release 编译
#   cd frontend && pnpm build && cd ..
#   cargo build --release
# 然后：
#   docker build -t lumina:local .
#   docker run -d -p 3000:3000 -v lumina-data:/data --name lumina lumina:local
#
# ⚠️ 基础镜像二选一，取决于二进制的链接方式：
#   statically linked（musl）→ alpine:3.20
#   动态链接（gnu）        → debian:bookworm-slim（glibc 2.36）
# 用 mismatched base 的典型症状是启动时报
#   /lib64/ld-linux-x86-64.so.2: not found 或 GLIBC_2.xx not found

FROM alpine:3.20

# 数据目录固定到 /data。容器内不写相对路径 ——
# macOS/.app 与 Windows/Program Files 只读的教训同样适用于容器。
ENV HOME=/data
ENV AGENT_DATA_DIR=/data
ENV PORT=3000
# 容器里没有浏览器，启动时不要去尝试拉起
ENV LUMINA_OPEN_BROWSER=0

# 非 root 运行。uid/gid 固定，方便宿主机绑定时对齐权限。
RUN mkdir -p /data \
    && chown 10001:10001 /data

COPY target/x86_64-unknown-linux-musl/release/lumina /usr/local/bin/lumina

WORKDIR /data
USER 10001:10001

EXPOSE 3000

# 命名卷：providers.yaml 与 lumina.db 都落在这里，容器重建不丢。
VOLUME ["/data"]

ENTRYPOINT ["/usr/local/bin/lumina"]
