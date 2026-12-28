//! Create Simulated (MIT) — TorsionSpringBlock, TorsionSpringBlockEntity, TorsionSpringRenderer,
//! TorsionSpringVisual. Вход и выход — два вала `api::kinetics` со своими сетями; пружина считает,
//! на какой угол выход может повернуться, и отдаёт этот предел его сети (`sequencer::propagate`).
use super::*;
use crate::api::kinetics::{KineticBlock, Part, Shape, client_outer_speed, directional_placement, outer_speed, set_second_speed, speed};
use crate::api::values::Amount;
use crate::api::{State, opposite, vec_of};
use crate::kinetics as net;
use mod_api::{BlockEntityPart, BlockPart, Compound, Registrar, Tag};
use std::sync::{LazyLock, Mutex};

pub(crate) const ID: &str = "simulated:torsion_spring";
const SPRING: &str = "simulated:block/torsion_spring/spring";
const VALUE: &str = "ScrollValue";
const CAPACITY: f64 = 8.0;

pub(crate) fn register(r: &mut dyn Registrar) {
    crate::api::draw::load_model(SPRING);
    let key = KineticBlock::new(ID)
        .shape(|s| Shape::one(opposite(side(s))))
        .second_shaft(|s| Shape::one(side(s)), CAPACITY)
        .stress_impact(16.0)
        .part(Part::south("create:block/shaft_half").second())
        .register(r);
    if let Err(e) = r.block_entity_part(&key, Torsion) {
        eprintln!("physblock: торсионная spring not registered: {e:?}");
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
        default: 90,
        clipboard: "Settings",
        slot: |s, face, _| {
            let (face, facing) = (IVec3::from_array(face), vec_of(s.facing()?));
            slot(facing, face).map(|c| (face.to_array(), c.to_array()))
        },
    }
    .register(ID);
}

fn side(s: &State<'_>) -> mod_api::Direction {
    s.facing().unwrap_or(mod_api::Direction::Up)
}

/// `TorsionSpringValueBox.getLocalOffset`: на боковых гранях, у основания.
fn slot(facing: IVec3, face: IVec3) -> Option<DVec3> {
    (face.dot(facing) == 0).then(|| DVec3::splat(0.5) + face.as_dvec3() * (7.5 / 16.0) - facing.as_dvec3() * 0.3125)
}

/// `TorsionSpringBlockEntity.Output`: сама пружина.
#[derive(Clone, Debug, PartialEq)]
struct Spring {
    angle: f64,
    target: f64,
    /// Последняя ненулевая скорость входа; у разворота — со знаком разворота.
    last: f32,
    /// Скорость входа в прошлом тике (`onSpeedChanged`).
    input: f32,
    generated: f32,
    queued: f32,
    /// Сколько градусов выходу осталось; меньше нуля — без предела.
    limit: f64,
    duration: i32,
    progress: i32,
    turning: bool,
}

impl Default for Spring {
    fn default() -> Self {
        Spring { angle: 0.0, target: 0.0, last: 0.0, input: 0.0, generated: 0.0, queued: 0.0, limit: -1.0, duration: -1, progress: -1, turning: false }
    }
}

impl Spring {
    /// Один тик: `out` — скорость выхода сейчас, `rpm` — входа, `cap` — сколько градусов отмерила
    /// входу последовательная передача, `value` — настроенный угол. Повернулась ли пружина.
    fn tick(&mut self, out: f32, rpm: f32, cap: Option<f64>, powered: bool, value: i32) -> bool {
        if rpm != self.input {
            self.last = if rpm != 0.0 { rpm } else { self.input };
            self.input = rpm;
        }
        self.generated = self.queued;
        let before = self.angle;
        if self.duration >= 0 && self.progress <= self.duration {
            self.progress += 1;
            let mut by = out as f64 * 0.3;
            if self.limit >= 0.0 {
                by = by.clamp(-self.limit, self.limit);
                self.limit -= by.abs();
            }
            self.angle += by;
            if self.progress == self.duration {
                // If network propagation lagged by a tick while output is still turning, allow it to finish
                // reaching the limit instead of cutting off mid-return.
                if self.limit > 1e-6 && out != 0.0 {
                    self.duration += 1;
                } else {
                    // Погрешность сложения не должна запускать новый поворот.
                    if (self.target - self.angle).abs() < 1e-6 {
                        self.angle = self.target;
                    }
                    self.rest();
                }
            }
        }
        let goal = value as f64 * if rpm == 0.0 { 0.0 } else { rpm.signum() as f64 };
        match (self.turning, rpm == 0.0) {
            (true, true) if self.target != 0.0 || powered => self.stop(),
            (false, true) if !powered && (self.target != 0.0 || self.angle.abs() > 1e-4) => self.begin(0.0, cap),
            (true, false) if self.target != goal || self.last != self.generated => self.stop(),
            (false, false) => self.begin(goal, cap),
            _ => {}
        }
        self.angle != before
    }

