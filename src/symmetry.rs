//! Wand of Symmetry, Create 6.0.10 (MIT): SymmetryWandItem, SymmetryHandler, SymmetryMirror and its
//! mirrors, SymmetryEffectPacket, SymmetryWandItemRenderer, BlockHelper.findAndRemoveInInventory.
//!
//! The game tells of a placed block before it is there, so it is mirrored at the end of the same tick.
//! Not like Create: ores broken by a mirror give no experience.
use super::*;
use mod_api::{
    BlockUpdateFlags, EquipmentSlot, InteractionResult, ItemStack, LivingRef, ParticleKey, ParticleOptions, PayloadCodec,
    SpecialModelPart, StructureMirror, StructureRotation, Tag, ToClient,
};

pub const ID: &str = "create:wand_of_symmetry";
const MIRROR: &str = "create:symmetry_wand";
const ENABLE: &str = "create:symmetry_wand_enable";
const SIMULATE: &str = "create:symmetry_wand_simulate";
pub const COMPONENTS: [&str; 3] = [MIRROR, ENABLE, SIMULATE];
pub const PLANE: &str = "create:block/symmetry_effect/plane";
pub const CROSS: &str = "create:block/symmetry_effect/crossplane";
pub const TRIPLE: &str = "create:block/symmetry_effect/tripleplane";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Empty,
    Plane,
    Cross,
    Triple,
}

