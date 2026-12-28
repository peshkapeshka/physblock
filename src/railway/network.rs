//! TrackPropagator, TrackGraph and GlobalRailwayManager, Create 6.0.10 (MIT).
//! Level attachment holds physical track cells plus durable graph identities. Nodes
//! and directed traversal incidences are rebuilt from these, without loading chunks.
//! Only actual block edits / first BE attachment enqueue work. Unloading a chunk
//! never removes its rails. Server thread never calls the host under the graph lock.
use super::*;
use mod_api::{AttachmentCodec, AttachmentType, Holder};
use std::collections::{BTreeMap as Map, BTreeSet as Set};
use std::sync::{Arc, LazyLock, Mutex};

type Point = [i32; 3]; // graph coordinates in half blocks
type Pos = [i32; 3]; // block coordinates
type Chunk = [i32; 2];
fn chunk(p: Pos) -> Chunk {
    [p[0].div_euclid(16), p[2].div_euclid(16)]
}
// A sparse map of chunks avoids scanning the whole dimension after importing
// or repairing a region. These limits apply to this global cache, not to rails
// in the world. Never truncate a stored graph: fail read-only and say why.
const MAX_RAILS: usize = 131_072;
const MAX_CURVE_ENDS: usize = 65_536;
/// Create держит один граф на все измерения. Здесь у каждого измерения свой вид: чужие
/// пути видны в нём со сдвигом по X, больше любой координаты мира (в половинах блока).
pub(super) const SHIFT: i32 = 1 << 27;
fn number(dim: &str) -> i32 {
    i32::from(dim == "minecraft:the_nether")
}
/// Сдвиг точек измерения `of` в виде измерения `view` (в половинах блока).
fn offset(of: &str, view: &str) -> i32 {
    (number(of) - number(view)) * SHIFT
}
/// Точка графа принадлежит этому же измерению.
pub(super) fn home(k: Point) -> bool {
    k[0].unsigned_abs() <= SHIFT as u32 / 2
}
/// То же для точки в блоках.
pub(super) fn home_at(p: DVec3) -> bool {
    p.x.abs() <= f64::from(SHIFT / 4)
}
/// Точка (блоки) вида `from` в виде `to`. Сдвиг одинаков и для своих, и для чужих точек.
pub(super) fn convert(p: DVec3, from: &str, to: &str) -> DVec3 {
    p + DVec3::X * (f64::from(offset(from, to)) / 2.)
}
pub(super) fn convert_cell(p: IVec3, from: &str, to: &str) -> IVec3 {
    p + IVec3::X * (offset(from, to) / 2)
}
pub(super) fn convert_node(k: Point, from: &str, to: &str) -> Point {
    [k[0] + offset(from, to), k[1], k[2]]
}
/// Тот же направленный отрезок в графе второго измерения.
pub(super) fn convert_edge(e: EdgePosition, from: &str, to: &str) -> Option<EdgePosition> {
    let nodes = e.nodes.map(|k| convert_node(k, from, to));
    let lk = lock();
    let w = lk.worlds.get(to)?;
    let graph = *w.ids.get(&nodes[0])?;
    let len = super::travel::edge(w.graphs.get(&graph)?, nodes)?.length;
    Some(EdgePosition {
        graph,
        nodes,
        distance: e.distance.clamp(0., len),
    })
}
fn move_curve(c: Curve, blocks: i32) -> Curve {
    let end = |mut e: End| {
        e.pos.x += blocks;
        e.point.x += f64::from(blocks);
        e
    };
    Curve {
        a: end(c.a),
        b: end(c.b),
        ..c
    }
}
#[derive(Clone, Debug, PartialEq)]
struct Cell {
    shape: String,
    curves: Vec<(Curve, bool)>,
    /// Путь по другую сторону портала (в координатах своего измерения).
    portal: Option<Pos>,
}
#[derive(Clone, Copy)]
struct Piece {
    ends: [Point; 2],
    length: f64,
    turn: Option<Curve>,
    portal: bool,
}
impl Piece {
    fn other(&self, k: Point) -> Point {
        if self.ends[0] == k {
            self.ends[1]
        } else {
            self.ends[0]
        }
    }
}
#[derive(Default, Debug)]
pub(super) struct Edge {
    pub ends: [Point; 2],
    pub length: f64,
    pub curve: Option<Curve>,
    /// `TrackEdge.interDimensional`: длина 0, направление не проверяется.
    pub portal: bool,
}
#[derive(Default)]
pub(super) struct Network {
    pub edges: Vec<Edge>,
    pub nodes: Map<Point, Vec<usize>>,
}
#[derive(Default)]
struct World {
    cells: Map<Pos, Cell>,
    stops: Map<Pos, station::Stop>,
    /// Сдвинутые копии путей и станций второго измерения. Остаются, когда то закрылось.
    far: Map<Pos, Cell>,
    far_stops: Map<Pos, station::Stop>,
    ids: Map<Point, u128>,
    graphs: Map<u128, Arc<Network>>,
    unsaved: bool,
    by_chunk: Map<Chunk, Vec<Pos>>,
    retry: u8,
}
impl World {
    fn cell(&self, p: &Pos) -> Option<&Cell> {
        self.cells.get(p).or_else(|| self.far.get(p))
    }
    fn all_stops(&self) -> impl Iterator<Item = (&Pos, &station::Stop)> {
        self.stops.iter().chain(&self.far_stops)
    }
    /// Конец пути, обращённый к порталу.
    fn portal_end(p: Pos, shape: &str) -> Option<Point> {
        let f = portal::facing(shape)?;
        Some((IVec3::from_array(p) * 2 + IVec3::new(1, 0, 1) + f).to_array())
    }
    /// Порталы, у которых обе стороны привязаны друг к другу.
    fn portals(&self) -> Vec<(Point, Point)> {
        let sign = self.far.keys().next().map_or(1, |k| k[0].signum()) * (SHIFT / 2);
        self.cells
            .iter()
            .filter_map(|(&p, c)| {
                let mut q = c.portal?;
                q[0] += sign;
                let o = self.far.get(&q)?;
                (o.portal? == p).then_some(())?;
                Some((Self::portal_end(p, &c.shape)?, Self::portal_end(q, &o.shape)?))
            })
            .collect()
    }
    fn raw(&self) -> Vec<Piece> {
        let mut pcs: Vec<_> = self
            .portals()
            .into_iter()
            .map(|(a, b)| Piece {
                ends: [a, b],
                length: 0.,
                turn: None,
                portal: true,
            })
            .collect();
        let mut reciprocal = Map::new();
        for (&p, cell) in self.cells.iter().chain(&self.far) {
            for &(c, primary) in &cell.curves {
                if !primary && c.b.pos.to_array() == p {
                    reciprocal.insert((c.a.pos.to_array(), p), c);
                }
            }
        }
        for (&p, cell) in self.cells.iter().chain(&self.far) {
            for [a, b] in local_edges(IVec3::from_array(p), &cell.shape) {
                pcs.push(Piece {
                    ends: [a.to_array(), b.to_array()],
                    length: a.as_dvec3().distance(b.as_dvec3()) / 2.,
                    turn: None,
                    portal: false,
                });
            }
            for &(c, primary) in &cell.curves {
                if !primary
                    || c.a.pos.to_array() != p
                    || reciprocal.get(&(p, c.b.pos.to_array())) != Some(&c)
                {
                    continue;
                }
                pcs.push(Piece {
                    ends: [
                        graph::key(c.a.point).to_array(),
                        graph::key(c.b.point).to_array(),
                    ],
                    length: c.length(),
                    turn: Some(c),
                    portal: false,
                });
            }
        }
        pcs
    }
    fn rebuild(&mut self) {
        self.by_chunk.clear();
        for &p in self.cells.keys().chain(self.stops.keys()) {
            self.by_chunk.entry(chunk(p)).or_default().push(p);
        }
        let pieces = self.raw();
        let mut adj: Map<Point, Vec<usize>> = Map::new();
        for (i, edge) in pieces.iter().enumerate() {
            for &k in &edge.ends {
                adj.entry(k).or_default().push(i);
            }
        }
        // Find components and retain a previous id on merge/split. The larger overlap
        // wins globally so a one-block spur cannot steal the identity of its old main line.
        // Чужая сеть, которая сюда не выходит, в этом виде не нужна.
        let mut comp = Map::new();
        let mut history = vec![];
        let mut nc = 0;
        for &a in adj.keys() {
            if comp.contains_key(&a) || !home(a) {
                continue;
            }
            let mut count: Map<u128, usize> = Map::new();
            let mut stack = vec![a];
            comp.insert(a, nc);
            while let Some(k) = stack.pop() {
                if let Some(&u) = self.ids.get(&k) {
                    *count.entry(u).or_default() += 1;
                }
                for &i in &adj[&k] {
                    let b = pieces[i].other(k);
                    if let std::collections::btree_map::Entry::Vacant(e) = comp.entry(b) {
                        e.insert(nc);
                        stack.push(b);
                    }
                }
            }
            for (u, n) in count {
                history.push((std::cmp::Reverse(n), u, nc));
            }
            nc += 1;
        }
        history.sort_unstable();
        let mut used = Set::new();
        let mut ids = vec![None; nc];
        for (_, id, i) in history {
            if ids[i].is_none() && used.insert(id) {
                ids[i] = Some(id);
            }
        }
        for id in &mut ids {
            if id.is_none() {
                loop {
                    let x = crate::stocklink::random_uuid();
                    if used.insert(x) {
                        *id = Some(x);
                        break;
                    }
                }
            }
        }
        self.ids = comp.iter().map(|(&p, &i)| (p, ids[i].unwrap())).collect();
        self.graphs.clear();
        let mut nodes: Set<Point> = adj
            .iter()
            .filter(|(p, _)| comp.contains_key(*p))
            .filter_map(|(&p, slots)| {
                if slots.len() != 2
                    || slots.iter().any(|&i| pieces[i].turn.is_some() || pieces[i].portal)
                {
                    return Some(p);
                }
                let vec = |k: Point| {
                    (IVec3::from_array(k) - IVec3::from_array(p))
                        .as_dvec3()
                        .normalize_or_zero()
                };
                if vec(pieces[slots[0]].other(p))
                    .dot(vec(pieces[slots[1]].other(p)))
                    .abs()
                    < 7. / 8.
                {
                    return Some(p);
                }
                let major = if p[0].rem_euclid(2) == 1 && p[2].rem_euclid(2) == 0 {
                    p[2]
                } else {
                    p[0]
                };
                ((i64::from(major) + 1).div_euclid(2) % 16 == 0).then_some(p)
            })
            .collect();
        // A closed component without any axis/direction/periodic breakpoint still has
        // a starting incidence. Preserves its length rather than silently discarding it.
        let present: Set<_> = nodes.iter().map(|p| comp[p]).collect();
        let mut missing: Set<_> = (0..nc).filter(|i| !present.contains(i)).collect();
        for (&p, &i) in &comp {
            if missing.remove(&i) {
                nodes.insert(p);
            }
        }
        let mut visited = vec![false; pieces.len()];
        for &start in &nodes {
            let g = Arc::get_mut(self.graphs.entry(self.ids[&start]).or_default())
                .expect("new graph not yet published");
            for &i in &adj[&start] {
                if visited[i] {
                    continue;
                }
                let mut end = start;
                let mut n = i;
                let mut length = 0.;
                let mut curve = None;
                loop {
                    debug_assert!(!visited[n]);
                    visited[n] = true;
                    let e = pieces[n];
                    length += e.length;
                    curve = curve.or(e.turn);
                    end = e.other(end);
                    if nodes.contains(&end) {
                        break;
                    }
                    n = *adj[&end].iter().find(|&&j| j != n).expect("degree two");
                }
                let idx = g.edges.len();
                g.edges.push(Edge {
                    ends: [start, end],
                    length,
                    curve,
                    portal: pieces[i].portal,
                });
                for k in [start, end] {
                    g.nodes.entry(k).or_default().push(idx);
                }
            }
        }
    }
    fn encode(&self) -> Compound {
        let mut tag = Compound::new();
        tag.insert("Version".into(), Tag::Int(1));
        let mut cells = vec![];
        for (p, c) in &self.cells {
            let mut r = Compound::new();
            r.insert("P".into(), Tag::IntArray(p.to_vec()));
            r.insert("S".into(), Tag::String(c.shape.as_str().into()));
            if !c.curves.is_empty() {
                r.insert(DATA.into(), pack(&c.curves));
            }
            if let Some(q) = c.portal {
                r.insert("L".into(), Tag::IntArray(q.to_vec()));
            }
            cells.push(Tag::Compound(r));
        }
        tag.insert("Rails".into(), Tag::List(cells));
        // One anchor per connected component suffices when restoring its unchanged cells.
        let mut ids = vec![];
        for (&id, g) in &self.graphs {
            if let Some(p) = g.nodes.keys().find(|p| home(**p)) {
                let mut r = Compound::new();
                r.insert("P".into(), Tag::IntArray(p.to_vec()));
                r.insert("Id".into(), crate::stocklink::uuid_tag(id));
                ids.push(Tag::Compound(r));
            }
        }
        tag.insert("Graphs".into(), Tag::List(ids));
        if !self.stops.is_empty() {
            let stops = self
                .stops
                .iter()
                .map(|(&p, stop)| {
                    let mut c = stop.nbt(IVec3::from_array(p));
                    c.insert("P".into(), Tag::IntArray(p.to_vec()));
                    Tag::Compound(c)
                })
                .collect();
            tag.insert("Stations".into(), Tag::List(stops));
        }
        tag
    }
    fn decode(t: &Compound) -> Option<Self> {
        let mut w = Self::default();
        let Some(Tag::Int(1)) = t.get(&"Version".into()) else {
            return None;
        };
        fn pt(c: &Compound) -> Option<Point> {
            let Tag::IntArray(p) = c.get(&"P".into())? else {
                return None;
            };
            p.as_slice().try_into().ok()
        }
        let Tag::List(rows) = t.get(&"Rails".into())? else {
            return None;
        };
        if rows.len() > MAX_RAILS {
            return None;
        }
        let mut ends = 0usize;
        for row in rows {
            let Tag::Compound(r) = row else { return None };
            if let Some(Tag::List(curves)) = r.get(&DATA.into()) {
                ends = ends.checked_add(curves.len())?;
                if ends > MAX_CURVE_ENDS {
                    return None;
                }
            }
            let p = pt(r)?;
            let Tag::String(s) = r.get(&"S".into())? else {
                return None;
            };
            let shape = s.to_string_lossy();
            if axes(&shape).is_empty() || p.iter().any(|&n| n.unsigned_abs() > 32_000_000) {
                return None;
            }
            w.cells.insert(
                p,
                Cell {
                    shape,
                    curves: read(r),
                    portal: match r.get(&"L".into()) {
                        Some(Tag::IntArray(q)) => q.as_slice().try_into().ok(),
                        _ => None,
                    },
                },
            );
        }
        let Tag::List(rows) = t.get(&"Graphs".into())? else {
            return None;
        };
        if rows.len() > w.cells.len() {
            return None;
        }
        for row in rows {
            let Tag::Compound(r) = row else { return None };
            w.ids
                .insert(pt(r)?, crate::stocklink::uuid_from(r.get(&"Id".into()))?);
        }
        if let Some(Tag::List(rows)) = t.get(&"Stations".into()) {
            if rows.len() > MAX_RAILS {
                return None;
            }
            for row in rows {
                let Tag::Compound(r) = row else { return None };
                let p = pt(r)?;
                w.stops
                    .insert(p, station::Stop::read(IVec3::from_array(p), r)?);
            }
        }
        w.rebuild();
        Some(w)
    }
}
static SAVED: AttachmentType<Compound> = AttachmentType {
    namespace: "physblock",
    name: "railway_graph",
    default: Compound::new,
    codec: Some(AttachmentCodec {
        encode: |c| Ok(c.clone()),
        decode: |c| Ok(c.clone()),
    }),
    copy_on_death: false,
    sync: false,
};
#[derive(Default)]
struct State {
    worlds: Map<String, World>,
    dirty: Map<String, Set<Pos>>,
    chunks: Map<String, Set<Chunk>>,
    quarantined: Set<String>,
}
static STATE: LazyLock<Mutex<State>> = LazyLock::new(Default::default);
fn lock() -> std::sync::MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|x| x.into_inner())
}
pub(crate) fn dirty(dim: &str, p: Pos) {
    let mut s = lock();
    if !s.quarantined.contains(dim) {
        s.dirty.entry(dim.to_owned()).or_default().insert(p);
    }
}
pub(crate) fn chunk_loaded(dim: &str, c: Chunk) {
    let mut s = lock();
    if !s.quarantined.contains(dim) {
        s.chunks.entry(dim.to_owned()).or_default().insert(c);
    }
}
/// Обновить чужие половины обоих видов и перестроить их. `false` — связи не было и нет.
fn relink(s: &mut State, dim: &str) -> bool {
    let Some(other) = portal::linked(dim) else {
        return false;
    };
    let Some(mut a) = s.worlds.remove(dim) else {
        return false;
    };
    let mut done = false;
    if let Some(b) = s.worlds.get_mut(other) {
        let mutual = a.cells.iter().any(|(p, c)| {
            c.portal
                .and_then(|q| b.cells.get(&q))
                .is_some_and(|o| o.portal == Some(*p))
        });
        if mutual || !a.far.is_empty() || !b.far.is_empty() {
            let copy = |w: &World, of: &str, view: &str| {
                let dx = offset(of, view) / 2;
                let at = |p: &Pos| [p[0] + dx, p[1], p[2]];
                let cells = w
                    .cells
                    .iter()
                    .map(|(p, c)| {
                        let curves = c.curves.iter().map(|&(c, f)| (move_curve(c, dx), f)).collect();
                        (at(p), Cell { curves, ..c.clone() })
                    })
                    .collect();
                let stops = w
                    .stops
                    .iter()
                    .map(|(p, x)| {
                        let mut x = x.clone();
                        x.target.x += dx;
                        if let Some(c) = &mut x.curve {
                            c.other.x += dx;
                        }
                        (at(p), x)
                    })
                    .collect();
                (cells, stops)
            };
            let (x, y) = if mutual {
                (copy(b, other, dim), copy(&a, dim, other))
            } else {
                Default::default()
            };
            (a.far, a.far_stops) = x;
            (b.far, b.far_stops) = y;
            a.rebuild();
            b.rebuild();
            a.unsaved = true;
            b.unsaved = true;
            done = true;
        }
    }
    s.worlds.insert(dim.to_owned(), a);
    done
}
/// Пути у порталов этого измерения и их дальние концы — если второе измерение ещё не читали.
pub(super) fn unlinked(dim: &str) -> Option<(&'static str, IVec3)> {
    let other = portal::linked(dim)?;
    let s = lock();
    if s.worlds.contains_key(other) || s.quarantined.contains(other) {
        return None;
    }
    let w = s.worlds.get(dim)?;
    if !w.far.is_empty() {
        return None;
    }
    w.cells.values().find_map(|c| c.portal).map(|q| (other, IVec3::from_array(q)))
}
/// Второе измерение этого вида загружено и согласовано.
pub(super) fn far_loaded(dim: &str) -> bool {
    portal::linked(dim).is_some_and(|o| lock().worlds.contains_key(o))
}
/// Сеть графа проходит через портал: часть её узлов — во втором измерении.
pub(super) fn spans_portal(dim: &str, graph: u128) -> bool {
    let lk = lock();
    let Some(g) = lk.worlds.get(dim).and_then(|w| w.graphs.get(&graph)) else { return false };
    // Узлы упорядочены по x, а чужие сдвинуты по x дальше любых своих.
    let ends = [g.nodes.keys().next(), g.nodes.keys().next_back()];
    ends.into_iter().flatten().any(|&k| !home(k)) && ends.into_iter().flatten().any(|&k| home(k))
}
/// Концы порталов вида: свой и чужой (в координатах вида, в блоках).
pub(super) fn portals(dim: &str) -> Vec<(DVec3, DVec3)> {
    let p = super::travel::point;
    lock()
        .worlds
        .get(dim)
        .map(|w| w.portals().into_iter().map(|(a, b)| (p(a), p(b))).collect())
        .unwrap_or_default()
}
fn quarantine(dim: &str) {
    let mut s = lock();
    s.dirty.remove(dim);
    s.chunks.remove(dim);
    s.worlds.remove(dim);
    s.quarantined.insert(dim.to_owned());
}
pub(crate) fn unload(dim: &str) {
    let mut s = lock();
    s.worlds.remove(dim);
    s.dirty.remove(dim);
    s.chunks.remove(dim);
    s.quarantined.remove(dim);
}
pub(crate) fn tick(h: &mut dyn ServerHost, l: LevelRef) {
    let dim = h.dimension();
    if lock().quarantined.contains(dim) {
        return;
    }
    if !lock().worlds.contains_key(dim) {
        let w = match SAVED.get_existing(h, Holder::Level) {
            Ok(None) => World::default(),
            Ok(Some(c)) => {
                let Some(w) = World::decode(&c) else {
                    quarantine(dim);
                    return;
                };
                w
            }
            Err(_) => return,
        };
        let mut s = lock();
        s.worlds.insert(dim.to_owned(), w);
        relink(&mut s, dim);
    }
    let pending = {
        let mut s = lock();
        let mut p = s.dirty.remove(dim).unwrap_or_default();
        let chunks = s.chunks.remove(dim).unwrap_or_default();
        if let Some(w) = s.worlds.get(dim) {
            for c in chunks {
                if let Some(cells) = w.by_chunk.get(&c) {
                    p.extend(cells);
                }
            }
        }
        p
    };
    let mut edits = vec![];
    for p in pending {
        if !l.is_loaded(h, p) {
            // Next chunk-load reconciles persisted cells; an actual track also
            // reports block_entity_on_load. No hot-loop for an unloaded block.
            continue;
        }
        let Some(s) = l.block_state(h, p).and_then(|s| h.block_state_string(s)) else {
            dirty(dim, p);
            continue;
        };
        let value = if block_of(&s) == ID && !axes(shape(&s)).is_empty() {
            let curves = if prop(&s, "turn") == Some("true") {
                let Some(c) = h.block_entity(l, p).and_then(|e| e.data(h)) else {
                    dirty(dim, p);
                    continue;
                };
                read(&c)
            } else {
                vec![]
            };
            let bound = if portal::facing(shape(&s)).is_some() {
                let Some(c) = h.block_entity(l, p).and_then(|e| e.data(h)) else {
                    dirty(dim, p);
                    continue;
                };
                portal::binding(dim, &c).map(|q| q.to_array())
            } else {
                None
            };
            Some(Cell {
                shape: shape(&s).into(),
                curves,
                portal: bound,
            })
        } else {
            None
        };
        let stop = if block_of(&s) == station::ID {
            let Some(d) = h.block_entity(l, p).and_then(|e| e.data(h)) else {
                dirty(dim, p);
                continue;
            };
            station::Stop::read(IVec3::from_array(p), &d)
        } else {
            None
        };
        edits.push((p, value, stop));
    }
    let data = {
        let mut s = lock();
        let Some(w) = s.worlds.get_mut(dim) else {
            return;
        };
        let mut changed = false;
        let mut stations = false;
        for (p, value, stop) in edits {
            let old = w.cells.get(&p).and_then(|c| c.portal);
            if let Some(q) = old
                && value.as_ref().and_then(|c| c.portal) != old
            {
                portal::lost(dim, IVec3::from_array(p), IVec3::from_array(q));
            }
            if w.stops.get(&p) != stop.as_ref() {
                stations = true;
                if let Some(stop) = stop {
                    w.stops.insert(p, stop);
                } else {
                    w.stops.remove(&p);
                }
                w.unsaved = true;
                w.by_chunk.entry(chunk(p)).or_default().retain(|q| *q != p);
                if w.stops.contains_key(&p) {
                    w.by_chunk.entry(chunk(p)).or_default().push(p);
                }
            }
            match value {
                Some(c) => {
                    if w.cells.get(&p) != Some(&c) {
                        w.cells.insert(p, c);
                        changed = true
                    }
                }
                None => {
                    changed |= w.cells.remove(&p).is_some();
                }
            }
        }
        if w.stops.len() > MAX_RAILS {
            drop(s);
            quarantine(dim);
            return;
        }
        if changed {
            if w.cells.len() > MAX_RAILS
                || w.cells.values().map(|c| c.curves.len()).sum::<usize>() > MAX_CURVE_ENDS
            {
                drop(s);
                quarantine(dim);
                return;
            }
            w.unsaved = true;
        }
        if (changed || stations) && !relink(&mut s, dim) && changed {
            s.worlds.get_mut(dim).expect("just edited").rebuild();
        }
        let Some(w) = s.worlds.get_mut(dim) else {
            return;
        };
        if !w.unsaved {
            return;
        }
        if w.retry > 0 {
            w.retry -= 1;
            return;
        }
        w.retry = 100;
        (!w.cells.is_empty() || !w.stops.is_empty()).then(|| w.encode())
    };
    let ok = match data {
        Some(data) => SAVED.set(h, Holder::Level, data).is_ok(),
        None => SAVED.remove(h, Holder::Level).is_ok(),
    };
    if ok {
        if let Some(w) = lock().worlds.get_mut(dim) {
            w.unsaved = false;
            w.retry = 0;
        }
    }
}

