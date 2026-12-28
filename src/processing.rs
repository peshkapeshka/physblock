//! Create (MIT) — CreateMixingRecipeGen, CreateCompactingRecipeGen: food liquids.
//! Create (MIT) — ThresholdSwitchBlockEntity.updateCurrentLevel.
//! Промывка материалов: AllFanProcessingTypes.SplashingType, RecipeApplier.applyRecipeOn.
//! Чаша, механический миксер и жернова Create. Порт `BasinBlock`, `BasinBlockEntity`,
//! `BasinInventory`, `BasinRecipe`, `BasinRenderer`, `MechanicalMixerBlockEntity`,
//! `MechanicalMixerRenderer`, `MillstoneBlock` и `MillstoneBlockEntity` из Create (MIT, см.
//! THIRD_PARTY_NOTICES.md).
//! Боковой выпуск жидкостей: `BasinBlockEntity.acceptOutputsInner`,
//! `updateSpoutput` и `tryClearingSpoutputOverflow`.
//! Ручные жидкости: `BasinBlock.useItemOn`, `FluidHelper.tryEmptyItemIntoBE`,
//! `tryFillItemFromBE`, `GenericItemFilling`, `GenericItemEmptying`, `CombinedTankWrapper.drain`.
//!
//! Чаша: 9 слотов входа (каждый предмет — в одном слоте), 9 выхода, два бака входа и два
//! выхода по 1000 мВ. Предметы падают в неё сверху, их кладут воронки и жёлоба; вёдра воды и
//! лавы, флаконы — в баки; пустое ведро или бутылка — набрать; пустой рукой — забрать всё. Фильтр результата — в
//! окошке на боку. Носик сам поворачивается к ремню/депо/жёлобу/чаше под соседней клеткой;
//! ключом — выбрать сторону или закрыть её. Миксер в двух блоках над чашей при ≥30 об/мин
//! смешивает по `create:mixing` и бесформенным рецептам верстака; пресс над ней сжимает по
//! `create:compacting` и «сжатию» верстака 2×2/3×3. Готовое — в выход или через носик.
//!
//! Жернова: предмет сверху/воронкой — внутрь (только если его можно смолоть), по одной штуке
//! за `processing_time` рецепта `create:milling`; скорость — |об/мин| / 16 в тик.
//!
//! Нагрев — горелка всполоха под чашей (`HeatCondition.testBlazeBurner`).

use super::*;
use mod_api::{
    BlockEntityDrawContext, BlockEntityPart, BlockEntityRef, BlockEntitySubmitEvent, BlockEntityTickEvent, BlockEntityTickReply, BlockEntityTicksEvent, BlockEntityUpdateTagEvent,
    BlockPart, ClientHost, Compound, HostTransaction, Identifier, Ingredient, InteractionResult, ItemPlace, ItemResource, ItemStack, ResourceHandler, Tag, Transaction, FLUIDS, ITEMS,
};
use sawing::{chance_of, id_of, stack_of};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use crate::material_potions::Kind as FluidKind;

#[path = "potion_brewing.rs"]
mod brewing;

pub(crate) const BASIN: &str = "create:basin";
pub(crate) const MIXER: &str = "create:mechanical_mixer";
pub(crate) const MILLSTONE: &str = "create:millstone";

// ───────────────────────── рецепты ─────────────────────────

/// Какая жидкость подходит (`SizedFluidIngredient`: `neoforge:single` или `neoforge:tag`).
#[derive(Clone)]
pub(crate) enum FluidMatch {
    Id(String),
    Tag(String),
    Exact(Vec<FluidKind>),
}

/// Жидкий ингредиент: что и сколько мВ.
#[derive(Clone)]
pub(crate) struct FluidIng {
    pub(crate) m: FluidMatch,
    pub(crate) amount: u32,
}

impl FluidIng {
    fn test(&self, host: &dyn Host, fluid: &FluidKind) -> bool {
        match &self.m {
            FluidMatch::Id(id) => fluid.matches_plain(host, id),
            FluidMatch::Tag(t) => fluid.is_plain() && host.fluid_in_tag(fluid.id(), t) == Some(true),
            FluidMatch::Exact(kinds) => kinds.iter().any(|k| k.compatible(host, fluid)),
        }
    }
}

#[derive(Clone)]
pub(crate) struct Rec {
    pub(crate) ings: Vec<Ingredient>,
    /// Результат и шанс (`ProcessingOutput`).
    pub(crate) out: Vec<(ItemStack, f32)>,
    pub(crate) time: u32,
    /// `heat_requirement`: 0 — нет, 1 — `heated`, 2 — `superheated`.
    pub(crate) heat: u8,
    /// Жидкие ингредиенты.
    pub(crate) fluids: Vec<FluidIng>,
    /// Жидкие результаты: (жидкость, мВ).
    pub(crate) fluid_out: Vec<(FluidKind, u32)>,
}

impl Rec {
    fn items(ings: Vec<Ingredient>, out: Vec<(ItemStack, f32)>, time: u32) -> Self {
        Rec { ings, out, time, heat: 0, fluids: Vec::new(), fluid_out: Vec::new() }
    }
}

#[derive(Default)]
struct Cache {
    milling: Vec<Rec>,
    rolling: Vec<Rec>,
    charging: Vec<(Ingredient, crate::addons::crafts::coil::Charging)>,
    burning: Vec<(FluidIng, i32, bool)>,
    crushing: Vec<Rec>,
    splashing: Vec<Rec>,
    haunting: Vec<Rec>,
    pressing: Vec<Rec>,
    mixing: Vec<Rec>,
    compacting: Vec<Rec>,
}

/// Таблицы и номер настроек (`cfg::revision`), при которых они собраны.
static CACHE: Mutex<Option<(u32, Arc<Cache>)>> = Mutex::new(None);
static RECIPE_GENERATION: AtomicU64 = AtomicU64::new(0);

/// Grows each time recipes are read anew.
pub(crate) fn recipe_generation() -> u64 {
    RECIPE_GENERATION.load(Ordering::Acquire)
}

fn ingredient(host: &dyn ServerHost, json: &str) -> Option<Ingredient> {
    host.recipe_ingredient(json).ok().flatten()
}

/// Raw Create serializers leave custom ingredients to the owning mod, while
/// Host::recipe_ingredient only parses item ids, item tags and flat lists.
fn machine_ingredient(host: &dyn Host, value: &mod_api::serde_json::Value) -> Option<Ingredient> {
    if value.get("type").and_then(|v| v.as_str()) != Some("neoforge:block_tag") {
        return host.recipe_ingredient(&value.to_string()).ok().flatten();
    }
    if value.as_object()?.len() != 2 {
        return None;
    }
    let tag = Identifier::parse(value.get("tag")?.as_str()?).ok()?.to_string();
    // BlockTagIngredient projects the actual tagged blocks through Block.asItem.
    // This is not an item-tag alias; world packs can change membership on reload.
    let mut seen = std::collections::HashSet::new();
    let items = host.block_keys().into_iter()
        .filter(|&block| host.block_in_tag(block, &tag) == Some(true))
        .filter_map(|block| host.block_item(block))
        .filter(|item| seen.insert(*item))
        .map(|item| item.id(host))
        .filter(|item| item != "minecraft:air")
        .collect();
    Some(Ingredient::of(items))
}

/// Рецепт обработки Create из JSON (`ProcessingRecipe`). None — с неизвестной жидкостью или
/// предметом.
pub(crate) fn processing(host: &dyn Host, r: &mod_api::Recipe) -> Option<Rec> {
    let j = &r.json;
    let mut ings = Vec::new();
    let mut fluids = Vec::new();
    for i in j.get("ingredients")?.as_array()? {
        if let Some(amount) = i.get("amount").and_then(|v| v.as_u64()) {
            if i.get("components").is_some() || !(1..=u64::from(u32::MAX)).contains(&amount) {
                return None; // Do not broaden a component-bearing recipe into a plain match.
            }
            let m = if let Some(f) = i.get("fluid").and_then(|v| v.as_str()) {
                host.fluid_key(f)?;
                FluidMatch::Id(f.to_owned())
            } else {
                FluidMatch::Tag(i.get("tag")?.as_str()?.to_owned())
            };
            fluids.push(FluidIng { m, amount: amount as u32 });
            continue;
        }
        ings.push(machine_ingredient(host, i)?);
    }
    let mut out = Vec::new();
    let mut fluid_out = Vec::new();
    for r in j.get("results")?.as_array()? {
        if let Some(amount) = r.get("amount").and_then(|v| v.as_u64()) {
            let id = r.get("id")?.as_str()?;
            if r.get("components").is_some() || !(1..=i32::MAX as u64).contains(&amount) {
                return None;
            }
            host.fluid_key(id)?;
            fluid_out.push((FluidKind::plain(id), amount as u32));
            continue;
        }
        let text = r.to_string();
        out.push((host.recipe_result(&text).ok().flatten()?, chance_of(&text) as f32));
    }
    let time = j.get("processing_time").and_then(|v| v.as_f64()).unwrap_or(0.0).max(0.0) as u32;
    let heat = match j.get("heat_requirement").and_then(|v| v.as_str()) {
        Some("heated") => 1,
        Some("superheated") => 2,
        _ => 0,
    };
    let some_in = !ings.is_empty() || !fluids.is_empty();
    let some_out = !out.is_empty() || !fluid_out.is_empty();
    (some_in && some_out).then_some(Rec { ings, out, time, heat, fluids, fluid_out })
}

// JEI consumes exactly the published raw machine entries that the live
// machines can represent; no independent display-only recipe parser.
pub(crate) fn registered_machine_recipe(host: &dyn Host, kind: &str, raw: &mod_api::Recipe) -> Option<Rec> {
    let rec=processing(host,raw)?;
    let item_machine = rec.ings.len()==1 && rec.fluids.is_empty() && rec.fluid_out.is_empty();
    match kind {
        "create:pressing" | crate::addons::crafts::ROLLING if item_machine && rec.out.len()==1 && rec.out[0].1==1. => Some(rec),
        "create:haunting" | "create:milling" | "create:crushing" | "create:splashing" if item_machine => Some(rec),
        "create:mixing" | "create:compacting" => Some(rec),
        // SawBlockEntity's native cutting path consumes the first item
        // ingredient; only show its representable one-input raw recipes.
        "create:cutting" if item_machine => Some(rec),
        _=>None,
    }
}

// Horizon 7ec cannot register another mod's neoforge:tag_empty handler.
// Recover only exact not(tag_empty) recipes on the published server data stack.
// Respect replacement packs and never shadow a registered recipe.
fn conditional_crushing_tag(json: &mod_api::serde_json::Value) -> Option<&str> {
    if json.get("type")?.as_str()? != "create:crushing" {return None;}
    let [gate]=json.get("neoforge:conditions")?.as_array()?.as_slice() else {return None};
    let test=gate.get("value")?;
    if gate.get("type")?.as_str()? != "neoforge:not" || gate.as_object()?.len()!=2
        || test.get("type")?.as_str()? != "neoforge:tag_empty" || test.as_object()?.len()!=2 {return None;}
    let tag=test.get("tag")?.as_str()?;
    let [ingredient]=json.get("ingredients")?.as_array()?.as_slice() else {return None};
    (ingredient.as_str()?.strip_prefix('#')? == tag).then_some(tag)
}

fn conditional_crushing(h:&dyn Host, loaded:&[mod_api::Recipe], list:&mut Vec<Rec>) {
    for metal in ["aluminum","lead","nickel","osmium","platinum","quicksilver","silver","tin","uranium"] {
        let Ok(output)=Identifier::parse(&format!("create:crushed_raw_{metal}")) else {continue};
        if h.item_key(&output).is_none() {continue;}
        for file in [format!("{metal}_ore"),format!("raw_{metal}"),format!("raw_{metal}_block")] {
            let name=format!("create:crushing/{file}");
            if loaded.iter().any(|r| r.id==name) {continue;}
            let Ok(path)=Identifier::parse(&format!("create:recipe/crushing/{file}.json")) else {continue};
            let Some(bytes)=h.resource(mod_api::PackType::ServerData,&path) else {continue};
            let Ok(json)=mod_api::serde_json::from_slice(&bytes) else {continue};
            if conditional_crushing_tag(&json).is_none() {continue;}
            let raw=mod_api::Recipe::new(name,"create:crushing",Arc::new(json));
            if let Some(rec)=registered_machine_recipe(h,"create:crushing",&raw)
                && !rec.ings[0].items.is_empty() { list.push(rec); }
        }
    }
}

#[test]
fn optional_ores_require_one_matching_negated_empty_tag() {
    let mut json:mod_api::serde_json::Value=mod_api::serde_json::from_str(include_str!("../data/create/recipe/crushing/raw_silver.json")).unwrap();
    assert_eq!(conditional_crushing_tag(&json),Some("c:raw_materials/silver"));
    json["neoforge:conditions"][0]["value"]["tag"]="c:raw_materials/tin".into();
    assert!(conditional_crushing_tag(&json).is_none());
    json["neoforge:conditions"]=mod_api::serde_json::json!([]);
    assert!(conditional_crushing_tag(&json).is_none());
}

fn build(host: &dyn ServerHost) -> Cache {
    let mut c = Cache::default();
    for (kind,list) in [
        ("create:haunting",&mut c.haunting),("create:pressing",&mut c.pressing),
        ("create:milling",&mut c.milling),("create:crushing",&mut c.crushing),
        ("create:splashing",&mut c.splashing),("create:mixing",&mut c.mixing),
        ("create:compacting",&mut c.compacting),(crate::addons::crafts::ROLLING,&mut c.rolling),
    ] {
        let loaded=host.recipes_of_type(kind);
        list.extend(loaded.iter().filter_map(|r|registered_machine_recipe(host,kind,r)));
        if kind=="create:crushing" { conditional_crushing(host,&loaded,list); }
    }
    c.charging = host.recipes_of_type(crate::addons::crafts::CHARGING).iter().filter_map(|r| {
        let number = |k: &str| r.json.get(k).and_then(|v| v.as_i64()).and_then(|v| i32::try_from(v).ok());
        let rec = processing(host, r)?;
        let ([ing], [(result, _)]) = (rec.ings.as_slice(), rec.out.as_slice()) else { return None };
        let result = result.clone();
        Some((ing.clone(), crate::addons::crafts::coil::Charging { energy: number("energy")?, rate: number("max_charge_rate")?, result }))
    }).collect();
    c.burning = host.recipes_of_type(crate::addons::crafts::BURNING).iter().filter_map(|r| {
        let ing = r.json.get("ingredients")?.as_array()?.first()?;
        let text = |k: &str| ing.get(k).and_then(|v| v.as_str()).map(str::to_owned);
        let m = text("fluid").map(FluidMatch::Id).or_else(|| text("tag").map(FluidMatch::Tag))?;
        let time = r.json.get("burn_time")?.as_i64().and_then(|n| i32::try_from(n).ok())?;
        Some((FluidIng { m, amount: 1000 }, time, r.json.get("superheated").and_then(|v| v.as_bool()) == Some(true)))
    }).collect();
    // Рецепты верстака: «сжатие» 2×2/3×3 одинаковых — прессу (`canCompress`), остальные
    // бесформенные из двух и больше — миксеру (`allowShapelessInMixer`).
    for r in host.recipes_of_type("minecraft:crafting").iter() {
        let ty = r.json.get("type").and_then(|v| v.as_str()).unwrap_or_default();
        let n = r.ingredients.len();
        if r.results.is_empty() || n == 0 || r.id.ends_with("_manual_only") {
            // AllRecipeTypes.CAN_BE_AUTOMATED excludes these crafting IDs.
            continue;
        }
        let shapeless = ty == "minecraft:crafting_shapeless";
        let same = r.ingredients.iter().all(|i| *i == r.ingredients[0]);
        let square = match r.json.get("pattern").and_then(|v| v.as_array()) {
            Some(rows) => {
                let rows: Vec<&str> = rows.iter().filter_map(|v| v.as_str()).collect();
                let k = rows.len();
                (k == 2 || k == 3) && rows.iter().all(|row| row.chars().count() == k && !row.contains(' '))
            }
            None => false,
        };
        let out: Vec<(ItemStack, f32)> = r.results.iter().map(|s| (s.clone(), 1.0)).collect();
        if cfg::ALLOW_SHAPED_SQUARE_IN_PRESS.get() && (n == 4 || n == 9) && same && (shapeless || (ty == "minecraft:crafting_shaped" && square)) {
            c.compacting.push(Rec::items(r.ingredients.clone(), out, 0));
        } else if shapeless && n >= 2 && cfg::ALLOW_SHAPELESS_IN_MIXER.get() {
            c.mixing.push(Rec::items(r.ingredients.clone(), out, 0));
        }
    }
    order_basin_recipes(&mut c.mixing);
    order_basin_recipes(&mut c.compacting);
    // MechanicalMixerBlockEntity appends PotionMixingRecipes after its
    // ordinary matching list. Fluid count does not raise brewing priority.
    if cfg::ALLOW_BREWING_IN_MIXER.get() {
        c.mixing.extend(brewing::recipes(host));
    }
    c
}

