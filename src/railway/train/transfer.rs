//! Create 6.0.10 (MIT): Carriage.manageEntities/updateContraptionAnchors/pivoted,
//! Carriage.travel (второй портал), DimensionalCarriageEntity.dismountPlayer,
//! TrainStatus.doublePortal.
//!
//! Поезд записан в одном («домашнем») измерении, его вагоны могут стоять и во втором
//! (`Carriage::away`). Вагон переезжает целиком, когда по ту сторону портала оказалось
//! больше половины его осей: блоки снимаются с участка в тике одного измерения и ставятся на
//! заранее загруженный участок в тике другого. Между этим они лежат в данных поезда.
//! Вторую половину вагона всё это время показывает образ (`halves.rs`).
use super::assemble::{restore, restore_body, source, Block};
use super::*;
use crate::railway::portal;
use std::sync::Arc;

/// Вагон стоит во втором измерении поезда.
#[derive(Clone, Default)]
pub(super) struct Away {
    pub body: Option<u64>,
}
/// Блоки вагона в пути на участок его измерения.
#[derive(Clone)]
pub(super) struct Transit {
    pub rows: Arc<Tag>,
    /// Блоки уже стоят на участке; запись ждёт сохранения того измерения.
    pub installed: bool,
    /// Прочитано с диска: участок мог сохраниться раньше.
    pub check: bool,
}
/// Что видно в той части поезда, которая стоит во втором измерении.
#[derive(Clone, Default)]
pub(super) struct Guest {
    pub seated: Vec<u32>,
    pub sides: [bool; 2],
    pub passengers: usize,
    pub cargo: Vec<IVec3>,
}

impl Carriage {
    pub(super) fn settled(&self) -> bool {
        self.transit.as_ref().is_none_or(|t| t.installed)
            && match &self.away {
                None => self.body.is_some(),
                Some(a) => a.body.is_some(),
            }
    }
    /// Тело вагона в домашнем (`home`) или втором измерении поезда.
    pub(super) fn body_in(&self, home: bool) -> Option<u64> {
        if home { self.body } else { self.away.as_ref()?.body }
    }
    /// Больше половины осей по ту сторону портала. Ровно половина — вагон остаётся, где стоит:
    /// иначе он «чужой» в обоих измерениях и скачет между ними.
    fn belongs_away(&self) -> bool {
        let far = self.axles.iter().filter(|a| !network::home_at(a.contact)).count();
        match (far * 2).cmp(&self.axles.len()) {
            std::cmp::Ordering::Equal => self.away.is_some(),
            o => o.is_gt(),
        }
    }
}

/// Поезд, часть которого стоит в `dim`: свой или пришедший из второго измерения.
pub(super) fn find<'a>(
    all: &'a HashMap<String, LevelTrains>,
    dim: &str,
    id: u128,
) -> Option<(&'a Train, bool)> {
    let ok = |l: &&LevelTrains| l.loaded && !l.failed;
    if let Some(t) = all.get(dim).filter(ok).and_then(|l| l.trains.get(&id)) {
        return Some((t, true));
    }
    let t = all.get(portal::linked(dim)?).filter(ok)?.trains.get(&id)?;
    t.cars.iter().any(|c| c.away.is_some()).then_some((t, false))
}
/// Вагоны, стоящие в `dim`: своих поездов и приехавших.
pub(super) fn cars_in<'a>(
    all: &'a HashMap<String, LevelTrains>,
    dim: &str,
) -> impl Iterator<Item = (&'a Train, &'a Carriage, bool)> {
    let level = |d: &str| all.get(d).filter(|l| l.loaded && !l.failed);
    let own = level(dim).map(|l| (l, true));
    let far = portal::linked(dim).and_then(level).map(|l| (l, false));
    own.into_iter().chain(far).flat_map(|(l, home)| {
        l.trains.values().flat_map(move |t| {
            t.cars.iter().filter(move |c| c.away.is_none() == home).map(move |c| (t, c, home))
        })
    })
}
/// Поезда второго измерения, чьи пути видны из `dim`, в его координатах.
pub(super) fn mirrored(all: &HashMap<String, LevelTrains>, dim: &str) -> Vec<(String, Train)> {
    let Some(other) = portal::linked(dim) else { return vec![] };
    if network::portals(dim).is_empty() {
        return vec![];
    }
    all.get(other)
        .into_iter()
        .flat_map(|l| l.trains.values())
        .filter(|t| !journal::frozen(other, t.id))
        .filter_map(|t| Some((other.to_owned(), mirror(t, other, dim, true)?)))
        .collect()
}
/// То же для вагонов: измерение, где записан поезд.
pub(super) fn home_of(all: &HashMap<String, LevelTrains>, dim: &str, id: u128) -> Option<String> {
    let (_, home) = find(all, dim, id)?;
    Some(if home { dim } else { portal::linked(dim)? }.to_owned())
}

