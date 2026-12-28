//! Create (MIT) — BlockMovementChecksImpl.isBlockAttachedTowardsFallback (RollerBlock).
//! Что механизм забирает с собой: порт `Contraption.searchMovedStructure`/`moveBlock`,
//! `BlockMovementChecks` и шасси (`ChassisBlockEntity`, `LinearChassisBlock`,
//! `RadialChassisBlock`) из Create (MIT, см. THIRD_PARTY_NOTICES.md).
//!
//! От блока к соседу постройка растёт, если:
//!  * сосед прикреплён к этому блоку (факел, лестница, табличка, кнопка, рельс, ковёр, дверь,
//!    кровать, колокол, рукоятка, паруса — `isBlockAttachedTowards`);
//!  * грань склеена суперклеем/медовым клеем;
//!  * один из двух — блок слизи или мёда (слизь с мёдом не липнут);
//!  * это направление, в котором механизм толкает (поршень).
//! Шасси забирают ряды блоков вдоль оси со своих липких сторон (линейные) или круг блоков
//! в плоскости поперёк оси (радиальные), на расстояние своего радиуса действия.

use crate::cfg;
use super::*;
use create::GlueBox;
use std::collections::VecDeque;

pub(crate) const LINEAR: &str = "create:linear_chassis";
pub(crate) const SECONDARY: &str = "create:secondary_linear_chassis";
pub(crate) const RADIAL: &str = "create:radial_chassis";
pub(crate) const DEFAULT_RANGE: i32 = 8;

pub(crate) const DIRS: [IVec3; 6] = [IVec3::NEG_Y, IVec3::Y, IVec3::NEG_Z, IVec3::Z, IVec3::NEG_X, IVec3::X];

pub(crate) fn is_chassis(block: &str) -> bool {
    matches!(block, LINEAR | SECONDARY | RADIAL)
}

fn path(id: &str) -> &str {
    id.split_once(':').map_or(id, |(_, p)| p)
}

/// Направление по имени `facing`.
pub(crate) fn dir_of(name: &str) -> Option<IVec3> {
    kinetics::facing_axis(name).map(|(a, s)| kinetics::unit(a) * s)
}

fn facing(state: &str) -> Option<IVec3> {
    kinetics::prop(state, "facing").and_then(dir_of)
}

fn axis_of(d: IVec3) -> usize {
    kinetics::axis_sign(d).0
}

fn prop_axis(state: &str) -> Option<usize> {
    match kinetics::prop(state, "axis")? {
        "x" => Some(0),
        "y" => Some(1),
        "z" => Some(2),
        _ => None,
    }
}

fn is_torch(p: &str) -> bool {
    p == "torch" || p.ends_with("_torch")
}

fn is_carpet(p: &str) -> bool {
    p.ends_with("_carpet") && !p.ends_with("moss_carpet")
}

fn is_rail(p: &str) -> bool {
    p == "rail" || p.ends_with("_rail")
}

fn is_standing_sign(p: &str) -> bool {
    p.ends_with("_sign") && !p.ends_with("_wall_sign") && !p.contains("hanging")
}

/// `FaceAttachedHorizontalDirectionalBlock` в Create.
fn is_face_attached(id: &str) -> bool {
    matches!(
        id,
        "create:analog_lever" | "create:clipboard" | "create:placard" | "create:steam_engine" | "create:factory_gauge" | "create:smart_fluid_pipe" | "create:stock_link" | kinetics::ASSEMBLER
    )
}

/// `AbstractDiodeBlock` (наследник ванильного `DiodeBlock`).
fn is_create_diode(id: &str) -> bool {
    matches!(id, "create:pulse_repeater" | "create:pulse_extender" | "create:pulse_timer" | "create:powered_latch" | "create:powered_toggle_latch")
}

fn is_metal_ladder(id: &str) -> bool {
    crate::decor::ladder(id)
}

fn is_create_bell(id: &str) -> bool {
    matches!(id, "create:peculiar_bell" | "create:haunted_bell")
}

/// `HandCrankBlock` и его наследник `ValveHandleBlock`.
fn is_crank(id: &str) -> bool {
    id == "create:hand_crank" || crate::valve::is_handle(id)
}

/// То же для состояния игры. Хрупкое ставится после опор и снимается раньше них: пыль, рельсы и
/// подобное при установке сами обновляют соседей и без опоры выпадают предметом.
pub(crate) fn brittle_state(host: &dyn mod_api::Host, state: mod_api::BlockState) -> bool {
    host.block_state_string(state).is_some_and(|s| brittle(&s))
}

/// `BlockMovementChecks.isBrittle`: блоки, которые держатся за соседа.
pub(crate) fn brittle(state: &str) -> bool {
    let id = kinetics::block_of(state);
    let p = path(id);
    if id == "create:cart_assembler" {
        return false;
    }
    if let Some(b) = crate::api::contraptions::brittle(id) {
        return b;
    }
    if kinetics::prop(state, "hanging").is_some() {
        return true;
    }
    if id.starts_with("minecraft:") {
        if p == "ladder" || is_torch(p) || p.ends_with("_sign") || p.ends_with("_pressure_plate") {
            return true;
        }
        if kinetics::prop(state, "face").is_some() && p != "grindstone" {
            return true;
        }
        if is_rail(p) || matches!(p, "repeater" | "comparator" | "redstone_wire") || is_carpet(p) {
            return true;
        }
        // Тег `create:brittle`.
        return matches!(
            p,
            "bell" | "cocoa" | "flower_pot" | "moss_carpet" | "bamboo_sapling" | "big_dripleaf" | "cake" | "vine" | "cave_vines" | "cave_vines_plant" | "twisting_vines" | "twisting_vines_plant" | "weeping_vines" | "weeping_vines_plant"
        ) || p.starts_with("potted_")
            || ["_bed", "_door", "_banner", "_coral", "_coral_fan", "_coral_wall_fan"].iter().any(|s| p.ends_with(s));
    }
    // `PackagerLinkBlock` держится за опору, но хрупким не считается.
    is_face_attached(id) && id != "create:stock_link"
        || is_create_diode(id)
        || is_metal_ladder(id)
        || is_create_bell(id)
        || is_crank(id)
        || crate::sliding_doors::is_door(id)
        || matches!(
            id,
            "create:nozzle"
                | "create:redstone_link"
                | "create:rope"
                | "create:pulley_magnet"
                | "create:controller_rail"
                | "create:andesite_belt_funnel"
                | "create:brass_belt_funnel"
                | crate::whistle::ID
                | crate::whistle::EXT
        )
}

