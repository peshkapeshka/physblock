//! Create (MIT): StationBlockEntity.assemble/tryDisassembleTrain,
//! CarriageContraption.capture/searchMovedStructure. Two-phase world→plot move:
//! reserve and load destination first, then copy and check all block data; no
//! source is removed until the real destination is verified.
use super::*;
use crate::create::GlueBox;
use crate::transport::state_at;
const DEADLINE: u64 = 200;
use super::cells::EXTENT;
#[derive(Clone, Debug)]
pub(super) struct Block {
    pub p: IVec3,
    pub state: BlockState,
    pub nbt: Option<Compound>,
}
/// Отказ нашего переноса, которому в Create нет своей причины.
fn fail(h: &mut dyn ServerHost, p: PlayerRef) {
    let _ = p.action_bar(h, mod_api::Text::translate("create.station.failed", vec![]));
}
/// `AssemblyException` станции и `failedCarriageIndex` (-1 — не вагон).
#[derive(Clone, Debug, PartialEq)]
pub(in crate::railway) struct Fault {
    pub carriage: i32,
    /// Ключ без `create.`; пустой — отказ без причины Create.
    pub key: String,
    pub args: Vec<String>,
}
impl Fault {
    fn at(carriage: usize, key: &str, args: &[String]) -> Self {
        Self { carriage: carriage as i32, key: format!("train_assembly.{key}"), args: args.to_vec() }
    }
    /// Ошибка общего поиска постройки (`exception::error`).
    pub fn search(carriage: usize, e: &str) -> Self {
        let Some((key, args)) = crate::exception::parts(e) else { return Self::silent() };
        Self { carriage: carriage as i32, key: format!("gui.assembly.exception.{key}"), args }
    }
    fn too_large(carriage: usize) -> Self {
        Self { carriage: carriage as i32, key: "gui.assembly.exception.structureTooLarge".into(), args: vec![MAX_TRAIN_BLOCKS.to_string()] }
    }
    fn silent() -> Self {
        Self { carriage: -1, key: String::new(), args: vec![] }
    }
    fn stored(&self) -> String {
        let mut s = format!("{}{SEP}{}", self.carriage, self.key);
        for a in &self.args {
            s.push(SEP);
            s.push_str(a);
        }
        s
    }
    pub fn read(s: &str) -> Option<Self> {
        let mut p = s.split(SEP);
        let carriage = p.next()?.parse().ok()?;
        let key = p.next().filter(|k| !k.is_empty())?.to_owned();
        Some(Self { carriage, key, args: p.map(str::to_owned).collect() })
    }
}
impl From<&str> for Fault {
    fn from(key: &str) -> Self {
        Self { carriage: -1, key: format!("train_assembly.{key}"), args: vec![] }
    }
}
const SEP: char = '\u{1f}';
pub(super) const FAULT: &str = "PbAssemblyFault";
const LAST_NAME: &str = "PbLastTrainName";
fn text_of(h: &dyn Host, l: LevelRef, at: IVec3, key: &str) -> String {
    match h.block_entity(l, at.to_array()).and_then(|b| b.data(h)).as_ref().and_then(|d| d.get(&key.into())) {
        Some(Tag::String(s)) => s.to_string_lossy(),
        _ => String::new(),
    }
}
fn set_text(h: &mut dyn ServerHost, l: LevelRef, at: IVec3, key: &str, text: &str) {
    if text_of(h, l, at, key) == text {
        return;
    }
    let mut c = Compound::new();
    c.insert(key.into(), Tag::String(text.into()));
    if h.block_entity(l, at.to_array()).is_some_and(|b| b.merge_data(h, c).is_ok()) {
        h.block_entity_sync(at.to_array());
    }
}
pub(in crate::railway) fn show_fault(h: &mut dyn ServerHost, l: LevelRef, at: IVec3, f: &Fault) {
    set_text(h, l, at, FAULT, &f.stored());
}
/// `lastDisassembledTrainName`: the old one, `name` takes its place.
pub(in crate::railway) fn swap_name(h: &mut dyn ServerHost, l: LevelRef, at: IVec3, name: &str) -> String {
    let old = text_of(h, l, at, LAST_NAME);
    set_text(h, l, at, LAST_NAME, name);
    old
}
/// `StationBlockEntity.clearException`.
pub(in crate::railway) fn clear_fault(h: &mut dyn ServerHost, l: LevelRef, at: IVec3) {
    set_text(h, l, at, FAULT, "");
}
pub(super) fn source(h: &dyn Host, l: LevelRef, p: IVec3) -> Option<Block> {
    if !l.is_loaded(h, p.to_array()) {
        return None;
    }
    let state = l.block_state(h, p.to_array())?;
    let nbt = if h.block_states().has_block_entity(state) == Some(true)
        || h.block_entity(l, p.to_array()).is_some()
    {
        Some(h.block_entity(l, p.to_array())?.data(h)?)
    } else {
        None
    };
    Some(Block { p, state, nbt })
}
fn write_state(h: &mut dyn ServerHost, l: LevelRef, p: IVec3, state: BlockState) -> bool {
    let flags = BlockUpdateFlags::CLIENTS
        | BlockUpdateFlags::KNOWN_SHAPE
        | BlockUpdateFlags::SUPPRESS_DROPS
        | BlockUpdateFlags::SKIP_BLOCK_ENTITY_SIDE_EFFECTS;
    l.set_block(h, p.to_array(), state, flags).is_ok()
        && l.block_state(h, p.to_array()) == Some(state)
}
fn write_data(h: &mut dyn ServerHost, l: LevelRef, p: IVec3, nbt: Option<&Compound>) -> bool {
    let Some(data) = nbt else { return true };
    let Some(be) = h.block_entity(l, p.to_array()) else {
        return false;
    };
    be.replace_data(h, data.clone()).is_ok() && be.data(h).as_ref() == Some(data)
}
pub(super) fn restore(h: &mut dyn ServerHost, l: LevelRef, rows: &[Block]) -> bool {
    // Снять хрупкое, затем поставить опоры, затем хрупкое.
    let mut order: Vec<&Block> = rows.iter().collect();
    order.sort_by_cached_key(|b| {
        if crate::contraption::brittle_state(&*h, b.state) {
            2
        } else if l.block_state(&*h, b.p.to_array()).is_some_and(|s| crate::contraption::brittle_state(&*h, s)) {
            0
        } else {
            1
        }
    });
    order.iter()
        .fold(true, |ok, b| write_state(h, l, b.p, b.state) && ok)
        & rows
            .iter()
            .fold(true, |ok, b| write_data(h, l, b.p, b.nbt.as_ref()) && ok)
}
fn viewed(h: &dyn Host, l: LevelRef, p: IVec3) -> bool {
    h.block_entity(l, p.to_array())
        .and_then(|be| be.viewers(h))
        .is_some_and(|v| !v.is_empty())
}
pub(super) fn same(h: &dyn Host, l: LevelRef, x: &Block) -> bool {
    source(h, l, x.p).is_some_and(|b| b.state == x.state && b.nbt == x.nbt)
}

