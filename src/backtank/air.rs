//! Original integer component and the first Horizon port's compatibility alias.
//! Read without mutating; only a committed gameplay write converts an unambiguous old value.
use mod_api::{Compound, ItemStack, Tag};

pub(super) const ORIGINAL: &str = "create:banktank_air"; // AllDataComponents' actual wire name
pub(super) const OLD: &str = "create:backtank_air";
const NO_ORIGINAL: &str = "!create:banktank_air";
const NO_OLD: &str = "!create:backtank_air";

#[derive(Clone, Copy, PartialEq)]
enum Field {
    Inherit,
    Remove,
    Value(i32),
    Bad,
}
fn field(c: &Compound, key: &str, removed: &str) -> Field {
    match (c.get(&key.into()), c.get(&removed.into())) {
        (None, None) => Field::Inherit,
        (None, Some(Tag::Compound(empty))) if empty.is_empty() => Field::Remove,
        (Some(v), None) => {
            let n = match v {
                Tag::Int(n) => Some(*n),
                Tag::Byte(n) => Some(i32::from(*n)),
                Tag::Short(n) => Some(i32::from(*n)),
                Tag::Long(n) => i32::try_from(*n).ok(),
                _ => None,
            };
            n.filter(|n| *n >= 0).map(Field::Value).unwrap_or(Field::Bad)
        }
        _ => Field::Bad,
    }
}
/// None: malformed or competing claims; caller must not spend, refill or implicitly rewrite either.
pub(super) fn read(c: Option<&Compound>) -> Option<i32> {
    use Field::*;
    let Some(c) = c else { return Some(0) };
    match (field(c, ORIGINAL, NO_ORIGINAL), field(c, OLD, NO_OLD)) {
        (Inherit | Remove, Inherit | Remove) => Some(0),
        (Value(n), Inherit) | (Inherit, Value(n)) => Some(n),
        (Value(a), Value(b)) if a == b => Some(a),
        _ => None,
    }
}
pub(super) fn read_stack(s: &ItemStack) -> Option<i32> {
    read(s.components().map(|p| p.as_nbt()))
}
/// Caller supplies a private stack or draft. Preserve unrelated explicit removals and tags.
pub(super) fn store(s: &mut ItemStack, amount: i32) -> bool {
    if amount < 0 || read_stack(s).is_none() {
        return false;
    }
    let mut c = s.components().map(|p| p.as_nbt().clone()).unwrap_or_default();
    for k in [NO_ORIGINAL, OLD, NO_OLD] {
        c.remove(&k.into());
    }
    c.insert(ORIGINAL.into(), Tag::Int(amount));
    s.set_components(c).is_ok()
}

/// Merge the stored *non-air* patch with existing drop components. Object-side current air
/// wins only when its saved raw patch is unambiguous. Quarantine malformed/conflicting raw
/// pairs verbatim; do not normalize away either side of such a pair, even a removal marker.
pub(super) fn restore(stack: &mut ItemStack, placed: &Compound, current: i32) -> bool {
    if current < 0 || read_stack(stack).is_none() {
        return false;
    }
    let mut unrelated = placed.clone();
    for name in [ORIGINAL, OLD, NO_ORIGINAL, NO_OLD] {
        unrelated.remove(&name.into());
    }
    let mut draft = stack.clone();
    if draft.apply_components(&unrelated).is_err() {
        return false;
    }
    if read(Some(placed)).is_some() {
        // A distinct explicit claim attached by the loot producer is not a stale placement
        // snapshot. Adopt the BE amount only on a new stack or a matching explicit claim.
        if stack.components().is_some_and(|m| {
            [ORIGINAL, OLD, NO_ORIGINAL, NO_OLD]
                .iter()
                .any(|k| m.as_nbt().contains_key(&(*k).into()))
        }) && read_stack(stack) != Some(current)
        {
            return false;
        }
        if !store(&mut draft, current) {
            return false;
        }
    } else {
        // Do not overwrite a separate competing air claim already supplied by another source.
        let mut map = draft.components().map(|p| p.as_nbt().clone()).unwrap_or_default();
        for key in [ORIGINAL, OLD, NO_ORIGINAL, NO_OLD] {
            if let Some(existing) = map.get(&key.into()) {
                if placed.get(&key.into()) != Some(existing) {
                    return false;
                }
            }
        }
        for key in [ORIGINAL, OLD, NO_ORIGINAL, NO_OLD] {
            if let Some(v) = placed.get(&key.into()) {
                map.insert(key.into(), v.clone());
            }
        }
        if draft.set_components(map).is_err() {
            return false;
        }
    }
    *stack = draft;
    true
}

#[test]
fn legacy_air_does_not_override_a_conflicting_live_value() {
    let mut c = Compound::new();
    c.insert(OLD.into(),Tag::Int(350));
    assert_eq!(read(Some(&c)), Some(350));
    c.insert(ORIGINAL.into(),Tag::Int(349));
    assert_eq!(read(Some(&c)), None);
    c.remove(&OLD.into());
    assert_eq!(read(Some(&c)), Some(349));
}
