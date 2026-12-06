#!/bin/bash
# =============================================================================
# Hermitix Muse 真 MySQL 持续负载（soak-lite，推进 R1）
#
# 用法：
#   scp scripts/mysql-soak.sh scripts/soak-load.py root@10.110.120.10:/tmp/
#   ssh root@10.110.120.10 "bash /tmp/mysql-soak.sh [ITERS]"   # ITERS 默认 8（12800 请求）
# 判定：输出含 "SOAK DONE" 且 failed=0；p99 目标 < 200ms（QLT-05）。
#
# 与 mysql-smoke.sh 的分工：smoke 验正确性（迁移+读写功能级），soak 验持续性
# （16 线程混合负载 N 轮，观察 p99/失败/吞吐在时间维度上是否退化）。
# 纪律：有界轮数（汇总只在末次打印，无界跑被杀即丢）；小时级 soak 需另行安排。
# =============================================================================
set -u
PW="muse-soak-tmp"
CN="muse-soak-mysql"
SN="muse-soak-server"
NET="muse-soak-net"
ITERS="${1:-8}"
cleanup() { docker rm -f $SN $CN >/dev/null 2>&1 || true; docker network rm $NET >/dev/null 2>&1 || true; }
trap cleanup EXIT
cleanup
docker network create $NET >/dev/null 2>&1 || true
docker run -d --name $CN --network $NET -e MYSQL_ROOT_PASSWORD=$PW mysql:8.4 >/dev/null
for i in $(seq 1 30); do docker exec $CN mysqladmin ping -uroot -p$PW --silent 2>/dev/null && break; sleep 2; done
docker exec $CN mysql -uroot -p$PW -e "CREATE DATABASE IF NOT EXISTS muse_soak CHARACTER SET utf8mb4;" 2>/dev/null
docker run -d --name $SN --network $NET -p 18967:18765 -e MUSE_HOST=0.0.0.0 -e MUSE_PORT=18765 -e MUSE_API_TOKEN=soak-token -e MUSE_JDBC_URL="jdbc:mysql://$CN:3306/muse_soak?useUnicode=true&characterEncoding=utf8&serverTimezone=Asia/Shanghai&allowPublicKeyRetrieval=true" -e MUSE_DB_USER=root -e MUSE_DB_PASSWORD=$PW -v /data/muse:/data/muse:ro eclipse-temurin:25-jre-alpine java -jar /data/muse/hermitix-muse-server.jar
for i in $(seq 1 45); do code=$(curl -s -o /dev/null -w "%{http_code}" -m 3 http://127.0.0.1:18967/health 2>/dev/null || true); [ "$code" = "200" ] && break; sleep 2; done
echo "server up on MySQL; starting soak ($ITERS x 1600 requests, 16 threads)"
python3 /tmp/soak-load.py $ITERS
echo "SOAK DONE"
