//! RedstoneRequesterMenu, GhostItemMenu, RedstoneRequesterConfigurationPacket (Create, MIT).
//! Фильтр отправлений (Create, MIT): PackageFilterItem, PackageFilterMenu, FilterItemStack.PackageFilterItemStack, FilterScreenPacket.
//! Фильтры Create: фильтр предметов (`create:filter`) и фильтр атрибутов
//! (`create:attribute_filter`). Порт `FilterItem`, `ListFilterItem`, `AttributeFilterItem`,
//! `FilterItemStack`, `AbstractFilterMenu`, `FilterMenu`, `AttributeFilterMenu`,
//! `GhostItemMenu`, `HeldItemGhostItemMenu`, `FilterScreenPacket`, `AllItemAttributeTypes` и
//! атрибутов из `content/logistics/item/filter/attribute` из Create (MIT, см.
//! THIRD_PARTY_NOTICES.md). Экран — в `filterui.rs`.
//!
//! Отличия, которых в Horizon не избежать:
//! - меню без блока Horizon не показывает, поэтому меню фильтра — сеанс на сервере, а экран —
//!   собственный экран мода, который рисует сервер­ное состояние (слоты, предмет на курсоре);
//! - данные фильтра лежат в `minecraft:custom_data` (у Horizon нет компонентов `create:*`);
//! - теги предмета берутся из списка всех тегов предметов игры (`filterdata.rs`): перечислить
//!   теги одного предмета Horizon не умеет; так же — состав творческих вкладок и наибольшие
//!   уровни чар.

use super::*;
use mod_api::{Compound, ComponentId, ItemResource, ItemStack, PayloadCodec, Tag};

pub(crate) const FILTER: &str = "create:filter";
pub(crate) const ATTRIBUTE_FILTER: &str = "create:attribute_filter";
pub(crate) const PACKAGE_FILTER: &str = "create:package_filter";
/// Ключ данных фильтра в `minecraft:custom_data`.
const DATA_KEY: &str = "create_filter";

// ───────────────────────── данные ─────────────────────────

fn get<'a>(c: &'a Compound, k: &str) -> Option<&'a Tag> {
    c.iter().find(|(key, _)| key.to_string_lossy() == k).map(|(_, v)| v)
}

fn jstr(s: &str) -> Tag {
    Tag::String(s.into())
}

fn tag_str(t: Option<&Tag>) -> String {
    match t {
        Some(Tag::String(s)) => s.to_string_lossy(),
        _ => String::new(),
    }
}

fn tag_int(t: Option<&Tag>) -> i32 {
    match t {
        Some(Tag::Byte(v)) => *v as i32,
        Some(Tag::Short(v)) => *v as i32,
        Some(Tag::Int(v)) => *v,
        Some(Tag::Long(v)) => *v as i32,
        _ => 0,
    }
}

/// Свой (не по умолчанию) компонент стака.
fn own(stack: &ItemStack, id: &str) -> Option<Tag> {
    stack.components().and_then(|c| get(c.as_nbt(), id).cloned())
}

/// Действующее значение компонента: своё или предмета.
fn comp(host: &dyn Host, stack: &ItemStack, id: &str) -> Option<Tag> {
    ItemResource::of(stack).value(host, &ComponentId::new(id)?)
}

fn data(stack: &ItemStack) -> Option<Compound> {
    match own(stack, "minecraft:custom_data") {
        Some(Tag::Compound(c)) => match get(&c, DATA_KEY) {
            Some(Tag::Compound(d)) => Some(d.clone()),
            _ => None,
        },
        _ => None,
    }
}

/// `LinkedControllerBindPacket`: записать призрачные предметы (без флагов фильтра).
pub(crate) fn save_items(host: &dyn Host, stack: &mut ItemStack, items: &[Option<ItemStack>]) {
    let mut d = data(stack).unwrap_or_default();
    let mut list = Vec::new();
    for (i, s) in items.iter().enumerate() {
        let Some(nbt) = s.as_ref().and_then(|s| s.to_nbt(host)) else { continue };
        let mut c = Compound::new();
        c.insert("Slot".into(), Tag::Int(i as i32));
        c.insert("Item".into(), Tag::Compound(nbt));
        list.push(Tag::Compound(c));
    }
    d.insert("Items".into(), Tag::List(list));
    write_data(stack, d);
}

fn write_data(stack: &mut ItemStack, d: Compound) {
    let mut custom = match own(stack, "minecraft:custom_data") {
        Some(Tag::Compound(c)) => c,
        _ => Compound::new(),
    };
    custom.insert(DATA_KEY.into(), Tag::Compound(d));
    let mut patch = Compound::new();
    patch.insert("minecraft:custom_data".into(), Tag::Compound(custom));
    let _ = stack.apply_components(&patch);
}

/// Строка в `minecraft:custom_data` под ключом `key`.
pub(crate) fn set_custom_text(stack: &mut ItemStack, key: &str, text: &str) {
    let mut custom = Compound::new();
    custom.insert(key.into(), Tag::String(text.into()));
    let mut patch = Compound::new();
    patch.insert("minecraft:custom_data".into(), Tag::Compound(custom));
    let _ = stack.apply_components(&patch);
}

pub(crate) fn id_of(host: &dyn Host, stack: &ItemStack) -> String {
    stack.item().id(host).as_str().to_owned()
}

/// Компонент предмета по имени.
pub(crate) fn comp_of(host: &dyn Host, stack: &ItemStack, id: &str) -> Option<Tag> {
    comp(host, stack, id)
}

pub(crate) fn is_filter_item(host: &dyn Host, stack: &ItemStack) -> bool {
    matches!(id_of(host, stack).as_str(), FILTER | ATTRIBUTE_FILTER | PACKAGE_FILTER)
}

/// Атрибут предмета (`ItemAttribute`): вид (`AllItemAttributeTypes`, без `create:`) и значение
/// у видов с параметром.
#[derive(Clone, Debug, PartialEq, Eq, PayloadCodec)]
pub struct Attr {
    pub kind: String,
    pub value: String,
}

/// Режим фильтра атрибутов (`AttributeFilterWhitelistMode`).
pub(crate) const WHITELIST_DISJ: i32 = 0;
pub(crate) const WHITELIST_CONJ: i32 = 1;
pub(crate) const BLACKLIST: i32 = 2;

/// Содержимое фильтра предметов: 18 призрачных слотов и флаги.
#[derive(Clone, Default)]
pub(crate) struct ListData {
    pub items: Vec<Option<ItemStack>>,
    pub blacklist: bool,
    pub respect: bool,
}

pub(crate) fn list_data(host: &dyn Host, stack: &ItemStack) -> ListData {
    let mut out = ListData { items: vec![None; 18], ..Default::default() };
    let Some(d) = data(stack) else { return out };
    if let Some(Tag::List(items)) = get(&d, "Items") {
        for t in items {
            let Tag::Compound(c) = t else { continue };
            let slot = tag_int(get(c, "Slot"));
            let Some(Tag::Compound(item)) = get(c, "Item") else { continue };
            if (0..18).contains(&slot) {
                out.items[slot as usize] = ItemStack::from_nbt(host, item);
            }
        }
    }
    out.blacklist = tag_int(get(&d, "Blacklist")) != 0;
    out.respect = tag_int(get(&d, "RespectNBT")) != 0;
    out
}

/// `FilterMenu.saveData`: предметы (если есть хоть один), флаги — всегда.
fn save_list(host: &dyn Host, stack: &mut ItemStack, l: &ListData) {
    let mut d = Compound::new();
    if l.items.iter().any(|s| s.is_some()) {
        let mut items = Vec::new();
        for (i, s) in l.items.iter().enumerate() {
            let Some(nbt) = s.as_ref().and_then(|s| s.to_nbt(host)) else { continue };
            let mut c = Compound::new();
            c.insert("Slot".into(), Tag::Int(i as i32));
            c.insert("Item".into(), Tag::Compound(nbt));
            items.push(Tag::Compound(c));
        }
        d.insert("Items".into(), Tag::List(items));
    }
    d.insert("RespectNBT".into(), Tag::Byte(l.respect as i8));
    d.insert("Blacklist".into(), Tag::Byte(l.blacklist as i8));
    write_data(stack, d);
}

#[derive(Clone, Default)]
pub(crate) struct AttrData {
    pub mode: i32,
    pub attrs: Vec<(Attr, bool)>,
}

pub(crate) fn attr_data(stack: &ItemStack) -> AttrData {
    let mut out = AttrData { mode: WHITELIST_DISJ, attrs: Vec::new() };
    let Some(d) = data(stack) else { return out };
    out.mode = tag_int(get(&d, "WhitelistMode")).clamp(0, 2);
    if let Some(Tag::List(list)) = get(&d, "MatchedAttributes") {
        for t in list {
            let Tag::Compound(c) = t else { continue };
            let kind = tag_str(get(c, "Type"));
            if kind.is_empty() {
                continue;
            }
            out.attrs.push((Attr { kind, value: tag_str(get(c, "Value")) }, tag_int(get(c, "Inverted")) != 0));
        }
    }
    out
}

