//! Create Aeronautics (MIT, The Creators of Aeronautics): the mounted potato cannon.
//! `MountedPotatoCannonBlock`, `MountedPotatoCannonBlockEntity`, `MountedPotatoCannonInventory`,
//! `MountedPotatoCannonRenderer`.

use super::*;
use crate::api::goggles;
use crate::api::kinetics::KineticBlock;
use crate::balloon::{list, numbers};
use crate::bigprops::turn;
use crate::transport::state_at;
use kinetics::{block_of, prop};
use mod_api::{
    BlockEntityPart, BlockEntityTickReply, BlockPart, BlockState, ClipBlock, ClipFluid, Compound, ITEMS, InteractionResult, ItemResource, ItemStack, ParticleOptions, ResourceHandler, HostTransaction, SoundSource, Tag, Transaction,
};
use rapier3d_f64::glamx::DQuat;
use std::collections::BTreeMap;
use std::sync::OnceLock;

const ID: &str = "aeronautics:mounted_potato_cannon";
/// How much of one kind of ammo it holds.
const ROOM: u32 = 16;
/// `mountedPotatoCannonMagnitude`.
const ITEM: &str = "PbItem";
/// `[ItemRotationID, shots begun, ChargeTimer, how far the barrel is from what blocks it]`.
const TOLD: &str = "PbCannon";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Charging,
    Charged,
    Firing,
}

#[derive(Clone, Debug)]
struct Cannon {
    phase: Phase,
    charge: f64,
    barrel: i32,
    item: Option<ItemStack>,
    turned: i32,
    shots: i32,
    recoil: f64,
    length: f64,
    age: u8,
}

/// `getChargeUpSpeed`.
fn charge_speed(rpm: f64, reload: Option<i32>) -> f64 {
    reload.map_or(0.0, |r| f64::from(rpm.abs() as f32 / (64 * r.max(1)) as f32))
}

fn reload(id: &str) -> Option<i32> {
    crate::potato::ammo_of(id).map(|a| a.reload_ticks)
}

impl Cannon {
    fn new() -> Self {
        Cannon { phase: Phase::Charging, charge: 0.0, barrel: 100, item: None, turned: -1, shots: 0, recoil: 0.0, length: 0.0, age: 0 }
    }

    /// One tick; `true` — the shot goes off now.
    fn step(&mut self, rpm: f64, ready: Option<i32>, may_fire: bool) -> bool {
        self.barrel = (self.barrel + 1).min(100);
        match self.phase {
            Phase::Charging if ready.is_some() => {
                if self.charge < 1.0 {
                    // `chargeTimer` is a float, and its rounding decides the tick.
                    self.charge = f64::from(self.charge as f32 + charge_speed(rpm, ready) as f32);
                }
                if self.charge >= 1.0 {
                    self.phase = Phase::Charged;
                }
            }
            Phase::Charged if may_fire => {
                self.phase = Phase::Firing;
                self.barrel = 0;
                self.shots += 1;
            }
            Phase::Firing if self.barrel > 2 => {
                self.phase = Phase::Charging;
                self.charge = 0.0;
                return true;
            }
            _ => {}
        }
        false
    }

    /// `resetAndUpdate`: another kind of ammo, or none.
    fn reset(&mut self, loaded: bool) {
        self.phase = Phase::Charging;
        self.charge = 0.0;
        self.turned = if loaded { (crate::fx::rand() * 10_000.0) as i32 } else { -1 };
    }

    fn told(&self) -> [f64; 4] {
        [f64::from(self.turned), f64::from(self.shots), self.charge, self.length]
    }
}

type Worlds = BTreeMap<String, BTreeMap<[i32; 3], Cannon>>;
static WORLDS: Mutex<Worlds> = Mutex::new(BTreeMap::new());

fn worlds() -> std::sync::MutexGuard<'static, Worlds> {
    WORLDS.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) fn clear_server() {
    worlds().clear();
}

fn aim(state: &str) -> DVec3 {
    crate::api::State::new(state).facing().map_or(DVec3::Y, |f| crate::create::direction_vec(f).as_dvec3())
}

