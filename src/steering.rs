//! Create Simulated (MIT) — SteeringWheelBlock, SteeringWheelBlockEntity, SteeringWheelHandler,
//! SteeringWheelRenderer. Штурвал: пока его держат, мышь поворачивает колесо, а вал под ним
//! поворачивается на тот же угол со скоростью 16 об/мин (`SequenceContext` с `TURN_ANGLE`).
use super::*;
use crate::api::hold::{self, Hold};
use crate::api::kinetics::{KineticBlock, Shape, set_generated_speed, speed};
use crate::api::values::Amount;
use crate::api::{State, bodies, vec_of};
use crate::createui::{self, UiMsg};
use crate::kinetics as net;
use mod_api::{BlockEntityPart, BlockPart, ClientHost, Compound, Direction, DrawContext, InteractionResult, Registrar, Tag};
use std::sync::{LazyLock, Mutex};

pub(crate) const ID: &str = "simulated:steering_wheel";
const VALUE: &str = "ScrollValue";
const RPM: f32 = 16.0;
const MATERIAL: &str = "Material";
const DEFAULT: &str = "minecraft:spruce_planks";

macro_rules! woods {
    ($($wood:literal)*) => {
        const WOODS: &[(&str, &str)] = &[$((concat!("minecraft:", $wood, "_planks"), concat!("physblock:block/steering_wheel/", $wood))),*];
    };
}
woods!("spruce" "oak" "birch" "jungle" "acacia" "dark_oak" "mangrove" "cherry" "pale_oak" "bamboo" "crimson" "warped");

pub(crate) fn register(r: &mut dyn Registrar) {
    for (_, model) in WOODS {
        crate::api::draw::load_model(model);
    }
    let key = KineticBlock::new(ID)
        .shape(|s| Shape::one(if s.is("on_floor") { Direction::Down } else { Direction::Up }))
        .stress_capacity(16.0)
        .register(r);
    if let Err(e) = r.block_entity_part(&key, Wheel) {
        eprintln!("physblock: steering wheel not registered: {e:?}");
    }
    Amount {
        key: VALUE,
        side_key: None,
        title: "simulated.torsion_spring.angle_limit",
        row: "⟳",
        above: None,
        format: "%s°",
        min: 1,
        max: crate::api::values::Limit::Fixed(360),
        step: 1,
        default: 180,
        clipboard: "Settings",
        slot: |s, face, _| (face == [0, if s.is("on_floor") { 1 } else { -1 }, 0]).then(|| (face, [0.5, 0.5 + f64::from(face[1]) * (7.5 / 16.0), 0.5])),
    }
    .register(ID);
    crate::api::contraptions::BlockRules::new().register(ID);
    hold::register(ID, Grip);
}

fn facing(s: &State<'_>) -> IVec3 {
    s.facing().map_or(IVec3::NEG_Z, vec_of)
}

/// `directionConvert(1)`
fn sign(facing: IVec3) -> f32 {
    -facing.element_sum() as f32
}

// ───────────────────────── сервер ─────────────────────────

/// `SteeringWheelBlockEntity`
#[derive(Clone, Debug, Default, PartialEq)]
struct Steer {
    angle: f32,
    target: f32,
    /// Куда колесо повёрнуто рукой (`targetAngleToUpdate`).
    wanted: f32,
    in_use: i32,
    logical: f32,
    generated: f32,
    /// Сколько градусов валу осталось.
    limit: f64,
    held: bool,
}

impl Steer {
    /// `updateTargetAngle`
    fn aim(&mut self, to: f32, max: f32, reversed: bool) {
        let to = to.clamp(-max, max);
        if self.target == to {
            return;
        }
        self.target = to;
        let by = to - self.angle;
        if by.abs() < 0.001 && self.in_use <= 0 {
            self.generated = 0.0;
        } else if by != 0.0 {
            let rpm = RPM * by.signum();
            self.in_use = (by / (rpm * 0.3)).ceil() as i32 + 2;
            self.limit = f64::from(by.abs());
            self.logical = rpm;
            self.generated = if reversed { -rpm } else { rpm };
        }
    }

    /// Один тик; `rpm` — скорость вала сейчас.
    fn tick(&mut self, rpm: f32, max: f32, reversed: bool) {
        if self.in_use > 0 {
            if self.generated != 0.0 && rpm != 0.0 {
                let by = f64::from(self.logical * 0.3).clamp(-self.limit, self.limit);
                self.limit -= by.abs();
                self.angle += by as f32;
            }
            self.in_use -= 1;
            if self.in_use == 0 {
                self.generated = 0.0;
            }
        } else {
            self.aim(self.wanted, max, reversed);
        }
    }

