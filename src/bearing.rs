//! Create (MIT) — MechanicalBearingBlockEntity, LinearActuatorBlockEntity, GantryCarriageBlockEntity.
//! Create (MIT) — SteamEngineBlockEntity, WindmillBearingBlockEntity.RotationDirection.
//! Create (MIT) — PulleyBlockEntity.getCurrentValue.
//! Подшипники Create — механический и ветряной — на физике.
//!
//! Как в Create (`MechanicalBearingBlockEntity`, `WindmillBearingBlockEntity`,
//! `BearingContraption`, код Create — MIT, см. THIRD_PARTY_NOTICES.md), постройка перед
//! подшипником собирается и вращается. Но здесь она становится настоящим физическим телом
//! (src/physics.rs), которое держит шарнир Rapier с мотором:
//!  * механический: собирается, когда на вал пришло вращение (или ПКМ пустой рукой);
//!    вращение пропало (или снова ПКМ) — доворачивает до ближайших 90° и ставит блоки
//!    обратно;
//!  * ветряной: ПКМ пустой рукой — собрать/разобрать; паруса (не меньше 8) дают сети
//!    скорость clamp(парусов / 8, 1, 16); Shift+ПКМ — сменить сторону вращения;
//!  * постройка — блок перед подшипником, всё склеенное с ним суперклеем или медовым клеем
//!    и все паруса, касающиеся постройки гранью;
//!  * подшипник может стоять и на теле: тогда постройка вырезается с его участка и
//!    крутится относительно него, а при разборке встаёт обратно на его участок.
//!
//! Связь «тело ← подшипник» хранится в самом теле (`SubLevel::bearing`) и в тегах его
//! display-сущностей, поэтому переживает перезапуск.

use crate::cfg;
use super::*;
use std::hash::{Hash, Hasher};
use create::GlueBox;
use kinetics::{Kind, Node};

pub(crate) const MECHANICAL: &str = "create:mechanical_bearing";
pub(crate) const WINDMILL: &str = "create:windmill_bearing";


/// Паруса: рама и паруса 16 цветов.
pub(crate) const COLORS: [&str; 16] = [
    "white", "orange", "magenta", "light_blue", "yellow", "lime", "pink", "gray", "light_gray", "cyan", "purple", "blue", "brown", "green", "red", "black",
];

pub(crate) fn is_sail(block: &str) -> bool {
    block == "create:sail_frame" || block.strip_prefix("create:").and_then(|b| b.strip_suffix("_sail")).is_some_and(|c| COLORS.contains(&c))
}

/// Что попросил игрок.
#[derive(Clone, Copy, PartialEq)]
enum Req {
    /// ПКМ пустой рукой: собрать или разобрать.
    Toggle,
    /// Shift+ПКМ по ветряному: сменить сторону вращения.
    Reverse,
    /// Аддон просит собрать; собранный так и стоит.
    Start,
}

#[derive(Default)]
struct Bear {
    /// Скорость на валу механического подшипника прошлым тиком (собирается при её смене с 0).
    last_speed: HashMap<(String, IVec3), f64>,
    /// Скорость, которую дают паруса собранной мельницы (с её стороной).
    wind: HashMap<(String, IVec3), i32>,
    /// Подшипники, которые надо остановить и разобрать.
    stop: HashSet<(String, IVec3)>,
    /// Не раньше какого тика снова пробовать разобрать (место было занято).
    retry: HashMap<(String, IVec3), u64>,
    /// Направление подшипника, с которым поставлен шарнир.
    facing: HashMap<(String, IVec3), IVec3>,
    /// Сколько тиков подряд на валу механического подшипника нет вращения.
    still: HashMap<(String, IVec3), u32>,
    /// Лифт: скорость прошлым тиком (блоков за тик) и «прибыл».
    elev: HashMap<(String, IVec3), (f64, bool)>,
    /// Угол, который держит следящий подшипник, градусы вокруг положительного конца оси.
    target: HashMap<(String, IVec3), f64>,
    /// Направление вращения, с которым постройка встала ради бура/активатора.
    stall_sign: HashMap<(String, IVec3), f64>,
    /// Шкив упёрся в блоки (`LinearActuatorBlockEntity.collided`): смещение, где встал, и
    /// направление хода, в котором упёрся.
    snap: HashMap<(String, IVec3), (f64, f64, u64)>,
    /// Скорость на валу собранного механизма прошлым тиком и крутился ли он уже (после загрузки
    /// мира сеть считается не сразу, и ноль ещё не значит, что вал остановили).
    ran: HashMap<(String, IVec3), (f64, bool)>,
    /// `MechanicalBearingBlockEntity.angle`: where the shaft has turned the structure to (radians around
    /// the facing), and which structure. The hinge follows it, so a push from outside never adds up.
    aim: HashMap<(String, IVec3), (u64, f64)>,
    /// Last real downward travel of the same assembled pulley body.
    pulley_offset: HashMap<(String, IVec3), (u64, f64)>,
}

static BEAR: Mutex<Option<Bear>> = Mutex::new(None);
static REQ: Mutex<Vec<(String, IVec3, u128, Req)>> = Mutex::new(Vec::new());

fn pulley_crossed(previous: Option<(u64, f64)>, body: u64, offset: f64) -> bool {
    previous.is_some_and(|(old, before)| old == body && before < 200.0 && offset >= 200.0)
}

fn with<R>(f: impl FnOnce(&mut Bear) -> R) -> R {
    let mut g = BEAR.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Bear::default))
}

pub(crate) fn clear() {
    *BEAR.lock().unwrap_or_else(|e| e.into_inner()) = None;
    REQ.lock().unwrap_or_else(|e| e.into_inner()).clear();
    stabil::clear();
}

/// ПКМ по подшипнику пустой рукой (в мире или на участке тела).
pub(crate) fn request(dim: &str, pos: IVec3, player: u128, reverse: bool) {
    let mut q = REQ.lock().unwrap_or_else(|e| e.into_inner());
    if q.len() < 64 {
        q.push((dim.to_owned(), pos, player, if reverse { Req::Reverse } else { Req::Toggle }));
    }
}

pub(crate) fn start(dim: &str, pos: IVec3) {
    let mut q = REQ.lock().unwrap_or_else(|e| e.into_inner());
    if q.len() < 64 {
        q.push((dim.to_owned(), pos, 0, Req::Start));
    }
}

/// Ключ шарнира подшипника в клетке `pos`.
pub(crate) fn hinge_key(pos: IVec3) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    ("bearing", pos.x, pos.y, pos.z).hash(&mut h);
    h.finish()
}

/// Механизм, двигающий постройку.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Mach {
    Bearing { windmill: bool },
    /// Часовой подшипник: часовая стрелка (тело) и минутная (тело на ней).
    Clock,
    Piston { sticky: bool },
    /// Канатный шкив: «вперёд» — вниз.
    Pulley,
    /// Каретка на рельсе (механизм — клетка рельса под ней): «вперёд» — по `facing` рельса.
    Gantry,
    /// Шкив лифта: кабина под ним ездит к вызванному этажу.
    Elevator,
    /// Подшипник аддона (`api::bearings`).
    Addon,
    /// Следящий подшипник аддона (`api::bearings::register_swivel`).
    Swivel,
}

impl Mach {
    fn linear(self) -> bool {
        matches!(self, Mach::Piston { .. } | Mach::Pulley | Mach::Gantry | Mach::Elevator)
    }
}

/// Режимы механизма в окошке значения (свойство блока, первое — по умолчанию).
#[derive(Debug)]
pub(crate) struct ModeSet {
    /// Ключ названия в языке Create, без `create.`.
    pub title: &'static str,
    /// Свойство блока, которое меняет окошко.
    pub prop: &'static str,
    /// Значение свойства и ключ его названия.
    pub values: &'static [(&'static str, &'static str)],
    /// Клетки значков (`AllIcons`); пусто — режимы показаны числом (шасси).
    pub icons: &'static [[u8; 2]],
}

const ROTATION_MODES: ModeSet = ModeSet {
    prop: "mode",
    title: "contraptions.movement_mode",
    values: &[
        ("place", "contraptions.movement_mode.rotate_place"),
        ("place_returned", "contraptions.movement_mode.rotate_place_returned"),
        ("never_place", "contraptions.movement_mode.rotate_never_place"),
    ],
    icons: &[[6, 1], [7, 1], [8, 1]],
};
const MOVEMENT_MODES: ModeSet = ModeSet {
    prop: "mode",
    title: "contraptions.movement_mode",
    values: &[
        ("place", "contraptions.movement_mode.move_place"),
        ("place_returned", "contraptions.movement_mode.move_place_returned"),
        ("never_place", "contraptions.movement_mode.move_never_place"),
    ],
    icons: &[[9, 1], [10, 1], [11, 1]],
};
const WIND_MODES: ModeSet = ModeSet {
    prop: "mode",
    title: "contraptions.windmill.rotation_direction",
    values: &[("clockwise", "generic.clockwise"), ("counter_clockwise", "generic.counter_clockwise")],
    icons: &[[3, 1], [4, 5]],
};
const CLOCK_MODES: ModeSet = ModeSet {
    prop: "mode",
    title: "contraptions.clockwork.clock_hands",
    values: &[
        ("hour_first", "contraptions.clockwork.hour_first"),
        ("minute_first", "contraptions.clockwork.minute_first"),
        ("hour_first_24", "contraptions.clockwork.hour_first_24"),
    ],
    icons: &[[5, 5], [6, 5], [7, 5]],
};

/// Режим постройки на вагонетке (`CartMovementMode`).
pub(crate) const CART_MODES: ModeSet = ModeSet {
    prop: "mode",
    title: "contraptions.cart_movement_mode",
    values: &[
        ("rotate", "contraptions.cart_movement_mode.rotate"),
        ("rotate_paused", "contraptions.cart_movement_mode.rotate_paused"),
        ("rotation_locked", "contraptions.cart_movement_mode.rotation_locked"),
    ],
    icons: &[[12, 1], [13, 1], [14, 1]],
};

/// Режим распределения латунного туннеля (`BrassTunnelBlockEntity.SelectionMode`).
pub(crate) const TUNNEL_MODES: ModeSet = ModeSet {
    prop: "mode",
    title: "logistics.when_multiple_outputs_available",
    values: &[
        ("split", "tunnel.selection_mode.split"),
        ("forced_split", "tunnel.selection_mode.forced_split"),
        ("round_robin", "tunnel.selection_mode.round_robin"),
        ("forced_round_robin", "tunnel.selection_mode.forced_round_robin"),
        ("prefer_nearest", "tunnel.selection_mode.prefer_nearest"),
        ("randomize", "tunnel.selection_mode.randomize"),
        ("synchronize", "tunnel.selection_mode.synchronize"),
    ],
    icons: &[[4, 3], [5, 3], [6, 3], [7, 3], [8, 3], [9, 3], [10, 3]],
};

/// Кому рука отдаёт (`ArmBlockEntity.SelectionMode`).
pub(crate) const ARM_MODES: ModeSet = ModeSet {
    prop: "mode",
    title: "logistics.when_multiple_outputs_available",
    values: &[
        ("round_robin", "mechanical_arm.selection_mode.round_robin"),
        ("forced_round_robin", "mechanical_arm.selection_mode.forced_round_robin"),
        ("prefer_first", "mechanical_arm.selection_mode.prefer_first"),
    ],
    icons: &[[4, 4], [5, 4], [6, 4]],
};

/// Радиус действия шасси (`ChassisBlockEntity.range`, 1–16; нужен ключ).
pub(crate) const RANGE_SET: ModeSet = ModeSet {
    prop: "range",
    title: "contraptions.chassis.range",
    values: &[
        ("1", ""),
        ("2", ""),
        ("3", ""),
        ("4", ""),
        ("5", ""),
        ("6", ""),
        ("7", ""),
        ("8", ""),
        ("9", ""),
        ("10", ""),
        ("11", ""),
        ("12", ""),
        ("13", ""),
        ("14", ""),
        ("15", ""),
        ("16", ""),
    ],
    icons: &[],
};

pub(crate) fn mode_set(block: &str) -> Option<&'static ModeSet> {
    Some(match block {
        MECHANICAL => &ROTATION_MODES,
        WINDMILL | crate::engine::ID => &WIND_MODES,
        CLOCKWORK => &CLOCK_MODES,
        PISTON | STICKY_PISTON | PULLEY => &MOVEMENT_MODES,
        contraption::LINEAR | contraption::SECONDARY | contraption::RADIAL => &RANGE_SET,
        cart::ASSEMBLER => &CART_MODES,
        crate::tunnel::BRASS => &TUNNEL_MODES,
        crate::arm::ARM => &ARM_MODES,
        _ => return crate::api::values::set(block),
    })
}

/// Режимы блока и номер текущего.
pub(crate) fn mode_of(state: &str) -> Option<(&'static ModeSet, usize)> {
    let set = mode_set(kinetics::block_of(state))?;
    let cur = kinetics::prop(state, set.prop).and_then(|m| set.values.iter().position(|v| v.0 == m)).unwrap_or(0);
    Some((set, cur))
}

pub(crate) const CLOCKWORK: &str = "create:clockwork_bearing";
pub(crate) const PISTON: &str = "create:mechanical_piston";
pub(crate) const STICKY_PISTON: &str = "create:sticky_mechanical_piston";
pub(crate) const POLE: &str = "create:piston_extension_pole";
pub(crate) const HEAD: &str = "create:mechanical_piston_head";
pub(crate) const PULLEY: &str = "create:rope_pulley";
pub(crate) const GANTRY_SHAFT: &str = "create:gantry_shaft";
pub(crate) const CARRIAGE: &str = "create:gantry_carriage";
pub(crate) const ROPE: &str = "create:rope";
pub(crate) const MAGNET: &str = "create:pulley_magnet";
/// Сколько блоков подряд толкает поршень (`maxChassisRange`).
const PUSH_RANGE: i32 = 16;
pub(crate) const ELEVATOR_PULLEY: &str = "create:elevator_pulley";

