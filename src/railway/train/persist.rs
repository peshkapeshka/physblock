//! Train/Carriage/TravellingPoint NBT (Create MIT); physically mounted data stays
//! in Horizon chunks. No arbitrary spawn NBT or global memory survives a level.
use super::*;
pub(super) static SAVED: AttachmentType<Compound> = AttachmentType {
    namespace: "physblock",
    name: "trains",
    default: Compound::new,
    codec: Some(AttachmentCodec {
        encode: |c| Ok(c.clone()),
        decode: |c| Ok(c.clone()),
    }),
    copy_on_death: false,
    sync: false,
};
fn arr(p: IVec3) -> Tag {
    Tag::IntArray(p.to_array().to_vec())
}
fn uuid(u: u128) -> Tag {
    crate::stocklink::uuid_tag(u)
}
fn d(v: f64) -> Tag {
    Tag::Double(v.to_bits())
}
fn tag<'a>(c: &'a Compound, k: &str) -> Option<&'a Tag> {
    c.get(&k.into())
}
fn dist(c: &Compound, k: &str) -> Option<f64> {
    let Tag::Double(v) = tag(c, k)? else {
        return None;
    };
    let v = f64::from_bits(*v);
    v.is_finite().then_some(v)
}
fn getp(c: &Compound, k: &str) -> Option<IVec3> {
    p(tag(c, k)?)
}
fn p(t: &Tag) -> Option<IVec3> {
    let Tag::IntArray(v) = t else { return None };
    Some(IVec3::from_array(v.as_slice().try_into().ok()?))
}
fn num(c: &Compound, k: &str) -> Option<u128> {
    crate::stocklink::uuid_from(tag(c, k))
}
fn comp(t: &Tag) -> Option<&Compound> {
    let Tag::Compound(c) = t else { return None };
    Some(c)
}
fn rows<'a>(c: &'a Compound, k: &str, max: usize) -> Option<&'a [Tag]> {
    let Tag::List(v) = tag(c, k)? else {
        return None;
    };
    (v.len() <= max).then_some(v.as_slice())
}
fn coords(c: &Compound, k: &str, max: usize) -> Option<Vec<IVec3>> {
    rows(c, k, max)?.iter().map(p).collect()
}
fn ax(a: &Axle) -> Tag {
    let mut c = Compound::new();
    for (k, v) in [
        ("Graph", uuid(a.pos.graph)),
        ("A", Tag::IntArray(a.pos.nodes[0].to_vec())),
        ("B", Tag::IntArray(a.pos.nodes[1].to_vec())),
        ("Distance", d(a.pos.distance)),
        ("Contact", tvec(a.contact)),
        ("Tangent", tvec(a.tangent)),
    ] {
        c.insert(k.into(), v);
    }
    Tag::Compound(c)
}
fn axle(t: &Tag) -> Option<Axle> {
    let c = comp(t)?;
    let distance = dist(c, "Distance")?;
    if !(0.0..=512.).contains(&distance) {
        return None;
    }
    let pos = EdgePosition {
        graph: num(c, "Graph")?,
        nodes: [getp(c, "A")?.to_array(), getp(c, "B")?.to_array()],
        distance,
    };
    let contact = vec3(tag(c, "Contact"))?;
    let tangent = vec3(tag(c, "Tangent"))?;
    if !(0.99..=1.01).contains(&tangent.length_squared())
        // Ось может стоять во втором измерении: его точки сдвинуты по x (`network::convert`).
        || contact.x.abs() > 100_000_000. || contact.with_x(0.).abs().max_element() > 32_000_000.
    {
        return None;
    }
    Some(Axle {
        pos,
        contact,
        tangent,
    })
}
fn car(c: &Carriage) -> Tag {
    let mut r = Compound::new();
    for (k, v) in [
        ("Plot", arr(c.plot)),
        (
            "Cells",
            Tag::List(c.cells.iter().map(|&p| arr(p)).collect()),
        ),
        ("Added", Tag::List(c.added.iter().map(|&p| arr(p)).collect())),
        (
            "Bogeys",
            Tag::List(c.bogeys.iter().map(|&p| arr(p)).collect()),
        ),
        ("Wheels", Tag::List(c.axles.iter().map(ax).collect())),
        (
            "Glue",
            Tag::List(
                c.glue
                    .iter()
                    .map(|p| Tag::List(p.iter().map(|&a| arr(a)).collect()))
                    .collect(),
            ),
        ),
        ("Origin", tvec(c.origin)),
        ("Travel", d(c.travel)),
        (
            "Rotation",
            Tag::List(c.rotation.to_array().into_iter().map(d).collect()),
        ),
    ] {
        r.insert(k.into(), v);
    }
    if let Some((lo,hi)) = c.leased {
        r.insert("Leased".into(),Tag::List(vec![arr(lo),arr(hi)]));
    }
    if c.away.is_some() {
        r.insert("Away".into(), Tag::Byte(1));
    }
    if c.hop > 0 {
        r.insert("Hop".into(), Tag::Int(c.hop as i32));
    }
    if let Some(t) = &c.transit {
        r.insert("Transit".into(), t.rows.as_ref().clone());
    }
    Tag::Compound(r)
}
fn read_car(t: &Tag) -> Option<Carriage> {
    let c = comp(t)?;
    let plot = getp(c, "Plot")?;
    if !plot::in_area(plot.x, plot.z) || plot.abs().max_element() > 29_000_000 {
        return None;
    }
    let cells = coords(c, "Cells", MAX_TRAIN_BLOCKS)?;
    let bogeys = coords(c, "Bogeys", 2)?;
    let added = if tag(c, "Added").is_some() { coords(c,"Added",MAX_TRAIN_BLOCKS)? } else { vec![] };
    let leased = match tag(c,"Leased") {
        None => None,
        Some(Tag::List(v)) => {
            let [lo,hi] = v.as_slice() else { return None };
            Some((p(lo)?,p(hi)?))
        },
        _ => return None,
    };
    let axles: Vec<_> = rows(c, "Wheels", 4)?
        .iter()
        .map(axle)
        .collect::<Option<_>>()?;
    if bogeys.is_empty() || axles.len() != 2 * bogeys.len() || !super::cells::valid(&cells,&added,&bogeys,leased) {
        return None;
    }
    let origin = vec3(tag(c, "Origin"))?;
    if origin.abs().max_element() > 32_000_000. {
        return None;
    }
    let [
        Tag::Double(x),
        Tag::Double(y),
        Tag::Double(z),
        Tag::Double(w),
    ] = rows(c, "Rotation", 4)?
    else {
        return None;
    };
    let rotation = DQuat::from_xyzw(
        f64::from_bits(*x),
        f64::from_bits(*y),
        f64::from_bits(*z),
        f64::from_bits(*w),
    );
    if !(0.99..=1.01).contains(&rotation.length_squared()) {
        return None;
    }
    let glue = rows(c, "Glue", MAX_TRAIN_BLOCKS)?
        .iter()
        .map(|t| {
            let Tag::List(v) = t else { return None };
            let [a, b] = v.as_slice() else { return None };
            Some([p(a)?, p(b)?])
        })
        .collect::<Option<_>>()?;
    Some(Carriage {
        plot,
        cells,
        added,
        leased,
        bogeys,
        axles,
        origin,
        rotation: rotation.normalize(),
        body: None,
        hop: if let Some(&Tag::Int(n)) = tag(c, "Hop") { n as u32 } else { 0 },
        away: matches!(tag(c, "Away"), Some(Tag::Byte(1))).then(Default::default),
        transit: match tag(c, "Transit") {
            None => None,
            Some(t @ Tag::List(v)) if v.len() <= MAX_TRAIN_BLOCKS => Some(transfer::Transit {
                rows: std::sync::Arc::new(t.clone()),
                installed: false,
                check: true,
            }),
            _ => return None,
        },
        travel: dist(c, "Travel").unwrap_or(0.),
        glue,
    })
}
fn train(t: &Train) -> Tag {
    let mut c = Compound::new();
    for (k, v) in [
        ("Id", uuid(t.id)),
        ("Owner", uuid(t.owner)),
        ("Name", Tag::String(t.name.as_str().into())),
        ("Front", arr(t.front)),
        ("Carriages", Tag::List(t.cars.iter().map(car).collect())),
        ("Speed", d(t.speed)),
        ("Throttle", d(t.throttle)),
        ("Fuel", Tag::Int(t.fuel)),
        ("Epoch", Tag::Int(t.epoch as i32)),
        ("Derailed", Tag::Byte(t.derailed as i8)),
        ("Crashed", Tag::Byte(t.crashed as i8)),
        ("DoubleEnded", Tag::Byte(t.double_ended as i8)),
    ] {
        c.insert(k.into(), v);
    }
    c.insert(
        "Trail".into(),
        Tag::List(t.trail.iter().map(|n| Tag::IntArray(n.concat())).collect()),
    );
    c.insert(
        "WheelGaps".into(),
        Tag::List(t.gaps.iter().map(|&gap| d(gap)).collect()),
    );
    if let Some(s) = t.station {
        c.insert("Station".into(), uuid(s));
    }
    // A momentary held Space is not a durable navigation authorization.
    if let Some(s) = t.destination.filter(|_|t.manual_dock.is_none()) {
        c.insert("Destination".into(), uuid(s));
        if let Some((_,p))=t.progress.filter(|(id,_)|*id==s) {
            c.insert("DistanceToDestination".into(), d(p.remaining));
            c.insert("DistanceStartedAt".into(), d(p.started));
        }
        if t.arrival.armed == Some(s) { c.insert("AnnounceArrival".into(),Tag::Byte(1)); }
    }
    Tag::Compound(c)
}
fn read_train(t: &Tag) -> Option<Train> {
    let c = comp(t)?;
    let Tag::String(name) = tag(c, "Name")? else {
        return None;
    };
    let front = getp(c, "Front")?;
    if front.length_squared() != 1 || front.y != 0 {
        return None;
    }
    let cars: Vec<_> = rows(c, "Carriages", 128)?
        .iter()
        .map(read_car)
        .collect::<Option<_>>()?;
    if cars.is_empty() || cars.iter().map(|c| c.cells.len()).sum::<usize>() > 128 * MAX_TRAIN_BLOCKS
    {
        return None;
    }
    let speed = dist(c, "Speed")?;
    let throttle = dist(c, "Throttle")?;
    if speed.abs() > 100. || !(0.05..=1.).contains(&throttle) {
        return None;
    }
    let count = cars.iter().map(|c| c.axles.len()).sum::<usize>();
    let gaps = match tag(c, "WheelGaps") {
        Some(Tag::List(v)) if v.len() + 1 == count => v
            .iter()
            .map(|x| {
                let Tag::Double(n) = x else {
                    return None;
                };
                let n = f64::from_bits(*n);
                (n > 0. && n <= 128.).then_some(n)
            })
            .collect::<Option<_>>()?,
        Some(Tag::List(v)) if v.is_empty() => vec![],
        None => relocate::infer_gaps(&cars).unwrap_or_default(),
        _ => return None,
    };
    Some(Train {
        gaps,
        id: num(c, "Id")?,
        owner: num(c, "Owner")?,
        name: name.to_string_lossy().chars().take(25).collect(),
        front,
        cars,
        speed,
        speed_before_stall: None,
        throttle,
        station: num(c, "Station"),
        destination: num(c, "Destination"),
        progress: num(c,"Destination").zip(dist(c,"DistanceToDestination").zip(dist(c,"DistanceStartedAt")))
            .filter(|(_, (remaining,started))|*remaining>=0. && *started>=0.)
            .map(|(id,(remaining,started))|(id,RouteProgress{remaining,started})),
        manual_dock: None,
        look_ahead: None,
        route: vec![],
        trail: rows(c, "Trail", 256)
            .map(|ts| {
                ts.iter()
                    .filter_map(|t| {
                        let Tag::IntArray(v) = t else { return None };
                        let [a, b, c, d, e, f] = v.as_slice() else {
                            return None;
                        };
                        Some([[*a, *b, *c], [*d, *e, *f]])
                    })
                    .collect()
            })
            .unwrap_or_default(),
        backwards: false,
        derailed: matches!(tag(c, "Derailed"), Some(Tag::Byte(1))),
        crashed: matches!(tag(c, "Crashed"), Some(Tag::Byte(1))),
        double_ended: matches!(tag(c, "DoubleEnded"), Some(Tag::Byte(1))),
        driver: None,
        horn: None,
        arrival: arrival::Arrival::armed(
            if matches!(tag(c, "AnnounceArrival"), Some(Tag::Byte(1))) {
                num(c, "Destination")
            } else {
                None
            },
        ),
        conductor: false,
        conductor_sides: [false; 2],
        seated: vec![],
        fuel: match tag(c, "Fuel") {
            Some(Tag::Int(x)) => x.clamp(&0, &100_000).to_owned(),
            _ => 0,
        },
        passengers: 0,
        cargo: vec![],
        guest: Default::default(),
        epoch: match tag(c, "Epoch") {
            Some(Tag::Int(n)) => *n as u32,
            _ => 0,
        },
    })
}
pub(super) fn encode(table: &BTreeMap<u128, Train>) -> Compound {
    let mut c = Compound::new();
    c.insert("Version".into(), Tag::Int(1));
    c.insert(
        "Trains".into(),
        Tag::List(table.values().map(train).collect()),
    );
    c
}
pub(super) fn decode(c: &Compound) -> Option<BTreeMap<u128, Train>> {
    if !matches!(tag(c, "Version"), Some(Tag::Int(1))) {
        return None;
    }
    let mut m = BTreeMap::new();
    let mut seen = HashSet::new();
    for t in rows(c, "Trains", MAX_TRAINS)? {
        let t = read_train(t)?;
        for car in &t.cars {
            if !seen.insert((car.away.is_some(), plot::slot_of(car.plot))) {
                return None;
            }
        }
        if m.insert(t.id, t).is_some() {
            return None;
        }
    }
    Some(m)
}
fn encode_level(l: &LevelTrains) -> Compound {
    let mut c = encode(&l.trains);
    let mut handed = l.handed.clone();
    handed.extend(l.recovered.iter().map(|(&id, t)| (id, t.clone())));
    if !handed.is_empty() {
        c.insert("Handed".into(), Tag::Compound(encode(&handed)));
    }
    if l.visited {
        c.insert("Visited".into(), Tag::Byte(1));
    }
    c
}
pub(super) fn store(h: &mut dyn ServerHost, dim: &str) -> bool {
    let Some(c) = db()
        .get(dim)
        .filter(|l| l.loaded && !l.failed)
        .map(encode_level)
    else {
        return false;
    };
    if SAVED.set(h, Holder::Level, c).is_err() {
        return false;
    }
    if let Some(l) = db().get_mut(dim) {
        l.saved_dirty = false;
    }
    true
}
type Level = (BTreeMap<u128, Train>, BTreeMap<u128, Train>, bool);
fn decode_level(c: &Compound) -> Option<Level> {
    let handed = match tag(c, "Handed") {
        Some(Tag::Compound(n)) => decode(n)?,
        None => BTreeMap::new(),
        _ => return None,
    };
    Some((decode(c)?, handed, matches!(tag(c, "Visited"), Some(Tag::Byte(1)))))
}
pub(super) fn load(h: &mut dyn ServerHost, dim: &str) -> bool {
    if let Some(l) = db().get(dim).filter(|l| l.loaded || l.failed) {
        return l.loaded;
    }
    let w = match SAVED.get_existing(h, Holder::Level) {
        Ok(None) => Some((BTreeMap::new(), BTreeMap::new(), false)),
        Ok(Some(c)) => decode_level(&c),
        Err(_) => return false,
    };
    let ok = w.is_some();
    let mut table = db();
    let t = table.entry(dim.into()).or_default();
    t.failed = !ok;
    t.loaded = ok;
    if let Some((trains, recovered, visited)) = w {
        t.trains = trains;
        t.recovered = recovered;
        t.visited = visited;
    }
    ok
}

