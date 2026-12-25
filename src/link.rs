//! The link with physblock's Create windows (Create 6.0.10 `CreateJEI`, `GhostIngredientHandler`,
//! `SlotMover`, `StockKeeperTransferHandler`, `BlueprintTransferHandler`, MIT). Horizon mods can't
//! call each other, and `client_packet_send` doesn't hear mods' own payloads. What both hear is a
//! tooltip: while one of its windows is open, physblock asks each tick for the tooltip of a stack
//! nobody sees, whose custom data tells which window is open, where its panels and ghost slots
//! are, what is under the pointer and the stock keeper's stock; the lines added here answer with
//! this mod's state and what was picked. See `physblock/src/jei.rs`.

use mod_api::serde_json::{self, Value, json};
use mod_api::{ClientHost, Identifier, ItemKey, ItemStack, ItemTooltipEvent, Tag, Text};
use std::sync::{Mutex, MutexGuard};

/// The message's key in the stack's custom data.
const IN: &str = "physblock:jei";
/// What an answering line starts with.
const OUT: &str = "jei_horizon:create ";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A window that takes ghost ingredients.
    Filter,
    Blueprint,
    Stock,
    Screen,
}

/// An open Create window (`AbstractSimiContainerScreen`).
#[derive(Clone, Debug, PartialEq)]
pub struct View {
    pub kind: Kind,
    pub rect: [f32; 4],
    /// `getExtraAreas`.
    pub extra: Vec<[f32; 4]>,
    /// Ghost slots: number and place.
    pub ghosts: Vec<(i32, [f32; 4])>,
    /// The item under the pointer.
    pub hover: Option<String>,
    /// A text box of the window has the focus.
    pub typing: bool,
    /// The stock keeper: recipes already in the order, and how many item types it holds.
    pub ordered: Vec<String>,
    pub types: usize,
}

#[derive(Default)]
struct Link {
    view: Option<View>,
    stock: Vec<(String, u32)>,
    stock_keys: Option<Vec<(ItemKey, u32)>>,
    search: Option<String>,
    /// The state last sent, None when a view opened since.
    sent: Option<(bool, bool, String)>,
    /// Answers waiting for physblock's next question.
    out: Vec<String>,
}

static LINK: Mutex<Option<Link>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut Link) -> R) -> R {
    let mut g: MutexGuard<'_, Option<Link>> = LINK.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Link::default))
}

fn rect(v: &Value) -> Option<[f32; 4]> {
    let a = v.as_array().filter(|a| a.len() == 4)?;
    let mut out = [0.0; 4];
    for (o, v) in out.iter_mut().zip(a) {
        *o = v.as_f64()? as f32;
    }
    Some(out)
}

fn read_view(v: &Value) -> Option<View> {
    let list = |k: &str| v[k].as_array().map(Vec::as_slice).unwrap_or(&[]);
    Some(View {
        kind: match v["kind"].as_str()? {
            "filter" => Kind::Filter,
            "blueprint" => Kind::Blueprint,
            "stock" => Kind::Stock,
            "screen" => Kind::Screen,
            _ => return None,
        },
        rect: rect(&v["rect"])?,
        extra: list("extra").iter().filter_map(rect).collect(),
        ghosts: list("ghosts").iter().filter_map(|g| Some((g.get(0)?.as_i64()? as i32, rect(g.get(1)?)?))).collect(),
        hover: v["hover"].as_str().map(str::to_owned),
        typing: v["typing"].as_bool().unwrap_or(false),
        ordered: list("ordered").iter().filter_map(|s| s.as_str().map(str::to_owned)).collect(),
        types: v["types"].as_u64().unwrap_or(0) as usize,
    })
}

fn take(l: &mut Link, v: &Value) {
    match v["t"].as_str() {
        Some("view") => {
            let view = read_view(v);
            if l.view.is_none() && view.is_some() {
                l.sent = None;
            }
            l.view = view;
        }
        Some("stock") => {
            if v["first"] == true {
                l.stock.clear();
            }
            let items = v["items"].as_array().map(Vec::as_slice).unwrap_or(&[]);
            l.stock.extend(items.iter().filter_map(|e| Some((e.get(0)?.as_str()?.to_owned(), e.get(1)?.as_u64()?.min(u32::MAX as u64) as u32))));
            l.stock_keys = None;
        }
        Some("search") => l.search = v["text"].as_str().map(str::to_owned),
        _ => {}
    }
}

