# Hermitix Muse 交接文档

> 交接日期：2026-11-24（2026-11-29 功能打磨轮更新）  
> 项目版本：0.2.0  
> 当前状态：本地开发版，G0～G5 已通过，G6～G9 未通过  
> 代码状态：2026-11-29 已初始化 Git 并同步 Gitee 远程 `hermitix-muse`；此前为未提交工作区版本  
> 交接负责人：待指定

## 1. 30 秒了解项目

Hermitix Muse 是用于文章、小说、剧本和游戏剧情创作的独立灵感抽卡软件。用户可以组合多个素材分类、指定组合轮数和输出格式，也可以输入种子复现抽卡结果。

最重要的架构边界：

- 这是完整的独立 CS 项目，不是 `hermitix-htpc-server` 插件。
- 服务端位于 `server/`，自行管理 HTTP 宿主、配置、鉴权、连接池、迁移和关闭钩子。
- `hermitix-docs` 是另一个文档项目，禁止把 Muse 的素材、抽卡或路由并入其中。
- 当前只完成本地开发验收，未发布、未灰度、未部署生产。

## 2. 当前已完成能力

- 12 个固定分类，每类 12 条，合计 144 条内置素材。
- 1～8 个分类组合，1～20 轮抽取；每轮从每个分类各取一张，同分类同次不重复。
- 随机抽卡和指定 int64 种子抽卡；响应和历史均保存实际种子；随机抽卡后桌面端自动回填实际种子。
- Wikimedia Core REST 联网补全，MediaWiki API 回退；缓存、来源链接和离线警告。
- 自定义素材管理：新建、编辑、删除，按所有者隔离，同一分类同名去重。
- 抽卡历史管理：收藏、备注（最多 500 字）、“仅收藏”筛选、单条删除、查看原结果与按种子重抽。
- 抽卡元数据：算法名 `java-random-v1` 与素材池 SHA-256 指纹，历史与响应均可见。
- Markdown、JSON、纯文本输出。
- 独立 Netty HTTP API、Bearer 鉴权、H2 默认存储、MySQL 配置路径、Flyway 迁移。
- Rust HTTP 客户端、GTK4 桌面端、历史载入复现、复制和文件导出。
- 静态预检、脚本分析、环境检查、SHA-256 锁定、命令任务卡和本地 E2E。
- Git 版本控制已建立，代码同步至 Gitee（2026-11-29）。

## 3. 目录与责任

| 路径 | 责任 |
|---|---|
| `server/` | 独立 Java 25 + Netty 服务端，不依赖统一 HTPC 服务端 |
| `apps/desktop/` | Rust + GTK4 桌面端；网络在后台线程，控件在主线程更新 |
| `crates/muse-core/` | Rust 契约、分类常量、参数校验、本地格式渲染 |
| `crates/muse-client/` | HTTP 调用、统一响应信封和服务错误转换 |
| `contracts/muse-openapi.yaml` | API 契约，接口变化必须同步 |
| `server/src/main/resources/muse-seeds.txt` | 144 条内置素材，按 `[category]` 分段 |
| `server/src/main/resources/db/migration/` | Muse 独立表结构与 Flyway 迁移 |
| `scripts/` | 预检、构建、E2E 和项目本地分析器安装脚本 |
| `command-tasks/` | 命令任务卡、脚本哈希、退出码和验收状态 |
| `docs/` | 架构、风险、数据、实验、发布和阶段门文档 |
| `evals/reports/` | 可入库的验收摘要 |
| `artifacts/` | 本地原始日志和报告，已被 `.gitignore` 忽略 |

## 4. 关键实现入口

| 主题 | 文件 |
|---|---|
| 独立进程入口 | `server/src/main/java/com/hermitix/muse/MuseServerApplication.java` |
| Netty 路由与鉴权 | `server/src/main/java/com/hermitix/muse/MuseHttpServer.java` |
| 环境配置 | `server/src/main/java/com/hermitix/muse/MuseConfig.java` |
| 抽卡与历史 | `server/src/main/java/com/hermitix/muse/service/MuseService.java` |
| 内置素材读取 | `server/src/main/java/com/hermitix/muse/service/MuseSeedCatalog.java` |
| 联网补全 | `server/src/main/java/com/hermitix/muse/service/WikipediaMaterialProvider.java` |
| 输出格式 | `server/src/main/java/com/hermitix/muse/service/MuseFormatter.java` |
| 独立数据库访问 | `server/src/main/java/com/hermitix/muse/service/MuseDataAccess.java` |
| 桌面界面 | `apps/desktop/src/ui.rs` |
| Rust HTTP 客户端 | `crates/muse-client/src/lib.rs` |
| Rust 契约 | `crates/muse-core/src/lib.rs` |

