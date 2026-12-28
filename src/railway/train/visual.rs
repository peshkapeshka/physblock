//! Create (MIT): StandardBogeyRenderer, CarriageBogey.updateAngles,
//! BogeyStyle.render, CarriageContraptionVisual, SlidingDoorRenderer,
//! ControlsRenderer. Draw released partial models from the
//! original jar on Horizon's body pose and real axle directions.
use super::*;
use mod_api::{
    LightCoords, LightLayer, ModelInstance, Overlay, PayloadCodec, ToClient, WorldDrawContext,
};
use rapier3d_f64::glamx::{DMat3, DMat4};
use std::sync::Arc;
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub(crate) struct BogeyVisual {
    x: i32,
    y: i32,
    z: i32,
    fx: f64,
    fy: f64,
    fz: f64,
    travel_deg: f32,
    delta_deg: f32,
    large: bool,
}
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
struct DriverLever {
    lease: i64,
    x: i32,
    y: i32,
    z: i32,
    speed: f32,
}
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
struct Offset {
    x: f32,
    y: f32,
    z: f32,
}
/// Срез вагона порталом: отсюда летят фиолетовые кубики.
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
struct PortalCut {
    x: f64,
    y: f64,
    z: f64,
    speed: f32,
    cells: Vec<Offset>,
}
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub(crate) struct TrainVisual {
    dim: String,
    body: i64,
    bogeys: Vec<BogeyVisual>,
    driver: Option<DriverLever>,
    cut: Option<PortalCut>,
    derailed: bool,
    /// Whose carriage this is and which one: for the sounds.
    train: i64,
    car: i32,
    stalled: bool,
    /// How far its last bogey is from the first one of the next carriage; 0 if not known.
    spacing: f32,
}
pub(crate) static PACKET: OnceLock<ToClient<TrainVisual>> = OnceLock::new();
#[derive(Default)]
struct Render {
    dim: String,
    tick: u64,
    trains: HashMap<u64, (u64, Vec<BogeyVisual>, Option<DriverLever>)>,
    levers: HashMap<(u64, IVec3), Levers>,
    doors: HashMap<(u64, IVec3), (f32, f32, u64)>,
    cuts: HashMap<u64, (u64, PortalCut)>,
    derailed: HashSet<u64>,
    /// Whose carriage a body is, which one, and the spacing behind it.
    cars: HashMap<u64, (i64, i32, f32)>,
}
static RENDER: LazyLock<Mutex<Render>> = LazyLock::new(Default::default);
pub(crate) fn clear() {
    *RENDER.lock().unwrap() = Render::default();
}
pub(crate) fn receive(m: TrainVisual) {
    let mut r = RENDER.lock().unwrap();
    if m.dim != r.dim {
        *r = Render {
            dim: m.dim,
            ..Render::default()
        };
    }
    let t = r.tick;
    match m.cut {
        Some(c) => r.cuts.insert(m.body as u64, (t, c)),
        None => r.cuts.remove(&(m.body as u64)),
    };
    if m.derailed {
        r.derailed.insert(m.body as u64);
    } else {
        r.derailed.remove(&(m.body as u64));
    }
    let cells = m.bogeys.iter().map(|b| IVec3::new(b.x, b.y, b.z)).collect();
    r.cars.insert(m.body as u64, (m.train, m.car, m.spacing));
    super::noise::seen(m.body as u64, m.train, m.car, m.stalled, cells);
    r.trains.insert(m.body as u64, (t, m.bogeys, m.driver));
}
/// Вагон сошедшего поезда (`TrainRelocator.addToTooltip`).
pub(crate) fn derailed(body: u64) -> bool {
    let r = RENDER.lock().unwrap();
    r.derailed.contains(&body) && r.trains.contains_key(&body)
}
pub(crate) fn send(
    h: &mut dyn ServerHost,
    p: PlayerRef,
    dim: &str,
    body: u64,
    id: u128,
    // Номер и поворот вагона образа; у настоящего тела вагон находит номер тела.
    ghost: Option<(usize, DQuat)>,
    clip: Option<halves::Clip>,
    state: &dyn Fn(IVec3) -> Option<BlockState>,
) {
    let Some(tok) = PACKET.get() else { return };
    let source = {
        let table = db();
        let Some((t, home)) = transfer::find(&table, dim, id) else {
            return;
        };
        let found = match ghost {
            Some((i, _)) => t.cars.get(i).map(|c| (i, c)),
            None => t.cars.iter().enumerate().find(|(_, c)| c.body_in(home) == Some(body)),
        };
        let Some((i, c)) = found else {
            return;
        };
        (
            t.derailed,
            t.speed_before_stall.is_some(),
            spacing_behind(t, i),
            i,
            t.speed,
            ghost.map_or(c.rotation, |g| g.1),
            c.bogeys.clone(),
            c.axles.clone(),
            c.travel,
            -t.front.as_dvec3(),
            t.driver
                .filter(|d| d.away != home && d.car == i && d.received && !t.derailed && controls::peer(*d, p))
                .map(|d| DriverLever {
                    lease: d.lease,
                    x: d.control.x,
                    y: d.control.y,
                    z: d.control.z,
                    speed: (t.speed * if d.reverse { -1. } else { 1. }).clamp(-0.5, 0.5) as f32,
                }),
        )
    };
    let (derailed, stalled, spacing, i, speed, rot, bogeys, axles, travel, forward, driver) = source;
    let mut out = vec![];
    for (&cell, axis) in bogeys.iter().zip(axles.chunks_exact(2)) {
        let Some(block) = state(cell).filter(|_| !clip.is_some_and(|c| c.hidden(cell))) else {
            continue;
        };
        let large = block_id(h, block) == station::LARGE;
        let r = if large { 12.5 / 16. } else { 6.5 / 16. };
        // Оси по разные стороны портала: их точки в разных измерениях.
        let f = if network::home_at(axis[0].contact) == network::home_at(axis[1].contact) {
            rot.inverse() * (axis[0].contact - axis[1].contact).normalize_or_zero()
        } else {
            forward
        };
        out.push(BogeyVisual {
            x: cell.x,
            y: cell.y,
            z: cell.z,
            fx: f.x,
            fy: f.y,
            fz: f.z,
            travel_deg: (-travel / r).to_degrees().rem_euclid(360.) as f32,
            delta_deg: (-speed / r).to_degrees() as f32,
            large,
        });
    }
    let cut = halves::slice(dim, id, i).map(|s| PortalCut {
        x: s.gate.x,
        y: s.gate.y,
        z: s.gate.z,
        speed: s.speed as f32,
        cells: s.cells.iter().map(|c| Offset { x: c.x as f32, y: c.y as f32, z: c.z as f32 }).collect(),
    });
    let _ = tok.send(
        h,
        p,
        &TrainVisual {
            dim: dim.into(),
            body: body as i64,
            bogeys: out,
            driver,
            cut,
            derailed,
            train: id as i64,
            car: i as i32,
            stalled,
            spacing,
        },
    );
}
/// The bogeys of a Loconautics carriage: cell, direction on the body and size. `travel` is what it rolled, `speed` per tick.
pub(crate) fn send_loose(h: &mut dyn ServerHost, p: PlayerRef, dim: &str, body: u64, train: u128, bogeys: &[(IVec3, DVec3, bool)], travel: f64, speed: f64) {
    let Some(tok) = PACKET.get() else { return };
    let bogeys = bogeys.iter().map(|&(c, f, large)| {
        let r = if large { 12.5 / 16. } else { 6.5 / 16. };
        BogeyVisual {
            x: c.x,
            y: c.y,
            z: c.z,
            fx: f.x,
            fy: f.y,
            fz: f.z,
            travel_deg: (-travel / r).to_degrees().rem_euclid(360.) as f32,
            delta_deg: (-speed / r).to_degrees() as f32,
            large,
        }
    }).collect();
    let m = TrainVisual {
        dim: dim.into(), body: body as i64, bogeys, driver: None, cut: None, derailed: false, train: train as i64, car: 0, stalled: false, spacing: 0.,
    };
    let _ = tok.send(h, p, &m);
}
/// `Train.carriageSpacing`: from the middle of the last bogey of carriage `i` to that of the next one.
fn spacing_behind(t: &Train, i: usize) -> f32 {
    let last: usize = t.cars[..=i].iter().map(|c| c.axles.len()).sum();
    // `gaps[last - 1]` lies between the two carriages, the ones beside it between the axles of a bogey.
    if i + 1 >= t.cars.len() || last < 2 {
        return 0.;
    }
    t.gaps.get(last - 2..=last).map_or(0., |g| (g[0] / 2. + g[1] + g[2] / 2.) as f32)
}
/// `CarriageContraptionEntity.spawnPortalParticles`.
pub(crate) fn portal_particles(h: &mut dyn ClientHost) {
    let cuts: Vec<PortalCut> = {
        let mut r = RENDER.lock().unwrap();
        let tick = r.tick;
        r.cuts.retain(|_, c| tick.saturating_sub(c.0) <= 3);
        r.cuts.values().map(|c| c.1.clone()).collect()
    };
    for c in cuts {
        let pivot = DVec3::new(c.x, c.y + 1.5, c.z);
        let along_x = (pivot.x - pivot.x.round()).abs() < 1e-5;
        let middle = c.cells.iter().map(|o| f64::from(o.y)).sum::<f64>() / c.cells.len() as f64;
        let emitter = pivot + DVec3::Y * middle;
        let size = (c.cells.len() as f64 * (4. - f64::from(c.speed) * 4.).clamp(0., 4.)) as usize;
        for o in &c.cells {
            if size != 0 && crate::fx::rand() * size as f64 >= 1. {
                continue;
            }
            let v = pivot + DVec3::new(o.x.into(), o.y.into(), o.z.into());
            let turn = DQuat::from_axis_angle(if along_x { DVec3::X } else { DVec3::Z }, crate::fx::rand() * std::f64::consts::TAU);
            let spread = DVec3::new(crate::fx::rand(), crate::fx::rand(), crate::fx::rand()) * 0.5 - 0.25;
            let m = turn * ((v - emitter).normalize_or_zero() * 0.325) + spread;
            crate::railway::portal::train_cube(h, v, m);
        }
    }
}
pub(crate) fn tick(h: &dyn ClientHost) {
    let driver = controls::client_lease();
    let mut r = RENDER.lock().unwrap();
    r.tick = r.tick.wrapping_add(1);
    let tick = r.tick;
    r.trains
        .retain(|_, (n, _, _)| tick.saturating_sub(*n) <= 32);
    let Render { cars, trains, .. } = &mut *r;
    cars.retain(|b, _| trains.contains_key(b));
    let active = driver.and_then(|(lease, bits)| {
        r.trains.iter().find_map(|(&body, (_, _, d))| {
            let c = d
                .as_ref()
                .filter(|c| c.lease == lease && c.speed.is_finite())?;
            let p = IVec3::new(c.x, c.y, c.z);
            let steer = u8::from(bits & controls::RIGHT != 0) as f64
                - u8::from(bits & controls::LEFT != 0) as f64;
            Some(((body, p), [f64::from(c.speed), steer]))
        })
    });
    if let Some((k, _)) = active {
        r.levers.entry(k).or_default();
    }
    r.levers.retain(|&k, v| {
        let target = active.filter(|(at, _)| *at == k).map(|(_, t)| t);
        v.advance(target);
        target.is_some() || v.frame[0] > 0.0001
    });
    let ids: Vec<_> = r.trains.keys().copied().collect();
    for id in ids {
        for (p, s) in crate::client::rail_model_cells(id) {
            if crate::sliding_doors::is_door(block_of(&s)) && prop(&s, "half") == Some("lower") {
                let want = prop(&s, "open") == Some("true");
                let e =
                    r.doors
                        .entry((id, p))
                        .or_insert((want as u8 as f32, want as u8 as f32, tick));
                // Catnip settled() compares the previous frame as well as the
                // target: the click occurs one tick after reaching zero.
                if e.0.abs() >= 1e-5
                    && e.1.abs() < 1e-5
                    && !want
                    && let Some(l) = h.local_player().and_then(|p| p.entity().level(h))
                    && let Some(pose) = crate::client::frame_pose(id, 1.)
                {
                    let _ = h.play_local_sound(
                        &mod_api::SoundPlay::at(
                            "minecraft:block.iron_door.close",
                            SoundSource::Blocks,
                            pose.to_world(p.as_dvec3() + 0.5).to_array(),
                        )
                        .with_volume(0.125),
                        0,
                    );
                    let _ = l;
                }
                e.0 = e.1;
                e.1 = (e.1 + if want { 0.15 } else { -0.15 }).clamp(0., 1.);
                e.2 = tick;
            }
        }
    }
    r.doors.retain(|_, v| tick.saturating_sub(v.2) < 4);
}
fn rotation(axis: DVec3, deg: f64) -> DMat4 {
    DMat4::from_quat(DQuat::from_axis_angle(axis, deg.to_radians()))
}
fn offset(v: [f64; 3]) -> DMat4 {
    DMat4::from_translation(v.into())
}
fn pivot(axis: DVec3, deg: f64, point: [f64; 3]) -> DMat4 {
    offset(point) * rotation(axis, deg) * offset(point.map(|x| -x))
}
fn light(h: &dyn Host, l: LevelRef, p: DVec3) -> LightCoords {
    let p = p.floor().as_ivec3().to_array();
    LightCoords::new(
        l.brightness(h, LightLayer::Block, p).unwrap_or(0) as u8,
        l.brightness(h, LightLayer::Sky, p).unwrap_or(15) as u8,
    )
    .unwrap_or(LightCoords::FULL_BRIGHT)
}
fn instance(pose: &BodyPose, p: IVec3, m: DMat4, l: LightCoords) -> ModelInstance {
    let loc = pose.to_world(p.as_dvec3());
    let m = DMat4::from_quat(pose.rotation) * m;
    let a = m.to_cols_array();
    let row = [
        a[0], a[4], a[8], a[12], a[1], a[5], a[9], a[13], a[2], a[6], a[10], a[14],
    ]
    .map(|x| x as f32);
    ModelInstance::new(loc.to_array(), row, 0xffffffff, l, Overlay::NONE)
}
type Batches = HashMap<String, Vec<ModelInstance>>;
fn add(b: &mut Batches, name: &str, pose: &BodyPose, p: IVec3, m: DMat4, l: LightCoords) {
    b.entry(name.into())
        .or_default()
        .push(instance(pose, p, m, l));
}
/// Both Create rendering paths lower the model after applying bogey pitch.
/// The body origin, captured blocks and wheel tracking remain exactly where
/// they were; the following correction is solely for authored partial models.
pub(crate) const BOGEY_MODEL_DROP: f64 = 1.5 + 1. / 128.;
fn bogey_model_pose(orient: DQuat) -> DMat4 {
    offset([0.5; 3]) * DMat4::from_quat(orient) * offset([0., -BOGEY_MODEL_DROP, 0.])
}

