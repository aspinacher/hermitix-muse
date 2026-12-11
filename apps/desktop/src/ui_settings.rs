//! 设置页域：应用级配置四卡（服务连接/抽卡默认值/新建工程/服务端业务只读配置）+
//! 本机偏好保存/恢复/回填。2026-12-07 自 ui.rs 拆出（规则 22：单文件 ≤800 行）。
//! ui.rs 经 use 引用；原位置留指针。

use std::rc::Rc;

use crate::ui::LogLevel;
use crate::ui::Ui;
use crate::ui_css::install_css;
use crate::ui_draw::apply_card_layout;
use crate::ui_shell::append_log;
use crate::ui_shell::{create_project_page, labeled, scrolled};
use gtk::prelude::*;

/// 设置页（0.4.0 IA 重设计）：应用级配置 = 四张功能卡——
/// ① 服务连接（地址/令牌/连接 + 当前连接状态行，含健康态）；
/// ② 抽卡默认值（轮数/格式/布局，写入本机配置，下次启动回填抽卡页）；
/// ③ 新建工程（创建即设为当前工程）；
/// ④ 服务端业务配置（bootstrap settings 只读一览，调整以数据库为准）。
/// 首次进入时惰性装配（与项目页同款）。
pub(crate) fn build_settings_page(ui: &Rc<Ui>) {
    let page = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let header = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    header.add_css_class("settings-header");
    let head_text = gtk::Box::new(gtk::Orientation::Vertical, 2);
    let title = gtk::Label::new(Some("⚙ 设置"));
    title.add_css_class("settings-header-title");
    title.set_halign(gtk::Align::Start);
    let sub = gtk::Label::new(Some("应用级配置：服务连接、抽卡默认值与工程创建；业务参数以服务端数据库为准（只读）"));
    sub.add_css_class("settings-header-sub");
    sub.set_halign(gtk::Align::Start);
    sub.set_wrap(true);
    sub.set_hexpand(true);
    head_text.append(&title);
    head_text.append(&sub);
    header.append(&head_text);
    page.append(&header);

    let body = gtk::Box::new(gtk::Orientation::Vertical, 10);
    body.add_css_class("settings-body");

    // 卡 1：服务连接（自顶栏迁入）。状态行 = 当前连接的服务名 · 地址 · 健康态（与状态栏同源）。
    let conn_card = gtk::Box::new(gtk::Orientation::Vertical, 8);
    conn_card.add_css_class("panel-card");
    let conn_title = gtk::Label::new(Some("服务连接"));
    conn_title.add_css_class("draw-group-title");
    conn_title.set_halign(gtk::Align::Start);
    conn_card.append(&conn_title);
    // 装载时按已建立的连接回填（设置页可能晚于启动自动连接很久才首次打开）。
    let detail = ui.connection_detail.borrow().clone();
    let conn_text = if detail.is_empty() {
        "尚未连接：启动时已尝试自动连接；失败时请检查下方服务地址与令牌后重连。".to_string()
    } else {
        format!("当前连接：{detail}")
    };
    ui.conn_status_label.set_text(&conn_text);
    ui.conn_status_label.add_css_class("dim-label");
    ui.conn_status_label.set_halign(gtk::Align::Start);
    ui.conn_status_label.set_wrap(true);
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
    defaults_title.add_css_class("draw-group-title");
    defaults_title.set_halign(gtk::Align::Start);
    defaults_card.append(&defaults_title);
    let defaults_hint =
        gtk::Label::new(Some("保存后写入本机配置，下次启动（连接成功时）自动回填抽卡页；未保存的项用应用缺省。轮数夹取在服务端区间内。"));
    defaults_hint.add_css_class("dim-label");
    defaults_hint.set_wrap(true);
    defaults_hint.set_halign(gtk::Align::Start);
    defaults_card.append(&defaults_hint);
    // 控件初值 = 已保存偏好（无则应用缺省 3 / Markdown / 单列）。
    let prefs = ui.prefs.borrow().clone();
    let limits = ui.limits.borrow();
    let rounds_initial = prefs.default_rounds.unwrap_or(3).clamp(limits.min_count.max(1), limits.max_count.max(1));
    ui.pref_rounds.set_range(limits.min_count.max(1) as f64, limits.max_count.max(1) as f64);
    ui.pref_rounds.set_value(rounds_initial as f64);
    ui.pref_rounds.set_tooltip_text(Some("抽卡页「组合轮数」的缺省值"));
    ui.pref_format.set_selected(match prefs.normalized_format() {
        Some("json") => 1,
        Some("text") => 2,
        _ => 0,
    });
    ui.pref_format.set_tooltip_text(Some("抽卡页「输出格式」的缺省值"));
    crate::ui_shortcuts::accessible_name(&ui.pref_format, "默认输出格式");
    ui.pref_layout.set_selected(prefs.default_layout.unwrap_or(0).min(2));
    ui.pref_layout.set_tooltip_text(Some("抽卡结果区「卡片布局」的缺省值"));
    crate::ui_shortcuts::accessible_name(&ui.pref_layout, "默认布局");
    ui.pref_theme.set_selected(if prefs.theme.as_deref() == Some("dark") { 1 } else { 0 });
    ui.pref_theme.set_tooltip_text(Some("界面主题：浅色 / 深色；切换立即生效并记住（本机）"));
    crate::ui_shortcuts::accessible_name(&ui.pref_theme, "主题");
    let defaults_row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    defaults_row.append(&labeled("默认轮数", &ui.pref_rounds));
    defaults_row.append(&labeled("默认格式", &ui.pref_format));
    defaults_row.append(&labeled("默认布局", &ui.pref_layout));
    defaults_row.append(&labeled("界面主题", &ui.pref_theme));
    defaults_card.append(&defaults_row);
    let defaults_actions = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let save_prefs_btn = gtk::Button::with_label("保存默认值");
    save_prefs_btn.add_css_class("btn-primary");
    let restore_prefs_btn = gtk::Button::with_label("恢复缺省");
    restore_prefs_btn.add_css_class("btn-soft");
    defaults_actions.append(&save_prefs_btn);
    defaults_actions.append(&restore_prefs_btn);
    defaults_actions.append(&ui.settings_prefs_status);
    defaults_card.append(&defaults_actions);
    ui.settings_prefs_status.add_css_class("dim-label");
    ui.settings_prefs_status.set_halign(gtk::Align::Start);
    ui.settings_prefs_status.set_wrap(true);
    ui.settings_prefs_status.set_hexpand(true);
    if let Some(damage) = &ui.prefs_damage {
        // 偏好文件损坏：必须让用户看见（QLT-02 静默失败 0 例），并给出「怎么办」。
        ui.settings_prefs_status.set_text(damage);
        append_log(ui, LogLevel::Warn, damage);
    } else if prefs == crate::prefs::UiPrefs::default() {
        ui.settings_prefs_status.set_text("尚未保存默认值：当前用应用缺省（轮数 3 · Markdown · 单列）。");
    }
    body.append(&defaults_card);

    // 主题切换即生效：热替换 CSS 并立即写入本机偏好（不用点「保存默认值」）。
    ui.pref_theme.connect_selected_notify({
        let ui = ui.clone();
        move |dropdown| {
            let dark = dropdown.selected() == 1;
            install_css(dark);
            let mut prefs = ui.prefs.borrow().clone();
            prefs.theme = Some(if dark { "dark".to_string() } else { "light".to_string() });
            match prefs.save() {
                Ok(path) => {
                    ui.settings_prefs_status.set_text(&format!(
                        "已切换{}主题并记住（{}）。",
                        if dark { "深色" } else { "浅色" },
                        path.display()
                    ));
                    append_log(&ui, LogLevel::Success, &format!("界面主题切换为{}", if dark { "深色" } else { "浅色" }));
                }
                Err(error) => {
                    ui.settings_prefs_status.set_text(&format!("主题已切换，但记住失败：{error}"));
                    append_log(&ui, LogLevel::Warn, &format!("主题切换生效但持久化失败：{error}"));
                }
            }
        }
    });

    // 卡 3：服务端业务配置（只读）：bootstrap settings → key/value 行，按 key 排序。
    let server_card = gtk::Box::new(gtk::Orientation::Vertical, 8);
    server_card.add_css_class("panel-card");
    let server_title = gtk::Label::new(Some("服务端业务配置（只读）"));
    server_title.add_css_class("draw-group-title");
    server_title.set_halign(gtk::Align::Start);
    server_card.append(&server_title);
    let server_hint = gtk::Label::new(Some("来自服务端数据库（muse_setting），实时生效；修改请在库内调整，客户端不提供写入口。"));
    server_hint.add_css_class("dim-label");
    server_hint.set_wrap(true);
    server_hint.set_halign(gtk::Align::Start);
    server_card.append(&server_hint);
    let server_scroll = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vscrollbar_policy(gtk::PolicyType::Automatic)
        .min_content_height(160)
        .vexpand(true)
        .child(&ui.settings_server_list)
        .build();
    server_card.append(&server_scroll);
    render_settings_server_list(ui);
    body.append(&server_card);

    // 卡 4：新建工程（自项目工作台创建卡迁入）。创建成功即设为当前工程并联动抽卡页。
    let create_card = gtk::Box::new(gtk::Orientation::Vertical, 8);
    create_card.add_css_class("panel-card");
    let create_title = gtk::Label::new(Some("新建工程"));
    create_title.add_css_class("draw-group-title");
    create_title.set_halign(gtk::Align::Start);
    create_card.append(&create_title);
    let create_hint =
        gtk::Label::new(Some("一个工程聚合多个抽卡目的；抽卡必须发生在创作工程内。创建后可在抽卡页「管理目的」面板配置词条集合。"));
    create_hint.add_css_class("dim-label");
    create_hint.set_wrap(true);
    create_hint.set_halign(gtk::Align::Start);
    create_card.append(&create_hint);
    let create_row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    // The project name limit comes from the server (project.name.max.length).
    let project_name_max = ui.limits.borrow().project_name_max_length;
    ui.new_project_name.set_placeholder_text(Some(&format!("新项目名称（最多 {project_name_max} 字）")));
    crate::ui_shortcuts::accessible_name(&ui.new_project_name, "新项目名称");
    ui.new_project_name.set_max_length(project_name_max as i32);
    ui.new_project_name.set_hexpand(true);
    let create_btn = gtk::Button::with_label("＋ 新建工程");
    create_btn.add_css_class("btn-primary");
    create_row.append(&ui.new_project_name);
    create_row.append(&create_btn);
    create_card.append(&create_row);
    // 已归档工程区块（P1-6 恢复入口）：与「新建工程」同卡，符合「新建走设置页」的既有裁定；
    // 只列已归档工程，不引入工程切换器（2026-12-06 裁定：工程切换/重命名不提供界面入口）。
    let archived_title = gtk::Label::new(Some("已归档工程"));
    archived_title.add_css_class("draw-group-title");
    archived_title.set_halign(gtk::Align::Start);
    create_card.append(&archived_title);
    let archived_hint = gtk::Label::new(Some("归档的工程其名下目的被冻结（不可抽卡、不可增删改）；误归档可在此恢复。"));
    archived_hint.add_css_class("dim-label");
    archived_hint.set_wrap(true);
    archived_hint.set_halign(gtk::Align::Start);
    create_card.append(&archived_hint);
    create_card.append(&ui.settings_archived_box);
    crate::ui_projects::render_archived_projects(ui);
    ui.settings_status.add_css_class("dim-label");
    ui.settings_status.set_halign(gtk::Align::Start);
    ui.settings_status.set_wrap(true);
    create_card.append(&ui.settings_status);
    body.append(&create_card);

    page.append(&scrolled(&body));
    ui.settings_slot.append(&page);
    create_btn.connect_clicked({
        let ui = ui.clone();
        move |_| create_project_page(&ui)
    });
    save_prefs_btn.connect_clicked({
        let ui = ui.clone();
        move |_| save_ui_prefs(&ui)
    });
    restore_prefs_btn.connect_clicked({
        let ui = ui.clone();
        move |_| restore_ui_prefs(&ui)
    });
}

