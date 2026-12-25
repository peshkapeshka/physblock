//! Real arm placement custody and the provable same-held-instance subset of
//! ArmInteractionPointHandler.tick. No new network messages or inventory writes.
//! Stored hand-over is scoped to exactly one owner, level and position.
use super::*;
const PLACED: &str = "PbArmPlacedPoints";

// A regular placement notification is issued *after* stack BE data, only for an
// actual committed placement. Store custody on that BE before taking the
// owner's volatile points; do not attach it to the next arm which happens to tick.
pub(super) fn reserve_placement(
    h: &mut dyn ServerHost,
    owner: PlayerRef,
    dim: &str,
    pos: IVec3,
    write: impl FnOnce(&mut dyn ServerHost, Compound) -> bool,
) -> bool {
    let original = {
        let selections = SELECTIONS.lock().unwrap_or_else(|e| e.into_inner());
        selections
            .as_ref()
            .and_then(|m| m.get(&owner.uuid()))
            .filter(|(d, pts)| d == dim && !pts.is_empty())
            .map(|(_, pts)| pts.clone())
    };
    let mut payload = Compound::new();
    crate::advancements::set_owner(&mut payload, owner);
    let mut summary = None;
    if let Some(all) = &original {
        let (near, far): (Vec<_>, Vec<_>) = all
            .iter()
            .copied()
            .partition(|pt| (pt.pos.as_dvec3() - pos.as_dvec3()).length_squared() < range() * range());
        let mut pending = Compound::new();
        crate::advancements::set_owner(&mut pending, owner);
        pending.insert("Dim".into(), Tag::String(dim.into()));
        for (k, v) in ["X", "Y", "Z"].into_iter().zip(pos.to_array()) {
            pending.insert(k.into(), Tag::Int(v));
        }
        pending.insert("Points".into(), points_tag(&near, pos));
        payload.insert(PLACED.into(), Tag::Compound(pending));
        summary = Some((
            near.iter().filter(|pt| pt.take).count(),
            near.iter().filter(|pt| !pt.take).count(),
            far.len(),
        ));
    }
    if !write(h, payload) {
        return false;
    }
    let Some(all) = original else { return true };
    {
        let mut m = SELECTIONS.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(map) = m.as_mut()
            && map
                .get(&owner.uuid())
                .is_some_and(|(d, pts)| d == dim && pts == &all)
        {
            map.remove(&owner.uuid());
        }
    }
    if let Some((ins, outs, far)) = summary {
        let (key, args, color) = if far == 0 {
            (
                "create.mechanical_arm.summary",
                vec![
                    mod_api::Text::literal(ins.to_string()),
                    mod_api::Text::literal(outs.to_string()),
                ],
                "white",
            )
        } else {
            (
                "create.mechanical_arm.points_outside_range",
                vec![mod_api::Text::literal(far.to_string())],
                "red",
            )
        };
        let mut style = mod_api::text::TextStyle::default();
        style.color = Some(color.into());
        let _ = owner.action_bar(h, mod_api::Text::translate(key, args).with_style(style));
    }
    true
}
fn handoff_points(be: &Compound, data: &Compound, dim: &str, pos: IVec3) -> Option<Vec<Point>> {
    if crate::advancements::owner_uuid(be)? != crate::advancements::owner_uuid(data)?
        || !matches!(data.get(&"Dim".into()),Some(Tag::String(d)) if d==&dim.into())
    {
        return None;
    }
    for (k, v) in ["X", "Y", "Z"].into_iter().zip(pos.to_array()) {
        if data.get(&k.into()) != Some(&Tag::Int(v)) {
            return None;
        }
    }
    let Tag::List(pts) = data.get(&"Points".into())? else {
        return None;
    };
    let mut out = Vec::with_capacity(pts.len());
    for row in pts {
        let field = |k: &str| match row.get(k) {
            Some(Tag::Int(v)) => Some(*v),
            _ => None,
        };
        let off = IVec3::new(field("X")?, field("Y")?, field("Z")?);
        if off.as_dvec3().length_squared() >= range() * range() {
            return None;
        }
        let [x, y, z] = pos.to_array();
        let at = IVec3::new(
            x.checked_add(off.x)?,
            y.checked_add(off.y)?,
            z.checked_add(off.z)?,
        );
        out.push(Point {
            pos: at,
            take: match field("Take")? {
                0 => false,
                1 => true,
                _ => return None,
            },
        });
    }
    Some(out)
}
pub(super) fn take_staged(be: &mut Compound, dim: &str, pos: IVec3) -> (bool, Option<Vec<Point>>) {
    let staged = be.remove(&PLACED.into());
    let removed = staged.is_some();
    (
        removed,
        staged.and_then(|tag| {
            if let Tag::Compound(data) = tag {
                handoff_points(be, &data, dim, pos)
            } else {
                None
            }
        }),
    )
}
#[cfg(test)]
pub(super) fn pending_points(
    host: &mut dyn ServerHost,
    dim: &str,
    pos: IVec3,
    owner: u128,
) -> Option<Vec<Point>> {
    let pl = host.player(owner)?;
    let mut result = None;
    reserve_placement(host, pl, dim, pos, |_, payload| {
        if let Some(Tag::Compound(data)) = payload.get(&PLACED.into()) {
            result = handoff_points(&payload, data, dim, pos);
        }
        true
    });
    result
}

/// A real non-arm hand makes the Java currentItem null; on return the old
/// unplaced points can no longer be used. No stack identity guessing. Unknown
/// hand/slot snapshots are never treated as proof of switching.
fn server_known_non_arm(h: &dyn Host, p: PlayerRef) -> bool {
    if let Some(s) = LivingRef::new(p.entity()).hand_item(h, mod_api::Hand::Main) {
        let id = s.item().id(h);
        return !id.is_empty() && id != ARM;
    }
    // An empty living hand can also mean the host cannot read it. Require the
    // player's actual selected slot and complete inventory to confirm empty.
    let Some(i) = p.selected_slot(h).filter(|i| *i < 9) else {
        return false;
    };
    p.inventory_slots(h)
        .is_some_and(|all| !all.iter().any(|(slot, _)| *slot == i as u32))
}
pub(crate) fn client_tick_selection(h: &dyn ClientHost) {
    if CLIENT_POINTS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .is_empty()
    {
        return;
    }
    // player_inventory_slots is server-only in 7ec3f5b. The public window
    // getter represents an empty hand and unavailable session both as None.
    // The stock cooldown getter uses the identical native_local_player_present
    // gate; it returns 0 for empty, None without a current window/player.
    if h.local_player().is_none() {
        return;
    }
    let main = mod_api::Hand::Main;
    let lost = match h.local_held_stack(main) {
        Some(s) => {
            let id = s.item().id(h);
            !id.is_empty() && id != ARM
        }
        None => h.local_held_cooldown_percent(main) == Some(0.0),
    };
    if lost {
        clear_client_selection();
    }
}
pub(crate) fn server_tick_selection(h: &dyn Host, p: PlayerRef) {
    if !SELECTIONS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .is_some_and(|s| s.contains_key(&p.uuid()))
    {
        return;
    }
    if server_known_non_arm(h, p) {
        leave_player(p.uuid());
    }
}

#[cfg(test)]
#[path = "lifetime_cases.rs"]
mod tests;
