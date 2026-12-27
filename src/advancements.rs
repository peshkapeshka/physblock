//! Create 6.0.10 (MIT): SimpleCreateTrigger. The game owns progress and player
//! predicates; a caller awards one of these named events only after its
//! original authoritative event succeeds.
use mod_api::{Identifier, PlayerRef, ServerHost};
use std::sync::Mutex;

macro_rules! builtins {
    ($($variant:ident => $id:literal),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub(crate) enum Builtin { $($variant),+ }

        impl Builtin {
            fn id(self) -> &'static str {
                match self { $(Self::$variant => concat!("create:", $id)),+ }
            }
        }

        #[cfg(test)]
        #[test]
        fn every_event_has_its_advancement() {
            $(
                let source = include_str!(concat!("../data/create/advancement/", $id, ".json"));
                let id = Builtin::$variant.id();
                assert!(Identifier::parse(id).is_ok());
                assert_eq!(source.matches("\"trigger\"").count(), 1, "{id}");
                assert!(source.contains("\"0\": {\n      \"trigger\": \"minecraft:impossible\"\n    }"), "{id}");
            )+
        }
    };
}

builtins! {
    AndesiteCasing => "andesite_casing",
    BrassCasing => "brass_casing",
    CopperCasing => "copper_casing",
    TrainCasing => "train_casing_00",
    ArmBlazeBurner => "arm_blaze_burner",
    ArmManyTargets => "arm_many_targets",
    Backtank => "backtank",
    Belt => "belt",
    CardboardArmor => "cardboard_armor",
    CardboardArmorTrim => "cardboard_armor_trim",
    CartPickup => "cart_pickup",
    ChainedDrain => "chained_drain",
    Chute => "chute",
    ClockworkBearing => "clockwork_bearing",
    ContraptionActors => "contraption_actors",
    Compacting => "compacting",
    Crafter => "mechanical_crafter",
    CrafterLazy => "crafter_lazy_000",
    CrushingWheel => "crushing_wheel",
    CrusherMaxed => "crusher_maxed_0000",
    CuckooClock => "cuckoo_clock",
    Deployer => "deployer",
    DisplayLink => "display_link",
    DisplayBoard => "display_board_0",
    DivingSuit => "diving_suit",
    DivingSuitLava => "diving_suit_lava",
    Drain => "drain",
    EjectorMaxed => "ejector_maxed",
    EncasedFan => "encased_fan",
    ExtendoGrip => "extendo_grip",
    ExtendoGripDual => "extendo_grip_dual",
    FanProcessing => "fan_processing",
    FistBump => "fist_bump",
    Foods => "foods",
    Frogport => "frogport",
    Funnel => "funnel",
    FunnelKiss => "belt_funnel_kiss",
    GlassPipe => "glass_pipe",
    HandCrank => "hand_crank_000",
    HauntedBell => "haunted_bell",
    HoneyDrain => "honey_drain",
    HosePulley => "hose_pulley",
    HosePulleyLava => "hose_pulley_lava",
    LinkedController => "linked_controller",
    LongTrain => "long_train",
    TrainRoadkill => "train_roadkill",
    LavaWheel => "lava_wheel_00000",
    MechanicalArm => "mechanical_arm",
    MechanicalPress => "mechanical_press",
    Millstone => "millstone",
    Mixer => "mechanical_mixer",
    MusicalArm => "musical_arm",
    Packager => "packager",
    PipeOrgan => "pipe_organ",
    PortableStorage => "portable_storage_interface",
    PotatoCannon => "potato_cannon",
    Pump => "mechanical_pump_0",
    PulleyMaxed => "pulley_maxed",
    Saw => "saw_processing",
    ShiftingGears => "shifting_gears",
    TrackCrafting => "track_crafting_factory",
    WaterSupply => "water_supply",
    Train => "train",
    RedSignal => "red_signal",
    TrainCrash => "train_crash",
    TrainCrashBackwards => "train_crash_backwards",
    TrainPortal => "train_portal",
    AnvilPlough => "anvil_plough",
    Conductor => "conductor",
    CrossStreams => "cross_streams",
    LongTravel => "long_travel",
    PackageChuteThrow => "package_chute_throw",
    PotatoCannonCollide => "potato_cannon_collide",
    SelfDeploying => "self_deploying",
    TrackSignal => "track_signal",
    FactoryGauge => "factory_gauge",
    TrainWhistle => "train_whistle",
    WaterWheel => "water_wheel",
    Windmill => "windmill",
    WindmillMaxed => "windmill_maxed",
    SpeedController => "speed_controller",
    Spout => "spout",
    SteamEngine => "steam_engine",
    SteamEngineMaxed => "steam_engine_maxed",
    SteamWhistle => "steam_whistle",
    Stressometer => "stressometer",
    StressometerMaxed => "stressometer_maxed",
    SuperGlue => "super_glue",
    StockTicker => "stock_ticker",
    TableClothShop => "table_cloth_shop",
}