/// Фильтр атрибутов «есть тег» (`BlueprintItem.convertIItemListToFilter`).
pub(crate) fn tag_filter(host: &dyn Host, tag: &str) -> Option<ItemStack> {
    let mut s = crate::sawing::stack_of(host, ATTRIBUTE_FILTER, 1)?;
    save_attrs(&mut s, &AttrData { mode: WHITELIST_DISJ, attrs: vec![(Attr { kind: "in_tag".into(), value: tag.to_owned() }, false)] });
    Some(s)
}

fn save_attrs(stack: &mut ItemStack, a: &AttrData) {
    let mut d = Compound::new();
    d.insert("WhitelistMode".into(), Tag::Int(a.mode));
    let list = a
        .attrs
        .iter()
        .map(|(at, inv)| {
            let mut c = Compound::new();
            c.insert("Type".into(), jstr(&at.kind));
            c.insert("Value".into(), jstr(&at.value));
            c.insert("Inverted".into(), Tag::Byte(*inv as i8));
            Tag::Compound(c)
        })
        .collect();
    d.insert("MatchedAttributes".into(), Tag::List(list));
    write_data(stack, d);
}

// ───────────────────────── FilterItemStack.test ─────────────────────────

fn same_components(a: &ItemStack, b: &ItemStack) -> bool {
    a.same_item(b) && a.same_components(b)
}

/// `FilterItem.testDirect`.
fn test_direct(filter: &ItemStack, stack: &ItemStack, match_nbt: bool) -> bool {
    if match_nbt { same_components(filter, stack) } else { filter.same_item(stack) }
}

/// Фильтр в слоте блока (`FilteringBehaviour.filter`) хранится целиком, с данными фильтра
/// (список, атрибуты): по одному id список не проверить. Ключ `key` — список из 0 или 1
/// предмета (список при слиянии данных заменяется целиком, а составной тег — нет).
pub(crate) fn slot_save(host: &dyn Host, c: &mut Compound, key: &str, f: Option<&ItemStack>) {
    let one = f.and_then(|s| {
        let mut s = s.clone();
        s.set_count(1).ok()?;
        s.to_nbt(host)
    });
    c.insert(key.into(), Tag::List(one.into_iter().map(Tag::Compound).collect()));
}

/// Фильтр из слота (`slot_save`).
pub(crate) fn slot_load(host: &dyn Host, c: &Compound, key: &str) -> Option<ItemStack> {
    match c.get(&key.into()) {
        Some(Tag::List(l)) => l.iter().find_map(|t| match t {
            Tag::Compound(x) => ItemStack::from_nbt(host, x),
            _ => None,
        }),
        _ => None,
    }
}

/// `FilterItemStack.test(world, stack)`: пустой фильтр пропускает всё.
pub(crate) fn test(host: &dyn ServerHost, level: LevelRef, filter: Option<&ItemStack>, stack: &ItemStack) -> bool {
    match filter {
        None => true,
        Some(f) => test_with(host, level, f, stack, false),
    }
}

/// FilterItemStack.test(FluidStack): атрибуты и адреса посылок жидкости не соответствуют.
pub(crate) fn test_fluid(host: &dyn Host, filter: Option<&ItemStack>, fluid: &str) -> bool {
    test_fluid_kind(host,filter,&crate::material_potions::Kind::plain(fluid))
}
pub(crate) fn test_fluid_kind(host: &dyn Host, filter: Option<&ItemStack>, fluid: &crate::material_potions::Kind) -> bool {
    fn match_one(host:&dyn Host,f:&ItemStack,fluid:&crate::material_potions::Kind,respect:bool,depth:u8)->bool {
        if depth>=12 { return false }
        if id_of(host, f) == FILTER && f.components().is_some_and(|c| !c.as_nbt().is_empty()) {
            let l = list_data(host, f);
            return l.items.iter().flatten().any(|s|match_one(host,s,fluid,l.respect,depth+1)) != l.blacklist;
        }
        crate::fluids::emptying(host,f).is_some_and(|(got,_,_)| {
            if respect { got.compatible(host,fluid) } else { got.id()==fluid.id() || host.fluid_is_same(got.id(),fluid.id()) }
        })
    }
    filter.is_none_or(|f|match_one(host,f,fluid,true,0))
}

fn test_with(host: &dyn ServerHost, level: LevelRef, filter: &ItemStack, stack: &ItemStack, match_nbt: bool) -> bool {
    // `FilterItemStack.of`: обёртка фильтра — только у фильтра с данными.
    let configured = filter.components().is_some_and(|c| !c.as_nbt().is_empty());
    match id_of(host, filter).as_str() {
        PACKAGE_FILTER if configured => {
            let address = crate::package::address(filter);
            (address.trim().is_empty() && test_direct(filter, stack, match_nbt))
                || (crate::package::is_package(host, stack) && crate::package::match_address(&crate::package::address(stack), &address))
        }
        _ if !match_nbt && crate::package::is_package(host, filter) && crate::package::is_package(host, stack) => true,
        FILTER if configured => {
            let l = list_data(host, filter);
            for f in l.items.iter().flatten() {
                if test_with(host, level, f, stack, l.respect) {
                    return !l.blacklist;
                }
            }
            l.blacklist
        }
        ATTRIBUTE_FILTER if configured => {
            let a = attr_data(filter);
            for (at, inverted) in &a.attrs {
                let matches = applies(host, level, at, stack) != *inverted;
                match (matches, a.mode) {
                    (true, BLACKLIST) => return false,
                    (true, WHITELIST_DISJ) => return true,
                    (false, WHITELIST_CONJ) => return false,
                    _ => {}
                }
            }
            a.mode != WHITELIST_DISJ
        }
        _ => test_direct(filter, stack, match_nbt),
    }
}

// ───────────────────────── атрибуты (AllItemAttributeTypes) ─────────────────────────

/// Виды без параметра, в порядке регистрации.
const SINGLETONS: &[&str] = &[
    "placeable",
    "consumable",
    "fluid_container",
    "enchanted",
    "max_enchanted",
    "renamed",
    "damaged",
    "badly_damaged",
    "not_stackable",
    "equipable",
    "furnace_fuel",
    "washable",
    "hauntable",
    "crushable",
    "smeltable",
    "smokable",
    "blastable",
    "compostable",
];

/// `DyeColor`: имя и цвет фейерверка, в порядке `DyeColor.values()`.
pub(crate) const DYES: &[(&str, i32)] = &[
    ("white", 0xF0F0F0),
    ("orange", 0xEB8844),
    ("magenta", 0xC354CD),
    ("light_blue", 0x6689D3),
    ("yellow", 0xDECF2A),
    ("lime", 0x41CD34),
    ("pink", 0xD88198),
    ("gray", 0x434343),
    ("light_gray", 0xABABAB),
    ("cyan", 0x287697),
    ("purple", 0x7B2FBE),
    ("blue", 0x253192),
    ("brown", 0x51301A),
    ("green", 0x3B511A),
    ("red", 0xB3312C),
    ("black", 0x1E1B1B),
];

/// Use the same live recipe generation as the fan itself.
fn fan_processable(host: &dyn ServerHost, stack: &ItemStack, haunting: bool) -> bool {
    if haunting { crate::processing::haunting(host, stack).is_some() }
    else { crate::processing::splashing(host, stack).is_some() }
}

fn recipe(host: &dyn ServerHost, level: LevelRef, kind: &str, stack: &ItemStack) -> bool {
    let Ok(id) = mod_api::Identifier::parse(kind) else { return false };
    level.recipe_for(host, &id, &mod_api::RecipeInput::Single(stack.clone())).ok().flatten().is_some()
}

/// Чары стака: (id, уровень) из компонента `id`.
fn enchant_list(host: &dyn Host, stack: &ItemStack, id: &str) -> Vec<(String, i32)> {
    let Some(Tag::Compound(c)) = comp(host, stack, id) else { return Vec::new() };
    // Формат 1.21.5+: {"minecraft:sharpness": 5}; старый: {levels: {...}}.
    let map = match get(&c, "levels") {
        Some(Tag::Compound(l)) => l.clone(),
        _ => c,
    };
    map.iter().map(|(k, v)| (k.to_string_lossy(), tag_int(Some(v)))).filter(|(_, l)| *l > 0).collect()
}

