//! Create 6.0.10-280 (MIT): TrackBlockOutline.walkShapes/renderShape,
//! TrackVoxelShapes, TrackShape. This selection is not the placement preview.
use super::*;
use mod_api::{WorldDepth, WorldLine};
use rapier3d_f64::glamx::DQuat;
use std::f64::consts::{FRAC_PI_2, FRAC_PI_4, PI};

type Edge = (DVec3, DVec3);
type Box6 = [f64; 6];
const ORTHO_Z: Box6 = [-14., 0., 0., 30., 4., 16.];
const ORTHO_X: Box6 = [0., 0., -14., 16., 4., 30.];
const LONG_Z: Box6 = [-14., 0., -3.3, 30., 4., 19.3];
const LONG_X: Box6 = [-3.3, 0., -14., 19.3, 4., 30.];
const PORTAL_Z: Box6 = [-14., 0., 0., 30., 4., 24.];
const CENTER: DVec3 = DVec3::splat(0.5);
static NEXT: Mutex<Option<Vec<WorldLine>>> = Mutex::new(None);

fn centered_y(angle: f64, p: DVec3) -> DVec3 {
    CENTER + DQuat::from_rotation_y(angle) * (p - CENTER)
}

/// Trace the outside edges of the same axis-aligned box union as
/// VoxelShape.forAllEdges. Coplanar internal seams are not a selection.
fn edges(boxes: &[Box6], t: impl Fn(DVec3) -> DVec3, out: &mut Vec<Edge>) {
    let keys: [Vec<f64>; 3] = std::array::from_fn(|a| {
        let mut k: Vec<_> = boxes.iter().flat_map(|b| [b[a], b[a + 3]]).collect();
        k.sort_by(f64::total_cmp);
        k.dedup();
        k
    });
    let cell = |ijk: [isize; 3]| -> bool {
        let xyz: DVec3 = DVec3::from_array(std::array::from_fn(|a| {
            let k = ijk[a] as usize;
            keys[a]
                .get(k..k.saturating_add(2))
                .map_or(f64::INFINITY, |r| (r[0] + r[1]) / 2.)
        }));
        boxes
            .iter()
            .any(|b| (0..3).all(|a| xyz[a] >= b[a] && xyz[a] < b[a + 3]))
    };
    for axis in 0..3 {
        let (a, b) = ((axis + 1) % 3, (axis + 2) % 3);
        for j in 0..keys[a].len() {
            for k in 0..keys[b].len() {
                let mut run = None;
                for i in 0..keys[axis].len() {
                    let mut mask = 0_u8;
                    if i + 1 < keys[axis].len() {
                        for (bit, [da, db]) in
                            [[-1, -1], [-1, 0], [0, -1], [0, 0]].into_iter().enumerate()
                        {
                            let mut q = [0; 3];
                            q[axis] = i as isize;
                            q[a] = j as isize + da;
                            q[b] = k as isize + db;
                            if cell(q) {
                                mask |= 1 << bit;
                            }
                        }
                    }
                    let expose =
                        matches!(mask.count_ones(), 1 | 3) || matches!(mask, 0b1001 | 0b0110);
                    if expose {
                        run.get_or_insert(i);
                    } else if let Some(first) = run.take() {
                        let mut from = DVec3::ZERO;
                        from[axis] = keys[axis][first];
                        from[a] = keys[a][j];
                        from[b] = keys[b][k];
                        let mut to = from;
                        to[axis] = keys[axis][i];
                        out.push((t(from / 16.), t(to / 16.)));
                    }
                }
            }
        }
    }
}

