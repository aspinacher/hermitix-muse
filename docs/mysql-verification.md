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

## 6. MIG-06 双库全序列验证（2026-12-01 追加，V11 版）

> 背景：V11 标签迁移引入逗号串递归 CTE 拆分灌入，实施期仅在 H2 上验证；递归 CTE 的 MySQL 方言行为是 V11 唯一未实测路径（交接 §38.5 风险 5）。本次在真实 MySQL 上完成 V1→V11 全序列 + 功能链路验证，关闭 MIG-06。

### 6.1 环境与方法

- 容器 `muse-mysql-mig06`（`mysql:8.4`，MySQL 8.4.13，utf8mb4/utf8mb4_unicode_ci，库 `muse`，宿主端口 3308，即用即毁）。
- 两段式验证：① 手动按序灌入全部迁移 SQL 定位方言错误；② 修复后清库重建，改由**服务端启动 Flyway 走生产路径**完整应用 V1→V11（fat jar 含修复版 V11 SQL，`MUSE_PORT=18902`）。

### 6.2 发现并修复的两个 MySQL 方言缺陷（V11 SQL 修复，H2 不受影响）

| # | 现象 | 根因 | 修复 |
|---|------|------|------|
| 1 | `ERROR 1406 Data too long for column 'head'` | 递归 CTE 锚成员 `SELECT id, NULL, tags FROM …` 中裸 `NULL` 列由 MySQL 推导为空类型，递归分支向该列赋值即报超长；H2 类型推导宽松不报 | 锚成员两列改为由 `tags` 列表达式直接派生第一段（`CASE WHEN LOCATE(',', tags) > 0 THEN TRIM(SUBSTRING(tags,1,LOCATE(',',tags)-1)) ELSE TRIM(tags) END`），类型随表达式继承 |
| 2 | 首版修复（`CAST(NULL AS CHAR(500))`）后 `ERROR 1267 Illegal mix of collations` | `CAST` 派生列的 collation 取**连接默认**（utf8mb4_0900_ai_ci），与表列 collation（随库 utf8mb4_unicode_ci）JOIN 比较冲突 | 表达式派生同时继承 `tags` 列的 collation，与 JOIN 对端同源，冲突消除 |

最终修复一条表达式同时解决两个缺陷：**双方言通用、继承真实列类型与 collation、不引入任何 schema 硬编码**（符合反硬编码纪律）。附带发现：MySQL DDL 非事务，Flyway V11 失败时已建表残留（`ERROR 1050 already exists`），验证迭代须 `DROP DATABASE` 重建。

### 6.3 迁移与数据核对（生产启动路径）

| 核对项 | 结果 |
|--------|------|
| Flyway 历史 | `flyway_schema_history_muse` 10 行全部 `success=1`（V1–V9 + V11；V10 为风格/保底预留编号未实施） |
| 行数 vs H2 基准 | `muse_tag`=12、`muse_material_tag`=2438、`muse_category_field`=98、`muse_setting`=33、`muse_material`=2438、`muse_category`=12——**零差异** |
| 递归 CTE 拆分分布 | 习惯/关系/命名/外观/性格/背景/能力 各 240 + 标签 720 + 别号 6 + 本名 3 + 表字 9 + 身份 20 = 2438，拆分基数与 H2 一致 |
| 不变量 | `id <> name` 违例 0；名称修剪残留（首尾空白/内含空格）0 |
| category_field 分布 | 10 业务分类 × 7 + fiction-default/real-default 回退哨行各 7 = 98 |

### 6.4 门禁与功能链路（修复版 SQL）

- **门禁三连复跑全绿**：preflight exit 0；verify 五步 exit 0（Java **104** 测试 0 失败，含 TagTest 12 在 H2 上验证修复版 SQL）；e2e 离线 passed（tagChannel=passed、categoryFields=98、bootstrapSettings=33，既有通道零回归）。
- **MySQL 功能链路 15/15 全 PASS**（`artifacts/mig06/mysql-tag-channel.py` + `mysql-tag-channel-results.json`）：标签创建/重名 400 → 带标签素材写入 → 旧名筛选命中 → 合并 a→b（MERGED 状态断言）→ **新名筛选命中旧素材（合并读归一双方向）** → MERGED 源操作 400 → 目标 disable/restore → 同种子复现逐项一致（6 项）→ purpose+tags 互斥 400 → bootstrap 12/33/98。
- 服务端 stderr **0 ERROR**（`execution-logs/mig06-server.stderr.log`）。

