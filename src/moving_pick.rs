//! Middle-click of a moving block. Body-local outline ray as in Create 6.0.10
//! ContraptionHandlerClient::rayTraceContraption (MIT). No item IDs or inventory
//! contents from the sender: the real server-side plot and vanilla pick own them.
use crate::client;
use mod_api::{BlockState, ClientHost, EntityRef, LevelRef, LivingRef, PlayerRef};
use rapier3d_f64::glamx::{DVec3, IVec3};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

/// Called once, from the actual vanilla Pick Block action tick (not from a
/// device-specific event). A world/vanilla-entity hit stays on the native route.
pub fn press(h: &mut dyn ClientHost, ctrl: bool) -> bool {
    if !h.playing() {
        return false;
    }
    let Some(p) = h.local_player() else {
        return false;
    };
    if p.is_spectator(h) != Some(false) || h.camera_entity() != Some(p.entity()) {
        return false;
    }
    let living = LivingRef::new(p.entity());
    if living.used_item_hand(h).is_some() {
        return false;
    }
    let reach = living
        .attribute_value(h, "minecraft:block_interaction_range")
        .unwrap_or_else(|| {
            if p.is_creative(h) == Some(true) {
                5.0
            } else {
                4.5
            }
        });
    if !reach.is_finite() || reach <= 0.0 {
        return false;
    }
    let Some(hit) = crate::update_aim_at(h, reach) else {
        return false;
    };
    let k = if ctrl {
        client::ACTION_PICK_DATA
    } else {
        client::ACTION_PICK
    };
    crate::send_action(h, k, &hit);
    true
}

#[derive(Copy, Clone, Debug)]
pub struct Intent {
    pub level: LevelRef,
    pub body: u64,
    pub cell: [i32; 3],
    pub data: bool,
}
type Key = (u128, EntityRef);
type Pending = HashMap<Key, (Instant, Intent)>;
static PENDING: LazyLock<Mutex<Pending>> = LazyLock::new(|| Mutex::new(HashMap::new()));
const TTL: Duration = Duration::from_secs(1);
fn pending() -> std::sync::MutexGuard<'static, Pending> {
    PENDING.lock().unwrap_or_else(|e| e.into_inner())
}
pub(super) fn queue(p: PlayerRef, level: LevelRef, m: &client::ActionMsg) {
    let key = (p.uuid(), p.entity());
    let now = Instant::now();
    let mut q = pending();
    q.retain(|_, (t, _)| now.duration_since(*t) <= TTL);
    if q.len() < 256 || q.contains_key(&key) {
        q.insert(
            key,
            (
                now,
                Intent {
                    level,
                    body: m.body as u64,
                    cell: [m.x, m.y, m.z],
                    data: m.kind == client::ACTION_PICK_DATA,
                },
            ),
        );
    }
}
pub fn take(uuid: u128, entity: EntityRef) -> Option<Intent> {
    let (stamp, intent) = pending().remove(&(uuid, entity))?;
    (stamp.elapsed() <= TTL).then_some(intent)
}
pub(super) fn clear() {
    pending().clear()
}

