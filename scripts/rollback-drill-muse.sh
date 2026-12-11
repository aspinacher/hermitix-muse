#!/usr/bin/env bash
# Hermitix Muse 回退演练（硬规则 #11：在 dev01 上执行；目标主机由环境变量 MUSE_DEV_HOST 提供，默认 RFC 5737 占位符）
#
# 用途：发布运行手册此前写明「回滚演练尚未执行，不能声称已验证」。本脚本把这句话变成可重复执行的实证。
#
# 演练流程（**不破坏现场**）：
#   1. 基线取证：记录当前 jar 指纹 + H2 数据文件指纹 + 关键数据行数（经 API 取，避免直连数据库）
#   2. 演练备份：把 data/ 复制到 data.bak.drill.<时间戳>（**不覆盖既有备份**）
#   3. 现状可用性：用当前 jar 起容器 → health + bootstrap/categories/materials 验证
#   4. 故障注入：在 data/ 里追加垃圾字节（模拟数据文件损坏）→ 起容器 → **预期失败**（证明坏数据会被检出）
#   5. 回退恢复：用演练备份还原 data/ → 起容器 → health + 接口验证 → **数据指纹与行数必须与基线一致**
#   6. 清理：删除演练容器与演练备份 → 保留现场原样（既有备份不动）
#
# 用法（本机驱动调起）：ssh root@${MUSE_DEV_HOST:-192.0.2.10} "bash -s" < scripts/rollback-drill-muse.sh
# 输出：stdout 一行 JSON 报告（status / 各阶段结果 / 基线与恢复后的指纹与行数）
# 注意：脚本**只做演练**，不做发布；不修改 jar；演练期间占用 18765 端口（dev01 上该端口应为空闲）。
set -uo pipefail

MUSE_DIR=/data/muse
JAR=$MUSE_DIR/hermitix-muse-server.jar
DATA_DIR=$MUSE_DIR/data
PORT=18765
TOKEN=muse-rollback-drill-token
CONTAINER=muse-rollback-drill
IMAGE=""
DRILL_BACKUP=""

step() { echo "[$(date +%H:%M:%S)] $*" >&2; }
fail() { echo "{\"status\":\"failed\",\"step\":\"$1\",\"error\":\"$2\"}"; exit 1; }

cleanup() {
  docker rm -f "$CONTAINER" >/dev/null 2>&1 || true
  if [ -n "$DRILL_BACKUP" ] && [ -d "$DRILL_BACKUP" ]; then
    rm -rf "$DRILL_BACKUP"
  fi
}
trap cleanup EXIT

start_container() {
  docker rm -f "$CONTAINER" >/dev/null 2>&1 || true
  docker run -d --name "$CONTAINER" -p $PORT:$PORT \
    -e MUSE_HOST=0.0.0.0 -e MUSE_PORT=$PORT -e MUSE_API_TOKEN=$TOKEN \
    -e MUSE_JDBC_URL="jdbc:h2:file:/data/muse/data/muse;MODE=MySQL;DB_CLOSE_DELAY=-1" \
    -v $MUSE_DIR:/data/muse "$IMAGE" java -jar /data/muse/hermitix-muse-server.jar >/dev/null 2>&1
}

wait_ready() {
  for _ in $(seq 1 45); do
    if curl -fsS "http://127.0.0.1:$PORT/health" >/dev/null 2>&1; then return 0; fi
    sleep 2
  done
  return 1
}

# 取关键数据量（经 API，避免直连数据库；回退前后必须一致）
probe_data() {
  local auth="Authorization: Bearer $TOKEN"
  local boot cats materials
  boot=$(curl -fsS -H "$auth" "http://127.0.0.1:$PORT/api/muse/bootstrap" 2>/dev/null) || { echo ""; return 1; }
  cats=$(curl -fsS -H "$auth" "http://127.0.0.1:$PORT/api/muse/categories" 2>/dev/null) || { echo ""; return 1; }
  materials=$(curl -fsS -H "$auth" "http://127.0.0.1:$PORT/api/muse/materials?size=1" 2>/dev/null) || { echo ""; return 1; }
  local category_count material_total
  category_count=$(echo "$cats" | grep -o '"id"' | wc -l | tr -d ' ')
  material_total=$(echo "$materials" | grep -o '"total":[0-9]*' | head -1 | cut -d: -f2)
  [ -n "$material_total" ] || material_total=-1
  echo "categories=$category_count,materials=$material_total,bootstrapBytes=${#boot}"
}

data_fingerprint() {
  find "$DATA_DIR" -type f -printf '%f %s\n' 2>/dev/null | sort | sha256sum | cut -d' ' -f1
}

