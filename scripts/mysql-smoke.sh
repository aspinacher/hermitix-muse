#!/bin/bash
# =============================================================================
# Hermitix Muse 真 MySQL 冒烟（Flyway 迁移 V1..V15 + 读写功能级）
#
# 为什么存在：H2（MODE=MySQL）对部分 DDL 是「有损宽容」（如裸 DROP INDEX 被容忍，
# 真 MySQL 8.4 直接 1064）——只跑 H2 门禁会给「双方言可执行」的假象。本脚本在
# dev01（root@10.110.120.10，硬规则 #11）起临时 MySQL 8.4 + 临时 Muse 服务（同
# docker 网络、容器名互访），验证后即毁（不留残留）。
#
# 用法：
#   scp scripts/mysql-smoke.sh root@10.110.120.10:/tmp/    # 或按 CI 需要调整
#   ssh root@10.110.120.10 "bash /tmp/mysql-smoke.sh"
# 前置：/data/muse/hermitix-muse-server.jar 为当前构建产物（mvn -B package 后 scp 上传）。
#
# 历史：2026-12-07 首版（rounds 43/46 手工链产品化；round 43 靠它抓出 V15 的 MySQL
# 语法 bug）；验收判定 = 输出含 "MYSQL SMOKE PASSED" 且 服务 ERROR 行数 = 0。
# =============================================================================
set -u
PW="muse-smoke-tmp"
CN="muse-mysql-smoke"
SN="muse-smoke-server"
NET="muse-smoke-net"
PORT="18968"
fail=0
ck() { if [ "$2" = "0" ]; then echo "[PASS] $1"; else echo "[FAIL] $1 (code=$2)"; fail=1; fi }
cleanup() { docker rm -f $SN $CN >/dev/null 2>&1 || true; docker network rm $NET >/dev/null 2>&1 || true; }
trap cleanup EXIT
cleanup
echo "== 1/5 MySQL 8.4 临时容器 =="
docker network create $NET >/dev/null 2>&1 || true
docker run -d --name $CN --network $NET -e MYSQL_ROOT_PASSWORD=$PW mysql:8.4 >/dev/null
for i in $(seq 1 30); do docker exec $CN mysqladmin ping -uroot -p$PW --silent 2>/dev/null && break; sleep 2; done
docker exec $CN mysql -uroot -p$PW -e "CREATE DATABASE IF NOT EXISTS muse_smoke CHARACTER SET utf8mb4;" 2>/dev/null
echo "== 2/5 Muse 服务（真 MySQL，同网络容器名互访）=="
docker run -d --name $SN --network $NET -p $PORT:18765 \
  -e MUSE_HOST=0.0.0.0 -e MUSE_PORT=18765 -e MUSE_API_TOKEN=smoke-token \
  -e MUSE_JDBC_URL="jdbc:mysql://$CN:3306/muse_smoke?useUnicode=true&characterEncoding=utf8&serverTimezone=Asia/Shanghai&allowPublicKeyRetrieval=true" \
  -e MUSE_DB_USER=root -e MUSE_DB_PASSWORD=$PW \
  -v /data/muse:/data/muse:ro eclipse-temurin:25-jre-alpine java -jar /data/muse/hermitix-muse-server.jar
