//! Окна настроек Create: главное окно, список модов, разделы, подтверждения.
//!
//! Перенесено из Catnip/Ponder 1.0.82 (MIT): `BaseConfigScreen`, `ConfigModListScreen`,
//! `SubMenuConfigScreen`, `ConfigScreen`, `ConfigScreenList`, `ConfigHelper`, `entries/*`,
//! `ConfirmationScreen`, `BoxWidget`, `UIRenderHelper`; из Create 6.0.10 (MIT) —
//! `CreateMainMenuScreen` и `OpenCreateMenuButton`. Тексты и значки — из jar.

use super::source::{Item, Store};
use super::{doc::Value, source, Kind};
use crate::address::Address;
use crate::cfg;
use crate::createui::MOD_ID;
use crate::package::color;
use mod_api::{ClientHost, DrawContext, GuiVertex, Identifier, PackType, Text};
use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard};
use std::time::Instant;

const WIDGETS: &str = "ponder:gui/widgets";
type Pair = (u32, u32);
const IDLE: Pair = (0xdd_8ab6d6, 0x90_8ab6d6);
const HOVER: Pair = (0xff_9abbd3, 0xd0_9abbd3);
const CLICK: Pair = (0xff_ffffff, 0xee_ffffff);
const DISABLED: Pair = (0x80_909090, 0x60_909090);
const SUCCESS: Pair = (0xcc_88f788, 0xcc_20cc20);
const FAIL: Pair = (0xcc_f78888, 0xcc_cc2020);
const TEXT: Pair = (0xff_eeeeee, 0xff_a3a3a3);
const DARKER: Pair = (0xff_a3a3a3, 0xff_808080);
const ACCENT: Pair = (0xff_8ab6d6, 0xff_6e92ab);
const BOX: u32 = 0xdd_000000;
/// `PonderGuiTextures`: третий ряд `widgets.png`.
mod icon {
    pub const UNLOCKED: usize = 0;
    pub const LOCKED: usize = 1;
    pub const DISCARD: usize = 2;
    pub const SAVE: usize = 3;
    pub const RESET: usize = 4;
    pub const BACK: usize = 5;
    pub const PREV: usize = 6;
    pub const NEXT: usize = 7;
    pub const DISABLE: usize = 8;
    pub const OPEN: usize = 9;
    pub const CONFIRM: usize = 10;
}
/// Куда ведут «CurseForge», «Modrinth» и «Поддержите нас» Create; ошибки порта — к нам.
const CURSEFORGE: &str = "https://www.curseforge.com/minecraft/mc-mods/create";
const MODRINTH: &str = "https://modrinth.com/mod/create";
const SUPPORT: &str = "https://github.com/Creators-of-Create/Create/wiki/Supporting-the-Project";
const ISSUES: &str = "https://github.com/peshkapeshka/physblock/issues";