fn held(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> Option<ItemStack> {
    host.block_entity(level, pos)?.item_slot(host, 0).ok().flatten().filter(|s| s.count() > 0)
}

fn put(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3], stack: Option<ItemStack>) -> bool {
    let Some(be) = host.block_entity(level, pos) else { return false };
    host.transaction(|h, tx| be.set_item_slot(h, tx, 0, stack).map_err(|_| ())).unwrap_or(false)
}

/// `updateBlockedState`: what stands in front of the muzzle, as a share of the way out of it.
fn obstacle(host: &dyn Host, bodies: &crate::api::bodies::Bodies<'_>, pos: [i32; 3], aim: DVec3) -> Option<f64> {
    let middle = IVec3::from_array(pos).as_dvec3() + 0.5;
    let (from, to) = (middle + aim * 0.65, middle + aim * 1.15);
    let clip = |a: DVec3, b: DVec3| {
        let hit = bodies.level.clip(host, a.to_array(), b.to_array(), ClipBlock::Collider, ClipFluid::None).filter(|h| !h.miss)?;
        Some(DVec3::from_array(hit.location).distance(a) / a.distance(b))
    };
    let own = clip(from, to);
    let body = bodies.at_plot(pos);
    let out = |p: DVec3| body.and_then(|b| bodies.to_world(b, p.to_array())).map_or(p, DVec3::from_array);
    let (a, b) = (out(from), out(to));
    let world = body.and_then(|_| clip(a, b));
    // Another construction in the way.
    let other = bodies.ray(host, a.to_array(), b.to_array(), false).filter(|h| h.body.is_some() && h.body != body).map(|h| h.distance / a.distance(b));
    [own, world, other].into_iter().flatten().reduce(f64::min)
}

fn server_tick(host: &mut dyn ServerHost, bodies: &mut crate::api::bodies::Bodies<'_>) {
    let (level, dim) = (bodies.level, bodies.dimension.to_owned());
    let Some(mut all) = worlds().get_mut(&dim).map(std::mem::take) else { return };
    all.retain(|_, c| {
        c.age = c.age.saturating_add(1);
        c.age < 3
    });
    for (pos, c) in &mut all {
        let cell = IVec3::from_array(*pos);
        let state = state_at(&*host, level, cell);
        if block_of(&state) != ID {
            continue;
        }
        let way = aim(&state);
        let stack = held(&*host, level, *pos);
        let kind = |s: &Option<ItemStack>| s.as_ref().map(|s| s.item());
        if kind(&stack) != kind(&c.item) {
            c.reset(stack.is_some());
        }
        c.item = stack;
        c.recoil = if c.recoil > 1e-4 { c.recoil * 0.5 } else { 0.0 };
        let wall = obstacle(&*host, bodies, *pos, way);
        c.length = wall.map_or(0.0, |share| 1.0 - share + 0.1875);
        // `neighborChanged` and `updateBlockedState`, both into the block state.
        let powered = level.best_neighbor_signal(&*host, *pos).unwrap_or(0) > 0;
        let next = plotsrv::with_prop(&plotsrv::with_prop(&state, "powered", if powered { "true" } else { "false" }), "blocked", if wall.is_some() { "true" } else { "false" });
        if next != state {
            crate::balloon::set(host, level, cell, &next);
        }
        let id = c.item.as_ref().map(|s| s.item().id(&*host).to_string()).unwrap_or_default();
        let ammo = crate::potato::ammo_of(&id);
        let through = wall.is_some() && block_of(&state_at(&*host, level, cell + way.as_ivec3())) == "minecraft:mangrove_trapdoor";
        let rpm = f64::from(crate::api::kinetics::speed_in(&dim, *pos));
        if c.step(rpm, ammo.map(|a| a.reload_ticks), powered && (wall.is_none() || through))
            && let (Some(ammo), Some(stack)) = (ammo, c.item.clone())
            && put(host, level, *pos, stack.clone().shrink(1))
        {
            c.item = held(&*host, level, *pos);
            if c.item.is_none() {
                c.reset(false);
            }
            let middle = cell.as_dvec3() + 0.5;
            let mut at = middle + way * if through { c.length / 1.725 } else { 1.2 };
            let mut motion = way * 2.0 * f64::from(ammo.velocity);
            if let Some(b) = bodies.at_plot(*pos) {
                at = bodies.to_world(b, at.to_array()).map_or(at, DVec3::from_array);
                motion = bodies.direction(b, motion.to_array()).map_or(motion, DVec3::from_array) + DVec3::from_array(bodies.velocity(b, at.to_array())) / 20.0;
            }
            crate::potato::launch(host, &dim, at, motion, &stack, 2.0);
            c.recoil = f64::from(ammo.split) / 2.0 * crate::cfg::AERO_MOUNTED_POTATO_CANNON_MAGNITUDE.wide();
            let pitch = ammo.sound_pitch + crate::fx::rand() as f32 * 0.2;
            crate::sounds::play(host, level, "create:fwoomp", at.to_array(), SoundSource::Blocks, 1.0, pitch);
            crate::simulated::awards::nearby(host, level, IVec3::from_array(*pos), "aeronautics:heavier_artillery", 10.0);
        }
        if c.recoil > 0.0
            && let Some(b) = bodies.at_plot(*pos)
            && let Some(at) = bodies.to_world(b, (cell.as_dvec3() + 0.5).to_array())
        {
            // `sable$physicsTick`: once in every part of the step.
            let kick = -way * c.recoil * f64::from(crate::SUBSTEPS);
            let kick = bodies.direction(b, kick.to_array()).unwrap_or(kick.to_array());
            bodies.push(b, kick, at);
        }
    }
    let mut w = worlds();
    let now = w.entry(dim).or_default();
    all.append(now);
    *now = all;
}