    fn rest(&mut self) {
        (self.progress, self.duration) = (-1, -1);
        self.queued = 0.0;
        self.turning = false;
    }

    /// `stopTurning`
    fn stop(&mut self) {
        self.rest();
        self.limit = -1.0;
        self.target = f64::MAX;
    }

    /// `beginTurnTo`
    fn begin(&mut self, target: f64, cap: Option<f64>) {
        let mut by = target - self.angle;
        if by == 0.0 {
            return;
        }
        if self.last == 0.0 {
            if target == 0.0 {
                self.last = 16.0;
            } else {
                return;
            }
        }
        self.last = self.last.abs() * by.signum() as f32;
        if let Some(c) = cap {
            by = by.clamp(-c, c);
        }
        self.target = target;
        // Два запасных тика, как у последовательной передачи: предел не даст повернуться дальше.
        self.duration = (by.abs() / (self.last.abs() as f64 * 0.3)).ceil() as i32 + 2;
        self.progress = 0;
        self.limit = by.abs();
        self.turning = true;
        (self.queued, self.generated) = (self.last, self.last);
    }

    /// Угол, на котором закончится нынешний поворот.
    fn goal(&self) -> f64 {
        if self.turning { self.angle + self.limit.max(0.0) * self.last.signum() as f64 } else { self.angle }
    }

    fn read(c: &Compound) -> Spring {
        let double = |k: &str| match c.get(&k.into()) {
            Some(Tag::Double(v)) => Some(f64::from_bits(*v)).filter(|v| v.is_finite()),
            _ => None,
        };
        let float = |k: &str| match c.get(&k.into()) {
            Some(Tag::Float(v)) => Some(f32::from_bits(*v)).filter(|v| v.is_finite()),
            _ => None,
        };
        let int = |k: &str| match c.get(&k.into()) {
            Some(Tag::Int(v)) => Some(*v),
            _ => None,
        };
        let d = Spring::default();
        Spring {
            angle: double("Angle").unwrap_or(0.0),
            target: double("TargetAngle").unwrap_or(0.0),
            last: float("LastSpringSpeed").unwrap_or(0.0),
            input: float("InputSpeed").unwrap_or(0.0),
            generated: float("GeneratedSpeed").unwrap_or(0.0),
            queued: float("QueuedSpeed").unwrap_or(0.0),
            limit: double("SequencedAngleLimit").unwrap_or(d.limit),
            duration: int("RotationDurationTicks").unwrap_or(d.duration),
            progress: int("RotationProgressTicks").unwrap_or(d.progress),
            turning: int("CurrentState") == Some(1),
        }
    }

    fn write(&self, c: &mut Compound) {
        for (k, v) in [("Angle", self.angle), ("TargetAngle", self.target), ("SequencedAngleLimit", self.limit)] {
            c.insert(k.into(), Tag::Double(v.to_bits()));
        }
        for (k, v) in [("LastSpringSpeed", self.last), ("InputSpeed", self.input), ("GeneratedSpeed", self.generated), ("QueuedSpeed", self.queued)] {
            c.insert(k.into(), Tag::Float(v.to_bits()));
        }
        for (k, v) in [("RotationDurationTicks", self.duration), ("RotationProgressTicks", self.progress), ("CurrentState", self.turning as i32)] {
            c.insert(k.into(), Tag::Int(v));
        }
    }
}

/// `TorsionSpringBlock.getAnalogOutputSignalFrom`: `to` — от компаратора к пружине. Поворот в одну
/// сторону слышен только с одного бока, в другую — с другого.
fn comparator(facing: IVec3, to: IVec3, angle: f64, value: i32) -> i32 {
    if facing.y != 0 || angle.abs() < 0.99 {
        return 0;
    }
    let part = (angle / value.max(1) as f64).clamp(-1.0, 1.0) * 15.0;
    let away = part.abs().ceil() as i32 * part.signum() as i32;
    let signal = if facing.x == 1 || facing.z == 1 { -away } else { away };
    let clockwise = IVec3::new(-facing.z, 0, facing.x);
    if (to == clockwise && signal > 0) || (to == -clockwise && signal < 0) { signal.abs() } else { 0 }
}

