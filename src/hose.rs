//! Create (MIT) — LinearActuatorBlockEntity (ограничение хода от последовательной коробки).
//! Шланговый шкив Create (MIT, см. THIRD_PARTY_NOTICES.md). Перенесены:
//! `HosePulleyBlock` (ось вала, сторона трубы, установка), `HosePulleyBlockEntity` (смещение
//! шланга, внутренний бак 1500 мБ, подсказка очков), `HosePulleyFluidHandler` (налив/забор по
//! 1000 мБ = один блок), `FluidManipulationBehaviour`, `FluidDrainingBehaviour`,
//! `FluidFillingBehaviour` (поиск, порядок, «бесконечный» источник, проверка), `FluidFX.splash`
//! и `HosePulleyRenderer`/`AbstractPulleyRenderer` (катушка, шланг, магнит).
//! Конфиг Create по умолчанию: `hosePulleyRange = 128`, `hosePulleyBlockThreshold = 10000`,
//! `fillInfinite = false`, `bottomlessFluidMode = ALLOW_BY_TAG` (вода, лава),
//! `fluidFillPlaceFluidSourceBlocks = true`.

use crate::cfg;
use super::*;
use mod_api::{BlockUpdateFlags, Compound, Tag};
use std::collections::{BinaryHeap, VecDeque};

pub(crate) const COIL: &str = "create:block/hose_pulley/hose_coil";
const ROPE: &str = "create:block/hose_pulley/rope";
const HALF: &str = "create:block/hose_pulley/rope_half";
const MAGNET: &str = "create:block/hose_pulley/pulley_magnet";
const HALF_MAGNET: &str = "create:block/hose_pulley/rope_half_magnet";
/// `AllSpriteShifts.HOSE_PULLEY_COIL`.
const COIL_SPRITE: &str = "create:block/hose_pulley_coil";
const COIL_SCROLL: &str = "create:block/hose_pulley_coil_scroll";

const KEY: &str = "PbHose";
/// `SmartFluidTank(1500)`.
const CAP: u32 = 1500;
const BUCKET: u32 = 1000;
/// `CFluids.hosePulleyBlockThreshold`; -1 — бездонных водоёмов нет.
fn max_blocks() -> usize {
    usize::try_from(cfg::HOSE_PULLEY_BLOCK_THRESHOLD.get()).unwrap_or(usize::MAX)
}
/// `FluidManipulationBehaviour.searchedPerTick`.
const PER_TICK: usize = 1024;
/// `FluidManipulationBehaviour.validationTimerMin`.
const VALIDATION_MIN: i32 = 160;
/// `SmartBlockEntity.lazyTickRate` по умолчанию.
const LAZY: u32 = 10;

// ───────────────────────── направления ─────────────────────────

pub(crate) fn facing_vec(f: u8) -> Option<IVec3> {
    match kinetics::FACINGS.get(f as usize)? {
        &"north" => Some(IVec3::NEG_Z),
        &"south" => Some(IVec3::Z),
        &"west" => Some(IVec3::NEG_X),
        &"east" => Some(IVec3::X),
        _ => None,
    }
}

/// `Direction.getClockWise` (вид сверху): север → восток → юг → запад.
pub(crate) fn clockwise(d: IVec3) -> IVec3 {
    IVec3::new(-d.z, 0, d.x)
}

fn counter_clockwise(d: IVec3) -> IVec3 {
    IVec3::new(d.z, 0, -d.x)
}

fn facing_of(state: &str) -> Option<IVec3> {
    let f = kinetics::prop(state, "facing")?;
    facing_vec(kinetics::FACINGS.iter().position(|x| *x == f)? as u8)
}

/// `HosePulleyBlock.hasPipeTowards`: труба — с `facing.getCounterClockWise()`.
pub(crate) fn has_pipe_towards(state: &str, side: IVec3) -> bool {
    facing_of(state).is_some_and(|f| counter_clockwise(f) == side)
}

/// Поворот катушки: `partialFacing(HOSE_COIL, state, Direction.get(POSITIVE, shaftAxis))`
/// (`rotateToFace`: по Y на `horizontalAngle` — 90° у оси X, 0° у оси Z).
pub(crate) fn coil_turns(axis: usize) -> (i32, i32) {
    (0, if axis == 0 { 90 } else { 0 })
}

/// `HosePulleyBlock.getStateForPlacement`: `facing` — против часовой от стороны с валом
/// (`HorizontalKineticBlock.getPreferredHorizontalFacing`) или от трубы (развёрнутой); иначе —
/// к игроку.
pub(crate) fn placement(look_horizontal: IVec3, shaft_toward: &dyn Fn(IVec3) -> bool, pipe_toward: &dyn Fn(IVec3) -> bool) -> String {
    let sides = [IVec3::NEG_Z, IVec3::X, IVec3::Z, IVec3::NEG_X];
    let pick = |f: &dyn Fn(IVec3) -> bool| {
        let mut preferred: Option<IVec3> = None;
        for d in sides {
            if f(d) {
                if preferred.is_some_and(|p| kinetics::axis_sign(p).0 != kinetics::axis_sign(d).0) {
                    return None;
                }
                preferred = Some(d);
            }
        }
        preferred
    };
    let preferred = pick(shaft_toward).or_else(|| pick(pipe_toward).map(|d| -d));
    let facing = match preferred {
        Some(p) => counter_clockwise(p),
        None => -look_horizontal,
    };
    let (a, s) = kinetics::axis_sign(facing);
    format!("{}[facing={}]", crate::fluids::HOSE, crate::mech::facing_name(a, s))
}

// ───────────────────────── мир ─────────────────────────

fn still(id: &str) -> String {
    id.replacen(":flowing_", ":", 1)
}

fn same(host: &dyn Host, a: &str, b: &str) -> bool {
    still(a) == still(b) || host.fluid_is_same(a, b)
}

fn is_water(host: &dyn Host, f: &str) -> bool {
    same(host, f, "minecraft:water")
}

fn is_lava(host: &dyn Host, f: &str) -> bool {
    same(host, f, "minecraft:lava")
}

/// Жидкость в клетке (`world.getFluidState`), уже как источник (`convertToStill`); `None` — пусто.
fn fluid_at(host: &dyn Host, level: LevelRef, p: IVec3) -> Option<(String, bool)> {
    let fs = level.fluid_state(host, p.to_array())?;
    if fs.is_empty() {
        return None;
    }
    Some((still(&fs.fluid.id(host)), fs.source))
}

fn state_str(host: &dyn Host, level: LevelRef, p: IVec3) -> String {
    crate::transport::state_at(host, level, p)
}

/// `LiquidBlock` (блок самой жидкости): его уровень, иначе `None`.
fn liquid_level(host: &dyn Host, level: LevelRef, p: IVec3, s: &str) -> Option<u8> {
    let (f, _) = fluid_at(host, level, p)?;
    if kinetics::block_of(s) != f {
        return None;
    }
    Some(kinetics::prop(s, "level").and_then(|v| v.parse().ok()).unwrap_or(0))
}