/// Парус Create и парус аддона друг за друга не держатся (`SimBlockMovementChecks` Simulated).
fn mixed_sails(a: &str, b: &str) -> bool {
    let create = |s: &str| bearing::is_sail(kinetics::block_of(s));
    let addon = |s: &str| crate::api::sails::of(s).is_some();
    create(a) && addon(b) || addon(a) && create(b)
}

/// `BlockMovementChecks.isBlockAttachedTowards`: держится ли блок `state` за соседа в
/// направлении `dir`.
pub(crate) fn attached_towards(state: &str, dir: IVec3) -> bool {
    if let Some(b) = crate::api::contraptions::attached(state, dir) {
        return b;
    }
    let id = kinetics::block_of(state);
    let p = path(id);
    let f = facing(state);
    let on_face = |face: &str| match face {
        "ceiling" => dir == IVec3::Y,
        "floor" => dir == IVec3::NEG_Y,
        _ => f == Some(-dir),
    };
    let door = (kinetics::prop(state, "half") == Some("lower") && dir == IVec3::Y) || dir == IVec3::NEG_Y;
    let bell = match kinetics::prop(state, "attachment") {
        Some("floor") => dir == IVec3::NEG_Y,
        Some("ceiling") => dir == IVec3::Y,
        _ => f == Some(dir),
    };
    if id.starts_with("minecraft:") {
        if p == "ladder" || p.ends_with("_wall_torch") || p.ends_with("_wall_sign") && !p.contains("hanging") {
            return f == Some(-dir);
        }
        if is_standing_sign(p) || p.ends_with("_pressure_plate") {
            return dir == IVec3::NEG_Y;
        }
        if p.ends_with("_door") {
            return door;
        }
        if p.ends_with("_bed") {
            let Some(mut f) = f else { return false };
            if kinetics::prop(state, "part") == Some("head") {
                f = -f;
            }
            return dir == f;
        }
        if p == "flower_pot" || p.starts_with("potted_") || matches!(p, "repeater" | "comparator" | "redstone_wire") || is_carpet(p) || is_torch(p) {
            return dir == IVec3::NEG_Y;
        }
        if let Some(face) = kinetics::prop(state, "face") {
            return on_face(face);
        }
        if let Some(h) = kinetics::prop(state, "hanging") {
            return dir == if h == "true" { IVec3::Y } else { IVec3::NEG_Y };
        }
        if is_rail(p) {
            return dir == IVec3::NEG_Y;
        }
        if p == "bell" {
            return bell;
        }
        return false;
    }
    // Ручка, комбайн и плуг (`AttachedActorBlock`), сопло — за блок позади.
    if is_crank(id) || is_metal_ladder(id) || matches!(id, "create:mechanical_harvester" | "create:mechanical_plough" | crate::roller::ID | "create:nozzle" | "create:redstone_link") {
        return f == Some(-dir);
    }
    if is_face_attached(id) {
        return kinetics::prop(state, "face").is_some_and(on_face);
    }
    if is_create_diode(id) || matches!(id, "create:controller_rail" | "create:cart_assembler" | crate::whistle::EXT) {
        return dir == IVec3::NEG_Y;
    }
    if is_create_bell(id) {
        return bell;
    }
    if crate::sliding_doors::is_door(id) {
        return door;
    }
    if id == crate::whistle::ID {
        return if kinetics::prop(state, "wall") == Some("true") { f == Some(dir) } else { dir == IVec3::NEG_Y };
    }
    if bearing::is_sail(id) {
        return f.is_some_and(|f| axis_of(f) != axis_of(dir));
    }
    false
}

/// `BlockMovementChecks.isNotSupportive`: не держит соседа со стороны `dir`.
pub(crate) fn not_supportive(state: &str, dir: IVec3) -> bool {
    if let Some(b) = crate::api::contraptions::supports(state, dir) {
        return !b;
    }
    let id = kinetics::block_of(state);
    match id {
        "create:mechanical_drill" | "create:mechanical_bearing" | "create:mechanical_saw" | "create:mechanical_harvester" | "create:mechanical_plough" | "create:portable_storage_interface" => facing(state) == Some(dir),
        "create:cart_assembler" | "create:rope_pulley" | "create:elevator_pulley" => dir == IVec3::NEG_Y,
        bearing::POLE | bearing::HEAD => facing(state).is_some_and(|f| axis_of(f) != axis_of(dir)),
        // Невыдвинутая липучка блок перед собой не держит.
        crate::sticker::ID if !crate::sticker::extended(state) => facing(state) == Some(dir),
        _ if bearing::is_sail(id) => facing(state).is_some_and(|f| axis_of(f) == axis_of(dir)),
        _ if id.starts_with("minecraft:") && is_carpet(path(id)) => dir == IVec3::Y,
        _ if crate::sliding_doors::is_door(id) => false,
        _ => brittle(state),
    }
}