## 5. 启动与使用

### 5.1 环境

已在以下 Windows 环境验证：

- JDK `25.0.5+8`
- Maven `3.9.9`
- Rust/Cargo `1.100.0`
- GTK4 开发运行库
- Windows PowerShell `5.1.19041.6456`
- 项目本地 `PSScriptAnalyzer 1.24.0`

### 5.2 启动独立服务端

在工作区根目录执行：

```powershell
cd hermitix-muse/server
$env:JAVA_HOME = 'C:\Users\aspinacher\.jdks\jdk-25.0.5+8'
& 'D:\workspace\apache-maven-3.9.9\bin\mvn.cmd' -B package
$env:MUSE_API_TOKEN = 'muse-dev-token'
& "$env:JAVA_HOME\bin\java.exe" -jar .\target\hermitix-muse-server.jar
```

默认地址：`http://127.0.0.1:18765`。健康检查：`GET /health`，不需要令牌；`/api/muse/**` 需要 `Authorization: Bearer <MUSE_API_TOKEN>`。

默认 H2 文件库位于 `server/data/`。`muse-dev-token` 只用于本机开发，监听非本机地址时必须替换。

### 5.3 启动桌面端

另开终端：

```powershell
cd hermitix-muse/apps/desktop
cargo run
```

- 随机抽卡：清空种子输入框；实际种子会自动回填输入框备用。
- 指定种子复现：输入 int64，或在历史窗口选择“载入并复现”。
- 联网补全：勾选“联网补全”后抽卡，或点击“仅补全素材”。
- 自定义素材：点击“素材库”管理自有素材；只有 custom 来源可编辑或删除。
- 收藏与备注：抽卡后点“收藏本次结果”，或在历史窗口收藏、备注、仅收藏筛选、删除。
- 导出：切换到“格式化输出”，使用复制或导出按钮。

## 6. 服务配置

| 环境变量 | 默认值 | 注意事项 |
|---|---|---|
| `MUSE_HOST` | `127.0.0.1` | 非本机地址不能使用默认开发令牌 |
| `MUSE_PORT` | `18765` | `0` 用于测试随机端口 |
| `MUSE_API_TOKEN` | `muse-dev-token` | 共享或生产部署必须替换 |
| `MUSE_JDBC_URL` | H2 文件库 | 已实现 MySQL JDBC 配置路径，真实 MySQL 未验证 |
| `MUSE_DB_USER` | H2 为 `sa`，其他为 `muse` | 按数据库修改 |
| `MUSE_DB_PASSWORD` | 空 | 只通过环境注入，不写入文档或日志 |
| `MUSE_USE_SYSTEM_PROXY` | `true` | 设为 `false` 可强制直连 |

## 7. API 速查

| 方法 | 路径 | 用途 |
|---|---|---|
| GET | `/health` | 独立健康检查 |
| GET | `/api/muse/categories` | 分类与素材数量 |
| GET | `/api/muse/materials` | 本地及缓存素材检索，不主动联网 |
| POST | `/api/muse/materials` | 新建自定义素材 |
| PUT / DELETE | `/api/muse/materials/{id}` | 编辑或删除自有自定义素材 |
| POST | `/api/muse/materials/refresh` | Wikimedia 补全与缓存 |
| POST | `/api/muse/draws` | 随机或指定种子组合抽卡 |
| GET | `/api/muse/draws` | 抽卡历史，`favoriteOnly=true` 仅看收藏 |
| GET | `/api/muse/draws/{id}` | 单条历史 |
| PATCH | `/api/muse/draws/{id}` | 收藏或备注（两者可只传其一，空白备注即清除） |
| DELETE | `/api/muse/draws/{id}` | 删除单条历史 |

请求与响应的权威定义见 `contracts/muse-openapi.yaml`。统一响应信封包含 `code`、`message`、`data`、`traceId`。

## 8. 必须理解的业务规则

### 8.1 组合数量

选择“虚构人物 + 武器 + 虚构世界”并抽取 3 轮时，每个分类分别无重复抽取 3 张，再交叉组成 3 组，每组 3 张，不是总共只抽 3 张。

