//! 抽卡执行与结果渲染域：draw 本地校验链+请求+loading+完成反馈、结果卡/紧凑行渲染、
//! 布局切换、复制/收藏/导出/历史入口、种子解析。2026-12-07 自 ui.rs 拆出（规则 22）。
//! ui.rs 经 use 引用；原位置留指针。

use crate::run_bg;
use crate::ui::LogLevel;
use crate::ui::{clear, Ui};
use crate::ui_archive::{append_archives, archive_fields, archive_value};
use crate::ui_shell::{append_log, category_display, category_icon, client, parse_tag_filter, selected_categories, set_bar_status};
use gtk::gdk;
use gtk::prelude::*;
use muse_core::{validate_draw, DrawGroup, DrawRequest, DrawResponse, HistoryPatch, OutputFormat};
use std::collections::HashMap;

pub(crate) fn draw_cards(ui: &Ui) {
    draw_cards_with_seed(ui, None, false);
}
pub(crate) fn draw_random(ui: &Ui) {
    draw_cards_with_seed(ui, None, true);
}
pub(crate) fn draw_cards_with_seed(ui: &Ui, replay: Option<DrawResponse>, force_random: bool) {
    // 防重复提交（原型 H1「按钮防重复」）：上一次抽卡未返回前，忽略新的抽卡入口。
    // 守卫放在**所有抽卡入口的汇合点** ⇒ 按钮、两个快捷键、历史复现一次覆盖。
    // 否则连点会并发发多个请求，后到先至会让状态栏与种子回填显示旧结果。
    if ui.draw_in_flight.get() {
        ui.status.set_text("上一次抽卡还在进行，请等它完成。");
        append_log(ui, LogLevel::Warn, "上一次抽卡还在进行，已忽略本次重复提交");
        return;
    }
    // 抽卡必有工程（Q3）：抽卡必须发生在创作工程（当前工程）内——未选项目时明确引导，不放行无归属抽卡。
    if ui.active_project.borrow().is_none() {
        ui.status.set_text("请先选择当前工程（抽卡必须发生在创作工程内）：请到「设置 → 新建工程」创建工程。");
        append_log(ui, LogLevel::Warn, "未选择当前工程，抽卡未发起（抽卡必有工程）");
        return;
    }
    let categories = selected_categories(ui);
    let limits = *ui.limits.borrow();
    // 本地校验链（S5 六参签名）：目的选中即目的通道（与分类互斥已由目的 chip 交互保证），
    // 分类非空/上限仅约束分类直传通道；轮数区间上下界均来自 bootstrap 设置。
    let purpose_id = ui.active_purpose_id.borrow().clone();
    if let Err(error) = validate_draw(
        &categories,
        purpose_id.as_deref(),
        ui.count.value() as u32,
        limits.min_count,
        limits.max_categories,
        limits.max_count,
    ) {
        ui.status.set_text(&error.to_string());
        append_log(ui, LogLevel::Warn, &error.to_string());
        return;
    }
    // 标签筛选（V11）：与抽卡目的互斥（目的词条集合已定池），超上限提前反馈（服务端同样校验）。
    let tags = parse_tag_filter(ui);
    if !tags.is_empty() {
        if ui.active_purpose_id.borrow().is_some() {
            ui.status.set_text("标签筛选与抽卡目的不能同时使用：请先清除所选目的，或清空标签筛选输入。");
            append_log(ui, LogLevel::Warn, "标签筛选与抽卡目的互斥，抽卡未发起");
            return;
        }
        if tags.len() as u32 > limits.max_tags {
            ui.status.set_text(&format!("标签筛选超出上限：最多 {} 个，当前 {} 个。", limits.max_tags, tags.len()));
            append_log(ui, LogLevel::Warn, &format!("标签筛选超出上限：最多 {} 个，当前 {} 个", limits.max_tags, tags.len()));
            return;
        }
    }
    let seed = if force_random {
        None
    } else if let Some(previous) = &replay {
        Some(previous.seed)
    } else {
        match parse_seed(ui.seed.text().as_str()) {
            SeedValue::Value(None) => {
                // 「按种子」必须是真实复现请求：空种子在此入口是误操作，不得静默降级为随机抽卡。
                ui.status.set_text("按种子抽卡需要整数种子：请先在上方种子框输入，或使用「随机抽卡」。");
                append_log(ui, LogLevel::Warn, "按种子抽卡需要整数种子，抽卡未发起");
                return;
            }
            SeedValue::Invalid => {
                ui.status.set_text("种子必须是带符号 64 位整数，或留空使用随机模式。");
                append_log(ui, LogLevel::Warn, "种子格式非法（须为带符号 64 位整数），抽卡未发起");
                return;
            }
            SeedValue::Value(value) => value,
        }
    };
    let request = DrawRequest {
        categories,
        // 标签筛选（V11）：来自抽卡页输入，逗号/顿号分隔多标签 AND；与 purpose_id 互斥已在入口校验。
        tags,
        count: ui.count.value() as u32,
        format: replay.as_ref().map(|r| r.format).unwrap_or_else(|| selected_format(ui)),
        // 联网补全已从桌面端移除（用户 2026-12-01 决策）：请求恒为本地素材池，query 恒空。
        online: false,
        query: None,
        seed,
        purpose_id: ui.active_purpose_id.borrow().clone(),
        // 偏好收窄（V9）：None = 该目的（或全局 *）的全部启用偏好在服务端自动生效。
        preference_ids: None,
        // 显式负反馈（第八批）：本会话累计排除的素材 id（空集 = 不排除，默认行为与既有一致）。
        exclude_material_ids: ui.excluded_material_ids.borrow().clone(),
    };
    let client = match client(ui) {
        Ok(value) => value,
        Err(error) => {
            ui.status.set_text(&error);
            return;
        }
    };
    // 发起前置位（在 run_bg 之前）⇒ 同步返回的分支也已被守卫覆盖。
    ui.draw_in_flight.set(true);
    let seeded_request = request.seed.is_some();
    let start_message = if request.seed.is_some() { "正在按指定种子抽卡…" } else { "正在随机抽卡…" };
    ui.status.set_text(start_message);
    append_log(ui, LogLevel::Info, &format!("{start_message}（{} 个分类 × {} 轮）", request.categories.len(), request.count));
    run_bg(move || client.draw(&request), {
        let ui = ui.clone();
        move |result: Result<DrawResponse, _>| match result {
            Ok(response) => {
                // 请求已返回 ⇒ 解除防重复守卫，允许下一次抽卡。
                ui.draw_in_flight.set(false);
                render_response(&ui, &response);
                ui.seed.set_text(&response.seed.to_string());
                let warning = if response.warnings.is_empty() { String::new() } else { format!("；{}", response.warnings.join("；")) };
                let seed_note = if seeded_request { String::new() } else { "；实际种子已回填输入框".to_string() };
                let pref_note = if response.applied_preferences.is_empty() {
                    String::new()
                } else {
                    format!(
                        "；生效偏好：{}",
                        response
                            .applied_preferences
                            .iter()
                            .map(|pref| format!("{}［{}×{}］", pref.name, pref.effect, pref.matched_count))
                            .collect::<Vec<_>>()
                            .join("、")
                    )
                };
                ui.status.set_text(&format!(
                    "抽卡完成：{} 轮组合，种子 {}{}{}{}",
                    response.groups.len(),
                    response.seed,
                    pref_note,
                    warning,
                    seed_note
                ));
                let items = response.groups.iter().map(|group| group.items.len()).sum::<usize>();
                set_bar_status(&ui, &format!("抽卡完成：{} 轮 × {} 词条 · 种子 {}", response.groups.len(), items, response.seed));
                // 告警后缀预计算为 String（warning 已带「；」前缀，剥离开头分符后包全角括号）。
                let warn_suffix = if warning.is_empty() { String::new() } else { format!("（{}）", warning.trim_start_matches('；')) };
                append_log(
                    &ui,
                    LogLevel::Success,
                    &format!("抽卡完成：{} 轮组合 × {} 词条，种子 {}{}", response.groups.len(), items, response.seed, warn_suffix),
                );
            }
            Err(error) => {
                // 失败也要解除守卫，否则失败后无法再次抽卡。
                ui.draw_in_flight.set(false);
                ui.status.set_text(&format!("抽卡失败：{error}"));
                append_log(&ui, LogLevel::Error, &format!("抽卡失败：{error}"));
            }
        }
    });
}
pub(crate) fn render_response(ui: &Ui, response: &DrawResponse) {
    *ui.last_draw.borrow_mut() = Some(response.clone());
    refresh_favorite_button(ui);
    render_cards(ui, response);
    ui.output.buffer().set_text(&response.content);
}
/// 按当前布局填充三种容器：单列 / 网格 / 紧凑列表共用同一份数据，切换布局只换排布不换内容。
pub(crate) fn render_cards(ui: &Ui, response: &DrawResponse) {
    clear(&ui.cards);
    while let Some(child) = ui.cards_grid.first_child() {
        ui.cards_grid.remove(&child);
    }
    clear(&ui.cards_compact);
    if response.groups.is_empty() {
        let empty = gtk::Label::new(Some("本次抽卡没有可用组合：请检查左侧分类选择，或换一个抽卡目的。"));
        empty.add_css_class("empty-state");
        empty.set_wrap(true);
        ui.cards.append(&empty);
        return;
    }
    for (index, group) in response.groups.iter().enumerate() {
        ui.cards.append(&render_group_card(ui, group, false, &response.draw_reasons, &response.applied_preferences));
        let grid_card = render_group_card(ui, group, true, &response.draw_reasons, &response.applied_preferences);
        ui.cards_grid.attach(&grid_card, (index % 2) as i32, (index / 2) as i32, 1, 1);
        ui.cards_compact.append(&render_compact_row(ui, group));
    }
}