fn bogey(b: &mut Batches, pose: &BodyPose, p: IVec3, v: &BogeyVisual, angle: f64, l: LightCoords) {
    let forward = DVec3::new(v.fx, v.fy, v.fz).normalize_or_zero();
    let right = forward.cross(DVec3::Y).normalize_or_zero();
    // Standard bogey local +Z points towards the rear. Rail-plane orientation
    // follows the two physical wheels under this bogey independently of the body.
    let f = -forward;
    let r = right;
    let up = f.cross(r).normalize_or_zero();
    let orient = if f.length_squared() > 0.9 && r.length_squared() > 0.9 {
        DQuat::from_mat3(&DMat3::from_cols(r, up, f))
    } else {
        DQuat::IDENTITY
    };
    let m = bogey_model_pose(orient);
    let shrink = DMat4::from_scale(DVec3::splat(511. / 512.));
    let mut part = |id, at, rot| {
        let name = format!("physblock:block/train_visual/{id}");
        add(b, &name, pose, p, m * offset(at) * rot, l);
    };
    for z in [0., -1.] {
        part(
            "shaft",
            [-0.5, 0.25, z],
            pivot(DVec3::Z, angle, [0.5; 3]) * pivot(DVec3::X, 90., [0.5; 3]),
        );
    }
    if v.large {
        for z in [0.5, -1.5] {
            part(
                "shaft",
                [-0.5, 0.25, z],
                pivot(DVec3::X, angle, [0.5; 3]) * pivot(DVec3::Z, 90., [0.5; 3]),
            );
        }
        for id in ["bogey_drive", "bogey_drive_belt"] {
            part(id, [0.; 3], shrink);
        }
        part(
            "bogey_drive_piston",
            [0., 0., 0.25 * angle.to_radians().sin()],
            DMat4::IDENTITY,
        );
        part("bogey_drive_wheel", [0., 1., 0.], rotation(DVec3::X, angle));
        part(
            "bogey_drive_wheel_pin",
            [0., 1., 0.],
            rotation(DVec3::X, angle) * offset([0., 0.25, 0.]) * rotation(DVec3::X, -angle),
        );
    } else {
        part("bogey_frame", [0.; 3], shrink);
        for z in [1., -1.] {
            part("bogey_wheel", [0., 0.75, z], rotation(DVec3::X, angle));
        }
    }
}
/// `StandardBogeyBlock.getConnectorAnchorOffset`, from the middle of the bogey's floor.
const CONNECTOR: DVec3 = DVec3::new(0., 7. / 32., 1.);