// TrackGraphHelper.getGraphLocationAt, non-junction straight/diagonal/incline.
// front specifies axis direction; the returned directed edge runs against it.
fn locate(w: &World, p: IVec3, front: bool) -> Option<(u128, [Point; 2], f64)> {
    let cell = w.cell(&p.to_array())?;
    let [axis] = axes(&cell.shape) else {
        return None;
    };
    let [a, b] = *local_edges(p, &cell.shape).first()?;
    let mid = (a.as_dvec3() + b.as_dvec3()) * 0.25;
    let id = *w.ids.get(&a.to_array())?;
    let g = w.graphs.get(&id)?;
    let axis = axis.as_dvec3().normalize() * if front { -1. } else { 1. };
    // A straight has a node at least every 16 grid points (else at a turn/end).
    let ends = if front { [b, a] } else { [a, b] };
    let mut nodes = [None; 2];
    for (i, mut k) in ends.into_iter().enumerate() {
        let stride = if i == 0 {
            ends[0] - ends[1]
        } else {
            ends[1] - ends[0]
        };
        for _ in 0..=32 {
            if g.nodes.contains_key(&k.to_array()) {
                nodes[i] = Some(k.to_array());
                break;
            }
            // A half-step exists where the next cell is a crossing and its centre is a node.
            let half = k + stride / 2;
            if g.nodes.contains_key(&half.to_array()) {
                nodes[i] = Some(half.to_array());
                break;
            }
            k += stride;
        }
    }
    let [Some(n1), Some(n2)] = nodes else {
        return None;
    };
    let a = IVec3::from_array(n1).as_dvec3() / 2.;
    let b = IVec3::from_array(n2).as_dvec3() / 2.;
    if (b - a).normalize_or_zero().dot(axis) < 0.9999 {
        return None;
    }
    g.nodes[&n1]
        .iter()
        .map(|&i| &g.edges[i])
        .find(|e| e.ends.contains(&n2) && e.curve.is_none())?;
    Some((id, [n1, n2], a.distance(mid)))
}
pub(super) fn location(dim: &str, p: IVec3, front: bool) -> Option<(u128, [Point; 2], f64)> {
    locate(lock().worlds.get(dim)?, p, front)
}
/// A point on the directed graph edge, in blocks measured from its first node.
/// Node coordinates are in half-block units. Finite distance lies in [0,length].
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct EdgePosition {
    pub graph: u128,
    pub nodes: [[i32; 3]; 2],
    pub distance: f64,
}