/// Поезд глазами второго измерения. Без `strict` оси могут остаться без ребра графа:
/// для отрисовки, дверей и пассажиров нужны только точки.
fn mirror(t: &Train, from: &str, to: &str, strict: bool) -> Option<Train> {
    let mut t = t.clone();
    for c in &mut t.cars {
        c.away = match c.away.take() {
            Some(a) => {
                c.body = a.body;
                None
            }
            None => Some(Away { body: c.body.take() }),
        };
        for a in &mut c.axles {
            a.contact = network::convert(a.contact, from, to);
            match network::convert_edge(a.pos, from, to) {
                Some(p) => a.pos = p,
                None if strict => return None,
                None => {}
            }
        }
    }
    for n in t.trail.iter_mut().chain(&mut t.route).flatten() {
        *n = network::convert_node(*n, from, to);
    }
    let own = Guest {
        seated: std::mem::take(&mut t.seated),
        sides: t.conductor_sides,
        passengers: t.passengers.saturating_sub(t.guest.passengers),
        cargo: std::mem::take(&mut t.cargo),
    };
    t.seated = std::mem::take(&mut t.guest.seated);
    t.cargo = std::mem::take(&mut t.guest.cargo);
    t.guest = own;
    Some(t)
}
/// Снимок поезда из второго измерения. None — их сети не соединены.
pub(super) fn mirror_snapshot(t: &Train, from: &str, to: &str) -> Option<TrainSnapshot> {
    let mut s = snapshot(t);
    s.home = false;
    for w in &mut s.wheels {
        *w = network::convert_edge(*w, from, to)?;
    }
    for n in s.route.iter_mut().chain(&mut s.trail).flatten() {
        *n = network::convert_node(*n, from, to);
    }
    s.cargo = t.guest.cargo.clone();
    Some(s)
}

/// Поза вагона в координатах его измерения. Оси по ту сторону портала продолжают его
/// линию за портал (`Carriage.pivoted`).
pub(super) fn placed(dim: &str, g: &Network, c: &Carriage, front: IVec3) -> Option<(DVec3, DQuat)> {
    Some(placed_side(dim, g, c, front, c.away.is_some())?.0)
}
/// То же для любой стороны портала: поза в координатах измерения этой стороны и конец
/// портала там (в координатах `dim`), если вагон в портале.
pub(super) fn placed_side(
    dim: &str,
    g: &Network,
    c: &Carriage,
    front: IVec3,
    away: bool,
) -> Option<((DVec3, DQuat), Option<DVec3>)> {
    let mut gate = None;
    let mut pts: Vec<_> = c
        .axles
        .iter()
        .map(|a| travel::sample(g, a.pos))
        .collect::<Option<_>>()?;
    let here = |p: DVec3| network::home_at(p) != away;
    if pts.iter().any(|p| !here(p.0)) {
        let own: Vec<DVec3> = pts.iter().map(|p| p.0).filter(|&p| here(p)).collect();
        for p in &mut pts {
            if here(p.0) {
                continue;
            }
            let (_, near, edge, past) = g
                .edges
                .iter()
                .filter(|e| e.portal)
                .flat_map(|e| {
                    let [a, b] = e.ends.map(travel::point);
                    let (edge, far) = if here(a) { (a, b) } else { (b, a) };
                    let past = p.0.distance(far);
                    own.iter().map(move |&n| (n.distance(edge) + past, n, edge, past))
                })
                .min_by(|a, b| a.0.total_cmp(&b.0))?;
            let mut dir = (edge - near).normalize_or_zero();
            if dir == DVec3::ZERO {
                // Ось ровно в портале: линия идёт от второй оси.
                let back = own.iter().find(|q| q.distance(near) > 1e-6)?;
                dir = (near - *back).normalize_or_zero();
            }
            *p = (edge + dir * past, dir, DVec3::Y);
            gate = Some(edge);
        }
    }
    let (at, q) = pose_from(&pts, c, front)?;
    let at = match portal::linked(dim).filter(|_| away) {
        Some(other) => network::convert(at, dim, other),
        None => at,
    };
    Some(((at, q), gate))
}
/// Вагон записан во втором измерении: его поза там.
pub(super) fn elsewhere(dim: &str, train: u128, car: usize) -> Option<(DVec3, DQuat)> {
    let all = db();
    let find = |d: &str, away: bool| {
        let c = all.get(d)?.trains.get(&train)?.cars.get(car)?;
        (c.away.is_some() == away).then_some((c.origin, c.rotation))
    };
    find(dim, true).or_else(|| find(portal::linked(dim)?, false))
}

// ───────────────────────── подготовка участка по ту сторону ─────────────────────────

/// Участок для вагона во втором измерении: заводится до портала, чтобы поезд не ждал.
#[derive(Clone)]
struct Prep {
    dest: String,
    extent: (IVec3, IVec3),
    plot: Option<IVec3>,
    ready: bool,
}
const NEAR: f64 = 48.;
const FORGET: f64 = 96.;
static PREPS: LazyLock<Mutex<HashMap<(u128, usize), Prep>>> = LazyLock::new(Default::default);
fn preps() -> std::sync::MutexGuard<'static, HashMap<(u128, usize), Prep>> {
    PREPS.lock().unwrap_or_else(|e| e.into_inner())
}
fn ready(train: u128, car: usize, c: &Carriage, dest: &str) -> bool {
    preps()
        .get(&(train, car))
        .is_some_and(|p| p.ready && p.dest == dest && p.extent == c.extent())
}
fn drop_prep(h: &mut dyn ServerHost, key: (u128, usize)) {
    let Some(p) = preps().remove(&key) else { return };
    if let Some(plot) = p.plot {
        let (lo, hi) = plotsrv::area(plot, p.extent.0, p.extent.1);
        plotsrv::forceload(h, &p.dest, lo, hi, false);
        plot::free(&p.dest, plot);
    }
}

