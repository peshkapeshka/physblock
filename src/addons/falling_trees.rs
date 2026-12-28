//! Falling Trees Physics by Phillip (MIT, `LICENSE-falling-trees.txt`), after commit 9d6e52f:
//! `Fallingtrees`, `BreakingBlockHandler`, `ImpulseData`, `BlockCheckData`. A tree cut through falls away
//! from whoever broke it, as a structure. The block lists of its settings are block tags here
//! (`data/fallingtrees/tags/block`).
//!
//! The original looks at the tree while the block is being broken; here that happens in the next level tick,
//! when the block is gone. If something kept it from breaking, the tree stands.

mod find;

use crate::api::bodies::Bodies;
use crate::cfg;
use crate::{State, level_of};
use find::{Cell, Found, Look, Rules};
use mod_api::{BlockShapeKind, BlockState, BlockUpdateFlags, Host, LevelRef, ServerHost};
use rapier3d_f64::glamx::{DVec3, IVec3};
use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

pub(super) const ADDON: super::Addon = super::Addon { id: "falling_trees", namespace: "" };

/// Something broke or changed; the level's next tick looks at it.
enum Job {
    /// `before` was at `pos` and is gone if it really broke.
    Broken { pos: IVec3, before: BlockState, from: DVec3, mushroom: bool },
    Blast { blocks: Vec<IVec3>, center: DVec3, mushroom: bool },
    /// `BlockCheckData`: looked at in this many more ticks after the next one.
    Check { pos: IVec3, mushroom: bool, ticks: u32 },
}

/// `ImpulseData`: the original multiplies the same vectors by the root of the mass in both of its ticks, so the
/// second push is the stronger one.
struct Push {
    body: u64,
    linear: DVec3,
    angular: DVec3,
    /// Pushes left.
    ticks: u32,
}

static JOBS: Mutex<Vec<(String, Job)>> = Mutex::new(Vec::new());
static UPDATES: Mutex<Vec<(mod_api::LevelDimension, IVec3)>> = Mutex::new(Vec::new());
static PUSHES: Mutex<Vec<(String, Push)>> = Mutex::new(Vec::new());
/// Felled trunks that can still hurt: level, body, ticks left.
static FALLING: Mutex<Vec<(String, u64, u32)>> = Mutex::new(Vec::new());
static ANY: AtomicBool = AtomicBool::new(false);

fn jobs() -> std::sync::MutexGuard<'static, Vec<(String, Job)>> {
    JOBS.lock().unwrap_or_else(|e| e.into_inner())
}

fn pushes() -> std::sync::MutexGuard<'static, Vec<(String, Push)>> {
    PUSHES.lock().unwrap_or_else(|e| e.into_inner())
}

fn falling() -> std::sync::MutexGuard<'static, Vec<(String, u64, u32)>> {
    FALLING.lock().unwrap_or_else(|e| e.into_inner())
}

fn add(dim: &str, job: Job) {
    jobs().push((dim.to_owned(), job));
    ANY.store(true, Relaxed);
}

pub(crate) fn clear_server() {
    falling().clear();
    jobs().clear();
    pushes().clear();
    UPDATES.lock().unwrap_or_else(|e| e.into_inner()).clear();
}

fn rules(mushroom: bool) -> Rules {
    Rules {
        max: if mushroom { cfg::TREES_MAX_MUSHROOM } else { cfg::TREES_MAX_TREE }.get(),
        destroy_leaves: cfg::TREES_DESTROY_LEAVES.get(),
        one_block_break: cfg::TREES_ONE_BLOCK_BREAK.get(),
        corners: cfg::TREES_CORNERS.get(),
        diagonal_leaves: cfg::TREES_DIAGONAL_LEAVES.get(),
        corner_leaves: cfg::TREES_CORNER_LEAVES.get(),
        count_leaves: cfg::TREES_COUNT_LEAVES.get(),
        diagonal_stems: cfg::TREES_DIAGONAL_STEMS.get(),
        corner_stems: cfg::TREES_CORNER_STEMS.get(),
        diagonal_caps: cfg::TREES_DIAGONAL_CAPS.get(),
        corner_caps: cfg::TREES_CORNER_CAPS.get(),
    }
}

