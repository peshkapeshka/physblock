//! `trainphysics`: a carriage is an ordinary physics body that Create's rails lead. `StationAssembly` puts it on the
//! track, `SableTrainDriver.driveConstraintGlued` moves it in each physics step, `RailSnap` sets it back on the rail
//! after the step, `disassembleSableTrain` takes it apart. Not here yet: drive, brakes, leaning, couplers, rerailing.

use super::ADDON;
use crate::physics::{Scene, SABLE_MASS};
use crate::railway::network::EdgePosition;
use crate::railway::rails::{self, Rails, Span};
use crate::railway::train::Berth;
use crate::{cfg, contraption, create, kinetics, plot, transport, Settle, State};
use mod_api::serde_json::{self, json, Value};
use mod_api::{LevelRef, PlayerRef, ServerHost};
use rapier3d_f64::glamx::{DMat3, DQuat, DVec3, IVec3};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

/// `SableTrainDriver.MAX_SUBSTEP_SLIDE`, blocks.
const MAX_SLIDE: f64 = 2.0;
/// `SPEED_GAIN_LIMIT`, blocks per second squared.
const GAIN: f64 = 12.0;
/// `RailGlue.MAX_GLUE_STEP`, radians.
const MAX_TURN: f64 = 0.15;
/// `RailSnap.UNREALIZED_SLIDE_TOLERANCE`
const UNREALIZED: f64 = 0.02;
/// `TrainBrakes`
const BRAKE_DECEL: f64 = 60.0;
const ROLLING_WEIGHT: [f64; 2] = [0.25, 4.0];
const SLOPE_RELIEF_SPEED: f64 = 0.05;
/// `TrainStations.STATION_PARK_RADIUS` and the grace of a train that stands there.
const PARK_RADIUS: f64 = 3.0;
const PARK_GRACE: f64 = 4.0;
/// Blocks per second.
const STANDING: f64 = 0.05;
/// `SableTrainSpawner.GRID_ALIGN_TOLERANCE`, degrees.
const GRID_TOLERANCE: f64 = 1.5;

#[derive(Clone)]
struct Car {
    id: u128,
    dim: String,
    /// Where the hidden blocks of its body begin: that stays the same when the world is loaded again.
    plot: IVec3,
    name: String,
    /// On the body, from the rear one to the front one.
    bogeys: Vec<IVec3>,
    /// `None`: off the rails.
    rails: Option<Rails>,
    /// `RailCarriage.referenceForward`: the direction of the rail when it was assembled.
    forward: DVec3,
    /// `RailSnap.glueAnchorLocal`: the point of the body that stays on the rail.
    anchor: DVec3,
    /// Blocks per second.
    speed: f64,
    travel: f64,
    station: Option<u128>,
    /// Rolled since it stands at the station.
    strayed: f64,

    body: Option<u64>,
    /// The last rotation the joint was given (`LAST_GLUE_Q`).
    turn: Option<DQuat>,
    slide: f64,
    /// `BUFFER_HELD`: it stands at the end of the track, in this direction.
    held: f64,
    shown: Vec<DVec3>,
}

struct Request {
    dim: String,
    player: PlayerRef,
    at: IVec3,
    apart: bool,
}

#[derive(Default)]
struct Trains {
    file: Option<PathBuf>,
    cars: Vec<Car>,
    requests: Vec<Request>,
}

static TRAINS: Mutex<Trains> = Mutex::new(Trains { file: None, cars: Vec::new(), requests: Vec::new() });

fn trains() -> MutexGuard<'static, Trains> {
    TRAINS.lock().unwrap_or_else(|e| e.into_inner())
}

/// `RailCarriage.basis`: columns right, up, forward.
fn facing(forward: DVec3) -> DQuat {
    let right = DVec3::Y.cross(forward).try_normalize().unwrap_or(DVec3::X);
    DQuat::from_mat3(&DMat3::from_cols(right, forward.cross(right), forward))
}

/// `RailCarriage.orientationTo`
fn orientation(rest: DVec3, now: DVec3) -> DQuat {
    (facing(now) * facing(rest).inverse()).normalize()
}

