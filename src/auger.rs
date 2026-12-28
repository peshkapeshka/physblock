//! Create Simulated (MIT) — AugerShaftBlock, AugerCogBlock, AugerShaftBlockEntity, AugerDistributor,
//! AugerShaftRenderer. Шнек: гонит предметы вдоль вала и собирает добычу буров, пил и жаток,
//! стоящих за ним.
use super::*;
use crate::api::kinetics::{Cog, KineticBlock, Part, attach, client_speed, preferred_axis, speed};
use crate::api::{Axis, State, vec_of};
use crate::kinetics as net;
use mod_api::{BlockEntityPart, BlockPart, Compound, HostTransaction, InteractionResult, ItemResource, ItemStack, Registrar, ResourceHandler, Tag, Transaction};
use std::sync::Mutex;

pub(crate) const SHAFT: &str = "simulated:auger_shaft";
pub(crate) const COG: &str = "simulated:auger_cog";
const IRON: &str = "create:industrial_iron_block";
const PARTS: &str = "simulated:block/auger_shaft/";
/// `MAX_AUGER_SPEED_TICKS`: при 256 об/мин.
const FASTEST: f32 = 8.0;
/// `AugerActorInventory`: ячейки 1–8 — добыча, 0 — что едет.
const LOOT: std::ops::Range<usize> = 1..9;

pub(crate) fn is_auger(block: &str) -> bool {
    matches!(block, SHAFT | COG)
}

/// Модель для призрака установки (`PoleHelper`).
pub(crate) fn ghost(block: &str) -> Option<&'static str> {
    match block {
        SHAFT => Some("simulated:block/auger_shaft/axis_y"),
        COG => Some("simulated:block/auger_shaft/cog_axis_y"),
        _ => None,
    }
}

pub(crate) fn register(r: &mut dyn Registrar) {
    for part in ["redstone_top_on", "redstone_top_off", "axis_y", "cog_axis_y"] {
        crate::api::draw::load_model(&format!("{PARTS}{part}"));
    }
    KineticBlock::new(SHAFT).stress_impact(0.5).hide_shafts().part(Part::along_axis("create:block/shaft")).define();
    KineticBlock::new(COG)
        .stress_impact(0.5)
        .cog(Cog::Small)
        .hide_shafts()
        .part(Part::along_axis("create:block/shaft"))
        .part(Part::along_axis("simulated:block/auger_shaft/cog").cog_phase())
        .define();
    for id in [SHAFT, COG] {
        let key = r.block_key(id);
        r.block_container(&key, mod_api::ModContainer { slots: LOOT.end as _, faces: std::array::from_fn(|_| vec![]), inputs: vec![], outputs: vec![], menu: None });
        crate::api::goggles::after(id, goggles);
        crate::api::wrench::on_use(id, |host, u| wrenched(host, u.level, IVec3::from_array(u.pos), &u.state));
    }
    // У шестерни и с торцов предметы не взять и не положить.
    let key = r.block_key(SHAFT);
    r.block_capability_before_game(&mod_api::ITEMS, &key, |host, side, _, be| {
        let state = transport::state_at(&*host, side.level, IVec3::from_array(side.pos));
        let axis = State::new(&state).axis()?;
        (Axis::of(side.side?) != axis).then_some(Box::new(Slot(be?)) as Box<dyn ResourceHandler<ItemResource>>)
    });
    // Общий тип: ключ превращает вал в шестерню и обратно, груз остаётся.
    let ty = r.block_entity_type(SHAFT).blocks(&[SHAFT, COG]).build();
    attach(r, &ty);
    if let Err(e) = r.block_entity_part(&ty, Auger) {
        eprintln!("physblock: auger not registered: {e:?}");
    }
}

// ───────────────────────── ячейки ─────────────────────────

fn slot(host: &dyn Host, be: mod_api::BlockEntityRef, i: usize) -> Option<ItemStack> {
    be.item_slot(host, i as u32).ok().flatten().filter(|s| s.count() > 0)
}

fn most(host: &dyn Host, s: &ItemStack) -> u32 {
    host.max_stack_size(s.item()).unwrap_or(64).clamp(1, 64)
}