// Horizon 26.4 принимает в достижениях только триггеры из своего реестра, поэтому `*_builtin` Create
// записаны как `minecraft:impossible`, а единственный критерий выдаёт сам мод.
pub(crate) fn award(host: &mut dyn ServerHost, player: PlayerRef, event: Builtin) {
    if let Ok(id) = Identifier::parse(event.id()) {
        let _ = player.award_advancement(host, &id, Some("0"));
    }
}

// The machine's owner is the actual player who placed it (the UUID, not the
// current operator, or the nearest player). Use a separate key so machine NBT
// cannot accidentally overwrite other ownership from another behavior.
const OWNER: &str = "PbAdvancementOwner";
pub(crate) fn owner_uuid(tag: &mod_api::Compound) -> Option<u128> {
    crate::stocklink::uuid_from(tag.get(&OWNER.into()))
}

pub(crate) fn has_owner(tag: &mod_api::Compound) -> bool {
    owner_uuid(tag).is_some()
}

pub(crate) fn set_owner(tag: &mut mod_api::Compound, player: PlayerRef) {
    tag.insert(OWNER.into(), crate::stocklink::uuid_tag(player.uuid()));
}

const OWNED_PLACEMENTS: [&str; 35] = [
    "create:factory_gauge",
    crate::railway::station::ID,
    crate::fluids::SMART,
    crate::fluids::VALVE,
    "create:water_wheel",
    "create:large_water_wheel",
    crate::mysterious_clock::REGULAR,
    crate::mysterious_clock::ID,
    "create:mechanical_press",
    crate::processing::MILLSTONE,
    crate::processing::MIXER,
    crate::fluids::PUMP,
    crate::fluids::PIPE,
    crate::fluids::HOSE,
    crate::transport::PSI,
    crate::pfi::PFI,
    crate::transport::CHUTE,
    crate::transport::SMART_CHUTE,
    crate::mech::ENCASED_FAN,
    crate::deployer::DEPLOYER,
    crate::sawing::SAW,
    crate::fluids::SPOUT,
    crate::fluids::DRAIN,
    crate::crafter::ID,
    crate::engine::ID,
    crate::whistle::ID,
    crate::fluids::TANK,
    crate::fluids::CREATIVE_TANK,
    crate::bearing::WINDMILL,
    crate::bearing::MECHANICAL,
    crate::bearing::CLOCKWORK,
    crate::bearing::PULLEY,
    crate::crushing::WHEEL,
    crate::kinetic_milestones::CONTROLLER,
    crate::kinetic_milestones::GAUGE,
];

struct PlacementOwner;
#[mod_api::horizon_part]
impl mod_api::ItemPart for PlacementOwner {
    fn on_block_placed_by(
        &self,
        host: &mut dyn ServerHost,
        e: &mut mod_api::OnBlockPlacedByEvent<'_>,
    ) {
        let Some(player) = e.placer else { return };
        let Some(level) = player.entity().level(&*host) else {
            return;
        };
        let Some(state) = host.block_state_string(e.state) else {
            return;
        };
        let block = crate::kinetics::block_of(&state);
        if !(OWNED_PLACEMENTS.contains(&block) || crate::fluids::is_tank(block))
            || crate::plot::in_area(e.pos[0], e.pos[2])
        {
            return;
        }
        if let Some(be) = host.block_entity(level, e.pos) {
            let mut data = mod_api::Compound::new();
            set_owner(&mut data, player);
            let _ = be.merge_data(host, data);
        }
    }
}

