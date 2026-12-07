use crate::run_bg;
use crate::ui::{LogLevel, Ui};
use crate::ui_archive::archive_fields;
use crate::ui_shell::{category_display};
use crate::ui_shell::{append_log, attach_context_menu, client, set_bar_status};
use gtk::prelude::*;
use gtk::pango;
use muse_core::{Material, MaterialExport, MaterialImportPayload, MaterialImportResult, MaterialInput, MaterialPage};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// 卡片视图每行列数：固定 3 列均匀网格（set_column_homogeneous，避免 FlowBox 列宽抖动）。
const CARDS_PER_ROW: i32 = 3;

/// 词条管理页状态：筛选与分页参数常驻控件（切换布局不重建、不重查），
/// `current` 为当前页数据快照，三种布局（列表/卡片/表格）共用同一份数据渲染。
#[derive(Clone)]
struct LibraryUi {
    root: Ui,
    category: gtk::DropDown,      // 0 = 全部分类；其余与 catalog 一一对应
    status_filter: gtk::DropDown, // 全部 / 启用 / 停用
    sort: gtk::DropDown,          // 最新优先 / 名称升序
    search: gtk::Entry,
    size: gtk::DropDown,          // 每页条数（选项来自 bootstrap 的 materials.page.size.*）
    list: gtk::Box,               // 列表视图容器（置于 ScrolledWindow 内）
    cards: gtk::Grid,             // 卡片视图容器（3 列均匀网格）
    table: gtk::Box,              // 表格视图容器（表头独立常驻，仅数据行刷新）
    page_prev: gtk::Button,
    page_next: gtk::Button,
    page_info: gtk::Label,
    name: gtk::Entry,
    summary: gtk::TextView,
    tags: gtk::Entry,
    archive_box: gtk::Box,
    archives: Rc<RefCell<Vec<(String, String, gtk::Entry)>>>,
    confirm: gtk::Box,
    form_revealer: gtk::Revealer,
    form_title: gtk::Label,
    status: gtk::Label,
    feedback: gtk::Label,
    selected: Rc<RefCell<Option<String>>>,
    current: Rc<RefCell<Vec<Material>>>,
    page: Rc<Cell<u32>>,
    total: Rc<Cell<u64>>,
    size_options: Rc<RefCell<Vec<u32>>>,
    catalog_labels: Rc<RefCell<Vec<String>>>,
}

thread_local! {
    /// 词条管理页实例：页面常驻主页面栈，进入页面时刷新（重建分类下拉 + 重载当前页）。
    static ACTIVE_PAGE: RefCell<Option<LibraryUi>> = const { RefCell::new(None) };
}

