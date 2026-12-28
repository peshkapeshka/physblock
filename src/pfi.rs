//! Create 6.0.10 (MIT): PortableStorageInterfaceBlock.forFluids,
//! PortableStorageInterfaceMovement, PortableStorageInterfaceBlockEntity,
//! PortableFluidInterfaceBlockEntity, PortableStorageInterfaceRenderer,
//! CombinedTankWrapper, FluidTankMountedStorageType, CreativeFluidTankMountedStorageType.
//! A stationary capability delegates into the real plot tank BEs. The lease,
//! timer, model extension and receipt contain no fluid.
use crate::cfg;
use super::*;
use mod_api::{
    BlockEntityPart, BlockEntityRef, BlockPart, Compound, ENERGY, EnergyHandler, FLUIDS, FluidResource, HostTransaction,
    ResourceHandler, Tag, Transaction,
};
use crate::addons::crafts::accumulator::{self, Store};
use std::sync::Arc;

pub(crate) const PFI: &str = crate::fluids::PFI;
pub(crate) const MIDDLE: &str = "create:block/portable_fluid_interface/block_middle";
pub(crate) const MIDDLE_POWERED: &str =
    "create:block/portable_fluid_interface/block_middle_powered";
pub(crate) const TOP: &str = "create:block/portable_fluid_interface/block_top";
/// The Portable Energy Interface of Create Crafts & Additions is the same thing for energy.
pub(crate) const PEI: &str = accumulator::INTERFACE;

fn port_of(id: &str) -> Option<&'static str> {
    [PFI, PEI].into_iter().find(|p| *p == id)
}

/// Middle, middle while joined, and head.
pub(crate) fn models(id: &str) -> [&'static str; 3] {
    if id == PEI { accumulator::INTERFACE_MODELS } else { [MIDDLE, MIDDLE_POWERED, TOP] }
}

const ACTIVE_OFFSET: f64 = 1.85_f32 as f64; // original float constant promoted to double
const ANIMATION: u64 = 4;
const INITIAL_TRANSFER: u64 = 10; // startConnecting sets 14; leave at ANIMATION.
const RECEIPT: &str = "PbPfiTransfer";
const VIEW: &str = "PbPfiView";

#[derive(Clone)]
struct Pair {
    id: &'static str,
    body: u64,
    actor: IVec3,
    actor_face: IVec3,
    stationary: BlockEntityRef,
    moving: BlockEntityRef,
    facing: IVec3,
    reach: f32,
    stall: bool,
    tanks: Arc<[crate::fluids::TankHandle]>,
    stores: Arc<[Store]>,
}

impl Pair {
    fn same(&self, b: &Self) -> bool {
        self.body == b.body
            && self.actor == b.actor
            && self.stationary == b.stationary
            && self.moving == b.moving
            && self.facing == b.facing
            && self.actor_face == b.actor_face
    }
}

#[derive(Clone)]
struct Link {
    pair: Pair,
    serial: i64,
    born: u64,
    last: Option<u64>,
    // The actor refreshes the BE keepAlive=2 while it physically sees the port.
    // Staying connected at timer 4 is separate from holding up motion.
    seen: u64,
    holding: bool,
}

impl Link {
    fn alive(&self, now: u64) -> bool {
        now.checked_sub(self.seen).is_some_and(|age| age < 2)
    }
    fn refreshed(&mut self, now: u64, pair: Pair) {
        self.holding = (self.holding || pair.stall) && now < self.until();
        self.pair = pair;
        self.seen = now;
    }
    fn until(&self) -> u64 {
        if let Some(last) = self.last {
            last.saturating_add(cfg::PSI_TIMEOUT.get() as u64)
        } else {
            self.born.saturating_add(INITIAL_TRANSFER)
        }
    }
}

#[derive(Default)]
struct PortTable {
    links: HashMap<IVec3, Link>,
}
#[derive(Default)]
struct Tables {
    serial: i64,
    level: HashMap<String, PortTable>,
}

static TABLES: LazyLock<Mutex<Tables>> = LazyLock::new(|| Mutex::new(Tables::default()));

pub(crate) fn clear_server() {
    TABLES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .level
        .clear();
}

pub(crate) fn stalled(dim: &str, body: u64) -> bool {
    TABLES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .level
        .get(dim)
        .is_some_and(|t| {
            t.links
                .values()
                .any(|l| l.holding && l.pair.body == body)
        })
}

fn link(dim: &str, pos: IVec3) -> Option<Link> {
    TABLES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .level
        .get(dim)?
        .links
        .get(&pos)
        .cloned()
}

