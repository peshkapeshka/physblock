//! Create 6.0.10 (MIT): TrackEdge/BezierConnection, TravellingPoint, Navigation.
//! Traversal is a pure operation over a snapshot. All crossings are reported in
//! order, and vessel motion/inventory writes happen only after the caller commits.
use super::{
    graph,
    network::{Edge, EdgePosition, Network},
    up,
};
use crate::*;
use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap, VecDeque};

pub(super) type Nodes = [[i32; 3]; 2];
pub(super) fn reverse(nodes: Nodes) -> Nodes {
    [nodes[1], nodes[0]]
}
pub(super) fn point(p: [i32; 3]) -> DVec3 {
    IVec3::from_array(p).as_dvec3() / 2.
}
fn other(edge: &Edge, a: [i32; 3]) -> [i32; 3] {
    if edge.ends[0] == a {
        edge.ends[1]
    } else {
        edge.ends[0]
    }
}
pub(super) fn edge(g: &Network, n: Nodes) -> Option<&Edge> {
    for &i in g.nodes.get(&n[0])? {
        let e = &g.edges[i];
        if other(e, n[0]) == n[1] {
            return Some(e);
        }
    }
    None
}
fn reversed(e: &Edge, n: Nodes) -> bool {
    e.curve
        .is_some_and(|c| graph::key(c.a.point).to_array() != n[0])
}
/// 16 intervals, same sampling as BezierConnection.Runtime's length.
fn arc_t(c: super::Curve, distance: f64) -> f64 {
    let mut p = c.a.point;
    let mut have = 0.;
    for i in 1..=16 {
        let q = c.sample(i as f64 / 16.).0;
        let len = q.distance(p);
        if distance <= have + len && len > 1e-12 {
            return ((i - 1) as f64 + ((distance - have) / len).clamp(0., 1.)) / 16.;
        }
        have += len;
        p = q;
    }
    1.
}
fn at(e: &Edge, n: Nodes, t: f64) -> DVec3 {
    if let Some(c) = e.curve {
        c.sample(if reversed(e, n) { 1. - t } else { t }).0
    } else {
        point(n[0]).lerp(point(n[1]), t)
    }
}
fn heading(e: &Edge, n: Nodes, start: bool) -> DVec3 {
    if start {
        (at(e, n, 0.25) - at(e, n, 0.)).normalize_or_zero()
    } else {
        (at(e, n, 1.) - at(e, n, 0.75)).normalize_or_zero()
    }
}
pub(super) fn sample(g: &Network, p: EdgePosition) -> Option<(DVec3, DVec3, DVec3)> {
    let e = edge(g, p.nodes)?;
    if !p.distance.is_finite() || p.distance < 0. || p.distance > e.length + 1e-6 {
        return None;
    }
    if e.portal {
        return Some((point(p.nodes[0]), DVec3::ZERO, DVec3::Y));
    }
    if let Some(c) = e.curve {
        let rev = reversed(e, p.nodes);
        let t = arc_t(
            c,
            if rev {
                e.length - p.distance
            } else {
                p.distance
            },
        );
        let (pos, dir) = c.sample(t);
        return Some((pos, dir * if rev { -1. } else { 1. }, up(c, t)));
    }
    let dir = (point(p.nodes[1]) - point(p.nodes[0])).normalize_or_zero();
    let normal = (DVec3::Y - dir * dir.y).normalize_or_zero();
    Some((at(e, p.nodes, p.distance / e.length), dir, normal))
}
fn connections(g: &Network, n: Nodes) -> impl Iterator<Item = Nodes> + '_ {
    let base = edge(g, n);
    g.nodes
        .get(&n[1])
        .into_iter()
        .flatten()
        .map(move |&i| &g.edges[i])
        .filter_map(move |e| {
            let to = other(e, n[1]);
            let next = [n[1], to];
            let base = base?;
            (to != n[0]
                && (base.portal
                    || e.portal
                    || heading(base, n, false).dot(heading(e, next, true)) > 7. / 8.))
                .then_some(next)
        })
}
#[derive(Clone, Debug)]
pub(super) struct Walk {
    pub end: EdgePosition,
    pub moved: f64,
    pub spans: Vec<(EdgePosition, EdgePosition)>,
    pub branches: Vec<Nodes>,
}
/// Follow Create's tangent rule. A selected forward route may be supplied for
/// navigation or for following a leading axle. Otherwise the requested steer
/// (positive = left, negative = right, zero = along tangent) chooses the branch.
pub(super) fn walk(
    g: &Network,
    start: EdgePosition,
    delta: f64,
    steer: i8,
    route: &[Nodes],
) -> Option<Walk> {
    walk_impl(g, start, delta, steer, route, false)
}
pub(super) fn walk_authorized(
    g: &Network,
    start: EdgePosition,
    delta: f64,
    route: &[Nodes],
) -> Option<Walk> {
    let expect = if delta < 0. {
        reverse(start.nodes)
    } else {
        start.nodes
    };
    if route.first() != Some(&expect) {
        return None;
    }
    walk_impl(g, start, delta, 0, route, true)
}
fn walk_impl(
    g: &Network,
    start: EdgePosition,
    delta: f64,
    steer: i8,
    route: &[Nodes],
    strict: bool,
) -> Option<Walk> {
    if !delta.is_finite() || delta.abs() > 256. {
        return None;
    }
    let backwards = delta < 0.;
    let sign = if backwards { -1. } else { 1. };
    let mut p = start;
    let mut left = delta.abs();
    let mut spans = Vec::new();
    let mut branches = Vec::new();
    for _ in 0..1024 {
        let e = edge(g, p.nodes)?;
        if !p.distance.is_finite()
            || p.distance < 0.
            || p.distance > e.length + 1e-7
            || e.length <= 0. && !e.portal
        {
            return None;
        }
        let available = if backwards {
            p.distance
        } else {
            e.length - p.distance
        };
        let step = left.min(available);
        if step > 0. {
            let from = p;
            p.distance = (p.distance + sign * step).clamp(0., e.length);
            spans.push((from, p));
            left -= step;
        }
        if left <= 1e-9 {
            break;
        }
        let incoming = if backwards { reverse(p.nodes) } else { p.nodes };
        let normal = sample(g, p)?.2;
        let side = heading(e, incoming, false).cross(normal);
        let candidates = connections(g, incoming).collect::<Vec<_>>();
        let preferred = if strict {
            route.get(branches.len() + 1).copied()
        } else {
            route
                .windows(2)
                .find(|w| w[0] == incoming && candidates.contains(&w[1]))
                .map(|w| w[1])
        };
        let next = preferred.filter(|n| candidates.contains(n)).or_else(|| {
            if strict {
                return None;
            }
            candidates.into_iter().min_by(|a, b| {
                let err = |n: Nodes| {
                    (side.dot(heading(edge(g, n).unwrap(), n, true))
                        - f64::from(steer.clamp(-1, 1)))
                    .abs()
                };
                err(*a).total_cmp(&err(*b)).then_with(|| a.cmp(b))
            })
        });
        let Some(next) = next else { break };
        branches.push(next);
        p.nodes = if backwards { reverse(next) } else { next };
        p.distance = if backwards {
            edge(g, p.nodes)?.length
        } else {
            0.
        };
    }
    Some(Walk {
        end: p,
        moved: (delta.abs() - left) * sign,
        spans,
        branches,
    })
}

