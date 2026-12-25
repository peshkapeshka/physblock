//! Create 6.0.10-280 (MIT), `compat/jei/category/animations/*` (AnimatedKinetics, -Millstone,
//! -CrushingWheels, -Press, -Mixer, -BlazeBurner, -Saw, -Deployer, -Spout, -ItemDrain,
//! -Crafter) and `ProcessingViaFanCategory`: the same parts, turned, scaled and timed as there.
//! The models are read from the enabled Create resources on demand; nothing is copied, and the
//! scenes are GUI geometry of their own: no machine of the world is touched.
use mod_api::{BlockState, ClientHost, DrawContext, Identifier, PackType, Scene, SceneBlock, SceneTexturedQuad, SceneView, SceneWithQuadsError, serde_json::Value};
use std::{
    collections::HashMap,
    sync::{Mutex, OnceLock},
};

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Machine {
    Mill,
    Crush,
    /// Over a basin or alone; the number is the step's (`AnimatedKinetics.offset`).
    Press(bool, u32),
    Mixer,
    /// Seething (superheated) or kindled.
    Burner(bool),
    Saw,
    Deploy(u32),
    Spout(super::Fluid, u32),
    Drain(super::Fluid),
    Crafter,
    /// The fan, blowing through this block.
    Fan(&'static str),
}

/// One face of a block model: `corner` in blocks, `uv` in parts of the sprite.
#[derive(Clone, Debug, PartialEq)]
struct Face {
    sprite: String,
    corner: [[f32; 3]; 4],
    uv: [[f32; 2]; 4],
}
type Cache = HashMap<&'static str, Option<Vec<Face>>>;
static MODELS: OnceLock<Mutex<Cache>> = OnceLock::new();
pub(super) fn clear() {
    if let Some(c) = MODELS.get()
        && let Ok(mut c) = c.lock()
    {
        c.clear();
    }
}

fn components<const N: usize>(v: &Value) -> Option<[f32; N]> {
    let a = v.as_array()?;
    if a.len() != N {
        return None;
    }
    let mut out = [0.; N];
    for (n, v) in out.iter_mut().zip(a) {
        *n = v.as_f64()? as f32;
        if !n.is_finite() || n.abs() > 128. {
            return None;
        }
    }
    Some(out)
}
fn resource(h: &dyn ClientHost, path: &str) -> Option<Vec<u8>> {
    h.resource(PackType::ClientResources, &Identifier::parse(&format!("create:{path}")).ok()?)
}
/// The model `create:block/<path>`: its own elements, or its OBJ.
fn read(h: &dyn ClientHost, path: &str) -> Option<Vec<Face>> {
    if path == "crushing_wheel" {
        let textures = mod_api::serde_json::from_slice::<Value>(&resource(h, "models/block/crushing_wheel/textures.json")?).ok()?;
        return obj(h, "models/block/crushing_wheel/crushing_wheel.obj", &textures);
    }
    let js = mod_api::serde_json::from_slice::<Value>(&resource(h, &format!("models/block/{path}.json"))?).ok()?;
    match js.get("model").and_then(Value::as_str) {
        Some(m) => obj(h, m.strip_prefix("create:")?, &js),
        None => parse(&js),
    }
}
fn texture(textures: &Value, name: &str) -> Option<String> {
    let mut name = name;
    for _ in 0..8 {
        match name.strip_prefix('#') {
            Some(key) => name = textures.get(key)?.as_str()?,
            None => break,
        }
    }
    Some(Identifier::parse(name).ok()?.to_string())
}
/// A Wavefront model as NeoForge's loader reads Create's (`flip_v`).
fn obj(h: &dyn ClientHost, path: &str, js: &Value) -> Option<Vec<Face>> {
    let textures = js.get("textures")?;
    let model = resource(h, path)?;
    let model = std::str::from_utf8(&model).ok()?;
    let library = model.lines().find_map(|l| l.strip_prefix("mtllib "))?.trim();
    let folder = path.rsplit_once('/')?.0;
    let mtl = resource(h, &format!("{folder}/{library}"))?;
    let mut materials = HashMap::new();
    let mut name = "";
    for line in std::str::from_utf8(&mtl).ok()?.lines() {
        let mut t = line.split_whitespace();
        match t.next() {
            Some("newmtl") => name = t.next()?,
            Some("map_Kd") => {
                materials.insert(name, texture(textures, t.next()?)?);
            }
            _ => {}
        }
    }
    let mut points: Vec<[f32; 3]> = vec![];
    let mut uvs: Vec<[f32; 2]> = vec![];
    let mut faces = vec![];
    let mut material = "";
    for line in model.lines() {
        let mut t = line.split_whitespace();
        match t.next() {
            Some("v") => {
                let mut v = [0.; 3];
                for n in &mut v {
                    *n = t.next()?.parse::<f32>().ok().filter(|n| n.is_finite() && n.abs() < 16.)?;
                }
                points.push(v);
            }
            Some("vt") => {
                let u = t.next()?.parse::<f32>().ok()?;
                let v = t.next()?.parse::<f32>().ok()?;
                uvs.push([u.clamp(0., 1.), (1. - v).clamp(0., 1.)]);
            }
            Some("usemtl") => material = t.next()?,
            Some("f") => {
                let corners = t
                    .map(|r| {
                        let mut r = r.split('/');
                        let v = r.next()?.parse::<usize>().ok()?.checked_sub(1)?;
                        let t = r.next()?.parse::<usize>().ok()?.checked_sub(1)?;
                        Some((*points.get(v)?, *uvs.get(t)?))
                    })
                    .collect::<Option<Vec<_>>>()?;
                if !(3..=4).contains(&corners.len()) || faces.len() > 2048 {
                    return None;
                }
                let pick = |i: usize| corners[i.min(corners.len() - 1)];
                faces.push(Face { sprite: materials.get(material)?.clone(), corner: std::array::from_fn(|i| pick(i).0), uv: std::array::from_fn(|i| pick(i).1) });
            }
            _ => {}
        }
    }
    (!faces.is_empty()).then_some(faces)
}
fn parse(js: &Value) -> Option<Vec<Face>> {
    let textures = js.get("textures")?;
    let mut faces = vec![];
    let elements = js.get("elements")?.as_array()?;
    if elements.len() > 128 {
        return None;
    }
    for e in elements {
        let rotation = e.get("rotation");
        let angle = rotation.and_then(|r| r.get("angle")).and_then(Value::as_f64).unwrap_or(0.) as f32;
        let axis = match rotation.and_then(|r| r.get("axis")).and_then(Value::as_str) {
            Some("x") => 0,
            Some("z") => 2,
            _ => 1,
        };
        let origin = rotation.and_then(|r| r.get("origin")).and_then(components::<3>).unwrap_or([8.; 3]).map(|n| n / 16.);
        let rescale = rotation.and_then(|r| r.get("rescale")).and_then(Value::as_bool).unwrap_or(false);
        let a = components::<3>(e.get("from")?)?.map(|c| c / 16.);
        let b = components::<3>(e.get("to")?)?.map(|c| c / 16.);
        for (dir, data) in e.get("faces")?.as_object()? {
            let (corners, def) = match dir.as_str() {
                "down" => ([[0, 0, 1], [0, 0, 0], [1, 0, 0], [1, 0, 1]], [a[0], 1. - b[2], b[0], 1. - a[2]]),
                "up" => ([[0, 1, 0], [0, 1, 1], [1, 1, 1], [1, 1, 0]], [a[0], a[2], b[0], b[2]]),
                "north" => ([[1, 1, 0], [1, 0, 0], [0, 0, 0], [0, 1, 0]], [1. - b[0], 1. - b[1], 1. - a[0], 1. - a[1]]),
                "south" => ([[0, 1, 1], [0, 0, 1], [1, 0, 1], [1, 1, 1]], [a[0], 1. - b[1], b[0], 1. - a[1]]),
                "west" => ([[0, 1, 0], [0, 0, 0], [0, 0, 1], [0, 1, 1]], [a[2], 1. - b[1], b[2], 1. - a[1]]),
                "east" => ([[1, 1, 1], [1, 0, 1], [1, 0, 0], [1, 1, 0]], [1. - b[2], 1. - b[1], 1. - a[2], 1. - a[1]]),
                _ => return None,
            };
            let sprite = texture(textures, data.get("texture")?.as_str()?)?;
            let [u, v, r, d] = match data.get("uv") {
                Some(s) => components::<4>(s)?.map(|x| x / 16.),
                None => def,
            }
            .map(|n| n.clamp(0., 1.));
            let base = [[u, v], [u, d], [r, d], [r, v]];
            let turn = data.get("rotation").and_then(Value::as_i64).unwrap_or(0);
            let uv = std::array::from_fn(|i| base[(i + (turn / 90).rem_euclid(4) as usize) % 4]);
            let corner = corners.map(|bits| {
                let point: [f32; 3] = std::array::from_fn(|i| if bits[i] == 1 { b[i] } else { a[i] });
                if angle == 0. {
                    return point;
                }
                let mut out = turned(point, origin, axis, angle);
                if rescale {
                    let k = 1. / angle.to_radians().cos();
                    for i in (0..3).filter(|i| *i != axis) {
                        out[i] = origin[i] + (out[i] - origin[i]) * k;
                    }
                }
                out
            });
            faces.push(Face { sprite, corner, uv });
        }
    }
    (!faces.is_empty()).then_some(faces)
}

const X: usize = 0;
const Y: usize = 1;
const Z: usize = 2;
/// `p` turned about `pivot` round an axis, right-handed.
fn turned(p: [f32; 3], pivot: [f32; 3], axis: usize, degrees: f32) -> [f32; 3] {
    let (s, c) = degrees.to_radians().sin_cos();
    let (i, j) = ((axis + 1) % 3, (axis + 2) % 3);
    let (a, b) = (p[i] - pivot[i], p[j] - pivot[j]);
    let mut out = p;
    out[i] = pivot[i] + a * c - b * s;
    out[j] = pivot[j] + a * s + b * c;
    out
}
/// A block face's shade by its direction, as the scene shades its blocks.
fn shade(c: &[[f32; 3]; 4]) -> u32 {
    let d = |a: [f32; 3], b: [f32; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let (a, b) = (d(c[2], c[0]), d(c[3], c[1]));
    let n = [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
    let len = n.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-9);
    let n = n.map(|x| x / len);
    let up = if n[1] > 0. { 1. } else { 0.5 };
    let s = ((n[0] * n[0] * 0.6 + n[1] * n[1] * up + n[2] * n[2] * 0.8).min(1.) * 255.) as u32;
    0xFF00_0000 | s << 16 | s << 8 | s
}

const HALF: [f32; 3] = [0.5; 3];

/// A scene being put together, seen as `matrixStack.translate(at)`, the poses and
/// `blockElement(..).scale(scale)` show it: `center` (scene blocks) lies at `at` (GUI pixels).
struct Stage<'a> {
    host: &'a dyn ClientHost,
    models: std::sync::MutexGuard<'a, Cache>,
    blocks: Vec<SceneBlock>,
    quads: Vec<SceneTexturedQuad>,
}
impl Stage<'_> {
    fn block(&mut self, state: &str, pos: [i32; 3]) -> Option<()> {
        self.blocks.push(SceneBlock::new(pos, self.host.block_state_id(state)?, None));
        Some(())
    }
    /// A partial model turned about the block's middle by each of `turns` in order, then moved.
    fn part(&mut self, path: &'static str, by: [f32; 3], turns: &[(usize, f32)]) -> Option<()> {
        let host = self.host;
        let faces = self.models.entry(path).or_insert_with(|| read(host, path)).as_ref()?;
        self.quads.extend(faces.iter().map(|f| {
            let corner = f.corner.map(|p| {
                let p = turns.iter().fold(p, |p, &(axis, deg)| turned(p, HALF, axis, deg));
                [p[0] + by[0], p[1] + by[1], p[2] + by[2]]
            });
            SceneTexturedQuad::new(f.sprite.clone(), corner, f.uv, shade(&corner))
        }));
        Some(())
    }
    /// A box of fluid (`FluidRenderer.renderFluidBox`).
    fn fluid(&mut self, f: &super::Fluid, a: [f32; 3], b: [f32; 3]) {
        let Some((sprite, tint)) = f.look() else { return };
        let ([x0, y0, z0], [x1, y1, z1]) = (a, b);
        for c in [
            [[x0, y1, z0], [x0, y1, z1], [x1, y1, z1], [x1, y1, z0]],
            [[x0, y1, z0], [x0, y0, z0], [x0, y0, z1], [x0, y1, z1]],
            [[x0, y1, z1], [x0, y0, z1], [x1, y0, z1], [x1, y1, z1]],
            [[x1, y1, z1], [x1, y0, z1], [x1, y0, z0], [x1, y1, z0]],
            [[x1, y1, z0], [x1, y0, z0], [x0, y0, z0], [x0, y1, z0]],
        ] {
            // The sprite tiles by the block: a face shows the part it spans.
            let len = |p: [f32; 3], q: [f32; 3]| (0..3).map(|i| (p[i] - q[i]).abs()).fold(0., f32::max).min(1.);
            let (h, w) = (len(c[0], c[1]), len(c[1], c[2]));
            self.quads.push(SceneTexturedQuad::new(sprite.clone(), c, [[0., 0.], [0., h], [w, h], [w, 0.]], tint));
        }
    }
    fn draw(mut self, d: &mut dyn DrawContext, at: [f32; 2], view: SceneView) -> bool {
        // Far enough round for the largest machine; what the box holds beyond it stays clear.
        let r = view.scale * 4.5;
        let scene = Scene::new(self.blocks);
        // A texture the pack lacks costs its own faces, not the machine.
        for _ in 0..8 {
            match d.draw_scene_with_quads([at[0] - r, at[1] - r, at[0] + r, at[1] + r], &scene, view, &self.quads) {
                Err(SceneWithQuadsError::UnknownSprite { index }) => {
                    let Some(lacking) = self.quads.get(index as usize).map(|q| q.sprite.clone()) else { return false };
                    self.quads.retain(|q| q.sprite != lacking);
                }
                other => return other.is_ok(),
            }
        }
        false
    }
}
fn stage(host: &dyn ClientHost) -> Option<Stage<'_>> {
    let models = MODELS.get_or_init(|| Mutex::new(Cache::new())).lock().ok()?;
    Some(Stage { host, models, blocks: vec![], quads: vec![] })
}

