// 外壳与连接域：UI 基础设施（labeled/scrolled/页签/日志面板/状态栏/分类 helper）+
// 服务连接、bootstrap 装载、工程上下文与设置页工程创建。2026-12-07 自 ui.rs 拆出（规则 22）。
// ui.rs 经 `use crate::ui_shell::*;` 引用；原位置留指针。

use std::cell::RefCell;
use std::rc::Rc;

use crate::run_bg;
use crate::ui::Limits;
use crate::ui::LogLevel;
use crate::ui::{LogEntry, Ui, LOG_DEFAULT_HEIGHT, LOG_MIN_HEIGHT, LOG_RING_MAX};
use crate::ui_prefs::load_preferences;
use crate::ui_purpose::{refresh_purpose_chips, render_draw_purposes, render_purpose_manage_list, sync_active_purpose_to_project};
use crate::ui_settings::apply_ui_prefs;
use crate::ui_settings::build_settings_page;
use crate::ui_settings::render_settings_server_list;
use gtk::gdk;
use gtk::pango;
use gtk::prelude::*;
use muse_client::MuseClient;
use muse_core::{Bootstrap, Health};

pub(crate) fn labeled<W: gtk::prelude::IsA<gtk::Widget>>(text: &str, widget: &W) -> gtk::Box {
    let container = gtk::Box::new(gtk::Orientation::Horizontal, 5);
    container.append(&gtk::Label::new(Some(text)));
    container.append(widget);
    container
}
pub(crate) fn scrolled<W: gtk::prelude::IsA<gtk::Widget>>(widget: &W) -> gtk::ScrolledWindow {
    gtk::ScrolledWindow::builder().hexpand(true).vexpand(true).child(widget).build()
}
/// 页签行按钮工厂（0.4.0 去侧栏）：图标 + 标题一行胶囊，激活态实底白字。
pub(crate) fn page_tab_item(icon: &str, title: &str) -> gtk::Button {
    let button = gtk::Button::new();
    button.add_css_class("page-tab");
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    row.set_halign(gtk::Align::Center);
    let icon_label = gtk::Label::new(Some(icon));
    icon_label.add_css_class("page-tab-icon");
    let title_label = gtk::Label::new(Some(title));
    title_label.add_css_class("page-tab-title");
    row.append(&icon_label);
    row.append(&title_label);
    button.set_child(Some(&row));
    button
}
/// 页签激活态（0.4.0 去侧栏）：当前页实底高亮，其余常态。
pub(crate) fn set_tab_active(tab: &gtk::Button, active: bool) {
    if active {
        tab.add_css_class("page-tab--active");
    } else {
        tab.remove_css_class("page-tab--active");
    }
}
pub(crate) fn show_page(ui: &Ui, name: &str) {
    ui.stack.set_visible_child_name(name);
    set_tab_active(&ui.tab_draw, name == "draw");
    set_tab_active(&ui.tab_manage, name == "manage");
    set_bar_status(
        ui,
        match name {
            "manage" => "词条管理 · 维护词条、筛选与批量状态",
            "settings" => "设置 · 服务连接与新建创作工程",
            _ => "灵感抽卡 · 选分类与目的，随机组合抽取灵感",
        },
    );
    if name == "manage" {
        if !ui.manage_built.get() {
            ui.manage_slot.append(&crate::library_window::build_page(ui));
            ui.manage_built.set(true);
        }
        crate::library_window::refresh_page();
    }
    if name == "settings" && !ui.settings_built.get() {
        let ui_rc = std::rc::Rc::new(ui.clone());
        build_settings_page(&ui_rc);
        ui.settings_built.set(true);
    }
}

// 设置页（0.4.0 IA）：应用级配置 = 服务连接 + 新建工程。两块表单分别自顶栏（服务连接）
// 与项目工作台（创建卡）迁入——顶栏只留一级语境与设置入口，工作台只做管理。惰性装配。
// 设置页域（四卡+本机偏好）已拆至 ui_settings.rs（规则 22 尺寸治理）；use 见文件头。