/// Механизм в клетке: куда смотрит (у шкива — вниз) и какой.
fn machine_at(host: &dyn Host, level: LevelRef, pos: IVec3) -> Option<(IVec3, Mach)> {
    let s = level.block_state(host, arr_i(pos)).and_then(|b| host.block_state_string(b))?;
    let mach = match kinetics::block_of(&s) {
        MECHANICAL => Mach::Bearing { windmill: false },
        WINDMILL => Mach::Bearing { windmill: true },
        CLOCKWORK => Mach::Clock,
        PISTON => Mach::Piston { sticky: false },
        STICKY_PISTON => Mach::Piston { sticky: true },
        PULLEY => return Some((IVec3::NEG_Y, Mach::Pulley)),
        ELEVATOR_PULLEY => return Some((IVec3::NEG_Y, Mach::Elevator)),
        GANTRY_SHAFT => Mach::Gantry,
        b if crate::api::bearings::of(b).is_some() => Mach::Addon,
        b if crate::api::bearings::swivel(b).is_some() => Mach::Swivel,
        _ => return None,
    };
    let (axis, dir) = kinetics::facing_axis(kinetics::prop(&s, "facing")?)?;
    Some((kinetics::unit(axis) * dir, mach))
}

pub(crate) fn block_at(host: &dyn Host, level: LevelRef, p: IVec3) -> String {
    level.block_state(host, arr_i(p)).map(|b| block_id(host, b)).unwrap_or_default()
}

fn state_at(host: &dyn Host, level: LevelRef, p: IVec3) -> String {
    level.block_state(host, arr_i(p)).and_then(|b| host.block_state_string(b)).unwrap_or_default()
}

fn empty_block(id: &str) -> bool {
    id.is_empty() || is_air(id) || is_fluid_block(id)
}

/// Тело, на участке которого стоит клетка `pos` (кроме `except`), и начало участка.
pub(crate) fn parent_of(world: &LevelWorld, pos: IVec3, except: u64) -> Option<(u64, IVec3)> {
    world.subs.iter().find_map(|(id, s)| {
        let (Some(base), true) = (s.plot, s.plot_ready) else { return None };
        (*id != except && s.visuals.iter().any(|v| base + v.local == pos)).then_some((*id, base))
    })
}

/// Тело, которое двигает механизм `pos` (у часов — часовая стрелка).
fn child_of(world: &LevelWorld, pos: IVec3) -> Option<u64> {
    world.subs.iter().find_map(|(id, s)| (s.bearing.map(|b| b.0) == Some(pos) && s.bearing_x.x == 0).then_some(*id))
}

/// Минутная стрелка часов `pos`.
fn minute_of(world: &LevelWorld, pos: IVec3) -> Option<u64> {
    world.subs.iter().find_map(|(id, s)| (s.bearing.map(|b| b.0) == Some(pos) && s.bearing_x.x == 1).then_some(*id))
}

/// Ключ шарнира механизма `pos` (роль 1 — минутная стрелка).
pub(crate) fn joint_key(pos: IVec3, role: i32) -> u64 {
    if role == 0 {
        return hinge_key(pos);
    }
    let mut h = std::collections::hash_map::DefaultHasher::new();
    ("bearing", pos.x, pos.y, pos.z, role).hash(&mut h);
    h.finish()
}

/// Собранные механизмы — клиентам (верх подшипника, канат шкива).
pub(crate) fn net(dim: &str, world: &LevelWorld) -> Vec<kinetics::KinBearing> {
    let mut out = Vec::new();
    for (id, sub) in &world.subs {
        let Some((bp, start)) = sub.bearing else { continue };
        if sub.bearing_x.x != 0 {
            continue;
        }
        let (body, cell) = if plot::in_area(bp.x, bp.z) {
            match parent_of(world, bp, *id) {
                Some((p, base)) => (p, bp - base),
                None => continue,
            }
        } else {
            (0, bp)
        };
        // Поршни, шкивы и части, что стоят ровно, подшипников на себе не поворачивают.
        let f = if world.scene.slider(joint_key(bp, 0)) || stabil::is(sub) { IVec3::ZERO } else { with(|b| b.facing.get(&(dim.to_owned(), bp)).copied()).unwrap_or(IVec3::ZERO) };
        out.push(kinetics::KinBearing { body: body as i64, x: cell.x, y: cell.y, z: cell.z, child: *id as i64, ax: start.x, ay: start.y, az: start.z, fx: f.x, fy: f.y, fz: f.z });
    }
    out.sort_by_key(|b| (b.body, b.x, b.y, b.z));
    out
}

/// Ветряные мельницы задают скорость своей сети (до решения сетей).
pub(crate) fn prepare(dim: &str, nodes: &mut HashMap<IVec3, Node>) {
    with(|b| {
        for (p, n) in nodes.iter_mut() {
            if n.kind == (Kind::Bearing { windmill: true }) {
                n.rpm = b.wind.get(&(dim.to_owned(), *p)).copied().unwrap_or(0);
            }
        }
    });
}

/// Скорость поршня/шкива вдоль хода (блоков в секунду, «+» — выдвигается/опускается) по
/// скорости вала (`LinearActuatorBlockEntity.getMovementSpeed`).
fn linear_speed(mach: Mach, f: IVec3, rpm: f64) -> f64 {
    let v = (rpm / 512.0).clamp(-0.49, 0.49) * 20.0;
    match mach {
        // `GantryShaftBlockEntity.getPinionMovementSpeed`: по `facing` рельса.
        Mach::Gantry => -v,
        Mach::Piston { .. } => {
            let step = (f.x + f.y + f.z) as f64;
            let modifier = step * if f.z != 0 { -1.0 } else { 1.0 };
            v * -modifier
        }
        _ => v,
    }
}

/// Время мира для часов: (часы 0..24, минуты 0..60) (`ClockworkBearingBlockEntity`).
fn clock_time(host: &dyn Host, level: LevelRef) -> (f64, f64) {
    let t = level.day_time(host).unwrap_or(0).rem_euclid(24000);
    let hours = ((t / 1000 + 6) % 24) as f64;
    let minutes = ((t % 1000) * 60 / 1000) as f64;
    (hours, minutes)
}

/// Ход ползуна механизма: от и до (в клетках). У каретки `bearing_x` = (0, вперёд, назад).
fn limits(mach: Mach, x: IVec3) -> [f64; 2] {
    match mach {
        Mach::Gantry => [-x.z as f64, x.y as f64],
        _ => [0.0, x.y as f64],
    }
}

/// One tick of a shaft turning at `turn` rad/s: the new angle to be at, and the speed that brings a
/// structure now at `angle` there. Unlike a free swivel, a mechanical bearing's angle is determined
/// solely by its shaft, so external pushes or wind never overwrite `aim`.
fn follow(aim: f64, angle: f64, turn: f64) -> (f64, f64) {
    const TICK: f64 = 0.05;
    let to = wrap(aim + turn * TICK);
    let off = wrap(to - angle);
    (to, off / TICK)
}

/// `MechanicalBearingBlockEntity.isNearInitialAngle`
fn near_start(angle: f64) -> bool {
    wrap(angle).abs() < std::f64::consts::FRAC_PI_8
}

fn wrap(a: f64) -> f64 {
    let t = std::f64::consts::TAU;
    (a + std::f64::consts::PI).rem_euclid(t) - std::f64::consts::PI
}

/// Блок поставлен или заменён: его скорость до сети — 0. Механизм, поставленный к уже
/// крутящемуся валу, собирается (`KineticBlockEntity.onSpeedChanged` → `assembleNextTick`).
/// После загрузки мира скорость неизвестна (`None`) и сборки нет, как в Create.
pub(crate) fn placed(dim: &str, pos: IVec3) {
    with(|b| {
        b.last_speed.insert((dim.to_owned(), pos), 0.0);
        b.last_speed.insert((dim.to_owned(), pos + kinetics::OUTER), 0.0);
    });
}

