use crate::run_bg;
use crate::ui::{client, Ui};
use gtk::prelude::*;
use muse_core::{Material, MaterialInput};
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Clone)]
struct LibraryUi {
    root: Ui,
    category: gtk::DropDown,
    search: gtk::Entry,
    list: gtk::Box,
    name: gtk::Entry,
    summary: gtk::TextView,
    tags: gtk::Entry,
    /// 档案输入行（field_key, label, Entry)：标题与顺序随所选分类、来自服务端 category_fields 下发，
    /// 切换分类时整组重建；读写按 field_key 索引，不依赖行位置。
    archive_box: gtk::Box,
    archives: Rc<RefCell<Vec<(String, String, gtk::Entry)>>>,
    selected: Rc<RefCell<Option<String>>>,
    /// 已应用过的分类下拉标签：与 catalog 一致时跳过重建，避免 set_model 触发多余的选中通知。
    catalog_labels: Rc<RefCell<Vec<String>>>,
    status: gtk::Label,
}

thread_local! {
    /// 词条管理页实例：页面常驻主页面栈，进入页面时刷新（重建分类下拉 + 重载列表）。
    static ACTIVE_PAGE: RefCell<Option<LibraryUi>> = const { RefCell::new(None) };
}

/// 构建词条管理页（词条管理模块的完整内容区）：检索 + 素材列表 + 自定义表单，全部页内完成、无弹窗。
/// 宽屏为「列表 | 表单」双栏，窄屏自动纵向堆叠（由 Responsive 按窗口宽度驱动）。
pub(crate) fn build_page(root: &Ui) -> gtk::Box {
    let page = gtk::Box::new(gtk::Orientation::Vertical, 8);

    let header = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let header_title = gtk::Label::new(Some("素材库"));
    header_title.add_css_class("section-title"); header_title.set_halign(gtk::Align::Start);
    let header_sub = gtk::Label::new(Some("内置 / 联网 / 自定义；仅自定义素材可编辑或删除"));
    header_sub.add_css_class("dim-label"); header_sub.set_valign(gtk::Align::Center);
    header_sub.set_hexpand(true);
    header.append(&header_title); header.append(&header_sub);
    page.append(&header);

    let filters = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let category = gtk::DropDown::from_strings(&["（等待连接服务）"]);
    let search = gtk::Entry::new();
    search.set_placeholder_text(Some("搜索名称、描述或标签")); search.set_hexpand(true);
    let search_button = gtk::Button::with_label("检索"); search_button.add_css_class("btn-soft");
    filters.append(&category); filters.append(&search); filters.append(&search_button);
    page.append(&filters);

    // 列表 | 表单：宽屏双栏、窄屏堆叠（双栏阈值 960，宽于抽卡页的 880）。
    let paned = gtk::Paned::new(gtk::Orientation::Horizontal);
    paned.set_hexpand(true); paned.set_vexpand(true);
    paned.set_position(460);
    paned.set_shrink_start_child(false);
    root.responsive.register_paned(&paned, 960, 460, 380);

    let list = gtk::Box::new(gtk::Orientation::Vertical, 8);
    let list_panel = gtk::Box::new(gtk::Orientation::Vertical, 6);
    let list_title = gtk::Label::new(Some("素材列表"));
    list_title.add_css_class("config-label"); list_title.set_halign(gtk::Align::Start);
    list_panel.append(&list_title);
    list_panel.append(&scrolled(&list, true));
    paned.set_start_child(Some(&list_panel));

    let form = gtk::Box::new(gtk::Orientation::Vertical, 8);
    let form_title = gtk::Label::new(Some("自定义素材（描述 20～2000 字，标签最多 8 个）"));
    form_title.set_halign(gtk::Align::Start); form_title.add_css_class("heading");
    form.append(&form_title);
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
    let new_button = gtk::Button::with_label("新建 / 清空"); new_button.add_css_class("btn-soft");
    let save_button = gtk::Button::with_label("保存素材"); save_button.add_css_class("btn-primary");
    let delete_button = gtk::Button::with_label("删除所选"); delete_button.add_css_class("btn-soft");
    actions.append(&new_button); actions.append(&save_button); actions.append(&delete_button);
    form.append(&actions);
    // 行内删除确认：不用弹窗；默认隐藏，点「删除所选」后就地展开。
    let confirm = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let confirm_text = gtk::Label::new(Some("确认删除所选自定义素材？不可恢复；内置与联网素材不受影响。"));
    confirm_text.set_halign(gtk::Align::Start); confirm_text.set_hexpand(true);
    let confirm_yes = gtk::Button::with_label("确认删除"); confirm_yes.add_css_class("btn-soft");
    let confirm_no = gtk::Button::with_label("取消"); confirm_no.add_css_class("btn-soft");
    confirm.append(&confirm_text); confirm.append(&confirm_yes); confirm.append(&confirm_no);
    confirm.set_visible(false);
    form.append(&confirm);
    let status = gtk::Label::new(Some("正在加载素材…"));
    status.set_halign(gtk::Align::Start); status.set_wrap(true);
    form.append(&status);
    paned.set_end_child(Some(&form));
    page.append(&paned);

    let library = LibraryUi { root: root.clone(), category, search, list, name, summary, tags, archive_box,
        archives: Rc::new(RefCell::new(Vec::new())), selected: Rc::new(RefCell::new(None)),
        catalog_labels: Rc::new(RefCell::new(Vec::new())), status };
    rebuild_archive_rows(&library);
    ACTIVE_PAGE.with(|cell| *cell.borrow_mut() = Some(library.clone()));
    library.category.connect_selected_notify({ let library = library.clone(); move |_| {
        *library.selected.borrow_mut() = None;
        rebuild_archive_rows(&library);
        load(&library);
    }});
    search_button.connect_clicked({ let library = library.clone(); move |_| load(&library) });
    library.search.connect_activate({ let library = library.clone(); move |_| load(&library) });
    new_button.connect_clicked({ let library = library.clone(); move |_| clear_form(&library) });
    save_button.connect_clicked({ let library = library.clone(); move |_| save(&library) });
    delete_button.connect_clicked({ let confirm = confirm.clone(); move |_| confirm.set_visible(true) });
    confirm_no.connect_clicked({ let confirm = confirm.clone(); move |_| confirm.set_visible(false) });
    confirm_yes.connect_clicked({ let library = library.clone(); let confirm = confirm.clone(); move |_| {
        let Some(id) = library.selected.borrow().clone() else {
            library.status.set_text("请先点击一条自定义素材的「编辑」按钮，再进行删除。"); return;
        };
        let client = match client(&library.root) { Ok(value) => value, Err(error) => { library.status.set_text(&error); return; } };
        run_bg(move || client.delete_material(&id), {
            let library = library.clone(); let confirm = confirm.clone();
            move |result: Result<muse_core::DeleteResponse, _>| match result {
                Ok(_) => { confirm.set_visible(false); clear_form(&library); load(&library); }
                Err(error) => library.status.set_text(&format!("删除失败：{error}")),
            }
        });
    }});
    page
}

