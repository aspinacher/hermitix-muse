//! 界面主题样式表（浅色 APP_CSS / 深色 DARK_APP_CSS）——2026-12-07 自 ui.rs 拆出（规则 22：单文件 ≤800 行）。
//! 母文件 ui.rs 经 `use crate::ui_css::{APP_CSS, DARK_APP_CSS};` 引用；主题热替换见 ui.rs 的 install_css。

use std::cell::RefCell;
use gtk::gdk;
use gtk::prelude::*;
use crate::ui::CSS_PROVIDER;

pub(crate) const APP_CSS: &str = "
/* 配色体系（明亮分层）：背景 #F6F8FD 浅蓝白 / 面板 #FFFFFF / 主色靛蓝 #4C5FD7（灵感抽卡）/
   管理色青绿 #0E9E9E（词条管理）/ 强调暖琥珀 #D97706（收藏与提示）/ 文字墨 #1F2536、次级 #4E5872。 */

window { background-color: #F6F8FD; }

/* 顶栏（重设计）：左 = 应用身份；右 = [项目切换 MenuButton][⚙ 设置]，高度一行。
   服务连接与新建工程已迁入「设置」页，顶栏只保留一级语境与应用设置入口。 */
.topbar { background: linear-gradient(115deg, #4C5FD7, #6C5BD6 55%, #8A56C8); border-radius: 10px; padding: 6px 12px; }
.topbar-title { color: #ffffff; font-size: 13px; font-weight: 700; }
.topbar-toggle { color: #ffffff; background: alpha(#ffffff, 0.18); border-radius: 999px; padding: 3px 12px; border: none; font-size: 11px; }
.topbar-toggle:hover { background: alpha(#ffffff, 0.3); }
.topbar-toggle:checked { background: alpha(#ffffff, 0.38); }
/* 顶栏项目切换行（top-right switcher）：白底胶囊承托在渐变顶栏上，
   行内 = 当前工程徽标 + 工程名 + 目的数 + ▾（内容由 render_project_label 重建）。 */
.topbar-project { background: #ffffff; border: 1px solid #BFE6E6; border-radius: 999px; padding: 4px 12px; }
.topbar-project:hover { background: #F3FAFA; }
.topbar-project:checked { background: #E9F6F6; }
.topbar-project .sidebar-current-name { font-size: 12px; font-weight: 700; color: #1F2536; }
.topbar-project .sidebar-current-count { font-size: 10px; color: #0B6464; }
.topbar-project .sidebar-current-chevron { font-size: 10px; color: #5A6480; }
/* 右键上下文菜单（§58）：目标区右键弹出的操作菜单（白底胶囊项，hover 高亮）。 */
.context-menu { padding: 6px; }
.context-menu-item { padding: 6px 14px; border-radius: 8px; background: transparent; border: none; }
.context-menu-item:hover { background: #EEF1FD; }
/* 工程切换 Popover（挂在顶栏当前工程行下）：白底内容容器，行距与侧栏一致。 */

/* 侧边框（0.4.0 IA 简化）：上区「抽卡目的」列表（当前工程语境，点选即抽卡目的）；
   下区单一功能导航（抽卡靛蓝 / 工作台琥珀 / 词条青绿）——设置走顶栏，不重复挂侧栏。 */
/* 当前工程行形态由 .topbar-project 提供（已随项目面板迁至顶栏右上角）；此处仅保留类名兜底。 */
/* 工程切换行（当前工程行 Popover 内）：可点行；当前项=身份渐变；归档项置灰禁点。 */
.sidebar-empty { font-size: 11px; color: #4E5872; }
.sidebar-project-row { background: #ffffff; border: 1px solid #E2E7F3; border-radius: 8px; padding: 6px 9px; }
.sidebar-project-row:hover { background: #F0F3FD; }
.sidebar-project-row--active { border-color: #BFE6E6; background: linear-gradient(90deg, #E9F6F6, #FFFFFF 70%); }
.sidebar-project-row--archived { color: #9AA3BA; background: #F6F8FD; }
.sidebar-project-row--archived .sidebar-project-name { color: #9AA3BA; }
.sidebar-project-dot { font-size: 10px; }
.nav-item-icon { font-size: 15px; }
.nav-item-title { font-size: 13px; font-weight: 600; color: #1F2536; }

/* 分区标题：结果区/配置区的小节头，主色强调层级。 */
.section-title { font-size: 12px; font-weight: 700; color: #33409E; padding: 2px 0 4px; }

/* 通用浅色面板与配置侧栏：白底细边，替代旧的花斑淡紫。 */
.panel-card { background: #ffffff; border: 1px solid #E2E7F3; border-radius: 12px; padding: 10px 12px; }
.config-panel { background: #ffffff; border: 1px solid #E2E7F3; border-radius: 14px; padding: 12px 12px 8px; }
.config-label { font-size: 11px; font-weight: 700; color: #4E5872; }

/* chips：场景预设与素材分类共用，选中态实底白字，一眼可辨。 */
.chip { border-radius: 999px; padding: 5px 13px; margin: 0; border: 1px solid #C9D2F2; background: #ffffff; color: #1F2536; font-size: 12px; }
.chip:hover { background: #F0F3FD; border-color: #A9B6EA; }
.chip:checked { background: #4C5FD7; border-color: #3A4BC0; color: #ffffff; font-weight: 700; }
/* 抽卡目的按项目分组：项目浅卡 + 组内 chips（一个项目下可有多个目的）。 */
.purpose-group { background: #FAFBFE; border: 1px solid #E2E7F3; border-radius: 10px; padding: 6px 8px; }
.purpose-group.dim-group { background: #F4F5F8; border-style: dashed; }
.purpose-group-title { font-size: 11px; font-weight: 700; color: #4E5872; }
.purpose-chips { padding: 2px 0; }
/* 项目一级页：整卡可选中的项目卡（ToggleButton），选中描边加粗；归档卡虚线置灰。 */
.project-card { background: #ffffff; border: 1px solid #E2E7F3; border-radius: 12px; padding: 10px 14px; }
.project-card:hover { border-color: #A9B6EA; }
.project-card:checked { border: 2px solid #4C5FD7; background: #F5F7FF; }
.project-card.dim-group { background: #F4F5F8; border-style: dashed; }
.project-card-title { font-size: 14px; font-weight: 700; color: #1F2536; }
.project-card-meta { font-size: 11px; color: #5A6480; }
/* 抽卡页「当前工程」上下文行（P1 概念重设计）：项目=创作工程容器，是抽卡的一级语境（不是表单配置项）。 */
.project-context-value { font-size: 12px; font-weight: 700; color: #33409E; }
/* 抽卡目的子面板（0.4.0 布局原则「先项目才有目的」）：从属于项目行的二级容器，靛蓝左边框强调层级。 */
.purpose-subpanel { background: #F6F8FD; border: 1px solid #E2E7F3; border-left: 3px solid #33409E; border-radius: 10px; padding: 10px 12px; }
.project-badge { font-size: 10px; font-weight: 700; color: #0B6464; background: #E6F4F1; border-radius: 999px; padding: 2px 8px; }
.project-badge.badge-archived { color: #6B7280; background: #E5E7EB; }

/* 按钮层次：主操作实底靛蓝、次操作用白底靛蓝描边。 */
.btn-primary { background: #4C5FD7; color: #ffffff; border: none; border-radius: 10px; padding: 8px 18px; font-weight: 700; }
.btn-primary:hover { background: #3A4BC0; }
.btn-soft { background: #ffffff; color: #33409E; border: 1px solid #C9D2F2; border-radius: 10px; padding: 6px 12px; font-weight: 600; }
.btn-soft:hover { background: #F0F3FD; border-color: #A9B6EA; }

/* 结果工具条按钮：白底小卡，列一组操作。 */
.tool-btn { background: #ffffff; color: #1F2536; border: 1px solid #E2E7F3; border-radius: 10px; padding: 6px 12px; font-weight: 600; }
.tool-btn:hover { background: #F0F3FD; border-color: #A9B6EA; }
.tool-btn:disabled { color: #9AA3BA; background: #F6F8FD; }

/* 结果区：结果卡为页面视觉主体（白卡 + 细边，从浅蓝背景上浮起）。 */
.group-card { background: #ffffff; border: 1px solid #E2E7F3; border-radius: 14px; }
.group-badge { background: #4C5FD7; color: #ffffff; border-radius: 999px; padding: 3px 12px; font-size: 12px; font-weight: 700; }
.group-glance { font-size: 12px; color: #4E5872; }
.cat-badge { background: #E4F5F5; color: #0B6464; border-radius: 999px; padding: 2px 10px; font-size: 11px; font-weight: 700; }
.material-name { font-size: 15px; font-weight: 700; color: #1F2536; }
.material-summary { font-size: 13px; color: #2A3145; }
.material-meta { font-size: 11px; color: #5A6480; }
.archive-block { border-left: 3px solid #8A9BEA; padding-left: 12px; }
.archive-key { font-size: 11px; font-weight: 700; color: #4E5872; }
.archive-value { font-size: 12px; color: #2A3145; }
.empty-state { color: #5A6480; padding: 48px 20px; font-size: 13px; }
.result-status { font-size: 12px; color: #4E5872; }
/* 布局切换：紧凑列表行与卡片内联复制按钮。 */
.compact-row { border-radius: 10px; padding: 5px 10px; background: #ffffff; border: 1px solid #E2E7F3; }
.compact-row:hover { background: #F0F3FD; border-color: #C9D2F2; }
.compact-title { font-size: 13px; font-weight: 600; color: #1F2536; }
.card-copy { border-radius: 999px; padding: 2px 9px; border: 1px solid #C9D2F2; background: #ffffff; color: #33409E; font-size: 12px; }
.card-copy:hover { background: #EEF1FD; border-color: #4C5FD7; }

/* 底部状态栏：主内容与日志区分界处的常驻条（左=状态摘要，右=日志折叠按钮）。 */
.statusbar { border-top: 1px solid #E2E7F3; padding: 6px 2px 0; margin-top: 4px; }
.statusbar-text { font-size: 11px; color: #4E5872; }

/* 抽卡页左栏分组（0.4.0 视觉重构）：8 个平铺块收入三张语义卡（工程与目的 / 词条偏好 / 抽卡参数），
   组内小标题统一口径，上下文行用内嵌浅条与分组卡底区分层。 */
.draw-group-title { font-size: 11px; font-weight: 700; color: #33409E; }
.context-row { background: #FAFBFE; border: 1px solid #E2E7F3; border-radius: 8px; padding: 6px 10px; }

/* 日志区：白底细边面板；手柄糖果条暗示可拖拽；等宽日志行配色由文本 tag（log-info/success/warn/error）控制。 */
.logpanel { background: #ffffff; border: 1px solid #E2E7F3; border-radius: 12px; padding: 4px 10px 8px; }
.log-grip { background: #E2E7F3; border-radius: 3px; margin: 2px 60px 4px; }
.log-grip:hover { background: #A9B6EA; }
.log-view { font-family: monospace; font-size: 11px; padding: 4px 2px; }
.log-view text { background: #ffffff; color: #1F2536; }

/* 设置页（0.4.0 IA）：页头独立成行，主体 = 服务连接卡 + 新建工程卡（纵向滚动）。 */
.settings-header { background: #ffffff; border: 1px solid #E2E7F3; border-bottom: 2px solid #D5DBEA; border-radius: 12px; padding: 10px 14px; }
.settings-header-title { font-size: 15px; font-weight: 700; color: #1F2536; }
.settings-header-sub { font-size: 11px; color: #4E5872; }
.settings-body { margin-top: 8px; }

/* 页签行（0.4.0 去侧栏）：顶栏下方一行 segmented 入口，替代原左侧导航栏；
   内容区因此全宽，抽卡页「配置｜结果」双栏拿到完整横向空间。 */
.page-tabs { background: #ffffff; border: 1px solid #E2E7F3; border-radius: 12px; padding: 4px; }
.page-tab { background: transparent; border: none; border-radius: 9px; padding: 6px 16px; }
.page-tab:hover { background: #F0F3FD; }
.page-tab--active { background: #4C5FD7; }
.page-tab--active .page-tab-title { color: #ffffff; font-weight: 700; }
.page-tab--active .page-tab-icon { color: #ffffff; }
.page-tab-icon { font-size: 14px; color: #4E5872; }
.page-tab-title { font-size: 13px; font-weight: 600; color: #1F2536; }

/* 设置页 key/value 行（服务端业务配置只读列表）。 */
.settings-kv-head { border-bottom: 1px solid #C9D2E3; padding-bottom: 4px; margin-bottom: 2px; }
.settings-kv-head .settings-kv-key, .settings-kv-head .settings-kv-value { font-weight: 700; }
.settings-kv-row { border-bottom: 1px solid #EDF1F7; padding: 3px 0; }
.settings-kv-key { font-size: 11px; color: #4E5872; }
.settings-kv-value { font-size: 11px; font-weight: 700; color: #33409E; }

/* 项目一级页（0.4.0 视觉重构）：页头独立成行，主体 = 左侧「步骤化表单 + 项目卡列表」/ 右侧「工作区」双栏；
   窄窗口时双栏在代码中切换为纵向堆叠（见 build_projects_page 的宽度响应），CSS 只管色彩与间距。
   项目页身份色取琥珀系（与功能导航 nav-item--projects 一致），步骤徽章与页头强调口径统一。
   词条管理页身份色取青绿系（管理色）：页头底线与分组标题同色，徽章复用青底管理色。 */
.library-header { background: #ffffff; border: 1px solid #E2E7F3; border-bottom: 2px solid #BFE6E6; border-radius: 12px; padding: 10px 14px; }
/* 步骤卡：序号徽章（琥珀实底）+ 标题 + 说明，把「先建项目 → 再管选中项」的顺序讲清楚。 */
/* 步骤卡头（行距由代码中 Box spacing 设定，CSS 只管色彩）。 */
/* 词条管理页分组标题（青绿管理色）：筛选卡与表单卡的卡头小标题，与 library-header 底线同色系。 */
.library-group-title { font-size: 11px; font-weight: 700; color: #0B7C7C; }
/* 项目卡视觉增强：进入动效态徽章（当前工程）+ 归档态保持既有虚线置灰不回归。 */
.project-card { transition: border-color 120ms ease-out; }
.project-card-flag { background: #4C5FD7; color: #ffffff; border-radius: 999px; padding: 2px 9px; font-size: 10px; font-weight: 700; }
.project-card-flag + .project-card-title { margin-left: 4px; }
/* 工作区右栏：与左栏同色系面板，自身滚动，长目的列表不挤压左栏。 */
.workspace-empty { color: #5A6480; padding: 28px 12px; font-size: 12px; }
";

pub(crate) const DARK_APP_CSS: &str = "
/* 配色体系（明亮分层）：背景 #12151C 浅蓝白 / 面板 #FFFFFF / 主色靛蓝 #7C8CF0（灵感抽卡）/
   管理色青绿 #4FBDBD（词条管理）/ 强调暖琥珀 #F0A63C（收藏与提示）/ 文字墨 #EDF0F7、次级 #A6AEC0。 */

window { background-color: #12151C; }

/* 顶栏（重设计）：左 = 应用身份；右 = [项目切换 MenuButton][⚙ 设置]，高度一行。
   服务连接与新建工程已迁入「设置」页，顶栏只保留一级语境与应用设置入口。 */
.topbar { background: linear-gradient(115deg, #7C8CF0, #4E4296 55%, #5A3E8C); border-radius: 10px; padding: 6px 12px; }
.topbar-title { color: #ffffff; font-size: 13px; font-weight: 700; }
.topbar-toggle { color: #ffffff; background: alpha(#ffffff, 0.18); border-radius: 999px; padding: 3px 12px; border: none; font-size: 11px; }
.topbar-toggle:hover { background: alpha(#ffffff, 0.3); }
.topbar-toggle:checked { background: alpha(#ffffff, 0.38); }
/* 顶栏项目切换行（top-right switcher）：白底胶囊承托在渐变顶栏上，
   行内 = 当前工程徽标 + 工程名 + 目的数 + ▾（内容由 render_project_label 重建）。 */
.topbar-project { background: #1B1F2A; border: 1px solid #2E5A5A; border-radius: 999px; padding: 4px 12px; }
.topbar-project:hover { background: #16242A; }
.topbar-project:checked { background: #1F3A3A; }
.topbar-project .sidebar-current-name { font-size: 12px; font-weight: 700; color: #EDF0F7; }
.topbar-project .sidebar-current-count { font-size: 10px; color: #4FBDBD; }
.topbar-project .sidebar-current-chevron { font-size: 10px; color: #8A93A6; }
/* 右键上下文菜单（§58）：目标区右键弹出的操作菜单（白底胶囊项，hover 高亮）。 */
.context-menu { padding: 6px; }
.context-menu-item { padding: 6px 14px; border-radius: 8px; background: transparent; border: none; }
.context-menu-item:hover { background: #232936; }
/* 工程切换 Popover（挂在顶栏当前工程行下）：白底内容容器，行距与侧栏一致。 */

/* 侧边框（0.4.0 IA 简化）：上区「抽卡目的」列表（当前工程语境，点选即抽卡目的）；
   下区单一功能导航（抽卡靛蓝 / 工作台琥珀 / 词条青绿）——设置走顶栏，不重复挂侧栏。 */
/* 当前工程行形态由 .topbar-project 提供（已随项目面板迁至顶栏右上角）；此处仅保留类名兜底。 */
/* 工程切换行（当前工程行 Popover 内）：可点行；当前项=身份渐变；归档项置灰禁点。 */
.sidebar-empty { font-size: 11px; color: #A6AEC0; }
.sidebar-project-row { background: #1B1F2A; border: 1px solid #2E3646; border-radius: 8px; padding: 6px 9px; }
.sidebar-project-row:hover { background: #232936; }
.sidebar-project-row--active { border-color: #2E5A5A; background: linear-gradient(90deg, #1F3A3A, #FFFFFF 70%); }
.sidebar-project-row--archived { color: #646E80; background: #12151C; }
.sidebar-project-row--archived .sidebar-project-name { color: #646E80; }
.sidebar-project-dot { font-size: 10px; }
.nav-item-icon { font-size: 15px; }
.nav-item-title { font-size: 13px; font-weight: 600; color: #EDF0F7; }

/* 分区标题：结果区/配置区的小节头，主色强调层级。 */
.section-title { font-size: 12px; font-weight: 700; color: #A9B6FF; padding: 2px 0 4px; }

/* 通用浅色面板与配置侧栏：白底细边，替代旧的花斑淡紫。 */
.panel-card { background: #1B1F2A; border: 1px solid #2E3646; border-radius: 12px; padding: 10px 12px; }
.config-panel { background: #1B1F2A; border: 1px solid #2E3646; border-radius: 14px; padding: 12px 12px 8px; }
.config-label { font-size: 11px; font-weight: 700; color: #A6AEC0; }

/* chips：场景预设与素材分类共用，选中态实底白字，一眼可辨。 */
.chip { border-radius: 999px; padding: 5px 13px; margin: 0; border: 1px solid #3E4A8A; background: #1B1F2A; color: #EDF0F7; font-size: 12px; }
.chip:hover { background: #232936; border-color: #5566B8; }
.chip:checked { background: #7C8CF0; border-color: #93A0F5; color: #12151C; font-weight: 700; }
/* 抽卡目的按项目分组：项目浅卡 + 组内 chips（一个项目下可有多个目的）。 */
.purpose-group { background: #262C3A; border: 1px solid #2E3646; border-radius: 10px; padding: 6px 8px; }
.purpose-group.dim-group { background: #262C3A; border-style: dashed; }
.purpose-group-title { font-size: 11px; font-weight: 700; color: #A6AEC0; }
.purpose-chips { padding: 2px 0; }
/* 项目一级页：整卡可选中的项目卡（ToggleButton），选中描边加粗；归档卡虚线置灰。 */
.project-card { background: #1B1F2A; border: 1px solid #2E3646; border-radius: 12px; padding: 10px 14px; }
.project-card:hover { border-color: #5566B8; }
.project-card:checked { border: 2px solid #7C8CF0; background: #1D2230; }
.project-card.dim-group { background: #262C3A; border-style: dashed; }
.project-card-title { font-size: 14px; font-weight: 700; color: #EDF0F7; }
.project-card-meta { font-size: 11px; color: #8A93A6; }
/* 抽卡页「当前工程」上下文行（P1 概念重设计）：项目=创作工程容器，是抽卡的一级语境（不是表单配置项）。 */
.project-context-value { font-size: 12px; font-weight: 700; color: #A9B6FF; }
/* 抽卡目的子面板（0.4.0 布局原则「先项目才有目的」）：从属于项目行的二级容器，靛蓝左边框强调层级。 */
.purpose-subpanel { background: #12151C; border: 1px solid #2E3646; border-left: 3px solid #A9B6FF; border-radius: 10px; padding: 10px 12px; }
.project-badge { font-size: 10px; font-weight: 700; color: #4FBDBD; background: #152826; border-radius: 999px; padding: 2px 8px; }
.project-badge.badge-archived { color: #8A93A6; background: #2E3646; }

/* 按钮层次：主操作实底靛蓝、次操作用白底靛蓝描边。 */
.btn-primary { background: #7C8CF0; color: #12151C; border: none; border-radius: 10px; padding: 8px 18px; font-weight: 700; }
.btn-primary:hover { background: #93A0F5; }
.btn-soft { background: #1B1F2A; color: #A9B6FF; border: 1px solid #3E4A8A; border-radius: 10px; padding: 6px 12px; font-weight: 600; }
.btn-soft:hover { background: #232936; border-color: #5566B8; }

/* 结果工具条按钮：白底小卡，列一组操作。 */
.tool-btn { background: #1B1F2A; color: #EDF0F7; border: 1px solid #2E3646; border-radius: 10px; padding: 6px 12px; font-weight: 600; }
.tool-btn:hover { background: #232936; border-color: #5566B8; }
.tool-btn:disabled { color: #646E80; background: #12151C; }

/* 结果区：结果卡为页面视觉主体（白卡 + 细边，从浅蓝背景上浮起）。 */
.group-card { background: #1B1F2A; border: 1px solid #2E3646; border-radius: 14px; }
.group-badge { background: #7C8CF0; color: #12151C; border-radius: 999px; padding: 3px 12px; font-size: 12px; font-weight: 700; }
.group-glance { font-size: 12px; color: #A6AEC0; }
.cat-badge { background: #16302F; color: #4FBDBD; border-radius: 999px; padding: 2px 10px; font-size: 11px; font-weight: 700; }
.material-name { font-size: 15px; font-weight: 700; color: #EDF0F7; }
.material-summary { font-size: 13px; color: #0E1119; }
.material-meta { font-size: 11px; color: #8A93A6; }
.archive-block { border-left: 3px solid #7C8CF0; padding-left: 12px; }
.archive-key { font-size: 11px; font-weight: 700; color: #A6AEC0; }
.archive-value { font-size: 12px; color: #0E1119; }
.empty-state { color: #8A93A6; padding: 48px 20px; font-size: 13px; }
.result-status { font-size: 12px; color: #A6AEC0; }
/* 布局切换：紧凑列表行与卡片内联复制按钮。 */
.compact-row { border-radius: 10px; padding: 5px 10px; background: #1B1F2A; border: 1px solid #2E3646; }
.compact-row:hover { background: #232936; border-color: #3E4A8A; }
.compact-title { font-size: 13px; font-weight: 600; color: #EDF0F7; }
.card-copy { border-radius: 999px; padding: 2px 9px; border: 1px solid #3E4A8A; background: #1B1F2A; color: #A9B6FF; font-size: 12px; }
.card-copy:hover { background: #232936; border-color: #7C8CF0; }

/* 底部状态栏：主内容与日志区分界处的常驻条（左=状态摘要，右=日志折叠按钮）。 */
.statusbar { border-top: 1px solid #2E3646; padding: 6px 2px 0; margin-top: 4px; }
.statusbar-text { font-size: 11px; color: #A6AEC0; }

/* 抽卡页左栏分组（0.4.0 视觉重构）：8 个平铺块收入三张语义卡（工程与目的 / 词条偏好 / 抽卡参数），
   组内小标题统一口径，上下文行用内嵌浅条与分组卡底区分层。 */
.draw-group-title { font-size: 11px; font-weight: 700; color: #A9B6FF; }
.context-row { background: #262C3A; border: 1px solid #2E3646; border-radius: 8px; padding: 6px 10px; }

/* 日志区：白底细边面板；手柄糖果条暗示可拖拽；等宽日志行配色由文本 tag（log-info/success/warn/error）控制。 */
.logpanel { background: #1B1F2A; border: 1px solid #2E3646; border-radius: 12px; padding: 4px 10px 8px; }
.log-grip { background: #2E3646; border-radius: 3px; margin: 2px 60px 4px; }
.log-grip:hover { background: #5566B8; }
.log-view { font-family: monospace; font-size: 11px; padding: 4px 2px; }
.log-view text { background: #1B1F2A; color: #EDF0F7; }

/* 设置页（0.4.0 IA）：页头独立成行，主体 = 服务连接卡 + 新建工程卡（纵向滚动）。 */
.settings-header { background: #1B1F2A; border: 1px solid #2E3646; border-bottom: 2px solid #3A4459; border-radius: 12px; padding: 10px 14px; }
.settings-header-title { font-size: 15px; font-weight: 700; color: #EDF0F7; }
.settings-header-sub { font-size: 11px; color: #A6AEC0; }
.settings-body { margin-top: 8px; }

/* 页签行（0.4.0 去侧栏）：顶栏下方一行 segmented 入口，替代原左侧导航栏；
   内容区因此全宽，抽卡页「配置｜结果」双栏拿到完整横向空间。 */
.page-tabs { background: #1B1F2A; border: 1px solid #2E3646; border-radius: 12px; padding: 4px; }
.page-tab { background: transparent; border: none; border-radius: 9px; padding: 6px 16px; }
.page-tab:hover { background: #232936; }
.page-tab--active { background: #7C8CF0; }
.page-tab--active .page-tab-title { color: #12151C; font-weight: 700; }
.page-tab--active .page-tab-icon { color: #12151C; }
.page-tab-icon { font-size: 14px; color: #A6AEC0; }
.page-tab-title { font-size: 13px; font-weight: 600; color: #EDF0F7; }

/* 设置页 key/value 行（服务端业务配置只读列表）。 */
.settings-kv-head { border-bottom: 1px solid #3A4459; padding-bottom: 4px; margin-bottom: 2px; }
.settings-kv-head .settings-kv-key, .settings-kv-head .settings-kv-value { font-weight: 700; }
.settings-kv-row { border-bottom: 1px solid #262C3A; padding: 3px 0; }
.settings-kv-key { font-size: 11px; color: #A6AEC0; }
.settings-kv-value { font-size: 11px; font-weight: 700; color: #A9B6FF; }

/* 项目一级页（0.4.0 视觉重构）：页头独立成行，主体 = 左侧「步骤化表单 + 项目卡列表」/ 右侧「工作区」双栏；
   窄窗口时双栏在代码中切换为纵向堆叠（见 build_projects_page 的宽度响应），CSS 只管色彩与间距。
   项目页身份色取琥珀系（与功能导航 nav-item--projects 一致），步骤徽章与页头强调口径统一。
   词条管理页身份色取青绿系（管理色）：页头底线与分组标题同色，徽章复用青底管理色。 */
.library-header { background: #1B1F2A; border: 1px solid #2E3646; border-bottom: 2px solid #2E5A5A; border-radius: 12px; padding: 10px 14px; }
/* 步骤卡：序号徽章（琥珀实底）+ 标题 + 说明，把「先建项目 → 再管选中项」的顺序讲清楚。 */
/* 步骤卡头（行距由代码中 Box spacing 设定，CSS 只管色彩）。 */
/* 词条管理页分组标题（青绿管理色）：筛选卡与表单卡的卡头小标题，与 library-header 底线同色系。 */
.library-group-title { font-size: 11px; font-weight: 700; color: #4FBDBD; }
/* 项目卡视觉增强：进入动效态徽章（当前工程）+ 归档态保持既有虚线置灰不回归。 */
.project-card { transition: border-color 120ms ease-out; }
.project-card-flag { background: #7C8CF0; color: #12151C; border-radius: 999px; padding: 2px 9px; font-size: 10px; font-weight: 700; }
.project-card-flag + .project-card-title { margin-left: 4px; }
/* 工作区右栏：与左栏同色系面板，自身滚动，长目的列表不挤压左栏。 */
.workspace-empty { color: #8A93A6; padding: 28px 12px; font-size: 12px; }
";

/// 安装/切换界面主题：dark = 深色主题（DARK_APP_CSS），否则浅色（APP_CSS）。
/// Provider 只注册一次，切换时替换其内容——所有控件按同一套 class 名即时换肤。
pub(crate) fn install_css(dark: bool) {
    CSS_PROVIDER.with(|cell| {
        let mut slot = cell.borrow_mut();
        let provider = slot.get_or_insert_with(|| {
            let provider = gtk::CssProvider::new();
            if let Some(display) = gdk::Display::default() {
                gtk::style_context_add_provider_for_display(&display, &provider, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
            }
            provider
        });
        // load_from_data 自 GTK4 4.12 起弃用 → load_from_string（纯 CSS 文本无内嵌 NUL，语义等价；主题热替换路径不变）
        provider.load_from_string(if dark { DARK_APP_CSS } else { APP_CSS });
    });
}
