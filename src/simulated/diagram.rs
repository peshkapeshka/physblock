//! `DiagramItem`, `DiagramEntity`, its renderer and packets: a sheet that hangs on a block and, on a
//! contraption, shows the forces on it. The window is in diagram_ui.rs.
//!
//! The entity itself is moved through the world with its contraption; what it hangs on is kept as a
//! cell, on the contraption's plot if it has one.

use super::*;
use crate::blueprint::{self, Frame};
use crate::physics::ForceGroup;
use crate::plotent::Grid;
use mod_api::{AttachmentCodec, AttachmentType, Holder, HostTransaction, ItemPlace, ItemResource, PayloadCodec, PlayerRef, ToClient, ToServer};

pub(crate) const ID: &str = "simulated:contraption_diagram";
pub(crate) const MODELS: [&str; 3] = [
    "simulated:entity/contraption_diagram_small",
    "simulated:entity/contraption_diagram_medium",
    "simulated:entity/contraption_diagram_large",
];

/// `ForceGroups`: name, colour, shown on a new diagram.
pub(super) const GROUPS: [(ForceGroup, &str, u32, bool); 7] = [
    (ForceGroup::Gravity, "gravity", 0x21_6E55, false),
    (ForceGroup::Drag, "drag", 0x83_4F31, false),
    (ForceGroup::Levitation, "levitation", 0x73_4480, true),
    (ForceGroup::BalloonLift, "balloon_lift", 0xD2_643E, true),
    (ForceGroup::Propulsion, "propulsion", 0x5A_7C9F, true),
    (ForceGroup::Lift, "lift", 0x8C_B6C6, true),
    (ForceGroup::Magnetic, "magnetic_force", 0xE0_5343, false),
];

static DATA: AttachmentType<Compound> = AttachmentType {
    namespace: "physblock",
    name: "contraption_diagram",
    default: Compound::new,
    codec: Some(AttachmentCodec { encode: |c| Ok(c.clone()), decode: |c| Ok(c.clone()) }),
    copy_on_death: false,
    sync: true,
};

/// `DiagramConfig`. The part the note shows is in the contraption's own cells.
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct Config {
    /// By their number in [`GROUPS`], in the order they were switched on.
    pub groups: Vec<u8>,
    pub center_of_mass: bool,
    pub merge: bool,
    pub yaw: f64,
    pub pitch: f64,
    pub note: bool,
    pub note_yaw: f64,
    pub note_pitch: f64,
    pub scope: Vec<f64>,
}

impl Config {
    fn new(f: Frame) -> Self {
        // `updateFacingWithBoundingBox`.
        let (yaw, pitch) = if f.normal.y == 0 {
            (dir(f.normal), 0.0)
        } else {
            (180.0 + dir(f.up * f.normal.y), -90.0 * f64::from(f.normal.y))
        };
        let groups = (0..GROUPS.len() as u8).filter(|i| GROUPS[*i as usize].3).collect();
        Config { groups, center_of_mass: false, merge: false, yaw: -yaw, pitch, note: false, note_yaw: -yaw, note_pitch: pitch, scope: vec![0.0; 6] }
    }

    fn write(&self) -> Compound {
        let double = |v: f64| Tag::Double(v.to_bits());
        let groups = self.groups.iter().filter_map(|i| GROUPS.get(*i as usize)).map(|g| Tag::String(format!("sable:{}", g.1).as_str().into()));
        let note = [
            ("note_scope".into(), Tag::List(self.scope.iter().map(|v| double(*v)).collect())),
            ("note_yaw".into(), double(self.note_yaw)),
            ("note_pitch".into(), double(self.note_pitch)),
            ("note_active".into(), Tag::Byte(self.note.into())),
        ];
        Compound::from_iter([
            ("enabled_force_groups".into(), Tag::List(groups.collect())),
            ("display_center_of_mass".into(), Tag::Byte(self.center_of_mass.into())),
            ("merge_forces".into(), Tag::Byte(self.merge.into())),
            ("yaw".into(), double(self.yaw)),
            ("pitch".into(), double(self.pitch)),
            ("note".into(), Tag::Compound(Compound::from_iter(note))),
        ])
    }

