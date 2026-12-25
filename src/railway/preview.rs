//! Create 6.0.10 (MIT): TrackPlacement.clientTick/line, BezierConnection.getNormal, PlaceExtendedCurvePacket.
//! Use the bound sprint mapping, not a physical Ctrl key or the player's running flag.
use super::*;
use crate::create_outlines::{Prism, draw_prisms, opacity};

#[derive(Clone, Copy)]
struct Edge {
    prism: Prism,
    ttl: i32,
}

#[derive(Default)]
struct Bars {
    end: Vec<Edge>,
    curve: Vec<Edge>,
}
impl Bars {
    fn age(&mut self) {
        for list in [&mut self.end, &mut self.curve] {
            list.retain_mut(|edge| {
                edge.ttl -= 1;
                edge.ttl >= -8
            });
        }
    }
    fn refresh(list: &mut Vec<Edge>, prisms: impl IntoIterator<Item = Prism>) {
        list.clear();
        list.extend(prisms.into_iter().map(|prism| Edge { prism, ttl: 1 }));
    }
    fn at(&self, partial: f32) -> impl Iterator<Item = Prism> + '_ {
        self.end.iter().chain(&self.curve).filter_map(move |edge| {
            let w = opacity(edge.ttl, partial) * edge.prism.width;
            (w > 0.).then_some(Prism {
                width: w,
                ..edge.prism
            })
        })
    }
}
const BAD: u32 = 0xEA_5C2B;
const GOOD: u32 = 0x95_CD41;
fn color(a: f32) -> u32 {
    [16, 8, 0].into_iter().fold(0, |out, bit| {
        let from = ((BAD >> bit) & 255) as f32;
        let to = ((GOOD >> bit) & 255) as f32;
        out | (((from + (to - from) * a) as u32) << bit)
    })
}
fn chase(a: f32, valid: bool) -> f32 {
    // LerpedFloat.tickChaser uses Mth.equal(double,double), then EXP in f64.
    let target = if valid { 1.0_f64 } else { 0. };
    let current = f64::from(a);
    if (target - current).abs() < 0.00001 {
        target as f32
    } else {
        (current + (target - current) * 0.25) as f32
    }
}
fn style(a: f32) -> (f64, f64) {
    (
        f64::from(a * 7. / 8. + 1. / 8.),
        f64::from(a * 1. / 16. + 1. / 16.),
    )
}
#[derive(Default)]
struct Preview {
    bars: Bars,
    hints: ground_hints::Hints,
    a: f32,
    sent: Option<bool>,
}
static PREVIEW: LazyLock<Mutex<Preview>> = LazyLock::new(|| Mutex::new(Preview::default()));
pub(crate) fn clear() {
    *PREVIEW.lock().unwrap() = Preview::default();
}
pub(crate) fn draw(
    draw: &mut dyn mod_api::WorldDrawContext,
    camera: DVec3,
    partial: f32,
) {
    let bars = {
        let ui = PREVIEW.lock().unwrap();
        ui.bars.at(partial).collect::<Vec<_>>()
    };
    draw_prisms(draw, camera, bars);
    PREVIEW.lock().unwrap().hints.draw(draw, camera, partial);
}
/// In Create, BezierConnection.getNormal builds T × normalize(up × T);
/// TrackPlacement.clientTick then crosses this with unit T. Thus its side
/// is normalize(up × T), not raw up × T: slopes must not squeeze the gauge.
fn curve_lateral(curve: Curve, parameter: f64, tangent: DVec3) -> DVec3 {
    up(curve, parameter).cross(tangent).normalize_or_zero() * (15. / 16.)
}
pub(super) fn preview_track_hand(main: Option<&str>, off: Option<&str>) -> Option<Hand> {
    // Original tests main hand for the track item before checking its foil.
    // An unbound main-hand track therefore masks a selected offhand one.
    if main == Some(ID) {
        Some(Hand::Main)
    } else if off == Some(ID) {
        Some(Hand::Off)
    } else {
        None
    }
}