/// `updateCouplingAnchor`: both ends of a bogey, in the world.
fn connectors(pose: &BodyPose, v: &BogeyVisual) -> [DVec3; 2] {
    let forward = DVec3::new(v.fx, v.fy, v.fz).normalize_or_zero();
    let up = forward.cross(DVec3::Y).normalize_or_zero().cross(forward).normalize_or(DVec3::Y);
    let floor = DVec3::new(v.x.into(), v.y.into(), v.z.into()) + DVec3::new(0.5, 0., 0.5);
    [1., -1.].map(|s| pose.to_world(floor + up * CONNECTOR.y + forward * CONNECTOR.z * s))
}

/// `CarriageCouplingRenderer`: a head at each end and the cable between them.
fn coupling(b: &mut Batches, from: DVec3, to: DVec3, spacing: f64, l: [LightCoords; 2]) {
    const MARGIN: f64 = 3. / 16.;
    let d = to - from;
    let yaw = d.z.atan2(d.x).to_degrees() + 90.;
    let pitch = d.y.atan2(d.x.hypot(d.z)).to_degrees();
    let there = rotation(DVec3::Y, -yaw) * rotation(DVec3::X, pitch);
    let back = rotation(DVec3::Y, 180. - yaw) * rotation(DVec3::X, -pitch);
    let mut put = |name: &str, at: DVec3, m: DMat4, l| {
        let a = m.to_cols_array();
        let row = [a[0], a[4], a[8], a[12], a[1], a[5], a[9], a[13], a[2], a[6], a[10], a[14]].map(|x| x as f32);
        b.entry(format!("create:block/track/bogey/{name}")).or_default().push(ModelInstance::new(at.to_array(), row, 0xffffffff, l, Overlay::NONE));
    };
    put("coupling_head", from, there, l[0]);
    let (count, stretch) = cable(d.length(), spacing);
    for j in 0..count {
        let m = back * offset([0., 0., MARGIN + 2. / 16.]) * DMat4::from_scale(DVec3::new(1., 1., stretch)) * offset([0., 0., f64::from(j) / 4.]);
        put("coupling_cable", from, m, l[0]);
    }
    put("coupling_head", to, back, l[1]);
}

