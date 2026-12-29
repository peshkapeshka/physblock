//! Mounted wagon edits extend Create with a physblock-only mechanic. The train's
//! manifest owns each cell; safety-critical train parts are not editable.
use super::*;
use crate::moving_pick::{Intent, Pick};
use std::collections::VecDeque;
use std::time::{Duration, Instant};

#[derive(Clone, Copy)]
pub struct Request {
    player: PlayerRef,
    intent: Intent,
    train: u128,
    held: bool,
    ticket: Option<i64>,
    view: Option<(f32, f32)>,
    queued_at: Instant,
}
impl Request {
    pub fn view(&self) -> Option<(f32,f32)> { self.view }
    pub fn intent(&self) -> Intent {
        self.intent
    }
    pub fn expired(&self) -> bool {
        self.queued_at.elapsed() >= Duration::from_secs(1)
    }
}
type QueueKey = (u128, mod_api::EntityRef);
type Inbox = HashMap<QueueKey, VecDeque<Request>>;
const MAX_PLAYERS: usize = 256;
// Capacity is intentionally larger than the work budget. A network batch of
// authentic clicks may arrive in a single frame; drain bounded work per player
// per tick rather than denying every cell after the fourth. Lifetime and live
// native permission/occlusion checks are unchanged.
const CREATIVE_BURST: usize = 32;
pub const EDITS_PER_TICK: usize = 4;

fn sender_key(p: PlayerRef) -> QueueKey {
    (p.uuid(), p.entity())
}

fn same_cell(a: Request, b: Request) -> bool {
    a.train == b.train && a.intent.level == b.intent.level
        && a.intent.body == b.intent.body && a.intent.cell == b.intent.cell
}
static QUEUE: std::sync::LazyLock<Mutex<Inbox>> = std::sync::LazyLock::new(Default::default);
pub(crate) fn always_protected(block: &str) -> bool {
    matches!(
        block,
        "create:small_bogey" | "create:large_bogey" | crate::railway::train::controls::ID
    )
}

/// Train clicks that can edit a real backing plot need the authenticated
/// player's permissions, never the fake actor's. Missing authorization
/// is distinguishable from the known Survival/Creative allowed case.
pub(crate) fn may_edit(host: &dyn Host, p: PlayerRef) -> bool {
    permits_edit(p.is_spectator(host), p.may_build(host))
}

fn permits_edit(spectator: Option<bool>, may_build: Option<bool>) -> bool {
    matches!((spectator, may_build), (Some(false), Some(true)))
}

pub(crate) fn clear() {
    QUEUE.lock().unwrap().clear()
}
pub(crate) static REPLY: OnceLock<ToClient<client::TrainBreakReply>> = OnceLock::new();

fn reply(host: &mut dyn ServerHost, player: PlayerRef, body: u64, cell: [i32; 3], ticket: Option<i64>, accepted: bool) {
    let (Some(token), Some(ticket)) = (REPLY.get(), ticket) else { return };
    let [x, y, z] = cell;
    let _ = token.send(host, player, &client::TrainBreakReply { body: body as i64, x, y, z, ticket, accepted });
}

pub(crate) fn edited_cell(m:&client::ActionMsg) -> Option<IVec3> {
    let at = IVec3::new(m.x,m.y,m.z);
    if m.kind == client::ACTION_USE {
        let d = IVec3::new(m.nx,m.ny,m.nz);
        let valid = [IVec3::X, -IVec3::X, IVec3::Y, -IVec3::Y, IVec3::Z, -IVec3::Z].contains(&d);
        if !valid { return None; }
        at.checked_add(d)
    } else { Some(at) }
}

pub(crate) fn reply_for_action(host: &mut dyn ServerHost, player: PlayerRef, m: &client::ActionMsg, accepted: bool) {
    if let Some(at) = edited_cell(m) {
        reply(host, player, m.body as u64, at.to_array(), m.train_break, accepted);
    }
}

pub fn finish(host: &mut dyn ServerHost, r: Request, accepted: bool) {
    reply(host, r.player, r.intent.body, r.intent.cell, r.ticket, accepted);
}