/// The slot for funnels, hoppers, chutes and arms: only ammo goes in, up to [`ROOM`].
struct Slot {
    level: LevelRef,
    pos: [i32; 3],
}

impl ResourceHandler<ItemResource> for Slot {
    fn size(&self, _: &mut dyn ServerHost) -> usize {
        1
    }
    fn resource(&self, h: &mut dyn ServerHost, _: usize) -> Option<ItemResource> {
        held(&*h, self.level, self.pos).as_ref().map(ItemResource::of)
    }
    fn amount(&self, h: &mut dyn ServerHost, _: usize) -> u32 {
        held(&*h, self.level, self.pos).map_or(0, |s| s.count())
    }
    fn capacity(&self, _: &mut dyn ServerHost, i: usize, _: &ItemResource) -> u32 {
        if i == 0 { ROOM } else { 0 }
    }
    fn insert(&self, h: &mut dyn ServerHost, tx: &Transaction, i: usize, r: &ItemResource, n: u32) -> u32 {
        let mut stack = r.as_stack().clone();
        if i != 0 || reload(stack.item().id(&*h).as_str()).is_none() {
            return 0;
        }
        let now = held(&*h, self.level, self.pos);
        if now.as_ref().is_some_and(|s| ItemResource::of(s) != *r) {
            return 0;
        }
        let has = now.map_or(0, |s| s.count());
        let n = n.min(ROOM.saturating_sub(has));
        let Some(be) = h.block_entity(self.level, self.pos) else { return 0 };
        if n == 0 || stack.set_count(has + n).is_err() || be.set_item_slot(h, tx, 0, Some(stack)) != Ok(true) {
            return 0;
        }
        n
    }
    fn extract(&self, h: &mut dyn ServerHost, tx: &Transaction, i: usize, r: &ItemResource, n: u32) -> u32 {
        let Some(stack) = held(&*h, self.level, self.pos).filter(|s| i == 0 && ItemResource::of(s) == *r) else { return 0 };
        let n = n.min(stack.count());
        let Some(be) = h.block_entity(self.level, self.pos) else { return 0 };
        if n == 0 || be.set_item_slot(h, tx, 0, stack.shrink(n)) != Ok(true) { 0 } else { n }
    }
}

struct Mount;

