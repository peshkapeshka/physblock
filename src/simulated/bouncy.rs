//! `EntityMixin` with the component `BOUNCINESS`: a dropped spring jumps back from whatever it falls on.

use mod_api::{EntityRef, PlayerRef, ServerHost};
use std::{collections::HashMap, sync::{LazyLock, Mutex}};

/// `ItemEntity`: what a tick takes from the speed before the fall, and what the air leaves of it.
const GRAVITY: f64 = 0.04;
const AIR: f64 = 0.98;
const FALL: f64 = 128.0;

/// The game counts `fallDistance` for the living only.
#[derive(Clone, Copy, Default)]
struct Fall {
    /// Height and upward speed before the tick.
    y: f64,
    up: f64,
    fallen: f64,
}

static FALLING: LazyLock<Mutex<HashMap<u32, Fall>>> = LazyLock::new(Default::default);

/// `BOUNCINESS` of an item.
fn bounciness(id: &str) -> f64 {
    if id == crate::spring::ID { 1.0 } else { 0.0 }
}

pub(super) fn clear() {
    FALLING.lock().unwrap_or_else(|e| e.into_inner()).clear();
}

fn springy(host: &dyn ServerHost, e: EntityRef) -> f64 {
    host.item_entity(e).and_then(|i| i.stack(host)).map_or(0.0, |s| bounciness(&s.item().id(host).to_string()))
}

pub(crate) fn before(host: &dyn ServerHost, e: EntityRef) {
    if springy(host, e) > 0.0 && let (Some(v), Some(at)) = (e.velocity(host), e.position(host)) {
        let mut all = FALLING.lock().unwrap_or_else(|e| e.into_inner());
        let f = all.entry(e.id()).or_default();
        (f.y, f.up) = (at[1], v[1]);
    }
}

/// The speed after a landing that took all of it; `None` if nothing was hit.
fn bounce(before: f64, after: f64, by: f64) -> Option<f64> {
    let hit = before - GRAVITY;
    (after.abs() < 1e-6 && hit < 0.0).then_some(-hit * by * AIR)
}

pub(crate) fn after(host: &mut dyn ServerHost, e: EntityRef) {
    let ground = e.on_ground(&*host) == Some(true);
    let y = e.position(&*host).map(|p| p[1]);
    let Some(Fall { up, fallen, .. }) = ({
        let mut all = FALLING.lock().unwrap_or_else(|e| e.into_inner());
        match all.get_mut(&e.id()) {
            Some(f) if !ground => {
                f.fallen += (f.y - y.unwrap_or(f.y)).max(0.0);
                return;
            }
            Some(_) => all.remove(&e.id()),
            None => None,
        }
    }) else {
        return;
    };
    let Some(v) = e.velocity(&*host) else { return };
    let Some(y) = bounce(up, v[1], springy(&*host, e)) else { return };
    let _ = e.set_velocity(host, [v[0], y, v[2]]);
    if fallen >= FALL && let Some(p) = host.item_entity(e).and_then(|i| i.owner(&*host)).and_then(|o| player(&*host, o)) {
        super::awards::award(host, p, "must_come_up");
    }
}

fn player(host: &dyn ServerHost, e: EntityRef) -> Option<PlayerRef> {
    host.players().server_players().into_iter().find(|p| p.entity().id() == e.id())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_landing_turns_the_fall_around() {
        assert!((bounce(-0.96, 0.0, 1.0).unwrap() - 0.98).abs() < 1e-9);
        // Still falling, or lying between two moves.
        assert!(bounce(-0.5, -0.529, 1.0).is_none() && bounce(-0.04, -0.08, 1.0).is_none());
        assert!(bounce(0.2, 0.0, 1.0).is_none());
    }
}