    fn read(c: &Compound) -> Option<Self> {
        let double = |c: &Compound, k: &str| match c.get(&k.into()) {
            Some(Tag::Double(v)) => Some(f64::from_bits(*v)).filter(|v| v.is_finite()),
            _ => None,
        };
        let flag = |c: &Compound, k: &str| matches!(c.get(&k.into()), Some(Tag::Byte(1)));
        let Some(Tag::List(names)) = c.get(&"enabled_force_groups".into()) else { return None };
        let Some(Tag::Compound(note)) = c.get(&"note".into()) else { return None };
        let number = |t: &Tag| match t {
            Tag::String(s) => GROUPS.iter().position(|g| s.to_string().is_ok_and(|s| s.strip_prefix("sable:") == Some(g.1))).map(|i| i as u8),
            _ => None,
        };
        let scope = match note.get(&"note_scope".into()) {
            Some(Tag::List(l)) => l.iter().filter_map(|t| if let Tag::Double(v) = t { Some(f64::from_bits(*v)) } else { None }).collect(),
            _ => Vec::new(),
        };
        let out = Config {
            groups: names.iter().filter_map(number).collect(),
            center_of_mass: flag(c, "display_center_of_mass"),
            merge: flag(c, "merge_forces"),
            yaw: double(c, "yaw")?,
            pitch: double(c, "pitch")?,
            note: flag(note, "note_active"),
            note_yaw: double(note, "note_yaw")?,
            note_pitch: double(note, "note_pitch")?,
            scope,
        };
        out.sound().then_some(out)
    }

    /// Nothing a client could send to break the others.
    fn sound(&self) -> bool {
        let angles = [self.yaw, self.pitch, self.note_yaw, self.note_pitch];
        self.scope.len() == 6
            && self.groups.len() <= GROUPS.len()
            && self.groups.iter().all(|g| (*g as usize) < GROUPS.len())
            && angles.iter().chain(&self.scope).all(|v| v.is_finite() && v.abs() < 1e7)
    }
}

/// `toYRot` of a level direction.
fn dir(v: IVec3) -> f64 {
    match (v.x, v.z) {
        (0, 1) => 0.0,
        (-1, _) => 90.0,
        (0, _) => 180.0,
        _ => 270.0,
    }
}

const USE: u8 = 0;
const HIT: u8 = 1;
const SAVE: u8 = 2;
const ASK: u8 = 3;

/// `DiagramSaveConfigPacket`, `RequestDiagramDataPacket` and the clicks.
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct Act {
    pub entity: i32,
    pub kind: u8,
    pub config: Vec<Config>,
}

/// `DiagramOpenPacket` (with a config) and `DiagramDataPacket`.
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct Sheet {
    pub entity: i32,
    pub open: Vec<Config>,
    pub name: String,
    pub mass: f64,
    pub forces: Vec<Arrow>,
}

/// A `PointForce` in the contraption's own cells.
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct Arrow {
    pub group: u8,
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub fx: f64,
    pub fy: f64,
    pub fz: f64,
}

pub static SERVER: OnceLock<ToServer<Act>> = OnceLock::new();
pub static CLIENT: OnceLock<ToClient<Sheet>> = OnceLock::new();

// ───────────────────────── server ─────────────────────────

struct Live {
    dim: String,
    frame: Frame,
    /// How its contraption was turned last.
    turn: DQuat,
    changed: bool,
    ticks: u32,
    loose: bool,
}

#[derive(Default)]
struct Server {
    live: HashMap<u32, Live>,
    acts: Vec<(u128, Act)>,
    /// `queuedDiagramRecordings`: who waits for the forces on which contraption, for which sheet.
    tickets: Vec<(String, u64, u128, i32)>,
}

static STATE: LazyLock<Mutex<Server>> = LazyLock::new(Default::default);

fn server<R>(f: impl FnOnce(&mut Server) -> R) -> R {
    f(&mut STATE.lock().unwrap_or_else(|e| e.into_inner()))
}