impl Kind {
    /// As the window lists them (`SymmetryMirror.getMirrors`).
    pub const SHOWN: [Kind; 3] = [Kind::Plane, Kind::Cross, Kind::Triple];
    fn name(self) -> &'static str {
        match self {
            Kind::Empty => "empty",
            Kind::Plane => "plane",
            Kind::Cross => "cross_plane",
            Kind::Triple => "triple_plane",
        }
    }
    /// `getAlignToolTips`.
    pub fn ways(self) -> &'static [&'static str] {
        match self {
            Kind::Empty => &[],
            Kind::Plane => &["alongZ", "alongX"],
            Kind::Cross => &["orthogonal", "diagonal"],
            Kind::Triple => &["horizontal"],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mirror {
    pub kind: Kind,
    /// `orientationIndex`.
    pub way: usize,
    pub at: DVec3,
}

/// What becomes of a block's place and state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Flip {
    X,
    Z,
    D1,
    D2,
}

impl Mirror {
    const EMPTY: Mirror = Mirror { kind: Kind::Empty, way: 0, at: DVec3::ZERO };

    pub fn read(stack: &ItemStack) -> Self {
        let Some(Tag::Compound(c)) = crate::package::own(stack, MIRROR) else { return Self::EMPTY };
        let get = |k: &str| c.iter().find(|(key, _)| key.to_string_lossy() == k).map(|(_, v)| v.clone());
        let name = match get("type") {
            Some(Tag::String(s)) => s.to_string_lossy(),
            _ => return Self::EMPTY,
        };
        let kind = Kind::SHOWN.into_iter().find(|k| k.name() == name.as_str()).unwrap_or(Kind::Empty);
        let way = match get("orientation_index") {
            Some(Tag::Int(i)) => usize::try_from(i).unwrap_or(0).min(kind.ways().len().saturating_sub(1)),
            _ => 0,
        };
        let at = match get("position") {
            Some(Tag::List(l)) => {
                let v: Vec<f64> = l.iter().filter_map(|t| if let Tag::Double(d) = t { Some(f64::from_bits(*d)) } else { None }).collect();
                <[f64; 3]>::try_from(v).map(DVec3::from_array).unwrap_or(DVec3::ZERO)
            }
            _ => DVec3::ZERO,
        };
        Self { kind, way, at }
    }

    fn write(self, stack: &mut ItemStack) {
        let c = mod_api::Compound::from_iter([
            ("orientation_index".into(), Tag::Int(self.way as i32)),
            ("position".into(), Tag::List(self.at.to_array().map(|v| Tag::Double(v.to_bits())).to_vec().into())),
            ("type".into(), Tag::String(self.kind.name().into())),
            ("enable".into(), Tag::Byte(1)),
        ]);
        crate::package::set_component(stack, MIRROR, Some(Tag::Compound(c)));
    }

    /// `applyModelTransform`: degrees about the middle of the block.
    pub fn turn(self) -> f32 {
        match (self.kind, self.way) {
            (Kind::Plane, 1) => 90.0,
            (Kind::Cross, 1) => 45.0,
            _ => 0.0,
        }
    }

    pub fn model(self) -> Option<&'static str> {
        match self.kind {
            Kind::Empty => None,
            Kind::Plane => Some(PLANE),
            Kind::Cross => Some(CROSS),
            Kind::Triple => Some(TRIPLE),
        }
    }

    /// `process`: one row for each block it makes, the last of a row first in Java's nesting, so each row
    /// is applied from left to right.
    fn rows(self) -> &'static [&'static [Flip]] {
        use Flip::*;
        match (self.kind, self.way) {
            (Kind::Empty, _) => &[],
            (Kind::Plane, 0) => &[&[Z]],
            (Kind::Plane, _) => &[&[X]],
            (Kind::Cross, 0) => &[&[X], &[Z], &[Z, X]],
            (Kind::Cross, _) => &[&[D1], &[D2], &[D2, D1]],
            (Kind::Triple, _) => &[&[X], &[Z], &[Z, X], &[D1], &[X, D1], &[Z, D1], &[Z, X, D1]],
        }
    }

    /// `flipX`, `flipZ`, `flipD1`, `flipD2` of a place.
    fn moved(self, p: IVec3, flip: Flip) -> IVec3 {
        let d = (p.as_dvec3() - self.at).as_ivec3();
        p + match flip {
            Flip::X => IVec3::new(-2 * d.x, 0, 0),
            Flip::Z => IVec3::new(0, 0, -2 * d.z),
            Flip::D1 => IVec3::new(-d.x - d.z, 0, -d.z - d.x),
            Flip::D2 => IVec3::new(-d.x + d.z, 0, -d.z + d.x),
        }
    }

    /// The other places with how their blocks turn; for two of the same place the later one counts, as in
    /// Java's map.
    fn images(self, p: IVec3) -> Vec<(IVec3, &'static [Flip])> {
        let mut out: Vec<(IVec3, &'static [Flip])> = Vec::new();
        for row in self.rows() {
            let q = row.iter().fold(p, |q, f| self.moved(q, *f));
            match out.iter_mut().find(|(o, _)| *o == q) {
                Some(o) => o.1 = row,
                None => out.push((q, row)),
            }
        }
        out.retain(|(q, _)| *q != p);
        out
    }
}

/// `flipX`, `flipZ`, `flipD1`, `flipD2` of a state. The game turns its own blocks; Create's are turned as in
/// schematics.
fn turned(h: &dyn Host, state: BlockState, at: IVec3, row: &[Flip]) -> Option<BlockState> {
    let name = h.block_state_string(state)?;
    if kinetics::block_of(&name).starts_with("minecraft:") {
        let states = h.block_states();
        return row.iter().try_fold(state, |s, f| {
            let s = match f {
                Flip::D1 | Flip::D2 => states.rotated(s, at.to_array(), StructureRotation::Counterclockwise90)?,
                _ => s,
            };
            let way = if matches!(f, Flip::X | Flip::D1) { StructureMirror::FrontBack } else { StructureMirror::LeftRight };
            states.mirrored(s, at.to_array(), way)
        });
    }
    h.block_state_id(&turned_name(&name, row))
}

fn turned_name(name: &str, row: &[Flip]) -> String {
    row.iter().fold(name.to_owned(), |s, f| {
        let s = if matches!(f, Flip::D1 | Flip::D2) { crate::rotate_state_string(&s, 1) } else { s };
        crate::schematics::mirror_state(&s, if matches!(f, Flip::X | Flip::D1) { 2 } else { 1 })
    })
}