/// Сколько из `count` влезет к `have` и что тогда лежит в ячейке.
fn fill(host: &dyn Host, have: Option<ItemStack>, stack: &ItemStack, count: u32) -> Option<(u32, ItemStack)> {
    if have.as_ref().is_some_and(|h| !(h.same_item(stack) && h.same_components(stack))) {
        return None;
    }
    let old = have.map_or(0, |h| h.count());
    let n = count.min(most(host, stack).saturating_sub(old));
    let mut full = stack.clone();
    (n > 0 && full.set_count(old + n).is_ok()).then_some((n, full))
}

/// Вал с боков: одна ячейка.
struct Slot(mod_api::BlockEntityRef);

impl ResourceHandler<ItemResource> for Slot {
    fn size(&self, _: &mut dyn ServerHost) -> usize {
        1
    }
    fn resource(&self, host: &mut dyn ServerHost, _: usize) -> Option<ItemResource> {
        slot(&*host, self.0, 0).map(|s| ItemResource::of(&s))
    }
    fn amount(&self, host: &mut dyn ServerHost, _: usize) -> u32 {
        slot(&*host, self.0, 0).map_or(0, |s| s.count())
    }
    fn capacity(&self, host: &mut dyn ServerHost, _: usize, resource: &ItemResource) -> u32 {
        host.max_stack_size(resource.item()).unwrap_or(64).min(64)
    }
    fn insert(&self, host: &mut dyn ServerHost, tx: &Transaction, _: usize, resource: &ItemResource, amount: u32) -> u32 {
        let have = slot(&*host, self.0, 0);
        let Some((n, full)) = fill(&*host, have, resource.as_stack(), amount) else { return 0 };
        if self.0.set_item_slot(host, tx, 0, Some(full)) == Ok(true) { n } else { 0 }
    }
    fn extract(&self, host: &mut dyn ServerHost, tx: &Transaction, _: usize, resource: &ItemResource, amount: u32) -> u32 {
        let Some(have) = slot(&*host, self.0, 0).filter(|s| resource.matches(s)) else { return 0 };
        let n = amount.min(have.count());
        if n > 0 && self.0.set_item_slot(host, tx, 0, have.shrink(n)) == Ok(true) { n } else { 0 }
    }
}

// ───────────────────────── добыча ─────────────────────────

/// `AugerDistributor`: чьи блоки ломают и кому по очереди достаётся добыча.
#[derive(Default)]
struct Group {
    receivers: Vec<IVec3>,
    harvesters: Vec<IVec3>,
    next: usize,
}

static GROUPS: Mutex<Option<HashMap<String, Vec<Group>>>> = Mutex::new(None);
/// Кто сейчас ломает блок (`BlockHarvester.depositItemStack`).
static BREAKING: Mutex<Option<(String, IVec3)>> = Mutex::new(None);

fn groups<R>(dim: &str, f: impl FnOnce(&mut Vec<Group>) -> R) -> R {
    let mut g = GROUPS.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(HashMap::new).entry(dim.to_owned()).or_default())
}

