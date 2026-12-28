//! Create (MIT) — MountedStorageManager.attachExternal and MovementBehaviour.collectOrDropItem.
//! Create (MIT) — OrientedContraptionEntity.tickContraption (ROTATE_PAUSED).
//! Create (MIT) — RollerMovementBehaviour, HarvesterActorVisual.
//! Механический бур и пила: ломают блок перед собой; механический комбайн и плуг на
//! движущейся постройке. Порт `BlockBreakingKineticBlockEntity`, `DrillBlockEntity`,
//! `SawBlockEntity`, `BlockBreakingMovementBehaviour`, `DrillMovementBehaviour`,
//! `SawMovementBehaviour`, `TreeCutter`, `HarvesterMovementBehaviour` и
//! `PloughMovementBehaviour` из Create (MIT, см. THIRD_PARTY_NOTICES.md).
//!
//! В мире они работают от вращения (скорость ломания — |об/мин| / 100). На теле вращение не
//! нужно: как «актёры» постройки Create, они ломают блок, в который въезжают, со скоростью
//! по скорости движения тела. Пила валит дерево целиком.

use super::*;
use kinetics::{Kind, Node};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicI32, Ordering};


/// Что делает актёр.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Drill,
    Saw,
    Plough,
    Harvest,
    Roller,
}

impl Mode {
    fn of(k: Kind) -> Option<Mode> {
        match k {
            Kind::Drill => Some(Mode::Drill),
            Kind::Saw { .. } => Some(Mode::Saw),
            Kind::Plough => Some(Mode::Plough),
            Kind::Harvester => Some(Mode::Harvest),
            Kind::Roller => Some(Mode::Roller),
            _ => None,
        }
    }
}

/// Сколько тиков после остановки тело ещё «давит» в блок (Create держит постройку,
/// пока актёр ломает: наша постройка упирается в блок физически и стоит).
const PRESS_TICKS: u64 = 20;

#[derive(Default)]
struct Breaker {
    id: i32,
    /// Ломаемый блок.
    pos: Option<IVec3>,
    progress: i32,
    /// Тиков до следующей стадии; −1 — блок сломан, ждём.
    next: i32,
    // Только на теле:
    last_cell: Option<IVec3>,
    motion: DVec3,
    moved_at: u64,
    waiting: i32,
    last_pos: Option<IVec3>,
    roller_angle: f32,
}

static NEXT_ID: AtomicI32 = AtomicI32::new(1);
static STATE: Mutex<Option<HashMap<(String, IVec3), Breaker>>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut HashMap<(String, IVec3), Breaker>) -> R) -> R {
    let mut g = STATE.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(HashMap::new))
}

