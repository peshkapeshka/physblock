//! Create 6.0.10 (MIT): Carriage.DimensionalCarriageEntity (updateCutoff,
//! minAllowedLocalCoord/maxAllowedLocalCoord, updatePassengerLoadout),
//! CarriageContraption (isHiddenInPortal, atSeam, withinVisible, getRenderedBlocks).
//!
//! Вагон в портале виден в обоих измерениях, каждая половина обрезана по плоскости портала.
//! Блоки вагона стоят на участке только одного измерения; во втором его показывает образ:
//! форма и виды блоков, снятые с настоящего тела. У образа свой номер тела для клиента.
use super::*;
use crate::railway::portal;
use crate::shape::{BodyShape, CellShape};
use crate::{client, next_rev};
use std::sync::Arc;

/// Видимая часть вагона: координата вдоль хода от первой тележки, вперёд — плюс.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Clip {
    first: IVec3,
    front: IVec3,
    min: i32,
    max: i32,
}
impl Clip {
    fn coord(&self, p: IVec3) -> i32 {
        (self.first - p).dot(self.front)
    }
    fn whole(&self) -> bool {
        self.min == i32::MIN && self.max == i32::MAX
    }
    /// `isHiddenInPortal`: за порталом или на шве.
    pub(crate) fn hidden(&self, p: IVec3) -> bool {
        let c = self.coord(p);
        !self.whole() && (c <= self.min || c >= self.max)
    }
    /// `atSeam`: здесь рисуется фиолетовое стекло.
    pub(crate) fn seam(&self, p: IVec3) -> bool {
        let c = self.coord(p);
        !self.whole() && (c == self.min || c == self.max)
    }
    /// `isLocalCoordWithin`: место пассажира ещё на этой стороне.
    pub(super) fn within(&self, p: IVec3) -> bool {
        (self.min..=self.max).contains(&self.coord(p))
    }
    /// `gap` — от крайней оси этой стороны до портала; `lead` — эта ось первая.
    fn new(c: &Carriage, front: IVec3, lead: bool, gap: f64) -> Option<Self> {
        let first = *c.bogeys.first()?;
        let spacing = f64::from((*c.bogeys.last()? - first).dot(front).abs());
        // Две половины колёсной базы по одному блоку.
        let anchor = spacing + 2.;
        let near = (1. - gap / anchor).clamp(0., 1.);
        let (mut min, mut max) = (i32::MIN, i32::MAX);
        if near > 0. {
            if lead {
                min = if near >= 1. { i32::MAX } else { (-spacing - 1. + anchor * near).floor() as i32 };
            } else {
                max = if near >= 1. { i32::MIN } else { (-spacing - 1. + anchor * (1. - near)).ceil() as i32 };
            }
        }
        Some(Self { first, front, min, max })
    }
}

type Key = (u128, usize);
/// Вагон в портале со стороны одного измерения.
struct Side {
    id: u64,
    pose: BodyPose,
    prev: BodyPose,
    older: BodyPose,
    clip: Clip,
    /// Конец портала в этом измерении.
    gate: DVec3,
    /// Блоки вагона стоят в этом измерении: образ не нужен.
    real: bool,
    rev: u64,
    /// Чем собрана форма образа: обрезка и ревизия снимка.
    built: Option<(Clip, u64)>,
    shape: Arc<BodyShape>,
    players: usize,
}
/// Снимок блоков вагона.
struct Image {
    rev: u64,
    source: (String, u64, u64),
    visuals: Arc<Vec<(IVec3, BlockState)>>,
    cells: Arc<Vec<(client::NetCell, CellShape)>>,
    extras: HashMap<IVec3, String>,
}
/// Клетки тела, которые у портала ни с чем не сталкиваются (`ahead` — передние).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Mask {
    first: IVec3,
    front: IVec3,
    ahead: bool,
    from: i32,
}
impl Mask {
    fn covers(&self, p: IVec3) -> bool {
        let c = (self.first - p).dot(self.front);
        if self.ahead { c > self.from } else { c < self.from }
    }
}
#[derive(Default)]
struct Table {
    sides: HashMap<(String, u128, usize), Side>,
    images: HashMap<Key, Image>,
    masks: HashMap<(String, u64), (Mask, u64)>,
    gates: HashMap<String, Vec<DVec3>>,
    next: u64,
}
/// Порядок замков: таблица поездов — раньше этой.
static TABLE: LazyLock<Mutex<Table>> = LazyLock::new(Default::default);
fn table() -> std::sync::MutexGuard<'static, Table> {
    TABLE.lock().unwrap_or_else(|e| e.into_inner())
}
/// Номера образов не пересекаются с номерами тел.
const FIRST_ID: u64 = 1 << 62;
pub(crate) fn is_ghost(id: u64) -> bool {
    id >= FIRST_ID
}

