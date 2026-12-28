//! Create: Loconautics (MIT), `RailCarriage`, `TrainRailAdvance.advanceRail`, `bogeyReference`: the bogeys of a
//! physics carriage on Create's track graph. Each has two points half a block before and behind its middle; the
//! first point in the direction of travel picks the way at a junction, all others take the same one.
use super::{
    network::{self, EdgePosition, Network},
    station,
    train::assemble::{self, Fault},
    travel::{self, Nodes},
};
use crate::*;
use std::sync::Arc;

/// `RailCarriage.bogeySpacing` of a bogey's own follower.
const SPACING: f64 = 1.;
/// `SableTrainDriver.MAX_FOLLOW_CORRECTION`
const CORRECTION: f64 = 0.5;
/// `RailCarriage.END_LATCH_TRAVEL`
const LATCH: f64 = 1e-3;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Span {
    pub lead: EdgePosition,
    pub trail: EdgePosition,
}

/// The bogeys from the rear one to the front one, all edges directed forwards.
#[derive(Clone)]
pub(crate) struct Rails {
    g: Arc<Network>,
    pub spans: Vec<Span>,
    /// Middle to middle, between each bogey and the next one.
    pub gaps: Vec<f64>,
    /// The edges from the rearmost point to the foremost one.
    path: Vec<Nodes>,
}

impl Rails {
    /// Bogeys above the rails `cells`, from the rear one to the front one.
    pub fn seat(dim: &str, cells: &[IVec3], forward: DVec3) -> Option<Self> {
        let first = *cells.first()?;
        let start = [true, false].into_iter().find_map(|front| {
            let p = network::edge_position(dim, first, front)?;
            let g = network::graph(dim, p.graph)?;
            let ok = travel::sample(&g, p)?.1.dot(forward) > 0.;
            ok.then_some((p, g))
        });
        let (p, g) = start?;
        let along: Vec<f64> = cells.iter().map(|c| (*c - first).as_dvec3().dot(forward)).collect();
        Self::place(g, p, &along)
    }

    fn place(g: Arc<Network>, p: EdgePosition, along: &[f64]) -> Option<Self> {
        let at = |d: f64| {
            let w = travel::walk(&g, p, d, 0, &[])?;
            ((w.moved - d).abs() < 1e-3).then_some(w.end)
        };
        let half = SPACING / 2.;
        let spans = along.iter().map(|d| Some(Span { lead: at(d + half)?, trail: at(d - half)? })).collect::<Option<Vec<_>>>()?;
        let gaps = along.windows(2).map(|w| w[1] - w[0]).collect();
        Self::from_spans(g, spans, gaps)
    }

    fn from_spans(g: Arc<Network>, spans: Vec<Span>, gaps: Vec<f64>) -> Option<Self> {
        let (rear, front) = (spans.first()?.trail, spans.last()?.lead);
        // Room for the arc of a bend, which is longer than the chord.
        let mut path = vec![rear.nodes];
        if rear.nodes != front.nodes {
            path = travel::route(&g, rear, front, false)?.spans;
        }
        Some(Self { g, spans, gaps, path })
    }

    /// From a saved world.
    pub fn restore(dim: &str, spans: Vec<Span>, gaps: Vec<f64>) -> Option<Self> {
        let g = network::graph(dim, spans.first()?.lead.graph)?;
        let ok = spans.iter().flat_map(|s| [s.lead, s.trail]).all(|p| travel::sample(&g, p).is_some());
        if !ok {
            return None;
        }
        Self::from_spans(g, spans, gaps)
    }

    /// After a change of the tracks: the same places on the new graph. `None`: a rail under a bogey is gone.
    pub fn refresh(&mut self, dim: &str) -> Option<()> {
        let id = self.spans.first()?.lead.graph;
        if network::graph(dim, id).is_some_and(|g| Arc::ptr_eq(&g, &self.g)) {
            return Some(());
        }
        let mut now = None;
        let mut spans = self.spans.clone();
        for p in spans.iter_mut().flat_map(|s| [&mut s.lead, &mut s.trail]) {
            let (contact, tangent, _) = travel::sample(&self.g, *p)?;
            let (at, g) = network::revalidate(dim, *p, contact, tangent)?;
            *p = at;
            now = Some(g);
        }
        *self = Self::from_spans(now?, spans, std::mem::take(&mut self.gaps))?;
        Some(())
    }