    fn read(c: &Compound) -> Steer {
        let float = |k: &str| match c.get(&k.into()) {
            Some(Tag::Float(v)) => Some(f32::from_bits(*v)).filter(|v| v.is_finite()),
            _ => None,
        };
        let int = |k: &str| match c.get(&k.into()) {
            Some(Tag::Int(v)) => *v,
            _ => 0,
        };
        let turn = |k: &str| float(k).map(|v| v.clamp(-360.0, 360.0));
        let target = turn("TargetAngle").unwrap_or(0.0);
        Steer {
            angle: turn("Angle").unwrap_or(0.0),
            target,
            wanted: turn("TargetAngleToUpdate").unwrap_or(target),
            in_use: int("InUse"),
            logical: float("LogicalSpeed").unwrap_or(0.0),
            generated: float("GeneratedSpeed").unwrap_or(0.0),
            limit: f64::from(float("SequencedAngleLimit").unwrap_or(0.0)),
            held: int("Held") != 0,
        }
    }

    fn write(&self, c: &mut Compound) {
        for (k, v) in [
            ("Angle", self.angle),
            ("TargetAngle", self.target),
            ("TargetAngleToUpdate", self.wanted),
            ("LogicalSpeed", self.logical),
            ("GeneratedSpeed", self.generated),
            ("SequencedAngleLimit", self.limit as f32),
        ] {
            c.insert(k.into(), Tag::Float(v.to_bits()));
        }
        c.insert("InUse".into(), Tag::Int(self.in_use));
        c.insert("Held".into(), Tag::Int(i32::from(self.held)));
    }

    /// `getAnalogOutputSignalFrom`: спереди — держат ли штурвал, с боков — поворот в их сторону.
    /// `to` — от компаратора к штурвалу.
    fn signal(&self, facing: IVec3, to: IVec3, max: f32) -> i32 {
        if to == facing {
            return if self.held { 15 } else { 0 };
        }
        if self.angle.abs() < 0.99 {
            return 0;
        }
        let part = (self.wanted / max).clamp(-1.0, 1.0) * 15.0;
        let away = part.abs().ceil() as i32 * part.signum() as i32;
        let away = if facing.x == 1 || facing.z == 1 { -away } else { away };
        let clockwise = IVec3::new(-facing.z, 0, facing.x);
        if to == clockwise { away.max(0) } else if to == -clockwise { (-away).max(0) } else { 0 }
    }
}

/// Что знают о штурвалах сеть и компараторы.
#[derive(Clone)]
struct Live {
    steer: Steer,
    max: f32,
}

static LIVE: LazyLock<Mutex<HashMap<String, HashMap<IVec3, Live>>>> = LazyLock::new(Default::default);

pub(crate) fn clear() {
    LIVE.lock().unwrap_or_else(|e| e.into_inner()).clear();
}

/// Пределы угла для всего, что крутят штурвалы.
pub(crate) fn limits(dim: &str, nets: &[net::Net]) -> Vec<(IVec3, f64)> {
    let live = LIVE.lock().unwrap_or_else(|e| e.into_inner());
    let Some(wheels) = live.get(dim) else { return Vec::new() };
    let mut out = Vec::new();
    for (p, l) in wheels.iter().filter(|(_, l)| l.steer.in_use > 0) {
        for n in nets {
            let Some(&own) = n.cells.get(p).filter(|v| **v != 0.0) else { continue };
            out.extend(n.cells.iter().map(|(q, v)| (*q, l.steer.limit * (v / own).abs())));
        }
    }
    out
}

fn limit_of(nbt: &Compound) -> f32 {
    crate::api::values::amount(ID).map_or(180, |a| crate::api::values::stored(nbt, a, VALUE)).clamp(1, 360) as f32
}

/// `SteeringWheelPacket` и доски, поднесённые к колесу за пределами клетки.
pub(crate) fn from_player(host: &mut dyn ServerHost, level: LevelRef, p: mod_api::PlayerRef, pos: IVec3, m: &UiMsg) {
    let state = transport::state_at(&*host, level, pos);
    if net::block_of(&state) != ID {
        return;
    }
    if m.a == 2 {
        let held = mod_api::LivingRef::new(p.entity()).hand_item(&*host, mod_api::Hand::Main).filter(|s| s.count() > 0);
        if p.may_build(&*host) == Some(true)
            && let Some(planks) = held.and_then(|s| planks(&*host, &s.item().id(&*host).to_string()))
        {
            apply(host, level, pos, &planks);
        }
        return;
    }
    let Some(be) = host.block_entity(level, pos.to_array()) else { return };
    let data = be.data(&*host).unwrap_or_default();
    let mut steer = Steer::read(&data);
    let max = limit_of(&data);
    let angle = f32::from_bits(m.value as u32);
    if angle.is_finite() {
        steer.wanted = angle.clamp(-max, max);
    }
    steer.held = m.a == 0;
    if steer.held {
        crate::simulated::awards::stat(host, p, "interact_with_steering_wheel");
        crate::simulated::awards::award(host, p, "unpowered_steering");
    }
    let mut c = Compound::new();
    c.insert("TargetAngleToUpdate".into(), Tag::Float(steer.wanted.to_bits()));
    c.insert("Held".into(), Tag::Int(i32::from(steer.held)));
    let _ = be.merge_data(host, c);
    host.block_entity_sync(pos.to_array());
}

