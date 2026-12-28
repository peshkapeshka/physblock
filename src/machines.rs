//! Машины Create: ручка, цепной привод (и регулируемый), водяные колёса (малое и большое)
//! и механический пресс с рецептами прессования.
//!
//! Поведение перенесено с исходного кода Create (github.com/Creators-of-Create/Create,
//! лицензия MIT, Copyright (c) The Create Team / The Creators of Create; текст — в
//! THIRD_PARTY_NOTICES.md):
//!  * `HandCrankBlock`, `HandCrankBlockEntity` — установка, вращение, голод, звук;
//!  * `ChainDriveBlock`, `ChainGearshiftBlock`, `ChainGearshiftBlockEntity` — связь цепью,
//!    части цепочки, множитель от сигнала редстоуна;
//!  * `WaterWheelBlock(Entity)`, `LargeWaterWheelBlock(Entity)`, `WaterWheelStructuralBlock` —
//!    поток жидкости вокруг колеса, скорость, каркас большого колеса;
//!  * `MechanicalPressBlock(Entity)`, `PressingBehaviour`, `BeltPressingCallbacks`,
//!    `MechanicalPressRenderer` — цикл пресса, прессование в мире и на ремне, ход головы;
//!  * CreatePressingRecipeGen, рецепты `data/create/recipe/pressing/*.json` (таблица ниже).
//!
//! Модели, текстуры и звуки Create не копируются: они берутся из jar-файла Create.

use super::*;
use beltinv::{Held, Item, Processor};
use kinetics::{Kind, Node};
use mod_api::{ItemStack, PayloadCodec};

// ───────────────────────── рецепты прессования ─────────────────────────

/// Sequenced stages take priority; the rest are the original datapack
/// recipes, shared by the world, the belt and the depot. No fallback that
/// can ignore a recipe's condition or resurrect a datapack-removed recipe.
fn pressed(host: &dyn ServerHost, stack: &ItemStack) -> Option<ItemStack> {
    crate::materials::assembly::press(host, stack)
        .or_else(|| crate::processing::pressed(host, stack))
}

/// `canProcessInBulk`: удар прессует всю стопку (`RecipeApplier.applyRecipeOn` — каждый предмет
/// отдельно); `first` — уже полученный результат первого.
fn bulk_results(host: &dyn ServerHost, stack: &ItemStack, first: ItemStack) -> Vec<ItemStack> {
    let mut out = vec![first];
    for _ in 1..stack.count() {
        let Some(next) = pressed(host, stack) else { break };
        let max = host.max_stack_size(next.item()).unwrap_or(64);
        let same = mod_api::ItemResource::of(&next);
        match out.iter_mut().find(|s| mod_api::ItemResource::of(s) == same && s.count() + next.count() <= max) {
            Some(s) => {
                let n = s.count() + next.count();
                let _ = s.set_count(n);
            }
            None => out.push(next),
        }
    }
    out
}

/// Eligibility never advances an assembly or rolls its output pool. Exactly
/// like `SequencedAssemblyRecipe.getRecipe`, only a strike pays for a result.
fn can_press(host: &dyn ServerHost, stack: &ItemStack) -> bool {
    crate::materials::assembly::can_press(host, stack)
        || crate::processing::can_press(host, stack)
}

// ───────────────────────── пресс: цикл ─────────────────────────

/// Полный цикл пресса в тиках (`PressingBehaviour.CYCLE`).
pub const CYCLE: i32 = 240;
const HALF: i32 = CYCLE / 2;

/// Состояние пресса (`PressingBehaviour`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Press {
    pub running: bool,
    /// Прессует на ремне (иначе — предмет на земле под собой).
    pub belt: bool,
    /// Прессует в чаше (`Mode.BASIN`).
    pub basin: bool,
    pub ticks: i32,
    pub prev: i32,
    /// До следующего поиска предметов под прессом.
    pub scan: i32,
}

/// Прибавка тиков цикла за тик при скорости `speed` (`getRunningTickSpeed`).
pub fn run_speed(speed: f64) -> i32 {
    if speed == 0.0 {
        return 0;
    }
    let t = (speed.abs() / 512.0).clamp(0.0, 1.0);
    (1.0 + (60.0 - 1.0) * t) as i32
}

/// Ход головы пресса через `ticks` тиков после начала — для сцен Ponder.
pub(crate) fn press_offset(ticks: u32, partial: f32, speed: f64, basin: bool) -> f32 {
    let mut p = Press::default();
    if basin { p.start_basin() } else { p.start(true) }
    for _ in 0..=ticks {
        // `PressingBehaviour.tick`: за концом цикла голова наверху.
        if p.ticks > CYCLE || speed == 0.0 {
            return 0.0;
        }
        p.advance(speed);
    }
    p.head_offset(partial)
}

impl Press {
    fn start(&mut self, belt: bool) {
        *self = Press { running: true, belt, basin: false, ticks: 0, prev: 0, scan: self.scan };
    }

    fn start_basin(&mut self) {
        *self = Press { running: true, belt: false, basin: true, ticks: 0, prev: 0, scan: self.scan };
    }

    /// Шаг цикла; середина (удар) не проскакивается.
    fn advance(&mut self, speed: f64) {
        self.prev = self.ticks;
        self.ticks += run_speed(speed);
        if self.prev < HALF && self.ticks >= HALF {
            self.ticks = HALF;
        }
    }

    /// Насколько опущена голова (в блоках) (`getRenderedHeadOffset` × `Mode.headOffset`).
    pub fn head_offset(&self, partial: f32) -> f32 {
        if !self.running {
            return 0.0;
        }
        let t = self.prev as f32 + (self.ticks - self.prev) as f32 * partial;
        let off = if self.ticks < CYCLE * 2 / 3 {
            (t / CYCLE as f32 * 2.0).powi(3).clamp(0.0, 1.0)
        } else {
            ((CYCLE as f32 - t) / CYCLE as f32 * 3.0).clamp(0.0, 1.0)
        };
        off * if self.basin {
            22.0 / 16.0
        } else if self.belt {
            19.0 / 16.0
        } else {
            1.0
        }
    }
}

// ───────────────────────── сервер ─────────────────────────

#[derive(Default)]
struct Server {
    /// (измерение, клетка) → ручка: (сколько ещё тиков крутится, назад).
    cranks: HashMap<(String, IVec3), (i32, bool)>,
    /// Колёса: (счёт потока, тик подсчёта, каркас большого был целым).
    wheels: HashMap<(String, IVec3), (i32, u64, bool)>,
    presses: HashMap<(String, IVec3), Press>,
    dirty: HashSet<String>,
}

static SERVER: Mutex<Option<Server>> = Mutex::new(None);

fn with_server<R>(f: impl FnOnce(&mut Server) -> R) -> R {
    let mut g = SERVER.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Server::default))
}

