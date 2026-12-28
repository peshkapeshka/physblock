//! Create (MIT) — MinecartContraptionItem.wrenchCanBeUsedToPickUpMinecartContraptions.
//! Create (MIT) — MechanicalCrafterBlock.onRemove.
//! Create (MIT) — BlazeBurnerHandler.onThrowableImpact.
//! Create (MIT) — SequencedGearshiftScreen.
//! Create (MIT) — WhistleSoundInstance.
//! Create (MIT) — LinkedControllerItemRenderer, FluidTankBlock.updateBoilerState.
//! Create (MIT) — PlacardBlock, DeskBellBlock, TableClothBlock.getDrops, ThresholdSwitchScreen.
//! physblock 1.0 — реалистичная физика блоков для Minecraft Horizon.
//!
//! Идея та же, что у «подуровней» (sub-levels) в модах вроде Sable: группа блоков вынимается
//! из мира и становится твёрдым телом с массой, инерцией, трением и столкновениями — с миром
//! и с другими телами. Реализация своя, на Rapier (src/physics.rs); здесь — связь с игрой.
//!
//! Как пользоваться (подробно — README.md):
//!  * палка, ПКМ по постройке — постройка (без земли/камня под ней) становится физическим телом;
//!  * огненный стержень, ПКМ — толкнуть тело, на которое смотришь;
//!  * взрывы выбивают блоки физическими обломками;
//!  * `/physblock ...` — сборка области, возврат тел в мир, гравитация, настройки.
//!
//! Тела рисуются block_display-сущностями (по одной на блок), положение и поворот
//! обновляются каждый тик с интерполяцией на клиенте.

// Вывод в консоль без паники: если поток закрыт (игру запустил процесс, который уже вышел),
// std::eprintln!/println! роняют игру. Эти макросы перекрывают стандартные во всём крейте.
macro_rules! eprintln {
    ($($t:tt)*) => {{
        use std::io::Write as _;
        let _ = writeln!(std::io::stderr(), $($t)*);
    }};
}
#[allow(unused_macros)]
macro_rules! println {
    ($($t:tt)*) => {{
        use std::io::Write as _;
        let _ = writeln!(std::io::stdout(), $($t)*);
    }};
}

pub mod physics;
pub mod shape;
pub mod walk;
pub mod plot;
mod plotsrv;
mod layered_ore;
mod txundo;
mod scaffold;
mod chute;
mod cobblegen;
mod soundscape;
mod valuesettings;
mod wrenchmenu;
mod chassisrange;
pub mod client;
mod viewpoint;
pub mod look;
pub mod mobs;
mod jei;
pub mod kinetics;
mod worldshaper;
mod worldshaper_ui;
mod zapper;
mod symmetry;
mod symmetry_ui;
mod toolbox;
mod toolbelt;
mod weights;

/// Identify a radial slot from the live native Controls mappings; first match wins.
#[doc(hidden)]
pub fn toolbox_hotbar_slot(bound: &mut dyn FnMut(&str) -> bool) -> Option<usize> {
    ["key.hotbar.1", "key.hotbar.2", "key.hotbar.3", "key.hotbar.4", "key.hotbar.5",
     "key.hotbar.6", "key.hotbar.7", "key.hotbar.8"].into_iter().position(bound)
}

/// Native, scoped input lending for the original radial toolbox hotbar keys.
#[doc(hidden)]
pub fn with_toolbelt_hotbar_key(index: Option<usize>, dispatch: &mut dyn FnMut()) {
    toolbelt::ui::hotbar_key_scope(index, dispatch);
}
#[doc(hidden)]
pub fn toolbox_radial_has_view() -> bool {
    toolbelt::ui::has_view()
}
mod item_tips;
mod schematic_data;
mod schematic_io;
mod ponder;
pub mod ponder_hover;
mod ponder_story;
mod bigwheel;
mod blueprint;
mod schematics;
mod schematicannon;
mod schematic_ui;
mod schematic_preview;
mod clipboard;
mod clipboard_ui;
mod cardboard;
mod addons;
mod advancements;
pub mod manual_application;
mod super_glue;
mod symsail;
mod blockprops;
mod assembler;
mod glue_removal;
mod honey;
#[doc(hidden)]
pub mod moving_pick;
pub mod native_use;
mod plotent;
pub mod train_mining;
mod kinetic_milestones;

mod cardboard_sword;
pub mod tree_fertilizer;
mod create;
mod bearing;
mod commands;
mod contraption;
mod elevator;
mod elevator_ui;
mod actors;
mod roller;
mod logistics;
mod fx;
mod fluid_fx;
mod kinetic_fx;
mod transport;
pub mod mounted;
mod openpipe;
mod propellers;
mod deployer;
mod sawing;
mod vault;
mod redlink;
mod create_jei;
mod viewer;
#[cfg(any(test, feature = "jei"))]
#[path = "jei/sequence_scene.rs"]
mod jei_sequence_scene;
mod operators;
mod processing;
mod procrecipes;
mod materials;
mod material_special_recipes;
mod material_fluids;
mod material_potions;
mod crushing;
mod ejector;
mod clicks;
mod rope;
mod zipline;
mod wheel;
mod wheelwood;
mod redstone;
mod filters;
mod goggles;
mod cfg;
mod chainconv;
mod filterdata;
mod filterui;
mod detector;
mod placard;
mod requester;
mod shop;
mod address;
mod suggest;
mod threshold_ui;
mod sequencer;
mod sequencer_ui;
mod simulated;
mod sounds;
mod fluids;
mod pipes;
mod hose;
mod valve;
mod pfi;
mod stabil;
mod steam;
mod whistle;
mod railway;
mod sliding_doors;
mod sticker;
mod sandpaper;
mod backtank;
pub mod diving;
mod extendo;
mod portable;
mod potato;
mod controls;
mod engine;
mod arm;
mod cart;
pub mod beltinv;
pub mod machines;
pub mod createui;
pub mod create_outlines;
pub mod exception;
mod levitation;
mod levitite;
pub mod mech;
mod package;
mod packager;
mod repackager;
mod stocklink;
mod seat;
mod decor;
mod brackets;
mod girders;
mod rose_lamp;
mod mysterious_clock;
mod create_bells;
mod copycats;
mod stockcraft;
mod stockticker;
mod summary;
mod pkgentity;
mod chainpkg;
mod beltcase;
mod tunnel;
mod hatch;
mod creative;
mod factory;
mod factory_ui;
mod controller;
mod lectern;
pub mod api;
mod balloon;
mod gusts;
mod hotair;
mod aerosound;
mod bigcannon;
mod bigprops;
mod burner;
mod flapdisplay;
mod crafter;
mod valueboard;
mod displaylink;
mod nixie;
mod frogport;
mod auger;
mod borehead;
mod docking;
mod merging_glue;
mod spring;
mod steering;
mod swivel;
mod torsion;
mod transmission;

use mod_api::HostBlockStates;
use mod_api::{
    ClientDisconnectingEvent, ClientHost, CrosshairTarget, ClientLevelUnloadEvent, ClientTickPostEvent, Hand, InteractionKey,
    InteractionKeyMappingTriggeredEvent, PayloadId, Registrar, RegistrationContext, ToClient, ToServer,
};
use mod_api::{
    self, BlockState, BlockUpdateFlags, CommandArgumentValue, CommandSource, DisplayRef, EntityRef,
    ExplosionDetonateEvent, Flow, Hooks, Host, HostSide, LevelRef, LevelTickPreEvent, PlayerLoggedInEvent,
    PlayerRef, RegisterCommandsEvent, RightClickBlockEvent, RightClickItemEvent, RunModCommandEvent,
    ServerHost, ServerStoppingEvent, Text, Transformation,
};
use physics::{BlockSpec, BodyPose, Box6, Material, Scene};
use rapier3d_f64::glamx::{DQuat, DVec3, IVec3};
use std::collections::{HashMap, HashSet};
use std::sync::{LazyLock, Mutex, OnceLock};

const TAG: &str = "physblock";
const DT: f64 = 0.05;
const SUBSTEPS: u32 = 2;
/// Предел клеток в предмете с постройкой и при обходе клея.
const MAX_ASSEMBLE: usize = 4096;
const MAX_BODIES: usize = 256;
const DEBRIS_PER_EXPLOSION: usize = 48;
/// Порог движения тела для рассылки и отрисовки (блоки, градусы): дрожание меньше не видно и
/// не передаётся.
const POSE_EPS_MOVE: f64 = 0.004;
const POSE_EPS_DEG: f64 = 0.15;
/// Досягаемость клика по телу.
const REACH: f64 = 5.0;

// ───────────────────────── состояние ─────────────────────────

struct Visual {
    local: IVec3,
    state: BlockState,
    uid: u64,
    display: Option<DisplayRef>,
    /// Блок едет поршнем: (откуда, в клетках тела относительно своей клетки; тик начала).
    slide: Option<(DVec3, u64)>,
    /// Освещение, выставленное display-сущности (свет блока, неба). Не используется: тела
    /// клиент рисует сам и освещает по миру.
    #[allow(dead_code)]
    light: Option<(u8, u8)>,
}

/// Блок, который поршень убирает с тела (втягивающаяся голова): его display доезжает до
/// места и исчезает.
struct Ghost {
    body: u64,
    display: DisplayRef,
    local: IVec3,
    /// Куда едет, в клетках тела.
    to: DVec3,
    start: u64,
    /// Display уже сделан видимым (у блоков тела он невидим).
    shown: bool,
}

/// Ход поршня: 2 тика (прогресс 0 → 0.5 → 1), как у ванильного движущегося блока.
const SLIDE_TICKS: f64 = 2.0;

/// Сдвиг едущего поршнем блока на тике `tick` (начал с `from` на тике `start`). None — доехал.
fn slide_offset(from: DVec3, start: u64, tick: u64) -> Option<DVec3> {
    let k = 1.0 - tick.saturating_sub(start) as f64 / SLIDE_TICKS;
    (k > 0.0).then(|| from * k)
}

struct SubLevel {
    visuals: Vec<Visual>,
    last_pose: Option<BodyPose>,
    /// Тег скорости тела (pbm…) на первой display-сущности: после перезагрузки мира тело
    /// продолжает двигаться (Sable сохраняет 90 % скорости).
    motion_tag: Option<String>,
    /// Ревизия формы: меняется при каждой правке, клиенты получают форму заново.
    rev: u64,
    /// Точка локальной сетки, в которой стоят все display-сущности тела: центр масс при
    /// создании тела. Она внутри тела (свет для блоков берётся оттуда) и не сдвигается при
    /// правке, в отличие от текущего центра масс, поэтому правка не трогает остальные блоки.
    anchor: DVec3,
    /// Форма для столкновений сущностей на сервере (ревизия, форма).
    shape: Option<(u64, std::sync::Arc<shape::BodyShape>)>,
    /// Начало участка тела (plot.rs): блок `local` стоит там в `plot + local`.
    plot: Option<IVec3>,
    /// Участок загружен и заполнен: действия с блоками идут через него.
    plot_ready: bool,
    /// Тело вращает подшипник (src/bearing.rs): где он (в мире или на участке другого тела) и
    /// клетка тела, стоявшая перед ним при сборке.
    bearing: Option<(IVec3, IVec3)>,
    /// Склеенные области тела в его сетке, пока участок не готов; потом они — метки на участке
    /// (`create::body_glue`).
    bearing_glue: Vec<create::GlueBox>,
    /// Теги подшипника уже на display-сущностях тела (по ним он найдётся после перезапуска).
    bearing_tagged: bool,
    /// Доп. данные механизма (тег pbbx): x — роль (0 — постройка, 1 — минутная стрелка часов),
    /// y — ход поршня/шкива.
    bearing_x: IVec3,
    /// Клетка (мира или участка родителя), куда при разборке блок не ставится: там сам
    /// механизм (голова поршня внутри него, магнит в шкиве).
    skip: Option<IVec3>,
    /// Постройка едет на вагонетке (src/cart.rs).
    cart: Option<cart::CartLink>,
    train: Option<u128>,
    /// Вагон в портале: какая его часть видна в этом измерении.
    clip: Option<railway::train::halves::Clip>,
    named: simulated::names::Named,
}

static REV: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

fn next_rev() -> u64 {
    REV.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

impl SubLevel {
    fn new(visuals: Vec<Visual>, anchor: DVec3) -> Self {
        Self {
            visuals,
            last_pose: None,
            motion_tag: None,
            rev: next_rev(),
            anchor,
            shape: None,
            plot: None,
            plot_ready: false,
            bearing: None,
            bearing_glue: Vec::new(),
            bearing_tagged: false,
            bearing_x: IVec3::ZERO,
            skip: None,
            cart: None,
            train: None,
            clip: None,
            named: Default::default(),
        }
    }
    /// Увезённый клей, обрезанный до блоков тела.
    fn taken_glue(&self) -> Vec<create::GlueBox> {
        self.bearing_glue.iter().filter_map(|b| b.cropped(self.visuals.iter().map(|v| v.local))).collect()
    }
}

/// Что уже отправлено одному игроку.
#[derive(Default)]
struct Seen {
    seat: Option<client::SeatMsg>,
    dim: String,
    shapes: HashMap<u64, u64>,
    panels: HashMap<u64, controls::PanelMsg>,
    train_control: Option<i64>,
    poses: HashMap<u64, [f64; 7]>,
    /// Виды клеток тел, отправленные игроку: тело → клетка → (блок, ход поршня).
    looks: HashMap<u64, HashMap<IVec3, (BlockState, Option<(DVec3, u64)>)>>,
}

struct Debris {
    pos: IVec3,
    center: DVec3,
    power: f64,
}

/// Физика одного измерения.
struct LevelWorld {
    scene: Scene,
    subs: HashMap<u64, SubLevel>,
    /// uid display-сущности, которую ещё надо найти -> (тело, тик запроса).
    pending: HashMap<u64, (u64, u64)>,
    debris: Vec<Debris>,
    tick: u64,
    /// Позы тел до шага физики прошлого тика (для предметов, едущих на телах).
    older: HashMap<u64, BodyPose>,
    /// Участки, которые ждут загрузки чанков.
    jobs: Vec<plotsrv::Job>,
    /// Блоки, уезжающие с тел поршнем.
    ghosts: Vec<Ghost>,
    /// Секции мира, прочитанные, пока их чанк не был загружен (считаются сплошными).
    provisional: HashSet<IVec3>,
    /// Последний толчок рукой каждого игрока (тик).
    punches: HashMap<PlayerRef, u64>,
    /// Звуки ударов: (тело или мир, клетка) → тик последнего звука.
    bumps: HashMap<(Option<u64>, IVec3), u64>,
    /// Верх измерения (для давления воздуха).
    top_y: f64,
}

impl LevelWorld {
    fn new() -> Self {
        Self {
            scene: Scene::new(),
            subs: HashMap::new(),
            pending: HashMap::new(),
            debris: Vec::new(),
            tick: 0,
            older: HashMap::new(),
            jobs: Vec::new(),
            ghosts: Vec::new(),
            bumps: HashMap::new(),
            punches: HashMap::new(),
            provisional: HashSet::new(),
            top_y: 320.0,
        }
    }
}

struct Settings {
    gravity: f64,
    debris: bool,
    carry_players: bool,
    debug: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self { gravity: physics::SABLE_GRAVITY, debris: false, carry_players: true, debug: false }
    }
}

#[derive(Default)]
struct State {
    worlds: HashMap<String, LevelWorld>,
    settings: Settings,
    next_uid: u64,
    seen: HashMap<PlayerRef, Seen>,
    /// Кто какой блок тела сейчас ломает.
    mining: HashMap<PlayerRef, plotsrv::Mining>,
    /// До какого тика игрок не может ломать (после сломанного блока).
    mine_wait: HashMap<PlayerRef, u64>,
    /// Тела, созданные последней сборкой (`assemble_as`).
    last_made: Vec<u64>,
}

#[derive(Default)]
struct Mod;

/// Состояние мода. Статическое, чтобы обработчик пакета клика мог выполнить действие сразу,
/// не дожидаясь тика уровня.
static STATE: LazyLock<Mutex<State>> = LazyLock::new(|| Mutex::new(State::default()));

fn state() -> std::sync::MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

// ───────────────────────── материалы ─────────────────────────

/// Плотность (т/м³), трение и упругость по id блока. Числа близки к реальным материалам.
fn material_for(id: &str) -> Material {
    if let Some(m) = api::materials::of(id) {
        return m;
    }
    let path = id.split(':').nth(1).unwrap_or(id);
    let has = |s: &str| path.contains(s);
    let any = |list: &[&str]| list.iter().any(|s| path.contains(s));
    let is = |list: &[&str]| list.contains(&path);
    const WOODS: &[&str] = &["oak", "spruce", "birch", "jungle", "acacia", "mangrove", "cherry", "bamboo", "crimson", "warped"];
    let wooden = any(WOODS);
    // Массы — по тегам Sable (data/sable/tags/block): сверхлёгкие перекрывают остальные
    // (priority 1001), «обычные» каменные плиты — исключение из лёгких плит.
    let super_light = has("wool") || has("carpet") || has("leaves") || has("sapling") || has("candle") || has("pane")
        || has("fence") || has("trapdoor") || has("door") || has("ladder") || has("_bars") || path == "iron_bars"
        || (wooden && (has("slab") || has("stairs")))
        || is(&["cocoa", "lily_pad", "big_dripleaf", "turtle_egg", "snow", "bamboo", "sea_pickle", "chain", "lightning_rod", "flower_pot", "end_rod", "lantern", "soul_lantern", "repeater", "comparator", "clipboard", "redstone_link", "copycat_step", "copycat_panel"])
        || has("sail") || has("table_cloth") || has("nameplate") || path == "swivel_bearing_link_block" || has("linked_receiver") || (path.ends_with("_handle") && !has("valve_handle"));
    let weightless = is(&["rope", "pulley_magnet"]);
    let normal_slab = is(&["stone_slab", "cobblestone_slab", "mossy_cobblestone_slab", "granite_slab", "diorite_slab", "andesite_slab", "cobbled_deepslate_slab", "tuff_slab", "blackstone_slab"]);
    let light = has("planks") || has("_log") || has("_wood") || has("stem") || has("hyphae") || has("slab") || has("stairs")
        || is(&["piston_head", "barrel", "chest", "trapped_chest", "bamboo_block", "stripped_bamboo_block", "belt", "track", "nixie_tube", "desk_bell", "piston_extension_pole", "turntable", "andesite_funnel", "brass_funnel", "factory_gauge", "display_link", "stock_link", "cardboard_block", "bound_cardboard_block", "shaft", "cogwheel", "large_cogwheel", "hand_crank", "spring", "paired_docking_connector", "steering_wheel"])
        || has("encased_") || has("cluster") || has("valve_handle") || has("seat");
    let super_heavy = (path.ends_with("_block") && any(&["iron", "gold", "diamond", "emerald", "netherite", "lapis", "redstone", "coal", "raw_", "amethyst", "quartz"]) && !is(&["quartz_block", "amethyst_block"]))
        || has("anvil") || path == "heavy_core";
    let heavy = is(&["stone", "cobblestone", "mossy_cobblestone", "cobbled_deepslate", "deepslate", "granite", "diorite", "andesite", "tuff", "infested_stone", "blackstone", "basalt", "smooth_basalt", "polished_basalt", "obsidian", "crying_obsidian"]);
    let mass = if path == "bedrock" {
        1000.0
    } else if weightless {
        0.0
    } else if super_light {
        0.25
    } else if normal_slab {
        1.0
    } else if super_heavy {
        4.0
    } else if heavy {
        2.0
    } else if light || path == "flywheel" && false {
        0.5
    } else if path == "flywheel" {
        4.0
    } else {
        1.0
    };
    // Трение — множитель Sable: лёд 0, липкие 1.65, грязь 0.25, точило 0.05.
    let friction = if has("ice") && !has("slice") {
        0.0
    } else if is(&["soul_sand", "soul_soil", "honey_block", "cactus", "belt"]) || has("tread_plate") {
        1.65
    } else if path == "mud" {
        0.25
    } else if path == "grindstone" {
        0.05
    } else {
        1.0
    };
    let restitution = if path == "slime_block" { 0.5 } else { 0.0 };
    // Объём для плавучести: плиты и ступени — половина, тонкие блоки — четверть.
    let quarter = has("fence") || has("trapdoor") || has("door") || has("carpet") || has("candle") || has("pane") || has("ladder") || has("_bars")
        || is(&["iron_bars", "cocoa", "bamboo", "sea_pickle", "chain", "lightning_rod", "flower_pot", "end_rod", "lantern", "soul_lantern", "repeater", "comparator", "clipboard", "redstone_link", "copycat_step", "copycat_panel"]);
    let volume = if quarter { 0.25 } else if has("slab") || has("stairs") { 0.5 } else { 1.0 };
    // Хрупкие блоки Sable (`sable:fragile`): от сильного удара ломаются.
    let fragile = has("leaves") || path == "bamboo" || path == "melon" || path == "pumpkin" || path == "carved_pumpkin" || path == "jack_o_lantern"
        || path == "cactus" || path == "ice" || path == "frosted_ice" || path == "lily_pad";
    Material { mass, friction, restitution, volume, fragile, brittle: false }
}

fn is_air(id: &str) -> bool {
    matches!(id, "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air")
}

fn is_fluid_block(id: &str) -> bool {
    matches!(id, "minecraft:water" | "minecraft:lava" | "minecraft:bubble_column")
}

// ───────────────────────── мелочи ─────────────────────────

fn v3(a: [f64; 3]) -> DVec3 {
    DVec3::new(a[0], a[1], a[2])
}

fn arr(v: DVec3) -> [f64; 3] {
    [v.x, v.y, v.z]
}

fn arr_i(v: IVec3) -> [i32; 3] {
    [v.x, v.y, v.z]
}

fn quat_f32(q: DQuat) -> [f32; 4] {
    [q.x as f32, q.y as f32, q.z as f32, q.w as f32]
}

fn block_id(host: &dyn Host, state: BlockState) -> String {
    state.block().id(host)
}

/// The block a player is breaking and its data: the game has already removed it when the drops are rolled.
static BROKEN: Mutex<Option<(String, [i32; 3], mod_api::Compound)>> = Mutex::new(None);

fn remember_broken(host: &dyn ServerHost, pos: [i32; 3]) {
    let dim = host.dimension().to_owned();
    let data = level_of(host, &dim).and_then(|l| host.block_entity(l, pos)).and_then(|b| b.data(host));
    *BROKEN.lock().unwrap_or_else(|e| e.into_inner()) = data.map(|d| (dim, pos, d));
}

/// The data of the block whose drops are rolled (`LootContextParams.BLOCK_ENTITY`).
pub(crate) fn dropped_data(host: &dyn Host, dim: &str, pos: [i32; 3]) -> Option<mod_api::Compound> {
    if let Some(d) = level_of(host, dim).and_then(|l| host.block_entity(l, pos)).and_then(|b| b.data(host)) {
        return Some(d);
    }
    BROKEN.lock().unwrap_or_else(|e| e.into_inner()).as_ref().filter(|(d, p, _)| d == dim && *p == pos).map(|(_, _, c)| c.clone())
}

pub(crate) fn level_of(host: &dyn Host, dim: &str) -> Option<LevelRef> {
    host.level(dim)
}

fn tell(host: &mut dyn ServerHost, player: Option<PlayerRef>, msg: &str) {
    if let Some(p) = player {
        let _ = p.tell(host, Text::literal(format!("§6[Create Rustified]§r {msg}")));
    }
}

/// Псевдослучайное число 0..1 из целого (без зависимостей от rand).
fn hash01(mut x: u64) -> f64 {
    x ^= x >> 33;
    x = x.wrapping_mul(0xff51afd7ed558ccd);
    x ^= x >> 33;
    x = x.wrapping_mul(0xc4ceb9fe1a85ec53);
    x ^= x >> 33;
    (x >> 11) as f64 / (1u64 << 53) as f64
}

/// "minecraft:oak_stairs[facing=north,half=bottom]" -> NBT block_state для /summon.
fn block_state_nbt(state_string: &str) -> String {
    let (name, props) = match state_string.find('[') {
        Some(i) => (&state_string[..i], state_string[i + 1..].trim_end_matches(']')),
        None => (state_string, ""),
    };
    let mut out = format!("{{Name:\"{name}\"");
    if !props.is_empty() {
        let list: Vec<String> = props
            .split(',')
            .filter_map(|kv| kv.split_once('='))
            .map(|(k, v)| format!("{k}:\"{v}\""))
            .collect();
        out.push_str(&format!(",Properties:{{{}}}", list.join(",")));
    }
    out.push('}');
    out
}

/// Повернуть строку состояния блока на `turns` четвертьоборотов вокруг вертикали
/// (против часовой, если смотреть сверху: north -> west -> south -> east).
/// `axis_along_first` после поворота `r`: вал остаётся на своей оси, а счёт осей идёт от новой
/// стороны (`DirectionalAxisKineticBlock.rotate`).
fn turned_along(facing: IVec3, along: bool, r: impl Fn(IVec3) -> IVec3) -> bool {
    let axis = |v: IVec3| (0..3).find(|&i| v[i] != 0).unwrap_or(1);
    let shaft = axis(r(kinetics::unit(kinetics::gauge_axis(axis(facing), along))));
    kinetics::gauge_axis(axis(r(facing)), true) == shaft
}

fn rotate_state_string(s: &str, turns: u8) -> String {
    if turns % 4 == 0 {
        return s.to_owned();
    }
    let Some(i) = s.find('[') else { return s.to_owned() };
    let name = &s[..i];
    let props = s[i + 1..].trim_end_matches(']');
    let rot_dir = |d: &str| -> String {
        let order = ["north", "west", "south", "east"];
        match order.iter().position(|o| *o == d) {
            Some(k) => order[(k + turns as usize) % 4].to_owned(),
            None => d.to_owned(),
        }
    };
    let mut kv: Vec<(String, String)> = props
        .split(',')
        .filter_map(|p| p.split_once('='))
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .collect();
    // Стороны соединений (заборы, стены): north/east/south/west=... — переставить ключи.
    let sides: HashMap<String, String> = kv
        .iter()
        .filter(|(k, _)| ["north", "east", "south", "west"].contains(&k.as_str()))
        .cloned()
        .collect();
    for (k, v) in kv.iter_mut() {
        match k.as_str() {
            "facing" | "horizontal_facing" => *v = rot_dir(v),
            // Четверть оборота меняет местами x и z, и первой становится другая ось.
            "axis_along_first" if turns % 2 == 1 => *v = (v != "true").to_string(),
            "axis" if turns % 2 == 1 => {
                *v = match v.as_str() {
                    "x" => "z".into(),
                    "z" => "x".into(),
                    o => o.into(),
                }
            }
            "rotation" => {
                if let Ok(r) = v.parse::<u32>() {
                    // 16 шагов по часовой; наш поворот — против часовой.
                    *v = ((r + 16 - 4 * turns as u32) % 16).to_string();
                }
            }
            "north" | "east" | "south" | "west" => {
                // Новое значение стороны k берётся у стороны, которая в неё повернулась.
                let order = ["north", "west", "south", "east"];
                let idx = order.iter().position(|o| *o == k.as_str()).unwrap();
                let from = order[(idx + 4 - turns as usize % 4) % 4];
                if let Some(val) = sides.get(from) {
                    *v = val.clone();
                }
            }
            _ => {}
        }
    }
    let joined: Vec<String> = kv.into_iter().map(|(k, v)| format!("{k}={v}")).collect();
    format!("{name}[{}]", joined.join(","))
}

/// Состояние блока, повёрнутого вместе с постройкой на `q` (кратный 90° поворот вокруг любой
/// оси, как `StructureTransform` в Create): варианты от лучшего к запасному — первый, который
/// знает игра, и ставится.
fn rotate_state_q(s: &str, q: DQuat) -> Vec<String> {
    let r = |v: IVec3| (q * v.as_dvec3()).round().as_ivec3();
    if let Some(s) = addons::crafts::servo::turned(s, r) {
        return vec![s];
    }
    let up = r(IVec3::Y);
    if up == IVec3::Y {
        let fwd = q * DVec3::Z;
        let turns = (((fwd.x.atan2(fwd.z) / std::f64::consts::FRAC_PI_2).round() as i32).rem_euclid(4)) as u8;
        return vec![rotate_state_string(s, turns)];
    }
    let Some(i) = s.find('[') else { return vec![s.to_owned()] };
    let name = &s[..i];
    let kv: Vec<(String, String)> = s[i + 1..].trim_end_matches(']').split(',').filter_map(|p| p.split_once('=')).map(|(k, v)| (k.to_owned(), v.to_owned())).collect();
    let get = |k: &str| kv.iter().find(|(kk, _)| kk == k).map(|(_, v)| v.clone());
    const DIRS: [(&str, IVec3); 6] =
        [("north", IVec3::NEG_Z), ("south", IVec3::Z), ("west", IVec3::NEG_X), ("east", IVec3::X), ("up", IVec3::Y), ("down", IVec3::NEG_Y)];
    let vec_of = |n: &str| DIRS.iter().find(|d| d.0 == n).map(|d| d.1);
    let name_of = |v: IVec3| DIRS.iter().find(|d| d.1 == v).map(|d| d.0.to_owned());
    let flipped = up == IVec3::NEG_Y;
    let mut out = kv.clone();
    let set = |out: &mut Vec<(String, String)>, k: &str, v: String| {
        if let Some(e) = out.iter_mut().find(|(kk, _)| kk == k) {
            e.1 = v;
        }
    };
    let half_vec = |v: &str| match v {
        "top" => Some(IVec3::Y),
        "bottom" => Some(IVec3::NEG_Y),
        _ => None,
    };
    let facing = get("facing").and_then(|f| vec_of(&f));
    let half = get("half").and_then(|h| half_vec(&h));
    if let (Some(f), Some(h), Some(_)) = (facing, half, get("shape")) {
        // Ступени — объединение половин «к facing» и «к half»: после поворота вертикальная
        // из двух — половина, горизонтальная — направление.
        let (f2, h2) = (r(f), r(h));
        let (nf, nh) = if h2.y != 0 { (f2, h2) } else { (h2, f2) };
        if let Some(n) = name_of(nf) {
            set(&mut out, "facing", n);
        }
        set(&mut out, "half", if nh.y > 0 { "top".into() } else { "bottom".into() });
    } else if let (Some(face), Some(f)) = (get("face"), facing) {
        // Кнопки, рычаги: сторона крепления и направление.
        let attach = match face.as_str() {
            "floor" => IVec3::NEG_Y,
            "ceiling" => IVec3::Y,
            _ => -f,
        };
        let (a2, f2) = (r(attach), r(f));
        if a2.y != 0 {
            set(&mut out, "face", if a2.y < 0 { "floor".into() } else { "ceiling".into() });
            let horiz = if f2.y == 0 { f2 } else { r(if face == "wall" { IVec3::NEG_Y } else { IVec3::Z }) };
            if let Some(n) = name_of(if horiz.y == 0 { horiz } else { IVec3::NEG_Z }) {
                set(&mut out, "facing", n);
            }
        } else {
            set(&mut out, "face", "wall".into());
            if let Some(n) = name_of(-a2) {
                set(&mut out, "facing", n);
            }
        }
    } else {
        if let Some(f) = facing
            && let Some(n) = name_of(r(f))
        {
            set(&mut out, "facing", n);
        }
        if flipped {
            for k in ["half", "type"] {
                match get(k).as_deref() {
                    Some("top") => set(&mut out, k, "bottom".into()),
                    Some("bottom") => set(&mut out, k, "top".into()),
                    _ => {}
                }
            }
        }
    }
    if let (Some(f), Some(a)) = (facing, get("axis_along_first")) {
        set(&mut out, "axis_along_first", turned_along(f, a == "true", r).to_string());
    }
    if let Some(a) = get("axis")
        && let Some(k) = ["x", "y", "z"].iter().position(|x| *x == a)
    {
        let v = r(kinetics::unit(k)).abs();
        let n = (0..3).find(|&i| v[i] != 0).unwrap_or(k);
        set(&mut out, "axis", ["x", "y", "z"][n].into());
    }
    // Стороны соединений (заборы, стены, провода): значение стороны берётся у той, что в неё
    // повернулась.
    for (k, v) in &kv {
        if let Some(d) = vec_of(k)
            && let Some(to) = name_of(r(d))
            && kv.iter().any(|(kk, _)| *kk == to)
        {
            set(&mut out, &to, v.clone());
        }
    }
    let join = |o: &Vec<(String, String)>| format!("{name}[{}]", o.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join(","));
    // Запасные: направление прежнее (блок с одними горизонтальными направлениями).
    let mut keep_facing = out.clone();
    if let Some(f) = get("facing") {
        set(&mut keep_facing, "facing", f);
    }
    vec![join(&out), join(&keep_facing), s.to_owned()]
}

/// Настоящие коробки столкновения блока относительно его угла.
fn block_boxes(host: &dyn Host, level: LevelRef, p: IVec3) -> Vec<Box6> {
    let f = p.as_dvec3();
    let aabb = [f.x + 1e-4, f.y + 1e-4, f.z + 1e-4, f.x + 1.0 - 1e-4, f.y + 1.0 - 1e-4, f.z + 1.0 - 1e-4];
    level
        .collision_boxes(host, aabb)
        .unwrap_or_default()
        .into_iter()
        .filter(|b| DVec3::new(b[0], b[1], b[2]).floor().as_ivec3() == p)
        .map(|b| [b[0] - f.x, b[1] - f.y, b[2] - f.z, b[3] - f.x, b[4] - f.y, b[5] - f.z])
        .collect()
}