/// Пружины мира для сети и компараторов.
#[derive(Clone, Copy)]
struct Live {
    angle: f64,
    value: i32,
    /// Предел идущего поворота, в градусах.
    limit: Option<f64>,
}

static LIVE: LazyLock<Mutex<HashMap<String, HashMap<IVec3, Live>>>> = LazyLock::new(Default::default);
/// Клиент: показанный угол и время кадра.
static SHOWN: LazyLock<Mutex<HashMap<IVec3, (f64, f64)>>> = LazyLock::new(Default::default);

pub(crate) fn clear() {
    LIVE.lock().unwrap_or_else(|e| e.into_inner()).clear();
}

/// Пределы угла для всего, что крутят пружины (`SequenceContext` с `TURN_ANGLE`).
pub(crate) fn limits(dim: &str, nets: &[net::Net]) -> Vec<(IVec3, f64)> {
    let live = LIVE.lock().unwrap_or_else(|e| e.into_inner());
    let Some(springs) = live.get(dim) else { return Vec::new() };
    let mut out = Vec::new();
    for (p, l) in springs {
        let Some(limit) = l.limit else { continue };
        let cell = *p + net::OUTER;
        for n in nets {
            let Some(&own) = n.cells.get(&cell).filter(|v| **v != 0.0) else { continue };
            out.extend(n.cells.iter().map(|(q, v)| (*q, limit * (v / own).abs())));
        }
    }
    out
}

/// Очки: мощность выходного вала, пока он крутится.
pub(crate) fn output_power(pos: Option<IVec3>) -> Option<f64> {
    let v = client_outer_speed(pos?.to_array()) as f64;
    (v != 0.0).then_some(v.abs() * CAPACITY)
}

struct Torsion;

#[mod_api::horizon_part]
impl BlockPart for Torsion {
    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<mod_api::BlockState>> {
        let state = directional_placement(level, e)?;
        let pos = e.context.pos;
        let powered = level.try_has_neighbor_signal([pos.x, pos.y, pos.z]).unwrap_or(false);
        level.block_state_id(&plotsrv::with_prop(&level.state_string(state)?, "powered", if powered { "true" } else { "false" })).map(Some)
    }

    fn has_analog_output(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::HasAnalogOutputEvent) {
        if let Some(s) = level.state_string(e.state)
            && net::block_of(&s) == ID
        {
            e.output = State::new(&s).facing().is_some_and(|f| vec_of(f).y == 0);
        }
    }

    fn analog_output(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::AnalogOutputEvent) {
        let Some(s) = level.state_string(e.state).filter(|s| net::block_of(s) == ID) else { return };
        let Some(facing) = State::new(&s).facing() else { return };
        let live = LIVE.lock().unwrap_or_else(|e| e.into_inner());
        let found = live.get(e.dimension.key().id()).and_then(|m| m.get(&IVec3::new(e.pos.x, e.pos.y, e.pos.z)));
        e.output = found.map_or(0, |l| comparator(vec_of(facing), -vec_of(e.face), l.angle, l.value));
    }
}

