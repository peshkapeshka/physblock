//! Раздатчик, выбрасыватель и шлюзы на движущейся постройке. Перенос из Create 6.0.10 (MIT):
//! `DropperMovementBehaviour`, `DispenserMovementBehaviour`, `MountedDispenseBehavior`,
//! `DefaultMountedDispenseBehavior`, `MountedProjectileDispenseBehavior`,
//! `OptionalMountedDispenseBehavior`, `AllMountedDispenseItemBehaviors`,
//! `DispenserBehaviorConverter`, `FunnelMovementBehaviour`, `ItemHelper.extract` и условие
//! `AbstractContraptionEntity.shouldActorTrigger`. Там же чаша, костёр и колокола:
//! `BasinMovementBehaviour`, `CampfireMovementBehaviour`, `BellMovementBehaviour`,
//! `HauntedBellMovementBehaviour`.
//!
//! Ванильные поведения раздатчика (лодки, вёдра, костная мука, броня…) исполняет сам движок:
//! миксин `mounted_dispense` на `dispense_default` забирает запрос [`Native`].

use super::*;
use crate::transport::{self, state_at};
use mod_api::{Compound, HostTransaction, ITEMS, ItemResource, ItemStack, ResourceHandler, SoundSource, Tag};
use std::cell::RefCell;

const DISPENSER: &str = "minecraft:dispenser";
const DROPPER: &str = "minecraft:dropper";
const BASIN: &str = "create:basin";

type Cap = mod_api::Capability<dyn ResourceHandler<ItemResource>>;

// ───────────────────────── обмен с миксином ─────────────────────────