fn message(stack: &ItemStack) -> Option<String> {
    let find = |c: &mod_api::Compound, k: &str| c.iter().find(|(n, _)| n.to_string_lossy() == k).map(|(_, t)| t.clone());
    let Some(Tag::Compound(custom)) = find(stack.components()?.as_nbt(), "minecraft:custom_data") else { return None };
    match find(&custom, IN)? {
        Tag::String(s) => Some(s.to_string_lossy().to_string()),
        _ => None,
    }
}

/// The tooltip hook: true when the stack was physblock's message, answered in its lines.
pub fn tooltip(event: &mut ItemTooltipEvent<'_>) -> bool {
    let Some(text) = message(event.stack) else { return false };
    let out = with(|l| {
        if let Ok(v) = serde_json::from_str::<Value>(&text) {
            take(l, &v);
        }
        std::mem::take(&mut l.out)
    });
    event.lines.extend(out.into_iter().map(|t| (Text::literal(format!("{OUT}{t}")), u32::MAX)));
    true
}

pub fn view() -> Option<View> {
    with(|l| l.view.clone())
}

pub fn active() -> bool {
    with(|l| l.view.is_some())
}

pub fn clear() {
    with(|l| *l = Link::default());
}

/// The text physblock put in the search box since the last call.
pub fn search() -> Option<String> {
    with(|l| l.search.take())
}

/// `getLastClientsideStockSnapshotAsSummary`, by item.
pub fn stock(host: &dyn ClientHost) -> Vec<(ItemKey, u32)> {
    with(|l| {
        if l.stock_keys.is_none() {
            let mut out: Vec<(ItemKey, u32)> = Vec::new();
            for (id, n) in &l.stock {
                if let Some(k) = Identifier::parse(id).ok().and_then(|i| host.item_key(&i)) {
                    match out.iter_mut().find(|(o, _)| *o == k) {
                        Some((_, m)) => *m = m.saturating_add(*n),
                        None => out.push((k, *n)),
                    }
                }
            }
            l.stock_keys = Some(out);
        }
        l.stock_keys.clone().unwrap_or_default()
    })
}

fn send(v: &Value) {
    with(|l| if l.out.len() < 64 { l.out.push(v.to_string()) });
}

/// Tells physblock whether the recipes are open, whether the search box has the focus, and its text.
pub fn publish(open: bool, focus: bool, search: &str) {
    let now = (open, focus, search.to_owned());
    if !with(|l| l.view.is_some() && l.sent.as_ref() != Some(&now)) {
        return;
    }
    send(&json!({"t": "state", "open": open, "focus": focus, "search": search}));
    with(|l| l.sent = Some(now));
}

/// `GhostTarget.accept`.
pub fn ghost(slot: i32, snbt: &str) {
    send(&json!({"t": "ghost", "slot": slot, "snbt": snbt}));
}

pub fn blueprint(id: &str) {
    send(&json!({"t": "blueprint", "id": id}));
}

pub fn order(id: &str, max: bool) {
    send(&json!({"t": "stock", "id": id, "max": max}));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_message_is_read_whole() {
        let v = json!({"t": "view", "kind": "filter", "rect": [1, 2, 3, 4.5], "extra": [[0, 0, 1, 1]], "ghosts": [[0, [5, 6, 16, 16]]],
            "hover": "minecraft:stone", "typing": true, "ordered": [], "types": 0});
        let mut l = Link { sent: Some((false, false, String::new())), ..Default::default() };
        take(&mut l, &v);
        let w = l.view.clone().unwrap();
        assert_eq!((w.kind, w.rect, w.typing), (Kind::Filter, [1.0, 2.0, 3.0, 4.5], true));
        assert_eq!(w.ghosts, [(0, [5.0, 6.0, 16.0, 16.0])]);
        assert!(l.sent.is_none(), "a new window is told the state again");
        take(&mut l, &json!({"t": "view", "kind": ""}));
        assert!(l.view.is_none());
    }

    #[test]
    fn stock_comes_in_parts() {
        let mut l = Link::default();
        take(&mut l, &json!({"t": "stock", "first": true, "items": [["a:b", 5]]}));
        take(&mut l, &json!({"t": "stock", "first": false, "items": [["a:c", 1000000000]]}));
        assert_eq!(l.stock.len(), 2);
        take(&mut l, &json!({"t": "stock", "first": true, "items": []}));
        assert!(l.stock.is_empty());
    }
}