/// Тик механизмов уровня: просьбы игроков, сборка по вращению, моторы шарниров, разборка.
pub(crate) fn server_tick(host: &mut dyn ServerHost, st: &mut State, dim: &str, level: LevelRef, nodes: &HashMap<IVec3, Node>, speeds: &HashMap<IVec3, f64>) {
    let tick = st.world(dim).tick;

    // 1. Просьбы игроков.
    let reqs: Vec<(IVec3, u128, Req)> = {
        let mut q = REQ.lock().unwrap_or_else(|e| e.into_inner());
        let (mine, rest): (Vec<_>, Vec<_>) = q.drain(..).partition(|r| r.0 == dim);
        *q = rest;
        mine.into_iter().map(|r| (r.1, r.2, r.3)).collect()
    };
    for (pos, _, req) in reqs {
        // Клик по пластине — всё равно что по подшипнику под ней.
        let pos = if crate::api::bearings::is_plate(&block_at(&*host, level, pos)) {
            let world = st.world(dim);
            let owner = world.subs.values().find_map(|s| {
                let (bp, start) = s.bearing?;
                let cell = plate_of(&*host, s, start)?;
                (s.plot.map(|b| b + cell) == Some(pos)).then_some(bp)
            });
            let Some(bp) = owner else { continue };
            bp
        } else {
            pos
        };
        if req == Req::Toggle && kinetics::block_of(&state_at(&*host, level, pos)) == CARRIAGE {
            // Каретка: ПКМ пустой рукой — попробовать собрать (`checkValidGantryShaft`).
            let speed = carriage_rail(&*host, level, pos).and_then(|(r, _)| speeds.get(&r).copied()).unwrap_or(0.0);
            let r = assemble_gantry(host, st, dim, level, pos, speed);
            exception::record(host, level, pos, &r);
            continue;
        }
        let Some((_, mach)) = machine_at(&*host, level, pos) else { continue };
        let key = (dim.to_owned(), pos);
        let assembled = child_of(st.world(dim), pos).is_some();
        if child_of(st.world(dim), pos).and_then(|id| st.world(dim).subs.get(&id)).is_some_and(stabil::is) {
            continue;
        }
        match req {
            Req::Reverse if mach == (Mach::Bearing { windmill: true }) => {
                let s = state_at(&*host, level, pos);
                let rev = kinetics::prop(&s, "mode") != Some("counter_clockwise");
                set_block_str(host, level, pos, &plotsrv::with_prop(&s, "mode", if rev { "counter_clockwise" } else { "clockwise" }));
                with(|b| b.wind.remove(&key));
            }
            Req::Reverse => {}
            Req::Start if assembled => {}
            Req::Start => {
                let r = assemble(host, st, dim, level, pos);
                exception::record(host, level, pos, &r);
            }
            // Шкив: ПКМ пустой рукой — собрать, если вал крутится (`assembleNextTick`).
            Req::Toggle if mach == Mach::Pulley && !assembled => {
                let speed = speeds.get(&pos).copied().unwrap_or(0.0);
                if speed != 0.0 {
                    let r = assemble_linear(host, st, dim, level, pos, linear_speed(mach, IVec3::NEG_Y, speed) > 0.0);
                    exception::record(host, level, pos, &r);
                }
            }
            // Лифт: ПКМ — разобрать или собрать, если вал крутится (`ElevatorPulleyBlockEntity.clicked`).
            Req::Toggle if mach == Mach::Elevator && assembled => {
                with(|b| b.stop.insert(key));
            }
            Req::Toggle if mach == Mach::Elevator => {
                let speed = speeds.get(&pos).copied().unwrap_or(0.0);
                let r = assemble_elevator(host, st, dim, level, pos, speed);
                exception::record(host, level, pos, &r);
            }
            Req::Toggle if mach.linear() => {}
            Req::Toggle if assembled => {
                with(|b| b.stop.insert(key));
            }
            Req::Toggle => {
                let r = if mach == Mach::Clock { assemble_clock(host, st, dim, level, pos) } else { assemble(host, st, dim, level, pos) };
                exception::record(host, level, pos, &r);
            }
        }
    }

    // 2. Сборка по вращению: подшипник и часы — когда вращение появилось; поршень и шкив —
    //    когда оно появилось или сменило сторону.
    let mut starts = Vec::new();
    for (p, n) in nodes {
        let (rotary, linear) = match n.kind {
            Kind::Bearing { windmill: false } | Kind::Clock | Kind::Addon(_) => (true, false),
            Kind::Piston { .. } | Kind::Pulley | Kind::Gantry { .. } => (false, true),
            _ => continue,
        };
        // Каретку двигает рельс под ней: его скорость.
        // Следящий подшипник собирается от шестерни, а не от вала, который идёт сквозь него.
        if kinetics::is_outer(*p) || nodes.contains_key(&(*p + kinetics::OUTER)) {
            let swivel = crate::api::bearings::swivel(&block_at(&*host, level, kinetics::cell_of(*p))).is_some();
            if swivel != kinetics::is_outer(*p) {
                continue;
            }
        }
        let speed = match n.kind {
            Kind::Gantry { .. } => carriage_rail_nodes(nodes, *p, n).and_then(|r| speeds.get(&r).copied()).unwrap_or(0.0),
            _ => speeds.get(p).copied().unwrap_or(0.0),
        };
        let prev = with(|b| b.last_speed.insert((dim.to_owned(), *p), speed));
        let start = match prev {
            // `onSpeedChanged`: every change of speed tries again, not just the start.
            Some(old) if speed != 0.0 && matches!(n.kind, Kind::Gantry { .. }) => old == 0.0 || old.signum() != speed.signum(),
            Some(old) if speed != 0.0 => (rotary || linear) && old != speed,
            _ => false,
        };
        if start {
            starts.push((kinetics::cell_of(*p), speed));
        }
    }
    starts.sort_by_key(|p| (p.0.x, p.0.y, p.0.z));
    for (p, speed) in starts {
        if nodes.get(&p).is_some_and(|n| matches!(n.kind, Kind::Gantry { .. })) {
            let r = assemble_gantry(host, st, dim, level, p, speed);
            exception::record(host, level, p, &r);
            continue;
        }
        if child_of(st.world(dim), p).is_some() {
            continue;
        }
        let Some((f, mach)) = machine_at(&*host, level, p) else { continue };
        if mach == Mach::Addon && crate::api::bearings::only_by_hand(&block_at(&*host, level, p)) {
            continue;
        }
        let r = match mach {
            Mach::Clock => assemble_clock(host, st, dim, level, p),
            Mach::Piston { .. } | Mach::Pulley => assemble_linear(host, st, dim, level, p, linear_speed(mach, f, speed) > 0.0),
            Mach::Bearing { .. } | Mach::Addon | Mach::Swivel => assemble(host, st, dim, level, p),
            Mach::Gantry | Mach::Elevator => continue,
        };
        exception::record(host, level, p, &r);
    }

    // 3. Собранные механизмы.
    stabil::note(dim, st.world(dim));
    let list: Vec<(u64, IVec3, IVec3)> = {
        let world = st.world(dim);
        let mut v: Vec<(u64, IVec3, IVec3)> = world.subs.iter().filter(|(_, s)| s.bearing_x.x == 0).filter_map(|(id, s)| s.bearing.map(|b| (*id, b.0, b.1))).collect();
        v.sort_by_key(|x| x.0);
        v
    };
    with(|b| {
        let active: HashSet<_> = list.iter().map(|&(child, bp, _)| (bp, child)).collect();
        b.pulley_offset.retain(|(d, p), (child, _)| d != dim || active.contains(&(*p, *child)));
    });
    for (child, bp, start) in list {
        let key = (dim.to_owned(), bp);
        let hk = hinge_key(bp);
        let on_body = plot::in_area(bp.x, bp.z);
        let minute = minute_of(st.world(dim), bp);
        let machine = machine_at(&*host, level, bp);
        // Следящий подшипник сломан — постройка остаётся телом, но без пластины.
        if machine.is_none_or(|(_, m)| m == Mach::Swivel)
            && let Some(sub) = st.world(dim).subs.get(&child)
        {
            let plate = plate_of(&*host, sub, start);
            if machine.is_none() && plate.is_some() {
                if !on_body || parent_of(st.world(dim), bp, child).is_some() || block_at(&*host, level, bp) == "minecraft:air" {
                    detach(host, st, dim, level, child, plate);
                }
                continue;
            }
            // Сломали пластину — подшипник ломается вслед за ней, без добычи: она уже выпала.
            if machine.is_some() && plate.is_none() {
                let _ = level.destroy_block(host, bp.to_array(), false, None, false);
                if on_body {
                    plot::push_change(bp);
                }
                detach(host, st, dim, level, child, None);
                continue;
            }
        }
        let Some((f, mach)) = machine else {
            // Механизм сломан — постройка встаёт на место как есть.
            if !on_body || parent_of(st.world(dim), bp, child).is_some() {
                if let Some(m) = minute {
                    disassemble(host, st, dim, level, m, true);
                }
                disassemble(host, st, dim, level, child, true);
            }
            continue;
        };
        // `LinearActuatorBlockEntity.remove`: поршень с постройкой всегда «едет». Другое состояние —
        // за один тик его сменил новый, а постройка осталась от прежнего.
        if matches!(mach, Mach::Piston { .. }) && kinetics::prop(&state_at(&*host, level, bp), "state") != Some("moving") {
            if !on_body || parent_of(st.world(dim), bp, child).is_some() {
                disassemble(host, st, dim, level, child, true);
            }
            continue;
        }
        if with(|b| b.facing.get(&key).is_some_and(|old| *old != f)) {
            // Механизм повернули ключом.
            if let Some(m) = minute {
                disassemble(host, st, dim, level, m, true);
            }
            let off = linear_offset(st.world(dim), bp);
            if disassemble(host, st, dim, level, child, true) {
                after_linear(host, level, bp, mach, off);
            }
            continue;
        }
        let world = st.world(dim);
        let parent = if on_body {
            match parent_of(world, bp, child) {
                Some(p) => Some(p),
                None => continue, // участок тела ещё не готов
            }
        } else {
            None
        };
        if !world.scene.hinge_alive(hk) || world.scene.hinge_child(hk) != Some(child) {
            let here = match parent {
                Some((_, base)) => (bp - base).as_dvec3() + 0.5,
                None => bp.as_dvec3() + 0.5,
            };
            if !on_body && mach != Mach::Gantry {
                world.scene.ignore_cells.insert(bp);
            }
            let lim = limits(mach, world.subs.get(&child).map_or(IVec3::ZERO, |s| s.bearing_x));
            if !add_joint(world, mach, hk, parent.map(|p| p.0), child, here, start, f, lim) {
                continue;
            }
            with(|b| b.facing.insert(key.clone(), f));
        }
        if (mach.linear() && mach != Mach::Gantry) || mach == Mach::Swivel {
            if let Some(sub) = world.subs.get_mut(&child) {
                sub.skip = Some(bp);
            }
        }
        tag_displays(host, world, child, bp, start);
        // Постройки механизмов Create проходят сквозь блоки мира (`ContraptionCollider`
        // сталкивает их только с существами).
        world.scene.set_no_world(child, mach != Mach::Swivel);
        if let Some(m) = minute {
            world.scene.set_no_world(m, true);
        }
        if let Some(m) = minute {
            let mk = joint_key(bp, 1);
            if !world.scene.hinge_alive(mk) || world.scene.hinge_child(mk) != Some(m) {
                if let Some(msub) = world.subs.get(&m) {
                    let (mstart, k) = (msub.bearing.map_or(IVec3::ZERO, |b| b.1), msub.bearing_x.y);
                    let p1 = (start + f * k).as_dvec3() + 0.5 - f.as_dvec3() * 0.5;
                    let p2 = mstart.as_dvec3() + 0.5 - f.as_dvec3() * 0.5;
                    world.scene.add_hinge(mk, Some(child), m, p1, p2, f.as_dvec3());
                }
            }
            if let Some(mstart) = world.subs.get(&m).and_then(|s| s.bearing.map(|b| b.1)) {
                tag_displays(host, world, m, bp, mstart);
            }
        }

        if world.subs.get(&child).is_some_and(stabil::is) {
            if let Some((pid, _)) = parent {
                stabil::tick(world, hk, pid, f);
            }
            continue;
        }
        // Блок-сущность механизма не отозвалась (чанк ещё грузится) — мотор не трогать.
        if !nodes.contains_key(&bp) {
            continue;
        }
        if mach == Mach::Swivel {
            let state = state_at(&*host, level, bp);
            let Some(def) = crate::api::bearings::swivel(kinetics::block_of(&state)) else { continue };
            let sign = (f.x + f.y + f.z) as f64;
            let Some(angle) = world.scene.hinge_angle(hk).map(|a| a.to_degrees() * sign) else { continue };
            let servo = |world: &mut LevelWorld, to: f64, turn: f64, k: f64, d: f64| {
                world.scene.set_hinge_servo(hk, wrap(to.to_radians() * sign), turn.to_radians() * 20.0 * sign, k, d);
            };
            let waiting = with(|b| b.retry.get(&key).is_some_and(|t| tick < *t));
            if with(|b| b.stop.contains(&key)) && !waiting {
                // `Rotation.NONE`: блоки встают так, как стояли до сборки.
                let turn = (-angle).clamp(-18.0, 18.0);
                servo(world, angle + turn, turn, 1600.0, 40.0);
                if angle.abs() > 1.5 {
                    continue;
                }
                if !disassemble(host, st, dim, level, child, false) {
                    with(|b| {
                        b.stop.remove(&key);
                        b.target.insert(key.clone(), 0.0);
                        b.retry.insert(key.clone(), tick + 20);
                    });
                }
                continue;
            }
            let cog = speeds.get(&(bp + kinetics::OUTER)).copied().unwrap_or(0.0);
            let grip = (def.tick)(&crate::api::bearings::Swivel {
                dimension: dim,
                pos: bp.to_array(),
                state: crate::api::State::new(&state),
                cog: crate::sequencer::limit_angle(dim, bp + kinetics::OUTER, cog),
                angle,
            });
            match grip {
                crate::api::bearings::Grip::Free { friction } => {
                    with(|b| b.target.remove(&key));
                    world.scene.set_hinge_friction(hk, friction);
                }
                crate::api::bearings::Grip::Hold { turn, stiffness, damping } => {
                    let to = with(|b| {
                        let t = b.target.entry(key.clone()).or_insert(angle);
                        *t = (*t + turn).rem_euclid(360.0);
                        *t
                    });
                    servo(world, to, turn, stiffness, damping);
                }
            }
            continue;
        }
        // Режим механизма (окошко значения, как в Create).
        let mode = kinetics::prop(&state_at(&*host, level, bp), "mode").unwrap_or("").to_owned();
        let rpm = match mach {
            Mach::Bearing { windmill: true } => {
                if tick % 20 == 0 || with(|b| !b.wind.contains_key(&key)) {
                    let sails = count_sails(&*host, level, world, child);
                    let dir = if mode == "counter_clockwise" { -1 } else { 1 };
                    let rpm = (sails as i32 / cfg::WINDMILL_SAILS_PER_RPM.get()).clamp(1, 16) * dir;
                    with(|b| b.wind.insert(key.clone(), rpm));
                }
                with(|b| b.wind.get(&key).copied().unwrap_or(0)) as f64
            }
            _ => speeds.get(&bp).copied().unwrap_or(0.0),
        };
        // `onSpeedChanged`: любая смена скорости снова пускает упёршийся поршень или шкив
        // (`waitingForSpeedChange`), а остановка вала разбирает сразу.
        let stopped = with(|b| {
            let (last, turned) = b.ran.get(&key).copied().unwrap_or((rpm, false));
            if last != rpm && rpm != 0.0 {
                b.snap.remove(&key);
            }
            b.ran.insert(key.clone(), (rpm, turned || rpm != 0.0));
            turned && rpm == 0.0
        });
        // Интерфейс хранилища переносит предметы — постройка стоит (`MovementContext.stall`),
        // но не разбирается.
        // Обратный ход отпускает: постройка уходит от блока, который ломала.
        let stalled = crate::transport::stalled(dim, child)
            && with(|b| {
                let s = *b.stall_sign.entry(key.clone()).or_insert(rpm.signum());
                s == 0.0 || rpm == 0.0 || rpm.signum() == s
            });
        if !crate::transport::stalled(dim, child) {
            with(|b| b.stall_sign.remove(&key));
        }
        let rpm = if stalled { 0.0 } else { rpm };
        // Вращение пропало не на миг (после загрузки сеть считается не сразу).
        let still = with(|b| {
            let n = b.still.entry(key.clone()).or_insert(0);
            *n = if stalled && !stopped { *n } else if rpm == 0.0 { *n + 1 } else { 0 };
            *n
        });
        let windmill = mach == (Mach::Bearing { windmill: true });
        // Остановили кликом / вращение пропало.
        let clicked = with(|b| b.stop.contains(&key));
        let idle = !windmill && still >= if stopped { 2 } else { 10 };
        let retry_wait = with(|b| b.retry.get(&key).is_some_and(|t| tick < *t));

        if mach == Mach::Elevator {
            let Some(off) = world.scene.slider_offset(hk) else { continue };
            let ext = world.subs.get(&child).map_or(0, |s| s.bearing_x.y);
            let info = elevator_info(&*host, world, child, dim, bp, start);
            if clicked {
                // Разобрать: доехать до целой клетки и встать блоками.
                let target = off.round().clamp(0.0, ext as f64);
                let err = target - off;
                world.scene.set_hinge_speed(hk, (err * 6.0).clamp(-2.0, 2.0));
                if err.abs() > 0.02 || retry_wait {
                    continue;
                }
                if disassemble(host, st, dim, level, child, false) {
                    if let Some((k, _)) = info {
                        elevator::deactivate(&k);
                    }
                } else {
                    with(|b| b.retry.insert(key.clone(), tick + 20));
                }
                continue;
            }
            // `ElevatorPulleyBlockEntity.getMovementSpeed`: разгон, торможение у этажа.
            let target_off = info
                .as_ref()
                .and_then(|(k, cyo)| elevator::target(&*host, level, k).map(|t| bp.y - t + cyo - 1))
                .filter(|t| (0..=ext).contains(t))
                .map_or(off.round(), |t| t as f64);
            if let Some(base) = world.subs.get(&child).and_then(|s| s.plot) {
                let bounds = info.as_ref().map(|(k, cyo)| (k, bp.y + cyo - 1 - ext..=bp.y + cyo - 1));
                crate::controls::lift(&*host, level, dim, base, bounds, off.round() as i32, target_off.round() as i32, tick % 20 == 0);
            }
            let diff = target_off - off;
            let ms = (rpm * 2.0 / 512.0).clamp(-1.99, 1.99);
            let lim = ms.abs();
            let acc = 0.0075 + (0.0175 - 0.0075) * lim;
            let decel = (2.0 * diff.abs() * acc).sqrt();
            let (prev, was) = with(|b| b.elev.get(&key).copied().unwrap_or((0.0, true)));
            let sp = diff.clamp(-lim, lim).clamp(prev - acc, prev + acc).clamp(-decel, decel);
            let arrived = diff.abs() < 0.5;
            with(|b| b.elev.insert(key.clone(), (sp, arrived)));
            if arrived {
                world.scene.set_hinge_speed(hk, (diff * 6.0).clamp(-2.0, 2.0));
            } else {
                world.scene.set_hinge_speed(hk, sp * 20.0);
            }
            if let Some((k, cyo)) = info {
                // `ContactMovementBehaviour.visitNewPosition`: контакт кабины проходит этаж.
                elevator::floor_reached(host, level, &k, bp.y + cyo - 1 - off.round() as i32);
                let level_y = bp.y + cyo - 1 - target_off as i32;
                if arrived && !was {
                    elevator::arrived(host, level, &k, level_y);
                    let at = bp.as_dvec3() + 0.5 - DVec3::Y * off;
                    create::play_at_pub(host, dim, "create:contraption_disassemble", at, 0.75, 0.8);
                } else if arrived && tick % 10 == 0 {
                    elevator::arrived(host, level, &k, level_y);
                }
            }
            continue;
        }

        if mach.linear() {
            let Some(off) = world.scene.slider_offset(hk) else { continue };
            if mach == Mach::Pulley && !on_body {
                let previous = with(|b| b.pulley_offset.insert(key.clone(), (child, off)));
                if pulley_crossed(previous, child, off) {
                    // Not the rendered rope length or a loaded static placement:
                    // PulleyBlockEntity.tick checks an actual downward crossing.
                    crate::advancements::machine_event(host, level, bp.to_array(), crate::advancements::Builtin::PulleyMaxed);
                }
            }
            let x = world.subs.get(&child).map_or(IVec3::ZERO, |s| s.bearing_x);
            let [lo, ext] = limits(mach, x);
            let init = if mach == Mach::Gantry { 0.0 } else { x.z as f64 };
            let v = linear_speed(mach, f, crate::sequencer::limit_distance(dim, bp, rpm));
            // Упёрся в блоки мира (`LinearActuatorBlockEntity.collided`): встать на ближайшую
            // клетку и ждать смены вращения (или встать блоками, если режим велит).
            let mut snap = with(|b| b.snap.get(&key).copied()).map(|(t, s, c)| (t, if c == child { s } else { 0.0 }));
            if let Some((_, s)) = snap
                && v * s <= 0.0
                && (s == 0.0 || v != 0.0)
            {
                with(|b| b.snap.remove(&key));
                snap = None;
            }
            if snap.is_none()
                && v != 0.0
                && let Some(axis) = world.scene.slider_axis(hk)
                && linear_blocked(&*host, world, level, child, axis * v.signum(), v.abs() * DT, bp)
            {
                let t = off.round().clamp(lo, ext);
                with(|b| b.snap.insert(key.clone(), (t, v.signum(), child)));
                snap = Some((t, v.signum()));
            }
            if let Some((target, _)) = snap {
                // `resetContraptionToOffset`
                slide_by(world, hk, child, target - off);
                let may_place = match mode.as_str() {
                    "never_place" => false,
                    "place_returned" => (target - init).abs() < 0.5,
                    _ => true,
                };
                if !may_place || retry_wait {
                    continue;
                }
                if disassemble(host, st, dim, level, child, false) {
                    with(|b| b.snap.remove(&key));
                    after_linear(host, level, bp, mach, target as i32);
                } else {
                    with(|b| {
                        b.retry.insert(key.clone(), tick + 20);
                    });
                }
                continue;
            }
            let at_end = (v > 0.0 && off >= ext - 0.02) || (v < 0.0 && off <= lo + 0.02);
            let end = if v > 0.0 { ext } else { lo };
            // Когда вставать блоками (`MovementMode`): в конце хода или при остановке; только в
            // начальном положении; никогда.
            // После неудачной попытки (клетка занята) — ждать, следуя вращению.
            let place = !retry_wait
                && match mode.as_str() {
                    "never_place" => false,
                    "place_returned" => (at_end && end == init) || (idle && (off - init).abs() < 0.5),
                    _ => at_end || idle,
                };
            if place && !clicked {
                with(|b| b.stop.insert(key.clone()));
            }
            if !(place || clicked) {
                world.scene.set_hinge_speed(hk, v);
                continue;
            }
            let target = off.round().clamp(lo, ext);
            slide_by(world, hk, child, target - off);
            if retry_wait {
                continue;
            }
            if disassemble(host, st, dim, level, child, false) {
                after_linear(host, level, bp, mach, target as i32);
            } else {
                // Встать некуда (дорисовали шток сзади, прицепили блок, а его клетка
                // занята): не замирать — снова слушаться вала и попробовать позже.
                with(|b| {
                    b.stop.remove(&key);
                    b.retry.insert(key.clone(), tick + 20);
                });
            }
            continue;
        }

        if mach == Mach::Clock {
            let mk = joint_key(bp, 1);
            let Some(ha) = world.scene.hinge_angle(hk) else { continue };
            let ma = world.scene.hinge_angle(mk);
            let stopping = clicked || idle;
            if stopping {
                // `ClockworkBearingBlockEntity.disassemble`: обе стрелки — туда, где стояли.
                if let Some(m) = minute {
                    turn_by(world, hk, child, m, start, f, -ha - ma.unwrap_or(0.0));
                }
                turn_by(world, hk, child, child, start, f, -ha);
                world.scene.set_hinge_speed(mk, 0.0);
            }
            let (ht, mt, hmax, mmax) = if stopping {
                (ha, ma, 0.0, 0.0)
            } else {
                let (hours, minutes) = clock_time(&*host, level);
                // `ClockHands`: какая стрелка первая (ближняя к подшипнику), 12 или 24 часа.
                let hour = if mode == "hour_first_24" { -hours * 15f64.to_radians() } else { -(hours % 12.0) * 30f64.to_radians() };
                let min = -minutes * 6f64.to_radians();
                let per_s = rpm.abs() * 0.3 * 20.0 * std::f64::consts::PI / 180.0;
                let (first, second) = if mode == "minute_first" { (min, hour) } else { (hour, min) };
                // Вторая крепится к первой: её угол — относительно первой.
                (first, Some(second - ha), per_s / 2.0, per_s)
            };
            let herr = wrap(ht - ha);
            world.scene.set_hinge_speed(hk, (herr * 6.0).clamp(-hmax, hmax));
            if let (Some(a), Some(t)) = (ma, mt) {
                world.scene.set_hinge_speed(mk, (wrap(t - a) * 6.0).clamp(-mmax, mmax));
            }
            if !stopping || retry_wait {
                continue;
            }
            if let Some(m) = minute {
                if !disassemble(host, st, dim, level, m, false) {
                    with(|b| b.retry.insert(key.clone(), tick + 20));
                    continue;
                }
            }
            if !disassemble(host, st, dim, level, child, false) {
                with(|b| b.retry.insert(key.clone(), tick + 20));
            }
            continue;
        }

        let angle = world.scene.hinge_angle(hk).unwrap_or(0.0);
        let mut at_once = mach != Mach::Addon;
        let released = if mach == Mach::Addon {
            let state = state_at(&*host, level, bp);
            let Some(def) = crate::api::bearings::of(kinetics::block_of(&state)) else { continue };
            let sign = f.x + f.y + f.z;
            let cells = || sub_cells(&*host, level, world, child, start);
            let mut t = crate::api::bearings::Turning {
                dimension: dim,
                pos: bp.to_array(),
                state: crate::api::State::new(&state),
                shaft: speeds.get(&bp).copied().unwrap_or(0.0),
                angle: angle.to_degrees() * sign as f64,
                stop: clicked,
                turn: 0.0,
                tilt: [0.0, 0.0, 0.0, 1.0],
                release: false,
                reset: false,
                at_once: false,
                body: child,
                cells: &cells,
            };
            (def.tick)(&mut t);
            let (turn, tilt, release, reset) = (t.turn, DQuat::from_array(t.tilt), t.release, t.reset);
            at_once = t.at_once;
            world.scene.tilt_hinge(hk, tilt);
            if !release {
                let turn = if stalled || !turn.is_finite() { 0.0 } else { turn };
                world.scene.set_hinge_speed(hk, turn.to_radians() * 20.0 * sign as f64);
                continue;
            }
            if reset {
                turn_by(world, hk, child, child, start, f, -angle);
                if !with(|b| b.retry.get(&key).is_some_and(|t| tick < *t)) && !disassemble(host, st, dim, level, child, false) {
                    with(|b| b.retry.insert(key.clone(), tick + 20));
                }
                continue;
            }
            true
        } else {
            false
        };
        // `RotationMode`: при остановке ставить всегда; только у начального угла; никогда.
        let place = idle
            && mach != Mach::Addon
            && match mode.as_str() {
                "never_place" => false,
                "place_returned" => near_start(angle),
                _ => true,
            };
        if place && !clicked {
            with(|b| b.stop.insert(key.clone()));
        }
        if !(place || clicked || released) {
            // Угловая скорость вокруг положительного конца оси подшипника, как у вала.
            let sign = f.x + f.y + f.z;
            let rpm = if windmill { rpm } else { crate::sequencer::limit_angle(dim, bp, rpm) };
            let turn = rpm * std::f64::consts::TAU / 60.0 * sign as f64;
            if windmill {
                world.scene.set_hinge_speed(hk, turn);
            } else {
                let (from, to, speed) = with(|b| {
                    let aim = b.aim.entry(key.clone()).or_insert((child, angle));
                    let prev = if aim.0 == child { aim.1 } else { angle };
                    let (to, speed) = follow(prev, angle, turn);
                    *aim = (child, to);
                    (prev, to, speed)
                });
                if world.scene.hinge_parent(hk).is_some() {
                    world.scene.set_hinge_fixed(hk, from, to, turn);
                } else {
                    world.scene.set_hinge_speed(hk, speed);
                }
            }
            continue;
        }
        // Остановка (`MechanicalBearingBlockEntity.disassemble`): мельница — в исходное
        // положение, подшипник — в ближайшие 90°, и сразу блоками. Подшипник аддона доворачивает.
        let q = std::f64::consts::FRAC_PI_2;
        let target = if windmill { 0.0 } else { (angle / q).round() * q };
        let err = target - angle;
        if !at_once {
            world.scene.set_hinge_speed(hk, (err * 4.0).clamp(-1.5, 1.5));
            if err.abs() > 0.02 {
                continue;
            }
        } else {
            turn_by(world, hk, child, child, start, f, err);
        }
        if retry_wait {
            continue;
        }
        if !disassemble(host, st, dim, level, child, false) {
            with(|b| b.retry.insert(key.clone(), tick + 20));
        }
    }
}

