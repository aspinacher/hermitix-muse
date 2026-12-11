//! 结果/历史视图群构件（build_result_views + ResultViews）：抽卡结果与历史视图的控件组装。
//! 2026-12-07 自 ui.rs 外移（规则 22 控件群外移刀）。

use std::rc::Rc;

use crate::ui_shell::scrolled;
use gtk::prelude::*;

/// 结果/历史视图群的构件包（build_result_views 返回载体；Ui 构造取字段，回调按字段引用）。
/// 2026-12-07 自 build() 切出（规则 22 控件群第三刀）。
pub(crate) struct ResultViews {
    pub(crate) view_stack: gtk::Stack,
    pub(crate) favorite: gtk::Button,
    pub(crate) history: gtk::Button,
    pub(crate) copy: gtk::Button,
    pub(crate) copy_all: gtk::Button,
    pub(crate) export: gtk::Button,
    /// 「清除排除」按钮（第八批）：复位显式负反馈集合。
    pub(crate) clear_excluded: gtk::Button,
    pub(crate) cards: gtk::Box,
    pub(crate) cards_grid: gtk::Grid,
    pub(crate) cards_compact: gtk::Box,
    pub(crate) layout: gtk::DropDown,
    pub(crate) output: gtk::TextView,
    pub(crate) history_list: gtk::Box,
    pub(crate) history_fav_only: Rc<std::cell::Cell<bool>>,
    pub(crate) card_area: gtk::Box,
    pub(crate) history_back: gtk::Button,
    pub(crate) history_all: gtk::ToggleButton,
    pub(crate) history_fav: gtk::ToggleButton,
}