fn receipt(nbt: &Compound, link: &Link, now: u64) -> Option<u64> {
    match nbt.get(&RECEIPT.into()) {
        Some(Tag::LongArray(values)) if values.len() == 2 && values[0] == link.serial => {
            u64::try_from(values[1])
                .ok()
                .filter(|t| *t >= link.born && *t <= now)
        }
        _ => None,
    }
}

fn facing(host: &dyn Host, level: LevelRef, p: IVec3, id: &str) -> Option<IVec3> {
    let s = crate::transport::state_at(host, level, p);
    (kinetics::block_of(&s) == id).then_some(())?;
    kinetics::prop(&s, "facing").and_then(crate::machines::facing_vec)
}

fn checked(
    host: &dyn Host,
    level: LevelRef,
    dim: &str,
    pos: IVec3,
    expected: Option<i64>,
) -> Option<(Link, u64)> {
    let mut lease = link(dim, pos)?;
    let now = u64::try_from(level.game_time(host)?).ok()?;
    let pair = &lease.pair;
    if expected.is_some_and(|want| want != lease.serial)
        || plot::in_area(pos.x, pos.z)
        || host.block_entity(level, pos.to_array()) != Some(pair.stationary)
        || host.block_entity(level, pair.actor.to_array()) != Some(pair.moving)
        || facing(host, level, pos, pair.id) != Some(pair.facing)
        || facing(host, level, pair.actor, pair.id) != Some(pair.actor_face)
        || level.has_neighbor_signal(host, pos.to_array())
        || !crate::controls::actor_enabled(dim, pair.actor, pair.id)
    {
        return None;
    }
    let data = pair.stationary.data(host)?;
    if let Some(tick) = receipt(&data, &lease, now) {
        lease.last = lease.last.max(Some(tick));
    }
    lease.alive(now).then_some((lease, now))
}

/// Apply only world-space Create movement actors from actual loaded plots.
/// Detect the two candidate cells from the original 1.85 block active point.
fn geometry(center: DVec3, world_facing: DVec3) -> Option<(DVec3, IVec3)> {
    let dir = crate::mech::nearest_dir(world_facing);
    (dir != IVec3::ZERO && world_facing.distance(dir.as_dvec3()) <= 0.5)
        .then_some((center + world_facing * ACTIVE_OFFSET, dir))
}

// MovementContext.tick only engages a non-train stall on the departure side
// of closest approach. A stopped plot can exchange indefinitely without one.
fn should_stall(train: bool, active: DVec3, previous: DVec3, at: IVec3) -> bool {
    let target = at.as_dvec3() + 0.5;
    !train && active.distance_squared(target) < (active + (active - previous)).distance_squared(target)
}

// The source checks for an interface at the active cell and then one step
// farther, *then* tests its power. A powered closer interface is not transparent.
fn choose_stationary<T>(cell: IVec3, dir: IVec3, mut lookup: impl FnMut(IVec3) -> Option<(T, bool)>) -> Option<(IVec3, T)> {
    for p in [cell, cell + dir] {
        if let Some((be, powered)) = lookup(p) {
            return (!powered).then_some((p, be));
        }
    }
    None
}

fn train_actor_in_range(previous: Option<DVec3>, active: DVec3) -> bool {
    previous.is_some_and(|prior| active.distance_squared(prior) <= 0.25 * 0.25)
}