/// 每次进入词条管理页：按最新 bootstrap 重建分类下拉，并重载素材列表。
pub(crate) fn refresh_page() {
    ACTIVE_PAGE.with(|cell| {
        let binding = cell.borrow();
        let Some(library) = binding.as_ref() else { return };
        refresh_categories(library);
        load(library);
    });
}

fn load(library: &LibraryUi) {
    let client = match client(&library.root) { Ok(value) => value, Err(error) => { library.status.set_text(&error); return; } };
    let category = selected_category(library);
    let query = library.search.text().to_string();
    library.status.set_text("正在检索素材…");
    run_bg(move || client.materials(&category, &query, 200), {
        let library = library.clone();
        move |result: Result<Vec<Material>, _>| match result {
            Ok(items) => {
                clear_list(&library.list);
                if items.is_empty() { library.list.append(&gtk::Label::new(Some("没有匹配素材，可在右侧新建自定义素材。"))); }
                for item in &items { add_material_row(&library, item.clone()); }
                library.status.set_text(&format!("当前显示 {} 条素材；只有 custom 来源可编辑或删除。", items.len()));
            }
            Err(error) => library.status.set_text(&format!("素材加载失败：{error}")),
        }
    });
}

fn add_material_row(library: &LibraryUi, item: Material) {
    let frame = gtk::Frame::new(None);
    let row = gtk::Box::new(gtk::Orientation::Vertical, 4);
    set_margins(&row, 8);
    let title = gtk::Label::new(Some(&format!("{} · {} · {}",
        crate::ui::category_display(&library.root, &item.category), item.name, item.source)));
    title.set_halign(gtk::Align::Start); title.add_css_class("heading");
    let summary = gtk::Label::new(Some(&item.summary));
    summary.set_halign(gtk::Align::Start); summary.set_wrap(true); summary.set_xalign(0.0);
    row.append(&title); row.append(&summary);
    if item.source == "custom" {
        let edit = gtk::Button::with_label("编辑");
        edit.set_halign(gtk::Align::Start); edit.add_css_class("btn-soft");
        edit.connect_clicked({
            let library = library.clone(); let item = item.clone();
            move |_| {
                set_category(&library, &item.category);
                *library.selected.borrow_mut() = Some(item.id.clone());
                library.name.set_text(&item.name);
                library.summary.buffer().set_text(&item.summary);
                library.tags.set_text(&item.tags.join(","));
                set_archive_text(&library, "appearance", &item.appearance);
                set_archive_text(&library, "personality", &item.personality);
                set_archive_text(&library, "background", &item.background);
                set_archive_text(&library, "abilities", &item.abilities);
                set_archive_text(&library, "habits", &item.habits);
                set_archive_text(&library, "relations", &item.relations);
                set_archive_text(&library, "current_status", &item.current_status);
                library.status.set_text("正在编辑自定义素材；保存将更新原记录。");
            }
        });
        row.append(&edit);
    }
    frame.set_child(Some(&row)); library.list.append(&frame);
}

