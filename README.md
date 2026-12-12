# Hermitix Muse

Hermitix Muse 是用于文章、小说、剧本和游戏剧情创作的独立灵感抽卡软件。项目自带客户端与服务端，只借鉴其他 Hermitix 项目的技术设计，**不是 `hermitix-htpc-server` 插件，也与 `hermitix-docs` 文档项目无关**。

> 接手开发、验证或发布前，请先阅读 [开发交接-索引.md](开发交接-索引.md)。


> **公开仓说明**：本仓库同时镜像到公开 GitHub。脚本与现行文档**不得**内含凭据或内网地址（门禁第 53 步
> `check-public-repo-sensitive-info.ps1` 守护）：测试机地址请用环境变量 `MUSE_DEV_HOST` 指定，默认值 `192.0.2.10` 是
> RFC 5737 保留段占位。**归档区与阶段总结等历史记录**可能保留当时的内网地址（属当时事实），阅读时按上述环境变量方式理解。
## 功能

- 创作工程：启动自动选中首个未归档工程（顶栏常驻显示）；新建工程在「设置」页；抽卡目的在抽卡页「管理目的」折叠面板中新建/编辑/停用/删除（2026-12-06 起工程切换器与项目工作台已移除）。
- 12 个素材分类、合计 2438 条离线素材（存于数据库，V6 单维度治理后每类约 200 条、历史名人类 238 条；每类 ≥20 条的 e2e 下限由测试守护）：虚构人物、历史名人、武器、道具、植物、动物、服装、旅游景点、名胜古迹、虚构世界、势力组织、情节事件。服务端数据库另存 **2 个哨兵分类**（`fiction-default` / `real-default`）用于未知分类兜底：它们**不出现在** bootstrap 的 `categories`（仍是 12 个），但参与档案字段定义（14×7 = 98 项）。分类 id 的权威来源是服务端 `muse_category` 表，客户端与第三方均以 `GET /api/muse/bootstrap` 为准。
- 预埋机制：素材由大模型在构建期生成、经格式与质量校验后随 Flyway V4 迁移一次性写入（批次号 `v4-llm-20261130`）；运行时优先使用预埋素材，不实时依赖大模型；虚构分类（character/weapon/prop/clothing/world/faction/event）素材池不足时，由服务端词库（`muse_vocab`）+ 模板本地回退生成并自动入库（批次号 `vocab-fallback-20261130`），同名幂等回读、绝不重复写入；真实分类不足时给出可读错误，建议联网补全或扩充素材。
- 素材卡片含名称、摘要、标签、六项档案与「当前状态」：档案标题按 12 个分类逐一定制（如 weapon=形制外观/属性倾向/铸造来历/实战威能/养护讲究/传承脉络），不再套用人物模板；当前状态可空、仅用户可编辑，空值标注「未提供」，预埋与回退生成一律不编造（性别、生辰八字、星座、爱好、武力值、身高、体型、三围未提供，不进数据结构）。分类属性 `contentKind`（fiction/real）存于 `muse_category`，桌面端抽卡结果按分类定制标题分层展示。
- 分类目录与业务上限存于服务端数据库（`muse_category` / `muse_setting`），桌面端连接后通过 bootstrap 接口动态获取，修改配置无需改代码。
- 多分类组合抽卡：每轮从每个已选分类各抽一张，同分类同次不重复；支持 1～8 个分类、1～20 轮组合。
- 随机抽卡与可复现抽卡：种子留空时随机生成；输入同一种子可复现相同素材池下的抽取顺序，每次响应都返回实际种子；随机抽卡后实际种子会回填到输入框。
- 服务端保留 Wikipedia 联网补全接口与素材缓存（兼容旧客户端）；桌面端已移除联网入口（2026-12-01 决策），离线预埋素材即可完成全部抽卡。
- 自定义素材：在「词条管理」页新建、编辑、删除自己的素材，按所有者隔离，检索覆盖内置、联网缓存与自定义素材。
- 抽卡历史管理：收藏、备注、“仅收藏”筛选、单条删除，以及查看原结果、按种子重抽；主界面还可一键收藏当前结果。
- 抽卡结果三种布局：单列（详情）/网格（对比）/紧凑列表（速览），信息一致、实时切换；卡片、紧凑行与工具栏均支持一键复制（含失败反馈）。
- 支持 Markdown、JSON、纯文本输出，以及复制和文件导出。
- 界面主题：浅色 / 深色双主题，设置页即切即生效并本机记住（WCAG 2.2 AA 对比度双套实测全过）。
- 独立 Netty HTTP 服务、Bearer 鉴权、H2 本地数据库，可选 MySQL。
- CLI shell 补全：`musectl completions <bash|zsh|fish|elvish>` 一键生成补全脚本（行数随命令树增长，以实际输出为准），离线安全、不需要配置文件。

