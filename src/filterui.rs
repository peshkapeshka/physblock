//! RedstoneRequesterScreen, RedstoneRequesterMenu и RedstoneRequesterConfigurationPacket (Create, MIT).
//! Фильтр отправлений: PackageFilterScreen, AbstractFilterScreen и AddressEditBox (Create, MIT).
//! Экран фильтров Create: порт `AbstractFilterScreen`, `FilterScreen`, `AttributeFilterScreen`,
//! `AbstractSimiContainerScreen`, `IconButton`, `SelectionScrollInput`, `Label` и кликов
//! `AbstractContainerScreen` (Create и Catnip — MIT, см. THIRD_PARTY_NOTICES.md). Текстуры —
//! Create из jar (`create:gui/filters`, `icons`, `widgets`, `player_inventory`).
//!
//! Экран — собственный экран мода (меню без блока Horizon не показывает): он рисует состояние
//! меню, которое присылает сервер (`filters::FilterSync`), и шлёт клики серверу.

use crate::createui::MOD_ID;
use crate::filters::{self, Attr, FilterAct, FilterSync};
use mod_api::text::TextStyle;
use mod_api::{ClientHost, DrawContext, ItemStack, Text};
use std::sync::Mutex;

const LIST_BG: [f32; 4] = [0.0, 0.0, 214.0, 99.0];
const ATTR_BG: [f32; 4] = [0.0, 99.0, 241.0, 85.0];
const PACKAGE_BG: [f32; 4] = [0.0, 0.0, 218.0, 79.0];
const INV_W: f32 = 176.0;
const INV_H: f32 = 108.0;

/// Иконки `AllIcons` (x, y в `icons.png`).
const I_ADD: [f32; 2] = [0.0, 0.0];
const I_TRASH: [f32; 2] = [16.0, 0.0];
const I_BLACKLIST: [f32; 2] = [112.0, 0.0];
const I_WHITELIST: [f32; 2] = [128.0, 0.0];
const I_WHITELIST_OR: [f32; 2] = [144.0, 0.0];
const I_WHITELIST_AND: [f32; 2] = [160.0, 0.0];
const I_WHITELIST_NOT: [f32; 2] = [176.0, 0.0];
const I_RESPECT_NBT: [f32; 2] = [192.0, 0.0];
const I_IGNORE_NBT: [f32; 2] = [208.0, 0.0];
const I_CONFIRM: [f32; 2] = [0.0, 16.0];
const I_ADD_INVERTED: [f32; 2] = [112.0, 64.0];

/// `AbstractSimiWidget.HEADER_RGB`.
const HEADER_RGB: &str = "#5391E1";

#[derive(Clone, Default)]
struct View {
    amounts: Vec<i32>,
    kind: u8,
    selected_slot: usize,
    holder: Option<ItemStack>,
    inv: Vec<Option<ItemStack>>,
    carried: Option<ItemStack>,
    ghosts: Vec<Option<ItemStack>>,
    blacklist: bool,
    respect: bool,
    mode: i32,
    attrs: Vec<(Attr, bool)>,
    options: Vec<Attr>,
}

#[derive(Default)]
struct Ui {
    address: crate::address::Address,
    incoming: Option<FilterSync>,
    view: Option<View>,
    /// Байты образца (слот 0 фильтра атрибутов): смена — `referenceItemChanged`.
    reference: Vec<u8>,
    /// `attributeSelector.getState()`.
    state: usize,
    sound_played: bool,
    /// Перетаскивание (`isQuickCrafting`): кнопка и слоты.
    quick: Option<(i32, Vec<i32>)>,
    last_click: Option<(i32, u64, i32)>,
    doubleclick: bool,
    down: [bool; 3],
    mouse: [f32; 2],
    size: [f32; 2],
    outbox: Vec<FilterAct>,
    /// Клавиша инвентаря: закрыть экран в тике.
    close: bool,
}

static UI: Mutex<Option<Ui>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut Ui) -> R) -> R {
    let mut g = UI.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Ui::default))
}

