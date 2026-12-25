//! Create 6.0.10 (MIT): TrackBlock.connectToPortal/updateShape/animateTick,
//! TrackBlockEntity.bind/invalidate, PortalTrackProvider, AllPortalTracks.fromPortal,
//! CubeParticle (фиолетовые кубики у портала).
//!
//! Horizon пишет блоки только в том измерении, которое сейчас тикает, и не отвечает на
//! `Portal.getPortalDestination`. Поэтому выход портала ищет пробник — предмет, который
//! движок сам проносит через портал, — а дальний путь ставится в тике того измерения.
use super::*;
use crate::kinetics::block_of;
use std::collections::VecDeque;
use std::sync::{LazyLock, Mutex};

const PORTAL: &str = "minecraft:nether_portal";
const OVERWORLD: &str = "minecraft:overworld";
const NETHER: &str = "minecraft:the_nether";
const LOCATION: &str = "BoundLocation";
const DIMENSION: &str = "BoundDimension";
/// Пробник не ушёл из своего измерения — выхода нет.
const STAY: u64 = 60;
/// Предел ожидания, пока движок строит дальний портал и грузит его чанки.
const TRAVEL: u64 = 1200;

/// Измерение по другую сторону портала Незера.
pub(crate) fn linked(dim: &str) -> Option<&'static str> {
    match dim {
        OVERWORLD => Some(NETHER),
        NETHER => Some(OVERWORLD),
        _ => None,
    }
}
/// `TrackShape.asPortal`.
fn as_portal(d: IVec3) -> &'static str {
    match d {
        IVec3::NEG_Z => "tn",
        IVec3::Z => "ts",
        IVec3::X => "te",
        _ => "tw",
    }
}
/// Куда смотрит портал от пути с этой формой.
pub(super) fn facing(shape: &str) -> Option<IVec3> {
    Some(match shape {
        "tn" => IVec3::NEG_Z,
        "ts" => IVec3::Z,
        "te" => IVec3::X,
        "tw" => IVec3::NEG_X,
        _ => return None,
    })
}
/// `Direction.getClockWise` (вид сверху).
fn clockwise(d: IVec3) -> IVec3 {
    IVec3::new(-d.z, 0, d.x)
}
/// Место дальнего пути и направление от него к порталу.
fn exit(portal: IVec3, inbound: IVec3, axis_x: bool) -> (IVec3, IVec3) {
    let along = (inbound.x != 0) == axis_x;
    let d = if along { clockwise(inbound) } else { inbound };
    (portal + d, -d)
}
/// Привязка из данных блок-сущности: только второе измерение той же пары.
pub(super) fn binding(dim: &str, c: &Compound) -> Option<IVec3> {
    let Tag::String(d) = c.get(&DIMENSION.into())? else {
        return None;
    };
    if linked(dim)? != d.to_string_lossy() {
        return None;
    }
    let Tag::IntArray(p) = c.get(&LOCATION.into())? else {
        return None;
    };
    Some(IVec3::from_array(p.as_slice().try_into().ok()?))
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Fail {
    Missing,
    Blocked(IVec3),
}
struct Probe {
    uuid: u128,
    since: u64,
    face: IVec3,
}
struct Job {
    dim: String,
    pos: IVec3,
    due: u64,
    todo: Option<VecDeque<IVec3>>,
    probe: Option<Probe>,
    /// Ответ дальнего измерения.
    answer: Option<Result<IVec3, Fail>>,
    pop: bool,
    fail: Option<Fail>,
}
struct Lost {
    dim: &'static str,
    pos: IVec3,
    /// Путь, который исчез.
    from: IVec3,
    asked: bool,
    tries: u32,
}
#[derive(Default)]
struct State {
    placed: Vec<(String, IVec3)>,
    jobs: Vec<Job>,
    lost: Vec<Lost>,
}
static STATE: LazyLock<Mutex<State>> = LazyLock::new(Default::default);
fn state() -> std::sync::MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}
/// `TrackBlock.onPlace`: проверка портала через тик.
pub(crate) fn placed(dim: &str, p: IVec3, new: &str) {
    if linked(dim).is_some() && matches!(shape(new), "xo" | "zo") {
        state().placed.push((dim.to_owned(), p));
    }
}
/// Путь у портала исчез: `TrackBlockEntity` сносит привязанный без дропа.
pub(super) fn lost(dim: &str, from: IVec3, bound: IVec3) {
    if let Some(dim) = linked(dim) {
        state().lost.push(Lost {
            dim,
            pos: bound,
            from,
            asked: false,
            tries: 0,
        });
    }
}
pub(crate) fn clear() {
    *state() = State::default();
}
fn bind(h: &mut dyn ServerHost, l: LevelRef, p: IVec3, dim: &str, to: IVec3) -> bool {
    let Some(be) = h.block_entity(l, p.to_array()) else {
        return false;
    };
    let c = Compound::from_iter([
        (LOCATION.into(), Tag::IntArray(to.to_array().to_vec())),
        (DIMENSION.into(), Tag::String(dim.into())),
    ]);
    if be.merge_data(h, c).is_err() {
        return false;
    }
    network::dirty(h.dimension(), p.to_array());
    true
}
fn supported(h: &dyn Host, l: LevelRef, p: IVec3) -> bool {
    block_of(&state_at(h, l, p)) == PORTAL
}
fn release_probe(h: &mut dyn ServerHost, uuid: u128) {
    if let Some(e) = h.entity_by_uuid(mod_api::EntityUuid(uuid)) {
        e.discard(h);
    }
}
fn launch(h: &mut dyn ServerHost, dim: &str, portal: IVec3, uuid: u128) -> bool {
    let item = Tag::compound([("id", Tag::String("minecraft:stone".into())), ("count", Tag::Int(1))]);
    let nbt = Compound::from_iter([
        ("Item".into(), item),
        ("UUID".into(), crate::stocklink::uuid_tag(uuid)),
        ("PickupDelay".into(), Tag::Short(32767)),
        ("Age".into(), Tag::Short(-32768)),
        ("NoGravity".into(), Tag::Byte(1)),
        ("Invulnerable".into(), Tag::Byte(1)),
    ]);
    let at = portal.as_dvec3() + DVec3::new(0.5, 0., 0.5);
    h.summon(dim, "minecraft:item", at.to_array(), nbt).is_some()
}
/// Дальняя сторона, в тике её измерения: выход, проверка места, путь и привязка.
fn far_side(h: &mut dyn ServerHost, l: LevelRef, dim: &str, at: IVec3, face: IVec3, home: IVec3) -> Result<IVec3, Fail> {
    let st = state_at(h, l, at);
    if block_of(&st) != PORTAL {
        return Err(Fail::Missing);
    }
    let (q, back) = exit(at, face, prop(&st, "axis") == Some("x"));
    let free = l
        .block_state(h, q.to_array())
        .and_then(|b| h.block_states().replaceable(b));
    if free != Some(true) {
        return Err(Fail::Blocked(q));
    }
    let s = fullstate(h, l, q, as_portal(back), false);
    let other = linked(dim).unwrap_or(OVERWORLD);
    if !prop_write(h, l, q, &s) || !bind(h, l, q, other, home) {
        return Err(Fail::Blocked(q));
    }
    Ok(q)
}
fn report(h: &mut dyn ServerHost, l: LevelRef, p: IVec3, f: Fail) {
    let at = p.as_dvec3();
    let near = h
        .players()
        .server_players()
        .into_iter()
        .filter(|x| x.entity().level(h) == Some(l))
        .filter_map(|x| Some((v3(x.entity().position(h)?).distance_squared(at), x)))
        .filter(|(d, _)| *d < 100.)
        .min_by(|a, b| a.0.total_cmp(&b.0));
    let Some((_, player)) = near else { return };
    let mut head = mod_api::Text::literal("<!> ")
        .append(mod_api::Text::translate("create.portal_track.failed", vec![]));
    head.style.color = Some("gold".into());
    let _ = player.tell(h, head);
    let mut why = match f {
        Fail::Missing => mod_api::Text::translate("create.portal_track.missing", vec![]),
        Fail::Blocked(q) => mod_api::Text::translate(
            "create.portal_track.blocked",
            q.to_array().map(|n| mod_api::Text::literal(n.to_string())).to_vec(),
        ),
    };
    why.style.color = Some("#ffd3b4".into());
    let mut line = mod_api::Text::literal(" - ");
    line.style.color = Some("gray".into());
    let _ = player.tell(h, line.append(why));
}
/// Один шаг задания в его собственном измерении. `false` — закончено.
fn step(h: &mut dyn ServerHost, l: LevelRef, j: &mut Job, now: u64) -> bool {
    if now < j.due {
        return true;
    }
    let mine = |h: &dyn Host| {
        let s = state_at(h, l, j.pos);
        (block_of(&s) == ID).then_some(s)
    };
    if !l.is_loaded(h, j.pos.to_array()) {
        if let Some(p) = &j.probe {
            release_probe(h, p.uuid);
        }
        return false;
    }
    let st = mine(h);
    if j.todo.is_none() {
        let dirs = match st.as_deref().map(shape) {
            Some("xo") => [IVec3::NEG_X, IVec3::X],
            Some("zo") => [IVec3::NEG_Z, IVec3::Z],
            _ => return false,
        };
        j.todo = Some(dirs.into_iter().filter(|d| supported(h, l, j.pos + *d)).collect());
    }
    if let Some(p) = &j.probe {
        if j.answer.is_none() {
            let age = now.saturating_sub(p.since);
            let here = h.entity_by_uuid(mod_api::EntityUuid(p.uuid)).is_some();
            if age < STAY || !here && age < TRAVEL {
                return true;
            }
            release_probe(h, p.uuid);
            j.answer = Some(Err(Fail::Missing));
        }
        let face = p.face;
        j.probe = None;
        match j.answer.take().unwrap() {
            Ok(q) => {
                // Пока пробник летел, путь могли сломать.
                let Some(s) = st.filter(|s| matches!(shape(s), "xo" | "zo") || facing(shape(s)).is_some()) else {
                    lost(&j.dim, j.pos, q);
                    return false;
                };
                let other = linked(&j.dim).unwrap_or(NETHER);
                if !prop_write(h, l, j.pos, &with_prop(&s, "shape", as_portal(face)))
                    || !bind(h, l, j.pos, other, q)
                {
                    lost(&j.dim, j.pos, q);
                }
                j.pop = false;
            }
            Err(f) => j.fail = Some(f),
        }
    }
    let Some(d) = j.todo.as_mut().and_then(VecDeque::pop_front) else {
        if j.pop && mine(h).is_some() {
            let _ = l.destroy_block(h, j.pos.to_array(), true, None, false);
            if let Some(f) = j.fail {
                report(h, l, j.pos, f);
            }
        }
        return false;
    };
    j.pop = true;
    let uuid = crate::stocklink::random_uuid();
    j.probe = Some(Probe { uuid, since: now, face: d });
    let dim = j.dim.clone();
    if !launch(h, &dim, j.pos + d, uuid) {
        j.answer = Some(Err(Fail::Missing));
    }
    true
}
pub(crate) fn tick(h: &mut dyn ServerHost, l: LevelRef) {
    let dim = h.dimension().to_owned();
    if linked(&dim).is_none() {
        return;
    }
    let now = l.game_time(h).unwrap_or(0).max(0) as u64;
    let (jobs, away, lost) = {
        let mut s = state();
        let (mine, rest) = std::mem::take(&mut s.placed).into_iter().partition::<Vec<_>, _>(|(d, _)| *d == dim);
        s.placed = rest;
        for (d, pos) in mine {
            if !s.jobs.iter().any(|j| j.dim == d && j.pos == pos) {
                s.jobs.push(Job {
                    dim: d,
                    pos,
                    due: now + 1,
                    todo: None,
                    probe: None,
                    answer: None,
                    pop: false,
                    fail: None,
                });
            }
        }
        let (jobs, rest) = std::mem::take(&mut s.jobs).into_iter().partition::<Vec<_>, _>(|j| j.dim == dim);
        let (lost, other) = std::mem::take(&mut s.lost).into_iter().partition::<Vec<_>, _>(|x| x.dim == dim);
        s.lost = other;
        (jobs, rest, lost)
    };
    let mut keep = vec![];
    for mut j in jobs {
        if step(h, l, &mut j, now) {
            keep.push(j);
        }
    }
    // Пробники, прилетевшие сюда из второго измерения.
    for mut j in away {
        if let Some(p) = j.probe.as_ref().filter(|_| j.answer.is_none())
            && let Some(e) = h.entity_by_uuid(mod_api::EntityUuid(p.uuid))
            && let Some(at) = e.position(h)
        {
            let at = v3(at).floor().as_ivec3();
            j.answer = Some(far_side(h, l, &dim, at, p.face, j.pos));
            e.discard(h);
        }
        keep.push(j);
    }
    let mut wait = vec![];
    for mut x in lost {
        if l.is_loaded(h, x.pos.to_array()) {
            let ours = block_of(&state_at(h, l, x.pos)) == ID
                && h.block_entity(l, x.pos.to_array())
                    .and_then(|b| b.data(h))
                    .is_some_and(|c| binding(&dim, &c) == Some(x.from));
            if ours {
                let _ = l.destroy_block(h, x.pos.to_array(), false, None, false);
            }
            if x.asked {
                crate::plotsrv::forceload(h, &dim, x.pos, x.pos, false);
            }
            continue;
        }
        if !x.asked {
            x.asked = true;
            crate::plotsrv::forceload(h, &dim, x.pos, x.pos, true);
        }
        x.tries += 1;
        if x.tries < 400 {
            wait.push(x);
        } else {
            crate::plotsrv::forceload(h, &dim, x.pos, x.pos, false);
        }
    }
    // Закрытое измерение само не проснётся: просим загрузить чанк снаружи.
    let wake: Vec<_> = {
        let mut s = state();
        s.jobs.extend(keep);
        s.lost.extend(wait);
        s.lost
            .iter_mut()
            .filter(|x| x.dim != dim && !x.asked)
            .map(|x| {
                x.asked = true;
                (x.dim, x.pos)
            })
            .collect()
    };
    for (d, p) in wake {
        crate::plotsrv::forceload(h, d, p, p, true);
    }
}
/// `TrackBlock.updateShape`: портала больше нет — нет и пути.
pub(super) fn orphan(state: &str, direction: IVec3, neighbour: &str) -> bool {
    facing(shape(state)) == Some(direction) && block_of(neighbour) != PORTAL
}