fn spans(c: &Carriage) -> bool {
    let side = |a: Option<&Axle>| a.map(|a| network::home_at(a.contact));
    side(c.axles.first()) != side(c.axles.last())
}
pub(super) fn straddles(t: &Train) -> bool {
    t.cars.iter().any(spans)
}
/// Есть чем заняться и без единого тела: образы здесь или свои вагоны во втором измерении.
pub(crate) fn active(dim: &str) -> bool {
    db().get(dim).is_some_and(|l| l.trains.values().flat_map(|t| &t.cars).any(|c| c.away.is_some()))
        || table().sides.keys().any(|k| k.0 == dim)
}

/// Обе стороны вагона: (поза, видимая часть, портал) дома и во втором измерении.
fn sides(dim: &str, other: &str, g: &Network, c: &Carriage, front: IVec3) -> Option<[(BodyPose, Clip, DVec3); 2]> {
    let mut out = vec![];
    for away in [false, true] {
        let ((origin, rotation), gate) = transfer::placed_side(dim, g, c, front, away)?;
        let gate = gate?;
        let lead = network::home_at(c.axles.first()?.contact) != away;
        let axle = if lead { c.axles.first()? } else { c.axles.last()? };
        let clip = Clip::new(c, front, lead, travel::sample(g, axle.pos)?.0.distance(gate))?;
        let gate = if away { network::convert(gate, dim, other) } else { gate };
        out.push((BodyPose { origin, rotation, com_local: DVec3::ZERO }, clip, gate));
    }
    out.try_into().ok()
}
/// После хода поездов, записанных в `dim`: где теперь половины их вагонов.
pub(super) fn refresh(dim: &str) {
    let Some(other) = portal::linked(dim) else { return };
    enum Now {
        Whole,
        Same,
        Split([(BodyPose, Clip, DVec3); 2]),
    }
    let mut cars = vec![];
    let mut known = HashSet::new();
    {
        let all = db();
        for (d, l) in all.iter() {
            known.extend(l.trains.keys().copied());
            if d != dim {
                continue;
            }
            for t in l.trains.values() {
                for (i, c) in t.cars.iter().enumerate() {
                    let now = if !spans(c) {
                        Now::Whole
                    } else {
                        c.axles
                            .first()
                            .and_then(|a| network::graph(dim, a.pos.graph))
                            .and_then(|g| sides(dim, other, &g, c, t.front))
                            .map_or(Now::Same, Now::Split)
                    };
                    cars.push(((t.id, i), now));
                }
            }
        }
    }
    let mut table = table();
    let Table { sides, images, next, .. } = &mut *table;
    for ((train, car), now) in cars {
        for (n, d) in [dim, other].into_iter().enumerate() {
            let key = (d.to_owned(), train, car);
            match &now {
                Now::Whole => {
                    sides.remove(&key);
                }
                Now::Same => {
                    if let Some(s) = sides.get_mut(&key) {
                        (s.older, s.prev) = (s.prev, s.pose);
                    }
                }
                Now::Split(both) => {
                    let (pose, clip, gate) = both[n];
                    let s = sides.entry(key).or_insert_with(|| {
                        *next += 1;
                        Side {
                            id: FIRST_ID + *next,
                            pose,
                            prev: pose,
                            older: pose,
                            clip,
                            gate,
                            real: false,
                            rev: 0,
                            built: None,
                            shape: Arc::default(),
                            players: 0,
                        }
                    });
                    (s.older, s.prev, s.pose) = (s.prev, s.pose, pose);
                    (s.clip, s.gate) = (clip, gate);
                }
            }
        }
    }
    sides.retain(|k, _| known.contains(&k.1));
    images.retain(|k, _| sides.keys().any(|s| (s.1, s.2) == *k));
}

