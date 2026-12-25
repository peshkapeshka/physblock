//! Create 6.0.10 (MIT): TrackEdge.getIntersection, TrackGraph.resolveIntersectingEdgeGroups,
//! SignalEdgeGroup.walkIntersecting. Real flat crossing geometry, without introducing a junction.
use super::*;
use network::Network;
use std::sync::Arc;

#[derive(Clone, Copy)]
struct Sample {
    graph: u128,
    nodes: Nodes,
    distance: [f64; 2],
    p: DVec3,
    q: DVec3,
    flat_curve: bool,
}
pub(super) type Group = (u128, usize);
type Knot = (u128, Nodes, f64);
#[derive(Default)]
pub(super) struct Crossings {
    networks: Vec<(u128, Arc<Network>)>,
    coordinates: Vec<[Knot; 2]>,
    groups: Vec<Vec<Group>>,
}

fn meet(a: Sample, b: Sample) -> Option<[Knot; 2]> {
    if !(a.flat_curve || b.flat_curve)
        || (a.p.y - b.p.y).abs() > 1e-6
        || a.graph == b.graph && a.nodes.iter().any(|n| b.nodes.contains(n))
    {
        return None;
    }
    let u = a.q - a.p;
    let v = b.q - b.p;
    let gap = b.p - a.p;
    let det = u.cross(v).y;
    if det.abs() <= 1e-8 {
        return None;
    }
    let t = gap.cross(v).y / det;
    let s = gap.cross(u).y / det;
    if !(-1e-6..=1.000001).contains(&t) || !(-1e-6..=1.000001).contains(&s) {
        return None;
    }
    let knot = |seg: Sample, x: f64| {
        (
            seg.graph,
            seg.nodes,
            seg.distance[0] + (seg.distance[1] - seg.distance[0]) * x.clamp(0., 1.),
        )
    };
    Some([knot(a, t), knot(b, s)])
}
fn cells(s: Sample) -> impl Iterator<Item = (i32, i32, i32)> {
    let lo = s.p.min(s.q).floor().as_ivec3();
    let hi = s.p.max(s.q).floor().as_ivec3();
    let y = (s.p.y * 2.).round() as i32;
    (lo.x.div_euclid(8)..=hi.x.div_euclid(8))
        .flat_map(move |x| (lo.z.div_euclid(8)..=hi.z.div_euclid(8)).map(move |z| (x, y, z)))
}
impl Crossings {
    pub(super) fn update(&mut self, dim: &str) {
        self.index(network::rail_graphs(dim));
    }
    fn index(&mut self, networks: Vec<(u128, Arc<Network>)>) {
        if networks.len() == self.networks.len()
            && networks
                .iter()
                .zip(&self.networks)
                .all(|((id, a), (other, b))| id == other && Arc::ptr_eq(a, b))
        {
            return;
        }
        if !networks.iter().any(|(_, g)| {
            g.edges
                .iter()
                .any(|e| e.curve.is_some() && e.ends[0][1] == e.ends[1][1])
        }) {
            self.networks = networks;
            self.coordinates.clear();
            return;
        }
        let mut spatial = HashMap::<_, Vec<usize>>::new();
        let mut samples = Vec::new();
        let mut curve_segments = Vec::new();
        for (id, g) in &networks {
            for edge in &g.edges {
                let [a, b] = edge.ends;
                // Create keeps separated heights and declines inclined endpoint pairs.
                if a[1] != b[1] || !edge.length.is_finite() || edge.length < 1e-6 {
                    continue;
                }
                let on_curve = edge.curve.is_some();
                let steps = if on_curve {
                    (edge.length * 2.).ceil() as u32
                } else {
                    1
                };
                let mut prev = None;
                for k in 0..=steps {
                    let d = edge.length * f64::from(k) / f64::from(steps);
                    let Some((p, _, _)) = super::super::travel::sample(
                        g,
                        EdgePosition {
                            graph: *id,
                            nodes: [a, b],
                            distance: d,
                        },
                    ) else {
                        break;
                    };
                    if let Some((q, from)) = prev {
                        let seg = Sample {
                            graph: *id,
                            nodes: [a, b],
                            distance: [from, d],
                            p: q,
                            q: p,
                            flat_curve: on_curve,
                        };
                        let j = samples.len();
                        for bin in cells(seg) {
                            spatial.entry(bin).or_default().push(j);
                        }
                        if on_curve {
                            curve_segments.push(j);
                        }
                        samples.push(seg);
                    }
                    prev = Some((p, d));
                }
            }
        }
        let mut pairs = HashSet::new();
        let mut keys = HashSet::new();
        let mut all = Vec::new();
        for i in curve_segments {
            for j in cells(samples[i])
                .filter_map(|bin| spatial.get(&bin))
                .flatten()
                .copied()
            {
                if i == j || !pairs.insert((i.min(j), i.max(j))) {
                    continue;
                }
                if let Some(points) = meet(samples[i], samples[j]) {
                    let [a, b] = points.map(|(g, n, d)| (g, n, (d * 1e6).round() as i64));
                    if keys.insert((a.min(b), a.max(b))) {
                        all.push(points);
                    }
                }
            }
        }
        self.networks = networks;
        self.coordinates = all;
    }
    pub(super) fn graph_ids(&self) -> impl Iterator<Item = u128> + '_ {
        self.coordinates
            .iter()
            .flat_map(|p| p.iter().map(|(id, ..)| *id))
    }
    pub(super) fn regroup(&mut self, graphs: &HashMap<u128, Graph>) {
        let mut roots = HashMap::<Group, Group>::new();
        fn root(mut n: Group, roots: &HashMap<Group, Group>) -> Group {
            while let Some(&p) = roots.get(&n) {
                n = p;
            }
            n
        }
        for [a, b] in &self.coordinates {
            let Some(x) = graphs.get(&a.0) else {
                continue;
            };
            let Some(y) = graphs.get(&b.0) else {
                continue;
            };
            for i in x.group_at(a.1, a.2) {
                for j in y.group_at(b.1, b.2) {
                    let (p, q) = (root((a.0, i), &roots), root((b.0, j), &roots));
                    if p != q {
                        roots.insert(p.max(q), p.min(q));
                    }
                }
            }
        }
        let mut merged = HashMap::<_, Vec<_>>::new();
        for &n in roots.keys() {
            let p = root(n, &roots);
            merged.entry(p).or_insert_with(|| vec![p]).push(n);
        }
        self.groups = merged.into_values().collect();
    }
    /// Match SignalEdgeGroup.walkIntersecting without converting an unknown
    /// saved trail (used to stop automatic trains) into a real award.
    pub(super) fn confirmed_occupied(&self, graphs: &HashMap<u128, Graph>, group: Group, train: u128) -> bool {
        let busy = |&(id, segment): &Group| {
            graphs.get(&id).is_some_and(|g| g.confirmed_occupied(segment, train))
        };
        busy(&group) || self.groups.iter().find(|c| c.contains(&group)).is_some_and(|c| c.iter().any(busy))
    }
    pub(super) fn synchronize(&self, graphs: &mut HashMap<u128, Graph>) {
        for component in &self.groups {
            let present: Vec<_> = component
                .iter()
                .filter_map(|&(g, i)| Some(((g, i), graphs.get(&g)?.local_busy(i))))
                .collect();
            for &key in component {
                if let Some(g) = graphs.get_mut(&key.0) {
                    let ids = present
                        .iter()
                        .filter(|(q, _)| *q != key)
                        .flat_map(|(_, owners)| owners.iter())
                        .copied()
                        .collect();
                    g.set_overlap(key.1, ids);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn samples_real_bezier_arc_near_midpoint() {
        let a = End::from(IVec3::ZERO, "xo", DVec3::X).unwrap();
        let b = End::from(IVec3::new(9, 0, 9), "zo", DVec3::NEG_Z).unwrap();
        let curve = Curve::new(a, b);
        let turn = [
            super::super::super::graph::key(curve.a.point).to_array(),
            super::super::super::graph::key(curve.b.point).to_array(),
        ];
        let straight = [[8, 0, -2], [8, 0, 22]];
        let network = |nodes: Nodes, len, curve| {
            Arc::new(Network {
                edges: vec![network::Edge {
                    ends: nodes,
                    length: len,
                    curve,
                    portal: false,
                }],
                nodes: nodes.iter().map(|&n| (n, vec![0])).collect(),
            })
        };
        let mut found = Crossings::default();
        found.index(vec![
            (1, network(turn, curve.length(), Some(curve))),
            (2, network(straight, 12., None)),
        ]);
        assert_eq!(found.coordinates.len(), 1);
        let [t, s] = found.coordinates[0];
        assert_eq!((t.0, t.1), (1, turn));
        assert_eq!((s.0, s.1), (2, straight));
        assert!((3. ..9.).contains(&t.2));
        assert!((1. ..7.).contains(&s.2));
    }
    #[test]
    fn same_height_crossing_connects_busy_state_in_both_graphs_not_routes() {
        let make = |id, n, curve| Sample {
            graph: id,
            nodes: n,
            distance: [0., 10.],
            p: super::super::super::travel::point(n[0]),
            q: super::super::super::travel::point(n[1]),
            flat_curve: curve,
        };
        let a = [[0, 0, 0], [20, 0, 0]];
        let b = [[10, 0, -10], [10, 0, 10]];
        let points = meet(make(1, a, true), make(2, b, false)).unwrap();
        assert_eq!(points, [(1, a, 5.), (2, b, 5.)]);
        assert!(
            meet(
                make(1, a, true),
                make(2, [[10, 2, -10], [10, 2, 10]], false)
            )
            .is_none()
        );
        assert!(meet(make(1, a, false), make(2, b, false)).is_none());
        let mut graphs = HashMap::from([
            (
                1,
                Graph::build(
                    &[Edge { nodes: a, len: 10. }],
                    &[Cut {
                        nodes: a,
                        at: 2.,
                        cell: IVec3::ZERO,
                        cross: false,
                        power: false,
                    }],
                ),
            ),
            (
                2,
                Graph::build(
                    &[Edge { nodes: b, len: 10. }],
                    &[Cut {
                        nodes: b,
                        at: 2.,
                        cell: IVec3::X,
                        cross: false,
                        power: false,
                    }],
                ),
            ),
        ]);
        let mut crossing = Crossings {
            coordinates: vec![points],
            ..Default::default()
        };
        crossing.regroup(&graphs);
        assert!(
            graphs
                .get_mut(&1)
                .unwrap()
                .permit(10, a, 1., 3., &[], None, 0)
        );
        crossing.synchronize(&mut graphs);
        let other = graphs.get_mut(&2).unwrap();
        assert!(!other.permit(20, b, 1., 3., &[], None, 0));
        assert_eq!(other.aspects().next().unwrap().1, Aspect::Red);
        graphs.get_mut(&1).unwrap().pass(10, a, 1., 3., &[]);
        crossing.synchronize(&mut graphs);
        assert!(
            !graphs
                .get_mut(&2)
                .unwrap()
                .permit(20, b, 1., 3., &[], None, 0)
        );
    }
}
