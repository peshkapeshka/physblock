//! Create 6.0.10 (MIT): OpenEndedPipe, OpenPipeEffectHandler, WaterEffectHandler,
//! LavaEffectHandler, MilkEffectHandler, TeaEffectHandler, PotionEffectHandler,
//! FluidReactions.handlePipeSpillCollisionFallback. Что делает жидкость, вытекая из
//! открытого конца трубы.
use crate::fluids::{open_space, same};
use crate::material_fluids::{self, CHOCOLATE, HONEY, TEA};
use crate::material_potions::{self, Kind};
use crate::transport::state_at;

use super::*;
use mod_api::{ActiveEffect, LivingRef, SoundSource};

fn all() -> BlockUpdateFlags {
    BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS
}

/// `provideFluidToSpace(simulate = true)`. Чужая жидкость в клетке вступает в реакцию.
pub(crate) fn accepts(host: &mut dyn ServerHost, level: LevelRef, p: IVec3, fluid: &Kind) -> bool {
    if !open_space(&*host, level, p) {
        return false;
    }
    if !material_fluids::is_placeable(fluid.id()) {
        return true;
    }
    if let Some(fs) = level.fluid_state(&*host, p.to_array()).filter(|f| !f.is_empty()) {
        let world = fs.fluid.id(&*host);
        if !same(&*host, &world, fluid.id()) {
            if let Some(state) = spill(fluid.id(), &world, fs.source).and_then(|s| host.block_state_id(s)) {
                let _ = level.set_block(host, p.to_array(), state, all());
            }
            return false;
        }
        if fs.source {
            return false;
        }
    }
    kinetics::prop(&state_at(&*host, level, p), "waterlogged").is_none() || same(&*host, fluid.id(), "minecraft:water")
}

/// Во что превращается клетка с жидкостью `world`, на которую льют `pipe`.
fn spill(pipe: &str, world: &str, source: bool) -> Option<&'static str> {
    let stone = |id: &str| match id {
        HONEY | "create:flowing_honey" => Some("create:limestone"),
        CHOCOLATE | "create:flowing_chocolate" => Some("create:scoria"),
        _ => None,
    };
    let lava = matches!(world, "minecraft:lava" | "minecraft:flowing_lava");
    let water = matches!(world, "minecraft:water" | "minecraft:flowing_water");
    match pipe {
        "minecraft:water" if lava => Some(if source { "minecraft:obsidian" } else { "minecraft:cobblestone" }),
        "minecraft:lava" if water => Some(if source { "minecraft:stone" } else { "minecraft:cobblestone" }),
        "minecraft:lava" => stone(world),
        _ if lava && !source => stone(pipe),
        _ => None,
    }
}

/// `FluidReactions.handlePipeFlowCollision`: две жидкости встретились в трубе. Она ломается, на
/// её месте — камень, если это лава с водой, мёдом или шоколадом.
pub(crate) fn clash(host: &mut dyn ServerHost, level: LevelRef, p: IVec3, a: &Kind, b: &Kind) {
    crate::advancements::machine_event(&*host, level, p.to_array(), crate::advancements::Builtin::CrossStreams);
    let _ = level.destroy_block(host, p.to_array(), true, None, false);
    if let Some(id) = clash_state(a.id(), b.id()).and_then(|s| host.block_state_id(s)) {
        let _ = level.set_block(host, p.to_array(), id, all());
    }
}
fn clash_state(a: &str, b: &str) -> Option<&'static str> {
    const LAVA: &str = "minecraft:lava";
    let other = if a == LAVA { b } else if b == LAVA { a } else { return None };
    match other {
        "minecraft:water" => Some("minecraft:cobblestone"),
        // `getLavaInteraction` — те же камни, что у вылитой лавы.
        o => spill(LAVA, o, false),
    }
}