/// Снять образ с настоящего тела вагона.
pub(super) fn capture(h: &dyn Host, dim: &str, w: &LevelWorld, key: Key, body: u64) {
    let Some(sub) = w.subs.get(&body) else { return };
    let source = (dim.to_owned(), body, sub.rev);
    let old = table().images.get(&key).map(|i| (i.source.clone(), i.rev, i.cells.clone()));
    let (rev, cells) = match old.filter(|o| o.0 == source) {
        Some((_, rev, cells)) => (rev, cells),
        None => {
            let Some(b) = w.scene.body(body) else { return };
            let cells = crate::net_cells(h, dim, body, b, sub)
                .into_iter()
                .filter_map(|mut c| {
                    c.train_edit = false;
                    let boxes = b.specs.get(&IVec3::new(c.x, c.y, c.z))?.boxes.clone();
                    Some((c, CellShape { boxes }))
                })
                .collect();
            (next_rev(), Arc::new(cells))
        }
    };
    let visuals = sub
        .visuals
        .iter()
        .filter(|v| !is_air(&block_id(h, v.state)))
        .map(|v| (v.local, v.state))
        .collect();
    let mut t = table();
    let extras = t.images.remove(&key).map(|i| i.extras).unwrap_or_default();
    t.images.insert(key, Image { rev, source, visuals: Arc::new(visuals), cells, extras });
}

/// Настоящие вагоны этого измерения: (поезд, номер вагона, тело).
fn bodies(dim: &str, w: &LevelWorld) -> Vec<(Key, u64)> {
    transfer::cars_in(&db(), dim)
        .flat_map(|(t, _, home)| {
            t.cars.iter().enumerate().filter(move |(_, c)| c.away.is_none() == home).filter_map(move |(i, c)| Some(((t.id, i), c.body_in(home)?)))
        })
        .collect::<BTreeMap<_, _>>()
        .into_iter()
        .filter(|(_, b)| w.subs.contains_key(b))
        .collect()
}
/// Обрезать настоящие вагоны измерения и собрать форму его образов.
pub(super) fn apply(h: &dyn Host, dim: &str, w: &mut LevelWorld) {
    let real: HashMap<Key, u64> = bodies(dim, w).into_iter().collect();
    let clips: Vec<_> = {
        let mut t = table();
        t.sides
            .iter_mut()
            .filter(|(k, _)| k.0 == dim)
            .map(|(k, s)| {
                let body = real.get(&(k.1, k.2)).copied();
                s.real = body.is_some();
                ((k.1, k.2), body, s.clip)
            })
            .collect()
    };
    let cut: HashMap<u64, Clip> = clips.iter().filter(|c| !c.2.whole()).filter_map(|c| Some((c.1?, c.2))).collect();
    for &(key, body, _) in &clips {
        if let Some(b) = body {
            capture(h, dim, w, key, b);
        }
    }
    for (id, sub) in w.subs.iter_mut().filter(|(_, s)| s.train.is_some()) {
        let clip = cut.get(id).copied();
        if sub.clip == clip {
            continue;
        }
        sub.clip = clip;
        let old = sub.rev;
        sub.rev = next_rev();
        // Блоки те же: снимок и маску заново собирать незачем.
        let mut t = table();
        for i in t.images.values_mut() {
            if i.source.0 == dim && i.source.1 == *id && i.source.2 == old {
                i.source.2 = sub.rev;
            }
        }
        if let Some(m) = t.masks.get_mut(&(dim.to_owned(), *id)).filter(|m| m.1 == old) {
            m.1 = sub.rev;
        }
    }
    let mut t = table();
    let Table { sides, images, .. } = &mut *t;
    for (k, s) in sides.iter_mut().filter(|(k, s)| k.0 == dim && !s.real) {
        let Some(i) = images.get(&(k.1, k.2)) else { continue };
        if s.built == Some((s.clip, i.rev)) {
            continue;
        }
        s.built = Some((s.clip, i.rev));
        s.rev = next_rev();
        let cells = i.cells.iter().map(|(c, b)| (IVec3::new(c.x, c.y, c.z), b)).filter(|(p, _)| !s.clip.hidden(*p));
        s.shape = Arc::new(BodyShape::new(cells.map(|(p, b)| (p, b.clone())).collect()));
    }
}