pub(super) fn clear_server() {
    server(|s| *s = Server::default());
}

pub fn queue(player: u128, act: Act) {
    server(|s| {
        if s.acts.len() < 256 && s.acts.iter().filter(|a| a.0 == player).count() < 16 {
            s.acts.push((player, act));
        }
    });
}

/// What one can bump into in a cell, in the world's grid.
fn boxes(host: &dyn Host, level: LevelRef, p: IVec3) -> Vec<[f64; 6]> {
    let (a, e) = (p.as_dvec3(), 0.01);
    let mut all = level.collision_boxes(host, [a.x + e, a.y + e, a.z + e, a.x + 1.0 - e, a.y + 1.0 - e, a.z + 1.0 - e]).unwrap_or_default();
    for b in &mut all {
        for k in 0..3 {
            (b[k], b[k + 3]) = (b[k].max(a[k]), b[k + 3].min(a[k] + 1.0));
        }
    }
    all
}

/// `BlockState.isSolid`.
fn solid(host: &dyn Host, level: LevelRef, p: IVec3) -> bool {
    let boxes = boxes(host, level, p);
    if boxes.is_empty() {
        return false;
    }
    let size: Vec<f64> = (0..3)
        .map(|k| boxes.iter().map(|b| b[k + 3]).fold(f64::MIN, f64::max) - boxes.iter().map(|b| b[k]).fold(f64::MAX, f64::min))
        .collect();
    size.iter().sum::<f64>() / 3.0 >= 0.729_166_666_666_666_6 || size[1] >= 1.0
}

/// `DiagramEntity.survives` without the other hanging things; `None` where the world is not loaded.
fn holds(host: &dyn Host, level: LevelRef, f: Frame) -> Option<bool> {
    for p in f.cells() {
        let behind = p - f.normal;
        if !level.is_loaded(host, p.to_array()) || !level.is_loaded(host, behind.to_array()) {
            return None;
        }
        let free = boxes(host, level, p).is_empty();
        let center = || level.block_face_sturdy(host, behind.to_array(), blueprint::face(f.normal), mod_api::SupportType::Center).unwrap_or(false);
        let diode = || state_at(host, level, behind).is_some_and(|s| is_diode(kinetics::block_of(&s)) || matches!(kinetics::block_of(&s), "minecraft:repeater" | "minecraft:comparator"));
        if !free || !(center() || solid(host, level, behind) || diode()) {
            return Some(false);
        }
    }
    Some(true)
}

fn drop_item(host: &mut dyn ServerHost, level: LevelRef, e: mod_api::EntityRef, creative: bool) {
    server(|s| s.live.remove(&e.id()));
    let at = e.position(&*host);
    if !e.discard(host) || !crate::fx::rule(host, level, "entity_drops") {
        return;
    }
    let Some(at) = at else { return };
    let _ = level.play_sound(host, "minecraft:entity.painting.break", at, mod_api::SoundSource::Neutral, 1.0, 1.0);
    if !creative && let Some(s) = crate::sawing::stack_of(host, ID, 1) {
        let _ = level.spawn_item(host, at[0], at[1], at[2], s, 10);
    }
}

struct Item;

