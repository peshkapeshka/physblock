//! `EndSeaPhysics`, `EndSeaRenderer`, `EndSeaShadowRenderer` (Create Simulated, MIT): below a height
//! the void of the End carries contraptions, and glows in layers under them. The original draws the
//! outline of the contraptions into a picture from below and widens it ten times; here the outline is
//! a grid over each contraption.

use super::*;
use mod_api::{PayloadCodec, PipelineQuad, ToClient};

/// `EndSeaPhysics`: a file `data/<namespace>/end_sea/<name>.json`.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Sea {
    dimension: String,
    priority: Option<i64>,
    pub start: f64,
    /// Below zero the sea lies above `start`.
    pub gradient: f64,
    pub drag: f64,
}

impl Sea {
    fn read(text: &str) -> Option<Self> {
        let v: mod_api::serde_json::Value = mod_api::serde_json::from_str(text).ok()?;
        let number = |key: &str| match v.get(key) {
            None => Some(1.0),
            Some(n) => n.as_f64(),
        };
        let dimension = v.get("dimension")?.as_str()?;
        Some(Self {
            dimension: if dimension.contains(':') { dimension.to_owned() } else { format!("minecraft:{dimension}") },
            priority: v.get("priority").and_then(|p| p.as_i64()),
            start: v.get("start_y")?.as_f64()?,
            gradient: number("depth_gradient")?,
            drag: number("drag")?,
        })
    }

    /// `(startY - y) * depthGradient`, if `y` is in the sea.
    pub fn depth(&self, y: f64) -> Option<f64> {
        Some((self.start - y) * self.gradient).filter(|d| *d >= 0.0)
    }
}

/// `addKeyWithPriority`.
fn add(all: &mut Vec<Sea>, new: Sea) {
    match all.iter_mut().find(|s| s.dimension == new.dimension) {
        None => all.push(new),
        Some(old) => {
            if old.priority.is_none() || new.priority > old.priority {
                *old = new;
            }
        }
    }
}

/// `None` until the data packs were read (on a client: until the server told).
static SEAS: Mutex<Option<Vec<Sea>>> = Mutex::new(None);

fn seas() -> std::sync::MutexGuard<'static, Option<Vec<Sea>>> {
    SEAS.lock().unwrap_or_else(|e| e.into_inner())
}

pub(super) fn clear_server() {
    *seas() = None;
}

pub(crate) fn sea(dim: &str) -> Option<Sea> {
    seas().as_ref()?.iter().find(|s| s.dimension == dim).cloned()
}

/// `ClientboundEndSeaPacket`: one line of JSON for each sea.
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct Seas {
    pub text: String,
}

pub(crate) static TO_CLIENT: OnceLock<ToClient<Seas>> = OnceLock::new();

pub fn heard(m: Seas) {
    let mut all = Vec::new();
    m.text.lines().filter_map(Sea::read).for_each(|s| add(&mut all, s));
    *seas() = Some(all);
}

/// `ReloadListener.apply`, after every reload and before anybody joins; then everybody is told.
pub(crate) fn load(host: &mut dyn ServerHost) {
    let mut lines = String::new();
    for id in host.list_resources(mod_api::PackType::ServerData, "end_sea", ".json") {
        let text = host.resource(mod_api::PackType::ServerData, &id).and_then(|b| String::from_utf8(b.to_vec()).ok()).unwrap_or_default();
        if Sea::read(&text).is_some() {
            lines += &(text.split_whitespace().collect::<Vec<_>>().join(" ") + "\n");
        } else {
            eprintln!("physblock: end sea {id:?} cannot be read");
        }
    }
    let m = Seas { text: lines };
    heard(m.clone());
    if let Some(t) = TO_CLIENT.get() {
        for p in host.players().server_players() {
            let _ = t.send(host, p, &m);
        }
    }
}

/// `EndSeaPhysics.physicsTick`, in every part of a tick.
pub(crate) fn physics_substep(scene: &mut crate::physics::Scene, dim: &str, dt: f64) {
    let Some(sea) = sea(dim) else { return };
    for id in scene.body_ids() {
        scene.end_sea(id, dt, &sea);
    }
}

fn bodies_tick(host: &mut dyn ServerHost, b: &mut Bodies<'_>) {
    if seas().is_none() {
        load(host);
    }
    let Some(sea) = sea(b.dimension) else { return };
    let on: Vec<_> = host
        .players()
        .server_players()
        .into_iter()
        .filter(|p| p.level(&*host) == Some(b.level))
        .filter(|p| {
            let Some(feet) = p.entity().position(&*host) else { return false };
            let body = b.standing(feet);
            body.and_then(|id| b.center_of_mass(id)).is_some_and(|c| sea.depth(c[1]).is_some())
        })
        .collect();
    for p in on {
        awards::award(host, p, "call_of_the_void");
    }
}

// ───────────────────────── client ─────────────────────────

