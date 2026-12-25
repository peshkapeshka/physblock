//! Create 6.0.10 (MIT): Train.collideWithOtherTrains, Train.findCollidingTrain,
//! Train.crash. The collision surface is the actual travelling points and
//! coupled spans, not a bounding box around the rendered carriage blocks.
use super::*;

const CLEARANCE: f64 = 0.125;
const HEIGHT: f64 = 3.;
#[derive(Clone, Copy, Debug)]
struct Span {
    graph: u128,
    points: [DVec3; 2],
}
fn xz(v: DVec3) -> DVec3 {
    v.with_y(0.)
}
fn cross(a: DVec3, b: DVec3) -> f64 {
    a.x * b.z - a.z * b.x
}
fn contact(a: [DVec3; 2], b: [DVec3; 2]) -> Option<DVec3> {
    let u = a[1] - a[0];
    let v = b[1] - b[0];
    let diff = b[0] - a[0];
    let k = cross(u, v);
    if k.abs() > 1e-7 {
        let s = cross(diff, v) / k;
        let t = cross(diff, u) / k;
        if (0. ..=1.).contains(&s) && (0. ..=1.).contains(&t) {
            let a = a[0] + u * s;
            let b = b[0] + v * t;
            if (a.y - b.y).abs() <= HEIGHT {
                return Some((a + b) * 0.5);
            }
        }
    }
    // Parallel segments (in particular two trains on the same track), or a
    // hit just within the 1/8-block clearance at a terminal wheel.
    let near = |v: DVec3, segment: [DVec3; 2]| {
        let d = xz(segment[1] - segment[0]);
        let t = if d.length_squared() > 1e-12 {
            xz(v - segment[0]).dot(d) / d.length_squared()
        } else {
            0.
        };
        let x = segment[0].lerp(segment[1], t.clamp(0., 1.));
        (xz(x - v).length_squared() <= CLEARANCE * CLEARANCE && (x.y - v.y).abs() <= HEIGHT)
            .then_some((x + v) * 0.5)
    };
    a.into_iter()
        .find_map(|p| near(p, b))
        .or_else(|| b.into_iter().find_map(|p| near(p, a)))
}
fn segments(t: &Train) -> Vec<Span> {
    let mut out = vec![];
    let mut tail: Option<&Axle> = None;
    for car in &t.cars {
        let (Some(a), Some(b)) = (car.axles.first(), car.axles.last()) else {
            continue;
        };
        // Вагон, стоящий в портале, между измерениями никого не задевает.
        if a.pos.graph != b.pos.graph || network::home_at(a.contact) != network::home_at(b.contact) {
            tail = None;
            continue;
        }
        if let Some(last) = tail
            && last.pos.graph == a.pos.graph
            && network::home_at(last.contact) == network::home_at(a.contact)
        {
            out.push(Span {
                graph: a.pos.graph,
                points: [last.contact, a.contact],
            });
        }
        out.push(Span {
            graph: a.pos.graph,
            points: [a.contact, b.contact],
        });
        tail = Some(b);
    }
    out
}
fn colliding(a: &Train, b: &Train) -> Option<DVec3> {
    let other = segments(b);
    for s in segments(a) {
        for t in &other {
            // A derailed consist physically occupies its last pose, even if
            // its former graph was subsequently split or rebuilt.
            if !a.derailed && !b.derailed && s.graph != t.graph {
                continue;
            }
            if let Some(p) = contact(s.points, t.points) {
                return Some(p);
            }
        }
    }
    None
}
/// `Train.findCollidingTrain`: отрезок между соседними осями и чужой поезд.
pub(super) fn segment_hits(ends: [DVec3; 2], graph: u128, b: &Train) -> bool {
    segments(b).iter().any(|t| (b.derailed || t.graph == graph) && contact(ends, t.points).is_some())
}
pub(super) fn blocked(candidate: &Train, other: &Train) -> bool {
    candidate.id != other.id && colliding(candidate, other).is_some()
}
static EFFECTS: LazyLock<Mutex<HashMap<String, Vec<(DVec3, f32)>>>> =
    LazyLock::new(Default::default);