## 目录

```text
hermitix-muse/
├── apps/desktop/          # Rust + GTK4 桌面客户端
├── crates/muse-core/      # 契约、参数校验和格式渲染
├── crates/muse-client/    # 独立 HTTP API 客户端
├── server/                # 独立 Java 25 + Netty 服务
├── contracts/             # OpenAPI 契约
├── scripts/               # 门禁与部署脚本（preflight/verify/e2e/deploy-local/deploy-test/release）
└── docs/                  # 四字中文分类：需求文档/方案文档/原型设计/数据资料/评审记录/交付成果
```

## 快速开始

### 1. 启动独立服务端

要求 JDK 25。以下 PowerShell 命令使用当前工作区的 Maven 安装路径，已在 Windows 上实际验证：

```powershell
cd hermitix-muse/server
$env:JAVA_HOME = 'D:\SoftWare\jdk\jdk-25.0.5.1+2'
& 'D:\workspace\apache-maven-3.9.9\bin\mvn.cmd' -B package
$env:MUSE_API_TOKEN = 'muse-dev-token'

# 起服务用部署脚本：jar 暂存副本启动，防门禁重建 target jar 损坏运行中实例
pwsh -File ..\scripts\deploy-local.ps1
```

默认监听 `127.0.0.1:18765`，健康检查为 `http://127.0.0.1:18765/health`。首次启动自动执行 Flyway 迁移，并在 `server/data/` 创建 H2 数据库。

### 2. 启动桌面客户端

要求 Rust 和 GTK4 开发运行库：

```powershell
cd hermitix-muse/apps/desktop
cargo run
```

在顶部填写独立服务地址和令牌。选择分类、轮数、格式后：

- **随机抽卡**：清空种子输入框；实际种子会自动回填输入框，可复制备用。
- **可复现抽卡**：输入带符号 64 位整数种子，或从“抽卡历史”选择“载入并复现”。
- **自定义素材**：切到「词条管理」页新建、编辑、删除自己的素材；只有 custom 来源可修改或删除。
- **收藏与备注**：抽卡后点“收藏本次结果”，或在历史窗口中收藏、备注、筛选和删除。
- **抽卡结果档案与布局**：组合卡片在名称、摘要、标签之后展示六项档案与「当前状态」（标题按分类定制，空值标「未提供」）；用布局切换器在单列/网格/紧凑列表间切换，三种布局信息一致；点卡片或行内的「⧉」复制单卡内容，工具栏「复制全部卡片」一次复制全部结果卡片。

> 可复现抽卡以分类、数量、顺序和素材池均相同为前提。联网新增素材会改变素材池；历史记录始终保留当次实际卡片与输出。

## 独立服务配置

| 环境变量 | 默认值 | 说明 |
|---|---|---|
| `MUSE_HOST` | `127.0.0.1` | 监听地址；非本机地址不允许使用默认开发令牌 |
| `MUSE_PORT` | `18765` | HTTP 端口，`0` 可用于测试随机端口 |
| `MUSE_API_TOKEN` | `muse-dev-token` | Bearer 令牌；共享部署必须修改 |
| `MUSE_JDBC_URL` | H2 文件库 | 可改为 `jdbc:mysql://host:3306/muse?...` |
| `MUSE_DB_USER` | H2 为 `sa`，其他为 `muse` | 数据库用户 |
| `MUSE_DB_PASSWORD` | 空 | 数据库密码，通过环境注入 |
| `MUSE_WEB_USERNAME` | 未设置（网页登录关闭） | 网页版登录用户名；**必须与密码同时设置**，值只放启动环境（测试值不写入任何源码/页面） |
| `MUSE_WEB_PASSWORD` | 未设置（网页登录关闭） | 网页版登录密码；与用户名同时设置后，网页端用「用户名+密码」换会话令牌 |
| `MUSE_USE_SYSTEM_PROXY` | `true` | 是否让 Wikimedia 客户端使用 Windows/macOS 系统代理；设为 `false` 可强制直连 |
| `MUSE_WIKIMEDIA_USER_AGENT` | `HermitixMuse/0.2 (...)` | Wikipedia 联网补全请求的 User-Agent；共享部署建议改成可联系到运营方的标识 |