/// `EnchantmentHelper.getEnchantmentsForCrafting`.
fn crafting_enchants(host: &dyn Host, stack: &ItemStack) -> Vec<(String, i32)> {
    if id_of(host, stack) == "minecraft:enchanted_book" {
        enchant_list(host, stack, "minecraft:stored_enchantments")
    } else {
        enchant_list(host, stack, "minecraft:enchantments")
    }
}

/// `ItemStack.isDamageableItem`, урон и наибольший урон.
pub(crate) fn damage_of(host: &dyn Host, stack: &ItemStack) -> Option<(u32, u32)> {
    let max = tag_int(comp(host, stack, "minecraft:max_damage").as_ref());
    if max <= 0 || comp(host, stack, "minecraft:unbreakable").is_some() {
        return None;
    }
    Some((stack.damage(), max as u32))
}

pub(crate) fn max_stack(host: &dyn Host, stack: &ItemStack) -> u32 {
    match comp(host, stack, "minecraft:max_stack_size") {
        Some(t) => tag_int(Some(&t)).max(1) as u32,
        None => host.max_stack_size(stack.item()).unwrap_or(64).max(1),
    }
}

/// Простой текст компонента-текста из NBT.
pub(crate) fn plain_text(t: &Tag) -> String {
    match t {
        Tag::String(s) => s.to_string_lossy(),
        Tag::Compound(c) => {
            let mut s = tag_str(get(c, "text"));
            if let Some(Tag::List(extra)) = get(c, "extra") {
                for e in extra {
                    s.push_str(&plain_text(e));
                }
            }
            s
        }
        Tag::List(l) => l.iter().map(plain_text).collect(),
        _ => String::new(),
    }
}

/// `ItemNameAttribute.extractCustomName`: имя ещё раз читается как JSON (нестрого, как Gson);
/// имя, которое так не читается (пробелы, знаки JSON), даёт пустую строку.
fn custom_name(host: &dyn Host, stack: &ItemStack) -> String {
    let Some(t) = comp(host, stack, "minecraft:custom_name") else { return String::new() };
    let s = plain_text(&t);
    if s.chars().any(|c| c.is_whitespace() || "{}[]:,;#=/\\\"'".contains(c)) {
        return String::new();
    }
    s
}

fn book(host: &dyn Host, stack: &ItemStack) -> Option<Compound> {
    match comp(host, stack, "minecraft:written_book_content") {
        Some(Tag::Compound(c)) => Some(c),
        _ => None,
    }
}

fn book_author(host: &dyn Host, stack: &ItemStack) -> String {
    book(host, stack).map(|c| tag_str(get(&c, "author"))).unwrap_or_default()
}

fn book_generation(host: &dyn Host, stack: &ItemStack) -> i32 {
    book(host, stack).map_or(-1, |c| tag_int(get(&c, "generation")))
}

/// `ColorAttribute.findMatchingDyeColors`.
fn dye_colors(host: &dyn Host, stack: &ItemStack) -> Vec<&'static str> {
    let id = id_of(host, stack);
    if let Some((name, _)) = DYES.iter().find(|(n, _)| id == format!("minecraft:{n}_dye")) {
        return vec![name];
    }
    let mut out: Vec<&'static str> = Vec::new();
    if matches!(id.as_str(), "minecraft:firework_rocket" | "minecraft:firework_star")
        && let Some(Tag::Compound(fw)) = comp(host, stack, "minecraft:fireworks")
        && let Some(Tag::List(explosions)) = get(&fw, "explosions")
    {
        for e in explosions {
            let Tag::Compound(e) = e else { continue };
            for key in ["colors", "fade_colors"] {
                let ints: Vec<i32> = match get(e, key) {
                    Some(Tag::IntArray(v)) => v.clone(),
                    Some(Tag::List(v)) => v.iter().map(|t| tag_int(Some(t))).collect(),
                    _ => Vec::new(),
                };
                for c in ints {
                    if let Some((n, _)) = DYES.iter().find(|(_, f)| *f == c)
                        && !out.contains(n)
                    {
                        out.push(n);
                    }
                }
            }
        }
    }
    let path = id.split_once(':').map_or(id.as_str(), |(_, p)| p);
    for (n, _) in DYES {
        if path.starts_with(&format!("{n}_")) && !out.contains(n) {
            out.push(n);
        }
    }
    out
}

/// Жидкость в предмете (`Capabilities.FluidHandler.ITEM`): у Horizon она есть только у вёдер.
pub(crate) fn item_fluids(host: &dyn Host, stack: &ItemStack) -> Option<Vec<String>> {
    let id = id_of(host, stack);
    if id == "minecraft:bucket" {
        return Some(vec!["minecraft:empty".into()]);
    }
    crate::fluids::emptying(host,stack).map(|(f,_,_)|vec![f.id().into()])
}

/// `ShulkerFillLevelAttribute.ShulkerLevels.canApply` для всех уровней.
fn shulker_levels(host: &dyn Host, stack: &ItemStack) -> Vec<&'static str> {
    let is_shulker = host.item_block(stack.item()).is_some_and(|b| b.id(host).as_str().ends_with("shulker_box"));
    if !is_shulker {
        return Vec::new();
    }
    let size = match comp(host, stack, "minecraft:container") {
        Some(Tag::List(items)) if !items.is_empty() => {
            if comp(host, stack, "minecraft:container_loot").is_some() {
                return Vec::new();
            }
            let mut slots: Vec<Option<ItemStack>> = vec![None; 27];
            let mut raw = 0;
            for t in &items {
                let Tag::Compound(c) = t else { continue };
                let slot = tag_int(get(c, "slot"));
                let Some(Tag::Compound(item)) = get(c, "item") else { continue };
                raw = raw.max(slot + 1);
                if (0..27).contains(&slot) {
                    slots[slot as usize] = ItemStack::from_nbt(host, item);
                }
            }
            if raw < 27 {
                raw
            } else if slots.iter().all(|s| s.as_ref().is_some_and(|s| s.count() > 0 && s.count() == max_stack(host, s))) {
                i32::MAX
            } else {
                raw
            }
        }
        _ => 0,
    };
    let level = if size == 0 {
        "empty"
    } else if size == i32::MAX {
        "full"
    } else {
        "partial"
    };
    vec![level]
}

fn singleton(host: &dyn ServerHost, level: LevelRef, kind: &str, s: &ItemStack) -> bool {
    match kind {
        "placeable" => host.item_block(s.item()).is_some(),
        "consumable" => comp(host, s, "minecraft:food").is_some(),
        "fluid_container" => item_fluids(host, s).is_some(),
        "enchanted" => !enchant_list(host, s, "minecraft:enchantments").is_empty(),
        "max_enchanted" => enchant_list(host, s, "minecraft:enchantments").iter().any(|(id, lvl)| {
            crate::filterdata::MAX_LEVELS.iter().find(|(e, _)| e == id).is_some_and(|(_, max)| *max as i32 <= *lvl)
        }),
        "renamed" => comp(host, s, "minecraft:custom_name").is_some(),
        "damaged" => damage_of(host, s).is_some_and(|(d, _)| d > 0),
        "badly_damaged" => damage_of(host, s).is_some_and(|(d, max)| d > 0 && d as f32 / max as f32 > 0.75),
        "not_stackable" => max_stack(host, s) <= 1 || damage_of(host, s).is_some_and(|(d, _)| d > 0),
        "equipable" => ItemResource::of(s).equippable_slot(host).is_some_and(|slot| !matches!(slot.as_str(), "mainhand" | "offhand")),
        "furnace_fuel" => host.item_burn_time(s.item()).is_some_and(|t| t > 0),
        "washable" => fan_processable(host, s, false),
        "hauntable" => fan_processable(host, s, true),
        "crushable" => crate::processing::crushing(host, s).is_some(),
        "smeltable" => recipe(host, level, "minecraft:smelting", s),
        "smokable" => recipe(host, level, "minecraft:smoking", s),
        "blastable" => recipe(host, level, "minecraft:blasting", s),
        "compostable" => host.item_compost_chance(s.item()).is_some_and(|c| c > 0.0),
        _ => false,
    }
}

pub(crate) fn in_tag(host: &dyn Host, stack: &ItemStack, tag: &str) -> bool {
    let Ok(id) = mod_api::Identifier::parse(tag) else { return false };
    let tags = host.tags();
    tags.key(&id).and_then(|k| tags.is_in_tag(stack.item(), k)).unwrap_or(false)
}

fn tab_mask(host: &dyn Host, stack: &ItemStack) -> u16 {
    let id = id_of(host, stack);
    if let Ok(i) = crate::filterdata::TAB_ITEMS.binary_search_by(|(i, _)| (*i).cmp(id.as_str())) {
        return crate::filterdata::TAB_ITEMS[i].1;
    }
    if crate::materials::compat_visible(host, &id) {
        if let Some(i) = crate::filterdata::TABS.iter().position(|(tab, _)| *tab == crate::materials::TAB) {
            return 1 << i;
        }
    }
    0
}

