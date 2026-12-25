//! Create 6.0.10-280 (MIT): RollerMovementBehaviour.createHeightProfileForTracks,
//! RollerTravellingPoint.edgeTraversedFrom, PaveTask, TrackPaverV2.pave/straight/curve.
//! Uses the actual selected carriage's first bogey and the loaded read-only graph.
use super::{
    Curve,
    network::{EdgePosition, Network, graph},
    travel, up,
};
use crate::{DVec3, IVec3};
use std::collections::BTreeMap;

pub(crate) type Profile = Vec<(IVec3, bool)>;
type Heights = BTreeMap<(i32, i32), f32>;

pub(crate) fn on_train(dim: &str, id: u128, body: u64, cell: IVec3, facing: IVec3) -> Profile {
    let Some((point, bogey, dir)) = super::train::roller_origin(dim, id, body) else {
        return Vec::new();
    };
    let Some(g) = graph(dim, point.graph) else {
        return Vec::new();
    };
    let local = cell - bogey;
    let (across, ahead) = offsets(local, dir, facing);
    trace(&g, point, across, ahead, local.y)
}

fn clockwise(d: IVec3) -> IVec3 {
    IVec3::new(-d.z, 0, d.x)
}

fn offsets(local: IVec3, dir: IVec3, facing: IVec3) -> (f64, f64) {
    // Initial entity orientation is assemblyDirection.getClockWise(); the
    // carriage's zero is the first bogey (not Horizon's plot minimum corner).
    let orientation = clockwise(dir);
    let sign = orientation.x + orientation.z;
    let (w, l) = if dir.x != 0 {
        (-local.z, -local.x)
    } else {
        (-local.x, local.z)
    };
    (
        f64::from(w * sign),
        f64::from(l * sign + i32::from(facing == clockwise(orientation))),
    )
}

fn trace(g: &Network, wheel: EdgePosition, across: f64, ahead: f64, y: i32) -> Profile {
    let Some(to_start) = travel::walk(g, wheel, ahead, 0, &[]) else {
        return Vec::new();
    };
    let Some(scanned) = travel::walk(g, to_start.end, 2., 0, &[]) else {
        return Vec::new();
    };
    let mut out = Heights::new();
    for (from, to) in scanned.spans {
        let Some(edge) = travel::edge(g, from.nodes) else {
            continue;
        };
        if let Some(mut c) = edge.curve {
            if super::graph::key(c.a.point).to_array() != from.nodes[0] {
                std::mem::swap(&mut c.a, &mut c.b);
            }
            curve(&mut out, c, across, from.distance, to.distance);
        } else {
            let a = travel::point(from.nodes[0]);
            let b = travel::point(from.nodes[1]);
            let diff = b - a;
            let step = diff.clamp(DVec3::splat(-1.), DVec3::ONE);
            let extent = ((to.distance - from.distance) / step.length() + 0.5).floor() as i32;
            let safe = from.distance.max(1. / 16.).min(edge.length - 1. / 16.);
            let start = (a.lerp(b, safe / edge.length)
                - DVec3::Y * if diff.y != 0. { 1. } else { 0.5 })
            .floor()
            .as_ivec3();
            straight(&mut out, start, step, across, extent);
        }
    }
    out.into_iter()
        .map(|((x, z), height)| {
            let height = height + y as f32;
            let floor = height.floor();
            (
                IVec3::new(x, floor as i32, z),
                f64::from(height) > f64::from(floor) + 0.45,
            )
        })
        .collect()
}

fn straight(out: &mut Heights, start: IVec3, dir: DVec3, mut r: f64, n: i32) {
    let start = start.as_dvec3() + 0.5;
    let main_normal = dir.cross(DVec3::Y);
    let heading = dir.normalize_or_zero();
    let diagonal = dir.x.hypot(dir.z) > 1.125;
    let sign = if r == 0. { 0. } else { r.signum() };
    let mut next = r + sign;
    if diagonal {
        let sqrt2 = f64::from(std::f32::consts::SQRT_2);
        r /= sqrt2;
        next /= sqrt2;
    }
    let offset = (r.abs() * 2. + 0.5) as i32;
    let next_offset = (next.abs() * 2. + 0.5) as i32;
    let mut add = |v: DVec3| {
        let p = v.floor().as_ivec3();
        out.insert((p.x, p.z), p.y as f32);
    };
    for i in 0..n {
        let main = start + dir * f64::from(i);
        let q = main + main_normal * (sign * f64::from(offset / 2));
        if !diagonal {
            add(q);
            continue;
        }
        if offset % 2 == 1 || next_offset % 2 == 0 {
            for side in [1., -1.] {
                add(q + (heading * side + main_normal.normalize_or_zero() * sign) * 0.5);
            }
        }
        if offset % 2 == 0 || next_offset % 2 == 1 {
            add(if offset % 2 == 1 {
                main + main_normal * (sign * f64::from((offset + 1) / 2))
            } else {
                q
            });
        }
    }
}

fn triangle(a: [f32; 2], b: [f32; 2], c: [f32; 2], p: [f32; 2]) -> bool {
    let x = p[0] - c[0];
    let y = p[1] - c[1];
    let cbx = c[0] - b[0];
    let bcy = b[1] - c[1];
    let ax = a[0] - c[0];
    let d = bcy * ax + cbx * (a[1] - c[1]);
    let s = bcy * x + cbx * y;
    let t = (c[1] - a[1]) * x + ax * y;
    if d < 0. {
        s <= 0. && t <= 0. && s + t >= d
    } else {
        s >= 0. && t >= 0. && s + t <= d
    }
}

