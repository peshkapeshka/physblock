//! Create Simulated (MIT) — SwivelBearingBlock, SwivelBearingBlockEntity, SwivelBearingPlateBlock,
//! SwivelBearingRenderer. Сборку, шарнир и сквозной вал держит `api::bearings::register_swivel`.
use super::*;
use crate::api::{Axis, State, opposite};
use crate::api::bearings::{self, Grip};
use crate::api::kinetics::{KineticBlock, Part, Shape, attach, client_outer_speed, directional_placement};
use crate::api::values::Modes;
use mod_api::{BlockEntityPart, BlockPart, Direction, InteractionResult, Registrar};
use std::sync::OnceLock;

pub(crate) const ID: &str = "simulated:swivel_bearing";
const PLATE: &str = "simulated:swivel_bearing_link_block";
const COG: &str = "simulated:block/swivel_bearing/ironcog";
const SHAFT: &str = "simulated:block/pedal_shaft/shaft_sixteenth";
/// Угол, который держит запертый подшипник (`TargetAngle`).
const GOAL: &str = "TargetAngle";
/// `SimBlockConfigs.maxSwivelBearingSpeed`

static CRIT: OnceLock<mod_api::ParticleKey> = OnceLock::new();

/// Разобранные ключом: ось поворота и сколько тиков ещё ждать, пока постройка встанет блоками.
type Wrenched = std::collections::HashMap<(String, IVec3), (Axis, u32)>;
static WRENCHED: std::sync::LazyLock<std::sync::Mutex<Wrenched>> = std::sync::LazyLock::new(Default::default);

/// Пора ли повернуть подшипник, и вокруг какой оси.
fn wrenched(dim: &str, pos: IVec3, assembled: bool) -> Option<usize> {
    let mut all = WRENCHED.lock().unwrap_or_else(|e| e.into_inner());
    if all.is_empty() {
        return None;
    }
    let key = (dim.to_owned(), pos);
    let (axis, left) = all.get_mut(&key)?;
    *left -= 1;
    let (axis, late) = (*axis, *left == 0);
    if late || !assembled {
        all.remove(&key);
    }
    (!assembled).then_some(match axis {
        Axis::X => 0,
        Axis::Y => 1,
        Axis::Z => 2,
    })
}

fn facing(s: &State<'_>) -> Direction {
    s.facing().unwrap_or(Direction::Up)
}

/// `LockingSetting.shouldLock`
fn locks(mode: Option<&str>, powered: bool) -> bool {
    match mode {
        Some("unlocked_always") => false,
        Some("locked_always") => true,
        Some("unlocked_default") => powered,
        _ => !powered,
    }
}

/// `limitCogSpeed` и `convertToAngular`: градусы за тик.
fn turn(cog: f64) -> f64 {
    cog.clamp(-crate::cfg::SIM_MAX_SWIVEL_BEARING_SPEED.wide(), crate::cfg::SIM_MAX_SWIVEL_BEARING_SPEED.wide()) * 0.3
}