/// `provideFluidToSpace(simulate = false)`: вылить полный буфер в мир. true — буфер пуст.
pub(crate) fn provide(host: &mut dyn ServerHost, level: LevelRef, p: IVec3, fluid: &Kind) -> bool {
    if !accepts(host, level, p, fluid) {
        return false;
    }
    if !material_fluids::is_placeable(fluid.id()) {
        return true;
    }
    if !cfg::PIPES_PLACE_FLUID_SOURCE_BLOCKS.get() {
        return true;
    }
    let water = same(&*host, fluid.id(), "minecraft:water");
    if water && level.dimension_type(&*host).is_some_and(|d| d.water_evaporates) {
        let pitch = 2.6 + (crate::fx::rand() - crate::fx::rand()) as f32 * 0.8;
        let _ = level.play_sound(host, "minecraft:block.fire.extinguish", p.as_dvec3().to_array(), SoundSource::Blocks, 0.5, pitch);
        return true;
    }
    let s = state_at(&*host, level, p);
    let new = if kinetics::prop(&s, "waterlogged").is_some() { plotsrv::with_prop(&s, "waterlogged", "true") } else { fluid.id().to_owned() };
    host.block_state_id(&new).is_some_and(|id| level.set_block(host, p.to_array(), id, all()) == Ok(true))
}

pub(crate) fn has_effect(host: &dyn Host, fluid: &Kind) -> bool {
    let id = fluid.id();
    matches!(id, "minecraft:water" | "minecraft:lava" | TEA | material_potions::POTION) || id == material_fluids::milk(host)
}

/// `OpenPipeEffectHandler.apply` в `OpenEndedPipe.aoe`: клетка конца и одна под ней (две, если
/// труба смотрит вниз).
pub(crate) fn apply(host: &mut dyn ServerHost, level: LevelRef, p: IVec3, down: bool, fluid: &Kind) {
    let potion = fluid.id() == material_potions::POTION;
    if !potion && level.game_time(&*host).unwrap_or(1) % 5 != 0 {
        return;
    }
    let lo = p - IVec3::Y * if down { 2 } else { 1 };
    let hi = p + IVec3::ONE;
    let found = crate::plotent::Grid::at(&*host, level, p).entities(&*host, level, lo.as_dvec3(), hi.as_dvec3());
    match fluid.id() {
        "minecraft:water" => {
            for e in found {
                if e.is_on_fire(&*host) == Some(true) {
                    let _ = e.clear_fire(host);
                }
            }
            // `BlockPos.betweenClosedStream(AABB)` берёт и клетки верхней границы.
            for x in lo.x..=hi.x {
                for y in lo.y..=hi.y {
                    for z in lo.z..=hi.z {
                        dowse(host, level, IVec3::new(x, y, z));
                    }
                }
            }
        }
        "minecraft:lava" => {
            for e in found {
                if e.fire_immune(&*host) == Some(false) && e.fire_ticks(&*host).unwrap_or(0) < 60 {
                    let _ = e.set_remaining_fire_ticks(host, 60);
                }
            }
        }
        TEA => {
            let Some(haste) = host.effect_key("minecraft:haste") else { return };
            for e in affected(&*host, found) {
                let _ = e.add_effect(host, &ActiveEffect::new(haste, 21, 0, false, false, false));
            }
        }
        material_potions::POTION => {
            let effects = material_potions::effects(fluid);
            for e in affected(&*host, found) {
                for effect in &effects {
                    give(host, e, effect);
                }
            }
        }
        _ => {
            for e in affected(&*host, found) {
                let _ = e.remove_all_effects(host);
            }
        }
    }
}

/// `LivingEntity.isAffectedByPotions`.
fn affected(host: &dyn Host, found: Vec<EntityRef>) -> Vec<LivingRef> {
    found
        .into_iter()
        .filter(|e| e.kind(host).is_some_and(|k| k.id(host).to_string() != "minecraft:armor_stand"))
        .filter_map(|e| host.living(e))
        .filter(|e| e.health(host).is_some_and(|h| h > 0.0))
        .collect()
}

/// Мгновенный эффект вполсилы (`applyInstantenousEffect(…, 0.5)`): (лечит, сколько).
fn instant(id: &str, amp: i32, inverted: bool) -> Option<(bool, f32)> {
    let heals = match id {
        "minecraft:instant_health" => true,
        "minecraft:instant_damage" => false,
        _ => return None,
    } != inverted;
    let base = if heals { 4i64 } else { 6 } << amp.clamp(0, 32);
    Some((heals, (0.5 * base as f64 + 0.5).floor() as f32))
}