MySQL 示例：

```powershell
$env:MUSE_JDBC_URL = 'jdbc:mysql://127.0.0.1:3306/muse?useUnicode=true&characterEncoding=utf8&serverTimezone=Asia/Shanghai'
$env:MUSE_DB_USER = 'muse'
$env:MUSE_DB_PASSWORD = '请替换为实际密码'
$env:MUSE_API_TOKEN = '请替换为独立随机令牌'
```

> 当前端到端验证使用 H2。MySQL 配置路径已实现，但尚未连接真实 MySQL 验证；桌面端已完成构建，尚未进行人工视觉与交互验收。

## API 示例

```powershell
$headers = @{ Authorization = 'Bearer muse-dev-token' }
$body = @{
  categories = @('character', 'weapon', 'world')
  count = 3
  format = 'markdown'
  online = $false
  seed = 20261123
} | ConvertTo-Json
Invoke-RestMethod -Method Post -Uri 'http://127.0.0.1:18765/api/muse/draws' -Headers $headers -ContentType 'application/json' -Body $body
```

完整接口见 [OpenAPI 契约](contracts/muse-openapi.yaml)。

## 验证

```powershell
# Java：服务层 + Wikipedia 解析 + 真实 Netty 端口集成测试
cd hermitix-muse/server
& 'D:\workspace\apache-maven-3.9.9\bin\mvn.cmd' -B test

# Rust：核心契约 + HTTP 客户端测试（workspace 级）
cd ../..
cargo test --workspace

# Rust：桌面端单测（桌面 crate 被根 workspace exclude，须单独跑；门禁第六步同款）
cd apps/desktop
cargo test --bin hermitix-muse-desktop

# GTK4 桌面端编译
cargo check

# 安全审计：RUSTSEC 依赖漏洞扫描（门禁第七步；RUSTSEC advisory 阻断，yanked 只警告）
cargo audit -n   # -n 用本地 advisory 缓存（GitHub 不可达环境）；缓存刷新: cargo audit update-db

# CLI shell 补全生成（bash/zsh/fish/elvish）
../target/debug/musectl completions bash > ~/.local/share/bash-completion/completions/musectl
```

联网内容来自 Wikipedia，响应保留来源 URL。使用在线文本时应遵守对应页面的许可与署名要求。

## 研发流程与验收证据

本项目遵循 [阶段门评审](docs/评审记录/阶段门评审.md) 与命令质量门禁（**39 步**）。

> **门禁只在本地执行**：本仓库**没有远端 CI**（Gitee / GitHub 均未配置流水线），且 **git hook 不随 `git clone` 分发**。
> 因此新克隆的仓库必须**手动装一次**开发工具与 pre-push hook，之后每次 `git push` 才会在推送前自动跑门禁；
> 别人克隆后若不装 hook，则**不会有任何自动化替你把关**——请显式运行下面的门禁入口。

```powershell
# 1) 首次克隆后：装项目本地开发工具到 tools/modules，并安装 pre-push hook
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\scripts\install-muse-devtools.ps1

# 2) 手动跑完整门禁（= pre-push 钩子里的同一入口；会自动加载 MSVC/JAVA 环境并落日志）
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\scripts\run-gate.ps1

# 3) 端到端验证（-OfflineOnly = 离线全通道；不带参含联机通道，需国际出网）
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\scripts\e2e-muse.ps1 -OfflineOnly
```

- [阶段门评审](docs/评审记录/阶段门评审.md)：G0～G5 通过；0.4.0 的 G6/G7 子项已实测（压测 / 安全 / 制品 / 干净克隆 / 远端部署），G8/G9 未进入。
- [风险登记册](docs/评审记录/风险登记册.md)与[评测计划](docs/需求文档/评估计划.md)。
- [代理单变量实验](docs/评审记录/实验记录.md)与[本地验收报告](evals/reports/local-acceptance.json)（由 `scripts/build-local-acceptance-report.ps1` 从门禁产物生成，**不要手工编辑**）。
- [发布与回退说明](docs/交付成果/发布运行手册-分卷/发布运行手册-分卷-索引.md)：0.4.0 **具备发布候选条件**，真实发版待授权；G8/G9 未进入。