/// Что движку сделать вместо ванильного выброса.
#[derive(Clone, Copy, Debug)]
pub enum Native {
    /// Особое поведение предмета (`FallbackBehavior`): остаток; обычный предмет — `Outcome::Plain`.
    Vanilla,
    /// `Projectile.shoot` из точки вдоль вектора.
    Shoot { at: [f64; 3], dir: [f64; 3], power: f32, uncertainty: f32 },
    /// `EntityType.spawn` яйца призыва перед `pos`, потом скорость.
    Egg { motion: [f64; 3] },
    /// `BucketPickup.pickupBlock` клетки перед `pos`: полное ведро.
    Bucket,
    /// Бутылочка: мёд из улья или вода.
    Bottle,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Outcome {
    Done,
    /// Предмету нечего делать особенного.
    Plain,
}

thread_local! {
    static REQUEST: RefCell<Option<Native>> = const { RefCell::new(None) };
    static OUTCOME: RefCell<Option<Outcome>> = const { RefCell::new(None) };
}

pub fn take_native() -> Option<Native> {
    REQUEST.with(|r| r.borrow_mut().take())
}

pub fn native_done(outcome: Outcome) {
    OUTCOME.with(|o| *o.borrow_mut() = Some(outcome));
}

/// Выполнить в движке. `None` — движок не взялся (предмет цел).
fn native(host: &mut dyn ServerHost, dim: &str, pos: IVec3, dir: IVec3, stack: &ItemStack, what: Native) -> Option<(Outcome, Option<ItemStack>)> {
    let facing = transport::dir_of(dir)?;
    // Без миксина `dispense_default` просто бросил бы предмет; наличие видно по забранному запросу.
    REQUEST.with(|r| *r.borrow_mut() = Some(what));
    OUTCOME.with(|o| *o.borrow_mut() = None);
    let left = host.dispense_default(dim, pos.to_array(), facing, stack.clone());
    let untouched = REQUEST.with(|r| r.borrow_mut().take()).is_some();
    let outcome = OUTCOME.with(|o| o.borrow_mut().take());
    if untouched {
        // Предмет уже выброшен ванильно (или движок отказался и вернул его целиком).
        return Some((Outcome::Done, left.ok()?));
    }
    Some((outcome?, left.ok()?))
}

// ───────────────────────── состояние ─────────────────────────

/// `MovementContext`: прошлая точка и первое движение.
#[derive(Clone, Copy)]
struct Ctx {
    pos: DVec3,
    first: bool,
    /// Движение за прошлый тик.
    motion: DVec3,
    /// Чаша опрокинута; лифт с колоколом ехал.
    mark: bool,
    /// Перезарядка колокола с привидениями.
    recharge: u8,
    /// Колокол, который прозвонит при остановке постройки.
    bell: Option<Bell>,
    /// Зажжённый редстоун-контакт мира (`lastContact`).
    contact: Option<IVec3>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Bell {
    Vanilla,
    Desk,
    Peculiar,
    Haunted,
}

fn bell_of(block: &str) -> Option<Bell> {
    Some(match block {
        "minecraft:bell" => Bell::Vanilla,
        crate::placard::BELL => Bell::Desk,
        crate::create_bells::PECULIAR => Bell::Peculiar,
        crate::create_bells::HAUNTED => Bell::Haunted,
        _ => return None,
    })
}

type Actors = HashMap<(String, u64, IVec3), Ctx>;
static ACTORS: LazyLock<Mutex<Actors>> = LazyLock::new(|| Mutex::new(HashMap::new()));
/// Клетки участков со шлюзами постройки: сами по себе они там не работают.
static FUNNELS: LazyLock<Mutex<HashMap<String, HashSet<IVec3>>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
/// Подходящие блоки тела по ревизии.
type Found = HashMap<u64, (u64, Vec<(IVec3, String)>)>;
static BLOCKS: LazyLock<Mutex<Found>> = LazyLock::new(|| Mutex::new(HashMap::new()));

pub(crate) fn clear_server() {
    ACTORS.lock().unwrap_or_else(|e| e.into_inner()).clear();
    FUNNELS.lock().unwrap_or_else(|e| e.into_inner()).clear();
    BLOCKS.lock().unwrap_or_else(|e| e.into_inner()).clear();
}

/// Шлюз `pos` едет на постройке: его блок-сущность не тикает, как в Create.
pub(crate) fn funnel_rides(dim: &str, pos: IVec3) -> bool {
    FUNNELS.lock().unwrap_or_else(|e| e.into_inner()).get(dim).is_some_and(|s| s.contains(&pos))
}

fn is_actor(block: &str) -> bool {
    matches!(block, DISPENSER | DROPPER | BASIN | crate::elevator::CONTACT | "create:andesite_funnel" | "create:brass_funnel") || is_campfire(block) || bell_of(block).is_some()
}

fn is_campfire(block: &str) -> bool {
    matches!(block, "minecraft:campfire" | "minecraft:soul_campfire")
}

fn is_funnel(block: &str) -> bool {
    block.ends_with("_funnel")
}

fn blocks_of(host: &dyn ServerHost, id: u64, sub: &SubLevel) -> Vec<(IVec3, String)> {
    let mut g = BLOCKS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((rev, list)) = g.get(&id)
        && *rev == sub.rev
    {
        return list.clone();
    }
    let list: Vec<_> = sub.visuals.iter().map(|v| (v.local, block_id(host, v.state))).filter(|(_, b)| is_actor(b)).collect();
    if g.len() > 4096 {
        g.clear();
    }
    g.insert(id, (sub.rev, list.clone()));
    list
}

// ───────────────────────── тик ─────────────────────────

/// Клетка другая или первое движение после сборки (`shouldActorTrigger`).
fn triggers(prev: DVec3, now: DVec3, first: bool, train: bool) -> bool {
    prev.floor() != now.floor() || first && (train || (now - prev).length() > 1e-4)
}

/// `FunnelMovementBehaviour.getActiveAreaOffset`.
fn funnel_reach(facing: IVec3, extracting: bool) -> f64 {
    if facing.y != 1 && extracting { 0.15 } else { 0.65 }
}

pub(crate) fn server_tick(host: &mut dyn ServerHost, world: &LevelWorld, dim: &str, level: LevelRef) {
    let mut seen: HashSet<(u64, IVec3)> = HashSet::new();
    let mut riding: HashSet<IVec3> = HashSet::new();
    for (&id, sub) in &world.subs {
        let (Some(base), true) = (sub.plot, sub.plot_ready) else { continue };
        if !transport::is_contraption(sub) {
            continue;
        }
        for (local, block) in blocks_of(host, id, sub) {
            let cell = base + local;
            if is_funnel(&block) {
                riding.insert(cell);
            }
            seen.insert((id, local));
            let Some(pose) = world.scene.pose(id) else { continue };
            let state = state_at(&*host, level, cell);
            if kinetics::block_of(&state) != block {
                continue;
            }
            if let Some(b) = bell_of(&block) {
                // `isActive`: на поезде колокола молчат.
                if sub.train.is_none() {
                    let elevator = sub.bearing.and_then(|(bp, _)| crate::bearing::elevator_moving(dim, bp));
                    bell(host, dim, level, id, cell, local, &block, b, pose.to_world(local.as_dvec3() + 0.5), elevator, crate::cart::actors_paused(sub));
                }
                continue;
            }
            if block == BASIN || is_campfire(&block) {
                if crate::cart::actors_paused(sub) || !crate::controls::actor_enabled(dim, cell, &block) {
                    continue;
                }
                let at = pose.to_world(local.as_dvec3() + 0.5);
                if block == BASIN {
                    basin(host, dim, level, id, cell, local, at, (pose.rotation * DVec3::Y).normalize());
                } else if kinetics::prop(&state, "lit") == Some("true") {
                    campfire(host, level, at, kinetics::prop(&state, "signal_fire") == Some("true"));
                }
                continue;
            }
            if block == crate::elevator::CONTACT {
                contact(host, dim, level, world, id, cell, local, &state, sub);
                continue;
            }
            let Some(facing) = transport::facing_vec(&state) else { continue };
            let extracting = kinetics::prop(&state, "extracting") == Some("true");
            let reach = if is_funnel(&block) { funnel_reach(facing, extracting) } else { 0.0 };
            let at = pose.to_world(local.as_dvec3() + 0.5 + facing.as_dvec3() * reach);
            let key = (dim.to_owned(), id, local);
            let prev = ACTORS.lock().unwrap_or_else(|e| e.into_inner()).insert(key.clone(), Ctx::at(at));
            let Some(prev) = prev else { continue };
            let motion = at - prev.pos;
            let visit = triggers(prev.pos, at, prev.first, sub.train.is_some());
            // Выключенное контроллером или стоящее устройство место не посещает.
            let active = !crate::cart::actors_paused(sub) && !transport::stalled(dim, id) && crate::controls::actor_enabled(dim, cell, &block);
            let go = visit && active;
            if let Some(c) = ACTORS.lock().unwrap_or_else(|e| e.into_inner()).get_mut(&key) {
                c.first = prev.first && !go;
            }
            if !go {
                continue;
            }
            let store = Store {
                cells: transport::storage_cells(&*host, world, id),
                carts: crate::cart::cargo_bearers(host, level, dim, world, id),
            };
            let here = at.floor().as_ivec3();
            if is_funnel(&block) {
                funnel(host, level, cell, &block, facing, extracting, at, here, &store);
            } else {
                let normal = (pose.rotation * facing.as_dvec3()).normalize();
                drop_item(host, dim, level, cell, block == DISPENSER, &Shot { pos: here, normal, motion }, &store);
            }
        }
    }
    // `stopMoving`: постройка разобрана — колокол звонит напоследок.
    let mut stopped = Vec::new();
    ACTORS.lock().unwrap_or_else(|e| e.into_inner()).retain(|(d, id, l), c| {
        let keep = d != dim || seen.contains(&(*id, *l));
        if !keep && let Some(at) = c.contact {
            crate::elevator::release(dim, at);
        }
        if !keep
            && let Some(b) = c.bell
            && world.subs.get(id).is_none_or(|s| !transport::is_contraption(s))
        {
            stopped.push((b, c.pos));
        }
        keep
    });
    for (b, at) in stopped {
        bell_sound(host, level, b, at);
    }
    FUNNELS.lock().unwrap_or_else(|e| e.into_inner()).insert(dim.to_owned(), riding);
}

/// `ContactMovementBehaviour`: контакт постройки зажигает контакты мира, мимо которых едет.
#[allow(clippy::too_many_arguments)]
fn contact(host: &mut dyn ServerHost, dim: &str, level: LevelRef, world: &LevelWorld, id: u64, cell: IVec3, local: IVec3, state: &str, sub: &SubLevel) {
    let Some(facing) = kinetics::prop(state, "facing").and_then(contraption::dir_of) else { return };
    let Some(pose) = world.scene.pose(id) else { return };
    let dir = nearest(pose.rotation * facing.as_dvec3());
    // `getActiveAreaOffset`: 0.65 вперёд.
    let at = pose.to_world(local.as_dvec3() + 0.5 + facing.as_dvec3() * 0.65);
    let here = at.floor().as_ivec3();
    let key = (dim.to_owned(), id, local);
    let prev = ACTORS.lock().unwrap_or_else(|e| e.into_inner()).get(&key).copied();
    let Some(prev) = prev else {
        let mut c = Ctx::at(at);
        c.contact = crate::elevator::adopt(&*host, level, here, dir);
        ACTORS.lock().unwrap_or_else(|e| e.into_inner()).insert(key, c);
        return;
    };
    let mut now = Ctx { pos: at, motion: at - prev.pos, ..prev };
    if !crate::controls::actor_enabled(dim, cell, crate::elevator::CONTACT) {
        // `onDisabledByControls` → `cancelStall`.
        if let Some(old) = now.contact.take() {
            crate::elevator::release(dim, old);
        }
    } else if !crate::cart::actors_paused(sub) && !transport::stalled(dim, id) && triggers(prev.pos, at, prev.first, sub.train.is_some()) {
        now.first = false;
        if !prev.first {
            if let Some(old) = now.contact.take() {
                crate::elevator::release(dim, old);
            }
            now.contact = crate::elevator::visit(host, level, here, dir);
        }
    }
    ACTORS.lock().unwrap_or_else(|e| e.into_inner()).insert(key, now);
}

impl Ctx {
    fn at(pos: DVec3) -> Self {
        Ctx { pos, first: true, motion: DVec3::ZERO, mark: false, recharge: 0, bell: None, contact: None }
    }
}

// ───────────────────────── чаша, костёр, колокола ─────────────────────────

/// `Direction.getNearest(up) == DOWN`.
fn upside_down(up: DVec3) -> bool {
    -up.y > up.x.abs().max(up.z.abs())
}

/// `BasinMovementBehaviour`: перевёрнутая чаша один раз высыпает предметы.
#[allow(clippy::too_many_arguments)]
fn basin(host: &mut dyn ServerHost, dim: &str, level: LevelRef, id: u64, cell: IVec3, local: IVec3, at: DVec3, up: DVec3) {
    let key = (dim.to_owned(), id, local);
    let dumped = ACTORS.lock().unwrap_or_else(|e| e.into_inner()).entry(key.clone()).or_insert_with(|| Ctx::at(at)).mark;
    if dumped || !upside_down(up) {
        return;
    }
    // Чаша ещё не загружена — попробовать следующим тиком.
    let Some(items) = crate::processing::dump_basin(dim, cell) else { return };
    let v = (up * 0.05).to_array();
    let mut kept = Vec::new();
    for s in items {
        if !matches!(level.spawn_item_with_motion(host, at.x, at.y, at.z, s.clone(), v, 0), Ok(Some(_))) {
            kept.push(s);
        }
    }
    if !kept.is_empty() {
        crate::processing::refill_basin(dim, cell, kept);
        return;
    }
    if let Some(c) = ACTORS.lock().unwrap_or_else(|e| e.into_inner()).get_mut(&key) {
        c.mark = true;
    }
}

static SMOKE: std::sync::OnceLock<[mod_api::ParticleKey; 2]> = std::sync::OnceLock::new();

pub(crate) fn register(r: &mut dyn Registrar) {
    let _ = SMOKE.set(["minecraft:campfire_cosy_smoke", "minecraft:campfire_signal_smoke"].map(|s| r.particle_key(s)));
}

/// `CampfireMovementBehaviour`: дым горящего костра.
fn campfire(host: &mut dyn ServerHost, level: LevelRef, at: DVec3, signal: bool) {
    use mod_api::RandomSource;
    let (Some(keys), Some(mut r)) = (SMOKE.get(), level.random(&*host)) else { return };
    if r.next_float() < 0.11 {
        let mut i = 0;
        while i < r.next_int_bound(2).unwrap_or(0) + 2 {
            let x = at.x + r.next_double() / if r.next_boolean() { 3.0 } else { -3.0 };
            let y = at.y + r.next_double() + r.next_double();
            let z = at.z + r.next_double() / if r.next_boolean() { 3.0 } else { -3.0 };
            let _ = level.send_particles_forced(host, &mod_api::ParticleOptions::simple(keys[signal as usize]), None, [x, y, z], [0.0, 0.07, 0.0], 1.0, 0);
            i += 1;
        }
    }
    level.set_random(host, r);
}

/// Тело физики дрожит: короче — стоит.
const STILL: f64 = 1e-3;

/// `BellMovementBehaviour.onSpeedChanged`: тронулась или повернула вспять.
fn bell_rings(old: DVec3, now: DVec3, first: bool) -> bool {
    old != now && (old.dot(now) <= 0.0 && now != DVec3::ZERO || first)
}

/// `BellMovementBehaviour` и `HauntedBellMovementBehaviour`. `elevator` — кабина лифта: едет ли.
#[allow(clippy::too_many_arguments)]
fn bell(host: &mut dyn ServerHost, dim: &str, level: LevelRef, id: u64, cell: IVec3, local: IVec3, block: &str, b: Bell, at: DVec3, elevator: Option<bool>, paused: bool) {
    let active = !paused && crate::controls::actor_enabled(dim, cell, block);
    let key = (dim.to_owned(), id, local);
    let (sound, pulse) = {
        let mut g = ACTORS.lock().unwrap_or_else(|e| e.into_inner());
        let Some(c) = g.get_mut(&key) else {
            g.insert(key, Ctx { bell: active.then_some(b), ..Ctx::at(at) });
            return;
        };
        c.bell = active.then_some(b);
        let mut motion = at - c.pos;
        if motion.length() < STILL {
            motion = DVec3::ZERO;
        }
        let visit = c.pos.floor() != at.floor() || motion != DVec3::ZERO && c.first;
        let old = std::mem::replace(&mut c.motion, motion);
        c.pos = at;
        if !active {
            return;
        }
        let (mut sound, mut pulse) = (0, false);
        if visit {
            if b == Bell::Haunted && c.recharge == 0 {
                pulse = true;
                sound += 1;
                c.recharge = crate::create_bells::RECHARGE as u8;
            }
            c.first = false;
        }
        if elevator.is_none() && bell_rings(old, motion, c.first) {
            sound += 1;
        }
        if b == Bell::Haunted {
            // Его `tick` заменяет общий: по прибытии лифта он не звонит.
            c.recharge = c.recharge.saturating_sub(1);
        } else if elevator == Some(true) {
            c.mark = true;
        } else if std::mem::take(&mut c.mark) {
            sound += 1;
        }
        (sound, pulse)
    };
    if pulse {
        crate::create_bells::pulse_at(&*host, level, at.floor().as_ivec3());
    }
    for _ in 0..sound {
        bell_sound(host, level, b, at);
    }
}

/// `BellMovementBehaviour.playSound`.
fn bell_sound(host: &mut dyn ServerHost, level: LevelRef, b: Bell, at: DVec3) {
    let (id, volume, pitch) = match b {
        Bell::Vanilla => ("minecraft:block.bell.use", 2.0, 1.0),
        Bell::Desk => (crate::placard::BELL, 1.0, 1.0),
        Bell::Peculiar => ("create:peculiar_bell_use", 2.0, 0.94),
        Bell::Haunted => ("create:haunted_bell_use", 4.0, 1.0),
    };
    crate::sounds::play(host, level, id, (at.floor() + 0.5).to_array(), SoundSource::Blocks, volume, pitch);
}

// ───────────────────────── общее хранилище ─────────────────────────

/// `MountedStorageManager.getAllItems`.
struct Store {
    cells: Vec<IVec3>,
    carts: Vec<u128>,
}

impl Store {
    fn caps(&self, host: &mut dyn ServerHost, level: LevelRef) -> Vec<Cap> {
        let mut out: Vec<Cap> = self.cells.iter().filter_map(|c| level.capability(host, &ITEMS, c.to_array(), None)).collect();
        for &id in &self.carts {
            if let Some(c) = transport::cart_items(host, level, id) {
                out.push(c);
            }
        }
        out
    }