/// 抽卡理由（可解释性）：该词条命中了哪些偏好（按偏好名 + 命中数）。
/// 数据源 `draw_reasons`（分类 id → 偏好 id → 命中词条 id 列表）；服务端只记有命中的条目，
/// 故无理由的词条不显示该行（不编造理由）。
fn reason_names(
    reasons: &HashMap<String, HashMap<String, Vec<String>>>,
    applied: &[muse_core::AppliedPreference],
    category: &str,
    material_id: &str,
) -> Vec<String> {
    let Some(by_preference) = reasons.get(category) else { return Vec::new() };
    let mut names = Vec::new();
    for (preference_id, hits) in by_preference {
        if !hits.iter().any(|hit| hit == material_id) {
            continue;
        }
        let label =
            applied.iter().find(|pref| &pref.id == preference_id).map(|pref| pref.name.clone()).unwrap_or_else(|| preference_id.clone());
        names.push(format!("{label}（命中 {} 条）", hits.len()));
    }
    names
}
/// 布局切换：card_area 只挂当前可见容器；数据容器保持独立，切换后按需重渲染。
pub(crate) fn apply_card_layout(ui: &Ui) {
    while let Some(child) = ui.card_area.first_child() {
        ui.card_area.remove(&child);
    }
    match ui.layout.selected() {
        1 => ui.card_area.append(&ui.cards_grid),
        2 => ui.card_area.append(&ui.cards_compact),
        _ => ui.card_area.append(&ui.cards),
    }
}
/// 把给定素材 id 并入排除集合（去重）：「换一批」按钮的纯逻辑，抽成函数便于单测。
fn append_excluded(excluded: &mut Vec<String>, ids: &[String]) {
    for id in ids {
        if !excluded.iter().any(|existing| existing == id) {
            excluded.push(id.clone());
        }
    }
}
/// 显式负反馈「换一批」（第八批）：把给定素材 id 加入排除集合并立即重抽。
/// 语义：用户点名「不要这些」，下一次抽卡从池中移除它们；「清除排除」可复位（否则无法恢复）。
pub(crate) fn reroll_excluding(ui: &Ui, ids: &[String]) {
    {
        let mut excluded = ui.excluded_material_ids.borrow_mut();
        append_excluded(&mut excluded, ids);
    }
    let count = ui.excluded_material_ids.borrow().len();
    ui.status.set_text(&format!("已标记 {count} 个素材为不要，正在换一批。"));
    append_log(ui, LogLevel::Info, &format!("换一批：累计排除 {count} 个素材"));
    // 用新的随机种子重抽（同种子会被排除集影响而复现旧结果）。
    draw_random(ui);
}