/// `ItemApplicationCategory`: the processed block itself.
pub(super) fn draw_block(host: &dyn ClientHost, d: &mut dyn DrawContext, at: [f32; 2], state: BlockState) -> bool {
    let Some(mut s) = stage(host) else { return false };
    s.blocks.push(SceneBlock::new([0, 0, 0], state, None));
    s.draw(d, at, SceneView::new([0.; 3], 202.5, 15.5, 20.))
}

/// Draws `machine` as its `draw(graphics, x, y)` with (x, y) at `at`, under a pose scaled `k`.
pub(super) fn draw(host: &dyn ClientHost, d: &mut dyn DrawContext, at: [f32; 2], k: f32, machine: &Machine, ms: u64) -> bool {
    let Some(mut s) = stage(host) else { return false };
    let ticks = (ms % 86_400_000) as f32 / 50.;
    let angle = ticks * 4. % 360.;
    let cycle = |step: u32| (ticks - step as f32 * 8.).rem_euclid(30.);
    let done = (|| -> Option<([f32; 2], SceneView)> {
        let view = |scale: f32| SceneView::new([0.; 3], 202.5, 15.5, scale * k);
        Some(match machine {
            Machine::Mill => {
                s.part("millstone/inner", [0.; 3], &[(Y, angle * 2. - 22.5)])?;
                s.block("create:millstone", [0, 0, 0])?;
                // Turned about its own middle, half a block up and right of the pose's corner.
                ([-2. + 11., 18. - 11.], SceneView::new(HALF, 202.5, 22.5, 22. * k))
            }
            Machine::Crush => {
                // The model lies flat; its state's own turn (axis x) and the page's stand it up.
                for (x, a) in [(0., -angle), (2., angle)] {
                    s.part("crushing_wheel", [x, 0., 0.], &[(X, -90.), (Z, a)])?;
                }
                ([0., 0.], SceneView::new([0.; 3], 157.5, 0., 22. * k))
            }
            Machine::Press(basin, step) => {
                let t = cycle(*step);
                let head = match t {
                    t if t < 10. => (t / 10.).powi(3),
                    t if t < 15. => 1.,
                    t if t < 20. => (20. - t) / 5.,
                    _ => 0.,
                };
                s.part("shaft", [0.; 3], &[(X, 90.), (Z, angle)])?;
                s.block("create:mechanical_press[facing=north]", [0, 0, 0])?;
                s.part("mechanical_press/head", [0., -head, 0.], &[])?;
                if *basin {
                    s.part("basin/block", [0., -1.65, 0.], &[])?;
                }
                ([0., 0.], view(if *basin { 23. } else { 24. }))
            }
            Machine::Mixer => {
                s.part("cogwheel_shaftless", [0.; 3], &[(Y, angle * 2.)])?;
                s.block("create:mechanical_mixer", [0, 0, 0])?;
                let y = -(((ticks / 32.).sin() + 1.) / 5. + 0.5);
                s.part("mechanical_mixer/pole", [0., y, 0.], &[])?;
                s.part("mechanical_mixer/head", [0., y, 0.], &[(Y, angle * 4.)])?;
                s.part("basin/block", [0., -1.65, 0.], &[])?;
                ([0., 0.], view(23.))
            }
            Machine::Burner(seething) => {
                let (blaze, rods, flame, heat) = if *seething {
                    ("blaze_burner/blaze/super", "blaze_burner/superheated_rods_large", "create:block/blaze_burner_flame_superheated_scroll", 4.)
                } else {
                    ("blaze_burner/blaze/active", "blaze_burner/rods_large", "create:block/blaze_burner_flame_scroll", 3.)
                };
                // The pose is 1.65 blocks up: the burner's own cell is the scene's origin.
                s.block("create:blaze_burner[blaze=none,facing=north,waterlogged=false]", [0, 0, 0])?;
                s.part(blaze, [0., 1.65 - 1.8, 0.], &[(Y, 180.)])?;
                let bob = ((ticks / 16.).sin() + 0.5) / 16.;
                s.part(rods, [0., 1.65 - 1.7 - bob, 0.], &[(Y, 180.)])?;
                let from = s.quads.len();
                s.part("blaze_burner/flame", [0., 1.65 - 1.8, 0.], &[])?;
                // `shiftUVScrolling`: the 16-pixel sprite within its 32-pixel scrolling one.
                let speed = 1. / 32. + heat / 64.;
                let (u, v) = ((speed * ticks / 2.).fract() / 2., (speed * ticks).fract() / 2.);
                for q in &mut s.quads[from..] {
                    q.sprite = flame.to_string();
                    q.uv = q.uv.map(|[a, b]| [a / 2. + u, b / 2. + v]);
                    q.tint = 0xFFFF_FFFF;
                }
                ([0., 0.], SceneView::new([0., 1.65, 0.], 202.5, 15.5, 23. * k))
            }
            Machine::Saw => {
                s.part("shaft", [0.; 3], &[(Z, 90.), (X, -angle)])?;
                s.block("create:mechanical_saw[axis_along_first=false,facing=up,flipped=false]", [0, 0, 0])?;
                s.part("mechanical_saw/blade_vertical_active", [0.; 3], &[(Y, -90.), (Z, -90.)])?;
                ([2., 22.], SceneView::new([0.; 3], 292.5, 15.5, 25. * k))
            }
            Machine::Deploy(step) => {
                let t = cycle(*step);
                let arm = if t < 10. { t / 10. } else if t < 20. { (20. - t) / 10. } else { 0. };
                s.part("shaft", [0.; 3], &[(X, 90.), (Z, angle)])?;
                s.block("create:deployer[axis_along_first=false,facing=down]", [0, 0, 0])?;
                for p in ["deployer/pole", "deployer/hand_holding"] {
                    s.part(p, [0., -arm * 17. / 20., 0.], &[(X, 90.)])?;
                }
                s.block("create:depot", [0, -2, 0])?;
                ([0., 0.], view(20.))
            }
            Machine::Spout(f, step) => {
                let t = cycle(*step);
                let squeeze = if t < 20. { (t / 20. * std::f32::consts::PI).sin() } else { 0. };
                s.block("create:spout", [0, 0, 0])?;
                for (n, p) in ["spout/top", "spout/middle", "spout/bottom"].into_iter().enumerate() {
                    s.part(p, [0., n as f32 * squeeze * 3. / 32., 0.], &[])?;
                }
                s.block("create:depot", [0, -2, 0])?;
                // Both boxes are drawn 16 pixels to the block over a machine of 20.
                s.fluid(f, [0.15; 3], [0.85; 3]);
                // Thinner than half a pixel it would only be a stray line.
                if squeeze > 0.2 {
                    let w = squeeze * 20. / 128. * 0.8 / 2.;
                    s.fluid(f, [0.5 - w, -1.5, 0.5 - w], [0.5 + w, 0.1, 0.5 + w]);
                }
                ([0., 0.], view(20.))
            }
            Machine::Drain(f) => {
                s.block("create:item_drain", [0, 0, 0])?;
                s.fluid(f, [0.125; 3], [0.875, 0.75, 0.875]);
                ([0., 0.], view(20.))
            }
            Machine::Crafter => {
                s.part("cogwheel_shaftless", [0.; 3], &[(X, 90.), (Z, angle)])?;
                s.block("create:mechanical_crafter[facing=south,pointing=up]", [0, 0, 0])?;
                ([3., 16.], SceneView::new([0.; 3], 157.5, 12.5, 22. * k))
            }
            Machine::Fan(medium) => {
                s.part("encased_fan/propeller", [0.; 3], &[(X, 180.), (Z, angle * 16.)])?;
                s.block("create:encased_fan[facing=south]", [0, 0, 0])?;
                if medium.ends_with("fire") {
                    s.block(medium, [0, 0, 2])?;
                } else {
                    s.fluid(&super::Fluid::plain(medium), [0., 0., 2.], [1., 1., 3.]);
                }
                ([0., 0.], SceneView::new([0.; 3], 202.5, 12.5, 24. * k))
            }
        })
    })();
    match done {
        Some((off, view)) => s.draw(d, [at[0] + off[0] * k, at[1] + off[1] * k], view),
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turns_are_right_handed() {
        let near = |a: [f32; 3], b: [f32; 3]| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-5);
        assert!(near(turned([1., 0., 0.], [0.; 3], Z, 90.), [0., 1., 0.]));
        assert!(near(turned([0., 1., 0.], [0.; 3], X, 90.), [0., 0., 1.]));
        assert!(near(turned([0., 0., 1.], [0.; 3], Y, 90.), [1., 0., 0.]));
    }
}