// Vanilla chests/barrels can be freshly placed but not yet have had their
// old Items written. Recognize only known empty carrier contents, not an NBT
// value containing anything custom, a lock, an unresolved loot table or items.
fn empty_initial(data: Option<&Compound>) -> bool {
    data.is_none_or(|d| {
        d.iter().all(|(k, v)| {
            k.to_string_lossy() == "Items" && matches!(v,Tag::List(items) if items.is_empty())
        })
    })
}
pub(super) fn compatible(h: &dyn Host, l: LevelRef, a: &Block, b: &Block) -> bool {
    let Some(now) = source(h, l, a.p) else {
        return false;
    };
    for expected in [a, b] {
        if now.state != expected.state {
            continue;
        }
        if now.nbt == expected.nbt {
            return true;
        }
        if empty_initial(now.nbt.as_ref())
            && matches!(
                block_id(h, now.state).as_str(),
                "minecraft:chest" | "minecraft:trapped_chest" | "minecraft:barrel"
            )
        {
            return true;
        }
    }
    false
}
struct Pending {
    player: u128,
    at: IVec3,
    start: u64,
    train: Train,
    source: Vec<Vec<Block>>,
    glue: Vec<GlueBox>,
}
#[derive(Clone, Copy)]
struct Request {
    player: u128,
    at: IVec3,
    disassemble: bool,
    /// Тиков ждёт сохранения мира после портала (`crossed`).
    waited: u8,
}
static REQUESTS: LazyLock<Mutex<HashMap<String, Request>>> = LazyLock::new(Default::default);
static PENDING: LazyLock<Mutex<HashMap<String, Pending>>> = LazyLock::new(Default::default);
pub(super) fn request(dim: &str, player: PlayerRef, at: IVec3, disassemble: bool) {
    REQUESTS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .entry(dim.into())
        .or_insert(Request {
            player: player.uuid(),
            at,
            disassemble,
            waited: 0,
        });
}
pub(super) fn unload(dim: &str) {
    REQUESTS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(dim);
    // Stages never contain copies between ticks. Plot occupancy remains recorded
    // if a last save/close raced readiness; the slots aren't recycled into live cargo.
    if let Some(s) = PENDING
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(dim)
    {
        for c in &s.train.cars {
            plot::free(dim, c.plot);
        }
    }
}
fn keys(c: &Carriage) -> (IVec3, IVec3) {
    let (lo, hi) = c.extent();
    plotsrv::area(c.plot, lo, hi)
}
fn reserve(h: &mut dyn ServerHost, l: LevelRef, dim: &str, t: &mut Train) {
    let shape = l.dimension_shape(h);
    let (min, max) = shape.map_or((-64, 320), |s| (s.min_y, s.min_y + s.height));
    for c in &mut t.cars {
        let hi = c
            .cells
            .iter()
            .copied()
            .reduce(IVec3::max)
            .unwrap_or_default();
        c.plot = plot::base(
            dim,
            crate::stocklink::random_uuid() as u64,
            IVec3::ZERO,
            hi,
            min,
            max,
        );
        let (lo, hi) = keys(c);
        plotsrv::forceload(h, dim, lo, hi, true);
    }
}
/// The hidden blocks of a train that no longer exists. False: its chunks are not loaded yet.
pub(super) fn clear(h: &mut dyn ServerHost, l: LevelRef, c: &Carriage, air: BlockState) -> bool {
    let (lo, hi) = keys(c);
    if !plotsrv::chunks_loaded(h, l, lo, hi) {
        return false;
    }
    let rows: Vec<_> = c.cells.iter().chain(&c.added)
        .map(|&p| Block { p: c.plot + p, state: air, nbt: None }).collect();
    restore(h, l, &rows);
    true
}
pub(super) fn wake(h: &mut dyn ServerHost, dim: &str, c: &Carriage) {
    let (lo, hi) = keys(c);
    plotsrv::forceload(h, dim, lo, hi, true);
}
pub(super) fn release(h: &mut dyn ServerHost, dim: &str, c: &Carriage) {
    let (lo, hi) = keys(c);
    plotsrv::forceload(h, dim, lo, hi, false);
    plot::free(dim, c.plot);
}