struct CogAward;
#[mod_api::horizon_part]
impl mod_api::ItemPart for CogAward {
    fn on_block_placed_by(
        &self,
        host: &mut dyn ServerHost,
        e: &mut mod_api::OnBlockPlacedByEvent<'_>,
    ) {
        let Some(player) = e.placer else { return };
        let Some(level) = player.entity().level(&*host) else {
            return;
        };
        cog_placed(host, level, e.pos, player);
    }
}
pub(crate) fn cog_placed(
    host: &mut dyn ServerHost,
    level: mod_api::LevelRef,
    pos: [i32; 3],
    player: PlayerRef,
) {
    use crate::kinetics::{Kind, parse, unit};
    use rapier3d_f64::glamx::IVec3;
    if crate::plot::in_area(pos[0], pos[2]) {
        return;
    }
    let at = IVec3::from_array(pos);
    let read = |q| parse(&crate::transport::state_at(&*host, level, q));
    let Some(cog) = read(at) else { return };
    let expect = match cog.kind {
        Kind::Cog => Kind::LargeCog,
        Kind::LargeCog => Kind::Cog,
        _ => return,
    };
    let axes: Vec<_> = (0..3).filter(|&a| a != cog.axis).collect();
    if [-1, 1].into_iter().any(|s| {
        [-1, 1].into_iter().any(|t| {
            read(at + unit(axes[0]) * s + unit(axes[1]) * t)
                .is_some_and(|other| other.axis == cog.axis && other.kind == expect)
        })
    }) {
        award(host, player, Builtin::ShiftingGears);
    }
}

pub(crate) fn register(r: &mut dyn mod_api::Registrar) {
    crate::railway::train::register_assembly_award(train_assembled);
    for id in ["create:cogwheel", "create:large_cogwheel"] {
        let key = r.item_key(id);
        r.item_part(key, CogAward);
    }
    for id in OWNED_PLACEMENTS {
        let key = r.item_key(id);
        r.item_part(key, PlacementOwner);
    }
}

type Deferred = (mod_api::LevelRef, PlayerRef, Builtin);
static PENDING: Mutex<Vec<Deferred>> = Mutex::new(Vec::new());

pub(crate) fn owned_event(
    host: &dyn ServerHost,
    level: mod_api::LevelRef,
    state: &mod_api::Compound,
    event: Builtin,
) {
    owned_event_filtered(host, level, state, event, |_| true);
}

pub(crate) fn machine_event(
    host: &dyn ServerHost,
    level: mod_api::LevelRef,
    pos: [i32; 3],
    event: Builtin,
) {
    if !crate::plot::in_area(pos[0], pos[2])
        && let Some(state) = host.block_entity(level, pos).and_then(|be| be.data(host))
    {
        owned_event(host, level, &state, event);
    }
}

pub(crate) fn pump_speed_changed(
    host: &dyn ServerHost,
    level: mod_api::LevelRef,
    pos: [i32; 3],
    state: &mut mod_api::Compound,
    speed: f64,
) -> bool {
    const KEY: &str = "PbAdvPumpSpeed";
    if crate::plot::in_area(pos[0], pos[2]) || !state.contains_key(&OWNER.into()) {
        return false;
    }
    let now = speed.abs();
    let prev = match state.get(&KEY.into()) {
        Some(mod_api::Tag::Double(speed)) => f64::from_bits(*speed),
        _ => 0.,
    };
    if now == prev {
        return false;
    }
    state.insert(KEY.into(), mod_api::Tag::Double(now.to_bits()));
    if now != 0. {
        owned_event(host, level, state, Builtin::Pump);
    }
    true
}

pub(crate) fn crafter_speed_changed(
    host: &dyn ServerHost,
    level: mod_api::LevelRef,
    pos: [i32; 3],
    state: &mut mod_api::Compound,
    speed: f64,
) -> bool {
    const KEY: &str = "PbAdvCrafterSpeed";
    if crate::plot::in_area(pos[0], pos[2]) || !has_owner(state) {
        return false;
    }
    let prev = match state.get(&KEY.into()) {
        Some(mod_api::Tag::Double(old)) => f64::from_bits(*old),
        _ => 0.,
    };
    if speed == prev {
        return false;
    }
    state.insert(KEY.into(), mod_api::Tag::Double(speed.to_bits()));
    if speed.abs() >= 0.00001 {
        owned_event(host, level, state, Builtin::Crafter);
        if speed.abs() < 5. {
            owned_event(host, level, state, Builtin::CrafterLazy);
        }
    }
    true
}

pub(crate) fn owned_event_near(
    host: &dyn ServerHost,
    level: mod_api::LevelRef,
    state: &mod_api::Compound,
    event: Builtin,
    at: rapier3d_f64::glamx::DVec3,
    max_distance: f64,
) {
    owned_event_filtered(host, level, state, event, |p| {
        p.entity().position(host).is_some_and(|pos| {
            at.distance_squared(rapier3d_f64::glamx::DVec3::from_array(pos))
                <= max_distance * max_distance
        })
    });
}

fn train_events(carriages: usize, breakers: bool) -> [Option<Builtin>; 3] {
    if carriages == 0 {
        return [None; 3];
    }
    [
        Some(Builtin::Train),
        (carriages >= 6).then_some(Builtin::LongTrain),
        breakers.then_some(Builtin::ContraptionActors),
    ]
}

