//! Create (MIT) — AllArmInteractionPointTypes.CrafterType, CrafterPoint, ArmAngleTarget.
//! Create (MIT) — AllArmInteractionPointTypes.BlazeBurnerType, BlazeBurnerPoint.
//! Механическая рука Create (`create:mechanical_arm`). Порт `ArmBlock`, `ArmBlockEntity`,
//! `ArmAngleTarget`, `ArmInteractionPoint` (и его видов), `ArmInteractionPointHandler` и
//! `ArmRenderer` из Create (MIT, см. THIRD_PARTY_NOTICES.md).
//!
//! Точки: держа руку, ПКМ по блоку — «брать отсюда» (голубая), ещё раз — «класть сюда»
//! (жёлтая), следующий ПКМ снова включает ввод; ЛКМ снимает точку; потом поставить руку (точки — не дальше 5 блоков). Рука
//! берёт из точек ввода по кругу то, что примет хоть одна точка вывода, и несёт туда.
//! Скорость — min(256, |об/мин|) / 1024 хода за тик. Сигнал редстоуна запрещает брать.
//!
//! Точки: ремень, депо, метатель, жёлоб, чаша, жернова, активатор, пила лезвием вверх,
//! дробильные колёса и воронки (только класть), упаковщики, станция, проигрыватель, костёр,
//! компостница и якорь возрождения — ровно список `AllArmInteractionPointTypes`.

use super::*;
use mod_api::{HostTransaction, BlockEntityDrawContext, ClientHost, Compound, Direction, HostSide, Identifier, InteractionResult, ItemPart, ItemResource, ItemStack, LivingRef, Tag, UseOnEvent, ITEMS};

pub(crate) const ARM: &str = "create:mechanical_arm";
const JUKEBOX: &str = "minecraft:jukebox";
const SAVE_KEY: &str = "PbArm";
const SHOW_KEY: &str = "PbArmShow";
/// `mechanicalArmRange`.
fn range() -> f64 {
    f64::from(crate::cfg::MECHANICAL_ARM_RANGE.get())
}

pub(crate) const PARTS: [&str; 7] = [
    "create:block/mechanical_arm/base",
    "create:block/mechanical_arm/lower_body",
    "create:block/mechanical_arm/upper_body",
    "create:block/mechanical_arm/claw_base",
    "create:block/mechanical_arm/lower_claw_grip",
    "create:block/mechanical_arm/upper_claw_grip",
    "create:block/mechanical_arm/cog",
];

const COMPOSTER: &str = "minecraft:composter";
const ANCHOR: &str = "minecraft:respawn_anchor";

fn is_campfire(id: &str) -> bool {
    matches!(id, "minecraft:campfire" | "minecraft:soul_campfire")
}

/// Вид точки по блоку: только класть?, куда целится клешня (от угла блока) и куда она смотрит
/// (`getInteractionPositionVector`, `getInteractionDirection`).
fn point_kind(state: &str) -> Option<(bool, DVec3, DVec3)> {
    let id = kinetics::block_of(state);
    let center = DVec3::splat(0.5);
    let top = DVec3::new(0.5, 1.0, 0.5);
    let plate = DVec3::new(0.5, 14.0 / 16.0, 0.5);
    let down = DVec3::NEG_Y;
    let back = || transport::facing_vec(state).map(|f| -f.as_dvec3());
    Some(match id {
        crate::crafter::ID => (false, center + back()? * 0.5, back()?),
        "create:belt" if !matches!(kinetics::prop(state, "slope"), Some("vertical" | "sideways")) => (false, plate, down),
        "create:depot" | "create:weighted_ejector" | "create:track_station" => (false, plate, down),
        "create:mechanical_saw" if kinetics::prop(state, "facing") == Some("up") => (false, plate, down),
        JUKEBOX => (false, top, down),
        _ if transport::is_chute_block(id) => (false, top, down),
        "create:deployer" => (false, center + back()? * 0.65, back()?),
        "create:basin" | "create:millstone" | "create:packager" | "create:repackager" => (false, center, down),
        COMPOSTER => (false, DVec3::new(0.5, 13.0 / 16.0, 0.5), down),
        crate::burner::BURNER => (true, center, down),
        ANCHOR | "create:crushing_wheel_controller" => (true, top, down),
        "create:andesite_funnel" | "create:brass_funnel" | "create:andesite_belt_funnel" | "create:brass_belt_funnel"
            if kinetics::prop(state, "extracting") != Some("true") && kinetics::prop(state, "shape") != Some("pushing") =>
        {
            (true, center + back()? * 0.15, back()?)
        }
        _ if is_campfire(id) => (true, center, down),
        _ => return crate::api::arm::of(state),
    })
}

/// `ArmInteractionPointType.canCreatePoint`: блок и то, что вокруг (туннель над ремнём, ход пилы).
fn point_at(host: &dyn Host, level: LevelRef, pos: IVec3, state: &str) -> Option<(bool, DVec3, DVec3)> {
    let kind = point_kind(state)?;
    match kinetics::block_of(state) {
        "create:belt" if kinetics::block_of(&state_at(host, level, pos + IVec3::Y)).ends_with("_tunnel") => return None,
        // Клиент чужого сервера скоростей не считает: там решает сервер.
        "create:mechanical_saw"
            if level.dimension().id(host).and_then(|d| crate::mech::known_speed(&d, pos)) == Some(0.0) =>
        {
            return None;
        }
        _ => {}
    }
    Some(kind)
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Point {
    pos: IVec3,
    take: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Phase {
    #[default]
    SearchInputs,
    MoveToInput,
    SearchOutputs,
    MoveToOutput,
}

#[derive(Clone, Default)]
struct Arm {
    goggles: bool,
    loaded: bool,
    check_initialized_points: bool,
    points: Vec<Point>,
    phase: Phase,
    index: i32,
    progress: f32,
    held: Option<ItemStack>,
    lazy_counter: u8,
    last_in: i32,
    last_out: i32,
    save: bool,
    sync: bool,
}

impl Arm {
    // SmartBlockEntity calls lazyTick on initialization and on counter-- <= 0.
    fn lazy_due(&mut self) -> bool {
        if self.lazy_counter == 0 {
            self.lazy_counter = 10;
            true
        } else {
            self.lazy_counter -= 1;
            false
        }
    }

    fn ready_for_output(&self) -> bool {
        self.phase == Phase::SearchOutputs && self.progress >= 0.5
    }

    fn inputs(&self) -> Vec<Point> {
        self.points.iter().copied().filter(|p| p.take).collect()
    }
    fn outputs(&self) -> Vec<Point> {
        self.points.iter().copied().filter(|p| !p.take).collect()
    }
    fn select(&mut self, input: bool, i: usize) {
        self.phase = if input { Phase::MoveToInput } else { Phase::MoveToOutput };
        self.index = i as i32;
        self.progress = 0.0;
        if input {
            self.last_in = i as i32;
        } else {
            self.last_out = i as i32;
        }
        self.save = true;
        self.sync = true;
    }
    fn rest(&mut self, phase: Phase) {
        self.phase = phase;
        self.progress = 0.0;
        self.index = -1;
        self.save = true;
        self.sync = true;
    }
}

static ARMS: Mutex<Option<HashMap<(String, IVec3), Arm>>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut HashMap<(String, IVec3), Arm>) -> R) -> R {
    let mut g = ARMS.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(HashMap::new))
}

/// Выбор точек: игрок → (измерение, точки).
static SELECTIONS: Mutex<Option<HashMap<u128, (String, Vec<Point>)>>> = Mutex::new(None);

