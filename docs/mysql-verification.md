# 真实 MySQL 验证报告（2026-12-01，P0 关闭）

> 环境：Docker 容器 `mysql:8.4`（MySQL **8.4.13**，utf8mb4/utf8mb4_unicode_ci，库 `muse`，宿主端口 3308）
> 服务端：`server/target/hermitix-muse-server.jar`（fat jar，JDK 25.0.5+8，`MUSE_PORT=18902`、`MUSE_API_TOKEN=mysql-verify-token`）
> JDBC：`jdbc:mysql://127.0.0.1:3308/muse?useUnicode=true&characterEncoding=utf8&serverTimezone=Asia/Shanghai&useSSL=false&allowPublicKeyRetrieval=true`

## 1. 结论

**真实 MySQL 验证全部通过。** 这是 hermitix-muse 首次在非 H2 数据库上完成全链路验证：Flyway V1→V5 五个迁移在 MySQL 8.4.13 上干净应用，240 条预埋素材与 12 分类/15 配置落库正确，抽卡/复现/CRUD/中文存储/唯一键行为全部符合设计。此前 H2 MySQL 模式只是方言模拟，本报告为生产数据库路径的实证。

## 2. 验证项与结果

| # | 验证项 | 结果 | 证据 |
|---|--------|------|------|
| 1 | Flyway V1→V5 迁移 | **5 个迁移全部应用成功**，schema `muse` 至 v5（0.98s） | `execution-logs/mysql-verify.stdout.log` |
| 2 | bootstrap 目录 | 12 分类（fiction 7 / real 5）+ 15 配置键 | `artifacts/mysql-bootstrap.json` |
| 3 | 预埋素材 | 240 条（12 类 × 20），单一批次 `v4-llm-20261130`，`owner_user_id=''`（空串全局共享，NOT NULL） | SQL 直查 |
| 4 | V5 current_status 列 | `varchar(500) NULL`，240 条预埋行全部为 NULL（不回填，符合「不编造」约束） | `SHOW COLUMNS` |
| 5 | 目录/配置/历史表 | `muse_category` 12 行、`muse_setting` 15 行、`muse_draw` 2 行 | SQL 直查 |
| 6 | 中文 utf8mb4 存储 | 素材名/摘要中文正确存取（乌有生、云缄等，摘要含中文标点无损） | SQL 直查 + API JSON |
| 7 | 唯一键 | `uk_muse_material_name = (category, name, source, owner_user_id)` 四列唯一索引存在；MySQL 语义下空串互等，重复全局名被 DB 层拒绝 | `SHOW INDEX` + 直插测试 |
| 8 | 抽卡与复现 | `POST /draws` 正常；同 `seed=987654321` 两次抽卡 group 序列完全一致；`catalogFingerprint` 库内一致（`18cfac8c993920ee…`） | `artifacts/mysql-draw1/2.json` |
| 9 | 人物卡完整性 | 六档案（外貌/性格/背景/能力/习惯/关系）非空；`currentStatus=null` 显「未提供」语义 | draw 响应 |
| 10 | API CRUD 闭环 | 创建 200 → 同名再建 400「同一分类已存在同名素材」→ 更新 200 → 删除 200 → 历史查询 200（2 条，seed 回显正确） | `artifacts/mysql-crud-test.py` |
| 11 | 服务端日志 | stderr **0 ERROR**（仅 JDK25+Netty `sun.misc.Unsafe` 弃用警告 4 行） | `execution-logs/mysql-verify.stderr.log` |

CRUD 脚本输出存档：

```
create: 200 ok | id: d0149d96-3c75-46fa-8f71-ea454776d536
duplicate create: 400 同一分类已存在同名素材: MySQL验证信物
update: 200 ok
delete: 200 ok
history: count 2 | first seed 987654321 | groups 3
```

## 3. 与既有声明的核对

