//! Create Aeronautics (MIT, The Creators of Aeronautics): levitite and the blend it hardens from.
//! `LevititeBlendHelper`, `LevititeBlendTicker`, `LevititeCrystallizerManager`,
//! `LevititeCrystalPropagationContext`, `LevititeSoulCrystalPropagationContext`,
//! `LevititeCatalystCrystallizationPacket`. How a block of it floats is in `levitation.rs`.

use super::*;
use crate::api::{fluids as liquids, materials};
use crate::levitation::Floating;
use crate::transport::state_at;
use kinetics::{block_of, prop};
use mod_api::{BlockPart, ClipBlock, ClipFluid, ItemStack, ParticleOptions, SoundPlay, SoundSource};
use std::collections::{BTreeMap, HashSet};
use std::sync::OnceLock;

const BLEND: &str = "aeronautics:levitite_blend";
const SIDES: [IVec3; 6] = [IVec3::NEG_Y, IVec3::Y, IVec3::NEG_Z, IVec3::Z, IVec3::NEG_X, IVec3::X];
/// Items which harden the blend when used on it, and the ones it costs nothing to use.
const LIGHTERS: [&str; 6] = ["minecraft:flint_and_steel", "minecraft:fire_charge", "minecraft:torch", "minecraft:campfire", "minecraft:soul_torch", "minecraft:soul_campfire"];
const KEPT: [&str; 4] = ["minecraft:torch", "minecraft:campfire", "minecraft:soul_torch", "minecraft:soul_campfire"];

/// `CrystalPropagationContext`: what the blend turns into.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Standard,
    Soul,
}