#[derive(Clone, Debug, PartialEq)]
enum Page {
    /// `CreateMainMenuScreen`.
    Menu,
    /// `BaseConfigScreen` мода.
    Base(String),
    /// `ConfigModListScreen`.
    Mods,
    /// `GoggleConfigScreen`: где стоит подсказка очков.
    Goggles,
    /// `SubMenuConfigScreen`: мод, вид, раздел.
    Sub(String, Kind, Vec<String>),
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Answer {
    Yes,
    No,
    Cancel,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Ask {
    Save,
    Discard,
    Reset,
    /// Уход с несохранённым: назад или закрыть всё.
    Leave { close: bool },
}

#[derive(Clone, Debug, PartialEq)]
enum Act {
    Go(Page),
    Back,
    Ask(Ask),
    Answer(Answer),
    Toggle(usize),
    Cycle(usize, i32),
    Reset(usize),
    Url(&'static str),
    Ponder,
}

#[derive(Clone, Debug)]
enum Row {
    Group(String, Vec<String>),
    Item(usize),
    Mod { id: String, name: String, has: bool },
    /// Another mod inside this one: its switch and settings.
    Addon(&'static str, &'static str),
}

/// `BoxWidget.colorAnimation`.
struct Shade {
    from: Pair,
    to: Pair,
    at: Instant,
    rate: f32,
}

/// `PhysicalFloat`: предел 10, трение 0,3, постоянная сила 0,2.
#[derive(Default)]
struct Spin {
    value: f32,
    before: f32,
    speed: f32,
    /// `Force.OverTime`: сила за тик и сколько тиков.
    pushes: Vec<(f32, u8)>,
}

impl Spin {
    fn tick(&mut self) {
        self.before = self.value;
        let push: f32 = 0.2 + self.pushes.iter().map(|p| p.0).sum::<f32>();
        self.pushes.iter_mut().for_each(|p| p.1 -= 1);
        self.pushes.retain(|p| p.1 > 0);
        self.speed = (self.speed + push).clamp(-10.0, 10.0) * 0.7;
        self.value += self.speed;
        if self.value.abs() > 36000.0 {
            self.value %= 360.0;
            self.before = self.value;
        }
    }
    fn bump(&mut self, force: f32) {
        self.pushes.push((force / 3.0, 3));
    }
}

#[derive(Default)]
struct Ui {
    open: bool,
    /// Открыть, как только закроются чужие окна.
    want: Option<Vec<Page>>,
    wait: u8,
    close: bool,
    /// Окна от первого к текущему (`parent`).
    pages: Vec<Page>,
    items: Vec<Item>,
    /// Чьи `items`.
    from: Option<(String, Kind)>,
    changes: HashMap<usize, Value>,
    rows: Vec<Row>,
    /// Моды, у которых есть настройки.
    with: Vec<(String, bool)>,
    /// Своё окно мода открыто для вида сервера.
    kinds: Vec<Kind>,
    fields: HashMap<usize, Address>,
    search: Address,
    found: bool,
    scroll: f32,
    drag: bool,
    selected: Option<usize>,
    ask: Option<Ask>,
    save: bool,
    ponder: bool,
    can_edit: bool,
    shades: HashMap<String, Shade>,
    /// `differenceAnimation` строк: есть ли правка, с какого времени.
    moved: HashMap<usize, (bool, Instant)>,
    flash: Option<(usize, Instant)>,
    hits: Vec<([f32; 4], Act, String)>,
    texts: Vec<([f32; 4], usize)>,
    labels: Vec<([f32; 4], usize)>,
    list: [f32; 4],
    spin: Spin,
    tick: Option<Instant>,
    cog: Option<Vec<[[f32; 3]; 8]>>,
    since: Option<Instant>,
    size: [f32; 2],
    rebuild: bool,
    /// Подсказка очков, которую сейчас переставляют.
    goggles: Option<[i32; 2]>,
}

const SEARCH: usize = usize::MAX;

static UI: Mutex<Option<Ui>> = Mutex::new(None);
/// Место кнопки с очками на открытом меню.
static BUTTON: Mutex<Option<(&'static str, [f32; 4])>> = Mutex::new(None);

fn ui() -> MutexGuard<'static, Option<Ui>> {
    let mut g = UI.lock().unwrap_or_else(|e| e.into_inner());
    g.get_or_insert_with(Ui::default);
    g
}
fn with<T>(f: impl FnOnce(&mut Ui) -> T) -> T {
    f(ui().get_or_insert_with(Ui::default))
}
fn ours(host: &dyn ClientHost) -> bool {
    host.mod_screen() == Some(MOD_ID) && with(|u| u.open)
}

fn tr(host: &dyn ClientHost, key: &str) -> String {
    let key = format!("catnip.ui.{key}");
    host.translate(&key).unwrap_or(key)
}
fn fill(text: &str, args: &[&str]) -> String {
    let mut out = text.to_owned();
    for (i, a) in args.iter().enumerate() {
        out = out.replace(&format!("%{}$s", i + 1), a).replacen("%s", a, 1);
    }
    out
}

/// `ConfigScreen.toHumanReadable`: слова camelCase и цифры — отдельно, с большой буквы.
fn human(key: &str) -> String {
    #[derive(PartialEq, Clone, Copy)]
    enum Sort {
        Lower,
        Upper,
        Digit,
        Space,
        Other,
    }
    let sort = |c: char| match c {
        c if c.is_lowercase() => Sort::Lower,
        c if c.is_uppercase() => Sort::Upper,
        c if c.is_numeric() => Sort::Digit,
        c if c.is_whitespace() || c == '_' => Sort::Space,
        _ => Sort::Other,
    };
    let mut parts: Vec<String> = Vec::new();
    let mut last = None;
    for c in key.chars() {
        let s = sort(c);
        match (last, parts.last_mut()) {
            (Some(l), Some(p)) if l == s => p.push(c),
            // «ABc» → «A», «Bc»: последняя большая буква начинает новое слово.
            (Some(Sort::Upper), Some(p)) if s == Sort::Lower => {
                let first = p.pop().unwrap_or_default();
                if p.is_empty() {
                    parts.pop();
                }
                parts.push(format!("{first}{c}"));
            }
            _ => parts.push(c.to_string()),
        }
        last = Some(s);
    }
    let words = parts.iter().filter(|p| !p.trim_matches('_').trim().is_empty()).map(|p| {
        let mut c = p.chars();
        c.next().map_or_else(String::new, |f| f.to_uppercase().chain(c).collect())
    });
    words.collect::<Vec<_>>().join(" ")
}

/// `ConfigScreenList.relevanceScore`: 0 — точное совпадение, больше 0,8 — не то.
fn relevance(query: &str, target: &str) -> f32 {
    let (q, t): (Vec<char>, Vec<char>) = (query.chars().collect(), target.chars().collect());
    let mut row = vec![0usize; t.len() + 1];
    for i in 1..=q.len() {
        let mut next = vec![i; t.len() + 1];
        for j in 1..=t.len() {
            next[j] = if q[i - 1] == t[j - 1] { row[j - 1] } else { row[j - 1].min(next[j - 1]).min(row[j]) + 1 };
        }
        row = next;
    }
    let raw = row.into_iter().min().unwrap_or(0);
    if raw > q.len() / 3 {
        return 1.0;
    }
    let score = raw as f32 / q.len().max(1) as f32;
    if target.contains(query) { score * 0.5 } else { score }
}

// ───────────────────────── открытие и такт ─────────────────────────

/// `OpenCreateMenuButton`: место кнопки рядом со строкой меню (`mainMenuConfigButtonRow` и сдвиг).
pub(crate) fn menu_built(e: &mut mod_api::ScreenInitPostV2Event<'_>) {
    const TITLE: [[&str; 2]; 4] = [
        ["menu.singleplayer"; 2],
        ["menu.multiplayer"; 2],
        ["menu.online"; 2],
        ["narrator.button.language", "narrator.button.accessibility"],
    ];
    const PAUSED: [[&str; 2]; 5] = [
        ["menu.returnToGame"; 2],
        ["gui.advancements", "gui.stats"],
        ["menu.sendFeedback", "menu.reportBugs"],
        ["menu.options", "menu.shareToLan"],
        ["menu.returnToMenu"; 2],
    ];
    let (id, rows, row, offset): (_, &[[&str; 2]], _, _) = match e.screen.id {
        "title" => ("title", &TITLE, cfg::MAIN_MENU_CONFIG_BUTTON_ROW.get(), cfg::MAIN_MENU_CONFIG_BUTTON_OFFSET_X.get()),
        "paused" => ("paused", &PAUSED, cfg::INGAME_MENU_CONFIG_BUTTON_ROW.get(), cfg::INGAME_MENU_CONFIG_BUTTON_OFFSET_X.get()),
        _ => return,
    };
    let left = offset < 0;
    // Надписи Horizon не все совпадают с ванильными: запасной путь — строки по высоте.
    let place = (row > 0).then(|| {
        let key = rows.get(row as usize - 1)?[usize::from(!left)];
        let named = e.children.iter().find(|c| c.label == key || c.label.starts_with(key));
        let mut lines: Vec<[f32; 4]> = Vec::new();
        for c in e.children.iter().filter(|c| c.bounds[3] == 20.0) {
            match lines.iter_mut().find(|l| l[1] == c.bounds[1]) {
                Some(l) => {
                    let (a, b) = (l[0].min(c.bounds[0]), (l[0] + l[2]).max(c.bounds[0] + c.bounds[2]));
                    (l[0], l[2]) = (a, b - a);
                }
                None => lines.push(c.bounds),
            }
        }
        lines.sort_by(|a, b| a[1].total_cmp(&b[1]));
        let b = named.map(|c| c.bounds).or_else(|| lines.get(row as usize - 1).copied())?;
        Some([b[0] + offset as f32 + if left { -20.0 } else { b[2] }, b[1], 20.0, 20.0])
    });
    *BUTTON.lock().unwrap_or_else(|e| e.into_inner()) = place.flatten().map(|r| (id, r));
}

fn button_on(screen: &str) -> Option<[f32; 4]> {
    BUTTON.lock().unwrap_or_else(|e| e.into_inner()).filter(|b| b.0 == screen).map(|b| b.1)
}

pub(crate) fn widgets(e: &mut mod_api::ScreenWidgetsEvent<'_>) {
    if let Some(r) = button_on(e.screen.id) {
        e.widgets.push(mod_api::ScreenWidget::button("create_menu", Text::literal(""), r));
    }
}

/// Очки на кнопке.
pub(crate) fn button_icon(host: &dyn ClientHost, draw: &mut dyn DrawContext, screen: &mod_api::ScreenView<'_>) {
    if let Some(r) = button_on(screen.id)
        && let Some(item) = Identifier::parse(crate::createui::GOGGLES).ok().and_then(|i| host.item_key(&i))
    {
        draw.item(item, [r[0] + 2.0, r[1] + 2.0], 16.0);
    }
}

pub(crate) fn widget_click(id: &str) -> Option<bool> {
    (id == "create_menu").then(|| {
        open(vec![Page::Menu]);
        true
    })
}

fn open(pages: Vec<Page>) {
    with(|u| {
        u.want = Some(pages);
        u.wait = 20;
    });
}

pub(crate) fn register_commands(out: &mut Vec<mod_api::Command>) {
    for usage in ["catnip config", "catnip config <path:word>", "create overlay", "create overlay reset"] {
        out.push(mod_api::Command::new(usage));
    }
}

/// `ConfigCommand`: `/catnip config [мод:вид[.раздел…]]`.
pub(crate) fn command(host: &mut dyn ClientHost, input: &str) -> bool {
    let mut args = input.trim_start_matches('/').split_ascii_whitespace();
    // `OverlayConfigCommand`.
    match input.trim_start_matches('/').trim() {
        "create overlay" => {
            open(vec![Page::Goggles]);
            return true;
        }
        "create overlay reset" => {
            cfg::set_int(cfg::OVERLAY_OFFSET_X, 0);
            cfg::set_int(cfg::OVERLAY_OFFSET_Y, 0);
            let _ = host.chat_line(Text::literal("Create Goggle Overlay has been reset to default position"));
            return true;
        }
        _ => {}
    }
    if args.next() != Some("catnip") || args.next() != Some("config") {
        return false;
    }
    let Some(path) = args.next() else {
        open(vec![Page::Base(MOD_ID.into())]);
        return true;
    };
    let (id, rest) = path.split_once(':').unwrap_or((MOD_ID, path));
    let id = if id.is_empty() || id == "create" { MOD_ID } else { id }.to_owned();
    let mut parts = rest.split('.');
    let kind = parts.next().and_then(|k| Kind::ALL.into_iter().find(|v| v.name() == k));
    let mut pages = vec![Page::Base(id.clone())];
    if let Some(kind) = kind {
        pages.push(Page::Sub(id.clone(), kind, Vec::new()));
        let mut at = Vec::new();
        for p in parts {
            at.push(p.to_owned());
            pages.push(Page::Sub(id.clone(), kind, at.clone()));
        }
    }
    open(pages);
    true
}

pub(crate) fn closing() {
    with(|u| {
        if u.open {
            *u = Ui { want: u.want.take(), wait: u.wait, save: false, ponder: u.ponder, cog: u.cog.take(), ..Ui::default() };
        }
    });
}

pub(crate) fn tick(host: &mut dyn ClientHost) {
    if let Some([x, y]) = with(|u| if u.drag { None } else { u.goggles.take() }) {
        cfg::set_int(cfg::OVERLAY_OFFSET_X, x);
        cfg::set_int(cfg::OVERLAY_OFFSET_Y, y);
    }
    if with(|u| std::mem::take(&mut u.close)) && host.mod_screen() == Some(MOD_ID) {
        host.mod_screen_close(MOD_ID);
        closing();
    }
    if with(|u| std::mem::take(&mut u.ponder)) {
        let _ = crate::ponder::command(host, "ponder index");
    }
    if let Some(pages) = with(|u| u.want.clone()) {
        // Меню паузы сперва закрывается: поверх него окно мода не открыть.
        if host.mod_screen_open(MOD_ID) {
            with(|u| {
                *u = Ui { open: true, pages, cog: u.cog.take(), since: Some(Instant::now()), ..Ui::default() };
                enter(&*host, u);
            });
        } else {
            let paused = host.local_player().is_some() && host.close_screen();
            with(|u| {
                u.wait = u.wait.saturating_sub(1);
                if u.wait == 0 && !paused {
                    u.want = None;
                }
            });
        }
    }
    if with(|u| u.open) && host.mod_screen() != Some(MOD_ID) {
        closing();
    }
    if with(|u| std::mem::take(&mut u.save)) {
        let work = with(|u| {
            let v: Vec<(Item, Value)> = u.changes.drain().filter_map(|(i, v)| Some((u.items.get(i)?.clone(), v))).collect();
            v
        });
        for (item, v) in work {
            source::save(host, &item, &v);
        }
        with(|u| u.rebuild = true);
    }
    with(|u| {
        if u.open {
            if u.rebuild {
                u.rebuild = false;
                u.from = None;
                let scroll = u.scroll;
                let text = u.search.clone();
                enter(&*host, u);
                u.search = text;
                filter(&*host, u);
                u.scroll = scroll;
            }
            u.spin.tick();
            u.tick = Some(Instant::now());
        }
    });
}

/// `init` текущего окна.
fn enter(host: &dyn ClientHost, u: &mut Ui) {
    u.scroll = 0.0;
    u.search = Address::with_max("", 128);
    u.found = true;
    u.selected = None;
    u.rows.clear();
    u.fields.clear();
    u.shades.clear();
    match u.pages.last().cloned() {
        Some(Page::Base(id)) => {
            u.kinds = Kind::ALL.into_iter().filter(|k| source::has(host, &id, *k)).collect();
            u.from = None;
            u.changes.clear();
        }
        Some(Page::Mods) => {
            u.with = source::mods(host).into_iter().map(|id| (id.clone(), Kind::ALL.iter().any(|k| source::has(host, &id, *k)))).collect();
            u.with.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.to_lowercase().cmp(&b.0.to_lowercase())));
        }
        Some(Page::Sub(id, kind, path)) => {
            let from = Some((id.clone(), kind));
            if u.from != from {
                u.items = source::items(host, &id, kind);
                u.changes.clear();
                u.moved.clear();
                u.from = from;
            }
            u.can_edit = kind != Kind::Server || cfg::can_edit_server();
            // Единственный раздел открывается сам, вместо пустого окна.
            let mut path = path;
            loop {
                let rows = rows_in(host, &u.items, &path);
                match &rows[..] {
                    [Row::Group(_, next)] => path = next.clone(),
                    _ => break,
                }
            }
            if let Some(Page::Sub(_, _, p)) = u.pages.last_mut() {
                *p = path;
            }
        }
        _ => {}
    }
    filter(host, u);
}

fn label(host: &dyn ClientHost, i: &Item) -> String {
    if let [first, id] = &i.shown[..]
        && first == "addons"
        && let Some(name) = crate::addons::title(id)
    {
        return name.to_owned();
    }
    match &i.label {
        Some(k) => host.translate(k).unwrap_or_else(|| human(i.shown.last().map_or("", String::as_str))),
        None => human(i.shown.last().map_or("", String::as_str)),
    }
}

/// Строки раздела: сперва подразделы, потом по алфавиту.
fn rows_in(host: &dyn ClientHost, items: &[Item], path: &[String]) -> Vec<Row> {
    // The page of a mod inside this one: its switch, then its own settings.
    if let [first, id] = path
        && first == "addons"
    {
        let own = |p: &String| crate::addons::settings_of(id, p);
        let mut rows: Vec<Row> = items.iter().position(|i| i.shown == path).map(Row::Item).into_iter().collect();
        if let Some(group) = items.iter().find_map(|i| i.shown.first().filter(|p| i.shown.len() > 1 && own(p))) {
            rows.extend(rows_in(host, items, std::slice::from_ref(group)));
        }
        return rows;
    }
    let mut rows: Vec<(bool, String, Row)> = Vec::new();
    for (n, i) in items.iter().enumerate() {
        if !i.shown.starts_with(path) || i.shown.len() <= path.len() {
            continue;
        }
        if i.shown.len() > path.len() + 1 {
            let next = i.shown[..=path.len()].to_vec();
            if !rows.iter().any(|r| matches!(&r.2, Row::Group(_, p) if *p == next)) {
                let name = human(&next[path.len()]);
                rows.push((false, name.clone(), Row::Group(name, next)));
            }
        } else {
            rows.push((true, label(host, i), Row::Item(n)));
        }
    }
    rows.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
    rows.into_iter().map(|r| r.2).collect()
}

/// `ConfigScreenList.search` и `ConfigModListScreen.updateFilter`.
fn filter(host: &dyn ClientHost, u: &mut Ui) {
    let text = u.search.value.to_lowercase();
    match u.pages.last() {
        Some(Page::Mods) => {
            let mods = host.mods();
            u.rows = crate::addons::ALL
                .iter()
                .filter_map(|a| Some((a.id, crate::addons::title(a.id)?)))
                .filter(|(id, name)| id.contains(&text) || name.to_lowercase().contains(&text))
                .map(|(id, name)| Row::Addon(id, name))
                .collect();
            let others: Vec<Row> = u
                .with
                .iter()
                .filter(|(id, _)| id.contains(&text))
                .map(|(id, has)| Row::Mod { id: id.clone(), name: mods.display_name(id).to_owned(), has: *has })
                .collect();
            u.rows.extend(others);
            u.found = !u.rows.is_empty();
        }
        Some(Page::Sub(_, _, path)) => {
            u.scroll = 0.0;
            let q: String = text.chars().filter(|c| !c.is_whitespace()).collect();
            if q.is_empty() {
                u.rows = rows_in(host, &u.items, path);
                u.found = true;
                return;
            }
            let mut hits: Vec<(f32, usize)> = u
                .items
                .iter()
                .enumerate()
                .map(|(n, i)| (relevance(&q, &i.shown.last().map_or(String::new(), |k| k.to_lowercase())), n))
                .filter(|h| h.0 <= 0.8)
                .collect();
            hits.sort_by(|a, b| a.0.total_cmp(&b.0));
            u.found = !hits.is_empty();
            u.rows = hits.into_iter().map(|h| Row::Item(h.1)).collect();
        }
        _ => {}
    }
}

// ───────────────────────── значения ─────────────────────────

impl Ui {
    fn value(&self, n: usize) -> &Value {
        self.changes.get(&n).unwrap_or(&self.items[n].entry.value)
    }
    fn put(&mut self, n: usize, v: Value) {
        if self.items[n].entry.value == v {
            self.changes.remove(&n);
        } else {
            self.changes.insert(n, v);
        }
    }
    fn editable(&self, n: usize) -> bool {
        self.can_edit && !matches!(self.items[n].entry.value, Value::Other(_))
    }
    fn is_default(&self, n: usize) -> bool {
        self.items[n].entry.default.as_ref().is_none_or(|d| d == self.value(n))
    }
}

/// Число в поле: `IntDisplay` — в другой системе счисления.
fn shown(i: &Item, v: &Value) -> String {
    match (v, i.radix.as_deref()) {
        (Value::Int(n), Some("#")) => format!("#{:X}", *n as i32),
        (Value::Int(n), Some("0x")) => format!("0x{:X}", *n as i32),
        (Value::Int(n), Some("0b")) => format!("0b{:b}", *n as i32),
        _ => v.show(),
    }
}

/// `NumberEntry.getParser`.
fn parsed(i: &Item, s: &str) -> Option<Value> {
    if matches!(i.entry.value, Value::Int(_)) {
        let radix = |t: &str, r| u32::from_str_radix(t, r).ok().map(|v| Value::Int(i64::from(v as i32)));
        let v = if let Some(t) = s.strip_prefix('#').or_else(|| s.strip_prefix("0x")) {
            radix(t, 16)?
        } else if let Some(t) = s.strip_prefix("0b") {
            radix(t, 2)?
        } else {
            i.entry.value.read(s)?
        };
        return i.entry.accepts(&v).then_some(v);
    }
    i.entry.value.read(s).filter(|v| i.entry.accepts(v))
}

fn typed(u: &mut Ui, n: usize) {
    if let Some(v) = u.fields.get(&n).and_then(|f| parsed(&u.items[n], &f.value)) {
        u.put(n, v);
    }
}

// ───────────────────────── действия ─────────────────────────

fn act(host: &dyn ClientHost, u: &mut Ui, a: Act) {
    match a {
        Act::Go(p) => {
            u.pages.push(p);
            enter(host, u);
        }
        Act::Back => back(host, u),
        Act::Ask(q) => {
            if q == Ask::Reset || !u.changes.is_empty() {
                u.ask = Some(q);
            }
        }
        Act::Answer(a) => answer(host, u, a),
        Act::Toggle(n) => {
            if let Value::Bool(v) = *u.value(n) {
                u.put(n, Value::Bool(!v));
                u.spin.bump(if v { -16.0 } else { 15.0 });
            }
        }
        Act::Cycle(n, by) => {
            let all = &u.items[n].entry.options;
            let Value::Text(now) = u.value(n) else { return };
            let at = all.iter().position(|o| o == now).unwrap_or(0) as i32;
            let next = all[(at + by).rem_euclid(all.len() as i32) as usize].clone();
            u.put(n, Value::Text(next));
            u.spin.bump(by as f32 * 15.0);
        }
        Act::Reset(n) => {
            if let Some(d) = u.items[n].entry.default.clone() {
                u.put(n, d);
                u.fields.remove(&n);
            }
        }
        Act::Url(url) => {
            host.open_url(url);
        }
        Act::Ponder => {
            u.ponder = true;
            u.close = true;
        }
    }
}

/// `attemptBackstep`.
fn back(host: &dyn ClientHost, u: &mut Ui) {
    let parent_is_base = u.pages.len() < 2 || matches!(u.pages[u.pages.len() - 2], Page::Base(_) | Page::Mods);
    if matches!(u.pages.last(), Some(Page::Sub(..))) && parent_is_base && !u.changes.is_empty() {
        u.ask = Some(Ask::Leave { close: false });
        return;
    }
    leave(host, u);
}

fn leave(host: &dyn ClientHost, u: &mut Ui) {
    u.pages.pop();
    if u.pages.is_empty() {
        u.close = true;
    } else {
        enter(host, u);
    }
}

fn answer(host: &dyn ClientHost, u: &mut Ui, a: Answer) {
    let Some(q) = u.ask.take() else { return };
    match (q, a) {
        (_, Answer::Cancel) => {}
        (Ask::Save, _) => u.save = true,
        (Ask::Discard, _) => {
            u.changes.clear();
            u.fields.clear();
        }
        (Ask::Reset, _) => {
            for n in 0..u.items.len() {
                if let Some(d) = u.items[n].entry.default.clone() {
                    u.put(n, d);
                }
            }
            u.fields.clear();
        }
        (Ask::Leave { close }, a) => {
            if a == Answer::Yes {
                // Запись идёт в такте; окно закрывается или меняется сразу.
                let work: Vec<_> = u.changes.drain().filter_map(|(i, v)| Some((u.items.get(i)?.clone(), v))).collect();
                source::later(work);
            }
            u.changes.clear();
            if close { u.close = true } else { leave(host, u) }
        }
    }
}

// ───────────────────────── ввод ─────────────────────────

fn within(r: [f32; 4], m: [f32; 2]) -> bool {
    m[0] >= r[0] && m[1] >= r[1] && m[0] < r[0] + r[2] && m[1] < r[1] + r[3]
}

pub(crate) fn mouse(host: &dyn ClientHost, m: [f32; 2], button: i32, released: bool) -> bool {
    if !ours(host) {
        return false;
    }
    with(|u| {
        if released {
            u.drag = false;
            return;
        }
        if u.pages.last() == Some(&Page::Goggles) {
            u.drag = true;
            place(host, u, m);
            return;
        }
        let hit = u.hits.iter().rev().find(|h| within(h.0, m)).map(|h| (h.1.clone(), h.2.clone()));
        if let Some((a, key)) = hit.filter(|_| button == 0) {
            defocus(u);
            if let Some(s) = u.shades.get_mut(&key) {
                (s.from, s.at, s.rate) = (CLICK, Instant::now(), 0.15);
            }
            crate::chainconv::play_ui(host, "minecraft:ui.button.click", 0.25, 1.0);
            act(host, u, a);
            return;
        }
        if u.ask.is_some() {
            return;
        }
        for (r, n) in u.texts.clone() {
            let inside = within(r, m) && (n == SEARCH || (within(u.list, m) && u.editable(n)));
            let field = if n == SEARCH { &mut u.search } else { u.fields.get_mut(&n).unwrap() };
            field.click(inside, button, m[0] - r[0] - 4.0, host);
            if inside && button == 1 {
                if n == SEARCH { filter(host, u) } else { typed(u, n) }
            }
        }
        if !within(u.list, m) {
            return;
        }
        if m[0] >= u.list[0] + u.list[2] - 6.0 && u.max_scroll() > 0.0 {
            u.drag = true;
            return;
        }
        u.selected = row_at(u, m[1]);
        if host.modifiers().control()
            && button == 0
            && let Some(&(_, n)) = u.labels.iter().find(|l| within(l.0, m))
            && n < u.items.len()
        {
            let _ = host.set_clipboard_text(&u.items[n].address());
            u.flash = Some((n, Instant::now()));
        }
    });
    true
}

/// Строки `GoggleConfigScreen`.
fn sample(host: &dyn ClientHost) -> Vec<Text> {
    let line = |n: u8, gray: bool| {
        let t = Text::literal(crate::createui::tr(host, &format!("gui.config.overlay{n}")));
        Text::literal("    ").append(if gray { t.with_style(color("gray")) } else { t })
    };
    let gap = || Text::literal("");
    vec![line(1, false), line(2, true), gap(), line(3, false), line(4, false), gap(), line(5, true), line(6, true), gap(), line(7, false), line(8, false)]
}

/// `GoggleConfigScreen.updateOffset`.
fn place(host: &dyn ClientHost, u: &mut Ui, m: [f32; 2]) {
    let (hw, hh) = ((u.size[0] / 2.0) as i32, (u.size[1] / 2.0) as i32);
    let lines = sample(host);
    let wide = lines.iter().map(|l| host.text_width(l).unwrap_or(0) as i32).max().unwrap_or(0);
    let tall = 8 + (lines.len() as i32 - 1) * 10 + 2;
    let fit = |v: i32, lo: i32, hi: i32| v.max(lo).min(hi.max(lo));
    u.goggles = Some([fit(m[0] as i32 - hw, -hw - 5, hw - wide - 20), fit(m[1] as i32 - hh, -hh + 17, hh - tall + 5)]);
}

fn defocus(u: &mut Ui) {
    u.search.focused = false;
    u.fields.values_mut().for_each(|f| f.focused = false);
}

impl Ui {
    fn max_scroll(&self) -> f32 {
        (self.rows.len() as f32 * 40.0 + 3.0 - (self.list[3] - 4.0)).max(0.0)
    }
}

fn row_at(u: &Ui, y: f32) -> Option<usize> {
    let n = (y - u.list[1] - 4.0 - 3.0 + u.scroll) / 40.0;
    (n >= 0.0 && (n as usize) < u.rows.len()).then_some(n as usize)
}

pub(crate) fn drag(host: &dyn ClientHost, m: [f32; 2], delta: f32) -> bool {
    if !ours(host) {
        return false;
    }
    with(|u| {
        if u.pages.last() == Some(&Page::Goggles) {
            if u.drag {
                place(host, u, m);
            }
            return;
        }
        if u.drag {
            let [_, y, _, h] = u.list;
            let max = u.max_scroll();
            u.scroll = if m[1] < y {
                0.0
            } else if m[1] > y + h {
                max
            } else {
                let bar = (h * h / (max + h - 4.0)).clamp(32.0, h - 8.0);
                (u.scroll + delta * (max / (h - bar)).max(1.0)).clamp(0.0, max)
            };
        }
    });
    true
}

pub(crate) fn scroll(host: &dyn ClientHost, m: [f32; 2], dy: f64) -> bool {
    if !ours(host) {
        return false;
    }
    with(|u| {
        u.spin.bump(-dy as f32 * 5.0);
        if u.ask.is_none() && within(u.list, m) {
            u.scroll = (u.scroll - dy as f32 * 20.0).clamp(0.0, u.max_scroll());
        }
    });
    true
}

pub(crate) fn key(host: &dyn ClientHost, k: &str, mods: u32) -> bool {
    if !ours(host) {
        return false;
    }
    with(|u| {
        if k == "key.keyboard.escape" {
            if u.ask.is_some() {
                answer(host, u, Answer::Cancel);
            } else if matches!(u.pages.last(), Some(Page::Sub(..))) && !u.changes.is_empty() {
                u.ask = Some(Ask::Leave { close: true });
            } else {
                u.close = true;
            }
            return;
        }
        if u.ask.is_some() {
            return;
        }
        if u.search.focused {
            let before = u.search.value.clone();
            u.search.key(host, k, mods);
            if u.search.value != before {
                filter(host, u);
            }
            return;
        }
        if let Some((&n, f)) = u.fields.iter_mut().find(|f| f.1.focused) {
            f.key(host, k, mods);
            typed(u, n);
            return;
        }
        let searchable = matches!(u.pages.last(), Some(Page::Sub(..) | Page::Mods));
        if k == "key.keyboard.f" && mods & 2 != 0 && searchable {
            u.search.focused = true;
        } else if k == "key.keyboard.backspace" {
            back(host, u);
        }
    });
    true
}

pub(crate) fn char_typed(host: &dyn ClientHost, c: char) -> bool {
    if !ours(host) {
        return false;
    }
    with(|u| {
        if u.search.typed(c) {
            filter(host, u);
        } else if let Some((&n, f)) = u.fields.iter_mut().find(|f| f.1.focused) {
            f.typed(c);
            typed(u, n);
        }
    });
    true
}

// ───────────────────────── рисование ─────────────────────────

fn mix(a: u32, b: u32, t: f32) -> u32 {
    let t = t.clamp(0.0, 1.0);
    [0, 8, 16, 24].iter().fold(0, |out, s| {
        let (x, y) = ((a >> s & 255) as f32, (b >> s & 255) as f32);
        out | ((x + (y - x) * t).round() as u32) << s
    })
}
fn scale(c: u32, k: f32) -> u32 {
    c & 0xff_ffff | (((c >> 24) as f32 * k) as u32) << 24
}
/// `Color.darker`.
fn darker(c: Pair) -> Pair {
    let d = |c: u32| c & 0xff00_0000 | [0, 8, 16].iter().fold(0, |o, s| o | (((c >> s & 255) as f32 * 0.7) as u32) << s);
    (d(c.0), d(c.1))
}

fn vertex(x: f32, y: f32, argb: u32) -> GuiVertex {
    GuiVertex { pos: [x, y], argb }
}

/// Прямоугольник с переходом цвета слева направо.
fn across(d: &mut dyn DrawContext, [x, y, w, h]: [f32; 4], a: u32, b: u32) {
    let (tl, bl, tr, br) = (vertex(x, y, a), vertex(x, y + h, a), vertex(x + w, y, b), vertex(x + w, y + h, b));
    d.triangles(&[[tl, bl, br], [tl, br, tr]]);
}

/// `UIRenderHelper.streak` вбок: `right` — вправо от `x`, иначе влево; `y` — середина.
fn streak(d: &mut dyn DrawContext, right: bool, x: f32, y: f32, breadth: f32, length: f32, c: u32) {
    let half = (breadth / 2.0).floor();
    let stops = [(0.0, 0.625), ((length * 0.5).floor(), 0.5), ((length * 0.75).floor(), 0.0625), (length, 0.0)];
    for w in stops.windows(2) {
        let (x0, x1) = if right { (x + w[0].0, x + w[1].0) } else { (x - w[1].0, x - w[0].0) };
        let (a, b) = if right { (w[0].1, w[1].1) } else { (w[1].1, w[0].1) };
        across(d, [x0, y - half, x1 - x0, half * 2.0], scale(c, a), scale(c, b));
    }
}

/// Текст с переходом цвета слева направо вдоль `[gx, gx+gw]`.
fn text_across(d: &mut dyn DrawContext, s: &str, at: [f32; 2], span: [f32; 2], c: &[u32], size: f32) {
    let mut done = String::new();
    for ch in s.chars() {
        let x = at[0] + d.text_width(&done) * size;
        done.push(ch);
        let t = ((x - span[0]) / span[1].max(1.0)).clamp(0.0, 1.0) * (c.len() - 1) as f32;
        let i = (t as usize).min(c.len() - 2);
        d.text_scaled(&ch.to_string(), [x, at[1]], mix(c[i], c[i + 1], t - i as f32), false, size);
    }
}

/// Текст с переходом сверху вниз вдоль `[gy, gy+gh]`: полосами по два пикселя.
fn text_down(d: &mut dyn DrawContext, s: &str, at: [f32; 2], span: [f32; 2], c: Pair) {
    let w = d.text_width(s) + 2.0;
    for i in 0..5 {
        let y = at[1] - 1.0 + i as f32 * 2.0;
        if d.push_clip([at[0], y, w, 2.0]).is_ok() {
            d.text(s, at, mix(c.0, c.1, (y + 1.0 - span[0]) / span[1]), false);
            let _ = d.pop_clip();
        }
    }
}

/// Значок `widgets.png` третьего ряда с переходом цвета.
fn glyph(d: &mut dyn DrawContext, n: usize, [x, y]: [f32; 2], colour: impl Fn(f32) -> u32) {
    for r in 0..8 {
        let r = r as f32 * 2.0;
        d.sprite(WIDGETS, [16.0 * n as f32, 48.0 + r, 16.0, 2.0], [x, y + r, 16.0, 2.0], Some(colour(r + 1.0)));
    }
}
fn glyph_across(d: &mut dyn DrawContext, n: usize, [x, y]: [f32; 2], c: Pair) {
    for r in 0..8 {
        let r = r as f32 * 2.0;
        d.sprite(WIDGETS, [16.0 * n as f32 + r, 48.0, 2.0, 16.0], [x + r, y, 2.0, 16.0], Some(mix(c.0, c.1, (r + 1.0) / 35.0)));
    }
}

/// `BoxWidget`: рамка по наведению; возвращает цвет перехода содержимого.
struct Look<'a> {
    key: String,
    rect: [f32; 4],
    /// `withPadding`.
    pad: f32,
    active: bool,
    border: Option<Pair>,
    bg: u32,
    act: Option<Act>,
    tip: Option<(&'a str, Option<&'a str>)>,
}