/// Отвечает ли блок на ПКМ (тогда ПКМ с блоком в руке не ставит блок, а нажимает его).
fn is_interactive(host: &dyn Host, state: BlockState) -> bool {
    let id = block_id(host, state);
    host.block_states().has_block_entity(state).unwrap_or(false)
        || ["door", "gate", "lever", "button", "repeater", "comparator", "note_block", "bell", "daylight_detector", "crafting_table", "anvil", "table", "loom", "stonecutter", "grindstone", "cake"]
            .iter()
            .any(|k| id.contains(k))
}

/// Можно ли этот блок забрать в тело.
fn movable(host: &dyn Host, state: BlockState) -> bool {
    let id = block_id(host, state);
    if is_air(&id) || is_fluid_block(&id) {
        return false;
    }
    // Поршень в движении — временный блок, его не забрать.
    if id == "minecraft:moving_piston" || id == cart::ANCHOR {
        return false;
    }
    host.block_states().destroy_speed(state).is_some_and(|s| s >= 0.0)
}

// ───────────────────────── создание и удаление тел ─────────────────────────

impl State {
    fn world(&mut self, dim: &str) -> &mut LevelWorld {
        let g = self.settings.gravity;
        self.worlds.entry(dim.to_owned()).or_insert_with(|| {
            let mut w = LevelWorld::new();
            w.scene.set_gravity(g);
            w
        })
    }

    /// Новый uid блока. Начинается от времени запуска, чтобы не совпасть с uid,
    /// сохранёнными в мире прошлыми запусками.
    fn new_uid(&mut self) -> u64 {
        if self.next_uid == 0 {
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_micros() as u64);
            self.next_uid = now;
        }
        self.next_uid += 1;
        self.next_uid
    }

    fn total_bodies(&self) -> usize {
        self.worlds.values().map(|w| w.scene.body_count()).sum()
    }

    /// Вынуть блоки `cells` из мира и сделать из каждой связной группы тело.
    /// Возвращает число созданных тел и блоков.
    fn assemble(
        &mut self,
        host: &mut dyn ServerHost,
        dim: &str,
        cells: &[IVec3],
        linvel: impl Fn(DVec3) -> DVec3,
        angvel: impl Fn(DVec3) -> DVec3,
        // Заводить ли телам участки (обломкам взрыва не нужно: это лишние далёкие чанки).
        with_plot: bool,
    ) -> (usize, usize) {
        self.assemble_as(host, dim, cells, linvel, angvel, with_plot, false, None)
    }

    /// Все блоки `cells` — одно тело, даже не касающиеся друг друга (физический сборщик:
    /// склеенное медовым клеем держится вместе и по диагоналям).
    fn assemble_one(&mut self, host: &mut dyn ServerHost, dim: &str, cells: &[IVec3]) -> (usize, usize) {
        self.assemble_as(host, dim, cells, |_| DVec3::ZERO, |_| DVec3::ZERO, true, true, None)
    }

    #[allow(clippy::too_many_arguments)]
    fn assemble_as(
        &mut self,
        host: &mut dyn ServerHost,
        dim: &str,
        cells: &[IVec3],
        linvel: impl Fn(DVec3) -> DVec3,
        angvel: impl Fn(DVec3) -> DVec3,
        with_plot: bool,
        one_body: bool,
        // Клетки — на участке тела (начало участка `base`), а новое тело встаёт туда, где
        // они видны на этом теле (поза `pose`).
        on_body: Option<(BodyPose, IVec3)>,
    ) -> (usize, usize) {
        self.last_made.clear();
        let Some(level) = level_of(&*host, dim) else { return (0, 0) };
        let Some(air) = host.block_state_id("minecraft:air") else { return (0, 0) };

        // Прочитать блоки (до удаления: форма, состояние и данные блок-сущности — содержимое
        // сундука, топливо печи).
        let mut blocks: HashMap<IVec3, (BlockState, Vec<Box6>, String)> = HashMap::new();
        let mut data: HashMap<IVec3, mod_api::Compound> = HashMap::new();
        for &p in cells {
            let Some(state) = level.block_state(&*host, arr_i(p)) else { continue };
            // The physics assembler takes glued water and lava along (`SimAssemblyContraption`).
            let liquid = one_body && is_fluid_block(&block_id(&*host, state));
            if !liquid && !movable(&*host, state) {
                continue;
            }
            let boxes = block_boxes(&*host, level, p);
            let Some(s) = host.block_state_string(state) else { continue };
            if let Some(d) = host.block_entity(level, arr_i(p)).and_then(|be| be.data(&*host)) {
                // Без участка содержимое некуда деть: такой блок остаётся ванили (взрыв).
                if !with_plot {
                    continue;
                }
                data.insert(p, d);
            }
            blocks.insert(p, (state, boxes, s));
        }
        let shape = level.dimension_shape(&*host);
        let (min_y, max_y) = shape.map_or((-64, 320), |s| (s.min_y, s.min_y + s.height));
        let set: HashSet<IVec3> = blocks.keys().copied().collect();
        let comps = if one_body { vec![set.iter().copied().collect()] } else { physics::connected_components(&set) };

        let mut made = 0;
        let mut total = 0;
        for comp in comps {
            if self.total_bodies() >= MAX_BODIES {
                break;
            }
            let min = comp.iter().copied().reduce(|a, b| a.min(b)).unwrap();
            let specs: Vec<BlockSpec> = comp
                .iter()
                .map(|p| {
                    let (state, boxes, _) = &blocks[p];
                    BlockSpec {
                        local: *p - min,
                        boxes: boxes.clone(),
                        material: weights::of(&*host, *state),
                    }
                })
                .collect();
            let center = comp.iter().map(|p| p.as_dvec3() + 0.5).sum::<DVec3>() / comp.len() as f64;

            // Сначала убрать блоки из мира (иначе тело родится внутри своей же копии).
            // Содержимое блок-сущностей не высыпается: оно переедет на участок. Хрупкое — раньше
            // своей опоры, иначе оно выпадет (`Contraption.removeBlocksFromWorld`).
            let mut order: Vec<&IVec3> = comp.iter().collect();
            order.sort_by_key(|p| !contraption::brittle(&blocks[*p].2));
            for p in order {
                let _ = level.set_block(
                    host,
                    arr_i(*p),
                    air,
                    BlockUpdateFlags::CLIENTS | BlockUpdateFlags::SUPPRESS_DROPS | BlockUpdateFlags::SKIP_BLOCK_ENTITY_SIDE_EFFECTS,
                );
            }
            let hi = comp.iter().copied().reduce(|a, b| a.max(b)).unwrap() - min;
            plot::bind_world(host.world_dir());
            let base = with_plot.then(|| plot::base(dim, self.new_uid(), IVec3::ZERO, hi, min_y, max_y));
            let world = self.world(dim);
            // Секции, которые тело задевает, перечитаются: старые содержат вынутые блоки.
            let (origin, rotation) = match on_body {
                Some((pose, base)) => (pose.to_world((min - base).as_dvec3()), pose.rotation),
                None => (min.as_dvec3(), DQuat::IDENTITY),
            };
            let Some(id) = world.scene.add_body(&specs, origin, rotation, linvel(center), angvel(center)) else {
                continue;
            };
            self.last_made.push(id);
            let world = self.world(dim);
            let pose = world.scene.pose(id).unwrap();
            let mut visuals = Vec::with_capacity(comp.len());
            for p in &comp {
                let uid = self.new_uid();
                let (state, boxes, sstr) = &blocks[p];
                visuals.push(Visual { local: *p - min, state: *state, uid, display: None, slide: None, light: None });
                summon_visual(host, dim, &pose, pose.com_local, *p - min, sstr, uid, boxes, base);
            }
            let write: Vec<(IVec3, BlockState, Option<mod_api::Compound>)> =
                comp.iter().map(|p| (*p - min, blocks[p].0, data.remove(p))).collect();
            let world = self.world(dim);
            let tick = world.tick;
            for v in &visuals {
                world.pending.insert(v.uid, (id, tick));
            }
            if on_body.is_none() {
                for v in &visuals {
                    if seat::is_seat(&block_id(&*host, v.state)) {
                        seat::board(host, dim, level, v.uid, min + v.local);
                    }
                }
            }
            let mut sub = SubLevel::new(visuals, pose.com_local);
            sub.plot = base;
            world.subs.insert(id, sub);
            if let Some(base) = base {
                world.jobs.push(plotsrv::Job::new(base, IVec3::ZERO, hi, Some(write), tick));
                // Держатели верёвок переехали на участок — концы верёвок с ними.
                let moves = comp.iter().map(|p| (*p, base + (*p - min))).collect();
                rope::moved(dim, &moves);
                bearing::moved(host, dim, world, &moves);
            }
            // Перечитать мир вокруг: в нём только что появились пустоты.
            let keys: Vec<IVec3> = world.scene.needed_sections(2.0, true).into_iter().collect();
            for k in keys {
                if reload_section(&*host, level, world, k) {
                    world.provisional.insert(k);
                }
            }
            made += 1;
            total += comp.len();
        }
        (made, total)
    }
}

/// Создать display-сущность блока: сразу с нужным блоком, смещением и поворотом,
/// чтобы он был виден с первого кадра. Ссылку на неё найдём по тегу на следующем тике.
/// Display-сущность блока `local` тела. Все сущности тела стоят в его опорной точке `anchor`
/// (см. `SubLevel::anchor`); новая рождается в своей клетке и переезжает в опорную точку,
/// когда найдена (`tick_world`).
fn summon_visual(host: &mut dyn ServerHost, dim: &str, pose: &BodyPose, anchor: DVec3, local: IVec3, state_string: &str, uid: u64, boxes: &[Box6], plot: Option<IVec3>) {
    summon_visual_at(host, dim, pose, anchor, local, DVec3::ZERO, state_string, uid, boxes, plot)
}

/// То же, но блок показан сдвинутым на `shift` клеток (едет поршнем).
#[allow(clippy::too_many_arguments)]
fn summon_visual_at(host: &mut dyn ServerHost, dim: &str, pose: &BodyPose, _anchor: DVec3, local: IVec3, shift: DVec3, state_string: &str, uid: u64, boxes: &[Box6], plot: Option<IVec3>) {
    let mut shape = shape_tag(boxes).map(|t| format!(",\"{t}\"")).unwrap_or_default();
    shape.push_str(&format!(",\"{}\"", cell_tag("pbl", local)));
    if let Some(b) = plot {
        shape.push_str(&format!(",\"{}\"", cell_tag("pbq", b)));
    }
    // Сущность рождается в углу своей клетки, со сдвигом 0, а не в опорной точке тела.
    // Клиент до своего первого тика рисует новую display-сущность без трансформации, то
    // есть в точке самой сущности: из опорной точки блок мелькал в центре тела. Найденную
    // сущность `tick_world` переносит в опорную точку, а сдвиг — на клетку, оба с
    // интерполяцией в 1 тик (заданы здесь, до переноса): сумма не меняется, блок стоит.
    let at = pose.to_world(local.as_dvec3() + shift);
    let q = pose.rotation;
    let cmd = format!(
        "execute in {dim} run summon minecraft:block_display {:.4} {:.4} {:.4} \
         {{Tags:[\"{TAG}\",\"{TAG_V}\",\"pb{uid}\"{shape}],teleport_duration:1,interpolation_duration:1,view_range:0f,\
         block_state:{},transformation:{{translation:[0f,0f,0f],\
         left_rotation:[{:.6}f,{:.6}f,{:.6}f,{:.6}f],scale:[1f,1f,1f],right_rotation:[0f,0f,0f,1f]}}}}",
        at.x, at.y, at.z,
        block_state_nbt(state_string),
        q.x, q.y, q.z, q.w
    );
    host.commands().run_command(&cmd);
}

/// Перечитать секцию мира из игры.
/// Секции мира, где с прошлого тика менялись блоки: (измерение, секция).
static DIRTY_SECTIONS: LazyLock<Mutex<HashSet<(String, IVec3)>>> = LazyLock::new(|| Mutex::new(HashSet::new()));

/// Прочитать коллизию секции мира. Истина — секция (или её часть) не загружена и временно
/// считается сплошной: её надо перечитать позже (загрузку чанка `block_changed` не сообщает).
fn reload_section(host: &dyn Host, level: LevelRef, world: &mut LevelWorld, key: IVec3) -> bool {
    let mut provisional = false;
    let base = (key * 16).as_dvec3();
    let e = 1e-4;
    let boxes = match level.collision_boxes(host, [base.x + e, base.y + e, base.z + e, base.x + 16.0 - e, base.y + 16.0 - e, base.z + 16.0 - e]) {
        Some(b) => b,
        None => {
            // Секция не загружена (или запрос слишком большой): пробуем кусками 8³,
            // а незагруженное считаем сплошным, чтобы тела не проваливались в пустоту.
            let mut all = Vec::new();
            for i in 0..8 {
                let o = base + DVec3::new((i & 1) as f64, ((i >> 1) & 1) as f64, ((i >> 2) & 1) as f64) * 8.0;
                match level.collision_boxes(host, [o.x + e, o.y + e, o.z + e, o.x + 8.0 - e, o.y + 8.0 - e, o.z + 8.0 - e]) {
                    Some(b) => all.extend(b),
                    None => {
                        provisional = true;
                        for x in 0..8 {
                            for y in 0..8 {
                                for z in 0..8 {
                                    let p = o + DVec3::new(x as f64, y as f64, z as f64);
                                    all.push([p.x, p.y, p.z, p.x + 1.0, p.y + 1.0, p.z + 1.0]);
                                }
                            }
                        }
                    }
                }
            }
            all
        }
    };
    // Трение и упругость блоков мира (лёд, слизь, песок душ…) — как у блоков тел.
    let mut props: HashMap<IVec3, (f64, f64)> = HashMap::new();
    let mut seen: HashSet<IVec3> = HashSet::new();
    for b in &boxes {
        let cell = DVec3::new(b[0], b[1], b[2]).floor().as_ivec3();
        if !seen.insert(cell) {
            continue;
        }
        let Some(state) = level.block_state(host, cell.to_array()) else { continue };
        let m = weights::of(host, state);
        if m.friction != 1.0 || m.restitution != 0.0 {
            props.insert(cell, (m.friction, m.restitution));
        }
    }
    world.scene.set_section_with(key, &boxes, &props);
    provisional
}

/// Как вернуть тело в мир.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Settle {
    /// Только ровно и на свободное место.
    Strict,
    /// Даже криво; занятой клетке ищется свободная выше.
    Force,
    /// Поверх стоящих блоков (`disassembleSubLevel`).
    Overwrite,
    /// Как постройки Create (`Contraption.addBlocksToWorld`): стоящий блок ломается с добычей;
    /// неразрушимый остаётся, а блок постройки выпадает предметом.
    Create,
}

impl Settle {
    fn forced(force: bool) -> Self {
        if force { Settle::Force } else { Settle::Strict }
    }
}

/// Вернуть тело в мир блоками вместе с его клеем. Возвращает false, если тело осталось телом.
fn settle_body(host: &mut dyn ServerHost, dim: &str, world: &mut LevelWorld, id: u64, how: Settle) -> bool {
    let force = how == Settle::Force;
    let create = how == Settle::Create;
    let Some(level) = level_of(&*host, dim) else { return false };
    let Some(pose) = world.scene.pose(id) else { return false };
    let (_, angle) = Scene::snapped_rotation(pose.rotation);
    if !force && !create && angle > 0.2 {
        return false;
    }
    let Some(targets) = world.scene.settle_targets(id) else { return false };
    let (snap, _) = Scene::snapped_rotation(pose.rotation);
    let Some(sub) = world.subs.get(&id) else { return false };
    if sub.train.is_some(){return false}
    // Блоки берутся с участка (там они настоящие, с содержимым), иначе — по виду.
    let states: HashMap<IVec3, BlockState> = sub
        .visuals
        .iter()
        .map(|v| (v.local, plotsrv::cell_state(&*host, level, sub, v.local).filter(|s| !is_air(&block_id(&*host, *s))).unwrap_or(v.state)))
        .collect();
    let data: HashMap<IVec3, mod_api::Compound> =
        sub.visuals.iter().filter_map(|v| plotsrv::kept_data(&*host, level, world, sub, v.local).map(|mut d| {
            railway::train::doors::dismount(&mut d);
            (v.local, d)
        })).collect();

    let free = |host: &dyn Host, p: IVec3| -> bool {
        match level.block_state(host, arr_i(p)) {
            Some(s) => {
                let id = block_id(host, s);
                is_air(&id) || host.block_states().replaceable(s).unwrap_or(false)
            }
            None => false,
        }
    };
    let mut plan: Vec<(IVec3, BlockState, Option<mod_api::Compound>)> = Vec::new();
    let mut taken: HashSet<IVec3> = HashSet::new();
    let skip = sub.skip;
    let plot_base = sub.plot;
    let glue = create::body_glue(&*host, dim, sub);
    let mut moves: HashMap<IVec3, IVec3> = HashMap::new();
    let mut lost: Vec<(IVec3, IVec3)> = Vec::new();
    for (local, mut cell, turns) in targets {
        let Some(&state) = states.get(&local) else { continue };
        if Some(cell) == skip {
            continue;
        }
        if create && !taken.contains(&cell) && !free(&*host, cell) {
            let Some(there) = level.block_state(&*host, arr_i(cell)) else { return false };
            let empty = |p: IVec3| mech::cell_boxes(&*host, level, p).is_some_and(|b| b.is_empty());
            let unbreakable = host.block_states().destroy_speed(there).is_none_or(|s| s < 0.0);
            if unbreakable || (plot_base.is_some_and(|pb| empty(pb + local)) && !empty(cell)) {
                lost.push((local, cell));
                continue;
            }
        }
        let open = if create || how == Settle::Overwrite { level.block_state(&*host, arr_i(cell)).is_some() } else { free(&*host, cell) };
        if !open || taken.contains(&cell) {
            if !force && !create {
                return false;
            }
            match (1..=6).map(|dy| cell + IVec3::new(0, dy, 0)).find(|c| free(&*host, *c) && !taken.contains(c)) {
                Some(c) => cell = c,
                None => continue, // некуда поставить — блок теряется
            }
        }
        let _ = turns;
        let rotated = host
            .block_state_string(state)
            .and_then(|s| rotate_state_q(&s, snap).into_iter().find_map(|c| host.block_state_id(&c)))
            .unwrap_or(state);
        taken.insert(cell);
        if let Some(pb) = plot_base {
            moves.insert(pb + local, cell);
        }
        plan.push((cell, rotated, data.get(&local).cloned()));
    }
    // Хрупкое — после опор (`Contraption.addBlocksToWorld`).
    plan.sort_by_key(|(c, s, _)| (contraption::brittle_state(&*host, *s), c.y));
    let drop = !cfg::NO_DROP_WHEN_CONTRAPTION_REPLACE_BLOCKS.get();
    // Сиденья постройки и клетки, куда они встали (`addPassengersToWorld`).
    let seats: Vec<(u64, IVec3)> = plot_base
        .map(|pb| sub.visuals.iter().filter(|v| seat::is_seat(&block_id(&*host, v.state))).filter_map(|v| Some((v.uid, *moves.get(&(pb + v.local))?))).collect())
        .unwrap_or_default();
    for (local, cell) in lost {
        if let (true, Some(pb)) = (drop, plot_base) {
            for stack in level.block_drops(host, arr_i(pb + local), None, None).ok().flatten().unwrap_or_default() {
                let at = cell.as_dvec3() + 0.5;
                let _ = level.spawn_item(host, at.x, at.y, at.z, stack, 10);
            }
        }
    }
    for (cell, state, _) in &plan {
        // Трава, снег и подобное уступают место с добычей (`destroyBlock`); жидкость — молча.
        if how != Settle::Overwrite
            && level.block_state(&*host, arr_i(*cell)).is_some_and(|s| {
                let id = block_id(&*host, s);
                !is_air(&id) && !matches!(id.as_str(), "minecraft:water" | "minecraft:lava")
            })
        {
            let _ = level.destroy_block(host, arr_i(*cell), drop, None, false);
        }
        let _ = level.set_block(host, arr_i(*cell), *state, BlockUpdateFlags::CLIENTS);
    }
    for (cell, _, d) in plan {
        if let (Some(d), Some(be)) = (d, host.block_entity(level, arr_i(cell))) {
            let _ = be.merge_data(host, d);
        }
    }
    for (uid, cell) in seats {
        seat::leave(host, dim, uid, cell);
    }
    remove_visuals(host, dim, world, id);
    world.scene.remove_body(id);
    rope::moved(dim, &moves);
    bearing::moved(host, dim, world, &moves);
    for b in glue {
        create::add_glue(host, dim, b.map(|p| (pose.origin + snap * (p.as_dvec3() + 0.5) - 0.5).round().as_ivec3()));
    }
    true
}

fn remove_visuals(host: &mut dyn ServerHost, dim: &str, world: &mut LevelWorld, id: u64) {
    // Метки клея уходят с участка вместе с телом.
    if let Some(sub) = world.subs.get_mut(&id) {
        sub.bearing_glue.clear();
        if let Some(base) = sub.plot {
            for b in create::body_glue(&*host, dim, sub) {
                create::remove_glue(host, dim, b.shift(base));
            }
        }
    }
    plotsrv::release(host, dim, world, id);
    if let Some(sub) = world.subs.remove(&id) {
        for v in sub.visuals {
            // Ещё не найденную сущность уберёт поиск: забытая вернула бы тело вторым.
            if let Some(d) = v.display {
                world.pending.remove(&v.uid);
                let _ = d.entity().discard(host);
            }
        }
    }
}

// ───────────────────────── тик уровня ─────────────────────────