fn no_collision(host: &dyn Host, level: LevelRef, p: IVec3) -> bool {
    let b = p.as_dvec3();
    !level.has_collisions(host, [b.x, b.y, b.z, b.x + 1.0, b.y + 1.0, b.z + 1.0]).unwrap_or(true)
}

fn replaceable(host: &dyn Host, level: LevelRef, p: IVec3) -> bool {
    level.block_state(host, p.to_array()).and_then(|b| host.block_states().replaceable(b)).unwrap_or(false)
}

fn set_state(host: &mut dyn ServerHost, level: LevelRef, p: IVec3, s: &str) {
    // `setBlock(pos, state, 2 | 16)`: клиентам, без обновления соседей.
    if let Some(id) = host.block_state_id(s) {
        let _ = level.set_block(host, p.to_array(), id, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::KNOWN_SHAPE);
    }
}

#[derive(PartialEq)]
enum Pull {
    Source,
    Flowing,
    None,
}

/// `FluidDrainingBehaviour.canPullFluidsFrom`.
fn can_pull_from(host: &dyn Host, level: LevelRef, p: IVec3) -> Pull {
    let s = state_str(host, level, p);
    if kinetics::prop(&s, "waterlogged") == Some("true") {
        return Pull::Source;
    }
    if let Some(l) = liquid_level(host, level, p, &s) {
        return if l == 0 { Pull::Source } else { Pull::Flowing };
    }
    if fluid_at(host, level, p).is_some() && no_collision(host, level, p) {
        return Pull::Source;
    }
    Pull::None
}

/// `FluidManipulationBehaviour.canDrainInfinitely`: `hosePulleyBlockThreshold` и `bottomlessFluidMode`.
fn can_drain_infinitely(host: &dyn Host, fluid: Option<&str>) -> bool {
    let Some(f) = fluid.filter(|_| cfg::HOSE_PULLEY_BLOCK_THRESHOLD.get() != -1) else { return false };
    let tagged = |tag: &str| host.fluid_in_tag(f, tag);
    match cfg::BOTTOMLESS_FLUID_MODE.get() {
        "ALLOW_ALL" => true,
        "DENY_ALL" => false,
        "DENY_BY_TAG" => tagged("create:bottomless/deny") != Some(true),
        _ => tagged("create:bottomless/allow").unwrap_or_else(|| is_water(host, f) || is_lava(host, f)),
    }
}

/// `FluidManipulationBehaviour.playEffect`: звук ведра и брызги (`FluidSplashPacket`).
fn play_effect(host: &mut dyn ServerHost, level: LevelRef, p: IVec3, fluid: &str, fill: bool) {
    let lava = is_lava(&*host, fluid);
    let sound = match (fill, lava) {
        (true, true) => "minecraft:item.bucket.fill_lava",
        (true, false) => "minecraft:item.bucket.fill",
        (false, true) => "minecraft:item.bucket.empty_lava",
        (false, false) => "minecraft:item.bucket.empty",
    };
    let c = p.as_dvec3() + 0.5;
    crate::sounds::play(host, level, sound, [c.x, c.y, c.z], mod_api::SoundSource::Blocks, 0.3, 1.0);
    crate::fx::fluid_splash(host, level, p, fluid);
}

struct NotLoaded;

/// Очередь с приоритетом `comparePositions`: выше, дальше по шагам, дальше от корня — раньше
/// (у заливки — наоборот).
#[derive(Default)]
struct Queue {
    heap: BinaryHeap<((i32, i32, i64), [i32; 3], i32)>,
    reverse: bool,
}

impl Queue {
    fn push(&mut self, root: Option<IVec3>, pos: IVec3, dist: i32) {
        let r = root.unwrap_or(pos);
        let d = pos - r;
        let sq = (d.x as i64).pow(2) + (d.y as i64).pow(2) + (d.z as i64).pow(2);
        let key = if self.reverse { (-pos.y, -dist, -sq) } else { (pos.y, dist, sq) };
        self.heap.push((key, pos.to_array(), dist));
    }
    fn first(&self) -> Option<(IVec3, i32)> {
        self.heap.peek().map(|(_, p, d)| (IVec3::from_array(*p), *d))
    }
    fn dequeue(&mut self) {
        self.heap.pop();
    }
    fn clear(&mut self) {
        self.heap.clear();
    }
    fn is_empty(&self) -> bool {
        self.heap.is_empty()
    }
}

// ───────────────────────── FluidManipulationBehaviour ─────────────────────────

#[derive(Default)]
struct Manip {
    area: Option<(IVec3, IVec3)>,
    root: Option<IVec3>,
    infinite: bool,
    counterpart: bool,
    frontier: VecDeque<(IVec3, i32)>,
    visited: HashSet<IVec3>,
    revalidate_in: i32,
}

fn encapsulate(area: &mut Option<(IVec3, IVec3)>, p: IVec3) {
    *area = Some(match *area {
        Some((a, b)) => (a.min(p), b.max(p)),
        None => (p, p),
    });
}

impl Manip {
    // FluidManipulationBehaviour.write/read. Пустой массив стирает предыдущую
    // область и при частичной записи NBT из обработчика насоса.
    fn snapshot(&self) -> Tag {
        let mut values = Vec::new();
        if let Some(root) = self.root {
            values.extend(root.to_array());
            values.push(self.infinite as i32);
            if let Some((a, b)) = self.area {
                values.extend(a.to_array());
                values.extend(b.to_array());
            }
        }
        Tag::IntArray(values)
    }

    fn restore(&mut self, tag: Option<&Tag>) {
        let Some(Tag::IntArray(v)) = tag else { return };
        if !matches!(v.len(), 4 | 10) { return; }
        let root = IVec3::from_slice(v);
        self.root = Some(root);
        self.infinite = v[3] != 0;
        if v.len() == 10 {
            let a = IVec3::from_slice(&v[4..]);
            let b = IVec3::from_slice(&v[7..]);
            if a.cmple(b).all() && [a, b].iter().all(|p| p.as_dvec3().distance_squared(root.as_dvec3()) <= 3. * (cfg::HOSE_PULLEY_RANGE.get() as f64).powi(2)) {
                self.area = Some((a, b));
            }
        }
    }

