//! Display-only Create 6.0.10 TrackBlockOutline.pickCurves/drawCurveSelection.
//! This may not change the click target, bound-device selection, or any wire data.
use super::*;
use mod_api::{WorldDepth, WorldLine};
use rapier3d_f64::glamx::DQuat;

const HALF: DVec3 = DVec3::new(1.375, 0.125, 0.5);
const CURSOR_OFFSET: DVec3 = DVec3::new(0., 0.125, 0.);
const MAX_RANGE: f64 = 64.;
const BOUNDS_PAD: f64 = 1.625;

#[derive(Clone, Copy, Debug)]
struct Selection {
    anchor: DVec3,
    rx: DQuat,
    ry: DQuat,
    distance: f64,
    centrality: f64,
    a: IVec3,
    b: IVec3,
    i: usize,
}

impl Selection {
    fn rays(&self, origin: DVec3, dir: DVec3, limit: f64) -> Option<(f64, f64)> {
        // Java actually applies -pitch first and then -yaw, not the
        // mathematical inverse of its display transform on an oblique slope.
        let local = |v| self.ry.conjugate() * (self.rx.conjugate() * v);
        let origin = local(origin - self.anchor);
        let dir = local(dir);
        // Vanilla AABB.clip admits only a positive forward entry, not an
        // invented near-face hit when the eye is already inside the prism.
        let dist = intersect(origin, dir, HALF, limit).filter(|t| *t > 0. && *t <= limit)?;
        let center = (origin + dir * dist).distance_squared(DVec3::Y * 0.25);
        Some((dist, center))
    }

    fn lines(&self, held: bool, width: f32) -> Vec<WorldLine> {
        let transform =
            |corner: DVec3| (self.anchor + CURSOR_OFFSET + self.ry * (self.rx * corner)).to_array();
        let color = if held { 0x66ff_3f1f } else { 0x6600_0000 };
        let mut result = Vec::with_capacity(12);
        for a in 0..3 {
            let (j, k) = ((a + 1) % 3, (a + 2) % 3);
            for side_j in [-1., 1.] {
                for side_k in [-1., 1.] {
                    let mut lo = -HALF;
                    lo[j] *= side_j;
                    lo[k] *= side_k;
                    let mut hi = lo;
                    hi[a] = HALF[a];
                    result.push(WorldLine::new(
                        transform(lo),
                        transform(hi),
                        color,
                        width,
                        WorldDepth::Tested,
                    ));
                }
            }
        }
        result
    }
}

fn choose(
    curves: impl IntoIterator<Item = Curve>,
    eye: DVec3,
    dir: DVec3,
    limit: f64,
) -> Option<Selection> {
    if !eye.is_finite()
        || !dir.is_finite()
        || dir == DVec3::ZERO
        || !limit.is_finite()
        || limit <= 0.
    {
        return None;
    }
    let mut nearest: Option<Selection> = None;
    for c in curves {
        let a = c.a.point;
        let b = c.b.point;
        let ca = a + c.a.axis.as_dvec3().normalize_or_zero() * c.h;
        let cb = b + c.b.axis.as_dvec3().normalize_or_zero() * c.h;
        let low = a.min(b).min(ca).min(cb) - DVec3::splat(BOUNDS_PAD);
        let high = a.max(b).max(ca).max(cb) + DVec3::splat(BOUNDS_PAD);
        if intersect(eye - (low + high) * 0.5, dir, (high - low) * 0.5, limit).is_none() {
            continue;
        }
        let mut best: Option<Selection> = None;
        let ts = c.segment_ts();
        for (i, samples) in ts.windows(3).enumerate() {
            let start = c.sample(samples[0]).0;
            let end = c.sample(samples[2]).0;
            let d = end - start;
            if !d.is_finite() || d.length_squared() < 1e-12 {
                continue;
            }
            let yaw = d.x.atan2(d.z);
            // TrackRenderer uses the square root in float before calculating pitch.
            let horizontal = ((d.x * d.x + d.z * d.z) as f32).sqrt();
            let pitch = f64::from(horizontal).atan2(d.y) - std::f64::consts::FRAC_PI_2;
            let mut at = Selection {
                anchor: (start + end) * 0.5,
                rx: DQuat::from_rotation_x(pitch),
                ry: DQuat::from_rotation_y(yaw),
                distance: 0.,
                centrality: 0.,
                a: c.a.pos,
                b: c.b.pos,
                i,
            };
            let Some((distance, centrality)) = at.rays(eye, dir, limit) else {
                continue;
            };
            at.distance = distance;
            at.centrality = centrality;
            // Original tests the hit closest to (0, .25, 0) inside one curve.
            if best.is_none_or(|old| centrality <= old.centrality) {
                best = Some(at);
            }
        }
        if let Some(at) = best
            && nearest.is_none_or(|old| {
                // The original cross-curve iteration uses a map in a
                // mutable range. Prefer the nearest primary deterministically
                // rather than letting map iteration flicker between ties.
                at.distance
                    .total_cmp(&old.distance)
                    .then_with(|| {
                        (at.a.to_array(), at.b.to_array(), at.i).cmp(&(
                            old.a.to_array(),
                            old.b.to_array(),
                            old.i,
                        ))
                    })
                    .is_lt()
            })
        {
            nearest = Some(at);
        }
    }
    nearest
}

