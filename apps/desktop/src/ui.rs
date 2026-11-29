use crate::run_bg;
use gtk::prelude::*;
use muse_client::MuseClient;
use muse_core::{validate_draw, Category, DrawRequest, DrawResponse, HistoryPatch, OutputFormat, RefreshRequest, CATEGORY_IDS};
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Clone)]
pub(crate) struct Ui {
    pub(crate) window: gtk::ApplicationWindow,
    pub(crate) server: gtk::Entry,
    pub(crate) token: gtk::PasswordEntry,
    pub(crate) categories: Rc<RefCell<Vec<(String, gtk::CheckButton)>>>,
    pub(crate) count: gtk::SpinButton,
    pub(crate) format: gtk::DropDown,
    pub(crate) online: gtk::CheckButton,
    pub(crate) query: gtk::Entry,
    pub(crate) seed: gtk::Entry,
    pub(crate) status: gtk::Label,
    pub(crate) cards: gtk::Box,
    pub(crate) output: gtk::TextView,
    pub(crate) last_draw: Rc<RefCell<Option<DrawResponse>>>,
    pub(crate) favorite: gtk::Button,
}

pub fn build(app: &gtk::Application) {
    let window = gtk::ApplicationWindow::builder()
        .application(app).title("Hermitix Muse · 创作灵感抽卡")
        .default_width(1180).default_height(820).build();
    let root = gtk::Box::new(gtk::Orientation::Vertical, 12);
    root.set_margin_top(16); root.set_margin_bottom(16);
    root.set_margin_start(16); root.set_margin_end(16);

    let title = gtk::Label::new(Some("Hermitix Muse"));
    title.add_css_class("title-1"); title.set_halign(gtk::Align::Start);
    root.append(&title);
    let subtitle = gtk::Label::new(Some("为文章、小说、剧本与游戏剧情组合抽取灵感素材"));
    subtitle.set_halign(gtk::Align::Start); subtitle.add_css_class("dim-label");
    root.append(&subtitle);

    let connection = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let server = gtk::Entry::new();
    server.set_text("http://127.0.0.1:18765"); server.set_hexpand(true);
    server.set_tooltip_text(Some("独立 hermitix-muse 服务地址"));
    let token = gtk::PasswordEntry::new();
    token.set_text("muse-dev-token"); token.set_show_peek_icon(true);
    token.set_tooltip_text(Some("服务端 MUSE_API_TOKEN"));
    let connect = gtk::Button::with_label("连接服务");
    connection.append(&server); connection.append(&token); connection.append(&connect);
    root.append(&connection);

    let category_title = gtk::Label::new(Some("素材分类（最多选择 8 类）"));
    category_title.set_halign(gtk::Align::Start); category_title.add_css_class("heading");
    root.append(&category_title);
    let category_flow = gtk::FlowBox::new();
    category_flow.set_selection_mode(gtk::SelectionMode::None);
    category_flow.set_max_children_per_line(4);
    category_flow.set_column_spacing(8); category_flow.set_row_spacing(8);
    let categories = Rc::new(RefCell::new(Vec::new()));
    for (index, id) in CATEGORY_IDS.iter().enumerate() {
        let button = gtk::CheckButton::with_label(&format!("{} {}", category_icon(id), muse_core::category_label(id)));
        button.set_active(index == 0 || *id == "weapon" || *id == "world");
        category_flow.insert(&button, -1);
        categories.borrow_mut().push(((*id).to_string(), button));
    }
    root.append(&category_flow);

    let options = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let count = gtk::SpinButton::with_range(1.0, 20.0, 1.0);
    count.set_value(3.0); count.set_tooltip_text(Some("每个已选分类各抽一张，组成一轮；这里指定轮数"));
    let format = gtk::DropDown::from_strings(&["Markdown", "JSON", "纯文本"]);
    let online = gtk::CheckButton::with_label("联网补全");
    let query = gtk::Entry::new();
    query.set_placeholder_text(Some("联网关键词（可选）")); query.set_max_length(80); query.set_hexpand(true);
    let seed = gtk::Entry::new();
    seed.set_placeholder_text(Some("种子：留空随机，整数可复现")); seed.set_hexpand(true);
    options.append(&labeled("组合轮数", &count));
    options.append(&labeled("输出格式", &format));
    options.append(&online); options.append(&query); options.append(&seed);
    root.append(&options);

    let actions = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let random = gtk::Button::with_label("随机抽卡"); random.add_css_class("suggested-action");
    let draw = gtk::Button::with_label("按种子抽卡");
    let favorite = gtk::Button::with_label("★ 收藏本次结果"); favorite.set_sensitive(false);
    favorite.set_tooltip_text(Some("一键收藏或取消收藏当前展示的抽卡结果"));
    let refresh = gtk::Button::with_label("仅补全素材");
    let library = gtk::Button::with_label("素材库");
    let history = gtk::Button::with_label("抽卡历史");
    let copy = gtk::Button::with_label("复制输出");
    let export = gtk::Button::with_label("导出输出");
    for button in [&random, &draw, &favorite, &refresh, &library, &history, &copy, &export] { actions.append(button); }
    root.append(&actions);
    let status = gtk::Label::new(Some("请先启动独立 Muse 服务；离线内置素材也可直接抽取。"));
    status.set_halign(gtk::Align::Start); status.set_wrap(true); status.add_css_class("dim-label");
    root.append(&status);

    let notebook = gtk::Notebook::new(); notebook.set_hexpand(true); notebook.set_vexpand(true);
    let cards = gtk::Box::new(gtk::Orientation::Vertical, 10);
    let card_scroll = scrolled(&cards);
    notebook.append_page(&card_scroll, Some(&gtk::Label::new(Some("组合卡片"))));
    let output = gtk::TextView::builder().editable(false).monospace(true)
        .wrap_mode(gtk::WrapMode::WordChar).build();
    let output_scroll = scrolled(&output);
    notebook.append_page(&output_scroll, Some(&gtk::Label::new(Some("格式化输出"))));
    root.append(&notebook);
    window.set_child(Some(&root));

    let last_draw = Rc::new(RefCell::new(None));
    let ui = Ui { window: window.clone(), server, token, categories, count, format, online,
        query, seed, status, cards, output, last_draw, favorite: favorite.clone() };
    connect.connect_clicked({ let ui = ui.clone(); move |_| connect_service(&ui) });
    random.connect_clicked({ let ui = ui.clone(); move |_| draw_random(&ui) });
    draw.connect_clicked({ let ui = ui.clone(); move |_| draw_cards(&ui) });
    favorite.connect_clicked({ let ui = ui.clone(); move |_| toggle_favorite(&ui) });
    library.connect_clicked({ let ui = ui.clone(); move |_| crate::library_window::show(&ui) });
    refresh.connect_clicked({ let ui = ui.clone(); move |_| refresh_materials(&ui) });
    history.connect_clicked({ let ui = ui.clone(); move |_| show_history(&ui) });
    copy.connect_clicked({ let ui = ui.clone(); move |_| {
        let text = ui.output.buffer().text(&ui.output.buffer().start_iter(), &ui.output.buffer().end_iter(), false);
        if text.trim().is_empty() {
            ui.status.set_text("暂无格式化输出，请先完成一次抽卡。");
            return;
        }
        if let Some(display) = gtk::gdk::Display::default() { display.clipboard().set_text(text.as_str()); }
        ui.status.set_text("已复制格式化输出。");
    }});
    export.connect_clicked({ let ui = ui.clone(); move |_| export_output(&ui) });
    connect_service(&ui);
    window.present();
}

