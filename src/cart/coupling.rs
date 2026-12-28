//! Create 6.0.10 (MIT): MinecartCouplingItem, CouplingHandler, CouplingPhysics,
//! MinecartController. Store one reciprocal edge per UUID pair, independent
//! of plot/body lifetime and engine entity numbers.
use super::*;
use mod_api::{AttachmentCodec, AttachmentType, Compound, Holder, Tag};
use std::collections::BTreeMap;
pub(crate) const ID: &str = "create:minecart_coupling";
const MAX_LINKS: usize = 8192;
/// Предел `maxCartCouplingLength`: сохранённые сцепки не длиннее его.
pub(super) const MAX_LENGTH: u32 = 128;
static SAVED: AttachmentType<Compound> = AttachmentType {
    namespace: "physblock",
    name: "minecart_couplings",
    default: Compound::new,
    codec: Some(AttachmentCodec {
        encode: |c| Ok(c.clone()),
        decode: |c| Ok(c.clone()),
    }),
    copy_on_death: false,
    sync: false,
};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Link {
    a: u128,
    b: u128,
    gap: u32,
    intrinsic: bool,
}
impl Link {
    fn key(self) -> (u128, u128) {
        (self.a.min(self.b), self.a.max(self.b))
    }
    fn other(self, a: u128) -> Option<u128> {
        if self.a == a {
            Some(self.b)
        } else if self.b == a {
            Some(self.a)
        } else {
            None
        }
    }
}
type Links = BTreeMap<(u128, u128), Link>;
#[derive(Clone)]
enum State {
    Loaded(Links),
    Refused,
}
static WORLDS: LazyLock<Mutex<HashMap<String, State>>> = LazyLock::new(Default::default);
static SELECT: LazyLock<Mutex<HashMap<u128, (String, u128, u64)>>> =
    LazyLock::new(Default::default);