fn material(nbt: &Compound) -> String {
    match nbt.get(&MATERIAL.into()).and_then(|m| m.get("Name")) {
        Some(Tag::String(s)) => s.to_string_lossy(),
        _ => DEFAULT.to_owned(),
    }
}

/// Блок досок у предмета (`isMaterialValid` без сравнения с нынешними).
fn planks(host: &dyn mod_api::Host, item: &str) -> Option<String> {
    let block = host.item_block(host.item_key(&mod_api::Identifier::parse(item).ok()?)?)?;
    host.block_in_tag(block, "minecraft:planks").unwrap_or(false).then(|| block.id(host).to_string())
}

/// `applyMaterialIfValid`
fn apply(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, planks: &str) -> bool {
    let Some(be) = host.block_entity(level, pos.to_array()) else { return false };
    if material(&be.data(&*host).unwrap_or_default()) == planks {
        return false;
    }
    let mut name = Compound::new();
    name.insert("Name".into(), Tag::String(planks.into()));
    let mut c = Compound::new();
    c.insert(MATERIAL.into(), Tag::Compound(name));
    if be.merge_data(host, c).is_err() {
        return false;
    }
    host.block_entity_sync(pos.to_array());
    crate::fx::destroyed(host, level, pos, planks);
    true
}

/// Клиент: доски другого дерева забирает штурвал.
pub(crate) fn takes(host: &dyn mod_api::Host, level: LevelRef, pos: IVec3, state: &str, held: &str) -> bool {
    if net::block_of(state) != ID || held.is_empty() {
        return false;
    }
    let now = host.block_entity(level, pos.to_array()).and_then(|b| b.data(host)).map_or(DEFAULT.to_owned(), |d| material(&d));
    planks(host, held).is_some_and(|p| p != now)
}

/// `getStateForPlacement`
fn placement(face: IVec3, yaw: f32, pitch: f32) -> (IVec3, bool) {
    let mut ahead = mech::look_vec(yaw, 0.0);
    ahead.y = 0.0;
    let floor = match face.y {
        1 => true,
        -1 => false,
        _ => pitch >= 0.0,
    };
    (-mech::nearest_dir(ahead), floor)
}

struct Wheel;

#[mod_api::horizon_part]
impl BlockPart for Wheel {
    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<mod_api::BlockState>> {
        let c = &e.context;
        let (facing, floor) = placement(vec_of(c.face), c.yaw, c.pitch);
        let (axis, sign) = net::axis_sign(facing);
        let wet = crate::fluids::placed_in_water(level, IVec3::new(c.pos.x, c.pos.y, c.pos.z));
        level.block_state_id(&format!("{ID}[facing={},on_floor={floor},waterlogged={wet}]", mech::facing_name(axis, sign))).map(Some)
    }

    fn use_item_on(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseItemOnEvent<'_>) -> Option<InteractionResult> {
        let c = e.click;
        let pos = IVec3::from_array(c.pos);
        let level = level_of(&*host, c.dimension.key().id())?;
        if net::block_of(&transport::state_at(&*host, level, pos)) != ID {
            return None;
        }
        let player = host.player(c.player)?;
        if player.may_build(&*host) != Some(true) || player.entity().is_shift_key_down(&*host) == Some(true) {
            return None;
        }
        let planks = planks(&*host, &c.stack?.item().id(&*host).to_string())?;
        apply(host, level, pos, &planks).then_some(InteractionResult::Success)
    }

    fn has_analog_output(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::HasAnalogOutputEvent) {
        if level.state_string(e.state).is_some_and(|s| net::block_of(&s) == ID) {
            e.output = true;
        }
    }

    fn analog_output(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::AnalogOutputEvent) {
        let Some(s) = level.state_string(e.state).filter(|s| net::block_of(s) == ID) else { return };
        let live = LIVE.lock().unwrap_or_else(|e| e.into_inner());
        let found = live.get(e.dimension.key().id()).and_then(|m| m.get(&IVec3::new(e.pos.x, e.pos.y, e.pos.z)));
        e.output = found.map_or(0, |l| l.steer.signal(facing(&State::new(&s)), -vec_of(e.face), l.max));
    }
}