pub(crate) fn clear_server() {
    *ARMS.lock().unwrap_or_else(|e| e.into_inner()) = None;
    *SELECTIONS.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

fn state_at(host: &dyn Host, level: LevelRef, p: IVec3) -> String {
    level.block_state(host, p.to_array()).and_then(|b| host.block_state_string(b)).unwrap_or_default()
}

fn valid(host: &dyn Host, level: LevelRef, p: &Point) -> bool {
    point_at(host, level, p.pos, &state_at(host, level, p.pos)).is_some_and(|(deposit_only, ..)| !p.take || !deposit_only)
}

/// Что можно взять из точки (без изменений): первый предмет и сколько штук.
fn peek(host: &mut dyn ServerHost, level: LevelRef, p: IVec3) -> Vec<(ItemResource, u32)> {
    // CrafterPoint временно разрешает извлечение лишь у выбранного слота.
    if kinetics::block_of(&state_at(host, level, p)) == crate::crafter::ID {
        return host.block_entity(level, p.to_array()).and_then(|be| be.item_slot(host, 0).ok().flatten())
            .map(|s| (ItemResource::of(&s), 1)).into_iter().collect();
    }
    let state = state_at(host, level, p);
    if kinetics::block_of(&state) == JUKEBOX && kinetics::prop(&state, "has_record") != Some("true") {
        return Vec::new();
    }
    let Some(cap) = level.capability(host, &ITEMS, p.to_array(), input_face(&state)) else { return Vec::new() };
    let mut v = Vec::new();
    for i in 0..cap.size(host) {
        let Some(res) = cap.resource(host, i) else { continue };
        let have = cap.amount(host, i);
        if have == 0 {
            continue;
        }
        let limit = host.max_stack_size(res.item()).unwrap_or(64).max(1).min(have);
        let mut got = 0;
        let _ = host.transaction(|h, tx| {
            got = cap.extract_any(h, tx, &res, limit);
            Err::<(), ()>(())
        });
        if got > 0 {
            v.push((res, got));
        }
    }
    v
}

fn input_face(state: &str) -> Option<Direction> {
    // The jukebox point directly handles its one slot, regardless of hopper
    // side restrictions. Vanilla's unsided ITEMS view is the matching path.
    match kinetics::block_of(state) {
        JUKEBOX => None,
        // ComposterPoint.extract: `SidedInvWrapper(container, DOWN)`.
        COMPOSTER => Some(Direction::Down),
        _ => Some(Direction::Up),
    }
}

/// `CampfireBlockEntity.getCookableRecipe`: сколько тиков готовится предмет.
fn campfire_time(host: &dyn Host, level: LevelRef, stack: &ItemStack) -> Option<i32> {
    const KIND: &str = "minecraft:campfire_cooking";
    let one = ItemStack::new(stack.item(), 1)?;
    let found = level.recipe_for(host, &Identifier::parse(KIND).ok()?, &mod_api::RecipeInput::Single(one)).ok()??;
    let id = found.recipe.to_string();
    let time = host.recipes_of_type(KIND).iter().find(|r| r.id == id).and_then(|r| r.cooking_time);
    Some(time.unwrap_or(100) as i32)
}

/// Данные костра после `placeFood`: еда в первой свободной ячейке, её таймер с нуля.
fn campfire_with(data: &Compound, item: Compound, time: i32) -> Option<Compound> {
    let mut items = match data.get(&"Items".into()) {
        Some(Tag::List(l)) => l.clone(),
        _ => Vec::new(),
    };
    let used: Vec<i8> = items
        .iter()
        .filter_map(|t| match t {
            Tag::Compound(c) => match c.get(&"Slot".into()) {
                Some(Tag::Byte(b)) => Some(*b),
                _ => Some(0),
            },
            _ => None,
        })
        .collect();
    let slot = (0..4i8).find(|i| !used.contains(i))?;
    let times = |key: &str, v: i32| {
        let mut t = match data.get(&key.into()) {
            Some(Tag::IntArray(t)) => t.clone(),
            _ => Vec::new(),
        };
        t.resize(4, 0);
        t[slot as usize] = v;
        Tag::IntArray(t)
    };
    let mut item = item;
    item.insert("Slot".into(), Tag::Byte(slot));
    items.push(Tag::Compound(item));
    let mut out = Compound::new();
    out.insert("CookingTimes".into(), times("CookingTimes", 0));
    out.insert("CookingTotalTimes".into(), times("CookingTotalTimes", time));
    out.insert("Items".into(), Tag::List(items));
    Some(out)
}

/// `CampfirePoint.insert`: одна штука. `simulate` — только проверить.
fn campfire_place(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, stack: &ItemStack, simulate: bool) -> bool {
    let Some(time) = campfire_time(&*host, level, stack) else { return false };
    let Some(be) = host.block_entity(level, pos.to_array()) else { return false };
    let Some(data) = be.data(&*host) else { return false };
    let mut one = stack.clone();
    if one.set_count(1).is_err() {
        return false;
    }
    let Some(new) = one.to_nbt(&*host).and_then(|c| campfire_with(&data, c, time)) else { return false };
    if simulate {
        return true;
    }
    if be.merge_data(host, new) != Ok(true) {
        return false;
    }
    let context = mod_api::GameEventContext {
        source_entity: None,
        affected_state: level.block_state(&*host, pos.to_array()),
    };
    let _ = level.game_event(host, "minecraft:block_change", (pos.as_dvec3() + 0.5).to_array(), context);
    true
}

/// `RespawnAnchorPoint.insert` и `RespawnAnchorBlock.charge`.
fn anchor_charge(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, state: &str, stack: &ItemStack, simulate: bool) -> bool {
    let charge = kinetics::prop(state, "charges").and_then(|c| c.parse::<u8>().ok()).unwrap_or(4);
    if stack.item().id(&*host) != "minecraft:glowstone" || charge >= 4 {
        return false;
    }
    if simulate {
        return true;
    }
    let Some(next) = host.block_state_id(&plotsrv::with_prop(state, "charges", &(charge + 1).to_string())) else { return false };
    if level.set_block(host, pos.to_array(), next, mod_api::BlockUpdateFlags::CLIENTS | mod_api::BlockUpdateFlags::NEIGHBORS) != Ok(true) {
        return false;
    }
    let at = (pos.as_dvec3() + 0.5).to_array();
    let context = mod_api::GameEventContext { source_entity: None, affected_state: Some(next) };
    let _ = level.game_event(host, "minecraft:block_change", at, context);
    let _ = level.play_sound(host, "minecraft:block.respawn_anchor.charge", at, mod_api::SoundSource::Blocks, 1.0, 1.0);
    true
}

fn jukebox_accepts(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, state: &str, stack: &ItemStack) -> u32 {
    if kinetics::prop(state, "has_record") != Some("false")
        || stack.components().is_some_and(|patch| patch.as_nbt().iter().any(|(key, _)| {
            matches!(key.to_string_lossy().as_ref(), "minecraft:jukebox_playable" | "!minecraft:jukebox_playable")
        }))
    {
        // The native storage policy recognizes registered default discs.
        // Don't accept an override the vanilla transfer path can't play.
        return 0;
    }
    crate::transport::accepts(host, level, pos, None, stack).min(1)
}

fn accepts(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, stack: &ItemStack) -> u32 {
    let state = state_at(&*host, level, pos);
    if kinetics::block_of(&state) == JUKEBOX {
        return jukebox_accepts(host, level, pos, &state, stack);
    }
    if kinetics::block_of(&state) == crate::burner::BURNER {
        return crate::burner::arm_feed(host, level, pos, &state, stack, true) as u32;
    }
    if is_campfire(kinetics::block_of(&state)) {
        return campfire_place(host, level, pos, stack, true) as u32;
    }
    if kinetics::block_of(&state) == ANCHOR {
        return anchor_charge(host, level, pos, &state, stack, true) as u32;
    }
    if let Some(taken) = crate::api::arm::fed(host, level, kinetics::block_of(&state), pos.to_array(), stack, true) {
        return taken.is_some() as u32;
    }
    crate::transport::accepts(host, level, pos, Some(Direction::Up), stack)
}

/// `getDistributableAmount`: сколько из `stack` примут точки вывода.
fn distributable(host: &mut dyn ServerHost, level: LevelRef, outputs: &[Point], res: &ItemResource, n: u32) -> u32 {
    let mut left = n;
    for o in outputs {
        if left == 0 {
            break;
        }
        if !valid(&*host, level, o) {
            continue;
        }
        let mut s = res.as_stack().clone();
        if s.set_count(left).is_err() {
            continue;
        }
        left -= accepts(host, level, o.pos, &s).min(left);
    }
    n - left
}

/// `ArmBlockEntity.SelectionMode`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Selection {
    RoundRobin,
    Forced,
    PreferFirst,
}

