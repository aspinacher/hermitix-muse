use crate::run_bg;
use gtk::gdk;
use gtk::glib;
use gtk::pango;
use gtk::prelude::*;
use muse_client::MuseClient;
use muse_core::{validate_draw, Bootstrap, Category, ComboInput, ComboSlotInput, DrawGroup, DrawRequest, DrawResponse, Health, HistoryPatch, OutputFormat, PreferenceTagRule};
use std::cell::RefCell;
use std::rc::Rc;

const APP_CSS: &str = "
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
   行内 = 当前工程徽标 + 工程名 + 目的数 + ▾（内容由 render_sidebar_current_project 重建）。 */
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
.project-switch-popover { padding: 10px 12px; }
.project-switch-popover separator { margin: 2px 0; }

/* 侧边框（0.4.0 IA 简化）：上区「抽卡目的」列表（当前项目语境，点选即抽卡目的）；
   下区单一功能导航（抽卡靛蓝 / 组合紫 / 工作台琥珀 / 词条青绿）——设置走顶栏，不重复挂侧栏。 */
.sidebar { background: transparent; }
/* 当前工程行形态由 .topbar-project 提供（已随项目面板迁至顶栏右上角）；此处仅保留类名兜底。 */
.sidebar-current { background: transparent; border: none; padding: 0; }
.sidebar-current-name { font-size: 13px; font-weight: 700; color: #1F2536; }
.sidebar-current-count { font-size: 10px; color: #0B6464; }
.sidebar-current-chevron { font-size: 10px; color: #5A6480; }
/* 工程切换行（当前工程行 Popover 内）：可点行；当前项=身份渐变；归档项置灰禁点。 */
.sidebar-project-name { font-size: 13px; font-weight: 700; color: #1F2536; }
.sidebar-switch-title { font-size: 10px; font-weight: 700; color: #5A6480; }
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
/* 抽卡页「当前项目」上下文行（P1 概念重设计）：项目=创作工程容器，是抽卡的一级语境（不是表单配置项）。 */
.project-context-value { font-size: 12px; font-weight: 700; color: #33409E; }
/* 抽卡目的子面板（0.4.0 布局原则「先项目才有目的」）：从属于项目行的二级容器，靛蓝左边框强调层级。 */
.purpose-subpanel { background: #F6F8FD; border: 1px solid #E2E7F3; border-left: 3px solid #33409E; border-radius: 10px; padding: 10px 12px; }
/* 组合一级页（P4/V13）：整卡可选中（互斥组），停用组合虚线置灰不可抽卡。 */
.combo-card { background: #ffffff; border: 1px solid #E2E7F3; border-radius: 12px; padding: 10px 14px; }
.combo-card:hover { border-color: #A9B6EA; }
.combo-card:checked { border: 2px solid #7C5CD6; background: #F7F4FE; }
.combo-card.dim-group { background: #F4F5F8; border-style: dashed; }
.combo-card-title { font-size: 14px; font-weight: 700; color: #1F2536; }
.combo-card-meta { font-size: 11px; color: #5A6480; }
/* 组合抽卡通道横幅：通道激活时置顶提示「分类/目的暂不参与」，一键退出。 */
.combo-banner { background: linear-gradient(90deg, #F1ECFC, #FFFFFF 80%); border: 1px solid #D8CCF2; border-radius: 12px; padding: 8px 12px; }
.combo-banner-text { font-size: 12px; font-weight: 700; color: #5B3FA8; }
/* 组合卡内槽位分区：每槽一个小节头（槽位徽章 + 张数），其下逐词条渲染。 */
.slot-badge { background: #7C5CD6; color: #ffffff; border-radius: 999px; padding: 2px 10px; font-size: 11px; font-weight: 700; }
.slot-head { font-size: 11px; font-weight: 700; color: #5B3FA8; }
/* 删除类操作：红边按钮，用于组合删除的第二步确认态。 */
.btn-danger { background: #ffffff; color: #B42318; border: 1px solid #F3C2C2; border-radius: 10px; padding: 6px 12px; font-weight: 600; }
.btn-danger:hover { background: #FEF3F2; border-color: #B42318; }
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

/* 结果区：组合卡片为页面视觉主体（白卡 + 细边，从浅蓝背景上浮起）。 */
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
.settings-kv-key { font-size: 11px; color: #4E5872; }
.settings-kv-value { font-size: 11px; font-weight: 700; color: #33409E; }

/* 项目一级页（0.4.0 视觉重构）：页头独立成行，主体 = 左侧「步骤化表单 + 项目卡列表」/ 右侧「工作区」双栏；
   窄窗口时双栏在代码中切换为纵向堆叠（见 build_projects_page 的宽度响应），CSS 只管色彩与间距。
   项目页身份色取琥珀系（与功能导航 nav-item--projects 一致），步骤徽章与页头强调口径统一。
   词条管理页身份色取青绿系（管理色）：页头底线与分组标题同色，徽章复用青底管理色。 */
.projects-header { background: #ffffff; border: 1px solid #E2E7F3; border-bottom: 2px solid #F0D9BC; border-radius: 12px; padding: 10px 14px; }
.library-header { background: #ffffff; border: 1px solid #E2E7F3; border-bottom: 2px solid #BFE6E6; border-radius: 12px; padding: 10px 14px; }
.projects-header-title { font-size: 15px; font-weight: 700; color: #1F2536; }
.projects-header-sub { font-size: 11px; color: #4E5872; }
.projects-columns { margin-top: 8px; }
.projects-main { min-width: 320px; }
.projects-side { min-width: 360px; }
/* 步骤卡：序号徽章（琥珀实底）+ 标题 + 说明，把「先建项目 → 再管选中项」的顺序讲清楚。 */
.step-card { background: #ffffff; border: 1px solid #E2E7F3; border-radius: 12px; padding: 10px 12px; }
/* 步骤卡头（行距由代码中 Box spacing 设定，CSS 只管色彩）。 */
.step-badge { background: #D97706; color: #ffffff; border-radius: 999px; padding: 1px 9px; font-size: 11px; font-weight: 700; }
.step-title { font-size: 12px; font-weight: 700; color: #8A4B06; }
.step-hint { font-size: 11px; color: #5A6480; }
/* 词条管理页分组标题（青绿管理色）：筛选卡与表单卡的卡头小标题，与 library-header 底线同色系。 */
.library-group-title { font-size: 11px; font-weight: 700; color: #0B7C7C; }
.step-badge--manage { background: #0E9E9E; color: #ffffff; border-radius: 999px; padding: 1px 9px; font-size: 11px; font-weight: 700; }
/* 项目卡视觉增强：进入动效态徽章（当前工程）+ 归档态保持既有虚线置灰不回归。 */
.project-card { transition: border-color 120ms ease-out; }
.project-card-flag { background: #4C5FD7; color: #ffffff; border-radius: 999px; padding: 2px 9px; font-size: 10px; font-weight: 700; }
.project-card-flag + .project-card-title { margin-left: 4px; }
/* 工作区右栏：与左栏同色系面板，自身滚动，长目的列表不挤压左栏。 */
.workspace-panel { background: #ffffff; border: 1px solid #E2E7F3; border-radius: 12px; padding: 10px 12px; }
.workspace-empty { color: #5A6480; padding: 28px 12px; font-size: 12px; }
";

/// 档案标题数据化（V11）：不再持有本地常量，标题全部来自服务端 muse_category_field
/// 经 bootstrap 下发（category_fields）；新增分类或改标题只改库，三端零发版可见。
const UNPROVIDED_NOTE: &str = "未提供（可在素材库补充，系统不会代填）";

/// 取分类的档案字段定义（(field_key, label) 列表，按 sort_order）：
/// 先查分类专属行，无则按 contentKind 回退到服务端下发的哨行（fiction-default / real-default）；
/// 两者皆无（未连接或服务端未下发）返回空，调用方按空定义降级渲染。
pub(crate) fn archive_fields(ui: &Ui, category_id: &str) -> Vec<(String, String)> {
    let pick = |rows: &[muse_core::CategoryField], cid: &str| -> Vec<(String, String)> {
        let mut matched: Vec<&muse_core::CategoryField> = rows.iter().filter(|field| field.category_id == cid).collect();
        matched.sort_by_key(|field| field.sort_order);
        matched.into_iter().map(|field| (field.field_key.clone(), field.label.clone())).collect()
    };
    let rows = ui.category_fields.borrow();
    let direct = pick(&rows, category_id);
    if !direct.is_empty() { return direct; }
    let sentinel = if category_kind(ui, category_id) == "fiction" { "fiction-default" } else { "real-default" };
    pick(&rows, sentinel)
}

/// field_key → 素材档案列取值：与 muse_material 物理列一一对应（schema 映射，非业务字典）。
fn archive_value<'a>(item: &'a muse_core::Material, key: &str) -> Option<&'a str> {
    let value = match key {
        "appearance" => item.appearance.as_ref(),
        "personality" => item.personality.as_ref(),
        "background" => item.background.as_ref(),
        "abilities" => item.abilities.as_ref(),
        "habits" => item.habits.as_ref(),
        "relations" => item.relations.as_ref(),
        "current_status" => item.current_status.as_ref(),
        _ => None,
    };
    value.map(String::as_str)
}

/// 来自 bootstrap 的业务上限；连接成功前使用与历史版本一致的保守默认值。
#[derive(Clone, Copy)]
pub(crate) struct Limits {
    pub(crate) max_categories: u32,
    /// 组合轮数下界（来自 draw.count.min；本地校验链 validate_draw 需要）。
    pub(crate) min_count: u32,
    pub(crate) max_count: u32,
    /// 标签筛选数上限（V11，来自 draw.tags.max.count；0 = 服务端禁用标签筛选）。
    pub(crate) max_tags: u32,
    /// 词条管理默认每页条数（V12，来自 materials.page.size.default）。
    pub(crate) page_size_default: u32,
    /// 词条管理每页条数上限（V12，来自 materials.page.size.max）。
    pub(crate) page_size_max: u32,
    /// 组合槽位数量上限（V13/P4，来自 combo.slots.max）。
    pub(crate) combo_slots_max: u32,
    /// 组合单槽每槽张数上限（V13/P4，来自 combo.slot.count.max）。
    pub(crate) combo_slot_count_max: u32,
    /// 组合名称长度上限（V13/P4，来自 combo.name.max.length）。
    pub(crate) combo_name_max: u32,
}
impl Default for Limits {
    fn default() -> Self {
        Self { max_categories: 8, min_count: 1, max_count: 20, max_tags: 8, page_size_default: 20, page_size_max: 200,
            combo_slots_max: 8, combo_slot_count_max: 8, combo_name_max: 120 }
    }
}

/// 日志区行缓冲上限：本地 UI 环形缓冲管理值（非业务配置——业务阈值一律来自 muse_setting）。
const LOG_RING_MAX: usize = 500;
/// 日志区拖拽调高区间（本地 UI 值）：下限保证可读，上限取窗口高度 3/5 防挤压主内容。
const LOG_MIN_HEIGHT: i32 = 96;
const LOG_DEFAULT_HEIGHT: i32 = 180;
/// 项目页双栏→单栏的响应式断点（本地 UI 布局值）：窗口宽度低于此值时左栏与工作区纵向堆叠，
/// 保证窄窗口下表单与按钮不横向挤压。
const PROJECTS_WIDE_BREAKPOINT: i32 = 980;

/// 界面日志级别：决定日志行配色（文本 tag）与状态栏反馈语气；业务无感知，纯展示层。
#[derive(Clone, Copy)]
pub(crate) enum LogLevel { Info, Success, Warn, Error }

pub(crate) struct LogEntry { time: String, level: LogLevel, message: String }

/// 组合槽位编辑器的一行句柄（P4）：新建/编辑表单动态增删行，保存时逐行收集为 ComboSlotInput。
pub(crate) struct ComboSlotRow {
    row: gtk::Box,
    name: gtk::Entry,
    /// 来源下拉：0=分类池，1=指定词条。
    source: gtk::DropDown,
    /// 分类下拉（来源=分类池时可见）：选项来自 combo_form_categories（服务端分类目录）。
    category: gtk::DropDown,
    /// 词条 ID 输入（来源=指定词条时可见）：逗号分隔，来自词条管理页复制的 id。
    entries: gtk::Entry,
    count: gtk::SpinButton,
    include: gtk::Entry,
    exclude: gtk::Entry,
}

#[derive(Clone)]
pub(crate) struct Ui {
    pub(crate) window: gtk::ApplicationWindow,
    pub(crate) server: gtk::Entry,
    pub(crate) token: gtk::PasswordEntry,
    /// 「连接服务」按钮（设置页「服务连接」卡片；启动自动连接与手动重连共用）。
    pub(crate) conn_btn: gtk::Button,
    pub(crate) category_flow: gtk::FlowBox,
    pub(crate) categories: Rc<RefCell<Vec<(String, gtk::ToggleButton)>>>,
    pub(crate) catalog: Rc<RefCell<Vec<Category>>>,
    pub(crate) limits: Rc<RefCell<Limits>>,
    pub(crate) count: gtk::SpinButton,
    pub(crate) format: gtk::DropDown,
    pub(crate) seed: gtk::Entry,
    /// 标签筛选输入（V11）：逗号/顿号分隔多标签 AND 筛选；服务端 draw.tags.max.count=0 时禁用。
    pub(crate) tag_filter: gtk::Entry,
    /// 档案字段定义（V11）：服务端 muse_category_field 下发，驱动档案标题渲染。
    pub(crate) category_fields: Rc<RefCell<Vec<muse_core::CategoryField>>>,
    pub(crate) status: gtk::Label,
    pub(crate) cards: gtk::Box,
    pub(crate) cards_grid: gtk::Grid,
    pub(crate) cards_compact: gtk::Box,
    pub(crate) card_area: gtk::Box,
    pub(crate) layout: gtk::DropDown,
    pub(crate) output: gtk::TextView,
    pub(crate) last_draw: Rc<RefCell<Option<DrawResponse>>>,
    pub(crate) favorite: gtk::Button,
    /// 抽卡目的按钮（数据来自服务端，不再硬编码预设）。
    pub(crate) scenes: Rc<RefCell<Vec<gtk::ToggleButton>>>,
    /// 分组重建间隙保存的选中目的 id：load_purposes 重建后恢复选中（重载不丢抽卡条件）。
    pub(crate) active_pending_id: Rc<RefCell<Option<String>>>,
    /// 子面板动态标题：「抽卡目的 · {当前项目名}」，说清这批目的归属哪个工程（0.4.0 回归抽卡页）。
    pub(crate) purpose_section_title: gtk::Label,
    /// 子面板 chips 容器（purpose_chip 复用；点选 = 选用该目的抽卡）。
    pub(crate) purpose_groups: gtk::Box,
    pub(crate) active_purpose_id: Rc<RefCell<Option<String>>>,
    pub(crate) purpose_revealer: gtk::Revealer,
    /// 词条偏好（V9）：池修饰规则（白名单/排除/权重），列表 + 页内表单。
    pub(crate) pref_revealer: gtk::Revealer,
    /// 高级筛选摘要行（0.4.0）：「高级筛选 · 词条偏好（N 条生效）」随装载刷新。
    pub(crate) pref_summary_label: gtk::Label,
    /// 词条偏好卡整体收起器（0.4.0 抽卡页瘦身：默认收起，按需展开）。
    pub(crate) pref_card_revealer: gtk::Revealer,
    pub(crate) pref_purpose: gtk::DropDown,
    pub(crate) pref_purpose_ids: Rc<RefCell<Vec<(String, String)>>>,
    pub(crate) pref_scope: gtk::DropDown,
    pub(crate) pref_category: gtk::DropDown,
    pub(crate) pref_category_ids: Rc<RefCell<Vec<String>>>,
    pub(crate) pref_mode: gtk::DropDown,
    pub(crate) pref_name: gtk::Entry,
    pub(crate) pref_terms: gtk::Box,
    pub(crate) pref_tags_include: gtk::Entry,
    pub(crate) pref_tags_exclude: gtk::Entry,
    pub(crate) pref_boost: gtk::Entry,
    pub(crate) pref_decay: gtk::Entry,
    pub(crate) pref_cap: gtk::Entry,
    pub(crate) pref_strict: gtk::CheckButton,
    pub(crate) pref_list: gtk::Box,
    pub(crate) pref_status: gtk::Label,
    pub(crate) preferences: Rc<RefCell<Vec<muse_core::Preference>>>,
    /// 项目上下文（P1 概念重设计）：当前项目 = 抽卡的一级语境；active_project 保存 (id,name)。
    /// 项目不再以配置项形式存在于任何实体表单内，只作为容器语境出现在上下文行与工作区。
    pub(crate) active_project: Rc<RefCell<Option<(String, String)>>>,
    /// 设置页（应用级配置，自顶栏/项目工作台迁入）：惰性装配占位与构建标记。
    /// 入口唯一 = 顶栏「⚙ 设置」按钮（侧栏不再重复挂导航项）。
    pub(crate) settings_slot: gtk::Box,
    pub(crate) settings_built: Rc<std::cell::Cell<bool>>,
    /// 设置页「服务连接」状态行：展示当前连接的服务名与地址（/health data.service）。
    pub(crate) conn_status_label: gtk::Label,
    /// 设置页「新建工程」反馈行：创建成功/失败与后续引导。
    pub(crate) settings_status: gtk::Label,
    /// 设置页「抽卡默认值」控件（轮数/格式/布局）与本机保存状态行。
    pub(crate) pref_rounds: gtk::SpinButton,
    pub(crate) pref_format: gtk::DropDown,
    pub(crate) pref_layout: gtk::DropDown,
    pub(crate) settings_prefs_status: gtk::Label,
    /// 设置页「服务端业务配置」只读列表容器（bootstrap settings → key/value 行）。
    pub(crate) settings_server_list: gtk::Box,
    /// 已保存的界面偏好（设置页读写；连接后回填抽卡页控件，见 apply_ui_prefs）。
    pub(crate) prefs: Rc<RefCell<crate::prefs::UiPrefs>>,
    /// 偏好是否已在本轮启动回填过（重连不覆盖用户手动改动）。
    pub(crate) prefs_applied: Rc<std::cell::Cell<bool>>,
    /// bootstrap 业务设置快照（设置页只读列表数据源；按 key 排序展示）。
    pub(crate) bootstrap_settings: Rc<RefCell<Vec<(String, i64)>>>,
    /// 当前连接的服务名（/health data.service；未连接 = None）。
    pub(crate) service_name: Rc<RefCell<Option<String>>>,
    /// 当前连接详情（服务名 · 地址 · 健康态；空 = 未连接；设置页状态行与状态栏同源）。
    pub(crate) connection_detail: Rc<RefCell<String>>,
    /// 状态栏常驻连接摘要：成功「已连接 {service} · {server}」/ 失败「未连接」/ 初始空串（不显示前缀）。
    pub(crate) connection_summary: Rc<RefCell<String>>,
    /// project_ids 保存 (id,name) 映射：供偏好归属前缀与工作区定位复用。
    pub(crate) project_ids: Rc<RefCell<Vec<(String, String)>>>,
    /// 新建项目后待选中的项目 id：项目列表异步刷新完成后定位（重载不丢归属选择）。
    pub(crate) project_pending_select: Rc<RefCell<Option<String>>>,
    /// 抽卡目的缓存：load_purposes 后供工作区即时重渲染（不重复请求）。
    pub(crate) purposes_cache: Rc<RefCell<Vec<muse_core::Purpose>>>,
    pub(crate) purpose_name: gtk::Entry,
    pub(crate) purpose_terms: gtk::Box,
    pub(crate) purpose_status: gtk::Label,
    // 双页面拆分：主页面栈（抽卡 / 词条管理）与抽卡页内视图栈（结果 / 历史）。
    pub(crate) stack: gtk::Stack,
    /// 页签行（0.4.0 去侧栏）：两个主入口，激活态由 show_page 维护。
    pub(crate) tab_draw: gtk::Button,
    pub(crate) tab_manage: gtk::Button,
    pub(crate) view_stack: gtk::Stack,
    pub(crate) history_list: gtk::Box,
    pub(crate) history_fav_only: Rc<std::cell::Cell<bool>>,
    pub(crate) manage_slot: gtk::Box,
    pub(crate) manage_built: Rc<std::cell::Cell<bool>>,
    /// 顶栏项目切换 MenuButton（右上角，自侧栏「项目」面板迁入）：当前工程行 + Popover 列表。
    /// 工程切换唯一入口（对齐 Notion/Linear 式 top-right switcher）；
    /// 「✚ 新建工程…」不设常驻按钮，由本区域右键上下文菜单触发。
    pub(crate) sidebar_current: gtk::MenuButton,
    /// 当前工程行 Popover 的工程列表容器与 Popover 本体：列表动态渲染 projects_cache
    /// （ACTIVE 在前、ARCHIVED 置灰禁选、当前项高亮），行点击即切换抽卡语境不跳页。
    pub(crate) project_switcher_list: gtk::Box,
    pub(crate) project_switcher_popover: gtk::Popover,
    pub(crate) projects_slot: gtk::Box,
    pub(crate) projects_built: Rc<std::cell::Cell<bool>>,
    pub(crate) projects_list: gtk::Box,
    pub(crate) project_page_name: gtk::Entry,
    pub(crate) project_rename_name: gtk::Entry,
    pub(crate) project_page_archive: gtk::Button,
    pub(crate) project_page_status: gtk::Label,
    pub(crate) projects_cache: Rc<RefCell<Vec<muse_core::Project>>>,
    pub(crate) project_page_selected: Rc<RefCell<Option<String>>>,

    /// 项目工作区（容器视图）：选中项目后展开，承载名下抽卡目的与新建入口（§58 改右键菜单）。
    pub(crate) project_ws_revealer: gtk::Revealer,
    pub(crate) project_ws_title: gtk::Label,
    pub(crate) project_ws_back: gtk::Button,
    pub(crate) project_ws_draw: gtk::Button,
    pub(crate) workspace_purposes: gtk::Box,
    /// 工作区内目的 chips 的独立注册表（与抽卡页 scenes 分开，避免互斥串台）。
    pub(crate) workspace_scenes: Rc<RefCell<Vec<gtk::ToggleButton>>>,
    /// 目的编辑态（P1 验收③）：Some(id) = 工作区表单处于该目的的编辑模式（PUT 全量更新）；None = 新建。
    pub(crate) purpose_editing: Rc<RefCell<Option<String>>>,
    /// 目的表单保存按钮引用：新建（保存目的）与编辑（保存修改）共用一件，按模式切换文案。
    pub(crate) purpose_save_btn: gtk::Button,
    /// 工作区目的删除两步确认（P1 验收③）：Some((id, 按钮)) = 已进入确认态，持按钮引用以便复位文案；列表重建即解除。
    pub(crate) purpose_delete_armed: Rc<RefCell<Option<(String, gtk::Button)>>>,
    /// 组合一级页（V13/P4）：组合是多槽位抽卡配方，CRUD 与组合抽卡入口成页管理。
    pub(crate) combos_slot: gtk::Box,
    pub(crate) combos_built: Rc<std::cell::Cell<bool>>,
    pub(crate) combos_list: gtk::Box,
    pub(crate) combos_cache: Rc<RefCell<Vec<muse_core::Combo>>>,
    pub(crate) combo_page_selected: Rc<RefCell<Option<String>>>,
    pub(crate) combo_page_status: gtk::Label,
    /// 组合表单（新建 / 编辑共用）：Revealer 展开；combo_editing=None 为新建、Some(id) 为编辑（PUT 全量）。
    pub(crate) combo_form: gtk::Revealer,
    pub(crate) combo_editing: Rc<RefCell<Option<String>>>,
    pub(crate) combo_name: gtk::Entry,
    pub(crate) combo_desc: gtk::Entry,
    /// 槽位编辑器：动态行容器 + 行句柄（新建/重填时整体重建）；分类下拉模型来自服务端分类目录。
    pub(crate) combo_slot_rows: gtk::Box,
    pub(crate) combo_slot_handles: Rc<RefCell<Vec<ComboSlotRow>>>,
    pub(crate) combo_form_categories: Rc<RefCell<Vec<String>>>,
    pub(crate) combo_form_save: gtk::Button,
    /// 作用于选中组合卡的操作：抽卡入口 / 停用启用 / 删除（两步确认）。
    pub(crate) combo_btn_draw: gtk::Button,
    pub(crate) combo_btn_edit: gtk::Button,
    pub(crate) combo_btn_status: gtk::Button,
    pub(crate) combo_btn_delete: gtk::Button,
    pub(crate) combo_delete_armed: Rc<std::cell::Cell<bool>>,
    /// 组合抽卡通道：激活时抽卡请求走 comboId（与分类/目的互斥），横幅常驻提示。
    pub(crate) combo_banner: gtk::Box,
    pub(crate) combo_banner_label: gtk::Label,
    pub(crate) active_combo: Rc<RefCell<Option<(String, String)>>>,
    /// 底部状态栏：左侧常驻摘要（连接态/当前页/最近操作），右侧日志折叠小按钮。
    pub(crate) bar_status: gtk::Label,
    pub(crate) log_toggle: gtk::Button,
    /// 日志区：Revealer 负责折叠/展开动画（内容始终保留）；顶部手柄拖拽调高（GtkGestureDrag）。
    pub(crate) log_panel: gtk::Box,
    pub(crate) log_view: gtk::TextView,
    pub(crate) log_count: gtk::Label,
    pub(crate) log_revealer: gtk::Revealer,
    /// 日志行缓冲与展开态/记忆高度：全量渲染（≤ LOG_RING_MAX 行，重绘成本可忽略）。
    pub(crate) logs: Rc<RefCell<Vec<LogEntry>>>,
    pub(crate) log_open: Rc<std::cell::Cell<bool>>,
    pub(crate) log_height: Rc<std::cell::Cell<i32>>,
    pub(crate) responsive: Responsive,
}

pub fn build(app: &gtk::Application) {
    install_css();
    let window = gtk::ApplicationWindow::builder()
        .application(app).title("Hermitix Muse")
        .default_width(1280).default_height(860).build();
    let root = gtk::Box::new(gtk::Orientation::Vertical, 8);
    root.set_margin_top(10); root.set_margin_bottom(10);
    root.set_margin_start(14); root.set_margin_end(14);

    // 顶栏（重设计）：左 = 应用身份；右 = [项目切换 MenuButton][⚙ 设置]。
    // 服务连接与新建工程迁入「设置」页（应用级配置与抽卡主流程分离，0.4.0 IA）：
    // 顶栏只保留一级语境（当前工程）与应用设置入口，不再收纳表单。
    let topbar = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    topbar.add_css_class("topbar");
    let brand = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    brand.set_hexpand(true);
    let title = gtk::Label::new(Some("Hermitix Muse · 灵感抽卡"));
    title.add_css_class("topbar-title"); title.set_halign(gtk::Align::Start);
    brand.append(&title);
    topbar.append(&brand);
    root.append(&topbar);

    // 服务连接表单（迁入设置页）：控件在此创建、启动即参与自动连接（client(ui) 读其值），
    // 但父容器挂载在设置页构建时完成（GTK 允许延迟挂载），顶栏不再承载。
    let server = gtk::Entry::new();
    server.set_text("http://127.0.0.1:18765"); server.set_hexpand(true);
    server.set_tooltip_text(Some("独立 hermitix-muse 服务地址"));
    let token = gtk::PasswordEntry::new();
    token.set_text("muse-dev-token"); token.set_show_peek_icon(true);
    token.set_tooltip_text(Some("服务端 MUSE_API_TOKEN"));
    let connect = gtk::Button::with_label("连接服务"); connect.add_css_class("btn-soft");

    // 页面导航（0.4.0 去侧栏）：只有两个主入口——灵感抽卡（主流程）与词条管理（数据维护），
    // 收成顶栏下方一行页签；组合与项目工作台按用户要求移出菜单（项目/目的管理走顶栏工程
    // 切换 Popover 内的「⚙ 项目工作台」上下文入口，不再占导航位）。
    let page_tabs = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    page_tabs.add_css_class("page-tabs");
    let tab_draw = page_tab_item("✨", "灵感抽卡");
    let tab_manage = page_tab_item("📚", "词条管理");
    for tab in [&tab_draw, &tab_manage] { page_tabs.append(tab); }
    root.append(&page_tabs);
    // 当前工程行（迁至顶栏右上角）：项目切换唯一入口 = 顶栏整行 MenuButton
    // （top-right switcher：工程名 + chevron，常驻顶栏右侧）。
    // Popover 静态骨架：标题 + 动态工程列表 + 分隔 + ⚙ 项目工作台；列表行由 render_project_switcher 重建。
    let sidebar_current = gtk::MenuButton::new();
    sidebar_current.add_css_class("sidebar-current");
    sidebar_current.add_css_class("topbar-project");
    sidebar_current.set_tooltip_text(Some("切换创作工程：点击展开工程列表（抽卡、组合、词条均作用于当前工程）"));
    let switch_box = gtk::Box::new(gtk::Orientation::Vertical, 4);
    switch_box.add_css_class("project-switch-popover");
    switch_box.set_width_request(268);
    let switch_head = gtk::Label::new(Some("切换工程"));
    switch_head.add_css_class("sidebar-switch-title");
    switch_head.set_halign(gtk::Align::Start); switch_head.set_margin_start(4);
    switch_box.append(&switch_head);
    let project_switcher_list = gtk::Box::new(gtk::Orientation::Vertical, 4);
    switch_box.append(&project_switcher_list);
    switch_box.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    let switch_to_ws = gtk::Button::with_label("⚙ 项目工作台");
    switch_to_ws.add_css_class("btn-soft");
    switch_to_ws.set_tooltip_text(Some("打开项目工作台：管理工程的抽卡目的与归档状态"));
    switch_box.append(&switch_to_ws);
    let project_switcher_popover = gtk::Popover::new();
    project_switcher_popover.set_child(Some(&switch_box));
    sidebar_current.set_popover(Some(&project_switcher_popover));
    // 行内容占位（装载后由 render_sidebar_current_project 重建：徽标 + 工程名 + 目的数 + ▾）。
    sidebar_current.set_child(Some(&gtk::Label::new(Some("加载中…"))));
    topbar.append(&sidebar_current);
    let settings_btn = gtk::Button::with_label("⚙ 设置");
    settings_btn.add_css_class("topbar-toggle"); settings_btn.set_valign(gtk::Align::Center);
    settings_btn.set_tooltip_text(Some("打开设置：服务连接与新建创作工程"));
    topbar.append(&settings_btn);
    // 主页面栈：抽卡页（立即构建）+ 其余页（首次进入时惰性装配）。
    let stack = gtk::Stack::new();
    stack.set_hexpand(true); stack.set_vexpand(true);
    stack.set_transition_type(gtk::StackTransitionType::Crossfade);

    // 内容区：页签之下全宽页面栈（去侧栏后抽卡页双栏获得完整宽度）。
    root.append(&stack);

    // 底部日志区：主内容之下、状态栏之上。折叠 = 状态栏小按钮切 Revealer（内容保留）；
    // 调高 = 日志面板顶部手柄拖拽（GtkGestureDrag，夹取 LOG_MIN_HEIGHT..窗口 3/5）。
    let log_open = Rc::new(std::cell::Cell::new(false));
    let log_height = Rc::new(std::cell::Cell::new(LOG_DEFAULT_HEIGHT));
    let logs = Rc::new(RefCell::new(Vec::new()));
    let log_view = gtk::TextView::new();
    log_view.set_editable(false);
    log_view.set_cursor_visible(false);
    log_view.set_wrap_mode(gtk::WrapMode::WordChar);
    log_view.add_css_class("log-view");
    let log_buffer = log_view.buffer();
    // 创建四级日志配色标签（create_tag 双参直返 Option<TextTag>；&str 隐式转 &dyn ToValue）。
    for (tag, color) in [("log-info", "5A6480"), ("log-success", "0B6464"), ("log-warn", "B45309"), ("log-error", "B42318")] {
        let _ = log_buffer.create_tag(Some(tag), &[("foreground", &color)]);
    }
    let log_scroll = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vscrollbar_policy(gtk::PolicyType::Automatic)
        .hexpand(true).vexpand(true).child(&log_view).build();
    // 拖拽手柄：常驻可见的细条（居中糖果条暗示可拖拽），拖拽只改高度、不触发布局重排。
    let grip = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    grip.add_css_class("log-grip");
    grip.set_height_request(10);
    grip.set_cursor_from_name(Some("ns-resize"));
    grip.set_tooltip_text(Some("拖拽调整日志区高度"));
    let log_head = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let log_title = gtk::Label::new(Some("运行日志"));
    log_title.add_css_class("config-label"); log_title.set_halign(gtk::Align::Start);
    let log_count = gtk::Label::new(Some("共 0 条"));
    log_count.add_css_class("dim-label");
    let log_clear = gtk::Button::with_label("清空");
    log_clear.add_css_class("tool-btn");
    log_clear.set_tooltip_text(Some("清空当前日志缓冲（不影响抽卡历史与库内数据）"));
    log_head.append(&log_title); log_head.append(&log_count); log_head.append(&log_clear);
    log_title.set_hexpand(true);
    let log_panel = gtk::Box::new(gtk::Orientation::Vertical, 4);
    log_panel.add_css_class("logpanel");
    log_panel.set_height_request(LOG_DEFAULT_HEIGHT);
    log_panel.append(&grip); log_panel.append(&log_head); log_panel.append(&log_scroll);
    let log_revealer = gtk::Revealer::new();
    log_revealer.set_transition_type(gtk::RevealerTransitionType::SlideUp);
    log_revealer.set_reveal_child(false);
    log_revealer.set_child(Some(&log_panel));
    root.append(&log_revealer);

    // 底部状态栏：左=常驻状态摘要（单行省略号），右=日志折叠小按钮（展开/收起文案明确）。
    let statusbar = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    statusbar.add_css_class("statusbar");
    let bar_status = gtk::Label::new(Some("就绪：启动后自动连接本地服务"));
    bar_status.add_css_class("statusbar-text"); bar_status.set_halign(gtk::Align::Start);
    bar_status.set_hexpand(true); bar_status.set_max_width_chars(96);
    bar_status.set_ellipsize(pango::EllipsizeMode::End);
    let log_toggle = gtk::Button::new();
    log_toggle.add_css_class("tool-btn");
    log_toggle.set_label("▸ 展开日志（0）");
    log_toggle.set_tooltip_text(Some("展开/收起运行日志；收起后内容保留。展开后拖拽日志区顶部手柄可调整高度。"));
    statusbar.append(&bar_status); statusbar.append(&log_toggle);
    root.append(&statusbar);

    // 手柄拖拽调高：offset_y 为自拖拽起点的累计位移；基准取当前分配高度（收起态回退记忆高度）。
    let drag = gtk::GestureDrag::new();
    {
        let panel_for_drag = log_panel.clone();
        let height_for_drag = log_height.clone();
        let window_for_drag = window.clone();
        let last_offset = Rc::new(std::cell::Cell::new(0.0f64));
        drag.connect_drag_update(move |_, _, offset_y| {
            let delta = offset_y - last_offset.get();
            last_offset.set(offset_y);
            let base = panel_for_drag.height().max(height_for_drag.get());
            let ceiling = (window_for_drag.height().max(600) * 3 / 5).max(LOG_MIN_HEIGHT + 60);
            let target = (base + delta as i32).clamp(LOG_MIN_HEIGHT, ceiling);
            height_for_drag.set(target);
            panel_for_drag.set_height_request(target);
        });
    }
    grip.add_controller(drag);

    // 主体：左侧配置侧栏（次级区域）+ 右侧抽卡结果（视觉焦点），拖拽中缝可再分配宽度。
    let paned = gtk::Paned::new(gtk::Orientation::Horizontal);
    paned.set_hexpand(true); paned.set_vexpand(true);
    paned.set_position(352);
    paned.set_shrink_start_child(false);

    // 配置侧栏：工程与目的 / 词条偏好 / 抽卡参数三组语义卡 + 底部常驻抽卡动作条。
    // 0.4.0 视觉重构：原 8 个平铺块收入三张分组卡，视线顺序 = 语境 → 高级筛选 → 参数 → 动作。
    let config = gtk::Box::new(gtk::Orientation::Vertical, 8);
    config.add_css_class("config-panel");
    config.set_width_request(352);
    let config_scroll = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vscrollbar_policy(gtk::PolicyType::Automatic)
        .vexpand(true).build();
    let config_body = gtk::Box::new(gtk::Orientation::Vertical, 10);
    config_body.set_margin_top(4); config_body.set_margin_end(4);

    // 分区标题：抽卡配置（左栏只放抽卡相关：目的 / 参数 / 高级筛选）。
    let config_section = gtk::Label::new(Some("抽卡配置"));
    config_section.add_css_class("section-title"); config_section.set_halign(gtk::Align::Start);
    config_body.append(&config_section);

    // 抽卡目的区（0.4.0）：项目已在右上角选择，页面不再重复项目名——只列当前项目下的
    // 抽卡目的（按当前项目静默过滤），点选 chip 即按该目的抽卡（与分类勾选互斥）。
    let purpose_section = gtk::Box::new(gtk::Orientation::Vertical, 6);
    purpose_section.add_css_class("purpose-subpanel");
    let purpose_section_head = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let purpose_section_title = gtk::Label::new(Some("抽卡目的"));
    purpose_section_title.add_css_class("config-label"); purpose_section_title.set_halign(gtk::Align::Start);
    purpose_section_title.set_hexpand(true);
    purpose_section_head.append(&purpose_section_title);
    let purpose_groups = gtk::Box::new(gtk::Orientation::Vertical, 6);
    purpose_section.append(&purpose_section_head); purpose_section.append(&purpose_groups);

    // 组合抽卡通道横幅（P4）：从组合页「用此组合抽卡」激活；激活时分类/目的暂不参与，一键退出。
    let combo_banner_label = gtk::Label::new(None);
    combo_banner_label.add_css_class("combo-banner-text");
    combo_banner_label.set_halign(gtk::Align::Start); combo_banner_label.set_hexpand(true);
    combo_banner_label.set_wrap(true); combo_banner_label.set_valign(gtk::Align::Center);
    let combo_banner_exit = gtk::Button::with_label("退出组合通道");
    combo_banner_exit.add_css_class("tool-btn");
    combo_banner_exit.set_valign(gtk::Align::Center);
    combo_banner_exit.set_tooltip_text(Some("退出后恢复按分类/抽卡目的抽卡"));
    let combo_banner = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    combo_banner.add_css_class("combo-banner");
    combo_banner.append(&combo_banner_label); combo_banner.append(&combo_banner_exit);
    combo_banner.set_visible(false);
    // 顺序：抽卡目的 → （组合横幅，激活时才可见）→ 抽卡参数 → 高级筛选。
    config_body.append(&purpose_section);
    config_body.append(&combo_banner);

    // 分组卡 B「词条偏好」（V9）：服务端偏好的列表与启用开关；「＋ 偏好」展开页内表单（无弹窗）。
    // 独立成卡：偏好表单字段多，与抽卡参数分离避免左栏视觉混杂。
    let group_pref = gtk::Box::new(gtk::Orientation::Vertical, 8);
    group_pref.add_css_class("panel-card");
    // 高级筛选（0.4.0）：单行摘要常驻，列表与表单默认收起——抽卡页默认只剩抽卡配置与结果。
    let pref_head = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let pref_label = gtk::Label::new(Some("高级筛选 · 词条偏好"));
    pref_label.add_css_class("draw-group-title"); pref_label.set_halign(gtk::Align::Start);
    pref_label.set_hexpand(true);
    pref_label.set_tooltip_text(Some("白名单 / 排除 / 权重：服务端偏好实时影响抽卡池；展开可查看与新建"));
    let pref_add = gtk::Button::with_label("＋ 偏好");
    pref_add.add_css_class("tool-btn");
    pref_head.append(&pref_label); pref_head.append(&pref_add);
    group_pref.append(&pref_head);
    let pref_list = gtk::Box::new(gtk::Orientation::Vertical, 4);
    // 0.4.0 抽卡页瘦身：整卡默认收起——抽卡页只留抽卡配置与结果，偏好管理按需展开。
    let pref_card_revealer = gtk::Revealer::new();
    pref_card_revealer.set_transition_type(gtk::RevealerTransitionType::SlideDown);
    pref_card_revealer.set_reveal_child(false);
    let pref_card_body = gtk::Box::new(gtk::Orientation::Vertical, 8);
    pref_card_body.add_css_class("panel-card");
    pref_card_body.append(&pref_list);
    let pref_revealer = gtk::Revealer::new();
    pref_revealer.set_transition_type(gtk::RevealerTransitionType::SlideDown);
    pref_revealer.set_reveal_child(false);
    let pref_form = gtk::Box::new(gtk::Orientation::Vertical, 6);
    pref_form.add_css_class("panel-card");
    let pref_purpose = gtk::DropDown::new(None::<gtk::StringList>, None::<gtk::Expression>);
    pref_purpose.set_hexpand(true);
    pref_form.append(&labeled("归属目的", &pref_purpose));
    let pref_name = gtk::Entry::new();
    pref_name.set_placeholder_text(Some("偏好名称（同一目的与范围内唯一）"));
    pref_name.set_hexpand(true);
    pref_form.append(&pref_name);
    let pref_scope = gtk::DropDown::from_strings(&["分类内", "全局"]);
    let pref_category = gtk::DropDown::new(None::<gtk::StringList>, None::<gtk::Expression>);
    pref_category.set_hexpand(true);
    let scope_row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    scope_row.append(&labeled("作用范围", &pref_scope)); scope_row.append(&pref_category);
    pref_form.append(&scope_row);
    let pref_mode = gtk::DropDown::from_strings(&["白名单", "排除", "权重"]);
    pref_form.append(&labeled("模式", &pref_mode));
    let pref_terms = gtk::Box::new(gtk::Orientation::Vertical, 4);
    let pref_terms_scroll = gtk::ScrolledWindow::new();
    pref_terms_scroll.set_child(Some(&pref_terms));
    pref_terms_scroll.set_min_content_height(110);
    pref_terms_scroll.set_max_content_height(180);
    pref_form.append(&pref_terms_scroll);
    let pref_tags_include = gtk::Entry::new();
    pref_tags_include.set_placeholder_text(Some("命中标签，逗号分隔"));
    pref_tags_include.set_hexpand(true);
    let pref_tags_exclude = gtk::Entry::new();
    pref_tags_exclude.set_placeholder_text(Some("排除标签，逗号分隔"));
    pref_tags_exclude.set_hexpand(true);
    let tags_row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    tags_row.append(&pref_tags_include); tags_row.append(&pref_tags_exclude);
    pref_form.append(&tags_row);
    let pref_boost = gtk::Entry::new(); pref_boost.set_placeholder_text(Some("命中倍率 boost"));
    pref_boost.set_width_chars(10);
    let pref_decay = gtk::Entry::new(); pref_decay.set_placeholder_text(Some("未命中倍率 decay"));
    pref_decay.set_width_chars(10);
    let pref_cap = gtk::Entry::new(); pref_cap.set_placeholder_text(Some("钳制上限 cap"));
    pref_cap.set_width_chars(10);
    let weight_row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    weight_row.append(&pref_boost); weight_row.append(&pref_decay); weight_row.append(&pref_cap);
    pref_form.append(&weight_row);
    let pref_strict = gtk::CheckButton::with_label("池不足时报错（strict，关闭则降级并提示）");
    pref_strict.set_active(true);
    pref_form.append(&pref_strict);
    let pref_save = gtk::Button::with_label("保存偏好");
    pref_save.add_css_class("btn-primary");
    pref_form.append(&pref_save);
    let pref_status = gtk::Label::new(Some("选择器 = 勾选词条 ∪ 命中标签 − 排除标签，至少留一项。"));
    pref_status.set_wrap(true); pref_status.set_halign(gtk::Align::Start);
    pref_form.append(&pref_status);
    pref_revealer.set_child(Some(&pref_form));
    pref_card_body.append(&pref_revealer);
    pref_card_revealer.set_child(Some(&pref_card_body));
    group_pref.append(&pref_card_revealer);


    // 分组卡 C「抽卡参数」：素材分类（抽什么）+ 抽取参数（怎么抽）合并为一张卡，
    // 卡内保持既有信息顺序与控件引用不变。
    let group_params = gtk::Box::new(gtk::Orientation::Vertical, 8);
    group_params.add_css_class("panel-card");
    let group_params_title = gtk::Label::new(Some("抽卡参数"));
    group_params_title.add_css_class("draw-group-title"); group_params_title.set_halign(gtk::Align::Start);
    group_params.append(&group_params_title);
    // 素材分类：来自 bootstrap 的 chips。
    let category_label = gtk::Label::new(Some("素材分类（每类各抽一张）"));
    category_label.add_css_class("config-label"); category_label.set_halign(gtk::Align::Start);
    group_params.append(&category_label);
    let category_flow = gtk::FlowBox::new();
    category_flow.set_selection_mode(gtk::SelectionMode::None);
    category_flow.set_max_children_per_line(3);
    category_flow.set_column_spacing(8); category_flow.set_row_spacing(8);
    let categories = Rc::new(RefCell::new(Vec::new()));
    let catalog = Rc::new(RefCell::new(Vec::new()));
    let limits = Rc::new(RefCell::new(Limits::default()));
    group_params.append(&category_flow);

    // 抽取参数：纵排紧凑行，必要参数（轮数/格式/种子）常驻可见。
    let options_label = gtk::Label::new(Some("抽取参数"));
    options_label.add_css_class("config-label"); options_label.set_halign(gtk::Align::Start);
    group_params.append(&options_label);
    let count = gtk::SpinButton::with_range(1.0, limits.borrow().max_count as f64, 1.0);
    count.set_value(3.0); count.set_tooltip_text(Some("指定抽卡轮数"));
    let format = gtk::DropDown::from_strings(&["Markdown", "JSON", "纯文本"]);
    let seed = gtk::Entry::new();
    seed.set_placeholder_text(Some("种子：留空随机，整数可复现")); seed.set_hexpand(true);
    let tag_filter = gtk::Entry::new();
    tag_filter.set_placeholder_text(Some("标签筛选：逗号或顿号分隔，多标签取交集")); tag_filter.set_hexpand(true);
    for row in [labeled("组合轮数", &count), labeled("输出格式", &format), labeled("种子", &seed), labeled("标签筛选", &tag_filter)] {
        row.set_spacing(8);
        group_params.append(&row);
    }
    config_body.append(&group_params);
    // 高级筛选（词条偏好）置于抽卡参数之后：默认收起，不干扰主流程视线。
    config_body.append(&group_pref);

    config_scroll.set_child(Some(&config_body));
    config.append(&config_scroll);
    let action_bar = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    action_bar.set_margin_top(2);
    let random = gtk::Button::with_label("🎲 随机抽卡"); random.add_css_class("btn-primary");
    random.set_hexpand(true);
    let draw = gtk::Button::with_label("🎯 按种子"); draw.add_css_class("btn-soft");
    draw.set_hexpand(true);
    draw.set_tooltip_text(Some("用上方种子输入框中的整数复现一次抽卡"));
    for button in [&random, &draw] { action_bar.append(button); }
    config.append(&action_bar);
    paned.set_start_child(Some(&config));

// 视图栈：抽卡结果 / 抽卡历史，同页内切换，不弹窗。
    let view_stack = gtk::Stack::new();
    view_stack.set_hexpand(true); view_stack.set_vexpand(true);
    view_stack.set_transition_type(gtk::StackTransitionType::Crossfade);

    // —— 结果视图：顶部是对当前结果的操作工具条，中间卡片/文本双视图。
    let view_result = gtk::Box::new(gtk::Orientation::Vertical, 8);
    let result_section = gtk::Label::new(Some("抽卡结果"));
    result_section.add_css_class("section-title"); result_section.set_halign(gtk::Align::Start);
    view_result.append(&result_section);
    // 工具条收敛为「对当前抽卡结果的操作」；素材库入口统一在顶部「词条管理」导航卡，不再两处重复。
    let toolbar = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let favorite = gtk::Button::with_label("★ 收藏"); favorite.set_sensitive(false);
    favorite.set_tooltip_text(Some("收藏 / 取消收藏当前结果"));
    let history = gtk::Button::with_label("🕘 历史");
    history.set_tooltip_text(Some("在本页查看抽卡历史，可按仅收藏过滤并复现"));
    let copy = gtk::Button::with_label("📋 复制");
    copy.set_tooltip_text(Some("复制「格式化输出」页的当前文本"));
    let copy_all = gtk::Button::with_label("⧉ 复制全部卡片");
    copy_all.set_tooltip_text(Some("复制当前全部组合卡片内容（含档案与当前状态）"));
    let export = gtk::Button::with_label("💾 导出");
    export.set_tooltip_text(Some("把当前格式化输出保存为文件"));
    for button in [&favorite, &history, &copy, &copy_all, &export] {
        button.add_css_class("tool-btn");
        toolbar.append(button);
    }
    view_result.append(&toolbar);

    let notebook = gtk::Notebook::new(); notebook.set_hexpand(true); notebook.set_vexpand(true);
    // 结果卡片三种布局：单列（详情）/ 网格（对比浏览）/ 紧凑列表（速览）；由布局切换器实时切换。
    let cards = gtk::Box::new(gtk::Orientation::Vertical, 14);
    // 网格布局用均分列宽的 Grid：FlowBox 按最宽子件的自然宽度分列，换行标签会把列撑满，
    // 网格会退化成单列；Grid 的均分列与自然宽度无关，2 列稳定成立。
    let cards_grid = gtk::Grid::new();
    cards_grid.set_column_homogeneous(true);
    cards_grid.set_column_spacing(12); cards_grid.set_row_spacing(12);
    let cards_compact = gtk::Box::new(gtk::Orientation::Vertical, 4);
    let card_area = gtk::Box::new(gtk::Orientation::Vertical, 0);
    card_area.set_vexpand(true);
    let card_page = gtk::Box::new(gtk::Orientation::Vertical, 6);
    let layout_bar = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let layout_label = gtk::Label::new(Some("卡片布局"));
    layout_label.add_css_class("dim-label"); layout_label.set_valign(gtk::Align::Center);
    let layout = gtk::DropDown::from_strings(&["单列", "网格", "紧凑列表"]);
    layout.set_selected(0); layout.set_valign(gtk::Align::Center);
    layout.set_tooltip_text(Some("三种布局信息一致，仅排布不同"));
    layout_bar.append(&layout_label); layout_bar.append(&layout);
    card_page.append(&layout_bar);
    let card_scroll = scrolled(&card_area);
    card_page.append(&card_scroll);
    card_area.append(&cards);
    // 初始空态：首次抽卡前给出明确引导，避免结果区空白虚空。
    let empty_hint = gtk::Label::new(Some("还没有抽卡结果：在右上角选择创作工程，然后在左侧选择抽卡目的或素材分类，点左下方「随机抽卡」开始。"));
    empty_hint.add_css_class("empty-state"); empty_hint.set_wrap(true);
    cards.append(&empty_hint);
    notebook.append_page(&card_page, Some(&gtk::Label::new(Some("灵感卡片"))));
    let output = gtk::TextView::builder().editable(false).monospace(true)
        .wrap_mode(gtk::WrapMode::WordChar).build();
    let output_scroll = scrolled(&output);
    notebook.append_page(&output_scroll, Some(&gtk::Label::new(Some("格式化输出"))));
    view_result.append(&notebook);
    view_stack.add_named(&view_result, Some("result"));

    // —— 历史视图：本页内浏览全部/仅收藏历史，支持原结果查看、重抽、备注与删除（行内确认）。
    let view_history = gtk::Box::new(gtk::Orientation::Vertical, 8);
    let history_header = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let history_section = gtk::Label::new(Some("抽卡历史"));
    history_section.add_css_class("section-title"); history_section.set_halign(gtk::Align::Start);
    history_section.set_hexpand(true);
    let history_back = gtk::Button::with_label("← 返回结果");
    history_back.add_css_class("btn-soft"); history_back.set_valign(gtk::Align::Center);
    history_back.set_tooltip_text(Some("返回抽卡结果视图"));
    history_header.append(&history_section); history_header.append(&history_back);
    view_history.append(&history_header);
    let history_all = gtk::ToggleButton::with_label("全部历史"); history_all.add_css_class("chip");
    let history_fav = gtk::ToggleButton::with_label("仅收藏"); history_fav.add_css_class("chip");
    history_all.set_active(true);
    let history_filters = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    history_filters.append(&history_all); history_filters.append(&history_fav);
    view_history.append(&history_filters);
    let history_list = gtk::Box::new(gtk::Orientation::Vertical, 8);
    let history_hint = gtk::Label::new(Some("还没有历史记录：完成抽卡后，这里会显示每次抽卡的结果。"));
    history_hint.add_css_class("empty-state"); history_hint.set_wrap(true);
    history_list.append(&history_hint);
    view_history.append(&scrolled(&history_list));
    view_stack.add_named(&view_history, Some("history"));

    paned.set_end_child(Some(&view_stack));

    // 抽卡页 = 配置侧栏 + 视图区 + 全局状态行。
    let page_draw = gtk::Box::new(gtk::Orientation::Vertical, 8);
    page_draw.append(&paned);
    let status = gtk::Label::new(Some("正在连接 Muse 服务；分类与素材池由服务端数据库提供。"));
    status.set_halign(gtk::Align::Start); status.set_wrap(true); status.set_xalign(0.0);
    status.add_css_class("dim-label"); status.add_css_class("result-status");
    page_draw.append(&status);
    stack.add_named(&page_draw, Some("draw"));

    // 词条管理页占位：首次从导航卡进入时惰性构建，避免启动即请求素材列表。
    let manage_slot = gtk::Box::new(gtk::Orientation::Vertical, 0);
    manage_slot.set_hexpand(true); manage_slot.set_vexpand(true);
    stack.add_named(&manage_slot, Some("manage"));

    // 项目一级页占位：同款惰性装配；项目是创作工程容器（聚合抽卡目的与工作区），有独立管理页。
    let projects_slot = gtk::Box::new(gtk::Orientation::Vertical, 0);
    projects_slot.set_hexpand(true); projects_slot.set_vexpand(true);
    stack.add_named(&projects_slot, Some("projects"));

    // 组合一级页占位（V13/P4）：组合槽位配方管理 + 组合抽卡入口；惰性装配。
    let combos_slot = gtk::Box::new(gtk::Orientation::Vertical, 0);
    combos_slot.set_hexpand(true); combos_slot.set_vexpand(true);
    stack.add_named(&combos_slot, Some("combos"));

    // 设置页占位（0.4.0 IA）：服务连接 + 新建工程（应用级配置）；首次进入时惰性装配。
    let settings_slot = gtk::Box::new(gtk::Orientation::Vertical, 0);
    settings_slot.set_hexpand(true); settings_slot.set_vexpand(true);
    stack.add_named(&settings_slot, Some("settings"));

    window.set_child(Some(&root));

    let last_draw = Rc::new(RefCell::new(None));
    let scenes = Rc::new(RefCell::new(Vec::new()));
    let ui = Rc::new(Ui { window: window.clone(), server, token, conn_btn: connect.clone(), category_flow, categories, catalog, limits,
        count, format, seed, tag_filter, category_fields: Rc::new(RefCell::new(Vec::new())), status, cards, cards_grid, cards_compact, card_area, layout: layout.clone(), output, last_draw, favorite: favorite.clone(), scenes, active_pending_id: Rc::new(RefCell::new(None)),
        purpose_section_title: purpose_section_title.clone(), purpose_groups: purpose_groups.clone(),
        settings_slot: settings_slot.clone(), settings_built: Rc::new(std::cell::Cell::new(false)),
        conn_status_label: gtk::Label::new(None), settings_status: gtk::Label::new(None),
        pref_rounds: gtk::SpinButton::with_range(1.0, 20.0, 1.0),
        pref_format: gtk::DropDown::from_strings(&["Markdown", "JSON", "纯文本"]),
        pref_layout: gtk::DropDown::from_strings(&["单列", "网格", "紧凑列表"]),
        settings_prefs_status: gtk::Label::new(None),
        settings_server_list: gtk::Box::new(gtk::Orientation::Vertical, 4),
        prefs: Rc::new(RefCell::new(crate::prefs::UiPrefs::load())),
        prefs_applied: Rc::new(std::cell::Cell::new(false)),
        bootstrap_settings: Rc::new(RefCell::new(Vec::new())),
        service_name: Rc::new(RefCell::new(None)), connection_detail: Rc::new(RefCell::new(String::new())),
        connection_summary: Rc::new(RefCell::new(String::new())),
        active_purpose_id: Rc::new(RefCell::new(None)),
        // 项目上下文（P1）：当前项目 = 抽卡的一级语境；purpose_* 表单件迁至项目页工作区组装，此处先占位。
        purpose_revealer: gtk::Revealer::new(), purpose_name: gtk::Entry::new(),
        purpose_terms: gtk::Box::new(gtk::Orientation::Vertical, 4), purpose_status: gtk::Label::new(None),
        pref_revealer, pref_summary_label: pref_label.clone(), pref_card_revealer, pref_purpose, pref_purpose_ids: Rc::new(RefCell::new(Vec::new())),
        pref_scope: pref_scope.clone(), pref_category: pref_category.clone(), pref_category_ids: Rc::new(RefCell::new(Vec::new())), pref_mode: pref_mode.clone(),
        pref_name, pref_terms, pref_tags_include, pref_tags_exclude, pref_boost, pref_decay, pref_cap,
        pref_strict, pref_list, pref_status, preferences: Rc::new(RefCell::new(Vec::new())),
        active_project: Rc::new(RefCell::new(None)),
        project_ids: Rc::new(RefCell::new(Vec::new())), project_pending_select: Rc::new(RefCell::new(None)),
        purposes_cache: Rc::new(RefCell::new(Vec::new())),
        stack: stack.clone(), tab_draw: tab_draw.clone(), tab_manage: tab_manage.clone(), view_stack: view_stack.clone(),
        history_list: history_list.clone(), history_fav_only: Rc::new(std::cell::Cell::new(false)), manage_slot: manage_slot.clone(), manage_built: Rc::new(std::cell::Cell::new(false)),
        projects_slot: projects_slot.clone(), projects_built: Rc::new(std::cell::Cell::new(false)),
        sidebar_current: sidebar_current.clone(),
        project_switcher_list: project_switcher_list.clone(), project_switcher_popover: project_switcher_popover.clone(),
        projects_list: gtk::Box::new(gtk::Orientation::Vertical, 8),
        project_page_name: gtk::Entry::new(), project_rename_name: gtk::Entry::new(),
        project_page_archive: gtk::Button::with_label("归档/恢复"),
        project_page_status: gtk::Label::new(None),
        projects_cache: Rc::new(RefCell::new(Vec::new())), project_page_selected: Rc::new(RefCell::new(None)),

        project_ws_revealer: gtk::Revealer::new(),
        project_ws_title: gtk::Label::new(None),
        project_ws_back: gtk::Button::with_label("← 收起工作区"),
        project_ws_draw: gtk::Button::with_label("🎴 用此项目抽卡"),
        workspace_purposes: gtk::Box::new(gtk::Orientation::Vertical, 4),
        workspace_scenes: Rc::new(RefCell::new(Vec::new())),
        purpose_editing: Rc::new(RefCell::new(None)),
        purpose_save_btn: gtk::Button::with_label("保存目的"),
        purpose_delete_armed: Rc::new(RefCell::new(None)),
        combos_slot: combos_slot.clone(), combos_built: Rc::new(std::cell::Cell::new(false)),
        combos_list: gtk::Box::new(gtk::Orientation::Vertical, 8),
        combos_cache: Rc::new(RefCell::new(Vec::new())), combo_page_selected: Rc::new(RefCell::new(None)),
        combo_page_status: gtk::Label::new(None),
        combo_form: gtk::Revealer::new(), combo_editing: Rc::new(RefCell::new(None)),
        combo_name: gtk::Entry::new(), combo_desc: gtk::Entry::new(),
        combo_slot_rows: gtk::Box::new(gtk::Orientation::Vertical, 6),
        combo_slot_handles: Rc::new(RefCell::new(Vec::new())),
        combo_form_categories: Rc::new(RefCell::new(Vec::new())),
        combo_form_save: gtk::Button::with_label("保存组合"),
        combo_btn_draw: gtk::Button::with_label("🎴 用此组合抽卡"),
        combo_btn_edit: gtk::Button::with_label("编辑配方"),
        combo_btn_status: gtk::Button::with_label("停用组合"),
        combo_btn_delete: gtk::Button::with_label("删除组合"),
        combo_delete_armed: Rc::new(std::cell::Cell::new(false)),
        combo_banner: combo_banner.clone(), combo_banner_label: combo_banner_label.clone(),
        active_combo: Rc::new(RefCell::new(None)),
        bar_status, log_toggle: log_toggle.clone(), log_panel, log_view, log_count, log_revealer, logs, log_open, log_height,
        responsive: Responsive::start(&window) });
    tab_draw.add_css_class("page-tab--active");
    // 响应式：按窗口宽度切换抽卡页 Paned 主轴——宽屏左右分栏，窄屏（移动端尺寸）纵向堆叠。
    ui.responsive.register_paned(&paned, 880, 352, 430);
    connect.connect_clicked({ let ui = ui.clone(); move |_| connect_service(&ui) });
    log_toggle.connect_clicked({ let ui = ui.clone(); move |_| toggle_log_panel(&ui, None) });
    log_clear.connect_clicked({ let ui = ui.clone(); move |_| {
        ui.logs.borrow_mut().clear();
        ui.log_view.buffer().set_text("");
        ui.log_count.set_text("共 0 条");
        let label = if ui.log_open.get() { "▾ 收起日志" } else { "▸ 展开日志（0）" };
        ui.log_toggle.set_label(label);
        set_bar_status(&ui, "日志缓冲已清空；抽卡历史与库内数据不受影响");
    }});
    // （项目框架化 IA）当前工程的切换入口唯一化在侧栏「项目」面板顶部的当前工程行
    //    （sidebar_current / render_project_switcher / select_project_by_id），
    //    抽卡页顶部上下文行只读展示当前工程名，不再挂切换器。
    pref_add.connect_clicked({ let ui = ui.clone(); move |_| {
        ui.pref_card_revealer.set_reveal_child(true);
        let open = !ui.pref_revealer.reveals_child();
        ui.pref_revealer.set_reveal_child(open);
        if open { load_projects(&ui); refresh_pref_purposes(&ui); refresh_pref_categories(&ui); load_pref_terms(&ui); }
    }});
    pref_save.connect_clicked({ let ui = ui.clone(); move |_| save_preference(&ui) });
    pref_scope.connect_selected_notify({ let ui = ui.clone(); move |_| {
        let global = ui.pref_scope.selected() == 1;
        ui.pref_category.set_sensitive(!global);
        load_pref_terms(&ui);
    }});
    pref_category.connect_selected_notify({ let ui = ui.clone(); move |_| load_pref_terms(&ui) });
    pref_mode.connect_selected_notify({ let ui = ui.clone(); move |_| {
        let weight = ui.pref_mode.selected() == 2;
        ui.pref_boost.set_sensitive(weight);
        ui.pref_decay.set_sensitive(weight);
        ui.pref_cap.set_sensitive(weight);
    }});
    random.connect_clicked({ let ui = ui.clone(); move |_| draw_random(&ui) });
    draw.connect_clicked({ let ui = ui.clone(); move |_| draw_cards(&ui) });
    layout.connect_selected_notify({ let ui = ui.clone(); move |_| {
        apply_card_layout(&ui);
        if let Some(response) = ui.last_draw.borrow().clone() { render_cards(&ui, &response); }
        let name = ["单列", "网格", "紧凑列表"][ui.layout.selected().min(2) as usize];
        ui.status.set_text(&format!("已切换到{name}布局；信息内容不变。"));
    }});
    copy_all.connect_clicked({ let ui = ui.clone(); move |_| {
        let Some(response) = ui.last_draw.borrow().clone() else {
            ui.status.set_text("复制失败：请先完成一次抽卡。");
            return;
        };
        let text = response.groups.iter().map(|group| group_text(&ui, group)).collect::<Vec<_>>().join("\n\n");
        copy_text(&ui, &text, "已复制全部卡片内容（含档案与当前状态）到剪贴板。");
    }});
    favorite.connect_clicked({ let ui = ui.clone(); move |_| toggle_favorite(&ui) });
    history.connect_clicked({ let ui = ui.clone(); move |_| show_history(&ui) });
    history_back.connect_clicked({ let ui = ui.clone(); move |_| ui.view_stack.set_visible_child_name("result") });
    for (button, favorite_only) in [(&history_all, false), (&history_fav, true)] {
        let ui = ui.clone(); let all = history_all.clone(); let fav = history_fav.clone();
        button.connect_clicked(move |_| {
            all.set_active(!favorite_only);
            fav.set_active(favorite_only);
            ui.history_fav_only.set(favorite_only);
            show_history(&ui);
        });
    }
    tab_draw.connect_clicked({ let ui = ui.clone(); move |_| show_page(&ui, "draw") });
    tab_manage.connect_clicked({ let ui = ui.clone(); move |_| show_page(&ui, "manage") });

    settings_btn.connect_clicked({ let ui = ui.clone(); move |_| show_page(&ui, "settings") });
    // （项目面板已并入顶栏/设置页）新建工程唯一入口 = 设置页「新建工程」卡片；
    // 项目工作台不再承载创建表单（创建与管理分离：建在设置、管在工作台）。
    // 当前工程行 Popover 尾动作：去项目工作台（管理当前工程的抽卡目的与归档状态）。
    switch_to_ws.connect_clicked({ let ui = ui.clone(); move |_| {
        ui.project_switcher_popover.popdown();
        show_page(&ui, "projects");
    }});
    // 初始渲染：连接前缓存为空（显空态引导），连接后 load_projects → refresh_project_context 会重建。
    render_sidebar_current_project(&ui);
    render_project_switcher(&ui);


    combo_banner_exit.connect_clicked({ let ui = ui.clone(); move |_| set_combo_channel(&ui, None) });
    copy.connect_clicked({ let ui = ui.clone(); move |_| {
        let text = ui.output.buffer().text(&ui.output.buffer().start_iter(), &ui.output.buffer().end_iter(), false);
        if text.trim().is_empty() {
            ui.status.set_text("暂无格式化输出，请先完成一次抽卡。");
            return;
        }
        if let Some(display) = gdk::Display::default() { display.clipboard().set_text(text.as_str()); }
        ui.status.set_text("已复制格式化输出。");
    }});
    export.connect_clicked({ let ui = ui.clone(); move |_| export_output(&ui) });
    connect_service(&ui);
    // 临时离屏截图钩子（0.4.0 视觉验收，验收后删除）：设置 MUSE_UI_CAPTURE=<输出目录> 时，
    // 启动后等待服务端数据装载，依次切换四个页面并弹切换器渲染 PNG，完成后自动退出进程。
    if let Ok(capture_dir) = std::env::var("MUSE_UI_CAPTURE") {
        let capture_ui = ui.clone();
        let capture_window = window.clone();
        let out_dir = std::path::PathBuf::from(capture_dir);
        // 输出目录不存在时先建（save_to_png 不会自动创建父目录，缺目录直接写盘失败）。
        let _ = std::fs::create_dir_all(&out_dir);
        // 线性时间线：按页序排布「切页/弹层 → 稳定期 → 落图」，末张之后统一退出。
        // 不复用自调度单定时器：旧实现外层每 2.5s 自增一次，pending 耗尽即 exit(0)，
        // 而末张（switch，settle 2.5s）的落图时刻与「耗尽再触发」恰好相撞 → 末图必丢。
        let steps: Vec<(&'static str, &'static str)> = vec![
            ("draw", "page-draw"), ("manage", "page-manage"),
            ("projects", "page-projects"), ("combos", "page-combos"),
            ("settings", "page-settings"), ("switch", "switch-popover"),
        ];
        let mut at: u64 = 2500; // 首页等待：bootstrap + 分类渲染 + 项目/目的装载
        for (page, file) in steps {
            let ui_act = capture_ui.clone();
            glib::timeout_add_local(std::time::Duration::from_millis(at), move || {
                if page == "switch" { ui_act.project_switcher_popover.popup(); }
                else { show_page(&ui_act, page); }
                glib::ControlFlow::Break
            });
            // 弹层需等待 surface 完成分配与绘制，给 2.5s；页面切换 1.2s 即可。
            at += if page == "switch" { 2500 } else { 1200 };
            let ui_shot = capture_ui.clone();
            let win_shot = capture_window.clone();
            let dir_shot = out_dir.clone();
            glib::timeout_add_local(std::time::Duration::from_millis(at), move || {
                let result = if page == "switch" {
                    capture_popover(&ui_shot.project_switcher_popover, &win_shot, &dir_shot.join(format!("{file}.png")))
                } else {
                    capture_png(&win_shot, &dir_shot.join(format!("{file}.png")))
                };
                match result {
                    Ok(()) => append_log(&ui_shot, LogLevel::Info, &format!("离屏截图完成：{file}.png")),
                    Err(error) => {
                        eprintln!("[muse-capture] {file}.png failed: {error}");
                        append_log(&ui_shot, LogLevel::Warn, &format!("离屏截图失败：{error}"));
                    }
                }
                glib::ControlFlow::Break
            });
        }
        // 末张落图后再留 500ms 余量，确认写盘完成才退出。
        glib::timeout_add_local(std::time::Duration::from_millis(at + 500), || {
            std::process::exit(0);
        });
    }
    window.present();
}

/// 离屏截图（临时验收钩子）：snapshot_child 抓取窗口内容渲染树 → gsk Renderer 落纹理 → 存 PNG。
fn capture_png(window: &gtk::ApplicationWindow, path: &std::path::Path) -> Result<(), String> {
    let width = window.width();
    let height = window.height();
    if width <= 0 || height <= 0 { return Err("窗口尚未完成布局（allocation 为空）".into()); }
    let renderer = gtk::prelude::NativeExt::renderer(window).ok_or("窗口渲染器未就绪（未 realize）")?;
    let content = window.child().ok_or("窗口无内容子组件")?;
    let snapshot = gtk::Snapshot::new();
    // 先铺白底：root box 透明区域（窗口背景层不进子树快照）否则落 PNG 为黑色。
    let full = gtk::gsk::graphene::Rect::new(0.0, 0.0, width as f32, height as f32);
    snapshot.append_color(&gtk::gdk::RGBA::new(1.0, 1.0, 1.0, 1.0), &full);
    window.snapshot_child(&content, &snapshot);
    let node = snapshot.to_node().ok_or("快照节点为空")?;
    let bounds = gtk::gsk::graphene::Rect::new(0.0, 0.0, width as f32, height as f32);
    let texture = renderer.render_texture(&node, Some(&bounds));
    texture.save_to_png(path).map_err(|e| e.to_string())
}

/// 离屏截图（临时验收钩子）：snapshot_child 抓取弹层内容渲染树 → gsk Renderer 落纹理 → 存 PNG。
/// Popover 是独立原生表面（不进窗口子树），故按其内容盒单独快照（不含箭头与阴影）。
/// 注意：GtkPopover 内容盒的父节点是 Popover 内部包装节点而非 Popover 本身，
/// snapshot_child 要求「child 的父 == self」，故这里取 content.parent() 作为快照上下文。
fn capture_popover(popover: &gtk::Popover, window: &gtk::ApplicationWindow, path: &std::path::Path) -> Result<(), String> {
    let content = popover.child().ok_or("切换器 Popover 无内容")?;
    let context = content.parent().ok_or("切换器 Popover 内容无父容器")?;
    let width = content.width().max(context.width());
    let height = content.height().max(context.height());
    if width <= 0 || height <= 0 { return Err(format!("Popover 内容尚未布局（{width}x{height}）")); }
    let renderer = gtk::prelude::NativeExt::renderer(window).ok_or("窗口渲染器未就绪（未 realize）")?;
    let snapshot = gtk::Snapshot::new();
    // 先铺白底：内容盒透明区域不进快照否则落 PNG 为黑色。
    let full = gtk::gsk::graphene::Rect::new(0.0, 0.0, width as f32, height as f32);
    snapshot.append_color(&gtk::gdk::RGBA::new(1.0, 1.0, 1.0, 1.0), &full);
    context.snapshot_child(&content, &snapshot);
    let node = snapshot.to_node().ok_or("快照节点为空")?;
    let bounds = gtk::gsk::graphene::Rect::new(0.0, 0.0, width as f32, height as f32);
    let texture = renderer.render_texture(&node, Some(&bounds));
    texture.save_to_png(path).map_err(|e| e.to_string())
}

fn install_css() {
    let provider = gtk::CssProvider::new();
    provider.load_from_data(APP_CSS);
    if let Some(display) = gdk::Display::default() {
        gtk::style_context_add_provider_for_display(&display, &provider, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
    }
}

fn labeled<W: gtk::prelude::IsA<gtk::Widget>>(text: &str, widget: &W) -> gtk::Box {
    let container = gtk::Box::new(gtk::Orientation::Horizontal, 5);
    container.append(&gtk::Label::new(Some(text))); container.append(widget);
    container
}
fn scrolled<W: gtk::prelude::IsA<gtk::Widget>>(widget: &W) -> gtk::ScrolledWindow {
    gtk::ScrolledWindow::builder().hexpand(true).vexpand(true).child(widget).build()
}
/// 页签行按钮工厂（0.4.0 去侧栏）：图标 + 标题一行胶囊，激活态实底白字。
fn page_tab_item(icon: &str, title: &str) -> gtk::Button {
    let button = gtk::Button::new();
    button.add_css_class("page-tab");
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    row.set_halign(gtk::Align::Center);
    let icon_label = gtk::Label::new(Some(icon));
    icon_label.add_css_class("page-tab-icon");
    let title_label = gtk::Label::new(Some(title));
    title_label.add_css_class("page-tab-title");
    row.append(&icon_label); row.append(&title_label);
    button.set_child(Some(&row));
    button
}
/// 页签激活态（0.4.0 去侧栏）：当前页实底高亮，其余常态。
fn set_tab_active(tab: &gtk::Button, active: bool) {
    if active { tab.add_css_class("page-tab--active"); } else { tab.remove_css_class("page-tab--active"); }
}
/// 页面切换：页签激活态跟随；词条管理页 / 项目页 / 组合页首次进入时惰性构建，每次进入刷新数据。
pub(crate) fn show_page(ui: &Ui, name: &str) {
    ui.stack.set_visible_child_name(name);
    set_tab_active(&ui.tab_draw, name == "draw");
    set_tab_active(&ui.tab_manage, name == "manage");
    set_bar_status(ui, match name {
        "manage" => "词条管理 · 维护词条、筛选与批量状态",
        "projects" => "项目工作台 · 管理工程、抽卡目的与工作区（新建工程在「设置」页）",
        "combos" => "组合 · 多槽位抽卡配方：定义、编辑与按组合抽卡",
        "settings" => "设置 · 服务连接与新建创作工程",
        _ => "灵感抽卡 · 选分类与目的，随机组合抽取灵感",
    });
    if name == "manage" {
        if !ui.manage_built.get() {
            ui.manage_slot.append(&crate::library_window::build_page(ui));
            ui.manage_built.set(true);
        }
        crate::library_window::refresh_page();
    }
    if name == "projects" {
        let ui = Rc::new(ui.clone());
        if !ui.projects_built.get() {
            build_projects_page(&ui);
            ui.projects_built.set(true);
        }
        load_projects_page(&ui);
    }
    if name == "combos" {
        let ui = Rc::new(ui.clone());
        if !ui.combos_built.get() {
            build_combos_page(&ui);
            ui.combos_built.set(true);
        }
        load_combos_page(&ui);
    }
    if name == "settings" {
        let ui = Rc::new(ui.clone());
        if !ui.settings_built.get() {
            build_settings_page(&ui);
            ui.settings_built.set(true);
        }
    }
}

/// 设置页（0.4.0 IA）：应用级配置 = 服务连接 + 新建工程。两块表单分别自顶栏（服务连接）
/// 与项目工作台（创建卡）迁入——顶栏只留一级语境与设置入口，工作台只做管理。惰性装配。
/// 设置页（0.4.0 IA 重设计）：应用级配置 = 四张功能卡——
/// ① 服务连接（地址/令牌/连接 + 当前连接状态行，含健康态）；
/// ② 抽卡默认值（轮数/格式/布局，写入本机配置，下次启动回填抽卡页）；
/// ③ 新建工程（创建即设为当前工程）；
/// ④ 服务端业务配置（bootstrap settings 只读一览，调整以数据库为准）。
/// 首次进入时惰性装配（与项目/组合页同款）。
fn build_settings_page(ui: &Rc<Ui>) {
    let page = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let header = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    header.add_css_class("settings-header");
    let head_text = gtk::Box::new(gtk::Orientation::Vertical, 2);
    let title = gtk::Label::new(Some("⚙ 设置"));
    title.add_css_class("settings-header-title"); title.set_halign(gtk::Align::Start);
    let sub = gtk::Label::new(Some("应用级配置：服务连接、抽卡默认值与工程创建；业务参数以服务端数据库为准（只读）"));
    sub.add_css_class("settings-header-sub"); sub.set_halign(gtk::Align::Start);
    sub.set_wrap(true); sub.set_hexpand(true);
    head_text.append(&title); head_text.append(&sub);
    header.append(&head_text);
    page.append(&header);

    let body = gtk::Box::new(gtk::Orientation::Vertical, 10);
    body.add_css_class("settings-body");

    // 卡 1：服务连接（自顶栏迁入）。状态行 = 当前连接的服务名 · 地址 · 健康态（与状态栏同源）。
    let conn_card = gtk::Box::new(gtk::Orientation::Vertical, 8);
    conn_card.add_css_class("panel-card");
    let conn_title = gtk::Label::new(Some("服务连接"));
    conn_title.add_css_class("draw-group-title"); conn_title.set_halign(gtk::Align::Start);
    conn_card.append(&conn_title);
    // 装载时按已建立的连接回填（设置页可能晚于启动自动连接很久才首次打开）。
    let detail = ui.connection_detail.borrow().clone();
    let conn_text = if detail.is_empty() {
        "尚未连接：启动时已尝试自动连接；失败时请检查下方服务地址与令牌后重连。".to_string()
    } else { format!("当前连接：{detail}") };
    ui.conn_status_label.set_text(&conn_text);
    ui.conn_status_label.add_css_class("dim-label");
    ui.conn_status_label.set_halign(gtk::Align::Start); ui.conn_status_label.set_wrap(true);
    conn_card.append(&ui.conn_status_label);
    let conn_row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    conn_row.append(&labeled("服务", &ui.server));
    conn_row.append(&labeled("令牌", &ui.token));
    ui.conn_btn.add_css_class("btn-soft");
    conn_row.append(&ui.conn_btn);
    conn_card.append(&conn_row);
    body.append(&conn_card);

    // 卡 2：抽卡默认值（本机保存，真实功能点）：轮数/格式/布局 → 写本机配置 → 连接后回填抽卡页。
    let defaults_card = gtk::Box::new(gtk::Orientation::Vertical, 8);
    defaults_card.add_css_class("panel-card");
    let defaults_title = gtk::Label::new(Some("抽卡默认值"));
    defaults_title.add_css_class("draw-group-title"); defaults_title.set_halign(gtk::Align::Start);
    defaults_card.append(&defaults_title);
    let defaults_hint = gtk::Label::new(Some("保存后写入本机配置，下次启动（连接成功时）自动回填抽卡页；未保存的项用应用缺省。轮数夹取在服务端区间内。"));
    defaults_hint.add_css_class("dim-label"); defaults_hint.set_wrap(true); defaults_hint.set_halign(gtk::Align::Start);
    defaults_card.append(&defaults_hint);
    // 控件初值 = 已保存偏好（无则应用缺省 3 / Markdown / 单列）。
    let prefs = ui.prefs.borrow().clone();
    let limits = ui.limits.borrow();
    let rounds_initial = prefs.default_rounds
        .unwrap_or(3)
        .clamp(limits.min_count.max(1), limits.max_count.max(1));
    ui.pref_rounds.set_range(limits.min_count.max(1) as f64, limits.max_count.max(1) as f64);
    ui.pref_rounds.set_value(rounds_initial as f64);
    ui.pref_rounds.set_tooltip_text(Some("抽卡页「组合轮数」的缺省值"));
    ui.pref_format.set_selected(match prefs.normalized_format() {
        Some("json") => 1, Some("text") => 2, _ => 0,
    });
    ui.pref_format.set_tooltip_text(Some("抽卡页「输出格式」的缺省值"));
    ui.pref_layout.set_selected(prefs.default_layout.unwrap_or(0).min(2));
    ui.pref_layout.set_tooltip_text(Some("抽卡结果区「卡片布局」的缺省值"));
    let defaults_row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    defaults_row.append(&labeled("默认轮数", &ui.pref_rounds));
    defaults_row.append(&labeled("默认格式", &ui.pref_format));
    defaults_row.append(&labeled("默认布局", &ui.pref_layout));
    defaults_card.append(&defaults_row);
    let defaults_actions = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let save_prefs_btn = gtk::Button::with_label("保存默认值");
    save_prefs_btn.add_css_class("btn-primary");
    let restore_prefs_btn = gtk::Button::with_label("恢复缺省");
    restore_prefs_btn.add_css_class("btn-soft");
    defaults_actions.append(&save_prefs_btn); defaults_actions.append(&restore_prefs_btn);
    defaults_actions.append(&ui.settings_prefs_status);
    defaults_card.append(&defaults_actions);
    ui.settings_prefs_status.add_css_class("dim-label");
    ui.settings_prefs_status.set_halign(gtk::Align::Start); ui.settings_prefs_status.set_wrap(true);
    ui.settings_prefs_status.set_hexpand(true);
    if prefs == crate::prefs::UiPrefs::default() {
        ui.settings_prefs_status.set_text("尚未保存默认值：当前用应用缺省（轮数 3 · Markdown · 单列）。");
    }
    body.append(&defaults_card);

    // 卡 3：服务端业务配置（只读）：bootstrap settings → key/value 行，按 key 排序。
    let server_card = gtk::Box::new(gtk::Orientation::Vertical, 8);
    server_card.add_css_class("panel-card");
    let server_title = gtk::Label::new(Some("服务端业务配置（只读）"));
    server_title.add_css_class("draw-group-title"); server_title.set_halign(gtk::Align::Start);
    server_card.append(&server_title);
    let server_hint = gtk::Label::new(Some("来自服务端数据库（muse_setting），实时生效；修改请在库内调整，客户端不提供写入口。"));
    server_hint.add_css_class("dim-label"); server_hint.set_wrap(true); server_hint.set_halign(gtk::Align::Start);
    server_card.append(&server_hint);
    let server_scroll = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vscrollbar_policy(gtk::PolicyType::Automatic)
        .min_content_height(160).vexpand(true).child(&ui.settings_server_list).build();
    server_card.append(&server_scroll);
    render_settings_server_list(ui);
    body.append(&server_card);

    // 卡 4：新建工程（自项目工作台创建卡迁入）。创建成功即设为当前工程并联动抽卡页。
    let create_card = gtk::Box::new(gtk::Orientation::Vertical, 8);
    create_card.add_css_class("panel-card");
    let create_title = gtk::Label::new(Some("新建工程"));
    create_title.add_css_class("draw-group-title"); create_title.set_halign(gtk::Align::Start);
    create_card.append(&create_title);
    let create_hint = gtk::Label::new(Some("一个工程聚合多个抽卡目的；抽卡必须发生在创作工程内。创建后可在项目工作台管理词条组合。"));
    create_hint.add_css_class("dim-label"); create_hint.set_wrap(true); create_hint.set_halign(gtk::Align::Start);
    create_card.append(&create_hint);
    let create_row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    ui.project_page_name.set_placeholder_text(Some("新项目名称"));
    ui.project_page_name.set_hexpand(true);
    let create_btn = gtk::Button::with_label("＋ 新建工程");
    create_btn.add_css_class("btn-primary");
    create_row.append(&ui.project_page_name); create_row.append(&create_btn);
    create_card.append(&create_row);
    ui.settings_status.add_css_class("dim-label");
    ui.settings_status.set_halign(gtk::Align::Start); ui.settings_status.set_wrap(true);
    create_card.append(&ui.settings_status);
    body.append(&create_card);

    page.append(&scrolled(&body));
    ui.settings_slot.append(&page);
    create_btn.connect_clicked({ let ui = ui.clone(); move |_| create_project_page(&ui) });
    save_prefs_btn.connect_clicked({ let ui = ui.clone(); move |_| save_ui_prefs(&ui) });
    restore_prefs_btn.connect_clicked({ let ui = ui.clone(); move |_| restore_ui_prefs(&ui) });
}

/// 设置页「服务端业务配置」只读列表渲染：bootstrap settings → key/value 行（按 key 排序）；
/// 未连接时给明确引导（连接成功后由 apply_bootstrap 触发重建）。
fn render_settings_server_list(ui: &Ui) {
    while let Some(child) = ui.settings_server_list.first_child() { ui.settings_server_list.remove(&child); }
    let mut rows: Vec<(String, i64)> = ui.bootstrap_settings.borrow().clone();
    rows.sort_by(|a, b| a.0.cmp(&b.0));
    if rows.is_empty() {
        let hint = gtk::Label::new(Some("尚未连接：连接成功后显示服务端数据库中的业务配置（muse_setting）。"));
        hint.add_css_class("dim-label"); hint.set_wrap(true);
        ui.settings_server_list.append(&hint);
        return;
    }
    for (key, value) in rows {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let key_label = gtk::Label::new(Some(&key));
        key_label.add_css_class("settings-kv-key");
        key_label.set_halign(gtk::Align::Start); key_label.set_hexpand(true);
        key_label.set_wrap(false); key_label.set_selectable(true);
        let value_label = gtk::Label::new(Some(&value.to_string()));
        value_label.add_css_class("settings-kv-value");
        value_label.set_halign(gtk::Align::End);
        row.append(&key_label); row.append(&value_label);
        ui.settings_server_list.append(&row);
    }
}

/// 设置页：保存抽卡默认值。轮数夹取在服务端 draw.count.min..max 内；三值一并写入本机配置
/// （%APPDATA%\hermitix-muse\ui-prefs.json），保存后立即回填抽卡页控件（不用等重启）。
fn save_ui_prefs(ui: &Rc<Ui>) {
    let limits = ui.limits.borrow();
    let floor = limits.min_count.max(1);
    let ceiling = limits.max_count.max(1);
    let rounds = (ui.pref_rounds.value() as u32).clamp(floor, ceiling);
    let format = ["markdown", "json", "text"][ui.pref_format.selected().min(2) as usize];
    let layout = ui.pref_layout.selected().min(2);
    let layout_name = ["单列", "网格", "紧凑列表"][layout as usize];
    let prefs = crate::prefs::UiPrefs {
        default_rounds: Some(rounds),
        default_format: Some(format.to_string()),
        default_layout: Some(layout),
    };
    match prefs.save() {
        Ok(path) => {
            *ui.prefs.borrow_mut() = prefs;
            apply_ui_prefs(ui);
            ui.settings_prefs_status.set_text(&format!(
                "已保存：默认轮数 {rounds} · 格式 {format} · 布局 {layout_name}（{}）", path.display()
            ));
            append_log(ui, LogLevel::Success, &format!("抽卡默认值已保存（轮数 {rounds} · {format} · {layout_name}）"));
        }
        Err(error) => ui.settings_prefs_status.set_text(&format!("保存失败：{error}")),
    }
}

/// 设置页：恢复缺省 = 清空本机配置（写空对象）并复位抽卡页控件到应用缺省（3 / Markdown / 单列）。
fn restore_ui_prefs(ui: &Rc<Ui>) {
    *ui.prefs.borrow_mut() = crate::prefs::UiPrefs::default();
    match ui.prefs.borrow().save() {
        Ok(path) => {
            ui.count.set_value(3.0);
            ui.format.set_selected(0);
            ui.layout.set_selected(0);
            apply_card_layout(ui);
            ui.pref_rounds.set_value(3.0);
            ui.pref_format.set_selected(0);
            ui.pref_layout.set_selected(0);
            ui.settings_prefs_status.set_text(&format!("已恢复缺省：轮数 3 · Markdown · 单列（{}）", path.display()));
            append_log(ui, LogLevel::Info, "抽卡默认值已恢复为应用缺省");
        }
        Err(error) => ui.settings_prefs_status.set_text(&format!("恢复缺省失败：{error}")),
    }
}

/// 连接成功后回填已保存的抽卡默认值（仅本次启动第一次连接；重连不覆盖用户手动改动）。
/// 偏好为空时什么都不做（抽卡页保持应用缺省）。
fn apply_ui_prefs(ui: &Ui) {
    if ui.prefs_applied.get() { return; }
    let prefs = ui.prefs.borrow().clone();
    if prefs == crate::prefs::UiPrefs::default() { ui.prefs_applied.set(true); return; }
    let limits = ui.limits.borrow();
    if let Some(rounds) = prefs.default_rounds {
        ui.count.set_value(rounds.clamp(limits.min_count.max(1), limits.max_count.max(1)) as f64);
    }
    if let Some(format) = prefs.normalized_format() {
        ui.format.set_selected(match format { "json" => 1, "text" => 2, _ => 0 });
    }
    if let Some(layout) = prefs.default_layout { ui.layout.set_selected(layout.min(2)); }
    apply_card_layout(ui);
    ui.prefs_applied.set(true);
    append_log(ui, LogLevel::Info, "已按本机保存的默认值回填抽卡页（轮数/格式/布局）");
}

/// 响应式布局：按窗口宽度切换 Paned 主轴——宽屏左右分栏，窄屏（移动端尺寸）纵向堆叠。
#[derive(Clone)]
pub(crate) struct Responsive {
    entries: Rc<RefCell<Vec<PanedRule>>>,
}
struct PanedRule { paned: gtk::Paned, min_wide: i32, wide_position: i32, narrow_position: i32, last: gtk::Orientation }
impl Responsive {
    fn start(window: &gtk::ApplicationWindow) -> Self {
        let this = Responsive { entries: Rc::new(RefCell::new(Vec::new())) };
        let ticker = this.clone();
        let window = window.clone();
        gtk::glib::timeout_add_local(std::time::Duration::from_millis(300), move || {
            let width = window.width();
            if width > 0 { ticker.apply(width); }
            gtk::glib::ControlFlow::Continue
        });
        this
    }
    pub(crate) fn register_paned(&self, paned: &gtk::Paned, min_wide: i32, wide_position: i32, narrow_position: i32) {
        let last = paned.orientation();
        self.entries.borrow_mut().push(PanedRule { paned: paned.clone(), min_wide, wide_position, narrow_position, last });
    }
    fn apply(&self, width: i32) {
        let mut entries = self.entries.borrow_mut();
        for rule in entries.iter_mut() {
            let want = if width >= rule.min_wide { gtk::Orientation::Horizontal } else { gtk::Orientation::Vertical };
            if want != rule.last {
                rule.last = want;
                rule.paned.set_orientation(want);
                rule.paned.set_position(if want == gtk::Orientation::Horizontal { rule.wide_position } else { rule.narrow_position });
            }
        }
    }
}
pub(crate) fn client(ui: &Ui) -> Result<MuseClient, String> {
    MuseClient::new(ui.server.text().to_string(), ui.token.text().to_string()).map_err(|e| e.to_string())
}

/// 追加一条界面日志：写入环形缓冲 → 全量重渲染 → 同步日志标题条数与折叠按钮文案。
/// level 只影响行配色与语气；消息内容由调用方给出（服务端原文或操作摘要）。
pub(crate) fn append_log(ui: &Ui, level: LogLevel, message: &str) {
    let time = match glib::DateTime::now_local() {
        Ok(now) => now.format("%H:%M:%S").map(|text| text.to_string()).unwrap_or_default(),
        Err(_) => String::new(),
    };
    {
        let mut logs = ui.logs.borrow_mut();
        logs.push(LogEntry { time, level, message: message.to_string() });
        let excess = logs.len().saturating_sub(LOG_RING_MAX);
        if excess > 0 { logs.drain(..excess); }
    }
    render_logs(ui);
    let count = ui.logs.borrow().len();
    ui.log_count.set_text(&format!("共 {count} 条"));
    let toggle_label = if ui.log_open.get() { "▾ 收起日志".to_string() } else { format!("▸ 展开日志（{count}）") };
    ui.log_toggle.set_label(&toggle_label);
}
/// 全量重渲染日志文本（环形截断后保持视图与缓冲一致），滚动停在最新一行。
fn render_logs(ui: &Ui) {
    let buffer = ui.log_view.buffer();
    buffer.set_text("");
    for entry in ui.logs.borrow().iter() {
        let (label, tag) = match entry.level {
            LogLevel::Info => ("INFO", "log-info"),
            LogLevel::Success => ("OK  ", "log-success"),
            LogLevel::Warn => ("WARN", "log-warn"),
            LogLevel::Error => ("ERR ", "log-error"),
        };
        let offset = buffer.char_count();
        let mut iter = buffer.end_iter();
        buffer.insert(&mut iter, &format!("{} [{}] {}\n", entry.time, label, entry.message));
        let start = buffer.iter_at_offset(offset);
        let end = buffer.end_iter();
        let _ = buffer.apply_tag_by_name(tag, &start, &end);
    }
    let mut end = buffer.end_iter();
    ui.log_view.scroll_to_iter(&mut end, 0.0, true, 0.0, 1.0);
}
/// 日志区折叠/展开：Revealer 滑动过渡（界面流畅）；展开时恢复记忆高度（夹取区间内）；
/// 收起后面板隐藏但缓冲保留，展开即回显。open=None 时取反当前态（按钮行为）。
pub(crate) fn toggle_log_panel(ui: &Ui, open: Option<bool>) {
    let next = open.unwrap_or(!ui.log_open.get());
    ui.log_open.set(next);
    ui.log_revealer.set_reveal_child(next);
    if next {
        let ceiling = (ui.window.height().max(600) * 3 / 5).max(LOG_MIN_HEIGHT + 60);
        let height = ui.log_height.get().clamp(LOG_MIN_HEIGHT, ceiling);
        ui.log_height.set(height);
        ui.log_panel.set_height_request(height);
    }
    let count = ui.logs.borrow().len();
    let toggle_label = if next { "▾ 收起日志".to_string() } else { format!("▸ 展开日志（{count}）") };
    ui.log_toggle.set_label(&toggle_label);
    set_bar_status(ui, if next { "日志区已展开：拖拽顶部手柄调整高度，折叠后内容保留" } else { "日志区已收起：日志内容保留，可随时展开" });
}
/// 状态栏左侧常驻摘要：连接态 / 当前页 / 最近操作的单一展示位（单行超长省略）。
/// 状态栏文案：连接摘要常驻前缀（已连接 {服务名} · {地址} / 未连接），其后跟本次操作/页面状态。
pub(crate) fn set_bar_status(ui: &Ui, text: &str) {
    let summary = ui.connection_summary.borrow();
    let composed = if summary.is_empty() { text.to_string() } else { format!("{summary}｜{text}") };
    ui.bar_status.set_text(&composed);
}
fn selected_categories(ui: &Ui) -> Vec<String> {
    ui.categories.borrow().iter().filter(|(_, button)| button.is_active()).map(|(id, _)| id.clone()).collect()
}
/// 标签筛选输入解析（V11）：逗号/顿号分隔，trim 去空；去重保序（同标签重复输入只生效一次）。
fn parse_tag_filter(ui: &Ui) -> Vec<String> {
    let mut tags: Vec<String> = Vec::new();
    for tag in ui.tag_filter.text().split([',', '，', '、']).map(str::trim).filter(|tag| !tag.is_empty()) {
        if !tags.iter().any(|existing| existing == tag) { tags.push(tag.to_string()); }
    }
    tags
}
/// 分类显示名：来自 bootstrap 的数据库分类；未知分类回退为 ID 本身。
pub(crate) fn category_display(ui: &Ui, id: &str) -> String {
    ui.catalog.borrow().iter().find(|category| category.id == id)
        .map(|category| category.label.clone())
        .unwrap_or_else(|| id.to_string())
}
pub(crate) fn category_icon(ui: &Ui, id: &str) -> String {
    ui.catalog.borrow().iter().find(|category| category.id == id)
        .map(|category| category.icon.clone())
        .unwrap_or_else(|| "✦".to_string())
}
/// 分类内容属性：fiction 用人设六档案标题，其余（real）用写实六档案标题；未知分类回退 real。
pub(crate) fn category_kind(ui: &Ui, id: &str) -> String {
    ui.catalog.borrow().iter().find(|category| category.id == id)
        .map(|category| if category.content_kind.is_empty() { "real".to_string() } else { category.content_kind.clone() })
        .unwrap_or_else(|| "real".to_string())
}
/// 档案分层展示：左边框轻量分组，逐行「标题 + 内容」；标题与顺序由服务端 category_fields 下发，
/// 「当前状态」未提供时显式标记（不与漏渲染混淆），无任何档案内容时不渲染整块。
fn append_archives(ui: &Ui, container: &gtk::Box, item: &muse_core::Material) {
    let fields = archive_fields(ui, &item.category);
    let pairs: Vec<(String, String, bool)> = fields.iter()
        .filter(|(key, _)| key.as_str() != "current_status")
        .filter_map(|(key, label)| {
            archive_value(item, key).map(str::trim).filter(|text| !text.is_empty())
                .map(|text| (label.clone(), text.to_string(), false))
        })
        .collect();
    let status_row: Option<(String, String, bool)> = fields.iter().find(|(key, _)| key.as_str() == "current_status")
        .map(|(_, label)| {
            let provided = archive_value(item, "current_status").map(str::trim).filter(|text| !text.is_empty());
            (label.clone(), provided.unwrap_or(UNPROVIDED_NOTE).to_string(), provided.is_none())
        });
    if pairs.is_empty() && status_row.is_none() {
        return;
    }
    let archive_box = gtk::Box::new(gtk::Orientation::Vertical, 4);
    archive_box.add_css_class("archive-block");
    for (title, text, unprovided) in pairs.into_iter().chain(status_row) {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let key = gtk::Label::new(Some(title.as_str()));
        key.add_css_class("archive-key"); key.set_width_chars(6); key.set_halign(gtk::Align::Start);
        key.set_valign(gtk::Align::Start);
        let value = gtk::Label::new(Some(text.as_str()));
        if unprovided { value.add_css_class("dim-label"); }
        value.add_css_class("archive-value");
        value.set_wrap(true); value.set_xalign(0.0); value.set_hexpand(true); value.set_halign(gtk::Align::Start);
        row.append(&key); row.append(&value);
        archive_box.append(&row);
    }
    container.append(&archive_box);
}
/// 项目上下文装载（P1 概念重设计）：拉取工程列表 → 填 project_ids → 重建上下文切换器 →
/// 自动选定当前项目（待选中 > 当前仍存在 > 首个 ACTIVE）；联动抽卡页目的 chips 与项目页。
fn load_projects(ui: &Rc<Ui>) {
    let client = match client(ui) { Ok(value) => value, Err(error) => { ui.status.set_text(&error); return; } };
    run_bg(move || client.projects(), {
        let ui = ui.clone();
        move |result: Result<Vec<muse_core::Project>, _>| match result {
            Ok(projects) => {
                *ui.project_ids.borrow_mut() = projects.iter().map(|p| (p.id.clone(), p.name.clone())).collect();
                // 同步缓存：当前工程行 Popover 的工程列表与项目页共用 projects_cache（连接即装，不依赖先进工作台）。
                *ui.projects_cache.borrow_mut() = projects.clone();
                let pending = ui.project_pending_select.borrow_mut().take();
                // D6 归档即冻结语境：语境延续分支与自动选择分支都不落 ARCHIVED 工程——
                // 当前工程在他端被归档后重载时强制退出语境，而不是继续带着已冻结工程抽卡。
                let chosen = pending.as_deref()
                    .and_then(|id| projects.iter().position(|project| project.id == id))
                    .or_else(|| ui.active_project.borrow().as_ref()
                        .and_then(|(id, _)| projects.iter().position(|project| &project.id == id && project.status != "ARCHIVED")))
                    .or_else(|| projects.iter().position(|project| project.status != "ARCHIVED"));
                match chosen {
                    Some(position) => {
                        let project = projects[position].clone();
                        *ui.active_project.borrow_mut() = Some((project.id.clone(), project.name.clone()));
                        *ui.project_page_selected.borrow_mut() = Some(project.id.clone());
                    }
                    None => {
                        *ui.active_project.borrow_mut() = None;
                    }
                }
                sync_active_purpose_to_project(&ui);
                refresh_project_context(&ui);
                refresh_purpose_chips(&ui);
                if ui.projects_built.get() { load_projects_page(&ui); }
            }
            Err(error) => ui.status.set_text(&format!("项目加载失败：{error}")),
        }
    });
}

/// 刷新当前项目的三处呈现（0.4.0 IA）：① 抽卡页上下文行文案；② 侧栏「抽卡目的」分区
/// （标题 + 列表按当前项目过滤）；③ 顶栏当前工程行与其 Popover 列表。
/// 无工程 → 上下文行与目的分区都给明确引导（Q3 抽卡必有工程），不静默放空。
pub(crate) fn refresh_project_context(ui: &Rc<Ui>) {
    render_sidebar_current_project(ui);
    render_project_switcher(ui);
    render_draw_purposes(ui);
}

/// 顶栏当前工程行渲染（top-right switcher）：选中工程 → 「当前工程」徽标 + 工程名 + 名下目的数 + ▾；
/// 未选 → 「尚未选择工程 ▾」（仍可点开列表选择）。Popover 列表本身由 render_project_switcher 重建。
/// 顶栏项目切换行渲染（右上角 switcher）：去掉「当前工程」徽标——顶栏只放
/// 「工程名 · N 个目的 ▾」（无工程时「选择工程 ▾」），形态与相邻「⚙ 设置」按钮协调
/// （同高胶囊、弱化边框、垂直居中），不抢品牌标题视线。
fn render_sidebar_current_project(ui: &Rc<Ui>) {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    row.set_valign(gtk::Align::Center);
    match ui.active_project.borrow().clone() {
        Some((_, name)) => {
            let name_label = gtk::Label::new(Some(&name));
            name_label.add_css_class("sidebar-current-name");
            name_label.set_halign(gtk::Align::Start);
            name_label.set_ellipsize(pango::EllipsizeMode::End); name_label.set_max_width_chars(14);
            let chevron = gtk::Label::new(Some("▾"));
            chevron.add_css_class("sidebar-current-chevron");
            row.append(&name_label); row.append(&chevron);
        }
        None => {
            let empty = gtk::Label::new(Some("选择工程"));
            empty.add_css_class("sidebar-current-name");
            empty.set_halign(gtk::Align::Start);
            let chevron = gtk::Label::new(Some("▾"));
            chevron.add_css_class("sidebar-current-chevron");
            row.append(&empty); row.append(&chevron);
        }
    }
    ui.sidebar_current.set_child(Some(&row));
}

/// 侧栏当前工程行 Popover 列表渲染（§57）：读 projects_cache——ACTIVE 在前、ARCHIVED 置灰禁选
/// 在后；当前项高亮，点击即切换抽卡语境不离开当前页面。空态引导经面板头「✚ 新建」创建。
/// （整行内容见 render_sidebar_current_project；此处只重建 Popover 内的动态列表。）
fn render_project_switcher(ui: &Rc<Ui>) {
    while let Some(child) = ui.project_switcher_list.first_child() { ui.project_switcher_list.remove(&child); }
    let active_id = ui.active_project.borrow().as_ref().map(|(id, _)| id.clone());
    let mut sorted: Vec<muse_core::Project> = ui.projects_cache.borrow().clone();
    sorted.sort_by(|a, b| (a.status == "ARCHIVED").cmp(&(b.status == "ARCHIVED")).then(a.name.cmp(&b.name)));
    for project in sorted {
        let archived = project.status == "ARCHIVED";
        let row = gtk::Button::new();
        row.add_css_class("sidebar-project-row");
        if active_id.as_deref() == Some(project.id.as_str()) { row.add_css_class("sidebar-project-row--active"); }
        let content = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let dot = gtk::Label::new(Some(if archived { "○" } else { "●" }));
        dot.add_css_class("sidebar-project-dot");
        let name_label = gtk::Label::new(Some(&project.name));
        name_label.add_css_class("sidebar-project-name");
        name_label.set_halign(gtk::Align::Start); name_label.set_hexpand(true);
        name_label.set_ellipsize(pango::EllipsizeMode::End); name_label.set_max_width_chars(14);
        content.append(&dot); content.append(&name_label);
        if archived {
            let tag = gtk::Label::new(Some("已归档"));
            tag.add_css_class("sidebar-empty");
            content.append(&tag);
            row.set_sensitive(false);
            row.set_tooltip_text(Some("已归档工程冻结抽卡：恢复后才能作为当前工程"));
        } else {
            let tag = gtk::Label::new(Some(&project.purpose_count.to_string()));
            tag.add_css_class("sidebar-project-dot");
            tag.set_tooltip_text(Some("名下抽卡目的数"));
            content.append(&tag);
        }
        row.set_child(Some(&content));
        row.connect_clicked({ let ui = ui.clone(); let id = project.id.clone(); let name = project.name.clone(); move |_| {
            ui.project_switcher_popover.popdown();
            select_project_by_id(&ui, &id, &name);
        }});
        ui.project_switcher_list.append(&row);
    }
    if ui.projects_cache.borrow().is_empty() {
            let hint = gtk::Label::new(Some("暂无工程：在「设置」页新建首个创作工程（顶栏右上角可切换工程）。"));
        hint.add_css_class("sidebar-empty"); hint.set_wrap(true);
        ui.project_switcher_list.append(&hint);
    }
}

/// 当前工程行 Popover 点击切换当前工程（项目框架化）：设 active + 项目页选中态 → 联动目的一致性/
/// 抽卡语境/目的 chips/侧栏当前工程行与 Popover/（已构建时）项目工作台。与项目卡点选同源同一组刷新动作。
fn select_project_by_id(ui: &Rc<Ui>, id: &str, name: &str) {
    *ui.active_project.borrow_mut() = Some((id.to_string(), name.to_string()));
    *ui.project_page_selected.borrow_mut() = Some(id.to_string());
    sync_active_purpose_to_project(ui);
    refresh_project_context(ui);
    refresh_purpose_chips(ui);
    if ui.projects_built.get() { load_projects_page(ui); }
    set_bar_status(ui, &format!("当前工程：{name}（抽卡发生在此创作工程内）"));
    append_log(ui, LogLevel::Info, &format!("已切换当前工程：{name}"));
}

/// 从目的缓存按当前项目重渲染侧栏目的列表（切换项目/装载后即时联动，不重复请求）。
fn refresh_purpose_chips(ui: &Rc<Ui>) {
    render_draw_purposes(ui);
}

/// 当前项目语境下选中目的的一致性（P1 验收④）：active_purpose_id 不属于当前项目、
/// 已停用或语境为空时清空——切换/退出语境后不得携带他项目或停用目的发起抽卡。
fn sync_active_purpose_to_project(ui: &Rc<Ui>) {
    let active = ui.active_purpose_id.borrow().clone();
    let Some(active_id) = active else { return };
    let project_id = ui.active_project.borrow().as_ref().map(|(id, _)| id.clone());
    let valid = match project_id.as_deref() {
        Some(project) => ui.purposes_cache.borrow().iter().any(|purpose| {
            purpose.id == active_id && purpose.enabled
                && purpose.project_id.as_deref() == Some(project)
        }),
        None => false,
    };
    if !valid { *ui.active_purpose_id.borrow_mut() = None; }
}

// ===== 项目一级页：项目是抽卡目的的唯一归属（Project 1..* Purpose），有独立管理入口，不藏在目的表单里 =====

/// 构建项目页骨架：管理操作卡（新建 / 重命名 / 归档恢复 / 刷新）+ 项目卡列表 + 项目工作区（容器视图）。
fn build_projects_page(ui: &Rc<Ui>) {
    // 页头（0.4.0 视觉重构）：标题/说明独立成行，与表单操作分离；刷新收进页头右侧，
    // 主操作区从此只剩「步骤卡」序列，视线顺序 = 先看这是什么页 → 再按步骤操作。
    let page = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let header = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    header.add_css_class("projects-header");
    let head_text = gtk::Box::new(gtk::Orientation::Vertical, 2);
    let title = gtk::Label::new(Some("🗂 项目工作台"));
    title.add_css_class("projects-header-title"); title.set_halign(gtk::Align::Start);
    let sub = gtk::Label::new(Some("项目是创作工程容器：一个工程聚合多个抽卡目的；归档工程后名下目的冻结不可抽卡"));
    sub.add_css_class("projects-header-sub"); sub.set_halign(gtk::Align::Start);
    sub.set_wrap(true); sub.set_hexpand(true);
    head_text.append(&title); head_text.append(&sub);
    let refresh_btn = gtk::Button::with_label("↻ 刷新");
    refresh_btn.add_css_class("tool-btn");
    header.append(&head_text); header.append(&refresh_btn);
    page.append(&header);

    // 双栏：左 = 步骤化表单（① 新建 ② 管理选中）+ 项目卡列表；右 = 选中工程的工作区。
    // 响应式：窗口宽度 >= PROJECTS_WIDE_BREAKPOINT 时横向双栏，否则纵向堆叠（见下方宽度监听）。
    let columns = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    columns.add_css_class("projects-columns");
    let main_col = gtk::Box::new(gtk::Orientation::Vertical, 10);
    main_col.add_css_class("projects-main");
    let side_col = gtk::Box::new(gtk::Orientation::Vertical, 0);
    side_col.add_css_class("projects-side");
    side_col.set_width_request(420);

    // 创建与管理分离（0.4.0 IA）：新建工程入口迁至「设置」页，工作台只做管理——
    // 在此留一行指引，避免用户在工作台找创建入口（原步骤卡 ① 与列表区右键已移除）。
    let create_guide = gtk::Label::new(Some("新建工程：请到左侧「设置」页 → 新建工程（创建在设置、管理在工作台）"));
    create_guide.add_css_class("dim-label"); create_guide.set_wrap(true);
    create_guide.set_halign(gtk::Align::Start);
    main_col.append(&create_guide);

    // 步骤卡：重命名 / 归档恢复，作用于列表中点选的项目卡（选中前禁用按钮）。
    let manage_card = gtk::Box::new(gtk::Orientation::Vertical, 8);
    manage_card.add_css_class("step-card");
    let manage_head = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    manage_head.add_css_class("step-head");
    let manage_badge = gtk::Label::new(Some("①"));
    manage_badge.add_css_class("step-badge");
    let manage_title = gtk::Label::new(Some("管理选中项目"));
    manage_title.add_css_class("step-title");
    let manage_hint = gtk::Label::new(Some("先在下方列表点选一个项目卡；新建工程在「设置」页"));
    manage_hint.add_css_class("step-hint"); manage_hint.set_hexpand(true);
    manage_hint.set_halign(gtk::Align::End);
    manage_head.append(&manage_badge); manage_head.append(&manage_title); manage_head.append(&manage_hint);
    manage_card.append(&manage_head);
    let manage_row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    ui.project_rename_name.set_placeholder_text(Some("新名称（留空则不修改）"));
    ui.project_rename_name.set_hexpand(true);
    let rename_btn = gtk::Button::with_label("✎ 重命名");
    rename_btn.add_css_class("btn-soft");
    ui.project_page_archive.add_css_class("btn-soft");
    manage_row.append(&ui.project_rename_name); manage_row.append(&rename_btn); manage_row.append(&ui.project_page_archive);
    manage_card.append(&manage_row);
    ui.project_page_status.add_css_class("dim-label");
    ui.project_page_status.set_halign(gtk::Align::Start);
    ui.project_page_status.set_wrap(true);
    manage_card.append(&ui.project_page_status);
    main_col.append(&manage_card);

    // 项目卡列表：独立滚动区，标题与卡片间距统一；ACTIVE 在前、ARCHIVED 在后。
    let list_title = gtk::Label::new(Some("全部项目"));
    list_title.add_css_class("config-label"); list_title.set_halign(gtk::Align::Start);
    main_col.append(&list_title);
    let scroll = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vscrollbar_policy(gtk::PolicyType::Automatic)
        .hexpand(true).vexpand(true).child(&ui.projects_list).build();
    main_col.append(&scroll);
    // （创建入口已迁「设置」页）项目列表区不再挂新建右键菜单；工作区的目的创建右键保留（见下）。
    columns.append(&main_col);

    // 项目工作区（P1）：容器视图——选中项目卡后展开，聚合名下抽卡目的与页内表单；
    // 目的表单从抽卡页迁入此处（Q5：抽卡页不再提供直接建目入口，项目不再以任何表单配置项形式出现）；
    // §58：「新建抽卡目的」入口 = 目的列表区右键菜单（无常驻按钮）。
    let ws = gtk::Box::new(gtk::Orientation::Vertical, 8);
    ws.add_css_class("workspace-panel");
    let ws_head = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    ui.project_ws_title.add_css_class("section-title");
    ui.project_ws_title.set_halign(gtk::Align::Start); ui.project_ws_title.set_hexpand(true);
    ui.project_ws_draw.add_css_class("btn-primary");
    ui.project_ws_back.add_css_class("btn-soft");
    ws_head.append(&ui.project_ws_title); ws_head.append(&ui.project_ws_draw); ws_head.append(&ui.project_ws_back);
    ws.append(&ws_head);
    let ws_purpose_label = gtk::Label::new(Some("名下抽卡目的（点击选用并回抽卡页）"));
    ws_purpose_label.add_css_class("config-label"); ws_purpose_label.set_halign(gtk::Align::Start);
    ws.append(&ws_purpose_label);
    let ws_scroll = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vscrollbar_policy(gtk::PolicyType::Automatic)
        .min_content_height(160).vexpand(true).child(&ui.workspace_purposes).build();
    ws.append(&ws_scroll);
    // §58：目的列表区右键 →「✚ 新建抽卡目的…」打开新建模式表单（原「＋ 定义目的」常驻按钮移除；
    // 归档工程的冻结校验在菜单动作内执行，与旧按钮态口径一致）。
    {
        attach_context_menu(&ui.workspace_purposes, vec![("✚ 新建抽卡目的…", Rc::new({
            let ui = ui.clone();
            move || {
                let selected = ui.project_page_selected.borrow().clone();
                match selected.as_deref()
                    .and_then(|id| ui.projects_cache.borrow().iter().find(|project| project.id == id).cloned())
                {
                    Some(project) if project.status != "ARCHIVED" => open_purpose_form_create(&ui),
                    Some(_) => ui.project_page_status.set_text("已归档项目冻结新增目的：请先恢复项目。"),
                    None => ui.project_page_status.set_text("请先点选一个项目卡，再新建抽卡目的。"),
                }
            }
        }))]);
    }
    ui.purpose_revealer.set_transition_type(gtk::RevealerTransitionType::SlideDown);
    ui.purpose_revealer.set_reveal_child(false);
    let purpose_form = gtk::Box::new(gtk::Orientation::Vertical, 6);
    purpose_form.add_css_class("panel-card");
    ui.purpose_name.set_placeholder_text(Some("目的名称（同一项目内唯一）"));
    ui.purpose_name.set_hexpand(true);
    purpose_form.append(&ui.purpose_name);
    let terms_scroll = gtk::ScrolledWindow::new();
    terms_scroll.set_child(Some(&ui.purpose_terms));
    terms_scroll.set_min_content_height(150);
    terms_scroll.set_max_content_height(240);
    purpose_form.append(&terms_scroll);
    ui.purpose_save_btn.add_css_class("btn-primary");
    purpose_form.append(&ui.purpose_save_btn);
    ui.purpose_status.set_text("勾选至少一个词条后保存；重复勾选不会生效。");
    ui.purpose_status.set_wrap(true); ui.purpose_status.set_halign(gtk::Align::Start);
    purpose_form.append(&ui.purpose_status);
    ui.purpose_revealer.set_child(Some(&purpose_form));
    ws.append(&ui.purpose_revealer);
    ui.project_ws_revealer.set_transition_type(gtk::RevealerTransitionType::SlideDown);
    ui.project_ws_revealer.set_reveal_child(false);
    ui.project_ws_revealer.set_child(Some(&ws));
    side_col.append(&ui.project_ws_revealer);
    columns.append(&side_col);
    page.append(&columns);

    // 响应式：窄窗口（< 断点）双栏换向为纵向堆叠，宽窗口恢复横向；只切换 orientation 与宽度请求，
    // 不重建任何子组件，选中/表单状态不受布局切换影响。
    // （GTK4 窗口 width 非 GObject 属性、无通知信号，用低频 tick 轮询；仅在过界瞬间做一次切换。）
    let wide = std::rc::Rc::new(std::cell::Cell::new(true));
    let columns_weak = columns.downgrade();
    let side_weak = side_col.downgrade();
    let window_ref = ui.window.clone();
    glib::timeout_add_local(std::time::Duration::from_millis(400), move || {
        let (Some(columns), Some(side)) = (columns_weak.upgrade(), side_weak.upgrade()) else {
            return glib::ControlFlow::Break;
        };
        let now_wide = window_ref.width() >= PROJECTS_WIDE_BREAKPOINT;
        if now_wide != wide.get() {
            wide.set(now_wide);
            if now_wide {
                columns.set_orientation(gtk::Orientation::Horizontal);
                side.set_width_request(-1);
                side.set_hexpand(false); side.set_vexpand(false);
            } else {
                columns.set_orientation(gtk::Orientation::Vertical);
                side.set_width_request(-1);
                side.set_hexpand(true); side.set_vexpand(true);
            }
        }
        glib::ControlFlow::Continue
    });

    ui.projects_slot.append(&page);

    refresh_btn.connect_clicked({ let ui = ui.clone(); move |_| load_projects_page(&ui) });
    rename_btn.connect_clicked({ let ui = ui.clone(); move |_| rename_project_page(&ui) });
    ui.project_page_archive.connect_clicked({ let ui = ui.clone(); move |_| toggle_project_status_page(&ui) });
    ui.project_ws_back.connect_clicked({ let ui = ui.clone(); move |_| {
        ui.project_ws_revealer.set_reveal_child(false);
    }});
    ui.project_ws_draw.connect_clicked({ let ui = ui.clone(); move |_| {
        let selected = ui.project_page_selected.borrow().clone();
        let project = selected.as_deref()
            .and_then(|id| ui.projects_cache.borrow().iter().find(|project| project.id == id).cloned());
        let Some(project) = project else { ui.project_page_status.set_text("请先点选一个项目卡。"); return; };
        if project.status == "ARCHIVED" { ui.project_page_status.set_text("已归档项目冻结抽卡：请先恢复。"); return; }
        *ui.active_project.borrow_mut() = Some((project.id.clone(), project.name.clone()));
        sync_active_purpose_to_project(&ui);
        refresh_project_context(&ui);
        refresh_purpose_chips(&ui);
        show_page(&ui, "draw");
        draw_cards_with_seed(&ui, None, true);
    }});
    ui.purpose_save_btn.connect_clicked({ let ui = ui.clone(); move |_| save_purpose(&ui) });
}

/// 项目页数据装载：拉取项目全量（purpose_count 由服务端下发），重建项目卡列表。
fn load_projects_page(ui: &Rc<Ui>) {
    let client = match client(ui) { Ok(value) => value, Err(error) => { ui.project_page_status.set_text(&error); return; } };
    run_bg(move || client.projects(), {
        let ui = ui.clone();
        move |result: Result<Vec<muse_core::Project>, _>| match result {
            Ok(projects) => {
                *ui.projects_cache.borrow_mut() = projects.clone();
                render_project_cards(&ui, &projects);
                render_project_switcher(&ui);
            }
            Err(error) => ui.project_page_status.set_text(&format!("项目加载失败：{error}")),
        }
    });
}

/// 项目卡渲染：整卡可选（同组互斥），选中卡 = 当前创作工程（与抽卡页上下文行同源）并展开其工作区；
/// 归档项目卡虚线置灰，徽标区分「进行中 / 已归档」。
fn render_project_cards(ui: &Rc<Ui>, projects: &[muse_core::Project]) {
    while let Some(child) = ui.projects_list.first_child() { ui.projects_list.remove(&child); }
    let mut sorted: Vec<&muse_core::Project> = projects.iter().collect();
    sorted.sort_by(|a, b| (a.status == "ARCHIVED").cmp(&(b.status == "ARCHIVED")).then(a.name.cmp(&b.name)));
    // 重建后选中项目若已不存在（他端删除），清空选中态避免操作打到失效 id；
    // 未显式选中时以抽卡页当前项目兜底（项目页选中卡与抽卡语境同源）。
    let previous = ui.project_page_selected.borrow().clone()
        .or_else(|| ui.active_project.borrow().clone().map(|(id, _)| id));
    let still_there = previous.as_deref()
        .map(|id| sorted.iter().any(|project| project.id == id))
        .unwrap_or(false);
    if !still_there { *ui.project_page_selected.borrow_mut() = None; }
    let mut group: Option<gtk::ToggleButton> = None;
    // 抽卡页当前工程（active_project）：在对应项目卡上打「当前」角标——与项目页选中态同源，
    // 纯展示增强（既有的选中兜底逻辑不变），让「哪张卡是抽卡正在用的工程」一眼可辨。
    let active_project_id = ui.active_project.borrow().as_ref().map(|(id, _)| id.clone());
    for project_ref in sorted {
        let project = project_ref.clone();
        let archived = project.status == "ARCHIVED";
        let card = gtk::ToggleButton::new();
        card.add_css_class("project-card");
        if archived { card.add_css_class("dim-group"); }
        if let Some(first) = group.as_ref() { card.set_group(Some(first)); } else { group = Some(card.clone()); }
        let body = gtk::Box::new(gtk::Orientation::Vertical, 4);
        let title_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        if active_project_id.as_deref() == Some(project.id.as_str()) {
            let flag = gtk::Label::new(Some("当前"));
            flag.add_css_class("project-card-flag");
            title_row.append(&flag);
        }
        let name_label = gtk::Label::new(Some(&project.name));
        name_label.add_css_class("project-card-title"); name_label.set_halign(gtk::Align::Start);
        name_label.set_hexpand(true); name_label.set_ellipsize(pango::EllipsizeMode::End);
        let badge = gtk::Label::new(Some(if archived { "已归档" } else { "进行中" }));
        badge.add_css_class("project-badge");
        if archived { badge.add_css_class("badge-archived"); }
        badge.set_valign(gtk::Align::Center);
        title_row.append(&name_label); title_row.append(&badge);
        body.append(&title_row);
        let created = project.created_at.as_deref().map(|stamp| stamp.get(..10).unwrap_or(stamp)).unwrap_or("—");
        let meta = gtk::Label::new(Some(&format!("{} 个抽卡目的 · 创建于 {}", project.purpose_count, created)));
        meta.add_css_class("project-card-meta"); meta.set_halign(gtk::Align::Start);
        if archived { meta.add_css_class("dim-label"); }
        body.append(&meta);
        if let Some(desc) = project.description.as_deref() {
            if !desc.trim().is_empty() {
                let desc_label = gtk::Label::new(Some(desc));
                desc_label.add_css_class("project-card-meta"); desc_label.set_halign(gtk::Align::Start);
                desc_label.set_wrap(true); desc_label.set_ellipsize(pango::EllipsizeMode::End);
                body.append(&desc_label);
            }
        }
        card.set_child(Some(&body));
        if previous.as_deref() == Some(project.id.as_str()) && still_there { card.set_active(true); }
        let id = project.id.clone();
        let name = project.name.clone();
        card.connect_toggled({ let ui = ui.clone(); move |button| {
            if button.is_active() {
                // 点选项目卡 = 选定当前创作工程（与抽卡页上下文行同源），并展开其工作区。
                *ui.project_page_selected.borrow_mut() = Some(id.clone());
                *ui.active_project.borrow_mut() = Some((id.clone(), name.clone()));
                sync_active_purpose_to_project(&ui);
                refresh_project_context(&ui);
                sync_project_archive_button(&ui);
                refresh_project_workspace(&ui);
                ui.project_page_status.set_text(&format!("已选中项目「{}」；重命名与归档/恢复将作用于该项目。", name));
            }
        }});
        ui.projects_list.append(&card);
    }
    if projects.is_empty() {
        let hint = gtk::Label::new(Some("暂无项目：请到左侧「设置」页 → 新建工程创建首个创作工程，再在项目工作区为它定义抽卡目的。"));
        hint.add_css_class("dim-label"); hint.set_wrap(true);
        ui.projects_list.append(&hint);
    }
    sync_project_archive_button(ui);
    refresh_project_workspace(ui);
}

/// 工作区随选中项目卡展开/隐藏（P1）：选中卡即工作区对象；归档工程冻结工作区抽卡与建目入口。
fn sync_project_workspace(ui: &Ui) {
    let selected = ui.project_page_selected.borrow().clone();
    let project = selected.as_deref()
        .and_then(|id| ui.projects_cache.borrow().iter().find(|project| project.id == id).cloned());
    match project {
        Some(project) => {
            ui.project_ws_title.set_text(&format!("工作区 · {}", project.name));
            let archived = project.status == "ARCHIVED";
            ui.project_ws_draw.set_sensitive(!archived);
            ui.project_ws_draw.set_tooltip_text(Some(if archived {
                "已归档项目冻结抽卡：请先恢复项目"
            } else {
                "设为当前项目并直接抽一次卡"
            }));
            ui.project_ws_revealer.set_reveal_child(true);
        }
        None => ui.project_ws_revealer.set_reveal_child(false),
    }
}

/// 选中项目变更后整体刷新工作区：标题/入口态 + 名下目的 chips（卡片重建、装载后调用）。
fn refresh_project_workspace(ui: &Rc<Ui>) {
    sync_project_workspace(ui);
    render_workspace_purposes(ui);
}

/// 工作区目的渲染（P1 容器视图，验收③）：每行 = 选用 chip + 编辑 / 停用启用 / 删除（两步确认）；
/// 停用目的不可选用；归档工程冻结名下目的的全部管理操作；列表重建即解除删除确认态。
fn render_workspace_purposes(ui: &Rc<Ui>) {
    while let Some(child) = ui.workspace_purposes.first_child() { ui.workspace_purposes.remove(&child); }
    ui.workspace_scenes.borrow_mut().clear();
    disarm_purpose_delete(ui);
    let selected = ui.project_page_selected.borrow().clone();
    let purposes = ui.purposes_cache.borrow().clone();
    let project_archived = selected.as_deref()
        .and_then(|id| ui.projects_cache.borrow().iter().find(|project| project.id == id)
            .map(|project| project.status == "ARCHIVED"))
        .unwrap_or(false);
    let owned: Vec<&muse_core::Purpose> = match selected {
        Some(id) => purposes.iter().filter(|purpose| purpose.project_id.as_deref() == Some(id.as_str())).collect(),
        None => Vec::new(),
    };
    let mut sorted = owned;
    sorted.sort_by(|a, b| a.name.cmp(&b.name));
    if sorted.is_empty() {
        let hint = gtk::Label::new(Some("该项目下暂无抽卡目的：在工作区右键「✚ 新建抽卡目的…」为它勾选词条组合。"));
        hint.add_css_class("dim-label"); hint.set_wrap(true);
        ui.workspace_purposes.append(&hint);
        return;
    }
    let mut group: Option<gtk::ToggleButton> = None;
    for purpose in sorted {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let disabled = !purpose.enabled;
        let chip_label = if disabled { format!("{}（已停用）", purpose.name) } else { purpose.name.clone() };
        let button = gtk::ToggleButton::with_label(&chip_label);
        button.add_css_class("chip"); button.set_hexpand(true);
        let chip_tip = if disabled {
            "停用目的不参与抽卡：点「启用」恢复后可选用".to_string()
        } else {
            format!("{} 个词条组合；点击选用该目的并回抽卡页", purpose.term_ids.len())
        };
        button.set_tooltip_text(Some(&chip_tip));
        if disabled { button.set_sensitive(false); }
        if let Some(first) = group.as_ref() { button.set_group(Some(first)); } else { group = Some(button.clone()); }
        if !disabled && ui.active_purpose_id.borrow().as_deref() == Some(purpose.id.as_str()) { button.set_active(true); }
        let pid = purpose.id.clone(); let name = purpose.name.clone();
        button.connect_toggled({
            let ui = ui.clone();
            move |toggled| {
                if toggled.is_active() {
                    *ui.active_purpose_id.borrow_mut() = Some(pid.clone());
                    load_purposes(&ui); // 同步抽卡页 chips 选中态
                    show_page(&ui, "draw");
                    ui.status.set_text(&format!("已选用项目内目的「{}」：在抽卡页点「随机抽卡」开始。", name));
                }
            }
        });
        ui.workspace_scenes.borrow_mut().push(button.clone());
        row.append(&button);
        // 行内管理操作：编辑（表单回填全量）/ 停用启用（PUT 保原配置）/ 删除（两步确认）。
        let edit_btn = gtk::Button::with_label("编辑");
        edit_btn.add_css_class("tool-btn");
        let status_btn = gtk::Button::with_label(if disabled { "启用" } else { "停用" });
        status_btn.add_css_class("tool-btn");
        let delete_btn = gtk::Button::with_label("删除");
        delete_btn.add_css_class("tool-btn");
        if project_archived {
            for (widget, tip) in [(&edit_btn, "已归档项目冻结名下目的：请先恢复项目"),
                                  (&status_btn, "已归档项目冻结名下目的：请先恢复项目"),
                                  (&delete_btn, "已归档项目冻结名下目的：请先恢复项目")] {
                widget.set_sensitive(false);
                widget.set_tooltip_text(Some(tip));
            }
        } else {
            edit_btn.set_tooltip_text(Some("回填该目的的名称与词条勾选态，全量修改（保存后整体替换）"));
            status_btn.set_tooltip_text(Some(if disabled { "启用后恢复参与抽卡" } else { "停用后退出抽卡选择与偏好挂靠" }));
            delete_btn.set_tooltip_text(Some("删除该目的及其词条组合配置：首次点击进入确认态，再次点击执行"));
            let purpose_id = purpose.id.clone();
            edit_btn.connect_clicked({ let ui = ui.clone(); move |_| {
                if let Some(target) = ui.purposes_cache.borrow().iter().find(|p| p.id == purpose_id).cloned() {
                    open_purpose_form_edit(&ui, &target);
                }
            }});
            let purpose_id = purpose.id.clone();
            let enabled = purpose.enabled;
            status_btn.connect_clicked({ let ui = ui.clone(); move |_| toggle_purpose_enabled(&ui, purpose_id.clone(), enabled) });
            let purpose_id = purpose.id.clone();
            let purpose_name = purpose.name.clone();
            let armed_button = delete_btn.clone();
            delete_btn.connect_clicked({ let ui = ui.clone(); move |_| {
                delete_purpose_from_workspace(&ui, purpose_id.clone(), purpose_name.clone(), &armed_button);
            }});
        }
        row.append(&edit_btn); row.append(&status_btn); row.append(&delete_btn);
        ui.workspace_purposes.append(&row);
    }
}

/// 解除工作区目的删除确认态：复位按钮文案并清空登记（编辑/停用操作与列表重建都会调用）。
fn disarm_purpose_delete(ui: &Rc<Ui>) {
    if let Some((_, button)) = ui.purpose_delete_armed.borrow_mut().take() { button.set_label("删除"); }
}

/// 打开新建模式目的表单：清空名称、清编辑态、词条列表不带预选，文案回到新建态。
fn open_purpose_form_create(ui: &Rc<Ui>) {
    *ui.purpose_editing.borrow_mut() = None;
    ui.purpose_name.set_text("");
    load_purpose_terms(ui, None);
    ui.purpose_save_btn.set_label("保存目的");
    ui.purpose_status.set_text("勾选至少一个词条后保存；重复勾选不会生效。");
    ui.purpose_revealer.set_reveal_child(true);
}

/// 打开编辑模式目的表单（验收③）：回填名称与词条勾选态（含已不在启用池的停用词条，
/// 保证 PUT 全量更新不丢配置），保存文案切「保存修改」。
fn open_purpose_form_edit(ui: &Rc<Ui>, purpose: &muse_core::Purpose) {
    disarm_purpose_delete(ui);
    *ui.purpose_editing.borrow_mut() = Some(purpose.id.clone());
    ui.purpose_name.set_text(&purpose.name);
    load_purpose_terms(ui, Some(purpose.term_ids.clone()));
    ui.purpose_save_btn.set_label("保存修改");
    ui.purpose_status.set_text("编辑为全量更新：保存后名称与词条组合整体替换为当前表单内容。");
    ui.purpose_revealer.set_reveal_child(true);
}

/// 收起目的表单并复位编辑态：保存按钮回到「保存目的」，下次展开即新建模式。
fn close_purpose_form(ui: &Rc<Ui>) {
    ui.purpose_revealer.set_reveal_child(false);
    *ui.purpose_editing.borrow_mut() = None;
    ui.purpose_save_btn.set_label("保存目的");
}

/// 工作区目的停用/启用（验收③）：PUT 全量保原名称/词条组合，仅翻转 enabled；
/// 停用选中目的时同步清空抽卡页选中态（停用目的不可抽卡）。
fn toggle_purpose_enabled(ui: &Rc<Ui>, id: String, enable: bool) {
    disarm_purpose_delete(ui);
    let Some(purpose) = ui.purposes_cache.borrow().iter().find(|purpose| purpose.id == id).cloned() else {
        ui.purpose_status.set_text("目的已不存在，请刷新后重试。");
        return;
    };
    let client = match client(ui) { Ok(value) => value, Err(error) => { ui.purpose_status.set_text(&error); return; } };
    let input = muse_core::PurposeInput {
        project_id: purpose.project_id.clone().unwrap_or_default(),
        name: purpose.name.clone(),
        description: purpose.description.clone(),
        enabled: enable,
        material_ids: purpose.term_ids.clone(),
    };
    ui.purpose_status.set_text(if enable { "正在启用目的…" } else { "正在停用目的…" });
    run_bg(move || client.update_purpose(&id, &input), {
        let ui = ui.clone();
        move |result: Result<muse_core::Purpose, _>| match result {
            Ok(updated) => {
                let action = if updated.enabled { "启用" } else { "停用" };
                if !updated.enabled && ui.active_purpose_id.borrow().as_deref() == Some(updated.id.as_str()) {
                    *ui.active_purpose_id.borrow_mut() = None;
                }
                ui.purpose_status.set_text(&format!("目的「{}」已{}。", updated.name, action));
                ui.project_page_status.set_text(&format!("抽卡目的「{}」已{}。", updated.name, action));
                append_log(&ui, LogLevel::Success, &format!("抽卡目的「{}」已{}", updated.name, action));
                load_purposes(&ui);
                if ui.projects_built.get() { load_projects_page(&ui); }
            }
            Err(error) => {
                ui.purpose_status.set_text(&format!("{}失败：{error}", if enable { "启用" } else { "停用" }));
                append_log(&ui, LogLevel::Error, &format!("抽卡目的停用/启用失败：{error}"));
            }
        }
    });
}

/// 工作区目的删除（验收③，两步确认）：首次点击进入确认态并警示，再次点击执行；
/// 切换编辑/停用操作或列表重建自动解除确认态。删除选中目的时同步清空抽卡页选中态与编辑态。
fn delete_purpose_from_workspace(ui: &Rc<Ui>, id: String, name: String, button: &gtk::Button) {
    let mut armed = ui.purpose_delete_armed.borrow_mut();
    if let Some((_, previous)) = armed.as_ref() { previous.set_label("删除"); }
    if armed.as_ref().map(|(armed_id, _)| armed_id == &id).unwrap_or(false) {
        *armed = None;
        drop(armed);
        let client = match client(ui) { Ok(value) => value, Err(error) => { ui.purpose_status.set_text(&error); return; } };
        let deleted_id = id.clone();
        let armed_button = button.clone();
        ui.purpose_status.set_text(&format!("正在删除目的「{name}」…"));
        run_bg(move || client.delete_purpose(&id), {
            let ui = ui.clone();
            move |result: Result<muse_core::DeleteResponse, _>| match result {
                Ok(_) => {
                    // 被删目的是当前选中目的 / 编辑目标时，同步清空对应语境。
                    if ui.active_purpose_id.borrow().as_deref() == Some(deleted_id.as_str()) {
                        *ui.active_purpose_id.borrow_mut() = None;
                    }
                    if ui.purpose_editing.borrow().as_deref() == Some(deleted_id.as_str()) {
                        close_purpose_form(&ui);
                    }
                    ui.purpose_status.set_text(&format!("目的「{name}」已删除。"));
                    ui.project_page_status.set_text(&format!("抽卡目的「{name}」已删除。"));
                    append_log(&ui, LogLevel::Success, &format!("抽卡目的「{name}」已删除"));
                    load_purposes(&ui);
                    if ui.projects_built.get() { load_projects_page(&ui); }
                }
                Err(error) => {
                    *ui.purpose_delete_armed.borrow_mut() = None;
                    armed_button.set_label("删除");
                    ui.purpose_status.set_text(&format!("删除失败：{error}"));
                    append_log(&ui, LogLevel::Error, &format!("抽卡目的删除失败：{error}"));
                }
            }
        });
        return;
    }
    *armed = Some((id, button.clone()));
    drop(armed);
    button.set_label("确认删除");
    ui.purpose_status.set_text(&format!("将删除目的「{name}」及其词条组合配置；再次点击「确认删除」执行。"));
}

/// 归档/恢复按钮随选中项目状态切换文案：无选中则置灰提示先选卡。
fn sync_project_archive_button(ui: &Ui) {
    let selected = ui.project_page_selected.borrow().clone();
    let project = selected.as_deref()
        .and_then(|id| ui.projects_cache.borrow().iter().find(|project| project.id == id).cloned());
    match project {
        Some(project) => {
            ui.project_page_archive.set_sensitive(true);
            ui.project_page_archive.set_label(if project.status == "ARCHIVED" { "恢复项目（解冻名下目的）" } else { "归档项目（冻结名下目的）" });
        }
        None => {
            ui.project_page_archive.set_sensitive(false);
            ui.project_page_archive.set_label("归档/恢复（先点选下方项目卡）");
        }
    }
}

/// 项目页新建项目：成功后同步刷新项目页、项目工作区目的列表与抽卡页目的 chips。
fn create_project_page(ui: &Rc<Ui>) {
    let name = ui.project_page_name.text().trim().to_string();
    if name.is_empty() { ui.settings_status.set_text("项目名称不能为空。"); return; }
    let client = match client(ui) { Ok(value) => value, Err(error) => { ui.settings_status.set_text(&error); return; } };
    let input = muse_core::ProjectInput { name: name.clone(), description: None };
    run_bg(move || client.create_project(&input), {
        let ui = ui.clone();
        move |result: Result<muse_core::Project, _>| match result {
            Ok(project) => {
                ui.project_page_name.set_text("");
                ui.settings_status.set_text(&format!("项目「{}」已创建并设为当前工程；在项目工作区右键「✚ 新建抽卡目的…」为它配置词条组合。", project.name));
                append_log(&ui, LogLevel::Success, &format!("项目「{}」已创建", project.name));
                // 新建工程即切换为当前项目（抽卡一级语境），抽卡页上下文行与目的 chips 随之联动。
                *ui.project_pending_select.borrow_mut() = Some(project.id.clone());
                load_projects_page(&ui);
                load_projects(&ui);
                load_purposes(&ui);
            }
            Err(error) => {
                ui.settings_status.set_text(&format!("项目创建失败：{error}"));
                append_log(&ui, LogLevel::Error, &format!("项目创建失败：{error}"));
            }
        }
    });
}

/// 项目页重命名：作用于选中的项目卡；PUT 全量更新需携带原 description，避免清空。
fn rename_project_page(ui: &Rc<Ui>) {
    let id = ui.project_page_selected.borrow().clone();
    let Some(id) = id else { ui.project_page_status.set_text("请先点选一个项目卡。"); return; };
    let name = ui.project_rename_name.text().trim().to_string();
    if name.is_empty() { ui.project_page_status.set_text("新名称不能为空。"); return; }
    let description = ui.projects_cache.borrow().iter().find(|project| project.id == id)
        .and_then(|project| project.description.clone());
    let client = match client(ui) { Ok(value) => value, Err(error) => { ui.project_page_status.set_text(&error); return; } };
    let input = muse_core::ProjectInput { name, description };
    run_bg(move || client.update_project(&id, &input), {
        let ui = ui.clone();
        move |result: Result<muse_core::Project, _>| match result {
            Ok(project) => {
                ui.project_rename_name.set_text("");
                ui.project_page_status.set_text(&format!("项目已重命名为「{}」。", project.name));
                append_log(&ui, LogLevel::Success, &format!("项目已重命名为「{}」", project.name));
                load_projects_page(&ui);
                load_projects(&ui);
                load_purposes(&ui);
            }
            Err(error) => {
                ui.project_page_status.set_text(&format!("重命名失败：{error}"));
                append_log(&ui, LogLevel::Error, &format!("项目重命名失败：{error}"));
            }
        }
    });
}

/// 项目页归档/恢复：作用于选中的项目卡；归档后名下目的冻结不可抽卡，恢复即解冻。
/// D6 归档即冻结语境（验收④）：归档的正是当前抽卡工程时，强制退出抽卡语境——当前项目与
/// 选中目的一并清空，上下文行/chips 随 load_projects 重载联动（语境延续与自动选择分支已排除
/// ARCHIVED，不会回落到已归档工程）；工作区表单与删除确认态一并复位。
fn toggle_project_status_page(ui: &Rc<Ui>) {
    let id = ui.project_page_selected.borrow().clone();
    let Some(id) = id else { ui.project_page_status.set_text("请先点选一个项目卡。"); return; };
    let is_archived = ui.projects_cache.borrow().iter().find(|project| project.id == id)
        .map(|project| project.status == "ARCHIVED").unwrap_or(false);
    let client = match client(ui) { Ok(value) => value, Err(error) => { ui.project_page_status.set_text(&error); return; } };
    run_bg(move || if is_archived { client.restore_project(&id) } else { client.archive_project(&id) }, {
        let ui = ui.clone();
        move |result: Result<muse_core::Project, _>| match result {
            Ok(project) => {
                let archived = project.status == "ARCHIVED";
                let action = if archived { "归档" } else { "恢复" };
                if archived {
                    let was_active = ui.active_project.borrow().as_ref()
                        .map(|(active_id, _)| active_id == &project.id).unwrap_or(false);
                    if was_active {
                        *ui.active_project.borrow_mut() = None;
                        *ui.active_purpose_id.borrow_mut() = None;
                        ui.status.set_text(&format!("当前项目「{}」已归档：抽卡语境已退出；请选择其他项目或恢复该项目后再抽卡。", project.name));
                    }
                    // 归档工程名下目的冻结：编辑表单与删除确认态复位，避免在冻结语境里继续操作。
                    close_purpose_form(&ui);
                    disarm_purpose_delete(&ui);
                }
                ui.project_page_status.set_text(&format!("项目「{}」已{}；名下目的同步{}。", project.name, action,
                    if archived { "冻结" } else { "解冻" }));
                append_log(&ui, LogLevel::Success, &format!("项目「{}」已{}", project.name, action));
                load_projects_page(&ui);
                load_projects(&ui);
                load_purposes(&ui);
            }
            Err(error) => {
                ui.project_page_status.set_text(&format!("项目操作失败：{error}"));
                append_log(&ui, LogLevel::Error, &format!("项目归档/恢复失败：{error}"));
            }
        }
    });
}

// ===== 组合一级页（V13/P4）：组合是多槽位抽卡配方；CRUD + 组合抽卡入口 + 按槽分区渲染 =====

/// 构建组合页骨架：管理操作卡（新建表单开关 / 选中组合操作）+ 新建·编辑共用表单 + 组合卡列表。
fn build_combos_page(ui: &Rc<Ui>) {
    // 页头（0.4.0 视觉重构）：标题/说明独立成行，刷新收进页头右侧，操作区只保留结构清晰的按钮分组。
    let page = gtk::Box::new(gtk::Orientation::Vertical, 8);
    let header = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    header.add_css_class("projects-header");
    let head_text = gtk::Box::new(gtk::Orientation::Vertical, 2);
    let title = gtk::Label::new(Some("🧩 组合"));
    title.add_css_class("projects-header-title"); title.set_halign(gtk::Align::Start);
    let sub = gtk::Label::new(Some("组合 = 多槽位抽卡配方：每个槽位按分类池或指定词条取候选，一次抽出一组；停用组合不可抽卡"));
    sub.add_css_class("projects-header-sub"); sub.set_halign(gtk::Align::Start);
    sub.set_wrap(true); sub.set_hexpand(true);
    head_text.append(&title); head_text.append(&sub);
    let refresh_btn = gtk::Button::with_label("↻ 刷新");
    refresh_btn.add_css_class("tool-btn");
    header.append(&head_text); header.append(&refresh_btn);
    page.append(&header);

    let actions = gtk::Box::new(gtk::Orientation::Vertical, 8);
    // 状态行：新建入口已唯一化到列表区右键菜单（§58），行内只保留状态回执。
    let create_row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    ui.combo_page_status.add_css_class("dim-label");
    ui.combo_page_status.set_halign(gtk::Align::End);
    ui.combo_page_status.set_wrap(true); ui.combo_page_status.set_hexpand(true);
    create_row.append(&ui.combo_page_status);
    actions.append(&create_row);
    // 选中组合操作卡：主操作（抽卡入口）独占一行，次要操作（编辑/停用/删除）收拢为第二行——
    // 把「使用组合」与「维护组合」分层，消除多按钮横向堆积。
    let selected_card = gtk::Box::new(gtk::Orientation::Vertical, 8);
    selected_card.add_css_class("step-card");
    let selected_head = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    selected_head.add_css_class("step-head");
    let selected_badge = gtk::Label::new(Some("✓"));
    selected_badge.add_css_class("step-badge");
    let selected_title = gtk::Label::new(Some("选中组合"));
    selected_title.add_css_class("step-title");
    let selected_hint = gtk::Label::new(Some("先在下方列表点选一个组合卡"));
    selected_hint.add_css_class("step-hint"); selected_hint.set_hexpand(true);
    selected_hint.set_halign(gtk::Align::End);
    selected_head.append(&selected_badge); selected_head.append(&selected_title); selected_head.append(&selected_hint);
    selected_card.append(&selected_head);
    ui.combo_btn_draw.add_css_class("btn-primary");
    ui.combo_btn_draw.set_hexpand(true);
    ui.combo_btn_draw.set_tooltip_text(Some("激活组合抽卡通道并抽一次：count 固定 1，分类/目的暂不参与"));
    selected_card.append(&ui.combo_btn_draw);
    let selected_row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    ui.combo_btn_edit.add_css_class("btn-soft");
    ui.combo_btn_status.add_css_class("btn-soft");
    ui.combo_btn_delete.add_css_class("btn-soft");
    ui.combo_btn_edit.set_tooltip_text(Some("回填选中组合的槽位配方进行全量修改（保存后整套替换）"));
    ui.combo_btn_status.set_tooltip_text(Some("停用组合不可抽卡；启用后恢复"));
    ui.combo_btn_delete.set_tooltip_text(Some("删除选中组合：首次点击进入确认态，再次点击执行删除"));
    selected_row.append(&ui.combo_btn_edit); selected_row.append(&ui.combo_btn_status); selected_row.append(&ui.combo_btn_delete);
    selected_card.append(&selected_row);
    actions.append(&selected_card);
    page.append(&actions);

    // 新建 / 编辑共用表单：名称 + 说明 + 槽位动态行 + 保存；槽位顺序即 slot_index（0 起）。
    let form = gtk::Box::new(gtk::Orientation::Vertical, 8);
    form.add_css_class("panel-card");
    let form_title = gtk::Label::new(Some("新建组合"));
    form_title.add_css_class("config-label"); form_title.set_halign(gtk::Align::Start);
    form_title.set_widget_name("combo-form-title");
    form.append(&form_title);
    let name_row = labeled("组合名称", &ui.combo_name);
    ui.combo_name.set_placeholder_text(Some("组合名称，如「秘境探宝小队」"));
    name_row.set_spacing(8); form.append(&name_row);
    let desc_row = labeled("组合说明（可选）", &ui.combo_desc);
    ui.combo_desc.set_placeholder_text(Some("这个组合用来抽什么"));
    desc_row.set_spacing(8); form.append(&desc_row);
    let slots_head = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let slots_label = gtk::Label::new(Some("槽位（行序即抽取顺序；每槽独立取候选、互不重复）"));
    slots_label.add_css_class("config-label"); slots_label.set_halign(gtk::Align::Start);
    slots_label.set_hexpand(true); slots_label.set_wrap(true);
    let add_slot = gtk::Button::with_label("＋ 添加槽位");
    add_slot.add_css_class("tool-btn");
    slots_head.append(&slots_label); slots_head.append(&add_slot);
    form.append(&slots_head);
    let slots_scroll = gtk::ScrolledWindow::new();
    slots_scroll.set_child(Some(&ui.combo_slot_rows));
    slots_scroll.set_min_content_height(150);
    slots_scroll.set_max_content_height(320);
    slots_scroll.set_vscrollbar_policy(gtk::PolicyType::Automatic);
    form.append(&slots_scroll);
    ui.combo_form_save.add_css_class("btn-primary");
    form.append(&ui.combo_form_save);
    ui.combo_form.set_transition_type(gtk::RevealerTransitionType::SlideDown);
    ui.combo_form.set_reveal_child(false);
    ui.combo_form.set_child(Some(&form));
    page.append(&ui.combo_form);

    let scroll = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vscrollbar_policy(gtk::PolicyType::Automatic)
        .hexpand(true).vexpand(true).child(&ui.combos_list).build();
    page.append(&scroll);
    ui.combos_slot.append(&page);

    // 新建入口唯一化（§58）：组合列表区右键「✚ 新建组合…」打开新建表单，不在标题区放常驻按钮。
    attach_context_menu(&ui.combos_list, vec![("✚ 新建组合…", Rc::new({
        let ui = ui.clone();
        move || open_combo_form_create(&ui)
    }))]);
    refresh_btn.connect_clicked({ let ui = ui.clone(); move |_| load_combos_page(&ui) });
    add_slot.connect_clicked({ let ui = ui.clone(); move |_| append_combo_slot_row(&ui, None) });
    ui.combo_form_save.connect_clicked({ let ui = ui.clone(); move |_| save_combo_form(&ui) });
    ui.combo_btn_draw.connect_clicked({ let ui = ui.clone(); move |_| combo_draw_entry(&ui) });
    ui.combo_btn_edit.connect_clicked({ let ui = ui.clone(); move |_| open_combo_form_edit(&ui) });
    ui.combo_btn_status.connect_clicked({ let ui = ui.clone(); move |_| toggle_combo_status_page(&ui) });
    ui.combo_btn_delete.connect_clicked({ let ui = ui.clone(); move |_| delete_combo_page(&ui) });
}

/// 打开新建表单：清空名称/说明、重建槽位行（预置一个分类池空槽）、标题与保存文案回到新建态。
fn open_combo_form_create(ui: &Rc<Ui>) {
    *ui.combo_editing.borrow_mut() = None;
    ui.combo_name.set_text(""); ui.combo_desc.set_text("");
    rebuild_combo_form_rows(ui, None);
    set_combo_form_title(ui, "新建组合");
    ui.combo_form_save.set_label("保存组合");
    ui.combo_form.set_reveal_child(true);
    ui.combo_page_status.set_text("填写组合名称与至少一个槽位后保存；槽位顺序即抽取顺序。");
}

/// 打开编辑表单：以选中组合当前定义全量回填（PUT 为全量更新，必须带原槽位全套）。
fn open_combo_form_edit(ui: &Rc<Ui>) {
    let Some(combo) = selected_combo(ui) else {
        ui.combo_page_status.set_text("请先点选一个组合卡，再编辑。");
        return;
    };
    if combo.status == "DISABLED" {
        ui.combo_page_status.set_text("停用组合不可编辑：请先启用。");
        return;
    }
    *ui.combo_editing.borrow_mut() = Some(combo.id.clone());
    ui.combo_name.set_text(&combo.name);
    ui.combo_desc.set_text(combo.description.as_deref().unwrap_or(""));
    let slots: Vec<ComboSlotInput> = combo.slots.iter().map(|slot| ComboSlotInput {
        name: slot.name.clone(),
        category_id: slot.category_id.clone(),
        tag_filter: slot.tag_filter.clone(),
        entry_ids: slot.entry_ids.clone(),
        count: slot.count.max(1),
    }).collect();
    rebuild_combo_form_rows(ui, Some(slots));
    set_combo_form_title(ui, &format!("编辑组合「{}」", combo.name));
    ui.combo_form_save.set_label("保存修改");
    ui.combo_form.set_reveal_child(true);
    ui.combo_page_status.set_text("编辑为全量更新：保存后槽位整套替换为当前表单内容。");
}

fn close_combo_form(ui: &Rc<Ui>) {
    ui.combo_form.set_reveal_child(false);
    *ui.combo_editing.borrow_mut() = None;
}

fn set_combo_form_title(ui: &Ui, text: &str) {
    // 标题 Label 由 build 时放入表单首行，按 widget 名在表单容器子级中定位。
    let Some(container) = ui.combo_form.first_child() else { return };
    let mut child = container.first_child();
    while let Some(widget) = child {
        if widget.widget_name().as_str() == "combo-form-title" {
            if let Ok(label) = widget.downcast::<gtk::Label>() { label.set_text(text); }
            return;
        }
        child = widget.next_sibling();
    }
}

/// 重建槽位行容器：清空旧行与句柄，按分类目录刷新下拉模型，再逐槽装填（None = 一个空分类池槽）。
fn rebuild_combo_form_rows(ui: &Rc<Ui>, slots: Option<Vec<ComboSlotInput>>) {
    while let Some(child) = ui.combo_slot_rows.first_child() { ui.combo_slot_rows.remove(&child); }
    ui.combo_slot_handles.borrow_mut().clear();
    let ids: Vec<String> = ui.catalog.borrow().iter().map(|category| category.id.clone()).collect();
    *ui.combo_form_categories.borrow_mut() = ids;
    match slots {
        Some(slots) => {
            if slots.is_empty() { append_combo_slot_row(ui, None); }
            for slot in slots { append_combo_slot_row(ui, Some(slot)); }
        }
        None => append_combo_slot_row(ui, None),
    }
}

/// 追加一个槽位行：槽名 / 来源（分类池 | 指定词条）/ 分类下拉或词条 ID / 张数 / 标签含排 / 移除；
/// 行数受服务端 combo.slots.max 约束（添加入口处即挡，保存时复核）。
fn append_combo_slot_row(ui: &Rc<Ui>, prefill: Option<ComboSlotInput>) {
    let limits = *ui.limits.borrow();
    if ui.combo_slot_handles.borrow().len() as u32 >= limits.combo_slots_max {
        ui.combo_page_status.set_text(&format!("槽位数量已达服务端上限 {} 个（combo.slots.max）。", limits.combo_slots_max));
        return;
    }
    let row = gtk::Box::new(gtk::Orientation::Vertical, 4);
    row.add_css_class("panel-card");
    let line1 = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let name = gtk::Entry::new();
    name.set_placeholder_text(Some("槽位名称，如「探宝者」"));
    name.set_hexpand(true);
    let source = gtk::DropDown::from_strings(&["分类池", "指定词条"]);
    source.set_tooltip_text(Some("分类池 = 该分类全部启用词条；指定词条 = 显式词条 ID 列表"));
    let categories = ui.combo_form_categories.borrow().clone();
    let category_labels: Vec<String> = ui.catalog.borrow().iter()
        .map(|category| format!("{} {}", category.icon, category.label)).collect();
    let refs = category_labels.iter().map(String::as_str).collect::<Vec<_>>();
    let category = gtk::DropDown::new(None::<gtk::StringList>, None::<gtk::Expression>);
    category.set_model(Some(&gtk::StringList::new(&refs)));
    category.set_hexpand(true);
    let entries = gtk::Entry::new();
    entries.set_placeholder_text(Some("词条 ID，逗号分隔（词条管理页可复制）"));
    entries.set_hexpand(true);
    let count = gtk::SpinButton::with_range(1.0, limits.combo_slot_count_max as f64, 1.0);
    count.set_value(1.0);
    count.set_tooltip_text(Some(&format!("本槽抽取张数（上限 combo.slot.count.max = {}）", limits.combo_slot_count_max)));
    let remove = gtk::Button::with_label("✕");
    remove.add_css_class("tool-btn");
    remove.set_tooltip_text(Some("移除本槽位"));
    line1.append(&name); line1.append(&source); line1.append(&category); line1.append(&entries); line1.append(&count); line1.append(&remove);
    let line2 = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let include = gtk::Entry::new();
    include.set_placeholder_text(Some("命中标签（含），逗号分隔，可空"));
    include.set_hexpand(true);
    let exclude = gtk::Entry::new();
    exclude.set_placeholder_text(Some("排除标签（排），逗号分隔，可空"));
    exclude.set_hexpand(true);
    line2.append(&include); line2.append(&exclude);
    row.append(&line1); row.append(&line2);
    category.set_widget_name("slot-category");
    entries.set_widget_name("slot-entries");
    ui.combo_slot_rows.append(&row);
    ui.combo_slot_handles.borrow_mut().push(ComboSlotRow {
        row: row.clone(), name, source: source.clone(), category: category.clone(), entries, count, include, exclude,
    });
    // 来源切换：分类池显分类下拉、指定词条显 ID 输入（互斥显示，两者不可能同时为空）。
    let row_for_source = row.clone();
    source.connect_selected_notify(move |dropdown| {
        sync_slot_source_visibility(&row_for_source, dropdown.selected() == 1);
    });
    remove.connect_clicked({
        let ui = ui.clone();
        let row = row.clone();
        move |_| {
            ui.combo_slot_rows.remove(&row);
            ui.combo_slot_handles.borrow_mut().retain(|handle| handle.row != row);
        }
    });
    // 预填充：名称 / 来源 / 位置 / 张数 / 标签。
    match prefill {
        Some(slot) => {
            if let Some(handle) = ui.combo_slot_handles.borrow().last() {
                handle.name.set_text(&slot.name);
                let entries_mode = !slot.entry_ids.is_empty();
                handle.source.set_selected(if entries_mode { 1 } else { 0 });
                if !entries_mode {
                    if let Some(category_id) = slot.category_id.as_deref() {
                        if let Some(position) = categories.iter().position(|id| id == category_id) {
                            handle.category.set_selected(position as u32);
                        }
                    }
                } else {
                    handle.entries.set_text(&slot.entry_ids.join(", "));
                }
                handle.count.set_value(slot.count.max(1) as f64);
                if let Some(rule) = &slot.tag_filter {
                    handle.include.set_text(&rule.include.join(", "));
                    handle.exclude.set_text(&rule.exclude.join(", "));
                }
            }
        }
        None => { source.set_selected(0); }
    }
    sync_slot_source_visibility(&row, source.selected() == 1);
}

/// 槽位行来源显隐：分类池 → 分类下拉可见、词条 ID 隐藏；指定词条反之。
fn sync_slot_source_visibility(row: &gtk::Box, entries_mode: bool) {
    for child in line_children(row, 0) {
        if child.widget_name().as_str() == "slot-category" { child.set_visible(!entries_mode); }
        if child.widget_name().as_str() == "slot-entries" { child.set_visible(entries_mode); }
    }
}

/// 取行的第 index 个直接子行（line1/line2）：供来源切换显隐定位。
fn line_children(row: &gtk::Box, index: usize) -> Vec<gtk::Widget> {
    let mut children = Vec::new();
    let mut child = row.first_child();
    let mut position = 0usize;
    while let Some(widget) = child {
        if position == index {
            let mut inner = widget.first_child();
            while let Some(field) = inner { children.push(field.clone()); inner = field.next_sibling(); }
            break;
        }
        position += 1;
        child = widget.next_sibling();
    }
    children
}

/// 收集槽位表单：逐行读取并做客户端预校验（服务端为最终权威）；返回 ComboSlotInput（顺序即 slot_index）。
fn collect_combo_slots(ui: &Rc<Ui>) -> Result<Vec<ComboSlotInput>, String> {
    let limits = *ui.limits.borrow();
    let categories = ui.combo_form_categories.borrow().clone();
    let handles = ui.combo_slot_handles.borrow();
    if handles.is_empty() { return Err("组合至少需要一个槽位。".to_string()); }
    let mut slots = Vec::new();
    for (index, handle) in handles.iter().enumerate() {
        let name = handle.name.text().trim().to_string();
        if name.is_empty() { return Err(format!("第 {} 个槽位名称为空。", index + 1)); }
        let count = handle.count.value() as u32;
        if count < 1 || count > limits.combo_slot_count_max {
            return Err(format!("槽位「{}」每槽张数须在 1~{} 之间。", name, limits.combo_slot_count_max));
        }
        let entries_mode = handle.source.selected() == 1;
        let category_id = if entries_mode { None } else {
            let position = handle.category.selected() as usize;
            match categories.get(position) {
                Some(id) => Some(id.clone()),
                None => return Err(format!("槽位「{}」未选择有效分类（请先连接服务加载分类目录）。", name)),
            }
        };
        let entry_ids: Vec<String> = if entries_mode {
            handle.entries.text().split([',', '，']).map(str::trim).filter(|value| !value.is_empty())
                .map(str::to_string).collect()
        } else { Vec::new() };
        if entries_mode && entry_ids.is_empty() {
            return Err(format!("槽位「{}」选择指定词条，但词条 ID 为空。", name));
        }
        let include = split_tags(handle.include.text().as_str());
        let exclude = split_tags(handle.exclude.text().as_str());
        let tag_filter = if include.is_empty() && exclude.is_empty() { None } else { Some(PreferenceTagRule { include, exclude }) };
        slots.push(ComboSlotInput { name, category_id, tag_filter, entry_ids, count: count.max(1) });
    }
    if slots.len() as u32 > limits.combo_slots_max {
        return Err(format!("槽位数量 {} 超过服务端上限 {}（combo.slots.max）。", slots.len(), limits.combo_slots_max));
    }
    Ok(slots)
}

fn split_tags(text: &str) -> Vec<String> {
    text.split([',', '，']).map(str::trim).filter(|value| !value.is_empty()).map(str::to_string).collect()
}

/// 保存组合表单：新建走 create_combo；编辑走 update_combo（PUT 全量，槽位整套替换）。
fn save_combo_form(ui: &Rc<Ui>) {
    let name = ui.combo_name.text().trim().to_string();
    if name.is_empty() { ui.combo_page_status.set_text("组合名称不能为空。"); return; }
    let limits = *ui.limits.borrow();
    if name.chars().count() as u32 > limits.combo_name_max {
        ui.combo_page_status.set_text(&format!("组合名称超出长度上限 {} 字符。", limits.combo_name_max));
        return;
    }
    let slots = match collect_combo_slots(ui) {
        Ok(slots) => slots,
        Err(error) => { ui.combo_page_status.set_text(&error); return; }
    };
    let description = { let text = ui.combo_desc.text().trim().to_string(); if text.is_empty() { None } else { Some(text) } };
    let input = ComboInput { name: name.clone(), description, slots };
    let editing = ui.combo_editing.borrow().clone();
    let client = match client(ui) { Ok(value) => value, Err(error) => { ui.combo_page_status.set_text(&error); return; } };
    match editing {
        Some(id) => {
            ui.combo_page_status.set_text("正在保存修改…");
            run_bg(move || client.update_combo(&id, &input), {
                let ui = ui.clone();
                move |result: Result<muse_core::Combo, _>| match result {
                    Ok(combo) => {
                        ui.combo_page_status.set_text(&format!("组合「{}」已更新（{} 个槽位）。", combo.name, combo.slots.len()));
                        append_log(&ui, LogLevel::Success, &format!("组合「{}」已更新（{} 个槽位）", combo.name, combo.slots.len()));
                        close_combo_form(&ui);
                        load_combos_page(&ui);
                    }
                    Err(error) => {
                        ui.combo_page_status.set_text(&format!("保存失败：{error}"));
                        append_log(&ui, LogLevel::Error, &format!("组合更新失败：{error}"));
                    }
                }
            });
        }
        None => {
            ui.combo_page_status.set_text("正在保存组合…");
            run_bg(move || client.create_combo(&input), {
                let ui = ui.clone();
                move |result: Result<muse_core::Combo, _>| match result {
                    Ok(combo) => {
                        ui.combo_page_status.set_text(&format!("组合「{}」已创建（{} 个槽位）；选中它即可抽卡。", combo.name, combo.slots.len()));
                        append_log(&ui, LogLevel::Success, &format!("组合「{}」已创建（{} 个槽位）", combo.name, combo.slots.len()));
                        close_combo_form(&ui);
                        load_combos_page(&ui);
                    }
                    Err(error) => {
                        ui.combo_page_status.set_text(&format!("保存失败：{error}"));
                        append_log(&ui, LogLevel::Error, &format!("组合创建失败：{error}"));
                    }
                }
            });
        }
    }
}

/// 组合页数据装载：拉取组合全量（含槽位明细），重建组合卡列表。
fn load_combos_page(ui: &Rc<Ui>) {
    let client = match client(ui) { Ok(value) => value, Err(error) => { ui.combo_page_status.set_text(&error); return; } };
    run_bg(move || client.combos(), {
        let ui = ui.clone();
        move |result: Result<Vec<muse_core::Combo>, _>| match result {
            Ok(combos) => {
                *ui.combos_cache.borrow_mut() = combos.clone();
                render_combo_cards(&ui, &combos);
            }
            Err(error) => ui.combo_page_status.set_text(&format!("组合加载失败：{error}")),
        }
    });
}

/// 组合卡渲染：整卡可选（同组互斥），徽标区分「已启用 / 已停用」，meta 展示槽位摘要与创建日期。
fn render_combo_cards(ui: &Ui, combos: &[muse_core::Combo]) {
    while let Some(child) = ui.combos_list.first_child() { ui.combos_list.remove(&child); }
    let mut sorted: Vec<&muse_core::Combo> = combos.iter().collect();
    sorted.sort_by(|a, b| (a.status == "DISABLED").cmp(&(b.status == "DISABLED")).then(a.name.cmp(&b.name)));
    let previous = ui.combo_page_selected.borrow().clone();
    let still_there = previous.as_deref().map(|id| sorted.iter().any(|combo| combo.id == id)).unwrap_or(false);
    if !still_there {
        *ui.combo_page_selected.borrow_mut() = None;
        ui.combo_delete_armed.set(false);
    }
    let mut group: Option<gtk::ToggleButton> = None;
    for combo_ref in sorted {
        let combo = combo_ref.clone();
        let disabled = combo.status == "DISABLED";
        let card = gtk::ToggleButton::new();
        card.add_css_class("combo-card");
        if disabled { card.add_css_class("dim-group"); }
        if let Some(first) = group.as_ref() { card.set_group(Some(first)); } else { group = Some(card.clone()); }
        let body = gtk::Box::new(gtk::Orientation::Vertical, 4);
        let title_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let name_label = gtk::Label::new(Some(&combo.name));
        name_label.add_css_class("combo-card-title"); name_label.set_halign(gtk::Align::Start);
        name_label.set_hexpand(true); name_label.set_ellipsize(pango::EllipsizeMode::End);
        let badge = gtk::Label::new(Some(if disabled { "已停用" } else { "已启用" }));
        badge.add_css_class("project-badge");
        if disabled { badge.add_css_class("badge-archived"); }
        badge.set_valign(gtk::Align::Center);
        title_row.append(&name_label); title_row.append(&badge);
        body.append(&title_row);
        let slot_summary = combo.slots.iter()
            .map(|slot| format!("{}×{}", slot.name, slot.count)).collect::<Vec<_>>().join("、");
        let created = combo.created_at.as_deref().map(|stamp| stamp.get(..10).unwrap_or(stamp)).unwrap_or("—");
        let meta = gtk::Label::new(Some(&format!("全局组合 · {} 个槽位（{}）· 创建于 {}", combo.slots.len(), slot_summary, created)));
        meta.add_css_class("combo-card-meta"); meta.set_halign(gtk::Align::Start);
        meta.set_wrap(true); meta.set_ellipsize(pango::EllipsizeMode::End);
        if disabled { meta.add_css_class("dim-label"); }
        body.append(&meta);
        if let Some(desc) = combo.description.as_deref() {
            if !desc.trim().is_empty() {
                let desc_label = gtk::Label::new(Some(desc));
                desc_label.add_css_class("combo-card-meta"); desc_label.set_halign(gtk::Align::Start);
                desc_label.set_wrap(true); desc_label.set_ellipsize(pango::EllipsizeMode::End);
                body.append(&desc_label);
            }
        }
        card.set_child(Some(&body));
        if previous.as_deref() == Some(combo.id.as_str()) && still_there { card.set_active(true); }
        card.connect_toggled({
            let ui = ui.clone(); let id = combo.id.clone();
            move |button| {
                if button.is_active() {
                    *ui.combo_page_selected.borrow_mut() = Some(id.clone());
                    ui.combo_delete_armed.set(false);
                    sync_combo_buttons(&ui);
                    ui.combo_page_status.set_text(&format!("已选中组合「{}」：可抽卡、停用/启用、编辑或删除。", combo.name));
                }
            }
        });
        ui.combos_list.append(&card);
    }
    if combos.is_empty() {
        let hint = gtk::Label::new(Some("暂无组合：在列表区右键「✚ 新建组合…」定义第一个多槽位配方，再回到灵感抽卡页按组合抽卡。"));
        hint.add_css_class("dim-label"); hint.set_wrap(true);
        ui.combos_list.append(&hint);
    }
    sync_combo_buttons(ui);
}

fn selected_combo(ui: &Ui) -> Option<muse_core::Combo> {
    let id = ui.combo_page_selected.borrow().clone()?;
    ui.combos_cache.borrow().iter().find(|combo| combo.id == id).cloned()
}

/// 选中组合的操作按钮状态：无选中置灰；停用组合禁抽卡禁编辑（工具提示说明原因）；删除键复位两步确认。
fn sync_combo_buttons(ui: &Ui) {
    let armed = ui.combo_delete_armed.get();
    match selected_combo(ui) {
        Some(combo) => {
            let disabled = combo.status == "DISABLED";
            ui.combo_btn_draw.set_sensitive(!disabled);
            ui.combo_btn_draw.set_tooltip_text(Some(if disabled {
                "停用组合不可抽卡：请先启用"
            } else {
                "激活组合抽卡通道并抽一次：count 固定 1，分类/目的暂不参与"
            }));
            ui.combo_btn_edit.set_sensitive(!disabled);
            ui.combo_btn_edit.set_tooltip_text(Some(if disabled {
                "停用组合不可编辑：请先启用"
            } else {
                "回填选中组合的槽位配方进行全量修改（保存后整套替换）"
            }));
            ui.combo_btn_status.set_sensitive(true);
            ui.combo_btn_status.set_label(if disabled { "启用组合" } else { "停用组合" });
            ui.combo_btn_delete.set_sensitive(true);
            if armed {
                ui.combo_btn_delete.set_label("再次点击确认删除");
                ui.combo_btn_delete.add_css_class("btn-danger");
            } else {
                ui.combo_btn_delete.set_label("删除组合");
                ui.combo_btn_delete.remove_css_class("btn-danger");
            }
        }
        None => {
            ui.combo_btn_draw.set_sensitive(false);
            ui.combo_btn_edit.set_sensitive(false);
            ui.combo_btn_status.set_sensitive(false);
            ui.combo_btn_delete.set_sensitive(false);
            ui.combo_btn_delete.set_label("删除组合");
            ui.combo_btn_delete.remove_css_class("btn-danger");
        }
    }
}

/// 停用 / 启用选中组合：DISABLED 组合不可抽卡（服务端 P2 引擎约束）。
fn toggle_combo_status_page(ui: &Rc<Ui>) {
    let Some(combo) = selected_combo(ui) else { ui.combo_page_status.set_text("请先点选一个组合卡。"); return; };
    let enable = combo.status == "DISABLED";
    let client = match client(ui) { Ok(value) => value, Err(error) => { ui.combo_page_status.set_text(&error); return; } };
    run_bg(move || client.set_combo_status(&combo.id, enable), {
        let ui = ui.clone();
        move |result: Result<muse_core::Combo, _>| match result {
            Ok(updated) => {
                let action = if updated.status == "DISABLED" { "停用" } else { "启用" };
                ui.combo_page_status.set_text(&format!("组合「{}」已{}。", updated.name, action));
                append_log(&ui, LogLevel::Success, &format!("组合「{}」已{}", updated.name, action));
                load_combos_page(&ui);
            }
            Err(error) => {
                ui.combo_page_status.set_text(&format!("操作失败：{error}"));
                append_log(&ui, LogLevel::Error, &format!("组合停用/启用失败：{error}"));
            }
        }
    });
}

/// 删除选中组合（两步确认：首次点击进入确认态并警示，再次点击执行；选中变更或翻页自动复位）。
fn delete_combo_page(ui: &Rc<Ui>) {
    let Some(combo) = selected_combo(ui) else { ui.combo_page_status.set_text("请先点选一个组合卡。"); return; };
    if !ui.combo_delete_armed.get() {
        ui.combo_delete_armed.set(true);
        sync_combo_buttons(ui);
        ui.combo_page_status.set_text(&format!("将删除组合「{}」及其全部 {} 个槽位定义；再次点击「确认删除」执行。", combo.name, combo.slots.len()));
        return;
    }
    let client = match client(ui) { Ok(value) => value, Err(error) => { ui.combo_page_status.set_text(&error); return; } };
    let name = combo.name.clone();
    run_bg(move || client.delete_combo(&combo.id), {
        let ui = ui.clone();
        move |result: Result<muse_core::DeleteResponse, _>| match result {
            Ok(_) => {
                ui.combo_delete_armed.set(false);
                *ui.combo_page_selected.borrow_mut() = None;
                ui.combo_page_status.set_text(&format!("组合「{}」已删除。", name));
                append_log(&ui, LogLevel::Success, &format!("组合「{}」已删除", name));
                load_combos_page(&ui);
            }
            Err(error) => {
                ui.combo_delete_armed.set(false);
                ui.combo_page_status.set_text(&format!("删除失败：{error}"));
                append_log(&ui, LogLevel::Error, &format!("组合删除失败：{error}"));
                sync_combo_buttons(&ui);
            }
        }
    });
}

/// 组合抽卡入口：激活组合通道（横幅 + 分类/目的置灰）→ 跳抽卡页 → 直接发起一次组合抽卡。
fn combo_draw_entry(ui: &Rc<Ui>) {
    let Some(combo) = selected_combo(ui) else { ui.combo_page_status.set_text("请先点选一个组合卡。"); return; };
    if combo.status == "DISABLED" { ui.combo_page_status.set_text("停用组合不可抽卡：请先启用。"); return; }
    set_combo_channel(ui, Some((combo.id.clone(), combo.name.clone())));
    show_page(ui, "draw");
    draw_cards_with_seed(ui, None, true);
}

/// 组合抽卡通道开关：通道激活时抽卡请求走 comboId（与分类/目的互斥），配置区横幅常驻；
/// None = 退出通道，恢复分类 chips 与目的 chips 交互。
pub(crate) fn set_combo_channel(ui: &Ui, channel: Option<(String, String)>) {
    match channel {
        Some((id, name)) => {
            *ui.active_combo.borrow_mut() = Some((id, name.clone()));
            ui.combo_banner_label.set_text(&format!("组合抽卡通道：{}（通道内分类与抽卡目的暂不参与，一次抽出一组）", name));
            ui.combo_banner.set_visible(true);
            for (_, button) in ui.categories.borrow().iter() { button.set_sensitive(false); }
            for chip in ui.scenes.borrow().iter() { chip.set_sensitive(false); }
            ui.status.set_text(&format!("组合抽卡通道已激活：{}；点左下方「随机抽卡」按组合抽卡，或直接退出通道。", name));
            set_bar_status(ui, &format!("组合抽卡通道：{}", name));
            append_log(ui, LogLevel::Info, &format!("组合抽卡通道已激活：{}", name));
        }
        None => {
            ui.active_combo.borrow_mut().take();
            ui.combo_banner.set_visible(false);
            for (_, button) in ui.categories.borrow().iter() { button.set_sensitive(true); }
            for chip in ui.scenes.borrow().iter() { chip.set_sensitive(true); }
            ui.status.set_text("已退出组合抽卡通道：恢复按分类与抽卡目的抽卡。");
            set_bar_status(ui, "已退出组合抽卡通道：恢复按分类与抽卡目的抽卡");
            append_log(ui, LogLevel::Info, "已退出组合抽卡通道");
        }
    }
}
/// 装载抽卡目的（P1）：拉取全量目的 → 缓存 → 按当前项目过滤渲染抽卡页 chips（项目上下文由 load_projects 维护）。
fn load_purposes(ui: &Rc<Ui>) {
    let purposes_client = match client(ui) { Ok(value) => value, Err(error) => { ui.status.set_text(&error); return; } };
    run_bg(move || purposes_client.purposes(), {
        let ui = ui.clone();
        move |result: Result<Vec<muse_core::Purpose>, _>| match result {
            Ok(purposes) => {
                *ui.purposes_cache.borrow_mut() = purposes.clone();
                render_draw_purposes(&ui);
                if ui.projects_built.get() { render_workspace_purposes(&ui); }
                // 侧栏「当前工程 · N 个目的」读 purposes_cache：load_projects/load_purposes 并行异步，
                // 若 projects 先完成，侧栏会按当时空缓存渲染 0——purposes 后到后必须回刷（§60 竞态修复）。
                render_sidebar_current_project(&ui);
            }
            Err(error) => ui.status.set_text(&format!("目的加载失败：{error}")),
        }
    });
}

/// 抽卡页「抽卡目的」子面板渲染（0.4.0 回归抽卡页）：只列当前项目（创作工程）下的目的，
/// 纵向 chips 按名称排序；标题动态标注项目范围（「抽卡目的 · {项目名}」）——目的归属哪个工程
/// 一眼可辨；无项目/无目的时分别引导（不静默放行无归属抽卡）。
/// 重建后恢复此前选中目的（重载不丢抽卡条件）。点选 chip = 设定抽卡目的（与分类勾选互斥）。
fn render_draw_purposes(ui: &Rc<Ui>) {
    while let Some(child) = ui.purpose_groups.first_child() { ui.purpose_groups.remove(&child); }
    ui.scenes.borrow_mut().clear();
    if let Some(active) = ui.active_purpose_id.borrow().clone() {
        // 重建后旧 chip 引用失效：若当前选中目的仍在列表中，稍后由渲染结果恢复。
        *ui.active_pending_id.borrow_mut() = Some(active);
    }
    let active_project = ui.active_project.borrow().clone();
    ui.purpose_section_title.set_text("抽卡目的");
    ui.purpose_section_title.set_tooltip_text(Some("右上角所选项目下的抽卡目的；点选后按该目的抽卡"));
    let purposes = ui.purposes_cache.borrow().clone();
    let owned: Vec<&muse_core::Purpose> = match &active_project {
        Some((id, _)) => purposes.iter()
            .filter(|purpose| purpose.project_id.as_deref() == Some(id.as_str())).collect(),
        None => Vec::new(),
    };
    let mut sorted = owned;
    sorted.sort_by(|a, b| a.name.cmp(&b.name));
    if sorted.is_empty() {
        // 空态按有无当前项目分别引导（0.4.0 顺序表述：先项目 → 再目的 → 抽卡）。
        let hint = gtk::Label::new(Some(if active_project.is_some() {
            "当前项目下暂无抽卡目的：到「项目工作台」为它新建抽卡目的；也可先用素材分类抽卡。"
        } else {
            "尚未选择项目：用顶栏右上角切换工程，或在「设置」页新建创作工程。"
        }));
        hint.add_css_class("dim-label"); hint.set_wrap(true);
        ui.purpose_groups.append(&hint);
    } else {
        for purpose in sorted {
            ui.purpose_groups.append(&purpose_chip(ui, purpose));
        }
        // 重建后恢复此前选中的目的（重载不丢抽卡条件）。
        if let Some(active) = ui.active_pending_id.borrow().clone() {
            if let Some(chip) = ui.scenes.borrow().iter()
                .find(|chip| chip.widget_name() == active)
                .cloned() { chip.set_active(true); }
        }
    }
    *ui.active_pending_id.borrow_mut() = None;
}

/// 单个目的 chip：选中与分类勾选互斥；恢复选中时同步 active_purpose_id。
fn purpose_chip(ui: &Rc<Ui>, purpose: &muse_core::Purpose) -> gtk::ToggleButton {
    let button = gtk::ToggleButton::with_label(&purpose.name);
    button.add_css_class("chip");
    button.set_hexpand(true);
    button.set_widget_name(&purpose.id);
    button.set_tooltip_text(Some(&format!("{} 个词条组合；点击后按该目的抽卡", purpose.term_ids.len())));
    let pid = purpose.id.clone();
    let name = purpose.name.clone();
    button.connect_toggled({
        let ui = ui.clone();
        move |toggled| {
            if toggled.is_active() {
                for other in ui.scenes.borrow().iter() {
                    if !std::ptr::eq(other.as_ptr(), toggled.as_ptr()) && other.is_active() { other.set_active(false); }
                }
                *ui.active_purpose_id.borrow_mut() = Some(pid.clone());
                for (_, category_button) in ui.categories.borrow().iter() { category_button.set_active(false); }
                ui.status.set_text(&format!("已选择抽卡目的「{}」：将只从该目的的词条组合抽取。", name));
            } else if ui.active_purpose_id.borrow().as_deref() == Some(pid.as_str()) {
                *ui.active_purpose_id.borrow_mut() = None;
                ui.status.set_text("已取消目的：现在按分类抽卡。");
            }
        }
    });
    ui.scenes.borrow_mut().push(button.clone());
    button
}

/// 加载当前已选分类下的词条，供目的配置表单勾选（每次展开/切换分类刷新）。
/// preselect：编辑模式回填勾选态（验收③）——目的原有词条中已不在启用池的（停用词条）
/// 以受控勾选行保留，保证 PUT 全量更新不丢配置（服务端仅校验词条存在性与归属）。
fn load_purpose_terms(ui: &Rc<Ui>, preselect: Option<Vec<String>>) {
    while let Some(child) = ui.purpose_terms.first_child() { ui.purpose_terms.remove(&child); }
    let selected: Vec<String> = ui.categories.borrow().iter()
        .filter(|(_, button)| button.is_active()).map(|(id, _)| id.clone()).collect();
    let categories: Vec<String> = if selected.is_empty() {
        ui.catalog.borrow().iter().take(1).map(|c| c.id.clone()).collect()
    } else { selected };
    if categories.is_empty() { ui.purpose_status.set_text("请先连接服务加载分类。"); return; }
    let client = match client(ui) { Ok(value) => value, Err(error) => { ui.purpose_status.set_text(&error); return; } };
    let max_size = ui.limits.borrow().page_size_max.max(1);
    run_bg(move || {
        let mut rows = Vec::new();
        for category in categories {
            // 仅列启用词条（V12）：停用词条不应再被新目的引用；size 取服务端每页上限，一页覆盖整个分类。
            if let Ok(page) = client.materials_page(Some(&category), None, Some("ENABLED"), "recent", 1, max_size) {
                for item in page.items { rows.push((item.id, format!("{} · {}", category, item.name))); }
            }
        }
        rows
    }, {
        let ui = ui.clone();
        move |rows: Vec<(String, String)>| {
            // 原有词条中不在启用池的部分（如已被停用）：单独成行并保持勾选，保存时随全量更新保留。
            let missing: Vec<String> = match &preselect {
                Some(ids) => ids.iter().filter(|id| !rows.iter().any(|(row_id, _)| row_id == *id)).cloned().collect(),
                None => Vec::new(),
            };
            let total = rows.len() + missing.len();
            for (id, label) in rows {
                let check = gtk::CheckButton::with_label(&label);
                check.set_widget_name(&id);
                if preselect.as_ref().map(|ids| ids.iter().any(|pid| pid == &id)).unwrap_or(false) {
                    check.set_active(true);
                }
                ui.purpose_terms.append(&check);
            }
            for id in &missing {
                let check = gtk::CheckButton::with_label(&format!("（已停用词条）{id}"));
                check.set_widget_name(id);
                check.set_active(true);
                ui.purpose_terms.append(&check);
            }
            let carry_note = if missing.is_empty() { String::new() } else { format!("；另保留 {} 个已停用词条引用", missing.len()) };
            ui.purpose_status.set_text(&format!("勾选至少一个词条后保存；共 {total} 个候选项{carry_note}。"));
        }
    });
}

/// 保存目的（P1 验收③：新建/编辑共用一件表单）：编辑模式（purpose_editing = Some(id)）走
/// update_purpose 全量更新——归属与启用态保持原值（归属不可变由服务端校验，启停走专门操作）；
/// 新建模式归属当前项目（创作工程）。收集勾选词条（顺序稳定、CheckButton 天然去重），校验后调用服务端。
fn save_purpose(ui: &Rc<Ui>) {
    let name = ui.purpose_name.text().trim().to_string();
    if name.is_empty() { ui.purpose_status.set_text("目的名称不能为空。"); return; }
    let project_id = ui.active_project.borrow().clone().map(|(id, _)| id).unwrap_or_default();
    if project_id.is_empty() {
        ui.purpose_status.set_text("请先选择当前项目（用顶栏右上角「当前工程」行切换，或在项目工作台点选项目卡），再定义目的。");
        return;
    }
    let mut ids = Vec::new();
    let mut child = ui.purpose_terms.first_child();
    while let Some(widget) = child {
        if let Ok(check) = widget.clone().downcast::<gtk::CheckButton>() {
            if check.is_active() { ids.push(check.widget_name().to_string()); }
        }
        child = widget.next_sibling();
    }
    if ids.is_empty() { ui.purpose_status.set_text("请至少勾选一个词条。"); return; }
    let client = match client(ui) { Ok(value) => value, Err(error) => { ui.purpose_status.set_text(&error); return; } };
    if let Some(edit_id) = ui.purpose_editing.borrow().clone() {
        // 编辑模式：PUT 全量更新；目标失效（已被删除）时复位表单为新建模式，不静默改建。
        let Some(existing) = ui.purposes_cache.borrow().iter().find(|purpose| purpose.id == edit_id).cloned() else {
            close_purpose_form(ui);
            ui.purpose_status.set_text("编辑目标已不存在（可能已被删除）：表单已复位为新建模式。");
            return;
        };
        let input = muse_core::PurposeInput {
            project_id: existing.project_id.clone().unwrap_or(project_id),
            name,
            description: existing.description.clone(),
            enabled: existing.enabled,
            material_ids: ids,
        };
        ui.purpose_status.set_text("正在保存修改…");
        run_bg(move || client.update_purpose(&edit_id, &input), {
            let ui = ui.clone();
            move |result: Result<muse_core::Purpose, _>| match result {
                Ok(purpose) => {
                    close_purpose_form(&ui);
                    ui.purpose_status.set_text(&format!("目的「{}」已更新（{} 个词条）。", purpose.name, purpose.term_ids.len()));
                    ui.project_page_status.set_text(&format!("抽卡目的「{}」已更新（{} 个词条）。", purpose.name, purpose.term_ids.len()));
                    append_log(&ui, LogLevel::Success, &format!("抽卡目的「{}」已更新", purpose.name));
                    load_purposes(&ui);
                    if ui.projects_built.get() { load_projects_page(&ui); }
                }
                Err(error) => ui.purpose_status.set_text(&format!("保存失败：{error}")),
            }
        });
        return;
    }
    let input = muse_core::PurposeInput { project_id, name, description: None, enabled: true, material_ids: ids };
    ui.purpose_status.set_text("正在保存目的…");
    run_bg(move || client.create_purpose(&input), {
        let ui = ui.clone();
        move |result: Result<muse_core::Purpose, _>| match result {
            Ok(purpose) => {
                ui.purpose_status.set_text(&format!("目的「{}」已保存（{} 个词条）。", purpose.name, purpose.term_ids.len()));
                ui.purpose_name.set_text("");
                load_purposes(&ui);
                // 项目页已装配时刷新项目卡（purpose_count 与工作区目的列表随之更新）。
                if ui.projects_built.get() { load_projects_page(&ui); }
            }
            Err(error) => ui.purpose_status.set_text(&format!("保存失败：{error}")),
        }
    });
}

// ---- 词条偏好（V9）：列表 / 启用切换 / 删除 / 页内表单保存 ----

/// 偏好归属目的下拉：全局哨兵 * + 服务端目的（label 带项目前缀，一个项目下可有多个目的）。
fn refresh_pref_purposes(ui: &Rc<Ui>) {
    let project_names: std::collections::HashMap<String, String> = ui.project_ids.borrow().iter()
        .map(|(id, name)| (id.clone(), name.clone())).collect();
    let rows: Vec<(String, String)> = std::iter::once(("*".to_string(), "全局（跨目的）".to_string()))
        .chain(client(ui).ok().and_then(|client| client.purposes().ok())
            .map(|purposes| purposes.into_iter().map(|purpose| {
                let label = match purpose.project_id.as_deref().and_then(|id| project_names.get(id)) {
                    Some(project) => format!("{} / {}", project, purpose.name),
                    None => purpose.name.clone(),
                };
                (purpose.id.clone(), label)
            }).collect::<Vec<_>>())
            .unwrap_or_default())
        .collect();
    let labels: Vec<&str> = rows.iter().map(|(_, name)| name.as_str()).collect();
    ui.pref_purpose.set_model(Some(&gtk::StringList::new(&labels)));
    *ui.pref_purpose_ids.borrow_mut() = rows;
}

/// 偏好作用分类下拉：来自 bootstrap 的目录（表单打开时刷新）。
fn refresh_pref_categories(ui: &Rc<Ui>) {
    let catalog = ui.catalog.borrow();
    let labels: Vec<String> = catalog.iter().map(|category| category.label.clone()).collect();
    let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
    ui.pref_category.set_model(Some(&gtk::StringList::new(&refs)));
    *ui.pref_category_ids.borrow_mut() = catalog.iter().map(|category| category.id.clone()).collect();
}

/// 加载偏好表单勾选词条：按当前所选分类（每次展开/切换分类刷新）。
fn load_pref_terms(ui: &Rc<Ui>) {
    while let Some(child) = ui.pref_terms.first_child() { ui.pref_terms.remove(&child); }
    let index = ui.pref_category.selected() as usize;
    let Some(category) = ui.pref_category_ids.borrow().get(index).cloned() else {
        ui.pref_status.set_text("请先连接服务加载分类。");
        return;
    };
    let Some(client) = client(ui).ok() else { ui.pref_status.set_text("请先连接服务。"); return; };
    let max_size = ui.limits.borrow().page_size_max.max(1);
    let category_label = category.clone();
    // 仅列启用词条（V12）：停用词条不再作为偏好白名单候选；size 取服务端每页上限，一页覆盖整个分类。
    run_bg(move || client.materials_page(Some(&category), None, Some("ENABLED"), "recent", 1, max_size), {
        let ui = ui.clone();
        move |rows: Result<muse_core::MaterialPage, _>| match rows {
            Ok(page) => {
                let total = page.items.len();
                for item in page.items {
                    let check = gtk::CheckButton::with_label(&format!("{} · {}", category_label, item.name));
                    check.set_widget_name(&item.id);
                    ui.pref_terms.append(&check);
                }
                ui.pref_status.set_text(&format!("共 {total} 个候选项；勾选词条与标签规则可并存（取并集）。"));
            }
            Err(error) => ui.pref_status.set_text(&format!("词条加载失败：{error}")),
        }
    });
}

/// 从服务端装载偏好列表：每行启用开关 + 删除按钮，行名携带模式与范围。
fn load_preferences(ui: &Rc<Ui>) {
    while let Some(child) = ui.pref_list.first_child() { ui.pref_list.remove(&child); }
    ui.preferences.borrow_mut().clear();
    let Some(client) = client(ui).ok() else { return; };
    run_bg(move || client.preferences(None), {
        let ui = ui.clone();
        move |result: Result<Vec<muse_core::Preference>, _>| match result {
            Ok(preferences) => {
                let empty = preferences.is_empty();
                let active = preferences.iter().filter(|item| item.enabled).count();
                ui.pref_summary_label.set_text(&if empty {
                    "高级筛选 · 词条偏好（未配置）".to_string()
                } else {
                    format!("高级筛选 · 词条偏好（{active} 条生效 / 共 {} 条）", preferences.len())
                });
                for preference in preferences {
                    let mode_name = match preference.mode.as_str() {
                        "whitelist" => "白名单", "exclude" => "排除", "weight" => "权重", _ => preference.mode.as_str(),
                    };
                    let scope_name = if preference.scope == "global" { "全局".to_string() }
                        else { format!("分类·{}", preference.category.clone().unwrap_or_default()) };
                    let enabled = preference.enabled;
                    let check = gtk::CheckButton::with_label(&format!("{}（{}·{}）", preference.name, mode_name, scope_name));
                    check.set_active(enabled);
                    check.set_widget_name(&preference.id);
                    check.set_tooltip_text(Some(if enabled { "已启用；点击停用" } else { "已停用；点击启用" }));
                    {
                        let ui = ui.clone();
                        check.connect_toggled(move |toggled| toggle_preference(&ui, toggled));
                    }
                    let delete = gtk::Button::with_label("删");
                    delete.add_css_class("tool-btn");
                    delete.set_widget_name(&preference.id);
                    {
                        let ui = ui.clone();
                        delete.connect_clicked(move |button| delete_preference(&ui, button));
                    }
                    let row = gtk::Box::new(gtk::Orientation::Horizontal, 4);
                    check.set_hexpand(true);
                    row.append(&check); row.append(&delete);
                    ui.pref_list.append(&row);
                    ui.preferences.borrow_mut().push(preference);
                }
                if empty {
                    let hint = gtk::Label::new(Some("暂无偏好；点「＋ 偏好」创建白名单 / 排除 / 权重规则。"));
                    hint.add_css_class("dim-label"); hint.set_wrap(true);
                    ui.pref_list.append(&hint);
                }
            }
            Err(error) => ui.pref_status.set_text(&format!("偏好加载失败：{error}")),
        }
    });
}

/// 用当前行数据重建完整输入（整体替换语义），仅翻转 enabled；其余字段保持不变。
fn preference_input_from(row: &muse_core::Preference, enabled: bool) -> muse_core::PreferenceInput {
    muse_core::PreferenceInput {
        purpose_id: row.purpose_id.clone(),
        name: row.name.clone(),
        scope: row.scope.clone(),
        category: row.category.clone(),
        mode: row.mode.clone(),
        selector: row.selector.clone(),
        params: row.params.clone(),
        enabled,
        priority: row.priority,
        note: row.note.clone(),
    }
}

fn toggle_preference(ui: &Rc<Ui>, check: &gtk::CheckButton) {
    let id = check.widget_name().to_string();
    let enabled = check.is_active();
    let row = ui.preferences.borrow().iter().find(|row| row.id == id).cloned();
    let Some(row) = row else { return; };
    let Some(client) = client(ui).ok() else { ui.pref_status.set_text("请先连接服务。"); return; };
    let input = preference_input_from(&row, enabled);
    run_bg(move || client.update_preference(&id, &input), {
        let ui = ui.clone();
        let name = row.name.clone();
        move |result: Result<muse_core::Preference, _>| match result {
            Ok(updated) => ui.pref_status.set_text(&format!("偏好「{}」已{}。", updated.name,
                if updated.enabled { "启用" } else { "停用" })),
            Err(error) => {
                ui.pref_status.set_text(&format!("切换失败：{error}"));
                load_preferences(&ui); // 失败即回读真实状态，避免界面与服务端漂移
                let _ = name;
            }
        }
    });
}

fn delete_preference(ui: &Rc<Ui>, button: &gtk::Button) {
    let id = button.widget_name().to_string();
    let Some(client) = client(ui).ok() else { ui.pref_status.set_text("请先连接服务。"); return; };
    run_bg(move || client.delete_preference(&id), {
        let ui = ui.clone();
        move |result: Result<muse_core::DeleteResponse, _>| match result {
            Ok(_) => {
                ui.pref_status.set_text("偏好已删除。");
                load_preferences(&ui);
            }
            Err(error) => ui.pref_status.set_text(&format!("删除失败：{error}")),
        }
    });
}

/// 保存偏好：收集表单 → PreferenceInput → 服务端校验落库；错误信息直接显示在表单状态行。
fn save_preference(ui: &Rc<Ui>) {
    let name = ui.pref_name.text().trim().to_string();
    if name.is_empty() { ui.pref_status.set_text("偏好名称不能为空。"); return; }
    let index = ui.pref_purpose.selected() as usize;
    let Some((purpose_id, _)) = ui.pref_purpose_ids.borrow().get(index).cloned() else {
        ui.pref_status.set_text("请选择偏好归属目的（或全局）。");
        return;
    };
    let global = ui.pref_scope.selected() == 1;
    let category = if global { None } else {
        ui.pref_category_ids.borrow().get(ui.pref_category.selected() as usize).cloned()
    };
    if !global && category.is_none() { ui.pref_status.set_text("分类内偏好必须选择分类；请先连接服务。"); return; }
    let mode = ["whitelist", "exclude", "weight"][ui.pref_mode.selected().min(2) as usize];
    let mut entry_ids = Vec::new();
    let mut child = ui.pref_terms.first_child();
    while let Some(widget) = child {
        if let Ok(check) = widget.clone().downcast::<gtk::CheckButton>() {
            if check.is_active() { entry_ids.push(check.widget_name().to_string()); }
        }
        child = widget.next_sibling();
    }
    let split_tags = |text: &str| -> Vec<String> {
        text.split([',', '，']).map(|tag| tag.trim().to_string()).filter(|tag| !tag.is_empty()).collect()
    };
    let include = split_tags(ui.pref_tags_include.text().as_str());
    let exclude = split_tags(ui.pref_tags_exclude.text().as_str());
    if entry_ids.is_empty() && include.is_empty() && exclude.is_empty() {
        ui.pref_status.set_text("选择器不能为空：请勾选词条或填写标签规则。");
        return;
    }
    let parse_weight = |text: &str| -> Result<Option<f64>, String> {
        let trimmed = text.trim();
        if trimmed.is_empty() { return Ok(None); }
        trimmed.parse::<f64>().map(Some).map_err(|_| format!("倍率必须是数字：{trimmed}"))
    };
    let params = if mode == "weight" {
        let boost = match parse_weight(ui.pref_boost.text().as_str()) { Ok(value) => value, Err(error) => { ui.pref_status.set_text(&error); return; } };
        let decay = match parse_weight(ui.pref_decay.text().as_str()) { Ok(value) => value, Err(error) => { ui.pref_status.set_text(&error); return; } };
        let cap = match parse_weight(ui.pref_cap.text().as_str()) { Ok(value) => value, Err(error) => { ui.pref_status.set_text(&error); return; } };
        muse_core::PreferenceParams { strict: None, combine: None, boost, decay, cap }
    } else {
        muse_core::PreferenceParams { strict: Some(ui.pref_strict.is_active()), combine: None, boost: None, decay: None, cap: None }
    };
    let selector = muse_core::PreferenceSelector {
        entry_ids,
        tag_rule: if include.is_empty() && exclude.is_empty() { None }
            else { Some(muse_core::PreferenceTagRule { include, exclude }) },
    };
    let Some(client) = client(ui).ok() else { ui.pref_status.set_text("请先连接服务。"); return; };
    let input = muse_core::PreferenceInput {
        purpose_id, name, scope: if global { "global".into() } else { "category".into() },
        category, mode: mode.to_string(), selector, params, enabled: true, priority: 0, note: None,
    };
    ui.pref_status.set_text("正在保存偏好…");
    run_bg(move || client.create_preference(&input), {
        let ui = ui.clone();
        move |result: Result<muse_core::Preference, _>| match result {
            Ok(preference) => {
                ui.pref_status.set_text(&format!("偏好「{}」已保存并启用。", preference.name));
                ui.pref_name.set_text("");
                load_preferences(&ui);
            }
            Err(error) => ui.pref_status.set_text(&format!("保存失败：{error}")),
        }
    });
}
/// 用 bootstrap 数据重建分类 chips 并应用业务上限。
fn apply_bootstrap(ui: &Ui, bootstrap: &Bootstrap) {
    *ui.catalog.borrow_mut() = bootstrap.categories.clone();
    *ui.category_fields.borrow_mut() = bootstrap.category_fields.clone();
    // 业务设置快照：设置页「服务端业务配置（只读）」的数据源。
    *ui.bootstrap_settings.borrow_mut() = bootstrap.settings.iter()
        .map(|(key, value)| (key.clone(), *value)).collect();
    if ui.settings_built.get() { render_settings_server_list(ui); }
    // 首次连接回填本机保存的抽卡默认值（重连不覆盖用户手动改动）。
    apply_ui_prefs(ui);
    while let Some(child) = ui.category_flow.first_child() { ui.category_flow.remove(&child); }
    ui.categories.borrow_mut().clear();
    for (index, category) in bootstrap.categories.iter().enumerate() {
        let button = gtk::ToggleButton::with_label(&format!("{} {}", category.icon, category.label));
        button.set_active(index < 3);
        button.add_css_class("chip");
        button.set_tooltip_text(Some(&format!("{}；内置 {}，联网缓存 {}",
            category.description, category.builtin_count, category.cached_count)));
        button.connect_toggled({
            let ui = ui.clone();
            move |toggled| {
                if toggled.is_active() && ui.active_purpose_id.borrow().is_some() {
                    *ui.active_purpose_id.borrow_mut() = None;
                    for other in ui.scenes.borrow().iter() { if other.is_active() { other.set_active(false); } }
                    ui.status.set_text("已切换到按分类抽卡；如需按目的抽卡请重新选择目的。");
                }
            }
        });
        ui.category_flow.insert(&button, -1);
        ui.categories.borrow_mut().push((category.id.clone(), button));
    }
    let max_count = bootstrap.settings.get("draw.count.max").copied().unwrap_or(20).max(1) as f64;
    ui.count.set_range(1.0, max_count);
    if ui.count.value() > max_count { ui.count.set_value(max_count); }
    // 标签筛选（V11）：上限来自服务端 draw.tags.max.count；0 = 服务端禁用，输入框置灰并说明原因。
    let max_tags = bootstrap.settings.get("draw.tags.max.count").copied().unwrap_or(0).max(0) as u32;
    let tag_tooltip = if max_tags > 0 {
        format!("多标签筛选取交集（同时具有全部标签）；最多 {max_tags} 个，逗号或顿号分隔。与抽卡目的互斥。")
    } else {
        "标签筛选已被服务端禁用（draw.tags.max.count = 0）。".to_string()
    };
    ui.tag_filter.set_sensitive(max_tags > 0);
    ui.tag_filter.set_tooltip_text(Some(tag_tooltip.as_str()));
    *ui.limits.borrow_mut() = Limits {
        max_categories: bootstrap.settings.get("draw.categories.max").copied().unwrap_or(8).max(1) as u32,
        min_count: bootstrap.settings.get("draw.count.min").copied().unwrap_or(1).max(1) as u32,
        max_count: max_count as u32,
        max_tags,
        page_size_default: bootstrap.settings.get("materials.page.size.default").copied().unwrap_or(20).clamp(1, 2000) as u32,
        page_size_max: bootstrap.settings.get("materials.page.size.max").copied().unwrap_or(200).clamp(1, 2000) as u32,
        combo_slots_max: bootstrap.settings.get("combo.slots.max").copied().unwrap_or(8).clamp(1, 64) as u32,
        combo_slot_count_max: bootstrap.settings.get("combo.slot.count.max").copied().unwrap_or(8).clamp(1, 64) as u32,
        combo_name_max: bootstrap.settings.get("combo.name.max.length").copied().unwrap_or(120).clamp(1, 500) as u32,
    };
}
fn connect_service(ui: &Rc<Ui>) {
    let client = match client(ui) { Ok(value) => value, Err(error) => { ui.status.set_text(&error); return; } };
    ui.status.set_text("正在连接独立 Muse 服务…");
    append_log(ui, LogLevel::Info, &format!("正在连接 {} …", ui.server.text()));
    // 健康检查与 bootstrap 同批完成：/health 的 service 名供状态栏与设置页常驻显示
    // （状态栏左侧常驻「已连接 {服务名} · {地址}」，用户随时知道当前连的是哪台服务）。
    run_bg(move || {
        client.health().and_then(|health| client.bootstrap().map(|bootstrap| (health, bootstrap)))
    }, {
        let ui = ui.clone();
        move |result: Result<(Health, Bootstrap), _>| match result {
            Ok((health, bootstrap)) => {
                let count = bootstrap.categories.len();
                let name = if health.service.trim().is_empty() { "hermitix-muse".to_string() } else { health.service.clone() };
                *ui.service_name.borrow_mut() = Some(name.clone());
                let detail = format!("{name} · {} · 健康 {}", ui.server.text(), health.status);
                *ui.connection_detail.borrow_mut() = detail.clone();
                *ui.connection_summary.borrow_mut() = format!("已连接 {name} · {}", ui.server.text());
                ui.conn_status_label.set_text(&format!("当前连接：{detail}"));
                apply_bootstrap(&ui, &bootstrap);
                load_projects(&ui);
                load_purposes(&ui);
                load_preferences(&ui);
                if ui.projects_built.get() { load_projects_page(&ui); }
                if ui.combos_built.get() { load_combos_page(&ui); }
                ui.status.set_text(&format!("连接成功：{} 个素材分类就绪；当前项目见抽卡页上下文行，选目的或分类后点左下方「随机抽卡」开始。", count));
                set_bar_status(&ui, "灵感抽卡：连接成功，分类与素材池就绪");
                append_log(&ui, LogLevel::Success, &format!("连接成功：{} 个素材分类就绪（服务 {}，设置键与档案字段定义已下发）", count, name));
            }
            Err(error) => {
                *ui.service_name.borrow_mut() = None;
                *ui.connection_detail.borrow_mut() = String::new();
                *ui.connection_summary.borrow_mut() = "未连接".to_string();
                ui.conn_status_label.set_text(&format!("未连接：{error}"));
                ui.status.set_text(&format!("连接失败：{error}"));
                set_bar_status(&ui, "请检查服务地址与令牌后重试");
                append_log(&ui, LogLevel::Error, &format!("连接失败：{error}"));
            }
        }
    });
}
fn draw_cards(ui: &Ui) {
    draw_cards_with_seed(ui, None, false);
}
fn draw_random(ui: &Ui) {
    draw_cards_with_seed(ui, None, true);
}
fn draw_cards_with_seed(ui: &Ui, replay: Option<DrawResponse>, force_random: bool) {
    // 抽卡必有工程（Q3）：抽卡必须发生在创作工程（当前项目）内——未选项目时明确引导，不放行无归属抽卡。
    if ui.active_project.borrow().is_none() {
        ui.status.set_text("请先选择当前项目（抽卡必须发生在创作工程内）：用顶栏右上角切换工程，或在「设置」页新建工程。");
        append_log(ui, LogLevel::Warn, "未选择当前项目，抽卡未发起（抽卡必有工程）");
        return;
    }
    // 组合通道（P4/V13）：comboId 与分类/目的互斥。通道来源有二——组合页「用此组合抽卡」激活，
    // 或历史行携带 comboId 的复现（replay 自带组合，不依赖当前激活态）。
    let combo_channel: Option<String> = if let Some(previous) = &replay {
        previous.combo_id.clone()
    } else {
        ui.active_combo.borrow().as_ref().map(|(id, _)| id.clone())
    };
    if let Some(combo_id) = combo_channel {
        let request = DrawRequest {
            categories: Vec::new(), tags: Vec::new(), count: 1,
            format: replay.as_ref().map(|r| r.format).unwrap_or_else(|| selected_format(ui)),
            online: false, query: None,
            seed: replay.as_ref().map(|r| r.seed),
            purpose_id: None, preference_ids: None,
            combo_id: Some(combo_id),
        };
        let client = match client(ui) { Ok(value) => value, Err(error) => { ui.status.set_text(&error); return; } };
        ui.status.set_text("正在按组合抽卡…");
        append_log(ui, LogLevel::Info, "正在按组合抽卡…（组合通道：count 固定 1，各组词条互不重复）");
        run_bg(move || client.draw(&request), {
            let ui = ui.clone();
            move |result: Result<DrawResponse, _>| match result {
                Ok(response) => {
                    render_response(&ui, &response);
                    ui.seed.set_text(&response.seed.to_string());
                    let items = response.groups.iter().map(|group| group.items.len()).sum::<usize>();
                    ui.status.set_text(&format!("组合抽卡完成：{} 个槽位词条，种子 {}", items, response.seed));
                    set_bar_status(&ui, &format!("组合抽卡完成：{} 个槽位词条 · 种子 {}", items, response.seed));
                    append_log(&ui, LogLevel::Success, &format!("组合抽卡完成：{} 个槽位词条，种子 {}", items, response.seed));
                }
                Err(error) => {
                    ui.status.set_text(&format!("组合抽卡失败：{error}"));
                    append_log(&ui, LogLevel::Error, &format!("组合抽卡失败：{error}"));
                }
            }
        });
        return;
    }
    let categories = selected_categories(ui);
    let limits = *ui.limits.borrow();
    // 本地校验链（S5 六参签名）：目的选中即目的通道（与分类互斥已由目的 chip 交互保证），
    // 分类非空/上限仅约束分类直传通道；轮数区间上下界均来自 bootstrap 设置。
    let purpose_id = ui.active_purpose_id.borrow().clone();
    if let Err(error) = validate_draw(
        &categories,
        purpose_id.as_deref(),
        ui.count.value() as u32,
        limits.min_count,
        limits.max_categories,
        limits.max_count,
    ) {
        ui.status.set_text(&error.to_string());
        append_log(ui, LogLevel::Warn, &error.to_string());
        return;
    }
    // 标签筛选（V11）：与抽卡目的互斥（目的词条组合已定池），超上限提前反馈（服务端同样校验）。
    let tags = parse_tag_filter(ui);
    if !tags.is_empty() {
        if ui.active_purpose_id.borrow().is_some() {
            ui.status.set_text("标签筛选与抽卡目的不能同时使用：请先清除所选目的，或清空标签筛选输入。");
            append_log(ui, LogLevel::Warn, "标签筛选与抽卡目的互斥，抽卡未发起");
            return;
        }
        if tags.len() as u32 > limits.max_tags {
            ui.status.set_text(&format!("标签筛选超出上限：最多 {} 个，当前 {} 个。", limits.max_tags, tags.len()));
            append_log(ui, LogLevel::Warn, &format!("标签筛选超出上限：最多 {} 个，当前 {} 个", limits.max_tags, tags.len()));
            return;
        }
    }
    let seed = if force_random {
        None
    } else if let Some(previous) = &replay {
        Some(previous.seed)
    } else {
        match parse_seed(ui.seed.text().as_str()) {
            SeedValue::Value(None) => {
                // 「按种子」必须是真实复现请求：空种子在此入口是误操作，不得静默降级为随机抽卡。
                ui.status.set_text("按种子抽卡需要整数种子：请先在上方种子框输入，或使用「随机抽卡」。");
                append_log(ui, LogLevel::Warn, "按种子抽卡需要整数种子，抽卡未发起");
                return;
            }
            SeedValue::Invalid => {
                ui.status.set_text("种子必须是带符号 64 位整数，或留空使用随机模式。");
                append_log(ui, LogLevel::Warn, "种子格式非法（须为带符号 64 位整数），抽卡未发起");
                return;
            }
            SeedValue::Value(value) => value,
        }
    };
    let request = DrawRequest {
        categories,
        // 标签筛选（V11）：来自抽卡页输入，逗号/顿号分隔多标签 AND；与 purpose_id 互斥已在入口校验。
        tags,
        count: ui.count.value() as u32,
        format: replay.as_ref().map(|r| r.format).unwrap_or_else(|| selected_format(ui)),
        // 联网补全已从桌面端移除（用户 2026-12-01 决策）：请求恒为本地素材池，query 恒空。
        online: false,
        query: None,
        seed,
        purpose_id: ui.active_purpose_id.borrow().clone(),
        // 偏好收窄（V9）：None = 该目的（或全局 *）的全部启用偏好在服务端自动生效。
        preference_ids: None,
        // 组合通道（V13/P2）在上方分支单独处理（comboId 与分类/目的互斥）；普通抽卡路径组合字段恒为 None。
        combo_id: None,
    };
    let client = match client(ui) { Ok(value) => value, Err(error) => { ui.status.set_text(&error); return; } };
    let seeded_request = request.seed.is_some();
    let start_message = if request.seed.is_some() { "正在按指定种子抽卡…" } else { "正在随机抽卡…" };
    ui.status.set_text(start_message);
    append_log(ui, LogLevel::Info, &format!("{start_message}（{} 个分类 × {} 轮）", request.categories.len(), request.count));
    run_bg(move || client.draw(&request), {
        let ui = ui.clone();
        move |result: Result<DrawResponse, _>| match result {
            Ok(response) => {
                render_response(&ui, &response);
                ui.seed.set_text(&response.seed.to_string());
                let warning = if response.warnings.is_empty() { String::new() } else { format!("；{}", response.warnings.join("；")) };
                let seed_note = if seeded_request { String::new() } else { "；实际种子已回填输入框".to_string() };
                let pref_note = if response.applied_preferences.is_empty() { String::new() } else {
                    format!("；生效偏好：{}", response.applied_preferences.iter()
                        .map(|pref| format!("{}［{}×{}］", pref.name, pref.effect, pref.matched_count))
                        .collect::<Vec<_>>().join("、"))
                };
                ui.status.set_text(&format!("抽卡完成：{} 轮组合，种子 {}{}{}{}", response.groups.len(), response.seed, pref_note, warning, seed_note));
                let items = response.groups.iter().map(|group| group.items.len()).sum::<usize>();
                set_bar_status(&ui, &format!("抽卡完成：{} 轮 × {} 词条 · 种子 {}", response.groups.len(), items, response.seed));
                // 告警后缀预计算为 String（warning 已带「；」前缀，剥离开头分符后包全角括号）。
                let warn_suffix = if warning.is_empty() { String::new() } else { format!("（{}）", warning.trim_start_matches('；')) };
                append_log(&ui, LogLevel::Success, &format!("抽卡完成：{} 轮组合 × {} 词条，种子 {}{}", response.groups.len(), items, response.seed, warn_suffix));
            }
            Err(error) => {
                ui.status.set_text(&format!("抽卡失败：{error}"));
                append_log(&ui, LogLevel::Error, &format!("抽卡失败：{error}"));
            }
        }
    });
}
pub(crate) fn render_response(ui: &Ui, response: &DrawResponse) {
    *ui.last_draw.borrow_mut() = Some(response.clone());
    refresh_favorite_button(ui);
    render_cards(ui, response);
    ui.output.buffer().set_text(&response.content);
}
/// 按当前布局填充三种容器：单列 / 网格 / 紧凑列表共用同一份数据，切换布局只换排布不换内容。
fn render_cards(ui: &Ui, response: &DrawResponse) {
    clear(&ui.cards);
    while let Some(child) = ui.cards_grid.first_child() { ui.cards_grid.remove(&child); }
    clear(&ui.cards_compact);
    if response.groups.is_empty() {
        let empty = gtk::Label::new(Some("本次抽卡没有可用组合：请检查左侧分类选择，或换一个抽卡目的。"));
        empty.add_css_class("empty-state"); empty.set_wrap(true);
        ui.cards.append(&empty);
        return;
    }
    for (index, group) in response.groups.iter().enumerate() {
        ui.cards.append(&render_group_card(ui, group, false));
        let grid_card = render_group_card(ui, group, true);
        ui.cards_grid.attach(&grid_card, (index % 2) as i32, (index / 2) as i32, 1, 1);
        ui.cards_compact.append(&render_compact_row(ui, group));
    }
}
/// 布局切换：card_area 只挂当前可见容器；数据容器保持独立，切换后按需重渲染。
fn apply_card_layout(ui: &Ui) {
    while let Some(child) = ui.card_area.first_child() { ui.card_area.remove(&child); }
    match ui.layout.selected() {
        1 => ui.card_area.append(&ui.cards_grid),
        2 => ui.card_area.append(&ui.cards_compact),
        _ => ui.card_area.append(&ui.cards),
    }
}
/// 组合卡（单列/网格共用）：外层 CSS 卡片 + 内层留白；头部「组合 N」徽章、分类速览与本卡复制按钮；
/// grid=true 时限制宽度以对齐网格列。
fn render_group_card(ui: &Ui, group: &DrawGroup, grid: bool) -> gtk::Box {
    let card = gtk::Box::new(gtk::Orientation::Vertical, 10);
    card.add_css_class("group-card");
    if grid { card.set_size_request(330, -1); }
    let body = gtk::Box::new(gtk::Orientation::Vertical, 12);
    body.set_margin_top(12); body.set_margin_bottom(12);
    body.set_margin_start(14); body.set_margin_end(14);
    let head = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    let badge = gtk::Label::new(Some(&format!("组合 {}", group.index)));
    badge.add_css_class("group-badge"); badge.set_valign(gtk::Align::Center);
    let glance = gtk::Label::new(Some(&group.items.iter()
        .map(|item| format!("{} {}", category_icon(ui, &item.category), category_display(ui, &item.category)))
        .collect::<Vec<_>>().join(" + ")));
    glance.add_css_class("group-glance"); glance.set_hexpand(true);
    glance.set_halign(gtk::Align::End); glance.set_valign(gtk::Align::Center);
    let copy_button = gtk::Button::with_label("⧉");
    copy_button.add_css_class("card-copy"); copy_button.set_valign(gtk::Align::Center);
    copy_button.set_tooltip_text(Some("复制本卡内容（含档案与当前状态）"));
    copy_button.connect_clicked({
        let ui = ui.clone(); let text = group_text(&ui, group);
        move |_| copy_text(&ui, &text, "已复制本卡内容（含档案与当前状态）到剪贴板。")
    });
    head.append(&badge); head.append(&glance); head.append(&copy_button);
    body.append(&head);
    // 素材块：分类徽章 + 素材名 + 摘要 + 标签来源 + 档案，逐项清晰分隔。
    // 组合通道结果按槽位分区（P4）：连续同 slotName 的词条归为一节，节头为槽位徽章 + 张数；
    // 非组合结果（slotName 均为 None）保持原有平铺渲染，零退化。
    let items = &group.items;
    let mut position = 0usize;
    let mut block_index = 0usize;
    while position < items.len() {
        let slot_name = items[position].slot_name.clone();
        let mut end = position + 1;
        while end < items.len() && items[end].slot_name == slot_name { end += 1; }
        if let Some(name) = slot_name.as_deref() {
            let head = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            let badge = gtk::Label::new(Some(&format!("槽位 · {name}")));
            badge.add_css_class("slot-badge"); badge.set_valign(gtk::Align::Center);
            let count = gtk::Label::new(Some(&format!("{} 张", end - position)));
            count.add_css_class("slot-head"); count.set_valign(gtk::Align::Center);
            head.append(&badge); head.append(&count);
            head.set_margin_top(10);
            body.append(&head);
        }
        for item in &items[position..end] {
            let block = gtk::Box::new(gtk::Orientation::Vertical, 5);
            if block_index > 0 {
                block.set_margin_top(4);
                let divider = gtk::Separator::new(gtk::Orientation::Horizontal);
                divider.set_margin_bottom(6);
                block.append(&divider);
            }
            block_index += 1;
            let name_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            let cat = gtk::Label::new(Some(&format!("{} {}", category_icon(ui, &item.category), category_display(ui, &item.category))));
            cat.add_css_class("cat-badge"); cat.set_valign(gtk::Align::Center);
            let name = gtk::Label::new(Some(&item.name));
            name.set_halign(gtk::Align::Start); name.set_valign(gtk::Align::Center);
            name.add_css_class("material-name");
            name_row.append(&cat); name_row.append(&name);
            block.append(&name_row);
            let summary = gtk::Label::new(Some(&item.summary));
            summary.set_halign(gtk::Align::Start); summary.set_wrap(true); summary.set_xalign(0.0);
            summary.add_css_class("material-summary");
            block.append(&summary);
            let tags = gtk::Label::new(Some(&format!("标签：{} · 来源：{}", item.tags.join("、"), item.source)));
            tags.set_halign(gtk::Align::Start); tags.add_css_class("material-meta");
            block.append(&tags);
            if let Some(url) = &item.source_url { block.append(&gtk::LinkButton::with_label(url, "查看来源")); }
            append_archives(ui, &block, item);
            body.append(&block);
        }
        position = end;
    }
    card.append(&body);
    card
}
/// 紧凑列表行：一行速览（组合徽章 + 分类组合 + 首个素材名 + 摘要截断），完整信息在 tooltip 与复制文本中。
fn render_compact_row(ui: &Ui, group: &DrawGroup) -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    row.add_css_class("compact-row");
    let badge = gtk::Label::new(Some(&format!("组合 {}", group.index)));
    badge.add_css_class("group-badge"); badge.set_valign(gtk::Align::Center);
    let categories = group.items.iter()
        .map(|item| category_display(ui, &item.category)).collect::<Vec<_>>().join(" + ");
    // 组合结果（P4）：紧凑行标题追加槽位序列，速览即可辨配方构成。
    let slots = group.items.iter().filter_map(|item| item.slot_name.clone()).collect::<Vec<_>>();
    let prefix = if slots.is_empty() { categories } else { format!("{} · {}", categories, slots.join("、")) };
    let lead = group.items.first();
    let lead_name = lead.map(|item| item.name.clone()).unwrap_or_default();
    let title = gtk::Label::new(Some(&format!("{prefix} · {lead_name}")));
    title.add_css_class("compact-title"); title.set_hexpand(true);
    title.set_halign(gtk::Align::Start); title.set_valign(gtk::Align::Center);
    title.set_ellipsize(gtk::pango::EllipsizeMode::End);
    let summary = gtk::Label::new(Some(&lead.map(|item| item.summary.clone()).unwrap_or_default()));
    summary.add_css_class("material-meta"); summary.set_width_chars(30);
    summary.set_halign(gtk::Align::Start); summary.set_valign(gtk::Align::Center);
    summary.set_ellipsize(gtk::pango::EllipsizeMode::End);
    let copy_button = gtk::Button::with_label("⧉");
    copy_button.add_css_class("card-copy"); copy_button.set_valign(gtk::Align::Center);
    copy_button.set_tooltip_text(Some("复制本卡内容（含档案与当前状态）"));
    copy_button.connect_clicked({
        let ui = ui.clone(); let text = group_text(&ui, group);
        move |_| copy_text(&ui, &text, "已复制本卡内容（含档案与当前状态）到剪贴板。")
    });
    row.append(&badge); row.append(&title); row.append(&summary); row.append(&copy_button);
    row.set_tooltip_text(Some(&group_text(ui, group)));
    row
}
/// 单个素材的复制文本：基础信息 + 标签来源 + 六档案 + 当前状态；缺失字段显式标注「未提供」。
fn item_text(ui: &Ui, item: &muse_core::Material) -> String {
    // 组合通道词条带 slotName（P4）：复制文本前缀标注所属槽位，非组合结果不变。
    let mut text = match &item.slot_name {
        Some(slot) => format!("【槽位 {}｜{}】{}", slot, category_display(ui, &item.category), item.name),
        None => format!("【{}】{}", category_display(ui, &item.category), item.name),
    };
    text.push_str(&format!("\n  摘要：{}", item.summary));
    if !item.tags.is_empty() { text.push_str(&format!("\n  标签：{}", item.tags.join("、"))); }
    text.push_str(&format!("\n  来源：{}", item.source));
    if let Some(url) = &item.source_url { text.push_str(&format!("（{url}）")); }
    let titles = archive_fields(ui, &item.category);
    for (key, label) in &titles {
        let shown = archive_value(item, key).map(str::trim).filter(|text| !text.is_empty()).unwrap_or("未提供");
        text.push_str(&format!("\n  {label}：{shown}"));
    }
    text
}
fn group_text(ui: &Ui, group: &DrawGroup) -> String {
    let mut text = format!("灵感组合 {}", group.index);
    for item in &group.items { text.push('\n'); text.push_str(&item_text(ui, item)); }
    text
}
/// 复制到剪贴板并给出明确反馈：当前环境无剪贴板或无可复制内容时均为失败反馈。
fn copy_text(ui: &Ui, text: &str, ok_message: &str) {
    if text.trim().is_empty() {
        ui.status.set_text("复制失败：没有可复制的内容。");
        append_log(ui, LogLevel::Warn, "复制失败：没有可复制的内容");
        return;
    }
    match gdk::Display::default() {
        Some(display) => {
            display.clipboard().set_text(text);
            ui.status.set_text(ok_message);
            append_log(ui, LogLevel::Success, ok_message);
        }
        None => {
            ui.status.set_text("复制失败：当前环境没有可用剪贴板。");
            append_log(ui, LogLevel::Error, "复制失败：当前环境没有可用剪贴板");
        }
    }
}
pub(crate) fn replay_from_history(ui: &Ui, item: DrawResponse) {
    ui.seed.set_text(&item.seed.to_string());
    ui.count.set_value(item.groups.len() as f64);
    let ids: Vec<String> = item.groups.first().map(|group| group.items.iter().map(|material| material.category.clone()).collect()).unwrap_or_default();
    for (id, button) in ui.categories.borrow().iter() { button.set_active(ids.contains(id)); }
    ui.format.set_selected(match item.format { OutputFormat::Markdown => 0, OutputFormat::Json => 1, OutputFormat::Text => 2 });
    draw_cards_with_seed(ui, Some(item), false);
}
fn show_history(ui: &Ui) {
    crate::history_window::show(ui);
}
fn export_output(ui: &Ui) {
    let text = ui.output.buffer().text(&ui.output.buffer().start_iter(), &ui.output.buffer().end_iter(), false);
    if text.trim().is_empty() {
        ui.status.set_text("暂无格式化输出，请先完成一次抽卡。");
        return;
    }
    let format = ui.last_draw.borrow().as_ref().map(|item| item.format).unwrap_or_else(|| selected_format(ui));
    let dialog = gtk::FileChooserDialog::new(Some("导出抽卡结果"), Some(&ui.window), gtk::FileChooserAction::Save,
        &[("取消", gtk::ResponseType::Cancel), ("保存", gtk::ResponseType::Accept)]);
    dialog.set_current_name(match format {
        OutputFormat::Markdown => "muse-result.md",
        OutputFormat::Json => "muse-result.json",
        OutputFormat::Text => "muse-result.txt",
    });
    dialog.connect_response({
        let ui = ui.clone();
        move |dialog, response| {
            if response == gtk::ResponseType::Accept {
                if let Some(path) = dialog.file().and_then(|file| file.path()) {
                    let text = ui.output.buffer().text(&ui.output.buffer().start_iter(), &ui.output.buffer().end_iter(), false);
                    match std::fs::write(&path, text.as_bytes()) {
                        Ok(_) => {
                            ui.status.set_text(&format!("已导出：{}", path.display()));
                            append_log(&ui, LogLevel::Success, &format!("已导出抽卡结果：{}", path.display()));
                        }
                        Err(error) => {
                            ui.status.set_text(&format!("导出失败：{error}"));
                            append_log(&ui, LogLevel::Error, &format!("导出失败：{error}"));
                        }
                    }
                }
            }
            dialog.close();
        }
    });
    dialog.present();
}
fn selected_format(ui: &Ui) -> OutputFormat {
    match ui.format.selected() { 1 => OutputFormat::Json, 2 => OutputFormat::Text, _ => OutputFormat::Markdown }
}
pub(crate) fn refresh_favorite_button(ui: &Ui) {
    let current = ui.last_draw.borrow().clone();
    match current {
        Some(item) => {
            ui.favorite.set_sensitive(true);
            ui.favorite.set_label(if item.favorite { "★ 已收藏" } else { "★ 收藏" });
        }
        None => {
            ui.favorite.set_sensitive(false);
            ui.favorite.set_label("★ 收藏");
        }
    }
}
fn toggle_favorite(ui: &Ui) {
    let Some(current) = ui.last_draw.borrow().clone() else {
        ui.status.set_text("请先完成一次抽卡，再收藏当前结果。");
        append_log(ui, LogLevel::Warn, "尚无抽卡结果，收藏未执行");
        return;
    };
    let client = match client(ui) { Ok(value) => value, Err(error) => { ui.status.set_text(&error); return; } };
    let id = current.id.clone();
    let target = !current.favorite;
    let patch = HistoryPatch { favorite: Some(target), note: None };
    ui.status.set_text(if target { "正在收藏当前结果…" } else { "正在取消收藏…" });
    run_bg(move || client.update_history(&id, &patch), {
        let ui = ui.clone();
        move |result: Result<DrawResponse, _>| match result {
            Ok(updated) => {
                let favorite = updated.favorite;
                *ui.last_draw.borrow_mut() = Some(updated);
                refresh_favorite_button(&ui);
                let message = if favorite { "已收藏当前抽卡结果，可在历史窗口按“仅收藏”查看。" } else { "已取消收藏当前抽卡结果。" };
                ui.status.set_text(message);
                append_log(&ui, LogLevel::Success, message);
            }
            Err(error) => {
                ui.status.set_text(&format!("收藏操作失败：{error}"));
                append_log(&ui, LogLevel::Error, &format!("收藏操作失败：{error}"));
            }
        }
    });
}
enum SeedValue { Value(Option<i64>), Invalid }
fn parse_seed(value: &str) -> SeedValue {
    let value = value.trim();
    if value.is_empty() { SeedValue::Value(None) }
    else { value.parse::<i64>().map(Some).map(SeedValue::Value).unwrap_or(SeedValue::Invalid) }
}
fn clear(container: &gtk::Box) { while let Some(child) = container.first_child() { container.remove(&child); } }

/// 右键上下文菜单（§58）：目标区域右键 → Popover 菜单；项点击即执行动作并自动收起。
/// items = (菜单文案, 动作)。GTK4 实现：GestureClick（仅响应右键 button 3）挂在目标区域上，
/// 事件经未处理右击的子节点冒泡上来；Popover 以点击坐标为 pointing 位置弹出。
/// 入口纪律：所有「新建」类操作只从目标区域的右键菜单触发，不再放常驻按钮（避免多入口重复）。
pub(crate) fn attach_context_menu(
    target: &impl gtk::prelude::IsA<gtk::Widget>,
    items: Vec<(&'static str, Rc<dyn Fn()>)>,
) {
    let menu = gtk::Popover::new();
    menu.set_parent(target);
    menu.set_autohide(true);
    menu.set_position(gtk::PositionType::Bottom);
    let menu_box = gtk::Box::new(gtk::Orientation::Vertical, 2);
    menu_box.add_css_class("context-menu");
    for (label, action) in items {
        let item = gtk::Button::with_label(label);
        item.add_css_class("context-menu-item");
        item.set_has_frame(false);
        let menu_for_item = menu.clone();
        item.connect_clicked(move |_| { menu_for_item.popdown(); action(); });
        menu_box.append(&item);
    }
    menu.set_child(Some(&menu_box));
    let gesture = gtk::GestureClick::new();
    gesture.set_button(3); // 仅右键
    gesture.connect_pressed(move |_, _, x, y| {
        menu.set_pointing_to(Some(&gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
        menu.popup();
    });
    target.add_controller(gesture);
}
