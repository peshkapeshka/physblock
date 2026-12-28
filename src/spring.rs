//! Create Simulated (MIT) — SpringBlock, SpringBlockEntity, SpringItem, SpringItemHandler,
//! PlaceSpringPacket, SpringRenderer. Пружина между двумя гранями: держит тела на своей длине.
use super::*;
use createui::UiMsg;
use mod_api::{BlockEntityPart, BlockPart, Compound, Registrar, Tag};
use rapier3d_f64::glamx::{DMat3, DQuat};
use std::sync::{LazyLock, Mutex, OnceLock};

pub(crate) const ID: &str = "simulated:spring";
const LIME: u32 = 0x9E_DE73;
const RED: u32 = 0xFF_7171;
/// `SimColors.STRESSED_RED`
const STRESSED: [f32; 3] = [235.0, 50.0, 48.0];
/// `TIME_TO_SNAP`
const SNAP: f64 = 0.75;
/// Сколько тиков помнить, куда переехали блоки постройки.
const MOVING: u32 = 100;

pub(crate) fn facing_of(state: &str) -> IVec3 {
    kinetics::prop(state, "facing").and_then(crate::machines::facing_vec).unwrap_or(IVec3::Y)
}

/// Во сколько раз крепче средней.
fn strength(state: &str) -> f64 {
    match kinetics::prop(state, "size") {
        Some("large") => 8.0,
        Some("small") => 0.5,
        _ => 1.0,
    }
}

pub(crate) fn block_face(v: IVec3) -> mod_api::BlockFace {
    use mod_api::BlockFace::*;
    match (v.x, v.y, v.z) {
        (1, ..) => East,
        (-1, ..) => West,
        (_, 1, _) => Up,
        (_, -1, _) => Down,
        (_, _, 1) => South,
        _ => North,
    }
}

/// `getCenter`: середина витков у основания.
fn center(cell: IVec3, facing: IVec3) -> DVec3 {
    cell.as_dvec3() + 0.5 - facing.as_dvec3() * 0.25
}

/// Что хранит блок-сущность.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Data {
    controller: bool,
    length: f64,
    goal: Option<IVec3>,
}

pub(crate) fn pack(p: IVec3) -> i64 {
    (p.x as i64 & 0x3FF_FFFF) << 38 | (p.z as i64 & 0x3FF_FFFF) << 12 | p.y as i64 & 0xFFF
}

pub(crate) fn unpack(v: i64) -> IVec3 {
    IVec3::new((v >> 38) as i32, (v << 52 >> 52) as i32, (v << 26 >> 38) as i32)
}

impl Data {
    fn read(c: &Compound) -> Data {
        Data {
            controller: matches!(c.get(&"Controller".into()), Some(Tag::Byte(1))),
            length: match c.get(&"DesiredLength".into()) {
                Some(Tag::Double(v)) => f64::from_bits(*v),
                _ => 0.0,
            },
            goal: match c.get(&"Goal".into()) {
                Some(Tag::Long(v)) => Some(unpack(*v)),
                _ => None,
            },
        }
    }

    fn write(self, c: &mut Compound) {
        c.insert("Controller".into(), Tag::Byte(self.controller as i8));
        c.insert("DesiredLength".into(), Tag::Double(self.length.to_bits()));
        match self.goal {
            Some(g) => _ = c.insert("Goal".into(), Tag::Long(pack(g))),
            None => _ = c.remove(&"Goal".into()),
        }
    }
}

// ───────────────────────── сервер ─────────────────────────

#[derive(Clone, Copy, Debug)]
struct Live {
    data: Data,
    facing: IVec3,
    strength: f64,
    missing: u32,
    snapping: f64,
}

/// Конец пружины для физики: точка крепления, середина клетки и направление — в сетке тела.
#[derive(Clone, Copy, Debug)]
struct End {
    body: Option<u64>,
    cell: IVec3,
    center: DVec3,
    middle: DVec3,
    facing: DVec3,
}

#[derive(Clone, Copy, Debug)]
struct Pair {
    /// Тот, чья блок-сущность считает силы (`sable$physicsTick`); он всегда на теле.
    own: End,
    other: End,
    length: f64,
    strength: f64,
}

#[derive(Default)]
struct Server {
    springs: HashMap<(String, IVec3), Live>,
    active: HashMap<String, Vec<Pair>>,
    /// Старая клетка пружины → новая и сколько это ещё помнить.
    moved: HashMap<(String, IVec3), (IVec3, u32)>,
}

static SERVER: LazyLock<Mutex<Server>> = LazyLock::new(Default::default);

fn with<R>(f: impl FnOnce(&mut Server) -> R) -> R {
    f(&mut SERVER.lock().unwrap_or_else(|e| e.into_inner()))
}

pub(crate) fn clear_server() {
    with(|s| *s = Server::default());
}

/// Собрать пары перед шагом физики.
fn prepare(b: &mut crate::api::bodies::Bodies<'_>) {
    let dim = b.dimension.to_owned();
    let list: Vec<(IVec3, Live)> = with(|s| {
        s.moved.retain(|(d, _), (_, left)| *d != dim || { *left = left.saturating_sub(1); *left > 0 });
        s.springs.iter().filter(|((d, _), _)| *d == dim).map(|((_, p), l)| (*p, *l)).collect()
    });
    let end = |p: IVec3, facing: IVec3| {
        let (body, cell) = match bearing::parent_of(b.world, p, 0) {
            Some((id, base)) => (Some(id), p - base),
            None if plot::in_area(p.x, p.z) => return None,
            None => (None, p),
        };
        Some(End { body, cell: p, center: center(cell, facing), middle: cell.as_dvec3() + 0.5, facing: facing.as_dvec3() })
    };
    let mut pairs = Vec::new();
    for (p, l) in &list {
        let Some((q, o)) = l.data.goal.and_then(|g| list.iter().find(|(q, _)| *q == g)) else { continue };
        if l.missing != 0 {
            continue;
        }
        let (Some(own), Some(other)) = (end(*p, l.facing), end(*q, o.facing)) else { continue };
        // Два тела — считает хозяин; тело и мир — конец на теле; одно тело — никто.
        if own.body.is_none() || own.body == other.body || (other.body.is_some() && !l.data.controller) {
            continue;
        }
        let length = if l.data.controller { l.data.length } else { o.data.length };
        pairs.push(Pair { own, other, length, strength: l.strength });
    }
    with(|s| s.active.insert(dim, pairs));
}

