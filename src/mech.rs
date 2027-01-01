//! Create 6.0.10 (MIT) — CreativeMotorBlock, DirectionalKineticBlock, RotatedPillarKineticBlock,
//! AbstractShaftBlock, EncasedFanBlock and CogWheelBlock placement.
//! Create (MIT) — CartAssemblerBlock.onWrenched, onSneakWrenched.
//! Create (MIT) — MechanicalCrafterBlock.onWrenched.
//! Create (MIT) — AttachedActorBlock, RollerBlock.
//! Create (MIT) — SequencedGearshiftBlock, HorizontalAxisKineticBlock, RotatedPillarKineticBlock, IWrenchable.
//! Create (MIT) — HosePulleyBlock, HosePulleyBlockEntity, HosePulleyFluidHandler, HosePulleyRenderer.
//! Create (MIT) — WhistleBlock, WhistleExtenderBlock, IWrenchable.
//! Create (MIT) — SteamEngineBlock, PoweredShaftBlock, IWrenchable.
//! Create (MIT) — FluidTankBlock.onWrenched.
//! Create (MIT) — DirectedDirectionalBlock, ThresholdSwitchBlock, RedstoneRequesterBlock.
//! Механизмы Create: коробка передач (и вертикальная), вентилятор в корпусе, механический
//! ремень с соединителем и гаечный ключ.
//!
//! Поведение перенесено с исходного кода Create (github.com/Creators-of-Create/Create,
//! лицензия MIT, Copyright (c) The Create Team / The Creators of Create; текст — в
//! THIRD_PARTY_NOTICES.md):
//!  * `GearboxBlock`, `VerticalGearboxItem` — установка коробки;
//!  * `FanProcessing`, `AllFanProcessingTypes.SplashingType`, `RecipeApplier` — промывка;
//!  * `EncasedFanBlock`, `EncasedFanBlockEntity`, `AirCurrent` — установка вентилятора и
//!    поток воздуха (дальность, препятствия, толкание существ и предметов);
//!  * `BeltConnectorItem`, `BeltBlock`, `BeltMovementHandler` — прокладка ремня между
//!    валами, разрушение цепочки, шкивы, перевозка существ и предметов;
//!  * `WrenchItem`, `IWrenchable` — поворот и снятие блоков ключом.
//!
//! Модели, текстуры и звуки Create не копируются: они берутся из jar-файла Create
//! (horizon-mod.toml, `[[jar]]`).

use crate::cfg;
use super::*;
use kinetics::{Belt, Kind, Part, Slope};
use mod_api::{Identifier, InteractionResult, ItemKey, ItemPart, ItemStack, UseOnEvent};

pub(crate) const ENCASED_FAN: &str = "create:encased_fan";
static PLACEMENT_WATER: OnceLock<mod_api::FluidKey> = OnceLock::new();
static VERTICAL_GEARBOX: OnceLock<ItemKey> = OnceLock::new();

pub(crate) fn register(r: &mut dyn Registrar) {
    // The fan already belongs to create::KINETIC_BLOCKS. Its existing
    // create:kinetic BE carries the advancement owner without a second type.
    let _ = HAUNT_PARTICLES.set(["minecraft:soul_fire_flame", "minecraft:large_smoke"].map(|s| r.particle_key(s)));
    let _ = PLACEMENT_WATER.set(r.fluid_key("minecraft:water"));
    let _ = VERTICAL_GEARBOX.set(r.item_key("create:vertical_gearbox"));
    let wrench = r.item_key("create:wrench");
    r.item_part(wrench, Wrench);
    let connector = r.item_key("create:belt_connector");
    r.item_part(connector, BeltConnector);
}

pub(crate) const AXES: [&str; 3] = ["x", "y", "z"];

/// Имя `facing` по оси и знаку.
pub fn facing_name(axis: usize, sign: i32) -> &'static str {
    match (axis, sign > 0) {
        (0, true) => "east",
        (0, false) => "west",
        (1, true) => "up",
        (1, false) => "down",
        (_, true) => "south",
        (_, false) => "north",
    }
}

/// Направление взгляда (единичный вектор) по углам игрока, как у Minecraft.
pub(crate) fn look_vec(yaw: f32, pitch: f32) -> DVec3 {
    let (y, p) = ((yaw as f64).to_radians(), (pitch as f64).to_radians());
    DVec3::new(-y.sin() * p.cos(), -p.sin(), y.cos() * p.cos())
}

/// Ближайшее к вектору направление по осям.
pub(crate) fn nearest_dir(v: DVec3) -> IVec3 {
    let a = v.abs();
    if a.x >= a.y && a.x >= a.z {
        IVec3::X * v.x.signum() as i32
    } else if a.y >= a.z {
        IVec3::Y * v.y.signum() as i32
    } else {
        IVec3::Z * v.z.signum() as i32
    }
}

// ───────────────────────── установка ─────────────────────────

/// Состояние при установке коробки передач и вентилятора, как у Create.
// getNearestLookingDirection returns Direction.orderedByNearest(player)[0], not
// getNearestLookingDirections()[0] (the latter may promote the clicked face).
// Sample only the four float entries actually used by the original angle table.
// Re-evaluating a whole 64K table or allocating on every placement is unnecessary.
pub(crate) fn placement_look(yaw: f32, pitch: f32) -> IVec3 {
    let sample = |radians: f32, quarter: f32| {
        let i = ((radians * 10430.378_f32 + quarter) as i32) & 65535;
        (f64::from(i) * (std::f64::consts::TAU / 65536.0)).sin() as f32
    };
    let yaw = -yaw.to_radians();
    let pitch = pitch.to_radians();
    let (sx, sz) = (sample(yaw, 0.), sample(yaw, 16384.));
    let (sy, horizontal) = (-sample(pitch, 0.), sample(pitch, 16384.));
    let (x, z) = (sx.abs() * horizontal, sz.abs() * horizontal);
    if sy.abs() > x.max(z) {
        if sy > 0. { IVec3::Y } else { IVec3::NEG_Y }
    } else if sx.abs() > sz.abs() {
        if sx > 0. { IVec3::X } else { IVec3::NEG_X }
    } else if sz > 0. { IVec3::Z } else { IVec3::NEG_Z }
}

// Create 6.0.10 CreativeMotorBlock and DirectionalKineticBlock. A motor's
// output connects toward its neighbour, bearings connect on their back.
fn directed_placement(look: IVec3, preferred: Option<IVec3>, sneak: bool, motor: bool) -> IVec3 {
    if sneak { return look; }
    preferred.map_or(-look, |d| if motor { d } else { -d })
}

fn pillar_axis(look: IVec3, face: IVec3, preferred: Option<IVec3>, sneak: bool) -> usize {
    kinetics::axis_sign(match preferred {
        Some(_) if sneak => face,
        Some(side) => side,
        None => look,
    }).0
}

pub(crate) fn pillar(level: &dyn mod_api::LevelHost, e: &mod_api::StateForPlacementEvent<'_>) -> Option<String> {
    let c = &e.context;
    let pos = IVec3::new(c.pos.x, c.pos.y, c.pos.z);
    let toward = |d: IVec3| {
        let s = level.block_state((pos + d).to_array()).and_then(|s| level.state_string(s));
        s.and_then(|s| kinetics::parse(&s)).is_some_and(|n| kinetics::port(&n, -d))
    };
    let axis = pillar_axis(placement_look(c.yaw, c.pitch), face_vec(c.face), preferred_facing(&toward), c.sneaking);
    Some(plotsrv::with_prop(&level.state_string(e.state)?, "axis", AXES[axis]))
}

pub(crate) fn pump_placement(level: &dyn mod_api::LevelHost, e: &mod_api::StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
    let c = &e.context;
    let pos = IVec3::new(c.pos.x, c.pos.y, c.pos.z);
    let look = nearest_dir(look_vec(c.yaw, c.pitch));
    let pipe_axes: Vec<usize> = [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z]
        .into_iter()
        .filter(|d| {
            let s = level.block_state((pos + *d).to_array()).and_then(|b| level.state_string(b)).unwrap_or_default();
            kinetics::block_of(&s) == crate::fluids::PIPE
        })
        .map(|d| kinetics::axis_sign(d).0)
        .collect();
    let mut facing = look;
    if let Some(&a) = pipe_axes.first()
        && pipe_axes.iter().all(|x| *x == a)
        && kinetics::axis_sign(look).0 != a
    {
        facing = kinetics::unit(a);
    }
    if c.sneaking {
        facing = -facing;
    }
    let (axis, sign) = kinetics::axis_sign(facing);
    let wet = crate::fluids::placed_in_water(level, pos);
    level
        .block_state_id(&plotsrv::with_prop(
            &plotsrv::with_prop(&level.state_string(e.state)?, "facing", facing_name(axis, sign)),
            "waterlogged",
            if wet { "true" } else { "false" },
        ))
        .map(Some)
}

/// Блок с `facing` и валом сзади, поставленный как подшипник Create.
pub(crate) fn directional(level: &dyn mod_api::LevelHost, e: &mod_api::StateForPlacementEvent<'_>) -> Option<BlockState> {
    let c = &e.context;
    let pos = IVec3::new(c.pos.x, c.pos.y, c.pos.z);
    let toward = |d: IVec3| {
        let s = level.block_state((pos + d).to_array()).and_then(|s| level.state_string(s));
        s.and_then(|s| kinetics::parse(&s)).is_some_and(|n| kinetics::port(&n, -d))
    };
    let facing = directed_placement(placement_look(c.yaw, c.pitch), preferred_facing(&toward), c.sneaking, false);
    let (axis, sign) = kinetics::axis_sign(facing);
    level.block_state_id(&plotsrv::with_prop(&level.state_string(e.state)?, "facing", facing_name(axis, sign)))
}

/// `DirectionalAxisKineticBlock.getStateForPlacement`: лицом от игрока (с Shift — к нему), вал
/// поперёк — по соседним валам.
pub(crate) fn directional_axis(level: &dyn mod_api::LevelHost, e: &mod_api::StateForPlacementEvent<'_>) -> Option<BlockState> {
    let c = &e.context;
    let pos = IVec3::new(c.pos.x, c.pos.y, c.pos.z);
    let look = nearest_dir(look_vec(c.yaw, c.pitch));
    let facing = if c.sneaking { look } else { -look };
    let mut hv = look_vec(c.yaw, 0.0);
    hv.y = 0.0;
    let shaft_toward = |d: IVec3| {
        level
            .block_state((pos + d).to_array())
            .and_then(|b| level.state_string(b))
            .and_then(|s| kinetics::parse(&s))
            .is_some_and(|n| kinetics::port(&n, -d))
    };
    let along = axis_along_first(facing, nearest_dir(hv), &shaft_toward);
    let (axis, sign) = kinetics::axis_sign(facing);
    let text = plotsrv::with_prop(&level.state_string(e.state)?, "axis_along_first", if along { "true" } else { "false" });
    level.block_state_id(&plotsrv::with_prop(&text, "facing", facing_name(axis, sign)))
}