#[mod_api::horizon_part]
impl BlockPart for Mount {
    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        crate::api::kinetics::directional_axis_placement(level, e).map(Some)
    }

    fn use_item_on(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseItemOnEvent<'_>) -> Option<InteractionResult> {
        let c = e.click;
        let stack = c.stack.filter(|s| s.count() > 0)?;
        let player = host.player(c.player)?;
        let level = player.entity().level(&*host)?;
        if block_of(&state_at(&*host, level, IVec3::from_array(c.pos))) != ID || reload(stack.item().id(&*host).as_str()).is_none() {
            return None;
        }
        let living = mod_api::LivingRef::new(player.entity());
        let now = held(&*host, level, c.pos);
        let same = now.as_ref().is_none_or(|s| s.item() == stack.item());
        let has = if same { now.as_ref().map_or(0, |s| s.count()) } else { 0 };
        let n = stack.count().min(ROOM - has.min(ROOM));
        if n == 0 {
            return None;
        }
        let mut next = stack.clone();
        if next.set_count(has + n).is_err() || !put(host, level, c.pos, Some(next)) {
            return None;
        }
        if !same || !player.is_creative(&*host).unwrap_or(false) {
            let _ = living.set_hand_item(host, c.hand, stack.clone().shrink(n));
        }
        if !same && let Some(old) = now {
            let _ = player.give_stack(host, old);
        }
        Some(InteractionResult::Success)
    }
}

#[mod_api::horizon_part]
impl BlockEntityPart for Mount {
    fn block_entity_ticks(&self, _: &dyn Host, e: &mut mod_api::BlockEntityTicksEvent<'_>) {
        e.ticks = true;
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut mod_api::BlockEntityTickEvent<'_>) {
        let dim = host.dimension().to_owned();
        let nbt = &mut e.entity.nbt;
        let before = numbers(nbt, TOLD);
        let shown = match nbt.get(&ITEM.into()) {
            Some(Tag::Compound(c)) => Some(c.clone()),
            _ => None,
        };
        let (told, item) = {
            let mut all = worlds();
            let c = all.entry(dim).or_default().entry(e.pos).or_insert_with(|| {
                let mut c = Cannon::new();
                if let [turned, shots, charge, length] = before[..] {
                    (c.turned, c.shots, c.charge, c.length) = (turned as i32, shots as i32, charge, length);
                }
                c.item = shown.as_ref().and_then(|t| ItemStack::from_nbt(&*host, t));
                c
            });
            c.age = 0;
            (c.told(), c.item.as_ref().and_then(|s| s.to_nbt(&*host)))
        };
        if before == told && shown == item {
            return;
        }
        // The charge is counted on both sides alike; only the rest is worth sending.
        let news = shown != item || before.len() != 4 || [0, 1, 3].iter().any(|i| before[*i] != told[*i]);
        nbt.insert(TOLD.into(), list(&told));
        match item {
            Some(i) => _ = nbt.insert(ITEM.into(), Tag::Compound(i)),
            None => _ = nbt.remove(&ITEM.into()),
        }
        *e.reply = BlockEntityTickReply::Changed;
        if news {
            host.block_entity_sync(e.pos);
        }
    }

    fn block_entity_update_tag(&self, e: &mut mod_api::BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let mut c = Compound::new();
        for key in [TOLD, ITEM] {
            if let Some(t) = e.entity.nbt.get(&key.into()) {
                c.insert(key.into(), t.clone());
            }
        }
        Some(c)
    }

    fn block_entity_client_ticks(&self, _: &dyn ClientHost, e: &mut mod_api::BlockEntityClientTicksEvent<'_>) {
        e.ticks = true;
    }

