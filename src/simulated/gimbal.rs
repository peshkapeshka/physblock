//! `GimbalSensorBlock` with its block entity and renderer: the tilt of a body as four signals, and a
//! compass that hangs in two rings.

use super::*;
use crate::api::values::{self, Amount};

pub(super) const FIRST: &str = "ScrollValue1";
pub(super) const SECOND: &str = "ScrollValue2";
pub(super) const POWERS: &str = "Powers";

const RING: &str = "simulated:block/gimbal_sensor/gimbal";
const COMPASS: &str = "simulated:block/gimbal_sensor/compass";
const NEEDLE: &str = "simulated:block/gimbal_sensor/needle";
const INDICATOR: &str = "simulated:block/gimbal_sensor/redstone_indicator";
const FLAT: [Direction; 4] = [Direction::North, Direction::East, Direction::South, Direction::West];

/// The angles about X and Z, from which way is down for the body.
fn angles(down: DVec3) -> (f64, f64) {
    let angle = |v: f64| if down.y >= 0.0 && v * v <= 0.001 { 0.0 } else { v.atan2(-down.y) };
    (angle(down.z), angle(down.x))
}

/// `setPower`; a negative limit leaves the side dark, as in the original.
fn power(angle: f64, limit: i32) -> i32 {
    if limit == 0 { 0 } else { ((14.5 * angle / f64::from(limit).to_radians() + 0.5) as i32).clamp(0, 15) }
}

pub(super) fn tick(t: &mut Ticked<'_>) {
    let s = State::new(t.state);
    let got = probe(t.dim, t.pos, Want::Pose);
    if let Some(g) = got.filter(|g| g.body.is_some()) {
        let (x, z) = angles(g.axes.transpose() * DVec3::NEG_Y);
        let axis = if s.get("axis") == Some("x") { 0 } else { 2 };
        let limits = [int(t.data, FIRST, 45), int(t.data, SECOND, 45)];
        let mut powers = [0; 6];
        for (d, angle) in [(Direction::East, z), (Direction::West, -z), (Direction::South, x), (Direction::North, -x)] {
            powers[d as usize] = power(angle, limits[usize::from(axis_of(d) != axis)]);
        }
        for (key, angle) in [("x_angle", x), ("zz_angle", z)] {
            if (f64::from(float(t.data, key, 0.0)) - angle).abs() > 1e-4 {
                t.put(key, Tag::Double(angle.to_bits()), true);
            }
        }
        t.put(POWERS, saved(&powers), true);
    }
    let powers = read(t.data);
    if give(t.dim, t.pos, powers) {
        let around: Vec<IVec3> = std::iter::once(t.pos).chain(FLAT.map(|d| t.pos + vec(d))).collect();
        t.update(t.state, &around);
    }
}

fn saved(powers: &[i32; 6]) -> Tag {
    let mut c = Compound::new();
    for d in SIDES {
        c.insert(name(d).into(), Tag::Int(powers[d as usize]));
    }
    Tag::Compound(c)
}

fn read(data: &Compound) -> [i32; 6] {
    match data.get(&POWERS.into()) {
        Some(Tag::Compound(c)) => SIDES.map(|d| int(c, name(d), 0).clamp(0, 15)),
        _ => [0; 6],
    }
}

// ───────────────────────── client ─────────────────────────

/// The rings and the needle: angles, their speeds, and what drives them.
pub(in crate::simulated) struct Swing {
    old: DVec3,
    now: DVec3,
    speed: DVec3,
    shell: Option<DQuat>,
    target: DVec3,
    stray: DVec3,
    stray_left: i32,
    limits: [f64; 2],
    /// The block's own turn, `toYRot` of the axis.
    base: f64,
    seen: u64,
}

/// `angleInertia` and `angleDamping`.
const INERTIA: DVec3 = DVec3::new(110.0, 110.0, 34.0);
const DAMPING: f64 = 0.2;

impl Swing {
    fn new() -> Swing {
        let nudge = crate::potato::offset_randomly(DVec3::ZERO, 0.2);
        let now = DVec3::new(0.0, 0.0, crate::fx::rand() * std::f64::consts::TAU);
        Swing { old: now, now, speed: nudge, shell: None, target: DVec3::ZERO, stray: DVec3::ZERO, stray_left: 0, limits: [45.0; 2], base: 0.0, seen: 0 }
    }