pub(crate) fn placement(level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
    let name = level.state_string(e.state)?;
    let c = e.context;
    let pos = IVec3::new(c.pos.x, c.pos.y, c.pos.z);
    let node_at = |d: IVec3| {
        level.block_state((pos + d).to_array()).and_then(|s| level.state_string(s)).and_then(|s| kinetics::parse(&s))
    };
    // Есть ли у соседа в стороне `d` вал, смотрящий сюда.
    let shaft_toward = |d: IVec3| node_at(d).is_some_and(|n| kinetics::port(&n, -d));
    match kinetics::block_of(&name) {
        crate::chainconv::CONVEYOR => {
            if crate::chainconv::placement_blocked(level, pos) {
                return Some(None);
            }
            None
        }
        "create:gearbox" => {
            let vertical = c.item.is_some() && c.item == VERTICAL_GEARBOX.get().copied();
            let axis = if !vertical {
                1
            } else {
                // VerticalGearboxItem: ось коробки — поперёк единственной горизонтальной
                // оси, с которой к ней подходят валы; иначе — по взгляду игрока.
                let mut preferred: Option<usize> = None;
                for d in [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z] {
                    if shaft_toward(d) {
                        let a = kinetics::axis_sign(d).0;
                        if preferred.is_some_and(|p| p != a) {
                            preferred = None;
                            break;
                        }
                        preferred = Some(a);
                    }
                }
                match preferred {
                    Some(0) => 2,
                    Some(_) => 0,
                    None => {
                        // Направление игрока по горизонтали, повёрнутое по часовой стрелке.
                        let q = ((c.yaw as f64 / 90.0 + 0.5).floor() as i64).rem_euclid(4);
                        if q % 2 == 0 { 0 } else { 2 }
                    }
                }
            };
            level.block_state_id(&format!("create:gearbox[axis={}]", AXES[axis])).map(Some)
        }
        "create:shaft" | "create:powered_shaft" | "create:flywheel" | "create:crushing_wheel" => {
            let axis = pillar_axis(placement_look(c.yaw, c.pitch), face_vec(c.face),
                preferred_facing(&shaft_toward), c.sneaking);
            let mut state = plotsrv::with_prop(&name, "axis", AXES[axis]);
            if matches!(kinetics::block_of(&name), "create:shaft" | "create:powered_shaft") {
                let wet = e.fluid.is_source() && PLACEMENT_WATER.get() == Some(&e.fluid.fluid);
                state = plotsrv::with_prop(&state, "waterlogged", if wet { "true" } else { "false" });
            }
            level.block_state_id(&state).map(Some)
        }
        "create:creative_motor" | "create:mechanical_bearing"
        | "create:windmill_bearing" | "create:clockwork_bearing" | "create:mechanical_drill" => {
            let facing = directed_placement(placement_look(c.yaw, c.pitch),
                preferred_facing(&shaft_toward), c.sneaking, kinetics::block_of(&name) == "create:creative_motor");
            let (axis, sign) = kinetics::axis_sign(facing);
            let mut state = plotsrv::with_prop(&name, "facing", facing_name(axis, sign));
            if kinetics::block_of(&name) == "create:mechanical_drill" {
                let wet = e.fluid.is_source() && PLACEMENT_WATER.get() == Some(&e.fluid.fluid);
                state = plotsrv::with_prop(&state, "waterlogged", if wet { "true" } else { "false" });
            }
            level.block_state_id(&state).map(Some)
        }
        ENCASED_FAN => {
            let face = face_vec(c.face);
            let chute = |side: IVec3| level.block_state((pos + side).to_array())
                .and_then(|s| level.state_string(s))
                .is_some_and(|s| crate::transport::is_chute_block(kinetics::block_of(&s)));
            let facing = if chute(-face) { -face } else if chute(face) { face } else {
                let input = preferred_facing(&shaft_toward)
                    .unwrap_or_else(|| placement_look(c.yaw, c.pitch));
                if c.sneaking { input } else { -input }
            };
            level.block_state_id(&plotsrv::with_prop(&name, "facing", plotsrv::direction_name(facing))).map(Some)
        }
        "create:mechanical_harvester" | "create:mechanical_plough" => {
            // AttachedActorBlock: по горизонтальной грани — от неё (или как такой же блок, к
            // которому ставят); по верху или низу — к игроку.
            let face = face_vec(c.face);
            let facing = if face.y != 0 {
                let mut hv = look_vec(c.yaw, 0.0);
                hv.y = 0.0;
                -nearest_dir(hv)
            } else {
                let on = level.block_state((pos - face).to_array()).and_then(|s| level.state_string(s)).unwrap_or_default();
                match kinetics::prop(&on, "facing").filter(|_| matches!(kinetics::block_of(&on), "create:mechanical_harvester" | "create:mechanical_plough" | crate::roller::ID)) {
                    Some(f) => kinetics::facing_axis(f).map(|(a, sg)| kinetics::unit(a) * sg).unwrap_or(face),
                    None => face,
                }
            };
            let (axis, sign) = kinetics::axis_sign(facing);
            level.block_state_id(&format!("{}[facing={},waterlogged=false]", kinetics::block_of(&name), facing_name(axis, sign))).map(Some)
        }
        "create:mechanical_arm" => {
            // `ArmBlock`: на потолке, если ставят на нижнюю грань блока.
            level.block_state_id(&format!("create:mechanical_arm[ceiling={}]", face_vec(c.face).y < 0)).map(Some)
        }
        "create:weighted_ejector" => {
            // `EjectorBlock`: бросает от игрока к нему (`getHorizontalDirection().getOpposite()`).
            let mut hv = look_vec(c.yaw, 0.0);
            hv.y = 0.0;
            let (axis, sign) = kinetics::axis_sign(-nearest_dir(hv));
            level.block_state_id(&format!("create:weighted_ejector[facing={},waterlogged=false]", facing_name(axis, sign))).map(Some)
        }
        "create:cuckoo_clock" | crate::mysterious_clock::ID => {
            // HorizontalKineticBlock: циферблатом от единственного вала сбоку, иначе к игроку.
            let side = preferred_facing(&shaft_toward).filter(|d| d.y == 0);
            let facing = match side {
                Some(d) => -d,
                None => {
                    let mut hv = look_vec(c.yaw, 0.0);
                    hv.y = 0.0;
                    -nearest_dir(hv)
                }
            };
            let (axis, sign) = kinetics::axis_sign(facing);
            level.block_state_id(&format!("{}[facing={}]", kinetics::block_of(&name), facing_name(axis, sign))).map(Some)
        }
        "create:mechanical_saw" => {
            // SawBlock: DirectionalAxisKineticBlock; у вертикальной `flipped` — по взгляду.
            let look = nearest_dir(look_vec(c.yaw, c.pitch));
            let facing = if c.sneaking { look } else { -look };
            let mut hv = look_vec(c.yaw, 0.0);
            hv.y = 0.0;
            let horizontal = nearest_dir(hv);
            let along = axis_along_first(facing, horizontal, &shaft_toward);
            let flipped = facing.y != 0 && kinetics::axis_sign(horizontal).1 > 0;
            let (a, sg) = kinetics::axis_sign(facing);
            level.block_state_id(&format!("create:mechanical_saw[axis_along_first={along},facing={},flipped={flipped}]", facing_name(a, sg))).map(Some)
        }
        crate::fluids::VALVE | crate::fluids::HOSE => {
            let look = nearest_dir(look_vec(c.yaw, c.pitch));
            let mut hv = look_vec(c.yaw, 0.0);
            hv.y = 0.0;
            let horizontal = nearest_dir(hv);
            let pipe = |d: IVec3| {
                let n = level.block_state((pos + d).to_array()).and_then(|s| level.state_string(s)).unwrap_or_default();
                crate::fluids::attaches(&n, d)
            };
            if kinetics::block_of(&name) == crate::fluids::HOSE {
                return level.block_state_id(&crate::hose::placement(horizontal, &shaft_toward, &pipe)).map(Some);
            }
            let wet = crate::fluids::placed_in_water(level, pos);
            level.block_state_id(&crate::valve::placement(look, horizontal, c.sneaking, wet, &shaft_toward, &pipe)).map(Some)
        }
        b if crate::valve::is_handle(b) => {
            // HandCrankBlock: к единственному валу рядом; иначе (или с Shift) — по грани.
            let face = face_vec(c.face);
            let facing = match preferred_facing(&shaft_toward) {
                Some(p) if !c.sneaking => -p,
                _ => face,
            };
            let behind = level.block_state((pos - facing).to_array()).and_then(|s| level.state_string(s)).unwrap_or_default();
            if machines::replaceable(&behind) {
                return Some(None);
            }
            let (axis, sign) = kinetics::axis_sign(facing);
            let wet = crate::fluids::placed_in_water(level, pos);
            level.block_state_id(&format!("{b}[facing={},waterlogged={wet}]", facing_name(axis, sign))).map(Some)
        }
        "create:hand_crank" => {
            // HandCrankBlock: к единственному валу рядом; иначе (или с Shift) — по грани.
            let face = face_vec(c.face);
            let facing = match preferred_facing(&shaft_toward) {
                Some(p) if !c.sneaking => -p,
                _ => face,
            };
            // Держится за блок позади.
            let behind = level.block_state((pos - facing).to_array()).and_then(|s| level.state_string(s)).unwrap_or_default();
            if machines::replaceable(&behind) {
                return Some(None);
            }
            let (axis, sign) = kinetics::axis_sign(facing);
            level.block_state_id(&format!("create:hand_crank[facing={},waterlogged=false]", facing_name(axis, sign))).map(Some)
        }
        "create:water_wheel" => {
            // DirectionalKineticBlock: от вала рядом; иначе по взгляду.
            let look = placement_look(c.yaw, c.pitch);
            let facing = match preferred_facing(&shaft_toward) {
                Some(p) if !c.sneaking => -p,
                _ if c.sneaking => look,
                _ => -look,
            };
            let axis = kinetics::axis_sign(facing).0;
            // WaterWheelBlock.canSurvive: соседние колёса — только по оси.
            for d in [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z] {
                if let Some(n) = node_at(d) {
                    if n.kind == (Kind::WaterWheel { large: false }) && (n.axis != axis || kinetics::axis_sign(d).0 != axis) {
                        return Some(None);
                    }
                }
            }
            let (axis, sign) = kinetics::axis_sign(facing);
            level.block_state_id(&format!("create:water_wheel[facing={}]", facing_name(axis, sign))).map(Some)
        }
        "create:large_water_wheel" | "create:encased_chain_drive" | "create:adjustable_chain_gearshift" => {
            // RotatedPillarKineticBlock: ось соседних валов; Shift — ось грани; иначе взгляд.
            let preferred = preferred_facing(&shaft_toward).map(|d| kinetics::axis_sign(d).0);
            let axis = match preferred {
                Some(a) if !c.sneaking => a,
                Some(_) => kinetics::axis_sign(face_vec(c.face)).0,
                None => kinetics::axis_sign(placement_look(c.yaw, c.pitch)).0,
            };
            let state_at = |p: IVec3| level.block_state(p.to_array()).and_then(|s| level.state_string(s));
            let block = kinetics::block_of(&name);
            if block == "create:large_water_wheel" {
                for (cell, _) in machines::wheel_structure(pos, axis) {
                    if !machines::replaceable(&state_at(cell).unwrap_or_default()) {
                        return Some(None);
                    }
                }
                let ext = state_at(pos - kinetics::unit(axis)).is_some_and(|s| kinetics::block_of(&s) == "create:large_water_wheel");
                return level.block_state_id(&format!("create:large_water_wheel[axis={},extension={ext}]", AXES[axis])).map(Some);
            }
            // ChainDriveBlock.getStateForPlacement: соседи по бокам.
            let mut state = if block == "create:adjustable_chain_gearshift" {
                format!("{block}[axis={},axis_along_first=false,part=none,powered=false]", AXES[axis])
            } else {
                format!("{block}[axis={},axis_along_first=false,part=none]", AXES[axis])
            };
            state = chain_refresh(&state, |d| state_at(pos + d));
            level.block_state_id(&state).map(Some)
        }
        crate::sequencer::BLOCK => {
            let preferred = preferred_facing(&shaft_toward).filter(|_| !c.sneaking);
            let look = preferred.unwrap_or_else(|| nearest_dir(look_vec(c.yaw, c.pitch)));
            let vertical = look.y != 0;
            let horizontal = if vertical { nearest_dir(look_vec(c.yaw, 0.)) } else { look };
            let axis = AXES[kinetics::axis_sign(horizontal).0];
            level.block_state_id(&format!("create:sequenced_gearshift[axis={axis},state=0,vertical={vertical}]")).map(Some)
        }
        "create:andesite_encased_shaft" | "create:brass_encased_shaft" | "create:gearshift" | "create:clutch" => {
            // AbstractEncasedShaftBlock: ось соседних валов, иначе взгляд; с Shift — как у вала.
            let preferred = preferred_facing(&shaft_toward).map(|d| kinetics::axis_sign(d).0);
            let look = kinetics::axis_sign(placement_look(c.yaw, c.pitch)).0;
            let axis = if c.sneaking {
                match preferred {
                    Some(_) => kinetics::axis_sign(face_vec(c.face)).0,
                    None => look,
                }
            } else {
                preferred.unwrap_or(look)
            };
            let block = kinetics::block_of(&name);
            let state = if matches!(block, "create:gearshift" | "create:clutch") {
                let powered = false;
                format!("{block}[axis={},powered={powered}]", AXES[axis])
            } else {
                format!("{block}[axis={}]", AXES[axis])
            };
            level.block_state_id(&state).map(Some)
        }
        "create:andesite_encased_cogwheel" | "create:brass_encased_cogwheel" | "create:andesite_encased_large_cogwheel" | "create:brass_encased_large_cogwheel" => {
            let face = face_vec(c.face);
            let axis = node_at(-face).filter(|n| kinetics::small_cog(n.kind)).map_or_else(
                || pillar_axis(placement_look(c.yaw, c.pitch), face, preferred_facing(&shaft_toward), c.sneaking),
                |n| n.axis);
            let a = kinetics::unit(axis);
            let block = kinetics::block_of(&name);
            level.block_state_id(&format!("{block}[axis={},bottom_shaft={},top_shaft={}]", AXES[axis], shaft_toward(-a), shaft_toward(a))).map(Some)
        }
        "create:mechanical_pump" => {
            // PumpBlock: ось соседних труб, иначе — по взгляду; гонит от игрока, с Shift — к нему.
            let look = nearest_dir(look_vec(c.yaw, c.pitch));
            let pipe_axes: Vec<usize> = [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z]
                .into_iter()
                .filter(|d| {
                    let s = level.block_state((pos + *d).to_array()).and_then(|b| level.state_string(b)).unwrap_or_default();
                    kinetics::block_of(&s) == crate::fluids::PIPE
                })
                .map(|d| kinetics::axis_sign(d).0)
                .collect();
            let mut facing = look;
            if let Some(&a) = pipe_axes.first()
                && pipe_axes.iter().all(|x| *x == a)
                && kinetics::axis_sign(look).0 != a
            {
                facing = kinetics::unit(a);
            }
            if c.sneaking {
                facing = -facing;
            }
            let (axis, sign) = kinetics::axis_sign(facing);
            let wet = crate::fluids::placed_in_water(level, IVec3::new(c.pos.x, c.pos.y, c.pos.z));
            level.block_state_id(&format!("create:mechanical_pump[facing={},waterlogged={wet}]", facing_name(axis, sign))).map(Some)
        }
        "create:cogwheel" | "create:large_cogwheel" => {
            // CogWheelBlock intentionally keeps the face fallback.
            let face = face_vec(c.face);
            let axis = if c.sneaking {
                kinetics::axis_sign(face).0
            } else if kinetics::block_of(&name) == "create:large_cogwheel"
                && let Some(below) = node_at(IVec3::NEG_Y).filter(|n| n.kind == Kind::SpeedController) {
                2 - below.axis
            } else if let Some(n) = node_at(-face).filter(|n| kinetics::small_cog(n.kind)) {
                n.axis
            } else {
                kinetics::axis_sign(preferred_facing(&shaft_toward).unwrap_or(face)).0
            };
            level.block_state_id(&plotsrv::with_prop(&name, "axis", AXES[axis])).map(Some)
        }
        "create:rotation_speed_controller" => {
            // SpeedControllerBlock.getStateForPlacement: под большой горизонтальной шестернёй —
            // поперёк неё; иначе ось соседних валов или по часовой от взгляда.
            let above = node_at(IVec3::Y);
            let axis = match above {
                Some(n) if kinetics::large_cog(n.kind) && n.axis != 1 => 2 - n.axis,
                _ => {
                    let preferred = preferred_facing(&shaft_toward).map(|d| kinetics::axis_sign(d).0).filter(|a| *a != 1);
                    preferred.unwrap_or_else(|| {
                        let q = ((c.yaw as f64 / 90.0 + 0.5).floor() as i64).rem_euclid(4);
                        if q % 2 == 0 { 0 } else { 2 }
                    })
                }
            };
            level.block_state_id(&format!("create:rotation_speed_controller[axis={},rpm=p16]", AXES[axis])).map(Some)
        }
        "offroad:wheel_mount" => {
            // `HorizontalKineticBlock.getPreferredHorizontalFacing`: один сосед с валом сюда.
            let mut preferred: Option<IVec3> = None;
            for d in [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z] {
                if shaft_toward(d) {
                    if preferred.is_some() {
                        preferred = None;
                        break;
                    }
                    preferred = Some(d);
                }
            }
            level.block_state_id(&crate::wheel::placement_state(&name, c, preferred)).map(Some)
        }
        "simulated:rope_winch" => {
            // RopeWinchBlock: `facing` — грань клика, вал поперёк — по горизонтали взгляда.
            level.block_state_id(&rope_holder_state(&name, c)).map(Some)
        }
        "create:speedometer" | "create:stressometer" => {
            // GaugeBlock.getStateForPlacement.
            let face = face_vec(c.face);
            let look = nearest_dir(look_vec(c.yaw, c.pitch));
            let mut hv = look_vec(c.yaw, 0.0);
            hv.y = 0.0;
            let horizontal = nearest_dir(hv);
            let fa = kinetics::axis_sign(face).0;
            let placed_on = level.block_state((pos - face).to_array()).and_then(|s| level.state_string(s)).and_then(|s| kinetics::parse(&s));
            let (facing, along) = if placed_on.is_some_and(|n| kinetics::port(&n, face)) {
                let positive = kinetics::axis_sign(look).1 > 0;
                match fa {
                    0 => (if positive { IVec3::NEG_Z } else { IVec3::Z }, true),
                    1 => (-horizontal, kinetics::axis_sign(horizontal).0 == 0),
                    _ => (if positive { IVec3::NEG_X } else { IVec3::X }, false),
                }
            } else {
                // DirectionalAxisKineticBlock с гранью клика как facing.
                (face, axis_along_first(face, horizontal, &shaft_toward))
            };
            let (a, sg) = kinetics::axis_sign(facing);
            level.block_state_id(&format!("{}[axis_along_first={along},facing={}]", kinetics::block_of(&name), facing_name(a, sg))).map(Some)
        }
        "create:mechanical_piston" | "create:sticky_mechanical_piston" => {
            // DirectionalAxisKineticBlock: против взгляда (с Shift — по взгляду), вал поперёк.
            let look = nearest_dir(look_vec(c.yaw, c.pitch));
            let facing = if c.sneaking { look } else { -look };
            let mut hv = look_vec(c.yaw, 0.0);
            hv.y = 0.0;
            let along = axis_along_first(facing, nearest_dir(hv), &shaft_toward);
            let (a, sg) = kinetics::axis_sign(facing);
            level
                .block_state_id(&format!("{}[axis_along_first={along},facing={},state=retracted]", kinetics::block_of(&name), facing_name(a, sg)))
                .map(Some)
        }
        "create:gantry_shaft" => {
            // DirectionalKineticBlock, затем — направление рельса, к которому приставили
            // (`GantryShaftBlock.getStateForPlacement`; с Shift — обратное).
            let mut facing = directed_placement(placement_look(c.yaw, c.pitch), preferred_facing(&shaft_toward), c.sneaking, false);
            let face = face_vec(c.face);
            let gantry = |p: IVec3| {
                level.block_state(p.to_array()).and_then(|s| level.state_string(s)).filter(|s| kinetics::block_of(s) == "create:gantry_shaft")
            };
            if let Some(other) = gantry(pos - facing).or_else(|| gantry(pos - face))
                && let Some((a, sg)) = kinetics::prop(&other, "facing").and_then(kinetics::facing_axis)
                && a == kinetics::axis_sign(facing).0
            {
                let f = kinetics::unit(a) * sg;
                facing = if c.sneaking { -f } else { f };
            }
            let (a, sg) = kinetics::axis_sign(facing);
            let at = |p: IVec3| level.block_state(p.to_array()).and_then(|s| level.state_string(s));
            let state = format!("create:gantry_shaft[facing={},part=single,powered=false]", facing_name(a, sg));
            let state = crate::create::gantry_part(&state, at(pos + facing).as_deref(), at(pos - facing).as_deref());
            level.block_state_id(&state).map(Some)
        }
        "create:gantry_carriage" => {
            // DirectionalAxisKineticBlock с гранью клика как facing; вал — поперёк рельса
            // (`GantryCarriageBlock.cycleAxisIfNecessary`).
            let facing = face_vec(c.face);
            let fa = kinetics::axis_sign(facing).0;
            let mut hv = look_vec(c.yaw, 0.0);
            hv.y = 0.0;
            let mut along = axis_along_first(facing, nearest_dir(hv), &shaft_toward);
            let rail = level.block_state((pos - facing).to_array()).and_then(|s| level.state_string(s)).filter(|s| kinetics::block_of(s) == "create:gantry_shaft");
            if let Some((ra, _)) = rail.as_deref().and_then(|s| kinetics::prop(s, "facing")).and_then(kinetics::facing_axis)
                && ra != fa
            {
                let rot = 3 - fa - ra;
                if kinetics::gauge_axis(fa, along) != rot {
                    along = !along;
                }
            }
            let (a, sg) = kinetics::axis_sign(facing);
            level.block_state_id(&format!("create:gantry_carriage[axis_along_first={along},facing={}]", facing_name(a, sg))).map(Some)
        }
        "create:rope_pulley" => {
            // HorizontalAxisKineticBlock: ось горизонтального вала рядом; иначе поперёк взгляда.
            let mut pref: Option<usize> = None;
            for d in [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z] {
                if shaft_toward(d) {
                    let a = kinetics::axis_sign(d).0;
                    if pref.is_some_and(|p| p != a) {
                        pref = None;
                        break;
                    }
                    pref = Some(a);
                }
            }
            let axis = pref.unwrap_or_else(|| {
                let mut v = look_vec(c.yaw, 0.0);
                v.y = 0.0;
                if kinetics::axis_sign(nearest_dir(v)).0 == 0 { 2 } else { 0 }
            });
            level.block_state_id(&format!("create:rope_pulley[axis={}]", AXES[axis])).map(Some)
        }
        "create:elevator_pulley" => {
            // HorizontalKineticBlock: к игроку (с Shift — от него); вал — по часовой от
            // `facing`, поэтому у вала рядом — поперёк него.
            let mut v = look_vec(c.yaw, 0.0);
            v.y = 0.0;
            let look = nearest_dir(v);
            let mut facing = if c.sneaking { look } else { -look };
            let shaft_axis = [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z].into_iter().find(|d| shaft_toward(*d)).map(|d| kinetics::axis_sign(d).0);
            if let Some(a) = shaft_axis
                && kinetics::axis_sign(facing).0 == a
            {
                let other = if a == 0 { 2 } else { 0 };
                let sg = if v[other] >= 0.0 { -1 } else { 1 };
                facing = kinetics::unit(other) * if c.sneaking { -sg } else { sg };
            }
            let (axis, sign) = kinetics::axis_sign(facing);
            level.block_state_id(&format!("create:elevator_pulley[facing={}]", facing_name(axis, sign))).map(Some)
        }
        "create:mechanical_press" => {
            // HorizontalKineticBlock: сторона с горизонтальным валом; иначе — к игроку.
            let mut preferred: Option<IVec3> = None;
            for d in [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z] {
                if shaft_toward(d) {
                    if preferred.is_some_and(|p| kinetics::axis_sign(p).0 != kinetics::axis_sign(d).0) {
                        preferred = None;
                        break;
                    }
                    preferred = Some(d);
                }
            }
            let facing = preferred.unwrap_or_else(|| {
                let mut v = look_vec(c.yaw, 0.0);
                v.y = 0.0;
                -nearest_dir(v)
            });
            let (axis, sign) = kinetics::axis_sign(facing);
            level.block_state_id(&format!("create:mechanical_press[facing={}]", facing_name(axis, sign))).map(Some)
        }
        _ => None,
    }
}