/// `getClampingFactor`: торможение не разворачивает скорость `v`.
fn clamping(v: DVec3, change: DVec3) -> f64 {
    let (a, b) = (-v.dot(change), v.length_squared());
    if a < 0.0 {
        0.0
    } else if 10.0 * a < b {
        1.0
    } else if b < 1e-10 {
        b / (a + 1e-10)
    } else {
        b * (1.0 - (-a / b).exp()) / a
    }
}

/// Обратный тензор инерции на вектор; `along(dir)` — его значение вдоль единичного `dir`.
fn spin_change(along: &dyn Fn(DVec3) -> f64, torque: DVec3) -> DVec3 {
    let q = |v: DVec3| along(v) * v.length_squared();
    let axis = [DVec3::X, DVec3::Y, DVec3::Z];
    let own = axis.map(q);
    let mixed = |i: usize, j: usize| (q(axis[i] + axis[j]) - own[i] - own[j]) / 2.0;
    let (xy, xz, yz) = (mixed(0, 1), mixed(0, 2), mixed(1, 2));
    DMat3::from_cols(DVec3::new(own[0], xy, xz), DVec3::new(xy, own[1], yz), DVec3::new(xz, yz, own[2])) * torque
}

/// `applyLocalDamping`: импульс и закрутка торможения (в осях мира).
fn damping(scene: &physics::Scene, body: u64, at: DVec3, force: DVec3, torque: DVec3, dt: f64) -> Option<(DVec3, DVec3)> {
    let com = scene.pose(body)?.com_world();
    let mass = scene.mass(body) / physics::SABLE_MASS;
    let torque = torque + (at - com).cross(force);
    let inverse = |d: DVec3| scene.inverse_inertia(body, d) * physics::SABLE_MASS;
    let push = clamping(scene.linvel(body), force / mass.max(1e-9) * dt) * dt;
    let turn = clamping(scene.angvel(body), spin_change(&inverse, torque) * dt) * dt;
    Some((force * push, torque * turn))
}

/// `SpringBlockEntity.sable$physicsTick` — в каждом подшаге.
pub(crate) fn physics_substep(scene: &mut physics::Scene, dim: &str, dt: f64) {
    let list = with(|s| s.active.get(dim).cloned()).unwrap_or_default();
    for pair in list {
        let Some(body) = pair.own.body else { continue };
        let Some(own) = scene.pose(body) else { continue };
        let pose = match pair.other.body {
            Some(id) => match scene.pose(id) {
                Some(p) => Some(p),
                None => continue,
            },
            None => None,
        };
        let shown = |p: DVec3| pose.as_ref().map_or(p, |f| f.to_world(p));
        // Сила считается до середины клетки другого конца, а приложена к его основанию.
        let (from, to, to_center) = (own.to_world(pair.own.center), shown(pair.other.middle), shown(pair.other.center));
        let snap = from.distance(to) > snapping(pair.length);
        with(|s| {
            if let Some(l) = s.springs.get_mut(&(dim.to_owned(), pair.own.cell)) {
                l.snapping = if snap { l.snapping + dt } else { 0.0 };
            }
        });
        let speed = |b: Option<u64>, at: DVec3| b.map_or(DVec3::ZERO, |b| scene.point_velocity(b, at));
        let spin = |b: Option<u64>| b.map_or(DVec3::ZERO, |b| scene.angvel(b));
        let near = own.rotation * pair.own.facing;
        let far = pose.as_ref().map_or(pair.other.facing, |f| f.rotation * pair.other.facing);
        let p = pull(from, to, near, far, pair.length, speed(pair.own.body, from) - speed(pair.other.body, to_center), spin(pair.own.body) - spin(pair.other.body), pair.strength);
        for (id, at, sign) in [(Some(body), from, 1.0), (pair.other.body, to_center, -1.0)] {
            let Some(id) = id else { continue };
            let Some((linear, angular)) = damping(scene, id, at, p.drag * sign, p.brake * sign, dt) else { continue };
            let com = scene.pose(id).map_or(at, |f| f.com_world());
            scene.apply_impulse(id, linear * physics::SABLE_MASS, com);
            scene.apply_angular_impulse(id, (angular + p.torque * dt * sign) * physics::SABLE_MASS);
            scene.apply_impulse(id, p.force * dt * sign * physics::SABLE_MASS, at);
        }
    }
}