/// 构建词条管理页：筛选（分类/状态/排序/关键词/每页）→ 三布局视图 → 分页 → 自定义表单与删除确认。
/// 三布局共用同一份当前页数据，切换布局只重排不重查，筛选与排序状态完整保留。
pub(crate) fn build_page(root: &Ui) -> gtk::Box {
    let page = gtk::Box::new(gtk::Orientation::Vertical, 8);

    // 页头（0.4.0 视觉重构）：标题/说明独立成行，刷新收进页头右侧；工具栏聚焦筛选与视图分区。
    let header = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    header.add_css_class("library-header");
    let head_text = gtk::Box::new(gtk::Orientation::Vertical, 2);
    let header_title = gtk::Label::new(Some("📚 词条管理"));
    header_title.add_css_class("projects-header-title"); header_title.set_halign(gtk::Align::Start);
    let header_sub = gtk::Label::new(Some("内置 / 联网 / 自定义词条：检索、筛选、分页浏览、状态切换与详情查看；仅自定义可编辑或删除"));
    header_sub.add_css_class("projects-header-sub"); header_sub.set_halign(gtk::Align::Start);
    header_sub.set_wrap(true); header_sub.set_hexpand(true);
    head_text.append(&header_title); head_text.append(&header_sub);
    let refresh_button = gtk::Button::with_label("↻ 刷新");
    refresh_button.add_css_class("tool-btn");
    refresh_button.set_tooltip_text(Some("刷新分类下拉与每页选项，并按当前筛选条件重载词条列表"));
    header.append(&head_text); header.append(&refresh_button);
    page.append(&header);

    // 筛选工具卡（0.4.0 视觉重构）：分类/状态/排序/关键词/检索/每页归拢一卡，卡头小标题点明分区职责。
    let filter_card = gtk::Box::new(gtk::Orientation::Vertical, 8);
    filter_card.add_css_class("panel-card");
    let filter_title = gtk::Label::new(Some("筛选与检索"));
    filter_title.add_css_class("library-group-title"); filter_title.set_halign(gtk::Align::Start);
    filter_card.append(&filter_title);
    let filters = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let category = gtk::DropDown::from_strings(&["（等待连接服务）"]);
    category.set_tooltip_text(Some("按分类筛选；「全部分类」浏览全部"));
    let status_filter = gtk::DropDown::from_strings(&["全部状态", "启用中", "已停用"]);
    status_filter.set_tooltip_text(Some("停用词条不参与抽卡，但可在此管理与恢复"));
    let sort = gtk::DropDown::from_strings(&["最新优先", "名称升序"]);
    sort.set_tooltip_text(Some("排序方式；切换布局后保持"));
    let search = gtk::Entry::new();
    search.set_placeholder_text(Some("搜索名称、描述或标签")); search.set_hexpand(true);
    let search_button = gtk::Button::with_label("检索"); search_button.add_css_class("btn-soft");
    let size = gtk::DropDown::from_strings(&["每页 20 条"]);
    size.set_tooltip_text(Some("每页条数；上限来自服务端设置 materials.page.size.max"));
    filters.append(&category); filters.append(&status_filter); filters.append(&sort);
    filters.append(&search); filters.append(&search_button); filters.append(&size);
    filter_card.append(&filters);
    page.append(&filter_card);

    // 三布局切换：StackSwitcher 驱动可见子页；三视图各自渲染 current 快照，数据一致。
    let view_stack = gtk::Stack::new();
    view_stack.set_hexpand(true); view_stack.set_vexpand(true);
    view_stack.set_transition_type(gtk::StackTransitionType::Crossfade);
    let list = gtk::Box::new(gtk::Orientation::Vertical, 8);
    set_margins(&list, 4);
    view_stack.add_titled(&scrolled(&list, true), Some("list"), "列表视图");
    let cards = gtk::Grid::new();
    cards.set_column_homogeneous(true); cards.set_row_spacing(8); cards.set_column_spacing(8);
    view_stack.add_titled(&scrolled(&cards, true), Some("cards"), "卡片视图");
    let table_head = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    set_margins(&table_head, 4);
    table_head.append(&table_cell("名称", 220, true));
    table_head.append(&table_cell("分类", 120, true));
    table_head.append(&table_cell("来源", 80, true));
    table_head.append(&table_cell("状态", 84, true));
    table_head.append(&table_cell("更新时间", 150, true));
    table_head.append(&table_cell("操作", 0, true));
    let table = gtk::Box::new(gtk::Orientation::Vertical, 4);
    set_margins(&table, 4);
    let table_wrap = gtk::Box::new(gtk::Orientation::Vertical, 2);
    table_wrap.append(&table_head); table_wrap.append(&scrolled(&table, true));
    view_stack.add_titled(&table_wrap, Some("table"), "表格视图");
    // 结果卡（重设计）：词条列表独立成卡——卡头 = 视图切换 + 新建/导入/导出，卡体 = 三布局视图，
    // 卡尾 = 分页。检索（卡 A）→ 结果（卡 B）→ 编辑（卡 C）三段分区，意图各自单一。
    let result_card = gtk::Box::new(gtk::Orientation::Vertical, 8);
    result_card.add_css_class("panel-card");
    let result_head = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let switcher = gtk::StackSwitcher::new();
    switcher.set_stack(Some(&view_stack)); switcher.set_halign(gtk::Align::Start);
    result_head.append(&switcher); result_head.set_hexpand(true);
    // 批量导入导出（V14）：置于布局切换右侧；导出仅含当前用户自定义词条（含停用），导出文件可直接回灌。
    let import_button = gtk::Button::with_label("导入");
    import_button.add_css_class("btn-soft");
    import_button.set_tooltip_text(Some("从本软件导出的 JSON 文件批量导入自定义词条；同名词条自动跳过，单条失败不阻断"));
    let export_button = gtk::Button::with_label("导出");
    export_button.add_css_class("btn-soft");
    export_button.set_tooltip_text(Some("将当前用户的自定义词条（含停用）导出为 JSON 文件；按当前分类筛选过滤"));
    let switcher_spacer = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    switcher_spacer.set_hexpand(true);
    let new_button = gtk::Button::with_label("＋ 新建词条"); new_button.add_css_class("btn-primary");
    new_button.set_tooltip_text(Some("新建一条自定义词条：保存后立即参与抽卡"));
    result_head.append(&switcher_spacer);
    result_head.append(&new_button);
    result_head.append(&import_button);
    result_head.append(&export_button);
    result_card.append(&result_head);
    result_card.append(&view_stack);

    // 分页（结果卡卡尾）：翻页控件收进结果卡，不再独立成卡。
    let pagination = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let page_prev = gtk::Button::with_label("上一页"); page_prev.add_css_class("btn-soft");
    page_prev.set_sensitive(false);
    let page_info = gtk::Label::new(Some("第 1 / 1 页 · 共 0 条"));
    page_info.set_hexpand(true); page_info.set_halign(gtk::Align::Center);
    page_info.add_css_class("dim-label");
    let page_next = gtk::Button::with_label("下一页"); page_next.add_css_class("btn-soft");
    page_next.set_sensitive(false);
    pagination.append(&page_prev); pagination.append(&page_info); pagination.append(&page_next);
    result_card.append(&pagination);
    page.append(&result_card);

    // 编辑卡（重设计）：表单默认收起——浏览词条时不被大表单挤压；点「＋ 新建词条」或行内「编辑」
    // 才展开，标题随模式切换（＋ 新建自定义词条 / ✎ 编辑词条：{name}），取消即收起并清空。
    let form_revealer = gtk::Revealer::new();
    form_revealer.set_transition_type(gtk::RevealerTransitionType::SlideDown);
    form_revealer.set_reveal_child(false);
    let form = gtk::Box::new(gtk::Orientation::Vertical, 8);
    form.add_css_class("panel-card");
    let form_head = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    form_head.add_css_class("step-head");
    let form_badge = gtk::Label::new(Some("✎"));
    form_badge.add_css_class("step-badge--manage");
    let form_title = gtk::Label::new(Some("＋ 新建自定义词条（描述 20～2000 字，标签最多 8 个）"));
    form_title.set_halign(gtk::Align::Start); form_title.add_css_class("heading");
    form_head.append(&form_badge); form_head.append(&form_title);
    form.append(&form_head);
    let name = gtk::Entry::new(); name.set_placeholder_text(Some("素材名称（1～120 字）")); name.set_max_length(120);
    form.append(&name);
    let summary = gtk::TextView::builder().wrap_mode(gtk::WrapMode::WordChar).build();
    summary.set_size_request(-1, 110);
    let summary_frame = gtk::Frame::new(Some("素材描述"));
    summary_frame.set_child(Some(&summary)); form.append(&summary_frame);
    let tags = gtk::Entry::new(); tags.set_placeholder_text(Some("标签：用中文或英文逗号分隔"));
    form.append(&tags);
    let archive_box = gtk::Box::new(gtk::Orientation::Vertical, 4);
    set_margins(&archive_box, 4);
    let archive_frame = gtk::Frame::new(Some("档案（标题随所选分类变化；选填，每项最多 500 字）"));
    archive_frame.set_child(Some(&archive_box)); form.append(&archive_frame);
    let actions = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let save_button = gtk::Button::with_label("保存素材"); save_button.add_css_class("btn-primary");
    let delete_button = gtk::Button::with_label("删除所选"); delete_button.add_css_class("btn-soft");
    let form_cancel = gtk::Button::with_label("取消"); form_cancel.add_css_class("btn-soft");
    form_cancel.set_tooltip_text(Some("收起表单并清空已填内容（自定义词条不受影响）"));
    actions.append(&save_button); actions.append(&delete_button);
    actions.append(&form_cancel);
    form.append(&actions);
    // 行内删除确认：不用系统弹窗；点「删除所选」后就地展开，二次确认后执行删除并即时刷新列表。
    let confirm = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let confirm_text = gtk::Label::new(Some("确认删除所选自定义素材？删除不可恢复；内置与联网词条不受影响。"));
    confirm_text.set_halign(gtk::Align::Start); confirm_text.set_hexpand(true); confirm_text.set_wrap(true);
    let confirm_yes = gtk::Button::with_label("确认删除"); confirm_yes.add_css_class("btn-soft");
    let confirm_no = gtk::Button::with_label("取消"); confirm_no.add_css_class("btn-soft");
    confirm.append(&confirm_text); confirm.append(&confirm_yes); confirm.append(&confirm_no);
    confirm.set_visible(false);
    form.append(&confirm);
    let status = gtk::Label::new(Some("正在加载词条…"));
    status.set_halign(gtk::Align::Start); status.set_wrap(true);
    form.append(&status);
    let feedback = gtk::Label::new(None);
    feedback.set_halign(gtk::Align::Start); feedback.set_wrap(true); feedback.set_selectable(true);
    form.append(&feedback);
    form_revealer.set_child(Some(&form));
    page.append(&form_revealer);

    let size_options: Rc<RefCell<Vec<u32>>> = Rc::new(RefCell::new(Vec::new()));
    let form_cancel_btn = form_cancel.clone();
    let library = LibraryUi {
        root: root.clone(), category, status_filter, sort, search, size,
        list: list.clone(), cards: cards.clone(), table: table.clone(),
        page_prev: page_prev.clone(), page_next: page_next.clone(), page_info, name, summary, tags, archive_box,
        archives: Rc::new(RefCell::new(Vec::new())), confirm, form_revealer, form_title, status, feedback,
        selected: Rc::new(RefCell::new(None)), current: Rc::new(RefCell::new(Vec::new())),
        page: Rc::new(Cell::new(1)), total: Rc::new(Cell::new(0)), size_options, catalog_labels: Rc::new(RefCell::new(Vec::new())),
    };
    rebuild_archive_rows(&library);
    ACTIVE_PAGE.with(|cell| *cell.borrow_mut() = Some(library.clone()));
    library.category.connect_selected_notify({ let library = library.clone(); move |_| {
        *library.selected.borrow_mut() = None;
        rebuild_archive_rows(&library);
        library.page.set(1);
        load(&library);
    }});
    library.status_filter.connect_selected_notify({ let library = library.clone(); move |_| {
        library.page.set(1); load(&library);
    }});
    library.sort.connect_selected_notify({ let library = library.clone(); move |_| load(&library) });
    library.size.connect_selected_notify({ let library = library.clone(); move |_| {
        library.page.set(1); load(&library);
    }});
    search_button.connect_clicked({ let library = library.clone(); move |_| {
        library.page.set(1); load(&library);
    }});
    library.search.connect_activate({ let library = library.clone(); move |_| {
        library.page.set(1); load(&library);
    }});
    save_button.connect_clicked({ let library = library.clone(); move |_| save(&library) });
    delete_button.connect_clicked({ let confirm = library.confirm.clone(); move |_| confirm.set_visible(true) });
    confirm_no.connect_clicked({ let confirm = library.confirm.clone(); move |_| confirm.set_visible(false) });
    confirm_yes.connect_clicked({ let library = library.clone(); let confirm = library.confirm.clone(); move |_| {
        let Some(id) = library.selected.borrow().clone() else {
            library.status.set_text("请先点击一条自定义词条的「编辑」按钮，再进行删除。"); return;
        };
        let client = match client(&library.root) { Ok(value) => value, Err(error) => { library.feedback.set_text(&format!("✘ 删除失败：{error}")); return; } };
        library.status.set_text("正在删除所选自定义词条…");
        run_bg(move || client.delete_material(&id), {
            let library = library.clone(); let confirm = confirm.clone();
            move |result: Result<muse_core::DeleteResponse, _>| match result {
                Ok(_) => {
                    confirm.set_visible(false);
                    library.feedback.set_text("✔ 删除成功：列表已即时更新。");
                    append_log(&library.root, LogLevel::Success, "自定义词条删除成功，列表已刷新");
                    clear_form(&library);
                    load(&library);
                }
                Err(error) => {
                    library.feedback.set_text(&format!("✘ 删除失败：{error}"));
                    append_log(&library.root, LogLevel::Error, &format!("词条删除失败：{error}"));
                }
            }
        });
    }});
    page_prev.connect_clicked({ let library = library.clone(); move |_| {
        library.page.set(library.page.get().saturating_sub(1).max(1)); load(&library);
    }});
    page_next.connect_clicked({ let library = library.clone(); move |_| {
        library.page.set(library.page.get() + 1); load(&library);
    }});
    import_button.connect_clicked({ let library = library.clone(); move |_| choose_import_file(&library) });
    export_button.connect_clicked({ let library = library.clone(); move |_| choose_export_file(&library) });
    // 新建词条（重设计）：结果卡卡头主按钮 + 视图区右键两个入口，同一动作——清空表单（退出编辑态）、
    // 展开编辑卡、切到新建模式标题并聚焦名称输入框。
    new_button.connect_clicked({ let library = library.clone(); move |_| open_create_form(&library) });
    form_cancel_btn.connect_clicked({ let library = library.clone(); move |_| {
        library.form_revealer.set_reveal_child(false);
        clear_form(&library);
    }});
    attach_context_menu(&view_stack, vec![("✚ 新建词条…", Rc::new({
        let library = library.clone();
        move || open_create_form(&library)
    }))]);
    // 页头刷新：与进入页面时的 refresh_page 同一路径（重建分类/每页选项 + 按当前筛选重载）。
    refresh_button.connect_clicked(move |_| refresh_page());
    page
}