pub(crate) fn clear_server() {
    *SERVER.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// Клетки участков, стоящие на телах: клетка участка → (тело, клетка тела, поза тела).
pub(crate) type Bodies = HashMap<IVec3, (u64, IVec3, crate::physics::BodyPose)>;

/// Точка `off` клетки `p` в мире (на теле — по его позе).
fn wpoint(bodies: &Bodies, p: IVec3, off: DVec3) -> DVec3 {
    match bodies.get(&p) {
        Some((_, local, pose)) => pose.to_world(local.as_dvec3() + off),
        None => p.as_dvec3() + off,
    }
}

/// Мировая точка `w` относительно угла клетки `p` в её сетке (на теле — в сетке тела).
fn rel(bodies: &Bodies, p: IVec3, w: DVec3) -> DVec3 {
    match bodies.get(&p) {
        Some((_, local, pose)) => pose.to_local(w) - local.as_dvec3(),
        None => w - p.as_dvec3(),
    }
}

/// Существа у клетки `p`, чья точка в её сетке попала в `lo..hi`.
fn entities_near(host: &dyn ServerHost, level: LevelRef, bodies: &Bodies, p: IVec3, lo: DVec3, hi: DVec3) -> Vec<(EntityRef, DVec3)> {
    let c = wpoint(bodies, p, (lo + hi) * 0.5);
    let r = (hi - lo).length() * 0.5 + 0.1;
    let Some(found) = level.entities_in(host, arr(c - r), arr(c + r)) else { return Vec::new() };
    found
        .into_iter()
        .filter_map(|ent| {
            let pos = ent.position(host)?;
            let q = rel(bodies, p, DVec3::new(pos[0], pos[1], pos[2]));
            (q.cmpge(lo).all() && q.cmplt(hi).all()).then_some((ent, q))
        })
        .collect()
}

/// Лежит ли предмет (на земле или на теле — почти без скорости по вертикали).
fn resting(host: &dyn ServerHost, ent: EntityRef, on_body: bool) -> bool {
    ent.on_ground(host).unwrap_or(false) || (on_body && ent.velocity(host).is_some_and(|v| v[1].abs() < 0.08))
}

fn state_at(host: &dyn Host, level: LevelRef, p: IVec3) -> Option<String> {
    host.block_state_string(level.block_state(host, p.to_array())?)
}

fn play(host: &mut dyn ServerHost, level: LevelRef, sound: &str, at: DVec3, volume: f32, pitch: f32) {
    crate::sounds::play(host, level, sound, arr(at), mod_api::SoundSource::Blocks, volume, pitch);
}

/// Можно ли поставить на это место каркас (`BlockState.canBeReplaced`).
pub fn replaceable(state: &str) -> bool {
    matches!(
        kinetics::block_of(state),
        "minecraft:air"
            | "create:crushing_wheel_controller"
            | "minecraft:cave_air"
            | "minecraft:void_air"
            | "minecraft:water"
            | "minecraft:lava"
            | "minecraft:bubble_column"
            | "minecraft:short_grass"
            | "minecraft:tall_grass"
            | "minecraft:fern"
            | "minecraft:large_fern"
            | "minecraft:dead_bush"
            | "minecraft:vine"
            | "minecraft:glow_lichen"
            | "minecraft:seagrass"
            | "minecraft:tall_seagrass"
            | "minecraft:fire"
            | "minecraft:soul_fire"
            | "minecraft:light"
            | "minecraft:structure_void"
            | "minecraft:crimson_roots"
            | "minecraft:warped_roots"
            | "minecraft:nether_sprouts"
            | "minecraft:hanging_roots"
    ) || (kinetics::block_of(state) == "minecraft:snow" && kinetics::prop(state, "layers") == Some("1"))
}

// ───────────────────────── ручка ─────────────────────────

/// Скорость ручки (`HandCrankBlock.getRotationSpeed`).
pub const CRANK_SPEED: i32 = 32;

/// Скорость, которую даёт ручка, смотрящая по (`axis`, `dir`) (`getGeneratedSpeed`).
pub fn crank_rpm(in_use: i32, back: bool, dir: i32) -> i32 {
    if in_use == 0 {
        return 0;
    }
    (if back { -1 } else { 1 }) * CRANK_SPEED * dir
}

/// Сколько ещё тиков крутится ручка в `pos` (`inUse`).
pub(crate) fn crank_left(dim: &str, pos: IVec3) -> i32 {
    with_server(|s| s.cranks.get(&(dim.to_owned(), pos)).map(|e| e.0.max(0)).unwrap_or(0))
}

/// Запустить ручку на `ticks` тиков (`ValveHandleBlockEntity.activate`).
pub(crate) fn crank_set(dim: &str, pos: IVec3, ticks: i32, back: bool) {
    with_server(|s| {
        s.cranks.insert((dim.to_owned(), pos), (ticks, back));
    });
}

/// Игрок крутит ручку (`HandCrankBlock.useItemOn`, `HandCrankBlockEntity.turn`).
pub(crate) fn crank_turn(host: &mut dyn ServerHost, dim: &str, pos: IVec3, back: bool, player: u128) {
    with_server(|s| {
        s.cranks.insert((dim.to_owned(), pos), (10, back));
    });
    if let Some(p) = host.player(player) {
        if p.is_spectator(&*host).unwrap_or(false) {
            return;
        }
        let _ = p.add_exhaustion(host, CRANK_SPEED as f32 * cfg::CRANK_HUNGER_MULTIPLIER.get());
        if p.food(&*host).is_some_and(|f| f.level == 0) {
            crate::advancements::award(host, p, crate::advancements::Builtin::HandCrank);
        }
    }
}

// ───────────────────────── водяные колёса ─────────────────────────

/// Клетки, где колесо ищет поток (`SMALL_OFFSETS`, `LARGE_OFFSETS`).
pub fn wheel_offsets(axis: usize, large: bool) -> Vec<IVec3> {
    let dirs: Vec<IVec3> = (0..3).filter(|&a| a != axis).flat_map(|a| [kinetics::unit(a), -kinetics::unit(a)]).collect();
    if !large {
        return dirs;
    }
    let mut out = Vec::new();
    for &d in &dirs {
        let c = d * 2;
        out.push(c);
        for &d2 in &dirs {
            if kinetics::axis_sign(d2).0 != kinetics::axis_sign(d).0 {
                out.push(c + d2);
            }
        }
    }
    out
}

/// Поворот на 90° против часовой стрелки вокруг +оси (`VecHelper.rotate(v, 90, axis)`).
pub fn rot90(v: DVec3, axis: usize) -> DVec3 {
    match axis {
        0 => DVec3::new(v.x, -v.z, v.y),
        1 => DVec3::new(v.z, v.y, -v.x),
        _ => DVec3::new(-v.y, v.x, v.z),
    }
}

/// Счёт потока колеса (`determineAndApplyFlowScore`): `flow` — поток в клетке смещения.
pub fn flow_score(axis: usize, large: bool, flow: impl Fn(IVec3) -> DVec3) -> i32 {
    let mut plane = DVec3::ONE;
    plane[axis] = 0.0;
    let mut score = 0;
    for off in wheel_offsets(axis, large) {
        let f = flow(off) * plane;
        if f.length_squared() == 0.0 {
            continue;
        }
        let f = f.normalize();
        let positive = rot90(off.as_dvec3().normalize(), axis);
        let dot = f.dot(positive);
        if dot.abs() > 0.5 {
            score += dot.signum() as i32;
        }
    }
    score
}

/// Скорость колеса при счёте `score` (`getGeneratedSpeed`).
pub fn wheel_rpm(score: i32, large: bool) -> i32 {
    score.clamp(-1, 1) * 8 / if large { 2 } else { 1 }
}

fn world_flow(host: &dyn ServerHost, level: LevelRef, p: IVec3) -> DVec3 {
    if let Some(s) = state_at(host, level, p) {
        if kinetics::block_of(&s) == "minecraft:bubble_column" {
            return DVec3::new(0.0, if kinetics::prop(&s, "drag") == Some("true") { -1.0 } else { 1.0 }, 0.0);
        }
    }
    let flow = level.fluid_flow(host, p.to_array()).map_or(DVec3::ZERO, |v| DVec3::new(v.x, v.y, v.z));
    let back = level.fluid_state(host, p.to_array()).is_some_and(|f| crate::api::fluids::backwards(&f.fluid.id(host)));
    if back { -flow } else { flow }
}

/// Каркас большого колеса: клетка и нужное состояние (`LargeWaterWheelBlock.tick`).
pub fn wheel_structure(pos: IVec3, axis: usize) -> Vec<(IVec3, String)> {
    let a = kinetics::unit(axis);
    let mut out = Vec::new();
    for side in wheel_offsets(axis, false) {
        let cw = side.cross(a);
        out.push((pos + side, structural(-side)));
        out.push((pos + side + cw, structural(-cw)));
    }
    out
}

fn structural(facing: IVec3) -> String {
    let (axis, sign) = kinetics::axis_sign(facing);
    format!("create:water_wheel_structure[facing={}]", mech::facing_name(axis, sign))
}

/// Держится ли каркас (`WaterWheelStructuralBlock.stillValid`): по `facing` — большое колесо
/// поперёк или (не вплотную) другой держащийся каркас.
pub fn structural_valid(state_at: &impl Fn(IVec3) -> Option<String>, pos: IVec3, state: &str, adjacent: bool) -> bool {
    if kinetics::block_of(state) != "create:water_wheel_structure" {
        return false;
    }
    let Some(facing) = kinetics::prop(state, "facing").and_then(facing_vec) else { return false };
    let target = pos + facing;
    let Some(ts) = state_at(target) else { return false };
    if !adjacent && structural_valid(state_at, target, &ts, true) {
        return true;
    }
    kinetics::block_of(&ts) == "create:large_water_wheel"
        && kinetics::prop(&ts, "axis").and_then(|a| ["x", "y", "z"].iter().position(|x| *x == a)) != Some(kinetics::axis_sign(facing).0)
}

pub fn facing_vec(name: &str) -> Option<IVec3> {
    Some(match name {
        "east" => IVec3::X,
        "west" => IVec3::NEG_X,
        "up" => IVec3::Y,
        "down" => IVec3::NEG_Y,
        "south" => IVec3::Z,
        "north" => IVec3::NEG_Z,
        _ => return None,
    })
}

// ───────────────────────── до расчёта сетей ─────────────────────────

/// Перед расчётом сетей: скорости ручек и колёс, сигнал регулируемых приводов, каркасы
/// больших колёс.
pub(crate) fn prepare(host: &mut dyn ServerHost, dim: &str, level: LevelRef, nodes: &mut HashMap<IVec3, Node>, bodies: &Bodies, tick: u64) {
    let mut sounds: Vec<(IVec3, i32)> = Vec::new();
    let mut destroy: Vec<(IVec3, bool)> = Vec::new();
    let mut set: Vec<(IVec3, String)> = Vec::new();
    let positions: Vec<IVec3> = nodes.keys().copied().collect();
    // Рельсы портального крана: линия (одно направление) под сигналом, если сигнал есть хоть
    // у одного её куска (`GantryShaftBlock.shouldBePowered`).
    let mut rail_done: HashSet<IVec3> = HashSet::new();
    for &p in &positions {
        let Some(n) = nodes.get(&p).copied() else { continue };
        if n.kind != Kind::GantryShaft || rail_done.contains(&p) {
            continue;
        }
        let Some(state) = state_at(&*host, level, p) else { continue };
        let facing = kinetics::prop(&state, "facing").unwrap_or("up").to_owned();
        let a = kinetics::unit(n.axis);
        let mut line = vec![p];
        for d in [a, -a] {
            let mut q = p + d;
            while line.len() < 512 {
                match nodes.get(&q) {
                    Some(m) if m.kind == Kind::GantryShaft && state_at(&*host, level, q).is_some_and(|t| kinetics::prop(&t, "facing") == Some(facing.as_str())) => {
                        line.push(q);
                        q += d;
                    }
                    _ => break,
                }
            }
        }
        let powered = line.iter().any(|q| level.has_neighbor_signal(&*host, q.to_array()));
        for q in line {
            rail_done.insert(q);
            if let Some(m) = nodes.get_mut(&q) {
                if m.reversed != powered
                    && let Some(st) = state_at(&*host, level, q)
                {
                    set.push((q, plotsrv::with_prop(&st, "powered", if powered { "true" } else { "false" })));
                }
                m.reversed = powered;
            }
        }
    }
    for p in positions {
        // Участок без тела (ещё собирается) — не трогать.
        if plot::in_area(p.x, p.z) && !bodies.contains_key(&p) {
            continue;
        }
        let n = nodes[&p];
        match n.kind {
            Kind::Crank => {
                let key = (dim.to_owned(), p);
                let rpm = with_server(|s| {
                    let Some(e) = s.cranks.get_mut(&key) else { return 0 };
                    let rpm = crank_rpm(e.0, e.1, n.dir);
                    if e.0 > 0 && tick % 10 == 0 && !crate::valve::is_handle_at(dim, p) {
                        sounds.push((p, e.0));
                    }
                    e.0 -= 1;
                    if e.0 < 0 {
                        s.cranks.remove(&key);
                    }
                    rpm
                });
                nodes.get_mut(&p).unwrap().rpm = rpm;
            }
            Kind::WaterWheel { large } => {
                let key = (dim.to_owned(), p);
                if large {
                    let Some(state) = state_at(&*host, level, p) else { continue };
                    // Каркас.
                    let was = with_server(|s| s.wheels.get(&key).is_some_and(|w| w.2));
                    let (mut blocked, mut missing) = (false, Vec::new());
                    for (c, need) in wheel_structure(p, n.axis) {
                        let have = state_at(&*host, level, c).unwrap_or_default();
                        if have == need {
                            continue;
                        }
                        if replaceable(&have) {
                            missing.push((c, need));
                        } else {
                            blocked = true;
                        }
                    }
                    if blocked || (was && !missing.is_empty()) {
                        // Занято — колесо ломается без выпадения; сломан каркас — с ним.
                        destroy.push((p, !blocked));
                        with_server(|s| s.wheels.remove(&key));
                        nodes.remove(&p);
                        continue;
                    }
                    set.extend(missing);
                    // Продолжение (`extension`): позади по оси — тоже большое колесо.
                    let behind = state_at(&*host, level, p - kinetics::unit(n.axis)).is_some_and(|s| kinetics::block_of(&s) == "create:large_water_wheel");
                    let ext = if behind { "true" } else { "false" };
                    if kinetics::prop(&state, "extension") != Some(ext) {
                        set.push((p, plotsrv::with_prop(&state, "extension", ext)));
                    }
                }
                let cached = with_server(|s| s.wheels.get(&key).copied());
                let score = match cached {
                    Some((score, at, _)) if tick.saturating_sub(at) < 20 => score,
                    _ => {
                        let h: &dyn ServerHost = &*host;
                        let score = flow_score(n.axis, large, |off| {
                            // На теле: вода на самом теле (участок) и вода мира под ним, в сетке тела.
                            let own = world_flow(h, level, p + off);
                            match bodies.get(&p) {
                                Some((_, _, pose)) if own == DVec3::ZERO => {
                                    let w = wpoint(bodies, p, off.as_dvec3() + 0.5).floor().as_ivec3();
                                    pose.rotation.inverse() * world_flow(h, level, w)
                                }
                                _ => own,
                            }
                        });
                        with_server(|s| {
                            s.wheels.insert(key, (score, tick, large));
                        });
                        if score != 0 && !bodies.contains_key(&p) && !plot::in_area(p.x, p.z)
                            && let Some(data) = host.block_entity(level, p.to_array()).and_then(|be| be.data(&*host))
                        {
                            // A lava sample anywhere in the original offset set
                            // selects the lava award, even if water adds torque.
                            let lava = wheel_offsets(n.axis, large).into_iter().any(|off| {
                                level.fluid_state(&*host, (p + off).to_array()).is_some_and(|fluid| {
                                    host.fluid_is_same(&fluid.fluid.id(&*host), "minecraft:lava")
                                })
                            });
                            let event = if lava { crate::advancements::Builtin::LavaWheel } else { crate::advancements::Builtin::WaterWheel };
                            crate::advancements::owned_event(&*host, level, &data, event);
                        }
                        score
                    }
                };
                nodes.get_mut(&p).unwrap().rpm = wheel_rpm(score, large);
            }
            Kind::Gantry { facing } if !bodies.contains_key(&p) => {
                // GantryCarriageBlock.canSurvive: без рельса сзади (поперёк) — ломается.
                let Some((fa, fd)) = kinetics::facing_axis(kinetics::FACINGS[facing as usize]) else { continue };
                let rail = state_at(&*host, level, p - kinetics::unit(fa) * fd).unwrap_or_default();
                let ok = kinetics::block_of(&rail) == "create:gantry_shaft"
                    && kinetics::prop(&rail, "facing").and_then(kinetics::facing_axis).is_some_and(|(ra, _)| ra != fa);
                // На участке тела каретка, которая едет по рельсу мира, рельса за собой не
                // имеет: блоки постройки в Create `canSurvive` не проверяют.
                if !ok && !rail.is_empty() {
                    destroy.push((p, true));
                    nodes.remove(&p);
                    continue;
                }
            }
            Kind::Split(kinetics::Split::Gearshift | kinetics::Split::Clutch) => {
                // GearshiftBlock/ClutchBlock.neighborChanged: `powered` по сигналу.
                let powered = level.has_neighbor_signal(&*host, p.to_array());
                if powered != n.reversed
                    && let Some(state) = state_at(&*host, level, p)
                {
                    set.push((p, plotsrv::with_prop(&state, "powered", if powered { "true" } else { "false" })));
                    nodes.get_mut(&p).unwrap().reversed = powered;
                }
            }
            Kind::Chain { gearshift: true, .. } => {
                let signal = level.best_neighbor_signal(&*host, p.to_array()).unwrap_or(0);
                nodes.get_mut(&p).unwrap().rpm = signal;
                let powered = level.has_neighbor_signal(&*host, p.to_array());
                if let Some(state) = state_at(&*host, level, p) {
                    let want = if powered { "true" } else { "false" };
                    if kinetics::prop(&state, "powered") != Some(want) {
                        set.push((p, plotsrv::with_prop(&state, "powered", want)));
                    }
                }
            }
            _ => {}
        }
    }
    if tick % 200 == 0 {
        with_server(|s| {
            s.wheels.retain(|(d, p), _| d != dim || nodes.contains_key(p));
            s.presses.retain(|(d, p), _| d != dim || nodes.contains_key(p));
        });
    }
    for (p, drop) in destroy {
        let _ = level.destroy_block(host, p.to_array(), drop, None, false);
    }
    for (p, state) in set {
        create::set_state_pub(host, dim, p.to_array(), &state);
    }
    for (p, in_use) in sounds {
        let (volume, pitch) = (in_use as f32 / 2.5, 0.65 + (10 - in_use) as f32 / 10.0);
        play(host, level, "create:cranking", wpoint(bodies, p, DVec3::splat(0.5)), volume, pitch);
    }
}

// ───────────────────────── пресс: сервер ─────────────────────────

fn is_belt(host: &dyn Host, level: LevelRef, p: IVec3) -> bool {
    state_at(host, level, p).is_some_and(|s| kinetics::block_of(&s) == "create:belt")
}

/// Тик прессов измерения (после расчёта сетей).
pub(crate) fn server_tick(host: &mut dyn ServerHost, dim: &str, level: LevelRef, nodes: &HashMap<IVec3, Node>, speeds: &HashMap<IVec3, f64>, bodies: &Bodies, tick: u64) {
    turntables(host, level, nodes, speeds, bodies);
    fx::flush_hits(host, dim, level, |p, off| wpoint(bodies, p, off));
    for (p, n) in nodes {
        if n.kind != Kind::Press || (plot::in_area(p.x, p.z) && !bodies.contains_key(p)) {
            continue;
        }
        let speed = speeds.get(p).copied().unwrap_or(0.0);
        let key = (dim.to_owned(), *p);
        let mut pr = with_server(|s| s.presses.get(&key).copied().unwrap_or_default());
        let before = pr;
        if !pr.running {
            if speed != 0.0 {
                pr.scan -= 1;
                if pr.scan <= 0 {
                    pr.scan = 10;
                    let below = *p - IVec3::Y * 2;
                    if crate::processing::is_basin(&*host, level, below) {
                        // Над чашей — только её рецепты (`updateBasin`), предметов на земле не ищет.
                        if crate::processing::compact_find(host, dim, level, below) {
                            pr.start_basin();
                        }
                    } else if !is_belt(&*host, level, below) && find_item(&*host, level, bodies, *p).is_some() {
                        pr.start(false);
                    }
                }
            }
        } else {
            if pr.ticks == HALF && speed != 0.0 {
                let below = *p - IVec3::Y * 2;
                if pr.basin {
                    // `applyOnBasin`: рецепт и крошки от каждой стопки входа.
                    if let Some(inputs) = crate::processing::compact_apply(host, dim, level, below) {
                        crate::advancements::machine_event(&*host, level, p.to_array(), crate::advancements::Builtin::Compacting);
                        let at = wpoint(bodies, *p, DVec3::new(0.5, -1.5, 0.5));
                        for s in inputs {
                            fx::pressing(host, level, at, &s, 20, 0.175, 0.25);
                        }
                    }
                } else if !pr.belt {
                    press_in_world(host, level, bodies, *p);
                }
                let at = wpoint(bodies, *p, DVec3::splat(0.5));
                if is_belt(&*host, level, *p - IVec3::Y * 2) || state_at(&*host, level, *p - IVec3::Y * 2).is_some_and(|s| kinetics::block_of(&s) == crate::logistics::DEPOT) {
                    play(host, level, "create:mechanical_press_activation_belt", at, 1.0, 1.0);
                } else {
                    play(host, level, "create:mechanical_press_activation", at, 0.5, 0.75 + speed.abs() as f32 / 1024.0);
                }
            }
            if pr.ticks > CYCLE {
                pr.running = false;
                // `onPressingCompleted`: ещё хватает — сразу снова.
                let below = *p - IVec3::Y * 2;
                if pr.basin && speed != 0.0 && crate::processing::compact_find(host, dim, level, below) {
                    pr.start_basin();
                    with_server(|s| s.dirty.insert(dim.to_owned()));
                }
            } else {
                pr.advance(speed);
            }
        }
        let changed = before.running != pr.running || (before.ticks <= HALF && pr.ticks > HALF) || (pr.running && before.ticks == 0 && !before.running);
        with_server(|s| {
            s.presses.insert(key, pr);
            if changed {
                s.dirty.insert(dim.to_owned());
            }
        });
    }
    send(host, dim, level, bodies, tick);
}

/// Поворотные столы крутят стоящих на них существ (`TurntableBlock.entityInside`; игроков
/// крутит их клиент).
fn turntables(host: &mut dyn ServerHost, level: LevelRef, nodes: &HashMap<IVec3, Node>, speeds: &HashMap<IVec3, f64>, bodies: &Bodies) {
    for (p, n) in nodes {
        if n.kind != Kind::Turntable || (plot::in_area(p.x, p.z) && !bodies.contains_key(p)) {
            continue;
        }
        let speed = speeds.get(p).copied().unwrap_or(0.0) as f32 * 3.0 / 10.0;
        if speed == 0.0 {
            continue;
        }
        let on_body = bodies.contains_key(p);
        // Стоящие на столе: точка ног в верхней половине клетки (на теле — в его сетке).
        let found = entities_near(&*host, level, bodies, *p, DVec3::new(0.0, 0.5, 0.0), DVec3::new(1.0, 1.05, 1.0));
        for (ent, _) in found {
            if ent.kind(&*host).is_some_and(|k| k.id(&*host) == "minecraft:player") {
                continue;
            }
            let Some(v) = ent.velocity(&*host) else { continue };
            if !resting(&*host, ent, on_body) || v[1] > 0.05 {
                continue;
            }
            let Some([yaw, pitch]) = ent.rotation(&*host) else { continue };
            if host.living(ent).is_some() {
                let _ = ent.set_head_yaw(host, yaw - speed);
                if let Some(mob) = host.mob(ent) {
                    let _ = mob.set_no_action_time(host, 20);
                }
            }
            let _ = ent.set_rotation(host, yaw - speed, pitch);
        }
    }
}

/// Предмет на земле под прессом, который можно прессовать.
fn find_item(host: &dyn ServerHost, level: LevelRef, bodies: &Bodies, p: IVec3) -> Option<EntityRef> {
    let on_body = bodies.contains_key(&p);
    let (lo, hi) = (DVec3::new(0.125, -0.875, 0.125), DVec3::new(0.875, -0.125, 0.875));
    entities_near(host, level, bodies, p, lo, hi).into_iter().map(|e| e.0).find(|&ent| {
        let Some(item) = host.item_entity(ent) else { return false };
        resting(host, ent, on_body) && item.stack(host).is_some_and(|s| can_press(host, &s))
    })
}

/// Удар по предмету на земле (`applyInWorld`, `tryProcessInWorld`; не оптом).
fn press_in_world(host: &mut dyn ServerHost, level: LevelRef, bodies: &Bodies, p: IVec3) {
    let on_body = bodies.contains_key(&p);
    let found = entities_near(&*host, level, bodies, p, DVec3::new(0.0, -1.0, 0.0), DVec3::new(1.0, 0.0, 1.0));
    for (ent, _) in found {
        let Some(item) = host.item_entity(ent) else { continue };
        if !resting(&*host, ent, on_body) {
            continue;
        }
        let Some(stack) = item.stack(&*host) else { continue };
        if let Some(result) = pressed(&*host, &stack) {
            let tracks = crate::advancements::tracks_made(host, &result);
            fx::pressing(host, level, wpoint(bodies, p, DVec3::new(0.5, -1.0, 0.5)), &stack, 15, 0.125, 0.125);
            let committed = if stack.count() == 1 {
                item.set_stack(host, result) == Ok(true)
            } else if let Some(pos) = ent.position(&*host) {
                let r = |k: u32| ((beltinv::new_uid().wrapping_mul(2_654_435_761).wrapping_add(k) >> 8) % 1000) as f64 / 1000.0 - 0.5;
                let v = [r(1) * 0.1, r(2) * 0.1, r(3) * 0.1];
                if let Some(left) = stack.clone().shrink(1)
                    && let Ok(Some(output)) = level.spawn_item_with_motion(host, pos[0], pos[1], pos[2], result, v, 10)
                {
                    if item.set_stack(host, left) == Ok(true) {
                        true
                    } else {
                        let _ = output.discard(host);
                        false
                    }
                } else {
                    false
                }
            } else {
                false
            };
            if committed {
                crate::advancements::pressed_output(&*host, level, p.to_array(), tracks);
            }
        }
        break;
    }
}

/// Прессы над ремнём (`BeltProcessingBehaviour` пресса в двух клетках над сегментом).
pub(crate) struct BeltPress<'a> {
    pub host: &'a dyn ServerHost,
    pub level: LevelRef,
    pub dim: &'a str,
    pub chain: beltinv::Chain,
    pub speeds: &'a HashMap<IVec3, f64>,
    pub positive: bool,
}