/// Замеры частей тика сервера (диагностика): часть → миллисекунды за этот тик.
static PROF: Mutex<Vec<(&'static str, f64)>> = Mutex::new(Vec::new());

fn prof(name: &'static str, since: std::time::Instant) {
    let ms = since.elapsed().as_secs_f64() * 1000.0;
    let mut p = PROF.lock().unwrap_or_else(|e| e.into_inner());
    match p.iter_mut().find(|(n, _)| *n == name) {
        Some(e) => e.1 += ms,
        None => p.push((name, ms)),
    }
}

fn tick_world(host: &mut dyn ServerHost, dim: &str, level: LevelRef, st: &mut State) {
    let mut tp = std::time::Instant::now();
    plot::bind_world(host.world_dir());
    let Some(world) = st.worlds.get_mut(dim) else { return };
    world.tick += 1;
    let tick = world.tick;

    if tick == 1 {
        if let Some(shape) = level.dimension_shape(&*host) {
            world.scene.kill_y = shape.min_y as f64 - 128.0;
            world.top_y = shape.min_y as f64 + shape.height as f64;
        }
    }
    // 1. Обломки взрывов, отложенные с прошлого тика.
    if !world.debris.is_empty() {
        let debris = std::mem::take(&mut world.debris);
        let center = debris[0].center;
        let power = debris[0].power;
        let cells: Vec<IVec3> = debris.iter().map(|d| d.pos).collect();
        let seed = tick;
        // Каждый блок — отдельное тело: assemble разобьёт по связности, поэтому
        // подаём по одному.
        for (i, c) in cells.iter().enumerate() {
            let s = seed.wrapping_mul(1000).wrapping_add(i as u64);
            let lv = move |p: DVec3| {
                let d = p - center;
                let dist = d.length().max(0.5);
                let speed = power * 3.5 / dist.sqrt() * (0.7 + 0.6 * hash01(s));
                d.normalize_or_zero() * speed + DVec3::new(0.0, 2.0 + 3.0 * hash01(s + 7), 0.0)
            };
            let av = move |_| {
                DVec3::new(hash01(s + 1) - 0.5, hash01(s + 2) - 0.5, hash01(s + 3) - 0.5) * 12.0
            };
            st.assemble(host, dim, &[*c], lv, av, false);
        }
    }
    let Some(world) = st.worlds.get_mut(dim) else { return };
    railway::train::prepare_tick(host,level,dim,world);
    // An owned train plot takes precedence over old standalone display
    // breadcrumbs; initialize/replay the train ownership before reading them.
    if tick == 1 || tick % 40 == 0 {
        adopt_saved_bodies(host, dim, level, st);
    }
    let Some(world) = st.worlds.get_mut(dim) else { return };
    if world.scene.body_count() == 0 && world.scene.rope_count() == 0 && !railway::train::halves::active(dim) {
        mobs::publish(dim, Vec::new());
        return;
    }

    // 2. Мир вокруг тел.
    prof("tw: start (debris, loading bodies)", tp);
    tp = std::time::Instant::now();
    // Секция перечитывается, только когда её ещё нет, в ней менялись блоки или она была
    // не загружена (тогда раз в секунду). Раньше все секции у тел перечитывались каждые
    // 10–20 тиков — по 4096 блоков каждая, это съедало почти весь тик сервера.
    let needed = world.scene.needed_sections(2.0, true);
    let dirty: HashSet<IVec3> = {
        let mut d = DIRTY_SECTIONS.lock().unwrap_or_else(|e| e.into_inner());
        let mine: HashSet<IVec3> = d.iter().filter(|(dm, _)| dm == dim).map(|(_, k)| *k).collect();
        d.retain(|(dm, _)| dm != dim);
        mine
    };
    let retry = tick % 20 == 0;
    for key in &needed {
        let fresh = !world.scene.has_section(*key);
        if fresh || dirty.contains(key) || (retry && world.provisional.contains(key)) {
            if reload_section(&*host, level, world, *key) {
                world.provisional.insert(*key);
            } else {
                world.provisional.remove(key);
            }
        } else {
            world.scene.touch_section(*key);
        }
    }
    if tick % 100 == 0 {
        world.scene.evict_sections(200);
    }

    // 3. Вода и лава: плавучесть и сопротивление каждого блока тел.
    prof("tw: world sections", tp);
    tp = std::time::Instant::now();
    // (Сама сила — в каждом подшаге физики, ниже; здесь только кэш жидкостей мира.)
    let mut fluids: HashMap<IVec3, Option<(physics::Fluid, f64)>> = HashMap::new();

    // 3. Паруса Create на телах — крылья (подъёмная сила и сопротивление, как в Sable).
    prof("tw: fluids", tp);
    tp = std::time::Instant::now();
    let top = world.top_y;
    for id in world.scene.body_ids() {
        let Some(sub) = world.subs.get(&id) else { continue };
        let sails = sail_cells(&*host, sub);
        if !sails.is_empty() {
            // `KinematicContraption`: a part on a bearing is a contraption of the structure that carries it,
            // so its wings push that structure. `PropellerBearingContraptionEntityMixin`: a propeller has no
            // wings at all. A swivel bearing holds a structure of its own.
            let on = sub.bearing.map(|(p, _)| (p, bearing::block_at(&*host, level, p)));
            let carrier = match &on {
                Some((_, b)) if bigprops::is_bearing(b) => None,
                Some((p, b)) if api::bearings::swivel(b).is_none() => Some(world.scene.hinge_parent(bearing::hinge_key(*p)).unwrap_or(id)),
                _ => Some(id),
            };
            if let Some(carrier) = carrier {
                world.scene.apply_lift_to(id, carrier, &sails, DT, |p| air_pressure(p.y, top));
            }
        }
        let drags = drag_cells(&*host, sub);
        if !drags.is_empty() {
            world.scene.apply_air_drag(id, &drags, DT, |p| air_pressure(p.y, top));
        }
    }

    let floating: HashMap<u64, Vec<(levitation::Floating, Vec<IVec3>)>> =
        world.subs.iter().map(|(id, sub)| (*id, floating_cells(&*host, sub))).filter(|(_, c)| !c.is_empty()).collect();

    // 3a. Шаг физики.
    prof("tw: sails", tp);
    tp = std::time::Instant::now();
    let before: HashMap<u64, BodyPose> = world.scene.body_ids().into_iter().filter_map(|id| world.scene.pose(id).map(|p| (id, p))).collect();

    let ts = std::time::Instant::now();
    let fell = railway::train::move_tick(host,level,dim,world, |host,scene| scene.step_around(DT, SUBSTEPS, |scene, dt| {
        for id in scene.body_ids() {
            scene.apply_fluids(id, dt, |p| {
                let cell = p.floor().as_ivec3();
                let (f, height) = (*fluids.entry(cell).or_insert_with(|| fluid_at(&*host, level, cell)))?;
                // Над клеткой тоже жидкость — поверхность выше этой клетки (глубокая вода).
                let above = cell + IVec3::Y;
                let covered = fluids.entry(above).or_insert_with(|| fluid_at(&*host, level, above)).is_some();
                let surface = if covered { cell.y as f64 + 2.0 } else { cell.y as f64 + height };
                (p.y <= surface).then_some((f, surface))
            });
        }
        for (id, cells) in &floating {
            if !scene.is_sleeping(*id) {
                scene.apply_levitation(*id, dt, cells, |p| air_pressure(p.y, top));
            }
        }
        // Колёса Offroad: подвеска, тяга и трение — в каждом подшаге, как у Sable.
        let mut friction = |cell: IVec3| {
            level.block_state(&*host, cell.to_array()).and_then(|b| host.block_state_string(b)).map_or(1.0, |s| material_for(kinetics::block_of(&s)).friction)
        };
        wheel::physics_substep(scene, dim, dt, &mut friction);
        spring::physics_substep(scene, dim, dt);
        docking::physics_substep(scene, dim, dt);
        simulated::endsea::physics_substep(scene, dim, dt);
        addons::loconautics::train::before(scene, dim, dt);
    }, |scene, dt| addons::loconautics::train::after(scene, dim, dt)));
    prof("physics (rapier)", ts);
    for id in fell {
        remove_visuals(host, dim, world, id);
    }
    prof("tw: physics step + fallen", tp);
    tp = std::time::Instant::now();
    let impacts = world.scene.take_impacts();

    // Поезд сбивает тех, кто стоит на пути.
    railway::train::roadkill::tick(host, level, dim, world, &before);

    // 3a. Выброшенные предметы сталкиваются с телами и едут на них.
    push_items(host, level, world, &before);
    // 3c. Тела для столкновений мобов (их ходы — в хуке entity_move).
    prof("tw: items", tp);
    tp = std::time::Instant::now();
    let mut solid = Vec::new();
    for id in world.scene.body_ids() {
        let (Some(sub), Some(cur)) = (world.subs.get(&id), world.scene.pose(id)) else { continue };
        let Some((_, shape)) = &sub.shape else { continue };
        let prev = before.get(&id).copied().unwrap_or(cur);
        let (a, b) = shape.world_aabb(&prev);
        let (c, d) = shape.world_aabb(&cur);
        solid.push(mobs::MobBody { shape: shape.clone(), prev, cur, lo: a.min(c), hi: b.max(d) });
    }
    for g in railway::train::halves::ghosts(dim) {
        let (a, b) = g.shape.world_aabb(&g.prev);
        let (c, d) = g.shape.world_aabb(&g.pose);
        solid.push(mobs::MobBody { shape: g.shape, prev: g.prev, cur: g.pose, lo: a.min(c), hi: b.max(d) });
    }
    mobs::publish(dim, solid);
    world.older = before;

    // 3b. Участки: загрузить новые, вернуть к телам выпавшие там предметы, сообщить меню,
    // где тела.
    prof("tw: mobs", tp);
    tp = std::time::Instant::now();
    plotsrv::separate(host, dim, level, world);
    plotsrv::run_jobs(host, dim, level, world);
    prof("tw: plot tasks", tp);
    tp = std::time::Instant::now();
    plotsrv::pull_items(host, level, world);
    prof("tw: plot items", tp);
    tp = std::time::Instant::now();
    plotsrv::publish_reach(dim, world);
    prof("tw: reach", tp);
    tp = std::time::Instant::now();
    plotsrv::ambient_particles(host, dim, world);

    // 4. Найти display-сущности, созданные на прошлых тиках.
    if !world.pending.is_empty() {
        if let Some(all) = level.all_entities(&*host) {
            for e in all {
                let Some(d) = host.display(e) else { continue };
                let Some(tags) = e.tags(&*host) else { continue };
                if !tags.iter().any(|t| t == TAG) {
                    continue;
                }
                for t in &tags {
                    let Some(uid) = t.strip_prefix("pb").and_then(|s| s.parse::<u64>().ok()) else { continue };
                    if let Some((body, _)) = world.pending.remove(&uid) {
                        match world.subs.get_mut(&body).and_then(|sub| {
                            sub.last_pose = None; // перерисовать
                            sub.visuals.iter_mut().find(|v| v.uid == uid)
                        }) {
                            Some(v) => {
                                v.display = Some(d);
                                let _ = d.set_interpolation_duration(host, 1);
                                let _ = d.set_teleport_duration(host, 1);
                                let _ = d.set_view_range(host, 0.0);
                            }
                            None => {
                                let _ = e.discard(host);
                            }
                        }
                    }
                }
            }
        }
        world.pending.retain(|_, (_, t)| tick.saturating_sub(*t) < 100);
    }

    // 5. Display-сущности тел. Тела клиент рисует сам (пакет looks, миксин `bodies`), а
    // невидимые display нужны только для сохранения: по ним тело собирается после загрузки.
    // Поэтому они догоняют тело раз в секунду и когда оно уснуло, а не каждый тик, — это
    // тысячи пакетов в тик у большого тела.
    prof("tw: plot particles/pending", tp);
    tp = std::time::Instant::now();
    let ids = world.scene.body_ids();
    for id in &ids {
        let Some(pose) = world.scene.pose(*id) else { continue };
        let asleep = world.scene.is_sleeping(*id);
        let Some(sub) = world.subs.get_mut(id) else { continue };
        for v in &mut sub.visuals {
            // Доехал поршнем: ещё один тик считается едущим (клиент дорисует), потом сдвиг забыт.
            if v.slide.is_some_and(|(_, start)| tick > start + SLIDE_TICKS as u64) {
                v.slide = None;
            }
        }
        let due = sub.last_pose.is_none() || asleep || tick.wrapping_add(*id) % 20 == 0;
        if !due {
            continue;
        }
        let motion = if asleep { None } else { motion_tag(world.scene.linvel(*id), world.scene.angvel(*id)) };
        if motion != sub.motion_tag {
            if let Some(d) = sub.visuals.iter().find_map(|v| v.display) {
                if let Some(old) = &sub.motion_tag {
                    let _ = d.entity().remove_tag(host, old);
                }
                if let Some(new) = &motion {
                    let _ = d.entity().add_tag(host, new);
                }
            }
            sub.motion_tag = motion;
        }
        if sub.last_pose.is_some_and(|l| !shape::pose_moved(&l, &pose, POSE_EPS_MOVE, POSE_EPS_DEG)) {
            continue;
        }
        let at = pose.to_world(sub.anchor);
        for v in &mut sub.visuals {
            let Some(d) = v.display else { continue };
            let t = pose.rotation * (v.local.as_dvec3() - sub.anchor);
            let _ = d.entity().teleport_to(host, arr(at), None);
            let _ = d.set_transformation(
                host,
                Transformation {
                    translation: [t.x as f32, t.y as f32, t.z as f32],
                    left_rotation: quat_f32(pose.rotation),
                    scale: [1.0, 1.0, 1.0],
                    right_rotation: [0.0, 0.0, 0.0, 1.0],
                },
            );
        }
        sub.last_pose = Some(pose);
    }
    // Уезжающие с тел блоки.
    prof("tw: bodies: display etc.", tp);
    tp = std::time::Instant::now();
    let mut ghosts = std::mem::take(&mut world.ghosts);
    ghosts.retain_mut(|g| {
        if !g.shown {
            // Display блока тела невидим; уезжающий блок рисует он сам.
            let _ = g.display.set_view_range(host, 1.0);
            g.shown = true;
        }
        let k = (tick.saturating_sub(g.start) as f64 + 1.0) / SLIDE_TICKS;
        let (Some(pose), Some(sub)) = (world.scene.pose(g.body), world.subs.get(&g.body)) else {
            let _ = g.display.entity().discard(host);
            return false;
        };
        if k > 1.0 + 1.0 / SLIDE_TICKS {
            let _ = g.display.entity().discard(host);
            return false;
        }
        let t = pose.rotation * (g.local.as_dvec3() + g.to * k.min(1.0) - sub.anchor);
        let _ = g.display.entity().teleport_to(host, arr(pose.to_world(sub.anchor)), None);
        let _ = g.display.set_transformation(
            host,
            Transformation {
                translation: [t.x as f32, t.y as f32, t.z as f32],
                left_rotation: quat_f32(pose.rotation),
                scale: [1.0, 1.0, 1.0],
                right_rotation: [0.0, 0.0, 0.0, 1.0],
            },
        );
        let _ = g.display.set_start_interpolation(host, 0);
        true
    });
    world.ghosts = ghosts;
    prof("tw: ghosts", tp);
    tp = std::time::Instant::now();
    handle_impacts(host, dim, level, st, impacts);
    prof("tw: impacts", tp);
}

/// Давление воздуха на высоте `y` (Sable `DimensionPhysics`, кривая по умолчанию):
/// `exp(−0.004·(y − уровень моря))`, не больше 1.5 под землёй, к верху мира плавно до нуля
/// (последние 40 блоков).
pub(crate) fn air_pressure(y: f64, top: f64) -> f64 {
    let p = (-0.004 * (y - 63.0)).exp().min(1.5);
    let fade = ((top - y) / 40.0).clamp(0.0, 1.0);
    p * fade * fade * (3.0 - 2.0 * fade)
}

/// Блоки тела, которые тормозит воздух, и сила их торможения (`api::materials`).
fn drag_cells(host: &dyn Host, sub: &SubLevel) -> Vec<(IVec3, f64)> {
    static DRAGS: Mutex<Option<HashMap<BlockState, f64>>> = Mutex::new(None);
    if !api::materials::any() {
        return Vec::new();
    }
    let mut g = DRAGS.lock().unwrap_or_else(|e| e.into_inner());
    let cache = g.get_or_insert_with(HashMap::new);
    sub.visuals
        .iter()
        .map(|v| (v.local, *cache.entry(v.state).or_insert_with(|| api::materials::air_drag(&block_id(host, v.state)))))
        .filter(|(_, drag)| *drag > 0.0)
        .collect()
}

/// Парящие блоки тела по материалам (`api::materials`).
fn floating_cells(host: &dyn Host, sub: &SubLevel) -> Vec<(levitation::Floating, Vec<IVec3>)> {
    static KNOWN: Mutex<Option<HashMap<BlockState, Option<levitation::Floating>>>> = Mutex::new(None);
    let mut out: Vec<(levitation::Floating, Vec<IVec3>)> = Vec::new();
    if !api::materials::any() {
        return out;
    }
    let mut g = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    let cache = g.get_or_insert_with(HashMap::new);
    for v in &sub.visuals {
        let Some(m) = *cache.entry(v.state).or_insert_with(|| api::materials::floating(&block_id(host, v.state))) else { continue };
        match out.iter_mut().find(|(k, _)| *k == m) {
            Some((_, cells)) => cells.push(v.local),
            None => out.push((m, vec![v.local])),
        }
    }
    out
}

/// Паруса тела: клетка и нормаль крыла в сетке тела (Sable: нормаль — против `facing`
/// паруса). Каркас паруса тоже крыло (в Create это тот же блок).
fn sail_cells(host: &dyn Host, sub: &SubLevel) -> Vec<physics::Wing> {
    static NORMALS: Mutex<Option<HashMap<BlockState, Option<physics::Wing>>>> = Mutex::new(None);
    let mut g = NORMALS.lock().unwrap_or_else(|e| e.into_inner());
    let cache = g.get_or_insert_with(HashMap::new);
    let mut out = Vec::new();
    for v in &sub.visuals {
        let n = *cache.entry(v.state).or_insert_with(|| {
            let text = host.block_state_string(v.state)?;
            if let Some(s) = api::sails::of(&text) {
                return Some(physics::Wing { cell: IVec3::ZERO, normal: api::vec_of(s.normal), lift: s.lift, drag: s.drag });
            }
            let block = kinetics::block_of(&text);
            if !(block.starts_with("create:") && (block.ends_with("_sail") || block == "create:sail_frame")) {
                return None;
            }
            let f = match kinetics::prop(&text, "facing")? {
                "up" => IVec3::Y,
                "down" => IVec3::NEG_Y,
                "north" => IVec3::NEG_Z,
                "south" => IVec3::Z,
                "west" => IVec3::NEG_X,
                "east" => IVec3::X,
                _ => return None,
            };
            Some(physics::Wing::create(IVec3::ZERO, -f))
        });
        if let Some(n) = n {
            out.push(physics::Wing { cell: v.local, ..n });
        }
    }
    out
}

/// Скорость удара, от которой TNT загорается (Sable `ExplosiveBlockCallback`).
const TNT_SPEED: f64 = 5.0;
/// Скорость удара, от которой слышен стук.
const BUMP_SPEED: f64 = 2.0;

/// Удары тел (Sable `processCollisionEffects` и обратные вызовы блоков): хрупкие блоки
/// (тела или мира) ломаются, TNT загорается, сильный удар слышен звуком блока и виден
/// крошкой.
fn handle_impacts(host: &mut dyn ServerHost, dim: &str, level: LevelRef, st: &mut State, mut impacts: Vec<physics::Impact>) {
    let Some(world) = st.worlds.get_mut(dim) else { return };
    let tick = world.tick;
    world.bumps.retain(|_, t| tick.saturating_sub(*t) <= 2);
    impacts.sort_by(|a, b| b.speed.partial_cmp(&a.speed).unwrap_or(std::cmp::Ordering::Equal));
    // (тело или мир, клетка, мировой центр, состояние, что делать)
    enum Act {
        Break,
        Ignite,
    }
    let mut acts: Vec<(Option<u64>, IVec3, DVec3, BlockState, Act)> = Vec::new();
    let mut sounds = 0;
    for i in impacts {
        let (cell, center, state) = match i.body {
            Some(id) => {
                let (Some(pose), Some(sub)) = (world.scene.pose(id), world.subs.get(&id)) else { continue };
                let cell = pose.to_local(i.point).floor().as_ivec3();
                let Some(v) = sub.visuals.iter().find(|v| v.local == cell) else { continue };
                (cell, pose.to_world(cell.as_dvec3() + 0.5), v.state)
            }
            None => {
                let cell = i.point.floor().as_ivec3();
                let Some(state) = level.block_state(&*host, cell.to_array()) else { continue };
                (cell, cell.as_dvec3() + 0.5, state)
            }
        };
        let Some(text) = host.block_state_string(state) else { continue };
        let block = kinetics::block_of(&text);
        if is_air(block) {
            continue;
        }
        if acts.iter().any(|a| a.0 == i.body && a.1 == cell) {
            continue;
        }
        if block == "minecraft:tnt" && i.speed >= TNT_SPEED {
            acts.push((i.body, cell, center, state, Act::Ignite));
            continue;
        }
        // Leaves of a felled tree break at any touch.
        if i.body.and_then(|id| world.scene.body(id)?.specs.get(&cell)).is_some_and(|s| s.material.brittle) {
            acts.push((i.body, cell, center, state, Act::Break));
            continue;
        }
        // Листву, посаженную игроком, Sable не ломает.
        if i.speed >= physics::FRAGILE_SPEED && material_for(block).fragile && kinetics::prop(&text, "persistent") != Some("true") {
            acts.push((i.body, cell, center, state, Act::Break));
            continue;
        }
        if i.speed >= BUMP_SPEED && sounds < 6 && !world.bumps.contains_key(&(i.body, cell)) {
            world.bumps.insert((i.body, cell), tick);
            sounds += 1;
            if let Some(snd) = host.block_states().sound(state) {
                let vol = snd.volume * (0.15 + 0.1 * i.speed).min(0.8) as f32;
                let pitch = snd.pitch * (0.75 + 0.1 * hash01(tick ^ (cell.x as u64) << 20 ^ cell.z as u64) as f32);
                crate::sounds::play(host, level, &snd.hit, i.point.to_array(), mod_api::SoundSource::Blocks, vol, pitch);
            }
            plotsrv::run_logged(
                host,
                &format!("execute in {dim} run particle minecraft:block{{block_state:\"{block}\"}} {:.3} {:.3} {:.3} 0.1 0.1 0.1 0.1 2", i.point.x, i.point.y, i.point.z),
            );
        }
    }
    if acts.is_empty() {
        return;
    }
    for (owner, cell, center, state, act) in acts {
        let Some(text) = host.block_state_string(state) else { continue };
        let block = kinetics::block_of(&text).to_owned();
        let drop = matches!(act, Act::Break);
        match owner {
            None => {
                let _ = level.destroy_block(host, cell.to_array(), drop, None, false);
                // Лёд от удара тает, если под ним что-то есть (как у Sable).
                if (block == "minecraft:ice" || block == "minecraft:frosted_ice")
                    && level.block_state(&*host, (cell - IVec3::Y).to_array()).and_then(|b| host.block_state_string(b)).is_some_and(|b| !is_air(kinetics::block_of(&b)))
                {
                    plotsrv::run_logged(host, &format!("execute in {dim} run setblock {} {} {} minecraft:water", cell.x, cell.y, cell.z));
                }
            }
            Some(id) => {
                let Some(world) = st.worlds.get(dim) else { return };
                let plot = world.subs.get(&id).and_then(|s| s.plot.filter(|_| s.plot_ready));
                match plot {
                    Some(base) => {
                        if let Ok(Some(drops)) = level.destroy_block(host, arr_i(base + cell), drop, None, true) {
                            for s in drops {
                                let _ = level.spawn_item(host, center.x, center.y, center.z, s, 10);
                            }
                        }
                    }
                    None => {
                        if st.break_on_body(host, dim, id, cell).is_some() && drop {
                            if let Some(item) = host.block_item(state.block()) {
                                let _ = level.spawn_item(host, center.x, center.y, center.z, mod_api::ItemStack::of(item), 10);
                            }
                        }
                    }
                }
            }
        }
        if matches!(act, Act::Ignite) {
            plotsrv::run_logged(host, &format!("execute in {dim} run summon minecraft:tnt {:.3} {:.3} {:.3} {{fuse:4}}", center.x, center.y - 0.5, center.z));
        }
    }
    plotsrv::apply_changes(host, st);
}

/// Радиусы начавшихся взрывов (`explosion_start`) по центру: `explosion_detonate` его не знает.
static RADII: Mutex<Vec<([f64; 3], f64)>> = Mutex::new(Vec::new());

/// Блок тела, в клетке которого лежит мировая точка `p`: (тело, клетка).
fn body_cell(world: &LevelWorld, p: DVec3) -> Option<(u64, IVec3)> {
    world.scene.body_ids().into_iter().find_map(|id| {
        let local = world.scene.pose(id)?.to_local(p).floor().as_ivec3();
        world.scene.body(id)?.specs.contains_key(&local).then_some((id, local))
    })
}

/// Взрыв у тел (`ServerExplosion.explode` для тел): каждый блок в пределах 2r получает
/// толчок от центра, как сущность (`(1 − d/2r)`, вполсилы за другими блоками тела), а блоки,
/// до которых дошла сила взрыва, ломаются. Сила — как у ванильного луча: `r·(0.7..1.3)`,
/// по 0.225 за каждые 0.3 блока пути и `(стойкость + 0.3)·0.3` за каждый блок тела на пути.
/// Выпадает каждый сломанный блок с шансом 1/r, как у ванили.
fn explode_bodies(host: &mut dyn ServerHost, st: &mut State, dim: &str, center: DVec3, radius: f64) {
    let Some(level) = level_of(&*host, dim) else { return };
    let Some(world) = st.worlds.get_mut(dim) else { return };
    let reach = radius * 2.0;
    let seed = world.tick;
    let mut breaks: Vec<DVec3> = Vec::new();
    for id in world.scene.body_ids() {
        let Some((lo, hi)) = world.scene.body_aabb(id) else { continue };
        if center.clamp(lo, hi).distance(center) >= reach {
            continue;
        }
        let (Some(pose), Some(body), Some(sub)) = (world.scene.pose(id), world.scene.body(id), world.subs.get(&id)) else { continue };
        let resist: HashMap<IVec3, f64> = sub
            .visuals
            .iter()
            .map(|v| (v.local, host.block_states().explosion_resistance(v.state).unwrap_or(1.0) as f64))
            .collect();
        let mut impulses = Vec::new();
        for spec in body.specs.values() {
            let c = pose.to_world(spec.local.as_dvec3() + 0.5);
            let d = c.distance(center);
            if d >= reach {
                continue;
            }
            let dir = (c - center).normalize_or_zero();
            let mut f = radius * (0.7 + 0.6 * hash01(seed ^ (spec.local.x as u64) << 42 ^ (spec.local.y as u64) << 21 ^ spec.local.z as u64 ^ id << 7));
            let mut shielded = false;
            let steps = (d / 0.3) as usize;
            for i in 0..steps {
                let q = center + dir * (i as f64 * 0.3);
                let l = pose.to_local(q).floor().as_ivec3();
                if l != spec.local {
                    if let Some(r) = resist.get(&l) {
                        f -= (r + 0.3) * 0.3;
                        shielded = true;
                    }
                }
                f -= 0.225;
            }
            let own = resist.get(&spec.local).copied().unwrap_or(1.0);
            if f - (own + 0.3) * 0.3 > 0.0 && own < 1200.0 {
                breaks.push(c);
            }
            let impact = (1.0 - d / reach) * if shielded { 0.5 } else { 1.0 };
            let volume: f64 = spec.boxes.iter().map(|b| (b[3] - b[0]) * (b[4] - b[1]) * (b[5] - b[2])).sum::<f64>().clamp(0.05, 1.0);
            impulses.push((dir * impact * 12.0 * physics::SABLE_MASS * spec.material.mass.max(0.25) * volume, c));
        }
        for (impulse, at) in impulses {
            world.scene.apply_impulse(id, impulse, at);
        }
        world.scene.wake(id);
    }
    for (i, c) in breaks.into_iter().enumerate() {
        let Some(world) = st.worlds.get(dim) else { return };
        let Some((id, local)) = body_cell(world, c) else { continue };
        let drop = hash01(seed.wrapping_mul(31).wrapping_add(i as u64)) < 1.0 / radius.max(1.0);
        let plot = world.subs.get(&id).and_then(|s| s.plot.filter(|_| s.plot_ready));
        match plot {
            // Настоящий блок на участке: ломается он, тело узнает об этом в apply_changes.
            Some(base) => {
                if let Ok(Some(drops)) = level.destroy_block(host, arr_i(base + local), drop, None, true) {
                    for s in drops {
                        let _ = level.spawn_item(host, c.x, c.y, c.z, s, 10);
                    }
                }
            }
            None => {
                let broken = st.break_on_body(host, dim, id, local);
                if let (true, Some((state, at))) = (drop, broken) {
                    if let Some(item) = host.block_item(state.block()) {
                        let _ = level.spawn_item(host, at.x, at.y, at.z, mod_api::ItemStack::of(item), 10);
                    }
                }
            }
        }
    }
}

/// Жидкость в блоке мира `cell` и её высота в нём (0..1): вода или лава с течением.
fn fluid_at(host: &dyn Host, level: LevelRef, cell: IVec3) -> Option<(physics::Fluid, f64)> {
    let pos = cell.to_array();
    let state = material_fluids::at(host, level, pos)?;
    let mut f = if state.id.contains("lava") { physics::Fluid::LAVA } else { physics::Fluid::WATER };
    let height = level.fluid_height(host, pos).unwrap_or(1.0) as f64;
    if height <= 0.0 {
        return None;
    }
    // Течение (вектор `FluidState.getFlow`, единичный): вода несёт со скоростью около 1 м/с.
    if let Some(v) = level.fluid_flow(host, pos) {
        let speed = if f == physics::Fluid::LAVA { 0.3 } else { 1.2 };
        f.flow = DVec3::new(v.x, v.y, v.z) * speed;
    }
    Some((f, height))
}

/// Форма тела для столкновений сущностей (как у клиента).
fn body_shape(body: &physics::Body, clip: Option<railway::train::halves::Clip>) -> shape::BodyShape {
    let seen = body.specs.values().filter(|s| !clip.is_some_and(|c| c.hidden(s.local)));
    shape::BodyShape::new(seen.map(|s| (s.local, shape::CellShape { boxes: s.boxes.clone() })).collect())
}

/// Выброшенные предметы рядом с телами: ваниль тел не видит, поэтому до тика предметов им
/// ставится такая скорость, чтобы их ванильный ход учёл тела (`walk::item_velocity`).
fn push_items(host: &mut dyn ServerHost, level: LevelRef, world: &mut LevelWorld, before: &HashMap<u64, BodyPose>) {
    let mut bodies = Vec::new();
    for id in world.scene.body_ids() {
        let (Some(body), Some(sub), Some(cur)) = (world.scene.body(id), world.subs.get_mut(&id), world.scene.pose(id)) else { continue };
        if sub.shape.as_ref().is_none_or(|(rev, _)| *rev != sub.rev) {
            sub.shape = Some((sub.rev, std::sync::Arc::new(body_shape(body, sub.clip))));
        }
        let Some((_, shape)) = &sub.shape else { continue };
        let prev = before.get(&id).copied().unwrap_or(cur);
        let older = world.older.get(&id).copied().unwrap_or(prev);
        bodies.push((shape.clone(), older, prev, cur));
    }
    bodies.extend(railway::train::halves::ghosts(level.dimension_id()).into_iter().map(|g| (g.shape, g.older, g.prev, g.pose)));
    let list: Vec<(&shape::BodyShape, &BodyPose, &BodyPose, &BodyPose)> = bodies.iter().map(|(s, o, p, c)| (&**s, o, p, c)).collect();
    let mut done = HashSet::new();
    for (shape, _, prev, cur) in &list {
        let (a, b) = shape.world_aabb(prev);
        let (c, d) = shape.world_aabb(cur);
        let lo = a.min(c) - 1.5;
        let hi = b.max(d) + 1.5;
        let Some(found) = level.entities_in(&*host, arr(lo), arr(hi)) else { continue };
        for e in found {
            if host.item_entity(e).is_none() || !done.insert(e) {
                continue;
            }
            let (Some(p), Some(v)) = (e.position(&*host), e.velocity(&*host)) else { continue };
            if let Some(nv) = walk::item_velocity(&list, v3(p), v3(v), walk::ITEM, 0.04) {
                let _ = e.set_velocity(host, arr(nv));
            }
        }
    }
}

const TAG_V: &str = "pbv2";

/// Тег с клеткой: "pbl3_-1_0" (локальная клетка блока), "pbq…" (начало участка тела).
/// Тег скорости тела: «pbm» и шесть чисел (м/с и рад/с, в сотых). None — тело стоит.
fn motion_tag(lin: DVec3, ang: DVec3) -> Option<String> {
    let q = |x: f64| (x * 100.0).round() as i64;
    let v = [lin.x, lin.y, lin.z, ang.x, ang.y, ang.z].map(q);
    (v.iter().any(|x| *x != 0)).then(|| format!("pbm{}", v.map(|x| x.to_string()).join("_")))
}

fn parse_motion_tag(tag: &str) -> Option<(DVec3, DVec3)> {
    let v: Vec<f64> = tag.strip_prefix("pbm")?.split('_').map(|x| x.parse::<i64>().ok().map(|x| x as f64 / 100.0)).collect::<Option<_>>()?;
    (v.len() == 6).then(|| (DVec3::new(v[0], v[1], v[2]), DVec3::new(v[3], v[4], v[5])))
}

fn cell_tag(prefix: &str, c: IVec3) -> String {
    format!("{prefix}{}_{}_{}", c.x, c.y, c.z)
}

fn parse_cell_tag(prefix: &str, tag: &str) -> Option<IVec3> {
    let v: Vec<i32> = tag.strip_prefix(prefix)?.split('_').map(|x| x.parse().ok()).collect::<Option<_>>()?;
    (v.len() == 3).then(|| IVec3::new(v[0], v[1], v[2]))
}

/// Entity tags model a single exact cell, not a list of possible owners.
fn unique_saved_cell(tags: &[String], prefix: &str) -> Result<Option<IVec3>, ()> {
    let mut matches=tags.iter().filter(|t|t.starts_with(prefix));
    let Some(first)=matches.next() else {return Ok(None);};
    if matches.next().is_some(){return Err(());}
    parse_cell_tag(prefix,first).map(Some).ok_or(())
}

/// Форма неполного блока в теге: "pbs0,0,0,1,0.5,1;..." (полный куб — без тега).
fn shape_tag(boxes: &[Box6]) -> Option<String> {
    let full = boxes.len() == 1 && boxes[0] == [0.0, 0.0, 0.0, 1.0, 1.0, 1.0];
    if full {
        return None;
    }
    let parts: Vec<String> = boxes
        .iter()
        .map(|b| b.iter().map(|v| format!("{}", (v * 10000.0).round() / 10000.0)).collect::<Vec<_>>().join(","))
        .collect();
    Some(format!("pbs{}", parts.join(";")))
}

fn parse_shape_tag(tag: &str) -> Option<Vec<Box6>> {
    let body = tag.strip_prefix("pbs")?;
    if body.is_empty() {
        return Some(Vec::new());
    }
    body.split(';')
        .map(|b| {
            let v: Vec<f64> = b.split(',').filter_map(|x| x.parse().ok()).collect();
            (v.len() == 6).then(|| [v[0], v[1], v[2], v[3], v[4], v[5]])
        })
        .collect()
}

/// Восстановить тела из display-сущностей, сохранённых вместе с миром.
///
/// Все display-сущности одного тела стоят в его центре масс с одинаковым поворотом, а
/// смещение каждой — это её блок относительно центра. По этому тело собирается заново
/// (скорость не сохраняется: после загрузки тело начинает с покоя).
fn adopt_saved_bodies(host: &mut dyn ServerHost, dim: &str, level: LevelRef, st: &mut State) -> usize {
    let Some(all) = level.all_entities(&*host) else { return 0 };
    let Some(world) = st.worlds.get(dim) else { return 0 };
    let known: HashSet<u64> = world
        .subs
        .values()
        .flat_map(|s| s.visuals.iter().map(|v| v.uid))
        .chain(world.pending.keys().copied())
        .collect();
    let train_plots_ready = railway::train::cells::load_claims(host, dim);

    struct Orphan {
        display: DisplayRef,
        uid: u64,
        t: DVec3,
        state: BlockState,
        boxes: Option<Vec<Box6>>,
        /// Клетка тела и начало его участка (теги pbl/pbq; у старых сохранений их нет).
        local: Option<IVec3>,
        plot: Option<IVec3>,
        /// Подшипник, который вращает тело (теги pbbr/pbbs/pbbx).
        bearing: Option<(IVec3, IVec3)>,
        bearing_x: Option<IVec3>,
        /// Теги вагонетки (pbc…).
        cart: Vec<String>,
        /// Скорость тела при сохранении (тег pbm…).
        motion: Option<(DVec3, DVec3)>,
        /// Имя постройки (тег pbn…).
        name: Option<String>,
    }
    let mut groups: HashMap<[i64; 7], (DVec3, DQuat, Vec<Orphan>)> = HashMap::new();
    let mut loose: Vec<([i64; 7], DVec3, DQuat, Orphan)> = Vec::new();
    let mut legacy = railway::train::cells::LegacyClaims::new();
    for e in all {
        let Some(d) = host.display(e) else { continue };
        let Some(tags) = e.tags(&*host) else { continue };
        if !tags.iter().any(|t| t == TAG) {
            continue;
        }
        if !tags.iter().any(|t| t == TAG_V) {
            let _ = e.discard(host); // от старой версии мода
            continue;
        }
        let Some(uid) = tags.iter().find_map(|t| t.strip_prefix("pb").and_then(|s| s.parse::<u64>().ok())) else { continue };
        if known.contains(&uid) {
            continue;
        }
        let (Ok(local),Ok(plot))=(unique_saved_cell(&tags,"pbl"),unique_saved_cell(&tags,"pbq")) else {
            continue;
        };
        if let Some(base) = plot {
            if !train_plots_ready { continue; }
            if let Some(owner) = railway::train::cells::plot_owner(dim, base, local) {
                if let Some(local) = local.filter(|&p|railway::train::cells::safe_local(p)) {
                    legacy.add(base,local,(e,d,owner));
                }
                // Never turn a known train's display into another ordinary
                // body, including missing, mismatching and ambiguous rows.
                continue;
            }
        }
        let (Some(pos), Some(tr), Some(state)) = (e.position(&*host), d.transformation(&*host), d.block_state(&*host)) else {
            continue;
        };
        // Невидимый блок, который не успели показать до выхода: без вида его не восстановить.
        if is_air(&block_id(&*host, state)) {
            let _ = e.discard(host);
            continue;
        }
        let pos = v3(pos);
        let r = tr.left_rotation;
        let mut q = DQuat::from_xyzw(r[0] as f64, r[1] as f64, r[2] as f64, r[3] as f64).normalize();
        if q.w < 0.0 {
            q = -q;
        }
        let key = [
            (pos.x * 1000.0).round() as i64,
            (pos.y * 1000.0).round() as i64,
            (pos.z * 1000.0).round() as i64,
            (q.x * 1000.0).round() as i64,
            (q.y * 1000.0).round() as i64,
            (q.z * 1000.0).round() as i64,
            (q.w * 1000.0).round() as i64,
        ];
        let t = DVec3::new(tr.translation[0] as f64, tr.translation[1] as f64, tr.translation[2] as f64);
        let boxes = tags.iter().find_map(|t| parse_shape_tag(t));
        let bearing = tags.iter().find_map(|t| parse_cell_tag("pbbr", t)).zip(tags.iter().find_map(|t| parse_cell_tag("pbbs", t)));
        let bearing_x = tags.iter().find_map(|t| parse_cell_tag("pbbx", t));
        let cart: Vec<String> = tags.iter().filter(|t| t.starts_with("pbc")).cloned().collect();
        let motion = tags.iter().find_map(|t| parse_motion_tag(t));
        if let Some(t) = tags.iter().find(|t| t.starts_with("pbm")) {
            let _ = e.remove_tag(host, t); // тело заведёт свой, когда поедет
        }
        let name = tags.iter().find(|t| simulated::names::read(t).is_some()).cloned();
        if let Some(t) = &name {
            let _ = e.remove_tag(host, t); // как и скорость
        }
        let orphan = Orphan { display: d, uid, t, state, boxes, local, plot, bearing, bearing_x, cart, motion, name };
        // Только что созданная сущность (мир сохранился раньше, чем её нашли) стоит ещё в
        // углу своей клетки, со сдвигом 0: к телу её привяжем после остальных.
        if t.length_squared() < 1e-12 && local.is_some() {
            loose.push((key, pos, q, orphan));
            continue;
        }
        groups.entry(key).or_insert_with(|| (pos, q, Vec::new())).2.push(orphan);
    }
    // C27's retained displays are only exact breadcrumbs, never a
    // block/item source. Accept a single exact record with corresponding
    // live plot state. Two records for that same cell prove no choice.
    for ((base,local),(e,d,(train,body,listed))) in legacy.unique() {
        if let Some(shown) = d.block_state(&*host)
            && let Some(at) = base.checked_add(local)
            && let Some(real) = level.block_state(&*host, arr_i(at))
            && !is_air(&block_id(&*host, real))
            && (listed || (real == shown
                && railway::train::cells::legacy_allowed(dim, train, body, base, local)))
        {
            let recorded = listed || match body {
                Some(id) => {
                    let boxes = block_boxes(&*host, level, at);
                    st.add_cell(host, dim, id, local, real, boxes, None).is_ok()
                },
                None => railway::train::cells::remember_added(host, dim, train, None, base, local),
            };
            if recorded && railway::train::cells::flush_legacy(host, dim) {
                let _ = e.discard(host);
            }
        }
    }
    for (key, pos, q, mut o) in loose {
        let lo = o.local.unwrap_or(IVec3::ZERO);
        // Тело с тем же поворотом и участком, где клетка `lo` в мире там, где стоит сущность.
        let home = groups.iter().find_map(|(k, (gpos, gq, list))| {
            let same_turn = gq.dot(q).abs() > 0.999_99;
            let fits = list.iter().any(|m| {
                m.plot == o.plot
                    && m.local.is_some_and(|ml| ((*gpos + m.t + q * (lo - ml).as_dvec3()) - pos).length() < 1e-2)
            });
            (same_turn && fits).then_some(*k)
        });
        match home {
            Some(k) => {
                let g = groups.get_mut(&k).unwrap();
                o.t = pos - g.0;
                g.2.push(o);
            }
            None => groups.entry(key).or_insert_with(|| (pos, q, Vec::new())).2.push(o),
        }
    }

    let mut made = 0;
    let air = host.block_state_id("minecraft:air");
    let shape = level.dimension_shape(&*host);
    let (min_y, max_y) = shape.map_or((-64, 320), |s| (s.min_y, s.min_y + s.height));
    for (_, (pos, q, orphans)) in groups {
        let t0 = orphans[0].t;
        // Клетки из тегов — те же, что у тела до выхода (по ним стоит участок); без тегов —
        // от первого блока.
        let exact = orphans.iter().all(|o| o.local.is_some());
        let origin = if exact { pos + t0 - q * orphans[0].local.unwrap().as_dvec3() } else { pos + t0 };
        let plot = if exact { orphans.iter().find_map(|o| o.plot) } else { None };
        let bearing = if exact { orphans.iter().find_map(|o| o.bearing) } else { None };
        let bearing_x = orphans.iter().find_map(|o| o.bearing_x).unwrap_or(IVec3::ZERO);
        let cart_link = orphans.iter().find_map(|o| cart::from_tags(&o.cart));
        // Как в Sable: после загрузки у тела остаётся 90 % скорости.
        let named = simulated::names::Named::found(orphans.iter().filter_map(|o| o.name.clone()));
        let (lin0, ang0) = orphans.iter().find_map(|o| o.motion).map_or((DVec3::ZERO, DVec3::ZERO), |(l, a)| (l * 0.9, a * 0.9));
        let mut seen = HashSet::new();
        let mut specs = Vec::new();
        let mut visuals = Vec::new();
        for o in orphans {
            let local = match o.local {
                Some(l) if exact => l,
                _ => (q.inverse() * (o.t - t0)).round().as_ivec3(),
            };
            if !seen.insert(local) {
                let _ = o.display.entity().discard(host); // дубль
                continue;
            }
            specs.push(BlockSpec {
                local,
                boxes: o.boxes.unwrap_or_else(|| vec![[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]]),
                material: weights::of(&*host, o.state),
            });
            // Тело рисует клиент сам: display (в том числе видимые из старых сохранений) скрыть.
            let _ = o.display.set_view_range(host, 0.0);
            visuals.push(Visual { local, state: o.state, uid: o.uid, display: Some(o.display), slide: None, light: None });
        }
        let Some(world) = st.worlds.get_mut(dim) else { break };
        let Some(id) = world.scene.add_body(&specs, origin, q, lin0, ang0) else { continue };
        // Барьеры прошлой игры внутри тела мешали бы ему: убрать.
        if let (Some(pose), Some(air)) = (world.scene.pose(id), air) {
            for s in &specs {
                let cell = pose.to_world(s.local.as_dvec3() + 0.5).floor().as_ivec3();
                if level.block_state(&*host, arr_i(cell)).is_some_and(|b| block_id(&*host, b) == "minecraft:barrier") {
                    let _ = level.set_block(host, arr_i(cell), air, BlockUpdateFlags::CLIENTS);
                }
            }
        }
        let anchor = world.scene.pose(id).map_or(DVec3::ZERO, |p| p.com_local);
        let lo = specs.iter().map(|s| s.local).reduce(|a, b| a.min(b)).unwrap_or(IVec3::ZERO);
        let hi = specs.iter().map(|s| s.local).reduce(|a, b| a.max(b)).unwrap_or(IVec3::ZERO);
        let tick = world.tick;
        let mut sub = SubLevel::new(visuals, anchor);
        sub.bearing = bearing;
        sub.bearing_x = bearing_x;
        sub.bearing_tagged = bearing.is_some();
        sub.cart = cart_link;
        sub.named = named;
        match plot {
            // Участок сохранён вместе с миром: дождаться его чанков и сверить с ним вид.
            Some(base) => {
                plot::mark(dim, base);
                sub.plot = Some(base);
                world.jobs.push(plotsrv::Job::new(base, lo, hi, None, tick));
            }
            // Тело без участка (обломок взрыва) так и остаётся без него.
            None if exact => {}
            // Старое сохранение без участка: завести участок по виду тела.
            None => {
                let base = plot::base(dim, st.new_uid(), lo, hi, min_y, max_y);
                let write: Vec<(IVec3, BlockState, Option<mod_api::Compound>)> = sub.visuals.iter().map(|v| (v.local, v.state, None)).collect();
                for v in &sub.visuals {
                    if let Some(d) = v.display {
                        let _ = d.entity().add_tag(host, &cell_tag("pbl", v.local));
                        let _ = d.entity().add_tag(host, &cell_tag("pbq", base));
                    }
                }
                sub.plot = Some(base);
                let Some(world) = st.worlds.get_mut(dim) else { break };
                world.jobs.push(plotsrv::Job::new(base, lo, hi, Some(write), tick));
            }
        }
        let Some(world) = st.worlds.get_mut(dim) else { break };
        world.subs.insert(id, sub);
        made += 1;
    }
    made
}

// ───────────────────────── блоки на теле ─────────────────────────

/// Ось мира `face` в локальной сетке тела (ближайшая к повёрнутой).
#[cfg_attr(not(test), allow(dead_code))]
fn local_face(rot: DQuat, face: IVec3) -> IVec3 {
    let v = rot.inverse() * face.as_dvec3();
    let a = v.abs();
    if a.x >= a.y && a.x >= a.z {
        IVec3::new(v.x.signum() as i32, 0, 0)
    } else if a.y >= a.z {
        IVec3::new(0, v.y.signum() as i32, 0)
    } else {
        IVec3::new(0, 0, v.z.signum() as i32)
    }
}

impl State {
    /// Поставить блок `state` на тело рядом с его блоком `local`, со стороны `face`
    /// (грань клетки `local` в локальной сетке тела: её точно определяет клиент).
    /// Так ставятся блоки, пока участок тела не готов; потом — через участок.
    fn place_on_body(&mut self, host: &mut dyn ServerHost, dim: &str, id: u64, local: IVec3, face: IVec3, state: BlockState) -> Result<(), String> {
        if self.worlds.get(dim).and_then(|w|w.subs.get(&id)).is_some_and(|s|s.train.is_some()) {
            // A train has no visual-only placement fallback. Refusing here
            // leaves its held item alone if native placement could not write.
            return Err("The block was not placed on the train".into());
        }
        self.add_cell(host, dim, id, local + face, state, vec![[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]], None)
    }

    /// Добавить телу клетку `new` с блоком `state` и формой `boxes`.
    fn add_cell(&mut self, host: &mut dyn ServerHost, dim: &str, id: u64, new: IVec3, state: BlockState, boxes: Vec<Box6>, slide: Option<DVec3>) -> Result<(), String> {
        let uid = self.new_uid();
        let world = self.worlds.get_mut(dim).ok_or("no world")?;
        let pose = world.scene.pose(id).ok_or("the structure is gone")?;
        let body = world.scene.body(id).ok_or("the structure is gone")?;
        if body.specs.contains_key(&new) {
            return Err("there is already a block".into());
        }
        let sub = world.subs.get(&id).ok_or("the structure has no plot")?;
        let on_train = sub.train.is_some();
        if let Some(train) = sub.train {
            let base = sub.plot.filter(|_| sub.plot_ready).ok_or("the carriage is not ready")?;
            let level = level_of(&*host, dim).ok_or("no world")?;
            if level.block_state(&*host, arr_i(base + new)) != Some(state)
                || is_air(&block_id(&*host, state))
                || !railway::train::cells::remember_added(host, dim, train, Some(id), base, new)
            {
                return Err("that spot is outside the carriage's plot".into());
            }
        }
        let mut specs: Vec<BlockSpec> = body.specs.values().cloned().collect();
        specs.push(BlockSpec { local: new, boxes: boxes.clone(), material: weights::of(&*host, state) });
        world.scene.set_blocks(id, &specs);
        let tick = world.tick;
        let uid = if on_train {
            // All cells on a train are rebuilt from its manifest on reopen.
            // Spawning a separate persistent display gives them two owners.
            0
        } else {
            let sstr = host.block_state_string(state).unwrap_or_else(|| block_id(&*host, state));
            let (anchor, plot) = world.subs.get(&id).map_or((pose.com_local, None), |s| (s.anchor, s.plot));
            summon_visual_at(host, dim, &pose, anchor, new, slide.unwrap_or(DVec3::ZERO), &sstr, uid, &boxes, plot);
            world.pending.insert(uid, (id, tick));
            uid
        };
        if let Some(sub) = world.subs.get_mut(&id) {
            sub.visuals.push(Visual { local: new, state, uid, display: None, slide: slide.map(|f| (f, tick)), light: None });
            sub.last_pose = None;
            sub.rev = next_rev();
        }
        Ok(())
    }

    /// Блок клетки `local` тела сменился на `state` с формой `boxes` (дверь открылась,
    /// редстоун зажёгся): обновить вид и, если форма другая, физику.
    fn update_cell(&mut self, host: &mut dyn ServerHost, dim: &str, id: u64, local: IVec3, state: BlockState, boxes: Vec<Box6>, slide: Option<DVec3>) {
        let Some(world) = self.worlds.get_mut(dim) else { return };
        let tick = world.tick;
        let Some(sub) = world.subs.get_mut(&id) else { return };
        let Some(v) = sub.visuals.iter_mut().find(|v| v.local == local) else { return };
        // Рамка выделения поменялась (дверь открылась) — клиенту новую форму.
        if host.state_outline(v.state) != host.state_outline(state) {
            sub.rev = next_rev();
        }
        v.state = state;
        if let Some(f) = slide {
            v.slide = Some((f, tick));
            sub.last_pose = None;
        }
        if let Some(d) = v.display {
            let _ = d.set_block_state(host, state);
        }
        let Some(body) = world.scene.body(id) else { return };
        let mut material = weights::of(&*host, state);
        material.brittle = material.fragile && body.specs.get(&local).is_some_and(|s| s.material.brittle);
        if body.specs.get(&local).is_some_and(|s| s.boxes != boxes || s.material != material) {
            let mut specs: Vec<BlockSpec> = body.specs.values().cloned().collect();
            if let Some(s) = specs.iter_mut().find(|s| s.local == local) {
                s.boxes = boxes;
                s.material = material;
            }
            world.scene.set_blocks(id, &specs);
            sub.rev = next_rev();
        }
    }

    /// Сломать блок `local` тела. Если тело распалось — каждый кусок становится своим телом.
    /// Возвращает состояние сломанного блока и его мировой центр.
    fn break_on_body(&mut self, host: &mut dyn ServerHost, dim: &str, id: u64, local: IVec3) -> Option<(BlockState, DVec3)> {
        let world = self.worlds.get_mut(dim)?;
        if world.subs.get(&id)?.train.is_some() {
            return train_mining::remove_empty(host, dim, world, id, local);
        }
        self.break_cells(host, dim, id, &[local])
    }

    /// Убрать блоки `cells` тела разом: распалось ли оно, решается один раз, когда нет уже ни
    /// одного из них. Возвращает последний убранный блок и его мировой центр.
    fn break_cells(&mut self, host: &mut dyn ServerHost, dim: &str, id: u64, cells: &[IVec3]) -> Option<(BlockState, DVec3)> {
        let world = self.worlds.get_mut(dim)?;
        let pose = world.scene.pose(id)?;
        let (lv, av) = (world.scene.linvel(id), world.scene.angvel(id));
        let old_com = pose.com_world();
        let mut specs = world.scene.body(id)?.specs.clone();
        let mut last = None;
        for local in cells {
            let Some(sub) = world.subs.get_mut(&id) else { break };
            let Some(idx) = sub.visuals.iter().position(|v| v.local == *local).filter(|_| specs.contains_key(local)) else { continue };
            specs.remove(local);
            let gone = sub.visuals.remove(idx);
            if let Some(d) = gone.display {
                world.pending.remove(&gone.uid);
                let _ = d.entity().discard(host);
            }
            last = Some((gone.state, pose.to_world(local.as_dvec3() + 0.5)));
        }
        let last = last?;
        let mut sub = world.subs.remove(&id)?;
        if specs.is_empty() {
            world.scene.remove_body(id);
            return Some(last);
        }

        let set: HashSet<IVec3> = specs.keys().copied().collect();
        let mut comps = physics::connected_components(&set);
        comps.sort_by_key(|c| std::cmp::Reverse(c.len()));
        let mut parts = comps.into_iter();
        let main: Vec<BlockSpec> = parts.next().unwrap().iter().map(|p| specs[p].clone()).collect();
        world.scene.set_blocks(id, &main);
        for part in parts {
            let part_specs: Vec<BlockSpec> = part.iter().map(|p| specs[p].clone()).collect();
            let Some(new_id) = world.scene.add_body(&part_specs, pose.origin, pose.rotation, lv, av) else { continue };
            // Кусок летит со скоростью своего центра масс в теле (v + ω×r), как у Sable.
            if let Some(part_pose) = world.scene.pose(new_id) {
                world.scene.set_velocity(new_id, lv + av.cross(part_pose.com_world() - old_com), av);
            }
            let part_set: HashSet<IVec3> = part.into_iter().collect();
            let (moved, kept): (Vec<Visual>, Vec<Visual>) = std::mem::take(&mut sub.visuals).into_iter().partition(|v| part_set.contains(&v.local));
            sub.visuals = kept;
            for v in &moved {
                if let Some(e) = world.pending.get_mut(&v.uid) {
                    e.0 = new_id;
                }
            }
            let anchor = world.scene.pose(new_id).map_or(DVec3::ZERO, |p| p.com_local);
            // Кусок остаётся на том же участке: его блоки там и стоят.
            let mut part_sub = SubLevel::new(moved, anchor);
            part_sub.plot = sub.plot;
            part_sub.plot_ready = sub.plot_ready;
            world.subs.insert(new_id, part_sub);
        }
        sub.last_pose = None;
        sub.rev = next_rev();
        world.subs.insert(id, sub);
        Some(last)
    }
}

/// Кривая силы толчка от массы (Sable `punchCurve`, масса в блоках Sable): лёгкое тело
/// получает почти постоянную скорость, тяжёлое — импульс, растущий как корень из массы.
fn punch_curve(x: f64) -> f64 {
    const S: f64 = 2.0;
    const E: f64 = 0.5;
    const K: f64 = 0.8;
    const P: f64 = 1.75;
    let u = x - 1.0;
    let g = K / (S * E);
    if x < 1.0 {
        (((P + K - 2.0) * u + K - 1.0) * u + 1.0) * x
    } else {
        let inv = 1.0 / (E - 1.0);
        S * ((u + g.powf(inv)).powf(E) - g.powf(E * inv)) + 1.0
    }
}

/// Толчок тела рукой (Sable `ServerboundPunchSubLevelPacket`): импульс по взгляду (вниз —
/// слабее, ×0.175), по кривой от обобщённой массы в точке удара, ×2.1; не чаще раза в 3 тика;
/// тело, на котором игрок стоит, не толкается. В творческом блок ломается сразу — без толчка.
fn punch(host: &mut dyn ServerHost, st: &mut State, player: PlayerRef, dim: &str, id: u64, at: DVec3) {
    if creative(&*host, Some(player)) {
        return;
    }
    let Some(level) = level_of(&*host, dim) else { return };
    let e = player.entity();
    let (Some(feet), Some(look)) = (e.position(&*host).map(v3), e.view_vector(&*host).map(v3)) else { return };
    let Some(world) = st.worlds.get_mut(dim) else { return };
    let tick = world.tick;
    if world.punches.get(&player).is_some_and(|t| tick < t + 3) {
        return;
    }
    let (Some(pose), Some(sub)) = (world.scene.pose(id), world.subs.get(&id)) else { return };
    if let Some((_, shape)) = &sub.shape
        && walk::rests_on(shape, &pose, feet, 0.1)
    {
        return;
    }
    world.punches.insert(player, tick);
    let mut dir = look.normalize_or_zero();
    if dir.y < 0.0 {
        dir.y *= 0.175;
    }
    let inv = world.scene.inverse_normal_mass(id, at, dir);
    if inv <= 0.0 {
        return;
    }
    let mass = 1.0 / inv / physics::SABLE_MASS;
    let strength = punch_curve(mass) * 2.1 * physics::SABLE_MASS;
    world.scene.apply_impulse(id, dir * strength, at);
    world.scene.wake(id);
    // Крошка от удара.
    let state = sub.visuals.iter().find(|v| v.local == pose.to_local(at - look * 0.01).floor().as_ivec3()).and_then(|v| host.block_state_string(v.state));
    if let Some(text) = state {
        let block = kinetics::block_of(&text);
        let p = at - look * 0.1;
        let n = (hash01(tick ^ id) * 3.0) as u32;
        if n > 0 {
            plotsrv::run_logged(host, &format!("execute in {dim} run particle minecraft:block{{block_state:\"{block}\"}} {:.3} {:.3} {:.3} 0 0 0 0 {n}", p.x, p.y, p.z));
        }
    }
    let _ = level;
}

/// Не в творческом ли режиме игрок (тогда блоки не тратятся и не выпадают).
fn creative(host: &dyn Host, player: Option<PlayerRef>) -> bool {
    player.and_then(|p| p.is_creative(host)).unwrap_or(false)
}

fn dim_of(host: &dyn Host, player: Option<PlayerRef>) -> Option<String> {
    player?.dimension(host).map(|d| d.to_string())
}

// ───────────────────────── хуки ─────────────────────────


// ───────────────────────── сеть: тела у клиентов ─────────────────────────

static TO_CLIENT_SHAPE: OnceLock<ToClient<client::ShapeMsg>> = OnceLock::new();
static TO_CLIENT_SYNC: OnceLock<ToClient<client::SyncMsg>> = OnceLock::new();
static TO_CLIENT_LOOKS: OnceLock<ToClient<client::LooksMsg>> = OnceLock::new();
static TO_SERVER_ACTION: OnceLock<ToServer<client::ActionMsg>> = OnceLock::new();
static TO_CLIENT_LID: OnceLock<ToClient<look::LidMsg>> = OnceLock::new();
static TO_CLIENT_KIN: OnceLock<ToClient<kinetics::KineticMsg>> = OnceLock::new();
static TO_CLIENT_CRACK: OnceLock<ToClient<look::CrackMsg>> = OnceLock::new();
static TO_CLIENT_GLUE: OnceLock<ToClient<createui::GlueMsg>> = OnceLock::new();
/// Действия игроков, пришедшие пакетами; выполняются в тике их уровня.
static ACTIONS: Mutex<Vec<(PlayerRef, client::ActionMsg)>> = Mutex::new(Vec::new());

/// Окна мода на его собственном экране.
fn draw_screens(host: &dyn ClientHost, draw: &mut dyn mod_api::DrawContext, screen: &mod_api::ScreenView<'_>) {
    let m = screen.mouse;
    if ponder_hover::parent_of_overlay().is_none() {
        ponder::render(host, draw, m);
    }
    if toolbelt::ui::override_bg(host) {
        toolbelt::ui::render(host, draw, screen);
        return;
    }
    if wrenchmenu::active(host) {
        wrenchmenu::render(host, draw, screen);
        return;
    }
    if addons::loconautics::picker::active(host) {
        addons::loconautics::picker::render(host, draw, screen);
        return;
    }
    cfg::ui::render(host, draw, m);
    schematic_ui::editor(host, draw);
    blueprint::screen(host, draw, m);
    createui::screen_render(host, draw, m);
    filterui::screen_render(host, draw, m);
    sequencer_ui::render(host, draw, m);
    simulated::ui::render(host, draw, m);
    worldshaper_ui::render(host, draw, m);
    symmetry_ui::render(host, draw, m);
    clipboard_ui::render(host, draw, m);
    railway::station::ui::render(host, draw, m);
    elevator_ui::render(host, draw, m);
    railway::operations::schedule::ui::render(host, draw, m);
    threshold_ui::render(host, draw, m);
    factory_ui::render_screen(host, draw, m);
    displaylink::render_screen(host, draw, m);
    frogport::screen_render(host, draw, screen);
    stockticker::screen_render(host, draw, screen);
}

fn register_payloads(r: &mut dyn Registrar) {
    let mut payloads = r.payload_handlers();
    let mut view = payloads.registrar("3");
    let _ = cart::visual::PACKET.set(view.play_to_client_typed::<cart::visual::Wire>(
        PayloadId("physblock:minecart_couplings".into()),
        |msg, _| { cart::visual::receive(msg); Ok(()) },
    ));
    let _ = train_mining::REPLY.set(view.play_to_client_typed::<client::TrainBreakReply>(
        PayloadId("physblock:train_break_reply".into()),
        |msg, _| { client::finish_train_break(msg); Ok(()) },
    ));
    let shape = view.play_to_client_typed::<client::ShapeMsg>(PayloadId("physblock:shape".into()), |msg, _| {
        client::on_shape(msg);
        Ok(())
    });
    let sync = view.play_to_client_typed::<client::SyncMsg>(PayloadId("physblock:sync".into()), |msg, cx| {
        railway::train::controls::state(msg.train_control);
        if client::on_sync(msg) {
            if let (Some(tok), Ok(host)) = (TO_SERVER_ACTION.get(), cx.client_host()) {
                let resync = client::ActionMsg { kind: client::ACTION_RESYNC, body: 0, x: 0, y: 0, z: 0, nx: 0, ny: 0, nz: 0, hx: 0.0, hy: 0.0, hz: 0.0, floor: None, train_break: None };
                let _ = tok.send(host, &resync);
            }
        }
        Ok(())
    });
    let looks = view.play_to_client_typed::<client::LooksMsg>(PayloadId("physblock:looks".into()), |msg, _| {
        client::on_looks(msg);
        Ok(())
    });
    let _ = TO_CLIENT_LOOKS.set(looks);
    let action = view.play_to_server_typed::<client::ActionMsg>(PayloadId("physblock:action".into()), |msg, cx| {
        let player = cx.player().map_err(|e| format!("{e:?}"))?;
        if matches!(msg.kind, client::ACTION_PICK | client::ACTION_PICK_DATA) {
            // A hint only. No stack, plot address, inventory write or trusted hit point on the wire.
            if let Ok(host) = cx.server_host() && let Some(level) = player.level(host) {
                moving_pick::queue(player, level, &msg);
            }
            return Ok(());
        }
        // Route the wagon click directly to its authenticated player tick.
        // Sending it through the level queue first makes the aim one tick older.
        if matches!(msg.kind,client::ACTION_MINE|client::ACTION_MINE_HELD)
            && let Ok(host) = cx.server_host()
            && let Some(level) = player.level(host)
            && let Some(dim) = dim_of(host,Some(player))
        {
            let train = state().worlds.get(&dim).and_then(|w|w.subs.get(&(msg.body as u64))).and_then(|s|s.train);
            if let Some(train) = train {
                if !train_mining::queue(host,player,level,train,&msg) {
                    train_mining::reply_for_action(host,player,&msg,false);
                }
                return Ok(());
            }
        }
        // Всегда в тике уровня: пакет приходит в ход самого игрока, и фейковый игрок
        // участка в это время действовать не может (игра отвечает Busy).
        {
            let mut q = ACTIONS.lock().unwrap_or_else(|e| e.into_inner());
            if q.len() < 256 {
                q.push((player, msg));
                return Ok(());
            }
        }
        if let Ok(host) = cx.server_host() {
            train_mining::reply_for_action(host, player, &msg, false);
        }
        Ok(())
    });
    let _ = railway::device_hint::PACKET.set(view.play_to_client_typed::<railway::device_hint::Notice>(PayloadId("physblock:bound_track_hint".into()),|msg,_|{railway::device_hint::receive(msg);Ok(())}));
    let _ = railway::requirements::PACKET.set(view.play_to_client_typed::<railway::requirements::Notice>(PayloadId("physblock:track_cost_hint".into()),|msg,_|{railway::requirements::receive(msg);Ok(())}));
    let _ = railway::train::hud::PACKET.set(view.play_to_client_typed::<railway::train::hud::Status>(PayloadId("physblock:train_hud".into()),|msg,_|{
        railway::train::hud::receive(msg);Ok(())
    }));
    let _ = railway::train::relocate::PACKET.set(view.play_to_client_typed::<railway::train::relocate::Lines>(PayloadId("physblock:train_relocate".into()),|msg,_|{railway::train::relocate::receive(msg);Ok(())}));
    let _ = suggest::PACKET.set(view.play_to_client_typed::<suggest::Hints>(PayloadId("physblock:suggestions".into()),|msg,_|{suggest::receive(msg);Ok(())}));
    let _ = railway::train::horn::PACKET.set(view.play_to_client_typed::<railway::train::horn::Message>(PayloadId("physblock:train_horn".into()), |msg, _| { railway::train::horn::receive(msg); Ok(()) }));
    let _ = railway::train::visual::PACKET.set(view.play_to_client_typed::<railway::train::visual::TrainVisual>(PayloadId("physblock:train_visual".into()), |msg, _| {railway::train::visual::receive(msg); Ok(())}));
    let _ = controls::PANELS.set(view.play_to_client_typed::<controls::PanelMsg>(PayloadId("physblock:panels".into()), |msg, _| {
        controls::receive(msg);
        Ok(())
    }));
    let lid = view.play_to_client_typed::<look::LidMsg>(PayloadId("physblock:lid".into()), |msg, _| {
        look::on_lid(msg);
        Ok(())
    });
    let crack = view.play_to_client_typed::<look::CrackMsg>(PayloadId("physblock:crack".into()), |msg, _| {
        look::on_crack(msg);
        Ok(())
    });
    let kin = view.play_to_client_typed::<kinetics::KineticMsg>(PayloadId("physblock:kinetic".into()), |msg, _| {
        kinetics::on_msg(msg);
        Ok(())
    });
    let glue = view.play_to_client_typed::<createui::GlueMsg>(PayloadId("physblock:glue".into()), |msg, _| {
        createui::on_glue(msg);
        Ok(())
    });
    let lever = view.play_to_client_typed::<assembler::LeverMsg>(PayloadId("physblock:lever".into()), |msg, _| {
        assembler::client::on_msg(msg);
        Ok(())
    });
    let ui = view.play_to_server_typed::<createui::UiMsg>(PayloadId("physblock:create_ui".into()), |msg, cx| {
        let player = cx.player().map_err(|e| format!("{e:?}"))?;
        if msg.kind == createui::UI_ARM_DESELECT {
            if let Ok(host) = cx.server_host() { arm::forget_from_sender(host,player,&msg); }
            return Ok(());
        }
        if msg.kind == createui::UI_EJECTOR_DESELECT {
            ejector::deselect(player.uuid());
            return Ok(());
        }
        create::queue_ui(player, msg);
        Ok(())
    });
    let _ = railway::train::roadkill::PACKET.set(view.play_to_server_typed::<railway::train::roadkill::Message>(PayloadId("physblock:train_collision".into()), |msg, cx| {
        railway::train::roadkill::queue(cx.player().map_err(|e| format!("{e:?}"))?, msg);
        Ok(())
    }));
    let _ = ejector::ELYTRA.set(view.play_to_client_typed::<ejector::Elytra>(PayloadId("physblock:ejector_elytra".into()), |_, _| {
        ejector::deploy_elytra();
        Ok(())
    }));
    let belt = view.play_to_client_typed::<beltinv::BeltMsg>(PayloadId("physblock:belt_items".into()), |msg, _| {
        beltinv::on_msg(msg);
        Ok(())
    });
    let _ = beltinv::TO_CLIENT.set(belt);
    let ropes = view.play_to_client_typed::<rope::RopeMsg>(PayloadId("physblock:ropes".into()), |msg, _| {
        rope::on_msg(msg);
        Ok(())
    });
    let _ = rope::TO_CLIENT.set(ropes);
    let wheels = view.play_to_client_typed::<wheel::WheelMsg>(PayloadId("physblock:wheels".into()), |msg, _| {
        wheel::on_msg(msg);
        Ok(())
    });
    let _ = wheel::TO_CLIENT.set(wheels);
    let press = view.play_to_client_typed::<machines::PressMsg>(PayloadId("physblock:press".into()), |msg, _| {
        machines::on_msg(msg);
        Ok(())
    });
    let _ = machines::TO_CLIENT.set(press);
    let fsync = view.play_to_client_typed::<filters::FilterSync>(PayloadId("physblock:filter_sync".into()), |msg, _| {
        filterui::on_sync(msg);
        Ok(())
    });
    let _ = filters::TO_CLIENT.set(fsync);
    let fact = view.play_to_server_typed::<filters::FilterAct>(PayloadId("physblock:filter_act".into()), |msg, cx| {
        let player = cx.player().map_err(|e| format!("{e:?}"))?;
        filters::queue(player, msg);
        Ok(())
    });
    let _ = filters::TO_SERVER.set(fact);
    let csync = view.play_to_client_typed::<chainconv::ChainSync>(PayloadId("physblock:chain_sync".into()), |msg, _| {
        chainconv::on_sync(msg);
        Ok(())
    });
    let _ = chainconv::TO_CLIENT.set(csync);
    let cact = view.play_to_server_typed::<chainconv::ChainAct>(PayloadId("physblock:chain_act".into()), |msg, cx| {
        let player = cx.player().map_err(|e| format!("{e:?}"))?;
        chainconv::queue(player, msg);
        Ok(())
    });
    let _ = chainconv::TO_SERVER.set(cact);
    let preq = view.play_to_client_typed::<frogport::PortRequest>(PayloadId("physblock:port_request".into()), |msg, _| {
        frogport::on_request(msg);
        Ok(())
    });
    let _ = frogport::TO_CLIENT.set(preq);
    let pplace = view.play_to_server_typed::<frogport::PortPlace>(PayloadId("physblock:port_place".into()), |msg, cx| {
        let player = cx.player().map_err(|e| format!("{e:?}"))?;
        frogport::queue_place(player, msg);
        Ok(())
    });
    let _ = frogport::TO_SERVER_PLACE.set(pplace);
    let pconf = view.play_to_server_typed::<frogport::PortConfig>(PayloadId("physblock:port_config".into()), |msg, cx| {
        let player = cx.player().map_err(|e| format!("{e:?}"))?;
        frogport::queue_config(player, msg);
        Ok(())
    });
    let _ = frogport::TO_SERVER_CONFIG.set(pconf);
    let schematic=view.play_to_server_typed::<schematics::Message>(PayloadId("physblock:schematic".into()), |m,c|{
        let player=c.player().map_err(|e|format!("{e:?}"))?;
        schematics::queue(player.uuid(),m);Ok(())
    });
    let _=schematics::SEND.set(schematic);
    let bp_action=view.play_to_server_typed::<blueprint::Act>(PayloadId("physblock:crafting_blueprint_action".into()), |a,c| {
        let p=c.player().map_err(|e|format!("{e:?}"))?;
        blueprint::queue(p.uuid(),a);Ok(())
    });
    let _=blueprint::SERVER.set(bp_action);
    let bp_open=view.play_to_client_typed::<blueprint::Open>(PayloadId("physblock:crafting_blueprint_open".into()), |a,_| {blueprint::open(a);Ok(())});
    let _=blueprint::CLIENT.set(bp_open);
    let diagram_act = view.play_to_server_typed::<simulated::diagram::Act>(PayloadId("physblock:contraption_diagram_action".into()), |a, c| {
        let p = c.player().map_err(|e| format!("{e:?}"))?;
        simulated::diagram::queue(p.uuid(), a);
        Ok(())
    });
    let _ = simulated::diagram::SERVER.set(diagram_act);
    let diagram_sheet = view.play_to_client_typed::<simulated::diagram::Sheet>(PayloadId("physblock:contraption_diagram".into()), |s, _| {
        simulated::diagram::receive(s);
        Ok(())
    });
    let _ = simulated::diagram::CLIENT.set(diagram_sheet);
    let hit = view.play_to_server_typed::<simulated::plunger::Hit>(PayloadId("physblock:plunger_hit".into()), |h, c| {
        let p = c.player().map_err(|e| format!("{e:?}"))?;
        simulated::plunger::queue_hit(p.uuid(), h);
        Ok(())
    });
    let _ = simulated::plunger::HIT.set(hit);
    let all = view.play_to_client_typed::<simulated::plunger::Plungers>(PayloadId("physblock:plungers".into()), |m, _| {
        simulated::plunger::heard(m);
        Ok(())
    });
    let _ = simulated::plunger::TO_CLIENT.set(all);
    let shot = view.play_to_client_typed::<simulated::plunger::Shot>(PayloadId("physblock:plunger_shot".into()), |m, _| {
        simulated::plunger::shot(m);
        Ok(())
    });
    let _ = simulated::plunger::SHOT.set(shot);
    let drag = view.play_to_server_typed::<simulated::staff::Drag>(PayloadId("physblock:staff_drag".into()), |d, c| {
        let p = c.player().map_err(|e| format!("{e:?}"))?;
        simulated::staff::queue_drag(p.uuid(), d);
        Ok(())
    });
    let _ = simulated::staff::DRAG.set(drag);
    let toggle = view.play_to_server_typed::<simulated::staff::Toggle>(PayloadId("physblock:staff_lock".into()), |t, c| {
        let p = c.player().map_err(|e| format!("{e:?}"))?;
        simulated::staff::queue_toggle(p.uuid(), t);
        Ok(())
    });
    let _ = simulated::staff::TOGGLE.set(toggle);
    let told = view.play_to_client_typed::<simulated::staff::Told>(PayloadId("physblock:staff_state".into()), |t, _| {
        simulated::staff::heard(t);
        Ok(())
    });
    let _ = simulated::staff::TO_CLIENT.set(told);
    let seas = view.play_to_client_typed::<simulated::endsea::Seas>(PayloadId("physblock:end_sea".into()), |t, _| {
        simulated::endsea::heard(t);
        Ok(())
    });
    let _ = simulated::endsea::TO_CLIENT.set(seas);
    let rules = view.play_to_client_typed::<weights::Rules>(PayloadId("physblock:block_weights".into()), |t, _| {
        weights::heard(t);
        Ok(())
    });
    let _ = weights::TO_CLIENT.set(rules);
    let blown = view.play_to_client_typed::<gusts::Blown>(PayloadId("physblock:gust".into()), |t, _| {
        gusts::heard(t);
        Ok(())
    });
    let _ = gusts::TO_CLIENT.set(blown);

    let leff = view.play_to_client_typed::<stocklink::LinkEffect>(PayloadId("physblock:link_effect".into()), |msg, _| {
        stocklink::on_effect(msg);
        Ok(())
    });
    let _ = stocklink::TO_CLIENT.set(leff);
    let geff = view.play_to_client_typed::<factory::GaugeEffect>(PayloadId("physblock:gauge_effect".into()), |msg, _| {
        factory_ui::on_effect(msg);
        Ok(())
    });
    let _ = factory::TO_CLIENT.set(geff);
    let sym = view.play_to_client_typed::<symmetry::Effect>(PayloadId("physblock:symmetry_effect".into()), |msg, _| {
        symmetry::on_effect(msg);
        Ok(())
    });
    let _ = symmetry::TO_CLIENT.set(sym);
    let highlight = view.play_to_client_typed::<commands::Highlight>(PayloadId("physblock:highlight".into()), |msg, _| {
        commands::on_highlight(msg);
        Ok(())
    });
    let _ = commands::TO_CLIENT.set(highlight);
    let lheld = view.play_to_client_typed::<stocklink::HeldFreq>(PayloadId("physblock:link_held".into()), |msg, _| {
        stocklink::on_held(msg);
        Ok(())
    });
    let _ = stocklink::HELD_TO_CLIENT.set(lheld);
    let pop = view.play_to_client_typed::<pkgentity::PopMsg>(PayloadId("physblock:package_pop".into()), |msg, _| {
        pkgentity::on_pop(msg);
        Ok(())
    });
    let _ = pkgentity::TO_CLIENT.set(pop);
    let pipe = view.play_to_client_typed::<fluid_fx::PipeMsg>(PayloadId("physblock:pipe_flow".into()), |msg, _| {
        fluid_fx::on_pipe(msg);
        Ok(())
    });
    let _ = fluid_fx::TO_CLIENT.set(pipe);
    let shot = view.play_to_client_typed::<potato::ShotMsg>(PayloadId("physblock:potato_shot".into()), |msg, _| {
        potato::on_shot(msg);
        Ok(())
    });
    let _ = potato::SHOT_TO_CLIENT.set(shot);
    let beam = view.play_to_client_typed::<zapper::BeamMsg>(PayloadId("physblock:zapper_beam".into()), |msg, _| {
        zapper::on_beam(msg);
        Ok(())
    });
    let _ = zapper::TO_CLIENT.set(beam);
    let hit = view.play_to_client_typed::<potato::HitMsg>(PayloadId("physblock:potato_hit".into()), |msg, _| {
        potato::on_hit(msg);
        Ok(())
    });
    let _ = potato::HIT_TO_CLIENT.set(hit);
    let tmsg = view.play_to_client_typed::<stockticker::TickerMsg>(PayloadId("physblock:ticker".into()), |msg, _| {
        stockticker::on_msg(msg);
        Ok(())
    });
    let _ = stockticker::TO_CLIENT.set(tmsg);
    let tact = view.play_to_server_typed::<stockticker::TickerAct>(PayloadId("physblock:ticker_act".into()), |msg, cx| {
        let player = cx.player().map_err(|e| format!("{e:?}"))?;
        stockticker::queue(player.uuid(), msg);
        Ok(())
    });
    let _ = stockticker::TO_SERVER.set(tact);
    let _ = TO_CLIENT_GLUE.set(glue);
    let _ = assembler::TO_CLIENT.set(lever);
    let _ = createui::TO_SERVER_UI.set(ui);
    let _ = TO_CLIENT_KIN.set(kin);
    let _ = TO_CLIENT_LID.set(lid);
    let _ = TO_CLIENT_CRACK.set(crack);
    let _ = TO_CLIENT_SHAPE.set(shape);
    let _ = TO_CLIENT_SYNC.set(sync);
    let _ = TO_SERVER_ACTION.set(action);
}

/// Игроки этого уровня.
fn level_players(host: &dyn ServerHost, level: LevelRef) -> Vec<PlayerRef> {
    let mut out = level.online_players(host).unwrap_or_default();
    for p in host.players().server_players() {
        if !out.contains(&p) && p.level(host) == Some(level) {
            out.push(p);
        }
    }
    out
}

fn pose_key(p: &BodyPose) -> [f64; 7] {
    [p.origin.x, p.origin.y, p.origin.z, p.rotation.x, p.rotation.y, p.rotation.z, p.rotation.w]
}

fn shape_msg(host: &dyn Host, dim: &str, id: u64, body: &physics::Body, sub: &SubLevel) -> client::ShapeMsg {
    let mut cells = net_cells(host, dim, id, body, sub);
    if let Some(c) = sub.clip {
        cells.retain(|n| !c.hidden(IVec3::new(n.x, n.y, n.z)));
    }
    client::ShapeMsg { train: sub.train.is_some(), dim: dim.to_owned(), body: id as i64, cells }
}

/// Клетки тела для клиента, без обрезки порталом.
fn net_cells(host: &dyn Host, dim: &str, id: u64, body: &physics::Body, sub: &SubLevel) -> Vec<client::NetCell> {
    let nb = |b: &[f64; 6]| client::NetBox { x0: b[0] as f32, y0: b[1] as f32, z0: b[2] as f32, x1: b[3] as f32, y1: b[4] as f32, z1: b[5] as f32 };
    let mut removable = sub.train.zip(sub.plot).filter(|_| sub.plot_ready)
        .map(|(train, plot)| railway::train::cells::removable_snapshot(dim, train, id, plot))
        .unwrap_or_default();
    if !removable.is_empty() {
        let level = level_of(host, dim);
        removable.retain(|&cell| {
            let Some(pos) = sub.plot.and_then(|base| base.checked_add(cell)) else { return false };
            let Some(level) = level else { return false };
            level.fluid_state(host, pos.to_array()).is_some_and(|f| f.is_empty())
                && level.block_state(host, pos.to_array()).is_some_and(|state|
                    !train_mining::always_protected(&block_id(host, state)))
        });
    }
    let states: HashMap<IVec3, BlockState> = sub.visuals.iter().rev().map(|v| (v.local, v.state)).collect();
    body.specs
        .values()
        .map(|s| client::NetCell {
            train_edit: removable.contains(&s.local),
            outline: states
                .get(&s.local)
                .and_then(|&state| host.state_outline(state))
                .map(|o| o.iter().map(nb).collect())
                .unwrap_or_default(),
            x: s.local.x,
            y: s.local.y,
            z: s.local.z,
            boxes: s
                .boxes
                .iter()
                .map(|b| client::NetBox { x0: b[0] as f32, y0: b[1] as f32, z0: b[2] as f32, x1: b[3] as f32, y1: b[4] as f32, z1: b[5] as f32 })
                .collect(),
        })
        .collect()
}

/// Разослать игрокам уровня формы новых/изменённых тел и позы сдвинувшихся.
fn sync_players(host: &mut dyn ServerHost, dim: &str, level: LevelRef, world: &LevelWorld, seen: &mut HashMap<PlayerRef, Seen>, enabled: bool) {
    let (Some(shape_tok), Some(sync_tok)) = (TO_CLIENT_SHAPE.get(), TO_CLIENT_SYNC.get()) else { return };
    let moving_seats = seat::follow_bodies(host,dim,level,world);
    let ids = if enabled { world.scene.body_ids() } else { Vec::new() };
    let ghosts = if enabled { railway::train::halves::ghosts(dim) } else { Vec::new() };
    let seam = railway::train::halves::seam_state(&*host);
    for p in level_players(&*host, level) {
        // Игрок идёт по телу: высота падения не копится (сервер считает урон от падения сам).
        if let Some(feet) = p.entity().position(&*host).map(v3) {
            if world.scene.raycast(feet + DVec3::new(0.0, 0.3, 0.0), -DVec3::Y, 1.0).is_some()
                || ghosts.iter().any(|g| walk::rests_on_box(&g.shape, &g.pose, feet, walk::PLAYER, 0.7))
            {
                let _ = p.entity().reset_fall_distance(host);
            }
        }
        let s = seen.entry(p).or_default();
        if s.dim != dim {
            *s = Seen { dim: dim.to_owned(), ..Default::default() };
            // Сброс клиента — до форм: иначе он сотрёт формы, присланные в этом же тике.
            let m = client::SyncMsg { seat: None, dim: dim.to_owned(), reset: true, train_control: None, removed: vec![], poses: vec![] };
            let _ = sync_tok.send(host, p, &m);
        }
        let mut removed = Vec::new();
        s.shapes.retain(|id, _| {
            let keep = ids.contains(id) || ghosts.iter().any(|g| g.id == *id);
            if !keep {
                removed.push(*id as i64);
            }
            keep
        });
        for r in &removed {
            s.poses.remove(&(*r as u64));
            s.looks.remove(&(*r as u64));
            s.panels.remove(&(*r as u64));
        }
        let mut poses = Vec::new();
        for id in &ids {
            let (Some(body), Some(sub), Some(pose)) = (world.scene.body(*id), world.subs.get(id), world.scene.pose(*id)) else { continue };
            if s.shapes.get(id) != Some(&sub.rev) {
                let m = shape_msg(&*host, dim, *id, body, sub);
                if shape_tok.send(host, p, &m).is_err() {
                    continue;
                }
                s.shapes.insert(*id, sub.rev);
                s.poses.remove(id);
            }
            if let Some(tok) = TO_CLIENT_LOOKS.get() {
                let anchors = cart::anchor_visuals(&*host, sub);
                let rows = sub.visuals.iter().filter_map(|v| {
                    Some((v.local, railway::train::halves::look(sub.clip, v.local, v.state, seam)?, v.slide))
                });
                send_looks(host, tok, p, dim, *id, rows, anchors, sub.train.is_some(), world.tick, s.looks.entry(*id).or_default());
            }
            controls::sync(host, p, dim, *id, sub, &mut s.panels);
            if let Some(train)=sub.train && (world.tick%2==0 || !s.poses.contains_key(id)){
                let states = |c: IVec3| sub.visuals.iter().find(|v| v.local == c).map(|v| v.state);
                railway::train::visual::send(host,p,dim,*id,train,None,sub.clip,&states);
            }
            if sub.train.is_none() {
                addons::loconautics::train::show(host, p, dim, *id, world.tick, !s.poses.contains_key(id));
            }

            let k = pose_key(&pose);
            let moved = s.poses.get(id).is_none_or(|old| {
                let last = client::pose_from_msg(&client::PoseMsg { body: 0, ox: old[0], oy: old[1], oz: old[2], qx: old[3], qy: old[4], qz: old[5], qw: old[6] });
                shape::pose_moved(&last, &pose, POSE_EPS_MOVE, POSE_EPS_DEG)
            });
            if moved {
                s.poses.insert(*id, k);
                poses.push(client::PoseMsg { body: *id as i64, ox: k[0], oy: k[1], oz: k[2], qx: k[3], qy: k[4], qz: k[5], qw: k[6] });
            }
        }
        // Половины вагонов, чьи блоки стоят по ту сторону портала.
        for g in &ghosts {
            if s.shapes.get(&g.id) != Some(&g.rev) {
                if shape_tok.send(host, p, &g.message(dim)).is_err() {
                    continue;
                }
                s.shapes.insert(g.id, g.rev);
                s.poses.remove(&g.id);
            }
            if let Some(tok) = TO_CLIENT_LOOKS.get() {
                let rows = g.visuals.iter().filter_map(|&(c, state)| Some((c, railway::train::halves::look(Some(g.clip), c, state, seam)?, None)));
                send_looks(host, tok, p, dim, g.id, rows, Vec::new(), true, world.tick, s.looks.entry(g.id).or_default());
            }
            if world.tick % 2 == 0 || !s.poses.contains_key(&g.id) {
                let states = |c: IVec3| g.visuals.iter().find(|v| v.0 == c).map(|v| v.1);
                railway::train::visual::send(host, p, dim, g.id, g.train, Some((g.car, g.pose.rotation)), Some(g.clip), &states);
            }
            let k = pose_key(&g.pose);
            if s.poses.insert(g.id, k) != Some(k) {
                poses.push(client::PoseMsg { body: g.id as i64, ox: k[0], oy: k[1], oz: k[2], qx: k[3], qy: k[4], qz: k[5], qw: k[6] });
            }
        }
        if enabled && world.tick % 6 == 0 { railway::train::hud::send(host,dim,p); }
        let train_control = enabled.then(|| railway::train::controls::lease(dim,p)).flatten();
        let seat = enabled.then(|| moving_seats.get(&p.entity().id()).copied().or_else(|| railway::train::seat_binding(host,dim,p))).flatten();
        if seat != s.seat || !removed.is_empty() || !poses.is_empty() || train_control != s.train_control
            || (train_control.is_some() && world.tick % 4 == 0)
        {
            let m = client::SyncMsg { seat, dim: dim.to_owned(), reset: false, train_control, removed, poses };
            match sync_tok.send(host, p, &m) {
                Ok(_) => { s.seat = seat; s.train_control = train_control; },
                Err(why) if train_control != s.train_control && world.tick % 20 == 0 =>
                    eprintln!("physblock: could not synchronize train controls: {why:?}"),
                Err(_) => {}
            }
        }
    }
}

/// Отправить игроку изменившиеся виды клеток тела `id` (`sent` — что у него уже есть).
/// Первый раз — все клетки; потом только сменившиеся и опустевшие. Так новый блок
/// появляется у клиента сразу в своей клетке, а дверь или лампа меняются без пересылки тела.
#[allow(clippy::too_many_arguments)]
fn send_looks(
    host: &mut dyn ServerHost,
    tok: &ToClient<client::LooksMsg>,
    p: PlayerRef,
    dim: &str,
    id: u64,
    rows: impl Iterator<Item = (IVec3, BlockState, Option<(DVec3, u64)>)>,
    anchors: Vec<(IVec3, BlockState)>,
    train: bool,
    tick: u64,
    sent: &mut HashMap<IVec3, (BlockState, Option<(DVec3, u64)>)>,
) {
    let full = sent.is_empty();
    let mut cells = Vec::new();
    let mut present = HashSet::new();
    for (local, block, slide) in rows {
        if is_air(&block_id(&*host, block)) {
            continue;
        }
        present.insert(local);
        let key = (block, slide);
        if sent.get(&local) == Some(&key) {
            continue;
        }
        let Some(mut state) = host.block_state_string(block) else { continue };
        if train && kinetics::block_of(&state) == railway::train::controls::ID {
            // Client model only: the original baked open shell has no levers.
            // The train overlay is the sole owner of the moving cover and levers.
            state=railway::train::controls::mounted_model_state(&state);
        }
        let (from, age) = slide
            .filter(|(f, start)| slide_offset(*f, *start, tick).is_some())
            .map_or((DVec3::ZERO, 0), |(f, start)| (f, tick.saturating_sub(start) as i32));
        cells.push(client::NetLook { x: local.x, y: local.y, z: local.z, state, sx: from.x as f32, sy: from.y as f32, sz: from.z as f32, age });
        sent.insert(local, key);
    }
    // Mounted anchor is visible in the world-space model only. It never
    // enters physical specs, plot blocks, item NBT or block placement.
    for (cell,state) in anchors {
        if present.insert(cell) && sent.get(&cell)!=Some(&(state,None))
            && let Some(s)=host.block_state_string(state)
        {
            cells.push(client::NetLook {x:cell.x,y:cell.y,z:cell.z,state:s,sx:0.,sy:0.,sz:0.,age:0});
            sent.insert(cell,(state,None));
        }
    }
    sent.retain(|c, _| {
        let keep = present.contains(c);
        if !keep {
            cells.push(client::NetLook { x: c.x, y: c.y, z: c.z, state: String::new(), sx: 0.0, sy: 0.0, sz: 0.0, age: 0 });
        }
        keep
    });
    if cells.is_empty() {
        return;
    }
    // Большое тело — несколькими пакетами (у пакета есть предел размера).
    let mut first = true;
    for chunk in cells.chunks(1024) {
        let msg = client::LooksMsg { dim: dim.to_owned(), body: id as i64, full: full && first, cells: chunk.to_vec() };
        if tok.send(host, p, &msg).is_err() {
            sent.clear(); // не дошло — в следующий тик всё заново
            return;
        }
        first = false;
    }
}

fn run_action(host: &mut dyn ServerHost, st: &mut State, player: PlayerRef, msg: &client::ActionMsg) {
    let mut queued = false;
    run_action_inner(host, st, player, msg, &mut queued);
    if !queued {
        // Placement still goes through the real plot/journal and permission path.
        // The response is a visual verdict, never another inventory operation.
        let placed = (msg.kind == client::ACTION_USE && msg.train_break.is_some()).then(|| {
            let at = train_mining::edited_cell(msg)?;
            let w = st.worlds.get(&dim_of(host,Some(player))?)?;
            let id = msg.body as u64;
            let sub = w.subs.get(&id)?;
            let plot = sub.plot.filter(|_| sub.train.is_some() && sub.plot_ready)?.checked_add(at)?;
            let row = sub.visuals.iter().find(|v|v.local == at)?;
            let authoritative = player.level(host)?.block_state(host,plot.to_array())?;
            Some(train_mining::may_edit(host,player) && authoritative == row.state
                && !is_air(&block_id(host,authoritative)))
        }).flatten().unwrap_or(false);
        train_mining::reply_for_action(host, player, msg, placed);
    }
}

fn run_action_inner(host: &mut dyn ServerHost, st: &mut State, player: PlayerRef, msg: &client::ActionMsg, queued: &mut bool) {
    if msg.kind == client::ACTION_RESYNC {
        // Забыть, что игроку уже отправлено: в следующем тике он получит сброс и все формы.
        st.seen.remove(&player);
        return;
    }
    let Some(dim) = dim_of(&*host, Some(player)) else { return };
    let id = msg.body as u64;
    let local = IVec3::new(msg.x, msg.y, msg.z);
    let face = IVec3::new(msg.nx, msg.ny, msg.nz);
    if face.abs().element_sum() != 1 {
        return;
    }
    if railway::train::halves::click(host, &dim, msg, player) {
        return;
    }
    let Some(world) = st.worlds.get_mut(&dim) else { return };
    let (Some(pose), Some(body)) = (world.scene.pose(id), world.scene.body(id)) else { return };
    if !body.specs.contains_key(&local) || world.subs.get(&id).and_then(|s| s.clip).is_some_and(|c| c.hidden(local)) {
        return;
    }
    // Досягаемость: от глаз до клетки (с запасом на задержку сети).
    let e = player.entity();
    let Some(eye) = e.eye_position(&*host).map(v3) else { return };
    let center = pose.to_world(local.as_dvec3() + 0.5);
    if (center - eye).length() > 8.0 {
        return;
    }
    // Точка клика приходит в сетке тела: та, что игрок видел, при любой разнице поз.
    let hit_w = pose.to_world(DVec3::new(msg.hx, msg.hy, msg.hz));
    let living = mod_api::LivingRef::new(e);
    if msg.kind == client::ACTION_PUNCH {
        punch(host, st, player, &dim, id, hit_w);
        return;
    }
    // Удар по чужому блоку: сначала его мод (ящик выдаёт предмет), потом ломание.
    if matches!(msg.kind,client::ACTION_MINE|client::ACTION_MINE_HELD|client::ACTION_MINE_DONE|client::ACTION_BREAK)
        && let Some(sub) = world.subs.get(&id).filter(|s| s.plot_ready) && let Some(base) = sub.plot
        && let Some(state) = sub.visuals.iter().find(|v| v.local == local).and_then(|v| host.block_state_string(v.state))
        && native_use::foreign(&state)
        && native_use::hold_mining(player, &dim, base + local, msg)
    {
        return;
    }
    // Клиент ломающего уже показал звук и частицы (предсказал ломание): сервер шлёт их
    // только остальным.
    if let Some(sub) = world.subs.get(&id) && let Some(train) = sub.train
        && matches!(msg.kind,client::ACTION_MINE|client::ACTION_MINE_HELD|client::ACTION_MINE_DONE|client::ACTION_BREAK) {
        // A direct BREAK or unsolicited DONE must never bypass survival progress.
        if matches!(msg.kind,client::ACTION_MINE|client::ACTION_MINE_HELD) && sub.plot_ready
            && let Some(plot) = sub.plot && let Some(level) = player.level(&*host)
            && railway::train::cells::can_remove_editable(&dim,train,id,plot,local) {
            *queued = train_mining::queue(host, player, level, train, msg);
        }
        return;
    }
    let mut quiet = false;
    let kind = match msg.kind {
        client::ACTION_MINE | client::ACTION_MINE_HELD => {
            let hit = hit_w;
            match plotsrv::mine(host, st, player, &dim, id, local, face, hit, msg.kind == client::ACTION_MINE_HELD) {
                Some(q) => quiet = q,
                None => return,
            }
            client::ACTION_BREAK
        }
        client::ACTION_MINE_DONE => {
            if !plotsrv::finish_mine(host, st, player, &dim, id, local) {
                return;
            }
            quiet = true;
            client::ACTION_BREAK
        }
        k => k,
    };
    match kind {
        client::ACTION_BREAK if plotsrv::break_at(host, st, player, &dim, id, local, quiet) => {
            plotsrv::apply_changes(host, st);
        }
        client::ACTION_BREAK => {
            let broken = st.break_on_body(host, &dim, id, local);
            if let Some((state, at)) = broken {
                if !creative(&*host, Some(player)) {
                    if let (Some(level), Some(item)) = (level_of(&*host, &dim), host.block_item(state.block())) {
                        let _ = level.spawn_item(host, at.x, at.y, at.z, mod_api::ItemStack::of(item), 10);
                    }
                }
            }
            let _ = living.swing(host, Hand::Main, false);
        }
        client::ACTION_USE => {
            let Some(world) = st.worlds.get_mut(&dim) else { return };
            // This route can use a fake actor or a raw fallback to place real
            // blocks. Refuse train changes before either path sees the click.
            if world.subs.get(&id).is_some_and(|s| s.train.is_some())
                && !train_mining::may_edit(host, player)
            {
                return;
            }
            if let Some(level)=level_of(&*host,&dim) && railway::train::body_control(host,level,&dim,world,id,local,player){return;}
            if seat::body_click(host,&dim,world,id,local,player) { return; }
            let mut block_in_hand = false;
            for hand in Hand::BOTH {
                let Some(stack) = living.hand_item(&*host, hand) else { continue };
                block_in_hand |= hand == Hand::Main && host.item_block(stack.item()).is_some();
            }
            // Не ставить блок в самого игрока.
            let new_center = pose.to_world((local + face).as_dvec3() + 0.5);
            let sneaking = e.is_shift_key_down(&*host).unwrap_or(false);
            let into_player = e.position(&*host).map(v3).is_some_and(|pos| {
                let d = new_center - pos;
                d.x.abs() < 0.3 + 0.45 && d.z.abs() < 0.3 + 0.45 && d.y > -0.45 && d.y < 1.8 + 0.45
            });
            // Блок на участке: клик выполняет фейковый игрок (двери, рычаги, сундуки, печи,
            // установка блока с правильным поворотом).
            let target = world.subs.get(&id).and_then(|s| s.visuals.iter().find(|v| v.local == local)).map(|v| v.state);
            let interactive = !sneaking && target.is_some_and(|t| is_interactive(&*host, t));
            if block_in_hand && into_player && !interactive {
                return;
            }
            // Шина на крепление колеса на теле — от лица настоящего игрока (шина уходит в
            // его руку, а не фейку).
            let held_id = living.hand_item(&*host, Hand::Main).map(|st| st.item().id(&*host).to_string()).unwrap_or_default();
            if let Some(base) = world.subs.get(&id).filter(|s| s.plot_ready).and_then(|s| s.plot)
                && let Some(state) = target.and_then(|t| host.block_state_string(t))
                && controls::takes_click(&state, &held_id, sneaking)
                && let Some(level) = level_of(&*host, &dim)
            {
                controls::body_click(host, level, &dim, base + local, player, msg.floor);
                let _ = living.swing(host, Hand::Main, false);
                return;
            }
            if let Some(base) = world.subs.get(&id).filter(|s| s.plot_ready).and_then(|s| s.plot)
                && let Some(state) = target.and_then(|t| host.block_state_string(t))
                && wheel::takes_click(&state, face, if held_id == "minecraft:air" { "" } else { &held_id })
                && let Some(level) = level_of(&*host, &dim)
            {
                let at = pose.to_world(local.as_dvec3() + 0.5);
                if wheel::swap(host, &dim, level, base + local, player, Hand::Main, at) {
                    let _ = living.swing(host, Hand::Main, false);
                }
                return;
            }
            // Сцепка верёвки по держателю на теле — от лица настоящего игрока (первый и
            // второй конец запоминаются за ним, src/rope.rs).
            if living.hand_item(&*host, Hand::Main).is_some_and(|st| st.item().id(&*host) == rope::COUPLING)
                && let Some(base) = world.subs.get(&id).filter(|s| s.plot_ready).and_then(|s| s.plot)
                && rope::coupling_click(host, player, Hand::Main, &dim, base + local, sneaking)
            {
                let _ = living.swing(host, Hand::Main, false);
                return;
            }
            // Гаечный ключ: прямо от лица игрока (фейку не передать приседание, звук и
            // снятый блок).
            let wrench = living.hand_item(&*host, Hand::Main).is_some_and(|st| st.item().id(&*host) == "create:wrench");
            // Ключ по постройке на вагонетке — всё вместе в инвентарь.
            if wrench && world.subs.get(&id).is_some_and(|s| s.cart.is_some()) {
                if cart::pickup(host, st, &dim, id, player) {
                    let _ = living.swing(host, Hand::Main, false);
                }
                return;
            }
            if wrench
                && let Some(base) = world.subs.get(&id).filter(|s| s.plot_ready).and_then(|s| s.plot)
                && let Some(level) = level_of(&*host, &dim)
            {
                let at = pose.to_world(local.as_dvec3() + 0.5);
                if mech::wrench_use(host, player, level, base + local, face, sneaking, Some(at)).is_some() {
                    let _ = living.swing(host, Hand::Main, false);
                    plotsrv::apply_changes(host, st);
                    return;
                }
            }
            let hit = hit_w;
            match plotsrv::use_on(host, st, player, &dim, id, local, face, hit) {
                plotsrv::Used::Done => {
                    plotsrv::apply_changes(host, st);
                    return;
                }
                plotsrv::Used::Refused(why) => {
                    eprintln!("physblock: click on a body failed: {why}");
                    if st.settings.debug {
                        tell(host, Some(player), &format!("the plot refused: {why}"));
                    }
                }
                plotsrv::Used::NotReady => {}
            }
            if into_player {
                return;
            }
            for hand in Hand::BOTH {
                let Some(stack) = living.hand_item(&*host, hand) else { continue };
                let Some(state) = host.item_block(stack.item()).and_then(|b| host.block_state_default(b)) else { continue };
                // Участок готов — блок ставится на него (тело и участок не расходятся).
                let placed = plotsrv::place_plain(host, st, &dim, id, local + face, state);
                if let Err(why) = &placed && st.settings.debug {
                    tell(host,Some(player),&format!("placing: structure={id} cell={local:?} face={face:?}: {why}"));
                }
                if placed.is_ok() {
                    plotsrv::apply_changes(host, st);
                    if !creative(&*host, Some(player)) {
                        let left = stack.shrink(1);
                        let _ = living.set_hand_item(host, hand, left);
                    }
                    let _ = living.swing(host, hand, false);
                    return;
                }
                match st.place_on_body(host, &dim, id, local, face, state) {
                    Ok(()) => {
                        if !creative(&*host, Some(player)) {
                            let left = stack.shrink(1);
                            let _ = living.set_hand_item(host, hand, left);
                        }
                        let _ = living.swing(host, hand, false);
                    }
                    Err(m) => tell(host, Some(player), &m),
                }
                return;
            }
        }
        _ => {}
    }
}

/// Клиент: не занята ли левая кнопка предметом аддона (`clicks::no_mining`).
fn hands_mine(host: &dyn ClientHost) -> bool {
    let Some(player) = host.local_player() else { return true };
    let id = |hand| mod_api::LivingRef::new(player.entity()).hand_item(host, hand).filter(|s| s.count() > 0).map(|s| s.item().id(host).as_str().to_owned()).unwrap_or_default();
    api::clicks::mines(&id(Hand::Main), &id(Hand::Off))
}

/// Клиент: ЛКМ держат, глядя на тело, — удар каждый тик (ванильное `continueAttack` об
/// тело не знает: под прицелом у него пусто, и событие удержания не приходит).
fn client_mining(host: &mut dyn ClientHost) {
    let down = host.playing() && host.mapping("key.attack").ok().flatten().is_some_and(|m| m.down) && hands_mine(&*host);
    let held = client::attack_held(down);
    if !down {
        client::mining_stop();
        return;
    }
    let Some(hit) = update_aim_mode(host, REACH, true) else {
        client::mining_stop();
        return;
    };
    // Initial click uses Horizon's own swing. Held Survival on an editable
    // train cell requests the same animation locally; other held edits still
    // receive the server's swing.
    let player = host.local_player();
    let creative = player.and_then(|p| p.is_creative(&*host));
    client::request_train_mine_swing(hit.body, hit.cell, held, creative, player.is_some_and(|p| train_mining::may_edit(&*host, p)));
    if held == 1 && creative == Some(true) && client::train_edit_target(hit.body, hit.cell) { return; }
    client_mine_action(host, client::ACTION_MINE_HELD, &hit, creative.unwrap_or(false));
}

fn client_mine_action(host: &mut dyn ClientHost, kind: u8, hit: &client::AimHit, creative: bool) {
    if creative && client::cell_state(hit.body, hit.cell).is_some_and(|s| native_use::foreign(&s)) {
        // Мод блока может забрать удар: ломание покажет ответ сервера.
        send_action(host, kind, hit);
        return;
    }
    if creative && kind == client::ACTION_MINE { client::fresh_train_press(hit.body, hit.cell); }
    let fx = client::mining_tick(hit.body, hit.cell, creative, host.local_player().is_some_and(|p| train_mining::may_edit(host, p)));
    let ticket = creative.then(|| client::tag_train_break(hit.body, hit.cell)).flatten();
    if !send_action_tagged(host, kind, hit, ticket) && let Some(ticket) = ticket {
        client::finish_train_break(client::TrainBreakReply {
            body: hit.body as i64, x: hit.cell.x, y: hit.cell.y, z: hit.cell.z, ticket, accepted: false,
        });
    }
    if fx.is_some() && !client::train_edit_target(hit.body, hit.cell) {
        send_action(host, client::ACTION_MINE_DONE, hit);
    }
    break_sound(&*host, fx);
}

/// Звук предсказанно сломанного блока — сразу у клиента (частицы рисует миксин тика игрока).
fn break_sound(host: &dyn ClientHost, fx: Option<(std::sync::Arc<str>, DVec3)>) {
    let Some((state, at)) = fx else { return };
    let Some(snd) = host.block_state_id(&state).and_then(|s| host.block_states().sound(s)) else { return };
    let mut s = mod_api::SoundPlay::at(&snd.break_sound, mod_api::SoundSource::Blocks, at.to_array());
    s.volume = (snd.volume + 1.0) / 2.0;
    s.pitch = snd.pitch * 0.8;
    let _ = host.play_local_sound(&s, 0);
}

/// Пересчитать, смотрит ли игрок на тело (ближе ванильной цели).
fn update_aim(host: &mut dyn ClientHost) { aim_from(host, REACH, false, false); }
fn update_aim_at(host: &mut dyn ClientHost, reach: f64) -> Option<client::AimHit> {
    update_aim_mode(host, reach, false)
}
fn update_aim_mode(host: &mut dyn ClientHost, reach: f64, mining: bool) -> Option<client::AimHit> {
    aim_from(host, reach, mining, true)
}
fn aim_from(host:&mut dyn ClientHost, reach:f64, mining:bool, input:bool) -> Option<client::AimHit> {
    let aim = (|| {
        let entity = host.camera_entity()?;
        let eye = entity.eye_position(&*host)?;
        // Horizon's RenderFrame camera is from the latest PRESENTED frame.
        // After a quick change of aim it can lag a click by another cell, and
        // in rear/front third person it is not the player's interaction ray.
        // For real inputs take the same camera-entity look as Game::aim().
        let dir = if input {
            entity.view_vector(&*host)?
        } else {
            let cam=host.camera()?;
            let (y,p)=(f64::from(cam.yaw).to_radians(),f64::from(cam.pitch).to_radians());
            [-y.sin()*p.cos(),-p.sin(),y.cos()*p.cos()]
        };
        let dist = |q: [f64; 3]| ((q[0] - eye[0]).powi(2) + (q[1] - eye[1]).powi(2) + (q[2] - eye[2]).powi(2)).sqrt();
        let vanilla = match host.crosshair_target() {
            Some(CrosshairTarget::Block { hit, .. }) => Some(dist(hit.point)),
            Some(CrosshairTarget::Entity { point, .. }) => Some(dist(point)),
            _ => None,
        };
        Some((eye, dir, vanilla))
    })();
    if let Some((eye, dir, vanilla)) = aim {
        client::pick_blocked(eye, dir, reach, vanilla);
        if mining { return client::mining_aimed(eye, dir, reach, vanilla); }
        return client::aimed().filter(|h| vanilla.is_none_or(|d| h.distance < d - 1e-7));
    }
    None
}

/// Used at the genuine attack input before typed actions run. Do not send an
/// extra camera update when targeting the world, free bodies or protected cells.
pub fn local_rail_edit_aim(host: &mut dyn ClientHost) -> bool {
    update_aim_at(host, REACH).is_some_and(|hit| client::train_edit_target(hit.body, hit.cell))
}

fn send_action(host: &mut dyn ClientHost, kind: u8, hit: &client::AimHit) {
    let _ = send_action_tagged(host, kind, hit, None);
}

fn send_action_tagged(host: &mut dyn ClientHost, kind: u8, hit: &client::AimHit, train_break: Option<i64>) -> bool {
    if let Some(tok) = TO_SERVER_ACTION.get() {
        // Точка клика — в сетке тела.
        let point = hit.local;
        let msg = client::ActionMsg {
            kind,
            body: hit.body as i64,
            x: hit.cell.x,
            y: hit.cell.y,
            z: hit.cell.z,
            nx: hit.normal.x,
            ny: hit.normal.y,
            nz: hit.normal.z,
            hx: point.x,
            hy: point.y,
            hz: point.z,
            floor: controls::selection(hit.body, hit.cell).map(|(_, y)| y),
            train_break,
        };
        return tok.send(host, &msg).is_ok();
    }
    false
}

/// Клиент: клик (ЛКМ/ПКМ) при прицеле на тело уходит серверу пакетом вместо ванильного.
fn client_interaction(host: &mut dyn ClientHost, event: &mut InteractionKeyMappingTriggeredEvent) -> Flow {
    if event.key == InteractionKey::Use { native_use::clear_click(); }
    if blueprint::client_input(host,event){return Flow::Cancel;}
    if schematic_ui::gameplay(host,event){return Flow::Cancel;}
    // Луч от глаз по взгляду; ванильная цель дальше тела — значит, клик по телу.
    // (С миксином прицела ванильная цель за телом уже отброшена; без него считаем здесь.)
    update_aim_at(host, REACH);
    if simulated::staff::client_input(host, event) { return Flow::Cancel; }
    if simulated::plunger::client_input(host, event) { return Flow::Cancel; }
    if simulated::diagram::client_input(host, event) { return Flow::Cancel; }
    if client::aimed().is_none() && railway::curve_break::interaction(host, event) { return Flow::Cancel; }
    if client::aimed().is_none() && arm::client_deselect(host,event) { return Flow::Cancel; }
    if client::aimed().is_none() && ejector::client_attack(host, event) { return Flow::Cancel; }
    if event.key == InteractionKey::Use && event.hand == Hand::Main
        && let Some(CrosshairTarget::Block { pos, state, .. }) = host.crosshair_target()
        && let Some(s) = host.block_state_string(state)
    {
        redstone::client_use(host, [pos.x, pos.y, pos.z], &s);
    }
    // Подсказки и меню Create — и по миру, и по телу (их цель посчитана в тике клиента).
    if let Some(flow) = createui::interaction(host, event) {
        return flow;
    }
    if event.key == InteractionKey::Attack && simulated::plunger::spares_blocks(host) {
        return Flow::Cancel;
    }
    let Some(hit) = client::aimed() else { return Flow::Continue };
    // Блоки и предметы других модов: обычный клик игры по настоящему блоку на участке.
    if event.key == InteractionKey::Use && native_use::client_click(&*host, &hit, event.hand) {
        return Flow::Continue;
    }
    let creative = host.local_player().and_then(|p| p.is_creative(&*host)).unwrap_or(false);
    if !creative && event.key == InteractionKey::Attack && event.hand == Hand::Main {
        send_action(host, client::ACTION_PUNCH, &hit);
    }
    let kind = match event.key {
        InteractionKey::Attack => client::ACTION_MINE,
        InteractionKey::Use => client::ACTION_USE,
        _ => return Flow::Continue,
    };
    // Удержание ПКМ повторяет установку, удержание ЛКМ продолжает ломать — как в ванилле.
    let send = event.hand == Hand::Main;
    let foreign = kind == client::ACTION_MINE && client::cell_state(hit.body, hit.cell).is_some_and(|s| native_use::foreign(&s));
    if send && foreign {
        // Удар по чужому блоку сначала решает его мод (ящик выдаёт предмет): не предсказывать.
        // Удержание шлёт тик клиента.
        if event.attempt == mod_api::InteractionAttempt::Press {
            send_action(host, kind, &hit);
        }
    } else if send {
        // Как ванильный клиент: блок пропадает или появляется сразу, сервер потом
        // подтверждает (или возвращает как было).
        if kind == client::ACTION_MINE && creative {
            let k = if event.attempt == mod_api::InteractionAttempt::Press { kind } else { client::ACTION_MINE_HELD };
            client_mine_action(host, k, &hit, true);
        } else if kind == client::ACTION_USE {
            // Predict before sending, not after; the verdict addresses the edited
            // neighbour, not the supporting cell that received the click.
            let ticket = predict_use(&*host, &hit);
            if !send_action_tagged(host, kind, &hit, ticket) && let Some(ticket) = ticket {
                let q = hit.cell + hit.normal;
                client::finish_train_break(client::TrainBreakReply {
                    body: hit.body as i64, x:q.x, y:q.y, z:q.z, ticket, accepted:false,
                });
            }
        } else {
            send_action(host, kind, &hit);
        }
    }
    event.swing_hand = send;
    Flow::Cancel
}

/// Клиент: предсказать блок, который поставит ПКМ по телу (то же, что решит сервер в
/// `run_action`, насколько клиент это знает). Блоки, чей поворот зависит от взгляда или
/// точки клика, не предсказываются — иначе на миг мелькнёт не тот поворот.
fn predict_use(host: &dyn ClientHost, hit: &client::AimHit) -> Option<i64> {
    let Some(player) = host.local_player() else { return None };
    let e = player.entity();
    let living = mod_api::LivingRef::new(e);
    let Some(stack) = living.hand_item(host, Hand::Main) else { return None };
    let held = stack.item().id(host).as_str().to_owned();
    if held == "create:wrench" || held == rope::COUPLING {
        return None;
    }
    let Some(block) = host.item_block(stack.item()) else { return None };
    let Some(text) = host.block_state_default(block).and_then(|d| host.block_state_string(d)) else { return None };
    let sneaking = e.is_shift_key_down(host).unwrap_or(false);
    if let Some(target) = client::cell_state(hit.body, hit.cell) {
        if !sneaking && host.block_state_id(&target).is_some_and(|t| is_interactive(host, t)) {
            return None;
        }
        if clicks::body_takes(host, &target, &held, sneaking, hit.cell, hit.local) {
            return None;
        }
    }
    let mut text = text;
    if let Some((_, props)) = text.clone().split_once('[') {
        for kv in props.trim_end_matches(']').split(',') {
            let key = kv.split_once('=').map_or(kv, |(k, _)| k);
            match key {
                "axis" => {
                    let a = if hit.normal.x != 0 { "x" } else if hit.normal.y != 0 { "y" } else { "z" };
                    text = plotsrv::with_prop(&text, "axis", a);
                }
                "waterlogged" | "snowy" | "persistent" | "distance" | "age" | "lit" | "powered" | "stage" | "moisture" | "level" | "power" | "note"
                | "instrument" | "honey_level" | "bites" | "north" | "south" | "east" | "west" | "up" | "down" | "unstable" | "has_book" | "triggered" => {}
                _ => return None,
            }
        }
    }
    let cell = hit.cell + hit.normal;
    if client::cell_taken(hit.body, cell) {
        return None;
    }
    let (Some(pose), Some(pos)) = (client::body_pose(hit.body), e.position(host).map(v3)) else { return None };
    let d = pose.to_world(cell.as_dvec3() + 0.5) - pos;
    if d.x.abs() < 0.3 + 0.45 && d.z.abs() < 0.3 + 0.45 && d.y > -0.45 && d.y < 1.8 + 0.45 {
        return None;
    }
    client::predict_place(hit.body, cell, &text, train_mining::may_edit(host, player))
}

#[mod_api::horizon_mod]
impl Hooks for Mod {
    // Register the original Create sheets as runtime regions, not bundled images.
    fn register_texture_atlases(&self, _: &mod_api::RegistrationContext, event: &mut mod_api::RegisterTextureAtlasesEvent<'_>) {
        for id in ["physblock:create_ctm", "physblock:crafts_ctm", "physblock:deco_ctm"] {
            let id = mod_api::Identifier::parse(id).expect("literal atlas ID");
            event.atlases.push(mod_api::TextureAtlasRegistration { atlas: id.clone(), definition: id });
        }
    }

    fn register_sprite_sources(&self, _: &mod_api::RegistrationContext, event: &mut mod_api::RegisterSpriteSourcesEvent<'_>) {
        event.sources.push(addons::loconautics::sprites::SOURCE.to_owned());
        event.sources.push(addons::dndecor::SOURCE.to_owned());
    }

    fn register_face_sprite_pickers(&self, _: &mod_api::RegistrationContext, event: &mut mod_api::RegisterFaceSpritePickersEvent<'_>) {
        addons::loconautics::joined::register(event);
        addons::dndecor::register_pickers(event);
    }

    fn sprite_source_read(&self, _: &mod_api::RegistrationContext, event: &mut mod_api::SpriteSourceReadEvent<'_>) {
        addons::loconautics::sprites::answer(event);
        addons::dndecor::answer(event);
    }

    fn register(&self, r: &mut dyn Registrar, cx: &RegistrationContext) {
        package::register(r);
        packager::register(r);
        frogport::register(r);
        stocklink::register(r);
        seat::register(r);
        stockticker::register(r);
        register_payloads(r);
        viewer::register(r, cx);
        toolbelt::register(r);
        wrenchmenu::register(r);
        create::register(r);
        cfg::register(r);
        material_fluids::register(r);
        material_special_recipes::register(r);
    }

    fn data_map_types(&self, _host: &mut dyn ServerHost, event: &mut mod_api::DataMapTypesEvent<'_>) {
        burner::fuel_data_types(event);
    }

    fn register_load_conditions(&self, _ctx: &mod_api::RegistrationContext, event: &mut mod_api::RegisterLoadConditionsEvent<'_>) {
        addons::register_load_conditions(event);
    }

    fn edit_creative_mode_tab_contents(&self, host: &dyn mod_api::Host, event: &mut mod_api::EditCreativeModeTabContentsEvent<'_>) {
        addons::edit_creative_tab(host, event);
    }

    fn register_configs(&self, _host: HostSide, event: &mut mod_api::RegisterConfigsEvent<'_>) {
        cfg::register_configs(event);
    }

    fn config_loading(&self, _host: HostSide, event: &mut mod_api::ConfigLoadingEvent<'_>) {
        cfg::load(event.config);
    }

    fn config_reloading(&self, _host: HostSide, event: &mut mod_api::ConfigReloadingEvent<'_>) {
        cfg::load(event.config);
    }

    fn config_unloading(&self, _host: &mut dyn ServerHost, event: &mut mod_api::ConfigUnloadingEvent<'_>) {
        cfg::unload(event.config);
    }

    fn register_item_tint_sources(&self, _cx: &RegistrationContext, event: &mut mod_api::RegisterItemTintSourcesEvent<'_>) {
        event.sources.push(materials::legacy::TINT.into());
    }

    fn item_tint_source(&self, host: &dyn ClientHost, event: &mut mod_api::ItemTintSourceEvent<'_>) {
        materials::legacy::tint(host, event);
    }

    fn modify_baking_result(&self, _cx: &RegistrationContext, event: &mut mod_api::ModifyBakingResultEvent<'_, '_>) {
        simulated::diagram_draw::bake(event.models);
    }

    fn standalone_models(&self, _cx: &RegistrationContext, event: &mut mod_api::StandaloneModelsEvent<'_>) {
        event.models.extend(kinetics::EXTRA_MODELS.iter().map(|m| m.to_string()));
        event.models.extend(simulated::plunger::MODELS.iter().map(|m| m.to_string()));
        event.models.extend(simulated::staff::MODELS.iter().map(|m| m.to_string()));
        event.models.extend(cart::visual::MODELS.iter().map(|m| m.to_string()));
        event.models.extend(wheelwood::models().map(str::to_owned));
        // Resolve only in the private Water package; lookup alone does not
        // register these genuine resource models with Horizon's bake phase.
        event.models.extend(ponder::water::models().map(str::to_owned));
        event.models.extend(ponder::bigwater::MODELS.into_iter().map(str::to_owned));
        event.models.extend(api::kinetics::models().into_iter().map(str::to_owned));
        schematic_preview::register(event);
    }

    fn register_render_pipelines(&self, _cx: &RegistrationContext, event: &mut mod_api::RegisterRenderPipelinesEvent<'_>) {
        railway::ground_hints::register(event);
        chassisrange::register(event);
        createui::ghost::register(event);
    }

    fn client_setup(&self, host: &mut dyn ClientHost, _event: &mut mod_api::ClientSetupEvent) {
        create::resolve_models(&*host);
        ponder::library::reload(&*host);
        ponder::show::bake(&*host);
        schematic_preview::resolve(&*host);
        railway::ground_hints::resolve(&*host);
        chassisrange::resolve(&*host);
        createui::ghost::resolve(&*host);
        extendo::client_setup(&*host);
        diving::client_setup(&*host);
    }

    fn client_resources_reloaded(&self, host: &mut dyn ClientHost, _event: &mut mod_api::ClientResourcesReloadedEvent) {
        viewer::client_resources_reloaded(host, _event);
        create::resolve_models(&*host);
        ponder::library::reload(&*host);
        ponder::show::bake(&*host);
        schematic_preview::resolve(&*host);
        railway::ground_hints::resolve(&*host);
        chassisrange::resolve(&*host);
        createui::ghost::resolve(&*host);
    }

    fn interaction_key_mapping_triggered(&self, host: &mut dyn ClientHost, event: &mut InteractionKeyMappingTriggeredEvent) -> Flow {
        if event.key == mod_api::InteractionKey::Use && addons::loconautics::picker::use_button(host) { return Flow::Cancel; }
        if toolbelt::ui::pick(host,event) { return Flow::Cancel; }
        if let Some(flow) = chainconv::client_interaction(host, event) {
            return flow;
        }
        if zipline::interact(&*host, event) {
            return Flow::Cancel;
        }
        client_interaction(host, event)
    }

    fn register_block_tint_sources(&self,_:&mod_api::RegistrationContext,e:&mut mod_api::RegisterBlockTintSourcesEvent<'_>){
        e.sources.register(vec![mod_api::VanillaTint::Redstone.into()],vec!["create:controller_rail".into()]);
    }

    fn register_entity_layers(&self, _context: &mod_api::RegistrationContext, event: &mut mod_api::RegisterEntityLayersEvent<'_>) {
        diving::register_entity_layers(event);
    }

    fn render_arm(&self, host: &dyn ClientHost, event: &mut mod_api::RenderArmEvent<'_>) -> Flow {
        diving::render_arm(host, event)
    }

    fn render_hand(&self, host: &dyn ClientHost, event: &mut mod_api::RenderHandEvent<'_, '_>) -> Flow {
        // Before any Create replacement geometry, including the open off hand.
        if ponder::replaces_player_view(host) {
            return Flow::Cancel;
        }
        if potato::render_hand(host, event) == Flow::Cancel || zapper::render_hand(host, event) == Flow::Cancel {
            return Flow::Cancel;
        }
        if simulated::staff::render_hand(host, event) == Flow::Cancel || simulated::plunger::render_hand(host, event) == Flow::Cancel {
            return Flow::Cancel;
        }
        if extendo::render_hand(host, event) == Flow::Cancel {
            return Flow::Cancel;
        }
        if sandpaper::render_hand(host, event) == Flow::Cancel {
            return Flow::Cancel;
        }
        controller::render_hand(host, event)
    }

    fn living_entity_use_item_finish(&self, host: HostSide, event: &mut mod_api::LivingEntityUseItemFinishEvent<'_>) {
        sandpaper::use_finish(host, event);
    }

    fn movement_input(&self, _host: &dyn ClientHost, e: &mut mod_api::MovementInputEvent) {
        railway::train::controls::input(_host,e);
        controller::movement_input(e);
        diving::movement_input(e);
        ejector::movement_input(e);
        simulated::movement_input(e);
        steering::movement_input(e);
    }

    fn register_client_commands(&self, _host: &mut dyn ClientHost, event: &mut mod_api::RegisterClientCommandsEvent<'_>) {
        ponder::register_commands(event.commands);
        cfg::ui::register_commands(event.commands);
        commands::register_client(event.commands);
    }

    fn command(&self, host: &mut dyn ClientHost, event: &mut mod_api::CommandEvent<'_>) -> Flow {
        if cfg::ui::command(host, event.command) || commands::run_client(host, event.command) {
            return Flow::Cancel;
        }
        ponder::command(host, event.command)
    }

    fn client_tick_post(&self, host: &mut dyn ClientHost, _event: &mut ClientTickPostEvent) {
        ponder::tick(host);
        cfg::source::tick(host);
        cfg::ui::tick(host);
        look::tick();
        client::zoom_tick();
        viewpoint::tick(&*host);
        commands::client_tick(host);
        kinetics::client_tick();
        steering::client_tick(&*host);
        burner::tick_mounted(&*host);
        extendo::client_tick(&*host);
        diving::client_tick(&*host);
        client::send_run_over(host);
        native_use::clear_click();
        diving::track_suits(host);
        cardboard::tick(host);
        materials::experience::client_tick(host);
        railway::portal::client_tick(host);
        potato::client_tick(host);
        zapper::client_tick(host);
        simulated::staff::scroll_keys(&*host);
        client_mining(host);
        update_aim(host);
        createui::tick(host, client::aimed());
        create_jei::tick(host);
        wheel::client_tick(&*host);
        redstone::client_tick();
        simulated::client_tick(host);
        filterui::tick(host);
        worldshaper::preview_tick(host);
        symmetry::client_tick(host);
        toolbox::client_tick(host);
        toolbelt::ui::tick(host);
        wrenchmenu::tick(host);
        addons::loconautics::picker::tick(host);
        chassisrange::tick(&*host);
        createui::glue_tick(host);
        createui::honey_tick(host);
        createui::spring_tick(host);
        createui::lever_tick(host);
        createui::ejector_tick(host);
        steam::client_tick(&*host);
        schematic_ui::tick(host);
        blueprint::client_tick(host);
        clipboard_ui::tick(host);
        worldshaper_ui::tick(host);
        symmetry_ui::tick(host);
        sequencer_ui::tick(host);
        railway::station::ui::tick(host);
        elevator_ui::tick(host);
        suggest::tick(host);
        railway::operations::schedule::ui::tick(host);
        threshold_ui::tick(host);
        factory_ui::tick(host);
        displaylink::tick(host);
        engine::play_pools(host);
        whistle::client_tick(host);
        soundscape::client_tick(&*host);
        sticker::resolve_states(&*host);
        arm::client_tick_selection(&*host);
        railway::curve_break::tick(host);
        railway::device_hint::tick(host);
        railway::preview::update(host);
        railway::train::relocate::client_tick();
        railway::status::flush(host);
        cart::visual::tick(&*host);
        sliding_doors::client_tick(&*host);
        sticker::client_tick(&*host);
        controls::client_tick(&*host);
        railway::train::controls::client_tick(host);
        railway::train::hud::tick(host);
        railway::train::horn::tick(&*host);
        railway::train::noise::tick(&*host);
        railway::train::visual::tick(&*host);
        railway::train::visual::portal_particles(host);
        controller::tick(host);
        flapdisplay::client_tick(host);
        chainconv::client_tick(host);
        zipline::tick(host);
        frogport::client_tick(host);
        stocklink::client_tick(host);
        stockticker::client_tick(host);
        jei::tick(host);
        viewer::client_tick_post(host, _event);
        pkgentity::client_tick(host);
        fluid_fx::client_tick(host);
        kinetic_fx::client_tick(host);
        mech::client_tick(host);
        api::airflow::client_end();
        aerosound::tick(&*host);
        beltinv::client_tick(&*host);
        machines::client_tick();
        if let Some(t) = host.local_player().and_then(|p| p.entity().level(&*host)).and_then(|l| l.day_time(&*host)) {
            kinetics::set_day_time(t);
        }
        let yaw = machines::turntable_yaw(&*host);
        if yaw != 0.0 {
            client::add_yaw(yaw as f64);
        }
    }

    fn gui_layer_pre(&self, host: &dyn ClientHost, event: &mut mod_api::GuiLayerPreEvent<'_>) -> Flow {
        ponder::hud_layer(host, event.layer)
    }

    /// `RenderGuiEvent.Post`: подсказки Create — поверх HUD, но под окнами. Под F1 не зовётся.
    fn render_gui_post(&self, host: &dyn ClientHost, e: &mut mod_api::RenderGuiPostEvent<'_>) {
        // Only Create's in-world foreground HUD; Ponder has its own screen pass.
        if ponder::replaces_player_view(host) {
            return;
        }
        let draw = &mut *e.draw;
        createui::hud(host, &mut *draw, false);
        // Original ClientEvents: Blueprint entity, track requirements, then chain requirements.
        if !railway::requirements::render(host, &mut *draw, false) {
            chainconv::hud(host, &mut *draw, false);
        }
        controller::hud(host, &mut *draw, false);
        simulated::typewriter::hud(host, &mut *draw);
        railway::train::hud::render(host, &mut *draw, false);
        toolbelt::ui::hud(host, &mut *draw, false);
        addons::loconautics::picker::hud(host, &mut *draw);
        schematic_ui::hud(host, &mut *draw, false);
    }

    fn gui_render_post(&self, host: &dyn ClientHost, e: &mut mod_api::GuiRenderPostEvent<'_>) {
        if ponder::replaces_player_view(host) {
            return;
        }
        ponder_hover::finish_frame(e.focused);
        if e.focused && ponder_hover::parent_of_overlay().is_some() {
            ponder::render(host, e.batch, host.cursor());
        }
    }

    fn music(&self, h: &dyn ClientHost, e: &mut mod_api::MusicEvent<'_>) {
        blockprops::music(h, e.music);
    }

    fn render_tooltip_gather_components(&self, h: &dyn ClientHost, e: &mut mod_api::RenderTooltipGatherComponentsEvent<'_>) -> Flow {
        item_tips::gather(h, e);
        blockprops::tooltip(h, e);
        ponder_hover::tooltip(h, e);
        Flow::Continue
    }

    fn submit_custom_geometry(&self, host: &dyn ClientHost, e: &mut mod_api::SubmitCustomGeometryEvent<'_>) {
        createui::draw_world(host, &mut *e.draw, e.view.camera, e.view.game_time, e.view.partial_tick);
        cart::visual::render(host, &mut *e.draw, e.view.camera, e.view.partial_tick);
        railway::train::visual::render(host,&mut *e.draw,e.view.camera,e.view.partial_tick);

        worldshaper::draw_preview(e.draw);
        zapper::draw_world(&mut *e.draw, e.view.camera, e.view.partial_tick);
        symmetry::draw_world(host, &mut *e.draw, e.view.game_time, e.view.partial_tick);
        schematic_ui::preview(e.draw);
        simulated::draw_world(host, &mut *e.draw, e.view.partial_tick);
        hotair::draw_world(&mut *e.draw, e.view.partial_tick);
        gusts::draw_world(host, &mut *e.draw, e.view.partial_tick);
        potato::frame(host);
    }

    // Свои окна — до `screen_render_post`: там поверх них рисует JEI.
    fn screen_render_foreground(&self, host: &dyn ClientHost, e: &mut mod_api::ScreenRenderForegroundEvent<'_>) {
        if host.mod_screen() == Some(createui::MOD_ID) {
            draw_screens(host, &mut *e.draw, e.screen);
            jei::frame(host, e.draw.size(), e.screen.mouse);
        }
        viewer::screen_render_foreground(host, e);
    }

    fn screen_init_post_v2(&self, _: &dyn ClientHost, e: &mut mod_api::ScreenInitPostV2Event<'_>) {
        cfg::ui::menu_built(e);
    }

    fn screen_widgets(&self, _: &dyn ClientHost, e: &mut mod_api::ScreenWidgetsEvent<'_>) {
        cfg::ui::widgets(e);
    }

    fn screen_widget_click(&self, _: &dyn ClientHost, e: &mut mod_api::ScreenWidgetClickEvent<'_>) -> Option<bool> {
        cfg::ui::widget_click(e.id)
    }

    fn screen_render_post(&self, host: &dyn ClientHost, e: &mut mod_api::ScreenRenderPostEvent<'_>) {
        viewer::screen_render_post(host, e);
        if host.mod_screen() == Some(createui::MOD_ID) {
            if let Some((view, _)) = viewer::beside(host, e.screen) {
                viewer::beside_render(host, &mut *e.draw, &view);
            }
            return;
        }
        if ponder_hover::parent_of_overlay().is_none() {
            ponder::render(host, e.draw, e.screen.mouse);
        }
        cfg::ui::button_icon(host, e.draw, e.screen);
        toolbox::overlay(host,e);
        if toolbelt::ui::override_bg(host) { toolbelt::ui::render(host,e.draw,e.screen); return; }
        schematic_ui::overlay(host,e);
        frogport::screen_render(host, &mut *e.draw, e.screen);
    }

    fn screen_mouse_button_released_pre(&self, host: &dyn ClientHost, e: &mut mod_api::ScreenMouseButtonReleasedPreEvent<'_>) -> Flow {
        if viewer::beside(host, e.screen).is_some() && viewer::beside_release(host, e.screen.mouse, e.button) { return Flow::Cancel; }
        if jei::released() { return Flow::Continue; }
        if cfg::ui::mouse(host, e.screen.mouse, e.button, true) { return Flow::Cancel; }
        if stockticker::mouse_released(host, e.button, e.screen.mouse) {
            return Flow::Cancel;
        }
        if factory_ui::mouse(host, e.screen.mouse, e.button, true) || displaylink::mouse(host, e.screen.mouse, e.button, true) {
            return Flow::Cancel;
        }
        if railway::operations::schedule::ui::mouse(host,e.screen.mouse,e.button,true) || railway::station::ui::mouse(host,e.screen.mouse,e.button,true) || elevator_ui::mouse(host,e.screen.mouse,e.button,true) || clipboard_ui::mouse(host, e.screen.mouse, e.button, true) || worldshaper_ui::mouse(host, e.screen.mouse, e.button, true) || symmetry_ui::mouse(host, e.screen.mouse, e.button, true) || sequencer_ui::mouse(host, e.screen.mouse, e.button, true) || simulated::ui::mouse(host, e.screen.mouse, e.button, true) || threshold_ui::mouse(host, e.screen.mouse, e.button, true) || filterui::mouse_button(host, e.button, true, e.screen.mouse) {
            return Flow::Cancel;
        }
        if createui::screen_button(host, e.button, true) { Flow::Cancel } else { viewer::screen_mouse_button_released_pre(host, e) }
    }

    fn screen_mouse_button_pressed_pre(&self, host: &dyn ClientHost, e: &mut mod_api::ScreenMouseButtonPressedPreEvent<'_>) -> Flow {
        if viewer::beside(host, e.screen).is_some() && viewer::beside_click(host, e.screen.mouse, e.button, e.modifiers) { return Flow::Cancel; }
        if jei::takes_mouse(host, e.screen.mouse) { return Flow::Continue; }
        if cfg::ui::mouse(host, e.screen.mouse, e.button, false) || ponder::mouse(host, e.screen.mouse, e.button) { return Flow::Cancel; }
        if blueprint::mouse(e.screen.mouse,e.button){return Flow::Cancel;}
        if schematic_ui::click(host,e){return Flow::Cancel;}
        if wrenchmenu::mouse(host,e.button) || addons::loconautics::picker::mouse(host,e.screen,e.button) || toolbelt::ui::mouse(host,e.screen,e.button) || toolbox::mouse(host,e) { return Flow::Cancel; }
        if frogport::mouse_pressed(host, e.screen, e.button) {
            return Flow::Cancel;
        }
        if stockticker::mouse_pressed(host, e.button, e.screen.mouse) {
            return Flow::Cancel;
        }
        if factory_ui::mouse(host, e.screen.mouse, e.button, false) || displaylink::mouse(host, e.screen.mouse, e.button, false) {
            return Flow::Cancel;
        }
        if railway::operations::schedule::ui::mouse(host,e.screen.mouse,e.button,false) || railway::station::ui::mouse(host,e.screen.mouse,e.button,false) || elevator_ui::mouse(host,e.screen.mouse,e.button,false) || clipboard_ui::mouse(host, e.screen.mouse, e.button, false) || worldshaper_ui::mouse(host, e.screen.mouse, e.button, false) || symmetry_ui::mouse(host, e.screen.mouse, e.button, false) || sequencer_ui::mouse(host, e.screen.mouse, e.button, false) || simulated::ui::mouse(host, e.screen.mouse, e.button, false) || threshold_ui::mouse(host, e.screen.mouse, e.button, false) || filterui::mouse_button(host, e.button, false, e.screen.mouse) {
            return Flow::Cancel;
        }
        if createui::screen_button(host, e.button, false) { Flow::Cancel } else { viewer::screen_mouse_button_pressed_pre(host, e) }
    }

    fn player_turn(&self, host: &dyn ClientHost, event: &mut mod_api::PlayerTurnEvent) -> Flow {
        if simulated::staff::turn(host, event.xo, event.yo) || assembler::client::turn(host, event.yo) || api::hold::turn(host, event.xo, event.yo) { return Flow::Cancel; }
        viewpoint::turn(event.xo, event.yo);
        Flow::Continue
    }

    fn mouse_scrolling(&self, host: &mut dyn ClientHost, e: &mut mod_api::MouseScrollingEvent) -> Flow {
        if addons::loconautics::picker::world_scroll(host, e.scroll[1]) || simulated::staff::scroll(host, e.scroll[1]) || api::hold::scroll(host, e.scroll[1]) || railway::train::hud::scroll(host,e.scroll[1]) || honey::client::scroll(host, e.scroll[1], e.modifiers) || schematic_ui::scroll(host,e) || controls::scroll(host, e.scroll[1]) || viewpoint::scroll(e.scroll[1]) { Flow::Cancel } else { Flow::Continue }
    }

    fn screen_mouse_scrolled_pre(&self, host: &dyn ClientHost, e: &mut mod_api::ScreenMouseScrolledPreEvent<'_>) -> Flow {
        if viewer::beside(host, e.screen).is_some() && viewer::beside_scroll(e.screen.mouse, e.scroll[1], host.modifiers().shift()) { return Flow::Cancel; }
        if jei::takes_mouse(host, e.screen.mouse) { return Flow::Continue; }
        if cfg::ui::scroll(host, e.screen.mouse, e.scroll[1]) || schematic_ui::screen_scroll(e){return Flow::Cancel;}
        if wrenchmenu::scroll(host,e.scroll[1]) || addons::loconautics::picker::scroll(host,e.scroll[1]) || toolbelt::ui::scroll(host,e.screen,e.scroll[1]) || factory_ui::scroll(host, e.screen.mouse, e.scroll[1]) || displaylink::scroll(host, e.screen.mouse, e.scroll[1]) {
            return Flow::Cancel;
        }
        if railway::operations::schedule::ui::scroll(e.screen.mouse,e.scroll[1],e.modifiers) || clipboard_ui::scroll(e.scroll[1]) || worldshaper_ui::scroll(host, e.screen.mouse, e.scroll[1]) || symmetry_ui::scroll(host, e.screen.mouse, e.scroll[1]) || sequencer_ui::scroll(host, e.screen.mouse, e.scroll[1]) || simulated::ui::scroll(host, e.screen.mouse, e.scroll[1]) || threshold_ui::scroll(host, e.screen.mouse, e.scroll[1]) || filterui::scroll(host, e.scroll[1], e.screen.mouse) {
            return Flow::Cancel;
        }
        if elevator_ui::scroll(host,e.screen.mouse,e.scroll[1]) || railway::station::ui::scroll(host,e.screen.mouse,e.scroll[1]) || stockticker::scroll(host, e.scroll[1], e.screen.mouse) {
            return Flow::Cancel;
        }
        if createui::screen_scroll(host, e.scroll[1], e.screen.mouse) { Flow::Cancel } else { viewer::screen_mouse_scrolled_pre(host, e) }
    }

    fn screen_mouse_dragged_pre(&self, host: &dyn ClientHost, e: &mut mod_api::ScreenMouseDraggedPreEvent<'_>) -> Flow {
        if viewer::beside(host, e.screen).is_some() && viewer::beside_drag(e.screen.mouse) { return Flow::Cancel; }
        if jei::drags() { return Flow::Continue; }
        if cfg::ui::drag(host, e.screen.mouse, e.delta[1] as f32) { return Flow::Cancel; }
        if railway::operations::schedule::ui::drag(host,e.screen.mouse,e.button) { return Flow::Cancel; }
        filterui::mouse_dragged(host, e.screen.mouse);
        stockticker::mouse_dragged(host, e.screen.mouse);
        viewer::screen_mouse_dragged_pre(host, e)
    }

    fn screen_key_pressed_pre(&self, host: &dyn ClientHost, e: &mut mod_api::ScreenKeyPressedPreEvent<'_>) -> Flow {
        if let Some((view, typing)) = viewer::beside(host, e.screen) && viewer::beside_key(host, &view, e.key, e.modifiers, typing) { return Flow::Cancel; }
        if jei::takes_keys() { return Flow::Continue; }
        if cfg::ui::key(host, e.key, e.modifiers) || ponder::key(host, e.key) { return Flow::Cancel; }
        if toolbelt::ui::key(host,e.screen) || frogport::key_pressed(e.screen, e.key) {
            return Flow::Cancel;
        }
        if stockticker::key(host, e.key, e.modifiers) {
            return Flow::Cancel;
        }
        if factory_ui::key(host, e.key, e.modifiers) || displaylink::key(host, e.key, e.modifiers) {
            return Flow::Cancel;
        }
        if railway::operations::schedule::ui::key(host,e.key,e.modifiers) || elevator_ui::key(host,e.key,e.modifiers) || railway::station::ui::key(host,e.key,e.modifiers) || schematic_ui::key(host,e.key,e.modifiers) || clipboard_ui::key(host,e.key,e.modifiers) || worldshaper_ui::key(e.key) || symmetry_ui::key(e.key) || sequencer_ui::key(e.key) || simulated::ui::key(host, e.key, e.modifiers) || threshold_ui::key(e.key) || filterui::key(host, e.key, e.modifiers) { Flow::Cancel } else { viewer::screen_key_pressed_pre(host, e) }
    }

    fn screen_key_released_pre(&self, host:&dyn ClientHost,e:&mut mod_api::ScreenKeyReleasedPreEvent<'_>)->Flow {
        if wrenchmenu::release(host,e.key) || toolbelt::ui::release(host,e.key) { Flow::Cancel } else { Flow::Continue }
    }
    fn screen_transparent_background(&self, host:&dyn ClientHost,_e:&mut mod_api::ScreenTransparentBackgroundEvent<'_>)->Flow {
        if toolbelt::ui::override_bg(host) || wrenchmenu::active(host) || addons::loconautics::picker::active(host) { Flow::Cancel } else { Flow::Continue }
    }

    fn player_tick_post(&self, host: HostSide, event: &mut mod_api::PlayerTickPostEvent) {
        let HostSide::Server(host) = host else { return };
        arm::server_tick_selection(&*host,event.player);
        ejector::server_tick(host);
        filters::player_tick(host, event.player);
        frogport::player_tick(host, event.player);
        chainconv::player_tick(host, event.player);
        extendo::player_tick(host, event.player);
        diving::player_tick_post(host, event.player);
        toolbelt::tick(host,event.player);
        create_bells::player_tick(host,event.player);
    }

    fn player_tick_pre(&self, host: HostSide, event: &mut mod_api::PlayerTickPreEvent) {
        let HostSide::Server(host) = host else { return };
        diving::player_tick_pre(&*host, event.player);
    }

    fn living_breathe(&self, host: &mut dyn ServerHost, event: &mut mod_api::LivingBreatheEvent) {
        diving::breathe(&*host, event);
    }

    fn entity_invulnerability_check(&self, _level: mod_api::LevelSide, event: &mut mod_api::EntityInvulnerabilityCheckEvent<'_>) {
        diving::invulnerability(event);
    }

    fn get_enchantment_level(&self, event: &mut mod_api::GetEnchantmentLevelEvent<'_>) {
        diving::enchantment_level(event);
    }

    /// `DeployerFakePlayer.entitiesDontRetaliate` (`ignoreDeployerAttacks`).
    fn living_change_target(&self, host: &dyn mod_api::Host, e: &mut mod_api::LivingChangeTargetEvent<'_>) -> Flow {
        // Фальшивый игрок активатора (`deployer::FAKE`) узнаётся по виду и имени.
        let fake = |l: mod_api::LivingRef| {
            let e = l.entity();
            e.kind(host).is_some_and(|k| k.id(host) == "minecraft:player") && e.name(host).as_deref() == Some("Deployer")
        };
        if !e.original_target.is_some_and(fake) {
            return Flow::Continue;
        }
        let ignore = match cfg::IGNORE_DEPLOYER_ATTACKS.get() {
            "ALL" => true,
            "CREEPERS" => e.mob.entity().kind(host).is_some_and(|k| k.id(host) == "minecraft:creeper"),
            _ => false,
        };
        if ignore { Flow::Cancel } else { Flow::Continue }
    }

    /// `CameraDistanceModifier`: в поезде камера от третьего лица дальше.
    fn map_decorations(&self, host: &dyn ClientHost, event: &mut mod_api::MapDecorationsEvent<'_>) {
        railway::station_map::draw(host, event);
    }

    fn camera_type_cycle(&self, host: &mut dyn ClientHost, e: &mut mod_api::CameraTypeCycleEvent<'_>) {
        viewpoint::cycle(host, e.previous, e.next);
    }

    fn camera_pose(&self, host: &dyn ClientHost, e: &mut mod_api::CameraPoseEvent<'_>) {
        viewpoint::pose(host, f64::from(e.partial), &mut e.position, &mut e.yaw, &mut e.pitch);
    }

    fn camera_roll(&self, _: &dyn ClientHost, e: &mut mod_api::CameraRollEvent) {
        if let Some(roll) = viewpoint::roll(f64::from(e.partial)) {
            e.roll += roll;
        }
    }

    fn camera_distance(&self, _host: &dyn ClientHost, e: &mut mod_api::CameraDistanceEvent<'_>) {
        e.distance *= client::zoom(e.partial);
    }

    fn render_fog(&self, host: &dyn ClientHost, event: &mut mod_api::RenderFogEvent<'_>) {
        diving::fog(host, event);
        material_fluids::fog(host,event);
    }

    fn register_fluid_models(&self, _cx:&RegistrationContext,event:&mut mod_api::RegisterFluidModelsEvent<'_>) {
        material_fluids::models(event);
        levitite::models(event);
    }

    fn register_gui_layers(&self, _context: &RegistrationContext, event: &mut mod_api::RegisterGuiLayersEvent<'_>) {
        diving::register_layers(event.layers);
        event.layers.push(mod_api::GuiLayer { id: cardboard::OVERLAY.into(), placement: mod_api::GuiLayerPlacement::BelowAll });
    }

    fn gui_layer_draw(&self, host: &dyn ClientHost, event: &mut mod_api::GuiLayerDrawEvent<'_>) {
        if event.layer == cardboard::OVERLAY { cardboard::overlay(host, event.draw) }
        diving::draw_layer(host, event.layer, &mut *event.draw);
    }

    fn render_frame_pre(&self, _host: &mut dyn ClientHost, _event: &mut mod_api::RenderFramePreEvent) {
        create::wheel_frame_start();
    }

    fn entity_tick_pre(&self, host: &mut dyn ServerHost, event: &mut mod_api::EntityTickPreEvent<'_>) -> Flow {
        diving::mob_tick_pre(host, event.entity);
        cardboard::mob_tick(host, event.entity);
        if let Some(e) = host.entity(event.entity) {
            simulated::bouncy::before(host, e);
        }
        Flow::Continue
    }

    fn player_changed_dimension(&self, _host: &mut dyn ServerHost, event: &mut mod_api::PlayerChangedDimensionEvent<'_>) {
        arm::leave_player(event.player);
    }

    fn player_logged_out(&self, host: &mut dyn ServerHost, event: &mut mod_api::PlayerLoggedOutEvent<'_>) {
        schematics::drop_upload(event.player);
        filters::player_logged_out(host, event.player);
        chainconv::player_logged_out(event.player);
        toolbelt::logout(event.player);
        arm::leave_player(event.player);
    }

    fn block_highlight(&self, _host: &dyn ClientHost, _event: &mut mod_api::BlockHighlightEvent) -> Flow {
        if chainconv::hide_highlight() { Flow::Cancel } else { Flow::Continue }
    }

    fn register_particle_providers(&self, _cx: &RegistrationContext, e: &mut mod_api::RegisterParticleProvidersEvent<'_>) {
        stocklink::register_particles(e);
        potato::register_particles(e);
        api::airflow::register_particles(e);
        aerosound::register_particles(e);
        create_bells::register_particles(e);
        ponder::register_provider(e);
        kinetic_fx::register_provider(e);
        simulated::register_particles(e);
        railway::portal::register_particles(e);
        addons::farmers::pot::register_particles(e);
    }

    fn component_types(&self, _cx: &RegistrationContext, e: &mut mod_api::ComponentTypesEvent<'_>) {
        package::component_types(e.types);
        addons::farmers::pot::component_types(e.types);
        e.types.push(clipboard::CONTENT.into());
        e.types.extend([toolbox::INV.into(), toolbox::UUID.into()]);
        e.types.extend(schematics::TYPES.map(str::to_owned));
        e.types.extend(worldshaper::COMPONENTS.map(str::to_string));
        e.types.extend(symmetry::COMPONENTS.map(str::to_string));
        e.types.push(potato::SHAPER_SWAP.into());
        e.types.extend([backtank::AIR.into(), backtank::LEGACY_AIR.into()]);
        e.types.push(materials::SEQUENCED_ASSEMBLY.into());
        e.types.push(material_potions::BOTTLE.into());
        e.types.push(rope::FIRST.into());
        e.types.push(railway::FROM.into());
        e.types.push(railway::EXTENDED.into());
        e.types.push(railway::station::SELECT.into());
        e.types.push(railway::operations::schedule::COMPONENT.into());
        e.types.push(railway::station::DIRECTION.into());
        e.types.push(railway::curve_point::COMPONENT.into());
        e.types.push(materials::legacy::LIGHT.into());
    }

    fn build_creative_mode_tab_contents(&self, host: &mut dyn ClientHost, e: &mut mod_api::BuildCreativeModeTabContentsEvent<'_>) {
        materials::add_creative_items(host, e);
    }

    fn get_arm_pose(&self, _host: &dyn ClientHost, e: &mut mod_api::GetArmPoseEvent<'_>) -> Option<mod_api::ArmPose> {
        if let Some(p) = potato::arm_pose(_host, e).or_else(|| zapper::arm_pose(_host, e)) {
            return Some(p);
        }
        if let Some(p) = simulated::plunger::arm_pose(_host, e) {
            return Some(p);
        }
        chainconv::arm_pose(e)
    }

    fn arm_pose_transform(&self, host: &dyn ClientHost, e: &mut mod_api::ArmPoseTransformEvent<'_>) {
        chainconv::arm_pose_transform(host, e);
    }

    fn input_key(&self, host: &mut dyn ClientHost, e: &mut mod_api::InputKeyEvent<'_>) {
        simulated::typewriter::key(host, e);
    }

    fn key_mapping_pre(&self, host: &mut dyn ClientHost, e: &mut mod_api::KeyMappingPreEvent<'_>) -> Flow {
        if simulated::typewriter::swallows(&*host, e) { Flow::Cancel } else { Flow::Continue }
    }

    fn screen_opening(&self, _host: &dyn ClientHost, e: &mut mod_api::ScreenOpeningEvent<'_>) -> Option<mod_api::ScreenOpening> {
        simulated::typewriter::keeps_playing(e).then_some(mod_api::ScreenOpening::Cancel)
    }

    fn living_model_posed(&self, _context: &dyn mod_api::LoopContext, e: &mut mod_api::LivingModelPosedEvent<'_>) {
        simulated::pose(e);
    }

    fn screen_char_typed_pre(&self, _host: &dyn ClientHost, e: &mut mod_api::ScreenCharTypedPreEvent<'_>) -> Flow {
        if viewer::beside(_host, e.screen).is_some() && viewer::beside_char(e.c) { return Flow::Cancel; }
        if jei::takes_keys() { return Flow::Continue; }
        if cfg::ui::char_typed(_host, e.c) || schematic_ui::char_typed(e.c) || clipboard_ui::char_typed(_host,e.c) || filterui::char_typed(_host, e.c) { return Flow::Cancel; }
        if railway::operations::schedule::ui::typed(_host,e.c) || elevator_ui::typed(_host,e.c) || simulated::ui::typed(_host, e.c) || railway::station::ui::typed(e.c) || factory_ui::char_typed(_host, e.c) || displaylink::char_typed(_host, e.c) {
            return Flow::Cancel;
        }
        if stockticker::char_typed(_host, e.c) {
            return Flow::Cancel;
        }
        if frogport::char_typed(e.screen, e.c) { Flow::Cancel } else { viewer::screen_char_typed_pre(_host, e) }
    }

    fn screen_exclusion_areas(&self, host: &dyn ClientHost, e: &mut mod_api::ScreenExclusionAreasEvent<'_>) {
        e.areas.extend(schematic_ui::extra_areas(e.screen));
        e.areas.extend(toolbox::extra_areas(e.screen));
        e.areas.extend(frogport::extra_areas(e.screen));
        viewer::screen_exclusion_areas(host, e);
    }

    fn item_tooltip(&self, host: &dyn ClientHost, e: &mut mod_api::ItemTooltipEvent<'_>) {
        viewer::item_tooltip(host, e);
    }

    fn client_player_logging_out(&self, host: &mut dyn ClientHost, e: &mut mod_api::ClientPlayerLoggingOutEvent) {
        viewer::client_player_logging_out(host, e);
    }

    fn screen_closing(&self, host: &dyn ClientHost, _e: &mut mod_api::ScreenClosingEvent<'_>) {
        viewer::screen_closing(host, _e);
        cfg::ui::closing();
        ponder_hover::dismiss();
        toolbelt::ui::closing(host);
        wrenchmenu::closing();
        addons::loconautics::picker::closing();
        frogport::screen_closing(host);
        filterui::screen_closing(host);
        schematic_ui::closed();
        blueprint::closed();
        clipboard_ui::closing();
        worldshaper_ui::closing();
        symmetry_ui::closing();
        railway::station::ui::closing();
        elevator_ui::closing();
        railway::operations::schedule::ui::closing();
        sequencer_ui::closing();
        simulated::ui::closing();
        threshold_ui::closing();
        factory_ui::closing(host);
        displaylink::closing(host);
        createui::screen_closing(host);
    }

    fn player_container_open(&self, host: &mut dyn ServerHost, e: &mut mod_api::PlayerContainerOpenEvent<'_>) {
        if let Some(p) = e.pos {
            frogport::opened(host, e.dimension, IVec3::from_array(p), true);
        }
        if let Some(p) = e.pos.filter(|p| plot::in_area(p[0], p[2])) {
            plotsrv::opener(host, e.dimension, IVec3::from_array(p), true);
        }
    }

    fn player_container_close(&self, host: &mut dyn ServerHost, e: &mut mod_api::PlayerContainerCloseEvent<'_>) {
        if e.menu==schematics::TABLE{schematics::drop_upload(e.player);}
        if let Some(p) = e.pos {
            frogport::opened(host, e.dimension, IVec3::from_array(p), false);
        }
        if let Some(p) = e.pos.filter(|p| plot::in_area(p[0], p[2])) {
            plotsrv::opener(host, e.dimension, IVec3::from_array(p), false);
        }
    }

    fn validate_tickets(&self,host:&mut dyn ServerHost,e:&mut mod_api::ValidateTicketsEvent<'_>){
        railway::train::journal::validate_tickets(host,e);
        railway::train::validate_loading(e);
    }

    fn server_tick(&self,host:&mut dyn ServerHost,e:&mut mod_api::ServerTickEvent<'_>){
       if matches!(e.phase,mod_api::ServerTickPhase::ServerTickStart{..}) { cfg::server_tick(host); addons::crafts::server_tick(host); addons::farmers::server_tick(host); stocklink::advance(); factory::advance(); }
       railway::train::journal::server_tick(host,e.phase,e.context.tick.get());
    }

    fn level_save(&self,host:&mut dyn ServerHost,e:&mut mod_api::LevelSaveEvent<'_>){
       railway::train::journal::level_save(host,e.dimension);
       addons::loconautics::train::save();
       railway::train::transfer::level_saved(e.dimension);
    }

    fn world_saved(&self,host:&mut dyn ServerHost,e:&mut mod_api::WorldSavedEvent){
       railway::train::journal::world_saved(host,e.wait);
       railway::train::transfer::world_saved(e.wait);
    }

    fn chunk_load(&self, _host:&mut dyn ServerHost, event:&mut mod_api::ChunkLoadEvent<'_>) {
        railway::network::chunk_loaded(event.dimension,event.chunk);
    }

    fn chunk_unload(&self, _h:&mut dyn ServerHost,e:&mut mod_api::ChunkUnloadEvent<'_>) {
        toolbelt::unload(e.dimension,Some(e.chunk));
    }
    fn level_unload(&self, _host:&mut dyn ServerHost, event:&mut mod_api::LevelUnloadEvent<'_>) {
        cart::coupling::unload(event.dimension);
        railway::network::unload(event.dimension);
        if event.dimension=="minecraft:overworld" { railway::portal::clear(); }
        material_fluids::unload(Some(event.dimension));
        toolbelt::unload(event.dimension,None);
        mysterious_clock::unload(event.dimension);
        advancements::unload(event.dimension);

        railway::train::unload(event.dimension);
        if let Some(w)=state().worlds.get_mut(event.dimension){
            let ids:Vec<_>=w.subs.iter().filter_map(|(&id,s)|s.train.map(|_|id)).collect();
            for id in ids {w.subs.remove(&id);w.scene.remove_body(id);}
        }
        railway::operations::unload(event.dimension);

        pipes::clear_regular(event.dimension);
        create_bells::unload(&*_host,event.dimension);
    }

    fn client_level_unload(&self, _host: &mut dyn ClientHost, _event: &mut ClientLevelUnloadEvent<'_>) {
        ponder_hover::dismiss();
        toolbelt::ui::clear();
        wrenchmenu::clear();
        addons::loconautics::picker::clear();
        chassisrange::clear();
        super_glue::select::clear();
        honey::client::clear();
        spring::client::clear(); docking::client::clear(); merging_glue::client::clear(); steering::client_clear(); borehead::client_clear();
        assembler::client::clear();
        api::hold::clear();
        railway::curve_break::clear();
        client::clear();
        kinetics::client_clear();
        createui::clear();
        ejector::client_clear();
        fluids::client_clear();
        railway::station::ui::clear();
        elevator_ui::clear();
        railway::train::controls::clear();
        railway::train::hud::clear();
        railway::train::relocate::clear();
        railway::operations::schedule::ui::clear();
        suggest::clear();

        railway::train::horn::clear(&*_host);
        railway::train::noise::clear();
        railway::train::visual::clear();
        railway::preview::clear();
        railway::device_hint::clear();
        railway::requirements::clear();
        railway::status::clear();
        create_outlines::clear_arm();
        arm::clear_client_selection();
        cart::visual::clear();
        sliding_doors::clear();
        controls::client_clear();
        rope::client_clear();
        zipline::clear();
        wheel::client_clear();
        redstone::client_clear();
        simulated::client_clear();
        filterui::clear();
        clipboard_ui::clear();
        worldshaper_ui::clear();
        symmetry_ui::clear();
        sequencer_ui::clear();
        threshold_ui::clear();
        factory_ui::clear();
        controller::clear_client();
        displaylink::clear_client();
        lectern::clear_client();
        burner::clear_client();
        balloon::clear_client();
        bigprops::clear_client(); bigcannon::clear_client();
        aerosound::clear_client(_host);
        whistle::clear_client(_host);
        soundscape::clear(_host);
        flapdisplay::clear_client();
        chainconv::client_clear();
        chainpkg::client_clear();
        frogport::client_clear();
        stocklink::client_clear();
        stockticker::client_clear();
        pkgentity::client_clear();
        potato::client_clear();
        zapper::clear();
        backtank::clear_client();
        diving::clear_client();
        cardboard::clear();
        transport::client_clear();
        tunnel::client_clear();
        mech::client_clear();
        beltinv::client_clear();
        machines::client_clear();
    }

    fn client_disconnecting(&self, _host: &dyn ClientHost, _event: &mut ClientDisconnectingEvent) {
        arm::clear_client_selection();
        jei::clear();
        railway::device_hint::clear();
        railway::requirements::clear();
        railway::status::clear();
        create_jei::clear(_host);
        materials::assembly::invalidate(true);
        cfg::left_server();
        toolbelt::ui::clear();
        wrenchmenu::clear();
        addons::loconautics::picker::clear();
        chassisrange::clear();
        super_glue::select::clear();
        honey::client::clear();
        spring::client::clear(); docking::client::clear(); merging_glue::client::clear(); steering::client_clear(); borehead::client_clear();
        assembler::client::clear();
        api::hold::clear();
        railway::curve_break::clear();
        client::clear();
        kinetics::client_clear();
        createui::clear();
        ejector::client_clear();
        fluids::client_clear();
        rope::client_clear();
        zipline::clear();
        wheel::client_clear();
        redstone::client_clear();
        simulated::client_clear();
        filterui::clear();
        clipboard_ui::clear();
        worldshaper_ui::clear();
        symmetry_ui::clear();
        sequencer_ui::clear();
        threshold_ui::clear();
        factory_ui::clear();
        controller::clear_client();
        displaylink::clear_client();
        lectern::clear_client();
        burner::clear_client();
        balloon::clear_client();
        bigprops::clear_client(); bigcannon::clear_client();
        aerosound::clear_client(_host);
        whistle::clear_client(_host);
        soundscape::clear(_host);
        flapdisplay::clear_client();
        chainconv::client_clear();
        chainpkg::client_clear();
        frogport::client_clear();
        stocklink::client_clear();
        stockticker::client_clear();
        pkgentity::client_clear();
        potato::client_clear();
        zapper::clear();
        backtank::clear_client();
        diving::clear_client();
        cardboard::clear();
        transport::client_clear();
        tunnel::client_clear();
        mech::client_clear();
        beltinv::client_clear();
        machines::client_clear();
    }

    fn entity_mount(&self,host:&mut dyn ServerHost,e:&mut mod_api::EntityMountEvent<'_>)->Flow {
        if cart::prevent_mount(host,e){Flow::Cancel}else{Flow::Continue}
    }

    fn vehicle_destroy(&self, _host: &mut dyn ServerHost, e: &mut mod_api::VehicleDestroyEvent<'_>) {
        cart::on_vehicle_destroy(_host, e.kind, e.pos);
    }

    fn tags_updated(&self, host: HostSide, event: &mut mod_api::TagsUpdatedEvent) {
        materials::assembly::invalidate(matches!(host, HostSide::Client(_)));
        if matches!(host, HostSide::Client(_)) { create_jei::invalidate_tags(); stockticker::invalidate_tags(); }
        if let HostSide::Server(_) = host { processing::invalidate_recipes(); }
        if event.cause.should_update_static_data() {
            match host {
                HostSide::Server(h) => material_special_recipes::rebind_dyes(h),
                HostSide::Client(h) => material_special_recipes::rebind_dyes(h),
            }
        }
    }

    fn datapack_sync(&self, _host: &mut dyn ServerHost, event: &mut mod_api::DatapackSyncEvent<'_>) {
        simulated::endsea::load(_host);
        weights::load(_host);
        materials::assembly::invalidate(false);
        event.recipe_types.push(materials::SEQUENCED_ASSEMBLY.into());
        // Both sides match the authoritative right-click recipe for casings,
        // including when no separate JEI viewer is installed.
        event.recipe_types.push(manual_application::KIND.into());
        // Bottle emptying in a Basin is an ordinary hand interaction, not
        // limited to the item drain's or an optional recipe viewer's side.
        event.recipe_types.push("create:emptying".into());
        event.recipe_types.extend(materials::STANDARD_RECIPE_TYPES.iter().map(|kind| (*kind).into()));
        create_jei::sync_types(event.recipe_types);
    }

    fn recipes_received(&self, _host: &mut dyn ClientHost, _event: &mut mod_api::RecipesReceivedEvent) {
        materials::assembly::invalidate(true);
        viewer::recipes_received(_host, _event);
        create_jei::received(_event.recipe_types);
    }

    fn player_logged_in(&self, host: &mut dyn ServerHost, event: &mut PlayerLoggedInEvent<'_>) {
        let p = host.player(event.player);
        if let Some(p) = p { cfg::sync(host, p); }
        simulated::presets::joined(event.player);
    }

    fn block_changed(&self, _level: &dyn mod_api::LevelHost, event: &mut mod_api::BlockChangedEvent) {
        girders::changed(_level, event);
        scaffold::changed(_level, event);
        chute::changed(_level, event);
        mysterious_clock::replaced(_level,event);
        create_bells::changed(_level,event);
        // Ручка вентиля снята (не перекрашена) — забыть её данные.
        if let Some(n) = _level.state_string(event.new)
            && !valve::is_handle(kinetics::block_of(&n))
            && _level.state_string(event.old).is_some_and(|o| valve::is_handle(kinetics::block_of(&o)))
        {
            valve::forget(event.dimension.key().id(), IVec3::new(event.pos.x, event.pos.y, event.pos.z));
        }
        if let (Some(o), Some(n)) = (_level.state_string(event.old), _level.state_string(event.new)) {
            if o!=n && (railway::operations::is_device(kinetics::block_of(&o)) || railway::operations::is_device(kinetics::block_of(&n))) {
                railway::operations::changed(event.dimension.key().id(), IVec3::new(event.pos.x,event.pos.y,event.pos.z));
            }
            if [railway::ID,railway::station::ID].contains(&kinetics::block_of(&o)) || [railway::ID,railway::station::ID].contains(&kinetics::block_of(&n)) {
                railway::network::dirty(event.dimension.key().id(), [event.pos.x,event.pos.y,event.pos.z]);
                if o!=n && kinetics::block_of(&n)==railway::ID {
                    railway::portal::placed(event.dimension.key().id(), IVec3::new(event.pos.x,event.pos.y,event.pos.z), &n);
                }
            }
            if kinetics::block_of(&o) != kinetics::block_of(&n) {
                bearing::placed(event.dimension.key().id(), IVec3::new(event.pos.x, event.pos.y, event.pos.z));
            }
            if kinetics::block_of(&o) == sticker::ID && kinetics::block_of(&n) != sticker::ID {
                sticker::forget(event.dimension.key().id(), IVec3::new(event.pos.x, event.pos.y, event.pos.z));
            }
            if kinetics::block_of(&o) == crafter::ID && kinetics::block_of(&n) != crafter::ID {
                crafter::removed(event.dimension.key().id(), IVec3::new(event.pos.x, event.pos.y, event.pos.z), &o);
            }
            if toolbox::color(kinetics::block_of(&o)).is_some() && toolbox::color(kinetics::block_of(&n)).is_none() {
                toolbelt::removed(event.dimension.key().id(),[event.pos.x,event.pos.y,event.pos.z]);
            }
            levitite::changed(event.dimension.key().id(), IVec3::new(event.pos.x, event.pos.y, event.pos.z), &o, &n);
            balloon::changed(event.dimension.key().id(), IVec3::new(event.pos.x, event.pos.y, event.pos.z), &o, &n);
            material_fluids::changed(event.dimension.key().id(),IVec3::new(event.pos.x,event.pos.y,event.pos.z),&o,&n);
            fluids::block_replaced(event.dimension.key().id(), IVec3::new(event.pos.x, event.pos.y, event.pos.z), &o, &n);
        }
        if plot::in_area(event.pos.x, event.pos.z) {
            plot::push_change(IVec3::new(event.pos.x, event.pos.y, event.pos.z));
            return;
        }
        steam::changed(event.dimension.key().id(), IVec3::new(event.pos.x, event.pos.y, event.pos.z));
        // Секция мира с изменившимся блоком: тела перечитают её коллизию.
        let key = IVec3::new(event.pos.x, event.pos.y, event.pos.z).div_euclid(IVec3::splat(16));
        let mut d = DIRTY_SECTIONS.lock().unwrap_or_else(|e| e.into_inner());
        if d.len() < 65536 {
            d.insert((event.dimension.key().id().to_owned(), key));
        }
    }

    fn piston_pre(&self, _level: &dyn mod_api::LevelHost, e: &mut mod_api::PistonPreEvent<'_>) -> Flow {
        let dim=e.dimension.key().id();
        let d=IVec3::from_array(e.direction);
        let p=IVec3::new(e.piston.x,e.piston.y,e.piston.z);
        if [p,p+d].into_iter().chain(e.push.iter().flat_map(|p|{let p=IVec3::new(p.x,p.y,p.z);[p,p+d]})).chain(e.destroy.iter().map(|p|IVec3::new(p.x,p.y,p.z))).any(|p|railway::train::journal::guarded(dim,p)){return Flow::Cancel}

        // Поршень на участке тела: запомнить, что он двигает, — для анимации на теле.
        if plot::in_area(e.piston.x, e.piston.z) {
            let v = |p: &mod_api::BlockPos| IVec3::new(p.x, p.y, p.z);
            plot::push_piston(plot::PistonMove {
                piston: v(&e.piston),
                direction: IVec3::from_array(e.direction),
                extending: e.extending,
                push: e.push.iter().map(v).collect(),
            });
        }
        Flow::Continue
    }

    fn bonemeal(&self, _host: HostSide, e: &mut mod_api::BonemealEvent<'_>) -> Flow {
        tree_fertilizer::fallback(e)
    }

    fn player_item_smithed(&self, host: &mut dyn ServerHost, e: &mut mod_api::PlayerItemSmithedEvent<'_>) {
        cardboard::smithed(host, e);
    }

    fn anvil_update(&self, host: HostSide, e: &mut mod_api::AnvilUpdateEvent<'_>) -> Flow {
        cardboard_sword::anvil(host, e)
    }

    fn left_click_block(&self, host: &mut dyn ServerHost, e: &mut mod_api::LeftClickBlockEvent) -> Flow {
        cardboard_sword::left_click(host, e);
        if worldshaper::select(host) || toolbox::attack(host,e) || clipboard::attack(host,e) || placard::attack(host, e).is_some() { Flow::Cancel } else { Flow::Continue }
    }

    fn use_item_on_block(&self, mut host: HostSide<'_>, e: &mut mod_api::UseItemOnBlockEvent<'_>) -> Flow {
        if matches!(host,HostSide::Server(_)) && railway::train::journal::guarded(e.click.dimension.key().id(),IVec3::from_array(e.click.pos)) {
            *e.cancellation_result=mod_api::InteractionResult::Fail;return Flow::Cancel;
        }
        if e.phase == mod_api::UsePhase::ItemBeforeBlock
            && let HostSide::Server(ref mut h) = host
            && railway::train::relocate::queue(&mut **h,e.click)
        {
            *e.cancellation_result=mod_api::InteractionResult::Success;
            return Flow::Cancel;
        }
        // Складской люк (`ItemHatchHandler`): клик идёт люку и с Shift и предметом в руке.
        if e.phase == mod_api::UsePhase::ItemBeforeBlock
            && let Some(result)=railway::operations::curve_use_before_block(host.reborrow(),e.click)
        {
            *e.cancellation_result=result;
            return Flow::Cancel;
        }
        if e.phase == mod_api::UsePhase::ItemBeforeBlock && e.click.hand == mod_api::Hand::Main {
            match host {
                HostSide::Server(ref mut h) => {
                    if let Some(r) = hatch::click(&mut **h, e.click) {
                        *e.cancellation_result = r;
                        return Flow::Cancel;
                    }
                }
                HostSide::Client(ref h) => {
                    if clicks::hatch_takes(&**h, e.click) {
                        *e.cancellation_result = mod_api::InteractionResult::Success;
                        return Flow::Cancel;
                    }
                }
            }
        }
        // Вагонетка на сборщик вагонеток — на обеих сторонах, до блока и предмета.
        if e.phase == mod_api::UsePhase::Block {
            let host = match host {
                HostSide::Client(h) => {
                    if let Some(r) = cart::click_with_item(HostSide::Client(&mut *h), e.click) {
                        *e.cancellation_result = r;
                        return Flow::Cancel;
                    }
                    HostSide::Client(h)
                }
                HostSide::Server(h) => {
                    if let Some(r) = cart::click_with_item(HostSide::Server(&mut *h), e.click) {
                        *e.cancellation_result = r;
                        return Flow::Cancel;
                    }
                    HostSide::Server(h)
                }
            };
            let HostSide::Client(h) = host else { return Flow::Continue };
            if clicks::client_takes_click(&mut *h, e.click) {
                *e.cancellation_result = mod_api::InteractionResult::Success;
                return Flow::Cancel;
            }
            return Flow::Continue;
        }
        // Клиент не должен «ставить» блок из руки на депо, пока сервер кладёт его на депо.
        let HostSide::Client(h) = host else { return Flow::Continue };
        if e.phase == mod_api::UsePhase::Block && clicks::client_takes_click(&mut *h, e.click) {
            *e.cancellation_result = mod_api::InteractionResult::Success;
            return Flow::Cancel;
        }
        Flow::Continue
    }

    fn play_level_sound_at_position(&self, host: HostSide<'_>, e: &mut mod_api::PlayLevelSoundAtPositionEvent) -> Flow {
        // Звук на участке тела (сундук, дверь, поршень, установка блока) слышен только там,
        // где никого нет: он звучит у тела в мире, в следующем тике.
        if !matches!(host, HostSide::Server(_)) {
            return Flow::Continue;
        }
        let p = e.position;
        if !plot::in_area(p[0].floor() as i32, p[2].floor() as i32) {
            return Flow::Continue;
        }
        if let Some((dim, at)) = plot::plot_to_world(p) {
            plot::push_echo(plot::Echo { dim, at, sound: e.sound.to_string(), source: *e.source, volume: e.volume, pitch: e.pitch });
        }
        Flow::Cancel
    }

    fn level_tick_post(&self, host: HostSide, event: &mut mod_api::LevelTickPostEvent) {
        let HostSide::Server(host) = host else { return };
        // Редстоун Create: обновления перед диодами, опора, тики после установки.
        burner::settle(host);
        railway::network::tick(host, event.level);
        railway::portal::tick(host,event.level);
        railway::station_map::tick(host, event.level);
        railway::operations::tick(host,event.level);
        redstone::level_tick_post(host, event.level);
        let now=event.level.game_time(host).unwrap_or(0).max(0) as u64;
        railway::device_hint::refresh(host,event.level,now);
        railway::requirements::refresh(host,event.level,now);
        schematics::tick(host,event.level,now);
        toolbelt::menu_deposits(host,event.level);
        wrenchmenu::run(host,event.level);
        addons::loconautics::picker::run(host,event.level);
        blueprint::tick(host,event.level);
        potato::server_tick(host, event.level);
        symmetry::tick(host, event.level);
        decor::check_support(host, event.level);
        brackets::flush_pipes(host,event.level);
        pipes::settle_regular(host,event.level);
        girders::settle(host, event.level);
        rose_lamp::flush(host,event.level);
        mysterious_clock::flush(host,event.level);
        advancements::flush(host, event.level);
        create_bells::settle(host,event.level);
    }

    fn entity_place(&self, host: &mut dyn ServerHost, event: &mut mod_api::EntityPlaceEvent) -> Flow {
        let flow = redstone::entity_place(host, event);
        if flow == Flow::Continue {
            extendo::placed(host, event);
            symmetry::placed(host, event);
            kinetic_fx::placed(host.dimension(), IVec3::new(event.pos.x, event.pos.y, event.pos.z));
        }
        flow
    }

    fn menu_slot_take(&self, host: &mut dyn ServerHost, e: &mut mod_api::MenuSlotTakeEvent<'_>) {
        addons::farmers::pot::slot_taken(host, e);
    }

    fn block_drops(&self, l:&dyn mod_api::LevelHost, e:&mut mod_api::BlockDropsEvent<'_>)->Flow{
        railway::drops(l,e); Flow::Continue
    }

    fn player_break_speed(&self, host: HostSide, event: &mut mod_api::PlayerBreakSpeedEvent) -> Flow {
        copycats::break_speed(host, event);
        Flow::Continue
    }

    fn break_block(&self, host: &mut dyn ServerHost, event: &mut mod_api::BreakBlockEvent<'_>) -> Flow {
        if railway::train::journal::guarded(host.dimension(),IVec3::from_array(event.pos)){return Flow::Cancel}
        remember_broken(&*host, event.pos);
        extendo::block_broken(host);
        symmetry::broken(host, event);
        addons::falling_trees::block_broken(host, event);
        Flow::Continue
    }

    fn living_destroy_block(&self, host: &mut dyn ServerHost, event: &mut mod_api::LivingDestroyBlockEvent<'_>) -> Flow {
        addons::falling_trees::mob_broke(host, event);
        Flow::Continue
    }

    fn neighbor_notify(&self, _host: &dyn mod_api::LevelHost, event: &mut mod_api::NeighborNotifyEvent) -> Flow {
        addons::falling_trees::updated(event.dimension, event.pos);
        Flow::Continue
    }

    fn living_knockback(&self, _level: &mut dyn mod_api::LevelRandomHost, event: &mut mod_api::LivingKnockbackEvent<'_>) -> Flow {
        extendo::knockback(event);
        Flow::Continue
    }

    fn register_special_model_renderer(&self, _cx: &RegistrationContext, event: &mut mod_api::RegisterSpecialModelRendererEvent<'_>) {
        extendo::register_renderer(event);
        symmetry::register_renderer(event);
        potato::register_renderer(event);
        simulated::plunger::register_renderer(event);
        simulated::staff::register_renderer(event);
    }

    fn level_tick_pre(&self, host: HostSide, event: &mut LevelTickPreEvent) {
        let HostSide::Server(host) = host else { return };
        if level_of(&*host, "minecraft:overworld") == Some(event.level) {
        }
        if level_of(&*host, "minecraft:overworld") == Some(event.level) {
            simulated::presets::tick(host, event.level);
        }
        railway::network::tick(host,event.level);
        sticker::resolve_states(&*host);
        // Звуки участков — у тел.
        for echo in plot::take_echoes(host.dimension()) {
            if let Some(level) = level_of(&*host, &echo.dim) {
                crate::sounds::play(host, level, &echo.sound, arr(echo.at), echo.source, echo.volume, echo.pitch);
            }
        }
        let mut st = state();
        // Ванильные измерения заводим сразу: в них могут лежать тела, сохранённые с миром.
        for dim in ["minecraft:overworld", "minecraft:the_nether", "minecraft:the_end"] {
            if !st.worlds.contains_key(dim) && level_of(&*host, dim) == Some(event.level) {
                st.world(dim);
            }
        }
        // Клики игроков этого уровня по телам.
        let actions: Vec<(PlayerRef, client::ActionMsg)> = {
            let mut q = ACTIONS.lock().unwrap_or_else(|e| e.into_inner());
            let (mine, rest): (Vec<_>, Vec<_>) = q.drain(..).partition(|(p, _)| p.level(&*host) == Some(event.level));
            *q = rest.into_iter().filter(|(p, _)| p.level(&*host).is_some()).collect();
            mine
        };
        weights::ready(host);
        PROF.lock().unwrap_or_else(|e| e.into_inner()).clear();
        let t0 = std::time::Instant::now();
        for (p, msg) in &actions {
            run_action(host, &mut st, *p, msg);
        }
        // Удары, которые мод блока не забрал: дальше обычное ломание.
        for (uuid, msg) in event.level.dimension().id(&*host).map(|d| native_use::passed_punches(&d)).unwrap_or_default() {
            if let Some(p) = host.player(uuid) {
                native_use::rerun(true);
                run_action(host, &mut st, p, &msg);
                native_use::rerun(false);
            }
        }
        prof("clicks", t0);
        let t = std::time::Instant::now();
        // Действия из интерфейса Create (установка, мотор, клей, ручка сборщика).
        create::run_ui(host, &mut st, event.level);
        frogport::server_tick(host, event.level);
        stocklink::server_tick(host);
        factory::server_tick(host);
        if let Some(d) = event.level.dimension().id(&*host) {
            controller::server_tick(&d);
        }
        seat::server_tick(host, event.level);
        stockticker::server_tick(host, event.level);
        // Физические сборщики: собрать или разобрать.
        assembler::run(host, &mut st);
        addons::loconautics::train::run(host, &mut st, event.level);
        addons::falling_trees::tick(host, &mut st, event.level);
        prof("create ui/assembly", t);
        let t = std::time::Instant::now();
        // Блоки участков, изменившиеся с прошлого тика (редстоун, поршни, печи), — на тела.
        plotsrv::apply_changes(host, &mut st);
        plotsrv::send_lids(host, &st);
        prof("plot edits", t);
        let dims: Vec<String> = st.worlds.keys().cloned().collect();
        for dim in dims {
            if level_of(&*host, &dim) == Some(event.level) {
                let t = std::time::Instant::now();
                create::server_tick(host, &mut st, &dim, event.level);
                prof("create (kinetics, machines)", t);
                let t = std::time::Instant::now();
                tick_world(host, &dim, event.level, &mut st);
                pfi::after_movement(&*host,st.world(&dim),&dim,event.level);
                prof("all bodies", t);
                plotsrv::mining_tick(host, &mut st, &dim);
                let t = std::time::Instant::now();
                let enabled = st.settings.carry_players;
                let State { worlds, seen, .. } = &mut *st;
                if let Some(world) = worlds.get(&dim) {
                    sync_players(host, &dim, event.level, world, seen, enabled);
                }
                prof("sending to clients", t);
            }
        }
        let ms = t0.elapsed().as_secs_f64() * 1000.0;
        if ms > 45.0 && st.worlds.values().all(|w| w.tick > 100) {
            let parts = PROF.lock().unwrap_or_else(|e| e.into_inner()).iter().filter(|(_, v)| *v >= 1.0).map(|(n, v)| format!("{n} {v:.0}")).collect::<Vec<_>>().join(", ");
            let bodies: usize = st.worlds.values().map(|w| w.scene.body_count()).sum();
            eprintln!("physblock diag: server: mod tick {ms:.0} ms, bodies {bodies}: {parts}");
        }
        // Забыть ушедших игроков.
        if st.worlds.values().next().is_some_and(|w| w.tick % 200 == 0) {
            let online = host.players().server_players();
            st.seen.retain(|p, _| online.contains(p));
        }
        drop(st);
        if let Some(dim) = event.level.dimension().id(host) {
            railway::train::crash::explode(host,event.level,&dim);
        }
    }

    fn entity_leave_level(&self, _host: &mut dyn ServerHost, e: &mut mod_api::EntityLeaveLevelEvent<'_>) {
        if e.kind.ends_with("potion") { burner::forget_potion(e.entity); }
    }

    fn projectile_launch(&self, host: &mut dyn ServerHost, e: &mut mod_api::ProjectileLaunchEvent<'_>) {
        burner::track(host, e.entity, e.kind);
    }

    fn hears_projectile_impacts(&self, _host: &dyn Host, e: &mut mod_api::HearsProjectileImpactsEvent) {
        e.hears = true;
    }

    fn bell_ring(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::BellRingEvent) -> Flow {
        create_bells::cancel_native(level,e)
    }

    fn projectile_impact(&self, host: &mut dyn ServerHost, e: &mut mod_api::ProjectileImpactEvent<'_>) -> Flow {
        create_bells::projectile(host,e);
        if potato::impact(host, e) == Flow::Cancel {
            return Flow::Cancel;
        }
        burner::impact(host, e)
    }

    fn entity_interact(&self, mut host: HostSide, event: &mut mod_api::EntityInteractEvent<'_>) -> Option<mod_api::InteractionResult> {
        if let Some(r) = railway::operations::schedule::entity_interact(host.reborrow(),event) { return Some(r); }
        if let Some(r) = cart::coupling::click(host.reborrow(), event) {
            return Some(r);
        }
        if let Some(r) = burner::capture(host.reborrow(), event) {
            return Some(r);
        }
        if event.kind == pkgentity::KIND {
            return pkgentity::interact(host.reborrow(), event);
        }
        if let Some(r) = stockticker::keeper_interact(host.reborrow(), event) {
            return Some(r);
        }
        // Ключ по вагонетке с постройкой — в инвентарь предметом.
        let HostSide::Server(host) = host else { return None };
        if !event.kind.ends_with("minecart") || !event.stack.is_some_and(|st| st.item().id(&*host) == "create:wrench") {
            return None;
        }
        let Ok(mut st) = STATE.try_lock() else { return None };
        let dim = event.dimension.to_owned();
        let id = cart::body_of_cart(&mut st, &dim, event.entity as u32)?;
        // Не передавать постройку соседу, у которого тоже есть ключ.
        let player = host.players().acting_player().or_else(|| {
            let level = level_of(&*host, &dim)?;
            let cart_pos = host.entity(event.entity as u32)?.position(&*host).map(v3)?;
            let mut candidates = level_players(&*host, level).into_iter().filter(|p| {
                let e = p.entity();
                mod_api::LivingRef::new(e).hand_item(&*host, event.hand).is_some_and(|s| s.item().id(&*host) == "create:wrench")
                    && e.position(&*host).map(v3).is_some_and(|p| p.distance(cart_pos) < 8.0)
            });
            let p = candidates.next()?;
            candidates.next().is_none().then_some(p)
        })?;
        cart::pickup(host, &mut st, &dim, id, player).then_some(mod_api::InteractionResult::Success)
    }

    fn block_step_on(&self, event: &mut mod_api::BlockStepOnEvent<'_>) {
        seat::step_on(event);
    }

    fn entity_size(&self, host: &dyn Host, event: &mut mod_api::EntitySizeEvent<'_>) {
        cardboard::size(host, event);
        pkgentity::entity_size(event);
    }

    fn living_visibility(&self, host: &dyn Host, e: &mut mod_api::LivingVisibilityEvent) {
        cardboard::visibility(host,e);
    }

    fn render_player_pre(&self, host: &dyn ClientHost, e: &mut mod_api::RenderPlayerPreEvent<'_>) -> Flow {
        cardboard::player_render(host,e)
    }

    fn living_incoming_damage(&self, _level: &mut dyn mod_api::LevelRandomHost, event: &mut mod_api::LivingIncomingDamageEvent<'_>) -> Flow {
        let flow=blueprint::damage(event);if matches!(flow,Flow::Cancel){return flow;}
        extendo::incoming_damage(event);
        pkgentity::incoming_damage(event)
    }

    fn entity_tick_listened(&self, _host: &mut dyn ServerHost, event: &mut mod_api::EntityTickListenedEvent) {
        event.listened = true;
    }

    fn entity_tick_post(&self, host: &mut dyn ServerHost, event: &mut mod_api::EntityTickPostEvent<'_>) {
        if event.kind == simulated::diagram::ID {
            if let Some(e) = host.entity(event.entity) { simulated::diagram::entity_tick(host, e); }
            return;
        }
        if event.kind==blueprint::ID{if let Some(e)=host.entity(event.entity){blueprint::entity_tick(host,e);}return;}
        if event.kind == "minecraft:item" {
            if let Some(e) = host.entity(event.entity) {
                simulated::bouncy::after(host, e);
                levitite::item_tick(host, &event.dimension.to_string(), e);
            }
            return;
        }
        diving::mob_tick_post(host, event.entity);
        if event.kind == pkgentity::KIND {
            let dim = event.dimension.to_owned();
            pkgentity::tick(host, &dim, event.entity);
        }
    }

    fn entity_join_level(&self, host: &mut dyn ServerHost, event: &mut mod_api::EntityJoinLevelEvent<'_>) -> Flow {
        burner::track(host, event.entity, event.kind);
        potato::join_level(host, event);
        pkgentity::join_level(host, event)
    }

    fn mob_despawn(&self, _host: &dyn Host, event: &mut mod_api::MobDespawnEvent<'_>) {
        pkgentity::mob_despawn(event);
    }

    fn loot_drops(&self, host: &mut dyn ServerHost, e: &mut mod_api::LootDropsEvent<'_>) {
        shop::loot(host, e);
        clipboard::loot(host,e);
        backtank::loot(host, e);
        simulated::typewriter::loot(host, e);
    }

    fn enchanted_entity_loot(&self, _host: &mut dyn ServerHost, event: &mut mod_api::EnchantedEntityLootEvent<'_>) {
        crushing::enchanted_loot(event);
    }

    fn block_spread(&self, level: &dyn mod_api::LevelHost, event: &mut mod_api::BlockSpreadEvent<'_>) -> Flow {
        let at = |p: mod_api::BlockPos| IVec3::new(p.x, p.y, p.z);
        if event.kind == "fluid" && wheelwood::holds_fluid(level, at(event.from), at(event.to)) {
            return Flow::Cancel;
        }
        Flow::Continue
    }

    /// `WrenchItem.wrenchInstaKillsMinecarts`.
    fn attack_entity(&self, host: &mut dyn ServerHost, event: &mut mod_api::AttackEntityEvent<'_>) -> Flow {
        if !event.kind.ends_with("minecart") {
            return Flow::Continue;
        }
        let Some(p) = host.acting_player() else { return Flow::Continue };
        let wrench = mod_api::LivingRef::new(p.entity()).hand_item(&*host, Hand::Main).is_some_and(|s| s.item().id(&*host) == "create:wrench");
        if wrench && p.is_creative(&*host) == Some(false) && let Some(cart) = host.entity(event.entity as u32) {
            let by = Some(p.entity());
            let _ = cart.hurt(host, "minecraft:player_attack", 100.0, by, by);
        }
        Flow::Continue
    }

    fn living_drops(&self, _host: &mut dyn ServerHost, event: &mut mod_api::LivingDropsEvent<'_>) -> Flow {
        crushing::mob_drops(event);
        pkgentity::living_drops(event)
    }

    fn register_entity_renderers(&self, _context: &RegistrationContext, event: &mut mod_api::RegisterEntityRenderersEvent<'_>) {
        pkgentity::register_renderers(event);
        potato::register_renderers(event);
        blueprint::renderer(event);
        simulated::diagram::renderer(event);
    }

    fn right_click_block(&self, mut host: HostSide, event: &mut RightClickBlockEvent<'_>) -> Flow {
        if clipboard::copy_block(&mut host,event.click) {*event.cancellation_result=mod_api::InteractionResult::Success;return Flow::Cancel;}
        if let Some(result) = super_glue::click(&mut host, *event.click) {
            *event.cancellation_result = result;
            return Flow::Cancel;
        }
        if levitite::lit_by_hand(&mut host, event.click.player, event.click.hand, event.click.stack) {
            *event.cancellation_result = mod_api::InteractionResult::Success;
            return Flow::Cancel;
        }
        if let Some(result) = manual_application::click(&mut host, *event.click) {
            *event.cancellation_result = result;
            return Flow::Cancel;
        }

        // Both client/server keep the native block interaction, with only the
        // original two-hand secondary-use exception changed for Extendo Grip.
        if *event.use_block == mod_api::TriState::Default && extendo::shift_use(&host, event.click) {
            *event.use_block = mod_api::TriState::True;
        }
        // `FunnelItem.funnelItemAlwaysPlacesWhenUsed`: шлюз в руке всегда ставится, блок (бочка,
        // сундук…) не открывается. Обе стороны, иначе клиент предскажет открытие.
        if transport::funnel_always_places(&host, event.click) {
            *event.use_block = mod_api::TriState::False;
        }
        // `ClickToLinkBlockItem.linkableItemAlwaysPlacesWhenUsed`.
        let h: &dyn Host = match &host {
            HostSide::Server(h) => &**h,
            HostSide::Client(h) => &**h,
        };
        if displaylink::skips_block(h, event.click) {
            *event.use_block = mod_api::TriState::False;
        }
        Flow::Continue
    }

    fn right_click_item(&self, mut host: HostSide, event: &mut RightClickItemEvent<'_>) -> Flow {
        if levitite::lit_by_hand(&mut host, event.click.player, event.click.hand, Some(event.click.stack)) {
            return Flow::Cancel;
        }
        let HostSide::Server(host) = host else { return Flow::Continue };
        let held=event.click.stack.item().id(&*host);
        if held == super_glue::ID {
            super_glue::cancel(event.click.player);
            return Flow::Continue;
        }
        if held=="create:wrench" && event.click.hand==Hand::Main
            && let Some(p)=host.player(event.click.player)
            && railway::train::relocate::queue_air(host,p)
        {
            return Flow::Cancel;
        }
        Flow::Continue
    }

    fn entity_move(&self, _context: &dyn mod_api::LoopContext, e: &mut mod_api::EntityMoveEvent<'_>) -> Flow {
        // Моб у тела упирается в него (позиция и размер — из начала его тика, mobs::mob_pre).
        if e.kind != "minecraft:player" {
            if let Some(m) = mobs::mob_move(e.entity, *e.delta) {
                *e.delta = m;
            }
        }
        Flow::Continue
    }

    fn explosion_start(&self, _host: &mut dyn ServerHost, event: &mut mod_api::ExplosionStartEvent<'_>) -> Flow {
        let e = event.explosion;
        if matches!(e.interaction, mod_api::BlockInteraction::Keep | mod_api::BlockInteraction::TriggerBlock) {
            return Flow::Continue;
        }
        let mut r = RADII.lock().unwrap_or_else(|e| e.into_inner());
        if r.len() > 64 {
            r.remove(0);
        }
        r.push((e.center, e.radius as f64));
        Flow::Continue
    }

    fn explosion_detonate(&self, host: &mut dyn ServerHost, event: &mut ExplosionDetonateEvent<'_>) {
        event.blocks.retain(|p|!railway::train::journal::guarded(event.dimension,IVec3::from_array(*p)));
        addons::falling_trees::blast(&*host, event.dimension, &event.blocks, event.center);

        let mut st = state();
        let real_radius = {
            let mut r = RADII.lock().unwrap_or_else(|e| e.into_inner());
            let i = r.iter().rposition(|(c, _)| *c == event.center);
            i.map(|i| r.remove(i).1)
        };
        if let Some(radius) = real_radius {
            explode_bodies(host, &mut st, event.dimension, v3(event.center), radius);
        }
        if !st.settings.debris || st.total_bodies() >= MAX_BODIES {
            return;
        }
        let dim = event.dimension.to_owned();
        let Some(level) = level_of(&*host, &dim) else { return };
        let center = v3(event.center);
        let radius = event
            .blocks
            .iter()
            .map(|b| (IVec3::from_array(*b).as_dvec3() + 0.5 - center).length())
            .fold(1.0, f64::max);
        // Обломками становятся блоки внешнего слоя воронки, остальное разрушается как обычно.
        let mut keep: Vec<(usize, f64)> = Vec::new();
        for (i, b) in event.blocks.iter().enumerate() {
            let Some(s) = level.block_state(&*host, *b) else { continue };
            if !movable(&*host, s) {
                continue;
            }
            let d = (IVec3::from_array(*b).as_dvec3() + 0.5 - center).length();
            let r = hash01((b[0] as u64) << 40 ^ (b[1] as u64) << 20 ^ b[2] as u64);
            keep.push((i, d / radius + r * 0.5));
        }
        keep.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap());
        let room = MAX_BODIES - st.total_bodies();
        keep.truncate(DEBRIS_PER_EXPLOSION.min(room));
        let chosen: HashSet<usize> = keep.iter().map(|k| k.0).collect();
        let world = st.world(&dim);
        let mut i = 0;
        event.blocks.retain(|b| {
            let take = chosen.contains(&i);
            i += 1;
            if take {
                world.debris.push(Debris { pos: IVec3::from_array(*b), center, power: radius });
            }
            !take
        });
    }

    fn register_commands(&self, _host: &mut dyn ServerHost, event: &mut RegisterCommandsEvent<'_>) {
        for usage in [
            "physblock assemble <from:block_pos> <to:block_pos>",
            "physblock settle",
            "physblock settle force",
            "physblock clear",
            "physblock gravity <g:number>",
            "physblock debris <on:boolean>",
            "physblock carry <on:boolean>",
            "physblock push <x:number> <y:number> <z:number>",
            "physblock info",
            "physblock rails <at:block_pos>",
            "physblock trains",
            "physblock purge",
            "physblock debug <on:boolean>",
        ] {
            event.commands.push(mod_api::Command::op(usage, 2));
        }
        railway::train::commands::register(event.commands);
        commands::register(event.commands);
    }

    fn run_mod_command(&self, host: &mut dyn ServerHost, event: &mut RunModCommandEvent<'_>) -> Flow {
        if railway::train::commands::run(host, event) || commands::run(host, event) {
            return Flow::Cancel;
        }
        let lits = &event.command.literals;
        if lits.first().map(String::as_str) != Some("physblock") {
            return Flow::Continue;
        }
        let player = match event.source {
            CommandSource::Player { player, .. } => Some(*player),
            _ => None,
        };
        let dim = event.command.dimension.id(&*host).unwrap_or_else(|| "minecraft:overworld".into());
        let arg = |name: &str| event.command.arguments.iter().find(|a| a.name == name).map(|a| &a.value);
        let num = |name: &str| match arg(name) {
            Some(CommandArgumentValue::Number(n)) => Some(*n),
            Some(CommandArgumentValue::Integer(n)) => Some(*n as f64),
            _ => None,
        };
        let flag = |name: &str| match arg(name) {
            Some(CommandArgumentValue::Boolean(b)) => Some(*b),
            _ => None,
        };
        let sub = lits.get(1).map(String::as_str).unwrap_or("");
        let mut st = state();
        let reply = match sub {
            "trains" => railway::train::inspect(&dim) + &addons::loconautics::train::inspect(&dim),
            "rails" => {
                let Some(CommandArgumentValue::BlockPos(at))=arg("at") else {return Flow::Cancel};
                railway::network::inspect(&dim,*at)
            }
            "assemble" => {
                let (Some(CommandArgumentValue::BlockPos(a)), Some(CommandArgumentValue::BlockPos(b))) = (arg("from"), arg("to")) else {
                    return Flow::Cancel;
                };
                let (a, b) = (IVec3::from_array(*a), IVec3::from_array(*b));
                let (lo, hi) = (a.min(b), a.max(b));
                let size = (hi - lo + 1).as_i64vec3();
                if size.x * size.y * size.z > 64 * 64 * 64 {
                    "the area is larger than 64x64x64".to_owned()
                } else {
                    let mut cells = Vec::new();
                    for x in lo.x..=hi.x {
                        for y in lo.y..=hi.y {
                            for z in lo.z..=hi.z {
                                cells.push(IVec3::new(x, y, z));
                            }
                        }
                    }
                    let (n, k) = st.assemble(host, &dim, &cells, |_| DVec3::ZERO, |_| DVec3::ZERO, true);
                    format!("structures assembled: {n}, blocks: {k}")
                }
            }
            "settle" | "clear" => {
                let force = sub == "clear" || lits.get(2).map(String::as_str) == Some("force");
                let mut done = 0;
                let mut left = 0;
                for (d, world) in st.worlds.iter_mut() {
                    for id in world.scene.body_ids() {
                        if settle_body(host, d, world, id, Settle::forced(force)) {
                            done += 1;
                        } else {
                            left += 1;
                        }
                    }
                }
                format!("returned to the world: {done}, still structures: {left}{}", if left > 0 { " (crooked, or the space is taken: /physblock settle force)" } else { "" })
            }
            "gravity" => {
                let g = num("g").unwrap_or(physics::SABLE_GRAVITY);
                st.settings.gravity = g;
                for w in st.worlds.values_mut() {
                    w.scene.set_gravity(g);
                }
                format!("gravity: {g} m/s²")
            }
            "debris" => {
                st.settings.debris = flag("on").unwrap_or(true);
                format!("debris from explosions: {}", st.settings.debris)
            }
            "carry" => {
                st.settings.carry_players = flag("on").unwrap_or(true);
                format!("players stand on structures: {}", st.settings.carry_players)
            }
            "push" => {
                let dir = DVec3::new(num("x").unwrap_or(0.0), num("y").unwrap_or(0.0), num("z").unwrap_or(0.0));
                let mut n = 0;
                for w in st.worlds.values_mut() {
                    for id in w.scene.body_ids() {
                        let m = w.scene.mass(id);
                        let at = w.scene.pose(id).map_or(DVec3::ZERO, |p| p.com_world());
                        w.scene.apply_impulse(id, dir * m, at);
                        n += 1;
                    }
                }
                format!("structures pushed: {n}")
            }
            "purge" => {
                let mut n = 0;
                for (d, world) in st.worlds.iter_mut() {
                    for id in world.scene.body_ids() {
                        if world.subs.get(&id).is_some_and(|s|s.train.is_some()){continue}
                        remove_visuals(host, d, world, id);
                        world.scene.remove_body(id);
                        n += 1;
                    }
                    host.commands().run_command(&format!("execute in {d} run kill @e[type=minecraft:block_display,tag={TAG}]"));
                }
                format!("structures removed (blocks not returned): {n}")
            }
            "debug" => {
                st.settings.debug = flag("on").unwrap_or(false);
                format!("debug lines in chat (once a second): {}", st.settings.debug)
            }
            _ => {
                let mut s = format!("g = {} m/s², debris: {}, carrying players: {}", st.settings.gravity, st.settings.debris, st.settings.carry_players);
                s.push_str(&format!("\nkinetics: {}", kinetics::debug_line()));
                for (d, w) in &st.worlds {
                    let awake = w.scene.body_ids().into_iter().filter(|i| !w.scene.is_sleeping(*i)).count();
                    let blocks: usize = w.subs.values().map(|s| s.visuals.len()).sum();
                    let mass: f64 = w.scene.body_ids().into_iter().map(|i| w.scene.mass(i) / physics::SABLE_MASS).sum::<f64>() + 0.0;
                    s.push_str(&format!(
                        "\n{d}: {} structures ({awake} moving), {blocks} blocks, mass {mass:.2}, {} world sections",
                        w.scene.body_count(),
                        w.scene.section_count()
                    ));
                }
                s
            }
        };
        drop(st);
        match player {
            Some(_) => tell(host, player, &reply),
            None => {
                let _ = host.commands().feedback(Text::literal(reply));
            }
        }
        Flow::Cancel
    }

    fn server_about_to_start(&self, host: &mut dyn ServerHost, _event: &mut mod_api::ServerAboutToStartEvent) {
        layered_ore::server_about_to_start(host);
    }

    fn server_stopping(&self, host: &mut dyn ServerHost, _event: &mut ServerStoppingEvent) {
        txundo::clear();
        scaffold::clear();
        chute::clear();
        moving_pick::clear();
        native_use::clear();
        train_mining::clear();
        mobs::clear();
        create::clear();
        controls::clear();
        beltinv::clear_server();
        balloon::clear_server();
        bigprops::clear_server();
        bigcannon::clear_server();
        levitite::clear_server();
        seat::clear_server();
        logistics::clear_server();
        machines::clear_server();
        transport::clear_server();
        deployer::clear_server();
        sawing::clear_server();
        redlink::clear_server();
        toolbox::clear();
        toolbelt::clear();
        schematicannon::clear();
        schematics::clear();
        schematic_ui::reset();
        blueprint::clear();
        detector::clear_server();
        requester::clear();
        materials::assembly::invalidate(false);
        processing::clear_server(); addons::crafts::clear_server(); addons::farmers::clear_server();
        crushing::clear_server();
        ejector::clear_server();
        burner::clear_server();
        fluids::clear_server();
        material_fluids::unload(None);
        rope::clear_server();
        wheel::clear_server();
        redstone::clear_server();
        simulated::clear_server();
        filters::clear_server();
        addons::loconautics::transmission::clear();
        // The last save of the levels comes after this.
        addons::loconautics::train::save();
        addons::loconautics::train::clear();
        chainconv::clear_server();
        spring::clear_server();
        docking::clear_server();
        merging_glue::clear_server();
        weights::clear_server();
        addons::falling_trees::clear_server();
        auger::clear_server();
        borehead::clear_server();
        steering::clear();
        frogport::clear_server();
        chainpkg::clear_server();
        pkgentity::clear_server();
        mounted::clear_server();
        potato::clear_server();
        backtank::clear_server();
        advancements::clear();
        diving::clear_server();
        stockticker::clear_server();
        packager::clear_server();
        stocklink::clear_server();
        factory::clear_server();
        controller::clear_server();
        displaylink::clear_server();
        flapdisplay::clear_server();
        crafter::clear_server();
        sticker::clear_server();
        lectern::clear_server();
        arm::clear_server();
        plot::clear_reach();
        let _ = plot::take_changes();
        // Тела остаются телами: их display-сущности сохраняются с миром, и при следующем
        // заходе тела собираются по ним заново.
        let _ = host;
        let mut st = state();
        st.worlds.clear();
        st.seen.clear();
    }
}

