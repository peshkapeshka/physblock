//! Колесо и крепление колеса Create Offroad (`offroad:wheel_mount`, шины `offroad:*_tire`).
//! Логика — по коду Offroad (Simulated-Project, MIT, THIRD_PARTY_NOTICES.md):
//! `WheelMountBlock`, `WheelMountBlockEntity`, `WheelMountRenderer`, `TireLike`. Модели и
//! текстуры — из его jar (All Rights Reserved, в мод не копируются).
//!
//! - Шина — предмет в слоте крепления: ПКМ по передней (`facing`) или нижней грани шиной
//!   или пустой рукой — поставить, поменять, снять. Сломали крепление — шина выпадает.
//! - Колесо работает только на теле: три луча подвески вниз (в сетке тела), пружина с
//!   демпфером к земле, тяга от вала (сила ∝ об/мин), сопротивление качению, тормоз —
//!   сигнал сверху, боковое трение. Поворот — сигналы с боков (до 30°).
//! - Жёсткость подвески — 5..180 (по умолчанию 10), окошко значения сверху, как в Create.

use super::*;
use mod_api::{ClientHost, Compound, InteractionResult, PayloadCodec, Tag, WorldDrawContext};

pub(crate) const MOUNT: &str = "offroad:wheel_mount";
/// `MAX_ALLOWED_EXTENSION`: ход подвески.
const MAX_EXT: f64 = 0.65;

fn logs() -> bool {
    static ON: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| std::env::var_os("PB_WHEEL_LOG").is_some());
    *ON
}

/// `NO_WHEEL_EXTENSION`: где висит пустое крепление.
const NO_WHEEL_EXT: f64 = 0.5;
const SAVE_TIRE: &str = "PbTire";
const SAVE_STRENGTH: &str = "PbStrength";
const STRENGTH_MIN: i32 = 5;
const STRENGTH_MAX: i32 = 180;
const STRENGTH_DEFAULT: i32 = 10;

/// Шины (`TireLike`): предмет, радиус, модель (как предмет, `ItemDisplayContext.NONE`) и
/// поворот модели по X (градусы). Шины Offroad и колёсоподобные блоки Create
/// (`OffroadCommonEvents`).
const TIRES: &[(&str, f64, &str, f32)] = &[
    ("offroad:small_tire", 12.0 / 16.0, "offroad:item/small_tire/item", 90.0),
    ("offroad:tire", 15.5 / 16.0, "offroad:item/tire/item", 90.0),
    ("offroad:large_tire", 1.25, "offroad:item/large_tire/item", 90.0),
    ("offroad:monstrous_tire", 2.0, "offroad:item/monstrous_tire/item", 90.0),
    ("create:flywheel", 1.375, "create:block/flywheel/item", 90.0),
    ("create:large_water_wheel", 2.4375, "create:block/large_water_wheel/item", 90.0),
    ("create:crushing_wheel", 1.0, "create:block/crushing_wheel/item", 90.0),
    ("create:water_wheel", 1.0, "create:block/water_wheel/item", 90.0),
];

/// Номер шины (1..) по id предмета; 0 — не шина.
pub(crate) fn tire_index(id: &str) -> u8 {
    let own = || crate::api::wheels::index(id).map(|i| i + TIRES.len());
    TIRES.iter().position(|t| t.0 == id).or_else(own).map_or(0, |i| i as u8 + 1)
}

fn tire(i: u8) -> Option<&'static (&'static str, f64, &'static str, f32)> {
    let i = (i as usize).checked_sub(1)?;
    TIRES.get(i).or_else(|| crate::api::wheels::get(i - TIRES.len()))
}

/// Трение, «чуть-чуть даже при нуле» (`fudgeFriction`).
fn fudge(f: f64) -> f64 {
    if f < 1.0 { 0.1 + 0.9 * f } else { f }
}

/// Поворот вектора вокруг Y, как JOML `rotateY`.
fn rot_y(v: DVec3, a: f64) -> DVec3 {
    let (s, c) = a.sin_cos();
    DVec3::new(v.x * c + v.z * s, v.y, -v.x * s + v.z * c)
}

/// Оси колеса в сетке крепления: вдоль оси (`sideD`) и направление качения (`normalD`).
fn wheel_axes(facing: IVec3, yaw: f64) -> (DVec3, DVec3) {
    let n = if facing.x != 0 { DVec3::X } else { DVec3::Z };
    (rot_y(n, yaw), rot_y(DVec3::new(n.z, 0.0, n.x), yaw))
}

/// Направление `facing` крепления.
pub(crate) fn facing_of(state: &str) -> IVec3 {
    kinetics::prop(state, "facing").and_then(kinetics::facing_axis).map_or(IVec3::NEG_Z, |(a, s)| kinetics::unit(a) * s)
}

fn facing_name(f: IVec3) -> &'static str {
    match (f.x, f.z) {
        (1, _) => "east",
        (-1, _) => "west",
        (_, 1) => "south",
        _ => "north",
    }
}

/// Направление по часовой (вид сверху), как `Direction.getClockWise`.
fn clockwise(f: IVec3) -> IVec3 {
    IVec3::new(-f.z, 0, f.x)
}

