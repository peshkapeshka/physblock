//! Металлические леса Create: андезитовые, латунные и медные.
//!
//! Перенесено из Create 6.0.10 (MIT): `content/decoration/MetalScaffoldingBlock` (пустой `tick`,
//! `canSurvive` всегда, правило `BOTTOM` из `updateShape`), формы `AllShapes.SCAFFOLD_HALF` и
//! `SCAFFOLD_FULL` (в `data/create/horizon/block/*_scaffolding.json`), регистрация
//! `BuilderTransformers.scaffold` (звук меди, кирка, тег `climbable`, резка 1 → 2).
//!
//! Остальное — ванильные леса: шаблон `minecraft:scaffolding` даёт `distance`, `bottom` при
//! установке, удлинение лесов предметом (`ScaffoldingBlockItem`, у Create — то же
//! `MetalScaffoldingBlockItem`) и столкновения «стоять сверху / спускаться сквозь».
//!
//! Удлинение предметом — перенос `MetalScaffoldingBlockItem.updatePlacementContext`: Horizon
//! узнаёт `ScaffoldingBlockItem` только у ванильных привязок предметов, у блочного предмета мода
//! его нет, поэтому клик лесами по тем же лесам обрабатывает `use_item_on` (и `clicks.rs`).
//!
//! Ограничения Horizon:
//! * `updateShape` получает хост без `isFaceSturdy`, поэтому `BOTTOM` по правилу Create
//!   пересчитывается из тика уровня (`block_changed` ставит клетку в очередь): на один тик
//!   позже, чем в Create;
//! * у формы выделения нет контекста «держит в руке леса» (Create тогда даёт целый блок) —
//!   выделение всегда `SCAFFOLD_FULL`;
//! * связанных текстур (`MetalScaffoldingCTBehaviour`) в Horizon нет.

use crate::kinetics::block_of;
use rapier3d_f64::glamx::IVec3;
use mod_api::HostBlockStates;
use mod_api::{BlockUpdateFlags, Flow, Host, InteractionResult, LevelHost, LevelRef, PlayerRef, ServerHost, Text};
use std::sync::Mutex;

pub(crate) const IDS: [&str; 3] = [
    "create:andesite_scaffolding",
    "create:brass_scaffolding",
    "create:copper_scaffolding",
];

pub(crate) fn is_scaffold(block: &str) -> bool {
    IDS.contains(&block)
}

struct Scaffold;

#[mod_api::horizon_part]
impl mod_api::BlockPart for Scaffold {
    /// `MetalScaffoldingBlock.tick` пуст: металлические леса не падают и не рассыпаются.
    fn tick_block(&self, _level: &mut dyn mod_api::LevelWriteHost, _e: &mut mod_api::TickBlockEvent) -> Flow {
        Flow::Cancel
    }

    /// Клик лесами по тем же лесам: поставить в конце ряда (`updatePlacementContext`).
    fn use_item_on(&self, h: &mut dyn ServerHost, e: &mut mod_api::UseItemOnEvent<'_>) -> Option<InteractionResult> {
        let click = e.click;
        let stack = click.stack?;
        let held = stack.item().id(&*h).to_string();
        let s = h.block_state_string(e.state)?;
        if block_of(&s) != held {
            return None;
        }
        let p = h.player(click.player)?;
        let l = p.entity().level(&*h)?;
        let pos = IVec3::from_array(click.pos);
        let shift = p.entity().is_shift_key_down(&*h)?;
        let target = match target(&*h, p, l, pos, &held, IVec3::from_array(click.hit.face), click.hit.inside, shift) {
            Target::Place(q) => q,
            Target::TooHigh(top) => {
                let mut style = mod_api::text::TextStyle::default();
                style.color = Some("red".into());
                let t = Text::translate("build.tooHigh".to_owned(), vec![Text::literal((top - 1).to_string())]).with_style(style);
                let _ = p.action_bar(h, t);
                return Some(InteractionResult::Fail);
            }
            Target::None => return Some(InteractionResult::Fail),
        };
        let face = crate::decor::block_face(target - pos);
        if p.may_use_item_at(&*h, target.to_array(), face, stack) != Some(true) {
            return Some(InteractionResult::Fail);
        }
        let wet = l.fluid_state(&*h, target.to_array()).is_some_and(|f| f.fluid.id(&*h).as_str() == "minecraft:water");
        let distance = distance(&*h, l, target);
        let below = l.block_state(&*h, (target - IVec3::Y).to_array()).and_then(|b| h.block_state_string(b)).unwrap_or_default();
        // `ScaffoldingBlock.isBottom` с `this` — эти же леса.
        let bottom = distance > 0 && block_of(&below) != held;
        let st = h.block_state_id(&format!("{held}[bottom={bottom},distance={distance},waterlogged={wet}]"))?;
        if l.set_block(h, target.to_array(), st, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS).ok() != Some(true) {
            return Some(InteractionResult::Fail);
        }
        if !p.is_creative(&*h)? {
            let _ = mod_api::LivingRef::new(p.entity()).set_hand_item(h, click.hand, stack.clone().shrink(1));
        }
        let at = (target.as_dvec3() + 0.5).to_array();
        let _ = l.play_sound(h, "minecraft:block.copper.place", at, mod_api::SoundSource::Blocks, 1.0, 0.8);
        let _ = l.game_event(h, "minecraft:block_place", at, mod_api::GameEventContext { source_entity: Some(p.entity()), affected_state: Some(st) });
        Some(InteractionResult::SuccessServer)
    }

    /// `canSurvive` → `true`.
    fn can_survive(&self, _level: &dyn LevelHost, _e: &mut mod_api::CanSurviveEvent) -> Option<bool> {
        Some(true)
    }
}