    fn to_base(&self, body: DQuat, v: DVec3) -> DVec3 {
        DQuat::from_rotation_y(-self.base.to_radians()) * (body.inverse() * v)
    }
    fn to_ring(&self, v: DVec3) -> DVec3 {
        DQuat::from_rotation_z(-self.now.x) * v
    }
    fn to_compass(&self, v: DVec3) -> DVec3 {
        DQuat::from_rotation_x(-self.now.y) * v
    }

    /// `animateClientRotation`.
    fn step(&mut self, body: Option<DQuat>, gravity: f64, natural: bool) {
        let r = crate::fx::rand;
        self.old = self.now;
        let pose = body.unwrap_or(DQuat::IDENTITY);
        // How fast the body itself turns the rings.
        let mut shell = DVec3::ZERO;
        if let Some(q) = body {
            if let Some(last) = self.shell {
                let d = last * q.inverse();
                let v = self.to_base(pose, DVec3::new(d.x, d.y, d.z) * 2.0);
                shell.x = v.z;
                let v = self.to_ring(v);
                shell.y = v.x;
                shell.z = self.to_compass(v).y;
            }
        }
        self.shell = body;
        // Gravity pulls the compass down.
        let down = self.to_ring(self.to_base(pose, DVec3::NEG_Y * gravity));
        let pull = (DQuat::from_rotation_x(self.now.y) * DVec3::NEG_Y).cross(down);
        let mut torque = DVec3::new(pull.z, pull.x, 0.0);
        // The needle looks north, or anywhere at all in a world with no north.
        if natural {
            self.target = DVec3::NEG_Z;
        } else {
            let any = |k: f64| DVec3::new(r() - 0.5, r() - 0.5, r() - 0.5) * 2.0 * k;
            self.stray_left -= 1;
            if self.stray_left < -1 {
                self.stray = any(1.0);
                self.stray_left = 5 + (r() * 10.0) as i32;
            }
            self.stray = (self.stray + any(0.3)).normalize_or_zero();
            self.target = (self.target * 0.5 + self.stray * 0.5).normalize_or_zero();
        }
        let target = self.target * if natural { 1.0 } else { 3.0 };
        let v = DQuat::from_rotation_y(-self.now.z) * self.to_compass(self.to_ring(self.to_base(pose, target)));
        torque.z += DVec3::NEG_Z.cross(v).y;
        if !natural {
            torque.z += (2.0 * r() - 1.0) * 2.1;
        }
        let drag = (self.speed + shell) * DAMPING;
        self.speed += torque / INERTIA - drag;
        let mut total = self.speed + shell;
        self.now += total;
        // `collide`: the second angle is stopped by the first limit.
        for (i, limit) in [(1, self.limits[0]), (0, self.limits[1])] {
            let m = if self.now[i] > 0.0 { 1.0 } else { -1.0 };
            if self.now[i] * m >= limit {
                self.now[i] = limit * m;
                if total[i] * m > 0.0 {
                    total[i] *= -0.9;
                }
            }
        }
        self.speed = total - shell;
    }
}

pub(super) fn client_tick(host: &mut dyn ClientHost) {
    let natural = host.local_player().and_then(|p| p.entity().level(&*host)).and_then(|l| l.dimension().id(&*host)).is_none_or(|d| !matches!(d.as_str(), "minecraft:the_nether" | "minecraft:the_end"));
    client(|c| {
        let now = c.ticks;
        c.gimbals.retain(|_, g| now <= g.seen + KEPT);
        for (pos, g) in &mut c.gimbals {
            let body = bodies::shown_body(pos.to_array()).map(|_| DQuat::from_mat3(&seen_pose(*pos).1).normalize());
            g.step(body, crate::physics::SABLE_GRAVITY, natural);
        }
    });
}

