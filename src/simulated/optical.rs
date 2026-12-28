//! `OpticalSensorBlock`, its block entity, `LaserBehaviour` and `AbstractLaserRenderer`.

use super::*;
use crate::api::filters::{self, Place, Slot};
use crate::api::values::{self, Amount};

pub(super) const OPACITY: &str = "Opacity";
/// Distance of the last hit and the block that passed the filter.
const DISTANCE: &str = "PbDistance";
const FOUND: &str = "PbFound";

/// `getDirection`: where it looks.
fn target(s: &State<'_>) -> Direction {
    match s.get("target") {
        Some("ceiling") => Direction::Up,
        Some("floor") => Direction::Down,
        _ => s.facing().unwrap_or(Direction::North),
    }
}

fn length(data: &Compound) -> f64 {
    f64::from(int(data, VALUE, i32::MAX).clamp(1, crate::cfg::SIM_OPTICAL_SENSOR_RANGE.get().max(1))) + 0.5
}

/// `tryApplyDye`: grey dyes, by the brightness of their text colour squared.
pub(super) fn opacity_of(item: &str) -> Option<f32> {
    let grey = match item {
        "minecraft:white_dye" => 255.0,
        "minecraft:light_gray_dye" => 211.0,
        "minecraft:gray_dye" => 128.0,
        "minecraft:black_dye" => 0.0,
        _ => return None,
    };
    let v = grey / 255.0f32;
    Some(v * v)
}

pub(super) fn dye(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, held: &str) -> bool {
    let (Some(v), Some(be)) = (opacity_of(held), host.block_entity(level, pos.to_array())) else { return false };
    let mut data = Compound::new();
    data.insert(OPACITY.into(), Tag::Float(v.to_bits()));
    let _ = be.merge_data(host, data);
    host.block_entity_sync(pos.to_array());
    if let Some(dim) = level.dimension().id(&*host).map(|d| d.as_str().to_owned()) {
        create::play_at_pub(host, &dim, "minecraft:item.dye.use", pos.as_dvec3() + 0.5, 0.3, 1.0);
    }
    true
}

/// `checkFilter`: the block at the end of the beam, if the filter lets it pass.
fn passes(host: &mut dyn ServerHost, level: LevelRef, filter: Option<&mod_api::ItemStack>, hit: [i32; 3]) -> Option<String> {
    let state = state_at(&*host, level, IVec3::from_array(hit))?;
    let block = kinetics::block_of(&state).to_owned();
    let Some(item) = filter else { return Some(block) };
    if let Some(wanted) = filters::fluid(&*host, item)
        && let Some(there) = level.fluid_state(&*host, hit).and_then(|f| fluid_id(&*host, f))
    {
        return (wanted == there).then_some(block);
    }
    let id = mod_api::Identifier::parse(&block).ok()?;
    let stack = mod_api::ItemStack::new(host.item_key(&id)?, 1)?;
    filters::test(&*host, level, Some(item), &stack).then_some(block)
}

/// The still kind of a fluid that is there at all.
fn fluid_id(host: &dyn Host, f: mod_api::FluidState) -> Option<String> {
    let name = f.fluid.id(host).as_str().replace(":flowing_", ":");
    (name != "minecraft:empty").then_some(name)
}

pub(super) fn tick(t: &mut Ticked<'_>) {
    let s = State::new(t.state);
    let filter = filters::item(&*t.host, t.data);
    let fluids = filter.as_ref().is_some_and(|f| filters::fluid(&*t.host, f).is_some());
    let reach = length(t.data);
    let Some(got) = probe(t.dim, t.pos, Want::Ray(vec(target(&s)), reach, fluids)) else { return };
    let hit = got.hit.filter(|h| h.block != t.pos.to_array());
    let found = hit.and_then(|h| passes(t.host, t.level, filter.as_ref(), h.block));
    let distance = hit.map_or(reach, |h| h.distance.min(reach));
    t.put(FOUND, Tag::String(found.as_deref().unwrap_or_default().into()), false);
    if (f64::from(float(t.data, DISTANCE, 0.0)) - distance).abs() > 1e-4 {
        t.put(DISTANCE, Tag::Double(distance.to_bits()), false);
    }
    let power = strength(distance, reach);
    let state = s.with("powered", if found.is_some() { "true" } else { "false" });
    let flipped = state != t.state;
    if flipped {
        set_state(t.host, t.level, t.pos, &state, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS);
    }
    if give(t.dim, t.pos, [power; 6]) || flipped {
        t.update(&state, &[t.pos]);
    }
}