/// `RailGlue.basisQuaternion`: X along the rail.
fn rail_basis(tangent: DVec3) -> DQuat {
    let lateral = tangent.cross(DVec3::Y).try_normalize().unwrap_or(DVec3::Z);
    DQuat::from_mat3(&DMat3::from_cols(tangent, lateral.cross(tangent), lateral))
}

/// `RailGlue.limitGlueRotation`
fn limit_turn(last: Option<DQuat>, target: DQuat) -> DQuat {
    let Some(last) = last else { return target };
    let angle = last.angle_between(target);
    if angle <= MAX_TURN { target } else { last.slerp(target, MAX_TURN / angle).normalize() }
}

/// `readBackSpeed`: how fast the carriage may be when it is found to roll at `measured`.
fn read_back(previous: f64, measured: f64, dt: f64) -> f64 {
    let from = if measured * previous < 0.0 { 0.0 } else { previous };
    let gain = GAIN * dt;
    if measured.abs() - from.abs() <= gain { measured } else { measured.signum() * (from.abs() + gain) }
}

/// `TrainBrakes.rollingScale` × `BRAKE_DECEL`, for a carriage without drive; `mass` in kpg.
fn rolling_decel(mass: f64) -> f64 {
    let weight = if mass > 0.0 { mass / cfg::LOCO_REFERENCE_MASS.wide() } else { 1.0 };
    (cfg::LOCO_ROLLING_RESISTANCE.wide() * weight.clamp(ROLLING_WEIGHT[0], ROLLING_WEIGHT[1])).min(BRAKE_DECEL)
}

impl Car {
    fn target(&self) -> Option<(DVec3, DVec3, DQuat)> {
        let (point, tangent) = self.rails.as_ref()?.reference()?;
        Some((point, tangent, orientation(self.forward, tangent)))
    }

    fn derail(&mut self, scene: &mut Scene) {
        if let Some(b) = self.body {
            scene.rail_release(b);
            scene.wake(b);
        }
        self.rails = None;
        self.station = None;
        self.speed = 0.0;
        self.slide = 0.0;
        self.held = 0.0;
        self.turn = None;
    }

    /// `driveConstraintGlued`, without drive.
    fn before(&mut self, scene: &mut Scene, dt: f64) {
        self.slide = 0.0;
        let Some(id) = self.body.filter(|b| !scene.is_sleeping(*b)) else { return };
        let Some((_, tangent, _)) = self.target() else { return };
        let mass = scene.mass(id);
        let com = |s: &Scene| s.pose(id).map_or(DVec3::ZERO, |p| p.com_world());
        let measured = scene.linvel(id).dot(tangent);
        self.speed = read_back(self.speed, measured, dt);
        if self.speed != measured {
            let at = com(scene);
            scene.apply_impulse(id, tangent * (mass * (self.speed - measured)), at);
        }
        let slide = (self.speed * dt).clamp(-MAX_SLIDE, MAX_SLIDE);
        let Some(r) = self.rails.as_mut() else { return };
        let ended = r.advance(slide);
        self.travel += slide;
        self.strayed += slide;
        self.slide = slide;
        if !ended {
            if slide != 0.0 {
                self.held = 0.0;
            }
        } else if self.held == 0.0 {
            if cfg::LOCO_DERAIL_AT_END.get() && self.speed.abs() >= cfg::LOCO_BUFFER_SPEED.wide() {
                self.derail(scene);
                return;
            }
            self.held = slide.signum();
        }
        let Some((point, tangent, turn)) = self.target() else { return };
        let turn = limit_turn(self.turn, turn);
        self.turn = Some(turn);
        scene.rail_hold(id, point, rail_basis(tangent), self.anchor, turn);

        let at = com(scene);
        let along = scene.linvel(id).dot(tangent);
        let decel = rolling_decel(mass / SABLE_MASS).min(along.abs() / dt);
        if along.abs() >= 1e-6 {
            scene.apply_impulse(id, tangent * (-mass * decel * dt * along.signum()), at);
        }
        // `relieveSlopeGravity`: a slope does not set a standing carriage rolling.
        let pull = -scene.gravity() * tangent.y;
        if pull.abs() >= 1e-6 && scene.linvel(id).dot(tangent) * pull <= SLOPE_RELIEF_SPEED {
            scene.apply_impulse(id, tangent * (-mass * pull * dt), at);
        }
    }