/// `ItemAttribute.appliesTo`.
pub(crate) fn applies(host: &dyn ServerHost, level: LevelRef, a: &Attr, s: &ItemStack) -> bool {
    match a.kind.as_str() {
        "in_tag" => in_tag(host, s, &a.value),
        "in_item_group" => crate::filterdata::TABS.iter().position(|(t, _)| *t == a.value).is_some_and(|i| tab_mask(host, s) & (1 << i) != 0),
        "added_by" => ItemResource::of(s).creator_mod_id(host).is_some_and(|m| m == a.value),
        "has_enchant" => crafting_enchants(host, s).iter().any(|(e, _)| *e == a.value),
        "shulker_fill_level" => shulker_levels(host, s).contains(&a.value.as_str()),
        "has_color" => dye_colors(host, s).contains(&a.value.as_str()),
        "has_fluid" => item_fluids(host, s).is_some_and(|f| f.contains(&a.value)),
        "has_name" => custom_name(host, s) == a.value,
        "book_author" => book_author(host, s) == a.value,
        "book_copy" => a.value.parse::<i32>().is_ok_and(|g| book_generation(host, s) == g),
        k if crate::blockprops::ATTRIBUTES.contains(&k) => crate::blockprops::applies(host, k, &a.value, s),
        k => singleton(host, level, k, s),
    }
}

/// Все атрибуты стака (`ItemAttributeType.getAllAttributes` по реестру).
pub(crate) fn all_attributes(host: &dyn ServerHost, level: LevelRef, s: &ItemStack) -> Vec<Attr> {
    let at = |kind: &str, value: String| Attr { kind: kind.to_owned(), value };
    let mut out: Vec<Attr> = SINGLETONS.iter().filter(|k| singleton(host, level, k, s)).map(|k| at(k, String::new())).collect();
    for t in crate::filterdata::ITEM_TAGS {
        if in_tag(host, s, t) {
            out.push(at("in_tag", (*t).to_owned()));
        }
    }
    let mask = tab_mask(host, s);
    for (i, (t, _)) in crate::filterdata::TABS.iter().enumerate() {
        if mask & (1 << i) != 0 {
            out.push(at("in_item_group", (*t).to_owned()));
        }
    }
    if let Some(m) = ItemResource::of(s).creator_mod_id(host) {
        out.push(at("added_by", m));
    }
    for (e, _) in crafting_enchants(host, s) {
        out.push(at("has_enchant", e));
    }
    for l in shulker_levels(host, s) {
        out.push(at("shulker_fill_level", l.to_owned()));
    }
    for c in dye_colors(host, s) {
        out.push(at("has_color", c.to_owned()));
    }
    for f in item_fluids(host, s).unwrap_or_default() {
        out.push(at("has_fluid", f));
    }
    let name = custom_name(host, s);
    if !name.is_empty() {
        out.push(at("has_name", name));
    }
    let author = book_author(host, s);
    if !author.is_empty() {
        out.push(at("book_author", author));
    }
    let generation = book_generation(host, s);
    if generation >= 0 {
        out.push(at("book_copy", generation.to_string()));
    }
    for k in crate::blockprops::ATTRIBUTES {
        if let Some(v) = crate::blockprops::attribute(host, k, s) {
            out.push(at(k, v));
        }
    }
    out
}

// ───────────────────────── текст атрибутов (клиент) ─────────────────────────

fn tr(host: &dyn ClientHost, key: &str) -> String {
    host.translate(key).unwrap_or_else(|| key.to_owned())
}

/// `ItemAttribute.format(inverted)` как простой текст.
pub(crate) fn format_attr(host: &dyn ClientHost, a: &Attr, inverted: bool) -> String {
    let (key, param): (String, String) = match a.kind.as_str() {
        "in_tag" => ("in_tag".into(), format!("#{}", a.value)),
        "in_item_group" => {
            let title = crate::filterdata::TABS.iter().find(|(t, _)| *t == a.value).map_or("<none>".to_owned(), |(_, k)| match k.strip_prefix('=') {
                Some(lit) => lit.to_owned(),
                None => tr(host, k),
            });
            ("in_item_group".into(), title)
        }
        "added_by" => {
            let name = match a.value.as_str() {
                "minecraft" => "Minecraft".to_owned(),
                "create" => "Create".to_owned(),
                m => {
                    let mut c = m.chars();
                    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
                }
            };
            ("added_by".into(), name)
        }
        "has_enchant" => {
            let (ns, path) = a.value.split_once(':').unwrap_or(("minecraft", &a.value));
            ("has_enchant".into(), tr(host, &format!("enchantment.{ns}.{path}")))
        }
        "shulker_fill_level" => ("shulker_level".into(), tr(host, &format!("create.item_attributes.shulker_level.{}", a.value))),
        "has_color" => ("color".into(), tr(host, &format!("color.minecraft.{}", a.value))),
        "has_fluid" => {
            let key = if a.value == "minecraft:empty" {
                "block.minecraft.air".to_owned()
            } else {
                let (ns, path) = a.value.split_once(':').unwrap_or(("minecraft", &a.value));
                format!("block.{ns}.{path}")
            };
            ("has_fluid".into(), tr(host, &key))
        }
        "has_name" => ("has_name".into(), a.value.clone()),
        "book_author" => ("book_author".into(), a.value.clone()),
        "book_copy" => {
            let k = match a.value.as_str() {
                "0" => "book_copy_original",
                "1" => "book_copy_first",
                "2" => "book_copy_second",
                _ => "book_copy_tattered",
            };
            (k.into(), String::new())
        }
        k => (k.into(), a.value.clone()),
    };
    let full = format!("create.item_attributes.{key}{}", if inverted { ".inverted" } else { "" });
    tr(host, &full).replace("%1$s", &param).replace("%s", &param)
}

// ───────────────────────── сеть ─────────────────────────

/// Действие на экране фильтра (клиент → сервер), `FilterScreenPacket` и клики меню.
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct FilterAct {
    pub kind: u8,
    pub slot: i32,
    pub button: i32,
    pub value: i32,
    pub slots: Vec<i32>,
    pub address: String,
    /// `ACT_GHOST`: стак.
    pub item: Vec<u8>,
}

/// Клик по слоту: `value` — вид клика (`ClickType`).
pub const ACT_CLICK: u8 = 1;
/// Раскладка перетаскиванием (`QUICK_CRAFT`): `button` — 0 поровну, 1 по одному, 2 полные
/// стопки (творческий); `slots` — слоты.
pub const ACT_DRAG: u8 = 2;
/// Кнопка режима: `value` — `OPT_*`.
pub const ACT_OPTION: u8 = 3;
/// Добавить атрибут: `slot` — номер в списке атрибутов образца, `button` — 1 обратный.
pub const ACT_ADD: u8 = 4;
/// Корзина: `clearContents`.
pub const ACT_CLEAR: u8 = 5;
/// Закрыть меню.
pub const ACT_CLOSE: u8 = 6;
pub const ACT_ADDRESS: u8 = 7;
pub const ACT_REQUESTER: u8 = 8;
/// `GhostItemSubmitPacket`: предмет `item` в призрачный слот `slot`.
pub const ACT_GHOST: u8 = 9;
/// `TypewriterKeySavePacket`: all keys of the typewriter, in `item`.
pub const ACT_KEYS: u8 = 10;

pub const CLICK_PICKUP: i32 = 0;
pub const CLICK_QUICK_MOVE: i32 = 1;
pub const CLICK_SWAP: i32 = 2;
pub const CLICK_CLONE: i32 = 3;
pub const CLICK_THROW: i32 = 4;
pub const CLICK_PICKUP_ALL: i32 = 6;

/// `FilterScreenPacket.Option`.
pub const OPT_WHITELIST: i32 = 0;
pub const OPT_WHITELIST2: i32 = 1;
pub const OPT_BLACKLIST: i32 = 2;
pub const OPT_RESPECT_DATA: i32 = 3;
pub const OPT_IGNORE_DATA: i32 = 4;

/// Слот за окном (`-999`): выбросить предмет с курсора.
pub const SLOT_OUTSIDE: i32 = -999;

/// Состояние меню фильтра (сервер → клиент). `open` 0 — закрыто, 1 — фильтр предметов,
/// 2 — фильтр атрибутов. Стаки — сетевое NBT (`ItemStack.to_nbt`), пустой вектор — пусто.
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct FilterSync {
    pub address: String,
    pub amounts: Vec<i32>,
    pub open: u8,
    pub selected_slot: i32,
    pub holder: Vec<u8>,
    pub inv: Vec<Vec<u8>>,
    pub carried: Vec<u8>,
    pub ghosts: Vec<Vec<u8>>,
    pub blacklist: bool,
    pub respect: bool,
    pub mode: i32,
    pub attrs: Vec<Attr>,
    pub inverted: Vec<bool>,
    pub options: Vec<Attr>,
}