enum Target {
    Place(IVec3),
    TooHigh(i32),
    None,
}

/// `Direction.fromYRot`: юг, запад, север, восток.
fn horizontal(yaw: f32) -> IVec3 {
    match ((yaw / 90.0 + 0.5).floor() as i32) & 3 {
        0 => IVec3::Z,
        1 => IVec3::NEG_X,
        2 => IVec3::NEG_Z,
        _ => IVec3::X,
    }
}

/// `MetalScaffoldingBlockItem.updatePlacementContext`: куда встанут леса при клике по лесам.
fn target(h: &dyn Host, p: PlayerRef, l: LevelRef, pos: IVec3, held: &str, face: IVec3, inside: bool, shift: bool) -> Target {
    let dir = if shift {
        if inside { -face } else { face }
    } else if face == IVec3::Y {
        match p.entity().rotation(h) {
            Some(r) => horizontal(r[0]),
            None => return Target::None,
        }
    } else {
        IVec3::Y
    };
    let mut q = pos + dir;
    let mut i = 0;
    while i < 7 {
        if l.in_world_bounds(h, q.to_array()) != Some(true) {
            return match l.height(h) {
                Some((min, height)) if q.y >= min + height => Target::TooHigh(min + height),
                _ => Target::None,
            };
        }
        let Some(st) = l.block_state(h, q.to_array()) else { return Target::None };
        let Some(name) = h.block_state_string(st) else { return Target::None };
        if block_of(&name) != held {
            return if h.block_states().replaceable(st) == Some(true) { Target::Place(q) } else { Target::None };
        }
        q += dir;
        if dir.y == 0 {
            i += 1;
        }
    }
    Target::None
}

/// `ScaffoldingBlock.getDistance` (считает только ванильные леса, как в игре).
fn distance(h: &dyn Host, l: LevelRef, pos: IVec3) -> i32 {
    let read = |q: IVec3| l.block_state(h, q.to_array()).and_then(|b| h.block_state_string(b)).unwrap_or_default();
    let dist = |s: &str| crate::kinetics::prop(s, "distance").and_then(|d| d.parse::<i32>().ok()).unwrap_or(7);
    let below = read(pos - IVec3::Y);
    let mut d = 7;
    if block_of(&below) == "minecraft:scaffolding" {
        d = dist(&below);
    } else if l.block_face_sturdy(h, (pos - IVec3::Y).to_array(), mod_api::BlockFace::Up, mod_api::SupportType::Full) == Some(true) {
        return 0;
    }
    for side in [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z] {
        let n = read(pos + side);
        if block_of(&n) == "minecraft:scaffolding" {
            d = d.min(dist(&n) + 1);
            if d == 1 {
                break;
            }
        }
    }
    d
}

/// Клиент (`clicks.rs`): клик лесами по тем же лесам забирает сервер.
pub(crate) fn takes(state: &str, held: &str) -> bool {
    is_scaffold(block_of(state)) && block_of(state) == held
}

pub(crate) fn register(r: &mut dyn mod_api::Registrar) {
    for id in IDS {
        let key = r.block_key(id);
        r.block_part(key, Scaffold);
    }
}

/// Клетки, где надо пересчитать `BOTTOM`: сами леса и леса над изменившимся блоком.
static RECHECK: Mutex<Vec<(String, IVec3)>> = Mutex::new(Vec::new());

/// Из глобального `block_changed`: поставить в очередь леса в `pos` и над ним.
pub(crate) fn changed(level: &dyn LevelHost, event: &mod_api::BlockChangedEvent) {
    let pos = IVec3::new(event.pos.x, event.pos.y, event.pos.z);
    let dim = event.dimension.key().id();
    let at = |p: IVec3| level.block_state(p.to_array()).and_then(|s| level.state_string(s));
    let mut q = RECHECK.lock().unwrap_or_else(|e| e.into_inner());
    for p in [pos, pos + IVec3::Y] {
        if at(p).is_some_and(|s| is_scaffold(block_of(&s))) && !q.iter().any(|(d, x)| *x == p && d.as_str() == dim) {
            q.push((dim.to_owned(), p));
        }
    }
}

/// `MetalScaffoldingBlock.updateShape` для грани снизу: `BOTTOM` — когда под лесами не эти же
/// леса и верх нижнего блока не прочный.
pub(crate) fn server_tick(host: &mut dyn ServerHost, dim: &str, level: LevelRef) {
    let todo: Vec<IVec3> = {
        let mut q = RECHECK.lock().unwrap_or_else(|e| e.into_inner());
        let (mine, rest): (Vec<_>, Vec<_>) = q.drain(..).partition(|(d, _)| d == dim);
        *q = rest;
        mine.into_iter().map(|(_, p)| p).collect()
    };
    for pos in todo {
        let Some(s) = level.block_state(&*host, pos.to_array()).and_then(|b| host.block_state_string(b)) else { continue };
        let block = block_of(&s);
        if !is_scaffold(block) {
            continue;
        }
        let below = pos - IVec3::Y;
        let below_state = level.block_state(&*host, below.to_array()).and_then(|b| host.block_state_string(b)).unwrap_or_default();
        let bottom = block_of(&below_state) != block
            && level.block_face_sturdy(&*host, below.to_array(), mod_api::BlockFace::Up, mod_api::SupportType::Full) != Some(true);
        let want = if bottom { "true" } else { "false" };
        if crate::kinetics::prop(&s, "bottom") == Some(want) {
            continue;
        }
        let new = crate::plotsrv::with_prop(&s, "bottom", want);
        if let Some(st) = host.block_state_id(&new) {
            let _ = level.set_block(host, pos.to_array(), st, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS);
        }
    }
}

pub(crate) fn clear() {
    RECHECK.lock().unwrap_or_else(|e| e.into_inner()).clear();
}
