use crate::run_bg;
use gtk::gdk;
use gtk::prelude::*;
use muse_client::MuseClient;
use muse_core::{validate_draw, Bootstrap, Category, DrawGroup, DrawRequest, DrawResponse, HistoryPatch, OutputFormat};
use std::cell::RefCell;
use std::rc::Rc;

const APP_CSS: &str = "
/* 顶栏：品牌一句话 + 收纳的服务连接开关，高度压缩到一行。 */
.topbar { background: linear-gradient(115deg, #4b3f86, #6c4fa3 60%, #8a63bd); border-radius: 14px; padding: 12px 18px; }
.topbar-title { color: #ffffff; font-size: 17px; font-weight: 700; }
.topbar-sub { color: alpha(#ffffff, 0.82); font-size: 11px; }
.topbar-toggle { color: #ffffff; background: alpha(#ffffff, 0.16); border-radius: 999px; padding: 5px 14px; border: none; }
.topbar-toggle:hover { background: alpha(#ffffff, 0.28); }
.topbar-toggle:checked { background: alpha(#ffffff, 0.34); }

/* 通用浅色面板与配置侧栏。 */
.panel-card { background: alpha(#6c4fa3, 0.07); border-radius: 12px; padding: 10px 12px; }
.config-panel { background: alpha(#6c4fa3, 0.05); border-radius: 14px; padding: 12px 12px 8px; }
.config-label { font-size: 11px; font-weight: 700; opacity: 0.62; }

/* chips：场景预设与素材分类共用，选中态用同色系深浅区分。 */
.chip { border-radius: 999px; padding: 5px 13px; margin: 0; border: 1px solid alpha(#6c4fa3, 0.3); font-size: 12px; }
.chip:hover { background: alpha(#6c4fa3, 0.1); }
.chip:checked { background: alpha(#6c4fa3, 0.22); border-color: alpha(#6c4fa3, 0.6); font-weight: 600; }
.scene-flow { padding: 2px 0; }

/* 结果区：组合卡片为页面视觉主体。 */
.group-card { background: alpha(#6c4fa3, 0.06); border: 1px solid alpha(#6c4fa3, 0.16); border-radius: 14px; }
.group-badge { background: #6c4fa3; color: #ffffff; border-radius: 999px; padding: 3px 12px; font-size: 12px; font-weight: 700; }
.group-glance { font-size: 12px; opacity: 0.65; }
.cat-badge { background: alpha(#6c4fa3, 0.14); border-radius: 999px; padding: 2px 10px; font-size: 11px; font-weight: 600; }
.material-name { font-size: 15px; font-weight: 700; }
.material-summary { font-size: 13px; }
.material-meta { font-size: 11px; opacity: 0.62; }
.archive-block { border-left: 2px solid alpha(#6c4fa3, 0.28); padding-left: 12px; }
.archive-key { font-size: 11px; font-weight: 700; opacity: 0.5; }
.archive-value { font-size: 12px; opacity: 0.88; }
.empty-state { opacity: 0.55; padding: 48px 20px; font-size: 13px; }
.result-status { font-size: 12px; }
/* 布局切换：紧凑列表行与卡片内联复制按钮。 */
.compact-row { border-radius: 10px; padding: 5px 10px; background: alpha(#6c4fa3, 0.05); }
.compact-row:hover { background: alpha(#6c4fa3, 0.1); }
.compact-title { font-size: 13px; font-weight: 600; }
.card-copy { border-radius: 999px; padding: 2px 9px; border: 1px solid alpha(#6c4fa3, 0.25); background: transparent; font-size: 12px; }
.card-copy:hover { background: alpha(#6c4fa3, 0.12); }
";

/// 抽卡目的预设：一键带入推荐的分类组合、轮数与输出格式；分类是否可用以服务端 bootstrap 为准。
struct ScenePreset {
    icon: &'static str,
    name: &'static str,
    hint: &'static str,
    categories: &'static [&'static str],
    rounds: u32,
    format: usize,
}

const SCENES: &[ScenePreset] = &[
    ScenePreset { icon: "📝", name: "文章灵感", hint: "场景、事件与信物，帮观点快速落地", categories: &["attraction", "event", "prop"], rounds: 2, format: 0 },
    ScenePreset { icon: "📖", name: "小说人物", hint: "人物、兵器与阵营之间的张力", categories: &["character", "weapon", "faction"], rounds: 3, format: 0 },
    ScenePreset { icon: "🎬", name: "剧本场景", hint: "世界规则、冲突与时代细节", categories: &["world", "event", "clothing"], rounds: 2, format: 0 },
    ScenePreset { icon: "🎮", name: "游戏设定", hint: "势力体系、装备与核心规则", categories: &["world", "faction", "weapon"], rounds: 3, format: 0 },
    ScenePreset { icon: "🎲", name: "自由组合", hint: "分类、轮数完全由你掌控", categories: &[], rounds: 0, format: 0 },
];

/// 档案标题按 contentKind 分流：虚构分类用人设六档案，真实分类用写实六档案；数组顺序即展示重要度。
/// 档案标题按分类 ID 分流：每个分类一套符合自身身份的六档案标题（修正早期全部套用人物六档案的问题）。
/// 分类 ID 来自数据库 muse_category；新增分类无映射时按 contentKind 回退默认标题，不影响功能。
const DEFAULT_FICTION_ARCHIVE_TITLES: [&str; 6] = ["外貌", "性格", "背景经历", "能力技能", "习惯偏好", "人际关系"];
const DEFAULT_REAL_ARCHIVE_TITLES: [&str; 6] = ["形态样貌", "气质特征", "历史沿革", "用途看点", "时节习性", "文化关联"];
const CATEGORY_ARCHIVE_TITLES: &[(&str, [&str; 6])] = &[
    ("character", ["外貌", "性格", "背景经历", "能力技能", "习惯偏好", "人际关系"]),
    ("weapon", ["形制外观", "属性倾向", "铸造来历", "实战威能", "养护讲究", "传承脉络"]),
    ("prop", ["外观形制", "灵力秉性", "来历流转", "异能效用", "启用讲究", "与主因缘"]),
    ("clothing", ["款式外观", "气质风度", "裁制来历", "功用机能", "洗护讲究", "穿着场合"]),
    ("world", ["地貌景观", "天地脾性", "沿革变迁", "法则奇观", "节律物候", "势力格局"]),
    ("faction", ["旗印装束", "行事风格", "创立沿革", "势力权能", "内部规矩", "外交盟约"]),
    ("event", ["场面景象", "氛围底色", "起因源流", "波及后果", "固定节律", "民间传说"]),
    ("historical-figure", ["形貌", "风范气度", "生平沿革", "功业看点", "遗风时评", "人际关联"]),
    ("plant", ["形态样貌", "生长习性", "培育沿革", "效用价值", "栽培养护", "人文关联"]),
    ("animal", ["形态样貌", "脾性气质", "物种沿革", "能力用途", "驯养习性", "文化关联"]),
    ("attraction", ["形貌格局", "气质风貌", "历史沿革", "游览看点", "时节天候", "文化关联"]),
    ("landmark", ["形态构造", "环境气质", "建造沿革", "功能用途", "维护节律", "人文关联"]),
];
/// 档案七·当前状态：两类分类共用标题；未提供（库内为空）时显式标记，不与「漏渲染」混淆。
const CURRENT_STATUS_TITLE: &str = "当前状态";
const UNPROVIDED_NOTE: &str = "未提供（暂无数据；可在素材库编辑补充，系统不会代填）";

/// 按分类 ID 取该分类的六档案标题；未知分类（数据库新增）按 contentKind 回退默认标题。
pub(crate) fn archive_titles(ui: &Ui, id: &str) -> &'static [&'static str; 6] {
    if let Some((_, titles)) = CATEGORY_ARCHIVE_TITLES.iter().find(|(category, _)| *category == id) {
        titles
    } else if category_kind(ui, id) == "fiction" {
        &DEFAULT_FICTION_ARCHIVE_TITLES
    } else {
        &DEFAULT_REAL_ARCHIVE_TITLES
    }
}

/// 来自 bootstrap 的业务上限；连接成功前使用与历史版本一致的保守默认值。
#[derive(Clone, Copy)]
pub(crate) struct Limits {
    pub(crate) max_categories: u32,
    pub(crate) max_count: u32,
}
impl Default for Limits {
    fn default() -> Self {
        Self { max_categories: 8, max_count: 20 }
    }
}

#[derive(Clone)]
pub(crate) struct Ui {
    pub(crate) window: gtk::ApplicationWindow,
    pub(crate) server: gtk::Entry,
    pub(crate) token: gtk::PasswordEntry,
    pub(crate) category_flow: gtk::FlowBox,
    pub(crate) categories: Rc<RefCell<Vec<(String, gtk::ToggleButton)>>>,
    pub(crate) catalog: Rc<RefCell<Vec<Category>>>,
    pub(crate) limits: Rc<RefCell<Limits>>,
    pub(crate) count: gtk::SpinButton,
    pub(crate) format: gtk::DropDown,
    pub(crate) seed: gtk::Entry,
    pub(crate) status: gtk::Label,
    pub(crate) cards: gtk::Box,
    pub(crate) cards_grid: gtk::Grid,
    pub(crate) cards_compact: gtk::Box,
    pub(crate) card_area: gtk::Box,
    pub(crate) layout: gtk::DropDown,
    pub(crate) output: gtk::TextView,
    pub(crate) last_draw: Rc<RefCell<Option<DrawResponse>>>,
    pub(crate) favorite: gtk::Button,
    pub(crate) scenes: Rc<RefCell<Vec<gtk::ToggleButton>>>,
}

pub fn build(app: &gtk::Application) {
    install_css();
    let window = gtk::ApplicationWindow::builder()
        .application(app).title("Hermitix Muse · 创作灵感抽卡")
        .default_width(1280).default_height(860).build();
    let root = gtk::Box::new(gtk::Orientation::Vertical, 10);
    root.set_margin_top(14); root.set_margin_bottom(14);
    root.set_margin_start(16); root.set_margin_end(16);

    // 紧凑顶栏：品牌定位一行说清，右侧收纳服务连接开关。
    let topbar = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    topbar.add_css_class("topbar");
    let brand = gtk::Box::new(gtk::Orientation::Vertical, 2);
    brand.set_hexpand(true);
    let title = gtk::Label::new(Some("Hermitix Muse 灵感抽卡"));
    title.add_css_class("topbar-title"); title.set_halign(gtk::Align::Start);
    let subtitle = gtk::Label::new(Some("先选抽卡目的，再由服务端素材库为你的创作组合灵感"));
    subtitle.add_css_class("topbar-sub"); subtitle.set_halign(gtk::Align::Start);
    brand.append(&title); brand.append(&subtitle);
    let conn_toggle = gtk::ToggleButton::with_label("⚙ 服务连接");
    conn_toggle.add_css_class("topbar-toggle"); conn_toggle.set_valign(gtk::Align::Center);
    conn_toggle.set_tooltip_text(Some("展开/收起服务地址与令牌（启动时已自动连接）"));
    topbar.append(&brand); topbar.append(&conn_toggle);
    root.append(&topbar);

    // 服务连接：低频配置，默认收起，需要时从顶栏展开。
    let conn_revealer = gtk::Revealer::new();
    conn_revealer.set_transition_type(gtk::RevealerTransitionType::SlideDown);
    conn_revealer.set_reveal_child(false);
    let connection = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    connection.add_css_class("panel-card");
    let server = gtk::Entry::new();
    server.set_text("http://127.0.0.1:18765"); server.set_hexpand(true);
    server.set_tooltip_text(Some("独立 hermitix-muse 服务地址"));
    let token = gtk::PasswordEntry::new();
    token.set_text("muse-dev-token"); token.set_show_peek_icon(true);
    token.set_tooltip_text(Some("服务端 MUSE_API_TOKEN"));
    let connect = gtk::Button::with_label("连接服务");
    connection.append(&labeled("服务", &server)); connection.append(&labeled("令牌", &token));
    connection.append(&connect);
    conn_revealer.set_child(Some(&connection));
    root.append(&conn_revealer);
    conn_toggle.connect_toggled(move |button| conn_revealer.set_reveal_child(button.is_active()));

    // 主体：左侧配置侧栏（次级区域）+ 右侧抽卡结果（视觉焦点），拖拽中缝可再分配宽度。
    let paned = gtk::Paned::new(gtk::Orientation::Horizontal);
    paned.set_hexpand(true); paned.set_vexpand(true);
    paned.set_position(352);
    paned.set_shrink_start_child(false);

    // 配置侧栏：场景预设 → 素材分类 → 抽取参数（可滚动）；抽卡主操作固定在底部不随滚动消失。
    let config = gtk::Box::new(gtk::Orientation::Vertical, 8);
    config.add_css_class("config-panel");
    config.set_width_request(352);
    let config_scroll = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vscrollbar_policy(gtk::PolicyType::Automatic)
        .vexpand(true).build();
    let config_body = gtk::Box::new(gtk::Orientation::Vertical, 10);
    config_body.set_margin_top(4); config_body.set_margin_end(4);

    // 抽卡目的：五个场景预设压缩为 chips，说明文字移入 tooltip。
    let purpose_label = gtk::Label::new(Some("抽卡目的（一键带入推荐组合）"));
    purpose_label.add_css_class("config-label"); purpose_label.set_halign(gtk::Align::Start);
    config_body.append(&purpose_label);
    let scene_flow = gtk::FlowBox::new();
    scene_flow.set_selection_mode(gtk::SelectionMode::None);
    scene_flow.set_max_children_per_line(2);
    scene_flow.set_column_spacing(8); scene_flow.set_row_spacing(8);
    scene_flow.add_css_class("scene-flow");
    let mut scene_buttons: Vec<gtk::ToggleButton> = Vec::new();
    for scene in SCENES {
        let button = gtk::ToggleButton::with_label(&format!("{} {}", scene.icon, scene.name));
        button.add_css_class("chip");
        button.set_tooltip_text(Some(scene.hint));
        button.set_hexpand(true);
        scene_flow.insert(&button, -1);
        scene_buttons.push(button);
    }
    config_body.append(&scene_flow);

    // 素材分类：来自 bootstrap 的 chips。
    let category_label = gtk::Label::new(Some("素材分类（每类各抽一张，上限以服务端为准）"));
    category_label.add_css_class("config-label"); category_label.set_halign(gtk::Align::Start);
    config_body.append(&category_label);
    let category_flow = gtk::FlowBox::new();
    category_flow.set_selection_mode(gtk::SelectionMode::None);
    category_flow.set_max_children_per_line(3);
    category_flow.set_column_spacing(8); category_flow.set_row_spacing(8);
    let categories = Rc::new(RefCell::new(Vec::new()));
    let catalog = Rc::new(RefCell::new(Vec::new()));
    let limits = Rc::new(RefCell::new(Limits::default()));
    config_body.append(&category_flow);

    // 抽取参数：纵排紧凑行，必要参数（轮数/格式/种子）常驻可见。
    let options_label = gtk::Label::new(Some("抽取参数"));
    options_label.add_css_class("config-label"); options_label.set_halign(gtk::Align::Start);
    config_body.append(&options_label);
    let count = gtk::SpinButton::with_range(1.0, limits.borrow().max_count as f64, 1.0);
    count.set_value(3.0); count.set_tooltip_text(Some("每个已选分类各抽一张，组成一轮；这里指定轮数"));
    let format = gtk::DropDown::from_strings(&["Markdown", "JSON", "纯文本"]);
    let seed = gtk::Entry::new();
    seed.set_placeholder_text(Some("种子：留空随机，整数可复现")); seed.set_hexpand(true);
    for row in [labeled("组合轮数", &count), labeled("输出格式", &format), labeled("种子", &seed)] {
        row.set_spacing(8);
        config_body.append(&row);
    }

    config_scroll.set_child(Some(&config_body));
    config.append(&config_scroll);
    let action_bar = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    action_bar.set_margin_top(2);
    let random = gtk::Button::with_label("🎲 随机抽卡"); random.add_css_class("suggested-action");
    random.set_hexpand(true); random.set_tooltip_text(Some("按当前分类与轮数立即抽卡"));
    let draw = gtk::Button::with_label("🎯 按种子");
    draw.set_hexpand(true);
    draw.set_tooltip_text(Some("用上方种子输入框中的整数复现一次抽卡"));
    for button in [&random, &draw] { action_bar.append(button); }
    config.append(&action_bar);
    paned.set_start_child(Some(&config));

    // 结果区：顶部是对结果的操作工具条，中间卡片/文本双视图，底部全局状态行。
    let result = gtk::Box::new(gtk::Orientation::Vertical, 8);
    let toolbar = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let favorite = gtk::Button::with_label("★ 收藏"); favorite.set_sensitive(false);
    favorite.set_tooltip_text(Some("一键收藏或取消收藏当前展示的抽卡结果"));
    let library = gtk::Button::with_label("📚 素材库");
    let history = gtk::Button::with_label("🕘 历史");
    let copy = gtk::Button::with_label("📋 复制");
    let export = gtk::Button::with_label("💾 导出");
    for button in [&favorite, &library, &history, &copy, &export] { toolbar.append(button); }
    result.append(&toolbar);

    let notebook = gtk::Notebook::new(); notebook.set_hexpand(true); notebook.set_vexpand(true);
    // 结果卡片三种布局：单列（详情）/ 网格（对比浏览）/ 紧凑列表（速览）；由布局切换器实时切换。
    let cards = gtk::Box::new(gtk::Orientation::Vertical, 14);
    // 网格布局用均分列宽的 Grid：FlowBox 按最宽子件的自然宽度分列，换行标签会把列撑满，
    // 网格会退化成单列；Grid 的均分列与自然宽度无关，2 列稳定成立。
    let cards_grid = gtk::Grid::new();
    cards_grid.set_column_homogeneous(true);
    cards_grid.set_column_spacing(12); cards_grid.set_row_spacing(12);
    let cards_compact = gtk::Box::new(gtk::Orientation::Vertical, 4);
    let card_area = gtk::Box::new(gtk::Orientation::Vertical, 0);
    card_area.set_vexpand(true);
    let card_page = gtk::Box::new(gtk::Orientation::Vertical, 6);
    let layout_bar = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let layout_label = gtk::Label::new(Some("卡片布局"));
    layout_label.add_css_class("dim-label"); layout_label.set_valign(gtk::Align::Center);
    let layout = gtk::DropDown::from_strings(&["单列", "网格", "紧凑列表"]);
    layout.set_selected(0); layout.set_valign(gtk::Align::Center);
    layout.set_tooltip_text(Some("切换抽卡结果的展示布局；三种布局信息一致，仅排布不同"));
    let copy_all = gtk::Button::with_label("⧉ 复制全部卡片");
    copy_all.set_tooltip_text(Some("复制当前全部组合卡片内容（含档案与当前状态）"));
    copy_all.set_valign(gtk::Align::Center);
    layout_bar.append(&layout_label); layout_bar.append(&layout); layout_bar.append(&copy_all);
    card_page.append(&layout_bar);
    let card_scroll = scrolled(&card_area);
    card_page.append(&card_scroll);
    card_area.append(&cards);
    notebook.append_page(&card_page, Some(&gtk::Label::new(Some("灵感卡片"))));
    let output = gtk::TextView::builder().editable(false).monospace(true)
        .wrap_mode(gtk::WrapMode::WordChar).build();
    let output_scroll = scrolled(&output);
    notebook.append_page(&output_scroll, Some(&gtk::Label::new(Some("格式化输出"))));
    result.append(&notebook);

    let status = gtk::Label::new(Some("正在连接独立 Muse 服务；分类与素材池由服务端数据库提供。"));
    status.set_halign(gtk::Align::Start); status.set_wrap(true); status.set_xalign(0.0);
    status.add_css_class("dim-label"); status.add_css_class("result-status");
    result.append(&status);
    paned.set_end_child(Some(&result));
    root.append(&paned);
    window.set_child(Some(&root));

    let last_draw = Rc::new(RefCell::new(None));
    let scenes = Rc::new(RefCell::new(Vec::new()));
    *scenes.borrow_mut() = scene_buttons;
    let ui = Rc::new(Ui { window: window.clone(), server, token, category_flow, categories, catalog, limits,
        count, format, seed, status, cards, cards_grid, cards_compact, card_area, layout: layout.clone(), output, last_draw, favorite: favorite.clone(), scenes });
    connect.connect_clicked({ let ui = ui.clone(); move |_| connect_service(&ui) });
    for (index, button) in ui.scenes.borrow().iter().enumerate() {
        button.connect_toggled({ let ui = ui.clone(); move |toggled| {
            if toggled.is_active() {
                for other in ui.scenes.borrow().iter() {
                    if !std::ptr::eq(other.as_ptr(), toggled.as_ptr()) && other.is_active() { other.set_active(false); }
                }
                apply_scene(&ui, index);
            } else {
                ui.status.set_text("已回到自由组合：分类与轮数保持当前状态，可继续微调。");
            }
        }});
    }
    random.connect_clicked({ let ui = ui.clone(); move |_| draw_random(&ui) });
    draw.connect_clicked({ let ui = ui.clone(); move |_| draw_cards(&ui) });
    layout.connect_selected_notify({ let ui = ui.clone(); move |_| {
        apply_card_layout(&ui);
        if let Some(response) = ui.last_draw.borrow().clone() { render_cards(&ui, &response); }
        let name = ["单列", "网格", "紧凑列表"][ui.layout.selected().min(2) as usize];
        ui.status.set_text(&format!("已切换到{name}布局；信息内容不变，可继续抽卡或切换其他布局。"));
    }});
    copy_all.connect_clicked({ let ui = ui.clone(); move |_| {
        let Some(response) = ui.last_draw.borrow().clone() else {
            ui.status.set_text("复制失败：还没有抽卡结果，请先完成一次抽卡。");
            return;
        };
        let text = response.groups.iter().map(|group| group_text(&ui, group)).collect::<Vec<_>>().join("\n\n");
        copy_text(&ui, &text, "已复制全部卡片内容（含档案与当前状态）到剪贴板。");
    }});
    favorite.connect_clicked({ let ui = ui.clone(); move |_| toggle_favorite(&ui) });
    library.connect_clicked({ let ui = ui.clone(); move |_| crate::library_window::show(&ui) });
    history.connect_clicked({ let ui = ui.clone(); move |_| show_history(&ui) });
    copy.connect_clicked({ let ui = ui.clone(); move |_| {
        let text = ui.output.buffer().text(&ui.output.buffer().start_iter(), &ui.output.buffer().end_iter(), false);
        if text.trim().is_empty() {
            ui.status.set_text("暂无格式化输出，请先完成一次抽卡。");
            return;
        }
        if let Some(display) = gdk::Display::default() { display.clipboard().set_text(text.as_str()); }
        ui.status.set_text("已复制格式化输出。");
    }});
    export.connect_clicked({ let ui = ui.clone(); move |_| export_output(&ui) });
    connect_service(&ui);
    window.present();
}

fn install_css() {
    let provider = gtk::CssProvider::new();
    provider.load_from_data(APP_CSS);
    if let Some(display) = gdk::Display::default() {
        gtk::style_context_add_provider_for_display(&display, &provider, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
    }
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
/// 分类显示名：来自 bootstrap 的数据库分类；未知分类回退为 ID 本身。
pub(crate) fn category_display(ui: &Ui, id: &str) -> String {
    ui.catalog.borrow().iter().find(|category| category.id == id)
        .map(|category| category.label.clone())
        .unwrap_or_else(|| id.to_string())
}
pub(crate) fn category_icon(ui: &Ui, id: &str) -> String {
    ui.catalog.borrow().iter().find(|category| category.id == id)
        .map(|category| category.icon.clone())
        .unwrap_or_else(|| "✦".to_string())
}
/// 分类内容属性：fiction 用人设六档案标题，其余（real）用写实六档案标题；未知分类回退 real。
pub(crate) fn category_kind(ui: &Ui, id: &str) -> String {
    ui.catalog.borrow().iter().find(|category| category.id == id)
        .map(|category| if category.content_kind.is_empty() { "real".to_string() } else { category.content_kind.clone() })
        .unwrap_or_else(|| "real".to_string())
}
/// 档案分层展示：左边框轻量分组，逐行「标题 + 内容」；六档案按 contentKind 分流标题，
/// 第七项「当前状态」未提供时显式标记（不与漏渲染混淆），无任何档案内容时不渲染整块。
fn append_archives(ui: &Ui, container: &gtk::Box, item: &muse_core::Material) {
    let titles = archive_titles(ui, &item.category);
    let values: [&Option<String>; 6] = [&item.appearance, &item.personality, &item.background, &item.abilities, &item.habits, &item.relations];
    let mut pairs: Vec<(&str, &str, bool)> = titles.iter().copied().zip(values)
        .filter_map(|(title, value)| value.as_deref().map(|text| (title, text, false)))
        .collect();
    if pairs.is_empty() && item.current_status.as_deref().map(str::trim).filter(|text| !text.is_empty()).is_none() {
        return;
    }
    let status_text = item.current_status.as_deref().map(str::trim).filter(|text| !text.is_empty());
    pairs.push((CURRENT_STATUS_TITLE, status_text.unwrap_or(UNPROVIDED_NOTE), status_text.is_none()));
    let archive_box = gtk::Box::new(gtk::Orientation::Vertical, 4);
    archive_box.add_css_class("archive-block");
    for (title, text, unprovided) in pairs {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let key = gtk::Label::new(Some(title));
        key.add_css_class("archive-key"); key.set_width_chars(6); key.set_halign(gtk::Align::Start);
        key.set_valign(gtk::Align::Start);
        let value = gtk::Label::new(Some(text));
        if unprovided { value.add_css_class("dim-label"); }
        value.add_css_class("archive-value");
        value.set_wrap(true); value.set_xalign(0.0); value.set_hexpand(true); value.set_halign(gtk::Align::Start);
        row.append(&key); row.append(&value);
        archive_box.append(&row);
    }
    container.append(&archive_box);
}
/// 应用抽卡目的预设：只联动当前素材库中存在的分类，避免服务端停用分类后预设失效。
fn apply_scene(ui: &Ui, index: usize) {
    let scene = &SCENES[index];
    if scene.categories.is_empty() {
        ui.status.set_text(&format!("自由组合：分类与轮数保持当前状态；{}。", scene.hint));
        return;
    }
    let available: Vec<String> = scene.categories.iter()
        .filter(|id| ui.catalog.borrow().iter().any(|category| &category.id == *id))
        .map(|id| id.to_string())
        .collect();
    if available.is_empty() {
        ui.status.set_text(&format!("「{}」的分类在当前素材库中不可用，请改用自由组合并手动选择。", scene.name));
        return;
    }
    for (id, button) in ui.categories.borrow().iter() {
        button.set_active(available.contains(id));
    }
    if scene.rounds > 0 {
        let max = ui.count.adjustment().upper();
        ui.count.set_value((scene.rounds as f64).min(max));
    }
    ui.format.set_selected(scene.format as u32);
    ui.status.set_text(&format!("已应用「{}」：{}。分类与轮数可继续微调。", scene.name, scene.hint));
}
/// 用 bootstrap 数据重建分类 chips 并应用业务上限。
fn apply_bootstrap(ui: &Ui, bootstrap: &Bootstrap) {
    *ui.catalog.borrow_mut() = bootstrap.categories.clone();
    while let Some(child) = ui.category_flow.first_child() { ui.category_flow.remove(&child); }
    ui.categories.borrow_mut().clear();
    for (index, category) in bootstrap.categories.iter().enumerate() {
        let button = gtk::ToggleButton::with_label(&format!("{} {}", category.icon, category.label));
        button.set_active(index < 3);
        button.add_css_class("chip");
        button.set_tooltip_text(Some(&format!("{}；内置 {}，联网缓存 {}",
            category.description, category.builtin_count, category.cached_count)));
        ui.category_flow.insert(&button, -1);
        ui.categories.borrow_mut().push((category.id.clone(), button));
    }
    let max_count = bootstrap.settings.get("draw.count.max").copied().unwrap_or(20).max(1) as f64;
    ui.count.set_range(1.0, max_count);
    if ui.count.value() > max_count { ui.count.set_value(max_count); }
    *ui.limits.borrow_mut() = Limits {
        max_categories: bootstrap.settings.get("draw.categories.max").copied().unwrap_or(8).max(1) as u32,
        max_count: max_count as u32,
    };
}
fn connect_service(ui: &Ui) {
    let client = match client(ui) { Ok(value) => value, Err(error) => { ui.status.set_text(&error); return; } };
    ui.status.set_text("正在连接独立 Muse 服务…");
    run_bg(move || client.bootstrap(), {
        let ui = ui.clone();
        move |result: Result<Bootstrap, _>| match result {
            Ok(bootstrap) => {
                let count = bootstrap.categories.len();
                apply_bootstrap(&ui, &bootstrap);
                ui.status.set_text(&format!("连接成功：{} 个素材分类已就绪，在左侧选抽卡目的或分类，点左下「随机抽卡」开始。", count));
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
    let limits = *ui.limits.borrow();
    if let Err(error) = validate_draw(&categories, ui.count.value() as u32, limits.max_categories, limits.max_count) {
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
        // 联网补全已从桌面端移除（用户 2026-12-01 决策）：请求恒为本地素材池，query 恒空。
        online: false,
        query: None,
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
pub(crate) fn render_response(ui: &Ui, response: &DrawResponse) {
    *ui.last_draw.borrow_mut() = Some(response.clone());
    refresh_favorite_button(ui);
    render_cards(ui, response);
    ui.output.buffer().set_text(&response.content);
}
/// 按当前布局填充三种容器：单列 / 网格 / 紧凑列表共用同一份数据，切换布局只换排布不换内容。
fn render_cards(ui: &Ui, response: &DrawResponse) {
    clear(&ui.cards);
    while let Some(child) = ui.cards_grid.first_child() { ui.cards_grid.remove(&child); }
    clear(&ui.cards_compact);
    if response.groups.is_empty() {
        let empty = gtk::Label::new(Some("本次抽卡没有可用组合：请检查左侧分类选择，或换一个抽卡目的。"));
        empty.add_css_class("empty-state"); empty.set_wrap(true);
        ui.cards.append(&empty);
        return;
    }
    for (index, group) in response.groups.iter().enumerate() {
        ui.cards.append(&render_group_card(ui, group, false));
        let grid_card = render_group_card(ui, group, true);
        ui.cards_grid.attach(&grid_card, (index % 2) as i32, (index / 2) as i32, 1, 1);
        ui.cards_compact.append(&render_compact_row(ui, group));
    }
}
/// 布局切换：card_area 只挂当前可见容器；数据容器保持独立，切换后按需重渲染。
fn apply_card_layout(ui: &Ui) {
    while let Some(child) = ui.card_area.first_child() { ui.card_area.remove(&child); }
    match ui.layout.selected() {
        1 => ui.card_area.append(&ui.cards_grid),
        2 => ui.card_area.append(&ui.cards_compact),
        _ => ui.card_area.append(&ui.cards),
    }
}
/// 组合卡（单列/网格共用）：外层 CSS 卡片 + 内层留白；头部「组合 N」徽章、分类速览与本卡复制按钮；
/// grid=true 时限制宽度以对齐网格列。
fn render_group_card(ui: &Ui, group: &DrawGroup, grid: bool) -> gtk::Box {
    let card = gtk::Box::new(gtk::Orientation::Vertical, 10);
    card.add_css_class("group-card");
    if grid { card.set_size_request(330, -1); }
    let body = gtk::Box::new(gtk::Orientation::Vertical, 12);
    body.set_margin_top(12); body.set_margin_bottom(12);
    body.set_margin_start(14); body.set_margin_end(14);
    let head = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    let badge = gtk::Label::new(Some(&format!("组合 {}", group.index)));
    badge.add_css_class("group-badge"); badge.set_valign(gtk::Align::Center);
    let glance = gtk::Label::new(Some(&group.items.iter()
        .map(|item| format!("{} {}", category_icon(ui, &item.category), category_display(ui, &item.category)))
        .collect::<Vec<_>>().join(" + ")));
    glance.add_css_class("group-glance"); glance.set_hexpand(true);
    glance.set_halign(gtk::Align::End); glance.set_valign(gtk::Align::Center);
    let copy_button = gtk::Button::with_label("⧉");
    copy_button.add_css_class("card-copy"); copy_button.set_valign(gtk::Align::Center);
    copy_button.set_tooltip_text(Some("复制本卡内容（含档案与当前状态）"));
    copy_button.connect_clicked({
        let ui = ui.clone(); let text = group_text(&ui, group);
        move |_| copy_text(&ui, &text, "已复制本卡内容（含档案与当前状态）到剪贴板。")
    });
    head.append(&badge); head.append(&glance); head.append(&copy_button);
    body.append(&head);
    // 素材块：分类徽章 + 素材名 + 摘要 + 标签来源 + 档案，逐项清晰分隔。
    for (position, item) in group.items.iter().enumerate() {
        let block = gtk::Box::new(gtk::Orientation::Vertical, 5);
        if position > 0 {
            block.set_margin_top(4);
            let divider = gtk::Separator::new(gtk::Orientation::Horizontal);
            divider.set_margin_bottom(6);
            block.append(&divider);
        }
        let name_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let cat = gtk::Label::new(Some(&format!("{} {}", category_icon(ui, &item.category), category_display(ui, &item.category))));
        cat.add_css_class("cat-badge"); cat.set_valign(gtk::Align::Center);
        let name = gtk::Label::new(Some(&item.name));
        name.set_halign(gtk::Align::Start); name.set_valign(gtk::Align::Center);
        name.add_css_class("material-name");
        name_row.append(&cat); name_row.append(&name);
        block.append(&name_row);
        let summary = gtk::Label::new(Some(&item.summary));
        summary.set_halign(gtk::Align::Start); summary.set_wrap(true); summary.set_xalign(0.0);
        summary.add_css_class("material-summary");
        block.append(&summary);
        let tags = gtk::Label::new(Some(&format!("标签：{} · 来源：{}", item.tags.join("、"), item.source)));
        tags.set_halign(gtk::Align::Start); tags.add_css_class("material-meta");
        block.append(&tags);
        if let Some(url) = &item.source_url { block.append(&gtk::LinkButton::with_label(url, "查看来源")); }
        append_archives(ui, &block, item);
        body.append(&block);
    }
    card.append(&body);
    card
}
/// 紧凑列表行：一行速览（组合徽章 + 分类组合 + 首个素材名 + 摘要截断），完整信息在 tooltip 与复制文本中。
fn render_compact_row(ui: &Ui, group: &DrawGroup) -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    row.add_css_class("compact-row");
    let badge = gtk::Label::new(Some(&format!("组合 {}", group.index)));
    badge.add_css_class("group-badge"); badge.set_valign(gtk::Align::Center);
    let categories = group.items.iter()
        .map(|item| category_display(ui, &item.category)).collect::<Vec<_>>().join(" + ");
    let lead = group.items.first();
    let lead_name = lead.map(|item| item.name.clone()).unwrap_or_default();
    let title = gtk::Label::new(Some(&format!("{categories} · {lead_name}")));
    title.add_css_class("compact-title"); title.set_hexpand(true);
    title.set_halign(gtk::Align::Start); title.set_valign(gtk::Align::Center);
    title.set_ellipsize(gtk::pango::EllipsizeMode::End);
    let summary = gtk::Label::new(Some(&lead.map(|item| item.summary.clone()).unwrap_or_default()));
    summary.add_css_class("material-meta"); summary.set_width_chars(30);
    summary.set_halign(gtk::Align::Start); summary.set_valign(gtk::Align::Center);
    summary.set_ellipsize(gtk::pango::EllipsizeMode::End);
    let copy_button = gtk::Button::with_label("⧉");
    copy_button.add_css_class("card-copy"); copy_button.set_valign(gtk::Align::Center);
    copy_button.set_tooltip_text(Some("复制本卡内容（含档案与当前状态）"));
    copy_button.connect_clicked({
        let ui = ui.clone(); let text = group_text(&ui, group);
        move |_| copy_text(&ui, &text, "已复制本卡内容（含档案与当前状态）到剪贴板。")
    });
    row.append(&badge); row.append(&title); row.append(&summary); row.append(&copy_button);
    row.set_tooltip_text(Some(&group_text(ui, group)));
    row
}
/// 单个素材的复制文本：基础信息 + 标签来源 + 六档案 + 当前状态；缺失字段显式标注「未提供」。
fn item_text(ui: &Ui, item: &muse_core::Material) -> String {
    let mut text = format!("【{}】{}", category_display(ui, &item.category), item.name);
    text.push_str(&format!("\n  摘要：{}", item.summary));
    if !item.tags.is_empty() { text.push_str(&format!("\n  标签：{}", item.tags.join("、"))); }
    text.push_str(&format!("\n  来源：{}", item.source));
    if let Some(url) = &item.source_url { text.push_str(&format!("（{url}）")); }
    let titles = archive_titles(ui, &item.category);
    let values: [&Option<String>; 6] = [&item.appearance, &item.personality, &item.background, &item.abilities, &item.habits, &item.relations];
    for (title, value) in titles.iter().copied().zip(values) {
        let shown = value.as_deref().map(str::trim).filter(|text| !text.is_empty()).unwrap_or("未提供");
        text.push_str(&format!("\n  {title}：{shown}"));
    }
    let shown = item.current_status.as_deref().map(str::trim).filter(|text| !text.is_empty()).unwrap_or("未提供");
    text.push_str(&format!("\n  {CURRENT_STATUS_TITLE}：{shown}"));
    text
}
fn group_text(ui: &Ui, group: &DrawGroup) -> String {
    let mut text = format!("灵感组合 {}", group.index);
    for item in &group.items { text.push('\n'); text.push_str(&item_text(ui, item)); }
    text
}
/// 复制到剪贴板并给出明确反馈：当前环境无剪贴板或无可复制内容时均为失败反馈。
fn copy_text(ui: &Ui, text: &str, ok_message: &str) {
    if text.trim().is_empty() {
        ui.status.set_text("复制失败：没有可复制的内容。");
        return;
    }
    match gdk::Display::default() {
        Some(display) => { display.clipboard().set_text(text); ui.status.set_text(ok_message); }
        None => ui.status.set_text("复制失败：当前环境没有可用剪贴板。"),
    }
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
            ui.favorite.set_label(if item.favorite { "★ 已收藏" } else { "★ 收藏" });
        }
        None => {
            ui.favorite.set_sensitive(false);
            ui.favorite.set_label("★ 收藏");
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
fn clear(container: &gtk::Box) { while let Some(child) = container.first_child() { container.remove(&child); } }