    fn set_validation_timer(&mut self) {
        // `max(160, maxBlocks / searchedPerTick + 1)`.
        self.revalidate_in = VALIDATION_MIN.max((cfg::HOSE_PULLEY_BLOCK_THRESHOLD.get() / PER_TICK as i32) + 1);
    }
    fn set_long_validation_timer(&mut self) {
        self.set_validation_timer();
        self.revalidate_in *= 2;
    }
    /// `FluidManipulationBehaviour.reset`: жидкость вокруг тронутой области снова потечёт.
    fn reset(&mut self, host: &dyn Host, level: LevelRef, pending: &mut Vec<(IVec3, u64)>, now: u64) {
        if let Some((a, b)) = self.area.take() {
            for x in a.x - 1..=b.x + 1 {
                for y in a.y - 1..=b.y + 1 {
                    for z in a.z - 1..=b.z + 1 {
                        let p = IVec3::new(x, y, z);
                        if fluid_at(host, level, p).is_some() {
                            pending.push((p, now + (crate::fx::rand() * 5.0) as u64));
                        }
                    }
                }
            }
        }
        self.set_validation_timer();
        self.frontier.clear();
        self.visited.clear();
        self.infinite = false;
    }
}

/// `FluidManipulationBehaviour.search`.
fn search(host: &dyn Host, level: LevelRef, root: IVec3, mut fluid: Option<String>, frontier: &mut VecDeque<(IVec3, i32)>, visited: &mut HashSet<IVec3>, add: &mut dyn FnMut(IVec3, i32), down: bool) -> Result<Option<String>, NotLoaded> {
    let range_sq = (cfg::HOSE_PULLEY_RANGE.get() as i64) * (cfg::HOSE_PULLEY_RANGE.get() as i64);
    let mut i = 0;
    while i < PER_TICK && !frontier.is_empty() && (visited.len() <= max_blocks() || !can_drain_infinitely(host, fluid.as_deref())) {
        i += 1;
        let (pos, dist) = frontier.pop_front().unwrap();
        if visited.contains(&pos) {
            continue;
        }
        visited.insert(pos);
        if !level.is_loaded(host, pos.to_array()) {
            return Err(NotLoaded);
        }
        let Some((current, _)) = fluid_at(host, level, pos) else { continue };
        let f = fluid.get_or_insert_with(|| current.clone()).clone();
        if !same(host, &current, &f) {
            continue;
        }
        add(pos, dist);
        for side in [IVec3::NEG_Y, IVec3::Y, IVec3::NEG_Z, IVec3::Z, IVec3::NEG_X, IVec3::X] {
            if !down && side == IVec3::NEG_Y {
                continue;
            }
            let next = pos + side;
            if !level.is_loaded(host, next.to_array()) {
                return Err(NotLoaded);
            }
            if visited.contains(&next) {
                continue;
            }
            let d = next - root;
            if (d.x as i64).pow(2) + (d.y as i64).pow(2) + (d.z as i64).pow(2) > range_sq {
                continue;
            }
            let Some((_, source)) = fluid_at(host, level, next) else { continue };
            // Вверх по текучей жидкости — только на одной вертикали с корнем.
            if !source && side == IVec3::Y && !(next.x == root.x && next.z == root.z) {
                continue;
            }
            frontier.push_back((next, dist + 1));
        }
    }
    Ok(fluid)
}

// ───────────────────────── FluidDrainingBehaviour ─────────────────────────

#[derive(Default)]
struct Drainer {
    m: Manip,
    queue: Queue,
    validation_set: HashSet<IVec3>,
    validation_frontier: VecDeque<(IVec3, i32)>,
    validation_visited: HashSet<IVec3>,
    new_validation_set: HashSet<IVec3>,
    is_valid: bool,
    fluid: Option<String>,
    /// Клетка самого шкива (`blockEntity.getBlockPos()` в `checkValid`).
    be: IVec3,
}

impl Drainer {
    fn new() -> Self {
        let mut d = Drainer::default();
        d.m.set_validation_timer();
        d
    }

    fn tick(&mut self, host: &dyn Host, level: LevelRef, be: IVec3, pending: &mut Vec<(IVec3, u64)>, now: u64) {
        self.be = be;
        if let Some(root) = self.m.root {
            self.is_valid = check_valid(host, level, root, be);
        }
        if !self.m.frontier.is_empty() {
            self.continue_search(host, level);
            return;
        }
        if !self.validation_frontier.is_empty() {
            self.continue_validation(host, level, pending, now);
            return;
        }
        if self.m.revalidate_in > 0 {
            self.m.revalidate_in -= 1;
        }
    }

    fn continue_search(&mut self, host: &dyn Host, level: LevelRef) {
        let root = self.m.root.unwrap_or_default();
        let r = self.m.root;
        let (queue, set) = (&mut self.queue, &mut self.validation_set);
        let found = search(host, level, root, self.fluid.clone(), &mut self.m.frontier, &mut self.m.visited, &mut |p, d| {
            queue.push(r, p, d);
            set.insert(p);
        }, false);
        match found {
            Ok(f) => self.fluid = f,
            Err(NotLoaded) => {
                self.m.frontier.clear();
                self.m.visited.clear();
            }
        }
        if self.m.visited.len() >= max_blocks() && can_drain_infinitely(host, self.fluid.as_deref()) && !self.queue.is_empty() {
            self.m.infinite = true;
            let first = self.queue.first().unwrap().0;
            self.m.frontier.clear();
            self.m.visited.clear();
            self.queue.clear();
            self.queue.push(self.m.root, first, 0);
            return;
        }
        if !self.m.frontier.is_empty() {
            return;
        }
        self.m.visited.clear();
    }

    fn continue_validation(&mut self, host: &dyn Host, level: LevelRef, pending: &mut Vec<(IVec3, u64)>, now: u64) {
        let root = self.m.root.unwrap_or_default();
        let set = &mut self.new_validation_set;
        let r = search(host, level, root, self.fluid.clone(), &mut self.validation_frontier, &mut self.validation_visited, &mut |p, _| {
            set.insert(p);
        }, false);
        if r.is_err() {
            self.validation_frontier.clear();
            self.validation_visited.clear();
            self.m.set_long_validation_timer();
            return;
        }
        if self.validation_visited.len() >= max_blocks() && can_drain_infinitely(host, self.fluid.as_deref()) {
            if !self.m.infinite {
                self.reset(host, level, pending, now);
            }
            self.validation_frontier.clear();
            self.m.set_long_validation_timer();
            return;
        }
        if !self.validation_frontier.is_empty() {
            return;
        }
        if self.m.infinite {
            self.reset(host, level, pending, now);
            return;
        }
        self.validation_set = std::mem::take(&mut self.new_validation_set);
        self.validation_visited.clear();
    }

    fn reset(&mut self, host: &dyn Host, level: LevelRef, pending: &mut Vec<(IVec3, u64)>, now: u64) {
        self.m.reset(host, level, pending, now);
        self.fluid = None;
        self.m.root = None;
        self.queue.clear();
        self.validation_set.clear();
        self.new_validation_set.clear();
        self.validation_frontier.clear();
        self.validation_visited.clear();
    }

    fn rebuild_context(&mut self, host: &dyn Host, level: LevelRef, root: IVec3, pending: &mut Vec<(IVec3, u64)>, now: u64) {
        self.reset(host, level, pending, now);
        self.m.root = Some(root);
        self.m.area = Some((root, root));
        if self.is_valid {
            self.m.frontier.push_back((root, 0));
        }
    }