    pub fn keep(&mut self, stays: &[bool]) {
        if stays.iter().all(|s| *s) {
            return;
        }
        // The distances are those of the bogeys that stay.
        let mut at = 0.;
        let along: Vec<f64> = std::iter::once(0.).chain(self.gaps.iter().map(|g| { at += g; at })).collect();
        let left: Vec<usize> = (0..self.spans.len()).filter(|i| stays.get(*i) == Some(&true)).collect();
        self.spans = left.iter().map(|i| self.spans[*i]).collect();
        self.gaps = left.windows(2).map(|w| along[w[1]] - along[w[0]]).collect();
        self.trim();
    }

    fn trim(&mut self) {
        let (Some(rear), Some(front)) = (self.spans.first().map(|s| s.trail.nodes), self.spans.last().map(|s| s.lead.nodes)) else { return };
        if let Some(i) = self.path.iter().position(|n| *n == rear) {
            self.path.drain(..i);
        }
        if let Some(i) = self.path.iter().rposition(|n| *n == front) {
            self.path.truncate(i + 1);
        }
    }

    fn point(&self, p: EdgePosition) -> DVec3 {
        travel::sample(&self.g, p).map_or(DVec3::ZERO, |s| s.0)
    }

    fn center(&self, i: usize) -> DVec3 {
        (self.point(self.spans[i].lead) + self.point(self.spans[i].trail)) / 2.
    }

    /// Move one point; what it passes beyond the known path becomes part of it.
    fn go(&mut self, p: EdgePosition, d: f64) -> Option<(EdgePosition, f64)> {
        let back = d < 0.;
        let route: Vec<Nodes> = if back { self.path.iter().rev().map(|n| travel::reverse(*n)).collect() } else { self.path.clone() };
        let w = travel::walk(&self.g, p, d, 0, &route)?;
        for b in w.branches {
            if back && self.path.first().is_some_and(|f| f[0] == b[0]) {
                self.path.insert(0, travel::reverse(b));
            } else if !back && self.path.last().is_some_and(|l| l[1] == b[0]) {
                self.path.push(b);
            }
        }
        Some((w.end, w.moved))
    }

    /// `RailCarriage.tick`: both points of a bogey, with Create's correction of their distance.
    fn step(&mut self, i: usize, d: f64) -> Option<f64> {
        let s = self.spans[i];
        let limit = SPACING / 2.;
        let stress = (SPACING - self.point(s.lead).distance(self.point(s.trail))).clamp(-limit, limit);
        let out = if d >= 0. { 0.5 } else { -0.5 } * stress;
        let (front, rear) = if d >= 0. { (s.lead, s.trail) } else { (s.trail, s.lead) };
        let (front, moved) = self.go(front, d + out)?;
        let (rear, _) = self.go(rear, moved - out)?;
        self.spans[i] = if d >= 0. { Span { lead: front, trail: rear } } else { Span { lead: rear, trail: front } };
        Some(moved - out)
    }

    /// Roll by `ds` along the rail. True: the rail ended before that.
    pub fn advance(&mut self, ds: f64) -> bool {
        let n = self.spans.len();
        if n == 0 || ds == 0. {
            return false;
        }
        let order: Vec<usize> = if ds > 0. { (0..n).rev().collect() } else { (0..n).collect() };
        let Some(moved) = self.step(order[0], ds) else { return true };
        for w in order.windows(2) {
            let (ahead, i) = (w[0], w[1]);
            let err = self.center(ahead).distance(self.center(i)) - self.gaps[ahead.min(i)];
            let pull = err.clamp(-CORRECTION, CORRECTION) * ds.signum();
            if self.step(i, moved + pull).is_none() {
                return true;
            }
        }
        self.trim();
        (ds - moved).abs() > LATCH
    }