impl<'a> Look<'a> {
    fn new(key: impl Into<String>, rect: [f32; 4], act: Option<Act>) -> Self {
        Self { key: key.into(), rect, pad: 0.0, active: act.is_some(), border: None, bg: BOX, act, tip: None }
    }
}

struct Frame<'a> {
    host: &'a dyn ClientHost,
    m: [f32; 2],
    tip: Vec<Text>,
    /// Окно под подтверждением мышь не видит.
    live: bool,
    /// Кнопки списка: только в его рамке.
    clip: Option<[f32; 4]>,
}

impl Frame<'_> {
    fn over(&self, r: [f32; 4]) -> bool {
        self.live && within(r, self.m) && self.clip.is_none_or(|c| within(c, self.m))
    }

    fn cut(&self, text: &str, main: &str, lit: &str) -> Vec<Text> {
        let width = |s: &str| self.host.text_width(&Text::literal(s)).unwrap_or(0) as f32;
        let rows = crate::exception::cut(text, &width).into_iter();
        rows.map(|row| row.into_iter().fold(Text::literal(""), |t, (s, l)| t.append(Text::literal(&s).with_style(color(if l { lit } else { main }))))).collect()
    }

    fn widget(&mut self, u: &mut Ui, d: &mut dyn DrawContext, w: Look<'_>) -> Pair {
        let p = 2.0 + w.pad;
        let r = w.rect;
        let area = [r[0] - p, r[1] - p, r[2] + 2.0 * p, r[3] + 2.0 * p];
        let hot = w.active && self.over(area);
        let to = match (w.active, w.border, hot) {
            (false, None, _) => DISABLED,
            (_, Some(b), true) => darker(b),
            (_, Some(b), false) => b,
            (true, None, true) => HOVER,
            (true, None, false) => IDLE,
        };
        let now = Instant::now();
        let s = u.shades.entry(w.key.clone()).or_insert(Shade { from: to, to, at: now, rate: 0.6 });
        let at = |s: &Shade| {
            let t = 1.0 - (1.0 - s.rate).powf(s.at.elapsed().as_secs_f32() * 20.0);
            (mix(s.from.0, s.to.0, t), mix(s.from.1, s.to.1, t))
        };
        if s.to != to {
            *s = Shade { from: at(s), to, at: now, rate: 0.6 };
        }
        let c = at(s);
        crate::ponder::box_element(d, r, w.bg, c);
        if let Some(a) = w.act.filter(|_| w.active && self.live) {
            let hit = match self.clip {
                Some(c) => {
                    let (x0, y0) = (area[0].max(c[0]), area[1].max(c[1]));
                    let (x1, y1) = ((area[0] + area[2]).min(c[0] + c[2]), (area[1] + area[3]).min(c[1] + c[3]));
                    [x0, y0, x1 - x0, y1 - y0]
                }
                None => area,
            };
            u.hits.push((hit, a, w.key));
        }
        if let Some((title, more)) = w.tip
            && self.over(area)
        {
            self.tip = vec![Text::literal(tr(self.host, title))];
            if let Some(more) = more {
                self.tip.extend(self.cut(&tr(self.host, more), "gray", "gray"));
            }
        }
        c
    }

    /// Кнопка со значком 20×20 сбоку от списка.
    fn side(&mut self, u: &mut Ui, d: &mut dyn DrawContext, at: [f32; 2], n: usize, act: Act, tip: (&str, Option<&str>), active: bool) {
        let mut w = Look::new(format!("side{n}"), [at[0], at[1], 20.0, 20.0], Some(act));
        (w.pad, w.active, w.tip) = (2.0, active, Some(tip));
        let c = self.widget(u, d, w);
        glyph(d, n, [at[0] + 2.0, at[1] + 2.0], |y| mix(c.0, c.1, (y + 4.0) / 24.0));
    }

    /// Кнопка с надписью по середине.
    fn labelled(&mut self, u: &mut Ui, d: &mut dyn DrawContext, r: [f32; 4], text: &str, act: Option<Act>, dead: bool, tip: Option<(&str, Option<&str>)>) {
        let mut w = Look::new(text, r, act);
        w.active |= tip.is_some();
        w.tip = tip;
        let c = self.widget(u, d, w);
        let tw = d.text_width(text);
        let at = [r[0] + (r[2] - tw) / 2.0, r[1] + (r[3] - 8.0) / 2.0];
        if dead {
            text_across(d, text, at, [r[0], r[2]], &[DISABLED.0, DISABLED.1], 1.0);
        } else {
            text_down(d, text, at, [r[1] - 2.0, r[3] + 4.0], c);
        }
    }

    /// `EditBox` с подсказкой.
    fn field(&mut self, d: &mut dyn DrawContext, f: &mut Address, r: [f32; 4], c: u32, hint: Option<&str>) {
        let sprite = if f.focused { "gui/sprites/widget/text_field_highlighted" } else { "gui/sprites/widget/text_field" };
        d.gui_nine_slice(sprite, r, 0xffff_ffff);
        f.draw(d, [r[0] + 4.0, r[1] + (r[3] - 8.0) / 2.0], r[2] - 8.0, c, true);
        if let Some(h) = hint.filter(|_| f.value.is_empty()) {
            d.text(h, [r[0] + 5.0, r[1] + (r[3] - 8.0) / 2.0], 0x99_eeeeee, true);
        }
    }
}