fn selection(state: &str) -> Selection {
    match kinetics::prop(state, "mode") {
        Some("forced_round_robin") => Selection::Forced,
        Some("prefer_first") => Selection::PreferFirst,
        _ => Selection::RoundRobin,
    }
}

/// Какие из `n` точек перебирать после `last`.
fn scan(mode: Selection, last: i32, n: usize) -> std::ops::Range<usize> {
    let start = if mode == Selection::PreferFirst { 0 } else { (last + 1).max(0) as usize };
    let end = if mode == Selection::Forced { ((last + 2).max(0) as usize).min(n) } else { n };
    start..end
}

/// `searchForItem`.
fn search_item(host: &mut dyn ServerHost, level: LevelRef, a: &mut Arm, mode: Selection) {
    let inputs = a.inputs();
    let outputs = a.outputs();
    let mut found = false;
    'scan: for i in scan(mode, a.last_in, inputs.len()) {
        if !valid(&*host, level, &inputs[i]) {
            continue;
        }
        for (res, n) in peek(host, level, inputs[i].pos) {
            if distributable(host, level, &outputs, &res, n) > 0 {
                a.select(true, i);
                found = true;
                break 'scan;
            }
        }
    }
    if !found && mode == Selection::RoundRobin {
        a.last_in = -1;
    }
    if a.last_in == inputs.len() as i32 - 1 {
        a.last_in = -1;
    }
}

/// `searchForDestination`.
fn search_destination(host: &mut dyn ServerHost, level: LevelRef, a: &mut Arm, mode: Selection) {
    let Some(held) = a.held.clone() else {
        a.rest(Phase::SearchInputs);
        return;
    };
    let outputs = a.outputs();
    let mut found = false;
    for i in scan(mode, a.last_out, outputs.len()) {
        if !valid(&*host, level, &outputs[i]) {
            continue;
        }
        if accepts(host, level, outputs[i].pos, &held) > 0 {
            a.select(false, i);
            found = true;
            break;
        }
    }
    if !found && mode == Selection::RoundRobin {
        a.last_out = -1;
    }
    if a.last_out == outputs.len() as i32 - 1 {
        a.last_out = -1;
    }
}

/// `collectItem`: взять то, что примут точки вывода.
fn collect(host: &mut dyn ServerHost, level: LevelRef, p: IVec3, a: &mut Arm) {
    let inputs = a.inputs();
    let outputs = a.outputs();
    if let Some(pt) = inputs.get(a.index.max(0) as usize).copied()
        && valid(&*host, level, &pt)
    {
        let source = state_at(&*host, level, pt.pos);
        let Some(cap) = level.capability(host, &ITEMS, pt.pos.to_array(), input_face(&source)) else {
            a.rest(Phase::SearchInputs);
            return;
        };
        for (res, n) in peek(host, level, pt.pos) {
            let amount = distributable(host, level, &outputs, &res, n);
            if amount == 0 {
                continue;
            }
            let got = if kinetics::block_of(&state_at(host, level, pt.pos)) == crate::crafter::ID {
                let Some(be) = host.block_entity(level, pt.pos.to_array()) else { continue };
                u32::from(host.transaction(|h, tx| be.set_item_slot(h, tx, 0, None)) == Ok(true))
            } else {
                host.transaction(|h, tx| Ok::<u32, ()>(cap.extract_any(h, tx, &res, amount))).unwrap_or(0)
            };
            if got == 0 {
                continue;
            }
            let mut s = res.as_stack().clone();
            if s.set_count(got).is_err() {
                continue;
            }
            a.held = Some(s);
            a.rest(Phase::SearchOutputs);
            let at = (p.as_dvec3() + 0.5).to_array();
            let _ = level.play_sound(host, "minecraft:entity.item.pickup", at, mod_api::SoundSource::Blocks, 0.125, 0.5 + fx::rand() as f32 * 0.25);
            return;
        }
    }
    a.rest(Phase::SearchInputs);
}

/// `depositItem`.
fn deposit(host: &mut dyn ServerHost, level: LevelRef, a: &mut Arm) -> bool {
    let mut played_record = false;
    let outputs = a.outputs();
    if let Some(pt) = outputs.get(a.index.max(0) as usize).copied()
        && valid(&*host, level, &pt)
        && let Some(s) = a.held.take()
    {
        let state = state_at(&*host, level, pt.pos);
        let target = kinetics::block_of(&state);
        a.held = if target == JUKEBOX {
            if jukebox_accepts(host, level, pt.pos, &state, &s) == 1
                && let Some(cap) = level.capability(host, &ITEMS, pt.pos.to_array(), None)
                && host.transaction(|h, tx| Ok::<u32, ()>(cap.insert_any(h, tx, &ItemResource::of(&s), 1))) == Ok(1)
            {
                // Only the genuine committed disc insertion counts; the
                // engine's jukebox container also starts its real song.
                let remainder = s.shrink(1);
                played_record = remainder.is_none();
                remainder
            } else {
                Some(s)
            }
        } else if is_campfire(target) || target == ANCHOR {
            let placed = if target == ANCHOR {
                anchor_charge(host, level, pt.pos, &state, &s, false)
            } else {
                campfire_place(host, level, pt.pos, &s, false)
            };
            if placed { s.shrink(1) } else { Some(s) }
        } else if let Some(taken) = crate::api::arm::fed(host, level, target, pt.pos.to_array(), &s, false) {
            taken.unwrap_or(Some(s))
        } else if target != crate::burner::BURNER {
            crate::transport::insert_at(host, level, pt.pos, Some(Direction::Up), s)
        } else if crate::burner::arm_feed(host, level, pt.pos, &state, &s, false) {
            let remainder = host.item_crafting_remainder(&s).filter(|r| r.count() > 0);
            if s.count() == 1 {
                remainder
            } else {
                if let Some(r) = remainder {
                    let v = pt.pos.as_dvec3() + 0.5;
                    let _ = level.spawn_item(host, v.x, v.y, v.z, r, 10);
                }
                let mut rest = s;
                let _ = rest.set_count(rest.count() - 1);
                Some(rest)
            }
        } else {
            Some(s)
        };
    }
    let next = if a.held.is_none() { Phase::SearchInputs } else { Phase::SearchOutputs };
    a.rest(next);
    played_record
}

fn load(host: &dyn Host, nbt: &Compound, p: IVec3, a: &mut Arm) {
    a.index = -1;
    a.last_in = -1;
    a.last_out = -1;
    a.progress = 1.0;
    let Some(Tag::Compound(c)) = nbt.get(&SAVE_KEY.into()) else { return };
    let int = |k: &str| match c.get(&k.into()) {
        Some(Tag::Int(v)) => *v,
        _ => 0,
    };
    a.phase = match int("Phase") {
        1 => Phase::MoveToInput,
        2 => Phase::SearchOutputs,
        3 => Phase::MoveToOutput,
        _ => Phase::SearchInputs,
    };
    a.goggles = matches!(c.get(&"Goggles".into()),Some(Tag::Byte(1)));
    a.index = int("Index");
    if let Some(Tag::Float(b)) = c.get(&"Progress".into()) {
        a.progress = f32::from_bits(*b);
    }
    if let Some(Tag::Compound(x)) = c.get(&"Held".into()) {
        a.held = ItemStack::from_nbt(host, x);
    }
    a.points = points_from(c, p);
}