/// `getSnappingDistance`
fn snapping(length: f64) -> f64 {
    length * 4.0 + 2.0
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Pull {
    force: DVec3,
    torque: DVec3,
    drag: DVec3,
    brake: DVec3,
}

/// Силы на свой конец: пружина, выпрямление и торможение.
#[allow(clippy::too_many_arguments)]
fn pull(from: DVec3, to: DVec3, near: DVec3, far: DVec3, length: f64, speed: DVec3, spin: DVec3, strength: f64) -> Pull {
    let axis = near.lerp(-far, 0.5);
    let goal = from.lerp(to, 0.5) - axis * ((length - 0.75) / 2.0);
    let along = if axis.length_squared() > 0.0 {
        let a = axis.normalize();
        a * a.dot(spin)
    } else {
        spin
    };
    let brake = if axis.length_squared() > 0.0 { along * -2.0 } else { DVec3::ZERO };
    Pull { force: (goal - from) * 145.0 * strength, torque: near.cross(-far) * 20.0 * strength, drag: speed * -4.5 * strength, brake: brake * strength }
}

fn note(host: &mut dyn ServerHost, p: PlayerRef, key: &str, length: f64, rgb: u32) {
    let mut line = mod_api::Text::translate(format!("simulated.spring.{key}"), vec![mod_api::Text::literal(format!("{length:.2}"))]);
    line.style.color = Some(format!("#{rgb:06x}"));
    let _ = p.action_bar(host, line);
}

/// Середина клетки там, где её видно.
pub(crate) fn seen(world: &LevelWorld, p: IVec3) -> Option<DVec3> {
    let c = p.as_dvec3() + 0.5;
    if !plot::in_area(p.x, p.z) {
        return Some(c);
    }
    let (id, base) = bearing::parent_of(world, p, 0).or_else(|| {
        let slot = plot::slot_of(p);
        world.subs.iter().find_map(|(id, s)| s.plot.filter(|b| s.plot_ready && plot::slot_of(*b) == slot).map(|b| (*id, b)))
    })?;
    Some(world.scene.pose(id)?.to_world(c - base.as_dvec3()))
}

/// `tryChangeLengthOrError`: новая длина или причина отказа.
fn changed(length: f64, by: f64, squared: f64) -> Result<f64, &'static str> {
    if by > 0.0 && length >= 9.0 {
        return Err("max_length");
    }
    if by < 0.0 && length <= 1.0 {
        return Err("min_length");
    }
    let new = ((length + by).clamp(1.0, 9.0) / 0.25).round() * 0.25;
    let apart = squared + 1.0;
    if by < 0.0 && apart > new * new * 4.0 {
        return Err("too_stretched");
    }
    if by > 0.0 && apart < new * new / 4.0 {
        return Err("too_compressed");
    }
    Ok(new)
}

pub(crate) fn side(code: i32) -> IVec3 {
    [IVec3::NEG_Y, IVec3::Y, IVec3::NEG_Z, IVec3::Z, IVec3::NEG_X, IVec3::X][code.rem_euclid(6) as usize]
}

pub(crate) fn side_code(v: IVec3) -> i32 {
    (0..6).find(|c| side(*c) == v).unwrap_or(1)
}

/// Клик пружиной: `m.state` пусто — поставить (`PlaceSpringPacket`), иначе изменить длину.
pub(crate) fn from_player(host: &mut dyn ServerHost, world: &LevelWorld, level: LevelRef, p: PlayerRef, m: &UiMsg) {
    let hand = if m.value / 36 == 1 { Hand::Off } else { Hand::Main };
    let living = mod_api::LivingRef::new(p.entity());
    let Some(stack) = living.hand_item(&*host, hand).filter(|s| s.count() > 0 && s.item().id(&*host) == ID) else { return };
    if p.is_spectator(&*host) != Some(false) || p.may_build(&*host) != Some(true) {
        return;
    }
    let Some(eye) = p.entity().eye_position(&*host).map(v3) else { return };
    let reach = living.attribute_value(&*host, "minecraft:block_interaction_range").unwrap_or(4.5) + 4.0;
    if !m.state.is_empty() {
        let pos = m.pos();
        if seen(world, pos).is_some_and(|c| c.distance(eye) <= reach + 1.0) {
            adjust(host, world, level, p, pos, if m.state == "-" { -0.25 } else { 0.25 });
        }
        return;
    }
    let (near, far) = (side(m.value % 6), side(m.value / 6 % 6));
    let (a, b) = (m.pos() + near, m.other() + far);
    let (Some(from), Some(to)) = (seen(world, a), seen(world, b)) else { return };
    let apart = from.distance_squared(to);
    if to.distance(eye) > reach + 1.0 || apart > 100.0 || a == b {
        return;
    }
    let free = |q: IVec3| level.block_state(&*host, q.to_array()).is_some_and(|s| host.block_states().replaceable(s) == Some(true));
    if !free(a) || !free(b) {
        return;
    }
    let length = (apart.sqrt() + 1.0).clamp(1.0, 9.0);
    let mut placed = Vec::new();
    for (at, facing, goal, controller) in [(a, near, b, true), (b, far, a, false)] {
        let (axis, sign) = kinetics::axis_sign(facing);
        let state = format!("{ID}[facing={},size=medium]", mech::facing_name(axis, sign));
        let done = host.block_state_id(&state).is_some_and(|s| level.set_block(host, at.to_array(), s, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS).is_ok());
        let Some(be) = host.block_entity(level, at.to_array()).filter(|_| done) else { break };
        let mut c = Compound::new();
        Data { controller, length, goal: Some(goal) }.write(&mut c);
        let _ = be.merge_data(host, c);
        host.block_entity_sync(at.to_array());
        placed.push(at);
    }
    if placed.len() < 2 {
        for q in placed {
            let _ = level.destroy_block(host, q.to_array(), true, None, false);
        }
        return;
    }
    let _ = p.award_stat(host, mod_api::StatType::Used, ID, 1);
    if p.is_creative(&*host) != Some(true) {
        let _ = living.set_hand_item(host, hand, stack.shrink(1));
    }
}

/// `SpringBlock.tryAdjustSpring`
fn adjust(host: &mut dyn ServerHost, world: &LevelWorld, level: LevelRef, p: PlayerRef, pos: IVec3, by: f64) {
    if kinetics::block_of(&crate::transport::state_at(&*host, level, pos)) != ID {
        return;
    }
    let Some(be) = host.block_entity(level, pos.to_array()) else { return };
    let mut data = Data::read(&be.data(&*host).unwrap_or_default());
    let Some(goal) = data.goal else { return };
    let (Some(a), Some(b)) = (seen(world, pos), seen(world, goal)) else { return };
    match changed(data.length, by, a.distance_squared(b)) {
        Err(why) => note(host, p, why, data.length, RED),
        Ok(length) => {
            data.length = length;
            for (q, be) in [(pos, Some(be)), (goal, host.block_entity(level, goal.to_array()))] {
                if let Some(be) = be.filter(|_| kinetics::block_of(&crate::transport::state_at(&*host, level, q)) == ID) {
                    let mut c = Compound::new();
                    c.insert("DesiredLength".into(), Tag::Double(length.to_bits()));
                    let _ = be.merge_data(host, c);
                    host.block_entity_sync(q.to_array());
                }
            }
            note(host, p, "new_length", length, LIME);
        }
    }
}