#[mod_api::horizon_part]
impl BlockEntityPart for Torsion {
    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut mod_api::BlockEntityTickEvent<'_>) {
        *e.reply = mod_api::BlockEntityTickReply::Unchanged;
        let dim = host.dimension().to_owned();
        let Some(level) = level_of(&*host, &dim) else { return };
        let pos = IVec3::from_array(e.pos);
        let state = transport::state_at(&*host, level, pos);
        if net::block_of(&state) != ID {
            return;
        }
        let powered = level.has_neighbor_signal(&*host, e.pos);
        let next = plotsrv::with_prop(&state, "powered", if powered { "true" } else { "false" });
        if next != state
            && let Some(id) = host.block_state_id(&next)
        {
            let _ = level.set_block(host, e.pos, id, BlockUpdateFlags::CLIENTS);
        }
        let old = Spring::read(&e.entity.nbt);
        let value = crate::api::values::amount(ID).map_or(90, |a| crate::api::values::stored(&e.entity.nbt, a, VALUE));
        let mut spring = old.clone();
        let moved = spring.tick(outer_speed(&*host, e.pos), speed(&*host, e.pos), crate::sequencer::angle_left(&dim, pos), powered, value);
        set_second_speed(&*host, e.pos, spring.queued);
        let limit = spring.turning.then_some(spring.limit);
        LIVE.lock().unwrap_or_else(|e| e.into_inner()).entry(dim).or_default().insert(pos, Live { angle: spring.angle, value, limit });
        if spring == old {
            return;
        }
        spring.write(&mut e.entity.nbt);
        *e.reply = mod_api::BlockEntityTickReply::Changed;
        if moved && let Some(id) = host.block_state_id(&next) {
            let _ = level.update_neighbors(host, e.pos, id, mod_api::NeighbourUpdate::Neighbours);
        }
        // Между началом и концом поворота клиент крутит пружину сам.
        if (spring.turning, spring.queued, spring.target) != (old.turning, old.queued, old.target) {
            if spring.turning && spring.target == 0.0 && spring.input == 0.0 {
                crate::simulated::awards::nearby(host, level, pos, "rewind_time", 10.0);
            }
            host.block_entity_sync(e.pos);
        }
    }

    fn block_entity_update_tag(&self, e: &mut mod_api::BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let spring = Spring::read(&e.entity.nbt);
        let mut c = Compound::new();
        c.insert("Angle".into(), Tag::Double(spring.angle.to_bits()));
        c.insert("Goal".into(), Tag::Double(spring.goal().to_bits()));
        if let Some(v) = e.entity.nbt.get(&VALUE.into()) {
            c.insert(VALUE.into(), v.clone());
        }
        Some(c)
    }

    fn block_entity_submit(&self, host: &dyn mod_api::ClientHost, e: &mut mod_api::BlockEntitySubmitEvent<'_>) {
        let Some(facing) = host.block_state_string(e.state).and_then(|s| State::new(&s).facing()).map(vec_of) else { return };
        let read = |k: &str| match e.entity.nbt.get(&k.into()) {
            Some(Tag::Double(v)) => f64::from_bits(*v),
            _ => 0.0,
        };
        let (angle, goal) = (read("Angle"), read("Goal"));
        let now = net::clock(e.draw.partial());
        let rate = client_outer_speed(e.pos).abs() as f64 * 0.3;
        let shown = if let Some(a) = crate::ponder::show::anim(e.pos, crate::ponder::script::Anim::Spring) {
            f64::from(a)
        } else {
            let mut all = SHOWN.lock().unwrap_or_else(|e| e.into_inner());
            let old = all.get(&IVec3::from_array(e.pos)).copied();
            let v = follow(old, now, angle, goal, rate);
            all.insert(IVec3::from_array(e.pos), (v, now));
            v
        };
        let mut axis = [0.0; 3];
        axis[net::axis_sign(facing).0] = 1.0;
        let _fast = create::fast();
        create::turn(&mut *e.draw, axis, [0.5; 3], 0.0, shown as f32);
        create::draw_model(&mut *e.draw, SPRING, &spring_steps(facing), None);
        create::rest(&mut *e.draw);
    }
}

/// Показанный угол к времени `now`: идёт к концу поворота со скоростью вала.
fn follow(old: Option<(f64, f64)>, now: f64, angle: f64, goal: f64, rate: f64) -> f64 {
    let Some((shown, before)) = old.filter(|o| (0.0..=20.0).contains(&(now - o.1)) && (o.0 - angle).abs() <= 360.0) else {
        return angle;
    };
    // Поворот кончился: остаток из-за задержки сети догоняется быстро, а не прыжком.
    let rate = if goal == angle { rate.max(6.0) } else { rate };
    let step = rate * (now - before);
    shown + (goal - shown).clamp(-step, step)
}

