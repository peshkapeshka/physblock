//! Create 6.0.10: SuperGlueSelectionHandler and SuperGlueRemovalPacket (MIT).
//! The attack intent names only the geometry the sender expects. A new ray
//! from its authenticated player selects and removes one actual marker.
use crate::create::GlueBox;
use mod_api::{
    ClipBlock, ClipFluid, EntityRef, Hand, Host, LevelRef, LivingRef, PlayerRef, ServerHost,
};
use rapier3d_f64::glamx::{DVec3};

const MAX_MARKER_DISTANCE: f64 = 32.0;
const EPS: f64 = 1e-6;

#[derive(Clone, Copy)]
pub(crate) struct Ray {
    eye: DVec3,
    direction: DVec3,
    feet: DVec3,
    reach: f64,
    unobstructed: f64,
}

fn holding_glue(h: &dyn Host, p: PlayerRef) -> bool {
    let living = LivingRef::new(p.entity());
    living
        .hand_item(h, Hand::Main)
        .is_some_and(|s| s.item().id(h) == crate::super_glue::ID)
}

pub(crate) fn ray(h: &dyn Host, p: PlayerRef) -> Option<(LevelRef, Ray)> {
    if p.may_build(h) != Some(true) || p.is_spectator(h) != Some(false) || !holding_glue(h, p) {
        return None;
    }
    let ent = p.entity();
    let level = ent.level(h)?;
    let eye = DVec3::from_array(ent.eye_position(h)?);
    let direction = DVec3::from_array(ent.view_vector(h)?).normalize_or_zero();
    let feet = DVec3::from_array(ent.position(h)?);
    let reach = LivingRef::new(ent).attribute_value(h, "minecraft:block_interaction_range")? + 1.0;
    if !reach.is_finite()
        || reach <= 0.0
        || !eye.is_finite()
        || !feet.is_finite()
        || direction == DVec3::ZERO
    {
        return None;
    }
    // Cap work even if another mod gives an excessive interaction range.
    let reach = reach.min(MAX_MARKER_DISTANCE + 32.0);
    let end = eye + direction * reach;
    let hit = level.clip(
        h,
        eye.to_array(),
        end.to_array(),
        ClipBlock::Outline,
        ClipFluid::None,
    )?;
    let unobstructed = if hit.miss {
        reach
    } else {
        (DVec3::from_array(hit.location) - eye)
            .dot(direction)
            .clamp(0.0, reach)
    };
    Some((
        level,
        Ray {
            eye,
            direction,
            feet,
            reach,
            unobstructed,
        },
    ))
}

fn center(b: GlueBox) -> DVec3 {
    (b.lo.as_dvec3() + b.hi.as_dvec3() + 1.0) * 0.5
}

fn valid_geometry(b: GlueBox) -> bool {
    b.lo.cmple(b.hi).all()
        && b.lo
            .to_array()
            .into_iter()
            .zip(b.hi.to_array())
            .all(|(lo, hi)| (0..32).contains(&(i64::from(hi) - i64::from(lo))))
}

fn entry(r: Ray, b: GlueBox) -> Option<f64> {
    if !valid_geometry(b) || r.feet.distance_squared(center(b)) > MAX_MARKER_DISTANCE.powi(2) {
        return None;
    }
    let min = b.lo.as_dvec3();
    let max = b.hi.as_dvec3() + 1.0;
    let mut enter: f64 = f64::NEG_INFINITY;
    let mut exit: f64 = f64::INFINITY;
    for axis in 0..3 {
        let dir = r.direction[axis];
        let start = r.eye[axis];
        if dir.abs() < EPS {
            if start < min[axis] || start > max[axis] {
                return None;
            }
            continue;
        }
        let t0 = (min[axis] - start) / dir;
        let t1 = (max[axis] - start) / dir;
        enter = enter.max(t0.min(t1));
        exit = exit.min(t0.max(t1));
    }
    // AABB.clip intersects the incoming faces, not an exit while looking
    // out from inside a volume. A wall in front is never a glue target.
    (enter > 0.0 && enter < r.reach && enter <= exit && enter <= r.unobstructed + EPS)
        .then_some(enter)
}

fn picked<T>(r: Ray, candidates: impl Iterator<Item = (GlueBox, T)>) -> Option<(GlueBox, T, f64)> {
    candidates
        .filter_map(|(b, payload)| Some((b, payload, entry(r, b)?)))
        .min_by(|a, b| {
            a.2.total_cmp(&b.2)
                .then_with(|| a.0.lo.to_array().cmp(&b.0.lo.to_array()))
                .then_with(|| a.0.hi.to_array().cmp(&b.0.hi.to_array()))
        })
}

pub(crate) fn highlight(r: Ray, geometry: impl Iterator<Item = GlueBox>) -> Option<GlueBox> {
    picked(r, geometry.map(|b| (b, ()))).map(|(b, _, _)| b)
}

fn marker_geometry(h: &dyn Host, l: LevelRef, e: EntityRef) -> Option<GlueBox> {
    if e.level(h) != Some(l) || !e.kind(h).is_some_and(|k| k.id(h) == "minecraft:marker") {
        return None;
    }
    let tags = e.tags(h)?;
    if !tags.iter().any(|t| t == "pbglue") {
        return None;
    }
    let mut shapes = tags.iter().filter(|t| t.starts_with("pbgbox_"));
    let b = GlueBox::from_tag(shapes.next()?)?;
    if shapes.next().is_some() || !valid_geometry(b) || b.honey {
        return None;
    }
    let at = DVec3::from_array(e.position(h)?);
    marker_position_matches(b, at).then_some(b)
}