#[derive(Debug, Clone, Copy)]
pub struct CellRay {
    pub body: u64,
    pub cell: [i32; 3],
    pub plot: Option<[i32; 3]>,
    pub state: BlockState,
    /// Position/direction in the body's LOCAL grid; the native clip is evaluated
    /// at the backing block after translating both block and ray by the plot base.
    pub start: [f64; 3],
    pub dir: [f64; 3],
}
pub struct Pick {
    pub plot: [i32; 3],
    pub state: BlockState,
    pub physical: [i32; 3],
}
fn candidate(c: IVec3, start: DVec3, end: DVec3) -> bool {
    // Includes outlines slightly beyond their cell. Cheap broad phase only;
    // the actual hit comes from the same engine VoxelShape clip as world picks.
    let c = c.as_dvec3();
    c.cmpge(start.min(end) - DVec3::splat(2.)).all() && c.cmple(start.max(end) + DVec3::ONE).all()
}
fn choose<T>(rows: impl IntoIterator<Item = (f64, T, bool)>, limit: f64) -> Option<T> {
    let mut best = None;
    let mut nearest = limit;
    let mut ambiguous = false;
    for (t, data, matches) in rows {
        if !t.is_finite() || t < 0. || t > limit {
            continue;
        }
        if t < nearest - 1e-7 || best.is_none() && !ambiguous && t <= nearest {
            nearest = t;
            best = Some((data, matches));
            ambiguous = false;
        } else if (t - nearest).abs() <= 1e-7 {
            ambiguous = true;
        }
    }
    if ambiguous {
        None
    } else {
        best.and_then(|(d, m)| m.then_some(d))
    }
}
/// Caller is the authenticated guest, giving its eyes, view, reach and the nearer
/// real-world obstruction (if any). No client timing, hit position or face here.
pub fn resolve(
    dim: &str,
    intent: Intent,
    eye: [f64; 3],
    dir: [f64; 3],
    reach: f64,
    wall: Option<f64>,
    mut clip: impl FnMut(CellRay, f64) -> Option<f64>,
) -> Option<Pick> {
    let eye = DVec3::from_array(eye);
    let dir = DVec3::from_array(dir).try_normalize()?;
    if !eye.is_finite()
        || !reach.is_finite()
        || reach <= 0.0
        || wall.is_some_and(|t| !t.is_finite() || t < 0.)
    {
        return None;
    }
    let limit = wall.map_or(reach, |t| reach.min(t - 1e-6));
    if limit <= 0. {
        return None;
    }
    let candidates = {
        let st = crate::state();
        let w = st.worlds.get(dim)?;
        let mut out = Vec::new();
        for (&id, sub) in &w.subs {
            let Some(pose) = w.scene.pose(id) else {
                continue;
            };
            let Some(body) = w.scene.body(id) else {
                continue;
            };
            let start = pose.to_local(eye);
            let local_dir = pose.rotation.inverse() * dir;
            let end = start + local_dir * limit;
            if let Some((rev, shape)) = &sub.shape
                && *rev == sub.rev
            {
                // Most bodies are completely outside this short ray. Cached grid
                // bounds contain noncolliding cells too, unlike Rapier colliders.
                let lo = shape.lo.as_dvec3() - DVec3::ONE;
                let hi = shape.hi.as_dvec3() + DVec3::splat(2.);
                if end.max(start).cmplt(lo).any() || start.min(end).cmpgt(hi).any() {
                    continue;
                }
            }
            for v in &sub.visuals {
                if !candidate(v.local, start, end) || !body.specs.contains_key(&v.local) || sub.clip.is_some_and(|c| c.hidden(v.local)) {
                    continue;
                }
                let plot = sub
                    .plot
                    .filter(|_| sub.plot_ready)
                    .and_then(|b| b.checked_add(v.local))
                    .map(|p| p.to_array());
                out.push(CellRay {
                    body: id,
                    cell: v.local.to_array(),
                    plot,
                    state: v.state,
                    start: start.to_array(),
                    dir: local_dir.to_array(),
                });
            }
        }
        out
    }; // Never hold the physics lock across any call into the game.
    let (ray, t) = choose(
        candidates.into_iter().filter_map(|c| {
            let t = clip(c, limit)?;
            Some((
                t,
                (c, t),
                c.body == intent.body && c.cell == intent.cell && c.plot.is_some(),
            ))
        }),
        limit,
    )?;
    Some(Pick {
        plot: ray.plot?,
        state: ray.state,
        physical: (eye + dir * (t + 1e-6)).floor().as_ivec3().to_array(),
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn selection_uses_nearest_shape_not_claim_order() {
        assert_eq!(choose([(2., 2, true), (1., 1, false)], 5.), None);
        assert_eq!(choose([(1., 1, true), (2., 2, false)], 5.), Some(1));
        assert_eq!(choose([(2., 1, true), (2., 2, false)], 5.), None);
        assert_eq!(choose([(2., 1, true)], 1.), None);
        assert_eq!(choose([(f64::NAN, 1, true)], 5.), None);
    }
    #[test]
    fn local_probe_can_find_a_rotated_thin_step() {
        use rapier3d_f64::glamx::DQuat;
        let p = crate::physics::BodyPose {
            origin: DVec3::new(84., 70., -32.),
            rotation: DQuat::from_rotation_y(0.87),
            com_local: DVec3::ZERO,
        };
        let at = IVec3::new(-3, 4, 1);
        let o = p.to_world(at.as_dvec3() + DVec3::new(0.5, 0.35, -2.0));
        let d = p.rotation * DVec3::Z;
        let l = p.to_local(o);
        let r = p.rotation.inverse() * d;
        assert!(candidate(at, l, l + 4. * r));
        assert!(!candidate(at + IVec3::Y * 5, l, l + 4. * r));
        let outline = HashMap::from([(at, vec![[0., 0., 0.5, 1., 0.5, 0.75]])]);
        let hit = crate::client::outline_raycast(&outline, &p, o, d, 4.).unwrap();
        assert_eq!(hit.1, at);
        assert!((hit.0 - 2.5).abs() < 1e-7);
        assert!(crate::client::outline_raycast(&outline, &p, o + DVec3::Y, d, 4.).is_none());
    }
}