/// Слизь и мёд (`canStickTo`, `isStickyBlock`).
fn can_stick(a: &str, b: &str) -> bool {
    let (a, b) = (kinetics::block_of(a), kinetics::block_of(b));
    let sticky = |x: &str| matches!(x, "minecraft:slime_block" | "minecraft:honey_block");
    if (a == "minecraft:slime_block" && b == "minecraft:honey_block") || (a == "minecraft:honey_block" && b == "minecraft:slime_block") {
        return false;
    }
    sticky(a) || sticky(b)
}

/// Реакция на поршень `PUSH_ONLY` (только толкать — не липнет).
fn push_only(state: &str) -> bool {
    let id = kinetics::block_of(state);
    id == "create:gearbox" || path(id).ends_with("_glazed_terracotta")
}

/// `AllContraptionMovementSettings`: `MOVABLE`, `NO_PICKUP` или `UNMOVABLE`.
pub(crate) fn movement_setting(id: &str) -> Option<&'static str> {
    Some(match id {
        "minecraft:spawner" | "minecraft:trial_spawner" => cfg::MOVABLE_SPAWNERS.get(),
        "minecraft:budding_amethyst" => cfg::AMETHYST_MOVEMENT.get(),
        "minecraft:obsidian" | "minecraft:crying_obsidian" | "minecraft:respawn_anchor" => cfg::MOVABLE_OBSIDIAN.get(),
        "minecraft:reinforced_deepslate" => cfg::MOVABLE_REINFORCED_DEEPSLATE.get(),
        _ => return None,
    })
}

/// Блоки, которые Create не двигает (`PushReaction.BLOCK`).
fn immovable_block(id: &str) -> bool {
    if let Some(setting) = movement_setting(id) {
        return setting == "UNMOVABLE";
    }
    crate::api::contraptions::immovable(id) || matches!(
        id,
        "minecraft:piston_head"
            | "minecraft:moving_piston"
            | "minecraft:nether_portal"
            | "minecraft:end_portal"
            | "minecraft:end_gateway"
            | "minecraft:barrier"
            | "minecraft:lodestone"
            | "minecraft:anvil"
            | "minecraft:chipped_anvil"
            | "minecraft:damaged_anvil"
            | "create:cart_assembler"
            | "create:rope"
            | "create:pulley_magnet"
            | "create:water_wheel_structure"
            | "create:schematic_table"
            | "create:fake_track"
            | crate::railway::ID
            | crate::railway::station::ID
    )
}

/// Предел физического сборщика (`SimAssembly.maxBlocksMoved`).

/// Соседи, через которые собирает физический сборщик: грани, потом рёбра.
fn loose_offsets() -> impl Iterator<Item = IVec3> {
    let edges = physics::neighbors26().filter(|d| d.abs().element_sum() == 2);
    DIRS.into_iter().chain(edges)
}

/// `AbstractBogeyBlock.getStickySurfaces`: тележка держится за соседей вдоль своей оси.
fn bogey_sticks(state: &str, dir: IVec3) -> bool {
    matches!(kinetics::block_of(state), "create:small_bogey" | "create:large_bogey")
        && dir.y == 0
        && axis_of(dir) == if kinetics::prop(state, "axis") == Some("z") { 2 } else { 0 }
}

/// Где искать: мир или участок тела.
pub(crate) struct Search<'a> {
    pub host: &'a dyn Host,
    pub level: LevelRef,
    pub glue: &'a [GlueBox],
    /// Собранные сейчас механизмы (их нельзя двигать, пока они работают).
    pub running: &'a dyn Fn(IVec3) -> bool,
    /// Правила физического сборщика (Simulated, `SimAssemblyContraption`): берётся всё, кроме
    /// воздуха, соседи — ещё и через ребро, действует медовый клей.
    pub loose: bool,
    /// Подшипники, которые держат своё ровно: блоки перед ними — отдельная часть.
    pub steady: crate::stabil::Steady<'a>,
}