    /// `RailSnap.snapToRail`
    fn after(&mut self, scene: &mut Scene, dt: f64) {
        let Some(id) = self.body.filter(|b| !scene.is_sleeping(*b)) else { return };
        let Some((_, tangent, _)) = self.target() else { return };
        let v = scene.linvel(id);
        // `retractUnrealizedSlide`: something stood in the way.
        let missing = (self.slide - v.dot(tangent) * dt) * self.slide.signum();
        if self.slide.abs() >= 1e-6 && missing > UNREALIZED && let Some(r) = self.rails.as_mut() {
            let back = -self.slide.signum() * missing.min(self.slide.abs());
            r.advance(back);
            self.travel += back;
        }
        let (Some((point, tangent, turn)), Some(pose)) = (self.target(), scene.pose(id)) else { return };
        let mut along = v.dot(tangent);
        if self.held != 0.0 && along * self.held > 0.0 {
            along = 0.0;
        }
        let origin = point - turn * self.anchor;
        let still = along.abs() < 1e-3 && (v - tangent * along).length() < 1e-3 && scene.angvel(id).length() < 1e-3;
        // Left alone, it can fall asleep.
        if still && origin.distance(pose.origin) < 1e-4 && turn.angle_between(pose.rotation) < 1e-4 {
            return;
        }
        scene.set_pose(id, origin, turn);
        scene.set_velocity(id, tangent * along, DVec3::ZERO);
    }

    fn save(&self) -> Value {
        let point = |p: &EdgePosition| json!([format!("{:x}", p.graph), p.nodes[0], p.nodes[1], p.distance]);
        let spans: Vec<Value> = self.rails.iter().flat_map(|r| &r.spans).map(|s| json!([point(&s.lead), point(&s.trail)])).collect();
        json!({
            "id": format!("{:x}", self.id), "dimension": self.dim, "plot": self.plot.to_array(), "name": self.name,
            "bogeys": self.bogeys.iter().map(|b| b.to_array()).collect::<Vec<_>>(),
            "rails": spans, "gaps": self.rails.as_ref().map(|r| r.gaps.clone()).unwrap_or_default(),
            "forward": self.forward.to_array(), "anchor": self.anchor.to_array(), "speed": self.speed,
            "station": self.station.map(|s| format!("{s:x}")), "strayed": self.strayed,
            "shown": self.shown.iter().map(|b| b.to_array()).collect::<Vec<_>>(),
        })
    }

    /// The rails of the world have to be there already.
    fn read(v: &Value) -> Option<Car> {
        let id = |v: &Value| u128::from_str_radix(v.as_str()?, 16).ok();
        let cell = |v: &Value| serde_json::from_value::<[i32; 3]>(v.clone()).ok();
        let vec = |v: &Value| serde_json::from_value::<[f64; 3]>(v.clone()).ok().map(DVec3::from_array);
        let point = |v: &Value| Some(EdgePosition { graph: id(&v[0])?, nodes: [cell(&v[1])?, cell(&v[2])?], distance: v[3].as_f64()? });
        let dim = v["dimension"].as_str()?.to_owned();
        let spans = v["rails"].as_array()?.iter().map(|s| Some(Span { lead: point(&s[0])?, trail: point(&s[1])? })).collect::<Option<Vec<_>>>()?;
        let gaps = v["gaps"].as_array()?.iter().filter_map(Value::as_f64).collect();
        let rails = if spans.is_empty() { None } else { Rails::restore(&dim, spans, gaps) };
        Some(Car {
            id: id(&v["id"])?,
            plot: IVec3::from_array(cell(&v["plot"])?),
            name: v["name"].as_str().unwrap_or_default().to_owned(),
            bogeys: v["bogeys"].as_array()?.iter().filter_map(cell).map(IVec3::from_array).collect(),
            rails,
            forward: vec(&v["forward"])?,
            anchor: vec(&v["anchor"])?,
            speed: v["speed"].as_f64().unwrap_or_default(),
            travel: 0.0,
            station: id(&v["station"]),
            strayed: v["strayed"].as_f64().unwrap_or_default(),
            body: None,
            turn: None,
            slide: 0.0,
            held: 0.0,
            shown: v["shown"].as_array().map(|s| s.iter().filter_map(vec).collect()).unwrap_or_default(),
            dim,
        })
    }
}

