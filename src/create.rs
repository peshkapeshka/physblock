//! Create (MIT) — AllBlocks, MechanicalCrafterRenderer, MechanicalCrafterBlock.
//! Create (MIT) — RollerBlock, RollerBlockEntity, RollerRenderer.
//! Create (MIT) — SequencedGearshiftBlock, SequencedGearshiftBlockEntity, SplitShaftVisual, SplitShaftRenderer, ConfigureSequencedGearshiftPacket.
//! Create (MIT) — HosePulleyBlock, HosePulleyBlockEntity, HosePulleyFluidHandler, HosePulleyRenderer.
//! Create (MIT) — AllBlocks, AllBlockEntityTypes (Steam Whistle).
//! Create (MIT) — SteamEngineBlock, PoweredShaftBlock, PoweredShaftBlockEntity.
//! Create (MIT) — ThresholdSwitchScreen, RedstoneRequesterBlock, TableClothFilteringBehaviour.
//! Блоки Create, Create Simulated и Create Aeronautics: валы, шестерни, творческий мотор,
//! пропеллеры, физический сборщик и медовый клей.
//!
//! Модели и текстуры этих блоков берутся из jar-файлов модов (horizon-mod.toml, `[[jar]]`),
//! описания блоков — в data/<мод>/horizon/. Здесь их поведение:
//!  * кинетика (src/kinetics.rs): блок-сущности отзываются каждый тик, сервер считает сети и
//!    рассылает скорости; блоки мира рисует их блок-сущность, блоки тел — display-сущность
//!    (миксин `kin_display`);
//!  * творческий мотор: скорость ставится доской настройки (src/createui.rs);
//!  * пропеллер: тянет тело, на котором стоит, вдоль того, куда смотрит; Shift+ПКМ —
//!    развернуть тягу;
//!  * медовый клей: области выделяет клиент (src/createui.rs), здесь они хранятся
//!    marker-сущностями и рассылаются игрокам;
//!  * физический сборщик: дотянутая ручка — всё в склеенных областях, где он стоит,
//!    становится одним телом; ручка сборщика на теле — тело возвращается в мир блоками.
//!
//! Действия игроков приходят пакетом `physblock:create_ui` и проверяются здесь: держит ли
//! игрок нужный блок, близко ли он, свободно ли место.

use super::*;
use createui::{GlueMsg, NetGlue, UiMsg};
use kinetics::{Kind, KineticMsg};
use mod_api::{
    BlockEntityPart, BlockEntityRenderBoundingBoxEvent, BlockEntitySubmitEvent, BlockEntityTickEvent, BlockEntityTickReply,
    BlockEntityTicksEvent, BlockPart, InteractionResult, ModelRef, UseWithoutItemEvent,
};

pub const KINETIC_BLOCKS: [&str; 79] = [
    crate::backtank::COPPER,
    crate::backtank::NETHERITE,
    crate::crafter::ID,
    crate::roller::ID,
    crate::engine::POWERED,
    "create:display_board",
    "create:chain_conveyor",
    "offroad:wheel_mount",
    "simulated:rope_winch",
    "create:mechanical_arm",
    "create:weighted_ejector",
    "create:mechanical_mixer",
    "create:millstone",
    "create:crushing_wheel",
    "create:mechanical_harvester",
    "create:mechanical_plough",
    "create:cuckoo_clock",
    crate::mysterious_clock::ID,
    "create:mechanical_drill",
    "create:mechanical_saw",
    "create:elevator_pulley",
    "create:gantry_shaft",
    "create:gantry_carriage",
    "create:clockwork_bearing",
    "create:mechanical_piston",
    "create:sticky_mechanical_piston",
    "create:rope_pulley",
    "create:mechanical_bearing",
    "create:windmill_bearing",
    "create:andesite_encased_shaft",
    "create:brass_encased_shaft",
    "create:gearshift",
    crate::sequencer::BLOCK,
    "create:clutch",
    "create:turntable",
    "create:speedometer",
    "create:stressometer",
    "create:andesite_encased_cogwheel",
    "create:brass_encased_cogwheel",
    "create:andesite_encased_large_cogwheel",
    "create:brass_encased_large_cogwheel",
    "create:rotation_speed_controller",
    "create:flywheel",
    crate::fluids::HOSE,
    "create:mechanical_pump",
    "create:hand_crank",
    "create:copper_valve_handle",
    "create:white_valve_handle",
    "create:orange_valve_handle",
    "create:magenta_valve_handle",
    "create:light_blue_valve_handle",
    "create:yellow_valve_handle",
    "create:lime_valve_handle",
    "create:pink_valve_handle",
    "create:gray_valve_handle",
    "create:light_gray_valve_handle",
    "create:cyan_valve_handle",
    "create:purple_valve_handle",
    "create:blue_valve_handle",
    "create:brown_valve_handle",
    "create:green_valve_handle",
    "create:red_valve_handle",
    "create:black_valve_handle",
    "create:fluid_valve",
    "create:encased_chain_drive",
    "create:adjustable_chain_gearshift",
    "create:water_wheel",
    "create:large_water_wheel",
    "create:mechanical_press",
    "create:shaft",
    crate::girders::ENCASED,
    "create:gearbox",
    "create:encased_fan",
    "create:belt",
    "create:cogwheel",
    "create:large_cogwheel",
    "create:creative_motor",
    "aeronautics:wooden_propeller",
    "aeronautics:andesite_propeller",
];

pub(crate) fn register(r: &mut dyn Registrar) {
    crate::ponder::register(r);
    crate::layered_ore::register(r);
    crate::scaffold::register(r);
    crate::decor::register(r);
    crate::brackets::register(r);
    crate::girders::register(r);
    crate::rose_lamp::register(r);
    crate::mysterious_clock::register(r);
    crate::create_bells::register(r);
    crate::mounted::register(r);
    crate::advancements::register(r);
    crate::copycats::register(r);
    crate::materials::register(r);
    crate::sequencer::register(r);
    crate::crafter::register(r);
    crate::roller::register(r);
    let kinetic = r.block_entity_type("create:kinetic").blocks(&KINETIC_BLOCKS).build();
    if let Err(e) = r.block_entity_part(&kinetic, Kinetic) {
        eprintln!("physblock: часть кинетических блоков не подключена: {e:?}");
    }
    let lever = r.block_entity_type("simulated:physics_assembler").blocks(&[kinetics::ASSEMBLER]).build();
    // Часть блок-сущности сама цепляется и к блоку (клики по сборщику — тоже в ней).
    if let Err(e) = r.block_entity_part(&lever, crate::assembler::Assembler) {
        eprintln!("physblock: ручка сборщика не подключена: {e:?}");
    }
    // Сегменты ремня — контейнер для воронок (`ItemHandlerBeltSegment`).
    let belt = r.block_key("create:belt");
    r.block_container(&belt, beltinv::container());
    let structure = r.block_key("create:water_wheel_structure");
    r.block_part(structure, WheelStructure);
    bearing::register(r);
    crate::rope::register(r);
    crate::wheel::register(r);
    contraption::register(r);
    elevator::register(r);
    cart::register(r);
    mech::register(r);
    crate::logistics::register(r);
    crate::fx::register(r);
    crate::transport::register(r);
    crate::tunnel::register(r);
    crate::hatch::register(r);
    crate::detector::register(r);
    crate::placard::register(r);
    crate::requester::register(r);
    crate::shop::register(r);
    crate::creative::register(r);
    crate::factory::register(r);
    crate::nixie::register(r);
    crate::controller::register(r);
    crate::lectern::register(r);
    crate::burner::register(r);
    crate::engine::register(r);
    crate::whistle::register(r);
    crate::railway::register(r);
    crate::railway::operations::register(r);
    crate::sliding_doors::register(r);
    crate::sticker::register(r);
    crate::super_glue::register(r);
    crate::bigwheel::register(r);
    crate::controls::register(r);
    crate::sandpaper::register(r);
    crate::cardboard_sword::register(r);
    crate::tree_fertilizer::register(r);
    crate::extendo::register(r);
    crate::potato::register(r);
    crate::api::airflow::register(r);
    crate::backtank::register(r);
    crate::clipboard::register(r);
    crate::toolbox::register(r);
    crate::schematics::register(r);
    crate::blueprint::register(r);
    crate::worldshaper::register(r);
    crate::diving::register(r);
    crate::displaylink::register(r);
    crate::deployer::register(r);
    crate::fluids::register(r);
    crate::pipes::register(r);
    crate::pfi::register(r);
    crate::sawing::register(r);
    crate::vault::register(r);
    crate::redlink::register(r);
    crate::redstone::register(r);
    crate::filters::register(r);
    crate::chainconv::register(r);
    crate::processing::register(r);
    crate::crushing::register(r);
    crate::ejector::register(r);
    crate::arm::register(r);
}

/// `CreateLang.translate(key, args).style(..).sendStatus(player)`: строка над хотбаром.
pub(crate) fn status(host: &mut dyn ServerHost, player: u128, key: &str, args: Vec<mod_api::Text>, color: Option<&str>) {
    let Some(p) = host.player(player) else { return };
    let _ = p.action_bar(host, status_text(key, args, color));
}

pub(crate) fn status_text(key: &str, args: Vec<mod_api::Text>, color: Option<&str>) -> mod_api::Text {
    let mut style = mod_api::text::TextStyle::default();
    style.color = color.map(Into::into);
    mod_api::Text::translate(format!("create.{key}"), args).with_style(style)
}

pub(crate) fn tell_pub(host: &mut dyn ServerHost, player: u128, text: &str) {
    tell(host, player, text);
}

pub(crate) fn set_state_pub(host: &mut dyn ServerHost, dim: &str, pos: [i32; 3], state: &str) -> bool {
    set_state(host, dim, pos, state)
}

pub(crate) fn uuid_text(u: u128) -> String {
    format!(
        "{:08x}-{:04x}-{:04x}-{:04x}-{:012x}",
        (u >> 96) as u32,
        ((u >> 80) & 0xffff) as u16,
        ((u >> 64) & 0xffff) as u16,
        ((u >> 48) & 0xffff) as u16,
        u & 0xffff_ffff_ffff
    )
}

/// Сообщение игроку над панелью предметов.
fn tell(host: &mut dyn ServerHost, player: u128, text: &str) {
    let text = text.replace('\\', "\\\\").replace('"', "\\\"");
    let _ = host.commands().run_command(&format!("title {} actionbar \"{text}\"", uuid_text(player)));
}

pub(crate) fn sneaking(host: &dyn ServerHost, entity_id: i32) -> bool {
    host.entity(entity_id as u32).and_then(|e| e.is_shift_key_down(host)).unwrap_or(false)
}

/// Поставить блоку в `pos` состояние `state` (строка) с обновлением клиентов и соседей.
fn set_state(host: &mut dyn ServerHost, dim: &str, pos: [i32; 3], state: &str) -> bool {
    let (Some(level), Some(id)) = (level_of(&*host, dim), host.block_state_id(state)) else { return false };
    level.set_block(host, pos, id, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS).is_ok()
}

// ───────────────────────── кинетические блоки ─────────────────────────

struct Kinetic;

/// Корпус аддона на вал или на его собственный блок (`EncasableBlock.tryEncase`).
pub(crate) fn case_click(host: &mut dyn ServerHost, click: &mod_api::BlockClick<'_>, s: &str) -> Option<InteractionResult> {
    let held = click.stack.map(|st| st.item().id(&*host)).unwrap_or_default();
    let casing = crate::api::encasing::of(s, &held)?;
    let axis = kinetics::prop(s, "axis").unwrap_or("y");
    let dim = click.dimension.key().id().to_owned();
    if set_state(host, &dim, click.pos, &format!("{}[axis={axis}]", casing.encased)) {
        let player = host.player(click.player)?;
        if casing.consumed && !player.is_creative(&*host).unwrap_or(false) {
            let rest = click.stack.and_then(|st| st.clone().shrink(1));
            let _ = mod_api::LivingRef::new(player.entity()).set_hand_item(host, click.hand, rest);
        }
        if let Some(level) = level_of(&*host, &dim) {
            let at = IVec3::from_array(click.pos).as_dvec3() + 0.5;
            let _ = level.play_sound(host, "minecraft:block.wood.place", arr(at), mod_api::SoundSource::Blocks, 1.0, 0.8);
        }
    }
    Some(InteractionResult::Success)
}

/// ПКМ по ручке (любой рукой): крутить; Shift — в обратную сторону.
pub(crate) fn crank_use(host: &mut dyn ServerHost, click: &mod_api::BlockClick<'_>) -> Option<InteractionResult> {
    let dim = click.dimension.key().id().to_owned();
    let back = sneaking(&*host, click.player_entity_id);
    machines::crank_turn(host, &dim, IVec3::from_array(click.pos), back, click.player);
    Some(InteractionResult::Success)
}

/// Поворот ручки вентиля своим углом (`getIndependentAngle`), пока её не крутит сеть.
fn draw_turning_handle(draw: &mut dyn mod_api::BlockEntityDrawContext, nbt: &mod_api::Compound, s: &str, axis: usize, speed: f32) -> bool {
    // `inUse == 0 && source != null && getSpeed() != 0`: угол от сети.
    if nbt.get(&"PbValveHandle".into()).is_none() || (crate::valve::client_in_use(nbt) == 0 && speed != 0.0) {
        return false;
    }
    let angle = crate::valve::client_angle(nbt, s, draw.partial());
    let mut v = [0.0f32; 3];
    v[axis] = 1.0;
    draw.still();
    draw.rotate_about(v, angle, [0.5; 3]);
    true
}

/// Сторона как единичный вектор.
pub(crate) fn direction_vec(d: mod_api::Direction) -> IVec3 {
    let (a, s) = direction_axis(d);
    kinetics::unit(a) * s
}

/// Сторона как (ось, знак).
pub(crate) fn direction_axis(d: mod_api::Direction) -> (usize, i32) {
    match d {
        mod_api::Direction::Down => (1, -1),
        mod_api::Direction::Up => (1, 1),
        mod_api::Direction::North => (2, -1),
        mod_api::Direction::South => (2, 1),
        mod_api::Direction::West => (0, -1),
        mod_api::Direction::East => (0, 1),
    }
}

/// Рукоятка: основание крутится, как уже повёрнут рисунок (сеть), а ручка — своим углом
/// `handle` (`HandCrankVisual.rotateCrank`); без него (Ponder) — вместе с основанием.
fn draw_crank(draw: &mut dyn mod_api::BlockEntityDrawContext, block: Option<mod_api::BlockKey>, facing: (usize, i32), handle: Option<f32>) {
    let (axis, dir) = facing;
    if let Some(key) = block {
        crate::client::draw_block(draw, key, &[("facing", mech::facing_name(axis, dir)), ("waterlogged", "false")]);
    }
    draw.push();
    if let Some(angle) = handle {
        let mut v = [0.0f32; 3];
        v[axis] = 1.0;
        draw.still();
        draw.rotate_about(v, angle, [0.5; 3]);
    }
    draw_model(draw, "create:block/hand_crank/handle", &kinetics::turn_steps(kinetics::facing_turns_south(axis, -dir)), None);
    draw.pop();
}

/// Шестерни каретки, катящиеся по рельсу (`GantryCarriageRenderer`, код Create — MIT).
fn draw_gantry_wheels(draw: &mut dyn mod_api::BlockEntityDrawContext, facing: &str, along: bool, rot_axis: usize, speed: f32) {
    let Some(fv) = machines::facing_vec(facing) else { return };
    let (fa, _) = kinetics::axis_sign(fv);
    let gantry_axis = 3 - fa - rot_axis;
    let t = kinetics::clock(draw.partial()) as f32;
    let mut angle = (t * speed * 0.15).rem_euclid(360.0);
    if (gantry_axis == 0 && facing == "up") || (gantry_axis == 1 && (facing == "north" || facing == "east")) {
        angle = -angle;
    }
    // AngleHelper.horizontalAngle.
    let h = match facing {
        "north" => 180.0,
        "west" => -90.0,
        "east" => 90.0,
        _ => 0.0,
    };
    let x = match facing {
        "up" => 0.0,
        "down" => 180.0,
        _ => 90.0,
    };
    let y2 = if along ^ (fa == 0) { 0.0 } else { 90.0 };
    let c = [0.5f32; 3];
    draw.push();
    draw.rotate_about([0.0, 1.0, 0.0], h, c);
    draw.rotate_about([1.0, 0.0, 0.0], x, c);
    draw.rotate_about([0.0, 1.0, 0.0], y2, c);
    draw.rotate_about([1.0, 0.0, 0.0], -angle, [0.5, 0.5 - 9.0 / 16.0, 0.5]);
    draw_model(draw, GANTRY_WHEELS, &[], None);
    draw.pop();
}