/// Состояние лебёдки или крепления верёвки при установке (`RopeHolderBlock`): `facing` — грань
/// клика; `axis_along_first` — если игрок смотрит не вдоль X.
pub(crate) fn rope_holder_state(name: &str, c: &mod_api::PlacementContext) -> String {
    let face = face_vec(c.face);
    let mut hv = look_vec(c.yaw, 0.0);
    hv.y = 0.0;
    let along = kinetics::axis_sign(nearest_dir(hv)).0 != 0;
    let (a, sg) = kinetics::axis_sign(face);
    format!("{}[axis_along_first={along},facing={}]", kinetics::block_of(name), facing_name(a, sg))
}

/// `DirectionalAxisKineticBlock`: вал вдоль первой из двух поперечных осей?
pub(crate) fn axis_along_first_pub(facing: IVec3, horizontal: IVec3, shaft_toward: &dyn Fn(IVec3) -> bool) -> bool {
    axis_along_first(facing, horizontal, &|d| shaft_toward(d))
}

fn axis_along_first(facing: IVec3, horizontal: IVec3, shaft_toward: &impl Fn(IVec3) -> bool) -> bool {
    let (fax, _) = kinetics::axis_sign(facing);
    if fax != 1 {
        let perp = if fax == 0 { IVec3::Z } else { IVec3::X };
        if [IVec3::Y, IVec3::NEG_Y].iter().any(|&d| shaft_toward(d)) || shaft_toward(perp) || shaft_toward(-perp) {
            return fax == 0;
        }
        return fax == 2;
    }
    let mut along = kinetics::axis_sign(horizontal).0 != 0;
    let mut pref: Option<IVec3> = None;
    for d in [IVec3::Z, IVec3::NEG_X, IVec3::NEG_Z, IVec3::X] {
        if !shaft_toward(d) {
            continue;
        }
        if pref.is_some_and(|p| kinetics::axis_sign(p).0 != kinetics::axis_sign(d).0) {
            pref = None;
            break;
        }
        pref = Some(d);
    }
    if let Some(p) = pref {
        along = kinetics::axis_sign(p).0 == 0;
    }
    along
}

/// Сторона блока как вектор.
pub(crate) fn face_vec(d: mod_api::Direction) -> IVec3 {
    match d {
        mod_api::Direction::Down => IVec3::NEG_Y,
        mod_api::Direction::Up => IVec3::Y,
        mod_api::Direction::North => IVec3::NEG_Z,
        mod_api::Direction::South => IVec3::Z,
        mod_api::Direction::West => IVec3::NEG_X,
        mod_api::Direction::East => IVec3::X,
    }
}

/// Сторона, с которой подходят валы, если они только с одной оси (`getPreferredFacing`).
pub(crate) fn preferred_facing(shaft_toward: &impl Fn(IVec3) -> bool) -> Option<IVec3> {
    let mut preferred: Option<IVec3> = None;
    for d in [IVec3::NEG_Y, IVec3::Y, IVec3::NEG_Z, IVec3::Z, IVec3::NEG_X, IVec3::X] {
        if shaft_toward(d) {
            if preferred.is_some_and(|p| kinetics::axis_sign(p).0 != kinetics::axis_sign(d).0) {
                return None;
            }
            preferred = Some(d);
        }
    }
    preferred
}

// ───────────────────────── гаечный ключ ─────────────────────────

/// Блоки, которые крутит и снимает ключ (`IWrenchable` в Create).
fn wrenchable(block: &str) -> bool {
    if crate::girders::is_girder(block) || block==crate::rose_lamp::ID || crate::fluids::is_tank(block) || crate::chute::plain(block) || crate::api::wrench::allowed(block) { return true; }
    crate::railway::operations::is_device(block) || matches!(block,crate::railway::ID | crate::railway::station::ID|"create:small_bogey"|"create:large_bogey") || crate::sliding_doors::is_door(block) || crate::valve::is_handle(block) || crate::nixie::is_nixie(block) || matches!(
        block,
        "create:framed_glass_trapdoor" | "create:train_trapdoor" | "create:railway_casing"
            | "create:refined_radiance_casing" | "create:shadow_steel_casing" | "create:andesite_ladder" | "create:brass_ladder" | "create:copper_ladder"
            | "create:andesite_scaffolding" | "create:brass_scaffolding" | "create:copper_scaffolding"
            | "create:andesite_bars" | "create:brass_bars" | "create:copper_bars"
            | "create:industrial_iron_block" | "create:weathered_iron_block" | "simulated:rope_winch"
            | crate::cart::ASSEMBLER | crate::cart::controller::ID
            | "create:factory_gauge"
            | crate::crafter::ID
            | "create:chain_conveyor"
            | "simulated:rope_connector"
            | "offroad:wheel_mount"
            | "create:shaft"
            | crate::engine::ID | crate::engine::POWERED
            | crate::whistle::ID | crate::whistle::EXT
            | "create:cogwheel"
            | "create:large_cogwheel"
            | "create:creative_motor"
            | "create:gearbox"
            | "create:encased_fan"
            | "create:belt"
            | "aeronautics:wooden_propeller"
            | "aeronautics:andesite_propeller"
            | "create:andesite_encased_shaft"
            | "create:brass_encased_shaft"
            | crate::sequencer::BLOCK
            | "create:gearshift"
            | "create:clutch"
            | "create:turntable"
            | "create:speedometer"
            | "create:hand_crank"
            | crate::fluids::HOSE
            | crate::fluids::VALVE
            | "create:encased_chain_drive"
            | "create:adjustable_chain_gearshift"
            | "create:water_wheel"
            | "create:mechanical_press"
            | "create:elevator_pulley"
            | "create:mechanical_drill"
            | "create:mechanical_saw"
            | "create:large_water_wheel"
            | "create:andesite_casing"
            | "create:copper_casing"
            | "create:brass_casing"
            | "create:mechanical_bearing"
            | "create:linear_chassis"
            | "create:secondary_linear_chassis"
            | "create:radial_chassis"
            | "create:sticker"
            | "create:contraption_controls"
            | "create:windmill_bearing"
            | "create:clockwork_bearing"
            | "create:mechanical_piston"
            | "create:sticky_mechanical_piston"
            | "create:piston_extension_pole"
            | "create:rope_pulley"
            | "create:gantry_shaft"
            | "create:gantry_carriage"
            | "create:mechanical_harvester"
            | "create:mechanical_plough"
            | crate::roller::ID
            | "create:cuckoo_clock"
            | "create:weighted_ejector"
            | "create:depot"
            | "create:nozzle"
            | "create:chute"
            | "create:smart_chute"
            | crate::detector::OBS | crate::detector::SWITCH
            | crate::placard::BELL | crate::placard::PLACARD
            | crate::requester::ID
            | "create:item_hatch"
            | "create:creative_crate"
            | "create:andesite_tunnel"
            | "create:brass_tunnel"
            | "create:andesite_funnel"
            | "create:brass_funnel"
            | "create:andesite_belt_funnel"
            | "create:brass_belt_funnel"
            | "create:portable_storage_interface"
            | crate::fluids::PFI
            | "create:deployer"
            | "create:basin"
            | "create:stressometer"
            | "create:andesite_encased_cogwheel"
            | "create:brass_encased_cogwheel"
            | "create:andesite_encased_large_cogwheel"
            | "create:brass_encased_large_cogwheel"
            | "create:rotation_speed_controller"
            | "create:flywheel"
            | "create:mechanical_pump"
            | "create:fluid_pipe"
            | crate::fluids::GLASS | crate::fluids::ENCASED | crate::fluids::SMART
            | "create:fluid_tank"
            | "create:spout"
            | "create:item_drain"
            | "create:pulse_repeater"
            | "create:pulse_extender"
            | "create:pulse_timer"
            | "create:powered_latch"
            | "create:powered_toggle_latch"
    ) || crate::bearing::is_sail(block)
}

/// Вектор, повёрнутый на 90° по часовой стрелке вокруг оси (`Direction.getClockWise(axis)`).
fn clockwise(v: IVec3, axis: usize) -> IVec3 {
    let m = kinetics::rot(axis, -90.0);
    let f = v.as_vec3();
    let r = [0, 1, 2].map(|i| (m[i][0] * f.x + m[i][1] * f.y + m[i][2] * f.z).round() as i32);
    IVec3::from_array(r)
}

/// `IWrenchable.getRotatedBlockState`: блок, повёрнутый ключом по грани с осью `face_axis`.
pub fn wrench_rotated(state: &str, face_axis: usize) -> String {
    let block = kinetics::block_of(state);
    if block == crate::sequencer::BLOCK { return crate::sequencer::wrench(state, face_axis); }
    if let Some(next)=match block{"create:small_bogey"=>Some("create:large_bogey"),"create:large_bogey"=>Some("create:small_bogey"),_=>None}{return state.replacen(block,next,1);}

    // Большое колесо держит структуру вокруг себя: ключ его не крутит, только снимает.
    // Комбайн и плуг (`AttachedActorBlock.onWrenched` — FAIL) и депо тоже.
    if matches!(block, "create:large_water_wheel" | "create:mechanical_harvester" | "create:mechanical_plough" | crate::roller::ID | "create:depot") {
        return state.to_owned();
    }
    // `FunnelBlock`/`BeltFunnelBlock`: брать ↔ класть.
    match block {
        "create:andesite_funnel" | "create:brass_funnel" => {
            let on = kinetics::prop(state, "extracting") == Some("true");
            return plotsrv::with_prop(state, "extracting", if on { "false" } else { "true" });
        }
        "create:andesite_belt_funnel" | "create:brass_belt_funnel" => {
            // `BeltFunnelBlock.onWrenched`.
            let next = match kinetics::prop(state, "shape") {
                Some("pushing") => "pulling",
                Some("pulling") => "pushing",
                Some("extended") => "retracted",
                Some("retracted") => "extended",
                _ => return state.to_owned(),
            };
            return plotsrv::with_prop(state, "shape", next);
        }
        _ => {}
    }
    // GaugeBlock (DirectionalAxisKineticBlock): по оси взгляда — меняется ось вала.
    if kinetics::prop(state, "axis_along_first").is_some()
        && let Some((axis, _)) = kinetics::prop(state, "facing").and_then(kinetics::facing_axis)
        && axis == face_axis
    {
        let along = kinetics::prop(state, "axis_along_first") == Some("true");
        let next = plotsrv::with_prop(state, "axis_along_first", if along { "false" } else { "true" });
        // `SawBlock.getRotatedBlockState`.
        return match kinetics::prop(state, "flipped") {
            Some(flipped) if face_axis == 1 && !along => plotsrv::with_prop(&next, "flipped", if flipped == "true" { "false" } else { "true" }),
            _ => next,
        };
    }
    if crate::contraption::is_chassis(block) {
        return crate::contraption::wrench_rotated(state, kinetics::unit(face_axis)).unwrap_or_else(|| state.to_owned());
    }
    // HorizontalKineticBlock: поворот только вокруг вертикали.
    // `AbstractDiodeBlock` (`IWrenchable` с `HORIZONTAL_FACING`) — так же.
    if (matches!(block, crate::fluids::HOSE | crate::engine::ID | crate::placard::PLACARD | "create:mechanical_press" | "create:elevator_pulley" | "create:cuckoo_clock" | "create:weighted_ejector" | "offroad:wheel_mount")
        || crate::sliding_doors::is_door(block)
        || crate::redstone::is_diode(block)
        || crate::nixie::is_nixie(block))
        && face_axis != 1
    {
        return state.to_owned();
    }
    // Насос ключом — в обратную сторону (`PumpBlock.getRotatedBlockState`).
    if block == "create:mechanical_pump" {
        let f = kinetics::prop(state, "facing").and_then(kinetics::facing_axis).map(|(a, s)| facing_name(a, -s)).unwrap_or("up");
        return plotsrv::with_prop(state, "facing", f);
    }
    // Трубы, баки, разливатель и слив ключом не крутятся.
    if matches!(block, "create:fluid_pipe" | crate::fluids::GLASS | crate::fluids::ENCASED | "create:fluid_tank" | "create:spout" | "create:item_drain") {
        return state.to_owned();
    }
    // HorizontalAxisKineticBlock: ключом по верху/низу — ось X ↔ Z.
    if matches!(block, "create:rotation_speed_controller" | crate::requester::ID) {
        if face_axis != 1 {
            return state.to_owned();
        }
        let x = kinetics::prop(state, "axis") == Some("x");
        return plotsrv::with_prop(state, "axis", if x { "z" } else { "x" });
    }
    if let Some(a) = kinetics::prop(state, "axis").and_then(|a| AXES.iter().position(|x| *x == a)) {
        let new = if a == face_axis { a } else { 3 - a - face_axis };
        return plotsrv::with_prop(state, "axis", AXES[new]);
    }
    if kinetics::block_of(state) != "create:belt"
        && let Some((axis, sign)) = kinetics::prop(state, "facing").and_then(kinetics::facing_axis)
    {
        if axis == face_axis {
            return state.to_owned();
        }
        let (na, ns) = kinetics::axis_sign(clockwise(kinetics::unit(axis) * sign, face_axis));
        let turned = plotsrv::with_prop(state, "facing", facing_name(na, ns));
        // Turned about the vertical, the shaft across goes with it.
        return match kinetics::prop(state, "axis_along_first") {
            Some(along) if face_axis == 1 => plotsrv::with_prop(&turned, "axis_along_first", if along == "true" { "false" } else { "true" }),
            _ => turned,
        };
    }
    state.to_owned()
}

/// Цепной привод заново по соседям (`ChainDriveBlock.getStateForPlacement`): часть цепи
/// и сторона по всем боковым соседям, начиная с одиночного.
pub fn chain_refresh(state: &str, state_at: impl Fn(IVec3) -> Option<String>) -> String {
    let mut state = plotsrv::with_prop(&plotsrv::with_prop(state, "part", "none"), "axis_along_first", "false");
    for d in [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z] {
        let Some(node) = kinetics::parse(&state) else { break };
        let face = kinetics::axis_sign(d);
        if face.0 == node.axis {
            continue;
        }
        let Some((part, first)) = kinetics::chain_of(node.kind) else { break };
        let nb = state_at(d).and_then(|s| kinetics::parse(&s)).and_then(|n| kinetics::chain_of(n.kind).map(|(part, first)| (n.axis, part, first)));
        let (np, nf) = kinetics::chain_update(node.axis, part, first, face, nb);
        let pname = kinetics::CHAIN_PARTS.iter().find(|p| p.1 == np).map_or("none", |p| p.0);
        state = plotsrv::with_prop(&plotsrv::with_prop(&state, "part", pname), "axis_along_first", if nf { "true" } else { "false" });
    }
    state
}

/// Случайное число 0..1 для высоты звука (из счётчика).
pub(crate) fn jitter() -> f32 {
    use std::sync::atomic::{AtomicU32, Ordering};
    static N: AtomicU32 = AtomicU32::new(0x9e37);
    let x = N.fetch_add(0x6d2b_79f5, Ordering::Relaxed);
    let x = (x ^ (x >> 15)).wrapping_mul(0x2c1b_3c6d);
    (x >> 8) as f32 / (1u32 << 24) as f32
}

fn play(host: &mut dyn ServerHost, level: LevelRef, sound: &str, at: DVec3, volume: f32, pitch: f32) {
    crate::sounds::play(host, level, sound, arr(at), mod_api::SoundSource::Blocks, volume, pitch);
}

struct Wrench;