fn give(host: &mut dyn ServerHost, e: LivingRef, effect: &(String, i32, i32, bool, bool, bool)) {
    let (id, ticks, amp, ambient, visible, icon) = effect;
    let ent = e.entity();
    let kind = ent.kind(&*host).map(|k| k.id(&*host).to_string()).unwrap_or_default();
    let inverted = host.entity_type_in_tag(&kind, "minecraft:inverted_healing_and_harm");
    match instant(id, *amp, inverted) {
        Some((true, n)) => {
            let _ = e.heal(host, n);
        }
        Some((false, n)) => {
            let _ = ent.hurt(host, "minecraft:magic", n, None, None);
        }
        None => {
            if let Some(key) = host.effect_key(id) {
                let _ = e.add_effect(host, &ActiveEffect::new(key, *ticks, *amp, *ambient, *visible, *icon));
            }
        }
    }
}

/// `WaterEffectHandler.dowseFire`.
fn dowse(host: &mut dyn ServerHost, level: LevelRef, p: IVec3) {
    let Some(block) = level.block_state(&*host, p.to_array()).map(|s| s.block()) else { return };
    let tagged = |host: &dyn Host, tag: &str| host.block_in_tag(block, tag) == Some(true);
    if tagged(&*host, "minecraft:fire") {
        let _ = level.remove_block(host, p.to_array(), false);
        return;
    }
    let s = state_at(&*host, level, p);
    if kinetics::prop(&s, "lit") != Some("true") {
        return;
    }
    let candle = tagged(&*host, "minecraft:candles") || tagged(&*host, "minecraft:candle_cakes");
    if !candle && !tagged(&*host, "minecraft:campfires") {
        return;
    }
    if candle {
        let _ = level.play_sound(host, "minecraft:block.candle.extinguish", (p.as_dvec3() + 0.5).to_array(), SoundSource::Blocks, 1.0, 1.0);
    } else {
        let _ = level.level_event(host, 1009, p.to_array(), 0);
    }
    if let Some(id) = host.block_state_id(&plotsrv::with_prop(&s, "lit", "false")) {
        let _ = level.set_block(host, p.to_array(), id, all());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spills_match_fluid_reactions() {
        assert_eq!(spill("minecraft:water", "minecraft:lava", true), Some("minecraft:obsidian"));
        assert_eq!(spill("minecraft:water", "minecraft:flowing_lava", false), Some("minecraft:cobblestone"));
        assert_eq!(spill("minecraft:lava", "minecraft:water", true), Some("minecraft:stone"));
        assert_eq!(spill("minecraft:lava", "minecraft:flowing_water", false), Some("minecraft:cobblestone"));
        assert_eq!(spill("minecraft:lava", "create:flowing_honey", false), Some("create:limestone"));
        assert_eq!(spill(CHOCOLATE, "minecraft:flowing_lava", false), Some("create:scoria"));
        assert_eq!(spill(HONEY, "minecraft:lava", true), None);
        assert_eq!(spill("minecraft:water", HONEY, true), None);
    }

    #[test]
    fn streams_meeting_in_a_pipe_turn_to_stone_only_with_lava() {
        assert_eq!(clash_state("minecraft:water", "minecraft:lava"), Some("minecraft:cobblestone"));
        assert_eq!(clash_state("minecraft:lava", "minecraft:water"), Some("minecraft:cobblestone"));
        assert_eq!(clash_state(HONEY, "minecraft:lava"), Some("create:limestone"));
        assert_eq!(clash_state("minecraft:lava", CHOCOLATE), Some("create:scoria"));
        assert_eq!(clash_state("minecraft:lava", TEA), None);
        assert_eq!(clash_state("minecraft:water", HONEY), None);
    }

    #[test]
    fn instant_effects_are_halved_and_inverted_for_undead() {
        assert_eq!(instant("minecraft:instant_health", 0, false), Some((true, 2.0)));
        assert_eq!(instant("minecraft:instant_health", 1, true), Some((false, 6.0)));
        assert_eq!(instant("minecraft:instant_damage", 1, false), Some((false, 6.0)));
        assert_eq!(instant("minecraft:instant_damage", 0, true), Some((true, 2.0)));
        assert_eq!(instant("minecraft:speed", 0, false), None);
    }
}