fn prepare(
    h: &mut dyn ServerHost,
    l: LevelRef,
    dim: &str,
    w: &LevelWorld,
    r: Request,
) -> Result<Pending, Fault> {
    let full = db()
        .get(dim)
        .is_none_or(|l| l.failed || l.trains.len() >= MAX_TRAINS);
    if full {
        return Err(Fault::silent());
    }
    if prop(&state_at(h, l, r.at), "assembling") != Some("true") {
        return Err(Fault::silent());
    }
    let stop = station::read_stop(h, l, r.at).ok_or_else(Fault::silent)?;
    if snapshots(dim).iter().any(|t| t.station == Some(stop.id)) {
        return Err(Fault::silent());
    }
    let area = station::area(h, l, &stop).ok_or_else(Fault::silent)?;
    if area.bogeys.first().copied() != Some(0) {
        return Err("frontmost_bogey_at_station".into());
    }
    if let Some(i) = area.bogeys.windows(2).position(|p| p[1] - p[0] < 3) {
        return Err(Fault { args: vec![(i + 1).to_string(), (i + 2).to_string()], ..Fault::from("bogeys_too_close") });
    }
    let endpoint = network::station_position(dim, stop.id).ok_or_else(Fault::silent)?;
    let graph = network::graph(dim, endpoint.graph).ok_or_else(Fault::silent)?;
    let glue = create::glue_boxes(h, dim);
    let busy: HashSet<_> = w
        .subs
        .values()
        .filter_map(|s| s.bearing.map(|b| b.0))
        .collect();
    let running = |p| busy.contains(&p);
    let search = crate::contraption::Search {
        host: h,
        level: l,
        glue: &glue,
        running: &running,
        loose: false, steady: crate::stabil::NONE
    };
    let start = area.start + IVec3::Y;
    let mounts: Vec<_> = area.bogeys.iter().map(|i| start + area.dir * *i).collect();
    let mut actual = HashSet::new();
    let mut rows = vec![];
    let mut cars = vec![];
    let mut used = vec![];
    let mut k = 0;

    let mut backward = false;
    let mut forward = false;
    while k < mounts.len() {
        let n = cars.len() + 1;
        let main = mounts[k];
        // Bogey attachment is along the track and above it. Seed the bogey itself
        // so actual super glue and chassis traversal can include attached structures.
        let (cells, used_here) = search
            .collect(&[main], &mut HashSet::new(), None)
            .map_err(|e| Fault::search(n, &e))?;
        if cells.len() <= 1 {
            return Err(Fault { args: vec![(k + 1).to_string()], ..Fault::from("nothing_attached") });
        }
        if cells.len() > MAX_TRAIN_BLOCKS || cars.len() + w.subs.len() >= MAX_BODIES {
            return Err(Fault::too_large(n));
        }
        let mut bogeys = vec![];
        let mut sideways = false;
        let mut min = IVec3::MAX;
        let mut max = IVec3::MIN;
        let mut snapshot = vec![];
        for &p in &cells {
            if !actual.insert(p) {
                return Err(Fault::at(n, "not_connected_in_order", &[]));
            }
            let s = search.state(p);
            match block_of(&s) {
                station::SMALL | station::LARGE => bogeys.push(p),
                controls::ID => {
                    let f = prop(&s, "facing").and_then(crate::plotsrv::direction_named).unwrap_or(IVec3::Y);
                    sideways |= f.dot(area.dir) == 0;
                    forward |= f == area.dir;
                    backward |= f == -area.dir;
                }
                id @ (crate::railway::ID | station::ID) => return Err(Fault::search(n, &crate::exception::unmovable(p, id))),
                _ => {}
            }
            min = min.min(p);
            max = max.max(p);
            snapshot.push(source(h, l, p).ok_or_else(|| Fault::search(n, &crate::exception::unloaded(p)))?);
        }
        if (max - min).max_element() > EXTENT {
            return Err(Fault::too_large(n));
        }
        if bogeys.len() > 2 {
            return Err(Fault::at(n, "too_many_bogeys", &[bogeys.len().to_string()]));
        }
        if sideways {
            return Err(Fault::at(n, "sideways_controls", &[]));
        }
        bogeys.sort_by_key(|p| (*p - start).dot(area.dir));
        if bogeys.as_slice()
            != mounts
                .get(k..k + bogeys.len())
                .ok_or_else(|| Fault::at(n, "not_connected_in_order", &[]))?
            || bogeys.is_empty()
        {
            return Err(Fault::at(n, "not_connected_in_order", &[]));
        }
        let mut axles = vec![];
        for &bogey in &bogeys {
            let offset = f64::from((bogey - start).dot(area.dir));
            for d in [-offset, -offset - 2.] {
                let m = travel::walk(&graph, endpoint, d, 0, &[]).ok_or_else(Fault::silent)?;
                if (d - m.moved).abs() > 1e-6 {
                    return Err(Fault::silent());
                }
                let a = axle(&graph, m.end).ok_or_else(Fault::silent)?;
                let dest =
                    stop.target.as_dvec3() + DVec3::new(0.5, 0., 0.5) - area.dir.as_dvec3() * d;
                if a.contact.distance_squared(dest) > 1e-8 {
                    return Err(Fault::silent());
                }
                axles.push(a);
            }
        }
        used.extend(
            used_here
                .iter()
                .copied()
                .filter(|b| !used.contains(b))
                .collect::<Vec<_>>(),
        );
        let local_glue = used_here.iter().filter_map(|b| b.cropped(cells.iter().copied())).map(|b| [b.lo - min, b.hi - min]).collect();
        cars.push(Carriage {
            plot: IVec3::ZERO,
            cells: cells.iter().map(|p| *p - min).collect(),
            added: vec![],
            leased: None,
            bogeys: bogeys.iter().map(|p| *p - min).collect(),
            axles,
            origin: min.as_dvec3(),
            rotation: DQuat::IDENTITY,
            body: None,
            away: None,
            transit: None,
            hop: 0,
            glue: local_glue,
            travel: 0.,
        });
        rows.push(snapshot);
        k += bogeys.len();
    }
    if cars.is_empty() {
        return Err("no_bogeys".into());
    }
    if !forward {
        return Err("no_controls".into());
    }
    // `lastDisassembledTrainName`.
    let last = text_of(h, l, r.at, LAST_NAME);
    let mut t = Train {
        id: crate::stocklink::random_uuid(),
        owner: r.player,
        name: if last.is_empty() { super::UNNAMED.into() } else { last },
        front: area.dir,
        gaps: relocate::infer_gaps(&cars).ok_or_else(Fault::silent)?,
        cars,
        speed: 0.,
        speed_before_stall: None,
        throttle: 1.,
        station: Some(stop.id),
        destination: None,
        progress: None,
        manual_dock: None,
        look_ahead: None,
        route: vec![],
        trail: vec![],
        backwards: false,
        derailed: false,
        crashed: false,
        double_ended: backward,
        driver: None,
        horn: None,
        arrival: arrival::Arrival::default(),
        conductor: false,
        conductor_sides: [false; 2],
        seated: vec![],
        fuel: 0,
        passengers: 0,
        cargo: vec![],
        guest: Default::default(),
        epoch: 0,
    };
    if let Some(rear) = t.cars.last().and_then(|c| c.axles.last()) {
        t.trail = travel::route(&graph, rear.pos, endpoint, false)
            .map(|r| r.spans)
            .unwrap_or_default();
    }
    reserve(h, l, dim, &mut t);
    Ok(Pending {
        player: r.player,
        at: r.at,
        start: w.tick,
        train: t,
        source: rows,
        glue: used,
    })
}
/// Attach visible/interactive bodies to plots already owning the authenticated
/// carriage blocks. Not backed by orphan displays: saved Train owns its plots.
pub(super) fn adopt(h: &dyn ServerHost, l: LevelRef, w: &mut LevelWorld, t: &mut Train) -> bool {
    if w.subs.len() + t.cars.iter().filter(|c| c.body.is_none() && c.away.is_none()).count() > MAX_BODIES {
        return false;
    }
    for c in &mut t.cars {
        if c.body.is_some_and(|b| w.subs.contains_key(&b))
            || c.away.is_some()
            || c.transit.as_ref().is_some_and(|t| !t.installed)
        {
            continue;
        }
        let (lo, hi) = keys(c);
        if !plotsrv::chunks_loaded(h, l, lo, hi) {
            continue;
        }
        let base=c.plot;
        restore_body(w,t.id,c,|p| cell_spec(h,l,base,p));
    }
    t.cars
        .iter()
        .all(|c| c.body.is_some_and(|b| w.subs.contains_key(&b)))
}