#[mod_api::horizon_part]
impl ItemPart for Wrench {
    fn use_on(&self, host: HostSide, e: &mut UseOnEvent<'_>) -> Option<InteractionResult> {
        let pos = IVec3::from_array(e.pos);
        let HostSide::Server(host) = host else {
            // Клиент: машет рукой только над тем, что ключ берёт.
            let HostSide::Client(c) = host else { return None };
            let s = c
                .local_player()
                .and_then(|p| p.entity().level(&*c))
                .and_then(|l| l.block_state(&*c, e.pos))
                .and_then(|b| c.block_state_string(b))?;
            let tagged = c.local_player().is_some_and(|p| {
                p.entity().is_shift_key_down(&*c) == Some(true)
                    && p.entity().level(&*c).and_then(|l| l.block_state(&*c, e.pos)).is_some_and(|b| c.block_in_tag(b.block(), "create:wrench_pickup") == Some(true))
            });
            return (tagged || crate::copycats::is_copycat(&s) || wrenchable(kinetics::block_of(&s))).then_some(InteractionResult::Success);
        };
        let player = host.player(e.player)?;
        let level = player.entity().level(&*host)?;
        let sneaking = player.entity().is_shift_key_down(&*host).unwrap_or(false);
        let state = level.block_state(&*host, e.pos).and_then(|b| host.block_state_string(b)).unwrap_or_default();
        if crate::copycats::is_copycat(&state) {
            return crate::copycats::wrench(host, player, level, e.pos, &state, sneaking, IVec3::from_array(e.face), e.hit.point);
        }
        if let Some(r) = crate::rose_lamp::wrench(host, level, e.pos, &state, sneaking) { return Some(r); }
        if let Some(r) = crate::girders::wrench(host, player, level, e.pos, &state, sneaking, e.hit.point) { return Some(r); }
        if !sneaking && crate::brackets::remove(host, player, level, e.pos, &state) { return Some(InteractionResult::SuccessServer); }
        if !sneaking && kinetics::block_of(&state) == crate::crafter::ID {
            return crate::crafter::wrenched(host, level, pos, &state, IVec3::from_array(e.face), DVec3::from_array(e.hit.point));
        }
        if let Some(result) = crate::whistle::wrenched(host, level, pos, &state, sneaking, e.hit.point[1]) {
            return Some(result);
        }
        if kinetics::block_of(&state) == crate::factory::GAUGE {
            // `FactoryPanelBlock.onSneakWrenched`: снять панель под ключом. Без Shift панели
            // не поворачиваются (ячейки привязаны к грани).
            if !sneaking {
                return Some(InteractionResult::Pass);
            }
            return Some(crate::factory::sneak_wrenched(host, player, level, pos, DVec3::from_array(e.hit.point)));
        }
        if !sneaking
            && let Some(r) = crate::pipes::wrenched(host, player, level, pos, IVec3::from_array(e.face), DVec3::from_array(e.hit.point), &state)
        {
            return Some(r);
        }
        // `BasePropellerBlock.onWrenched`: и сбоку, но выше середины, — всё равно лопасти.
        let mut face = IVec3::from_array(e.face);
        if let Some(kinetics::Node { kind: Kind::Propeller { .. }, axis, dir, .. }) = kinetics::parse(&state)
            && (DVec3::from_array(e.hit.point) - pos.as_dvec3() - 0.5)[axis] * dir as f64 > 0.0
        {
            face = kinetics::unit(axis) * dir;
        }
        wrench_use(host, player, level, pos, face, sneaking, None)
    }
}

/// `IWrenchable.onSneakWrenched`: сломать блок в инвентарь игрока. Create берёт `Block.getDrops`,
/// не спрашивая нужного инструмента, а ломание игроком без него ничего не отдаёт.
pub(crate) fn wrench_break(host: &mut dyn ServerHost, player: mod_api::PlayerRef, level: LevelRef, p: [i32; 3]) -> bool {
    let gated = player.is_creative(&*host) != Some(true)
        && level.block_state(&*host, p).is_some_and(|b| player.has_correct_tool_for_drops(&*host, b) == Some(false));
    let drops = if gated {
        let wrench = mod_api::LivingRef::new(player.entity()).hand_item(&*host, mod_api::Hand::Main);
        level.block_drops(host, p, wrench.as_ref(), Some(player.entity())).ok().flatten().unwrap_or_default()
    } else {
        Vec::new()
    };
    let broken = player.destroy_block(host, p, true);
    if broken {
        for stack in drops {
            let _ = player.give_stack(host, stack);
        }
    }
    broken
}

/// Ключ по блоку `pos` уровня `level` с грани `face`. `body_at` — для блока на участке
/// тела: мировой центр клетки (звуки там), снятый блок идёт игроку в инвентарь.
/// `IWrenchable.playRotateSound`.
pub(crate) fn rotate_sound(host: &mut dyn ServerHost, level: LevelRef, at: DVec3) {
    play(host, level, "create:wrench_rotate", at, 1.0, jitter() + 0.5);
}

pub(crate) fn wrench_use(
    host: &mut dyn ServerHost,
    player: mod_api::PlayerRef,
    level: LevelRef,
    pos: IVec3,
    face: IVec3,
    sneaking: bool,
    body_at: Option<DVec3>,
) -> Option<InteractionResult> {
    let p = pos.to_array();
    let state = level.block_state(&*host, p).and_then(|b| host.block_state_string(b))?;
    let block = kinetics::block_of(&state).to_owned();
    if block == crate::cart::ASSEMBLER {
        return Some(crate::cart::wrenched(host, player, level, pos, &state, sneaking));
    }
    if !sneaking && block == crate::cart::controller::ID {
        return Some(crate::cart::controller::wrench(host, level, pos, &state));
    }
    if !sneaking && block == crate::railway::operations::SIGNAL {
        return Some(crate::railway::operations::wrench(host,level,player,pos,&state));
    }
    if !wrenchable(&block) {
        let tagged = |host: &dyn ServerHost| {
            let state = level.block_state(host, p)?;
            host.block_in_tag(state.block(), "create:wrench_pickup")
        };
        if !sneaking || body_at.is_some() || tagged(&*host) != Some(true) {
            return None;
        }
        // `WrenchItem.onItemUseOnOther`: чужой блок из `create:wrench_pickup` — в инвентарь;
        // нужный инструмент не спрашивается.
        if player.is_creative(&*host) != Some(true) {
            let wrench = mod_api::LivingRef::new(player.entity()).hand_item(&*host, mod_api::Hand::Main);
            for stack in level.block_drops(host, p, wrench.as_ref(), Some(player.entity())).ok().flatten().unwrap_or_default() {
                let _ = player.give_stack(host, stack);
            }
        }
        if matches!(level.destroy_block(host, p, false, None, false), Ok(Some(_))) {
            play(host, level, "create:wrench_remove", pos.as_dvec3() + 0.5, 1.0, jitter() * 0.5 + 0.5);
        }
        return Some(InteractionResult::SuccessServer);
    }
    let dim = level.dimension().id(&*host)?;
    // Ключ в `simulated:destroys_rope`: по лебёдке или креплению с верёвкой — снять верёвку.
    if crate::rope::cut_at(host, &dim, level, pos, Some(player)) {
        return Some(InteractionResult::SuccessServer);
    }
    let center = body_at.unwrap_or(pos.as_dvec3() + 0.5);
    let done = |_: &mut dyn ServerHost| {
        if body_at.is_some() {
            crate::plot::push_change(pos);
        }
        Some(InteractionResult::SuccessServer)
    };
    if crate::fluids::is_tank(&block) && !sneaking {
        crate::fluids::toggle_windows(host, level, &dim, pos);
        return done(host);
    }
    // Шестерня в корпусе: с Shift по любой грани — снять только корпус, шестерня остаётся
    // (`onSneakWrenched`); без Shift по грани оси — вал наружу (`onWrenched`).
    if let Some(n) = kinetics::parse(&state)
        && let Kind::EncasedCog { large, top, bottom, .. } = n.kind
        && (sneaking || kinetics::axis_sign(face).0 == n.axis)
    {
        let new = if sneaking {
            format!("create:{}cogwheel[axis={}]", if large { "large_" } else { "" }, AXES[n.axis])
        } else {
            let positive = kinetics::axis_sign(face).1 > 0;
            let (top, bottom) = if positive { (!top, bottom) } else { (top, !bottom) };
            plotsrv::with_prop(&plotsrv::with_prop(&state, "top_shaft", if top { "true" } else { "false" }), "bottom_shaft", if bottom { "true" } else { "false" })
        };
        if create::set_state_pub(host, &dim, p, &new) {
            let sound = if sneaking { "create:wrench_remove" } else { "create:wrench_rotate" };
            play(host, level, sound, center, 1.0, jitter() + 0.5);
        }
        return done(host);
    }
    let bare = crate::api::encasing::bare(&block).or_else(|| block.ends_with("_encased_shaft").then_some("create:shaft"));
    if let Some(bare) = bare.filter(|_| sneaking) {
        // EncasedShaftBlock.onSneakWrenched: корпус снимается, остаётся вал.
        let axis = kinetics::prop(&state, "axis").unwrap_or("y");
        create::set_state_pub(host, &dim, p, &format!("{bare}[axis={axis}]"));
        if let Some(item) = crate::api::encasing::returned(&block).filter(|_| !player.is_creative(&*host).unwrap_or(false))
            && let Some(stack) = mod_api::Identifier::parse(item).ok().and_then(|id| host.item_key(&id)).and_then(|k| mod_api::ItemStack::new(k, 1))
        {
            let _ = player.give_stack(host, stack);
        }
        play(host, level, "create:wrench_remove", center, 1.0, jitter() * 0.5 + 0.5);
        return done(host);
    }
    if sneaking && block == crate::chainconv::CONVEYOR {
        // ChainConveyorBlock.onSneakWrenched: цепи — игроку, не на землю.
        crate::chainconv::sneak_wrenched(host, player, level, &dim, pos);
    }
    if let Some(side) = crate::transport::dir_of(face)
        && crate::api::wrench::detached(host, level, player, p, side, &state)
        && !sneaking
    {
        return done(host);
    }
    if sneaking {
        // onSneakWrenched: блок — в инвентарь (в творческом — просто снять).
        let removed = if body_at.is_some() {
            let creative = player.is_creative(&*host).unwrap_or(false);
            match level.destroy_block(host, p, !creative, None, true) {
                Ok(Some(drops)) => {
                    for st in drops {
                        let _ = player.give_stack(host, st);
                    }
                    true
                }
                Ok(None) => true,
                Err(_) => false,
            }
        } else {
            wrench_break(host, player, level, p)
        };
        if removed {
            play(host, level, "create:wrench_remove", center, 1.0, jitter() * 0.5 + 0.5);
        }
        return done(host);
    }
    if let Some(side) = crate::transport::dir_of(face)
        && crate::api::wrench::used(host, level, player, p, side, &state)
    {
        play(host, level, "create:wrench_rotate", center, 1.0, jitter() + 0.5);
        return done(host);
    }
    if let Some(kinetics::Node { kind: Kind::Propeller { .. }, axis, dir, reversed, .. }) = kinetics::parse(&state)
        && face == kinetics::unit(axis) * dir
    {
        create::set_state_pub(host, &dim, p, &plotsrv::with_prop(&state, "reversed", if reversed { "false" } else { "true" }));
        play(host, level, "create:wrench_rotate", center, 1.0, jitter() + 0.5);
        return done(host);
    }
    if block == crate::railway::ID {return done(host);}
    if block == "create:belt" {
        // BeltBlock.onWrenched: снять корпус, или шкив — обратно в середину (вал игроку).
        let b = kinetics::parse_belt(&state)?;
        if b.casing {
            crate::beltcase::set_casing(host, &dim, level, IVec3::from_array(p), crate::beltcase::Casing::None);
            return done(host);
        }
        if b.part == Part::Pulley {
            create::set_state_pub(host, &dim, p, &plotsrv::with_prop(&state, "part", "middle"));
            if !player.is_creative(&*host).unwrap_or(false)
                && let Some(key) = mod_api::Identifier::parse("create:shaft").ok().and_then(|id| host.item_key(&id))
                && let Some(stack) = mod_api::ItemStack::new(key, 1)
            {
                let _ = player.give_stack(host, stack);
            }
            return done(host);
        }
        return None;
    }
    if crate::chute::plain(&block) {
        let r = crate::chute::wrenched(host, level, &dim, pos, &state);
        return if matches!(r, InteractionResult::Pass) { Some(r) } else { done(host) };
    }
    // Туннель: ключом — окно (`BeltTunnelBlock.onWrenched`), иначе ничего.
    if crate::tunnel::is_tunnel(&block) {
        let new = crate::tunnel::wrenched(&state)?;
        create::set_state_pub(host, dim.as_str(), p, &new);
        return done(host);
    }
    // Чаша: ключом — сторона носика (`BasinBlockEntity.onWrenched`), не поворот.
    if block == crate::processing::BASIN {
        if crate::processing::basin_wrenched(&dim, pos, face) {
            play(host, level, "create:wrench_rotate", center, 1.0, jitter() + 0.5);
        }
        return done(host);
    }
    // Активатор: ключом по концу с рукой — режим, а не поворот.
    if crate::deployer::wrench_mode(&dim, pos, &state, face) {
        play(host, level, "create:wrench_rotate", center, 1.0, jitter() + 0.5);
        return done(host);
    }
    let face_axis = kinetics::axis_sign(face).0;
    // `DirectedDirectionalBlock`: наблюдатель, порог и такие же блоки аддонов.
    let mut rotated = if matches!(kinetics::prop(&state, "target"), Some("floor" | "wall" | "ceiling")) {
        crate::detector::rotate(&state, face)
    } else { wrench_rotated(&state, face_axis) };
    // Выдвинуть шлюз над наклонным ремнём нельзя.
    if kinetics::prop(&rotated, "shape") == Some("extended") && block.ends_with("_belt_funnel") {
        let below = level.block_state(&*host, [p[0], p[1] - 1, p[2]]).and_then(|b| host.block_state_string(b)).unwrap_or_default();
        if kinetics::block_of(&below) == "create:belt" && kinetics::parse_belt(&below).is_some_and(|b| b.slope != kinetics::Slope::Horizontal) {
            rotated = state.clone();
        }
    }
    if rotated != state && kinetics::parse(&rotated).is_some_and(|n| kinetics::chain_of(n.kind).is_some()) {
        let at = |d: IVec3| {
            let q = pos + d;
            level.block_state(&*host, [q.x, q.y, q.z]).and_then(|b| host.block_state_string(b))
        };
        rotated = chain_refresh(&rotated, at);
    }
    if rotated != state && !crate::engine::valid(host, level, pos, &rotated) {
        return None;
    }
    if rotated != state && create::set_state_pub(host, &dim, p, &rotated) {
        play(host, level, "create:wrench_rotate", center, 1.0, jitter() + 0.5);
        crate::elevator::settle_kind(host, level, pos);
        if body_at.is_none()
            && crate::transport::is_belt_funnel(&block)
            && kinetics::prop(&state, "shape") == Some("retracted")
            && let Some(facing) = kinetics::prop(&rotated, "facing").and_then(plotsrv::direction_named)
            && facing.y == 0
            && kinetics::prop(&crate::transport::state_at(&*host, level, pos), "shape") == Some("extended")
            && extended_funnel_opposite(&crate::transport::state_at(&*host, level, pos + facing), facing)
        {
            crate::advancements::award(host, player, crate::advancements::Builtin::FunnelKiss);
        }
    }
    done(host)
}

fn extended_funnel_opposite(s: &str, facing: IVec3) -> bool {
    crate::transport::is_belt_funnel(kinetics::block_of(s))
        && kinetics::prop(s, "shape") == Some("extended")
        && kinetics::prop(s, "facing").and_then(plotsrv::direction_named) == Some(-facing)
}

// ───────────────────────── соединитель ремня ─────────────────────────


/// Первый вал, выбранный соединителем: игрок → (измерение, клетка).
static FIRST: Mutex<Vec<(u128, String, IVec3)>> = Mutex::new(Vec::new());

/// Скорости последнего расчёта сетей (измерение → клетка → скорость).
static SPEEDS: Mutex<Option<HashMap<String, HashMap<IVec3, f64>>>> = Mutex::new(None);

/// Скорость клетки `p` измерения `dim` по последнему расчёту сетей.
pub(crate) fn speed_at(dim: &str, p: IVec3) -> f64 {
    SPEEDS.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|m| m.get(dim)).and_then(|m| m.get(&p)).copied().unwrap_or(0.0)
}

/// То же, но `None`, пока сети измерения здесь не считались (клиент чужого сервера).
pub(crate) fn known_speed(dim: &str, p: IVec3) -> Option<f64> {
    SPEEDS.lock().unwrap_or_else(|e| e.into_inner()).as_ref()?.get(dim).map(|m| m.get(&p).copied().unwrap_or(0.0))
}

#[cfg(test)]
pub(crate) fn machine_fixture_speed(dim: &str, p: IVec3, speed: f64) {
    SPEEDS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_with(HashMap::new)
        .entry(dim.to_owned())
        .or_default()
        .insert(p, speed);
}

static STRESS: Mutex<Option<HashMap<String, HashMap<IVec3, (f64, f64, usize)>>>> = Mutex::new(None);

/// Сети измерения после расчёта: клетка → (нагрузка, мощность, номер) её сети.
pub(crate) fn set_stress(dim: &str, nets: &[kinetics::Net]) {
    let mut m = HashMap::new();
    for (i, n) in nets.iter().enumerate() {
        for p in n.cells.keys() {
            m.insert(*p, (n.stress.stress, n.stress.capacity, i));
        }
    }
    STRESS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).insert(dim.to_owned(), m);
}

/// `KineticBlockEntity.stress`/`capacity` сети клетки `p` (`StressGaugeBlockEntity`).
pub(crate) fn stress_at(dim: &str, p: IVec3) -> (f64, f64) {
    STRESS.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|m| m.get(dim)).and_then(|m| m.get(&p)).map_or((0.0, 0.0), |n| (n.0, n.1))
}

/// Все клетки сети, в которой крутится клетка `p`, и она сама.
pub(crate) fn net_cells(dim: &str, p: IVec3) -> Vec<IVec3> {
    let guard = STRESS.lock().unwrap_or_else(|e| e.into_inner());
    let Some(cells) = guard.as_ref().and_then(|m| m.get(dim)) else { return Vec::new() };
    let Some(&(_, _, net)) = cells.get(&p) else { return Vec::new() };
    cells.iter().filter(|(_, c)| c.2 == net).map(|(p, _)| *p).collect()
}

fn shaft_axis(state: &str) -> Option<usize> {
    if kinetics::block_of(state) != "create:shaft" {
        return None;
    }
    AXES.iter().position(|a| Some(*a) == kinetics::prop(state, "axis"))
}

