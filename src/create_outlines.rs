//! Create 6.0.10-280 ArmInteractionPointHandler/Mode; Ponder/Catnip 1.0.82
//! Outline.bufferCuboidLine, AABBOutline, Outliner. MIT, see NOTICE.
//! Exact outline coordinates and width in blocks, not viewport-pixel lines.
use mod_api::{ClientHost, LevelRef, WorldDepth, WorldDrawContext, WorldQuad};
use rapier3d_f64::glamx::{DVec3, IVec3};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

#[derive(Clone, Copy, Debug)]
pub(crate) struct Prism {
    pub(crate) a: DVec3,
    pub(crate) b: DVec3,
    pub(crate) width: f64,
    pub(crate) rgb: u32,
}

impl Prism {
    fn faces(self) -> Option<[([DVec3; 4], DVec3); 6]> {
        if !self.a.is_finite() || !self.b.is_finite() || !self.width.is_finite() || self.width <= 0.
        {
            return None;
        }
        let d = self.b - self.a;
        let length = d.length();
        if !length.is_finite() {
            return None;
        }
        // Catnip applies Y(atan2(dx,dz)) then X(atan2(h,dy)-90°).
        // A zero-length source line is a width-sized end cap.
        let (sy, cy) = d.x.atan2(d.z).sin_cos();
        let (sp, cp) = (d.x.hypot(d.z).atan2(d.y) - std::f64::consts::FRAC_PI_2).sin_cos();
        let x = DVec3::new(cy, 0., -sy);
        let y = DVec3::new(sy * sp, cp, cy * sp);
        let z = DVec3::new(sy * cp, -sp, cy * cp);
        let w = self.width * 0.5;
        // Catnip's lines extend by half their width past each endpoint.
        let ax = x * w;
        let ay = y * w;
        let min = self.a - z * w;
        let max = self.a + z * (length + w);
        let a = [min - ax - ay, min + ax - ay, min + ax + ay, min - ax + ay];
        let b = [max - ax - ay, max + ax - ay, max + ax + ay, max - ax + ay];
        Some([
            ([a[0], a[1], a[2], a[3]], -z),
            ([b[3], b[2], b[1], b[0]], z),
            ([a[0], b[0], b[1], a[1]], -y),
            ([a[2], b[2], b[3], a[3]], y),
            ([a[3], b[3], b[0], a[0]], -x),
            ([a[1], b[1], b[2], a[2]], x),
        ])
    }
}

pub(crate) fn draw_prisms(
    draw: &mut dyn WorldDrawContext,
    camera: DVec3,
    items: impl IntoIterator<Item = Prism>,
) {
    let usage = draw.usage();
    let room = usage.quad_capacity.saturating_sub(usage.quads) as usize;
    if room < 3 || !camera.is_finite() {
        return;
    }
    let mut out = Vec::new();
    for prism in items {
        let Some(faces) = prism.faces() else { continue };
        for (corners, normal) in faces {
            // Ponder's solid outline culls back faces. Horizon's public quads are
            // two-sided and don't write depth, so discard the backs ourselves.
            if normal.dot(camera - corners[0]) <= 0. {
                continue;
            }
            out.push(WorldQuad::new(
                corners.map(|p| p.to_array()),
                0xff00_0000 | prism.rgb,
                WorldDepth::Tested,
            ));
        }
        if out.len() + 3 > room {
            break;
        }
    }
    if !out.is_empty() {
        let _ = draw.quads(&out);
    }
}

const FADE: i32 = 8;

pub(crate) fn opacity(ttl: i32, partial: f32) -> f64 {
    if ttl >= 0 {
        return 1.;
    }
    let a = (1. + (ttl as f64 + 1. - f64::from(partial.clamp(0., 1.))) / f64::from(FADE))
        .clamp(0., 1.)
        .powi(3);
    if a >= 1. / 8. { a } else { 0. }
}

type ArmKey = (Option<IVec3>, IVec3);
#[derive(Clone, Copy)]
struct ArmBox {
    lo: DVec3,
    hi: DVec3,
    take: bool,
    ttl: i32,
}

#[derive(Default)]
struct Arms {
    level: Option<LevelRef>,
    boxes: HashMap<ArmKey, ArmBox>,
}

static ARMS: LazyLock<Mutex<Arms>> = LazyLock::new(Default::default);

