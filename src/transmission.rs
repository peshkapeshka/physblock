//! Create Simulated (MIT) — DirectionalGearshiftBlock, DirectionalGearshiftBlockEntity,
//! DirectionalGearshiftRenderer, AnalogTransmissionBlock, AnalogTransmissionBlockEntity.
//! Вращение обоих блоков считает `api::kinetics`: половины вала и наружная шестерня.
use super::*;
use crate::api::kinetics::{KineticBlock, Part, Shape, cross_axis, preferred_axis, set_outer_ratio};
use crate::api::{Axis, State};
use crate::kinetics::{self as net, Kind};
use mod_api::{BlockEntityPart, BlockPart, Compound, Registrar, Tag};

const GEARSHIFT: &str = "simulated:directional_gearshift";
const ANALOG: &str = "simulated:analog_transmission";
const BARREL: &str = "simulated:block/directional_gearshift/barrel";
const BARREL_SHAFT: &str = "simulated:block/directional_gearshift/barrel_shaft";
const SIGNAL: &str = "Signal";

pub(crate) fn register(r: &mut dyn Registrar) {
    for m in [BARREL, BARREL_SHAFT] {
        crate::api::draw::load_model(m);
    }
    let shift = KineticBlock::new(GEARSHIFT)
        .shape(|s| Shape::split(cross_axis(s), modifier(s.is("left_powered"), s.is("right_powered"))))
        .register(r);
    if let Err(e) = r.block_entity_part(&shift, Gearshift) {
        eprintln!("physblock: directional gearshift not registered: {e:?}");
    }
    // Силу сигнала состояние не хранит: точное отношение каждый тик задаёт `Analog`.
    let analog = KineticBlock::new(ANALOG)
        .outer_cog(|s| if s.is("powered") { 0.0 } else { 1.0 })
        .part(Part::along_axis("simulated:block/analog_transmission/gear").outer())
        .register(r);
    if let Err(e) = r.block_entity_part(&analog, Analog) {
        eprintln!("physblock: analog transmission not registered: {e:?}");
    }
    crate::api::goggles::hover(ANALOG, |host, t, tip| {
        let signal = t.data(host).map_or(0, |d| signal_of(&d));
        let Some(pos) = t.pos else { return };
        if too_fast(crate::api::kinetics::client_outer_speed(pos), signal, crate::api::kinetics::max_speed()) {
            let tr = |key: &str| host.translate(&format!("simulated.analog_transmission.{key}")).unwrap_or_default();
            tip.spans(0, vec![(tr("too_fast"), crate::api::goggles::GOLD)]);
            tip.wrapped(host, &tr("too_fast_error"));
        }
    });
}

/// `DirectionalGearshiftBlockEntity.getRotationSpeedModifier` для дальней от источника половины.
fn modifier(left: bool, right: bool) -> f32 {
    match (left, right) {
        (true, false) => 1.0,
        (false, true) => -1.0,
        _ => 0.0,
    }
}

/// Скорость шестерни относительно вала при таком сигнале (`propagateRotationTo`); 0 — расцеплены.
fn ratio(signal: i32) -> f32 {
    match signal {
        ..=0 => 1.0,
        15.. => 0.0,
        s => 1.0 - (s + 1) as f32 / 16.0,
    }
}

/// `oversaturated`: шестерня раскрутила бы вал выше предельной скорости.
fn too_fast(cog: f32, signal: i32, max: f32) -> bool {
    let r = ratio(signal);
    r != 0.0 && (cog / r).abs() > max + 1e-3
}

fn signal_of(nbt: &Compound) -> i32 {
    match nbt.get(&SIGNAL.into()) {
        Some(Tag::Int(v)) => *v,
        _ => 0,
    }
}

/// `DirectionalGearshiftBlock.getStateForPlacement`: (`facing`, `axis_along_first`).
fn gearshift_state(look: IVec3, horizontal: IVec3, preferred: Option<usize>, sneaking: bool) -> (IVec3, bool) {
    let left = |d: IVec3| IVec3::new(d.z, 0, -d.x);
    let look_axis = net::axis_sign(look).0;
    let (facing, along) = match preferred {
        Some(p) if p != look_axis && !sneaking => (look, p == 0 || (p == 1 && look_axis == 0)),
        _ if look.y == 0 => (left(look), look_axis == 0),
        _ => (left(horizontal), net::axis_sign(horizontal).0 == 2),
    };
    (if sneaking { -facing } else { facing }, along)
}