pub(crate) const GANTRY_WHEELS: &str = "create:block/gantry_carriage/wheels";

/// Части рельса портального крана по соседям (`GantryShaftBlock.updateShape`): связан
/// вперёд (по `facing`) — начало, назад — конец, оба — середина.
pub(crate) fn gantry_part(state: &str, forward: Option<&str>, back: Option<&str>) -> String {
    let facing = kinetics::prop(state, "facing").unwrap_or("up");
    let same = |n: Option<&str>| n.is_some_and(|n| kinetics::block_of(n) == "create:gantry_shaft" && kinetics::prop(n, "facing") == Some(facing));
    let part = match (same(forward), same(back)) {
        (true, true) => "middle",
        (true, false) => "start",
        (false, true) => "end",
        (false, false) => "single",
    };
    plotsrv::with_prop(state, "part", part)
}

/// Каркас большого водяного колеса: без колеса исчезает.
struct WheelStructure;

#[mod_api::horizon_part]
impl BlockPart for WheelStructure {
    fn update_shape(&self, level: &mut dyn mod_api::LevelTicksHost, e: &mut mod_api::UpdateShapeEvent) -> Option<BlockState> {
        let s = level.state_string(e.state)?;
        let at = |p: IVec3| level.block_state(p.to_array()).and_then(|b| level.state_string(b));
        let pos = IVec3::new(e.pos.x, e.pos.y, e.pos.z);
        if machines::structural_valid(&at, pos, &s, false) {
            return None;
        }
        level.block_state_id("minecraft:air")
    }
}

/// Цепной привод после смены соседа (`ChainDriveBlock.updateShape`).
pub(crate) fn chain_shape(level: &dyn mod_api::LevelHost, state: &str, face: (usize, i32), neighbour: &str) -> Option<String> {
    let node = kinetics::parse(state)?;
    let (part, first) = kinetics::chain_of(node.kind)?;
    let nb = kinetics::parse(neighbour).and_then(|n| kinetics::chain_of(n.kind).map(|(part, first)| (n.axis, part, first)));
    let (np, nf) = kinetics::chain_update(node.axis, part, first, face, nb);
    if (np, nf) == (part, first) {
        return None;
    }
    let _ = level;
    let name = kinetics::CHAIN_PARTS.iter().find(|p| p.1 == np).map_or("none", |p| p.0);
    let s = plotsrv::with_prop(state, "part", name);
    Some(plotsrv::with_prop(&s, "axis_along_first", if nf { "true" } else { "false" }))
}

#[mod_api::horizon_part]
impl BlockPart for Kinetic {
    fn has_analog_output(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::HasAnalogOutputEvent) {
        if level.state_string(e.state).is_some_and(|s| kinetics::block_of(&s) == crate::sequencer::BLOCK || crate::backtank::is_tank(kinetics::block_of(&s))) {
            e.output = true;
        }
    }

    fn analog_output(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::AnalogOutputEvent) {
        if let Some(s) = level.state_string(e.state) && kinetics::block_of(&s) == crate::sequencer::BLOCK {
            e.output = crate::sequencer::indicator(&s);
        }
        if let Some(s) = level.state_string(e.state) && crate::backtank::is_tank(kinetics::block_of(&s)) {
            e.output = crate::backtank::analog_output(e.dimension.key().id(), IVec3::new(e.pos.x, e.pos.y, e.pos.z));
        }
    }

    fn should_check_weak_power(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::ShouldCheckWeakPowerEvent) {
        if level.state_string(e.state).is_some_and(|s| kinetics::block_of(&s) == crate::sequencer::BLOCK) {
            e.check = false;
        }
    }

    fn neighbor_changed(&self, level: &mut dyn mod_api::LevelTicksHost, e: &mut mod_api::NeighborChangedEvent) {
        crate::sequencer::schedule(level, e);
    }

    fn tick_block(&self, level: &mut dyn mod_api::LevelWriteHost, e: &mut mod_api::TickBlockEvent) -> mod_api::Flow {
        crate::sequencer::signal(level, e)
    }

    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<mod_api::BlockState>> {
        if let Some(r) = crate::girders::placement(level, e) { return Some(r); }
        if let Some(r) = crate::backtank::placement(level, e) { return Some(r); }
        if let Some(r) = crate::crafter::placement(level, e) { return Some(r); }
        if let Some(r) = crate::flapdisplay::placement(level, e) {
            return Some(r);
        }
        mech::placement(level, e)
    }

    fn update_shape(&self, level: &mut dyn mod_api::LevelTicksHost, e: &mut mod_api::UpdateShapeEvent) -> Option<BlockState> {
        if let Some(r) = crate::flapdisplay::update_shape(level, e) {
            return r;
        }
        let s = level.state_string(e.state)?;
        if kinetics::block_of(&s) == "create:gantry_shaft" {
            let (axis, dir) = kinetics::prop(&s, "facing").and_then(kinetics::facing_axis)?;
            let (da, ds) = direction_axis(e.direction);
            if da != axis {
                return None;
            }
            let pos = IVec3::new(e.pos.x, e.pos.y, e.pos.z);
            let f = kinetics::unit(axis) * dir;
            let at = |p: IVec3| level.block_state(p.to_array()).and_then(|b| level.state_string(b));
            let nb = level.state_string(e.neighbour);
            let (fwd, back) = if ds == dir { (nb, at(pos - f)) } else { (at(pos + f), nb) };
            let new = gantry_part(&s, fwd.as_deref(), back.as_deref());
            return (new != s).then(|| level.block_state_id(&new)).flatten();
        }
        if !matches!(kinetics::block_of(&s), "create:encased_chain_drive" | "create:adjustable_chain_gearshift") {
            return None;
        }
        let nb = level.state_string(e.neighbour).unwrap_or_default();
        let new = chain_shape(&*level, &s, direction_axis(e.direction), &nb)?;
        level.block_state_id(&new)
    }

    fn on_destroyed_by_player(&self, host: &mut dyn ServerHost, e: &mut mod_api::OnDestroyedByPlayerEvent<'_>) -> Option<bool> {
        // Поршень и шкив ломаются со штоками/канатом (src/bearing.rs).
        if let Some(s) = host.block_state_string(e.state) {
            if kinetics::block_of(&s) == crate::ejector::EJECTOR
                && let Some(player) = host.player(e.player)
                && let Some(level) = player.entity().level(&*host)
                && let Some(dim) = level.dimension().id(&*host)
            {
                crate::ejector::on_destroyed(host, &dim, level, IVec3::from_array(e.pos));
            }
            if kinetics::block_of(&s) == crate::arm::ARM
                && let Some(player) = host.player(e.player)
                && let Some(level) = player.entity().level(&*host)
                && let Some(dim) = level.dimension().id(&*host)
            {
                crate::arm::on_destroyed(host, &dim, level, IVec3::from_array(e.pos));
            }
            if kinetics::block_of(&s) == crate::processing::MILLSTONE
                && let Some(player) = host.player(e.player)
                && let Some(level) = player.entity().level(&*host)
                && let Some(dim) = level.dimension().id(&*host)
            {
                crate::processing::mill_destroyed(host, &dim, level, IVec3::from_array(e.pos));
            }
            if kinetics::block_of(&s) == crate::wheel::MOUNT
                && let Some(player) = host.player(e.player)
                && let Some(level) = player.entity().level(&*host)
                && let Some(dim) = level.dimension().id(&*host)
            {
                crate::wheel::on_destroyed(host, &dim, level, IVec3::from_array(e.pos), &s);
            }
            if kinetics::block_of(&s) == crate::sawing::SAW
                && let Some(player) = host.player(e.player)
                && let Some(level) = player.entity().level(&*host)
                && let Some(dim) = level.dimension().id(&*host)
            {
                crate::sawing::on_destroyed(host, &dim, level, IVec3::from_array(e.pos));
            }
            if kinetics::block_of(&s) == crate::chainconv::CONVEYOR
                && let Some(player) = host.player(e.player)
                && let Some(level) = player.entity().level(&*host)
                && let Some(dim) = level.dimension().id(&*host)
            {
                let creative = player.is_creative(&*host).unwrap_or(false);
                crate::chainconv::on_destroyed(host, &dim, level, IVec3::from_array(e.pos), creative);
            }
            bearing::on_break(host, e.player, IVec3::from_array(e.pos), &s);
        }
        None
    }

    fn use_item_on(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseItemOnEvent<'_>) -> Option<InteractionResult> {
        let s = host.block_state_string(e.state)?;
        if let Some(result) = crate::girders::click(host, e.click, &s) { return Some(result); }
        if crate::backtank::is_tank(kinetics::block_of(&s)) {
            return crate::backtank::click(host, e.click, &s);
        }
        if kinetics::block_of(&s) == crate::sequencer::BLOCK {
            let held = e.click.stack.map(|st| st.item().id(&*host)).unwrap_or_default();
            return crate::sequencer::takes(&s, &held, IVec3::from_array(e.click.hit.face)).then_some(InteractionResult::Success);
        }
        if kinetics::block_of(&s) == crate::crafter::ID { return crate::crafter::click(host, e.click, &s); }
        if kinetics::block_of(&s) == crate::flapdisplay::BOARD {
            return crate::flapdisplay::click(host, e.click);
        }
        if kinetics::block_of(&s) == crate::rope::WINCH
            && let Some(r) = crate::rope::holder_click(host, e.click)
        {
            return Some(r);
        }
        if kinetics::block_of(&s) == crate::wheel::MOUNT {
            return crate::wheel::click(host, e.click, &s);
        }
        // Цепь по цепному конвейеру: соединяет клиент (`onItemUsedOnBlock`), сервер клик съедает.
        if crate::chainconv::takes_click(&s, &e.click.stack.map(|st| st.item().id(&*host)).unwrap_or_default()) {
            return Some(InteractionResult::Success);
        }
        if kinetics::block_of(&s) == crate::ejector::EJECTOR {
            return crate::ejector::click(host, e.click);
        }
        if kinetics::block_of(&s) == crate::arm::ARM
            && let Some(r) = crate::arm::click(host, e.click)
        {
            return Some(r);
        }
        if crate::valve::is_handle(kinetics::block_of(&s)) {
            let held = e.click.stack.map(|st| st.item().id(&*host).to_string()).unwrap_or_default();
            let shift = sneaking(&*host, e.click.player_entity_id);
            if !crate::valve::handle_takes(&s, &held, shift) {
                return None;
            }
            let dim = e.click.dimension.key().id().to_owned();
            let player = host.player(e.click.player);
            return crate::valve::clicked(host, &dim, IVec3::from_array(e.click.pos), &s, &held, shift, player);
        }
        if kinetics::block_of(&s) == "create:hand_crank" {
            // Ключом с Shift — пусть работает ключ (снятие), а не рукоятка.
            let held = e.click.stack.map(|st| st.item().id(&*host)).unwrap_or_default();
            if !crate::crank::takes(&s, &held, sneaking(&*host, e.click.player_entity_id)) {
                return None;
            }
            return crank_use(host, e.click);
        }
        if let Some(done) = case_click(host, e.click, &s) {
            return Some(done);
        }
        let held = e.click.stack.map(|st| st.item().id(&*host)).unwrap_or_default();
        if kinetics::block_of(&s) == "create:shaft" {
            let Some(brass) = encases(&s, &held) else { return None };
            let encased = if brass { "create:brass_encased_shaft" } else { "create:andesite_encased_shaft" };
            let axis = kinetics::prop(&s, "axis").unwrap_or("y");
            let dim = e.click.dimension.key().id().to_owned();
            if set_state(host, &dim, e.click.pos, &format!("{encased}[axis={axis}]")) {
                if let Some(level) = level_of(&*host, &dim) {
                    let at = IVec3::from_array(e.click.pos).as_dvec3() + 0.5;
                    let _ = level.play_sound(host, "minecraft:block.wood.place", arr(at), mod_api::SoundSource::Blocks, 1.0, 0.8);
                }
            }
            return Some(InteractionResult::Success);
        }
        // Корпус на шестерню (`EncasedCogwheelBlock` через `EncasableBlock`): валы наружу —
        // туда, где сосед подводит вал.
        if let Some(brass) = encases(&s, &held) {
            let dim = e.click.dimension.key().id().to_owned();
            let level = level_of(&*host, &dim)?;
            let pos = IVec3::from_array(e.click.pos);
            let node = kinetics::parse(&s)?;
            let a = kinetics::unit(node.axis);
            let shaft_toward = |d: IVec3| {
                level.block_state(&*host, (pos + d).to_array()).and_then(|b| host.block_state_string(b)).and_then(|t| kinetics::parse(&t)).is_some_and(|n| kinetics::port(&n, -d))
            };
            let (top, bottom) = (shaft_toward(a), shaft_toward(-a));
            let large = kinetics::block_of(&s) == "create:large_cogwheel";
            let enc = kinetics::Node { kind: Kind::EncasedCog { large, brass, top, bottom }, ..node };
            if set_state(host, &dim, e.click.pos, &kinetics::state_string(&enc)) {
                let at = pos.as_dvec3() + 0.5;
                let _ = level.play_sound(host, "minecraft:block.wood.place", arr(at), mod_api::SoundSource::Blocks, 1.0, 0.8);
            }
            return Some(InteractionResult::Success);
        }
        let b = kinetics::parse_belt(&s)?;
        // `BeltBlock.useItemOn`: корпус в руке — корпус ремня.
        if let Some(casing) = crate::beltcase::Casing::of_item(&held) {
            let player = host.player(e.click.player)?;
            if player.entity().is_shift_key_down(&*host).unwrap_or(false) || !player.may_build(&*host).unwrap_or(true) {
                return None;
            }
            let dim = e.click.dimension.key().id().to_owned();
            let level = level_of(&*host, &dim)?;
            crate::beltcase::click(host, &dim, level, IVec3::from_array(e.click.pos), casing);
            return Some(InteractionResult::Success);
        }
        mech::belt_use_item(host, e, b)
    }

    fn use_without_item(&self, host: &mut dyn ServerHost, e: &mut UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        let s = host.block_state_string(e.state)?;
        if crate::backtank::is_tank(kinetics::block_of(&s)) {
            return crate::backtank::click(host, e.click, &s);
        }
        if kinetics::block_of(&s) == crate::sequencer::BLOCK {
            return (!e.click.stack.is_some_and(|st| st.count() > 0) && crate::sequencer::takes(&s, "", IVec3::from_array(e.click.hit.face))).then_some(InteractionResult::Success);
        }
        if kinetics::block_of(&s) == crate::crafter::ID { return crate::crafter::click(host, e.click, &s); }
        if kinetics::block_of(&s) == crate::flapdisplay::BOARD {
            if e.click.stack.is_some_and(|st| st.count() > 0) {
                return None;
            }
            return crate::flapdisplay::click(host, e.click);
        }
        let node = kinetics::parse(&s)?;
        if let Kind::Belt(_) = node.kind {
            return mech::belt_take(host, e);
        }
        if kinetics::block_of(&s) == crate::wheel::MOUNT {
            return crate::wheel::click(host, e.click, &s);
        }
        if node.kind == Kind::Millstone {
            return crate::processing::mill_click(host, e.click);
        }
        if let Kind::Ejector { .. } = node.kind {
            return crate::ejector::click(host, e.click);
        }
        if node.kind == Kind::Arm {
            return crate::arm::click(host, e.click);
        }
        if crate::valve::is_handle(kinetics::block_of(&s)) {
            let held = e.click.stack.map(|st| st.item().id(&*host).to_string()).unwrap_or_default();
            let shift = sneaking(&*host, e.click.player_entity_id);
            if !crate::valve::handle_takes(&s, &held, shift) {
                return None;
            }
            let dim = e.click.dimension.key().id().to_owned();
            let player = host.player(e.click.player);
            return crate::valve::clicked(host, &dim, IVec3::from_array(e.click.pos), &s, &held, shift, player);
        }
        if node.kind == Kind::Crank {
            return crank_use(host, e.click);
        }
        let dim = e.click.dimension.key().id().to_owned();
        let shift = sneaking(&*host, e.click.player_entity_id);
        if let Kind::Bearing { .. } | Kind::Clock | Kind::Gantry { .. } | Kind::Pulley | Kind::Elevator { .. } = node.kind {
            // ПКМ пустой рукой — собрать/разобрать; с Shift — ничего (`MechanicalBearingBlock`,
            // `WindmillBearingBlock.useWithoutItem`). Сторону мельницы меняют в окошке значения.
            // С блоком в руке клик ставит блок (ваниль зовёт use_without_item и с предметом).
            let empty = host
                .entity(e.click.player_entity_id as u32)
                .is_none_or(|p| mod_api::LivingRef::new(p).hand_item(&*host, Hand::Main).is_none());
            if !empty {
                return None;
            }
            if shift {
                return Some(InteractionResult::Fail);
            }
            bearing::request(&dim, IVec3::from_array(e.click.pos), e.click.player, false);
            return Some(InteractionResult::Success);
        }
        match node.kind {
            Kind::Propeller { .. } if shift => {
                let rev = if node.reversed { "false" } else { "true" };
                let new = plotsrv::with_prop(&s, "reversed", rev);
                set_state(host, &dim, e.click.pos, &new);
                Some(InteractionResult::Success)
            }
            _ => None,
        }
    }
}