struct World<'a> {
    host: &'a dyn Host,
    level: LevelRef,
    known: HashMap<BlockState, Cell>,
}

impl<'a> World<'a> {
    fn new(host: &'a dyn Host, level: LevelRef) -> Self {
        World { host, level, known: HashMap::new() }
    }
}

fn cell_of(host: &dyn Host, state: BlockState) -> Cell {
    let tag = |t: &str| host.block_in_tag(state.block(), t).unwrap_or(false);
    let text = host.block_state_string(state).unwrap_or_default();
    let value = |k: &str| text.split(['[', ',', ']']).find_map(|p| p.strip_prefix(k)?.strip_prefix('='));
    Cell {
        log: tag("fallingtrees:logs"),
        leaf: tag("fallingtrees:leaves"),
        side_attach: tag("fallingtrees:side_attach"),
        top_attach: tag("fallingtrees:top_attach"),
        side_hang: tag("fallingtrees:side_hang"),
        stem: tag("fallingtrees:stems"),
        cap: tag("fallingtrees:caps"),
        breaks: tag("fallingtrees:attachments_to_break"),
        air: tag("minecraft:air") || matches!(crate::kinetics::block_of(&text), "" | "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air"),
        persistent: value("persistent") == Some("true"),
        distance: value("distance").and_then(|d| d.parse().ok()),
    }
}

impl Look for World<'_> {
    fn cell(&mut self, p: IVec3) -> Cell {
        let Some(state) = self.level.block_state(self.host, p.to_array()) else { return Cell { air: true, ..Cell::default() } };
        let host = self.host;
        *self.known.entry(state).or_insert_with(|| cell_of(host, state))
    }

    fn solid(&mut self, p: IVec3) -> bool {
        let Some(state) = self.level.block_state(self.host, p.to_array()) else { return false };
        self.level.block_shape(self.host, state, p.to_array(), BlockShapeKind::Collision).is_some_and(|b| !b.is_empty())
    }
}

/// The block itself, its four sides and, if wanted, the corners between them.
fn flat(sides: bool, corners: bool) -> impl Iterator<Item = IVec3> {
    (-1..=1).flat_map(|x| (-1..=1).map(move |z| IVec3::new(x, 0, z))).filter(move |d| match d.x.abs() + d.z.abs() {
        0 => true,
        1 => sides,
        _ => corners,
    })
}

/// `onBlockBreak`, `onLivingDestroyBlock`: a log or a stem right above, or beside that place.
fn broke(host: &dyn Host, level: LevelRef, dim: &str, pos: IVec3, from: DVec3, corners: bool) {
    let mut w = World::new(host, level);
    let above = flat(true, corners).map(|d| w.cell(pos + IVec3::Y + d)).find(|c| c.log || (c.stem && cfg::TREES_MUSHROOMS.get()));
    let (Some(c), Some(before)) = (above, level.block_state(host, pos.to_array())) else { return };
    add(dim, Job::Broken { pos, before, from, mushroom: !c.log });
}

/// A player breaks a block.
pub(crate) fn block_broken(host: &mut dyn ServerHost, event: &mod_api::BreakBlockEvent<'_>) {
    let pos = IVec3::from_array(event.pos);
    if !ADDON.on() || crate::plot::in_area(pos.x, pos.z) {
        return;
    }
    let Some(player) = host.players().acting_player() else { return };
    if player.is_creative(host) == Some(true) && !cfg::TREES_IN_CREATIVE.get() {
        return;
    }
    if cfg::TREES_SNEAK.get() && player.entity().is_shift_key_down(&*host) == Some(true) {
        return;
    }
    let (Some(level), Some(from)) = (player.level(host), player.entity().position(&*host)) else { return };
    let Some(dim) = level.dimension().id(&*host).map(|d| d.to_string()) else { return };
    broke(&*host, level, &dim, pos, DVec3::from_array(from), cfg::TREES_CORNERS.get() || cfg::TREES_CORNER_STEMS.get());
}

