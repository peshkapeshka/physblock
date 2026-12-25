//! Поезд сам держит загруженными чанки, где стоит, и рельсы впереди по ходу. В Create этого нет:
//! там поезд едет и без чанков. Так попросил пользователь (24 декабря).
//!
//! Билеты сохраняются с миром: поезд, оставленный далеко от игроков, едет и после перезапуска.
use super::*;

static CONTROLLER: OnceLock<mod_api::TicketController> = OnceLock::new();
/// Билеты поезда: измерение и чанк.
type Held = HashSet<(String, [i32; 2])>;
static HELD: Mutex<BTreeMap<u128, Held>> = Mutex::new(BTreeMap::new());
/// Поезда, которые уже встречались в этом мире.
static SEEN: Mutex<std::collections::BTreeSet<u128>> = Mutex::new(std::collections::BTreeSet::new());

const EVERY: u64 = 5;
/// Запас вокруг колёс: кузов длиннее базы.
const AROUND: f64 = 8.;
/// На сколько блоков вперёд держать путь: стоя, на ходу (тиков пути) и самое большее.
const NEAR: f64 = 32.;
const TICKS: f64 = 60.;
const FAR: f64 = 128.;
const STEP: f64 = 8.;

pub(super) fn register(r: &mut dyn Registrar) {
    let _ = CONTROLLER.set(r.register_ticket_controller("trains", true));
}

fn held() -> std::sync::MutexGuard<'static, BTreeMap<u128, Held>> {
    HELD.lock().unwrap_or_else(|e| e.into_inner())
}

fn seen() -> std::sync::MutexGuard<'static, std::collections::BTreeSet<u128>> {
    SEEN.lock().unwrap_or_else(|e| e.into_inner())
}

/// Мир загрузил сохранённые билеты: запомнить, чтобы лишние снять первым же обходом.
pub(crate) fn validate(e: &mut mod_api::ValidateTicketsEvent<'_>) {
    if CONTROLLER.get() != Some(&e.controller) {
        return;
    }
    let mut all = held();
    for (id, set) in e.validation.entity_tickets() {
        let mine = all.entry(id).or_default();
        mine.extend(set.non_natural_spawning.into_iter().map(|c| (e.dimension.to_string(), c)));
    }
}

/// Мир закрыт. Сами билеты остаются в его файле.
pub(super) fn unload(dim: &str) {
    held().retain(|_, h| {
        h.retain(|(d, _)| d != dim);
        !h.is_empty()
    });
    seen().clear();
}

/// Чанк загружен только ради поезда: игроков рядом нет, и без поезда он был бы выгружен.
pub(crate) fn only_for_trains(h: &dyn ServerHost, l: LevelRef, dim: &str, at: IVec3) -> bool {
    let c = chunk(at);
    if !held().values().any(|set| set.contains(&(dim.to_string(), c))) {
        return false;
    }
    let reach = h.server_simulation_distance().unwrap_or(10);
    l.online_players(h).unwrap_or_default().into_iter().filter_map(|p| p.entity().position(h)).all(|p| {
        let o = chunk(DVec3::from_array(p).floor().as_ivec3());
        (o[0] - c[0]).abs().max((o[1] - c[1]).abs()) > reach
    })
}

struct Run {
    id: u128,
    wheels: Vec<DVec3>,
    /// Участки вагонов, на которых стоят их настоящие блоки: своё ли измерение и чанк.
    plots: std::collections::BTreeSet<(bool, [i32; 2])>,
    /// Голова по ходу, путь (со знаком) и разрешённый маршрут.
    ahead: Vec<(EdgePosition, f64, Vec<Nodes>)>,
}

/// Сколько пути держать впереди при такой скорости.
fn reach(speed: f64) -> f64 {
    (speed.abs() * TICKS).clamp(NEAR, FAR)
}

fn run(t: &Train) -> Run {
    let axles: Vec<_> = t.cars.iter().flat_map(|c| &c.axles).collect();
    let mut ahead = vec![];
    if !t.derailed && !t.crashed {
        let speed = t.speed_before_stall.unwrap_or(t.speed);
        let ways: &[f64] = if t.destination.is_some() {
            if t.backwards { &[-1.] } else { &[1.] }
        } else if speed.abs() >= STOP {
            if speed < 0. { &[-1.] } else { &[1.] }
        } else if t.driver.is_some() {
            &[1., -1.]
        } else {
            &[]
        };
        for &way in ways {
            let head = if way > 0. { axles.first() } else { axles.last() };
            let route = if t.destination.is_some() { t.route.clone() } else { vec![] };
            ahead.extend(head.map(|a| (a.pos, way * reach(speed), route)));
        }
    }
    let plots = t
        .cars
        .iter()
        .flat_map(|c| c.cells.iter().chain(&c.added).map(move |&p| (c.away.is_none(), chunk(c.plot + p))))
        .collect();
    Run { id: t.id, wheels: axles.iter().map(|a| a.contact).collect(), plots, ahead }
}

fn chunk(p: IVec3) -> [i32; 2] {
    [p.x.div_euclid(16), p.z.div_euclid(16)]
}