    /// `bogeyReference`: the middle of the carriage on the rail and its direction there.
    pub fn reference(&self) -> Option<(DVec3, DVec3)> {
        let n = self.spans.len();
        let (rear, front) = match n {
            0 => return None,
            1 => (self.point(self.spans[0].trail), self.point(self.spans[0].lead)),
            _ => (self.center(0), self.center(n - 1)),
        };
        Some(((rear + front) / 2., (front - rear).try_normalize()?))
    }

    /// The direction of each bogey.
    pub fn headings(&self) -> Vec<DVec3> {
        self.spans.iter().map(|s| (self.point(s.lead) - self.point(s.trail)).normalize_or_zero()).collect()
    }

    /// How far the foremost point is from a station's mark; `None`: another edge of the graph.
    pub fn off_mark(&self, dim: &str, stop: u128) -> Option<f64> {
        let mark = network::station_position(dim, stop)?;
        let at = travel::sample(&*network::graph(dim, mark.graph)?, mark)?.0;
        self.spans.iter().flat_map(|s| [s.lead, s.trail]).map(|p| self.point(p).distance(at)).min_by(f64::total_cmp)
    }
}

/// What a station has on its assembly line.
pub(crate) struct Line {
    pub stop: u128,
    /// From the station's mark along the train.
    pub dir: IVec3,
    pub bogeys: Vec<IVec3>,
}

/// `StationAssembly.assembleFromStation`, its first checks.
pub(crate) fn line(h: &dyn ServerHost, l: LevelRef, at: IVec3) -> Result<Line, &'static str> {
    let assembling = kinetics::prop(&transport::state_at(h, l, at), "assembling") == Some("true");
    let stop = station::read_stop(h, l, at).filter(|_| assembling).ok_or("no_track")?;
    let area = station::area(h, l, &stop).ok_or("no_track")?;
    if area.bogeys.is_empty() {
        return Err("no_bogeys");
    }
    let bogeys = area.bogeys.iter().map(|i| area.start + IVec3::Y + area.dir * *i).collect();
    Ok(Line { stop: stop.id, dir: area.dir, bogeys })
}

pub(crate) fn stop_id(h: &dyn Host, l: LevelRef, at: IVec3) -> Option<u128> {
    station::read_stop(h, l, at).map(|s| s.id)
}

pub(crate) fn is_bogey(state: &str) -> bool {
    matches!(kinetics::block_of(state), station::SMALL | station::LARGE)
}

pub(crate) fn is_large(state: &str) -> bool {
    kinetics::block_of(state) == station::LARGE
}

/// The station shows why nothing was assembled. `carriage` counts from 1, -1 is none of them.
pub(crate) fn refuse(h: &mut dyn ServerHost, l: LevelRef, at: IVec3, carriage: i32, key: &str, args: Vec<String>) {
    let fault = Fault { carriage, key: format!("loconautics.station.sabletrain.{key}"), args };
    assemble::show_fault(h, l, at, &fault);
}

pub(crate) fn refuse_search(h: &mut dyn ServerHost, l: LevelRef, at: IVec3, carriage: usize, error: &str) {
    assemble::show_fault(h, l, at, &Fault::search(carriage, error));
}

/// The assembly mode ends; the answer is the name of the train that was taken apart here before.
pub(crate) fn assembled(h: &mut dyn ServerHost, l: LevelRef, at: IVec3) -> String {
    let st = transport::state_at(h, l, at);
    if kinetics::block_of(&st) == station::ID {
        super::prop_write(h, l, at, &super::with_prop(&st, "assembling", "false"));
    }
    assemble::clear_fault(h, l, at);
    assemble::swap_name(h, l, at, "")
}