impl Search<'_> {
    pub(crate) fn state(&self, p: IVec3) -> String {
        self.level.block_state(self.host, arr_i(p)).and_then(|b| self.host.block_state_string(b)).unwrap_or_default()
    }

    /// `isMovementNecessary`: блок, который надо везти (не воздух, не трава, не жидкость).
    pub(crate) fn necessary(&self, p: IVec3, state: &str) -> bool {
        if state.is_empty() {
            return false;
        }
        if self.loose {
            return !is_air(kinetics::block_of(state));
        }
        if brittle(state) {
            return true;
        }
        let id = kinetics::block_of(state);
        if is_air(id) || is_fluid_block(id) {
            return false;
        }
        let tagged = |t| self.level.block_state(self.host, arr_i(p)).is_some_and(|b| self.host.block_in_tag(b.block(), t) == Some(true));
        if tagged("create:movable_empty_collider") {
            return true;
        }
        if block_boxes(self.host, self.level, p).is_empty() {
            return false;
        }
        let replaceable = self.level.block_state(self.host, arr_i(p)).and_then(|b| self.host.block_states().replaceable(b)).unwrap_or(false);
        !replaceable
    }

    /// `isMovementAllowed`.
    pub(crate) fn allowed(&self, p: IVec3, state: &str) -> bool {
        let id = kinetics::block_of(state);
        if is_chassis(id) {
            return true;
        }
        let Some(b) = self.level.block_state(self.host, arr_i(p)) else { return false };
        if self.host.block_states().destroy_speed(b).is_none_or(|s| s < 0.0) {
            return false;
        }
        if self.loose {
            return true;
        }
        let tagged = |t| self.host.block_in_tag(b.block(), t) == Some(true);
        if immovable_block(id) || tagged("create:non_movable") || tagged("c:relocation_not_supported") {
            return false;
        }
        match id {
            bearing::PISTON | bearing::STICKY_PISTON => kinetics::prop(state, "state") != Some("moving"),
            bearing::MECHANICAL | bearing::CLOCKWORK | bearing::PULLEY | bearing::ELEVATOR_PULLEY => !(self.running)(p),
            _ => true,
        }
    }

    /// `ConnectivityHandler.isConnected`: клетки одного бака или хранилища. `multi` — уже
    /// разобранные клетки и первая клетка их группы.
    fn same_multiblock(&self, multi: &mut HashMap<IVec3, IVec3>, id: &str, a: IVec3, b: IVec3) -> bool {
        let tank = crate::fluids::is_tank(id);
        let battery = id == crate::addons::crafts::accumulator::ACCUMULATOR;
        if !tank && !battery && id != crate::vault::VAULT {
            return false;
        }
        let mut lead = |p: IVec3| {
            if let Some(l) = multi.get(&p) {
                return *l;
            }
            let g = if tank {
                crate::fluids::tank_cells_at(self.host, self.level, p)
            } else if battery {
                crate::addons::crafts::accumulator::group_of(self.host, self.level, p)
            } else {
                crate::vault::group_of(self.host, self.level, p) };
            let l = g.first().copied().unwrap_or(p);
            for c in g {
                multi.insert(c, l);
            }
            multi.insert(p, l);
            l
        };
        lead(a) == lead(b)
    }

    fn glued(&self, a: IVec3, b: IVec3) -> Option<GlueBox> {
        self.glue.iter().find(|g| !g.honey && g.contains(a) && g.contains(b)).copied()
    }

    /// Постройка от `seeds` (`searchMovedStructure`): клетки и использованные склейки.
    /// `seen` — клетки, которые брать нельзя (механизм и его части); `forced` — куда толкает.
    pub(crate) fn collect(&self, seeds: &[IVec3], seen: &mut HashSet<IVec3>, forced: Option<IVec3>) -> Result<(Vec<IVec3>, Vec<GlueBox>), String> {
        let mut frontier: VecDeque<IVec3> = VecDeque::new();
        let mut queued: HashSet<IVec3> = HashSet::new();
        for s in seeds {
            if !seen.contains(s) && !brittle(&self.state(*s)) && queued.insert(*s) {
                frontier.push_back(*s);
            }
        }
        let mut cells = Vec::new();
        let mut multi: HashMap<IVec3, IVec3> = HashMap::new();
        // Медовый клей: области, уже вошедшие в постройку (`honeyCache`), — в начале списка.
        let honey: Vec<GlueBox> = self.glue.iter().filter(|g| self.loose && g.honey).copied().collect();
        let mut used: Vec<GlueBox> = honey.iter().filter(|g| seeds.iter().any(|s| g.contains(*s))).copied().collect();
        let limit = if self.loose { cfg::SIM_MAX_BLOCKS_MOVED.get() as usize } else { cfg::MAX_BLOCKS_MOVED.get() as usize };
        let min_y = self.level.dimension_shape(self.host).map_or(-64, |s| s.min_y);
        let max_y = self.level.dimension_shape(self.host).map_or(320, |s| s.min_y + s.height);
        let push = |frontier: &mut VecDeque<IVec3>, queued: &mut HashSet<IVec3>, seen: &HashSet<IVec3>, p: IVec3| {
            if !seen.contains(&p) && queued.insert(p) {
                frontier.push_back(p);
            }
        };
        while let Some(pos) = frontier.pop_front() {
            if !seen.insert(pos) {
                continue;
            }
            if pos.y < min_y || pos.y >= max_y {
                continue;
            }
            if self.level.block_state(self.host, arr_i(pos)).is_none() {
                return Err(crate::exception::unloaded(pos));
            }
            let state = self.state(pos);
            if !self.necessary(pos, &state) {
                continue;
            }
            let id = kinetics::block_of(&state).to_owned();
            if !self.allowed(pos, &state) {
                return Err(crate::exception::unmovable(pos, &id));
            }
            if is_chassis(&id) {
                for c in self.chassis_group_step(pos, &state) {
                    push(&mut frontier, &mut queued, seen, c);
                }
                for c in self.chassis_cells(pos, &state, forced) {
                    push(&mut frontier, &mut queued, seen, c);
                }
            }
            // `Contraption.moveBelt`: ремень едет целиком.
            if let Some(b) = kinetics::parse_belt(&state) {
                for q in [b.next(pos, true), b.next(pos, false)].into_iter().flatten() {
                    push(&mut frontier, &mut queued, seen, q);
                }
            }
            for d in DIRS.into_iter().filter(|d| bogey_sticks(&state, *d)) {
                push(&mut frontier, &mut queued, seen, pos + d);
            }
            match id.as_str() {
                // Contraption.moveBlock enqueues the face before the ordinary neighbour
                // eligibility check. An extended sticker on obsidian refuses assembly,
                // even if the contraption is not pushing in that direction.
                crate::sticker::ID if crate::sticker::extended(&state) => {
                    let d = crate::sticker::facing(&state);
                    if !not_supportive(&self.state(pos + d), -d) {
                        push(&mut frontier, &mut queued, seen, pos + d);
                    }
                }
                bearing::CARRIAGE => {
                    if let Some(f) = facing(&state) {
                        push(&mut frontier, &mut queued, seen, pos + f);
                        // Валы крана по оси шестерни каретки.
                        for d in DIRS {
                            if axis_of(d) == axis_of(f) {
                                continue;
                            }
                            let s = self.state(pos + d);
                            if kinetics::block_of(&s) == bearing::GANTRY_SHAFT && facing(&s).is_some_and(|sf| axis_of(sf) == axis_of(d)) && carriage_pin_axis(&state) == Some(axis_of(d)) {
                                push(&mut frontier, &mut queued, seen, pos + d);
                            }
                        }
                    }
                }
                bearing::GANTRY_SHAFT => {
                    let f = facing(&state);
                    for d in DIRS {
                        let s = self.state(pos + d);
                        let b = kinetics::block_of(&s);
                        if f.is_some_and(|f| axis_of(f) == axis_of(d)) && b == bearing::GANTRY_SHAFT && facing(&s) == f {
                            push(&mut frontier, &mut queued, seen, pos + d);
                        } else if b == bearing::CARRIAGE && facing(&s) == Some(d) {
                            push(&mut frontier, &mut queued, seen, pos + d);
                        }
                    }
                }
                bearing::MECHANICAL | bearing::WINDMILL => {
                    // `Contraption.moveBearing`, `moveWindmillBearing`.
                    if let Some(f) = facing(&state).filter(|f| id != bearing::MECHANICAL || !(self.steady)(*f, pos)) {
                        push(&mut frontier, &mut queued, seen, pos + f);
                    }
                }
                crate::borehead::ID => {
                    if let Some(f) = facing(&state) {
                        push(&mut frontier, &mut queued, seen, pos + f);
                    }
                }
                bearing::PULLEY => {
                    // Канат и магнит едут с ним; то, что под ними, — тоже.
                    let mut q = pos;
                    for _ in 0..=cfg::MAX_ROPE_LENGTH.get() {
                        q -= IVec3::Y;
                        let b = kinetics::block_of(&self.state(q)).to_owned();
                        if b != bearing::ROPE && b != bearing::MAGNET {
                            push(&mut frontier, &mut queued, seen, q);
                            break;
                        }
                        if seen.insert(q) {
                            cells.push(q);
                        }
                    }
                }
                bearing::PISTON | bearing::STICKY_PISTON => {
                    if let Some(f) = facing(&state) {
                        let back = self.state(pos - f);
                        if kinetics::block_of(&back) == bearing::POLE && facing(&back).is_some_and(|b| axis_of(b) == axis_of(f)) {
                            push(&mut frontier, &mut queued, seen, pos - f);
                        }
                        if kinetics::prop(&state, "state") == Some("extended") || id == bearing::STICKY_PISTON {
                            push(&mut frontier, &mut queued, seen, pos + f);
                        }
                    }
                }
                bearing::POLE => {
                    if let Some(f) = facing(&state) {
                        for d in [f, -f] {
                            let s = self.state(pos + d);
                            let b = kinetics::block_of(&s);
                            let on_axis = facing(&s).is_some_and(|sf| axis_of(sf) == axis_of(d));
                            let piston = matches!(b, bearing::PISTON | bearing::STICKY_PISTON)
                                && (facing(&s) == Some(d) || (facing(&s) == Some(-d) && kinetics::prop(&s, "state") == Some("extended")));
                            if ((b == bearing::POLE || b == bearing::HEAD) && on_axis) || piston {
                                push(&mut frontier, &mut queued, seen, pos + d);
                            }
                        }
                    }
                }
                bearing::HEAD => {
                    if let Some(f) = facing(&state) {
                        let s = self.state(pos - f);
                        let b = kinetics::block_of(&s);
                        if (b == bearing::POLE && facing(&s).is_some_and(|sf| axis_of(sf) == axis_of(f)))
                            || (matches!(b, bearing::PISTON | bearing::STICKY_PISTON) && facing(&s) == Some(f) && kinetics::prop(&s, "state") == Some("extended"))
                        {
                            push(&mut frontier, &mut queued, seen, pos - f);
                        }
                        if kinetics::prop(&state, "type") == Some("sticky") {
                            push(&mut frontier, &mut queued, seen, pos + f);
                        }
                    }
                }
                _ => {}
            }
            // Двойной сундук.
            if let (Some(t), Some(f)) = (kinetics::prop(&state, "type"), facing(&state)) {
                if kinetics::prop(&state, "waterlogged").is_some() && (t == "left" || t == "right") && (id.ends_with("chest")) {
                    // `ChestBlock.getConnectedDirection`: left — по часовой от facing.
                    let cw = IVec3::new(-f.z, 0, f.x);
                    push(&mut frontier, &mut queued, seen, pos + if t == "left" { cw } else { -cw });
                }
            }
            // Сборщик вагонеток под блоком едет с ним.
            if kinetics::block_of(&self.state(pos - IVec3::Y)) == "create:cart_assembler" {
                push(&mut frontier, &mut queued, seen, pos - IVec3::Y);
            }
            // Соседи: прикреплённые, склеенные, липкие и по направлению толчка.
            for d in loose_offsets().take(if self.loose { 18 } else { 6 }) {
                let edge = d.abs().element_sum() > 1;
                let n = pos + d;
                if seen.contains(&n) {
                    continue;
                }
                let ns = self.state(n);
                if !self.allowed(n, &ns) {
                    if Some(d) == forced && self.necessary(n, &ns) {
                        return Err(crate::exception::unmovable(n, kinetics::block_of(&ns)));
                    }
                    continue;
                }
                // `faceHasGlue`: медовая область захватывает все медовые, что её продолжают.
                let mut honeyed = false;
                if used.iter().any(|g| g.honey && (g.contains(pos) || g.contains(n))) {
                    for g in honey.iter().filter(|g| g.contains(pos) && g.contains(n)) {
                        honeyed = true;
                        if !used.contains(g) {
                            used.push(*g);
                        }
                    }
                }
                let glue = if honeyed { None } else { self.glued(pos, n) };
                let mut attached = !edge && attached_towards(&ns, -d) && !mixed_sails(&state, &ns);
                // `AeroBlockMovementChecks`: envelopes hold on to each other.
                attached |= !edge && (crate::api::contraptions::pulls(&state, d) || crate::balloon::is_envelope(&id) && crate::balloon::is_envelope(kinetics::block_of(&ns)));
                // Выдвинутая липучка (`Contraption.moveBlock`, `isBlockAttachedTowards`): блок
                // перед ней едет с ней, и она — с ним.
                if !edge && crate::sticker::extended(&ns) && facing(&ns) == Some(-d) && !not_supportive(&state, d) {
                    attached = true;
                }
                // Бак и хранилище едут целиком (`ConnectivityHandler.isConnected`), тележка — с тем,
                // что стоит вдоль её оси.
                attached |= !edge && bogey_sticks(&ns, -d) || !edge && kinetics::block_of(&ns) == id && self.same_multiblock(&mut multi, &id, pos, n);
                let nb = brittle(&ns);
                let stick = !nb && can_stick(&state, &ns) && !push_only(&state) && !push_only(&ns) && (edge || !not_supportive(&state, d) && !not_supportive(&ns, -d));
                let forced_here = Some(d) == forced && !not_supportive(&state, d);
                if stick || attached || honeyed || glue.is_some() || forced_here {
                    if let Some(g) = glue {
                        if !used.contains(&g) {
                            used.push(g);
                        }
                    }
                    push(&mut frontier, &mut queued, seen, n);
                }
            }
            cells.push(pos);
            if cells.len() > limit {
                return Err(crate::exception::error("structureTooLarge", &[limit.to_string()]));
            }
        }
        // Create спрашивает клей на каждой грани, и у взятых раньше соседей тоже (`isGlued` в
        // `moveBlock`): область, чьи блоки уже держало что-то другое, уезжает вместе с ними.
        let taken: HashSet<IVec3> = cells.iter().copied().collect();
        for g in self.glue.iter().filter(|g| !g.honey) {
            if !used.contains(g) && g.bonds(&taken) {
                used.push(*g);
            }
        }
        Ok((cells, used))
    }

    /// Соседние шасси той же группы (`addAttachedChasses`).
    pub(crate) fn chassis_group_step(&self, pos: IVec3, state: &str) -> Vec<IVec3> {
        let id = kinetics::block_of(state);
        let Some(axis) = prop_axis(state) else { return Vec::new() };
        let mut out = Vec::new();
        if id == RADIAL {
            for s in [-1, 1] {
                let q = pos + kinetics::unit(axis) * s;
                let ns = self.state(q);
                if kinetics::block_of(&ns) == RADIAL && prop_axis(&ns) == Some(axis) {
                    out.push(q);
                }
            }
            return out;
        }
        for d in DIRS {
            let ns = self.state(pos + d);
            if kinetics::block_of(&ns) == id && prop_axis(&ns) == Some(axis) {
                out.push(pos + d);
            }
        }
        out
    }

    /// Клетки, которые шасси забирает (`getIncludedBlockPositions`).
    pub(crate) fn chassis_cells(&self, pos: IVec3, state: &str, forced: Option<IVec3>) -> Vec<IVec3> {
        let id = kinetics::block_of(state);
        let Some(axis) = prop_axis(state) else { return Vec::new() };
        let range = range_of(state);
        let mut out = Vec::new();
        if id != RADIAL {
            for s in [1, -1] {
                let f = kinetics::unit(axis) * s;
                let sticky = glueable_side(state, f).is_some_and(|p| kinetics::prop(state, p) == Some("true"));
                for i in 1..=range {
                    let c = pos + f * i;
                    let cs = self.state(c);
                    if forced != Some(f) && !sticky {
                        break;
                    }
                    if !self.necessary(c, &cs) || brittle(&cs) {
                        break;
                    }
                    out.push(c);
                    if not_supportive(&cs, f) {
                        break;
                    }
                }
            }
            return out;
        }
        let r2 = (range as f64 + 0.5) * (range as f64 + 0.5);
        for f in DIRS {
            if axis_of(f) == axis {
                continue;
            }
            if !glueable_side(state, f).is_some_and(|p| kinetics::prop(state, p) == Some("true")) {
                continue;
            }
            let mut frontier: VecDeque<IVec3> = VecDeque::from([pos + f]);
            let mut visited: HashSet<IVec3> = HashSet::new();
            while let Some(q) = frontier.pop_front() {
                if visited.contains(&q) {
                    continue;
                }
                if (q - pos).as_dvec3().length_squared() >= r2 {
                    continue;
                }
                let qs = self.state(q);
                if !self.necessary(q, &qs) || brittle(&qs) {
                    continue;
                }
                visited.insert(q);
                if q != pos {
                    out.push(q);
                }
                if visited.len() > MAX_ASSEMBLE {
                    break;
                }
                for d in DIRS {
                    if axis_of(d) == axis || not_supportive(&qs, d) {
                        continue;
                    }
                    frontier.push_back(q + d);
                }
            }
        }
        out
    }
}