#[mod_api::horizon_part]
impl BlockEntityPart for Kinetic {
    fn pre_remove_side_effects(&self, _: &mut dyn mod_api::LevelRandomHost, e: &mut mod_api::PreRemoveSideEffectsEvent<'_>) { crate::brackets::drops(e); }
    fn block_entity_ticks(&self, _host: &dyn Host, e: &mut BlockEntityTicksEvent<'_>) {
        e.ticks = true;
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut BlockEntityTickEvent<'_>) {
        *e.reply = BlockEntityTickReply::Unchanged;
        let dim = host.dimension();
        let Some(level) = level_of(&*host, dim) else { return };
        let Some(state) = level.block_state(&*host, e.pos) else { return };
        if let Some(s) = host.block_state_string(state) {
            // Контроллер ремня хранит его предметы.
            if kinetics::parse_belt(&s).is_some_and(|b| b.part == kinetics::Part::Start)
                && beltinv::be_tick(&*host, dim, IVec3::from_array(e.pos), &mut e.entity.nbt)
            {
                *e.reply = BlockEntityTickReply::Changed;
            }
            if kinetics::parse_belt(&s).is_some() && crate::beltcase::tick(host, dim, level, IVec3::from_array(e.pos), &s, &mut e.entity.nbt) {
                *e.reply = BlockEntityTickReply::Changed;
            }
            // Штука в слоте-выходе, о которой ремень не знает (после перезапуска), — копия.
            if kinetics::parse_belt(&s).is_some()
                && e.entity.items.get(beltinv::SLOT_OUT as usize).is_some_and(|x| x.is_some())
                && !beltinv::is_reserved(dim, IVec3::from_array(e.pos))
            {
                e.entity.items[beltinv::SLOT_OUT as usize] = None;
                *e.reply = BlockEntityTickReply::Changed;
            }
            let pos = IVec3::from_array(e.pos);
            if crate::mysterious_clock::is_clock(kinetics::block_of(&s)) {
                crate::mysterious_clock::tick(host, level, &dim.to_owned(), e, kinetics::block_of(&s)==crate::mysterious_clock::ID);
            }
            let ticked = match kinetics::block_of(&s) {
                crate::engine::POWERED => Some(crate::engine::shaft_tick(&mut e.entity.nbt)),
                crate::flapdisplay::BOARD => Some(crate::flapdisplay::be_tick(host, &dim.to_owned(), level, pos, &s, &mut e.entity.nbt)),
                crate::fluids::PUMP => Some(crate::advancements::pump_speed_changed(
                    &*host, level, e.pos, &mut e.entity.nbt, mech::speed_at(dim, pos),
                )),
                crate::crafter::ID => Some(crate::advancements::crafter_speed_changed(
                    &*host, level, e.pos, &mut e.entity.nbt, mech::speed_at(dim, pos),
                )),
                crate::processing::MIXER => Some(crate::processing::mixer_tick(host, &dim.to_owned(), level, pos, &mut e.entity.nbt)),
                crate::processing::MILLSTONE => Some(crate::processing::mill_tick(host, &dim.to_owned(), level, pos, &mut e.entity.nbt)),
                crate::ejector::EJECTOR => Some(crate::ejector::be_tick(host, &dim.to_owned(), level, pos, &s, &mut e.entity.nbt)),
                crate::arm::ARM => Some(crate::arm::be_tick(host, &dim.to_owned(), level, pos, &mut e.entity.nbt)),
                crate::rope::WINCH => Some(crate::rope::be_tick(dim, pos, &mut e.entity.nbt)),
                crate::fluids::HOSE => Some(crate::hose::be_tick(host, &dim.to_owned(), level, pos, &mut e.entity.nbt)),
                b if crate::backtank::is_tank(b) => Some(crate::backtank::be_tick(host, &dim.to_owned(), level, pos, &s, &mut e.entity.nbt)),
                crate::fluids::VALVE => Some(crate::valve::valve_tick(host, &dim.to_owned(), pos, &s, &mut e.entity.nbt)),
                b if crate::valve::is_handle(b) => Some(crate::valve::handle_tick(host, &dim.to_owned(), pos, &mut e.entity.nbt)),
                "aeronautics:wooden_propeller" | "aeronautics:andesite_propeller" => Some(crate::propellers::be_tick(dim, pos, &mut e.entity.nbt)),
                crate::wheel::MOUNT => Some(crate::wheel::be_tick(dim, pos, &mut e.entity.nbt)),
                crate::chainconv::CONVEYOR => Some(crate::chainconv::be_tick(host, &dim.to_owned(), level, pos, &mut e.entity.nbt)),
                crate::crushing::WHEEL => {
                    crate::crushing::wheel_tick(host, &dim.to_owned(), level, pos, &s);
                    Some(false)
                }
                _ => None,
            };
            if let Some(changed) = ticked {
                if changed {
                    *e.reply = BlockEntityTickReply::Changed;
                }
                kinetics::record(host.dimension(), pos, s);
                return;
            }
            if kinetics::block_of(&s) == crate::sawing::SAW {
                let dim = dim.to_owned();
                if crate::sawing::be_tick(host, &dim, level, IVec3::from_array(e.pos), &s, &mut e.entity.nbt) {
                    *e.reply = BlockEntityTickReply::Changed;
                }
                kinetics::record(&dim, IVec3::from_array(e.pos), s);
                return;
            }
            kinetics::record(dim, IVec3::from_array(e.pos), s);
        }
    }

    fn block_entity_client_ticks(&self, _host: &dyn ClientHost, e: &mut mod_api::BlockEntityClientTicksEvent<'_>) {
        if crate::backtank::is_tank(e.block) || crate::mysterious_clock::is_clock(e.block) {
            e.ticks = true;
        }
    }

    fn block_entity_client_tick(&self, host: &mut dyn ClientHost, e: &mut mod_api::BlockEntityClientTickEvent<'_>) {
        if let Some(s) = host.block_state_string(e.state) {
            let block = kinetics::block_of(&s);
            if crate::mysterious_clock::is_clock(block) {
                crate::mysterious_clock::client_tick_hands(host, e.block_entity, e.pos);
            } else if crate::backtank::is_tank(block) {
                crate::backtank::client_tick(host, IVec3::from_array(e.pos), &s, &e.entity.nbt);
            }
        }
    }

    fn block_entity_update_tag(&self, e: &mut mod_api::BlockEntityUpdateTagEvent<'_>) -> Option<mod_api::Compound> {
        if let Some(c) = crate::soundscape::update_tag(&e.entity.nbt) { return Some(c); }
        if let Some(c) = crate::brackets::sync_tag(&e.entity.nbt) { return Some(c); }
        if let Some(c) = crate::roller::update_tag(&e.entity.nbt) { return Some(c); }
        if let Some(c) = crate::crafter::update_tag(&e.entity.nbt) { return Some(c); }
        if let Some(c) = crate::sequencer::update_tag(&e.entity.nbt) { return Some(c); }
        if let Some(c) = crate::engine::shaft_tag(&e.entity.nbt) { return Some(c); }
        if let Some(c) = crate::hose::update_tag(&e.entity.nbt) { return Some(c); }
        if let Some(c) = crate::backtank::update_tag(&e.entity.nbt) { return Some(c); }
        if let Some(c) = crate::exception::update_tag(&e.entity.nbt) { return Some(c); }
        if let Some(c) = crate::valve::update_tag(&e.entity.nbt) {
            return Some(c);
        }
        if let Some(c) = crate::flapdisplay::update_tag(&e.entity.nbt) {
            return Some(c);
        }
        let casing = e.entity.nbt.get(&crate::beltcase::KEY.into()).cloned();
        let Some((k, t)) = crate::sawing::update_tag(&e.entity.nbt).or_else(|| crate::processing::mixer_update_tag(&e.entity.nbt)).or_else(|| crate::ejector::update_tag(&e.entity.nbt)).or_else(|| crate::arm::update_tag(&e.entity.nbt)).or_else(|| crate::chainconv::update_tag(&e.entity.nbt)) else {
            let mut c = mod_api::Compound::new();
            c.insert(crate::beltcase::KEY.into(), casing?);
            return Some(c);
        };
        let mut c = mod_api::Compound::new();
        c.insert(k.as_str().into(), t);
        if let Some(t) = casing {
            c.insert(crate::beltcase::KEY.into(), t);
        }
        Some(c)
    }

    fn block_entity_render_bounding_box(&self, host: &dyn ClientHost, e: &mut BlockEntityRenderBoundingBoxEvent<'_>) {
        // Лопасти пропеллера и большие шестерни выходят за клетку; канат шкива — далеко вниз.
        // Цепи конвейера тянутся до 32 блоков (`createRenderBoundingBox`: inflate(64)).
        if e.block == crate::flapdisplay::BOARD
            && let Some(s) = host.block_state_string(e.state)
            && let Some(b) = crate::flapdisplay::render_bounds(&e.entity.nbt, &s)
        {
            *e.bounds = b;
            return;
        }
        *e.bounds = if e.block == crate::fluids::HOSE {
            [-1.0, -crate::hose::render_drop(&e.entity.nbt) - 1.0, -1.0, 2.0, 2.0, 2.0]
        } else if e.block == "create:rope_pulley" {
            [-1.0, -257.0, -1.0, 2.0, 2.0, 2.0]
        } else if e.block == crate::chainconv::CONVEYOR {
            [-64.0, -64.0, -64.0, 65.0, 65.0, 65.0]
        } else {
            [-1.0, -1.0, -1.0, 2.0, 2.0, 2.0]
        };
    }

    fn block_entity_submit(&self, host: &dyn ClientHost, e: &mut BlockEntitySubmitEvent<'_>) {
        #[cfg(feature = "jei")]
        if crate::jei_sequence_scene::submit(host, e) {
            return;
        }
        let Some(s) = host.block_state_string(e.state) else { return };
        let Some(node) = kinetics::parse(&s) else { return };
        let pos = IVec3::from_array(e.pos);
        createui::submit_box(&mut *e.draw, pos);
        let pondering = crate::ponder::kinetic_pose(e.pos);
        let speed = pondering.map_or_else(|| kinetics::world_speed(pos), |(_, rpm)| rpm);
        let draw = &mut *e.draw;
        let axis_vec = |a: usize| {
            let mut v = [0.0f32; 3];
            v[a] = 1.0;
            v
        };
        let spin = |draw: &mut dyn mod_api::BlockEntityDrawContext, axis: usize, rpm: f32, phase: f32| {
            if let Some((angle, _)) = pondering {
                draw.spin(axis_vec(axis), [0.5; 3], 0.0, phase + angle);
            } else {
                turn(draw, axis_vec(axis), [0.5; 3], rpm * 0.3, phase);
            }
        };
        // `BlockEntityDrawContext::block` видеокарте не отдать: такие детали крутит сам движок.
        let spin_block = |draw: &mut dyn mod_api::BlockEntityDrawContext, axis: usize, rpm: f32, phase: f32| {
            slow();
            spin(draw, axis, rpm, phase);
        };
        let _fast = pondering.is_none().then(fast).flatten();
        match node.kind {
            // Рисует своя часть (`api::kinetics::render`).
            Kind::Addon(_) => {}
            Kind::Shaft | Kind::Cog | Kind::LargeCog => {
                crate::brackets::render(host, draw, &e.entity.nbt);
                let offset = if e.block == crate::engine::POWERED { crate::engine::phase(node.axis, pos) } else { kinetics::phase(node.kind, node.axis, pos) };
                let model_id = if e.block == crate::girders::ENCASED { "create:shaft" } else { e.block };
                if let Some(model) = whole_model(model_id) {
                    spin(draw, node.axis, speed, offset);
                    draw_model(draw, model, &kinetics::turn_steps(kinetics::axis_turns(node.axis)), None);
                    return;
                }
                spin_block(draw, node.axis, speed, offset);
                if let Some(key) = host.block_key(model_id) {
                    crate::client::draw_block(draw, key, &[("axis", ["x", "y", "z"][node.axis])]);
                }
            }
            Kind::Drill => {
                // DrillRenderer: головка крутится вместе с валом.
                spin(draw, node.axis, speed, kinetics::phase(Kind::Shaft, node.axis, pos));
                draw_model(draw, kinetics::DRILL_HEAD, &kinetics::turn_steps(kinetics::facing_turns_south(node.axis, node.dir)), None);
            }
            Kind::Roller => crate::roller::render(host, draw, &e.entity.nbt, &s, pos),
            Kind::Harvester => {
                // HarvesterRenderer: в мире колесо стоит (крутится только на ходу постройки).
                rest(draw);
                draw_model(draw, kinetics::HARVESTER_BLADE, &kinetics::turn_steps((0, kinetics::horizontal_turn(node.axis, node.dir))), None);
            }
            Kind::Plough | Kind::Deployer { .. } => {}
            Kind::Arm => crate::arm::render(host, draw, &e.entity.nbt, &s, pos, speed),
            Kind::Mixer => crate::processing::mixer_render(draw, &e.entity.nbt, pos, speed),
            Kind::Ejector { .. } => {
                spin(draw, node.axis, speed, kinetics::phase(Kind::Shaft, node.axis, pos));
                for sign in [1, -1] {
                    draw_model(draw, "create:block/shaft_half", &kinetics::turn_steps(kinetics::facing_turns_south(node.axis, sign)), None);
                }
                rest(draw);
                crate::ejector::render(host, draw, &e.entity.nbt, &s, pos);
            }
            Kind::Backtank { .. } => crate::backtank::render(draw, &s, speed, kinetics::phase(Kind::Shaft, 1, pos)),
            Kind::Millstone => {
                spin(draw, 1, speed, kinetics::phase(Kind::Cog, 1, pos));
                draw_model(draw, "create:block/millstone/inner", &[], None);
            }
            Kind::CrushingWheel => {
                spin(draw, node.axis, speed, kinetics::phase(Kind::Shaft, node.axis, pos));
                draw_model(draw, "create:block/crushing_wheel/block", &kinetics::turn_steps(kinetics::axis_turns(node.axis)), None);
            }
            Kind::Cuckoo => {
                // CuckooClockRenderer: вал сзади, стрелки по времени суток, дверцы и фигурка.
                spin(draw, node.axis, speed, kinetics::phase(Kind::Shaft, node.axis, pos));
                draw_model(draw, "create:block/shaft_half", &kinetics::turn_steps(kinetics::facing_turns_south(node.axis, -node.dir)), None);
                rest(draw);
                let mut v = kinetics::cuckoo_view((0, pos), speed, draw.partial());
                [v.hour, v.minute] = crate::mysterious_clock::client_hand_angles(host, e.pos, draw.partial());
                crate::mysterious_clock::view(&mut v, &e.entity.nbt, crate::create::game_time(&*draw), draw.partial());
                let y = kinetics::cuckoo_part_turn(node.axis, node.dir) as f32;
                let part = |draw: &mut dyn mod_api::BlockEntityDrawContext, model: &str, axis: [f32; 3], deg: f32, pivot: [f32; 3], shift: f32| {
                    draw.push();
                    draw.rotate_about([0.0, 1.0, 0.0], -y, [0.5; 3]);
                    draw.translate([shift, 0.0, 0.0]);
                    draw.rotate_about(axis, deg, pivot);
                    draw_model(draw, model, &[], None);
                    draw.pop();
                };
                part(draw, "create:block/cuckoo_clock/hour_hand", [1.0, 0.0, 0.0], v.hour, [2.0 / 16.0, 6.0 / 16.0, 0.5], 0.0);
                part(draw, "create:block/cuckoo_clock/minute_hand", [1.0, 0.0, 0.0], v.minute, [2.0 / 16.0, 6.0 / 16.0, 0.5], 0.0);
                part(draw, "create:block/cuckoo_clock/left_door", [0.0, 1.0, 0.0], -v.door, [2.0 / 16.0, 0.0, 6.0 / 16.0], 0.0);
                part(draw, "create:block/cuckoo_clock/right_door", [0.0, 1.0, 0.0], v.door, [2.0 / 16.0, 0.0, 10.0 / 16.0], 0.0);
                if let Some((pig, off)) = v.figure {
                    let model = if pig { "create:block/cuckoo_clock/pig" } else { "create:block/cuckoo_clock/creeper" };
                    part(draw, model, [0.0, 1.0, 0.0], 0.0, [0.5; 3], off);
                }
            }
            Kind::Saw { facing } => {
                // SawRenderer: вал (у горизонтальной — половина сзади) и полотно по скорости.
                spin(draw, node.axis, speed, kinetics::phase(Kind::Shaft, node.axis, pos));
                if kinetics::saw_vertical(facing) {
                    for sign in [1, -1] {
                        draw_model(draw, "create:block/shaft_half", &kinetics::turn_steps(kinetics::facing_turns_south(node.axis, sign)), None);
                    }
                } else {
                    draw_model(draw, "create:block/shaft_half", &kinetics::turn_steps(kinetics::facing_turns_south(node.axis, -node.dir)), None);
                }
                rest(draw);
                let (model, turns) = kinetics::saw_blade(facing, node.reversed, speed);
                draw_model(draw, model, &kinetics::turn_steps(turns), None);
                crate::sawing::render(host, draw, &e.entity.nbt, &s, &node, pos, speed);
            }
            Kind::Motor => {
                spin(draw, node.axis, speed, kinetics::phase(node.kind, node.axis, pos));
                draw_model(draw, "create:block/shaft_half", &kinetics::turn_steps(kinetics::facing_turns_south(node.axis, node.dir)), None);
            }
            Kind::Propeller { andesite } => {
                spin(draw, node.axis, speed, kinetics::phase(node.kind, node.axis, pos));
                let model = kinetics::propeller_model(andesite, node.reversed);
                draw_model(draw, model, &kinetics::turn_steps(kinetics::facing_turns_up(node.axis, node.dir)), None);
            }
            Kind::Gearbox => {
                for d in kinetics::gearbox_ports(&node) {
                    let (axis, sign) = kinetics::axis_sign(d);
                    let rpm = speed * kinetics::port_factor(&node, d) as f32;
                    spin(draw, axis, rpm, kinetics::phase(Kind::Shaft, axis, pos));
                    draw_model(draw, "create:block/shaft_half", &kinetics::turn_steps(kinetics::facing_turns_south(axis, sign)), None);
                }
            }
            Kind::Fan => {
                if crate::ponder::fan_parts(draw,e.pos) {return;}
                let back = kinetics::turn_steps(kinetics::facing_turns_south(node.axis, -node.dir));
                spin(draw, node.axis, speed, kinetics::phase(node.kind, node.axis, pos));
                draw_model(draw, "create:block/shaft_half", &back, None);
                spin(draw, node.axis, kinetics::fan_blade_speed(speed), 0.0);
                draw_model(draw, kinetics::FAN_PROPELLER, &back, None);
            }
            Kind::Belt(b) => {
                rest(draw);
                let time = draw.animation_time();
                let steps = kinetics::belt_steps(&b);
                for (model, _, bottom, (from, to)) in kinetics::belt_parts(&b) {
                    let scroll = kinetics::belt_scroll(&b, speed, time, bottom);
                    let shift = mod_api::TerrainUvShift::new(from, to, [1.0, 0.5], [0.0, scroll]);
                    draw_model(draw, model, &steps, Some(shift));
                }
                crate::beltcase::render(draw, &b, &e.entity.nbt);
                if b.has_pulley() {
                    spin(draw, node.axis, speed, kinetics::phase(Kind::Shaft, node.axis, pos));
                    draw_model(draw, kinetics::BELT_PULLEY, &kinetics::belt_pulley_steps(&b), None);
                }
                rest(draw);
                beltinv::draw_items(host, draw, pos);
            }
            Kind::Crank if crate::valve::is_handle(e.block) => {
                // HandCrankRenderer для ручки вентиля: вся модель блока, поворот вокруг `facing`;
                // крутит сеть — как обычный кинетический блок.
                let turning = draw_turning_handle(draw, &e.entity.nbt, &s, node.axis, speed);
                if !turning {
                    spin_block(draw, node.axis, speed, 0.0);
                }
                if let Some(key) = host.block_key(e.block) {
                    crate::client::draw_block(draw, key, &[("facing", mech::facing_name(node.axis, node.dir)), ("waterlogged", "false")]);
                }
            }
            Kind::Crank => {
                spin_block(draw, node.axis, speed, 0.0);
                let handle = pondering.is_none().then(|| crate::crank::angle(kinetics::client_key(pos), (node.axis, node.dir), draw.partial(), speed));
                draw_crank(draw, host.block_key(e.block), (node.axis, node.dir), handle);
            }
            Kind::Chain { .. } => {
                spin(draw, node.axis, speed, kinetics::phase(Kind::Shaft, node.axis, pos));
                if pondering.is_some() {
                    // Original ENCASED_SHAFT registers ShaftRenderer for chain drives.
                    draw_model(draw, "create:block/shaft", &kinetics::turn_steps(kinetics::axis_turns(node.axis)), None);
                } else {
                    for sign in [1, -1] {
                        draw_model(draw, "create:block/shaft_half", &kinetics::turn_steps(kinetics::facing_turns_south(node.axis, sign)), None);
                    }
                }
            }
            Kind::WaterWheel { large } => {
                if !wheel_budget(host, pos, large) {
                    return;
                }
                spin(draw, node.axis, speed, 0.0);
                let (model, turns) = if large {
                    let ext = kinetics::prop(&s, "extension") == Some("true");
                    let m = if ext { "create:block/large_water_wheel/block_extension" } else { "create:block/large_water_wheel/block" };
                    (m, kinetics::facing_turns_up(node.axis, 1))
                } else {
                    ("create:block/water_wheel/wheel", kinetics::facing_turns_up(node.axis, node.dir))
                };
                draw_model(draw, model, &kinetics::turn_steps(turns), None);
            }
            Kind::Split(k) => {
                // SplitShaftRenderer: половины валов, каждая со своей скоростью.
                let mut node = node;
                if k == kinetics::Split::Sequenced {
                    node.rpm = crate::sequencer::client_modifier(&e.entity.nbt) as i32;
                }
                let offset = kinetics::phase(Kind::Shaft, node.axis, pos);
                if pondering.is_some() && matches!(k, kinetics::Split::Encased { .. }) {
                    // Original ShaftRenderer uses a single complete shaft inside the casing.
                    spin(draw, node.axis, speed, offset);
                    draw_model(draw, "create:block/shaft", &kinetics::turn_steps(kinetics::axis_turns(node.axis)), None);
                } else {
                    for sign in [1, -1] {
                        if let Some((angle, _)) = pondering {
                            let side = crate::ponder::split_port_angle(e.pos, node.axis, sign)
                                .unwrap_or(angle);
                            draw.spin(axis_vec(node.axis), [0.5; 3], 0., side + offset);
                        } else {
                            let d = kinetics::unit(node.axis) * sign;
                            let rpm = split_half_speed(host, pos, &node, k, d, speed);
                            spin(draw, node.axis, rpm, offset);
                        }
                        draw_model(draw, "create:block/shaft_half", &kinetics::turn_steps(kinetics::facing_turns_south(node.axis, sign)), None);
                    }
                }
            }
            Kind::Turntable => {
                spin_block(draw, 1, speed, 0.0);
                if let Some(key) = host.block_key(e.block) {
                    crate::client::draw_block(draw, key, &[]);
                }
            }
            Kind::WheelMount { .. } => {
                // WheelMountRenderer: половина вала сзади крутится; подвеску и колесо рисует
                // src/wheel.rs в мировом проходе (так же на телах).
                spin(draw, node.axis, speed, kinetics::phase(Kind::Shaft, node.axis, pos));
                draw_model(draw, "create:block/shaft_half", &kinetics::turn_steps(kinetics::facing_turns_south(node.axis, -node.dir)), None);
            }
            Kind::Winch { .. } => {
                // RopeWinchRenderer: вал крутится; моток — только с верёвкой, не вращается.
                spin(draw, node.axis, speed, kinetics::phase(Kind::Shaft, node.axis, pos));
                for sign in [1, -1] {
                    draw_model(draw, "create:block/shaft_half", &kinetics::turn_steps(kinetics::facing_turns_south(node.axis, sign)), None);
                }
                rest(draw);
                if crate::rope::client_has_rope(pos) {
                    // Модель мотка — вдоль X.
                    let steps: &[(usize, f32)] = match node.axis {
                        1 => &[(2, 90.0)],
                        2 => &[(1, 90.0)],
                        _ => &[],
                    };
                    draw_model(draw, "simulated:block/rope_winch/rope_coil", steps, None);
                }
            }
            Kind::Gauge { valve: true, .. } => {
                // FluidValveRenderer: вал, указатель и концы труб.
                spin(draw, node.axis, speed, kinetics::phase(Kind::Shaft, node.axis, pos));
                for sign in [1, -1] {
                    draw_model(draw, "create:block/shaft_half", &kinetics::turn_steps(kinetics::facing_turns_south(node.axis, sign)), None);
                }
                rest(draw);
                crate::valve::draw_pointer(draw, &s, &e.entity.nbt, node.axis);
                crate::pipes::draw_attachments(host, draw, pos, &s);
            }
            Kind::Gauge { facing, stress, .. } => {
                spin(draw, node.axis, speed, kinetics::phase(Kind::Shaft, node.axis, pos));
                if pondering.is_some() {
                    // GaugeRenderer inherits ShaftRenderer; the dial/case is separate.
                    draw_model(draw, "create:block/shaft", &kinetics::turn_steps(kinetics::axis_turns(node.axis)), None);
                } else {
                    for sign in [1, -1] {
                        draw_model(draw, "create:block/shaft_half", &kinetics::turn_steps(kinetics::facing_turns_south(node.axis, sign)), None);
                    }
                }
                rest(draw);
                // GaugeRenderer: головка и стрелка на гранях.
                let fv = machines::facing_vec(kinetics::FACINGS[facing as usize]).unwrap_or(IVec3::Y);
                let progress = crate::ponder::gauge_dial(e.pos,draw.partial())
                    .unwrap_or_else(|| machines::gauge_dial(kinetics::client_key(pos), stress, draw.partial()));
                for (face, yrot) in [(IVec3::Z, 0.0f32), (IVec3::NEG_X, 90.0), (IVec3::NEG_Z, 180.0), (IVec3::X, 270.0)] {
                    let fa = kinetics::axis_sign(face).0;
                    if face == -fv || fa == node.axis || (node.axis == 1 && face != fv) {
                        continue;
                    }
                    draw.push();
                    draw.rotate_about([0.0, 1.0, 0.0], -yrot - 90.0, [0.5; 3]);
                    draw.push();
                    let pivot = 5.75 / 16.0;
                    draw.rotate_about([1.0, 0.0, 0.0], -90.0 * progress, [0.5, pivot, pivot]);
                    draw_model(draw, "create:block/gauge/dial", &[], None);
                    draw.pop();
                    draw_model(draw, kinetics::gauge_head(stress), &[], None);
                    draw.pop();
                }
            }
            Kind::Piston { .. } => {
                spin(draw, node.axis, speed, kinetics::phase(Kind::Shaft, node.axis, pos));
                for sign in [1, -1] {
                    draw_model(draw, "create:block/shaft_half", &kinetics::turn_steps(kinetics::facing_turns_south(node.axis, sign)), None);
                }
            }
            Kind::EncasedCog { large, top, bottom, .. } => {
                // EncasedCogRenderer: шестерня без вала и валы наружу.
                spin(draw, node.axis, speed, kinetics::phase(node.kind, node.axis, pos));
                draw_model(draw, kinetics::cog_model(large), &kinetics::turn_steps(kinetics::axis_turns(node.axis)), None);
                for (on, sign) in [(top, 1), (bottom, -1)] {
                    if on {
                        draw_model(draw, "create:block/shaft_half", &kinetics::turn_steps(kinetics::facing_turns_south(node.axis, sign)), None);
                    }
                }
            }
            Kind::Crafter { .. } => {
                spin(draw, node.axis, speed, kinetics::phase(Kind::Cog, node.axis, pos));
                draw_model(draw, "create:block/cogwheel_shaftless", &[(1, if node.axis == 0 { 90. } else { 0. }), (0, 90.)], None);
                rest(draw);
                crate::crafter::render(host, draw, &e.entity.nbt, &s, pos, speed);
            }
            Kind::Board { .. } => {
                // FlapDisplayRenderer: шестерня без вала (`partialFacingVertical`) и буквы.
                spin(draw, node.axis, speed, kinetics::phase(Kind::Cog, node.axis, pos));
                draw_model(draw, "create:block/cogwheel_shaftless", &kinetics::turn_steps(kinetics::facing_turns_up(node.axis, node.dir)), None);
                rest(draw);
                crate::flapdisplay::render(host, draw, &e.entity.nbt, &s, pos);
            }
            Kind::Hose { .. } => {
                spin(draw, node.axis, speed, kinetics::phase(Kind::Shaft, node.axis, pos));
                draw_model(draw, "create:block/shaft", &kinetics::turn_steps(kinetics::axis_turns(node.axis)), None);
                rest(draw);
                crate::hose::draw(draw, &e.entity.nbt, node.axis);
            }
            Kind::Pump { .. } => {
                // PumpRenderer: шестерня внутри крутится; её модель смотрит на север (ось Z), как
                // `partialFacing`, а не вверх, как сам насос.
                spin(draw, node.axis, speed, kinetics::phase(Kind::Cog, node.axis, pos));
                draw_model(draw, "create:block/mechanical_pump/cog", &kinetics::turn_steps(kinetics::facing_turns_south(node.axis, node.dir)), None);
            }
            Kind::Flywheel => {
                // FlywheelRenderer: колесо (OBJ-модель блокстейта) и вал крутятся вместе.
                spin(draw, node.axis, speed, kinetics::phase(Kind::Shaft, node.axis, pos));
                let steps = kinetics::turn_steps(kinetics::axis_turns(node.axis));
                draw_model(draw, "create:block/flywheel/block", &steps, None);
                draw_model(draw, "create:block/shaft", &steps, None);
            }
            Kind::ChainConveyor => crate::chainconv::submit(host, draw, &e.entity.nbt, pos, speed),
            Kind::SpeedController => {
                // SpeedControllerRenderer: вал насквозь и скоба под большой шестернёй.
                spin(draw, node.axis, speed, kinetics::phase(Kind::Shaft, node.axis, pos));
                for sign in [1, -1] {
                    draw_model(draw, "create:block/shaft_half", &kinetics::turn_steps(kinetics::facing_turns_south(node.axis, sign)), None);
                }
                rest(draw);
                let above = client_state(host, pos + IVec3::Y).and_then(|s| kinetics::parse(&s));
                if above.is_some_and(|b| kinetics::controller_drive(&node, &b, IVec3::Y).is_some()) {
                    draw_model(draw, "create:block/rotation_speed_controller/bracket", &kinetics::turn_steps((0, if node.axis == 0 { 90 } else { 0 })), None);
                }
            }
            Kind::GantryShaft => {
                spin_block(draw, node.axis, speed, kinetics::phase(Kind::Shaft, node.axis, pos));
                if let Some(key) = host.block_key(e.block) {
                    let part = kinetics::prop(&s, "part").unwrap_or("single");
                    let powered = kinetics::prop(&s, "powered").unwrap_or("false");
                    crate::client::draw_block(draw, key, &[("facing", mech::facing_name(node.axis, node.dir)), ("part", part), ("powered", powered)]);
                }
            }
            Kind::Gantry { facing } => {
                spin(draw, node.axis, speed, kinetics::phase(Kind::Shaft, node.axis, pos));
                for sign in [1, -1] {
                    draw_model(draw, "create:block/shaft_half", &kinetics::turn_steps(kinetics::facing_turns_south(node.axis, sign)), None);
                }
                rest(draw);
                draw_gantry_wheels(draw, kinetics::FACINGS[facing as usize], node.reversed, node.axis, speed);
            }
            Kind::Elevator { facing } => {
                // ElevatorPulleyRenderer: вал, катушка, лента до кабины и магнит над ней.
                spin(draw, node.axis, speed, kinetics::phase(Kind::Shaft, node.axis, pos));
                for sign in [1, -1] {
                    draw_model(draw, "create:block/shaft_half", &kinetics::turn_steps(kinetics::facing_turns_south(node.axis, sign)), None);
                }
                rest(draw);
                let turn = kinetics::turn_steps((0, kinetics::elevator_turn(facing)));
                draw_model(draw, "create:block/elevator_pulley/rope_coil", &turn, None);
                let drop = kinetics::pulley_drop(pos).unwrap_or(0.0) as f32;
                let at = |draw: &mut dyn mod_api::BlockEntityDrawContext, model: &str, y: f32| {
                    draw.push();
                    draw.translate([0.0, y, 0.0]);
                    draw_model(draw, model, &turn, None);
                    draw.pop();
                };
                at(draw, "create:block/elevator_pulley/pulley_magnet", -drop);
                let f = drop.rem_euclid(1.0);
                if drop > 0.0 && (f < 0.25 || f > 0.75) {
                    at(draw, "create:block/elevator_pulley/rope_half", -(if f > 0.75 { f - 1.0 } else { f }));
                }
                let mut i = 0.0f32;
                while i < drop - 0.25 {
                    at(draw, "create:block/elevator_pulley/rope", -(drop - i));
                    i += 1.0;
                }
            }
            Kind::Pulley => {
                spin(draw, node.axis, speed, kinetics::phase(Kind::Shaft, node.axis, pos));
                for sign in [1, -1] {
                    draw_model(draw, "create:block/shaft_half", &kinetics::turn_steps(kinetics::facing_turns_south(node.axis, sign)), None);
                }
                // Катушка каната крутится вместе с валом (AbstractPulleyRenderer).
                draw_model(draw, kinetics::PULLEY_COIL, &kinetics::turn_steps(kinetics::pulley_coil_turns(node.axis)), None);
                rest(draw);
                // PulleyRenderer: канат от шкива до магнита (магнит едет вместе с телом).
                if let Some(drop) = kinetics::pulley_drop(pos) {
                    let top = 0.0f32;
                    let bottom = -(drop as f32) + 0.5;
                    let mut y = bottom;
                    while y < top - 0.01 {
                        draw.push();
                        draw.translate([0.0, y, 0.0]);
                        draw_model(draw, "create:block/rope_pulley/rope", &[], None);
                        draw.pop();
                        y += 1.0;
                    }
                } else {
                    // `offset == 0`: the magnet is half inside; let down, it is a block of its own.
                    let below = host.local_player().and_then(|p| p.entity().level(host)).map(|l| crate::transport::state_at(host, l, pos - IVec3::Y));
                    if !below.is_some_and(|b| matches!(kinetics::block_of(&b), crate::bearing::ROPE | crate::bearing::MAGNET)) {
                        draw_model(draw, "create:block/rope_pulley/rope_half_magnet", &[], None);
                    }
                }
            }
            Kind::Clock => {
                spin(draw, node.axis, speed, kinetics::phase(Kind::Shaft, node.axis, pos));
                draw_model(draw, "create:block/shaft_half", &kinetics::turn_steps(kinetics::facing_turns_south(node.axis, -node.dir)), None);
                rest(draw);
                let deg = kinetics::bearing_angle(0, pos, node.axis, node.dir);
                draw.push();
                draw.rotate_about(axis_vec(node.axis), deg, [0.5; 3]);
                draw_model(draw, kinetics::BEARING_TOP, &kinetics::turn_steps(kinetics::facing_turns_up(node.axis, node.dir)), None);
                draw.pop();
            }
            Kind::Bearing { windmill } => {
                if windmill && crate::ponder::sail_bearing(draw,e.pos) {return;}
                // BearingRenderer: вал сзади и верх, повёрнутый вместе с постройкой.
                spin(draw, node.axis, speed, kinetics::phase(Kind::Shaft, node.axis, pos));
                draw_model(draw, "create:block/shaft_half", &kinetics::turn_steps(kinetics::facing_turns_south(node.axis, -node.dir)), None);
                rest(draw);
                let deg = kinetics::bearing_angle(0, pos, node.axis, node.dir);
                draw.push();
                draw.rotate_about(axis_vec(node.axis), deg, [0.5; 3]);
                let model = if windmill { kinetics::BEARING_TOP_WOODEN } else { kinetics::BEARING_TOP };
                draw_model(draw, model, &kinetics::turn_steps(kinetics::facing_turns_up(node.axis, node.dir)), None);
                draw.pop();
            }
            Kind::Press => {
                spin(draw, node.axis, speed, kinetics::phase(Kind::Shaft, node.axis, pos));
                for sign in [1, -1] {
                    draw_model(draw, "create:block/shaft_half", &kinetics::turn_steps(kinetics::facing_turns_south(node.axis, sign)), None);
                }
                rest(draw);
                let off = machines::head_offset(kinetics::client_key(pos), draw.partial());
                draw.push();
                draw.translate([0.0, -off, 0.0]);
                draw_model(draw, "create:block/mechanical_press/head", &kinetics::turn_steps(kinetics::facing_turns_south(node.axis, node.dir)), None);
                draw.pop();
            }
        }
        rest(draw);
    }
}

/// Время мира для рендера блок-сущности; в сцене Ponder — часы сцены.
pub(crate) fn game_time(draw: &dyn mod_api::BlockEntityDrawContext) -> i64 {
    crate::ponder::show::frame().map_or_else(|| draw.game_time(), |f| f.now)
}
/// Состояние блока рядом с рисуемым: из мира игрока или из сцены Ponder.
pub(crate) fn client_state(host: &dyn ClientHost, p: IVec3) -> Option<String> {
    if let Some(s) = crate::ponder::show::seen(p.to_array()) {
        return Some(s);
    }
    let level = host.local_player()?.entity().level(host)?;
    level.block_state(host, p.to_array()).and_then(|b| host.block_state_string(b))
}

/// Скорость половины раздельного вала в сторону `d`: как у вала соседа, иначе по сигналу.
fn split_half_speed(host: &dyn ClientHost, pos: IVec3, node: &kinetics::Node, k: kinetics::Split, d: IVec3, speed: f32) -> f32 {
    let nb = client_state(host, pos + d).and_then(|s| kinetics::parse(&s));
    if let Some(nb) = nb
        && let Some(r) = kinetics::link(pos, node, pos + d, &nb)
        && r != 0.0
    {
        return kinetics::world_speed(pos + d) / r as f32;
    }
    if !node.reversed {
        return speed;
    }
    match k {
        kinetics::Split::Gearshift => -speed,
        kinetics::Split::Sequenced => speed * node.rpm as f32,
        kinetics::Split::Clutch => 0.0,
        kinetics::Split::Encased { .. } => speed,
    }
}

/// Нарисовать отдельную модель, повёрнутую шагами `steps` вокруг центра клетки.
pub(crate) fn draw_model(draw: &mut dyn mod_api::BlockEntityDrawContext, name: &str, steps: &[(usize, f32)], shift: Option<mod_api::TerrainUvShift<'_>>) {
    let Some(model) = model_ref(name) else { return };
    let quick = FAST.get();
    if let Some(Some(t)) = quick {
        draw.push();
        draw.rotate_about(t.axis, t.degrees(draw.animation_time()), t.pivot);
        draw_posed(draw, name, model, steps, shift, true);
        draw.pop();
        return;
    }
    draw_posed(draw, name, model, steps, shift, quick.is_some());
}

/// `quick` — отдать непрозрачную модель видеокарте (`draw.model`), а не считать вершины здесь.
fn draw_posed(draw: &mut dyn mod_api::BlockEntityDrawContext, name: &str, model: ModelRef, steps: &[(usize, f32)], shift: Option<mod_api::TerrainUvShift<'_>>, quick: bool) {
    if crate::ponder::scene_rendering() {
        push_model_pose(draw, steps);
        let options = mod_api::TerrainModelOptions::default();
        terrain(draw, model, match shift {
            Some(s) => options.with_uv_shift(s),
            None => options,
        });
        draw.pop();
        return;
    }
    push_model_pose(draw, steps);
    let mut plain = mod_api::TerrainModelOptions::default();
    // Полотно пилы Create рисует с вырезанием прозрачного (`RenderType.cutoutMipped`), а в
    // модели `render_type` не задан — без этого вместо зубьев сплошной прямоугольник.
    if name.contains("mechanical_saw/blade") || name.contains("_door/") || name.contains("/track/bogey/") || name.contains("/track_overlay/") || name.contains("/track_station/") {
        plain = plain.with_material(mod_api::TerrainMaterial::CutoutMipped);
    } else if quick && shift.is_none() && draw.model(model, 0xffff_ffff).is_ok() {
        draw.pop();
        return;
    }
    match shift {
        // Без прокручиваемой текстуры (не нашлась) лента рисуется неподвижной.
        Some(shift) => {
            if draw.terrain_model(model, plain.with_uv_shift(shift)).is_err() {
                let _ = draw.terrain_model(model, plain);
            }
        }
        None => {
            let _ = draw.terrain_model(model, plain);
        }
    }
    draw.pop();
}

fn push_model_pose(draw: &mut dyn mod_api::BlockEntityDrawContext, steps: &[(usize, f32)]) {
    draw.push();
    for &(axis, degrees) in steps {
        if degrees != 0.0 {
            let mut unit = [0.0; 3];
            unit[axis] = 1.0;
            draw.rotate_about(unit, degrees, [0.5; 3]);
        }
    }
}

/// Pinned Horizon's scene batch reads each BE vertex's UV in the GUI atlas.
/// Terrain models instead store sprite-local UV plus a separate texture-array
/// layer (dropped by native_scene). Use the atlas-baked form of the very same
/// resource ID; the same scene draw still supplies its depth and occlusion.
/// Модель из атласа блоков; в сцене Ponder — из атласа интерфейса, со сдвигом текстуры там,
/// где для ленты есть свой спрайт.
pub(crate) fn terrain(draw: &mut dyn mod_api::BlockEntityDrawContext, model: ModelRef, options: mod_api::TerrainModelOptions<'_>) -> bool {
    if !crate::ponder::scene_rendering() {
        return draw.terrain_model(model, options).is_ok();
    }
    if let Some(s) = &options.uv_shift
        && crate::ponder::scrolled(draw, model, s)
    {
        return true;
    }
    draw.model(model, options.tint | 0xff00_0000).is_ok()
}
/// Поворот следующих моделей, пока включён быстрый путь.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Turn {
    axis: [f32; 3],
    pivot: [f32; 3],
    rate: f32,
    phase: f32,
}