fn points_from(c: &Compound, p: IVec3) -> Vec<Point> {
    let Some(Tag::List(l)) = c.get(&"Points".into()) else { return Vec::new() };
    l.iter()
        .filter_map(|t| {
            let i = |k: &str| match t.get(k) {
                Some(Tag::Int(v)) => Some(*v),
                _ => None,
            };
            Some(Point { pos: p + IVec3::new(i("X")?, i("Y")?, i("Z")?), take: i("Take")? == 1 })
        })
        .collect()
}

/// Клиент: рука знает свои точки, и их нет (`inputs` и `outputs` пусты).
pub(crate) fn client_no_targets(nbt: &Compound) -> bool {
    matches!(nbt.get(&SHOW_KEY.into()).and_then(|c| c.get("Points")), Some(Tag::List(l)) if l.is_empty())
}

fn points_tag(points: &[Point], p: IVec3) -> Tag {
    Tag::List(
        points
            .iter()
            .map(|pt| {
                let d = pt.pos - p;
                Tag::compound(vec![("X", Tag::Int(d.x)), ("Y", Tag::Int(d.y)), ("Z", Tag::Int(d.z)), ("Take", Tag::Int(pt.take as i32))])
            })
            .collect(),
    )
}

fn save_motion(host: &dyn Host, nbt: &mut Compound, p: IVec3, a: &mut Arm, previous: f32) -> bool {
    if !a.save {
        if previous == a.progress {
            return false;
        }
        if let Some(Tag::Compound(c)) = nbt.get_mut(&SAVE_KEY.into()) {
            c.insert("Progress".into(), Tag::Float(a.progress.to_bits()));
            return true;
        }
    }
    a.save = false;
    let mut c = Compound::new();
    c.insert("Goggles".into(),Tag::Byte(a.goggles as i8));
    c.insert("Phase".into(), Tag::Int(a.phase as i32));
    c.insert("Index".into(), Tag::Int(a.index));
    c.insert("Progress".into(), Tag::Float(a.progress.to_bits()));
    c.insert("Held".into(), Tag::Compound(a.held.as_ref().and_then(|s| s.to_nbt(&*host)).unwrap_or_default()));
    c.insert("Points".into(), points_tag(&a.points, p));
    nbt.insert(SAVE_KEY.into(), Tag::Compound(c));
    true
}

/// Тик руки в кинетической блок-сущности. Истина — данные изменились.
pub(crate) fn be_tick(host: &mut dyn ServerHost, dim: &str, level: LevelRef, p: IVec3, nbt: &mut Compound) -> bool {
    let key = (dim.to_owned(), p);
    let mut a = with(|m| m.remove(&key)).unwrap_or_default();
    let fresh = nbt.get(&SAVE_KEY.into()).is_none();
    if fresh && a.loaded {
        a = Arm::default();
    }
    if !a.loaded {
        load(&*host, nbt, p, &mut a);
        a.loaded = true;
        a.check_initialized_points = !a.points.is_empty();
        a.sync = true;
        a.save = true;
    }
    // The placement hook reserved this *specific* arm's points in the same BE.
    // Never borrow an owner's later, unrelated selection when a BE first ticks.
    let (removed_stage, configured) = take_staged(nbt, dim, p);
    if let Some(points) = configured {
        a.points = points;
        a.check_initialized_points = true;
        a.rest(Phase::SearchInputs);
        a.last_in = -1;
        a.last_out = -1;
    }
    // Upstream initializes the configured targets only once the surrounding
    // area is actually loaded. Never award for preview selections, unloaded
    // targets, or invalid states where a machine used to be.
    if a.check_initialized_points
        && ((p.x - 6).div_euclid(16)..=(p.x + 6).div_euclid(16)).all(|x| {
            ((p.z - 6).div_euclid(16)..=(p.z + 6).div_euclid(16))
                .all(|z| level.is_loaded(&*host, [x * 16, p.y, z * 16]))
        })
    {
        a.check_initialized_points = false;
        if !plot::in_area(p.x, p.z) {
            let points: Vec<_> = a.points.iter().filter(|pt| valid(&*host, level, pt)).collect();
            if points.iter().filter(|pt| !pt.take).count() >= 10 {
                crate::advancements::owned_event(&*host, level, nbt, crate::advancements::Builtin::ArmManyTargets);
            }
            if points.iter().any(|pt| kinetics::block_of(&state_at(&*host, level, pt.pos)) == crate::burner::BURNER) {
                crate::advancements::owned_event(&*host, level, nbt, crate::advancements::Builtin::ArmBlazeBurner);
            }
        }
    }
    let speed = mech::speed_at(dim, p);
    let mode = selection(&state_at(&*host, level, p));
    let previous = a.progress;
    if a.lazy_due() && a.ready_for_output() {
        search_destination(host, level, &mut a, mode);
    }
    let was = a.progress >= 1.0;
    a.progress = (a.progress + (speed.abs().min(256.0) / 1024.0) as f32).min(1.0);
    let reached = !was && a.progress >= 1.0;
    if a.progress >= 1.0 {
        let locked = level.has_neighbor_signal(&*host, p.to_array());
        match a.phase {
            Phase::MoveToInput => collect(host, level, p, &mut a),
            Phase::MoveToOutput => {
                let played_record = deposit(host, level, &mut a);
                if !plot::in_area(p.x, p.z) {
                    crate::advancements::owned_event(&*host, level, nbt, crate::advancements::Builtin::MechanicalArm);
                    if played_record {
                        crate::advancements::owned_event(&*host, level, nbt, crate::advancements::Builtin::MusicalArm);
                    }
                }
            }
            Phase::SearchInputs if !locked && speed != 0.0 => search_item(host, level, &mut a, mode),
            _ => {}
        }
        if reached && a.ready_for_output() {
            search_destination(host, level, &mut a, mode);
        }
    }
    let mut changed = removed_stage;
    changed |= save_motion(&*host, nbt, p, &mut a, previous);
    if a.sync {
        a.sync = false;
        let mut c = Compound::new();
        c.insert("Goggles".into(),Tag::Byte(a.goggles as i8));
        c.insert("Phase".into(), Tag::Int(a.phase as i32));
        c.insert("Index".into(), Tag::Int(a.index));
        c.insert("Progress".into(), Tag::Float(a.progress.to_bits()));
        c.insert("Since".into(), Tag::Long(level.game_time(&*host).unwrap_or(0)));
        // Send exactly the real held stack, as Create's HeldItem update does.
        // The SDK's item NBT carries runtime id, count and rendering components.
        c.insert("Held".into(), Tag::Compound(a.held.as_ref().and_then(|s| s.to_nbt(&*host)).unwrap_or_default()));
        c.insert("Points".into(), points_tag(&a.points, p));
        nbt.insert(SHOW_KEY.into(), Tag::Compound(c));
        host.block_entity_sync(p.to_array());
        changed = true;
    }
    with(|m| m.insert(key, a));
    changed
}

/// Сломана: что держит — выпадает.
pub(crate) fn on_destroyed(host: &mut dyn ServerHost, dim: &str, level: LevelRef, p: IVec3) {
    let Some(a) = with(|m| m.remove(&(dim.to_owned(), p))) else { return };
    if let Some(s) = a.held {
        let at = p.as_dvec3() + 0.5;
        let _ = level.spawn_item_with_motion(host, at.x, at.y, at.z, s, [0.0, 0.1, 0.0], 10);
    }
}

pub(crate) fn sweep(host: &dyn Host, dim: &str, level: LevelRef) {
    with(|m| m.retain(|(d, p), _| d != dim || kinetics::block_of(&state_at(host, level, *p)) == ARM));
}

pub(crate) fn wears_goggles(block: &str, item: &str) -> bool {
    block == ARM && item == "create:goggles"
}

fn equip_goggles(a: &mut Arm) -> bool {
    if a.goggles { return false; }
    a.goggles = true;
    a.save = true;
    a.sync = true;
    true
}