impl Kind {
    fn block(self) -> &'static str {
        match self {
            Kind::Standard => "aeronautics:levitite",
            Kind::Soul => "aeronautics:pearlescent_levitite",
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Ticker {
    kind: Kind,
    age: i32,
    attempts: i32,
    /// Started by a block next to it rather than by its neighbour turning into crystal.
    dormant: bool,
    fresh: bool,
}

#[derive(Default)]
struct World {
    tickers: BTreeMap<[i32; 3], Ticker>,
    /// Cells whose surroundings changed: the blend there looks for heat again.
    look: HashSet<IVec3>,
}

static WORLDS: Mutex<BTreeMap<String, World>> = Mutex::new(BTreeMap::new());

fn worlds() -> std::sync::MutexGuard<'static, BTreeMap<String, World>> {
    WORLDS.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) fn clear_server() {
    worlds().clear();
    TURNING.lock().unwrap_or_else(|e| e.into_inner()).clear();
}

fn rand() -> f64 {
    crate::fx::rand()
}

/// `getNewAge`: from 10 to 39 ticks between attempts.
fn new_age() -> i32 {
    10 + (rand() * 30.0) as i32
}

/// `shouldCrystallize`: ever more likely, never at once.
fn hardens(t: &Ticker, roll: f64) -> bool {
    roll < f64::from(t.attempts) / if t.dormant { 10.0 } else { 5.0 }
}

/// `block_changed`: the blend there and around it takes another look.
pub(crate) fn changed(dim: &str, pos: IVec3, old: &str, new: &str) {
    if old == new {
        return;
    }
    let mut all = worlds();
    // Cheap for worlds without any blend: only blocks that can matter are kept.
    let known = all.get(dim).is_some_and(|w| !w.tickers.is_empty());
    let blend = block_of(new) == BLEND || block_of(old) == BLEND;
    if !blend && !known && !may_heat(new) {
        return;
    }
    let w = all.entry(dim.to_owned()).or_default();
    if w.look.len() < 65_536 {
        w.look.insert(pos);
        w.look.extend(SIDES.map(|d| pos + d));
    }
}

/// The blocks of `#aeronautics:levitite_catalyzer` and `levitite_soul_catalyzer`; packs can only
/// add to them, and those additions are read from the tags when the blend itself changes.
fn may_heat(state: &str) -> bool {
    let b = block_of(state);
    b.contains("campfire") || b.contains("torch") || b.contains("fire") || b.contains("blaze_burner") || b == "minecraft:magma_block"
}

fn tagged(host: &dyn Host, state: &str, tag: &str) -> bool {
    host.block_state_id(state).and_then(|s| host.block_in_tag(s.block(), tag)) == Some(true)
}

/// `getContextFromBlock`: what a block next to the blend starts, if anything.
fn heat(host: &dyn Host, state: &str) -> Option<Kind> {
    let block = block_of(state);
    match block {
        "minecraft:air" => return None,
        "create:blaze_burner" if prop(state, "blaze").is_some_and(|b| b != "none") => return Some(Kind::Standard),
        "create:lit_blaze_burner" => return Some(if prop(state, "flame_type") == Some("soul") { Kind::Soul } else { Kind::Standard }),
        _ => {}
    }
    if prop(state, "lit") == Some("false") {
        return None;
    }
    [("aeronautics:levitite_catalyzer", Kind::Standard), ("aeronautics:levitite_soul_catalyzer", Kind::Soul)].into_iter().find(|(tag, _)| tagged(host, state, tag)).map(|(_, k)| k)
}

fn is_blend(host: &dyn Host, level: LevelRef, pos: IVec3) -> bool {
    crate::material_fluids::at(host, level, pos.to_array()).is_some_and(|f| f.source && f.id == BLEND)
}

/// `getRandomContext`: soul soil and the like beside the blend make it pearlescent.
fn chosen(host: &dyn Host, level: LevelRef, pos: IVec3, from: Kind) -> Kind {
    let mut weight = [0usize; 2];
    for d in SIDES {
        let s = state_at(host, level, pos + d);
        weight[0] += usize::from(tagged(host, &s, "aeronautics:levitite_adjacent_catalyzer"));
        weight[1] += usize::from(tagged(host, &s, "aeronautics:levitite_adjacent_soul_catalyzer"));
    }
    match weight {
        [0, 0] => from,
        [a, b] if a > 0 && (b == 0 || ((rand() * (a + b) as f64) as usize) < a) => Kind::Standard,
        _ => Kind::Soul,
    }
}

static KEYS: OnceLock<[mod_api::ParticleKey; 3]> = OnceLock::new();
static SPARKS: OnceLock<[mod_api::ParticleKey; 2]> = OnceLock::new();
static SMOKE: OnceLock<mod_api::ParticleKey> = OnceLock::new();

/// `spawnParticles`: around the cell, a little beyond its faces.
fn puff(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, kind: Option<Kind>, count: i32) {
    let Some(keys) = KEYS.get() else { return };
    let key = keys[kind.map_or(2, |k| k as usize)];
    let _ = level.send_particles(host, &ParticleOptions::simple(key), None, (pos.as_dvec3() + 0.5).to_array(), [0.3; 3], 0.0, count);
}

fn server_tick(host: &mut dyn ServerHost, bodies: &mut crate::api::bodies::Bodies<'_>) {
    let (level, dim) = (bodies.level, bodies.dimension.to_owned());
    let (mut tickers, look) = {
        let mut all = worlds();
        let Some(w) = all.get_mut(&dim) else { return };
        if w.tickers.is_empty() && w.look.is_empty() {
            return;
        }
        (std::mem::take(&mut w.tickers), std::mem::take(&mut w.look))
    };
    // `checkSurroundingSources`.
    for pos in look {
        if tickers.contains_key(&pos.to_array()) || !is_blend(&*host, level, pos) {
            continue;
        }
        if let Some(kind) = SIDES.iter().find_map(|d| heat(&*host, &state_at(&*host, level, pos + *d))) {
            tickers.insert(pos.to_array(), Ticker { kind, age: new_age(), attempts: 0, dormant: true, fresh: true });
        }
    }
    let mut next: BTreeMap<[i32; 3], Ticker> = BTreeMap::new();
    for (at, mut t) in tickers {
        let pos = IVec3::from_array(at);
        if t.fresh {
            t.fresh = false;
            let _ = level.play_sound(host, "minecraft:block.fire.extinguish", (pos.as_dvec3() + 0.5).to_array(), SoundSource::Blocks, 0.2, 1.5);
            if !t.dormant {
                puff(host, level, pos, Some(t.kind), 20);
            }
            puff(host, level, pos, None, 15);
        }
        if t.age > 0 {
            // Taken away from the heat before it hardened.
            if t.dormant && !SIDES.iter().any(|d| heat(&*host, &state_at(&*host, level, pos + *d)) == Some(t.kind)) {
                continue;
            }
            t.age -= 1;
            next.insert(at, t);
            continue;
        }
        if !is_blend(&*host, level, pos) {
            continue;
        }
        if !hardens(&t, rand()) {
            puff(host, level, pos, None, 15);
            t.age = new_age();
            t.attempts += 1;
            next.insert(at, t);
            continue;
        }
        harden(host, level, pos, t.kind);
        for d in SIDES {
            let p = pos + d;
            if is_blend(&*host, level, p) && !next.contains_key(&p.to_array()) {
                let kind = chosen(&*host, level, p, t.kind);
                next.insert(p.to_array(), Ticker { kind, age: new_age(), attempts: 0, dormant: false, fresh: true });
            }
        }
    }
    let mut all = worlds();
    let w = all.entry(dim).or_default();
    // Those lit by hand meanwhile stay.
    next.append(&mut w.tickers);
    w.tickers = next;
}

/// `onDefaultCrystallize`: the crystal, and clay or mud moulds around it break.
fn harden(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, kind: Kind) {
    crate::balloon::set(host, level, pos, kind.block());
    for d in SIDES {
        let p = pos + d;
        let mould = tagged(&*host, &state_at(&*host, level, p), "aeronautics:levitite_breakable");
        if mould && crate::cfg::AERO_BREAK_BLOCKS_ON_CRYSTALLIZE.get() && !SIDES.iter().any(|e| is_blend(&*host, level, p + *e)) {
            let _ = level.destroy_block(host, p.to_array(), true, None, false);
        }
    }
    let _ = level.play_sound(host, "aeronautics:fluid.levitite_blend.crystallize", (pos.as_dvec3() + 0.5).to_array(), SoundSource::Blocks, 1.0, 1.0);
    puff(host, level, pos, Some(kind), 30);
    let name = if matches!(kind, Kind::Soul) { "aeronautics:now_available_in_pink" } else { "aeronautics:unidentified_floating_object" };
    crate::simulated::awards::nearby(host, level, pos, name, 10.0);
}

/// `LevititeClientCatalyzerHandler` and its packet: fire used on the blend itself. `true` — the
/// click is taken, on both sides.
pub(crate) fn lit_by_hand(host: &mut HostSide, player: u128, hand: mod_api::Hand, stack: Option<&ItemStack>) -> bool {
    let h: &dyn Host = match host {
        HostSide::Server(h) => &**h,
        HostSide::Client(h) => &**h,
    };
    let Some(stack) = stack else { return false };
    let id = stack.item().id(h).to_string();
    if !LIGHTERS.contains(&id.as_str()) {
        return false;
    }
    let Some(p) = h.player(player) else { return false };
    let (Some(level), Some(eye), Some(look)) = (p.entity().level(h), p.entity().eye_position(h), p.entity().view_vector(h)) else { return false };
    let end = DVec3::from_array(eye) + DVec3::from_array(look) * mod_api::LivingRef::new(p.entity()).attribute_value(h, "minecraft:block_interaction_range").unwrap_or(4.5).clamp(0.0, 64.0);
    let Some(hit) = level.clip(h, eye, end.to_array(), ClipBlock::Collider, ClipFluid::SourceOnly).filter(|c| !c.miss) else { return false };
    let pos = IVec3::from_array(hit.block);
    if !is_blend(h, level, pos) {
        return false;
    }
    let HostSide::Server(h) = host else { return true };
    let kind = chosen(&**h, level, pos, if id.contains("soul") { Kind::Soul } else { Kind::Standard });
    if !KEPT.contains(&id.as_str()) && !p.is_creative(&**h).unwrap_or(false) {
        let left = if id == "minecraft:flint_and_steel" { stack.hurt_and_break(&mut **h, level, 1, Some(p)).ok().flatten() } else { stack.clone().shrink(1) };
        let _ = mod_api::LivingRef::new(p.entity()).set_hand_item(&mut **h, hand, left);
    }
    let dim = h.dimension().to_owned();
    worlds().entry(dim).or_default().tickers.entry(pos.to_array()).or_insert(Ticker { kind, age: new_age(), attempts: 0, dormant: false, fresh: true });
    true
}

// ───────────────────────── items ─────────────────────────

const DISC: &str = "aeronautics:music_disc_cloud_skipper";
/// `Converter.cloudSkipper`: discs on their way to becoming another one, with the ticks left.
static TURNING: Mutex<BTreeMap<u32, u32>> = Mutex::new(BTreeMap::new());

/// `Levitating`: how much of its speed a floating item keeps each tick.
fn floats(id: &str) -> Option<f64> {
    match id {
        "aeronautics:end_stone_powder" => Some(0.85),
        "aeronautics:levitite" | "aeronautics:pearlescent_levitite" | DISC => Some(0.93),
        _ => None,
    }
}

/// `levitite.ItemEntityMixin`, `item_converter.ItemEntityMixin`: levitite and the like hang where
/// they were thrown, and a music disc caught in the clouds becomes Cloud Skipper.
pub(crate) fn item_tick(host: &mut dyn ServerHost, dim: &str, entity: mod_api::EntityRef) {
    let Some(item) = host.item_entity(entity) else { return };
    let Some(stack) = item.stack(&*host) else { return };
    let id = stack.item().id(&*host).to_string();
    let lock = || TURNING.lock().unwrap_or_else(|e| e.into_inner());
    let mut drag = floats(&id);
    if drag.is_none() {
        let left = lock().get(&entity.id()).copied();
        match left {
            Some(0) => {
                lock().remove(&entity.id());
                let Some(new) = crate::sawing::stack_of(&*host, DISC, stack.count()) else { return };
                let _ = item.set_stack(host, new);
                if let (Some(level), Some(at)) = (entity.level(&*host), entity.position(&*host)) {
                    let _ = level.play_sound(host, "aeronautics:item.cloud_skipper_transform", at, SoundSource::Ambient, 5.0, 1.0);
                    if let Some(k) = SMOKE.get() {
                        let _ = level.send_particles(host, &ParticleOptions::simple(*k), None, [at[0], at[1] + 0.375, at[2]], [0.0; 3], 0.05, 20);
                    }
                }
            }
            Some(n) => _ = lock().insert(entity.id(), n - 1),
            None => {
                let caught = dim == "minecraft:overworld"
                    && entity.position(&*host).is_some_and(|p| (192.0..=196.0).contains(&p[1]))
                    && crate::filters::in_tag(&*host, &stack, "c:music_discs");
                if !caught {
                    return;
                }
                let mut all = lock();
                // Those picked up in time.
                if all.len() > 256 {
                    all.clear();
                }
                all.insert(entity.id(), 60);
                drop(all);
                if let Some(v) = entity.velocity(&*host) {
                    let _ = entity.set_velocity(host, v.map(|x| x * 0.5));
                }
            }
        }
        drag = Some(0.93);
    }
    let Some(drag) = drag else { return };
    let _ = entity.set_no_gravity(host, true);
    let spark = match id.as_str() {
        "aeronautics:levitite" => Some(0),
        "aeronautics:pearlescent_levitite" => Some(1),
        _ => None,
    };
    if let (Some(i), Some(k)) = (spark, SPARKS.get())
        && rand() < f64::from((stack.count() as i32 - 10).clamp(5, 100)) / 64.0
        && let (Some(level), Some(p)) = (entity.level(&*host), entity.position(&*host))
    {
        let at = DVec3::from_array(p) + DVec3::Y * 0.3 + DVec3::new(rand() - 0.5, rand() - 0.5, rand() - 0.5) * 0.8;
        let _ = level.send_particles(host, &ParticleOptions::simple(k[i]), None, at.to_array(), [0.0; 3], 0.0, 1);
    }
    // The game's own 0.98 comes on top of it, as in the original.
    if let Some(v) = entity.velocity(&*host).filter(|v| v.iter().any(|x| x.abs() > 1e-4)) {
        let _ = entity.set_velocity(host, v.map(|x| x * drag));
    }
}

struct Crystal;

#[mod_api::horizon_part]
impl BlockPart for Crystal {
    fn sound_type(&self, _: &dyn mod_api::LoopContext, e: &mut mod_api::SoundTypeEvent<'_>) {
        *e.sound = mod_api::BlockSoundType {
            volume: 1.0,
            pitch: 1.0,
            break_sound: "aeronautics:block.levitite.break".into(),
            step: "minecraft:block.amethyst_block.step".into(),
            place: "aeronautics:block.levitite.place".into(),
            hit: "minecraft:block.amethyst_block.hit".into(),
            fall: "minecraft:block.amethyst_block.fall".into(),
        };
    }
}

pub(crate) fn models(e: &mut mod_api::RegisterFluidModelsEvent<'_>) {
    let mut m = mod_api::FluidModel::default();
    m.fluid = BLEND.into();
    m.still = Some("aeronautics:fluid/levitite_blend_still".into());
    m.flowing = Some("aeronautics:fluid/levitite_blend_flow".into());
    e.models.push(m);
}

pub(crate) fn register(r: &mut dyn Registrar) {
    let _ = KEYS.set(["minecraft:flame", "minecraft:soul_fire_flame", "minecraft:smoke"].map(|k| r.particle_key(k)));
    let _ = SPARKS.set(["aeronautics:levitite_sparkle", "physblock:pearl_sparkle"].map(|k| r.particle_key(k)));
    let _ = SMOKE.set(r.particle_key("minecraft:white_smoke"));
    crate::api::goggles::wearable("aeronautics:aviators_goggles");
    crate::api::armor::helmet("aeronautics:aviators_goggles", "aeronautics:models/armor/aviators_goggles_layer_1");
    // `LEVIBLEND_THE_FOG_IS_COMING`; as thick as chocolate.
    liquids::world(BLEND, liquids::Fluid::new("aeronautics:fluid/levitite_blend_still").flow("aeronautics:fluid/levitite_blend_flow").fog(0x103E44, || 96.0 / (32.0 * liquids::chocolate_transparency())).rock("minecraft:calcite"));
    let floating = Floating {
        prevent_self_lift: true,
        scale_with_pressure: false,
        scale_friction_with_gravity: true,
        lift_strength: 10.0,
        transition_speed: 3.0,
        slow_vertical_friction: 2.0,
        fast_vertical_friction: 0.1,
        slow_horizontal_friction: 1.5,
        fast_horizontal_friction: 0.05,
    };
    for id in [Kind::Standard, Kind::Soul].map(Kind::block) {
        materials::set(id, materials::Material::weight(1.0).floating(floating));
        let key = r.block_key(id);
        r.block_part(key, Crystal);
    }
    crate::api::bodies::on_tick(server_tick);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hardens_later_beside_heat_than_beside_crystal() {
        let t = |attempts, dormant| Ticker { kind: Kind::Soul, age: 0, attempts, dormant, fresh: false };
        assert!(!hardens(&t(0, false), 0.0));
        assert!(hardens(&t(5, false), 0.99) && !hardens(&t(5, true), 0.6));
        assert!(hardens(&t(10, true), 0.99));
        assert!((0..200).all(|_| (10..40).contains(&new_age())));
        assert!(may_heat("minecraft:wall_torch[facing=east]") && !may_heat("minecraft:stone"));
    }
}