static END_ROD: OnceLock<mod_api::ParticleKey> = OnceLock::new();
pub(super) fn register(r: &mut dyn Registrar) {
    let _ = END_ROD.set(r.particle_key("minecraft:end_rod"));
}
fn encode(rows: &Links) -> Compound {
    Compound::from_iter([(
        "Links".into(),
        Tag::List(
            rows.values()
                .map(|s| {
                    Tag::Compound(Compound::from_iter([
                        ("A".into(), crate::stocklink::uuid_tag(s.a)),
                        ("B".into(), crate::stocklink::uuid_tag(s.b)),
                        ("Length".into(), Tag::Int(s.gap as i32)),
                        ("Contraption".into(), Tag::Byte(s.intrinsic as i8)),
                    ]))
                })
                .collect(),
        ),
    )])
}
fn validate(rows: &Links, a: u128, b: u128) -> Result<(), &'static str> {
    if a == b {
        return Err("no_loops");
    }
    if rows.values().filter(|r| r.other(a).is_some()).count() >= 2
        || rows.values().filter(|r| r.other(b).is_some()).count() >= 2
    {
        return Err("two_couplings_max");
    }
    let mut adjacent: HashMap<u128, Vec<u128>> = HashMap::new();
    for r in rows.values() {
        adjacent.entry(r.a).or_default().push(r.b);
        adjacent.entry(r.b).or_default().push(r.a);
    }
    let mut v = vec![a];
    let mut visited = HashSet::new();
    while let Some(p) = v.pop() {
        if p == b {
            return Err("no_loops");
        }
        if visited.insert(p) {
            v.extend(
                adjacent
                    .get(&p)
                    .into_iter()
                    .flatten()
                    .copied()
                    .filter(|q| !visited.contains(q)),
            );
        }
    }
    if rows.len() >= MAX_LINKS {
        return Err("unloaded");
    }
    Ok(())
}
fn decode(c: Compound) -> Option<Links> {
    if c.is_empty() {
        return Some(BTreeMap::new());
    }
    let Tag::List(v) = c.get(&"Links".into())? else {
        return None;
    };
    if v.len() > MAX_LINKS {
        return None;
    }
    let mut links = Links::new();
    let mut parents: HashMap<u128, u128> = HashMap::new();
    let mut sizes: HashMap<u128, usize> = HashMap::new();
    let mut degree: HashMap<u128, u8> = HashMap::new();
    let root = |mut p, js: &HashMap<u128, u128>| {
        while let Some(&q) = js.get(&p) {
            p = q;
        }
        p
    };
    for t in v {
        let Tag::Compound(q) = t else {
            return None;
        };
        let a = crate::stocklink::uuid_from(q.get(&"A".into()))?;
        let b = crate::stocklink::uuid_from(q.get(&"B".into()))?;
        let Tag::Int(gap) = q.get(&"Length".into())? else {
            return None;
        };
        let gap = u32::try_from(*gap).ok()?;
        if !(2..=MAX_LENGTH).contains(&gap) {
            return None;
        }
        let mut x = root(a, &parents);
        let mut y = root(b, &parents);
        if x == y {
            return None;
        }
        for p in [a, b] {
            let d = degree.entry(p).or_default();
            *d += 1;
            if *d > 2 {
                return None;
            }
        }
        if sizes.get(&x).unwrap_or(&1) < sizes.get(&y).unwrap_or(&1) {
            std::mem::swap(&mut x, &mut y);
        }
        let size = sizes.get(&x).copied().unwrap_or(1) + sizes.remove(&y).unwrap_or(1);
        sizes.insert(x, size);
        parents.insert(y, x);
        let data = Link {
            a,
            b,
            gap,
            intrinsic: matches!(q.get(&"Contraption".into()), Some(Tag::Byte(1))),
        };
        if links.insert(data.key(), data).is_some() {
            return None;
        }
    }
    Some(links)
}
fn load(h: &mut dyn ServerHost, dim: &str) -> Option<Links> {
    if !WORLDS.lock().unwrap().contains_key(dim) {
        let data = SAVED.get(h, Holder::Level).ok().and_then(decode);
        WORLDS
            .lock()
            .unwrap()
            .insert(dim.into(), data.map_or(State::Refused, State::Loaded));
    }
    match WORLDS.lock().unwrap().get(dim) {
        Some(State::Loaded(rows)) => Some(rows.clone()),
        _ => None,
    }
}
fn commit(h: &mut dyn ServerHost, dim: &str, rows: Links) -> bool {
    if SAVED.set(h, Holder::Level, encode(&rows)).is_err() {
        return false;
    }
    WORLDS
        .lock()
        .unwrap()
        .insert(dim.into(), State::Loaded(rows));
    true
}
pub(crate) fn unload(dim: &str) {
    WORLDS.lock().unwrap().remove(dim);
    SELECT.lock().unwrap().retain(|_, (d, _, _)| d != dim);
}
pub(super) fn clear() {
    WORLDS.lock().unwrap().clear();
    SELECT.lock().unwrap().clear();
}
fn highlight(h: &mut dyn ServerHost, l: LevelRef, at: DVec3) {
    let Some(&key) = END_ROD.get() else {
        return;
    };
    let part = mod_api::ParticleOptions::simple(key);
    for i in 0..16 {
        let t = std::f64::consts::TAU * (i as f64) / 16.;
        let p = at + DVec3::new(t.sin() * 0.6, 0.2, t.cos() * 0.6);
        let _ = l.send_particles(h, &part, None, p.to_array(), [0.; 3], 0., 1);
    }
}
fn message(h: &mut dyn ServerHost, p: PlayerRef, key: &str) {
    let _ = p.action_bar(
        h,
        mod_api::Text::translate(&format!("create.minecart_coupling.{key}"), vec![]),
    );
}
fn found(h: &dyn ServerHost, l: LevelRef, u: u128) -> Option<EntityRef> {
    h.entity_by_uuid(mod_api::EntityUuid(u))
        .filter(|e| e.level(h) == Some(l))
}
pub(crate) fn click(
    host: mod_api::HostSide<'_>,
    e: &mod_api::EntityInteractEvent<'_>,
) -> Option<InteractionResult> {
    if !MINECARTS.contains(&e.kind) {
        return None;
    }
    let h = match host {
        mod_api::HostSide::Client(h) => {
            let held = e.stack?.item().id(h);
            return (held == ID).then_some(InteractionResult::Success);
        }
        mod_api::HostSide::Server(h) => h,
    };
    let held = e.stack?.item().id(h);
    let wrench = held == "create:wrench";
    if !wrench && held != ID {
        return None;
    }
    let p = h.players().acting_player()?;
    if p.is_spectator(h) != Some(false) {
        return None;
    }
    let l = p.level(h)?;
    let cart = h.entity(u32::try_from(e.entity).ok()?)?;
    if cart.level(h) != Some(l) || h.minecart(cart).is_none() {
        return None;
    }
    let uuid = cart.uuid(h)?;
    let eye = v3(p.entity().eye_position(h)?);
    let at = v3(cart.position(h)?);
    let reach = mod_api::LivingRef::new(p.entity())
        .attribute_value(h, "minecraft:entity_interaction_range")
        .unwrap_or(3.)
        .clamp(0., 64.)
        + 1.5;
    if eye.distance_squared(at) > reach * reach {
        return None;
    }
    let dim = e.dimension;
    let mut rows = load(h, dim)?;
    if wrench {
        let count = rows.values().filter(|r| r.other(uuid).is_some()).count();
        if count == 0 {
            return None;
        }
        let refunds = rows
            .values()
            .filter(|r| r.other(uuid).is_some() && !r.intrinsic)
            .count();
        rows.retain(|_, r| r.other(uuid).is_none());
        let payload = encode(&rows);
        let success = h
            .transaction(|h, _| {
                SAVED.set(h, Holder::Level, payload).map_err(|_| ())?;
                if refunds > 0 && !creative(h, Some(p)) {
                    let item = h
                        .item_key(&mod_api::Identifier::parse(ID).map_err(|_| ())?)
                        .ok_or(())?;
                    let stack = mod_api::ItemStack::new(item, refunds as u32).ok_or(())?;
                    p.give_stack(h, stack).map_err(|_| ())?;
                }
                Ok::<_, ()>(())
            })
            .is_ok();
        if success {
            WORLDS
                .lock()
                .unwrap()
                .insert(dim.into(), State::Loaded(rows));
            message(h, p, "removed");
        }
        return Some(InteractionResult::Success);
    }
    let tick = l.game_time(h).unwrap_or_default() as u64;
    let prev = {
        let mut selections = SELECT.lock().unwrap();
        selections.retain(|_, (_, _, t)| tick.saturating_sub(*t) < 1200);
        selections.remove(&p.uuid())
    };
    let Some((_, first, _)) = prev.filter(|(d, _, _)| d == dim) else {
        if rows.values().filter(|r| r.other(uuid).is_some()).count() >= 2 {
            message(h, p, "two_couplings_max");
        } else {
            let mut s = SELECT.lock().unwrap();
            if s.len() < 256 {
                s.insert(p.uuid(), (dim.into(), uuid, tick));
            }
            highlight(h, l, at);
        }
        return Some(InteractionResult::Success);
    };
    let Some(other) = found(h, l, first) else {
        message(h, p, "unloaded");
        return Some(InteractionResult::Success);
    };
    let Some(start) = other.position(h).map(v3) else {
        return Some(InteractionResult::Success);
    };
    let gap = (start.distance(at) as u32).max(2);
    if gap > cfg::MAX_CART_COUPLING_LENGTH.get() as u32 {
        message(h, p, "too_far");
        return Some(InteractionResult::Success);
    }
    if let Err(why) = validate(&rows, first, uuid) {
        message(h, p, why);
        return Some(InteractionResult::Success);
    }
    let data = Link {
        a: first,
        b: uuid,
        gap,
        intrinsic: false,
    };
    rows.insert(data.key(), data);
    let payload = encode(&rows);
    if h.transaction(|h, _| {
        SAVED.set(h, Holder::Level, payload).map_err(|_| ())?;
        super::consume_one(h, p, e.hand)?;
        Ok::<_, ()>(())
    })
    .is_ok()
    {
        WORLDS
            .lock()
            .unwrap()
            .insert(dim.into(), State::Loaded(rows));
        highlight(h, l, at);
    }
    Some(InteractionResult::Success)
}
fn clamp(v: DVec3, max: f64) -> DVec3 {
    let len = v.length();
    if len > max { v * (max / len) } else { v }
}
fn rail_correction(between: DVec3, change: f64, axis: Option<DVec3>) -> DVec3 {
    if let Some(a) = axis {
        let dot = a.dot(between);
        if dot.abs() < 1e-10 {
            return DVec3::ZERO;
        }
        let axis = a * dot.signum();
        // Closest intersection of the available rail axis and the
        // sphere centred at the other cart (MinecartSim2020).
        let along = axis.dot(between);
        let target = (between.length() - change).max(0.);
        let discriminant = target * target - (between.length_squared() - along * along).max(0.);
        if discriminant < 0. {
            axis * along
        } else {
            axis * (along - discriminant.sqrt())
        }
    } else {
        between.normalize_or_zero() * change
    }
}
fn rail_axis(h: &dyn ServerHost, l: LevelRef, p: DVec3) -> Option<DVec3> {
    let at = p.floor().as_ivec3();
    [at - IVec3::Y, at].into_iter().find_map(|q| {
        let s = crate::transport::state_at(h, l, q);
        super::rail_vector(&s)
    })
}
#[derive(Clone, Copy)]
struct Motion {
    p: DVec3,
    v: DVec3,
    max: f64,
    rail: Option<DVec3>,
    stalled: bool,
}
fn solve(a: Motion, b: Motion, len: f64) -> [DVec3; 2] {
    let ps = [a, b].map(|d| d.p + clamp(d.v, 1.));
    let separated = ps[0].distance(ps[1]) - len;
    let lag = [a, b].iter().filter(|x| x.stalled).count();
    std::array::from_fn(|i| {
        let d = [a, b][i];
        if d.stalled {
            return DVec3::ZERO;
        }
        if separated.abs() < 1e-7 {
            return d.v;
        }
        let change = separated / ((2 - lag) as f64);
        let from = ps[1 - i] - ps[i];
        clamp(
            d.v + clamp(rail_correction(from, change, d.rail), d.max),
            d.max,
        )
    })
}
pub(super) fn tick(h: &mut dyn ServerHost, dim: &str, l: LevelRef, w: &LevelWorld) {
    let Some(links) = load(h, dim) else {
        return;
    };
    for r in links.values() {
        let (Some(a), Some(b)) = (found(h, l, r.a), found(h, l, r.b)) else {
            continue;
        };
        let read = |e: EntityRef, id: u128| {
            let p = v3(e.position(h)?);
            let v = v3(e.velocity(h)?);
            let max = h.minecart(e)?.max_speed(h)?;
            if !p.is_finite() || !v.is_finite() || !max.is_finite() {
                return None;
            }
            Some(Motion {
                p,
                v,
                max,
                rail: rail_axis(h, l, p + clamp(v, 1.)),
                stalled: w.subs.iter().any(|(&body, s)| {
                    s.cart.as_ref().is_some_and(|c| c.supports(id))
                        && crate::transport::stalled(dim, body)
                }),
            })
        };
        let (Some(ma), Some(mb)) = (read(a, r.a), read(b, r.b)) else {
            continue;
        };
        if ma.p.distance_squared(mb.p) > (MAX_LENGTH as f64 + 16.).powi(2) {
            continue;
        }
        for (e, vel) in [a, b].into_iter().zip(solve(ma, mb, f64::from(r.gap))) {
            let _ = e.set_velocity(h, arr(vel));
        }
    }
}
pub(super) fn sync_visuals(h: &mut dyn ServerHost, l: LevelRef, dim: &str, loads: &[(DVec3, visual::Load)]) {
    let Some(token) = visual::PACKET.get() else {
        return;
    };
    let Some(links) = load(h, dim) else {
        return;
    };
    let visible: Vec<_> = links
        .values()
        .filter(|r| !r.intrinsic)
        .filter_map(|r| {
            let a = found(h, l, r.a)?;
            let b = found(h, l, r.b)?;
            let pa = v3(a.position(h)?);
            let pb = v3(b.position(h)?);
            if pa.distance_squared(pb) > 48. * 48. {
                return None;
            }
            let end = |e: EntityRef, p: DVec3| {
                let at = p.floor().as_ivec3();
                let v = [at - IVec3::Y, at]
                    .into_iter()
                    .find_map(|q| {
                        let s = crate::transport::state_at(h, l, q);
                        match kinetics::prop(&s, "shape") {
                            Some("ascending_west") => Some(DVec3::new(-1., 1., 0.)),
                            Some("ascending_east") => Some(DVec3::new(1., 1., 0.)),
                            Some("ascending_north") => Some(DVec3::new(0., 1., -1.)),
                            Some("ascending_south") => Some(DVec3::new(0., 1., 1.)),
                            _ => super::rail_vector(&s),
                        }
                    })
                    .unwrap_or_else(|| DVec3::ZERO);
                visual::EndVisual::new(e.id(), v)
            };
            Some((
                pa,
                pb,
                visual::Pair {
                    a: end(a, pa),
                    b: end(b, pb),
                },
            ))
        })
        .collect();
    if visible.is_empty() && loads.is_empty() {
        return;
    }
    for p in level_players(h, l) {
        let Some(eye) = p.entity().position(h).map(v3) else {
            continue;
        };
        let pairs = visible
            .iter()
            .filter(|(a, b, _)| a.distance_squared(eye).min(b.distance_squared(eye)) < 128. * 128.)
            .take(256)
            .map(|(_, _, r)| r.clone())
            .collect();
        let loads = loads.iter().filter(|(at, _)| at.distance_squared(eye) < 192. * 192.).take(256).map(|(_, l)| l.clone()).collect();
        let _ = token.send(
            h,
            p,
            &visual::Wire {
                dim: dim.into(),
                pairs,
                loads,
            },
        );
    }
}
pub(super) fn couple_intrinsic(
    h: &mut dyn ServerHost,
    dim: &str,
    a: u128,
    b: u128,
    gap: u32,
) -> bool {
    let Some(mut links) = load(h, dim) else {
        return false;
    };
    if !(2..=MAX_LENGTH).contains(&gap) || validate(&links, a, b).is_err() {
        return false;
    }
    let link = Link {
        a,
        b,
        gap,
        intrinsic: true,
    };
    links.insert(link.key(), link);
    commit(h, dim, links)
}
pub(super) fn decouple_intrinsic(h: &mut dyn ServerHost, dim: &str, a: u128, b: u128) {
    let Some(mut links) = load(h, dim) else {
        return;
    };
    let key = (a.min(b), a.max(b));
    if links.get(&key).is_some_and(|x| x.intrinsic) {
        links.remove(&key);
        let _ = commit(h, dim, links);
    }
}
pub(super) fn intrinsic(h: &mut dyn ServerHost, dim: &str, a: u128, b: u128) -> bool {
    load(h, dim).is_some_and(|links| {
        links
            .get(&(a.min(b), a.max(b)))
            .is_some_and(|r| r.intrinsic)
    })
}
/// `CouplingHandler.tryToCoupleCarts` without a player.
pub(crate) fn couple(h: &mut dyn ServerHost, dim: &str, a: (EntityRef, u128), b: (EntityRef, u128)) -> bool {
    let (Some(pa), Some(pb), Some(mut links)) = (a.0.position(h).map(v3), b.0.position(h).map(v3), load(h, dim)) else {
        return false;
    };
    let gap = (pa.distance(pb) as u32).max(2);
    if gap > cfg::MAX_CART_COUPLING_LENGTH.get() as u32 || validate(&links, a.1, b.1).is_err() {
        return false;
    }
    let link = Link { a: a.1, b: b.1, gap, intrinsic: false };
    links.insert(link.key(), link);
    commit(h, dim, links)
}
pub(crate) fn couplings(h: &mut dyn ServerHost, dim: &str, id: u128) -> usize {
    load(h, dim).map_or(0, |links| links.values().filter(|r| r.other(id).is_some()).count())
}
/// Takes off the coupling to `other`, or all of them; how many there were.
pub(crate) fn decouple(h: &mut dyn ServerHost, dim: &str, id: u128, other: Option<u128>) -> usize {
    let Some(mut links) = load(h, dim) else { return 0 };
    let before = links.len();
    links.retain(|_, r| r.other(id).is_none_or(|o| other.is_some_and(|x| x != o)));
    let gone = before - links.len();
    if gone > 0 && !commit(h, dim, links) {
        return 0;
    }
    gone
}
pub(super) fn occupied(h: &mut dyn ServerHost, dim: &str, id: u128) -> bool {
    load(h, dim).is_some_and(|links| links.values().any(|r| r.intrinsic && r.other(id).is_some()))
}
pub(super) fn destroyed(h: &mut dyn ServerHost, dim: &str, uuid: u128) {
    let Some(mut links) = load(h, dim) else {
        return;
    };
    let old = links.len();
    links.retain(|_, e| e.other(uuid).is_none());
    if links.len() != old {
        let _ = commit(h, dim, links);
    }
}
pub(super) fn coupled(h: &mut dyn ServerHost, dim: &str, uuid: u128) -> bool {
    load(h, dim).is_some_and(|s| s.values().any(|r| r.other(uuid).is_some()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reciprocal_links_reject_loops_and_split_without_losing_neighbors() {
        let mut t = Links::new();
        for (a, b) in [(1, 2), (2, 3), (3, 4)] {
            assert!(validate(&t, a, b).is_ok());
            let r = Link {
                a,
                b,
                gap: 4,
                intrinsic: a == 1,
            };
            t.insert(r.key(), r);
        }
        assert_eq!(validate(&t, 1, 4), Err("no_loops"));
        assert_eq!(validate(&t, 2, 5), Err("two_couplings_max"));
        assert_eq!(decode(encode(&t)).unwrap(), t);
        t.retain(|_, e| e.other(1).is_none());
        assert_eq!(t.len(), 2);
        assert!(validate(&t, 1, 4).is_ok());
    }
    #[test]
    fn coupled_native_velocity_pushes_pulls_and_respects_stall() {
        let a = Motion {
            p: DVec3::ZERO,
            v: DVec3::NEG_X * 0.12,
            max: 0.4,
            rail: Some(DVec3::X),
            stalled: false,
        };
        let mut b = Motion {
            p: DVec3::X * 4.,
            v: DVec3::ZERO,
            ..a
        };
        let v = solve(a, b, 4.);
        assert!((v[0].x + 0.06).abs() < 1e-8 && (v[1].x + 0.06).abs() < 1e-8);
        b.stalled = true;
        let v = solve(a, b, 4.);
        assert!(v[0].x.abs() < 1e-8);
        assert_eq!(v[1], DVec3::ZERO);
    }
}
