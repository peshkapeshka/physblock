//! What `DiagramScreen.draw` does on the graphics card, worked out here: the contraption seen straight
//! on, then turned into an ink drawing by [`develop`], which is our own. The game lends a mod no picture
//! to draw into, but it does show a baked model's quads ([`bake`]) and a sprite's pixels.

use super::*;
use mod_api::{BakedModelKey, BakedModels};
use std::collections::hash_map::Entry;

/// Every block with its properties, by name: `id|property=value,value|…`. Written by [`dump`].
const BLOCKS: &str = super::block_states::ALL;

struct Quad {
    at: [DVec3; 4],
    uv: [[f32; 2]; 4],
    sprite: u32,
    tint: Option<i32>,
    /// `Direction.getShade`, by the colour the quad brings.
    light: [f32; 3],
}

#[derive(Default)]
struct Baked {
    sprites: Vec<String>,
    models: Vec<Vec<Quad>>,
    /// Which models a state draws; the same list serves many states.
    lists: Vec<Vec<u32>>,
    /// Properties and, for each state counted through them, its list.
    blocks: HashMap<&'static str, (Vec<(&'static str, Vec<&'static str>)>, Vec<u32>)>,
}

static BAKED: LazyLock<Mutex<Baked>> = LazyLock::new(Default::default);
/// A sprite's edge and pixels.
static PIXELS: LazyLock<Mutex<HashMap<String, Option<(usize, Vec<u8>)>>>> = LazyLock::new(Default::default);

fn parse(line: &'static str) -> Option<(&'static str, Vec<(&'static str, Vec<&'static str>)>)> {
    let mut parts = line.trim().split('|');
    let id = parts.next().filter(|s| !s.is_empty())?;
    let mut props: Vec<(&str, Vec<&str>)> = parts.filter_map(|p| p.split_once('=')).map(|(k, v)| (k, v.split(',').collect())).collect();
    props.sort_unstable();
    Some((id, props))
}

/// `modify_baking_result`: keep what the blocks look like.
pub(crate) fn bake(models: &BakedModels<'_>) {
    let mut out = Baked::default();
    let mut sprites: HashMap<String, u32> = HashMap::new();
    let mut known: HashMap<(String, [u8; 3], bool), u32> = HashMap::new();
    let mut lists: HashMap<Vec<u32>, u32> = HashMap::new();
    for (id, props) in BLOCKS.lines().filter_map(parse) {
        let count: usize = props.iter().map(|p| p.1.len()).product();
        let mut states = Vec::with_capacity(count);
        for n in 0..count {
            let mut left = n;
            let state: Vec<(&str, &str)> = props
                .iter()
                .map(|(k, v)| {
                    let i = left % v.len();
                    left /= v.len();
                    (*k, v[i])
                })
                .collect();
            let mut list = Vec::new();
            models.visit_block_state(id, &state, |key, view| {
                let key = match key {
                    BakedModelKey::Variant { model, rotations, uv_lock } => (model.to_owned(), rotations, uv_lock),
                    BakedModelKey::Standalone(name) => (name.to_owned(), [255; 3], false),
                    _ => return,
                };
                let at = match known.entry(key) {
                    Entry::Occupied(e) => *e.get(),
                    Entry::Vacant(e) => {
                        let quads = view.quads().map(|q| {
                            let next = sprites.len() as u32;
                            let sprite = *sprites.entry(q.sprite.to_owned()).or_insert_with(|| {
                                out.sprites.push(q.sprite.to_owned());
                                next
                            });
                            let shade = if q.shade { shade(q.shade_direction_override.unwrap_or(q.facing)) } else { 1.0 };
                            let own = q.color.map_or([1.0; 3], |c| [16, 8, 0].map(|s| (c >> s & 255) as f32 / 255.0));
                            Quad {
                                at: q.positions.map(|p| DVec3::from_array(p.map(f64::from))),
                                uv: *q.uvs,
                                sprite,
                                tint: q.tint_index,
                                light: own.map(|c| c * shade),
                            }
                        });
                        out.models.push(quads.collect());
                        *e.insert(out.models.len() as u32 - 1)
                    }
                };
                if !list.contains(&at) {
                    list.push(at);
                }
            });
            let next = lists.len() as u32;
            states.push(*lists.entry(list).or_insert_with_key(|l| {
                out.lists.push(l.clone());
                next
            }));
        }
        out.blocks.insert(id, (props, states));
    }
    PIXELS.lock().unwrap_or_else(|e| e.into_inner()).clear();
    *BAKED.lock().unwrap_or_else(|e| e.into_inner()) = out;
}

