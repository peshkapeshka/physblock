//! Связь с JEI (`third_party/jei_horizon`): Create (MIT) — `CreateJEI`, `GhostIngredientHandler`,
//! `SlotMover`, `StockKeeperGuiContainerHandler`, `StockKeeperTransferHandler`,
//! `BlueprintTransferHandler`, `CClient.syncRecipeViewerSearch` (`SearchSyncMode`).
//!
//! Моды Horizon не видят друг друга, а свои пакеты игра шлёт мимо хука `client_packet_send`.
//! Общее у них — подсказки: `ItemResource::tooltip` сразу, без сети, спрашивает хуки
//! `item_tooltip` всех модов. Раз в тик, пока открыто окно Create, physblock просит подсказку
//! служебного предмета (его никто не видит), в данных которого лежит сообщение: что открыто (окно,
//! занятые места, призрачные слоты, предмет под курсором, запасы кладовщика). JEI отвечает
//! строками подсказки: своё состояние и что в нём выбрали. Сообщения — JSON. Сервер не участвует.

use mod_api::serde_json::{Value, json};
use mod_api::{ClientHost, Identifier, ItemResource, ItemStack, TooltipElement};
use std::sync::Mutex;

/// Ключ сообщения в `minecraft:custom_data` служебного предмета.
const OUT: &str = "physblock:jei";
/// Начало строки ответа.
const IN: &str = "jei_horizon:create ";

/// Открытое окно Create, рядом с которым JEI показывает себя (`AbstractSimiContainerScreen`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct View {
    /// `filter`, `blueprint`, `stock` или `screen`.
    pub kind: &'static str,
    pub rect: [f32; 4],
    /// `getExtraAreas`.
    pub extra: Vec<[f32; 4]>,
    /// Призрачные слоты: номер и место.
    pub ghosts: Vec<(i32, [f32; 4])>,
    /// Предмет под курсором.
    pub hover: Option<String>,
    /// Текст набирают в поле окна: клавиши JEI не действуют.
    pub typing: bool,
    /// Кладовщик: рецепты, уже добавленные в заказ, и число видов предметов в нём.
    pub ordered: Vec<String>,
    pub types: usize,
}

/// Состояние JEI, как оно пришло последним.
#[derive(Clone, Debug, Default)]
struct Jei {
    present: bool,
    /// Открыт просмотр рецептов.
    open: bool,
    /// Фокус в строке поиска JEI (`hasKeyboardFocus`).
    focus: bool,
    search: String,
}

#[derive(Default)]
struct State {
    view: Option<View>,
    sent: Option<View>,
    /// Запасы кладовщика к отправке: (предмет, количество).
    stock: Option<Vec<(String, i32)>>,
    /// Текст, который нужно поставить в поиск JEI.
    push_search: Option<String>,
    jei: Jei,
    inbox: Vec<Value>,
    /// Нажатие ушло к JEI: движение и отпускание — тоже ему.
    given: bool,
    /// Запасы кладовщика для своего просмотра (`crate::viewer`).
    stocked: Vec<(String, i32)>,
    /// Предметы, брошенные в призрачные слоты.
    dropped: Vec<(i32, ItemStack)>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    let mut g = STATE.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(State::default))
}

