//! Корпус механического ремня Create: андезитовый или латунный, и «крышка» под блоком.
//!
//! Перенесено с исходного кода Create (github.com/Creators-of-Create/Create, лицензия MIT,
//! Copyright (c) The Create Team / The Creators of Create; текст — в THIRD_PARTY_NOTICES.md):
//!  * `BeltBlockEntity.casing/covered/setCasingType/setCovered`;
//!  * `BeltBlock.useItemOn` (корпус в руке), `onWrenched` (снять корпус),
//!    `updateShape`/`updateCoverProperty`/`isBlockCoveringBelt`;
//!  * `BeltModel` (андезит — та же модель с подменой спрайта, крышка `belt_cover/*`);
//!  * `BeltGenerator` (какая модель `belt_casing/*` и её поворот).
//!
//! Модели и текстуры Create не копируются: они берутся из jar Create.

use super::*;
use kinetics::{Belt, Part, Slope};
use mod_api::{Compound, Tag};

pub(crate) const KEY: &str = "PbBeltCasing";

/// `BeltBlockEntity.CasingType`.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(crate) enum Casing {
    #[default]
    None,
    Andesite,
    Brass,
}

impl Casing {
    fn name(self) -> &'static str {
        match self {
            Casing::None => "NONE",
            Casing::Andesite => "ANDESITE",
            Casing::Brass => "BRASS",
        }
    }

    fn parse(s: &str) -> Self {
        match s {
            "ANDESITE" => Casing::Andesite,
            "BRASS" => Casing::Brass,
            _ => Casing::None,
        }
    }

    /// Блок корпуса (частицы при снятии).
    fn block(self) -> &'static str {
        if self == Casing::Andesite { "create:andesite_casing" } else { "create:brass_casing" }
    }

    /// Корпус из предмета в руке.
    pub(crate) fn of_item(id: &str) -> Option<Self> {
        match id {
            "create:andesite_casing" => Some(Casing::Andesite),
            "create:brass_casing" => Some(Casing::Brass),
            _ => None,
        }
    }
}

/// Корпус и крышка из данных сегмента. Старые ремни с `casing=true`, но без данных, —
/// латунные (так их и рисовала модель блока).
pub(crate) fn read(nbt: &Compound, state_casing: bool) -> (Casing, bool) {
    let Some(Tag::Compound(c)) = nbt.get(&KEY.into()) else {
        return (if state_casing { Casing::Brass } else { Casing::None }, false);
    };
    let casing = match c.get(&"Casing".into()) {
        Some(Tag::String(s)) => Casing::parse(&s.to_string_lossy()),
        _ => Casing::None,
    };
    let covered = matches!(c.get(&"Covered".into()), Some(Tag::Byte(b)) if *b != 0);
    // Состояние главнее: без `casing=true` корпуса нет.
    (if state_casing { casing } else { Casing::None }, covered)
}

fn tag(casing: Casing, covered: bool) -> Tag {
    let mut c = Compound::new();
    c.insert("Casing".into(), Tag::String(casing.name().into()));
    c.insert("Covered".into(), Tag::Byte(covered as i8));
    Tag::Compound(c)
}

fn be_data(host: &dyn Host, level: LevelRef, pos: IVec3) -> Option<Compound> {
    host.block_entity(level, pos.to_array()).and_then(|b| b.data(host))
}

fn write(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, casing: Casing, covered: bool) {
    let Some(be) = host.block_entity(level, pos.to_array()) else { return };
    let mut data = Compound::new();
    data.insert(KEY.into(), tag(casing, covered));
    let _ = be.merge_data(host, data);
    host.block_entity_sync(pos.to_array());
}

/// Корпус сегмента на сервере.
pub(crate) fn casing_at(host: &dyn Host, level: LevelRef, pos: IVec3) -> Casing {
    let s = transport::state_at(host, level, pos);
    let Some(b) = kinetics::parse_belt(&s) else { return Casing::None };
    read(&be_data(host, level, pos).unwrap_or_default(), b.casing).0
}