fn strength(distance: f64, reach: f64) -> i32 {
    ((reach - distance) * 15.0 / reach).round() as i32
}

// ───────────────────────── client ─────────────────────────

pub(in crate::simulated) struct Laser {
    dir: IVec3,
    reach: f64,
    fluids: bool,
    rgb: u32,
    alpha: f32,
    /// `getLaserScale`, and whether something alive stops the beam.
    scale: f64,
    alive: bool,
    /// How far the beam gets, by the last tick's ray.
    shown: f64,
    seen: u64,
}

pub(super) fn seen(host: &dyn ClientHost, draw: &mut dyn mod_api::BlockEntityDrawContext, pos: IVec3, s: &State<'_>, data: &Compound) {
    let reach = length(data);
    let fluids = filters::item(host, data).is_some_and(|f| filters::fluid(host, &f).is_some());
    // The original passes green for blue, so a lit beam is green.
    let rgb = if s.is("powered") { 0x00_CC0D } else { 0xBF_2626 };
    let alpha = 0.4 * float(data, OPACITY, 1.0).clamp(0.0, 1.0);
    if scene(draw, pos, vec(target(s)), reach, rgb, alpha, 0.378) {
        return;
    }
    client(|c| {
        let seen = c.ticks;
        let shown = c.lasers.get(&pos).map_or(reach, |l| l.shown);
        c.lasers.insert(pos, Laser { dir: vec(target(s)), reach, fluids, rgb, alpha, scale: 0.378, alive: false, shown, seen });
    });
}

/// The beam inside a Ponder scene, as far as the point the story gives (`setVirtualHitPos`).
fn scene(draw: &mut dyn mod_api::BlockEntityDrawContext, pos: IVec3, dir: IVec3, reach: f64, rgb: u32, alpha: f32, scale: f64) -> bool {
    let Some((f, p)) = crate::ponder::show::at(pos.to_array()) else { return false };
    let center = DVec3::splat(0.5);
    let hit = f.stage.cells.get(&p).and_then(|c| c.data.get("Hit")).and_then(|v| v.as_array()).filter(|v| v.len() == 3);
    let length = hit.map_or(reach, |v| {
        let to = DVec3::from_array(std::array::from_fn(|i| v[i].as_f64().unwrap_or(0.0) - f64::from(p[i])));
        (to - center).dot(dir.as_dvec3()) - 0.5
    });
    draw.unlit(true);
    for (points, color) in sides(center, dir.as_dvec3(), length.max(0.0), reach, scale, f64::from(alpha)) {
        draw.quad("physblock:ponder/outline_white", points.map(|p| p.map(|v| v as f32)), [4.0, 4.0, 12.0, 12.0], color << 24 | rgb);
    }
    draw.unlit(false);
    true
}

/// The four sides of a beam in its own cell, cut where it fades; the alpha of each piece.
fn sides(center: DVec3, ahead: DVec3, length: f64, reach: f64, scale: f64, alpha: f64) -> Vec<([[f64; 3]; 4], u32)> {
    let (u, v) = (ahead.any_orthonormal_vector(), ahead.cross(ahead.any_orthonormal_vector()));
    let start = center + ahead * 0.4375;
    let share = length / reach;
    let half = |z: f64| scale * (0.5 + share / 10.0 * (z / (length + 0.5)));
    let fade = |z: f64| (1.0 - share * (z / (length + 0.5))) * (1.0 - ((z - length) * 2.0).clamp(0.0, 1.0));
    let steps = 8 + (length / 2.0) as usize;
    let cuts: Vec<f64> = (0..=steps).map(|i| length * i as f64 / steps as f64).chain((1..=5).map(|i| length + 0.1 * f64::from(i))).collect();
    let mut out = vec![];
    for w in cuts.windows(2) {
        let (a, b) = (w[0], w[1]);
        let color = (alpha * fade((a + b) / 2.0) * 255.0).clamp(0.0, 255.0) as u32;
        for (side, across) in [(u, v), (v, -u), (-u, -v), (-v, u)] {
            let p = |z: f64, k: f64| (start + ahead * z + (side + across * k) * half(z)).to_array();
            if color > 0 {
                out.push(([p(a, -1.0), p(a, 1.0), p(b, 1.0), p(b, -1.0)], color));
            }
        }
    }
    out
}

