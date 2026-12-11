//! 主界面装配域（桌面端）：build() —— 顶栏/页签/主页面栈、抽卡页/词条管理页/设置页装配、
//! 样式热替换、响应式布局接线与离屏截图钩子。
//! 2026-12-09 自 ui.rs 拆出（规则 22：单文件 ≤800 行）。
//! 状态类型（Ui/Limits/LogLevel/常量）仍归 ui.rs；本模块只负责「控件装配」。

use crate::ui::{Limits, LogLevel, Ui};
use crate::ui_css::install_css;
use crate::ui_draw::*;
use crate::ui_layout::{capture_png, Responsive};
use crate::ui_prefs::*;
use crate::ui_purpose::build_purpose_card;
use crate::ui_purpose::*;
use crate::ui_shell::*;
use crate::ui_shell::{build_log_area, build_topbar_tabs};
use crate::ui_views::build_result_views;
use gtk::gdk;
use gtk::glib;
use gtk::prelude::*;

use std::cell::RefCell;
use std::rc::Rc;
pub(crate) fn build(app: &gtk::Application) {
    let (loaded_prefs, prefs_damage) = crate::prefs::UiPrefs::load_checked();
    install_css(loaded_prefs.theme.as_deref() == Some("dark"));
    let window = gtk::ApplicationWindow::builder().application(app).title("Hermitix Muse").default_width(1280).default_height(860).build();
    // 最小窗口尺寸：窄于该尺寸时页签行与双栏会挤压内容（用户指令 ②：响应式断点与最小窗口尺寸）。
    // GTK4 没有独立的 min-size API，用 set_size_request 作为下限（只增不减，不会阻止放大）。
    window.set_size_request(720, 560);
    let root = gtk::Box::new(gtk::Orientation::Vertical, 8);
    root.set_margin_top(10);
    root.set_margin_bottom(10);
    root.set_margin_start(14);
    root.set_margin_end(14);

    // 顶栏 + 页签 + 当前工程行（0.4.0 IA）——见 build_topbar_tabs()
    let (topbar, server, token, connect, _page_tabs, tab_draw, tab_manage, project_label, settings_btn) = build_topbar_tabs();
    root.append(&topbar);
    // 主页面栈：抽卡页（立即构建）+ 其余页（首次进入时惰性装配）。
    let stack = gtk::Stack::new();
    stack.set_hexpand(true);
    stack.set_vexpand(true);
    stack.set_transition_type(gtk::StackTransitionType::Crossfade);

    // 内容区：页签之下全宽页面栈（去侧栏后抽卡页双栏获得完整宽度）。
    root.append(&stack);

    // 日志区 + 状态栏 + 拖拽调高——见 build_log_area()
    let (log_open, log_height, logs, log_view, log_count, log_clear, log_revealer, bar_status, log_toggle, log_panel, conn_retry_btn) =
        build_log_area(&root, &window);

    // 主体：左侧配置侧栏（次级区域）+ 右侧抽卡结果（视觉焦点），拖拽中缝可再分配宽度。
    let paned = gtk::Paned::new(gtk::Orientation::Horizontal);
    paned.set_hexpand(true);
    paned.set_vexpand(true);
    paned.set_shrink_start_child(false);

    // 配置侧栏：工程与目的 / 词条偏好 / 抽卡参数三组语义卡 + 底部常驻抽卡动作条。
    // 0.4.0 视觉重构：原 8 个平铺块收入三张分组卡，视线顺序 = 语境 → 高级筛选 → 参数 → 动作。
    let config = gtk::Box::new(gtk::Orientation::Vertical, 8);
    config.add_css_class("config-panel");
    config.set_width_request(352);
    let config_scroll = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vscrollbar_policy(gtk::PolicyType::Automatic)
        .vexpand(true)
        .build();
    let config_body = gtk::Box::new(gtk::Orientation::Vertical, 10);
    config_body.set_margin_top(4);
    config_body.set_margin_end(4);

    // 分区标题：抽卡配置（左栏只放抽卡相关：目的 / 参数 / 高级筛选）。
    let config_section = gtk::Label::new(Some("抽卡配置"));
    config_section.add_css_class("section-title");
    config_section.set_halign(gtk::Align::Start);
    config_body.append(&config_section);

    // 抽卡目的卡——见 build_purpose_card()
    let purpose_card = build_purpose_card();
    config_body.append(&purpose_card.purpose_section);
    // 分组卡 B「词条偏好」（V9）：服务端偏好的列表与启用开关；「＋ 偏好」展开页内表单（无弹窗）。
    // 独立成卡：偏好表单字段多，与抽卡参数分离避免左栏视觉混杂。
    let group_pref = gtk::Box::new(gtk::Orientation::Vertical, 8);
    group_pref.add_css_class("panel-card");
    // 高级筛选（0.4.0）：单行摘要常驻，列表与表单默认收起——抽卡页默认只剩抽卡配置与结果。
    let pref_head = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let pref_label = gtk::Label::new(Some("高级筛选 · 词条偏好"));
    pref_label.add_css_class("draw-group-title");
    pref_label.set_halign(gtk::Align::Start);
    pref_label.set_hexpand(true);
    pref_label.set_tooltip_text(Some("白名单 / 排除 / 权重：服务端偏好实时影响抽卡池；展开可查看与新建"));
    let pref_add = gtk::Button::with_label("＋ 偏好");
    pref_add.add_css_class("tool-btn");
    pref_head.append(&pref_label);
    pref_head.append(&pref_add);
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
    crate::ui_shortcuts::accessible_name(&pref_purpose, "偏好归属目的");
    pref_form.append(&labeled("归属目的", &pref_purpose));
    let pref_name = gtk::Entry::new();
    // The preference name limit comes from the server (preference.name.max.length). This page is built before the
    // service is connected, so the conservative default is used here and apply_bootstrap replaces it with the
    // value the server actually sent once the bootstrap arrives.
    let pref_name_max = crate::ui::Limits::default().preference_name_max_length;
    pref_name.set_placeholder_text(Some(&format!("偏好名称（同一目的与范围内唯一，最多 {pref_name_max} 字）")));
    crate::ui_shortcuts::accessible_name(&pref_name, "偏好名称");
    pref_name.set_max_length(pref_name_max as i32);
    pref_name.set_hexpand(true);
    pref_form.append(&pref_name);
    let pref_scope = gtk::DropDown::from_strings(&["分类内", "全局"]);
    crate::ui_shortcuts::accessible_name(&pref_scope, "偏好作用范围");
    let pref_category = gtk::DropDown::new(None::<gtk::StringList>, None::<gtk::Expression>);
    crate::ui_shortcuts::accessible_name(&pref_category, "偏好分类");
    pref_category.set_hexpand(true);
    let scope_row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    scope_row.append(&labeled("作用范围", &pref_scope));
    scope_row.append(&pref_category);
    pref_form.append(&scope_row);
    let pref_mode = gtk::DropDown::from_strings(&["白名单", "排除", "权重"]);
    crate::ui_shortcuts::accessible_name(&pref_mode, "偏好模式");
    pref_form.append(&labeled("模式", &pref_mode));
    let pref_terms = gtk::Box::new(gtk::Orientation::Vertical, 4);
    let pref_terms_scroll = gtk::ScrolledWindow::new();
    pref_terms_scroll.set_child(Some(&pref_terms));
    pref_terms_scroll.set_min_content_height(110);
    pref_terms_scroll.set_max_content_height(180);
    pref_form.append(&pref_terms_scroll);
    let pref_tags_include = gtk::Entry::new();
    pref_tags_include.set_placeholder_text(Some("命中标签，逗号分隔"));
    crate::ui_shortcuts::accessible_name(&pref_tags_include, "命中标签（白名单）");
    pref_tags_include.set_hexpand(true);
    let pref_tags_exclude = gtk::Entry::new();
    pref_tags_exclude.set_placeholder_text(Some("排除标签，逗号分隔"));
    crate::ui_shortcuts::accessible_name(&pref_tags_exclude, "排除标签");
    pref_tags_exclude.set_hexpand(true);
    let tags_row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    tags_row.append(&pref_tags_include);
    tags_row.append(&pref_tags_exclude);
    pref_form.append(&tags_row);
    let pref_boost = gtk::Entry::new();
    pref_boost.set_placeholder_text(Some("命中倍率 boost"));
    crate::ui_shortcuts::accessible_name(&pref_boost, "命中权重倍率");
    pref_boost.set_width_chars(10);
    let pref_decay = gtk::Entry::new();
    pref_decay.set_placeholder_text(Some("未命中倍率 decay"));
    crate::ui_shortcuts::accessible_name(&pref_decay, "未命中权重倍率");
    pref_decay.set_width_chars(10);
    let pref_cap = gtk::Entry::new();
    pref_cap.set_placeholder_text(Some("钳制上限 cap"));
    crate::ui_shortcuts::accessible_name(&pref_cap, "权重钳制上限");
    pref_cap.set_width_chars(10);
    let weight_row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    weight_row.append(&pref_boost);
    weight_row.append(&pref_decay);
    weight_row.append(&pref_cap);
    pref_form.append(&weight_row);
    let pref_strict = gtk::CheckButton::with_label("池不足时报错（strict，关闭则降级并提示）");
    pref_strict.set_active(true);
    pref_form.append(&pref_strict);
    let pref_save = gtk::Button::with_label("保存偏好");
    pref_save.add_css_class("btn-primary");
    pref_form.append(&pref_save);
    let pref_status = gtk::Label::new(Some("选择器 = 勾选词条 ∪ 命中标签 − 排除标签，至少留一项。"));
    pref_status.set_wrap(true);
    pref_status.set_halign(gtk::Align::Start);
    pref_form.append(&pref_status);
    pref_revealer.set_child(Some(&pref_form));
    pref_card_body.append(&pref_revealer);
    pref_card_revealer.set_child(Some(&pref_card_body));
    group_pref.append(&pref_card_revealer);

    // 分组卡 C「抽卡参数」：按用户口径 = 配置要输出的词条（素材分类）以及输出格式；
    // 轮数/种子/标签筛选为次级参数，紧排其后。卡题已说明，不再放冗余内层标题。
    let group_params = gtk::Box::new(gtk::Orientation::Vertical, 8);
    group_params.add_css_class("panel-card");
    let group_params_title = gtk::Label::new(Some("抽卡参数 · 词条与格式"));
    group_params_title.add_css_class("draw-group-title");
    group_params_title.set_halign(gtk::Align::Start);
    group_params.append(&group_params_title);
    // 输出词条：素材分类 chips（来自 bootstrap），每类各抽一张。
    let category_label = gtk::Label::new(Some("输出词条 · 素材分类（每类各抽一张）"));
    category_label.add_css_class("config-label");
    category_label.set_halign(gtk::Align::Start);
    group_params.append(&category_label);
    let category_flow = gtk::FlowBox::new();
    category_flow.set_selection_mode(gtk::SelectionMode::None);
    category_flow.set_max_children_per_line(3);
    category_flow.set_column_spacing(8);
    category_flow.set_row_spacing(8);
    let categories = Rc::new(RefCell::new(Vec::new()));
    let catalog = Rc::new(RefCell::new(Vec::new()));
    let limits = Rc::new(RefCell::new(Limits::default()));
    group_params.append(&category_flow);

    // 次级参数：轮数/种子/标签筛选（格式属主参数，行序保持：轮数 → 格式 → 种子 → 标签）。
    let count = gtk::SpinButton::with_range(1.0, limits.borrow().max_count as f64, 1.0);
    count.set_value(3.0);
    count.set_tooltip_text(Some("指定抽卡轮数"));
    let format = gtk::DropDown::from_strings(&["Markdown", "JSON", "纯文本"]);
    crate::ui_shortcuts::accessible_name(&format, "输出格式");
    let seed = gtk::Entry::new();
    seed.set_placeholder_text(Some("种子：留空随机，整数可复现"));
    crate::ui_shortcuts::accessible_name(&seed, "抽卡种子");
    seed.set_hexpand(true);
    let tag_filter = gtk::Entry::new();
    tag_filter.set_placeholder_text(Some("标签筛选：逗号或顿号分隔，多标签取交集"));
    crate::ui_shortcuts::accessible_name(&tag_filter, "标签筛选");
    tag_filter.set_hexpand(true);
    for row in [labeled("组合轮数", &count), labeled("输出格式", &format), labeled("种子", &seed), labeled("标签筛选", &tag_filter)]
    {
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
    let random = gtk::Button::with_label("🎲 随机抽卡");
    random.add_css_class("btn-primary");
    random.set_hexpand(true);
    let draw = gtk::Button::with_label("🎯 按种子");
    draw.add_css_class("btn-soft");
    draw.set_hexpand(true);
    draw.set_tooltip_text(Some("用上方种子输入框中的整数复现一次抽卡"));
    for button in [&random, &draw] {
        action_bar.append(button);
    }
    config.append(&action_bar);
    paned.set_start_child(Some(&config));

    // 结果/历史视图群——见 build_result_views()
    let views = build_result_views();
    paned.set_end_child(Some(&views.view_stack));
    // Paned 位置必须在两个子件都挂载后设置：先设再加子件会被 GTK4 分配逻辑重置为默认比例。
    paned.set_position(352);

    // 抽卡页 = 配置侧栏 + 视图区 + 全局状态行。
    let page_draw = gtk::Box::new(gtk::Orientation::Vertical, 8);
    page_draw.append(&paned);
    let status = gtk::Label::new(Some("正在连接 Muse 服务；分类与素材池由服务端数据库提供。"));
    status.set_halign(gtk::Align::Start);
    status.set_wrap(true);
    status.set_xalign(0.0);
    status.add_css_class("dim-label");
    status.add_css_class("result-status");
    page_draw.append(&status);
    stack.add_named(&page_draw, Some("draw"));

    // 词条管理页占位：首次从导航卡进入时惰性构建，避免启动即请求素材列表。
    let manage_slot = gtk::Box::new(gtk::Orientation::Vertical, 0);
    manage_slot.set_hexpand(true);
    manage_slot.set_vexpand(true);
    stack.add_named(&manage_slot, Some("manage"));

    // 项目一级页占位：同款惰性装配；项目是创作工程容器（聚合抽卡目的与工作区），有独立管理页。

    // 设置页占位（0.4.0 IA）：服务连接 + 新建工程（应用级配置）；首次进入时惰性装配。
    let settings_slot = gtk::Box::new(gtk::Orientation::Vertical, 0);
    settings_slot.set_hexpand(true);
    settings_slot.set_vexpand(true);
    stack.add_named(&settings_slot, Some("settings"));

    window.set_child(Some(&root));

    let last_draw = Rc::new(RefCell::new(None));
    let scenes = Rc::new(RefCell::new(Vec::new()));
    let ui = Rc::new(Ui {
        window: window.clone(),
        server,
        token,
        conn_btn: connect.clone(),
        category_flow,
        categories,
        catalog,
        limits,
        count,
        format,
        seed,
        tag_filter,
        category_fields: Rc::new(RefCell::new(Vec::new())),
        status,
        cards: views.cards.clone(),
        cards_grid: views.cards_grid.clone(),
        cards_compact: views.cards_compact.clone(),
        card_area: views.card_area.clone(),
        layout: views.layout.clone(),
        output: views.output.clone(),
        last_draw,
        favorite: views.favorite.clone(),
        scenes,
        active_pending_id: Rc::new(RefCell::new(None)),
        purpose_section_title: purpose_card.purpose_section_title.clone(),
        purpose_groups: purpose_card.purpose_groups.clone(),
        settings_slot: settings_slot.clone(),
        settings_built: Rc::new(std::cell::Cell::new(false)),
        conn_status_label: gtk::Label::new(None),
        conn_retry_btn: conn_retry_btn.clone(),
        draw_in_flight: Rc::new(std::cell::Cell::new(false)),
        settings_status: gtk::Label::new(None),
        settings_archived_box: gtk::Box::new(gtk::Orientation::Vertical, 6),
        pref_rounds: gtk::SpinButton::with_range(1.0, 20.0, 1.0),
        pref_format: gtk::DropDown::from_strings(&["Markdown", "JSON", "纯文本"]),
        pref_layout: gtk::DropDown::from_strings(&["单列", "网格", "紧凑列表"]),
        pref_theme: gtk::DropDown::from_strings(&["浅色", "深色"]),
        settings_prefs_status: gtk::Label::new(None),
        settings_server_list: gtk::Box::new(gtk::Orientation::Vertical, 4),
        prefs: Rc::new(RefCell::new(loaded_prefs)),
        prefs_damage,
        prefs_applied: Rc::new(std::cell::Cell::new(false)),
        bootstrap_settings: Rc::new(RefCell::new(Vec::new())),
        service_name: Rc::new(RefCell::new(None)),
        connection_detail: Rc::new(RefCell::new(String::new())),
        connection_summary: Rc::new(RefCell::new(String::new())),
        active_purpose_id: Rc::new(RefCell::new(None)),
        // 项目上下文（P1）：当前工程 = 抽卡的一级语境；purpose_* 表单件迁至项目页工作区组装，此处先占位。
        purpose_revealer: purpose_card.purpose_revealer.clone(),
        purpose_name: purpose_card.purpose_name.clone(),
        purpose_terms: purpose_card.purpose_terms.clone(),
        purpose_status: purpose_card.purpose_status.clone(),
        pref_revealer,
        pref_summary_label: pref_label.clone(),
        pref_card_revealer,
        pref_purpose,
        pref_purpose_ids: Rc::new(RefCell::new(Vec::new())),
        pref_scope: pref_scope.clone(),
        pref_category: pref_category.clone(),
        pref_category_ids: Rc::new(RefCell::new(Vec::new())),
        pref_mode: pref_mode.clone(),
        pref_name,
        pref_terms,
        pref_tags_include,
        pref_tags_exclude,
        pref_boost,
        pref_decay,
        pref_cap,
        pref_strict,
        pref_list,
        pref_status,
        preferences: Rc::new(RefCell::new(Vec::new())),
        active_project: Rc::new(RefCell::new(None)),
        project_pending_select: Rc::new(RefCell::new(None)),
        excluded_material_ids: Rc::new(RefCell::new(Vec::new())),
        purposes_cache: Rc::new(RefCell::new(Vec::new())),
        stack: stack.clone(),
        tab_draw: tab_draw.clone(),
        tab_manage: tab_manage.clone(),
        view_stack: views.view_stack.clone(),
        history_list: views.history_list.clone(),
        history_fav_only: views.history_fav_only.clone(),
        manage_slot: manage_slot.clone(),
        manage_built: Rc::new(std::cell::Cell::new(false)),
        projects_cache: Rc::new(RefCell::new(Vec::new())),
        new_project_name: gtk::Entry::new(),
        project_label: project_label.clone(),
        purpose_manage_toggle: purpose_card.purpose_manage_toggle.clone(),
        purpose_manage_revealer: purpose_card.purpose_manage_revealer.clone(),
        purpose_manage_list: purpose_card.purpose_manage_list.clone(),
        purpose_editing: Rc::new(RefCell::new(None)),
        purpose_save_btn: purpose_card.purpose_save_btn.clone(),
        purpose_delete_armed: Rc::new(RefCell::new(None)),
        bar_status,
        log_toggle: log_toggle.clone(),
        log_panel,
        log_view,
        log_count,
        log_revealer,
        logs,
        log_open,
        log_height,
        responsive: Responsive::start(&window),
    });
    tab_draw.add_css_class("page-tab--active");
    // 响应式：按窗口宽度切换抽卡页 Paned 主轴——宽屏左右分栏，窄屏（移动端尺寸）纵向堆叠。
    ui.responsive.register_paned(&paned, 880, 352, 430);
    connect.connect_clicked({
        let ui = ui.clone();
        move |_| connect_service(&ui)
    });
    log_toggle.connect_clicked({
        let ui = ui.clone();
        move |_| toggle_log_panel(&ui, None)
    });
    log_clear.connect_clicked({
        let ui = ui.clone();
        move |_| {
            ui.logs.borrow_mut().clear();
            ui.log_view.buffer().set_text("");
            ui.log_count.set_text("共 0 条");
            let label = if ui.log_open.get() { "▾ 收起日志" } else { "▸ 展开日志（0）" };
            ui.log_toggle.set_label(label);
            set_bar_status(&ui, "日志缓冲已清空；抽卡历史与库内数据不受影响");
        }
    });
    // （项目框架化 IA）当前工程的切换入口唯一化在侧栏「项目」面板顶部的当前工程行
    //    （sidebar_current / render_project_switcher / select_project_by_id），
    pref_add.connect_clicked({
        let ui = ui.clone();
        move |_| {
            ui.pref_card_revealer.set_reveal_child(true);
            let open = !ui.pref_revealer.reveals_child();
            ui.pref_revealer.set_reveal_child(open);
            if open {
                load_projects(&ui);
                refresh_pref_purposes(&ui);
                refresh_pref_categories(&ui);
                load_pref_terms(&ui);
            }
        }
    });
    pref_save.connect_clicked({
        let ui = ui.clone();
        move |_| save_preference(&ui)
    });
    pref_scope.connect_selected_notify({
        let ui = ui.clone();
        move |_| {
            let global = ui.pref_scope.selected() == 1;
            ui.pref_category.set_sensitive(!global);
            load_pref_terms(&ui);
        }
    });
    pref_category.connect_selected_notify({
        let ui = ui.clone();
        move |_| load_pref_terms(&ui)
    });
    pref_mode.connect_selected_notify({
        let ui = ui.clone();
        move |_| {
            let weight = ui.pref_mode.selected() == 2;
            ui.pref_boost.set_sensitive(weight);
            ui.pref_decay.set_sensitive(weight);
            ui.pref_cap.set_sensitive(weight);
        }
    });
    random.connect_clicked({
        let ui = ui.clone();
        move |_| draw_random(&ui)
    });
    draw.connect_clicked({
        let ui = ui.clone();
        move |_| draw_cards(&ui)
    });
    views.layout.connect_selected_notify({
        let ui = ui.clone();
        move |_| {
            apply_card_layout(&ui);
            if let Some(response) = ui.last_draw.borrow().clone() {
                render_cards(&ui, &response);
            }
            let name = ["单列", "网格", "紧凑列表"][ui.layout.selected().min(2) as usize];
            ui.status.set_text(&format!("已切换到{name}布局；信息内容不变。"));
        }
    });
    views.clear_excluded.connect_clicked({
        let ui = ui.clone();
        move |_| crate::ui_draw::clear_exclusions(&ui)
    });
    // 重试连接入口点击 → 重跑连接流程（连接失败时状态栏可见）。
    conn_retry_btn.connect_clicked({
        let ui = ui.clone();
        move |_| crate::ui_shell::connect_service(&ui)
    });
    views.copy_all.connect_clicked({
        let ui = ui.clone();
        move |_| {
            let Some(response) = ui.last_draw.borrow().clone() else {
                ui.status.set_text("复制失败：请先完成一次抽卡。");
                return;
            };
            let text = response.groups.iter().map(|group| group_text(&ui, group)).collect::<Vec<_>>().join("\n\n");
            copy_text(&ui, &text, "已复制全部卡片内容（含档案与当前状态）到剪贴板。");
        }
    });
    views.favorite.connect_clicked({
        let ui = ui.clone();
        move |_| toggle_favorite(&ui)
    });
    views.history.connect_clicked({
        let ui = ui.clone();
        move |_| show_history(&ui)
    });
    views.history_back.connect_clicked({
        let ui = ui.clone();
        move |_| ui.view_stack.set_visible_child_name("result")
    });
    for (button, favorite_only) in [(&views.history_all, false), (&views.history_fav, true)] {
        let ui = ui.clone();
        let all = views.history_all.clone();
        let fav = views.history_fav.clone();
        button.connect_clicked(move |_| {
            all.set_active(!favorite_only);
            fav.set_active(favorite_only);
            ui.history_fav_only.set(favorite_only);
            show_history(&ui);
        });
    }
    tab_draw.connect_clicked({
        let ui = ui.clone();
        move |_| show_page(&ui, "draw")
    });
    tab_manage.connect_clicked({
        let ui = ui.clone();
        move |_| show_page(&ui, "manage")
    });

    settings_btn.connect_clicked({
        let ui = ui.clone();
        move |_| show_page(&ui, "settings")
    });
    // 管理目的折叠开关（工作台移除后迁入抽卡页）：展开即渲染当前工程的目的管理列表。
    ui.purpose_manage_toggle.connect_clicked({
        let ui = ui.clone();
        move |_| {
            let next = !ui.purpose_manage_revealer.reveals_child();
            ui.purpose_manage_revealer.set_reveal_child(next);
            ui.purpose_manage_toggle.set_label(if next { "收起管理 ▴" } else { "管理目的 ▾" });
            if next {
                render_purpose_manage_list(&ui);
            }
        }
    });
    purpose_card.manage_new.connect_clicked({
        let ui = ui.clone();
        move |_| {
            if ui.active_project.borrow().is_none() {
                ui.purpose_status.set_text("请先在「设置」页新建创作工程，再定义抽卡目的。");
                return;
            }
            open_purpose_form_create(&ui);
        }
    });
    ui.purpose_save_btn.connect_clicked({
        let ui = ui.clone();
        move |_| save_purpose(&ui)
    });
    // 初始渲染：连接前缓存为空（显空态引导），连接后 load_projects → refresh_project_context 会重建。
    render_project_label(&ui);

    views.copy.connect_clicked({
        let ui = ui.clone();
        move |_| {
            let text = ui.output.buffer().text(&ui.output.buffer().start_iter(), &ui.output.buffer().end_iter(), false);
            if text.trim().is_empty() {
                ui.status.set_text("暂无格式化输出，请先完成一次抽卡。");
                return;
            }
            if let Some(display) = gdk::Display::default() {
                display.clipboard().set_text(text.as_str());
            }
            ui.status.set_text("已复制格式化输出。");
        }
    });
    views.export.connect_clicked({
        let ui = ui.clone();
        move |_| export_output(&ui)
    });
    // 键盘快捷键 + 无障碍标签（单一动作表驱动，注册与提示永不失配）。
    crate::ui_shortcuts::register(&ui);
    crate::ui_shortcuts::describe(&draw, "draw-seed");
    crate::ui_shortcuts::describe(&random, "draw-random");
    crate::ui_shortcuts::describe(&views.favorite, "favorite");
    crate::ui_shortcuts::describe(&views.copy, "copy");
    crate::ui_shortcuts::describe(&views.export, "export");
    crate::ui_shortcuts::describe(&tab_draw, "page-draw");
    crate::ui_shortcuts::describe(&tab_manage, "page-manage");
    crate::ui_shortcuts::describe(&settings_btn, "page-settings");
    connect_service(&ui);
    // 临时离屏截图钩子（0.4.0 视觉验收，验收后删除）：设置 MUSE_UI_CAPTURE=<输出目录> 时，
    // 启动后等待服务端数据装载，依次切换页面渲染 PNG，完成后自动退出进程。
    if let Ok(capture_dir) = std::env::var("MUSE_UI_CAPTURE") {
        let capture_ui = ui.clone();
        let capture_window = window.clone();
        let out_dir = std::path::PathBuf::from(capture_dir);
        // 输出目录不存在时先建（save_to_png 不会自动创建父目录，缺目录直接写盘失败）。
        let _ = std::fs::create_dir_all(&out_dir);
        // 线性时间线：按页序排布「切页/弹层 → 稳定期 → 落图」，末张之后统一退出。
        // 不复用自调度单定时器：旧实现外层每 2.5s 自增一次，pending 耗尽即 exit(0)，
        // 而末张（switch，settle 2.5s）的落图时刻与「耗尽再触发」恰好相撞 → 末图必丢。
        let steps: Vec<(&'static str, &'static str)> =
            vec![("draw", "page-draw"), ("manage", "page-manage"), ("settings", "page-settings")];
        // 窄窗复核复用同一页序（先 clone，steps 本身随后被宽屏循环按值消耗）。
        let narrow_steps: Vec<(&'static str, &'static str)> = steps.clone();
        let mut at: u64 = 2500; // 首页等待：bootstrap + 分类渲染 + 项目/目的装载
        for (page, file) in steps {
            let ui_act = capture_ui.clone();
            glib::timeout_add_local(std::time::Duration::from_millis(at), move || {
                show_page(&ui_act, page);
                glib::ControlFlow::Break
            });
            at += 1200;
            let ui_shot = capture_ui.clone();
            let win_shot = capture_window.clone();
            let dir_shot = out_dir.clone();
            glib::timeout_add_local(std::time::Duration::from_millis(at), move || {
                let result = { capture_png(&win_shot, &dir_shot.join(format!("{file}.png"))) };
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
        // 窄窗复核（W-11：ADA-01/02 无截断）：宽屏三页落图后把窗口收窄到 700×860，
        // 等响应式 Paned 切轴（阈值 880）稳定后按同页序再抓一遍 → page-*-narrow.png。
        let ui_narrow = capture_ui.clone();
        let win_narrow = capture_window.clone();
        let dir_narrow = out_dir.clone();
        {
            let win_resize = win_narrow.clone();
            glib::timeout_add_local(std::time::Duration::from_millis(at + 500), move || {
                win_resize.set_default_size(700, 860);
                glib::ControlFlow::Break
            });
        }
        let mut nat: u64 = at + 1700;
        for (page, file) in narrow_steps {
            let ui_act2 = ui_narrow.clone();
            glib::timeout_add_local(std::time::Duration::from_millis(nat), move || {
                show_page(&ui_act2, page);
                glib::ControlFlow::Break
            });
            nat += 1200;
            let ui_shot2 = ui_narrow.clone();
            let win_shot2 = win_narrow.clone();
            let dir_shot2 = dir_narrow.clone();
            glib::timeout_add_local(std::time::Duration::from_millis(nat), move || {
                let result = { capture_png(&win_shot2, &dir_shot2.join(format!("{file}-narrow.png"))) };
                match result {
                    Ok(()) => append_log(&ui_shot2, LogLevel::Info, &format!("窄屏截图完成：{file}-narrow.png")),
                    Err(error) => {
                        eprintln!("[muse-capture] {file}-narrow.png failed: {error}");
                        append_log(&ui_shot2, LogLevel::Warn, &format!("窄屏截图失败：{error}"));
                    }
                }
                glib::ControlFlow::Break
            });
        }
        // 末张（窄）落图后再留 500ms 余量，确认写盘完成才退出。
        glib::timeout_add_local(std::time::Duration::from_millis(nat + 500), || {
            std::process::exit(0);
        });
    }
    window.present();
}

// 工程/连接/bootstrap 域已拆至 ui_shell.rs（规则 22 尺寸治理）；use 见文件头。