fn flag(stack: &ItemStack, id: &str) -> bool {
    matches!(crate::package::own(stack, id), Some(Tag::Byte(b)) if b != 0)
}

/// `isEnabled`, with the mirror it has.
fn active(h: &dyn Host, stack: &ItemStack) -> Option<Mirror> {
    if stack.item().id(h) != ID || !flag(stack, ENABLE) || flag(stack, SIMULATE) {
        return None;
    }
    Some(Mirror::read(stack))
}

// ───────────────────────── server ─────────────────────────

/// Blocks placed this tick: by whom, where, and what.
static PLACED: Mutex<Vec<(PlayerRef, IVec3, BlockState)>> = Mutex::new(Vec::new());

fn hotbar(h: &dyn Host, p: PlayerRef) -> Vec<Mirror> {
    let mut slots = p.inventory_slots(h).unwrap_or_default();
    slots.retain(|(i, _)| *i < 9);
    slots.sort_by_key(|(i, _)| *i);
    slots.iter().filter_map(|(_, s)| active(h, s)).collect()
}

/// `SymmetryHandler.onBlockPlaced`.
pub(crate) fn placed(h: &mut dyn ServerHost, e: &mod_api::EntityPlaceEvent) {
    let Some(p) = e.placer.and_then(|p| p.uuid(h)).and_then(|u| h.player(u)) else { return };
    if hotbar(h, p).is_empty() {
        return;
    }
    let at = IVec3::new(e.pos.x, e.pos.y, e.pos.z);
    PLACED.lock().unwrap_or_else(|e| e.into_inner()).push((p, at, e.state));
}

pub(crate) fn tick(h: &mut dyn ServerHost, level: LevelRef) {
    let mine: Vec<_> = {
        let mut q = PLACED.lock().unwrap_or_else(|e| e.into_inner());
        if q.is_empty() {
            return;
        }
        let (mine, rest): (Vec<_>, Vec<_>) = q.drain(..).partition(|(p, ..)| p.level(&*h) == Some(level));
        *q = rest.into_iter().filter(|(p, ..)| p.level(&*h).is_some()).collect();
        mine
    };
    for (p, at, state) in mine {
        // Another mod or a rule may have kept the block out.
        let Some(there) = level.block_state(h, at.to_array()).filter(|s| s.block() == state.block()) else { continue };
        for mirror in hotbar(h, p) {
            apply(h, level, p, mirror, at, there);
        }
    }
}

fn in_range(mirror: Mirror, at: IVec3) -> bool {
    mirror.at.distance(at.as_dvec3()) <= f64::from(cfg::MAX_SYMMETRY_WAND_RANGE.get())
}

/// `SymmetryWandItem.apply`. The first block is already paid for.
fn apply(h: &mut dyn ServerHost, l: LevelRef, p: PlayerRef, mirror: Mirror, at: IVec3, state: BlockState) {
    if h.block_item(state.block()).is_none() || !in_range(mirror, at) {
        return;
    }
    let creative = p.is_creative(h) == Some(true);
    let mut targets = vec![at];
    for (q, row) in mirror.images(at) {
        let Some(new) = turned(h, state, q, row) else { continue };
        if l.is_unobstructed(h, q.to_array(), state).ok() != Some(true) {
            continue;
        }
        let mut new = l.update_from_neighbour_shapes_typed(h, q.to_array(), new).unwrap_or(new);
        if !creative {
            let Some(old) = l.block_state(h, q.to_array()) else { continue };
            if h.block_states().replaceable(old) != Some(true) || h.block_states().destroy_speed(old) == Some(-1.0) {
                continue;
            }
            let Some(name) = h.block_state_string(new) else { continue };
            if kinetics::block_of(&name) == "create:cart_assembler" {
                let Some(rail) = rail_of(&name) else { continue };
                if take(h, p, &rail) == 0 {
                    continue;
                }
                if take(h, p, &name) == 0 {
                    let Some(rail) = h.block_state_id(&rail) else { continue };
                    new = rail;
                }
            } else if take(h, p, &name) == 0 {
                continue;
            }
        }
        let done = l.set_block(h, q.to_array(), new, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS);
        if creative || done.is_ok() {
            targets.push(q);
        }
        if !creative {
            // `EventHooks.onBlockPlace`: the Extendo Grip counts these blocks too.
            crate::extendo::find_and_damage(h, p);
        }
    }
    show(h, p, mirror, targets);
}

