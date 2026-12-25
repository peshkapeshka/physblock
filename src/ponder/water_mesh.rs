//! Standalone unit probe, not a registered/visible Ponder scene:
//! rustc --edition=2024 --test src/ponder/water_mesh.rs -o /var/tmp/ponder-water-probe
//! Source: pinned Horizon mesher/fluid.rs and horizon-world fluid{,_flow}.rs.
//! The current source fixture uses only actual water, full occluding stone and air.
pub(crate) type Pos = [i32; 3];
const EPS: f32 = 0.001;
pub(crate) const FLOW: &str = "block/water_flow";
pub(crate) const STILL: &str = "block/water_still";
const UP: Pos = [0, 1, 0];
const DOWN: Pos = [0, -1, 0];
const SIDES: [Pos; 4] = [[0, 0, -1], [1, 0, 0], [0, 0, 1], [-1, 0, 0]];
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Cell {
    Air,
    Full,
    Water(u8),
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Face {
    pub(crate) normal: Pos,
    pub(crate) sprite: &'static str,
    pub(crate) xyz: [[f32; 3]; 4],
    pub(crate) uv: [[f32; 2]; 4],
}
fn plus(p: Pos, q: Pos) -> Pos {
    std::array::from_fn(|i| p[i] + q[i])
}
fn amount(c: Cell) -> f32 {
    match c {
        Cell::Water(0 | 8..=15) => 8. / 9.,
        Cell::Water(l @ 1..=7) => f32::from(8 - l) / 9.,
        Cell::Water(_) => panic!("non-vanilla level"),
        _ => 0.,
    }
}
fn exists(c: Cell) -> bool {
    matches!(c, Cell::Water(_))
}
pub(crate) fn mesh(at: Pos, world: impl Fn(Pos) -> Cell) -> Vec<Face> {
    let get = |p| world(plus(at, p));
    let own = amount(get([0; 3]));
    if own == 0. {
        return Vec::new();
    }
    let height = |p| match get(p) {
        Cell::Air => 0.,
        Cell::Full => -1.,
        _ if exists(get(plus(p, UP))) => 1.,
        water => amount(water),
    };
    let around = [SIDES[0], SIDES[3], SIDES[2], SIDES[1]];
    // NW, SW, SE, NE match Java's winding and NW→SE triangulation.
    let [nw, sw, se, ne]: [f32; 4] = std::array::from_fn(|i| {
        let a = around[i];
        let b = around[(i + 1) % 4];
        let ah = height(a);
        let bh = height(b);
        let center = height([0; 3]);
        if [center, ah, bh].into_iter().any(|v| v >= 1.) {
            return 1.;
        }
        let diag = if ah > 0. || bh > 0. {
            height(plus(a, b))
        } else {
            -1.
        };
        if diag >= 1. {
            return 1.;
        }
        let (weighted, weight) = [center, ah, bh, diag]
            .into_iter()
            .filter(|h| *h >= 0.)
            .map(|h| if h >= 0.8 { (10. * h, 10.) } else { (h, 1.) })
            .fold((0., 0.), |a, b| (a.0 + b.0, a.1 + b.1));
        weighted / weight
    });
    let mut faces = Vec::new();
    let mut put = |normal, sprite, xyz, uv| {
        faces.push(Face {
            normal,
            sprite,
            xyz,
            uv,
        })
    };
    let square = [[0., 0.], [0., 1.], [1., 1.], [1., 0.]];
    let bottom = if get(DOWN) == Cell::Air { EPS } else { 0. };
    let top = get(UP) == Cell::Air;
    let [nw, sw, se, ne] = [nw, sw, se, ne].map(|y| if top { y - EPS } else { y });
    if top {
        let [dx, dz] = SIDES.into_iter().fold([0f64; 2], |mut sum, side| {
            let n = get(side);
            let h = amount(n);
            let lower = amount(get(plus(side, DOWN)));
            let d = if h > 0. {
                own - h
            } else if n == Cell::Air && lower > 0. {
                own - (lower - 8. / 9.)
            } else {
                0.
            };
            sum[0] += f64::from(side[0] as f32 * d);
            sum[1] += f64::from(side[2] as f32 * d);
            sum
        });
        let (sprite, uv) = if dx == 0. && dz == 0. {
            (STILL, square)
        } else {
            let angle = dz.atan2(dx) as f32 - std::f32::consts::FRAC_PI_2;
            let (s, c) = angle.sin_cos();
            (
                FLOW,
                [
                    [-c - s, -c + s],
                    [-c + s, c + s],
                    [c + s, c - s],
                    [c - s, -c - s],
                ]
                .map(|v| v.map(|w| 0.5 + 0.25 * w)),
            )
        };
        put(
            UP,
            sprite,
            [[0., nw, 0.], [0., sw, 1.], [1., se, 1.], [1., ne, 0.]],
            uv,
        );
    }
    if bottom > 0. {
        put(
            DOWN,
            STILL,
            [
                [0., bottom, 0.],
                [1., bottom, 0.],
                [1., bottom, 1.],
                [0., bottom, 1.],
            ],
            [[0., 0.], [1., 0.], [1., 1.], [0., 1.]],
        );
    }
    for (side, [h0, h1], [x0, z0], [x1, z1]) in [
        (SIDES[0], [nw, ne], [0., EPS], [1., EPS]),
        (SIDES[1], [ne, se], [1. - EPS, 0.], [1. - EPS, 1.]),
        (SIDES[2], [se, sw], [1., 1. - EPS], [0., 1. - EPS]),
        (SIDES[3], [sw, nw], [EPS, 1.], [EPS, 0.]),
    ] {
        if get(side) != Cell::Air {
            continue;
        }
        put(
            side,
            FLOW,
            [
                [x0, h0, z0],
                [x1, h1, z1],
                [x1, bottom, z1],
                [x0, bottom, z0],
            ],
            [
                [0., (1. - h0) * 0.5],
                [0.5, (1. - h1) * 0.5],
                [0.5, 0.5],
                [0., 0.5],
            ],
        );
    }
    faces
}
#[cfg(test)]
pub(crate) fn translated(face: Face, at: Pos, shift: [f32; 3]) -> Face {
    Face {
        xyz: face
            .xyz
            .map(|p| std::array::from_fn(|i| p[i] + at[i] as f32 + shift[i])),
        ..face
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    const ORIGINAL: [(Pos, u8); 5] = [
        ([3, 1, 1], 8),
        ([3, 2, 1], 8),
        ([3, 3, 1], 2),
        ([3, 3, 2], 1),
        ([3, 3, 3], 0),
    ];
    fn isolated(p: Pos) -> Cell {
        ORIGINAL
            .into_iter()
            .find_map(|(pos, l)| (pos == p).then_some(Cell::Water(l)))
            .unwrap_or(Cell::Air)
    }
    #[test]
    fn actual_stream_levels_join_and_drop() {
        let waterfall = mesh([3, 1, 1], isolated);
        assert!(waterfall.iter().all(|f| f.normal != UP));
        assert_eq!(waterfall.iter().filter(|f| f.sprite == FLOW).count(), 4);
        assert!(
            waterfall
                .iter()
                .filter(|f| f.sprite == FLOW)
                .all(|f| f.xyz[0][1] == 1.)
        );
        let source = mesh([3, 3, 3], isolated);
        let top = source.iter().find(|f| f.normal == UP).unwrap();
        assert_eq!(top.sprite, FLOW);
        assert!((top.xyz[0][1] - top.xyz[1][1]).abs() > 0.001);
        let attached = mesh([3, 3, 2], isolated);
        assert!(
            attached
                .iter()
                .all(|f| f.normal != SIDES[0] && f.normal != SIDES[2])
        );
    }
    #[test]
    fn exact_diagonal_uvs_need_model_vertices_not_quad_rectangle() {
        let diagonal = |p: Pos| match p {
            [0, 0, 0] => Cell::Water(0),
            [0, 0, -1] | [1, 0, 0] => Cell::Water(2),
            _ => Cell::Air,
        };
        let top = mesh([0; 3], diagonal)[0];
        let xs = top.uv.map(|p| p[0]);
        let ys = top.uv.map(|p| p[1]);
        let distinct = |a: [f32; 4]| {
            a.into_iter()
                .map(|v| (v * 1000.).round() as i32)
                .collect::<std::collections::BTreeSet<_>>()
                .len()
        };
        assert_eq!((distinct(xs), distinct(ys)), (3, 3));
    }
    #[test]
    fn full_neighbours_mask_faces_and_section_moves_without_resampling() {
        let p = [3, 1, 1];
        let attached = |at| {
            if at == [3, 1, 0] || at == [3, 0, 1] {
                Cell::Full
            } else {
                isolated(at)
            }
        };
        let f = mesh(p, attached);
        assert!(f.iter().all(|f| f.normal != SIDES[0] && f.normal != DOWN));
        let a = mesh(p, isolated)[0];
        let b = translated(a, p, [1., 0.5, -0.5]);
        assert_eq!(a.uv, b.uv);
        assert_eq!(a.normal, b.normal);
        assert_eq!(
            b.xyz[0],
            [a.xyz[0][0] + 4., a.xyz[0][1] + 1.5, a.xyz[0][2] + 0.5]
        );
    }
}