    fn block_entity_client_tick(&self, host: &mut dyn ClientHost, e: &mut mod_api::BlockEntityClientTickEvent<'_>) {
        let nbt = &e.entity.nbt;
        let [turned, shots, charge, _] = numbers(nbt, TOLD)[..] else { return };
        let rpm = f64::from(crate::api::kinetics::client_speed(e.pos));
        let ready = item_id(nbt).as_deref().and_then(reload);
        let fired = guns(|m| {
            let g = m.entry(e.pos).or_insert_with(|| {
                let mut c = Cannon::new();
                (c.turned, c.shots, c.charge) = (turned as i32, shots as i32, charge);
                Gun { cannon: c, item: 20, angle: 0.0, before: 0.0, pace: 0.0, rpm: 0.0 }
            });
            g.tick(rpm, ready, [turned as i32, shots as i32])
        });
        if !fired {
            return;
        }
        let Some(level) = host.local_player().and_then(|p| p.entity().level(&*host)) else { return };
        let Some(puff) = PUFF.get() else { return };
        let way = aim(&state_at(&*host, level, IVec3::from_array(e.pos)));
        let muzzle = IVec3::from_array(e.pos).as_dvec3() + 0.5 + way * 1.2;
        let at = DVec3::from_array(crate::api::bodies::shown(muzzle.to_array()));
        let way = DVec3::from_array(crate::api::bodies::shown((muzzle + way).to_array())) - at;
        for _ in 0..8 {
            let r = crate::fx::rand;
            let v = (way + DVec3::new(r() - 0.5, r() - 0.5, r() - 0.5)) * 1.5;
            host.add_particle(&ParticleOptions::simple(*puff), at.to_array(), v.to_array());
        }
    }

    fn block_entity_submit(&self, host: &dyn ClientHost, e: &mut mod_api::BlockEntitySubmitEvent<'_>) {
        let Some(level) = host.local_player().and_then(|p| p.entity().level(host)) else { return };
        let state = state_at(host, level, IVec3::from_array(e.pos));
        if block_of(&state) != ID {
            return;
        }
        let nbt = &e.entity.nbt;
        let stack = match nbt.get(&ITEM.into()) {
            Some(Tag::Compound(c)) => ItemStack::from_nbt(host, c),
            _ => None,
        };
        draw_cannon(&mut *e.draw, &state, e.pos, numbers(nbt, TOLD).get(3).copied().unwrap_or(0.0), stack.as_ref(), item_id(nbt).as_deref().and_then(reload));
    }
}

// ───────────────────────── client ─────────────────────────

/// What a player sees of a cannon.
struct Gun {
    cannon: Cannon,
    item: i32,
    angle: f64,
    before: f64,
    pace: f64,
    rpm: f64,
}

static GUNS: Mutex<BTreeMap<[i32; 3], Gun>> = Mutex::new(BTreeMap::new());
static PUFF: OnceLock<mod_api::ParticleKey> = OnceLock::new();

fn guns<T>(f: impl FnOnce(&mut BTreeMap<[i32; 3], Gun>) -> T) -> T {
    f(&mut GUNS.lock().unwrap_or_else(|e| e.into_inner()))
}

pub(crate) fn clear_client() {
    guns(|m| m.clear());
}

fn item_id(nbt: &Compound) -> Option<String> {
    let Some(Tag::Compound(c)) = nbt.get(&ITEM.into()) else { return None };
    match c.get(&"id".into()) {
        Some(Tag::String(s)) => s.to_string().ok(),
        _ => None,
    }
}

impl Gun {
    fn tick(&mut self, rpm: f64, ready: Option<i32>, [turned, shots]: [i32; 2]) -> bool {
        self.before = self.angle;
        self.rpm = rpm;
        let goal = (1.0 - (-rpm.abs() / 32.0).exp()) * 32.0 * 0.3;
        self.pace += (goal - self.pace) * 0.3;
        self.angle += self.pace;
        if self.angle > 360.0 {
            self.angle -= 360.0;
            self.before -= 360.0;
        }
        self.item = (self.item + 1).min(20);
        let c = &mut self.cannon;
        if turned != c.turned {
            (c.turned, c.charge) = (turned, 0.0);
            self.item = 0;
            if c.phase != Phase::Firing {
                c.phase = Phase::Charging;
            }
        }
        if shots != c.shots {
            (c.shots, c.phase, c.barrel) = (shots, Phase::Firing, 0);
        }
        // Only the server decides when it goes off.
        let fired = c.step(rpm, ready, false);
        if c.phase == Phase::Firing || fired {
            self.pace = f64::from(c.barrel * 75);
        }
        if fired {
            self.item = 0;
        }
        fired
    }

    /// `getBellowDistance`.
    fn bellow(&self, partial: f64, ready: Option<i32>) -> f64 {
        let c = &self.cannon;
        let open = if c.phase == Phase::Firing { 1.0 - (1.0 - (f64::from(c.barrel - 1) + partial)) * 0.75 } else { 1.0 - (c.charge + charge_speed(self.rpm, ready) * partial).min(1.0) };
        open.clamp(0.0, 1.0) * 0.15
    }
}