/// How many pieces the cable has, and how much each is stretched.
fn cable(length: f64, spacing: f64) -> (u32, f64) {
    let free = length - 6. / 16.;
    let rest = if spacing > 0. { spacing - 6. / 16. - 2. * CONNECTOR.z } else { free };
    let count = (rest * 4.).round().clamp(0., 256.) as u32;
    (count, if count == 0 { 1. } else { free * 4. / f64::from(count) })
}

/// The couplings of all trains that are shown.
fn couplings(h: &dyn ClientHost, l: LevelRef, b: &mut Batches, r: &Render, camera: DVec3, pt: f64) {
    let mut order: Vec<_> = r.cars.iter().map(|(&body, &(train, car, gap))| (train, car, body, gap)).collect();
    order.sort_unstable_by_key(|c| (c.0, c.1, c.2));
    for w in order.windows(2) {
        let ((train, car, one, gap), (other, next, two, _)) = (w[0], w[1]);
        if train != other || next != car + 1 {
            continue;
        }
        let ends = |body: u64| -> Option<Vec<DVec3>> {
            let pose = crate::client::frame_pose(body, pt)?;
            Some(r.trains.get(&body)?.1.iter().flat_map(|v| connectors(&pose, v)).collect())
        };
        let (Some(a), Some(z)) = (ends(one), ends(two)) else { continue };
        // The ends that face each other are the nearest ones.
        let Some((from, to)) = a.iter().flat_map(|&p| z.iter().map(move |&q| (p, q))).min_by(|x, y| x.0.distance_squared(x.1).total_cmp(&y.0.distance_squared(y.1))) else { continue };
        if from.distance(camera) > 64. || from.distance(to) > 64. {
            continue;
        }
        coupling(b, from, to, gap.into(), [light(h, l, from), light(h, l, to)]);
    }
}