/// `CartAssemblerBlock.getRailBlock`.
fn rail_of(name: &str) -> Option<String> {
    let block = match kinetics::prop(name, "rail_type")? {
        "powered_rail" => "minecraft:powered_rail",
        "detector_rail" => "minecraft:detector_rail",
        "activator_rail" => "minecraft:activator_rail",
        "controller_rail" => "create:controller_rail",
        _ => "minecraft:rail",
    };
    let shape = kinetics::prop(name, "rail_shape")?;
    Some(match (block, kinetics::prop(name, "backwards")) {
        ("create:controller_rail", Some(b)) => format!("{block}[backwards={b},shape={shape}]"),
        _ => format!("{block}[shape={shape}]"),
    })
}

/// How many of its item a block takes, and whether it is a double slab.
fn cost(name: &str) -> (u32, bool) {
    let double = kinetics::prop(name, "type") == Some("double");
    let mut n = if double { 2 } else { 1 };
    for k in ["eggs", "pickles", "candles"] {
        n *= kinetics::prop(name, k).and_then(|v| v.parse().ok()).unwrap_or(1);
    }
    if matches!(kinetics::block_of(name), "minecraft:vine" | "minecraft:glow_lichen") {
        let sides = ["up", "north", "east", "south", "west", "down"].iter().filter(|k| kinetics::prop(name, k) == Some("true")).count();
        n = (n + sides as u32).saturating_sub(1);
    }
    (n, double)
}

/// `BlockHelper.findAndRemoveInInventory`: how many blocks' worth it found.
fn take(h: &mut dyn ServerHost, p: PlayerRef, name: &str) -> u32 {
    let block = match kinetics::block_of(name) {
        "minecraft:farmland" | "minecraft:dirt_path" => "minecraft:dirt",
        b => b,
    };
    let Some(item) = h.block_state_id(block).and_then(|s| h.block_item(s.block())) else { return 0 };
    let (amount, double) = cost(name);
    let held = p.selected_slot(h).unwrap_or(0) as u32;
    let mut slots = p.inventory_slots(h).unwrap_or_default();
    slots.retain(|(i, s)| *i <= 40 && s.item() == item);
    slots.sort_by_key(|(i, _)| (*i != held, *i));
    let mut found = 0;
    for (i, mut s) in slots {
        if found >= amount {
            break;
        }
        let taken = s.count().min(amount - found);
        let left = s.count() - taken;
        let rest = if left > 0 && s.set_count(left).is_ok() { Some(s) } else { None };
        if p.set_inventory_slot(h, i, rest).is_ok() {
            found += taken;
        }
    }
    if double {
        if found % 2 != 0 && let Some(one) = ItemStack::new(item, 1) {
            crate::stockticker::give_back(h, p, one);
        }
        found /= 2;
    }
    found
}

/// What `ItemStack.mineBlock` takes from the tool in the hand.
fn wear(tool: &str) -> i32 {
    let ends = |v: &[&str]| v.iter().any(|e| tool.ends_with(e));
    if ends(&["_sword", ":trident", ":mace"]) {
        2
    } else {
        i32::from(ends(&["_pickaxe", "_axe", "_shovel", "_hoe", ":shears"]))
    }
}

