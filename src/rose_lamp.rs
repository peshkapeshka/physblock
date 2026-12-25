//! Create 6.0.10 (MIT): RoseQuartzLampBlock, AllBlocks.ROSE_QUARTZ_LAMP.
//! Horizon separates mutable block ticks and world-wide neighbor notifications.
use super::*;
use crate::kinetics::{block_of, prop};
use mod_api::{
    BlockPart, BlockUpdateFlags, InteractionResult, ItemPart, LevelHost, LevelTicksHost,
    LevelWriteHost, NeighbourUpdate, RandomSource, SoundSource,
};
use std::collections::{BTreeSet, HashSet, VecDeque};

pub(crate) const ID: &str = "create:rose_quartz_lamp";
const DIRS: [IVec3; 6] = [
    IVec3::NEG_Y,
    IVec3::Y,
    IVec3::NEG_Z,
    IVec3::Z,
    IVec3::NEG_X,
    IVec3::X,
];
type Cell = (String, [i32; 3]);
static ACTIVATE: std::sync::LazyLock<Mutex<HashSet<Cell>>> =
    std::sync::LazyLock::new(|| Mutex::new(HashSet::new()));
static NOTIFY: std::sync::LazyLock<Mutex<BTreeSet<Cell>>> =
    std::sync::LazyLock::new(|| Mutex::new(BTreeSet::new()));
struct Lamp;

pub(crate) fn register(r: &mut dyn Registrar) {
    let b = r.block_key(ID);
    r.block_part(b, Lamp);
    let i = r.item_key(ID);
    r.item_part(i, Lamp);
}
fn f(s: &str, k: &str) -> bool {
    prop(s, k) == Some("true")
}
fn field(s: &str, k: &str, v: bool) -> String {
    plotsrv::with_prop(s, k, if v { "true" } else { "false" })
}
fn cluster(p: IVec3, mut other: impl FnMut(IVec3) -> bool) -> Vec<IVec3> {
    let mut front = VecDeque::from([p]);
    let mut seen = HashSet::from([p]);
    let mut lamps = Vec::new();
    while let Some(q) = front.pop_front() {
        for d in DIRS {
            let qq = q + d;
            if (qq - p).abs().element_sum() > 16 || !seen.insert(qq) || !other(qq) {
                continue;
            }
            lamps.push(qq);
            front.push_back(qq);
        }
    }
    lamps
}
fn strength(p: IVec3, d: IVec3, mut material: impl FnMut(IVec3) -> (bool, bool)) -> i32 {
    for i in 0..15 {
        let (lamp, active) = material(p + d * i);
        if !lamp {
            return 0;
        }
        if active {
            return 15 - i;
        }
    }
    0
}
fn lstate(l: &dyn LevelHost, p: IVec3) -> String {
    l.block_state(p.to_array())
        .and_then(|b| l.state_string(b))
        .unwrap_or_default()
}
/// Horizon's face points from the source TO the reader. NeoForge's getSignal
/// uses the opposite convention: the comparator's column extends away from it.
fn signal(p: IVec3, face: IVec3, direct: bool, read: impl Fn(IVec3) -> String) -> i32 {
    if direct {
        return 0;
    }
    match block_of(&read(p + face)) {
        ID => 0,
        "minecraft:comparator" => strength(p, -face, |q| {
            let s = read(q);
            (block_of(&s) == ID, f(&s, "powering"))
        }),
        _ => {
            if f(&read(p), "powering") {
                15
            } else {
                0
            }
        }
    }
}
fn set(l: &mut dyn LevelWriteHost, p: [i32; 3], s: &str) {
    if let Some(st) = l.block_state_id(s) {
        l.set_block(p, st, BlockUpdateFlags::CLIENTS);
    }
}
fn send_notice(dim: &str, pos: [i32; 3]) {
    NOTIFY.lock().unwrap_or_else(|e| e.into_inner()).insert((dim.to_owned(), pos));
}
fn schedule(l: &mut dyn LevelWriteHost, dim: &str, p: [i32; 3]) {
    if let Some(b) = l.block_state(p) {
        ACTIVATE
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert((dim.to_owned(), p));
        l.schedule_block_tick(p, b.block(), 1);
    }
}
pub(crate) fn flush(h: &mut dyn ServerHost, l: LevelRef) {
    let Some(dim) = l.dimension().id(&*h) else {
        return;
    };
    let mut lock = NOTIFY.lock().unwrap_or_else(|e| e.into_inner());
    let work: Vec<_> = lock
        .iter()
        .filter(|(d, _)| d == &dim)
        .map(|(_, p)| *p)
        .collect();
    lock.retain(|(d, _)| d != &dim);
    drop(lock);
    for pos in work {
        if let Some(st) = l.block_state(&*h, pos)
            && h.block_state_string(st).is_some_and(|s| block_of(&s) == ID)
        {
            let _ = l.update_neighbors(h, pos, st, NeighbourUpdate::Neighbours);
        }
    }
}