// ───────────────────────── physics ─────────────────────────

pub(crate) fn before(scene: &mut Scene, dim: &str, dt: f64) {
    for c in trains().cars.iter_mut().filter(|c| c.dim == dim) {
        c.before(scene, dt);
    }
}

pub(crate) fn after(scene: &mut Scene, dim: &str, dt: f64) {
    for c in trains().cars.iter_mut().filter(|c| c.dim == dim) {
        c.after(scene, dt);
    }
}

// ───────────────────────── world ─────────────────────────

pub(crate) fn clear() {
    *trains() = Trains::default();
}

pub(crate) fn save() {
    let t = trains();
    let Some(file) = &t.file else { return };
    if t.cars.is_empty() && !file.exists() {
        return;
    }
    let text = Value::Array(t.cars.iter().map(Car::save).collect()).to_string();
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let tmp = file.with_extension("tmp");
    if std::fs::write(&tmp, text).is_ok() {
        let _ = std::fs::rename(&tmp, file);
    }
}

/// The carriages of the world that is open.
fn load(t: &mut Trains, dir: Option<PathBuf>) {
    let file = dir.map(|d| d.join("physblock").join("loconautics_trains.json"));
    if t.file == file {
        return;
    }
    t.cars.clear();
    if let Some(text) = file.as_ref().and_then(|f| std::fs::read_to_string(f).ok())
        && let Ok(Value::Array(rows)) = serde_json::from_str(&text)
    {
        t.cars = rows.iter().filter_map(Car::read).collect();
    }
    t.file = file;
}

/// A body got other hidden blocks, or lost a part to a new body.
fn moved(dim: &str, map: &std::collections::HashMap<[i32; 3], [i32; 3]>) {
    for c in trains().cars.iter_mut().filter(|c| c.dim == dim) {
        let new = c.bogeys.iter().find_map(|b| Some(IVec3::from_array(*map.get(&(c.plot + *b).to_array())?) - *b));
        if let Some(new) = new {
            c.plot = new;
        }
    }
}

pub(super) fn register() {
    crate::api::bodies::on_moved(moved);
}

pub(crate) fn request(dim: &str, player: PlayerRef, at: IVec3, apart: bool) {
    if ADDON.on() {
        trains().requests.push(Request { dim: dim.to_owned(), player, at, apart });
    }
}

pub(crate) fn run(host: &mut dyn ServerHost, st: &mut State, level: LevelRef) {
    let dim = host.dimension().to_owned();
    let mut t = trains();
    load(&mut t, host.world_dir());
    let wanted: Vec<Request> = t.requests.extract_if(.., |r| r.dim == dim).collect();
    drop(t);
    for r in wanted {
        if r.apart {
            apart(host, st, &dim, level, &r);
        } else {
            assemble(host, st, &dim, level, &r);
        }
    }
    let mut t = trains();
    let world = st.world(&dim);
    t.cars.retain_mut(|c| {
        if c.dim != dim {
            return true;
        }
        let found = world.subs.iter().find(|(_, s)| s.plot == Some(c.plot));
        let was = c.body;
        c.body = found.map(|(id, _)| *id);
        let Some((&id, sub)) = found else {
            // Far away, or gone.
            return was.is_none() || plot::is_taken(&c.dim, c.plot);
        };
        if sub.plot_ready {
            let stays: Vec<bool> = c.bogeys.iter().map(|b| {
                sub.visuals.iter().find(|v| v.local == *b).is_some_and(|v| host.block_state_string(v.state).is_some_and(|s| rails::is_bogey(&s)))
            }).collect();
            if stays.contains(&false) {
                if let Some(r) = &mut c.rails {
                    r.keep(&stays);
                }
                let mut stay = stays.iter();
                c.bogeys.retain(|_| stay.next() == Some(&true));
                if c.bogeys.is_empty() {
                    world.scene.rail_release(id);
                    return false;
                }
                c.anchor = anchor(&c.bogeys);
                c.turn = None;
            }
        }
        if c.rails.as_mut().is_some_and(|r| r.refresh(&dim).is_none()) {
            c.derail(&mut world.scene);
        }
        if let Some(r) = &c.rails {
            let back = world.scene.pose(id).map_or(DQuat::IDENTITY, |p| p.rotation).inverse();
            c.shown = r.headings().into_iter().map(|h| back * h).collect();
            let stands = c.speed.abs() < STANDING;
            if c.station.is_some_and(|_| c.strayed.abs() > PARK_GRACE) {
                c.station = None;
            }
            if c.station.is_none() && stands && c.strayed != 0.0 {
                c.station = crate::railway::network::station_targets(&dim).into_iter().map(|s| s.id).find(|s| r.off_mark(&dim, *s).is_some_and(|d| d <= PARK_RADIUS));
                c.strayed = 0.0;
            }
        }
        true
    });
}