fn order_basin_recipes(recipes: &mut [Rec]) {
    // BasinOperatingBlockEntity.getMatchingRecipes sorts by the number of
    // item entries; Recipe.getIngredients does not include fluid ingredients.
    recipes.sort_by_key(|r| std::cmp::Reverse(r.ings.len()));
}

fn cache(host: &dyn ServerHost) -> Arc<Cache> {
    let mut g = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    let now = cfg::revision();
    if g.as_ref().is_none_or(|(at, _)| *at != now) {
        *g = Some((now, Arc::new(build(host))));
    }
    g.as_ref().unwrap().1.clone()
}

/// `ProcessingOutput.rollOutput` для каждого результата.
pub(crate) fn roll(rec: &Rec) -> Vec<ItemStack> {
    let mut v = Vec::new();
    for (s, chance) in &rec.out {
        let mut n = s.count();
        if *chance < 1.0 {
            for _ in 0..s.count() {
                if fx::rand() as f32 > *chance {
                    n -= 1;
                }
            }
        }
        let mut x = s.clone();
        if n > 0 && x.set_count(n).is_ok() {
            v.push(x);
        }
    }
    v
}

/// Рецепт помола (`create:milling`) для `input`.
fn milling(host: &dyn ServerHost, input: &ItemStack) -> Option<Rec> {
    cache(host).milling.iter().find(|r| r.ings[0].test(host, input)).cloned()
}

/// What the tesla coil of Crafts & Additions makes of `input`.
pub(crate) fn charging(host: &dyn ServerHost, input: &ItemStack) -> Option<crate::addons::crafts::coil::Charging> {
    cache(host).charging.iter().find(|(i, _)| i.test(host, input)).map(|(_, c)| c.clone())
}

/// How long a bucket of `fluid` burns in the liquid blaze burner of Crafts & Additions, and whether superheated.
pub(crate) fn burning(host: &dyn ServerHost, fluid: &str) -> Option<(i32, bool)> {
    let kind = FluidKind::plain(fluid);
    cache(host).burning.iter().find(|(f, ..)| f.test(host, &kind)).map(|(_, t, s)| (*t, *s))
}

/// What a millstone or the rolling mill of Crafts & Additions makes of `input`.
fn mill_recipe(host: &dyn ServerHost, rolls: bool, input: &ItemStack) -> Option<Rec> {
    if !rolls {
        return milling(host, input);
    }
    let mut r = cache(host).rolling.iter().find(|r| r.ings[0].test(host, input)).cloned()?;
    r.time = crate::cfg::CRAFTS_ROLLING_MILL_DURATION.get() as _;
    Some(r)
}

/// Рецепт дробления: `create:crushing`, иначе помола (`CrushingWheelControllerBlockEntity.findRecipe`).
pub(crate) fn crushing(host: &dyn ServerHost, input: &ItemStack) -> Option<Rec> {
    let c = cache(host);
    c.crushing.iter().chain(c.milling.iter()).find(|r| r.ings[0].test(host, input)).cloned()
}

/// Материалы в струе воды (AllFanProcessingTypes.SplashingType).
pub(crate) fn splashing(host: &dyn ServerHost, input: &ItemStack) -> Option<Rec> {
    cache(host).splashing.iter().find(|r| r.ings.first().is_some_and(|i| i.test(host, input))).cloned()
}

pub(crate) fn haunting(host: &dyn ServerHost, input: &ItemStack) -> Option<Rec> {
    cache(host).haunting.iter().find(|r| r.ings[0].test(host, input)).cloned()
}

fn pressing_match<T>(host: &dyn ServerHost, input: &ItemStack, match_found: impl FnOnce(&Rec) -> T) -> Option<T> {
    cache(host).pressing.iter().find(|r| r.ings[0].test(host, input)).map(match_found)
}

pub(crate) fn can_press(host: &dyn ServerHost, input: &ItemStack) -> bool {
    pressing_match(host, input, |_| ()).is_some()
}

pub(crate) fn pressed(host: &dyn ServerHost, input: &ItemStack) -> Option<ItemStack> {
    pressing_match(host, input, |r| r.out[0].0.clone())
}

/// RecipeApplier.applyRecipeOn: отдельный бросок на каждый предмет в стопке;
/// складывать только одинаковые результаты до их настоящего предела.
pub(crate) fn roll_fan(host: &dyn Host, rec: &Rec, count: u32) -> Vec<ItemStack> {
    let mut out: Vec<ItemStack> = Vec::new();
    for _ in 0..count {
        for mut item in roll(rec) {
            let mut left = item.count();
            let max = max_of(host, &item);
            for prev in &mut out {
                if left == 0 { break; }
                if prev.is_stackable_with(&item) {
                    let n = left.min(max.saturating_sub(prev.count()));
                    if n > 0 && prev.set_count(prev.count() + n).is_ok() { left -= n; }
                }
            }
            if left > 0 && item.set_count(left).is_ok() {
                out.push(item);
            }
        }
    }
    out
}

// ───────────────────────── инвентари ─────────────────────────

fn max_of(host: &dyn Host, s: &ItemStack) -> u32 {
    host.max_stack_size(s.item()).unwrap_or(64).max(1)
}

/// `ItemHandlerHelper.insertItemStacked`: сначала к таким же, потом в пустые. Остаток — назад.
fn insert_stacked(host: &dyn Host, slots: &mut [Option<ItemStack>], s: ItemStack) -> Option<ItemStack> {
    let max = max_of(host, &s);
    let mut left = s.count();
    for slot in slots.iter_mut() {
        if left == 0 {
            break;
        }
        if let Some(o) = slot
            && o.is_stackable_with(&s)
            && o.count() < max
        {
            let n = left.min(max - o.count());
            if o.set_count(o.count() + n).is_ok() {
                left -= n;
            }
        }
    }
    for slot in slots.iter_mut() {
        if left == 0 {
            break;
        }
        if slot.is_none() {
            let n = left.min(max);
            let mut x = s.clone();
            if x.set_count(n).is_ok() {
                *slot = Some(x);
                left -= n;
            }
        }
    }
    if left == 0 {
        return None;
    }
    let mut x = s;
    x.set_count(left).ok()?;
    Some(x)
}

fn save_list(host: &dyn Host, l: &[Option<ItemStack>]) -> Tag {
    Tag::List(l.iter().map(|x| Tag::Compound(x.as_ref().and_then(|st| st.to_nbt(host)).unwrap_or_default())).collect())
}

fn load_list(host: &dyn Host, c: &Compound, key: &str, n: usize) -> Vec<Option<ItemStack>> {
    let mut v = vec![None; n];
    if let Some(Tag::List(l)) = c.get(&key.into()) {
        for (i, t) in l.iter().enumerate().take(n) {
            if let Tag::Compound(x) = t {
                v[i] = ItemStack::from_nbt(host, x);
            }
        }
    }
    v
}

/// Что видят клиенты: id и число штук.
/// Клиент: предметы (id, число) и жидкости чаши.
pub(crate) fn client_contents(nbt: &Compound) -> (Vec<(String, i32)>, Vec<(FluidKind, u32)>) {
    let show = nbt.get(&BASIN_SHOW.into());
    let list = |k: &str| match show.and_then(|c| c.get(k)) {
        Some(Tag::List(l)) => l.iter().cloned().collect(),
        _ => Vec::new(),
    };
    let items = list("Items")
        .iter()
        .filter_map(|t| match (t.get("Id"), t.get("Count")) {
            (Some(Tag::String(id)), Some(Tag::Int(n))) => Some((id.to_string_lossy(), *n)),
            _ => None,
        })
        .collect();
    (items, list("Tanks").iter().filter_map(tank_load).collect())
}

fn show_list(host: &dyn Host, l: &[Option<ItemStack>]) -> Tag {
    Tag::List(
        l.iter()
            .flatten()
            .map(|s| Tag::compound(vec![("Id", Tag::String(id_of(host, s).as_str().into())), ("Count", Tag::Int(s.count() as i32))]))
            .collect(),
    )
}

/// Предметы-сущности, лёгшие в коробку `lo..hi` (не летят вверх).
fn landed(host: &dyn ServerHost, level: LevelRef, lo: DVec3, hi: DVec3) -> Vec<(EntityRef, ItemStack)> {
    let mut v = Vec::new();
    let grid = crate::plotent::Grid::at(host, level, lo.floor().as_ivec3());
    for ent in grid.entities(host, level, lo, hi) {
        let Some(item) = host.item_entity(ent) else { continue };
        let Some(c) = grid.position(host, ent) else { continue };
        if c.x < lo.x || c.x > hi.x || c.z < lo.z || c.z > hi.z {
            continue;
        }
        if grid.velocity(host, ent).is_some_and(|v| v.y > 0.05) {
            continue;
        }
        if let Some(s) = item.stack(&*host) {
            v.push((ent, s));
        }
    }
    v
}

/// Отдать предметы-сущности остаток (или убрать её).
fn leave(host: &mut dyn ServerHost, ent: EntityRef, rest: Option<ItemStack>) {
    match rest {
        None => {
            let _ = ent.discard(host);
        }
        Some(r) => {
            if let Some(item) = host.item_entity(ent) {
                let _ = item.set_stack(host, r);
            }
        }
    }
}

pub(crate) fn drop_all(host: &mut dyn ServerHost, level: LevelRef, p: IVec3, items: Vec<ItemStack>) {
    let at = p.as_dvec3() + 0.5;
    for s in items {
        let v = [fx::rand() * 0.2 - 0.1, 0.2, fx::rand() * 0.2 - 0.1];
        let _ = level.spawn_item_with_motion(host, at.x, at.y, at.z, s, v, 10);
    }
}

fn give_all(host: &mut dyn ServerHost, click: &mod_api::BlockClick<'_>, level: LevelRef, items: Vec<ItemStack>) {
    let Some(player) = host.player(click.player) else { return };
    let p = IVec3::from_array(click.pos);
    let any = !items.is_empty();
    for s in items {
        if player.give_stack(host, s.clone()).is_err() {
            drop_all(host, level, p, vec![s]);
        }
    }
    if any {
        let at = p.as_dvec3() + 0.5;
        let pitch = 1.0 + fx::rand() as f32;
        let _ = level.play_sound(host, "minecraft:entity.item.pickup", at.to_array(), mod_api::SoundSource::Players, 0.2, pitch);
    }
}

// ───────────────────────── чаша ─────────────────────────

const BASIN_SAVE: &str = "PbBasin";
const BASIN_SHOW: &str = "PbBasinShow";
/// Объём бака (`SmartFluidTankBehaviour`, 1000 мВ).
const TANK: u32 = 1000;
/// Порядок перебора сторон носика (`Iterate.horizontalDirections`): последняя подходящая — его.
const SIDES: [IVec3; 4] = [IVec3::Z, IVec3::NEG_X, IVec3::NEG_Z, IVec3::X];

type Tank = Option<(FluidKind, u32)>;

// BasinBlockEntity.acceptOutputsInner only tests for the presence of a
// horizontal receiver; capacity is checked later while clearing the buffer.
#[derive(Clone, Copy)]
struct Outlet {
    facing: IVec3,
    items: bool,
    fluid: bool,
}

impl Default for Outlet {
    fn default() -> Self {
        Self { facing: IVec3::NEG_Y, items: false, fluid: false }
    }
}

#[derive(Clone)]
struct Basin {
    loaded: bool,
    entity: Option<BlockEntityRef>,
    /// `getHeatLevel`: уровень горелки под чашей (0 — нет … 4 — `seething`).
    heat: u8,
    input: Vec<Option<ItemStack>>,
    output: Vec<Option<ItemStack>>,
    /// Баки: 0–1 — вход (`inputTank`), 2–3 — выход (`outputTank`).
    tanks: [Tank; 4],
    /// Фильтр результата (id предмета).
    filter: Option<ItemStack>,
    /// Сторона носика, выбранная ключом, и закрытые ключом.
    preferred: Option<IVec3>,
    disabled: Vec<IVec3>,
    /// Готовое, ждущее выхода через носик (`spoutputBuffer`).
    overflow: Vec<ItemStack>,
    overflow_fluid: Vec<(FluidKind, u32)>,
    /// Куда смотрит носик (вниз — без носика).
    facing: IVec3,
    /// Вылетевшее из носика: id и тик (клиенту на анимацию).
    shown_out: Vec<String>,
    /// `visualizedOutputFluids` and when they left.
    shown_fluids: Vec<FluidKind>,
    fluids_at: i64,
    shown_at: i64,
    /// Миксер над ней мешает (ингредиенты кружатся).
    spin: bool,
    /// Содержимое сменилось (машина над ней проверит рецепт).
    changed: bool,
    save: bool,
    sync: bool,
    /// Счётчик «ленивого» тика (`lazyTick`) и запасной проверки рецепта.
    lazy: i32,
    backup: i32,
    /// Сигнал компаратора в прошлый раз.
    signal: i32,
}

impl Default for Basin {
    fn default() -> Self {
        Basin {
            loaded: false,
            entity: None,
            heat: 0,
            input: vec![None; 9],
            output: vec![None; 9],
            tanks: Default::default(),
            filter: None,
            preferred: None,
            disabled: Vec::new(),
            overflow: Vec::new(),
            overflow_fluid: Vec::new(),
            facing: IVec3::NEG_Y,
            shown_out: Vec::new(),
            shown_fluids: Vec::new(),
            fluids_at: i64::MIN / 2,
            shown_at: 0,
            spin: false,
            changed: false,
            save: false,
            sync: false,
            lazy: 0,
            backup: 20,
            signal: -1,
        }
    }
}

impl Basin {
    fn fresh() -> Self {
        Basin::default()
    }
    fn empty(&self) -> bool {
        self.input.iter().chain(self.output.iter()).all(|s| s.is_none()) && self.tanks.iter().all(|t| t.is_none())
    }
    /// `canContinueProcessing`: носику нечего выдавать.
    fn can_continue(&self) -> bool {
        self.overflow.is_empty() && self.overflow_fluid.is_empty()
    }
    fn touched(&mut self) {
        self.changed = true;
        self.save = true;
        self.sync = true;
    }
    /// `BasinInventory.insertItem`: предмет — только в свой слот или в первый пустой.
    fn insert(&mut self, host: &dyn Host, s: ItemStack, slot: Option<usize>) -> Option<ItemStack> {
        let same = self.input.iter().position(|x| x.as_ref().is_some_and(|x| x.is_stackable_with(&s)));
        let target = match same {
            Some(i) => i,
            None => {
                // Нет свободного слота — всё остаётся остатком (прежний `?` давал None, «принято всё»).
                let Some(i) = self.input.iter().position(|x| x.is_none()) else {
                    return Some(s);
                };
                // Чужой слот того же предмета или не первый пустой — отказ.
                if self.input.iter().any(|x| x.as_ref().is_some_and(|x| x.item() == s.item())) {
                    return Some(s);
                }
                i
            }
        };
        if slot.is_some_and(|sl| sl != target) {
            return Some(s);
        }
        let max = max_of(host, &s);
        let have = self.input[target].as_ref().map_or(0, |x| x.count());
        let n = s.count().min(max.saturating_sub(have));
        if n == 0 {
            return Some(s);
        }
        let mut put = s.clone();
        if put.set_count(have + n).is_err() {
            return Some(s);
        }
        self.input[target] = Some(put);
        self.touched();
        if n == s.count() {
            return None;
        }
        let mut rest = s;
        let left = rest.count() - n;
        let _ = rest.set_count(left);
        Some(rest)
    }
}

/// Налить в баки `tanks` (каждый — одна жидкость; та же жидкость — в свой бак, новая — в
/// пустой). Сколько вошло.
fn fill(host: &dyn Host, tanks: &mut [Tank], fluid: &FluidKind, amount: u32, simulate: bool) -> u32 {
    if let Some(i) = tanks.iter().position(|t| t.as_ref().is_some_and(|(f, _)| f.compatible(host, fluid))) {
        let Some((_, have)) = tanks[i].as_mut() else { return 0 };
        let n = amount.min(TANK - (*have).min(TANK));
        if !simulate {
            *have += n;
        }
        return n;
    }
    let Some(i) = tanks.iter().position(|t| t.is_none()) else { return 0 };
    let n = amount.min(TANK);
    if !simulate && n > 0 {
        tanks[i] = Some((fluid.clone(), n));
    }
    n
}