/// Ось шестерни каретки (`GantryCarriageBlock.getRotationAxis`).
fn carriage_pin_axis(state: &str) -> Option<usize> {
    let f = facing(state)?;
    let first = kinetics::prop(state, "axis_along_first") == Some("true");
    let others: Vec<usize> = (0..3).filter(|a| *a != axis_of(f)).collect();
    Some(if first { others[0] } else { others[1] })
}

/// Радиус действия шасси (свойство `range`, 1–16).
pub(crate) fn range_of(state: &str) -> i32 {
    kinetics::prop(state, "range").and_then(|r| r.parse().ok()).unwrap_or(DEFAULT_RANGE).clamp(1, cfg::MAX_CHASSIS_RANGE.get())
}

/// Свойство липкости шасси на стороне `face` (`getGlueableSide`).
pub(crate) fn glueable_side(state: &str, face: IVec3) -> Option<&'static str> {
    let id = kinetics::block_of(state);
    let axis = prop_axis(state)?;
    if id == RADIAL {
        let fa = axis_of(face);
        if fa == axis {
            return None;
        }
        let pos = face.x + face.y + face.z > 0;
        return Some(match (axis, fa) {
            // X: верх — north, низ — south, юг/север — как есть.
            (0, 1) => if pos { "sticky_north" } else { "sticky_south" },
            (0, _) => if pos { "sticky_east" } else { "sticky_west" },
            (1, 0) => if pos { "sticky_east" } else { "sticky_west" },
            (1, _) => if pos { "sticky_south" } else { "sticky_north" },
            // Z: верх — north, низ — south, восток/запад — как есть.
            (_, 1) => if pos { "sticky_north" } else { "sticky_south" },
            _ => if pos { "sticky_east" } else { "sticky_west" },
        });
    }
    if is_chassis(id) {
        if axis_of(face) != axis {
            return None;
        }
        return Some(if face.x + face.y + face.z > 0 { "sticky_top" } else { "sticky_bottom" });
    }
    None
}