/// Закрытое измерение открывается билетом на пустой чанк в углу области участков.
static NEEDED: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Default::default);
fn corner() -> IVec3 {
    IVec3::new(plot::X0 + 8, 0, plot::Z0 + 8)
}
fn open(h: &mut dyn ServerHost, dest: &str) {
    if NEEDED.lock().unwrap_or_else(|e| e.into_inner()).insert(dest.to_owned()) {
        plotsrv::forceload(h, dest, corner(), corner(), true);
    }
}

/// Дом поезда: какие вагоны подходят к порталу. Раз в пять тиков.
fn plan(h: &mut dyn ServerHost, dim: &str, first: bool) {
    let Some(other) = portal::linked(dim) else { return };
    let ends = network::portals(dim);
    let mut want = vec![];
    let mut forget = vec![];
    let mut wake = vec![];
    let mut needed = false;
    if let Some(l) = db().get(dim) {
        needed |= l.visited || !l.trains.is_empty() && network::unlinked(dim).is_some() || !l.recovered.is_empty();
        for t in l.trains.values() {
            for (i, c) in t.cars.iter().enumerate() {
                let away = c.away.is_some();
                needed |= away;
                if away && c.away.as_ref().is_some_and(|a| a.body.is_none()) {
                    wake.push(c.clone());
                }
                let gap = c
                    .axles
                    .iter()
                    .flat_map(|a| ends.iter().flat_map(|e| [e.0, e.1]).map(|e| e.distance(a.contact)))
                    .fold(f64::MAX, f64::min);
                let dest = if away { dim } else { other };
                let key = (t.id, i);
                let stale = preps().get(&key).is_some_and(|p| p.dest != dest || p.extent != c.extent());
                if stale || gap > FORGET {
                    forget.push(key);
                }
                if gap <= NEAR && !t.derailed {
                    want.push((key, dest.to_owned(), c.extent()));
                }
            }
        }
    }
    let gone: Vec<_> = {
        let all = db();
        preps()
            .keys()
            .copied()
            .filter(|k| {
                !all.values().any(|l| l.trains.get(&k.0).is_some_and(|t| k.1 < t.cars.len()))
            })
            .collect()
    };
    for key in forget.into_iter().chain(gone) {
        drop_prep(h, key);
    }
    for (key, dest, extent) in want {
        needed |= dest == other;
        preps().entry(key).or_insert(Prep { dest, extent, plot: None, ready: false });
    }
    if needed {
        open(h, other);
    }
    for c in wake {
        let (lo, hi) = c.extent();
        let (lo, hi) = plotsrv::area(c.plot, lo, hi);
        plot::mark(other, c.plot);
        if first {
            plotsrv::forceload(h, other, lo, hi, true);
        }
    }
}
/// Измерение назначения: занять участки и дождаться их чанков.
fn prepare_plots(h: &mut dyn ServerHost, l: LevelRef, dim: &str) {
    let work: Vec<_> = preps()
        .iter()
        .filter(|(_, p)| p.dest == dim && !p.ready)
        .map(|(k, p)| (*k, p.clone()))
        .collect();
    for (key, mut p) in work {
        if let Some(plot) = p.plot {
            let (lo, hi) = plotsrv::area(plot, p.extent.0, p.extent.1);
            p.ready = plotsrv::chunks_loaded(h, l, lo, hi);
        } else {
            let (min, max) = l.dimension_shape(h).map_or((-64, 320), |s| (s.min_y, s.min_y + s.height));
            let seed = crate::stocklink::random_uuid() as u64;
            let plot = plot::base(dim, seed, p.extent.0, p.extent.1, min, max);
            let (lo, hi) = plotsrv::area(plot, p.extent.0, p.extent.1);
            plotsrv::forceload(h, dim, lo, hi, true);
            p.plot = Some(plot);
        }
        preps().insert(key, p);
    }
}

// ───────────────────────── движение через портал ─────────────────────────

/// `Carriage.travel`: пока вагон в одном портале, второй его не пускает. Здесь же — готов ли
/// участок у вагона, который сейчас сменит измерение. `portals` — сколько порталов под вагоном.
pub(super) fn permits(dim: &str, t: &Train, done: &[Axle], portals: &[usize]) -> bool {
    if done.iter().any(|a| a.tangent == DVec3::ZERO) {
        return false;
    }
    if done.iter().all(|a| network::home_at(a.contact)) && t.cars.iter().all(|c| c.away.is_none()) {
        return true;
    }
    if !network::far_loaded(dim) {
        return false;
    }
    if portals.iter().any(|&n| n > 1) {
        status::track_problem(t.id, "double_portal");
        return false;
    }
    let Some(other) = portal::linked(dim) else { return false };
    let mut at = 0;
    for (i, c) in t.cars.iter().enumerate() {
        let next = Carriage { axles: done[at..at + c.axles.len()].to_vec(), ..c.clone() };
        at += c.axles.len();
        let dest = match (c.away.is_some(), next.belongs_away()) {
            (false, true) => other,
            (true, false) => dim,
            _ => continue,
        };
        if !c.settled() || !ready(t.id, i, c, dest) {
            return false;
        }
    }
    true
}