/// Поставить ползун `key` ровно, сдвинув постройку `child` на `by` вдоль оси, и держать.
fn slide_by(world: &mut LevelWorld, key: u64, child: u64, by: f64) {
    world.scene.set_hinge_speed(key, 0.0);
    if by.abs() < 1e-6 {
        return;
    }
    if let (Some(axis), Some(pose)) = (world.scene.slider_axis(key), world.scene.pose(child)) {
        world.scene.set_pose(child, pose.origin + axis * by, pose.rotation);
    }
}

/// Повернуть тело `body` на `by` вокруг оси шарнира `key`, который держит `child` в клетке
/// `start`, и держать.
fn turn_by(world: &mut LevelWorld, key: u64, child: u64, body: u64, start: IVec3, f: IVec3, by: f64) {
    world.scene.set_hinge_speed(key, 0.0);
    if wrap(by).abs() < 1e-6 {
        return;
    }
    if let (Some(axis), Some(hinge), Some(pose)) = (world.scene.slider_axis(key), world.scene.pose(child), world.scene.pose(body)) {
        let pivot = hinge.to_world(start.as_dvec3() + 0.5 - f.as_dvec3() * 0.5);
        let turn = DQuat::from_axis_angle(axis, by);
        world.scene.set_pose(body, pivot + turn * (pose.origin - pivot), (turn * pose.rotation).normalize());
    }
}

/// Шарнир (подшипник, часы) или ползун (поршень, шкив) механизма. `here` — центр клетки
/// механизма в сетке родителя (или мира), `start` — клетка тела у механизма.
#[allow(clippy::too_many_arguments)]
fn add_joint(world: &mut LevelWorld, mach: Mach, key: u64, parent: Option<u64>, child: u64, here: DVec3, start: IVec3, f: IVec3, lim: [f64; 2]) -> bool {
    let fv = f.as_dvec3();
    if mach.linear() {
        // Ход: от «втянут» (голова/магнит в клетке механизма) до `ext` клеток вперёд.
        world.scene.add_slider(key, parent, child, here, start.as_dvec3() + 0.5, fv, lim)
    } else {
        // Подшипник аддона может наклонять ось: точка наклона — внутри его клетки.
        let k = if mach == Mach::Addon { crate::api::bearings::PIVOT } else { 0.5 };
        let done = world.scene.add_hinge(key, parent, child, here + fv * k, start.as_dvec3() + 0.5 - fv * (1.0 - k), fv);
        if mach == Mach::Swivel {
            world.scene.hinge_apart(key);
        }
        done
    }
}

/// PulleyBlockEntity.getCurrentValue: высота нижнего конца каната.
pub(crate) fn pulley_y(host: &dyn Host, level: LevelRef, dim: &str, p: IVec3) -> i32 {
    if let Ok(st) = STATE.try_lock()
        && let Some(world) = st.worlds.get(dim)
        && let Some(off) = world.scene.slider_offset(hinge_key(p))
    {
        return p.y - off as i32;
    }
    let mut y = p.y;
    for i in 1..=cfg::MAX_ROPE_LENGTH.get() {
        let s = crate::transport::state_at(host, level, p - IVec3::Y * i);
        match kinetics::block_of(&s) {
            ROPE => y -= 1,
            MAGNET => return y - 1,
            _ => break,
        }
    }
    y
}

/// Насколько выдвинут поршень/опущен шкив `bp` (в целых клетках).
fn linear_offset(world: &LevelWorld, bp: IVec3) -> i32 {
    let ext = child_of(world, bp).and_then(|c| world.subs.get(&c)).map_or(0, |s| s.bearing_x.y);
    world.scene.slider_offset(hinge_key(bp)).map_or(0, |o| (o.round() as i32).clamp(0, ext))
}

/// После того как постройка поршня/шкива встала блоками: поршень — «втянут»/«выдвинут»,
/// шкив — канат от себя до магнита.
fn after_linear(host: &mut dyn ServerHost, level: LevelRef, bp: IVec3, mach: Mach, off: i32) {
    match mach {
        Mach::Piston { .. } => {
            let s = state_at(&*host, level, bp);
            if !s.is_empty() {
                let new = plotsrv::with_prop(&s, "state", if off == 0 { "retracted" } else { "extended" });
                set_block_str(host, level, bp, &new);
            }
        }
        Mach::Pulley => {
            for k in 1..off {
                let c = bp - IVec3::Y * k;
                if is_air(&block_at(&*host, level, c)) {
                    set_block_str(host, level, c, ROPE);
                }
            }
        }
        _ => {}
    }
}

fn set_block_str(host: &mut dyn ServerHost, level: LevelRef, p: IVec3, state: &str) {
    if let Some(id) = host.block_state_id(state) {
        let _ = level.set_block(host, arr_i(p), id, BlockUpdateFlags::CLIENTS);
        if plot::in_area(p.x, p.z) {
            plot::push_change(p);
        }
    }
}

/// Повесить на display-сущности тела теги механизма (когда все они найдены).
fn tag_displays(host: &mut dyn ServerHost, world: &mut LevelWorld, child: u64, bp: IVec3, start: IVec3) {
    let Some(sub) = world.subs.get_mut(&child) else { return };
    if sub.bearing_tagged || sub.visuals.iter().any(|v| v.display.is_none()) {
        return;
    }
    for v in &sub.visuals {
        if let Some(d) = v.display {
            let _ = d.entity().add_tag(host, &cell_tag("pbbr", bp));
            let _ = d.entity().add_tag(host, &cell_tag("pbbs", start));
            if sub.bearing_x != IVec3::ZERO {
                let _ = d.entity().add_tag(host, &cell_tag("pbbx", sub.bearing_x));
            }
        }
    }
    sub.bearing_tagged = true;
}

pub(crate) fn sail_material(
    host: &dyn Host,
    level: LevelRef,
    state: BlockState,
    at: IVec3,
) -> bool {
    let state = if block_id(host, state) == crate::copycats::PANEL {
        host.block_entity(level, at.to_array()).and_then(|be| be.data(host))
            .as_ref().and_then(crate::copycats::material)
            .and_then(|material| host.block_state_id(&material)).unwrap_or(state)
    } else {
        state
    };
    windmill_sail(host, state)
}

/// Крутит ли блок ветряной подшипник: тег Create или парус аддона.
fn windmill_sail(host: &dyn Host, state: BlockState) -> bool {
    host.block_in_tag(state.block(), "create:windmill_sails") == Some(true)
        || host.block_state_string(state).is_some_and(|s| crate::api::sails::of(&s).is_some())
}

fn count_sails(host: &dyn Host, level: LevelRef, world: &LevelWorld, child: u64) -> usize {
    world.subs.get(&child).map_or(0, |sub| {
        sub.visuals.iter().filter(|v| {
            sub.plot.map_or_else(
                || windmill_sail(host, v.state),
                |base| sail_material(host, level, v.state, base + v.local),
            )
        }).count()
    })
}