fn shade(d: Direction) -> f32 {
    match d {
        Direction::Up => 1.0,
        Direction::Down => 0.5,
        Direction::North | Direction::South => 0.8,
        _ => 0.6,
    }
}

/// Write the block list anew: start the game with `PHYSBLOCK_DUMP_STATES=<file>` and enter a world.
pub(super) fn dump(host: &dyn ClientHost) {
    static DONE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if DONE.swap(true, std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    let Some(path) = std::env::var_os("PHYSBLOCK_DUMP_STATES") else { return };
    use mod_api::HostBlockStates;
    let mut lines: Vec<String> = host
        .block_keys()
        .into_iter()
        .map(|b| {
            let mut props = host.block_states().definition(b).unwrap_or_default();
            props.sort_by(|a, b| a.name.cmp(&b.name));
            let props: String = props.iter().map(|p| format!("|{}={}", p.name, p.values.join(","))).collect();
            format!("{}{props}", b.id(host))
        })
        .collect();
    lines.sort_unstable();
    let _ = std::fs::write(path, lines.join("\n") + "\n");
}

impl Baked {
    fn list(&self, state: &str) -> &[u32] {
        let (id, kv) = state.split_once('[').map_or((state, ""), |(i, k)| (i, k.trim_end_matches(']')));
        let Some((props, states)) = self.blocks.get(id) else { return &[] };
        let (mut at, mut step) = (0, 1);
        for (name, values) in props {
            let value = kv.split(',').filter_map(|p| p.split_once('=')).find(|p| p.0 == *name).map_or("", |p| p.1);
            at += step * values.iter().position(|v| *v == value).unwrap_or(0);
            step *= values.len();
        }
        states.get(at).and_then(|l| self.lists.get(*l as usize)).map_or(&[], Vec::as_slice)
    }
}

/// Orthographic, as `renderContents` sets it up; points are in the contraption's own cells.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct View {
    pub turn: DQuat,
    pub camera: DVec3,
    pub half: [f64; 2],
    pub far: f64,
}

const NEAR: f64 = 0.1;

impl View {
    pub fn new(yaw: f64, pitch: f64, middle: DVec3, radius: f64, aspect: f64, away: f64) -> Self {
        let turn = orientation(yaw, pitch);
        View { turn, camera: middle + turn * (DVec3::Z * away), half: [radius * aspect, radius], far: away * 2.0 }
    }

    /// `getScreenCoords`.
    pub fn screen(&self, p: DVec3, [w, h]: [f64; 2]) -> [f64; 2] {
        let v = self.turn.inverse() * (p - self.camera);
        [(v.x / self.half[0] * 0.5 + 0.5) * w, (-v.y / self.half[1] * 0.5 + 0.5) * h]
    }

    /// `getPlotCoords`.
    pub fn cell(&self, [x, y]: [f64; 2], [w, h]: [f64; 2]) -> DVec3 {
        let v = DVec3::new((2.0 * x / w - 1.0) * self.half[0], (1.0 - 2.0 * y / h) * self.half[1], -(self.far + NEAR) / 2.0);
        self.turn * v + self.camera
    }
}

pub(super) fn orientation(yaw: f64, pitch: f64) -> DQuat {
    DQuat::from_rotation_y(yaw.to_radians()) * DQuat::from_rotation_x(pitch.to_radians())
}