/// Пассажир вагона на пути в другое измерение.
struct Rider {
    dim: String,
    train: u128,
    car: usize,
    cell: IVec3,
    who: u128,
    ticks: u32,
}
static WAITING: Mutex<Vec<Rider>> = Mutex::new(Vec::new());

/// Снять вагон `i` с участка этого измерения. `t` — поезд, как он записан дома (`home`).
fn depart(h: &mut dyn ServerHost, l: LevelRef, dim: &str, home: &str, w: &mut LevelWorld, t: &mut Train, i: usize) -> bool {
    let at_home = dim == home;
    let Some(other) = portal::linked(dim) else { return false };
    if !ready(t.id, i, &t.cars[i], other) {
        return false;
    }
    let Some(plot) = preps().get(&(t.id, i)).and_then(|p| p.plot) else { return false };
    let c = &t.cars[i];
    let Some(body) = c.body_in(at_home) else { return false };
    let Some(air) = h.block_state_id("minecraft:air") else { return false };
    let mut rows = Vec::with_capacity(c.cells.len());
    for &p in &c.cells {
        let Some(b) = source(h, l, c.plot + p) else { return false };
        rows.push(Block { p, ..b });
    }
    let Some(tags) = rows.iter().map(|b| journal::as_tag(h, b)).collect::<Option<Vec<_>>>() else {
        return false;
    };
    let old = c.plot;
    let tags = Arc::new(Tag::List(tags));
    if !crossing::begin(h.world_dir(), (t.id, i), c.hop + 1, tags.clone(), (dim, old), other) {
        return false;
    }
    let empty: Vec<_> = rows.iter().map(|b| Block { p: old + b.p, state: air, nbt: None }).collect();
    halves::capture(h, dim, w, (t.id, i), body);
    if !restore(h, l, &empty) {
        // Записанные блоки главнее: вагон всё равно едет, на старом участке ничего не остаётся.
        eprintln!("physblock: train {:032x}: old carriage plot was not fully cleared", t.id);
    }
    w.subs.remove(&body);
    w.scene.remove_body(body);
    let (lo, hi) = t.cars[i].extent();
    let (lo, hi) = plotsrv::area(old, lo, hi);
    plotsrv::forceload(h, dim, lo, hi, false);
    // Старый участок освободит `crossing::saved`.
    preps().remove(&(t.id, i));

    let front = t.front;
    let c = &mut t.cars[i];
    c.body = None;
    c.away = at_home.then(Away::default);
    c.plot = plot;
    c.hop += 1;
    c.transit = Some(Transit { rows: tags, installed: false, check: false });
    if let Some(g) = c.axles.first().and_then(|a| network::graph(home, a.pos.graph))
        && let Some((o, q)) = placed(home, &g, c, front)
    {
        (c.origin, c.rotation) = (o, q);
    }
    true
}
/// Пассажир уже встал со своего места: дальше он едет в измерении `to`.
pub(super) fn send_on(h: &mut dyn ServerHost, to: &str, train: u128, car: usize, cell: IVec3, pose: &BodyPose, e: EntityRef, who: u128) {
    let at = pose.to_world(cell.as_dvec3() + 0.5);
    let player = h.player(who).filter(|p| p.entity() == e);
    if e.teleport_to_level(h, to, at.to_array(), None) {
        if let Some(p) = player {
            crate::advancements::award(h, p, crate::advancements::Builtin::TrainPortal);
        }
        let rider = Rider { dim: to.to_owned(), train, car, cell, who, ticks: 200 };
        WAITING.lock().unwrap_or_else(|e| e.into_inner()).push(rider);
    }
}
pub(super) fn waiting(train: u128) -> bool {
    WAITING.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|r| r.train == train)
}
/// Вагоны домашнего поезда, которым пора за портал. Зовёт `move_tick` после хода.
pub(super) fn leave(h: &mut dyn ServerHost, l: LevelRef, dim: &str, w: &mut LevelWorld, t: &mut Train) -> bool {
    let mut any = false;
    for i in 0..t.cars.len() {
        let c = &t.cars[i];
        if c.away.is_none() && c.settled() && c.belongs_away() {
            any |= depart(h, l, dim, dim, w, t, i);
        }
    }
    any
}
/// Поставить блоки вагона на участок. None — чанки ещё не загружены.
fn arrive(h: &mut dyn ServerHost, l: LevelRef, c: &Carriage) -> Option<bool> {
    let transit = c.transit.as_ref().filter(|t| !t.installed)?;
    let (lo, hi) = c.extent();
    let (lo, hi) = plotsrv::area(c.plot, lo, hi);
    if !plotsrv::chunks_loaded(h, l, lo, hi) {
        return None;
    }
    let mut rows = journal::rows_of(&transit.rows, h)?;
    if transit.check {
        // С диска: участок мог сохраниться раньше, позже или наполовину — ставится недостающее.
        let cells: HashSet<_> = c.cells.iter().copied().collect();
        rows.retain(|b| cells.contains(&b.p) && is_air(block_of(&state_at(h, l, c.plot + b.p))));
    }
    for b in &mut rows {
        b.p += c.plot;
    }
    Some(restore(h, l, &rows))
}

// ───────────────────────── тик измерения ─────────────────────────