#[mod_api::horizon_part]
impl BlockEntityPart for Wheel {
    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut mod_api::BlockEntityTickEvent<'_>) {
        *e.reply = mod_api::BlockEntityTickReply::Unchanged;
        let dim = host.dimension().to_owned();
        let Some(level) = level_of(&*host, &dim) else { return };
        let pos = IVec3::from_array(e.pos);
        let state = transport::state_at(&*host, level, pos);
        if net::block_of(&state) != ID {
            return;
        }
        let s = State::new(&state);
        let front = facing(&s);
        let reversed = (front == IVec3::NEG_Z || front == IVec3::NEG_X) == s.is("on_floor");
        let old = Steer::read(&e.entity.nbt);
        let max = limit_of(&e.entity.nbt);
        let mut steer = old.clone();
        steer.tick(speed(&*host, e.pos), max, reversed);
        set_generated_speed(&*host, e.pos, steer.generated);
        let sides = [front, IVec3::new(-front.z, 0, front.x), IVec3::new(front.z, 0, -front.x)];
        let heard = |l: &Live| sides.map(|to| l.steer.signal(front, to, l.max));
        let live = Live { steer: steer.clone(), max };
        let now = heard(&live);
        let was = LIVE.lock().unwrap_or_else(|e| e.into_inner()).entry(dim).or_default().insert(pos, live).map(|l| heard(&l));
        if was != Some(now) && let Some(id) = host.block_state_id(&state) {
            let _ = level.update_neighbors(host, e.pos, id, mod_api::NeighbourUpdate::OutputSignal);
        }
        if steer != old {
            steer.write(&mut e.entity.nbt);
            *e.reply = mod_api::BlockEntityTickReply::Changed;
        }
    }

    fn block_entity_update_tag(&self, e: &mut mod_api::BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let mut c = Compound::new();
        for k in ["TargetAngleToUpdate", MATERIAL, VALUE, "Held"] {
            if let Some(v) = e.entity.nbt.get(&k.into()) {
                c.insert(k.into(), v.clone());
            }
        }
        Some(c)
    }

    fn block_entity_client_ticks(&self, _: &dyn mod_api::ClientHost, e: &mut mod_api::BlockEntityClientTicksEvent<'_>) {
        e.ticks = true;
    }

    fn block_entity_client_tick(&self, host: &mut dyn ClientHost, e: &mut mod_api::BlockEntityClientTickEvent<'_>) {
        let Some(state) = host.block_state_string(e.state) else { return };
        let s = State::new(&state);
        let data = host.local_player().and_then(|p| p.entity().level(&*host)).and_then(|l| host.block_entity(l, e.pos)).and_then(|b| b.data(&*host)).unwrap_or_default();
        let (wanted, max) = (Steer::read(&data).wanted, limit_of(&data));
        let front = facing(&s);
        let own = held(|h| h.as_ref().filter(|h| h.pos == e.pos).map(|h| h.angle));
        let sound = client(|c| {
            let now = c.ticks;
            let w = c.wheels.entry(e.pos).or_insert_with(|| Shown { angle: [wanted; 2], ..Shown::default() });
            (w.front, w.floor, w.seen) = (front, s.is("on_floor"), now);
            w.angle[0] = w.angle[1];
            w.angle[1] = own.unwrap_or(w.angle[1] + (wanted - w.angle[1]) * 0.25);
            let step = spoke(w.angle[1] * turned(front), max);
            let old = std::mem::replace(&mut w.spoke, Some(step)).unwrap_or(step);
            crossed(old, step)
        });
        if let Some((volume, pitch)) = sound {
            let at = bodies::shown(e.pos.map(|v| f64::from(v) + 0.5));
            createui::play(&*host, "create:cranking", DVec3::from_array(at), volume, pitch);
        }
    }

    fn block_entity_submit(&self, host: &dyn ClientHost, e: &mut mod_api::BlockEntitySubmitEvent<'_>) {
        let Some(state) = host.block_state_string(e.state) else { return };
        let s = State::new(&state);
        let front = facing(&s);
        let partial = e.draw.partial();
        let wanted = Steer::read(&e.entity.nbt).wanted;
        let angle = client(|c| c.wheels.get(&e.pos).map_or(wanted, |w| w.angle[0] + (w.angle[1] - w.angle[0]) * partial));
        let wood = material(&e.entity.nbt);
        let model = WOODS.iter().find(|w| w.0 == wood).unwrap_or(&WOODS[0]).1;
        let draw = &mut *e.draw;
        draw.push();
        // `Direction.getRotation`: верх модели — к `facing`.
        draw.rotate_about([1.0, 0.0, 0.0], 90.0, [0.5; 3]);
        draw.rotate_about([0.0, 0.0, 1.0], roll(front), [0.5; 3]);
        draw.translate([0.0, 0.40625, if s.is("on_floor") { -0.3125 } else { 0.3125 }]);
        draw.rotate_about([0.0, 1.0, 0.0], angle * turned(front), [0.5; 3]);
        create::draw_model(draw, model, &[], None);
        draw.pop();
    }
}