fn direction(d: IVec3) -> mod_api::Direction {
    match (d.x, d.y, d.z) {
        (0, 1, 0) => mod_api::Direction::Up,
        (0, -1, 0) => mod_api::Direction::Down,
        (1, _, _) => mod_api::Direction::East,
        (-1, _, _) => mod_api::Direction::West,
        (_, _, 1) => mod_api::Direction::South,
        _ => mod_api::Direction::North,
    }
}

// ───────────────────────── сервер ─────────────────────────

#[derive(Clone, Debug)]
struct Wheel {
    tire: u8,
    strength: i32,
    save: bool,
    yaw: f64,
    left: u8,
    right: u8,
    brake: f64,
    rpm: f64,
    /// Мировая середина клетки колеса (куда выпадает шина).
    front: DVec3,
    /// Итог лучей подвески: расстояние до земли (5 — нет), трение, поднято.
    ray: f64,
    /// The ray ended on another contraption, which only the server's rays see.
    other: bool,
    friction: f64,
    lifted: bool,
}

impl Wheel {
    fn new() -> Self {
        Wheel {
            tire: 0,
            strength: STRENGTH_DEFAULT,
            save: false,
            yaw: 0.0,
            left: 0,
            right: 0,
            brake: 0.0,
            rpm: 0.0,
            front: DVec3::ZERO,
            ray: 5.0,
            other: false,
            friction: 1.0,
            lifted: true,
        }
    }
}

/// Колесо на теле для физики подшагов.
#[derive(Clone, Copy, Debug)]
struct Active {
    pos: IVec3,
    body: u64,
    cell: IVec3,
    facing: IVec3,
    radius: f64,
    strength: f64,
    yaw: f64,
    brake: f64,
    rpm: f64,
}

#[derive(Default)]
struct Server {
    wheels: HashMap<(String, IVec3), Wheel>,
    loaded: HashSet<(String, IVec3)>,
    active: HashMap<String, Vec<Active>>,
}

static SERVER: Mutex<Option<Server>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut Server) -> R) -> R {
    let mut g = SERVER.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Server::default))
}