/// Блоки постройки подшипника аддона относительно её первой клетки `start`.
fn sub_cells(host: &dyn Host, level: LevelRef, world: &LevelWorld, child: u64, start: IVec3) -> Vec<crate::api::bearings::Cell> {
    let Some(sub) = world.subs.get(&child) else { return Vec::new() };
    sub.visuals
        .iter()
        .map(|v| crate::api::bearings::Cell {
            offset: (v.local - start).to_array(),
            state: host.block_state_string(v.state).unwrap_or_default(),
            sail: sub.plot.map_or_else(
                || windmill_sail(host, v.state),
                |base| sail_material(host, level, v.state, base + v.local),
            ),
        })
        .collect()
}

/// Тело механизма на теле: (тело, начало участка, поза).
pub(crate) type OnBody = Option<(u64, IVec3, BodyPose)>;

fn on_body_of(st: &mut State, dim: &str, pos: IVec3) -> Result<OnBody, String> {
    if !plot::in_area(pos.x, pos.z) {
        return Ok(None);
    }
    let world = st.world(dim);
    let (pid, base) = parent_of(world, pos, 0).ok_or("The structure is not ready yet")?;
    Ok(Some((pid, base, world.scene.pose(pid).ok_or("The structure is gone")?)))
}

/// Механизмы, чьи постройки сейчас собраны.
fn running(st: &mut State, dim: &str) -> HashSet<IVec3> {
    st.world(dim).subs.values().filter_map(|s| s.bearing.map(|b| b.0)).collect()
}

/// Поставить шарнир части, которую постройка `parent` держит ровно (src/stabil.rs).
#[allow(clippy::too_many_arguments)]
pub(crate) fn hold(world: &mut LevelWorld, dim: &str, pos: IVec3, f: IVec3, parent: u64, here: DVec3, child: u64, start: IVec3) {
    if add_joint(world, Mach::Bearing { windmill: false }, hinge_key(pos), Some(parent), child, here, start, f, [0.0, 0.0]) {
        with(|b| b.facing.insert((dim.to_owned(), pos), f));
    }
}

/// Угол, который держит запертый следящий подшипник, градусы.
pub(crate) fn goal(dim: &str, pos: IVec3) -> Option<f64> {
    with(|b| b.target.get(&(dim.to_owned(), pos)).copied())
}

/// Угол из сохранения (`TargetAngle`): действует, пока подшипник не выбрал другой.
pub(crate) fn set_goal(dim: &str, pos: IVec3, angle: f64) {
    with(|b| {
        b.target.entry((dim.to_owned(), pos)).or_insert(angle);
    });
}

/// Подшипник `pos` больше ничего не держит.
pub(crate) fn forget(dim: &str, pos: IVec3) {
    reset_state(dim, pos);
}

/// Постройка от `seeds` по правилам Create (src/contraption.rs). `seen` — клетки, которые
/// брать нельзя; `forced` — куда механизм толкает.
#[allow(clippy::too_many_arguments)]
fn collect(host: &dyn Host, st: &mut State, dim: &str, level: LevelRef, glue: &[GlueBox], seeds: &[IVec3], seen: &mut HashSet<IVec3>, steady: stabil::Steady<'_>, forced: Option<IVec3>) -> Result<(Vec<IVec3>, Vec<GlueBox>), String> {
    let running = running(st, dim);
    let is_running = |p: IVec3| running.contains(&p);
    contraption::Search { host, level, glue, running: &is_running, loose: false, steady }.collect(seeds, seen, forced)
}

/// Сделать из клеток тело механизма `pos`. Возвращает тело и его клетку 0 в мире (или на
/// участке родителя).
pub(crate) fn make_body(host: &mut dyn ServerHost, st: &mut State, dim: &str, pos: IVec3, cells: &[IVec3], on_body: OnBody) -> Result<(u64, IVec3), String> {
    let (made, _) = match on_body {
        Some((pid, base, pose)) => {
            let world = st.world(dim);
            let (lv, av) = (world.scene.linvel(pid), world.scene.angvel(pid));
            let com = pose.com_world();
            st.assemble_as(host, dim, cells, move |c| lv + av.cross(pose.to_world(c - base.as_dvec3()) - com), move |_| av, true, true, Some((pose, base)))
        }
        None => st.assemble_as(host, dim, cells, |_| DVec3::ZERO, |_| DVec3::ZERO, true, true, None),
    };
    let child = st.last_made.first().copied().filter(|_| made > 0).ok_or("The structure cannot be moved")?;
    // Начало сетки тела (его клетка 0) — там, где была самая малая клетка постройки.
    let world = st.world(dim);
    let cpose = world.scene.pose(child).ok_or("The structure is gone")?;
    let min = match on_body {
        Some((_, base, pose)) => base + pose.to_local(cpose.origin).round().as_ivec3(),
        None => cpose.origin.round().as_ivec3(),
    };
    for c in cells {
        if plot::in_area(c.x, c.z) {
            plot::push_change(*c);
        }
    }
    let _ = pos;
    Ok((child, min))
}

fn play_at_machine(host: &mut dyn ServerHost, dim: &str, pos: IVec3, on_body: OnBody, sound: &str) {
    let at = match on_body {
        Some((_, base, pose)) => pose.to_world((pos - base).as_dvec3() + 0.5),
        None => pos.as_dvec3() + 0.5,
    };
    create::play_at_pub(host, dim, sound, at, 1.0, 1.0);
}

fn reset_state(dim: &str, pos: IVec3) {
    with(|b| {
        let key = (dim.to_owned(), pos);
        b.stop.remove(&key);
        b.retry.remove(&key);
        b.facing.remove(&key);
        b.target.remove(&key);
    });
}

/// Клетка пластины следящего подшипника в сетке тела: соседняя со `start`, лицом к ней.
fn plate_of(host: &dyn Host, sub: &SubLevel, start: IVec3) -> Option<IVec3> {
    sub.visuals.iter().filter(|v| (v.local - start).abs().element_sum() == 1).find_map(|v| {
        let s = host.block_state_string(v.state)?;
        let (axis, dir) = kinetics::facing_axis(kinetics::prop(&s, "facing")?)?;
        (crate::api::bearings::is_plate(kinetics::block_of(&s)) && v.local + kinetics::unit(axis) * dir == start).then_some(v.local)
    })
}

/// Вал сквозь следящие подшипники: клетка подшипника ↔ клетка его пластины на теле.
pub(crate) fn links(host: &dyn Host, world: &LevelWorld, links: &mut HashMap<IVec3, Vec<IVec3>>) {
    for sub in world.subs.values() {
        let (Some((bp, start)), Some(base)) = (sub.bearing, sub.plot) else { continue };
        if let Some(plate) = plate_of(host, sub, start).map(|p| base + p) {
            links.entry(bp).or_default().push(plate);
            links.entry(plate).or_default().push(bp);
        }
    }
}

/// Отпустить постройку следящего подшипника: дальше она обычное тело.
fn detach(host: &mut dyn ServerHost, st: &mut State, dim: &str, level: LevelRef, child: u64, plate: Option<IVec3>) {
    let world = st.world(dim);
    let Some((bp, start)) = world.subs.get(&child).and_then(|s| s.bearing) else { return };
    untag(host, world, child, bp, start);
    world.scene.remove_hinge(hinge_key(bp));
    world.scene.ignore_cells.remove(&bp);
    if let Some(sub) = world.subs.get_mut(&child) {
        sub.bearing = None;
        sub.skip = None;
        if let (Some(base), Some(p)) = (sub.plot, plate) {
            set_block_str(host, level, base + p, "minecraft:air");
        }
    }
    world.scene.wake(child);
    reset_state(dim, bp);
}

fn untag(host: &mut dyn ServerHost, world: &mut LevelWorld, child: u64, bp: IVec3, start: IVec3) {
    let Some(sub) = world.subs.get_mut(&child) else { return };
    for d in sub.visuals.iter().filter_map(|v| v.display) {
        let _ = d.entity().remove_tag(host, &cell_tag("pbbr", bp));
        let _ = d.entity().remove_tag(host, &cell_tag("pbbs", start));
    }
    sub.bearing_tagged = false;
}

/// Блоки переехали (в тело или из него): подшипники среди них держат свои постройки с нового
/// места. Шарнир на нём поставит ближайший тик.
pub(crate) fn moved(host: &mut dyn ServerHost, dim: &str, world: &mut LevelWorld, map: &HashMap<IVec3, IVec3>) {
    let list: Vec<(u64, IVec3, IVec3, IVec3)> = world.subs.iter().filter_map(|(id, s)| s.bearing.and_then(|(bp, start)| Some((*id, bp, start, *map.get(&bp)?)))).collect();
    for (child, bp, start, to) in list {
        untag(host, world, child, bp, start);
        world.scene.remove_hinge(hinge_key(bp));
        world.scene.ignore_cells.remove(&bp);
        if let Some(sub) = world.subs.get_mut(&child) {
            sub.bearing = Some((to, start));
        }
        with(|b| {
            if let Some(t) = b.target.remove(&(dim.to_owned(), bp)) {
                b.target.insert((dim.to_owned(), to), t);
            }
        });
        reset_wait(dim, bp);
    }
}

fn reset_wait(dim: &str, pos: IVec3) {
    with(|b| {
        let key = (dim.to_owned(), pos);
        b.stop.remove(&key);
        b.retry.remove(&key);
        b.facing.remove(&key);
        b.still.remove(&key);
        b.ran.remove(&key);
    });
}

/// Поставить шарнир/ползун сразу, чтобы постройка не успела упасть.
#[allow(clippy::too_many_arguments)]
fn joint_now(st: &mut State, dim: &str, mach: Mach, pos: IVec3, f: IVec3, child: u64, start: IVec3, lim: [f64; 2], on_body: OnBody) {
    let world = st.world(dim);
    let here = match on_body {
        Some((_, base, _)) => (pos - base).as_dvec3() + 0.5,
        None => {
            if mach != Mach::Gantry {
                world.scene.ignore_cells.insert(pos);
            }
            pos.as_dvec3() + 0.5
        }
    };
    if add_joint(world, mach, hinge_key(pos), on_body.map(|p| p.0), child, here, start, f, lim) {
        with(|b| b.facing.insert((dim.to_owned(), pos), f));
    }
}

/// Собрать постройку перед подшипником `pos`.
fn assemble(host: &mut dyn ServerHost, st: &mut State, dim: &str, level: LevelRef, pos: IVec3) -> Result<(), String> {
    let (f, mach) = machine_at(&*host, level, pos).ok_or("This is not a bearing")?;
    let windmill = mach == (Mach::Bearing { windmill: true });
    if child_of(st.world(dim), pos).is_some() {
        return Err("The bearing is already assembled".into());
    }
    let on_body = on_body_of(st, dim, pos)?;
    let start = pos + f;
    let own = state_at(&*host, level, pos);
    let swivel = crate::api::bearings::swivel(kinetics::block_of(&own));
    let bare = empty_block(&block_at(&*host, level, start));
    if bare && swivel.is_none() {
        return Err("There are no blocks in front of the bearing".into());
    }
    let glue: Vec<GlueBox> = create::glue_boxes(&*host, dim);
    let mut seen = HashSet::from([pos]);
    let steady = stabil::on_bearing(f, start);
    // Следящему подшипнику хватает и одной пластины.
    let seeds: &[IVec3] = if bare { &[] } else { &[start] };
    let (mut cells, used) = if swivel.is_some() {
        // `SimAssemblyHelper.assembleFromSingleBlock`: правила физического сборщика.
        let search = contraption::Search { host: &*host, level, glue: &glue, running: &|_| false, loose: true, steady: crate::stabil::NONE };
        let (mut cells, mut used) = search.collect(seeds, &mut seen, None)?;
        crate::assembler::settle_inner(host, st, dim, level, &glue, &mut cells, &mut used);
        (cells, used)
    } else {
        collect(&*host, st, dim, level, &glue, seeds, &mut seen, &steady, None)?
    };
    if mach == Mach::Addon {
        let states: Vec<String> = cells.iter().map(|c| state_at(&*host, level, *c)).collect();
        crate::api::bearings::suits(kinetics::block_of(&own), &states).map_err(|key| exception::error(key, &[]))?;
    }
    let addon = if mach == Mach::Addon { crate::api::bearings::of(&block_at(&*host, level, pos)) } else { None };
    let need = addon.map_or(if windmill { cfg::MINIMUM_WINDMILL_SAILS.get() as usize } else { 0 }, |a| a.min_sails);
    if need > 0 {
        let sails = cells.iter().copied().filter(|c| {
            level.block_state(&*host, c.to_array()).is_some_and(|state| sail_material(&*host, level, state, *c))
        }).count();
        if sails < need {
            return Err(exception::error("not_enough_sails", &[sails.to_string(), need.to_string()]));
        }
    }
    let glue_rest: Vec<GlueBox> = glue.iter().filter(|b| !used.contains(b)).copied().collect();
    let busy = running(st, dim);
    let parts = stabil::find(&*host, level, &glue_rest, &|p| busy.contains(&p), &cells, &mut seen, &steady);
    // Пластина уезжает с постройкой из клетки самого подшипника: на миг сборки она стоит в ней.
    if let Some(def) = swivel {
        let facing = kinetics::prop(&own, "facing").unwrap_or("up");
        set_block_str(host, level, pos, &format!("{}[facing={facing}]", def.plate));
        cells.push(pos);
    }
    let made = make_body(host, st, dim, pos, &cells, on_body);
    if swivel.is_some() {
        set_block_str(host, level, pos, &if made.is_ok() { plotsrv::with_prop(&own, "assembled", "true") } else { own.clone() });
    }
    let (child, min) = made?;
    if let Some(sub) = st.world(dim).subs.get_mut(&child) {
        sub.bearing = Some((pos, start - min));
        sub.bearing_glue = used.iter().map(|b| b.shift(-min)).collect();
        if swivel.is_some() {
            sub.skip = Some(pos);
        }
    }
    for b in used {
        create::remove_glue(host, dim, b);
    }
    play_at_machine(host, dim, pos, on_body, "create:contraption_assemble");
    if swivel.is_some() {
        crate::simulated::awards::nearby(host, level, pos, "you_spin_me_right_round", 10.0);
    }
    if crate::bigprops::is_bearing(kinetics::block_of(&own)) {
        crate::simulated::awards::nearby(host, level, pos, "aeronautics:in_thrust_we_trust", 10.0);
    }
    reset_state(dim, pos);
    joint_now(st, dim, mach, pos, f, child, start - min, [0.0, 0.0], on_body);
    if on_body.is_none() {
        crate::advancements::watch_bearing(&*host, level, dim, pos, child, hinge_key(pos));
    }
    stabil::attach(host, st, dim, child, min, parts, on_body);
    Ok(())
}