pub(crate) fn clear_server() {
    *GROUPS.lock().unwrap_or_else(|e| e.into_inner()) = None;
    *BREAKING.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// Пока жив — добыча достаётся шнекам за инструментом.
pub(crate) struct Breaking;

impl Drop for Breaking {
    fn drop(&mut self) {
        *BREAKING.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

/// Инструмент `pos` ломает блок. None — шнеков за ним нет.
pub(crate) fn breaking(dim: &str, pos: IVec3) -> Option<Breaking> {
    let ours = groups(dim, |all| all.iter().any(|g| !g.receivers.is_empty() && g.harvesters.contains(&pos)));
    ours.then(|| {
        *BREAKING.lock().unwrap_or_else(|e| e.into_inner()) = Some((dim.to_owned(), pos));
        Breaking
    })
}

pub(crate) fn collecting() -> bool {
    BREAKING.lock().unwrap_or_else(|e| e.into_inner()).is_some()
}

/// Отдать добычу шнекам; возвращает то, что не влезло.
pub(crate) fn deposit(host: &mut dyn ServerHost, level: LevelRef, stacks: Vec<ItemStack>) -> Vec<ItemStack> {
    let Some((dim, from)) = BREAKING.lock().unwrap_or_else(|e| e.into_inner()).clone() else { return stacks };
    stacks.into_iter().filter_map(|s| distribute(host, &dim, level, from, s)).collect()
}

/// `distributeItem`: первый работающий шнек, который взял хоть что-то.
fn distribute(host: &mut dyn ServerHost, dim: &str, level: LevelRef, from: IVec3, stack: ItemStack) -> Option<ItemStack> {
    let alive = |p: &IVec3| is_auger(net::block_of(&transport::state_at(&*host, level, *p)));
    let (receivers, start) = groups(dim, |all| {
        let g = all.iter_mut().find(|g| g.harvesters.contains(&from))?;
        g.receivers.retain(alive);
        g.next = g.next.checked_rem(g.receivers.len()).unwrap_or(0);
        Some((g.receivers.clone(), g.next))
    })?.into();
    let mut rest = Some(stack);
    let count = receivers.len();
    for i in 0..count {
        let at = (start + i) % count;
        groups(dim, |all| {
            if let Some(g) = all.iter_mut().find(|g| g.harvesters.contains(&from)) {
                g.next = (at + 1) % count;
            }
        });
        let p: IVec3 = receivers[at];
        if crate::api::kinetics::speed_in(dim, p.to_array()) == 0.0 {
            continue;
        }
        let Some(s) = rest.take() else { break };
        let before = s.count();
        rest = receive(host, level, p, s);
        if rest.as_ref().is_none_or(|r| r.count() < before) {
            break;
        }
    }
    rest
}

/// `insertGeneral`: сначала к таким же, потом в пустые.
fn receive(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, stack: ItemStack) -> Option<ItemStack> {
    let Some(be) = host.block_entity(level, pos.to_array()) else { return Some(stack) };
    let mut left = stack.count();
    for empty in [false, true] {
        for i in LOOT {
            let have = slot(&*host, be, i);
            if left == 0 || have.is_none() != empty {
                continue;
            }
            let Some((n, full)) = fill(&*host, have, &stack, left) else { continue };
            if host.transaction(|h, tx| be.set_item_slot(h, tx, i as u32, Some(full)).map_err(|_| ())).unwrap_or(false) {
                left -= n;
            }
        }
    }
    let taken = stack.count() - left;
    if taken == 0 { Some(stack) } else { stack.shrink(taken) }
}

fn harvester(state: &str) -> bool {
    matches!(net::block_of(state), "create:mechanical_drill" | "create:mechanical_saw" | "create:mechanical_harvester")
}

/// Плоскость вокруг оси: по ней соседние инструменты связаны.
fn around(axis: usize) -> impl Iterator<Item = IVec3> {
    [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z].into_iter().filter(move |d| d[axis] == 0)
}

/// `refreshActors` и `gatherAndAssociateHarvesters`. `machine` — у клетки есть блок-сущность,
/// `tool` — это бур, пила или жатка.
fn refresh(all: &mut Vec<Group>, pos: IVec3, back: IVec3, machine: &dyn Fn(IVec3) -> bool, tool: &dyn Fn(IVec3) -> bool) {
    if !machine(back) {
        return;
    }
    if tool(back) {
        for g in all.iter_mut() {
            g.receivers.retain(|p| *p != pos);
        }
        match all.iter_mut().find(|g| g.harvesters.contains(&back)) {
            Some(g) => g.receivers.push(pos),
            None => all.push(Group { receivers: vec![pos], ..Group::default() }),
        }
    }
    let Some(own) = all.iter().position(|g| g.receivers.contains(&pos)) else { return };
    let (d, mut seen, mut queue, mut tools) = (back - pos, HashSet::new(), std::collections::VecDeque::from([back]), Vec::new());
    let axis = net::axis_sign(d).0;
    while let Some(p) = queue.pop_front() {
        // Предел — от бесконечных стен механизмов.
        if seen.len() > 4096 || !seen.insert(p) {
            continue;
        }
        if tool(p) {
            tools.push(p);
        }
        queue.extend(around(axis).map(|d| p + d).filter(|q| !seen.contains(q) && machine(*q)));
    }
    for g in all.iter_mut() {
        g.harvesters.retain(|h| !tools.contains(h));
    }
    all[own].harvesters = tools;
    all.retain(|g| !g.receivers.is_empty());
}

// ───────────────────────── блок ─────────────────────────

struct Auger;

/// `updateShape`: где концы трубы, — по соседям вдоль оси.
fn section(after: bool, before: bool) -> &'static str {
    match (after, before) {
        (true, false) => "end",
        (false, true) => "front",
        (true, true) => "middle",
        _ => "single",
    }
}

/// Скоба к воронке, которая смотрит от шнека, и к жёлобу сверху или снизу.
fn bracket(dir: IVec3, neighbour: &str) -> bool {
    let block = net::block_of(neighbour);
    transport::is_funnel(block) && transport::facing_vec(neighbour) == Some(dir) || dir.y != 0 && block == transport::CHUTE
}

fn side_name(d: IVec3) -> &'static str {
    let (axis, sign) = net::axis_sign(d);
    mech::facing_name(axis, sign)
}

#[mod_api::horizon_part]
impl BlockPart for Auger {
    /// `RotatedPillarKineticBlock.getStateForPlacement`
    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<mod_api::BlockState>> {
        let s = level.state_string(e.state).filter(|s| is_auger(net::block_of(s)))?;
        let c = &e.context;
        let axis = match preferred_axis(level, [c.pos.x, c.pos.y, c.pos.z]) {
            Some(a) if !c.sneaking => a.index(),
            Some(_) => Axis::of(c.face).index(),
            None => net::axis_sign(mech::nearest_dir(mech::look_vec(c.yaw, c.pitch))).0,
        };
        level.block_state_id(&plotsrv::with_prop(&s, "axis", ["x", "y", "z"][axis])).map(Some)
    }

    fn update_shape(&self, level: &mut dyn mod_api::LevelTicksHost, e: &mut mod_api::UpdateShapeEvent) -> Option<mod_api::BlockState> {
        let s = level.state_string(e.state).filter(|s| is_auger(net::block_of(s)))?;
        let pos = IVec3::new(e.pos.x, e.pos.y, e.pos.z);
        let axis = State::new(&s).axis()?.index();
        let dir = vec_of(e.direction);
        let at = |d: IVec3| level.block_state((pos + d).to_array()).and_then(|b| level.state_string(b)).unwrap_or_default();
        let joins = |d: IVec3| {
            let n = at(d);
            net::block_of(&n) == net::block_of(&s) && State::new(&n).axis().is_some_and(|a| a.index() == axis)
        };
        let along = net::unit(axis);
        let new = plotsrv::with_prop(&s, "section", section(joins(along), joins(-along)));
        let new = plotsrv::with_prop(&new, side_name(dir), if bracket(dir, &at(dir)) { "true" } else { "false" });
        if new == s { None } else { level.block_state_id(&new) }
    }

    fn use_item_on(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseItemOnEvent<'_>) -> Option<InteractionResult> {
        let c = e.click;
        c.stack.filter(|s| s.count() > 0 && s.item().id(&*host) == IRON)?;
        let dim = c.dimension.key().id().to_owned();
        let level = level_of(&*host, &dim)?;
        let state = transport::state_at(&*host, level, IVec3::from_array(c.pos));
        if !takes(&state, IRON) {
            return None;
        }
        let new = host.block_state_id(&plotsrv::with_prop(&state, "encased", "true"))?;
        let _ = level.set_block(host, c.pos, new, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS);
        sound(host, level, IVec3::from_array(c.pos), "simulated:block.auger_shaft.encase", 0.5, 1.05);
        Some(InteractionResult::Success)
    }
}

/// Блок промышленного железа одевает вал; сам он не тратится.
pub(crate) fn takes(state: &str, held: &str) -> bool {
    held == IRON && net::block_of(state) == SHAFT && net::prop(state, "encased") == Some("false")
}

fn sound(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, id: &str, volume: f32, pitch: f32) {
    crate::sounds::play(host, level, id, (pos.as_dvec3() + 0.5).to_array(), mod_api::SoundSource::Blocks, volume, pitch);
}

/// Ключ: с одетого вала снимает корпус, иначе вал ↔ шестерня.
fn wrenched(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, _: &State<'_>) -> bool {
    let state = transport::state_at(&*host, level, pos);
    let flags = BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS;
    if net::block_of(&state) == SHAFT && net::prop(&state, "encased") == Some("true") {
        if let Some(new) = host.block_state_id(&plotsrv::with_prop(&state, "encased", "false")) {
            let _ = level.set_block(host, pos.to_array(), new, flags);
            crate::fx::destroyed(host, level, pos, IRON);
        }
        return true;
    }
    let to = if net::block_of(&state) == SHAFT { COG } else { SHAFT };
    let axis = net::prop(&state, "axis").unwrap_or("y");
    let (Some(new), Some(be)) = (host.block_state_id(&format!("{to}[axis={axis}]")), host.block_entity(level, pos.to_array())) else { return true };
    let data = be.data(&*host).unwrap_or_default();
    // Ячейки пустеют заранее: снятый блок выбросил бы груз.
    let mut load = Vec::new();
    for i in 0..LOOT.end {
        let Some(s) = slot(&*host, be, i) else { continue };
        if host.transaction(|h, tx| be.set_item_slot(h, tx, i as u32, None).map_err(|_| ())).unwrap_or(false) {
            load.push((i, s));
        }
    }
    let _ = level.set_block(host, pos.to_array(), new, flags);
    let be = host.block_entity(level, pos.to_array());
    for (i, s) in load {
        let put = be.is_some_and(|be| host.transaction(|h, tx| be.set_item_slot(h, tx, i as u32, Some(s.clone())).map_err(|_| ())).unwrap_or(false));
        if !put {
            let c = pos.as_dvec3() + 0.5;
            let _ = level.spawn_item(host, c.x, c.y, c.z, s, 10);
        }
    }
    if let Some(be) = be {
        let mut c = Compound::new();
        c.insert("Progress".into(), Tag::Float(progress(&data).to_bits()));
        let _ = be.merge_data(host, c);
        host.block_entity_sync(pos.to_array());
    }
    sound(host, level, pos, "create:wrench_rotate", 1.0, crate::fx::rand() as f32 + 0.5);
    true
}

// ───────────────────────── ход ─────────────────────────

fn progress(c: &Compound) -> f32 {
    match c.get(&"Progress".into()) {
        Some(Tag::Float(v)) => f32::from_bits(*v),
        _ => 0.0,
    }
}

/// `getItemSpeed`: доля пути за тик.
fn pace(rpm: f32) -> f32 {
    rpm.abs() / 256.0 / FASTEST
}

/// Клетки за клеткой: блоки с блок-сущностью (у машин Create тут — их узел вращения).
fn machine(host: &dyn Host, level: LevelRef, p: IVec3) -> bool {
    host.block_entity(level, p.to_array()).is_some() || net::parse(&transport::state_at(host, level, p)).is_some()
}

#[mod_api::horizon_part]
impl BlockEntityPart for Auger {
    fn block_entity_ticks(&self, _: &dyn Host, e: &mut mod_api::BlockEntityTicksEvent<'_>) {
        e.ticks = true;
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut mod_api::BlockEntityTickEvent<'_>) {
        *e.reply = mod_api::BlockEntityTickReply::Unchanged;
        let dim = host.dimension().to_owned();
        let Some(level) = level_of(&*host, &dim) else { return };
        let pos = IVec3::from_array(e.pos);
        let state = transport::state_at(&*host, level, pos);
        if !is_auger(net::block_of(&state)) {
            return;
        }
        let Some(axis) = State::new(&state).axis() else { return };
        let rpm = speed(&*host, e.pos);
        let flow = net::unit(axis.index()) * if rpm > 0.0 { 1 } else { -1 };
        let entity = &mut *e.entity;
        let (items, nbt) = (&mut entity.items, &mut entity.nbt);
        if items.len() < LOOT.end {
            items.resize_with(LOOT.end, || None);
        }
        let full = |s: &Option<ItemStack>| s.as_ref().is_some_and(|s| s.count() > 0);
        let old = progress(nbt);
        let mut done = old;
        let mut changed = false;
        let mut moved = 0;
        if rpm != 0.0 && !full(&items[0]) {
            // Сначала добыча: самая большая пачка.
            let mut best: Option<usize> = None;
            for i in LOOT {
                let n = |i: usize| items[i].as_ref().map_or(0, |s| s.count());
                if n(i) > best.map_or(0, n) {
                    best = Some(i);
                }
            }
            if let Some(i) = best {
                items[0] = items[i].take();
                changed = true;
            } else if !is_auger(net::block_of(&transport::state_at(&*host, level, pos - flow)))
                && let Some(s) = transport::extract_at(host, level, pos - flow, Some(side_of(-flow)), 16, &|_, _| true)
            {
                items[0] = Some(s);
                changed = true;
            }
        }
        if rpm == 0.0 || !full(&items[0]) {
            done = 0.0;
        } else {
            done += pace(rpm);
            if done >= 1.0 - 1.0 / 4096.0 {
                done = 0.0;
                let next = pos + flow;
                if is_auger(net::block_of(&transport::state_at(&*host, level, next)))
                    && let Some(be) = host.block_entity(level, next.to_array())
                    && let Some(s) = items[0].clone()
                    && let have = slot(&*host, be, 0)
                    && let Some((n, whole)) = fill(&*host, have, &s, s.count())
                    && host.transaction(|h, tx| be.set_item_slot(h, tx, 0, Some(whole)).map_err(|_| ())).unwrap_or(false)
                {
                    items[0] = s.shrink(n);
                    moved = n as i32;
                    changed = true;
                }
            }
        }
        // `lazyTick`
        let mut passed = moved + int(nbt, "Moved");
        if level.game_time(&*host).is_some_and(|t| t % 20 == 0) {
            if rpm != 0.0 {
                let (machine, tool) = (|p| machine(&*host, level, p), |p| harvester(&transport::state_at(&*host, level, p)));
                groups(&dim, |all| refresh(all, pos, pos - flow, &machine, &tool));
            }
            crate::displaylink::item_received(&*host, &dim, level, pos, passed);
            passed = 0;
        }
        if passed != int(nbt, "Moved") {
            nbt.insert("Moved".into(), Tag::Int(passed));
        }
        // Что видно в очках.
        let shown = items[0].as_ref().filter(|s| s.count() > 0).and_then(|s| s.to_nbt(&*host)).unwrap_or_else(Compound::new);
        let loot: u32 = items[LOOT].iter().flatten().map(|s| s.count()).sum();
        let shown = Tag::Compound(shown);
        if nbt.get(&"Shown".into()) != Some(&shown) || int(nbt, "Loot") != loot as i32 {
            nbt.insert("Shown".into(), shown);
            nbt.insert("Loot".into(), Tag::Int(loot as i32));
            changed = true;
            host.block_entity_sync(e.pos);
        }
        if done != old {
            nbt.insert("Progress".into(), Tag::Float(done.to_bits()));
        }
        if changed || done != old || moved != 0 {
            *e.reply = mod_api::BlockEntityTickReply::Changed;
        }
    }

    fn block_entity_update_tag(&self, e: &mut mod_api::BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let mut c = Compound::new();
        c.insert("Shown".into(), e.entity.nbt.get(&"Shown".into()).cloned().unwrap_or_else(|| Tag::Compound(Compound::new())));
        c.insert("Loot".into(), Tag::Int(int(&e.entity.nbt, "Loot")));
        Some(c)
    }

    /// Красная пластина на том конце шестерни, куда едут предметы, горит.
    fn block_entity_submit(&self, host: &dyn mod_api::ClientHost, e: &mut mod_api::BlockEntitySubmitEvent<'_>) {
        let Some(s) = host.block_state_string(e.state).filter(|s| net::block_of(s) == COG) else { return };
        let Some(axis) = State::new(&s).axis() else { return };
        let rpm = client_speed(e.pos);
        for sign in [1, -1] {
            let on = rpm != 0.0 && (rpm > 0.0) == (sign > 0);
            let name = if on { "simulated:block/auger_shaft/redstone_top_on" } else { "simulated:block/auger_shaft/redstone_top_off" };
            crate::api::draw::model_up(e.draw, name, side_of(net::unit(axis.index()) * sign));
        }
    }
}

fn side_of(d: IVec3) -> mod_api::Direction {
    use mod_api::Direction::*;
    match net::axis_sign(d) {
        (0, 1) => East,
        (0, _) => West,
        (1, 1) => Up,
        (1, _) => Down,
        (_, 1) => South,
        _ => North,
    }
}

fn int(c: &Compound, k: &str) -> i32 {
    match c.get(&k.into()) {
        Some(Tag::Int(v)) => *v,
        _ => 0,
    }
}

/// `addToGoggleTooltip`. Скорость потока Simulated пишет только при вращении в плюс.
fn goggles(host: &dyn mod_api::ClientHost, t: &crate::api::goggles::Target<'_>, tip: &mut crate::api::goggles::Tooltip<'_>) {
    use crate::api::goggles::{GRAY, GREEN};
    const YELLOW: u32 = 0xFFFF_FF55;
    let tr = |k: &str| host.translate(k).unwrap_or_default();
    let rpm = t.pos.map_or(0.0, client_speed);
    if let (Some(pos), Some(axis)) = (t.pos, t.state.axis()) {
        crate::kinetic_fx::flow(IVec3::from_array(pos), axis as usize, f64::from(rpm));
    }
    if rpm > 0.0 {
        let rate = f64::from((pace(rpm) * 20.0 * 100.0).floor()) / 100.0;
        tip.spans(0, crate::goggles::fill(&tr("simulated.auger_shaft.item_flow"), YELLOW, &[(rate_text(rate), YELLOW)]));
    }
    let Some(data) = t.data(host) else { return };
    let loot = int(&data, "Loot");
    if loot > 0 {
        tip.spans(0, crate::goggles::fill(&tr("simulated.auger_shaft.actor_items"), GRAY, &[(loot.to_string(), GRAY)]));
    }
    if let Some(Tag::Compound(c)) = data.get(&"Shown".into())
        && let Some(s) = ItemStack::from_nbt(host, c).filter(|s| s.count() > 0)
    {
        tip.spans(0, crate::goggles::fill(&tr("create.tooltip.chute.contains"), GREEN, &[(host.hover_name(&s), GREEN), (s.count().to_string(), GREEN)]));
    }
}

/// `Double.toString`: у целого остаётся «.0».
fn rate_text(v: f64) -> String {
    format!("{v:?}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_speed_takes_eight_ticks() {
        assert_eq!(1.0 / pace(256.0), 8.0);
        assert_eq!(1.0 / pace(-32.0), 64.0);
        assert_eq!(rate_text(2.0), "2.0");
    }

    #[test]
    fn sections_follow_the_neighbours() {
        assert_eq!(section(true, false), "end");
        assert_eq!(section(false, true), "front");
        assert_eq!(section(true, true), "middle");
        assert_eq!(section(false, false), "single");
    }

    #[test]
    fn brackets_reach_for_funnels_and_chutes() {
        assert!(bracket(IVec3::X, "create:andesite_funnel[facing=east,powered=false]"));
        assert!(!bracket(IVec3::X, "create:andesite_funnel[facing=west,powered=false]"));
        assert!(bracket(IVec3::Y, "create:chute[facing=down]"));
        assert!(!bracket(IVec3::X, "create:chute[facing=down]"));
    }

    #[test]
    fn wall_of_drills_shares_one_group() {
        let wall = |p: IVec3| p.x == 0 && (0..3).contains(&p.y) && (0..3).contains(&p.z);
        let mut all = Vec::new();
        for pos in [IVec3::new(1, 1, 1), IVec3::new(1, 0, 0)] {
            refresh(&mut all, pos, pos - IVec3::X, &wall, &wall);
        }
        assert_eq!(all.len(), 1);
        assert_eq!((all[0].receivers.len(), all[0].harvesters.len()), (2, 9));
        // Обновление того же шнека не заводит вторую запись.
        refresh(&mut all, IVec3::new(1, 1, 1), IVec3::new(0, 1, 1), &wall, &wall);
        assert_eq!(all[0].receivers.len(), 2);
    }

    #[test]
    fn nothing_behind_joins_no_group() {
        let mut all = Vec::new();
        refresh(&mut all, IVec3::X, IVec3::ZERO, &|_| false, &|_| false);
        assert!(all.is_empty());
    }
}