pub(crate) fn remember_name(h: &mut dyn ServerHost, l: LevelRef, at: IVec3, name: &str) {
    assemble::swap_name(h, l, at, name);
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::network::Edge;

    fn net(edges: &[([i32; 3], [i32; 3], Option<super::super::Curve>)]) -> Arc<Network> {
        let mut g = Network::default();
        for (i, (a, b, curve)) in edges.iter().enumerate() {
            let length = curve.map_or(travel::point(*a).distance(travel::point(*b)), |c| c.length());
            g.edges.push(Edge { ends: [*a, *b], length, curve: *curve, portal: false });
            for n in [a, b] {
                g.nodes.entry(*n).or_default().push(i);
            }
        }
        Arc::new(g)
    }

    fn at(a: [i32; 3], b: [i32; 3], distance: f64) -> EdgePosition {
        EdgePosition { graph: 1, nodes: [a, b], distance }
    }

    /// Straight for 20, a quarter bend of 10, straight for 20.
    fn bend() -> (Arc<Network>, EdgePosition) {
        use super::super::{geometry::End, Curve};
        let (a, b, c, d) = ([0, 0, 0], [40, 0, 0], [60, 0, 20], [60, 0, 60]);
        let end = |p: [i32; 3], axis: IVec3| End { pos: IVec3::ZERO, point: travel::point(p), axis, normal: DVec3::Y };
        let curve = Curve::new(end(b, IVec3::X), end(c, IVec3::NEG_Z));
        (net(&[(a, b, None), (b, c, Some(curve)), (c, d, None)]), at(a, b, 5.))
    }

    #[test]
    fn a_carriage_keeps_its_bogeys_apart_through_a_bend_and_back() {
        let (g, p) = bend();
        let mut r = Rails::place(g, p, &[0., 5.]).unwrap();
        let start = r.reference().unwrap();
        assert!(start.0.distance(DVec3::new(7.5, 0., 0.)) < 1e-9 && start.1.distance(DVec3::X) < 1e-9);
        let mut turned = false;
        for _ in 0..330 {
            assert!(!r.advance(0.1));
            let gap = r.center(0).distance(r.center(1));
            // The original measures after the first bogey has moved, so the others run a step's way closer.
            assert!((gap - 4.9).abs() < 0.02, "{gap}");
            turned |= r.headings()[0].dot(r.headings()[1]) < 0.95;
        }
        assert!(turned);
        assert!(r.reference().unwrap().1.distance(DVec3::Z) < 1e-3);
        for _ in 0..330 {
            assert!(!r.advance(-0.1));
        }
        let end = r.reference().unwrap();
        assert!(end.0.distance(start.0) < 0.1 && end.1.distance(DVec3::X) < 1e-3, "{end:?}");
    }

    #[test]
    fn the_other_bogeys_take_the_way_of_the_first() {
        // A fork: straight on, and slightly to the side.
        let (a, b, c, d) = ([0, 0, 0], [20, 0, 0], [60, 0, 0], [60, 0, 8]);
        let g = net(&[(a, b, None), (b, c, None), (b, d, None)]);
        let mut r = Rails::place(g, at(a, b, 1.), &[0., 4.]).unwrap();
        for _ in 0..12 {
            r.advance(1.);
        }
        let edge = r.spans[1].lead.nodes;
        assert_eq!(r.spans[0].trail.nodes, edge);
        // Coming back from the side track the bogeys meet on the first one again.
        for _ in 0..12 {
            r.advance(-1.);
        }
        assert_eq!(r.spans[1].lead.nodes, [a, b]);
        assert_eq!(r.path, vec![[a, b]]);
    }

    #[test]
    fn the_end_of_the_track_is_reported_once_it_is_reached() {
        let (a, b) = ([0, 0, 0], [20, 0, 0]);
        let mut r = Rails::place(net(&[(a, b, None)]), at(a, b, 5.), &[0.]).unwrap();
        assert!(!r.advance(4.));
        assert!(r.advance(1.));
        assert!((r.reference().unwrap().0.x - 9.5).abs() < 1e-6);
        assert!(!r.advance(-1.));
    }

    #[test]
    fn a_lost_bogey_leaves_the_others_their_distance() {
        let (a, b) = ([0, 0, 0], [60, 0, 0]);
        let mut r = Rails::place(net(&[(a, b, None)]), at(a, b, 2.), &[0., 4., 10.]).unwrap();
        r.keep(&[true, false, true]);
        assert_eq!((r.spans.len(), r.gaps.clone()), (2, vec![10.]));
    }
}
