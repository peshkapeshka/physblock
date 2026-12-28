//! Horizon crash consistency for the Create assembly operation. The world
//! refuses some block writes independently of NBT transactions. A fsynced
//! intent is therefore written before any source or destination is mutated.
//! We publish neither copy while a transfer is dirty, retry only journalled
//! cells, and remove the record only after a waiting world save.
use super::assemble::{self, Block};
use super::*;
use mod_api::wire::{Reader, Writer};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
};
const MAX_FILE: u64 = 32 * 1024 * 1024;
const MAX_ROWS: usize = 80_000;
const MAX_RECOVERY_CHUNKS: usize = 128;
static TICKETS: OnceLock<mod_api::TicketController> = OnceLock::new();
pub(super) fn register(r: &mut dyn Registrar) {
    let _ = TICKETS.set(r.register_ticket_controller("train_recovery", true));
}
fn chunks(cells: &HashSet<IVec3>) -> HashSet<[i32; 2]> {
    cells
        .iter()
        .map(|p| [p.x.div_euclid(16), p.z.div_euclid(16)])
        .collect()
}
fn force(h: &mut dyn ServerHost, l: LevelRef, j: &Journal, on: bool) {
    let Some(&ctl) = TICKETS.get() else { return };
    for p in chunks(&j.cells) {
        if let Some(c) = l.chunk_ref(h, p) {
            let _ = c.set_mod_forced(h, ctl, mod_api::TicketOwner::Entity(j.train.id), on, false);
        }
    }
}
pub(crate) fn validate_tickets(h: &mut dyn ServerHost, e: &mut mod_api::ValidateTicketsEvent<'_>) {
    if TICKETS.get() != Some(&e.controller) {
        return;
    }
    let owner = match load(h, e.dimension) {
        State::Ready(Some(j)) => Some(j.train.id),
        _ => None,
    };
    let stale: Vec<_> = e
        .validation
        .entity_tickets()
        .into_iter()
        .map(|(id, _)| id)
        .filter(|u| Some(*u) != owner)
        .collect();
    for id in stale {
        e.validation.remove_entity_tickets(id);
    }
}
enum Stage {
    Replay,
    Flush,
}
#[derive(Default)]
struct Receipt {
    requested_at: Option<u64>,
    open: bool,
    seen: bool,
}
impl Receipt {
    fn request(&mut self, tick: u64) -> bool {
        if self
            .requested_at
            .is_some_and(|last| tick.saturating_sub(last) < 20)
        {
            return false;
        }
        self.requested_at = Some(tick);
        self.open = true;
        self.seen = false;
        true
    }
    fn level_saved(&mut self) {
        if self.open {
            self.seen = true;
        }
    }
    fn background_save(&mut self) {
        self.seen = false;
    }
    fn finish_window(&mut self) -> bool {
        self.open = false;
        std::mem::take(&mut self.seen)
    }
}