pub fn trace_result(r:Request, geometry:bool, accepted:bool) {
    if state().settings.debug && (!r.held || r.ticket.is_some()) {
        eprintln!("physblock rail edit: cell={:?} held={} ticket={:?} view={:?} re_ray={} accepted={}",r.intent.cell,r.held,r.ticket,r.view,geometry,accepted);
    }
}

fn queue_request(q: &mut Inbox, r: Request, now: Instant) -> (bool, Vec<Request>) {
    let mut denied = Vec::new();
    q.retain(|_, pending| {
        pending.retain(|prior| {
            let live = now.saturating_duration_since(prior.queued_at) < Duration::from_secs(1);
            if !live && prior.ticket.is_some() { denied.push(*prior); }
            live
        });
        !pending.is_empty()
    });
    let key = sender_key(r.player);
    if q.len() >= MAX_PLAYERS && !q.contains_key(&key) {
        return (false, denied);
    }
    let pending = q.entry(key).or_default();
    if let Some(ticket) = r.ticket {
        // One entry per cell and nonce. Repeated held/click messages cannot
        // yield another native destruction or a second item/durability change.
        if let Some(prior) = pending.iter().find(|p| p.ticket == Some(ticket) || p.ticket.is_some() && same_cell(**p, r)) {
            return (prior.ticket == Some(ticket) && same_cell(*prior, r), denied);
        }
        if pending.front().is_some_and(|p| p.ticket.is_none()) {
            pending.clear();
        }
        if pending.len() >= CREATIVE_BURST {
            return (false, denied);
        }
    } else if pending.front().is_none_or(|p| p.ticket.is_none()) {
        // Keep the original single most recent untagged/Survival request.
        pending.clear();
    } else {
        // The normal held tick must not overwrite tagged Creative clicks.
        return (true, denied);
    }
    pending.push_back(r);
    (true, denied)
}

pub(crate) fn queue(host: &mut dyn ServerHost, player: PlayerRef, level: LevelRef, train: u128, m: &client::ActionMsg) -> bool {
    // The wire ticket is an ACK ID, not authority to use the Creative lane.
    if m.train_break.is_some() && player.is_creative(host) != Some(true) {
        return false;
    }
    let now = Instant::now();
    let r = Request {
        player,
        intent: Intent { level, body: m.body as u64, cell: [m.x, m.y, m.z], data: false },
        train,
        held: m.kind == client::ACTION_MINE_HELD,
        ticket: m.train_break,
        view: m.train_break.and_then(|_| player.entity().view_vector(host)).map(v3).and_then(|v|v.try_normalize()).map(plotsrv::look_angles),
        queued_at: now,
    };
    let (queued, denied) = queue_request(&mut QUEUE.lock().unwrap(), r, now);
    for expired in denied {
        finish(host, expired, false);
    }
    queued
}

fn pop(q: &mut Inbox, key: QueueKey) -> Option<Request> {
    let pending = q.get_mut(&key)?;
    let r = pending.pop_front();
    if pending.is_empty() {
        q.remove(&key);
    }
    r
}

pub fn take(uuid: u128, entity: mod_api::EntityRef) -> Option<Request> {
    pop(&mut QUEUE.lock().unwrap(), (uuid, entity))
}