/// `RailSnap.glueAnchorLocal`: the middle of the bogeys, at the height of the rail below them.
fn anchor(bogeys: &[IVec3]) -> DVec3 {
    let (a, b) = (bogeys[0].as_dvec3(), bogeys[bogeys.len() - 1].as_dvec3());
    (a + b) / 2.0 + DVec3::new(0.5, -1.0, 0.5)
}

// ───────────────────────── station ─────────────────────────

/// `StationAssembly.assembleFromStation`: each group of connected blocks with a bogey becomes a carriage of its own.
fn assemble(host: &mut dyn ServerHost, st: &mut State, dim: &str, level: LevelRef, r: &Request) {
    if r.player.may_build(&*host) != Some(true) {
        return;
    }
    if !cfg::LOCO_SABLE_TRAINS.get() {
        return rails::refuse(host, level, r.at, -1, "disabled", vec![]);
    }
    let line = match rails::line(&*host, level, r.at) {
        Ok(line) => line,
        Err(key) => return rails::refuse(host, level, r.at, -1, key, vec![]),
    };
    let glue = create::glue_boxes(&*host, dim);
    let forward = line.dir.as_dvec3();
    let mut have: HashSet<IVec3> = HashSet::new();
    let mut plans = Vec::new();
    for (n, main) in line.bogeys.iter().enumerate() {
        if have.contains(main) {
            continue;
        }
        let search = contraption::Search { host: &*host, level, glue: &glue, running: &|_| false, loose: false, steady: crate::stabil::NONE };
        let (cells, used) = match search.collect(&[*main], &mut HashSet::new(), None) {
            Ok(found) => found,
            Err(e) => return rails::refuse_search(host, level, r.at, plans.len() + 1, &e),
        };
        let cells: Vec<IVec3> = cells.into_iter().filter(|c| !have.contains(c)).collect();
        have.extend(&cells);
        let mut bogeys: Vec<IVec3> = cells.iter().copied().filter(|c| rails::is_bogey(&transport::state_at(&*host, level, *c))).collect();
        bogeys.sort_by_key(|b| (*b).dot(line.dir));
        let most = cfg::LOCO_MAX_BOGEYS.get();
        if bogeys.len() > most as usize {
            return rails::refuse(host, level, r.at, n as i32 + 1, "too_many_bogeys", vec![most.to_string()]);
        }
        let below: Vec<IVec3> = bogeys.iter().map(|b| *b - IVec3::Y).collect();
        let Some(track) = Rails::seat(dim, &below, forward) else {
            return rails::refuse(host, level, r.at, n as i32 + 1, "no_rail", vec![]);
        };
        plans.push((cells, used, bogeys, track));
    }
    let mut cars = Vec::new();
    for (cells, used, bogeys, track) in plans {
        let (made, _) = st.assemble_one(host, dim, &cells);
        let Some(body) = st.last_made.first().copied().filter(|_| made > 0) else { continue };
        let world = st.world(dim);
        let Some(min) = world.scene.pose(body).map(|p| p.origin.round().as_ivec3()) else { continue };
        let Some(sub) = world.subs.get_mut(&body) else { continue };
        sub.bearing_glue = used.iter().map(|b| b.shift(-min)).collect();
        let Some(plot) = sub.plot else { continue };
        for b in used {
            create::remove_glue(host, dim, b);
        }
        let bogeys: Vec<IVec3> = bogeys.iter().map(|b| *b - min).collect();
        cars.push(Car {
            id: crate::stocklink::random_uuid(),
            dim: dim.to_owned(),
            plot,
            name: String::new(),
            anchor: anchor(&bogeys),
            bogeys,
            shown: track.headings(),
            rails: Some(track),
            forward,
            speed: 0.0,
            travel: 0.0,
            station: Some(line.stop),
            strayed: 0.0,
            body: Some(body),
            turn: None,
            slide: 0.0,
            held: 0.0,
        });
    }
    if cars.is_empty() {
        return rails::refuse(host, level, r.at, -1, "no_bogeys", vec![]);
    }
    let name = rails::assembled(host, level, r.at);
    let name = if name.is_empty() { crate::railway::train::UNNAMED.to_owned() } else { name };
    for c in &mut cars {
        c.name.clone_from(&name);
    }
    trains().cars.extend(cars);
}