impl Turn {
    /// Угол по часам движка — тот же, что у `BlockEntityDrawContext::spin`.
    fn degrees(&self, time: f64) -> f32 {
        (time * f64::from(self.rate) + f64::from(self.phase)).rem_euclid(360.0) as f32
    }
}

thread_local! {
    /// Быстрый путь: движок отдаёт модель видеокарте одной записью (`draw.model`), только если
    /// блок ни разу не позвал `spin`/`still`. Поэтому поворот держим здесь и ставим его в позу.
    /// `None` — путь выключен, `Some(None)` — деталь стоит.
    static FAST: std::cell::Cell<Option<Option<Turn>>> = const { std::cell::Cell::new(None) };
}

/// Быстрый путь до конца жизни значения. В сцене Ponder — None.
pub(crate) struct FastGuard(());

impl Drop for FastGuard {
    fn drop(&mut self) {
        slow();
    }
}

pub(crate) fn fast() -> Option<FastGuard> {
    if crate::ponder::show::frame().is_some() || crate::ponder::scene_rendering() {
        return None;
    }
    FAST.set(Some(None));
    Some(FastGuard(()))
}

/// Выключить быстрый путь: дальше крутит движок.
fn slow() {
    FAST.set(None);
}

/// [`spin`] для деталей, которые рисует только [`draw_model`]. Звать, пока поза не повёрнута.
pub(crate) fn turn(draw: &mut dyn mod_api::BlockEntityDrawContext, axis: [f32; 3], pivot: [f32; 3], rate: f32, phase: f32) {
    if FAST.get().is_some() {
        FAST.set(Some(Some(Turn { axis, pivot, rate, phase })));
    } else {
        spin(draw, axis, pivot, rate, phase);
    }
}