pub(super) fn cell_spec(h: &dyn ServerHost, l: LevelRef, base: IVec3, p: IVec3) -> Option<(BlockSpec, BlockState)> {
    let at = base + p;
    let state = l.block_state(h, at.to_array())?;
    let name = block_id(h,state);
    (!is_air(&name)).then(|| (BlockSpec {
        local: p,
        boxes: block_boxes(h,l,at),
        material: crate::weights::of(h, state),
    },state))
}

/// Both reload and the round-trip fixture walk the complete manifest and
/// build exactly one track-driven body. Missing native blocks fail closed.
pub(super) fn restore_body(
    w: &mut LevelWorld, train: u128, c: &mut Carriage,
    mut read: impl FnMut(IVec3) -> Option<(BlockSpec, BlockState)>,
) -> Option<u64> {
    let mut specs = Vec::with_capacity(c.cells.len());
    let mut visuals = Vec::with_capacity(c.cells.len());
    for &local in &c.cells {
        let (spec,state) = read(local)?;
        if spec.local != local { return None; }
        specs.push(spec);
        visuals.push(Visual {local,state,uid:0,display:None,slide:None,light:None});
    }
    let id=w.scene.add_body(&specs,c.origin,c.rotation,DVec3::ZERO,DVec3::ZERO)?;
    w.scene.set_track_driven(id);
    let Some(pose) = w.scene.pose(id) else {
        w.scene.remove_body(id);
        return None;
    };
    let mut sub=SubLevel::new(visuals,pose.com_local);
    sub.plot=Some(c.plot);
    sub.plot_ready=true;
    sub.train=Some(train);
    w.subs.insert(id,sub);
    c.body=Some(id);
    Some(id)
}