/// `BeltConnectorItem.canConnect`: можно ли протянуть ремень между валами `a` и `b`.
pub fn can_connect(state_at: impl Fn(IVec3) -> Option<String>, a: IVec3, b: IVec3, speed: impl Fn(IVec3) -> f64) -> bool {
    let d = b - a;
    if d.as_dvec3().length_squared() >= (cfg::MAX_BELT_LENGTH.get() * cfg::MAX_BELT_LENGTH.get()) as f64 {
        return false;
    }
    let Some(axis) = state_at(a).as_deref().and_then(shaft_axis) else { return false };
    if d[axis] != 0 {
        return false;
    }
    let (x, y, z) = (d.x.abs(), d.y.abs(), d.z.abs());
    let sames = (x == y) as i32 + (y == z) as i32 + (z == x) as i32;
    if sames != 1 {
        return false;
    }
    if state_at(b).as_deref().and_then(shaft_axis) != Some(axis) {
        return false;
    }
    if axis == 1 && d.x != 0 && d.z != 0 {
        return false;
    }
    let (s1, s2) = (speed(a), speed(b));
    if s1 != 0.0 && s2 != 0.0 && s1.signum() != s2.signum() {
        return false;
    }
    let step = d.signum();
    let mut p = a + step;
    let mut limit = 1000;
    while p != b && limit > 0 {
        limit -= 1;
        let Some(s) = state_at(p) else { return false };
        if shaft_axis(&s) != Some(axis) && !createui::replaceable(kinetics::block_of(&s)) {
            return false;
        }
        p += step;
    }
    true
}

/// Сегменты ремня между валами `start` и `end` (`createBelts`): клетка и её ремень.
pub fn belt_between(start: IVec3, end: IVec3, start_axis: usize, shaft_at: impl Fn(IVec3) -> Option<usize>) -> Vec<(IVec3, Belt)> {
    let d = end - start;
    let mut slope = if d.y != 0 {
        if d.x != 0 || d.z != 0 {
            if d.y > 0 { Slope::Upward } else { Slope::Downward }
        } else {
            Slope::Vertical
        }
    } else {
        Slope::Horizontal
    };
    // getFacingFromTo
    let belt_axis = if start.x == end.x { 2 } else { 0 };
    let sign = if d.x == 0 && d.z == 0 {
        if d.y > 0 { 1 } else { -1 }
    } else if d[belt_axis] > 0 {
        1
    } else {
        -1
    };
    let mut facing_axis = belt_axis;
    if d.x == d.z {
        facing_axis = if start_axis == 0 { 2 } else { 0 };
    }
    let facing = match (facing_axis, sign > 0) {
        (0, true) => 1u8,
        (0, false) => 3,
        (_, true) => 2,
        (_, false) => 0,
    };
    // getBeltChainBetween
    let mut cells = Vec::new();
    let mut cur = start;
    let fv = kinetics::Belt { facing, slope, part: Part::Middle, casing: false }.facing_vec();
    let mut limit = 1000;
    loop {
        cells.push(cur);
        if slope == Slope::Vertical {
            cur += IVec3::Y * sign;
        } else {
            cur += fv;
            if slope != Slope::Horizontal {
                cur += IVec3::Y * if slope == Slope::Upward { 1 } else { -1 };
            }
        }
        limit -= 1;
        if cur == end || limit <= 0 {
            break;
        }
    }
    cells.push(end);
    let mut out = Vec::new();
    for p in cells {
        let mut part = if p == start {
            Part::Start
        } else if p == end {
            Part::End
        } else {
            Part::Middle
        };
        let shaft = shaft_at(p);
        if part == Part::Middle && shaft.is_some() {
            part = Part::Pulley;
        }
        if shaft == Some(1) {
            slope = Slope::Sideways;
        }
        out.push((p, Belt { facing, slope, part, casing: false }));
    }
    out
}

struct BeltConnector;

#[mod_api::horizon_part]
impl ItemPart for BeltConnector {
    fn use_on(&self, host: HostSide, e: &mut UseOnEvent<'_>) -> Option<InteractionResult> {
        let HostSide::Server(host) = host else {
            let HostSide::Client(c) = host else { return None };
            let s = c
                .local_player()
                .and_then(|p| p.entity().level(&*c))
                .and_then(|l| l.block_state(&*c, e.pos))
                .and_then(|b| c.block_state_string(b))?;
            return Some(if shaft_axis(&s).is_some() { InteractionResult::Success } else { InteractionResult::Fail });
        };
        let pos = IVec3::from_array(e.pos);
        let player = host.player(e.player)?;
        let entity = player.entity();
        let level = entity.level(&*host)?;
        let dim = level.dimension().id(&*host)?;
        if entity.is_shift_key_down(&*host).unwrap_or(false) {
            FIRST.lock().unwrap_or_else(|e| e.into_inner()).retain(|f| f.0 != e.player);
            return Some(InteractionResult::SuccessServer);
        }
        let h = &*host;
        let state_at = |p: IVec3| level.block_state(h, p.to_array()).and_then(|b| h.block_state_string(b));
        if state_at(pos).as_deref().and_then(shaft_axis).is_none() {
            return Some(InteractionResult::Fail);
        }
        let first = {
            let mut g = FIRST.lock().unwrap_or_else(|e| e.into_inner());
            let found = g.iter().find(|f| f.0 == e.player && f.1 == dim).map(|f| f.2);
            g.retain(|f| f.0 != e.player);
            found.filter(|f| state_at(*f).as_deref().and_then(shaft_axis).is_some() && f.as_dvec3().distance(pos.as_dvec3()) < (cfg::MAX_BELT_LENGTH.get() * 2) as f64)
        };
        let Some(first) = first else {
            FIRST.lock().unwrap_or_else(|e| e.into_inner()).push((e.player, dim, pos));
            return Some(InteractionResult::SuccessServer);
        };
        if first == pos {
            return Some(InteractionResult::SuccessServer);
        }
        let speeds = SPEEDS.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|m| m.get(&dim).cloned()).unwrap_or_default();
        if !can_connect(&state_at, first, pos, |p| speeds.get(&p).copied().unwrap_or(0.0)) {
            return Some(InteractionResult::Fail);
        }
        let start_axis = state_at(first).as_deref().and_then(shaft_axis).unwrap_or(0);
        let segments = belt_between(first, pos, start_axis, |p| state_at(p).as_deref().and_then(shaft_axis));
        let mid = (first.as_dvec3() + pos.as_dvec3()) * 0.5 + 0.5;
        play(host, level, "minecraft:block.wool.place", mid, 0.5, 1.0);
        for (p, b) in &segments {
            let here = level.block_state(&*host, p.to_array()).and_then(|s| host.block_state_string(s)).unwrap_or_default();
            if !createui::replaceable(kinetics::block_of(&here)) {
                let _ = level.destroy_block(host, p.to_array(), false, None, false);
            }
            create::set_state_pub(host, &dim, p.to_array(), &b.state_string());
        }
        if !segments.is_empty()
            && segments.iter().all(|(p, b)| {
                level.block_state(&*host, p.to_array())
                    .and_then(|s| host.block_state_string(s))
                    .as_deref()
                    .and_then(kinetics::parse_belt) == Some(*b)
            })
        {
            crate::advancements::award(host, player, crate::advancements::Builtin::Belt);
        }
        if !player.is_creative(&*host).unwrap_or(false) {
            let living = mod_api::LivingRef::new(entity);
            if let Some(stack) = living.hand_item(&*host, e.hand) {
                let _ = living.set_hand_item(host, e.hand, stack.shrink(1));
            }
        }
        Some(InteractionResult::SuccessServer)
    }
}

// ───────────────────────── ремень: клики ─────────────────────────

/// Вал в руке по середине ремня (без Shift) — клик забирает сервер (шкив). Общее правило
/// сервера и клиента (`clicks::client_takes_click`).
pub(crate) fn belt_takes(state: &str, held: &str, sneaking: bool) -> bool {
    !sneaking && held == "create:shaft" && kinetics::parse_belt(state).is_some_and(|b| b.part == Part::Middle)
}

/// ПКМ валом по середине ремня — шкив (`BeltBlock.useItemOn`).
pub(crate) fn belt_use_item(host: &mut dyn ServerHost, e: &mut mod_api::UseItemOnEvent<'_>, b: Belt) -> Option<InteractionResult> {
    let stack = e.click.stack?;
    let player = host.player(e.click.player)?;
    let state = host.block_state_string(e.state)?;
    if !belt_takes(&state, &stack.item().id(&*host), player.entity().is_shift_key_down(&*host).unwrap_or(false)) {
        return None;
    }
    let _ = b;
    let dim = e.click.dimension.key().id().to_owned();
    create::set_state_pub(host, &dim, e.click.pos, &plotsrv::with_prop(&state, "part", "pulley"));
    if !player.is_creative(&*host).unwrap_or(false) {
        let living = mod_api::LivingRef::new(player.entity());
        if let Some(s) = living.hand_item(&*host, e.click.hand) {
            let _ = living.set_hand_item(host, e.click.hand, s.shrink(1));
        }
    }
    Some(InteractionResult::SuccessServer)
}

/// ПКМ пустой рукой по ремню — забрать предметы с этого сегмента.
pub(crate) fn belt_take(host: &mut dyn ServerHost, e: &mut mod_api::UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
    let player = host.player(e.click.player)?;
    let level = player.entity().level(&*host)?;
    let seg = IVec3::from_array(e.click.pos);
    let dim = host.dimension().to_owned();
    let took = crate::beltinv::take_at(host, &dim, level, seg);
    if took.is_empty() {
        return Some(InteractionResult::Pass);
    }
    for stack in took {
        let _ = player.give_stack(host, stack);
    }
    let _ = level.play_sound(host, "minecraft:entity.item.pickup", arr(seg.as_dvec3() + 0.5), mod_api::SoundSource::Players, 0.2, 1.0 + jitter());
    Some(InteractionResult::SuccessServer)
}

// ───────────────────────── ремень: перевозка ─────────────────────────

/// Что ремень делает с существом за тик (`BeltMovementHandler.transportEntity`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Carry {
    /// Сдвиг вдоль ремня (с подъёмом или спуском на наклоне).
    pub movement: DVec3,
    /// Подтягивание к середине ремня (если существо само не идёт).
    pub centering: DVec3,
}

/// Перевозка существа с ногами в `e` ремнём `b` в клетке `pos` со скоростью `speed`.
pub fn belt_carry(b: &Belt, pos: IVec3, speed: f32, e: DVec3) -> Option<Carry> {
    if !b.can_transport() || speed.abs() < 1.0 {
        return None;
    }
    // Не на ремне сверху.
    if e.y - 0.25 < pos.y as f64 {
        return None;
    }
    let (axis, fsign) = b.facing_axis();
    let movement_speed = speed as f64 / 480.0;
    let movement_dir = if axis == 0 { DVec3::NEG_X } else { DVec3::Z };
    let mut movement = movement_dir * movement_speed;
    let diff_center = if axis == 2 { pos.x as f64 + 0.5 - e.x } else { pos.z as f64 + 0.5 - e.z };
    if diff_center.abs() > 48.0 / 64.0 {
        return None;
    }
    // Куда ремень везёт: знак вдоль оси `facing`.
    let move_sign = if speed < 0.0 { 1 } else { -1 };
    let rel = e.y - pos.y as f64;
    let top = 13.0 / 16.0;
    let up_end = if b.slope == Slope::Upward { Part::End } else { Part::Start };
    let up_start = if b.slope == Slope::Upward { Part::Start } else { Part::End };
    let on_slope = b.slope != Slope::Horizontal
        && (b.part == Part::Middle || b.part == Part::Pulley || (b.part == up_end && rel < top) || (b.part == up_start && rel > top));
    let with_facing = move_sign == fsign;
    let mut down = on_slope && b.slope == if with_facing { Slope::Downward } else { Slope::Upward };
    let mut up = on_slope && b.slope == if with_facing { Slope::Upward } else { Slope::Downward };
    if axis == 2 {
        std::mem::swap(&mut down, &mut up);
    }
    let along = movement[axis].abs();
    if up {
        movement.y += along;
    }
    if down {
        movement.y -= along;
    }
    let centering_dir = if axis == 2 { DVec3::X } else { DVec3::Z };
    let centering = centering_dir * diff_center * movement_speed.abs().min(0.1) * 4.0;
    Some(Carry { movement, centering })
}

/// Сдвиг коробки `bb` на `m`, остановленный коробками `boxes` (по осям Y, X, Z).
pub fn clip_move(boxes: &[[f64; 6]], bb: [f64; 6], m: DVec3) -> DVec3 {
    let mut b = bb;
    let mut out = m;
    for axis in [1usize, 0, 2] {
        let mut d = m[axis];
        if d == 0.0 {
            continue;
        }
        for c in boxes {
            let overlap = (0..3).filter(|&i| i != axis).all(|i| b[i] < c[i + 3] - 1e-7 && b[i + 3] > c[i] + 1e-7);
            if !overlap {
                continue;
            }
            if d > 0.0 && b[axis + 3] <= c[axis] + 1e-7 {
                d = d.min(c[axis] - b[axis + 3]);
            } else if d < 0.0 && b[axis] >= c[axis + 3] - 1e-7 {
                d = d.max(c[axis + 3] - b[axis]);
            }
        }
        out[axis] = d;
        b[axis] += d;
        b[axis + 3] += d;
    }
    out
}

// ───────────────────────── вентилятор: поток воздуха ─────────────────────────

/// Поток воздуха вентилятора (`AirCurrent`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Airflow {
    /// Центр вентилятора (мир).
    pub origin: DVec3,
    /// Куда смотрит вентилятор (единичный вектор, мир).
    pub facing: DVec3,
    /// Дует (вдоль `facing`) или тянет.
    pub pushing: bool,
    /// Длина потока до препятствия.
    pub length: f64,
    /// Скорость вентилятора по модулю.
    pub speed: f64,
}

/// Дальность потока при скорости `speed` (`IAirCurrentSource.getMaxDistance`: от 3 блоков до
/// `fanPushDistance` или `fanPullDistance`).
pub fn max_distance(speed: f64, pushing: bool) -> f64 {
    let f = (speed.abs() / cfg::FAN_ROTATION_ARGMAX.get() as f64).min(1.0);
    let far = if pushing { cfg::FAN_PUSH_DISTANCE.get() } else { cfg::FAN_PULL_DISTANCE.get() };
    3.0 + (far as f64 - 3.0) * f
}

/// Дует ли вентилятор со скоростью `speed` (вокруг +оси) и `facing` знака `dir` вперёд.
pub fn fan_pushing(speed: f64, dir: i32) -> bool {
    speed * dir as f64 > 0.0
}

impl Airflow {
    /// Расстояние от вентилятора до существа с центром `p` и полушириной `half`, если оно в
    /// потоке.
    pub fn reach(&self, p: DVec3, half: f64, height: f64) -> Option<f64> {
        let front = self.origin + self.facing * 0.5;
        let along = (p - front).dot(self.facing);
        if along < -half || along > self.length + half {
            return None;
        }
        let side = p - front - self.facing * along;
        // Поперёк — квадрат 1×1 потока против коробки существа.
        let lim = DVec3::splat(0.5 + half) + DVec3::new(0.0, height * 0.5, 0.0);
        if side.x.abs() > lim.x || side.y.abs() > lim.y || side.z.abs() > lim.z {
            return None;
        }
        Some(p.distance(self.origin).max(0.05))
    }

    /// Новая скорость существа (`AirCurrent.tickAffectedEntities`).
    pub fn push(&self, v: DVec3, dist: f64, sneaking: bool) -> DVec3 {
        let flow = if self.pushing { self.facing } else { -self.facing };
        let modifier = if sneaking { 4096.0 } else { 512.0 };
        let acc = self.speed / modifier / (dist / max_distance(self.speed, self.pushing));
        let d = (flow * acc - v).clamp(DVec3::splat(-5.0), DVec3::splat(5.0));
        v + d / 8.0
    }
}

/// Длина потока от клетки вентилятора `start` вдоль `d` (`AirCurrent.getFlowLimit`):
/// `boxes(cell)` — коробки столкновения клетки (относительно её угла).
pub fn flow_limit(start: IVec3, d: IVec3, max: f64, boxes: impl Fn(IVec3) -> Option<Vec<[f64; 6]>>) -> f64 {
    let (axis, sign) = kinetics::axis_sign(d);
    let mut i = 0;
    while (i as f64) < max {
        let cell = start + d * (i + 1);
        let Some(bs) = boxes(cell) else { return i as f64 };
        if bs.is_empty() {
            i += 1;
            continue;
        }
        let full = bs.iter().any(|b| b[0] <= 1e-6 && b[1] <= 1e-6 && b[2] <= 1e-6 && b[3] >= 1.0 - 1e-6 && b[4] >= 1.0 - 1e-6 && b[5] >= 1.0 - 1e-6);
        if full {
            return i as f64;
        }
        // Глубина, на которую поток проходит в клетку, по пяти точкам сечения.
        let others: Vec<usize> = (0..3).filter(|&k| k != axis).collect();
        let mut depth: f64 = 0.0;
        let mut hole = false;
        for (u, v) in [(0.25, 0.25), (0.25, 0.75), (0.5, 0.5), (0.75, 0.25), (0.75, 0.75)] {
            let hit: Vec<&[f64; 6]> =
                bs.iter().filter(|b| b[others[0]] <= u && b[others[0] + 3] >= u && b[others[1]] <= v && b[others[1] + 3] >= v).collect();
            if hit.is_empty() {
                hole = true;
                break;
            }
            let dd = if sign > 0 {
                hit.iter().map(|b| b[axis]).fold(f64::INFINITY, f64::min)
            } else {
                1.0 - hit.iter().map(|b| b[axis + 3]).fold(f64::NEG_INFINITY, f64::max)
            };
            depth = depth.max(dd);
        }
        if hole {
            i += 1;
            continue;
        }
        return (i as f64 + depth + 1.0 / 32.0).min(max);
    }
    max
}