/// Called from the native sender's server tick AFTER an actual re-ray of the
/// authenticated guest (including other bodies, world, entities, border and
/// spawn protection). No geometry or tool supplied in a network packet is trusted.
pub fn confirmed(host: &mut dyn ServerHost, r: Request, pick: Pick) -> bool {
    let p = r.player;
    let l = r.intent.level;
    if p.level(host) != Some(l) || !may_edit(host, p)
        || r.ticket.is_some() && p.is_creative(host) != Some(true)
    {
        return false;
    }
    let Some(dim) = dim_of(host, Some(p)) else {
        return false;
    };
    let i = r.intent.body;
    let c = IVec3::from_array(r.intent.cell);
    let bp = IVec3::from_array(pick.plot);
    let (center, pose, base) = {
        let mut st = state();
        let Some(w) = st.worlds.get(&dim) else { return false };
        let (Some(s), Some(pose)) = (w.subs.get(&i), w.scene.pose(i)) else {
            return false;
        };
        let Some(base) = s.plot.filter(|_| s.plot_ready && s.train == Some(r.train)) else {
            return false;
        };
        if base.checked_add(c) != Some(bp)
            || !railway::train::cells::can_remove_editable(&dim, r.train, i, base, c)
            || !s
                .visuals
                .iter()
                .any(|v| v.local == c && v.state == pick.state && v.uid == 0 && v.display.is_none())
            || l.block_state(host, pick.plot) != Some(pick.state)
            || always_protected(&block_id(host,pick.state))
            // Native destruction of a waterlogged cell may leave a fluid, not air;
            // never remove/drop it and leave an ambiguous carriage manifest.
            || l.fluid_state(host,pick.plot).is_none_or(|f| !f.is_empty())
        {
            return false;
        }
        let Some(dir) = p.entity().view_vector(host).map(v3) else {
            return false;
        };
        let face = local_face(pose.rotation, -dir.round().as_ivec3());
        let at = pose.to_world(c.as_dvec3() + 0.5);
        // Survival's local window already swings once it holds attack. Still
        // start the server swing so every other player can see it.
        let send_swing_to_self = r.held && p.is_creative(host) != Some(false);
        if plotsrv::mine(host, &mut st, p, &dim, i, c, face, at, send_swing_to_self).is_none() {
            return false;
        }
        (at, pose, base)
    };
    // Native player break: cancellation, held tool/adventure/creative rules,
    // durability, XP, loot including block entities. Do NOT also give a block.
    // No body lock across the destroy: other mods may run player-break hooks.
    let around = |host: &dyn ServerHost| {
        let c = bp.as_dvec3();
        l.entities_in(host, (c - 1.).to_array(), (c + 2.).to_array())
    };
    let before = around(host).map(|v| v.into_iter().collect::<HashSet<_>>());
    let crumbs = plotsrv::crumbs_of(host, l, Some(pick.plot), pick.state);
    if !p.destroy_block(host, pick.plot, false) {
        return false;
    }
    // Transfer native results rather than rerolling or synthesizing the block.
    // XP (unlike items) is not handled by pull_items. Do not touch old entities.
    for e in around(host).into_iter().flatten() {
        if before.as_ref().is_none_or(|v| v.contains(&e))
            || !(host.item_entity(e).is_some()
                || e.kind(host)
                    .is_some_and(|k| k.id(host) == "minecraft:experience_orb"))
        {
            continue;
        }
        let Some(at) = e.position(host) else { continue };
        let moved = pose.to_world(v3(at) - base.as_dvec3());
        let v = e.velocity(host).map(v3);
        if e.teleport_to(host, moved.to_array(), None)
            && let Some(v) = v
        {
            let _ = e.set_velocity(host, (pose.rotation * v).to_array());
        }
    }
    let mut st = state();
    if st
        .worlds
        .get(&dim)
        .and_then(|w| w.subs.get(&i))
        .is_none_or(|s| s.train != Some(r.train))
    {
        return false;
    }
    if st.break_on_body(host, &dim, i, c).is_some() {
        plotsrv::broken_effects(host, &dim, l, pick.state, crumbs, center, None);
    }
    // A synchronous plot callback may already have removed it. Only report
    // success once the authoritative in-memory shape no longer has the cell.
    st.worlds.get(&dim).and_then(|w| w.scene.body(i))
        .is_some_and(|b| !b.specs.contains_key(&c))
}

/// Backing block must really be air (including plot-change callbacks). Never
/// split a train into ordinary physics bodies, even after breaking glued cells.
pub(super) fn remove_empty(
    host: &mut dyn ServerHost,
    dim: &str,
    w: &mut LevelWorld,
    i: u64,
    c: IVec3,
) -> Option<(BlockState, DVec3)> {
    let l = level_of(host, dim)?;
    reconcile(host, dim, w, i, c, |h, pos, old| {
        !always_protected(&block_id(h, old))
            && l.block_state(h, pos.to_array())
                .is_some_and(|s| is_air(&block_id(h, s)))
    })
}