pub fn clear() {
    *STATE.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

fn answer(s: &mut State, v: Value) {
    if v["t"] == "state" {
        s.jei = Jei {
            present: true,
            open: v["open"].as_bool().unwrap_or(false),
            focus: v["focus"].as_bool().unwrap_or(false),
            search: v["search"].as_str().unwrap_or_default().to_owned(),
        };
    } else if s.inbox.len() < 64 {
        s.inbox.push(v);
    }
}

/// `Mods.JEI.isLoaded()`.
pub fn loaded() -> bool {
    with(|s| s.jei.present)
}

/// Открытое окно Create для своего просмотра рецептов (`crate::viewer`).
pub fn current() -> Option<View> {
    with(|s| s.view.clone())
}

pub fn stocked() -> Vec<(String, i32)> {
    with(|s| s.stocked.clone())
}

/// Добавить рецепт в заказ кладовщика.
pub fn order(id: &str, max: bool) {
    with(|s| s.inbox.push(json!({"t": "stock", "id": id, "max": max})));
}

/// Бросить предмет в призрачный слот под курсором; false — слота там нет.
pub fn drop_ghost(m: [f32; 2], stack: ItemStack) -> bool {
    with(|s| {
        let slot = s.view.as_ref().and_then(|v| v.ghosts.iter().find(|(_, r)| m[0] >= r[0] && m[1] >= r[1] && m[0] < r[0] + r[2] && m[1] < r[1] + r[3])).map(|g| g.0);
        slot.map(|i| s.dropped.push((i, stack))).is_some()
    })
}

/// Открыт просмотр рецептов: окно под ним ввода не получает.
pub fn covers() -> bool {
    with(|s| s.view.is_some() && s.jei.open) && !crate::viewer::on()
}

/// Клавиши — для JEI: открыт просмотр или набирают в его поиске.
pub fn takes_keys() -> bool {
    with(|s| s.view.is_some() && (s.jei.open || s.jei.focus)) && !crate::viewer::on()
}

/// Нажатие или прокрутка в этом месте — для JEI.
pub fn takes_mouse(host: &dyn ClientHost, m: [f32; 2]) -> bool {
    if crate::viewer::on() || !with(|s| s.view.is_some() && s.jei.present) {
        return false;
    }
    let take = covers() || host.screen_exclusion().iter().any(|r| m[0] >= r[0] && m[1] >= r[1] && m[0] < r[0] + r[2] && m[1] < r[1] + r[3]);
    with(|s| s.given = take);
    take
}

/// Движение с нажатой кнопкой — для JEI.
pub fn drags() -> bool {
    with(|s| s.view.is_some() && (s.jei.open || s.given)) && !crate::viewer::on()
}

/// Отпускание кнопки — для JEI.
pub fn released() -> bool {
    with(|s| std::mem::take(&mut s.given) || s.view.is_some() && s.jei.open) && !crate::viewer::on()
}

/// Строка поиска JEI, если в ней набирают (`getIngredientListOverlay().hasKeyboardFocus()`).
pub fn focused_search() -> Option<String> {
    with(|s| (s.jei.present && s.jei.focus).then(|| s.jei.search.clone()))
}

pub fn search() -> Option<String> {
    with(|s| s.jei.present.then(|| s.jei.search.clone()))
}

/// `getIngredientFilter().setFilterText`.
pub fn set_search(text: &str) {
    with(|s| {
        s.jei.search = text.to_owned();
        s.push_search = Some(text.to_owned());
    });
}

pub fn set_stock(items: Vec<(String, i32)>) {
    with(|s| s.stock = Some(items));
}

/// Окно, нарисованное в этом кадре.
pub fn frame(host: &dyn ClientHost, size: [f32; 2], mouse: [f32; 2]) {
    let view = crate::filterui::jei_view(host, size, mouse)
        .or_else(|| crate::blueprint::jei_view(host, size, mouse))
        .or_else(|| crate::railway::operations::schedule::ui::jei_view(host, size, mouse))
        .or_else(|| crate::stockticker::jei_view(host, size, mouse));
    with(|s| s.view = view);
}

/// Экран закрыт или это не окно Create.
pub fn no_frame() {
    with(|s| s.view = None);
}

fn wire(v: &Option<View>) -> Value {
    let Some(v) = v else { return json!({"t": "view", "kind": ""}) };
    json!({
        "t": "view", "kind": v.kind, "rect": v.rect, "extra": v.extra,
        "ghosts": v.ghosts.iter().map(|(i, r)| json!([i, r])).collect::<Vec<_>>(),
        "hover": v.hover, "typing": v.typing, "ordered": v.ordered, "types": v.types,
    })
}

/// Передать сообщение JEI и забрать его ответы.
fn send(host: &dyn ClientHost, v: &Value) {
    let Some(mut stack) = Identifier::parse("minecraft:paper").ok().and_then(|i| host.item_key(&i)).and_then(|k| ItemStack::new(k, 1)) else { return };
    crate::filters::set_custom_text(&mut stack, OUT, &v.to_string());
    let lines = ItemResource::of(&stack).tooltip(host, false, false).unwrap_or_default();
    for l in lines {
        let TooltipElement::Text(text, _) = l else { continue };
        let Ok(text) = host.text_string(&text) else { continue };
        if let Some(v) = text.strip_prefix(IN).and_then(|t| mod_api::serde_json::from_str::<Value>(t).ok()) {
            with(|s| answer(s, v));
        }
    }
}

pub fn tick(host: &mut dyn ClientHost) {
    if host.mod_screen().is_none() {
        no_frame();
    }
    // Пока окно открыто, спрашиваем каждый тик: ответы JEI приходят только так.
    let (view, stock, search) = with(|s| {
        let view = (s.view.is_some() || s.sent.is_some()).then(|| s.view.clone());
        s.sent = s.view.clone();
        (view, s.stock.take(), s.push_search.take())
    });
    if crate::viewer::on() {
        if let Some(items) = stock {
            with(|s| s.stocked = items);
        }
        if let Some(text) = search {
            crate::viewer::set_search(&text);
        }
        if let Some((open, focus, search)) = crate::viewer::search_state() {
            with(|s| s.jei = Jei { present: true, open, focus, search });
        }
        for (slot, stack) in with(|s| std::mem::take(&mut s.dropped)) {
            ghost(&*host, slot, stack);
        }
        return picks(host);
    }
    if let Some(v) = view {
        send(host, &wire(&v));
    }
    if let Some(items) = stock {
        // Строка NBT — до 64 КиБ: список уходит частями.
        let mut first = true;
        let mut it = items.chunks(200).peekable();
        if it.peek().is_none() {
            send(host, &json!({"t": "stock", "first": true, "items": []}));
        }
        for part in it {
            send(host, &json!({"t": "stock", "first": first, "items": part}));
            first = false;
        }
    }
    if let Some(text) = search {
        send(host, &json!({"t": "search", "text": text}));
    }
    picks(host);
}

fn ghost(host: &dyn ClientHost, slot: i32, mut stack: ItemStack) {
    let _ = stack.set_count(1);
    let _ = crate::filterui::jei_ghost(host, slot, &stack)
        || crate::blueprint::jei_ghost(host, slot, &stack)
        || crate::railway::operations::schedule::ui::jei_ghost(host, slot, &stack);
}

/// Что выбрали в JEI.
fn picks(host: &mut dyn ClientHost) {
    for v in with(|s| std::mem::take(&mut s.inbox)) {
        let text = |k: &str| v[k].as_str().unwrap_or_default().to_owned();
        match v["t"].as_str() {
            Some("ghost") => {
                let slot = v["slot"].as_i64().unwrap_or(-1) as i32;
                if let Some(stack) = host.item_from_snbt(&text("snbt")) {
                    ghost(&*host, slot, stack);
                }
            }
            Some("blueprint") => crate::blueprint::jei_recipe(text("id")),
            Some("stock") => crate::stockticker::jei_recipe(&*host, &text("id"), v["max"].as_bool().unwrap_or(false)),
            _ => {}
        }
    }
}

// ───────────────────────── настройка клиента ─────────────────────────

/// `CClient.SearchSyncMode`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SyncMode {
    #[default]
    Both,
    FromJei,
    FromStockKeeper,
    None,
}

