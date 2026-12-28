//! `VelocitySensorBlock` and `AltitudeSensorBlock` with their block entities and renderers.

use super::*;
use crate::api::values::{self, Amount};

pub(super) const SPEED: &str = "AdjustedVelocity";
pub(super) const STRENGTH: &str = "SignedRedstoneStrength";
pub(super) const HIGH: &str = "high_signal";
pub(super) const LOW: &str = "low_signal";

const DIODE: &str = "simulated:block/velocity_sensor/diode";
const FAN: &str = "simulated:block/velocity_sensor/fan";
const LINEAR_CASE: &str = "simulated:block/altitude_sensor/linear_case";
const LINEAR_HAND: &str = "simulated:block/altitude_sensor/linear_hand";
const RADIAL_CASE: &str = "simulated:block/altitude_sensor/radial_case";
const RADIAL_HAND: &str = "simulated:block/altitude_sensor/radial_hand";
const INDICATOR: &str = "simulated:block/altitude_sensor/indicator";

// ───────────────────────── velocity ─────────────────────────

/// `AbstractDirectionalAxisBlock.getAxis`.
pub(super) fn sensor_axis(s: &State<'_>) -> usize {
    let facing = axis_of(s.facing().unwrap_or(Direction::Up));
    let along = s.is("axis_along_first");
    match facing {
        1 => if along { 0 } else { 2 },
        x if along != (x != 0) => 1,
        x => 2 - x,
    }
}

/// `getDirectSignal` answers only then.
pub(super) fn velocity_direct(s: &State<'_>) -> bool {
    let along = s.is("axis_along_first");
    match axis_of(s.facing().unwrap_or(Direction::Up)) {
        1 => false,
        0 => along,
        _ => !along,
    }
}

/// The signed strength at `speed` along the axis; `top` is the chosen speed, negative for "away".
fn strength(speed: f32, top: i32) -> i32 {
    (speed / top as f32 * 15.0).clamp(-15.0, 15.0) as i32
}

pub(super) fn velocity(t: &mut Ticked<'_>) {
    let s = State::new(t.state);
    let axis = sensor_axis(&s);
    let got = probe(t.dim, t.pos, Want::Pose);
    let speed = got.filter(|g| g.body.is_some()).map_or(0.0, |g| g.velocity.dot(g.axes.col(axis)) as f32);
    let speed = if speed.abs() > 0.05 { speed } else { 0.0 };
    let power = strength(speed, int(t.data, VALUE, -10));
    // Sent as the client draws the fan and the goggles from it, though not for less than it can show.
    if (speed - float(t.data, SPEED, 0.0)).abs() >= 0.005 || speed == 0.0 {
        t.put(SPEED, Tag::Float(speed.to_bits()), true);
    }
    t.put(STRENGTH, Tag::Int(power), true);
    let state = s.with("powered", match power.signum() {
        0 => "0",
        -1 => "1",
        _ => "2",
    });
    if state != t.state {
        set_state(t.host, t.level, t.pos, &state, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS);
    }
    if give(t.dim, t.pos, [power.abs(); 6]) || state != t.state {
        let d = kinetics::unit(axis);
        t.update(&state, &[t.pos, t.pos + d, t.pos - d]);
    }
}

/// `VelocitySensorBlockEntity.fanAngle`, radians.
#[derive(Clone, Copy, Default)]
pub(in crate::simulated) struct Fan {
    target: f32,
    speed: f32,
    old: f32,
    now: f32,
    seen: u64,
}