static BASINS: Mutex<Option<HashMap<(String, IVec3), Basin>>> = Mutex::new(None);

fn basins<R>(f: impl FnOnce(&mut HashMap<(String, IVec3), Basin>) -> R) -> R {
    let mut g = BASINS.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(HashMap::new))
}

fn with_basin<R>(dim: &str, p: IVec3, f: impl FnOnce(&mut Basin) -> R) -> Option<R> {
    basins(|m| m.get_mut(&(dim.to_owned(), p)).map(f))
}

/// Высыпать предметы чаши (`BasinMovementBehaviour.dump`): жидкости остаются. `None` — чаши нет.
pub(crate) fn dump_basin(dim: &str, p: IVec3) -> Option<Vec<ItemStack>> {
    with_basin(dim, p, |b| {
        let out: Vec<_> = b.input.iter_mut().chain(b.output.iter_mut()).filter_map(Option::take).collect();
        if !out.is_empty() {
            b.touched();
        }
        out
    })
}

/// Вернуть то, что не удалось высыпать.
pub(crate) fn refill_basin(dim: &str, p: IVec3, items: Vec<ItemStack>) {
    with_basin(dim, p, |b| {
        for s in items {
            if let Some(slot) = b.input.iter_mut().chain(b.output.iter_mut()).find(|s| s.is_none()) {
                *slot = Some(s);
            }
        }
        b.touched();
    });
}

/// Фильтр чаши пропускает первый результат рецепта (`BasinRecipe.match`).
/// `filtering.test`: фильтр целиком (списки и атрибуты); жидкость — по её ведру.
fn filter_ok(host: &dyn ServerHost, b: &Basin, rec: &Rec) -> bool {
    let Some(f) = &b.filter else { return true };
    let Some(level) = level_of(host, host.dimension()) else { return false };
    if let Some((s, _)) = rec.out.first() {
        return crate::filters::test(host, level, Some(f), s);
    }
    if let Some((fl, _)) = rec.fluid_out.first() {
        return crate::filters::test_fluid_kind(host, Some(f), fl);
    }
    true
}

pub(crate) fn observed_tanks(dim: &str, pos: IVec3) -> Vec<(Option<(String, u32)>, u32)> {
    with_basin(dim, pos, |b| b.tanks.iter().map(|t|
        (t.as_ref().map(|(f, n)| (f.id().to_owned(), *n)), TANK)).collect()).unwrap_or_default()
}

/// `BasinRecipe.apply`: хватает ли ингредиентов (предметы из входа и выхода, жидкости из всех
/// баков) и места для результата; `consume` — ещё и забрать/положить. Носик вбок — готовое в
/// его буфер; жидкость при наличии подходящего приёмника тоже идёт в буфер,
/// иначе остаётся в выходных баках.
fn basin_apply(host: &dyn Host, b: &mut Basin, rec: &Rec, outlet: Outlet, consume: bool) -> bool {
    // `HeatCondition.testBlazeBurner`: нагрев — от «угасающей» (2), перегрев — «пылающая» (4).
    match rec.heat {
        1 if b.heat < 2 => return false,
        2 if b.heat < 4 => return false,
        _ => {}
    }
    let slots: Vec<Option<ItemStack>> = b.input.iter().chain(b.output.iter()).cloned().collect();
    let mut taken = vec![0u32; slots.len()];
    for ing in &rec.ings {
        let found = (0..slots.len()).find(|&i| slots[i].as_ref().is_some_and(|s| s.count() > taken[i] && ing.test(host, s)));
        let Some(i) = found else { return false };
        taken[i] += 1;
    }
    // Жидкости: сначала баки выхода (`CombinedTankWrapper(outputTank, inputTank)`).
    let mut tanks = b.tanks.clone();
    for fi in &rec.fluids {
        let mut need = fi.amount;
        for i in [2, 3, 0, 1] {
            let Some((f, a)) = tanks[i].as_mut() else { continue };
            if !fi.test(host, f) {
                continue;
            }
            let d = need.min(*a);
            *a -= d;
            need -= d;
            if *a == 0 {
                tanks[i] = None;
            }
            if need == 0 {
                break;
            }
        }
        if need != 0 {
            return false;
        }
    }
    let mut input = b.input.clone();
    let mut output = b.output.clone();
    for (i, t) in taken.iter().enumerate() {
        if *t == 0 {
            continue;
        }
        let slot = if i < 9 { &mut input[i] } else { &mut output[i - 9] };
        if let Some(s) = slot.as_mut() {
            let left = s.count() - t;
            if left == 0 {
                *slot = None;
            } else {
                let _ = s.set_count(left);
            }
        }
    }
    // Pinned Java 6.0.10-280 calls getRemainingItems on a DummyCraftingContainer
    // constructed with inherited grid size 0x0. asCraftInput() is EMPTY even
    // when its private list contains full buckets. No container is produced
    // here by the ordinary recipe; a workbench behaves differently.
    let outs = roll(rec);
    let down = outlet.facing == IVec3::NEG_Y;
    if down {
        for o in &outs {
            if insert_stacked(host, &mut output, o.clone()).is_some() {
                return false;
            }
        }
    } else if !outs.is_empty() && !outlet.items {
        return false;
    }
    let queue_fluid = !down && outlet.fluid;
    if !queue_fluid {
        for (f, n) in &rec.fluid_out {
            if fill(host, &mut tanks[2..4], f, *n, false) != *n {
                return false;
            }
        }
    }
    if !consume {
        return true;
    }
    b.input = input;
    b.output = output;
    b.tanks = tanks;
    if !down {
        b.overflow.extend(outs);
    }
    if queue_fluid {
        b.overflow_fluid.extend(rec.fluid_out.iter().cloned());
    }
    b.touched();
    true
}

/// `BasinRecipe.match`: фильтр и `apply` без изменений.
fn basin_match(host: &dyn ServerHost, b: &mut Basin, rec: &Rec, outlet: Outlet) -> bool {
    filter_ok(host, b, rec) && basin_apply(host, b, rec, outlet, false)
}

fn state_at(host: &dyn Host, level: LevelRef, p: IVec3) -> String {
    level.block_state(host, p.to_array()).and_then(|b| host.block_state_string(b)).unwrap_or_default()
}

fn dir_name(d: IVec3) -> &'static str {
    match (d.x, d.y, d.z) {
        (0, 0, 1) => "south",
        (0, 0, -1) => "north",
        (1, 0, 0) => "east",
        (-1, 0, 0) => "west",
        (0, 1, 0) => "up",
        _ => "down",
    }
}

fn dir_of(name: &str) -> IVec3 {
    match name {
        "south" => IVec3::Z,
        "north" => IVec3::NEG_Z,
        "east" => IVec3::X,
        "west" => IVec3::NEG_X,
        "up" => IVec3::Y,
        _ => IVec3::NEG_Y,
    }
}

/// `BasinBlock.canOutputTo`: сбоку пусто, а под ним — ремень (не едущий в чашу), депо, жёлоб,
/// воронка или другая чаша.
fn can_output_to(host: &dyn Host, dim: &str, level: LevelRef, p: IVec3, d: IVec3) -> bool {
    let nb = p + d;
    let nb_state = state_at(host, level, nb);
    if kinetics::block_of(&nb_state).ends_with("_funnel") {
        if kinetics::prop(&nb_state, "facing").map(dir_of) == Some(d) {
            return false;
        }
    } else if mech::cell_boxes(host, level, nb).is_some_and(|b| !b.is_empty()) {
        return false;
    }
    let out = nb - IVec3::Y;
    let out_state = state_at(host, level, out);
    let id = kinetics::block_of(&out_state);
    if id == "create:belt"
        && let Some(belt) = kinetics::parse_belt(&out_state)
    {
        let speed = mech::speed_at(dim, out) as f32;
        return speed == 0.0 || beltinv::movement_facing(&belt, speed) != -d;
    }
    sawing::direct_input(id) && crate::chute::direct(host, level, out) || id == BASIN
}

/// Check real receivers outside BASINS: the item-capability provider for a
/// Basin also reads that map and would otherwise lock it recursively.
fn outlet_at(host: &mut dyn ServerHost, level: LevelRef, p: IVec3, face: IVec3) -> Outlet {
    let empty = Outlet { facing: face, ..Outlet::default() };
    if face.y != 0 { return empty; }
    let target = p - IVec3::Y + face;
    if host.block_entity(level, target.to_array()).is_none() { return empty; }
    if is_basin(&*host, level, target) {
        // This registered block entity combines its accessible input/output
        // tanks in Java. No probing via insertion (which may mutate it).
        return Outlet { facing: face, items: true, fluid: true };
    }
    let side = sawing::direction(-face);
    Outlet {
        facing: face,
        items: level.capability(host, &ITEMS, target.to_array(), side).is_some(),
        fluid: level.capability(host, &FLUIDS, target.to_array(), side).is_some(),
    }
}

fn current_outlet(host: &mut dyn ServerHost, level: LevelRef, p: IVec3) -> Outlet {
    let face = kinetics::prop(&state_at(&*host, level, p), "facing").map_or(IVec3::NEG_Y, dir_of);
    outlet_at(host, level, p, face)
}

/// `updateSpoutput`: выбрать сторону носика; повернув вбок — выход чаши в буфер носика.
fn update_spoutput(host: &mut dyn ServerHost, dim: &str, level: LevelRef, p: IVec3, state: &str, b: &mut Basin) {
    let mut new = IVec3::NEG_Y;
    for d in SIDES {
        if can_output_to(&*host, dim, level, p, d) && !b.disabled.contains(&d) {
            new = d;
        }
    }
    if let Some(pf) = b.preferred
        && pf.y == 0
        && can_output_to(&*host, dim, level, p, pf)
    {
        new = pf;
    }
    if new == b.facing {
        return;
    }
    let next = plotsrv::with_prop(state, "facing", dir_name(new));
    if !create::set_state_pub(host, dim, p.to_array(), &next) {
        return;
    }
    b.facing = new;
    b.save = true;
    b.sync = true;
    if new.y == 0 {
        let outlet = outlet_at(host, level, p, new);
        move_outputs_to_spout(b, outlet);
        b.touched();
    }
}

fn move_outputs_to_spout(b: &mut Basin, outlet: Outlet) {
    if outlet.items {
        b.overflow.extend(b.output.iter_mut().filter_map(Option::take));
    }
    // Without a fluid receiver, the original drains and refills its own
    // output handler while moving the spout. There is no net fluid transfer.
    if outlet.fluid {
        b.overflow_fluid.extend(b.tanks[2..].iter_mut().filter_map(Option::take));
    }
}

fn deliver_fluid(host: &dyn Host, target: &mut Basin, fluid: &FluidKind, amount: u32) -> bool {
    // The original receiver SIMULATE/EXECUTE pair must accept the entire
    // FluidStack. Do not strand a partial transfer or spill into output tanks.
    let tanks = &mut target.tanks[..2];
    if fill(host, tanks, fluid, amount, true) != amount { return false; }
    fill(host, tanks, fluid, amount, false);
    target.touched();
    true
}

fn clear_fluid_buffer(b: &mut Basin, mut deliver: impl FnMut(&FluidKind, u32) -> bool) {
    let before = b.overflow_fluid.len();
    // Create deletes pending fluid if the spout now points down. It does
    // not place a source block or put the fluid back in the output tank.
    if b.facing == IVec3::NEG_Y {
        b.overflow_fluid.clear();
    } else {
        b.overflow_fluid.retain(|(fluid, amount)| !deliver(fluid, *amount));
    }
    if before != b.overflow_fluid.len() { b.touched(); }
}

/// `tryClearingSpoutputOverflow`: носик вниз — выбросить, вбок — в приёмник под носиком.
fn clear_overflow(host: &mut dyn ServerHost, dim: &str, level: LevelRef, p: IVec3, b: &mut Basin) {
    if b.facing.y != 0 {
        let items = std::mem::take(&mut b.overflow);
        drop_all(host, level, p, items);
        clear_fluid_buffer(b, |_, _| false);
        b.touched();
        return;
    }
    let target = p - IVec3::Y + b.facing;
    let side = sawing::direction(-b.facing);
    let mut left = Vec::new();
    let mut moved = Vec::new();
    for s in std::mem::take(&mut b.overflow) {
        let before = s.count();
        let id = id_of(&*host, &s);
        let rest = crate::transport::insert_at(host, level, target, side, s);
        if rest.as_ref().is_none_or(|r| r.count() < before) && moved.len() < 3 {
            moved.push(id);
        }
        if let Some(r) = rest {
            left.push(r);
        }
    }
    b.overflow = left;
    if !moved.is_empty() {
        b.shown_out = moved;
        b.shown_at = level.game_time(&*host).unwrap_or(0);
        b.touched();
    }
    if b.overflow_fluid.is_empty() { return; }
    let Some(receiver) = host.block_entity(level, target.to_array()) else { return };
    let before: Vec<FluidKind> = b.overflow_fluid.iter().map(|f| f.0.clone()).collect();
    if is_basin(&*host, level, target) {
        clear_fluid_buffer(b, |fluid, amount| {
            with_basin(dim, target, |basin| {
                basin.entity == Some(receiver) && deliver_fluid(&*host, basin, fluid, amount)
            }).unwrap_or(false)
        });
    } else if let Some(cap) = level.capability(host, &FLUIDS, target.to_array(), side) {
        clear_fluid_buffer(b, |fluid, amount| {
            let Some(res) = fluid.resource(&*host) else { return false };
            host.transaction(|h, tx| {
                if cap.insert_any(h, tx, &res, amount) == amount { Ok(()) } else { Err(()) }
            }).is_ok()
        });
    }
    if b.overflow_fluid.len() < before.len() {
        b.shown_fluids = before.into_iter().filter(|f| !b.overflow_fluid.iter().any(|left| left.0 == *f)).take(3).collect();
        b.fluids_at = level.game_time(&*host).unwrap_or(0);
    }
}

/// `ItemHelper.calcRedstoneFromInventory` по входу.
fn comparator(host: &dyn Host, b: &Basin) -> i32 {
    let mut f = 0.0f32;
    let mut any = false;
    for s in b.input.iter().flatten() {
        f += s.count() as f32 / max_of(host, s) as f32;
        any = true;
    }
    if !any {
        return 0;
    }
    (f / b.input.len() as f32 * 14.0).floor() as i32 + 1
}

fn tank_tag(kind: &FluidKind, amount: u32) -> Tag {
    let mut data = Compound::new();
    data.insert("F".into(), Tag::String(kind.id().into()));
    data.insert("A".into(), Tag::Int(amount as i32));
    if let Some(components) = kind.tag() {
        data.insert("FC".into(), components);
    }
    Tag::Compound(data)
}

fn tank_load(t: &Tag) -> Tank {
    fluid_load(t, TANK)
}

fn fluid_load(t: &Tag, max: u32) -> Tank {
    let (Some(id), Some(Tag::Int(amount))) = (text_of(t.get("F")), t.get("A")) else { return None };
    let amount = u32::try_from(*amount).ok()?;
    if !(1..=max).contains(&amount) { return None; }
    Some((FluidKind::from_tag(id, t.get("FC"))?, amount))
}

fn save_basin(host: &dyn Host, b: &Basin) -> Compound {
    let mut c = Compound::new();
    c.insert("In".into(), save_list(host, &b.input));
    c.insert("Out".into(), save_list(host, &b.output));
    let tanks = b
        .tanks
        .iter()
        .map(|t| match t {
            Some((f, a)) => tank_tag(f, *a),
            None => Tag::Compound(Compound::new()),
        })
        .collect();
    c.insert("Tanks".into(), Tag::List(tanks));
    if let Some(f) = &b.filter {
        c.insert("Filter".into(), Tag::String(id_of(host, f).as_str().into()));
    }
    crate::filters::slot_save(host, &mut c, "FilterItem", b.filter.as_ref());
    if let Some(d) = b.preferred {
        c.insert("Preferred".into(), Tag::String(dir_name(d).into()));
    }
    c.insert("Disabled".into(), Tag::List(b.disabled.iter().map(|d| Tag::String(dir_name(*d).into())).collect()));
    let over: Vec<Option<ItemStack>> = b.overflow.iter().cloned().map(Some).collect();
    c.insert("Overflow".into(), save_list(host, &over));
    if !b.overflow_fluid.is_empty() {
        c.insert("FluidOverflow".into(), Tag::List(b.overflow_fluid.iter()
            .map(|(kind, amount)| tank_tag(kind, *amount)).collect()));
    }
    c
}