/// Можно ли сделать сторону липкой (`glueAllowedOnSide`): у линейных — не там, где стоит
/// такое же шасси той же оси.
pub(crate) fn glue_allowed(state: &str, other: &str) -> bool {
    let id = kinetics::block_of(state);
    if id == RADIAL {
        return true;
    }
    !(kinetics::block_of(other) == id && prop_axis(other) == prop_axis(state))
}

// ───────────────────────── блоки шасси ─────────────────────────

fn axis_name(a: usize) -> &'static str {
    ["x", "y", "z"][a]
}

/// Шасси: установка, липкие стороны, сброс липкости (`AbstractChassisBlock`,
/// `LinearChassisBlock`, `RadialChassisBlock`).
pub(crate) struct Chassis;

#[mod_api::horizon_part]
impl mod_api::BlockEntityPart for Chassis {
    fn block_entity_submit(&self, _: &dyn mod_api::ClientHost, e: &mut mod_api::BlockEntitySubmitEvent<'_>) {
        crate::createui::submit_box(&mut *e.draw, IVec3::from_array(e.pos));
    }
}

#[mod_api::horizon_part]
impl mod_api::BlockPart for Chassis {
    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        let name = level.state_string(e.state)?;
        let id = kinetics::block_of(&name).to_owned();
        let c = e.context;
        let face = mech::face_vec(c.face);
        let mut axis = axis_of(face);
        if id != RADIAL && !c.sneaking {
            // Линейное: ось шасси, на которое ставят, иначе — по взгляду.
            let on = IVec3::new(c.pos.x, c.pos.y, c.pos.z) - face;
            let placed_on = level.block_state(on.to_array()).and_then(|s| level.state_string(s)).unwrap_or_default();
            axis = match (matches!(kinetics::block_of(&placed_on), LINEAR | SECONDARY), prop_axis(&placed_on)) {
                (true, Some(a)) => a,
                _ => axis_of(mech::nearest_dir(mech::look_vec(c.yaw, c.pitch))),
            };
        }
        let s = plotsrv::with_prop(&name, "axis", axis_name(axis));
        level.block_state_id(&s).map(Some)
    }

    fn update_shape(&self, level: &mut dyn mod_api::LevelTicksHost, e: &mut mod_api::UpdateShapeEvent) -> Option<BlockState> {
        let s = level.state_string(e.state)?;
        if kinetics::block_of(&s) == RADIAL {
            return None;
        }
        let d = create::direction_vec(e.direction);
        let other = level.state_string(e.neighbour)?;
        let p = glueable_side(&s, d)?;
        if kinetics::block_of(&other) != kinetics::block_of(&s) || prop_axis(&other) != prop_axis(&s) || kinetics::prop(&s, p) != Some("true") {
            return None;
        }
        level.block_state_id(&plotsrv::with_prop(&s, p, "false"))
    }

    fn use_item_on(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseItemOnEvent<'_>) -> Option<mod_api::InteractionResult> {
        let held = e.click.stack.map(|st| st.item().id(&*host)).unwrap_or_default();
        let slime = matches!(held.as_str(), "minecraft:slime_ball" | "create:super_glue");
        if !slime {
            return None;
        }
        click(host, e.state, e.click, true)
    }

    fn use_without_item(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseWithoutItemEvent<'_>) -> Option<mod_api::InteractionResult> {
        let empty = host.entity(e.click.player_entity_id as u32).is_none_or(|p| mod_api::LivingRef::new(p).hand_item(&*host, mod_api::Hand::Main).is_none());
        if !empty || !create::sneaking(&*host, e.click.player_entity_id) {
            return None;
        }
        click(host, e.state, e.click, false)
    }
}