pub(crate) fn server_tick(
    host: &mut dyn ServerHost,
    world: &LevelWorld,
    dim: &str,
    level: LevelRef,
) {
    let Some(now) = level.game_time(&*host).and_then(|n| u64::try_from(n).ok()) else {
        return;
    };
    let mut present_trains = None::<HashSet<u128>>;
    let mut ids: Vec<_> = world.subs.keys().copied().collect();
    ids.sort_unstable();
    let mut found = HashMap::new();
    for id in ids {
        let Some(sub) = world.subs.get(&id) else {
            continue;
        };
        let (Some(base), true) = (sub.plot, sub.plot_ready) else {
            continue;
        };
        if !crate::transport::is_contraption(sub) || crate::cart::actors_paused(sub) {
            continue;
        }
        let Some(pose) = world.scene.pose(id) else {
            continue;
        };
        let mut tanks = None;
        let mut stores = None::<Arc<[Store]>>;
        for visual in &sub.visuals {
            let Some(port) = host.block_state_string(visual.state).and_then(|s| port_of(kinetics::block_of(&s))) else {
                continue;
            };
            if sub.train.is_some_and(|t| {
                !present_trains.get_or_insert_with(|| {
                    crate::railway::train::snapshots(dim).into_iter().map(|s| s.id).collect()
                }).contains(&t)
            }) {
                break;
            }
            let actor = base + visual.local;
            let Some(actor_face) = facing(&*host, level, actor, port) else {
                continue;
            };
            if !crate::controls::actor_enabled(dim, actor, port) {
                continue;
            }
            let Some(moving) = host.block_entity(level, actor.to_array()) else {
                continue;
            };
            let center = pose.to_world(visual.local.as_dvec3() + 0.5);
            let Some((active, dir)) = geometry(center, pose.rotation * actor_face.as_dvec3())
            else {
                continue;
            };
            let local_active = visual.local.as_dvec3() + 0.5 + actor_face.as_dvec3() * ACTIVE_OFFSET;
            let previous = world.older.get(&id).map(|prev| prev.to_world(local_active));
            if sub.train.is_some() && !train_actor_in_range(previous, active) { continue; }
            let cell = active.floor().as_ivec3();
            if let Some((p, stationary)) = choose_stationary(cell, dir, |p| {
                if plot::in_area(p.x, p.z) || facing(&*host, level, p, port) != Some(-dir) { return None; }
                Some((host.block_entity(level, p.to_array())?, level.has_neighbor_signal(&*host, p.to_array())))
            }) {
                let reach = ((p.as_dvec3() + 0.5 - active).dot(dir.as_dvec3()).abs() + ACTIVE_OFFSET - 1.).min(2.)
                    as f32 * 0.5;
                let tanks = if port == PEI { &Arc::default() } else { &*tanks.get_or_insert_with(|| {
                    let mut owned = HashSet::new();
                    for v in &sub.visuals {
                        if host
                            .block_state_string(v.state)
                            .is_some_and(|s| crate::fluids::is_tank(kinetics::block_of(&s)))
                        {
                            owned.insert(base + v.local);
                        }
                    }
                    Arc::<[crate::fluids::TankHandle]>::from(crate::fluids::mounted_tanks(
                        &*host, level, &owned,
                    ))
                }) };
                let stores = if port == PFI { &Arc::default() } else { &*stores.get_or_insert_with(|| {
                    let all: HashSet<IVec3> = sub.visuals.iter().map(|v| base + v.local).collect();
                    Arc::from(accumulator::mounted(&*host, level, &all))
                }) };
                found.entry(p).or_insert_with(|| Pair {
                    id: port,
                    body: id,
                    actor,
                    actor_face,
                    stationary,
                    moving,
                    facing: -dir,
                    reach,
                    stall: should_stall(sub.train.is_some(), active, previous.unwrap_or(active), p),
                    tanks: tanks.clone(),
                    stores: stores.clone(),
                });
            }
        }
    }
    let old: Vec<_> = TABLES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .level
        .get(dim)
        .map(|t| t.links.iter().map(|(&p, l)| (p, l.clone())).collect())
        .unwrap_or_default();
    let seen: Vec<_> = old
        .iter()
        .filter_map(|(p, l)| {
            let data = l.pair.stationary.data(&*host)?;
            Some((*p, receipt(&data, l, now)?))
        })
        .collect();
    let mut tables = TABLES.lock().unwrap_or_else(|e| e.into_inner());
    let Tables {
        serial,
        level: dimensions,
    } = &mut *tables;
    let t = dimensions.entry(dim.to_owned()).or_default();
    for (p, at) in seen {
        if let Some(l) = t.links.get_mut(&p) {
            l.last = l.last.max(Some(at));
        }
    }
    for (p, l) in old {
        if !found.get(&p).is_some_and(|q| l.pair.same(q)) {
            t.links.remove(&p);
        }
    }
    for (p, pair) in found {
        if let Some(l) = t.links.get_mut(&p) {
            // Coordinates are generation fenced. A layout change invalidates the
            // previously granted capability even if the two connectors stayed.
            if l.alive(now) && l.pair.tanks == pair.tanks && l.pair.stores == pair.stores {
                l.refreshed(now, pair);
                continue;
            }
        }
        *serial = serial.wrapping_add(1);
        t.links.insert(
            p,
            Link {
                holding: pair.stall,
                seen: now,
                pair,
                serial: *serial,
                born: now,
                last: None,
            },
        );
    }
}

