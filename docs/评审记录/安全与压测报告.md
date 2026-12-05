# 安全核查与压测报告（任务 #21，P0）

> 执行日期：2026-12-01　执行人：WorkBuddy　环境：Windows + JDK 25.0.5+8，`server/target/hermitix-muse-server.jar`
> 目标实例：独立压测实例（`MUSE_PORT=18901`、`MUSE_API_TOKEN=loadtest-token`、`jdbc:h2:mem:museload`），与部署态服务（127.0.0.1:18765）互不干扰。

## 1. 结论

**全部通过。** 静态安全核查 5 项无隐患；负面用例 20/20 符合预期（含三轮连跑幂等验证）；SQL 注入载荷被参数化安全存储；两轮压测合计 5748 请求 0 失败；同种子复现一致性 7 项校验全过。

## 2. 静态安全核查（源码审查）

| # | 检查项 | 方法 | 结果 |
|---|--------|------|------|
| 1 | SQL 注入面 | 全量检索 mapper/XML 中的 `${...}` 字符串拼接 | 0 处；所有查询均为 `#{}` 参数绑定 |
| 2 | 鉴权时机侧信道 | 审查 `MuseHttpServer.authenticate` | `MessageDigest.isEqual` 恒定时比较，规避时序攻击 |
| 3 | 路径参数注入 | 审查 `singlePathSegment` | ID 空白或含 `/` 一律 404，非法 ID 穿不过路由层 |
| 4 | 方法枚举 | 审查 `allowedMethods` + 405 分支 | 已知路径方法白名单，未知方法 405；`/health` 免鉴权仅限 GET |
| 5 | 默认令牌暴露面 | 审查 `MuseConfig.load` | 非本机地址绑定强制要求独立 `MUSE_API_TOKEN`，禁止默认 dev token 外露 |

## 3. 负面用例（20/20 通过）

脚本：`scripts/security-check.py`（可重复执行），结果：`security-cases.json` + `security-cases.stdout.log`。

| 类别 | 用例 | 实际状态 | 说明 |
|------|------|----------|------|
| 鉴权 | 无 Token / 错误 Token 访问 `/api/muse/bootstrap` | 401 | 消息「缺少或无效的 Bearer Token」 |
| 鉴权 | `GET /health` 免鉴权 | 200 | 仅健康检查免鉴权 |
| 方法限制 | `GET/POST /api/muse/materials/{id}` | 405 | `/materials/{id}` 仅放行 PUT/DELETE |
| 方法限制 | `POST /api/muse/bootstrap` | 405 | 方法白名单 |
| 路径守卫 | `DELETE /materials/`（空）、`DELETE materials/a/b`（多段）、`PUT materials/%20`（空白）、`GET /draws/a/b` | 404 | 单段路径参数守卫，杜绝非法 ID 穿透 |
| 反枚举 | `GET /draws/不存在ID`、`DELETE /materials/内置素材` | 400 | 「不存在或无权访问」刻意混淆两类情形，防止按 ID 探测资源存在性；内置素材不可删（仅自有自定义素材可删） |
| 请求体上限 | 2.1MB JSON POST `/materials`（上限 2MB） | 413 | `OversizeGuard` 在聚合器前拦截，声明长度 + 分块累积双路径 |
| 参数校验 | 空 categories / 未知分类 / count=99 / 非法 JSON | 400 | 分别提示「请选择 1～8 个素材分类」「未知素材分类」「组合数量必须在 1～20 之间」「Unrecognized token」 |
| 注入载荷 | 载荷 POST `/materials` + keyword 检索回读 + bootstrap 完整性 | 200/400(幂等) | 载荷以普通数据被参数化安全存储，库表完好 |

**注入载荷样本**（详见 `artifacts/sqltest.json`）：

```json
{"category":"character","name":"x'); DROP TABLE muse_material; --",
 "summary":"注入测试：Robert's; DELETE FROM muse_draw WHERE 1=1; -- …","tags":["t"]}
```

三项证据链完整：① 载荷被接受并原样存入（`id: c3a2d242-…`，无表被删）；② `GET /materials?keyword=DROP` 可按关键词检回该素材；③ 注入后 `/api/muse/bootstrap` 12 分类齐全返回 200 —— 载荷全程被当作数据处理，未进入 SQL 执行面。三轮连跑脚本幂等（载荷名带 nonce，规避同名唯一约束撞车）。