/// Use the very same set during disassembly as during reload: no bounding-box
/// sweep and no extra copy of an unknown plot block.
pub(super) fn disassembly_positions(c: &Carriage, pose: &BodyPose) -> impl Iterator<Item=(IVec3,IVec3)> {
    c.cells.iter().copied().map(move |p| (
        c.plot+p, pose.to_world(p.as_dvec3()+0.5).floor().as_ivec3()
    ))
}

fn finish(
    h: &mut dyn ServerHost,
    l: LevelRef,
    dim: &str,
    _w: &mut LevelWorld,
    s: &mut Pending,
) -> Result<(), ()> {
    if s.source
        .iter()
        .flatten()
        .any(|b| !same(h, l, b) || viewed(h, l, b.p))
    {
        return Err(());
    }
    let Some(endpoint) = s
        .train
        .station
        .and_then(|id| network::station_position(dim, id))
    else {
        return Err(());
    };
    if s.train
        .cars
        .first()
        .and_then(|c| c.axles.first())
        .map(|a| a.pos)
        != Some(endpoint)
    {
        return Err(());
    }
    let air = h.block_state_id("minecraft:air").ok_or(())?;
    let dest: Vec<_> = s
        .train
        .cars
        .iter()
        .zip(&s.source)
        .flat_map(|(c, v)| c.cells.iter().zip(v).map(|(&p, b)| (c.plot + p, b)))
        .collect();
    // Clear no unrelated blocks: reserved high plot cells must be empty.
    if dest.iter().any(|(p, _)| {
        l.block_state(h, p.to_array())
            .is_none_or(|s| !is_air(&block_id(h, s)))
    }) {
        return Err(());
    }
    let source: Vec<Block> = s.source.iter().flatten().cloned().collect();
    let placed: Vec<Block> = dest
        .iter()
        .map(|&(p, b)| {
            let state = h
                .block_state_string(b.state)
                .filter(|s| block_of(s) == controls::ID)
                .and_then(|s| h.block_state_id(&with_prop(&s, "open", "true")))
                .unwrap_or(b.state);
            Block {
                p,
                state,
                nbt: b.nbt.clone(),
            }
        })
        .collect();
    let dest_empty = placed
        .iter()
        .map(|b| Block {
            p: b.p,
            state: air,
            nbt: None,
        })
        .collect::<Vec<_>>();
    let source_empty = source
        .iter()
        .map(|b| Block {
            p: b.p,
            state: air,
            nbt: None,
        })
        .collect::<Vec<_>>();
    let prior = dest_empty
        .into_iter()
        .chain(source.iter().cloned())
        .collect();
    let post = placed
        .iter()
        .cloned()
        .chain(source_empty.iter().cloned())
        .collect();
    if !journal::begin(h, dim, &s.train, true, None, prior, post) {
        return Err(());
    }
    if !restore(h, l, &placed) || !restore(h, l, &source_empty) {
        return Err(());
    }
    if let Some(st) = db().get_mut(dim) {
        st.trains.insert(s.train.id, s.train.clone());
    }
    if !persist::store(h, dim) || !journal::commit(h, dim) {
        if let Some(st) = db().get_mut(dim) {
            st.trains.remove(&s.train.id);
        }
        return Err(());
    }
    let st = state_at(h, l, s.at);
    if block_of(&st) == station::ID {
        prop_write(h, l, s.at, &with_prop(&st, "assembling", "false"));
    }
    clear_fault(h, l, s.at);
    set_text(h, l, s.at, LAST_NAME, "");

    for g in &s.glue {
        create::remove_glue(h, dim, *g);
    }
    noise(h, l, s.at, "create:contraption_assemble", 1., 1.);
    Ok(())
}