/// `SymmetryHandler.onBlockDestroyed` and `SymmetryWandItem.remove`.
pub(crate) fn broken(h: &mut dyn ServerHost, e: &mod_api::BreakBlockEvent<'_>) {
    let Some(p) = h.players().acting_player() else { return };
    let mirrors = hotbar(h, p);
    if mirrors.is_empty() {
        return;
    }
    let (Some(l), Some(air)) = (p.level(h), h.block_state_id("minecraft:air")) else { return };
    let at = IVec3::from_array(e.pos);
    let creative = p.is_creative(h) == Some(true);
    for mirror in mirrors {
        if !in_range(mirror, at) {
            continue;
        }
        let mut targets = vec![at];
        for (q, _) in mirror.images(at) {
            let Some(old) = l.block_state(h, q.to_array()) else { continue };
            if !creative && old.block() != e.state.block() {
                continue;
            }
            let Some(name) = h.block_state_string(old).filter(|n| !is_air(kinetics::block_of(n))) else { continue };
            targets.push(q);
            let living = LivingRef::new(p.entity());
            let tool = living.hand_item(h, Hand::Main);
            let drops = if creative { None } else { l.block_drops(h, q.to_array(), tool.as_ref(), Some(p.entity())).ok().flatten() };
            crate::fx::destroyed(h, l, q, &name);
            let _ = l.set_block(h, q.to_array(), air, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS);
            if !creative {
                let wear = tool.map_or(0, |t| wear(t.item().id(h).as_str()));
                if wear > 0 && h.block_states().destroy_speed(old) != Some(0.0) {
                    let _ = living.hurt_and_break(h, EquipmentSlot::MainHand, wear);
                }
            }
            // Create drops them where the player broke the first block.
            for s in drops.into_iter().flatten() {
                let _ = l.pop_resource(h, at.to_array(), s);
            }
        }
        show(h, p, mirror, targets);
    }
}

/// `ConfigureSymmetryWandPacket`.
pub fn configure(h: &mut dyn ServerHost, p: PlayerRef, m: &crate::createui::UiMsg) {
    let (Some(&kind), Ok(way)) = (Kind::SHOWN.get(m.a as usize), usize::try_from(m.b)) else { return };
    if way >= kind.ways().len() {
        return;
    }
    let hand = if m.value == 1 { Hand::Off } else { Hand::Main };
    let living = LivingRef::new(p.entity());
    let Some(mut s) = living.hand_item(h, hand).filter(|s| s.item().id(h) == ID) else { return };
    let at = Mirror::read(&s).at;
    Mirror { kind, way, at }.write(&mut s);
    let _ = living.set_hand_item(h, hand, Some(s));
}

struct Part;
#[mod_api::horizon_part]
impl mod_api::ItemPart for Part {
    /// `use`: in the air it puts the mirror away.
    fn use_item(&self, host: HostSide, e: &mut mod_api::UseItemEvent<'_>) -> Option<InteractionResult> {
        match host {
            HostSide::Client(h) => {
                if h.local_player()?.entity().is_shift_key_down(h) == Some(true) {
                    crate::symmetry_ui::open(e.stack, e.hand);
                }
            }
            HostSide::Server(h) => {
                let living = LivingRef::new(h.player(e.player)?.entity());
                if living.entity().is_shift_key_down(h) != Some(true) {
                    let mut s = living.hand_item(h, e.hand).filter(|s| s.item().id(h) == ID)?;
                    crate::package::set_component(&mut s, ENABLE, Some(Tag::Byte(0)));
                    let _ = living.set_hand_item(h, e.hand, Some(s));
                }
            }
        }
        Some(InteractionResult::Success)
    }

