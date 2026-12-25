//! Игровой картонный меч Create 6.0.10. MIT: CardboardSwordItem,
//! CardboardSwordItemRenderer, AllToolMaterials, AllItems, AllSoundEvents.
use mod_api::{
    ActiveEffect, AnvilUpdateEvent, Flow, Host, HostSide, ItemPart, ItemStack,
    OnLeftClickEntityEvent, ServerHost,
};
use mod_api::{EntityReach, Hand, IsPrimaryItemForEvent, SoundSource, Tag};

const ID: &str = "create:cardboard_sword";
const BONK: &str = "create:cardboard_bonk";
const KNOCKBACK: &str = "minecraft:knockback";

pub(crate) fn register(r: &mut dyn mod_api::Registrar) {
    let key = r.item_key(ID);
    r.item_part(key, Sword);
}

fn is_sword(h: &dyn Host, stack: &ItemStack) -> bool {
    stack.item().id(h) == ID
}

// Versions before 1.21.5 wrap the levels in a "levels" key.
fn enchants(h: &dyn Host, stack: &ItemStack, component: &str) -> mod_api::Compound {
    match crate::filters::comp_of(h, stack, component) {
        Some(Tag::Compound(c)) => match c.get(&"levels".into()) {
            Some(Tag::Compound(levels)) => levels.clone(),
            _ => c,
        },
        _ => mod_api::Compound::default(),
    }
}

fn strength(attr: f64, enchant: i32, sprinting: bool, charged: f32) -> f64 {
    // Cast the base to float first, just as in CardboardSwordItem.
    let mut value = (attr + 2.) as f32 + enchant as f32;
    if sprinting && charged > 0.9 {
        value += 1.0;
    }
    f64::from(value)
}

fn incidental_slowness(kind: &str) -> bool {
    // Creature or misc living rows of Horizon 26.3's entity type registry.
    // Only a living handle ever reaches this check. Do not apply to players,
    // water/ambient creatures or hostiles. The SDK does not expose category.
    matches!(
        kind.strip_prefix("minecraft:"),
        Some(
            "allay"
                | "armadillo"
                | "armor_stand"
                | "bee"
                | "camel"
                | "cat"
                | "chicken"
                | "copper_golem"
                | "cow"
                | "donkey"
                | "fox"
                | "frog"
                | "happy_ghast"
                | "goat"
                | "horse"
                | "iron_golem"
                | "llama"
                | "mannequin"
                | "mooshroom"
                | "mule"
                | "ocelot"
                | "panda"
                | "parrot"
                | "pig"
                | "polar_bear"
                | "rabbit"
                | "sheep"
                | "skeleton_horse"
                | "sniffer"
                | "snow_golem"
                | "strider"
                | "tadpole"
                | "trader_llama"
                | "turtle"
                | "villager"
                | "wandering_trader"
                | "wolf"
        )
    )
}

struct Sword;
#[mod_api::horizon_part]
impl ItemPart for Sword {
    fn is_primary_item_for(&self, _: &dyn Host, e: &mut IsPrimaryItemForEvent<'_>) {
        e.primary = e.enchantment == KNOCKBACK;
    }