pub(crate) static TO_CLIENT: OnceLock<ToClient<FilterSync>> = OnceLock::new();
pub(crate) static TO_SERVER: OnceLock<ToServer<FilterAct>> = OnceLock::new();
static ACTS: Mutex<Vec<(PlayerRef, FilterAct)>> = Mutex::new(Vec::new());

pub(crate) fn queue(player: PlayerRef, act: FilterAct) {
    let mut q = ACTS.lock().unwrap_or_else(|e| e.into_inner());
    if q.len() < 256 {
        q.push((player, act));
    }
}

pub(crate) fn encode(host: &dyn Host, s: Option<&ItemStack>) -> Vec<u8> {
    s.and_then(|s| s.to_nbt(host)).and_then(|c| Tag::Compound(c).to_network_bytes().ok()).unwrap_or_default()
}

pub(crate) fn decode(host: &dyn Host, b: &[u8]) -> Option<ItemStack> {
    if b.is_empty() {
        return None;
    }
    match Tag::from_network_bytes(b, None) {
        Ok((Tag::Compound(c), _)) => ItemStack::from_nbt(host, &c),
        _ => None,
    }
}

// ───────────────────────── меню на сервере ─────────────────────────

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    List,
    Attr,
    Package,
    Requester,
    /// `FactoryPanelSetItemMenu`: один призрачный слот.
    Gauge,
    /// `LinkedControllerMenu`: 12 призрачных слотов (по две частоты на кнопку), повторы можно.
    Controller,
    /// `LinkedTypewriterMenu`: the two frequencies of the key that is changed.
    Typewriter,
    /// `BindFrequencyMenu` of Loconautics: two frequencies in a row.
    Frequencies,
}

struct Session {
    /// Панель контроллера, для которой выбирается предмет.
    panel: Option<(String, crate::factory::PPos)>,
    requester: Option<(String, IVec3)>,
    amounts: Vec<i32>,
    address: String,
    kind: Kind,
    /// Выбранный слот хотбара, где лежит фильтр.
    slot: usize,
    holder: ItemStack,
    list: ListData,
    /// Фильтр атрибутов: призрачные слоты 0 (образец).
    reference: Option<ItemStack>,
    attrs: AttrData,
    carried: Option<ItemStack>,
    /// Что было отправлено в прошлый раз (инвентарь и курсор), чтобы слать только перемены.
    sent: Option<FilterSync>,
}

static SESSIONS: Mutex<Option<HashMap<u128, Session>>> = Mutex::new(None);

fn sessions<R>(f: impl FnOnce(&mut HashMap<u128, Session>) -> R) -> R {
    let mut g = SESSIONS.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(HashMap::new))
}

pub(crate) fn clear_server() {
    *SESSIONS.lock().unwrap_or_else(|e| e.into_inner()) = None;
    ACTS.lock().unwrap_or_else(|e| e.into_inner()).clear();
}

fn stack_matches(a: &ItemStack, b: &ItemStack) -> bool {
    same_components(a, b) && a.count() == b.count()
}

/// Основной инвентарь (0..36) по номерам `Inventory`.
fn inventory(host: &dyn ServerHost, p: PlayerRef) -> Vec<Option<ItemStack>> {
    let mut inv = vec![None; 36];
    for (i, s) in p.inventory_slots(host).unwrap_or_default() {
        if (i as usize) < 36 && s.count() > 0 {
            inv[i as usize] = Some(s);
        }
    }
    inv
}

fn inv_slot(host: &dyn ServerHost, p: PlayerRef, i: u32) -> Option<ItemStack> {
    p.inventory_slots(host).unwrap_or_default().into_iter().find(|(n, s)| *n == i && s.count() > 0).map(|(_, s)| s)
}

fn set_slot(host: &mut dyn ServerHost, p: PlayerRef, i: u32, s: Option<ItemStack>) {
    let s = s.filter(|s| s.count() > 0);
    let _ = p.set_inventory_slot(host, i, s);
}

/// Номер слота меню → номер в `Inventory` (меню: 27 слотов рюкзака, потом хотбар).
fn menu_to_inv(slot: i32) -> Option<u32> {
    match slot {
        0..27 => Some(slot as u32 + 9),
        27..36 => Some(slot as u32 - 27),
        _ => None,
    }
}

fn ghost_count(kind: Kind) -> usize {
    match kind {
        Kind::List => 18,
        Kind::Package => 0,
        Kind::Requester => 9,
        Kind::Gauge => 1,
        Kind::Controller => 12,
        Kind::Frequencies => 4,
        Kind::Attr | Kind::Typewriter => 2,
    }
}

fn creative(host: &dyn ServerHost, p: PlayerRef) -> bool {
    p.is_creative(host).unwrap_or(false)
}

fn one_of(s: &ItemStack) -> Option<ItemStack> {
    let mut c = s.clone();
    c.set_count(1).ok()?;
    Some(c)
}

fn with_count(s: &ItemStack, n: u32) -> Option<ItemStack> {
    if n == 0 {
        return None;
    }
    let mut c = s.clone();
    c.set_count(n).ok()?;
    Some(c)
}

/// Открыть меню фильтра в главной руке (`FilterItem.use` на сервере).
pub(crate) fn open(host: &mut dyn ServerHost, p: PlayerRef) {
    close(host, p, true);
    let Some(slot) = p.selected_slot(&*host) else { return };
    let Some(holder) = mod_api::LivingRef::new(p.entity()).hand_item(&*host, Hand::Main) else { return };
    let kind = match id_of(&*host, &holder).as_str() {
        FILTER => Kind::List,
        ATTRIBUTE_FILTER => Kind::Attr,
        PACKAGE_FILTER => Kind::Package,
        crate::controller::CONTROLLER => Kind::Controller,
        _ => return,
    };
    let list = match kind {
        Kind::List => list_data(&*host, &holder),
        Kind::Controller => {
            let mut l = list_data(&*host, &holder);
            l.items.truncate(12);
            l
        }
        _ => ListData::default(),
    };
    let attrs = attr_data(&holder);
    sessions(|s| s.insert(p.uuid(), Session { panel: None, kind, slot, requester: None, amounts: Vec::new(), address: crate::package::address(&holder), holder, list, reference: None, attrs, carried: None, sent: None }));
    sync(host, p);
}

pub(crate) fn open_requester(host: &mut dyn ServerHost, p: PlayerRef, dim:String, pos:IVec3, cfg:crate::requester::Config) {
    close(host,p,true);
    let Some(key) = mod_api::Identifier::parse(crate::requester::ID).ok().and_then(|k| host.item_key(&k)) else { return };
    let Some(holder)=ItemStack::new(key,1) else { return };
    let mut list=ListData { items:vec![None;9], blacklist:cfg.partial, respect:false };
    let mut amounts=vec![1;9];
    for (i,(s,n)) in cfg.stacks.into_iter().take(9).enumerate(){
        list.items[i]=one_of(&s);
        amounts[i]=n;
    }
    sessions(|m| m.insert(p.uuid(),Session {panel:None,kind:Kind::Requester,slot:36,holder,list,reference:None,attrs:AttrData::default(),
        requester:Some((dim,pos)),amounts,address:cfg.address,carried:None,sent:None}));
    sync(host,p);
}

/// `FactoryPanelBehaviour.onShortInteract` без фильтра: окно выбора предмета.
pub(crate) fn open_gauge_menu(host: &mut dyn ServerHost, p: PlayerRef, dim: String, at: crate::factory::PPos) {
    close(host, p, true);
    let Some(key) = mod_api::Identifier::parse(crate::factory::GAUGE).ok().and_then(|k| host.item_key(&k)) else { return };
    let Some(holder) = ItemStack::new(key, 1) else { return };
    let list = ListData { items: vec![None], blacklist: false, respect: false };
    sessions(|m| {
        m.insert(
            p.uuid(),
            Session { panel: Some((dim, at)), kind: Kind::Gauge, slot: 36, holder, list, reference: None, attrs: AttrData::default(), requester: None, amounts: Vec::new(), address: String::new(), carried: None, sent: None },
        )
    });
    sync(host, p);
}