#[cfg(test)]
mod prediction_tests {
    use super::*;
    #[test]
    fn carriages_beyond_a_portal_survive_reload_with_their_blocks() {
        let (_, mut t) = super::super::tests::fixtures();
        t.epoch = 3;
        t.cars[0].plot = IVec3::new(plot::X0 + 8, 100, plot::Z0 + 8);
        t.cars[0].away = Some(Default::default());
        t.cars[0].axles[0].contact.x = 67_108_900.;
        t.cars[0].transit = Some(transfer::Transit {
            rows: std::sync::Arc::new(Tag::List(vec![Tag::Int(1)])), installed: true, check: false,
        });
        let mut handed = t.clone();
        handed.id += 1;
        let l = LevelTrains {
            trains: BTreeMap::from([(t.id, t.clone())]),
            handed: BTreeMap::from([(handed.id, handed.clone())]),
            visited: true,
            ..Default::default()
        };
        let (trains, back, visited) = decode_level(&encode_level(&l)).unwrap();
        assert!(visited && back.contains_key(&handed.id));
        let r = &trains[&t.id];
        assert_eq!((r.epoch, r.cars[0].axles[0].contact.x), (3, 67_108_900.));
        let x = r.cars[0].transit.as_ref().unwrap();
        assert!(r.cars[0].away.is_some() && !x.installed && x.check && *x.rows == Tag::List(vec![Tag::Int(1)]));
        // Старая запись без новых полей.
        assert!(decode_level(&encode(&BTreeMap::from([(t.id, t)]))).is_some_and(|l| l.1.is_empty() && !l.2));
    }
    #[test]
    fn target_bound_distances_survive_reload_without_requiring_new_fields_in_old_saves() {
        let (_,mut t)=super::super::tests::fixtures();
        t.progress=Some((91,RouteProgress{remaining:42.,started:165.}));
        let raw=train(&t);
        let restored=read_train(&raw).unwrap();
        let (target,progress)=restored.progress.unwrap();
        assert_eq!((target,progress.remaining,progress.started),(91,42.,165.));
        let Tag::Compound(mut c)=raw else{panic!()};
        c.remove(&"DistanceStartedAt".into());
        assert!(read_train(&Tag::Compound(c.clone())).unwrap().progress.is_none());
        c.insert("DistanceStartedAt".into(),d(f64::INFINITY));
        assert!(read_train(&Tag::Compound(c)).unwrap().progress.is_none());
        t.destination=Some(93);
        assert!(read_train(&train(&t)).unwrap().progress.is_none());
    }
}