fn train_assembled(
    host: &mut dyn ServerHost,
    level: mod_api::LevelRef,
    _dimension: &str,
    owner: PlayerRef,
    carriages: usize,
    breakers: bool,
) {
    // The train journal calls this only after a successful assembly and
    // authenticated world-save receipt. Queue the actual owner's award outside
    // the journal/rail graph tick; UI requests never call this bridge.
    for event in train_events(carriages, breakers).into_iter().flatten() {
        event_for_owner(&*host, level, Some(owner.uuid()), event);
    }
}

#[cfg(test)]
#[test]
fn original_train_threshold_and_actor_conditions() {
    assert_eq!(train_events(0, true), [None; 3]);
    assert_eq!(train_events(5, false), [Some(Builtin::Train), None, None]);
    assert_eq!(
        train_events(6, true),
        [
            Some(Builtin::Train),
            Some(Builtin::LongTrain),
            Some(Builtin::ContraptionActors)
        ]
    );
}

pub(crate) fn event_for_owner(
    host: &dyn ServerHost,
    level: mod_api::LevelRef,
    owner: Option<u128>,
    event: Builtin,
) {
    queue_owner(host, level, owner, event, |_| true);
}

fn owned_event_filtered(
    host: &dyn ServerHost,
    level: mod_api::LevelRef,
    state: &mod_api::Compound,
    event: Builtin,
    within: impl Fn(PlayerRef) -> bool,
) {
    queue_owner(host, level, owner_uuid(state), event, within);
}

fn queue_owner(
    host: &dyn ServerHost,
    level: mod_api::LevelRef,
    owner: Option<u128>,
    event: Builtin,
    within: impl Fn(PlayerRef) -> bool,
) {
    if let Some(owner) = owner
        .and_then(|uuid| host.player(uuid))
        .filter(|p| p.entity().level(host) == Some(level) && within(*p))
    {
        // A block entity's own tick is a scoped loan. Run the award after that
        // loan's writes land, without a player swap during machine iteration.
        let mut pending = PENDING.lock().unwrap_or_else(|e| e.into_inner());
        let record = (level, owner, event);
        if !pending.contains(&record) {
            pending.push(record);
        }
    }
}

const TRACKS: &str = "PbAdvTracksCreated";
type TrackDelta = (mod_api::LevelRef, [i32; 3], mod_api::BlockEntityRef, u32);
static PENDING_TRACKS: Mutex<Vec<TrackDelta>> = Mutex::new(Vec::new());

pub(crate) fn tracks_made(host: &dyn mod_api::Host, result: &mod_api::ItemStack) -> u32 {
    // Original AllBlockTags.TRACKS.matches(result), not the inventory trigger's item tag.
    if host
        .item_block(result.item())
        .is_some_and(|b| host.block_in_tag(b, "create:tracks") == Some(true))
    {
        result.count()
    } else {
        0
    }
}

pub(crate) fn pressed_output(
    host: &dyn ServerHost,
    level: mod_api::LevelRef,
    pos: [i32; 3],
    tracks: u32,
) {
    if crate::plot::in_area(pos[0], pos[2]) {
        return;
    }
    let Some(press) = host.block_entity(level, pos) else {
        return;
    };
    let Some(state) = press.data(host) else {
        return;
    };
    owned_event(host, level, &state, Builtin::MechanicalPress);
    if tracks > 0 && state.contains_key(&OWNER.into()) {
        PENDING_TRACKS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push((level, pos, press, tracks));
    }
}

fn tracks_after(old: u32, produced: u32) -> (u32, bool) {
    let next = old.saturating_add(produced);
    if next >= 1000 {
        (0, true)
    } else {
        (next, false)
    }
}

pub(crate) fn flush(host: &mut dyn ServerHost, level: mod_api::LevelRef) {
    let tracks: Vec<_> = PENDING_TRACKS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .extract_if(.., |(dimension, _, _, _)| *dimension == level)
        .collect();
    for (_, pos, press, count) in tracks {
        if host.block_entity(level, pos) != Some(press)
            || !level
                .block_state(&*host, pos)
                .and_then(|s| host.block_state_string(s))
                .is_some_and(|s| crate::kinetics::block_of(&s) == "create:mechanical_press")
        {
            continue;
        }
        let Some(state) = press.data(&*host) else {
            continue;
        };
        let prior = match state.get(&TRACKS.into()) {
            Some(mod_api::Tag::Int(prior)) => (*prior).max(0) as u32,
            _ => 0,
        };
        let (next, threshold) = tracks_after(prior, count);
        let mut changed = mod_api::Compound::new();
        changed.insert(TRACKS.into(), mod_api::Tag::Int(next as i32));
        if press.merge_data(host, changed).is_ok() && threshold {
            owned_event(&*host, level, &state, Builtin::TrackCrafting);
        }
    }
    let ready: Vec<_> = PENDING
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .extract_if(.., |(dimension, _, _)| *dimension == level)
        .collect();
    for (_, player, event) in ready {
        if host.player(player.uuid()) == Some(player)
            && player.entity().level(&*host) == Some(level)
        {
            award(host, player, event);
        }
    }
}

