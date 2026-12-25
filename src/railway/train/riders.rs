//! Create (MIT): CarriageContraption conductor seats, CarriageContraptionEntity
//! checkConductors, SeatInteractionBehaviour, ConductorBlockInteractionBehavior.
//! Horizon only accepts existing riding actor categories. Use the same invisible
//! vanilla seat carrier as stationary Create seats, driven by the carriage pose.
use super::*;
#[derive(Clone, Copy, Hash, PartialEq, Eq)]
struct Seat {
    train: u128,
    car: usize,
    cell: IVec3,
}
impl Seat {
    fn tag(self) -> String {
        format!(
            "pbts_{:032x}_{}_{}_{}_{}",
            self.train, self.car, self.cell.x, self.cell.y, self.cell.z
        )
    }
    fn parse(s: &str) -> Option<Self> {
        let mut it = s.strip_prefix("pbts_")?.split('_');
        let train = u128::from_str_radix(it.next()?, 16).ok()?;
        let car = it.next()?.parse().ok()?;
        let cell = IVec3::new(
            it.next()?.parse().ok()?,
            it.next()?.parse().ok()?,
            it.next()?.parse().ok()?,
        );
        (it.next().is_none() && car < 20 && super::cells::safe_local(cell))
            .then_some(Self { train, car, cell })
    }
}
static RIDERS: LazyLock<Mutex<HashMap<(String, Seat), u32>>> = LazyLock::new(Default::default);
type Click = fn(&mut dyn ServerHost, LevelRef, &str, u128, PlayerRef) -> bool;
static CONDUCTOR_CLICK: OnceLock<Click> = OnceLock::new();
pub(crate) fn register_conductor_click(f: Click) {
    let _ = CONDUCTOR_CLICK.set(f);
}
pub(super) fn conductor_click(
    h: &mut dyn ServerHost,
    l: LevelRef,
    dim: &str,
    id: u128,
    p: PlayerRef,
) -> bool {
    CONDUCTOR_CLICK.get().is_some_and(|f| f(h, l, dim, id, p))
}
fn get_anchor(h: &dyn ServerHost, dim: &str, s: Seat) -> Option<EntityRef> {
    let id = RIDERS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&(dim.into(), s))
        .copied()?;
    let e = h.entity(id)?;
    (kind(h, e) == crate::seat::KIND && e.tags(h).is_some_and(|tags| tags.contains(&s.tag())))
        .then_some(e)
}
fn kind(h: &dyn Host, e: EntityRef) -> String {
    e.kind(h).map(|k| k.id(h).to_string()).unwrap_or_default()
}
fn rider_height(h: &dyn Host, who: EntityRef) -> f64 {
    0.35 + 1. / 16. + crate::seat::custom_offset(&kind(h, who))
}
fn sit(h: &mut dyn ServerHost, dim: &str, s: Seat, pose: &BodyPose, who: EntityRef) -> bool {
    if let Some(anchor) = get_anchor(h, dim, s) {
        let passengers = anchor.passengers(h).unwrap_or_default();
        if passengers.iter().any(|e| kind(h, *e) == "minecraft:player") {
            return false;
        }
        let _ = anchor.eject_passengers(h);
        return who.start_riding(h, anchor, true);
    }
    let pos = pose
        .to_world(s.cell.as_dvec3() + DVec3::new(0.5, rider_height(h, who), 0.5))
        .to_array();
    let mut n = Compound::new();
    for k in ["Invisible", "Invulnerable", "NoGravity", "Marker", "Silent"] {
        n.insert(k.into(), Tag::Byte(1));
    }
    n.insert(
        "Tags".into(),
        Tag::List(vec![Tag::String(s.tag().as_str().into())]),
    );
    let Some(id) = h.summon(dim, crate::seat::KIND, pos, n) else {
        return false;
    };
    let Some(e) = h.entity(id) else { return false };
    if !who.start_riding(h, e, true) {
        let _ = e.discard(h);
        return false;
    }
    RIDERS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert((dim.into(), s), id);
    true
}
pub(super) fn attach_source(
    h: &mut dyn ServerHost,
    l: LevelRef,
    dim: &str,
    w: &LevelWorld,
    t: &Train,
) {
    for (car, c) in t.cars.iter().enumerate() {
        let Some(pose) = c.body.and_then(|b| w.scene.pose(b)) else {
            continue;
        };
        for &cell in &c.cells {
            if !crate::seat::is_seat(block_of(&state_at(h, l, c.plot + cell))) {
                continue;
            }
            let s = Seat {
                train: t.id,
                car,
                cell,
            };
            let at = pose.to_world(cell.as_dvec3() + 0.5).floor().as_ivec3();
            for anchor in crate::seat::seats_at(h, l, at) {
                for who in crate::seat::riders(h, anchor, false) {
                    if sit(h, dim, s, &pose, who) {
                        let _ = anchor.discard(h);
                        break;
                    }
                }
            }
        }
    }
}
pub(super) fn dismount(h: &mut dyn ServerHost, dim: &str, t: &Train) {
    let old = {
        let mut map = RIDERS.lock().unwrap_or_else(|e| e.into_inner());
        let v: Vec<_> = map
            .keys()
            .filter(|(d, s)| d == dim && s.train == t.id)
            .cloned()
            .collect();
        v.into_iter()
            .filter_map(|k| map.remove(&k))
            .collect::<Vec<_>>()
    };
    for id in old {
        if let Some(e) = h.entity(id) {
            let _ = e.eject_passengers(h);
            let _ = e.discard(h);
        }
    }
}
/// `updatePassengerLoadout`: чьё место ушло в портал, тот продолжает путь в другом измерении.
/// Остальные сиденья образов едут за ними.
pub(super) fn through_portals(h: &mut dyn ServerHost, dim: &str) {
    let seats: Vec<_> = RIDERS.lock().unwrap_or_else(|e| e.into_inner()).keys()
        .filter(|(d, _)| d == dim).map(|(_, s)| *s).collect();
    let mut players: HashMap<(u128, usize), usize> = HashMap::new();
    for s in seats {
        let here = halves::place(dim, s.train, s.car);
        let leaves = match &here {
            Some((_, clip)) => !clip.within(s.cell),
            None => transfer::elsewhere(dim, s.train, s.car).is_some(),
        };
        if let (false, Some((Some(pose), _))) = (leaves, &here) {
            let Some(anchor) = get_anchor(h, dim, s) else { continue };
            let riders = anchor.passengers(h).unwrap_or_default();
            if riders.is_empty() {
                let _ = anchor.discard(h);
                RIDERS.lock().unwrap_or_else(|e| e.into_inner()).remove(&(dim.into(), s));
                continue;
            }
            place_anchor(h, anchor, s.cell, pose, riders[0]);
            *players.entry((s.train, s.car)).or_default() +=
                riders.iter().filter(|e| kind(h, **e) == "minecraft:player").count();
        }
        if !leaves {
            continue;
        }
        let Some(other) = crate::railway::portal::linked(dim) else { continue };
        let there = halves::place(other, s.train, s.car).and_then(|p| p.0).or_else(|| {
            let (origin, rotation) = transfer::elsewhere(dim, s.train, s.car)?;
            Some(BodyPose { origin, rotation, com_local: DVec3::ZERO })
        });
        let Some(there) = there else { continue };
        let anchor = get_anchor(h, dim, s);
        RIDERS.lock().unwrap_or_else(|e| e.into_inner()).remove(&(dim.into(), s));
        let Some(anchor) = anchor else { continue };
        let riders = anchor.passengers(h).unwrap_or_default();
        let _ = anchor.eject_passengers(h);
        let _ = anchor.discard(h);
        for who in riders {
            if let Some(id) = who.uuid(h) {
                transfer::send_on(h, other, s.train, s.car, s.cell, &there, who, id);
            }
        }
    }
    halves::set_players(dim, &players);
}
fn place_anchor(h: &mut dyn ServerHost, anchor: EntityRef, cell: IVec3, pose: &BodyPose, who: EntityRef) {
    let at = pose.to_world(cell.as_dvec3() + DVec3::new(0.5, rider_height(h, who), 0.5));
    if anchor.position(h).is_some_and(|p| DVec3::from_array(p).distance_squared(at) > 1e-14) {
        let _ = anchor.teleport_to(h, at.to_array(), None);
    }
}
pub(super) fn seat(h: &mut dyn ServerHost, dim: &str, train: u128, car: usize, cell: IVec3, pose: &BodyPose, who: EntityRef) -> bool {
    sit(h, dim, Seat { train, car, cell }, pose, who)
}
pub(super) fn seated_players(h: &mut dyn ServerHost,l:LevelRef,dim:&str,train:u128)->Vec<PlayerRef> {
    let keys:Vec<_>=RIDERS.lock().unwrap_or_else(|e|e.into_inner()).keys()
        .filter(|(d,s)|d==dim && s.train==train).map(|(_,s)|*s).collect();
    let mut out=vec![];
    for key in keys {
        let Some(anchor)=get_anchor(h,dim,key).filter(|e|e.level(h)==Some(l)) else {continue;};
        for e in anchor.passengers(h).unwrap_or_default() {
            if kind(h,e)=="minecraft:player"
                && let Some(p)=e.uuid(h).and_then(|u|h.player(u))
                && p.entity()==e && p.entity().level(h)==Some(l) && !out.contains(&p)
            {
                out.push(p);
            }
        }
    }
    out
}
pub(super) fn unload(dim: &str) {
    RIDERS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .retain(|(d, _), _| d != dim);
}
pub(super) fn discover(h: &dyn ServerHost, l: LevelRef, dim: &str) {
    let Some(all) = l.all_entities(h) else { return };
    // И поезда второго измерения: пассажир мог остаться у портала.
    let ids: HashSet<_> = db().values().flat_map(|l| l.trains.keys().copied()).collect();
    let mut new = vec![];
    for e in all {
        if kind(h, e) != crate::seat::KIND {
            continue;
        }
        if let Some(seat) = e
            .tags(h)
            .as_ref()
            .and_then(|ts| ts.iter().find_map(|s| Seat::parse(s)))
            .filter(|s| ids.contains(&s.train))
        {
            new.push(((dim.into(), seat), e.id()));
        }
    }
    RIDERS.lock().unwrap_or_else(|e| e.into_inner()).extend(new);
}
struct Trip {
    dim: String,
    from: DVec3,
    last: DVec3,
}
/// Игроки в сиденьях вагонов: где сели (`ContraptionMountLocation`).
static TRIPS: LazyLock<Mutex<HashMap<u128, Trip>>> = LazyLock::new(Default::default);
/// `CarriageContraptionEntity.addPassenger` и `getDismountLocationForPassenger`: встал дальше
/// 5000 блоков от места посадки.
pub(super) fn travellers(h: &mut dyn ServerHost, l: LevelRef, dim: &str) {
    for p in h.players().server_players() {
        let e = p.entity();
        let here = e.level(h) == Some(l);
        let mut trips = TRIPS.lock().unwrap_or_else(|e| e.into_inner());
        let trip = trips.get_mut(&p.uuid());
        if !here && trip.as_ref().is_none_or(|t| t.dim != dim) {
            continue;
        }
        let riding = here
            && e.vehicle(h).and_then(|v| v.tags(h)).is_some_and(|ts| ts.iter().any(|s| Seat::parse(s).is_some()));
        let at = e.position(h).map(DVec3::from_array);
        match (riding, trip) {
            (true, Some(t)) if t.dim == dim => t.last = at.unwrap_or(t.last),
            (true, _) => {
                if let Some(at) = at {
                    trips.insert(p.uuid(), Trip { dim: dim.into(), from: at, last: at });
                }
            }
            (false, Some(_)) => {
                let t = trips.remove(&p.uuid());
                drop(trips);
                if t.is_some_and(|t| t.from.distance(t.last) >= 5000.) {
                    crate::advancements::award(h, p, crate::advancements::Builtin::LongTravel);
                }
            }
            _ => {}
        }
    }
    let online: HashSet<_> = h.players().server_players().iter().map(|p| p.uuid()).collect();
    TRIPS.lock().unwrap_or_else(|e| e.into_inner()).retain(|id, _| online.contains(id));
}
/// Поезд существа, чьё место не перед пультом (`cc.conductorSeats.get(seatPos) == null`).
pub(crate) fn plain_seat(h: &dyn ServerHost, e: EntityRef) -> bool {
    e.vehicle(h).is_some_and(|v| v.tags(h).unwrap_or_default().iter().any(|t| Seat::parse(t).is_some()))
}
fn allowed_directions(h: &dyn Host, l: LevelRef, t: &Train, c: &Carriage, p: IVec3) -> [bool; 2] {
    [-t.front, t.front].map(|d| {
        let control = state_at(h, l, c.plot + p + d);
        c.cells.contains(&(p + d))
            && block_of(&control) == controls::ID
            && prop(&control, "facing").and_then(plotsrv::direction_named) == Some(-d)
    })
}
fn align(h: &mut dyn ServerHost, w: &LevelWorld, body: Option<u64>, front: IVec3, speed: f64, who: EntityRef) {
    let Some(pose) = body.and_then(|id| w.scene.pose(id)) else { return };
    if kind(h, who) == "minecraft:armor_stand" {
        return;
    }
    // Голова поезда — против `front`.
    let way = pose.rotation * -front.as_dvec3() * speed;
    let want = (-way.x.atan2(way.z)).to_degrees();
    let now = f64::from(who.rotation(h).map_or(0.0, |r| r[0]));
    let turn = (want - now + 180.0).rem_euclid(360.0) - 180.0;
    let yaw = (now + turn * 0.4) as f32;
    let _ = who.set_rotation(h, yaw, 0.0);
    let _ = who.set_head_yaw(h, yaw);
}
pub(super) fn refresh(
    h: &mut dyn ServerHost,
    l: LevelRef,
    dim: &str,
    w: &LevelWorld,
    t: &mut Train,
) {
    t.seated.clear();
    // `Carriage.updateConductors`: в портале остаются прежние машинисты.
    let before = t.conductor_sides;
    let keep = halves::straddles(t) || transfer::waiting(t.id);
    t.conductor_sides = [false; 2];
    t.passengers = 0;
    for (i, c) in t.cars.iter().enumerate() {
        let Some(sub) = c.body.and_then(|id| w.subs.get(&id)) else {
            continue;
        };
        for v in &sub.visuals {
            let id = block_id(h, v.state);
            if !crate::seat::is_seat(&id) && id != "create:blaze_burner" {
                continue;
            }
            let cell = v.local;
            let sides = allowed_directions(h, l, t, c, cell);
            let st = state_at(h, l, c.plot + cell);
            if id == "create:blaze_burner" {
                if prop(&st, "blaze").is_some_and(|s| s != "none") {
                    for d in 0..2 {
                        t.conductor_sides[d] |= sides[d];
                    }
                }
                continue;
            }
            let s = Seat {
                train: t.id,
                car: i,
                cell,
            };
            let Some(anchor) = get_anchor(h, dim, s) else {
                continue;
            };
            let riders = anchor.passengers(h).unwrap_or_default();
            let Some(_who) = riders.first() else {
                let _ = anchor.discard(h);
                RIDERS
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .remove(&(dim.into(), s));
                continue;
            };
            for who in riders {
                // Расписание можно отдать и через игрока, сидящего перед пультом.
                if sides[0] || sides[1] {
                    t.seated.push(who.id());
                }
                if kind(h, who) == "minecraft:player" {
                    t.passengers += 1;
                    continue;
                }
                for d in 0..2 {
                    t.conductor_sides[d] |= sides[d];
                }
                // `AbstractContraptionEntity.alignPassenger`: машинист смотрит по ходу поезда.
                if (sides[0] || sides[1]) && t.speed != 0.0 {
                    align(h, w, c.body, t.front, t.speed, who);
                }
            }
        }
    }
    if keep {
        for d in 0..2 {
            t.conductor_sides[d] |= before[d];
        }
    }
    t.conductor = t.conductor_sides[0] || t.conductor_sides[1];
}
pub(super) fn click(
    h: &mut dyn ServerHost,
    l: LevelRef,
    dim: &str,
    w: &LevelWorld,
    body: u64,
    cell: IVec3,
    p: PlayerRef,
) -> bool {
    let Some(id) = w.subs.get(&body).and_then(|s| s.train) else {
        return false;
    };
    let Some((t, home)) = transfer::find(&db(), dim, id).map(|(t, home)| (t.clone(), home)) else {
        return false;
    };
    let Some((i, c)) = t
        .cars
        .iter()
        .enumerate()
        .find(|(_, c)| c.body_in(home) == Some(body))
    else {
        return false;
    };
    if !c.cells.contains(&cell) {
        return false;
    }
    let state = state_at(h, l, c.plot + cell);
    if block_of(&state) == "create:blaze_burner"
        && prop(&state, "blaze").is_some_and(|s| s != "none")
    {
        let directions = allowed_directions(h, l, &t, c, cell);
        if directions[0] || directions[1] {
            return conductor_click(h, l, dim, id, p);
        }
        // `ConductorBlockInteractionBehavior`: горелка не перед пультом.
        crate::railway::operations::schedule::no_controls(h, l, p);
        return true;
    }
    if !crate::seat::is_seat(block_of(&state)) || p.entity().is_shift_key_down(h) == Some(true) {
        return false;
    }
    let Some(pose) = w.scene.pose(body) else {
        return false;
    };
    let who = crate::seat::leashed(h, p).unwrap_or(p.entity());
    let _ = sit(
        h,
        dim,
        Seat {
            train: t.id,
            car: i,
            cell,
        },
        &pose,
        who,
    );
    true
}