#[mod_api::horizon_part]
impl mod_api::ItemPart for Item {
    fn use_on(&self, host: HostSide, e: &mut mod_api::UseOnEvent<'_>) -> Option<InteractionResult> {
        let HostSide::Server(host) = host else { return Some(InteractionResult::Success) };
        let p = host.player(e.player)?;
        let level = p.level(host)?;
        let normal = IVec3::from_array(e.face);
        if !blueprint::valid_axis(normal) || p.may_build(host) != Some(true) {
            return Some(InteractionResult::Fail);
        }
        let anchor = IVec3::from_array(e.pos) + normal;
        let look = p.entity().rotation(host).map_or(IVec3::Z, |[yaw, _]| vec(horizontal_look(yaw)));
        let up = if normal.y == 0 { IVec3::Y } else { look * normal.y };
        let dim = level.dimension().id(host)?;
        let others: Vec<Frame> = server(|s| s.live.values().filter(|l| l.dim == dim).map(|l| l.frame).collect());
        let frame = (1..=3).rev().map(|n| Frame { anchor, normal, up, n }).find(|f| holds(host, level, *f) == Some(true) && !others.iter().any(|o| f.overlaps(*o)));
        let Some(frame) = frame else { return Some(InteractionResult::Consume) };
        let at = Grid::at(host, level, anchor).world(frame.base()).to_array();
        let still = ["NoGravity", "NoAI", "Silent", "PersistenceRequired"].map(|k| (k.into(), Tag::Byte(1)));
        let id = host.summon(&dim, ID, at, Compound::from_iter(still))?;
        let mob = host.entity(id)?;
        let mut data = frame.write();
        data.insert("Config".into(), Tag::Compound(Config::new(frame).write()));
        if DATA.set(host, Holder::Entity(id), data).is_err() {
            let _ = mob.discard(host);
            return Some(InteractionResult::Fail);
        }
        let _ = mob.set_no_gravity(host, true);
        let _ = mod_api::MobRef::new(mob).set_ai_paused(host, true);
        if p.is_creative(host) != Some(true) {
            let place = ItemPlace::PlayerHand { player: p.uuid(), hand: e.hand };
            let one = ItemResource::of(e.stack);
            let _ = host.transaction(|host, tx| if place.extract(host, tx, &one, 1) == 1 { Ok(()) } else { Err(()) });
        }
        let _ = level.play_sound(host, "minecraft:entity.painting.place", at, mod_api::SoundSource::Neutral, 1.0, 1.0);
        Some(InteractionResult::Success)
    }
}

/// `HangingEntity.tick` looks after its block every hundred ticks.
const CHECK: u32 = 100;

pub(crate) fn entity_tick(host: &mut dyn ServerHost, e: mod_api::EntityRef) {
    let id = e.id();
    let Some(level) = e.level(&*host) else { return };
    if blueprint::hurt(id) {
        return drop_item(host, level, e, false);
    }
    let known = server(|s| {
        s.live.get_mut(&id).map(|l| {
            l.ticks += 1;
            (l.frame, std::mem::take(&mut l.changed), l.ticks % CHECK == 0)
        })
    });
    let (frame, changed, check) = match known {
        Some(k) => k,
        None => {
            let Some(frame) = DATA.get_existing(host, Holder::Entity(id)).ok().flatten().as_ref().and_then(Frame::read) else { return };
            let Some(dim) = level.dimension().id(&*host) else { return };
            server(|s| s.live.insert(id, Live { dim, frame, turn: DQuat::IDENTITY, changed: false, ticks: id % CHECK, loose: false }));
            (frame, false, false)
        }
    };
    if changed && let Some(mut data) = DATA.get_existing(host, Holder::Entity(id)).ok().flatten() {
        for (k, v) in frame.write() {
            data.insert(k, v);
        }
        let _ = DATA.set(host, Holder::Entity(id), data);
    }
    let grid = Grid::at(&*host, level, frame.anchor);
    if !matches!(grid, Grid::Nowhere) {
        if let Grid::Body(_, pose) = &grid {
            server(|s| s.live.get_mut(&id).map(|l| l.turn = pose.rotation));
        }
        let at = grid.world(frame.base());
        if e.position(&*host).is_none_or(|p| (DVec3::from_array(p) - at).length_squared() > 1e-8) {
            e.teleport_to(host, at.to_array(), None);
        }
    }
    let _ = e.set_velocity(host, [0.0; 3]);
    if check {
        // A contraption's blocks come and go for some ticks while it is put together: ask twice.
        let loose = holds(&*host, level, frame) == Some(false);
        let was = server(|s| s.live.get_mut(&id).is_some_and(|l| std::mem::replace(&mut l.loose, loose)));
        if loose && (was || matches!(grid, Grid::World)) {
            drop_item(host, level, e, false);
        }
    }
}

