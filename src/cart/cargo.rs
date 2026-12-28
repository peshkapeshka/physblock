//! Preserve the native cart's own cargo through the mounted-contraption item.
//! The plot blocks already have their separate, existing capture format. This
//! is *not* arbitrary entity data: UUID, velocity, riders, commands, owner
//! tags and attachments never enter the new cart.
use super::*;
use mod_api::{Compound, Tag};

const COMMON: &[&str] = &["CustomName", "DisplayState", "DisplayOffset"];
const CHEST: &[&str] = &["Items", "LootTable", "LootTableSeed"];
const FURNACE: &[&str] = &["Fuel", "PushX", "PushZ"];
fn choose(data: &Compound, kind: &str) -> Option<Compound> {
    let specific = match kind {
        "minecraft:minecart" => &[][..],
        "minecraft:chest_minecart" => CHEST,
        "minecraft:furnace_minecart" => FURNACE,
        _ => return None,
    };
    let mut out = Compound::new();
    for &name in COMMON.iter().chain(specific) {
        if let Some(t) = data.get(&name.into()) {
            let valid = match name {
                "Items" => valid_items(t),
                "LootTable" => {
                    matches!(t,Tag::String(s) if mod_api::Identifier::parse(&s.to_string_lossy()).is_ok())
                }
                "LootTableSeed" => matches!(t, Tag::Long(_)),
                "Fuel" => matches!(t, Tag::Short(_)),
                "PushX" | "PushZ" => matches!(t,Tag::Double(n) if f64::from_bits(*n).is_finite()),
                "DisplayOffset" => matches!(t, Tag::Int(_)),
                "DisplayState" => matches!(t, Tag::Compound(_)),
                "CustomName" => matches!(t, Tag::String(_) | Tag::Compound(_) | Tag::List(_)),
                _ => false,
            };
            if !valid {
                return None;
            }
            out.insert(name.into(), t.clone());
        }
    }
    if out.contains_key(&"Items".into()) && out.contains_key(&"LootTable".into()) {
        return None;
    }
    Some(out)
}
fn valid_items(tag: &Tag) -> bool {
    let Tag::List(list) = tag else {
        return false;
    };
    let mut slots = HashSet::new();
    list.len() <= 27
        && list.iter().all(|it| {
            let Tag::Compound(c) = it else {
                return false;
            };
            let s = match c.get(&"Slot".into()) {
                Some(Tag::Byte(s)) => i32::from(*s),
                Some(Tag::Int(s)) => *s,
                _ => return false,
            };
            (0..27).contains(&s) && slots.insert(s)
        })
}
pub(super) fn source(h: &mut dyn ServerHost, cart: EntityRef, kind: &str) -> Option<Compound> {
    choose(&cart.nbt(h)?, kind)
}
pub(super) fn plan(data: &Compound, kind: &str) -> Result<Compound, String> {
    match data.get(&"NativeCart".into()) {
        None => Ok(Compound::new()), // compatible with previously captured items
        Some(Tag::Compound(d)) => {
            choose(d, kind).ok_or_else(|| "The minecart's cargo data is damaged".into())
        }
        _ => Err("The minecart's cargo data is damaged".into()),
    }
}
pub(super) fn check(
    h: &mut dyn ServerHost,
    cart: EntityRef,
    kind: &str,
    wanted: &Compound,
) -> bool {
    wanted.is_empty() || source(h, cart, kind).as_ref() == Some(wanted)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preserves_chest_payload_without_copying_identity_or_passenger_tree() {
        let d = Compound::from_iter([
            ("UUID".into(), Tag::IntArray(vec![0, 0, 0, 1])),
            ("Pos".into(), Tag::List(vec![Tag::Double(0)])),
            (
                "Passengers".into(),
                Tag::List(vec![Tag::Compound(Compound::new())]),
            ),
            (
                "Items".into(),
                Tag::List(vec![Tag::Compound(Compound::from_iter([
                    ("Slot".into(), Tag::Byte(5)),
                    ("id".into(), Tag::String("minecraft:amethyst_shard".into())),
                    ("count".into(), Tag::Int(7)),
                ]))]),
            ),
        ]);
        let got = choose(&d, "minecraft:chest_minecart").unwrap();
        assert_eq!(got.len(), 1);
        assert_eq!(got.get(&"Items".into()), d.get(&"Items".into()));
        assert!(choose(&d, "minecraft:minecart").unwrap().is_empty());
        assert!(choose(&d, "minecraft:command_block_minecart").is_none());
    }
    #[test]
    fn ambiguous_contents_and_duplicate_slots_are_not_enqueued() {
        let mut d = Compound::from_iter([
            ("Items".into(), Tag::List(vec![])),
            (
                "LootTable".into(),
                Tag::String("minecraft:chests/simple_dungeon".into()),
            ),
        ]);
        assert!(choose(&d, "minecraft:chest_minecart").is_none());
        d.remove(&"LootTable".into());
        assert!(choose(&d, "minecraft:chest_minecart").is_some());
        let row = Tag::Compound(Compound::from_iter([("Slot".into(), Tag::Byte(5))]));
        d.insert("Items".into(), Tag::List(vec![row.clone(), row]));
        assert!(choose(&d, "minecraft:chest_minecart").is_none());
    }
}
