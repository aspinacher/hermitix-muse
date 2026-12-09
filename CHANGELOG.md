<!-- 规则22⑪ 尺寸告警线：本文件为追加型母文件，12,000 B 告警（低于 15,000 B 硬限；当前 7,169 B 线内；追加勿越线）。
     处置：[未发布] 段保留在母文件；已发布版本段按版本区间迁 docs/数据资料/归档/变更记录-<版本区间>.md；
     母文件当前 7,169 B（线内）。滚动政策：0.4.0 发布时 [0.4.0] 迁归档下一卷，[未发布] 重新生长；每次追加前核对本行告警。 -->
# 变更记录

本项目遵循 [Keep a Changelog](https://keepachangelog.com/zh-CN/1.1.0/) 和语义化版本。


## [未发布]

> 本段为**尚未发布**的待发内容（0.4.0 未发布：远端无 v0.4.0 tag、Gitee 无 0.4.0 Release）。
> 发版时由 `scripts/release-muse.ps1` 自动把本段改题为 `## [0.4.0] - <日期>`；发布后再按滚动政策迁入归档卷。

### 新增

- **三端 CLI 全量落地（musectl，S1–S7）**：health / bootstrap / categories / 离线抽卡（`--offline`，偏好·目的·标签筛选三通道 parity）/ `draws` 历史列表 / 词条管理五命令 / 刷新 / 配置管理；oracle 夹具守护（偏好/组合向量字节级回放）。
- **暗色主题**：设置页「界面主题（浅色/深色）」即切即生效（CssProvider 热替换），选择持久化 ui-prefs.json。
- **素材批量导入导出**（Flyway V14，服务端+契约+桌面端）：自定义词条批量备份/迁移/灌库，桌面端 FileDialog 导入导出全链。
- **项目概念重设计 P1–P4**：项目成为创作工程容器（先项目后目的两级容器）、工作区目的管理、归档强制退出、组合管理页。
- **可交互 HTML 原型交付 + dev01 容器化部署**（proto-hub 共用容器，http://10.110.120.10/hermitix-muse/）与远程部署测试链（deploy-test-muse.sh + JSON 报告）。

### 新增

- **全量文档尺寸机检** `scripts/check-doc-sizes.ps1`（门禁第 17 步）：`docs/**/*.md` 全量口径（含归档区与分卷区）均 ≤15,000 UTF-8 **字节**（中文 1.74–2.23 字节/字符，按字符判会漏全部中文超限文件）；反例：注入 15,001 B 探针 → exit 1 精确报出。
- **超限文档切分工具链** `scripts/split-oversized-docs.py`（按章节边界切为分卷，逐卷**严格核验**：写入正文与原文所载行逐行相等）+ `scripts/build-volume-index.ps1`（原文件替换为索引卷）。
### 新增

- **归档/恢复客户端入口**（P1-6 收口）：需求 FUNC-01（Must）要求创作工程「新建、归档/恢复」，服务端 `archiveProject`/`restoreProject` 早已实现且在契约内，但 CLI 无 projects 子命令、桌面端无任何控件——用户误归档后无法在产品内恢复。现 CLI 新增 `musectl projects list/create/archive/restore`，桌面端设置页新增「已归档工程」区块与恢复按钮（落点依据：2026-12-06 裁定移除的是工程切换器/工作台，归档恢复不在其内；只呈现已归档工程，不引入工程切换器）。
### 新增

- **P1 页面不重复上下文名**（P2-4 收口）：偏好归属下拉原把 label 渲染成「工程名 / 目的名」，违反需求 CON-06 与原型 P-1 / W-02（判定框 □ = 当时未通过）。现改为只列当前工程的目的、label 为纯目的名（当前工程已在顶栏；工程切换器已于 2026-12-06 移除，列其他工程的目的本就是遗留无用选项）；偏好列表补归属目的名（补信息而非重复工程名）；随修复删除只写不读的 `project_ids` 死存储；新增 `scripts/check-no-context-repeat.ps1`（门禁第 18 步）守护该口径。
### 新增

- **CLI 帮助示例区块**：`musectl --help` 末尾给出 **12 条可直接复制的示例**（覆盖 health/bootstrap/categories/draw/draws/favorites/materials/projects 与机器可读输出），并附**环境变量**与**退出码契约**（此前只在设计文档里，`--help` 看不到）。示例清单是**结构化单一真源**（`cli::EXAMPLES`），并由三项测试守护：每个示例必须能被 clap 解析、示例数 ≥10、覆盖 8 个命令族——命令树改名后示例会被立刻检出。
### 新增

- **显式负反馈「换一批／不喜欢」**（跨端）：抽到不喜欢的素材可以换掉。新增可选字段 `excludeMaterialIds`（缺省/空 = 不排除 ⇒ **默认行为与既有完全一致**，2160 组 oracle 向量零影响）；服务端在**池装载后、偏好解析前**应用排除——用户显式否定**高于偏好**（即便在白名单里，被排除后也不参与抽卡；白名单严格模式命中 0 时按 FUNC-09 失败并提示，不静默回全池）。桌面端结果卡新增「↻ 换一批」与工具栏「↺ 清除排除」（**必须有复位入口**，否则用户无法恢复）；CLI 新增 `--exclude`。回归：服务端 135 测试全绿（含 oracle 向量）、桌面端 25 测试全绿、新增服务端 4 项 + 桌面端 2 项正反例。
### 新增

- **代码行数机检** `scripts/check-code-lines.ps1`（门禁第 19 步）：规则22 的「单文件 ≤800 行」此前是**裸约束**（只靠人记），本轮才发现 `MuseService.java` 在更早批次就已涨到 808 行而无人察觉。现机检源码树全部 `*.rs`/`*.java`（LF 计数 = wc -l 口径），>800 行即失败；生成物（`Cargo.lock`）不查、例外须登记。修复过程中顺带治理：删除 `MuseService` 里 3 个**多余转发层**（抽卡采样的薄封装，测试早已直接调 `MuseDrawSampler`），808 → 796 行，服务端 135 测试全绿（含 oracle 向量）证明行为不变。
### 新增

- **原型走查判定表收口 + 对称互斥清除修复**：原型走查表 W-01~W-12 此前**全部未判定**，且启发式表 H3「抽卡通道（目的 xor 分类）冲突即时清除并告知」被判「通过」——复核发现**只实现了一侧**（勾分类会清目的，选目的不清分类），用户会看到「目的已选 + 分类也勾着」直到抽卡才被拦。本轮补齐对称清除（选中目的 ⇒ 取消全部分类勾选 + 反馈），并新增 `scripts/check-prototype-wiring.ps1`（门禁第 20 步）把走查要求变成**可执行断言**（9 条规则），判定表 10 项填「通过 + 代码取证 + 机检名」，W-11 标「待目视实拍」（需实拍取证）；H3 加复核注记说明原判定依据不足。
### 新增

- **CLI `--dry-run` 破坏性操作预览**：新增全局 `--dry-run`（env `MUSE_DRY_RUN`），覆盖 `materials delete` / `materials disable` / `projects archive`——预览**只发读请求、不执行变更**，输出含机器可读的 danger 分类（`dryRun` / `dangerLevel` / `scope` / `affectedCount` / `notSimulated`）。依据成熟实践：cli-agent-spec（`--dry-run`/`--apply` 两阶段近通用约定）、Kubernetes server-side dry-run（同授权与校验但不持久化）、oneuptime 可信 dry-run 窄契约（须说明未模拟部分）、Agent-First CLI（结构化 danger 分类，不让人从散文判断危险程度）。本项目服务端无 dryRun 机制，故采用客户端侧预览并**诚实声明**服务端校验与并发变更未被模拟。回归：CLI 47→54 测试全绿（含 mock server 强验证「dry-run 只发 GET」与反例「去掉 dry-run 确实发 DELETE」）。
### 新增

- **CLI `--dry-run` 覆盖补齐 + 覆盖完整性机检**：补上 `materials update`（PUT 全量覆盖，旧值不保留、**无 undo**，是本项目最不可逆的操作）——预览逐字段 diff 并列出 `changedFields`，**旧值有/新值为空**的档案字段标记「将被清空」。另新增 `scripts/check-dry-run-coverage.ps1`（门禁第 21 步）断言**每个破坏性命令分支都必须含 `cli.dry_run` 守卫**——`--dry-run` 的价值取决于覆盖是否完整，漏一个最危险的命令用户就会误以为安全。CLI 54→56 测试全绿（含 dry-run update 只发 GET、不发 PUT 的强验证）。
### 新增

- **CLI 离线写队列 + `musectl sync`**：`--offline` 模式此前**只能抽卡不能写**；现离线时 `favorites toggle` 与新增的 `draw-note` 会**入队并立即回报**，联网后 `musectl sync` 按 **FIFO** 逐条推送，服务端确认后移出队列。队列持久化于 `~/.muse/cache/outbox.json`（原子写回；文件损坏**显式失败**，绝不静默丢弃用户离线写入）。失败分类：业务拒绝（4xx）⇒ 隔离并保留可见、不阻塞后续；网络/5xx ⇒ 保留待重试。**只收设值型操作**（收藏目标状态、备注目标文本）⇒ 天然幂等、重放安全，**服务端零改动**；新建词条不入队（服务端按同名查重，重放有歧义）。另提供 `sync --status`（离线可用、不触网）与 `--discard-failed`（用户显式丢弃已隔离条目）。依据 Outbox 模式与幂等键成熟实践（PowerSync / Filmo / monday / Corsa 等 8 个来源）。CLI 56→63 测试全绿。
### 变更

- **双侧安全审计落地**：Rust 侧 cargo-audit 纳入门禁第七步（RUSTSEC advisory 阻断、yanked 警告不阻断的分级判据，正反例双验）；serde/serde_json 升 1.0.157 修复 RUSTSEC-2026-0649/0650；Java 侧 OWASP dependency-check 跑通（NVD 本地缓存，17 依赖 0 漏洞，CVE-2026-0994 核为 Python-only 误报已 suppress）。
- **死代码清零 + clippy --all-targets 全绿**：删 5 处拆分残留死代码（残 PurposeCard/capture_popover/workspace_scenes/PROJECTS_WIDE_BREAKPOINT/notebook 字段）；修 #[cfg(test)] 迁移丢失（tests 曾编入正常 bin）与 5 处孤儿指针 doc；三 crate --all-targets 0 警告 0 错误；门禁六步全 0。
- **变更记录分层归档（规则22⑪）**：CHANGELOG 策展为四节摘要（50.8KB→3.9KB）+ 两卷归档（开发期明细 75KB / 0.1.0-0.3.0 22KB）；开发交接 §1-§164 分卷归档（母 48KB）；双索引登记。
- **代码尺寸治理（规则22）全量达标**：六超限文件全部 ≤800 行（MuseService 1790→791 / ui.rs 3038→685 / commands 1276→651 / offline-prefs 1253→571 / output 1008→605 / library_window 999→772），新增 14 个职责模块；完整拆分轨迹见 `docs/方案文档/重构拆分方法-2026-12-07.md`，逐刀明细见归档《变更记录-0.4.0-开发期完整明细.md》。
- **文档尺寸治理（规则22）**：三份超限文档按章拆分达标（原型/需求/方案）；CHANGELOG 与开发交接设告警线并分层归档（本文件结构即 22⑪ 分层态）。
- **桌面端信息架构重构（0.4.0 IA）**：去侧栏、顶栏重设计、设置页功能化（服务连接/新建工程/抽卡默认值/主题）、抽卡页瘦身（分组卡 A/B/C）。
- **文案三段式补齐**（标签无交集/保存默认值失败补「怎么办」段）与产品边界清残（清「可开启联网补全」宣传残留）。
- **工具沉淀**：`scripts/rust-import-reorg.ps1`（import 自动重排）、`scripts/check-lf.ps1`（行尾/BOM 机检前置）。

- **GTK4 弃用 API 清零**：FileChooser 族 14 处迁 `gtk::FileDialog` 异步 API（deprecated 23→0）。
- **抽卡页下方大片空白**：收起态日志 Revealer 不再占位（收起即隐藏，展开保滑动动画）。
- **deploy-local.ps1 两处真实 bug**：jar 热替换损坏（暂存副本机制固化）与变量大小写碰撞（$Jar/$jar 互撞静默跳过暂存）。
- **侧栏目的计数竞态**、截图验收钩子竞态（switch-popover 缺失）、门禁默认 JDK 坏路径（三脚本）。

### 修复

本轮（第二/三轮）的逐条修复明细已并入归档卷：**`docs/数据资料/归档/变更记录-0.4.0-开发期完整明细.md`**（规则22⑪ 分卷）。

