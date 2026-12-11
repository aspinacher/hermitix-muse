use crate::ui_layout::Responsive;
use gtk::prelude::*;
use muse_core::{Category, DrawResponse};
use std::cell::RefCell;
use std::rc::Rc;
// 主题样式表已拆至 ui_css.rs（规则 22 尺寸治理）：APP_CSS / DARK_APP_CSS 从那里引入。

/// 档案标题数据化（V11）：不再持有本地常量，标题全部来自服务端 muse_category_field
/// 经 bootstrap 下发（category_fields）；新增分类或改标题只改库，三端零发版可见。
pub(crate) const UNPROVIDED_NOTE: &str = "未提供（可在素材库补充，系统不会代填）";

// 取分类的档案字段定义（(field_key, label) 列表，按 sort_order）：
// 先查分类专属行，无则按 contentKind 回退到服务端下发的哨行（fiction-default / real-default）；
// 两者皆无（未连接或服务端未下发）返回空，调用方按空定义降级渲染。
// 档案字段解析已拆至 ui_archive.rs（规则 22 尺寸治理）；use 见文件头。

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
    /// 抽卡历史备注最大长度（来自 history.note.max.length；服务端同键，改库即时生效）。
    pub(crate) note_max_length: u32,
    /// 词条档案单字段最大长度（来自 material.archive.field.max.length；V16 起库为单一事实源）。
    pub(crate) archive_field_max_length: u32,
    /// 词条名称最大长度（来自 material.name.max.length；与服务端同键，改库即时生效）。
    pub(crate) material_name_max_length: u32,
    /// 单个标签最大长度（来自 material.tag.max.length）。
    pub(crate) material_tag_max_length: u32,
    /// 偏好名称最大长度（来自 preference.name.max.length）。
    pub(crate) preference_name_max_length: u32,
    /// 工程名称最大长度（来自 project.name.max.length）。
    pub(crate) project_name_max_length: u32,
    /// 抽卡目的名称最大长度（来自 purpose.name.max.length）。
    pub(crate) purpose_name_max_length: u32,
    /// 单条素材的标签个数上限（来自 material.tags.max.count）。
    pub(crate) material_tags_max_count: u32,
    /// 单条偏好的词条选择数上限（来自 preference.selector.max.entries）。
    pub(crate) preference_selector_max_entries: u32,
    /// 词条描述最小长度（来自 material.summary.min.length）。
    pub(crate) material_summary_min_length: u32,
    /// 单个抽卡目的允许关联的最大词条数（来自 purpose.terms.max）。
    pub(crate) purpose_terms_max: u32,
    /// 单次词条批量导入的最大条数（来自 material.import.batch.max）。
    pub(crate) material_import_batch_max: u32,
    /// 词条描述最大长度（来自 material.summary.max.length）。
    pub(crate) material_summary_max_length: u32,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            max_categories: 8,
            min_count: 1,
            max_count: 20,
            max_tags: 8,
            page_size_default: 20,
            page_size_max: 200,
            note_max_length: 500,
            archive_field_max_length: 500,
            material_name_max_length: 120,
            material_tag_max_length: 24,
            preference_name_max_length: 80,
            project_name_max_length: 80,
            purpose_name_max_length: 80,
            material_tags_max_count: 8,
            preference_selector_max_entries: 200,
            material_summary_min_length: 20,
            material_summary_max_length: 2000,
            purpose_terms_max: 200,
            material_import_batch_max: 1000,
        }
    }
}

/// 日志区行缓冲上限：本地 UI 环形缓冲管理值（非业务配置——业务阈值一律来自 muse_setting）。
pub(crate) const LOG_RING_MAX: usize = 500;
/// 日志区拖拽调高区间（本地 UI 值）：下限保证可读，上限取窗口高度 3/5 防挤压主内容。
pub(crate) const LOG_MIN_HEIGHT: i32 = 96;
pub(crate) const LOG_DEFAULT_HEIGHT: i32 = 180;

/// 界面日志级别：决定日志行配色（文本 tag）与状态栏反馈语气；业务无感知，纯展示层。
#[derive(Clone, Copy)]
pub(crate) enum LogLevel {
    Info,
    Success,
    Warn,
    Error,
}

