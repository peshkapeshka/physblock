//! Create 6.0.10 (MIT), ManualApplicationRecipe.manualApplicationRecipesApplyInWorld.
//! Match the eight original determinate in-world applications, using the installed raw
//! recipes and tags shared with the deployer. Do not treat an inventory craft as a click.
use crate::{
    advancements::{Builtin, award},
    kinetics::{block_of, prop},
};
use mod_api::{
    BlockClick, BlockState, BlockUpdateFlags, Host, HostSide, HostTransaction, InteractionResult,
    ItemPlace, ItemResource, ItemStack, LevelRef, PlayerRef, ServerHost, SoundSource,
};
use std::cell::Cell;

pub(crate) const KIND: &str = "create:item_application";

fn original(id: &str) -> Option<(&'static str, Option<Builtin>)> {
    let (out, advancement) = match id {
        "create:item_application/andesite_casing_from_log"
        | "create:item_application/andesite_casing_from_wood" => {
            ("create:andesite_casing", Some(Builtin::AndesiteCasing))
        }
        "create:item_application/brass_casing_from_log"
        | "create:item_application/brass_casing_from_wood" => {
            ("create:brass_casing", Some(Builtin::BrassCasing))
        }
        "create:item_application/copper_casing_from_log"
        | "create:item_application/copper_casing_from_wood" => {
            ("create:copper_casing", Some(Builtin::CopperCasing))
        }
        "create:item_application/railway_casing" => {
            ("create:railway_casing", Some(Builtin::TrainCasing))
        }
        "create:item_application/bound_cardboard_inworld" => ("create:bound_cardboard_block", None),
        _ => return None,
    };
    Some((out, advancement))
}

struct Application {
    old: BlockState,
    new: BlockState,
    keep: bool,
    award: Option<Builtin>,
}

fn carry_properties(from: &str, default: &str, mut valid: impl FnMut(&str) -> bool) -> String {
    let Some((_, props)) = default.split_once('[') else {
        return default.to_owned();
    };
    let mut set = default.to_owned();
    for (key, _) in props
        .trim_end_matches(']')
        .split(',')
        .filter_map(|p| p.split_once('='))
    {
        if let Some(value) = prop(from, key) {
            let candidate = crate::plotsrv::with_prop(&set, key, value);
            if valid(&candidate) {
                set = candidate;
            }
        }
    }
    set
}

fn find(h: &dyn Host, old: BlockState, held: &ItemStack) -> Option<Application> {
    let input = ItemStack::of(h.block_item(old.block())?);
    let old_text = h.block_state_string(old)?;
    if block_of(&old_text) == "minecraft:air" {
        return None;
    }
    for r in h.recipes_of_type(KIND).iter() {
        // Create's own, and those of the added mods: their result is the block to place.
        let added = r.id.strip_prefix("loconautics:").and_then(|_| r.json.get("results")?.get(0)?.get("id")?.as_str());
        let Some((out_id, advancement)) = original(&r.id).or_else(|| Some((added?, None))) else {
            continue;
        };
        let Some(ings) = r.json.get("ingredients").and_then(|v| v.as_array()) else {
            continue;
        };
        let [source, apply] = ings.as_slice() else {
            continue;
        };
        if ![(source, &input), (apply, held)]
            .into_iter()
            .all(|(ing, stack)| {
                h.recipe_ingredient(&ing.to_string())
                    .ok()
                    .flatten()
                    .is_some_and(|i| i.test(h, stack))
            })
        {
            continue;
        }
        let Some(outputs) = r.json.get("results").and_then(|v| v.as_array()) else {
            continue;
        };
        let [output] = outputs.as_slice() else {
            continue;
        };
        if output
            .get("chance")
            .is_some_and(|c| c.as_f64() != Some(1.0))
        {
            continue;
        }
        let Some(s) = h.recipe_result(&output.to_string()).ok().flatten() else {
            continue;
        };
        if s.count() != 1 || s.item().id(h) != out_id || s.components().is_some() {
            continue;
        }
        let Some(default) = h
            .item_block(s.item())
            .and_then(|b| h.block_state_default(b))
        else {
            continue;
        };
        let Some(default_text) = h.block_state_string(default) else {
            continue;
        };
        if block_of(&default_text) != out_id {
            continue;
        }
        let state = carry_properties(&old_text, &default_text, |s| h.block_state_id(s).is_some());
        let Some(new) = h.block_state_id(&state) else {
            continue;
        };
        if new != old {
            return Some(Application {
                old,
                new,
                keep: r
                    .json
                    .get("keep_held_item")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false),
                award: advancement,
            });
        }
    }
    None
}

// The SDK's ordinary LevelRef::set_block is eager. The argument here is deliberately
// the unchanged current state, so without the corresponding narrow native mixin
// this path fails closed; only that exact synchronous request may journal a write.
#[derive(Clone, Copy)]
struct Request {
    level: LevelRef,
    pos: [i32; 3],
    old: BlockState,
    new: BlockState,
}

thread_local! {
    static PENDING: Cell<Option<Request>> = const { Cell::new(None) };
}

pub fn take_native(level: LevelRef, pos: [i32; 3], old: BlockState) -> Option<BlockState> {
    PENDING.with(|p| {
        let r = p
            .get()
            .filter(|r| r.level == level && r.pos == pos && r.old == old)?;
        p.set(None);
        Some(r.new)
    })
}