/// The beam of a laser pointer.
pub(super) fn beam(draw: &mut dyn mod_api::BlockEntityDrawContext, pos: IVec3, dir: IVec3, reach: f64, rgb: u32, alpha: f32) {
    if scene(draw, pos, dir, reach, rgb, alpha, 0.48) {
        return;
    }
    client(|c| {
        let seen = c.ticks;
        let shown = c.lasers.get(&pos).map_or(reach, |l| l.shown);
        c.lasers.insert(pos, Laser { dir, reach, fluids: false, rgb, alpha, scale: 0.48, alive: true, shown, seen });
    });
}

pub(super) fn client_tick(host: &mut dyn ClientHost) {
    let Some(level) = host.local_player().and_then(|p| p.entity().level(&*host)) else { return };
    let rays: Vec<(IVec3, IVec3, f64, bool, bool)> = client(|c| {
        let now = c.ticks;
        // Its bounds cover the beam: not drawn is out of sight or gone.
        c.lasers.retain(|_, l| now <= l.seen + 3);
        c.lasers.iter().map(|(p, l)| (*p, l.dir, l.reach, l.fluids, l.alive)).collect()
    });
    for (pos, dir, reach, fluids, alive) in rays {
        let (at, axes) = seen_pose(pos);
        let from = at + axes * (dir.as_dvec3() * 0.5001);
        let to = from + axes * (dir.as_dvec3() * reach);
        let hit = crate::api::rays::seen(&*host, level, from.to_array(), to.to_array(), fluids);
        let mut end = hit.map(|h| h.distance);
        if alive && let Some(e) = entity(&*host, level, from, to) && end.is_none_or(|b| e < b) {
            end = Some(e);
        }
        let shown = end.map_or(reach, |d| d - 0.1);
        client(|c| if let Some(l) = c.lasers.get_mut(&pos) {
            l.shown = shown;
        });
    }
}

pub(super) fn bounds(s: &State<'_>, data: &Compound, out: &mut [f32; 6]) {
    let d = vec(target(s)).as_vec3() * length(data) as f32;
    for i in 0..3 {
        out[i] = out[i].min(d[i]);
        out[i + 3] = out[i + 3].max(1.0 + d[i]);
    }
}

/// `createLaser`: four sides that widen a little and fade along the way; the half block past
/// the end runs out evenly.
pub(super) fn draw_world(draw: &mut dyn mod_api::WorldDrawContext, partial: f32) {
    let beams: Vec<(IVec3, IVec3, f64, f64, u32, f32, f64)> = client(|c| c.lasers.iter().map(|(p, l)| (*p, l.dir, l.reach, l.shown.max(0.0), l.rgb, l.alpha, l.scale)).collect());
    let mut quads = Vec::new();
    for (pos, dir, reach, length, rgb, alpha, scale) in beams {
        let alpha = f64::from(alpha);
        if alpha <= 0.0 {
            continue;
        }
        let center = pos.as_dvec3() + 0.5;
        let at = |p: DVec3| DVec3::from_array(bodies::shown_frame(p.to_array(), partial));
        let ahead = dir.as_dvec3();
        let (u, v) = (ahead.any_orthonormal_vector(), ahead.cross(ahead.any_orthonormal_vector()));
        let (from, along, u, v) = (at(center), at(center + ahead) - at(center), at(center + u) - at(center), at(center + v) - at(center));
        let start = from + along * 0.4375;
        let share = length / reach;
        // Half the width at `z` along the beam, and its alpha there.
        let half = |z: f64| scale * (0.5 + share / 10.0 * (z / (length + 0.5)));
        let fade = |z: f64| {
            let whole = 1.0 - share * (z / (length + 0.5));
            whole * ((length + 0.5 - z) * 2.0).clamp(0.0, 1.0)
        };
        let steps = 8 + (length / 2.0) as usize;
        let cuts: Vec<f64> = (0..=steps).map(|i| length * i as f64 / steps as f64).chain((1..=5).map(|i| length + 0.1 * f64::from(i))).collect();
        for w in cuts.windows(2) {
            let (a, b) = (w[0], w[1]);
            let color = (alpha * fade((a + b) / 2.0) * 255.0).clamp(0.0, 255.0) as u32;
            if color == 0 {
                continue;
            }
            for (side, across) in [(u, v), (v, -u), (-u, -v), (-v, u)] {
                let p = |z: f64, k: f64| (start + along * z + (side + across * k) * half(z)).to_array();
                quads.push(mod_api::WorldQuad::new([p(a, -1.0), p(a, 1.0), p(b, 1.0), p(b, -1.0)], color << 24 | rgb, mod_api::WorldDepth::Tested));
            }
        }
    }
    if !quads.is_empty() {
        let _ = draw.quads(&quads);
    }
}