/// `getBarrelDistance`: thrown back at once, then eased out again.
fn barrel_back(barrel: i32, partial: f64) -> f64 {
    let x = (f64::from(barrel - 1) + partial - 0.5).max(0.0);
    -0.5 * std::f64::consts::E * x * 0.75 * (-x).exp()
}

/// `MountedPotatoCannonRenderer.transform`: from "south" to the face.
fn pose(state: &str) -> DQuat {
    let n = aim(state).as_ivec3();
    let up = if n.y != 0 { 90f64 } else { 0.0 };
    let yaw = match (n.x, n.z) {
        (1, _) => 90f64,
        (-1, _) => 270.0,
        (_, -1) => 180.0,
        _ => 0.0,
    };
    let rolled = (prop(state, "axis_along_first") == Some("true")) ^ (n.z != 0);
    let (z, y) = (|a: f64| DQuat::from_rotation_z(a.to_radians()), |a: f64| DQuat::from_rotation_y(a.to_radians()));
    z(up) * y(-up) * y(yaw) * z(if rolled { 90.0 } else { 0.0 }) * y(if n.y > 0 { 180.0 } else { 0.0 })
}

fn draw_cannon(draw: &mut dyn mod_api::BlockEntityDrawContext, state: &str, pos: [i32; 3], length: f64, stack: Option<&ItemStack>, ready: Option<i32>) {
    let partial = f64::from(draw.partial());
    let blocked = prop(state, "blocked") == Some("true");
    let seen = guns(|m| m.get(&pos).map(|g| (barrel_back(g.cannon.barrel, partial), g.bellow(partial, ready), g.before + (g.angle - g.before) * partial, f64::from(g.item) + partial, g.cannon.turned)));
    let seen = seen.or_else(|| {
        let look = |i| crate::ponder::show::look(pos, i).map(f64::from);
        let (timer, charge) = (look(0)?, look(1)?);
        let open = if timer <= 2.0 { 1.0 - (1.0 - (timer - 1.0)) * 0.75 } else { 1.0 - charge };
        Some((barrel_back(timer.floor() as i32, timer.fract()), open.clamp(0.0, 1.0) * 0.15, look(2)?, look(3)?, 0))
    });
    let (barrel, bellow, cog, item, turned) = seen.unwrap_or((0.0, 0.15, 0.0, 20.0, 0));
    let barrel = if blocked { -length / 2.0 } else { barrel };
    let (q, middle) = (pose(state), DVec3::splat(0.5));
    let mut part = |name: &str, spin: f64, by: [f64; 3]| {
        draw.push();
        turn(draw, q, middle);
        turn(draw, DQuat::from_rotation_z(spin), middle);
        draw.translate(by.map(|v| v as f32));
        crate::api::draw::model(draw, &format!("aeronautics:block/mounted_potato_cannon/partials/{name}"));
        draw.pop();
    };
    part("barrel", 0.0, [0.0, 0.0, barrel]);
    part("bellow", 0.0, [0.0, -bellow, 0.0]);
    part("bellow", std::f64::consts::PI, [0.0, -bellow, 0.0]);
    part("cog", cog.to_radians(), [0.0; 3]);
    let Some(stack) = stack else { return };
    let out = if blocked { 0.0 } else { (1.0 - (-0.25 * item).exp()) * 0.8 };
    let r = f64::from(turned);
    draw.push();
    draw.translate((middle + aim(state) * out).as_vec3().to_array());
    draw.scale([0.35; 3]);
    turn(draw, DQuat::from_xyzw((r * 0.4).sin(), (r * 1.4).cos(), (r * 3.0).sin(), (r * 5.0).cos()).normalize(), DVec3::ZERO);
    draw.item(stack, mod_api::ItemDisplayContext::Fixed, None, 0);
    draw.pop();
}