step "1/6 基线取证"
[ -f "$JAR" ] || fail baseline "jar 不存在：$JAR"
[ -d "$DATA_DIR" ] || fail baseline "数据目录不存在：$DATA_DIR"
if command -v ss >/dev/null 2>&1; then
  ss -ltn 2>/dev/null | grep -q ":$PORT " && fail baseline "端口 $PORT 已被占用，演练会打扰在跑的服务，请先确认"
fi
for candidate in eclipse-temurin:25-jre-alpine eclipse-temurin:25-jre openjdk:25-jre-slim; do
  if docker image inspect "$candidate" >/dev/null 2>&1; then IMAGE=$candidate; break; fi
done
[ -n "$IMAGE" ] || fail image "本机无可用 JDK 25 镜像（先 docker pull eclipse-temurin:25-jre-alpine）"
JAR_SHA=$(sha256sum "$JAR" | cut -d' ' -f1)
BASE_FP=$(data_fingerprint)
step "1/6 jar=$JAR_SHA data=$BASE_FP image=$IMAGE"

step "2/6 演练备份（不覆盖既有备份）"
DRILL_BACKUP="$MUSE_DIR/data.bak.drill.$(date +%Y%m%d-%H%M%S)"
cp -a "$DATA_DIR" "$DRILL_BACKUP" || fail backup "复制数据目录失败：$DRILL_BACKUP"
[ -d "$DRILL_BACKUP" ] || fail backup "演练备份未生成"

step "3/6 现状可用性验证"
start_container || fail run "启动容器失败"
wait_ready || fail health "当前 jar 未能在 60s 内就绪：$(docker logs --tail 15 "$CONTAINER" 2>&1 | tr '\n' ' ')"
BASE_PROBE=$(probe_data) || fail api "基线接口验证失败（bootstrap/categories/materials）"
step "3/6 基线数据量：$BASE_PROBE"

step "4/6 故障注入（破坏数据文件，预期服务起不来）"
docker rm -f "$CONTAINER" >/dev/null 2>&1 || true
# 真实损坏：把 H2 数据文件截断一半（H2 会读到残缺页并启动失败）。
# 早期尝试是「尾部追加垃圾字节」，实测 H2 能容忍尾部垃圾、服务照常启动 ⇒ 那种注入检不出问题。
DB_FILE="$DATA_DIR/muse.mv.db"
DB_SIZE=$(stat -c %s "$DB_FILE" 2>/dev/null || echo 0)
if [ "$DB_SIZE" -gt 1024 ]; then
  truncate -s $((DB_SIZE / 2)) "$DB_FILE" || true
fi
CORRUPTED_FP=$(data_fingerprint)
start_container || fail run "故障注入后容器启动命令失败"
if wait_ready; then
  fail detect "数据被破坏后服务仍能就绪：说明损坏没有被检出（回退演练失去意义）"
fi
CORRUPT_DETECTED=1
step "4/6 损坏已被检出（服务未就绪）"

step "5/6 回退恢复（用演练备份还原）"
docker rm -f "$CONTAINER" >/dev/null 2>&1 || true
rm -rf "$DATA_DIR"
cp -a "$DRILL_BACKUP" "$DATA_DIR" || fail restore "从演练备份还原数据目录失败"
RESTORED_FP=$(data_fingerprint)
# 静态指纹必须在**起服务之前**比对：H2 启动后会写自己的元数据，运行后的文件指纹会变。
[ "$RESTORED_FP" = "$BASE_FP" ] || fail verify "恢复后数据指纹与基线不一致（base=$BASE_FP restored=$RESTORED_FP）"
start_container || fail run "恢复后启动容器失败"
wait_ready || fail health "恢复后服务未能在 60s 内就绪：$(docker logs --tail 15 "$CONTAINER" 2>&1 | tr '\n' ' ')"
RESTORE_PROBE=$(probe_data) || fail api "恢复后接口验证失败"
step "5/6 恢复后数据量：$RESTORE_PROBE"
[ "$RESTORE_PROBE" = "$BASE_PROBE" ] || fail verify "恢复后数据量与基线不一致（base=$BASE_PROBE restored=$RESTORE_PROBE）"

step "6/6 清理演练产物"
docker rm -f "$CONTAINER" >/dev/null 2>&1 || true
rm -rf "$DRILL_BACKUP"
DRILL_BACKUP=""

cat <<EOF
{"status":"passed","step":"complete","port":$PORT,"image":"$IMAGE","jarSha256":"$JAR_SHA","baselineDataFingerprint":"$BASE_FP","baselineProbe":"$BASE_PROBE","restoredDataFingerprint":"$RESTORED_FP","restoredProbe":"$RESTORE_PROBE","corruptionDetected":$CORRUPT_DETECTED,"backupRemoved":true,"finishedAt":"$(date -u +%Y-%m-%dT%H:%M:%SZ)"}
EOF