/// Does one of the carriages stand at this station?
pub(crate) fn parked(dim: &str, stop: u128) -> bool {
    trains().cars.iter().any(|c| c.dim == dim && c.station == Some(stop))
}

/// Level and square to the grid (`isGridAligned`).
fn aligned(turn: DQuat) -> bool {
    Scene::snapped_rotation(turn).1.to_degrees() < GRID_TOLERANCE
}

/// What the stations show of the carriages that stand there.
pub(crate) fn berths(dim: &str) -> Vec<(u128, Berth)> {
    let t = trains();
    t.cars.iter().filter(|c| c.dim == dim).filter_map(|c| {
        let stop = c.station?;
        let (first, last) = (c.bogeys.first()?, c.bogeys.last()?);
        Some((stop, Berth {
            id: c.id,
            name: c.name.clone(),
            present: true,
            can_disassemble: c.speed.abs() < STANDING && c.body.is_some() && c.turn.is_none_or(aligned),
            spacing: vec![(*last - *first).abs().element_sum()],
            ..Default::default()
        }))
    }).collect()
}

/// For `/physblock trains`.
pub(crate) fn inspect(dim: &str) -> String {
    let t = trains();
    t.cars.iter().filter(|c| c.dim == dim).map(|c| {
        let at = c.rails.as_ref().and_then(Rails::reference).map_or("off the rails".to_owned(), |(p, d)| format!("at {:.2} {:.2} {:.2} heading {:.2} {:.2} {:.2}", p.x, p.y, p.z, d.x, d.y, d.z));
        format!("; {} {at}, {:.2} b/s, station {}, body {:?}", c.name, c.speed, c.station.is_some(), c.body)
    }).collect()
}

/// `TrainEditPacket` for a carriage.
pub(crate) fn rename(id: u128, name: &str) {
    if let Some(c) = trains().cars.iter_mut().find(|c| c.id == id) {
        name.clone_into(&mut c.name);
    }
}

/// `SableTrainSpawner.disassembleFromStation`
fn apart(host: &mut dyn ServerHost, st: &mut State, dim: &str, level: LevelRef, r: &Request) {
    if r.player.may_build(&*host) != Some(true) {
        return;
    }
    let stop = rails::stop_id(&*host, level, r.at);
    let found = trains().cars.iter().find(|c| c.dim == dim && stop.is_some() && c.station == stop && c.speed.abs() < STANDING).cloned();
    let Some(c) = found else { return };
    let Some(id) = c.body else { return };
    let world = st.world(dim);
    if !world.scene.pose(id).is_some_and(|p| aligned(p.rotation)) {
        let _ = r.player.action_bar(host, mod_api::Text::literal("the train has to be level and square to the grid to disassemble"));
        return;
    }
    if crate::settle_body(host, dim, world, id, Settle::Overwrite) {
        world.scene.rail_release(id);
        trains().cars.retain(|o| o.id != c.id);
        rails::remember_name(host, level, r.at, &c.name);
    }
}