fn text_of(t: Option<&Tag>) -> Option<String> {
    match t {
        Some(Tag::String(s)) => Some(s.to_string_lossy()),
        _ => None,
    }
}

fn load_basin(host: &dyn Host, c: &Compound, b: &mut Basin) {
    b.input = load_list(host, c, "In", 9);
    b.output = load_list(host, c, "Out", 9);
    if let Some(Tag::List(l)) = c.get(&"Tanks".into()) {
        for (i, t) in l.iter().enumerate().take(4) {
            b.tanks[i] = tank_load(t);
        }
    }
    b.filter = if c.get(&"FilterItem".into()).is_some() {
        crate::filters::slot_load(host, c, "FilterItem")
    } else {
        text_of(c.get(&"Filter".into())).and_then(|id| Identifier::parse(&id).ok()).and_then(|i| host.item_key(&i)).and_then(|k| ItemStack::new(k, 1))
    };
    b.preferred = text_of(c.get(&"Preferred".into())).map(|s| dir_of(&s));
    if let Some(Tag::List(l)) = c.get(&"Disabled".into()) {
        b.disabled = l.iter().filter_map(|t| match t {
            Tag::String(s) => Some(dir_of(&s.to_string_lossy())),
            _ => None,
        }).collect();
    }
    let n = match c.get(&"Overflow".into()) {
        Some(Tag::List(l)) => l.len(),
        _ => 0,
    };
    b.overflow = load_list(host, c, "Overflow", n).into_iter().flatten().collect();
    if let Some(Tag::List(l)) = c.get(&"FluidOverflow".into()) {
        b.overflow_fluid = l.iter().filter_map(|f| fluid_load(f, i32::MAX as u32)).collect();
    }
}

fn basin_tick(host: &mut dyn ServerHost, dim: &str, level: LevelRef, p: IVec3, nbt: &mut Compound) -> bool {
    crate::txundo::settle(host, dim, p.to_array());
    let key = (dim.to_owned(), p);
    let mut b = basins(|m| m.remove(&key)).unwrap_or_else(Basin::fresh);
    let state = state_at(&*host, level, p);
    let identity = host.block_entity_identity(level, p.to_array());
    if !b.loaded || b.entity != identity {
        b = Basin::fresh();
        if let Some(Tag::Compound(c)) = nbt.get(&BASIN_SAVE.into()) {
            load_basin(&*host, c, &mut b);
        }
        b.loaded = true;
        b.entity = identity;
        b.sync = true;
        b.changed = true;
    }
    b.facing = kinetics::prop(&state, "facing").map_or(IVec3::NEG_Y, dir_of);
    let below = state_at(&*host, level, p - IVec3::Y);
    let heat = crate::api::heat::of(&below).map_or_else(|| crate::burner::heat_of(&below), crate::api::heat::Heat::level);
    if heat != b.heat {
        b.heat = heat;
        b.changed = true;
    }
    // Упавшее внутрь (`BasinBlock.updateEntityAfterFallOn`).
    let lo = p.as_dvec3() + DVec3::new(0.1, 0.05, 0.1);
    for (ent, s) in landed(&*host, level, lo, lo + DVec3::new(0.8, 0.9, 0.8)) {
        let rest = b.insert(&*host, s.clone(), None);
        if rest.as_ref().is_none_or(|r| r.count() < s.count()) {
            leave(host, ent, rest);
        }
    }
    // Миксер над ней мешает — ингредиенты кружатся.
    let spin = mixers(|m| m.get(&(dim.to_owned(), p + IVec3::Y * 2)).is_some_and(|x| x.running && x.ticks <= 20));
    if spin != b.spin {
        b.spin = spin;
        b.sync = true;
    }
    if !b.can_continue() {
        clear_overflow(host, dim, level, p, &mut b);
    }
    // `lazyTick` (раз в 10 тиков): носик и запасная проверка рецепта.
    b.lazy -= 1;
    if b.lazy <= 0 {
        b.lazy = 10;
        update_spoutput(host, dim, level, p, &state, &mut b);
        b.backup -= 1;
        if b.backup <= 0 {
            b.backup = 20;
            if !b.empty() {
                b.changed = true;
            }
        }
    }
    // Сменилось — чаши, чей носик смотрит в эту, тоже проверят рецепт.
    if b.save {
        for d in SIDES {
            let q = p + IVec3::Y + d;
            if kinetics::prop(&state_at(&*host, level, q), "facing").map(dir_of) == Some(-d) {
                let _ = with_basin(dim, q, |o| o.changed = true);
            }
        }
    }
    let signal = comparator(&*host, &b);
    if signal != b.signal {
        if b.signal >= 0
            && let Some(st) = level.block_state(&*host, p.to_array())
        {
            let _ = level.update_neighbors(host, p.to_array(), st, mod_api::NeighbourUpdate::OutputSignal);
        }
        b.signal = signal;
    }
    let mut changed = false;
    if b.save {
        b.save = false;
        nbt.insert(BASIN_SAVE.into(), Tag::Compound(save_basin(&*host, &b)));
        changed = true;
    }
    if b.sync {
        b.sync = false;
        let all: Vec<Option<ItemStack>> = b.input.iter().chain(b.output.iter()).cloned().collect();
        let mut c = Compound::new();
        c.insert("Items".into(), show_list(&*host, &all));
        c.insert("Spin".into(), Tag::Int(b.spin as i32));
        let tanks = b
            .tanks
            .iter()
            .flatten()
            .map(|(f, a)| tank_tag(f, *a))
            .collect();
        c.insert("Tanks".into(), Tag::List(tanks));
        if let Some(f) = &b.filter {
            c.insert("Filter".into(), Tag::String(id_of(&*host, f).as_str().into()));
        }
        c.insert("OutI".into(), Tag::List(b.shown_out.iter().map(|s| Tag::String(s.as_str().into())).collect()));
        c.insert("OutT".into(), Tag::Long(b.shown_at));
        c.insert("OutF".into(), Tag::List(b.shown_fluids.iter().map(|f| tank_tag(f, 1)).collect()));
        c.insert("OutFT".into(), Tag::Long(b.fluids_at));
        nbt.insert(BASIN_SHOW.into(), Tag::Compound(c));
        host.block_entity_sync(p.to_array());
        changed = true;
    }
    basins(|m| m.insert(key, b));
    changed
}

/// Ключ по чаше (`BasinBlockEntity.onWrenched`): по стороне носика — закрыть её, по другой —
/// выбрать её.
pub(crate) fn basin_wrenched(dim: &str, pos: IVec3, face: IVec3) -> bool {
    with_basin(dim, pos, |b| {
        b.disabled.retain(|d| *d != face);
        if b.facing == face {
            if b.preferred == Some(face) {
                b.preferred = None;
            }
            b.disabled.push(face);
        } else {
            b.preferred = Some(face);
        }
        b.lazy = 0;
        b.save = true;
    })
    .is_some()
}

/// Пресс над чашей: подходящий рецепт сжатия (`MechanicalPressBlockEntity.matchStaticFilters`).
pub(crate) fn compact_find(host: &mut dyn ServerHost, dim: &str, level: LevelRef, basin: IVec3) -> bool {
    let c = cache(&*host);
    let outlet = current_outlet(host, level, basin);
    with_basin(dim, basin, |b| !b.empty() && b.can_continue() && c.compacting.iter().any(|r| basin_match(&*host, b, r, outlet))).unwrap_or(false)
}

/// Удар пресса по чаше (`applyBasinRecipe`): входы до удара (для крошек) или None.
pub(crate) fn compact_apply(host: &mut dyn ServerHost, dim: &str, level: LevelRef, basin: IVec3) -> Option<Vec<ItemStack>> {
    let c = cache(&*host);
    let outlet = current_outlet(host, level, basin);
    with_basin(dim, basin, |b| {
        let rec = c.compacting.iter().find(|r| basin_match(&*host, b, r, outlet))?.clone();
        let before: Vec<ItemStack> = b.input.iter().flatten().cloned().collect();
        basin_apply(&*host, b, &rec, outlet, true).then_some(before)
    })
    .flatten()
}

pub(crate) fn is_basin(host: &dyn Host, level: LevelRef, p: IVec3) -> bool {
    kinetics::block_of(&state_at(host, level, p)) == BASIN
}

/// Общий инвентарь чаши (`CombinedInvWrapper(input, output)`): класть — только во вход.
struct BasinItems {
    dim: String,
    pos: IVec3,
}

impl BasinItems {
    fn get(&self, index: usize) -> Option<ItemStack> {
        with_basin(&self.dim, self.pos, |b| if index < 9 { b.input.get(index).cloned().flatten() } else { b.output.get(index - 9).cloned().flatten() }).flatten()
    }
}

impl BasinItems {
    /// Сверить журнал отката (`txundo`) и запомнить содержимое до изменения.
    fn settle(&self, host: &mut dyn ServerHost) {
        crate::txundo::settle(host, &self.dim, self.pos.to_array());
    }
    fn record(&self, host: &mut dyn ServerHost) {
        let (dim, pos) = (self.dim.clone(), self.pos);
        crate::txundo::record(host, &self.dim, pos.to_array(), || {
            let (input, output) = with_basin(&dim, pos, |b| (b.input.clone(), b.output.clone()))?;
            Some(move || {
                with_basin(&dim, pos, |b| {
                    b.input = input;
                    b.output = output;
                    b.touched();
                });
            })
        });
    }
}

impl ResourceHandler<ItemResource> for BasinItems {
    fn size(&self, _host: &mut dyn ServerHost) -> usize {
        18
    }
    fn resource(&self, host: &mut dyn ServerHost, index: usize) -> Option<ItemResource> {
        self.settle(host);
        self.get(index).map(|s| ItemResource::of(&s))
    }
    fn amount(&self, host: &mut dyn ServerHost, index: usize) -> u32 {
        self.settle(host);
        self.get(index).map_or(0, |s| s.count())
    }
    fn capacity(&self, host: &mut dyn ServerHost, _index: usize, resource: &ItemResource) -> u32 {
        host.max_stack_size(resource.item()).unwrap_or(64)
    }
    fn insert(&self, host: &mut dyn ServerHost, _tx: &Transaction, index: usize, resource: &ItemResource, amount: u32) -> u32 {
        if index >= 9 || amount == 0 {
            return 0;
        }
        let mut s = resource.as_stack().clone();
        if s.set_count(amount).is_err() {
            return 0;
        }
        self.settle(host);
        self.record(host);
        let h: &dyn ServerHost = host;
        with_basin(&self.dim, self.pos, |b| {
            let rest = b.insert(h, s, Some(index));
            amount - rest.map_or(0, |r| r.count())
        })
        .unwrap_or(0)
    }
    fn extract(&self, host: &mut dyn ServerHost, _tx: &Transaction, index: usize, resource: &ItemResource, amount: u32) -> u32 {
        self.settle(host);
        self.record(host);
        with_basin(&self.dim, self.pos, |b| {
            let slot = if index < 9 { b.input.get_mut(index) } else { b.output.get_mut(index - 9) };
            let Some(slot) = slot else { return 0 };
            let Some(st) = slot.as_mut() else { return 0 };
            if ItemResource::of(st) != *resource {
                return 0;
            }
            let n = amount.min(st.count());
            let left = st.count() - n;
            if left == 0 {
                *slot = None;
            } else if st.set_count(left).is_err() {
                return 0;
            }
            b.touched();
            n
        })
        .unwrap_or(0)
    }
}

/// Что находится в полном ведре; молоко остаётся жидкостью только для ёмкостей.
pub(crate) fn bucket_fluid(host: &dyn Host, item: &str) -> Option<&'static str> {
    if item=="minecraft:milk_bucket" { return Some(crate::material_fluids::milk(host)); }
    ["minecraft:water", "minecraft:lava", crate::material_fluids::HONEY,crate::material_fluids::CHOCOLATE].into_iter().find(|f| host.fluid_bucket(f).is_some_and(|k| k.id(host) == item))
        .or_else(|| crate::api::fluids::in_bucket(host, item))
}

/// Matches original BasinBlock.useItemOn and FluidHelper hand transfers.
/// Spout recipes can fill foods and honey bottles, but the hand helper only
/// creates glass bottles for water, potion and tea.
fn hand_refill(host: &dyn Host, held: &str, fluid: &FluidKind) -> Option<(ItemStack, u32)> {
    match held {
        "minecraft:bucket" if fluid.is_plain() => {
            let item = crate::material_fluids::bucket(host, fluid.id())?;
            Some((ItemStack::new(item, 1)?, TANK))
        }
        "minecraft:glass_bottle" if fluid.matches_plain(host, "create:tea") => {
            Some((stack_of(host, "create:builders_tea", 1)?, 250))
        }
        "minecraft:glass_bottle" => Some((crate::material_potions::bottle(host, fluid)?, 250)),
        _ => None,
    }
}

#[derive(Clone)]
enum BasinVessel {
    Pour(FluidKind, u32, Option<ItemStack>),
    Refill(String),
    Sponge,
}

fn hand_vessel(host: &dyn Host, stack: &ItemStack) -> Option<BasinVessel> {
    if let Some((kind, amount, spent)) = crate::fluids::emptying(host, stack) {
        return Some(BasinVessel::Pour(kind, amount, spent));
    }
    let id = stack.item().id(host);
    match id.as_str() {
        "minecraft:bucket" | "minecraft:glass_bottle" => Some(BasinVessel::Refill(id)),
        "minecraft:sponge" => Some(BasinVessel::Sponge),
        _ => None,
    }
}

enum VesselReceipt {
    // The original emptying helper replaces the last item in the used hand.
    Pour(Option<ItemStack>),
    // Original filling inserts into main inventory, even when used offhand.
    Refill(ItemStack),
    Sponge,
}

fn hand_fluid_plan(host: &dyn Host, tanks: &[Tank; 4], vessel: &BasinVessel) -> Option<([Tank; 4], VesselReceipt)> {
    let mut next = tanks.clone();
    match vessel {
        BasinVessel::Pour(fluid, amount, spent) => {
            if *amount == 0 || fill(host, &mut next[..2], fluid, *amount, false) != *amount {
                return None;
            }
            Some((next, VesselReceipt::Pour(spent.clone())))
        }
        BasinVessel::Refill(held) => {
            for i in [2, 3, 0, 1] {
                let Some((fluid, have)) = next[i].as_mut() else { continue };
                let Some((output, amount)) = hand_refill(host, held, fluid) else { continue };
                if *have < amount { continue; }
                *have -= amount;
                if *have == 0 { next[i] = None; }
                return Some((next, VesselReceipt::Refill(output)));
            }
            None
        }
        // CombinedTankWrapper.drain(MAX) invokes each segment's actual drain
        // before comparing the result identity. Different fluid types are all
        // removed even though only the first type is reported to BasinBlock.
        BasinVessel::Sponge if next.iter().any(Option::is_some) => {
            Some((Default::default(), VesselReceipt::Sponge))
        }
        BasinVessel::Sponge => None,
    }
}

/// A recognized vessel consumes the click even without room; a dry sponge
/// consumes it only when there is fluid, as in BasinBlock.useItemOn.
pub(crate) fn client_takes_click(host: &dyn ClientHost, click: &mod_api::BlockClick<'_>) -> bool {
    let Some(level) = host.local_player().and_then(|p| p.entity().level(host)) else { return false };
    if !is_basin(host, level, IVec3::from_array(click.pos)) { return false; }
    let Some(held) = click.stack else { return false };
    let id = held.item().id(host);
    if id == "minecraft:air" || id == "create:wrench" { return false; }
    match hand_vessel(host, held) {
        Some(BasinVessel::Sponge) => {
            let data = host.block_entity(level, click.pos).and_then(|be| be.data(host)).unwrap_or_default();
            matches!(data.get(&BASIN_SHOW.into()).and_then(|show| show.get("Tanks")),
                Some(Tag::List(tanks)) if !tanks.is_empty())
        }
        Some(_) => true,
        None => false,
    }
}