impl From<(u128, [[i32; 3]; 2], f64)> for EdgePosition {
    fn from((graph, nodes, distance): (u128, [[i32; 3]; 2], f64)) -> Self {
        Self {
            graph,
            nodes,
            distance,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct StationTarget {
    pub id: u128,
    pub name: String,
    pub block: IVec3,
    pub track: IVec3,
    pub front: bool,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct GraphEdge {
    pub nodes: [[i32; 3]; 2],
    pub length: f64,
    pub curve: bool,
}
pub(crate) fn edge_position(dim: &str, track: IVec3, front: bool) -> Option<EdgePosition> {
    location(dim, track, front).map(EdgePosition::from)
}
fn curve_locate(w:&World,p:IVec3,front:bool,point:curve_point::CurvePoint)->Option<EdgePosition> {
    let c=w.cell(&p.to_array())?.curves.iter()
        .find_map(|&(c,primary)|(primary&&c.b.pos==point.other&&point.is_well_formed(c)).then_some(c))?;
    let a=graph::key(c.a.point).to_array();
    let b=graph::key(c.b.point).to_array();
    let id=*w.ids.get(&a)?;
    let network=w.graphs.get(&id)?;
    let e=network.nodes.get(&a)?.iter().map(|&i|&network.edges[i])
        .find(|e|e.ends.contains(&b)&&e.curve==Some(c))?;
    let distance=f64::from(point.segment+1)*0.5;
    Some(if front {(id,[b,a],e.length-distance)} else{(id,[a,b],distance)}.into())
}
pub(super) fn curve_position(dim:&str,p:IVec3,front:bool,point:curve_point::CurvePoint)->Option<EdgePosition> {
    curve_locate(lock().worlds.get(dim)?,p,front,point)
}
pub(super) fn nearby_curves(dim:&str,p:IVec3,r:i32)->Vec<Curve>{
    let lk=lock();
    let Some(w)=lk.worlds.get(dim) else{return vec![];};
    let lo=chunk((p-IVec3::splat(r)).to_array());
    let hi=chunk((p+IVec3::splat(r)).to_array());
    let mut curves=vec![];
    for x in lo[0]..=hi[0] {for z in lo[1]..=hi[1] {
        for q in w.by_chunk.get(&[x,z]).into_iter().flatten(){
            if (IVec3::from_array(*q)-p).abs().max_element()>r {continue;}
            if let Some(cell)=w.cells.get(q){
                curves.extend(cell.curves.iter().filter(|(_,primary)|*primary).map(|&(c,_)|c));
            }
        }
    }}
    curves
}
pub(crate) fn station_position(dim: &str, station_id: u128) -> Option<EdgePosition> {
    let guard = lock();
    let w = guard.worlds.get(dim)?;
    let stop = w.all_stops().map(|(_, s)| s).find(|s| s.id == station_id)?;
    if let Some(point)=stop.curve {curve_locate(w,stop.target,stop.front,point)}
    else{locate(w,stop.target,stop.front).map(EdgePosition::from)}
}
pub(super) fn station_conflict(dim:&str,rail:IVec3,point:Option<curve_point::CurvePoint>)->bool {
    lock().worlds.get(dim).is_some_and(|w|w.stops.values().any(|s|s.target==rail&&s.curve==point))
}
pub(super) fn station_label(dim:&str,id:u128)->Option<String>{
    lock().worlds.get(dim)?.all_stops().map(|(_,s)|s).find(|s|s.id==id).map(|s|s.name.clone())
}
pub(crate) fn station_targets(dim: &str) -> Vec<StationTarget> {
    lock()
        .worlds
        .get(dim)
        .into_iter()
        .flat_map(|w| w.all_stops())
        .map(|(&p, s)| StationTarget {
            id: s.id,
            name: s.name.clone(),
            block: IVec3::from_array(p),
            track: s.target,
            front: s.front,
        })
        .collect()
}
/// One rail network for `/create trains`.
pub(super) struct Summary {
    pub dim: String,
    pub id: u128,
    pub nodes: usize,
    pub stations: usize,
    pub distance: f64,
}
/// Every rail network once, also those that run through a portal, with its squared distance to
/// `at` in `from` (`TrackGraph.distanceToLocationSqr`).
pub(super) fn summaries(from: &str, at: DVec3) -> Vec<Summary> {
    let guard = lock();
    let mut out = vec![];
    for (dim, w) in &guard.worlds {
        let other = portal::linked(dim);
        let view = if from == dim { Some(true) } else if other == Some(from) { Some(false) } else { None };
        let at = convert(at, from, dim);
        for (&id, g) in &w.graphs {
            let (own, far) = (g.nodes.keys().any(|&k| home(k)), g.nodes.keys().any(|&k| !home(k)));
            if !own || far && other.is_some_and(|o| o < dim.as_str() && guard.worlds.contains_key(o)) {
                continue;
            }
            let distance = g.nodes.keys().filter(|&&k| Some(home(k)) == view)
                .map(|&k| super::travel::point(k).distance_squared(at)).fold(f64::MAX, f64::min);
            let stations = w.all_stops().filter(|(_, s)| {
                let p = if let Some(point) = s.curve { curve_locate(w, s.target, s.front, point) }
                    else { locate(w, s.target, s.front).map(EdgePosition::from) };
                p.is_some_and(|p| p.graph == id)
            }).count();
            out.push(Summary { dim: dim.clone(), id, nodes: g.nodes.len(), stations, distance });
        }
    }
    out
}
/// Все станции на пути, всех измерений: сеть, имя, блок станции.
pub(crate) fn named_stations() -> Vec<(u128, String, IVec3)> {
    let guard = lock();
    guard.worlds.values().flat_map(|w| w.stops.iter().filter_map(|(&p, s)| {
        let at = if let Some(point) = s.curve { curve_locate(w, s.target, s.front, point) }
            else { locate(w, s.target, s.front).map(EdgePosition::from) }?;
        Some((at.graph, s.name.clone(), IVec3::from_array(p)))
    })).collect()
}
pub(super) fn ready_for_motion(dim: &str) -> bool {
    lock().worlds.contains_key(dim)
}

pub(super) fn rail_graphs(dim:&str)->Vec<(u128,Arc<Network>)> {
    lock().worlds.get(dim).map(|w|w.graphs.iter().map(|(&id,g)|(id,g.clone())).collect()).unwrap_or_default()
}
pub(super) fn graph(dim: &str, id: u128) -> Option<Arc<Network>> {
    lock().worlds.get(dim)?.graphs.get(&id).cloned()
}

/// TrainMigration: preserve physical contacts after compression changes only
/// when the new edge contains that exact point and has the same direction.
/// Curves have no nearest-rail fallback and may only retain their exact pair.
pub(super) fn revalidate(
    dim: &str,
    pos: EdgePosition,
    contact: DVec3,
    tangent: DVec3,
) -> Option<(EdgePosition, Arc<Network>)> {
    let lk = lock();
    let w = lk.worlds.get(dim)?;
    if let Some(g) = w.graphs.get(&pos.graph)
        && super::travel::sample(g, pos).is_some_and(|(p, d, _)| {
            p.distance_squared(contact) < 1e-12 && d.dot(tangent) > 0.99999
        })
    {
        return Some((pos, g.clone()));
    }
    // Find candidate graphs only from raw cells meeting this physical contact.
    let near = (contact - DVec3::new(0., 1e-6, 0.)).floor().as_ivec3();
    let mut candidate_ids = Set::new();
    for x in -1..=1 {
        for y in 0..=1 {
            for z in -1..=1 {
                let p = near + IVec3::new(x, y, z);
                if let Some(c) = w.cell(&p.to_array()) {
                    for [a, _] in local_edges(p, &c.shape) {
                        if let Some(&id) = w.ids.get(&a.to_array()) {
                            candidate_ids.insert(id);
                        }
                    }
                }
            }
        }
    }
    if w.graphs.contains_key(&pos.graph) {
        candidate_ids.insert(pos.graph);
    }
    let mut found = None;
    for id in candidate_ids {
        let Some(g) = w.graphs.get(&id) else { continue };
        for e in &g.edges {
            if e.ends == pos.nodes || e.ends == super::travel::reverse(pos.nodes) {
                let here = EdgePosition { graph: id, ..pos };
                if super::travel::sample(g, here).is_some_and(|(p, d, _)| {
                    p.distance_squared(contact) < 1e-12 && d.dot(tangent) > 0.99999
                }) {
                    return Some((here, g.clone()));
                }
            }
            if e.curve.is_some() || e.portal {
                continue;
            }
            let a = super::travel::point(e.ends[0]);
            let b = super::travel::point(e.ends[1]);
            let d = (b - a).normalize_or_zero();
            if d.dot(tangent).abs() < 0.99999 {
                continue;
            }
            let s = (contact - a).dot(d);
            if s < -1e-8 || s > e.length + 1e-8 || (a + d * s).distance_squared(contact) > 1e-12 {
                continue;
            }
            let p = if d.dot(tangent) > 0. {
                EdgePosition {
                    graph: id,
                    nodes: e.ends,
                    distance: s.clamp(0., e.length),
                }
            } else {
                EdgePosition {
                    graph: id,
                    nodes: super::travel::reverse(e.ends),
                    distance: (e.length - s).clamp(0., e.length),
                }
            };
            if found.is_some() {
                return None;
            } // do not guess at a newly added seam
            found = Some((p, g.clone()));
        }
    }
    found
}
pub(crate) fn graph_edges(dim: &str, id: u128) -> Vec<GraphEdge> {
    lock()
        .worlds
        .get(dim)
        .and_then(|w| w.graphs.get(&id))
        .into_iter()
        .flat_map(|g| &g.edges)
        .map(|e| GraphEdge {
            nodes: e.ends,
            length: e.length,
            curve: e.curve.is_some(),
        })
        .collect()
}
pub(super) fn stops(dim: &str, center: IVec3, r: i32) -> Vec<(IVec3, station::Stop)> {
    lock()
        .worlds
        .get(dim)
        .map(|w| {
            w.stops
                .range(
                    [center.x.saturating_sub(r), i32::MIN, i32::MIN]
                        ..=[center.x.saturating_add(r), i32::MAX, i32::MAX],
                )
                .filter(|(p, _)| {
                    (p[1] as i64 - center.y as i64).abs() <= r as i64
                        && (p[2] as i64 - center.z as i64).abs() <= r as i64
                })
                .map(|(&p, v)| (IVec3::from_array(p), v.clone()))
                .collect()
        })
        .unwrap_or_default()
}
/// Human-readable diagnosis, also allows non-destructive in-world topology tests.
/// Does not create an id, read unloaded chunks or infer rail connectivity from proximity.
pub(crate) fn inspect(dim: &str, p: Pos) -> String {
    let s = lock();
    if s.quarantined.contains(dim) {
        return "The rail network is off: unsupported version, damaged data, or over the limit (131072 tracks/65536 curve ends). The saved network was not overwritten.".into();
    }
    let Some(w) = s.worlds.get(dim) else {
        return "The rail network is not loaded yet".into();
    };
    let Some(cell) = w.cells.get(&p) else {
        return "The rail network has no track here".into();
    };
    let Some(k) = local_edges(IVec3::from_array(p), &cell.shape)
        .first()
        .map(|e| e[0].to_array())
    else {
        return "The track has no ends".into();
    };
    let Some((id, g)) = w.ids.get(&k).and_then(|id| Some((id, w.graphs.get(id)?))) else {
        return "The track belongs to no network".into();
    };
    let curves = g.edges.iter().filter(|e| e.curve.is_some()).count();
    let len = g.edges.iter().map(|e| e.length).sum::<f64>();
    let dead = g.nodes.iter().filter(|(_, list)| list.len() == 1).count();
    let junctions = g.nodes.iter().filter(|(_, list)| list.len() > 2).count();
    let on_node = g.edges.iter().filter(|e| e.ends.contains(&k)).count();
    format!(
        "Network {id:032x}: {} nodes, {} edges, {} curves, {len:.2} m; dead ends: {dead}, junctions: {junctions}; at this end: {on_node} edges",
        g.nodes.len(),
        g.edges.len(),
        curves
    )
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    fn cell(shape: &str) -> Cell {
        Cell {
            shape: shape.into(),
            curves: vec![],
            portal: None,
        }
    }
    fn row(w: &mut World, a: i32, b: i32) {
        for x in a..=b {
            w.cells.insert([x, 0, 0], cell("xo"));
        }
    }
    #[test]
    fn periodic_nodes_compact_and_sum_both_directions() {
        let mut w = World::default();
        row(&mut w, -18, 32);
        w.rebuild();
        let g = w.graphs.values().next().unwrap();
        assert_eq!(
            g.nodes.keys().copied().collect::<Vec<_>>(),
            [-18, -16, 0, 16, 32, 33].map(|x| [x * 2, 0, 1])
        );
        assert_eq!(g.edges.len(), 5);
        assert_eq!(g.edges.iter().map(|e| e.length).sum::<f64>(), 51.);
        for (i, e) in g.edges.iter().enumerate() {
            for p in e.ends {
                assert!(g.nodes[&p].contains(&i));
            }
        }
    }
    #[test]
    fn straight_merge_split_restore_identity_and_ignore_parallel_rail() {
        let mut w = World::default();
        row(&mut w, 0, 5);
        row(&mut w, 7, 30);
        w.cells.insert([19, 0, 1], cell("xo"));
        w.rebuild();
        assert_eq!(w.graphs.len(), 3);
        let old = w.ids[&[60, 0, 1]];
        row(&mut w, 6, 6);
        w.rebuild();
        assert_eq!(w.graphs.len(), 2);
        assert_eq!(w.ids[&[0, 0, 1]], old);
        w.cells.remove(&[6, 0, 0]);
        w.rebuild();
        assert_eq!(w.graphs.len(), 3);
        assert_eq!(w.ids[&[60, 0, 1]], old);
        assert_ne!(w.ids[&[0, 0, 1]], old);
        let t = w.encode();
        let back = World::decode(&t).unwrap();
        assert_eq!(back.ids, w.ids);
        assert_eq!(back.encode(), t);
    }
    #[test]
    fn slope_connects_only_elevated_end_and_cross_has_real_incidence() {
        let mut w = World::default();
        w.cells.insert([0, 0, 0], cell("ae"));
        w.cells.insert([1, 1, 0], cell("cr_o"));
        w.cells.insert([2, 1, 0], cell("xo"));
        w.cells.insert([2, 0, 0], cell("xo"));
        w.rebuild();
        assert_eq!(w.graphs.len(), 2);
        let g = &w.graphs[&w.ids[&[0, 0, 1]]];
        assert_eq!(g.nodes[&[3, 2, 1]].len(), 4);
        assert!((g.edges.iter().map(|e| e.length).sum::<f64>() - (3. + 2f64.sqrt())).abs() < 1e-9);
    }
    #[test]
    fn reciprocal_curve_survives_unload_and_orphan_is_not_an_edge() {
        let a = End::from(IVec3::ZERO, "xo", DVec3::X).unwrap();
        let b = End::from(IVec3::new(9, 0, 9), "zo", -DVec3::Z).unwrap();
        let c = Curve::new(a, b);
        let mut w = World::default();
        w.cells.insert(
            a.pos.to_array(),
            Cell {
                shape: "xo".into(),
                curves: vec![(c, true)],
                portal: None,
            },
        );
        w.cells.insert(b.pos.to_array(), cell("zo"));
        w.rebuild();
        assert_eq!(w.graphs.len(), 2);
        w.cells
            .get_mut(&b.pos.to_array())
            .unwrap()
            .curves
            .push((c, false));
        w.rebuild();
        assert_eq!(w.graphs.len(), 1);
        let back = World::decode(&w.encode()).unwrap();
        let g = back.graphs.values().next().unwrap();
        assert_eq!(g.nodes.len(), 4);
        let e = g.edges.iter().find(|e| e.curve.is_some()).unwrap();
        assert_eq!(e.curve, Some(c));
        assert!((e.length - c.length()).abs() < 1e-12);
    }
    #[test]
    fn bound_device_graph_receipt_refuses_orphans_and_an_occupied_neighbouring_half_segment() {
        let dim="physblock:test_bound_device_curve_6010";
        let a=End::from(IVec3::new(0,5,0),"xo",DVec3::X).unwrap();
        let b=End::from(IVec3::new(9,5,9),"zo",DVec3::NEG_Z).unwrap();
        let c=Curve::new(a,b);
        let cp=|idx|curve_point::CurvePoint{other:b.pos,segment:idx};
        let accepted=|kind:u8,idx,front|super::super::device_hint::graph_valid(dim,kind,a.pos,front,Some(cp(idx)),"create:track[shape=xo]");
        let mut w=World::default();
        w.cells.insert(a.pos.to_array(),Cell{shape:"xo".into(),curves:vec![(c,true)],portal:None});
        w.cells.insert(b.pos.to_array(),cell("zo"));w.rebuild();
        lock().worlds.insert(dim.into(),w);
        for id in 0..3 {assert!(!accepted(id,8,true));}
        {let mut table=lock();let w=table.worlds.get_mut(dim).unwrap();
         w.cells.get_mut(&b.pos.to_array()).unwrap().curves.push((c,false)); w.rebuild();}
        for id in 0..3 {assert!(accepted(id,8,true));assert!(accepted(id,8,false));}
        {let mut table=lock();let w=table.worlds.get_mut(dim).unwrap();
         w.stops.insert([1,5,-2],station::Stop{target:a.pos,front:false,curve:Some(cp(8)),id:8,name:"a".into()});}
        for id in 0..3 {
            for idx in [7,8,9] {assert!(!accepted(id,idx,true),"kind {id} segment {idx}");}
            for idx in [6,10] {assert!(accepted(id,idx,false),"kind {id} segment {idx}");}
        }
        assert!(!super::super::device_hint::graph_valid(dim,0,a.pos,true,Some(cp(6)),"minecraft:stone"));
        lock().worlds.remove(dim);
    }
    #[test]
    fn bezier_target_keeps_exact_arc_length_direction_and_reciprocal_pair() {
        let a=End::from(IVec3::ZERO,"xo",DVec3::X).unwrap();
        let b=End::from(IVec3::new(8,0,8),"zo",DVec3::NEG_Z).unwrap();
        let c=Curve::new(a,b);
        let cp=curve_point::CurvePoint{other:b.pos,segment:7};
        let mut w=World::default();
        w.cells.insert(a.pos.to_array(),Cell{shape:"xo".into(),curves:vec![(c,true)],portal:None});
        w.cells.insert(b.pos.to_array(),cell("zo"));
        w.rebuild();
        assert!(curve_locate(&w,a.pos,false,cp).is_none());
        w.cells.get_mut(&b.pos.to_array()).unwrap().curves.push((c,false));
        w.rebuild();
        let forward=curve_locate(&w,a.pos,false,cp).unwrap();
        let reverse=curve_locate(&w,a.pos,true,cp).unwrap();
        assert_eq!(forward.graph,reverse.graph);
        assert_eq!(forward.nodes,[reverse.nodes[1],reverse.nodes[0]]);
        assert_eq!(forward.distance,4.);
        assert!((forward.distance+reverse.distance-c.length()).abs()<1e-10);
        assert!(curve_locate(&w,a.pos,false,curve_point::CurvePoint{segment:999,..cp}).is_none());
    }
    #[test]
    fn chunk_index_is_exact_across_negative_boundaries_and_shrinks_after_import() {
        let mut w = World::default();
        row(&mut w, -17, 16);
        w.rebuild();
        assert_eq!(w.by_chunk[&[-2, 0]], vec![[-17, 0, 0]]);
        assert_eq!(w.by_chunk[&[-1, 0]].len(), 16);
        assert_eq!(w.by_chunk[&[0, 0]].len(), 16);
        assert_eq!(w.by_chunk[&[1, 0]], vec![[16, 0, 0]]);
        for p in w.by_chunk[&[-1, 0]].clone() {
            w.cells.remove(&p);
        }
        w.rebuild();
        assert!(!w.by_chunk.contains_key(&[-1, 0]));
        let w = World::decode(&w.encode()).unwrap();
        assert_eq!(w.graphs.len(), 2);
    }
    #[test]
    fn incompatible_and_oversized_imports_are_not_interpreted_as_empty_networks() {
        let mut t = World::default().encode();
        t.insert("Version".into(), Tag::Int(99));
        assert!(World::decode(&t).is_none());
        t.insert("Version".into(), Tag::Int(1));
        t.insert("Rails".into(), Tag::List(vec![Tag::Byte(0); MAX_RAILS + 1]));
        assert!(World::decode(&t).is_none());
    }
    #[test]
    fn station_location_is_on_directed_edge_at_block_centre_not_nearest_node() {
        let mut w = World::default();
        row(&mut w, -2, 17);
        w.rebuild();
        let (id, ends, d) = locate(&w, IVec3::new(6, 0, 0), true).unwrap();
        assert_eq!(ends, [[32, 0, 1], [0, 0, 1]]);
        assert_eq!(d, 9.5);
        let (other, reverse, dist) = locate(&w, IVec3::new(6, 0, 0), false).unwrap();
        assert_eq!(id, other);
        assert_eq!(reverse, [ends[1], ends[0]]);
        assert_eq!(dist, 6.5);
        assert!(locate(&w, IVec3::new(6, 1, 0), false).is_none());
        w.cells.insert([8, 0, 0], cell("cr_o"));
        w.rebuild();
        assert!(locate(&w, IVec3::new(8, 0, 0), false).is_none());
        let (_, e2, d2) = locate(&w, IVec3::new(6, 0, 0), true).unwrap();
        assert_eq!(e2[0], [17, 0, 1]);
        assert_eq!(d2, 2.);
    }
    #[test]
    fn station_can_resolve_an_incline_and_a_single_diagonal_piece() {
        let mut w = World::default();
        w.cells.insert([2, 3, 5], cell("an"));
        w.cells.insert([-3, 2, 5], cell("pd"));
        w.rebuild();
        for p in [[2, 3, 5], [-3, 2, 5]] {
            let (_, _, d) = locate(&w, IVec3::from_array(p), false).unwrap();
            assert!((d - 2f64.sqrt() / 2.).abs() < 1e-9);
        }
    }
    #[test]
    fn train_contact_survives_safe_compression_changes_but_not_parallel_snap() {
        let dim = "physblock:network_migration_test";
        let mut w = World::default();
        row(&mut w, 0, 12);
        w.rebuild();
        let old: EdgePosition = locate(&w, IVec3::new(6, 0, 0), false).unwrap().into();
        let contact = DVec3::new(6.5, 0., 0.5);
        row(&mut w, 13, 16);
        w.rebuild();
        {
            lock().worlds.insert(dim.into(), w);
        }
        let (p, g) = revalidate(dim, old, contact, DVec3::X).unwrap();
        assert_ne!(p.nodes, old.nodes);
        assert_eq!(super::super::travel::sample(&g, p).unwrap().0, contact);
        let mut t = lock();
        let w = t.worlds.get_mut(dim).unwrap();
        w.cells.remove(&[6, 0, 0]);
        w.cells.insert([6, 0, 1], cell("xo"));
        w.rebuild();
        drop(t);
        assert!(revalidate(dim, p, contact, DVec3::X).is_none());
        unload(dim);
    }

    const OVER: &str = "minecraft:overworld";
    const NETHER: &str = "minecraft:the_nether";
    /// Пути x=0..=9 в обычном мире и x=20..=29 в Незере, порталы за клетками 9 и 20.
    fn linked_worlds() -> State {
        let mut a = World::default();
        row(&mut a, 0, 8);
        a.cells.insert(
            [9, 0, 0],
            Cell { portal: Some([20, 0, 0]), ..cell(EAST) },
        );
        let mut b = World::default();
        row(&mut b, 21, 29);
        b.cells.insert(
            [20, 0, 0],
            Cell { portal: Some([9, 0, 0]), ..cell(WEST) },
        );
        // Эта сеть к порталу не подходит.
        b.cells.insert([50, 0, 7], cell("xo"));
        let mut s = State::default();
        s.worlds.insert(OVER.into(), a);
        s.worlds.insert(NETHER.into(), b);
        assert!(relink(&mut s, OVER));
        s
    }
    /// Та же пара миров в общем состоянии: для проверок, которым нужны `graph` и `convert_edge`.
    pub(crate) fn install_linked_worlds() {
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| lock().worlds.extend(linked_worlds().worlds));
    }
    const EAST: &str = "te";
    const WEST: &str = "tw";
    #[test]
    fn portal_joins_both_dimensions_into_one_graph_in_each_view() {
        assert_eq!(portal::facing(EAST), Some(IVec3::X));
        assert_eq!(portal::facing(WEST), Some(IVec3::NEG_X));
        let s = linked_worlds();
        for (view, own, lonely) in [(OVER, [0, 0, 1], 1), (NETHER, [60, 0, 1], 2)] {
            let w = &s.worlds[view];
            // Обособленная сеть Незера видна только в самом Незере.
            assert_eq!(w.graphs.len(), lonely, "{view}");
            let g = &w.graphs[&w.ids[&own]];
            assert_eq!(g.edges.iter().filter(|e| e.portal).count(), 1);
            assert_eq!(g.edges.iter().map(|e| e.length).sum::<f64>(), 20.);
            assert!(g.nodes.keys().any(|&k| home(k)) && g.nodes.keys().any(|&k| !home(k)));
        }
        let back = World::decode(&s.worlds[OVER].encode()).unwrap();
        assert_eq!(back.cells, s.worlds[OVER].cells);
    }
    #[test]
    fn a_walk_and_a_route_cross_the_portal_both_ways_without_losing_distance() {
        use super::super::travel;
        let s = linked_worlds();
        for view in [OVER, NETHER] {
            let w = &s.worlds[view];
            let at = |x: i32, of: &str| -> EdgePosition {
                let p = [x, 0, 0];
                let p = convert_cell(IVec3::from_array(p), of, view);
                locate(w, p, false).unwrap().into()
            };
            let (from, to) = (at(5, OVER), at(25, NETHER));
            let g = &w.graphs[&from.graph];
            assert_eq!(from.graph, to.graph);
            let ahead = [false, true]
                .into_iter()
                .filter_map(|back| travel::route(g, from, to, back))
                .chain([false, true].into_iter().filter_map(|back| {
                    let flip = EdgePosition {
                        nodes: travel::reverse(to.nodes),
                        distance: travel::edge(g, to.nodes)?.length - to.distance,
                        ..to
                    };
                    travel::route(g, from, flip, back)
                }))
                .collect::<Vec<_>>();
            assert!(!ahead.is_empty());
            for r in ahead {
                // 4,5 блока до портала и 5,5 после.
                assert!((r.distance - 10.).abs() < 1e-9, "{view} {r:?}");
                let signed = if r.backwards { -10. } else { 10. };
                let go = travel::walk_authorized(g, from, signed, &r.spans).unwrap();
                assert!((go.moved - signed).abs() < 1e-9);
                let (p, ..) = travel::sample(g, go.end).unwrap();
                let there = convert(DVec3::new(25.5, 0., 0.5), NETHER, view);
                assert!(p.distance(there) < 1e-9);
                let home = travel::walk(g, go.end, -signed, 0, &[]).unwrap();
                let (p, ..) = travel::sample(g, home.end).unwrap();
                assert!(p.distance(convert(DVec3::new(5.5, 0., 0.5), OVER, view)) < 1e-9);
            }
        }
    }
    #[test]
    fn a_lost_portal_splits_the_common_graph_again() {
        let mut s = linked_worlds();
        s.worlds.get_mut(NETHER).unwrap().cells.get_mut(&[20, 0, 0]).unwrap().portal = None;
        assert!(relink(&mut s, OVER));
        for view in [OVER, NETHER] {
            let w = &s.worlds[view];
            assert!(w.far.is_empty() && w.ids.keys().all(|&k| home(k)));
            assert!(w.graphs.values().all(|g| g.edges.iter().all(|e| !e.portal)));
        }
    }
    #[test]
    fn view_coordinates_round_trip_exactly() {
        let p = DVec3::new(-20.5, 70., 31.25);
        let q = convert(p, NETHER, OVER);
        assert!(home_at(p) && !home_at(q));
        assert_eq!(convert(q, OVER, NETHER), p);
        let far = convert(p, OVER, NETHER);
        assert!(!home_at(far));
        assert_eq!(convert(far, NETHER, OVER), p);
    }
}