    fn revalidate(&mut self, root: IVec3) {
        self.validation_frontier.clear();
        self.validation_visited.clear();
        self.new_validation_set.clear();
        self.validation_frontier.push_back((root, 0));
        self.m.set_validation_timer();
    }

    fn soft_reset(&mut self, root: IVec3) {
        self.queue.clear();
        self.validation_set.clear();
        self.new_validation_set.clear();
        self.validation_frontier.clear();
        self.validation_visited.clear();
        self.m.visited.clear();
        self.m.infinite = false;
        self.m.set_validation_timer();
        self.m.frontier.push_back((root, 0));
    }

    fn is_searching(&self) -> bool {
        !self.m.frontier.is_empty()
    }

    /// `FluidDrainingBehaviour.pullNext`.
    fn pull_next(&mut self, host: &mut dyn ServerHost, level: LevelRef, root: IVec3, simulate: bool, pending: &mut Vec<(IVec3, u64)>, now: u64) -> bool {
        if !self.m.frontier.is_empty() {
            return false;
        }
        if self.m.root != Some(root) {
            self.rebuild_context(&*host, level, root, pending, now);
            return false;
        }
        if self.m.counterpart {
            self.m.counterpart = false;
            self.soft_reset(root);
            return false;
        }
        if self.m.area.is_none() {
            self.m.area = Some((root, root));
        }
        if !self.queue.is_empty() && !self.is_valid {
            self.rebuild_context(&*host, level, root, pending, now);
            return false;
        }
        if self.validation_frontier.is_empty() && !self.queue.is_empty() && !simulate && self.m.revalidate_in == 0 {
            self.revalidate(root);
        }
        if self.m.infinite {
            if let Some(f) = self.fluid.clone() {
                play_effect(host, level, root, &f, true);
            }
            return true;
        }
        while let Some((pos, _)) = self.queue.first() {
            let s = state_str(&*host, level, pos);
            let mut emptied = s.clone();
            let mut fluid: Option<String> = None;
            if kinetics::prop(&s, "waterlogged") == Some("true") {
                emptied = plotsrv::with_prop(&s, "waterlogged", "false");
                fluid = Some("minecraft:water".to_owned());
            } else if let Some(l) = liquid_level(&*host, level, pos, &s) {
                emptied = "minecraft:air".to_owned();
                if l == 0 {
                    fluid = fluid_at(&*host, level, pos).map(|f| f.0);
                } else {
                    // Текучая жидкость стирается без выхода.
                    encapsulate(&mut self.m.area, pos);
                    set_state(host, level, pos, "minecraft:air");
                    self.queue.dequeue();
                    if self.queue.is_empty() {
                        if let Some(r) = self.m.root {
                            self.is_valid = check_valid(&*host, level, r, self.be);
                        }
                        self.reset(&*host, level, pending, now);
                    }
                    continue;
                }
            } else if let Some((f, _)) = fluid_at(&*host, level, pos)
                && no_collision(&*host, level, pos)
            {
                fluid = Some(f);
                emptied = "minecraft:air".to_owned();
            }
            let mine = self.fluid.get_or_insert_with(|| fluid.clone().unwrap_or_default()).clone();
            if !fluid.as_deref().is_some_and(|f| same(&*host, &mine, f)) {
                self.queue.dequeue();
                if self.queue.is_empty() {
                    if let Some(r) = self.m.root {
                        self.is_valid = check_valid(&*host, level, r, self.be);
                    }
                    self.reset(&*host, level, pending, now);
                }
                continue;
            }
            if simulate {
                return true;
            }
            let fluid = fluid.unwrap();
            play_effect(host, level, pos, &fluid, true);
            set_state(host, level, pos, &emptied);
            // Растение на опустевшей жидкости (кувшинка, лягушачья икра) не держится.
            let above = state_str(&*host, level, pos + IVec3::Y);
            if fluid_at(&*host, level, pos + IVec3::Y).is_none() && matches!(kinetics::block_of(&above), "minecraft:lily_pad" | "minecraft:frogspawn") {
                set_state(host, level, pos + IVec3::Y, "minecraft:air");
            }
            encapsulate(&mut self.m.area, pos);
            self.queue.dequeue();
            if self.queue.is_empty() {
                if let Some(r) = self.m.root {
                    self.is_valid = check_valid(&*host, level, r, self.be);
                }
                self.reset(&*host, level, pending, now);
            } else if !self.validation_set.contains(&pos) {
                self.reset(&*host, level, pending, now);
            }
            return true;
        }
        if self.m.root.is_none() {
            return false;
        }
        if self.is_valid {
            self.rebuild_context(&*host, level, root, pending, now);
        }
        false
    }

    /// `getDrainableFluid`: 1000 мБ жидкости, если сейчас можно забрать блок.
    fn drainable(&mut self, host: &mut dyn ServerHost, level: LevelRef, root: IVec3, pending: &mut Vec<(IVec3, u64)>, now: u64) -> Option<String> {
        if self.fluid.is_none() || self.is_searching() || !self.pull_next(host, level, root, true, pending, now) {
            return None;
        }
        self.fluid.clone().filter(|f| !f.is_empty())
    }
}

/// `FluidDrainingBehaviour.checkValid`: под концом шланга есть источник (или текучая жидкость,
/// что ведёт к источнику вверх по столбу).
fn check_valid(host: &dyn Host, level: LevelRef, root: IVec3, be: IVec3) -> bool {
    let mut cur = root;
    let mut timeout = 1000;
    while timeout > 0 && root != be {
        timeout -= 1;
        match can_pull_from(host, level, cur) {
            Pull::Flowing => {
                for d in [IVec3::NEG_Y, IVec3::Y, IVec3::NEG_Z, IVec3::Z, IVec3::NEG_X, IVec3::X] {
                    if can_pull_from(host, level, cur + d) == Pull::Source {
                        return true;
                    }
                }
                cur += IVec3::Y;
            }
            Pull::Source => return true,
            Pull::None => break,
        }
    }
    false
}

// ───────────────────────── FluidFillingBehaviour ─────────────────────────

#[derive(PartialEq)]
enum Space {
    Fillable,
    Filled,
    Blocking,
}

struct Filler {
    m: Manip,
    queue: Queue,
    inf_frontier: VecDeque<(IVec3, i32)>,
    inf_visited: HashSet<IVec3>,
}

impl Filler {
    fn new() -> Self {
        let mut m = Manip::default();
        m.set_validation_timer();
        m.revalidate_in = 1;
        Filler { m, queue: Queue { heap: BinaryHeap::new(), reverse: true }, inf_frontier: VecDeque::new(), inf_visited: HashSet::new() }
    }