/// `addToGoggleTooltip`.
fn tooltip(host: &dyn ClientHost, target: &goggles::Target<'_>, tip: &mut goggles::Tooltip<'_>) {
    const DARK_GREEN: u32 = 0xFF00_AA00;
    let (Some(pos), Some(nbt)) = (target.pos, target.data(host)) else { return };
    let Some(Tag::Compound(c)) = nbt.get(&ITEM.into()) else { return };
    let Some(stack) = ItemStack::from_nbt(host, c) else { return };
    let Some(ammo) = item_id(&nbt).as_deref().and_then(crate::potato::ammo_of) else { return };
    let line = |key: &str, args: &[String]| {
        let mut t = host.translate(key).unwrap_or_else(|| key.to_owned());
        for a in args {
            t = t.replacen("%s", a, 1);
        }
        t
    };
    tip.blank();
    tip.title(format!("{}:", line("block.aeronautics.mounted_potato_cannon", &[])));
    let mut add = |text: String, color: u32| tip.spans(1, vec![(text, color)]);
    add(line("aeronautics.potato_cannon.ammo", &[format!("[{}]", host.hover_name(&stack)), stack.count().to_string()]), goggles::GRAY);
    add(line("aeronautics.potato_cannon.attack_damage", &[format!("{:?}", ammo.damage as f32 * 2.0)]), DARK_GREEN);
    let pace = charge_speed(f64::from(crate::api::kinetics::client_speed(pos)), Some(ammo.reload_ticks));
    if pace > 0.0 {
        add(line("aeronautics.potato_cannon.reload_ticks", &[format!("{}", (1.0 / pace).round())]), DARK_GREEN);
    }
    add(line("aeronautics.potato_cannon.knockback", &[format!("{:?}", ammo.knockback)]), DARK_GREEN);
}

pub(crate) fn register(r: &mut dyn Registrar) {
    let _ = PUFF.set(r.particle_key("physblock:air_shot"));
    for m in ["barrel", "bellow", "cog"] {
        crate::api::draw::load_model(&format!("aeronautics:block/mounted_potato_cannon/partials/{m}"));
    }
    let ty = KineticBlock::new(ID).shape(|s| crate::api::kinetics::Shape::through(crate::api::kinetics::cross_axis(s))).stress_impact(2.0).register(r);
    if let Err(e) = r.block_entity_part(&ty, Mount) {
        eprintln!("physblock: {ID}: {e:?}");
    }
    let key = r.block_key(ID);
    r.block_container(&key, mod_api::ModContainer { slots: 1, faces: std::array::from_fn(|_| Vec::new()), inputs: Vec::new(), outputs: Vec::new(), menu: None });
    r.block_capability_before_game(&ITEMS, &key, |_, side, _, _| Some(Box::new(Slot { level: side.level, pos: side.pos }) as Box<dyn ResourceHandler<ItemResource>>));
    goggles::info(ID, tooltip);
    crate::api::bodies::on_tick(server_tick);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn charges_fires_on_the_third_tick_and_charges_again() {
        let mut c = Cannon::new();
        // `reloadTicks` at 64 rpm, twice as fast at 128.
        let ticks = (1..100).find(|_| {
            c.step(128.0, Some(20), false);
            c.phase == Phase::Charged
        });
        assert_eq!(ticks, Some(10));
        assert!(!c.step(128.0, Some(20), false) && c.phase == Phase::Charged);
        assert!(!c.step(128.0, Some(20), true) && c.phase == Phase::Firing);
        assert_eq!([(); 3].map(|_| c.step(128.0, Some(20), true)), [false, false, true]);
        assert_eq!((c.phase, c.charge, c.shots), (Phase::Charging, 0.0, 1));
        assert!(!c.step(0.0, Some(20), true) && c.charge == 0.0);
    }

    #[test]
    fn parts_point_out_of_the_muzzle() {
        for f in ["north", "south", "west", "east", "up", "down"] {
            for a in ["true", "false"] {
                let s = format!("{ID}[axis_along_first={a},blocked=false,facing={f},powered=false]");
                let end = pose(&s) * DVec3::Z;
                assert!((end - aim(&s)).length() < 1e-9, "{s}: {end}");
            }
        }
        assert_eq!(barrel_back(0, 0.5), 0.0);
        assert!(barrel_back(2, 0.5) < -0.3 && barrel_back(20, 0.0).abs() < 1e-3);
    }
}