    /// `useOn`: on a block it makes or moves the mirror.
    fn use_on(&self, host: HostSide, e: &mut mod_api::UseOnEvent<'_>) -> Option<InteractionResult> {
        match host {
            HostSide::Client(h) => {
                if h.local_player()?.entity().is_shift_key_down(h) == Some(true) {
                    crate::symmetry_ui::open(e.stack, e.hand);
                }
            }
            HostSide::Server(h) => {
                let p = h.player(e.player)?;
                let group = h.item_cooldown_group(e.stack);
                let _ = p.set_item_cooldown(h, &group, 5);
                if p.entity().is_shift_key_down(h) == Some(true) || e.hand != Hand::Main {
                    return Some(InteractionResult::Success);
                }
                let at = IVec3::from_array(e.pos) + IVec3::from_array(e.hit.face);
                let along_z = matches!(p.entity().direction(h), Some("north" | "south"));
                let yaw = p.entity().head_yaw(h).unwrap_or(0.0);
                let living = LivingRef::new(p.entity());
                let mut s = living.hand_item(h, Hand::Main).filter(|s| s.item().id(h) == ID)?;
                put(Mirror::read(&s), at, along_z, yaw).write(&mut s);
                crate::package::set_component(&mut s, ENABLE, Some(Tag::Byte(1)));
                let _ = living.set_hand_item(h, Hand::Main, Some(s));
            }
        }
        Some(InteractionResult::Success)
    }
}

/// The mirror set down at `at` by a player who looks along z or x, with the head turned to `yaw`.
fn put(old: Mirror, at: IVec3, along_z: bool, yaw: f32) -> Mirror {
    let (kind, way) = match old.kind {
        Kind::Empty | Kind::Plane => (Kind::Plane, usize::from(!along_z)),
        Kind::Cross => {
            let turn = (yaw % 90.0).abs();
            (Kind::Cross, usize::from(turn > 22.0 && turn < 67.0))
        }
        Kind::Triple => (Kind::Triple, 0),
    };
    Mirror { kind, way, at: at.as_dvec3() }
}

static END_ROD: OnceLock<ParticleKey> = OnceLock::new();
static DUST: OnceLock<ParticleKey> = OnceLock::new();

pub fn register(r: &mut dyn mod_api::Registrar) {
    let key = r.item_key(ID);
    r.item_part(key, Part);
    let _ = END_ROD.set(r.particle_key("minecraft:end_rod"));
    let _ = DUST.set(r.particle_key("minecraft:dust"));
}

// ───────────────────────── client ─────────────────────────

/// `SymmetryEffectPacket`: from the mirror to each block, three numbers for each.
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct Effect {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub to: Vec<i32>,
}

pub(crate) static TO_CLIENT: OnceLock<ToClient<Effect>> = OnceLock::new();
static EFFECTS: Mutex<Vec<Effect>> = Mutex::new(Vec::new());

fn show(h: &mut dyn ServerHost, p: PlayerRef, mirror: Mirror, targets: Vec<IVec3>) {
    let Some(tx) = TO_CLIENT.get() else { return };
    let at = mirror.at.floor().as_ivec3();
    let e = Effect { x: at.x, y: at.y, z: at.z, to: targets.iter().flat_map(|q| q.to_array()).collect() };
    let _ = tx.send_tracking_entity(h, p.entity(), &e);
    let _ = tx.send(h, p, &e);
}

pub(crate) fn on_effect(e: Effect) {
    EFFECTS.lock().unwrap_or_else(|e| e.into_inner()).push(e);
}

fn local_mirrors(h: &dyn ClientHost) -> Vec<Mirror> {
    let slots = h.local_inventory().unwrap_or_default();
    slots.iter().take(9).flatten().filter_map(|s| active(h, s)).filter(|m| m.kind != Kind::Empty).collect()
}