/// Bodies move after Create's pump tick. Drop departed actors before native
/// FLUIDS consumers can act later in that tick, without taking the physics
/// lock from inside any capability.
pub(crate) fn after_movement(host: &dyn Host, world: &LevelWorld, dim: &str, level: LevelRef) {
    let pairs: Vec<_> = TABLES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .level
        .get(dim)
        .map(|t| t.links.iter().map(|(&p, l)| (p, l.clone())).collect())
        .unwrap_or_default();
    let mut present_trains = None::<HashSet<u128>>;
    let invalid: Vec<_> = pairs
        .into_iter()
        .filter_map(|(p, l)| {
            let mut valid = || -> Option<()> {
                let q = &l.pair;
                let sub = world.subs.get(&q.body)?;
                let base = sub.plot.filter(|_| sub.plot_ready)?;
                if crate::cart::actors_paused(sub)
                    || sub.train.is_some_and(|t| {
                        !present_trains.get_or_insert_with(|| {
                            crate::railway::train::snapshots(dim).into_iter().map(|s| s.id).collect()
                        }).contains(&t)
                    })
                {
                    return None;
                }
                let pose = world.scene.pose(q.body)?;
                let center = pose.to_world((q.actor - base).as_dvec3() + 0.5);
                let (active, face) = geometry(center, pose.rotation * q.actor_face.as_dvec3())?;
                let local_active = (q.actor - base).as_dvec3() + 0.5 + q.actor_face.as_dvec3() * ACTIVE_OFFSET;
                if sub.train.is_some() && !train_actor_in_range(world.older.get(&q.body).map(|prev| prev.to_world(local_active)), active) {
                    return None;
                }
                let cell = active.floor().as_ivec3();
                if face != -q.facing || (p != cell && p != cell + face) {
                    return None;
                }
                checked(host, level, dim, p, Some(l.serial))?;
                Some(())
            };
            valid().is_none().then_some((p, l.serial))
        })
        .collect();
    if let Some(t) = TABLES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .level
        .get_mut(dim)
    {
        for (p, serial) in invalid {
            if t.links.get(&p).is_some_and(|l| l.serial == serial) {
                t.links.remove(&p);
            }
        }
    }
}

pub(crate) fn body(host: &dyn Host, level: LevelRef, pos: IVec3) -> Option<u64> {
    let dim = level.dimension().id(host)?;
    Some(checked(host, level, &dim, pos, None)?.0.pair.body)
}

struct PfiStorage {
    level: LevelRef,
    dim: String,
    pos: IVec3,
    serial: Option<i64>,
}

impl PfiStorage {
    fn read(&self, host: &dyn Host) -> Option<(Link, u64)> {
        checked(host, self.level, &self.dim, self.pos, Some(self.serial?))
    }
    fn change(
        &self,
        host: &mut dyn ServerHost,
        tx: &Transaction,
        asked: u32,
        act: impl FnOnce(&Pair, &mut dyn ServerHost, &Transaction) -> u32,
    ) -> u32 {
        if asked == 0 || host.transaction_current().as_ref() != Some(tx) {
            return 0;
        }
        let Some((lease, tick)) = self.read(&*host) else {
            return 0;
        };
        host.transaction(|h, step| {
            let moved = act(&lease.pair, h, step);
            if moved == 0 {
                return Ok(0);
            }
            // A re-entrant neighbor change may have severed it during the BE
            // mutation. Abort both tank change and receipt if the lease is gone.
            if moved > asked || self.read(&*h).is_none() {
                return Err(());
            }
            let at = lease.pair.stationary;
            let data = at.data(&*h).ok_or(())?;
            if receipt(&data, &lease, tick) != Some(tick) {
                let mut nbt = Compound::new();
                nbt.insert(
                    RECEIPT.into(),
                    Tag::LongArray(vec![lease.serial, tick as i64]),
                );
                if at.merge_data(h, nbt) != Ok(true) {
                    return Err(());
                }
            }
            if self.read(&*h).is_none() {
                return Err(());
            }
            Ok(moved)
        })
        .unwrap_or(0)
    }
}

impl ResourceHandler<FluidResource> for PfiStorage {
    fn size(&self, h: &mut dyn ServerHost) -> usize {
        self.read(&*h).map_or(0, |(l, _)| l.pair.tanks.len())
    }
    fn resource(&self, h: &mut dyn ServerHost, i: usize) -> Option<FluidResource> {
        self.read(&*h)?.0.pair.tanks.get(i)?.resource(h, 0)
    }
    fn amount(&self, h: &mut dyn ServerHost, i: usize) -> u32 {
        self.read(&*h)
            .and_then(|(l, _)| l.pair.tanks.get(i).cloned())
            .map_or(0, |t| t.amount(h, 0))
    }
    fn capacity(&self, h: &mut dyn ServerHost, i: usize, r: &FluidResource) -> u32 {
        self.read(&*h)
            .and_then(|(l, _)| l.pair.tanks.get(i).cloned())
            .map_or(0, |t| t.capacity(h, 0, r))
    }
    fn insert(
        &self,
        h: &mut dyn ServerHost,
        tx: &Transaction,
        i: usize,
        r: &FluidResource,
        n: u32,
    ) -> u32 {
        self.change(h, tx, n, |pair, h, step| pair.tanks.get(i).map_or(0, |t| t.insert(h, step, 0, r, n)))
    }
    fn extract(
        &self,
        h: &mut dyn ServerHost,
        tx: &Transaction,
        i: usize,
        r: &FluidResource,
        n: u32,
    ) -> u32 {
        self.change(h, tx, n, |pair, h, step| pair.tanks.get(i).map_or(0, |t| t.extract(h, step, 0, r, n)))
    }
    fn insert_any(
        &self,
        h: &mut dyn ServerHost,
        tx: &Transaction,
        r: &FluidResource,
        n: u32,
    ) -> u32 {
        let size = self.size(h);
        mounted_fill(h, size, n,
            |h, i| self.resource(h, i).as_ref() == Some(r),
            |h, i, left| self.insert(h, tx, i, r, left))
    }
}