/// `FilterValueBoxTransform`: on top and below, or on the two faces of `facing` when it looks up or down.
pub(super) fn places(s: &State<'_>) -> Vec<Place> {
    let facing = s.facing().unwrap_or(Direction::North);
    let sides = if s.get("target") == Some("wall") { [Direction::Up, Direction::Down] } else { [facing, crate::api::opposite(facing)] };
    sides
        .map(|d| Place {
            face: vec(d).to_array(),
            center: (DVec3::splat(0.5) + vec(d).as_dvec3() * (7.5 / 16.0)).to_array(),
            turn: if d == Direction::Up { 180.0 - horizontal_angle(facing) } else { 0.0 },
        })
        .into()
}

pub(super) fn register() {
    use crate::api::display;
    Slot { places, accepts: |_, _| true }.register(OPTICAL);
    Amount {
        key: VALUE,
        side_key: None,
        title: "simulated.optical_sensor.max_length",
        row: "simulated.unit.length_blocks",
        above: None,
        format: "%s",
        min: 1,
        max: values::Limit::Set(crate::cfg::SIM_OPTICAL_SENSOR_RANGE),
        step: 1,
        default: i32::MAX,
        clipboard: "Settings",
        slot: |s, face, _| {
            let f = IVec3::from_array(face);
            (f == -vec(target(s))).then(|| (face, (DVec3::splat(0.5) + f.as_dvec3() * (7.5 / 16.0)).to_array()))
        },
    }
    .register(OPTICAL);
    crate::api::clipboard::settings(OPTICAL, "OpticalSensor", &[OPACITY]);
    const SHOWN: &[&str] = &["simulated.display_source.optical_sensor.detected_block", "simulated.display_source.optical_sensor.block_distance"];
    display::choice(OPTICAL, "simulated.display_source.optical_sensor.data", "OpticalSensorSelection", SHOWN, |host, level, pos, i| {
        let data = host.block_entity(level, pos)?.data(&*host)?;
        let found = match data.get(&FOUND.into()) {
            Some(Tag::String(s)) if !s.to_string_lossy().is_empty() => s.to_string_lossy(),
            _ => return Some("No Block Detected".to_owned()),
        };
        if i == 0 {
            return display::block_name(&*host, &found);
        }
        let d = float(&data, DISTANCE, 0.0);
        Some(format!("{} block{}", sensors::number(f64::from(d)), if d == 1.0 { "" } else { "s" }))
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nearer_is_stronger() {
        assert_eq!([strength(0.0, 15.5), strength(15.5, 15.5), strength(7.75, 15.5)], [15, 0, 8]);
        assert_eq!(opacity_of("minecraft:black_dye"), Some(0.0));
        assert_eq!(opacity_of("minecraft:red_dye"), None);
    }

    #[test]
    fn filter_is_never_on_the_eye() {
        for t in ["floor", "wall", "ceiling"] {
            let s = format!("simulated:optical_sensor[facing=east,powered=false,target={t}]");
            let s = State::new(&s);
            assert!(places(&s).iter().all(|p| p.face != vec(target(&s)).to_array() && p.face != (-vec(target(&s))).to_array()));
        }
    }
}