/// 每次进入词条管理页：按最新 bootstrap 重建分类下拉与每页选项，并重载当前筛选条件的分页数据。
pub(crate) fn refresh_page() {
    ACTIVE_PAGE.with(|cell| {
        let binding = cell.borrow();
        let Some(library) = binding.as_ref() else { return };
        refresh_categories(library);
        refresh_size_options(library);
        load(library);
    });
}

fn load(library: &LibraryUi) {
    let client = match client(&library.root) {
        Ok(value) => value,
        Err(error) => { library.status.set_text(&error); library.feedback.set_text(&format!("✘ {error}")); return; }
    };
    let category = selected_category_filter(library);
    let keyword = library.search.text().to_string();
    let keyword = (!keyword.trim().is_empty()).then(|| keyword.trim().to_string());
    let status = match library.status_filter.selected() {
        1 => Some("ENABLED".to_string()),
        2 => Some("DISABLED".to_string()),
        _ => None,
    };
    let sort = if library.sort.selected() == 1 { "name".to_string() } else { "recent".to_string() };
    let size = selected_size(library);
    let page = library.page.get().max(1);
    library.status.set_text("正在检索词条…");
    run_bg(move || client.materials_page(category.as_deref(), keyword.as_deref(), status.as_deref(), &sort, page, size), {
        let library = library.clone();
        move |result: Result<MaterialPage, _>| match result {
            Ok(data) => {
                *library.current.borrow_mut() = data.items.clone();
                library.total.set(data.total);
                library.page.set(data.page);
                render_views(&library);
                update_pagination(&library);
                library.status.set_text(&format!("共 {} 条匹配；每页 {} 条；仅 custom 来源可编辑或删除。", data.total, data.size));
                append_log(&library.root, LogLevel::Info,
                    &format!("词条检索：匹配 {} 条（第 {} 页 / 每页 {}，分类={}，状态={}，排序={}）",
                        data.total, data.page, data.size,
                        selected_category_filter(&library).unwrap_or_else(|| "全部".to_string()),
                        match library.status_filter.selected() { 1 => "启用", 2 => "停用", _ => "全部" },
                        if library.sort.selected() == 1 { "名称" } else { "最新" }));
            }
            Err(error) => {
                *library.current.borrow_mut() = Vec::new();
                render_views(&library);
                update_pagination(&library);
                library.status.set_text(&format!("词条加载失败：{error}"));
                library.feedback.set_text(&format!("✘ 检索失败：{error}"));
                append_log(&library.root, LogLevel::Error, &format!("词条检索失败：{error}"));
            }
        }
    });
}