/// `InterfaceEnergyHandler` over `EnergyStorageHolder`: the accumulators of a contraption one after the other.
struct Current(PfiStorage);

impl Current {
    fn sum(&self, h: &mut dyn ServerHost, f: impl Fn(&Store, &mut dyn ServerHost) -> u32) -> u32 {
        let Some((link, _)) = self.0.read(&*h) else { return 0 };
        link.pair.stores.iter().fold(0u32, |n, s| n.saturating_add(f(s, h))).min(i32::MAX as u32)
    }
    fn each(&self, h: &mut dyn ServerHost, tx: &Transaction, asked: u32, f: impl Fn(&Store, &mut dyn ServerHost, &Transaction, u32) -> u32) -> u32 {
        self.0.change(h, tx, asked, |pair, h, step| {
            let mut left = asked;
            for s in pair.stores.iter() {
                left -= f(s, h, step, left).min(left);
            }
            asked - left
        })
    }
}

impl EnergyHandler for Current {
    fn amount(&self, h: &mut dyn ServerHost) -> u32 {
        self.sum(h, |s, h| s.amount(h))
    }
    fn capacity(&self, h: &mut dyn ServerHost) -> u32 {
        self.sum(h, |s, h| s.capacity(h))
    }
    fn insert(&self, h: &mut dyn ServerHost, tx: &Transaction, n: u32) -> u32 {
        let n = n.min(cfg::CRAFTS_INTERFACE_IN.get().min(cfg::CRAFTS_ACCUMULATOR_IN.get()).max(0) as u32);
        self.each(h, tx, n, |s, h, tx, n| s.insert(h, tx, n))
    }
    fn extract(&self, h: &mut dyn ServerHost, tx: &Transaction, n: u32) -> u32 {
        let n = n.min(cfg::CRAFTS_INTERFACE_OUT.get().min(cfg::CRAFTS_ACCUMULATOR_OUT.get()).max(0) as u32);
        self.each(h, tx, n, |s, h, tx, n| s.extract(h, tx, n))
    }
}

/// CombinedTankWrapper.fill, as inherited by MountedFluidStorageWrapper in 6.0.10-280
/// (enforceVariety is not set for mounted storage). The “had a match” flag belongs to
/// the entire request. Once set, the first *positive* acceptance ends the request,
/// even if it accepted less than offered. Full matching tanks do not stop the scan.
fn mounted_fill<H: ?Sized>(
    host: &mut H,
    size: usize,
    offered: u32,
    mut same: impl FnMut(&mut H, usize) -> bool,
    mut fill: impl FnMut(&mut H, usize, u32) -> u32,
) -> u32 {
    let mut left = offered;
    let mut found = false;
    for first_pass in [true, false] {
        for i in 0..size {
            if left == 0 { return offered; }
            if first_pass && !found {
                found = same(host, i);
                if !found { continue; }
            }
            let n = fill(host, i, left);
            left -= n; // TankHandle::change bounds every acceptance to the request.
            if found && n != 0 { return offered - left; }
        }
    }
    offered - left
}

struct Pfi;