pub(super) fn reconcile(
    host: &mut dyn ServerHost,
    dim: &str,
    w: &mut LevelWorld,
    i: u64,
    c: IVec3,
    may_reconcile: impl FnOnce(&dyn ServerHost, IVec3, BlockState) -> bool,
) -> Option<(BlockState, DVec3)> {
    let s = w.subs.get(&i)?;
    let train = s.train?;
    let base = s.plot.filter(|_| s.plot_ready)?;
    let pose = w.scene.pose(i)?;
    let body = w.scene.body(i)?;
    let idx = s.visuals.iter().position(|v| v.local == c)?;
    if s.visuals[idx].uid != 0
        || s.visuals[idx].display.is_some()
        || !body.specs.contains_key(&c)
        || body.specs.len() < 2
        || !may_reconcile(host, base.checked_add(c)?, s.visuals[idx].state)
    {
        return None;
    }
    let specs = body
        .specs
        .iter()
        .filter(|(p, _)| **p != c)
        .map(|(_, s)| s.clone())
        .collect::<Vec<_>>();
    if !railway::train::cells::forget_editable(host, dim, train, i, base, c) {
        return None;
    }
    // Body and sub remain ours under the same physics lock; even disconnected
    // decor stays part of this carriage. No item is emitted during reconciliation.
    w.scene.set_blocks(i, &specs);
    let s = w.subs.get_mut(&i)?;
    let gone = s.visuals.remove(idx);
    s.last_pose = None;
    s.rev = next_rev();
    Some((gone.state, pose.to_world(c.as_dvec3() + 0.5)))
}

#[cfg(test)]
mod edit_authority_tests {
    use super::*;

    #[test]
    fn rapid_train_intents_are_bounded_fifo_and_untagged_mining_stays_latest_only() {
        use mod_api::testing::FakeHost;
        use mod_api::prelude::PlayersHost;
        let mut h = FakeHost::new();
        let level = h.level.level();
        h.players.join(91, 16, level);
        h.players.join(92, 17, level);
        let p = h.player(91).unwrap();
        let peer = h.player(92).unwrap();
        let key = sender_key(p);
        let now = Instant::now();
        let request = |player, cell, ticket: Option<i64>, queued_at| Request {
            player, intent: Intent { level, body: 12, cell: [cell, 0, 0], data: false },
            train: 123, held: ticket.is_none(), ticket, view:None, queued_at,
        };
        let mut q = Inbox::new();
        assert!(queue_request(&mut q, request(p, 0, Some(10), now), now).0);
        assert!(queue_request(&mut q, request(p, 0, None, now), now).0);
        assert!(queue_request(&mut q, request(p, 0, Some(10), now), now).0);
        assert!(!queue_request(&mut q, request(p, 0, Some(11), now), now).0);
        assert!(!queue_request(&mut q, request(p, 1, Some(10), now), now).0);
        assert!(queue_request(&mut q, request(p, 1, Some(11), now), now).0);
        assert!(queue_request(&mut q, request(p, 2, Some(12), now), now).0);
        assert!(queue_request(&mut q, request(p, 3, Some(13), now), now).0);
        for i in 4..CREATIVE_BURST as i32 {
            assert!(queue_request(&mut q, request(p, i, Some(10+i as i64), now), now).0);
        }
        assert!(!queue_request(&mut q, request(p, 32, Some(42), now), now).0);
        assert_eq!(q[&key].len(), CREATIVE_BURST);
        assert_eq!(pop(&mut q, key).unwrap().intent.cell, [0, 0, 0]);
        assert_eq!(pop(&mut q, key).unwrap().intent.cell, [1, 0, 0]);
        assert!(queue_request(&mut q, request(peer, 8, None, now), now).0);
        assert!(queue_request(&mut q, request(peer, 9, None, now), now).0);
        assert_eq!(pop(&mut q, sender_key(peer)).unwrap().intent.cell, [9, 0, 0]);
        assert!(pop(&mut q, sender_key(peer)).is_none());
        let later = now + Duration::from_secs(1);
        let (queued, denied) = queue_request(&mut q, request(p, 5, Some(15), later), later);
        assert!(queued);
        assert_eq!(denied.iter().map(|r| r.ticket).collect::<Vec<_>>(), (12..42).map(Some).collect::<Vec<_>>());
        assert_eq!(pop(&mut q, key).unwrap().ticket, Some(15));
        assert!(q.is_empty());
    }