/// Коробки столкновения клетки мира относительно её угла (None — не загружена).
pub(crate) fn cell_boxes(host: &dyn Host, level: LevelRef, p: IVec3) -> Option<Vec<[f64; 6]>> {
    if let Some(s) = crate::ponder::show::seen(p.to_array()) {
        return Some(crate::ponder::show::boxes_of(host, &s));
    }
    level.block_state(host, p.to_array())?;
    let f = p.as_dvec3();
    let aabb = [f.x + 1e-4, f.y + 1e-4, f.z + 1e-4, f.x + 1.0 - 1e-4, f.y + 1.0 - 1e-4, f.z + 1.0 - 1e-4];
    Some(
        level
            .collision_boxes(host, aabb)
            .unwrap_or_default()
            .into_iter()
            .map(|b| [b[0] - f.x, b[1] - f.y, b[2] - f.z, b[3] - f.x, b[4] - f.y, b[5] - f.z].map(|x| x.clamp(0.0, 1.0)))
            .filter(|b| b[3] > b[0] && b[4] > b[1] && b[5] > b[2])
            .collect(),
    )
}

/// `AirCurrent.shouldAlwaysPass`: поток проходит сквозь блок (у маскировки — по её материалу).
fn fan_passes(host: &dyn Host, level: LevelRef, p: IVec3) -> bool {
    let Some(state) = level.block_state(host, p.to_array()) else { return false };
    let copycat = host.block_state_string(state).is_some_and(|s| crate::copycats::is_copycat(&s));
    copycat
        .then(|| crate::copycats::material_state(host, level, p.to_array()))
        .flatten()
        .or(Some(state))
        .is_some_and(|s| {
            host.block_in_tag(s.block(), "create:fan_transparent") == Some(true)
                || host.block_state_string(s).is_some_and(|t| crate::api::airflow::passes(kinetics::block_of(&t)))
        })
}

/// `cell_boxes` для потока: проходимые для него блоки — как пустые.
pub(crate) fn flow_boxes(host: &dyn Host, level: LevelRef, p: IVec3) -> Option<Vec<[f64; 6]>> {
    let boxes = cell_boxes(host, level, p)?;
    Some(if !boxes.is_empty() && fan_passes(host, level, p) { Vec::new() } else { boxes })
}

/// Поток вентилятора мира в `p`, смотрящего `n`, со скоростью `speed`.
fn world_airflow(host: &dyn Host, level: LevelRef, p: IVec3, axis: usize, dir: i32, speed: f64) -> Airflow {
    let d = kinetics::unit(axis) * dir;
    let length = flow_limit(p, d, max_distance(speed, fan_pushing(speed, dir)), |c| flow_boxes(host, level, c));
    Airflow { origin: p.as_dvec3() + 0.5, facing: d.as_dvec3(), pushing: fan_pushing(speed, dir), length, speed: speed.abs() }
}

/// Поток вентилятора на теле: клетка `local` тела с позой `pose`.
fn body_airflow(host: &dyn Host, level: LevelRef, pose: &BodyPose, local: IVec3, axis: usize, dir: i32, speed: f64) -> Airflow {
    let d = (kinetics::unit(axis) * dir).as_dvec3();
    let origin = pose.to_world(local.as_dvec3() + 0.5);
    let facing = (pose.rotation * d).normalize();
    let max = max_distance(speed, fan_pushing(speed, dir));
    // Препятствия — блоки мира по лучу, через полблока.
    let mut length = max;
    let mut t = 0.5;
    while t < max {
        let c = (origin + facing * (t + 0.25)).floor().as_ivec3();
        if flow_boxes(host, level, c).is_none_or(|b| !b.is_empty()) {
            length = t;
            break;
        }
        t += 0.5;
    }
    Airflow { origin, facing, pushing: fan_pushing(speed, dir), length, speed: speed.abs() }
}

// ───────────────────────── вентилятор: обработка ─────────────────────────

/// Вид обработки потоком (`AllFanProcessingTypes`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Proc {
    Blasting,
    Smoking,
    Haunting,
    Splashing,
}

/// Вид обработки, который даёт клетка с блоком `block` (строка состояния) и жидкостью
/// `fluid` (`FanProcessingType.getAt`): лава — плавка, огонь и горящий костёр — копчение,
/// синие огонь и костёр — призрачная обработка, вода — промывка; горелки — по жару и пламени.
pub fn proc_of(block: &str, fluid: Option<&str>) -> Option<Proc> {
    match fluid {
        Some("minecraft:lava" | "minecraft:flowing_lava") => return Some(Proc::Blasting),
        Some("minecraft:water" | "minecraft:flowing_water") => return Some(Proc::Splashing),
        _ => {}
    }
    let (name, props) = block.split_once('[').unwrap_or((block, ""));
    let lit = props.contains("lit=true");
    match name {
        // Горелка всполоха: от «угасает» и жарче — плавка, «тлеет» — копчение.
        crate::burner::BURNER => match crate::burner::heat_of(block) {
            crate::burner::NONE => None,
            crate::burner::SMOULDERING => Some(Proc::Smoking),
            _ => Some(Proc::Blasting),
        },
        crate::burner::LIT if kinetics::prop(block, "flame_type") == Some("soul") => Some(Proc::Haunting),
        crate::burner::LIT => Some(Proc::Smoking),
        "minecraft:lava" => Some(Proc::Blasting),
        "minecraft:water" => Some(Proc::Splashing),
        "minecraft:fire" => Some(Proc::Smoking),
        "minecraft:soul_fire" => Some(Proc::Haunting),
        "minecraft:campfire" if lit => Some(Proc::Smoking),
        "minecraft:soul_campfire" if lit => Some(Proc::Haunting),
        _ => crate::api::airflow::processing(name).map(|p| match p {
            crate::api::airflow::Processing::Blasting => Proc::Blasting,
            crate::api::airflow::Processing::Smoking => Proc::Smoking,
            crate::api::airflow::Processing::Haunting => Proc::Haunting,
            crate::api::airflow::Processing::Splashing => Proc::Splashing,
        }),
    }
}

/// Вид обработки на расстоянии `d` от передней грани вентилятора (`AirCurrent.getTypeAt`).
/// `cells[j - 1]` — вид клетки `j` потока. Когда дует, вид тянется от своей клетки дальше от
/// вентилятора, когда тянет — к нему.
pub fn proc_at(cells: &[Option<Proc>], pushing: bool, d: f64) -> Option<Proc> {
    let mut found = None;
    if pushing {
        for (i, c) in cells.iter().enumerate() {
            if (i + 1) as f64 > d {
                break;
            }
            found = c.or(found);
        }
    } else {
        for (i, c) in cells.iter().enumerate().rev() {
            if ((i + 1) as f64) < d {
                break;
            }
            found = c.or(found);
        }
    }
    found
}

fn proc_at_cell(host: &dyn Host, level: LevelRef, c: IVec3) -> Option<Proc> {
    let block = level.block_state(host, c.to_array()).and_then(|b| host.block_state_string(b)).unwrap_or_default();
    let fluid = level.fluid_state(host, c.to_array()).map(|f| f.fluid.id(host));
    proc_of(&block, fluid.as_deref())
}

/// Виды обработки клеток потока: `cell(j)` — клетка `j`.
fn flow_cells(flow: &Airflow, cell: impl Fn(i32) -> Option<Proc>) -> Vec<Option<Proc>> {
    let limit = (flow.length.ceil() as i32).max(0);
    (1..=limit).map(cell).collect()
}

/// Время обработки предмета в тиках (`FanProcessing.applyProcessing`: `fanProcessingTime` на каждые 16).
pub fn processing_time(count: u32) -> i32 {
    cfg::FAN_PROCESSING_TIME.get() * ((count.max(1) as i32 - 1) / 16 + 1) + 1
}

/// Таймеры обработки предметов: предмет → (вид, осталось тиков, тик, когда виден).
static PROCESSING: Mutex<Option<HashMap<EntityRef, (Proc, i32, u64)>>> = Mutex::new(None);
static FAN_TICK: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Рецепт печи `kind` для предмета (`CAN_BE_AUTOMATED`); `Err` — игра не смогла ответить.
fn recipe(host: &dyn Host, level: LevelRef, kind: &str, stack: &ItemStack) -> Result<Option<mod_api::RecipeMatch>, ()> {
    let id = Identifier::parse(kind).map_err(|_| ())?;
    let one = ItemStack::new(stack.item(), 1).ok_or(())?;
    let found = level.recipe_for(host, &id, &mod_api::RecipeInput::Single(one)).map_err(|_| ())?;
    Ok(found.filter(|r| !r.recipe.to_string().ends_with("_manual_only")))
}

/// Что выйдет из `stack` при термической обработке `kind` (`None` — не обрабатывается; пустой список —
/// сгорает: еда и предметы без рецепта, не стойкие к огню, `BlastingType.process`).
pub(crate) fn process_result(host: &dyn Host, level: LevelRef, kind: Proc, stack: &ItemStack) -> Option<Vec<ItemStack>> {
    let out = match kind {
        Proc::Blasting => {
            let smelt = match recipe(host, level, "minecraft:smelting", stack).ok()? {
                None => recipe(host, level, "minecraft:blasting", stack).ok()?,
                found => found,
            };
            let Some(smelt) = smelt else {
                return (!crate::diving::fire_resistant(host, stack)).then(Vec::new);
            };
            let smoke = recipe(host, level, "minecraft:smoking", stack).ok()?;
            if smoke.is_some_and(|s| s.output.item() == smelt.output.item()) {
                return Some(Vec::new());
            }
            smelt.output
        }
        Proc::Smoking => recipe(host, level, "minecraft:smoking", stack).ok()??.output,
        // Промывка отдельно: бросок на побочный результат только в конце таймера.
        Proc::Splashing | Proc::Haunting => return None,
    };
    let mut total = out.count() * stack.count();
    let mut stacks = Vec::new();
    while total > 0 {
        let n = total.min(64);
        stacks.push(ItemStack::new(out.item(), n)?);
        total -= n;
    }
    Some(stacks)
}

/// Тик обработки предмета в потоке; true — предмет обработан.
fn process_item(host: &mut dyn ServerHost, level: LevelRef, ent: EntityRef, kind: Proc, tick: u64) -> bool {
    let Some(item) = host.item_entity(ent) else { return false };
    let Some(stack) = item.stack(&*host) else { return false };
    let (processing, cooked) = match kind {
        Proc::Splashing | Proc::Haunting => {
            let source = if kind == Proc::Splashing { crate::processing::splashing } else { crate::processing::haunting };
            let Some(rec) = source(&*host, &stack) else { return false };
            (Some(rec), None)
        }
        _ => {
            let Some(result) = process_result(&*host, level, kind, &stack) else { return false };
            (None, Some(result))
        }
    };
    let left = {
        let mut g = PROCESSING.lock().unwrap_or_else(|e| e.into_inner());
        let map = g.get_or_insert_with(HashMap::new);
        let e = map.entry(ent).or_insert((kind, processing_time(stack.count()), tick));
        if e.0 != kind {
            *e = (kind, processing_time(stack.count()), tick);
        }
        e.1 -= 1;
        e.2 = tick;
        let left = e.1;
        if left <= 0 {
            map.remove(&ent);
        }
        left
    };
    if left > 0 {
        return false;
    }
    let mut result = processing.map(|r| crate::processing::roll_fan(&*host, &r, stack.count())).or(cooked).unwrap_or_default().into_iter();
    if let Some(first) = result.next() {
        if item.set_stack(host, first) != Ok(true) { return false }
    } else {
        // The original fan consumes the complete input when every chance roll misses.
        return ent.discard(host);
    }
    let (Some(pos), v) = (ent.position(&*host), ent.velocity(&*host).unwrap_or([0.0; 3])) else { return true };
    for rest in result {
        let _ = level.spawn_item_with_motion(host, pos[0], pos[1], pos[2], rest, v, 10);
    }
    true
}

/// Сколько тиков лошадь простояла в потоке душ (`CreateHaunting`).
pub(crate) static HAUNTED: mod_api::AttachmentType<i64> = mod_api::AttachmentType {
    namespace: "physblock",
    name: "haunting",
    default: || 0,
    codec: Some(mod_api::AttachmentCodec {
        encode: |v| {
            let mut c = mod_api::Compound::new();
            c.insert("V".into(), mod_api::Tag::Long(*v));
            Ok(c)
        },
        decode: |c: &mod_api::Compound| match c.get(&"V".into()) {
            Some(mod_api::Tag::Long(v)) => Ok(*v),
            _ => Ok(0),
        },
    }),
    copy_on_death: false,
    sync: false,
};

static HAUNT_PARTICLES: std::sync::OnceLock<[mod_api::ParticleKey; 2]> = std::sync::OnceLock::new();

/// `HauntingType.affectEntity`: за 100 тиков лошадь становится лошадью-скелетом.
fn haunt_horse(host: &mut dyn ServerHost, level: LevelRef, ent: EntityRef) {
    let Some(at) = ent.position(&*host).map(v3) else { return };
    let puff = |host: &mut dyn ServerHost, i: usize, p: DVec3, v: DVec3| {
        if let Some(k) = HAUNT_PARTICLES.get() {
            let _ = level.send_particles(host, &mod_api::ParticleOptions::simple(k[i]), None, arr(p), arr(v), 1.0, 0);
        }
    };
    let r = |s: f64| (jitter() as f64 * 2.0 - 1.0) * s;
    let off = DVec3::new(r(1.0), r(0.2), r(1.0)).normalize_or_zero();
    puff(host, 0, at + DVec3::Y * 0.5 + off, DVec3::Y * 0.1);
    if jitter() < 1.0 / 3.0 {
        puff(host, 1, at + DVec3::Y * 0.5, DVec3::new(r(0.25), 0.1, r(0.25)));
    }
    let holder = mod_api::Holder::Entity(ent.id());
    let progress = HAUNTED.get_existing(host, holder).ok().flatten().unwrap_or(0);
    if progress < 100 {
        if progress % 10 == 0 {
            play_as(host, level, "minecraft:particle.soul_escape", at, mod_api::SoundSource::Neutral, 1.0, 1.5 * progress as f32 / 100.0);
        }
        let _ = HAUNTED.set(host, holder, progress + 1);
        return;
    }
    let (Some(dim), Some(mut nbt)) = (level.dimension().id(&*host), ent.nbt(host)) else { return };
    // Броня падает на землю; у скелета её не остаётся (в Create она раздваивалась).
    let armor = mod_api::LivingRef::new(ent).equipment(&*host, mod_api::EquipmentSlot::Body);
    for k in ["UUID", "id", "Pos", "body_armor_item"] {
        nbt.remove(&k.into());
    }
    if let Some(mod_api::Tag::Compound(eq)) = nbt.get_mut(&"equipment".into()) {
        eq.remove(&"body".into());
    }
    if host.summon(&dim, "minecraft:skeleton_horse", arr(at), nbt).is_none() {
        return;
    }
    play_as(host, level, "minecraft:entity.generic.extinguish_fire", at, mod_api::SoundSource::Neutral, 1.25, 0.65);
    if let Some(a) = armor {
        let _ = ent.spawn_at_location(host, a, 0.0);
    }
    let _ = ent.discard(host);
}

fn play_as(host: &mut dyn ServerHost, level: LevelRef, sound: &str, at: DVec3, source: mod_api::SoundSource, volume: f32, pitch: f32) {
    crate::sounds::play(host, level, sound, arr(at), source, volume, pitch);
}

/// Действие потока на существо (`FanProcessingType.affectEntity`).
fn affect_entity(host: &mut dyn ServerHost, level: LevelRef, ent: EntityRef, kind: Proc) {
    let fire_immune = ent.fire_immune(&*host).unwrap_or(false);
    match kind {
        Proc::Blasting if !fire_immune => {
            let _ = ent.set_remaining_fire_ticks(host, 200);
            // FanProcessingType blasting: `CreateDamageSources.fanLava`.
            let _ = crate::fx::hurt_typed(host, ent, "create:fan_lava", "minecraft:lava", 4.0, None, None);
        }
        Proc::Smoking if !fire_immune => {
            let _ = ent.set_remaining_fire_ticks(host, 40);
            // FanProcessingType smoking: `CreateDamageSources.fanFire`.
            let _ = crate::fx::hurt_typed(host, ent, "create:fan_fire", "minecraft:in_fire", 2.0, None, None);
        }
        Proc::Splashing => {
            let kind = ent.kind(&*host).map(|k| k.id(&*host)).unwrap_or_default();
            if matches!(kind.as_str(), "minecraft:enderman" | "minecraft:snow_golem" | "minecraft:blaze") {
                let _ = ent.hurt(host, "minecraft:drown", 2.0, None, None);
            }
            if ent.fire_ticks(&*host).unwrap_or(0) > 0 {
                let _ = ent.clear_fire(host);
                if let Some(p) = ent.position(&*host) {
                    play(host, level, "minecraft:entity.generic.extinguish_fire", v3(p), 0.7, 1.6 + (jitter() - jitter()) * 0.4);
                }
            }
        }
        Proc::Haunting => {
            let living = mod_api::LivingRef::new(ent);
            for (id, time, amp) in [("minecraft:blindness", 30, 0), ("minecraft:slowness", 20, 1)] {
                if let Some(key) = host.effect_key(id) {
                    let _ = living.add_effect(host, &mod_api::ActiveEffect::new(key, time, amp, false, false, true));
                }
            }
            if ent.kind(&*host).map(|k| k.id(&*host)).as_deref() == Some("minecraft:horse") {
                haunt_horse(host, level, ent);
            }
        }
        _ => {}
    }
}

/// Игрок, которого поток не трогает (творческий режим или наблюдатель).
fn untouchable_player(host: &mut dyn ServerHost, ent: EntityRef) -> bool {
    let Some(uuid) = ent.uuid(host) else { return true };
    let Some(p) = host.player(uuid) else { return true };
    p.is_creative(&*host).unwrap_or(false) || p.is_spectator(&*host).unwrap_or(false)
}