#[mod_api::horizon_part]
impl BlockEntityPart for Pfi {
    fn block_entity_ticks(&self, _: &dyn Host, e: &mut mod_api::BlockEntityTicksEvent<'_>) {
        e.ticks = true;
    }
    fn block_entity_tick(
        &self,
        host: &mut dyn ServerHost,
        e: &mut mod_api::BlockEntityTickEvent<'_>,
    ) {
        let dim = host.dimension().to_owned();
        let Some(level) = level_of(&*host, &dim) else {
            return;
        };
        let p = IVec3::from_array(e.pos);
        if plot::in_area(p.x, p.z) {
            return;
        }
        if let Some(Tag::LongArray(a)) = e.entity.nbt.remove(&RECEIPT.into()) {
            // This is real journaled storage. Uncommitted probes leave no
            // marker and cannot prolong the link or award the advancement.
            if a.len() == 2 {
                if let Some(l) = TABLES
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .level
                    .get_mut(&dim)
                    .and_then(|t| t.links.get_mut(&p))
                    && l.serial == a[0]
                    && let Ok(at) = u64::try_from(a[1])
                    && at >= l.born
                {
                    l.last = l.last.max(Some(at));
                }
                crate::advancements::owned_event(
                    &*host,
                    level,
                    &e.entity.nbt,
                    crate::advancements::Builtin::PortableStorage,
                );
            }
            *e.reply = mod_api::BlockEntityTickReply::Changed;
        }
        let powered = level.has_neighbor_signal(&*host, e.pos);
        if powered
            && let Some(t) = TABLES
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .level
                .get_mut(&dim)
        {
            t.links.remove(&p);
        }
        let reach = link(&dim, p).map_or(0., |l| l.pair.reach);
        let view = Tag::Float(reach.to_bits());
        if e.entity.nbt.get(&VIEW.into()) != Some(&view) {
            e.entity.nbt.insert(VIEW.into(), view);
            *e.reply = mod_api::BlockEntityTickReply::Changed;
            host.block_entity_sync(e.pos);
            if let Some(state) = level.block_state(&*host, e.pos) {
                let _ = level.update_neighbors(
                    host,
                    e.pos,
                    state,
                    mod_api::NeighbourUpdate::OutputSignal,
                );
            }
        }
    }

    fn block_entity_update_tag(
        &self,
        e: &mut mod_api::BlockEntityUpdateTagEvent<'_>,
    ) -> Option<Compound> {
        let mut n = Compound::new();
        n.insert(VIEW.into(), e.entity.nbt.get(&VIEW.into())?.clone());
        Some(n)
    }
    fn block_entity_render_bounding_box(
        &self,
        _: &dyn ClientHost,
        e: &mut mod_api::BlockEntityRenderBoundingBoxEvent<'_>,
    ) {
        *e.bounds = [-2., -2., -2., 3., 3., 3.];
    }
    fn block_entity_submit(
        &self,
        host: &dyn ClientHost,
        e: &mut mod_api::BlockEntitySubmitEvent<'_>,
    ) {
        let Some(s) = host.block_state_string(e.state) else {
            return;
        };
        let Some(f) = kinetics::prop(&s, "facing").and_then(crate::machines::facing_vec) else {
            return;
        };
        let target = match e.entity.nbt.get(&VIEW.into()) {
            Some(Tag::Float(bits)) => f32::from_bits(*bits),
            _ => 0.,
        };
        let p = IVec3::from_array(e.pos);
        let (axis, sg) = kinetics::axis_sign(f);
        let steps = kinetics::turn_steps(kinetics::facing_turns_up(axis, sg));
        let [middle, lit, head] = models(kinetics::block_of(&s));
        let draw = &mut *e.draw;
        let now = kinetics::clock(draw.partial());
        let ext = render_extension(p, f, target, now);
        draw.still();
        draw.push();
        draw.translate((f.as_vec3() * ext * 0.5).to_array());
        crate::create::draw_model(
            draw,
            if target > 0. { lit } else { middle },
            &steps,
            None,
        );
        draw.pop();
        draw.push();
        draw.translate((f.as_vec3() * ext).to_array());
        crate::create::draw_model(draw, head, &steps, None);
        draw.pop();
    }
}

type RenderPort = (IVec3, f32, f32, f64);
static RENDER: LazyLock<Mutex<HashMap<IVec3, RenderPort>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

fn render_extension(p: IVec3, face: IVec3, target: f32, now: f64) -> f32 {
    if crate::ponder::show::frame().is_some() {
        return target;
    }
    let mut world = RENDER.lock().unwrap_or_else(|e| e.into_inner());
    world.retain(|_, r| (now - r.3).abs() < 40.);
    let port = world.entry(p).or_insert((face, 0., target, now));
    let step = ((now - port.3).clamp(0., ANIMATION as f64) / ANIMATION as f64) as f32;
    port.1 = if port.1 < target {
        (port.1 + step * target).min(target)
    } else {
        (port.1 - step * port.2.max(target)).max(target)
    };
    port.0 = face;
    if target > 0. {
        port.2 = target;
    }
    port.3 = now;
    port.1
}

pub(crate) fn body_extension(center: DVec3, now: f64) -> f32 {
    let ports = RENDER.lock().unwrap_or_else(|e| e.into_inner());
    ports
        .iter()
        .filter_map(|(p, (face, ext, _, seen))| {
            if (now - seen).abs() > 4. {
                return None;
            }
            let d = center - (p.as_dvec3() + 0.5);
            let along = d.dot(face.as_dvec3());
            ((1.2..3.5).contains(&along) && (d - face.as_dvec3() * along).length() < 0.71)
                .then_some(*ext)
        })
        .fold(0., f32::max)
}

