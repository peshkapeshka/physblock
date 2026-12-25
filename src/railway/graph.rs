//! ITrackBlock.walkConnectedTracks, TrackBlock.getConnected, TrackNodeLocation.allAdjacent
//! (Create 6.0.10, MIT). Loaded-world topology; no synthetic global network or train IDs.
use super::*;
#[derive(Clone, Copy)]
pub(super) struct Hop {
    pub end: IVec3,
    pub length: f64,
    pub via_curve: bool,
}
pub(super) fn key(p: DVec3) -> IVec3 {
    IVec3::new(
        (p.x * 2.).round() as i32,
        p.y.floor() as i32 * 2,
        (p.z * 2.).round() as i32,
    )
}
fn adjacent(k: IVec3) -> Vec<IVec3> {
    let p = k.as_dvec3() / 2.;
    let mut a = vec![];
    for x in [-0.125, 0.125] {
        for y in [-0.125, 0.125] {
            for z in [-0.125, 0.125] {
                let q = (p + DVec3::new(x, y, z)).floor().as_ivec3();
                if !a.contains(&q) {
                    a.push(q);
                }
            }
        }
    }
    a
}
pub(super) fn walk(
    from: IVec3,
    mut at: impl FnMut(IVec3) -> Option<(String, Vec<Curve>)>,
) -> Vec<Hop> {
    let mut v = vec![];
    for p in adjacent(from) {
        let Some((shape, curves)) = at(p) else {
            continue;
        };
        for [a, b] in local_edges(p, &shape) {
            if a == from || b == from {
                v.push(Hop {
                    end: if a == from { b } else { a },
                    length: (a - b).as_dvec3().length() / 2.,
                    via_curve: false,
                });
            }
        }
        for c in curves {
            let (a, b) = (key(c.a.point), key(c.b.point));
            if a == from && c.a.pos == p || b == from && c.b.pos == p {
                v.push(Hop {
                    end: if a == from { b } else { a },
                    length: c.length(),
                    via_curve: true,
                });
            }
        }
    }
    v
}
pub(super) fn curve_exists(h: &dyn Host, l: LevelRef, c: Curve) -> bool {
    walk(key(c.a.point), |q| {
        let state = state_at(h, l, q);
        if block_of(&state) != ID {
            return None;
        }
        let connections = if prop(&state, "turn") == Some("true") {
            saved(h, l, q).into_iter().map(|x| x.0).collect()
        } else {
            vec![]
        };
        Some((shape(&state).to_string(), connections))
    })
    .into_iter()
    .any(|n| n.via_curve && n.length > 0. && n.end == key(c.b.point))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn junction_is_a_central_node_not_an_adjacent_block_guess() {
        let h = walk(IVec3::new(1, 0, 1), |p| {
            (p == IVec3::ZERO).then(|| ("cr_o".into(), vec![]))
        });
        assert_eq!(h.len(), 4);
        assert!(h.iter().all(|hop| hop.length == 0.5 && !hop.via_curve));
        let h = walk(IVec3::new(2, 0, 1), |p| match p {
            IVec3::ZERO => Some(("cr_o".into(), vec![])),
            IVec3::X => Some(("xo".into(), vec![])),
            _ => None,
        });
        assert_eq!(h.len(), 2);
        assert!(h.iter().any(|v| v.end == IVec3::new(4, 0, 1)));
    }
}