/// `onWrenched`: оба конца становятся следующего размера.
fn wrenched(host: &mut dyn ServerHost, u: &crate::api::wrench::WrenchUse<'_>) -> bool {
    let next = match u.state.get("size") {
        Some("small") => "medium",
        Some("medium") => "large",
        _ => "small",
    };
    let goal = host.block_entity(u.level, u.pos).and_then(|be| Data::read(&be.data(&*host)?).goal);
    let Some(goal) = goal else { return true };
    let other = crate::transport::state_at(&*host, u.level, goal);
    if kinetics::block_of(&other) != ID {
        return true;
    }
    for (q, s) in [(u.pos, u.state.with("size", next)), (goal.to_array(), plotsrv::with_prop(&other, "size", next))] {
        if let Some(id) = host.block_state_id(&s) {
            let _ = u.level.set_block(host, q, id, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS);
        }
    }
    let at = (IVec3::from_array(u.pos).as_dvec3() + 0.5).to_array();
    crate::sounds::play(host, u.level, "create:wrench_rotate", at, mod_api::SoundSource::Blocks, 1.0, crate::fx::rand() as f32 + 0.5);
    true
}

struct Spring;

#[mod_api::horizon_part]
impl BlockPart for Spring {
    /// `canAttach`: грань под пружиной должна быть целой.
    fn can_survive(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::CanSurviveEvent) -> Option<bool> {
        let s = level.state_string(e.state)?;
        if kinetics::block_of(&s) != ID {
            return None;
        }
        let f = facing_of(&s);
        let under = IVec3::new(e.pos.x, e.pos.y, e.pos.z) - f;
        Some(level.face_sturdy(under.to_array(), block_face(f), mod_api::SupportType::Full).unwrap_or(true))
    }

    fn update_shape(&self, level: &mut dyn mod_api::LevelTicksHost, e: &mut mod_api::UpdateShapeEvent) -> Option<mod_api::BlockState> {
        let s = level.state_string(e.state)?;
        if kinetics::block_of(&s) != ID {
            return None;
        }
        let f = facing_of(&s);
        if crate::api::vec_of(e.direction) != -f {
            return None;
        }
        let under = IVec3::new(e.pos.x, e.pos.y, e.pos.z) - f;
        if level.face_sturdy(under.to_array(), block_face(f), mod_api::SupportType::Full) == Some(false) { level.block_state_id("minecraft:air") } else { None }
    }
}

#[mod_api::horizon_part]
impl BlockEntityPart for Spring {
    fn block_entity_ticks(&self, _: &dyn Host, e: &mut mod_api::BlockEntityTicksEvent<'_>) {
        e.ticks = true;
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut mod_api::BlockEntityTickEvent<'_>) {
        *e.reply = mod_api::BlockEntityTickReply::Unchanged;
        let dim = host.dimension().to_owned();
        let Some(level) = level_of(&*host, &dim) else { return };
        let pos = IVec3::from_array(e.pos);
        let state = crate::transport::state_at(&*host, level, pos);
        if kinetics::block_of(&state) != ID {
            return;
        }
        let key = (dim.clone(), pos);
        let mut data = Data::read(&e.entity.nbt);
        let Some(goal) = data.goal else {
            // Только что поставленной пружине цель пишут в том же тике.
            with(|s| s.springs.remove(&key));
            let _ = level.destroy_block(host, e.pos, true, None, false);
            return;
        };
        let mut live = with(|s| s.springs.get(&key).copied()).unwrap_or(Live { data, facing: IVec3::Y, strength: 1.0, missing: 0, snapping: 0.0 });
        if live.snapping > SNAP {
            with(|s| s.springs.remove(&key));
            let _ = level.destroy_block(host, e.pos, true, None, false);
            return;
        }
        // Другой конец на месте и держит именно нас?
        let answers = |q: IVec3| {
            kinetics::block_of(&crate::transport::state_at(&*host, level, q)) == ID
                && host.block_entity(level, q.to_array()).and_then(|b| Data::read(&b.data(&*host)?).goal).is_some_and(|g| g == pos || with(|s| s.moved.get(&(dim.clone(), g)).is_some_and(|m| m.0 == pos)))
        };
        let mut save = false;
        if answers(goal) {
            live.missing = 0;
        } else if let Some((new, _)) = with(|s| s.moved.get(&(dim.clone(), goal)).copied()) {
            // Блоки участка появляются через несколько тиков после сборки.
            if answers(new) {
                data.goal = Some(new);
                save = true;
                live.missing = 0;
            } else {
                live.missing = 1;
            }
        } else if level.is_loaded(&*host, goal.to_array()) {
            live.missing += 1;
            // `remove`: сломанный конец уносит второй без добычи.
            if live.missing > 2 {
                with(|s| s.springs.remove(&key));
                let _ = level.destroy_block(host, e.pos, false, None, false);
                return;
            }
        } else {
            live.missing = 1;
        }
        live.data = data;
        live.facing = facing_of(&state);
        live.strength = strength(&state);
        with(|s| s.springs.insert(key, live));
        if save {
            data.write(&mut e.entity.nbt);
            *e.reply = mod_api::BlockEntityTickReply::Changed;
            host.block_entity_sync(e.pos);
        }
    }

    fn block_entity_update_tag(&self, e: &mut mod_api::BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let mut c = Compound::new();
        Data::read(&e.entity.nbt).write(&mut c);
        Some(c)
    }

    fn block_entity_client_ticks(&self, _: &dyn mod_api::ClientHost, e: &mut mod_api::BlockEntityClientTicksEvent<'_>) {
        e.ticks = true;
    }

    /// `renderLength` догоняет новую длину.
    fn block_entity_client_tick(&self, _: &mut dyn mod_api::ClientHost, e: &mut mod_api::BlockEntityClientTickEvent<'_>) {
        let goal = Data::read(&e.entity.nbt).length as f32;
        let mut all = client::LENGTHS.lock().unwrap_or_else(|e| e.into_inner());
        if all.len() > 4096 {
            all.clear();
        }
        let l = all.entry(IVec3::from_array(e.pos)).or_insert((goal, goal));
        *l = (l.1, if (goal - l.1).abs() < 1.0 / 256.0 { goal } else { l.1 + (goal - l.1) * 0.25 });
    }