/// Дальше детали стоят (после [`turn`]).
pub(crate) fn rest(draw: &mut dyn mod_api::BlockEntityDrawContext) {
    if FAST.get().is_some() {
        FAST.set(Some(None));
    } else {
        draw.still();
    }
}

/// Модель блока, у которого blockstate — это она же, повёрнутая по оси.
fn whole_model(block: &str) -> Option<&'static str> {
    match block {
        "create:shaft" => Some("create:block/shaft"),
        "create:cogwheel" => Some("create:block/cogwheel"),
        "create:large_cogwheel" => Some("create:block/large_cogwheel"),
        _ => None,
    }
}

/// Вращение в градусах за тик; в сцене Ponder — по её часам.
pub(crate) fn spin(draw: &mut dyn mod_api::BlockEntityDrawContext, axis: [f32; 3], pivot: [f32; 3], rate: f32, phase: f32) {
    slow();
    match crate::ponder::show::frame() {
        Some(f) => draw.spin(axis, pivot, 0.0, ((f.clock as f64 + f64::from(f.partial)) * f64::from(rate) % 360.0) as f32 + phase),
        None => draw.spin(axis, pivot, rate, phase),
    }
}

pub(crate) fn draw_scene_model(
    draw: &mut dyn mod_api::BlockEntityDrawContext,
    name: &str,
    steps: &[(usize, f32)],
) {
    if let Some(model) = model_ref(name) {
        submit_scene_model(draw, model, steps);
    }
}

fn submit_scene_model(
    draw: &mut dyn mod_api::BlockEntityDrawContext,
    model: ModelRef,
    steps: &[(usize, f32)],
) {
    push_model_pose(draw, steps);
    let _ = draw.model(model, 0xffff_ffff);
    draw.pop();
}

// ───────────────────────── модели ─────────────────────────

static MODELS: std::sync::LazyLock<Mutex<HashMap<&'static str, ModelRef>>> = std::sync::LazyLock::new(Default::default);

pub(crate) fn model_ref(name: &str) -> Option<ModelRef> {
    MODELS.lock().unwrap_or_else(|e| e.into_inner()).get(name).copied()
}

/// Найти отдельные модели после загрузки ресурсов (и после каждой перезагрузки).
pub(crate) fn resolve_models(host: &dyn ClientHost) {
    let mut out = HashMap::new();
    for name in kinetics::EXTRA_MODELS.iter().copied().chain(crate::cart::visual::MODELS).chain(crate::ponder::water::models()).chain(crate::ponder::bigwater::MODELS).chain(crate::api::kinetics::models()) {
        let Ok(id) = mod_api::Identifier::parse(name) else { continue };
        match host.render_assets().model(&id) {
            Ok(m) => {
                out.insert(name, m);
            }
            Err(e) => eprintln!("physblock: модель {name} не найдена: {e:?}"),
        }
    }
    *MODELS.lock().unwrap_or_else(|e| e.into_inner()) = out;
}

// ───────────────────────── сервер: сети и тяга ─────────────────────────

static LAST_SENT: Mutex<Option<HashMap<String, (KineticMsg, u64)>>> = Mutex::new(None);