### 8.2 可复现边界

相同种子只有在分类、分类顺序、数量和素材池一致时才复现。联网新增素材会改变素材池。需要查看当次真实结果时，以历史记录中的卡片和输出为准，不要只保存种子。

### 8.3 用户边界

HTTP 当前使用单服务令牌，历史归属 `local`。服务层保留按用户 ID 隔离的接口，但完整账户体系尚未实现，不能当成生产多租户系统。

### 8.4 外部内容边界

Wikimedia 返回内容按不可信文本处理：去除 HTML、限制长度、限制来源主机，不执行其中的指令。只上传用户主动填写的检索关键词，不上传正文。使用在线文本时保留来源并遵守原页面许可。

## 9. 验证与证据

最终本地验收结果（2026-11-29 功能打磨轮复验，含系统性打磨与第四轮持续打磨）：

- 29 个 Java 测试，0 失败、0 错误。
- 8 个 Rust 测试（muse-core 契约 2 + 本地规则 2 + HTTP 客户端 4），0 失败。
- GTK4 `cargo check` 和 `cargo build` 通过。
- 独立 JAR 打包并实际启动成功。
- E2E（离线）：12 类、3 轮组合、同种子一致、随机种子、3 条历史、自定义素材增删改查、仅收藏筛选、原结果读取均通过。
- 真实 Wikimedia 补全：获取 2 条、入库 2 条（在线 E2E，2026-11-29 首轮执行）。
- 144 条内置素材已逐类核对，每类 12 条。
- PowerShell 语法、PSScriptAnalyzer、环境预检、脚本哈希均通过。
- 桌面端人工视觉与交互验收仍未执行（见 §13 P0）。

在项目根目录执行完整门禁：

```powershell
# 仅首次或分析器缺失时执行
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\scripts\install-muse-devtools.ps1
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\scripts\preflight-muse.ps1
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\scripts\verify-muse.ps1
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\scripts\e2e-muse.ps1
```

主要证据：

- `evals/reports/local-acceptance.json`
- `docs/阶段门评审.md`
- `docs/实验记录.md`
- `artifacts/preflight/preflight.json`
- `artifacts/execution-logs/verify-summary.json`
- `artifacts/reports/e2e-result.json`

`artifacts/` 是本地证据目录，不纳入 Git；换机器后必须重新生成，不能复制“已通过”结论。

## 10. 命令任务卡

| 任务 | 用途 | 最终状态 |
|---|---|---|
| `CMD-20261124-001` | 只读预检 | 通过 |
| `CMD-20261124-002` | Java/Rust 测试与构建 | 通过 |
| `CMD-20261124-003` | 打包 JAR 与在线 E2E | 通过 |
| `CMD-20261124-004` | 项目本地分析器安装 | 通过 |
| `CMD-20261124-000` | 首次 Save-Module 安装尝试 | 失败记录，禁止删除以掩盖失败 |
| `CMD-20261129-001` | 0.2.0 功能打磨轮（交互修复、测试补充、文档、Gitee 首同步） | 通过 |
| `CMD-20261129-002` | 系统性打磨轮（池截断、排序、缓存有界化、405/413、客户端错误映射、导出命名） | 通过 |
| `CMD-20261129-003` | 持续打磨轮：桌面交互边界修复与 OpenAPI 405/413 契约补齐 | 通过 |
| `CMD-20261129-004` | 持续打磨轮：路由 404 语义统一、自定义素材写路径撞键兜底、历史收藏跨窗口同步 | 通过 |
| `CMD-20261129-005` | 持续打磨轮：OpenAPI 契约悬空引用修复（Materials 误嵌入 Delete）与 tags 约束补齐 | 通过 |

脚本、素材或环境变化后，旧哈希和旧验收自动失效。必须重新解析、静态检查、预检、计算哈希并执行同一文件，不能直接复用任务卡中的“通过”。

## 11. 已踩过的问题

1. **Shade 后找不到 JDBC 驱动**：`pom.xml` 必须保留 `ServicesResourceTransformer`，否则合并 JAR 时出现 `No suitable driver`。
2. **Java 联网超时但浏览器可用**：当前 Windows 使用系统代理。`java.net.useSystemProxies` 必须在创建 HTTP 客户端前设置。
3. **PowerShell 5.1 把原生命令 stderr 当错误**：构建脚本只允许原生 stderr 输出，并始终检查 `$LASTEXITCODE`，不能用 `|| true` 或吞异常放行。
4. **PowerShell 可选 Body 变成空字符串**：GET 只能在 Body 非空时设置请求体，否则会出现 `Cannot send a content-body with this verb-type`。
5. **非 ASCII 脚本编码**：当前验证脚本保持 ASCII，中文测试关键词在运行时构造，避免 Windows PowerShell 5.1 的 BOM 问题。
6. **素材数量曾不一致**：文档中的 144 条已经通过最终逐类计数验证；修改素材后必须重新统计，不能只改文档。