/// 响应式 Paned 与离屏截图已拆至 ui_layout.rs（规则 22 尺寸治理）；use 见文件头。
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
        if excess > 0 {
            logs.drain(..excess);
        }
    }
    render_logs(ui);
    let count = ui.logs.borrow().len();
    ui.log_count.set_text(&format!("共 {count} 条"));
    let toggle_label = if ui.log_open.get() { "▾ 收起日志".to_string() } else { format!("▸ 展开日志（{count}）") };
    ui.log_toggle.set_label(&toggle_label);
}
/// 全量重渲染日志文本（环形截断后保持视图与缓冲一致），滚动停在最新一行。
pub(crate) fn render_logs(ui: &Ui) {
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
        buffer.apply_tag_by_name(tag, &start, &end);
    }
    let mut end = buffer.end_iter();
    ui.log_view.scroll_to_iter(&mut end, 0.0, true, 0.0, 1.0);
}
/// 日志区折叠/展开：Revealer 滑动过渡（界面流畅）；展开时恢复记忆高度（夹取区间内）；
/// 收起后面板隐藏但缓冲保留，展开即回显。open=None 时取反当前态（按钮行为）。
pub(crate) fn toggle_log_panel(ui: &Ui, open: Option<bool>) {
    let next = open.unwrap_or(!ui.log_open.get());
    ui.log_open.set(next);
    if next {
        ui.log_revealer.set_visible(true);
    }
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
    set_bar_status(
        ui,
        if next {
            "日志区已展开：拖拽顶部手柄调整高度，折叠后内容保留"
        } else {
            "日志区已收起：日志内容保留，可随时展开"
        },
    );
}
/// 状态栏左侧常驻摘要：连接态 / 当前页 / 最近操作的单一展示位（单行超长省略）。
/// 状态栏文案：连接摘要常驻前缀（已连接 {服务名} · {地址} / 未连接），其后跟本次操作/页面状态。
pub(crate) fn set_bar_status(ui: &Ui, text: &str) {
    let summary = ui.connection_summary.borrow();
    let composed = if summary.is_empty() { text.to_string() } else { format!("{summary}｜{text}") };
    ui.bar_status.set_text(&composed);
}
pub(crate) fn selected_categories(ui: &Ui) -> Vec<String> {
    ui.categories.borrow().iter().filter(|(_, button)| button.is_active()).map(|(id, _)| id.clone()).collect()
}
/// 标签筛选输入解析（V11）：逗号/顿号分隔，trim 去空；去重保序（同标签重复输入只生效一次）。
pub(crate) fn parse_tag_filter(ui: &Ui) -> Vec<String> {
    let mut tags: Vec<String> = Vec::new();
    // The server de-duplicates tag names case-insensitively (MuseTagAdmin.resolveTagFilterGroups) while still
    // looking the tag up case-sensitively. The client must use the same de-duplication rule, otherwise two spellings
    // of one tag reach the server, the server silently drops one, and the "最多 N 个标签" limit counts the duplicate
    // the client kept. Matching the server rule keeps the two ends consistent.
    let mut seen: Vec<String> = Vec::new();
    for tag in ui.tag_filter.text().split([',', '，', '、']).map(str::trim).filter(|tag| !tag.is_empty()) {
        let key = tag.to_lowercase();
        if seen.iter().any(|existing| existing == &key) {
            continue;
        }
        seen.push(key);
        tags.push(tag.to_string());
    }
    tags
}
/// 分类显示名：来自 bootstrap 的数据库分类；未知分类回退为 ID 本身。
pub(crate) fn category_display(ui: &Ui, id: &str) -> String {
    ui.catalog.borrow().iter().find(|category| category.id == id).map(|category| category.label.clone()).unwrap_or_else(|| id.to_string())
}
pub(crate) fn category_icon(ui: &Ui, id: &str) -> String {
    ui.catalog.borrow().iter().find(|category| category.id == id).map(|category| category.icon.clone()).unwrap_or_else(|| "✦".to_string())
}
/// 分类内容属性：fiction 用人设六档案标题，其余（real）用写实六档案标题；未知分类回退 real。
pub(crate) fn category_kind(ui: &Ui, id: &str) -> String {
    ui.catalog
        .borrow()
        .iter()
        .find(|category| category.id == id)
        .map(|category| if category.content_kind.is_empty() { "real".to_string() } else { category.content_kind.clone() })
        .unwrap_or_else(|| "real".to_string())
}