static TICKS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// `SymmetryHandler.onClientTick`, and the effects that came in.
pub(crate) fn client_tick(h: &mut dyn ClientHost) {
    let effects = std::mem::take(&mut *EFFECTS.lock().unwrap_or_else(|e| e.into_inner()));
    let Some(eye) = h.local_player().and_then(|p| p.entity().position(h)).map(DVec3::from_array) else { return };
    let (Some(rod), Some(dust)) = (END_ROD.get(), DUST.get()) else { return };
    let rod = ParticleOptions::simple(*rod);
    let dust = ParticleOptions::dust(dust.clone(), [1.0; 3], 1.0);
    for e in effects {
        let from = IVec3::new(e.x, e.y, e.z);
        if eye.distance(from.as_dvec3()) > 100.0 {
            continue;
        }
        for to in e.to.chunks_exact(3) {
            let (start, step, steps) = trail(from, IVec3::new(to[0], to[1], to[2]));
            for i in 3..steps - 1 {
                h.add_particle(&dust, (start + step * f64::from(i)).to_array(), [0.0, crate::fx::rand() * -40.0, 0.0]);
            }
            for i in [2, steps] {
                h.add_particle(&rod, (start + step * f64::from(i)).to_array(), [0.0, crate::fx::rand() / 32.0, 0.0]);
            }
        }
    }
    if (TICKS.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1) % 10 != 0 {
        return;
    }
    for m in local_mirrors(h) {
        let off = || (crate::fx::rand() - 0.5) * 0.3;
        let at = m.at + DVec3::new(0.5 + off(), 0.25, 0.5 + off());
        h.add_particle(&rod, at.to_array(), [0.0, crate::fx::rand() / 8.0, 0.0]);
    }
}

/// `drawEffect`: where the line starts, one step of it, and how many there are.
fn trail(from: IVec3, to: IVec3) -> (DVec3, DVec3, i32) {
    let way = (to - from).as_dvec3();
    let step = way.normalize_or_zero() * 0.8;
    (from.as_dvec3() + 0.5, step, if step == DVec3::ZERO { 0 } else { (way.length() / step.length()) as i32 })
}

/// `SymmetryHandler.onRenderWorld`.
pub(crate) fn draw_world(h: &dyn ClientHost, draw: &mut dyn mod_api::WorldDrawContext, time: i64, partial: f32) {
    let mirrors = local_mirrors(h);
    if mirrors.is_empty() {
        return;
    }
    let Some(l) = h.local_player().and_then(|p| p.entity().level(h)) else { return };
    let up = ((time as f64 + f64::from(partial)) / 16.0).sin() / 5.0 + 0.2;
    for m in mirrors {
        let Some(model) = m.model().and_then(crate::create::model_ref) else { continue };
        let at = m.at.floor();
        let cell = at.as_ivec3().to_array();
        let light = l
            .brightness(h, mod_api::LightLayer::Block, cell)
            .zip(l.brightness(h, mod_api::LightLayer::Sky, cell))
            .and_then(|(b, s)| mod_api::LightCoords::new(b.try_into().ok()?, s.try_into().ok()?))
            .unwrap_or(mod_api::LightCoords::FULL_BRIGHT);
        let inst = mod_api::ModelInstance::new(
            (at + DVec3::Y * up).to_array(),
            about_middle(m.turn(), 0.0),
            0xFFFF_FFFF,
            light,
            mod_api::Overlay::NONE,
        );
        let _ = draw.draw_model_instances(model, &[inst]);
    }
}

/// A turn by `degrees` about the upright line through the middle of the block, then `up`.
fn about_middle(degrees: f32, up: f32) -> [f32; 12] {
    let (s, c) = degrees.to_radians().sin_cos();
    [c, 0.0, s, 0.5 - 0.5 * (c + s), 0.0, 1.0, 0.0, up, -s, 0.0, c, 0.5 - 0.5 * (c - s)]
}

/// `SymmetryWandItemRenderer`: the bits float around the top.
struct Model;

impl mod_api::SpecialModelRenderer for Model {
    fn extract(&self, h: &dyn ClientHost, _: &ItemStack, _: &Tag) -> Result<Vec<SpecialModelPart>, String> {
        let ticks = h.local_player().and_then(|p| p.level(h)).and_then(|l| l.game_time(h)).unwrap_or(0);
        let time = ticks as f64 / 20.0;
        let bits = about_middle((time * -10.0 % 360.0) as f32, (time.sin() * 0.05) as f32);
        let part = |name: &str| SpecialModelPart::new(format!("create:item/wand_of_symmetry/{name}"));
        Ok(vec![part("item"), part("core"), part("core_glow"), part("bits").with_transform(bits)])
    }
}