#[mod_api::horizon_part]
impl BlockPart for Pfi {
    fn state_for_placement(
        &self,
        level: &dyn mod_api::LevelHost,
        e: &mut mod_api::StateForPlacementEvent<'_>,
    ) -> Option<Option<mod_api::BlockState>> {
        let c = &e.context;
        let look = crate::mech::nearest_dir(crate::mech::look_vec(c.yaw, c.pitch));
        let (a, s) = kinetics::axis_sign(if c.sneaking { look } else { -look });
        let pos = IVec3::new(c.pos.x, c.pos.y, c.pos.z);
        let wet = crate::fluids::placed_in_water(level, pos);
        let id = port_of(kinetics::block_of(&level.state_string(e.state)?))?;
        level
            .block_state_id(&format!(
                "{id}[facing={},waterlogged={wet}]",
                crate::mech::facing_name(a, s)
            ))
            .map(Some)
    }
    fn has_analog_output(&self, _: &dyn mod_api::LevelHost, e: &mut mod_api::HasAnalogOutputEvent) {
        e.output = true;
    }
    fn analog_output(&self, _: &dyn mod_api::LevelHost, e: &mut mod_api::AnalogOutputEvent) {
        e.output = if link(
            e.dimension.key().id(),
            IVec3::new(e.pos.x, e.pos.y, e.pos.z),
        )
        .is_some()
        {
            15
        } else {
            0
        };
    }
}