/// 三布局同源渲染：清空三种容器后按当前页快照依次渲染；卡片视图按 CARDS_PER_ROW 列均匀铺排；
/// 空数据显示占位（三种布局一致）。
fn render_views(library: &LibraryUi) {
    clear_list(&library.list);
    clear_grid(&library.cards);
    clear_list(&library.table);
    let items = library.current.borrow().clone();
    if items.is_empty() {
        let hint = "没有匹配词条：调整筛选条件或关键词后重试；新建自定义词条，点结果卡右上角「＋ 新建词条」。";
        library.list.append(&empty_label(hint));
        library.cards.attach(&empty_label(hint), 0, 0, 1, 1);
        library.table.append(&empty_label(hint));
        return;
    }
    for (index, item) in items.iter().enumerate() {
        library.list.append(&render_row(library, item));
        let card = render_card(library, item);
        library.cards.attach(&card, index as i32 % CARDS_PER_ROW, index as i32 / CARDS_PER_ROW, 1, 1);
        library.table.append(&render_table_row(library, item));
    }
}

fn render_row(library: &LibraryUi, item: &Material) -> gtk::Frame {
    let frame = gtk::Frame::new(None);
    // 紧凑单行（大屏一屏 20 条，2026-12-06 用户反馈「大屏幕词条也只显示 2 条」）：
    // 名称 + 分类 + 来源 + 状态 + 更新时间 + 摘要（省略）+ 行内操作，全部同行。
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    set_margins(&row, 6);
    let name = gtk::Label::new(Some(&item.name));
    name.set_halign(gtk::Align::Start); name.add_css_class("heading");
    name.set_ellipsize(pango::EllipsizeMode::End); name.set_max_width_chars(24); name.set_width_chars(20);
    row.append(&name);
    let category = gtk::Label::new(Some(&category_display(&library.root, &item.category)));
    category.set_halign(gtk::Align::Start);
    category.set_ellipsize(pango::EllipsizeMode::End); category.set_max_width_chars(10); category.set_width_chars(8);
    row.append(&category);
    row.append(&table_cell(&source_label(&item.source), 70, false));
    row.append(&table_cell(&status_label(item), 60, false));
    row.append(&table_cell(&updated_label(item), 140, false));
    let summary = gtk::Label::new(Some(&item.summary));
    summary.set_halign(gtk::Align::Start); summary.set_hexpand(true); summary.set_xalign(0.0);
    summary.set_ellipsize(pango::EllipsizeMode::End); summary.set_max_width_chars(80);
    row.append(&summary);
    row.append(&row_actions(library, item));
    frame.set_child(Some(&row));
    frame
}

fn render_card(library: &LibraryUi, item: &Material) -> gtk::Frame {
    let frame = gtk::Frame::new(None);
    frame.set_size_request(220, -1);
    let card = gtk::Box::new(gtk::Orientation::Vertical, 4);
    set_margins(&card, 10);
    let title = gtk::Label::new(Some(&item.name));
    title.set_halign(gtk::Align::Start); title.add_css_class("heading"); title.set_wrap(true);
    let meta = gtk::Label::new(Some(&item_meta(item)));
    meta.set_halign(gtk::Align::Start); meta.add_css_class("dim-label"); meta.set_wrap(true);
    let summary = gtk::Label::new(Some(&item.summary));
    summary.set_halign(gtk::Align::Start); summary.set_wrap(true); summary.set_xalign(0.0);
    summary.set_max_width_chars(40);
    card.append(&title); card.append(&meta); card.append(&summary);
    card.append(&row_actions(library, item));
    frame.set_child(Some(&card));
    frame
}

fn render_table_row(library: &LibraryUi, item: &Material) -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    row.append(&table_cell(&item.name, 220, false));
    row.append(&table_cell(&category_display(&library.root, &item.category), 120, false));
    row.append(&table_cell(&source_label(&item.source), 80, false));
    row.append(&table_cell(&status_label(item), 84, false));
    row.append(&table_cell(&updated_label(item), 150, false));
    let actions = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    actions.set_hexpand(true); actions.set_halign(gtk::Align::Start);
    actions.append(&row_actions(library, item));
    row.append(&actions);
    row
}