    fn tick(&mut self, host: &dyn Host, level: LevelRef, pending: &mut Vec<(IVec3, u64)>, now: u64) {
        if !self.inf_frontier.is_empty()
            && let Some(root) = self.m.root
            && let Some((f, _)) = fluid_at(host, level, root)
        {
            self.continue_validation(host, level, root, f, pending, now);
        }
        if self.m.revalidate_in > 0 {
            self.m.revalidate_in -= 1;
        }
    }

    fn continue_validation(&mut self, host: &dyn Host, level: LevelRef, root: IVec3, fluid: String, pending: &mut Vec<(IVec3, u64)>, now: u64) {
        // Create добавляет найденное обратно в ту же очередь — оно тут же отсеивается как
        // посещённое; итог тот же.
        if search(host, level, root, Some(fluid), &mut self.inf_frontier, &mut self.inf_visited, &mut |_, _| {}, true).is_err() {
            self.inf_frontier.clear();
            self.inf_visited.clear();
            self.m.set_long_validation_timer();
            return;
        }
        if self.inf_visited.len() >= max_blocks() {
            if !self.m.infinite {
                self.reset(host, level, pending, now);
                self.m.infinite = true;
            }
            self.inf_frontier.clear();
            self.m.set_long_validation_timer();
            return;
        }
        if !self.inf_frontier.is_empty() {
            return;
        }
        if self.m.infinite {
            self.reset(host, level, pending, now);
            return;
        }
        self.inf_visited.clear();
    }

    fn reset(&mut self, host: &dyn Host, level: LevelRef, pending: &mut Vec<(IVec3, u64)>, now: u64) {
        self.m.reset(host, level, pending, now);
        self.queue.clear();
        self.inf_frontier.clear();
        self.inf_visited.clear();
    }

    fn soft_reset(&mut self, root: IVec3) {
        self.m.visited.clear();
        self.queue.clear();
        self.queue.push(Some(root), root, 0);
        self.m.infinite = false;
        self.m.set_validation_timer();
    }

    /// `FluidFillingBehaviour.getAtPos`.
    fn space_at(host: &dyn Host, level: LevelRef, p: IVec3, fluid: &str) -> Space {
        let s = state_str(host, level, p);
        if let Some(w) = kinetics::prop(&s, "waterlogged") {
            return if is_water(host, fluid) {
                if w == "true" { Space::Filled } else { Space::Fillable }
            } else {
                Space::Blocking
            };
        }
        let here = fluid_at(host, level, p);
        if let Some(l) = liquid_level(host, level, p, &s) {
            return if l == 0 {
                if here.is_some_and(|(f, _)| same(host, &f, fluid)) { Space::Filled } else { Space::Blocking }
            } else {
                Space::Fillable
            };
        }
        if let Some((f, _)) = here
            && no_collision(host, level, p)
        {
            return if same(host, &f, fluid) { Space::Filled } else { Space::Blocking };
        }
        if can_be_replaced_by_fluid(host, level, p, &s) { Space::Fillable } else { Space::Blocking }
    }

    /// `FluidFillingBehaviour.tryDeposit`.
    fn try_deposit(&mut self, host: &mut dyn ServerHost, level: LevelRef, fluid: &str, root: IVec3, simulate: bool, pending: &mut Vec<(IVec3, u64)>, now: u64) -> bool {
        if self.m.root != Some(root) {
            self.reset(&*host, level, pending, now);
            self.m.root = Some(root);
            self.queue.push(Some(root), root, 0);
            self.m.area = Some((root, root));
            return false;
        }
        if self.m.counterpart {
            self.m.counterpart = false;
            self.soft_reset(root);
            return false;
        }
        if self.m.area.is_none() {
            self.m.area = Some((root, root));
        }
        if self.m.revalidate_in == 0 {
            self.m.visited.clear();
            self.inf_frontier.clear();
            self.inf_visited.clear();
            self.inf_frontier.push_back((root, 0));
            self.m.set_validation_timer();
            self.soft_reset(root);
        }
        let evaporate = level.dimension_type(&*host).is_some_and(|d| d.water_evaporates) && is_water(&*host, fluid);
        let sources = cfg::FLUID_FILL_PLACE_FLUID_SOURCE_BLOCKS.get();
        if (self.m.infinite && !cfg::FILL_INFINITE.get()) || evaporate || !sources {
            let equivalent = fluid_at(&*host, level, root).is_some_and(|(f, _)| same(&*host, &f, fluid));
            if !equivalent && !evaporate && sources {
                return false;
            }
            if simulate {
                return true;
            }
            play_effect(host, level, root, fluid, false);
            if evaporate {
                let c = root.as_dvec3() + 0.5;
                let pitch = 2.6 + (crate::fx::rand() - crate::fx::rand()) as f32 * 0.8;
                let _ = level.play_sound(host, "minecraft:block.fire.extinguish", [c.x, c.y, c.z], mod_api::SoundSource::Blocks, 0.5, pitch);
            }
            return true;
        }
        let range_sq = (cfg::HOSE_PULLEY_RANGE.get() as i64) * (cfg::HOSE_PULLEY_RANGE.get() as i64);
        let mut success = false;
        let mut i = 0;
        while !success && i < PER_TICK {
            let Some((pos, dist)) = self.queue.first() else { break };
            i += 1;
            if self.m.visited.contains(&pos) {
                self.queue.dequeue();
                continue;
            }
            if !simulate {
                self.m.visited.insert(pos);
            }
            if self.m.visited.len() >= max_blocks() {
                self.m.infinite = true;
                if !cfg::FILL_INFINITE.get() {
                    self.m.visited.clear();
                    self.queue.clear();
                    return false;
                }
            }
            let space = Self::space_at(&*host, level, pos, fluid);
            if space == Space::Blocking {
                continue;
            }
            if space == Space::Fillable {
                success = true;
                if !simulate {
                    play_effect(host, level, pos, fluid, false);
                    let s = state_str(&*host, level, pos);
                    if kinetics::prop(&s, "waterlogged").is_some() && is_water(&*host, fluid) {
                        // `updatePostWaterlogging`: залитое гаснет.
                        let mut w = plotsrv::with_prop(&s, "waterlogged", "true");
                        if kinetics::prop(&w, "lit").is_some() {
                            w = plotsrv::with_prop(&w, "lit", "false");
                        }
                        set_state(host, level, pos, &w);
                    } else {
                        // `replaceBlock`: что было в клетке — выпадает.
                        if !matches!(kinetics::block_of(&s), "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air") && liquid_level(&*host, level, pos, &s).is_none() {
                            if let Ok(Some(drops)) = level.block_drops(host, pos.to_array(), None, None) {
                                for stack in drops {
                                    let _ = level.pop_resource(host, pos.to_array(), stack);
                                }
                            }
                        }
                        set_state(host, level, pos, &still(fluid));
                    }
                    // Очищаем свою очередь, у Horizon нет доступа к LevelTicks.clearArea.
                    pending.retain(|(cell, _)| *cell != pos);
                    encapsulate(&mut self.m.area, pos);
                }
            }
            if simulate && success {
                return true;
            }
            self.m.visited.insert(pos);
            self.queue.dequeue();
            for side in [IVec3::NEG_Y, IVec3::NEG_Z, IVec3::Z, IVec3::NEG_X, IVec3::X] {
                let next = pos + side;
                if self.m.visited.contains(&next) {
                    continue;
                }
                let d = next - root;
                if (d.x as i64).pow(2) + (d.y as i64).pow(2) + (d.z as i64).pow(2) > range_sq {
                    continue;
                }
                if Self::space_at(&*host, level, next, fluid) != Space::Blocking {
                    self.queue.push(self.m.root, next, dist + 1);
                }
            }
        }
        success
    }
}