pub(crate) fn open_typewriter(host: &mut dyn ServerHost, p: PlayerRef, dim: String, pos: IVec3) {
    close(host, p, true);
    let Some(key) = mod_api::Identifier::parse(crate::simulated::TYPEWRITER).ok().and_then(|k| host.item_key(&k)) else { return };
    let Some(holder) = ItemStack::new(key, 1) else { return };
    let list = ListData { items: vec![None; 2], blacklist: false, respect: false };
    let address = format!("{} {} {}", pos.x, pos.y, pos.z);
    sessions(|m| {
        m.insert(
            p.uuid(),
            Session { panel: None, kind: Kind::Typewriter, slot: 36, holder, list, reference: None, attrs: AttrData::default(), requester: Some((dim, pos)), amounts: Vec::new(), address, carried: None, sent: None },
        )
    });
    sync(host, p);
}

/// `BindFrequencyMenu` for the block at `pos`, with what it is bound to now.
pub(crate) fn open_frequencies(host: &mut dyn ServerHost, p: PlayerRef, dim: String, pos: IVec3, items: Vec<Option<ItemStack>>) {
    close(host, p, true);
    let Some(key) = mod_api::Identifier::parse("loconautics:transmission").ok().and_then(|k| host.item_key(&k)) else { return };
    let Some(holder) = ItemStack::new(key, 1) else { return };
    let list = ListData { items, blacklist: false, respect: false };
    sessions(|m| {
        m.insert(
            p.uuid(),
            Session { panel: None, kind: Kind::Frequencies, slot: 36, holder, list, reference: None, attrs: AttrData::default(), requester: Some((dim, pos)), amounts: Vec::new(), address: String::new(), carried: None, sent: None },
        )
    });
    sync(host, p);
}

fn state_of(host: &dyn ServerHost, p: PlayerRef, s: &Session) -> FilterSync {
    let inv = inventory(host, p);
    let ghosts: Vec<Vec<u8>> = match s.kind {
        Kind::List | Kind::Requester | Kind::Gauge | Kind::Controller | Kind::Typewriter | Kind::Frequencies => s.list.items.iter().map(|g| encode(host, g.as_ref())).collect(),
        Kind::Attr => vec![encode(host, s.reference.as_ref()), Vec::new()],
        Kind::Package => Vec::new(),
    };
    let level = p.level(host);
    let options = match (s.kind, &s.reference, level) {
        (Kind::Attr, Some(r), Some(level)) => all_attributes(host, level, r),
        _ => Vec::new(),
    };
    FilterSync {
        address: s.address.clone(),
        amounts: s.amounts.clone(),
        open: match s.kind {
            Kind::Requester => 4,
            Kind::Gauge => 5,
            Kind::Controller => 6,
            Kind::List => 1,
            Kind::Package => 3,
            Kind::Attr => 2,
            Kind::Typewriter => 7,
            Kind::Frequencies => 8,
        },
        selected_slot: s.slot as i32,
        holder: encode(host, Some(&s.holder)),
        inv: inv.iter().map(|g| encode(host, g.as_ref())).collect(),
        carried: encode(host, s.carried.as_ref()),
        ghosts,
        blacklist: s.list.blacklist,
        respect: s.list.respect,
        mode: s.attrs.mode,
        attrs: s.attrs.attrs.iter().map(|(a, _)| a.clone()).collect(),
        inverted: s.attrs.attrs.iter().map(|(_, i)| *i).collect(),
        options,
    }
}

/// Отправить состояние, если оно поменялось.
fn sync(host: &mut dyn ServerHost, p: PlayerRef) {
    let Some(state) = sessions(|m| m.get(&p.uuid()).map(|s| state_of(&*host, p, s))) else { return };
    let changed = sessions(|m| {
        let Some(s) = m.get_mut(&p.uuid()) else { return false };
        if s.sent.as_ref() == Some(&state) {
            return false;
        }
        s.sent = Some(state.clone());
        true
    });
    if changed && let Some(tok) = TO_CLIENT.get() {
        let _ = tok.send(host, p, &state);
    }
}

fn closed_msg() -> FilterSync {
    FilterSync {
        open: 0,
        address: String::new(),
        amounts: Vec::new(),
        selected_slot: 0,
        holder: Vec::new(),
        inv: Vec::new(),
        carried: Vec::new(),
        ghosts: Vec::new(),
        blacklist: false,
        respect: false,
        mode: 0,
        attrs: Vec::new(),
        inverted: Vec::new(),
        options: Vec::new(),
    }
}

/// Закрыть меню (`AbstractContainerMenu.removed` + `MenuBase.removed`): предмет с курсора —
/// назад в инвентарь, данные — в фильтр, если он всё ещё в руке.
fn close(host: &mut dyn ServerHost, p: PlayerRef, tell_client: bool) {
    let Some(s) = sessions(|m| m.remove(&p.uuid())) else { return };
    if let Some(c) = s.carried.clone() {
        let alive = mod_api::LivingRef::new(p.entity()).health(&*host).is_some_and(|h| h > 0.0);
        if !alive || p.give_stack(host, c.clone()).is_err() {
            let _ = mod_api::LivingRef::new(p.entity()).drop(host, c, false, false);
        }
    }
    if let Some((dim, at)) = &s.panel {
        // `FactoryPanelSetItemMenu.saveData`.
        if let Some(level) = crate::factory::menu_level(host, p, dim, *at) {
            let item = s.list.items.first().cloned().flatten();
            if item.as_ref().is_some_and(|i| is_filter_item(&*host, i)) {
                let _ = p.action_bar(host, mod_api::Text::translate("create.logistics.filter.invalid_item", Vec::new()));
                if let Some(at) = p.entity().position(&*host) {
                    crate::sounds::play(host, level, "create:deny", at, mod_api::SoundSource::Blocks, 1.0, 1.0);
                }
            } else {
                crate::factory::set_filter(host, level, *at, item);
                let c = (at.pos.as_dvec3() + 0.5).to_array();
                let _ = level.play_sound(host, "minecraft:entity.item_frame.add_item", c, mod_api::SoundSource::Blocks, 0.25, 0.1);
            }
        }
    } else if let Some((dim, pos)) = s.requester.as_ref().filter(|_| s.kind == Kind::Typewriter) {
        crate::simulated::typewriter::closed(host, p, dim, *pos);
    } else if let Some((dim, pos)) = s.requester.as_ref().filter(|_| s.kind == Kind::Frequencies) {
        crate::addons::loconautics::transmission::save(host, p, dim, *pos, &s.list.items);
    } else if let Some((dim,pos)) = &s.requester {
        if let Some(level)=crate::requester::allowed(host,p,dim,*pos) {
            let stacks=s.list.items.iter().enumerate().filter_map(|(i,it)|Some((one_of(it.as_ref()?)?,s.amounts[i]))).collect();
            crate::requester::Config { stacks, address:s.address, partial:s.list.blacklist }.save(host,level,*pos);
        }
    } else if let Some(mut cur) = inv_slot(&*host, p, s.slot as u32)
        && stack_matches(&cur, &s.holder)
    {
        match s.kind {
            Kind::List => save_list(&*host, &mut cur, &s.list),
            // `LinkedControllerMenu.saveData`: только предметы.
            Kind::Controller => {
                let mut l = s.list.clone();
                l.items.resize(18, None);
                save_list(&*host, &mut cur, &l)
            }
            Kind::Requester | Kind::Gauge | Kind::Typewriter | Kind::Frequencies => return,
            Kind::Attr => save_attrs(&mut cur, &s.attrs),
            Kind::Package if s.address.trim().is_empty() => crate::package::clear_address(&mut cur),
            Kind::Package => crate::package::set_address(&mut cur, &s.address),
        }
        set_slot(host, p, s.slot as u32, Some(cur));
    }
    if tell_client && let Some(tok) = TO_CLIENT.get() {
        let _ = tok.send(host, p, &closed_msg());
    }
}

pub(crate) fn player_logged_out(host: &mut dyn ServerHost, uuid: u128) {
    if let Some(p) = host.player(uuid) {
        close(host, p, false);
    } else {
        sessions(|m| m.remove(&uuid));
    }
}

/// Тик игрока: проверка меню (`HeldItemGhostItemMenu.stillValid`) и рассылка перемен.
pub(crate) fn player_tick(host: &mut dyn ServerHost, p: PlayerRef) {
    let Some((slot, holder, requester, panel, kind)) = sessions(|m| m.get(&p.uuid()).map(|s| (s.slot, s.holder.clone(), s.requester.clone(), s.panel.clone(), s.kind))) else { return };
    let alive = mod_api::LivingRef::new(p.entity()).health(&*host).is_some_and(|h| h > 0.0);
    let still = alive && if let Some((dim, at)) = panel { crate::factory::menu_level(host, p, &dim, at).is_some() } else { match requester {
        Some((dim, pos)) if kind == Kind::Typewriter => crate::simulated::typewriter::allowed(&*host, p, &dim, pos).is_some(),
        Some((dim, pos)) if kind == Kind::Frequencies => crate::addons::loconautics::transmission::allowed(&*host, p, &dim, pos).is_some(),
        Some((dim,pos)) => crate::requester::allowed(host,p,&dim,pos).is_some(),
        None => p.selected_slot(&*host) == Some(slot) && inv_slot(&*host, p, slot as u32).is_some_and(|c| stack_matches(&c, &holder)),
    } };
    if !still {
        close(host, p, true);
        return;
    }
    run_acts(host, p);
    sync(host, p);
}