    /// `ItemHelper.extract`: одинаковые предметы со всех слотов до `amount`; `exact` — ровно
    /// столько или ничего (тогда пробуется другой предмет).
    fn extract(&self, host: &mut dyn ServerHost, level: LevelRef, exact: bool, amount: u32, test: &dyn Fn(&dyn ServerHost, &ItemStack) -> bool) -> Option<ItemStack> {
        let caps = self.caps(host, level);
        let mut kinds: Vec<(ItemStack, u32, Vec<(usize, usize, ItemResource, u32)>)> = Vec::new();
        for (ci, cap) in caps.iter().enumerate() {
            for slot in 0..cap.size(host) {
                let have = cap.amount(host, slot);
                let Some(res) = cap.resource(host, slot).filter(|_| have > 0) else { continue };
                let stack = res.as_stack().clone();
                let i = match kinds.iter().position(|(k, ..)| k.same_item(&stack) && k.same_components(&stack)) {
                    Some(i) => i,
                    None if test(&*host, &stack) => {
                        kinds.push((stack, 0, Vec::new()));
                        kinds.len() - 1
                    }
                    None => continue,
                };
                let max = host.max_stack_size(res.item()).unwrap_or(64).max(1);
                let want = amount.min(max).saturating_sub(kinds[i].1).min(have);
                if want > 0 {
                    kinds[i].1 += want;
                    kinds[i].2.push((ci, slot, res, want));
                }
            }
        }
        for (mut stack, got, plan) in kinds {
            if got == 0 || exact && got < amount {
                continue;
            }
            let taken = host.transaction(|h, tx| {
                for (ci, slot, res, n) in &plan {
                    if caps[*ci].extract(h, tx, *slot, res, *n) != *n {
                        return Err(());
                    }
                }
                Ok(())
            });
            if taken.is_ok() && stack.set_count(got).is_ok() {
                return Some(stack);
            }
        }
        None
    }