pub(super) fn draw_velocity(draw: &mut dyn mod_api::BlockEntityDrawContext, pos: IVec3, s: &State<'_>, data: &Compound) {
    let facing = s.facing().unwrap_or(Direction::Up);
    let along = s.is("axis_along_first");
    let first = s.get("powered") == Some("1");
    let front = match facing {
        Direction::North | Direction::East => !first,
        Direction::South | Direction::Down => along == first,
        Direction::West => along != first,
        Direction::Up => first,
    };
    let on = redstone_color(int(data, STRENGTH, 0).abs() as f32 / 15.0);
    let off = redstone_color(0.0);
    let base = |draw: &mut dyn mod_api::BlockEntityDrawContext| {
        if along == (axis_of(facing) != 0) {
            turn(draw, vec(facing).as_dvec3(), 90.0);
        }
        face(draw, facing);
    };
    let partial = draw.partial();
    let target = (float(data, SPEED, 0.0) / int(data, VALUE, -10) as f32).clamp(-1.0, 1.0);
    let angle = client(|c| {
        let seen = c.ticks;
        let f = c.fans.entry(pos).or_default();
        (f.target, f.seen) = (target, seen);
        f.old + (f.now - f.old) * partial
    });
    draw.push();
    base(draw);
    crate::api::draw::tinted(draw, DIODE, if front { on } else { off });
    turn(draw, DVec3::Y, 180.0);
    crate::api::draw::tinted(draw, DIODE, if front { off } else { on });
    draw.pop();
    draw.push();
    turn(draw, kinetics::unit(sensor_axis(s)).as_dvec3(), angle.to_degrees());
    base(draw);
    create::draw_model(draw, FAN, &[], None);
    draw.pop();
}

// ───────────────────────── altitude ─────────────────────────

/// `getValue`: how far `y` is from the height of no signal to the height of full signal.
fn altitude_share(y: f64, (min, height): (i32, i32), low: f32, high: f32) -> f32 {
    let normal = ((y - f64::from(min)) / f64::from(height)) as f32;
    let share = (normal - low) / (high - low);
    if share.is_nan() { 0.0 } else { share.clamp(0.0, 1.0) }
}

pub(super) fn altitude(t: &mut Ticked<'_>) {
    let y = probe(t.dim, t.pos, Want::Pose).map_or(f64::from(t.pos.y) + 0.5, |g| g.at.y);
    let room = t.level.height(&*t.host).unwrap_or((-64, 384));
    let power = (altitude_share(y, room, float(t.data, LOW, 0.0), float(t.data, HIGH, 1.0)) * 15.0).round() as i32;
    if give(t.dim, t.pos, [power; 6]) {
        t.update(t.state, &[t.pos, t.pos - IVec3::Y]);
    }
}

/// `AltitudeSensorBlockEntity.onObserved`: a player reads it through goggles.
pub(super) fn observed(host: &mut dyn ServerHost, level: LevelRef, player: mod_api::PlayerRef, pos: IVec3) {
    let (min, height) = level.height(&*host).unwrap_or((-64, 384));
    if bodies::air_pressure(crate::plot::seen_center(pos).y, f64::from(min + height)) <= 0.0 {
        awards::award(host, player, "can_we_get_much_higher");
    }
}

/// `ConfigureAltitudeSensorPacket`.
pub(super) fn configure(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, text: &str) {
    let mut v = text.split(' ').filter_map(|v| v.parse::<f32>().ok()).filter(|v| (0.0..=1.0).contains(v));
    let (Some(high), Some(low), Some(be)) = (v.next(), v.next(), host.block_entity(level, pos.to_array())) else { return };
    let mut data = Compound::new();
    data.insert(HIGH.into(), Tag::Float(high.to_bits()));
    data.insert(LOW.into(), Tag::Float(low.to_bits()));
    let _ = be.merge_data(host, data);
    host.block_entity_sync(pos.to_array());
}

#[derive(Clone, Copy, Default)]
pub(in crate::simulated) struct Dial {
    /// Client ticks since it was first drawn: it wobbles then.
    since: u64,
    target: f32,
    old: f32,
    now: f32,
    seen: u64,
}