pub(crate) fn clear_server() {
    *SERVER.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// Блок-сущность крепления: поднять сохранённую шину и силу подвески, записать изменения.
pub(crate) fn be_tick(dim: &str, pos: IVec3, nbt: &mut Compound) -> bool {
    with(|s| {
        let key = (dim.to_owned(), pos);
        if s.loaded.insert(key.clone()) {
            let mut w = Wheel::new();
            if let Some(Tag::String(id)) = nbt.get(&SAVE_TIRE.into()) {
                w.tire = tire_index(&id.to_string_lossy());
            }
            if let Some(Tag::Int(v)) = nbt.get(&SAVE_STRENGTH.into()) {
                w.strength = (*v).clamp(STRENGTH_MIN, STRENGTH_MAX);
            }
            s.wheels.insert(key.clone(), w);
        }
        let w = s.wheels.entry(key).or_insert_with(Wheel::new);
        if !w.save {
            return false;
        }
        w.save = false;
        match tire(w.tire) {
            Some(t) => {
                nbt.insert(SAVE_TIRE.into(), Tag::String(t.0.into()));
            }
            None => {
                nbt.remove(&SAVE_TIRE.into());
            }
        }
        nbt.insert(SAVE_STRENGTH.into(), Tag::Int(w.strength));
        true
    })
}

fn play(host: &mut dyn ServerHost, level: LevelRef, sound: &str, at: DVec3) {
    let pitch = 0.8 + fx::rand() as f32 * 0.4;
    crate::sounds::play(host, level, sound, at.to_array(), mod_api::SoundSource::Players, 0.75, pitch);
}

/// Берёт ли крепление клик: передняя или нижняя грань, в руке шина или ничего
/// (`WheelMountBlock.useItemOn`). Общая проверка сервера и клиента.
pub(crate) fn takes_click(state: &str, face: IVec3, held: &str) -> bool {
    kinetics::block_of(state) == MOUNT && (face == facing_of(state) || face == IVec3::NEG_Y) && (held.is_empty() || tire_index(held) != 0)
}

/// Поменять шину крепления `pos` (на теле — клетка участка) с рукой игрока
/// (`WheelMountBlock.switchStacks`). Звук — в `at` (мировая середина крепления).
pub(crate) fn swap(host: &mut dyn ServerHost, dim: &str, level: LevelRef, pos: IVec3, player: PlayerRef, hand: Hand, at: DVec3) -> bool {
    let living = mod_api::LivingRef::new(player.entity());
    let held = living.hand_item(&*host, hand);
    let held_id = held.as_ref().map(|s| s.item().id(&*host).to_string()).unwrap_or_default();
    let new = tire_index(&held_id);
    if !held_id.is_empty() && new == 0 {
        return false;
    }
    let creative = player.is_creative(&*host) == Some(true);
    let old = with(|s| {
        let w = s.wheels.entry((dim.to_owned(), pos)).or_insert_with(Wheel::new);
        let old = w.tire;
        w.tire = new;
        w.save = true;
        old
    });
    if let Some(held) = held.filter(|_| !creative && new != 0) {
        let _ = living.set_hand_item(host, hand, held.shrink(1));
    }
    if let Some(t) = tire(old)
        && let Some(st) = crate::sawing::stack_of(&*host, t.0, 1)
        && player.give_stack(host, st.clone()).is_err()
    {
        let _ = level.spawn_item_with_motion(host, at.x, at.y, at.z, st, [0.0, 0.1, 0.0], 10);
    }
    match (old != 0, new != 0) {
        (false, true) | (true, true) => play(host, level, "minecraft:entity.item_frame.add_item", at),
        (true, false) => play(host, level, "minecraft:entity.item.pickup", at),
        _ => {}
    }
    true
}

/// ПКМ по креплению в мире.
pub(crate) fn click(host: &mut dyn ServerHost, click: &mod_api::BlockClick<'_>, state: &str) -> Option<InteractionResult> {
    let held = click.stack.map(|s| s.item().id(&*host).to_string()).filter(|id| id != "minecraft:air").unwrap_or_default();
    if !takes_click(state, IVec3::from_array(click.hit.face), &held) {
        return None;
    }
    let dim = click.dimension.key().id().to_owned();
    let level = level_of(&*host, &dim)?;
    let player = host.player(click.player)?;
    let pos = IVec3::from_array(click.pos);
    swap(host, &dim, level, pos, player, click.hand, pos.as_dvec3() + 0.5).then_some(InteractionResult::Success)
}

pub(crate) fn strength_of(dim: &str, pos: IVec3) -> Option<i32> {
    with(|s| s.wheels.get(&(dim.to_owned(), pos)).map(|w| w.strength))
}

/// Жёсткость подвески из окошка значения (`SuspensionStrengthValueBehaviour`: 5..180).
pub(crate) fn set_strength(dim: &str, pos: IVec3, value: i32) -> bool {
    with(|s| {
        let w = s.wheels.entry((dim.to_owned(), pos)).or_insert_with(Wheel::new);
        let value = value.clamp(STRENGTH_MIN, STRENGTH_MAX);
        let changed = w.strength != value;
        w.strength = value;
        w.save = true;
        changed
    })
}

/// Сломали крепление: шина выпадает перед ним (`WheelMountBlock.onRemove`).
pub(crate) fn on_destroyed(host: &mut dyn ServerHost, dim: &str, level: LevelRef, pos: IVec3, state: &str) {
    let key = (dim.to_owned(), pos);
    let Some(w) = with(|s| {
        s.loaded.remove(&key);
        s.wheels.remove(&key)
    }) else {
        return;
    };
    let at = if w.front == DVec3::ZERO { (pos + facing_of(state)).as_dvec3() + 0.5 } else { w.front };
    if let Some(t) = tire(w.tire)
        && let Some(st) = crate::sawing::stack_of(&*host, t.0, 1)
    {
        let _ = level.spawn_item_with_motion(host, at.x, at.y, at.z, st, [0.0, 0.1, 0.0], 10);
    }
}

/// Тик креплений измерения: руль и тормоз от редстоуна, скорость вала, список колёс на телах
/// для физики, клиентам — что рисовать.
pub(crate) fn server_tick(
    host: &mut dyn ServerHost,
    world: &LevelWorld,
    dim: &str,
    level: LevelRef,
    nodes: &HashMap<IVec3, kinetics::Node>,
    speeds: &HashMap<IVec3, f64>,
    on_body: &HashMap<IVec3, (u64, IVec3)>,
) {
    let mut active = Vec::new();
    let mut net = Vec::new();
    let mut mounts: Vec<(IVec3, IVec3, bool)> = nodes
        .iter()
        .filter(|(_, n)| matches!(n.kind, kinetics::Kind::WheelMount { .. }))
        .map(|(p, n)| (*p, kinetics::unit(n.axis) * n.dir, true))
        .collect();
    // A mount whose block entity did not come round this tick is still there as long as its block is.
    let known: Vec<IVec3> = with(|s| s.wheels.keys().filter(|(d, p)| d == dim && !nodes.contains_key(p)).map(|(_, p)| *p).collect());
    for p in known {
        let state = level.block_state(&*host, p.to_array()).and_then(|b| host.block_state_string(b));
        if let Some(state) = state.filter(|s| kinetics::block_of(s) == MOUNT) {
            if logs() {
                eprintln!("WHEELMISS {p}");
            }
            mounts.push((p, facing_of(&state), false));
        }
    }
    let missed: HashMap<IVec3, (u64, IVec3)> = if mounts.iter().all(|m| m.2) {
        HashMap::new()
    } else {
        let subs = world.subs.iter().filter_map(|(id, s)| Some((*id, s.plot.filter(|_| s.plot_ready)?, s)));
        subs.flat_map(|(id, base, s)| s.visuals.iter().map(move |v| (base + v.local, (id, v.local)))).filter(|(p, _)| mounts.iter().any(|m| !m.2 && m.0 == *p)).collect()
    };
    for &(at, f, ticked) in &mounts {
        let pos = &at;
        let signal = |host: &dyn Host, d: IVec3| level.signal(host, (*pos + d).to_array(), direction(d)).unwrap_or(0).clamp(0, 15) as u8;
        let (cw, ccw) = (clockwise(f), -clockwise(f));
        let left = signal(&*host, cw);
        let right = signal(&*host, ccw);
        let brake = signal(&*host, IVec3::Y) as f64 / 15.0;
        let rpm = if ticked { speeds.get(pos).copied().unwrap_or(0.0) } else { with(|s| s.wheels.get(&(dim.to_owned(), at)).map_or(0.0, |w| w.rpm)) };
        let body = on_body.get(pos).or_else(|| missed.get(pos)).copied();
        let pose = body.and_then(|(id, _)| world.scene.pose(id));
        let front = match (body, pose) {
            (Some((_, cell)), Some(pose)) => pose.to_world((cell + f).as_dvec3() + 0.5),
            _ => (*pos + f).as_dvec3() + 0.5,
        };
        let w = with(|s| {
            let w = s.wheels.entry((dim.to_owned(), *pos)).or_insert_with(Wheel::new);
            // `computeYaw`: −сигнал/15 · 30°; `chasingYaw` догоняет на 0.4 за тик.
            let target = -((left as f64) - (right as f64)) / 15.0 * std::f64::consts::FRAC_PI_4 * (30.0 / 45.0);
            w.yaw += (target - w.yaw) * 0.4;
            w.left = left;
            w.right = right;
            w.brake = brake;
            w.rpm = rpm;
            w.front = front;
            w.clone()
        });
        let radius = tire(w.tire).map(|t| t.1);
        if let (Some((id, cell)), Some(pose), Some(radius)) = (body, pose, radius) {
            active.push(Active { pos: *pos, body: id, cell, facing: f, radius, strength: w.strength as f64, yaw: w.yaw, brake, rpm });
        } else {
            with(|s| {
                if let Some(x) = s.wheels.get_mut(&(dim.to_owned(), *pos)) {
                    x.ray = 5.0;
                    x.other = false;
                    x.lifted = true;
                    x.friction = 1.0;
                }
            });
        }
        let (bid, cell) = body.map_or((0, *pos), |(id, c)| (id as i64, c));
        net.push(NetWheel {
            body: bid,
            x: cell.x,
            y: cell.y,
            z: cell.z,
            facing: ["north", "south", "west", "east"].iter().position(|n| *n == facing_name(f)).unwrap_or(0) as u8,
            tire: w.tire,
            ray: w.ray as f32,
            friction: w.friction as f32,
            other: w.other,
            rpm: rpm as f32,
            brake: (brake * 15.0).round() as u8,
            left,
            right,
            strength: w.strength.clamp(0, 255) as u8,
        });
    }
    with(|s| {
        s.active.insert(dim.to_owned(), active);
        // Крепления, которых больше нет (выгружены, увезены на тело): забыть, не роняя шину —
        // она осталась в данных блок-сущности.
        let alive: HashSet<IVec3> = mounts.iter().map(|m| m.0).collect();
        s.wheels.retain(|(d, p), _| d != dim || alive.contains(p));
        s.loaded.retain(|(d, p)| d != dim || alive.contains(p));
    });
    if let Some(tok) = TO_CLIENT.get() {
        let msg = WheelMsg { dim: dim.to_owned(), wheels: net };
        for p in level_players(&*host, level) {
            let _ = tok.send(host, p, &msg);
        }
    }
}

/// Физика колёс на телах — в каждом подшаге (`sable$physicsTick`): лучи подвески, пружина,
/// тяга, тормоз, боковое трение. `friction` — трение блока мира в клетке.
pub(crate) fn physics_substep(scene: &mut physics::Scene, dim: &str, dt: f64, friction: &mut dyn FnMut(IVec3) -> f64) {
    let list = with(|s| s.active.get(dim).cloned()).unwrap_or_default();
    // `applyAllBatchedForces`: every wheel starts from the same speeds.
    let mut pushes = Vec::new();
    for a in list {
        let Some(pose) = scene.pose(a.body) else { continue };
        let center = (a.cell + a.facing).as_dvec3() + 0.5;
        let (side, roll) = wheel_axes(a.facing, a.yaw);
        let down = pose.rotation * DVec3::NEG_Y;
        // `computeMaxExtensionToTerrain`: три луча вниз — по центру и на блок вперёд/назад.
        let mut best = (5.0f64, pose.rotation * DVec3::Y, None::<IVec3>);
        let mut other = false;
        for i in -1..=1 {
            let o_local = center + roll * i as f64;
            let o = pose.to_world(o_local);
            let Some((toi, n, hit_body)) = scene.raycast_scene(o, down, 5.0, Some(a.body)) else { continue };
            let hit = o + down * toi;
            let hit_local = pose.to_local(hit);
            if hit_local.y > center.y || o_local.distance(hit_local) < 0.05 {
                continue;
            }
            let dist = center.y - hit_local.y;
            if dist <= 1e-5 || (pose.rotation.inverse() * n).y < 0.5 {
                continue;
            }
            if dist < best.0 {
                let cell = hit_body.is_none().then(|| (hit - n * 0.01).floor().as_ivec3());
                best = (dist, n, cell);
                other = hit_body.is_some();
            }
        }
        let (ray, normal, cell) = best;
        let lifted = ray > MAX_EXT + a.radius + 0.25;
        let touching = cell.map_or(1.0, |c| fudge(friction(c)));
        with(|s| {
            if let Some(w) = s.wheels.get_mut(&(dim.to_owned(), a.pos)) {
                w.ray = ray;
                w.other = other;
                w.lifted = lifted;
                w.friction = touching;
            }
        });
        if lifted {
            continue;
        }
        let spring_len = (MAX_EXT / 6.0 + ray - a.radius).clamp(0.0, MAX_EXT);
        let at = pose.to_world(center);
        let up = pose.rotation * DVec3::Y;
        let inv = scene.inverse_normal_mass(a.body, at, up);
        if inv <= 0.0 {
            continue;
        }
        // Масса — в единицах Sable (у нас тела вдвое тяжелее, см. SABLE_MASS).
        let normal_mass = 1.0 / inv / physics::SABLE_MASS;
        let k = a.strength;
        let scaling = (normal_mass / k).min(1.0) * 10.0;
        let strength_mul = k * scaling * 2.0;
        let spring = k * scaling * 40.0;
        let damping = k * scaling;
        let v = pose.rotation.inverse() * scene.point_velocity(a.body, at);
        let spring_force = ((MAX_EXT - spring_len) * spring - v.y * damping) * dt;
        let mut force = pose.rotation.inverse() * (normal * spring_force);
        let surface = touching.min(1.0);
        let braking = (0.075 + a.brake * 0.3) * surface;
        let kinetic = if a.facing.x != 0 { a.rpm } else { -a.rpm };
        force += roll * (v.dot(roll) * -braking * strength_mul * dt + kinetic * (1.0 - a.brake) * surface * 1.75 * dt);
        force += side * (v.dot(side) * -0.6 * touching * strength_mul * dt);
        pushes.push((a.body, pose.rotation * force * physics::SABLE_MASS, at));
    }
    for (body, impulse, at) in pushes {
        scene.apply_impulse(body, impulse, at);
    }
}

// ───────────────────────── сеть ─────────────────────────

#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct NetWheel {
    /// Тело (0 — мир) и клетка крепления (на теле — в его сетке).
    pub body: i64,
    pub x: i32,
    pub y: i32,
    pub z: i32,
    /// north, south, west, east.
    pub facing: u8,
    /// Шина (0 — нет).
    pub tire: u8,
    pub ray: f32,
    pub friction: f32,
    /// `ray` ends on another contraption.
    pub other: bool,
    pub rpm: f32,
    pub brake: u8,
    pub left: u8,
    pub right: u8,
    pub strength: u8,
}