/// 行内操作：详情（全部来源）/ 编辑（custom）/ 启用·停用切换（全部来源）/ 删除（custom，二次确认）。
fn row_actions(library: &LibraryUi, item: &Material) -> gtk::Box {
    let actions = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    actions.set_halign(gtk::Align::Start);
    let detail = gtk::Button::with_label("详情"); detail.add_css_class("tool-btn");
    detail.set_tooltip_text(Some("查看词条完整信息与档案"));
    detail.connect_clicked({ let root = library.root.clone(); let item = item.clone(); move |_| show_detail(&root, &item) });
    actions.append(&detail);
    if item.source == "custom" {
        let edit = gtk::Button::with_label("编辑"); edit.add_css_class("tool-btn");
        edit.connect_clicked({
            let library = library.clone(); let item = item.clone();
            move |_| fill_form(&library, &item)
        });
        actions.append(&edit);
    }
    let enable = item.status != "DISABLED";
    let toggle = gtk::Button::with_label(if enable { "停用" } else { "启用" });
    toggle.add_css_class("tool-btn");
    toggle.set_tooltip_text(Some(if enable { "停用后该词条不再参与抽卡，可随时重新启用" } else { "重新启用后该词条回到抽卡池" }));
    toggle.connect_clicked({
        let library = library.clone(); let id = item.id.clone(); let name = item.name.clone();
        move |_| {
            let id = id.clone();
            let client = match client(&library.root) {
                Ok(value) => value,
                Err(error) => { library.feedback.set_text(&format!("✘ {error}")); return; }
            };
            library.status.set_text(&format!("正在{}「{}」…", if enable { "停用" } else { "启用" }, name));
            run_bg(move || client.set_material_status(&id, !enable), {
                let library = library.clone(); let name = name.clone();
                move |result: Result<Material, _>| match result {
                    Ok(updated) => {
                        let stopped = updated.status == "DISABLED";
                        library.feedback.set_text(&format!(
                            "✔ 已{}「{}」：{}。", if stopped { "停用" } else { "启用" }, name,
                            if stopped { "该词条不再参与抽卡" } else { "该词条已回到抽卡池" }));
                        set_bar_status(&library.root, &format!("词条{}：{name}", if stopped { "停用" } else { "启用" }));
                        append_log(&library.root, if stopped { LogLevel::Warn } else { LogLevel::Success },
                            &format!("词条{}：{name}", if stopped { "停用" } else { "启用" }));
                        load(&library);
                    }
                    Err(error) => {
                        library.feedback.set_text(&format!("✘ {}失败：{error}", if enable { "停用" } else { "启用" }));
                        append_log(&library.root, LogLevel::Error, &format!("词条状态切换失败：{error}"));
                    }
                }
            });
        }
    });
    actions.append(&toggle);
    if item.source == "custom" {
        let delete = gtk::Button::with_label("删除"); delete.add_css_class("tool-btn");
        delete.connect_clicked({
            let library = library.clone(); let item = item.clone();
            move |_| {
                *library.selected.borrow_mut() = Some(item.id.clone());
                library.confirm.set_visible(true);
                library.status.set_text(&format!("已选中「{}」，请在下方确认删除。", item.name));
            }
        });
        actions.append(&delete);
    }
    actions
}

/// 详情弹窗（非模态、跟随主窗口）：完整档案 + 来源/状态/时间，文本可选中复制。
fn show_detail(root: &Ui, item: &Material) {
    let dialog = gtk::Window::new();
    dialog.set_title(Some(&format!("词条详情 · {}", item.name)));
    dialog.set_default_size(560, 540);
    dialog.set_transient_for(Some(&root.window));
    let content = gtk::Box::new(gtk::Orientation::Vertical, 8);
    set_margins(&content, 12);
    let mut text = String::new();
    text.push_str(&format!("名称：{}\n", item.name));
    text.push_str(&format!("分类：{}\n", category_display(root, &item.category)));
    text.push_str(&format!("来源：{}\n", source_label(&item.source)));
    text.push_str(&format!("状态：{}\n", status_label(item)));
    if !item.tags.is_empty() { text.push_str(&format!("标签：{}\n", item.tags.join("、"))); }
    if let Some(owner) = &item.owner_user_id { if !owner.is_empty() { text.push_str(&format!("所有者：{}\n", owner)); } }
    if let Some(batch) = &item.seed_batch { if !batch.is_empty() { text.push_str(&format!("预埋批次：{}\n", batch)); } }
    if let Some(updated) = &item.updated_at { text.push_str(&format!("更新时间：{}\n", updated.replace('T', " ").trim_end_matches('Z').chars().take(19).collect::<String>())); }
    text.push_str(&format!("\n描述：\n{}\n", item.summary));
    for (field_key, label) in archive_fields(root, &item.category) {
        let value = match field_key.as_str() {
            "appearance" => &item.appearance,
            "personality" => &item.personality,
            "background" => &item.background,
            "abilities" => &item.abilities,
            "habits" => &item.habits,
            "relations" => &item.relations,
            "current_status" => &item.current_status,
            _ => &None,
        };
        match value {
            Some(value) if !value.trim().is_empty() => text.push_str(&format!("\n{}：\n{}\n", label, value.trim())),
            _ => text.push_str(&format!("\n{}：未提供\n", label)),
        }
    }
    let label = gtk::Label::new(Some(&text));
    label.set_wrap(true); label.set_xalign(0.0); label.set_yalign(0.0); label.set_selectable(true);
    let scroll = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vexpand(true).child(&label).build();
    content.append(&scroll);
    let close = gtk::Button::with_label("关闭"); close.add_css_class("btn-soft");
    close.connect_clicked({ let dialog = dialog.clone(); move |_| dialog.close() });
    let footer = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    footer.set_halign(gtk::Align::End); footer.append(&close);
    content.append(&footer);
    dialog.set_child(Some(&content));
    dialog.present();
}

fn fill_form(library: &LibraryUi, item: &Material) {
    library.form_title.set_text(&format!("✎ 编辑词条：{}（保存将更新原记录）", item.name));
    library.form_revealer.set_reveal_child(true);
    set_category(library, &item.category);
    *library.selected.borrow_mut() = Some(item.id.clone());
    library.name.set_text(&item.name);
    library.summary.buffer().set_text(&item.summary);
    library.tags.set_text(&item.tags.join(","));
    set_archive_text(library, "appearance", &item.appearance);
    set_archive_text(library, "personality", &item.personality);
    set_archive_text(library, "background", &item.background);
    set_archive_text(library, "abilities", &item.abilities);
    set_archive_text(library, "habits", &item.habits);
    set_archive_text(library, "relations", &item.relations);
    set_archive_text(library, "current_status", &item.current_status);
    library.confirm.set_visible(false);
    library.status.set_text(&format!("正在编辑「{}」：保存将更新原记录。", item.name));
}

/// 打开新建模式：清空表单（含退出编辑态）→ 展开编辑卡 → 切新建标题 → 聚焦名称输入框。
fn open_create_form(library: &LibraryUi) {
    clear_form(library);
    library.form_title.set_text("＋ 新建自定义词条（描述 20～2000 字，标签最多 8 个）");
    library.form_revealer.set_reveal_child(true);
    library.name.grab_focus();
}