/// Same picked segment as the stock curve cursor. A device may use the
/// original pick geometry but never use a presentation colour as authority.
pub(super) fn binding_selection(curves:impl IntoIterator<Item=Curve>, eye:DVec3, look:DVec3, limit:f64)->Option<(IVec3,bool,CurvePoint)> {
    let s=choose(curves,eye,look,limit)?;
    let dir=s.ry*(s.rx*DVec3::Z);
    Some((s.a,look.dot(dir)<0.,CurvePoint{other:s.b,segment:s.i.try_into().ok()?}))
}

// TrackBlockOutline.drawCurveSelection renders even when a targeting device
// independently draws a marker. Only a main-hand track changes cursor colour.
fn cursor_uses_track_color(main: Option<&str>) -> bool {
    main == Some(ID)
}

pub(crate) fn free_track_lines(
    h: &dyn ClientHost,
    eye: [f64; 3],
    dir: [f64; 3],
    reach: f64,
    width: f32,
) -> Vec<WorldLine> {
    if !width.is_finite() || width <= 0. {
        return Vec::new();
    }
    let main = h.local_player().and_then(|p| LivingRef::new(p.entity()).hand_item(h, Hand::Main)).map(|s| s.item().id(h));
    pick_free(h, eye, dir, reach)
        .map(|s| s.lines(cursor_uses_track_color(main.as_deref()), width))
        .unwrap_or_default()
}

/// Кривая под прицелом: концы и середина отрезка (`BezierPointSelection`).
pub(crate) fn hovered(h: &dyn ClientHost) -> Option<(IVec3, IVec3, DVec3)> {
    let p = h.local_player()?;
    let view = client_view(h, p)?;
    let reach = LivingRef::new(p.entity()).attribute_value(h, "minecraft:block_interaction_range").unwrap_or(4.5);
    pick_free(h, view.eye.to_array(), view.look.to_array(), reach).map(|s| (s.a, s.b, s.anchor))
}

