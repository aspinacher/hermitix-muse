# CHANGELOG · 卷 2/2

> 自《CHANGELOG》迁出并按章节边界切分（2026-12-09，规则22：单文件 ≤15,000 B）。
> 正文逐行原样保留；切分零丢失由脚本核验（拼接后与原文逐行严格相等）。
- **发版脚本编码缺陷修复（发版链断裂）**：跑发布干跑时发现 `scripts/release-muse.ps1`（995 个非 ASCII 字符）**在 PowerShell 5.1 下根本跑不起来**——无 BOM 的 .ps1 被按系统 ANSI 解码，中文乱码**破坏字符串字面量**导致解析失败 ⇒ **发版链一直是断的**，此前从未跑过干跑所以没暴露。现为 3 个含中文的 .ps1 补 UTF-8 BOM（字节级，内容不变），并新增 `scripts/check-ps1-encoding.ps1`（门禁第 26 步）守护：**含非 ASCII 字符的 .ps1 必须带 UTF-8 BOM**（纯 ASCII 不强制）。另新增 `scripts/check-stage-summary-sections.ps1`（门禁第 27 步）守护规则6 的**阶段总结五节齐全**——此前本仓总结只有前三节，**④环境与工具事实与⑤待确认项缺失且无人发现**，现补齐（含规则25 的 Q 项**四维独立评分**与决策队列）。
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