fn save(library: &LibraryUi) {
    let input = input_from(library);
    if input.name.trim().is_empty() || input.summary.trim().is_empty() {
        library.status.set_text("名称和描述不能为空；描述需为 20～2000 字。");
        library.feedback.set_text("✘ 保存失败：名称和描述不能为空。");
        return;
    }
    let client = match client(&library.root) {
        Ok(value) => value,
        Err(error) => { library.feedback.set_text(&format!("✘ 保存失败：{error}")); return; }
    };
    let selected = library.selected.borrow().clone();
    let updating = selected.is_some();
    let label = input.name.clone();
    library.status.set_text(if updating { "正在更新自定义词条…" } else { "正在创建自定义词条…" });
    run_bg(move || match selected {
        Some(id) => client.update_material(&id, &input),
        None => client.create_material(&input),
    }, {
        let library = library.clone();
        move |result: Result<Material, _>| match result {
            Ok(_) => {
                library.feedback.set_text(&format!("✔ {}成功：「{}」。", if updating { "更新" } else { "新建" }, label));
                append_log(&library.root, LogLevel::Success, &format!("自定义词条{}：{}", if updating { "更新" } else { "新建" }, label));
                clear_form(&library);
                load(&library);
            }
            Err(error) => {
                library.feedback.set_text(&format!("✘ 保存失败：{error}"));
                library.status.set_text(&format!("保存失败：{error}"));
                append_log(&library.root, LogLevel::Error, &format!("词条保存失败：{error}"));
            }
        }
    });
}

fn input_from(library: &LibraryUi) -> MaterialInput {
    let summary = library.summary.buffer();
    let tags = library.tags.text().replace('，', ",");
    MaterialInput {
        category: selected_category(library),
        name: library.name.text().trim().to_string(),
        summary: summary.text(&summary.start_iter(), &summary.end_iter(), false).trim().to_string(),
        tags: tags.split(',').map(str::trim).filter(|tag| !tag.is_empty()).map(str::to_string).collect(),
        appearance: archive_text(library, "appearance"),
        personality: archive_text(library, "personality"),
        background: archive_text(library, "background"),
        abilities: archive_text(library, "abilities"),
        habits: archive_text(library, "habits"),
        relations: archive_text(library, "relations"),
        current_status: archive_text(library, "current_status"),
    }
}
// ---- 词条批量导入导出（V14）----

/// 导入文件选择：FileDialog 异步打开（GTK4 4.10 起 FileChooserNative 弃用，风险册 R3）；
/// 确认后读文件解析（兼容导出文件与导入请求体两种形态）再请求服务端。
/// 取消 = 回调收到 Err(Cancelled)：静默返回（反例：取消无副作用、不触发任何导入动作）。
fn choose_import_file(library: &LibraryUi) {
    let dialog = gtk::FileDialog::new();
    dialog.set_title("导入自定义词条");
    dialog.set_accept_label(Some("导入"));
    let json_filter = gtk::FileFilter::new();
    json_filter.set_name(Some("词条 JSON 文件 (*.json)"));
    json_filter.add_pattern("*.json");
    let filters = gtk::gio::ListStore::new::<gtk::FileFilter>();
    filters.append(&json_filter);
    dialog.set_filters(Some(&filters));
    dialog.open(Some(&library.root.window), gtk::gio::Cancellable::NONE, {
        let library = library.clone();
        move |result| {
            if let Ok(file) = result {
                if let Some(path) = file.path() {
                    import_from(&library, &path);
                }
            }
        }
    });
}
/// 导出文件选择：FileDialog 异步保存（弃用迁移同导入）；默认文件名 hermitix-muse-materials.json。
/// 取消 = 回调收到 Err(Cancelled)：静默返回（反例：取消无副作用、不触发任何导出动作）。
fn choose_export_file(library: &LibraryUi) {
    let dialog = gtk::FileDialog::new();
    dialog.set_title("导出自定义词条");
    dialog.set_accept_label(Some("导出"));
    dialog.set_initial_name(Some("hermitix-muse-materials.json"));
    dialog.save(Some(&library.root.window), gtk::gio::Cancellable::NONE, {
        let library = library.clone();
        move |result| {
            if let Ok(file) = result {
                if let Some(path) = file.path() {
                    export_to(&library, &path);
                }
            }
        }
    });
}
/// 解析导入文件：兼容 {items:[...]}（导入请求体）与 {kind,version,items:[...]}（本软件导出文件）
/// 两种形态——只提取 items 数组，条目内未知字段（如导出条目的 id）由 serde 默认忽略。
fn parse_import_file(text: &str) -> Result<MaterialImportPayload, String> {
    let value: serde_json::Value = serde_json::from_str(text)
        .map_err(|error| format!("文件不是有效 JSON：{error}"))?;
    let items = value.get("items")
        .ok_or_else(|| "文件缺少 items 字段：不是本软件导出的词条文件".to_string())?;
    serde_json::from_value(serde_json::json!({ "items": items }))
        .map_err(|error| format!("词条数据无法解析：{error}"))
}

/// 导入执行：读文件与解析（数百 KB 级）在主线程完成，仅 HTTP 走后台；完成后刷新当前视图。
fn import_from(library: &LibraryUi, path: &std::path::Path) {
    let text = match std::fs::read_to_string(path) {
        Ok(value) => value,
        Err(error) => {
            library.feedback.set_text(&format!("✘ 导入失败：无法读取文件：{error}"));
            append_log(&library.root, LogLevel::Error, &format!("词条导入读文件失败：{error}"));
            return;
        }
    };
    let payload = match parse_import_file(&text) {
        Ok(value) => value,
        Err(message) => {
            library.feedback.set_text(&format!("✘ 导入失败：{message}"));
            append_log(&library.root, LogLevel::Error, &format!("词条导入文件解析失败：{message}"));
            return;
        }
    };
    if payload.items.is_empty() {
        library.feedback.set_text("✘ 导入失败：文件不含任何词条。");
        return;
    }
    let client = match client(&library.root) {
        Ok(value) => value,
        Err(error) => { library.feedback.set_text(&format!("✘ 导入失败：{error}")); return; }
    };
    let total = payload.items.len();
    library.status.set_text(&format!("正在导入 {total} 条词条…"));
    run_bg(move || client.import_materials(&payload), {
        let library = library.clone();
        move |result: Result<MaterialImportResult, _>| match result {
            Ok(data) => {
                library.feedback.set_text(&format!(
                    "✔ 导入完成：提交 {} 条，新增 {} 条，同名跳过 {} 条，失败 {} 条。",
                    data.total, data.imported, data.skipped, data.failed));
                set_bar_status(&library.root, &format!(
                    "词条导入：新增 {} / 跳过 {} / 失败 {}", data.imported, data.skipped, data.failed));
                append_log(&library.root, LogLevel::Success, &format!(
                    "词条批量导入完成：提交 {} 条，新增 {}，同名跳过 {}，失败 {}",
                    data.total, data.imported, data.skipped, data.failed));
                for error in data.errors.iter().take(10) {
                    append_log(&library.root, LogLevel::Warn,
                        &format!("导入失败明细 #{}「{}」：{}", error.index, error.name, error.reason));
                }
                if data.errors.len() > 10 {
                    append_log(&library.root, LogLevel::Warn,
                        &format!("其余 {} 条失败明细见服务端响应（日志仅展示前 10 条）", data.errors.len() - 10));
                }
                load(&library);
            }
            Err(error) => {
                library.feedback.set_text(&format!("✘ 导入失败：{error}"));
                library.status.set_text(&format!("导入失败：{error}"));
                append_log(&library.root, LogLevel::Error, &format!("词条批量导入失败：{error}"));
            }
        }
    });
}