/// Часы: часовая стрелка — постройка перед подшипником; минутная — постройка, начинающаяся
/// сразу за осью часовой (`ClockworkContraption`).
fn assemble_clock(host: &mut dyn ServerHost, st: &mut State, dim: &str, level: LevelRef, pos: IVec3) -> Result<(), String> {
    let (f, mach) = machine_at(&*host, level, pos).ok_or("This is not a clockwork bearing")?;
    if child_of(st.world(dim), pos).is_some() {
        return Err("The clock is already assembled".into());
    }
    let on_body = on_body_of(st, dim, pos)?;
    let start = pos + f;
    if empty_block(&block_at(&*host, level, start)) {
        return Err("There are no blocks in front of the clockwork bearing".into());
    }
    let glue: Vec<GlueBox> = create::glue_boxes(&*host, dim);
    let mut seen = HashSet::from([pos]);
    let steady_h = stabil::on_clock(f, start);
    let (hour, used_h) = collect(&*host, st, dim, level, &glue, &[start], &mut seen, &steady_h, None)?;
    // Длина оси часовой стрелки: сколько её клеток подряд от подшипника.
    let set: HashSet<IVec3> = hour.iter().copied().collect();
    let mut k = 0;
    while set.contains(&(pos + f * (k + 1))) {
        k += 1;
    }
    let mstart = pos + f * (k + 1);
    let glue_rest: Vec<GlueBox> = glue.iter().filter(|b| !used_h.contains(b)).copied().collect();
    let steady_m = stabil::on_clock(f, mstart);
    let minute = if empty_block(&block_at(&*host, level, mstart)) {
        None
    } else {
        Some(collect(&*host, st, dim, level, &glue_rest, &[mstart], &mut seen, &steady_m, None)?)
    };
    let busy = running(st, dim);
    let free_glue: Vec<GlueBox> = glue_rest.iter().filter(|b| minute.as_ref().is_none_or(|m| !m.1.contains(b))).copied().collect();
    let parts_h = stabil::find(&*host, level, &free_glue, &|p| busy.contains(&p), &hour, &mut seen, &steady_h);
    let parts_m = minute.as_ref().map(|m| stabil::find(&*host, level, &free_glue, &|p| busy.contains(&p), &m.0, &mut seen, &steady_m)).unwrap_or_default();
    let (hchild, hmin) = make_body(host, st, dim, pos, &hour, on_body)?;
    if let Some(sub) = st.world(dim).subs.get_mut(&hchild) {
        sub.bearing = Some((pos, start - hmin));
        sub.bearing_glue = used_h.iter().map(|b| b.shift(-hmin)).collect();
    }
    for b in used_h {
        create::remove_glue(host, dim, b);
    }
    reset_state(dim, pos);
    joint_now(st, dim, mach, pos, f, hchild, start - hmin, [0.0, 0.0], on_body);
    if on_body.is_none() {
        crate::advancements::watch_bearing(&*host, level, dim, pos, hchild, hinge_key(pos));
    }
    stabil::attach(host, st, dim, hchild, hmin, parts_h, on_body);
    if let Some((mcells, used_m)) = minute {
        // Минутная стрелка встаёт телом на месте: её поза снимается до сборки, пока часовая
        // ещё не сдвинулась.
        let on_body_now = match on_body {
            Some((pid, base, _)) => Some((pid, base, st.world(dim).scene.pose(pid).ok_or("The structure is gone")?)),
            None => None,
        };
        if let Ok((mchild, mmin)) = make_body(host, st, dim, pos, &mcells, on_body_now) {
            let world = st.world(dim);
            if let Some(sub) = world.subs.get_mut(&mchild) {
                sub.bearing = Some((pos, mstart - mmin));
                sub.bearing_x = IVec3::new(1, k, 0);
                sub.bearing_glue = used_m.iter().map(|b| b.shift(-mmin)).collect();
            }
            let p1 = (start - hmin + f * k).as_dvec3() + 0.5 - f.as_dvec3() * 0.5;
            let p2 = (mstart - mmin).as_dvec3() + 0.5 - f.as_dvec3() * 0.5;
            let minute_joint = joint_key(pos, 1);
            if world.scene.add_hinge(minute_joint, Some(hchild), mchild, p1, p2, f.as_dvec3())
                && on_body.is_none()
            {
                crate::advancements::watch_bearing(&*host, level, dim, pos, mchild, minute_joint);
            }
            for b in used_m {
                create::remove_glue(host, dim, b);
            }
            stabil::attach(host, st, dim, mchild, mmin, parts_m, on_body);
        }
    }
    play_at_machine(host, dim, pos, on_body, "create:contraption_assemble");
    Ok(())
}

/// Поршень и шкив: собрать то, что они двигают, в тело на ползуне. `forward` — выдвигать
/// (опускать), иначе втягивать (поднимать).
fn assemble_linear(host: &mut dyn ServerHost, st: &mut State, dim: &str, level: LevelRef, pos: IVec3, forward: bool) -> Result<(), String> {
    let (f, mach) = machine_at(&*host, level, pos).ok_or("This is not a piston")?;
    if child_of(st.world(dim), pos).is_some() {
        return Ok(());
    }
    let on_body = on_body_of(st, dim, pos)?;
    let glue: Vec<GlueBox> = create::glue_boxes(&*host, dim);
    let machine_state = state_at(&*host, level, pos);
    let mut seen: HashSet<IVec3> = HashSet::from([pos]);
    // Что встанет в клетку механизма, пока он едет (голова/шток/магнит), и клетки хода.
    let (virt, mut cells, front, ext, seeds, sticky, ropes) = match mach {
        Mach::Piston { sticky } => {
            let axis = kinetics::axis_sign(f).0;
            let pole_on_axis = |s: &str| kinetics::block_of(s) == POLE && kinetics::prop(s, "facing").and_then(kinetics::facing_axis).is_some_and(|(a, _)| a == axis);
            let fname = kinetics::prop(&machine_state, "facing").unwrap_or("up").to_owned();
            let mut cells = Vec::new();
            let mut front = 0;
            if kinetics::prop(&machine_state, "state") == Some("extended") {
                loop {
                    let c = pos + f * (front + 1);
                    let s = state_at(&*host, level, c);
                    let head = kinetics::block_of(&s) == HEAD && kinetics::prop(&s, "facing") == Some(fname.as_str());
                    if !head && !pole_on_axis(&s) {
                        break;
                    }
                    front += 1;
                    cells.push(c);
                    if head || front > cfg::MAX_PISTON_POLES.get() {
                        break;
                    }
                }
            }
            let mut back = 0;
            while front + back <= cfg::MAX_PISTON_POLES.get() && pole_on_axis(&state_at(&*host, level, pos - f * (back + 1))) {
                back += 1;
                cells.push(pos - f * back);
            }
            let ext = front + back;
            if front > cfg::MAX_PISTON_POLES.get() || ext > cfg::MAX_PISTON_POLES.get() {
                return Err(exception::error("tooManyPistonPoles", &[cfg::MAX_PISTON_POLES.get().to_string()]));
            }
            if ext == 0 {
                return Err(exception::error("noPistonPoles", &[]));
            }
            if (forward && front >= ext) || (!forward && front == 0) {
                return Ok(());
            }
            let virt = if front == 0 {
                format!("{HEAD}[facing={fname},type={}]", if sticky { "sticky" } else { "normal" })
            } else {
                format!("{POLE}[facing={fname}]")
            };
            // Толкает ряд блоков перед головой; втягивая, липкий тянет один.
            // (`PistonContraption.addToInitialFrontier`.)
            let mut seeds = Vec::new();
            if forward || sticky {
                let running: HashSet<IVec3> = st.world(dim).subs.values().filter_map(|s| s.bearing.map(|b| b.0)).collect();
                let is_running = |p: IVec3| running.contains(&p);
                let search = contraption::Search { host: &*host, level, glue: &[], running: &is_running, loose: false, steady: crate::stabil::NONE };
                for k in 0..=PUSH_RANGE {
                    if k == 1 && !forward {
                        break;
                    }
                    let c = pos + f * (front + 1 + k);
                    let s = search.state(c);
                    let carpet = kinetics::block_of(&s).ends_with("_carpet");
                    if !search.necessary(c, &s) || (contraption::brittle(&s) && !carpet) {
                        break;
                    }
                    if kinetics::block_of(&s) == HEAD && contraption::dir_of(kinetics::prop(&s, "facing").unwrap_or("")) == Some(-f) {
                        break;
                    }
                    if !search.allowed(c, &s) {
                        if !forward {
                            break;
                        }
                        return Err(exception::unmovable(c, kinetics::block_of(&s)));
                    }
                    if !forward && kinetics::block_of(&s).ends_with("_glazed_terracotta") {
                        break;
                    }
                    seeds.push(c);
                    if contraption::not_supportive(&s, f) {
                        break;
                    }
                }
            }
            (virt, cells, front, ext, seeds, sticky, 0)
        }
        Mach::Pulley => {
            let mut off = 0;
            while off < cfg::MAX_ROPE_LENGTH.get() {
                let b = block_at(&*host, level, pos - IVec3::Y * (off + 1));
                if b != ROPE && b != MAGNET {
                    break;
                }
                off += 1;
            }
            if !forward && off == 0 {
                return Ok(());
            }
            let min_y = level.dimension_shape(&*host).map_or(-64, |s| s.min_y);
            let ext = (pos.y - min_y - 1).clamp(0, cfg::MAX_ROPE_LENGTH.get());
            if forward && off >= ext {
                return Ok(());
            }
            let anchor = pos - IVec3::Y * (off + 1);
            let seeds = if empty_block(&block_at(&*host, level, anchor)) { Vec::new() } else { vec![anchor] };
            let mut cells = Vec::new();
            if off > 0 {
                // Магнит — в низу каната; канат над ним уберётся (его рисует шкив).
                let m = pos - IVec3::Y * off;
                set_block_str(host, level, m, MAGNET);
                cells.push(m);
                seen.insert(m);
                for k in 1..off {
                    let c = pos - IVec3::Y * k;
                    seen.insert(c);
                    set_block_str(host, level, c, "minecraft:air");
                }
            }
            (MAGNET.to_owned(), cells, off, ext, seeds, true, off)
        }
        _ => return Err("This is not a piston".into()),
    };
    let _ = (sticky, ropes);
    let forced = match mach {
        Mach::Piston { .. } => Some(if forward { f } else { -f }),
        _ => None,
    };
    for c in &cells {
        seen.insert(*c);
    }
    let (load, used) = collect(&*host, st, dim, level, &glue, &seeds, &mut seen, stabil::NONE, forced)?;
    // Голова/магнит, ещё сидящие в механизме, — в его клетке на время сборки.
    let virtual_cell = match mach {
        Mach::Piston { .. } => true,
        _ => front == 0,
    };
    if virtual_cell {
        set_block_str(host, level, pos, &virt);
        cells.push(pos);
    }
    cells.extend(load.iter().copied());
    let made = make_body(host, st, dim, pos, &cells, on_body);
    // Сам механизм — обратно (поршень — «едет»).
    let back = match mach {
        Mach::Piston { .. } => plotsrv::with_prop(&machine_state, "state", "moving"),
        _ => machine_state.clone(),
    };
    if virtual_cell {
        set_block_str(host, level, pos, &back);
    }
    let (child, min) = made?;
    // Опорная клетка: голова (магнит) — сейчас она в `front` клетках от механизма.
    let head_now = pos + f * front;
    let start = head_now - min;
    if let Some(sub) = st.world(dim).subs.get_mut(&child) {
        sub.bearing = Some((pos, start));
        sub.bearing_x = IVec3::new(0, ext, front);
        sub.bearing_glue = used.iter().map(|b| b.shift(-min)).collect();
        sub.skip = Some(pos);
    }
    for b in used {
        create::remove_glue(host, dim, b);
    }
    play_at_machine(host, dim, pos, on_body, "create:contraption_assemble");
    reset_state(dim, pos);
    joint_now(st, dim, mach, pos, f, child, start, [0.0, ext as f64], on_body);
    Ok(())
}

/// Колонна лифта и высота его контакта над верхом кабины (`ElevatorContraption.capture`):
/// по редстоун-контакту кабины, смотрящему вбок.
/// Лифт шкива `bp`: едет ли кабина (`!ElevatorContraption.arrived`). `None` — не лифт.
pub(crate) fn elevator_moving(dim: &str, bp: IVec3) -> Option<bool> {
    with(|b| b.elev.get(&(dim.to_owned(), bp)).map(|&(_, arrived)| !arrived))
}

fn elevator_info(host: &dyn Host, world: &LevelWorld, child: u64, dim: &str, bp: IVec3, start: IVec3) -> Option<(elevator::ColumnKey, i32)> {
    let sub = world.subs.get(&child)?;
    sub.visuals.iter().find_map(|v| {
        let s = host.block_state_string(v.state)?;
        if kinetics::block_of(&s) != elevator::CONTACT {
            return None;
        }
        let f = contraption::dir_of(kinetics::prop(&s, "facing")?)?;
        if f.y != 0 {
            return None;
        }
        let local = v.local + f;
        let w = bp + (local - start);
        Some(((dim.to_owned(), w.x, w.z, -f), local.y - (start.y - 1)))
    })
}

