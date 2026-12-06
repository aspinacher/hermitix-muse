#!/usr/bin/env bash
# Hermitix Muse 远程部署测试（硬规则 #11：root@10.110.120.10 dev01）
# 用法（本机驱动调起）：ssh root@10.110.120.10 "bash -s" < scripts/deploy-test-muse.sh
# 流程：检查 jar → 准备镜像 → 起容器 → health/接口验证 → 输出 JSON 报告（stdout）
set -uo pipefail

MUSE_DIR=/data/muse
JAR=$MUSE_DIR/hermitix-muse-server.jar
CONTAINER=muse-deploy-test
PORT=18765
TOKEN=muse-deploy-test-token
IMAGE=""

step() { echo "[$(date +%H:%M:%S)] $*" >&2; }
fail() { echo "{\"status\":\"failed\",\"step\":\"$1\",\"error\":\"$2\"}"; exit 1; }

step "1/5 检查 jar"
[ -f "$JAR" ] || fail upload "jar 不存在：$JAR（先由本机驱动 scp）"
step "2/5 准备 JDK 25 镜像（优先本机已缓存标签，避免外网拉取）"
for candidate in eclipse-temurin:25-jre-alpine eclipse-temurin:25-jre openjdk:25-jre-slim; do
    if docker image inspect "$candidate" >/dev/null 2>&1; then IMAGE="$candidate"; break; fi
done
if [ -z "$IMAGE" ]; then
    IMAGE=eclipse-temurin:25-jre-alpine
    step "2/5 本机无缓存，尝试拉取 $IMAGE"
    docker pull "$IMAGE" >/dev/null 2>&1 || fail image "拉取镜像失败（检查远端网络出口）；可用镜像：$(docker images --format '{{.Repository}}:{{.Tag}}' | tr '\n' ' ')"
fi
step "2/5 使用镜像 $IMAGE"
docker rm -f $(docker ps -aq --filter name=muse) >/dev/null 2>&1 || true   # 清全部 muse 容器：防 H2 文件锁互斥

step "3/5 启动服务容器"
RUN_OUT=$(docker run -d --name "$CONTAINER" -p $PORT:$PORT \
  -e MUSE_HOST=0.0.0.0 -e MUSE_PORT=$PORT -e MUSE_API_TOKEN=$TOKEN \
  -e MUSE_JDBC_URL="jdbc:h2:file:/data/muse/data/muse;MODE=MySQL;DB_CLOSE_DELAY=-1" \
  -v $MUSE_DIR:/data/muse "$IMAGE" java -jar /data/muse/hermitix-muse-server.jar 2>&1) \
  || fail run "docker run 失败：$RUN_OUT"

step "4/5 等待 health（最多 60s）"
ready=0
for _ in $(seq 1 45); do
  if curl -fsS "http://127.0.0.1:$PORT/health" >/dev/null 2>&1; then ready=1; break; fi
  sleep 2
done
[ "$ready" = 1 ] || fail health "60s 内未就绪：$(docker logs --tail 20 "$CONTAINER" 2>&1 | tr '\n' ' ')"

step "5/5 接口验证（bootstrap/categories/draw）"
auth="Authorization: Bearer $TOKEN"
boot=$(curl -fsS -H "$auth" "http://127.0.0.1:$PORT/api/muse/bootstrap") || fail api "bootstrap 失败"
cats=$(curl -fsS -H "$auth" "http://127.0.0.1:$PORT/api/muse/categories") || fail api "categories 失败"
categories=$(echo "$cats" | grep -o '"id"' | wc -l)
draw=$(curl -fsS -H "$auth" -H 'Content-Type: application/json' \
  -d '{"categories":["character","weapon","world"],"count":3,"format":"json","online":false,"seed":20261206}' \
  "http://127.0.0.1:$PORT/api/muse/draws") || fail api "draw 失败"
groups=$(echo "$draw" | grep -o '"index"' | wc -l)
seed_ok=$(echo "$draw" | grep -o '"seed"' | wc -l)

echo "{\"status\":\"passed\",\"container\":\"$CONTAINER\",\"image\":\"$IMAGE\",\"port\":$PORT,\"categories\":$categories,\"drawGroups\":$groups,\"seedEchoed\":$seed_ok,\"finishedAt\":\"$(date -u +%Y-%m-%dT%H:%M:%SZ)\"}"