static CUBE: std::sync::OnceLock<mod_api::ParticleKey> = std::sync::OnceLock::new();
struct Cube;
impl mod_api::ParticleProvider for Cube {
    fn tick(&self, p: &mut mod_api::ModParticle) {
        if p.state[0] == 0. {
            p.state = [0.0125 + 0.0625 * crate::fx::rand(), crate::fx::rand(), 0., 0.];
        }
        p.lifetime = 30;
        for i in 0..3 {
            p.position[i] += p.velocity[i];
        }
        let left = 1. - (f64::from(p.age.min(30)) / 30.).powi(3);
        p.size = (p.state[0] * left) as f32;
        p.rgba = [1., p.state[1] as f32, 1., 1.];
    }
}
static TRAIN_CUBE: std::sync::OnceLock<mod_api::ParticleKey> = std::sync::OnceLock::new();
/// Кубик у вагона в портале: `CubeParticleData(.25, 0, .5, .65 ± .125, 4, false)`.
struct TrainCube;
impl mod_api::ParticleProvider for TrainCube {
    fn tick(&self, p: &mut mod_api::ModParticle) {
        if p.state[0] == 0. {
            let life = (4. + (crate::fx::rand() * 2. - 1.) * 8.) as i64;
            p.state = [0.65 + (crate::fx::rand() - 0.5) * 0.25, life.max(1) as f64, 0., 0.];
        }
        p.lifetime = p.state[1] as _;
        for i in 0..3 {
            p.position[i] += p.velocity[i];
            p.velocity[i] *= 0.98;
        }
        let left = 1. - (f64::from(p.age) / p.state[1]).min(1.).powi(3);
        p.size = (p.state[0] * left) as f32;
        p.rgba = [0.25, 0., 0.5, 1.];
    }
}
pub(super) fn train_cube(h: &mut dyn ClientHost, at: DVec3, velocity: DVec3) {
    if let Some(&key) = TRAIN_CUBE.get() {
        let _ = h.add_particle(&mod_api::ParticleOptions::simple(key), at.to_array(), velocity.to_array());
    }
}
pub(crate) fn register(r: &mut dyn Registrar) {
    let _ = CUBE.set(r.particle_key("physblock:portal_cube"));
    let _ = TRAIN_CUBE.set(r.particle_key("physblock:train_cube"));
}
pub(crate) fn register_particles(e: &mut mod_api::RegisterParticleProvidersEvent<'_>) {
    e.providers.register("physblock:portal_cube".into(), std::sync::Arc::new(Cube));
    e.providers.register("physblock:train_cube".into(), std::sync::Arc::new(TrainCube));
}
/// `animateTick` ванили: 667 проб в радиусе 16 и столько же в радиусе 32. Здесь те же
/// вероятности, но перебираются известные клиенту пути у порталов, а не весь куб.
pub(crate) fn client_tick(h: &mut dyn ClientHost) {
    let Some(&key) = CUBE.get() else { return };
    let Some(l) = h.local_player().and_then(|p| p.entity().level(h)) else {
        return;
    };
    let Some(at) = h.camera_entity().or_else(|| h.local_player().map(|p| p.entity())).and_then(|e| e.position(h)) else {
        return;
    };
    let center = v3(at).floor().as_ivec3();
    let cells: Vec<_> = {
        let mut s = SEEN.lock().unwrap_or_else(|e| e.into_inner());
        s.retain(|_, n| {
            *n = n.saturating_sub(1);
            *n > 0
        });
        s.keys().copied().collect()
    };
    let options = mod_api::ParticleOptions::simple(key);
    for p in cells {
        let d = p - center;
        let mut rate = 0.;
        for r in [16, 32] {
            // nextInt(r) - nextInt(r): треугольное распределение по каждой оси.
            rate += 667. * d.to_array().map(|x| f64::from((r - x.abs()).max(0)) / f64::from(r * r)).iter().product::<f64>();
        }
        while rate > 0. {
            if crate::fx::rand() < rate && facing(shape(&state_at(h, l, p))).is_some() {
                let v = p.as_dvec3() - DVec3::new(0.125, 0., 0.125)
                    + DVec3::new(crate::fx::rand() * 1.5, 0.25, crate::fx::rand() * 1.5);
                let _ = h.add_particle(&options, v.to_array(), [0., 0.04, 0.]);
            }
            rate -= 1.;
        }
    }
}
static SEEN: LazyLock<Mutex<HashMap<IVec3, u8>>> = LazyLock::new(Default::default);
/// Клиент рисует блок-сущность пути: запомнить путь у портала для частиц.
pub(super) fn seen(p: IVec3, state: &str) {
    if facing(shape(state)).is_some() {
        SEEN.lock().unwrap_or_else(|e| e.into_inner()).insert(p, 40);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exit_track_stands_on_the_side_the_train_comes_out_of() {
        // Портал в плоскости XY (axis=x): из него выходят вдоль Z.
        assert_eq!(exit(IVec3::ZERO, IVec3::Z, true), (IVec3::Z, IVec3::NEG_Z));
        // Входной и выходной порталы повёрнуты по-разному — поворот по часовой.
        assert_eq!(exit(IVec3::ZERO, IVec3::X, true), (IVec3::Z, IVec3::NEG_Z));
        assert_eq!(exit(IVec3::ZERO, IVec3::Z, false), (IVec3::NEG_X, IVec3::X));
        for d in [IVec3::X, IVec3::Z, IVec3::NEG_X, IVec3::NEG_Z] {
            assert_eq!(facing(as_portal(d)), Some(d));
        }
    }
    #[test]
    fn portal_rail_dies_only_with_its_own_portal() {
        let s = "create:track[shape=te,turn=false,waterlogged=false]";
        assert!(orphan(s, IVec3::X, "minecraft:air"));
        assert!(!orphan(s, IVec3::X, "minecraft:nether_portal[axis=z]"));
        assert!(!orphan(s, IVec3::Z, "minecraft:air"));
        assert!(!orphan("create:track[shape=xo]", IVec3::X, "minecraft:air"));
    }
    #[test]
    fn binding_ignores_other_dimensions() {
        let mut c = Compound::from_iter([
            (LOCATION.into(), Tag::IntArray(vec![3, 70, -4])),
            (DIMENSION.into(), Tag::String(NETHER.into())),
        ]);
        assert_eq!(binding(OVERWORLD, &c), Some(IVec3::new(3, 70, -4)));
        assert_eq!(binding(NETHER, &c), None);
        c.insert(DIMENSION.into(), Tag::String("minecraft:the_end".into()));
        assert_eq!(binding(OVERWORLD, &c), None);
    }
}