// ───────────────────────── view ─────────────────────────

/// `updateBogeyYaw`, `animateBogeyWheels`: the client draws the bogeys along the rail.
pub(crate) fn show(host: &mut dyn ServerHost, p: PlayerRef, dim: &str, body: u64, tick: u64, new: bool) {
    let sent = {
        let t = trains();
        let Some(c) = t.cars.iter().find(|c| c.body == Some(body) && c.dim == dim) else { return };
        // The client forgets a train it hears nothing of.
        if !new && !tick.is_multiple_of(if c.speed == 0.0 { 16 } else { 2 }) {
            return;
        }
        let rows: Vec<(IVec3, DVec3)> = c.bogeys.iter().enumerate().map(|(i, b)| (c.plot + *b, c.shown.get(i).copied().unwrap_or(c.forward))).collect();
        (c.id, c.plot, rows, c.travel, c.speed * crate::DT)
    };
    let (id, base, rows, travel, speed) = sent;
    let Some(level) = p.entity().level(&*host) else { return };
    let rows: Vec<(IVec3, DVec3, bool)> = rows.into_iter().map(|(at, f)| (at - base, f, rails::is_large(&transport::state_at(&*host, level, at)))).collect();
    crate::railway::train::visual::send_loose(host, p, dim, body, id, &rows, travel, speed);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_body_turns_with_the_rail_and_keeps_its_top_up() {
        assert!(orientation(DVec3::X, DVec3::X).angle_between(DQuat::IDENTITY) < 1e-6);
        let q = orientation(DVec3::X, DVec3::Z);
        assert!((q * DVec3::X).distance(DVec3::Z) < 1e-9 && (q * DVec3::Y).distance(DVec3::Y) < 1e-9);
        let up = DVec3::new(1.0, 1.0, 0.0).normalize();
        let q = orientation(DVec3::X, up);
        assert!((q * DVec3::X).distance(up) < 1e-9 && (q * DVec3::Y).y > 0.7);
        let b = rail_basis(up);
        assert!((b * DVec3::X).distance(up) < 1e-9 && (b * DVec3::Y).y > 0.7);
    }

    #[test]
    fn a_carriage_is_read_as_it_was_written() {
        let c = Car {
            id: u128::MAX - 5, dim: "minecraft:overworld".into(), plot: IVec3::new(7, -3, 9), name: "A".into(),
            bogeys: vec![IVec3::X, IVec3::Z], rails: None, forward: DVec3::NEG_X, anchor: DVec3::new(0.5, -1.0, 3.5), speed: -2.5, travel: 0.0,
            station: Some(u128::MAX), strayed: 1.0, body: None, turn: None, slide: 0.0, held: 0.0, shown: vec![DVec3::X, DVec3::Z],
        };
        let text = c.save().to_string();
        let r = Car::read(&serde_json::from_str(&text).unwrap()).unwrap();
        assert_eq!(r.save(), c.save());
        assert_eq!((r.id, r.plot, r.station, r.bogeys), (c.id, c.plot, c.station, c.bogeys));
    }

    #[test]
    fn a_push_is_taken_over_only_as_fast_as_the_original_allows() {
        let dt = 0.0125;
        assert_eq!(read_back(1.0, 1.1, dt), 1.1);
        assert_eq!(read_back(1.0, 9.0, dt), 1.0 + 12.0 * dt);
        assert_eq!(read_back(1.0, -9.0, dt), -12.0 * dt);
        assert_eq!(read_back(5.0, 0.0, dt), 0.0);
    }

    #[test]
    fn a_carriage_rolls_out_slower_the_lighter_it_is() {
        assert!((rolling_decel(400.0) - 0.6).abs() < 1e-6);
        assert!((rolling_decel(10.0) - 0.15).abs() < 1e-6);
        assert!((rolling_decel(1e6) - 2.4).abs() < 1e-6);
    }
}