fn shape_edges(shape: &str) -> Vec<Edge> {
    let mut out = Vec::new();
    let plain = |p| p;
    if matches!(shape, "xo" | "cr_ndx" | "cr_pdx") {
        edges(&[ORTHO_X], plain, &mut out);
    } else if matches!(shape, "zo" | "cr_ndz" | "cr_pdz") {
        edges(&[ORTHO_Z], plain, &mut out);
    }
    match shape {
        "ts" | "tn" | "te" | "tw" => {
            // AngleHelper.horizontalAngle negates Direction.toYRot() on the X axis:
            // East -270° (+90°), West -90°. Portal overhang is asymmetric.
            let angle = match shape {
                "ts" => 0.,
                "tn" => PI,
                "te" => FRAC_PI_2,
                _ => -FRAC_PI_2,
            };
            edges(&[PORTAL_Z], |p| centered_y(angle, p), &mut out);
        }
        "pd" | "cr_pdx" | "cr_pdz" => edges(&[LONG_Z], |p| centered_y(FRAC_PI_4, p), &mut out),
        "nd" | "cr_ndx" | "cr_ndz" => edges(&[LONG_Z], |p| centered_y(-FRAC_PI_4, p), &mut out),
        "cr_o" => edges(&[ORTHO_Z, ORTHO_X], plain, &mut out),
        "cr_d" => edges(&[LONG_Z, LONG_X], |p| centered_y(FRAC_PI_4, p), &mut out),
        "an" | "as" | "ae" | "aw" => {
            let angle = match shape {
                "an" => 0.,
                "as" => PI,
                "ae" => -FRAC_PI_2,
                _ => FRAC_PI_2,
            };
            edges(
                &[LONG_Z],
                |p| {
                    let local = DQuat::from_rotation_x(FRAC_PI_4)
                        * (p + DVec3::new(0., -3. / 16., 1. / 16.));
                    DVec3::Y + centered_y(angle, local)
                },
                &mut out,
            );
        }
        _ => {}
    }
    out
}
fn source_edges(s: &str) -> Option<&'static [Edge]> {
    static ALL: LazyLock<HashMap<&'static str, Vec<Edge>>> = LazyLock::new(|| {
        [
            "xo", "zo", "pd", "nd", "an", "as", "ae", "aw", "ts", "tn", "te", "tw", "cr_o", "cr_d",
            "cr_ndx", "cr_ndz", "cr_pdx", "cr_pdz",
        ]
        .into_iter()
        .map(|s| (s, shape_edges(s)))
        .collect()
    });
    ALL.get(s).map(Vec::as_slice)
}

fn color(held_track: bool, junction: bool) -> u32 {
    // TrackBlockOutline's normalized float -> packed byte, including .4 alpha.
    if !held_track {
        0x66_00_00_00
    } else if junction {
        0x66_ff_3f_1f
    } else {
        0x66_ff_ff_ff
    }
}

/// `ClipboardValueSettingsHandler.drawCustomBlockSelection`: белая рамка блока, с которым
/// работает буфер обмена в руке.
fn clipboard_edges(host: &dyn ClientHost, pos: [i32; 3], state: &str, pixels: f32) -> bool {
    let held = host
        .local_player()
        .and_then(|p| LivingRef::new(p.entity()).hand_item(host, Hand::Main))
        .is_some_and(|s| s.item().id(host) == crate::clipboard::ID);
    let copies = block_of(state) == crate::clipboard::ID || crate::valuesettings::of(state).is_some_and(|w| !w.is_empty());
    if !held || !copies {
        return false;
    }
    let boxes = host.block_collision(pos).into_iter().map(|b| b.map(|v| v * 16.0)).collect::<Vec<_>>();
    if boxes.is_empty() {
        return false;
    }
    let mut out = Vec::new();
    edges(&boxes, |p| p, &mut out);
    let o = DVec3::from_array(pos.map(f64::from));
    let lines = out
        .iter()
        .map(|&(a, b)| WorldLine::new((o + a).to_array(), (o + b).to_array(), 0x66_ff_ff_ff, pixels, WorldDepth::Tested))
        .collect();
    *NEXT.lock().unwrap_or_else(|e| e.into_inner()) = Some(lines);
    true
}