/// `LAYER_COLORS`, which the original makes one long before it uses them.
const COLORS: [[f64; 3]; 16] = [
    [0.022087, 0.098399, 0.110818],
    [0.011892, 0.095924, 0.089485],
    [0.027636, 0.101689, 0.100326],
    [0.046564, 0.109883, 0.114838],
    [0.064901, 0.117696, 0.097189],
    [0.063761, 0.086895, 0.123646],
    [0.084817, 0.111994, 0.166380],
    [0.097489, 0.154120, 0.091064],
    [0.106152, 0.131144, 0.195191],
    [0.097721, 0.110188, 0.187229],
    [0.133516, 0.138278, 0.148582],
    [0.070006, 0.243332, 0.235792],
    [0.196766, 0.142899, 0.214696],
    [0.047281, 0.315338, 0.321970],
    [0.204675, 0.390010, 0.302066],
    [0.080955, 0.314821, 0.661491],
];
const LAYERS: i32 = 48;
/// How far below a contraption it still glows.
const REACH: f64 = 9.0;
/// The glow reaches this far past the sides of a contraption.
const GROWN: f64 = 2.5;

static TICKS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

pub(super) fn client_tick() {
    TICKS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

/// A contraption seen from below: the height of its underside and the strength for each square.
fn outline(pose: &crate::physics::BodyPose, cells: &[IVec3], size: f64) -> HashMap<(i32, i32), (f64, f64)> {
    let mut grid: HashMap<(i32, i32), (f64, f64)> = HashMap::new();
    let m = rapier3d_f64::glamx::DMat3::from_quat(pose.rotation);
    let half = (m.x_axis.abs() + m.y_axis.abs() + m.z_axis.abs()) * 0.5;
    for c in cells {
        let mid = pose.to_world(c.as_dvec3() + 0.5);
        let range = |v: f64, h: f64| ((v - h) / size - 0.5).ceil() as i32..=((v + h) / size - 0.5).floor() as i32;
        for x in range(mid.x, half.x) {
            for z in range(mid.z, half.z) {
                let off = DVec3::new((f64::from(x) + 0.5) * size - mid.x, 0.0, (f64::from(z) + 0.5) * size - mid.z);
                if (pose.rotation.inverse() * off).abs().max_element() > 0.55 {
                    continue;
                }
                let e = grid.entry((x, z)).or_insert((f64::MAX, 1.0));
                e.0 = e.0.min(mid.y - half.y);
            }
        }
    }
    // Around it the glow falls off with the distance to the nearest square of the contraption.
    let wide = (GROWN / size).round() as i32;
    let edge: Vec<_> = grid
        .iter()
        .filter(|(k, _)| [(-1, 0), (1, 0), (0, -1), (0, 1)].iter().any(|d| !grid.contains_key(&(k.0 + d.0, k.1 + d.1))))
        .map(|(&k, v)| (k, v.0))
        .collect();
    let mut near: HashMap<(i32, i32), (f64, f64)> = HashMap::new();
    for ((x, z), y) in edge {
        for (dx, dz) in (-wide..=wide).flat_map(|a| (-wide..=wide).map(move |b| (a, b))) {
            let k = (x + dx, z + dz);
            let far = f64::from(dx * dx + dz * dz).sqrt();
            if far > f64::from(wide) || grid.contains_key(&k) {
                continue;
            }
            let e = near.entry(k).or_insert((f64::MAX, y));
            if (far, y) < *e {
                *e = (far, y);
            }
        }
    }
    grid.extend(near.into_iter().map(|(k, (far, y))| (k, (y, falloff(far / f64::from(wide + 1))))));
    grid
}

/// Neighbouring squares that look the same as one strip: x from, x to, z, height, strength.
fn strips(grid: &HashMap<(i32, i32), (f64, f64)>) -> Vec<(i32, i32, i32, f64, f64)> {
    let mut all: Vec<_> = grid.iter().map(|(&(x, z), &(y, s))| (z, x, y, s)).collect();
    all.sort_by_key(|a| (a.0, a.1));
    let mut out: Vec<(i32, i32, i32, f64, f64)> = Vec::new();
    for (z, x, y, s) in all {
        match out.last_mut() {
            Some(l) if l.2 == z && l.1 == x && (l.3 - y).abs() < 0.05 && (l.4 - s).abs() < 0.02 => l.1 = x + 1,
            _ => out.push((x, x + 1, z, y, s)),
        }
    }
    out
}

/// 1 at 0, nothing from 1 on, soft at both ends.
fn falloff(part: f64) -> f64 {
    ((part.clamp(0.0, 1.0) * std::f64::consts::PI).cos() * 0.5 + 0.5).powf(1.5)
}

/// The strength of the layer at `plane` under something whose underside is at `y`.
fn strength(y: f64, plane: f64) -> f64 {
    if y < plane { 0.0 } else { falloff((y - plane) / REACH) }
}

pub(super) fn draw_world(host: &dyn ClientHost, draw: &mut dyn mod_api::WorldDrawContext, partial: f32) {
    let Some(start) = host
        .local_player()
        .and_then(|p| p.entity().level(host))
        .and_then(|l| l.dimension().id(host))
        .and_then(|d| sea(d.as_str()))
        .map(|s| s.start)
    else {
        return;
    };
    let time = (f64::from(TICKS.load(std::sync::atomic::Ordering::Relaxed)) + f64::from(partial)) / 2000.0;
    for (id, cells) in crate::client::all_cells() {
        let Some(pose) = crate::client::frame_pose(id, f64::from(partial)) else { continue };
        let low = cells.iter().map(|c| pose.to_world(c.as_dvec3() + 0.5).y).fold(f64::MAX, f64::min) - 0.9;
        if low > start + REACH {
            continue;
        }
        // Large contraptions get a coarser outline, so that they fit in.
        for size in [0.5, 1.0, 2.0, 4.0] {
            let strips = strips(&outline(&pose, &cells, size));
            let usage = draw.usage();
            let room = (usage.quad_capacity.saturating_sub(usage.quads) / 2) as usize;
            if strips.len() * 20 > room.min(12_000) {
                continue;
            }
            let mut quads = Vec::new();
            for i in 0..LAYERS {
                let plane = start - f64::from(i) / 2.0;
                let c = DVec3::from_array(COLORS[i as usize % COLORS.len()]).normalize();
                let rgb = c.to_array().iter().fold(0u32, |a, v| a << 8 | (v * 255.0).round() as u32);
                for &(x0, x1, z, y, s) in &strips {
                    let alpha = (strength(y, plane) * s * 255.0).round() as u32;
                    if alpha == 0 {
                        continue;
                    }
                    let (xa, xb, za, zb) = (f64::from(x0) * size, f64::from(x1) * size, f64::from(z) * size, f64::from(z + 1) * size);
                    // The picture repeats every 25 blocks and wanders; only its fraction counts.
                    let (u, v) = (|x: f64| (x + 128.0) / 25.0 + c.x + c.y, |z: f64| (z + 128.0) / 25.0 + time.fract());
                    let (u0, v0) = (u(xa).floor(), v(za).floor());
                    let corner = |x: f64, z: f64| ([x, plane, z], [(u(x) - u0) as f32, (v(z) - v0) as f32]);
                    let all = [corner(xa, za), corner(xa, zb), corner(xb, zb), corner(xb, za)];
                    quads.push(PipelineQuad::new(all.map(|a| a.0), all.map(|a| a.1), alpha << 24 | rgb));
                }
            }
            crate::chassisrange::sea(draw, &quads);
            break;
        }
    }
}

pub(super) fn register(_r: &mut dyn Registrar) {
    bodies::on_tick(bodies_tick);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_outline_grows_and_fades() {
        let pose = crate::physics::BodyPose { origin: DVec3::new(0.0, -41.0, 0.0), rotation: DQuat::IDENTITY, com_local: DVec3::ZERO };
        let grid = outline(&pose, &[IVec3::ZERO], 0.5);
        assert_eq!(grid.values().filter(|v| v.1 == 1.0).count(), 4);
        assert!(grid.values().all(|v| (v.0 + 41.0).abs() < 1e-9));
        let side = |x: i32| grid[&(x, 0)].1;
        assert!((2..6).all(|x| side(x) > side(x + 1)) && side(2) > 0.8 && side(6) > 0.0 && side(6) < 0.2, "{} {}", side(2), side(6));
        assert!(!grid.contains_key(&(7, 0)));
        assert!(strips(&grid).len() < grid.len());
    }

    #[test]
    fn a_data_pack_can_change_the_sea() {
        let read = |t: &str| Sea::read(t).unwrap();
        let own = read(r#"{"dimension":"minecraft:the_end","priority":1,"start_y":-40}"#);
        assert_eq!((own.gradient, own.drag, own.depth(-41.0), own.depth(-39.0)), (1.0, 1.0, Some(1.0), None));
        let mut all = vec![];
        add(&mut all, own.clone());
        add(&mut all, read(r#"{"dimension":"the_end","start_y":5}"#));
        assert_eq!(all, [own.clone()]);
        add(&mut all, read(r#"{"dimension":"the_end","priority":2,"start_y":5,"depth_gradient":0.5}"#));
        assert_eq!((all.len(), all[0].depth(3.0)), (1, Some(1.0)));
        assert!(Sea::read(r#"{"dimension":"the_end"}"#).is_none());
    }

    #[test]
    fn layers_glow_only_below() {
        assert_eq!(strength(-41.0, -40.0), 0.0);
        assert_eq!(strength(-41.0, -41.0), 1.0);
        assert_eq!(strength(-41.0, -51.5), 0.0);
    }
}
