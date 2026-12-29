//! Движущиеся постройки: как блок держится при сборке и что делает на ходу.

use super::{State, Table, vec_of};
use crate::kinetics::block_of;
use crate::{plot, transport};
use mod_api::{Direction, ItemStack, LevelRef, ServerHost};
use rapier3d_f64::glamx::{DVec3, IVec3};
use std::collections::{HashMap, HashSet};
use std::sync::{LazyLock, Mutex};

type SideTest = Box<dyn Fn(&State<'_>, Direction) -> bool + Send + Sync>;

/// Как блок ведёт себя, когда постройку собирают (`BlockMovementChecks`). Без записи он
/// обычный: держит соседей на клее и едет вместе со всеми.
#[derive(Default)]
pub struct BlockRules {
    brittle: bool,
    immovable: bool,
    attached: Option<SideTest>,
    supports: Option<SideTest>,
    girder: bool,
    pulls: bool,
}

impl BlockRules {
    pub fn new() -> BlockRules {
        BlockRules::default()
    }

    /// Держится за соседа, как факел: снимается раньше опоры и ставится после неё.
    pub fn brittle(mut self) -> BlockRules {
        self.brittle = true;
        self
    }

    /// Постройка с таким блоком не собирается.
    pub fn immovable(mut self) -> BlockRules {
        self.immovable = true;
        self
    }

    /// Блок сам прикреплён к соседу с этой стороны, даже без клея.
    pub fn attached_to(mut self, test: impl Fn(&State<'_>, Direction) -> bool + Send + Sync + 'static) -> BlockRules {
        self.attached = Some(Box::new(test));
        self
    }

    /// The block it is attached to (`attached_to`) also comes along when this one is taken first.
    pub fn takes_support(mut self) -> BlockRules {
        self.pulls = true;
        self
    }

    /// Держит ли блок соседа с этой стороны; без этого правила — все стороны, у хрупкого — ни
    /// одной.
    pub fn supports(mut self, test: impl Fn(&State<'_>, Direction) -> bool + Send + Sync + 'static) -> BlockRules {
        self.supports = Some(Box::new(test));
        self
    }

    /// Металлическая балка Create тянет к блоку крепление, как к жёлобу.
    pub fn girder(mut self) -> BlockRules {
        self.girder = true;
        self
    }

    pub fn register(self, block: &str) {
        RULES.set(block, self);
    }
}

static RULES: Table<BlockRules> = Table::new();

pub(crate) fn brittle(block: &str) -> Option<bool> {
    RULES.get(block).map(|r| r.brittle)
}

pub(crate) fn immovable(block: &str) -> bool {
    RULES.get(block).is_some_and(|r| r.immovable)
}

pub(crate) fn girder(block: &str) -> bool {
    RULES.get(block).is_some_and(|r| r.girder)
}

pub(crate) fn attached(state: &str, d: IVec3) -> Option<bool> {
    let test = RULES.get(block_of(state))?.attached.as_ref()?;
    Some(test(&State::new(state), transport::dir_of(d)?))
}

/// `takes_support`: does this block bring its neighbour on side `d` along?
pub(crate) fn pulls(state: &str, d: IVec3) -> bool {
    RULES.get(block_of(state)).is_some_and(|r| r.pulls) && attached(state, d) == Some(true)
}

pub(crate) fn supports(state: &str, d: IVec3) -> Option<bool> {
    let test = RULES.get(block_of(state))?.supports.as_ref()?;
    Some(test(&State::new(state), transport::dir_of(d)?))
}

// ───────────────────────── рабочие блоки ─────────────────────────

/// Блок, который что-то делает на движущейся постройке (`MovementBehaviour`).
pub trait Actor: Send + Sync {
    /// Рабочая точка — в стольких блоках от середины блока в сторону `facing`.
    fn reach(&self, state: &State<'_>) -> f64 {
        let _ = state;
        0.0
    }

    /// Рабочая точка вошла в новую клетку мира `cell`.
    fn visit(&self, host: &mut dyn ServerHost, actor: &mut ActorContext<'_>, cell: [i32; 3]) {
        let _ = (host, actor, cell);
    }

    /// Каждый тик.
    fn tick(&self, host: &mut dyn ServerHost, actor: &mut ActorContext<'_>) {
        let _ = (host, actor);
    }

    /// Блок только что выключили панелью управления (`onDisabledByControls`): `tick` дальше не зовётся.
    fn disabled(&self, host: &mut dyn ServerHost, actor: &mut ActorContext<'_>) {
        let _ = (host, actor);
    }
}

/// Рабочий блок сейчас.
pub struct ActorContext<'a> {
    pub level: LevelRef,
    pub state: State<'a>,
    /// Номер постройки: свой у каждой, до разборки не меняется.
    pub contraption: u64,
    /// Клетка блока на скрытом участке: по ней доступны его состояние и блок-сущность.
    pub pos: [i32; 3],
    /// Рабочая точка в мире.
    pub point: [f64; 3],
    /// Куда смотрит `facing` блока в мире (единичный вектор).
    pub facing: [f64; 3],
    /// Перемещение рабочей точки за тик, в блоках.
    pub motion: [f64; 3],
    /// Поезд стоит на станции или кабина лифта — на этаже: там сами открываются двери Create.
    pub at_stop: bool,
    stall: bool,
    cells: &'a [IVec3],
    carts: &'a [u128],
}

impl ActorContext<'_> {
    /// Задержать постройку на этот тик, как бур, пока он ломает блок.
    pub fn stall(&mut self) {
        self.stall = true;
    }

    /// Положить предмет в хранилища постройки; не влезло — выбросить у рабочей точки.
    pub fn store(&self, host: &mut dyn ServerHost, stack: ItemStack) {
        transport::store_with_carts(host, self.level, self.cells, self.carts, DVec3::from_array(self.point), vec![stack]);
    }

    /// Сломать блок мира, добычу — в хранилища постройки.
    pub fn break_block(&self, host: &mut dyn ServerHost, pos: [i32; 3], tool: Option<&ItemStack>) {
        transport::break_into(host, self.level, self.cells, self.carts, IVec3::from_array(pos), tool);
    }

    /// Взять из хранилищ постройки до `max` штук первого подходящего предмета.
    pub fn take(&self, host: &mut dyn ServerHost, max: u32, wanted: impl Fn(&dyn ServerHost, &ItemStack) -> bool) -> Option<ItemStack> {
        self.cells.iter().find_map(|c| transport::extract_at(host, self.level, *c, None, max, &wanted))
    }
}

static ACTORS: Table<Box<dyn Actor>> = Table::new();

/// Блок `block` работает на постройках. Выключатель панели управления действует и на него.
pub fn actor(block: &str, actor: impl Actor + 'static) {
    ACTORS.set(block, Box::new(actor));
}

/// Последняя клетка и точка каждого рабочего блока.
static LAST: LazyLock<Mutex<HashMap<(String, u64, IVec3), (IVec3, DVec3)>>> = LazyLock::new(Default::default);

pub(crate) fn clear() {
    LAST.lock().unwrap_or_else(|e| e.into_inner()).clear();
}

/// Тик рабочих блоков аддонов. Ответ — постройки, которые они задержали.
pub(crate) fn server_tick(host: &mut dyn ServerHost, world: &crate::LevelWorld, dim: &str, level: LevelRef) -> HashSet<u64> {
    let mut stalled = HashSet::new();
    if ACTORS.is_empty() {
        return stalled;
    }
    let mut seen = HashSet::new();
    for (&id, sub) in &world.subs {
        let (Some(base), true) = (sub.plot, sub.plot_ready) else { continue };
        if crate::cart::actors_paused(sub) {
            continue;
        }
        let mut storage = None;
        let mut stop = None;
        for v in &sub.visuals {
            let Some(state) = host.block_state_string(v.state) else { continue };
            let block = block_of(&state);
            let Some(actor) = ACTORS.get(block) else { continue };
            let cell = base + v.local;
            debug_assert!(plot::in_area(cell.x, cell.z));
            let Some(pose) = world.scene.pose(id) else { continue };
            let key = (dim.to_owned(), id, v.local);
            seen.insert(key.clone());
            let enabled = crate::controls::actor_enabled(dim, cell, block);
            if !enabled && LAST.lock().unwrap_or_else(|e| e.into_inner()).remove(&key).is_none() {
                continue;
            }
            let view = State::new(&state);
            let facing = pose.rotation * vec_of(view.facing().unwrap_or(Direction::North)).as_dvec3();
            let point = pose.to_world(v.local.as_dvec3() + 0.5) + facing * actor.reach(&view);
            let at = point.floor().as_ivec3();
            let before = if enabled { LAST.lock().unwrap_or_else(|e| e.into_inner()).insert(key, (at, point)) } else { None };
            let motion = before.map_or(DVec3::ZERO, |(_, p)| point - p);
            let (cells, carts) = storage.get_or_insert_with(|| (transport::storage_cells(&*host, world, id), crate::cart::cargo_bearers(host, level, dim, world, id)));
            let mut cx = ActorContext {
                level,
                state: view,
                contraption: id,
                pos: cell.to_array(),
                point: point.to_array(),
                facing: facing.to_array(),
                motion: motion.to_array(),
                at_stop: *stop.get_or_insert_with(|| crate::railway::train::doors::at_stop(dim, world, id, sub)),
                stall: false,
                cells,
                carts,
            };
            if !enabled {
                actor.disabled(host, &mut cx);
                continue;
            }
            if before.is_none_or(|(c, _)| c != at) {
                actor.visit(host, &mut cx, at.to_array());
            }
            actor.tick(host, &mut cx);
            if cx.stall {
                stalled.insert(id);
            }
        }
    }
    LAST.lock().unwrap_or_else(|e| e.into_inner()).retain(|k, _| k.0 != dim || seen.contains(k));
    stalled
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules_answer_only_for_declared_blocks() {
        BlockRules::new().brittle().attached_to(|s, d| s.facing() == Some(d)).register("apitest:lamp");
        BlockRules::new().immovable().supports(|_, d| d == Direction::Up).register("apitest:anchor");
        assert_eq!((brittle("apitest:lamp"), brittle("apitest:none")), (Some(true), None));
        assert_eq!(attached("apitest:lamp[facing=up]", IVec3::Y), Some(true));
        assert!(crate::contraption::brittle("apitest:lamp[facing=up]"));
        assert!(crate::contraption::attached_towards("apitest:lamp[facing=up]", IVec3::Y));
        assert!(!crate::contraption::attached_towards("apitest:lamp[facing=up]", IVec3::X));
        assert!(crate::contraption::not_supportive("apitest:lamp[facing=up]", IVec3::X));
        assert!(immovable("apitest:anchor") && !crate::contraption::not_supportive("apitest:anchor", IVec3::Y));
        assert!(crate::contraption::not_supportive("apitest:anchor", IVec3::X));
        BlockRules::new().attached_to(|s, d| s.facing() == Some(d)).takes_support().register("apitest:hook");
        assert!(pulls("apitest:hook[facing=up]", IVec3::Y) && !pulls("apitest:hook[facing=up]", IVec3::X));
        assert!(!pulls("apitest:lamp[facing=up]", IVec3::Y));
    }
}
