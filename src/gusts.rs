//! `GustParticle` of Create Aeronautics (MIT): three slanted sheets of air that shoot out of a hole in a balloon.
use rapier3d_f64::glamx::{DQuat, DVec3, IVec3};
use mod_api::{ClientHost, PayloadCodec, PipelineQuad, ServerHost, ToClient};
use std::f64::consts::{FRAC_PI_2, PI};
use std::sync::{Mutex, OnceLock};

/// A gust at a cell of the world or of a structure, told to everybody who can see it.
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct Blown {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    /// `Direction.getRotation`: down, up, north, south, west, east.
    pub way: i32,
}

pub(crate) static TO_CLIENT: OnceLock<ToClient<Blown>> = OnceLock::new();

/// One sheet: middle, turn, picture (0 to 2) and age in ticks.
struct Sheet {
    cell: IVec3,
    middle: DVec3,
    turn: DQuat,
    picture: usize,
    age: i32,
}

static SHEETS: Mutex<Vec<Sheet>> = Mutex::new(Vec::new());

fn sheets<T>(f: impl FnOnce(&mut Vec<Sheet>) -> T) -> T {
    f(&mut SHEETS.lock().unwrap_or_else(|e| e.into_inner()))
}

const LIFETIME: i32 = 9;
/// How far particles without `force` are sent.
const RANGE: f64 = 64.0;

pub(crate) fn tell(host: &mut dyn ServerHost, dim: &str, cell: IVec3, way: IVec3, shown: DVec3) {
    let Some(t) = TO_CLIENT.get() else { return };
    let way = [IVec3::NEG_Y, IVec3::Y, IVec3::NEG_Z, IVec3::Z, IVec3::NEG_X, IVec3::X].iter().position(|w| *w == way).unwrap_or(1) as i32;
    let m = Blown { x: cell.x, y: cell.y, z: cell.z, way };
    for p in host.players().server_players() {
        let Some(level) = p.entity().level(&*host) else { continue };
        if level.dimension().id(&*host).as_deref() == Some(dim) && p.entity().position(&*host).is_some_and(|p| DVec3::from_array(p).distance(shown) < RANGE) {
            let _ = t.send(host, p, &m);
        }
    }
}

/// `Direction.getRotation`: turns up to the direction.
fn rotation(way: i32) -> DQuat {
    let flat = |z: f64| DQuat::from_rotation_x(FRAC_PI_2) * DQuat::from_rotation_z(z);
    match way {
        0 => DQuat::from_rotation_x(PI),
        2 => flat(PI),
        3 => flat(0.0),
        4 => flat(FRAC_PI_2),
        5 => flat(-FRAC_PI_2),
        _ => DQuat::IDENTITY,
    }
}

/// `GustEntity.spawnClientEffects`: each of the three sheets stays away one time in ten.
pub fn heard(m: Blown) {
    let rand = crate::fx::rand;
    let cell = IVec3::new(m.x, m.y, m.z);
    let mut new = Vec::new();
    for i in 0..3 {
        if rand() < 0.1 {
            continue;
        }
        let nudge = || (rand() - 0.5) * 12f64.to_radians();
        let turn = rotation(m.way)
            * DQuat::from_rotation_y(PI * 2.0 / 3.0 * f64::from(i))
            * DQuat::from_rotation_z((-10f64).to_radians())
            * DQuat::from_rotation_x(nudge())
            * DQuat::from_rotation_z(nudge())
            * DQuat::from_rotation_y(nudge());
        let middle = cell.as_dvec3() + 0.5 + turn * DVec3::new(0.5, 0.5, 0.0);
        new.push(Sheet { cell, middle, turn, picture: ((rand() * 3.0) as usize).min(2), age: 0 });
    }
    sheets(|all| all.extend(new));
}

pub(crate) fn tick() {
    sheets(|all| {
        all.iter_mut().for_each(|s| s.age += 1);
        all.retain(|s| s.age <= LIFETIME);
    });
}

pub(crate) fn clear() {
    sheets(Vec::clear);
}

/// Part of the picture shown at this age: eight frames side by side, 16 of them a second.
fn frame(age: i32) -> [f32; 2] {
    let n = (age as f32 / 20.0 * 16.0).floor().min(7.0);
    [n / 8.0, (n + 1.0) / 8.0]
}

pub(crate) fn draw_world(host: &dyn ClientHost, draw: &mut dyn mod_api::WorldDrawContext, partial: f32) {
    let level = host.local_player().and_then(|p| p.entity().level(host));
    let mut out: [Vec<PipelineQuad>; 3] = Default::default();
    sheets(|all| {
        for s in all.iter() {
            let (body, local) = crate::kinetics::client_key(s.cell);
            let pose = if body == 0 { None } else {
                let Some(p) = crate::client::frame_pose(body, f64::from(partial)) else { continue };
                Some(p)
            };
            let shift = (local - s.cell).as_dvec3();
            let at = |p: DVec3| pose.as_ref().map_or(p, |b| b.to_world(p + shift));
            let corner = |x: f64, y: f64| at(s.middle + s.turn * DVec3::new(x, y, 0.0) * 2.0).to_array();
            let [u0, u1] = frame(s.age);
            // `getLightColor`: the light where the sheet is.
            let here = at(s.middle).floor().as_ivec3().to_array();
            let light = level.map_or(15, |l| {
                let of = |k| l.brightness(host, k, here).unwrap_or(0) as i32;
                of(mod_api::LightLayer::Block).max(of(mod_api::LightLayer::Sky))
            });
            let shade = (255 * (light + 3) / 18).clamp(40, 255) as u32;
            let color = 0x40 << 24 | shade << 16 | shade << 8 | shade;
            let mut front = PipelineQuad::spanning([corner(1.0, -1.0), corner(1.0, 1.0), corner(-1.0, 1.0), corner(-1.0, -1.0)], color);
            front.uv = [[u1, 1.0], [u1, 0.0], [u0, 0.0], [u0, 1.0]];
            let mut back = PipelineQuad::spanning([corner(-1.0, -1.0), corner(-1.0, 1.0), corner(1.0, 1.0), corner(1.0, -1.0)], color);
            back.uv = [[u0, 1.0], [u0, 0.0], [u1, 0.0], [u1, 1.0]];
            out[s.picture].extend([front, back]);
        }
    });
    crate::chassisrange::gusts(draw, &out);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn up_is_turned_to_the_hole() {
        for (i, d) in [DVec3::NEG_Y, DVec3::Y, DVec3::NEG_Z, DVec3::Z, DVec3::NEG_X, DVec3::X].into_iter().enumerate() {
            assert!((rotation(i as i32) * DVec3::Y - d).length() < 1e-9, "{d}");
        }
    }

    #[test]
    fn all_eight_frames_are_shown() {
        assert_eq!(frame(0), [0.0, 0.125]);
        assert_eq!(frame(LIFETIME), [0.875, 1.0]);
    }
}