fn pick_free(h: &dyn ClientHost, eye: [f64; 3], dir: [f64; 3], reach: f64) -> Option<Selection> {
    let eye = DVec3::from_array(eye);
    let dir = DVec3::from_array(dir).normalize_or_zero();
    if !eye.is_finite()
        || !dir.is_finite()
        || dir == DVec3::ZERO
        || !reach.is_finite()
        || reach <= 0.
    {
        return None;
    }
    let Some(player) = h.local_player() else {
        return None;
    };
    let Some(level) = player.entity().level(h) else {
        return None;
    };
    let reach = reach.min(MAX_RANGE);
    let positions: Vec<_> = CURVE_CLIENT
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .filter(|(l, p)| {
            *l == level && p.as_dvec3().distance_squared(eye) < (range() + reach).powi(2)
        })
        .map(|&(_, p)| p)
        .collect();
    if positions.is_empty() {
        return None;
    }
    let Some(clip) = level.clip(
        h,
        eye.to_array(),
        (eye + dir * reach).to_array(),
        mod_api::ClipBlock::Outline,
        mod_api::ClipFluid::None,
    ) else {
        return None;
    };
    let limit = if clip.miss {
        reach
    } else {
        let distance = eye.distance(DVec3::from_array(clip.location));
        if !distance.is_finite() {
            return None;
        }
        // Don't paint the outline if its selected segment lies behind a block.
        distance.min(reach)
    };
    // Java compares against the actual Minecraft hit result, including an
    // entity in front of the curve (not merely a block-only world ray).
    let limit=if let Some(mod_api::CrosshairTarget::Entity{point,..})=h.crosshair_target(){
        let e=eye.distance(DVec3::from_array(point)); if !e.is_finite(){return None;} limit.min(e)
    }else{limit};
    let curves = positions
        .into_iter()
        .filter(|&p| level.is_loaded(h, p.to_array()) && block_of(&state_at(h, level, p)) == ID)
        .flat_map(|p| saved(h, level, p))
        .filter_map(|(c, primary)| primary.then_some(c));
    choose(curves, eye, dir, limit)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn curve(y: i32) -> Curve {
        Curve::new(
            End::from(IVec3::new(0, y, 0), "xo", DVec3::X).unwrap(),
            End::from(IVec3::new(9, y, 9), "zo", DVec3::NEG_Z).unwrap(),
        )
    }

    #[test]
    fn free_curve_uses_fixed_original_footprint_width_lift_and_color() {
        let s = Selection {
            anchor: DVec3::new(8., 11., 7.),
            rx: DQuat::IDENTITY,
            ry: DQuat::IDENTITY,
            distance: 0.,
            centrality: 0.,
            a: IVec3::ZERO,
            b: IVec3::X,
            i: 0,
        };
        let free = s.lines(false, 2.5);
        let held = s.lines(true, 2.5);
        assert_eq!(free.len(), 12);
        assert_eq!(held.len(), 12);
        assert!(free.iter().all(|line| line.color == 0x66000000
            && line.width == 2.5
            && line.depth == WorldDepth::Tested));
        assert!(held.iter().all(|line| line.color == 0x66ff3f1f));
        let (lo, hi) = free
            .iter()
            .flat_map(|l| [l.from, l.to])
            .map(DVec3::from_array)
            .fold(
                (DVec3::splat(f64::INFINITY), DVec3::splat(f64::NEG_INFINITY)),
                |(lo, hi), p| (lo.min(p), hi.max(p)),
            );
        assert_eq!(lo.to_array(), [6.625, 11., 6.5]);
        assert_eq!(hi.to_array(), [9.375, 11.25, 7.5]);
    }

    #[test]
    fn free_curve_cast_reproduces_source_rotation_order_and_positive_entry() {
        let s = Selection {
            anchor: DVec3::new(4., 3., 2.),
            rx: DQuat::from_rotation_x(0.56),
            ry: DQuat::from_rotation_y(0.8),
            distance: 0.,
            centrality: 0.,
            a: IVec3::ZERO,
            b: IVec3::X,
            i: 0,
        };
        let from = s.anchor + s.rx * (s.ry * DVec3::new(0.2, 2.5, 0.1));
        let dir = s.rx * (s.ry * DVec3::NEG_Y);
        assert!((s.rays(from, dir, 3.).unwrap().0 - 2.375).abs() < 1e-10);
        assert!(s.rays(from, dir, 2.).is_none());
        assert!(s.rays(s.anchor, dir, 3.).is_none());
    }

    #[test]
    fn targeting_uses_the_actual_wide_curve_cursor_and_bounds_an_occluding_hit() {
        let a=End::from(IVec3::new(-30,84,12),"xo",DVec3::X).unwrap();
        let b=End::from(IVec3::new(-14,87,12),"xo",DVec3::NEG_X).unwrap();
        let c=Plan::solve(a,b,false).unwrap().curve().unwrap();
        let (_,i)=(c.count(),c.count()/2);
        let q=c.sample(c.segment_ts()[i]).0+DVec3::Z*1.22;
        let eye=q+DVec3::Y*3.0;
        let dir=DVec3::NEG_Y;
        let selected=choose([c],eye,dir,4.5).unwrap();
        let (rail,front,point)=binding_selection([c],eye,dir,4.5).unwrap();
        assert_eq!(rail,c.a.pos);assert_eq!(point.other,c.b.pos);assert_eq!(point.segment as usize,selected.i);
        assert_eq!(front,dir.dot(selected.ry*(selected.rx*DVec3::Z))<0.);
        assert!(super::super::pick([c],eye,dir,4.5).is_none(),"former binding box really missed the visible edge");
        assert!(binding_selection([c],eye,dir,1.5).is_none(),"front wall or entity clips it");
    }

    #[test]
    fn free_curve_raycast_misses_behind_block_limit_and_lateral_miss() {
        let c = curve(0);
        let i = c.count() / 2;
        let center = c.sample(c.segment_ts()[i]).0;
        let eye = center + DVec3::Y * 4.;
        let hit = choose([c], eye, DVec3::NEG_Y, 4.5).unwrap();
        assert!((hit.i as isize + 1 - i as isize).abs() <= 1);
        assert!(choose([c], eye, DVec3::NEG_Y, 3.).is_none());
        assert!(choose([c], eye + DVec3::X * 14., DVec3::NEG_Y, 4.5).is_none());
    }

    #[test]
    fn free_curve_crossing_selection_prefers_nearest_and_stable_position_tie() {
        let low = curve(0);
        let center = low.sample(low.segment_ts()[low.count() / 2]).0;
        let mut high = curve(2);
        // Turn the second primary path 90 degrees around the hovered center,
        // so the two actual chords cross in plan view at different heights.
        for end in [&mut high.a, &mut high.b] {
            let d = end.point - center;
            end.point = center + DVec3::new(d.z, d.y, -d.x);
            let d = end.axis;
            end.axis = IVec3::new(d.z, d.y, -d.x);
            end.pos = end.point.floor().as_ivec3();
        }
        let eye = center + DVec3::Y * 5.;
        for candidates in [[low, high], [high, low]] {
            assert_eq!(choose(candidates, eye, DVec3::NEG_Y, 6.).unwrap().a.y, 2);
        }
        let mut tied = high;
        tied.a.pos.x += 4; // Synthetic key only: the same geometry at exact depth.
        assert_eq!(
            choose([tied, high], eye, DVec3::NEG_Y, 6.).unwrap().a,
            high.a.pos
        );
        assert_eq!(
            choose([high, tied], eye, DVec3::NEG_Y, 6.).unwrap().a,
            high.a.pos
        );
    }

    #[test]
    fn targeting_devices_keep_the_same_native_black_curve_cursor_as_an_empty_hand() {
        let c = curve(0);
        let q = c.sample(c.segment_ts()[c.count()/2]).0;
        let sel = choose([c], q + DVec3::Y * 4., DVec3::NEG_Y, 4.5).unwrap();
        for main in [Some(station::ID),Some(operations::OBSERVER),Some(operations::SIGNAL),None] {
            let lines = sel.lines(cursor_uses_track_color(main), 1.5);
            assert_eq!(lines.len(),12);
            assert!(lines.iter().all(|line| line.color == 0x66000000 && line.depth == WorldDepth::Tested));
        }
        assert!(sel.lines(cursor_uses_track_color(Some(ID)),1.5).iter().all(|line| line.color == 0x66ff3f1f));
    }
}