/// `GimbalSensorRenderer`.
pub(super) fn draw(draw: &mut dyn mod_api::BlockEntityDrawContext, pos: IVec3, s: &State<'_>, data: &Compound) {
    let powers = read(data);
    for d in FLAT {
        // `rotateToFace`: made for the north side.
        let yaw = match d {
            Direction::North => 0.0,
            Direction::South => 180.0,
            Direction::West => 90.0,
            _ => 270.0,
        };
        draw.push();
        draw.translate([0.5, 0.0, 0.5]);
        draw.rotate_about([0.0, 1.0, 0.0], yaw, [0.0; 3]);
        draw.translate([0.0, 0.0, -0.5]);
        crate::api::draw::tinted(draw, INDICATOR, redstone_color(powers[d as usize] as f32 / 15.0));
        draw.pop();
    }
    let partial = f64::from(draw.partial());
    let (base, at) = client(|c| {
        let seen = c.ticks;
        let g = c.gimbals.entry(pos).or_insert_with(Swing::new);
        g.seen = seen;
        g.base = if s.get("axis") == Some("x") { 270.0 } else { 0.0 };
        g.limits = [FIRST, SECOND].map(|k| f64::from(int(data, k, 45).abs()).to_radians());
        (g.base as f32, g.old + (g.now - g.old) * partial)
    });
    let at = match (crate::ponder::show::look(pos.to_array(), 0), crate::ponder::show::look(pos.to_array(), 1)) {
        (Some(x), Some(y)) => {
            let mut v = at;
            (v.x, v.y) = (f64::from(x), f64::from(y));
            v
        }
        _ => at,
    };
    let part = |draw: &mut dyn mod_api::BlockEntityDrawContext, name: &str| {
        draw.push();
        draw.translate([0.5; 3]);
        create::draw_model(draw, name, &[], None);
        draw.pop();
    };
    let deg = |v: f64| v.to_degrees() as f32;
    draw.push();
    turn(draw, DVec3::Y, base);
    turn(draw, DVec3::Z, deg(at.x));
    part(draw, RING);
    turn(draw, DVec3::X, deg(at.y));
    part(draw, COMPASS);
    turn(draw, DVec3::Y, deg(at.z));
    part(draw, NEEDLE);
    draw.pop();
}

pub(super) fn register() {
    use crate::api::{clipboard, display, goggles};
    for m in [RING, COMPASS, NEEDLE, INDICATOR] {
        crate::api::draw::load_model(m);
    }
    Amount {
        key: FIRST,
        // `isPrimaryAxis`: the sides across the block's axis.
        side_key: Some(|s, face| if (kinetics::axis_sign(IVec3::from_array(face)).0 == 0) == (s.get("axis") == Some("x")) { SECOND } else { FIRST }),
        title: "create.kinetics.valve_handle.rotated_angle",
        row: "⟲",
        above: Some("⟳"),
        format: "%s°",
        min: 0,
        max: values::Limit::Fixed(90),
        step: 1,
        default: 45,
        clipboard: "Settings",
        slot: |_, face, _| (face[1] == 0).then(|| (face, (DVec3::splat(0.5) + IVec3::from_array(face).as_dvec3() * 0.5).to_array())),
    }
    .register(GIMBAL);
    clipboard::settings(GIMBAL, "Settings", &[FIRST, SECOND]);
    goggles::info(GIMBAL, |host, t, tip| {
        let data = t.data(host).unwrap_or_default();
        let angle = |k| format!("{:.2}", float(&data, k, 0.0).to_degrees());
        tip.title(host.translate("block.simulated.gimbal_sensor").unwrap_or_default());
        tip.spans(1, sensors::line(host, "simulated.gimbal_sensor.x_angle", angle("x_angle"), goggles::RED));
        tip.spans(1, sensors::line(host, "simulated.gimbal_sensor.z_angle", angle("zz_angle"), 0xFF55_55FF));
    });
    const SHOWN: &[&str] = &["simulated.display_source.gimbal_sensor.x_angle", "simulated.display_source.gimbal_sensor.z_angle"];
    display::choice(GIMBAL, "simulated.display_source.gimbal_sensor.data", "GimbalSensorSelection", SHOWN, |host, level, pos, i| {
        let data = host.block_entity(level, pos)?.data(&*host)?;
        Some(sensors::number(f64::from(float(&data, ["x_angle", "zz_angle"][i.min(1)], 0.0)).to_degrees()))
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tilt_becomes_power() {
        assert_eq!(angles(DVec3::NEG_Y), (0.0, 0.0));
        let (x, z) = angles(DVec3::new(0.0, -1.0, 1.0));
        assert!((x.to_degrees() - 45.0).abs() < 1e-9 && z == 0.0);
        assert_eq!([power(x, 45), power(x, 90), power(-x, 45), power(x, 0)], [15, 7, 0, 0]);
    }

    #[test]
    fn needle_settles_north_and_hangs_down() {
        let mut g = Swing::new();
        for _ in 0..2000 {
            g.step(None, 11.0, true);
        }
        assert!(g.now.x.abs() < 0.01 && g.now.y.abs() < 0.01, "{}", g.now);
        assert!((g.now.z.rem_euclid(std::f64::consts::TAU).cos() - 1.0).abs() < 0.01, "{}", g.now);
    }
}