/// Called after the train's bogies and every carriage pose have advanced.
pub(super) fn move_anchors(h: &mut dyn ServerHost, dim: &str, w: &LevelWorld, t: &Train) {
    let seats: Vec<_> = RIDERS.lock().unwrap_or_else(|e| e.into_inner()).keys()
        .filter(|(d,s)| d == dim && s.train == t.id).map(|(_,s)| *s).collect();
    for s in seats {
        let Some(anchor) = get_anchor(h,dim,s) else { continue };
        let Some(c) = t.cars.get(s.car) else { continue };
        if !c.cells.contains(&s.cell) {
            let _ = anchor.eject_passengers(h);
            let _ = anchor.discard(h);
            RIDERS.lock().unwrap_or_else(|e| e.into_inner()).remove(&(dim.into(),s));
            continue;
        }
        let Some(pose) = c.body.and_then(|id| w.scene.pose(id)) else { continue };
        let Some(who) = anchor.passengers(h).and_then(|a| a.first().copied()) else { continue };
        place_anchor(h, anchor, s.cell, &pose, who);
    }
}

pub(crate) fn seat_binding(h: &dyn ServerHost,dim:&str,player: PlayerRef) -> Option<crate::client::SeatMsg> {
    let vehicle = player.entity().root_vehicle(h)?;
    if vehicle == player.entity() { return None; }
    let seat = vehicle.tags(h)?.iter().find_map(|tag| Seat::parse(tag))?;
    if get_anchor(h, dim, seat)? != vehicle { return None; }
    let all = db();
    let (t, home) = transfer::find(&all, dim, seat.train)?;
    let c = t.cars.get(seat.car)?;
    if !c.cells.contains(&seat.cell) { return None; }
    let body = if c.away.is_none() == home { c.body_in(home)? } else { halves::ghost_id(dim, seat.train, seat.car)? };
    Some(crate::client::SeatMsg {anchor:vehicle.id() as i64, body:body as i64,
        x:seat.cell.x,y:seat.cell.y,z:seat.cell.z})
}