/// ПКМ по руке: отдать то, что держит (`ArmBlock.useItemOn`).
pub(crate) fn click(host: &mut dyn ServerHost, click: &mod_api::BlockClick<'_>) -> Option<InteractionResult> {
    let dim = click.dimension.key().id().to_owned();
    let pos = IVec3::from_array(click.pos);
    if click.stack.is_some_and(|s| wears_goggles(ARM, &s.item().id(&*host)))
        && with(|m| m.get_mut(&(dim.clone(),pos)).is_some_and(equip_goggles)) {
        return Some(InteractionResult::Success);
    }
    let held = with(|m| {
        let a = m.get_mut(&(dim.clone(), pos))?;
        let s = a.held.take()?;
        a.rest(Phase::SearchInputs);
        Some(s)
    })?;
    let player = host.player(click.player)?;
    if player.give_stack(host, held.clone()).is_err()
        && let Some(level) = level_of(&*host, &dim)
    {
        let at = pos.as_dvec3() + 0.5;
        let _ = level.spawn_item_with_motion(host, at.x, at.y + 0.5, at.z, held, [0.0, 0.1, 0.0], 10);
    }
    Some(InteractionResult::Success)
}

// ───────────────────────── выбор точек ─────────────────────────

mod selection_lifetime;
use selection_lifetime::{reserve_placement, take_staged};
pub(crate) use selection_lifetime::{client_tick_selection,server_tick_selection};
#[cfg(test)]
use selection_lifetime::pending_points;

/// The original cycles ordinary points between TAKE/DEPOSIT on RMB. DepositOnly
/// overrides cycleMode with a no-op; only an explicit LMB deselects either kind.
fn bind(points: &mut Vec<Point>, pos: IVec3, deposit_only: bool) -> bool {
    if let Some(point) = points.iter_mut().find(|point| point.pos == pos) {
        point.take = !deposit_only && !point.take;
        return point.take;
    }
    points.push(Point { pos, take: !deposit_only });
    !deposit_only
}

fn deselect(points: &mut Vec<Point>, pos: IVec3) -> bool {
    let Some(i) = points.iter().position(|point| point.pos == pos) else { return false };
    points.remove(i);
    true
}

fn forget_pending(map: &mut HashMap<u128, (String, Vec<Point>)>, owner: u128, dim: &str, pos: IVec3) -> bool {
    let Some((d, points)) = map.get_mut(&owner) else { return false };
    if d != dim || !deselect(points, pos) { return false; }
    if points.is_empty() { map.remove(&owner); }
    true
}

// Mutates only the authenticated sender's own *unplaced*, volatile list. It
// never creates a point or touches an existing arm, block, BE, or inventory.
// Handle synchronously in the ordered play payload callback, not after a future
// server tick: a subsequent real placement must not commit a deselected point.
pub(crate) fn forget_from_sender(h: &dyn Host, p: PlayerRef, msg: &createui::UiMsg) {
    if msg.body != 0 { return; }
    let Some(dim) = p.dimension(h).map(|id| id.to_string()) else { return };
    if msg.state != dim { return; }
    if let Some(map) = SELECTIONS.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        forget_pending(map, p.uuid(), &dim, msg.pos());
    }
}

pub(crate) fn leave_player(uuid: u128) {
    if let Some(map) = SELECTIONS.lock().unwrap_or_else(|e| e.into_inner()).as_mut() { map.remove(&uuid); }
}

fn click_text(host: &dyn Host, take: bool, block_id: &str) -> mod_api::Text {
    let base = if take { "create.mechanical_arm.extract_from" } else { "create.mechanical_arm.deposit_to" };
    let color = if take { "#7fcde0" } else { "#ddc166" };
    let style = |color: &str| {
        let mut style = mod_api::text::TextStyle::default();
        style.color = Some(color.into());
        style
    };
    let name = mod_api::Text::translate(crate::displaylink::block_name_key(host, block_id), vec![])
        .with_style(style("white"));
    mod_api::Text::translate(base, vec![name]).with_style(style(color))
}

/// ПКМ меняет режим, ЛКМ удаляет выбранную точку.
struct ArmItem;

#[mod_api::horizon_part]
impl ItemPart for ArmItem {
    fn on_block_placed_by(&self, host: &mut dyn ServerHost, e: &mut mod_api::OnBlockPlacedByEvent<'_>) {
        let Some(owner) = e.placer else { return };
        let Some(level) = owner.entity().level(&*host) else { return };
        if kinetics::block_of(&state_at(&*host, level, IVec3::from_array(e.pos))) != ARM {
            return;
        }
        if let Some(be) = host.block_entity(level, e.pos) {
            let Some(dim)=level.dimension().id(&*host) else { return };
            reserve_placement(host,owner,&dim,IVec3::from_array(e.pos),|h,data| {
                // Ok(false) may also mean this carrier does not store the keys.
                // A refused or stale write cannot consume an unplaced selection.
                be.merge_data(h,data.clone()).is_ok() && be.data(h).is_some_and(|actual|
                    data.iter().all(|(key,value)| actual.get(key)==Some(value)))
            });
        }
    }

    fn use_on(&self, host: HostSide, e: &mut UseOnEvent<'_>) -> Option<InteractionResult> {
        if e.hand != mod_api::Hand::Main { return None; }
        match host {
            HostSide::Client(h) => {
                let player = h.local_player()?;
                if player.is_spectator(&*h) != Some(false) { return None; }
                let level = player.entity().level(&*h)?;
                let s = level.block_state(&*h, e.pos).and_then(|b| h.block_state_string(b))?;
                let mut g = CLIENT_POINTS.lock().unwrap_or_else(|e| e.into_inner());
                let Some((deposit_only, ..)) = point_at(&*h, level, IVec3::from_array(e.pos), &s) else {
                    // Ставят руку: выбор уходит ей (как на сервере).
                    g.clear();
                    return None;
                };
                let pos = IVec3::from_array(e.pos);
                bind(&mut g, pos, deposit_only);
                Some(InteractionResult::Success)
            }
            HostSide::Server(h) => {
                let player = h.player(e.player)?;
                if player.is_spectator(&*h) != Some(false) { return None; }
                let level = player.entity().level(&*h)?;
                let dim = level.dimension().id(&*h)?;
                let pos = IVec3::from_array(e.pos);
                let s = state_at(&*h, level, pos);
                let (deposit_only, ..) = point_at(&*h, level, pos, &s)?;
                let take = {
                    let mut g = SELECTIONS.lock().unwrap_or_else(|e| e.into_inner());
                    let entry = g.get_or_insert_with(HashMap::new).entry(e.player).or_insert_with(|| (dim.clone(), Vec::new()));
                    if entry.0 != dim { *entry = (dim, Vec::new()); }
                    bind(&mut entry.1, pos, deposit_only)
                };
                let text = click_text(&*h, take, kinetics::block_of(&s));
                let _ = player.action_bar(h, text);
                Some(InteractionResult::SuccessServer)
            }
        }
    }
}

/// Клиент: точки, выбранные игроком (для подсветки, `ArmInteractionPointHandler.tick`).
static CLIENT_POINTS: Mutex<Vec<Point>> = Mutex::new(Vec::new());

// Prevent a held continuation of the *same* accepted attack from immediately
// mining the newly deselected block. A fresh press on it stays vanilla.
static LAST_REMOVAL: Mutex<Option<(LevelRef, IVec3)>> = Mutex::new(None);