/// Точка вида `dim` — в своём измерении.
fn place(dim: &str, p: DVec3) -> Option<(String, [i32; 2])> {
    let (dim, p) = if network::home_at(p) {
        (dim, p)
    } else {
        let other = portal::linked(dim)?;
        (other, network::convert(p, dim, other))
    };
    p.is_finite().then(|| (dim.to_string(), chunk(p.floor().as_ivec3())))
}

/// Точки пути впереди головы.
fn path(g: &Network, at: EdgePosition, delta: f64, route: &[Nodes]) -> Vec<DVec3> {
    let walk = travel::walk_authorized(g, at, delta, route).or_else(|| travel::walk(g, at, delta, 0, &[]));
    let mut out = vec![];
    for (a, b) in walk.into_iter().flat_map(|w| w.spans) {
        let n = ((b.distance - a.distance).abs() / STEP).ceil().max(1.) as i32;
        for i in 0..=n {
            let distance = a.distance + (b.distance - a.distance) * f64::from(i) / f64::from(n);
            out.extend(travel::sample(g, EdgePosition { distance, ..a }).map(|s| s.0));
        }
    }
    out
}

fn wanted(dim: &str, r: &Run) -> Held {
    let mut out = Held::new();
    for &w in &r.wheels {
        for (x, z) in [(-1., -1.), (-1., 1.), (1., -1.), (1., 1.)] {
            out.extend(place(dim, w + DVec3::new(x * AROUND, 0., z * AROUND)));
        }
    }
    for &(home, c) in &r.plots {
        let at = if home { Some(dim) } else { portal::linked(dim) };
        out.extend(at.map(|d| (d.to_string(), c)));
    }
    for (at, delta, route) in &r.ahead {
        if let Some(g) = network::graph(dim, at.graph) {
            out.extend(path(&g, *at, *delta, route).into_iter().filter_map(|p| place(dim, p)));
        }
    }
    out
}

/// Билет на чанк; `false` — измерение ещё не открыто.
fn hold(h: &mut dyn ServerHost, id: u128, (dim, chunk): &(String, [i32; 2]), on: bool) -> bool {
    let Some(&ctl) = CONTROLLER.get() else { return false };
    let Some(c) = h.level(dim).and_then(|l| l.chunk_ref(h, *chunk)) else { return false };
    let _ = c.set_mod_forced(h, ctl, mod_api::TicketOwner::Entity(id), on, false);
    true
}

pub(super) fn tick(h: &mut dyn ServerHost, dim: &str, tick: u64) {
    if tick % EVERY != 0 {
        return;
    }
    let runs: Vec<Run>;
    {
        let all = db();
        let Some(level) = all.get(dim).filter(|l| l.loaded && !l.failed) else { return };
        runs = level.trains.values().map(run).collect();
    }
    let mut live = HashSet::new();
    for r in &runs {
        live.insert(r.id);
        let want = wanted(dim, r);
        let old = held().get(&r.id).cloned().unwrap_or_default();
        let mut now = old.clone();
        for c in want.difference(&old) {
            if hold(h, r.id, c, true) {
                now.insert(c.clone());
            }
        }
        for c in old.difference(&want) {
            if hold(h, r.id, c, false) {
                now.remove(c);
            }
        }
        if now != old {
            held().insert(r.id, now);
        }
    }
    seen().extend(&live);
    // Поезд разобран: билеты этого измерения больше не его. Переехавшего ведёт его новое измерение.
    let snapshot = held().clone();
    for (id, set) in snapshot {
        if live.contains(&id) || lives(id, &set) {
            continue;
        }
        for c in set.iter().filter(|(d, _)| d == dim) {
            if hold(h, id, c, false) {
                let mut all = held();
                if let Some(set) = all.get_mut(&id) {
                    set.remove(c);
                }
                all.retain(|_, set| !set.is_empty());
            }
        }
    }
}

/// Поезд есть в прочитанном измерении. Незнакомый после загрузки мира может стоять и в ещё не
/// прочитанном — по другую сторону портала.
fn lives(id: u128, set: &Held) -> bool {
    let known = seen().contains(&id);
    let all = db();
    all.values().any(|l| l.trains.contains_key(&id))
        || !known
            && set.iter().any(|(d, _)| {
                [Some(d.as_str()), portal::linked(d)].into_iter().flatten().any(|d| !all.get(d).is_some_and(|l| l.loaded))
            })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_faster_train_holds_more_rails_but_never_too_many() {
        assert_eq!(reach(0.), NEAR);
        assert_eq!(reach(-1.), 60.);
        assert_eq!(reach(9.), FAR);
    }

    #[test]
    fn a_wheel_near_a_border_holds_both_chunks() {
        let r = Run { id: 1, wheels: vec![DVec3::new(2., 64., 8.)], plots: Default::default(), ahead: vec![] };
        let got = wanted("minecraft:the_end", &r);
        let c = |x, z| ("minecraft:the_end".to_string(), [x, z]);
        assert!(got.contains(&c(0, 0)) && got.contains(&c(-1, 0)));
        assert!(got.len() <= 4);
    }
}