/// 设置页「服务端业务配置」只读列表渲染：bootstrap settings → key/value 行（按 key 排序）；
/// 未连接时给明确引导（连接成功后由 apply_bootstrap 触发重建）。
pub(crate) fn render_settings_server_list(ui: &Ui) {
    while let Some(child) = ui.settings_server_list.first_child() {
        ui.settings_server_list.remove(&child);
    }
    let mut rows: Vec<(String, i64)> = ui.bootstrap_settings.borrow().clone();
    rows.sort_by(|a, b| a.0.cmp(&b.0));
    if rows.is_empty() {
        let hint = gtk::Label::new(Some("尚未连接：连接成功后显示服务端数据库中的业务配置（muse_setting）。"));
        hint.add_css_class("dim-label");
        hint.set_wrap(true);
        ui.settings_server_list.append(&hint);
        return;
    }
    // 表头：两列对齐（配置键 / 当前值），行间细分隔线——36 项可逐行扫读。
    let head = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    head.add_css_class("settings-kv-head");
    let head_key = gtk::Label::new(Some("配置键"));
    head_key.add_css_class("settings-kv-key");
    head_key.set_halign(gtk::Align::Start);
    head_key.set_hexpand(true);
    let head_value = gtk::Label::new(Some("当前值"));
    head_value.add_css_class("settings-kv-value");
    head_value.set_halign(gtk::Align::End);
    head.append(&head_key);
    head.append(&head_value);
    ui.settings_server_list.append(&head);
    for (index, (key, value)) in rows.iter().enumerate() {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        row.add_css_class("settings-kv-row");
        if index % 2 == 1 {
            row.add_css_class("settings-kv-row--alt");
        }
        let key_label = gtk::Label::new(Some(key));
        key_label.add_css_class("settings-kv-key");
        key_label.set_halign(gtk::Align::Start);
        key_label.set_hexpand(true);
        key_label.set_wrap(false);
        key_label.set_selectable(true);
        let value_label = gtk::Label::new(Some(&value.to_string()));
        value_label.add_css_class("settings-kv-value");
        value_label.set_halign(gtk::Align::End);
        row.append(&key_label);
        row.append(&value_label);
        ui.settings_server_list.append(&row);
    }
}