pub(crate) fn register(r: &mut dyn Registrar) {
    for id in [PFI, PEI] {
        let ty = r.block_entity_type(id).blocks(&[id]).build();
        if let Err(e) = r.block_entity_part(&ty, Pfi) {
            eprintln!("physblock: {id} not registered: {e:?}");
        }
    }
    let key = r.block_key(PEI);
    r.block_capability(&ENERGY, &key, |h, side, _state, _be| {
        if !crate::addons::crafts::ADDON.on() {
            return None;
        }
        let dim = side.level.dimension().id(&*h)?;
        let pos = IVec3::from_array(side.pos);
        let serial = checked(&*h, side.level, &dim, pos, None).map(|(l, _)| l.serial);
        Some(Box::new(Current(PfiStorage { level: side.level, dim, pos, serial })) as Box<dyn EnergyHandler>)
    });
    for m in accumulator::INTERFACE_MODELS {
        crate::api::draw::load_model(m);
    }
    let key = r.block_key(PFI);
    r.block_capability_before_game(&FLUIDS, &key, |h, side, _state, be| {
        be?;
        let dim = side.level.dimension().id(&*h)?;
        let pos = IVec3::from_array(side.pos);
        let serial = checked(&*h, side.level, &dim, pos, None).map(|(l, _)| l.serial);
        Some(Box::new(PfiStorage {
            level: side.level,
            dim,
            pos,
            serial,
        }) as Box<dyn ResourceHandler<FluidResource>>)
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matching_uses_original_active_point_and_refuses_off_axis_rotation() {
        let center = DVec3::splat(0.5);
        let (active, facing) = geometry(center, DVec3::X).unwrap();
        assert_eq!(facing, IVec3::X);
        assert_eq!(active.floor().as_ivec3(), IVec3::new(2, 0, 0));
        let (active, facing) = geometry(center, DVec3::NEG_X).unwrap();
        assert_eq!(facing, IVec3::NEG_X);
        assert_eq!(active.floor().as_ivec3(), IVec3::new(-2, 0, 0));
        assert!(geometry(center, DVec3::new(1., 0., 1.).normalize()).is_none());
    }

    #[test]
    fn combined_mounted_fill_obeys_original_partial_and_full_match_order() {
        // (fluid identity, amount). Different identities include potion component variants.
        // Small 8-unit tanks make the ordered outcomes readable.
        fn pour(tanks: &mut [(u8, u32)], amount: u32) -> u32 {
            mounted_fill(tanks, tanks.len(), amount, |t, i| t[i].0 == 1, |t, i, left| {
                if t[i].0 != 0 && t[i].0 != 1 { return 0; }
                let moved = (8 - t[i].1).min(left);
                if moved != 0 { t[i] = (1, t[i].1 + moved); }
                moved
            })
        }
        let mut partial = [(0,0),(1,7),(1,2)];
        assert_eq!(pour(&mut partial,4),1);
        assert_eq!(partial,[(0,0),(1,8),(1,2)]);
        assert_eq!(pour(&mut partial,3),3);
        assert_eq!(partial,[(0,0),(1,8),(1,5)]);
        // A full match unlocks the *next* tank on the first pass, not the first
        // earlier empty. If nothing later works, pass 2 does revisit that empty.
        let mut full = [(0,0),(1,8),(0,0)];
        assert_eq!(pour(&mut full,3),3);
        assert_eq!(full,[(0,0),(1,8),(1,3)]);
        let mut wrap = [(0,0),(1,8),(2,3)];
        assert_eq!(pour(&mut wrap,2),2);
        assert_eq!(wrap,[(1,2),(1,8),(2,3)]);
        // With no pre-existing exact match, one call may fill multiple empty tanks.
        let mut fresh = [(2,4),(0,0),(0,0)];
        assert_eq!(pour(&mut fresh,12),12);
        assert_eq!(fresh,[(2,4),(1,8),(1,4)]);
        let mut nowhere = [(2,4),(1,8)];
        assert_eq!(pour(&mut nowhere,10),0);
        assert_eq!(nowhere,[(2,4),(1,8)]);
    }

    #[test]
    fn nearer_powered_port_blocks_farther_and_train_motion_is_per_actor() {
        let p = IVec3::new(-2, 11, 4);
        let dir = IVec3::NEG_Z;
        assert_eq!(choose_stationary(p, dir, |at| Some((at, at == p))), None);
        assert_eq!(choose_stationary(p, dir, |at| (at != p).then_some((at,false))), Some((p+dir,p+dir)));
        assert_eq!(choose_stationary(p, dir, |at| Some((at,false))), Some((p,p)));
        assert!(train_actor_in_range(Some(DVec3::ZERO), DVec3::X * 0.25));
        assert!(!train_actor_in_range(Some(DVec3::ZERO), DVec3::new(0.2, 0., 0.2)));
        assert!(!train_actor_in_range(None, DVec3::ZERO));
    }

    #[test]
    fn a_passing_pfi_only_holds_after_closest_approach_and_never_a_train() {
        let at = IVec3::new(4, 0, 0);
        let point = |x| DVec3::new(x, 0.5, 0.5);
        assert!(!should_stall(false, point(4.1), point(4.0), at));
        assert!(should_stall(false, point(4.5), point(4.4), at));
        assert!(!should_stall(false, point(4.5), point(4.5), at));
        assert!(!should_stall(true, point(4.5), point(4.4), at));
    }

    #[test]
    fn holder_identity_replacement_and_receipt_lease_cannot_reuse_old_link() {
        let level = mod_api::testing::FakeHost::new().level.level();
        let mk = |p, generation| mod_api::__private::game::block_entity_ref(level, p, generation);
        let mut p = Pair {
            id: PFI,
            stores: Arc::default(),
            body: 41,
            actor: IVec3::X,
            actor_face: IVec3::X,
            stationary: mk([3, 0, 0], 81),
            moving: mk([1, 0, 0], 63),
            facing: IVec3::NEG_X,
            reach: 0.5,
            stall: true,
            tanks: Arc::new([]),
        };
        let mut l = Link {
            pair: p.clone(),
            serial: 9,
            born: 800,
            last: None,
            seen: 800,
            holding: false,
        };
        assert!(p.same(&l.pair));
        p.stationary = mk([3, 0, 0], 82);
        assert!(!p.same(&l.pair));
        p.stationary = mk([3, 0, 0], 81);
        p.moving = mk([1, 0, 0], 64);
        assert!(!p.same(&l.pair));
        assert_eq!(l.until(), 810);
        let mut data = Compound::new();
        data.insert(RECEIPT.into(), Tag::LongArray(vec![8, 805]));
        assert_eq!(receipt(&data, &l, 805), None);
        data.insert(RECEIPT.into(), Tag::LongArray(vec![9, 799]));
        assert_eq!(receipt(&data, &l, 805), None);
        data.insert(RECEIPT.into(), Tag::LongArray(vec![9, 808]));
        assert_eq!(receipt(&data, &l, 805), None);
        assert_eq!(receipt(&data, &l, 808), Some(808));
        l.last = receipt(&data, &l, 808);
        assert_eq!(l.until(), 868);
        // No successful transfer for well over 60 ticks: a continuously
        // aligned actor still keeps the capability, but cannot block movement.
        let sync = l.pair.clone();
        for tick in 809..1000 { l.refreshed(tick, sync.clone()); }
        assert!(!l.holding);
        assert!(l.alive(999));
        assert!(l.alive(1000));
        assert!(!l.alive(1001));
        assert!(!l.alive(998));
        // A newly committed transfer can hold a genuinely departing actor again.
        l.last = Some(999);
        l.refreshed(1000, sync);
        assert!(l.holding);
    }
}