/// The colours of a drawing, and how much of its rim fades out (in pixels).
pub(super) struct Ink {
    pub line: u32,
    pub shadow: u32,
    pub tones: (u32, u32),
    pub rim: f32,
}

/// The darkest and the lightest tone of the sheet and of the sticky note.
pub(super) const GRAY: (u32, u32) = (0x2C_2E32, 0xE4_DECC);
pub(super) const OCHRE: (u32, u32) = (0x2A_2317, 0xD6_CA92);

/// `makeDiagramLightTexture(0.65)` without block light.
const LIGHT: [f32; 3] = [0.4061, 0.4049, 0.3619];

/// Ordered dithering with the 8 by 8 Bayer matrix: above which fraction a pixel takes the next step.
fn threshold(x: usize, y: usize) -> f32 {
    let mut v = 0;
    for bit in 0..3 {
        let (a, b) = (x >> bit & 1, y >> bit & 1);
        v |= ((a ^ b) << 1 | b) << (2 * (2 - bit));
    }
    (v as f32 + 0.5) / 64.0
}

/// How many tones the hatching has.
const TONES: f32 = 9.0;
/// The buttons and the arrows for turning lie here on the sheet: left, top, right, bottom.
const CLEAR: [[f32; 4]; 2] = [[7.0, 7.0, 27.0, 87.0], [226.0, 6.0, 253.0, 32.0]];

/// The picture, its rows from the top: hatched tones, an ink line wherever the depth jumps, and a rim
/// that crumbles into the paper.
fn develop(w: usize, h: usize, color: &[[f32; 3]], depth: &[f32], ink: &Ink) -> Vec<u8> {
    let part = |c: u32| [16, 8, 0].map(|s| (c >> s & 255) as f32 / 255.0);
    let (line, shadow, dark, light) = (part(ink.line), part(ink.shadow), part(ink.tones.0), part(ink.tones.1));
    let mix = |a: [f32; 3], b: [f32; 3], t: f32| [0, 1, 2].map(|k| a[k] + (b[k] - a[k]) * t);
    let mut out = vec![0; w * h * 4];
    for (i, px) in out.chunks_exact_mut(4).enumerate() {
        let (x, y) = (i % w, i / w);
        if depth[i] > 0.99 {
            continue;
        }
        let t = threshold(x, y);
        // The rim: whole from `rim` pixels inside, gone at the border and around the buttons.
        let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
        let mut inside = fx.min(fy).min(w as f32 - fx).min(h as f32 - fy);
        if w > 200 {
            for [l, u, r, d] in CLEAR {
                inside = inside.min((l - fx).max(fx - r).max((u - fy).max(fy - d)));
            }
        }
        if inside / ink.rim < t {
            continue;
        }
        let [r, g, b] = color[i];
        let bright = ((0.2126 * r + 0.7152 * g + 0.0722 * b) * 2.6).clamp(0.0, 1.0);
        let tone = bright.powf(0.8);
        let tone = (tone * (TONES - 1.0) + t).floor() / (TONES - 1.0);
        let mut rgb = mix(dark, light, tone.min(1.0));

        // The largest jump to a neighbour, and whether what lies behind is to the right or below.
        let jump = |ok: bool, n: usize| if ok { (depth[n] - depth[i]).abs() } else { 0.0 };
        let near = jump(x > 0, i.wrapping_sub(1)).max(jump(y > 0, i.wrapping_sub(w)));
        let far = jump(x + 1 < w, i + 1).max(jump(y + 1 < h, i + w));
        let strength = ((near.max(far) - 0.002) / 0.04).clamp(0.0, 1.0);
        rgb = mix(rgb, if near > far { shadow } else { line }, strength);
        for k in 0..3 {
            px[k] = (rgb[k].clamp(0.0, 1.0) * 255.0).round() as u8;
        }
        px[3] = 255;
    }
    out
}