/// 导出执行：服务端只导出当前用户自定义词条（含停用，不含内置与联网缓存）；
/// 拉取在后台完成，序列化与落盘（数百 KB 级）在主线程回调完成。
fn export_to(library: &LibraryUi, path: &std::path::Path) {
    let client = match client(&library.root) {
        Ok(value) => value,
        Err(error) => { library.feedback.set_text(&format!("✘ 导出失败：{error}")); return; }
    };
    let category = selected_category_filter(library);
    library.status.set_text("正在导出自定义词条…");
    run_bg(move || client.export_materials(category.as_deref()), {
        let library = library.clone(); let path = path.to_path_buf();
        move |result: Result<MaterialExport, _>| match result {
            Ok(data) => {
                let count = data.items.len();
                let outcome = serde_json::to_string_pretty(&data)
                    .map_err(|error| format!("序列化失败：{error}"))
                    .and_then(|body| std::fs::write(&path, body).map_err(|error| format!("写入失败：{error}")));
                match outcome {
                    Ok(_) => {
                        library.feedback.set_text(&format!("✔ 导出完成：{count} 条自定义词条已写入 {}。", path.display()));
                        set_bar_status(&library.root, &format!("词条导出：{count} 条"));
                        append_log(&library.root, LogLevel::Success,
                            &format!("词条批量导出：{count} 条 → {}", path.display()));
                    }
                    Err(message) => {
                        library.feedback.set_text(&format!("✘ 导出失败：{message}"));
                        append_log(&library.root, LogLevel::Error, &format!("词条导出落盘失败：{message}"));
                    }
                }
            }
            Err(error) => {
                library.feedback.set_text(&format!("✘ 导出失败：{error}"));
                library.status.set_text(&format!("导出失败：{error}"));
                append_log(&library.root, LogLevel::Error, &format!("词条批量导出失败：{error}"));
            }
        }
    });
}

/// 按当前所选分类重建档案输入行：标题与顺序来自服务端 category_fields（ui::archive_fields），
/// 「当前状态」hint 为用户自填说明（留空即未提供，系统不会代填）。
/// 切换分类、打开页面时调用；重建会清空已填内容（分类语义已变，旧内容不可移植）。
fn rebuild_archive_rows(library: &LibraryUi) {
    while let Some(child) = library.archive_box.first_child() { library.archive_box.remove(&child); }
    let mut rows: Vec<(String, String, gtk::Entry)> = Vec::new();
    let category_id = selected_category_filter(library).unwrap_or_default();
    for (field_key, label) in archive_fields(&library.root, &category_id) {
        let hint = if field_key == "current_status" { "当前状态 / 现状（留空即未提供）" } else { label.as_str() };
        rows.push((field_key, label.clone(), archive_entry_row(library, &label, hint)));
    }
    *library.archives.borrow_mut() = rows;
}
fn archive_entry_row(library: &LibraryUi, title: &str, hint: &str) -> gtk::Entry {
    let entry = gtk::Entry::new();
    entry.set_placeholder_text(Some(hint)); entry.set_max_length(500);
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let label = gtk::Label::new(Some(title)); label.set_width_request(72); label.set_halign(gtk::Align::Start);
    row.append(&label); row.append(&entry);
    library.archive_box.append(&row);
    entry
}
/// 档案输入框按 field_key 返回；空串归一为 None（服务端视为不更新）。
fn archive_text(library: &LibraryUi, field_key: &str) -> Option<String> {
    let text = library.archives.borrow().iter().find(|(key, _, _)| key == field_key)
        .map(|(_, _, entry)| entry.text().trim().to_string())?;
    (!text.is_empty()).then_some(text)
}
fn set_archive_text(library: &LibraryUi, field_key: &str, value: &Option<String>) {
    if let Some((_, _, entry)) = library.archives.borrow().iter().find(|(key, _, _)| key == field_key) {
        entry.set_text(value.as_deref().unwrap_or(""));
    }
}
fn clear_form(library: &LibraryUi) {
    *library.selected.borrow_mut() = None;
    library.name.set_text(""); library.summary.buffer().set_text(""); library.tags.set_text("");
    for (_, _, entry) in library.archives.borrow().iter() { entry.set_text(""); }
    library.confirm.set_visible(false);
    library.form_title.set_text("＋ 新建自定义词条（描述 20～2000 字，标签最多 8 个）");
    library.status.set_text("已清空表单，将创建新词条。");
}
/// 分类筛选值：下拉第 0 项 = 全部分类（None）；其余与 bootstrap catalog 一一对应。
fn selected_category_filter(library: &LibraryUi) -> Option<String> {
    let index = library.category.selected() as usize;
    if index == 0 { return None; }
    library.root.catalog.borrow().get(index - 1).map(|category| category.id.clone())
}
/// 表单落库分类：未连接/「全部分类」时退回 catalog 首项，避免空分类写入。
fn selected_category(library: &LibraryUi) -> String {
    selected_category_filter(library).unwrap_or_else(|| {
        library.root.catalog.borrow().first().map(|category| category.id.clone()).unwrap_or_default()
    })
}
fn set_category(library: &LibraryUi, id: &str) {
    if let Some(index) = library.root.catalog.borrow().iter().position(|category| category.id == id) {
        library.category.set_selected(index as u32 + 1);
    }
}
/// 用最新 bootstrap 的分类重建下拉模型（首项固定「全部分类」）；标签集合未变化时跳过。
fn refresh_categories(library: &LibraryUi) {
    let labels: Vec<String> = {
        let catalog = library.root.catalog.borrow();
        catalog.iter().map(|category| format!("{} {}", category.icon, category.label)).collect()
    };
    if labels.is_empty() { return; }
    let mut all = vec!["全部分类".to_string()];
    all.extend(labels);
    if *library.catalog_labels.borrow() == all { return; }
    *library.catalog_labels.borrow_mut() = all.clone();
    let model = gtk::StringList::new(&all.iter().map(String::as_str).collect::<Vec<_>>());
    library.category.set_model(Some(&model));
    library.category.set_selected(0);
}
/// 每页条数选项：默认值（设置 materials.page.size.default）+ 常用档位，全部夹取在服务端上限内并去重。
fn refresh_size_options(library: &LibraryUi) {
    let limits = library.root.limits.borrow();
    let max = limits.page_size_max.max(1);
    let mut options: Vec<u32> = Vec::new();
    for option in [limits.page_size_default.clamp(1, max), 50, 100, max] {
        if option >= 1 && option <= max && !options.contains(&option) { options.push(option); }
    }
    if options.is_empty() { options.push(1); }
    *library.size_options.borrow_mut() = options.clone();
    let labels: Vec<String> = options.iter().map(|value| format!("每页 {value} 条")).collect();
    let model = gtk::StringList::new(&labels.iter().map(String::as_str).collect::<Vec<_>>());
    library.size.set_model(Some(&model));
    library.size.set_selected(0);
}
fn selected_size(library: &LibraryUi) -> u32 {
    let options = library.size_options.borrow();
    options.get(library.size.selected() as usize).copied().unwrap_or(20)
}
/// 分页状态：总数与每页大小推算最大页；上一页/下一页可用性由当前页与总数推导。
fn update_pagination(library: &LibraryUi) {
    let page = library.page.get().max(1);
    let size = selected_size(library).max(1) as u64;
    let total = library.total.get();
    let max_page = total.div_ceil(size).max(1) as u32;
    library.page_prev.set_sensitive(page > 1);
    library.page_next.set_sensitive(page as u64 * size < total);
    library.page_info.set_text(&format!("第 {page} / {max_page} 页 · 共 {total} 条"));
}

