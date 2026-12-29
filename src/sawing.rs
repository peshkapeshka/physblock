//! Механическая пила лезвием вверх режет предметы. Порт `SawBlockEntity`,
//! `CreateCuttingRecipeGen` (andesite alloy), `ProcessingInventory`, `SawFilterSlot` и `SawRenderer.renderItems` из Create (MIT, см.
//! THIRD_PARTY_NOTICES.md).
//!
//! Внутри — слот входа и 31 слот выдачи. Кладут сверху (упавший предмет), воронками,
//! жёлобами — только в пустую пилу. Рецепты: `create:cutting`, затем `minecraft:stonecutting`;
//! время — `processing_time` рецепта × max(1, штук / 5), за тик уходит `clamp(|об/мин| / 24,
//! 1, 128)`. Готовое уходит на ремень/депо/жёлоб/пилу по ходу вращения или вылетает. Без
//! рецепта предмет просто проходит насквозь. Фильтр (сверху, сбоку от лезвия) выбирает рецепт
//! по результату.
//!
//! Пока рецептов распила в данных нет, пила обтёсывает брёвна (`*_log` → `stripped_*_log`)
//! и пилит обтёсанные в доски, как это делают рецепты Create.

use super::*;
use kinetics::Node;
use mod_api::{
    BlockEntityDrawContext, ClientHost, Compound, Direction, Identifier, ItemResource, ItemStack, ResourceHandler, Tag, Transaction,
    ITEMS,
};

pub(crate) const SAW: &str = "create:mechanical_saw";
const SAVE_KEY: &str = "PbSaw";
const SHOW_KEY: &str = "PbSawShow";
const SLOTS: usize = 32;

#[derive(Clone, Default)]
struct Saw {
    loaded: bool,
    /// Слот 0 — вход, 1..32 — выход.
    slots: Vec<Option<ItemStack>>,
    /// −1 — простаивает.
    remaining: f32,
    duration: f32,
    applied: bool,
    index: usize,
    filter: Option<ItemStack>,
    seq: i32,
    save: bool,
    sync: bool,
}

impl Saw {
    fn empty(&self) -> bool {
        self.slots.iter().all(|s| s.is_none())
    }
    fn clear(&mut self) {
        self.slots = vec![None; SLOTS];
    }
}

static SAWS: Mutex<Option<HashMap<(String, IVec3), Saw>>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut HashMap<(String, IVec3), Saw>) -> R) -> R {
    let mut g = SAWS.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(HashMap::new))
}

fn with_saw<R>(dim: &str, p: IVec3, f: impl FnOnce(&mut Saw) -> R) -> Option<R> {
    with(|m| m.get_mut(&(dim.to_owned(), p)).map(f))
}