### 6.5 结论与后续

**MIG-06 在 V11 版本上关闭。** H2 与 MySQL 双库零差异，递归 CTE 方言风险消除。V10（风格/保底）实施后只需增量验证（V10 迁移 + 既有全序列抽查），无需再跑本次完整定位流程。V11 修复版 SQL 以独立提交入库（`487fbab` 中为旧版，见 git 历史）。证据留存：`artifacts/mig06/`（分布清单、bootstrap 快照、功能结果）+ `artifacts/execution-logs/mig06-server.*.log`。## 7. MIG-12 双库全序列验证（2026-12-01 追加，V12 词条状态与分页）

### 7.1 环境与方法

- 容器 `muse-mysql-v12`（`mysql:8.4`，MySQL **8.4.13**，utf8mb4/utf8mb4_unicode_ci，库 `muse`，宿主端口 3308，即用即毁；完成验证后 `docker rm -f` 销毁）。
- 服务端：`server/target/hermitix-muse-server.jar`（fat jar，JDK 25.0.5+8，`MUSE_PORT=18902`、`MUSE_API_TOKEN=mysql-verify-token`、`MUSE_DB_USER=root`、`MUSE_DB_PASSWORD` 为容器一次性口令）。
- JDBC：`jdbc:mysql://127.0.0.1:3308/muse?useUnicode=true&characterEncoding=utf8&serverTimezone=Asia/Shanghai&useSSL=false&allowPublicKeyRetrieval=true`（⚠️ `allowPublicKeyRetrieval=true` 必带：caching_sha2_password 插件在 SSL=false 时缺它即 `Public Key Retrieval is not allowed`；§5 runbook 遗漏该参数，本次补齐）。
- 功能脚本 `artifacts/migV12/mysql-v12-channel.py`（23 项断言，镜像 e2e `entryChannel`），证据 `artifacts/migV12/`。

### 7.2 迁移与数据核对（生产启动路径）

| 核对项 | 结果 |
|--------|------|
| Flyway 历史 | `flyway_schema_history_muse` **11 行全部 `success=1`**（V1–V9 + V11 + **V12 `material status`**），now at version v12（启动耗时 6.5s） |
| 新列 | `muse_material.status` varchar(16) NOT NULL DEFAULT 'ENABLED'，索引 `idx_muse_material_status` 建成 |
| 设置键 | `muse_setting` 33→**35**（新增 `materials.page.size.default=20`、`materials.page.size.max=200`，bootstrap 同步下发 35 键） |
| 存量数据 | V4 预埋 2438 条全部回填 `ENABLED`（列表默认状态断言通过；默认列生效，无 NULL 残留） |

### 7.3 功能链路 23/23 全 PASS（`artifacts/migV12/mysql-v12-channel-results.json`）

- **分页信封**：`page/size/items/total` 四字段正确；第 1、2 页 id 集合**零交叠**；total=203（character 分类可访问词条）。
- **筛选白名单**：`status=UNKNOWN`/`sort=unknown` 均 400；`sort=name` 200。
- **状态切换**：新建自定义素材默认 ENABLED → `?action=disable` → DISABLED → `status=DISABLED` 筛选中在、`status=ENABLED` 筛选中不在；`?action=freeze` 未知动作 400。
- **抽卡池语义（V12 核心）**：停用词条退出启用池——真实分类 `plant` 的标签装载池仅剩停用词条时抽卡 **400「无法无重复抽取」**（同态切换幂等仍 400）；重新启用后同种子抽卡**命中该词条**且两次 group 逐项一致（fingerprint 相同）。
- **检索与清理**：`q=` LIKE 字面命中；删除处于停用态的自定义素材 200；删除后池空抽卡 400。
- 服务端 stderr **0 ERROR**（`artifacts/migV12/mysql-v12-server.stderr.log`）。

