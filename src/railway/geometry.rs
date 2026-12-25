//! Create 6.0.10 (MIT): TrackShape, TrackBlock.getStateForPlacement/getCurveStart/
//! overlay/getConnected, ITrackBlock.getNearestTrackAxis, TrackPlacement.tryConnect,
//! BezierConnection.Runtime, TrackNodeLocation, TrackPropagator.isValidGraphNodeLocation.
use super::*;
const X: IVec3 = IVec3::X;
const Z: IVec3 = IVec3::Z;
const PD: IVec3 = IVec3::new(1, 0, 1);
const ND: IVec3 = IVec3::new(-1, 0, 1);
const AAN: IVec3 = IVec3::new(0, 1, -1);
const AAS: IVec3 = IVec3::new(0, 1, 1);
const AAE: IVec3 = IVec3::new(1, 1, 0);
const AAW: IVec3 = IVec3::new(-1, 1, 0);
pub(super) fn axes(s: &str) -> &'static [IVec3] {
    match s {
        "zo" | "ts" | "tn" => &[Z],
        "xo" | "tw" | "te" => &[X],
        "pd" => &[PD],
        "nd" => &[ND],
        "an" => &[AAN],
        "as" => &[AAS],
        "ae" => &[AAE],
        "aw" => &[AAW],
        "cr_o" => &[Z, X],
        "cr_d" => &[PD, ND],
        "cr_pdx" => &[X, PD],
        "cr_pdz" => &[Z, PD],
        "cr_ndx" => &[X, ND],
        "cr_ndz" => &[Z, ND],
        _ => &[],
    }
}
pub(super) fn shape_for(look: DVec3, mut support: impl FnMut(IVec3) -> bool) -> &'static str {
    let a = DVec3::new(look.x, 0., look.z).normalize_or_zero();
    let (mut best, mut diff) = ("zo", f64::MAX);
    for s in ["zo", "xo", "pd", "nd", "an", "as", "ae", "aw"] {
        let d = axes(s)[0].as_dvec3();
        let v = d
            .distance_squared(a)
            .min((-d.normalize()).distance_squared(a));
        if v <= diff {
            diff = v;
            best = s;
        }
    }
    if best == "xo" || best == "zo" {
        let a = axes(best)[0];
        for d in [-a, a] {
            if support(d) {
                return match (d.x, d.z) {
                    (-1, 0) => "aw",
                    (1, 0) => "ae",
                    (0, -1) => "an",
                    _ => "as",
                };
            }
        }
    }
    best
}
pub(super) fn overlay<'a>(old: &'a str, shape: &str) -> &'a str {
    for (a, b) in [(old, shape), (shape, old)] {
        match (a, b) {
            ("xo", "zo") => return "cr_o",
            ("pd", "nd") => return "cr_d",
            ("xo", "pd") => return "cr_pdx",
            ("zo", "pd") => return "cr_pdz",
            ("xo", "nd") => return "cr_ndx",
            ("zo", "nd") => return "cr_ndz",
            _ => {}
        }
    }
    old
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct End {
    pub pos: IVec3,
    pub axis: IVec3,
    pub normal: DVec3,
    pub point: DVec3,
}
impl End {
    pub fn from(p: IVec3, shape: &str, look: DVec3) -> Option<Self> {
        let mut a = IVec3::ZERO;
        let mut diff = f64::MAX;
        for &axis in axes(shape) {
            for sign in [1., -1.] {
                let delta = axis.as_dvec3().normalize().distance(look * sign);
                if delta <= diff {
                    a = axis;
                    diff = delta;
                }
            }
        }
        if a == IVec3::ZERO {
            return None;
        }
        let n = DVec3::new(-(a.x * a.y) as f64, 1., -(a.z * a.y) as f64).normalize();
        if look.dot(DVec3::new(a.x as f64, 0., a.z as f64)) < 0. {
            a = -a;
        }
        Some(Self::new(p, a, n))
    }
    fn new(pos: IVec3, axis: IVec3, normal: DVec3) -> Self {
        let point = pos.as_dvec3()
            + DVec3::new(0.5, if axis.y == 0 { 0. } else { 0.5 }, 0.5)
            + axis.as_dvec3() * 0.5;
        Self {
            pos,
            axis,
            normal,
            point,
        }
    }
    fn flip(&mut self) {
        self.axis = -self.axis;
        self.point += self.axis.as_dvec3();
    }
    fn offset(mut self, n: i32) -> Self {
        self.pos += self.axis * n;
        self.point += self.axis.as_dvec3() * n as f64;
        self
    }
}
fn intersect(p: DVec3, q: DVec3, a: DVec3, b: DVec3, plane: usize) -> Option<(f64, f64)> {
    let (i, j) = match plane {
        0 => (1, 2),
        1 => (0, 2),
        _ => (0, 1),
    };
    let det = a[i] * b[j] - a[j] * b[i];
    if det.abs() < 1e-5 {
        return None;
    }
    let d = q - p;
    Some((
        (d[i] * b[j] - d[j] * b[i]) / det,
        (d[i] * a[j] - d[j] * a[i]) / det,
    ))
}
#[derive(Clone, Debug)]
pub(super) struct Plan {
    pub ends: [End; 2],
    pub extent: [i32; 2],
    pub curved: bool,
}
impl Plan {
    pub fn solve(mut a: End, mut b: End, maximise: bool) -> Result<Self, &'static str> {
        if a.pos == b.pos {
            return Err("second_point");
        }
        if a.pos.as_dvec3().distance_squared(b.pos.as_dvec3()) > f64::from(cfg::MAX_TRACK_PLACEMENT_LENGTH.get()).powi(2) {
            return Err("too_far");
        }
        if a.axis.as_dvec3().dot(b.point - a.point) < 0. {
            a.flip();
        }
        let da = a.axis.as_dvec3();
        let l1 = da.length();
        let na = da / l1;
        let mut nb = b.axis.as_dvec3().normalize();
        let inter = intersect(a.point, b.point, na, nb, 1);
        if inter.map_or(na.dot(nb) > 0., |(t, u)| t < 0. || u < 0.) {
            b.flip();
            nb = -nb;
        }
        let angle = nb.z.atan2(nb.x) - na.z.atan2(na.x);
        let h = b.point.y - a.point.y;
        let height = h.abs();
        let (mut e1, mut e2, mut dist) = (0, 0, 0.);
        let mut straight = false;
        if inter.is_none() {
            if let Some((u, v)) = intersect(a.point, b.point, na, nb.cross(DVec3::Y), 1) {
                let (horiz, offset) = (u.abs(), v.abs());
                straight = offset < 1e-5;
                if !straight && u < 0. {
                    return Err("perpendicular");
                }
                if straight {
                    dist = a.pos.as_dvec3().distance(b.pos.as_dvec3());
                    e1 = ((dist + 1.) / l1).round() as i32;
                } else {
                    if height >= 1e-5 || na.y != 0. {
                        return Err("ascending_s_curve");
                    }
                    let target = if offset <= 1. { 3. } else { offset * 2. };
                    if horiz < target {
                        return Err("too_sharp");
                    }
                    if !maximise {
                        let n = ((horiz - target) / l1) as i32;
                        e1 = n / 2 + n % 2;
                        e2 = n / 2;
                    }
                }
            }
        }
        if a.normal != b.normal {
            if !straight {
                return Err("slope_turn");
            }
            if a.normal.dot(b.normal).abs() < 1e-5 {
                return Err("opposing_slopes");
            }
            if (a.axis.y < 0 || b.axis.y > 0) && h > 0. {
                return Err("leave_slope_ascending");
            }
            if (a.axis.y > 0 || b.axis.y < 0) && h < 0. {
                return Err("leave_slope_descending");
            }
            straight = false;
            e1 = 0;
            e2 = 0;
            let (t, u) = intersect(
                a.point,
                b.point,
                na,
                nb,
                if na.x.abs() < 1e-5 { 0 } else { 2 },
            )
            .ok_or("too_sharp")?;
            let (d1, d2) = ((t / l1).abs(), (u / b.axis.as_dvec3().length()).abs());
            if d1 > d2 {
                e1 = (d1 - d2).round() as i32;
            } else {
                e2 = (d2 - d1).round() as i32;
            }
            let size = d1.min(d2);
            if t < 0. || u < 0. || size < 2. {
                return Err("too_sharp");
            }
            if !maximise {
                e1 = (e1 as f64 + size - 2.) as i32;
                e2 = (e2 as f64 + size - 2.) as i32;
            }
        }
        if straight && height >= 1e-5 && (a.axis.y == 0 || (height + 1. - dist / l1).abs() >= 1e-5)
        {
            if a.axis.y != 0 && a.axis.y == -b.axis.y {
                return Err("ascending_s_curve");
            }
            let length = e1;
            e1 = 0;
            let need = (if height < 4. {
                height * 4.
            } else {
                height * 3.
            })
            .max(6.)
                / l1;
            if (length as f64) < need {
                return Err("too_steep");
            }
            if !maximise {
                let n = (length as f64 - need) as i32;
                e1 = n / 2 + n % 2;
                e2 = n / 2;
            }
            straight = false;
        }
        if inter.is_some() {
            let deg = angle.to_degrees().abs();
            if !(60.0..=300.0).contains(&deg) {
                return Err("turn_90");
            }
            let (t, u) = intersect(a.point, b.point, na, nb, 1).ok_or("too_sharp")?;
            let (d1, d2) = (t.abs(), u.abs());
            let l2 = b.axis.as_dvec3().length();
            let (mut x1, mut x2) = ((d1 - d2).max(0.) / l1, (d2 - d1).max(0.) / l2);
            let size = d1.min(d2) - 0.1;
            let ninety = (deg + 0.25) % 90. < 1.;
            let radius = if ninety { 7. } else { 3.25 };
            let need = radius
                + if ninety {
                    (height - 3.).max(0.) * 2.
                } else {
                    (height - 1.5).max(0.) * 1.5
                };
            if t < 0. || u < 0. || size < radius {
                return Err("too_sharp");
            }
            if size < need {
                return Err("too_steep");
            }
            if !maximise {
                x1 += (size - need) / l1;
                x2 += (size - need) / l2;
            }
            e1 = x1.floor() as i32;
            e2 = x2.floor() as i32;
        }
        Ok(Self {
            ends: [a, b],
            extent: [e1, e2],
            curved: !straight,
        })
    }
    pub fn curve(&self) -> Option<Curve> {
        self.curved.then(|| {
            Curve::new(
                self.ends[0].offset(self.extent[0]),
                self.ends[1].offset(self.extent[1]),
            )
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Curve {
    pub girder: bool,
    pub a: End,
    pub b: End,
    pub h: f64,
}
impl Curve {
    // BezierConnection.getGirderItemCost: one beam on each side per paid track.
    pub fn beam_count(self) -> u32 { 2 * (self.count() as u32).div_ceil(2) }

    pub fn new(a: End, b: End) -> Self {
        let da = a.axis.as_dvec3().normalize();
        let db = b.axis.as_dvec3().normalize();
        let cross1 = da.cross(DVec3::Y);
        let cross2 = db.cross(DVec3::Y);
        let mut angle = ((-db.z).atan2(-db.x) - da.z.atan2(da.x)).rem_euclid(std::f64::consts::TAU);
        angle = angle.min(std::f64::consts::TAU - angle);
        let mut h = b.point.distance(a.point) / 3.;
        if angle < 1e-5 {
            if let Some((t, u)) = intersect(a.point, b.point, da, cross2, 1) {
                let min = t.abs().min(u.abs());
                let max = t.abs().max(u.abs());
                if min > 1.2 && max / min > 1. && max / min < 3. {
                    h = max - min;
                }
            }
        } else if let Some((_, t)) = intersect(a.point, b.point, cross1, cross2, 1) {
            h = t.abs() * 4. / 3. * (angle / 4.).tan();
            if h < 1e-5 {
                h = 1.;
            }
        }
        Self { a, b, h, girder: false }
    }
    pub fn sample(self, t: f64) -> (DVec3, DVec3) {
        let p = self.a.point;
        let q = self.b.point;
        let v = p + self.a.axis.as_dvec3().normalize() * self.h;
        let w = q + self.b.axis.as_dvec3().normalize() * self.h;
        let u = 1. - t;
        (
            p * (u * u * u) + v * (3. * u * u * t) + w * (3. * u * t * t) + q * t * t * t,
            ((v - p) * (u * u) + (w - v) * (2. * u * t) + (q - w) * t * t).normalize_or_zero(),
        )
    }
    pub fn length(self) -> f64 {
        let mut p = self.a.point;
        let mut len = 0.;
        for i in 1..=16 {
            let q = self.sample(i as f64 / 16.).0;
            len += q.distance(p);
            p = q;
        }
        len
    }
    pub fn count(self) -> usize {
        (self.length() * 2.) as usize
    }
    pub fn segment_ts(self) -> Vec<f64> {
        let length = self.length();
        let n = (length * 2.) as usize;
        let mut p = self.a.point;
        let mut dist = 0f32;
        let mut out = vec![0.];
        for i in 1..=n {
            let t = i as f32 / n as f32;
            let q = self.sample(t as f64).0;
            dist = (dist as f64 + q.distance(p) / length) as f32;
            p = q;
            out.push(if i == n {
                1.
            } else {
                (i as f32 * (t / dist) / n as f32) as f64
            });
        }
        out
    }
}

/// DiscoveredLocation connections on a straight, incline or crossing. Coordinates are
/// in half-block units (without the optional smoothed y-offset). Junction axes meet
/// at a separate centre; a mere diagonal neighbour is NOT a connection.
pub(super) fn local_edges(p: IVec3, shape: &str) -> Vec<[IVec3; 2]> {
    let ax = axes(shape);
    let mut edges = vec![];
    for a in ax {
        let c = p * 2 + IVec3::new(1, if a.y == 0 { 0 } else { 1 }, 1);
        if ax.len() > 1 {
            edges.extend([[c, c - *a], [c, c + *a]]);
        } else {
            edges.push([c - *a, c + *a]);
        }
    }
    edges
}

#[cfg(test)]
mod tests {
    use super::*;
    fn e(p: IVec3, s: &str, look: DVec3) -> End {
        End::from(p, s, look).unwrap()
    }
    #[test]
    fn straight_cost_extent_and_limits() {
        let a = e(IVec3::ZERO, "zo", DVec3::Z);
        let b = e(IVec3::Z * 12, "zo", DVec3::Z);
        let p = Plan::solve(a, b, false).unwrap();
        assert_eq!(p.extent, [13, 0]);
        assert!(!p.curved);
        assert_eq!(p.ends[1].axis, IVec3::NEG_Z);
        assert_eq!(Plan::solve(a, a, false).unwrap_err(), "second_point");
        assert_eq!(
            Plan::solve(a, e(IVec3::Z * 33, "zo", DVec3::Z), false).unwrap_err(),
            "too_far"
        );
        let d = e(IVec3::ZERO, "pd", PD.as_dvec3());
        let f = e(PD * 6, "pd", -PD.as_dvec3());
        assert_eq!(Plan::solve(d, f, false).unwrap().extent, [7, 0]);
    }
    #[test]
    fn radius_elevation_and_s_bend_constraints() {
        let a = e(IVec3::ZERO, "xo", DVec3::X);
        assert_eq!(
            Plan::solve(a, e(IVec3::new(4, 0, 4), "zo", -DVec3::Z), false).unwrap_err(),
            "too_sharp"
        );
        let p = Plan::solve(a, e(IVec3::new(10, 0, 10), "zo", -DVec3::Z), false).unwrap();
        assert!(p.curved);
        let b = Plan::solve(a, e(IVec3::new(14, 0, 2), "xo", DVec3::X), false).unwrap();
        assert!(b.curved && b.extent[0] > 0);
        let m = Plan::solve(a, e(IVec3::new(14, 0, 2), "xo", DVec3::X), true).unwrap();
        assert_eq!(m.extent, [0, 0]);
        assert_eq!(
            Plan::solve(a, e(IVec3::new(4, 6, 0), "xo", DVec3::X), false).unwrap_err(),
            "too_steep"
        );
    }
    #[test]
    fn bezier_position_tangent_segments_and_length() {
        let c = Plan::solve(
            e(IVec3::ZERO, "xo", DVec3::X),
            e(IVec3::new(10, 0, 10), "zo", -DVec3::Z),
            false,
        )
        .unwrap()
        .curve()
        .unwrap();
        let mut supported = c;
        supported.girder = true;
        let mut saved = mod_api::Compound::new();
        saved.insert(super::super::DATA.into(),super::super::pack(&[(supported,true),(supported,false),(c,true)]));
        let restored = super::super::read(&saved);
        assert_eq!(restored.len(),3);
        assert!(restored[0].0.girder && restored[1].0.girder && !restored[2].0.girder);
        assert_eq!(restored[0].0.beam_count(),2*(0..c.count()).step_by(2).count() as u32);
        assert!(c.h > 0. && c.length() >= c.a.point.distance(c.b.point));
        assert_eq!(c.sample(0.).0, c.a.point);
        assert_eq!(c.sample(1.).0, c.b.point);
        assert!((c.sample(0.).1 - c.a.axis.as_dvec3().normalize()).length() < 1e-6);
        assert!((c.sample(1.).1 + c.b.axis.as_dvec3().normalize()).length() < 1e-6);
        let ts = c.segment_ts();
        assert_eq!(ts.len(), c.count() + 1);
        assert_eq!((ts[0], ts[ts.len() - 1]), (0., 1.));
        assert!(ts.windows(2).all(|x| x[0] < x[1]));
    }
    #[test]
    fn half_block_graph_and_overlay() {
        let l = local_edges(IVec3::ZERO, "xo");
        let r = local_edges(IVec3::X, "xo");
        assert_eq!(l[0][1], r[0][0]);
        let s = local_edges(IVec3::X, "ae");
        assert_eq!(l[0][1], s[0][0]);
        for (a, b, s) in [
            ("xo", "zo", "cr_o"),
            ("pd", "nd", "cr_d"),
            ("xo", "pd", "cr_pdx"),
            ("zo", "pd", "cr_pdz"),
            ("xo", "nd", "cr_ndx"),
            ("zo", "nd", "cr_ndz"),
        ] {
            assert_eq!(overlay(a, b), s);
            assert_eq!(overlay(b, a), s);
            let es = local_edges(IVec3::ZERO, s);
            assert_eq!(es.len(), 4);
            assert!(es.iter().all(|v| v[0] == IVec3::new(1, 0, 1)));
        }
        assert_eq!(overlay("ae", "zo"), "ae");
    }
}