/// The 24 ways to turn a cube.
fn turns() -> Vec<[IVec3; 3]> {
    let axes = [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z];
    axes.iter().flat_map(|x| axes.iter().filter(move |y| x.dot(**y) == 0).map(move |y| [*x, *y, x.cross(*y)])).collect()
}

pub(super) fn turned(m: &[IVec3; 3], v: IVec3) -> IVec3 {
    m[0] * v.x + m[1] * v.y + m[2] * v.z
}

/// Where the block at `behind` went, and how it was turned on the way.
pub(super) fn carried(behind: IVec3, turn: DQuat, map: &HashMap<[i32; 3], [i32; 3]>) -> Option<(IVec3, [IVec3; 3])> {
    let to = map.get(&behind.to_array()).copied().map(IVec3::from_array)?;
    // Which turn fits every block; a row of them fits several, so the nearest to how it stood.
    let fits = |m: &[IVec3; 3]| map.iter().all(|(a, b)| turned(m, IVec3::from_array(*a) - behind) == IVec3::from_array(*b) - to);
    let near = |m: &[IVec3; 3]| [DVec3::X, DVec3::Y, DVec3::Z].iter().zip(m).map(|(a, b)| (turn * *a).dot(b.as_dvec3())).sum::<f64>();
    let best = turns().into_iter().filter(fits).max_by(|a, b| near(a).total_cmp(&near(b)));
    Some((to, best.unwrap_or([IVec3::X, IVec3::Y, IVec3::Z])))
}

/// The blocks were put together or set down: hang on the same block, turned as they were.
fn follow(frame: &mut Frame, turn: DQuat, map: &HashMap<[i32; 3], [i32; 3]>) -> bool {
    let Some((to, m)) = carried(frame.anchor - frame.normal, turn, map) else { return false };
    (frame.normal, frame.up) = (turned(&m, frame.normal), turned(&m, frame.up));
    // On a wall the sheet stands upright, whatever it was before.
    if frame.normal.y == 0 {
        frame.up = IVec3::Y;
    } else if frame.up.y != 0 {
        frame.up = IVec3::Z;
    }
    frame.anchor = to + frame.normal;
    true
}

fn moved(dim: &str, map: &HashMap<[i32; 3], [i32; 3]>) {
    server(|s| {
        for l in s.live.values_mut().filter(|l| l.dim == dim) {
            let from_plot = crate::plot::in_area(l.frame.anchor.x, l.frame.anchor.z);
            let to_plot = map.values().next().is_some_and(|p| crate::plot::in_area(p[0], p[2]));
            let turn = if from_plot && !to_plot { l.turn } else { DQuat::IDENTITY };
            l.changed |= follow(&mut l.frame, turn, map);
        }
    });
}