/// Начало тика: участки, прибытие, возврат, обмен данными со второй половиной поездов.
pub(super) fn visit(h: &mut dyn ServerHost, l: LevelRef, dim: &str, w: &mut LevelWorld) {
    let Some(other) = portal::linked(dim) else { return };
    if w.tick % 5 == 1 {
        plan(h, dim, w.tick % 40 == 1);
        recover(dim, other);
    }
    if w.tick % 1200 == 7 && !NEEDED.lock().unwrap_or_else(|e| e.into_inner()).remove(dim) {
        plotsrv::forceload(h, dim, corner(), corner(), false);
    }
    prepare_plots(h, l, dim);
    for id in LOST.lock().unwrap_or_else(|e| e.into_inner()).remove(dim).unwrap_or_default() {
        w.subs.remove(&id);
        w.scene.remove_body(id);
    }
    // Прибывшие вагоны: свои вернулись, чужие приехали.
    let mut work = vec![];
    for home in [dim, other] {
        if let Some(e) = db().get(home).filter(|e| e.loaded && !e.failed) {
            for t in e.trains.values().filter(|t| !journal::frozen(home, t.id)) {
                for (i, c) in t.cars.iter().enumerate().filter(|(_, c)| c.away.is_none() == (home == dim)) {
                    let body = c.body_in(home == dim).filter(|b| w.subs.contains_key(b));
                    if c.transit.as_ref().is_some_and(|x| !x.installed) || home != dim && body.is_none() {
                        work.push((home, t.id, i, c.clone()));
                    }
                }
            }
        }
    }
    for (home, id, i, mut c) in work {
        let mut installed = false;
        if c.transit.as_ref().is_some_and(|x| !x.installed) {
            match arrive(h, l, &c) {
                None => continue,
                Some(ok) => {
                    installed = true;
                    if !ok {
                        eprintln!("physblock: train {id:032x}: carriage {i} was not fully restored");
                    }
                }
            }
        }
        let mut body = None;
        if home != dim && w.subs.len() < MAX_BODIES {
            let (lo, hi) = c.extent();
            let (lo, hi) = plotsrv::area(c.plot, lo, hi);
            if plotsrv::chunks_loaded(h, l, lo, hi) {
                // Тело могло остаться с прошлого дома поезда.
                body = w.subs.iter().find(|(_, s)| s.train == Some(id) && s.plot == Some(c.plot)).map(|x| *x.0);
                if body.is_none() {
                    let base = c.plot;
                    body = restore_body(w, id, &mut c, |p| assemble::cell_spec(h, l, base, p));
                }
            }
        }
        if let Some(e) = db().get_mut(home)
            && let Some(c) = e.trains.get_mut(&id).and_then(|t| t.cars.get_mut(i))
        {
            if installed && let Some(x) = &mut c.transit {
                x.installed = true;
                x.check = false;
                e.saved_dirty = true;
            }
            if let Some(a) = &mut c.away
                && body.is_some()
            {
                a.body = body;
            }
        }
    }
    halves::soften(dim, w, w.tick % 5 == 1);
    halves::touches(h, l, dim, w);
    seat_arrivals(h, l, dim, w);
    // Часть чужого поезда, стоящая здесь.
    let guests = visitors(other);
    mark_visited(dim, other, !guests.is_empty());
    if guests.is_empty() {
        return;
    }
    for t in guests {
        if journal::frozen(other, t.id) {
            continue;
        }
        let mut own = t.clone();
        let mut moved = false;
        for i in 0..own.cars.len() {
            let c = &own.cars[i];
            if c.away.is_some() && c.settled() && !c.belongs_away() {
                moved |= depart(h, l, dim, other, w, &mut own, i);
            }
        }
        if let Some(mut m) = mirror(&own, other, dim, false) {
            riders::refresh(h, l, dim, w, &mut m);
            if w.tick % 5 == 0 {
                snapshot_environment(h, l, w, &mut m);
            }
            own.guest = Guest {
                seated: m.seated,
                sides: m.conductor_sides,
                passengers: m.passengers,
                cargo: m.cargo,
            };
        }
        if let Some(e) = db().get_mut(other) {
            e.saved_dirty |= moved;
            if let Some(t) = e.trains.get_mut(&own.id) {
                t.cars = own.cars;
                t.guest = own.guest;
            }
        }
    }
    settle_home(dim, other);
}
fn visitors(home: &str) -> Vec<Train> {
    db().get(home)
        .filter(|e| e.loaded && !e.failed)
        .into_iter()
        .flat_map(|e| e.trains.values())
        .filter(|t| t.cars.iter().any(|c| c.away.is_some()))
        .cloned()
        .collect()
}
/// Гости здесь или уехали. Замок таблицы берётся один раз: второй захват в том же условии
/// навсегда останавливал сервер, когда последний вагон переезжал.
fn mark_visited(dim: &str, other: &str, here: bool) {
    let mut all = db();
    let far = all.get(other).is_some_and(|e| e.loaded || e.failed);
    if let Some(e) = all.get_mut(dim)
        && e.visited != here
        && (here || far)
    {
        e.visited = here;
        e.saved_dirty = true;
    }
}
fn seat_arrivals(h: &mut dyn ServerHost, l: LevelRef, dim: &str, w: &LevelWorld) {
    let mut list = std::mem::take(&mut *WAITING.lock().unwrap_or_else(|e| e.into_inner()));
    list.retain_mut(|r| {
        if r.dim != dim {
            return true;
        }
        r.ticks = r.ticks.saturating_sub(1);
        let pose = find(&db(), dim, r.train)
            .and_then(|(t, home)| t.cars.get(r.car)?.body_in(home))
            .and_then(|b| w.scene.pose(b))
            .or_else(|| halves::place(dim, r.train, r.car)?.0);
        let who = h
            .player(r.who)
            .map(|p| p.entity())
            .or_else(|| h.entity_by_uuid(mod_api::EntityUuid(r.who)))
            .filter(|e| e.level(h) == Some(l));
        if let (Some(pose), Some(who)) = (pose, who) {
            let _ = riders::seat(h, dim, r.train, r.car, r.cell, &pose, who);
            return false;
        }
        r.ticks > 0
    });
    WAITING.lock().unwrap_or_else(|e| e.into_inner()).extend(list);
}