pub(crate) fn clear_client_selection() {
    CLIENT_POINTS.lock().unwrap_or_else(|e| e.into_inner()).clear();
    *LAST_REMOVAL.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

pub(crate) fn client_deselect(h: &mut dyn ClientHost, e: &mod_api::InteractionKeyMappingTriggeredEvent) -> bool {
    if e.key != mod_api::InteractionKey::Attack || e.hand != mod_api::Hand::Main {return false;}
    let press = e.attempt == mod_api::InteractionAttempt::Press;
    if press { *LAST_REMOVAL.lock().unwrap_or_else(|e| e.into_inner()) = None; }
    let Some(p) = h.local_player() else {return false};
    if p.is_spectator(&*h) != Some(false) || h.camera_entity() != Some(p.entity())
        || !LivingRef::new(p.entity()).hand_item(&*h, mod_api::Hand::Main).is_some_and(|s| s.item().id(&*h) == ARM) {
        return false;
    }
    let Some(level) = p.entity().level(&*h) else {return false};
    let Some(mod_api::CrosshairTarget::Block { pos, .. }) = h.crosshair_target() else {return false};
    let pos = IVec3::new(pos.x,pos.y,pos.z);
    if !press {return *LAST_REMOVAL.lock().unwrap_or_else(|e| e.into_inner()) == Some((level,pos));}
    if !CLIENT_POINTS.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|pt| pt.pos == pos) {return false;}
    // Fail closed on a selected target. A missing / rejected transport cannot
    // leak through to mining, silently remove a local point, or touch the world.
    *LAST_REMOVAL.lock().unwrap_or_else(|e| e.into_inner()) = Some((level,pos));
    if let Some(tx) = createui::TO_SERVER_UI.get() && let Some(dim) = level.dimension().id(&*h) {
        let mut m = createui::UiMsg::at(createui::UI_ARM_DESELECT, pos);
        m.state = dim;
        if tx.send(h,&m).is_ok() { deselect(&mut CLIENT_POINTS.lock().unwrap_or_else(|e| e.into_inner()),pos); }
    }
    true
}

/// Read-only arm preview: original uses the held arm, or a wrench aimed
/// at an existing arm. Never modify the click selection from the renderer.
pub(crate) fn outlined_points(
    h: &dyn ClientHost, level: LevelRef,
) -> (Option<IVec3>, Vec<(IVec3, bool)>) {
    let Some(p) = h.local_player() else { return (None, Vec::new()) };
    let held = LivingRef::new(p.entity()).hand_item(h, mod_api::Hand::Main);
    let Some(item) = held.as_ref().map(|s| s.item().id(h)) else { return (None, Vec::new()) };
    let (arm, points) = if item == ARM {
        (None, CLIENT_POINTS.lock().unwrap_or_else(|e| e.into_inner()).clone())
    } else if item == "create:wrench"
        && let Some(mod_api::CrosshairTarget::Block { pos, state, .. }) = h.crosshair_target()
        && h.block_state_string(state).is_some_and(|s| kinetics::block_of(&s) == ARM)
    {
        let at = IVec3::new(pos.x, pos.y, pos.z);
        let points = h.block_entity(level, at.to_array()).and_then(|e| e.data(h))
            .and_then(|d| {
                let Tag::Compound(data) = d.get(&SHOW_KEY.into()).or_else(|| d.get(&SAVE_KEY.into()))? else {
                    return None;
                };
                Some(points_from(data, at))
            }).unwrap_or_default();
        (Some(at), points)
    } else {
        return (None, Vec::new());
    };
    let points = points.into_iter()
        .filter(|p| level.is_loaded(h, p.pos.to_array()) && valid(h, level, p))
        .map(|p| (p.pos, p.take)).collect();
    (arm, points)
}

// ───────────────────────── углы ─────────────────────────

#[derive(Clone, Copy, Debug, PartialEq)]
struct Angles {
    base: f32,
    lower: f32,
    upper: f32,
    head: f32,
}

const NO_TARGET: Angles = Angles { base: 0.0, lower: 135.0, upper: 45.0, head: 0.0 };

fn rot_x(v: DVec3, deg: f64) -> DVec3 {
    let (s, c) = deg.to_radians().sin_cos();
    DVec3::new(v.x, v.y * c - v.z * s, v.y * s + v.z * c)
}

fn rot_y(v: DVec3, deg: f64) -> DVec3 {
    let (s, c) = deg.to_radians().sin_cos();
    DVec3::new(v.x * c + v.z * s, v.y, -v.x * s + v.z * c)
}

/// `ArmAngleTarget`: углы звеньев, чтобы клешня (смотрит вниз) дотянулась до `target`.
fn angles(arm: IVec3, target: DVec3, claw_facing: DVec3, ceiling: bool) -> Angles {
    let origin = arm.as_dvec3() + 0.5 + DVec3::new(0.0, if ceiling { -6.0 / 16.0 } else { 6.0 / 16.0 }, 0.0);
    let claw = target;
    let t = target - claw_facing * 0.5;
    let mut diff = t - origin;
    let horizontal = DVec3::new(diff.x, 0.0, diff.z).length();
    let mut base = diff.x.atan2(diff.z).to_degrees() + 180.0;
    if ceiling {
        diff.y = -diff.y;
        base = 180.0 - base;
    }
    let alpha_offset = diff.y.atan2(horizontal).to_degrees();
    let (a, b) = (14.0 / 16.0, 15.0 / 16.0);
    let len = (diff.y * diff.y + horizontal * horizontal).sqrt().clamp(1.0 / 8.0, a + b);
    let mut alpha = ((-b * b + a * a + len * len) / (2.0 * a * len)).acos().to_degrees() + alpha_offset;
    let mut beta = ((-len * len + a * a + b * b) / (2.0 * b * a)).acos().to_degrees();
    if alpha.is_nan() {
        alpha = 0.0;
    }
    if beta.is_nan() {
        beta = 0.0;
    }
    let mut head = rot_x(DVec3::new(0.0, b, 0.0), beta + 180.0);
    head = rot_x(head + DVec3::new(0.0, a, 0.0), alpha - 90.0);
    head = rot_y(head, base);
    head = rot_x(head, if ceiling { 180.0 } else { 0.0 });
    head += origin;
    let mut hd = claw - head;
    if ceiling {
        hd.y = -hd.y;
    }
    let hh = DVec3::new(hd.x, 0.0, hd.z).length();
    let head_angle = alpha + beta + 135.0 - hd.y.atan2(hh).to_degrees();
    Angles { base: base as f32, lower: alpha as f32, upper: beta as f32, head: -head_angle as f32 }
}

fn angle_lerp(t: f32, a: f32, b: f32) -> f32 {
    let d = (b - a + 180.0).rem_euclid(360.0) - 180.0;
    a + t * d
}

/// Клиент: прошлая цель руки (для перехода «назад к покою — к новой точке»).
struct Seen {
    key: (i32, i32),
    prev: Angles,
    prev_base: f32,
    current: Option<Angles>,
}

static SEEN: LazyLock<Mutex<HashMap<IVec3, Seen>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

pub(crate) fn update_tag(nbt: &Compound) -> Option<(String, Tag)> {
    nbt.get(&SHOW_KEY.into()).map(|t| (SHOW_KEY.to_owned(), t.clone()))
}

