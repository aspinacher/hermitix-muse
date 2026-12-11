pub(crate) use crate::library_build::build_page;
use crate::run_bg;
use crate::ui::{LogLevel, Ui};
use crate::ui_archive::archive_fields;
use crate::ui_shell::category_display;
use crate::ui_shell::{append_log, client, set_bar_status};
use gtk::pango;
use gtk::prelude::*;
use muse_core::{Material, MaterialInput, MaterialPage};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// 卡片视图每行列数：固定 3 列均匀网格（set_column_homogeneous，避免 FlowBox 列宽抖动）。
const CARDS_PER_ROW: i32 = 3;

/// 词条管理页状态：筛选与分页参数常驻控件（切换布局不重建、不重查），
/// `current` 为当前页数据快照，三种布局（列表/卡片/表格）共用同一份数据渲染。
#[derive(Clone)]
pub(crate) struct LibraryUi {
    pub(crate) root: Ui,
    pub(crate) category: gtk::DropDown,      // 0 = 全部分类；其余与 catalog 一一对应
    pub(crate) status_filter: gtk::DropDown, // 全部 / 启用 / 停用
    pub(crate) sort: gtk::DropDown,          // 最新优先 / 名称升序
    pub(crate) search: gtk::Entry,
    pub(crate) size: gtk::DropDown, // 每页条数（选项来自 bootstrap 的 materials.page.size.*）
    pub(crate) list: gtk::Box,      // 列表视图容器（置于 ScrolledWindow 内）
    pub(crate) cards: gtk::Grid,    // 卡片视图容器（3 列均匀网格）
    pub(crate) table: gtk::Box,     // 表格视图容器（表头独立常驻，仅数据行刷新）
    pub(crate) page_prev: gtk::Button,
    pub(crate) page_next: gtk::Button,
    pub(crate) page_info: gtk::Label,
    pub(crate) name: gtk::Entry,
    pub(crate) summary: gtk::TextView,
    pub(crate) tags: gtk::Entry,
    pub(crate) archive_box: gtk::Box,
    pub(crate) archives: Rc<RefCell<Vec<(String, String, gtk::Entry)>>>,
    pub(crate) confirm: gtk::Box,
    pub(crate) form_revealer: gtk::Revealer,
    pub(crate) form_title: gtk::Label,
    pub(crate) status: gtk::Label,
    pub(crate) feedback: gtk::Label,
    pub(crate) selected: Rc<RefCell<Option<String>>>,
    pub(crate) current: Rc<RefCell<Vec<Material>>>,
    pub(crate) page: Rc<Cell<u32>>,
    pub(crate) total: Rc<Cell<u64>>,
    pub(crate) size_options: Rc<RefCell<Vec<u32>>>,
    pub(crate) catalog_labels: Rc<RefCell<Vec<String>>>,
}

/// 页面实例槽（供 library_build.rs 装配页时写入当前页实例）。
pub(crate) fn active_page_slot() -> &'static std::thread::LocalKey<RefCell<Option<LibraryUi>>> {
    &ACTIVE_PAGE
}