/// Шкив лифта: собрать кабину под ним (`ElevatorPulleyBlockEntity.assemble`,
/// `ElevatorContraption.assemble`). Канатов нет; кабина ездит к вызванному этажу и не встаёт
/// блоками сама (`MOVE_NEVER_PLACE`).
fn assemble_elevator(host: &mut dyn ServerHost, st: &mut State, dim: &str, level: LevelRef, pos: IVec3, speed: f64) -> Result<(), String> {
    if child_of(st.world(dim), pos).is_some() {
        return Ok(());
    }
    if speed == 0.0 {
        return Err("The elevator pulley is not turning".into());
    }
    let on_body = on_body_of(st, dim, pos)?;
    let min_y = level.dimension_shape(&*host).map_or(-64, |s| s.min_y);
    let mut seen: HashSet<IVec3> = HashSet::from([pos]);
    let mut i = 1;
    while i <= cfg::MAX_ROPE_LENGTH.get() {
        let c = pos - IVec3::Y * i;
        if c.y < min_y {
            return Err("There is no cabin below the elevator pulley".into());
        }
        let s = state_at(&*host, level, c);
        let replaceable = level.block_state(&*host, arr_i(c)).and_then(|b| host.block_states().replaceable(b)).unwrap_or(false);
        if !block_boxes(&*host, level, c).is_empty() && !replaceable && !s.is_empty() {
            break;
        }
        seen.insert(c);
        i += 1;
    }
    if i > cfg::MAX_ROPE_LENGTH.get() {
        return Err("There is no cabin below the elevator pulley".into());
    }
    let offset = i - 1;
    let anchor = pos - IVec3::Y * i;
    let glue: Vec<GlueBox> = create::glue_boxes(&*host, dim);
    let (cells, used) = collect(&*host, st, dim, level, &glue, &[anchor], &mut seen, stabil::NONE, None)?;
    if cells.is_empty() {
        return Err("There is no cabin below the elevator pulley".into());
    }
    let contacts: Vec<(IVec3, IVec3)> = cells
        .iter()
        .filter_map(|c| {
            let s = state_at(&*host, level, *c);
            let f = contraption::dir_of(kinetics::prop(&s, "facing")?)?;
            (kinetics::block_of(&s) == elevator::CONTACT && f.y == 0).then_some((*c, f))
        })
        .collect();
    let &[(cpos, cf)] = contacts.as_slice() else {
        return Err(if contacts.is_empty() { exception::error("no_contacts", &[]) } else { exception::error("too_many_contacts", &[]) });
    };
    let key: elevator::ColumnKey = (dim.to_owned(), (cpos + cf).x, (cpos + cf).z, -cf);
    if elevator::is_active(&key) {
        return Err(exception::error("column_conflict", &[]));
    }
    let cyo = (cpos + cf).y - anchor.y;
    let (child, min) = make_body(host, st, dim, pos, &cells, on_body)?;
    let start = (pos - IVec3::Y * offset) - min;
    let ext = (pos.y - min_y - 1).clamp(0, cfg::MAX_ROPE_LENGTH.get());
    if let Some(sub) = st.world(dim).subs.get_mut(&child) {
        sub.bearing = Some((pos, start));
        sub.bearing_x = IVec3::new(0, ext, offset);
        sub.bearing_glue = used.iter().map(|b| b.shift(-min)).collect();
    }
    for b in used {
        create::remove_glue(host, dim, b);
    }
    play_at_machine(host, dim, pos, on_body, "create:contraption_assemble");
    reset_state(dim, pos);
    with(|b| b.elev.insert((dim.to_owned(), pos), (0.0, true)));
    joint_now(st, dim, Mach::Elevator, pos, IVec3::NEG_Y, child, start, [0.0, ext as f64], on_body);
    elevator::activate(host, level, &key, pos.y + cyo - 1 - offset);
    Ok(())
}

/// Рельс под кареткой `pos`: клетка и направление рельса (`GantryCarriageBlock.canSurvive`).
fn carriage_rail(host: &dyn Host, level: LevelRef, pos: IVec3) -> Option<(IVec3, IVec3)> {
    let s = state_at(host, level, pos);
    if kinetics::block_of(&s) != CARRIAGE {
        return None;
    }
    let (fa, fd) = kinetics::prop(&s, "facing").and_then(kinetics::facing_axis)?;
    let rail = pos - kinetics::unit(fa) * fd;
    let r = state_at(host, level, rail);
    if kinetics::block_of(&r) != GANTRY_SHAFT {
        return None;
    }
    let (ra, rd) = kinetics::prop(&r, "facing").and_then(kinetics::facing_axis)?;
    (ra != fa).then(|| (rail, kinetics::unit(ra) * rd))
}

/// То же по узлам сети (для каретки в списке узлов).
fn carriage_rail_nodes(nodes: &HashMap<IVec3, Node>, pos: IVec3, n: &Node) -> Option<IVec3> {
    let Kind::Gantry { facing } = n.kind else { return None };
    let (fa, fd) = kinetics::facing_axis(kinetics::FACINGS[facing as usize])?;
    let rail = pos - kinetics::unit(fa) * fd;
    nodes.get(&rail).filter(|r| r.kind == Kind::GantryShaft && r.axis != fa).map(|_| rail)
}

/// Каретка: она и всё, что приклеено к ней и к блоку перед ней, едет по рельсу
/// (`GantryCarriageBlockEntity.tryAssemble`, `GantryContraption`). Механизм — клетка рельса
/// под кареткой; ход — до концов рельса.
fn assemble_gantry(host: &mut dyn ServerHost, st: &mut State, dim: &str, level: LevelRef, pos: IVec3, speed: f64) -> Result<(), String> {
    let (rail, rf) = carriage_rail(&*host, level, pos).ok_or("The carriage is not on a gantry shaft")?;
    if child_of(st.world(dim), rail).is_some() {
        return Ok(());
    }
    if kinetics::prop(&state_at(&*host, level, rail), "powered") == Some("true") {
        // Рельс под сигналом не двигает каретки, а крутится от них.
        return Ok(());
    }
    let v = linear_speed(Mach::Gantry, rf, speed);
    if v == 0.0 {
        return Err("The gantry shaft is not turning".into());
    }
    let rail_state = state_at(&*host, level, rail);
    let facing = kinetics::prop(&rail_state, "facing").unwrap_or("up").to_owned();
    let same = |host: &dyn Host, p: IVec3| {
        let s = state_at(host, level, p);
        kinetics::block_of(&s) == GANTRY_SHAFT && kinetics::prop(&s, "facing") == Some(facing.as_str())
    };
    let mut seen: HashSet<IVec3> = HashSet::from([rail]);
    let (mut fwd, mut back) = (0, 0);
    while fwd < cfg::MAX_ROPE_LENGTH.get() && same(&*host, rail + rf * (fwd + 1)) {
        fwd += 1;
        seen.insert(rail + rf * fwd);
    }
    while back < cfg::MAX_ROPE_LENGTH.get() && same(&*host, rail - rf * (back + 1)) {
        back += 1;
        seen.insert(rail - rf * back);
    }
    if (v > 0.0 && fwd == 0) || (v < 0.0 && back == 0) {
        return Ok(());
    }
    let on_body = on_body_of(st, dim, rail)?;
    let glue: Vec<GlueBox> = create::glue_boxes(&*host, dim);
    let carriage_state = state_at(&*host, level, pos);
    let f = kinetics::prop(&carriage_state, "facing").and_then(kinetics::facing_axis).map_or(IVec3::Y, |(a, d)| kinetics::unit(a) * d);
    let mut seeds = vec![pos];
    if !empty_block(&block_at(&*host, level, pos + f)) && !seen.contains(&(pos + f)) {
        seeds.push(pos + f);
    }
    let (cells, used) = collect(&*host, st, dim, level, &glue, &seeds, &mut seen, stabil::NONE, None)?;
    let (child, min) = make_body(host, st, dim, rail, &cells, on_body)?;
    // Опорная точка — клетка рельса под кареткой (в сетке тела, вне его блоков).
    let start = rail - min;
    if let Some(sub) = st.world(dim).subs.get_mut(&child) {
        sub.bearing = Some((rail, start));
        sub.bearing_x = IVec3::new(0, fwd, back);
        sub.bearing_glue = used.iter().map(|b| b.shift(-min)).collect();
    }
    for b in used {
        create::remove_glue(host, dim, b);
    }
    play_at_machine(host, dim, pos, on_body, "create:contraption_assemble");
    reset_state(dim, rail);
    joint_now(st, dim, Mach::Gantry, rail, rf, child, start, [-(back as f64), fwd as f64], on_body);
    Ok(())
}

/// Поставить постройку подшипника обратно блоками (в мир или на участок тела, на котором он
/// стоит). `force` — даже если место занято (подшипник сломан): что не встало, пропадает.
pub(crate) fn disassemble(host: &mut dyn ServerHost, st: &mut State, dim: &str, level: LevelRef, child: u64, force: bool) -> bool {
    let world = st.world(dim);
    let Some(sub) = world.subs.get(&child) else { return false };
    let Some((bp, _)) = sub.bearing else { return false };
    let role = sub.bearing_x.x;
    let Some(cpose) = world.scene.pose(child) else { return false };
    let key = (dim.to_owned(), bp);
    let hk = joint_key(bp, role);
    let parts = stabil::plan(world, child);
    let carrier = if plot::in_area(bp.x, bp.z) { parent_of(world, bp, child) } else { None };
    let ok = if plot::in_area(bp.x, bp.z) {
        match carrier {
            Some((pid, base)) => merge_into(host, dim, world, level, child, pid, base, force, false),
            None => false,
        }
    } else {
        // Подшипники аддонов держат физические тела: их не вставить поверх блоков.
        let addon = matches!(machine_at(&*host, level, bp), Some((_, Mach::Swivel | Mach::Addon)));
        settle_body(host, dim, world, child, if addon { Settle::forced(force) } else { Settle::Create })
    };
    if !ok {
        return false;
    }
    let world = st.world(dim);
    stabil::release(host, dim, world, level, parts, carrier);
    world.scene.remove_hinge(hk);
    if role != 0 {
        return true;
    }
    world.scene.ignore_cells.remove(&bp);
    let own = state_at(&*host, level, bp);
    if crate::api::bearings::swivel(kinetics::block_of(&own)).is_some() {
        set_block_str(host, level, bp, &plotsrv::with_prop(&own, "assembled", "false"));
    }
    with(|b| {
        b.target.remove(&key);
        b.stop.remove(&key);
        b.retry.remove(&key);
        b.facing.remove(&key);
        b.wind.remove(&key);
        b.still.remove(&key);
        b.ran.remove(&key);
        b.elev.remove(&key);
    });
    let at = if plot::in_area(bp.x, bp.z) { cpose.to_world(DVec3::ZERO) } else { bp.as_dvec3() + 0.5 };
    create::play_at_pub(host, dim, "create:contraption_disassemble", at, 1.0, 1.0);
    true
}

/// Вернуть тело `child` на участок тела `parent` (начало участка `base`) — туда, где его
/// блоки сейчас видны относительно `parent`, с поворотом до 90°. `over` — поверх чужих блоков, как
/// `SubLevelAssemblyHelper.moveBlocks`; иначе занятая клетка всё отменяет (`force` — пропускается).
#[allow(clippy::too_many_arguments)]
pub(crate) fn merge_into(host: &mut dyn ServerHost, dim: &str, world: &mut LevelWorld, level: LevelRef, child: u64, parent: u64, base: IVec3, force: bool, over: bool) -> bool {
    let (Some(cp), Some(pp)) = (world.scene.pose(child), world.scene.pose(parent)) else { return false };
    let rel = pp.rotation.inverse() * cp.rotation;
    let (q, angle) = Scene::snapped_rotation(rel);
    if !force && angle > 0.2 {
        return false;
    }
    // Поворот блоков вокруг вертикали участка (как при возврате тела в мир).
    let turns = if (q * DVec3::Y).y > 0.5 {
        let fwd = q * DVec3::Z;
        (((fwd.x.atan2(fwd.z) / std::f64::consts::FRAC_PI_2).round() as i32).rem_euclid(4)) as u8
    } else {
        0
    };
    let Some(sub) = world.subs.get(&child) else { return false };
    // Клетка тела-родителя для каждой клетки постройки: её центр в сетке родителя.
    let origin = pp.to_local(cp.origin);
    // Свободно: воздух или то, что заменяется (трава, вода, снег) — как при возврате в мир.
    let free = |host: &dyn Host, p: IVec3| level.block_state(host, arr_i(p)).is_some_and(|s| is_air(&block_id(host, s)) || host.block_states().replaceable(s).unwrap_or(false));
    let mut plan: Vec<(IVec3, BlockState, Option<mod_api::Compound>)> = Vec::new();
    let mut taken = HashSet::new();
    let mut moves: HashMap<IVec3, IVec3> = HashMap::new();
    for v in &sub.visuals {
        let cell = base + (origin + q * (v.local.as_dvec3() + 0.5) - 0.5).round().as_ivec3();
        if Some(cell) == sub.skip {
            continue;
        }
        if !over && !free(&*host, cell) || !taken.insert(cell) {
            if force || over {
                continue;
            }
            return false;
        }
        let state = plotsrv::cell_state(&*host, level, sub, v.local).filter(|s| !is_air(&block_id(&*host, *s))).unwrap_or(v.state);
        let _ = turns;
        let state = host.block_state_string(state).and_then(|s| rotate_state_q(&s, q).into_iter().find_map(|c| host.block_state_id(&c))).unwrap_or(state);
        if let Some(pb) = sub.plot {
            moves.insert(pb + v.local, cell);
        }
        plan.push((cell, state, plotsrv::kept_data(&*host, level, world, sub, v.local)));
    }
    let glue: Vec<GlueBox> = create::body_glue(&*host, dim, sub).iter().map(|b| b.map(|p| base + (origin + q * (p.as_dvec3() + 0.5) - 0.5).round().as_ivec3())).collect();
    crate::rope::moved(dim, &moves);
    moved(host, dim, world, &moves);
    remove_visuals(host, dim, world, child);
    world.scene.remove_body(child);
    for b in glue {
        create::add_glue(host, dim, b);
    }
    // Ставить от ближних к родителю клеток: так каждый новый блок касается тела (src/plotsrv.rs
    // цепляет к телу только блоки рядом с ним).
    let parent_cells: HashSet<IVec3> = world.subs.get(&parent).map(|s| s.visuals.iter().map(|v| base + v.local).collect()).unwrap_or_default();
    let mut order: Vec<(IVec3, BlockState, Option<mod_api::Compound>)> = Vec::with_capacity(plan.len());
    let mut placed: HashSet<IVec3> = parent_cells;
    while !plan.is_empty() {
        let before = plan.len();
        let mut rest = Vec::new();
        for item in plan.drain(..) {
            if physics::neighbors26().any(|d| placed.contains(&(item.0 + d))) {
                placed.insert(item.0);
                order.push(item);
            } else {
                rest.push(item);
            }
        }
        plan = rest;
        if plan.len() == before {
            order.append(&mut plan);
        }
    }
    order.sort_by_key(|(_, s, _)| contraption::brittle_state(&*host, *s));
    for (cell, state, _) in &order {
        let _ = level.set_block(host, arr_i(*cell), *state, BlockUpdateFlags::CLIENTS);
        plot::push_change(*cell);
    }
    for (cell, _, d) in order {
        if let (Some(d), Some(be)) = (d, host.block_entity(level, arr_i(cell))) {
            let _ = be.merge_data(host, d);
        }
    }
    true
}

// ───────────────────────── паруса ─────────────────────────

/// Парус: краситель — покрасить (рама становится парусом), ножницы — снять ткань
/// (`SailBlock.useItemOn`).
pub(crate) struct Sail;