    fn on_left_click_entity(
        &self,
        h: &mut dyn ServerHost,
        e: &mut OnLeftClickEntityEvent<'_>,
    ) -> Flow {
        if h.entity_type_in_tag(e.kind, "minecraft:arthropod") {
            return Flow::Continue;
        }
        let Some(target) = u32::try_from(e.entity).ok().and_then(|id| h.entity(id)) else {
            return Flow::Continue;
        };
        let Some(victim) = h.living(target) else {
            return Flow::Continue;
        };
        let Some(attacker) = h.player(e.player) else {
            return Flow::Cancel;
        };
        // The native guest hook can arrive ahead of its normal hit-processing
        // checks. Respect existing reach, level, spectator and PvP authority.
        if attacker.is_spectator(&*h) != Some(false)
            || attacker.within_entity_reach(&*h, target, EntityReach::Attack) != Some(true)
            || attacker
                .level(&*h)
                .zip(target.level(&*h))
                .is_none_or(|(a, b)| a != b)
        {
            return Flow::Cancel;
        }
        if e.kind == "minecraft:player"
            && target.uuid(h).and_then(|id| h.player(id)).is_none_or(|p| {
                attacker.can_harm(&*h, p) != Some(true) || p.is_spectator(&*h) != Some(false)
            })
        {
            return Flow::Cancel;
        }
        let who = attacker.entity();
        let _ = who.play_sound(h, BONK, 0.75, 1.85);
        let level = match enchants(&*h, e.stack, "minecraft:enchantments").get(&KNOCKBACK.into()) {
            Some(Tag::Int(n)) => (*n).clamp(0, 255),
            _ => 0,
        };
        let attr = h
            .living(who)
            .and_then(|p| p.attribute_value(&*h, "minecraft:attack_knockback"))
            .unwrap_or_default();
        let amount = strength(
            attr,
            level,
            who.is_sprinting(&*h).unwrap_or(false),
            attacker.attack_strength_scale(&*h, 0.5).unwrap_or_default(),
        );
        if amount > 0.0 {
            let _ = target.stop_riding(h);
            if let Some([yaw, _]) = who.rotation(&*h) {
                let (sin, cos) = f64::from(yaw).to_radians().sin_cos();
                crate::potato::knockback(h, target, amount * 0.5, sin, -cos);
            }
            if incidental_slowness(e.kind) {
                if let Some(slow) = h.effect_key("minecraft:slowness") {
                    let _ =
                        victim.add_effect(h, &ActiveEffect::new(slow, 60, 9, true, false, false));
                }
            }
            if let Some([x, y, z]) = who.velocity(&*h) {
                let _ = attacker.set_velocity(h, [x * 0.6, y, z * 0.6]);
            }
        }
        Flow::Cancel
    }
}

pub(crate) fn left_click(h: &mut dyn ServerHost, e: &mod_api::LeftClickBlockEvent) {
    let Some(p) = h.players().acting_player() else {
        return;
    };
    let Some(hand) = h
        .living(p.entity())
        .and_then(|l| l.hand_item(&*h, Hand::Main))
    else {
        return;
    };
    if !is_sword(&*h, &hand) {
        return;
    }
    if let Some(level) = p.level(&*h) {
        let _ = level.play_sound(
            h,
            BONK,
            e.pos.map(|i| f64::from(i) + 0.5),
            SoundSource::Players,
            0.5,
            1.85,
        );
    }
}

pub(crate) fn anvil(h: HostSide<'_>, e: &mut AnvilUpdateEvent<'_>) -> Flow {
    let h: &dyn Host = match &h {
        HostSide::Client(c) => &**c,
        HostSide::Server(s) => &**s,
    };
    if !is_sword(h, &e.update.left) {
        return Flow::Continue;
    }
    let Some(right) = &e.update.right else {
        return Flow::Continue;
    };
    let comp = if right.item().id(h) == "minecraft:enchanted_book" {
        "minecraft:stored_enchantments"
    } else {
        "minecraft:enchantments"
    };
    // A mixed book is refused whole, even when it also contains Knockback.
    if enchants(h, right, comp)
        .keys()
        .any(|id| id.to_string_lossy() != KNOCKBACK)
    {
        return Flow::Cancel;
    }
    Flow::Continue
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sprint_bonus_threshold_and_enchantment_apply_before_halving() {
        assert_eq!(strength(0., 0, false, 1.) * 0.5, 1.0);
        assert_eq!(strength(1., 2, true, 0.9) * 0.5, 2.5);
        assert_eq!(strength(1., 2, true, 0.91) * 0.5, 3.0);
        assert_eq!(strength(1., 2, false, 1.) * 0.5, 2.5);
    }
    #[test]
    fn slowness_only_for_creature_and_misc_but_not_players() {
        for yes in [
            "minecraft:pig",
            "minecraft:iron_golem",
            "minecraft:villager",
        ] {
            assert!(incidental_slowness(yes));
        }
        for no in [
            "minecraft:player",
            "minecraft:zombie",
            "minecraft:bat",
            "minecraft:cod",
            "other:pig",
        ] {
            assert!(!incidental_slowness(no));
        }
    }
}