/// `FluidFillingBehaviour.canBeReplacedByFluid`.
fn can_be_replaced_by_fluid(host: &dyn Host, level: LevelRef, p: IVec3, s: &str) -> bool {
    let b = kinetics::block_of(s);
    let tag = |t: &str| level.block_state(host, p.to_array()).is_some_and(|st| host.block_in_tag(st.block(), t).unwrap_or(false));
    if tag("minecraft:doors") || tag("minecraft:all_signs") {
        return false;
    }
    if matches!(b, "minecraft:ladder" | "minecraft:sugar_cane" | "minecraft:bubble_column" | "minecraft:nether_portal" | "minecraft:end_portal" | "minecraft:end_gateway" | "minecraft:structure_void") {
        return false;
    }
    // `!blocksMotion()`.
    b == "minecraft:cobweb" || b == "minecraft:bamboo_sapling" || no_collision(host, level, p)
}

// ───────────────────────── HosePulleyBlockEntity ─────────────────────────

struct Hose {
    offset: f32,
    moving: bool,
    tank: Option<(String, u32)>,
    drainer: Drainer,
    filler: Filler,
    speed: f64,
    move_per_tick: f32,
    ticks: u64,
    pending: Vec<(IVec3, u64)>,
}

static HOSES: Mutex<Option<HashMap<(String, IVec3), Hose>>> = Mutex::new(None);

fn hoses<R>(f: impl FnOnce(&mut HashMap<(String, IVec3), Hose>) -> R) -> R {
    let mut g = HOSES.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(HashMap::new))
}