/// 设置页：保存抽卡默认值。轮数夹取在服务端 draw.count.min..max 内；三值一并写入本机配置
/// （%APPDATA%\hermitix-muse\ui-prefs.json），保存后立即回填抽卡页控件（不用等重启）。
pub(crate) fn save_ui_prefs(ui: &Rc<Ui>) {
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
        theme: Some(if ui.pref_theme.selected() == 1 { "dark".to_string() } else { "light".to_string() }),
    };
    match prefs.save() {
        Ok(path) => {
            *ui.prefs.borrow_mut() = prefs;
            apply_ui_prefs(ui);
            ui.settings_prefs_status
                .set_text(&format!("已保存：默认轮数 {rounds} · 格式 {format} · 布局 {layout_name}（{}）", path.display()));
            append_log(ui, LogLevel::Success, &format!("抽卡默认值已保存（轮数 {rounds} · {format} · {layout_name}）"));
        }
        Err(error) => ui
            .settings_prefs_status
            .set_text(&format!("保存失败：{error}；本机配置目录不可写时可设置 MUSE_UI_PREFS_PATH 换路径（详见设置页日志）")),
    }
}

/// 设置页：恢复缺省 = 清空本机配置（写空对象）并复位抽卡页控件到应用缺省（3 / Markdown / 单列）。
pub(crate) fn restore_ui_prefs(ui: &Rc<Ui>) {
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
            ui.pref_theme.set_selected(0);
            install_css(false);
            ui.settings_prefs_status.set_text(&format!("已恢复缺省：轮数 3 · Markdown · 单列 · 浅色主题（{}）", path.display()));
            append_log(ui, LogLevel::Info, "抽卡默认值与主题已恢复为应用缺省");
        }
        Err(error) => ui.settings_prefs_status.set_text(&format!("恢复缺省失败：{error}")),
    }
}

/// 连接成功后回填已保存的抽卡默认值（仅本次启动第一次连接；重连不覆盖用户手动改动）。
/// 偏好为空时什么都不做（抽卡页保持应用缺省）。
pub(crate) fn apply_ui_prefs(ui: &Ui) {
    if ui.prefs_applied.get() {
        return;
    }
    let prefs = ui.prefs.borrow().clone();
    if prefs == crate::prefs::UiPrefs::default() {
        ui.prefs_applied.set(true);
        return;
    }
    let limits = ui.limits.borrow();
    if let Some(rounds) = prefs.default_rounds {
        ui.count.set_value(rounds.clamp(limits.min_count.max(1), limits.max_count.max(1)) as f64);
    }
    if let Some(format) = prefs.normalized_format() {
        ui.format.set_selected(match format {
            "json" => 1,
            "text" => 2,
            _ => 0,
        });
    }
    if let Some(layout) = prefs.default_layout {
        ui.layout.set_selected(layout.min(2));
    }
    apply_card_layout(ui);
    ui.prefs_applied.set(true);
    append_log(ui, LogLevel::Info, "已按本机保存的默认值回填抽卡页（轮数/格式/布局）");
}