/// `getRenderAngle`: на север и запад — в другую сторону.
fn turned(front: IVec3) -> f32 {
    if front == IVec3::NEG_Z || front == IVec3::NEG_X { -1.0 } else { 1.0 }
}

/// Третий поворот `Direction.getRotation` стороны.
fn roll(front: IVec3) -> f32 {
    match (front.x, front.z) {
        (0, -1) => 180.0,
        (-1, _) => 90.0,
        (1, _) => -90.0,
        _ => 0.0,
    }
}

/// `tickAudio`: между какими спицами стоит колесо; у самого упора — уже за ним.
fn spoke(angle: f32, max: f32) -> i32 {
    let over = if (angle.abs() - max).abs() < 0.01 { 0.01f32.to_degrees() * angle.signum() } else { 0.0 };
    ((angle + over) / 45.0).floor() as i32
}

/// Громкость и высота щелчка, когда спица прошла мимо.
fn crossed(old: i32, new: i32) -> Option<(f32, f32)> {
    if old == new {
        return None;
    }
    let spoke = if old > new { new + 1 } else { new };
    match spoke {
        s if s == (old - new).signum() * 4 => None,
        -4 | 4 => Some((1.25, 0.85)),
        0 => Some((1.25, 0.5)),
        _ => Some((0.5, 1.25)),
    }
}

// ───────────────────────── клиент ─────────────────────────

#[derive(Default)]
struct Shown {
    /// Прошлый и нынешний тик, градусы.
    angle: [f32; 2],
    front: IVec3,
    floor: bool,
    spoke: Option<i32>,
    seen: u64,
}

#[derive(Default)]
struct Client {
    ticks: u64,
    wheels: HashMap<[i32; 3], Shown>,
    /// Штурвал, на колесо которого смотрит игрок.
    looking: Option<[i32; 3]>,
    goggles: bool,
}

static CLIENT: LazyLock<Mutex<Client>> = LazyLock::new(Default::default);

fn client<R>(f: impl FnOnce(&mut Client) -> R) -> R {
    f(&mut CLIENT.lock().unwrap_or_else(|e| e.into_inner()))
}

pub(crate) fn client_tick(host: &dyn ClientHost) {
    let goggles = createui::wears_goggles(host);
    client(|c| {
        c.ticks += 1;
        c.goggles = goggles;
        let now = c.ticks;
        c.wheels.retain(|_, w| now <= w.seen + 3);
    });
}

pub(crate) fn client_clear() {
    client(|c| *c = Client::default());
    held(|h| *h = None);
}

/// `SteeringWheelHandler`
struct Held {
    pos: [i32; 3],
    raw: f32,
    /// То же с Shift: по 45°.
    angle: f32,
    sign: f32,
    max: f32,
    changed: bool,
    snapped: bool,
    /// Поднесли доски — колесо не держат.
    planks: bool,
}

static HELD: Mutex<Option<Held>> = Mutex::new(None);

fn held<R>(f: impl FnOnce(&mut Option<Held>) -> R) -> R {
    f(&mut HELD.lock().unwrap_or_else(|e| e.into_inner()))
}

/// Пока штурвал держат, Shift не приседает (`getCrouchBlockingTicks`).
pub(crate) fn movement_input(e: &mut mod_api::MovementInputEvent) {
    if held(|h| h.as_ref().is_some_and(|h| !h.planks)) {
        e.sneak = false;
    }
}

fn message(pos: [i32; 3], a: i32, angle: f32) -> UiMsg {
    let mut m = UiMsg::at(createui::UI_STEER, IVec3::from_array(pos));
    m.a = a;
    m.value = angle.to_bits() as i32;
    m
}