fn commit_basin_hand(
    host: &mut dyn ServerHost,
    player: mod_api::PlayerRef,
    hand: &ItemPlace,
    held: &ItemStack,
    creative: bool,
    receipt: VesselReceipt,
    write_basin: impl FnOnce(&mut dyn ServerHost) -> Result<(), ()>,
) -> bool {
    // Do not promote a possibly-aborting outer transaction into BASINS.
    if host.transaction_current().is_some() { return false; }
    host.transaction(|h, tx| {
        if hand.stack(h).as_ref() != Some(held) { return Err(()); }
        if !creative && !matches!(receipt, VesselReceipt::Sponge) {
            if hand.extract(h, tx, &ItemResource::of(held), 1) != 1 {
                return Err(());
            }
            match receipt {
                VesselReceipt::Pour(Some(out)) if held.count() == 1 => {
                    if hand.insert(h, tx, &ItemResource::of(&out), out.count()) != out.count() {
                        return Err(());
                    }
                }
                VesselReceipt::Pour(Some(out)) | VesselReceipt::Refill(out) => {
                    player.give_stack(h, out).map_err(|_| ())?;
                }
                VesselReceipt::Pour(None) | VesselReceipt::Sponge => {}
            }
        }
        // Original creative pour keeps the filled item; creative refill
        // drains the basin but does not debit the held item or give a result.
        write_basin(h)
    }).is_ok()
}

fn hand_fluid_use(
    host: &mut dyn ServerHost,
    click: &mod_api::BlockClick<'_>,
    held: &ItemStack,
    vessel: &BasinVessel,
) -> Option<InteractionResult> {
    let p = host.player(click.player)?;
    let dim = click.dimension.key().id();
    let level = p.entity().level(&*host)?;
    if p.entity().id() != u32::try_from(click.player_entity_id).ok()?
        || level.dimension_id() != dim
        || p.may_build(&*host) != Some(true)
        || p.is_spectator(&*host) != Some(false)
    {
        return None;
    }
    let pos = IVec3::from_array(click.pos);
    let be = host.block_entity(level, click.pos)?;
    let basin = with_basin(dim, pos, |b| b.clone())?;
    if basin.entity != Some(be) || !is_basin(&*host, level, pos) {
        return None;
    }
    let Some((next, receipt)) = hand_fluid_plan(&*host, &basin.tanks, vessel) else {
        return (!matches!(vessel, BasinVessel::Sponge)).then_some(InteractionResult::Success);
    };
    let creative = p.is_creative(&*host)?;
    let hand = ItemPlace::PlayerHand { player: p.uuid(), hand: click.hand };
    let mut planned = basin.clone();
    planned.tanks = next;
    planned.touched();
    let mut data = be.data(&*host)?;
    data.insert(BASIN_SAVE.into(), Tag::Compound(save_basin(&*host, &planned)));
    // All writes are journaled, including full-inventory overflow and item
    // returns. Replace only the Basin's saved payload field in the snapshot,
    // not a recursive merge that could leave stale fluid component keys.
    let exchanged = commit_basin_hand(host, p, &hand, held, creative, receipt, |h| {
        if h.block_entity(level, click.pos) != Some(be) || !is_basin(&*h, level, pos) {
            return Err(());
        }
        (be.replace_data(h, data) == Ok(true)).then_some(()).ok_or(())
    });
    if !exchanged { return Some(InteractionResult::Fail); }
    // The saved data is authoritative; now bring our live processing cache up
    // to date. Keep item/filter fields in case the update notified a neighbor.
    with_basin(dim, pos, |b| {
        if b.entity == Some(be) {
            b.tanks = planned.tanks;
            b.touched();
        }
    });
    Some(InteractionResult::Success)
}

pub(crate) fn filter_stack(dim: &str, p: IVec3) -> Option<ItemStack> {
    with_basin(dim, p, |b| b.filter.clone()).flatten()
}

pub(crate) fn put_filter(dim: &str, p: IVec3, f: Option<ItemStack>) {
    let _ = with_basin(dim, p, |b| {
        b.filter = f;
        b.touched();
    });
}

struct BasinPart;

/// Предмет из показа (`Id`) — стопка в одну штуку.
fn shown_stack(host: &dyn ClientHost, id: &str) -> Option<ItemStack> {
    let key = Identifier::parse(id).ok().and_then(|i| host.item_key(&i))?;
    ItemStack::new(key, 1)
}

#[mod_api::horizon_part]
impl BlockEntityPart for BasinPart {
    fn block_entity_ticks(&self, _host: &dyn Host, e: &mut BlockEntityTicksEvent<'_>) {
        e.ticks = true;
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut BlockEntityTickEvent<'_>) {
        *e.reply = BlockEntityTickReply::Unchanged;
        let dim = host.dimension().to_owned();
        let Some(level) = level_of(&*host, &dim) else { return };
        if basin_tick(host, &dim, level, IVec3::from_array(e.pos), &mut e.entity.nbt) {
            *e.reply = BlockEntityTickReply::Changed;
        }
    }

    fn block_entity_update_tag(&self, e: &mut BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let t = e.entity.nbt.get(&BASIN_SHOW.into())?.clone();
        let mut c = Compound::new();
        c.insert(BASIN_SHOW.into(), t);
        Some(c)
    }

    fn block_entity_client_ticks(&self, _host: &dyn ClientHost, e: &mut mod_api::BlockEntityClientTicksEvent<'_>) {
        e.ticks = true;
    }

    fn block_entity_client_tick(&self, host: &mut dyn ClientHost, e: &mut mod_api::BlockEntityClientTickEvent<'_>) {
        let Some(Tag::Compound(c)) = e.entity.nbt.get(&BASIN_SHOW.into()) else { return };
        let load = |key: &str| -> Vec<(FluidKind, u32)> {
            match c.get(&key.into()) {
                Some(Tag::List(l)) => l.iter().take(4).filter_map(tank_load).collect(),
                _ => Vec::new(),
            }
        };
        let now = host.local_player().and_then(|p| p.entity().level(&*host)).and_then(|l| l.game_time(&*host)).unwrap_or(0);
        let out: Vec<FluidKind> = match c.get(&"OutFT".into()) {
            Some(Tag::Long(t)) if (0..10).contains(&now.wrapping_sub(*t)) => load("OutF").into_iter().map(|f| f.0).collect(),
            _ => Vec::new(),
        };
        let facing = host.block_state_string(e.state).and_then(|s| kinetics::prop(&s, "facing").map(dir_of)).unwrap_or(IVec3::NEG_Y);
        let moving = crate::fluid_fx::int(c, "Spin") == 1;
        let speed = f64::from(crate::api::kinetics::client_speed([e.pos[0], e.pos[1] + 2, e.pos[2]]));
        crate::fluid_fx::basin(host, IVec3::from_array(e.pos), &load("Tanks"), moving, &out, facing, speed, now);
    }

    /// `BasinRenderer`: жидкость полосами по бакам, предметы кругом (качаются на жидкости,
    /// кружатся, пока миксер мешает), фильтр на боках и вылетающее из носика.
    fn block_entity_submit(&self, host: &dyn ClientHost, e: &mut BlockEntitySubmitEvent<'_>) {
        let Some(Tag::Compound(c)) = e.entity.nbt.get(&BASIN_SHOW.into()) else { return };
        let draw = &mut *e.draw;
        draw.still();
        let partial = draw.partial();
        let level = host.local_player().and_then(|p| p.entity().level(host));
        let time = crate::create::game_time(&*draw);
        let render_time = time as f32 + partial;
        // Жидкость.
        let tanks: Vec<(FluidKind, u32)> = match c.get(&"Tanks".into()) {
            Some(Tag::List(l)) => l.iter().take(4).filter_map(tank_load).collect(),
            _ => Vec::new(),
        };
        let total: u32 = tanks.iter().map(|t| t.1).sum();
        let mut fluid_level = 0.0f32;
        if total >= 1 {
            let lv = (total as f32 / 2000.0).clamp(0.0, 1.0);
            let lv = 1.0 - (1.0 - lv) * (1.0 - lv);
            let (y0, z0, z1) = (2.0 / 16.0, 2.0 / 16.0, 14.0 / 16.0);
            let y1 = y0 + 12.0 / 16.0 * lv;
            let mut x0 = 2.0 / 16.0;
            for (f, a) in &tanks {
                let x1 = x0 + (*a as f32 / total as f32).clamp(0.0, 1.0) * 12.0 / 16.0;
                crate::fluids::draw_rich(host,draw,f,*a,[x0,y0,z0,x1,y1,z1]);
                x0 = x1;
            }
            fluid_level = y1;
        }
        crate::fluid_fx::draw_basin(draw, IVec3::from_array(e.pos));
        // Фильтр на четырёх боках.
        if let Some(f) = text_of(c.get(&"Filter".into()))
            && let Some(stack) = shown_stack(host, &f)
            && crate::createui::filter_near(host, e.pos)
        {
            for d in SIDES {
                let at = DVec3::new(0.5, 0.75, 0.5) + d.as_dvec3() * (0.5 + 0.05 / 16.0);
                draw.push();
                draw.translate([at.x as f32, at.y as f32, at.z as f32]);
                if d.x != 0 {
                    draw.rotate_about([0.0, 1.0, 0.0], 90.0, [0.0; 3]);
                }
                draw.scale([0.25; 3]);
                draw.item(&stack, mod_api::ItemDisplayContext::Fixed, None, 0);
                draw.pop();
            }
        }
        // Вылетающее из носика.
        let facing = level.map_or(IVec3::NEG_Y, |l| kinetics::prop(&state_at(host, l, IVec3::from_array(e.pos)), "facing").map_or(IVec3::NEG_Y, dir_of));
        if facing.y == 0
            && let (Some(Tag::List(out)), Some(Tag::Long(t))) = (c.get(&"OutI".into()), c.get(&"OutT".into()))
        {
            let progress = (render_time - *t as f32) / 10.0;
            let to_basin = level.is_some_and(|l| kinetics::block_of(&state_at(host, l, IVec3::from_array(e.pos) + facing)) == BASIN);
            if (0.0..1.0).contains(&progress) && (to_basin || progress <= 0.35) {
                let dir = facing.as_vec3();
                let angle = match (facing.x, facing.z) {
                    (0, 1) => 0.0,
                    (-1, 0) => 90.0,
                    (0, -1) => 180.0,
                    _ => 270.0,
                };
                for id in out.iter().filter_map(|t| text_of(Some(t))) {
                    let Some(stack) = shown_stack(host, &id) else { continue };
                    draw.push();
                    draw.translate([0.5 + dir.x * 0.55, 0.0, 0.5 + dir.z * 0.55]);
                    draw.translate([0.0, (-(progress * progress * 2.0)).max(-0.55), 0.0]);
                    draw.translate([dir.x * progress * 0.5, 0.0, dir.z * progress * 0.5]);
                    draw.rotate_about([0.0, 1.0, 0.0], angle, [0.0; 3]);
                    draw.rotate_about([1.0, 0.0, 0.0], progress * 180.0, [0.0; 3]);
                    draw.item(&stack, mod_api::ItemDisplayContext::Ground, None, 0);
                    draw.pop();
                }
            }
        }
        // Предметы.
        let Some(Tag::List(items)) = c.get(&"Items".into()) else { return };
        let spin = matches!(c.get(&"Spin".into()), Some(Tag::Int(1)));
        let stacks: Vec<(ItemStack, u32)> = items
            .iter()
            .filter_map(|t| {
                let (Some(id), Some(Tag::Int(n))) = (text_of(t.get("Id")), t.get("Count")) else { return None };
                Some((shown_stack(host, &id)?, (*n).max(1) as u32))
            })
            .collect();
        if stacks.is_empty() {
            return;
        }
        if spin {
            crate::create::spin(draw, [0.0, 1.0, 0.0], [0.5, 0.0, 0.5], 20.0, 0.0);
        }
        let mut seed = (e.pos[0] as u64).wrapping_mul(73_856_093) ^ (e.pos[1] as u64).wrapping_mul(19_349_663) ^ (e.pos[2] as u64).wrapping_mul(83_492_791);
        let mut rnd = || {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            ((seed >> 33) as f32 / (1u64 << 31) as f32) * 2.0 - 1.0
        };
        let item_level = (fluid_level - 0.3).clamp(0.125, 0.6);
        let n = stacks.len();
        let part = 360.0 / n as f32;
        let mut count = n;
        for (stack, amount) in &stacks {
            let base = if n == 1 { [0.0, item_level, 0.0] } else { [0.125, item_level, 0.0] };
            let a = part * count as f32;
            let (s, cs) = a.to_radians().sin_cos();
            // `VecHelper.rotate` вокруг Y.
            let at = [base[0] * cs + base[2] * s, base[1], base[2] * cs - base[0] * s];
            let bob = if fluid_level > 0.0 { ((render_time / 12.0 + a).sin() + 1.5) / 32.0 } else { 0.0 };
            draw.push();
            draw.translate([0.5 + at[0], 0.2 + at[1] + bob, 0.5 + at[2]]);
            draw.rotate_about([0.0, 1.0, 0.0], a + 35.0, [0.0; 3]);
            draw.rotate_about([1.0, 0.0, 0.0], 65.0, [0.0; 3]);
            for _ in 0..=(amount / 8) {
                draw.push();
                draw.translate([rnd() / 16.0, rnd() / 16.0, rnd() / 16.0]);
                draw.item(stack, mod_api::ItemDisplayContext::Ground, None, count as i32);
                draw.pop();
            }
            draw.pop();
            count -= 1;
        }
        draw.still();
    }
}

#[mod_api::horizon_part]
impl BlockPart for BasinPart {
    /// С предметом: ведро — жидкость, по окошку — фильтр; остальное — дальше (ставить блоки).
    fn use_item_on(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseItemOnEvent<'_>) -> Option<InteractionResult> {
        let held = e.click.stack.map(|st| st.item().id(&*host)).filter(|id| id != "minecraft:air" && !id.is_empty())?;
        if held == "create:wrench" {
            return None;
        }
        if let Some(stack) = e.click.stack
            && let Some(vessel) = hand_vessel(&*host, stack)
            && let Some(result) = hand_fluid_use(host, e.click, stack, &vessel)
        {
            return Some(result);
        }
        None
    }

    /// Пустой рукой: по окошку — снять фильтр, иначе забрать всё (`BasinBlock.useItemOn`).
    fn use_without_item(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        // С предметом в руке — не трогать (иначе на чашу не поставить блок).
        if e.click.stack.is_some_and(|st| st.item().id(&*host) != "minecraft:air") {
            return None;
        }
        let dim = e.click.dimension.key().id().to_owned();
        let level = level_of(&*host, &dim)?;
        let items = with_basin(&dim, IVec3::from_array(e.click.pos), |b| {
            let v: Vec<ItemStack> = b.input.iter_mut().chain(b.output.iter_mut()).filter_map(|s| s.take()).collect();
            if !v.is_empty() {
                b.touched();
            }
            v
        })?;
        if items.is_empty() {
            return None;
        }
        give_all(host, e.click, level, items);
        Some(InteractionResult::Success)
    }

    fn has_analog_output(&self, _host: &dyn mod_api::LevelHost, e: &mut mod_api::HasAnalogOutputEvent) {
        e.output = true;
    }

    fn analog_output(&self, _host: &dyn mod_api::LevelHost, e: &mut mod_api::AnalogOutputEvent) {
        let dim = e.dimension.key().id().to_owned();
        let p = IVec3::new(e.pos.x, e.pos.y, e.pos.z);
        if let Some(s) = with_basin(&dim, p, |b| b.signal.max(0)) {
            e.output = s;
        }
    }

    fn on_destroyed_by_player(&self, host: &mut dyn ServerHost, e: &mut mod_api::OnDestroyedByPlayerEvent<'_>) -> Option<bool> {
        let level = host.player(e.player)?.entity().level(&*host)?;
        let dim = level.dimension().id(&*host)?;
        let b = basins(|m| m.remove(&(dim, IVec3::from_array(e.pos))))?;
        crate::valuesettings::drop_filter(host, level, IVec3::from_array(e.pos), b.filter);
        drop_all(host, level, IVec3::from_array(e.pos), b.input.into_iter().chain(b.output).flatten().chain(b.overflow).collect());
        None
    }
}

// ───────────────────────── миксер ─────────────────────────

const MIXER_SHOW: &str = "PbMixer";

#[derive(Clone, Default)]
struct Mixer {
    running: bool,
    /// 0..20 — опускается, 20 — мешает, 21..40 — поднимается.
    ticks: i32,
    processing: i32,
    recipe: Option<Rec>,
    recipe_generation: u64,
    /// Через сколько тиков снова искать рецепт.
    wait: i32,
}

static MIXERS: Mutex<Option<HashMap<(String, IVec3), Mixer>>> = Mutex::new(None);

fn mixers<R>(f: impl FnOnce(&mut HashMap<(String, IVec3), Mixer>) -> R) -> R {
    let mut g = MIXERS.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(HashMap::new))
}