impl BeltPress<'_> {
    fn spout(&self, seg: i32) -> Option<IVec3> {
        if self.chain.belt.slope != kinetics::Slope::Horizontal { return None }
        let p = beltinv::position_for_offset(&self.chain, seg) + IVec3::Y * 2;
        let s = state_at(self.host, self.level, p)?;
        (kinetics::block_of(&s) == crate::fluids::SPOUT).then_some(p)
    }

    /// The tesla coil over segment `seg`, and whether something solid is in between.
    fn coil(&self, seg: i32) -> Option<(IVec3, bool)> {
        if self.chain.belt.slope != kinetics::Slope::Horizontal {
            return None;
        }
        let at = beltinv::position_for_offset(&self.chain, seg);
        let p = crate::addons::crafts::coil::above(self.host, self.level, at)?;
        Some((p, mech::cell_boxes(self.host, self.level, at + IVec3::Y).is_some_and(|b| !b.is_empty())))
    }

    /// Активатор рукой вниз над сегментом `seg`.
    fn deployer(&self, seg: i32) -> Option<IVec3> {
        if self.chain.belt.slope != kinetics::Slope::Horizontal {
            return None;
        }
        crate::deployer::above(self.host, self.level, beltinv::position_for_offset(&self.chain, seg))
    }

    /// Пресс над сегментом `seg` и его скорость.
    fn press(&self, seg: i32) -> Option<(IVec3, f64)> {
        if self.chain.belt.slope != kinetics::Slope::Horizontal {
            return None;
        }
        let at = beltinv::position_for_offset(&self.chain, seg);
        let p = at + IVec3::Y * 2;
        let s = state_at(self.host, self.level, p)?;
        (kinetics::block_of(&s) == "create:mechanical_press").then(|| (p, self.speeds.get(&p).copied().unwrap_or(0.0)))
    }
}