/// Слизь/клей на сторону — липкая (по уже липкой — все допустимые); Shift+ПКМ пустой рукой —
/// снять липкость.
fn click(host: &mut dyn ServerHost, state: BlockState, c: &mod_api::BlockClick<'_>, slime: bool) -> Option<mod_api::InteractionResult> {
    let s = host.block_state_string(state)?;
    let face = IVec3::from_array(c.hit.face);
    let side = glueable_side(&s, face)?;
    let dim = c.dimension.key().id().to_owned();
    let pos = IVec3::from_array(c.pos);
    let level = level_of(&*host, &dim)?;
    let at = |host: &dyn ServerHost, p: IVec3| level.block_state(host, arr_i(p)).and_then(|b| host.block_state_string(b)).unwrap_or_default();
    let mut new = s.clone();
    if slime && kinetics::prop(&s, side) == Some("true") {
        for d in DIRS {
            if let Some(p) = glueable_side(&new, d) {
                if kinetics::prop(&new, p) != Some("true") && glue_allowed(&s, &at(&*host, pos + d)) {
                    new = plotsrv::with_prop(&new, p, "true");
                }
            }
        }
    } else {
        if (kinetics::prop(&s, side) == Some("true")) == slime {
            return None;
        }
        if !glue_allowed(&s, &at(&*host, pos + face)) {
            return None;
        }
        new = plotsrv::with_prop(&s, side, if slime { "true" } else { "false" });
    }
    if new != s && create::set_state_pub(host, &dim, c.pos, &new) {
        create::play_at_pub(host, &dim, "create:slime_added", pos.as_dvec3() + 0.5, 0.5, 1.0);
    }
    Some(mod_api::InteractionResult::Success)
}