/// `isSpeedRequirementFulfilled` (`mediumSpeed`).
fn fast_enough(speed: f64) -> bool {
    speed.abs() >= cfg::MEDIUM_SPEED.get() as f64
}

/// Тик миксера в кинетической блок-сущности. Истина — данные изменились.
pub(crate) fn mixer_tick(host: &mut dyn ServerHost, dim: &str, level: LevelRef, p: IVec3, nbt: &mut Compound) -> bool {
    let key = (dim.to_owned(), p);
    let mut m = mixers(|x| x.remove(&key)).unwrap_or_else(|| {
        let mut m = Mixer { processing: -1, ..Default::default() };
        // A saved return stroke follows a completed/cancelled cycle. It has no recipe
        // to reapply: a cold load can safely resume these original visual phases.
        if let Some(Tag::Compound(saved)) = nbt.get(&MIXER_SHOW.into())
            && let (Some(Tag::Int(1)), Some(Tag::Int(ticks @ 21..=40))) =
                (saved.get(&"Running".into()), saved.get(&"Ticks".into()))
        {
            m.running = true;
            m.ticks = *ticks;
            m.recipe_generation = RECIPE_GENERATION.load(Ordering::Acquire);
        }
        m
    });
    let speed = mech::speed_at(dim, p);
    let basin = p - IVec3::Y * 2;
    let before = (m.running, m.ticks);
    let generation = RECIPE_GENERATION.load(Ordering::Acquire);
    if m.running && m.recipe_generation != generation {
        // The authoritative table changed mid-cycle. Do not apply the stale
        // recipe to either items or fluids; return the head before retrying.
        m.ticks = if m.ticks < 20 { 40 - m.ticks } else { m.ticks.max(21) };
        m.recipe = None;
        m.processing = -1;
        m.recipe_generation = generation;
    }
    if m.ticks >= 40 {
        m.running = false;
        m.ticks = 0;
        m.wait = 0;
    } else if m.running {
        if speed == 0.0 || !fast_enough(speed) {
            if m.ticks < 20 {
                m.ticks = 40 - m.ticks;
            } else if m.ticks == 20 {
                m.ticks += 1;
            }
        }
        if m.ticks == 20 {
            if m.processing < 0 {
                let recipe_speed = m.recipe.as_ref().map_or(1.0, |r| if r.time != 0 { r.time as f64 / 100.0 } else { 1.0 });
                let log = ((512.0 / speed.abs()) as i32).max(1).ilog2() as i32;
                m.processing = (log * (recipe_speed * 15.0).ceil() as i32 + 1).max(1);
                if with_basin(dim, basin, |b| b.tanks.iter().any(|t| t.is_some())).unwrap_or(false) {
                    let pitch = if speed.abs() < 65.0 { 0.75 } else { 1.5 };
                    let _ = level.play_sound(host, "minecraft:block.bubble_column.whirlpool_ambient", (p.as_dvec3() + 0.5).to_array(), mod_api::SoundSource::Blocks, 0.75, pitch);
                }
            } else {
                m.processing -= 1;
                if m.processing == 0 {
                    m.ticks += 1;
                    m.processing = -1;
                    // `applyBasinRecipe`: смешать; хватает ещё — сразу снова.
                    if let Some(rec) = m.recipe.clone() {
                        let outlet = current_outlet(host, level, basin);
                        let h: &dyn ServerHost = host;
                        let (applied, again) = with_basin(dim, basin, |b| {
                            let was_free = b.can_continue();
                            let applied = basin_apply(h, b, &rec, outlet, true);
                            (applied, applied && was_free && basin_match(h, b, &rec, outlet))
                        })
                        .unwrap_or_default();
                        if applied && !crate::plot::in_area(p.x, p.z) {
                            crate::advancements::owned_event(&*host, level, nbt, crate::advancements::Builtin::Mixer);
                        }
                        if again {
                            m.ticks = 20;
                        }
                    }
                }
            }
            // `tickAudio` and `renderParticles`, while it mixes.
            if m.ticks == 20 {
                if speed.abs() >= 65.0 || level.game_time(&*host).unwrap_or(0) % 2 != 0 {
                    let at = (p.as_dvec3() + 0.5).to_array();
                    let _ = level.play_sound(host, "minecraft:block.gilded_blackstone.break", at, mod_api::SoundSource::Blocks, 0.09375, 0.5);
                    let _ = level.play_sound(host, "minecraft:block.netherrack.break", at, mod_api::SoundSource::Blocks, 0.09375, 0.5);
                }
                let all: Vec<ItemStack> = with_basin(dim, basin, |b| b.input.iter().chain(b.output.iter()).flatten().cloned().collect()).unwrap_or_default();
                for s in all {
                    fx::swirl(host, level, basin.as_dvec3() + DVec3::new(0.5, 0.75, 0.5), &s, 0.25, speed, 0.25);
                }
            }
        }
        if m.ticks != 20 {
            m.ticks += 1;
        }
    } else if speed != 0.0 && fast_enough(speed) {
        // `updateBasin`: чаша с подходящим рецептом — начать.
        let changed = with_basin(dim, basin, |b| std::mem::take(&mut b.changed)).unwrap_or(false);
        m.wait -= 1;
        if changed || m.wait <= 0 {
            m.wait = 20;
            let outlet = current_outlet(host, level, basin);
            let h: &dyn ServerHost = host;
            let c = cache(h);
            let found = with_basin(dim, basin, |b| if b.empty() || !b.can_continue() { None } else { c.mixing.iter().find(|r| basin_match(h, b, r, outlet)).cloned() }).flatten();
            if let Some(rec) = found {
                m.recipe = Some(rec);
                m.recipe_generation = generation;
                m.running = true;
                m.ticks = 0;
                m.processing = -1;
            }
        }
    }
    let mut changed = false;
    if (m.running, m.ticks) != before {
        let mut c = Compound::new();
        c.insert("Running".into(), Tag::Int(m.running as i32));
        c.insert("Ticks".into(), Tag::Int(m.ticks));
        nbt.insert(MIXER_SHOW.into(), Tag::Compound(c));
        host.block_entity_sync(p.to_array());
        changed = true;
    }
    mixers(|x| x.insert(key, m));
    changed
}

/// Опускание головки и её скорость (`getRenderedHeadOffset`, `getRenderedHeadRotationSpeed`).
pub(crate) fn mixer_head(nbt: &Compound, speed: f32, partial: f32) -> (f32, f32) {
    let (running, ticks) = match nbt.get(&MIXER_SHOW.into()) {
        Some(Tag::Compound(c)) => (matches!(c.get(&"Running".into()), Some(Tag::Int(1))), match c.get(&"Ticks".into()) {
            Some(Tag::Int(t)) => *t,
            _ => 0,
        }),
        _ => (false, 0),
    };
    let ease = |num: f32| (2.0 - (num * std::f32::consts::PI).cos()) / 2.0 - 0.5;
    let mut off = 0.0;
    if running {
        off = if ticks < 20 {
            ease((ticks as f32 + partial) / 20.0)
        } else if ticks == 20 {
            1.0
        } else {
            ease(((40 - ticks) as f32 - partial).max(0.0) / 20.0)
        };
    }
    let head = if running {
        if ticks < 15 || ticks > 20 { speed } else { speed * 2.0 }
    } else {
        speed / 2.0
    };
    (off + 7.0 / 16.0, head)
}

pub(crate) fn mixer_update_tag(nbt: &Compound) -> Option<(String, Tag)> {
    nbt.get(&MIXER_SHOW.into()).map(|t| (MIXER_SHOW.to_owned(), t.clone()))
}

/// Рисунок миксера: шестерня крутится, головка опускается в чашу и вертится.
pub(crate) fn mixer_render(draw: &mut dyn BlockEntityDrawContext, nbt: &Compound, pos: IVec3, speed: f32) {
    crate::create::turn(draw, [0.0, 1.0, 0.0], [0.5; 3], speed * 0.3, kinetics::phase(kinetics::Kind::Cog, 1, pos));
    create::draw_model(draw, "create:block/cogwheel_shaftless", &[], None);
    crate::create::rest(draw);
    let (off, head) = mixer_head(nbt, speed, draw.partial());
    draw.push();
    draw.translate([0.0, -off, 0.0]);
    create::draw_model(draw, "create:block/mechanical_mixer/pole", &[], None);
    crate::create::turn(draw, [0.0, 1.0, 0.0], [0.5, 0.0, 0.5], head * 0.6, 0.0);
    create::draw_model(draw, "create:block/mechanical_mixer/head", &[], None);
    crate::create::rest(draw);
    draw.pop();
}

// ───────────────────────── жернова ─────────────────────────

const MILL_SAVE: &str = "PbMill";

#[derive(Clone, Default)]
struct Mill {
    loaded: bool,
    /// It is a rolling mill.
    rolls: bool,
    input: Option<ItemStack>,
    output: Vec<Option<ItemStack>>,
    timer: i32,
    save: bool,
}

static MILLS: Mutex<Option<HashMap<(String, IVec3), Mill>>> = Mutex::new(None);

fn mills<R>(f: impl FnOnce(&mut HashMap<(String, IVec3), Mill>) -> R) -> R {
    let mut g = MILLS.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(HashMap::new))
}

fn with_mill<R>(dim: &str, p: IVec3, f: impl FnOnce(&mut Mill) -> R) -> Option<R> {
    mills(|m| m.get_mut(&(dim.to_owned(), p)).map(f))
}

/// Положить во вход жерновов (`MillstoneInventoryHandler.insertItem`): только то, что мелется.
fn mill_insert(host: &dyn ServerHost, m: &mut Mill, s: ItemStack) -> Option<ItemStack> {
    if mill_recipe(host, m.rolls, &s).is_none() {
        return Some(s);
    }
    let mut slot = [m.input.take()];
    let rest = match &slot[0] {
        Some(h) if !h.is_stackable_with(&s) => Some(s),
        _ => insert_stacked(host, &mut slot, s),
    };
    m.input = slot[0].take();
    m.save = true;
    rest
}