    /// `ItemHandlerHelper.insertItemStacked`: остаток.
    fn insert(&self, host: &mut dyn ServerHost, level: LevelRef, stack: ItemStack) -> Option<ItemStack> {
        let mut rest = stack;
        for cap in self.caps(host, level) {
            let res = ItemResource::of(&rest);
            let want = rest.count();
            let went = host.transaction(|h, tx| Ok::<u32, ()>(cap.insert_any(h, tx, &res, want))).unwrap_or(0);
            rest = rest.shrink(went)?;
        }
        Some(rest)
    }
}

// ───────────────────────── шлюз ─────────────────────────

#[allow(clippy::too_many_arguments)]
fn funnel(host: &mut dyn ServerHost, level: LevelRef, cell: IVec3, block: &str, facing: IVec3, extracting: bool, at: DVec3, here: IVec3, store: &Store) {
    let nbt = host.block_entity(level, cell.to_array()).and_then(|b| b.data(&*host)).unwrap_or_default();
    let brass = block == "create:brass_funnel";
    let smart = brass.then(|| transport::funnel_smart(&*host, &nbt));
    let filter = smart.as_ref().and_then(|f| f.filter.clone());
    let pass = |h: &dyn ServerHost, s: &ItemStack| crate::filters::test(h, level, filter.as_ref(), s);
    if extracting {
        // `extract`: предмет ложится там, где сейчас шлюз.
        let mut to = at;
        if facing != IVec3::NEG_Y {
            to.y -= 0.5;
        }
        if mech::cell_boxes(&*host, level, here).is_none_or(|b| !b.is_empty()) {
            return;
        }
        let lo = to.floor();
        let busy = level.entities_in(&*host, lo.to_array(), (lo + 1.0).to_array()).unwrap_or_default().into_iter().any(|e| host.item_entity(e).is_some());
        if busy {
            return;
        }
        // `FilterAmount` и `UpTo` блок-сущности.
        let (amount, exact) = smart.as_ref().map_or((1, false), |f| (f.count.max(1) as u32, !f.up_to));
        let Some(got) = store.extract(host, level, exact, amount, &pass) else { return };
        let _ = level.play_sound(host, "minecraft:entity.item.pickup", (here.as_dvec3() + 0.5).to_array(), SoundSource::Blocks, 0.0625, 0.1);
        if !matches!(level.spawn_item_with_motion(host, to.x, to.y, to.z, got.clone(), [0.0; 3], 5), Ok(Some(_))) {
            let _ = store.insert(host, level, got);
        }
        return;
    }
    // `succ`: предметы и посылки в клетке перед раструбом.
    let lo = here.as_dvec3();
    for e in level.entities_in(&*host, lo.to_array(), (lo + 1.0).to_array()).unwrap_or_default() {
        if let Some(item) = host.item_entity(e) {
            let Some(stack) = item.stack(&*host) else { continue };
            if !pass(&*host, &stack) {
                continue;
            }
            let had = stack.count();
            match store.insert(host, level, stack) {
                None => {
                    let _ = e.discard(host);
                }
                Some(rest) if rest.count() != had => {
                    let _ = item.set_stack(host, rest);
                }
                Some(_) => {}
            }
        } else if let Some(stack) = crate::pkgentity::box_of(host, e.id()) {
            if pass(&*host, &stack) && store.insert(host, level, stack).is_none() {
                let _ = e.discard(host);
            }
        }
    }
}

// ───────────────────────── раздатчик и выбрасыватель ─────────────────────────

struct Shot {
    /// Клетка мира, где сейчас раздатчик.
    pos: IVec3,
    normal: DVec3,
    /// `MovementContext.motion`.
    motion: DVec3,
}

impl Shot {
    fn facing(&self) -> IVec3 {
        nearest(self.normal)
    }
    fn at(&self, reach: f64) -> DVec3 {
        self.pos.as_dvec3() + 0.5 + self.normal * reach
    }
}

/// `Direction.getNearest`: порядок сторон решает ничьи.
fn nearest(v: DVec3) -> IVec3 {
    let mut best = (f64::MIN_POSITIVE, IVec3::NEG_Z);
    for d in [IVec3::NEG_Y, IVec3::Y, IVec3::NEG_Z, IVec3::Z, IVec3::NEG_X, IVec3::X] {
        let k = v.dot(d.as_dvec3());
        if k > best.0 {
            best = (k, d);
        }
    }
    best.1
}

fn face_number(d: IVec3) -> i32 {
    match (d.x, d.y, d.z) {
        (0, -1, 0) => 0,
        (0, 1, 0) => 1,
        (0, 0, -1) => 2,
        (0, 0, 1) => 3,
        (-1, 0, 0) => 4,
        _ => 5,
    }
}

/// `DropperMovementBehaviour.visitNewPosition`.
fn drop_item(host: &mut dyn ServerHost, dim: &str, level: LevelRef, cell: IVec3, dispenser: bool, shot: &Shot, store: &Store) {
    // Ванильный раздатчик: `BlockEntityRef::item_slot` видит только блок-сущности модов.
    let Some(be) = level.capability(host, &ITEMS, cell.to_array(), None) else { return };
    let mut slots: Vec<(usize, ItemStack)> = Vec::new();
    for i in 0..be.size(host).min(9) {
        let Some(mut stack) = slot_of(host, &be, i) else { continue };
        let max = host.max_stack_size(stack.item()).unwrap_or(64);
        if stack.count() == 1 && max != 1 {
            // `tryTopOff`: последний предмет остаётся, пока его нечем пополнить.
            let like = stack.clone();
            let Some(more) = store.extract(host, level, false, max - 1, &|_, s| s.same_item(&like) && s.same_components(&like)) else { continue };
            let full = 1 + more.count();
            let mut next = stack.clone();
            let put = next.set_count(full).is_ok() && set_slot(host, &be, i, Some(&next));
            if !put {
                let _ = store.insert(host, level, more);
                continue;
            }
            stack = next;
        }
        slots.push((i, stack));
    }
    if slots.is_empty() {
        let _ = level.level_event(host, 1001, shot.pos.to_array(), 0);
        return;
    }
    let (slot, stack) = slots.swap_remove(((fx::rand() * slots.len() as f64) as usize).min(slots.len() - 1));
    // Своё хранилище нужно ведру и бутылочке: слот меняется раньше, чем туда что-то кладут.
    let own = Own { be: &be, slot };
    let left = dispense(host, dim, level, dispenser, stack.clone(), shot, store, own);
    let _ = set_slot(host, &be, slot, left.as_ref());
}

#[derive(Clone, Copy)]
struct Own<'a> {
    be: &'a Cap,
    slot: usize,
}

fn slot_of(host: &mut dyn ServerHost, be: &Cap, slot: usize) -> Option<ItemStack> {
    let n = be.amount(host, slot);
    be.resource(host, slot).filter(|_| n > 0)?.to_stack(n)
}

/// Заменить содержимое слота целиком или не менять ничего.
fn set_slot(host: &mut dyn ServerHost, be: &Cap, slot: usize, stack: Option<&ItemStack>) -> bool {
    host.transaction(|h, tx| {
        let had = be.amount(h, slot);
        if let Some(res) = be.resource(h, slot).filter(|_| had > 0)
            && be.extract(h, tx, slot, &res, had) != had
        {
            return Err(());
        }
        match stack {
            Some(s) if be.insert(h, tx, slot, &ItemResource::of(s), s.count()) != s.count() => Err(()),
            _ => Ok(()),
        }
    })
    .is_ok()
}

/// Звук после `execute`: щелчок, выстрел, отказ и т. п.
type Sound = i32;

#[allow(clippy::too_many_arguments)]
fn dispense(host: &mut dyn ServerHost, dim: &str, level: LevelRef, dispenser: bool, stack: ItemStack, shot: &Shot, store: &Store, own: Own<'_>) -> Option<ItemStack> {
    let dir = shot.facing();
    if let Some(left) = into_container(host, level, shot.pos + dir, -dir, &stack) {
        return left;
    }
    let (left, sound) = if dispenser { execute(host, dim, level, stack, shot, store, own) } else { (throw(host, level, stack, shot), 1000) };
    let _ = level.level_event(host, sound, shot.pos.to_array(), 0);
    let _ = level.level_event(host, 2000, shot.pos.to_array(), face_number(dir));
    left
}

/// `HopperBlockEntity.getContainerAt` + `addItem`: внешний `None` — хранилища перед раздатчиком нет.
fn into_container(host: &mut dyn ServerHost, level: LevelRef, at: IVec3, side: IVec3, stack: &ItemStack) -> Option<Option<ItemStack>> {
    let state = state_at(&*host, level, at);
    let cap = if kinetics::block_of(&state).starts_with("minecraft:") {
        level.capability(host, &ITEMS, at.to_array(), transport::dir_of(side))
    } else {
        None
    };
    let cap = cap.or_else(|| {
        let lo = at.as_dvec3();
        level.entities_in(&*host, lo.to_array(), (lo + 1.0).to_array()).unwrap_or_default().into_iter().find_map(|e| {
            let kind = e.kind(&*host)?.id(&*host);
            if !(kind.ends_with("_minecart") || kind.ends_with("chest_boat") || kind.ends_with("chest_raft")) {
                return None;
            }
            e.capability(host, &mod_api::ENTITY_ITEMS, ())
        })
    })?;
    let res = ItemResource::of(stack);
    let went = host.transaction(|h, tx| Ok::<u32, ()>(cap.insert_any(h, tx, &res, 1))).unwrap_or(0);
    Some(if went == 0 { Some(stack.clone()) } else { stack.clone().shrink(1) })
}

/// `DefaultMountedDispenseBehavior.execute` / `spawnItem`: один предмет перед раздатчиком.
fn throw(host: &mut dyn ServerHost, level: LevelRef, stack: ItemStack, shot: &Shot) -> Option<ItemStack> {
    let mut one = stack.clone();
    if one.set_count(1).is_err() {
        return Some(stack);
    }
    let mut at = shot.at(1.0);
    at.y -= if shot.facing().y != 0 { 0.125 } else { 0.15625 };
    let k = fx::rand() * 0.1 + 0.2;
    let g = || crate::materials::experience::gaussian() * 0.0075 * 6.0;
    let v = DVec3::new(g(), g(), g()) + shot.normal * k + shot.motion;
    // `new ItemEntity(level, …)`: без задержки подбора.
    match level.spawn_item_with_motion(host, at.x, at.y, at.z, one, v.to_array(), 0) {
        Ok(Some(_)) => stack.shrink(1),
        _ => Some(stack),
    }
}

/// `ProjectileItem.DispenseConfig` предметов без своего поведения в Create: (сила, разброс).
fn projectile(id: &str) -> Option<(f32, f32)> {
    Some(match id {
        "minecraft:arrow" | "minecraft:tipped_arrow" | "minecraft:spectral_arrow" | "minecraft:egg" | "minecraft:blue_egg" | "minecraft:brown_egg" | "minecraft:snowball" => (1.1, 6.0),
        "minecraft:experience_bottle" => (1.375, 3.0),
        "minecraft:wind_charge" => (1.0, 6.666_666_5),
        // `POTIONS`: сила ×1.25, разброс ×0.5.
        "minecraft:splash_potion" | "minecraft:lingering_potion" => (1.1 * 1.25, 3.0),
        _ => return None,
    })
}

/// `DispenserMovementBehaviour`: поведение по предмету. Остаток и событие звука.
#[allow(clippy::too_many_arguments)]
fn execute(host: &mut dyn ServerHost, dim: &str, level: LevelRef, stack: ItemStack, shot: &Shot, store: &Store, own: Own<'_>) -> (Option<ItemStack>, Sound) {
    let id = stack.item().id(&*host);
    let dir = shot.facing();
    let less = |s: ItemStack| s.shrink(1);
    if let Some((power, uncertainty)) = projectile(&id) {
        let v = shot.normal * power as f64 + shot.motion;
        let what = Native::Shoot { at: shot.at(0.7).to_array(), dir: v.to_array(), power: v.length() as f32, uncertainty };
        return match native(host, dim, shot.pos, dir, &stack, what) {
            Some(_) => (less(stack), 1002),
            None => (Some(stack), 1002),
        };
    }
    match id.as_str() {
        "minecraft:firework_rocket" => {
            let what = Native::Shoot { at: shot.at(0.7).to_array(), dir: shot.normal.to_array(), power: 0.5, uncertainty: 1.0 };
            let done = native(host, dim, shot.pos, dir, &stack, what).is_some();
            (if done { less(stack) } else { Some(stack) }, 1004)
        }
        "minecraft:fire_charge" => {
            let g = || crate::materials::experience::gaussian() * 0.05;
            let v = (DVec3::new(g(), g(), g()) + shot.normal + shot.motion).normalize_or_zero();
            // `AbstractHurtingProjectile`: направление × `accelerationPower` (0.1).
            let what = Native::Shoot { at: shot.at(0.7).to_array(), dir: v.to_array(), power: 0.1, uncertainty: 0.0 };
            let done = native(host, dim, shot.pos, dir, &stack, what).is_some();
            (if done { less(stack) } else { Some(stack) }, 1018)
        }
        "minecraft:tnt" => {
            // `new PrimedTnt` + `push(context.motion)`.
            let turn = fx::rand() * std::f64::consts::TAU;
            let v = DVec3::new(-turn.sin() * 0.02, 0.2, -turn.cos() * 0.02) + shot.motion;
            let mut nbt = Compound::new();
            nbt.insert("fuse".into(), Tag::Short(80));
            nbt.insert("Motion".into(), Tag::List(vec![Tag::Double(v.x.to_bits()), Tag::Double(v.y.to_bits()), Tag::Double(v.z.to_bits())].into()));
            let at = shot.at(0.7);
            if host.summon(dim, "minecraft:tnt", at.to_array(), nbt).is_none() {
                return (Some(stack), 1000);
            }
            let _ = level.play_sound(host, "minecraft:entity.tnt.primed", at.to_array(), SoundSource::Blocks, 1.0, 1.0);
            (less(stack), 1000)
        }
        "minecraft:bucket" => match native(host, dim, shot.pos, dir, &stack, Native::Bucket) {
            Some((Outcome::Done, filled)) => {
                let left = less(stack);
                if let Some(f) = filled {
                    keep(host, level, f, shot, store, own);
                }
                (left, 1000)
            }
            _ => (throw(host, level, stack, shot), 1000),
        },
        "minecraft:glass_bottle" => match native(host, dim, shot.pos, dir, &stack, Native::Bottle) {
            Some((Outcome::Done, Some(filled))) => {
                let left = less(stack);
                keep(host, level, filled, shot, store, own);
                (left, 1000)
            }
            _ => (Some(stack), 1001),
        },
        _ if id.ends_with("_spawn_egg") => {
            // `BlockPos.containing(facing + 0.7)`.
            let target = shot.pos + (shot.normal + 0.7).floor().as_ivec3();
            let motion = (shot.motion * 2.0).to_array();
            let _ = native(host, dim, target - dir, dir, &stack, Native::Egg { motion });
            (less(stack), 1000)
        }
        _ => match native(host, dim, shot.pos, dir, &stack, Native::Vanilla) {
            Some((Outcome::Done, left)) => (left, 1000),
            _ => (throw(host, level, stack, shot), 1000),
        },
    }
}

/// `MountedDispenseBehavior.placeItemInInventory`: в сам раздатчик, в постройку, иначе в мир.
fn keep(host: &mut dyn ServerHost, level: LevelRef, stack: ItemStack, shot: &Shot, store: &Store, own: Own<'_>) {
    let max = host.max_stack_size(stack.item()).unwrap_or(64).max(1);
    let mut rest = stack;
    for i in (0..own.be.size(host).min(9)).filter(|i| *i != own.slot) {
        let next = match slot_of(host, own.be, i) {
            None => rest.clone(),
            Some(s) if s.same_item(&rest) && s.same_components(&rest) && s.count() + rest.count() <= max => {
                let mut sum = s.clone();
                if sum.set_count(s.count() + rest.count()).is_err() {
                    continue;
                }
                sum
            }
            Some(_) => continue,
        };
        if set_slot(host, own.be, i, Some(&next)) {
            return;
        }
    }
    if let Some(r) = store.insert(host, level, rest.clone()) {
        rest = r;
        let _ = throw(host, level, rest, shot);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bells_ring_on_start_and_reversal_only() {
        let v = DVec3::X * 0.1;
        assert!(bell_rings(DVec3::ZERO, v, false));
        assert!(bell_rings(v, -v, false));
        assert!(!bell_rings(v, v * 1.1, false));
        assert!(!bell_rings(v, DVec3::ZERO, false));
        assert!(!bell_rings(v, v, true));
    }

    #[test]
    fn basin_spills_only_when_nearest_to_down() {
        assert!(upside_down(DVec3::NEG_Y));
        assert!(!upside_down(DVec3::X));
        assert!(!upside_down(DVec3::new(0.8, -0.6, 0.0)));
        assert!(upside_down(DVec3::new(0.6, -0.8, 0.0)));
    }

    #[test]
    fn visits_a_place_once_and_on_first_motion() {
        let a = DVec3::new(0.2, 0.5, 0.5);
        assert!(!triggers(a, a, true, false));
        assert!(triggers(a, a, true, true));
        assert!(triggers(a, a + DVec3::X * 0.1, true, false));
        assert!(!triggers(a, a + DVec3::X * 0.1, false, false));
        assert!(triggers(a, a + DVec3::X * 0.9, false, false));
    }

    #[test]
    fn funnel_offsets_follow_create() {
        assert_eq!(funnel_reach(IVec3::X, true), 0.15);
        assert_eq!(funnel_reach(IVec3::X, false), 0.65);
        assert_eq!(funnel_reach(IVec3::Y, true), 0.65);
        assert_eq!(funnel_reach(IVec3::NEG_Y, true), 0.15);
    }

    #[test]
    fn nearest_direction_breaks_ties_in_vanilla_order() {
        assert_eq!(nearest(DVec3::new(1.0, 1.0, 0.0)), IVec3::Y);
        assert_eq!(nearest(DVec3::new(1.0, 0.0, 1.0)), IVec3::Z);
        assert_eq!(nearest(DVec3::new(-0.9, 0.1, 0.2)), IVec3::NEG_X);
        assert_eq!(face_number(IVec3::X), 5);
    }

    #[test]
    fn projectile_settings() {
        assert_eq!(projectile("minecraft:arrow"), Some((1.1, 6.0)));
        assert_eq!(projectile("minecraft:splash_potion"), Some((1.375, 3.0)));
        assert_eq!(projectile("minecraft:stone"), None);
    }
}