pub(crate) fn render(host: &dyn ClientHost, d: &mut dyn DrawContext, m: [f32; 2]) {
    if !ours(host) {
        return;
    }
    let mut g = ui();
    let u = g.get_or_insert_with(Ui::default);
    let [w, h] = d.size();
    if u.size != [w, h] {
        u.size = [w, h];
        u.scroll = 0.0;
    }
    u.hits.clear();
    u.texts.clear();
    u.labels.clear();
    u.list = [0.0; 4];
    let mut f = Frame { host, m, tip: Vec::new(), live: u.ask.is_none(), clip: None };
    let page = u.pages.last().cloned();
    if page == Some(Page::Goggles) {
        let [x, y] = u.goggles.unwrap_or([cfg::OVERLAY_OFFSET_X.get(), cfg::OVERLAY_OFFSET_Y.get()]);
        let at = [(w / 2.0).floor() + x as f32, (h / 2.0).floor() + y as f32];
        let _ = d.gui_tooltip(&sample(host), at);
        if let Some(item) = Identifier::parse(crate::createui::GOGGLES).ok().and_then(|i| host.item_key(&i)) {
            d.item(item, [at[0] + 10.0, at[1] - 16.0], 16.0);
        }
        return;
    }
    if page != Some(Page::Menu) {
        d.fill([0.0, 0.0, w, h], if host.local_player().is_some() { 0xb0_282c34 } else { 0x90_282c34 });
        cog(host, u, d, [w / 2.0, h / 2.0]);
    }
    match page {
        Some(Page::Menu) => menu(&mut f, u, d, [w, h]),
        Some(Page::Base(id)) => base(&mut f, u, d, [w, h], &id),
        Some(Page::Mods) => mods(&mut f, u, d, [w, h]),
        Some(Page::Sub(id, kind, path)) => sub(&mut f, u, d, [w, h], &id, kind, &path),
        Some(Page::Goggles) | None => {}
    }
    if let Some(q) = u.ask {
        f.live = true;
        f.tip.clear();
        ask(&mut f, u, d, [w, h], q);
    }
    if !f.tip.is_empty() {
        let _ = d.gui_tooltip(&f.tip, m);
    }
}