#[derive(Clone, Debug)]
pub(super) struct Route {
    pub spans: Vec<Nodes>,
    pub backwards: bool,
    pub distance: f64,
}
#[derive(Clone, Copy, PartialEq)]
struct Frontier(f64, Nodes);
impl Eq for Frontier {}
impl Ord for Frontier {
    fn cmp(&self, b: &Self) -> Ordering {
        b.0.total_cmp(&self.0).then_with(|| self.1.cmp(&b.1))
    }
}
impl PartialOrd for Frontier {
    fn partial_cmp(&self, b: &Self) -> Option<Ordering> {
        Some(self.cmp(b))
    }
}
/// Dijkstra over directed incidences, so reverse travel through a switch, pulling
/// onto an unrelated crossing and destination on the wrong side are not implicit.
pub(super) fn route(
    g: &Network,
    from: EdgePosition,
    to: EdgePosition,
    backwards: bool,
) -> Option<Route> {
    route_via(g,from,to,backwards,|_,_|true)
}

/// Filters exact directed intervals, not an entire edge that could extend
/// beyond a destination or start behind another signal.
pub(super) fn route_via(
    g:&Network,from:EdgePosition,to:EdgePosition,backwards:bool,
    allows:impl Fn(EdgePosition,EdgePosition)->bool,
)->Option<Route>{
    let interval=|nodes,a,b|allows(EdgePosition{graph:from.graph,nodes,distance:a},
        EdgePosition{graph:from.graph,nodes,distance:b});
    if from.graph != to.graph {
        return None;
    }
    let len = edge(g, from.nodes)?.length;
    let (start, have) = if backwards {
        (reverse(from.nodes), len - from.distance)
    } else {
        (from.nodes, from.distance)
    };
    let finish = to.nodes;
    let end = to.distance;
    edge(g, finish)?;
    if start==finish && end>=have && interval(start,have,end) {
        return Some(Route {
            spans: vec![start],
            backwards,
            distance: end - have,
        });
    }
    if !interval(start,have,len){return None;}
    let mut q = BinaryHeap::from([Frontier(len - have, start)]);
    let mut best = HashMap::from([(start, len - have)]);
    let mut prev = HashMap::new();
    while let Some(Frontier(cost, at)) = q.pop() {
        if best.get(&at) != Some(&cost) {
            continue;
        }
        for next in connections(g,at) {
            let len=edge(g,next)?.length;
            if next==finish && interval(next,0.,end) {
                let mut result = VecDeque::from([at, next]);
                let mut p = at;
                while p != start {
                    p = *prev.get(&p)?;
                    result.push_front(p);
                }
                return Some(Route {
                    spans: result.into(),
                    backwards,
                    distance: cost + end,
                });
            }
            if !interval(next,0.,len){continue;}
            let d=cost+len;
            if best.get(&next).is_none_or(|b| d < *b) {
                best.insert(next, d);
                prev.insert(next, at);
                q.push(Frontier(d, next));
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    fn p(x: i32, z: i32) -> [i32; 3] {
        [x * 2, 0, z * 2]
    }
    fn add(g: &mut Network, a: [i32; 3], b: [i32; 3], curve: Option<super::super::Curve>) {
        let i = g.edges.len();
        g.edges.push(Edge {
            ends: [a, b],
            length: curve.map_or(point(a).distance(point(b)), |c| c.length()),
            curve,
            portal: false,
        });
        for n in [a, b] {
            g.nodes.entry(n).or_default().push(i);
        }
    }
    fn start(a: [i32; 3], b: [i32; 3], distance: f64) -> EdgePosition {
        EdgePosition {
            graph: 1,
            nodes: [a, b],
            distance,
        }
    }
    #[test]
    fn one_way_cuts_choose_legal_detours_and_allow_a_stop_before_the_cut() {
        let (a,b,c,d,u,v)=(p(0,0),p(10,0),p(40,0),p(50,0),p(20,3),p(30,3));
        let mut g=Network::default();
        for (u,v) in [(a,b),(b,c),(c,d),(b,u),(u,v),(v,c)] {add(&mut g,u,v,None);}
        let from=start(a,b,2.);
        let to=start(c,d,5.);
        let permits=|x:EdgePosition,y:EdgePosition|x.nodes!=[b,c] || x.distance>8. || y.distance<=8.;
        assert_eq!(route(&g,from,to,false).unwrap().spans,vec![[a,b],[b,c],[c,d]]);
        assert_eq!(route_via(&g,from,to,false,permits).unwrap().spans,vec![[a,b],[b,u],[u,v],[v,c],[c,d]]);
        let stop=start(b,c,6.);
        assert_eq!(route_via(&g,start(b,c,1.),stop,false,permits).unwrap().distance,5.);
        assert!(route_via(&g,start(b,c,1.),start(b,c,12.),false,permits).is_none());
    }
    #[test]
    fn dijkstra_endpoints_are_in_strict_traversal_order_both_directions() {
        let mut g = Network::default();
        let (a, b, c, d) = (p(0, 0), p(4, 0), p(8, 0), p(12, 0));
        for (u, v) in [(a, b), (b, c), (c, d)] {
            add(&mut g, u, v, None);
        }
        let head = start(a, b, 1.);
        for (at, expected) in [
            (start(b, c, 2.), vec![[a, b], [b, c]]),
            (start(c, d, 2.), vec![[a, b], [b, c], [c, d]]),
        ] {
            let r = route(&g, head, at, false).unwrap();
            assert_eq!(r.spans, expected);
            assert_eq!(
                walk_authorized(&g, head, r.distance, &r.spans).unwrap().end,
                at
            );
        }
        let head = start(c, d, 2.);
        let target = start(b, a, 2.);
        let r = route(&g, head, target, true).unwrap();
        assert_eq!(r.spans, vec![[d, c], [c, b], [b, a]]);
        let at = walk_authorized(&g, head, -r.distance, &r.spans)
            .unwrap()
            .end;
        assert_eq!(at.nodes, reverse(target.nodes));
        assert_eq!(sample(&g, at).unwrap().0, sample(&g, target).unwrap().0);
    }

    #[test]
    fn bidirectional_travel_and_platform_approach() {
        let mut g = Network::default();
        add(&mut g, p(0, 0), p(4, 0), None);
        add(&mut g, p(4, 0), p(8, 0), None);
        add(&mut g, p(4, 0), p(4, 4), None);
        let a = start(p(0, 0), p(4, 0), 2.);
        let b = start(p(4, 0), p(8, 0), 1.);
        let r = route(&g, a, b, false).unwrap();
        assert_eq!(r.distance, 3.);
        let m = walk(&g, a, 3., 0, &r.spans).unwrap();
        assert_eq!(m.end, b);
        assert_eq!(m.moved, 3.);
        assert_eq!(m.spans.len(), 2);
        assert_eq!(walk(&g, b, -3., 0, &[]).unwrap().end, a);
        assert!(route(&g, b, a, true).is_none());
        let r = route(&g, b, start(p(4, 0), p(0, 0), 2.), true).unwrap();
        assert_eq!(r.distance, 3.);
        assert_eq!(walk(&g, b, 8., 0, &[]).unwrap().moved, 3.);
        assert!(route(&g, a, start(p(4, 0), p(4, 4), 1.), false).is_none());
    }
    #[test]
    fn curve_axis_and_distance_are_direction_independent() {
        let a = super::super::End::from(IVec3::ZERO, "xo", DVec3::X).unwrap();
        let b = super::super::End::from(IVec3::new(5, 0, 5), "zo", DVec3::NEG_Z).unwrap();
        let c = super::super::Curve::new(a, b);
        let mut g = Network::default();
        let ca = graph::key(a.point).to_array();
        let cb = graph::key(b.point).to_array();
        add(&mut g, cb, ca, Some(c));
        let e = start(ca, cb, 1.2);
        let back = start(cb, ca, c.length() - 1.2);
        let (p, d, n) = sample(&g, e).unwrap();
        let (p2, d2, n2) = sample(&g, back).unwrap();
        assert!(p.distance(p2) < 1e-10);
        assert!((d + d2).length() < 1e-10);
        assert!(n.distance(n2) < 1e-10);
        let m = walk(&g, e, 2., 0, &[]).unwrap();
        assert!((m.end.distance - 3.2).abs() < 1e-10);
        let d = sample(&g, m.end).unwrap().0.distance(p);
        assert!(d > 1.93 && d <= 2.05, "{d}");
    }
    #[test]
    fn planned_travel_stops_at_invalid_or_exhausted_route() {
        let mut g = Network::default();
        add(&mut g, p(0, 0), p(4, 0), None);
        add(&mut g, p(4, 0), p(8, 0), None);
        add(&mut g, p(4, 0), p(4, 5), None);
        let a = start(p(0, 0), p(4, 0), 3.5);
        let rival = [p(4, 0), p(4, 5)];
        let m = walk_authorized(&g, a, 2., &[a.nodes, rival]).unwrap();
        assert_eq!(m.moved, 0.5);
        assert_eq!(m.end.distance, 4.);
        let m = walk_authorized(&g, a, 2., &[a.nodes, [p(4, 0), p(8, 0)]]).unwrap();
        assert_eq!(m.moved, 2.);
    }
}
