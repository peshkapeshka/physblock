//! Create 6.0.10 (MIT): ChromaticCompoundItem/Color, ShadowSteelItem, RefinedRadianceItem,
//! NoGravMagicalDohickyItem, CRecipes, AllDataComponents, and AllCreativeModeTabs exclusions.
use mod_api::{
    BlockState, ClientHost, ClipBlock, ClipFluid, Compound, 
    EntityRef, Flow, Heightmap, HostBlockStates, ItemBarEvent, ItemEntityRef, ItemStack,
    ItemTintSourceEvent, LevelRef, OnEntityItemUpdateEvent, ParticleKey, ParticleOptions,
    Registrar, ServerHost, Tag,
};
use crate::cfg;
use rapier3d_f64::glamx::DVec3;
use std::sync::OnceLock;

pub(crate) const TINT: &str = "physblock:chromatic_compound";
const CHROMATIC: &str = "create:chromatic_compound";
const SHADOW: &str = "create:shadow_steel";
const RADIANCE: &str = "create:refined_radiance";
pub(crate) const LIGHT: &str = "create:chromatic_compound_collecting_light";
static KEYS: OnceLock<[ParticleKey; 3]> = OnceLock::new();

pub(crate) fn register(r: &mut dyn Registrar) {
    for (id, part) in [
        (CHROMATIC, Legacy::Chromatic),
        (SHADOW, Legacy::Shadow),
        (RADIANCE, Legacy::Radiance),
    ] {
        let key = r.item_key(id);
        r.item_part(key, part);
    }
    let _ = KEYS.set([
        r.particle_key("minecraft:end_rod"),
        r.particle_key("minecraft:flash"),
        r.particle_key("minecraft:witch"),
    ]);
}

fn light(s: &ItemStack) -> i32 {
    match crate::package::own(s, LIGHT) {
        Some(Tag::Int(v)) => v.max(0),
        _ => 0,
    }
}
fn rgb_mix(a: u32, b: u32, t: f32) -> u32 {
    let t = t.clamp(0., 1.);
    [0u32, 8, 16]
        .into_iter()
        .map(|shift| {
            let x = ((a >> shift) & 255) as f32;
            let y = ((b >> shift) & 255) as f32;
            ((x + (y - x) * t) as u32) << shift
        })
        .sum()
}
pub(crate) fn tint(host: &dyn ClientHost, e: &mut ItemTintSourceEvent<'_>) {
    if e.source != TINT {
        return;
    }
    let yaw_time = host
        .local_player()
        .map(|p| {
            let p = p.entity();
            let yaw = p.rotation(host).map_or(0., |r| r[0]);
            let time = p
                .level(host)
                .and_then(|l| l.game_time(host))
                .unwrap_or_default();
            yaw.to_radians() + time as f32 / 10.
        })
        .unwrap_or_default();
    let pi = std::f32::consts::PI;
    let (a, b, t) = match e.config.get("layer") {
        Some(Tag::Int(0)) => (0x6e5773, 0x6b3074, yaw_time),
        Some(Tag::Int(1)) => (0xd45d79, 0x6e5773, yaw_time + pi),
        Some(Tag::Int(2)) => (0xea9085, 0xd45d79, yaw_time * 1.5 + pi),
        _ => return,
    };
    e.color = 0xff00_0000 | rgb_mix(a, b, (t.sin() + 1.) / 2.);
}