/// SpoutBlockEntity.whenItemHeld: the filled output leaves; only the
/// unprocessed remainder stays centered and locked (also on a reversed belt).
fn after_spout<T: Clone>(it: &Item<T>, positive: bool, result: T, rest: Option<T>) -> Vec<Item<T>> {
    let mid = it.pos.floor() + 0.5;
    let epsilon = if positive { 1.0 / 512.0 } else { -1.0 / 512.0 };
    let mut out = it.clone();
    out.data = result;
    out.locked = false;
    out.wash = Default::default();
    out.pos = mid + epsilon;
    out.prev = out.pos;
    let mut outputs = vec![out];
    if let Some(rest) = rest {
        let mut left = it.clone();
        left.data = rest;
        left.uid = beltinv::new_uid();
        left.locked = true;
        left.pos = mid - epsilon;
        left.prev = left.pos;
        outputs.push(left);
    }
    outputs
}

impl Processor<ItemStack> for BeltPress<'_> {
    /// `BeltPressingCallbacks.onItemReceived`.
    fn received(&mut self, it: &Item<ItemStack>, seg: i32) -> bool {
        if self.chain.belt.slope == kinetics::Slope::Horizontal
            && crate::crushing::belt_wheels(self.host, self.dim, self.level, beltinv::position_for_offset(&self.chain, seg)).is_some()
        {
            return crate::crushing::belt_received(self.host, it.uid, &it.data);
        }
        let Some((p, speed)) = self.press(seg) else {
            if let Some(pos) = self.spout(seg) {
                if mech::cell_boxes(self.host, self.level, pos - IVec3::Y).is_some_and(|boxes| !boxes.is_empty()) { return false }
                return matches!(crate::fluids::belt_fill(self.host, self.level, self.dim, pos, &it.data, false), crate::fluids::BeltFill::Hold);
            }
            if let Some((p, blocked)) = self.coil(seg) {
                return !blocked && matches!(crate::addons::crafts::coil::below(self.host, self.dim, self.level, p, &it.data, false), crate::addons::crafts::coil::Below::Hold);
            }
            let Some(dp) = self.deployer(seg) else { return false };
            let above = beltinv::position_for_offset(&self.chain, seg) + IVec3::Y;
            if mech::cell_boxes(self.host, self.level, above).is_some_and(|b| !b.is_empty()) {
                return false;
            }
            return matches!(crate::deployer::below(self.host, self.dim, self.level, dp, &it.data, false), crate::deployer::Below::Hold);
        };
        // Между ремнём и прессом что-то твёрдое (`BeltProcessingBehaviour.isBlocked`).
        let above = beltinv::position_for_offset(&self.chain, seg) + IVec3::Y;
        if mech::cell_boxes(self.host, self.level, above).is_some_and(|b| !b.is_empty()) {
            return false;
        }
        if speed == 0.0 {
            return false;
        }
        let key = (self.dim.to_owned(), p);
        let running = with_server(|s| s.presses.get(&key).is_some_and(|x| x.running));
        if running {
            return true;
        }
        if !can_press(self.host, &it.data) {
            return false;
        }
        with_server(|s| {
            s.presses.entry(key).or_default().start(true);
            s.dirty.insert(self.dim.to_owned());
        });
        true
    }

    /// `BeltPressingCallbacks.whenItemHeld`.
    fn held(&mut self, it: &Item<ItemStack>, seg: i32) -> Held<ItemStack> {
        let cell = beltinv::position_for_offset(&self.chain, seg);
        if self.chain.belt.slope == kinetics::Slope::Horizontal
            && let Some(speed) = crate::crushing::belt_wheels(self.host, self.dim, self.level, cell)
        {
            return match crate::crushing::belt_held(self.host, it.uid, &it.data, speed) {
                None => Held::Hold,
                Some(outs) if outs.is_empty() => Held::Pass,
                Some(outs) => {
                    fx::press_hit(self.dim, cell, DVec3::new(0.5, 0.4, 0.5), &it.data);
                    let mut v = Vec::new();
                    for (i, o) in outs.into_iter().enumerate() {
                        let mut out = it.clone();
                        out.data = o;
                        out.locked = false;
                        if i > 0 {
                            out.uid = beltinv::new_uid();
                            out.pos += (i as f32) * if self.positive { -0.05 } else { 0.05 };
                            out.prev = out.pos;
                        }
                        crate::crushing::belt_mark_done(out.uid);
                        v.push(out);
                    }
                    Held::Convert(v)
                }
            };
        }
        let Some((p, speed)) = self.press(seg) else {
            if let Some(pos) = self.spout(seg) {
                return match crate::fluids::belt_fill(self.host, self.level, self.dim, pos, &it.data, true) {
                    crate::fluids::BeltFill::Pass => Held::Pass,
                    crate::fluids::BeltFill::Hold => Held::Hold,
                    crate::fluids::BeltFill::Filled(result) => {
                        Held::Convert(after_spout(it, self.positive, result, it.data.clone().shrink(1)))
                    }
                };
            }
            if let Some((p, _)) = self.coil(seg) {
                return match crate::addons::crafts::coil::below(self.host, self.dim, self.level, p, &it.data, true) {
                    crate::addons::crafts::coil::Below::Pass => Held::Pass,
                    crate::addons::crafts::coil::Below::Hold => Held::Hold,
                    crate::addons::crafts::coil::Below::Charged(stack) => {
                        let mut same = it.clone();
                        (same.data, same.locked) = (stack, true);
                        Held::Convert(vec![same])
                    }
                    crate::addons::crafts::coil::Below::Done(result) => {
                        let mut v = after_spout(it, self.positive, result, it.data.clone().shrink(1));
                        v[0].angle = beltinv::angle_for(self.host, &v[0].data);
                        Held::Convert(v)
                    }
                };
            }
            let Some(dp) = self.deployer(seg) else { return Held::Pass };
            return match crate::deployer::below(self.host, self.dim, self.level, dp, &it.data, true) {
                crate::deployer::Below::Pass => Held::Pass,
                crate::deployer::Below::Hold => Held::Hold,
                crate::deployer::Below::Convert(outs, rest) => {
                    // `BeltDeployerCallbacks.activate`: выходы на месте предмета, остаток — дальше.
                    let mut v = Vec::new();
                    for (i, o) in outs.into_iter().enumerate() {
                        let mut out = it.clone();
                        out.angle = beltinv::angle_for(self.host, &o);
                        out.data = o;
                        out.locked = true;
                        if i > 0 {
                            out.uid = beltinv::new_uid();
                        }
                        v.push(out);
                    }
                    if let Some(rest) = rest {
                        let mut left = it.clone();
                        left.data = rest;
                        left.uid = beltinv::new_uid();
                        left.locked = false;
                        left.pos = it.pos.floor() + 0.5 - if self.positive { 1.0 / 512.0 } else { -1.0 / 512.0 };
                        left.prev = left.pos;
                        v.push(left);
                    }
                    Held::Convert(v)
                }
            };
        };
        let pr = with_server(|s| s.presses.get(&(self.dim.to_owned(), p)).copied().unwrap_or_default());
        if speed == 0.0 || !pr.running {
            return Held::Pass;
        }
        if pr.ticks != HALF {
            return Held::Hold;
        }
        let Some(result) = pressed(self.host, &it.data) else { return Held::Pass };
        let tracks = crate::advancements::tracks_made(self.host, &result);
        crate::advancements::pressed_output(self.host, self.level, p.to_array(), tracks);
        fx::press_hit(self.dim, p, DVec3::new(0.5, -1.25, 0.5), &it.data);
        let mut out = it.clone();
        out.angle = beltinv::angle_for(self.host, &result);
        out.data = result;
        out.locked = true;
        if it.data.count() == 1 || cfg::BULK_PRESSING.get() {
            return Held::Convert(bulk_results(self.host, &it.data, out.data.clone()).into_iter().map(|data| {
                let mut one = out.clone();
                one.uid = beltinv::new_uid();
                one.angle = beltinv::angle_for(self.host, &data);
                one.data = data;
                one
            }).collect());
        }
        let Some(rest) = it.data.clone().shrink(1) else { return Held::Convert(vec![out]) };
        let mut left = it.clone();
        left.data = rest;
        left.uid = beltinv::new_uid();
        left.locked = false;
        left.pos = it.pos.floor() + 0.5 - if self.positive { 1.0 / 512.0 } else { -1.0 / 512.0 };
        left.prev = left.pos;
        Held::Convert(vec![out, left])
    }
}