fn marker_position_matches(b: GlueBox, at: DVec3) -> bool {
    let exact = center(b);
    // Previous builds printed integer-valued coordinates without a decimal.
    // Vec3 command arguments center those absolute X/Z values by +0.5.
    // Accept only the one exact legacy transform, never wider tolerance or a
    // partially centered position. Y was not subject to command centering.
    let legacy = DVec3::new(
        exact.x + if exact.x.fract() == 0.0 { 0.5 } else { 0.0 },
        exact.y,
        exact.z + if exact.z.fract() == 0.0 { 0.5 } else { 0.0 },
    );
    at.distance_squared(exact) <= EPS * EPS || at.distance_squared(legacy) <= EPS * EPS
}

pub(crate) fn remove(
    h: &mut dyn ServerHost,
    active: LevelRef,
    p: PlayerRef,
    expected: Option<GlueBox>,
    scene: Option<&crate::physics::Scene>,
) -> bool {
    let Some((l, mut ray)) = ray(&*h, p) else {
        return false;
    };
    if l != active || h.player(p.uuid()) != Some(p) || h.transaction_current().is_some() {
        return false;
    }
    if let Some(hit) = scene.and_then(|s| s.raycast(ray.eye, ray.direction, ray.unobstructed)) {
        ray.unobstructed = ray.unobstructed.min((hit.distance - 2.0 * EPS).max(0.0));
    }
    // A mismatched expectation is rejected cheaply; it never supplies the
    // candidate list or selects a marker after this gate.
    if expected.is_some_and(|b| entry(ray, b).is_none()) {
        return false;
    }
    let Some(markers) = l.all_entities(&*h) else {
        return false;
    };
    let Some((shape, marker, distance)) = picked(
        ray,
        markers
            .into_iter()
            .filter_map(|e| Some((marker_geometry(&*h, l, e)?, e))),
    ) else {
        return false;
    };
    // Packet geometry only rejects mismatches when the view moved. It is
    // never used as the position of a marker to remove.
    if expected.is_some_and(|b| b != shape)
        || crate::plot::in_area(shape.hi.x, shape.hi.z)
        || !l
            .world_border(&*h)
            .is_some_and(|[min_x, min_z, max_x, max_z]| {
                f64::from(shape.lo.x) >= min_x
                    && f64::from(shape.lo.z) >= min_z
                    && f64::from(shape.hi.x) + 1.0 <= max_x
                    && f64::from(shape.hi.z) + 1.0 <= max_z
            })
    {
        return false;
    }
    let point = ray.eye + distance * ray.direction;
    let hit = point.floor().as_ivec3().clamp(shape.lo, shape.hi);
    if !l.is_loaded(&*h, hit.to_array())
        || crate::railway::train::journal::guarded(l.dimension_id(), hit)
        || !marker.discard(h)
    {
        return false;
    }
    // Discarded exactly this native entity, not every marker carrying the
    // same geometry. A real duplicate remains represented by the next scan.
    crate::create::invalidate_glue(l.dimension_id());
    let _ = l.play_sound(
        h,
        "minecraft:block.honey_block.break",
        point.to_array(),
        mod_api::SoundSource::Blocks,
        1.0,
        1.0,
    );
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use rapier3d_f64::glamx::IVec3;

    fn box_at(x: i32) -> GlueBox {
        GlueBox::new(IVec3::new(x, 0, 0), IVec3::new(x, 1, 0))
    }

    fn camera(obstruction: f64) -> Ray {
        Ray {
            eye: DVec3::new(0.0, 0.5, 0.5),
            feet: DVec3::new(0.0, 0.0, 0.5),
            direction: DVec3::X,
            reach: 6.0,
            unobstructed: obstruction,
        }
    }

    #[test]
    fn removal_selection_is_nearest_real_geometry_not_marker_list_order() {
        assert_eq!(
            highlight(camera(6.0), [box_at(3), box_at(1), box_at(2)].into_iter()),
            Some(box_at(1))
        );
        assert_eq!(
            highlight(camera(0.95), [box_at(1), box_at(2)].into_iter()),
            None
        );
        assert_eq!(
            highlight(camera(1.0), [box_at(1)].into_iter()),
            Some(box_at(1))
        );
    }

    #[test]
    fn correct_or_legacy_center_only_for_real_glue_markers() {
        let b = GlueBox::new(IVec3::new(44, 56, 50), IVec3::new(44, 56, 51));
        assert!(marker_position_matches(b, DVec3::new(44.5, 56.5, 51.0)));
        assert!(marker_position_matches(b, DVec3::new(44.5, 56.5, 51.5)));
        assert!(!marker_position_matches(b, DVec3::new(44.5, 57.0, 51.5)));
        let both = GlueBox::new(IVec3::new(-2, 56, 50), IVec3::new(-1, 56, 51));
        assert!(marker_position_matches(both, DVec3::new(-0.5, 56.5, 51.5)));
        assert!(!marker_position_matches(both, DVec3::new(-1.0, 56.5, 51.5)));
    }

    #[test]
    fn removal_selection_does_not_hit_behind_inside_or_outside_reach() {
        assert_eq!(
            highlight(camera(6.0), [box_at(-2), box_at(0), box_at(6)].into_iter()),
            None
        );
        assert_eq!(highlight(camera(64.0), [box_at(33)].into_iter()), None);
    }
}