/// `ConfigScreen.renderCog`: тень большой шестерни. Контур собирается построчно, чтобы части модели
/// не темнили друг друга.
fn cog(host: &dyn ClientHost, u: &mut Ui, d: &mut dyn DrawContext, c: [f32; 2]) {
    if u.cog.is_none() {
        u.cog = Some(cog_boxes(host).unwrap_or_default());
    }
    let part = u.tick.map_or(0.0, |t| (t.elapsed().as_secs_f32() * 20.0).min(1.0));
    let spin = u.spin.before + (u.spin.value - u.spin.before) * part;
    let (sy, cy) = spin.to_radians().sin_cos();
    let (s, k) = 22.5f32.to_radians().sin_cos();
    let flat = |[x, y, z]: [f32; 3]| {
        let (x, z) = (x * cy + z * sy, z * cy - x * sy);
        let y = y * k - z * s;
        [c[0] + 200.0 * (x * k - y * s), c[1] - 200.0 * (x * s + y * k)]
    };
    const STEP: f32 = 0.5;
    let mut lines: std::collections::BTreeMap<i32, Vec<[f32; 2]>> = Default::default();
    for corners in u.cog.iter().flatten() {
        let hull = hull(corners.map(flat).to_vec());
        let (lo, hi) = hull.iter().fold((f32::MAX, f32::MIN), |(a, b), p| (a.min(p[1]), b.max(p[1])));
        for n in (lo / STEP).floor() as i32..(hi / STEP).ceil() as i32 {
            let y = (n as f32 + 0.5) * STEP;
            let (mut a, mut b) = (f32::MAX, f32::MIN);
            for i in 0..hull.len() {
                let (p, q) = (hull[i], hull[(i + 1) % hull.len()]);
                if (p[1] <= y) != (q[1] <= y) {
                    let x = p[0] + (q[0] - p[0]) * (y - p[1]) / (q[1] - p[1]);
                    (a, b) = (a.min(x), b.max(x));
                }
            }
            if a < b {
                lines.entry(n).or_default().push([a, b]);
            }
        }
    }
    let mut out = Vec::new();
    const SHADOW: u32 = 0x60_000000;
    for (n, mut spans) in lines {
        spans.sort_by(|a, b| a[0].total_cmp(&b[0]));
        let (y0, y1) = (n as f32 * STEP, (n + 1) as f32 * STEP);
        let mut put = |[a, b]: [f32; 2]| {
            let (tl, bl, tr, br) = (vertex(a, y0, SHADOW), vertex(a, y1, SHADOW), vertex(b, y0, SHADOW), vertex(b, y1, SHADOW));
            out.push([tl, bl, br]);
            out.push([tl, br, tr]);
        };
        let mut now = spans[0];
        for s in &spans[1..] {
            if s[0] <= now[1] {
                now[1] = now[1].max(s[1]);
            } else {
                put(now);
                now = *s;
            }
        }
        put(now);
    }
    d.triangles(&out);
}

/// Выпуклая оболочка.
fn hull(mut p: Vec<[f32; 2]>) -> Vec<[f32; 2]> {
    p.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    let turn = |o: [f32; 2], a: [f32; 2], b: [f32; 2]| (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0]);
    let half = |it: &mut dyn Iterator<Item = [f32; 2]>| {
        let mut v: Vec<[f32; 2]> = Vec::new();
        for q in it {
            while v.len() > 1 && turn(v[v.len() - 2], v[v.len() - 1], q) <= 0.0 {
                v.pop();
            }
            v.push(q);
        }
        v.pop();
        v
    };
    let mut out = half(&mut p.iter().copied());
    out.extend(half(&mut p.iter().rev().copied()));
    out
}