fn item_meta(item: &Material) -> String {
    format!("{} · 状态：{}", source_label(&item.source), status_label(item))
}
fn source_label(source: &str) -> String {
    match source {
        "builtin" => "内置".to_string(),
        "wikipedia" => "联网缓存".to_string(),
        "custom" => "自定义".to_string(),
        other => other.to_string(),
    }
}
fn status_label(item: &Material) -> String {
    if item.status == "DISABLED" { "已停用".to_string() } else { "启用中".to_string() }
}
fn updated_label(item: &Material) -> String {
    item.updated_at.as_ref().map(|value| value.replace('T', " ").trim_end_matches('Z').chars().take(19).collect::<String>())
        .unwrap_or_else(|| "—".to_string())
}
fn table_cell(text: &str, width: i32, header: bool) -> gtk::Label {
    let label = gtk::Label::new(Some(text));
    if width > 0 { label.set_width_request(width); }
    label.set_halign(gtk::Align::Start); label.set_wrap(true); label.set_xalign(0.0);
    label.set_max_width_chars(30);
    if header { label.add_css_class("config-label"); }
    label
}
fn empty_label(text: &str) -> gtk::Label {
    let label = gtk::Label::new(Some(text));
    label.add_css_class("empty-state"); label.set_wrap(true); label.set_xalign(0.0);
    label
}
fn set_margins<W: IsA<gtk::Widget>>(widget: &W, margin: i32) {
    widget.set_margin_top(margin); widget.set_margin_bottom(margin);
    widget.set_margin_start(margin); widget.set_margin_end(margin);
}
fn scrolled<W: IsA<gtk::Widget>>(widget: &W, expand: bool) -> gtk::ScrolledWindow {
    gtk::ScrolledWindow::builder().hexpand(true).vexpand(expand).child(widget).build()
}
fn clear_list(container: &gtk::Box) { while let Some(child) = container.first_child() { container.remove(&child); } }
fn clear_grid(grid: &gtk::Grid) { while let Some(child) = grid.first_child() { grid.remove(&child); } }

#[cfg(test)]
mod tests {
    use super::parse_import_file;

    /// 最小合法词条（六必填 + tags；档案字段可选）。
    fn item(name: &str) -> String {
        format!(
            "{{\"category\":\"character\",\"name\":\"{name}\",\"summary\":\"一段不少于二十字的摘要文本，用于导入校验。\",\"tags\":[\"原型\"]}}"
        )
    }

    #[test]
    fn parses_import_request_shape() {
        // 导入请求体形态 {items:[...]}：直接解析出条目。
        let text = format!("{{\"items\":[{}]}}", item("甲"));
        let payload = parse_import_file(&text).expect("请求体形态应可解析");
        assert_eq!(payload.items.len(), 1);
        assert_eq!(payload.items[0].name, "甲");
        assert_eq!(payload.items[0].category, "character");
    }

    #[test]
    fn parses_export_file_shape_ignoring_unknown_fields() {
        // 本软件导出文件形态 {kind,version,items:[...]}：kind/version 与条目内的 id 均被忽略。
        let mut entry: serde_json::Value =
            serde_json::from_str(&item("乙")).expect("测试词条应为合法 JSON");
        entry
            .as_object_mut()
            .unwrap()
            .insert("id".to_string(), serde_json::json!("ignored"));
        let text =
            serde_json::json!({ "kind": "muse-materials", "version": "1", "items": [entry] })
                .to_string();
        let payload = parse_import_file(&text).expect("导出文件形态应可解析");
        assert_eq!(payload.items.len(), 1);
        assert_eq!(payload.items[0].name, "乙");
    }

    #[test]
    fn rejects_invalid_json() {
        let error = parse_import_file("{ not json").expect_err("坏 JSON 必须报错");
        assert!(
            error.contains("文件不是有效 JSON"),
            "错误文案应指明 JSON 无效：{error}"
        );
    }

    #[test]
    fn rejects_missing_items() {
        let error = parse_import_file("{\"kind\":\"x\"}").expect_err("缺 items 必须报错");
        assert!(
            error.contains("缺少 items"),
            "错误文案应指明缺 items：{error}"
        );
    }

    #[test]
    fn rejects_items_with_wrong_field_types() {
        // items 内字段类型错误（summary 是数字）→ serde 解析失败。
        let text = "{\"items\":[{\"category\":\"character\",\"name\":\"丙\",\"summary\":123,\"tags\":[]}]}";
        let error = parse_import_file(text).expect_err("字段类型错误必须报错");
        assert!(
            error.contains("词条数据无法解析"),
            "错误文案应指明数据不可解析：{error}"
        );
    }

    #[test]
    fn archive_fields_are_optional() {
        // 档案六字段缺省合法（serde default）——预埋/历史文件不因缺档案被拒。
        let payload = parse_import_file(&format!("{{\"items\":[{}]}}", item("丁")))
            .expect("缺档案字段应可解析");
        assert!(payload.items[0].appearance.is_none());
        assert!(payload.items[0].current_status.is_none());
    }
}