/// Насколько раньше портала вагон перестаёт сталкиваться: больше хода за тик.
const MARGIN: f64 = 3.;
/// Маска вагона у портала `gate`: поза, оси этого измерения.
fn mask(c: &Carriage, front: IVec3, pose: &BodyPose, own: &[(DVec3, DVec3)], gates: &[DVec3]) -> Option<Mask> {
    let first = *c.bogeys.first()?;
    let (gate, near, tangent, gap) = gates
        .iter()
        .flat_map(|&g| own.iter().map(move |&(p, t)| (g, p, t, g.distance(p))))
        .min_by(|a, b| a.3.total_cmp(&b.3))?;
    let forward = pose.rotation * -front.as_dvec3();
    let out = (gate - near).try_normalize().unwrap_or(tangent);
    let along = out.dot(forward);
    if gap > 24. || along.abs() < 0.5 {
        return None;
    }
    let at = (first.as_dvec3() + 0.5 - pose.to_local(gate)).dot(front.as_dvec3());
    let ahead = if near == gate && own.len() > 1 {
        // Ось ровно в портале: вагон там, где остальные оси.
        let mid = own.iter().map(|o| o.0).sum::<DVec3>() / own.len() as f64;
        (gate - mid).dot(forward) >= 0.
    } else {
        along > 0.
    };
    let from = if ahead { (at - MARGIN).floor() } else { (at + MARGIN).ceil() } as i32;
    let m = Mask { first, front, ahead, from };
    c.cells.iter().any(|&p| m.covers(p)).then_some(m)
}
/// В Create поезд не сталкивается с блоками мира. Здесь сталкивается, и вагон упирался бы в
/// рамку портала и в стену за ним: у портала его клетки проходят насквозь.
pub(super) fn soften(dim: &str, w: &mut LevelWorld, scan: bool) {
    let Some(other) = portal::linked(dim) else { return };
    let gates = {
        let known = table().gates.get(dim).cloned();
        match known.filter(|_| !scan) {
            Some(g) => g,
            None => {
                let g: Vec<_> = network::portals(dim).into_iter().map(|p| p.0).collect();
                table().gates.insert(dim.to_owned(), g.clone());
                g
            }
        }
    };
    let mut want = HashMap::new();
    if !gates.is_empty() {
        for (t, c, home) in transfer::cars_in(&db(), dim) {
            let Some((id, pose)) = c.body_in(home).and_then(|b| Some((b, w.scene.pose(b)?))) else { continue };
            let own: Vec<_> = c
                .axles
                .iter()
                .filter(|a| network::home_at(a.contact) == home)
                .map(|a| (if home { a.contact } else { network::convert(a.contact, other, dim) }, a.tangent))
                .collect();
            if let Some(m) = mask(c, t.front, &pose, &own, &gates) {
                want.insert(id, m);
            }
        }
    }
    let old: Vec<_> = table().masks.iter().filter(|(k, _)| k.0 == dim).map(|(k, m)| (k.1, *m)).collect();
    for &(id, _) in &old {
        if !want.contains_key(&id) {
            w.scene.pass_through(id, |_| false);
            table().masks.remove(&(dim.to_owned(), id));
        }
    }
    for (id, m) in want {
        let Some(rev) = w.subs.get(&id).map(|s| s.rev) else { continue };
        if old.iter().any(|o| *o == (id, (m, rev))) {
            continue;
        }
        w.scene.pass_through(id, |p| m.covers(p));
        table().masks.insert((dim.to_owned(), id), (m, rev));
    }
}