/// Only called by the normal native block-highlight path, after other mods'
/// vetoes and before Horizon emits its stock outline for this one frame.
pub(crate) fn stage(
    host: &dyn ClientHost,
    pos: [i32; 3],
    state: mod_api::BlockState,
    pixels: f32,
) -> bool {
    let Some(state) = host.block_state_string(state) else {
        return false;
    };
    if clipboard_edges(host, pos, &state, pixels) {
        return true;
    }
    if block_of(&state) != ID {
        return false;
    }
    let shape = shape(&state);
    let Some(edges) = source_edges(shape) else {
        return false;
    };
    let held = host
        .local_player()
        .and_then(|p| LivingRef::new(p.entity()).hand_item(host, Hand::Main))
        .is_some_and(|s| s.item().id(host) == ID);
    let color = color(held, source_junction(shape));
    let o = DVec3::from_array(pos.map(f64::from));
    let lines = edges
        .iter()
        .map(|&(from, to)| {
            WorldLine::new(
                (o + from).to_array(),
                (o + to).to_array(),
                color,
                pixels,
                WorldDepth::Tested,
            )
        })
        .collect();
    *NEXT.lock().unwrap_or_else(|e| e.into_inner()) = Some(lines);
    true
}

pub(crate) fn drain(out: &mut Vec<WorldLine>) {
    if let Some(lines) = NEXT.lock().unwrap_or_else(|e| e.into_inner()).take() {
        out.extend(lines);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stock_orthogonal_diagonal_slope_and_junction_selection_shapes() {
        let z = source_edges("zo").unwrap();
        let x = source_edges("xo").unwrap();
        assert_eq!(z.len(), 12);
        assert_eq!(x.len(), 12);
        let maximum = |es: &[Edge], axis: usize| {
            es.iter()
                .map(|(a, b)| a[axis].max(b[axis]))
                .fold(f64::NEG_INFINITY, f64::max)
        };
        assert_eq!(maximum(z, 0), 30. / 16.);
        assert_eq!(maximum(x, 2), 30. / 16.);
        assert_eq!(maximum(z, 2), 1.);
        assert!(maximum(source_edges("ae").unwrap(), 1) > 1.);
        assert!(source_edges("cr_o").unwrap().len() > 24); // actual exposed cross, not two boxes
        assert_eq!(source_edges("cr_pdx").unwrap().len(), 24); // separate passes in the original mixed crossing
        assert!(source_edges("none").is_none());
    }

    #[test]
    fn portal_shape_overhang_follows_the_original_facing() {
        for (shape, axis, direction) in
            [("ts", 2, 1.), ("tn", 2, -1.), ("te", 0, 1.), ("tw", 0, -1.)]
        {
            let (lo, hi) = source_edges(shape).unwrap().iter().fold(
                (f64::INFINITY, f64::NEG_INFINITY),
                |(lo, hi), (a, b)| {
                    let a = direction * (a[axis] - 0.5);
                    let b = direction * (b[axis] - 0.5);
                    (lo.min(a.min(b)), hi.max(a.max(b)))
                },
            );
            assert!((lo + 0.5).abs() < 1e-12, "{shape}: {lo}");
            assert!((hi - 1.).abs() < 1e-12, "{shape}: {hi}");
        }
    }

    #[test]
    fn stock_track_highlight_marks_only_crossings_as_junctions_on_untilted_track() {
        for shape in [
            "cr_o", "cr_d", "cr_ndx", "cr_ndz",
            "cr_pdx", "cr_pdz",
        ] {
            assert_eq!(color(true, source_junction(shape)), 0x66ff3f1f, "{shape}");
            assert_eq!(color(false, source_junction(shape)), 0x66000000, "{shape}");
        }
        for shape in ["xo", "zo", "pd", "nd", "an", "as", "ae", "aw", "tn", "ts", "te", "tw"] {
            assert_eq!(color(true, source_junction(shape)), 0x66ffffff, "{shape}");
        }
    }

    #[test]
    fn stock_track_highlight_uses_original_alpha_and_validity_color() {
        assert_eq!(color(false, false), 0x66000000);
        assert_eq!(color(true, false), 0x66ffffff);
        assert_eq!(color(true, true), 0x66ff3f1f);
    }
}