fn doors(b: &mut Batches, pose: &BodyPose, p: IVec3, s: &str, v: f64, l: LightCoords) {
    if prop(s, "visible") == Some("true") && v <= 0. {
        return;
    }
    let Some(id) = block_of(s).strip_prefix("create:") else {
        return;
    };
    let Some(f) = transport::facing_vec(s) else {
        return;
    };
    let cw = IVec3::new(-f.z, 0, f.x);
    let right = prop(s, "hinge") == Some("right");
    let shift = f.as_dvec3() * (v * 10.).clamp(0., 1.) / 32.;
    let eased = v * v;
    if matches!(id, "andesite_door" | "copper_door") {
        for left in [true, false] {
            let sign = if right { -1. } else { 1. };
            let mut m = DMat4::from_translation(shift - DVec3::Y / 512.)
                * pivot(
                    DVec3::Y,
                    f64::from(transport::horizontal_angle(cw)),
                    [0.5; 3],
                );
            if right {
                m *= offset([0., 0., 1.]);
            }
            m *= rotation(DVec3::Y, 91. * sign * eased);
            if !left {
                m *= offset([0., 0., sign / 2.]) * rotation(DVec3::Y, -181. * sign * eased);
            }
            if right {
                m *= offset([0., 0., -0.5]);
            }
            let side = if left ^ right { "left" } else { "right" };
            add(
                b,
                &format!("physblock:block/train_visual/{id}_fold_{side}"),
                pose,
                p,
                m,
                l,
            );
        }
    } else {
        let side = cw.as_dvec3() * if right { -1. } else { 1. };
        let yaw = match (f.x, f.z) {
            (1, 0) => 0.,
            (0, 1) => 90.,
            (-1, 0) => 180.,
            _ => 270.,
        };
        for (part, y) in [("bottom", 0.), ("top", 1. - 1. / 512.)] {
            let m = DMat4::from_translation(shift - side * eased * 13. / 16. + DVec3::Y * y)
                * pivot(DVec3::Y, -yaw, [0.5; 3]);
            add(
                b,
                &format!("physblock:block/train_visual/{id}_block_{part}"),
                pose,
                p,
                m,
                l,
            );
        }
    }
}
#[derive(Default)]
struct Levers {
    prev: [f64; 3],
    frame: [f64; 3],
}
impl Levers {
    fn advance(&mut self, target: Option<[f64; 2]>) {
        self.prev = self.frame;
        let on = if target.is_some() { 1. } else { 0. };
        self.frame[0] += (on - self.frame[0]) * 0.2;
        if let Some([speed, steer]) = target {
            self.frame[1] += (speed - self.frame[1]) * 0.2;
            self.frame[2] += (steer - self.frame[2]) * 0.2;
        }
    }
    fn interpolate(&self, t: f64) -> [f64; 3] {
        std::array::from_fn(|i| self.prev[i] + (self.frame[i] - self.prev[i]) * t)
    }
}
fn lever_angle(first: bool, speed: f64, steer: f64) -> f64 {
    (if first {
        speed * 70. - 25.
    } else {
        steer * 15.
    })
    .clamp(-45., 45.)
}
fn control_parts(b: &mut Batches, pose: &BodyPose, p: IVec3, s: &str, v: [f64; 3], l: LightCoords) {
    let Some(f) = transport::facing_vec(s) else {
        return;
    };
    let angle = 180. + f64::from(transport::horizontal_angle(f));
    let [equip, speed, steer] = v;
    add(
        b,
        "create:block/controls/train/cover",
        pose,
        p,
        pivot(DVec3::Y, angle, [0.5; 3]),
        l,
    );
    let raise = -0.15 + 0.2 * equip * equip;
    for first in [true, false] {
        let inclination = lever_angle(first, speed, steer);
        let transform = offset([0.5; 3])
            * rotation(DVec3::Y, angle)
            * offset([0., 0.25, 0.25])
            * rotation(DVec3::X, inclination - 45.)
            * offset([0., raise, 0.])
            * rotation(DVec3::X, 45.)
            * offset([-0.5; 3])
            * offset([if first { 0. } else { 6. / 16. }, -6. / 16., -3. / 16.]);
        add(
            b,
            "create:block/controls/train/lever",
            pose,
            p,
            transform,
            l,
        );
    }
}
#[cfg(test)]
mod lever_tests {
    use super::*;
    #[test]
    fn raising_levers_uses_real_signed_speed_and_the_original_angles() {
        assert_eq!(lever_angle(true, -0.5, 0.), -45.);
        assert_eq!(lever_angle(true, 0.5, 0.), 10.);
        assert_eq!(lever_angle(false, 0., 1.), 15.);
        let mut a = Levers::default();
        a.advance(Some([0.5, -1.]));
        assert_eq!(a.frame, [0.2, 0.1, -0.2]);
        a.advance(None);
        assert_eq!(a.interpolate(0.5), [0.18, 0.1, -0.2]);
    }
}