/// 清除显式负反馈集合：把之前标记「不要」的素材放回池中。
pub(crate) fn clear_exclusions(ui: &Ui) {
    let count = ui.excluded_material_ids.borrow().len();
    if count == 0 {
        ui.status.set_text("当前没有已标记为不要的素材。");
        return;
    }
    ui.excluded_material_ids.borrow_mut().clear();
    ui.status.set_text(&format!("已清除 {count} 个「不要」的素材，它们重新参与抽卡。"));
    append_log(ui, LogLevel::Info, &format!("已清除 {count} 个排除项"));
}
/// 结果卡（单列/网格共用）：外层 CSS 卡片 + 内层留白；头部「第 N 组」徽章、分类速览与本卡复制按钮；
/// grid=true 时限制宽度以对齐网格列。
pub(crate) fn render_group_card(
    ui: &Ui,
    group: &DrawGroup,
    grid: bool,
    reasons: &HashMap<String, HashMap<String, Vec<String>>>,
    applied: &[muse_core::AppliedPreference],
) -> gtk::Box {
    let card = gtk::Box::new(gtk::Orientation::Vertical, 10);
    card.add_css_class("group-card");
    if grid {
        card.set_size_request(330, -1);
    }
    let body = gtk::Box::new(gtk::Orientation::Vertical, 12);
    body.set_margin_top(12);
    body.set_margin_bottom(12);
    body.set_margin_start(14);
    body.set_margin_end(14);
    let head = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    let badge = gtk::Label::new(Some(&format!("第 {} 组", group.index)));
    badge.add_css_class("group-badge");
    badge.set_valign(gtk::Align::Center);
    let glance = gtk::Label::new(Some(
        &group
            .items
            .iter()
            .map(|item| format!("{} {}", category_icon(ui, &item.category), category_display(ui, &item.category)))
            .collect::<Vec<_>>()
            .join(" + "),
    ));
    glance.add_css_class("group-glance");
    glance.set_hexpand(true);
    glance.set_halign(gtk::Align::End);
    glance.set_valign(gtk::Align::Center);
    let copy_button = gtk::Button::with_label("⧉");
    copy_button.add_css_class("card-copy");
    copy_button.set_valign(gtk::Align::Center);
    copy_button.set_tooltip_text(Some("复制本卡内容（含档案与当前状态）"));
    copy_button.connect_clicked({
        let ui = ui.clone();
        let text = group_text(&ui, group);
        move |_| copy_text(&ui, &text, "已复制本卡内容（含档案与当前状态）到剪贴板。")
    });
    // 「换一批」（第八批）：把本卡素材加入显式负反馈集合并立即重抽——用户抽到不喜欢的能换掉。
    let reroll_button = gtk::Button::with_label("↻");
    reroll_button.add_css_class("card-copy");
    reroll_button.set_valign(gtk::Align::Center);
    reroll_button.set_tooltip_text(Some("换一批：把这张卡的素材标记为不要并重新抽卡"));
    let reroll_ids: Vec<String> = group.items.iter().map(|item| item.id.clone()).collect();
    reroll_button.connect_clicked({
        let ui = ui.clone();
        move |_| reroll_excluding(&ui, &reroll_ids)
    });
    head.append(&badge);
    head.append(&glance);
    head.append(&reroll_button);
    head.append(&copy_button);
    body.append(&head);
    // 素材块：分类徽章 + 素材名 + 摘要 + 标签来源 + 档案，逐项清晰分隔。
    let items = &group.items;
    for item in items {
        let block = gtk::Box::new(gtk::Orientation::Vertical, 5);
        let name_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let cat = gtk::Label::new(Some(&format!("{} {}", category_icon(ui, &item.category), category_display(ui, &item.category))));
        cat.add_css_class("cat-badge");
        cat.set_valign(gtk::Align::Center);
        let name = gtk::Label::new(Some(&item.name));
        name.set_halign(gtk::Align::Start);
        name.set_valign(gtk::Align::Center);
        name.add_css_class("material-name");
        name_row.append(&cat);
        name_row.append(&name);
        block.append(&name_row);
        let summary = gtk::Label::new(Some(&item.summary));
        summary.set_halign(gtk::Align::Start);
        summary.set_wrap(true);
        summary.set_xalign(0.0);
        summary.add_css_class("material-summary");
        block.append(&summary);
        let tags = gtk::Label::new(Some(&format!("标签：{} · 来源：{}", item.tags.join("、"), item.source)));
        tags.set_halign(gtk::Align::Start);
        tags.add_css_class("material-meta");
        block.append(&tags);
        if let Some(url) = &item.source_url {
            block.append(&gtk::LinkButton::with_label(url, "查看来源"));
        }
        append_archives(ui, &block, item);
        // 抽卡理由（可解释性）：该词条命中了哪些偏好；服务端只记有命中的条目，
        // 无命中则不显示此行（不编造理由）。
        let reasons_for_item = reason_names(reasons, applied, &item.category, &item.id);
        if !reasons_for_item.is_empty() {
            let reason = gtk::Label::new(Some(&format!("抽中理由：{}", reasons_for_item.join("、"))));
            reason.set_halign(gtk::Align::Start);
            reason.set_wrap(true);
            reason.set_xalign(0.0);
            reason.add_css_class("material-reason");
            reason.set_tooltip_text(Some("该词条命中了下列偏好规则（偏好命中集合按服务端实际计算）"));
            block.append(&reason);
        }
        body.append(&block);
    }
    card.append(&body);
    card
}
/// 紧凑列表行：一行速览（组徽章 + 分类组合 + 首个素材名 + 摘要截断），完整信息在 tooltip 与复制文本中。
pub(crate) fn render_compact_row(ui: &Ui, group: &DrawGroup) -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    row.add_css_class("compact-row");
    let badge = gtk::Label::new(Some(&format!("第 {} 组", group.index)));
    badge.add_css_class("group-badge");
    badge.set_valign(gtk::Align::Center);
    let categories = group.items.iter().map(|item| category_display(ui, &item.category)).collect::<Vec<_>>().join(" + ");
    let lead = group.items.first();
    let lead_name = lead.map(|item| item.name.clone()).unwrap_or_default();
    let title = gtk::Label::new(Some(&format!("{categories} · {lead_name}")));
    title.add_css_class("compact-title");
    title.set_hexpand(true);
    title.set_halign(gtk::Align::Start);
    title.set_valign(gtk::Align::Center);
    title.set_ellipsize(gtk::pango::EllipsizeMode::End);
    let summary = gtk::Label::new(Some(&lead.map(|item| item.summary.clone()).unwrap_or_default()));
    summary.add_css_class("material-meta");
    summary.set_width_chars(30);
    summary.set_halign(gtk::Align::Start);
    summary.set_valign(gtk::Align::Center);
    summary.set_ellipsize(gtk::pango::EllipsizeMode::End);
    let copy_button = gtk::Button::with_label("⧉");
    copy_button.add_css_class("card-copy");
    copy_button.set_valign(gtk::Align::Center);
    copy_button.set_tooltip_text(Some("复制本卡内容（含档案与当前状态）"));
    copy_button.connect_clicked({
        let ui = ui.clone();
        let text = group_text(&ui, group);
        move |_| copy_text(&ui, &text, "已复制本卡内容（含档案与当前状态）到剪贴板。")
    });
    row.append(&badge);
    row.append(&title);
    row.append(&summary);
    row.append(&copy_button);
    row.set_tooltip_text(Some(&group_text(ui, group)));
    row
}
/// 单个素材的复制文本：基础信息 + 标签来源 + 六档案 + 当前状态；缺失字段显式标注「未提供」。
pub(crate) fn item_text(ui: &Ui, item: &muse_core::Material) -> String {
    let mut text = format!("【{}】{}", category_display(ui, &item.category), item.name);
    text.push_str(&format!("\n  摘要：{}", item.summary));
    if !item.tags.is_empty() {
        text.push_str(&format!("\n  标签：{}", item.tags.join("、")));
    }
    text.push_str(&format!("\n  来源：{}", item.source));
    if let Some(url) = &item.source_url {
        text.push_str(&format!("（{url}）"));
    }
    let titles = archive_fields(ui, &item.category);
    for (key, label) in &titles {
        let shown = archive_value(item, key).map(str::trim).filter(|text| !text.is_empty()).unwrap_or("未提供");
        text.push_str(&format!("\n  {label}：{shown}"));
    }
    text
}
pub(crate) fn group_text(ui: &Ui, group: &DrawGroup) -> String {
    let mut text = format!("第 {} 组", group.index);
    for item in &group.items {
        text.push('\n');
        text.push_str(&item_text(ui, item));
    }
    text
}
/// 复制到剪贴板并给出明确反馈：当前环境无剪贴板或无可复制内容时均为失败反馈。
pub(crate) fn copy_text(ui: &Ui, text: &str, ok_message: &str) {
    if text.trim().is_empty() {
        ui.status.set_text("复制失败：没有可复制的内容。");
        append_log(ui, LogLevel::Warn, "复制失败：没有可复制的内容");
        return;
    }
    match gdk::Display::default() {
        Some(display) => {
            display.clipboard().set_text(text);
            ui.status.set_text(ok_message);
            append_log(ui, LogLevel::Success, ok_message);
        }
        None => {
            ui.status.set_text("复制失败：当前环境没有可用剪贴板。");
            append_log(ui, LogLevel::Error, "复制失败：当前环境没有可用剪贴板");
        }
    }
}
pub(crate) fn replay_from_history(ui: &Ui, item: DrawResponse) {
    ui.seed.set_text(&item.seed.to_string());
    ui.count.set_value(item.groups.len() as f64);
    let ids: Vec<String> =
        item.groups.first().map(|group| group.items.iter().map(|material| material.category.clone()).collect()).unwrap_or_default();
    for (id, button) in ui.categories.borrow().iter() {
        button.set_active(ids.contains(id));
    }
    ui.format.set_selected(match item.format {
        OutputFormat::Markdown => 0,
        OutputFormat::Json => 1,
        OutputFormat::Text => 2,
    });
    draw_cards_with_seed(ui, Some(item), false);
}
pub(crate) fn show_history(ui: &Ui) {
    crate::history_window::show(ui);
}
pub(crate) fn export_output(ui: &Ui) {
    let text = ui.output.buffer().text(&ui.output.buffer().start_iter(), &ui.output.buffer().end_iter(), false);
    if text.trim().is_empty() {
        ui.status.set_text("暂无格式化输出，请先完成一次抽卡。");
        return;
    }
    let format = ui.last_draw.borrow().as_ref().map(|item| item.format).unwrap_or_else(|| selected_format(ui));
    // GTK4 4.10 起 FileChooserDialog 弃用（风险册 R3）→ FileDialog 异步 API（save 回调在主上下文执行）。
    // 取消 = Cancelled 错误：静默返回、不留状态栏污点（反例：取消无副作用）；落盘失败才走状态栏+日志。
    let dialog = gtk::FileDialog::new();
    dialog.set_title("导出抽卡结果");
    dialog.set_accept_label(Some("保存"));
    dialog.set_initial_name(Some(match format {
        OutputFormat::Markdown => "muse-result.md",
        OutputFormat::Json => "muse-result.json",
        OutputFormat::Text => "muse-result.txt",
    }));
    dialog.save(Some(&ui.window), gtk::gio::Cancellable::NONE, {
        let ui = ui.clone();
        move |result| match result {
            Ok(file) => {
                if let Some(path) = file.path() {
                    let text = ui.output.buffer().text(&ui.output.buffer().start_iter(), &ui.output.buffer().end_iter(), false);
                    match std::fs::write(&path, text.as_bytes()) {
                        Ok(_) => {
                            ui.status.set_text(&format!("已导出：{}", path.display()));
                            append_log(&ui, LogLevel::Success, &format!("已导出抽卡结果：{}", path.display()));
                        }
                        Err(error) => {
                            ui.status.set_text(&format!("导出失败：{error}"));
                            append_log(&ui, LogLevel::Error, &format!("导出失败：{error}"));
                        }
                    }
                }
            }
            Err(error) => {
                if !error.matches(gtk::gio::IOErrorEnum::Cancelled) {
                    ui.status.set_text(&format!("导出失败：{error}"));
                    append_log(&ui, LogLevel::Error, &format!("导出失败：{error}"));
                }
            }
        }
    });
}
pub(crate) fn selected_format(ui: &Ui) -> OutputFormat {
    match ui.format.selected() {
        1 => OutputFormat::Json,
        2 => OutputFormat::Text,
        _ => OutputFormat::Markdown,
    }
}
pub(crate) fn refresh_favorite_button(ui: &Ui) {
    let current = ui.last_draw.borrow().clone();
    match current {
        Some(item) => {
            ui.favorite.set_sensitive(true);
            ui.favorite.set_label(if item.favorite { "★ 已收藏" } else { "★ 收藏" });
        }
        None => {
            ui.favorite.set_sensitive(false);
            ui.favorite.set_label("★ 收藏");
        }
    }
}
pub(crate) fn toggle_favorite(ui: &Ui) {
    let Some(current) = ui.last_draw.borrow().clone() else {
        ui.status.set_text("请先完成一次抽卡，再收藏当前结果。");
        append_log(ui, LogLevel::Warn, "尚无抽卡结果，收藏未执行");
        return;
    };
    let client = match client(ui) {
        Ok(value) => value,
        Err(error) => {
            ui.status.set_text(&error);
            return;
        }
    };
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
                let message = if favorite {
                    "已收藏当前抽卡结果，可在历史窗口按“仅收藏”查看。"
                } else {
                    "已取消收藏当前抽卡结果。"
                };
                ui.status.set_text(message);
                append_log(&ui, LogLevel::Success, message);
            }
            Err(error) => {
                ui.status.set_text(&format!("收藏操作失败：{error}"));
                append_log(&ui, LogLevel::Error, &format!("收藏操作失败：{error}"));
            }
        }
    });
}
pub(crate) enum SeedValue {
    Value(Option<i64>),
    Invalid,
}
pub(crate) fn parse_seed(value: &str) -> SeedValue {
    let value = value.trim();
    if value.is_empty() {
        SeedValue::Value(None)
    } else {
        value.parse::<i64>().map(Some).map(SeedValue::Value).unwrap_or(SeedValue::Invalid)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn applied(id: &str, name: &str) -> muse_core::AppliedPreference {
        muse_core::AppliedPreference {
            id: id.into(),
            name: name.into(),
            mode: "weight".into(),
            scope: "global".into(),
            category: "plant".into(),
            effect: "applied".into(),
            matched_count: 2,
        }
    }

    /// 正例：命中偏好的词条能拿到偏好名与命中数。
    #[test]
    fn reason_names_lists_preferences_that_matched_the_item() {
        let reasons: HashMap<String, HashMap<String, Vec<String>>> =
            HashMap::from([("plant".to_string(), HashMap::from([("p1".to_string(), vec!["m1".to_string(), "m2".to_string()])]))]);
        let applied_list = vec![applied("p1", "热度")];
        let names = reason_names(&reasons, &applied_list, "plant", "m1");
        assert_eq!(names, vec!["热度（命中 2 条）".to_string()]);
    }

    /// 反例：未命中的词条不得有理由（不编造理由）。
    #[test]
    fn reason_names_empty_for_unmatched_item_or_unknown_category() {
        let reasons: HashMap<String, HashMap<String, Vec<String>>> =
            HashMap::from([("plant".to_string(), HashMap::from([("p1".to_string(), vec!["m1".to_string()])]))]);
        let applied_list = vec![applied("p1", "热度")];
        assert!(reason_names(&reasons, &applied_list, "plant", "m-other").is_empty(), "未命中词条不得显示理由");
        assert!(reason_names(&reasons, &applied_list, "animal", "m1").is_empty(), "分类不匹配不得显示理由");
        assert!(reason_names(&HashMap::new(), &applied_list, "plant", "m1").is_empty(), "无理由数据不得显示理由");
    }

    /// 反例：偏好名缺失时回退为偏好 id（不丢信息，也不编造名称）。
    #[test]
    fn reason_names_fall_back_to_preference_id_when_name_unknown() {
        let reasons: HashMap<String, HashMap<String, Vec<String>>> =
            HashMap::from([("plant".to_string(), HashMap::from([("p9".to_string(), vec!["m1".to_string()])]))]);
        let names = reason_names(&reasons, &[], "plant", "m1");
        assert_eq!(names, vec!["p9（命中 1 条）".to_string()]);
    }
}

#[cfg(test)]
mod exclusion_tests {
    use super::append_excluded;

    /// 正例：排除集合累积且去重（同一素材重复点「换一批」不重复计入）。
    #[test]
    fn excluded_ids_accumulate_without_duplicates() {
        let mut excluded: Vec<String> = Vec::new();
        append_excluded(&mut excluded, &["a".to_string(), "b".to_string()]);
        append_excluded(&mut excluded, &["a".to_string()]);
        assert_eq!(excluded, vec!["a".to_string(), "b".to_string()], "排除集合应去重");
    }

    /// 反例：空输入不改变集合。
    #[test]
    fn excluded_ids_ignore_empty_input() {
        let mut excluded: Vec<String> = vec!["a".to_string()];
        append_excluded(&mut excluded, &[]);
        assert_eq!(excluded, vec!["a".to_string()]);
    }
}