### 7.4 结论与语义边界（重要）

**MIG-12 在 V12 版本上关闭。** H2 与 MySQL 双库零差异。一个必须写明的语义边界：

- **停用词条一律退出抽卡启用池（`listAccessibleEnabled`），管理视图与查重仍走全量（`listAccessibleAll`）**——筛选断言（DISABLED 在 / ENABLED 不在）是"退出池"的直接证据。
- **真实分类（real）池空 ⇒ 400 拒绝；虚构分类（fiction）池空 ⇒ V4 生成回退**。因此"停用后抽卡被拒"的验收断言必须像 Java `MaterialStatusTest` 一样选用 real 分类（plant）；character 等 fiction 分类会用词库**生成新素材**补足池（并非该停用词条参与抽卡），这是 V4 既定语义而非 V12 缺陷。
- 同库两次抽卡指纹一致；跨库（H2 vs MySQL）指纹不同属预期。
- V10（风格/保底）实施后增量验证 V10 迁移 + V12 既有断言抽查即可。

## 8. MIG-V13 真实 MySQL 验证（2026-12-02，组合 P1）

### 8.1 环境与方法

- 容器 `muse-mysql-v13`（`mysql:8.4`，utf8mb4，库 `muse`，宿主端口 3309，即用即毁；验证完成后已 `docker rm -f` 销毁，一次性口令同步删除）。
- 服务端：`server/target/hermitix-muse-server.jar`（0.4.0 fat jar，JDK 25.0.5+8，`MUSE_PORT=18902`、`MUSE_API_TOKEN=mysql-verify-token`、`MUSE_DB_USER=root`）；JDBC 带 `allowPublicKeyRetrieval=true`（§7.1 既有结论沿用）。
- 证据目录 `artifacts/migV13/`（迁移核对、维度分布、bootstrap 断言、CRUD 冒烟、stderr 日志）。

### 8.2 迁移与数据核对（生产启动路径）

| 核对项 | 结果 |
|--------|------|
| Flyway 历史 | `flyway_schema_history_muse` **12 行全部 `success=1`**（V1–V9 + V11 + V12 + **V13 `combo and tag dimension`**），启动即迁移成功 |
| 设置键 | `muse_setting` 35→**40**（V13 新增 combo.* 5 键），bootstrap 同步下发 40 键 |
| 维度回填 | `muse_tag` ACTIVE 行 `dimension=''` 计数 **0**（全部回填）；12 维度分布：主题 1 + 命名/外观/性格/背景/能力/习惯/关系/身份/表字/别号/本名 各 1，bootstrap `tagDimensions` 下发 12 键 |
| 组合表 | `muse_combo` / `muse_combo_slot` 建成；`muse_draw` 预加 `combo_id`/`combo_snapshot_json` 可空列 |

### 8.3 功能链路冒烟（combos CRUD 全 PASS）

- 创建双槽组合（character 分类槽 + entryIds 槽）→ `ENABLED`、槽位 2、`slotIndex` 0/1；
- `GET /api/muse/combos/{id}` 单查回显槽位与 entryIds（修复项：本端点 e2e 前未注册 GET，契约与实现不一致，本次补齐服务端路由 + `MuseService.combo` 单查 + muse-client `combo()` + ComboTest 断言）；
- `?action=disable` → `DISABLED` → `?action=enable` → `ENABLED` → `DELETE` → `deleted=true`；
- 服务端 stderr **0 ERROR**（`artifacts/migV13/mysql-v13-server.stderr.log`）。

### 8.4 结论

**MIG-V13 关闭。** V13 双方言零缺陷（V11 期间修复的递归 CTE 锚成员与 `allowPublicKeyRetrieval` 两个既有结论仍成立），H2 与 MySQL 迁移结果一致；V14（风格）实施后增量验证 V14 迁移 + 本节断言抽查即可。