/// Перед шагом физики: вагоны чужих поездов идут за своим поездом.
pub(super) fn carry(dim: &str, w: &mut LevelWorld) -> Vec<(u64, DVec3, DQuat)> {
    let Some(other) = portal::linked(dim) else { return vec![] };
    let mut out = vec![];
    for t in db().get(other).into_iter().flat_map(|e| e.trains.values()) {
        for c in &t.cars {
            let Some((id, start)) = c.body_in(false).and_then(|b| Some((b, w.scene.pose(b)?))) else { continue };
            let delta = c.origin + c.rotation * start.com_local - start.com_world();
            let turn = (c.rotation * start.rotation.inverse()).to_scaled_axis();
            let axis = (start.rotation * -t.front.as_dvec3()).normalize_or_zero();
            w.scene.drive_rail_body(id, delta / crate::DT, turn / crate::DT, axis);
            out.push((id, delta / crate::DT, DQuat::from_scaled_axis(turn)));
        }
    }
    out
}
/// После шага: поставить их точно на путь, подвинуть сиденья и двери.
pub(super) fn carried(h: &mut dyn ServerHost, l: LevelRef, dim: &str, w: &mut LevelWorld, moved: Vec<(u64, DVec3, DQuat)>) {
    let Some(other) = portal::linked(dim) else { return };
    let guests = visitors(other);
    for (id, v, turn) in moved {
        let Some(c) = guests.iter().flat_map(|t| &t.cars).find(|c| c.body_in(false) == Some(id)) else { continue };
        w.scene.park_rail_body(id);
        w.scene.set_pose(id, c.origin, c.rotation);
        w.scene.rail_velocity(id, v, turn.to_scaled_axis() / crate::DT);
    }
    for t in guests {
        if let Some(m) = mirror(&t, other, dim, false) {
            riders::move_anchors(h, dim, w, &m);
            doors::tick(h, l, dim, w, &m);
        }
    }
}

// ───────────────────────── смена дома ─────────────────────────

/// Записать поезд в другое измерение. Блоки и тела не двигаются.
pub(super) fn rehome(from: &str, to: &str, id: u128) -> bool {
    let Some(old) = db().get(from).and_then(|e| e.trains.get(&id)).cloned() else { return false };
    if journal::frozen(from, id) || journal::busy(to) {
        return false;
    }
    let Some(mut t) = mirror(&old, from, to, true) else { return false };
    t.epoch = t.epoch.wrapping_add(1);
    // Машинист стоит, где стоял.
    if let Some(d) = &mut t.driver {
        d.away = !d.away;
    }
    t.look_ahead = None;
    let mut all = db();
    if !all
        .get(to)
        .is_some_and(|e| e.loaded && !e.failed && e.trains.len() < MAX_TRAINS && !e.trains.contains_key(&id))
        || !operations::schedule::rehome(from, to, id)
    {
        return false;
    }
    if let Some(e) = all.get_mut(from) {
        e.trains.remove(&id);
        e.handed.insert(id, old);
        e.saved_dirty = true;
    }
    if let Some(e) = all.get_mut(to) {
        e.handed.remove(&id);
        e.trains.insert(id, t);
        e.saved_dirty = true;
    }
    true
}
/// Поезд целиком уехал или встал у станции второго измерения.
fn settle_home(dim: &str, other: &str) {
    let ready: Vec<_> = {
        let far = network::station_targets(dim);
        db().get(other)
            .into_iter()
            .flat_map(|e| e.trains.values())
            .filter(|t| {
                t.cars.iter().all(|c| c.away.is_some())
                    || t.cars.iter().any(|c| c.away.is_some())
                        && t.speed.abs() < STOP
                        && t.station.is_some_and(|s| {
                            far.iter().any(|p| p.id == s && network::home_at(p.block.as_dvec3()))
                        })
            })
            .map(|t| t.id)
            .collect()
    };
    for id in ready {
        rehome(other, dim, id);
    }
}
/// Игрок трогает вагон поезда, записанного в другом измерении.
pub(super) fn claim(dim: &str, id: u128) {
    let home = home_of(&db(), dim, id);
    if let Some(home) = home.filter(|x| x != dim) {
        rehome(&home, dim, id);
    }
}

// ───────────────────────── сохранение ─────────────────────────