struct Journal {
    path: PathBuf,
    root: PathBuf,
    dim: String,
    committed: bool,
    assembly: bool,
    request: Option<(u128, IVec3)>,
    before: Vec<Block>,
    after: Vec<Block>,
    train: Train,
    phase: Stage,
    receipt: Receipt,
    cells: HashSet<IVec3>,
}
enum State {
    Ready(Option<Journal>),
    Refused,
}
static ACTIVE: LazyLock<Mutex<HashMap<String, State>>> = LazyLock::new(Default::default);
fn map() -> std::sync::MutexGuard<'static, HashMap<String, State>> {
    ACTIVE.lock().unwrap_or_else(|e| e.into_inner())
}
fn path(root: &Path, dim: &str) -> PathBuf {
    root.join("physblock").join("train-transfers").join(format!(
        "{}.pending",
        dim.as_bytes()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>()
    ))
}
pub(super) fn as_tag(h: &dyn Host, b: &Block) -> Option<Tag> {
    let mut n = Compound::new();
    n.insert("P".into(), Tag::IntArray(b.p.to_array().to_vec()));
    n.insert(
        "State".into(),
        Tag::String(h.block_state_string(b.state)?.as_str().into()),
    );
    if let Some(c) = &b.nbt {
        n.insert("Data".into(), Tag::Compound(c.clone()));
    }
    Some(Tag::Compound(n))
}
fn rows(c: &Compound, h: &dyn Host, key: &str) -> Option<Vec<Block>> {
    rows_of(c.get(&key.into())?, h)
}
pub(super) fn rows_of(t: &Tag, h: &dyn Host) -> Option<Vec<Block>> {
    let Tag::List(v) = t else {
        return None;
    };
    if v.is_empty() || v.len() > MAX_ROWS {
        return None;
    }
    v.iter()
        .map(|t| {
            let Tag::Compound(n) = t else { return None };
            let Tag::IntArray(p) = n.get(&"P".into())? else {
                return None;
            };
            let p = IVec3::from_array(p.as_slice().try_into().ok()?);
            if p.as_i64vec3().abs().max_element() > 30_000_000 {
                return None;
            }
            let Tag::String(st) = n.get(&"State".into())? else {
                return None;
            };
            let state = h.block_state_id(&st.to_string_lossy())?;
            let nbt = match n.get(&"Data".into()) {
                Some(Tag::Compound(c)) => Some(c.clone()),
                None => None,
                _ => return None,
            };
            Some(Block { p, state, nbt })
        })
        .collect()
}
fn encode(h: &dyn Host, j: &Journal) -> Option<Vec<u8>> {
    let mut n = Compound::new();
    n.insert("Version".into(), Tag::Int(1));
    n.insert("Commit".into(), Tag::Byte(j.committed as i8));
    n.insert("Assembly".into(), Tag::Byte(j.assembly as i8));
    if let Some((player, at)) = j.request {
        n.insert("Requester".into(), crate::stocklink::uuid_tag(player));
        n.insert("StationBlock".into(), Tag::IntArray(at.to_array().to_vec()));
    }
    n.insert("Level".into(), Tag::String(j.dim.as_str().into()));
    n.insert(
        "Train".into(),
        Tag::Compound(persist::encode(&BTreeMap::from([(
            j.train.id,
            j.train.clone(),
        )]))),
    );
    n.insert(
        "Before".into(),
        Tag::List(
            j.before
                .iter()
                .map(|b| as_tag(h, b))
                .collect::<Option<_>>()?,
        ),
    );
    n.insert(
        "After".into(),
        Tag::List(
            j.after
                .iter()
                .map(|b| as_tag(h, b))
                .collect::<Option<_>>()?,
        ),
    );
    seal(&Tag::Compound(n))
}
fn seal(t: &Tag) -> Option<Vec<u8>> {
    let mut w = Writer::new();
    w.limit(MAX_FILE as usize - 8);
    w.put(t);
    if w.error().is_some() {
        return None;
    }
    let mut b = w.into_bytes();
    let sum = checksum(&b);
    b.extend_from_slice(&sum.to_le_bytes());
    Some(b)
}
fn checksum(b: &[u8]) -> u64 {
    b.iter().fold(0xcbf29ce484222325u64, |a, &b| {
        (a ^ u64::from(b)).wrapping_mul(0x00000100000001B3)
    })
}
fn decode_wire(bytes: &[u8]) -> Option<Tag> {
    let n = bytes.len().checked_sub(8)?;
    let (data, expected) = bytes.split_at(n);
    if checksum(data) != u64::from_le_bytes(expected.try_into().ok()?) {
        return None;
    }
    Reader::decode::<Tag>(data).ok()
}
fn decode(h: &dyn Host, root: PathBuf, dim: &str, bytes: &[u8]) -> Option<Journal> {
    let Tag::Compound(c) = decode_wire(bytes)? else {
        return None;
    };
    if c.get(&"Version".into()) != Some(&Tag::Int(1)) {
        return None;
    }
    let Tag::String(level) = c.get(&"Level".into())? else {
        return None;
    };
    if level.to_string_lossy() != dim {
        return None;
    }
    let Tag::Compound(n) = c.get(&"Train".into())? else {
        return None;
    };
    let mut t = persist::decode(n)?;
    if t.len() != 1 {
        return None;
    }
    let train = t.pop_first()?.1;
    let before = rows(&c, h, "Before")?;
    let after = rows(&c, h, "After")?;
    let cells = before.iter().map(|b| b.p).collect::<HashSet<_>>();
    if chunks(&cells).len() > MAX_RECOVERY_CHUNKS
        || before.len() != after.len()
        || cells.len() != before.len()
        || before.iter().zip(&after).any(|(a, b)| a.p != b.p)
    {
        return None;
    }
    let assembly = c.get(&"Assembly".into()) == Some(&Tag::Byte(1));
    let committed = c.get(&"Commit".into()) == Some(&Tag::Byte(1));
    let request = match (
        crate::stocklink::uuid_from(c.get(&"Requester".into())),
        c.get(&"StationBlock".into()),
    ) {
        (Some(player), Some(Tag::IntArray(p))) => {
            let at = IVec3::from_array(p.as_slice().try_into().ok()?);
            if at.as_i64vec3().abs().max_element() > 30_000_000 {
                return None;
            }
            Some((player, at))
        }
        _ => None,
    };
    Some(Journal {
        path: path(&root, dim),
        root,
        dim: dim.into(),
        committed,
        assembly,
        request,
        before,
        after,
        train,
        phase: Stage::Replay,
        receipt: Receipt::default(),
        cells,
    })
}
fn write(h: &dyn Host, j: &Journal) -> bool {
    encode(h, j).is_some_and(|bytes| write_bytes(&j.root, &j.path, &bytes))
}
/// Записать тег с контрольной суммой; true — он уже на диске.
pub(super) fn write_sealed(root: &Path, path: &Path, t: &Tag) -> bool {
    seal(t).is_some_and(|bytes| write_bytes(root, path, &bytes))
}
pub(super) fn read_sealed(path: &Path) -> Option<Tag> {
    let mut b = vec![];
    File::open(path).ok()?.take(MAX_FILE + 1).read_to_end(&mut b).ok()?;
    (b.len() <= MAX_FILE as usize).then(|| decode_wire(&b))?
}
/// Makes a rename in `dir` durable. Windows has no such call: a folder cannot be opened as a file
/// there, and NTFS writes renames to its own journal.
fn sync_dir(dir: &Path) -> std::io::Result<()> {
    if cfg!(windows) {
        return fs::metadata(dir).map(|_| ());
    }
    File::open(dir)?.sync_all()
}
fn write_bytes(root: &Path, path: &Path, bytes: &[u8]) -> bool {
    let Some(dir) = path.parent() else {
        return false;
    };
    if fs::create_dir_all(dir).is_err() {
        return false;
    }
    let temp = dir.join(format!("{:032x}.tmp", crate::stocklink::random_uuid()));
    let success = (|| -> std::io::Result<()> {
        let mut f = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        fs::rename(&temp, path)?;
        sync_dir(dir)?;
        if let Some(parent) = dir.parent() {
            sync_dir(parent)?;
        }
        sync_dir(root)
    })()
    .is_ok();
    if !success {
        let _ = fs::remove_file(temp);
    }
    success
}
fn load(h: &dyn ServerHost, dim: &str) -> State {
    let Some(root) = h.world_dir() else {
        return State::Refused;
    };
    let p = path(&root, dim);
    let f = match File::open(p) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return State::Ready(None),
        Err(_) => return State::Refused,
    };
    let mut b = vec![];
    if f.take(MAX_FILE + 1).read_to_end(&mut b).is_err() || b.len() > MAX_FILE as usize {
        return State::Refused;
    }
    match decode(h, root, dim, &b) {
        Some(j) => State::Ready(Some(j)),
        None => State::Refused,
    }
}
pub(super) fn begin(
    h: &dyn ServerHost,
    dim: &str,
    t: &Train,
    assembly: bool,
    request: Option<(u128, IVec3)>,
    before: Vec<Block>,
    after: Vec<Block>,
) -> bool {
    let Some(root) = h.world_dir() else {
        return false;
    };
    if !matches!(map().get(dim), Some(State::Ready(None))) {
        return false;
    }
    let cells = before.iter().map(|b| b.p).collect::<HashSet<_>>();
    if chunks(&cells).len() > MAX_RECOVERY_CHUNKS
        || before.len() != after.len()
        || cells.len() != before.len()
        || before.iter().zip(&after).any(|(a, b)| a.p != b.p)
    {
        return false;
    }
    let j = Journal {
        path: path(&root, dim),
        root,
        dim: dim.into(),
        committed: false,
        assembly,
        request,
        before,
        after,
        train: t.clone(),
        phase: Stage::Replay,
        receipt: Receipt::default(),
        cells,
    };
    let ok = !j.path.exists() && write(h, &j);
    // If rename arrived but fsync refused, still retain the file and fail closed.
    if ok || j.path.exists() {
        map().insert(dim.into(), State::Ready(Some(j)));
    }
    ok
}
pub(super) fn commit(h: &dyn Host, dim: &str) -> bool {
    let Some(State::Ready(Some(mut j))) = map().remove(dim) else {
        return false;
    };
    j.committed = true;
    let ok = write(h, &j);
    if ok {
        j.phase = Stage::Flush
    } else {
        j.committed = false;
    }
    map().insert(dim.into(), State::Ready(Some(j)));
    ok
}
fn owns_train(j: &Journal) -> bool {
    j.assembly == j.committed
}
fn install_ownership(h: &mut dyn ServerHost, dim: &str, w: &mut LevelWorld, j: &Journal) -> bool {
    // Remove only the live view, never discard the underlying storage in rollback.
    let ids: Vec<_> = w
        .subs
        .iter()
        .filter_map(|(&id, s)| (s.train == Some(j.train.id)).then_some(id))
        .collect();
    for id in ids {
        w.subs.remove(&id);
        w.scene.remove_body(id);
    }
    let mut t = j.train.clone();
    for c in &mut t.cars {
        c.body = None;
    }
    {
        let mut all = db();
        let Some(l) = all.get_mut(dim) else {
            return false;
        };
        if owns_train(j) {
            l.trains.insert(t.id, t);
        } else {
            l.trains.remove(&t.id);
        }
        l.saved_dirty = true;
    }
    persist::store(h, dim)
}
pub(super) fn ready(h: &mut dyn ServerHost, l: LevelRef, dim: &str, w: &mut LevelWorld) -> bool {
    if !map().contains_key(dim) {
        let v = load(h, dim);
        map().insert(dim.into(), v);
    }
    let Some(s) = map().remove(dim) else {
        return false;
    };
    match s {
        State::Ready(None) => {
            map().insert(dim.into(), State::Ready(None));
            true
        }
        State::Refused => {
            map().insert(dim.into(), State::Refused);
            false
        }
        State::Ready(Some(mut j)) => {
            if matches!(j.phase, Stage::Replay) {
                if w.tick % 40 == 1 {
                    force(h, l, &j, true);
                }
                if w.tick % 4 == 1 && j.cells.iter().all(|p| l.is_loaded(h, p.to_array())) {
                    let compatible = j
                        .before
                        .iter()
                        .zip(&j.after)
                        .all(|(a, b)| assemble::compatible(h, l, a, b));
                    if compatible
                        && assemble::restore(h, l, if j.committed { &j.after } else { &j.before })
                        && install_ownership(h, dim, w, &j)
                    {
                        j.phase = Stage::Flush;
                    }
                }
            }
            map().insert(dim.into(), State::Ready(Some(j)));
            false
        }
    }
}
/// Horizon 26.3's pinned native loop drains LevelRef::request_save with
/// save_level(true) *before* ServerTickStart. Open this window only after
/// ServerTickEnd (after idle close and other tick-driven save passes), then
/// consume the per-dimension receipt at the next Start. Normal autosaves and
/// pause saves call world_saved(false) and invalidate their level receipts.
pub(crate) fn server_tick(h: &mut dyn ServerHost, phase: mod_api::ServerTickPhase, tick: u64) {
    let Some(root) = h.world_dir() else { return };
    match phase {
        mod_api::ServerTickPhase::ServerTickEnd { .. } => {
            let ask: Vec<_> = map()
                .iter_mut()
                .filter_map(|(dim, s)| match s {
                    State::Ready(Some(j)) if j.root == root && matches!(j.phase, Stage::Flush) => {
                        j.receipt.request(tick).then(|| dim.clone())
                    }
                    _ => None,
                })
                .collect();
            for dim in ask {
                if !level_of(h, &dim).is_some_and(|l| l.request_save(h))
                    && let Some(State::Ready(Some(j))) = map().get_mut(&dim)
                {
                    j.receipt.finish_window();
                }
            }
        }
        mod_api::ServerTickPhase::ServerTickStart { .. } => {
            let ready: Vec<_> = map()
                .iter_mut()
                .filter_map(|(dim, s)| match s {
                    State::Ready(Some(j)) if j.root == root && matches!(j.phase, Stage::Flush) => {
                        j.receipt.finish_window().then(|| dim.clone())
                    }
                    _ => None,
                })
                .collect();
            finalize(h, ready);
        }
        _ => {}
    }
}
pub(crate) fn level_save(h: &dyn ServerHost, dim: &str) {
    let Some(root) = h.world_dir() else { return };
    if let Some(State::Ready(Some(j))) = map().get_mut(dim)
        && j.root == root
        && matches!(j.phase, Stage::Flush)
    {
        j.receipt.level_saved();
    }
}
pub(crate) fn world_saved(h: &mut dyn ServerHost, wait: bool) {
    let Some(root) = h.world_dir() else { return };
    let candidates: Vec<_> = map()
        .iter_mut()
        .filter_map(|(d, s)| match s {
            State::Ready(Some(j)) if j.root == root && matches!(j.phase, Stage::Flush) => {
                if wait {
                    Some(d.clone())
                } else {
                    j.receipt.background_save();
                    None
                }
            }
            _ => None,
        })
        .collect();
    finalize(h, candidates);
}
fn finalize(h: &mut dyn ServerHost, candidates: Vec<String>) {
    for dim in candidates {
        let Some(State::Ready(Some(j))) = map().remove(&dim) else {
            continue;
        };
        let removed = match fs::remove_file(&j.path) {
            Ok(()) => true,
            Err(e) => e.kind() == std::io::ErrorKind::NotFound,
        };
        let durable = removed
            && j.path
                .parent()
                .is_some_and(|dir| sync_dir(dir).is_ok());
        if !durable {
            map().insert(dim, State::Ready(Some(j)));
            continue;
        }
        if let Some(l) = level_of(h, &dim) {
            force(h, l, &j, false);
        }
        if !owns_train(&j) {
            for c in &j.train.cars {
                let hi = c
                    .cells
                    .iter()
                    .copied()
                    .reduce(IVec3::max)
                    .unwrap_or_default();
                let (lo, hi) = plotsrv::area(c.plot, IVec3::ZERO, hi);
                plotsrv::forceload(h, &dim, lo, hi, false);
                plot::free(&dim, c.plot);
            }
        }
        if !j.assembly
            && j.committed
            && let Some((player, at)) = j.request
        {
            queue_return(&dim, j.train.id, player, at);
        }
        if j.assembly && j.committed && AWARD.get().is_some() {
            // Exact built-ins whose Create movement behaviour breaks blocks:
            // Contraption.containsBlockBreakers, no decoration or item-only IDs.
            let with_breakers = j.after.iter().any(|b| {
                h.block_state_string(b.state).is_some_and(|s| {
                    matches!(
                        block_of(&s),
                        "create:mechanical_drill"
                            | "create:mechanical_saw"
                            | "create:mechanical_plough"
                            | "create:mechanical_harvester"
                            | "create:mechanical_roller"
                    )
                })
            });
            AWARDS
                .lock()
                .unwrap()
                .entry(dim.clone())
                .or_default()
                .push((j.train.owner, j.train.cars.len(), with_breakers));
        }
        map().insert(dim, State::Ready(None));
    }
}
type AssemblyAward = fn(&mut dyn ServerHost, LevelRef, &str, PlayerRef, usize, bool);
static AWARD: OnceLock<AssemblyAward> = OnceLock::new();
static AWARDS: LazyLock<Mutex<HashMap<String, Vec<(u128, usize, bool)>>>> =
    LazyLock::new(Default::default);