    fn block_entity_render_bounding_box(&self, _: &dyn mod_api::ClientHost, e: &mut mod_api::BlockEntityRenderBoundingBoxEvent<'_>) {
        // `getRenderBoundingBox` тянется до второго конца; рвётся пружина на длине 4·9 + 2.
        *e.bounds = [-38.0, -38.0, -38.0, 39.0, 39.0, 39.0];
    }

    fn block_entity_submit(&self, host: &dyn mod_api::ClientHost, e: &mut mod_api::BlockEntitySubmitEvent<'_>) {
        client::draw_spring(host, e);
    }
}

pub(crate) fn register(r: &mut dyn Registrar) {
    let _ = client::DUST.set(r.particle_key("minecraft:dust"));
    let ty = r.block_entity_type(ID).blocks(&[ID]).build();
    if let Err(e) = r.block_entity_part(&ty, Spring) {
        eprintln!("physblock: spring not registered: {e:?}");
    }
    crate::api::contraptions::BlockRules::new().immovable().brittle().register(ID);
    crate::api::wrench::on_use(ID, wrenched);
    crate::api::bodies::on_tick(|_, b| prepare(b));
    crate::api::bodies::on_moved(|dim, map| {
        with(|s| {
            for (a, b) in map {
                let old = (dim.to_owned(), IVec3::from_array(*a));
                if s.springs.remove(&old).is_some() {
                    s.moved.insert(old, (IVec3::from_array(*b), MOVING));
                }
            }
        });
    });
}

// ───────────────────────── клиент ─────────────────────────

pub(crate) mod client {
    use super::*;
    use crate::create_outlines::{Prism, draw_prisms};
    use mod_api::{ClientHost, Text, WorldDrawContext};

    pub(super) static LENGTHS: LazyLock<Mutex<HashMap<IVec3, (f32, f32)>>> = LazyLock::new(Default::default);
    pub(crate) static DUST: OnceLock<mod_api::ParticleKey> = OnceLock::new();

    /// Грань под прицелом: тело, клетка в его сетке, клетка настоящего блока и сторона.
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub(crate) struct Spot {
        pub body: u64,
        pub cell: IVec3,
        pub real: IVec3,
        pub face: IVec3,
    }

    #[derive(Default)]
    struct St {
        /// `linkPos`, `linkDirection`
        first: Option<Spot>,
        aim: Option<(Spot, u32)>,
    }

    static ST: Mutex<St> = Mutex::new(St { first: None, aim: None });

    fn st<R>(f: impl FnOnce(&mut St) -> R) -> R {
        f(&mut ST.lock().unwrap_or_else(|e| e.into_inner()))
    }

    pub(crate) fn clear() {
        st(|s| *s = St::default());
        LENGTHS.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }

    /// `getHandOrNull`
    fn held(host: &dyn ClientHost) -> Option<Hand> {
        let living = mod_api::LivingRef::new(host.local_player()?.entity());
        [Hand::Main, Hand::Off].into_iter().find(|h| living.hand_item(host, *h).is_some_and(|s| s.item().id(host) == ID))
    }

    fn say(host: &dyn ClientHost, key: &str) {
        let mut line = Text::translate(format!("simulated.spring.{key}"), vec![]);
        line.style.color = Some(format!("#{RED:06x}"));
        SAY.lock().unwrap_or_else(|e| e.into_inner()).replace(line);
        let _ = host;
    }

    /// Клик видит игру только для чтения: надпись показывает следующий тик.
    static SAY: Mutex<Option<Text>> = Mutex::new(None);

    fn middle(s: &Spot, partial: f64) -> Option<DVec3> {
        let c = (s.cell + s.face).as_dvec3() + 0.5;
        if s.body == 0 { Some(c) } else { crate::client::frame_pose(s.body, partial).map(|p| p.to_world(c)) }
    }