// ───────────────────────── пресс над депо ─────────────────────────

/// Что пресс делает с предметом на депо.
pub(crate) enum DepotPress {
    /// Не трогает (предмет свободен).
    Pass,
    /// Держит под собой.
    Hold,
    /// Удар: результаты и остаток стопки.
    Convert(Vec<ItemStack>, Option<ItemStack>),
}

/// Пресс над депо (в двух клетках над ним): `BeltPressingCallbacks.onItemReceived` для
/// свободного предмета и `whenItemHeld` для удерживаемого. `done` — этот цикл уже ударил.
pub(crate) fn depot_press(host: &dyn ServerHost, dim: &str, level: LevelRef, depot: IVec3, stack: &ItemStack, locked: bool, done: &mut bool) -> DepotPress {
    let p = depot + IVec3::Y * 2;
    if !state_at(host, level, p).is_some_and(|s| kinetics::block_of(&s) == "create:mechanical_press") {
        *done = false;
        if let Some(p) = crate::addons::crafts::coil::above(host, level, depot) {
            if !locked && mech::cell_boxes(host, level, depot + IVec3::Y).is_some_and(|b| !b.is_empty()) {
                return DepotPress::Pass;
            }
            return match crate::addons::crafts::coil::below(host, dim, level, p, stack, locked) {
                crate::addons::crafts::coil::Below::Pass => DepotPress::Pass,
                crate::addons::crafts::coil::Below::Hold => DepotPress::Hold,
                crate::addons::crafts::coil::Below::Charged(stack) => DepotPress::Convert(vec![stack], None),
                crate::addons::crafts::coil::Below::Done(result) => DepotPress::Convert(vec![result], stack.clone().shrink(1)),
            };
        }
        // Активатор рукой вниз (`BeltDeployerCallbacks`).
        if let Some(dp) = crate::deployer::above(host, level, depot) {
            if !locked && mech::cell_boxes(host, level, depot + IVec3::Y).is_some_and(|b| !b.is_empty()) {
                return DepotPress::Pass;
            }
            return match crate::deployer::below(host, dim, level, dp, stack, locked) {
                crate::deployer::Below::Pass => DepotPress::Pass,
                crate::deployer::Below::Hold => DepotPress::Hold,
                crate::deployer::Below::Convert(out, rest) => DepotPress::Convert(out, rest),
            };
        }
        return DepotPress::Pass;
    }
    let speed = mech::speed_at(dim, p);
    let key = (dim.to_owned(), p);
    let pr = with_server(|s| s.presses.get(&key).copied().unwrap_or_default());
    if speed == 0.0 || !pr.running {
        *done = false;
    }
    if !locked {
        // Между депо и прессом что-то твёрдое (`BeltProcessingBehaviour.isBlocked`).
        if mech::cell_boxes(host, level, depot + IVec3::Y).is_some_and(|b| !b.is_empty()) || speed == 0.0 {
            return DepotPress::Pass;
        }
        if pr.running {
            return DepotPress::Hold;
        }
        if !can_press(host, stack) {
            return DepotPress::Pass;
        }
        with_server(|s| {
            s.presses.entry(key).or_default().start(true);
            s.dirty.insert(dim.to_owned());
        });
        return DepotPress::Hold;
    }
    if speed == 0.0 || !pr.running {
        return DepotPress::Pass;
    }
    if pr.ticks != HALF || *done {
        return DepotPress::Hold;
    }
    let Some(result) = pressed(host, stack) else { return DepotPress::Pass };
    *done = true;
    let tracks = crate::advancements::tracks_made(host, &result);
    crate::advancements::pressed_output(host, level, p.to_array(), tracks);
    fx::press_hit(dim, p, DVec3::new(0.5, -1.25, 0.5), stack);
    if cfg::BULK_PRESSING.get() {
        return DepotPress::Convert(bulk_results(host, stack, result), None);
    }
    let rest = stack.clone().shrink(1);
    DepotPress::Convert(vec![result], rest)
}