pub(crate) struct LogEntry {
    pub(crate) time: String,
    pub(crate) level: LogLevel,
    pub(crate) message: String,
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
    /// 子面板动态标题：「抽卡目的 · {当前工程名}」，说清这批目的归属哪个工程（0.4.0 回归抽卡页）。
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
    /// 项目上下文（P1 概念重设计）：当前工程 = 抽卡的一级语境；active_project 保存 (id,name)。
    /// 项目不再以配置项形式存在于任何实体表单内，只作为容器语境出现在上下文行与工作区。
    pub(crate) active_project: Rc<RefCell<Option<(String, String)>>>,
    /// 设置页（应用级配置，自顶栏/项目工作台迁入）：惰性装配占位与构建标记。
    /// 入口唯一 = 顶栏「⚙ 设置」按钮（侧栏不再重复挂导航项）。
    pub(crate) settings_slot: gtk::Box,
    pub(crate) settings_built: Rc<std::cell::Cell<bool>>,
    /// 设置页「服务连接」状态行：展示当前连接的服务名与地址（/health data.service）。
    pub(crate) conn_status_label: gtk::Label,
    /// 连接失败时的「重试连接」入口（需求 FUNC-07②与原型 H9「连接失败给重试入口」）。
    /// 连接失败时可见，点击即重跑连接流程；连接成功后自动隐藏。
    pub(crate) conn_retry_btn: gtk::Button,
    /// 抽卡进行中标记（原型 H1「按钮防重复」）：抽卡请求未返回前忽略新的抽卡入口。
    /// 守卫放在 draw_cards_with_seed 入口 ⇒ **按钮、两个快捷键、历史复现**四个入口一次覆盖。
    pub(crate) draw_in_flight: Rc<std::cell::Cell<bool>>,
    /// 设置页「新建工程」反馈行：创建成功/失败与后续引导。
    pub(crate) settings_status: gtk::Label,
    /// 设置页「已归档工程」区块容器（渲染已归档工程 + 恢复按钮；P1-6 恢复入口）。
    pub(crate) settings_archived_box: gtk::Box,
    /// 设置页「抽卡默认值」控件（轮数/格式/布局）与本机保存状态行。
    pub(crate) pref_rounds: gtk::SpinButton,
    pub(crate) pref_format: gtk::DropDown,
    pub(crate) pref_layout: gtk::DropDown,
    /// 界面主题下拉：0 = 浅色 / 1 = 深色；切换即热替换 CSS 并写入本机偏好。
    pub(crate) pref_theme: gtk::DropDown,
    pub(crate) settings_prefs_status: gtk::Label,
    /// 设置页「服务端业务配置」只读列表容器（bootstrap settings → key/value 行）。
    pub(crate) settings_server_list: gtk::Box,
    /// 已保存的界面偏好（设置页读写；连接后回填抽卡页控件，见 apply_ui_prefs）。
    pub(crate) prefs: Rc<RefCell<crate::prefs::UiPrefs>>,
    /// 本机偏好文件损坏诊断（QLT-02：静默失败 0 例——损坏必须让用户看见，而非静默当「未保存」）。
    pub(crate) prefs_damage: Option<String>,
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
    /// 显式负反馈「换一批／不喜欢」的素材 id 集合（第八批）：用户在结果卡点「换一批」时累积，
    /// 下一次抽卡从池中移除这些素材；「清除排除」可复位。空集 = 不排除（默认行为与既有一致）。
    pub(crate) excluded_material_ids: Rc<RefCell<Vec<String>>>,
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
    /// 当前工程行 Popover 的工程列表容器与 Popover 本体：列表动态渲染 projects_cache
    /// （ACTIVE 在前、ARCHIVED 置灰禁选、当前项高亮），行点击即切换抽卡语境不跳页。
    pub(crate) new_project_name: gtk::Entry,
    /// 顶栏当前工程名（纯文本：工程切换器已按用户要求移除）
    pub(crate) project_label: gtk::Label,
    /// 抽卡目的卡「管理目的」折叠开关与面板（工作台移除后目的管理迁入抽卡页）
    pub(crate) purpose_manage_toggle: gtk::Button,
    pub(crate) purpose_manage_revealer: gtk::Revealer,
    pub(crate) purpose_manage_list: gtk::Box,
    pub(crate) projects_cache: Rc<RefCell<Vec<muse_core::Project>>>,

    /// 项目工作区（容器视图）：选中项目后展开，承载名下抽卡目的与新建入口（§58 改右键菜单）。
    /// 工作区内目的 chips 的独立注册表（与抽卡页 scenes 分开，避免互斥串台）。
    /// 目的编辑态（P1 验收③）：Some(id) = 工作区表单处于该目的的编辑模式（PUT 全量更新）；None = 新建。
    pub(crate) purpose_editing: Rc<RefCell<Option<String>>>,
    /// 目的表单保存按钮引用：新建（保存目的）与编辑（保存修改）共用一件，按模式切换文案。
    pub(crate) purpose_save_btn: gtk::Button,
    /// 工作区目的删除两步确认（P1 验收③）：Some((id, 按钮)) = 已进入确认态，持按钮引用以便复位文案；列表重建即解除。
    pub(crate) purpose_delete_armed: Rc<RefCell<Option<(String, gtk::Button)>>>,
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

thread_local! {
    /// 主题样式表 Provider：主题热替换时复用同一实例（load_from_data 即热替换并触发重排）。
    pub(crate) static CSS_PROVIDER: RefCell<Option<gtk::CssProvider>> = const { RefCell::new(None) };
}
/// 抽卡执行与结果渲染域已拆至 ui_draw.rs（规则 22 尺寸治理）；use 见文件头。
pub(crate) fn clear(container: &gtk::Box) {
    while let Some(child) = container.first_child() {
        container.remove(&child);
    }
}

// attach_context_menu（右键菜单）已拆至 ui_shell.rs；外壳与连接域已拆至 ui_shell.rs（规则 22 尺寸治理）。

// 主界面装配（build()）已拆至 ui_build.rs（规则 22 尺寸治理）；use 见文件头。