/// Образ вагона, видимый в измерении.
#[derive(Clone)]
pub(crate) struct Ghost {
    pub id: u64,
    pub train: u128,
    pub car: usize,
    pub rev: u64,
    pub clip: Clip,
    pub pose: BodyPose,
    pub prev: BodyPose,
    pub older: BodyPose,
    pub shape: Arc<BodyShape>,
    pub visuals: Arc<Vec<(IVec3, BlockState)>>,
    cells: Arc<Vec<(client::NetCell, CellShape)>>,
    extras: HashMap<IVec3, String>,
}
impl Ghost {
    pub(crate) fn message(&self, dim: &str) -> client::ShapeMsg {
        let cells = self.cells.iter().map(|c| &c.0).filter(|c| !self.clip.hidden(IVec3::new(c.x, c.y, c.z)));
        client::ShapeMsg { train: true, dim: dim.to_owned(), body: self.id as i64, cells: cells.cloned().collect() }
    }
    pub(crate) fn extra(&self, p: IVec3) -> String {
        self.extras.get(&p).cloned().unwrap_or_default()
    }
}
pub(crate) fn ghosts(dim: &str) -> Vec<Ghost> {
    let t = table();
    let mut out: Vec<_> = t
        .sides
        .iter()
        .filter(|(k, s)| k.0 == dim && !s.real && s.built.is_some())
        .filter_map(|(k, s)| {
            let i = t.images.get(&(k.1, k.2))?;
            Some(Ghost {
                id: s.id,
                train: k.1,
                car: k.2,
                rev: s.rev,
                clip: s.clip,
                pose: s.pose,
                prev: s.prev,
                older: s.older,
                shape: s.shape.clone(),
                visuals: i.visuals.clone(),
                cells: i.cells.clone(),
                extras: i.extras.clone(),
            })
        })
        .collect();
    out.sort_by_key(|g| g.id);
    out
}
/// Доп. данные механизмов вагона для клиента: с настоящего тела — образу.
pub(crate) fn remember_extra(dim: &str, body: u64, p: IVec3, extra: &str) {
    let mut t = table();
    for i in t.images.values_mut().filter(|i| i.source.0 == dim && i.source.1 == body) {
        i.extras.insert(p, extra.to_owned());
    }
}
/// Вид блоков обрезанного вагона: спрятанные не рисуются, на шве — фиолетовое стекло.
pub(crate) fn look(clip: Option<Clip>, p: IVec3, state: BlockState, seam: Option<BlockState>) -> Option<BlockState> {
    match clip {
        Some(c) if c.seam(p) => seam,
        Some(c) if c.hidden(p) => None,
        _ => Some(state),
    }
}
pub(crate) fn seam_state(h: &dyn Host) -> Option<BlockState> {
    h.block_state_id("minecraft:purple_stained_glass")
}

/// Срез вагона порталом для частиц (`updateRenderedPortalCutoff`).
pub(super) struct Slice {
    pub gate: DVec3,
    /// Ход вагона за тик.
    pub speed: f64,
    /// Блоки шва от первой тележки, без сдвига вдоль хода.
    pub cells: Vec<DVec3>,
}
pub(super) fn slice(dim: &str, train: u128, car: usize) -> Option<Slice> {
    let t = table();
    let s = t.sides.get(&(dim.to_owned(), train, car))?;
    let i = t.images.get(&(train, car))?;
    let cells: Vec<_> = i
        .visuals
        .iter()
        .filter(|v| s.clip.seam(v.0))
        .map(|v| s.pose.rotation * (v.0 - s.clip.first + s.clip.front * s.clip.coord(v.0)).as_dvec3())
        .collect();
    (!cells.is_empty()).then(|| Slice { gate: s.gate, speed: s.pose.origin.distance(s.prev.origin), cells })
}