impl SyncMode {
    const ALL: [Self; 4] = [Self::Both, Self::FromJei, Self::FromStockKeeper, Self::None];

    pub fn name(self) -> &'static str {
        match self {
            Self::Both => "sync_both",
            Self::FromJei => "sync_from_jei",
            Self::FromStockKeeper => "sync_from_stock_keeper",
            Self::None => "none",
        }
    }
}

pub fn mode() -> SyncMode {
    SyncMode::ALL[crate::cfg::SYNC_RECIPE_VIEWER_SEARCH.index() % 4]
}

/// `SearchSyncMode.cycleConfig`.
pub fn cycle() {
    crate::cfg::set_enum(crate::cfg::SYNC_RECIPE_VIEWER_SEARCH, crate::cfg::SYNC_RECIPE_VIEWER_SEARCH.index() + 1);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jei_state_and_picks_are_told_apart() {
        let mut s = State::default();
        answer(&mut s, json!({"t": "ghost", "slot": 2, "snbt": "x"}));
        assert!(!s.jei.present && s.inbox.len() == 1);
        answer(&mut s, json!({"t": "state", "open": false, "focus": true, "search": "дуб"}));
        assert!(s.jei.present && s.jei.focus && s.jei.search == "дуб" && s.inbox.len() == 1);
    }
}