pub(super) fn countering(target: f64, speed: f64) -> bool {
    // Rust signum(0) is +1 (or -1). Java Math.signum returns zero.
    let sign = |n: f64| if n == 0. { 0. } else { n.signum() };
    (sign(target) - sign(speed)).abs() > 1.5
}
pub(super) fn resolve(
    h: &mut dyn ServerHost,
    l: LevelRef,
    dim: &str,
    moved: &[(u128, f64)],
    reversing: &HashMap<u128, Driver>,
) {
    // No collision work on stopped lines. Pair each subsequently derailed
    // train only once during this tick.
    if moved.is_empty() {
        return;
    }
    let (drivers, bursts, awards) = {
        let mut all = db();
        // Поезда второго измерения на общих путях.
        let far = transfer::mirrored(&all, dim);
        let other_dim = super::super::portal::linked(dim);
        let mut drivers = vec![];
        let mut bursts = vec![];
        let mut awards = vec![];
        for &(id, before_speed) in moved {
            let Some(level) = all.get(dim) else { continue };
            let Some(a) = level.trains.get(&id).filter(|t| !t.derailed) else {
                continue;
            };
            let hit = level
                .trains
                .values()
                .filter(|b| b.id != id && !journal::frozen(dim, b.id))
                .chain(far.iter().map(|x| &x.1))
                .find_map(|b| {
                    colliding(a, b).map(|p| {
                        (
                            b.id,
                            p,
                            a.speed.abs().max(before_speed.abs()) + b.speed.abs(),
                        )
                    })
                });
            let Some((other, p, speed)) = hit else {
                continue;
            };
            for id in [id, other] {
                let Some(level) = all.values_mut().find(|l| l.trains.contains_key(&id)) else { continue };
                level.saved_dirty = true;
                if let Some(t) = level.trains.get_mut(&id) {
                    let d = t.driver.take();
                    if !t.derailed {
                        status::crash(t, dim);
                        awards.push((id, d, reversing.get(&id).copied()));
                    }
                    drivers.extend(d);
                    t.derailed = true;
                    t.crashed = true;
                    t.speed = 0.;
                    t.station = None;
                    t.destination = None;
                    t.route.clear();
                }
            }
            if speed > 0.2 {
                let (place, p) = match other_dim.filter(|_| !network::home_at(p)) {
                    Some(o) => (o, network::convert(p, dim, o)),
                    None => (dim, p),
                };
                bursts.push((place.to_owned(), (p, (3. * speed).min(5.) as f32)));
            }
        }
        (drivers, bursts, awards)
    };
    for (id, driver, reverse) in awards {
        for p in riders::seated_players(h, l, dim, id) {
            if driver.is_none_or(|d| !controls::peer(d, p)) {
                crate::advancements::award(h, p, crate::advancements::Builtin::TrainCrash);
            }
        }
        if let Some(d) = reverse
            && let Some(p) = h
                .player(d.player)
                .filter(|p| controls::peer(d, *p) && p.entity().level(h) == Some(l))
        {
            crate::advancements::award(h, p, crate::advancements::Builtin::TrainCrashBackwards);
        }
    }
    for d in drivers {
        controls::notify_stop(h, d);
    }
    for (place, burst) in bursts {
        EFFECTS.lock().unwrap().entry(place).or_default().push(burst);
    }
}
pub(crate) fn explode(h: &mut dyn ServerHost, l: LevelRef, dim: &str) {
    let effects = EFFECTS.lock().unwrap().remove(dim);
    for (p, r) in effects.into_iter().flatten() {
        // Needs an actual non-destructive engine explosion, including
        // vanilla entity damage and knockback. Called outside the state lock.
        let _ = l.explode(
            h,
            None,
            p.to_array(),
            r,
            false,
            mod_api::ExplosionInteraction::None,
            mod_api::ExplosionSettings::default(),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn p(x: f64, y: f64, z: f64) -> DVec3 {
        DVec3::new(x, y, z)
    }
    #[test]
    fn reversing_into_a_crash_is_not_braking_against_current_motion() {
        assert!(countering(-0.35, 0.3));
        assert!(countering(0.35, -0.3));
        assert!(!countering(-0.35, -0.3));
        assert!(!countering(-0.35, 0.));
        assert!(!countering(0., -0.3));
    }
    #[test]
    fn adjacent_parallel_and_grade_separated_lines_do_not_crash() {
        let a = [p(0., 0., 0.), p(2., 0., 0.)];
        assert!(contact(a, [p(1., 0., -1.), p(1., 0., 1.)]).is_some());
        assert!(contact(a, [p(1., 4., -1.), p(1., 4., 1.)]).is_none());
        assert!(contact(a, [p(1., 0., 1.), p(3., 0., 1.)]).is_none());
        assert!(contact(a, [p(2.126, 0., 0.), p(3., 0., 0.)]).is_none());
        assert!(contact(a, [p(2.124, 0., 0.), p(3., 0., 0.)]).is_some());
        assert!(contact(a, [p(1., 0., 0.), p(3., 0., 0.)]).is_some());
    }
    #[test]
    fn clearance_behind_a_coupling_matches_actual_route_not_parallel_graphs() {
        let (_, mut a) = super::super::tests::fixtures();
        let mut second = a.cars[0].clone();
        for x in &mut second.axles {
            x.contact.x -= 5.;
        }
        a.cars.push(second);
        let mut b = a.clone();
        b.id += 1;
        b.cars.truncate(1);
        for (i, x) in b.cars[0].axles.iter_mut().enumerate() {
            x.contact = p(5., 0., 0.5 + i as f64);
        }
        assert!(blocked(&a, &b));
        for x in &mut b.cars[0].axles {
            x.pos.graph += 1;
        }
        assert!(!blocked(&a, &b));
        b.derailed = true;
        assert!(blocked(&a, &b));
    }
}