pub(crate) fn register_assembly_award(f: AssemblyAward) {
    let _ = AWARD.set(f);
}
pub(super) fn assembly_awards(h: &mut dyn ServerHost, l: LevelRef, dim: &str) {
    let work = AWARDS.lock().unwrap().remove(dim);
    if let Some(award) = AWARD.get() {
        for (owner, count, breakers) in work.into_iter().flatten() {
            if let Some(p) = h.player(owner).filter(|p| p.entity().level(h) == Some(l)) {
                award(h, l, dim, p, count, breakers);
            }
        }
    }
}
type ScheduleReturn = fn(&mut dyn ServerHost, LevelRef, &str, u128, Option<PlayerRef>, IVec3);
static RETURN: OnceLock<ScheduleReturn> = OnceLock::new();
static RETURNS: LazyLock<Mutex<HashMap<String, Vec<(u128, u128, IVec3)>>>> =
    LazyLock::new(Default::default);
pub(crate) fn register_schedule_return(f: ScheduleReturn) {
    let _ = RETURN.set(f);
}
fn queue_return(dim: &str, id: u128, player: u128, at: IVec3) {
    if RETURN.get().is_some() {
        RETURNS
            .lock()
            .unwrap()
            .entry(dim.into())
            .or_default()
            .push((id, player, at));
    }
}
pub(super) fn return_schedule(h: &mut dyn ServerHost, l: LevelRef, dim: &str) {
    let work = RETURNS.lock().unwrap().remove(dim);
    if let Some(f) = RETURN.get() {
        for (id, player, at) in work.into_iter().flatten() {
            let p = h.player(player).filter(|p| p.entity().level(h) == Some(l));
            f(h, l, dim, id, p, at);
        }
    }
}
pub(crate) fn guarded(dim: &str, p: IVec3) -> bool {
    match map().get(dim) {
        Some(State::Ready(Some(j))) => j.cells.contains(&p),
        _ => false,
    }
}
pub(super) fn frozen(dim: &str, id: u128) -> bool {
    match map().get(dim) {
        Some(State::Ready(Some(j))) => j.train.id == id,
        Some(State::Refused) => true,
        _ => false,
    }
}
pub(super) fn busy(dim: &str) -> bool {
    matches!(map().get(dim), Some(State::Ready(Some(_)) | State::Refused))
}
pub(super) fn unload(dim: &str) {
    map().remove(dim);
    RETURNS.lock().unwrap().remove(dim);
    AWARDS.lock().unwrap().remove(dim);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn level_save_receipt_requires_a_requested_and_non_background_save() {
        let mut r = Receipt::default();
        r.level_saved();
        assert!(!r.finish_window());
        assert!(r.request(10));
        r.level_saved();
        r.background_save();
        assert!(!r.finish_window());
        assert!(!r.request(29));
        assert!(r.request(30));
        r.level_saved();
        assert!(r.finish_window());
        r.level_saved();
        assert!(!r.finish_window());
    }
    #[test]
    fn disk_checksum_rejects_torn_or_changed_intent() {
        let mut w = Writer::new();
        w.put(&Tag::String("Create recovery 🧱".into()));
        let mut b = w.into_bytes();
        let n = checksum(&b);
        b.extend_from_slice(&n.to_le_bytes());
        assert_eq!(
            decode_wire(&b),
            Some(Tag::String("Create recovery 🧱".into()))
        );
        assert!(decode_wire(&b[..b.len() - 1]).is_none());
        b[2] ^= 4;
        assert!(decode_wire(&b).is_none());
    }
    #[test]
    fn recovery_ownership_is_single_for_every_phase() {
        for (assembly, committed, expect) in [
            (true, false, false),
            (true, true, true),
            (false, false, true),
            (false, true, false),
        ] {
            let (g, t) = crate::railway::train::tests::fixtures();
            drop(g);
            let r = Journal {
                path: PathBuf::new(),
                root: PathBuf::new(),
                dim: "minecraft:overworld".into(),
                committed,
                assembly,
                request: None,
                before: vec![],
                after: vec![],
                train: t,
                phase: Stage::Replay,
                receipt: Receipt::default(),
                cells: HashSet::new(),
            };
            assert_eq!(owns_train(&r), expect);
        }
    }
    #[test]
    fn tickets_are_deduplicated_on_chunk_boundaries() {
        let a = HashSet::from([
            IVec3::new(-1, 4, -1),
            IVec3::new(-2, 5, -4),
            IVec3::new(-17, 6, -16),
            IVec3::new(0, 5, 0),
        ]);
        assert_eq!(chunks(&a), HashSet::from([[-1, -1], [-2, -1], [0, 0]]));
    }
}