fn bodies_tick(host: &mut dyn ServerHost, b: &mut Bodies<'_>) {
    let (tickets, acts) = server(|s| {
        let dim = b.dimension;
        let (mine, rest) = std::mem::take(&mut s.tickets).into_iter().partition(|t| t.0 == dim);
        s.tickets = rest;
        let here = |u: u128| host.player(u).map(|p| p.level(&*host) == Some(b.level));
        let (mut mine_acts, mut rest) = (Vec::new(), Vec::new());
        for a in std::mem::take(&mut s.acts) {
            match here(a.0) {
                Some(true) => mine_acts.push(a),
                Some(false) => rest.push(a),
                None => {}
            }
        }
        s.acts = rest;
        let tickets: Vec<(String, u64, u128, i32)> = mine;
        (tickets, mine_acts)
    });
    let mut recorded: HashMap<u64, Vec<Arrow>> = HashMap::new();
    for (_, body, player, entity) in tickets {
        let forces = recorded.entry(body).or_insert_with(|| arrows(b, body)).clone();
        if let Some(p) = host.player(player) && let Some(t) = CLIENT.get() {
            let _ = t.send(host, p, &Sheet { entity, open: Vec::new(), name: names::of(b, body), mass: b.mass(body), forces });
        }
    }
    for (player, act) in acts {
        let (Some(p), Ok(id)) = (host.player(player), u32::try_from(act.entity)) else { continue };
        let Some(e) = host.entity(id).filter(|e| e.level(&*host) == Some(b.level) && e.kind(&*host).is_some_and(|k| k.id(&*host) == ID)) else { continue };
        let Some(frame) = server(|s| s.live.get(&id).map(|l| l.frame)) else { continue };
        let (Some(at), Some(eye)) = (e.position(&*host), p.entity().eye_position(&*host)) else { continue };
        let far = DVec3::from_array(at).distance(DVec3::from_array(eye));
        let body = b.at_plot(frame.anchor.to_array()).or_else(|| b.at_plot((frame.anchor - frame.normal).to_array()));
        if p.is_spectator(&*host) == Some(true) && act.kind != ASK {
            continue;
        }
        match act.kind {
            HIT if far < 8.0 && p.may_build(&*host) == Some(true) => {
                let creative = p.is_creative(&*host) == Some(true);
                drop_item(host, b.level, e, creative);
            }
            USE if far < 8.0 && body.is_some() => {
                let data = DATA.get_existing(host, Holder::Entity(id)).ok().flatten().unwrap_or_default();
                let config = match data.get(&"Config".into()) {
                    Some(Tag::Compound(c)) => Config::read(c),
                    _ => None,
                };
                let config = config.unwrap_or_else(|| Config::new(frame));
                watch(b, body, player, act.entity);
                if let Some(t) = CLIENT.get() {
                    let _ = t.send(host, p, &Sheet { entity: act.entity, open: vec![config], name: names::of(b, body.unwrap_or(0)), mass: b.mass(body.unwrap_or(0)), forces: Vec::new() });
                }
                awards::stat(host, p, "interact_with_contraption_diagram");
                awards::award(host, p, "measure_once_build_twice");
            }
            USE if far < 8.0 => {
                let mut style = mod_api::text::TextStyle::default();
                style.color = Some("#FF7171".into());
                let _ = p.action_bar(host, mod_api::Text::translate("simulated.contraption_diagram.cannot_use", Vec::new()).with_style(style));
            }
            SAVE if far < 64.0 && body.is_some() => {
                let Some(c) = act.config.first().filter(|c| c.sound()) else { continue };
                if let Some(mut data) = DATA.get_existing(host, Holder::Entity(id)).ok().flatten() {
                    data.insert("Config".into(), Tag::Compound(c.write()));
                    let _ = DATA.set(host, Holder::Entity(id), data);
                }
            }
            ASK if far < 64.0 => watch(b, body, player, act.entity),
            _ => {}
        }
    }
}

/// `queueDiagramDataFor`: record for a tick, then send.
fn watch(b: &mut Bodies<'_>, body: Option<u64>, player: u128, entity: i32) {
    let Some(body) = body else { return };
    b.world.scene.watch_forces(body);
    server(|s| {
        let ticket = (b.dimension.to_owned(), body, player, entity);
        if !s.tickets.contains(&ticket) {
            s.tickets.push(ticket);
        }
    });
}

/// `makeDiagramDataPacket`.
fn arrows(b: &mut Bodies<'_>, body: u64) -> Vec<Arrow> {
    let mut forces = b.world.scene.take_forces(body);
    if let Some(pose) = b.world.scene.pose(body) {
        let force = pose.rotation.inverse() * DVec3::NEG_Y * b.gravity() * b.mass(body);
        forces.push(crate::physics::PointForce { group: ForceGroup::Gravity, at: pose.com_local, force, brief: false });
    }
    let number = |g| GROUPS.iter().position(|x| x.0 == g).unwrap_or(0) as u8;
    forces.iter().map(|f| Arrow { group: number(f.group), x: f.at.x, y: f.at.y, z: f.at.z, fx: f.force.x, fy: f.force.y, fz: f.force.z }).collect()
}

// ───────────────────────── client ─────────────────────────

/// A diagram the client draws: its frame, by its contraption's cells if it has one.
#[derive(Clone, Copy)]
struct Seen {
    used: u64,
    frame: Frame,
}