pub(crate) fn render(h: &dyn ClientHost, d: &mut dyn WorldDrawContext, camera: [f64; 3], pt: f32) {
    let Some(l) = h.local_player().and_then(|p| p.entity().level(h)) else {
        return;
    };
    let camera = DVec3::from_array(camera);
    let r = RENDER.lock().unwrap();
    let mut b = Batches::new();
    let mut count = 0;
    for (&id, (at, axles, _)) in &r.trains {
        let Some(pose) = crate::client::frame_pose(id, f64::from(pt)) else {
            continue;
        };
        if pose.origin.distance_squared(camera) > 192. * 192. {
            continue;
        }
        let age = r.tick.saturating_sub(*at).min(6) as f64 + pt as f64;
        for v in axles {
            let p = IVec3::new(v.x, v.y, v.z);
            bogey(
                &mut b,
                &pose,
                p,
                v,
                v.travel_deg as f64 + age * v.delta_deg as f64,
                light(h, l, pose.to_world(p.as_dvec3() + 0.5)),
            );
            count += 11;
        }
        let model_cells: Vec<(IVec3, Arc<str>)> = crate::client::rail_model_cells(id);
        for (p, s) in model_cells {
            if count >= 4096 {
                break;
            }
            if crate::sliding_doors::is_door(block_of(&s)) && prop(&s, "half") == Some("lower") {
                let v = r
                    .doors
                    .get(&(id, p))
                    .map_or(0., |(a, b, _)| a + (b - a) * pt) as f64;
                doors(
                    &mut b,
                    &pose,
                    p,
                    &s,
                    v,
                    light(h, l, pose.to_world(p.as_dvec3() + 0.5)),
                );
                count += 2;
            } else if block_of(&s) == controls::ID {
                let v = r
                    .levers
                    .get(&(id, p))
                    .map_or([0.; 3], |a| a.interpolate(f64::from(pt)));
                control_parts(
                    &mut b,
                    &pose,
                    p,
                    &s,
                    v,
                    light(h, l, pose.to_world(p.as_dvec3() + 0.5)),
                );
                count += 3;
            }
        }
        if count >= 4096 {
            break;
        }
    }
    couplings(h, l, &mut b, &r, camera, f64::from(pt));
    drop(r);
    for (key, parts) in b {
        if let Some(m) = create::model_ref(&key) {
            let _ = d.draw_model_instances(m, &parts);
        }
    }
}

