use crate::run_bg;
use crate::ui::{client, Ui};
use gtk::prelude::*;
use muse_core::{Material, MaterialInput};
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Clone)]
struct LibraryUi {
    root: Ui,
    window: gtk::Window,
    category: gtk::DropDown,
    search: gtk::Entry,
    list: gtk::Box,
    name: gtk::Entry,
    summary: gtk::TextView,
    tags: gtk::Entry,
    /// 档案输入行（六档案 + 当前状态共 7 行）：标题随所选分类变化，切换分类时整组重建。
    archive_box: gtk::Box,
    archives: Rc<RefCell<Vec<(String, gtk::Entry)>>>,
    selected: Rc<RefCell<Option<String>>>,
    status: gtk::Label,
}

/// 第七档案「当前状态」为用户自填字段：留空即「未提供」，系统不会代填
/// （性别/生辰八字/星座/爱好/武力值/身高/体型/三围等未提供字段不进入表单与服务端结构）。
/// 六档案标题由 crate::ui::archive_titles 按所选分类动态给出，与本文件表单共用同一套语义。
const CURRENT_STATUS_FIELD: (&str, &str) = ("当前状态", "当前状态 / 现状：如 仍在寻找画问号的海岸；留空即未提供");

pub(crate) fn show(root: &Ui) {
    let window = gtk::Window::builder().title("素材库 · 内置 / 联网 / 自定义")
        .transient_for(&root.window).modal(true).default_width(1040).default_height(760).build();
    let container = gtk::Box::new(gtk::Orientation::Vertical, 10);
    set_margins(&container, 12);
    let filters = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let catalog = root.catalog.borrow().clone();
    let labels: Vec<String> = if catalog.is_empty() {
        vec!["（等待连接服务）".to_string()]
    } else {
        catalog.iter().map(|c| format!("{} {}", c.icon, c.label)).collect()
    };
    let category = gtk::DropDown::from_strings(&labels.iter().map(String::as_str).collect::<Vec<_>>());
    let search = gtk::Entry::new();
    search.set_placeholder_text(Some("搜索名称、描述或标签")); search.set_hexpand(true);
    let search_button = gtk::Button::with_label("检索");
    filters.append(&category); filters.append(&search); filters.append(&search_button);
    container.append(&filters);
    let list = gtk::Box::new(gtk::Orientation::Vertical, 8);
    container.append(&scrolled(&list, true));

    let form_title = gtk::Label::new(Some("自定义素材（描述 20～2000 字，标签最多 8 个）"));
    form_title.set_halign(gtk::Align::Start); form_title.add_css_class("heading");
    container.append(&form_title);
    let name = gtk::Entry::new(); name.set_placeholder_text(Some("素材名称（1～120 字）")); name.set_max_length(120);
    container.append(&name);
    let summary = gtk::TextView::builder().wrap_mode(gtk::WrapMode::WordChar).build();
    summary.set_size_request(-1, 110);
    let summary_frame = gtk::Frame::new(Some("素材描述"));
    summary_frame.set_child(Some(&summary)); container.append(&summary_frame);
    let tags = gtk::Entry::new(); tags.set_placeholder_text(Some("标签：用中文或英文逗号分隔"));
    container.append(&tags);
    let archive_box = gtk::Box::new(gtk::Orientation::Vertical, 4);
    set_margins(&archive_box, 4);
    let archive_frame = gtk::Frame::new(Some("档案（六档案 + 当前状态；标题随所选分类变化，可选，每项最多 500 字）"));
    archive_frame.set_child(Some(&archive_box)); container.append(&archive_frame);
    let actions = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let new_button = gtk::Button::with_label("新建 / 清空");
    let save_button = gtk::Button::with_label("保存素材"); save_button.add_css_class("suggested-action");
    let delete_button = gtk::Button::with_label("删除所选自定义素材");
    actions.append(&new_button); actions.append(&save_button); actions.append(&delete_button);
    container.append(&actions);
    let status = gtk::Label::new(Some("正在加载素材…")); status.set_halign(gtk::Align::Start); status.set_wrap(true);
    container.append(&status);
    window.set_child(Some(&container));
    let library = LibraryUi { root: root.clone(), window: window.clone(), category, search, list, name, summary, tags, archive_box,
        archives: Rc::new(RefCell::new(Vec::new())),
        selected: Rc::new(RefCell::new(None)), status };
    rebuild_archive_rows(&library);
    library.category.connect_selected_notify({ let library = library.clone(); move |_| {
        *library.selected.borrow_mut() = None;
        rebuild_archive_rows(&library);
        load(&library);
    }});
    search_button.connect_clicked({ let library = library.clone(); move |_| load(&library) });
    library.search.connect_activate({ let library = library.clone(); move |_| load(&library) });
    new_button.connect_clicked({ let library = library.clone(); move |_| clear_form(&library) });
    save_button.connect_clicked({ let library = library.clone(); move |_| save(&library) });
    delete_button.connect_clicked({ let library = library.clone(); move |_| confirm_delete(&library) });
    load(&library);
    window.present();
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
                if items.is_empty() { library.list.append(&gtk::Label::new(Some("没有匹配素材，可在下方新建自定义素材。"))); }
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
        let edit = gtk::Button::with_label("编辑此自定义素材");
        edit.set_halign(gtk::Align::Start);
        edit.connect_clicked({
            let library = library.clone(); let item = item.clone();
            move |_| {
                set_category(&library, &item.category);
                *library.selected.borrow_mut() = Some(item.id.clone());
                library.name.set_text(&item.name);
                library.summary.buffer().set_text(&item.summary);
                library.tags.set_text(&item.tags.join(","));
                set_archive_text(&library, 0, &item.appearance);
                set_archive_text(&library, 1, &item.personality);
                set_archive_text(&library, 2, &item.background);
                set_archive_text(&library, 3, &item.abilities);
                set_archive_text(&library, 4, &item.habits);
                set_archive_text(&library, 5, &item.relations);
                set_archive_text(&library, 6, &item.current_status);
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
            Ok(_) => {
                clear_form(&library);
                load(&library);
            }
            Err(error) => library.status.set_text(&format!("保存失败：{error}")),
        }
    });
}