#[derive(Default)]
struct Client {
    ticks: u64,
    seen: HashMap<u32, Seen>,
    asked: HashSet<u32>,
    sheets: Vec<Sheet>,
}

static SEEN: LazyLock<Mutex<Client>> = LazyLock::new(Default::default);

fn seen<R>(f: impl FnOnce(&mut Client) -> R) -> R {
    f(&mut SEEN.lock().unwrap_or_else(|e| e.into_inner()))
}

pub(super) fn clear() {
    seen(|c| *c = Client::default());
    diagram_ui::clear();
}

pub fn receive(sheet: Sheet) {
    seen(|c| c.sheets.push(sheet));
}

pub(super) fn send(host: &mut dyn ClientHost, entity: u32, config: Option<Config>) {
    if let Some(t) = SERVER.get() {
        let kind = if config.is_some() { SAVE } else { ASK };
        let _ = t.send(host, &Act { entity: entity as i32, kind, config: config.into_iter().collect() });
    }
}

/// Whose cells a diagram is on, and its frame there.
fn on_body(f: Frame) -> (u64, Frame) {
    let (body, anchor) = kinetics::client_key(f.anchor);
    if body != 0 {
        return (body, Frame { anchor, ..f });
    }
    let (body, behind) = kinetics::client_key(f.anchor - f.normal);
    (body, Frame { anchor: behind + f.normal, ..f })
}

pub(super) fn client_tick(host: &mut dyn ClientHost) {
    diagram_draw::dump(&*host);
    let (asked, sheets) = seen(|c| {
        c.ticks += 1;
        let now = c.ticks;
        c.seen.retain(|_, s| now - s.used <= 40);
        (std::mem::take(&mut c.asked), std::mem::take(&mut c.sheets))
    });
    for id in asked {
        if let Some(frame) = DATA.get_existing(host, Holder::Entity(id)).ok().flatten().as_ref().and_then(Frame::read) {
            seen(|c| c.seen.insert(id, Seen { used: c.ticks, frame }));
        }
    }
    for s in sheets {
        let Ok(id) = u32::try_from(s.entity) else { continue };
        let body = seen(|c| c.seen.get(&id).map(|s| s.frame)).map(|f| on_body(f).0).filter(|b| *b != 0);
        diagram_ui::receive(host, id, body, s);
    }
    diagram_ui::tick(host);
}

/// A click on the sheet: nearer than whatever block or contraption is behind it.
pub(crate) fn client_input(host: &mut dyn ClientHost, e: &mod_api::InteractionKeyMappingTriggeredEvent) -> bool {
    let kind = match e.key {
        InteractionKey::Use => USE,
        InteractionKey::Attack => HIT,
        _ => return false,
    };
    if e.hand != Hand::Main || seen(|c| c.seen.is_empty()) {
        return false;
    }
    let Some(p) = host.local_player() else { return false };
    let (Some(eye), Some(look), Some(level)) = (p.entity().eye_position(&*host), p.entity().view_vector(&*host), p.level(&*host)) else { return false };
    let (eye, look) = (DVec3::from_array(eye), DVec3::from_array(look));
    let reach = if p.is_creative(&*host) == Some(true) { 5.0 } else { 3.0 };
    let all: Vec<(u32, Frame)> = seen(|c| c.seen.iter().map(|(id, s)| (*id, s.frame)).collect());
    let hit = all
        .into_iter()
        .filter_map(|(id, f)| {
            let (body, f) = on_body(f);
            let (src, dir) = match crate::client::body_pose(body).filter(|_| body != 0) {
                Some(pose) => (pose.to_local(eye), pose.rotation.inverse() * look),
                None => (eye, look),
            };
            f.hit(src, dir, reach).map(|(d, _)| (d, id))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0));
    let Some((d, id)) = hit else { return false };
    let to = eye + look * (d - 0.005);
    let wall = level.clip(&*host, eye.to_array(), to.to_array(), mod_api::ClipBlock::Outline, mod_api::ClipFluid::None).is_some_and(|c| !c.miss);
    if wall || crate::client::aimed().is_some_and(|a| a.distance < d - 0.005) {
        return false;
    }
    if e.attempt == mod_api::InteractionAttempt::Press && let Some(t) = SERVER.get() {
        let _ = t.send(host, &Act { entity: id as i32, kind, config: Vec::new() });
    }
    true
}