pub(crate) fn load_projects(ui: &Rc<Ui>) {
    let client = match client(ui) {
        Ok(value) => value,
        Err(error) => {
            ui.status.set_text(&error);
            return;
        }
    };
    run_bg(move || client.projects(), {
        let ui = ui.clone();
        move |result: Result<Vec<muse_core::Project>, _>| match result {
            Ok(projects) => {
                // 同步缓存：当前工程行 Popover 的工程列表与项目页共用 projects_cache（连接即装，不依赖先进工作台）。
                *ui.projects_cache.borrow_mut() = projects.clone();
                let pending = ui.project_pending_select.borrow_mut().take();
                // D6 归档即冻结语境：语境延续分支与自动选择分支都不落 ARCHIVED 工程——
                // 当前工程在他端被归档后重载时强制退出语境，而不是继续带着已冻结工程抽卡。
                let chosen = pending
                    .as_deref()
                    .and_then(|id| projects.iter().position(|project| project.id == id))
                    .or_else(|| {
                        ui.active_project
                            .borrow()
                            .as_ref()
                            .and_then(|(id, _)| projects.iter().position(|project| &project.id == id && project.status != "ARCHIVED"))
                    })
                    .or_else(|| projects.iter().position(|project| project.status != "ARCHIVED"));
                match chosen {
                    Some(position) => {
                        let project = projects[position].clone();
                        *ui.active_project.borrow_mut() = Some((project.id.clone(), project.name.clone()));
                    }
                    None => {
                        *ui.active_project.borrow_mut() = None;
                    }
                }
                sync_active_purpose_to_project(&ui);
                // 设置页「已归档工程」区块随工程缓存刷新（恢复入口的可见性随归档状态变化）。
                crate::ui_projects::render_archived_projects(&ui);
                refresh_project_context(&ui);
                refresh_purpose_chips(&ui);
            }
            Err(error) => ui.status.set_text(&format!("项目加载失败：{error}")),
        }
    });
}

/// 刷新当前工程呈现（切换器移除后）：① 顶栏当前工程名；② 抽卡页目的 chips（按当前工程过滤）。
/// 无工程 → 顶栏与目的区都给明确引导（抽卡必有工程），不静默放空。
/// 无工程 → 上下文行与目的分区都给明确引导（Q3 抽卡必有工程），不静默放空。
pub(crate) fn refresh_project_context(ui: &Rc<Ui>) {
    render_project_label(ui);
    render_draw_purposes(ui);
}

/// 顶栏当前工程渲染（纯文本标签：工程切换器已按用户要求移除，2026-12-06）：
/// 有工程 → 「工程名 · N 个目的」；无工程 → 「尚未选择工程」（引导去设置页新建）。
pub(crate) fn render_project_label(ui: &Rc<Ui>) {
    match ui.active_project.borrow().clone() {
        Some((_, name)) => {
            let count = ui
                .purposes_cache
                .borrow()
                .iter()
                .filter(|purpose| purpose.project_id.as_deref() == ui.active_project.borrow().as_ref().map(|(id, _)| id.as_str()))
                .count();
            ui.project_label.set_text(&format!("{name} · {count} 个目的"));
        }
        None => ui.project_label.set_text("尚未选择工程"),
    }
}

// 抽卡目的域的管理面板（列表/新建/编辑/停用/删除）已拆至 ui_purpose.rs（规则 22 尺寸治理）。