thread_local! {
    /// 词条管理页实例：页面常驻主页面栈，进入页面时刷新（重建分类下拉 + 重载当前页）。
    static ACTIVE_PAGE: RefCell<Option<LibraryUi>> = const { RefCell::new(None) };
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

pub(crate) fn load(library: &LibraryUi) {
    let client = match client(&library.root) {
        Ok(value) => value,
        Err(error) => {
            library.status.set_text(&error);
            library.feedback.set_text(&format!("✘ {error}"));
            return;
        }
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
                append_log(
                    &library.root,
                    LogLevel::Info,
                    &format!(
                        "词条检索：匹配 {} 条（第 {} 页 / 每页 {}，分类={}，状态={}，排序={}）",
                        data.total,
                        data.page,
                        data.size,
                        selected_category_filter(&library).unwrap_or_else(|| "全部".to_string()),
                        match library.status_filter.selected() {
                            1 => "启用",
                            2 => "停用",
                            _ => "全部",
                        },
                        if library.sort.selected() == 1 { "名称" } else { "最新" }
                    ),
                );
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
    name.set_halign(gtk::Align::Start);
    name.add_css_class("heading");
    name.set_ellipsize(pango::EllipsizeMode::End);
    name.set_max_width_chars(24);
    name.set_width_chars(20);
    row.append(&name);
    let category = gtk::Label::new(Some(&category_display(&library.root, &item.category)));
    category.set_halign(gtk::Align::Start);
    category.set_ellipsize(pango::EllipsizeMode::End);
    category.set_max_width_chars(10);
    category.set_width_chars(8);
    row.append(&category);
    row.append(&table_cell(&source_label(&item.source), 70, false));
    row.append(&table_cell(&status_label(item), 60, false));
    row.append(&table_cell(&updated_label(item), 140, false));
    let summary = gtk::Label::new(Some(&item.summary));
    summary.set_halign(gtk::Align::Start);
    summary.set_hexpand(true);
    summary.set_xalign(0.0);
    summary.set_ellipsize(pango::EllipsizeMode::End);
    summary.set_max_width_chars(80);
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
    title.set_halign(gtk::Align::Start);
    title.add_css_class("heading");
    title.set_wrap(true);
    let meta = gtk::Label::new(Some(&item_meta(item)));
    meta.set_halign(gtk::Align::Start);
    meta.add_css_class("dim-label");
    meta.set_wrap(true);
    let summary = gtk::Label::new(Some(&item.summary));
    summary.set_halign(gtk::Align::Start);
    summary.set_wrap(true);
    summary.set_xalign(0.0);
    summary.set_max_width_chars(40);
    card.append(&title);
    card.append(&meta);
    card.append(&summary);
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
    actions.set_hexpand(true);
    actions.set_halign(gtk::Align::Start);
    actions.append(&row_actions(library, item));
    row.append(&actions);
    row
}

/// 行内操作：详情（全部来源）/ 编辑（custom）/ 启用·停用切换（全部来源）/ 删除（custom，二次确认）。
fn row_actions(library: &LibraryUi, item: &Material) -> gtk::Box {
    let actions = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    actions.set_halign(gtk::Align::Start);
    let detail = gtk::Button::with_label("详情");
    detail.add_css_class("tool-btn");
    detail.set_tooltip_text(Some("查看词条完整信息与档案"));
    detail.connect_clicked({
        let root = library.root.clone();
        let item = item.clone();
        move |_| show_detail(&root, &item)
    });
    actions.append(&detail);
    if item.source == "custom" {
        let edit = gtk::Button::with_label("编辑");
        edit.add_css_class("tool-btn");
        edit.connect_clicked({
            let library = library.clone();
            let item = item.clone();
            move |_| fill_form(&library, &item)
        });
        actions.append(&edit);
    }
    let enable = item.status != "DISABLED";
    let toggle = gtk::Button::with_label(if enable { "停用" } else { "启用" });
    toggle.add_css_class("tool-btn");
    toggle.set_tooltip_text(Some(if enable {
        "停用后该词条不再参与抽卡，可随时重新启用"
    } else {
        "重新启用后该词条回到抽卡池"
    }));
    toggle.connect_clicked({
        let library = library.clone();
        let id = item.id.clone();
        let name = item.name.clone();
        move |_| {
            let id = id.clone();
            let client = match client(&library.root) {
                Ok(value) => value,
                Err(error) => {
                    library.feedback.set_text(&format!("✘ {error}"));
                    return;
                }
            };
            library.status.set_text(&format!("正在{}「{}」…", if enable { "停用" } else { "启用" }, name));
            run_bg(move || client.set_material_status(&id, !enable), {
                let library = library.clone();
                let name = name.clone();
                move |result: Result<Material, _>| match result {
                    Ok(updated) => {
                        let stopped = updated.status == "DISABLED";
                        library.feedback.set_text(&format!(
                            "✔ 已{}「{}」：{}。",
                            if stopped { "停用" } else { "启用" },
                            name,
                            if stopped { "该词条不再参与抽卡" } else { "该词条已回到抽卡池" }
                        ));
                        set_bar_status(&library.root, &format!("词条{}：{name}", if stopped { "停用" } else { "启用" }));
                        append_log(
                            &library.root,
                            if stopped { LogLevel::Warn } else { LogLevel::Success },
                            &format!("词条{}：{name}", if stopped { "停用" } else { "启用" }),
                        );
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
        let delete = gtk::Button::with_label("删除");
        delete.add_css_class("tool-btn");
        delete.connect_clicked({
            let library = library.clone();
            let item = item.clone();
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
    if !item.tags.is_empty() {
        text.push_str(&format!("标签：{}\n", item.tags.join("、")));
    }
    if let Some(owner) = &item.owner_user_id {
        if !owner.is_empty() {
            text.push_str(&format!("所有者：{}\n", owner));
        }
    }
    if let Some(batch) = &item.seed_batch {
        if !batch.is_empty() {
            text.push_str(&format!("预埋批次：{}\n", batch));
        }
    }
    if let Some(updated) = &item.updated_at {
        text.push_str(&format!("更新时间：{}\n", updated.replace('T', " ").trim_end_matches('Z').chars().take(19).collect::<String>()));
    }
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
    label.set_wrap(true);
    label.set_xalign(0.0);
    label.set_yalign(0.0);
    label.set_selectable(true);
    let scroll = gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).vexpand(true).child(&label).build();
    content.append(&scroll);
    let close = gtk::Button::with_label("关闭");
    close.add_css_class("btn-soft");
    close.connect_clicked({
        let dialog = dialog.clone();
        move |_| dialog.close()
    });
    let footer = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    footer.set_halign(gtk::Align::End);
    footer.append(&close);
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
pub(crate) fn open_create_form(library: &LibraryUi) {
    clear_form(library);
    // The title quotes the server limits (material.summary.min/max.length, material.tags.max.count) so the hint
    // cannot go stale when an operator changes the database.
    let limits = library.root.limits.borrow();
    library.form_title.set_text(&format!(
        "＋ 新建自定义词条（描述 {}～{} 字，标签最多 {} 个）",
        limits.material_summary_min_length, limits.material_summary_max_length, limits.material_tags_max_count
    ));
    library.form_revealer.set_reveal_child(true);
    library.name.grab_focus();
}

pub(crate) fn save(library: &LibraryUi) {
    let input = input_from(library);
    // The tag count limit comes from the server (material.tags.max.count): checking it here means the user is
    // told before the request instead of after the server rejects the material (反硬编码 + 少一次往返)。
    let tags_max = library.root.limits.borrow().material_tags_max_count;
    if input.tags.len() > tags_max as usize {
        let message = format!("标签最多 {tags_max} 个（当前 {} 个）：请删减后再保存。", input.tags.len());
        library.status.set_text(&message);
        library.feedback.set_text(&format!("✘ 保存失败：{message}"));
        return;
    }
    // The description length limits come from the server (material.summary.min.length / max.length): the
    // prompt must not quote a hard-coded range, otherwise a changed setting would be reported with a stale number.
    let summary_min = library.root.limits.borrow().material_summary_min_length;
    let summary_max = library.root.limits.borrow().material_summary_max_length;
    let summary_len = input.summary.trim().chars().count() as u32;
    if summary_len > summary_max {
        let message = format!("描述最多 {summary_max} 字（当前 {summary_len} 字）：请删减后再保存。");
        library.status.set_text(&message);
        library.feedback.set_text(&format!("✘ 保存失败：{message}"));
        return;
    }
    if input.name.trim().is_empty() || input.summary.trim().is_empty() {
        let message = format!("名称和描述不能为空；描述需为 {summary_min}～{summary_max} 字。");
        library.status.set_text(&message);
        library.feedback.set_text("✘ 保存失败：名称和描述不能为空。");
        return;
    }
    let client = match client(&library.root) {
        Ok(value) => value,
        Err(error) => {
            library.feedback.set_text(&format!("✘ 保存失败：{error}"));
            return;
        }
    };
    let selected = library.selected.borrow().clone();
    let updating = selected.is_some();
    let label = input.name.clone();
    library.status.set_text(if updating { "正在更新自定义词条…" } else { "正在创建自定义词条…" });
    run_bg(
        move || match selected {
            Some(id) => client.update_material(&id, &input),
            None => client.create_material(&input),
        },
        {
            let library = library.clone();
            move |result: Result<Material, _>| match result {
                Ok(_) => {
                    library.feedback.set_text(&format!("✔ {}成功：「{}」。", if updating { "更新" } else { "新建" }, label));
                    append_log(
                        &library.root,
                        LogLevel::Success,
                        &format!("自定义词条{}：{}", if updating { "更新" } else { "新建" }, label),
                    );
                    clear_form(&library);
                    load(&library);
                }
                Err(error) => {
                    library.feedback.set_text(&format!("✘ 保存失败：{error}"));
                    library.status.set_text(&format!("保存失败：{error}"));
                    append_log(&library.root, LogLevel::Error, &format!("词条保存失败：{error}"));
                }
            }
        },
    );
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

/// 按当前所选分类重建档案输入行：标题与顺序来自服务端 category_fields（ui::archive_fields），
/// 「当前状态」hint 为用户自填说明（留空即未提供，系统不会代填）。
/// 切换分类、打开页面时调用；重建会清空已填内容（分类语义已变，旧内容不可移植）。
pub(crate) fn rebuild_archive_rows(library: &LibraryUi) {
    while let Some(child) = library.archive_box.first_child() {
        library.archive_box.remove(&child);
    }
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
    entry.set_placeholder_text(Some(hint));
    crate::ui_shortcuts::accessible_name(&entry, "档案字段内容");
    // 档案单字段上限读服务端下发的 material.archive.field.max.length（V16 起库为单一事实源）：
    // 改库即时生效，桌面端不再写死 500（反硬编码 QLT-03/DAT-04）。
    let max = library.root.limits.borrow().archive_field_max_length;
    entry.set_max_length(max as i32);
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let label = gtk::Label::new(Some(title));
    label.set_width_request(72);
    label.set_halign(gtk::Align::Start);
    row.append(&label);
    row.append(&entry);
    library.archive_box.append(&row);
    entry
}
/// 档案输入框按 field_key 返回；空串归一为 None（服务端视为不更新）。
fn archive_text(library: &LibraryUi, field_key: &str) -> Option<String> {
    let text =
        library.archives.borrow().iter().find(|(key, _, _)| key == field_key).map(|(_, _, entry)| entry.text().trim().to_string())?;
    (!text.is_empty()).then_some(text)
}
fn set_archive_text(library: &LibraryUi, field_key: &str, value: &Option<String>) {
    if let Some((_, _, entry)) = library.archives.borrow().iter().find(|(key, _, _)| key == field_key) {
        entry.set_text(value.as_deref().unwrap_or(""));
    }
}
pub(crate) fn clear_form(library: &LibraryUi) {
    *library.selected.borrow_mut() = None;
    library.name.set_text("");
    library.summary.buffer().set_text("");
    library.tags.set_text("");
    for (_, _, entry) in library.archives.borrow().iter() {
        entry.set_text("");
    }
    library.confirm.set_visible(false);
    let limits = library.root.limits.borrow();
    library.form_title.set_text(&format!(
        "＋ 新建自定义词条（描述 {}～{} 字，标签最多 {} 个）",
        limits.material_summary_min_length, limits.material_summary_max_length, limits.material_tags_max_count
    ));
    library.status.set_text("已清空表单，将创建新词条。");
}
/// 分类筛选值：下拉第 0 项 = 全部分类（None）；其余与 bootstrap catalog 一一对应。
pub(crate) fn selected_category_filter(library: &LibraryUi) -> Option<String> {
    let index = library.category.selected() as usize;
    if index == 0 {
        return None;
    }
    library.root.catalog.borrow().get(index - 1).map(|category| category.id.clone())
}
/// 表单落库分类：未连接/「全部分类」时退回 catalog 首项，避免空分类写入。
fn selected_category(library: &LibraryUi) -> String {
    selected_category_filter(library)
        .unwrap_or_else(|| library.root.catalog.borrow().first().map(|category| category.id.clone()).unwrap_or_default())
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
    if labels.is_empty() {
        return;
    }
    let mut all = vec!["全部分类".to_string()];
    all.extend(labels);
    if *library.catalog_labels.borrow() == all {
        return;
    }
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
        if option >= 1 && option <= max && !options.contains(&option) {
            options.push(option);
        }
    }
    if options.is_empty() {
        options.push(1);
    }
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
    if item.status == "DISABLED" {
        "已停用".to_string()
    } else {
        "启用中".to_string()
    }
}
fn updated_label(item: &Material) -> String {
    item.updated_at
        .as_ref()
        .map(|value| value.replace('T', " ").trim_end_matches('Z').chars().take(19).collect::<String>())
        .unwrap_or_else(|| "—".to_string())
}
pub(crate) fn table_cell(text: &str, width: i32, header: bool) -> gtk::Label {
    let label = gtk::Label::new(Some(text));
    if width > 0 {
        label.set_width_request(width);
    }
    label.set_halign(gtk::Align::Start);
    label.set_wrap(true);
    label.set_xalign(0.0);
    label.set_max_width_chars(30);
    if header {
        label.add_css_class("config-label");
    }
    label
}
fn empty_label(text: &str) -> gtk::Label {
    let label = gtk::Label::new(Some(text));
    label.add_css_class("empty-state");
    label.set_wrap(true);
    label.set_xalign(0.0);
    label
}
pub(crate) fn set_margins<W: IsA<gtk::Widget>>(widget: &W, margin: i32) {
    widget.set_margin_top(margin);
    widget.set_margin_bottom(margin);
    widget.set_margin_start(margin);
    widget.set_margin_end(margin);
}
pub(crate) fn scrolled<W: IsA<gtk::Widget>>(widget: &W, expand: bool) -> gtk::ScrolledWindow {
    gtk::ScrolledWindow::builder().hexpand(true).vexpand(expand).child(widget).build()
}
fn clear_list(container: &gtk::Box) {
    while let Some(child) = container.first_child() {
        container.remove(&child);
    }
}
fn clear_grid(grid: &gtk::Grid) {
    while let Some(child) = grid.first_child() {
        grid.remove(&child);
    }
}