struct Renderer;

impl mod_api::EntityRenderer for Renderer {
    fn submit(&self, e: &mod_api::EntityRenderState, d: &mut dyn mod_api::BlockEntityDrawContext) -> Result<(), String> {
        let found = seen(|c| {
            c.asked.insert(e.id);
            let now = c.ticks;
            c.seen.get_mut(&e.id).map(|s| {
                s.used = now;
                s.frame
            })
        });
        let Some(frame) = found else { return Ok(()) };
        let Some(m) = crate::create::model_ref(MODELS[(frame.n - 1) as usize]) else { return Ok(()) };
        d.push();
        // The entity follows by ticks; the sheet is drawn where its contraption is in this frame.
        let (body, own) = on_body(frame);
        if body != 0 && let Some(pose) = crate::client::frame_pose(body, f64::from(e.partial)) {
            if let Some(t) = d.entity_transform() {
                let at = DVec3::from_array(t.previous_position).lerp(DVec3::from_array(t.position), f64::from(e.partial));
                d.translate((pose.to_world(own.base()) - at).as_vec3().to_array());
            }
            let (axis, angle) = pose.rotation.to_axis_angle();
            d.rotate_about(axis.as_vec3().to_array(), angle.to_degrees() as f32, [0.0; 3]);
        }
        frame.pose(d);
        let _ = crate::create::terrain(d, m, mod_api::TerrainModelOptions::default());
        d.pop();
        Ok(())
    }
}

pub(crate) fn renderer(e: &mut mod_api::RegisterEntityRenderersEvent<'_>) {
    e.renderers.register(ID.into(), std::sync::Arc::new(Renderer));
}

pub(super) fn register(r: &mut dyn Registrar) {
    let k = r.item_key(ID);
    r.item_part(k, Item);
    bodies::on_tick(bodies_tick);
    bodies::on_moved(moved);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(normal: IVec3, up: IVec3) -> Frame {
        Frame { anchor: IVec3::new(5, 60, 5), normal, up, n: 1 }
    }

    #[test]
    fn looks_at_the_block_it_hangs_on() {
        let c = Config::new(frame(IVec3::X, IVec3::Y));
        assert_eq!((c.yaw, c.pitch), (-270.0, 0.0));
        // From above, with the player looking south.
        let c = Config::new(frame(IVec3::Y, IVec3::Z));
        assert_eq!((c.yaw, c.pitch), (-180.0, -90.0));
        assert_eq!(c.groups, [2, 3, 4, 5]);
        assert_eq!(Config::read(&c.write()), Some(c));
    }

    #[test]
    fn goes_with_its_block() {
        assert_eq!(turns().len(), 24);
        let mut f = frame(IVec3::Z, IVec3::Y);
        // Two blocks beside each other, a quarter turned about Y.
        let map = HashMap::from([([5, 60, 4], [100, 10, 100]), ([6, 60, 4], [100, 10, 99])]);
        assert!(follow(&mut f, DQuat::from_rotation_y(std::f64::consts::FRAC_PI_2), &map));
        assert_eq!((f.anchor, f.normal, f.up), (IVec3::new(101, 10, 100), IVec3::X, IVec3::Y));
        // A single block fits any turn: the nearest to none.
        let mut f = frame(IVec3::Z, IVec3::Y);
        assert!(follow(&mut f, DQuat::IDENTITY, &HashMap::from([([5, 60, 4], [0, 0, 0])])));
        assert_eq!((f.anchor, f.normal), (IVec3::Z, IVec3::Z));
        assert!(!follow(&mut f, DQuat::IDENTITY, &HashMap::from([([5, 60, 4], [0, 0, 0])])));
    }
}