## 4. 压测（两轮，0 失败）

脚本：`scripts/loadtest.py`（16 线程）/ `scripts/loadtest-heavy.py`（32 线程）；Python `ThreadPoolExecutor`（规避 Git Bash `xargs -P` 在 Windows 的 "environment is too large for exec" 限制）；结果分轮落盘 `summary-round1.json` / `summary-round2.json`。

| 轮次 | 并发 | 总请求 | 成功 | 失败 | RPS | p50 | p95 | p99 | max |
|------|------|--------|------|------|-----|-----|-----|-----|-----|
| Round 1 混合负载 | 16 | 1,600 | 1,600 | **0** | **1,876.4** | 6.2ms | 17.5ms | 54.0ms | 81.4ms |
| Round 2 重载 | 32 | 4,148 | 4,148 | **0** | **3,176.4** | 8.9ms | 14.9ms | 21.7ms | 86.7ms |

负载构成：`GET /bootstrap` ×400、`POST /draws` ×400（1～4 分类、1～3 轮混合）、`GET /materials?limit=50` ×400、`GET /draws?limit=20` ×400；Round 2 各放大至 1,250/1,248/1,250/400。全程 H2 内存库 + Flyway V1→V5 自迁移（实例启动日志 `Successfully applied 5 migrations … now at version v5`）。

压测期间服务端 stderr **0 ERROR**（仅 4 行 JDK 25 下 Netty `sun.misc.Unsafe` 弃用警告，属正常噪声，见 `execution-logs/loadtest2.stderr.log`）。

## 5. 复现一致性（7/7 通过）

脚本：`scripts/repro-check.py`，样本：`repro-run1.json` / `repro-run2.json`（同 `seed=987654321`、`categories=[character,weapon]`、`count=3`，间隔 2 次请求文件化比对，规避内联 JSON 换行解析问题）。

| 校验项 | 结果 |
|--------|------|
| group 数 == 请求 count（3） | PASS |
| 每轮 group 的 category/name/id 序列两次完全一致 | PASS |
| 渲染文本 `content` 字段逐字节一致（1,544 字符） | PASS |
| `catalogFingerprint` 一致（`73686093cb2fb137…`，素材池未变=可复现前提成立） | PASS |
| 同分类同次不重复 | PASS |
| `seed` 回显一致 | PASS |
| `algorithm == java-random-v1` | PASS |

结论：种子 + 素材池一致时抽卡结果完全可复现，与「复现差异应以 `catalogFingerprint` 解释」的既定规则相符。

## 6. 已知限制

1. **压测为功能级并发验证，非容量上限测试**：单机 H2 内存库下 32 并发已达 ~3,200 RPS，负载仍轻；未做持续压测（soak）与内存泄漏观测。
2. **H2 内存库**：每轮为全新空库 + 冷启动迁移，未覆盖真实 MySQL 的连接池竞争、锁行为（MySQL 真实验证仍受本机环境阻塞，见交接文档）。
3. **鉴权强度**：Bearer 静态令牌 + 恒定时比较；无速率限制、无账户体系（属已立项 P1 范围）。
4. **安全核查为黑盒 + 白盒结合审查**，未做依赖项 CVE 扫描（工具链未引入，列为后续可选项）。

## 7. 证据文件索引

| 文件 | 内容 |
|------|------|
| `scripts/security-check.py` | 负面用例整合脚本（可重复执行） |
| `artifacts/loadtest/security-cases.json` / `.stdout.log` | 20/20 用例结果与原始输出 |
| `artifacts/sqltest.json` | SQL 注入载荷样本 |
| `scripts/loadtest.py` / `scripts/loadtest-heavy.py` | 两轮压测脚本 |
| `artifacts/loadtest/summary-round1.json` / `summary-round2.json` | 分轮压测结果 |
| `scripts/repro-check.py`、`repro-run1.json`、`repro-run2.json` | 复现一致性校验 |
| `artifacts/execution-logs/loadtest2.stdout.log` / `.stderr.log` | 压测实例服务端日志（0 ERROR） |