/// Измерение сохранено: блоки прибывших вагонов и записи принятых поездов уже на диске.
pub(crate) fn level_saved(dim: &str) {
    let Some(other) = portal::linked(dim) else { return };
    let mut all = db();
    crossing::saved(&all, Some(dim), false);
    let clean = all.get(dim).is_some_and(|e| e.loaded && !e.saved_dirty);
    for home in [dim, other] {
        let Some(e) = all.get_mut(home) else { continue };
        for c in e.trains.values_mut().flat_map(|t| &mut t.cars) {
            if c.away.is_none() == (home == dim) && c.transit.as_ref().is_some_and(|x| x.installed) {
                c.transit = None;
                e.saved_dirty = true;
            }
        }
        if home != dim && clean && !e.handed.is_empty() {
            e.handed.clear();
            e.saved_dirty = true;
        }
    }
}
pub(crate) fn world_saved(waited: bool) {
    if waited {
        crossing::saved(&db(), None, true);
    }
}
/// После загрузки: поезд, отданный второму измерению, но там не сохранённый, вернуть;
/// записанный в обоих — оставить там, где запись новее.
fn recover(dim: &str, other: &str) {
    let mut all = db();
    if ![dim, other].iter().all(|d| all.get(*d).is_some_and(|e| e.loaded && !e.failed)) {
        return;
    }
    let theirs: HashMap<u128, u32> = all[other].trains.iter().map(|(&id, t)| (id, t.epoch)).collect();
    let e = all.get_mut(dim).expect("checked above");
    for (id, t) in std::mem::take(&mut e.recovered) {
        if !theirs.contains_key(&id) && !e.trains.contains_key(&id) {
            e.trains.insert(id, t);
        }
        e.saved_dirty = true;
    }
    let before = e.trains.len();
    e.trains.retain(|id, t| theirs.get(id).is_none_or(|&n| n <= t.epoch));
    e.saved_dirty |= before != e.trains.len();
}