    #[test]
    fn buffered_targets_require_a_fresh_ray_after_the_normal_delay_and_cannot_repeat() {
        use mod_api::{BlockStateRecord, testing::FakeHost, prelude::PlayersHost};
        {
            mod_api::__private::part_tests::game_thread();
            let _phase = mod_api::__private::PhaseOwner::scope(mod_api::__private::ModPhase::World);
            const DIM: &str = "physblock:qa_buffered_train_ray";
            let mut h = FakeHost::new();
            let level = h.level.level();
            h.players.join(501, 35, level);
            let player = h.player(501).unwrap();
            let state_id: BlockState = BlockStateRecord::new(mod_api::__private::parts_installation::block_key(703), 0).into();
            let mut w = LevelWorld::new();
            let specs = (0..2).map(|x| BlockSpec {
                local: IVec3::new(x, 0, 0), boxes: vec![[0., 0., 0., 1., 1., 1.]], material: material_for("minecraft:stone"),
            }).collect::<Vec<_>>();
            let id = w.scene.add_body(&specs, DVec3::ZERO, DQuat::IDENTITY, DVec3::ZERO, DVec3::ZERO).unwrap();
            let mut mounted = SubLevel::new(specs.iter().map(|s| Visual {
                local: s.local, state: state_id, uid: 0, display: None, slide: None, light: None,
            }).collect(), DVec3::ZERO);
            let plot = IVec3::new(256, 64, -256);
            mounted.plot = Some(plot);
            mounted.plot_ready = true;
            mounted.train = Some(123);
            w.subs.insert(id, mounted);
            state().worlds.insert(DIM.to_owned(), w);
            let now = Instant::now();
            let intent = |x| Intent { level, body: id, cell: [x, 0, 0], data: false };
            let make = |x| Request { player, intent: intent(x), train: 123, held: false, view:None, ticket: Some(i64::from(x) + 108), queued_at: now };
            let mut q = Inbox::new();
            for x in 0..2 {
                assert!(queue_request(&mut q, make(x), now).0);
            }
            let ray = |m, reach, wall| crate::moving_pick::resolve(DIM, m, [-1., 0.5, 0.5], [1., 0., 0.], reach, wall, |c, _| {
                Some(f64::from(c.cell[0]) - c.start[0])
            });
            // The second request cannot see through the first car block.
            assert!(ray(intent(1), 5., None).is_none());
            let first = pop(&mut q, sender_key(player)).unwrap();
            assert_eq!(ray(first.intent, 5., None).unwrap().plot, plot.to_array());
            {
                let mut st = state();
                let w = st.worlds.get_mut(DIM).unwrap();
                w.scene.set_blocks(id, &specs[1..]);
                w.subs.get_mut(&id).unwrap().visuals.retain(|v| v.local != IVec3::ZERO);
            }
            let second = pop(&mut q, sender_key(player)).unwrap();
            assert!(ray(second.intent, 1.9, None).is_none());
            assert!(ray(second.intent, 5., Some(1.9)).is_none());
            assert_eq!(ray(second.intent, 5., None).unwrap().plot, (plot + IVec3::X).to_array());
            assert!(ray(first.intent, 5., None).is_none(), "a duplicate may not break the next cell");
            assert!(q.is_empty());
            state().worlds.remove(DIM);
        }
    }

    #[test]
    fn structural_train_parts_stay_protected() {
        assert!(always_protected(crate::railway::train::controls::ID));
        assert!(always_protected("create:small_bogey"));
        assert!(always_protected("create:large_bogey"));
        assert!(!always_protected("minecraft:oak_planks"));
    }

    #[test]
    fn moving_train_plot_requires_the_real_players_build_permission() {
        assert!(permits_edit(Some(false), Some(true)));
        assert!(!permits_edit(Some(false), Some(false))); // e.g. ordinary Adventure
        assert!(!permits_edit(Some(true), Some(false)));
        assert!(!permits_edit(Some(true), Some(true)));
        assert!(!permits_edit(None, Some(true)));
        assert!(!permits_edit(Some(false), None));
        assert!(!permits_edit(None, None));
    }
}