pub fn refresh_arm(h: &dyn ClientHost, mut outline: impl FnMut([i32; 3]) -> Vec<[f64; 6]>) {
    let level = h.local_player().and_then(|p| p.entity().level(h));
    let current: Vec<_> = level
        .into_iter()
        .flat_map(|level| {
            let (arm, candidates) = crate::arm::outlined_points(h, level);
            candidates
                .into_iter()
                .map(move |(pos, take)| ((arm, pos), take))
        })
        .filter_map(|(key, take)| {
            let (lo, hi) = bounds(outline(key.1.to_array()).into_iter())?;
            Some((
                key,
                ArmBox {
                    lo,
                    hi,
                    take,
                    ttl: 1,
                },
            ))
        })
        .collect();
    let mut state = ARMS.lock().unwrap_or_else(|e| e.into_inner());
    if state.level != level {
        state.level = level;
        state.boxes.clear();
    }
    state.boxes.retain(|_, b| {
        b.ttl -= 1;
        b.ttl >= -FADE
    });
    state.boxes.extend(current);
    drop(state);
    let target = crate::ejector::client_selection()
        .map(|p| bounds(outline(p.to_array())).unwrap_or((p.as_dvec3(), p.as_dvec3() + 1.)));
    *TARGET.lock().unwrap_or_else(|e| e.into_inner()) = target;
    FLASHES.lock().unwrap_or_else(|e| e.into_inner()).retain_mut(|b| {
        b.3 -= 1;
        b.3 >= -FADE
    });
}

/// Цель метателя (`EjectorTargetHandler.drawOutline`): границы формы блока.
static TARGET: Mutex<Option<(DVec3, DVec3)>> = Mutex::new(None);
/// Рамки `Outliner.showAABB`: показаны и гаснут.
static FLASHES: Mutex<Vec<(DVec3, DVec3, u32, i32)>> = Mutex::new(Vec::new());

pub(crate) fn flash(lo: DVec3, hi: DVec3, rgb: u32) {
    let mut g = FLASHES.lock().unwrap_or_else(|e| e.into_inner());
    g.retain(|b| b.0 != lo);
    g.push((lo, hi, rgb, 1));
}

/// `showAABB` with a time to live.
pub(crate) fn flash_for(lo: DVec3, hi: DVec3, rgb: u32, ttl: i32) {
    flash(lo, hi, rgb);
    if let Some(b) = FLASHES.lock().unwrap_or_else(|e| e.into_inner()).last_mut() {
        b.3 = ttl;
    }
}

pub(crate) fn draw_boxes(draw: &mut dyn WorldDrawContext, cam: DVec3, partial: f32) {
    let mut out = Vec::new();
    let (selected, valid) = crate::ejector::client_boxes();
    if selected.is_some() && let Some((lo, hi)) = *TARGET.lock().unwrap_or_else(|e| e.into_inner()) {
        out.extend(box_edges(lo, hi, 1. / 16., 0xff_cb74, cam));
    }
    if let Some((p, rgb)) = valid {
        let p = p.as_dvec3();
        out.extend(box_edges(p, p + DVec3::new(1., 0., 1.), 1. / 16., rgb, cam));
    }
    for (lo, hi, rgb, ttl) in FLASHES.lock().unwrap_or_else(|e| e.into_inner()).iter() {
        // У `showAABB` толщина по умолчанию — 1/32.
        out.extend(box_edges(*lo, *hi, opacity(*ttl, partial) / 32., *rgb, cam));
    }
    draw_prisms(draw, cam, out);
}

fn bounds(boxes: impl IntoIterator<Item = [f64; 6]>) -> Option<(DVec3, DVec3)> {
    let mut result: Option<(DVec3, DVec3)> = None;
    for [x, y, z, x1, y1, z1] in boxes {
        let lo = DVec3::new(x, y, z);
        let hi = DVec3::new(x1, y1, z1);
        if !lo.is_finite() || !hi.is_finite() || lo.cmpge(hi).any() {
            continue;
        }
        result = Some(result.map_or((lo, hi), |(a, b)| (a.min(lo), b.max(hi))));
    }
    result
}

/// Native read-only bridge; no retargeting or binding writes.
pub fn free_curve_cursor(
    h: &dyn ClientHost,
    eye: [f64; 3],
    dir: [f64; 3],
    reach: f64,
    width: f32,
) -> Vec<mod_api::WorldLine> {
    crate::railway::free_track_lines(h, eye, dir, reach, width)
}

pub fn stage_track(
    h: &dyn ClientHost,
    pos: [i32; 3],
    state: mod_api::BlockState,
    width: f32,
) -> bool {
    crate::railway::outline::stage(h, pos, state, width)
}