fn run_acts(host: &mut dyn ServerHost, p: PlayerRef) {
    let mine: Vec<FilterAct> = {
        let mut q = ACTS.lock().unwrap_or_else(|e| e.into_inner());
        let (mine, rest): (Vec<_>, Vec<_>) = q.drain(..).partition(|(pl, _)| *pl == p);
        *q = rest;
        mine.into_iter().map(|(_, a)| a).collect()
    };
    for a in mine {
        if !sessions(|m| m.contains_key(&p.uuid())) {
            return;
        }
        match a.kind {
            ACT_CLOSE => {
                close(host, p, true);
                return;
            }
            ACT_CLICK => click(host, p, a.slot, a.button, a.value),
            ACT_DRAG => drag(host, p, a.button, &a.slots),
            ACT_OPTION => sessions(|m| {
                let Some(s) = m.get_mut(&p.uuid()) else { return };
                match (s.kind, a.value) {
                    (Kind::List, OPT_WHITELIST) => s.list.blacklist = false,
                    (Kind::List, OPT_BLACKLIST) => s.list.blacklist = true,
                    (Kind::List, OPT_RESPECT_DATA) => s.list.respect = true,
                    (Kind::List, OPT_IGNORE_DATA) => s.list.respect = false,
                    (Kind::Attr, OPT_WHITELIST) => s.attrs.mode = WHITELIST_DISJ,
                    (Kind::Attr, OPT_WHITELIST2) => s.attrs.mode = WHITELIST_CONJ,
                    (Kind::Attr, OPT_BLACKLIST) => s.attrs.mode = BLACKLIST,
                    _ => {}
                }
            }),
            ACT_ADD => {
                let Some(level) = p.level(&*host) else { continue };
                let Some(reference) = sessions(|m| m.get(&p.uuid()).and_then(|s| (s.kind == Kind::Attr).then(|| s.reference.clone()).flatten())) else { continue };
                let options = all_attributes(&*host, level, &reference);
                if let Some(at) = options.get(a.slot.max(0) as usize).cloned() {
                    sessions(|m| {
                        if let Some(s) = m.get_mut(&p.uuid()) {
                            s.attrs.attrs.push((at, a.button != 0));
                        }
                    });
                }
            }
            ACT_REQUESTER => sessions(|m| {
                if let Some(s)=m.get_mut(&p.uuid()).filter(|s|s.kind==Kind::Requester) {
                    s.list.blacklist = a.value!=0;
                    if let Some(n) = s.amounts.get_mut(a.slot as usize) { *n = a.button.clamp(1,256); }
                }
            }),
            ACT_ADDRESS => sessions(|m| {
                if let Some(s) = m.get_mut(&p.uuid()).filter(|s| matches!(s.kind, Kind::Package | Kind::Requester)) {
                    s.address = crate::address::sanitize(&a.address);
                }
            }),
            ACT_GHOST => {
                let item = decode(&*host, &a.item).and_then(|mut s| s.set_count(1).ok().map(|_| s));
                sessions(|m| {
                    if let Some(s) = m.get_mut(&p.uuid())
                        && (0..18).contains(&a.slot)
                    {
                        ghost_set(s, a.slot as usize, item);
                    }
                });
            }
            ACT_KEYS => {
                let at = sessions(|m| m.get(&p.uuid()).filter(|s| s.kind == Kind::Typewriter).and_then(|s| s.requester.clone()));
                if let Some((dim, pos)) = at {
                    crate::simulated::typewriter::save(host, p, &dim, pos, &a.item);
                }
            }
            ACT_CLEAR => sessions(|m| {
                let Some(s) = m.get_mut(&p.uuid()) else { return };
                match s.kind {
                    Kind::List => s.list.items = vec![None; 18],
                    Kind::Controller => s.list.items = vec![None; 12],
                    Kind::Frequencies => s.list.items = vec![None; 4],
                    Kind::Attr => s.attrs.attrs.clear(),
                    Kind::Package => s.address.clear(),
                    Kind::Requester | Kind::Gauge | Kind::Typewriter => {},
                }
            }),
            _ => {}
        }
    }
}

fn ghost_get(s: &Session, i: usize) -> Option<ItemStack> {
    match s.kind {
        Kind::List | Kind::Requester | Kind::Gauge | Kind::Controller | Kind::Typewriter | Kind::Frequencies => s.list.items.get(i).cloned().flatten(),
        Kind::Attr if i == 0 => s.reference.clone(),
        Kind::Attr | Kind::Package => None,
    }
}

fn ghost_set(s: &mut Session, i: usize, v: Option<ItemStack>) {
    match s.kind {
        Kind::List | Kind::Requester | Kind::Gauge | Kind::Controller | Kind::Typewriter | Kind::Frequencies => {
            if s.kind==Kind::Requester && v.is_none() && i<9 { s.amounts[i]=1; }
            if let Some(slot) = s.list.items.get_mut(i) {
                *slot = v;
            }
        }
        Kind::Attr if i == 0 => s.reference = v,
        Kind::Attr | Kind::Package => {}
    }
}