pub fn clear() {
    *UI.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

pub fn on_sync(msg: FilterSync) {
    with(|u| u.incoming = Some(msg));
}

fn act(kind: u8, slot: i32, button: i32, value: i32) -> FilterAct {
    FilterAct { kind, slot, button, value, slots: Vec::new(), address: String::new(), item: Vec::new() }
}

fn send(a: FilterAct) {
    with(|u| u.outbox.push(a));
}

fn active() -> bool {
    with(|u| u.view.is_some())
}

/// Наш экран фильтра открыт.
fn ours(host: &dyn ClientHost) -> bool {
    host.mod_screen() == Some(MOD_ID) && active()
}

fn tr(host: &dyn ClientHost, key: &str) -> String {
    host.translate(key).unwrap_or_else(|| key.to_owned())
}

fn shift(host: &dyn ClientHost) -> bool {
    host.is_key_down("key.keyboard.left.shift") || host.is_key_down("key.keyboard.right.shift")
}

fn ui_sound(host: &dyn ClientHost, id: &str, pitch: f32) {
    let s = mod_api::SoundPlay::ui(id).with_volume(0.25).with_pitch(pitch);
    let _ = host.play_local_sound(&s, 0);
}

/// Тик клиента: принять состояние, открыть или закрыть экран, отправить действия.
pub fn tick(host: &mut dyn ClientHost) {
    let incoming = with(|u| {
        u.sound_played = false;
        u.incoming.take()
    });
    if let Some(msg) = incoming {
        if msg.open == 0 {
            let was = with(|u| u.view.take().is_some());
            if was && host.mod_screen() == Some(MOD_ID) {
                host.mod_screen_close(MOD_ID);
            }
        } else {
            let view = View {
                kind: msg.open,
                amounts: msg.amounts.clone(),
                selected_slot: msg.selected_slot.max(0) as usize,
                holder: filters::decode(&*host, &msg.holder),
                inv: msg.inv.iter().map(|b| filters::decode(&*host, b)).collect(),
                carried: filters::decode(&*host, &msg.carried),
                ghosts: msg.ghosts.iter().map(|b| filters::decode(&*host, b)).collect(),
                blacklist: msg.blacklist,
                respect: msg.respect,
                mode: msg.mode,
                attrs: msg.attrs.iter().cloned().zip(msg.inverted.iter().copied()).collect(),
                options: msg.options.clone(),
            };
            let reference = msg.ghosts.first().cloned().unwrap_or_default();
            let was_open = with(|u| u.view.is_some());
            if !was_open && !host.mod_screen_open(MOD_ID) {
                send(act(filters::ACT_CLOSE, 0, 0, 0));
            } else {
                with(|u| {
                    if !was_open {
                        if view.kind == TYPEWRITER {
                            typewriter::open(&*host, &msg.address);
                        }
                        if view.kind == 4 {
                            u.address = crate::address::Address::suggesting(&msg.address, false, None);
                        }
                        if view.kind == 3 {
                            u.address = crate::address::Address::suggesting(&view.holder.as_ref().map(crate::package::address).unwrap_or_default(), false, None);
                            u.address.focused = true;
                        }
                        u.quick = None;
                        u.last_click = None;
                        u.state = 0;
                        u.reference = reference.clone();
                    }
                    if u.reference != reference {
                        // `referenceItemChanged`: выбор — с начала.
                        u.reference = reference;
                        u.state = 0;
                    }
                    u.state = u.state.min(view.options.len().saturating_sub(1));
                    u.view = Some(view);
                });
            }
        }
    }
    if with(|u| std::mem::take(&mut u.close)) && ours(&*host) {
        host.mod_screen_close(MOD_ID);
        screen_closing(&*host);
    }
    let out = with(|u| std::mem::take(&mut u.outbox));
    if let Some(tok) = filters::TO_SERVER.get() {
        for a in &out {
            let _ = tok.send(host, a);
        }
    }
}

/// Экран закрылся (Escape): закрыть меню на сервере.
pub fn screen_closing(host: &dyn ClientHost) {
    let was = with(|u| u.view.take());
    if let Some(v) = was {
        if v.kind == TYPEWRITER {
            let ghosts = [slot_item(&v, 36), slot_item(&v, 37)];
            send(FilterAct { item: typewriter::close(host, ghosts), ..act(filters::ACT_KEYS, 0, 0, 0) });
        }
        send(act(filters::ACT_CLOSE, 0, 0, 0));
    }
}

// ───────────────────────── раскладка ─────────────────────────

/// Window kind 7 is the linked typewriter's, drawn by its own module.
use crate::simulated::typewriter_ui as typewriter;
const TYPEWRITER: u8 = 7;
/// `BindFrequencyScreen` with two rows.
const FREQUENCIES: u8 = 8;

struct Layout {
    left: f32,
    top: f32,
    bg: [f32; 4],
    img_w: f32,
    off_x: f32,
}

fn layout(kind: u8, size: [f32; 2]) -> Layout {
    // `FactoryPanelSetItemScreen`: окно 184×(88 + инвентарь).
    if kind == 5 {
        return Layout { left: ((size[0] - 184.0) / 2.0).floor(), top: ((size[1] - 88.0 - INV_H) / 2.0).floor(), bg: [16.0, 160.0, 184.0, 88.0], img_w: 184.0, off_x: 0.0 };
    }
    if kind == TYPEWRITER {
        let [w, h] = typewriter::SIZE;
        return Layout { left: ((size[0] - w) / 2.0).floor(), top: ((size[1] - h) / 2.0).floor(), bg: [0.0, 0.0, w, h], img_w: w, off_x: 0.0 };
    }
    if kind == FREQUENCIES {
        return Layout { left: ((size[0] - 214.0) / 2.0).floor(), top: ((size[1] - 208.0) / 2.0).floor(), bg: [0.0, 0.0, 214.0, 95.0], img_w: 214.0, off_x: 0.0 };
    }
    // `LinkedControllerScreen`: окно 179×(109 + 4 + инвентарь), сдвиг (1, 0).
    if kind == 6 {
        let img_h = 109.0 + 4.0 + INV_H;
        return Layout { left: ((size[0].floor() - 179.0) / 2.0).floor() + 1.0, top: ((size[1].floor() - img_h) / 2.0).floor(), bg: [0.0, 0.0, 179.0, 109.0], img_w: 179.0, off_x: 1.0 };
    }
    if kind == 4 {
        return Layout {left: ((size[0]-232.0)/2.0).floor(),top:((size[1]-228.0)/2.0).floor(),bg:[16.0,16.0,232.0,120.0],img_w:232.0,off_x:0.0};
    }
    let (bg, off) = if kind == 1 { (LIST_BG, [-11.0, 5.0]) } else { (if kind == 3 { PACKAGE_BG } else { ATTR_BG }, [-11.0, 7.0]) };
    let img_w = bg[2].max(INV_W);
    let img_h = bg[3] + 4.0 + INV_H;
    let left = ((size[0].floor() - img_w) / 2.0).floor() + off[0];
    let top = ((size[1].floor() - img_h) / 2.0).floor() + off[1];
    Layout { left, top, bg, img_w, off_x: off[0] }
}

/// Слоты меню: (номер, x, y) от левого верхнего угла окна.
fn slots(kind: u8) -> Vec<(i32, f32, f32)> {
    if kind == TYPEWRITER && !typewriter::editing() {
        return Vec::new();
    }
    let (ix, iy) = if kind == TYPEWRITER { (38.0, 59.0) } else if kind == FREQUENCIES { (27.0, 118.0) } else if kind == 6 { (8.0, 131.0) } else if kind == 5 { (13.0, 112.0) } else if kind == 4 { (5.0,142.0) } else if kind == 1 { (38.0, 121.0) } else if kind == 3 { (40.0, 101.0) } else { (51.0, 107.0) };
    let mut out = Vec::new();
    for row in 0..3 {
        for col in 0..9 {
            out.push((col + row * 9, ix + col as f32 * 18.0, iy + row as f32 * 18.0));
        }
    }
    for col in 0..9 {
        out.push((27 + col, ix + col as f32 * 18.0, iy + 58.0));
    }
    if kind == 4 {
        for i in 0..9 { out.push((36+i,27.0+20.0*i as f32,28.0)); }
    }
    if kind == 5 {
        out.push((36, 74.0, 28.0));
    }
    if kind == FREQUENCIES {
        out.extend([(36, 94.0, 32.0), (37, 112.0, 32.0), (38, 94.0, 61.0), (39, 112.0, 61.0)]);
    }
    if kind == TYPEWRITER {
        out.extend([(36, 105.0, 1.0), (37, 123.0, 1.0)]);
    }
    if kind == 6 {
        // `LinkedControllerMenu.addSlots`: шесть столбцов по два слота.
        let mut x = 12.0;
        let mut slot = 36;
        for column in 0..6 {
            for row in 0..2 {
                out.push((slot, x, 34.0 + row as f32 * 18.0));
                slot += 1;
            }
            x += 24.0;
            if column == 3 {
                x += 11.0;
            }
        }
    }
    if kind == 1 {
        for row in 0..2 {
            for col in 0..9 {
                out.push((36 + col + row * 9, 23.0 + col as f32 * 18.0, 25.0 + row as f32 * 18.0));
            }
        }
    } else if kind == 2 {
        out.push((36, 16.0, 27.0));
        out.push((37, 16.0, 62.0));
    }
    out
}

/// Стак в слоте меню.
fn slot_item(v: &View, slot: i32) -> Option<ItemStack> {
    match slot {
        0..27 => v.inv.get(slot as usize + 9).cloned().flatten(),
        27..36 => v.inv.get(slot as usize - 27).cloned().flatten(),
        _ => v.ghosts.get((slot - 36) as usize).cloned().flatten(),
    }
}

fn hovered_slot(v: &View, l: &Layout, m: [f32; 2]) -> Option<(i32, f32, f32)> {
    slots(v.kind).into_iter().find(|(_, x, y)| {
        let (x, y) = (l.left + x, l.top + y);
        m[0] >= x - 1.0 && m[0] < x + 17.0 && m[1] >= y - 1.0 && m[1] < y + 17.0
    })
}

#[derive(Clone, Copy, PartialEq)]
enum Btn {
    Partial, Full,
    Blacklist,
    Whitelist,
    RespectNbt,
    IgnoreNbt,
    WhitelistDis,
    WhitelistCon,
    AttrBlacklist,
    Add,
    AddInverted,
    Reset,
    Confirm,
}

struct Button {
    b: Btn,
    x: f32,
    y: f32,
    icon: [f32; 2],
    active: bool,
    green: bool,
}

/// Выбранный атрибут уже в списке (`add.active = false`).
fn add_active(v: &View, state: usize) -> bool {
    match v.options.get(state) {
        Some(o) => !v.attrs.iter().any(|(a, _)| a == o),
        None => false,
    }
}

fn buttons(v: &View, state: usize) -> Vec<Button> {
    let bg = if v.kind == 6 { [0.0, 0.0, 179.0, 109.0] } else if v.kind == 1 { LIST_BG } else if v.kind == 3 { PACKAGE_BG } else { ATTR_BG };
    let b = |b, x, y, icon, green| Button { b, x, y, icon, active: true, green };
    if v.kind == TYPEWRITER {
        return Vec::new();
    }
    if v.kind == 6 {
        return vec![b(Btn::Reset, bg[2] - 62.0, bg[3] - 24.0, I_TRASH, false), b(Btn::Confirm, bg[2] - 33.0, bg[3] - 24.0, I_CONFIRM, false)];
    }
    if v.kind == FREQUENCIES {
        return vec![b(Btn::Confirm, 157.0, 60.0, I_CONFIRM, false), b(Btn::Reset, 179.0, 60.0, I_TRASH, false)];
    }
    if v.kind == 5 {
        return vec![b(Btn::Confirm, 184.0 - 40.0, 88.0 - 25.0, I_CONFIRM, false)];
    }
    if v.kind == 4 {
        return vec![
            b(Btn::Partial,12.,95.,[32.,192.],v.blacklist),
            b(Btn::Full,30.,95.,[48.,192.],!v.blacklist),
            b(Btn::Confirm,202.,95.,I_CONFIRM,false),
        ];
    }
    let mut out = if v.kind == 3 { Vec::new() } else if v.kind == 1 {
        vec![
            b(Btn::Blacklist, 18.0, 75.0, I_BLACKLIST, v.blacklist),
            b(Btn::Whitelist, 36.0, 75.0, I_WHITELIST, !v.blacklist),
            b(Btn::RespectNbt, 60.0, 75.0, I_RESPECT_NBT, v.respect),
            b(Btn::IgnoreNbt, 78.0, 75.0, I_IGNORE_NBT, !v.respect),
        ]
    } else {
        let has_ref = v.ghosts.first().is_some_and(|g| g.is_some());
        let add = has_ref && add_active(v, state);
        vec![
            b(Btn::AttrBlacklist, 74.0, 61.0, I_WHITELIST_NOT, v.mode == filters::BLACKLIST),
            b(Btn::WhitelistCon, 56.0, 61.0, I_WHITELIST_AND, v.mode == filters::WHITELIST_CONJ),
            b(Btn::WhitelistDis, 38.0, 61.0, I_WHITELIST_OR, v.mode == filters::WHITELIST_DISJ),
            Button { active: add, ..b(Btn::Add, 182.0, 26.0, I_ADD, false) },
            Button { active: add, ..b(Btn::AddInverted, 200.0, 26.0, I_ADD_INVERTED, false) },
        ]
    };
    out.insert(0, b(Btn::Reset, bg[2] - 62.0, bg[3] - 24.0, I_TRASH, false));
    out.insert(1, b(Btn::Confirm, bg[2] - 33.0, bg[3] - 24.0, I_CONFIRM, false));
    out
}

fn over(l: &Layout, x: f32, y: f32, w: f32, h: f32, m: [f32; 2]) -> bool {
    let (x, y) = (l.left + x, l.top + y);
    m[0] >= x && m[1] >= y && m[0] < x + w && m[1] < y + h
}

/// Название и описание кнопки (`setToolTip`, `getTooltipDescriptions`); описание — только у
/// кнопок режима.
fn button_text(b: Btn) -> (&'static str, Option<&'static str>) {
    match b {
        Btn::Partial => ("create.gui.redstone_requester.allow_partial",None),
        Btn::Full => ("create.gui.redstone_requester.dont_allow_partial",None),
        Btn::Blacklist => ("create.gui.filter.deny_list", Some("create.gui.filter.deny_list.description")),
        Btn::Whitelist => ("create.gui.filter.allow_list", Some("create.gui.filter.allow_list.description")),
        Btn::RespectNbt => ("create.gui.filter.respect_data", Some("create.gui.filter.respect_data.description")),
        Btn::IgnoreNbt => ("create.gui.filter.ignore_data", Some("create.gui.filter.ignore_data.description")),
        Btn::WhitelistDis => ("create.gui.attribute_filter.allow_list_disjunctive", Some("create.gui.attribute_filter.allow_list_disjunctive.description")),
        Btn::WhitelistCon => ("create.gui.attribute_filter.allow_list_conjunctive", Some("create.gui.attribute_filter.allow_list_conjunctive.description")),
        Btn::AttrBlacklist => ("create.gui.attribute_filter.deny_list", Some("create.gui.attribute_filter.deny_list.description")),
        Btn::Add => ("create.gui.attribute_filter.add_attribute", None),
        Btn::AddInverted => ("create.gui.attribute_filter.add_inverted_attribute", None),
        Btn::Reset | Btn::Confirm => ("", None),
    }
}

// ───────────────────────── текст ─────────────────────────

fn styled(s: impl Into<String>, color: Option<&str>, italic: bool) -> Text {
    let mut st = TextStyle::default();
    st.color = color.map(str::to_owned);
    if italic {
        st.italic = Some(true);
    }
    Text::literal(s).with_style(st)
}

/// `FontHelper.cutTextComponent`: перенос по словам на 200 пикселей.
fn cut(draw: &dyn DrawContext, s: &str) -> Vec<String> {
    let mut lines = Vec::new();
    let mut cur = String::new();
    let mut width = 0.0;
    for word in s.split_inclusive(' ') {
        let w = draw.text_width(&word.replace('_', ""));
        if width + w > 200.0 {
            if width > 0.0 {
                lines.push(std::mem::take(&mut cur));
                width = 0.0;
            } else {
                lines.push(word.to_owned());
                continue;
            }
        }
        cur.push_str(word);
        width += w;
    }
    if width > 0.0 {
        lines.push(cur);
    }
    lines.into_iter().map(|l| l.replace('_', "")).collect()
}

/// `Label.setTextAndTrim(text, trimFront = true, max)`.
fn trim_front(draw: &dyn DrawContext, s: &str, max: f32) -> String {
    if draw.text_width(s) <= max {
        return s.to_owned();
    }
    let dots = draw.text_width("...");
    let chars: Vec<char> = s.chars().collect();
    for i in 0..chars.len() {
        let sub: String = chars[i..].iter().collect();
        if draw.text_width(&sub) + dots <= max {
            return format!("...{sub}");
        }
    }
    s.to_owned()
}

pub(crate) fn item_tooltip(host: &dyn ClientHost, s: &ItemStack) -> Vec<Text> {
    let creative = host.local_player().and_then(|p| p.is_creative(host)).unwrap_or(false);
    let lines = mod_api::ItemResource::of(s).tooltip(host, false, creative).unwrap_or_default();
    let out: Vec<Text> = lines
        .into_iter()
        .filter_map(|e| match e {
            mod_api::TooltipElement::Text(t, _) => Some(t),
            _ => None,
        })
        .collect();
    if out.is_empty() { vec![Text::literal(host.hover_name(s))] } else { out }
}

/// Строки выбранных атрибутов (`selectedAttributes`).
fn selected_lines(host: &dyn ClientHost, v: &View) -> Vec<Text> {
    let head = if v.attrs.is_empty() { "create.gui.attribute_filter.no_selected_attributes" } else { "create.gui.attribute_filter.selected_attributes" };
    let mut out = vec![styled(tr(host, head), Some("yellow"), false)];
    for (a, inv) in &v.attrs {
        out.push(styled(format!("- {}", filters::format_attr(host, a, *inv)), Some("gray"), false));
    }
    out
}

/// Подсказка выбора атрибута (`SelectionScrollInput.updateTooltip`).
fn selector_lines(host: &dyn ClientHost, v: &View, state: usize) -> Vec<Text> {
    let Some(reference) = v.ghosts.first().cloned().flatten() else { return Vec::new() };
    let max_n = v.options.len() as i32;
    let state = state as i32;
    let mut out = vec![styled(format!("{}...", host.hover_name(&reference)), Some(HEADER_RGB), false)];
    let mut lo = (max_n - 16).min(state - 7);
    let mut hi = 16.max(state + 8);
    lo = lo.max(0);
    hi = hi.min(max_n);
    if lo == 1 {
        lo -= 1;
    }
    if lo > 0 {
        out.push(styled("> ...", Some("gray"), false));
    }
    if max_n - 1 == hi {
        hi += 1;
    }
    for i in lo..hi {
        let name = filters::format_attr(host, &v.options[i as usize], false);
        if i == state {
            out.push(styled(format!("-> {name}"), Some("white"), false));
        } else {
            out.push(styled(format!("> {name}"), Some("gray"), false));
        }
    }
    if hi < max_n {
        out.push(styled("> ...", Some("gray"), false));
    }
    out.push(styled(tr(host, "create.gui.scrollInput.scrollToSelect"), Some("dark_gray"), true));
    out
}

// ───────────────────────── рисование ─────────────────────────

fn count_text(s: &ItemStack) -> Option<String> {
    (s.count() != 1).then(|| s.count().to_string())
}

pub(crate) fn draw_stack(draw: &mut dyn DrawContext, s: &ItemStack, at: [f32; 2]) {
    match count_text(s) {
        Some(t) => draw.gui_draw_item_with(s, at, Some(&t)),
        None => {
            draw.item_stack(s, at, 16.0);
        }
    }
}

fn name_tag(host: &dyn ClientHost) -> Option<ItemStack> {
    let key = host.item_key(&mod_api::Identifier::parse("minecraft:name_tag").ok()?)?;
    let mut s = ItemStack::new(key, 1)?;
    let mut name = mod_api::Compound::new();
    name.insert("text".into(), mod_api::Tag::String("Selected Tags".into()));
    name.insert("color".into(), mod_api::Tag::String("blue".into()));
    name.insert("italic".into(), mod_api::Tag::Byte(0));
    let mut patch = mod_api::Compound::new();
    patch.insert("minecraft:custom_name".into(), mod_api::Tag::Compound(name));
    let _ = s.apply_components(&patch);
    Some(s)
}

pub fn screen_render(host: &dyn ClientHost, draw: &mut dyn DrawContext, mouse: [f32; 2]) {
    if !ours(host) {
        return;
    }
    let Some((v, state, quick)) = with(|u| {
        u.mouse = mouse;
        u.size = draw.size();
        u.view.clone().map(|v| (v, u.state, u.quick.clone()))
    }) else {
        return;
    };
    let size = draw.size();
    let l = layout(v.kind, size);
    let m = mouse;
    let down0 = with(|u| u.down[0]);

    // Фон (`extractTransparentBackground`).
    draw.fill_gradient([0.0, 0.0, size[0], size[1]], 0xC0_101010, 0xD0_101010);

    if v.kind == TYPEWRITER {
        typewriter::draw(host, draw, [l.left, l.top], m);
    }
    // renderBg: инвентарь, окно, заголовок, большой фильтр.
    let inv_x = if v.kind == TYPEWRITER { l.left + 30.0 } else if v.kind == FREQUENCIES { l.left + 19.0 } else if v.kind == 5 { l.left + 5.0 } else if v.kind == 4 {l.left-3.0} else { l.left - l.off_x + ((l.img_w - INV_W) / 2.0).floor() };
    let inv_y = if v.kind == TYPEWRITER { l.top + 41.0 } else if v.kind == FREQUENCIES { l.top + 100.0 } else if v.kind == 5 { l.top + 94.0 } else { l.top + l.bg[3] + 4.0 };
    if v.kind != TYPEWRITER || typewriter::editing() {
        draw.sprite("create:gui/player_inventory", [0.0, 0.0, INV_W, INV_H], [inv_x, inv_y, INV_W, INV_H], None);
        draw.text(&tr(host, "container.inventory"), [inv_x + 8.0, inv_y + 6.0], 0xFF_404040, false);
    }
    if v.kind == TYPEWRITER {
    } else if v.kind == FREQUENCIES {
        draw.sprite("loconautics:gui/frequency/frequency_bind", l.bg, [l.left, l.top, 214.0, 95.0], None);
        for (row, key) in crate::addons::loconautics::transmission::ROWS.iter().enumerate() {
            let label = tr(host, &format!("gui.loconautics.bind_frequency.{key}"));
            let x = l.left + 54.0 - (draw.text_width(&label) / 2.0).floor();
            draw.text(&label, [x, l.top + 36.0 + 29.0 * row as f32], 0xFF_FFFFFF, true);
        }
    } else if v.kind == 5 {
        draw.sprite("create:gui/requester", l.bg, [l.left - 5.0, l.top, 184.0, 88.0], None);
        let title = tr(host, "create.gui.factory_panel.place_item_to_monitor");
        draw.text(&title, [l.left + 92.0 - (draw.text_width(&title) / 2.0).floor() - 5.0, l.top + 4.0], 0xff3d3c48, false);
        if let Some(h) = &v.holder {
            draw.item_stack(h, [l.left + 180.0, l.top + 48.0], 48.0);
        }
    } else if v.kind == 6 {
        draw.sprite("create:gui/curiosities_2", l.bg, [l.left, l.top, 179.0, 109.0], None);
        let title = tr(host, "item.create.linked_controller");
        draw.text(&title, [l.left + 15.0, l.top + 4.0], 0xFF_592424, false);
        if let Some(h) = &v.holder {
            draw.item_stack(h, [l.left + 179.0 - 4.0, l.top + 109.0 - 56.0], 80.0);
        }
    } else if v.kind == 4 {
        draw.sprite("create:gui/requester",l.bg,[l.left+3.0,l.top,232.0,120.0],None);
        let title=tr(host,"block.create.redstone_requester");
        draw.text(&title,[l.left+117.0-(draw.text_width(&title)/2.0).floor(),l.top+4.0],0xff3d3c48,false);
        if let Some(h)=&v.holder { draw.item_stack(h,[l.left+245.0,l.top+80.0],48.0); }
        with(|u|u.address.draw(draw,[l.left+55.0,l.top+68.0],110.0,0xff555555,false));
    } else {
    draw.sprite(if v.kind == 3 { "create:gui/filters_2" } else { "create:gui/filters" }, l.bg, [l.left, l.top, l.bg[2], l.bg[3]], None);
    if v.kind == 3 {
        if let Some(k) = mod_api::Identifier::parse("create:cardboard_package_12x12").ok().and_then(|id| host.item_key(&id)) {
            draw.item(k, [l.left+16.0, l.top+23.0], 16.0);
        }
        with(|u| u.address.draw(draw, [l.left+44.0, l.top+28.0], 129.0,0xffffffff,true));
    }
    let title_key = if v.kind == 1 { "item.create.filter" } else if v.kind == 3 { "item.create.package_filter" } else { "item.create.attribute_filter" };
    let title = tr(host, title_key);
    let tw = draw.text_width(&title);
    let title_color = if v.kind == 3 { 0xFF_3D3C48 } else if v.kind == 1 { 0xFF_303030 } else { 0xFF_592424 };
    draw.text(&title, [l.left + ((l.bg[2] - 8.0) / 2.0).floor() - (tw / 2.0).floor(), l.top + 4.0], title_color, false);
    if let Some(h) = &v.holder {
        draw.item_stack(h, [l.left + l.bg[2] + 8.0, l.top + l.bg[3] - 52.0], 64.0);
    }

    }
    // Виджеты.
    let btns = buttons(&v, state);
    for b in &btns {
        let (x, y) = (l.left + b.x, l.top + b.y);
        let hov = m[0] >= x && m[1] >= y && m[0] < x + 18.0 && m[1] < y + 18.0;
        let src = if !b.active {
            90.0
        } else if hov && down0 {
            36.0
        } else if hov {
            18.0
        } else if b.green {
            72.0
        } else {
            0.0
        };
        draw.sprite("create:gui/widgets", [src, 0.0, 18.0, 18.0], [x, y, 18.0, 18.0], None);
        draw.sprite("create:gui/icons", [b.icon[0], b.icon[1], 16.0, 16.0], [x + 1.0, y + 1.0, 16.0, 16.0], None);
    }
    let has_ref = v.kind == 2 && v.ghosts.first().is_some_and(|g| g.is_some());
    if v.kind == 2 {
        // Подпись выбора атрибута (`Label`, 0xF3EBDE с тенью).
        let label = if has_ref {
            v.options.get(state).map(|o| trim_front(draw, &filters::format_attr(host, o, false), 112.0)).unwrap_or_default()
        } else {
            String::new()
        };
        if has_ref {
            draw.text(&label, [l.left + 43.0, l.top + 31.0], 0xFF_F3EBDE, true);
        } else {
            let t = styled(tr(host, "create.gui.attribute_filter.add_reference_item"), None, true);
            let _ = draw.gui_paint(&[mod_api::GuiDraw::Text { text: t, x: (l.left + 43.0) as i32, y: (l.top + 31.0) as i32, color: 0xFF_F3EBDE, shadow: true }]);
        }
    }

    // Слоты.
    let hovered = hovered_slot(&v, &l, m);
    for (slot, x, y) in slots(v.kind) {
        let at = [l.left + x, l.top + y];
        if v.kind == 2 && slot == 37 {
            // `renderForeground`: бирка с числом выбранных атрибутов.
            if let Some(tag) = name_tag(host) {
                draw.gui_draw_item_with(&tag, at, Some(&v.attrs.len().to_string()));
            }
            continue;
        }
        // Слот, по которому идёт раскладка, показывает будущий стак.
        let mut item = slot_item(&v, slot);
        if let (Some((ty, qs)), Some(c)) = (&quick, &v.carried)
            && qs.len() > 1
            && qs.contains(&slot)
        {
            let have = item.as_ref().map_or(0, |s| s.count());
            let place = match ty {
                0 => c.count() / qs.len() as u32,
                1 => 1,
                _ => 64,
            };
            let mut s = c.clone();
            if s.set_count((have + place).max(1)).is_ok() {
                item = Some(s);
            }
        }
        if let Some(s) = &item {
            if v.kind==4 && slot>=36 {
                draw.gui_draw_item_with(s,at,Some(&v.amounts[(slot-36) as usize].to_string()));
            } else { draw_stack(draw, s, at); }
        }
        if hovered.is_some_and(|h| h.0 == slot) {
            draw.fill([at[0], at[1], 16.0, 16.0], 0x80_FFFFFF);
        }
    }

    // Предмет на курсоре.
    if let Some(c) = &v.carried {
        // `quickCraftingRemainder`: остаток после раскладки, ноль — жёлтым.
        let left = match &quick {
            Some((ty, qs)) if qs.len() > 1 => {
                let used = match ty {
                    0 => c.count() / qs.len() as u32 * qs.len() as u32,
                    1 => qs.len() as u32,
                    _ => 0,
                };
                c.count().saturating_sub(used)
            }
            _ => c.count(),
        };
        let mut shown = c.clone();
        if left == 0 {
            let _ = shown.set_count(1);
            draw.gui_draw_item_with(&shown, [m[0] - 8.0, m[1] - 8.0], Some("\u{a7}e0"));
        } else {
            let _ = shown.set_count(left);
            draw_stack(draw, &shown, [m[0] - 8.0, m[1] - 8.0]);
        }
    }

    if matches!(v.kind, 3 | 4) { with(|u| u.address.draw_popup(host, draw, m)); }
    if v.kind==4 && over(&l,55.,68.,110.,10.,m) && !with(|u|u.address.focused) {
        let addr=with(|u|u.address.value.clone());
        let lines=if addr.trim().is_empty(){
            vec![styled(tr(host,"create.gui.redstone_requester.requester_address"),Some(HEADER_RGB),false),styled(tr(host,"create.gui.redstone_requester.requester_address_tip"),Some("gray"),false),
                styled(tr(host,"create.gui.redstone_requester.requester_address_tip_1"),Some("gray"),false),styled(tr(host,"create.gui.schedule.lmb_edit"),Some("dark_gray"),true)]
        }else{vec![styled(tr(host,"create.gui.redstone_requester.requester_address_given"),Some(HEADER_RGB),false),styled(format!("'{addr}'"),Some("gray"),false)]};
        let _=draw.gui_tooltip(&lines,m);
    }
    // Подсказки: слот, потом виджеты (`renderForeground`).
    if v.carried.is_none()
        && let Some((slot, _, _)) = hovered
    {
        if v.kind == 2 && slot == 37 {
            let _ = draw.gui_tooltip(&selected_lines(host, &v), m);
        } else if v.kind == 6 && slot >= 36 {
            // `LinkedControllerScreen.addToTooltip`: клавиша и номер частоты.
            let i = (slot - 36) as usize;
            let mut lines = slot_item(&v, slot).map(|s| item_tooltip(host, &s)).unwrap_or_default();
            let key = host.text_string(&Text::new(mod_api::text::TextContent::Keybind(crate::controller::CONTROLS[i / 2].into()))).unwrap_or_default();
            lines.push(styled(tr(host, &format!("create.linked_controller.frequency_slot_{}", i % 2 + 1)).replace("%1$s", &key), Some("gold"), false));
            let _ = draw.gui_tooltip(&lines, m);
        } else if let Some(s) = slot_item(&v, slot) {
            if v.kind==4 && slot>=36 {
                let name=format!("{} x{}",host.hover_name(&s),v.amounts[(slot-36) as usize]);
                let _=draw.gui_tooltip(&[
                    styled(tr(host,"create.gui.factory_panel.send_item").replace("%1$s",&name),Some(HEADER_RGB),false),
                    styled(tr(host,"create.gui.factory_panel.scroll_to_change_amount"),Some("dark_gray"),true),
                    styled(tr(host,"create.gui.scrollInput.shiftScrollsFaster"),Some("dark_gray"),true)],m);
            } else { let _ = draw.gui_tooltip(&item_tooltip(host, &s), m); }
        }
    }
    for b in &btns {
        if !over(&l, b.x, b.y, 18.0, 18.0, m) {
            continue;
        }
        let (name, desc) = button_text(b.b);
        if name.is_empty() {
            continue;
        }
        let mut lines = vec![Text::literal(tr(host, name))];
        if let Some(desc) = desc {
            let key = Text::translate("create.tooltip.keyShift", Vec::new()).with_style({
                let mut s = TextStyle::default();
                s.color = Some("gray".into());
                s
            });
            let hold = Text::translate("create.tooltip.holdForDescription", vec![key]).with_style({
                let mut s = TextStyle::default();
                s.color = Some("dark_gray".into());
                s
            });
            lines.push(hold);
            if shift(host) {
                for line in cut(draw, &tr(host, desc)) {
                    lines.push(styled(line, Some("gray"), false));
                }
            }
        }
        let _ = draw.gui_tooltip(&lines, m);
    }
    if has_ref && over(&l, 39.0, 26.0, 137.0, 18.0, m) {
        let _ = draw.gui_tooltip(&selector_lines(host, &v, state), m);
    }
}

// ───────────────────────── ввод ─────────────────────────

fn outside(l: &Layout, kind: u8, m: [f32; 2]) -> bool {
    let bg = l.bg;
    let _ = kind;
    let img_h = bg[3] + 4.0 + INV_H;
    m[0] < l.left || m[1] < l.top || m[0] >= l.left + l.img_w || m[1] >= l.top + img_h
}

fn press_button(host: &dyn ClientHost, v: &View, b: &Button, state: usize) {
    use filters::*;
    ui_sound(host, "minecraft:ui.button.click", 1.0);
    let opt = |o| send(act(ACT_OPTION, 0, 0, o));
    match b.b {
        Btn::Partial | Btn::Full => send(act(ACT_REQUESTER,-1,0,(b.b==Btn::Partial) as i32)),
        Btn::Blacklist => opt(OPT_BLACKLIST),
        Btn::Whitelist => opt(OPT_WHITELIST),
        Btn::RespectNbt => opt(OPT_RESPECT_DATA),
        Btn::IgnoreNbt => opt(OPT_IGNORE_DATA),
        Btn::WhitelistDis => opt(OPT_WHITELIST),
        Btn::WhitelistCon => opt(OPT_WHITELIST2),
        Btn::AttrBlacklist => opt(OPT_BLACKLIST),
        Btn::Add | Btn::AddInverted => {
            if state < v.options.len() {
                send(act(ACT_ADD, state as i32, (b.b == Btn::AddInverted) as i32, 0));
            }
        }
        Btn::Reset => send(act(ACT_CLEAR, 0, 0, 0)),
        Btn::Confirm => send(act(ACT_CLOSE, 0, 0, 0)),
    }
    // Как меню на клиенте: сразу показать выбор.
    with(|u| {
        let Some(v) = u.view.as_mut() else { return };
        match b.b {
            Btn::Partial | Btn::Full => v.blacklist=b.b==Btn::Partial,
            Btn::Blacklist => v.blacklist = true,
            Btn::Whitelist => v.blacklist = false,
            Btn::RespectNbt => v.respect = true,
            Btn::IgnoreNbt => v.respect = false,
            Btn::WhitelistDis => v.mode = WHITELIST_DISJ,
            Btn::WhitelistCon => v.mode = WHITELIST_CONJ,
            Btn::AttrBlacklist => v.mode = BLACKLIST,
            Btn::Add | Btn::AddInverted => {
                if let Some(o) = v.options.get(state).cloned() {
                    v.attrs.push((o, b.b == Btn::AddInverted));
                }
            }
            Btn::Reset => {
                if v.kind == 3 { u.address = crate::address::Address::suggesting("", false, None); u.address.focused = true; }
                if matches!(v.kind, 1 | 6 | FREQUENCIES) {
                    for g in v.ghosts.iter_mut() {
                        *g = None;
                    }
                } else {
                    v.attrs.clear();
                }
            }
            Btn::Confirm => {}
        }
    });
}

/// Кнопка мыши над экраном. true — наш экран (клик забран).
pub fn mouse_button(host: &dyn ClientHost, button: i32, released: bool, mouse: [f32; 2]) -> bool {
    if !ours(host) {
        return false;
    }
    let Some((v, state, m, size)) = with(|u| {
        u.mouse = mouse;
        if (0..3).contains(&button) {
            u.down[button as usize] = !released;
        }
        let size = u.size;
        u.view.clone().map(|v| (v, u.state, u.mouse, size))
    }) else {
        return true;
    };
    let l = layout(v.kind, size);
    let hovered = hovered_slot(&v, &l, m);
    let slot = hovered.map(|h| h.0);
    if v.kind == TYPEWRITER && released {
        typewriter::release();
    }
    if v.kind == TYPEWRITER && !released {
        let ghosts = [slot_item(&v, 36), slot_item(&v, 37)];
        let answer = typewriter::press(host, [l.left, l.top], m, button, ghosts);
        if let Some(slots) = answer.slots {
            for (i, s) in slots.iter().enumerate() {
                send(FilterAct { item: filters::encode(host, s.as_ref()), ..act(filters::ACT_GHOST, i as i32, 0, 0) });
            }
            with(|u| if let Some(v) = u.view.as_mut() {
                v.ghosts = slots.to_vec();
            });
        }
        if answer.close {
            with(|u| u.close = true);
        }
        if answer.taken {
            return true;
        }
    }
    if !released {
        if matches!(v.kind, 3 | 4) && edit_address(|a| a.popup_click(m)) { return true; }
        if v.kind == 4 {
            let inside=over(&l,55.,68.,110.,10.,m);
            edit_address(|a| {a.click(inside,button,m[0]-l.left-55.,host);inside});
            if inside{return true;}
        }
        if v.kind == 3 {
            let inside = over(&l, 44.0, 28.0, 129.0, 9.0, m);
            edit_address(|a| { a.click(inside, button, m[0]-l.left-44.0, host); inside });
            if inside { return true; }
        }
        // Виджеты первыми (`Screen.mouseClicked`), левой кнопкой.
        if button == 0 {
            for b in buttons(&v, state) {
                if b.active && over(&l, b.x, b.y, 18.0, 18.0, m) {
                    press_button(host, &v, &b, state);
                    return true;
                }
            }
        }
        let now = host.millis();
        let target = slot.unwrap_or(if outside(&l, v.kind, m) { filters::SLOT_OUTSIDE } else { -1 });
        let doubleclick = with(|u| {
            let d = u.last_click.is_some_and(|(s, t, b)| s == target && now.saturating_sub(t) < 250 && b == button);
            u.last_click = Some((target, now, button));
            u.doubleclick = d;
            d
        });
        let _ = doubleclick;
        if target == -1 {
            return true;
        }
        if v.carried.is_none() {
            if target == filters::SLOT_OUTSIDE {
                return true;
            }
            let ty = if button == 2 {
                filters::CLICK_CLONE
            } else if shift(host) {
                filters::CLICK_QUICK_MOVE
            } else {
                filters::CLICK_PICKUP
            };
            if button <= 2 {
                send(act(filters::ACT_CLICK, target, button, ty));
            }
        } else {
            // `isQuickCrafting`: решится при отпускании.
            let ty = match button {
                0 => 0,
                1 => 1,
                _ => 2,
            };
            with(|u| u.quick = Some((ty, Vec::new())));
        }
        return true;
    }
    // Отпускание.
    let (quick, doubleclick) = with(|u| (u.quick.take(), std::mem::replace(&mut u.doubleclick, false)));
    let qbutton = |ty: i32| match ty {
        0 => 0,
        1 => 1,
        _ => 2,
    };
    if let Some((ty, qs)) = quick
        && qbutton(ty) == button
    {
        if !qs.is_empty() && qs.len() > 1 {
            send(FilterAct { kind: filters::ACT_DRAG, slot: 0, button: ty, value: 0, slots: qs, address: String::new(), item: Vec::new() });
            return true;
        }
        let target = slot.unwrap_or(if outside(&l, v.kind, m) { filters::SLOT_OUTSIDE } else { -1 });
        if target == -1 {
            return true;
        }
        let ty = if button == 2 {
            filters::CLICK_CLONE
        } else if target != filters::SLOT_OUTSIDE && shift(host) {
            filters::CLICK_QUICK_MOVE
        } else {
            filters::CLICK_PICKUP
        };
        send(act(filters::ACT_CLICK, target, button.min(1), ty));
        return true;
    }
    // Двойной щелчок: собрать такие же (`PICKUP_ALL`).
    if doubleclick && button == 0 && let Some(s) = slot
        && s < 36
    {
        send(act(filters::ACT_CLICK, s, 0, filters::CLICK_PICKUP_ALL));
    }
    true
}

/// Каждый кадр, пока кнопка зажата: копить слоты раскладки (`mouseDragged`).
pub fn mouse_dragged(host: &dyn ClientHost, mouse: [f32; 2]) {
    if !ours(host) {
        return;
    }
    with(|u| {
        u.mouse = mouse;
        let size = u.size;
        let Some(v) = u.view.as_ref() else { return };
        let Some(c) = v.carried.as_ref() else { return };
        let l = layout(v.kind, size);
        let Some((slot, _, _)) = hovered_slot(v, &l, u.mouse) else { return };
        let Some((ty, qs)) = u.quick.as_mut() else { return };
        if slot >= 36 || qs.contains(&slot) {
            return;
        }
        if slot >= 27 && (slot - 27) as usize == v.selected_slot {
            return;
        }
        let item = slot_item(v, slot);
        let fits = item.as_ref().is_none_or(|s| s.same_item(c) && s.same_components(c));
        if fits && (c.count() as usize > qs.len() || *ty == 2) {
            qs.push(slot);
        }
    });
}

pub fn scroll(host: &dyn ClientHost, dy: f64, mouse: [f32; 2]) -> bool {
    if !ours(host) {
        return false;
    }
    if with(|u| u.view.as_ref().is_some_and(|v| v.kind == TYPEWRITER)) {
        typewriter::scroll(dy);
        return true;
    }
    if edit_address(|a| a.popup_scroll(mouse, dy)) { return true; }
    if with(|u| {
        let Some(v)=u.view.as_mut().filter(|v|v.kind==4) else{return false};
        let l=layout(4,u.size);
        for i in 0..9 {
            if over(&l,27.+i as f32*20.,28.,16.,16.,mouse) && v.ghosts[i].is_some() && dy!=0. {
                let n=(v.amounts[i].saturating_add(dy.signum() as i32 * if shift(host){10}else{1})).clamp(1,256);
                v.amounts[i]=n;
                u.outbox.push(act(filters::ACT_REQUESTER,i as i32,n,v.blacklist as i32));
                break;
            }
        }
        true
    }) {return true;}
    let shift = shift(host);
    let changed = with(|u| {
        u.mouse = mouse;
        let size = u.size;
        let Some(v) = u.view.as_ref() else { return None };
        let l = layout(v.kind, size);
        let has_ref = v.kind == 2 && v.ghosts.first().is_some_and(|g| g.is_some());
        if !has_ref || !over(&l, 39.0, 26.0, 137.0, 18.0, u.mouse) || dy == 0.0 {
            return None;
        }
        // `SelectionScrollInput` — обратная прокрутка.
        let max = v.options.len() as i32;
        let prior = u.state as i32;
        let step = if shift { 5 } else { 1 };
        let mut state = prior + (-dy).signum() as i32 * step;
        if shift {
            state -= state % 5;
        }
        state = state.min(max - 1).max(0);
        if state == prior {
            return None;
        }
        u.state = state as usize;
        let play = !u.sound_played;
        u.sound_played = true;
        Some((play, 1.5 + 0.1 * state as f32 / max.max(1) as f32))
    });
    if let Some((play, pitch)) = changed
        && play
    {
        ui_sound(host, "create:scroll_value", pitch);
    }
    true
}

fn edit_address(action: impl FnOnce(&mut crate::address::Address) -> bool) -> bool {
    with(|u| {
        if !u.view.as_ref().is_some_and(|v| matches!(v.kind,3|4)) { return false; }
        let old = u.address.value.clone();
        let handled = action(&mut u.address);
        if old != u.address.value {
            u.outbox.push(FilterAct { address: u.address.value.clone(), ..act(filters::ACT_ADDRESS, 0, 0, 0) });
        }
        handled
    })
}

pub fn char_typed(host: &dyn ClientHost, ch: char) -> bool {
    ours(host) && edit_address(|a| a.typed(ch))
}

/// Клавиша над экраном: инвентарь закрывает, цифры и F меняют местами, Q выбрасывает.
pub fn key(host: &dyn ClientHost, key: &str, modifiers: u32) -> bool {
    let size = with(|u| u.size);
    if !ours(host) {
        return false;
    }
    if edit_address(|a| a.key(host, key, modifiers)) { return true; }
    if with(|u| u.view.as_ref().is_some_and(|v| v.kind == TYPEWRITER)) && typewriter::key(key) {
        return true;
    }
    if key == "key.keyboard.escape" {
        return false;
    }
    if key == "key.keyboard.e" {
        with(|u| u.close = true);
        return true;
    }
    let Some((v, m)) = with(|u| u.view.clone().map(|v| (v, u.mouse))) else { return true };
    let l = layout(v.kind, size);
    // Прочие клавиши — другим модам (JEI: рецепты предмета под курсором).
    let Some((slot, _, _)) = hovered_slot(&v, &l, m) else { return false };
    if let Some(n) = key.strip_prefix("key.keyboard.").and_then(|d| d.parse::<i32>().ok())
        && (1..=9).contains(&n)
        && v.carried.is_none()
    {
        send(act(filters::ACT_CLICK, slot, n - 1, filters::CLICK_SWAP));
    } else if key == "key.keyboard.f" && v.carried.is_none() {
        send(act(filters::ACT_CLICK, slot, 40, filters::CLICK_SWAP));
    } else if key == "key.keyboard.q" && v.carried.is_none() {
        let all = modifiers & 2 != 0;
        send(act(filters::ACT_CLICK, slot, all as i32, filters::CLICK_THROW));
    } else {
        return false;
    }
    true
}

// ───────────────────────── JEI ─────────────────────────

/// Окно для JEI: место, `getExtraAreas`, призрачные слоты, предмет под курсором.
pub fn jei_view(host: &dyn ClientHost, size: [f32; 2], m: [f32; 2]) -> Option<crate::jei::View> {
    if !ours(host) {
        return None;
    }
    let (v, typing) = with(|u| (u.view.clone(), u.address.focused));
    let v = v?;
    let l = layout(v.kind, size);
    let (w, h) = match v.kind {
        4 => (l.img_w, 228.0),
        k => (l.img_w, l.bg[3] + INV_H + if k == 5 { 0.0 } else { 4.0 }),
    };
    let (x, y) = (l.left, l.top);
    // Its height without the inventory below.
    let own = if v.kind == 4 { 228.0 - INV_H } else { l.bg[3] };
    let extra = match v.kind {
        4 => [x + w, y + own - 50.0, 70.0, 60.0],
        5 => [x + w, y + own - 30.0, 40.0, 20.0],
        6 => [x + w + 4.0, y + own - 44.0, 64.0, 56.0],
        _ => [x + w, y + own - 40.0, 80.0, 48.0],
    };
    // «Only accept items in 1st slot» — у фильтра атрибутов.
    let ghosts = slots(v.kind)
        .into_iter()
        .filter(|(s, _, _)| *s == 36 || *s > 36 && v.kind != 2)
        .map(|(s, sx, sy)| (s - 36, [x + sx, y + sy, 16.0, 16.0]))
        .collect();
    let hover = hovered_slot(&v, &l, m).and_then(|(s, _, _)| slot_item(&v, s)).map(|s| filters::id_of(host, &s));
    Some(crate::jei::View { kind: "filter", rect: [x, y, w, h], extra: vec![extra], ghosts, hover, typing: typing && matches!(v.kind, 3 | 4), ..Default::default() })
}

/// `GhostTarget.accept`.
pub fn jei_ghost(host: &dyn ClientHost, slot: i32, stack: &ItemStack) -> bool {
    if !ours(host) {
        return false;
    }
    let kind = with(|u| u.view.as_ref().map_or(0, |v| v.kind));
    if slots(kind).iter().any(|(s, _, _)| *s == 36 + slot) && slot >= 0 && (kind != 2 || slot == 0) {
        let mut a = act(filters::ACT_GHOST, slot, 0, 0);
        a.item = filters::encode(host, Some(stack));
        send(a);
    }
    true
}

// ───────────────────────── подсказка предмета ─────────────────────────

/// `FilterItem.appendHoverText`: сводка фильтра (не при зажатом Shift).
pub fn tooltip(host: &dyn ClientHost, stack: &ItemStack, lines: &mut Vec<(Text, u32)>) {
    if shift(host) {
        return;
    }
    let mut out: Vec<Text> = Vec::new();
    match filters::id_of(host, stack).as_str() {
        filters::PACKAGE_FILTER => {
            let addr = crate::package::address(stack);
            if addr.trim().is_empty() { return; }
            out.push(styled("-> ", Some("gray"), false).append(styled(addr, Some("gold"), false)));
        }
        filters::FILTER => {
            let l = filters::list_data(host, stack);
            let head = if l.blacklist { "create.gui.filter.deny_list" } else { "create.gui.filter.allow_list" };
            out.push(styled(tr(host, head), Some("gold"), false));
            let mut count = 0;
            for s in l.items.iter().flatten() {
                if count > 3 {
                    out.push(styled("- ...", Some("dark_gray"), false));
                    break;
                }
                out.push(styled(format!("- {}", host.hover_name(s)), Some("gray"), false));
                count += 1;
            }
            if count == 0 {
                return;
            }
        }
        filters::ATTRIBUTE_FILTER => {
            let a = filters::attr_data(stack);
            let head = match a.mode {
                filters::WHITELIST_CONJ => "create.gui.attribute_filter.allow_list_conjunctive",
                filters::WHITELIST_DISJ => "create.gui.attribute_filter.allow_list_disjunctive",
                _ => "create.gui.attribute_filter.deny_list",
            };
            out.push(styled(tr(host, head), Some("gold"), false));
            let mut count = 0;
            for (at, inv) in &a.attrs {
                if count > 3 {
                    out.push(styled("- ...", Some("dark_gray"), false));
                    break;
                }
                out.push(Text::literal(format!("- {}", filters::format_attr(host, at, *inv))));
                count += 1;
            }
            if count == 0 {
                return;
            }
        }
        _ => return,
    }
    lines.push((Text::literal(" "), u32::MAX));
    lines.extend(out.into_iter().map(|t| (t, u32::MAX)));
}