/// Крепления колёс измерения (сервер → клиент), каждый тик.
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct WheelMsg {
    pub dim: String,
    pub wheels: Vec<NetWheel>,
}

pub(crate) static TO_CLIENT: OnceLock<mod_api::ToClient<WheelMsg>> = OnceLock::new();

// ───────────────────────── клиент ─────────────────────────

#[derive(Clone, Debug)]
struct Seen {
    net: NetWheel,
    mark: u64,
    yaw: f64,
    last_yaw: f64,
    ext: f64,
    last_ext: f64,
    angle: f64,
    last_angle: f64,
    angvel: f64,
}

#[derive(Default)]
struct Client {
    wheels: HashMap<(i64, IVec3), Seen>,
    mark: u64,
}

static CLIENT: Mutex<Option<Client>> = Mutex::new(None);

fn with_client<R>(f: impl FnOnce(&mut Client) -> R) -> R {
    let mut g = CLIENT.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Client::default))
}

pub fn client_clear() {
    *CLIENT.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

pub fn on_msg(msg: WheelMsg) {
    with_client(|c| {
        c.mark += 1;
        let mark = c.mark;
        for w in msg.wheels {
            let key = (w.body, IVec3::new(w.x, w.y, w.z));
            let e = c.wheels.entry(key).or_insert_with(|| Seen {
                net: w.clone(),
                mark,
                yaw: 0.0,
                last_yaw: 0.0,
                ext: NO_WHEEL_EXT,
                last_ext: NO_WHEEL_EXT,
                angle: 0.0,
                last_angle: 0.0,
                angvel: 0.0,
            });
            e.net = w;
            e.mark = mark;
        }
        // Between a mount leaving the world and coming back on a contraption lies a tick without it:
        // it stays that long, or the wheels blink when a car is put together.
        c.wheels.retain(|_, w| w.mark + 1 >= mark);
    });
}

/// Жёсткость подвески крепления `pos` тела `body` (0 — мир), как её прислал сервер.
pub(crate) fn client_strength(body: u64, pos: IVec3) -> Option<i32> {
    let (body, pos) = if body == 0 { kinetics::client_key(pos) } else { (body, pos) };
    with_client(|c| c.wheels.get(&(body as i64, pos)).map(|w| w.net.strength as i32))
}

const FACES: [IVec3; 4] = [IVec3::NEG_Z, IVec3::Z, IVec3::NEG_X, IVec3::X];

/// One ray of `computeMaxExtensionToTerrain`, against the blocks of the world.
fn client_ray(host: &dyn ClientHost, level: LevelRef, pose: &physics::BodyPose, center: DVec3, by: DVec3) -> Option<f64> {
    let from = center + by;
    let ends = [from, from - DVec3::Y * 5.0].map(|p| pose.to_world(p).to_array());
    let hit = level.clip(host, ends[0], ends[1], mod_api::ClipBlock::Collider, mod_api::ClipFluid::None).filter(|h| !h.miss)?;
    let at = pose.to_local(DVec3::from_array(hit.location));
    let dist = center.y - at.y;
    let normal = match hit.face {
        mod_api::BlockFace::Down => DVec3::NEG_Y,
        mod_api::BlockFace::Up => DVec3::Y,
        mod_api::BlockFace::North => DVec3::NEG_Z,
        mod_api::BlockFace::South => DVec3::Z,
        mod_api::BlockFace::West => DVec3::NEG_X,
        _ => DVec3::X,
    };
    (dist > 1e-5 && from.distance(at) >= 0.05 && (pose.rotation.inverse() * normal).y >= 0.5).then_some(dist)
}

/// Тик клиента (`WheelMountBlockEntity.tick` на клиенте): руль, ход подвески, вращение.
pub fn client_tick(host: &dyn ClientHost) {
    let level = host.local_player().and_then(|p| p.entity().level(host));
    with_client(|c| {
        for w in c.wheels.values_mut() {
            let n = &w.net;
            let f = FACES[(n.facing as usize).min(3)];
            let (mut ray, mut trans) = (n.ray as f64, 0.0);
            // From the pose that is drawn, as the original does: the server's is some ticks ahead.
            let pose = |t| crate::client::frame_pose(n.body as u64, t);
            if n.body != 0 && n.tire != 0 && let (Some(from), Some(to), Some(level)) = (pose(0.0), pose(1.0), level) {
                let center = (IVec3::new(n.x, n.y, n.z) + f).as_dvec3() + 0.5;
                let roll = wheel_axes(f, w.yaw).1;
                trans = (to.rotation.inverse() * (to.to_world(center) - from.to_world(center))).dot(roll);
                ray = (-1..=1).filter_map(|i| client_ray(host, level, &to, center, roll * f64::from(i))).fold(if n.other { ray } else { 5.0 }, f64::min);
            }
            w.last_yaw = w.yaw;
            let target = -((n.left as f64) - (n.right as f64)) / 15.0 * std::f64::consts::FRAC_PI_4 * (30.0 / 45.0);
            w.yaw += (target - w.yaw) * 0.4;
            w.last_ext = w.ext;
            w.last_angle = w.angle;
            let Some(t) = tire(n.tire) else {
                w.angle = 0.0;
                w.last_angle = 0.0;
                w.ext += (NO_WHEEL_EXT - w.ext) * 0.6;
                continue;
            };
            let radius = t.1;
            let unclamped = ray - radius;
            let on_body = n.body != 0;
            let lifted = !on_body || unclamped > MAX_EXT;
            let target_ext = if on_body { unclamped.clamp(-0.45, MAX_EXT) } else { MAX_EXT };
            w.ext += (target_ext - w.ext) * 0.7;
            let speed = if f.x != 0 { -n.rpm as f64 } else { n.rpm as f64 };
            let rpt = speed * std::f64::consts::TAU / 60.0 / 20.0 * (15.0 - n.brake as f64) / 15.0;
            let attempted = w.angvel + (rpt - w.angvel) * 0.2;
            if lifted {
                w.angvel = attempted;
            } else {
                // Сколько колесо прокатилось за тик; на скользком — проскальзывает.
                let mut delta = -trans / radius;
                let fr = n.friction as f64;
                if fr < 1.0 {
                    delta = attempted + (delta - attempted) * fr;
                }
                w.angvel = delta;
            }
            w.angle += w.angvel;
            if n.body != 0 && logs() {
                eprintln!("WHEEL {} {} {} ray {:.4} server {:.4} trans {:.4} angvel {:.4}", n.x, n.y, n.z, ray, n.ray, trans, w.angvel);
            }
        }
    });
}

/// Сдвиги кадра для отрисовки: аффинное отображение 3×3 + перенос (в блоках).
#[derive(Clone, Copy)]
struct Aff {
    m: [DVec3; 3],
    t: DVec3,
}

impl Aff {
    fn apply(&self, p: DVec3) -> DVec3 {
        self.t + self.m[0] * p.x + self.m[1] * p.y + self.m[2] * p.z
    }
    fn translate(&mut self, v: DVec3) {
        self.t = self.apply(v);
    }
    /// Поворот на `rad` вокруг оси `axis` (0 x, 1 y, 2 z) через начало, против часовой с конца оси.
    fn rotate(&mut self, axis: usize, rad: f64) {
        if rad == 0.0 {
            return;
        }
        let q = DQuat::from_axis_angle([DVec3::X, DVec3::Y, DVec3::Z][axis], rad);
        let cols = [q * DVec3::X, q * DVec3::Y, q * DVec3::Z];
        let old = self.m;
        for (i, c) in cols.iter().enumerate() {
            self.m[i] = old[0] * c.x + old[1] * c.y + old[2] * c.z;
        }
    }
    fn rotate_about(&mut self, axis: usize, rad: f64, p: DVec3) {
        self.translate(p);
        self.rotate(axis, rad);
        self.translate(-p);
    }
    fn scale(&mut self, s: DVec3) {
        self.m[0] *= s.x;
        self.m[1] *= s.y;
        self.m[2] *= s.z;
    }
    fn instance(&self, light: mod_api::LightCoords, tint: u32) -> mod_api::ModelInstance {
        let mut tr = [0.0f32; 12];
        for i in 0..3 {
            for j in 0..3 {
                tr[i * 4 + j] = self.m[j][i] as f32;
            }
        }
        mod_api::ModelInstance::new(self.t.to_array(), tr, tint, light, mod_api::Overlay::NONE)
    }
}

fn light_at(host: &dyn ClientHost, p: DVec3) -> mod_api::LightCoords {
    let Some(level) = host.local_player().and_then(|pl| pl.entity().level(host)) else { return mod_api::LightCoords::FULL_BRIGHT };
    let q = p.floor().as_ivec3().to_array();
    let block = level.brightness(host, mod_api::LightLayer::Block, q).unwrap_or(15).clamp(0, 15) as u8;
    let sky = level.brightness(host, mod_api::LightLayer::Sky, q).unwrap_or(15).clamp(0, 15) as u8;
    mod_api::LightCoords::new(block, sky).unwrap_or(mod_api::LightCoords::FULL_BRIGHT)
}

/// Цвет провода редстоуна силы `f` (0..1), 0xAARRGGBB.
fn redstone(f: f64) -> u32 {
    let r = f * 0.6 + if f > 0.0 { 0.4 } else { 0.3 };
    let g = (f * f * 0.7 - 0.5).clamp(0.0, 1.0);
    let b = (f * f * 0.6 - 0.7).clamp(0.0, 1.0);
    let c = |x: f64| ((x.clamp(0.0, 1.0) * 255.0) as u32) & 0xFF;
    0xFF00_0000 | (c(r) << 16) | (c(g) << 8) | c(b)
}

/// Мировой проход: подвеска, колесо и диоды всех креплений (`WheelMountRenderer`).
pub fn draw_world(host: &dyn ClientHost, draw: &mut dyn WorldDrawContext, partial: f32) {
    let wheels: Vec<Seen> = with_client(|c| c.wheels.values().cloned().collect());
    let p = partial as f64;
    let lerp = |a: f64, b: f64| a + (b - a) * p;
    if logs() {
        eprintln!("WHEELFRAME {} tires {}", wheels.len(), wheels.iter().filter(|w| w.net.tire != 0).count());
    }
    let mut lots: std::collections::BTreeMap<&str, Vec<mod_api::ModelInstance>> = std::collections::BTreeMap::new();
    for w in wheels {
        let n = &w.net;
        // The pose of this very frame, like the blocks around the wheel.
        let (origin, axes) = match crate::client::frame_pose(n.body as u64, p) {
            _ if n.body == 0 => (DVec3::ZERO, [DVec3::X, DVec3::Y, DVec3::Z]),
            Some(pose) => (pose.origin, [pose.rotation * DVec3::X, pose.rotation * DVec3::Y, pose.rotation * DVec3::Z]),
            None => {
                if logs() { eprintln!("WHEELDRAW no pose"); }
                continue;
            }
        };
        if logs() && let Some(old) = crate::client::body_pose(n.body as u64) {
            eprintln!("WHEELDRAW {} {} {} off {:.4}", n.x, n.y, n.z, old.origin.distance(origin));
        }
        let pos = IVec3::new(n.x, n.y, n.z);
        let f = FACES[(n.facing as usize).min(3)];
        let base = Aff { m: axes, t: origin + axes[0] * pos.x as f64 + axes[1] * pos.y as f64 + axes[2] * pos.z as f64 };
        let light = light_at(host, base.apply((f.as_dvec3()) + 0.5));
        let mut out: Vec<(&str, Aff, u32)> = Vec::new();

        // Модели нарисованы для facing=north (колесо к −Z); `direction` — противоположная.
        let dir = -f;
        // AngleHelper.horizontalAngle: юг 0, запад −90, север 180, восток 90.
        let yrot = match (dir.x, dir.z) {
            (0, 1) => 0.0f64,
            (-1, _) => -90.0,
            (0, -1) => 180.0,
            _ => 90.0,
        };
        let mut ms = base;
        ms.rotate_about(1, yrot.to_radians(), DVec3::splat(0.5));

        let wheel_pivot_hor = 10.0 / 16.0;
        let spring_wheel_hor = 12.0 / 16.0;
        let spring_wheel_ver = -2.0 / 16.0;
        let hor = 22.0 / 16.0;
        let ver = -lerp(w.last_ext, w.ext);
        let tele_ver = -6.0 / 16.0;
        let spring_hor = 7.0 / 16.0;
        let spring_ver = 7.0 / 16.0;
        let tele = DVec3::new(0.0, ver - tele_ver, hor - wheel_pivot_hor);
        let tele_angle = tele.y.atan2(tele.z);
        let tele_dist = (tele.y * tele.y + tele.z * tele.z).sqrt();
        let spring = DVec3::new(0.0, ver - spring_wheel_ver - spring_ver, hor - spring_wheel_hor - spring_hor);
        let spring_angle = spring.y.atan2(spring.z);
        let spring_dist = (spring.y * spring.y + spring.z * spring.z).sqrt();

        // Телескоп.
        let mut t = ms;
        t.translate(DVec3::new(0.0, -6.0 / 16.0, 0.0));
        t.rotate_about(0, tele_angle, DVec3::splat(0.5));
        out.push(("offroad:block/wheel_mount/tele_outer", t, 0xFFFF_FFFF));
        t.translate(DVec3::new(0.0, 0.0, -(tele_dist - 1.0)));
        out.push(("offroad:block/wheel_mount/tele_inner", t, 0xFFFF_FFFF));

        // Ступица и колесо.
        let mut m = ms;
        m.translate(DVec3::new(0.0, ver, 26.0 / 16.0 - hor));
        m.translate(DVec3::splat(0.5));
        m.rotate_about(1, lerp(w.last_yaw, w.yaw), DVec3::new(0.0, 0.0, -hor + 6.0 / 16.0));
        m.translate(DVec3::splat(-0.5));
        out.push(("offroad:block/wheel_mount/mount", m, 0xFFFF_FFFF));
        if let Some(tire) = tire(n.tire) {
            m.translate(DVec3::splat(0.5));
            m.translate(DVec3::new(0.0, 0.0, -26.0 / 16.0));
            let positive = dir.x + dir.z > 0;
            let sign = -lerp(w.last_angle, w.angle) * if positive { 1.0 } else { -1.0 } * if dir.x != 0 { 1.0 } else { -1.0 };
            m.rotate(2, sign);
            m.rotate(0, (tire.3 as f64).to_radians());
            // Предмет рисуется с середины (`ItemRenderer`: −0.5 по всем осям).
            m.translate(DVec3::splat(-0.5));
            out.push((tire.2, m, 0xFFFF_FFFF));
        }

        // Пружина.
        let mut s = ms;
        let pivot = DVec3::new(0.5, 0.5 + spring_ver, 0.5 - spring_hor);
        s.rotate_about(0, spring_angle + std::f64::consts::FRAC_PI_2, pivot);
        out.push(("offroad:block/wheel_mount/spring_upper", s, 0xFFFF_FFFF));
        let span = spring_dist - 4.0 / 16.0;
        let mut mid = s;
        mid.translate(DVec3::new(0.0, 13.0 / 16.0, 0.0));
        mid.scale(DVec3::new(1.0, span / (14.0 / 16.0), 1.0));
        mid.translate(DVec3::new(0.0, -13.0 / 16.0, 0.0));
        out.push(("offroad:block/wheel_mount/spring_middle", mid, 0xFFFF_FFFF));
        let mut low = s;
        low.translate(DVec3::new(0.0, -(span - 14.0 / 16.0), 0.0));
        out.push(("offroad:block/wheel_mount/spring_lower", low, 0xFFFF_FFFF));

        // Диоды руля.
        out.push(("offroad:block/wheel_mount/diode_left", ms, redstone(n.left as f64 / 15.0)));
        out.push(("offroad:block/wheel_mount/diode_right", ms, redstone(n.right as f64 / 15.0)));

        for (name, a, tint) in out {
            lots.entry(name).or_default().push(a.instance(light, tint));
        }
    }
    for (name, lot) in lots {
        let done = crate::create::model_ref(name).map(|model| draw.draw_model_instances(model, &lot));
        if logs() && !matches!(done, Some(Ok(()))) {
            eprintln!("WHEELREFUSED {name} {done:?}");
        }
    }
}

pub(crate) fn placement_state(name: &str, c: &mod_api::PlacementContext, preferred: Option<IVec3>) -> String {
    // `WheelMountBlock.getStateForPlacement`: от вала соседа — колесо от него; иначе к
    // игроку (с Shift — от игрока).
    let mut look = mech::look_vec(c.yaw, 0.0);
    look.y = 0.0;
    let horiz = mech::nearest_dir(look);
    let crouch = c.sneaking;
    let f = match preferred {
        Some(p) if !crouch => -p,
        _ if crouch => horiz,
        _ => -horiz,
    };
    format!("{}[facing={}]", kinetics::block_of(name), facing_name(f))
}

/// Шина (`TireItem.useOn`): по чему-то кроме передней грани крепления — красная подсказка
/// над хотбаром (крепление само забирает свой клик раньше).
struct TireItem;

#[mod_api::horizon_part]
impl mod_api::ItemPart for TireItem {
    fn use_on(&self, host: mod_api::HostSide, e: &mut mod_api::UseOnEvent<'_>) -> Option<InteractionResult> {
        let mod_api::HostSide::Server(host) = host else { return None };
        let player = host.player(e.player)?;
        let mut style = mod_api::text::TextStyle::default();
        style.color = Some("#FF7171".into());
        let line = mod_api::Text::translate("item.offroad.tire.placement_error", Vec::new()).with_style(style);
        let _ = player.action_bar(host, line);
        None
    }
}

pub(crate) fn register(r: &mut dyn mod_api::Registrar) {
    for t in TIRES.iter().filter(|t| t.0.starts_with("offroad:")) {
        let item = r.item_key(t.0);
        r.item_part(item, TireItem);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn axes_and_tires() {
        let (side, roll) = wheel_axes(IVec3::X, 0.0);
        assert_eq!(side, DVec3::X);
        assert_eq!(roll, DVec3::Z);
        assert_eq!(tire_index("offroad:tire"), 2);
        assert_eq!(tire_index("minecraft:stone"), 0);
        assert!((tire(4).unwrap().1 - 2.0).abs() < 1e-9);
        assert_eq!(clockwise(IVec3::NEG_Z), IVec3::X);
        assert!(takes_click("offroad:wheel_mount[facing=east]", IVec3::X, ""));
        assert!(!takes_click("offroad:wheel_mount[facing=east]", IVec3::Y, ""));
        assert!(!takes_click("offroad:wheel_mount[facing=east]", IVec3::X, "minecraft:stone"));
    }
}