/// Кинетические блоки прошлого тика: по ним видно, какой блок добавился в сеть последним.
static KNOWN: Mutex<Option<HashMap<String, HashMap<IVec3, kinetics::Node>>>> = Mutex::new(None);

/// `RotationPropagator`: `world.destroyBlock(pos, true)`. Добыча блока на теле — у тела в мире.
fn destroy_kinetic(host: &mut dyn ServerHost, level: LevelRef, p: IVec3, on_body: Option<DVec3>) {
    let Some(c) = on_body else {
        let _ = level.destroy_block(host, p.to_array(), true, None, false);
        return;
    };
    if let Ok(Some(drops)) = level.destroy_block(host, p.to_array(), true, None, true) {
        for s in drops {
            let _ = level.spawn_item(host, c.x, c.y, c.z, s, 10);
        }
    }
}

/// Начало тика уровня `dim`: сети по блокам, отозвавшимся за прошлый тик, тяга пропеллеров
/// тел и рассылка скоростей.
pub(crate) fn server_tick(host: &mut dyn ServerHost, st: &mut State, dim: &str, level: LevelRef) {
    let ticked = kinetics::take(dim);
    let mut nodes: HashMap<IVec3, kinetics::Node> = ticked.iter().filter_map(|(p, s)| Some((*p, kinetics::parse(s)?))).collect();
    let tick = st.world(dim).tick;
    // Машины на телах: клетка участка → тело, клетка и поза.
    let mut bodies: machines::Bodies = HashMap::new();
    if nodes.keys().any(|p| plot::in_area(p.x, p.z)) {
        let world = st.world(dim);
        for (id, sub) in &world.subs {
            let (Some(base), true) = (sub.plot, sub.plot_ready) else { continue };
            let Some(pose) = world.scene.pose(*id) else { continue };
            for v in &sub.visuals {
                let p = base + v.local;
                if nodes.contains_key(&p) {
                    bodies.insert(p, (*id, v.local, pose));
                }
            }
        }
    }
    crate::api::kinetics::prepare(dim, &mut nodes);
    machines::prepare(host, dim, level, &mut nodes, &bodies, tick);
    bearing::prepare(dim, &mut nodes);
    if dim == "minecraft:overworld" {
        crate::chainconv::server_tick(host);
    }
    let mut links = crate::chainconv::take_links(dim);
    bearing::links(&*host, st.world(dim), &mut links);
    let engines = crate::engine::prepare(host, dim, level, &ticked, &mut nodes);
    let mut sequences = crate::sequencer::prepare(host, level, &mut nodes);
    kinetics::add_outer(&mut nodes);
    let known = KNOWN.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).remove(dim).unwrap_or_default();
    let (mut speeds, mut nets, mut broken) = kinetics::solve_breaking(&nodes, &links, &engines, &known);
    if crate::sequencer::step(host, level, dim, &mut nodes, &speeds, &mut sequences) {
        (speeds, nets, broken) = kinetics::solve_breaking(&nodes, &links, &engines, &known);
    }
    for p in broken {
        nodes.remove(&p);
        nodes.remove(&(p + kinetics::OUTER));
        destroy_kinetic(host, level, p, bodies.get(&p).map(|(_, local, pose)| pose.to_world(local.as_dvec3() + 0.5)));
    }
    KNOWN.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).insert(dim.to_owned(), nodes.clone());
    crate::sequencer::propagate(dim, &nets, &sequences);
    for pos in engines.keys() {
        let rpm = nets.iter().find_map(|net| net.cells.get(pos)).copied().unwrap_or(0.);
        let Some(shaft) = nodes.get(pos) else { continue };
        crate::engine::align(host, dim, level, *pos, rpm != 0. && rpm != shaft.rpm as f64, rpm, shaft.axis);
    }
    crate::mech::set_stress(dim, &nets);
    crate::kinetic_milestones::solved(host, level, &nodes, &nets, &speeds);
    bearing::server_tick(host, st, dim, level, &nodes, &speeds);
    crate::scaffold::server_tick(host, dim, level);
    crate::chute::server_tick(host, dim, level);
    cart::server_tick(host, st, dim, level);
    crate::transport::server_tick(host, st, dim, level);
    crate::vault::server_tick(host, dim, level);
    let world = st.world(dim);

    // Блоки участков — на каких телах и в каких клетках.
    let mut on_body: HashMap<IVec3, (u64, IVec3)> = HashMap::new();
    if nodes.keys().any(|p| plot::in_area(p.x, p.z)) {
        for (id, sub) in &world.subs {
            let (Some(base), true) = (sub.plot, sub.plot_ready) else { continue };
            for v in &sub.visuals {
                let p = base + v.local;
                if nodes.contains_key(&p) {
                    on_body.insert(p, (*id, v.local));
                }
                if nodes.contains_key(&(p + kinetics::OUTER)) {
                    on_body.insert(p + kinetics::OUTER, (*id, v.local + kinetics::OUTER));
                }
            }
        }
    }

    crate::propellers::server_tick(host, world, dim, level, &nodes, &speeds, &on_body);
    crate::api::bodies::server_tick(host, world, dim, level);
    let addon_stall = crate::api::contraptions::server_tick(host, world, dim, level);
    let actor_speeds = crate::actors::server_tick(host, world, dim, level, &nodes, &speeds, &on_body, tick);
    crate::actors::add_stalled(dim, addon_stall);
    crate::elevator::server_tick(host, dim, level);
    crate::mounted::server_tick(host, world, dim, level);
    crate::railway::train::doors::contraptions(host, level, dim, world);
    crate::deployer::server_tick(host, world, dim, level, &nodes, &speeds, &on_body);
    crate::fluids::server_tick(host, dim, level, &nodes, &speeds, &on_body);
    crate::crafter::server_tick(host, dim, level, &ticked, &speeds, tick);
    crate::rope::server_tick(host, world, dim, level, &speeds);
    crate::wheel::server_tick(host, world, dim, level, &nodes, &speeds, &on_body);
    if tick % 20 == 0 {
        crate::deployer::sweep(host, dim, level);
        crate::sawing::sweep(&*host, dim, level);
        crate::processing::sweep(&*host, dim, level);
        crate::crushing::sweep(host, dim, level);
        crate::ejector::sweep(&*host, dim, level);
        crate::arm::sweep(&*host, dim, level);
        crate::chainconv::sweep(host, dim, level);
        crate::fluids::sweep(&*host, dim, level);
    }

    let mut msg = KineticMsg { dim: dim.to_owned(), world: Vec::new(), bodies: Vec::new(), blocks: Vec::new(), bearings: bearing::net(dim, world), carts: world.subs.iter().filter(|(_, s)| s.cart.is_some()).map(|(id, _)| *id as i64).collect(), nets: Vec::new(), plots: Vec::new() };
    // Сети с нагрузкой — клиенту для инженерных очков.
    for n in &nets {
        let mut cells: Vec<kinetics::KinCell> = n
            .cells
            .iter()
            .filter_map(|(p, s)| {
                let (body, c) = match on_body.get(p) {
                    Some(&(id, local)) => (id as i64, local),
                    None if !plot::in_area(p.x, p.z) => (0, *p),
                    None => return None,
                };
                Some(kinetics::KinCell { body, x: c.x, y: c.y, z: c.z, speed: *s as f32 })
            })
            .collect();
        if cells.is_empty() {
            continue;
        }
        cells.sort_by_key(|c| (c.body, c.x, c.y, c.z));
        msg.nets.push(kinetics::KinNet { stress: n.stress.stress as f32, capacity: n.stress.capacity as f32, cells });
    }
    msg.nets.sort_by_key(|n| (n.cells[0].body, n.cells[0].x, n.cells[0].y, n.cells[0].z));
    // Блоки Create на телах — клиенту для подсказок и меню.
    let on_client = |s: &str| crate::api::known(s);
    for (id, sub) in &world.subs {
        if let Some(b) = sub.plot.filter(|_| sub.plot_ready) {
            msg.plots.push(kinetics::KinPlot { body: *id as i64, x: b.x, y: b.y, z: b.z });
        }
        for v in &sub.visuals {
            let Some(s) = host.block_state_string(v.state) else { continue };
            if on_client(&s) {
                let extra = match sub.plot {
                    Some(base) if kinetics::block_of(&s) == crate::burner::BURNER => {
                        crate::burner::mounted_extra(&*host, level, base + v.local)
                    }
                    Some(base) if kinetics::block_of(&s) == crate::controls::ID => crate::controls::filter_id(&*host, level, base + v.local).unwrap_or_default(),
                    Some(base) if s.starts_with(crate::deployer::DEPLOYER) => crate::deployer::filter_of(&*host, dim, base + v.local).unwrap_or_default(),
                    _ => String::new(),
                };
                if sub.clip.is_some() && !extra.is_empty() {
                    crate::railway::train::halves::remember_extra(dim, *id, v.local, &extra);
                }
                if sub.clip.is_some_and(|c| c.hidden(v.local)) {
                    continue;
                }
                msg.blocks.push(kinetics::KinBlock { body: *id as i64, x: v.local.x, y: v.local.y, z: v.local.z, state: s, extra });
            }
        }
    }
    // Вторые половины вагонов в порталах.
    for g in crate::railway::train::halves::ghosts(dim) {
        for &(p, state) in g.visuals.iter().filter(|v| !g.clip.hidden(v.0)) {
            if let Some(state) = host.block_state_string(state).filter(|s| on_client(s)) {
                msg.blocks.push(kinetics::KinBlock { body: g.id as i64, x: p.x, y: p.y, z: p.z, state, extra: g.extra(p) });
            }
        }
    }
    msg.blocks.sort_by_key(|c| (c.body, c.x, c.y, c.z));
    msg.plots.sort_by_key(|p| p.body);
    for (p, &s) in &speeds {
        if let Some(&(id, local)) = on_body.get(p) {
            // Бур и пила на теле крутятся, пока работают (без вращения от вала).
            let s = if s == 0.0 { actor_speeds.get(p).copied().unwrap_or(0.0) as f64 } else { s };
            msg.bodies.push(kinetics::KinCell { body: id as i64, x: local.x, y: local.y, z: local.z, speed: s as f32 });
        } else if !plot::in_area(p.x, p.z) {
            msg.world.push(kinetics::KinPos { x: p.x, y: p.y, z: p.z, speed: s as f32 });
        }
    }
    // У катка нет вала. Решатель не включает его в speeds, на тело передаём угол барабана.
    for (&p, &angle) in &actor_speeds {
        if nodes[&p].kind == Kind::Roller && let Some(&(id, local)) = on_body.get(&p) {
            msg.bodies.push(kinetics::KinCell { body: id as i64, x: local.x, y: local.y, z: local.z, speed: angle });
        }
    }
    msg.world.sort_by_key(|w| (w.x, w.y, w.z));
    msg.bodies.sort_by_key(|c| (c.body, c.x, c.y, c.z));
    let send = {
        let mut g = LAST_SENT.lock().unwrap_or_else(|e| e.into_inner());
        let map = g.get_or_insert_with(HashMap::new);
        // Новые игроки получают всё не позже чем через 2 с.
        let due = map.get(dim).is_none_or(|(old, at)| *old != msg || tick >= at + 40);
        if due {
            map.insert(dim.to_owned(), (msg.clone(), tick));
        }
        due
    };
    if send && let Some(tok) = TO_CLIENT_KIN.get() {
        for p in level_players(&*host, level) {
            let _ = tok.send(host, p, &msg);
        }
    }
    mech::server_tick(host, st, dim, level, &nodes, &speeds, &on_body);
    machines::server_tick(host, dim, level, &nodes, &speeds, &bodies, tick);
    beltinv::server_tick(host, dim, level, &nodes, &speeds, tick);
    send_glue(host, dim, level, tick);
}

pub(crate) fn clear() {
    kinetics::clear();
    crate::api::kinetics::clear();
    crate::api::contraptions::clear();
    *KNOWN.lock().unwrap_or_else(|e| e.into_inner()) = None;
    bearing::clear();
    crate::propellers::clear();
    crate::sequencer::clear();
    elevator::clear();
    cart::clear();
    crate::actors::clear();
    *LAST_SENT.lock().unwrap_or_else(|e| e.into_inner()) = None;
    *GLUE.lock().unwrap_or_else(|e| e.into_inner()) = None;
    crate::super_glue::clear();
    crate::kinetic_milestones::clear();
    UI_ACTIONS.lock().unwrap_or_else(|e| e.into_inner()).clear();
    crate::assembler::clear();
}

// ───────────────────────── медовый клей ─────────────────────────

/// Склеенная область (клетки включительно).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct GlueBox {
    pub(crate) lo: IVec3,
    pub(crate) hi: IVec3,
    /// Медовый клей Simulated (`HoneyGlueEntity`); иначе — суперклей Create.
    pub(crate) honey: bool,
}

impl GlueBox {
    /// Область суперклея.
    pub(crate) fn new(a: IVec3, b: IVec3) -> Self {
        GlueBox { lo: a.min(b), hi: a.max(b), honey: false }
    }
    /// Склеены ли ею хоть две соседние клетки постройки.
    pub(crate) fn bonds(&self, cells: &HashSet<IVec3>) -> bool {
        cells.iter().any(|&p| self.contains(p) && [IVec3::X, IVec3::Y, IVec3::Z].iter().any(|&d| self.contains(p + d) && cells.contains(&(p + d))))
    }
    /// `minimisedGlue` (`Contraption.removeBlocksFromWorld`): область суперклея обрезается по
    /// уехавшим блокам, а из одного блока — пропадает. Иначе после разборки она висит в воздухе.
    pub(crate) fn cropped(&self, cells: impl Iterator<Item = IVec3>) -> Option<Self> {
        if self.honey {
            return Some(*self);
        }
        let (lo, hi) = cells.filter(|p| self.contains(*p)).map(|p| (p, p)).reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))?;
        (lo != hi).then_some(GlueBox { lo, hi, honey: false })
    }
    /// Та же область после переноса: клетка → клетка.
    pub(crate) fn map(&self, f: impl Fn(IVec3) -> IVec3) -> Self {
        GlueBox { honey: self.honey, ..Self::new(f(self.lo), f(self.hi)) }
    }
    pub(crate) fn shift(&self, d: IVec3) -> Self {
        GlueBox { lo: self.lo + d, hi: self.hi + d, honey: self.honey }
    }
    pub(crate) fn tag(&self) -> String {
        let h = if self.honey { "h_" } else { "" };
        format!("pbgbox_{h}{}_{}_{}_{}_{}_{}", self.lo.x, self.lo.y, self.lo.z, self.hi.x, self.hi.y, self.hi.z)
    }
    pub(crate) fn from_tag(t: &str) -> Option<Self> {
        let t = t.strip_prefix("pbgbox_")?;
        let (t, honey) = t.strip_prefix("h_").map_or((t, false), |t| (t, true));
        let v: Vec<i32> = t.split('_').map(|x| x.parse().ok()).collect::<Option<_>>()?;
        (v.len() == 6).then(|| GlueBox { lo: IVec3::new(v[0], v[1], v[2]), hi: IVec3::new(v[3], v[4], v[5]), honey })
    }
    pub(crate) fn contains(&self, p: IVec3) -> bool {
        p.cmpge(self.lo).all() && p.cmple(self.hi).all()
    }
}

#[derive(Default)]
struct Glue {
    /// Измерение → области (читаются с marker-сущностей при первом обращении).
    boxes: HashMap<String, Vec<GlueBox>>,
    /// Измерения, чьи области поменялись и ещё не разосланы.
    dirty: HashSet<String>,
}

static GLUE: Mutex<Option<Glue>> = Mutex::new(None);

pub(crate) fn glue_boxes(host: &dyn ServerHost, dim: &str) -> Vec<GlueBox> {
    let mut g = GLUE.lock().unwrap_or_else(|e| e.into_inner());
    let glue = g.get_or_insert_with(Glue::default);
    if let Some(b) = glue.boxes.get(dim) {
        return b.clone();
    }
    let mut out = Vec::new();
    if let Some(all) = level_of(host, dim).and_then(|l| l.all_entities(host)) {
        for e in all {
            let Some(tags) = e.tags(host) else { continue };
            if !tags.iter().any(|t| t == "pbglue") {
                continue;
            }
            out.extend(tags.iter().filter_map(|t| GlueBox::from_tag(t)));
        }
    }
    glue.boxes.insert(dim.to_owned(), out.clone());
    out
}