/// Поза образа вагона и вид его блока.
pub(super) fn ghost_cell(dim: &str, train: u128, car: usize, p: IVec3) -> Option<(BodyPose, Option<BlockState>)> {
    let t = table();
    let s = t.sides.get(&(dim.to_owned(), train, car)).filter(|s| !s.real && s.built.is_some())?;
    let i = t.images.get(&(train, car))?;
    Some((s.pose, i.visuals.iter().find(|v| v.0 == p).map(|v| v.1)))
}
/// Место пассажира: поза образа (None — здесь настоящий вагон) и видимая часть.
pub(super) fn place(dim: &str, train: u128, car: usize) -> Option<(Option<BodyPose>, Clip)> {
    let t = table();
    let s = t.sides.get(&(dim.to_owned(), train, car))?;
    Some(((!s.real).then_some(s.pose), s.clip))
}
pub(super) fn ghost_id(dim: &str, train: u128, car: usize) -> Option<u64> {
    table().sides.get(&(dim.to_owned(), train, car)).filter(|s| !s.real).map(|s| s.id)
}
pub(super) fn set_players(dim: &str, count: &HashMap<Key, usize>) {
    for (k, s) in table().sides.iter_mut().filter(|(k, _)| k.0 == dim) {
        s.players = count.get(&(k.1, k.2)).copied().unwrap_or(0);
    }
}
/// Игроки в тех половинах вагонов, где настоящих блоков нет.
pub(super) fn players(train: u128) -> usize {
    table().sides.iter().filter(|(k, s)| k.1 == train && !s.real).map(|(_, s)| s.players).sum()
}
pub(super) fn unload(dim: &str) {
    let mut t = table();
    t.sides.retain(|k, _| k.0 != dim);
    t.masks.retain(|k, _| k.0 != dim);
    t.gates.remove(dim);
}
/// Клик по образу. Истина — номер принадлежит образу, и больше его никто не обработает.
pub(crate) fn click(h: &mut dyn ServerHost, dim: &str, m: &client::ActionMsg, p: PlayerRef) -> bool {
    let id = m.body as u64;
    if !is_ghost(id) {
        return false;
    }
    let cell = IVec3::new(m.x, m.y, m.z);
    let Some(g) = ghosts(dim).into_iter().find(|g| g.id == id).filter(|g| !g.clip.hidden(cell)) else { return true };
    let near = p.entity().eye_position(h).is_some_and(|e| v3(e).distance(g.pose.to_world(cell.as_dvec3() + 0.5)) <= 8.);
    let state = g.visuals.iter().find(|v| v.0 == cell).and_then(|v| h.block_state_string(v.1));
    let Some(state) = state.filter(|_| near && m.kind == client::ACTION_USE) else { return true };
    // Машинист ведёт поезд с любой половины вагона.
    if block_of(&state) == controls::ID && !journal::frozen(dim, g.train) {
        transfer::claim(dim, g.train);
        let _ = controls::take(h, dim, g.train, g.car, cell, &state, p);
    } else if crate::seat::is_seat(block_of(&state))
        && p.entity().is_shift_key_down(h) != Some(true)
    {
        let who = crate::seat::leashed(h, p).unwrap_or(p.entity());
        let _ = riders::seat(h, dim, g.train, g.car, cell, &g.pose, who);
    } else {
        // Прочее делает настоящий вагон, когда тикает его измерение.
        let source = table().images.get(&(g.train, g.car)).map(|i| i.source.clone());
        if let Some((home, body, _)) = source.filter(|_| !journal::frozen(dim, g.train)) {
            let look = p.entity().view_vector(h).map(v3).unwrap_or(DVec3::Z);
            let touch = Touch {
                body,
                cell,
                face: IVec3::new(m.nx, m.ny, m.nz),
                hit: DVec3::new(m.hx, m.hy, m.hz),
                eye: p.entity().eye_position(h).map(|e| g.pose.to_local(v3(e))).unwrap_or_default(),
                look: g.pose.rotation.inverse() * look,
                floor: m.floor,
                player: p.uuid(),
            };
            let mut q = TOUCHES.lock().unwrap_or_else(|e| e.into_inner());
            if q.len() < 256 {
                q.push((home, touch));
            }
        }
    }
    true
}