/// `SimMathUtils.getBlockStateOrientation`: модель смотрит вверх, поворачивается к `facing`.
fn spring_steps(facing: IVec3) -> [(usize, f32); 2] {
    let yaw = match (facing.x, facing.z) {
        (1, _) => -90.0,
        (-1, _) => 90.0,
        (_, 1) => 180.0,
        _ => 0.0,
    };
    let pitch = match facing.y {
        1 => 0.0,
        -1 => -180.0,
        _ => -90.0,
    };
    [(1, yaw), (0, pitch)]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Пружина с собственным выходом: скорость выхода — та, что она задала в прошлом тике.
    fn run(s: &mut Spring, ticks: usize, rpm: f32, cap: Option<f64>, powered: bool, value: i32) {
        for _ in 0..ticks {
            s.tick(s.queued, rpm, cap, powered, value);
        }
    }

    #[test]
    fn spring_winds_to_its_limit_and_returns() {
        let mut s = Spring::default();
        run(&mut s, 5, 16.0, None, false, 90);
        assert!((s.angle - 19.2).abs() < 1e-4, "{}", s.angle);
        run(&mut s, 60, 16.0, None, false, 90);
        assert_eq!((s.angle, s.turning, s.queued), (90.0, false, 0.0));
        run(&mut s, 3, 0.0, None, false, 90);
        assert!(s.turning && s.queued == -16.0 && s.angle < 90.0);
        run(&mut s, 60, 0.0, None, false, 90);
        assert_eq!((s.angle, s.turning, s.queued), (0.0, false, 0.0));
        // Другая сторона — тот же угол с минусом; настройку можно менять на ходу.
        run(&mut s, 60, -32.0, None, false, 90);
        assert_eq!(s.angle, -90.0);
        run(&mut s, 60, -32.0, None, false, 45);
        assert_eq!((s.angle, s.turning), (-45.0, false));
    }

    #[test]
    fn powered_spring_keeps_its_angle() {
        let mut s = Spring::default();
        run(&mut s, 5, 16.0, None, false, 90);
        run(&mut s, 40, 0.0, None, true, 90);
        let held = s.angle;
        assert!(held > 10.0 && !s.turning);
        run(&mut s, 60, 0.0, None, false, 90);
        assert_eq!(s.angle, 0.0);
        // Перегруженный выход стоит, и пружина вместе с ним.
        for _ in 0..200 {
            s.tick(0.0, 16.0, None, false, 90);
        }
        assert_eq!(s.angle, 0.0);
    }

    #[test]
    fn spring_survives_a_save_and_a_sequenced_input() {
        let mut s = Spring::default();
        run(&mut s, 7, 16.0, Some(30.0), false, 90);
        let mut c = Compound::new();
        s.write(&mut c);
        assert_eq!(Spring::read(&c), s);
        assert_eq!(Spring::read(&Compound::new()), Spring::default());
        assert!(s.goal() - 30.0 < 1e-9);
    }

    #[test]
    fn comparator_hears_one_direction_per_side() {
        let f = IVec3::NEG_Z;
        assert_eq!([IVec3::X, IVec3::NEG_X].map(|to| comparator(f, to, 45.0, 90)), [8, 0]);
        assert_eq!([IVec3::X, IVec3::NEG_X].map(|to| comparator(f, to, -90.0, 90)), [0, 15]);
        assert_eq!([IVec3::X, IVec3::NEG_X].map(|to| comparator(-f, to, 90.0, 90)), [15, 0]);
        assert_eq!(comparator(IVec3::Y, IVec3::X, 90.0, 90) + comparator(f, IVec3::X, 0.5, 90) + comparator(f, f, 90.0, 90), 0);
    }

    #[test]
    fn spring_model_faces_the_output() {
        for f in [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z] {
            let m = net::steps_matrix(&spring_steps(f));
            assert_eq!([m[0][1], m[1][1], m[2][1]].map(|v| v.round() as i32), f.to_array());
        }
        assert_eq!(slot(IVec3::Y, IVec3::X), Some(DVec3::new(0.96875, 0.1875, 0.5)));
        assert_eq!(slot(IVec3::Y, IVec3::Y), None);
    }

    #[test]
    fn shown_angle_follows_the_shaft() {
        assert_eq!(follow(None, 5.0, 10.0, 90.0, 4.8), 10.0);
        assert_eq!(follow(Some((10.0, 5.0)), 6.0, 10.0, 90.0, 4.8), 14.8);
        assert_eq!(follow(Some((89.0, 5.0)), 6.0, 10.0, 90.0, 4.8), 90.0);
        assert_eq!(follow(Some((40.0, 5.0)), 6.0, 38.0, 90.0, 0.0), 40.0);
    }

    #[test]
    fn spring_never_freezes_after_network_lag_or_reload() {
        // Simulate a 1-tick network lag during return: output stays 0 on tick 1 of return.
        let mut s = Spring::default();
        run(&mut s, 6, 16.0, None, false, 30);
        assert!(s.angle > 10.0);
        // Stop input; first return tick has delayed out = 0.0.
        s.tick(s.queued, 0.0, None, false, 30);
        s.tick(0.0, 0.0, None, false, 30);
        run(&mut s, 40, 0.0, None, false, 30);
        assert_eq!(s.angle, 0.0);

        // Reloaded spring off-center with last == 0.0 must still return to 0.0.
        let mut reloaded = Spring {
            angle: 22.5,
            target: 0.0,
            last: 0.0,
            ..Spring::default()
        };
        run(&mut reloaded, 40, 0.0, None, false, 30);
        assert_eq!(reloaded.angle, 0.0);
    }
}