#[cfg(test)]
mod bogey_offset_tests {
    use super::*;
    #[test]
    fn a_coupling_reaches_from_head_to_head() {
        // Five blocks between the bogeys: three between the connectors.
        let (n, stretch) = cable(3., 5.);
        assert_eq!(n, 11);
        assert!((f64::from(n) * stretch / 4. - 2.625).abs() < 1e-9);
        let mut b = Batches::new();
        coupling(&mut b, DVec3::ZERO, DVec3::X * 3., 5., [LightCoords::FULL_BRIGHT; 2]);
        assert_eq!(b["create:block/track/bogey/coupling_head"].len(), 2);
        assert_eq!(b["create:block/track/bogey/coupling_cable"].len(), 11);
        let v = BogeyVisual { x: 2, y: 0, z: 0, fx: 1., fy: 0., fz: 0., travel_deg: 0., delta_deg: 0., large: false };
        let [front, back] = connectors(&BodyPose { origin: DVec3::ZERO, rotation: DQuat::IDENTITY, com_local: DVec3::ZERO }, &v);
        assert_eq!((front, back), (DVec3::new(3.5, 7. / 32., 0.5), DVec3::new(1.5, 7. / 32., 0.5)));
    }

    #[test]
    fn original_drop_is_in_bogey_local_y_not_world_y() {
        let anchor=DVec3::splat(0.5);
        let flat=bogey_model_pose(DQuat::IDENTITY);
        assert_eq!(flat.transform_point3(DVec3::ZERO),anchor-DVec3::Y*BOGEY_MODEL_DROP);
        let pitch=DQuat::from_rotation_x(25_f64.to_radians());
        let mixed=DQuat::from_rotation_y(73_f64.to_radians())*pitch;
        let wheel=DVec3::new(0.,0.75,1.);
        let raised=anchor+mixed*wheel;
        let corrected=bogey_model_pose(mixed).transform_point3(wheel);
        assert!(corrected.distance(raised-mixed*DVec3::Y*BOGEY_MODEL_DROP) < 1e-12);
        assert!(corrected.distance(raised-DVec3::Y*BOGEY_MODEL_DROP) > 0.5);
    }
}