pub(crate) fn wrench(
    h: &mut dyn ServerHost,
    l: LevelRef,
    pos: [i32; 3],
    s: &str,
    shift: bool,
) -> Option<InteractionResult> {
    if shift || block_of(s) != ID {
        return None;
    }
    let next = h.block_state_id(&field(s, "powering", !f(s, "powering")))?;
    l.set_block(
        h,
        pos,
        next,
        BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS,
    )
    .ok()?;
    for q in cluster(IVec3::from_array(pos), |p| {
        block_of(&transport::state_at(&*h, l, p)) == ID
    }) {
        if let Some(st) = l.block_state(&*h, q.to_array()) {
            let _ = l.update_neighbors(h, q.to_array(), st, NeighbourUpdate::Neighbours);
        }
    }
    let pitch = l
        .random(&*h)
        .map(|mut r| {
            let x = r.next_float();
            l.set_random(h, r);
            0.5 + x
        })
        .unwrap_or(1.);
    let _ = l.play_sound(
        h,
        "create:wrench_rotate",
        (IVec3::from_array(pos).as_dvec3() + 0.5).to_array(),
        SoundSource::Blocks,
        1.,
        pitch,
    );
    Some(InteractionResult::SuccessServer)
}
#[mod_api::horizon_part]
impl BlockPart for Lamp {
    fn is_signal_source(&self, _l: &dyn LevelHost, e: &mut mod_api::IsSignalSourceEvent) {
        e.source = true;
    }
    fn should_check_weak_power(
        &self,
        _l: &dyn LevelHost,
        e: &mut mod_api::ShouldCheckWeakPowerEvent,
    ) {
        e.check = false;
    }
    fn block_signal(&self, l: &dyn LevelHost, e: &mut mod_api::BlockSignalEvent) {
        let p = IVec3::new(e.pos.x, e.pos.y, e.pos.z);
        let face = IVec3::from_array(e.face.normal());
        e.signal = signal(p, face, e.direct, |q| lstate(l, q));
    }
    fn neighbor_changed(&self, l: &mut dyn LevelTicksHost, e: &mut mod_api::NeighborChangedEvent) {
        let p = [e.pos.x, e.pos.y, e.pos.z];
        l.schedule_block_tick(p, e.state.block(), 1);
    }
    fn tick_block(&self, l: &mut dyn LevelWriteHost, e: &mut mod_api::TickBlockEvent) -> Flow {
        let dim = e.dimension.key().id();
        let p = [e.pos.x, e.pos.y, e.pos.z];
        let pending = ACTIVATE
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&(dim.to_owned(), p));
        let Some(mut s) = l.state_string(e.state) else {
            return Flow::Cancel;
        };
        if pending || f(&s, "activate") {
            let a = f(&s, "activate");
            if a || f(&s, "powering") {
                s = field(&field(&s, "activate", false), "powering", a);
                set(l, p, &s);
            }
            send_notice(dim, p);
        }
        let powered = l.has_neighbor_signal(p);
        if powered == f(&s, "powered") {
            return Flow::Cancel;
        }
        if !powered {
            set(l, p, &field(&s, "powered", false));
            return Flow::Cancel;
        }
        for q in cluster(IVec3::from_array(p), |q| block_of(&lstate(l, q)) == ID) {
            let n = lstate(l, q);
            set(l, q.to_array(), &field(&n, "powering", false));
            schedule(l, dim, q.to_array());
        }
        set(
            l,
            p,
            &field(
                &field(&field(&s, "powered", true), "powering", true),
                "activate",
                true,
            ),
        );
        send_notice(dim, p);
        schedule(l, dim, p);
        Flow::Cancel
    }
}
#[mod_api::horizon_part]
impl ItemPart for Lamp {
    fn on_block_placed_by(
        &self,
        h: &mut dyn ServerHost,
        e: &mut mod_api::OnBlockPlacedByEvent<'_>,
    ) {
        let Some(p) = e.placer else { return };
        let Some(l) = p.entity().level(&*h) else {
            return;
        };
        let Some(s) = h.block_state_string(e.state) else {
            return;
        };
        if l.best_neighbor_signal(&*h, e.pos).unwrap_or(0) > 0
            && let Some(st) = h.block_state_id(&field(&s, "powered", true))
        {
            let _ = l.set_block(h, e.pos, st, BlockUpdateFlags::CLIENTS);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn horizon_face_points_towards_adjacent_reader() {
        let q = IVec3::ZERO;
        let read = |p: IVec3| {
            if p == IVec3::X {
                "minecraft:comparator".into()
            } else if p == IVec3::NEG_Z || p.y == 0 && p.z == 0 && (-4..=0).contains(&p.x) {
                format!("{ID}[powering={}]", p.x == -4)
            } else {
                "minecraft:air".into()
            }
        };
        // Comparator sees the lit end four blocks BEHIND the querying lamp.
        assert_eq!(signal(q, IVec3::X, false, read), 11);
        let lit = |p| {
            if p == q {
                format!("{ID}[powering=true]")
            } else {
                read(p)
            }
        };
        // Lamps do not power one another, even when an unrelated side is open.
        assert_eq!(signal(q, IVec3::NEG_Z, false, lit), 0);
        assert_eq!(signal(q, IVec3::Z, false, lit), 15);
        assert_eq!(signal(q, IVec3::Z, true, lit), 0);
    }
    #[test]
    fn analogue_output_counts_away_from_the_comparator_only() {
        for offset in 0..16 {
            assert_eq!(
                strength(IVec3::ZERO, IVec3::X, |p| (p.x < 16, p.x == offset)),
                (15 - offset).max(0)
            );
        }
        assert_eq!(strength(IVec3::ZERO, IVec3::X, |p| (p.x != 1, p.x == 2)), 0);
    }
    #[test]
    fn cluster_skips_origin_and_stops_at_16_manhattan() {
        let c = cluster(IVec3::ZERO, |p| p.y == 0 && p.z == 0);
        assert_eq!(c.len(), 32);
        assert!(!c.contains(&IVec3::ZERO));
        assert!(c.contains(&(IVec3::X * 16)) && !c.contains(&(IVec3::X * 17)));
    }
}