/// Коробки колеса и подставки в клетке, в 1/16.
fn boxes(front: IVec3, floor: bool) -> [[DVec3; 2]; 2] {
    let up = if floor { (4.0, 22.0) } else { (-6.0, 12.0) };
    let place = |side: (f64, f64), up: (f64, f64), out: (f64, f64)| {
        let f = front.as_dvec3();
        let across = DVec3::new(f.z.abs(), 0.0, f.x.abs());
        // От задней грани клетки вперёд.
        let along = |v: f64| f * (v - 8.0);
        let (a, b) = (along(out.0) + across * (side.0 - 8.0), along(out.1) + across * (side.1 - 8.0));
        [
            (a.min(b) + 8.0 * (f.abs() + across)).with_y(up.0) / 16.0,
            (a.max(b) + 8.0 * (f.abs() + across)).with_y(up.1) / 16.0,
        ]
    };
    [place((-1.0, 17.0), up, (13.5, 15.5)), place((2.0, 14.0), (0.0, 16.0), (2.0, 12.0))]
}

/// Где луч входит в коробку, долей `d`.
fn enters(o: DVec3, d: DVec3, [min, max]: [DVec3; 2]) -> Option<f64> {
    let (mut near, mut far) = (0.0f64, 1.0f64);
    for i in 0..3 {
        if d[i].abs() < 1e-12 {
            if o[i] < min[i] || o[i] > max[i] {
                return None;
            }
            continue;
        }
        let (a, b) = ((min[i] - o[i]) / d[i], (max[i] - o[i]) / d[i]);
        near = near.max(a.min(b));
        far = far.min(a.max(b));
    }
    (near <= far).then_some(near)
}

struct Grip;

impl Hold for Grip {
    fn start(&self, host: &dyn ClientHost, pos: [i32; 3], item: &str) -> bool {
        if client(|c| c.looking) != Some(pos) {
            return false;
        }
        let Some(level) = host.local_player().and_then(|p| p.entity().level(host)) else { return false };
        let data = host.block_entity(level, pos).and_then(|b| b.data(host)).unwrap_or_default();
        let planks = planks(host, item).is_some_and(|p| p != material(&data));
        if planks {
            createui::send(message(pos, 2, 0.0));
        } else if Steer::read(&data).held {
            return false;
        }
        let Some(state) = level.block_state(host, pos).and_then(|s| host.block_state_string(s)) else { return false };
        let raw = client(|c| c.wheels.get(&pos).map_or(0.0, |w| w.angle[1]));
        held(|h| *h = Some(Held { pos, raw, angle: raw, sign: sign(facing(&State::new(&state))), max: limit_of(&data), changed: true, snapped: false, planks }));
        true
    }

    fn turn(&self, _host: &dyn ClientHost, yaw: f64, _pitch: f64) -> bool {
        held(|h| {
            let Some(h) = h.as_mut().filter(|h| !h.planks) else { return false };
            let old = h.raw;
            h.raw = (h.raw + (yaw / 10.0) as f32 * h.sign).clamp(-h.max, h.max);
            h.changed |= old != h.raw;
            true
        })
    }

    fn tick(&self, host: &dyn ClientHost, pos: [i32; 3]) -> bool {
        let snap = host.mapping("key.sneak").ok().flatten().is_some_and(|m| m.down);
        let send = held(|h| {
            let h = h.as_mut().filter(|h| !h.planks)?;
            h.angle = snapped(h.raw, h.max, snap);
            h.changed |= std::mem::replace(&mut h.snapped, snap) != snap;
            Some(std::mem::take(&mut h.changed).then_some(h.angle))
        });
        let Some(send) = send else { return false };
        if let Some(angle) = send {
            createui::send(message(pos, 0, angle));
        }
        true
    }

    fn stop(&self, _host: &dyn ClientHost, pos: [i32; 3], _released: bool) {
        if let Some(h) = held(Option::take).filter(|h| !h.planks) {
            createui::send(message(pos, 1, h.angle));
        }
    }

    /// `renderOverlay`: шкала сверху экрана — только в очках.
    fn hud(&self, draw: &mut dyn DrawContext) {
        if !client(|c| c.goggles) {
            return;
        }
        let Some((max, real)) = held(|h| h.as_ref().filter(|h| !h.planks).map(|h| (h.max, -h.sign * h.angle))) else { return };
        const IMAGE: &str = "simulated:gui/steering_wheel";
        let (x, y) = (((draw.size()[0] as i32) - WIDTH) / 2 + crate::cfg::SIM_STEERING_WHEEL_X_OFFSET.get(), 10 + crate::cfg::SIM_STEERING_WHEEL_Y_OFFSET.get());
        let dial = Dial::new(max, real);
        let mut blit = |x: i32, y: i32, [u, v, w, h]: [i32; 4]| {
            let [u, v, w, h] = [u, v, w, h].map(|v| v as f32);
            if w > 0.0 {
                draw.sprite(IMAGE, [u, v, w, h], [x as f32, y as f32, w, h], None);
            }
        };
        blit(x, y, [0, 0, WIDTH, 31]);
        for (from, wide) in dial.dead {
            blit(x + from, y, [from, 32, wide, 31]);
        }
        for at in dial.stops.into_iter().flatten() {
            blit(x + at, y + 10, [239, 0, 6, 20]);
        }
        blit(x + dial.marker, y + 11, [224, 0, 9, 18]);
        let text = format!("{}°", -real as i32);
        let left = x + dial.marker + 6 - draw.text_width(&text) as i32 / 2;
        for (dx, dy) in (-1..2).flat_map(|a| (-1..2).map(move |b| (a, b))).filter(|d| *d != (0, 0)) {
            draw.text(&text, [(left + dx) as f32, (y + dy) as f32], 0xFF2B_2117, false);
        }
        draw.text(&text, [left as f32, y as f32], 0xFF88_6539, false);
    }