pub(crate) fn build_result_views() -> ResultViews {
    // 视图栈：抽卡结果 / 抽卡历史，同页内切换，不弹窗。
    let view_stack = gtk::Stack::new();
    view_stack.set_hexpand(true);
    view_stack.set_vexpand(true);
    view_stack.set_transition_type(gtk::StackTransitionType::Crossfade);

    // —— 结果视图：顶部是对当前结果的操作工具条，中间卡片/文本双视图。
    let view_result = gtk::Box::new(gtk::Orientation::Vertical, 8);
    let result_section = gtk::Label::new(Some("抽卡结果"));
    result_section.add_css_class("section-title");
    result_section.set_halign(gtk::Align::Start);
    view_result.append(&result_section);
    // 工具条收敛为「对当前抽卡结果的操作」；素材库入口统一在顶部「词条管理」导航卡，不再两处重复。
    let toolbar = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let favorite = gtk::Button::with_label("★ 收藏");
    favorite.set_sensitive(false);
    favorite.set_tooltip_text(Some("收藏 / 取消收藏当前结果"));
    let history = gtk::Button::with_label("🕘 历史");
    history.set_tooltip_text(Some("在本页查看抽卡历史，可按仅收藏过滤并复现"));
    let copy = gtk::Button::with_label("📋 复制");
    copy.set_tooltip_text(Some("复制「格式化输出」页的当前文本"));
    let copy_all = gtk::Button::with_label("⧉ 复制全部卡片");
    copy_all.set_tooltip_text(Some("复制当前全部结果卡片内容（含档案与当前状态）"));
    let export = gtk::Button::with_label("💾 导出");
    export.set_tooltip_text(Some("把当前格式化输出保存为文件"));
    // 「清除排除」（第八批）：把此前点「换一批」标记为不要的素材放回池中——否则用户无法恢复。
    let clear_excluded = gtk::Button::with_label("↺ 清除排除");
    clear_excluded.set_tooltip_text(Some("清除「换一批」标记为不要的素材，它们重新参与抽卡"));
    for button in [&favorite, &history, &copy, &copy_all, &export, &clear_excluded] {
        button.add_css_class("tool-btn");
        toolbar.append(button);
    }
    view_result.append(&toolbar);

    let notebook = gtk::Notebook::new();
    notebook.set_hexpand(true);
    notebook.set_vexpand(true);
    // 结果卡片三种布局：单列（详情）/ 网格（对比浏览）/ 紧凑列表（速览）；由布局切换器实时切换。
    let cards = gtk::Box::new(gtk::Orientation::Vertical, 14);
    // 网格布局用均分列宽的 Grid：FlowBox 按最宽子件的自然宽度分列，换行标签会把列撑满，
    // 网格会退化成单列；Grid 的均分列与自然宽度无关，2 列稳定成立。
    let cards_grid = gtk::Grid::new();
    cards_grid.set_column_homogeneous(true);
    cards_grid.set_column_spacing(12);
    cards_grid.set_row_spacing(12);
    let cards_compact = gtk::Box::new(gtk::Orientation::Vertical, 4);
    let card_area = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let card_page = gtk::Box::new(gtk::Orientation::Vertical, 6);
    let layout_bar = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let layout_label = gtk::Label::new(Some("卡片布局"));
    layout_label.add_css_class("dim-label");
    layout_label.set_valign(gtk::Align::Center);
    let layout = gtk::DropDown::from_strings(&["单列", "网格", "紧凑列表"]);
    crate::ui_shortcuts::accessible_name(&layout, "结果布局");
    layout.set_selected(0);
    layout.set_valign(gtk::Align::Center);
    layout.set_tooltip_text(Some("三种布局信息一致，仅排布不同"));
    layout_bar.append(&layout_label);
    layout_bar.append(&layout);
    card_page.append(&layout_bar);
    let card_scroll = scrolled(&card_area);
    // 结果区画布不再拉满：内容贴顶；滚动窗铺 panel-card 底色，剩余空间即卡片内留白
    // （2026-12-06 用户反馈「下方一大片空白」）。
    card_scroll.add_css_class("panel-card");
    card_scroll.set_margin_top(6);
    card_page.append(&card_scroll);
    card_area.append(&cards);
    // 初始空态：首次抽卡前给出明确引导，避免结果区空白虚空。
    let empty_hint =
        gtk::Label::new(Some("还没有抽卡结果：在右上角选择创作工程，然后在左侧选择抽卡目的或素材分类，点左下方「随机抽卡」开始。"));
    empty_hint.add_css_class("empty-state");
    empty_hint.set_wrap(true);
    cards.append(&empty_hint);
    notebook.append_page(&card_page, Some(&gtk::Label::new(Some("灵感卡片"))));
    let output = gtk::TextView::builder().editable(false).monospace(true).wrap_mode(gtk::WrapMode::WordChar).build();
    let output_scroll = scrolled(&output);
    notebook.append_page(&output_scroll, Some(&gtk::Label::new(Some("格式化输出"))));
    view_result.append(&notebook);
    view_stack.add_named(&view_result, Some("result"));

    // —— 历史视图：本页内浏览全部/仅收藏历史，支持原结果查看、重抽、备注与删除（行内确认）。
    let view_history = gtk::Box::new(gtk::Orientation::Vertical, 8);
    let history_header = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let history_section = gtk::Label::new(Some("抽卡历史"));
    history_section.add_css_class("section-title");
    history_section.set_halign(gtk::Align::Start);
    history_section.set_hexpand(true);
    let history_back = gtk::Button::with_label("← 返回结果");
    history_back.add_css_class("btn-soft");
    history_back.set_valign(gtk::Align::Center);
    history_back.set_tooltip_text(Some("返回抽卡结果视图"));
    history_header.append(&history_section);
    history_header.append(&history_back);
    view_history.append(&history_header);
    let history_all = gtk::ToggleButton::with_label("全部历史");
    history_all.add_css_class("chip");
    let history_fav = gtk::ToggleButton::with_label("仅收藏");
    history_fav.add_css_class("chip");
    history_all.set_active(true);
    let history_filters = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    history_filters.append(&history_all);
    history_filters.append(&history_fav);
    view_history.append(&history_filters);
    let history_list = gtk::Box::new(gtk::Orientation::Vertical, 8);
    let history_hint = gtk::Label::new(Some("还没有历史记录：完成抽卡后，这里会显示每次抽卡的结果。"));
    history_hint.add_css_class("empty-state");
    history_hint.set_wrap(true);
    history_list.append(&history_hint);
    let history_scroll = scrolled(&history_list);
    history_scroll.add_css_class("panel-card");
    history_scroll.set_margin_top(6);
    view_history.append(&history_scroll);
    view_stack.add_named(&view_history, Some("history"));

    let history_fav_only = Rc::new(std::cell::Cell::new(false));
    ResultViews {
        view_stack,
        favorite,
        history,
        copy,
        copy_all,
        export,
        clear_excluded,
        cards,
        cards_grid,
        cards_compact,
        layout,
        output,
        history_list,
        history_fav_only,
        card_area,
        history_back,
        history_all,
        history_fav,
    }
}