/// Коробки модели шестерни из jar Create, центр блока — в нуле.
fn cog_boxes(host: &dyn ClientHost) -> Option<Vec<[[f32; 3]; 8]>> {
    let id = Identifier::parse("create:models/block/large_cogwheel.json").ok()?;
    let v: mod_api::serde_json::Value = mod_api::serde_json::from_slice(&host.resource(PackType::ClientResources, &id)?).ok()?;
    let three = |v: &mod_api::serde_json::Value| Some([v[0].as_f64()? as f32, v[1].as_f64()? as f32, v[2].as_f64()? as f32]);
    let mut out = Vec::new();
    for e in v["elements"].as_array()? {
        let (a, b) = (three(&e["from"])?, three(&e["to"])?);
        let turn = &e["rotation"];
        let (s, c) = (turn["angle"].as_f64().unwrap_or(0.0) as f32).to_radians().sin_cos();
        let o = three(&turn["origin"]).unwrap_or([8.0; 3]);
        out.push(std::array::from_fn(|i| {
            let p: [f32; 3] = std::array::from_fn(|k| if i >> k & 1 == 0 { a[k] } else { b[k] } - o[k]);
            let p = match turn["axis"].as_str() {
                Some("x") => [p[0], p[1] * c - p[2] * s, p[1] * s + p[2] * c],
                Some("y") => [p[0] * c + p[2] * s, p[1], p[2] * c - p[0] * s],
                Some("z") => [p[0] * c - p[1] * s, p[0] * s + p[1] * c, p[2]],
                _ => p,
            };
            std::array::from_fn(|k| (p[k] + o[k] - 8.0) / 16.0)
        }));
    }
    Some(out)
}

/// `BaseConfigScreen`.
fn base(f: &mut Frame<'_>, u: &mut Ui, d: &mut dyn DrawContext, [w, h]: [f32; 2], id: &str) {
    let (cx, cy) = ((w / 2.0).floor(), (h / 2.0).floor());
    let host = f.host;
    for (kind, dy) in [(Kind::Client, -45.0), (Kind::Common, -15.0), (Kind::Server, 15.0)] {
        let text = tr(host, &format!("{}_config_button_label", kind.name()));
        let known = u.kinds.contains(&kind);
        let away = kind == Kind::Server && host.local_player().is_none() && (known || id == MOD_ID);
        let act = (known && !away).then(|| Act::Go(Page::Sub(id.to_owned(), kind, Vec::new())));
        let tip = away.then_some(("server_config_unavailable", Some("server_config_unavailable_tooltip")));
        let dead = act.is_none();
        f.labelled(u, d, [cx - 100.0, cy + dy, 200.0, 16.0], &text, act, dead, tip);
    }
    f.labelled(u, d, [cx - 100.0, cy + 75.0, 200.0, 16.0], &tr(host, "other_mods_config_button_label"), Some(Act::Go(Page::Mods)), false, None);
    // Название мода вдвое крупнее, на полосе во всю ширину.
    let bw = w + 10.0;
    crate::ponder::box_element(d, [-5.0, cy - 110.0, bw, 39.0], BOX, IDLE);
    let mods = host.mods();
    let name = mods.display_name(id);
    let tw = d.text_width(name) * 2.0;
    text_across(d, name, [-5.0 + (bw - tw) / 2.0, cy - 92.0], [-5.0, bw], &[0xff_c69fbc, 0xff_f6b8bb, 0xff_fbf994], 2.0);
    crate::ponder::center(d, &tr(host, "other_mods_config_title"), cx, cy - 105.0, ACCENT.0);
    f.side(u, d, [cx - 134.0, cy], icon::BACK, Act::Back, ("go_back_button", None), true);
}

/// `ConfigModListScreen`.
fn mods(f: &mut Frame<'_>, u: &mut Ui, d: &mut dyn DrawContext, [w, h]: [f32; 2]) {
    let lw = (w - 80.0).min(300.0);
    let left = (w / 2.0 - lw / 2.0).floor();
    list(f, u, d, [left, 15.0, lw, h - 60.0]);
    f.side(u, d, [left - 30.0, (h / 2.0).floor() + 65.0], icon::BACK, Act::Back, ("go_back_button", None), true);
    search(f, u, d, [left, h - 35.0, lw, 20.0]);
}

fn search(f: &mut Frame<'_>, u: &mut Ui, d: &mut dyn DrawContext, r: [f32; 4]) {
    let hint = tr(f.host, "search_hint");
    let c = if u.found { TEXT.0 } else { FAIL.0 };
    f.field(d, &mut u.search, r, c, Some(&hint));
    u.texts.push((r, SEARCH));
}

/// `SubMenuConfigScreen`.
fn sub(f: &mut Frame<'_>, u: &mut Ui, d: &mut dyn DrawContext, [w, h]: [f32; 2], id: &str, kind: Kind, path: &[String]) {
    let lw = (w - 80.0).min(300.0);
    let (left, right, cy) = ((w / 2.0 - lw / 2.0).floor(), (w / 2.0 + lw / 2.0).floor(), (h / 2.0).floor());
    list(f, u, d, [left, 35.0, lw, h - 80.0]);
    let can = u.can_edit;
    f.side(u, d, [right + 10.0, cy - 25.0], icon::RESET, Act::Ask(Ask::Reset), ("reset_all_button", Some("reset_all_button_tooltip")), can);
    f.side(u, d, [left - 30.0, cy - 25.0], icon::SAVE, Act::Ask(Ask::Save), ("save_changes_button", Some("save_changes_button_tooltip")), true);
    f.side(u, d, [left - 30.0, cy + 5.0], icon::DISCARD, Act::Ask(Ask::Discard), ("discard_changes_button", Some("discard_changes_button_tooltip")), true);
    f.side(u, d, [left - 30.0, cy + 65.0], icon::BACK, Act::Back, ("go_back_button", None), true);
    search(f, u, d, [left, h - 35.0, lw, 20.0]);
    if kind == Kind::Server && !cfg::local_server() {
        let (n, c, name) = if can { (icon::UNLOCKED, SUCCESS, "server_config_unlocked") } else { (icon::LOCKED, FAIL, "server_config_locked") };
        let more = format!("{name}_tooltip");
        let mut l = Look::new("lock", [right + 10.0, cy + 5.0, 20.0, 20.0], None);
        (l.pad, l.active, l.border, l.tip) = (2.0, true, Some(c), Some((name, Some(more.as_str()))));
        f.widget(u, d, l);
        glyph(d, n, [right + 12.0, cy + 7.0], |y| mix(c.0, c.1, y / 16.0));
    }
    let addon = matches!(path, [first, _] if first == "addons").then(|| crate::addons::title(&path[1])).flatten();
    let title = path.last().map_or("root".to_owned(), |p| addon.map_or_else(|| human(p), str::to_owned));
    crate::ponder::center(d, &format!("{id} > {} > {title}", kind.name()), (w / 2.0).floor(), 15.0, TEXT.0);
}

/// `ConfigScreenList`.
fn list(f: &mut Frame<'_>, u: &mut Ui, d: &mut dyn DrawContext, r: [f32; 4]) {
    u.list = r;
    let [x, y, w, h] = r;
    const EDGE: u32 = 0x60_000000;
    d.fill_gradient([x, y, w, 5.0], EDGE, 0);
    d.fill_gradient([x, y + h - 5.0, w, 5.0], 0, EDGE);
    across(d, [x, y, 5.0, h], EDGE, 0);
    across(d, [x + w - 5.0, y, 5.0, h], 0, EDGE);
    u.scroll = u.scroll.clamp(0.0, u.max_scroll());
    if d.push_clip(r).is_err() {
        return;
    }
    f.clip = Some(r);
    let rw = w - 16.0;
    let rx = (x + w / 2.0 - rw / 2.0 + 2.0).floor();
    for (n, row) in u.rows.clone().into_iter().enumerate() {
        let ry = y + 4.0 - u.scroll.floor() + n as f32 * 40.0 + 3.0;
        if ry + 40.0 < y || ry > y + h {
            continue;
        }
        if u.selected == Some(n) {
            let sx = x + (w - rw) / 2.0;
            d.fill([sx, ry - 2.0, rw, 40.0], 0xff_808080);
            d.fill([sx + 1.0, ry - 1.0, rw - 2.0, 38.0], 0xff_000000);
        }
        entry(f, u, d, [rx, ry, rw, 36.0], &row);
    }
    let max = u.max_scroll();
    if max > 0.0 {
        let bar = (h * h / (max + h - 4.0)).clamp(32.0, h - 8.0).floor();
        let by = (u.scroll * (h - bar) / max + y).max(y).floor();
        d.gui_nine_slice("gui/sprites/widget/scroller_background", [x + w - 6.0, y, 6.0, h], 0xffff_ffff);
        d.gui_nine_slice("gui/sprites/widget/scroller", [x + w - 6.0, by, 6.0, bar], 0xffff_ffff);
    }
    f.clip = None;
    let _ = d.pop_clip();
}