pub(crate) fn clear() {
    *STATE.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

fn new_breaker() -> Breaker {
    // Отрицательные номера, как `NEXT_BREAKER_ID` у Create: не пересекаются с сущностями.
    Breaker { id: -(1_000_000 + NEXT_ID.fetch_add(1, Ordering::Relaxed)), ..Default::default() }
}

// ───────────────────────── что ломается ─────────────────────────

fn state_at(host: &dyn Host, level: LevelRef, p: IVec3) -> Option<(BlockState, String)> {
    let b = level.block_state(host, arr_i(p))?;
    Some((b, host.block_state_string(b)?))
}

fn in_tag(host: &dyn Host, b: BlockState, tag: &str) -> bool {
    host.block_in_tag(b.block(), tag).unwrap_or(false)
}

/// `BlockBreakingKineticBlockEntity.isBreakable`.
pub(crate) fn breakable(host: &dyn Host, b: BlockState, s: &str) -> Option<f32> {
    let id = kinetics::block_of(s);
    if is_air(id) || is_fluid_block(id) || in_tag(host, b, "create:non_breakable") {
        return None;
    }
    let hard = host.block_states().destroy_speed(b)?;
    (hard >= 0.0).then_some(hard)
}

/// Уберёт ли этот блок постройки то, во что она въезжает (`isCollidingWithWorld`: ветки
/// `BlockBreakingMovementBehaviour` и `HarvesterMovementBehaviour`).
pub(crate) fn clears(host: &dyn Host, level: LevelRef, cell: IVec3, actor: &str, b: BlockState, s: &str) -> bool {
    let mode = match actor {
        "create:mechanical_drill" => Mode::Drill,
        "create:mechanical_saw" => Mode::Saw,
        "create:mechanical_plough" => Mode::Plough,
        roller::ID => Mode::Roller,
        "create:mechanical_harvester" => {
            let empty = block_boxes(host, level, cell).is_empty();
            return valid_crop(host, b, s, empty) || valid_other(host, b, s, empty);
        }
        _ => return false,
    };
    can_break_moving(host, level, cell, b, s, mode)
}

fn path(id: &str) -> &str {
    id.split_once(':').map_or(id, |(_, p)| p)
}

fn is_log(host: &dyn Host, b: BlockState, s: &str) -> bool {
    in_tag(host, b, "minecraft:logs") || kinetics::block_of(s) == "minecraft:mushroom_stem"
}

fn is_root(s: &str) -> bool {
    matches!(kinetics::block_of(s), "minecraft:mangrove_roots" | "minecraft:muddy_mangrove_roots")
}

fn is_vertical_plant(s: &str) -> bool {
    matches!(kinetics::block_of(s), "minecraft:bamboo" | "minecraft:cactus" | "minecraft:sugar_cane" | "minecraft:kelp_plant" | "minecraft:kelp")
}

fn is_chorus(s: &str) -> bool {
    matches!(kinetics::block_of(s), "minecraft:chorus_plant" | "minecraft:chorus_flower")
}

/// Листва — блок со свойством `distance` (кроме строительных лесов).
fn leaf_distance(s: &str) -> Option<i32> {
    if kinetics::block_of(s) == "minecraft:scaffolding" {
        return None;
    }
    kinetics::prop(s, "distance")?.parse().ok()
}

/// `SawBlockEntity.isSawable`.
fn sawable(host: &dyn Host, b: BlockState, s: &str) -> bool {
    if in_tag(host, b, "minecraft:saplings") {
        return false;
    }
    is_log(host, b, s) || in_tag(host, b, "minecraft:leaves") || is_root(s) || is_vertical_plant(s) || in_tag(host, b, "create:solid_crops") || kinetics::block_of(s) == "minecraft:chorus_plant"
}

pub(crate) fn is_falling(s: &str) -> bool {
    let p = path(kinetics::block_of(s));
    matches!(p, "sand" | "red_sand" | "gravel" | "suspicious_sand" | "suspicious_gravel" | "anvil" | "chipped_anvil" | "damaged_anvil" | "dragon_egg")
        || p.ends_with("_concrete_powder")
}

// ───────────────────────── дерево ─────────────────────────

/// `TreeCutter.findTree`: что упадёт вместе со спиленным блоком в `pos` (уже воздух) —
/// по порядку: наросты, брёвна, листва.
fn find_tree(host: &dyn Host, level: LevelRef, pos: IVec3, broken: &str) -> Vec<IVec3> {
    const LIMIT: usize = 2048;
    let st = |p: IVec3| state_at(host, level, p);
    let s_of = |p: IVec3| st(p).map(|x| x.1).unwrap_or_default();
    let mut logs: Vec<IVec3> = Vec::new();
    let mut leaves: Vec<IVec3> = Vec::new();
    let mut attachments: Vec<IVec3> = Vec::new();
    let above = s_of(pos + IVec3::Y);

    // Бамбук, тростник, кактус, ламинария.
    if is_vertical_plant(broken) {
        if !is_vertical_plant(&above) {
            return Vec::new();
        }
        let mut cur = pos + IVec3::Y;
        while is_vertical_plant(&s_of(cur)) && logs.len() < LIMIT {
            logs.push(cur);
            cur += IVec3::Y;
        }
        logs.reverse();
        return logs;
    }
    // Хорус.
    if is_chorus(broken) {
        if !is_chorus(&above) {
            return Vec::new();
        }
        let mut seen = HashSet::new();
        let mut frontier = VecDeque::from([pos + IVec3::Y]);
        while let Some(cur) = frontier.pop_front() {
            if !seen.insert(cur) || logs.len() >= LIMIT {
                continue;
            }
            logs.push(cur);
            for d in contraption::DIRS {
                if !seen.contains(&(cur + d)) && is_chorus(&s_of(cur + d)) {
                    frontier.push_back(cur + d);
                }
            }
        }
        logs.reverse();
        return logs;
    }
    let log_or_root = |p: IVec3| st(p).is_some_and(|(b, s)| is_log(host, b, &s) || is_root(&s));
    if !validate_cut(&log_or_root, pos) {
        return Vec::new();
    }
    let around = |p: IVec3, lo: i32, hi: i32| {
        let mut v = Vec::new();
        for x in -1..=1 {
            for y in lo..=hi {
                for z in -1..=1 {
                    v.push(p + IVec3::new(x, y, z));
                }
            }
        }
        v
    };
    let mut visited: HashSet<IVec3> = HashSet::from([pos]);
    let mut frontier: VecDeque<IVec3> = around(pos, 0, 1).into();
    let mut has_roots = false;
    while let Some(cur) = frontier.pop_front() {
        if !visited.insert(cur) || logs.len() >= LIMIT {
            continue;
        }
        let Some((b, s)) = st(cur) else { continue };
        if is_root(&s) {
            has_roots = true;
        } else if !is_log(host, b, &s) {
            continue;
        }
        logs.push(cur);
        frontier.extend(around(cur, 0, 1).into_iter().filter(|q| !visited.contains(q)));
    }
    visited = logs.iter().copied().collect();
    frontier = logs.iter().copied().collect();
    if has_roots {
        let old: HashSet<IVec3> = logs.iter().copied().collect();
        while let Some(cur) = frontier.pop_front() {
            if !is_root(&s_of(cur)) || logs.len() >= LIMIT {
                continue;
            }
            if !old.contains(&cur) {
                logs.push(cur);
            }
            for q in around(cur, -1, 0) {
                if visited.insert(q) {
                    frontier.push_back(q);
                }
            }
        }
        visited = logs.iter().copied().collect();
        frontier = logs.iter().copied().collect();
    }
    // Листва.
    while let Some(prev) = frontier.pop_front() {
        if leaves.len() >= LIMIT {
            break;
        }
        let prev_d = leaf_distance(&s_of(prev)).unwrap_or(0);
        for cur in around(prev, -1, 1) {
            if visited.contains(&cur) {
                continue;
            }
            let s = s_of(cur);
            let id = kinetics::block_of(&s);
            if matches!(id, "minecraft:bee_nest" | "minecraft:vine" | "minecraft:cocoa" | "minecraft:shroomlight") {
                attachments.push(cur);
                visited.insert(cur);
                continue;
            }
            let d = cur - pos;
            let horizontal = d.x.abs().max(d.z.abs());
            let non_decaying = match id {
                "minecraft:red_mushroom_block" => 2,
                "minecraft:brown_mushroom_block" | "minecraft:nether_wart_block" | "minecraft:warped_wart_block" | "minecraft:weeping_vines" | "minecraft:weeping_vines_plant" => 3,
                _ => -1,
            };
            if horizontal <= non_decaying {
                visited.insert(cur);
                leaves.push(cur);
                frontier.push_back(cur);
                continue;
            }
            if leaf_distance(&s).is_some_and(|ld| ld > prev_d) {
                visited.insert(cur);
                leaves.push(cur);
                frontier.push_back(cur);
            }
        }
    }
    attachments.into_iter().chain(logs).chain(leaves).collect()
}

/// `TreeCutter.validateCut`: дерево спилено целиком — слой над срезом больше ни на чём не
/// стоит.
fn validate_cut(log_or_root: &impl Fn(IVec3) -> bool, pos: IVec3) -> bool {
    let mut visited = HashSet::new();
    let mut frontier = VecDeque::from([pos, pos + IVec3::Y]);
    while let Some(cur) = frontier.pop_front() {
        if !visited.insert(cur) || visited.len() > 4096 {
            continue;
        }
        let lower = cur.y == pos.y;
        if !log_or_root(cur) {
            continue;
        }
        let below = cur - IVec3::Y;
        if !lower && below != pos && log_or_root(below) {
            return false;
        }
        for d in contraption::DIRS {
            if d == IVec3::NEG_Y || (d == IVec3::Y && !lower) {
                continue;
            }
            if !visited.contains(&(cur + d)) {
                frontier.push_back(cur + d);
            }
        }
    }
    true
}

/// Срубить дерево; добытое пилой постройки — в её хранилища (`cells`).
fn fell(host: &mut dyn ServerHost, level: LevelRef, blocks: Vec<IVec3>, cells: &[IVec3], carts:&[u128]) {
    for p in blocks {
        crate::transport::break_into(host, level, cells, carts,p, None);
    }
}

// ───────────────────────── общее ─────────────────────────

fn crack(host: &mut dyn ServerHost, level: LevelRef, id: i32, p: IVec3, stage: i32) {
    let _ = level.set_break_progress(host, id, arr_i(p), stage);
}

fn hit_sound(host: &mut dyn ServerHost, level: LevelRef, b: BlockState, at: DVec3) {
    if let Some(s) = host.block_states().sound(b) {
        crate::sounds::play(host, level, &s.hit, arr(at), mod_api::SoundSource::Blocks, 0.25, 1.0);
    }
}

fn hurt(host: &mut dyn ServerHost, ent: EntityRef, saw: bool, amount: f32) {
    let ty = if saw { "create:mechanical_saw" } else { "create:mechanical_drill" };
    let _ = crate::fx::hurt_typed(host, ent, ty, "minecraft:generic", amount, None, None);
}

fn is_item(host: &dyn Host, ent: EntityRef) -> bool {
    ent.kind(host).is_some_and(|k| k.id(host) == "minecraft:item")
}

/// `DrillBlock.getDamage`.
fn damage(speed: f64) -> f32 {
    let s = speed.abs();
    ((s / 16.0).min(2.0) + (s / 32.0).min(4.0) + (s / 64.0).min(4.0)).clamp(1.0, 10.0) as f32
}

fn facing_of(n: &Node) -> IVec3 {
    match n.kind {
        Kind::Saw { facing } => contraption::dir_of(kinetics::FACINGS[facing as usize]).unwrap_or(IVec3::Y),
        _ => kinetics::unit(n.axis) * n.dir,
    }
}

// ───────────────────────── тик ─────────────────────────

/// Бур и пила за тик. Ответ — скорость, с которой показывать работающих на телах (об/мин).
pub(crate) fn server_tick(
    host: &mut dyn ServerHost,
    world: &LevelWorld,
    dim: &str,
    level: LevelRef,
    nodes: &HashMap<IVec3, Node>,
    speeds: &HashMap<IVec3, f64>,
    on_body: &HashMap<IVec3, (u64, IVec3)>,
    tick: u64,
) -> HashMap<IVec3, f32> {
    let mut shown = HashMap::new();
    // Ушедшие — стереть трещины.
    let gone: Vec<(IVec3, i32)> = with(|m| {
        let mut out = Vec::new();
        m.retain(|(d, p), b| {
            let keep = d != dim || nodes.get(p).is_some_and(|n| Mode::of(n.kind).is_some());
            if !keep && let Some(bp) = b.pos.filter(|_| b.progress > 0) {
                out.push((bp, b.id));
            }
            keep
        });
        out
    });
    for (p, id) in gone {
        crack(host, level, id, p, -1);
    }
    let mut stall: HashSet<u64> = HashSet::new();
    let idle: HashSet<u64> = world
        .subs
        .iter()
        .filter(|(_, s)| s.bearing.is_some_and(|b| crate::api::bearings::idles(kinetics::block_of(&crate::transport::state_at(host, level, b.0)))))
        .map(|(id, _)| *id)
        .collect();
    for (p, n) in nodes {
        let Some(mode) = Mode::of(n.kind) else { continue };
        if on_body.get(p).is_some_and(|(id, _)| idle.contains(id)) {
            continue;
        }
        if on_body.get(p).and_then(|(id, _)| world.subs.get(id)).is_some_and(crate::cart::actors_paused) {
            continue;
        }
        let key = (dim.to_owned(), *p);
        let mut b = with(|m| m.remove(&key)).unwrap_or_else(new_breaker);
        if let Some(&(id, local)) = on_body.get(p) {
            // Контроллер штуковины выключил этот тип (`MovementContext.disabled`,
            // `onDisabledByControls` → `cancelStall`).
            let item = match mode {
                Mode::Drill => "create:mechanical_drill",
                Mode::Saw => "create:mechanical_saw",
                Mode::Plough => "create:mechanical_plough",
                Mode::Harvest => "create:mechanical_harvester",
                Mode::Roller => roller::ID,
            };
            if world.subs.get(&id).and_then(|s| s.plot).is_some_and(|base| !crate::controls::actor_enabled(dim, base + local, item)) {
                cancel(host, level, &mut b);
                b.waiting = 0;
                if mode == Mode::Roller {
                    shown.insert(*p, b.roller_angle);
                    b.last_cell = None;
                    b.last_pos = None;
                    b.motion = DVec3::ZERO;
                }
                with(|m| m.insert(key, b));
                continue;
            }
            if let Some(s) = actor_tick(host, world, dim, level, n, mode, id, local, &mut b, tick) {
                shown.insert(*p, s);
            }
            // `BlockBreakingMovementBehaviour.visitNewPosition`: `context.stall` — постройка
            // стоит, пока устройство ломает блок перед собой (и ждёт осыпающиеся сверху).
            if mode != Mode::Harvest && (b.pos.is_some() || b.waiting > 0 || (mode == Mode::Roller && b.last_pos.is_some())) {
                stall.insert(id);
            }
        } else if !plot::in_area(p.x, p.z) && matches!(mode, Mode::Drill | Mode::Saw) {
            world_tick(host, dim, level, *p, n, speeds.get(p).copied().unwrap_or(0.0), &mut b, tick);
        }
        with(|m| m.insert(key, b));
    }
    {
        let mut g = STALL.lock().unwrap_or_else(|e| e.into_inner());
        g.retain(|(d, _)| d != dim);
        g.extend(stall.into_iter().map(|id| (dim.to_owned(), id)));
    }
    shown
}

/// Постройки, стоящие ради ломания блока (измерение, тело).
static STALL: LazyLock<Mutex<HashSet<(String, u64)>>> = LazyLock::new(|| Mutex::new(HashSet::new()));

/// Рабочие блоки аддонов тоже задерживают постройку (`api::contraptions::ActorContext::stall`).
pub(crate) fn add_stalled(dim: &str, bodies: HashSet<u64>) {
    if !bodies.is_empty() {
        STALL.lock().unwrap_or_else(|e| e.into_inner()).extend(bodies.into_iter().map(|id| (dim.to_owned(), id)));
    }
}

/// Стоит ли постройка `body`, пока её бур, пила или плуг ломают блок.
pub(crate) fn stalled(dim: &str, body: u64) -> bool {
    STALL.lock().unwrap_or_else(|e| e.into_inner()).contains(&(dim.to_owned(), body))
}

/// В мире, от вращения (`BlockBreakingKineticBlockEntity.tick`).
fn world_tick(host: &mut dyn ServerHost, dim: &str, level: LevelRef, p: IVec3, n: &Node, speed: f64, b: &mut Breaker, tick: u64) {
    let saw = matches!(n.kind, Kind::Saw { .. });
    let f = facing_of(n);
    if speed == 0.0 {
        return;
    }
    // `entityInside`: кто залез в блок (перед корпусом 12 пикселей).
    let lo = p.as_dvec3() + 0.1;
    if let Some(found) = level.entities_in(&*host, arr(lo), arr(lo + 0.8)) {
        for ent in found {
            if !is_item(&*host, ent) {
                hurt(host, ent, saw, damage(speed));
            }
        }
    }
    // Пила вверх обрабатывает предметы, а не ломает (`shouldRun`).
    if saw && f == IVec3::Y {
        return;
    }
    let bp = p + f;
    b.pos = Some(bp);
    // `lazyTick`: раз в 10 тиков снова пробовать.
    if b.next == -1 && tick % 10 == 0 {
        b.next = 1;
    }
    if b.next < 0 {
        return;
    }
    if b.next > 0 {
        b.next -= 1;
        return;
    }
    b.next = -1;
    let Some((bs, s)) = state_at(&*host, level, bp) else { return };
    let hard = breakable(&*host, bs, &s).filter(|_| !saw || sawable(&*host, bs, &s));
    let Some(hard) = hard else {
        if b.progress != 0 {
            b.progress = 0;
            crack(host, level, b.id, bp, -1);
        }
        return;
    };
    let speed = (speed.abs() / 100.0) as f32;
    b.progress += ((speed / hard) as i32).clamp(1, 10 - b.progress);
    hit_sound(host, level, bs, p.as_dvec3() + 0.5);
    if b.progress >= 10 {
        crack(host, level, b.id, bp, -1);
        b.progress = 0;
        b.next = -1;
        let _auger = crate::auger::breaking(dim, p);
        if saw || !crate::cobblegen::keep(host, level, bp, &s) {
            crate::transport::break_into(host, level, &[], &[], bp, None);
        }
        if saw {
            let tree = find_tree(&*host, level, bp, &s);
            fell(host, level, tree, &[],&[]);
        }
        return;
    }
    b.next = (hard / speed) as i32;
    crack(host, level, b.id, bp, b.progress);
}

/// На теле, без вращения (`BlockBreakingMovementBehaviour`).
#[allow(clippy::too_many_arguments)]
fn actor_tick(host: &mut dyn ServerHost, world: &LevelWorld, dim: &str, level: LevelRef, n: &Node, mode: Mode, id: u64, local: IVec3, b: &mut Breaker, tick: u64) -> Option<f32> {
    let pose = world.scene.pose(id)?;
    let f = (pose.rotation * facing_of(n).as_dvec3()).normalize();
    // `getActiveAreaOffset`: 0.65 вперёд от центра (у комбайна и плуга — 0.45).
    let reach = if matches!(mode, Mode::Drill | Mode::Saw) { 0.65 } else { 0.45 };
    let mut point = pose.to_world(local.as_dvec3() + 0.5) + f * reach;
    if mode == Mode::Roller {
        point -= pose.rotation * (DVec3::Y * 2.0);
    }
    let cell = point.floor().as_ivec3();
    let motion = world.scene.point_velocity(id, point) * DT;
    if motion.length() > 1.0 / 512.0 {
        b.motion = motion;
        b.moved_at = tick;
    }
    // Пока ломает — стоит, упёршись в блок (`context.stall`), и ход не теряет.
    let pressing = tick.saturating_sub(b.moved_at) <= PRESS_TICKS || b.pos.is_some() || b.waiting > 0;
    let rel = if pressing { b.motion } else { DVec3::ZERO };
    if mode == Mode::Roller {
        let sub = world.subs.get(&id)?;
        let owner = sub.bearing.map(|(p, _)| crate::transport::state_at(host, level, p)).unwrap_or_default();
        if !transport::is_contraption(sub) || matches!(kinetics::block_of(&owner), bearing::PULLEY | bearing::ELEVATOR_PULLEY) {
            return None;
        }
        let facing = rel.normalize_or_zero().dot(f);
        if facing >= -0.125 && !transport::stalled(dim, id) {
            // HarvesterActorVisual.tick: радиус в пикселях, дуга пройденного пути.
            let degrees = (motion.length() * 16.0 / 16.5).to_degrees().trunc() as f32;
            b.roller_angle = (b.roller_angle + degrees * 1.25) % 360.0;
        }
        if facing <= 0.125 {
            cancel(host, level, b);
            b.last_cell = None;
            b.last_pos = None;
            b.waiting = 0;
            return Some(b.roller_angle);
        }
        let cells = transport::storage_cells(host, world, id);
        let carts=crate::cart::cargo_bearers(host,level,dim,world,id);
        let actor = sub.plot? + local;
        let paver = |host: &dyn Host| {
            roller::Paver::new(host, level, actor, &cells, &carts).on_train(
                sub.train.map(|train| crate::railway::roller_profile::on_train(dim, train, id, local, facing_of(n)))
            )
        };
        if b.pos.is_none() && b.waiting == 0 && b.last_pos.is_none() && b.last_cell != Some(cell) {
            b.last_cell = Some(cell);
            let paver = paver(host);
            visit_roller(host, level, b, cell, rel, &paver);
        }
        let broken = tick_breaker(host, level, b, rel, mode, sub.cart.is_some(), &cells,&carts);
        if let Some(bp) = broken && let Some(reference) = b.last_cell {
            // onBlockBroken: после самого твёрдого блока снести остальные и уложить дорогу.
            let paver = paver(host);
            for (q, _) in paver.targets(host, reference) {
                if q != bp {
                    roller::destroy(host, level, q, &cells,&carts);
                }
            }
            pave(host, b, reference, &paver);
        }
        if b.waiting > 0 {
            b.waiting -= 1;
        } else if let Some(lp) = b.last_pos.take() {
            b.last_cell = Some(lp);
            let paver = paver(host);
            visit_roller(host, level, b, lp, rel, &paver);
        }
        return Some(b.roller_angle);
    }
    // `isActive`: не едет задом.
    let active = rel != DVec3::ZERO && rel.normalize().dot(-f) <= 0.125;
    if !active {
        cancel(host, level, b);
        b.last_cell = None;
        return None;
    }
    // Вертикальная пила на постройке не пилит (только режет существ).
    let horizontal = f.y.abs() < f.x.abs().max(f.z.abs());
    let cart = world.subs.get(&id).is_some_and(|s| s.cart.is_some());
    // Хранилища постройки: добытое складывается туда (`BlockBreakingMovementBehaviour.dropItem`).
    let cells = crate::transport::storage_cells(&*host, world, id);
    let carts=crate::cart::cargo_bearers(host,level,dim,world,id);
    let _auger = world.subs.get(&id).and_then(|s| s.plot).and_then(|plot| crate::auger::breaking(dim, plot + local));
    if b.last_cell != Some(cell) {
        b.last_cell = Some(cell);
        match mode {
            Mode::Harvest => harvest(host, dim, level, cell, &cells,&carts),
            _ => {
                visit(host, level, b, cell, rel, mode, horizontal);
                if mode == Mode::Plough {
                    till(host, dim, level, cell, &cells,&carts);
                }
            }
        }
    }
    if mode == Mode::Harvest {
        return Some(anim_speed(rel) / 6.0);
    }
    let _ = tick_breaker(host, level, b, rel, mode, cart, &cells,&carts);
    if b.waiting > 0 {
        b.waiting -= 1;
        if b.waiting == 0
            && let Some(lp) = b.last_pos.take()
        {
            visit(host, level, b, lp, rel, mode, horizontal);
        }
    }
    Some(anim_speed(rel) / 6.0)
}

/// `MovementContext.getAnimationSpeed`.
fn anim_speed(rel: DVec3) -> f32 {
    let len = rel.length();
    if len < 1.0 / 512.0 {
        return 0.0;
    }
    (((len * 1000.0 + 100.0) as i32) / 100 * 100) as f32
}

fn cancel(host: &mut dyn ServerHost, level: LevelRef, b: &mut Breaker) {
    if let Some(p) = b.pos.take() {
        crack(host, level, b.id, p, -1);
    }
    b.progress = 0;
    b.next = 0;
}

fn visit_roller(host: &mut dyn ServerHost, level: LevelRef, b: &mut Breaker, cell: IVec3, rel: DVec3, paver: &roller::Paver<'_>) {
    if level.is_redstone_conductor(host, arr_i(cell)) == Some(false) {
        damage_entities(host, level, cell, rel, Mode::Roller);
    }
    if let Some((q, _)) = paver.targets(host, cell).into_iter().max_by(|a, b| a.1.total_cmp(&b.1)) {
        b.pos = Some(q);
    } else {
        pave(host, b, cell, paver);
    }
}

fn pave(host: &mut dyn ServerHost, b: &mut Breaker, cell: IVec3, paver: &roller::Paver<'_>) {
    if paver.fill(host, cell) {
        b.waiting = 2;
        b.last_pos = Some(cell);
    }
}

/// `visitNewPosition`.
fn visit(host: &mut dyn ServerHost, level: LevelRef, b: &mut Breaker, cell: IVec3, rel: DVec3, mode: Mode, horizontal: bool) {
    let saw = mode == Mode::Saw;
    let Some((bs, s)) = state_at(&*host, level, cell) else { return };
    let solid = block_boxes(&*host, level, cell).iter().any(|bx| bx[0] <= 0.0 && bx[1] <= 0.0 && bx[2] <= 0.0 && bx[3] >= 1.0 && bx[4] >= 1.0 && bx[5] >= 1.0);
    if !solid {
        damage_entities(host, level, cell, rel, mode);
    }
    if !can_break_moving(&*host, level, cell, bs, &s, mode) {
        return;
    }
    if saw && !horizontal {
        return;
    }
    if b.pos != Some(cell) {
        cancel(host, level, b);
        b.pos = Some(cell);
    }
}

fn can_break_moving(host: &dyn Host, level: LevelRef, cell: IVec3, bs: BlockState, s: &str, mode: Mode) -> bool {
    if breakable(host, bs, s).is_none() {
        return false;
    }
    match mode {
        Mode::Saw => sawable(host, bs, s),
        Mode::Roller => roller::can_break(host, level, cell, bs),
        Mode::Plough => plough_can_break(host, level, cell, bs, s),
        _ => !block_boxes(host, level, cell).is_empty() && !in_tag(host, bs, "create:tracks"),
    }
}

/// `PloughMovementBehaviour.canBreak`: всё без коробки столкновения, кроме того, что растёт
/// на пашне.
fn plough_can_break(host: &dyn Host, level: LevelRef, cell: IVec3, bs: BlockState, s: &str) -> bool {
    let id = kinetics::block_of(s);
    if is_air(id) || is_fluid_block(id) || id == "minecraft:bubble_column" {
        return false;
    }
    if state_at(host, level, cell - IVec3::Y).is_some_and(|(_, below)| kinetics::block_of(&below) == "minecraft:farmland") {
        return false;
    }
    if in_tag(host, bs, "create:tracks") {
        return true;
    }
    if in_tag(host, bs, "create:plough_blacklist") {
        return false;
    }
    if in_tag(host, bs, "create:plough_whitelist") {
        return true;
    }
    block_boxes(host, level, cell).is_empty()
}

/// Мотыга плуга по блоку под клеткой (`PloughMovementBehaviour.visitNewPosition`:
/// `HoeItem.useOn` с алмазной мотыгой): дёрн и земля — в пашню, каменистая и с корнями — в
/// землю. Только если луч вниз из центра клетки дошёл до блока под ней.
fn till(host: &mut dyn ServerHost, dim: &str, level: LevelRef, cell: IVec3, cells: &[IVec3],carts:&[u128]) {
    let Some((_, above)) = state_at(&*host, level, cell) else { return };
    if !is_air(kinetics::block_of(&above)) {
        return;
    }
    let below = cell - IVec3::Y;
    let Some((_, s)) = state_at(&*host, level, below) else { return };
    let (new, drop) = match kinetics::block_of(&s) {
        "minecraft:grass_block" | "minecraft:dirt" | "minecraft:dirt_path" => ("minecraft:farmland[moisture=0]", None),
        "minecraft:coarse_dirt" => ("minecraft:dirt", None),
        "minecraft:rooted_dirt" => ("minecraft:dirt", Some("minecraft:hanging_roots")),
        _ => return,
    };
    create::set_state_pub(host, dim, below.to_array(), new);
    let c = cell.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
    let _ = level.play_sound(host, "minecraft:item.hoe.till", arr(c), mod_api::SoundSource::Blocks, 1.0, 1.0);
    if let Some(item) = drop.and_then(|d| item_stack(&*host, d)) {
        crate::transport::store_with_carts(host, level, cells,carts, c + DVec3::new(0.0, 0.1, 0.0), vec![item]);
    }
}

fn item_stack(host: &dyn Host, id: &str) -> Option<mod_api::ItemStack> {
    mod_api::ItemStack::new(host.item_key(&mod_api::Identifier::parse(id).ok()?)?, 1)
}

// ───────────────────────── комбайн ─────────────────────────

/// Растения вида `CropBlock` и их наибольший возраст.
// TorchflowerCropBlock has biological max age 2, but only 0 and 1 are legal crop states.
// The mature result is a different block (minecraft:torchflower), not a replantable age=1.
const CROPS: [(&str, i32); 5] = [("minecraft:wheat", 7), ("minecraft:carrots", 7), ("minecraft:potatoes", 7), ("minecraft:beetroots", 3), ("minecraft:torchflower_crop", 2)];

/// Не трогает (не растения, хоть и без столкновения).
const NOT_PLANTS: [&str; 4] = ["minecraft:fire", "minecraft:soul_fire", "minecraft:frosted_ice", "minecraft:sculk_vein"];

/// Наибольшее значение свойства `age` блока.
fn max_age(host: &dyn Host, bs: BlockState) -> Option<i32> {
    let def = host.block_states().definition(bs.block())?;
    def.iter().find(|p| p.name == "age")?.values.iter().filter_map(|v| v.parse().ok()).max()
}

/// `HarvesterMovementBehaviour.isValidCrop` (`harvestPartiallyGrown`, `harvesterReplants`).
fn valid_crop(host: &dyn Host, bs: BlockState, s: &str, no_collision: bool) -> bool {
    let id = kinetics::block_of(s);
    let (partial, replant) = (cfg::HARVEST_PARTIALLY_GROWN.get(), cfg::HARVESTER_REPLANTS.get());
    if let Some(&(_, max)) = CROPS.iter().find(|c| c.0 == id) {
        let age = kinetics::prop(s, "age").and_then(|a| a.parse::<i32>().ok());
        return if partial { age != Some(0) || !replant } else { age == Some(max) };
    }
    if NOT_PLANTS.contains(&id) || !(no_collision || id == "minecraft:cocoa") {
        return false;
    }
    let Some(age) = kinetics::prop(s, "age").and_then(|a| a.parse::<i32>().ok()) else { return false };
    if id == "minecraft:sweet_berry_bush" && age <= 1 && replant {
        return false;
    }
    !(age == 0 && replant) && (partial || max_age(host, bs) == Some(age))
}

/// Растения без столкновения (`BushBlock`, `GrowingPlantBlock`).
fn is_bush(host: &dyn Host, bs: BlockState, id: &str) -> bool {
    const BUSHES: [&str; 26] = [
        "short_grass", "tall_grass", "fern", "large_fern", "dead_bush", "seagrass", "tall_seagrass", "nether_sprouts",
        "crimson_roots", "warped_roots", "red_mushroom", "brown_mushroom", "crimson_fungus", "warped_fungus", "lily_pad",
        "pink_petals", "wildflowers", "leaf_litter", "bush", "firefly_bush", "short_dry_grass", "tall_dry_grass",
        "sunflower", "lilac", "rose_bush", "peony",
    ];
    const GROWING: [&str; 10] = [
        "kelp", "kelp_plant", "twisting_vines", "twisting_vines_plant", "weeping_vines", "weeping_vines_plant",
        "cave_vines", "cave_vines_plant", "pitcher_plant", "torchflower",
    ];
    let p = path(id);
    BUSHES.contains(&p) || GROWING.contains(&p) || in_tag(host, bs, "minecraft:flowers") || in_tag(host, bs, "minecraft:saplings")
}

fn growing_plant(id: &str) -> bool {
    matches!(path(id), "kelp" | "kelp_plant" | "twisting_vines" | "twisting_vines_plant" | "weeping_vines" | "weeping_vines_plant" | "cave_vines" | "cave_vines_plant")
}

/// `HarvesterMovementBehaviour.isValidOther`: срезать целиком.
fn valid_other(host: &dyn Host, bs: BlockState, s: &str, no_collision: bool) -> bool {
    let id = kinetics::block_of(s);
    if CROPS.iter().any(|c| c.0 == id) || NOT_PLANTS.contains(&id) {
        return false;
    }
    if id == "minecraft:sugar_cane" || in_tag(host, bs, "minecraft:leaves") {
        return true;
    }
    if id == "minecraft:cocoa" {
        return kinetics::prop(s, "age") == Some("2");
    }
    if !no_collision {
        return false;
    }
    if growing_plant(id) {
        return true;
    }
    if kinetics::prop(s, "age").is_some() {
        return false;
    }
    is_bush(host, bs, id)
}

/// `HarvesterMovementBehaviour.cutCrop`: что поставить на место срезанного (None — пусть
/// остаётся то, что оставила поломка: воздух или вода).
fn cut_crop(s: &str, no_collision: bool) -> Option<String> {
    if !cfg::HARVESTER_REPLANTS.get() {
        return None;
    }
    let id = kinetics::block_of(s);
    if CROPS.iter().any(|c| c.0 == id) {
        return Some(plotsrv::with_prop(s, "age", "0"));
    }
    if id == "minecraft:sweet_berry_bush" {
        return Some(plotsrv::with_prop(s, "age", "1"));
    }
    if id == "minecraft:sugar_cane" || growing_plant(id) {
        return None;
    }
    if (no_collision || id == "minecraft:cocoa") && kinetics::prop(s, "age").is_some() {
        return Some(plotsrv::with_prop(s, "age", "0"));
    }
    None
}

// HarvesterMovementBehaviour.visitNewPosition shrinks the first matching stack in place.
// Keep its components instead of creating a fresh generic stack with the same item key.
fn take_replant_seed(mut stack: mod_api::ItemStack, seed: Option<mod_api::ItemKey>, reserved: &mut bool) -> Option<mod_api::ItemStack> {
    if !*reserved && Some(stack.item()) == seed {
        if stack.count() == 1 {
            *reserved = true;
            return None;
        }
        if stack.set_count(stack.count().saturating_sub(1)).is_ok() {
            *reserved = true;
        }
    }
    Some(stack)
}

/// `HarvesterMovementBehaviour.visitNewPosition`: собрать урожай в клетке и пересадить.
fn harvest(host: &mut dyn ServerHost, dim: &str, level: LevelRef, cell: IVec3, cells: &[IVec3],carts:&[u128]) {
    let Some((bs, s)) = state_at(&*host, level, cell) else { return };
    let id = kinetics::block_of(&s);
    if is_air(id) || in_tag(&*host, bs, "create:non_harvestable") {
        return;
    }
    let no_collision = block_boxes(&*host, level, cell).is_empty();
    let crop = valid_crop(&*host, bs, &s, no_collision);
    if !crop && !valid_other(&*host, bs, &s, no_collision) {
        return;
    }
    // Листва режется как ножницами.
    let tool = in_tag(&*host, bs, "minecraft:leaves").then(|| item_stack(&*host, "minecraft:shears")).flatten();
    let Ok(Some(drops)) = level.destroy_block(host, arr_i(cell), true, tool.as_ref(), true) else { return };
    // Пересадка берёт одно семя из урожая (`ItemHelper.sameItem(stack, new ItemStack(block))`).
    let seed = if crop && cfg::HARVESTER_REPLANTS.get() { host.block_item(bs.block()) } else { None };
    let mut seed_taken = seed.is_none();
    let c = cell.as_dvec3() + 0.5;
    for stack in drops {
        let Some(stack) = take_replant_seed(stack, seed, &mut seed_taken) else {continue};
        crate::transport::store_with_carts(host, level, cells,carts, c, vec![stack]);
    }
    if let Some(new) = cut_crop(&s, no_collision) {
        create::set_state_pub(host, dim, cell.to_array(), &new);
    }
}

/// `PloughMovementBehaviour.throwEntity`: падающая наковальня.
fn is_anvil(host: &mut dyn ServerHost, ent: EntityRef) -> bool {
    if ent.kind(&*host).is_none_or(|k| k.id(&*host) != "minecraft:falling_block") {
        return false;
    }
    let state = match ent.nbt(host).as_ref().and_then(|n| n.get(&"BlockState".into())) {
        Some(mod_api::Tag::String(s)) => s.to_string_lossy(),
        Some(mod_api::Tag::Compound(c)) => match c.get(&"Name".into()) {
            Some(mod_api::Tag::String(s)) => s.to_string_lossy(),
            _ => return false,
        },
        _ => return false,
    };
    anvil(&state)
}
fn anvil(state: &str) -> bool {
    matches!(kinetics::block_of(state), "minecraft:anvil" | "minecraft:chipped_anvil" | "minecraft:damaged_anvil")
}
fn anvil_launched(host: &mut dyn ServerHost, level: LevelRef, ent: EntityRef) {
    let Some(at) = ent.position(&*host).map(|p| v3(p).floor()) else { return };
    let (lo, hi) = (at - 32.0, at + 33.0);
    for p in host.players().server_players() {
        let e = p.entity();
        if e.level(&*host) != Some(level) {
            continue;
        }
        if let Some([a, b]) = e.bounding_box(&*host).map(|b| b.map(v3))
            && a.cmplt(hi).all()
            && b.cmpgt(lo).all()
        {
            crate::advancements::award(host, p, crate::advancements::Builtin::AnvilPlough);
        }
    }
}

/// `damageEntities`: урон и отброс по ходу.
fn damage_entities(host: &mut dyn ServerHost, level: LevelRef, cell: IVec3, rel: DVec3, mode: Mode) {
    let lo = cell.as_dvec3();
    let Some(found) = level.entities_in(&*host, arr(lo), arr(lo + 1.0)) else { return };
    let amount = (6.0 * rel.length().powf(0.4) + 1.0).clamp(2.0, 10.0) as f32;
    for ent in found {
        if is_item(&*host, ent) || host.item_entity(ent).is_some() {
            continue;
        }
        // Плуг только отбрасывает (`getDamageSource` у него нет).
        if mode == Mode::Roller {
            let _ = crate::fx::hurt_typed(host, ent, roller::ID, "minecraft:generic", amount, None, None);
        } else if mode != Mode::Plough {
            hurt(host, ent, mode == Mode::Saw, amount);
        }
        let mut boost = rel + DVec3::new(0.0, rel.length() / 4.0, 0.0);
        if boost.length() > 4.0 {
            boost = boost.normalize() * 4.0;
        }
        if let Some(v) = ent.velocity(&*host) {
            let _ = fx::set_velocity(host, ent, arr(v3(v) + boost));
            if mode == Mode::Plough && (v3(v) + boost).length() >= 0.25 && is_anvil(host, ent) {
                anvil_launched(host, level, ent);
            }
        }
    }
}

/// `tickBreaker`.
fn tick_breaker(host: &mut dyn ServerHost, level: LevelRef, b: &mut Breaker, rel: DVec3, mode: Mode, cart: bool, cells: &[IVec3],carts:&[u128]) -> Option<IVec3> {
    let saw = mode == Mode::Saw;
    let bp = b.pos?;
    if b.next > 0 {
        b.next -= 1;
        return None;
    }
    let (bs, s) = state_at(&*host, level, bp)?;
    if !can_break_moving(&*host, level, bp, bs, &s, mode) {
        cancel(host, level, b);
        return None;
    }
    let hard = breakable(&*host, bs, &s)?;
    // `getBlockBreakingSpeed`: у постройки на вагонетке не меньше 1.
    let lower = if cart { 1.0 } else { 1.0 / 128.0 };
    let mut speed = (anim_speed(rel) / 500.0).clamp(lower, 16.0);
    if mode == Mode::Roller {
        speed = (speed * 1.5).clamp(1.0 / 128.0, 16.0);
    }
    b.progress += ((speed / hard) as i32).clamp(1, 10 - b.progress);
    hit_sound(host, level, bs, bp.as_dvec3() + 0.5);
    if b.progress >= 10 {
        crack(host, level, b.id, bp, -1);
        // Сыпучие блоки над ним — сверху вниз.
        let mut top = bp;
        while state_at(&*host, level, top + IVec3::Y).is_some_and(|(_, s)| is_falling(&s)) {
            top += IVec3::Y;
        }
        let broken = state_at(&*host, level, top).map(|x| x.1).unwrap_or_default();
        if mode == Mode::Roller {
            roller::destroy(host, level, top, cells,carts);
        } else {
            crate::transport::break_into(host, level, cells,carts, top, None);
        }
        b.pos = None;
        b.progress = 0;
        b.next = 0;
        // `onBlockBroken`.
        if is_falling(&broken) {
            b.waiting = 10;
            b.last_pos = Some(bp);
        } else if saw && !kinetics::block_of(&broken).ends_with("leaves") {
            let tree = find_tree(&*host, level, bp, &broken);
            fell(host, level, tree, cells,carts);
        }
        return Some(bp);
    }
    b.next = (hard / speed) as i32;
    crack(host, level, b.id, bp, b.progress);
    None
}
