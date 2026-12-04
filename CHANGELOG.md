# 变更记录

本项目遵循 [Keep a Changelog](https://keepachangelog.com/zh-CN/1.1.0/) 和语义化版本。

## [未发布]

### 变更

- **三端 CLI S3——`musectl draw --offline` 离线抽卡（muse-core + muse-cli + evals oracle 守护，服务端零行为变更）**：按《三端使用方式设计》§4.2 落地本地离线抽卡。① **内核移植**（`crates/muse-core/src/offline.rs` 新增）：`java.util.Random` 48 位 LCG（`next(bits)`/`next_int(bound)` 拒绝采样忠实移植，含 2 的幂快速路径与 Long.MIN/0 高位碰撞语义）+ 池按 ID 字典序重排 + 降序 Fisher-Yates 取前 N + 零依赖 SHA-256，单共享随机流按请求分类顺序消费——与服务端 `java-random-v1` 均匀路径同流。② **oracle 向量守护**（`evals/draw-vectors.json` 新增，1080 组提交物）：服务端 `MuseService.uniformTake`（本轮从 draw 均匀分支抽取的包私有静态方法，oracle 与服务端同源）确定性生成跨种子（含 [0,1,-1,Long.MIN,Long.MAX] 边缘种子）× 池规模（1~1000 阶梯）× count（1~5）× 分类数（1~3）向量，CLI 侧 `cargo test` 回放断言选区 ids 与 `catalogFingerprint` 全等（Java 130→132）。③ **离线输入规范化**（`server_updated_at`）：服务端指纹口径的两个真实数据陷阱修复——`updatedAt` 为 null 时服务端哈希**空串**（非 0x00 空标记），且 `LocalDateTime.toString()` 零秒省略（`T00:00:00`→`T00`、`T00:05:00`→`T00:05`）而 API 恒输出完整 `HH:mm:ss`，离线侧反向折叠；现网整库（2438 条 updatedAt 全 null）曾因此指纹全库漂移而选区一致，修复后 12 分类端到端 parity 全部逐字节一致。④ **CLI offline 模式**：全局 `--offline`；`bootstrap --with-pools` 按分类分页拉启用池落本地缓存（每页大小取库内 `materials.page.size.max`，数据驱动；旧缓存无快照时兼容读回并显式失败）；offline draw 不建客户端、不需 server/token、**必须显式 `--seed`**（本地不内置随机源）、格式仅 human|json（markdown/text 为服务端透传语义，离线 exit 2）、池不足映射 **exit 4**（镜像服务端 400）；语义缩减门禁：health/bootstrap/draws/materials/favorites/refresh 挂 `--offline` 一律 exit 2（§4.3）。⑤ **归因分离**（§4.2 前置 3）：human 头部常驻「离线 source: local · 种子 · 算法」+「池快照拉取于 {ISO UTC}」（自包含 epoch→UTC 换算，黄金向量单测），explain 明示「离线指纹由本地公式计算，与服务端结果分开归因」并附可直跑复现命令；本地 json 常驻 `source:local`/`poolSnapshotAt(+Epoch)`、无 traceId。验证：`cargo test --workspace` 全绿（muse-core 7 含 1080 向量回放、muse-cli 19）；真机 parity 冒烟 **33/33**（12 分类逐类 + 多分类共享流 groups ids 与指纹逐字节一致；负面族全 exit 契约；展示层 human/json/--out）；门禁三连全绿（verify Java 132、e2e 离线 12 通道零回归）。冒烟期间定位并修复一 **部署纪律楔死**：门禁重建 jar 后未重启的手工部署服务端类加载器不一致，懒加载类连锁 `NoClassDefFoundError` 致全部 API 路由假死（/health 独活）——已按现行 jar 重启恢复，「jar 重建后必须重启部署服务」写入项目纪律。

### 新增

- **CLI S2 + 服务端 refresh 路由修复（musectl + MuseHttpServer + 契约三端）**：① **CLI 新命令族**——`draws`（历史列表，--limit/--favorite-only/--format）、`materials`（list/create/update/delete/enable/disable；create 与 update 共用档案七字段，PUT 为全量语义）、`favorites`（list + toggle <id> [--off]）、`refresh`（联网补全，分类缺省=全部分类、limit 缺省不下发由服务端取默认）。② **draw 种子幂等重试**（设计 §5.6）：连接类失败（退出码 3）且已给定种子时网络层重试一次，`--no-retry` 可关；无种子不重试（避免重复写历史）。③ **`--explain` 增强**：附「复现命令」（按实际通道 categories/purpose/combo + 轮数 + 种子 + 格式）。④ **输出口径**：非 draw 命令仅支持 human|json（markdown/text 为 draw 的服务端透传语义，列表无服务端渲染文本，不客户端另造渲染源）；json 一律完整信封（code/message/data/traceId）。⑤ **服务端修复**——`POST /api/muse/materials/refresh` 精确路径分支曾被排在 `materials/` 前缀分支之后，被单段 ID 解析吞掉（400「词条操作仅支持 enable 或 disable」，refresh 长期不可用），前移至 import/export 同组；MuseHttpServerTest 新增路由回归（Java 129→130）。⑥ **缓存键名修复**——musectl 缓存 save 写 `fetchedAt`、load 按 `fetched_at` 反序列化致解析失败、缓存静默不命中（每次 commands 重复拉 bootstrap），补 rename_all=camelCase + round-trip 回归。契约侧 muse-core `RefreshRequest.limit` 可选化（对齐 OpenAPI optional/default 20，缺省由服务端单点决定），muse-client 新增 8 个 `*_with_trace` 信封变体。冒烟 CLI-S2-01~17 全过（含 401/409/内置删除/空端口负面族）；`cargo test --workspace` 全绿（muse-cli 15）；门禁三连全绿（Java 130、e2e 离线 12 通道零回归）。

- **侧栏目的计数竞态修复 + 数据态切换器取证 + 0.4.0 验收清单增补（仅 `apps/desktop/src/ui.rs` + `docs/desktop-visual-acceptance.md`，服务端/契约零改动）**：① **竞态修复**——`connect_service` 并行发出 `load_projects`/`load_purposes`/`load_preferences`；当 projects 先返回时侧栏「当前工程 · N 个目的」按当时尚为空的 `purposes_cache` 渲染，而 purposes 后到只重绘抽卡 chips 与工作区列表、不回刷侧栏 → 计数停留在 0（与 Popover 服务端 `purpose_count` 显示 1 不一致）。修复点收敛在 `load_purposes` 成功分支补一次 `render_sidebar_current_project`（所有增删目的路径均走该函数重装，切换项目路径已由 `refresh_project_context` 覆盖，两向闭合）。② **数据态取证**——重建部署态服务（H2 文件库、:18765），经真实 API 为库内既有工程「长安蒸汽志」新建目的 1 个，`MUSE_UI_CAPTURE` 离屏截图目视确认：侧栏「当前工程 长安蒸汽志 · 1 个目的」、切换器 Popover 双行（星海设定集 0 / 长安蒸汽志 1，长安行高亮）+ ⚙ 项目工作台行、项目卡计数同步，关闭 §59.5「数据态 Popover 未取证」缺口。③ **验收清单**——`docs/desktop-visual-acceptance.md` 增补 §1.2（0.4.0 部署态：服务 pid 以 Get-Process 为准、exe 构建时间、截图钩子说明）与 §2.8（七组 0.4.0 验收条目：侧栏双区/切换器 Popover/数据态 Popover/侧栏计数一致性/五处右键新建/四页布局/空态文案口径，标注「渲染由截图已证、右键真机操作与手感留人工」）。`cargo check`/`build` 通过（14 条既有 deprecation 警告不变）；门禁三连全部重跑全绿（preflight exit 0；verify 五步 exit 0，Java 129 全过；e2e -OfflineOnly exit 0，全 12 通道 passed、bootstrapSettings=41）。
- **截图验收钩子竞态修复 + 空态文案残留清理（仅 `apps/desktop/src/ui.rs`）**：`MUSE_UI_CAPTURE` 末张 `switch-popover.png` 长期缺失的根因是「自调度定时器 pending 耗尽 exit(0)」与「末张 2.5s settle 落图」在 t=15000ms 同一时刻撞车（进程先退、末图必丢），改为确定性线性时间线（每页切页/落图两个独立定时器 + 末张后 +500ms 退出），五张截图全部稳定产出。清理两处指向已删常驻按钮的空态文案：Popover 空态改「侧栏『项目』区右键『✚ 新建工程…』」、工作区目的空态改「工作区右键『✚ 新建抽卡目的…』」。门禁三连全绿。

- **桌面端项目切换器重构 + 新建入口右键唯一化（仅 `apps/desktop/src/ui.rs` + `library_window.rs`，服务端/契约零改动）**：两块连续 UI 修正合并交付。① **项目切换器方案 A**：撤销此前顶栏左上角胶囊切换器（白字压浅紫胶囊对比度失败、文字不可见；参考 VS Code/Notion/Linear「workspace switcher 位于侧栏顶部」实践并经 A/B/C 评分由用户拍板），顶栏回归纯品牌条（仅标题 + 服务连接状态）；侧栏「项目」区顶部改为整行 `MenuButton`（当前工程徽标 + 工程名 + 名下目的数 + ▾，无工程显示「尚未选择工程 ▾」），点击弹出 Popover（标题「切换工程」+ 工程列表：● 当前/○ 其他、ARCHIVED 置灰禁选、点选即 `select_project_by_id` 切换不跳页并收起 + 分隔 + 「⚙ 项目工作台」）。② **新建入口右键唯一化**：移除全部常驻「新建」按钮——侧栏/项目工作台列表区右键「✚ 新建工程…」（侧栏项跳转工作台并展开表单卡、列表项就地展开并聚焦名称）、项目工作区目的列表区右键「✚ 新建抽卡目的…」（归档工程冻结校验在动作内执行）、组合页列表区右键「✚ 新建组合…」（原页头 `＋ 新建组合` 开关删除）、词条管理页视图区右键「✚ 新建词条…」（原表单卡「新建 / 清空」删除，动作内清空表单并聚焦名称）。统一基建 `attach_context_menu(target, items)`：`GestureClick(button=3)` 捕获右键 + `Popover.set_pointing_to` 定位弹出、项点击执行即收起；新建表单卡改 `Revealer`（默认收起、空态自动展开）。空态引导文案全面改右键口径。`cargo check` 零 error；门禁三连全绿（preflight passed / verify 五步 exitCode 0 / e2e offline passed 全通道）；`MUSE_UI_CAPTURE` 四页截图目视通过（无常驻新建按钮、侧栏切换器正常渲染）。截图钩子补 `create_dir_all` 修复输出目录缺失导致的写盘失败（仍待 0.4.0 视觉验收后删除）。

- **桌面端信息架构重构：项目框架化（侧栏双区，仅 `apps/desktop/src/ui.rs`，服务端/契约零改动）**：响应用户「项目放得太靠里、容器与功能不能并排」的批评，把「项目（创作工程容器）」从四张平铺导航卡的第四位提升为**框架级容器**（参考 VS Code 工作区/活动栏、Figma 文件树、剪映工程等主流实践）：主窗口改为 Paned(侧栏｜页面栈)——**侧栏上区「项目」容器**（🗂 面板头 + ✚ 新建入口 + 当前工程卡（「当前工程」徽标 + 工程名 + ⚙ 工作台直达）+ 切换工程列表（ACTIVE 在前/ARCHIVED 置灰禁选、当前项高亮、名下目的数徽标，点击即切换不跳页）+ 空态引导）；**侧栏下区功能导航**收窄为 4 行单列项（灵感抽卡/组合/词条管理/项目工作台，各带身份色条）。**切换入口唯一化**：删除抽卡页顶部的上下文切换 DropDown 及相关 `project_context_switch`/`project_ctx_loading` 机制（不兼容旧代码，无兼容层），抽卡页上下文行降为只读展示；侧栏点击切换 = `select_project_by_id`（设 active + 项目页选中态 → 目的一致性守卫 → 抽卡语境/目的 chips/侧栏容器/（已构建时）工作台四联动，与项目卡点选、「用此项目抽卡」同源）。项目页更名「项目工作台」。`load_projects`/`load_projects_page` 数据到达均同步 `projects_cache` 与侧栏渲染（连接即有列表，不依赖先进工作台）。用户可见文案统一改口径（「去项目页」→「项目工作台」/「左侧项目区」）。门禁三连全绿；`cargo check` 零 error。

- **桌面端四页布局统一重构（仅 `apps/desktop/src/ui.rs` + `library_window.rs`，服务端/契约零改动）**：响应用户「按钮堆积、布局混乱」反馈，将抽卡/项目/组合/词条管理四个一级页面统一到同一套视觉语言——① 每页**页头卡**（标题 + 副题 + ↻ 刷新收右侧，白卡细边 + 页面身份色底线：抽卡页靛蓝 / 项目·组合页琥珀 / 词条管理页青绿 `#BFE6E6`）；② 操作区**主次分层**：主操作（抽卡/保存/用此项目抽卡）独占一行 `btn-primary`，次要维护操作（编辑/停用/删除）收拢为 `btn-soft` 第二行，消除横向堆积；③ **分区分卡**：项目页「新建/管理选中」步骤卡（① ② 徽章）+ 工作区双栏（窄窗 `PROJECTS_WIDE_BREAKPOINT=980` 纵堆，400ms 轮询过界切换不重建子组件）、抽卡页左栏三张分组卡（工程与目的/词条偏好/抽卡参数）、词条管理页筛选卡 + 视图切换卡 + 分页卡 + 表单卡（✎ 徽标）；④ 新增 CSS 令牌（`library-header`/`library-group-title`/`step-badge--manage` 等，命名与既有 panel-card/step-* 体系一致）。所有页面功能、字段、流程、signal 连接与 widget 引用零变化；`cargo check --manifest-path apps/desktop/Cargo.toml` 零 error；门禁三连全绿（preflight passed / verify 五步 exitCode 0（Java 129）/ e2e offline passed 全通道，含 V14 导入导出通道）。

### 新增

- **三端使用方式之 CLI S1 MVP——`musectl`（新增 `crates/muse-cli`，服务端零改动）**：按 `docs/三端使用方式设计.md` 落地命令行客户端。五命令族：`health`（探测服务态）、`bootstrap`（分类目录+业务上限字典，带本地缓存 `~/.muse/cache/bootstrap.json`，TTL 走 `MUSE_CACHE_TTL_HOURS`，未设不过期）、`categories`（分类列表+计数）、`draw`（抽卡：`-c/--categories` 逗号分隔、`-r/--rounds`、`--seed`、`--format`、`--out`、`--explain`；本地 `muse_core::validate_draw` 预校验后走服务端）、`config`（`set/get/list` 多 profile 管理）。**退出码契约**：0 成功 / 2 用法本地错误 / 3 连接失败 / 4 服务端业务拒绝 / 5 服务端内部错误。**配置优先级**：命令行 flag > 环境变量（`MUSE_SERVER_URL`/`MUSE_TOKEN`/`MUSE_PROFILE`）> profile defaults > 内置展示层缺省（仅 `format=human`，请求格式映射 Human→Markdown）；token 支持 `${VAR}` 插值，打印一律脱敏（前4+\*\*\*+后2）。**反硬编码**：无任何内置 server/token 默认，缺失显式失败；渲染单一源（markdown/text 透传服务端 `DrawResponse.content`，human 为本地表格，json 输出完整信封）。契约侧 muse-core 新增 `Health` 结构、muse-client 新增 `health()`/`draw_with_trace()`（traceId 透传 + 错误携带 trace_id），workspace 纳入 muse-client path 依赖。测试：muse-cli 8 项全绿；冒烟 CLI-01~11 全过（UP/exit3/信封+ traceId/同种子复现一致/exit4/exit2 显式/env-only/脱敏）；门禁三连全绿（verify rust-tests 含 muse-cli 8 项、Java 129、e2e 离线 12 通道零回归）。

- **素材批量导入导出（Flyway V14，服务端 + 契约 + 桌面端）**：自定义词条的批量备份/迁移/灌库通道。服务端 `POST /api/muse/materials/import`（items 非空、数量上限来自设置 `material.import.batch.max=500`（范围 1~10000，改库即时生效）；逐条复用单条录入校验链，单条业务失败容错——记录 `errors:[{index,name,reason}]` 后继续；同名跳过语义与单条创建一致（同分类、忽略大小写、查重域含内置/联网缓存/自有词条），批内重复一并跳过，唯一键竞态兜底转 skipped；条目可选 `status=DISABLED` 导入后停用；响应 `{total,imported,skipped,failed,errors}`）与 `GET /api/muse/materials/export?category=`（仅当前用户自定义词条，**含停用**，不含内置种子与联网缓存；响应 `{kind:"hermitix-muse-materials",version,exportedAt,category,count,items}`，item 含 id 供审计与按 id 清理，业务字段与导入条目对齐——导出文件可直接回灌，同名跳过 → 幂等）。契约三端同步（OpenAPI 两端点 + 六 schema；muse-core `MaterialImportItem/Payload/Error/Result/ExportItem/Export`（含 `to_input`/`to_import_item` 转换器）；muse-client `import_materials/export_materials`）。桌面端词条管理页布局切换右侧新增「导入/导出」入口（FileChooserNative 非模态对话框；导入兼容导出文件与请求体两种 JSON 形态，失败明细逐条落日志（前 10 条）；导出按当前分类筛选过滤、落盘为 pretty JSON）。单元测试 MaterialImportExportTest 4 项（计数容错/上限走库值/导出仅自有且回灌幂等/owner 隔离）；e2e 新增 `importExportChannel` 断言组（导入计数与容错/空列表与 GET 405 拒绝/导出含停用/整包回灌全幂等/按导出 id 清理）；设置键 40→41。**编号说明：V14 已被导入上限占用，P3 风格/保底顺延 V15。**

- **抽卡页「先项目后目的」两级容器布局（仅 `apps/desktop/src/ui.rs`，服务端/契约零改动）**：按用户设计原则「先有项目，才有抽卡目的」重构左栏层级——抽卡目的区从与项目上下文行同级的扁平区块，收进带靛蓝左边框的二级子面板（`purpose-subpanel`），标题动态显示「抽卡目的 · {当前项目名}」；未选项目时目的子面板整体隐藏，改显引导行（「抽卡必须发生在创作工程内…」+「去项目页」直达按钮），子面板头部亦有「去项目页」入口；`refresh_project_context` 统一联动两容器显隐与标题；目的空态文案统一为「先项目 → 再目的 → 抽卡」顺序表述。门禁三连全绿（preflight passed / verify 五步 exitCode 0（Java 125）/ e2e offline passed 全通道）。附带：重建 `MUSE_UI_CAPTURE` 临时离屏截图钩子（0.3.0 验收后曾删除）用于界面验收——窗口渲染树经 gsk Renderer 落 PNG（`snapshot_child` + 白底垫层，gtk4 feature v4_14），**0.4.0 视觉验收完成后必须删除**。
- **项目概念重设计 P1 收尾——工作区目的管理与归档强制退出（仅 `apps/desktop/src/ui.rs`，服务端/契约零改动）**：项目工作区目的行内联三操作补全 P1 验收清单③——「编辑」（新建/编辑共用一件表单，编辑模式回填名称与词条勾选态；已不在启用池的停用词条以受控勾选行保留，PUT 全量更新不丢配置；保存后表单复位新建态）、「停用/启用」（PUT 全量保原名称/词条组合仅翻转 enabled；停用选中目的同步清空抽卡页选中态；停用目的 chip 标注「已停用」且不可选用——停用目的服务端拒绝抽卡）、「删除」（两步确认：首点进确认态警示，编辑/停用操作或列表重建自动解除；被删目的为选中/编辑目标时同步清空对应语境）。D6 归档即冻结语境补全验收④：归档当前抽卡工程时清空当前项目与选中目的并复位工作区表单/删除确认态；`load_projects` 语境延续与自动选择分支均排除 ARCHIVED（归档后重载不回落已冻结工程）；新增 `sync_active_purpose_to_project` 语境一致性守卫——项目切换/退出后选中目的不属于当前项目或已停用即清空，杜绝携带跨项目/停用目的发起抽卡。`cargo check --manifest-path apps/desktop/Cargo.toml` 零警告。
- **项目概念重设计 P1——项目成为创作工程容器（仅 `apps/desktop/src/ui.rs`，服务端/契约零改动）**：按 `docs/项目概念设计方案.md` 将项目从「抽卡目的表单里的配置项」重设计为创作工程容器与一级抽卡语境。抽卡页删除项目 DropDown、行内「＋ 项目」/归档入口与目的表单项目字段，改为顶部「当前项目」上下文行（下拉切换工程、当前项目名、无项目引导）；抽卡目的 chips 只列当前项目名下目的（按名称排序、跨重载保留选中）；目的定义入口统一迁至项目页「项目工作区」——选中项目卡即展开工作区，含名下目的 chips 与页内定义表单（表单无项目字段，归属取当前项目上下文），「用此项目抽卡」设为当前项目并直接抽卡。新增「抽卡必有工程」前置拦截（Q3，无当前项目不放行抽卡）；组合卡标注「全局组合」（P1 口径）；导航卡/状态栏/空态文案全面去从属化。`cargo check --manifest-path apps/desktop/Cargo.toml` 零警告；门禁三连全绿（preflight passed / verify 五步 exitCode 0 / e2e offline passed）。
- **组合化重设计 P1——组合定义与维度字典（Flyway V13，服务端 + 契约）**：按《灵感抽卡组合化重设计》落地组合（Combo）管理通道。`muse_combo`（owner 隔离、同 owner 名称唯一、ENABLED/DISABLED 状态机、上限来自设置 `combo.max.per.owner=50`）+ `muse_combo_slot`（PK combo_id+slot_index，槽位候选来源 entryIds/categoryId/tagFilter 至少一种，`tag_filter_json` 与偏好 tagRule 同构、`entry_ids_json` 显式词条、`count` 单槽张数区间 [1, `combo.slot.count.max=8`]，槽位数量上限 `combo.slots.max=8`、槽名/组合名长度上限可配）；`muse_tag` 加 `dimension` 列并回填 12 维度字典（12 行结构标签：档案型标签 dimension=自身名，元维度「标签」归入「主题」），`bootstrap` 下发 `tagDimensions`（维度名 -> 启用标签数）。端点：`GET/POST /api/muse/combos` 与 `GET/PUT/DELETE /api/muse/combos/{id}`、`POST ?action=enable|disable`（DISABLED 组合冻结编辑；内置全局组合 owner='' 不可删除；校验失败 400 反枚举）。`muse_draw` 预加 `combo_id`/`combo_snapshot_json` 可空列（P2 抽卡通道使用，本期不写入）。设置键 35→40。契约 OpenAPI（combos 端点、Combo/ComboSlotSpec/ComboTagFilter schema、Tag.dimension、Bootstrap.tagDimensions）/muse-core（Combo 结构体与 tagDimensions）/muse-client（combos CRUD）同步；ComboTest 8 项 + TagTest/MuseRuntimeCatalogTest 断言更新全绿（Java 117 项）；e2e 新增 `comboChannel`（CRUD + 槽位回显 + 停用禁改 + 维度字典断言）；组合抽卡通道引擎见下条（P2，本期同步交付）。P3（V14 风格/保底）后续交付；P4（桌面组合管理页）本期同步交付，见下下条。
- **组合化重设计 P2——组合抽卡通道引擎（服务端 + 契约 + 测试）**：`DrawRequest.comboId` 组合抽卡通道端到端落地（启用 V13 预加列）。互斥族：comboId 与 categories/purposeId/tags/preferenceIds 同传均 400（偏好复合裁决属协调规则引擎范畴，本期不做）；count 固定为 1；组合须存在且属于当前用户（未知/越权 400 反枚举）且 ENABLED（停用 400 指名）。槽位池装载：entryIds 显式词条（按 V12 语义过滤停用词条、过滤不可访问）优先，否则 categoryId 启用池，再按 tagFilter include 命中保留/exclude 命中剔除；池不足 400 并指明槽名（池大小 × 需求张数可读）。确定性：`slot_seed(i)=SHA-256("combo-seed-v1|seed|comboId|slotIndex")` 前 8 字节，槽内均匀无放回；算法标识 `java-random-c1`；`combo_fingerprint=SHA-256(组合快照 JSON + 各槽位定义 + 各槽位候选池摘要)`（64 位十六进制）。落库：`muse_draw` 写入 `combo_id`/`combo_snapshot_json`，快照含 id/name/description/status/slots（槽位定义全量）；历史接口回显 comboId/comboSnapshot（legacy 行两字段为 null、不回填）。响应装饰：组合词条带 `slotName`（仅组合抽卡结果填充）。契约三端同步（OpenAPI `DrawRequest.comboId`/`DrawResult.comboId|comboSnapshot`/`Material.slotName` 与 `java-random-c1` 说明、muse-core `combo_id`/`slot_name`、muse-client 构造点）；ComboDrawTest 8 项新增（单组按槽序展开/slot_seed 同种子复现/互斥族/count 必须为 1/停用与未知组合/池不足定位/槽位三种来源与 tagFilter/落列与历史回显），全测试 117→125 全绿；e2e 新增 `comboDrawChannel` 断言组（抽卡 + 复现 + 互斥 + 停用拒抽 + 历史回显）。不兼容更新：`MuseDrawRequest` 增加 comboId 组件、`MuseDrawResult` 增加 comboId/comboSnapshot 组件，测试与调用方全部按新签名更新（52 处，无兼容层）。
- **组合化重设计 P4——桌面组合管理页（仅 `apps/desktop/src/ui.rs`，服务端/契约零改动）**：组合以第四个一级导航项（「🧩 组合」）获得独立管理页。组合卡列表整卡点选互斥（已启用在前、已停用置灰在后，徽标区分状态，meta 展示槽位摘要与创建日期）；管理操作含新建/编辑共用表单（名称 + 说明 + 动态槽位行；槽位行 = 槽名 / 来源（分类池｜指定词条）/ 分类下拉或词条 ID 列表 / 张数 SpinButton / 标签含排输入，来源切换互斥显隐，移除行，行数受服务端 `combo.slots.max` 前置拦截）、编辑=选中定义全量回填 PUT、停用/启用、删除两步确认（选中变更或翻页自动复位）、刷新。组合抽卡入口：选中组合「用此组合抽卡」→ 激活组合通道（`active_combo` 状态 + 配置区横幅常驻 + 分类 chips 与抽卡目的 chips 置灰）→ 跳转抽卡页以 comboId 请求（count 固定 1、分类/目的空载、不经 legacy 校验）；横幅「退出通道」恢复普通抽卡；历史复现读 replay.combo_id、不依赖当前激活态。结果按槽分区渲染：`render_group_card` 按 `slotName` 连续分组（「槽位 · X」徽标 + N 张节头），非组合结果零退化；紧凑行标题追加槽位序列；单条复制文本前缀「【槽位 X｜分类】名」。业务上限全部来自 bootstrap 下发设置（`combo.slots.max` / `combo.slot.count.max` / `combo.name.max.length` 经 muse-client Bootstrap → Limits），客户端零硬编码。停用组合禁抽卡禁编辑（服务端 P2 约束的入口前置显式反馈）。门禁三连全绿；P3（V14 风格/保底）与 0.4.0 发版链为下一阶段。

## [0.3.0] - 2026-12-02

### 新增

- **项目一级页（桌面端）**：项目作为一级业务概念获得独立导航卡与页面（「🗂 项目」），不再只藏在抽卡目的表单的项目下拉里。页面提供：项目卡列表（ACTIVE 在前、ARCHIVED 虚线置灰在后，徽标区分进行中/已归档，展示目的计数与创建日期，整卡点选互斥）；管理操作（新建、重命名、归档/恢复、刷新全部页内完成，归档/恢复按钮文案随选中项目状态切换）；选中项目卡供重命名与归档定位，重命名 PUT 全量携带原 description 不清空描述。项目页与目的表单、抽卡页目的分组三处数据联动刷新（任一处变更同步其余两处）；连接服务后若项目页已构建自动重载。仅 `apps/desktop/src/ui.rs`，服务端/契约零改动。
- **抽卡目的按项目分组布局（桌面端）**：抽卡页目的芯片由平铺改为按项目分组（Project 1..* Purpose 层级呈现）——ACTIVE 项目组在前、ARCHIVED 组在后并整体置灰冻结（组标题含目的计数），孤儿目的归「未归属项目」防御组；选中目的跨重载保留（`active_pending_id`），新建项目后自动定位选中（`project_pending_select`）；目的名 placeholder 口径修正为「同一项目内唯一」，偏好页目的标签加项目前缀。仅 `apps/desktop/src/ui.rs`，服务端/契约零改动。
- **词条状态与分页管理（Flyway V12）**：`muse_material` 新增 `status`（ENABLED/DISABLED，默认 ENABLED，存量全量回填）+ 索引 `idx_muse_material_status`；新增设置键 `materials.page.size.default=20`、`materials.page.size.max=200`（设置键 33→35）。语义：**停用=退出抽卡启用池**（`listAccessibleEnabled` 过滤，目的词条同样过滤 DISABLED 且全停用给专门错误），管理视图与查重仍走全量（`listAccessibleAll`）；状态切换对所有来源开放（内置 owner='' / 自有 custom），`POST /api/muse/materials/{id}?action=enable|disable`，同态切换幂等、未知 action 400。`GET /api/muse/materials` 重写为分页信封（`MaterialPage{items,total,page,size}`；参数 category 可空 / q 关键词 LIKE（服务端预转义 |、%、_，保持字面包含）/ status / sort 白名单（recent|name）/ page / size（size≤0 取设置默认、超限夹取 max）），旧全量列表出参（`data` 数组）不再保留（不兼容旧代码）。桌面端词条管理页三布局（列表/卡片 3 列均匀网格/表格）共用同一页快照、切换布局不重查不丢筛选；状态筛选、排序、每页档位（来自 bootstrap 两键，客户端夹取去重）、上一页/下一页与页码信息、行内详情/编辑/停用启用/删除（行内二次确认）即时刷新。契约 OpenAPI/muse-core/muse-client 同步（Material.status + is_enabled、MaterialPage、materials_page/set_material_status）；MaterialStatusTest 4 项 + MuseHttpServerTest 分页与状态集成用例 + e2e `entryChannel`（23 项 MySQL 同步全过）全绿（Java 109）；真实分类（plant）池空 400、虚构分类池空走 V4 生成回退的语义边界写入 docs/mysql-verification.md §7.4。

- **标签与档案字段数据化（Flyway V11）**：新增 `muse_tag`（名称全局唯一、ACTIVE/MERGED/DISABLED 状态机、MERGED 沿 `merged_into` 指向存活标签）、`muse_material_tag`（素材 × 标签关联，合并不物理迁移关联行）、`muse_category_field`（分类档案字段定义：12 分类 × 7 字段 + fiction-default/real-default 两回退哨行 = 98 行，标题源自旧版桌面端常量的数据化提取）。存量素材标签逗号串经递归 CTE 拆分灌入（H2 MODE=MySQL 与 MySQL 8 通用，种子标签 id=name 确定性行）。`GET/POST /api/muse/tags` 与 `POST /api/muse/tags/{id}?action=rename|merge|disable|restore` 端点；自定义素材、联网缓存、回退生成三条写入路径统一同步标签注册；`DrawRequest.tags` 多标签 AND 筛选（与 `purposeId` 互斥 400；MERGED 沿链归一——筛选新名命中旧名素材，筛选旧名归一到存活标签；DISABLED/未知 400 反枚举；空交集 400 不静默回全池；上限来自 `draw.tags.max.count`，0=禁用）。`bootstrap` 下发 `categoryFields`，桌面端档案标题全面改读服务端定义（移除 `ui.rs` 12 组硬编码常量），未知分类按 contentKind 回退哨行；抽卡页新增标签筛选输入（顿号/逗号分隔、超限前置提示、与目的互斥前置提示）。设置键 31→33（新增 `draw.tags.max.count`、`tag.list.limit.max`）。契约 OpenAPI/muse-core/muse-client 同步；TagTest 12 项 + HTTP 集成用例 + e2e `tagChannel`/`categoryFields` 断言全过（Java 104 项）。
- **抽卡偏好体系（Flyway V9）**：新增 `muse_preference`（owner 隔离、同 owner 名称唯一；`purpose_id` 应用层校验，`'*'` 表示全局跨目的），`muse_draw` 加 `pref_snapshot_json`（可空不回填）；`POST/GET/PUT/DELETE /api/muse/preferences` 与 `DrawRequest.preferenceIds` 端到端落地。三模式：whitelist（定池；intersect 组先取交、union 组后置求并；strict 池不足返回 400 指名偏好，非 strict 丢弃并告警）、exclude（命中出池）、weight（boost/decay/cap 命中加成、未命中衰减，多权重叠乘并钳制到 setting 阈值区间）。裁决全序：分类级 > 全局级，同级 priority 降序、created_at 升序、id 字典序。加权路径用指数键 `k=-ln(u)/w` 无放回抽样（算法标识 `java-random-w1` + `preferenceAwareFingerprint`），白名单生效时禁用生成回退；无偏好路径零退化（逐字节同 `java-random-v1` 指纹）。权重阈值以千分比整数存于 muse_setting（9 个 preference.* 键）。桌面端增「词条偏好」区块：列表/启用切换/删除 + 页内表单（归属目的、作用范围、模式下拉、词条勾选、标签规则、倍率参数）。归档项目冻结名下目的的偏好变更；`preferenceIds` 三态语义（null=全部启用、空=显式不带、非空=收窄，越权/未知 400 反枚举）。契约 OpenAPI/muse-core/muse-client 同步；PreferenceTest 12 项 + HTTP 集成用例 + e2e `preferenceChannel` 断言全过。
- **项目归属层（Flyway V8）**：新增 `muse_project`（owner 隔离、名称唯一、ACTIVE/ARCHIVED 生命周期），`muse_purpose` 加 `project_id`（归属排他、项目内名称唯一、创建后不可变），V7 存量目的自动归入迁移项目行。归档项目的目的冻结（不可建/改/抽卡），恢复后解冻；`GET/POST /api/muse/projects` 与 `/{id}` PUT（改名）/ POST `?action=archive|restore`（归档/恢复）端点；`projectId` 为 PurposeInput 必填字段。桌面目的表单增加项目选择 + 页内新建/归档入口。契约 OpenAPI/muse-core/muse-client 同步；ProjectTest 7 项 + PurposeTest 12 项 + e2e projectChannel 断言全过。
- **抽卡目的自定义配置（Flyway V7）**：新增 `muse_purpose` + `muse_purpose_term`（目的直连词条组合、按 owner 隔离），`muse_draw` 加 `purpose_id` / `purpose_snapshot_json`；`POST/GET/PUT/DELETE /api/muse/purposes` 与 `DrawRequest.purposeId` 端到端落地。校验：至少一词条、去重、存在性与归属、长度上限（阈值来自 muse_setting）；目的通道与 categories 直传互斥，抽卡池严格限定为所选词条组合、历史写快照。桌面端移除硬编码五预设，改为服务端目的 chips + 页内定义表单（名称 + 词条勾选）。契约 `muse-core` / OpenAPI 同步；PurposeTest 9 项 + e2e `purposeChannel` 断言全过。
- **词条单一维度治理（Flyway V6）**：原 V4 的 240 张「完整卡片」（一卡聚合命名/外观/性格/背景/能力/习惯/关系 + 3 标签）拆为 2438 条单维度词条（每类 200～238 条，批次号 `v6-term-dim-20261201`）；历史人名组合串拆为专有名 + 身份/表字/别号/本名；每条仅一个维度标签、档案列一律为空。拆分规则固化在 `scripts/term-split.py`（`--sql --csv` 可重建迁移与清单），清单 `docs/维度词条清单.csv`，说明 `docs/词条单一维度治理.md`。`SeedQualityTest` 重写为 11 项新口径断言，e2e 报告字段 `characterArchiveFields` 改为 `characterTermDimensions`；门禁三连（preflight / verify 五步 / e2e 离线）全绿。
- 人物卡「当前状态」字段全链路：`muse-core`/OpenAPI 0.3.0 契约增补 `currentStatus`（nullable），服务端 V5 迁移 `muse_material` 加列**不回填**，模型/Mapper/Service 同步；桌面端卡片与素材库表单增「当前状态」区块，空值显式标注「未提供（暂无数据；可在素材库编辑补充，系统不会代填）」。
- 「不编造」守护：`SeedQualityTest.noMaterialInventsCurrentStatus` 断言 240 条预埋素材的 `currentStatus` 必须为空；`MuseGenerationService` 文档与测试锁定「回退生成不得编造当前状态」；性别、生辰八字、星座、爱好、武力值、身高、体型、三围未提供，不进数据结构、不进界面、不进生成引擎。
- 档案标题按分类定制（模板错用重构）：12 个分类各有一组六档案标题（如 weapon=形制外观/属性倾向/铸造来历/实战威能/养护讲究/传承脉络，prop=外观形制/灵力秉性/来历流转/异能效用/启用讲究/与主因缘），消除「武器套用人物档案」的错配；未知分类回退 fiction/real 通用组；素材库表单标题随所选分类动态重建。
- 抽卡界面布局重构：单栏堆叠改 Paned（左配置栏 352px + 右结果区），场景与分类改 chips、连接收纳进顶栏 Revealer、主抽卡按钮常驻配置栏底部、状态行移至结果区底部；结果区成为页面主视觉焦点。
- 卡片布局切换与一键复制：结果区支持单列（详情）/网格（对比）/紧凑列表（速览）三种布局，信息内容一致、样式统一；卡片头部、紧凑行、结果工具栏三处均可在家复制（单卡/单行/全部），复制成功与失败（无剪贴板、无内容、未抽卡）均有明确状态反馈。
- 文档：`docs/分类二级细分.md`（12 个一级类别 × 6 个二级子类，未入库待确认）；`docs/抽卡目的属性方案.md`（五目的属性/互斥/概率/保底/配置结构设计，未实施）；`docs/素材分类扩展.md`（新增 8 个分类的只加行方案与影响面，未实施）。
- 安全核查与压测（P0 收口）：静态核查 5 项无隐患（mapper 无 `${}` 拼接、`MessageDigest.isEqual` 恒定时鉴权、单段路径守卫 404、方法白名单 405、非本机绑定强制独立令牌）；负面用例 20/20 脚本化（`artifacts/loadtest/security-check.py`，可重复执行），覆盖 401/404/405/400/413 与 SQL 注入载荷三链证据；两轮压测 0 失败（16 线程 1,600 请求 1,876 RPS；32 线程 4,148 请求 3,176 RPS）；同种子复现一致性 7 项校验全过。报告见 `docs/security-pressure.md`。
- 预埋机制（0.3.0）：素材改为构建期由大模型生成、经格式与质量校验后随 Flyway V4 迁移一次性入库（12 类 × 20 条，批次号 `v4-llm-20261130`）；运行时优先使用预埋素材，不实时依赖大模型；同名幂等回读、绝不重复写入；`seed_batch` 列记录批次，用于版本追溯。
- V4 迁移新增档案体系：`muse_material` 增加外貌/性格/背景经历/能力技能/习惯偏好/人际关系六列（可空，展示时有值才显示）；人物卡强制真实姓名（2～4 字，拒绝概念梗式描述），真实分类按语义映射档案含义（形态样貌/气质特征/历史沿革/用途看点/时节习性/文化关联）。
- 分类内容属性 `contentKind`（fiction/real）：7 个虚构分类（character/weapon/prop/clothing/world/faction/event）预埋为主、可回退生成；5 个真实分类（historical-figure/plant/animal/attraction/landmark）以联网补全为主。桌面端与 OpenAPI/MuseCore 契约同步暴露该属性。
- 回退生成引擎 `MuseGenerationService` + 词库表 `muse_vocab`（V4 第 6 节，7 个虚构分类各 6～7 个词位）：虚构分类素材池不足时用词库 + 本地模板组合生成并自动入库（source='generated'，owner='' 全局共享，批次号 `vocab-fallback-20261130`），生成前按名称回读库内已有素材保证幂等，撞名换一组词重试，词库组合空间不足给出可读错误；生成物料与手工物料过同一套质量闸门（Java 新增 9 个测试）。
- 桌面端抽卡结果档案分层渲染：名称/摘要/标签之后按重要度展示六项档案，标题按 `contentKind` 分流（人设六档案/写实六档案）；素材库表单补齐六档案录入与回填。
- E2E 离线门禁新增：fiction/real 分类属性计数断言、抽卡结果人物卡中文姓名与六项档案完整性断言；报告增加 `fictionCategories`、`realCategories`、`characterArchiveFields` 字段。
- 数据库化改造：新增 `muse_category`（分类目录）与 `muse_setting`（业务配置）表，Flyway V3 迁移一并写入 240 条内置素材（12 类 × 20 条，离线即可完成 20 轮抽取）；分类、素材池与业务上限全部来自数据库，删除静态种子运行时依赖（`MuseSeedCatalog`、`muse-seeds.txt` 已移除）。
- 新增 `GET /api/muse/bootstrap`：一次返回数据库分类目录与业务上限；桌面端连接后据此动态构建分类复选框、轮数范围与输入长度上限，分类/配置修改无需改代码与重新分发。
- 运行时配置读取组件 `MuseRuntimeCatalog`：常规业务参数每次操作读取当前数据库值（修改即时生效）；配置缺失、类型错误或越界时返回可读错误，不允许静默回退代码默认值。HTTP 请求体上限因 Netty pipeline 需启动时确定，读取后重启生效。
- 修正 `uk_muse_material_name` 唯一键语义缺口：重建为 `(category, name, source, owner_user_id)`，不同所有者的自定义素材可同名，同所有者同名仍被拒绝（V3 迁移，兼容 H2 MySQL 模式与 MySQL 双语法）。
- E2E 离线门禁新增 bootstrap（12 分类 + 15 配置）、每类内置 ≥20、单分类 20 轮同种子可复现且不重复等断言。
- `开发交接.md` 新增数据库化改造交接章节，明确数据结构、读取逻辑、验收边界、风险与下一步计划；原 `HANDOFF.md` 更名为 `开发交接.md`，相关引用同步更新。
- 桌面端主界面新增“收藏本次结果”快捷按钮：抽卡或载入历史原结果后，可一键收藏或取消收藏，无需打开历史窗口。
- 随机抽卡后把实际种子回填到种子输入框，状态栏同步说明，便于复现与转记。

### 移除

- 桌面端「联网补全」功能入口（用户 2026-12-01 决策）：移除高级选项面板、联网开关、检索关键词输入与刷新调用，`DrawRequest` 固定 `online=false`/`query=None`；服务端 `/api/muse/refresh` 接口与既有联网缓存数据保留（兼容旧客户端与存量数据）。

### 修复

- 契约对齐：抽卡即时响应的目的快照字段从 `purposeSnapshotJson`（JSON 字符串文本）改为 `purposeSnapshot`（对象），并补齐 `prefSnapshot` 对象字段，与 OpenAPI/Rust 契约一致（V7 实施遗留的序列化漂移，本次修正）。
- **安全：jackson 升级 2.20.0 → 2.23.0**（OSV 依赖漏洞扫描发现 16 条通告，其中 CVE-2026-89425/89407/68494/91777 共 4 条 HIGH DoS 落在服务端反序列化请求体的可达路径；RCE 面 2 条因未启用多态类型处理而不可利用，升级一并关闭）。升级后门禁全绿（Java 59 测试 0 失败），依赖复扫 163 包清零。报告见 `docs/dependency-scan.md`。

- `MuseGenerationService` 档案校验改用 `java.util.Arrays.asList`：`List.of(...)` 遇 `null` 元素抛 NPE，导致含空档案的合法输入被拒（Java 修复并补测）。
- 回退生成措辞去拟人化：weapon 模板「秉性」改「属性倾向」、prop「性子」改「灵力秉性」、clothing「像主人一样」改「近于……的气质」、world「脾性」改「气场」，避免无生命物被赋予人物化描述；质量闸门（摘要 ≥20 字、档案 ≥10 字）不变。
- 桌面端 gtk4 0.9 编译修复：`FlowBox.append` 在未启用 `v4_6` 特性时不可用（改用 `insert(-1)`）；`CssProvider::load_from_data` 接收 `&str` 而非 `&[u8]`（传 `&[u8]` 报类型错误）；`DropDown::set_selected` 接收 `u32`（传入 `usize` 报类型错误）；`StyleContext::add_provider_for_display` 已废弃，改用自由函数 `gtk::style_context_add_provider_for_display`。
- 回退生成 weapon 模板摘要长度低于配置下限（最短组合 18 字 < 20）的问题：模板措辞补足固定分量，保证任何词位组合下摘要 ≥ 20 字、档案 ≥ 10 字（Java 测试对 7 个虚构分类逐一锁定）。
- 修复 H2 文件库模式无法启动的问题：默认 JDBC URL 中 `AUTO_SERVER=TRUE` 与 `DB_CLOSE_ON_EXIT=FALSE` 的组合在 H2 2.x 下不被支持（`Feature not supported`），已移除后者；此前测试与 E2E 均使用内存库，文件库路径从未被真实启动验证。
- `MuseMaterial` 补齐值语义 `equals`/`hashCode`：素材改为每次从数据库读取后，同种子复现比较不再依赖对象同一性，可复现断言在数据库驱动下稳定成立。
- 历史窗口在“仅收藏”视图下执行收藏切换、保存备注或删除后，不再丢失当前筛选、跳回全部历史。
- 历史补丁字段相互独立：仅改备注不影响收藏，仅改收藏不影响备注，空白备注可清除（Java 新增对应测试）。
- Rust 客户端新增 PATCH 收藏序列化测试，验证不发送 note 字段。
- 抽卡素材池不再被 1000 条扫描上限截断：自由组合与固定轮数两种路径均改为全量列举可访问素材，超过上限也能正确抽取（Java 新增 1010 条素材的池完整性测试）。
- 素材与历史列表在时间戳相同（如 MySQL 秒级精度）时按 id 稳定排序，消除翻页抖动（Java 新增等时间戳测试）。
- 联网补全刷新时间记录改为有界 LRU，杜绝按检索词累积的内存增长（Java 新增边界测试）。
- 联网请求 User-Agent 更正为 hermitix-muse 项目标识；Wikimedia 回退错误信息对空异常做空值保护。
- 已知路径的不支持方法返回 405 而非 404；未知请求体大小返回带标准信封与 traceId 的 413，不再出现连接重置（覆盖声明长度与分块累积两种超限路径，Java 新增 4 个测试）。
- Rust 客户端对非 JSON 错误响应体（如网关 502 页面）返回带 HTTP 状态码的可读错误，不再暴露解析器原始报错（新增 2 个测试）。
- 桌面端导出文件名跟随实际抽卡结果的输出格式，不再受格式下拉框当前选项影响。
- 桌面端“仅补全素材”在未选择任何分类时给出明确提示，不再静默触发全部分类补全。
- 桌面端复制与导出在格式化输出为空时给出提示，不再复制空文本或写出空文件。
- OpenAPI 契约补齐 405（方法不允许）与 413（请求体过大）响应声明，与 404/400/401 并列覆盖全部接口。
- 抽卡历史的 PATCH/DELETE 路由补齐路径段守卫：空白或多段 ID 一律返回 404，不再穿透到服务层造成 400/404 语义漂移（Java 新增路由层测试，覆盖 5 个断言）。
- 自定义素材创建与更新的“撞唯一键”竞态不再暴露为 500：同名校验与写入之间存在并发窗口（或多个所有者共用 `(分类, 名称, 来源)` 唯一键），后到写入方现在得到明确的同名素材 400（Java 新增竞态回归测试）。
- 历史窗口对当前展示结果执行收藏切换后，主界面“收藏本次结果”按钮同步刷新：不再基于过期收藏态再次 PATCH 导致误取消收藏。
- 修复 OpenAPI 契约中 `Materials` 响应定义误嵌入 `Delete` 导致的悬空引用（严格校验器会拒收整个文档），并恢复 `Delete` 的 `DeleteResponse` 数据类型；`MaterialInput.tags` 契约补齐逗号/换行限制说明。

## [0.2.0] - 2026-11-24

### 新增

- 自定义素材管理：新建、编辑、删除，按所有者隔离访问，同一分类同名去重（V2 迁移新增 `owner_user_id` 与 `updated_at`）。
- 抽卡历史增强：收藏、备注（最多 500 字）、“仅收藏”筛选和单条删除。
- 抽卡元数据：`algorithm`（`java-random-v1`）与 `catalogFingerprint`（素材池 SHA-256 指纹），用于解释复现差异。
- 素材检索接口 `GET /api/muse/materials` 与桌面“素材库”窗口，内置、联网缓存与自定义素材统一检索。
- OpenAPI 契约、`pom.xml` 与 Cargo 工作区版本同步升级到 0.2.0。

## [0.1.0] - 2026-11-24

### 新增

- 创建完全独立的 `hermitix-muse` CS 项目，不依赖统一 HTPC 服务端或 docs 插件。
- 增加 12 类、共 144 条内置创作素材及独立素材缓存表。
- 增加多分类、指定轮数、同分类不重复的组合抽卡。
- 增加随机种子与可复现抽卡，响应和历史均保存实际种子。
- 增加 Wikipedia 联网补全、来源链接、缓存及离线降级警告。
- 增加 Wikimedia Core REST 首选来源、MediaWiki 回退和 Windows/macOS 系统代理支持。
- 增加 Markdown、JSON、纯文本输出及用户抽卡历史。
- 增加独立 Netty HTTP 服务、Bearer 鉴权、H2/MySQL 与 Flyway 支持。
- 增加 Rust HTTP 客户端和 GTK4 桌面界面，支持历史载入复现、复制和导出。
- 增加静态预检、哈希锁定构建、独立端到端验证、命令任务卡和 G0～G5 验收文档。
- 增加 `开发交接.md` 交接文档，覆盖启动、架构、验证、已知问题、修改指南和后续优先级。