fn labeled<W: gtk::prelude::IsA<gtk::Widget>>(text: &str, widget: &W) -> gtk::Box {
    let container = gtk::Box::new(gtk::Orientation::Horizontal, 5);
    container.append(&gtk::Label::new(Some(text))); container.append(widget);
    container
}
fn scrolled<W: gtk::prelude::IsA<gtk::Widget>>(widget: &W) -> gtk::ScrolledWindow {
    gtk::ScrolledWindow::builder().hexpand(true).vexpand(true).child(widget).build()
}
pub(crate) fn client(ui: &Ui) -> Result<MuseClient, String> {
    MuseClient::new(ui.server.text().to_string(), ui.token.text().to_string()).map_err(|e| e.to_string())
}
fn selected_categories(ui: &Ui) -> Vec<String> {
    ui.categories.borrow().iter().filter(|(_, button)| button.is_active()).map(|(id, _)| id.clone()).collect()
}
fn connect_service(ui: &Ui) {
    let client = match client(ui) { Ok(value) => value, Err(error) => { ui.status.set_text(&error); return; } };
    ui.status.set_text("正在连接独立 Muse 服务…");
    run_bg(move || client.categories(), {
        let ui = ui.clone();
        move |result: Result<Vec<Category>, _>| match result {
            Ok(list) => {
                for (id, button) in ui.categories.borrow().iter() {
                    if let Some(category) = list.iter().find(|item| &item.id == id) {
                        button.set_tooltip_text(Some(&format!("{}；内置 {}，联网缓存 {}",
                            category.description, category.builtin_count, category.cached_count)));
                    }
                }
                ui.status.set_text(&format!("连接成功：{} 个素材分类。可随机抽卡，也可输入同一种子复现。", list.len()));
            }
            Err(error) => ui.status.set_text(&format!("连接失败：{error}")),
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
    let categories = selected_categories(ui);
    if let Err(error) = validate_draw(&categories, ui.count.value() as u32) {
        ui.status.set_text(&error.to_string()); return;
    }
    let seed = if force_random {
        None
    } else if let Some(previous) = &replay {
        Some(previous.seed)
    } else {
        match parse_seed(ui.seed.text().as_str()) {
            SeedValue::Invalid => { ui.status.set_text("种子必须是带符号 64 位整数，或留空使用随机模式。"); return; }
            SeedValue::Value(value) => value,
        }
    };
    let request = DrawRequest {
        categories, count: ui.count.value() as u32,
        format: replay.as_ref().map(|r| r.format).unwrap_or_else(|| selected_format(ui)),
        online: ui.online.is_active(),
        query: nonempty(ui.query.text().as_str()),
        seed,
    };
    let client = match client(ui) { Ok(value) => value, Err(error) => { ui.status.set_text(&error); return; } };
    let seeded_request = request.seed.is_some();
    ui.status.set_text(if request.seed.is_some() { "正在按指定种子抽卡…" } else { "正在随机抽卡…" });
    run_bg(move || client.draw(&request), {
        let ui = ui.clone();
        move |result: Result<DrawResponse, _>| match result {
            Ok(response) => {
                render_response(&ui, &response);
                ui.seed.set_text(&response.seed.to_string());
                let warning = if response.warnings.is_empty() { String::new() } else { format!("；{}", response.warnings.join("；")) };
                let seed_note = if seeded_request { String::new() } else { "；实际种子已回填输入框".to_string() };
                ui.status.set_text(&format!("抽卡完成：{} 轮组合，种子 {}{}{}", response.groups.len(), response.seed, warning, seed_note));
            }
            Err(error) => ui.status.set_text(&format!("抽卡失败：{error}")),
        }
    });
}
fn refresh_materials(ui: &Ui) {
    let categories = selected_categories(ui);
    if categories.is_empty() {
        ui.status.set_text("请先选择至少一个素材分类，再执行联网补全。");
        return;
    }
    let request = RefreshRequest { categories, query: nonempty(ui.query.text().as_str()), limit: 20 };
    let client = match client(ui) { Ok(value) => value, Err(error) => { ui.status.set_text(&error); return; } };
    ui.status.set_text("正在通过 Wikipedia 补全素材；失败不会影响本地素材…");
    run_bg(move || client.refresh(&request), {
        let ui = ui.clone();
        move |result: Result<muse_core::RefreshResponse, _>| match result {
            Ok(response) => {
                let warning = if response.warnings.is_empty() { String::new() } else { format!("；{}", response.warnings.join("；")) };
                ui.status.set_text(&format!("联网补全完成：新增 {} 条素材{}", response.refreshed_count, warning));
            }
            Err(error) => ui.status.set_text(&format!("联网补全失败：{error}；本地素材仍可抽卡")),
        }
    });
}
pub(crate) fn render_response(ui: &Ui, response: &DrawResponse) {
    *ui.last_draw.borrow_mut() = Some(response.clone());
    refresh_favorite_button(ui);
    clear(&ui.cards);
    for group in &response.groups {
        let frame = gtk::Frame::new(Some(&format!("灵感组合 {}", group.index)));
        let materials = gtk::Box::new(gtk::Orientation::Vertical, 8);
        materials.set_margin_top(10); materials.set_margin_bottom(10);
        materials.set_margin_start(12); materials.set_margin_end(12);
        for item in &group.items {
            let name = gtk::Label::new(Some(&format!("{} · {} · {}",
                category_icon(&item.category), muse_core::category_label(&item.category), item.name)));
            name.set_halign(gtk::Align::Start); name.add_css_class("heading");
            let summary = gtk::Label::new(Some(&item.summary));
            summary.set_halign(gtk::Align::Start); summary.set_wrap(true); summary.set_xalign(0.0);
            let tags = gtk::Label::new(Some(&format!("标签：{} · 来源：{}", item.tags.join("、"), item.source)));
            tags.set_halign(gtk::Align::Start); tags.add_css_class("dim-label");
            materials.append(&name); materials.append(&summary); materials.append(&tags);
            if let Some(url) = &item.source_url { materials.append(&gtk::LinkButton::with_label(url, "查看来源")); }
        }
        frame.set_child(Some(&materials)); ui.cards.append(&frame);
    }
    ui.output.buffer().set_text(&response.content);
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
                        Ok(_) => ui.status.set_text(&format!("已导出：{}", path.display())),
                        Err(error) => ui.status.set_text(&format!("导出失败：{error}")),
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
            ui.favorite.set_label(if item.favorite { "☆ 已收藏（点击取消）" } else { "★ 收藏本次结果" });
        }
        None => {
            ui.favorite.set_sensitive(false);
            ui.favorite.set_label("★ 收藏本次结果");
        }
    }
}
fn toggle_favorite(ui: &Ui) {
    let Some(current) = ui.last_draw.borrow().clone() else {
        ui.status.set_text("请先完成一次抽卡，再收藏当前结果。");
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
                ui.status.set_text(if favorite {
                    "已收藏当前抽卡结果，可在历史窗口按“仅收藏”查看。"
                } else {
                    "已取消收藏当前抽卡结果。"
                });
            }
            Err(error) => ui.status.set_text(&format!("收藏操作失败：{error}")),
        }
    });
}
enum SeedValue { Value(Option<i64>), Invalid }
fn parse_seed(value: &str) -> SeedValue {
    let value = value.trim();
    if value.is_empty() { SeedValue::Value(None) }
    else { value.parse::<i64>().map(Some).map(SeedValue::Value).unwrap_or(SeedValue::Invalid) }
}
fn nonempty(value: &str) -> Option<String> { let value = value.trim(); (!value.is_empty()).then(|| value.to_string()) }
fn clear(container: &gtk::Box) { while let Some(child) = container.first_child() { container.remove(&child); } }
fn category_icon(id: &str) -> &'static str {
    match id {
        "character" => "🎭", "historical-figure" => "📜", "weapon" => "⚔", "prop" => "🧭",
        "plant" => "🌿", "animal" => "🐉", "clothing" => "👘", "attraction" => "🏝",
        "landmark" => "🏛", "world" => "🌌", "faction" => "🏰", "event" => "⚡", _ => "✦",
    }
}