#[cfg(test)]
pub(crate) fn fixture_advance_press(dim: &str, p: IVec3, speed: f64) -> i32 {
    with_server(|state| {
        let press = state.presses.get_mut(&(dim.to_owned(), p)).expect("fixture press has not started");
        press.advance(speed);
        press.ticks
    })
}

// ───────────────────────── сеть ─────────────────────────

#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct NetPress {
    /// Тело (0 — мир) и клетка: в мире — блок, на теле — клетка тела.
    pub body: i64,
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub ticks: i32,
    pub belt: bool,
    pub basin: bool,
}

/// Идущие циклы прессов измерения (сервер → клиент).
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct PressMsg {
    pub dim: String,
    pub presses: Vec<NetPress>,
}

pub(crate) static TO_CLIENT: OnceLock<ToClient<PressMsg>> = OnceLock::new();

fn send(host: &mut dyn ServerHost, dim: &str, level: LevelRef, bodies: &Bodies, tick: u64) {
    let (dirty, presses) = with_server(|s| {
        let dirty = s.dirty.remove(dim);
        let presses: Vec<NetPress> = s
            .presses
            .iter()
            .filter(|((d, _), p)| d == dim && p.running)
            .map(|((_, pos), p)| {
                let (body, c) = bodies.get(pos).map_or((0, *pos), |b| (b.0 as i64, b.1));
                NetPress { body, x: c.x, y: c.y, z: c.z, ticks: p.ticks, belt: p.belt, basin: p.basin }
            })
            .collect();
        (dirty, presses)
    });
    if !dirty && (presses.is_empty() || tick % 20 != 0) {
        return;
    }
    let msg = PressMsg { dim: dim.to_owned(), presses };
    if let Some(tok) = TO_CLIENT.get() {
        for p in level_players(&*host, level) {
            let _ = tok.send(host, p, &msg);
        }
    }
}

// ───────────────────────── клиент ─────────────────────────

#[derive(Default)]
struct Client {
    dim: String,
    /// Ключ клетки — (тело, клетка); тело 0 — мир.
    presses: HashMap<(u64, IVec3), Press>,
    /// Спидометры и стрессометры: (стрелка, прошлая стрелка, нарисован недавно, стрессометр).
    gauges: HashMap<(u64, IVec3), (f32, f32, u32, bool)>,
}

/// Куда тянется стрелка спидометра при скорости `speed` (`SpeedGaugeBlockEntity.getDialTarget`).
pub fn dial_target(speed: f32) -> f32 {
    let (medium, fast, max) = (cfg::MEDIUM_SPEED.get(), cfg::FAST_SPEED.get(), cfg::MAX_ROTATION_SPEED.get() as f32);
    let s = speed.abs();
    let lerp = |t: f32, a: f32, b: f32| a + (b - a) * t;
    if s == 0.0 {
        0.0
    } else if s < medium {
        lerp(s / medium, 0.0, 0.45)
    } else if s < fast {
        lerp((s - medium) / (fast - medium), 0.45, 0.75)
    } else {
        lerp((s - fast) / (max - fast), 0.75, 1.125)
    }
}