/// Шасси после поворота ключом вокруг оси грани `face` (липкие стороны поворачиваются с ним).
pub(crate) fn wrench_rotated(state: &str, face: IVec3) -> Option<String> {
    let axis = prop_axis(state)?;
    let fa = axis_of(face);
    // Поворот на 90° вокруг `face`: d → face × d.
    let rot = |d: IVec3| face.cross(d);
    let new_axis = if fa == axis { axis } else { axis_of(rot(kinetics::unit(axis))) };
    let mut new = plotsrv::with_prop(state, "axis", axis_name(new_axis));
    for p in ["sticky_top", "sticky_bottom", "sticky_north", "sticky_south", "sticky_east", "sticky_west"] {
        if kinetics::prop(state, p).is_some() {
            new = plotsrv::with_prop(&new, p, "false");
        }
    }
    for d in DIRS {
        if glueable_side(state, d).is_some_and(|p| kinetics::prop(state, p) == Some("true")) {
            if let Some(p) = glueable_side(&new, rot(d)) {
                new = plotsrv::with_prop(&new, p, "true");
            }
        }
    }
    Some(new)
}

pub(crate) fn register(r: &mut dyn Registrar) {
    // Блок-сущность только рисует окошко радиуса.
    let ty = r.block_entity_type("create:chassis").blocks(&[LINEAR, SECONDARY, RADIAL]).build();
    if let Err(e) = r.block_entity_part(&ty, Chassis) {
        eprintln!("physblock: chassis not registered: {e:?}");
    }
}

#[cfg(test)]
mod create_parity {
    use super::*;
    #[test]
    fn brittle_matches_create() {
        let mut bad = vec![];
        for s in ["create:nozzle[facing=up]", "create:hand_crank[facing=up]", "create:copper_valve_handle[facing=up]",
            "create:redstone_link[facing=up,powered=false,receiver=false]", "create:peculiar_bell[attachment=floor,facing=north]",
            "create:analog_lever[face=floor,facing=north]", "create:steam_whistle[facing=north,wall=false]", "create:andesite_belt_funnel[facing=north]",
            "create:andesite_ladder[facing=north]", "minecraft:cake[bites=0]", "minecraft:white_banner[rotation=0]", "minecraft:tube_coral",
            "minecraft:cave_vines[age=0]", "minecraft:bamboo_sapling", "minecraft:torch", "minecraft:lever[face=floor,facing=north]"] {
            if !brittle(s) { bad.push(s) }
        }
        assert!(bad.is_empty(), "not brittle in mod: {bad:#?}");
    }
    #[test]
    fn attached_matches_create() {
        let mut bad = vec![];
        for (s, d) in [("create:redstone_link[facing=up,powered=false]", IVec3::NEG_Y), ("create:analog_lever[face=floor,facing=north]", IVec3::NEG_Y),
            ("create:copper_valve_handle[facing=up]", IVec3::NEG_Y), ("create:steam_whistle[facing=north,wall=false]", IVec3::NEG_Y),
            ("create:peculiar_bell[attachment=floor,facing=north]", IVec3::NEG_Y), ("create:andesite_ladder[facing=north]", IVec3::Z),
            ("create:hand_crank[facing=up]", IVec3::NEG_Y)] {
            if !attached_towards(s, d) { bad.push(s) }
        }
        assert!(bad.is_empty(), "not attached in mod: {bad:#?}");
    }
    #[test]
    fn assembler_leaves_the_world_before_its_support() {
        for (s, d) in [("face=floor,facing=north", IVec3::NEG_Y), ("face=ceiling,facing=north", IVec3::Y), ("face=wall,facing=north", IVec3::Z)] {
            let s = format!("simulated:physics_assembler[{s}]");
            assert!(brittle(&s) && attached_towards(&s, d) && !attached_towards(&s, -d), "{s}");
        }
    }
    #[test]
    fn immovable_matches_create() {
        let bad: Vec<_> = ["create:track", "create:track_station", "minecraft:lodestone", "minecraft:obsidian"].into_iter().filter(|b| !immovable_block(b)).collect();
        assert!(bad.is_empty(), "movable in mod: {bad:?}");
    }
    #[test]
    fn supports_and_doors() {
        // Дверь Create хрупкая, но соседа держит (`SlidingDoorBlock`).
        let door = "create:andesite_door[facing=north,half=lower,hinge=left,open=false,powered=false,visible=true]";
        assert!(brittle(door) && !not_supportive(door, IVec3::X));
        assert!(attached_towards(door, IVec3::Y) && attached_towards(door, IVec3::NEG_Y));
        assert!(not_supportive("create:portable_storage_interface[facing=up]", IVec3::Y));
        // Приёмник склада держится за опору, но не хрупкий.
        let link = "create:stock_link[face=floor,facing=north,powered=false]";
        assert!(!brittle(link) && attached_towards(link, IVec3::NEG_Y));
        assert!(!brittle("create:cart_assembler[facing=north]"));
        assert!(!brittle("minecraft:tube_coral_block"));
    }
}
