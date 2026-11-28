#!/usr/bin/env bash
# 把构建好的 lumina 打进一个小镜像并跑起来。
#
# 设计要点：
#   - 配置与数据库落在**命名卷**里，容器重建不丢；
#   - 镜像只装二进制，不装任何运行时依赖（musl 静态版就是为零依赖）；
#   - 端口可改，默认 3000。
#
# 用法：
#   ./scripts/docker-run.sh              # 构建镜像并启动
#   ./scripts/docker-run.sh stop         # 停掉
#   ./scripts/docker-run.sh logs         # 看日志
#   ./scripts/docker-run.sh rm           # 停掉并删除容器 + 数据卷

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

IMAGE="lumina:local"
CONTAINER="lumina-local"
VOLUME="lumina-data"
PORT="${PORT:-3000}"
ARCH="${ARCH:-x86_64-unknown-linux-musl}"
TARBALL="$ROOT/dist/lumina-${ARCH}.tar.gz"

case "${1:-up}" in
  stop)
    docker stop "$CONTAINER" > /dev/null 2>&1 || true
    echo "已停止 $CONTAINER"
    exit 0
    ;;
  logs)
    docker logs -f "$CONTAINER"
    exit 0
    ;;
  rm)
    docker rm -f "$CONTAINER" > /dev/null 2>&1 || true
    docker volume rm -f "$VOLUME" > /dev/null 2>&1 || true
    echo "已删除容器 $CONTAINER 和数据卷 $VOLUME"
    exit 0
    ;;
  up) ;;
  *)
    echo "用法：$0 [up|stop|logs|rm]" >&2
    exit 1
    ;;
esac

if [ ! -f "$TARBALL" ]; then
  echo "找不到产物：$TARBALL" >&2
  echo "先跑：./scripts/docker-build.sh musl" >&2
  exit 1
fi

# ── 准备构建上下文 ──────────────────────────────────────────────────────

BUILD_CTX="$(mktemp -d)"
trap 'rm -rf "$BUILD_CTX"' EXIT

tar -xzf "$TARBALL" -C "$BUILD_CTX"

cat > "$BUILD_CTX/Dockerfile" <<'DOCKERFILE'
# musl 静态二进制，不需要任何运行库；用 alpine 只为要一个极小的 base。
FROM alpine:3.20

# 程序内部的“系统数据目录”走 $HOME/.local/share/lumina。
# 在容器里 HOME 必然存在且可写，不去写相对路径。
ENV HOME=/data
ENV LUMINA_DATA_DIR=/data
ENV PORT=3000

RUN adduser -D -u 10001 lumina \
    && mkdir -p /data \
    && chown -R lumina:lumina /data

COPY lumina /usr/local/bin/lumina
WORKDIR /data
USER lumina

EXPOSE 3000
VOLUME ["/data"]

ENTRYPOINT ["/usr/local/bin/lumina"]
DOCKERFILE

echo "==> 构建镜像 $IMAGE"
docker build -t "$IMAGE" "$BUILD_CTX"

echo "==> 启动容器"
docker rm -f "$CONTAINER" > /dev/null 2>&1 || true
docker run -d \
  --name "$CONTAINER" \
  -p "${PORT}:3000" \
  -v "${VOLUME}:/data" \
  --restart unless-stopped \
  "$IMAGE" > /dev/null

echo
echo "✅ 已启动"
echo "   地址：http://127.0.0.1:${PORT}"
echo "   数据：docker volume ${VOLUME} ← providers.yaml / lumina.db"
echo "   日志：$0 logs"
echo
echo "首次启动可以看日志确认配置文件路径与默认模型："
sleep 3
docker logs "$CONTAINER" 2>&1 | head -20 || true