/// A mob breaks a block.
pub(crate) fn mob_broke(host: &mut dyn ServerHost, event: &mod_api::LivingDestroyBlockEvent<'_>) {
    let pos = IVec3::from_array(event.pos);
    if !ADDON.on() || crate::plot::in_area(pos.x, pos.z) {
        return;
    }
    let Some(mob) = host.entity(event.entity) else { return };
    let (Some(level), Some(from)) = (mob.level(&*host), mob.position(&*host)) else { return };
    let Some(dim) = level.dimension().id(&*host).map(|d| d.to_string()) else { return };
    broke(&*host, level, &dim, pos, DVec3::from_array(from), cfg::TREES_CORNERS.get());
}

/// `onExplosionDetonate`.
pub(crate) fn blast(host: &dyn Host, dim: &str, blocks: &[[i32; 3]], center: [f64; 3]) {
    if !ADDON.on() {
        return;
    }
    let Some(level) = level_of(host, dim) else { return };
    let mut w = World::new(host, level);
    for mushroom in [false, true] {
        if mushroom && !cfg::TREES_MUSHROOMS.get() {
            break;
        }
        let mut hit = |p: &IVec3| {
            let (own, above) = (w.cell(*p), w.cell(*p + IVec3::Y));
            if mushroom { above.stem || own.cap } else { above.log || own.log }
        };
        let blocks: Vec<IVec3> = blocks.iter().map(|b| IVec3::from_array(*b)).filter(|p| !crate::plot::in_area(p.x, p.z) && hit(p)).collect();
        if !blocks.is_empty() {
            add(dim, Job::Blast { blocks, center: DVec3::from_array(center), mushroom });
        }
    }
}

/// `BlockUpdateEvent`; off unless the setting wants it. The next tick looks at the places.
pub(crate) fn updated(dim: mod_api::LevelDimension, pos: mod_api::BlockPos) {
    if !cfg::TREES_ON_UPDATES.get() || !ADDON.on() || crate::plot::in_area(pos.x, pos.z) {
        return;
    }
    let new = (dim, IVec3::new(pos.x, pos.y, pos.z));
    let mut all = UPDATES.lock().unwrap_or_else(|e| e.into_inner());
    if !all.contains(&new) {
        all.push(new);
        ANY.store(true, Relaxed);
    }
}

/// Logs and stems above or beside what changed are looked at twice, a tick apart.
fn check_updates(host: &dyn Host, level: LevelRef, dim: &str) {
    let places: Vec<IVec3> = {
        let mut all = UPDATES.lock().unwrap_or_else(|e| e.into_inner());
        let (mine, rest): (Vec<_>, Vec<_>) = all.drain(..).partition(|(d, _)| crate::copycats::level_of_event(host, *d) == Some(level));
        *all = rest;
        mine.into_iter().map(|(_, p)| p).collect()
    };
    let mut w = World::new(host, level);
    let mut seen = std::collections::HashSet::new();
    for (mushroom, sides, corners) in [(false, true, cfg::TREES_CORNERS.get()), (true, cfg::TREES_DIAGONAL_STEMS.get(), cfg::TREES_CORNER_STEMS.get())] {
        if mushroom && !cfg::TREES_MUSHROOMS.get() {
            break;
        }
        for p in places.iter().flat_map(|p| flat(sides, corners).map(move |d| *p + IVec3::Y + d)) {
            let c = w.cell(p);
            if (if mushroom { c.stem } else { c.log }) && seen.insert((p, mushroom)) {
                add(dim, Job::Check { pos: p, mushroom, ticks: 1 });
            }
        }
    }
}