pub(crate) fn clear_server() {
    *SAWS.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

pub(crate) fn stack_of(host: &dyn Host, id: &str, n: u32) -> Option<ItemStack> {
    ItemStack::new(host.item_key(&Identifier::parse(id).ok()?)?, n)
}

pub(crate) fn id_of(host: &dyn Host, s: &ItemStack) -> String {
    s.item().id(host)
}

fn up(s: &str) -> bool {
    kinetics::prop(s, "facing") == Some("up")
}

// ───────────────────────── рецепты ─────────────────────────

enum Out {
    /// Результат рецепта (JSON).
    Json(String),
    Fixed(ItemStack),
    /// Шаг сборки по порядку: каждый предмет бросает свой итог.
    Assembly(ItemStack),
}

struct Rec {
    out: Vec<Out>,
    time: f32,
    /// Первый результат — по нему фильтр (`outputMatchesFilter`).
    first: String,
    first_stack: Option<ItemStack>,
}

fn test(host: &dyn ServerHost, ing: String, s: &ItemStack) -> bool {
    host.recipe_ingredient(&ing).ok().flatten().is_some_and(|i| i.test(host, s))
}

/// `SawBlockEntity.getRecipes`: распил и камнерез для `input`, прошедшие фильтр.
fn recipes(host: &dyn ServerHost, input: &ItemStack, filter: &Option<ItemStack>) -> Vec<Rec> {
    if let Some((first, time)) = crate::materials::assembly::cutting(host, input) {
        let passes = filter.is_none() || level_of(host, host.dimension()).is_some_and(|l| crate::filters::test(host, l, filter.as_ref(), &first));
        if passes {
            return vec![Rec { first: id_of(host, &first), first_stack: Some(first), out: vec![Out::Assembly(input.clone())], time }];
        }
    }
    let mut list = Vec::new();
    for r in host.recipes_of_type("create:cutting").iter() {
        let j = &r.json;
        let Some(ing) = j.get("ingredients").and_then(|v| v.as_array()).and_then(|a| a.first()) else { continue };
        if !test(host, ing.to_string(), input) {
            continue;
        }
        let res: Vec<String> = j.get("results").and_then(|v| v.as_array()).map(|a| a.iter().map(|x| x.to_string()).collect()).unwrap_or_default();
        let first_stack = res.first().and_then(|r| host.recipe_result(r).ok().flatten());
        let Some(first) = first_stack.as_ref().map(|s| id_of(host, s)) else { continue };
        if res.iter().any(|v| !matches!(host.recipe_result(v), Ok(Some(_)))) { continue }
        let time = j.get("processing_time").and_then(|v| v.as_f64()).unwrap_or(100.0) as f32;
        list.push(Rec { out: res.into_iter().map(Out::Json).collect(), time, first, first_stack });
    }
    let cut = cfg::ALLOW_STONECUTTING_ON_SAW.get().then(|| host.recipes_of_type("minecraft:stonecutting"));
    for r in cut.iter().flat_map(|c| c.iter()) {
        let j = &r.json;
        let Some(ing) = j.get("ingredient") else { continue };
        if !test(host, ing.to_string(), input) {
            continue;
        }
        let Some(res) = j.get("result") else { continue };
        let Ok(Some(s)) = host.recipe_result(&res.to_string()) else { continue };
        let first = id_of(host, &s);
        list.push(Rec { first_stack: Some(s.clone()), out: vec![Out::Fixed(s)], time: 50.0, first });
    }
    // `filtering.test(recipe.getResultItem())`: списки и атрибуты фильтров тоже.
    if filter.is_some() {
        let level = level_of(host, host.dimension());
        list.retain(|r| match (&r.first_stack, level) {
            (Some(out), Some(level)) => crate::filters::test(host, level, filter.as_ref(), out),
            _ => false,
        });
    }
    list.sort_by(|a, b| a.first.cmp(&b.first));
    list
}

fn roll(host: &dyn ServerHost, rec: &Rec) -> Vec<ItemStack> {
    let mut out = Vec::new();
    for o in &rec.out {
        match o {
            Out::Fixed(s) => out.push(s.clone()),
            Out::Assembly(s) => out.extend(crate::materials::assembly::cut(host, s)),
            Out::Json(v) => {
                let chance = chance_of(v);
                if let Ok(Some(mut s)) = host.recipe_result(v) {
                    let count = if chance >= 1. { s.count() } else {
                        (0..s.count()).filter(|_| fx::rand() < chance).count() as u32
                    };
                    if count > 0 && s.set_count(count).is_ok() { out.push(s); }
                }
            }
        }
    }
    out
}

/// Вероятность результата (`"chance": 0.5`), без разбора JSON целиком.
pub(crate) fn chance_of(json: &str) -> f64 {
    let Some(i) = json.find("\"chance\"") else { return 1.0 };
    let rest = json[i + 8..].trim_start().trim_start_matches(':').trim_start();
    let num: String = rest.chars().take_while(|c| c.is_ascii_digit() || *c == '.' || *c == 'e' || *c == 'E' || *c == '-').collect();
    num.parse().unwrap_or(1.0)
}

/// `ItemHelper.addToList`: доложить в стопки того же предмета, остальное — новыми.
pub(crate) fn add_to(host: &dyn Host, list: &mut Vec<ItemStack>, s: ItemStack) {
    let max = host.max_stack_size(s.item()).unwrap_or(64).max(1);
    let mut left = s.count();
    for o in list.iter_mut() {
        if left == 0 {
            break;
        }
        if ItemResource::of(o) != ItemResource::of(&s) || o.count() >= max {
            continue;
        }
        let n = left.min(max - o.count());
        if o.set_count(o.count() + n).is_ok() {
            left -= n;
        }
    }
    while left > 0 {
        let n = left.min(max);
        let mut x = s.clone();
        if x.set_count(n).is_err() {
            break;
        }
        list.push(x);
        left -= n;
    }
}

// ───────────────────────── обработка ─────────────────────────

/// Направление ухода готового (`SawBlockEntity.getItemMovementVec`).
fn movement(n: &Node, speed: f64) -> IVec3 {
    let o = if speed < 0.0 { -1 } else { 1 };
    if !n.reversed { IVec3::new(o, 0, 0) } else { IVec3::new(0, 0, -o) }
}

/// `start`: выбрать рецепт и засечь время.
fn start(host: &dyn ServerHost, s: &mut Saw) {
    let Some(input) = s.slots[0].clone() else { return };
    let list = recipes(host, &input, &s.filter);
    if list.is_empty() {
        s.remaining = 10.0;
        s.duration = 10.0;
        s.applied = false;
        s.sync = true;
        return;
    }
    s.index += 1;
    if s.index >= list.len() {
        s.index = 0;
    }
    let time = list[s.index].time;
    s.remaining = time * (input.count() / 5).max(1) as f32;
    s.duration = s.remaining;
    s.applied = false;
    s.sync = true;
}

fn checked_package_contents(host: &dyn Host, stack: &ItemStack) -> Option<Vec<ItemStack>> {
    use crate::package::{CONTENTS, SLOTS as BOX_SLOTS};
    let Some(raw) = crate::package::own(stack, CONTENTS) else { return Some(Vec::new()); };
    let Tag::List(entries) = raw else { return None };
    let mut contents = vec![None; BOX_SLOTS];
    for entry in entries.iter() {
        let Tag::Compound(slot) = entry else { return None };
        let i = match slot.get(&"slot".into())? {
            Tag::Int(i) => usize::try_from(*i).ok()?,
            Tag::Byte(i) => usize::try_from(*i).ok()?,
            _ => return None,
        };
        let Tag::Compound(payload) = slot.get(&"item".into())? else { return None };
        let item = ItemStack::from_nbt(host, payload)?;
        if item.to_nbt(host).as_ref() != Some(payload)
            || contents.get_mut(i)?.replace(item).is_some()
        { return None; }
    }
    Some(contents.into_iter().flatten().collect())
}

/// `applyRecipe`: вся стопка входа — в выход.
fn apply(host: &dyn ServerHost, s: &mut Saw) -> bool {
    let Some(input) = s.slots[0].clone() else { return false };
    if crate::package::is_package(host, &input) {
        // SawBlockEntity.applyRecipe opens the box itself rather than matching
        // a recipe or awarding Saw. A corrupt/unknown component is never
        // authority to destroy custody: pass the still-sealed input through.
        if input.count() != 1 { return false; }
        let Some(contents) = checked_package_contents(host, &input) else { return false };
        let mut out = Vec::new();
        for part in contents { add_to(host, &mut out, part); }
        if out.len() >= SLOTS { return false; }
        s.clear();
        for (i, part) in out.into_iter().enumerate() { s.slots[i + 1] = Some(part); }
        s.save = true;
        return false;
    }
    let list = recipes(host, &input, &s.filter);
    if list.is_empty() {
        return false;
    }
    if s.index >= list.len() {
        s.index = 0;
    }
    let rec = &list[s.index];
    let mut out = Vec::new();
    for _ in 0..input.count() {
        for r in roll(host, rec) {
            add_to(host, &mut out, r);
        }
    }
    s.clear();
    for (i, st) in out.into_iter().take(SLOTS - 1).enumerate() {
        s.slots[i + 1] = Some(st);
    }
    s.save = true;
    true
}

pub(crate) fn direction(v: IVec3) -> Option<Direction> {
    Some(match (v.x, v.y, v.z) {
        (1, 0, 0) => Direction::East,
        (-1, 0, 0) => Direction::West,
        (0, 1, 0) => Direction::Up,
        (0, -1, 0) => Direction::Down,
        (0, 0, 1) => Direction::South,
        (0, 0, -1) => Direction::North,
        _ => return None,
    })
}

/// Принимает ли блок готовое напрямую (`DirectBeltInputBehaviour`).
pub(crate) fn direct_input(block: &str) -> bool {
    matches!(block, "create:belt" | "create:depot" | "create:weighted_ejector" | SAW) || crate::transport::is_chute_block(block) || block.ends_with("_funnel")
}

/// Тик пилы в блок-сущности. Истина — данные изменились.
pub(crate) fn be_tick(host: &mut dyn ServerHost, dim: &str, level: LevelRef, p: IVec3, state: &str, nbt: &mut Compound) -> bool {
    tx_settle(host, dim, p);
    let mut s = with(|m| m.remove(&(dim.to_owned(), p))).unwrap_or_default();
    if !s.loaded {
        load(&*host, nbt, &mut s);
        s.sync = true;
    }
    let previous = s.remaining.to_bits();
    if up(state)
        && let Some(n) = kinetics::parse(state)
    {
        let speed = mech::speed_at(dim, p);
        if speed != 0.0 {
            process(host, level, p, &n, speed, &mut s, nbt);
        }
    }
    let mut changed = false;
    if s.save {
        s.save = false;
        nbt.insert(SAVE_KEY.into(), Tag::Compound(save(&*host, &s)));
        changed = true;
    } else if previous != s.remaining.to_bits()
        && let Some(Tag::Compound(payload)) = nbt.get_mut(&SAVE_KEY.into())
    {
        payload.insert("Rem".into(), Tag::Float(s.remaining.to_bits()));
        changed = true;
    }
    if s.sync {
        s.sync = false;
        s.seq = s.seq.wrapping_add(1);
        nbt.insert(SHOW_KEY.into(), Tag::Compound(show(&*host, &s)));
        host.block_entity_sync(p.to_array());
        changed = true;
    }
    with(|m| m.insert((dim.to_owned(), p), s));
    changed
}

fn process(host: &mut dyn ServerHost, level: LevelRef, p: IVec3, n: &Node, speed: f64, s: &mut Saw, nbt: &Compound) {
    // `SawBlock.updateEntityAfterFallOn` → `insertItem`: упавший сверху предмет — внутрь.
    if s.empty() {
        let lo = p.as_dvec3() + DVec3::new(0.0, 0.8, 0.0);
        let hi = lo + DVec3::new(1.0, 0.6, 1.0);
        let grid = crate::plotent::Grid::at(&*host, level, p);
        for ent in grid.entities(&*host, level, lo, hi) {
            let Some(item) = host.item_entity(ent) else { continue };
            // Только лёгший на пилу (`updateEntityAfterFallOn`): центр над ней, не летит. Иначе
            // только что выброшенный с края предмет тут же затягивало обратно.
            let Some(c) = grid.position(&*host, ent) else { continue };
            let inner = |v: f64, lo: i32| v > lo as f64 + 0.15 && v < lo as f64 + 0.85;
            if !inner(c[0], p.x) || !inner(c[2], p.z) {
                continue;
            }
            if grid.velocity(&*host, ent).is_some_and(|v| v[1].abs() > 0.08 || v[0].hypot(v[2]) > 0.05) {
                continue;
            }
            let Some(stack) = item.stack(&*host) else { continue };
            let take = if cfg::BULK_CUTTING.get() { stack.count() } else { 1 };
            let rest = stack.clone().shrink(take);
            let mut one = stack;
            if one.set_count(take).is_err() { continue; }
            let acknowledged = match rest {
                Some(rest) => item.set_stack(host, rest) == Ok(true),
                None => ent.discard(host),
            };
            if !acknowledged { continue; }
            s.slots[0] = Some(one);
            s.save = true;
            s.sync = true;
            start(&*host, s);
            return;
        }
    }
    if s.remaining < 0.0 {
        if s.slots[0].is_some() && !s.applied {
            start(&*host, s);
            s.save = true;
        }
        return;
    }
    let step = (speed.abs() as f32 / 24.0).clamp(1.0, 128.0);
    s.remaining -= step;
    if s.remaining > 0.0
        && let Some(input) = s.slots[0].clone()
    {
        // `spawnParticles`: one crumb a tick, where the item is, flying back.
        let way = movement(n, speed).as_dvec3();
        let mut along = if s.duration != 0.0 { f64::from(s.remaining / s.duration) / 2.0 } else { 0.0 };
        if s.applied {
            along -= 0.5;
        }
        let force = if fx::is_block(&*host, &input) { 1.0 } else { 0.125 };
        let at = p.as_dvec3() + DVec3::new(0.5, 0.95, 0.5) - way * along;
        fx::crumb(host, level, at, &input, DVec3::new(-way.x, fx::rand(), -way.z) * force);
    }
    if s.remaining < 5.0 && !s.applied {
        // `spawnEventParticles` and the sound of the cut.
        if let Some(input) = s.slots[0].clone() {
            let at = p.as_dvec3() + DVec3::new(0.5, 13.0 / 16.0, 0.5);
            for _ in 0..10 {
                let m = crate::potato::offset_randomly(DVec3::new(0.0, 0.25, 0.0), 0.125);
                fx::crumb(host, level, at, &input, DVec3::new(m.x, m.y, m.y));
            }
            let wood = fx::is_block(&*host, &input)
                && host
                    .block_state_id(&input.item().id(&*host))
                    .and_then(|b| host.block_states().sound(b))
                    .is_some_and(|s| &*s.break_sound == "minecraft:block.wood.break");
            let (sound, volume, pitch) = if wood { ("minecraft:entity.boat.paddle_land", 0.75, 1.5) } else { ("minecraft:ui.stonecutter.take_result", 0.125, 1.25) };
            crate::sounds::play(host, level, sound, (p.as_dvec3() + 0.5).to_array(), mod_api::SoundSource::Blocks, volume * 3.0, pitch);
        }
        if apply(&*host, s) && !crate::plot::in_area(p.x, p.z) {
            crate::advancements::owned_event(&*host, level, nbt, crate::advancements::Builtin::Saw);
        }
        s.applied = true;
        s.duration = 20.0;
        s.remaining = 20.0;
        s.save = true;
        s.sync = true;
        return;
    }
    if s.remaining > 0.0 {
        return;
    }
    s.remaining = 0.0;
    let mv = movement(n, speed);
    let next = p + mv;
    let next_block = level.block_state(&*host, next.to_array()).and_then(|b| host.block_state_string(b)).unwrap_or_default();
    let next_id = kinetics::block_of(&next_block).to_owned();
    let mut ejected = true;
    if direct_input(&next_id) {
        // На ремень/депо/жёлоб впереди. Они, если заняты, ждут; что не принял
        // другой блок (шлюз на выдачу) — вылетает.
        if !crate::chute::direct(&*host, level, next) {
            return;
        }
        let mut moved = false;
        let mut all = true;
        for i in 0..SLOTS {
            let Some(st) = s.slots[i].take() else { continue };
            let before = st.count();
            let rest = crate::transport::insert_at(host, level, next, direction(-mv), st);
            if rest.as_ref().is_none_or(|r| r.count() < before) {
                moved = true;
            }
            if rest.is_some() {
                all = false;
            }
            s.slots[i] = rest;
        }
        if moved {
            s.save = true;
            s.sync = true;
        }
        let waits = matches!(next_id.as_str(), "create:belt" | "create:depot") || crate::transport::is_chute_block(&next_id);
        if !all && (moved || waits) {
            return;
        }
        ejected = !all;
    }
    if ejected {
        // Выброс (`ejectOutput`).
        let at = p.as_dvec3() + 0.5 + mv.as_dvec3() * 0.5 + DVec3::new(0.0, 0.5, 0.0);
        let v = mv.as_dvec3() * 0.0625 + DVec3::new(0.0, 0.125, 0.0);
        for i in 0..SLOTS {
            if let Some(st) = s.slots[i].as_ref() {
                // Credit only an acknowledged spawn. Retry the refused remainder on the next tick.
                if !matches!(level.spawn_item_with_motion(host, at.x, at.y, at.z, st.clone(), v.to_array(), 10), Ok(Some(_))) {
                    return;
                }
                s.slots[i] = None;
                s.save = true;
                s.sync = true;
            }
        }
    }
    s.clear();
    s.remaining = -1.0;
    s.applied = false;
    s.save = true;
    s.sync = true;
}

// ───────────────────────── сохранение ─────────────────────────

fn load(host: &dyn Host, nbt: &Compound, s: &mut Saw) {
    s.loaded = true;
    s.clear();
    s.remaining = -1.0;
    let Some(Tag::Compound(c)) = nbt.get(&SAVE_KEY.into()) else { return };
    if let Some(Tag::List(l)) = c.get(&"Items".into()) {
        for (i, t) in l.iter().enumerate().take(SLOTS) {
            if let Tag::Compound(x) = t {
                s.slots[i] = ItemStack::from_nbt(host, x);
            }
        }
    }
    let f = |k: &str| match c.get(&k.into()) {
        Some(Tag::Float(b)) => f32::from_bits(*b),
        _ => 0.0,
    };
    s.remaining = if c.contains_key(&"Rem".into()) { f("Rem") } else { -1.0 };
    s.duration = f("Dur");
    s.applied = matches!(c.get(&"Applied".into()), Some(Tag::Int(1)));
    s.index = match c.get(&"Index".into()) {
        Some(Tag::Int(v)) => (*v).max(0) as usize,
        _ => 0,
    };
    s.filter = if c.get(&"FilterItem".into()).is_some() {
        crate::filters::slot_load(host, c, "FilterItem")
    } else {
        match c.get(&"Filter".into()) {
            Some(Tag::String(v)) if !v.to_string_lossy().is_empty() => Identifier::parse(&v.to_string_lossy()).ok().and_then(|i| host.item_key(&i)).and_then(|k| ItemStack::new(k, 1)),
            _ => None,
        }
    };
}

fn save(host: &dyn Host, s: &Saw) -> Compound {
    let mut c = Compound::new();
    let items = s.slots.iter().map(|x| Tag::Compound(x.as_ref().and_then(|st| st.to_nbt(host)).unwrap_or_default())).collect();
    c.insert("Items".into(), Tag::List(items));
    c.insert("Rem".into(), Tag::Float(s.remaining.to_bits()));
    c.insert("Dur".into(), Tag::Float(s.duration.to_bits()));
    c.insert("Applied".into(), Tag::Int(s.applied as i32));
    c.insert("Index".into(), Tag::Int(s.index as i32));
    c.insert("Filter".into(), Tag::String(s.filter.as_ref().map(|f| id_of(host, f)).unwrap_or_default().as_str().into()));
    crate::filters::slot_save(host, &mut c, "FilterItem", s.filter.as_ref());
    c
}

fn show(host: &dyn Host, s: &Saw) -> Compound {
    let mut c = Compound::new();
    let items = s
        .slots
        .iter()
        .map(|x| {
            let mut t = Compound::new();
            if let Some(st) = x {
                t.insert("Id".into(), Tag::String(id_of(host, st).as_str().into()));
                t.insert("Count".into(), Tag::Int(st.count() as i32));
            }
            Tag::Compound(t)
        })
        .collect();
    c.insert("Items".into(), Tag::List(items));
    c.insert("Rem".into(), Tag::Float(s.remaining.to_bits()));
    c.insert("Dur".into(), Tag::Float(s.duration.to_bits()));
    c.insert("Applied".into(), Tag::Int(s.applied as i32));
    c.insert("Seq".into(), Tag::Int(s.seq));
    if let Some(f) = &s.filter {
        c.insert("Filter".into(), Tag::String(id_of(host, f).as_str().into()));
    }
    c
}

pub(crate) fn update_tag(nbt: &Compound) -> Option<(String, Tag)> {
    nbt.get(&SHOW_KEY.into()).map(|t| (SHOW_KEY.to_owned(), t.clone()))
}

/// Забыть пилы, которых больше нет (содержимое уезжает с блоком в его данных).
pub(crate) fn sweep(host: &dyn Host, dim: &str, level: LevelRef) {
    with(|m| {
        m.retain(|(d, p), _| d != dim || level.block_state(host, p.to_array()).and_then(|b| host.block_state_string(b)).is_some_and(|s| kinetics::block_of(&s) == SAW))
    });
}

/// Сломана игроком: содержимое выпадает (`SawBlockEntity.destroy`).
pub(crate) fn on_destroyed(host: &mut dyn ServerHost, dim: &str, level: LevelRef, p: IVec3) {
    let Some(s) = with(|m| m.remove(&(dim.to_owned(), p))) else { return };
    crate::valuesettings::drop_filter(host, level, p, s.filter);
    let at = p.as_dvec3() + 0.5;
    for st in s.slots.into_iter().flatten() {
        let _ = level.spawn_item_with_motion(host, at.x, at.y, at.z, st, [0.0, 0.1, 0.0], 10);
    }
}

// ───────────────────────── фильтр ─────────────────────────

/// Где окошко фильтра (`SawFilterSlot.getLocalOffset`): сверху, в трёх пикселях от лезвия.
pub(crate) fn filter_spot(state: &str) -> Option<DVec3> {
    if !up(state) {
        return None;
    }
    let off = if kinetics::prop(state, "flipped") == Some("true") { -3.0 } else { 3.0 };
    let along = kinetics::prop(state, "axis_along_first_coordinate").or_else(|| kinetics::prop(state, "axis_along_first")) == Some("true");
    Some(if along { DVec3::new(8.0 + off, 12.5, 8.0) } else { DVec3::new(8.0, 12.5, 8.0 + off) } / 16.0)
}

pub(crate) fn filter_stack(dim: &str, p: IVec3) -> Option<ItemStack> {
    with_saw(dim, p, |s| s.filter.clone()).flatten()
}

pub(crate) fn put_filter(dim: &str, p: IVec3, f: Option<ItemStack>) {
    let _ = with_saw(dim, p, |s| {
        s.filter = f;
        s.save = true;
        s.sync = true;
    });
}

// ───────────────────────── хранилище ─────────────────────────

/// Журнал отката хранилища (`txundo`): сверить, затем снять содержимое до изменения.
fn tx_settle(host: &mut dyn ServerHost, dim: &str, pos: IVec3) {
    crate::txundo::settle(host, dim, pos.to_array());
}

fn tx_record(host: &mut dyn ServerHost, dim: &str, pos: IVec3) {
    tx_settle(host, dim, pos);
    let d = dim.to_owned();
    crate::txundo::record(host, dim, pos.to_array(), || {
        let old: Saw = with_saw(&d, pos, |x| x.clone())?;
        Some(move || {
            with_saw(&d, pos, |x| {
                *x = old;
                x.save = true;
                x.sync = true;
            });
        })
    });
}

/// Внешнее извлечение запрещено (`ProcessingInventory`).
struct Items {
    dim: String,
    pos: IVec3,
}

impl ResourceHandler<ItemResource> for Items {
    fn size(&self, _host: &mut dyn ServerHost) -> usize {
        SLOTS
    }
    fn resource(&self, host: &mut dyn ServerHost, index: usize) -> Option<ItemResource> {
        tx_settle(host, &self.dim, self.pos);
        with_saw(&self.dim, self.pos, |s| s.slots.get(index).cloned().flatten()).flatten().map(|s| ItemResource::of(&s))
    }
    fn amount(&self, host: &mut dyn ServerHost, index: usize) -> u32 {
        tx_settle(host, &self.dim, self.pos);
        with_saw(&self.dim, self.pos, |s| s.slots.get(index).cloned().flatten().map_or(0, |x| x.count())).unwrap_or(0)
    }
    fn capacity(&self, _host: &mut dyn ServerHost, index: usize, _resource: &ItemResource) -> u32 {
        if index >= SLOTS { 0 } else if cfg::BULK_CUTTING.get() { 64 } else { 1 }
    }
    fn insert(&self, host: &mut dyn ServerHost, _tx: &Transaction, index: usize, resource: &ItemResource, amount: u32) -> u32 {
        if index != 0 {
            return 0;
        }
        let max = host.max_stack_size(resource.item()).unwrap_or(64);
        let n = amount.min(max).min(if cfg::BULK_CUTTING.get() { max } else { 1 });
        let mut st = resource.as_stack().clone();
        if n == 0 || st.set_count(n).is_err() {
            return 0;
        }
        tx_record(host, &self.dim, self.pos);
        let h: &dyn ServerHost = host;
        with_saw(&self.dim, self.pos, |s| {
            if !s.empty() {
                return 0;
            }
            s.slots[0] = Some(st);
            s.save = true;
            s.sync = true;
            start(h, s);
            n
        })
        .unwrap_or(0)
    }
    fn extract(&self, _host: &mut dyn ServerHost, _tx: &Transaction, _index: usize, _resource: &ItemResource, _amount: u32) -> u32 {
        0
    }
}

pub(crate) fn register(r: &mut dyn Registrar) {
    r.register_recipe_type("create:cutting");
    r.register_raw_recipe_serializer("create:cutting", "create:cutting");
    let key = r.block_key(SAW);
    r.block_capability(&ITEMS, &key, |host, side, state, _be| {
        let s = host.block_state_string(state)?;
        if kinetics::block_of(&s) != SAW || side.side == Some(Direction::Down) {
            return None;
        }
        let dim = side.level.dimension().id(&*host)?;
        let pos = IVec3::from_array(side.pos);
        with_saw(&dim, pos, |_| ())?;
        Some(Box::new(Items { dim, pos }) as Box<dyn ResourceHandler<ItemResource>>)
    });
}

// ───────────────────────── клиент ─────────────────────────

/// `SawRenderer.renderItems` и окошко фильтра.
pub(crate) fn render(host: &dyn ClientHost, draw: &mut dyn BlockEntityDrawContext, nbt: &Compound, state: &str, n: &Node, pos: IVec3, speed: f32) {
    if !up(state) {
        return;
    }
    let Some(Tag::Compound(c)) = nbt.get(&SHOW_KEY.into()) else { return };
    let f = |k: &str| match c.get(&k.into()) {
        Some(Tag::Float(b)) => f32::from_bits(*b),
        _ => 0.0,
    };
    let int = |k: &str| match c.get(&k.into()) {
        Some(Tag::Int(v)) => *v,
        _ => 0,
    };
    let stack_of = |t: &Compound| -> Option<ItemStack> {
        let Some(Tag::String(id)) = t.get(&"Id".into()) else { return None };
        let key = Identifier::parse(&id.to_string_lossy()).ok().and_then(|i| host.item_key(&i))?;
        let count = match t.get(&"Count".into()) {
            Some(Tag::Int(v)) => (*v).max(1) as u32,
            _ => 1,
        };
        ItemStack::new(key, count)
    };
    draw.still();
    // Фильтр.
    if let Some(Tag::String(id)) = c.get(&"Filter".into())
        && let Some(stack) = Identifier::parse(&id.to_string_lossy()).ok().and_then(|i| host.item_key(&i)).and_then(|k| ItemStack::new(k, 1))
        && let Some(at) = filter_spot(state)
    {
        draw.push();
        draw.translate([at.x as f32, 1.0 + 1.0 / 64.0, at.z as f32]);
        draw.rotate_about([1.0, 0.0, 0.0], 90.0, [0.0; 3]);
        draw.scale([0.25; 3]);
        draw.item(&stack, mod_api::ItemDisplayContext::Fixed, None, 0);
        draw.pop();
    }
    let Some(Tag::List(items)) = c.get(&"Items".into()) else { return };
    let stacks: Vec<ItemStack> = items
        .iter()
        .filter_map(|t| match t {
            Tag::Compound(x) => stack_of(x),
            _ => None,
        })
        .collect();
    if stacks.is_empty() {
        return;
    }
    // Ход по лезвию: 1 — только вошёл, 0 — выходит.
    let now = kinetics::clock(draw.partial());
    let start = since(pos, int("Seq"), now);
    let dur = f("Dur");
    let mut offset = 0.5f32;
    if dur > 0.0 && f("Rem") >= 0.0 {
        let step = (speed.abs() / 24.0).clamp(1.0, 128.0);
        let rem = (f("Rem") - step * (now - start) as f32).max(0.0);
        offset = (rem / dur).clamp(0.0, 1.0);
        if int("Applied") == 0 {
            offset += 1.0;
        }
        offset /= 2.0;
    }
    if speed == 0.0 {
        offset = 0.5;
    }
    let mv = movement(n, speed as f64).as_dvec3();
    let at = DVec3::splat(0.5) + mv * (0.5 - offset as f64);
    let at = [at.x as f32, at.y as f32, at.z as f32];
    for (i, stack) in stacks.iter().enumerate() {
        draw.push();
        draw.translate([at[0], 13.0 / 16.0 + i as f32 / 64.0, at[2]]);
        if mv.z != 0.0 {
            draw.rotate_about([0.0, 1.0, 0.0], 90.0, [0.0; 3]);
        }
        draw.rotate_about([1.0, 0.0, 0.0], 90.0, [0.0; 3]);
        draw.scale([0.5; 3]);
        draw.item(stack, mod_api::ItemDisplayContext::Fixed, None, pos.x ^ pos.z ^ i as i32);
        draw.pop();
    }
}

/// Клиент: с какого тика считать ход (по номеру отправки).
fn since(pos: IVec3, seq: i32, now: f64) -> f64 {
    // В сцене Ponder номер — это тик команды.
    if crate::ponder::show::frame().is_some() {
        return f64::from(seq);
    }
    static SEEN: LazyLock<Mutex<HashMap<IVec3, (i32, f64)>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
    let mut g = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    if g.len() > 4096 {
        g.clear();
    }
    match g.get(&pos) {
        Some(&(s, t)) if s == seq => t,
        _ => {
            g.insert(pos, (seq, now));
            now
        }
    }
}

#[cfg(test)]
#[test]
fn saw_denies_external_pull_even_before_abort() {
    use mod_api::__private::{ModPhase, PhaseOwner};
    use mod_api::prelude::ItemsHost;
    use mod_api::{HostTransaction, Identifier, testing::FakeHost};
    mod_api::__private::part_tests::game_thread();
    let _scope = PhaseOwner::scope(ModPhase::World);
    let mut h = FakeHost::new();
    let id = Identifier::parse("create:wheat_flour").unwrap();
    h.registries.resolve_items([id.clone()]).unwrap();
    let s = mod_api::ItemStack::new(h.item_key(&id).unwrap(), 4).unwrap();
    let res = ItemResource::of(&s);
    let dim = String::from("qa:txundo");
    let pos = IVec3::new(72, 0, 40);
    let mut v = Saw::default();
    v.loaded = true;
    v.slots = vec![None; SLOTS];
    v.slots[1] = Some(s.clone());
    with(|m| m.insert((dim.clone(), pos), v));
    let items = Items { dim, pos };
    let r: Result<(), ()> = h.transaction(|h, tx| {
        assert_eq!(items.extract(h, tx, 1, &res, 1), 0);
        Err(())
    });
    assert!(r.is_err());
    assert_eq!(items.amount(&mut h, 1), 4, "выход пилы после отмены");
}

#[cfg(test)]
#[test]
fn package_round_trip_preserves_contents_and_rejects_invalid_slots() {
    use mod_api::testing::FakeHost;
    mod_api::__private::part_tests::game_thread();
    let _scope = mod_api::__private::PhaseOwner::scope(mod_api::__private::ModPhase::World);
    let mut host = FakeHost::new();
    let ids = ["create:cardboard_package_12x12", "minecraft:stone"];
    host.registries.resolve_items(ids.map(|id| Identifier::parse(id).unwrap())).unwrap();
    let mut parcel = stack_of(&host, ids[0], 1).unwrap();
    let mut item = stack_of(&host, ids[1], 4).unwrap();
    crate::package::set_component(&mut item, "minecraft:custom_name", Some(Tag::String("груз".into())));
    crate::package::set_contents(&host, &mut parcel, &[None, Some(item.clone())]);
    let mut saw = Saw::default();
    saw.clear();
    saw.slots[0] = Some(parcel.clone());
    assert!(!apply(&host, &mut saw));
    assert!(saw.slots[0].is_none());
    assert_eq!(saw.slots.iter().flatten().count(),1);
    assert_eq!(saw.slots[1].as_ref().unwrap().to_nbt(&host), item.to_nbt(&host));
    saw.applied = true;
    saw.remaining = 15.25;
    let mut nbt = Compound::new();
    nbt.insert(SAVE_KEY.into(), Tag::Compound(save(&host, &saw)));
    let mut copy = Saw::default();
    load(&host, &nbt, &mut copy);
    assert!(copy.applied);
    assert_eq!(copy.remaining, 15.25);
    assert_eq!(copy.slots, saw.slots);

    crate::package::set_component(&mut parcel, crate::package::CONTENTS, Some(Tag::List(vec![Tag::Compound(Compound::new())])));
    saw.clear();
    saw.slots[0] = Some(parcel.clone());
    assert!(!apply(&host, &mut saw));
    assert_eq!(saw.slots[0], Some(parcel));
}