pub(crate) fn register(r: &mut dyn Registrar) {
    let _ = CRIT.set(r.particle_key("minecraft:crit"));
    for model in [COG, SHAFT] {
        crate::api::draw::load_model(model);
    }
    KineticBlock::new(ID)
        .shape(|s| if s.is("assembled") { Shape::one(opposite(facing(s))) } else { Shape::through(s.axis().unwrap_or(Axis::Y)) })
        .outer_cog(|_| 0.0)
        .cog_stress_impact(4.0)
        .hide_shafts()
        .part(Part::up(COG).back().outer())
        .part(Part::south(SHAFT).back())
        .part(Part::south(SHAFT).when(|s| !s.is("assembled")))
        .define();
    let ty = r.block_entity_type(ID).blocks(&[ID]).build();
    attach(r, &ty);
    if let Err(e) = r.block_entity_part(&ty, Bearing) {
        eprintln!("physblock: swivel bearing not registered: {e:?}");
    }
    let plate = KineticBlock::new(PLATE).front_shaft().hide_shafts().part(Part::south(SHAFT)).register(r);
    if let Err(e) = r.block_entity_part(&plate, Plate) {
        eprintln!("physblock: bearing plate not registered: {e:?}");
    }
    Modes::icons("locking", "simulated.scroll_option.swivel_default_locked")
        .mode("locked_always", "simulated.generic.swivel_default_always_locked", [1, 10])
        .mode("locked_default", "simulated.generic.swivel_default_locked", [1, 10])
        .mode("unlocked_default", "simulated.generic.swivel_default_unlocked", [0, 10])
        .mode("unlocked_always", "simulated.generic.swivel_default_always_unlocked", [0, 10])
        .register(ID);
    bearings::register_swivel(ID, PLATE, |t| {
        if t.state.is("powered") {
            Grip::Hold { turn: turn(t.cog), stiffness: crate::cfg::SIM_SWIVEL_BEARING_STIFFNESS.wide(), damping: crate::cfg::SIM_SWIVEL_BEARING_DAMPING.wide() }
        } else {
            Grip::Free { friction: crate::cfg::SIM_SWIVEL_BEARING_FRICTION.wide() }
        }
    });
    for id in [ID, PLATE] {
        crate::api::contraptions::BlockRules::new().immovable().register(id);
    }
    // Ключ по собранному разбирает, по пластине — ничего (`PASS`).
    crate::api::wrench::on_use(ID, |host, u| {
        let assembled = u.state.is("assembled");
        if assembled {
            let who = u.player.uuid();
            bearings::toggle(&*host, u.pos, who);
            // `onWrenched`: разобранный тут же поворачивается.
            let key = (host.dimension().to_owned(), IVec3::from_array(u.pos));
            WRENCHED.lock().unwrap_or_else(|e| e.into_inner()).insert(key, (Axis::of(u.face), 200));
        }
        assembled
    });
    crate::api::wrench::on_use(PLATE, |_, _| true);
    crate::api::goggles::after(ID, goggles);
}

/// `useItemOn`: пустой рукой — собрать или разобрать.
fn click(host: &mut dyn ServerHost, click: &mod_api::BlockClick<'_>, ours: &str) -> Option<InteractionResult> {
    if click.hand != Hand::Main || click.stack.is_some_and(|s| s.count() > 0) {
        return None;
    }
    let dim = click.dimension.key().id().to_owned();
    let level = level_of(&*host, &dim)?;
    if kinetics::block_of(&crate::transport::state_at(&*host, level, IVec3::from_array(click.pos))) != ours {
        return None;
    }
    let player = host.player(click.player)?;
    if player.may_build(&*host) != Some(true) || player.entity().is_shift_key_down(&*host) == Some(true) {
        return None;
    }
    let who = player.uuid();
    bearings::toggle(&*host, click.pos, who);
    Some(InteractionResult::Success)
}

struct Bearing;

#[mod_api::horizon_part]
impl BlockPart for Bearing {
    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<mod_api::BlockState>> {
        directional_placement(level, e).map(Some)
    }

    fn use_without_item(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        click(host, e.click, ID)
    }
}