/// ПКМ по образу для блока настоящего вагона; всё — в сетке тела.
struct Touch {
    body: u64,
    cell: IVec3,
    face: IVec3,
    hit: DVec3,
    eye: DVec3,
    look: DVec3,
    floor: Option<i32>,
    player: u128,
}
static TOUCHES: Mutex<Vec<(String, Touch)>> = Mutex::new(Vec::new());
/// `MovingInteractionBehaviour` с другой стороны портала: двери, люки, рычаги, кнопки, панель
/// управления. Клик — пустой рукой: предметы игрока в этом измерении недоступны, меню движок
/// открывает только игроку того же измерения.
pub(super) fn touches(h: &mut dyn ServerHost, l: LevelRef, dim: &str, w: &LevelWorld) {
    let mine: Vec<_> = {
        let mut q = TOUCHES.lock().unwrap_or_else(|e| e.into_inner());
        q.extract_if(.., |t| t.0 == dim).map(|t| t.1).collect()
    };
    for t in mine {
        let Some(base) = w.subs.get(&t.body).filter(|s| s.plot_ready && s.train.is_some()).and_then(|s| s.plot) else { continue };
        let pos = base + t.cell;
        let Some(state) = l.block_state(h, pos.to_array()) else { continue };
        let Some(text) = h.block_state_string(state) else { continue };
        if block_of(&text) == crate::controls::ID {
            if let Some(p) = h.player(t.player) {
                crate::controls::body_click(h, l, dim, pos, p, t.floor);
            }
            continue;
        }
        if !crate::is_interactive(h, state) || h.block_entity(l, pos.to_array()).is_some() {
            continue;
        }
        let Some(fake) = h.fake_player(l, crate::plotsrv::FAKE, "physblock") else { continue };
        let (yaw, pitch) = crate::plotsrv::look_angles(t.look);
        let at = |v: DVec3| (base.as_dvec3() + v).to_array();
        let setup = mod_api::PlayerActionSetup::new(None, at(t.eye), yaw, pitch, false);
        let hit = mod_api::BlockHit::new(at(t.hit), t.face.to_array(), false);
        let _ = fake.perform_action_scoped(h, mod_api::PlayerAction::UseOn { hand: mod_api::Hand::Main, pos: pos.to_array(), hit }, setup);
        crate::plot::push_change(pos);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Вагон на двух тележках через 5 блоков, ход на −front.
    fn car() -> (Carriage, IVec3) {
        let (_, mut t) = super::super::tests::fixtures();
        let mut c = t.cars.remove(0);
        c.bogeys = vec![IVec3::ZERO, t.front * 5];
        c.cells = (-2..=7).map(|i| t.front * i).collect();
        (c, t.front)
    }
    #[test]
    fn cutoffs_are_the_original_numbers() {
        let (c, front) = car();
        // cutoff = 1 − 2/7: floor(−5 − 1 + 7·cutoff) = −1.
        let lead = Clip::new(&c, front, true, 2.).unwrap();
        assert_eq!((lead.min, lead.max), (-1, i32::MAX));
        let tail = Clip::new(&c, front, false, 2.5).unwrap();
        // cutoff + 1 = 2.5/7: ceil(−6 + 2.5) = −3.
        assert_eq!((tail.min, tail.max), (i32::MIN, -3));
        assert!(Clip::new(&c, front, true, 7.).unwrap().whole());
        assert!(Clip::new(&c, front, false, 9.).unwrap().whole());
        // Ось ровно в портале: на той стороне ещё ничего нет.
        let none = Clip::new(&c, front, true, 0.).unwrap();
        assert!(c.cells.iter().all(|&p| none.hidden(p)));
    }
    #[test]
    fn halves_meet_at_one_seam_and_never_overlap() {
        let (c, front) = car();
        for step in 1..70 {
            let gap = f64::from(step) / 10.;
            let lead = Clip::new(&c, front, true, gap).unwrap();
            let tail = Clip::new(&c, front, false, 7. - gap).unwrap();
            for &p in &c.cells {
                assert!(lead.hidden(p) || tail.hidden(p), "{gap} {p}");
                assert!(!(lead.hidden(p) && tail.hidden(p)) || lead.seam(p) || tail.seam(p), "{gap} {p}");
                assert!(lead.within(p) || tail.within(p), "{gap} {p}");
            }
        }
    }
    #[test]
    fn portal_slice_loses_only_the_shift_along_the_track() {
        let (c, front) = car();
        let clip = Clip::new(&c, front, true, 2.).unwrap();
        let p = front * 3 + IVec3::Y * 2;
        assert_eq!(p - clip.first + clip.front * clip.coord(p), IVec3::Y * 2);
    }
    #[test]
    fn whole_cars_show_every_block() {
        let (c, front) = car();
        let clip = Clip::new(&c, front, true, 100.).unwrap();
        assert!(c.cells.iter().all(|&p| !clip.hidden(p) && !clip.seam(p) && clip.within(p)));
    }
    #[test]
    fn both_sides_of_a_portal_get_the_same_car_cut_at_their_own_gate() {
        const OVER: &str = "minecraft:overworld";
        const NETHER: &str = "minecraft:the_nether";
        let (g, t) = transfer::tests::train_at((NETHER, 21.), (OVER, 9.));
        let [here, there] = sides(OVER, NETHER, &g, &t.cars[0], t.front).unwrap();
        assert!((there.0.origin - here.0.origin - DVec3::X * 10.).length() < 1e-9);
        assert!((here.2.x - 10.).abs() < 1e-9 && (there.2.x - 20.).abs() < 1e-9, "{} {}", here.2, there.2);
        // Хвост ещё здесь, голова уже там.
        assert!(here.1.min == i32::MIN && here.1.max < i32::MAX);
        assert!(there.1.max == i32::MAX && there.1.min > i32::MIN);
        // Видимое здесь — до портала, видимое там — за ним.
        for i in -4..=4 {
            let p = t.cars[0].bogeys[0] + t.front * i;
            let x = |s: &(BodyPose, Clip, DVec3)| s.0.to_world(p.as_dvec3() + 0.5).x - s.2.x;
            assert!(here.1.hidden(p) || x(&here) < 0.5, "{i} {}", x(&here));
            assert!(there.1.hidden(p) || x(&there) > -0.5, "{i} {}", x(&there));
        }
        let (_, whole) = transfer::tests::train_at((OVER, 8.), (OVER, 6.));
        assert!(!spans(&whole.cars[0]) && spans(&t.cars[0]));
    }
    #[test]
    fn a_ghost_is_shown_only_where_the_blocks_are_not() {
        let (c, front) = car();
        let dim = "test:halves";
        let pose = BodyPose { origin: DVec3::ZERO, rotation: DQuat::IDENTITY, com_local: DVec3::ZERO };
        let key = (dim.to_owned(), 77, 0);
        let clip = Clip::new(&c, front, true, 2.).unwrap();
        {
            let mut t = table();
            t.sides.insert(key.clone(), Side {
                id: FIRST_ID + 77, pose, prev: pose, older: pose, clip, gate: DVec3::ZERO, real: false,
                rev: 1, built: Some((clip, 1)), shape: Arc::default(), players: 2,
            });
            t.images.insert((77, 0), Image {
                rev: 1, source: (String::new(), 0, 0), visuals: Arc::default(), cells: Arc::default(), extras: HashMap::new(),
            });
        }
        assert_eq!(ghosts(dim).iter().map(|g| g.id).collect::<Vec<_>>(), [FIRST_ID + 77]);
        assert!(is_ghost(ghost_id(dim, 77, 0).unwrap()) && place(dim, 77, 0).unwrap().0.is_some());
        assert_eq!(players(77), 2);
        table().sides.get_mut(&key).unwrap().real = true;
        assert!(ghosts(dim).is_empty() && ghost_id(dim, 77, 0).is_none() && place(dim, 77, 0).unwrap().0.is_none());
        assert_eq!(players(77), 0);
        unload(dim);
        assert!(place(dim, 77, 0).is_none());
        table().images.remove(&(77, 0));
    }
    #[test]
    fn only_the_portal_end_of_a_car_passes_through() {
        let (c, front) = car();
        let pose = BodyPose { origin: DVec3::ZERO, rotation: DQuat::IDENTITY, com_local: DVec3::ZERO };
        let dir = -front.as_dvec3();
        let at = |d: f64| DVec3::splat(0.5) + dir * d;
        // Портал в 4 блоках перед первой осью: ближе 3 блоков к нему только нос.
        let own = [(at(1.), dir), (at(-6.), dir)];
        let m = mask(&c, front, &pose, &own, &[at(4.)]).unwrap();
        let free: Vec<_> = c.cells.iter().filter(|&&p| m.covers(p)).copied().collect();
        assert_eq!(free, [front * -2]);
        // Портал позади: проходит хвост.
        let m = mask(&c, front, &pose, &own, &[at(-8.)]).unwrap();
        assert!(!m.ahead && m.covers(front * 7) && !m.covers(IVec3::ZERO));
        assert!(mask(&c, front, &pose, &own, &[at(60.)]).is_none());
    }
}