/// `BeltBlockEntity.setCasingType` (сервер).
pub(crate) fn set_casing(host: &mut dyn ServerHost, dim: &str, level: LevelRef, pos: IVec3, casing: Casing) {
    let s = transport::state_at(&*host, level, pos);
    let Some(b) = kinetics::parse_belt(&s) else { return };
    let (old, covered) = read(&be_data(&*host, level, pos).unwrap_or_default(), b.casing);
    if old == casing && b.casing == (casing != Casing::None) {
        return;
    }
    if old != Casing::None {
        // `levelEvent(PARTICLES_DESTROY_BLOCK, casing block)`.
        let c = crate::plot::seen_center(pos);
        plotsrv::run_logged(
            host,
            &format!(
                "execute in {dim} run particle minecraft:block{{block_state:\"{}\"}} {:.3} {:.3} {:.3} 0.25 0.25 0.25 0 48",
                old.block(),
                c.x,
                c.y,
                c.z
            ),
        );
    }
    let want = casing != Casing::None;
    if b.casing != want {
        create::set_state_pub(host, dim, pos.to_array(), &plotsrv::with_prop(&s, "casing", if want { "true" } else { "false" }));
    }
    write(host, level, pos, casing, covered);
}

/// `BeltBlock.updateCoverProperty`.
pub(crate) fn update_cover(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3) {
    let s = transport::state_at(&*host, level, pos);
    let Some(b) = kinetics::parse_belt(&s) else { return };
    if !b.casing || b.slope != Slope::Horizontal {
        return;
    }
    let (casing, covered) = read(&be_data(&*host, level, pos).unwrap_or_default(), true);
    let now = is_block_covering_belt(&*host, level, pos + IVec3::Y);
    if now != covered {
        write(host, level, pos, casing, now);
    }
}

/// `BeltBlock.isBlockCoveringBelt`.
fn is_block_covering_belt(host: &dyn Host, level: LevelRef, pos: IVec3) -> bool {
    let Some(state) = level.block_state(host, pos.to_array()) else { return false };
    let Some(boxes) = level.block_shape(host, state, pos.to_array(), mod_api::BlockShapeKind::Collision) else { return false };
    if boxes.is_empty() {
        return false;
    }
    let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
    for b in &boxes {
        for i in 0..3 {
            lo[i] = lo[i].min(b[i]);
            hi[i] = hi[i].max(b[i + 3]);
        }
    }
    if hi[0] - lo[0] < 0.5 || hi[2] - lo[2] < 0.5 {
        return false;
    }
    if lo[1] > 0.0 {
        return false;
    }
    let s = host.block_state_string(state).unwrap_or_default();
    let block = kinetics::block_of(&s);
    if block == crate::crushing::CONTROLLER {
        return false;
    }
    if transport::is_funnel(block) && transport::facing_vec(&s) != Some(IVec3::Y) {
        return false;
    }
    if crate::tunnel::is_tunnel(block) {
        return false;
    }
    true
}

/// Над сегментом сменился блок (`BeltBlock.updateShape` с `side == UP`): проверяется из
/// тика сегмента по смене состояния сверху. Свои данные в тике — `nbt` (блок-сущность в
/// тике через хост не читается). Истина — данные изменились.
static ABOVE: std::sync::Mutex<Option<HashMap<(String, IVec3), String>>> = std::sync::Mutex::new(None);

pub(crate) fn tick(host: &mut dyn ServerHost, dim: &str, level: LevelRef, pos: IVec3, state: &str, nbt: &mut Compound) -> bool {
    let above = transport::state_at(&*host, level, pos + IVec3::Y);
    let changed = {
        let mut g = ABOVE.lock().unwrap_or_else(|e| e.into_inner());
        let m = g.get_or_insert_with(HashMap::new);
        if m.len() > 65536 {
            m.clear();
        }
        m.insert((dim.to_owned(), pos), above.clone()).as_deref() != Some(above.as_str())
    };
    if !changed {
        return false;
    }
    let Some(b) = kinetics::parse_belt(state) else { return false };
    if !b.casing || b.slope != Slope::Horizontal {
        return false;
    }
    let (casing, covered) = read(nbt, true);
    let now = is_block_covering_belt(&*host, level, pos + IVec3::Y);
    if now == covered && nbt.contains_key(&KEY.into()) {
        return false;
    }
    nbt.insert(KEY.into(), tag(casing, now));
    host.block_entity_sync(pos.to_array());
    true
}

