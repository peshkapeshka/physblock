//! Create (MIT): TrackPaver.paveStraight/paveCurve/placeBlockIfFree, TrackPlacement.paveTracks.
use super::*;
pub(super) struct Pavement {
    pub blocks: Vec<(IVec3, String)>,
    pub cost: u32,
    pub item: String,
}
pub(super) fn plan(h: &dyn Host, l: LevelRef, p: PlayerRef, pl: &Plan) -> Option<Pavement> {
    let stack = LivingRef::new(p.entity()).hand_item(h, Hand::Off)?;
    let item = stack.item().id(h).to_string();
    if matches!(
        item.as_str(),
        "create:wooden_bracket" | "create:metal_bracket"
    ) {
        return None;
    }
    let id = h.block_state_default(h.item_block(stack.item())?)?;
    if h.block_states().has_block_entity(id)?
        || l.block_shape(
            h,
            id,
            // TrackPlacement.paveTracks samples its default collision shape
            // at PlacementInfo.pos1, not at the observing player's feet.
            pl.ends[0].pos.to_array(),
            mod_api::BlockShapeKind::Collision,
        )?
        .is_empty()
    {
        return None;
    }
    let mut base = h.block_state_string(id)?;
    let slab = matches!(prop(&base, "type"), Some("top" | "bottom" | "double"));
    let wall = h.block_in_tag(id.block(), "minecraft:walls") == Some(true)
        || block_of(&base) == "create:metal_girder";
    if slab {
        base = with_prop(&base, "type", "double");
    }
    let mut visited = HashSet::new();
    let mut blocks = vec![];
    let mut cost = 0;
    let mut offer = |q: IVec3, state: &str, n: u32| {
        if !visited.insert(q) {
            return;
        }
        let Some(s) = l.block_state(h, q.to_array()) else {
            return;
        };
        if s.block() == id.block() || h.block_states().replaceable(s) != Some(true) {
            return;
        }
        let wet = if prop(state, "waterlogged").is_some() {
            with_prop(
                state,
                "waterlogged",
                if l.fluid_state(h, q.to_array())
                    .is_some_and(|f| WATER.get() == Some(&f.fluid))
                {
                    "true"
                } else {
                    "false"
                },
            )
        } else {
            state.to_string()
        };
        blocks.push((q, wet));
        cost += n;
    };
    for i in 0..2 {
        let a = pl.ends[i];
        let dir = a.axis.as_dvec3();
        let side = dir.cross(DVec3::Y);
        let start = (a.pos - IVec3::Y).as_dvec3() + 0.5;
        let extent = pl.extent[i] + i32::from(pl.curved);
        let mut mat = base.clone();
        if item == "create:metal_girder" && a.axis.y == 0 && a.axis.length_squared() == 1 {
            let ax = if a.axis.x != 0 { "x" } else { "z" };
            for (k, v) in [
                ("top", "false"),
                ("bottom", "false"),
                ("axis", ax),
                (ax, "true"),
            ] {
                mat = with_prop(&mat, k, v);
            }
        }
        for j in 0..extent {
            let center = start + dir * j as f64;
            let mut cell = |pt: DVec3| offer(pt.floor().as_ivec3(), &mat, if slab { 2 } else { 1 });
            cell(center + side);
            cell(center - side);
            if wall {
                continue;
            }
            cell(center);
            for (go, ok) in [(1., j < extent - 1), (-1., j > 0)] {
                if ok {
                    for sign in [-1., 1.] {
                        cell(center + side.normalize() * sign * 0.45 + dir.normalize() * 0.45 * go);
                    }
                }
            }
        }
    }
    if let Some(c) = pl.curve()
        && !wall
    {
        let ts = c.segment_ts();
        let n = c.count();
        let mut columns = std::collections::BTreeMap::<(i32, i32), f64>::new();
        for t in ts.iter().take(n) {
            let t = t + 0.5 / n as f64;
            let (point, forward) = c.sample(t);
            let face = super::up(c, t);
            let side = face.cross(forward).normalize_or_zero();
            let below = point + DVec3::Y * (3. / 16.) - face * 1.125;
            for offset in [-0.97, 0., 0.97] {
                let w = below + side * offset;
                let q = w.floor().as_ivec3();
                let y = columns.entry((q.x, q.z)).or_insert(w.y);
                *y = y.min(w.y);
            }
        }
        for ((x, z), y) in columns {
            let f = y.floor();
            let half = slab && y - f >= 0.5;
            let q = IVec3::new(x, f as i32 + i32::from(half), z);
            if half {
                offer(q, &with_prop(&base, "type", "bottom"), 1);
                offer(q - IVec3::Y, &with_prop(&base, "type", "top"), 1);
            } else {
                offer(q, &base, 2);
            }
        }
    }
    // Both the preview and the authoritative commit use this quote. Existing
    // connections retain their original material, even with a different offhand.
    if item == "create:metal_girder" && let Some(curve) = pl.curve()
        && !graph::curve_exists(h,l,curve) {
        cost += curve.beam_count();
    }
    Some(Pavement { blocks, cost, item })
}