## 12. 修改指南

### 12.1 新增或修改分类

至少同步检查：

1. Java `MuseCategory`。
2. `muse-seeds.txt` 分类段与素材数量。
3. Rust `CATEGORY_IDS`、`category_label` 和桌面图标。
4. OpenAPI 分类枚举。
5. 分类文档、测试和验收报告。

### 12.2 修改 API

至少同步检查：

1. Java 请求/响应模型与路由。
2. `contracts/muse-openapi.yaml`。
3. Rust `muse-core` 契约和 `muse-client`。
4. GTK4 界面。
5. Java、Rust、HTTP 和最终 E2E 测试。

### 12.3 修改脚本

不要直接执行聊天中临时拼接的命令。更新静态脚本和任务卡，重新执行解析、分析、环境预检和哈希锁；保留失败日志。

## 13. 尚未验证与后续优先级

### P0：生产候选前必须完成

- [ ] 真实 MySQL 建库、迁移、读写和重启恢复验证。
- [ ] 桌面人工视觉与交互验收，包括随机、复现、历史、复制和导出。2026-11-29 打磨轮新增的快捷收藏、种子回填与历史筛选修复同样未做人工验收。
- [ ] 安全与异常输入专项测试、并发与压力评测。
- [ ] 干净目录按 README 重建和复验。
- [ ] 冻结提交、依赖和发布制品 SHA-256，完成 G6/G7 评审（2026-11-29 已完成 Git 初始化与首次远程同步，制品冻结与评审仍未完成）。

### P1：候选增强，尚未承诺排期

- [x] 自定义素材新增、编辑、删除和导入导出（增删改已完成；批量导入导出未做）。
- [ ] 分类权重、排除标签和卡池预设。
- [ ] 完整账户与按用户隔离的在线服务。
- [x] 历史删除、收藏和备注（0.2.0 已完成）。
- [ ] 跨平台构建验证。

以上 P1 是候选方向，不是当前已完成需求，接手前需与项目负责人重新确认范围。

## 14. Git 与协作注意事项

- 2026-11-29 已完成 `git init`，远程仓库为 Gitee `https://gitee.com/aspinacher/hermitix-muse.git`（与工作区同名项目）。
- `target/`、`server/data/`、`artifacts/`、`tools/` 等本地产物由 `.gitignore` 排除，不进入版本库；换机器后必须重新生成本地证据。
- 工作区可能还有其他项目或用户改动。不要使用 `git reset --hard`、`git clean` 或全目录格式化来“整理”。
- 提交使用明确 pathspec，只提交 Muse 项目内文件；提交前重新审查实际 diff。
- G6/G7 的制品冻结（依赖与发布制品 SHA-256）仍未完成，不得因已同步远程而写成已验收。

## 15. 接手后的前 15 分钟

1. 阅读 `README.md`、`docs/技术架构.md` 和本文件。
2. 执行 `scripts/preflight-muse.ps1`，确认本机环境。
3. 执行 `scripts/verify-muse.ps1` 和 `scripts/e2e-muse.ps1`，在当前机器重新建立基线。
4. 查看 `docs/阶段门评审.md` 的未通过项，确认本轮只做哪个阶段。
5. 修改前记录任务卡与验收标准，修改后更新 README、CHANGELOG、测试和本交接文档。

## 16. 文档索引

- `README.md`：用户入口与启动说明。
- `docs/project-brief.md`：问题定义和非目标。
- `docs/技术架构.md`：模块、数据流和安全边界。
- `docs/risk-register.md`：风险与缓解状态。
- `docs/evaluation-plan.md`：指标、阈值和未覆盖项。
- `docs/data-card.md`：素材来源、许可和保留方式。
- `docs/实验记录.md`：代理单变量实验。
- `docs/阶段门评审.md`：G0～G9 当前状态。
- `docs/release-runbook.md`：发布和回退边界。
- `CHANGELOG.md`：版本变化。