pub(crate) fn clear_server() {
    *HOSES.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// Шкив снят или заменён.
pub(crate) fn forget(dim: &str, p: IVec3) {
    hoses(|m| m.remove(&(dim.to_owned(), p)));
}

/// Содержимое внутреннего бака и его вместимость для датчиков и передатчика.
pub(crate) fn observed(host: &dyn Host, level: LevelRef, dim: &str, p: IVec3) -> (Option<(String, u32)>, u32) {
    hoses(|m| {
        let Some(h) = m.get(&(dim.to_owned(), p)) else { return (None, CAP) };
        if h.tank.as_ref().is_some_and(|(_, amount)| *amount > 0) {
            return (h.tank.clone(), CAP);
        }
        // getFluidInTank показывает уже найденный источник. Наблюдатель не меняет очередь.
        let root = root_of(p, h.offset);
        let d = &h.drainer;
        if d.m.root != Some(root) || d.is_searching() || d.m.counterpart || !d.is_valid {
            return (None, CAP);
        }
        let Some(fluid) = d.fluid.as_ref().filter(|f| !f.is_empty()) else { return (None, CAP) };
        if d.m.infinite {
            return (Some((fluid.clone(), BUCKET)), CAP);
        }
        let Some((candidate, _)) = d.queue.first() else { return (None, CAP) };
        if can_pull_from(host, level, candidate) == Pull::Source
            && fluid_at(host, level, candidate).is_some_and(|(f, _)| same(host, &f, fluid))
        {
            (Some((fluid.clone(), BUCKET)), CAP)
        } else {
            (None, CAP)
        }
    })
}

fn load(nbt: &Compound) -> Hose {
    let mut h = Hose { offset: 0.0, moving: true, tank: None, drainer: Drainer::new(), filler: Filler::new(), speed: 0.0, move_per_tick: 0.0, ticks: 0, pending: Vec::new() };
    if let Some(Tag::Compound(c)) = nbt.get(&KEY.into()) {
        if let Some(Tag::Float(f)) = c.get(&"Offset".into()) {
            h.offset = f32::from_bits(*f);
        }
        h.drainer.m.restore(c.get(&"Draining".into()));
        h.filler.m.restore(c.get(&"Filling".into()));
        if let Some(root) = h.drainer.m.root && h.drainer.m.area.is_some() {
            h.drainer.m.frontier.push_back((root, 0));
        }
        if let Some(root) = h.filler.m.root {
            h.filler.queue.push(Some(root), root, 0);
        }
        if let (Some(Tag::String(f)), Some(Tag::Int(a))) = (c.get(&"Fluid".into()), c.get(&"Amount".into()))
            && *a > 0
        {
            h.tank = Some((f.to_string_lossy(), *a as u32));
        }
    }
    h
}

/// Сдвиг шланга за тик: `convertToLinear(speed) = speed / 512`.
fn movement(dim: &str, pos: IVec3, speed: f64) -> f32 {
    (crate::sequencer::limit_distance(dim, pos, speed) / 512.0) as f32
}

fn root_of(pos: IVec3, offset: f32) -> IVec3 {
    pos - IVec3::Y * offset.ceil() as i32
}

/// Тик блок-сущности шкива (`SmartBlockEntity.tick`: ленивый тик, поведения, затем свой тик).
pub(crate) fn be_tick(host: &mut dyn ServerHost, dim: &str, level: LevelRef, pos: IVec3, nbt: &mut Compound) -> bool {
    let key = (dim.to_owned(), pos);
    let mut h = hoses(|m| m.remove(&key)).unwrap_or_else(|| load(nbt));
    let now = h.ticks;
    h.ticks += 1;
    let speed = crate::mech::speed_at(dim, pos);
    if speed != h.speed {
        h.speed = speed;
        on_speed_changed(&*host, level, dim, pos, &mut h);
    }
    let mv = movement(dim, pos, speed);
    h.move_per_tick = mv;
    // `lazyTick`.
    if now % LAZY as u64 == 0 && !h.moving {
        let ceil = (h.offset + mv).ceil() as i32;
        if mv > 0.0 && replaceable(&*host, level, pos - IVec3::Y * ceil) {
            h.moving = true;
            let (d, f, p) = (&mut h.drainer, &mut h.filler, &mut h.pending);
            d.reset(&*host, level, p, now);
            f.reset(&*host, level, p, now);
        }
    }
    {
        let (d, f, p) = (&mut h.drainer, &mut h.filler, &mut h.pending);
        d.tick(&*host, level, pos, p, now);
        f.tick(&*host, level, p, now);
    }
    // `HosePulleyBlockEntity.tick`.
    let mut new = h.offset + mv;
    if new < 0.0 {
        new = 0.0;
        h.moving = false;
    }
    if !replaceable(&*host, level, pos - IVec3::Y * new.ceil() as i32) {
        new = new.trunc();
        h.moving = false;
    }
    if speed == 0.0 {
        h.moving = false;
    }
    h.offset = new;
    // Отложенные тики жидкости (`scheduleTick` через 0..4 тика).
    if !h.pending.is_empty() {
        let due: Vec<IVec3> = h.pending.iter().filter(|(_, t)| *t <= now).map(|(p, _)| *p).collect();
        h.pending.retain(|(_, t)| *t > now);
        for p in due {
            let _ = level.fluid_tick(host, p.to_array());
        }
    }
    let tag = save(&h);
    hoses(|m| m.insert(key, h));
    if nbt.get(&KEY.into()) != Some(&Tag::Compound(tag.clone())) {
        nbt.insert(KEY.into(), Tag::Compound(tag));
        host.block_entity_sync(pos.to_array());
        return true;
    }
    false
}

fn on_speed_changed(host: &dyn Host, level: LevelRef, dim: &str, pos: IVec3, h: &mut Hose) {
    h.moving = true;
    if h.speed == 0.0 {
        h.offset = h.offset.round();
        h.moving = false;
    }
    if h.moving {
        let new = h.offset + movement(dim, pos, h.speed);
        if new < 0.0 {
            h.moving = false;
        }
        if !replaceable(host, level, pos - IVec3::Y * new.ceil() as i32) {
            h.moving = false;
        }
        if h.moving {
            let now = h.ticks;
            let (d, f, p) = (&mut h.drainer, &mut h.filler, &mut h.pending);
            d.reset(host, level, p, now);
            f.reset(host, level, p, now);
        }
    }
}

fn save(h: &Hose) -> Compound {
    let mut c = Compound::new();
    c.insert("Offset".into(), Tag::Float(h.offset.to_bits()));
    c.insert("Draining".into(), h.drainer.m.snapshot());
    c.insert("Filling".into(), h.filler.m.snapshot());
    if let Some((f, a)) = &h.tank {
        c.insert("Fluid".into(), Tag::String(f.as_str().into()));
        c.insert("Amount".into(), Tag::Int(*a as i32));
    } else {
        // merge_data не удаляет старые ключи. Пустой бак нужно записать явно.
        c.insert("Fluid".into(), Tag::String("".into()));
        c.insert("Amount".into(), Tag::Int(0));
    }
    // Для клиента: сдвиг за тик (пока шланг едет) и «бесконечный» источник.
    let mv = if h.moving { h.move_per_tick } else { 0.0 };
    c.insert("Move".into(), Tag::Float(mv.to_bits()));
    c.insert("Infinite".into(), Tag::Byte((h.filler.m.infinite || h.drainer.m.infinite) as i8));
    c
}

/// Записываем бак сразу, чтобы выгрузка чанка до следующего тика не откатила переливание.
fn persist(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, h: &Hose) {
    let mut data = Compound::new();
    data.insert(KEY.into(), Tag::Compound(save(h)));
    if let Some(be) = host.block_entity(level, pos.to_array()) {
        let _ = be.merge_data(host, data);
    }
}

pub(crate) fn update_tag(nbt: &Compound) -> Option<Compound> {
    let Tag::Compound(full) = nbt.get(&KEY.into())? else { return None };
    let mut view = Compound::new();
    for k in ["Offset", "Move", "Infinite"] {
        if let Some(value) = full.get(&k.into()) { view.insert(k.into(), value.clone()); }
    }
    let mut c = Compound::new();
    c.insert(KEY.into(), Tag::Compound(view));
    Some(c)
}

// ───────────────────────── HosePulleyFluidHandler ─────────────────────────

fn tank_fill(h: &mut Hose, host: &dyn Host, fluid: &str, amount: i64, simulate: bool) -> u32 {
    if amount <= 0 {
        return 0;
    }
    let have = match &h.tank {
        Some((f, a)) if same(host, f, fluid) => *a,
        Some(_) => return 0,
        None => 0,
    };
    let n = (amount as u32).min(CAP - have.min(CAP));
    if !simulate && n > 0 {
        h.tank = Some((fluid.to_owned(), have + n));
    }
    n
}

fn tank_drain(h: &mut Hose, max: u32, simulate: bool) -> Option<(String, u32)> {
    let (f, a) = h.tank.clone()?;
    let n = a.min(max);
    if n == 0 {
        return None;
    }
    if !simulate {
        h.tank = (a > n).then(|| (f.clone(), a - n));
    }
    Some((f, n))
}

/// `HosePulleyFluidHandler.fill`: каждые 1000 мБ — один блок жидкости у конца шланга.
pub(crate) fn fill(host: &mut dyn ServerHost, level: LevelRef, dim: &str, pos: IVec3, fluid: &str, amount: u32, simulate: bool) -> u32 {
    let key = (dim.to_owned(), pos);
    let Some(mut h) = hoses(|m| m.remove(&key)) else { return 0 };
    let r = fill_with(&mut h, host, level, pos, fluid, amount, simulate);
    if !simulate {
        persist(host, level, pos, &h);
    }
    hoses(|m| m.insert(key, h));
    r
}

fn fill_with(h: &mut Hose, host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, fluid: &str, amount: u32, simulate: bool) -> u32 {
    if h.tank.as_ref().is_some_and(|(f, _)| !same(&*host, f, fluid)) {
        return 0;
    }
    // `FluidHelper.hasBlockState`: только жидкости со своим блоком.
    if amount == 0 || host.block_state_id(&still(fluid)).is_none() {
        return 0;
    }
    let have = h.tank.as_ref().map_or(0, |t| t.1) as i64;
    let mut diff = amount as i64;
    let mut remaining = amount as i64;
    let mut deposited = false;
    if !h.moving && diff + have >= BUCKET as i64 {
        let root = root_of(pos, h.offset);
        let now = h.ticks;
        let (filler, pending) = (&mut h.filler, &mut h.pending);
        if filler.try_deposit(host, level, &still(fluid), root, simulate, pending, now) {
            let evaporates = level.dimension_type(&*host).is_some_and(|d| d.water_evaporates) && is_water(&*host, fluid);
            if !simulate && !filler.m.infinite && !evaporates {
                crate::advancements::machine_event(&*host, level, pos.to_array(), crate::advancements::Builtin::HosePulley);
            }
            h.drainer.m.counterpart = true;
            remaining -= BUCKET as i64;
            diff -= BUCKET as i64;
            deposited = true;
        }
    }
    if simulate {
        return if diff <= 0 { amount } else { tank_fill(h, &*host, fluid, remaining, true) };
    }
    if diff <= 0 {
        let _ = tank_drain(h, (-diff) as u32, false);
        return amount;
    }
    tank_fill(h, &*host, fluid, remaining, false) + if deposited { BUCKET } else { 0 }
}

/// `HosePulleyFluidHandler.drainInternal`: блок у конца шланга — 1000 мБ, остаток — во
/// внутренний бак.
pub(crate) fn drain(host: &mut dyn ServerHost, level: LevelRef, dim: &str, pos: IVec3, want: Option<&str>, max: u32, simulate: bool) -> Option<(String, u32)> {
    let key = (dim.to_owned(), pos);
    let mut h = hoses(|m| m.remove(&key))?;
    let r = drain_with(&mut h, host, level, pos, want, max, simulate);
    if !simulate {
        persist(host, level, pos, &h);
    }
    hoses(|m| m.insert(key, h));
    r
}

fn drain_with(h: &mut Hose, host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, want: Option<&str>, max: u32, simulate: bool) -> Option<(String, u32)> {
    if max == 0 { return None }
    if let (Some(w), Some((f, _))) = (want, &h.tank)
        && !same(&*host, w, f)
    {
        return None;
    }
    let have = h.tank.as_ref().map_or(0, |t| t.1);
    if have >= BUCKET {
        return tank_drain(h, max, simulate);
    }
    let root = root_of(pos, h.offset);
    let now = h.ticks;
    let returned = {
        let (d, p) = (&mut h.drainer, &mut h.pending);
        d.drainable(host, level, root, p, now)
    };
    let pulled = !h.moving && {
        let (d, p) = (&mut h.drainer, &mut h.pending);
        d.pull_next(host, level, root, simulate, p, now)
    };
    if !pulled {
        return tank_drain(h, max, simulate);
    }
    h.filler.m.counterpart = true;
    let available = BUCKET + have;
    let Some(returned) = returned else { return tank_drain(h, max, simulate) };
    if h.tank.as_ref().is_some_and(|(f, _)| !same(&*host, f, &returned)) {
        return tank_drain(h, max, simulate);
    }
    if want.is_some_and(|w| !same(&*host, &returned, w)) {
        return None;
    }
    let drained = max.min(available);
    let leftover = available - drained;
    if !simulate {
        if leftover > 0 {
            h.tank = Some((returned.clone(), leftover));
        }
        crate::advancements::machine_event(&*host, level, pos.to_array(), crate::advancements::Builtin::HosePulley);
        if h.drainer.m.infinite && same(&*host, &returned, "minecraft:lava") {
            crate::advancements::machine_event(&*host, level, pos.to_array(), crate::advancements::Builtin::HosePulleyLava);
        }
    }
    Some((returned, drained))
}

// ───────────────────────── клиент ─────────────────────────

/// `TooltipHelper.addHint`: берём флаг с самого шкива, в том числе сразу после смены мира.
pub(crate) fn client_infinite(host: &dyn mod_api::ClientHost, p: IVec3) -> bool {
    let Some(level) = host.local_player().and_then(|player| player.entity().level(host)) else { return false };
    let Some(data) = host.block_entity(level, p.to_array()).and_then(|be| be.data(host)) else { return false };
    matches!(data.get(&KEY.into()).and_then(|tag| tag.get("Infinite")), Some(Tag::Byte(1)))
}

/// `HosePulleyRenderer` (`AbstractPulleyRenderer.renderSafe`) без вала: катушка с прокруткой,
/// магнит, полушланг и шланг до конца.
pub(crate) fn draw(draw: &mut dyn mod_api::BlockEntityDrawContext, nbt: &Compound, axis: usize) {
    let Some(Tag::Compound(c)) = nbt.get(&KEY.into()) else { return };
    let get = |k: &str| match c.get(&k.into()) {
        Some(Tag::Float(f)) => f32::from_bits(*f),
        _ => 0.0,
    };
    // `getInterpolatedOffset`: не меньше 3/16.
    let offset = (get("Offset") + get("Move") * draw.partial()).max(3.0 / 16.0);
    // `scrollCoil`: speedModifier 1.
    let o = offset * 0.5;
    let scroll = -(o + 3.0 / 16.0) - ((o + 3.0 / 16.0) * -2.0).floor() / 2.0;
    let shift = mod_api::TerrainUvShift::new(COIL_SPRITE, COIL_SCROLL, [1.0, 0.5], [0.0, scroll]);
    crate::create::draw_model(draw, COIL, &kinetics::turn_steps(coil_turns(axis)), Some(shift));
    let at = |draw: &mut dyn mod_api::BlockEntityDrawContext, model: &str, y: f32| {
        draw.push();
        draw.translate([0.0, -y, 0.0]);
        crate::create::draw_model(draw, model, &[], None);
        draw.pop();
    };
    at(draw, if offset > 0.25 { MAGNET } else { HALF_MAGNET }, offset);
    let f = offset.rem_euclid(1.0);
    if offset > 0.75 && (f < 0.25 || f > 0.75) {
        at(draw, HALF, if f > 0.75 { f - 1.0 } else { f });
    }
    let mut i = 0.0f32;
    while i < offset - 1.25 {
        at(draw, ROPE, offset - i - 1.0);
        i += 1.0;
    }
}

pub(crate) fn render_drop(nbt: &Compound) -> f32 {
    if let Some(Tag::Compound(c)) = nbt.get(&KEY.into())
        && let Some(Tag::Float(bits)) = c.get(&"Offset".into())
    {
        return f32::from_bits(*bits).ceil();
    }
    0.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reload_resumes_search_and_keeps_tank() {
        let mut h = load(&Compound::new());
        h.offset = 3.75;
        h.tank = Some(("minecraft:lava".into(), 384));
        let r = root_of(IVec3::new(2, 9, -1), h.offset);
        assert_eq!(r, IVec3::new(2, 5, -1));
        h.drainer.m.root = Some(r);
        h.drainer.m.area = Some((r - IVec3::X, r + IVec3::Y));
        h.drainer.m.infinite = true;
        let mut nbt = Compound::new();
        nbt.insert(KEY.into(), Tag::Compound(save(&h)));
        let loaded = load(&nbt);
        assert_eq!(loaded.offset, h.offset);
        assert_eq!(loaded.tank, h.tank);
        assert_eq!(loaded.drainer.m.area, h.drainer.m.area);
        assert!(loaded.drainer.m.infinite);
        assert_eq!(loaded.drainer.m.frontier.front(), Some(&(r, 0)));
        assert_eq!(render_drop(&update_tag(&nbt).unwrap()), 4.);
    }

    #[test]
    fn draining_and_filling_have_opposite_priority() {
        let r = IVec3::ZERO;
        for reverse in [true, false] {
            let mut q = Queue { reverse, ..Default::default() };
            for (p, steps) in [(r, 0), (IVec3::Z, 1), (IVec3::X * 3, 3), (IVec3::Y, 1)] {
                q.push(Some(r), p, steps);
            }
            assert_eq!(q.first().unwrap().0, if reverse { r } else { IVec3::Y });
            q.dequeue();
            assert_eq!(q.first().unwrap().0, if reverse { IVec3::Z } else { IVec3::X * 3 });
        }
    }
}