/// Тик жерновов в кинетической блок-сущности. Истина — данные изменились.
pub(crate) fn mill_tick(host: &mut dyn ServerHost, dim: &str, level: LevelRef, p: IVec3, nbt: &mut Compound, rolls: bool) -> bool {
    crate::txundo::settle(host, dim, p.to_array());
    let key = (dim.to_owned(), p);
    let mut m = mills(|x| x.remove(&key)).unwrap_or_default();
    m.rolls = rolls;
    if !m.loaded {
        m.output = vec![None; 9];
        if let Some(Tag::Compound(c)) = nbt.get(&MILL_SAVE.into()) {
            m.input = load_list(&*host, c, "In", 1).pop().flatten();
            m.output = load_list(&*host, c, "Out", 9);
            if let Some(Tag::Int(t)) = c.get(&"Timer".into()) {
                m.timer = *t;
            }
        }
        m.loaded = true;
    }
    // Упавшее сверху (`MillstoneBlock.updateEntityAfterFallOn`).
    let lo = p.as_dvec3() + DVec3::new(0.0, 0.9, 0.0);
    for (ent, s) in landed(&*host, level, lo, lo + DVec3::new(1.0, 0.5, 1.0)) {
        let rest = mill_insert(&*host, &mut m, s.clone());
        if rest.as_ref().is_none_or(|r| r.count() < s.count()) {
            leave(host, ent, rest);
        }
    }
    let speed = mech::speed_at(dim, p);
    let mut timer_changed = false;
    'work: {
        if speed == 0.0 {
            break 'work;
        }
        // Полный слот выхода — стоп.
        if m.output.iter().flatten().any(|s| s.count() >= max_of(&*host, s)) {
            break 'work;
        }
        let step = ((speed / 16.0).abs() as i32).clamp(1, 512);
        if m.timer > 0 {
            m.timer -= step;
            timer_changed = true;
            if let Some(s) = m.input.clone() {
                fx::swirl(host, level, p.as_dvec3() + 0.5, &s, 0.5, speed, 0.0);
            }
            if m.timer <= 0 {
                // `process`: одна штука — в результаты.
                let Some(input) = m.input.clone() else { break 'work };
                let Some(rec) = mill_recipe(&*host, rolls, &input) else { break 'work };
                m.input = if input.count() > 1 {
                    let mut x = input.clone();
                    let _ = x.set_count(input.count() - 1);
                    Some(x)
                } else {
                    None
                };
                for o in roll(&rec) {
                    let _ = insert_stacked(&*host, &mut m.output, o);
                }
                if !rolls && !crate::plot::in_area(p.x, p.z) {
                    crate::advancements::owned_event(&*host, level, nbt, crate::advancements::Builtin::Millstone);
                }
                m.save = true;
            }
            break 'work;
        }
        let Some(input) = m.input.clone() else { break 'work };
        m.timer = mill_recipe(&*host, rolls, &input).map_or(100, |r| r.time as i32);
        m.save = true;
    }
    let mut changed = false;
    // Create serializes the live MillstoneBlockEntity.timer, not the recipe's initial duration.
    // On countdown-only ticks leave the paid stacks and any extension tags byte-for-byte as stored.
    if timer_changed && !m.save {
        if let Some(Tag::Compound(c)) = nbt.get_mut(&MILL_SAVE.into()) {
            c.insert("Timer".into(), Tag::Int(m.timer));
            changed = true;
        } else {
            m.save = true;
        }
    }
    if m.save {
        m.save = false;
        let mut c = Compound::new();
        c.insert("In".into(), save_list(&*host, std::slice::from_ref(&m.input)));
        c.insert("Out".into(), save_list(&*host, &m.output));
        c.insert("Timer".into(), Tag::Int(m.timer));
        nbt.insert(MILL_SAVE.into(), Tag::Compound(c));
        changed = true;
    }
    if crate::soundscape::mark_busy(nbt, m.input.is_some()) {
        host.block_entity_sync(p.to_array());
        changed = true;
    }
    mills(|x| x.insert(key, m));
    changed
}

/// Пустой рукой — забрать результаты, а если их нет — то, что мелется.
pub(crate) fn mill_click(host: &mut dyn ServerHost, click: &mod_api::BlockClick<'_>) -> Option<InteractionResult> {
    if click.stack.is_some() {
        return None;
    }
    mill_take(host, click)
}

pub(crate) fn mill_take(host: &mut dyn ServerHost, click: &mod_api::BlockClick<'_>) -> Option<InteractionResult> {
    let dim = click.dimension.key().id().to_owned();
    let level = level_of(&*host, &dim)?;
    let items = with_mill(&dim, IVec3::from_array(click.pos), |m| {
        let mut v: Vec<ItemStack> = m.output.iter_mut().filter_map(|s| s.take()).collect();
        if v.is_empty() {
            v.extend(m.input.take());
        }
        m.save = true;
        v
    })?;
    give_all(host, click, level, items);
    Some(InteractionResult::Success)
}

pub(crate) fn mill_destroyed(host: &mut dyn ServerHost, dim: &str, level: LevelRef, p: IVec3) {
    let Some(m) = mills(|x| x.remove(&(dim.to_owned(), p))) else { return };
    drop_all(host, level, p, m.input.into_iter().chain(m.output.into_iter().flatten()).collect());
}

struct MillItems {
    dim: String,
    pos: IVec3,
}

impl MillItems {
    fn get(&self, index: usize) -> Option<ItemStack> {
        with_mill(&self.dim, self.pos, |m| if index == 0 { m.input.clone() } else { m.output.get(index - 1).cloned().flatten() }).flatten()
    }
}

impl MillItems {
    /// Сверить журнал отката (`txundo`) и запомнить содержимое до изменения.
    fn settle(&self, host: &mut dyn ServerHost) {
        crate::txundo::settle(host, &self.dim, self.pos.to_array());
    }
    fn record(&self, host: &mut dyn ServerHost) {
        let (dim, pos) = (self.dim.clone(), self.pos);
        crate::txundo::record(host, &self.dim, pos.to_array(), || {
            let (input, output) = with_mill(&dim, pos, |m| (m.input.clone(), m.output.clone()))?;
            Some(move || {
                with_mill(&dim, pos, |m| {
                    m.input = input;
                    m.output = output;
                    m.save = true;
                });
            })
        });
    }
}

impl ResourceHandler<ItemResource> for MillItems {
    fn size(&self, _host: &mut dyn ServerHost) -> usize {
        10
    }
    fn resource(&self, host: &mut dyn ServerHost, index: usize) -> Option<ItemResource> {
        self.settle(host);
        self.get(index).map(|s| ItemResource::of(&s))
    }
    fn amount(&self, host: &mut dyn ServerHost, index: usize) -> u32 {
        self.settle(host);
        self.get(index).map_or(0, |s| s.count())
    }
    fn capacity(&self, host: &mut dyn ServerHost, _index: usize, resource: &ItemResource) -> u32 {
        host.max_stack_size(resource.item()).unwrap_or(64)
    }
    fn insert(&self, host: &mut dyn ServerHost, _tx: &Transaction, index: usize, resource: &ItemResource, amount: u32) -> u32 {
        if index != 0 || amount == 0 {
            return 0;
        }
        let mut s = resource.as_stack().clone();
        if s.set_count(amount).is_err() {
            return 0;
        }
        self.settle(host);
        self.record(host);
        let h: &dyn ServerHost = host;
        with_mill(&self.dim, self.pos, |m| amount - mill_insert(h, m, s).map_or(0, |r| r.count())).unwrap_or(0)
    }
    fn extract(&self, host: &mut dyn ServerHost, _tx: &Transaction, index: usize, resource: &ItemResource, amount: u32) -> u32 {
        if index == 0 {
            return 0;
        }
        self.settle(host);
        self.record(host);
        with_mill(&self.dim, self.pos, |m| {
            let Some(slot) = m.output.get_mut(index - 1) else { return 0 };
            let Some(st) = slot.as_mut() else { return 0 };
            if ItemResource::of(st) != *resource {
                return 0;
            }
            let n = amount.min(st.count());
            let left = st.count() - n;
            if left == 0 {
                *slot = None;
            } else if st.set_count(left).is_err() {
                return 0;
            }
            m.save = true;
            n
        })
        .unwrap_or(0)
    }
}

// ───────────────────────── общее ─────────────────────────

pub(crate) fn invalidate_recipes() {
    *CACHE.lock().unwrap_or_else(|e| e.into_inner()) = None;
    RECIPE_GENERATION.fetch_add(1, Ordering::Release);
}

pub(crate) fn clear_server() {
    invalidate_recipes();
    *BASINS.lock().unwrap_or_else(|e| e.into_inner()) = None;
    *MIXERS.lock().unwrap_or_else(|e| e.into_inner()) = None;
    *MILLS.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// Забыть блоки, которых больше нет.
pub(crate) fn sweep(host: &dyn Host, dim: &str, level: LevelRef) {
    let is = |p: &IVec3, id: &str| level.block_state(host, p.to_array()).and_then(|b| host.block_state_string(b)).is_some_and(|s| kinetics::block_of(&s) == id);
    basins(|m| m.retain(|(d, p), _| d != dim || is(p, BASIN)));
    mixers(|m| m.retain(|(d, p), _| d != dim || is(p, MIXER)));
    mills(|m| m.retain(|(d, p), _| d != dim || is(p, MILLSTONE) || is(p, crate::addons::crafts::ROLLING_MILL)));
}

pub(crate) fn register(r: &mut dyn Registrar) {
    for kind in ["create:haunting", "create:pressing", "create:milling", "create:crushing",
        "create:splashing", "create:mixing", "create:compacting", crate::addons::crafts::ROLLING, crate::addons::crafts::CHARGING,
        crate::addons::crafts::BURNING] {
        r.register_recipe_type(kind);
        r.register_raw_recipe_serializer(kind, kind);
    }
    let ty = r.block_entity_type("create:basin").blocks(&[BASIN]).build();
    if let Err(e) = r.block_entity_part(&ty, BasinPart) {
        eprintln!("physblock: basin not registered: {e:?}");
    }
    let key = r.block_key(BASIN);
    r.block_capability(&ITEMS, &key, |host, side, _state, _be| {
        let dim = side.level.dimension().id(&*host)?;
        let pos = IVec3::from_array(side.pos);
        with_basin(&dim, pos, |_| ())?;
        Some(Box::new(BasinItems { dim, pos }) as Box<dyn ResourceHandler<ItemResource>>)
    });
    for id in [MILLSTONE, crate::addons::crafts::ROLLING_MILL] {
        let key = r.block_key(id);
        r.block_capability(&ITEMS, &key, |host, side, _state, _be| {
            let dim = side.level.dimension().id(&*host)?;
            let pos = IVec3::from_array(side.pos);
            with_mill(&dim, pos, |_| ())?;
            Some(Box::new(MillItems { dim, pos }) as Box<dyn ResourceHandler<ItemResource>>)
        });
    }
}

/// Трубы: налить во входные баки чаши (`BasinBlockEntity.inputTank`).
pub(crate) fn basin_fill(host: &dyn Host, dim: &str, p: IVec3, fluid: &FluidKind, amount: u32, simulate: bool) -> u32 {
    with_basin(dim, p, |b| {
        let n = fill(host, &mut b.tanks[0..2], fluid, amount, simulate);
        if n > 0 && !simulate {
            b.touched();
        }
        n
    })
    .unwrap_or(0)
}

/// Трубы: забрать из выходных баков чаши (`outputTank`), `want` — только эту жидкость.
pub(crate) fn basin_drain(host: &dyn Host, dim: &str, p: IVec3, want: Option<&FluidKind>, max: u32, simulate: bool) -> Option<(FluidKind, u32)> {
    with_basin(dim, p, |b| {
        for i in [2, 3] {
            let Some((f, a)) = b.tanks[i].clone() else { continue };
            if want.is_some_and(|w| !w.compatible(host, &f)) || a == 0 {
                continue;
            }
            let n = a.min(max);
            if !simulate {
                b.tanks[i] = if n == a { None } else { Some((f.clone(), a - n)) };
                b.touched();
            }
            return Some((f, n));
        }
        None
    })
    .flatten()
}

#[cfg(test)]
mod machine_recipe_load_tests {
    use super::*;
    use mod_api::{Backend, BackendRef, BlockKey, FluidKey, ItemKey, Recipe, RecipeJsonError};
    use mod_api::prelude::{BlockStatesHost, ItemsHost, KeysBackend, KeysHost, PlayersHost, RecipesBackend, RecipesHost, TagsHost};
    use mod_api::serde_json::{Value, json};
    use mod_api::testing::FakeHost;

    struct MudFacts {
        fake: FakeHost,
        blocks: Vec<(BlockKey, Option<ItemKey>)>,
        tagged: Vec<BlockKey>,
    }

    impl Host for MudFacts {
        fn backend(&self) -> Option<BackendRef<'_>> {
            Some(mod_api::__private::parts_installation::backend_ref(self))
        }
    }
    impl ServerHost for MudFacts {}
    impl Backend for MudFacts {}
    mod_api::impl_host_areas!(MudFacts, except(block_states, items, keys, tags, recipes));
    mod_api::impl_server_host_areas!(MudFacts);
    mod_api::impl_backend_areas!(MudFacts, except(keys, recipes));

    impl BlockStatesHost for MudFacts {
        fn fluid_key(&self, id: &str) -> Option<FluidKey> { self.fake.fluid_key(id) }
        fn block_item(&self, block: BlockKey) -> Option<ItemKey> {
            self.blocks.iter().find(|row| row.0 == block)?.1
        }
    }
    impl ItemsHost for MudFacts {
        fn item_key(&self, id: &Identifier) -> Option<ItemKey> { self.fake.item_key(id) }
        fn max_stack_size(&self, item: ItemKey) -> Option<u32> { self.fake.max_stack_size(item) }
    }
    impl KeysHost for MudFacts {
        fn block_keys(&self) -> Vec<BlockKey> { self.blocks.iter().map(|(key, _)| *key).collect() }
    }
    impl KeysBackend for MudFacts {
        fn item_key_id(&self, key: ItemKey) -> String { key.id(&self.fake) }
    }
    impl RecipesBackend for MudFacts {
        fn recipe_ingredient_test(&self, i: &Ingredient, stack: &ItemStack) -> bool {
            i.items.contains(&stack.item().id(self))
        }
    }
    impl RecipesHost for MudFacts {
        fn recipe_ingredient(&self, json: &str) -> Result<Option<Ingredient>, RecipeJsonError> {
            let value: Value = mod_api::serde_json::from_str(json).map_err(|_| RecipeJsonError::InvalidJson)?;
            Ok(value.as_str().and_then(|id| {
                self.item_key(&Identifier::parse(id).ok()?)?;
                Some(Ingredient::of(vec![id.to_owned()]))
            }))
        }

        fn recipe_result(&self, json: &str) -> Result<Option<ItemStack>, RecipeJsonError> {
            let value: Value = mod_api::serde_json::from_str(json).map_err(|_| RecipeJsonError::InvalidJson)?;
            Ok(value["id"].as_str().and_then(|id| stack_of(self, id, 1)))
        }
    }
    impl TagsHost for MudFacts {
        fn block_in_tag(&self, key: BlockKey, tag: &str) -> Option<bool> {
            Some(tag == "minecraft:convertible_to_mud" && self.tagged.contains(&key))
        }
        fn fluid_is_same(&self, fluid: &str, other: &str) -> bool { fluid == other }
    }

    fn world() -> MudFacts {
        let mut fake = FakeHost::new();
        let all = [
            "minecraft:dirt", "minecraft:coarse_dirt", "minecraft:rooted_dirt",
            "minecraft:air", "minecraft:mud", "minecraft:stone", "example:item_for_tagged_block",
            "create:wheat_flour", "minecraft:water_bucket", "create:dough", "minecraft:bucket",
            "create:bar_of_chocolate", "create:builders_tea", "minecraft:glass_bottle",
            "minecraft:potion", "minecraft:splash_potion", "minecraft:sponge",
        ];
        fake.registries.resolve_items(all.map(|id| Identifier::parse(id).unwrap())).unwrap();
        fake.registries.resolve_fluids([
            "minecraft:water", "create:chocolate", "create:potion", "create:honey", "create:tea",
        ]).unwrap();
        let make_opaque = mod_api::__private::parts_installation::block_key;
        let key = |id: &str| fake.item_key(&Identifier::parse(id).unwrap());
        let blocks = [
            (make_opaque(0), key(all[0])),
            (make_opaque(1), key(all[1])),
            (make_opaque(2), key(all[2])),
            (make_opaque(3), key(all[3])),
            (make_opaque(4), key(all[5])),
            (make_opaque(5), key(all[6])),
            (make_opaque(6), None),
            (make_opaque(7), key(all[1])),
        ].into();
        let tagged = vec![make_opaque(0), make_opaque(1), make_opaque(2), make_opaque(3),
                          make_opaque(5), make_opaque(6), make_opaque(7)];
        MudFacts { fake, blocks, tagged }
    }

    #[test]
    fn dough_uses_original_item_priority_and_empty_basin_crafting_remainder_grid() {
        let h = world();
        let flour = Ingredient::of(vec!["create:wheat_flour".into()]);
        let bucket = Ingredient::of(vec!["minecraft:water_bucket".into()]);
        let output = vec![(stack_of(&h, "create:dough", 1).unwrap(), 1.)];
        let wet = Rec { fluids: vec![FluidIng {
            m: FluidMatch::Exact(vec![FluidKind::plain("minecraft:water")]), amount: 1000,
        }], ..Rec::items(vec![flour.clone()], output.clone(), 0) };
        let dry = Rec::items(vec![flour, bucket], output, 0);
        let mut candidates = [wet, dry];
        order_basin_recipes(&mut candidates);
        let mut b = Basin { facing: IVec3::NEG_Y, ..Basin::fresh() };
        b.input[0] = stack_of(&h, "create:wheat_flour", 1);
        let mut named = stack_of(&h, "minecraft:water_bucket", 1).unwrap();
        crate::package::set_component(&mut named, "minecraft:custom_name", Some(Tag::String("Source".into())));
        b.input[1] = Some(named.clone());
        b.tanks[0] = Some((FluidKind::plain("minecraft:water"), 1000));
        b.output = vec![stack_of(&h, "minecraft:stone", 64); 9];
        // No output room: neither recipe debits a component-bearing input or fluid.
        assert!(candidates.iter().all(|r| !basin_apply(&h, &mut b, r, Outlet::default(), true)));
        assert_eq!(b.input[1].as_ref().unwrap().components(), named.components());
        assert_eq!(b.tanks[0].as_ref().unwrap().1, 1000);
        b.output[0] = None;
        let rec = candidates.iter().find(|r| basin_apply(&h, &mut b, r, Outlet::default(), false)).unwrap();
        assert_eq!(rec.ings.len(), 2);
        assert!(b.input[1].is_some());
        assert!(basin_apply(&h, &mut b, rec, Outlet::default(), true));
        assert!(b.input[0].is_none() && b.input[1].is_none());
        assert_eq!(b.output[0].as_ref().unwrap().item().id(&h), "create:dough");
        assert_eq!(b.tanks[0].as_ref().unwrap().1, 1000);
        assert!(b.overflow.is_empty());
        assert!(b.output.iter().flatten().all(|s| s.item().id(&h) != "minecraft:bucket"));
    }

    #[test]
    fn original_mud_uses_the_live_block_tag_projection_and_conserves_inputs() {
        let mut host = world();
        let raw: Value = mod_api::serde_json::from_str(include_str!(
            "../data/create/recipe/mixing/mud_by_mixing.json"
        )).unwrap();
        let r = Recipe::new("create:mixing/mud_by_mixing", "create:mixing", raw.into());
        let recipe = processing(&host, &r).unwrap();
        assert_eq!(recipe.ings[0].order, [
            "minecraft:dirt", "minecraft:coarse_dirt", "minecraft:rooted_dirt",
            "example:item_for_tagged_block",
        ]);
        assert_eq!(recipe.fluids[0].amount, 250);

        let mut basin = Basin { facing: IVec3::NEG_Y, ..Basin::fresh() };
        basin.input[0] = stack_of(&host, "minecraft:stone", 1);
        basin.tanks[0] = Some((FluidKind::plain("minecraft:water"), 1000));
        assert!(!basin_apply(&host, &mut basin, &recipe, Outlet::default(), true));
        assert_eq!(basin.tanks[0].as_ref().unwrap().1, 1000);
        basin.input[0] = stack_of(&host, "minecraft:rooted_dirt", 1);
        assert!(basin_apply(&host, &mut basin, &recipe, Outlet::default(), true));
        assert_eq!(basin.tanks[0].as_ref().unwrap().1, 750);
        assert!(basin.input[0].is_none());
        assert_eq!(basin.output[0].as_ref().unwrap().item().id(&host), "minecraft:mud");

        host.tagged.clear();
        let rebuilt = processing(&host, &r).unwrap();
        assert!(rebuilt.ings[0].items.is_empty());
        assert!(machine_ingredient(&host, &json!({"type":"neoforge:block_tag",
            "tag":"minecraft:convertible_to_mud", "unsupported": true})).is_none());
    }

    #[test]
    fn original_chocolate_melting_checks_heat_and_buffers_entire_side_output() {
        let host = world();
        let raw: Value = mod_api::serde_json::from_str(include_str!(
            "../data/create/recipe/mixing/chocolate_melting.json"
        )).unwrap();
        let recipe = processing(&host, &Recipe::new(
            "create:mixing/chocolate_melting", "create:mixing", raw.into()
        )).unwrap();
        let side = Outlet { facing: IVec3::X, items: true, fluid: true };
        let item_only = Outlet { fluid: false, ..side };
        let mut source = Basin { facing: IVec3::X, ..Basin::fresh() };
        source.input[0] = stack_of(&host, "create:bar_of_chocolate", 1);
        let chocolate = FluidKind::plain("create:chocolate");
        let water = FluidKind::plain("minecraft:water");
        source.tanks[2] = Some((chocolate.clone(), 1000));
        source.tanks[3] = Some((water.clone(), 1000));
        assert!(!basin_apply(&host, &mut source, &recipe, side, true));
        source.heat = 2;
        assert!(!basin_apply(&host, &mut source, &recipe, item_only, true));
        assert!(basin_apply(&host, &mut source, &recipe, side, false));
        assert!(source.input[0].is_some() && source.can_continue());
        assert!(basin_apply(&host, &mut source, &recipe, side, true));
        assert!(source.input[0].is_none() && !source.can_continue());
        assert_eq!(source.tanks[2], Some((chocolate.clone(), 1000)));
        assert_eq!(source.overflow_fluid, [(chocolate.clone(), 250)]);

        let mut receiver = Basin::fresh();
        receiver.tanks[0] = Some((chocolate.clone(), 900));
        clear_fluid_buffer(&mut source, |f, n| deliver_fluid(&host, &mut receiver, f, n));
        assert_eq!(receiver.tanks[0], Some((chocolate.clone(), 900)));
        assert_eq!(receiver.tanks[1], None); // Cannot split a variety to make room.
        assert_eq!(source.overflow_fluid, [(chocolate.clone(), 250)]);
        receiver.tanks[0] = Some((chocolate.clone(), 750));
        clear_fluid_buffer(&mut source, |f, n| deliver_fluid(&host, &mut receiver, f, n));
        assert_eq!(receiver.tanks[0], Some((chocolate.clone(), 1000)));
        assert!(source.can_continue());
        clear_fluid_buffer(&mut source, |_, _| panic!("already delivered"));
        assert_eq!(receiver.tanks[2], None);
        assert!(receiver.changed && receiver.save);

        let mut item_spout = Basin { heat: 2, facing: IVec3::X, ..Basin::fresh() };
        item_spout.input[0] = stack_of(&host, "create:bar_of_chocolate", 1);
        assert!(basin_apply(&host, &mut item_spout, &recipe, item_only, true));
        assert!(item_spout.can_continue());
        assert_eq!(item_spout.tanks[2], Some((chocolate, 250)));
    }

    #[test]
    fn changed_outlet_buffers_saved_components_and_down_discards_only_the_queue() {
        let host = world();
        let water = FluidKind::plain("minecraft:water");
        let potion = FluidKind::from_tag("create:potion".into(), Some(&Tag::compound([
            ("minecraft:potion_contents", Tag::String("minecraft:swiftness".into())),
            ("create:potion_fluid_bottle_type", Tag::String("splash".into())),
        ]))).unwrap();
        let mut source = Basin { facing: IVec3::Z, ..Basin::fresh() };
        source.tanks[0] = Some((water.clone(), 300));
        source.tanks[2] = Some((potion.clone(), 750));
        let side = Outlet { facing: IVec3::Z, items: true, fluid: true };
        move_outputs_to_spout(&mut source, Outlet { fluid: false, ..side });
        assert_eq!(source.tanks[2], Some((potion.clone(), 750)));
        assert!(source.can_continue());
        move_outputs_to_spout(&mut source, side);
        assert_eq!(source.tanks[2], None);
        assert_eq!(source.overflow_fluid, [(potion.clone(), 750)]);
        let saved = save_basin(&host, &source);
        let mut loaded = Basin { facing: IVec3::Z, ..Basin::fresh() };
        load_basin(&host, &saved, &mut loaded);
        assert_eq!(loaded.overflow_fluid, [(potion.clone(), 750)]);
        let mut receiver = Basin::fresh();
        clear_fluid_buffer(&mut loaded, |f, n| deliver_fluid(&host, &mut receiver, f, n));
        assert_eq!(receiver.tanks[0], Some((potion.clone(), 750)));
        assert!(loaded.can_continue());
        assert!(!save_basin(&host, &loaded).contains_key(&"FluidOverflow".into()));

        source.facing = IVec3::NEG_Y;
        clear_fluid_buffer(&mut source, |_, _| panic!("down is not a receiver"));
        assert!(source.can_continue());
        assert_eq!(source.tanks[0], Some((water, 300)));
        assert_eq!(source.tanks[2], None);
    }

    #[test]
    fn basin_hand_preserves_original_potion_components_and_whole_container_capacity() {
        let h = world();
        let mut potion = stack_of(&h, "minecraft:splash_potion", 1).unwrap();
        let contents = Tag::compound([
            ("potion", Tag::String("minecraft:swiftness".into())),
            ("custom_color", Tag::Int(0x18343a)),
        ]);
        crate::package::set_component(&mut potion, "minecraft:potion_contents", Some(contents.clone()));
        let pour = hand_vessel(&h, &potion).unwrap();
        let BasinVessel::Pour(kind, 250, Some(shell)) = &pour else { panic!("not a whole potion") };
        assert_eq!(shell.item().id(&h), "minecraft:glass_bottle");
        let old = [Some((kind.clone(), 900)), None, None, None];
        // Even the spare input tank is not used for the same fluid variety.
        assert!(hand_fluid_plan(&h, &old, &pour).is_none());
        let old = [Some((kind.clone(), 750)), None, None, None];
        let (got, receipt) = hand_fluid_plan(&h, &old, &pour).unwrap();
        assert!(matches!(receipt, VesselReceipt::Pour(Some(_))));
        assert_eq!(got, [Some((kind.clone(), 1000)), None, None, None]);

        let bottle = BasinVessel::Refill("minecraft:glass_bottle".into());
        let old = [Some((kind.clone(), 1)), None, Some((kind.clone(), 249)), None];
        assert!(hand_fluid_plan(&h, &old, &bottle).is_none()); // A single tank must have enough.
        let old = [Some((kind.clone(), 1)), None, Some((kind.clone(), 500)), None];
        let (got, receipt) = hand_fluid_plan(&h, &old, &bottle).unwrap();
        let VesselReceipt::Refill(drink) = receipt else { panic!("missing filled bottle") };
        assert_eq!(drink.item().id(&h), "minecraft:splash_potion");
        assert_eq!(crate::package::own(&drink, "minecraft:potion_contents"), Some(contents));
        assert_eq!(got, [Some((kind.clone(), 1)), None, Some((kind.clone(), 250)), None]);
    }

    #[test]
    fn basin_hand_does_not_use_spout_recipes_and_sponge_clears_all_native_varieties() {
        let h = world();
        let honey = FluidKind::plain("create:honey");
        let tea = FluidKind::plain("create:tea");
        let water = FluidKind::plain("minecraft:water");
        let choco = FluidKind::plain("create:chocolate");
        let bottle = BasinVessel::Refill("minecraft:glass_bottle".into());
        assert!(hand_fluid_plan(&h, &[Some((honey.clone(), 1000)), None, None, None], &bottle).is_none());
        let old = [Some((tea.clone(), 500)), None, Some((honey.clone(), 1000)), None];
        let (next, receipt) = hand_fluid_plan(&h, &old, &bottle).unwrap();
        assert!(matches!(receipt, VesselReceipt::Refill(st) if st.item().id(&h)=="create:builders_tea"));
        assert_eq!(next, [Some((tea.clone(), 250)), None, Some((honey.clone(), 1000)), None]);

        let before = [Some((water, 321)), Some((choco, 1000)), Some((tea, 250)), Some((honey, 1000))];
        let (after, receipt) = hand_fluid_plan(&h, &before, &BasinVessel::Sponge).unwrap();
        assert!(matches!(receipt, VesselReceipt::Sponge));
        assert_eq!(after, [None, None, None, None]);
        assert!(before.iter().all(Option::is_some));
        assert!(hand_fluid_plan(&h, &after, &BasinVessel::Sponge).is_none());
    }

    #[test]
    fn basin_hand_returns_and_credits_only_after_a_valid_native_basin_write() {
        let mut h = FakeHost::new();
        h.registries.resolve_items([
            "minecraft:splash_potion", "minecraft:glass_bottle", "minecraft:sponge",
        ].map(|id| Identifier::parse(id).unwrap())).unwrap();
        let uuid = 0xBA51;
        h.join(uuid, 80);
        let player = h.player(uuid).unwrap();
        let mut potion = stack_of(&h, "minecraft:splash_potion", 1).unwrap();
        crate::package::set_component(&mut potion, "minecraft:custom_name", Some(Tag::String("Retain me".into())));
        let bottle = stack_of(&h, "minecraft:glass_bottle", 1).unwrap();
        let sponge = stack_of(&h, "minecraft:sponge", 1).unwrap();
        for (hand, slot) in [(mod_api::Hand::Main, 0), (mod_api::Hand::Off, -106)] {
            let place = ItemPlace::PlayerHand { player: uuid, hand };
            h.players.get_mut(uuid).unwrap().slots.insert(slot, potion.clone());
            let served = |v: &ItemStack| VesselReceipt::Pour(Some(v.clone()));
            assert!(!commit_basin_hand(&mut h, player, &place, &potion, false, served(&bottle), |hh| {
                assert_eq!(place.stack(hh), Some(bottle.clone()));
                Err(()) // Inject stale/replaced holder refusal on the last write.
            }));
            assert_eq!(place.stack(&mut h), Some(potion.clone()));
            assert!(!commit_basin_hand(&mut h, player, &place, &bottle, false, served(&bottle), |_| {
                panic!("mismatched held snapshot must not reach the commit")
            }));
            assert!(commit_basin_hand(&mut h, player, &place, &potion, false, served(&bottle), |_| Ok(())));
            assert_eq!(place.stack(&mut h), Some(bottle.clone()));
            assert!(commit_basin_hand(&mut h, player, &place, &bottle, true, VesselReceipt::Refill(potion.clone()), |_| Ok(())));
            assert_eq!(place.stack(&mut h), Some(bottle.clone()));
            assert!(h.players.get(uuid).unwrap().given.is_empty());
            h.players.get_mut(uuid).unwrap().slots.insert(slot, sponge.clone());
            assert!(commit_basin_hand(&mut h, player, &place, &sponge, false, VesselReceipt::Sponge, |_| Ok(())));
            assert_eq!(place.stack(&mut h), Some(sponge.clone()));
        }
    }
}

/// Заполненная чаша (все девять входов заняты другими предметами) не принимает новый:
/// прежде `insert` отвечал «принято 1», хотя предмет никуда не записывался.
#[cfg(test)]
#[test]
fn full_basin_rejects_new_item() {
    use mod_api::__private::{ModPhase, PhaseOwner};
    use mod_api::prelude::ItemsHost;
    use mod_api::{HostTransaction, Identifier, testing::FakeHost};
    let _scope = PhaseOwner::scope(ModPhase::World);
    let mut h = FakeHost::new();
    let flour = Identifier::parse("create:wheat_flour").unwrap();
    let ids = ["stone", "dirt", "gravel", "sand", "cobblestone", "andesite", "diorite", "granite", "clay"]
        .map(|n| Identifier::parse(&format!("minecraft:{n}")).unwrap());
    h.registries.resolve_items(ids.clone().into_iter().chain([flour.clone()])).unwrap();
    let s = mod_api::ItemStack::new(h.item_key(&flour).unwrap(), 4).unwrap();
    let res = ItemResource::of(&s);
    let (pos, dim) = (IVec3::new(7, 0, 7), String::from("qa:full_basin"));
    let mut v = Basin::default();
    v.loaded = true;
    v.input = ids.iter().map(|x| mod_api::ItemStack::new(h.item_key(x).unwrap(), 64)).collect();
    basins(|a| a.insert((dim.clone(), pos), v));
    let items = BasinItems { dim, pos };
    for slot in 0..9 {
        let r: Result<(), ()> = h.transaction(|h, tx| {
            assert_eq!(items.insert(h, tx, slot, &res, 1), 0, "slot {slot}");
            Ok(())
        });
        assert!(r.is_ok());
    }
    assert_eq!(items.amount(&mut h, 0), 64);
}

/// Отмена транзакции возвращает содержимое чаши и жерновов (`txundo`): прежде вставка
/// оставалась, а изъятое пропадало (аудит 19 декабря, «3 вместо 4» и «1 вместо 0»).
#[cfg(test)]
#[test]
fn aborted_transfer_restores_basin_and_mill() {
    use mod_api::__private::{ModPhase, PhaseOwner};
    use mod_api::prelude::ItemsHost;
    use mod_api::{HostTransaction, Identifier, testing::FakeHost};
    mod_api::__private::part_tests::game_thread();
    let _scope = PhaseOwner::scope(ModPhase::World);
    let mut h = FakeHost::new();
    let flour = Identifier::parse("create:wheat_flour").unwrap();
    h.registries.resolve_items([flour.clone()]).unwrap();
    let s = mod_api::ItemStack::new(h.item_key(&flour).unwrap(), 4).unwrap();
    let res = ItemResource::of(&s);
    let dim = String::from("qa:txundo");

    // Чаша: изъятие из выхода и вставка во вход, обе отменены.
    let pos = IVec3::new(40, 0, 40);
    let mut v = Basin::default();
    v.loaded = true;
    v.input = vec![None; 9];
    v.output = vec![None; 9];
    v.output[0] = Some(s.clone());
    basins(|a| a.insert((dim.clone(), pos), v));
    let items = BasinItems { dim: dim.clone(), pos };
    let r: Result<(), ()> = h.transaction(|h, tx| {
        assert_eq!(items.extract(h, tx, 9, &res, 1), 1);
        assert_eq!(items.insert(h, tx, 0, &res, 1), 1);
        Err(())
    });
    assert!(r.is_err());
    assert_eq!(items.amount(&mut h, 9), 4, "выход чаши после отмены");
    assert_eq!(items.amount(&mut h, 0), 0, "вход чаши после отмены");

    // Принятая транзакция остаётся.
    let r: Result<(), ()> = h.transaction(|h, tx| {
        assert_eq!(items.extract(h, tx, 9, &res, 1), 1);
        Ok(())
    });
    assert!(r.is_ok());
    assert_eq!(items.amount(&mut h, 9), 3);

    // Вложенная: внутренняя отменена, внешняя принята — остаётся только внешнее изъятие.
    let r: Result<(), ()> = h.transaction(|h, tx| {
        assert_eq!(items.extract(h, tx, 9, &res, 1), 1);
        let inner: Result<(), ()> = h.transaction(|h, tx| {
            assert_eq!(items.extract(h, tx, 9, &res, 1), 1);
            Err(())
        });
        assert!(inner.is_err());
        assert_eq!(items.amount(h, 9), 2);
        Ok(())
    });
    assert!(r.is_ok());
    assert_eq!(items.amount(&mut h, 9), 2);

    // Жернова: изъятие готового отменено.
    let mpos = IVec3::new(56, 0, 40);
    let mut m = Mill::default();
    m.loaded = true;
    m.output = vec![None; 9];
    m.output[0] = Some(s.clone());
    mills(|a| a.insert((dim.clone(), mpos), m));
    let mill = MillItems { dim: dim.clone(), pos: mpos };
    let r: Result<(), ()> = h.transaction(|h, tx| {
        assert_eq!(mill.extract(h, tx, 1, &res, 1), 1);
        Err(())
    });
    assert!(r.is_err());
    assert_eq!(mill.amount(&mut h, 1), 4, "выход жерновов после отмены");
}

#[cfg(test)]
mod mixer_return {
    use super::*;
    use mod_api::{prelude::BlockEntitiesServerHost,testing::FakeHost};
    #[derive(Default)]struct Quiet(usize);
    impl Host for Quiet{} impl ServerHost for Quiet{}
    mod_api::impl_host_areas!(Quiet);mod_api::impl_server_host_areas!(Quiet,except(block_entities));
    impl BlockEntitiesServerHost for Quiet {fn block_entity_sync(&mut self,_:[i32;3]){self.0+=1;}}
    fn saved(r:i32,t:i32)->Compound{
        let mut c=Compound::new();c.insert("Running".into(),Tag::Int(r));c.insert("Ticks".into(),Tag::Int(t));
        let mut n=Compound::new();n.insert(MIXER_SHOW.into(),Tag::Compound(c));n
    }
    fn state(n:&Compound)->(i32,i32){
        let Some(Tag::Compound(v))=n.get(&MIXER_SHOW.into())else{panic!()};
        let(Some(Tag::Int(r)),Some(Tag::Int(t)))=(v.get(&"Running".into()),v.get(&"Ticks".into()))else{panic!()};(*r,*t)
    }
    #[test]
    fn every_saved_return_phase_lifts_without_a_basin_or_consuming_anything_again() {
        use mod_api::__private::{ModPhase,PhaseOwner};let _scope=PhaseOwner::scope(ModPhase::World);
        let p=IVec3::new(90,62,12);let l=FakeHost::new().level.level();let mut host=Quiet(0);let mut cases=0;
        for start in 21..=40 { let dim=format!("qa:mix-return-{start}");let k=(dim.clone(),p);let mut n=saved(1,start);
            crate::mech::machine_fixture_speed(&dim,p,0.); // no new mixing possible, return should still finish.
            for phase in start..=40 {
                let _=mixers(|map|map.remove(&k)); // volatile state is dropped on every cut
                assert!(mixer_tick(&mut host,&dim,l,p,&mut n),"saved return frame {phase} was not advanced");
                assert_eq!(state(&n),if phase<40{(1,phase+1)}else{(0,0)});
                assert!(mixers(|m|m.get(&k).is_some_and(|v|v.recipe.is_none())));cases+=1;
            }
            let _=mixers(|m|m.remove(&k));assert!(!mixer_tick(&mut host,&dim,l,p,&mut n));assert_eq!(state(&n),(0,0));
            let _=mixers(|m|m.remove(&k));
        } assert_eq!(host.0,cases);println!("MIXER_SAFE_RETURN {cases} cold transitions");
    }
}