    fn tip(&self, _state: &State<'_>) -> Option<&'static str> {
        client(|c| c.looking.is_some()).then_some("simulated.gui.hold_tip.hold_to_rotate")
    }

    /// `lookingAtWheel`: колесо больше клетки.
    fn grab(&self, _host: &dyn ClientHost, eye: [f64; 3], look: [f64; 3], reach: f64) -> Option<([i32; 3], f64)> {
        let (eye, look) = (DVec3::from_array(eye), DVec3::from_array(look) * reach);
        let wheels: Vec<_> = client(|c| c.wheels.iter().map(|(p, w)| (*p, boxes(w.front, w.floor))).collect());
        let mut best: Option<([i32; 3], f64)> = None;
        for (pos, [wheel, mount]) in wheels {
            let base = DVec3::from_array(pos.map(f64::from));
            let seen = |v: DVec3| DVec3::from_array(bodies::shown((base + v).to_array()));
            let zero = seen(DVec3::ZERO);
            if zero.distance(eye) > reach + 3.0 {
                continue;
            }
            let axes = [DVec3::X, DVec3::Y, DVec3::Z].map(|a| seen(a) - zero);
            let cell = |v: DVec3| DVec3::from_array(axes.map(|a| a.dot(v)));
            let (o, d) = (cell(eye - zero), cell(look));
            let Some(hit) = enters(o, d, wheel) else { continue };
            if enters(o, d, mount).is_some_and(|m| m <= hit) {
                continue;
            }
            if best.is_none_or(|b| hit * reach < b.1) {
                best = Some((pos, hit * reach));
            }
        }
        client(|c| c.looking = best.map(|b| b.0));
        best
    }

    fn outline(&self, pos: [i32; 3], partial: f32) -> Vec<([f64; 3], [f64; 3])> {
        let Some([[min, max], _]) = client(|c| c.wheels.get(&pos).map(|w| boxes(w.front, w.floor))) else { return Vec::new() };
        let corner = |i: usize| {
            let v = DVec3::from_array(std::array::from_fn(|a| f64::from(pos[a]) + if i >> a & 1 == 0 { min[a] } else { max[a] }));
            bodies::shown_frame(v.to_array(), partial)
        };
        (0..8).flat_map(|i| (0..3).filter(move |a| i >> a & 1 == 0).map(move |a| (i, i | 1 << a))).map(|(a, b)| (corner(a), corner(b))).collect()
    }
}

/// С Shift — ближайшие 45°, но не дальше упора.
fn snapped(raw: f32, max: f32, snap: bool) -> f32 {
    if snap { ((raw / 45.0 + 0.5).floor() * 45.0).clamp(-max, max) } else { raw }
}

const WIDTH: i32 = 223;

/// Шкала `renderOverlay`; всё — от её левого края.
#[derive(Debug, PartialEq)]
struct Dial {
    /// Закрашенные края, куда колесо не повернуть: начало и ширина.
    dead: [(i32, i32); 2],
    stops: [Option<i32>; 2],
    marker: i32,
}

impl Dial {
    fn new(max: f32, real: f32) -> Dial {
        let scale = 0.56f32;
        let offset = wrap(max) * scale;
        let wide = offset.abs() as i32;
        let center = 111 - 4;
        let mut dead = [(0, 0); 2];
        let mut stops = [None; 2];
        let (right, left) = ((center as f32 + offset) as i32 + 2, (center as f32 - offset) as i32 + 2);
        if max <= 180.0 {
            let from = center + wide + 8;
            dead = [(0, (center - wide + 4).max(0)), (from, (WIDTH - from).max(0))];
            stops = [Some(right), Some(left)];
        } else {
            if real <= -180.0 {
                let from = center - wide + 4;
                dead[1] = (from, (WIDTH - from).max(0));
                stops[0] = Some(right);
            }
            if real >= 180.0 {
                dead[0] = (0, (center + wide + 4).max(0));
                stops[1] = Some(left);
            }
        }
        let shown = if max <= 180.0 { real.clamp(-180.0, 180.0) } else { wrap(real) };
        Dial { dead, stops, marker: (center as f32 - shown * scale) as i32 + 1 }
    }
}

/// `wrapDegrees`
fn wrap(v: f32) -> f32 {
    let f = v % 360.0;
    if f >= 180.0 {
        f - 360.0
    } else if f <= -180.0 {
        f + 360.0
    } else {
        f
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(s: &mut Steer, ticks: usize, max: f32) {
        for _ in 0..ticks {
            let rpm = s.generated;
            s.tick(rpm, max, false);
        }
    }

    #[test]
    fn shaft_follows_the_wheel_and_stops_exactly() {
        let mut s = Steer { wanted: 90.0, ..Steer::default() };
        run(&mut s, 5, 180.0);
        assert!(s.generated == 16.0 && s.angle > 0.0 && s.angle < 90.0, "{s:?}");
        run(&mut s, 60, 180.0);
        assert!((s.angle - 90.0).abs() < 1e-3 && s.generated == 0.0, "{s:?}");
        s.wanted = -300.0;
        run(&mut s, 300, 180.0);
        assert!((s.angle + 180.0).abs() < 1e-3 && s.generated == 0.0, "{s:?}");
        // Перегруженный вал стоит.
        s.wanted = 0.0;
        for _ in 0..100 {
            s.tick(0.0, 180.0, false);
        }
        assert!((s.angle + 180.0).abs() < 1e-3);
        let mut c = Compound::new();
        s.write(&mut c);
        assert_eq!(Steer::read(&c), s);
    }

    #[test]
    fn comparators_hear_the_hand_and_each_side() {
        let s = Steer { angle: 40.0, wanted: 90.0, held: true, ..Steer::default() };
        let hear = |f: IVec3| [f, IVec3::X, IVec3::NEG_X].map(|to| s.signal(f, to, 180.0));
        assert_eq!(hear(IVec3::NEG_Z), [15, 8, 0]);
        assert_eq!(hear(IVec3::Z), [15, 8, 0]);
        assert_eq!(Steer { held: false, angle: 0.5, ..s }.signal(IVec3::NEG_Z, IVec3::X, 180.0), 0);
    }

    #[test]
    fn spokes_click_once() {
        assert_eq!((spoke(44.9, 180.0), spoke(45.1, 180.0), spoke(180.0, 180.0), spoke(-180.0, 180.0)), (0, 1, 4, -5));
        assert_eq!(crossed(0, 1), Some((0.5, 1.25)));
        assert_eq!(crossed(-1, 0), Some((1.25, 0.5)));
        assert_eq!(crossed(0, -1), Some((1.25, 0.5)));
        assert_eq!(crossed(3, 4), Some((1.25, 0.85)));
        assert_eq!(crossed(4, 3), None);
        assert_eq!((snapped(70.0, 180.0, true), snapped(170.0, 170.0, true), snapped(70.0, 180.0, false)), (90.0, 170.0, 70.0));
    }

    #[test]
    fn wheel_stands_out_in_front_of_its_mount() {
        let [wheel, mount] = boxes(IVec3::NEG_Z, true).map(|b| b.map(|v| (v * 16.0).to_array()));
        assert_eq!(wheel, [[-1.0, 4.0, 0.5], [17.0, 22.0, 2.5]]);
        assert_eq!(mount, [[2.0, 0.0, 4.0], [14.0, 16.0, 14.0]]);
        let [wheel, _] = boxes(IVec3::X, false).map(|b| b.map(|v| (v * 16.0).to_array()));
        assert_eq!(wheel, [[13.5, -6.0, -1.0], [15.5, 12.0, 17.0]]);
        assert!(enters(DVec3::new(0.5, 1.2, -2.0), DVec3::Z * 4.0, boxes(IVec3::NEG_Z, true)[0]).is_some());
        assert_eq!(placement(IVec3::Y, 0.0, 30.0), (IVec3::NEG_Z, true));
        assert_eq!(placement(IVec3::X, 0.0, -30.0), (IVec3::NEG_Z, false));
    }

    #[test]
    fn dial_marks_where_the_wheel_ends() {
        let d = Dial::new(90.0, 0.0);
        assert_eq!((d.dead, d.stops, d.marker), ([(0, 61), (165, 58)], [Some(159), Some(58)], 108));
        assert_eq!(Dial::new(360.0, 0.0).dead, [(0, 0); 2]);
        assert_eq!(wrap(270.0), -90.0);
    }
}