/// `AltitudeSensorRenderer`.
pub(super) fn draw_altitude(host: &dyn ClientHost, draw: &mut dyn mod_api::BlockEntityDrawContext, pos: IVec3, s: &State<'_>, data: &Compound) {
    let partial = draw.partial();
    let y = seen_pose(pos).0.y;
    let (since, shown) = client(|c| {
        let ticks = c.ticks;
        let d = c.altitudes.entry(pos).or_insert(Dial { since: ticks, target: y as f32, old: y as f32, now: y as f32, seen: ticks });
        (d.target, d.seen) = (y as f32, ticks);
        ((ticks - d.since) as f32 + partial, d.old + (d.now - d.old) * partial)
    });
    let level = host.local_player().and_then(|p| p.entity().level(host));
    let room = level.and_then(|l| l.height(host)).unwrap_or((-64, 384));
    let value = altitude_share(y, room, float(data, LOW, 0.0), float(data, HIGH, 1.0));
    let facing = s.facing().unwrap_or(Direction::North);
    let radial = s.get("dial") == Some("radial");
    // `setVirtualHeight` of a Ponder scene.
    let (since, shown, value) = match crate::ponder::show::anim(pos.to_array(), crate::ponder::script::Anim::Height) {
        Some(v) if radial => (100.0, v, altitude_share(f64::from(v), room, 0.0, 1.0)),
        Some(v) => (100.0, v, v.clamp(0.0, 1.0)),
        None => (since, shown, value),
    };
    let wobble = (-(since * 0.8).sin() * (-since / 3.5).exp() * 0.7).to_degrees();
    let yaw = 180.0 + if axis_of(facing) == 2 { y_rot(facing) } else { y_rot(crate::api::opposite(facing)) };

    draw.push();
    turn(draw, DVec3::Y, yaw);
    turn(draw, DVec3::NEG_X, wobble);
    create::draw_model(draw, if radial { RADIAL_CASE } else { LINEAR_CASE }, &[], None);
    draw.pop();

    draw.push();
    if radial {
        // The hand goes by the world height itself, a quarter turn a block.
        turn(draw, vec(facing).as_dvec3(), -(shown * 90.0) % 360.0);
    } else {
        draw.translate([0.0, (value * 8.0 - 4.0) / 16.0, 0.0]);
    }
    turn(draw, DVec3::Y, yaw);
    turn(draw, DVec3::NEG_X, wobble);
    create::draw_model(draw, if radial { RADIAL_HAND } else { LINEAR_HAND }, &[], None);
    draw.pop();

    draw.push();
    turn(draw, DVec3::Y, yaw);
    turn(draw, DVec3::NEG_X, match s.get("face") {
        Some("wall") => 90.0,
        Some("ceiling") => 180.0,
        _ => 0.0,
    });
    crate::api::draw::tinted(draw, INDICATOR, redstone_color(value));
    draw.pop();
}

pub(super) fn client_tick() {
    client(|c| {
        let now = c.ticks;
        c.fans.retain(|_, f| now <= f.seen + KEPT);
        for f in c.fans.values_mut() {
            f.speed += (f.target - f.speed) * 0.5;
            f.old = f.now;
            f.now += f.speed;
        }
        c.altitudes.retain(|_, d| now <= d.seen + KEPT);
        for d in c.altitudes.values_mut() {
            d.old = d.now;
            d.now = d.now * 0.85 + d.target * 0.15;
        }
    });
}