// ───────────────────────── сервер: тик ─────────────────────────

/// Тик механизмов уровня после расчёта сетей: целостность ремней, перевозка, вентиляторы.
pub(crate) fn server_tick(
    host: &mut dyn ServerHost,
    st: &mut State,
    dim: &str,
    level: LevelRef,
    nodes: &HashMap<IVec3, kinetics::Node>,
    speeds: &HashMap<IVec3, f64>,
    on_body: &HashMap<IVec3, (u64, IVec3)>,
) {
    SPEEDS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).insert(dim.to_owned(), speeds.clone());
    check_belts(host, dim, level, nodes);

    // Существа и предметы мира на ремнях (игроков везёт их клиент).
    let mut done: HashSet<EntityRef> = HashSet::new();
    let mut crowd = crate::plotent::Crowd::default();
    for (p, n) in nodes {
        let Kind::Belt(b) = n.kind else { continue };
        let speed = speeds.get(p).copied().unwrap_or(0.0) as f32;
        if !b.can_transport() || speed.abs() < 1.0 {
            continue;
        }
        let lo = p.as_dvec3();
        let grid = crate::plotent::Grid::at(&*host, level, *p);
        for ent in crowd.entities(&grid, &*host, level, lo, lo + DVec3::new(1.0, 1.5, 1.0)) {
            // Предметы лежат в инвентаре ремня (beltinv), игроков везёт их клиент.
            if done.contains(&ent) || is_player(&*host, ent) || host.item_entity(ent).is_some() {
                continue;
            }
            let (Some(at), Some(pos)) = (ent.position(&*host).map(v3), grid.position(&*host, ent)) else { continue };
            // Существо — на сегменте, в чьей клетке его ноги (или под ними).
            let cell = pos.floor().as_ivec3();
            if cell != *p && cell - IVec3::Y != *p {
                continue;
            }
            let Some(c) = belt_carry(&b, *p, speed, pos) else { continue };
            done.insert(ent);
            let m = grid.world_dir(c.movement + c.centering);
            {
                // Как `entity.move`: сдвиг с остановкой о блоки.
                let Some(bb) = ent.bounding_box(&*host) else { continue };
                let bb = [bb[0][0], bb[0][1], bb[0][2], bb[1][0], bb[1][1], bb[1][2]];
                let lo = DVec3::new(bb[0], bb[1], bb[2]) + m.min(DVec3::ZERO) - 0.1;
                let hi = DVec3::new(bb[3], bb[4], bb[5]) + m.max(DVec3::ZERO) + 0.1;
                let boxes = level.collision_boxes(&*host, [lo.x, lo.y, lo.z, hi.x, hi.y, hi.z]).unwrap_or_default();
                let mm = clip_move(&boxes, bb, m);
                if mm.length_squared() > 1e-12 {
                    let _ = ent.teleport_to(host, arr(at + mm), None);
                }
                let _ = ent.set_fall_distance(host, 0.0);
            }
        }
    }

    // Вентиляторы: поток толкает существа и предметы (игроков — их клиент) и обрабатывает их.
    let tick = FAN_TICK.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
    if tick % 200 == 0 {
        if let Some(map) = PROCESSING.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
            map.retain(|_, e| tick - e.2 < 400);
        }
    }
    let world = st.world(dim);
    let mut holders = HashMap::new();
    for (p, n) in nodes {
        if n.kind != Kind::Fan {
            continue;
        }
        let Some(&speed) = speeds.get(p) else { continue };
        if speed == 0.0 {
            continue;
        }
        let (flow, cells) = match on_body.get(p) {
            Some(&(id, local)) => {
                let Some(pose) = world.scene.pose(id) else { continue };
                let flow = body_airflow(&*host, level, &pose, local, n.axis, n.dir, speed);
                let cells = flow_cells(&flow, |j| {
                    proc_at_cell(&*host, level, (flow.origin + flow.facing * j as f64).floor().as_ivec3())
                });
                (flow, cells)
            }
            None if plot::in_area(p.x, p.z) => continue,
            None => {
                let flow = world_airflow(&*host, level, *p, n.axis, n.dir, speed);
                let d = kinetics::unit(n.axis) * n.dir;
                let cells = flow_cells(&flow, |j| proc_at_cell(&*host, level, *p + d * j));
                (flow, cells)
            }
        };
        if flow.length > 0.0 && !on_body.contains_key(p) {
            advancements::machine_event(host, level, p.to_array(), advancements::Builtin::EncasedFan);
        }
        // Сопло перед вентилятором раздаёт поток во все стороны.
        if let Some(nz) = nozzle_flow(&*host, level, *p, n, &flow) {
            let cell = *p + kinetics::unit(n.axis) * n.dir;
            nozzle_push(host, level, &nz, (!on_body.contains_key(p)).then_some(cell));
        }
        if flow.length < 0.25 {
            continue;
        }
        if !on_body.contains_key(p) {
            crate::materials::washing::collect(&*host, level, *p, kinetics::unit(n.axis) * n.dir,
                flow.length, flow.pushing, &cells, &mut holders);
        }
        let end = flow.origin + flow.facing * (flow.length + 0.5);
        let lo = flow.origin.min(end) - 1.5;
        let hi = flow.origin.max(end) + 1.5;
        let Some(found) = level.entities_in(&*host, arr(lo), arr(hi)) else { continue };
        for ent in found {
            let (Some(bb), Some(v)) = (ent.bounding_box(&*host), ent.velocity(&*host)) else { continue };
            let (a, b) = (v3(bb[0]), v3(bb[1]));
            let c = (a + b) * 0.5;
            let half = (b.x - a.x) * 0.5;
            let Some(dist) = flow.reach(c, half, b.y - a.y) else { continue };
            // Обработка: вид по расстоянию ног от передней грани вентилятора.
            let feet = ent.position(&*host).map(v3).unwrap_or(c);
            let along = (feet - (flow.origin + flow.facing * 0.5)).dot(flow.facing);
            let kind = proc_at(&cells, flow.pushing, along);
            let player = is_player(&*host, ent);
            if let Some(kind) = kind {
                if host.item_entity(ent).is_some() {
                    if process_item(host, level, ent, kind, tick) {
                        if !on_body.contains_key(p) {
                            fan_processed(host, level, *p);
                        }
                        continue;
                    }
                } else if !player || !untouchable_player(host, ent) {
                    affect_entity(host, level, ent, kind);
                }
            }
            if player {
                continue;
            }
            let sneak = ent.is_shift_key_down(&*host).unwrap_or(false);
            let nv = flow.push(v3(v), dist, sneak);
            let _ = ent.set_velocity(host, arr(nv));
            let _ = ent.set_fall_distance(host, 0.0);
        }
    }
    crate::materials::washing::publish(dim, holders);
}

pub(crate) fn fan_processed(host: &dyn ServerHost, level: LevelRef, fan: IVec3) {
    if kinetics::block_of(&transport::state_at(host, level, fan)) == ENCASED_FAN {
        advancements::machine_event(host, level, fan.to_array(), advancements::Builtin::FanProcessing);
    }
}

/// Сопло в клетке перед вентилятором `p` (в сетке уровня или участка тела).
fn nozzle_flow(host: &dyn Host, level: LevelRef, p: IVec3, n: &kinetics::Node, flow: &Airflow) -> Option<crate::logistics::NozzleFlow> {
    let d = kinetics::unit(n.axis) * n.dir;
    let s = level.block_state(host, (p + d).to_array()).and_then(|b| host.block_state_string(b))?;
    let f = kinetics::prop(&s, "facing").and_then(kinetics::facing_axis).map(|(a, sg)| kinetics::unit(a) * sg);
    (kinetics::block_of(&s) == crate::logistics::NOZZLE && f == Some(d)).then(|| crate::logistics::NozzleFlow {
        center: flow.origin + flow.facing,
        range: max_distance(flow.speed, flow.pushing),
        pushing: flow.pushing,
    })
}

/// Сопло толкает (или тянет) существ и предметы вокруг себя (игроков — их клиент).
/// `cell` — клетка сопла в мире (для проверки видимости; у сопла на теле её нет).
fn nozzle_push(host: &mut dyn ServerHost, level: LevelRef, nz: &crate::logistics::NozzleFlow, cell: Option<IVec3>) {
    let r = DVec3::splat(nz.range / 2.0);
    let Some(found) = level.entities_in(&*host, arr(nz.center - r), arr(nz.center + r)) else { return };
    for ent in found {
        if is_player(&*host, ent) {
            continue;
        }
        let (Some(pos), Some(v)) = (ent.position(&*host).map(v3), ent.velocity(&*host)) else { continue };
        if !nz.catches(pos) || cell.is_some_and(|c| !crate::logistics::can_see(&*host, level, pos, c)) {
            continue;
        }
        let item = host.item_entity(ent).is_some();
        let sneak = ent.is_shift_key_down(&*host).unwrap_or(false);
        if let Some(nv) = nz.push(pos, v3(v), item, sneak) {
            let _ = ent.set_velocity(host, arr(nv));
            let _ = ent.set_fall_distance(host, 0.0);
        }
    }
}

pub(crate) fn is_player(host: &dyn Host, e: EntityRef) -> bool {
    e.kind(host).is_some_and(|k| k.id(host) == "minecraft:player")
}

/// Ремни, у которых пропал сосед по цепочке, рассыпаются целиком (`BeltBlock.onRemove`):
/// сегменты со шкивом становятся валами, прочие — воздухом.
fn check_belts(host: &mut dyn ServerHost, dim: &str, level: LevelRef, nodes: &HashMap<IVec3, kinetics::Node>) {
    fn belt_at(host: &dyn ServerHost, level: LevelRef, p: IVec3) -> Option<Option<Belt>> {
        let s = level.block_state(host, p.to_array())?;
        Some(host.block_state_string(s).and_then(|s| kinetics::parse_belt(&s)))
    }
    let mut broken: Vec<IVec3> = Vec::new();
    for (p, n) in nodes {
        let Kind::Belt(b) = n.kind else { continue };
        for fwd in [true, false] {
            let Some(q) = b.next(*p, fwd) else { continue };
            match belt_at(&*host, level, q) {
                None => {}
                Some(Some(o)) if o.next(q, !fwd) == Some(*p) => {}
                Some(_) => broken.push(*p),
            }
        }
    }
    if broken.is_empty() {
        return;
    }
    let mut seen: HashSet<IVec3> = HashSet::new();
    let mut queue = broken;
    while let Some(p) = queue.pop() {
        if !seen.insert(p) || seen.len() > 4096 {
            continue;
        }
        let Some(Some(b)) = belt_at(&*host, level, p) else { continue };
        for fwd in [true, false] {
            if let Some(q) = b.next(p, fwd) {
                queue.push(q);
            }
        }
        let new = if b.has_pulley() { format!("create:shaft[axis={}]", AXES[b.rotation_axis()]) } else { "minecraft:air".to_owned() };
        let c = plot::seen_center(p);
        plotsrv::run_logged(
            host,
            &format!(
                "execute in {dim} run particle minecraft:block{{block_state:\"create:belt\"}} {:.3} {:.3} {:.3} 0.25 0.25 0.25 0 24",
                c.x, c.y, c.z
            ),
        );
        create::set_state_pub(host, dim, p.to_array(), &new);
    }
    let _ = level;
}

// ───────────────────────── клиент ─────────────────────────

#[derive(Default)]
struct ClientMech {
    belts: Vec<(IVec3, Belt, f32)>,
    fans: Vec<Airflow>,
    /// Сопла: все рядом (для предметов) и видимые игроку.
    nozzles: Vec<(crate::logistics::NozzleFlow, bool)>,
    /// Что сделать с игроком в начале его следующего тика: ремень и вентиляторы.
    player_carry: Option<(DVec3, DVec3)>,
}

static CLIENT: Mutex<Option<ClientMech>> = Mutex::new(None);

fn with_client<R>(f: impl FnOnce(&mut ClientMech) -> R) -> R {
    let mut g = CLIENT.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(ClientMech::default))
}