fn disassemble(
    h: &mut dyn ServerHost,
    l: LevelRef,
    dim: &str,
    w: &mut LevelWorld,
    at: IVec3,
    p: PlayerRef,
) -> bool {
    let Some(stop) = station::read_stop(h, l, at) else {
        return false;
    };
    let chosen = db().get(dim).and_then(|entry| {
        entry
            .trains
            .values()
            .find(|t| {
                t.station == Some(stop.id)
                    && t.speed.abs() < STOP
                    && !t.derailed
                    && t.driver.is_none()
            })
            .cloned()
    });
    let Some(t) = chosen else { return false };
    let Some(air) = h.block_state_id("minecraft:air") else {
        return false;
    };
    let mut dest = HashSet::new();
    let mut out = vec![];
    for c in &t.cars {
        let Some(id) = c.body else { return false };
        let Some(pose) = w.scene.pose(id) else {
            return false;
        };
        let (rot, err) = Scene::snapped_rotation(pose.rotation);
        if err > 1e-3 || pose.origin.distance_squared(pose.origin.round()) > 1e-6 {
            return false;
        }
        for (a,b) in disassembly_positions(c,&pose) {
            if !dest.insert(b) {
                return false;
            }
            let Some(old) = source(h, l, b) else {
                return false;
            };
            if !is_air(&block_id(h, old.state)) {
                return false;
            }
            if viewed(h, l, a) {
                return false;
            }
            let Some(orig) = source(h, l, a) else {
                return false;
            };
            let Some(s) = h.block_state_string(orig.state) else {
                return false;
            };
            let s = if block_of(&s) == controls::ID {
                with_prop(&s, "open", "false")
            } else {
                s
            };
            let st = rotate_state_q(&s, rot)
                .into_iter()
                .find_map(|v| h.block_state_id(&v))
                .unwrap_or(orig.state);
            out.push((
                orig,
                Block {
                    p: b,
                    state: st,
                    nbt: None,
                },
                old,
            ));
        }
    }
    for (src, dst, _) in &mut out {
        dst.nbt = src.nbt.clone();
        if let Some(data) = &mut dst.nbt {
            doors::dismount(data);
        }
    }
    let new: Vec<_> = out.iter().map(|(_, b, _)| b.clone()).collect();
    let prev: Vec<_> = out.iter().map(|(_, _, b)| b.clone()).collect();
    let src: Vec<_> = out.iter().map(|(b, _, _)| b.clone()).collect();
    let src_empty: Vec<_> = src
        .iter()
        .map(|b| Block {
            p: b.p,
            state: air,
            nbt: None,
        })
        .collect();
    let prior = prev.into_iter().chain(src.iter().cloned()).collect();
    let post = new
        .iter()
        .cloned()
        .chain(src_empty.iter().cloned())
        .collect();
    if !journal::begin(h, dim, &t, false, Some((p.uuid(), at)), prior, post) {
        return false;
    }
    if !restore(h, l, &new) || !restore(h, l, &src_empty) {
        for c in &t.cars {
            if let Some(id) = c.body {
                w.subs.remove(&id);
                w.scene.remove_body(id);
            }
        }
        return false;
    }
    if let Some(st) = db().get_mut(dim) {
        st.trains.remove(&t.id);
    }
    if !persist::store(h, dim) || !journal::commit(h, dim) {
        for c in &t.cars {
            if let Some(id) = c.body {
                w.subs.remove(&id);
                w.scene.remove_body(id);
            }
        }
        return false;
    }
    riders::dismount(h, dim, &t);
    for c in &t.cars {
        if let Some(id) = c.body {
            if let Some(pose) = w.scene.pose(id) {
                for [a, b] in c.surviving_glue() {
                    let a = pose.to_world(a.as_dvec3() + 0.5).floor().as_ivec3();
                    let b = pose.to_world(b.as_dvec3() + 0.5).floor().as_ivec3();
                    create::add_glue(
                        h,
                        dim,
                        GlueBox::new(a, b),
                    );
                }
            }
            w.subs.remove(&id);
            w.scene.remove_body(id);
        }
    }
    let state = state_at(h, l, at);
    prop_write(h, l, at, &with_prop(&state, "assembling", "true"));
    set_text(h, l, at, LAST_NAME, &t.name);
    noise(h, l, at, "create:contraption_disassemble", 1., 1.);
    true
}
/// Вагон поезда на станции `at` приехал через портал, и мир с тех пор не сохраняли. До
/// сохранения страховочная запись (`Carriage::transit`) хранит его блоки: разобрать поезд
/// раньше — после сбоя получить их дважды. В Create записи нет, поэтому сохраняем сразу.
fn crossed(h: &dyn ServerHost, l: LevelRef, dim: &str, at: IVec3) -> bool {
    let Some(stop) = station::read_stop(h, l, at) else { return false };
    db().get(dim).is_some_and(|e| {
        e.trains.values().any(|t| t.station == Some(stop.id) && t.cars.iter().any(|c| c.transit.is_some()))
    })
}