/// Строка списка: `LabeledEntry` и её виды.
fn entry(f: &mut Frame<'_>, u: &mut Ui, d: &mut dyn DrawContext, [x, y, w, h]: [f32; 4], row: &Row) {
    let mid = y + (h / 2.0).floor();
    let item = match row {
        Row::Item(n) => Some(*n),
        _ => None,
    };
    if let Some(n) = item {
        let changed = u.changes.contains_key(&n);
        let s = u.moved.entry(n).or_insert_with(|| (changed, Instant::now() - std::time::Duration::from_secs(9)));
        if s.0 != changed {
            *s = (changed, Instant::now());
        }
        let left = (1.0 - if changed { 0.5f32 } else { 0.6 }).powf(s.1.elapsed().as_secs_f32() * 20.0);
        let a = if changed { 1.0 - left } else { left };
        if a > 0.1 {
            let off = (30.0 * (1.0 - a)).floor();
            let i = &u.items[n];
            if i.restart {
                streak(d, false, x + w + 10.0 + off, mid, h - 6.0, 110.0, 0x50_601010);
            } else if i.relog {
                streak(d, false, x + w + 10.0 + off, mid, h - 6.0, 110.0, 0x40_eefb17);
            }
            breadcrumb(d, [x - 10.0 - off, y + 6.0]);
        }
    }
    let side = (w / 8.0).floor() * 7.0;
    streak(d, true, x - 10.0, mid, h - 6.0, side, BOX);
    streak(d, false, x + (w * 1.35).floor() + 10.0, mid, h - 6.0, side, BOX);
    let lw = (w * 0.4).floor() + 30.0;
    let (name, unit) = match row {
        Row::Group(name, _) | Row::Mod { name, .. } => (name.clone(), None),
        Row::Addon(_, name) => ((*name).to_owned(), None),
        Row::Item(n) => (label(f.host, &u.items[*n]), u.items[*n].unit.clone()),
    };
    let mut text = name.clone();
    if d.text_width(&text) > lw - 10.0 {
        while d.text_width(&text) > lw - 15.0 {
            text.pop();
        }
        text.push_str("...");
    }
    let ty = if let Some(unit) = &unit {
        let uw = d.text_width(unit);
        d.text(unit, [x + lw - uw - 5.0, mid + 2.0], DARKER.0, true);
        mid - 10.0
    } else {
        mid - 4.0
    };
    let tw = d.text_width(&text);
    text_across(d, &text, [x + 10.0, ty], [x + 10.0, tw], &[ACCENT.0, ACCENT.1], 1.0);
    if let (Some(n), Some((m, at))) = (item, u.flash)
        && m == n
    {
        let a = 1.0 - at.elapsed().as_secs_f32() * 2.0;
        if a > 0.01 {
            let c = scale(0xa0_ffffff, a);
            streak(d, true, x - 10.0, mid, h - 6.0, 5.0, c);
            streak(d, false, x + w, mid, h - 6.0, 5.0, c);
        }
    }
    let tag = [x, y + 5.0, lw, h - 10.0];
    let button = [x + w - 108.0, y + 10.0, 35.0, h - 20.0];
    match row {
        Row::Group(_, path) => {
            let act = match u.pages.last() {
                Some(Page::Sub(id, kind, _)) => Act::Go(Page::Sub(id.clone(), *kind, path.clone())),
                _ => return,
            };
            let c = f.widget(u, d, Look::new(format!("g{}", path.join(".")), button, Some(act)));
            glyph(d, icon::OPEN, [button[0] + 10.0, button[1]], |y| mix(c.0, c.1, (y + 2.0) / 20.0));
        }
        Row::Addon(id, _) => {
            let page = Page::Sub(MOD_ID.into(), Kind::Common, vec!["addons".into(), (*id).into()]);
            let c = f.widget(u, d, Look::new(format!("a{id}"), button, Some(Act::Go(page))));
            glyph(d, icon::OPEN, [button[0] + 10.0, button[1]], |y| mix(c.0, c.1, (y + 2.0) / 20.0));
            if f.over(tag) {
                f.tip = f.cut(crate::cfg::addon_comment(id).unwrap_or_default(), "gray", "gray");
            }
        }
        Row::Mod { id, name, has } => {
            let c = f.widget(u, d, Look::new(format!("m{id}"), button, has.then(|| Act::Go(Page::Base(id.clone())))));
            let at = [button[0] + 10.0, button[1]];
            if *has {
                glyph(d, icon::OPEN, at, |y| mix(c.0, c.1, (y + 2.0) / 20.0));
            } else {
                glyph_across(d, icon::OPEN, at, DISABLED);
                if f.over(tag) {
                    f.tip = vec![Text::literal(name)];
                    f.tip.extend(f.cut(&tr(f.host, "other_mods_config_unavailable"), "gray", "gray"));
                }
            }
        }
        Row::Item(n) => {
            value(f, u, d, [x, y, w, h], lw, *n);
            u.labels.push((tag, *n));
            if f.over(tag) {
                f.tip = describe(f, &u.items[*n], &name);
            }
        }
    }
}

/// `UIRenderHelper.breadcrumbArrow` с размерами `LabeledEntry`: стрелка у изменённой строки.
fn breadcrumb(d: &mut dyn DrawContext, at: [f32; 2]) {
    let (c1, c2) = (0x70_ffffff, 0x00_ffffff);
    // width −20, height 24, indent −18; начало сдвинуто на −indent.
    let (ox, oy) = (at[0] + 18.0, at[1]);
    let x = [ox, ox - 18.0, ox - 20.0, ox - 38.0];
    let y = [oy, oy + 12.0, oy + 24.0];
    let c = [c1, mix(c1, c2, 18.0 / 56.0), mix(c1, c2, 38.0 / 56.0), c2];
    let v = |i: usize, j: usize| vertex(x[i], y[j], c[i]);
    d.triangles(&[
        [v(0, 1), v(1, 0), v(1, 1)],
        [v(0, 1), v(1, 1), v(1, 2)],
        [v(1, 2), v(1, 0), v(2, 0)],
        [v(1, 2), v(2, 0), v(2, 2)],
        [v(2, 1), v(2, 0), v(3, 0)],
        [v(2, 1), v(3, 2), v(2, 2)],
    ]);
}

/// Подсказка `ValueEntry`.
fn describe(f: &Frame<'_>, i: &Item, name: &str) -> Vec<Text> {
    let mut out = vec![Text::literal(name).with_style(color("white"))];
    for line in &i.notes {
        out.extend(f.cut(if line == "." { " " } else { line }, "gray", "gray"));
    }
    if i.relog {
        out.extend(f.cut(&tr(f.host, "value_entry.relog_required"), "gray", "gold"));
    }
    if i.restart {
        out.extend(f.cut(&tr(f.host, "value_entry.restart_required"), "gray", "red"));
    }
    let width = |s: &str| f.host.text_width(&Text::literal(s)).unwrap_or(0);
    let mut path = i.address();
    if width(&path) > 200 {
        while !path.is_empty() && width(&format!("...{path}")) > 200 {
            path.remove(0);
        }
        path = format!("...{path}");
    }
    out.push(Text::literal(path).with_style(color("dark_gray")));
    out
}

/// `BooleanEntry`, `EnumEntry`, `NumberEntry`, `StringEntry` и кнопка сброса.
fn value(f: &mut Frame<'_>, u: &mut Ui, d: &mut dyn DrawContext, [x, y, w, h]: [f32; 4], lw: f32, n: usize) {
    const RESET: f32 = 28.0;
    let can = u.editable(n);
    let e = u.items[n].entry.clone();
    match u.value(n).clone() {
        Value::Bool(on) => {
            let r = [x + w - 80.0 - RESET, y + 10.0, 35.0, h - 20.0];
            let mut look = Look::new(format!("b{n}"), r, Some(Act::Toggle(n)));
            look.active = can;
            f.widget(u, d, look);
            let (i, c) = if on { (icon::CONFIRM, SUCCESS) } else { (icon::DISABLE, FAIL) };
            glyph_across(d, i, [r[0] + 10.0, r[1]], c);
        }
        Value::Text(v) if !e.options.is_empty() => {
            const CYCLE: f32 = 34.0;
            let l = [x + lw + 4.0, y + 10.0, CYCLE + 8.0, 16.0];
            let r = [x + w - CYCLE * 2.0 - RESET + 10.0, y + 10.0, CYCLE + 8.0, 16.0];
            for (rect, icon, by, dx) in [(l, icon::PREV, -1, 0.0), (r, icon::NEXT, 1, CYCLE - 8.0)] {
                let mut look = Look::new(format!("c{n}{by}"), rect, Some(Act::Cycle(n, by)));
                (look.active, look.bg) = (can, 0xff_000000);
                let c = f.widget(u, d, look);
                glyph(d, icon, [rect[0] + dx, rect[1]], |y| mix(c.0, c.1, (y + 2.0) / 20.0));
            }
            crate::ponder::box_element(d, [l[0] + 22.0, l[1] + 5.0, 48.0, 6.0], 0xff_000000, (0x01_000000, 0x01_000000));
            let name = match &u.items[n].store {
                Store::Setting(_) => f.host.translate(&v).unwrap_or(v),
                _ => human(&v.to_lowercase()),
            };
            let (vx, vw) = (l[0] + CYCLE - 8.0, w - lw - 2.0 * CYCLE - RESET - 4.0);
            let tw = d.text_width(&name);
            text_across(d, &name, [vx + (vw - tw) / 2.0, y + 14.0], [vx, vw], &[TEXT.0, TEXT.1], 1.0);
        }
        now => {
            let number = matches!(now, Value::Int(_) | Value::Float(_));
            let bound = |v: Option<f64>, edge: f64| v.filter(|v| v.abs() < edge).map(|v| bound(&now, v));
            let edge = if matches!(now, Value::Int(_)) { 2147483647.0 } else { f64::from(f32::MAX) };
            let lo = bound(e.min, edge).map(|t| format!("{t} < ")).filter(|_| number);
            let hi = bound(e.max, edge).map(|t| format!(" < {t}")).filter(|_| number);
            let (a, b) = (lo.as_ref().map_or(0.0, |t| d.text_width(t)), hi.as_ref().map_or(0.0, |t| d.text_width(t)));
            let r = if number {
                [x + w - 82.0 - RESET, y + 8.0, (w - lw - RESET - a - b).min(40.0), 20.0]
            } else {
                [x + lw + 4.0, y + 8.0, w - lw - RESET - 8.0, 20.0]
            };
            let start = shown(&u.items[n], &now);
            let mut field = u.fields.remove(&n).unwrap_or_else(|| Address::with_max(&start, if number { 128 } else { 4096 }));
            let ok = parsed(&u.items[n], &field.value).is_some() || !can;
            f.field(d, &mut field, r, if !can { 0xff_707070 } else if ok { TEXT.0 } else { FAIL.0 }, None);
            u.fields.insert(n, field);
            u.texts.push((r, n));
            for (t, tx, tw) in [(&lo, r[0] - a, a), (&hi, r[0] + r[2], b)] {
                if let Some(t) = t {
                    text_across(d, t, [tx, r[1]], [tx, tw], &[DARKER.0, DARKER.1], 1.0);
                }
            }
        }
    }
    let r = [x + w - RESET + 6.0, y + 10.0, RESET - 12.0, 16.0];
    let mut look = Look::new(format!("r{n}"), r, Some(Act::Reset(n)));
    look.active = can && !u.is_default(n);
    let c = f.widget(u, d, look);
    glyph(d, icon::RESET, [r[0], r[1]], |y| mix(c.0, c.1, (y + 2.0) / 20.0));
}