use rapier3d_f64::glamx::IVec3;
use std::collections::HashMap;
use std::sync::LazyLock;

struct BearingWatch {
    pos: [i32; 3],
    device: mod_api::BlockEntityRef,
    joint: u64,
    expires: i64,
}
static BEARINGS: LazyLock<Mutex<HashMap<(String, u64), BearingWatch>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

pub(crate) fn watch_bearing(
    host: &dyn ServerHost,
    level: mod_api::LevelRef,
    dim: &str,
    machine: IVec3,
    child: u64,
    joint: u64,
) {
    let pos = machine.to_array();
    if crate::plot::in_area(pos[0], pos[2]) {
        return;
    }
    let Some(device) = host.block_entity(level, pos) else {
        return;
    };
    let Some(now) = level.game_time(host) else {
        return;
    };
    if device.data(host).is_some_and(|nbt| has_owner(&nbt)) {
        let mut watches = BEARINGS.lock().unwrap_or_else(|e| e.into_inner());
        watches.retain(|(d, _), watch| d != dim || watch.expires > now);
        watches.insert(
            (dim.to_owned(), child),
            BearingWatch {
                pos,
                device,
                joint,
                expires: now.saturating_add(1200),
            },
        );
    }
}

pub(crate) fn bearing_ready(
    host: &dyn ServerHost,
    level: mod_api::LevelRef,
    dim: &str,
    child: u64,
    scene: &crate::Scene,
    body: &crate::SubLevel,
) {
    let Some(watch) = BEARINGS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(&(dim.to_owned(), child))
    else {
        return;
    };
    if scene.hinge_child(watch.joint) != Some(child)
        || host.block_entity(level, watch.pos) != Some(watch.device)
    {
        return;
    }
    let Some(owner) = watch.device.data(host) else {
        return;
    };
    let Some(plot) = body.plot.filter(|_| body.plot_ready) else {
        return;
    };
    if body.visuals.is_empty() {
        return;
    }
    let mut actors = false;
    let mut sails = 0;
    for visual in &body.visuals {
        let pos = plot + visual.local;
        let Some(state) = level.block_state(host, pos.to_array()) else {
            return;
        };
        if visual.state.block() != state.block() {
            // Do not award from a partially applied/published assembly.
            return;
        }
        let block = crate::block_id(host, state);
        actors |= matches!(
            block.as_str(),
            "create:mechanical_drill"
                | "create:mechanical_saw"
                | "create:mechanical_plough"
                | "create:mechanical_harvester"
                | "create:mechanical_roller"
        );
        sails += usize::from(crate::bearing::sail_material(host, level, state, pos));
    }
    match crate::kinetics::block_of(&crate::transport::state_at(
        host,
        level,
        IVec3::from_array(watch.pos),
    )) {
        crate::bearing::WINDMILL => {
            owned_event(host, level, &owner, Builtin::Windmill);
            if sails >= 16 * 8 {
                owned_event(host, level, &owner, Builtin::WindmillMaxed);
            }
        }
        crate::bearing::CLOCKWORK => owned_event(host, level, &owner, Builtin::ClockworkBearing),
        crate::bearing::MECHANICAL => {}
        _ => return,
    }
    if actors {
        owned_event(host, level, &owner, Builtin::ContraptionActors);
    }
}

pub(crate) fn unload(dim: &str) {
    BEARINGS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .retain(|(d, _), _| d != dim);
}

pub(crate) fn clear() {
    BEARINGS.lock().unwrap_or_else(|e| e.into_inner()).clear();
    PENDING.lock().unwrap_or_else(|e| e.into_inner()).clear();
    PENDING_TRACKS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clear();
}

#[cfg(test)]
#[test]
fn track_factory_counts_real_outputs_on_one_press_and_resets() {
    assert_eq!(tracks_after(996, 3), (999, false));
    assert_eq!(tracks_after(999, 1), (0, true));
    assert_eq!(tracks_after(999, 8), (0, true));
    assert_eq!(tracks_after(0, 8), (8, false));
}