fn confirm_delete(library: &LibraryUi) {
    let Some(id) = library.selected.borrow().clone() else {
        library.status.set_text("请先点击一条自定义素材的“编辑”按钮，再进行删除。"); return;
    };
    let dialog = gtk::MessageDialog::new(Some(&library.window), gtk::DialogFlags::MODAL,
        gtk::MessageType::Warning, gtk::ButtonsType::YesNo, "确定删除这条自定义素材？");
    dialog.set_secondary_text(Some("此操作不可撤销；内置和联网素材不会被删除。"));
    dialog.connect_response({
        let library = library.clone();
        move |dialog, response| {
            dialog.close();
            if response != gtk::ResponseType::Yes { return; }
            let client = match client(&library.root) { Ok(value) => value, Err(error) => { library.status.set_text(&error); return; } };
            let id = id.clone();
            run_bg(move || client.delete_material(&id), {
                let library = library.clone();
                move |result: Result<muse_core::DeleteResponse, _>| match result {
                    Ok(_) => { clear_form(&library); load(&library); }
                    Err(error) => library.status.set_text(&format!("删除失败：{error}")),
                }
            });
        }
    });
    dialog.present();
}

fn input_from(library: &LibraryUi) -> MaterialInput {
    let summary = library.summary.buffer();
    let tags = library.tags.text().replace('，', ",");
    MaterialInput {
        category: selected_category(library),
        name: library.name.text().trim().to_string(),
        summary: summary.text(&summary.start_iter(), &summary.end_iter(), false).trim().to_string(),
        tags: tags.split(',').map(str::trim).filter(|tag| !tag.is_empty()).map(str::to_string).collect(),
        appearance: archive_text(&library, 0),
        personality: archive_text(&library, 1),
        background: archive_text(&library, 2),
        abilities: archive_text(&library, 3),
        habits: archive_text(&library, 4),
        relations: archive_text(&library, 5),
        current_status: archive_text(&library, 6),
    }
}
/// 按当前所选分类重建档案输入行（六档案标题来自 ui::archive_titles + 第七项「当前状态」）。
/// 切换分类、打开窗口时调用；重建会清空已填内容（分类语义已变，旧内容不可移植）。
fn rebuild_archive_rows(library: &LibraryUi) {
    while let Some(child) = library.archive_box.first_child() { library.archive_box.remove(&child); }
    let mut rows: Vec<(String, gtk::Entry)> = Vec::with_capacity(7);
    let category_id = selected_category(library);
    for title in crate::ui::archive_titles(&library.root, &category_id).iter().copied() {
        rows.push((title.to_string(), archive_entry_row(library, title, &format!("{title}（选填，最多 500 字）"))));
    }
    let (status_title, status_hint) = CURRENT_STATUS_FIELD;
    rows.push((status_title.to_string(), archive_entry_row(library, status_title, status_hint)));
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
/// 档案输入框按固定顺序返回（六档案 + 当前状态）；空串归一为 None（服务端视为不更新）。
fn archive_text(library: &LibraryUi, index: usize) -> Option<String> {
    let text = library.archives.borrow().get(index)?.1.text().trim().to_string();
    (!text.is_empty()).then_some(text)
}
fn set_archive_text(library: &LibraryUi, index: usize, value: &Option<String>) {
    if let Some((_, entry)) = library.archives.borrow().get(index) {
        entry.set_text(value.as_deref().unwrap_or(""));
    }
}
fn clear_form(library: &LibraryUi) {
    *library.selected.borrow_mut() = None;
    library.name.set_text(""); library.summary.buffer().set_text(""); library.tags.set_text("");
    for (_, entry) in library.archives.borrow().iter() { entry.set_text(""); }
    library.status.set_text("已清空表单，将创建新素材。");
}
/// 下拉框索引与 catalog 顺序一一对应；catalog 为空（未连接）时返回空串，由服务端返回全部素材。
fn selected_category(library: &LibraryUi) -> String {
    let catalog = library.root.catalog.borrow();
    catalog.get(library.category.selected() as usize)
        .map(|category| category.id.clone())
        .unwrap_or_default()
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