/// ПКМ корпусом по ремню (`BeltBlock.useItemOn`): ставит корпус, корпус не тратится.
pub(crate) fn click(host: &mut dyn ServerHost, dim: &str, level: LevelRef, pos: IVec3, casing: Casing) {
    set_casing(host, dim, level, pos, casing);
    update_cover(host, level, pos);
    // `SoundType.WOOD`: place, громкость (1 + 1) / 2, высота 1 × 0.8.
    let at = pos.as_dvec3() + 0.5;
    let _ = level.play_sound(host, "minecraft:block.wood.place", at.to_array(), mod_api::SoundSource::Blocks, 1.0, 0.8);
}

/// Берёт ли ремень этот предмет в руке (для предсказания клика на клиенте).
pub(crate) fn takes(state: &str, held: &str, sneaking: bool) -> bool {
    !sneaking && kinetics::parse_belt(state).is_some() && Casing::of_item(held).is_some()
}

// ───────────────────────── отрисовка ─────────────────────────

const SHIFT_FROM: &str = "create:block/belt/brass_belt_casing";
const SHIFT_TO: &str = "create:block/belt/andesite_belt_casing";

pub const MODELS: [&str; 16] = [
    "create:block/belt_casing/horizontal_start",
    "create:block/belt_casing/horizontal_middle",
    "create:block/belt_casing/horizontal_end",
    "create:block/belt_casing/horizontal_pulley",
    "create:block/belt_casing/diagonal_start",
    "create:block/belt_casing/diagonal_middle",
    "create:block/belt_casing/diagonal_end",
    "create:block/belt_casing/diagonal_pulley",
    "create:block/belt_casing/sideways_start",
    "create:block/belt_casing/sideways_middle",
    "create:block/belt_casing/sideways_end",
    "create:block/belt_casing/sideways_pulley",
    "create:block/belt_cover/andesite_belt_cover_x",
    "create:block/belt_cover/andesite_belt_cover_z",
    "create:block/belt_cover/brass_belt_cover_x",
    "create:block/belt_cover/brass_belt_cover_z",
];

/// `BeltGenerator` при `casing=true`: модель `belt_casing/*` и повороты блокстейта (x, y).
fn casing_model(b: &Belt) -> (String, (i32, i32)) {
    let negative = matches!(b.facing, 0 | 3);
    let vertical = b.slope == Slope::Vertical;
    let sideways = b.slope == Slope::Sideways;
    let downward = b.slope == Slope::Downward;
    let diagonal = b.slope == Slope::Upward || downward;
    let x = if vertical {
        90
    } else if sideways && negative {
        180
    } else {
        0
    };
    let hangle = match b.facing {
        2 => 0,
        1 => 90,
        0 => 180,
        _ => 270,
    };
    let y = (hangle + if b.slope == Slope::Upward { 180 } else { 0 } + if vertical { 90 } else { 0 }) % 360;
    let mut part = b.part;
    if (vertical && negative || downward || sideways && negative) && part != Part::Middle && part != Part::Pulley {
        part = if part == Part::End { Part::Start } else { Part::End };
    }
    let slope = if diagonal {
        "diagonal"
    } else if vertical || sideways {
        "sideways"
    } else {
        "horizontal"
    };
    let part = match part {
        Part::Start => "start",
        Part::Middle => "middle",
        Part::End => "end",
        Part::Pulley => "pulley",
    };
    (format!("create:block/belt_casing/{slope}_{part}"), (x, y))
}

/// `BeltModel`: корпус (андезит — подмена спрайта) и крышка.
pub(crate) fn render(draw: &mut dyn mod_api::BlockEntityDrawContext, b: &Belt, nbt: &Compound) {
    if !b.casing {
        return;
    }
    let (casing, covered) = read(nbt, true);
    if casing == Casing::None {
        return;
    }
    let andesite = casing == Casing::Andesite;
    let shift = || andesite.then(|| mod_api::TerrainUvShift::new(SHIFT_FROM, SHIFT_TO, [1.0, 1.0], [0.0, 0.0]));
    let (model, rot) = casing_model(b);
    create::draw_model(draw, &model, &kinetics::turn_steps(rot), shift());
    if covered {
        let along_x = matches!(b.facing, 1 | 3);
        let m = match (andesite, along_x) {
            (true, true) => MODELS[12],
            (true, false) => MODELS[13],
            (false, true) => MODELS[14],
            (false, false) => MODELS[15],
        };
        create::draw_model(draw, m, &[], shift());
    }
}