/// `TreeDetection`, `MushroomDetection`: makes the tree around `start` a structure.
fn fell(host: &mut dyn ServerHost, st: &mut State, dim: &str, level: LevelRef, start: IVec3, gone: &[IVec3], mushroom: bool) -> Option<(u64, Vec<IVec3>)> {
    let Found { blocks, breaking } = {
        let mut w = World::new(&*host, level);
        let search = if mushroom { find::mushroom } else { find::tree };
        search(&mut w, start, gone, rules(mushroom))?
    };
    // About twenty of them with particles.
    let every = (breaking.len() / 20).max(8);
    let air = host.block_state_id("minecraft:air")?;
    for (i, p) in breaking.iter().enumerate() {
        for stack in level.block_drops(host, p.to_array(), None, None).ok().flatten().unwrap_or_default() {
            let _ = level.pop_resource(host, p.to_array(), stack);
        }
        if i % every == 0 {
            let _ = level.destroy_block(host, p.to_array(), false, None, false);
        } else {
            let _ = level.set_block(host, p.to_array(), air, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS | BlockUpdateFlags::SUPPRESS_DROPS);
        }
    }
    let (made, _) = st.assemble_one(host, dim, &blocks);
    let body = st.last_made.first().copied().filter(|_| made > 0)?;
    if cfg::TREES_SOFT_LEAVES.get() {
        for id in st.last_made.clone() {
            let world = st.world(dim);
            let Some(sub) = world.subs.get(&id) else { continue };
            let leaves: std::collections::HashSet<IVec3> =
                sub.visuals.iter().filter(|v| host.block_in_tag(v.state.block(), "fallingtrees:leaves").unwrap_or(false)).map(|v| v.local).collect();
            world.scene.make_brittle(id, |c| leaves.contains(&c));
        }
    }
    if cfg::TREES_CRUSH.get() {
        falling().push((dim.to_owned(), body, 200));
        ANY.store(true, Relaxed);
    }
    Some((body, blocks))
}

/// Slower than this a trunk hurts nobody (m/s).
const CRUSH_SPEED: f64 = 3.0;

/// Damage of a trunk that hits at `speed` m/s.
fn crush_damage(speed: f64) -> f32 {
    if speed < CRUSH_SPEED { 0.0 } else { (speed * 1.5).min(40.0) as f32 }
}

/// Falling trunks hurt whoever they land on.
fn crush(host: &mut dyn ServerHost, st: &mut State, dim: &str, level: LevelRef) {
    let bodies: Vec<u64> = {
        let mut all = falling();
        all.iter_mut().filter(|f| f.0 == dim).for_each(|f| f.2 -= 1);
        let ids = all.iter().filter(|f| f.0 == dim).map(|f| f.1).collect();
        all.retain(|f| f.2 > 0);
        ids
    };
    let mut hits: HashMap<mod_api::EntityRef, f64> = HashMap::new();
    for id in bodies {
        let world = st.world(dim);
        let (Some(pose), Some(sub), Some((lo, hi))) = (world.scene.pose(id), world.subs.get(&id), world.scene.body_aabb(id)) else {
            falling().retain(|f| f.1 != id || f.0 != dim);
            continue;
        };
        let near = level.entities_in(&*host, (lo - 0.5).to_array(), (hi + 0.5).to_array()).unwrap_or_default();
        let near: Vec<_> = near.into_iter().filter(|e| host.living(*e).is_some()).filter_map(|e| Some((e, DVec3::from_array(e.position(&*host)?), e.dimensions(&*host)?))).collect();
        if near.is_empty() {
            continue;
        }
        for v in &sub.visuals {
            if host.block_in_tag(v.state.block(), "fallingtrees:leaves").unwrap_or(false) {
                continue;
            }
            let c = pose.to_world(v.local.as_dvec3() + 0.5);
            let speed = world.scene.point_velocity(id, c).length();
            for (e, at, [w, h]) in &near {
                let reach = w / 2.0 + 0.5;
                if speed >= CRUSH_SPEED && (c.x - at.x).abs() < reach && (c.z - at.z).abs() < reach && c.y + 0.5 > at.y && c.y - 0.5 < at.y + h {
                    let best = hits.entry(*e).or_insert(0.0);
                    *best = best.max(speed);
                }
            }
        }
    }
    for (e, speed) in hits {
        crate::fx::hurt_typed(host, e, "minecraft:falling_block", "minecraft:generic", crush_damage(speed), None, None);
    }
}

/// `GetDirectionData`: away from `from`, and tipping over that way.
fn away(tree: IVec3, from: DVec3) -> (DVec3, DVec3) {
    let dir = DVec3::new(f64::from(tree.x) + 0.5 - from.x, 0.0, f64::from(tree.z) + 0.5 - from.z).normalize_or_zero();
    (dir, DVec3::new(dir.z, 0.0, -dir.x))
}