/// One corner on the picture: where, how deep, and where in the sprite.
type Corner = [f64; 5];

fn triangle(w: usize, h: usize, c: [Corner; 3], mut put: impl FnMut(usize, f64, f64, f64)) {
    let area = (c[1][0] - c[0][0]) * (c[2][1] - c[0][1]) - (c[1][1] - c[0][1]) * (c[2][0] - c[0][0]);
    if area.abs() < 1e-9 {
        return;
    }
    let reach = |k: usize, limit: usize| {
        let (lo, hi) = c.iter().fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p[k]), b.max(p[k])));
        (lo.floor().max(0.0) as usize, (hi.ceil().max(0.0) as usize).min(limit))
    };
    let ((x0, x1), (y0, y1)) = (reach(0, w), reach(1, h));
    for y in y0..y1 {
        for x in x0..x1 {
            let p = [x as f64 + 0.5, y as f64 + 0.5];
            let side = |a: Corner, b: Corner| ((b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])) / area;
            let k = [side(c[1], c[2]), side(c[2], c[0]), side(c[0], c[1])];
            if k.iter().any(|v| *v < -1e-9) {
                continue;
            }
            let mix = |i: usize| k[0] * c[0][i] + k[1] * c[1][i] + k[2] * c[2][i];
            put(y * w + x, mix(2), mix(3), mix(4));
        }
    }
}

/// The blocks of one contraption, and how they stand by those the picture is of.
pub(super) struct Group {
    /// Where the world has them.
    pub plot: IVec3,
    pub turn: DQuat,
    pub shift: DVec3,
    pub cells: Vec<(IVec3, std::sync::Arc<str>)>,
}