#[mod_api::horizon_part]
impl mod_api::BlockPart for Sail {
    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
                // Смотрит против взгляда (`WrenchableDirectionalBlock` + `SailBlock`: ближайшее
        // направление взгляда, развёрнутое).
        let name = level.state_string(e.state)?;
        let c = e.context;
        let face = -mech::nearest_dir(mech::look_vec(c.yaw, c.pitch));
        let (axis, sign) = kinetics::axis_sign(face);
        level.block_state_id(&format!("{}[facing={}]", kinetics::block_of(&name), mech::facing_name(axis, sign))).map(Some)
    }

    fn use_item_on(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseItemOnEvent<'_>) -> Option<mod_api::InteractionResult> {
        let s = host.block_state_string(e.state)?;
        let held = e.click.stack.map(|st| st.item().id(&*host))?;
        let block = kinetics::block_of(&s);
        let new = if held == "minecraft:shears" {
            if block == "create:sail_frame" {
                return None;
            }
            "create:sail_frame".to_owned()
        } else {
            let color = held.strip_prefix("minecraft:").and_then(|h| h.strip_suffix("_dye")).filter(|c| COLORS.contains(c))?;
            format!("create:{color}_sail")
        };
        let facing = kinetics::prop(&s, "facing").unwrap_or("up");
        let dim = e.click.dimension.key().id().to_owned();
        if new == block {
            // Уже такой: перекрасить весь парус — связанные в плоскости паруса с тем же
            // направлением (`SailBlock.applyDye`, не больше 100 шагов).
            recolor_connected(host, &dim, IVec3::from_array(e.click.pos), &s, &new, held == "minecraft:shears");
            return Some(mod_api::InteractionResult::Success);
        }
        if create::set_state_pub(host, &dim, e.click.pos, &format!("{new}[facing={facing}]")) {
            let sound = if held == "minecraft:shears" { "minecraft:entity.sheep.shear" } else { "minecraft:item.dye.use" };
            create::play_at_pub(host, &dim, sound, IVec3::from_array(e.click.pos).as_dvec3() + 0.5, 1.0, 1.0);
        }
        Some(mod_api::InteractionResult::Success)
    }
}

fn recolor_connected(host: &mut dyn ServerHost, dim: &str, pos: IVec3, state: &str, new: &str, shears: bool) {
    let Some(level) = level_of(&*host, dim) else { return };
    let Some((axis, _)) = kinetics::prop(state, "facing").and_then(kinetics::facing_axis) else { return };
    let facing = kinetics::prop(state, "facing").unwrap_or("up").to_owned();
    let target = format!("{new}[facing={facing}]");
    let mut frontier = vec![pos];
    let mut visited = HashSet::from([pos]);
    let mut changes = Vec::new();
    let mut budget = 100;
    while let Some(c) = (!frontier.is_empty()).then(|| frontier.remove(0)) {
        budget -= 1;
        if budget < 0 {
            break;
        }
        for d in [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z] {
            if d[axis] != 0 || !visited.insert(c + d) {
                continue;
            }
            let Some(other) = level.block_state(&*host, arr_i(c + d)).and_then(|b| host.block_state_string(b)) else { continue };
            let ob = kinetics::block_of(&other);
            if !is_sail(ob) || (ob == "create:sail_frame" && !shears) || kinetics::prop(&other, "facing") != Some(facing.as_str()) {
                continue;
            }
            if other != target {
                changes.push(c + d);
            }
            frontier.push(c + d);
        }
    }
    for c in changes {
        create::set_state_pub(host, dim, c.to_array(), &target);
    }
}

// ───────────────────────── поломка частей ─────────────────────────

/// Игрок ломает поршень, его шток или голову, шкив, канат или магнит: ломается и связанное с
/// ним, как в Create (`MechanicalPistonBlock`, `PistonExtensionPoleBlock`,
/// `MechanicalPistonHeadBlock.playerWillDestroy`; `PulleyBlock`, `RopeBlockBase.onRemove`).
pub(crate) fn on_break(host: &mut dyn ServerHost, player: u128, pos: IVec3, state: &str) {
    let Some(p) = host.player(player) else { return };
    let Some(level) = p.level(&*host) else { return };
    let drop = !p.is_creative(&*host).unwrap_or(false);
    let block = kinetics::block_of(state).to_owned();
    let fdir = kinetics::prop(state, "facing").and_then(kinetics::facing_axis).map(|(a, d)| (a, kinetics::unit(a) * d));
    let at = |host: &dyn Host, q: IVec3| state_at(host, level, q);
    let pole_on = |s: &str, axis: usize| kinetics::block_of(s) == POLE && kinetics::prop(s, "facing").and_then(kinetics::facing_axis).is_some_and(|(a, _)| a == axis);
    let is_piston = |s: &str| matches!(kinetics::block_of(s), PISTON | STICKY_PISTON);
    let mut destroy: Vec<(IVec3, bool)> = Vec::new();
    let mut retract: Option<IVec3> = None;
    match block.as_str() {
        PISTON | STICKY_PISTON => {
            let Some((axis, f)) = fdir else { return };
            // Вперёд: штоки до головы — ломаются вместе с ней.
            let mut k = 1;
            let mut head = None;
            while k < cfg::MAX_PISTON_POLES.get() {
                let s = at(&*host, pos + f * k);
                if pole_on(&s, axis) {
                    k += 1;
                    continue;
                }
                if kinetics::block_of(&s) == HEAD && kinetics::prop(&s, "facing") == kinetics::prop(state, "facing") {
                    head = Some(k);
                }
                break;
            }
            if let Some(h) = head {
                destroy.extend((1..=h).map(|i| (pos + f * i, drop)));
            }
            // Назад: штоки втянутого поршня.
            let mut k = 1;
            while k < cfg::MAX_PISTON_POLES.get() && pole_on(&at(&*host, pos - f * k), axis) {
                destroy.push((pos - f * k, drop));
                k += 1;
            }
        }
        HEAD | POLE => {
            let Some((axis, f)) = fdir else { return };
            let a = kinetics::unit(axis);
            let (mut head, mut base) = (if block == HEAD { Some(pos) } else { None }, None);
            let dirs: Vec<IVec3> = if block == HEAD { vec![-f] } else { vec![a, -a] };
            for d in dirs {
                let mut k = 1;
                while k < cfg::MAX_PISTON_POLES.get() {
                    let q = pos + d * k;
                    let s = at(&*host, q);
                    if pole_on(&s, axis) {
                        k += 1;
                        continue;
                    }
                    let sf = kinetics::prop(&s, "facing").and_then(kinetics::facing_axis);
                    if is_piston(&s) && sf.is_some_and(|(sa, _)| sa == axis) {
                        base = Some(q);
                    }
                    if kinetics::block_of(&s) == HEAD && sf.is_some_and(|(sa, _)| sa == axis) {
                        head = Some(q);
                    }
                    break;
                }
            }
            let (Some(h), Some(b)) = (head, base) else { return };
            let (hs, bs) = (at(&*host, h), at(&*host, b));
            if kinetics::prop(&hs, "facing") != kinetics::prop(&bs, "facing") {
                return;
            }
            let d = (h - b).signum();
            let mut q = b + d;
            loop {
                if q != pos {
                    destroy.push((q, drop));
                }
                if q == h {
                    break;
                }
                q += d;
            }
            retract = Some(b);
        }
        PULLEY => {
            let mut q = pos - IVec3::Y;
            while matches!(block_at(&*host, level, q).as_str(), ROPE | MAGNET) && (pos.y - q.y) <= cfg::MAX_ROPE_LENGTH.get() {
                destroy.push((q, true));
                q -= IVec3::Y;
            }
        }
        ROPE | MAGNET => {
            for d in [IVec3::Y, IVec3::NEG_Y] {
                let mut q = pos + d;
                let mut n = 0;
                while matches!(block_at(&*host, level, q).as_str(), ROPE | MAGNET) && n <= cfg::MAX_ROPE_LENGTH.get() {
                    destroy.push((q, true));
                    q += d;
                    n += 1;
                }
            }
        }
        _ => return,
    }
    for (q, d) in destroy {
        let _ = level.destroy_block(host, q.to_array(), d, None, false);
    }
    if let Some(b) = retract {
        let s = state_at(&*host, level, b);
        if !s.is_empty() {
            set_block_str(host, level, b, &plotsrv::with_prop(&s, "state", "retracted"));
        }
    }
}

/// Голова поршня, канат и магнит: ломаются со связанными частями.
pub(crate) struct Part;

#[mod_api::horizon_part]
impl mod_api::BlockPart for Part {
    fn on_destroyed_by_player(&self, host: &mut dyn ServerHost, e: &mut mod_api::OnDestroyedByPlayerEvent<'_>) -> Option<bool> {
        if let Some(s) = host.block_state_string(e.state) {
            on_break(host, e.player, IVec3::from_array(e.pos), &s);
        }
        None
    }
}

/// Шток поршня: по грани клика, а у штока/поршня на той же оси — как у них
/// (`PistonExtensionPoleBlock`).
pub(crate) struct Pole;

#[mod_api::horizon_part]
impl mod_api::BlockPart for Pole {
    fn on_destroyed_by_player(&self, host: &mut dyn ServerHost, e: &mut mod_api::OnDestroyedByPlayerEvent<'_>) -> Option<bool> {
        if let Some(s) = host.block_state_string(e.state) {
            on_break(host, e.player, IVec3::from_array(e.pos), &s);
        }
        None
    }

    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        let c = e.context;
        let pos = IVec3::new(c.pos.x, c.pos.y, c.pos.z);
        let face = mech::face_vec(c.face);
        let mut facing = face;
        if let Some(s) = level.block_state((pos - face).to_array()).and_then(|s| level.state_string(s)) {
            let b = kinetics::block_of(&s);
            if matches!(b, POLE | PISTON | STICKY_PISTON)
                && let Some((a, sg)) = kinetics::prop(&s, "facing").and_then(kinetics::facing_axis)
                && a == kinetics::axis_sign(face).0
            {
                facing = kinetics::unit(a) * sg;
            }
        }
        let (a, sg) = kinetics::axis_sign(facing);
        level.block_state_id(&format!("{POLE}[facing={}]", mech::facing_name(a, sg))).map(Some)
    }
}

pub(crate) fn register(r: &mut dyn Registrar) {
    let pole = r.block_key(POLE);
    r.block_part(pole, Pole);
    for b in [HEAD, ROPE, MAGNET] {
        let key = r.block_key(b);
        r.block_part(key, Part);
    }
    let mut names = vec!["create:sail_frame".to_owned()];
    names.extend(COLORS.iter().map(|c| format!("create:{c}_sail")));
    for n in names {
        let key = r.block_key(&n);
        r.block_part(key, Sail);
    }
}

/// Упрётся ли постройка `child`, двигаясь в мировом направлении `dir` на `step` за тик, в
/// блоки мира (`ContraptionCollider.isCollidingWithWorld`): только передние клетки со своей
/// коробкой (`TranslatingContraption.createColliders`); бур, пила, плуг, каток и комбайн не
/// упираются в то, что сломают; заменяемое (трава, вода) не мешает.
fn linear_blocked(host: &dyn ServerHost, world: &LevelWorld, level: LevelRef, child: u64, dir: DVec3, step: f64, skip: IVec3) -> bool {
    let (Some(sub), Some(pose)) = (world.subs.get(&child), world.scene.pose(child)) else { return false };
    let ld = pose.rotation.inverse() * dir;
    let ld = IVec3::new(ld.x.round() as i32, ld.y.round() as i32, ld.z.round() as i32);
    let solid = |local: IVec3| {
        sub.plot.is_none_or(|base| crate::mech::cell_boxes(host, level, base + local).is_none_or(|b| !b.is_empty()))
    };
    let own: HashSet<IVec3> = sub.visuals.iter().map(|v| v.local).collect();
    for v in &sub.visuals {
        let next = v.local + ld;
        if own.contains(&next) && solid(next) || !solid(v.local) {
            continue;
        }
        let probe = pose.to_world(v.local.as_dvec3() + 0.5) + dir * (0.5 + step + 0.02);
        let cell = probe.floor().as_ivec3();
        if cell == skip {
            continue;
        }
        let Some(bs) = level.block_state(host, cell.to_array()) else { continue };
        let s = host.block_state_string(bs).unwrap_or_default();
        if crate::machines::replaceable(&s) || crate::mech::cell_boxes(host, level, cell).is_none_or(|b| b.is_empty()) {
            continue;
        }
        if kinetics::block_of(&s) == "minecraft:cocoa" || ld == IVec3::Y && kinetics::block_of(&s) == MAGNET {
            continue;
        }
        let mine = host.block_state_string(v.state).unwrap_or_default();
        if crate::actors::clears(host, level, cell, kinetics::block_of(&mine), bs, &s) {
            continue;
        }
        return true;
    }
    false
}

#[cfg(test)]
#[test]
fn a_bearing_is_back_at_its_start_within_22_5_degrees() {
    for (degrees, near) in [(0.0, true), (22.0, true), (-22.0, true), (23.0, false), (45.0, false), (338.0, true), (337.0, false)] {
        assert_eq!(near_start(f64::to_radians(degrees)), near, "{degrees}");
    }
}

#[cfg(test)]
#[test]
fn pulley_milestone_is_actual_downward_crossing_of_same_body() {
    assert!(pulley_crossed(Some((3, 199.99)), 3, 200.0));
    assert!(!pulley_crossed(None, 3, 200.0));
    assert!(!pulley_crossed(Some((3, 200.0)), 3, 200.1));
    assert!(!pulley_crossed(Some((3, 200.01)), 3, 199.99));
    assert!(!pulley_crossed(Some((2, 199.99)), 3, 200.0));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A rudder turned out and back many times against the wind ends where it began.
    #[test]
    fn a_pushed_bearing_does_not_drift() {
        let (mut aim, mut angle) = (0.0f64, 0.0f64);
        let step = 9f64.to_radians() / 0.05;
        for _ in 0..50 {
            for turn in [step, step, step, 0.0, 0.0, -step, -step, -step, 0.0] {
                let (to, speed) = follow(aim, angle, turn);
                aim = to;
                // The wind takes a tenth of every move and pushes a little on top.
                angle += speed * 0.05 * 0.9 - 0.002;
            }
        }
        assert!(aim.abs() < 1e-9 && angle.abs() < 0.03, "{aim} {angle}");
        // Even a large external push must never overwrite the bearing's shaft-driven aim.
        assert_eq!(follow(0.0, 2.0, 0.0), (0.0, -40.0));
    }
}