fn stage(h: &mut dyn ServerHost, r: Request) -> bool {
    if PENDING.with(|p| {
        if p.get().is_some() {
            return false;
        }
        p.set(Some(r));
        true
    }) != true
    {
        return false;
    }
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            PENDING.with(|p| p.set(None));
        }
    }
    let _reset = Reset;
    r.level.set_block(h, r.pos, r.old, BlockUpdateFlags::NONE) == Ok(true)
        && PENDING.with(|p| p.get().is_none())
}

fn player_level(h: &dyn Host, click: BlockClick<'_>) -> Option<(PlayerRef, LevelRef)> {
    if crate::plot::in_area(click.pos[0], click.pos[2]) {
        return None;
    }
    let p = h.player(click.player)?;
    if p.entity().id() != u32::try_from(click.player_entity_id).ok()?
        || p.may_build(h) != Some(true)
        || p.is_spectator(h) != Some(false)
    {
        return None;
    }
    let l = p.entity().level(h)?;
    (l.dimension_id() == click.dimension.key().id()).then_some((p, l))
}

fn do_apply(
    h: &mut dyn ServerHost,
    click: BlockClick<'_>,
    p: PlayerRef,
    l: LevelRef,
    a: Application,
    held: &ItemStack,
) -> Option<InteractionResult> {
    let has = |name: &str| {
        let patch = held.components().map(|c| c.as_nbt());
        if patch.is_some_and(|c| c.contains_key(&format!("!{name}").as_str().into())) {
            false
        } else {
            patch.is_some_and(|c| c.contains_key(&name.into()))
                || h.item_default_component(held.item(), name).is_some()
        }
    };
    let keep = a.keep || p.is_creative(&*h)? || has("minecraft:unbreakable");
    // The original eight applications all have non-damageable consumables and
    // no container remainder. An altered tag might add a tool: refuse rather
    // than taking it whole or pretending to apply its break/enchantment rules.
    if !keep && has("minecraft:max_damage") {
        return Some(InteractionResult::Fail);
    }
    let remainder = (!keep).then(|| h.item_crafting_remainder(held)).flatten();
    if remainder.is_some() && held.count() != 1 {
        return Some(InteractionResult::Fail);
    }
    let hand = ItemPlace::PlayerHand {
        player: p.uuid(),
        hand: click.hand,
    };
    let result = h.transaction(|h, tx| {
        if hand.stack(h).as_ref() != Some(held) || l.block_state(h, click.pos) != Some(a.old) {
            return Err(());
        }
        if !keep && hand.extract(h, tx, &ItemResource::of(held), 1) != 1 {
            return Err(());
        }
        if let Some(s) = remainder
            && hand.insert(h, tx, &ItemResource::of(&s), s.count()) != s.count()
        {
            return Err(());
        }
        stage(
            h,
            Request {
                level: l,
                pos: click.pos,
                old: a.old,
                new: a.new,
            },
        )
        .then_some(())
        .ok_or(())
    });
    if result.is_err() || l.block_state(&*h, click.pos) != Some(a.new) {
        return Some(InteractionResult::Fail);
    }
    let _ = l.play_sound(
        h,
        "minecraft:block.copper.break",
        click.pos.map(|v| f64::from(v) + 0.5),
        SoundSource::Players,
        1.0,
        1.45,
    );
    if let Some(event) = a.award {
        award(h, p, event);
    }
    Some(InteractionResult::Success)
}

pub(crate) fn click(host: &mut HostSide<'_>, click: BlockClick<'_>) -> Option<InteractionResult> {
    let h: &dyn Host = match host {
        HostSide::Client(h) => &**h,
        HostSide::Server(h) => &**h,
    };
    let held = click.stack?;
    let (p, l) = player_level(h, click)?;
    let a = find(h, l.block_state(h, click.pos)?, held)?;
    if matches!(host, HostSide::Server(_))
        && crate::railway::train::journal::guarded(click.dimension.key().id(), click.pos.into())
    {
        return Some(InteractionResult::Fail);
    }
    match host {
        HostSide::Client(_) => Some(InteractionResult::Success),
        HostSide::Server(h) => do_apply(&mut **h, click, p, l, a, held),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copies_only_shared_legal_properties() {
        assert_eq!(
            carry_properties(
                "create:cardboard_block[axis=z,decoy=true]",
                "create:bound_cardboard_block[axis=x]",
                |s| s.ends_with("[axis=z]")
            ),
            "create:bound_cardboard_block[axis=z]"
        );
        assert_eq!(
            carry_properties(
                "minecraft:stripped_oak_log[axis=y]",
                "create:andesite_casing",
                |_| false
            ),
            "create:andesite_casing"
        );
        assert_eq!(
            carry_properties("t:log[axis=y]", "t:panel[axis=x]", |_| false),
            "t:panel[axis=x]"
        );
    }

    #[test]
    fn only_original_recipe_ids_are_recognized() {
        assert!(original("create:deploying/andesite_casing_from_log").is_none());
        assert!(original("create:item_application/other").is_none());
        assert!(
            original("create:item_application/bound_cardboard_inworld")
                .unwrap()
                .1
                .is_none()
        );
        assert_eq!(
            original("create:item_application/railway_casing")
                .unwrap()
                .1,
            Some(Builtin::TrainCasing)
        );
    }
}