/// `AbstractContainerMenu.clicked` с поправками `GhostItemMenu`, `HeldItemGhostItemMenu` и
/// `AttributeFilterMenu`.
fn click(host: &mut dyn ServerHost, p: PlayerRef, slot: i32, button: i32, ty: i32) {
    let Some((kind, held, mut carried)) = sessions(|m| m.get(&p.uuid()).map(|s| (s.kind, s.slot, s.carried.clone()))) else { return };
    let set_carried = |c: Option<ItemStack>| sessions(|m| {
        if let Some(s) = m.get_mut(&p.uuid()) {
            s.carried = c.filter(|c| c.count() > 0);
        }
    });
    // Слот фильтра в руке заперт.
    if slot >= 27 && slot < 36 && (slot - 27) as usize == held && ty != CLICK_THROW && ty != CLICK_CLONE {
        return;
    }
    // Призрачные слоты.
    if slot >= 36 {
        let g = (slot - 36) as usize;
        if g >= ghost_count(kind) {
            return;
        }
        if kind == Kind::Attr && g == 1 {
            return;
        }
        match ty {
            CLICK_THROW => {}
            CLICK_CLONE => {
                if creative(&*host, p) && carried.is_none() {
                    let c = sessions(|m| m.get(&p.uuid()).and_then(|s| ghost_get(s, g)));
                    if let Some(c) = c {
                        let max = max_stack(&*host, &c);
                        set_carried(with_count(&c, max));
                    }
                }
            }
            CLICK_QUICK_MOVE => {
                // `quickMoveStack` для призрачного слота: убрать.
                if kind == Kind::Attr && g == 0 {
                    return;
                }
                sessions(|m| {
                    if let Some(s) = m.get_mut(&p.uuid()) {
                        ghost_set(s, g, None);
                    }
                });
            }
            CLICK_SWAP => {
                // `GhostItemMenu.clicked`: копия того, что на курсоре.
                let insert = carried.as_ref().and_then(one_of);
                sessions(|m| {
                    if let Some(s) = m.get_mut(&p.uuid()) {
                        ghost_set(s, g, insert);
                    }
                });
            }
            _ => {
                let insert = carried.as_ref().and_then(one_of);
                sessions(|m| {
                    if let Some(s) = m.get_mut(&p.uuid()) {
                        ghost_set(s, g, insert);
                    }
                });
            }
        }
        return;
    }
    // За окном: выбросить с курсора (кнопка 0 — всё, 1 — один).
    if slot == SLOT_OUTSIDE {
        if ty == CLICK_PICKUP && let Some(c) = carried.take() {
            let (drop, keep) = if button == 0 {
                (Some(c), None)
            } else {
                let n = c.count();
                (with_count(&c, 1), with_count(&c, n - 1))
            };
            set_carried(keep);
            if let Some(d) = drop {
                let _ = mod_api::LivingRef::new(p.entity()).drop(host, d, false, true);
            }
        }
        return;
    }
    let Some(inv) = menu_to_inv(slot) else { return };
    let item = inv_slot(&*host, p, inv);
    match ty {
        CLICK_PICKUP => {
            if button != 0 && button != 1 {
                return;
            }
            match (item, carried) {
                (None, None) => {}
                (None, Some(c)) => {
                    let n = if button == 0 { c.count() } else { 1 };
                    let max = max_stack(&*host, &c).min(99);
                    let put = n.min(max);
                    set_slot(host, p, inv, with_count(&c, put));
                    set_carried(with_count(&c, c.count() - put));
                }
                (Some(it), None) => {
                    let n = if button == 0 { it.count() } else { it.count().div_ceil(2) };
                    set_carried(with_count(&it, n));
                    set_slot(host, p, inv, with_count(&it, it.count() - n));
                }
                (Some(it), Some(c)) => {
                    if same_components(&it, &c) {
                        let n = if button == 0 { c.count() } else { 1 };
                        let max = max_stack(&*host, &c).min(99);
                        let put = n.min(max.saturating_sub(it.count()));
                        if put > 0 {
                            set_slot(host, p, inv, with_count(&it, it.count() + put));
                            set_carried(with_count(&c, c.count() - put));
                        }
                    } else if c.count() <= max_stack(&*host, &c).min(99) {
                        set_slot(host, p, inv, Some(c));
                        set_carried(Some(it));
                    }
                }
            }
        }
        CLICK_QUICK_MOVE => {
            // `GhostItemMenu.quickMoveStack` (и `AttributeFilterMenu`): копия в призрачный слот.
            let Some(it) = item else { return };
            let Some(copy) = one_of(&it) else { return };
            sessions(|m| {
                let Some(s) = m.get_mut(&p.uuid()) else { return };
                match s.kind {
                    Kind::Attr => s.reference = Some(copy),
                    Kind::Package => {},
                    Kind::Requester | Kind::Gauge | Kind::Controller | Kind::Typewriter | Kind::Frequencies => { if let Some(slot)=s.list.items.iter_mut().find(|it|it.is_none()){ *slot=Some(copy); } },
                    Kind::List => {
                        for i in 0..18 {
                            let g = &s.list.items[i];
                            if g.as_ref().is_some_and(|g| same_components(g, &it)) {
                                break;
                            }
                            if g.is_none() {
                                s.list.items[i] = Some(copy);
                                break;
                            }
                        }
                    }
                }
            });
        }
        CLICK_SWAP => {
            let hot = button as u32;
            if !(hot < 9 || hot == 40) {
                return;
            }
            let source = inv_slot(&*host, p, hot);
            match (source, item) {
                (None, None) => {}
                (None, Some(t)) => {
                    set_slot(host, p, hot, Some(t));
                    set_slot(host, p, inv, None);
                }
                (Some(src), None) => {
                    let max = max_stack(&*host, &src).min(99);
                    if src.count() > max {
                        set_slot(host, p, inv, with_count(&src, max));
                        set_slot(host, p, hot, with_count(&src, src.count() - max));
                    } else {
                        set_slot(host, p, hot, None);
                        set_slot(host, p, inv, Some(src));
                    }
                }
                (Some(src), Some(t)) => {
                    let max = max_stack(&*host, &src).min(99);
                    if src.count() > max {
                        set_slot(host, p, inv, with_count(&src, max));
                        set_slot(host, p, hot, with_count(&src, src.count() - max));
                        if p.give_stack(host, t.clone()).is_err() {
                            let _ = mod_api::LivingRef::new(p.entity()).drop(host, t, false, true);
                        }
                    } else {
                        set_slot(host, p, hot, Some(t));
                        set_slot(host, p, inv, Some(src));
                    }
                }
            }
        }
        CLICK_CLONE => {
            if creative(&*host, p) && carried.is_none() && let Some(it) = item {
                let max = max_stack(&*host, &it);
                set_carried(with_count(&it, max));
            }
        }
        CLICK_THROW => {
            if carried.is_some() {
                return;
            }
            let Some(it) = item else { return };
            let n = if button == 0 { 1 } else { it.count() };
            set_slot(host, p, inv, with_count(&it, it.count() - n));
            if let Some(d) = with_count(&it, n) {
                let _ = mod_api::LivingRef::new(p.entity()).drop(host, d, false, true);
            }
        }
        CLICK_PICKUP_ALL => {
            let Some(mut c) = carried else { return };
            if item.is_some() {
                return;
            }
            let max = max_stack(&*host, &c);
            let order: Vec<i32> = if button == 0 { (0..36).collect() } else { (0..36).rev().collect() };
            for pass in 0..2 {
                for &m in &order {
                    if c.count() >= max {
                        break;
                    }
                    if m >= 27 && (m - 27) as usize == held {
                        continue;
                    }
                    let Some(i) = menu_to_inv(m) else { continue };
                    let Some(t) = inv_slot(&*host, p, i) else { continue };
                    if !same_components(&t, &c) || (pass == 0 && t.count() == max_stack(&*host, &t)) {
                        continue;
                    }
                    let take = t.count().min(max - c.count());
                    set_slot(host, p, i, with_count(&t, t.count() - take));
                    c = with_count(&c, c.count() + take).unwrap_or(c);
                }
            }
            set_carried(Some(c));
        }
        _ => {}
    }
}

/// `QUICK_CRAFT`: раскладка предмета с курсора по слотам инвентаря.
fn drag(host: &mut dyn ServerHost, p: PlayerRef, ty: i32, slots: &[i32]) {
    let Some((held, carried)) = sessions(|m| m.get(&p.uuid()).map(|s| (s.slot, s.carried.clone()))) else { return };
    let Some(c) = carried else { return };
    if ty == 2 && !creative(&*host, p) {
        return;
    }
    // `canDragTo`: только слоты инвентаря; `canItemQuickReplace`: пустой или такой же.
    let mut targets: Vec<u32> = Vec::new();
    for &m in slots {
        if m >= 27 && m < 36 && (m - 27) as usize == held {
            continue;
        }
        let Some(i) = menu_to_inv(m) else { continue };
        if targets.contains(&i) {
            continue;
        }
        let t = inv_slot(&*host, p, i);
        if t.as_ref().is_none_or(|t| same_components(t, &c)) {
            targets.push(i);
        }
    }
    if targets.is_empty() || (ty != 2 && targets.len() as u32 > c.count()) {
        return;
    }
    let max = max_stack(&*host, &c).min(99);
    let mut left = c.count();
    let n = targets.len() as u32;
    for i in targets {
        let t = inv_slot(&*host, p, i);
        let have = t.as_ref().map_or(0, |t| t.count());
        // `getQuickCraftPlaceCount`: 0 — поровну, 1 — по одному, 2 — полная стопка.
        let place = match ty {
            0 => c.count() / n,
            1 => 1,
            _ => max_stack(&*host, &c),
        };
        let want = (have + place).min(max);
        let add = want.saturating_sub(have);
        let add = if ty == 2 { add } else { add.min(left) };
        if add == 0 {
            continue;
        }
        set_slot(host, p, i, with_count(&c, have + add));
        if ty != 2 {
            left -= add;
        }
    }
    sessions(|m| {
        if let Some(s) = m.get_mut(&p.uuid()) {
            s.carried = with_count(&c, left);
        }
    });
}

// ───────────────────────── предметы ─────────────────────────

/// `FilterItem.use`/`useOn`: главная рука без Shift — открыть меню.
struct FilterItemPart;

#[mod_api::horizon_part]
impl mod_api::ItemPart for FilterItemPart {
    fn use_item(&self, host: HostSide, e: &mut mod_api::UseItemEvent<'_>) -> Option<mod_api::InteractionResult> {
        use_filter(host, e.hand, e.player, e.player_entity_id)
    }

    fn use_on(&self, host: HostSide, e: &mut mod_api::UseOnEvent<'_>) -> Option<mod_api::InteractionResult> {
        use_filter(host, e.hand, e.player, e.player_entity_id)
    }

    fn tooltip(&self, host: &dyn ClientHost, e: &mut mod_api::TooltipEvent<'_>) {
        crate::filterui::tooltip(host, e.stack, e.lines);
    }
}

fn use_filter(host: HostSide, hand: Hand, player: u128, entity: i32) -> Option<mod_api::InteractionResult> {
    let sneaking = match &host {
        HostSide::Server(h) => crate::create::sneaking(&**h, entity),
        HostSide::Client(h) => h.local_player().and_then(|p| p.entity().is_shift_key_down(&**h)).unwrap_or(false),
    };
    if sneaking || hand != Hand::Main {
        return Some(mod_api::InteractionResult::Pass);
    }
    match host {
        HostSide::Server(h) => {
            if let Some(p) = h.player(player) {
                open(h, p);
            }
            Some(mod_api::InteractionResult::SuccessServer)
        }
        HostSide::Client(_) => Some(mod_api::InteractionResult::Success),
    }
}

pub(crate) fn register(r: &mut dyn Registrar) {
    for id in [FILTER, ATTRIBUTE_FILTER, PACKAGE_FILTER] {
        let k = r.item_key(id);
        r.item_part(k, FilterItemPart);
    }
}