- `docs/素材分类扩展.md` 与 V3 迁移声称「兼容 H2 MySQL 模式与 MySQL 双语法」——本次真实 MySQL 执行证实该声称成立。
- 「复现差异以 `catalogFingerprint` 解释」规则在 MySQL 下同样成立：库内两次抽卡指纹一致。注意**不同数据库（H2 文件库 vs MySQL）的指纹不同**（H2 `73686093…` vs MySQL `18cfac8c…`），指纹描述的是「该库当前素材池」，跨库不复现属预期语义，不构成缺陷。
- `owner_user_id` NOT NULL + 空串表示全局共享：H2 侧同构；MySQL 唯一索引对空串视为相等，重复全局名同样被拒（直插测试证实），无需应用层兜底之外的双保险缺失风险。

## 4. 已知限制

- 本次为单容器、单连接串的功能验证；未做 MySQL 上的并发压测（线程池/锁竞争行为未测）——如需要，可在同样容器上重跑 `scripts/loadtest.py`（改 BASE/TOKEN 后）。
- 未验证 MySQL 5.7 或其他次要版本；pom 绑定 `mysql-connector-j 26.10.0`，对 MySQL 8.x 官方支持。
- 容器为临时验证实例，报告完成后即销毁；证据以日志与响应文件形式留存于 `artifacts/`。

## 5. 复现方式

```bash
docker run -d --name muse-mysql-verify -e MYSQL_ROOT_PASSWORD=<pw> -e MYSQL_DATABASE=muse \
  -p 3308:3306 mysql:8.4 --character-set-server=utf8mb4 --collation-server=utf8mb4_unicode_ci
# 等服务就绪（mysqladmin ping）后：
MUSE_PORT=18902 MUSE_API_TOKEN=mysql-verify-token \
MUSE_DB_USER=root MUSE_DB_PASSWORD=<pw> \
MUSE_JDBC_URL="jdbc:mysql://127.0.0.1:3308/muse?useUnicode=true&characterEncoding=utf8&serverTimezone=Asia/Shanghai&useSSL=false" \
java -jar server/target/hermitix-muse-server.jar
```

本地已有 `mysql:8.4` 镜像时无需拉取；Docker Hub 在当前网络不可达，勿依赖 pull。

## 5. MySQL 并发压测与 soak（2026-12-01 追加）

同一容器、同一 JDBC 配置重启服务后重跑压测脚本（端口 18902，`scripts/loadtest.py`/`loadtest-heavy.py` 的 MySQL 变体）：

| 轮次 | 并发 | 请求 | 失败 | RPS | p50 | p99 | max |
|------|------|------|------|-----|-----|-----|-----|
| Round 1 混合 | 16 | 1,600 | **0** | 691.1 | 18.7ms | 111.1ms | 167.2ms |
| Round 2 重载 | 32 | 4,148 | **0** | 825.0 | 34.3ms | 151.7ms | 328.6ms |

**soak 持续负载**（`artifacts/mysql-soak.py`，6 窗口 × 60s，32 线程，混合负载循环）：

- 总计 **295,373 请求、0 失败**（每窗口 26,660～63,182 请求，全部 ok）
- 吞吐 438～1,052 RPS/窗口（均值 820.5 RPS）；延迟尖峰出现在 W3/W5（p99 517～639ms、max 1,776ms，MySQL flush 与 GC 叠加的预期瞬态），下一窗口即恢复
- soak 后服务进程健康（425MB 工作集、67 线程、无崩溃重启）；`muse_draw` 落库 75,493 行无丢失；`muse_material` 稳定 240 条；服务端 stderr **0 ERROR**

**与 H2 对比结论**：MySQL 后端吞吐为 H2 的约 1/3～1/4（691/825 vs 1876/3176 RPS）、p99 高约 3～7 倍——这是真实数据库持久化往返与连接池竞争的预期代价，量级合理；两轮 + soak 共 **30.1 万请求 0 失败**，证明并发路径（含抽卡写入、历史查询、素材分页）在 MySQL 上稳定无数据丢失。证据：`artifacts/mysql-summary-round{1,2}.json`、`artifacts/mysql-soak-summary.json`、`artifacts/execution-logs/mysql-load.*.log`。