pub(super) fn tick(h: &mut dyn ServerHost, l: LevelRef, dim: &str, w: &mut LevelWorld) {
    let request = REQUESTS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(dim);
    let mut stage = PENDING
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(dim);
    if let Some(r) = request
        && let Some(p) = h.player(r.player)
        && p.entity().level(h) == Some(l)
        && p.may_build(h) == Some(true)
    {
        if r.disassemble && crossed(&*h, l, dim, r.at) {
            if r.waited == 0 {
                l.request_save(h);
            }
            if r.waited < 20 {
                let r = Request { waited: r.waited + 1, ..r };
                REQUESTS.lock().unwrap_or_else(|e| e.into_inner()).entry(dim.into()).or_insert(r);
            } else {
                fail(h, p);
            }
        } else if r.disassemble {
            if !disassemble(h, l, dim, w, r.at, p) {
                fail(h, p);
            }
        } else if stage.is_none() {
            match prepare(h, l, dim, w, r) {
                Ok(s) => stage = Some(s),
                Err(e) if e.key.is_empty() => fail(h, p),
                Err(e) => set_text(h, l, r.at, FAULT, &e.stored()),
            }
        }
    }
    let Some(mut s) = stage else { return };
    let ready = s.train.cars.iter().all(|c| {
        let (lo, hi) = keys(c);
        plotsrv::chunks_loaded(h, l, lo, hi)
    });
    if !(ready || w.tick.saturating_sub(s.start) > DEADLINE) {
        PENDING
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(dim.into(), s);
        return;
    }
    if ready && finish(h, l, dim, w, &mut s).is_ok() {
        return;
    }
    if !journal::busy(dim)
        && !db()
            .get(dim)
            .is_some_and(|l| l.trains.contains_key(&s.train.id))
    {
        for c in &s.train.cars {
            release(h, dim, c);
        }
    }
    if let Some(p) = h.player(s.player) {
        fail(h, p);
    }
}
pub(super) fn wake_plots(h: &mut dyn ServerHost, l: LevelRef, dim: &str, t: &Train) {
    for c in &t.cars {
        if c.body.is_some() || c.away.is_some() {
            continue;
        }
        let (lo, hi) = keys(c);
        if !plotsrv::chunks_loaded(h, l, lo, hi) {
            plot::mark(dim, c.plot);
            plotsrv::forceload(h, dim, lo, hi, true);
        }
    }
}