#[mod_api::horizon_part]
impl BlockEntityPart for Bearing {
    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut mod_api::BlockEntityTickEvent<'_>) {
        let Some(level) = level_of(&*host, host.dimension()) else { return };
        let state = crate::transport::state_at(&*host, level, IVec3::from_array(e.pos));
        if kinetics::block_of(&state) != ID {
            return;
        }
        if let Some(axis) = wrenched(host.dimension(), IVec3::from_array(e.pos), kinetics::prop(&state, "assembled") == Some("true")) {
            let next = crate::mech::wrench_rotated(&state, axis);
            if next != state
                && let Some(s) = host.block_state_id(&next)
            {
                let _ = level.set_block(host, e.pos, s, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS);
                return;
            }
        }
        let lock = locks(kinetics::prop(&state, "locking"), level.has_neighbor_signal(&*host, e.pos));
        if lock != (kinetics::prop(&state, "powered") == Some("true")) {
            let next = plotsrv::with_prop(&state, "powered", if lock { "true" } else { "false" });
            if let Some(s) = host.block_state_id(&next) {
                let _ = level.set_block(host, e.pos, s, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS);
            }
        }
        let (dim, pos) = (host.dimension().to_owned(), IVec3::from_array(e.pos));
        let holds = lock && kinetics::prop(&state, "assembled") == Some("true");
        let saved = match e.entity.nbt.get(&GOAL.into()) {
            Some(mod_api::Tag::Double(v)) => Some(f64::from_bits(*v)),
            _ => None,
        };
        let goal = if holds { bearing::goal(&dim, pos) } else { None };
        match (goal, saved) {
            // Мир только что загружен.
            (None, Some(angle)) if holds => bearing::set_goal(&dim, pos, angle),
            (None, Some(_)) => {
                e.entity.nbt.remove(&GOAL.into());
                *e.reply = mod_api::BlockEntityTickReply::Changed;
            }
            (Some(angle), _) if saved != Some(angle) => {
                e.entity.nbt.insert(GOAL.into(), mod_api::Tag::Double(angle.to_bits()));
                *e.reply = mod_api::BlockEntityTickReply::Changed;
            }
            _ => {}
        }
    }

    /// Причина, по которой постройка не собралась.
    fn block_entity_update_tag(&self, e: &mut mod_api::BlockEntityUpdateTagEvent<'_>) -> Option<mod_api::Compound> {
        crate::exception::update_tag(&e.entity.nbt)
    }

    fn block_entity_client_ticks(&self, _: &dyn mod_api::ClientHost, e: &mut mod_api::BlockEntityClientTicksEvent<'_>) {
        e.ticks = true;
    }

    /// `playGrindingEffect`: шестерня быстрее, чем подшипник может вертеть.
    fn block_entity_client_tick(&self, host: &mut dyn mod_api::ClientHost, e: &mut mod_api::BlockEntityClientTickEvent<'_>) {
        let (Some(key), Some(state)) = (CRIT.get(), host.block_state_string(e.state)) else { return };
        if f64::from(client_outer_speed(e.pos)).abs() <= crate::cfg::SIM_MAX_SWIVEL_BEARING_SPEED.wide() {
            return;
        }
        let pos = IVec3::from_array(e.pos);
        let f = crate::api::vec_of(facing(&State::new(&state)));
        let (body, cell) = kinetics::client_key(pos);
        for _ in 0..2 {
            let side = DVec3::new(crate::fx::rand(), crate::fx::rand(), crate::fx::rand()) - 0.5;
            let at = cell.as_dvec3() + 0.5 + f.as_dvec3() * (7.0 / 16.0) + side * (DVec3::ONE - f.abs().as_dvec3());
            let at = if body == 0 { Some(at) } else { crate::client::body_pose(body).map(|p| p.to_world(at)) };
            if let Some(at) = at {
                host.add_particle(&mod_api::ParticleOptions::simple(key.clone()), at.to_array(), [0.0; 3]);
            }
        }
    }
}

struct Plate;

#[mod_api::horizon_part]
impl BlockPart for Plate {
    fn use_without_item(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        click(host, e.click, PLATE)
    }
}

#[mod_api::horizon_part]
impl BlockEntityPart for Plate {}

/// `addToTooltip`: слишком быстрая шестерня; несобранный с блоком впереди — подсказка.
fn goggles(host: &dyn mod_api::ClientHost, t: &crate::api::goggles::Target<'_>, tip: &mut crate::api::goggles::Tooltip<'_>) {
    let Some(pos) = t.pos else { return };
    let speed = f64::from(client_outer_speed(pos));
    if speed == 0.0 {
        return;
    }
    let tr = |k: &str| host.translate(k).unwrap_or_default();
    if t.state.is("assembled") {
        if speed.abs() > crate::cfg::SIM_MAX_SWIVEL_BEARING_SPEED.wide() {
            tip.spans(0, vec![(tr("simulated.swivel_bearing.too_fast"), crate::api::goggles::GOLD)]);
            tip.wrapped(host, &tr("simulated.swivel_bearing.too_fast_error"));
        }
        return;
    }
    let Some(level) = host.local_player().and_then(|p| p.entity().level(host)) else { return };
    let front = IVec3::from_array(pos) + crate::api::vec_of(facing(&t.state));
    let free = level.block_state(host, front.to_array()).is_none_or(|s| host.block_states().replaceable(s) == Some(true));
    if !free {
        tip.spans(0, vec![(tr("create.hint.empty_bearing.title"), crate::api::goggles::GOLD)]);
        tip.wrapped(host, &tr("create.hint.empty_bearing"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn four_settings_lock_like_simulated() {
        let row = |m| (locks(Some(m), false), locks(Some(m), true));
        assert_eq!(row("locked_always"), (true, true));
        assert_eq!(row("locked_default"), (true, false));
        assert_eq!(row("unlocked_default"), (false, true));
        assert_eq!(row("unlocked_always"), (false, false));
    }

    #[test]
    fn cog_is_limited_to_96_rpm() {
        assert!((turn(16.0) - 4.8).abs() < 1e-9);
        assert_eq!(turn(256.0), turn(96.0));
        assert_eq!(turn(-256.0), -turn(96.0));
    }
}
