//! 词条管理页装配域（桌面端）：build_page —— 页头/筛选区/三布局视图容器/分页/自定义表单与删除确认的控件装配。
//! 2026-12-09 自 library_window.rs 拆出（规则 22：单文件 ≤800 行）。
//! 数据加载与渲染仍归 library_window.rs；本模块只负责「控件装配 + 交互接线」。

use crate::library_import_export::{choose_export_file, choose_import_file};
use crate::library_window::{
    active_page_slot, clear_form, load, open_create_form, rebuild_archive_rows, refresh_page, save, scrolled, set_margins, table_cell,
    LibraryUi,
};
use crate::run_bg;
use crate::ui::LogLevel;
use crate::ui::Ui;
use crate::ui_shell::attach_context_menu;
use crate::ui_shell::{append_log, client};
use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
/// 构建词条管理页：筛选（分类/状态/排序/关键词/每页）→ 三布局视图 → 分页 → 自定义表单与删除确认。
/// 三布局共用同一份当前页数据，切换布局只重排不重查，筛选与排序状态完整保留。
pub(crate) fn build_page(root: &Ui) -> gtk::Box {
    let page = gtk::Box::new(gtk::Orientation::Vertical, 8);

    // 页头（0.4.0 视觉重构）：标题/说明独立成行，刷新收进页头右侧；工具栏聚焦筛选与视图分区。
    let header = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    header.add_css_class("library-header");
    let head_text = gtk::Box::new(gtk::Orientation::Vertical, 2);
    let header_title = gtk::Label::new(Some("📚 词条管理"));
    header_title.add_css_class("projects-header-title");
    header_title.set_halign(gtk::Align::Start);
    let header_sub = gtk::Label::new(Some("内置 / 联网 / 自定义词条：检索、筛选、分页浏览、状态切换与详情查看；仅自定义可编辑或删除"));
    header_sub.add_css_class("projects-header-sub");
    header_sub.set_halign(gtk::Align::Start);
    header_sub.set_wrap(true);
    header_sub.set_hexpand(true);
    head_text.append(&header_title);
    head_text.append(&header_sub);
    let refresh_button = gtk::Button::with_label("↻ 刷新");
    refresh_button.add_css_class("tool-btn");
    refresh_button.set_tooltip_text(Some("刷新分类下拉与每页选项，并按当前筛选条件重载词条列表"));
    header.append(&head_text);
    header.append(&refresh_button);
    page.append(&header);

    // 筛选工具卡（0.4.0 视觉重构）：分类/状态/排序/关键词/检索/每页归拢一卡，卡头小标题点明分区职责。
    let filter_card = gtk::Box::new(gtk::Orientation::Vertical, 8);
    filter_card.add_css_class("panel-card");
    let filter_title = gtk::Label::new(Some("筛选与检索"));
    filter_title.add_css_class("library-group-title");
    filter_title.set_halign(gtk::Align::Start);
    // 标题行右侧放「清除全部筛选」：行业实践（素材库调研条目 7）要求筛选状态可见且可一键清空，
    // 否则用户只能逐个把分类/状态/排序/关键词/每页改回去（反面模式：筛选状态黑箱）。
    let filter_head = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let filter_head_spacer = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    filter_head_spacer.set_hexpand(true);
    let clear_filters_button = gtk::Button::with_label("清除全部筛选");
    clear_filters_button.add_css_class("btn-soft");
    clear_filters_button.set_tooltip_text(Some("把分类、状态、排序、关键词与每页恢复为初始值，并立即重新检索"));
    filter_head.append(&filter_title);
    filter_head.append(&filter_head_spacer);
    filter_head.append(&clear_filters_button);
    filter_card.append(&filter_head);
    let filters = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let category = gtk::DropDown::from_strings(&["（等待连接服务）"]);
    crate::ui_shortcuts::accessible_name(&category, "分类筛选");
    category.set_tooltip_text(Some("按分类筛选；「全部分类」浏览全部"));
    let status_filter = gtk::DropDown::from_strings(&["全部状态", "启用中", "已停用"]);
    crate::ui_shortcuts::accessible_name(&status_filter, "状态筛选");
    status_filter.set_tooltip_text(Some("停用词条不参与抽卡，但可在此管理与恢复"));
    let sort = gtk::DropDown::from_strings(&["最新优先", "名称升序"]);
    crate::ui_shortcuts::accessible_name(&sort, "排序方式");
    sort.set_tooltip_text(Some("排序方式；切换布局后保持"));
    let search = gtk::Entry::new();
    search.set_placeholder_text(Some("搜索名称、描述或标签"));
    crate::ui_shortcuts::accessible_name(&search, "搜索词条");
    search.set_hexpand(true);
    let search_button = gtk::Button::with_label("检索");
    search_button.add_css_class("btn-soft");
    // 首建占位不写数字：进入词条管理页时 refresh_size_options 会用 materials.page.size.* 重建选项
    // （library_window.rs:66），静态串里的「20」会在设置变更后成为说谎文案。
    let size = gtk::DropDown::from_strings(&["每页（载入中）"]);
    crate::ui_shortcuts::accessible_name(&size, "每页条数");
    size.set_tooltip_text(Some("每页条数；上限来自服务端设置 materials.page.size.max"));
    filters.append(&category);
    filters.append(&status_filter);
    filters.append(&sort);
    filters.append(&search);
    filters.append(&search_button);
    filters.append(&size);
    filter_card.append(&filters);
    page.append(&filter_card);

    // 三布局切换：StackSwitcher 驱动可见子页；三视图各自渲染 current 快照，数据一致。
    let view_stack = gtk::Stack::new();
    view_stack.set_hexpand(true);
    view_stack.set_vexpand(true);
    view_stack.set_transition_type(gtk::StackTransitionType::Crossfade);
    let list = gtk::Box::new(gtk::Orientation::Vertical, 8);
    set_margins(&list, 4);
    view_stack.add_titled(&scrolled(&list, true), Some("list"), "列表视图");
    let cards = gtk::Grid::new();
    cards.set_column_homogeneous(true);
    cards.set_row_spacing(8);
    cards.set_column_spacing(8);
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
    table_wrap.append(&table_head);
    table_wrap.append(&scrolled(&table, true));
    view_stack.add_titled(&table_wrap, Some("table"), "表格视图");
    // 结果卡（重设计）：词条列表独立成卡——卡头 = 视图切换 + 新建/导入/导出，卡体 = 三布局视图，
    // 卡尾 = 分页。检索（卡 A）→ 结果（卡 B）→ 编辑（卡 C）三段分区，意图各自单一。
    let result_card = gtk::Box::new(gtk::Orientation::Vertical, 8);
    result_card.add_css_class("panel-card");
    let result_head = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let switcher = gtk::StackSwitcher::new();
    switcher.set_stack(Some(&view_stack));
    switcher.set_halign(gtk::Align::Start);
    result_head.append(&switcher);
    result_head.set_hexpand(true);
    // 批量导入导出（V14）：置于布局切换右侧；导出仅含当前用户自定义词条（含停用），导出文件可直接回灌。
    let import_button = gtk::Button::with_label("导入");
    import_button.add_css_class("btn-soft");
    import_button.set_tooltip_text(Some("从本软件导出的 JSON 文件批量导入自定义词条；同名词条自动跳过，单条失败不阻断"));
    let export_button = gtk::Button::with_label("导出");
    export_button.add_css_class("btn-soft");
    export_button.set_tooltip_text(Some("将当前用户的自定义词条（含停用）导出为 JSON 文件；按当前分类筛选过滤"));
    let switcher_spacer = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    switcher_spacer.set_hexpand(true);
    let new_button = gtk::Button::with_label("＋ 新建词条");
    new_button.add_css_class("btn-primary");
    new_button.set_tooltip_text(Some("新建一条自定义词条：保存后立即参与抽卡"));
    result_head.append(&switcher_spacer);
    result_head.append(&new_button);
    result_head.append(&import_button);
    result_head.append(&export_button);
    result_card.append(&result_head);
    result_card.append(&view_stack);

    // 分页（结果卡卡尾）：翻页控件收进结果卡，不再独立成卡。
    let pagination = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let page_prev = gtk::Button::with_label("上一页");
    page_prev.add_css_class("btn-soft");
    page_prev.set_sensitive(false);
    let page_info = gtk::Label::new(Some("第 1 / 1 页 · 共 0 条"));
    page_info.set_hexpand(true);
    page_info.set_halign(gtk::Align::Center);
    page_info.add_css_class("dim-label");
    let page_next = gtk::Button::with_label("下一页");
    page_next.add_css_class("btn-soft");
    page_next.set_sensitive(false);
    pagination.append(&page_prev);
    pagination.append(&page_info);
    pagination.append(&page_next);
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
    // 折叠态占位标题不写任何数字：打开时由 clear_form / open_new 用服务端设置重写（见 library_window），
    // 静态串写死数字会在设置变更后成为说谎的界面文案。
    let form_title = gtk::Label::new(Some("＋ 新建自定义词条"));
    form_title.set_halign(gtk::Align::Start);
    form_title.add_css_class("heading");
    form_head.append(&form_badge);
    form_head.append(&form_title);
    form.append(&form_head);
    let name = gtk::Entry::new();
    // The name limit comes from the server (material.name.max.length), so the input limit and the placeholder
    // follow the database instead of a hard-coded 120 (反硬编码：改库即时生效，三端口径一致)。
    let name_max = root.limits.borrow().material_name_max_length;
    name.set_placeholder_text(Some(&format!("素材名称（1～{name_max} 字）")));
    crate::ui_shortcuts::accessible_name(&name, "素材名称");
    name.set_max_length(name_max as i32);
    form.append(&name);
    let summary = gtk::TextView::builder().wrap_mode(gtk::WrapMode::WordChar).build();
    summary.set_size_request(-1, 110);
    crate::ui_shortcuts::accessible_name(&summary, "素材描述");
    // A GTK TextView has no max-length API, so the description limits (material.summary.min.length /
    // material.summary.max.length) are shown as a live counter instead of silently letting the server reject it.
    let summary_min = root.limits.borrow().material_summary_min_length;
    let summary_max = root.limits.borrow().material_summary_max_length;
    let summary_counter = gtk::Label::new(Some(&format!("已输入 0 字（需 {summary_min}～{summary_max} 字）")));
    summary_counter.add_css_class("dim-label");
    summary_counter.set_halign(gtk::Align::Start);
    {
        let counter = summary_counter.clone();
        let buffer = summary.buffer();
        buffer.connect_changed(move |buffer| {
            let count = buffer.text(&buffer.start_iter(), &buffer.end_iter(), false).chars().count() as u32;
            let over = count > summary_max;
            let short = count < summary_min;
            let hint = if over {
                "已超出上限"
            } else if short {
                "尚未达到最小长度"
            } else {
                "长度合适"
            };
            counter.set_text(&format!("已输入 {count} 字（需 {summary_min}～{summary_max} 字 · {hint}）"));
        });
    }
    let summary_frame = gtk::Frame::new(Some("素材描述"));
    let summary_box = gtk::Box::new(gtk::Orientation::Vertical, 2);
    summary_box.append(&summary);
    summary_box.append(&summary_counter);
    summary_frame.set_child(Some(&summary_box));
    form.append(&summary_frame);
    let tags = gtk::Entry::new();
    // The single-tag length limit comes from the server (material.tag.max.length).
    let tag_max = root.limits.borrow().material_tag_max_length;
    tags.set_placeholder_text(Some(&format!("标签：用中文或英文逗号分隔（单个最多 {tag_max} 字）")));
    crate::ui_shortcuts::accessible_name(&tags, "素材标签");
    tags.set_max_length(tag_max as i32);
    form.append(&tags);
    let archive_box = gtk::Box::new(gtk::Orientation::Vertical, 4);
    set_margins(&archive_box, 4);
    // 档案单字段上限读服务端下发的 material.archive.field.max.length（V16 起库为单一事实源）：
    // 标题文案与输入框上限同源，改库即时生效，桌面端不再写死 500（反硬编码 QLT-03/DAT-04）。
    let archive_max = root.limits.borrow().archive_field_max_length;
    let archive_frame = gtk::Frame::new(Some(&format!("档案（标题随所选分类变化；选填，每项最多 {archive_max} 字）")));
    archive_frame.set_child(Some(&archive_box));
    form.append(&archive_frame);
    let actions = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let save_button = gtk::Button::with_label("保存素材");
    save_button.add_css_class("btn-primary");
    let delete_button = gtk::Button::with_label("删除所选");
    delete_button.add_css_class("btn-soft");
    let form_cancel = gtk::Button::with_label("取消");
    form_cancel.add_css_class("btn-soft");
    form_cancel.set_tooltip_text(Some("收起表单并清空已填内容（自定义词条不受影响）"));
    actions.append(&save_button);
    actions.append(&delete_button);
    actions.append(&form_cancel);
    form.append(&actions);
    // 行内删除确认：不用系统弹窗；点「删除所选」后就地展开，二次确认后执行删除并即时刷新列表。
    let confirm = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let confirm_text = gtk::Label::new(Some("确认删除所选自定义素材？删除不可恢复；内置与联网词条不受影响。"));
    confirm_text.set_halign(gtk::Align::Start);
    confirm_text.set_hexpand(true);
    confirm_text.set_wrap(true);
    let confirm_yes = gtk::Button::with_label("确认删除");
    confirm_yes.add_css_class("btn-soft");
    let confirm_no = gtk::Button::with_label("取消");
    confirm_no.add_css_class("btn-soft");
    confirm.append(&confirm_text);
    confirm.append(&confirm_yes);
    confirm.append(&confirm_no);
    confirm.set_visible(false);
    form.append(&confirm);
    let status = gtk::Label::new(Some("正在加载词条…"));
    status.set_halign(gtk::Align::Start);
    status.set_wrap(true);
    form.append(&status);
    let feedback = gtk::Label::new(None);
    feedback.set_halign(gtk::Align::Start);
    feedback.set_wrap(true);
    feedback.set_selectable(true);
    form.append(&feedback);
    form_revealer.set_child(Some(&form));
    page.append(&form_revealer);

    let size_options: Rc<RefCell<Vec<u32>>> = Rc::new(RefCell::new(Vec::new()));
    let form_cancel_btn = form_cancel.clone();
    let library = LibraryUi {
        root: root.clone(),
        category,
        status_filter,
        sort,
        search,
        size,
        list: list.clone(),
        cards: cards.clone(),
        table: table.clone(),
        page_prev: page_prev.clone(),
        page_next: page_next.clone(),
        page_info,
        name,
        summary,
        tags,
        archive_box,
        archives: Rc::new(RefCell::new(Vec::new())),
        confirm,
        form_revealer,
        form_title,
        status,
        feedback,
        selected: Rc::new(RefCell::new(None)),
        current: Rc::new(RefCell::new(Vec::new())),
        page: Rc::new(Cell::new(1)),
        total: Rc::new(Cell::new(0)),
        size_options,
        catalog_labels: Rc::new(RefCell::new(Vec::new())),
    };
    rebuild_archive_rows(&library);
    active_page_slot().with(|cell| *cell.borrow_mut() = Some(library.clone()));
    library.category.connect_selected_notify({
        let library = library.clone();
        move |_| {
            *library.selected.borrow_mut() = None;
            rebuild_archive_rows(&library);
            library.page.set(1);
            load(&library);
        }
    });
    library.status_filter.connect_selected_notify({
        let library = library.clone();
        move |_| {
            library.page.set(1);
            load(&library);
        }
    });
    library.sort.connect_selected_notify({
        let library = library.clone();
        move |_| load(&library)
    });
    library.size.connect_selected_notify({
        let library = library.clone();
        move |_| {
            library.page.set(1);
            load(&library);
        }
    });
    search_button.connect_clicked({
        let library = library.clone();
        move |_| {
            library.page.set(1);
            load(&library);
        }
    });
    // 清除全部筛选：把五个筛选控件恢复初始值（分类首项=全部分类 / 状态首项=全部 / 排序首项=最新优先 /
    // 关键词清空 / 每页首项），再回到第 1 页并立即重查——避免用户逐个改回去（行业实践反面模式：筛选状态黑箱）。
    clear_filters_button.connect_clicked({
        let library = library.clone();
        move |_| {
            library.category.set_selected(0);
            library.status_filter.set_selected(0);
            library.sort.set_selected(0);
            library.size.set_selected(0);
            library.search.set_text("");
            library.page.set(1);
            load(&library);
            library.status.set_text("已清除全部筛选条件。");
        }
    });
    library.search.connect_activate({
        let library = library.clone();
        move |_| {
            library.page.set(1);
            load(&library);
        }
    });
    save_button.connect_clicked({
        let library = library.clone();
        move |_| save(&library)
    });
    delete_button.connect_clicked({
        let confirm = library.confirm.clone();
        move |_| confirm.set_visible(true)
    });
    confirm_no.connect_clicked({
        let confirm = library.confirm.clone();
        move |_| confirm.set_visible(false)
    });
    confirm_yes.connect_clicked({
        let library = library.clone();
        let confirm = library.confirm.clone();
        move |_| {
            let Some(id) = library.selected.borrow().clone() else {
                library.status.set_text("请先点击一条自定义词条的「编辑」按钮，再进行删除。");
                return;
            };
            let client = match client(&library.root) {
                Ok(value) => value,
                Err(error) => {
                    library.feedback.set_text(&format!("✘ 删除失败：{error}"));
                    return;
                }
            };
            library.status.set_text("正在删除所选自定义词条…");
            run_bg(move || client.delete_material(&id), {
                let library = library.clone();
                let confirm = confirm.clone();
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
        }
    });
    page_prev.connect_clicked({
        let library = library.clone();
        move |_| {
            library.page.set(library.page.get().saturating_sub(1).max(1));
            load(&library);
        }
    });
    page_next.connect_clicked({
        let library = library.clone();
        move |_| {
            library.page.set(library.page.get() + 1);
            load(&library);
        }
    });
    import_button.connect_clicked({
        let library = library.clone();
        move |_| choose_import_file(&library)
    });
    export_button.connect_clicked({
        let library = library.clone();
        move |_| choose_export_file(&library)
    });
    // 新建词条（重设计）：结果卡卡头主按钮 + 视图区右键两个入口，同一动作——清空表单（退出编辑态）、
    // 展开编辑卡、切到新建模式标题并聚焦名称输入框。
    new_button.connect_clicked({
        let library = library.clone();
        move |_| open_create_form(&library)
    });
    form_cancel_btn.connect_clicked({
        let library = library.clone();
        move |_| {
            library.form_revealer.set_reveal_child(false);
            clear_form(&library);
        }
    });
    attach_context_menu(
        &view_stack,
        vec![(
            "✚ 新建词条…",
            Rc::new({
                let library = library.clone();
                move || open_create_form(&library)
            }),
        )],
    );
    // 页头刷新：与进入页面时的 refresh_page 同一路径（重建分类/每页选项 + 按当前筛选重载）。
    refresh_button.connect_clicked(move |_| refresh_page());
    page
}