/// Куда смотрит деталь бочки: `rotateToFace(facing)`, затем поворот вокруг Z.
fn barrel_steps(facing: IVec3, axis: usize, along: bool) -> Vec<(usize, f32)> {
    let mut steps = vec![match (facing.x, facing.y, facing.z) {
        (0, -1, 0) => (0, -90.0),
        (0, 1, 0) => (0, 90.0),
        (0, 0, 1) => (1, 180.0),
        (-1, 0, 0) => (1, 90.0),
        (1, 0, 0) => (1, 270.0),
        _ => (1, 0.0),
    }];
    if axis == 1 || (facing.y != 0 && !along) {
        steps.push((2, 90.0));
    }
    steps
}

struct Gearshift;

#[mod_api::horizon_part]
impl BlockPart for Gearshift {
    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<mod_api::BlockState>> {
        let c = &e.context;
        let preferred = preferred_axis(level, [c.pos.x, c.pos.y, c.pos.z]).map(Axis::index);
        let mut flat = mech::look_vec(c.yaw, 0.0);
        flat.y = 0.0;
        let (facing, along) = gearshift_state(mech::nearest_dir(mech::look_vec(c.yaw, c.pitch)), mech::nearest_dir(flat), preferred, c.sneaking);
        let (axis, sign) = net::axis_sign(facing);
        let text = plotsrv::with_prop(&level.state_string(e.state)?, "facing", mech::facing_name(axis, sign));
        level.block_state_id(&plotsrv::with_prop(&text, "axis_along_first", if along { "true" } else { "false" })).map(Some)
    }
}

#[mod_api::horizon_part]
impl BlockEntityPart for Gearshift {
    /// `getPoweredState`: каждая сторона слушает только своего соседа.
    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut mod_api::BlockEntityTickEvent<'_>) {
        *e.reply = mod_api::BlockEntityTickReply::Unchanged;
        let dim = host.dimension().to_owned();
        let Some(level) = level_of(&*host, &dim) else { return };
        let pos = IVec3::from_array(e.pos);
        let state = transport::state_at(&*host, level, pos);
        if net::block_of(&state) != GEARSHIFT {
            return;
        }
        let Some((axis, sign)) = net::prop(&state, "facing").and_then(net::facing_axis) else { return };
        let left = net::unit(axis) * sign;
        let mut next = state.clone();
        for (name, d) in [("left_powered", left), ("right_powered", -left)] {
            let on = transport::dir_of(d).is_some_and(|dir| level.signal(&*host, (pos + d).to_array(), dir).unwrap_or(0) > 0);
            next = plotsrv::with_prop(&next, name, if on { "true" } else { "false" });
        }
        if next != state
            && let Some(id) = host.block_state_id(&next)
        {
            let _ = level.set_block(host, e.pos, id, BlockUpdateFlags::CLIENTS);
        }
    }

    fn block_entity_submit(&self, host: &dyn mod_api::ClientHost, e: &mut mod_api::BlockEntitySubmitEvent<'_>) {
        let Some(s) = host.block_state_string(e.state) else { return };
        let view = State::new(&s);
        let Some((fa, sign)) = net::prop(&s, "facing").and_then(net::facing_axis) else { return };
        let cell = IVec3::from_array(e.pos);
        let axis = cross_axis(&view).index();
        let speed = net::world_speed(cell);
        let steps = barrel_steps(net::unit(fa) * sign, axis, view.is("axis_along_first"));
        // Вторая половина оси бочки — напротив первой (`rotateZCentered(π)`).
        let mut far = steps.clone();
        far.push((2, 180.0));
        let factor = if speed == 0.0 { 0.0 } else { modifier(view.is("left_powered"), view.is("right_powered")) };
        let _fast = create::fast();
        let draw = &mut *e.draw;
        for (model, steps, inner) in [(BARREL_SHAFT, &far, true), (BARREL_SHAFT, &steps, true), (BARREL, &steps, false)] {
            if factor > 0.0 {
                // Прямой ход: бочка крутится вместе с валом.
                let mut v = [0.0; 3];
                v[axis] = 1.0;
                create::turn(draw, v, [0.5; 3], speed * 0.3, net::phase(Kind::Shaft, axis, cell));
            } else if factor < 0.0 && inner {
                // Обратный: бочка стоит, крутятся её оси — вокруг своей Y.
                let m = net::steps_matrix(steps);
                create::turn(draw, [m[0][1], m[1][1], m[2][1]], [0.5; 3], speed * 0.3, 0.0);
            } else {
                create::rest(draw);
            }
            create::draw_model(draw, model, steps, None);
        }
        create::rest(draw);
    }
}

struct Analog;

