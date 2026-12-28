//! The Stock Keeper's window as this list sees it; its own side is in `crate::jei` and `stockticker`.

use mod_api::{ClientHost, ItemKey};

pub struct Chosen {
    pub id: String,
    pub max: bool,
}

/// What the network has.
pub fn stocked(host: &dyn ClientHost) -> Vec<(ItemKey, u32)> {
    crate::jei::stocked().into_iter().filter_map(|(id, n)| Some((super::key_of(host, &id)?, n.max(0) as u32))).collect()
}

/// Why this recipe can't be ordered now, as a key.
pub fn refuses(id: &str) -> Option<&'static str> {
    let v = crate::jei::current()?;
    if v.ordered.iter().any(|r| r == id) {
        return Some("create.gui.stock_keeper.already_ordering_recipe");
    }
    (v.types >= 9).then_some("create.gui.stock_keeper.slots_full")
}

pub fn add_recipe(chosen: Chosen) {
    crate::jei::order(&chosen.id, chosen.max);
}

pub fn hovered_item(host: &dyn ClientHost) -> Option<ItemKey> {
    super::key_of(host, &crate::jei::current()?.hover?)
}