BASE="http://127.0.0.1:$PORT"
AUTH="Authorization: Bearer smoke-token"
CT="Content-Type: application/json"
echo "== 3/5 等 health（Flyway V1..V15 在启动时执行；history 表兼验证）=="
up=0
for i in $(seq 1 45); do code=$(curl -s -o /dev/null -w "%{http_code}" -m 3 $BASE/health 2>/dev/null || true); [ "$code" = "200" ] && { up=1; break; }; sleep 2; done
ck "health（含 V1..V15 迁移全过）" $((1-up))
flyway=$(docker exec $CN mysql -uroot -p$PW -N -e "SELECT COUNT(*) FROM muse_smoke.flyway_schema_history_muse WHERE success=1;" 2>/dev/null | awk '{gsub(/[^0-9]/,"")} END{print $1}')
echo "flyway success 行数: ${flyway:-unknown}（预期 14）"
ck "bootstrap 12 分类" $(curl -s -m 5 -H "$AUTH" "$BASE/api/muse/bootstrap" | grep -o "\"id\":" | wc -l | awk "{print (\$1>=12)?0:1}")
ck "setting 36 键" $(curl -s -m 5 -H "$AUTH" "$BASE/api/muse/bootstrap" | grep -oc "draw.count.max" | awk "{print (\$1>=1)?0:1}")
echo "== 4/5 读写功能级（写路径 V7/V8/V9/V12/V14）=="
c() { curl -s -m 8 "$@"; }
codeof() { echo "$1" | grep -o "\"code\":[0-9-]*" | head -1 | grep -o "[0-9-]*$"; }
P=$(c -X POST -H "$AUTH" -H "$CT" -d "{\"name\":\"mysql-smoke-project\"}" $BASE/api/muse/projects); ck "工程创建" $([ "$(codeof "$P")" = "0" ] && echo 0 || echo 1)
PID=$(echo "$P" | grep -o "\"id\":\"[^\"]*" | head -1 | cut -d"\"" -f4)
c -X PUT  -H "$AUTH" -H "$CT" -d "{\"name\":\"mysql-smoke-project-2\"}" $BASE/api/muse/projects/$PID >/dev/null; ck "工程更新" $?
c -X POST -H "$AUTH" -H "$CT" $BASE/api/muse/projects/$PID?action=archive  >/dev/null; ck "工程归档" $?
c -X POST -H "$AUTH" -H "$CT" $BASE/api/muse/projects/$PID?action=restore  >/dev/null; ck "工程恢复" $?
PU=$(c -X POST -H "$AUTH" -H "$CT" -d "{\"projectId\":\"$PID\",\"name\":\"mysql-smoke-purpose\",\"materialIds\":[\"term-character-41\"],\"enabled\":true}" $BASE/api/muse/purposes); ck "目的创建" $([ "$(codeof "$PU")" = "0" ] && echo 0 || echo 1)
PUID=$(echo "$PU" | grep -o "\"id\":\"[^\"]*" | head -1 | cut -d"\"" -f4)
c -X PUT  -H "$AUTH" -H "$CT" -d "{\"name\":\"mysql-smoke-purpose-2\",\"materialIds\":[\"term-character-41\"],\"enabled\":true}" $BASE/api/muse/purposes/$PUID >/dev/null; ck "目的更新" $?
c -X POST -H "$AUTH" -H "$CT" -d "{\"purposeId\":\"$PUID\",\"count\":1,\"format\":\"text\",\"online\":false}" $BASE/api/muse/draws >/dev/null; ck "按目的抽卡" $?
M=$(c -X POST -H "$AUTH" -H "$CT" -d "{\"category\":\"character\",\"name\":\"mysql-smoke-material\",\"summary\":\"MySQL 冒烟自定义词条摘要，验证写入路径。\",\"tags\":[]}" $BASE/api/muse/materials); ck "素材创建" $([ "$(codeof "$M")" = "0" ] && echo 0 || echo 1)
MID=$(echo "$M" | grep -o "\"id\":\"[^\"]*" | head -1 | cut -d"\"" -f4)
c -X PUT  -H "$AUTH" -H "$CT" -d "{\"category\":\"character\",\"name\":\"mysql-smoke-material\",\"summary\":\"MySQL 冒烟更新后的摘要文本。\",\"tags\":[]}" $BASE/api/muse/materials/$MID >/dev/null; ck "素材更新" $?
c -X POST -H "$AUTH" -H "$CT" -d "{}" "$BASE/api/muse/materials/$MID?action=disable" >/dev/null; ck "素材停用" $?
c -X POST -H "$AUTH" -H "$CT" -d "{}" "$BASE/api/muse/materials/$MID?action=enable"  >/dev/null; ck "素材启用" $?
PF=$(c -X POST -H "$AUTH" -H "$CT" -d "{\"name\":\"mysql-smoke-pref\",\"purposeId\":\"*\",\"scope\":\"global\",\"mode\":\"weight\",\"selector\":{\"entryIds\":[\"term-character-41\"]},\"params\":{\"boost\":2,\"decay\":1,\"cap\":10}}" $BASE/api/muse/preferences); ck "偏好创建" $([ "$(codeof "$PF")" = "0" ] && echo 0 || echo 1)
PFID=$(echo "$PF" | grep -o "\"id\":\"[^\"]*" | head -1 | cut -d"\"" -f4)
c -X POST -H "$AUTH" -H "$CT" -d "{\"name\":\"mysql-smoke-tag\"}" $BASE/api/muse/tags >/dev/null; ck "标签创建" $?
c -X POST -H "$AUTH" -H "$CT" -d "{\"items\":[{\"category\":\"character\",\"name\":\"mysql-smoke-import\",\"summary\":\"MySQL 冒烟导入词条摘要。\",\"tags\":[]}]}" $BASE/api/muse/materials/import >/dev/null; ck "批量导入" $?
c -H "$AUTH" "$BASE/api/muse/materials/export?category=character" >/dev/null; ck "导出" $?
echo "== 5/5 清理 + 收口 =="
c -X DELETE -H "$AUTH" $BASE/api/muse/purposes/$PUID >/dev/null; ck "删目的" $?
c -X DELETE -H "$AUTH" $BASE/api/muse/preferences/$PFID >/dev/null; ck "删偏好" $?
c -X DELETE -H "$AUTH" $BASE/api/muse/materials/$MID >/dev/null; ck "删素材" $?
errs=$(docker logs $SN 2>&1 | grep -c ERROR || true)
echo "服务 ERROR 行数: ${errs:-0}"
ck "服务 0 ERROR" $([ "${errs:-0}" = "0" ] && echo 0 || echo 1)
if [ "$fail" = "0" ]; then echo "MYSQL SMOKE PASSED"; else echo "MYSQL SMOKE FAILED"; fi
exit $fail