/// `SimLang.number`: up to two digits after the point.
pub(crate) fn number(v: f64) -> String {
    let s = format!("{v:.2}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s.is_empty() || s == "-0" { "0".to_owned() } else { s.to_owned() }
}

/// A translated line with its `%s` in another colour.
pub(super) fn line(host: &dyn ClientHost, key: &str, value: String, color: u32) -> Vec<(String, u32)> {
    use crate::api::goggles::GRAY;
    let text = host.translate(key).unwrap_or_else(|| "%s".to_owned());
    let (before, after) = text.split_once("%s").unwrap_or((&text, ""));
    let mut out = vec![(before.to_owned(), GRAY), (value, color)];
    if !after.is_empty() {
        out.push((after.to_owned(), GRAY));
    }
    out
}

pub(super) fn register() {
    use crate::api::{display, goggles, wrench};
    for m in [DIODE, FAN, LINEAR_CASE, LINEAR_HAND, RADIAL_CASE, RADIAL_HAND, INDICATOR] {
        crate::api::draw::load_model(m);
    }
    Amount {
        key: VALUE,
        side_key: None,
        title: "simulated.velocity_sensor.description",
        row: "simulated.velocity_sensor.selection.towards",
        above: Some("simulated.velocity_sensor.selection.away"),
        format: "%s m/s",
        min: 1,
        max: values::Limit::Fixed(50),
        step: 1,
        default: -10,
        clipboard: "Settings",
        slot: |s, face, _| {
            let f = IVec3::from_array(face);
            (kinetics::axis_sign(f).0 == sensor_axis(s)).then(|| (face, (DVec3::splat(0.5) + f.as_dvec3() * 0.3).to_array()))
        },
    }
    .register(VELOCITY);
    goggles::info(VELOCITY, |host, t, tip| {
        if t.pos.is_some_and(|p| bodies::shown_body(p).is_some()) {
            let speed = t.data(host).map_or(0.0, |d| float(&d, SPEED, 0.0));
            tip.line(format!("{} m/s", number(f64::from(speed.abs()))));
        }
    });
    display::number(VELOCITY, "simulated.display_source.velocity_sensor.data", |host, level, pos| {
        let data = host.block_entity(level, pos)?.data(&*host)?;
        Some(format!("{} m/s", number(f64::from(float(&data, SPEED, 0.0).abs()))))
    });

    crate::api::clipboard::settings(ALTITUDE, "Altitude", &[HIGH, LOW]);
    wrench::on_use(ALTITUDE, |host, u| {
        if Some(u.face) != u.state.facing() {
            return false;
        }
        let dial = if u.state.get("dial") == Some("linear") { "radial" } else { "linear" };
        let new = u.state.with("dial", dial);
        let pos = IVec3::from_array(u.pos);
        set_state(host, u.level, pos, &new, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS);
        if let Some(dim) = u.level.dimension().id(&*host).map(|d| d.as_str().to_owned()) {
            create::play_at_pub(host, &dim, "create:wrench_rotate", pos.as_dvec3() + 0.5, 1.0, 1.0);
        }
        true
    });
    goggles::info(ALTITUDE, |host, t, tip| {
        let Some(pos) = t.pos else { return };
        let y = seen_pose(IVec3::from_array(pos)).0.y;
        let level = host.local_player().and_then(|p| p.entity().level(host));
        let (min, height) = level.and_then(|l| l.height(host)).unwrap_or((-64, 384));
        let pressure = bodies::air_pressure(y, f64::from(min + height)) * 100.0;
        // `sendObserved`, though once a look, and only when it counts.
        static TOLD: Mutex<Option<[i32; 3]>> = Mutex::new(None);
        let told = std::mem::replace(&mut *TOLD.lock().unwrap_or_else(|e| e.into_inner()), (pressure <= 0.0).then_some(pos));
        if pressure <= 0.0 && told != Some(pos) {
            let mut m = crate::createui::UiMsg::at(crate::createui::UI_SIM, IVec3::from_array(pos));
            m.c = 1;
            ui::send(m);
        }
        tip.title(host.translate("block.simulated.altitude_sensor").unwrap_or_default());
        tip.spans(1, line(host, "simulated.altitude_sensor.height", format!("{y:.2}"), goggles::AQUA));
        tip.spans(1, line(host, "simulated.altitude_sensor.air_pressure", format!("{pressure:.2}%"), goggles::AQUA));
    });
    const SHOWN: &[&str] = &["simulated.display_source.altitude_sensor.air_pressure", "simulated.display_source.altitude_sensor.height"];
    display::choice(ALTITUDE, "simulated.display_source.altitude_sensor.data", "AltitudeSensorSelection", SHOWN, |host, level, pos, i| {
        let g = known(&*host, level, pos)?;
        Some(if i == 0 { format!("{:.2}%", g.pressure * 100.0) } else { format!("{:.2}", g.at.y) })
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn axis_of_the_velocity_sensor() {
        let axis = |along: bool, f: &str| sensor_axis(&State::new(&format!("simulated:velocity_sensor[axis_along_first={along},facing={f},powered=0]")));
        assert_eq!([axis(true, "up"), axis(false, "up")], [0, 2]);
        // North: `along != true` stands up, otherwise the axis goes across.
        assert_eq!([axis(false, "north"), axis(true, "north")], [1, 0]);
        assert_eq!([axis(true, "east"), axis(false, "east")], [1, 2]);
    }

    #[test]
    fn strengths_of_speed_and_height() {
        assert_eq!([strength(10.0, -10), strength(5.0, 10), strength(-99.0, 10)], [-15, 7, -15]);
        assert_eq!(altitude_share(128.0, (-64, 384), 0.0, 1.0), 0.5);
        assert_eq!(altitude_share(128.0, (-64, 384), 1.0, 0.0), 0.5);
        assert_eq!(altitude_share(300.0, (-64, 384), 0.0, 0.5), 1.0);
        assert_eq!([number(3.0), number(2.5), number(0.0)], ["3", "2.5", "0"]);
    }
}