/// Draw contraptions as the sheet shows them.
pub(super) fn picture(host: &dyn ClientHost, groups: &[Group], view: &View, size: [usize; 2], ink: &Ink) -> Vec<u8> {
    let [w, h] = size;
    let baked = BAKED.lock().unwrap_or_else(|e| e.into_inner());
    let mut pixels = PIXELS.lock().unwrap_or_else(|e| e.into_inner());
    let shown: Vec<(&Group, IVec3, &str, &[u32])> = groups.iter().flat_map(|g| g.cells.iter().map(move |c| (g, c))).map(|(g, (c, s))| (g, *c, &**s, baked.list(s))).collect();
    let mut missing: Vec<&str> = shown
        .iter()
        .flat_map(|s| s.3)
        .flat_map(|m| &baked.models[*m as usize])
        .map(|q| baked.sprites[q.sprite as usize].as_str())
        .filter(|s| !pixels.contains_key(*s))
        .collect();
    missing.sort_unstable();
    missing.dedup();
    if !missing.is_empty() {
        let found = host.texture_sprites(&missing);
        let refs: Vec<mod_api::SpriteRef> = found.iter().flatten().cloned().collect();
        let mut got = host.sprite_pixels(&refs).unwrap_or_default().into_iter();
        for (name, sprite) in missing.iter().zip(found) {
            let data = sprite.and_then(|_| got.next().flatten()).filter(|d| !d.is_empty());
            pixels.insert((*name).to_owned(), data.map(|d| ((d.len() as f64 / 4.0).sqrt() as usize, d)));
        }
    }
    let mut depth = vec![1.0f32; w * h];
    let mut color = vec![[0.0f32; 3]; w * h];
    let back = view.turn.inverse();
    for (group, cell, state, list) in shown {
        let mut tints: HashMap<i32, [f32; 3]> = HashMap::new();
        for q in list.iter().flat_map(|m| &baked.models[*m as usize]) {
            let Some(Some((edge, data))) = pixels.get(&baked.sprites[q.sprite as usize]) else { continue };
            let seen = q.at.map(|p| back * (group.turn * (cell.as_dvec3() + p) + group.shift - view.camera));
            // Back faces are not drawn.
            if (seen[1] - seen[0]).cross(seen[2] - seen[0]).z + (seen[2] - seen[0]).cross(seen[3] - seen[0]).z <= 1e-9 {
                continue;
            }
            let tint = q.tint.map_or([1.0; 3], |i| {
                *tints.entry(i).or_insert_with(|| {
                    let c = host.block_state_id(state).and_then(|s| host.block_tint_color(s, i, (group.plot + cell).to_array()));
                    c.map_or([1.0; 3], |c| [16, 8, 0].map(|s| (c >> s & 255) as f32 / 255.0))
                })
            });
            let corners: [Corner; 4] = std::array::from_fn(|i| {
                let v = seen[i];
                [
                    (v.x / view.half[0] * 0.5 + 0.5) * w as f64,
                    (-v.y / view.half[1] * 0.5 + 0.5) * h as f64,
                    (-v.z - NEAR) / (view.far - NEAR),
                    f64::from(q.uv[i][0]),
                    f64::from(q.uv[i][1]),
                ]
            });
            for t in [[0, 1, 2], [0, 2, 3]] {
                triangle(w, h, t.map(|i| corners[i]), |i, z, u, v| {
                    if !(0.0..1.0).contains(&z) || z as f32 >= depth[i] {
                        return;
                    }
                    let texel = |t: f64| ((t * *edge as f64) as usize).min(edge - 1);
                    let p = (texel(v) * edge + texel(u)) * 4;
                    let Some(rgba) = data.get(p..p + 4).filter(|p| p[3] > 25) else { return };
                    depth[i] = z as f32;
                    color[i] = [0, 1, 2].map(|k| f32::from(rgba[k]) / 255.0 * tint[k] * q.light[k] * LIGHT[k]);
                });
            }
        }
    }
    develop(w, h, &color, &depth, ink)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pattern_has_every_step_once() {
        let mut all: Vec<i32> = (0..64).map(|i| (threshold(i % 8, i / 8) * 64.0 - 0.5).round() as i32).collect();
        all.sort();
        assert_eq!(all, (0..64).collect::<Vec<_>>());
        assert_eq!(threshold(9, 3), threshold(1, 11));
    }

    #[test]
    fn a_point_goes_to_the_screen_and_back() {
        let v = View::new(90.0, 0.0, DVec3::new(1.0, 2.0, 3.0), 2.0, 4.0 / 3.0, 5.0);
        let size = [256.0, 192.0];
        let mid = v.screen(DVec3::new(1.0, 2.0, 3.0), size);
        assert!((mid[0] - 128.0).abs() < 1e-9 && (mid[1] - 96.0).abs() < 1e-9);
        // Seen from the east, south is to the left.
        assert!(v.screen(DVec3::new(1.0, 2.0, 4.0), size)[0] < 128.0);
        let back = v.cell([30.0, 50.0], size);
        let again = v.screen(back, size);
        assert!((again[0] - 30.0).abs() < 1e-9 && (again[1] - 50.0).abs() < 1e-9);
    }

    #[test]
    fn listed_blocks_can_be_read() {
        let (id, props) = parse("a:b|z=1,2|c=x,y,w").unwrap();
        assert_eq!((id, props.len(), props[0].0, props[1].1.len()), ("a:b", 2, "c", 2));
        assert!(BLOCKS.lines().all(|l| parse(l).is_some()));
    }

    #[test]
    fn near_things_hide_far_ones_and_the_ground_stays_clear() {
        let ink = Ink { line: 0x2E_3032, shadow: 0x69_6965, tones: GRAY, rim: 6.0 };
        let (w, h) = (256, 192);
        let mut depth = vec![1.0; w * h];
        let color = vec![[0.3; 3]; w * h];
        depth[96 * w + 128] = 0.5;
        let out = develop(w, h, &color, &depth, &ink);
        assert_eq!(out[(96 * w + 128) * 4 + 3], 255);
        assert_eq!(out[3], 0);
    }
}