pub(crate) fn add_glue(host: &mut dyn ServerHost, dim: &str, b: GlueBox) {
    glue_boxes(&*host, dim);
    let c = (b.lo.as_dvec3() + b.hi.as_dvec3() + 1.0) * 0.5;
    plotsrv::run_logged(
        host,
        &format!("execute in {dim} run summon minecraft:marker {:.1} {:.1} {:.1} {{Tags:[\"pbglue\",\"{}\"]}}", c.x, c.y, c.z, b.tag()),
    );
    record_verified_glue(dim, b);
}

pub(crate) fn record_verified_glue(dim: &str, b: GlueBox) {
    let mut g = GLUE.lock().unwrap_or_else(|e| e.into_inner());
    let glue = g.get_or_insert_with(Glue::default);
    glue.boxes.entry(dim.to_owned()).or_default().push(b);
    glue.dirty.insert(dim.to_owned());
}

pub(crate) fn invalidate_glue(dim: &str) {
    let mut g = GLUE.lock().unwrap_or_else(|e| e.into_inner());
    let glue = g.get_or_insert_with(Glue::default);
    glue.boxes.remove(dim);
    glue.dirty.insert(dim.to_owned());
}

// The physical assembler consumes geometry as part of body migration. Player
// removal instead checks a live typed marker and never uses this batch helper.
pub(crate) fn remove_glue(host: &mut dyn ServerHost, dim: &str, b: GlueBox) {
    plotsrv::run_logged(host, &format!("execute in {dim} run kill @e[type=minecraft:marker,tag={}]", b.tag()));
    let mut g = GLUE.lock().unwrap_or_else(|e| e.into_inner());
    let glue = g.get_or_insert_with(Glue::default);
    if let Some(list) = glue.boxes.get_mut(dim) {
        list.retain(|x| *x != b);
    }
    glue.dirty.insert(dim.to_owned());
}

/// Склейки тела в его сетке: ещё не записанные и стоящие метками на участке.
pub(crate) fn body_glue(host: &dyn ServerHost, dim: &str, sub: &SubLevel) -> Vec<GlueBox> {
    let mut out = sub.taken_glue();
    if let Some(base) = sub.plot {
        let slot = plot::slot_of(base);
        out.extend(
            glue_boxes(host, dim)
                .into_iter()
                .filter(|b| plot::in_area(b.lo.x, b.lo.z) && plot::slot_of(b.lo) == slot && sub.visuals.iter().any(|v| b.contains(base + v.local)))
                .map(|b| b.shift(-base)),
        );
    }
    out
}

/// Склеенные области — игрокам уровня (их рисует клиент): сразу после изменения и раз в
/// 2 с для вошедших.
fn send_glue(host: &mut dyn ServerHost, dim: &str, level: LevelRef, tick: u64) {
    let changed = {
        let mut g = GLUE.lock().unwrap_or_else(|e| e.into_inner());
        g.get_or_insert_with(Glue::default).dirty.remove(dim)
    };
    if !changed && tick % 40 != 0 {
        return;
    }
    if tick % 40 == 0 {
        // Метки клея грузятся вместе с чанками, позже первого обращения к кешу (вход в мир):
        // перечитать их из мира.
        let mut g = GLUE.lock().unwrap_or_else(|e| e.into_inner());
        g.get_or_insert_with(Glue::default).boxes.remove(dim);
    }
    let Some(tok) = TO_CLIENT_GLUE.get() else { return };
    let boxes = glue_boxes(&*host, dim)
        .into_iter()
        .map(|b| NetGlue { honey: b.honey, x0: b.lo.x, y0: b.lo.y, z0: b.lo.z, x1: b.hi.x, y1: b.hi.y, z1: b.hi.z })
        .collect();
    let msg = GlueMsg { dim: dim.to_owned(), boxes };
    for p in level_players(&*host, level) {
        let _ = tok.send(host, p, &msg);
    }
}

// ───────────────────────── действия из интерфейса ─────────────────────────

/// Действия игроков из интерфейса Create (пакеты), выполняются в тике их уровня.
static UI_ACTIONS: Mutex<Vec<(PlayerRef, UiMsg)>> = Mutex::new(Vec::new());

pub(crate) fn queue_ui(player: PlayerRef, msg: UiMsg) {
    let mut q = UI_ACTIONS.lock().unwrap_or_else(|e| e.into_inner());
    if q.len() < 256 {
        q.push((player, msg));
    }
}

/// Насколько далеко игрок может дотянуться до клетки (с запасом на задержку).
const UI_REACH: f64 = 9.0;

fn player_near(host: &dyn ServerHost, p: PlayerRef, center: DVec3) -> bool {
    p.entity().eye_position(host).is_some_and(|e| v3(e).distance(center) <= UI_REACH)
}

/// Куда действие: клетка мира или клетка тела, переведённая на его участок. Ответ —
/// настоящая позиция блока (в мире или на участке) и где он виден (центр в мире).
fn ui_target(st: &mut State, dim: &str, m: &UiMsg) -> Option<(IVec3, DVec3)> {
    if m.body == 0 {
        // Экраны блоков тел присылают их настоящую клетку на участке.
        if plot::in_area(m.pos().x, m.pos().z) {
            return plot::body_at(dim, m.pos()).map(|_| (m.pos(), plot::seen_center(m.pos())));
        }
        return Some((m.pos(), m.pos().as_dvec3() + 0.5));
    }
    let world = st.worlds.get(dim)?;
    let id = m.body as u64;
    let sub = world.subs.get(&id)?;
    let (Some(base), true) = (sub.plot, sub.plot_ready) else { return None };
    let pose = world.scene.pose(id)?;
    Some((base + m.pos(), pose.to_world(m.pos().as_dvec3() + 0.5)))
}

pub(crate) fn play_cmd(host: &mut dyn ServerHost, dim: &str, sound: &str, at: IVec3, volume: f32, pitch: f32) {
    play_at(host, dim, sound, at.as_dvec3() + 0.5, volume, pitch);
}

pub(crate) fn play_at_pub(host: &mut dyn ServerHost, dim: &str, sound: &str, c: DVec3, volume: f32, pitch: f32) {
    play_at(host, dim, sound, c, volume, pitch);
}

/// `ValueSettingsBehaviour.playFeedbackSound`.
fn feedback(host: &mut dyn ServerHost, dim: &str, at: DVec3) {
    play_at(host, dim, "minecraft:entity.item_frame.add_item", at, 0.25, 2.0);
    play_at(host, dim, "minecraft:block.note_block.iron_xylophone", at, 0.03, 1.125);
}

pub(crate) fn play_at(host: &mut dyn ServerHost, dim: &str, sound: &str, c: DVec3, volume: f32, pitch: f32) {
    let c = plot::plot_to_world(c.to_array()).map_or(c, |(_, w)| w);
    for (sound, volume, pitch) in crate::sounds::parts(sound, volume, pitch) {
        plotsrv::run_logged(host, &format!("execute in {dim} run playsound {sound} block @a {} {} {} {volume} {pitch}", c.x, c.y, c.z));
    }
}

/// Число блока аддона с окошка на грани `face` (`api::values::Amount`).
pub(crate) fn apply_amount(host: &mut dyn ServerHost, dim: &str, level: LevelRef, p: PlayerRef, pos: IVec3, center: DVec3, face: IVec3, value: i32) {
    let Some(s) = level.block_state(&*host, pos.to_array()).and_then(|b| host.block_state_string(b)) else { return };
    let Some(set) = crate::api::values::amount(kinetics::block_of(&s)) else { return };
    if p.may_build(&*host) != Some(true) || p.is_spectator(&*host) != Some(false) {
        return;
    }
    let Some(be) = host.block_entity(level, pos.to_array()) else { return };
    let Some(data) = be.data(&*host) else { return };
    let key = set.key_at(&s, face.to_array());
    let new = set.clamp(value);
    if new == crate::api::values::stored(&data, set, key) && data.get(&key.into()).is_some() {
        return;
    }
    let mut change = mod_api::Compound::new();
    change.insert(key.into(), mod_api::Tag::Int(new));
    if be.merge_data(host, change).unwrap_or(false) {
        feedback(host, dim, center);
    }
}

/// Значение окошка `kind` блока `pos` (`ValueSettingsBehaviour.setValueSettings`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_value(host: &mut dyn ServerHost, dim: &str, level: LevelRef, p: PlayerRef, pos: IVec3, center: DVec3, kind: u8, value: i32) {
    match kind {
        createui::UI_RPM => {
            let Some(s) = level.block_state(&*host, pos.to_array()).and_then(|b| host.block_state_string(b)) else { return };
            if crate::valve::is_handle(kinetics::block_of(&s)) {
                if crate::valve::set_angle(dim, pos, value) {
                    feedback(host, dim, center);
                }
                return;
            }
            let controller = kinetics::block_of(&s) == crate::kinetic_milestones::CONTROLLER;
            if controller && (p.may_build(&*host) != Some(true) || p.is_spectator(&*host) != Some(false)) {
                return;
            }
            let controller_be = if controller { host.block_entity(level, pos.to_array()) } else { None };
            if kinetics::block_of(&s) != "create:creative_motor" && !controller {
                return;
            }
            let most = if controller { kinetics::MOTOR_MAX.min(cfg::MAX_ROTATION_SPEED.get()) } else { kinetics::MOTOR_MAX };
            let v = value.clamp(-most, most);
            // У регулятора 0 — «стоп» (`targetSpeed` от −256 до 256).
            let v = if v == 0 && !controller { 1 } else { v };
            let new = plotsrv::with_prop(&s, "rpm", &kinetics::rpm_name(v));
            if new != s && set_state(host, dim, pos.to_array(), &new) {
                if controller_be.is_some() {
                    crate::kinetic_milestones::target_changed(host, level, pos, controller_be, v);
                }
                feedback(host, dim, center);
            }
        }
        createui::UI_BATCH => {
            if p.may_build(&*host) == Some(true) && p.is_spectator(&*host) == Some(false)
                && level.block_state(&*host, pos.to_array()).and_then(|b| host.block_state_string(b))
                    .is_some_and(|s| kinetics::block_of(&s) == crate::ejector::EJECTOR)
            {
                if crate::ejector::set_batch(host, dim, pos, value) {
                    feedback(host, dim, center);
                }
            }
        }
        createui::UI_DIODE => crate::redstone::set_interval(host, level, dim, pos, value / 100, value % 100),
        createui::UI_STRENGTH => {
            let Some(s) = level.block_state(&*host, pos.to_array()).and_then(|b| host.block_state_string(b)) else { return };
            if kinetics::block_of(&s) == crate::wheel::MOUNT {
                if crate::wheel::set_strength(dim, pos, value) {
                    feedback(host, dim, center);
                }
            }
        }
        createui::UI_MODE => {
            let Some(s) = level.block_state(&*host, pos.to_array()).and_then(|b| host.block_state_string(b)) else { return };
            if kinetics::block_of(&s) == crate::engine::ID && (!p.may_build(host).unwrap_or(false) || !crate::engine::can_configure(host, level, pos, &s)) {
                return;
            }
            if kinetics::block_of(&s) == crate::roller::ID {
                crate::roller::configure(host, level, pos, p, Some(value));
                return;
            }
            let Some(set) = bearing::mode_set(kinetics::block_of(&s)) else { return };
            let Some(&(id, _)) = set.values.get(value.max(0) as usize) else { return };
            let new = plotsrv::with_prop(&s, set.prop, id);
            if new != s && set_state(host, dim, pos.to_array(), &new) {
                if kinetics::block_of(&s) == crate::tunnel::BRASS {
                    crate::tunnel::mode_set(host, dim, level, pos, id);
                }
                feedback(host, dim, center);
            }
        }
        _ => {}
    }
}

/// Выполнить действия игроков уровня `level`.
pub(crate) fn run_ui(host: &mut dyn ServerHost, st: &mut State, level: LevelRef) {
    let mine: Vec<(PlayerRef, UiMsg)> = {
        let mut q = UI_ACTIONS.lock().unwrap_or_else(|e| e.into_inner());
        let (mine, rest): (Vec<_>, Vec<_>) = q.drain(..).partition(|(p, _)| p.level(&*host) == Some(level));
        *q = rest.into_iter().filter(|(p, _)| p.level(&*host).is_some()).collect();
        mine
    };
    for (p, m) in mine {
        let Some(dim) = level.dimension().id(&*host) else { continue };
        if m.kind == crate::railway::operations::schedule::EDIT { crate::railway::operations::schedule::save_edit(host,p,&m); continue; }
        if m.kind == createui::UI_CLIPBOARD { crate::clipboard::save(host,level,p,&m); continue; }
        if m.kind == createui::UI_SUGGEST { crate::suggest::answer(host, level, p, &m); continue; }
        if m.kind == createui::UI_ELEVATOR { crate::elevator::edit(host, level, p, &m); continue; }
        if m.kind == crate::railway::curve_break::UI { crate::railway::curve_break::destroy(host, level, p, &m); continue; }
        if m.kind == createui::UI_SHAPER { crate::worldshaper::configure(host, p, &m); continue; }
        if m.kind==createui::UI_TRAIN_THROTTLE {
            crate::railway::train::hud::apply(p,m.body,m.value);
            continue;
        }
        if m.kind == crate::railway::train::controls::INPUT {
            crate::railway::train::controls::accept(p,m.body,m.value);continue
        }
        if m.kind == createui::UI_ZIPLINE {
            crate::rope::from_player(host, st.world(&dim), &dim, level, p, m.pos(), m.value);
            continue;
        }
        let uuid = p.uuid();
        if m.kind == createui::UI_STRESS_OBSERVED {
            if m.body == 0 && !plot::in_area(m.pos().x, m.pos().z) {
                crate::kinetic_milestones::observe(host, level, p, m.pos());
            }
            continue;
        }
        if m.kind == createui::UI_GLUE_CANCEL {
            crate::super_glue::cancel(uuid);
            continue;
        }
        if m.kind == createui::UI_GLUE_DEL {
            if m.body == 0 {
                let scene = st.worlds.get(&dim).map(|w| &w.scene);
                let expected = GlueBox::new(m.pos(), m.other());
                crate::glue_removal::remove(host, level, p, Some(expected), scene);
            }
            continue;
        }
        if m.kind == createui::UI_HONEY {
            crate::honey::change(host, st.world(&dim), level, &dim, p, &m);
            continue;
        }
        let Some((pos, center)) = ui_target(st, &dim, &m) else { continue };
        if m.kind == createui::UI_GLUE_ADD {
            // Угол бывает и в воздухе, и далеко: область до 48 по стороне.
            if p.entity().eye_position(&*host).is_some_and(|e| v3(e).distance(center) <= 128.0) {
                crate::honey::spawn(host, level, &dim, p, &m, pos - m.pos());
            }
            continue;
        }
        if !player_near(&*host, p, center) {
            continue;
        }
        match m.kind {
            createui::UI_PLACE => ui_place(host, &dim, level, p, &m, pos, center),
            crate::railway::station::EDIT => crate::railway::station::edit(host,level,p,pos,&m),
            createui::UI_AMOUNT => apply_amount(host, &dim, level, p, pos, center, IVec3::new(m.a, m.b, m.c), m.value),
            createui::UI_TRACK_EXTEND => crate::railway::set_extended(host,p,m.value==1),
            createui::UI_RPM | createui::UI_BATCH | createui::UI_DIODE | createui::UI_STRENGTH | createui::UI_MODE => {
                if m.kind == createui::UI_MODE && m.a == 1 && crate::contraption::is_chassis(kinetics::block_of(&crate::transport::state_at(&*host, level, pos))) {
                    if crate::chassisrange::apply_group(host, &dim, level, pos, m.value) {
                        feedback(host, &dim, center);
                    }
                    continue;
                }
                apply_value(host, &dim, level, p, pos, center, m.kind, m.value);
            }
            createui::UI_THRESHOLD => crate::detector::configure(host,level,&dim,pos,&m),
            createui::UI_GAUGE => crate::factory::ui(host, level, p, pos, &m),
            createui::UI_CONTROLLER => crate::controller::ui(host, level, p, &m),
            createui::UI_SEQUENCE => crate::sequencer::configure(host, level, &dim, pos, &m.state),
            createui::UI_DISPLAY_LINK => crate::displaylink::ui(host, level, p, pos, &m),
            createui::UI_SHORT => {
                crate::shop::set_price(host, level, pos, p, None);
                crate::tunnel::short_interact(host, level, pos, p, IVec3::new(m.a, m.b, m.c));
                crate::transport::smart_short_interact(host, level, pos, p);
                crate::hatch::short_interact(host, level, pos, p, IVec3::new(m.a, m.b, m.c));
                crate::controls::short_interact(host, level, pos, p);
                crate::roller::configure(host, level, pos, p, None);
                crate::railway::operations::filter(host, level, p, pos);
                crate::redstone::short_interact(host, level, &dim, pos, p);
                crate::valve::short_interact(host, level, &dim, pos, p);
                crate::valuesettings::short_interact(host, level, &dim, pos, p);
                crate::valuesettings::addon_click(host, level, pos, p);
            }
            createui::UI_FILTER if crate::shop::cloth(kinetics::block_of(&crate::transport::state_at(host, level, pos))) => {
                crate::shop::set_price(host, level, pos, p, Some(m.value));
            }
            createui::UI_FILTER => crate::transport::smart_set_amount(host, level, pos, p, m.value / 100, m.value % 100),
            createui::UI_LEVER => crate::assembler::from_player(host, level, &dim, p, pos, center),
            _ => {}
        }
    }
}