fn save(library: &LibraryUi) {
    let input = input_from(library);
    if input.name.trim().is_empty() || input.summary.trim().is_empty() {
        library.status.set_text("名称和描述不能为空；描述需为 20～2000 字。"); return;
    }
    let client = match client(&library.root) { Ok(value) => value, Err(error) => { library.status.set_text(&error); return; } };
    let selected = library.selected.borrow().clone();
    let updating = selected.is_some();
    library.status.set_text(if updating { "正在更新自定义素材…" } else { "正在创建自定义素材…" });
    run_bg(move || match selected {
        Some(id) => client.update_material(&id, &input),
        None => client.create_material(&input),
    }, {
        let library = library.clone();
        move |result: Result<Material, _>| match result {
            Ok(_) => { clear_form(&library); load(&library); }
            Err(error) => library.status.set_text(&format!("保存失败：{error}")),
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
        appearance: archive_text(&library, "appearance"),
        personality: archive_text(&library, "personality"),
        background: archive_text(&library, "background"),
        abilities: archive_text(&library, "abilities"),
        habits: archive_text(&library, "habits"),
        relations: archive_text(&library, "relations"),
        current_status: archive_text(&library, "current_status"),
    }
}
/// 按当前所选分类重建档案输入行：标题与顺序来自服务端 category_fields（ui::archive_fields），
/// 「当前状态」hint 为用户自填说明（留空即未提供，系统不会代填）。
/// 切换分类、打开页面时调用；重建会清空已填内容（分类语义已变，旧内容不可移植）。
fn rebuild_archive_rows(library: &LibraryUi) {
    while let Some(child) = library.archive_box.first_child() { library.archive_box.remove(&child); }
    let mut rows: Vec<(String, String, gtk::Entry)> = Vec::new();
    let category_id = selected_category(library);
    for (field_key, label) in crate::ui::archive_fields(&library.root, &category_id) {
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
    library.status.set_text("已清空表单，将创建新素材。");
}
/// 分类下拉与 catalog 顺序一一对应；catalog 为空（未连接）时下拉保持占位，由服务端返回全部素材。
fn selected_category(library: &LibraryUi) -> String {
    let catalog = library.root.catalog.borrow();
    catalog.get(library.category.selected() as usize)
        .map(|category| category.id.clone())
        .unwrap_or_default()
}
/// 用最新 bootstrap 的分类重建下拉模型；标签集合未变化时跳过，避免 set_model 触发多余的选中通知。
fn refresh_categories(library: &LibraryUi) {
    let labels: Vec<String> = {
        let catalog = library.root.catalog.borrow();
        catalog.iter().map(|category| format!("{} {}", category.icon, category.label)).collect()
    };
    if labels.is_empty() || *library.catalog_labels.borrow() == labels { return; }
    *library.catalog_labels.borrow_mut() = labels.clone();
    let model = gtk::StringList::new(&labels.iter().map(String::as_str).collect::<Vec<_>>());
    library.category.set_model(Some(&model));
}
fn set_category(library: &LibraryUi, id: &str) {
    if let Some(index) = library.root.catalog.borrow().iter().position(|category| category.id == id) {
        library.category.set_selected(index as u32);
    }
}
fn set_margins<W: IsA<gtk::Widget>>(widget: &W, margin: i32) {
    widget.set_margin_top(margin); widget.set_margin_bottom(margin);
    widget.set_margin_start(margin); widget.set_margin_end(margin);
}
fn scrolled<W: IsA<gtk::Widget>>(widget: &W, expand: bool) -> gtk::ScrolledWindow {
    gtk::ScrolledWindow::builder().hexpand(true).vexpand(expand).child(widget).build()
}
fn clear_list(container: &gtk::Box) { while let Some(child) = container.first_child() { container.remove(&child); } }