#[derive(Clone, Copy, PartialEq)]
enum Legacy {
    Chromatic,
    Shadow,
    Radiance,
}
#[mod_api::horizon_part]
impl mod_api::ItemPart for Legacy {
    fn item_bar(&self, _host: &dyn ClientHost, e: &mut ItemBarEvent<'_>) {
        if *self != Self::Chromatic {
            return;
        }
        let n = light(e.stack);
        *e.bar = (n > 0).then(|| {
            let progress = (n as f32 / cfg::LIGHT_SOURCE_COUNT_FOR_REFINED_RADIANCE.get() as f32).min(1.);
            (
                (13. * progress).round() as i32,
                rgb_mix(0x413c69, 0xffffff, progress),
            )
        });
    }
    fn on_entity_item_update(
        &self,
        host: &mut dyn ServerHost,
        e: &mut OnEntityItemUpdateEvent<'_>,
    ) -> Flow {
        let entity = e.item.entity();
        let (Some(level), Some(pos), Some(vel)) = (
            entity.level(host),
            entity.position(host),
            entity.velocity(host),
        ) else {
            return Flow::Continue;
        };
        let (at, motion) = (DVec3::from_array(pos), DVec3::from_array(vel));
        match self {
            Self::Chromatic => update(host, level, e.item, e.stack, at, motion),
            _ => {
                if entity.no_gravity(host) == Some(false) {
                    freeze_gravity(host, entity);
                }
                let chance = if *self == Self::Shadow {
                    (f64::from(e.stack.count()) - 10.).clamp((motion.y * 20.).clamp(5., 20.), 100.)
                        / 64.
                } else {
                    (f64::from(e.stack.count()) - 10.).clamp(5., 100.) / 64.
                };
                if crate::fx::rand() < chance {
                    particle(
                        host,
                        level,
                        0,
                        at + random_vec(0.5) * DVec3::new(1., 0., 1.),
                        DVec3::new(0., -0.1, 0.),
                    );
                }
            }
        }
        Flow::Continue
    }
}
fn random_vec(radius: f64) -> DVec3 {
    DVec3::from_array(std::array::from_fn(|_| {
        (crate::fx::rand() * 2. - 1.) * radius
    }))
}
fn particle(host: &mut dyn ServerHost, level: LevelRef, key: usize, at: DVec3, v: DVec3) {
    let Some(keys) = KEYS.get() else { return };
    let _ = level.send_particles(
        host,
        &ParticleOptions::simple(keys[key]),
        None,
        at.to_array(),
        v.to_array(),
        1.,
        0,
    );
}
fn flash(host: &mut dyn ServerHost, level: LevelRef, at: DVec3) {
    particle(host, level, 1, at, DVec3::ZERO);
    for _ in 0..20 {
        let v = DVec3::Y + random_vec(1.);
        particle(host, level, 2, at, v);
        particle(host, level, 0, at, v);
    }
}
fn freeze_gravity(host: &mut dyn ServerHost, entity: EntityRef) {
    let _ = entity.set_no_gravity(host, true);
}
fn just_created(
    host: &mut dyn ServerHost,
    creature: EntityRef,
    motion: DVec3,
    level: LevelRef,
    at: DVec3,
) {
    // Reload the ordinary vanilla age field; this clears despawn age, not pickup delay.
    let mut nbt = Compound::new();
    nbt.insert("Age".into(), Tag::Short(0));
    let _ = creature.merge_nbt(host, nbt);
    freeze_gravity(host, creature);
    let _ = creature.set_velocity(host, motion.to_array());
    let _ = creature.set_silent(host, true);
    flash(host, level, at);
}
fn in_void(y: f64, v: f64, min_y: i32) -> bool {
    let min = f64::from(min_y);
    y < min && y - v < min - 10.
}
fn can_eat(host: &dyn ServerHost, state: BlockState) -> bool {
    let facts = host.block_states();
    facts.light_emission(state).is_some_and(|v| v > 0)
        && facts.destroy_speed(state).is_some_and(|v| v != -1.)
        && host.block_key("minecraft:beacon") != Some(state.block())
}
fn beam(host: &dyn ServerHost, level: LevelRef, p: [i32; 3], min_y: i32) -> bool {
    // The bridge exposes saved Levels but not the transient beamSections.
    // Query only the same loaded column, never treat any beacon block as a beam.
    let Some(dim) = level.dimension().id(host) else {
        return false;
    };
    let [x, y, z] = p;
    let Some(top) = host
        .surface_heights(&dim, &[(x, z)], Heightmap::WorldSurface)
        .ok()
        .and_then(|v| v.first().copied().flatten())
    else {
        return false;
    };
    let y = y.min(top);
    if y <= min_y {
        return false;
    }
    let Some(entries) = level.block_entities(host, [x, min_y, z], [x + 1, y, z + 1]) else {
        return false;
    };
    let Some(at) = entries
        .into_iter()
        .filter(|a| a.id == "minecraft:beacon")
        .max_by_key(|a| a.pos[1])
        .map(|v| v.pos)
    else {
        return false;
    };
    let Some(nbt) = host.block_entity(level, at).and_then(|be| be.data(host)) else {
        return false;
    };
    if !matches!(nbt.get(&"Levels".into()),Some(Tag::Int(n)) if *n > 0)
        && !matches!(nbt.get(&"levels".into()),Some(Tag::Int(n)) if *n > 0)
    {
        return false;
    }
    // Fully sky-lit directly above the beacon excludes an opaque blocker at normal
    // settlement. No-light dimensions fall back to the native saved active flag.
    let above = [x, at[1] + 1, z];
    !level.dimension_type(host).is_some_and(|d| d.has_skylight)
        || level.brightness(host, mod_api::LightLayer::Sky, above) == Some(15)
}