fn curve(out: &mut Heights, c: Curve, across: f64, from: f64, to: f64) {
    let len = c.length();
    if !len.is_finite() || len <= 0. {
        return;
    }
    let base = c.a.pos;
    let mut bottom = BTreeMap::<(i32, i32), f64>::new();
    let section = |t| {
        let (point, tangent) = c.sample(t);
        let n = up(c, t);
        let foot = point - base.as_dvec3() + DVec3::Y * (3. / 16.) - n * f64::from(1.175_f32);
        (foot, n.cross(tangent).normalize_or_zero())
    };
    let xy = |v: DVec3| [v.x as f32, v.z as f32];
    let lo = -across - 0.575;
    let hi = -across + 0.575;
    for ts in c.segment_ts().windows(2) {
        if ts[1] < from / len || ts[0] > to / len {
            continue;
        }
        let (f, side) = section(ts[0]);
        let (n, next_side) = section(ts[1]);
        let a = f + side * hi;
        let b = n + next_side * hi;
        let c = n + next_side * lo;
        let d = f + side * lo;
        let min = a.min(b).min(c).min(d).floor().as_ivec3();
        let max = a.max(b).max(c).max(d).floor().as_ivec3();
        let height = (f.y + n.y) / 2.;
        for x in min.x..=max.x {
            for z in min.z..=max.z {
                let p = [x as f32 + 0.5, z as f32 + 0.5];
                if triangle(xy(a), xy(b), xy(c), p) || triangle(xy(a), xy(c), xy(d), p) {
                    bottom
                        .entry((x, z))
                        .and_modify(|v| *v = v.min(height))
                        .or_insert(height);
                }
            }
        }
    }
    for ((x, z), height) in bottom {
        let floor = height.floor();
        let half = if height - floor >= 0.5 { 0.5 } else { 0. };
        out.insert(
            (x + base.x, z + base.z),
            (floor as i32 + base.y) as f32 + half,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::super::network::Edge;
    use super::*;
    #[test]
    fn relative_offsets_use_first_bogey_not_plot_origin() {
        let cell = IVec3::new(3, 2, 4);
        assert_eq!(offsets(cell, IVec3::X, IVec3::NEG_X), (-4., -2.));
        assert_eq!(offsets(cell, IVec3::Z, IVec3::NEG_Z), (3., -3.));
        assert_eq!(offsets(cell, IVec3::NEG_X, IVec3::X), (4., 4.));
    }
    #[test]
    fn measure_actual_edge_span_under_an_incline() {
        let nodes = [[1, 128, 1], [21, 148, 1]];
        let mut g = Network::default();
        g.edges.push(Edge {
            ends: nodes,
            length: 10. * 2f64.sqrt(),
            curve: None,
            portal: false,
        });
        for p in nodes {
            g.nodes.insert(p, vec![0]);
        }
        let pos = EdgePosition {
            graph: 0,
            nodes,
            distance: 3. * 2f64.sqrt(),
        };
        assert_eq!(
            trace(&g, pos, 1., 0., 0),
            vec![(IVec3::new(3, 66, 1), false)]
        );
        assert_eq!(
            trace(&g, pos, 1., 2f64.sqrt(), 2),
            vec![(IVec3::new(4, 69, 1), false)]
        );
    }
    #[test]
    fn curved_strip_scans_only_its_interval_and_preserves_half_height() {
        use super::super::End;
        let a = End {
            pos: IVec3::new(-20, 64, -20),
            axis: IVec3::X,
            normal: DVec3::Y,
            point: DVec3::new(-19.5, 64., -19.5),
        };
        let b = End {
            pos: IVec3::new(-10, 65, -20),
            axis: IVec3::NEG_X,
            normal: DVec3::Y,
            point: DVec3::new(-9.5, 65., -19.5),
        };
        let c = Curve { a, b, h: 3., girder:false };
        let mut first = Heights::new();
        curve(&mut first, c, 0., 0., 2.);
        let mut middle = Heights::new();
        curve(&mut middle, c, 0., 4., 6.);
        assert!(!first.is_empty() && !middle.is_empty());
        assert!(
            first
                .iter()
                .all(|(&(x, z), &y)| x < -16 && z == -20 && y == 63.)
        );
        assert_eq!(
            middle,
            Heights::from([((-16, -20), 63.), ((-15, -20), 63.5), ((-14, -20), 63.5)])
        );
    }

    #[test]
    fn diagonal_raster_and_triangle_boundaries() {
        let mut out = Heights::new();
        straight(
            &mut out,
            IVec3::new(0, 64, 0),
            DVec3::new(1., 0., 1.),
            1.,
            1,
        );
        assert_eq!(
            out,
            Heights::from([((-1, 1), 64.), ((-1, 0), 64.), ((0, 1), 64.)])
        );
        for (a, b, c) in [
            ([0., 0.], [2., 0.], [0., 2.]),
            ([0., 0.], [0., 2.], [2., 0.]),
        ] {
            assert!(triangle(a, b, c, [0.5, 0.5]));
            assert!(triangle(a, b, c, [1., 1.]));
            assert!(!triangle(a, b, c, [1., 1.1]));
        }
    }
}