// Чтобы EntityRef не считался неиспользуемым на всех конфигурациях.
#[allow(dead_code)]
fn _types(_: EntityRef) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nbt_from_state_string() {
        assert_eq!(block_state_nbt("minecraft:stone"), "{Name:\"minecraft:stone\"}");
        assert_eq!(
            block_state_nbt("minecraft:oak_stairs[facing=north,half=bottom]"),
            "{Name:\"minecraft:oak_stairs\",Properties:{facing:\"north\",half:\"bottom\"}}"
        );
    }

    #[test]
    fn rotate_states() {
        assert_eq!(rotate_state_string("minecraft:oak_stairs[facing=north,half=bottom]", 1), "minecraft:oak_stairs[facing=west,half=bottom]");
        assert_eq!(rotate_state_string("minecraft:oak_log[axis=x]", 1), "minecraft:oak_log[axis=z]");
        assert_eq!(rotate_state_string("minecraft:oak_log[axis=y]", 3), "minecraft:oak_log[axis=y]");
        // Вал раздатчика остаётся вертикальным: у стороны z он вторая ось, у x — первая.
        assert_eq!(rotate_state_string("a:b[axis_along_first=false,facing=north]", 1), "a:b[axis_along_first=true,facing=west]");
        assert_eq!(rotate_state_string("a:b[axis_along_first=false,facing=north]", 2), "a:b[axis_along_first=false,facing=south]");
        assert_eq!(rotate_state_string("a:b[axis_along_first=true,facing=up]", 1), "a:b[axis_along_first=false,facing=up]");
        // Поворот вокруг горизонтальной оси (как StructureTransform Create).
        let qx = DQuat::from_rotation_x(std::f64::consts::FRAC_PI_2);
        assert_eq!(rotate_state_q("minecraft:oak_log[axis=y]", qx)[0], "minecraft:oak_log[axis=z]");
        assert_eq!(rotate_state_q("minecraft:piston[extended=false,facing=up]", qx)[0], "minecraft:piston[extended=false,facing=south]");
        // Сторона вверх с валом по x легла на юг: вал по-прежнему по x; вал по z встал вертикально.
        assert_eq!(rotate_state_q("a:b[axis_along_first=true,facing=up]", qx)[0], "a:b[axis_along_first=true,facing=south]");
        assert_eq!(rotate_state_q("a:b[axis_along_first=false,facing=up]", qx)[0], "a:b[axis_along_first=false,facing=south]");
        let q180 = DQuat::from_rotation_x(std::f64::consts::PI);
        assert_eq!(rotate_state_q("minecraft:oak_slab[type=bottom,waterlogged=false]", q180)[0], "minecraft:oak_slab[type=top,waterlogged=false]");
        // Ступени: нижняя половина и северная — после поворота северная и верхняя.
        let st = rotate_state_q("minecraft:oak_stairs[facing=north,half=bottom,shape=straight,waterlogged=false]", qx);
        assert_eq!(st[0], "minecraft:oak_stairs[facing=north,half=top,shape=straight,waterlogged=false]");
        // Забор с соединением на север после поворота смотрит на запад.
        assert_eq!(
            rotate_state_string("minecraft:oak_fence[east=false,north=true,south=false,waterlogged=false,west=false]", 1),
            "minecraft:oak_fence[east=false,north=false,south=false,waterlogged=false,west=true]"
        );
    }

    #[test]
    fn faces_follow_body_rotation() {
        // Тело повёрнуто на 90° вокруг Y: мировая сторона +X должна попасть в ту локальную,
        // которая после поворота смотрит в +X.
        let q = DQuat::from_rotation_y(std::f64::consts::FRAC_PI_2);
        let f = local_face(q, IVec3::X);
        assert!(((q * f.as_dvec3()) - DVec3::X).length() < 1e-9);
        assert_eq!(local_face(DQuat::IDENTITY, IVec3::NEG_Y), IVec3::NEG_Y);
    }

    #[test]
    fn motion_tag_roundtrip() {
        assert_eq!(motion_tag(DVec3::ZERO, DVec3::new(0.001, 0.0, 0.0)), None);
        let t = motion_tag(DVec3::new(1.25, -3.0, 0.0), DVec3::new(0.0, 0.5, -0.07)).unwrap();
        assert_eq!(parse_motion_tag(&t), Some((DVec3::new(1.25, -3.0, 0.0), DVec3::new(0.0, 0.5, -0.07))));
        assert_eq!(parse_motion_tag("pbmx"), None);
    }

    #[test]
    fn shape_tags_roundtrip() {
        assert_eq!(shape_tag(&[[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]]), None);
        let slab = vec![[0.0, 0.0, 0.0, 1.0, 0.5, 1.0]];
        let tag = shape_tag(&slab).unwrap();
        assert_eq!(parse_shape_tag(&tag), Some(slab));
        assert_eq!(parse_shape_tag(&shape_tag(&[]).unwrap()), Some(vec![]));
        assert_eq!(parse_shape_tag("pbv2"), None);
    }

    #[test]
    fn materials() {
        assert!(material_for("minecraft:gold_block").mass > material_for("minecraft:stone").mass);
        assert_eq!(material_for("minecraft:stone").mass, 2.0);
        assert_eq!(material_for("minecraft:oak_planks").mass, 0.5);
        assert_eq!(material_for("minecraft:oak_slab").mass, 0.25);
        assert_eq!(material_for("minecraft:stone_slab").mass, 1.0);
        assert_eq!(material_for("minecraft:white_wool").mass, 0.25);
        assert_eq!(material_for("minecraft:ice").friction, 0.0);
        assert_eq!(material_for("minecraft:soul_sand").friction, 1.65);
        assert_eq!(material_for("minecraft:slime_block").restitution, 0.5);
        assert_eq!(material_for("test:balloon").mass, 1.0);
        api::materials::set("test:balloon", api::materials::Material::weight(0.25).friction(1.65));
        assert_eq!((material_for("test:balloon").mass, material_for("test:balloon").friction), (0.25, 1.65));
    }
}