pub fn client_clear() {
    *CLIENT.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// Тик клиента: крутящиеся ремни и вентиляторы рядом с игроком (для его движения и
/// выброшенных предметов, которые клиент ведёт сам).
pub(crate) fn client_tick(host: &mut dyn ClientHost) {
    let Some(player) = host.local_player() else { return };
    let entity = player.entity();
    let (Some(level), Some(feet)) = (entity.level(&*host), entity.position(&*host).map(v3)) else { return };
    let h = &*host;
    let mut belts = Vec::new();
    let mut fans = Vec::new();
    let mut nozzles = Vec::new();
    let mut clocks = Vec::new();
    let mut props = Vec::new();
    for (p, speed) in kinetics::client_world_spinning() {
        if p.as_dvec3().distance(feet) > 48.0 {
            continue;
        }
        let Some(s) = level.block_state(h, p.to_array()).and_then(|b| h.block_state_string(b)) else { continue };
        let Some(n) = kinetics::parse(&s) else { continue };
        match n.kind {
            Kind::Belt(b) => belts.push((p, b, speed)),
            Kind::Propeller { .. } => props.push((0, p, s, speed)),
            Kind::Fan => {
                let flow = world_airflow(h, level, p, n.axis, n.dir, speed as f64);
                if let Some(nz) = nozzle_flow(h, level, p, &n, &flow) {
                    let cell = p + kinetics::unit(n.axis) * n.dir;
                    let eye = feet + DVec3::new(0.0, 0.9, 0.0);
                    nozzles.push((nz, crate::logistics::can_see(h, level, eye, cell)));
                }
                fans.push(flow);
            }
            Kind::Cuckoo if kinetics::block_of(&s)=="create:cuckoo_clock" && p.as_dvec3().distance(feet) < 24.0 => clocks.push((p, p.as_dvec3() + 0.5, speed)),
            _ => {}
        }
    }
    // Вентиляторы и ремни тел.
    let mut body_carry = None;
    for (body, cell, state, speed) in kinetics::client_body_spinning() {
        let Some(n) = kinetics::parse(&state) else { continue };
        if let Kind::Belt(b) = n.kind
            && body_carry.is_none()
            && let Some(pose) = crate::client::body_pose(body)
        {
            let at = pose.to_local(feet);
            let under = at.floor().as_ivec3();
            if (under == cell || under - IVec3::Y == cell)
                && let Some(c) = belt_carry(&b, cell, speed, at)
            {
                body_carry = Some(Carry { movement: pose.rotation * c.movement, centering: pose.rotation * c.centering, ..c });
            }
        }
        if let Kind::Propeller { .. } = n.kind {
            props.push((body, cell, state, speed));
            continue;
        }
        if n.kind == Kind::Cuckoo
            && let Some(pose) = crate::client::body_pose(body)
        {
            let at = pose.to_world(cell.as_dvec3() + 0.5);
            if at.distance(feet) < 24.0 {
                // Ключ часов тела — клетка, сдвинутая на номер тела (не совпасть с миром).
                clocks.push((cell + IVec3::new(0, (body as i32).wrapping_mul(4096), 0), at, speed));
            }
        }
        if n.kind != Kind::Fan {
            continue;
        }
        let Some(pose) = crate::client::body_pose(body) else { continue };
        let flow = body_airflow(h, level, &pose, cell, n.axis, n.dir, speed as f64);
        // Сопло на теле — клеткой дальше по ходу.
        let d = kinetics::unit(n.axis) * n.dir;
        if let Some((b, c, s)) = kinetics::body_block_at(flow.origin + flow.facing)
            && b == body
            && c == cell + d
            && kinetics::block_of(&s) == crate::logistics::NOZZLE
            && kinetics::prop(&s, "facing").and_then(kinetics::facing_axis).map(|(a, sg)| kinetics::unit(a) * sg) == Some(d)
        {
            nozzles.push((crate::logistics::NozzleFlow { center: flow.origin + flow.facing, range: max_distance(flow.speed, flow.pushing), pushing: flow.pushing }, true));
        }
        fans.push(flow);
    }
    fans.retain(|f| f.length >= 0.25);

    // Игрок: ремень под ногами.
    let flying = player.abilities(h).is_some_and(|a| a.flying);
    let sneaking = entity.is_shift_key_down(h).unwrap_or(false);
    let mut carry = None;
    if !flying && !sneaking {
        let under = feet.floor().as_ivec3();
        let on_world = belts.iter().filter(|(p, ..)| under == *p || under - IVec3::Y == *p).find_map(|(p, b, speed)| belt_carry(b, *p, *speed, feet));
        {
            if let Some(c) = on_world.or(body_carry) {
                // Сдвиг с остановкой о блоки мира.
                if let Some(bb) = entity.bounding_box(h) {
                    let bb = [bb[0][0], bb[0][1], bb[0][2], bb[1][0], bb[1][1], bb[1][2]];
                    let m = c.movement + c.centering;
                    let lo = DVec3::new(bb[0], bb[1], bb[2]) + m.min(DVec3::ZERO) - 0.1;
                    let hi = DVec3::new(bb[3], bb[4], bb[5]) + m.max(DVec3::ZERO) + 0.1;
                    let boxes = level.collision_boxes(h, [lo.x, lo.y, lo.z, hi.x, hi.y, hi.z]).unwrap_or_default();
                    let mv = clip_move(&boxes, bb, c.movement);
                    let mc = clip_move(&boxes, bb, c.movement + c.centering) - mv;
                    carry = Some((mv, mc));
                }
            }
        }
    }
    crate::propellers::client_tick(host, props);
    let h = &*host;
    crate::fx::cuckoo_sounds(h, kinetics::day_time(), &clocks);
    for (nz, _) in &nozzles {
        crate::fx::nozzle_particles(host, nz);
    }
    for f in &fans {
        crate::chute::fan_air(host, f.origin, f.facing, f.pushing, f.length);
    }
    with_client(|m| {
        m.belts = belts;
        m.fans = fans;
        m.nozzles = nozzles;
        m.player_carry = carry;
    });
}

/// Начало тика игрока (миксин `carry`): ремень сдвигает игрока, вентиляторы меняют его
/// скорость. `input` — игрок сам идёт (тогда ремень не тянет его к середине).
/// Ответ — новая позиция и скорость, если что-то поменялось, и стоит ли он на ремне.
pub fn player_pre(pos: [f64; 3], vel: [f64; 3], half_width: f64, height: f64, sneaking: bool, flying: bool, input: bool) -> Option<([f64; 3], [f64; 3], bool)> {
    with_client(|m| {
        let mut p = DVec3::from_array(pos);
        let mut v = DVec3::from_array(vel);
        let mut changed = false;
        let mut on_belt = false;
        if let Some((mv, mc)) = m.player_carry.take() {
            p += mv + if input { DVec3::ZERO } else { mc };
            changed = true;
            on_belt = true;
        }
        if !flying {
            let c = p + DVec3::new(0.0, height * 0.5, 0.0);
            for f in &m.fans {
                if let Some(dist) = f.reach(c, half_width, height) {
                    v = f.push(v, dist, sneaking);
                    changed = true;
                }
            }
            if let Some(nv) = crate::api::airflow::player_push(c, v, sneaking) {
                v = nv;
                changed = true;
            }
            for (nz, seen) in &m.nozzles {
                if *seen && nz.catches(p)
                    && let Some(nv) = nz.push(p, v, false, sneaking)
                {
                    v = nv;
                    changed = true;
                }
            }
        }
        changed.then_some((p.to_array(), v.to_array(), on_belt))
    })
}

/// Скорость выброшенного предмета на клиенте с ремнями и вентиляторами (None — как есть).
pub fn item_velocity(p: [f64; 3], v: [f64; 3]) -> Option<[f64; 3]> {
    let p = DVec3::from_array(p);
    with_client(|m| {
        let mut v = DVec3::from_array(v);
        let mut changed = false;
        let c = p + DVec3::new(0.0, 0.125, 0.0);
        for f in &m.fans {
            if let Some(dist) = f.reach(c, 0.125, 0.25) {
                v = f.push(v, dist, false);
                changed = true;
            }
        }
        for (nz, _) in &m.nozzles {
            if nz.catches(p)
                && let Some(nv) = nz.push(p, v, true, false)
            {
                v = nv;
                changed = true;
            }
        }
        changed.then_some(v.to_array())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrench_rotates_like_create() {
        // Вал по X, ключ по верхней грани (ось Y) → вал по Z.
        assert_eq!(wrench_rotated("create:shaft[axis=x]", 1), "create:shaft[axis=z]");
        // По грани вдоль своей оси — не меняется.
        assert_eq!(wrench_rotated("create:shaft[axis=x]", 0), "create:shaft[axis=x]");
        // Вентилятор на север, ключ по верху: по часовой (сверху) — на восток.
        assert_eq!(wrench_rotated("create:encased_fan[facing=north]", 1), "create:encased_fan[facing=east]");
        assert_eq!(wrench_rotated("create:encased_fan[facing=up]", 1), "create:encased_fan[facing=up]");
        // Ремень ключом не крутится.
        let belt = "create:belt[casing=false,facing=north,part=start,slope=horizontal,waterlogged=false]";
        assert_eq!(wrench_rotated(belt, 1), belt);
        let g = "create:speedometer[axis_along_first=false,facing=up]";
        assert_eq!(wrench_rotated(g, 1), "create:speedometer[axis_along_first=true,facing=up]");
        // From above the shaft across turns too; an upright saw also flips every other time.
        assert_eq!(wrench_rotated("create:deployer[axis_along_first=false,facing=north]", 1), "create:deployer[axis_along_first=true,facing=east]");
        assert_eq!(wrench_rotated("create:deployer[axis_along_first=false,facing=north]", 0), "create:deployer[axis_along_first=false,facing=down]");
        assert_eq!(wrench_rotated("create:mechanical_saw[axis_along_first=false,facing=up,flipped=false]", 1), "create:mechanical_saw[axis_along_first=true,facing=up,flipped=true]");
        assert_eq!(wrench_rotated("create:mechanical_saw[axis_along_first=true,facing=up,flipped=true]", 1), "create:mechanical_saw[axis_along_first=false,facing=up,flipped=true]");
        assert_eq!(wrench_rotated("create:mechanical_press[facing=north]", 0), "create:mechanical_press[facing=north]");
        assert_eq!(wrench_rotated("create:mechanical_press[facing=north]", 1), "create:mechanical_press[facing=east]");
        assert_eq!(wrench_rotated("create:hand_crank[facing=up]", 0), "create:hand_crank[facing=north]");
    }

    #[test]
    fn extension_award_only_for_its_exact_facing_counterpart() {
        let facing = IVec3::X;
        assert!(extended_funnel_opposite("create:brass_belt_funnel[shape=extended,facing=west]", facing));
        assert!(extended_funnel_opposite("create:andesite_belt_funnel[shape=extended,facing=west]", facing));
        assert!(!extended_funnel_opposite("create:brass_belt_funnel[shape=extended,facing=east]", facing));
        assert!(!extended_funnel_opposite("create:brass_belt_funnel[shape=retracted,facing=west]", facing));
        assert!(!extended_funnel_opposite("create:brass_funnel[shape=extended,facing=west]", facing));
    }

    #[test]
    fn belt_connect_rules() {
        let shafts: HashMap<IVec3, &str> = [
            (IVec3::new(0, 0, 0), "create:shaft[axis=x]"),
            (IVec3::new(0, 0, 5), "create:shaft[axis=x]"),
            (IVec3::new(0, 3, 3), "create:shaft[axis=x]"),
            (IVec3::new(0, 2, 5), "create:shaft[axis=x]"),
            (IVec3::new(0, 0, 2), "create:shaft[axis=x]"),
        ]
        .into_iter()
        .collect();
        let at = |p: IVec3| Some(shafts.get(&p).map_or("minecraft:air".to_owned(), |s| s.to_string()));
        let zero = |_| 0.0;
        // Прямой ремень с валом посередине.
        assert!(can_connect(&at, IVec3::ZERO, IVec3::new(0, 0, 5), zero));
        // Диагональ 45°.
        assert!(can_connect(&at, IVec3::ZERO, IVec3::new(0, 3, 3), zero));
        // Не 45° и не прямо.
        assert!(!can_connect(&at, IVec3::ZERO, IVec3::new(0, 2, 5), zero));
        // Противоположные скорости — нельзя.
        assert!(!can_connect(&at, IVec3::ZERO, IVec3::new(0, 0, 5), |p: IVec3| if p.z == 0 { 16.0 } else { -16.0 }));

        let seg = belt_between(IVec3::ZERO, IVec3::new(0, 0, 5), 0, |p| at(p).and_then(|s| shaft_axis(&s)));
        assert_eq!(seg.len(), 6);
        assert_eq!(seg[0].1.part, Part::Start);
        assert_eq!(seg[2].1.part, Part::Pulley);
        assert_eq!(seg[5].1.part, Part::End);
        assert_eq!(seg[0].1.facing, 2);
        assert_eq!(seg[0].1.rotation_axis(), 0);
        // Цепочка сходится: каждый следующий — `next` предыдущего.
        for w in seg.windows(2) {
            assert_eq!(w[0].1.next(w[0].0, true), Some(w[1].0));
            assert_eq!(w[1].1.next(w[1].0, false), Some(w[0].0));
        }
        let up = belt_between(IVec3::ZERO, IVec3::new(0, 3, 3), 0, |_| None);
        assert_eq!(up.len(), 4);
        assert!(up.iter().all(|s| s.1.slope == Slope::Upward));
        for w in up.windows(2) {
            assert_eq!(w[0].1.next(w[0].0, true), Some(w[1].0));
        }
        let vert = belt_between(IVec3::ZERO, IVec3::new(0, 4, 0), 0, |_| None);
        assert!(vert.iter().all(|s| s.1.slope == Slope::Vertical));
        for w in vert.windows(2) {
            assert_eq!(w[0].1.next(w[0].0, true), Some(w[1].0));
        }
    }

    #[test]
    fn belt_carries_along_and_up() {
        let b = Belt { facing: 2, slope: Slope::Horizontal, part: Part::Middle, casing: false };
        let c = belt_carry(&b, IVec3::ZERO, 48.0, DVec3::new(0.5, 0.8125, 0.5)).unwrap();
        assert!((c.movement.z - 0.1).abs() < 1e-9 && c.movement.x == 0.0 && c.movement.y == 0.0);
        // Под ремнём — не везёт.
        assert!(belt_carry(&b, IVec3::ZERO, 48.0, DVec3::new(0.5, -0.5, 0.5)).is_none());
        // Поднимающийся на юг ремень везёт на юг — вверх.
        let up = Belt { facing: 2, slope: Slope::Upward, part: Part::Middle, casing: false };
        let c = belt_carry(&up, IVec3::ZERO, 48.0, DVec3::new(0.5, 0.9, 0.5)).unwrap();
        assert!(c.movement.z > 0.0 && c.movement.y > 0.0);
        let c = belt_carry(&up, IVec3::ZERO, -48.0, DVec3::new(0.5, 0.9, 0.5)).unwrap();
        assert!(c.movement.z < 0.0 && c.movement.y < 0.0);
    }

    #[test]
    fn airflow_reach_and_limit() {
        let f = Airflow { origin: DVec3::splat(0.5), facing: DVec3::X, pushing: true, length: 10.0, speed: 64.0 };
        assert!(f.reach(DVec3::new(5.0, 0.5, 0.5), 0.3, 1.8).is_some());
        assert!(f.reach(DVec3::new(-2.0, 0.5, 0.5), 0.3, 1.8).is_none());
        assert!(f.reach(DVec3::new(5.0, 0.5, 3.0), 0.3, 1.8).is_none());
        let v = f.push(DVec3::ZERO, 2.0, false);
        assert!(v.x > 0.0);
        // Стена в 4 клетках.
        let wall = |c: IVec3| Some(if c.x == 4 { vec![[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]] } else { vec![] });
        assert_eq!(flow_limit(IVec3::ZERO, IVec3::X, 20.0, wall), 3.0);
        // Плита снизу не мешает (дыра в сечении).
        let slab = |c: IVec3| Some(if c.x == 2 { vec![[0.0, 0.0, 0.0, 1.0, 0.5, 1.0]] } else { vec![] });
        assert_eq!(flow_limit(IVec3::ZERO, IVec3::X, 5.0, slab), 5.0);
        assert!((max_distance(256.0, true) - 20.0).abs() < 1e-9 && (max_distance(0.0, false) - 3.0).abs() < 1e-9);
    }

    #[test]
    fn fan_processing_segments() {
        assert_eq!(proc_of("minecraft:air", Some("minecraft:lava")), Some(Proc::Blasting));
        assert_eq!(proc_of("minecraft:campfire[facing=north,lit=true,signal_fire=false,waterlogged=false]", None), Some(Proc::Smoking));
        assert_eq!(proc_of("minecraft:soul_campfire[facing=north,lit=false,signal_fire=false,waterlogged=false]", None), None);
        assert_eq!(proc_of("apitest:catalyst", None), None);
        crate::api::airflow::catalyst("apitest:catalyst", crate::api::airflow::Processing::Splashing);
        assert_eq!(proc_of("apitest:catalyst", None), Some(Proc::Splashing));
        for (state, kind) in [
            ("create:blaze_burner[blaze=none,facing=north]", None),
            ("create:blaze_burner[blaze=smouldering,facing=north]", Some(Proc::Smoking)),
            ("create:blaze_burner[blaze=fading,facing=north]", Some(Proc::Blasting)),
            ("create:blaze_burner[blaze=kindled,facing=north]", Some(Proc::Blasting)),
            ("create:blaze_burner[blaze=seething,facing=north]", Some(Proc::Blasting)),
            ("create:lit_blaze_burner[flame_type=regular,waterlogged=false]", Some(Proc::Smoking)),
            ("create:lit_blaze_burner[flame_type=soul,waterlogged=false]", Some(Proc::Haunting)),
        ] {
            assert_eq!(proc_of(state, None), kind, "{state}");
        }
        let cells = [None, Some(Proc::Blasting), None, Some(Proc::Splashing), None];
        // Дует: лава во 2-й клетке действует дальше неё, вода в 4-й — сменяет.
        assert_eq!(proc_at(&cells, true, 0.5), None);
        assert_eq!(proc_at(&cells, true, 2.5), Some(Proc::Blasting));
        assert_eq!(proc_at(&cells, true, 4.2), Some(Proc::Splashing));
        // Тянет: вид идёт к вентилятору.
        assert_eq!(proc_at(&cells, false, 0.5), Some(Proc::Blasting));
        assert_eq!(proc_at(&cells, false, 3.0), Some(Proc::Splashing));
        assert_eq!(proc_at(&cells, false, 4.5), None);
        assert_eq!(processing_time(1), 151);
        assert_eq!(processing_time(17), 301);
    }

    #[test]
    fn gearbox_factors_match_create() {
        let g = kinetics::parse("create:gearbox[axis=y]").unwrap();
        let shaft_x = kinetics::parse("create:shaft[axis=x]").unwrap();
        let shaft_z = kinetics::parse("create:shaft[axis=z]").unwrap();
        // Источник — вал с +X: со стороны -X вал крутится обратно, с +Z — обратно, с -Z — так же.
        let r_px = kinetics::link(IVec3::ZERO, &g, IVec3::X, &shaft_x).unwrap();
        let r_nx = kinetics::link(IVec3::ZERO, &g, IVec3::NEG_X, &shaft_x).unwrap();
        let r_pz = kinetics::link(IVec3::ZERO, &g, IVec3::Z, &shaft_z).unwrap();
        let r_nz = kinetics::link(IVec3::ZERO, &g, IVec3::NEG_Z, &shaft_z).unwrap();
        assert_eq!(r_nx / r_px, -1.0);
        assert_eq!(r_pz / r_px, -1.0);
        assert_eq!(r_nz / r_px, 1.0);
        // Сверху у коробки с осью Y вала нет.
        let shaft_y = kinetics::parse("create:shaft[axis=y]").unwrap();
        assert!(kinetics::link(IVec3::ZERO, &g, IVec3::Y, &shaft_y).is_none());
        // Ремень: сегменты одной цепочки крутятся вместе, шкив — с валом.
        let a = kinetics::parse("create:belt[casing=false,facing=south,part=start,slope=horizontal,waterlogged=false]").unwrap();
        let b = kinetics::parse("create:belt[casing=false,facing=south,part=middle,slope=horizontal,waterlogged=false]").unwrap();
        assert_eq!(kinetics::link(IVec3::ZERO, &a, IVec3::Z, &b), Some(1.0));
        assert!(kinetics::link(IVec3::ZERO, &a, IVec3::NEG_Z, &b).is_none());
        assert_eq!(kinetics::link(IVec3::ZERO, &a, IVec3::X, &shaft_x), Some(1.0));
        assert!(kinetics::link(IVec3::Z, &b, IVec3::new(1, 0, 1), &shaft_x).is_none());
    }
}

#[cfg(test)]
#[test]
fn kinetic_placement_look_shift_and_shaft_priority() {
    for (yaw,pitch,expected) in [(0.,0.,IVec3::Z),(90.,0.,IVec3::NEG_X),(-90.,0.,IVec3::X),
        (180.,0.,IVec3::NEG_Z),(35.,75.,IVec3::NEG_Y),(0.,-80.,IVec3::Y)] {
        let look = nearest_dir(look_vec(yaw,pitch));
        assert_eq!(look,expected);
        for face in [IVec3::X,IVec3::Y,IVec3::Z,IVec3::NEG_X,IVec3::NEG_Y,IVec3::NEG_Z] {
            assert_eq!(pillar_axis(look,face,None,false),kinetics::axis_sign(expected).0);
            assert_eq!(pillar_axis(look,face,Some(IVec3::X),false),0);
            assert_eq!(pillar_axis(look,face,Some(IVec3::X),true),kinetics::axis_sign(face).0);
            assert_eq!(directed_placement(look,None,false,true),-expected);
            assert_eq!(directed_placement(look,Some(face),true,true),expected);
            assert_eq!(directed_placement(look,Some(face),false,true),face);
            assert_eq!(directed_placement(look,Some(face),false,false),-face);
        }
    }
    assert_eq!(preferred_facing(&|d| d.x!=0),Some(IVec3::X));
    assert_eq!(preferred_facing(&|d| d.x!=0 || d.y!=0),None);
}

#[cfg(test)]
pub(super) fn seed_test_water_for_placement(){
    let _=PLACEMENT_WATER.set(mod_api::__private::parts_installation::fluid_key(1));
}

/// Окно жёлоба аддона: `api::chutes::register` обещает и ключ.
#[cfg(test)]
#[test]
fn the_wrench_works_on_an_addon_chute() {
    let chute = "qa_wrench:chute";
    assert!(!wrenchable(chute));
    crate::api::chutes::declare(chute, 16, "create:brass_block");
    assert!(crate::chute::plain(chute) && wrenchable(chute));
}

#[cfg(test)]
#[test]
fn the_wrench_works_on_every_fluid_tank() {
    for tank in [crate::fluids::TANK, crate::fluids::CREATIVE_TANK] {
        assert!(crate::fluids::is_tank(tank) && wrenchable(tank), "{tank}");
    }
}