pub(crate) fn register_renderer(e: &mut mod_api::RegisterSpecialModelRendererEvent<'_>) {
    e.renderers.register(ID.to_string(), std::sync::Arc::new(Model));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(kind: Kind, way: usize) -> Mirror {
        Mirror { kind, way, at: DVec3::new(10.0, 64.0, -5.0) }
    }

    #[test]
    fn places() {
        let p = IVec3::new(12, 66, -4);
        let seen = |m: Mirror| {
            let mut v: Vec<_> = m.images(p).into_iter().map(|(q, _)| (q.x - 10, q.z + 5)).collect();
            assert!(m.images(p).iter().all(|(q, _)| q.y == 66));
            v.sort();
            v
        };
        assert_eq!(seen(at(Kind::Empty, 0)), []);
        assert_eq!(seen(at(Kind::Plane, 0)), [(2, -1)]);
        assert_eq!(seen(at(Kind::Plane, 1)), [(-2, 1)]);
        assert_eq!(seen(at(Kind::Cross, 0)), [(-2, -1), (-2, 1), (2, -1)]);
        assert_eq!(seen(at(Kind::Cross, 1)), [(-2, -1), (-1, -2), (1, 2)]);
        assert_eq!(seen(at(Kind::Triple, 0)).len(), 7);
        // On the mirror itself there is nothing to add.
        assert!(at(Kind::Plane, 0).images(IVec3::new(3, 64, -5)).is_empty());
    }

    /// A block that looks away from the mirror still does so in every picture of it.
    #[test]
    fn states_turn_with_their_places() {
        let dirs = [("east", IVec3::X), ("west", IVec3::NEG_X), ("south", IVec3::Z), ("north", IVec3::NEG_Z)];
        for (kind, way) in [(Kind::Plane, 0), (Kind::Plane, 1), (Kind::Cross, 0), (Kind::Cross, 1), (Kind::Triple, 0)] {
            let m = at(kind, way);
            let p = IVec3::new(17, 64, -2);
            for (name, d) in dirs {
                for row in m.rows() {
                    let go = |p: IVec3| row.iter().fold(p, |q, f| m.moved(q, *f));
                    let state = turned_name(&format!("create:x[facing={name}]"), row);
                    let to = kinetics::prop(&state, "facing").unwrap();
                    let to = dirs.iter().find(|(n, _)| *n == to).unwrap().1;
                    assert_eq!(go(p + d) - go(p), to, "{kind:?} {way} {name} {row:?}");
                }
            }
        }
    }

    #[test]
    fn setting_it_down() {
        let p = IVec3::new(1, 2, 3);
        assert_eq!(put(Mirror::EMPTY, p, true, 0.0), Mirror { kind: Kind::Plane, way: 0, at: p.as_dvec3() });
        assert_eq!(put(Mirror::EMPTY, p, false, 0.0).way, 1);
        assert_eq!(put(at(Kind::Cross, 0), p, true, 45.0).way, 1);
        assert_eq!(put(at(Kind::Cross, 1), p, true, -170.0).way, 0);
        assert_eq!(put(at(Kind::Triple, 0), p, true, 45.0).kind, Kind::Triple);
    }

    #[test]
    fn costs() {
        assert_eq!(cost("minecraft:stone"), (1, false));
        assert_eq!(cost("minecraft:oak_slab[type=double,waterlogged=false]"), (2, true));
        assert_eq!(cost("minecraft:candle[candles=3,lit=false]"), (3, false));
        assert_eq!(cost("minecraft:vine[east=true,north=true,south=false,up=false,west=false]"), (2, false));
        assert_eq!((wear("minecraft:iron_pickaxe"), wear("minecraft:iron_sword"), wear("minecraft:stick")), (1, 2, 0));
    }

    #[test]
    fn trails() {
        assert_eq!(trail(IVec3::ZERO, IVec3::ZERO).2, 0);
        assert_eq!(trail(IVec3::ZERO, IVec3::new(8, 0, 0)).2, 10);
    }
}