fn push_later(dim: &str, body: u64, linear: DVec3, angular: DVec3) {
    pushes().push((dim.to_owned(), Push { body, linear, angular, ticks: 2 }));
    ANY.store(true, Relaxed);
}

/// Once a tick for each level, before its structures move.
pub(crate) fn tick(host: &mut dyn ServerHost, st: &mut State, level: LevelRef) {
    if !ANY.load(Relaxed) {
        return;
    }
    let Some(dim) = level.dimension().id(&*host).map(|d| d.to_string()) else { return };
    check_updates(&*host, level, &dim);
    let mine: Vec<Job> = {
        let mut all = jobs();
        let (mine, rest): (Vec<_>, Vec<_>) = all.drain(..).partition(|(d, _)| *d == dim);
        *all = rest;
        mine.into_iter().map(|(_, j)| j).collect()
    };
    for job in mine {
        match job {
            Job::Broken { pos, before, from, mushroom } => {
                if level.block_state(&*host, pos.to_array()) == Some(before) {
                    continue;
                }
                let start = pos + IVec3::Y;
                if let Some((body, _)) = fell(host, st, &dim, level, start, &[pos], mushroom) {
                    let (dir, spin) = away(start, from);
                    let force = 2.0 * cfg::TREES_BREAK_FORCE.wide();
                    push_later(&dim, body, dir * force, spin * force);
                }
            }
            Job::Blast { blocks, center, mushroom } => {
                let mut done: Vec<IVec3> = Vec::new();
                for p in blocks.iter().map(|p| *p + IVec3::Y).filter(|p| !blocks.contains(p)) {
                    if done.contains(&p) {
                        continue;
                    }
                    let Some((body, all)) = fell(host, st, &dim, level, p, &blocks, mushroom) else { continue };
                    done.extend(all);
                    let (dir, spin) = away(p, center);
                    let force = 6.0 * cfg::TREES_EXPLOSION_FORCE.wide();
                    push_later(&dim, body, (dir + DVec3::Y * 0.33333) * force, spin * force);
                }
            }
            Job::Check { pos, mushroom, ticks } => {
                let (sides, corners) = if mushroom { (cfg::TREES_DIAGONAL_STEMS.get(), cfg::TREES_CORNER_STEMS.get()) } else { (true, cfg::TREES_CORNERS.get()) };
                let mut w = World::new(&*host, level);
                let stands = flat(sides, corners).any(|d| w.solid(pos + d - IVec3::Y));
                if !stands {
                    fell(host, st, &dim, level, pos, &[], mushroom);
                }
                if ticks > 0 {
                    add(&dim, Job::Check { pos, mushroom, ticks: ticks - 1 });
                }
            }
        }
    }
    crush(host, st, &dim, level);
    let mut b = Bodies::new(st.world(&dim), &dim, level);
    pushes().retain_mut(|(d, p)| {
        if *d != dim {
            return true;
        }
        let (mass, Some(center)) = (b.mass(p.body).max(0.0).sqrt(), b.center_of_mass(p.body)) else { return false };
        p.linear *= mass;
        p.angular *= mass;
        b.push(p.body, p.linear.to_array(), center);
        b.twist(p.body, p.angular.to_array());
        p.ticks -= 1;
        p.ticks > 0
    });
    let waiting = !UPDATES.lock().unwrap_or_else(|e| e.into_inner()).is_empty();
    ANY.store(waiting || !jobs().is_empty() || !pushes().is_empty() || !falling().is_empty(), Relaxed);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_fast_trunk_hurts() {
        assert_eq!(crush_damage(2.0), 0.0);
        assert_eq!(crush_damage(8.0), 12.0);
        assert_eq!(crush_damage(100.0), 40.0);
    }

    #[test]
    fn it_falls_away_from_the_axe() {
        let (dir, spin) = away(IVec3::new(3, 60, 0), DVec3::new(0.5, 64.0, 0.5));
        assert_eq!((dir, spin), (DVec3::X, DVec3::NEG_Z));
        assert_eq!(away(IVec3::ZERO, DVec3::new(0.5, 0.0, 0.5)).0, DVec3::ZERO);
    }
}