/// Поставить блок по подсказке установки: игрок держит этот блок, место свободно и рядом.
fn ui_place(host: &mut dyn ServerHost, dim: &str, level: LevelRef, p: PlayerRef, m: &UiMsg, pos: IVec3, center: DVec3) {
    let node = kinetics::parse(&m.state);
    let block = kinetics::block_of(&m.state).to_owned();
    // Парус по подсказке: только белый парус или рама, куда-то смотрящие.
    let sail = (block == "create:white_sail" || block == "create:sail_frame")
        .then(|| kinetics::prop(&m.state, "facing").and_then(kinetics::facing_axis))
        .flatten()
        .map(|(a, d)| format!("{block}[facing={}]", mech::facing_name(a, d)));
    // Шток и рельс по подсказке (`PoleHelper`): блок с направлением соседа.
    let pole = matches!(block.as_str(), "create:piston_extension_pole" | "create:gantry_shaft")
        .then(|| kinetics::prop(&m.state, "facing").and_then(kinetics::facing_axis))
        .flatten()
        .map(|(a, d)| format!("{block}[facing={}]", mech::facing_name(a, d)));
    let sail = sail.or(pole);
    let node = if block == "create:gantry_shaft" { None } else { node };
    if node.is_none() && sail.is_none() {
        return;
    }
    let here = level.block_state(&*host, pos.to_array()).and_then(|b| host.block_state_string(b));
    if !here.as_deref().is_some_and(|s| createui::replaceable(kinetics::block_of(s))) {
        return;
    }
    let living = mod_api::LivingRef::new(p.entity());
    let Some(hand) = [Hand::Main, Hand::Off].into_iter().find(|&h| {
        living.hand_item(&*host, h).is_some_and(|s| {
            host.item_block(s.item())
                .and_then(|b| host.block_state_default(b))
                .and_then(|d| host.block_state_string(d))
                .is_some_and(|d| kinetics::block_of(&d) == block)
        })
    }) else {
        return;
    };
    // Состояние — то, что прислал клиент, но собранное заново из разобранного узла.
    let state = match (node, &sail) {
        (Some(n), _) => kinetics::state_string(&n),
        (None, Some(s)) => s.clone(),
        (None, None) => return,
    };
    let state = if block == "create:gantry_shaft" {
        let f = kinetics::prop(&state, "facing").and_then(kinetics::facing_axis).map_or(IVec3::Y, |(a, d)| kinetics::unit(a) * d);
        let at = |q: IVec3| level.block_state(&*host, q.to_array()).and_then(|b| host.block_state_string(b));
        gantry_part(&state, at(pos + f).as_deref(), at(pos - f).as_deref())
    } else {
        state
    };
    if !set_state(host, dim, pos.to_array(), &state) {
        return;
    }
    if !creative(&*host, Some(p)) {
        if let Some(stack) = living.hand_item(&*host, hand) {
            let _ = living.set_hand_item(host, hand, stack.shrink(1));
        }
    }
    if node.is_some_and(|n| matches!(n.kind, Kind::Cog | Kind::LargeCog)) {
        crate::advancements::cog_placed(host, level, pos.to_array(), p);
    }
    let sound = match node.map(|n| n.kind) {
        None if block == "create:sail_frame" => "minecraft:block.scaffolding.place",
        None if block == "create:piston_extension_pole" => "minecraft:block.wood.place",
        None if block == "create:gantry_shaft" => "minecraft:block.metal.place",
        None => "minecraft:block.wool.place",
        Some(Kind::Propeller { andesite: false } | Kind::Cog | Kind::LargeCog) => "minecraft:block.wood.place",
        Some(_) => "minecraft:block.metal.place",
    };
    play_at(host, dim, sound, center, 1.0, 0.8);
    let _ = living.swing(host, hand, false);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ponder_parts_submit_atlas_models_under_the_same_centered_pose() {
        #[derive(Default)]
        struct SceneDraw {
            levels: i32,
            turns: Vec<([f32; 3], f32, [f32; 3])>,
            models: Vec<(ModelRef, u32)>,
        }
        impl mod_api::BlockEntityDrawContext for SceneDraw {
            fn push(&mut self) {
                self.levels += 1;
            }
            fn pop(&mut self) {
                self.levels -= 1;
            }
            fn rotate_about(&mut self, axis: [f32; 3], degrees: f32, pivot: [f32; 3]) {
                assert_eq!(self.levels, 1);
                self.turns.push((axis, degrees, pivot));
            }
            fn model(&mut self, model: ModelRef, tint: u32) -> Result<(), mod_api::ModelError> {
                assert_eq!(self.levels, 1);
                self.models.push((model, tint));
                Ok(())
            }
            fn terrain_model(
                &mut self,
                _: ModelRef,
                _: mod_api::TerrainModelOptions<'_>,
            ) -> Result<(), mod_api::TerrainModelError> {
                panic!("terrain-array vertices cannot be submitted to a Ponder scene")
            }
        }
        let mut draw = SceneDraw::default();
        let original = mod_api::__private::built::model_ref(1, 2);
        submit_scene_model(&mut draw, original, &[(1, -90.), (0, 0.), (2, 90.)]);
        assert_eq!(draw.levels, 0);
        assert_eq!(draw.turns, [([0., 1., 0.], -90., [0.5; 3]), ([0., 0., 1.], 90., [0.5; 3])]);
        assert_eq!(draw.models, [(original, 0xffff_ffff)]);
    }

    /// Рукоятка — одно основание и одна ручка: в мире, в Ponder и на постройке. `block` здесь
    /// делает то же, что игра с миксином `kin_display`: модель и всё, что он к ней добавит.
    #[test]
    fn crank_is_drawn_with_one_handle_everywhere() {
        const HANDLE: &str = "create:block/hand_crank/handle";
        #[derive(Default)]
        struct Draw {
            bases: usize,
            handles: usize,
            turned: usize,
            moved: bool,
        }
        impl mod_api::BlockEntityDrawContext for Draw {
            fn push(&mut self) {}
            fn pop(&mut self) {}
            fn still(&mut self) {}
            fn rotate_about(&mut self, _: [f32; 3], degrees: f32, _: [f32; 3]) {
                self.turned += usize::from(degrees == 123.0);
            }
            fn block(&mut self, _: mod_api::BlockKey, props: &[(&str, &str)]) -> bool {
                let get = |k: &str| props.iter().find(|(n, _)| *n == k).map(|(_, v)| (*v).to_owned());
                self.bases += 1;
                self.handles += kinetics::model_spin("create:hand_crank", get, [0.5; 3]).map_or(0, |s| s.parts.iter().filter(|p| p.model == HANDLE).count());
                self.moved |= !crate::client::drawn_by_entity();
                true
            }
            fn model(&mut self, _: ModelRef, _: u32) -> Result<(), mod_api::ModelError> {
                self.handles += 1;
                Ok(())
            }
            fn terrain_model(&mut self, _: ModelRef, _: mod_api::TerrainModelOptions<'_>) -> Result<(), mod_api::TerrainModelError> {
                self.handles += 1;
                Ok(())
            }
        }
        MODELS.lock().unwrap_or_else(|e| e.into_inner()).insert(HANDLE, mod_api::__private::built::model_ref(1, 2));
        let key = mod_api::__private::parts_installation::block_key(1);
        for (facing, handle, on_build) in [((1, 1), Some(123.0), false), ((2, -1), Some(123.0), false), ((1, -1), Some(123.0), true), ((0, 1), None, false)] {
            let mut draw = Draw::default();
            if on_build {
                crate::client::set_drawing(0xc7a3, [1, 2, 3], [0.0; 3]);
                crate::client::set_plot_camera(Some([0.0; 3]));
            }
            draw_crank(&mut draw, Some(key), facing, handle);
            // Чужая блок-сущность на теле рисует свою модель напрямую: и её не трогать.
            if on_build {
                assert!(crate::client::drawn_by_entity());
            }
            crate::client::set_plot_camera(None);
            crate::client::end_drawing();
            assert_eq!((draw.bases, draw.handles, draw.moved), (1, 1, false), "{facing:?}, постройка: {on_build}");
            assert_eq!(draw.turned, usize::from(handle.is_some()), "ручка — своим углом");
            assert!(!crate::client::drawn_by_entity(), "после рисунка всё как было");
        }
        // Блок тела без блок-сущности: ручку добавляет сам миксин, и она тоже одна.
        let spin = kinetics::model_spin("create:hand_crank", |k| (k == "facing").then(|| "north".to_owned()), [0.5; 3]).unwrap();
        assert_eq!(spin.parts.iter().filter(|p| p.model == HANDLE).count(), 1);
    }

    /// Сквозь `kin_display` проходит каждый `draw.block`: в обход `client::draw_block` к модели
    /// снова добавятся детали, а на постройке она уедет.
    #[test]
    fn every_block_model_of_an_entity_goes_through_draw_block() {
        fn walk(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
            for e in std::fs::read_dir(dir).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() { walk(&p, out) } else if p.extension().is_some_and(|x| x == "rs") { out.push(p) }
            }
        }
        let mut files = Vec::new();
        walk(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut files);
        assert!(files.len() > 100);
        for f in files.iter().filter(|f| !f.ends_with("src/client.rs")) {
            let text = std::fs::read_to_string(f).unwrap();
            for (i, line) in text.lines().enumerate() {
                let direct = line.match_indices(concat!(".bl", "ock(")).any(|(at, _)| {
                    let owner = line[..at].rsplit(|c: char| !c.is_alphanumeric() && c != '_').next();
                    matches!(owner, Some("d" | "draw"))
                });
                assert!(!direct || line.trim_start().starts_with("//"), "{}:{}", f.display(), i + 1);
            }
        }
    }

    #[test]
    fn glue_boxes_roundtrip() {
        let a = GlueBox::new(IVec3::new(-3, 60, 5), IVec3::new(2, 64, 9));
        assert_eq!(GlueBox::from_tag(&a.tag()), Some(a));
        let b = GlueBox::new(IVec3::new(3, 65, 10), IVec3::new(4, 66, 11));
        let honey = GlueBox { honey: true, ..b };
        assert_eq!(GlueBox::from_tag(&honey.tag()), Some(honey));
        let c = GlueBox::new(IVec3::new(4, 60, 5), IVec3::new(5, 60, 5));
        assert_eq!(c.shift(IVec3::X).lo.x, 5);
        assert!(a.contains(IVec3::new(0, 62, 7)));
        // Область 1×3×1, из постройки в ней два нижних блока; ни одной пары — клей остаётся в мире.
        let g = GlueBox::new(IVec3::ZERO, IVec3::Y * 2);
        let cells: HashSet<IVec3> = [IVec3::ZERO, IVec3::Y, IVec3::X].into();
        assert!(g.bonds(&cells) && !g.bonds(&[IVec3::ZERO, IVec3::X].into()));
        assert_eq!(g.cropped(cells.iter().copied()), Some(GlueBox::new(IVec3::ZERO, IVec3::Y)));
        assert_eq!(g.cropped([IVec3::ZERO].into_iter()), None);
        assert_eq!(uuid_text(0x0123_4567_89ab_cdef_0011_2233_4455_6677), "01234567-89ab-cdef-0011-223344556677");
    }
}

/// Корпус в руке на вал или шестерню (`EncasableBlock.tryEncase`): Some(латунный ли) — клик
/// забирает сервер. Одно правило для сервера и клиента (`clicks::client_takes_click`).
pub(crate) fn encases(state: &str, held: &str) -> Option<bool> {
    if !matches!(kinetics::block_of(state), "create:shaft" | "create:cogwheel" | "create:large_cogwheel") {
        return None;
    }
    match held {
        "create:andesite_casing" => Some(false),
        "create:brass_casing" => Some(true),
        _ => None,
    }
}


/// Бюджет геометрии водяных колёс на кадр. У Create их рисует Flywheel экземплярами, а здесь
/// каждое колесо — своя модель OBJ (≈3800 вершин, большое ≈6400). Тысячи колёс в поле зрения
/// переполняют буфер загрузки на видеокарту, и игра падает. Поэтому колёса дальше радиуса не
/// рисуются, а радиус сжимается, пока кадр не уложится в бюджет.
struct WheelBudget {
    used: u32,
    over: bool,
    radius: f64,
}

static WHEELS: Mutex<WheelBudget> = Mutex::new(WheelBudget { used: 0, over: false, radius: 64.0 });
/// Вершин колёс на кадр (~150 МБ).
const WHEEL_VERTS: u32 = 4_000_000;

/// Начало кадра: подстроить радиус по прошлому кадру.
pub(crate) fn wheel_frame_start() {
    let mut w = WHEELS.lock().unwrap_or_else(|e| e.into_inner());
    if w.over {
        w.radius = (w.radius * 0.8).max(8.0);
    } else if w.used < WHEEL_VERTS / 2 {
        w.radius = (w.radius + 1.0).min(64.0);
    }
    w.used = 0;
    w.over = false;
}

fn wheel_budget(host: &dyn ClientHost, pos: IVec3, large: bool) -> bool {
    let verts = if large { 6408 } else { 3828 };
    let mut w = WHEELS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(c) = host.camera() {
        let d = crate::DVec3::from_array(c.position).distance(pos.as_dvec3() + 0.5);
        if d > w.radius {
            return false;
        }
    }
    if w.used + verts > WHEEL_VERTS {
        w.over = true;
        return false;
    }
    w.used += verts;
    true
}

#[cfg(test)]
mod fast_path_tests {
    use super::*;

    #[test]
    fn turn_angle_wraps_and_keeps_phase_in_long_sessions() {
        let t = Turn { axis: [0.0, 1.0, 0.0], pivot: [0.5; 3], rate: 19.25, phase: 22.5 };
        assert!((t.degrees(0.0) - 22.5).abs() < 1e-3);
        assert!((t.degrees(10.0) - 215.0).abs() < 1e-3);
        // Целое число оборотов; за сто миллионов тиков точность та же.
        assert!((t.degrees(75.0 * 1_500_000.0) - 22.5).abs() < 1e-2);
        let back = Turn { rate: -19.25, ..t };
        assert!((0.0..360.0).contains(&back.degrees(10.0)));
    }

    #[test]
    fn fast_path_ends_with_its_guard() {
        {
            let _g = fast().expect("вне Ponder путь включён");
            assert_eq!(FAST.get(), Some(None));
        }
        assert_eq!(FAST.get(), None);
    }

    #[test]
    fn whole_models_are_registered() {
        for block in ["create:shaft", "create:cogwheel", "create:large_cogwheel"] {
            assert!(kinetics::EXTRA_MODELS.contains(&whole_model(block).unwrap()));
        }
        for m in ["create:block/crushing_wheel/block", "create:block/flywheel/block"] {
            assert!(kinetics::EXTRA_MODELS.contains(&m));
        }
    }
}

#[cfg(test)]
#[path = "create/kinetic_placement_tests.rs"]
mod kinetic_placement_tests;