/// `NumberEntry.formatBound`: короткая из обычной и научной записи.
fn bound(like: &Value, v: f64) -> String {
    let plain = if matches!(like, Value::Int(_)) { format!("{v:.0}") } else { cfg::doc::float(v) };
    let e = if v == 0.0 { 0 } else { v.abs().log10().floor() as i32 };
    let sci = format!("{:.2}E{}{:02}", v / 10f64.powi(e), if e < 0 { '-' } else { '+' }, e.abs());
    if sci.len() < plain.len() { sci } else { plain }
}

/// `ConfirmationScreen` поверх окна.
fn ask(f: &mut Frame<'_>, u: &mut Ui, d: &mut dyn DrawContext, [w, h]: [f32; 2], q: Ask) {
    let host = f.host;
    d.fill_gradient([0.0, 0.0, w, h], 0x7010_1010, 0x8010_1010);
    let count = u.changes.len();
    let word = |kind: &str| tr(host, &format!("{kind}_{}", if count == 1 { "singular" } else { "plural" }));
    let n = count.to_string();
    let three = matches!(q, Ask::Leave { .. });
    let mut text = vec![match q {
        Ask::Save => fill(&tr(host, "saving_changes_message"), &[&n, &word("changed_values")]),
        Ask::Discard => fill(&tr(host, "discarding_changes_message"), &[&n, &word("value_changes")]),
        Ask::Leave { .. } => fill(&tr(host, "leaving_with_changes_message"), &[&n, &word("value_changes")]),
        Ask::Reset => fill(&tr(host, "resetting_changes_message"), &[&u.from.as_ref().map_or("", |f| f.1.name()).to_uppercase()]),
    }];
    if matches!(q, Ask::Save | Ask::Leave { .. }) {
        let any = |g: fn(&Item) -> bool| u.changes.keys().any(|n| g(&u.items[*n]));
        for (on, key) in [(any(|i| i.relog), "relog_required_message"), (any(|i| i.restart), "restart_required_message")] {
            if on {
                text.push(" ".into());
                text.push(tr(host, key));
            }
        }
    }
    let mut lines: Vec<String> = Vec::new();
    for t in &text {
        let mut line = String::new();
        for word in t.split(' ') {
            let next = if line.is_empty() { word.to_owned() } else { format!("{line} {word}") };
            if d.text_width(&next) > 300.0 && !line.is_empty() {
                lines.push(std::mem::replace(&mut line, word.to_owned()));
            } else {
                line = next;
            }
        }
        lines.push(line);
    }
    let th = lines.len() as f32 * 10.0 + 4.0;
    let x = (w / 2.0).floor() - 152.0;
    let mut y = (h / 2.0).floor() - (th / 2.0).floor() - 16.0;
    if y + th + 30.0 > h {
        y = h - th - 30.0;
    }
    crate::ponder::box_element(d, [-5.0, y - 5.0, w + 10.0, th + 35.0], 0xff_000000, DISABLED);
    let tx = if lines.len() == 1 { ((w - d.text_width(&lines[0])) / 2.0).floor() } else { x };
    for (i, l) in lines.iter().enumerate() {
        d.text(l, [tx, y + i as f32 * 10.0], 0xff_eaeaea, false);
    }
    let mut bx = x + 150.0 - 6.0 - if three { 105.0 } else { 70.0 };
    let all: &[(&str, Answer)] = if three {
        &[("save_label", Answer::Yes), ("dont_save_label", Answer::No), ("cancel_label", Answer::Cancel)]
    } else {
        &[("confirm_label", Answer::Yes), ("cancel_label", Answer::Cancel)]
    };
    for (key, a) in all {
        f.labelled(u, d, [bx, y + th + 6.0, 70.0, 16.0], &tr(host, key), Some(Act::Answer(*a)), false, None);
        bx += 82.0;
    }
}

/// `CreateMainMenuScreen`.
fn menu(f: &mut Frame<'_>, u: &mut Ui, d: &mut dyn DrawContext, [w, h]: [f32; 2]) {
    let host = f.host;
    let world = host.local_player().is_some();
    if world {
        d.draw_menu_background([0.0, 0.0, w, h], true);
    }
    let time = u.since.map_or(0.0, |s| s.elapsed().as_secs_f32());
    let alpha = time.min(1.0);
    let cx = (w / 2.0).floor();
    let block = |s: &str| host.block_state_id(s);
    if let (Some(large), Some(small)) = (block("create:large_cogwheel[axis=y]"), block("create:cogwheel[axis=y]")) {
        for side in [1.0f32, -1.0] {
            // Вторая пара повёрнута на пол-оборота: то же самое, если смотреть снизу.
            let blocks = vec![
                mod_api::SceneBlock::new([0, 0, 0], large.clone(), None),
                mod_api::SceneBlock::new([-side as i32, 0, -1], small.clone(), None),
            ];
            let turn = time * 1000.0 / 32.0;
            let spun = |n: u32, at: [f32; 3], a: f32| mod_api::SceneSection::new(n, 1, [0.0; 3], [0.0, a % 360.0, 0.0], at);
            let sections = [spun(0, [0.5; 3], turn), spun(1, [0.5 - side, 0.5, -0.5], 22.5 - 2.0 * turn)];
            let push = 1.75 * (alpha * alpha / 2.0 + 0.5);
            // Угол блока — в точке сдвига, ось Y вниз.
            let at = [cx + side * 24.0 * (-push + 0.5), 60.0];
            let rect = [at[0] - 60.0, at[1] - 60.0, at[0] + 60.0, at[1] + 60.0];
            let view = mod_api::SceneView::new([0.5; 3], 0.0, 45.0 * side, 24.0);
            let _ = d.draw_scene_with_sections(rect, &mod_api::Scene::new(blocks), view, &sections);
        }
    }
    d.sprite("create:gui/logo", [0.0, 0.0, 256.0, 256.0], [cx - 32.0, 32.0, 64.0, 64.0], None);
    crate::ponder::box_element(d, [cx - 64.0, 88.0, 128.0, 11.0], 0x88_000000, (0x01_000000, 0x01_000000));
    let (a, b) = ("§lCreate", "§l v6.0.10");
    let bold = |s: &str| host.text_from_legacy(s).ok().and_then(|t| host.text_width(&t).ok()).unwrap_or(0) as f32;
    let (wa, wb) = (bold(a), bold(b));
    d.text(a, [cx - (wa + wb) / 2.0, 89.0], 0xff_e4bb67, true);
    d.text(b, [cx - (wa + wb) / 2.0 + wa, 89.0], 0xff_ffffff, true);

    let top = (h / 4.0).floor() + 40.0;
    let create = |k: &str| crate::createui::tr(host, &format!("menu.{k}"));
    let mut button = |r: [f32; 4], text: String, act: Act, active: bool| {
        let hot = active && f.live && within(r, f.m);
        let _ = d.widget_button(r, &Text::literal(text), active, hot);
        if active {
            u.hits.push((r, act, String::new()));
        }
    };
    button([cx - 100.0, top + 92.0, 200.0, 20.0], create("return"), Act::Back, true);
    button([cx - 100.0, top + 8.0, 200.0, 20.0], create("configure"), Act::Go(Page::Base(MOD_ID.into())), true);
    let ponder = [cx + 2.0, top + 32.0, 98.0, 20.0];
    button(ponder, create("ponder_index"), Act::Ponder, world);
    let logos = [("platform_icons/curseforge", CURSEFORGE, 0.085, -100.0, "CurseForge", "#FC785C"), ("platform_icons/modrinth", MODRINTH, 0.0575, -50.0, "Modrinth", "#3FD32B")];
    for (_, url, _, dx, _, _) in logos {
        button([cx + dx, top + 32.0, 49.0, 20.0], String::new(), Act::Url(url), true);
    }
    button([cx + 2.0, top + 68.0, 98.0, 20.0], create("report_bugs"), Act::Url(ISSUES), true);
    button([cx - 100.0, top + 68.0, 98.0, 20.0], create("support"), Act::Url(SUPPORT), true);
    for (name, _, k, dx, title, c) in logos {
        let r = [cx + dx, top + 32.0, 49.0, 20.0];
        let size = 256.0 * k;
        d.sprite(&format!("create:gui/{name}"), [0.0, 0.0, 256.0, 256.0], [r[0] + 24.0 - size / 2.0, r[1] + 10.0 - size / 2.0, size, size], None);
        if within(r, f.m) {
            f.tip = vec![Text::literal(title).with_style({
                let mut s = color(c);
                s.bold = Some(true);
                s
            })];
        }
    }
    if !world && within(ponder, f.m) {
        f.tip = f.cut(&create("only_ingame"), "gray", "gray");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_read_like_java() {
        assert_eq!(human("maxRotationSpeed"), "Max Rotation Speed");
        assert_eq!(human("showTrackGraphOnF3"), "Show Track Graph On F 3");
        assert_eq!(human("allow_by_tag"), "Allow By Tag");
        assert_eq!(human("HTTPServer"), "HTTP Server");
    }

    #[test]
    fn search_forgives_a_typo_in_three_letters() {
        assert_eq!(relevance("speed", "maxrotationspeed"), 0.0);
        assert!(relevance("rotatoin", "maxrotationspeed") <= 0.8);
        assert_eq!(relevance("vault", "fanpushdistance"), 1.0);
    }

    #[test]
    fn bounds_take_the_shorter_form() {
        assert_eq!(bound(&Value::Int(0), 64.0), "64");
        assert_eq!(bound(&Value::Float(0.0), 4096.0), "4096.0");
        assert_eq!(bound(&Value::Int(0), 2_000_000_000.0), "2.00E+09");
    }
}