pub(crate) fn clear_arm() {
    *TARGET.lock().unwrap_or_else(|e| e.into_inner()) = None;
    FLASHES.lock().unwrap_or_else(|e| e.into_inner()).clear();
    *ARMS.lock().unwrap_or_else(|e| e.into_inner()) = Arms::default();
}
fn arm_edges(b: ArmBox, cam: DVec3, partial: f32) -> Vec<Prism> {
    let width = opacity(b.ttl, partial) / 16.;
    if width == 0. {
        return Vec::new();
    }
    box_edges(b.lo, b.hi, width, if b.take { 0x7f_cde0 } else { 0xdd_c166 }, cam)
}

/// `AABBOutline`: двенадцать рёбер, раздутых на 1/128 от камеры.
pub(crate) fn box_edges(lo: DVec3, hi: DVec3, width: f64, rgb: u32, cam: DVec3) -> Vec<Prism> {
    let inside = cam.cmpge(lo).all() && cam.cmplt(hi).all();
    let inflation = DVec3::splat(if inside { -1. / 128. } else { 1. / 128. });
    let (lo, hi) = (lo - inflation, hi + inflation);
    if lo.cmpge(hi).any() {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(12);
    for a in 0..3 {
        let (j, k) = ((a + 1) % 3, (a + 2) % 3);
        for end_j in [lo[j], hi[j]] {
            for end_k in [lo[k], hi[k]] {
                let mut from = lo;
                from[j] = end_j;
                from[k] = end_k;
                let mut to = from;
                to[a] = hi[a];
                out.push(Prism {
                    a: from,
                    b: to,
                    width,
                    rgb,
                });
            }
        }
    }
    out
}

pub(crate) fn draw_arm(draw: &mut dyn WorldDrawContext, camera: DVec3, partial: f32) {
    let boxes: Vec<_> = ARMS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .boxes
        .values()
        .copied()
        .collect();
    draw_prisms(
        draw,
        camera,
        boxes
            .into_iter()
            .flat_map(|b| arm_edges(b, camera, partial)),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_prism_extends_half_width_and_rotates_with_the_segment() {
        let a = DVec3::new(21., 30., 40.);
        let b = DVec3::new(21., 31., 41.);
        let p = Prism {
            a,
            b,
            width: 0.125,
            rgb: 0x95_cd41,
        };
        let faces = p.faces().unwrap();
        let d = (b - a).normalize();
        assert!((faces[0].1 + d).length() < 1e-12);
        assert!((faces[1].1 - d).length() < 1e-12);
        for q in faces[0].0 {
            assert!(((q - a).dot(d) + 0.0625).abs() < 1e-12);
        }
        assert!((faces[0].0[0].distance(faces[0].0[1]) - 0.125).abs() < 1e-12);
        for q in faces[1].0 {
            assert!(((q - b).dot(d) - 0.0625).abs() < 1e-12);
        }
    }

    #[test]
    fn arm_uses_real_bounds_and_no_invented_fill_or_mode_color() {
        let (lo, hi) = bounds([
            [1.1, 2., 3.2, 1.8, 2.5, 3.8],
            [1.2, 2.1, 3.1, 1.6, 2.7, 3.9],
        ])
        .unwrap();
        assert_eq!(lo, DVec3::new(1.1, 2., 3.1));
        assert_eq!(hi, DVec3::new(1.8, 2.7, 3.9));
        assert!(bounds([]).is_none());
        let b = ArmBox {
            lo,
            hi,
            ttl: 1,
            take: false,
        };
        let edges = arm_edges(b, DVec3::ZERO, 0.);
        assert_eq!(edges.len(), 12);
        assert!(
            edges
                .iter()
                .all(|p| p.width == 1. / 16. && p.rgb == 0xdd_c166)
        );
        assert_eq!(edges[0].a, lo - DVec3::splat(1. / 128.));
        let inside = arm_edges(ArmBox { take: true, ..b }, (lo + hi) / 2., 0.);
        assert_eq!(inside[0].a, lo + DVec3::splat(1. / 128.));
        assert_eq!(inside[0].rgb, 0x7f_cde0);
        assert_eq!(opacity(-1, 0.), 1.);
        assert_eq!(opacity(-1, 1.), (7_f64 / 8.).powi(3));
        assert_eq!(opacity(-4, 1.), 1. / 8.);
        assert_eq!(opacity(-5, 1.), 0.);
    }
}