/// Куда тянется стрелка стрессометра (`StressGaugeBlockEntity.updateFromNetwork`): доля
/// нагрузки от мощности, при перегрузке — за край.
pub fn stress_target(p: (u64, IVec3)) -> f32 {
    match kinetics::client_net(p.0, p.1) {
        _ if cfg::DISABLE_STRESS.get() => 0.0,
        Some((s, c, _)) if s > c + 1e-3 => 1.125,
        Some((s, c, _)) if c > 0.0 => s / c,
        _ => 0.0,
    }
}

/// Положение стрелки спидометра или стрессометра (`stress`) в клетке `p` (`GaugeRenderer`).
pub(crate) fn gauge_dial(p: (u64, IVec3), stress: bool, partial: f32) -> f32 {
    with_client(|c| {
        let g = c.gauges.entry(p).or_insert((0.0, 0.0, 0, stress));
        g.2 = 0;
        g.3 = stress;
        g.1 + (g.0 - g.1) * partial
    })
}

/// Поворот взгляда игрока, стоящего на поворотном столе (`TurntableHandler`).
pub(crate) fn turntable_yaw(host: &dyn ClientHost) -> f32 {
    let Some(player) = host.local_player() else { return 0.0 };
    let ent = player.entity();
    let (Some(level), Some(pos)) = (ent.level(host), ent.position(host)) else { return 0.0 };
    let feet = DVec3::new(pos[0], pos[1] - 0.2, pos[2]);
    // Стол на теле: клетка под ногами в сетке тела.
    if let Some((body, cell, s)) = kinetics::body_block_at(feet)
        && kinetics::block_of(&s) == "create:turntable"
        && let Some(pose) = crate::client::body_pose(body)
    {
        let mut speed = kinetics::body_speed(body, cell) * (2.0 / 3.0) * 0.5;
        let d = pose.to_local(DVec3::new(pos[0], pos[1], pos[2])) - (cell.as_dvec3() + 0.5);
        let off = DVec3::new(d.x, 0.0, d.z).length() as f32;
        if off > 0.25 {
            speed *= ((0.5 - off) * 2.0).clamp(0.0, 1.0);
        }
        return -speed;
    }
    if !ent.on_ground(host).unwrap_or(false) {
        return 0.0;
    }
    let on = feet.floor().as_ivec3();
    let is_table = level.block_state(host, on.to_array()).and_then(|b| host.block_state_string(b)).is_some_and(|s| kinetics::block_of(&s) == "create:turntable");
    if !is_table {
        return 0.0;
    }
    // За тик: скорость × 2/3, в среднем за половину тика.
    let mut speed = kinetics::world_speed(on) * (2.0 / 3.0) * 0.5;
    let off = (DVec3::new(pos[0], pos[1], pos[2]) - (on.as_dvec3() + 0.5)).length() as f32;
    if off > 0.25 {
        speed *= ((0.5 - off) * 2.0).clamp(0.0, 1.0);
    }
    -speed
}

static CLIENT: Mutex<Option<Client>> = Mutex::new(None);

fn with_client<R>(f: impl FnOnce(&mut Client) -> R) -> R {
    let mut g = CLIENT.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Client::default))
}