/// `ArmRenderer`: шестерня, основание, плечо, локоть, клешня и то, что в ней.
pub(crate) fn render(host: &dyn ClientHost, draw: &mut dyn BlockEntityDrawContext, nbt: &Compound, state: &str, pos: IVec3, speed: f32) {
    let ceiling = kinetics::prop(state, "ceiling") == Some("true");
    crate::create::spin(draw, [0.0, 1.0, 0.0], [0.5; 3], speed * 0.3, kinetics::phase(kinetics::Kind::Cog, 1, pos));
    create::draw_model(draw, PARTS[6], &if ceiling { vec![(0, 180.0)] } else { Vec::new() }, None);
    draw.still();
    let c = match nbt.get(&SHOW_KEY.into()) {
        Some(Tag::Compound(c)) => Some(c),
        _ => None,
    };
    let int = |k: &str| match c.and_then(|c| c.get(&k.into())) {
        Some(Tag::Int(v)) => *v,
        _ => 0,
    };
    let (phase, index) = (int("Phase"), c.map_or(-1, |_| int("Index")));
    let points = c.map(|c| points_from(c, pos)).unwrap_or_default();
    let target_of = |phase: i32, index: i32| -> Option<Angles> {
        let list: Vec<&Point> = match phase {
            1 => points.iter().filter(|p| p.take).collect(),
            3 => points.iter().filter(|p| !p.take).collect(),
            _ => return None,
        };
        let pt = list.get(usize::try_from(index).ok()?)?;
        let level = host.local_player().and_then(|p| p.entity().level(host))?;
        let s = crate::transport::state_at(host, level, pt.pos);
        let (_, off, claw) = point_kind(&s)?;
        Some(angles(pos, pt.pos.as_dvec3() + off, claw, ceiling))
    };
    let target = target_of(phase, index);
    let (prev, prev_base) = {
        let mut g = SEEN.lock().unwrap_or_else(|e| e.into_inner());
        if g.len() > 4096 {
            g.clear();
        }
        let seen = g.entry(pos).or_insert(Seen { key: (phase, index), prev: NO_TARGET, prev_base: 0.0, current: target });
        if seen.key != (phase, index) {
            let old = seen.current;
            seen.prev = old.unwrap_or(NO_TARGET);
            if let Some(o) = old {
                seen.prev_base = o.base;
            }
            seen.key = (phase, index);
        }
        seen.current = target;
        (seen.prev, seen.prev_base)
    };
    // Ход: от присланного, дальше сам со скоростью вала.
    let p0 = match c.and_then(|c| c.get(&"Progress".into())) {
        Some(Tag::Float(b)) => f32::from_bits(*b),
        _ => 1.0,
    };
    let since = match c.and_then(|c| c.get(&"Since".into())) {
        Some(Tag::Long(v)) => *v as f32,
        _ => 0.0,
    };
    let now = crate::create::game_time(&*draw) as f32 + draw.partial();
    let progress = (p0 + (now - since).max(0.0) * speed.abs().min(256.0) / 1024.0).clamp(0.0, 1.0);
    let base = angle_lerp(progress, prev_base, target.map_or(prev_base, |t| t.base));
    let (from, to) = if progress < 0.5 { (prev, NO_TARGET) } else { (NO_TARGET, target.unwrap_or(NO_TARGET)) };
    let p2 = if progress >= 1.0 { 1.0 } else { (progress % 0.5) * 2.0 };
    let lower = from.lower + (to.lower - from.lower) * p2;
    let upper = from.upper + (to.upper - from.upper) * p2;
    let head = angle_lerp(p2, from.head % 360.0, to.head % 360.0);
    let stack = match c.and_then(|c| c.get(&"Held".into())) {
        Some(Tag::Compound(cargo)) => ItemStack::from_nbt(host, cargo),
        // A saved old display record is only a visual fallback until server resync.
        Some(Tag::String(id)) => Identifier::parse(&id.to_string_lossy()).ok()
            .and_then(|id| host.item_key(&id))
            .and_then(|key| ItemStack::new(key, 1)),
        _ => None,
    };
    let block_item = stack.as_ref().is_some_and(|s| {
        let key = s.item();
        crate::beltinv::item_is_3d(host, &key.id(host), key)
    });

    let x = [1.0, 0.0, 0.0];
    let y = [0.0, 1.0, 0.0];
    draw.push();
    draw.translate([0.5, 0.5, 0.5]);
    if ceiling {
        draw.rotate_about(x, 180.0, [0.0; 3]);
    }
    draw.translate([0.0, 4.0 / 16.0, 0.0]);
    draw.rotate_about(y, base, [0.0; 3]);
    create::draw_model(draw, PARTS[0], &[], None);
    draw.translate([0.0, 2.0 / 16.0, 0.0]);
    draw.rotate_about(x, lower, [0.0; 3]);
    create::draw_model(draw, PARTS[1], &[], None);
    draw.translate([0.0, 0.0, -14.0 / 16.0]);
    draw.rotate_about(x, upper - 180.0, [0.0; 3]);
    create::draw_model(draw, PARTS[2], &[], None);
    draw.translate([0.0, 0.0, -15.0 / 16.0]);
    draw.rotate_about(x, head - 45.0, [0.0; 3]);
    let goggles = matches!(c.and_then(|c|c.get(&"Goggles".into())),Some(Tag::Byte(1)));
    draw.push();
    if goggles && ceiling { draw.rotate_about([0.,0.,1.],180.,[0.;3]); }
    create::draw_model(draw, if goggles { "create:block/mechanical_arm/claw_base_goggles" } else { PARTS[3] }, &[], None);
    draw.pop();
    for flip in [1.0f32, -1.0] {
        let open = match &stack {
            Some(_) if block_item => 3.0 / 16.0,
            Some(_) => 5.0 / 64.0,
            None => 1.0 / 16.0,
        };
        draw.push();
        draw.translate([0.0, -flip * open, -6.0 / 16.0]);
        create::draw_model(draw, if flip > 0.0 { PARTS[4] } else { PARTS[5] }, &[], None);
        draw.pop();
    }
    if let Some(s) = &stack {
        draw.rotate_about(x, 90.0, [0.0; 3]);
        draw.translate([0.0, if block_item { -9.0 / 16.0 } else { -10.0 / 16.0 }, 0.0]);
        let k = if block_item { 0.5 } else { 0.625 };
        draw.scale([k; 3]);
        draw.item(s, mod_api::ItemDisplayContext::Fixed, None, 0);
    }
    draw.pop();
}

pub(crate) fn register(r: &mut dyn Registrar) {
    let item = r.item_key(ARM);
    r.item_part(item, ArmItem);
}

#[cfg(test)]
mod arm_binding_tests {
    use super::*;

    #[test]
    fn third_and_fourth_use_repeat_take_and_deposit_with_same_stable_point_order() {
        let depot = IVec3::new(9,10,-3);
        let chute = IVec3::new(8,10,-2);
        let mut client = Vec::new();
        let mut server = Vec::new();
        for (pos, expected) in [(depot,true), (chute,true), (depot,false), (depot,true), (depot,false)] {
            assert_eq!(bind(&mut client,pos,false), expected);
            assert_eq!(bind(&mut server,pos,false), expected);
            assert_eq!(client,server);
        }
        assert_eq!(client,[Point{pos:depot,take:false}, Point{pos:chute,take:true}]);
    }

    #[test]
    fn deposit_only_keeps_its_gold_outline_until_explicit_attack() {
        let funnel = IVec3::new(4,3,2);
        let (only, ..) = point_kind("create:brass_funnel[facing=south,powered=false]").unwrap();
        assert!(only);
        let mut points = Vec::new();
        for _ in 0..4 {
            assert!(!bind(&mut points,funnel,only));
            assert_eq!(points,[Point{pos:funnel,take:false}]);
        }
        assert!(!deselect(&mut points, IVec3::ZERO));
        assert!(deselect(&mut points,funnel));
        assert!(!deselect(&mut points,funnel));
        assert!(points.is_empty());
    }