pub(crate) fn update(h: &mut dyn ClientHost) {
    let mut ui = PREVIEW.lock().unwrap();
    requirements::age();
    status::queue(None);
    ui.bars.age();
    ui.hints.age();
    let Some(p) = h.local_player() else {
        ui.sent = None;
        return;
    };
    let living = LivingRef::new(p.entity());
    let main = living.hand_item(h, Hand::Main);
    let off = living.hand_item(h, Hand::Off);
    let main_id = main.as_ref().map(|s| s.item().id(h));
    let off_id = off.as_ref().map(|s| s.item().id(h));
    let main_id = main_id.as_deref();
    let off_id = off_id.as_deref();
    let Some(l) = p.entity().level(h) else { return };
    let stack = match preview_track_hand(main_id, off_id) {
        Some(Hand::Main) => main.as_ref().map(|stack| (Hand::Main, stack)),
        Some(Hand::Off) => off.as_ref().map(|stack| (Hand::Off, stack)),
        _ => None,
    };
    let Some((hand, stack)) = stack else {
        ui.sent = None;
        return;
    };
    let Some(a) = sel(stack) else {
        ui.sent = None;
        return;
    };
    let ext = h
        .mapping("key.sprint")
        .ok()
        .flatten()
        .is_some_and(|m| m.down);
    if hand == Hand::Off {
        // Ordinary offhand use never enters the authoritative connection
        // branch in Create. The extended hint here is preview only.
        ui.sent = None;
    } else if ui.sent != Some(ext) {
        if let Some(tok) = createui::TO_SERVER_UI.get() {
            let here = p
                .entity()
                .position(h)
                .map(DVec3::from_array)
                .unwrap_or_default()
                .floor()
                .as_ivec3();
            let mut m = createui::UiMsg::at(createui::UI_TRACK_EXTEND, here);
            m.value = i32::from(ext);
            if tok.send(h, &m).is_ok() {
                ui.sent = Some(ext);
            }
        }
    }
    let Some(mod_api::CrosshairTarget::Block {
        pos, hit, state, ..
    }) = h.crosshair_target()
    else {
        return;
    };
    let clicked = IVec3::new(pos.x, pos.y, pos.z);
    let st = h.block_state_string(state).unwrap_or_default();
    let Some(look) = curve_point::client_view(h,p).map(|v|v.look) else {
        return;
    };
    let (q, s, heading) = if block_of(&st) == ID {
        (clicked, shape(&st), "")
    } else {
        if h.block_states().replaceable(state) == Some(true) {
            return;
        }
        let q = clicked + IVec3::from_array(hit.face);
        let Some(yaw) = p.entity().rotation(h).map(|v| v[0]) else{return;};
        let facing = mech::look_vec(yaw,0.);
        (q, placed_shape(h, l, q, facing),shape_for(facing,|_|false))
    };
    let st1 = state_at(h, l, a.pos);
    let counts = std::cell::OnceCell::new();
    let count = |id: &str| -> Option<u32> {
        let counts = counts.get_or_init(|| {
            let mut counts = HashMap::<String, u32>::new();
            for st in p.inventory(h)?.iter().chain(off.as_ref()) {
                let total = counts.entry(st.item().id(h)).or_default();
                *total = total.saturating_add(st.count());
            }
            Some(counts)
        }).as_ref()?;
        Some(counts.get(id).copied().unwrap_or_default())
    };
    let confirmed = if block_of(&st1) == ID {
        requirements::hover(h, p, l, hand, stack, off.as_ref(), a, q,
            shape(&st1), (block_of(&st)==ID).then_some(s), heading, look,
            clicked, IVec3::from_array(hit.face), ext, &count)
    } else { None };
    // A remote client cannot query native support or block-entity-dependent
    // paving. For its own actual hit, use the server's matching measured
    // endpoint and price; the existing neighbor probes remain independent.
    let s = confirmed.as_ref().map(|v|v.0.as_str()).unwrap_or(s);
    let Some(b) = End::from(q, s, look) else { return; };
    let solved = Plan::solve(a,b,ext);
    // Do not promote an unloaded first anchor to an "original_missing" message.
    // In the author SDK the local game mode and real held components precede
    // any feedback; a different UI currently owning the bar wins at flush.
    let first_checks = a.pos==b.pos || a.pos.as_dvec3().distance_squared(b.pos.as_dvec3())>f64::from(cfg::MAX_TRACK_PLACEMENT_LENGTH.get()).powi(2);
    // Upstream checks TrackBlockEntity.isTilted before validating its geometry.
    // The port does not carry its smoothingAngle. Do not infer it from a slope
    // (a natural incline is not tilt) or invent a verdict for a turning BE.
    let may_smooth = block_of(&st)==ID && prop(&st,"turn")==Some("true");
    if h.playing() && p.is_spectator(h)==Some(false) &&
       (first_checks || (!st1.is_empty() && l.is_loaded(h,a.pos.to_array()) && (block_of(&st1)!=ID || !may_smooth))) {
        status::queue(status::classify(a,b,block_of(&st1)==ID,block_of(&st)==ID,
           solved.as_ref().map(|_|()).map_err(|&key|key),confirmed.as_ref().map(|v|v.1)));
    }
    let plan = if block_of(&st1) == ID {solved.ok()} else {None};
    let creative = p.is_creative(h) == Some(true);
    let valid = |plan: &Plan| {
        prepare(h, l, plan, shape(&st1), s).is_ok_and(|(_, need, _, _)| {
            creative
                || (count(ID).is_some_and(|n| n>=need)
                    && paving::plan(h, l, p, plan).is_none_or(|pv| count(&pv.item).is_some_and(|n|n>=pv.cost)))
        })
    };
    let ok = plan.as_ref().is_some_and(|plan| confirmed.as_ref().map_or_else(||valid(plan), |v|v.1==status::Funding::Enough));
    if hit.face == [0, 1, 0] && block_of(&st1) == ID && ground_hints::available() {
        let key = ground_hints::Key {
            level: l,
            first: a,
            at: q,
            shape: s.to_string(),
            source_shape: shape(&st1).to_string(),
            demand: (ext, creative, stack.count()),
            hand,
            yaw: ground_hints::yaw_bucket(look),
        };
        ui.hints.refresh(key, |target| {
            if !l.is_loaded(h, target.to_array()) {
                return None;
            }
            // Match TrackPlacement: reuse the actual hover's prospective track
            // state for neighboring cells, but plan each destination independently.
            let end = End::from(target, s, look)?;
            Some(Plan::solve(a, end, ext).as_ref().is_ok_and(valid))
        });
    }
    ui.a = chase(ui.a, ok);
    let rgb = color(ui.a);
    let (amount, width) = style(ui.a);
    let mut ends_prisms = Vec::with_capacity(4);
    let ends = plan.as_ref().map_or([a, b], |p| p.ends);
    let ex = if ok {
        plan.as_ref().unwrap().extent
    } else {
        [0, 0]
    };
    let curve = plan.as_ref().and_then(Plan::curve);
    let lift = DVec3::Y * 0.25;
    for i in 0..2 {
        let end = ends[i];
        let axis = end.axis.as_dvec3();
        let dir = axis.normalize();
        let normal = end.normal.cross(dir) * (15. / 16.);
        let ext = ex[i]
            - if i == 0 && curve.is_none() && ex[i] > 0 {
                2
            } else {
                0
            };
        for sign in [-1., 1.] {
            let v = end.point + normal * sign + lift;
            ends_prisms.push(Prism {
                a: v - dir * 0.125,
                b: v + axis * ext as f64,
                width: 1. / 8.,
                rgb,
            });
        }
    }
    Bars::refresh(&mut ui.bars.end, ends_prisms);
    if let Some(c) = curve {
        let n = c.count();
        let mut segments = Vec::with_capacity(n * 2);
        let mut prev: Option<[DVec3; 2]> = None;
        for i in 0..=n {
            let t = i as f64 / n.max(1) as f64;
            let (pos, deriv) = c.sample(t);
            let lateral = curve_lateral(c, t, deriv);
            let rails = [pos + lift + lateral, pos + lift - lateral];
            if let Some(old) = prev {
                for j in 0..2 {
                    let mid = (old[j] + rails[j]) * 0.5;
                    segments.push(Prism {
                        a: mid.lerp(old[j], amount),
                        b: mid.lerp(rails[j], amount),
                        width,
                        rgb,
                    });
                }
            }
            prev = Some(rails);
        }
        // Actual new curves remove old excess keys immediately. If no curve
        // is offered, original Catnip leaves the previous keys to fade.
        Bars::refresh(&mut ui.bars.curve, segments);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grade_preview_preserves_create_full_width_at_every_planned_segment() {
        let p = IVec3::new(-30,84,12);
        for h in [-3,3] {
            let a = End::from(p, "xo",DVec3::X).unwrap();
            let b = End::from(p + IVec3::new(16,h,0), "xo",-DVec3::X).unwrap();
            for extended in [false,true] {
                let c = Plan::solve(a,b,extended).unwrap().curve().unwrap();
                let n = c.count();
                let mut max_dy: f64 = 0.;
                let mut min_width = f64::INFINITY;
                let mut max_width = f64::NEG_INFINITY;
                for i in 0..=n {
                    let t = i as f64/n as f64;
                    let (at,tangent) = c.sample(t);
                    max_dy = max_dy.max(tangent.y.abs());
                    let side = curve_lateral(c,t,tangent);
                    let actual = (at + side).distance(at - side);
                    min_width = min_width.min(actual);
                    max_width = max_width.max(actual);
                    assert!(side.dot(tangent).abs() < 1e-10);
                }
                eprintln!("headless Plan::solve rise={h}, extended={extended}, {n} segments, min={min_width:.9}, max={max_width:.9}, expected 1.875");
                assert!((min_width - 30./16.).abs() < 1e-10 && (max_width - 30./16.).abs()<1e-10,
                    "rise {h}, extended {extended}, preview width {min_width:.9}..{max_width:.9} vs source 1.875");
                assert!(max_dy > 0.2);
            }
        }
    }

    #[test]
    fn raised_quarter_turn_matches_the_original_double_cross_and_keeps_each_side() {
        let p = IVec3::new(-30,84,12);
        let a = End::from(p,"xo",DVec3::X).unwrap();
        let b = End::from(p + IVec3::new(10,2,10),"zo",DVec3::Z).unwrap();
        let c = Plan::solve(a,b,false).unwrap().curve().unwrap();
        for i in 0..=c.count() {
            let t = i as f64 / c.count() as f64;
            let (_, tangent) = c.sample(t);
            let source_normal = tangent.cross(up(c,t).cross(tangent).normalize());
            let source_side = source_normal.cross(tangent) * (15./16.);
            assert!((curve_lateral(c,t,tangent) - source_side).length() < 1e-10);
        }
    }

    #[test]
    fn ordinary_flat_turn_keeps_orientation_and_unchanged_preview_width() {
        let p = IVec3::new(-30,84,12);
        let a = End::from(p,"xo",DVec3::X).unwrap();
        let b = End::from(p + IVec3::new(8,0,8),"zo",DVec3::Z).unwrap();
        let c = Plan::solve(a,b,false).unwrap().curve().unwrap();
        for i in 0..=c.count() {
            let t = i as f64 / c.count() as f64;
            let (_,tangent) = c.sample(t);
            let side = curve_lateral(c,t,tangent);
            assert!((side - up(c,t).cross(tangent) * (15./16.)).length() < 1e-12);
        }
    }

    #[test]
    fn offhand_track_preview_preserves_main_track_precedence_and_binding_cues() {
        assert_eq!(preview_track_hand(None, Some(ID)), Some(Hand::Off));
        assert_eq!(
            preview_track_hand(Some("minecraft:stick"), Some(ID)),
            Some(Hand::Off)
        );
        assert_eq!(preview_track_hand(Some(ID), Some(ID)), Some(Hand::Main));
        assert_eq!(
            preview_track_hand(Some(ID), Some(station::ID)),
            Some(Hand::Main)
        );
        assert_eq!(preview_track_hand(None, Some(station::ID)), None);
        assert_eq!(preview_track_hand(None, None), None);


    }

    #[test]
    fn create_rail_prisms_chase_original_colors_widths_and_dashes() {
        assert_eq!(color(0.), 0xEA_5C2B);
        assert_eq!(color(1.), 0x95_CD41);
        let a = chase(0., true);
        assert_eq!(a, 0.25);
        assert_eq!(color(a), 0xD4_7830);
        assert_eq!(chase(a, false), 0.1875);
        assert_eq!(style(0.), (1. / 8., 1. / 16.));
        assert_eq!(style(1.), (1., 1. / 8.));
        assert_eq!(style(a), (11. / 32., 5. / 64.));
    }

    #[test]
    fn create_rail_prisms_shrink_after_loss_and_replace_surplus_segments() {
        let mut b = Bars::default();
        let p = Prism {
            a: DVec3::ZERO,
            b: DVec3::Z,
            width: 0.125,
            rgb: GOOD,
        };
        Bars::refresh(&mut b.curve, [p, p]);
        assert_eq!(b.at(0.).count(), 2);
        b.age();
        b.age();
        assert_eq!(
            b.at(1.).next().unwrap().width,
            p.width * (7_f64 / 8.).powi(3)
        );
        Bars::refresh(&mut b.curve, [p]);
        assert_eq!(b.at(0.).count(), 1);
        for _ in 0..6 {
            b.age();
        }
        // Original cutoff is strictly below 1/8, not below or equal.
        assert_eq!(b.at(0.).next().unwrap().width, p.width / 8.);
        assert_eq!(b.at(0.5).count(), 0);
        b.age();
        assert_eq!(b.at(0.).count(), 0);
    }
}