/// Тела вагонов, чей поезд выгружен вместе с домом.
static LOST: LazyLock<Mutex<HashMap<String, Vec<u64>>>> = LazyLock::new(Default::default);
/// Измерение закрывается: до удаления его таблицы поездов.
pub(super) fn unload(dim: &str) {
    if let Some(other) = portal::linked(dim) {
        let mut all = db();
        let bodies: Vec<_> = all
            .get(dim)
            .into_iter()
            .flat_map(|e| e.trains.values())
            .flat_map(|t| &t.cars)
            .filter_map(|c| c.body_in(false))
            .collect();
        if !bodies.is_empty() && all.contains_key(other) {
            LOST.lock().unwrap_or_else(|e| e.into_inner()).entry(other.into()).or_default().extend(bodies);
        }
        for a in all
            .get_mut(other)
            .into_iter()
            .flat_map(|e| e.trains.values_mut())
            .flat_map(|t| &mut t.cars)
            .filter_map(|c| c.away.as_mut())
        {
            a.body = None;
        }
    }
    LOST.lock().unwrap_or_else(|e| e.into_inner()).remove(dim);
    NEEDED.lock().unwrap_or_else(|e| e.into_inner()).remove(dim);
    WAITING.lock().unwrap_or_else(|e| e.into_inner()).retain(|r| r.dim != dim);
    preps().retain(|_, p| {
        if p.dest == dim && let Some(plot) = p.plot {
            plot::free(dim, plot);
        }
        p.dest != dim
    });
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    const OVER: &str = "minecraft:overworld";
    const NETHER: &str = "minecraft:the_nether";
    fn place(dim: &str, of: &str, x: f64) -> EdgePosition {
        network::tests::install_linked_worlds();
        let cell = network::convert_cell(IVec3::new(x.floor() as i32, 0, 0), of, dim);
        let want = network::convert(DVec3::new(x, 0., 0.5), of, dim);
        // Направление — к востоку, как едет поезд.
        [false, true]
            .into_iter()
            .filter_map(|f| {
                let mut p = network::edge_position(dim, cell, f)?;
                let g = network::graph(dim, p.graph)?;
                let (at, dir, _) = travel::sample(&g, p)?;
                p.distance += (want - at).dot(dir);
                (dir.x > 0.9).then_some(p)
            })
            .next()
            .unwrap()
    }
    /// Вагон обычного мира: первая ось в `head` (координаты своего измерения), вторая на 2 блока позади.
    pub(crate) fn train_at(head: (&str, f64), tail: (&str, f64)) -> (Arc<Network>, Train) {
        let (_, mut t) = super::super::tests::fixtures();
        let pos = [place(OVER, head.0, head.1), place(OVER, tail.0, tail.1)];
        let g = network::graph(OVER, pos[0].graph).unwrap();
        t.cars[0].axles = pos.iter().map(|&p| axle(&g, p).unwrap()).collect();
        t.trail = travel::route(&g, pos[1], pos[0], false).unwrap().spans;
        t.gaps = vec![2.];
        t.route.clear();
        t.destination = None;
        (g, t)
    }
    #[test]
    fn last_guest_leaving_takes_the_table_once() {
        let (here, far) = ("test:visited_here", "test:visited_far");
        for d in [here, far] {
            db().insert(d.into(), LevelTrains { loaded: true, ..Default::default() });
        }
        let visited = || db().get(here).map(|e| (e.visited, e.saved_dirty));
        mark_visited(here, far, true);
        assert_eq!(visited(), Some((true, true)));
        // Раньше здесь сервер ждал сам себя.
        mark_visited(here, far, false);
        assert_eq!(visited(), Some((false, true)));
        // Второе измерение не прочитано: отметку снимать рано.
        mark_visited(here, far, true);
        db().remove(far);
        mark_visited(here, far, false);
        assert_eq!(visited(), Some((true, true)));
        db().remove(here);
    }
    #[test]
    fn carriage_in_a_portal_keeps_its_line_in_either_dimension() {
        let (g, mut t) = train_at((NETHER, 21.), (OVER, 9.));
        assert!(!t.cars[0].belongs_away());
        let (here, q) = placed(OVER, &g, &t.cars[0], t.front).unwrap();
        let (_, whole) = train_at((OVER, 8.), (OVER, 6.));
        let (plain, r) = placed(OVER, &g, &whole.cars[0], t.front).unwrap();
        assert!((here - plain - DVec3::X * 3.).length() < 1e-9, "{here} {plain}");
        assert!(q.angle_between(r) < 1e-9);
        t.cars[0].away = Some(Away::default());
        let (there, q) = placed(OVER, &g, &t.cars[0], t.front).unwrap();
        // Портал: x=10 здесь и x=20 там.
        assert!((there - here - DVec3::X * 10.).length() < 1e-9, "{there} {here}");
        assert!(q.angle_between(r) < 1e-9);
    }
    #[test]
    fn a_train_seen_from_the_other_dimension_and_back_is_the_same_train() {
        let (_, mut t) = train_at((NETHER, 21.), (OVER, 9.));
        t.cars[0].body = Some(7);
        t.guest = Guest { seated: vec![5], sides: [true, false], passengers: 1, cargo: vec![IVec3::ONE] };
        t.passengers = 3;
        t.seated = vec![4];
        let m = mirror(&t, OVER, NETHER, true).unwrap();
        assert_eq!((m.cars[0].body, m.cars[0].body_in(false)), (None, Some(7)));
        assert_eq!((m.seated.as_slice(), m.guest.passengers), (&[5][..], 2));
        assert!((m.cars[0].axles[0].contact.x - 21.).abs() < 1e-9);
        let back = mirror(&m, NETHER, OVER, true).unwrap();
        assert_eq!((back.cars[0].body, back.trail.clone(), back.seated), (Some(7), t.trail, t.seated));
        for (a, b) in back.cars[0].axles.iter().zip(&t.cars[0].axles) {
            assert_eq!(a.pos, b.pos);
            assert!(a.contact.distance(b.contact) < 1e-9);
        }
    }
    #[test]
    fn a_train_waits_for_the_far_plot_and_then_crosses() {
        let (g, mut t) = train_at((OVER, 9.5), (OVER, 7.5));
        t.id = 0x7041;
        t.cars[0].body = Some(1);
        let go = |t: &mut Train| {
            move_train(OVER, t, &g, 1., 0, Traversal::Signalled, |_| true).unwrap().distance
        };
        // Одна ось из двух за порталом: вагон ещё здесь, участок не нужен.
        assert_eq!(go(&mut t), 1.);
        assert!(!t.cars[0].belongs_away());
        assert_eq!(go(&mut t), 1.);
        assert_eq!(go(&mut t), 0.);
        let extent = t.cars[0].extent();
        preps().insert((t.id, 0), Prep { dest: NETHER.into(), extent, plot: Some(IVec3::ZERO), ready: true });
        assert_eq!(go(&mut t), 1.);
        assert!(t.cars[0].belongs_away());
        // Вагон в пути: поезд стоит.
        t.cars[0].body = None;
        t.cars[0].away = Some(Away::default());
        t.cars[0].transit = Some(Transit { rows: Arc::new(Tag::List(vec![])), installed: false, check: false });
        assert!(!t.cars[0].settled());
        t.cars[0].transit = None;
        t.cars[0].away = Some(Away { body: Some(3) });
        assert!(t.cars[0].settled());
        assert_eq!(go(&mut t), 1.);
        assert!(t.cars[0].axles.iter().all(|a| !network::home_at(a.contact)));
        assert!((network::convert(t.cars[0].axles[0].contact, OVER, NETHER).x - 23.5).abs() < 1e-9);
        // Два портала под одним вагоном нельзя.
        let done = t.cars[0].axles.clone();
        assert!(permits(OVER, &t, &done, &[1]) && !permits(OVER, &t, &done, &[2]));
        preps().remove(&(t.id, 0));
    }
    /// Раньше ровно половина осей делала вагон чужим в обоих измерениях, и он скакал между ними.
    #[test]
    fn a_half_crossed_carriage_stays_where_it_is_in_both_views() {
        let (_, t) = train_at((NETHER, 21.), (OVER, 9.));
        let here = t.cars[0].clone();
        assert!(!here.belongs_away());
        let there = Carriage { away: Some(Away { body: Some(3) }), ..here };
        assert!(there.belongs_away());
        let mut t = t;
        t.cars[0] = there;
        t.cars[0].body = None;
        let seen = mirror(&t, OVER, NETHER, true).unwrap();
        assert!(seen.cars[0].away.is_none() && !seen.cars[0].belongs_away());
    }
}