    /// `testPlacementAndSendError`, `testExceedsRange`: что мешает поставить конец на `s`.
    fn wrong(host: &dyn ClientHost, s: &Spot, first: Option<&Spot>) -> Option<&'static str> {
        let level = host.local_player()?.entity().level(host)?;
        if let Some(f) = first {
            if middle(s, 1.0).zip(middle(f, 1.0)).is_none_or(|(a, b)| a.distance_squared(b) > 81.0) {
                return Some("out_of_range");
            }
            if s.real + s.face == f.real + f.face {
                return Some("same_block");
            }
        }
        let free = level.block_state(host, (s.real + s.face).to_array()).is_none_or(|b| host.block_states().replaceable(b) != Some(false));
        if !free {
            return Some("block_exists");
        }
        let holds = level.block_face_sturdy(host, s.real.to_array(), block_face(s.face), mod_api::SupportType::Center) != Some(false);
        (!holds).then_some("not_enough_support")
    }

    /// ПКМ. Some(махнуть ли рукой) — клик наш (`SpringItemHandler.onUse`, `SpringItem.useOn`).
    pub(crate) fn press_use(host: &dyn ClientHost, press: bool, with_hand: Hand, aim: Option<(Spot, &str)>, sneaking: bool) -> Option<bool> {
        let hand = held(host)?;
        let first = st(|s| s.first);
        if first.is_some() && sneaking {
            if press && with_hand == Hand::Main {
                st(|s| s.first = None);
                say(host, "connection_terminated");
            }
            return Some(press);
        }
        let (spot, state) = aim?;
        if hand != with_hand {
            return first.map(|_| false);
        }
        let code = |a: IVec3, b: IVec3| side_code(a) + side_code(b) * 6 + if hand == Hand::Off { 36 } else { 0 };
        if let Some(f) = first {
            match wrong(host, &spot, Some(&f)) {
                None => {
                    if press {
                        let mut m = UiMsg::at(createui::UI_SPRING, f.real);
                        (m.a, m.b, m.c) = (spot.real.x, spot.real.y, spot.real.z);
                        m.value = code(f.face, spot.face);
                        createui::send(m);
                        st(|s| s.first = None);
                    }
                    return Some(press);
                }
                Some(why) => {
                    if press {
                        say(host, why);
                    }
                }
            }
        }
        // `SimulatedCommonEvents.rightClickBlock`: пружиной по пружине — длина, с Shift короче.
        if kinetics::block_of(state) == ID {
            if press {
                let mut m = UiMsg::at(createui::UI_SPRING, spot.real);
                m.value = code(IVec3::Y, IVec3::Y);
                m.state = if sneaking { "-" } else { "+" }.into();
                createui::send(m);
            }
            return Some(press);
        }
        if first.is_some() {
            return None;
        }
        // Блок со своим кликом отвечает раньше предмета.
        let level = host.local_player()?.entity().level(host)?;
        if !sneaking && kinetics::parse(state).is_none() && level.block_state(host, spot.real.to_array()).is_some_and(|b| crate::is_interactive(host, b)) {
            return None;
        }
        if press {
            match wrong(host, &spot, None) {
                Some(why) => say(host, why),
                None => st(|s| s.first = Some(spot)),
            }
        }
        Some(press)
    }

    /// Рамка метки: куб 0.4, вынутый из блока на 0.65 по грани.
    fn mark(s: &Spot) -> [DVec3; 2] {
        let c = s.cell.as_dvec3() + 0.5 + s.face.as_dvec3() * 0.65;
        [c - 0.2, c + 0.2]
    }

    /// `SpringItemHandler.clientTick`
    pub(crate) fn tick(host: &mut dyn ClientHost, aim: Option<Spot>) {
        if held(&*host).is_none() && st(|s| s.first.take()).is_some() {
            say(&*host, "connection_terminated");
        }
        if let Some(line) = SAY.lock().unwrap_or_else(|e| e.into_inner()).take() {
            let _ = host.show_action_bar(line);
        }
        let first = st(|s| s.first);
        let shown = first.zip(aim).map(|(f, a)| (a, if wrong(&*host, &a, Some(&f)).is_some() { RED } else { LIME }));
        st(|s| s.aim = shown);
        let (Some(f), Some((a, rgb)), Some(key)) = (first, shown, DUST.get()) else { return };
        let point = |s: &Spot| {
            let [lo, hi] = mark(s);
            let c = (lo + hi) / 2.0;
            if s.body == 0 { Some(c) } else { crate::client::body_pose(s.body).map(|p| p.to_world(c)) }
        };
        let (Some(from), Some(to)) = (point(&f), point(&a)) else { return };
        let color = [16, 8, 0].map(|s| ((rgb >> s) & 0xFF) as f32 / 255.0);
        for _ in 0..4 {
            let at = from.lerp(to, crate::fx::rand());
            host.add_particle(&mod_api::ParticleOptions::dust(key.clone(), color, 1.0), at.to_array(), [0.0; 3]);
        }
    }

    /// Рёбра коробки `ends` в сетке того, на чём метка.
    pub(crate) fn outline(draw: &mut dyn WorldDrawContext, camera: DVec3, partial: f32, s: &Spot, ends: [DVec3; 2], rgb: u32) {
        let pose = if s.body == 0 { None } else { Some(crate::client::frame_pose(s.body, partial as f64)) };
        // Тела уже нет.
        if matches!(pose, Some(None)) {
            return;
        }
        let shown = |p: DVec3| pose.as_ref().and_then(|f| f.as_ref()).map_or(p, |f| f.to_world(p));
        let edges = (0..3).flat_map(|axis| {
            [(0, 0), (0, 1), (1, 0), (1, 1)].into_iter().map(move |(u, v)| {
                let mut from = ends[0];
                from[(axis + 1) % 3] = ends[u][(axis + 1) % 3];
                from[(axis + 2) % 3] = ends[v][(axis + 2) % 3];
                let mut to = from;
                to[axis] = ends[1][axis];
                (from, to)
            })
        });
        draw_prisms(draw, camera, edges.map(|(a, b)| Prism { a: shown(a), b: shown(b), width: 1.0 / 16.0, rgb }).collect::<Vec<_>>());
    }

    pub(crate) fn draw(draw: &mut dyn WorldDrawContext, camera: DVec3, partial: f32) {
        let (first, aim) = st(|s| (s.first, s.aim));
        for (s, rgb) in first.map(|f| (f, LIME)).into_iter().chain(aim) {
            outline(draw, camera, partial, &s, mark(&s), rgb);
        }
    }

    // ── витки ──

    /// `Direction.getRotation`
    fn rotation(f: IVec3) -> DQuat {
        use std::f64::consts::{FRAC_PI_2 as H, PI};
        let xz = |z: f64| DQuat::from_rotation_x(H) * DQuat::from_rotation_z(z);
        match (f.x, f.y, f.z) {
            (_, -1, _) => DQuat::from_rotation_x(PI),
            (_, 1, _) => DQuat::IDENTITY,
            (_, _, -1) => xz(PI),
            (_, _, 1) => DQuat::from_rotation_x(H),
            (-1, ..) => xz(H),
            _ => xz(-H),
        }
    }

    /// `generateSpline`: точки кривой Безье и направления в них.
    pub(super) fn spline(to: DVec3, near: DVec3, far: DVec3, stretch: f64) -> Vec<(DVec3, DVec3)> {
        let (a, b) = (near * stretch, to + far * stretch);
        let n = (to.length().ceil() as i32).clamp(5, 8);
        let mut out: Vec<(DVec3, DVec3)> = Vec::new();
        for i in 0..=n {
            let t = f64::from(i) / f64::from(n);
            let (p, q, r) = (a * t, a.lerp(b, t), b.lerp(to, t));
            let at = p.lerp(q, t).lerp(q.lerp(r, t), t);
            let dir = match out.last() {
                None => near,
                Some(_) if i == n => -far,
                Some(last) => (at - last.0).normalize_or(near),
            };
            out.push((at, dir));
        }
        out
    }

    /// `getUpDirection`
    pub(super) fn up_direction(facing: IVec3, to: DVec3) -> DVec3 {
        let f = facing.as_dvec3();
        let rest = to - f * to.dot(f);
        if rest.length_squared() < 1e-6 {
            return if facing.y == 0 { DVec3::Y } else { DVec3::NEG_Z };
        }
        let axis = (0..3).max_by(|a, b| rest[*a].abs().total_cmp(&rest[*b].abs())).unwrap_or(0);
        let mut out = DVec3::ZERO;
        out[axis] = -rest[axis].signum();
        out
    }

    /// На сколько довернуть витки, чтобы квадрат сечения совпал со вторым основанием.
    fn twist(own: IVec3, other: IVec3, own_turn: DQuat, other_turn: DQuat, end: DMat3) -> f64 {
        use std::f64::consts::{FRAC_PI_2, FRAC_PI_4, PI};
        let far = own_turn.conjugate() * other_turn * rotation(other);
        let mut q = rotation(own) * far.inverse() * DQuat::from_mat3(&end).normalize();
        if q.y.abs() < 1e-5 {
            q = DQuat::from_rotation_x(PI) * q;
        }
        let angle = 2.0 * (-q.y).atan2(q.w);
        ((angle + FRAC_PI_4) / FRAC_PI_2).floor() * FRAC_PI_2 - angle
    }

    pub(super) fn draw_spring(host: &dyn ClientHost, e: &mut mod_api::BlockEntitySubmitEvent<'_>) {
        let data = Data::read(&e.entity.nbt);
        let (Some(goal), Some(state)) = (data.goal.filter(|_| data.controller), host.block_state_string(e.state)) else { return };
        let Some(level) = host.local_player().and_then(|p| p.entity().level(host)) else { return };
        let there = crate::transport::state_at(host, level, goal);
        if kinetics::block_of(&there) != ID {
            return;
        }
        let pos = IVec3::from_array(e.pos);
        let partial = e.draw.partial();
        let ((body, cell), (far_body, far_cell)) = (kinetics::client_key(pos), kinetics::client_key(goal));
        let pose = |id: u64| if id == 0 { Some(None) } else { crate::client::frame_pose(id, partial as f64).map(Some) };
        let (Some(own), Some(other)) = (pose(body), pose(far_body)) else { return };
        let (facing, far_facing) = (facing_of(&state), facing_of(&there));
        let start = center(cell, facing);
        let (mut end, mut far) = (center(far_cell, far_facing), far_facing.as_dvec3());
        if let Some(f) = &other {
            (end, far) = (f.to_world(end), f.rotation * far);
        }
        if let Some(f) = &own {
            (end, far) = (f.to_local(end), f.rotation.inverse() * far);
        }
        let to = end - start;
        if !to.is_finite() || to.length() > 60.0 {
            return;
        }
        let near = facing.as_dvec3();
        let points = spline(to, near, far, to.length() / 5.0 + 0.25);
        let up = up_direction(facing, to);
        let arc: f64 = points.windows(2).map(|w| w[0].0.distance(w[1].0)).sum();
        let base = DMat3::from_cols(up, near, up.cross(near));
        let step = |a: DVec3, b: DVec3| DMat3::from_quat(DQuat::from_rotation_arc(a.normalize_or(near), b.normalize_or(near)));
        let last = points.windows(2).fold(base, |m, w| step(w[0].1, w[1].1) * m);
        let turn = |p: &Option<physics::BodyPose>| p.as_ref().map_or(DQuat::IDENTITY, |f| f.rotation);
        let spin = twist(facing, far_facing, turn(&own), turn(&other), last);
        let (was, now) = LENGTHS.lock().unwrap_or_else(|e| e.into_inner()).get(&pos).copied().unwrap_or((data.length as f32, data.length as f32));
        let length = f64::from(was + (now - was) * partial);
        let (sprite, width, side) = match kinetics::prop(&state, "size") {
            Some("large") => ("simulated:block/spring/large_spring", 10.0, 32.0),
            Some("small") => ("simulated:block/spring/small_spring", 6.0, 16.0),
            _ => ("simulated:block/spring/spring", 8.0, 16.0),
        };
        // Витков всегда столько же: растянутая пружина тянет и текстуру.
        let ratio = (length - 0.75) / arc.max(1e-6) * 16.0 / side;
        let half = width / 32.0;
        let tint = tint(to.length(), length, kinetics::clock(partial));
        let offset = start - cell.as_dvec3();
        let mut m = base;
        let mut done = 0.0;
        for w in points.windows(2) {
            let from_up = m.x_axis;
            m = step(w[0].1, w[1].1) * m * DMat3::from_rotation_y(-spin / (points.len() - 1) as f64);
            let to_up = m.x_axis;
            let len = w[0].0.distance(w[1].0);
            segment(&mut *e.draw, sprite, Piece {
                at: [w[0].0 + offset, w[1].0 + offset],
                up: [from_up * half, to_up * half],
                left: [from_up.cross(w[0].1).normalize_or_zero() * half, to_up.cross(w[1].1).normalize_or_zero() * half],
                v: [done * ratio, (done + len) * ratio],
                u: width / side * 16.0,
                tint,
            });
            done += len;
        }
    }

    /// `getStressColor`: растянутая почти до разрыва пружина мигает красным.
    pub(super) fn tint(apart: f64, length: f64, time: f64) -> u32 {
        let snap = snapping(length);
        let from = (length - 0.75) + (snap - (length - 0.75)) * 0.7;
        if apart <= from {
            return 0xFF_FFFF;
        }
        let a = ((apart - from) / (snap - from)).clamp(0.0, 1.0) as f32 * 0.3;
        let a = a * (0.25 + 0.75 * ((time / 3.0).sin() as f32 * 0.5 + 0.5));
        STRESSED.iter().fold(0, |c, s| c << 8 | (255.0 + (s - 255.0) * a).round() as u32)
    }

    struct Piece {
        at: [DVec3; 2],
        up: [DVec3; 2],
        left: [DVec3; 2],
        v: [f64; 2],
        u: f64,
        tint: u32,
    }

    /// Границы повторов текстуры внутри `a`..`b`: атлас её не повторяет.
    pub(super) fn cuts(a: f64, b: f64) -> Vec<f64> {
        let mut out = vec![a];
        let mut k = a.floor() + 1.0;
        while k < b - 1e-6 && out.len() < 64 {
            if k > a + 1e-6 {
                out.push(k);
            }
            k += 1.0;
        }
        out.push(b);
        out
    }

    /// `renderSegment`: снаружи и изнутри трубы (у изнанки своя половина текстуры).
    fn segment(draw: &mut dyn mod_api::BlockEntityDrawContext, sprite: &str, p: Piece) {
        let span = p.v[1] - p.v[0];
        for w in cuts(p.v[0], p.v[1]).windows(2) {
            let cell = ((w[0] + w[1]) / 2.0).floor();
            let share = |v: f64| if span > 0.0 { (v - p.v[0]) / span } else { 0.0 };
            for inside in [false, true] {
                let sign = if inside { -1.0 } else { 1.0 };
                let corner = |v: f64, l: f64, u: f64| {
                    let t = share(v);
                    let q = p.at[0].lerp(p.at[1], t) + p.left[0].lerp(p.left[1], t) * l + p.up[0].lerp(p.up[1], t) * u * sign;
                    [q.x as f32, q.y as f32, q.z as f32]
                };
                // Изнутри текстура идёт в обратную сторону: v = −пройденное.
                let v = [w[0], w[1]].map(|v| ((if inside { 1.0 - (v - cell) } else { v - cell }) * 16.0) as f32);
                let u = if inside { [p.u, p.u * 2.0] } else { [0.0, p.u] }.map(|u| u as f32);
                for (a, b) in [((1.0, -1.0), (-1.0, -1.0)), ((-1.0, 1.0), (1.0, 1.0)), ((-1.0, -1.0), (-1.0, 1.0)), ((1.0, 1.0), (1.0, -1.0))] {
                    let c = [corner(w[0], a.0, a.1), corner(w[1], a.0, a.1), corner(w[1], b.0, b.1), corner(w[0], b.0, b.1)];
                    draw.quad(sprite, c, [u[0], v[0], u[1], v[1]], p.tint);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn position_packs_like_minecraft() {
        for p in [IVec3::ZERO, IVec3::new(-5, -64, 12), IVec3::new(20_000_000, 319, -29_999_999)] {
            assert_eq!(unpack(pack(p)), p);
        }
        assert_eq!(pack(IVec3::new(1, 2, 3)), 1 << 38 | 3 << 12 | 2);
    }

    #[test]
    fn length_keeps_its_bounds() {
        assert_eq!(changed(9.0, 0.25, 64.0), Err("max_length"));
        assert_eq!(changed(1.0, -0.25, 1.0), Err("min_length"));
        assert_eq!(changed(3.0, 0.25, 4.0), Ok(3.25));
        assert_eq!(changed(3.1, 0.25, 4.0), Ok(3.25));
        assert_eq!(changed(2.0, -0.25, 40.0), Err("too_stretched"));
        assert_eq!(changed(6.0, 0.25, 1.0), Err("too_compressed"));
    }

    #[test]
    fn stretched_spring_pulls_and_squeezed_one_pushes() {
        // Пол снизу, тело над ним: длина 3 — покой на 2.25 между точками.
        let p = |gap: f64| pull(DVec3::Y * gap, DVec3::ZERO, DVec3::NEG_Y, DVec3::Y, 3.0, DVec3::ZERO, DVec3::ZERO, 1.0).force.y;
        assert!(p(3.0) < 0.0 && p(1.0) > 0.0 && p(2.25).abs() < 1e-9);
        let drag = pull(DVec3::Y, DVec3::ZERO, DVec3::NEG_Y, DVec3::Y, 3.0, DVec3::Y, DVec3::Y, 8.0);
        assert_eq!((drag.drag.y, drag.brake.y), (-36.0, -16.0));
    }

    #[test]
    fn drag_never_turns_the_speed_round() {
        let v = DVec3::X * 2.0;
        assert_eq!(clamping(v, DVec3::X), 0.0);
        assert_eq!(clamping(v, DVec3::X * -0.1), 1.0);
        let big = DVec3::X * -50.0;
        assert!((v + big * clamping(v, big)).x > 0.0);
    }

    #[test]
    fn inertia_is_rebuilt_from_directions() {
        let real = DMat3::from_cols(DVec3::new(2.0, 0.3, -0.1), DVec3::new(0.3, 1.0, 0.2), DVec3::new(-0.1, 0.2, 4.0));
        let along = |d: DVec3| { let n = d.normalize(); n.dot(real * n) };
        let t = DVec3::new(1.0, -2.0, 3.0);
        assert!(spin_change(&along, t).distance(real * t) < 1e-9);
    }

    #[test]
    fn coil_runs_from_end_to_end() {
        let pts = client::spline(DVec3::Y * 4.0, DVec3::Y, DVec3::NEG_Y, 1.05);
        assert_eq!((pts.len(), pts[0], pts[5]), (6, (DVec3::ZERO, DVec3::Y), (DVec3::Y * 4.0, DVec3::Y)));
        assert_eq!(client::up_direction(IVec3::Y, DVec3::Y * 4.0), DVec3::NEG_Z);
        assert_eq!(client::up_direction(IVec3::Y, DVec3::new(2.0, 4.0, 1.0)), DVec3::NEG_X);
        assert_eq!(client::cuts(0.5, 2.2), vec![0.5, 1.0, 2.0, 2.2]);
        assert_eq!(client::tint(2.0, 3.0, 0.0), 0xFF_FFFF);
        assert_ne!(client::tint(13.9, 3.0, 5.0), 0xFF_FFFF);
    }

    #[test]
    fn sides_survive_the_packet() {
        for v in [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z] {
            assert_eq!(side(side_code(v)), v);
        }
    }
}