fn update(
    host: &mut dyn ServerHost,
    level: LevelRef,
    item: ItemEntityRef,
    stack: &ItemStack,
    at: DVec3,
    motion: DVec3,
) {
    let (shadow, radiance) = (cfg::ENABLE_SHADOW_STEEL_RECIPE.get(), cfg::ENABLE_REFINED_RADIANCE_RECIPE.get());
    if !shadow && !radiance {
        return;
    }
    let Some((min_y, _)) = level.height(host) else {
        return;
    };
    let id = item.entity();
    if shadow && in_void(at.y, motion.y, min_y) {
        let Some(new) = crate::sawing::stack_of(host, SHADOW, stack.count()) else {
            return;
        };
        let fallen = id
            .nbt(host)
            .and_then(|n| {
                ["fall_distance", "FallDistance"]
                    .iter()
                    .find_map(|k| match n.get(&(*k).into()) {
                        Some(Tag::Double(v)) => Some(f64::from_bits(*v)),
                        Some(Tag::Float(v)) => Some(f64::from(f32::from_bits(*v))),
                        _ => None,
                    })
            })
            .filter(|f| f.is_finite())
            .unwrap_or_default();
        if item.set_stack(host, new) == Ok(true) {
            just_created(host, id, DVec3::Y * ((fallen + 3.) / 50.), level, at);
        }
        return;
    }
    if !radiance {
        return;
    }
    let n = light(stack);
    if crate::fx::rand() < f64::from(n) / (f64::from(cfg::LIGHT_SOURCE_COUNT_FOR_REFINED_RADIANCE.get()) + 20.) {
        let start = at + random_vec(3.);
        particle(
            host,
            level,
            0,
            start,
            (at - start).normalize_or_zero() * 0.2,
        );
    }
    // A collecting stack is limited to one. Only process exactly one charged compound,
    // even if a command or old save supplied an invalid overstack.
    if n >= cfg::LIGHT_SOURCE_COUNT_FOR_REFINED_RADIANCE.get() {
        let Some(new) = crate::sawing::stack_of(host, RADIANCE, 1) else {
            return;
        };
        if let Some(mut rest) = stack.clone().shrink(1) {
            crate::package::set_component(&mut rest, LIGHT, None);
            crate::package::set_component(&mut rest, "minecraft:max_stack_size", None);
            if let Ok(Some(fresh)) =
                level.spawn_item_with_motion(host, at.x, at.y, at.z, new, motion.to_array(), 0)
            {
                if item.set_stack(host, rest) == Ok(true) {
                    just_created(host, fresh, motion + DVec3::Y * 0.25, level, at);
                } else {
                    let _ = fresh.discard(host);
                }
            }
        } else if item.set_stack(host, new) == Ok(true) {
            just_created(host, id, motion + DVec3::Y * 0.25, level, at);
        }
        return;
    }

    let [x, y, z] = at.floor().to_array().map(|a| a as i32);
    if beam(host, level, [x, y, z], min_y) {
        let Some(new) = crate::sawing::stack_of(host, RADIANCE, stack.count()) else {
            return;
        };
        if item.set_stack(host, new) == Ok(true) {
            just_created(host, id, motion + DVec3::Y * 0.25, level, at);
        }
        return;
    }
    if crate::fx::rand() > 0.5 {
        return;
    }
    let target = (at + random_vec(3.)).floor().to_array().map(|a| a as i32);
    if crate::plot::in_area(target[0], target[2]) || !level.is_loaded(host, target) {
        return;
    }
    let Some(state) = level.block_state(host, target) else {
        return;
    };
    let source = state.block().id(host);
    let transport = matches!(
        source.as_str(),
        "create:depot" | "create:weighted_ejector" | "create:belt"
    );
    let filter = |h: &dyn ServerHost, s: &ItemStack| {
        h.item_block(s.item())
            .and_then(|b| h.block_state_default(b))
            .is_some_and(|s| can_eat(h, s))
    };
    if transport {
        if crate::transport::extract_peek(host, level, target.into(), None, &filter).is_none() {
            return;
        }
    } else if !can_eat(host, state) {
        return;
    }
    let end = target.map(|i| f64::from(i) + 0.5);
    let ray = level.clip(
        host,
        (at + DVec3::Y * 0.5).to_array(),
        end,
        ClipBlock::Collider,
        ClipFluid::None,
    );
    if !ray.is_some_and(|hit| !hit.world_border && hit.block == target) {
        return;
    }
    let mut charged = stack.clone();
    if charged.set_count(1).is_err() {
        return;
    }
    crate::package::set_component(&mut charged, LIGHT, Some(Tag::Int(n.saturating_add(1))));
    crate::package::set_component(&mut charged, "minecraft:max_stack_size", Some(Tag::Int(1)));
    if light(&charged) != n.saturating_add(1) {
        return;
    }

    // Reserve the target stack before destroying a source. A rejected source
    // write restores the input exactly and discards the uncommitted split.
    let mut fresh = None;
    if let Some(rest) = stack.clone().shrink(1) {
        let Ok(Some(e)) =
            level.spawn_item_with_motion(host, at.x, at.y, at.z, charged, motion.to_array(), 10)
        else {
            return;
        };
        if item.set_stack(host, rest) != Ok(true) {
            let _ = e.discard(host);
            return;
        }
        fresh = Some(e);
    } else if item.set_stack(host, charged) != Ok(true) {
        return;
    }
    let spent = if transport {
        crate::transport::extract_at(host, level, target.into(), None, 1, &filter).is_some()
    } else {
        // A spawn listener may have changed the target; only eat the chosen state.
        level.block_state(host, target) == Some(state)
            && matches!(
                level.destroy_block(host, target, false, None, false),
                Ok(Some(_))
            )
    };
    if !spent {
        let _ = item.set_stack(host, stack.clone());
        if let Some(e) = fresh {
            let _ = e.discard(host);
        }
    } else if fresh.is_none() {
        let _ = item.set_default_pickup_delay(host);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn void_requires_previous_y_below_ten_under_build_height() {
        let min = -64;
        assert!(!in_void(-64., -0.2, min));
        assert!(!in_void(-74., -0.2, min));
        assert!(in_void(-74.3, -0.2, min));
        assert!(in_void(-70., 5., min));
    }
    #[test]
    fn charge_color_preserves_source_rgb_endpoints() {
        assert_eq!(rgb_mix(0x413c69, 0xffffff, 0.), 0x413c69);
        assert_eq!(rgb_mix(0x413c69, 0xffffff, 1.), 0xffffff);
        assert_eq!(rgb_mix(0x413c69, 0xffffff, 0.5), 0xa09db4);
    }
}