/// Клиент: трансмиссии, что уже показали дым (`alreadySentEffects`).
static SMOKED: std::sync::Mutex<std::collections::BTreeSet<[i32; 3]>> = std::sync::Mutex::new(std::collections::BTreeSet::new());

#[mod_api::horizon_part]
impl BlockPart for Analog {
    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<mod_api::BlockState>> {
        let text = mech::pillar(level, e)?;
        let c = &e.context;
        let powered = level.try_has_neighbor_signal([c.pos.x, c.pos.y, c.pos.z]).unwrap_or(false);
        level.block_state_id(&plotsrv::with_prop(&text, "powered", if powered { "true" } else { "false" })).map(Some)
    }
}

#[mod_api::horizon_part]
impl BlockEntityPart for Analog {
    /// Клиентская половина `AnalogTransmissionBlockEntity.tick`: дым, когда вал просят крутиться
    /// быстрее предела, — один раз на каждую перегрузку.
    fn block_entity_submit(&self, _host: &dyn mod_api::ClientHost, e: &mut mod_api::BlockEntitySubmitEvent<'_>) {
        let pos = IVec3::from_array(e.pos);
        let over = too_fast(crate::api::kinetics::client_outer_speed(e.pos), signal_of(&e.entity.nbt), crate::api::kinetics::max_speed());
        let mut g = SMOKED.lock().unwrap_or_else(|p| p.into_inner());
        if over && g.insert(e.pos) {
            crate::kinetic_fx::stressed(std::iter::once((pos, true)));
        } else if !over {
            g.remove(&e.pos);
        }
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut mod_api::BlockEntityTickEvent<'_>) {
        *e.reply = mod_api::BlockEntityTickReply::Unchanged;
        let dim = host.dimension().to_owned();
        let Some(level) = level_of(&*host, &dim) else { return };
        let signal = level.best_neighbor_signal(&*host, e.pos).unwrap_or(0);
        set_outer_ratio(&*host, e.pos, ratio(signal));
        let state = transport::state_at(&*host, level, IVec3::from_array(e.pos));
        if net::block_of(&state) != ANALOG {
            return;
        }
        let next = plotsrv::with_prop(&state, "powered", if signal > 0 { "true" } else { "false" });
        if next != state
            && let Some(id) = host.block_state_id(&next)
        {
            let _ = level.set_block(host, e.pos, id, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS);
        }
        if signal_of(&e.entity.nbt) != signal {
            e.entity.nbt.insert(SIGNAL.into(), Tag::Int(signal));
            *e.reply = mod_api::BlockEntityTickReply::Changed;
            host.block_entity_sync(e.pos);
        }
    }

    fn block_entity_update_tag(&self, e: &mut mod_api::BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let mut c = Compound::new();
        c.insert(SIGNAL.into(), Tag::Int(signal_of(&e.entity.nbt)));
        Some(c)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unpowered_gearshift_relays_nothing() {
        assert_eq!([(false, false), (true, false), (false, true), (true, true)].map(|(l, r)| modifier(l, r)), [0.0, 1.0, -1.0, 0.0]);
    }

    #[test]
    fn analog_ratio_follows_signal() {
        assert_eq!([0, 1, 7, 14, 15].map(ratio), [1.0, 0.875, 0.5, 0.0625, 0.0]);
        assert!(too_fast(64.0, 14, 256.0) && !too_fast(16.0, 14, 256.0) && !too_fast(256.0, 15, 256.0));
    }

    /// Вал — вдоль взгляда или вдоль соседнего вала, стороны сигнала — слева и справа.
    #[test]
    fn gearshift_placement_keeps_shaft_along_view() {
        let axis = |f: IVec3, along: bool| net::gauge_axis(net::axis_sign(f).0, along);
        for look in [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z] {
            let (f, along) = gearshift_state(look, look, None, false);
            assert_eq!(axis(f, along), net::axis_sign(look).0);
            assert_eq!(gearshift_state(look, look, None, true), (-f, along));
        }
        for h in [IVec3::X, IVec3::Z] {
            let (f, along) = gearshift_state(IVec3::NEG_Y, h, None, false);
            assert_eq!(axis(f, along), 1);
        }
        for look in [IVec3::X, IVec3::Y, IVec3::Z] {
            for p in (0..3).filter(|p| *p != net::axis_sign(look).0) {
                let (f, along) = gearshift_state(look, IVec3::X, Some(p), false);
                assert_eq!((f, axis(f, along)), (look, p));
            }
        }
        assert_eq!(gearshift_state(IVec3::NEG_Z, IVec3::NEG_Z, None, false).0, IVec3::NEG_X);
    }
}