pub fn client_clear() {
    *CLIENT.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// Снимок с сервера: новые циклы начинаются, идущие продолжаются сами, удар отпускает голову.
pub fn on_msg(msg: PressMsg) {
    with_client(|c| {
        if c.dim != msg.dim {
            c.presses.clear();
            c.dim = msg.dim.clone();
        }
        let mut next = HashMap::new();
        for np in msg.presses {
            let p = (np.body as u64, IVec3::new(np.x, np.y, np.z));
            let pr = match c.presses.get(&p) {
                Some(old) if old.running && old.belt == np.belt && old.basin == np.basin && !(np.ticks > HALF && old.ticks <= HALF) && !(np.ticks <= HALF && old.ticks > HALF) => *old,
                Some(old) if old.running && np.ticks > HALF && old.ticks <= HALF => Press { prev: HALF, ticks: np.ticks, ..*old },
                _ => Press { running: true, belt: np.belt, basin: np.basin, ticks: np.ticks, prev: np.ticks, scan: 0 },
            };
            next.insert(p, pr);
        }
        c.presses = next;
    })
}

/// Тик клиента: голова идёт сама, на ударе ждёт сервер (`PressingBehaviour.tick` клиента).
pub(crate) fn client_tick() {
    with_client(|c| {
        // Стрелки спидометров (`GaugeBlockEntity.tick`).
        c.gauges.retain(|_, g| g.2 < 40);
        for (p, g) in c.gauges.iter_mut() {
            g.2 += 1;
            g.1 = g.0;
            let target = if g.3 { stress_target(*p) } else { dial_target(cell_speed(*p)) };
            g.0 += (target - g.0) * 0.125;
            if g.0 > 1.0 {
                let r = ((beltinv::new_uid().wrapping_mul(2_654_435_761) >> 8) % 1000) as f32 / 1000.0;
                if r < 0.5 {
                    g.0 -= (g.0 - 1.0) * r * 2.0;
                }
            }
        }
        for (p, pr) in c.presses.iter_mut() {
            if !pr.running {
                continue;
            }
            if pr.ticks == HALF {
                pr.prev = HALF;
                continue;
            }
            if pr.ticks > CYCLE {
                pr.running = false;
                continue;
            }
            pr.advance(cell_speed(*p) as f64);
        }
    })
}

/// Ход головы пресса в клетке `p` при доле тика `partial`.
fn cell_speed((body, p): (u64, IVec3)) -> f32 {
    if body == 0 { kinetics::world_speed(p) } else { kinetics::body_speed(body, p) }
}

pub(crate) fn head_offset(p: (u64, IVec3), partial: f32) -> f32 {
    if let Some(v) = crate::ponder::show::press(p.1.to_array()) {
        return v;
    }
    with_client(|c| c.presses.get(&p).map_or(0.0, |pr| pr.head_offset(partial)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn press_cycle_stops_at_half() {
        let mut p = Press::default();
        p.start(false);
        for _ in 0..100 {
            p.advance(32.0);
            if p.ticks == HALF {
                break;
            }
        }
        assert_eq!(p.ticks, HALF);
        assert_eq!(run_speed(512.0), 60);
        assert_eq!(run_speed(1.0), 1);
        assert!((p.head_offset(1.0) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn wheel_flow_turns_wheel() {
        // Колесо по оси Z, вода над ним течёт на восток: верх идёт к +X, это вращение
        // по часовой стрелке вокруг +Z (если смотреть с +Z) — отрицательное.
        let s = flow_score(2, false, |off| if off == IVec3::Y { DVec3::X } else { DVec3::ZERO });
        assert_eq!(s, -1);
        assert_eq!(wheel_rpm(s, false), -8);
        assert_eq!(wheel_rpm(3, true), 4);
        assert_eq!(wheel_offsets(1, true).len(), 12);
    }

    #[test]
    fn structure_cells() {
        let cells = wheel_structure(IVec3::ZERO, 2);
        assert_eq!(cells.len(), 8);
        let set: HashSet<IVec3> = cells.iter().map(|c| c.0).collect();
        assert_eq!(set.len(), 8);
        assert!(set.iter().all(|c| c.z == 0 && c.x.abs() <= 1 && c.y.abs() <= 1));
        // Каждый каркас указывает на соседа ближе к центру.
        let state_at = |p: IVec3| {
            if p == IVec3::ZERO {
                return Some("create:large_water_wheel[axis=z,extension=false]".to_owned());
            }
            cells.iter().find(|c| c.0 == p).map(|c| c.1.clone())
        };
        for (c, s) in &cells {
            assert!(structural_valid(&state_at, *c, s, false), "{c} {s}");
        }
    }


}

#[cfg(test)]
mod chain_tests {
    use super::*;
    use kinetics::{chain_connected, chain_update, ChainPart};

    #[test]
    fn chain_of_two_links() {
        // Два вертикальных привода рядом по X: первый — начало, второй — конец.
        let (pa, fa) = chain_update(1, ChainPart::None, false, (0, 1), Some((1, ChainPart::None, false)));
        let (pb, fb) = chain_update(1, ChainPart::None, false, (0, -1), Some((1, pa, fa)));
        assert_eq!((pa, pb), (ChainPart::Start, ChainPart::End));
        let a = Node { kind: Kind::Chain { gearshift: false, part: pa, first: fa }, axis: 1, dir: 0, reversed: false, rpm: 0 };
        let b = Node { kind: Kind::Chain { gearshift: false, part: pb, first: fb }, axis: 1, dir: 0, reversed: false, rpm: 0 };
        assert!(chain_connected(&a, &b, IVec3::X));
        assert!(chain_connected(&b, &a, IVec3::NEG_X));
        let mut nodes = HashMap::new();
        nodes.insert(IVec3::ZERO, Node { rpm: 0, ..a });
        nodes.insert(IVec3::X, b);
        nodes.insert(IVec3::Y, Node { kind: Kind::Motor, axis: 1, dir: -1, reversed: false, rpm: 16 });
        let sp = kinetics::solve(&nodes);
        assert_eq!(sp.get(&IVec3::X).copied(), sp.get(&IVec3::ZERO).copied());
        assert!(sp.get(&IVec3::X).is_some_and(|s| *s != 0.0));
        // Сосед убран — начало снова одиночное.
        assert_eq!(chain_update(1, pa, fa, (0, 1), None).0, ChainPart::None);
    }

    #[test]
    fn stationary_belt_does_not_fill_and_reverse_keeps_remainder_behind() {
        struct Fill { positive: bool, count: usize }
        impl Processor<u32> for Fill {
            fn held(&mut self, it: &Item<u32>, _seg: i32) -> Held<u32> {
                self.count += 1;
                Held::Convert(after_spout(it, self.positive, 9, Some(it.data - 1)))
            }
        }
        for positive in [false, true] {
            let mut f = Fill { positive, count: 0 };
            let mut items = vec![Item { data: 3u32, uid: 1, pos: 1.5, prev: 1.5, side: 0.0,
                prev_side: 0.0, angle: 0, at: 1, from: IVec3::Y, locked: true, wash: Default::default() }];
            beltinv::step_items(&mut items, 3, 0.0, || beltinv::Ending::Blocked, |_| false, &mut f);
            assert_eq!(f.count, 0);
            assert!(items[0].locked);
            let speed = if positive { 0.1 } else { -0.1 };
            beltinv::step_items(&mut items, 3, speed, || beltinv::Ending::Blocked, |_| false, &mut f);
            assert_eq!(f.count, 1);
            assert_eq!((items[0].data, items[1].data), (9, 2));
            assert!(!items[0].locked && items[1].locked);
            assert!(speed * (items[0].pos - items[1].pos) > 0.0);
        }
    }

    #[test]
    fn belt_item_held_under_press() {
        struct P(u32);
        impl Processor<u32> for P {
            fn received(&mut self, _it: &Item<u32>, seg: i32) -> bool {
                seg == 1
            }
            fn held(&mut self, it: &Item<u32>, _seg: i32) -> Held<u32> {
                self.0 += 1;
                if self.0 < 3 {
                    Held::Hold
                } else {
                    let mut o = it.clone();
                    o.data = 7;
                    o.locked = false;
                    Held::Convert(vec![o])
                }
            }
        }
        let mut items = vec![Item { data: 1u32, wash: Default::default(), uid: 1, pos: 0.5, prev: 0.5, side: 0.0, prev_side: 0.0, angle: 0, at: 0, from: IVec3::Y, locked: false }];
        let mut p = P(0);
        for _ in 0..40 {
            beltinv::step_items(&mut items, 3, 0.1, || beltinv::Ending::Blocked, |_| false, &mut p);
            if items[0].locked {
                break;
            }
        }
        assert!(items[0].locked);
        assert!((items[0].pos - (1.5 + 1.0 / 512.0)).abs() < 1e-4);
        for _ in 0..3 {
            beltinv::step_items(&mut items, 3, 0.1, || beltinv::Ending::Blocked, |_| false, &mut p);
        }
        assert_eq!(items[0].data, 7);
    }
}

#[cfg(test)]
mod split_tests {
    use super::*;
    use kinetics::Split;

    fn node(kind: Kind, axis: usize, powered: bool) -> Node {
        Node { kind, axis, dir: 0, reversed: powered, rpm: 0 }
    }

    #[test]
    fn gearshift_and_clutch() {
        // Мотор (смотрит на +X) → редуктор → вал.
        let mut nodes = HashMap::new();
        nodes.insert(IVec3::ZERO, Node { kind: Kind::Motor, axis: 0, dir: 1, reversed: false, rpm: 16 });
        nodes.insert(IVec3::X, node(Kind::Split(Split::Gearshift), 0, true));
        nodes.insert(IVec3::X * 2, node(Kind::Shaft, 0, false));
        let sp = kinetics::solve(&nodes);
        assert_eq!(sp[&IVec3::X], 16.0);
        assert_eq!(sp[&(IVec3::X * 2)], -16.0);
        nodes.insert(IVec3::X, node(Kind::Split(Split::Gearshift), 0, false));
        assert_eq!(kinetics::solve(&nodes)[&(IVec3::X * 2)], 16.0);
        nodes.insert(IVec3::X, node(Kind::Split(Split::Clutch), 0, true));
        let sp = kinetics::solve(&nodes);
        assert_eq!(sp.get(&IVec3::X), Some(&16.0));
        assert_eq!(sp.get(&(IVec3::X * 2)), None);
        // Сцепление между двумя моторами: каждая сторона своя, без поломки.
        nodes.insert(IVec3::X * 3, Node { kind: Kind::Motor, axis: 0, dir: -1, reversed: false, rpm: 32 });
        let sp = kinetics::solve(&nodes);
        assert_eq!(sp.get(&(IVec3::X * 2)), Some(&-32.0));
        assert_eq!(sp.get(&IVec3::ZERO), Some(&16.0));
    }

    #[test]
    fn dial() {
        assert_eq!(dial_target(0.0), 0.0);
        assert!((dial_target(30.0) - 0.45).abs() < 1e-6);
        assert!((dial_target(256.0) - 1.125).abs() < 1e-6);
    }
}

#[cfg(test)]
mod stress_tests {
    use super::*;

    #[test]
    fn crank_drives_turntable_within_capacity() {
        // Ручка смотрит вниз (вал сверху), над ней — поворотный стол.
        let mut nodes = HashMap::new();
        nodes.insert(IVec3::ZERO, Node { kind: Kind::Crank, axis: 1, dir: -1, reversed: false, rpm: 32 });
        nodes.insert(IVec3::Y, Node { kind: Kind::Turntable, axis: 1, dir: 0, reversed: false, rpm: 0 });
        let (sp, nets) = kinetics::solve_nets(&nodes);
        assert_eq!(nets.len(), 1);
        // 8 ед./об × 32 = 256 мощности, 4 × 32 = 128 нагрузки.
        assert_eq!(nets[0].stress.capacity, 256.0);
        assert_eq!(nets[0].stress.stress, 128.0);
        assert!(!nets[0].stress.over());
        assert!(sp.contains_key(&IVec3::Y));
    }

    #[test]
    fn encased_cog_meshes_and_shafts() {
        // Мотор вверх → шестерня в корпусе с нижним валом → обычная шестерня рядом.
        let mut nodes = HashMap::new();
        nodes.insert(IVec3::ZERO, Node { kind: Kind::Motor, axis: 1, dir: 1, reversed: false, rpm: 16 });
        let enc = |bottom| Node { kind: Kind::EncasedCog { large: false, casing: 0, top: false, bottom }, axis: 1, dir: 0, reversed: false, rpm: 0 };
        nodes.insert(IVec3::Y, enc(true));
        nodes.insert(IVec3::new(1, 1, 0), Node { kind: Kind::Cog, axis: 1, dir: 0, reversed: false, rpm: 0 });
        let sp = kinetics::solve(&nodes);
        assert_eq!(sp.get(&IVec3::Y), Some(&16.0));
        assert_eq!(sp.get(&IVec3::new(1, 1, 0)), Some(&-16.0));
        // Без нижнего вала мотор к ней не подходит.
        nodes.insert(IVec3::Y, enc(false));
        assert!(kinetics::solve(&nodes).get(&IVec3::Y).is_none());
    }

    #[test]
    fn speed_controller_sets_large_cog_speed() {
        // Мотор → регулятор (ось X, цель 64) → большая шестерня над ним (ось Z).
        let mut nodes = HashMap::new();
        nodes.insert(IVec3::NEG_X, Node { kind: Kind::Motor, axis: 0, dir: 1, reversed: false, rpm: 16 });
        nodes.insert(IVec3::ZERO, Node { kind: Kind::SpeedController, axis: 0, dir: 0, reversed: false, rpm: 64 });
        nodes.insert(IVec3::Y, Node { kind: Kind::LargeCog, axis: 2, dir: 0, reversed: false, rpm: 0 });
        let sp = kinetics::solve(&nodes);
        assert_eq!(sp.get(&IVec3::ZERO), Some(&16.0));
        assert_eq!(sp.get(&IVec3::Y), Some(&64.0));
    }

    #[test]
    fn overstressed_network_stops() {
        let s = kinetics::Stress { stress: 300.0, capacity: 256.0 };
        assert!(s.over());
    }
}