    #[test]
    fn typed_sender_erase_precedes_real_range_filter_and_persisted_relative_points() {
        use mod_api::testing::FakeHost;
        use mod_api::prelude::PlayersHost;
        let mut h = FakeHost::new();
        let level = h.level.level();
        let owner = 0x41524d00000023;
        let peer = owner + 1;
        h.players.join(owner, 17, level);
        h.players.join(peer, 18, level);
        let player = h.player(owner).unwrap();
        let dim = player.dimension(&h).unwrap().to_string();
        let arm = IVec3::new(12,15,9);
        let depot = arm + IVec3::X;
        let chute = arm + IVec3::Z;
        let far = arm + 5 * IVec3::X;
        let initial = vec![Point{pos:depot,take:true},Point{pos:chute,take:false},Point{pos:far,take:false}];
        {
            let mut g = SELECTIONS.lock().unwrap();
            let all = g.get_or_insert_with(HashMap::new);
            all.insert(owner,(dim.clone(),initial.clone()));
            all.insert(peer,(dim.clone(),initial.clone()));
        }
        let mut m = createui::UiMsg::at(createui::UI_ARM_DESELECT, chute);
        m.state = "minecraft:the_nether".into();
        forget_from_sender(&h,player,&m);
        m.state = dim.clone(); m.body = 4;
        forget_from_sender(&h,player,&m);
        assert_eq!(SELECTIONS.lock().unwrap().as_ref().unwrap()[&owner].1,initial);
        m.body = 0;
        forget_from_sender(&h,player,&m);
        forget_from_sender(&h,player,&m);
        let mounted = pending_points(&mut h,&dim,arm,owner).unwrap();
        assert_eq!(mounted,[Point{pos:depot,take:true}]);
        let mut payload = Compound::new();
        payload.insert("Points".into(),points_tag(&mounted,arm));
        assert_eq!(points_from(&payload,arm),mounted);
        assert!(pending_points(&mut h,&dim,arm,owner).is_none());
        let expected = mod_api::Text::translate("create.mechanical_arm.points_outside_range",vec![mod_api::Text::literal("1")]);
        let bar = &h.players.get(owner).unwrap().action_bar;
        assert_eq!(bar.len(),1);
        assert_eq!(bar[0].content, expected.content);
        assert_eq!(bar[0].style.color.as_deref(),Some("red"));
        assert_eq!(SELECTIONS.lock().unwrap().as_ref().unwrap()[&peer].1,initial);
        leave_player(peer);
    }

    #[test]
    fn accepted_attack_only_forgets_sender_dimension_and_target_no_placed_arm_or_other_pending_writes() {
        let depot = IVec3::new(9,10,-3);
        let chute = IVec3::new(8,10,-2);
        let dim = "minecraft:overworld";
        let a = Point{pos:depot,take:true};
        let b = Point{pos:chute,take:false};
        let initial = vec![a,b];
        let mut owners = HashMap::from([(11,(dim.to_owned(), initial.clone())),(12,(dim.to_owned(), initial.clone()))]);
        let before = owners.clone();
        assert!(!forget_pending(&mut owners,13,dim,depot));
        assert!(!forget_pending(&mut owners,11,"minecraft:the_nether",depot));
        assert!(!forget_pending(&mut owners,11,dim,IVec3::ZERO));
        assert_eq!(before,owners);
        assert!(forget_pending(&mut owners,11,dim,chute));
        assert!(!forget_pending(&mut owners,11,dim,chute));
        assert_eq!(owners[&11].1,[a]);
        assert_eq!(owners[&12].1,initial);
        assert!(forget_pending(&mut owners,11,dim,depot));
        assert!(!owners.contains_key(&11));
        assert_eq!(owners[&12].1,initial);
    }
}

#[test]
fn goggles_consume_first_interaction_only() {
    let mut arm=Arm::default();
    assert!(equip_goggles(&mut arm));
    assert!(arm.save && arm.sync && arm.goggles);
    assert!(!equip_goggles(&mut arm));
}

#[cfg(test)]
#[test]
fn arm_waits_for_return_and_checks_outputs_on_create_schedule() {
    let mut a = Arm::default();
    a.rest(Phase::SearchOutputs);
    assert!(a.lazy_due());
    assert!(!a.ready_for_output());
    a.progress = 0.499;
    assert!(!a.ready_for_output());
    a.progress = 0.5;
    assert!(a.ready_for_output());
    for _ in 0..10 {
        assert!(!a.lazy_due());
    }
    assert!(a.lazy_due());
    a.select(false, 0);
    a.progress = 1.0;
    assert!(!a.ready_for_output());
}

#[cfg(test)]
#[test]
fn arm_persists_partial_motion_without_replacing_held_stack() {
    use mod_api::{testing::FakeHost, prelude::ItemsHost};
    mod_api::__private::part_tests::game_thread();
    let _scope = mod_api::__private::PhaseOwner::scope(mod_api::__private::ModPhase::World);
    let mut h = FakeHost::new();
    let id = mod_api::Identifier::parse("minecraft:diamond").unwrap();
    h.registries.resolve_items([id.clone()]).unwrap();
    let mut stack = ItemStack::new(h.item_key(&id).unwrap(), 7).unwrap();
    crate::package::set_component(&mut stack, "minecraft:custom_name", Some(Tag::String("cargo".into())));
    let p = IVec3::new(2, 6, -1);
    let mut a = Arm::default();
    a.points.push(Point { pos: p + IVec3::X, take: false });
    a.held = Some(stack.clone());
    a.select(false, 0);
    let mut data = Compound::new();
    assert!(save_motion(&h, &mut data, p, &mut a, 0.0));
    a.progress = 0.375;
    assert!(save_motion(&h, &mut data, p, &mut a, 0.0));
    assert!(!save_motion(&h, &mut data, p, &mut a, 0.375));
    let mut restored = Arm::default();
    load(&h, &data, p, &mut restored);
    assert_eq!(restored.progress, 0.375);
    assert_eq!(restored.phase, Phase::MoveToOutput);
    assert_eq!(restored.index, 0);
    assert_eq!(restored.points, a.points);
    assert_eq!(restored.held.unwrap().to_nbt(&h), stack.to_nbt(&h));
}

#[test]
fn points_match_create_types() {
    for no in [
        "minecraft:chest[facing=north]", "minecraft:barrel[facing=up,open=false]", "minecraft:hopper[enabled=true,facing=down]",
        "create:item_vault[axis=x,large=false]", "minecraft:red_shulker_box[facing=up]", "create:mechanical_saw[facing=north]",
        "create:belt[facing=north,slope=vertical]", "create:brass_funnel[extracting=true,facing=up,powered=false]",
        "create:brass_belt_funnel[facing=north,powered=false,shape=pushing]",
    ] {
        assert!(point_kind(no).is_none(), "{no}");
    }
    for (yes, only) in [
        ("create:packager[facing=north]", false), ("create:repackager[facing=north]", false), ("create:track_station", false),
        ("minecraft:composter[level=0]", false), ("minecraft:campfire[lit=true]", true), ("minecraft:soul_campfire[lit=true]", true),
        ("minecraft:respawn_anchor[charges=0]", true), ("create:belt[facing=north,slope=horizontal]", false),
    ] {
        assert_eq!(point_kind(yes).map(|k| k.0), Some(only), "{yes}");
    }
    let (_, at, claw) = point_kind("create:deployer[facing=down]").unwrap();
    assert_eq!((at, claw), (DVec3::new(0.5, 1.15, 0.5), DVec3::Y));
}

#[test]
fn campfire_takes_the_first_free_slot() {
    let food = |id: &str| {
        let mut c = Compound::new();
        c.insert("id".into(), Tag::String(id.into()));
        c
    };
    let mut data = campfire_with(&Compound::new(), food("minecraft:beef"), 600).unwrap();
    data.insert("CookingTimes".into(), Tag::IntArray(vec![40, 7, 0, 0]));
    let data = campfire_with(&data, food("minecraft:cod"), 500).unwrap();
    assert_eq!(data.get(&"CookingTimes".into()), Some(&Tag::IntArray(vec![40, 0, 0, 0])));
    assert_eq!(data.get(&"CookingTotalTimes".into()), Some(&Tag::IntArray(vec![600, 500, 0, 0])));
    let data = campfire_with(&data, food("minecraft:cod"), 500).unwrap();
    let data = campfire_with(&data, food("minecraft:cod"), 500).unwrap();
    assert!(campfire_with(&data, food("minecraft:cod"), 500).is_none());
}

#[test]
fn selection_modes_scan_like_original() {
    use Selection::*;
    assert_eq!(scan(RoundRobin, -1, 4), 0..4);
    assert_eq!(scan(RoundRobin, 1, 4), 2..4);
    assert_eq!(scan(Forced, 1, 4), 2..3);
    assert_eq!(scan(Forced, 3, 4), 4..4);
    assert_eq!(scan(PreferFirst, 2, 4), 0..4);
    assert_eq!(selection("create:mechanical_arm[ceiling=false,mode=prefer_first]"), PreferFirst);
}