pub(crate) fn create_project_page(ui: &Rc<Ui>) {
    let name = ui.new_project_name.text().trim().to_string();
    if name.is_empty() {
        ui.settings_status.set_text("项目名称不能为空。");
        return;
    }
    let client = match client(ui) {
        Ok(value) => value,
        Err(error) => {
            ui.settings_status.set_text(&error);
            return;
        }
    };
    let input = muse_core::ProjectInput { name: name.clone(), description: None };
    run_bg(move || client.create_project(&input), {
        let ui = ui.clone();
        move |result: Result<muse_core::Project, _>| match result {
            Ok(project) => {
                ui.new_project_name.set_text("");
                ui.settings_status
                    .set_text(&format!("项目「{}」已创建并设为当前工程；在抽卡页目的的「管理目的」面板为它配置词条集合。", project.name));
                append_log(&ui, LogLevel::Success, &format!("项目「{}」已创建", project.name));
                *ui.project_pending_select.borrow_mut() = Some(project.id.clone());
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

/// 装载抽卡目的（P1）：拉取全量目的 → 缓存 → 按当前工程过滤渲染抽卡页 chips（项目上下文由 load_projects 维护）。
pub(crate) fn load_purposes(ui: &Rc<Ui>) {
    let purposes_client = match client(ui) {
        Ok(value) => value,
        Err(error) => {
            ui.status.set_text(&error);
            return;
        }
    };
    run_bg(move || purposes_client.purposes(), {
        let ui = ui.clone();
        move |result: Result<Vec<muse_core::Purpose>, _>| match result {
            Ok(purposes) => {
                *ui.purposes_cache.borrow_mut() = purposes.clone();
                render_draw_purposes(&ui);
                if ui.purpose_manage_revealer.reveals_child() {
                    render_purpose_manage_list(&ui);
                }
                // 侧栏「当前工程 · N 个目的」读 purposes_cache：load_projects/load_purposes 并行异步，
                // 若 projects 先完成，侧栏会按当时空缓存渲染 0——purposes 后到后必须回刷（§60 竞态修复）。
                render_project_label(&ui);
            }
            Err(error) => ui.status.set_text(&format!("目的加载失败：{error}")),
        }
    });
}

// 抽卡页「抽卡目的」子面板渲染（0.4.0 回归抽卡页）：只列当前工程（创作工程）下的目的，
// 纵向 chips 按名称排序；标题动态标注项目范围（「抽卡目的 · {项目名}」）——目的归属哪个工程
// 一眼可辨；无项目/无目的时分别引导（不静默放行无归属抽卡）。
// 抽卡目的域的 chips/表单/保存已拆至 ui_purpose.rs（规则 22 尺寸治理）；use 见文件头。
// ---- 词条偏好（V9）：列表 / 启用切换 / 删除 / 页内表单保存 ----

/// 词条偏好域已拆至 ui_prefs.rs（规则 22 尺寸治理）；use 见文件头。
/// 用 bootstrap 数据重建分类 chips 并应用业务上限。
pub(crate) fn apply_bootstrap(ui: &Ui, bootstrap: &Bootstrap) {
    *ui.catalog.borrow_mut() = bootstrap.categories.clone();
    *ui.category_fields.borrow_mut() = bootstrap.category_fields.clone();
    // 业务设置快照：设置页「服务端业务配置（只读）」的数据源。
    *ui.bootstrap_settings.borrow_mut() = bootstrap.settings.iter().map(|(key, value)| (key.clone(), *value)).collect();
    // 抽卡历史备注上限（反硬编码：改库即时生效，桌面端不再写死 500）。
    // 缺键按缺省兜底并显式告警（不静默假装成服务端配置）——服务端同键缺失时会在写备注时拒绝。
    let note_max = bootstrap.settings.get("history.note.max.length").copied().unwrap_or_else(|| {
        append_log(ui, LogLevel::Warn, "bootstrap 未下发 history.note.max.length：备注输入框暂用 500 字上限（服务端写入仍以其库值为准）");
        500
    });
    // 词条档案单字段上限（V16：material.archive.field.max.length，服务端与客户端同键）。
    let archive_max = bootstrap.settings.get("material.archive.field.max.length").copied().unwrap_or_else(|| {
        append_log(
            ui,
            LogLevel::Warn,
            "bootstrap 未下发 material.archive.field.max.length：档案输入框暂用 500 字上限（服务端写入仍以其库值为准）",
        );
        500
    });
    if ui.settings_built.get() {
        render_settings_server_list(ui);
    }
    // 首次连接回填本机保存的抽卡默认值（重连不覆盖用户手动改动）。
    apply_ui_prefs(ui);
    while let Some(child) = ui.category_flow.first_child() {
        ui.category_flow.remove(&child);
    }
    ui.categories.borrow_mut().clear();
    for (index, category) in bootstrap.categories.iter().enumerate() {
        let button = gtk::ToggleButton::with_label(&format!("{} {}", category.icon, category.label));
        button.set_active(index < 3);
        button.add_css_class("chip");
        button.set_tooltip_text(Some(&format!(
            "{}；内置 {}，联网缓存 {}",
            category.description, category.builtin_count, category.cached_count
        )));
        button.connect_toggled({
            let ui = ui.clone();
            move |toggled| {
                if toggled.is_active() && ui.active_purpose_id.borrow().is_some() {
                    *ui.active_purpose_id.borrow_mut() = None;
                    for other in ui.scenes.borrow().iter() {
                        if other.is_active() {
                            other.set_active(false);
                        }
                    }
                    ui.status.set_text("已切换到按分类抽卡；如需按目的抽卡请重新选择目的。");
                }
            }
        });
        ui.category_flow.insert(&button, -1);
        ui.categories.borrow_mut().push((category.id.clone(), button));
    }
    // 缺键口径与 CLI 对齐（迁移序列定稿 §5.4：缺键显式失败，不得静默兜底成合法缺省）：
    // 桌面端不能像 CLI 那样直接失败（会挡住整个 UI），但必须把「配置缺失」告诉用户，而不是伪装成正常缺省。
    let mut missing_settings: Vec<&str> = Vec::new();
    let required = ["draw.count.min", "draw.count.max", "draw.categories.max"];
    for key in required {
        if !bootstrap.settings.contains_key(key) {
            missing_settings.push(key);
        }
    }
    if !missing_settings.is_empty() {
        let message = format!("服务端未下发抽卡区间（{}）：当前按应用缺省显示，请在 muse_setting 补齐后重连", missing_settings.join(" / "));
        append_log(ui, LogLevel::Warn, &message);
        ui.status.set_text(&message);
    }
    let max_count = bootstrap.settings.get("draw.count.max").copied().unwrap_or(20).max(1) as f64;
    ui.count.set_range(1.0, max_count);
    if ui.count.value() > max_count {
        ui.count.set_value(max_count);
    }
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
        note_max_length: note_max.max(1) as u32,
        archive_field_max_length: archive_max.max(1) as u32,
        // The material name limit is the server's single source of truth (material.name.max.length): the form
        // must not keep a hard-coded 120 or the client would reject what the server would accept.
        material_name_max_length: bootstrap.settings.get("material.name.max.length").copied().unwrap_or(120).clamp(1, 255) as u32,
        material_tag_max_length: bootstrap.settings.get("material.tag.max.length").copied().unwrap_or(24).clamp(1, 100) as u32,
        preference_name_max_length: bootstrap.settings.get("preference.name.max.length").copied().unwrap_or(80).clamp(1, 200) as u32,
        project_name_max_length: bootstrap.settings.get("project.name.max.length").copied().unwrap_or(80).clamp(1, 200) as u32,
        purpose_name_max_length: bootstrap.settings.get("purpose.name.max.length").copied().unwrap_or(80).clamp(1, 200) as u32,
        material_tags_max_count: bootstrap.settings.get("material.tags.max.count").copied().unwrap_or(8).clamp(0, 32) as u32,
        preference_selector_max_entries: bootstrap.settings.get("preference.selector.max.entries").copied().unwrap_or(200).clamp(1, 2000)
            as u32,
        material_summary_min_length: bootstrap.settings.get("material.summary.min.length").copied().unwrap_or(20).clamp(0, 500) as u32,
        material_summary_max_length: bootstrap.settings.get("material.summary.max.length").copied().unwrap_or(2000).clamp(100, 20000)
            as u32,
        // The server rejects a purpose that links more terms than purpose.terms.max allows (MuseService.validatedTerms);
        // reading the same key here lets the client say so before the request instead of after the rejection.
        purpose_terms_max: bootstrap.settings.get("purpose.terms.max").copied().unwrap_or(200).clamp(1, 1000) as u32,
        // The server rejects an oversized import batch (MuseMaterialAdmin.importMaterials); reading the same key here
        // lets the client say so before uploading the file.
        material_import_batch_max: bootstrap.settings.get("material.import.batch.max").copied().unwrap_or(1000).clamp(1, 10000) as u32,
    };
    // The name inputs live on other pages and were built before the service answered, so their limits are
    // replaced here with the values the server actually sent (反硬编码：改库即时生效，三端口径一致)。
    ui.pref_name.set_max_length(ui.limits.borrow().preference_name_max_length as i32);
    ui.purpose_name.set_max_length(ui.limits.borrow().purpose_name_max_length as i32);
    ui.new_project_name.set_max_length(ui.limits.borrow().project_name_max_length as i32);
}
pub(crate) fn connect_service(ui: &Rc<Ui>) {
    let client = match client(ui) {
        Ok(value) => value,
        Err(error) => {
            ui.status.set_text(&error);
            return;
        }
    };
    ui.status.set_text("正在连接独立 Muse 服务…");
    append_log(ui, LogLevel::Info, &format!("正在连接 {} …", ui.server.text()));
    // 健康检查与 bootstrap 同批完成：/health 的 service 名供状态栏与设置页常驻显示
    // （状态栏左侧常驻「已连接 {服务名} · {地址}」，用户随时知道当前连的是哪台服务）。
    run_bg(move || client.health().and_then(|health| client.bootstrap().map(|bootstrap| (health, bootstrap))), {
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
                ui.status.set_text(&format!(
                    "连接成功：{} 个素材分类就绪；当前工程见顶栏右上角，选目的或分类后点左下方「随机抽卡」开始。",
                    count
                ));
                set_bar_status(&ui, "灵感抽卡：连接成功，分类与素材池就绪");
                // 连接成功 ⇒ 隐藏重试入口（需求 FUNC-07②：失败才给重试入口）。
                ui.conn_retry_btn.set_visible(false);
                append_log(
                    &ui,
                    LogLevel::Success,
                    &format!("连接成功：{} 个素材分类就绪（服务 {}，设置键与档案字段定义已下发）", count, name),
                );
            }
            Err(error) => {
                *ui.service_name.borrow_mut() = None;
                *ui.connection_detail.borrow_mut() = String::new();
                *ui.connection_summary.borrow_mut() = "未连接".to_string();
                ui.conn_status_label.set_text(&format!("未连接：{error}"));
                ui.status.set_text(&format!("连接失败：{error}"));
                set_bar_status(&ui, "请检查服务地址与令牌后重试");
                // 连接失败 ⇒ 显示重试入口（需求 FUNC-07② / 原型 H9「连接失败给重试入口」）。
                ui.conn_retry_btn.set_visible(true);
                append_log(&ui, LogLevel::Error, &format!("连接失败：{error}"));
            }
        }
    });
}

type MenuItems = Vec<(&'static str, Rc<dyn Fn()>)>;

pub(crate) fn attach_context_menu(target: &impl gtk::prelude::IsA<gtk::Widget>, items: MenuItems) {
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
        item.connect_clicked(move |_| {
            menu_for_item.popdown();
            action();
        });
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

/// 顶栏 + 页签 + 当前工程行 + 设置入口（0.4.0 IA）：只创建控件不挂 root，
/// 挂载顺序由 build() 决定（root.append 在组装处）。2026-12-07 自 build() 切出（规则 22 控件群）。
#[allow(clippy::type_complexity)]
pub(crate) fn build_topbar_tabs(
) -> (gtk::Box, gtk::Entry, gtk::PasswordEntry, gtk::Button, gtk::Box, gtk::Button, gtk::Button, gtk::Label, gtk::Button) {
    // 顶栏（重设计）：左 = 应用身份；右 = [项目切换 MenuButton][⚙ 设置]。
    // 服务连接与新建工程迁入「设置」页（应用级配置与抽卡主流程分离，0.4.0 IA）：
    // 顶栏只保留一级语境（当前工程）与应用设置入口，不再收纳表单。
    let topbar = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    topbar.add_css_class("topbar");
    let brand = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    brand.set_hexpand(true);
    let title = gtk::Label::new(Some("Hermitix Muse · 灵感抽卡"));
    title.add_css_class("topbar-title");
    title.set_halign(gtk::Align::Start);
    brand.append(&title);
    topbar.append(&brand);

    // 服务连接表单（迁入设置页）：控件在此创建、启动即参与自动连接（client(ui) 读其值），
    // 但父容器挂载在设置页构建时完成（GTK 允许延迟挂载），顶栏不再承载。
    let server = gtk::Entry::new();
    // The address and token come from the environment when set, so the desktop client matches the CLI (which reads
    // MUSE_SERVER_URL / MUSE_TOKEN) and the user does not have to retype them on every launch. The fields stay
    // editable: the environment only supplies the initial value.
    server.set_text(&std::env::var("MUSE_SERVER_URL").unwrap_or_else(|_| "http://127.0.0.1:18765".to_string()));
    server.set_hexpand(true);
    server.set_tooltip_text(Some("独立 hermitix-muse 服务地址（可用 MUSE_SERVER_URL 设置默认值）"));
    crate::ui_shortcuts::accessible_name(&server, "服务端地址");
    let token = gtk::PasswordEntry::new();
    token.set_text(&std::env::var("MUSE_TOKEN").unwrap_or_else(|_| "muse-dev-token".to_string()));
    token.set_show_peek_icon(true);
    token.set_tooltip_text(Some("服务端 MUSE_API_TOKEN"));
    let connect = gtk::Button::with_label("连接服务");
    connect.add_css_class("btn-soft");

    // 页面导航（0.4.0 去侧栏）：只有两个主入口——灵感抽卡（主流程）与词条管理（数据维护），
    // 收成顶栏下方一行页签（0.4.0 去侧栏）：灵感抽卡 + 词条管理两个主入口。
    // （工程切换器与项目工作台已于 2026-12-06 按用户要求移除）
    let page_tabs = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    page_tabs.add_css_class("page-tabs");
    let tab_draw = page_tab_item("✨", "灵感抽卡");
    let tab_manage = page_tab_item("📚", "词条管理");
    for tab in [&tab_draw, &tab_manage] {
        page_tabs.append(tab);
    }
    // 当前工程行（顶栏右上角，纯文本）：工程切换器与项目工作台已按用户要求移除——
    // 顶栏只常驻显示当前工程名（启动自动选中首个未归档工程；新建工程在设置页）。
    let project_label = gtk::Label::new(Some("载入中…"));
    project_label.add_css_class("topbar-project");
    project_label.set_valign(gtk::Align::Center);
    project_label.set_tooltip_text(Some("当前创作工程：启动时自动选中首个未归档工程；新建见「设置」页"));
    topbar.append(&project_label);
    let settings_btn = gtk::Button::with_label("⚙ 设置");
    settings_btn.add_css_class("topbar-toggle");
    settings_btn.set_valign(gtk::Align::Center);
    settings_btn.set_tooltip_text(Some("打开设置：服务连接与新建创作工程"));
    topbar.append(&settings_btn);
    (topbar, server, token, connect, page_tabs, tab_draw, tab_manage, project_label, settings_btn)
}

/// 底部日志区 + 状态栏 + 拖拽调高（自 build() 切出的控件群；root 挂载在函数内完成，
/// 返回值仅供 Ui 构造与回调挂接使用）。2026-12-07（规则 22 控件群第二刀）。
#[allow(clippy::type_complexity)]
pub(crate) fn build_log_area(
    root: &gtk::Box,
    window: &gtk::ApplicationWindow,
) -> (
    Rc<std::cell::Cell<bool>>,
    Rc<std::cell::Cell<i32>>,
    Rc<RefCell<Vec<LogEntry>>>,
    gtk::TextView,
    gtk::Label,
    gtk::Button,
    gtk::Revealer,
    gtk::Label,
    gtk::Button,
    gtk::Box,
    gtk::Button,
) {
    // 底部日志区：主内容之下、状态栏之上。折叠 = 状态栏小按钮切 Revealer（内容保留）；
    // 调高 = 日志面板顶部手柄拖拽（GtkGestureDrag，夹取 LOG_MIN_HEIGHT..窗口 3/5）。
    let log_open = Rc::new(std::cell::Cell::new(false));
    let log_height = Rc::new(std::cell::Cell::new(LOG_DEFAULT_HEIGHT));
    let logs = Rc::new(RefCell::new(Vec::new()));
    let log_view = gtk::TextView::new();
    log_view.set_editable(false);
    crate::ui_shortcuts::accessible_name(&log_view, "日志区");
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
        .hexpand(true)
        .vexpand(true)
        .child(&log_view)
        .build();
    // 拖拽手柄：常驻可见的细条（居中糖果条暗示可拖拽），拖拽只改高度、不触发布局重排。
    let grip = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    grip.add_css_class("log-grip");
    grip.set_height_request(10);
    grip.set_cursor_from_name(Some("ns-resize"));
    grip.set_tooltip_text(Some("拖拽调整日志区高度"));
    let log_head = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let log_title = gtk::Label::new(Some("运行日志"));
    log_title.add_css_class("config-label");
    log_title.set_halign(gtk::Align::Start);
    let log_count = gtk::Label::new(Some("共 0 条"));
    log_count.add_css_class("dim-label");
    let log_clear = gtk::Button::with_label("清空");
    log_clear.add_css_class("tool-btn");
    log_clear.set_tooltip_text(Some("清空当前日志缓冲（不影响抽卡历史与库内数据）"));
    log_head.append(&log_title);
    log_head.append(&log_count);
    log_head.append(&log_clear);
    log_title.set_hexpand(true);
    let log_panel = gtk::Box::new(gtk::Orientation::Vertical, 4);
    log_panel.add_css_class("logpanel");
    log_panel.set_height_request(LOG_DEFAULT_HEIGHT);
    log_panel.append(&grip);
    log_panel.append(&log_head);
    log_panel.append(&log_scroll);
    let log_revealer = gtk::Revealer::new();
    log_revealer.set_transition_type(gtk::RevealerTransitionType::SlideUp);
    log_revealer.set_reveal_child(false);
    log_revealer.set_child(Some(&log_panel));
    // 收起态不占位（修复「抽卡页下方大片空白」）：GTK4 Revealer 收起后仍按子件 height_request 占位，
    // 故初始即隐藏；转场结束（child-revealed=false）后再次隐藏，展开前先置可见。
    log_revealer.set_visible(false);
    log_revealer.connect_notify(Some("child-revealed"), |rev, _| {
        if !rev.is_child_revealed() {
            rev.set_visible(false);
        }
    });
    root.append(&log_revealer);

    // 底部状态栏：左=常驻状态摘要（单行省略号），右=日志折叠小按钮（展开/收起文案明确）。
    let statusbar = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    statusbar.add_css_class("statusbar");
    let bar_status = gtk::Label::new(Some("就绪：启动后自动连接本地服务"));
    bar_status.add_css_class("statusbar-text");
    bar_status.set_halign(gtk::Align::Start);
    bar_status.set_hexpand(true);
    bar_status.set_max_width_chars(96);
    bar_status.set_ellipsize(pango::EllipsizeMode::End);
    // 连接失败时的重试入口（需求 FUNC-07② / 原型 H9）：默认隐藏，连接失败才出现。
    let conn_retry_btn = gtk::Button::with_label("↻ 重试连接");
    conn_retry_btn.add_css_class("tool-btn");
    conn_retry_btn.set_tooltip_text(Some("重新连接服务端（地址或令牌改好后点这里）"));
    conn_retry_btn.set_visible(false);
    statusbar.append(&conn_retry_btn);
    let log_toggle = gtk::Button::new();
    log_toggle.add_css_class("tool-btn");
    log_toggle.set_label("▸ 展开日志（0）");
    log_toggle.set_tooltip_text(Some("展开/收起运行日志；收起后内容保留。展开后拖拽日志区顶部手柄可调整高度。"));
    statusbar.append(&bar_status);
    statusbar.append(&log_toggle);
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
    (log_open, log_height, logs, log_view, log_count, log_clear, log_revealer, bar_status, log_toggle, log_panel, conn_retry_btn)
}

// 2026-12-12：客户端原先按区分大小写去重，服务端按忽略大小写去重 ⇒ 两端口径不一致
// （同一标签的两种拼写会被客户端保留、服务器丢弃，且上限检查按原始数量算 ⇒ 可能误拒）。

#[cfg(test)]
mod tests {
    /// 纯解析（与 UI 解耦）：与 ui_shell::parse_tag_filter 同一口径。
    fn parse_tags(text: &str) -> Vec<String> {
        let mut tags: Vec<String> = Vec::new();
        let mut seen: Vec<String> = Vec::new();
        for tag in text.split([',', '，', '、']).map(str::trim).filter(|tag| !tag.is_empty()) {
            let key = tag.to_lowercase();
            if seen.iter().any(|existing| existing == &key) {
                continue;
            }
            seen.push(key);
            tags.push(tag.to_string());
        }
        tags
    }

    /// 正例：三种分隔符都识别，前后空白去掉，空项丢弃。
    #[test]
    fn parses_all_three_separators_and_trims() {
        assert_eq!(parse_tags("剑，枪, 刀"), vec!["剑", "枪", "刀"]);
        assert_eq!(parse_tags("剑、枪"), vec!["剑", "枪"]);
        assert_eq!(parse_tags("  剑  ,,\t枪\n"), vec!["剑", "枪"]);
    }

    /// 反例：同一标签的两种大小写只保留一个（与服务端忽略大小写去重一致）。
    #[test]
    fn deduplicates_case_insensitively_like_the_server() {
        assert_eq!(parse_tags("Sword,sword"), vec!["Sword"]);
        assert_eq!(parse_tags("剑,剑"), vec!["剑"]);
    }

    /// 正例：保留首次出现的拼写与顺序（服务端查名区分大小写，首拼写决定能否命中）。
    #[test]
    fn keeps_first_spelling_and_order() {
        assert_eq!(parse_tags("刀,剑,刀"), vec!["刀", "剑"]);
    }

    /// 边界：空输入与纯分隔符都得到空列表（不产生空标签）。
    #[test]
    fn empty_input_yields_no_tags() {
        assert!(parse_tags("").is_empty());
        assert!(parse_tags(" , ，、 ").is_empty());
    }
}
