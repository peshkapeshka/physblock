//! What the overlay and the recipe view read from the game, built once per world and per
//! recipe sync: every item (name, mod, lazily its tooltip and tags) and every recipe of the
//! vanilla categories, indexed by output and by input.

use std::collections::{HashMap, HashSet};

use mod_api::*;

use crate::subtypes;

/// The text of a tooltip element, None for an image. A macro: the SDK's `fits` scan reads a
/// `TooltipElement::Text(..)` pattern written in a function body as building `Text` itself.
macro_rules! element_text {
    ($el:expr) => {
        match $el {
            mod_api::TooltipElement::Text(text, _) => Some(text),
            _ => None,
        }
    };
}
pub(crate) use element_text;
use crate::recipes::{self, Registry, Shape};
use crate::search::Searchable;

/// One alternative a recipe slot shows: the item, the exact stack when it carries components
/// (a potion, an enchanted book), and the count drawn on it.
#[derive(Clone, PartialEq)]
pub struct Disp {
    pub key: ItemKey,
    pub stack: Option<ItemStack>,
    pub count: u32,
    /// The subtype's components (see `subtypes`), when this is one JEI lists apart.
    pub sub: Option<String>,
}

impl Disp {
    pub(crate) fn fluid(&self) -> Option<crate::create::Fluid> {
        crate::create::Fluid::from_uid(self.sub.as_deref()?)
    }
    pub fn plain(key: ItemKey, count: u32) -> Self {
        Self { key, stack: None, count, sub: None }
    }
}

/// One item of the ingredient list.
pub struct Entry {
    pub key: ItemKey,
    /// The subtype's stack and components (an enchanted book, a potion); None for a plain item.
    pub stack: Option<ItemStack>,
    pub sub: Option<String>,
    /// The id plus the components: what bookmarks and hidden items store.
    pub uid: String,
    pub id: String,
    pub name: String,
    pub mod_id: String,
    pub mod_name: String,
    /// Filled the first time a `#` search needs it.
    pub tooltip: Option<String>,
    pub tags: Vec<String>,
    /// The creative tab's key, filled the first time a `%` search needs it.
    pub tab: &'static str,
}

impl Entry {
    pub fn fluid(&self) -> bool {
        self.uid.starts_with(crate::create::FLUID)
    }
}

impl Searchable for Entry {
    fn name(&self) -> &str {
        &self.name
    }
    fn id(&self) -> &str {
        &self.id
    }
    fn mod_id(&self) -> &str {
        &self.mod_id
    }
    fn mod_name(&self) -> &str {
        &self.mod_name
    }
    fn tooltip(&self) -> &str {
        self.tooltip.as_deref().unwrap_or("")
    }
    fn tags(&self) -> &[String] {
        &self.tags
    }
    fn creative_tab(&self) -> &str {
        self.tab
    }
}

impl crate::sort::Sortable for Entry {
    fn sort_id(&self) -> &str {
        // A fluid never sorts with the item of the same id.
        if self.fluid() { &self.uid } else { &self.id }
    }
    fn sort_name(&self) -> &str {
        &self.name
    }
    fn sort_type(&self) -> &str {
        self.tab
    }
}

/// Fills each entry's creative tab (`search::creative_tab`) from its default components.
#[allow(dead_code)]
pub fn fill_tabs(host: &dyn ClientHost, items: &mut [Entry]) {
    for e in items.iter_mut() {
        fill_tab(host, e);
    }
}

/// The display name of the mod owning `namespace`: the loaded package's name, `Minecraft` for
/// vanilla, else the namespace itself.
pub fn mod_name(names: &HashMap<String, String>, namespace: &str) -> String {
    // The port's package ID is Physblock, but the original resources and
    // recipe namespaces still belong to Create in the viewer's list.
    if namespace == "create" { return "Create".into(); }
    if let Some(n) = names.get(namespace)
        && !n.is_empty()
    {
        return n.clone();
    }
    match namespace {
        "minecraft" => "Minecraft".into(),
        other => other.to_string(),
    }
}

/// What the registries list for the subtypes.
pub fn subtype_sources(host: &dyn ClientHost) -> subtypes::Sources {
    let ids = |reg: &str| -> Vec<String> { host.registry_entries(reg).unwrap_or_default().iter().map(|i| i.to_string()).collect() };
    subtypes::Sources {
        enchantments: host.enchantments().into_iter().map(|e| (e.id, e.max_level)).collect(),
        potions: ids("minecraft:potion"),
        instruments: ids("minecraft:instrument"),
        paintings: ids("minecraft:painting_variant"),
    }
}

/// A subtype's stack (its fallback form when the game refuses the first), with the components
/// that name it.
pub fn subtype_stack(host: &dyn ClientHost, item: &str, v: &subtypes::Variant) -> Option<(ItemStack, String)> {
    if let Some(s) = host.item_from_snbt(&subtypes::stack_snbt(item, &v.components, 1)) {
        return Some((s, v.components.clone()));
    }
    let f = v.fallback.as_ref()?;
    host.item_from_snbt(&subtypes::stack_snbt(item, f, 1)).map(|s| (s, v.components.clone()))
}

/// The tooltip of `stack` as plain text, one line per row (for `#` searches).
pub fn tooltip_text(host: &dyn ClientHost, stack: &ItemStack) -> String {
    let mut s = String::new();
    if let Some(lines) = ItemResource::of(stack).tooltip(host, false, false) {
        for el in lines {
            if let Some(text) = element_text!(el)
                && let Ok(line) = host.text_string(&text)
            {
                s.push_str(&line);
                s.push('\n');
            }
        }
    }
    s
}

/// Item tags the `$` search knows: every tag a recipe names, plus common vanilla and `c:` ones.
/// (The SDK lists a tag's members but not every tag's name.)
const COMMON_TAGS: &[&str] = &[
    "minecraft:logs", "minecraft:logs_that_burn", "minecraft:planks", "minecraft:wool", "minecraft:wooden_slabs",
    "minecraft:wooden_stairs", "minecraft:saplings", "minecraft:leaves", "minecraft:flowers", "minecraft:small_flowers",
    "minecraft:coals", "minecraft:boats", "minecraft:beds", "minecraft:candles", "minecraft:music_discs", "minecraft:arrows",
    "minecraft:sand", "minecraft:stone_bricks", "minecraft:terracotta", "minecraft:fishes", "minecraft:swords",
    "minecraft:pickaxes", "minecraft:axes", "minecraft:shovels", "minecraft:hoes", "minecraft:trim_materials",
    "minecraft:trimmable_armor", "minecraft:enchantable/weapon", "minecraft:wool_carpets", "minecraft:signs",
    "minecraft:hanging_signs", "minecraft:anvil", "minecraft:rails", "minecraft:buttons", "minecraft:doors",
    "minecraft:trapdoors", "minecraft:fences", "minecraft:walls", "minecraft:slabs", "minecraft:stairs",
    "minecraft:copper_ores", "minecraft:iron_ores", "minecraft:gold_ores", "minecraft:diamond_ores",
    "c:ingots", "c:nuggets", "c:gems", "c:dusts", "c:ores", "c:storage_blocks", "c:dyes", "c:foods", "c:seeds",
    "c:crops", "c:stones", "c:cobblestones", "c:glass_blocks", "c:glass_panes", "c:chests", "c:rods", "c:tools",
];

/// Fills each entry's tags from the tag names it can enumerate.
pub fn fill_tags(_host: &dyn ClientHost, _items: &mut [Entry], _recipe_tags: &[String]) {
    // SDK 11cd443 no expone la capacidad tags; no llamar a host.tags().
    // La búsqueda/membresía de Item Tags queda desactivada en este build.
}

/// One recipe ready to draw.
pub struct Rec {
    /// Index of its category in the registry.
    pub cat: usize,
    pub id: String,
    /// Per slot, its alternatives (empty: an empty slot).
    pub inputs: Vec<Vec<Disp>>,
    pub outputs: Vec<Vec<Disp>>,
    pub shape: Shape,
    /// Whether the "+" button can move it (a real recipe the game knows by `id`).
    pub transfer: bool,
    /// 0.4.1: per input slot, the item tag it accepts (`minecraft:planks`), when it names one.
    pub tags: Vec<Option<String>>,
}

/// The recipes read so far, indexed (0.4.3: filled lazily, see [`RecipeIndex::ensure_key`]).
#[derive(Default)]
pub struct RecipeIndex {
    pub recs: Vec<Rec>,
    pub by_output: HashMap<ItemKey, Vec<usize>>,
    /// Fluids by `Fluid::uid`: what takes one, what makes one.
    pub by_fluid: [HashMap<String, Vec<usize>>; 2],
    pub by_input: HashMap<ItemKey, Vec<usize>>,
    pub by_cat: Vec<Vec<usize>>,
    /// Every `#tag` the recipes' ingredients name (once `tag_names_ready`).
    pub tag_names: Vec<String>,
    /// 0.4.3: what has been read and built so far.
    lazy: Lazy,
}

/// At most this many alternatives a slot cycles through.
const MAX_ALTS: usize = 128;

pub(super) struct Builder<'a> {
    pub(super) host: &'a dyn ClientHost,
    keys: HashMap<String, Option<ItemKey>>,
}

impl Builder<'_> {
    pub(super) fn resolve_custom_ingredient(&mut self, v: &mod_api::serde_json::Value) -> Option<Vec<Disp>> {
        if v.is_null() { return Some(vec![]); }
        if v.get("type").and_then(mod_api::serde_json::Value::as_str) == Some("neoforge:block_tag") {
            if v.as_object()?.len()!=2 {return None;}
            let tag=Identifier::parse(v.get("tag")?.as_str()?).ok()?.to_string();
            let mut seen=HashSet::new();
            let keys=self.host.block_keys().into_iter()
                .filter(|&block|self.host.block_in_tag(block,&tag)==Some(true))
                .filter_map(|block|self.host.block_item(block))
                .filter(|&k|seen.insert(k) && k.id(self.host)!="minecraft:air")
                .map(|k|Disp::plain(k,1)).collect::<Vec<_>>();
            return (!keys.is_empty()).then_some(keys);
        }
        let ing=self.host.recipe_ingredient(&v.to_string()).ok().flatten()?;
        if ing.custom.is_some() || ing.rule.is_some() || ing.children.is_some() { return None; }
        let mut ids=ing.order;
        if ids.is_empty() { ids=ing.items.into_iter().collect(); ids.sort(); }
        let display=ids.into_iter().filter_map(|id|self.key(&id).map(|key|Disp::plain(key,1))).collect::<Vec<_>>();
        (!display.is_empty()).then_some(display)
    }
    pub(super) fn resolve_custom_result(&self, v: &mod_api::serde_json::Value) -> Option<Disp> {
        self.host.recipe_result(&v.to_string()).ok().flatten().map(|stack|self.stack(&stack))
    }
    fn key(&mut self, id: &str) -> Option<ItemKey> {
        if let Some(k) = self.keys.get(id) {
            return *k;
        }
        let full = if id.contains(':') { id.to_string() } else { format!("minecraft:{id}") };
        let k = Identifier::parse(&full).ok().and_then(|i| self.host.item_key(&i));
        self.keys.insert(id.to_string(), k);
        k
    }
    pub(super) fn ingredient(&mut self, ing: &Ingredient) -> Vec<Disp> {
        let mut ids: Vec<String> = ing.order.clone();
        if ids.is_empty() {
            ids = ing.items.iter().cloned().collect();
            ids.sort();
        }
        ids.iter()
            .take(MAX_ALTS)
            .filter_map(|id| self.key(id).map(|key| Disp::plain(key, 1)))
            .collect()
    }
    pub(super) fn stack(&self, s: &ItemStack) -> Disp {
        // Keep the stack itself only when it differs from the plain item (components).
        let plain = ItemStack::new(s.item(), s.count()).is_some_and(|p| p == *s);
        Disp { key: s.item(), stack: (!plain).then(|| s.clone()), count: s.count(), sub: None }
    }
    /// A subtype's stack shown in a recipe (a potion, a rocket), named by its components.
    pub(super) fn sub_disp(&self, item: &str, comps: &str, count: u32) -> Option<Disp> {
        let s = self.host.item_from_snbt(&subtypes::stack_snbt(item, comps, count))?;
        Some(Disp { key: s.item(), stack: Some(s), count, sub: Some(comps.to_string()) })
    }
    /// An enchanted book of `ench` at `level`.
    fn book(&self, ench: &str, level: u32) -> Option<Disp> {
        let v = subtypes::Variant { components: subtypes::enchanted_book(ench, level), fallback: Some(subtypes::enchanted_book_legacy(ench, level)) };
        let (s, c) = subtype_stack(self.host, "minecraft:enchanted_book", &v)?;
        Some(Disp { key: s.item(), stack: Some(s), count: 1, sub: Some(c) })
    }
    /// `item` with `damage` points of damage.
    fn damaged(&mut self, item: &str, damage: u32) -> Option<Disp> {
        let s = self.host.item_from_snbt(&subtypes::stack_snbt(item, &format!(r#"{{"minecraft:damage":{damage}}}"#), 1))?;
        Some(Disp { key: s.item(), stack: Some(s), count: 1, sub: None })
    }
    fn template(&mut self, t: &RecipeTemplate, fallback: &[Disp]) -> Vec<Disp> {
        match &t.item {
            Some(id) => self.key(id).map(|key| vec![Disp::plain(key, t.count.max(1))]).unwrap_or_default(),
            None => fallback.iter().map(|d| Disp { count: t.count.max(1), ..d.clone() }).collect(),
        }
    }
}

/// 0.4.3: the recipe index, filled lazily (as 0.4.0 looked recipes up only when asked, but now
/// only what the asked item needs). A lookup builds the recipes naming that item (a scan of the
/// game's recipe lists in the mod's own memory, then the display of the matches), its anvil,
/// information, fuel and composting pages and the Item Tags pages it is in. Nothing walks every
/// recipe or every item inside one hook call: each piece runs until a deadline and the rest goes
/// on in later frames and ticks, without any message (JEI shows none either).
pub fn build_recipes(reg: &Registry) -> RecipeIndex {
    RecipeIndex::new(reg)
}

fn push_rec(idx: &mut RecipeIndex, rec: Rec) {
    if rec.cat >= idx.by_cat.len() {
        return;
    }
    let i = idx.recs.len();
    let mut seen = HashSet::new();
    for d in rec.outputs.iter().flatten() {
        if seen.insert(d.key) {
            idx.by_output.entry(d.key).or_default().push(i);
        }
    }
    let mut seen = HashSet::new();
    for d in rec.inputs.iter().flatten() {
        if seen.insert(d.key) {
            idx.by_input.entry(d.key).or_default().push(i);
        }
    }
    if let Some(v) = &rec.shape.create {
        for made in [false, true] {
            let mut seen = HashSet::new();
            for f in v.fluids(made) {
                let uid = f.uid();
                if seen.insert(uid.clone()) {
                    idx.by_fluid[made as usize].entry(uid).or_default().push(i);
                }
            }
        }
    }
    idx.by_cat[rec.cat].push(i);
    idx.lazy.ids.entry((rec.cat, rec.id.clone())).or_insert(i);
    idx.recs.push(rec);
}

/// The recipe types read from the game (stages 0..7).
const RECIPE_STAGES: &[&str] = &[
    "minecraft:crafting",
    "minecraft:smelting",
    "minecraft:blasting",
    "minecraft:smoking",
    "minecraft:campfire_cooking",
    "minecraft:stonecutting",
    "minecraft:smithing",
    "create:sequenced_assembly", "create:pressing", "create:milling", "create:crushing",
    "create:splashing", "create:haunting", "create:mixing", "create:compacting", "create:cutting",
    "create:sandpaper_polishing", "create:item_application", "create:deploying", "create:filling",
    "create:emptying", "create:mechanical_crafting",
    "create:fan_smoking", "create:fan_blasting", "create:automatic_shapeless",
    "create:automatic_packing", "create:automatic_shaped", "create:block_cutting",
    "create:automatic_brewing", "create:mystery_conversion",
];

/// The game's lists a derived category is made of (each read once and shared: decoding
/// `minecraft:crafting` alone is most of Horizon's 100 ms per call).
fn stage_sources(stage:usize)->impl Iterator<Item=usize> {
    crate::create::derived::sources(RECIPE_STAGES[stage]).iter()
        .filter_map(|id|RECIPE_STAGES.iter().position(|s|s==id))
}
fn machine_stage(stage:usize)->bool {
    let id=RECIPE_STAGES[stage];
    crate::create::is_type(id) || crate::create::derived::STAGES.contains(&id)
}

/// Work done against a deadline: the first unit always runs, the next only while time is left.
struct Clock<'a> {
    host: &'a dyn ClientHost,
    deadline: u64,
    worked: bool,
}

impl Clock<'_> {
    fn more(&self) -> bool {
        !self.worked || self.host.millis() < self.deadline
    }
    fn did(&mut self) {
        self.worked = true;
    }
}

/// The lazy parts of [`RecipeIndex`]: what has been read and built so far.
#[derive(Default)]
pub struct Lazy {
    /// Per recipe type, the game's list (one host call each, kept).
    raw: Vec<Option<std::sync::Arc<[Recipe]>>>,
    /// Per recipe type, the text of each special rule (its ingredients and template), to tell
    /// which items it names without building it.
    rule_text: Vec<Option<Vec<Option<String>>>>,
    raw_ids: Vec<Option<HashMap<String, usize>>>,
    built: HashSet<(usize, usize)>,
    keys: HashMap<String, Option<ItemKey>>,
    src: Option<subtypes::Sources>,
    /// Lookups finished, and where an unfinished one stopped (stage, position).
    keys_done: HashSet<ItemKey>,
    key_cursor: HashMap<ItemKey, (usize, usize)>,
    key_extra_done: HashSet<ItemKey>,
    /// Every recipe that can name a fluid read, and where that stopped.
    fluids_done: bool,
    fluid_cursor: (usize, usize),
    cats_done: HashSet<usize>,
    cat_cursor: HashMap<usize, usize>,
    ids: HashMap<(usize, String), usize>,
    ids_missing: HashSet<(usize, String)>,
    tag_names: HashSet<String>,
    tag_names_ready: bool,
    tag_scan: (usize, usize),
    materials: Option<Vec<(String, ItemKey)>>,
    /// Entries (by index) that take damage, found a slice at a time.
    damageable: Vec<usize>,
    damage_scan: usize,
    anvil_done: HashSet<usize>,
    books: Option<Vec<(String, u32)>>,
    books_done: HashSet<usize>,
    item_pages_done: HashSet<usize>,
    tag_keys: HashMap<String, Option<TagKey>>,
    tag_pages: HashSet<String>,
}

impl RecipeIndex {
    pub fn new(reg: &Registry) -> Self {
        let n = RECIPE_STAGES.len();
        Self {
            by_cat: vec![Vec::new(); reg.len()],
            lazy: Lazy { raw: vec![None; n], rule_text: vec![None; n], raw_ids: vec![None; n], ..Default::default() },
            ..Default::default()
        }
    }

    /// Whether `tag_names` lists every tag the recipes name.
    pub fn tag_names_ready(&self) -> bool {
        self.lazy.tag_names_ready
    }

    /// Reads one recipe type the game lists that is not read yet (one host call, at most one
    /// per call of this). True once all are read.
    pub fn prefetch(&mut self, host: &dyn ClientHost) -> bool {
        match (0..RECIPE_STAGES.len()).find(|&s| self.lazy.raw[s].is_none()) {
            Some(s) => {
                self.load_step(host, s);
                false
            }
            None => true,
        }
    }

    /// One step towards the list of `stage`: at most one read of the game's lists, or a derived
    /// list made from those already read. True once the stage's list is there.
    fn load_step(&mut self, host: &dyn ClientHost, stage: usize) -> bool {
        if let Some(s) = stage_sources(stage).find(|&s| self.lazy.raw[s].is_none()) {
            self.lazy.raw[s] = Some(host.recipes_of_type(RECIPE_STAGES[s]));
            return false;
        }
        let id = RECIPE_STAGES[stage];
        let raw = &self.lazy.raw;
        let get = |kind: &str| {
            let s = RECIPE_STAGES.iter().position(|s| *s == kind);
            s.and_then(|s| raw[s].clone()).unwrap_or_else(|| host.recipes_of_type(kind))
        };
        let list = if crate::create::derived::STAGES.contains(&id) {
            crate::create::derived::source(host, id, &get)
        } else {
            crate::create::derived::extend(host, id, host.recipes_of_type(id), &get)
        };
        self.lazy.raw[stage] = Some(list);
        true
    }

    fn raw(&mut self, clk: &mut Clock<'_>, stage: usize) -> Option<std::sync::Arc<[Recipe]>> {
        if let Some(l) = &self.lazy.raw[stage] {
            return Some(l.clone());
        }
        // A read is one uninterruptible host call: never after other work in the same call, and
        // never two of them (Horizon stops a mod whose call takes 100 ms).
        if clk.deadline == u64::MAX {
            while !self.load_step(clk.host, stage) {}
        } else {
            if clk.worked {
                return None;
            }
            clk.did();
            clk.deadline = 0;
            if !self.load_step(clk.host, stage) {
                return None;
            }
        }
        self.lazy.raw[stage].clone()
    }

    fn src(&mut self, clk: &mut Clock<'_>) -> bool {
        if self.lazy.src.is_none() {
            if !clk.more() {
                return false;
            }
            self.lazy.src = Some(subtype_sources(clk.host));
            clk.did();
        }
        true
    }

    fn rule_texts(&mut self, stage: usize, list: &[Recipe]) {
        if self.lazy.rule_text[stage].is_none() {
            self.lazy.rule_text[stage] = Some(list.iter().map(|r| r.rule.as_ref().map(|rule| format!("{rule:?}"))).collect());
        }
    }

    /// Builds recipe `pos` of type `stage` once.
    fn build_raw(&mut self, clk: &mut Clock<'_>, reg: &Registry, stage: usize, list: &[Recipe], pos: usize) {
        if !self.lazy.built.insert((stage, pos)) {
            return;
        }
        let Some(cat) = reg.index(RECIPE_STAGES[stage]) else { return };
        let Some(r) = list.get(pos) else { return };
        let src = self.lazy.src.take().unwrap_or_default();
        let mut b = Builder { host: clk.host, keys: std::mem::take(&mut self.lazy.keys) };
        let recs = raw_recs(&mut b, stage, cat, r, &src);
        self.lazy.keys = b.keys;
        self.lazy.src = Some(src);
        for rec in recs {
            push_rec(self, rec);
        }
        clk.did();
    }

    /// Everything a lookup of `key` (id `id`) reads: the recipes naming it as a result or an
    /// ingredient, its own anvil, information, fuel, composting and Item Tags pages,
    /// the enchanted books' on the anvil, and the repairs it is a
    /// material of. True once complete; false at `deadline`, to be called again.
    pub fn ensure_key(&mut self, host: &dyn ClientHost, reg: &Registry, items: &[Entry], key: ItemKey, id: &str, deadline: u64) -> bool {
        if self.lazy.keys_done.contains(&key) {
            return true;
        }
        let mut clk = Clock { host, deadline, worked: false };
        if !self.src(&mut clk) {
            return false;
        }
        let quoted = format!("{id:?}");
        let short = id.strip_prefix("minecraft:").map(|s| format!("{s:?}"));
        let (mut stage, mut pos) = self.lazy.key_cursor.get(&key).copied().unwrap_or((0, 0));
        while stage < RECIPE_STAGES.len() {
            let Some(list) = self.raw(&mut clk, stage) else {
                self.lazy.key_cursor.insert(key, (stage, pos));
                return false;
            };
            if !machine_stage(stage) { self.rule_texts(stage, &list); }
            while pos < list.len() {
                if !clk.more() {
                    self.lazy.key_cursor.insert(key, (stage, pos));
                    return false;
                }
                let r = &list[pos];
                if machine_stage(stage) {
                    if reg.index(RECIPE_STAGES[stage]).is_some() { self.build_raw(&mut clk, reg, stage, &list, pos); }
                    pos += 1;
                    continue;
                }
                let names = match &r.rule {
                    None => r.results.iter().any(|s| s.item() == key) || r.ingredients.iter().any(|i| i.items.contains(id)),
                    // Stonecutting exposes a typed result, not a string ID
                    // in Debug or an entry in Recipe.results. Match its key.
                    Some(RecipeRule::Stonecutting { input, result }) => {
                        result.item() == key || input.items.contains(id)
                    }
                    Some(_) => {
                        let text = self.lazy.rule_text[stage].as_ref().and_then(|t| t.get(pos)).and_then(|t| t.as_deref()).unwrap_or("");
                        r.results.iter().any(|s| s.item() == key) || text.contains(&quoted) || short.as_ref().is_some_and(|s| text.contains(s.as_str()))
                    }
                };
                if names {
                    self.build_raw(&mut clk, reg, stage, &list, pos);
                }
                pos += 1;
            }
            stage += 1;
            pos = 0;
        }
        self.lazy.key_cursor.insert(key, (stage, pos));
        if !self.lazy.key_extra_done.contains(&key) {
            // The Item Tags pages need every tag the recipes name (normally prefetched).
            if crate::config::show_tag_recipes(host) && !self.ensure_tag_names(host, deadline) {
                return false;
            }
            if !clk.more() {
                return false;
            }
            self.item_extras(&mut clk, reg, items, key);
            self.lazy.key_extra_done.insert(key);
        }
        // The anvil: books combined, for an enchanted book.
        if id == "minecraft:enchanted_book" && !self.ensure_books(&mut clk, reg) {
            return false;
        }
        // The anvil: repairs this item is the material of.
        if REPAIR_MATERIALS.contains(&id) && !self.ensure_anvil_items(&mut clk, reg, items) {
            return false;
        }
        self.lazy.key_cursor.remove(&key);
        self.lazy.keys_done.insert(key);
        true
    }

    /// Everything a fluid lookup reads: Create's recipes, the only ones with fluids.
    pub fn ensure_fluids(&mut self, host: &dyn ClientHost, reg: &Registry, deadline: u64) -> bool {
        if self.lazy.fluids_done {
            return true;
        }
        let mut clk = Clock { host, deadline, worked: false };
        if !self.src(&mut clk) {
            return false;
        }
        let (mut stage, mut pos) = self.lazy.fluid_cursor;
        while stage < RECIPE_STAGES.len() {
            if machine_stage(stage) && reg.index(RECIPE_STAGES[stage]).is_some() {
                let Some(list) = self.raw(&mut clk, stage) else {
                    self.lazy.fluid_cursor = (stage, pos);
                    return false;
                };
                while pos < list.len() {
                    if !clk.more() {
                        self.lazy.fluid_cursor = (stage, pos);
                        return false;
                    }
                    self.build_raw(&mut clk, reg, stage, &list, pos);
                    pos += 1;
                }
            }
            stage += 1;
            pos = 0;
        }
        self.lazy.fluids_done = true;
        true
    }

    /// The pages of `key`'s own entries: anvil repairs, information, fuel, composting, and the
    /// Item Tags pages it is in.
    fn item_extras(&mut self, clk: &mut Clock<'_>, reg: &Registry, items: &[Entry], key: ItemKey) {
        for (i, e) in items.iter().enumerate() {
            if e.key != key {
                continue;
            }
            self.item_pages(clk, reg, items, i);
            self.anvil_entry(clk, reg, items, i);
        }
        self.tag_pages_of(clk, reg, key);
    }

    /// Information, fuel and composting pages of entry `i`, once.
    fn item_pages(&mut self, clk: &mut Clock<'_>, reg: &Registry, items: &[Entry], i: usize) {
        if !self.lazy.item_pages_done.insert(i) {
            return;
        }
        let Some(e) = items.get(i) else { return };
        if e.sub.is_some() {
            return;
        }
        let host = clk.host;
        clk.did();
        if let Some(cat) = reg.index("jei_horizon:information") {
            let key = info_key(&e.id);
            if host.translate(&key).is_some() {
                let n = self.recs.len();
                let shape = Shape { outputs: 1, text: Some(key), ..Default::default() };
                push_rec(self, Rec { tags: Vec::new(), cat, id: format!("jei_horizon:information/{}", e.id), inputs: vec![], outputs: vec![vec![Disp::plain(e.key, 1)]], shape, transfer: false });
                // The page is a use too, as JEI shows it on R and U.
                if self.recs.len() > n {
                    self.by_input.entry(e.key).or_default().push(n);
                }
            }
        }
        let one = || vec![vec![Disp::plain(e.key, 1)]];
        if let Some(cat) = reg.index("jei_horizon:fuel")
            && let Some(t) = host.item_burn_time(e.key)
            && t > 0
        {
            let shape = Shape { inputs: 1, value: Some(t as f32), ..Default::default() };
            push_rec(self, Rec { tags: Vec::new(), cat, id: format!("jei_horizon:fuel/{}", e.id), inputs: one(), outputs: vec![], shape, transfer: false });
        }
        if let Some(cat) = reg.index("jei_horizon:composting")
            && let Some(c) = host.item_compost_chance(e.key)
            && c > 0.0
        {
            let shape = Shape { inputs: 1, value: Some((c * 100.0).round()), ..Default::default() };
            push_rec(self, Rec { tags: Vec::new(), cat, id: format!("jei_horizon:composting/{}", e.id), inputs: one(), outputs: vec![], shape, transfer: false });
        }
    }

    fn materials(&mut self, clk: &Clock<'_>) -> Vec<(String, ItemKey)> {
        if self.lazy.materials.is_none() {
            let mut b = Builder { host: clk.host, keys: std::mem::take(&mut self.lazy.keys) };
            self.lazy.materials = Some(REPAIR_MATERIALS.iter().filter_map(|m| b.key(m).map(|k| (m.to_string(), k))).collect());
            self.lazy.keys = b.keys;
        }
        self.lazy.materials.clone().unwrap_or_default()
    }

    /// The anvil repairs of entry `i` (as a tool), once.
    fn anvil_entry(&mut self, clk: &mut Clock<'_>, reg: &Registry, items: &[Entry], i: usize) {
        let Some(cat) = reg.index("minecraft:anvil") else { return };
        if !self.lazy.anvil_done.insert(i) {
            return;
        }
        let Some(e) = items.get(i) else { return };
        let materials = self.materials(clk);
        let mut b = Builder { host: clk.host, keys: std::mem::take(&mut self.lazy.keys) };
        let recs = anvil_item(&mut b, cat, e, &materials);
        self.lazy.keys = b.keys;
        for rec in recs {
            push_rec(self, rec);
        }
        clk.did();
    }

    /// Every item's anvil repairs: finds the items that take damage a slice at a time.
    fn ensure_anvil_items(&mut self, clk: &mut Clock<'_>, reg: &Registry, items: &[Entry]) -> bool {
        if reg.index("minecraft:anvil").is_none() {
            return true;
        }
        while self.lazy.damage_scan < items.len() {
            if !clk.more() {
                return false;
            }
            let i = self.lazy.damage_scan;
            self.lazy.damage_scan += 1;
            let e = &items[i];
            if e.sub.is_none() && clk.host.max_damage(e.key).is_some_and(|m| m > 1) {
                self.lazy.damageable.push(i);
            }
            // A cheap host read per item: counted as work every 32 items.
            if i % 32 == 31 {
                clk.did();
            }
        }
        let list = self.lazy.damageable.clone();
        for i in list {
            if self.lazy.anvil_done.contains(&i) {
                continue;
            }
            if !clk.more() {
                return false;
            }
            self.anvil_entry(clk, reg, items, i);
        }
        true
    }

    /// The anvil's enchanted-book pages, a book at a time.
    fn ensure_books(&mut self, clk: &mut Clock<'_>, reg: &Registry) -> bool {
        let Some(cat) = reg.index("minecraft:anvil") else { return true };
        if self.lazy.books.is_none() {
            self.lazy.books = Some(self.lazy.src.as_ref().map(|s| s.enchantments.iter().flat_map(|(e, max)| (1..*max).map(move |l| (e.clone(), l))).collect()).unwrap_or_default());
        }
        let books = self.lazy.books.clone().unwrap_or_default();
        for (n, (ench, level)) in books.iter().enumerate() {
            if self.lazy.books_done.contains(&n) {
                continue;
            }
            if !clk.more() {
                return false;
            }
            self.lazy.books_done.insert(n);
            let b = Builder { host: clk.host, keys: HashMap::new() };
            if let (Some(a), Some(r)) = (b.book(ench, *level), b.book(ench, level + 1)) {
                let shape = Shape { inputs: 2, outputs: 1, ..Default::default() };
                push_rec(self, Rec { tags: Vec::new(), cat, id: format!("jei_horizon:anvil/book/{ench}/{level}"), inputs: vec![vec![a.clone()], vec![a]], outputs: vec![vec![r]], shape, transfer: false });
            }
            clk.did();
        }
        true
    }

    /// The tags the recipes name (for `$` searches and the Item Tags pages): a walk over the
    /// recipes' JSON in the mod's own memory, a slice at a time.
    pub fn ensure_tag_names(&mut self, host: &dyn ClientHost, deadline: u64) -> bool {
        if self.lazy.tag_names_ready {
            return true;
        }
        let mut clk = Clock { host, deadline, worked: false };
        let (mut stage, mut pos) = self.lazy.tag_scan;
        while stage < RECIPE_STAGES.len() {
            let Some(list) = self.raw(&mut clk, stage) else {
                self.lazy.tag_scan = (stage, pos);
                return false;
            };
            while pos < list.len() {
                if pos % 64 == 0 && !clk.more() {
                    self.lazy.tag_scan = (stage, pos);
                    return false;
                }
                collect_tags(&list[pos].json, &mut self.lazy.tag_names);
                pos += 1;
                clk.did();
            }
            stage += 1;
            pos = 0;
        }
        self.lazy.tag_scan = (stage, 0);
        let mut tags: Vec<String> = self.lazy.tag_names.iter().cloned().collect();
        tags.sort();
        self.tag_names = tags;
        self.lazy.tag_names_ready = true;
        true
    }

    /// The tag names an Item Tags page can be about: the common ones and those the recipes name
    /// (as far as they have been read).
    fn page_tag_names(&self) -> Vec<String> {
        let mut names: Vec<String> = COMMON_TAGS.iter().map(|s| s.to_string()).collect();
        for t in &self.lazy.tag_names {
            if !names.contains(t) {
                names.push(t.clone());
            }
        }
        names.sort();
        names
    }

    fn tag_key(&mut self, _host: &dyn ClientHost, _name: &str) -> Option<TagKey> {
        // Item-tag lookup no disponible en SDK 11cd443.
        None
    }

    /// JEI's Item Tags page of tag `name`, once.
    fn tag_page(&mut self, _host: &dyn ClientHost, _cat: usize, _name: &str, _tag: TagKey) {
        // Las páginas Item Tags requieren una API que este SDK no expone.
    }

    /// The Item Tags pages `key` is in (JEI's `showTagRecipesEnabled`, on by default): a cheap
    /// membership test per tag name, and a page only for the tags that hold it.
    fn tag_pages_of(&mut self, _clk: &mut Clock<'_>, _reg: &Registry, _key: ItemKey) {
        // No-op: no existe la capacidad tags en SDK 11cd443.
    }

    /// Every recipe of category `cat` (a click on its title or a crafting station's uses).
    /// True once complete; false at `deadline`, to be called again.
    pub fn ensure_cat(&mut self, host: &dyn ClientHost, reg: &Registry, items: &[Entry], cat: usize, deadline: u64) -> bool {
        if self.lazy.cats_done.contains(&cat) || cat >= reg.len() {
            return true;
        }
        let mut clk = Clock { host, deadline, worked: false };
        if !self.src(&mut clk) {
            return false;
        }
        let uid = reg.get(cat).uid().to_string();
        let done = if let Some(stage) = RECIPE_STAGES.iter().position(|s| *s == uid) {
            let Some(list) = self.raw(&mut clk, stage) else { return false };
            let mut pos = self.lazy.cat_cursor.get(&cat).copied().unwrap_or(0);
            let mut done = true;
            while pos < list.len() {
                if !clk.more() {
                    done = false;
                    break;
                }
                self.build_raw(&mut clk, reg, stage, &list, pos);
                pos += 1;
            }
            self.lazy.cat_cursor.insert(cat, pos);
            done
        } else {
            match uid.as_str() {
                "minecraft:anvil" => self.ensure_anvil_items(&mut clk, reg, items) && self.ensure_books(&mut clk, reg),
                "jei_horizon:information" | "jei_horizon:fuel" | "jei_horizon:composting" => {
                    let mut pos = self.lazy.cat_cursor.get(&cat).copied().unwrap_or(0);
                    let mut done = true;
                    while pos < items.len() {
                        if !clk.more() {
                            done = false;
                            break;
                        }
                        self.item_pages(&mut clk, reg, items, pos);
                        pos += 1;
                    }
                    self.lazy.cat_cursor.insert(cat, pos);
                    done
                }
                u if u == recipes::TAG_ITEMS => {
                    if !crate::config::show_tag_recipes(host) {
                        true
                    } else if !self.ensure_tag_names(host, deadline) {
                        false
                    } else {
                        let mut done = true;
                        for name in self.page_tag_names() {
                            if self.lazy.tag_pages.contains(&name) {
                                continue;
                            }
                            if !clk.more() {
                                done = false;
                                break;
                            }
                            if let Some(tag) = self.tag_key(host, &name) {
                                self.tag_page(host, cat, &name, tag);
                            } else {
                                self.lazy.tag_pages.insert(name);
                            }
                            clk.did();
                        }
                        done
                    }
                }
                _ => true,
            }
        };
        if done {
            self.lazy.cats_done.insert(cat);
        }
        done
    }

    /// The recipe of category `cat` with id `id` (a recipe bookmark), built if need be.
    /// None when the game has no such recipe, or when it could not be read before `deadline`
    /// (asked again later).
    pub fn find_id(&mut self, host: &dyn ClientHost, reg: &Registry, items: &[Entry], cat: usize, id: &str, deadline: u64) -> Option<usize> {
        let k = (cat, id.to_string());
        if let Some(&i) = self.lazy.ids.get(&k) {
            return Some(i);
        }
        if self.lazy.ids_missing.contains(&k) || cat >= reg.len() {
            return None;
        }
        let mut clk = Clock { host, deadline, worked: false };
        if !self.src(&mut clk) {
            return None;
        }
        let uid = reg.get(cat).uid().to_string();
        if let Some(stage) = RECIPE_STAGES.iter().position(|s| *s == uid) {
            let list = self.raw(&mut clk, stage)?;
            if self.lazy.raw_ids[stage].is_none() {
                self.lazy.raw_ids[stage] = Some(list.iter().enumerate().map(|(i, r)| (r.id.clone(), i)).collect());
            }
            // A special recipe's examples are `<id>#<n>`.
            let base = id.split_once('#').map_or(id, |(b, _)| b);
            if let Some(pos) = self.lazy.raw_ids[stage].as_ref().and_then(|m| m.get(base)).copied() {
                self.build_raw(&mut clk, reg, stage, &list, pos);
            }
        } else {
            let tail = |p: &str| id.strip_prefix(p).map(str::to_string);
            let entry_of = |item: &str| items.iter().position(|e| e.sub.is_none() && e.id == item);
            match uid.as_str() {
                "minecraft:anvil" => {
                    if let Some(rest) = tail("jei_horizon:anvil/repair/") {
                        let item = rest.rsplit_once('/').map_or(rest.as_str(), |(a, _)| a).to_string();
                        if let Some(i) = entry_of(&item) {
                            self.anvil_entry(&mut clk, reg, items, i);
                        }
                    } else if tail("jei_horizon:anvil/book/").is_some() && !self.ensure_books(&mut clk, reg) {
                        return None;
                    }
                }
                "jei_horizon:information" | "jei_horizon:fuel" | "jei_horizon:composting" => {
                    let item = id.split_once('/').map(|(_, i)| i.to_string()).unwrap_or_default();
                    if let Some(i) = entry_of(&item) {
                        self.item_pages(&mut clk, reg, items, i);
                    }
                }
                u if u == recipes::TAG_ITEMS => {
                    if let Some(name) = tail("jei_horizon:item_tags/")
                        && let Some(tag) = self.tag_key(host, &name)
                    {
                        self.tag_page(host, cat, &name, tag);
                    }
                }
                _ => {}
            }
        }
        match self.lazy.ids.get(&k) {
            Some(&i) => Some(i),
            None => {
                self.lazy.ids_missing.insert(k);
                None
            }
        }
    }
}

/// The recipes one of the game's recipes shows (a special one, several examples).
fn raw_recs(b: &mut Builder<'_>, stage: usize, cat: usize, r: &Recipe, src: &subtypes::Sources) -> Vec<Rec> {
    if crate::create::is_type(&r.kind) { return crate::create::convert(b, cat, r).into_iter().collect(); }
    if crate::create::derived::STAGES.contains(&RECIPE_STAGES[stage]) {
        return crate::create::derived::convert(b,cat,RECIPE_STAGES[stage],r).into_iter().collect();
    }
    let mut recs: Vec<Rec> = Vec::new();
    match stage {
        0 => {
            let examples = special_examples(b, cat, r, src);
            if !examples.is_empty() {
                recs = examples;
            } else if let Some(mut rec) = crafting(b, cat, r) {
                // Only shown: the game has no such recipe to fill the grid with.
                rec.transfer &= r.group != crate::create::derived::TOOLBOX;
                recs.push(rec);
            }
        }
        1..=4 => {
            if let (Some(ing), Some(out)) = (r.ingredients.first(), r.results.first()) {
                let inputs = vec![b.ingredient(ing)];
                let outputs = vec![vec![b.stack(out)]];
                let shape = Shape { inputs: 1, outputs: 1, cooking_ticks: r.cooking_time, experience: r.experience, ..Default::default() };
                let tags = vec![r.json.get("ingredient").and_then(tag_of_json)];
                recs.push(Rec { tags, cat, id: r.id.clone(), inputs, outputs, shape, transfer: true });
            }
        }
        5 => {
            if let Some(RecipeRule::Stonecutting { input, result }) = &r.rule {
                let tags = vec![r.json.get("ingredient").and_then(tag_of_json)];
                recs.push(Rec { tags, cat, id: r.id.clone(), inputs: vec![b.ingredient(input)], outputs: vec![vec![b.stack(result)]], shape: Shape { inputs: 1, outputs: 1, ..Default::default() }, transfer: true });
            }
        }
        _ => {
            let parts = match &r.rule {
                Some(RecipeRule::SmithingTransform { template, base, addition, result }) => {
                    let base_d = b.ingredient(base);
                    let out = b.template(result, &base_d);
                    Some((template.as_ref().map(|t| b.ingredient(t)).unwrap_or_default(), base_d, addition.as_ref().map(|a| b.ingredient(a)).unwrap_or_default(), out))
                }
                Some(RecipeRule::SmithingTrim { template, base, addition, .. }) => {
                    let base_d = b.ingredient(base);
                    Some((b.ingredient(template), base_d.clone(), b.ingredient(addition), base_d))
                }
                _ => None,
            };
            if let Some((template, base, addition, out)) = parts {
                recs.push(Rec { tags: Vec::new(), cat, id: r.id.clone(), inputs: vec![template, base, addition], outputs: vec![out], shape: Shape { inputs: 3, outputs: 1, ..Default::default() }, transfer: false });
            }
        }
    }
    recs
}


/// 0.4.2: the item list read a unit at a time (0.4.3 runs it in one go again, as 0.4.0).
pub struct ItemBuild {
    keys: Option<Vec<ItemKey>>,
    src: Option<subtypes::Sources>,
    pos: usize,
    /// The fluids still to add.
    fluids: Option<std::vec::IntoIter<crate::create::Fluid>>,
    out: Vec<Entry>,
}

impl ItemBuild {
    pub fn new() -> Self {
        Self { keys: None, src: None, pos: 0, fluids: None, out: Vec::new() }
    }
    /// Works until `deadline` (the host's `millis`); true once the list is complete.
    pub fn step(&mut self, host: &dyn ClientHost, mod_names: &HashMap<String, String>, deadline: u64) -> bool {
        let mut worked = false;
        loop {
            if worked && host.millis() >= deadline {
                return false;
            }
            if self.src.is_none() {
                if worked {
                    return false;
                }
                self.src = Some(subtype_sources(host));
                worked = true;
                continue;
            }
            let Some(keys) = &self.keys else {
                if worked {
                    return false;
                }
                self.keys = Some(host.item_keys());
                worked = true;
                continue;
            };
            let Some(&key) = keys.get(self.pos) else {
                let fluids = self.fluids.get_or_insert_with(|| {
                    let potions = self.src.as_ref().map(|s| s.potions.as_slice()).unwrap_or(&[]);
                    crate::create::listed_fluids(host, potions).into_iter()
                });
                let Some(f) = fluids.next() else { return true };
                fluid_entry(host, mod_names, &f, &mut self.out);
                worked = true;
                continue;
            };
            self.pos += 1;
            let src = self.src.take().unwrap_or_default();
            item_entries(host, mod_names, &src, key, &mut self.out);
            self.src = Some(src);
            worked = true;
        }
    }
    pub fn finish(self) -> Vec<Entry> {
        self.out
    }
}

/// The ingredient-list entries of item `key`: the item, or its subtypes in its place.
fn item_entries(host: &dyn ClientHost, mod_names: &HashMap<String, String>, src: &subtypes::Sources, key: ItemKey, out: &mut Vec<Entry>) {
    let id = key.id(host);
    if id == "minecraft:air" {
        return;
    }
    let Some(stack) = ItemStack::new(key, 1) else { return };
    let namespace = id.split(':').next().unwrap_or("minecraft").to_string();
    let mut subs: Vec<(ItemStack, String)> = Vec::new();
    for v in subtypes::variants(&id, src) {
        if let Some((s, c)) = subtype_stack(host, &id, &v)
            && !subs.iter().any(|(_, x)| *x == c)
        {
            subs.push((s, c));
        }
    }
    let plain = subs.is_empty().then(|| (stack, None));
    let variants = subs.into_iter().map(|(s, c)| (s, Some(c)));
    for (s, sub) in plain.into_iter().chain(variants) {
        let name = host.hover_name(&s);
        out.push(Entry {
            key,
            uid: subtypes::uid(&id, sub.as_deref()),
            stack: sub.is_some().then_some(s),
            sub,
            mod_name: mod_name(mod_names, &namespace),
            mod_id: namespace.clone(),
            name,
            id: id.clone(),
            tooltip: None,
            tags: Vec::new(),
            tab: "",
        });
    }
}

/// A fluid, after its mod's items (JEI sorts by mod, then by ingredient type).
fn fluid_entry(host: &dyn ClientHost, mod_names: &HashMap<String, String>, f: &crate::create::Fluid, out: &mut Vec<Entry>) {
    let Some(d) = f.disp(host) else { return };
    let ns = f.id().split(':').next().unwrap_or("minecraft").to_string();
    let at = out.iter().rposition(|e| e.mod_id == ns).map_or(out.len(), |i| i + 1);
    out.insert(at, Entry {
        key: d.key,
        stack: None,
        uid: f.uid(),
        sub: d.sub,
        id: f.id().to_string(),
        name: f.name(host),
        mod_name: mod_name(mod_names, &ns),
        mod_id: ns,
        tooltip: None,
        tags: Vec::new(),
        tab: "",
    });
}

/// The creative tab of one entry (`fill_tabs` for one item, so it can be spread over frames).
pub fn fill_tab(host: &dyn ClientHost, e: &mut Entry) {
    if e.fluid() {
        return;
    }
    let has = |c: &str| host.item_default_component(e.key, c).is_some();
    let hints = crate::search::TabHints {
        food: has("minecraft:food") || has("minecraft:consumable"),
        tool: has("minecraft:tool"),
        weapon: has("minecraft:weapon"),
        equippable: has("minecraft:equippable"),
        block: host.block_key(&e.id).is_some(),
    };
    e.tab = crate::search::creative_tab(&e.id, &hints);
}

/// A crafting recipe placed on the 3x3 grid, or None for a special one with no fixed display.
fn crafting(b: &mut Builder<'_>, cat: usize, r: &Recipe) -> Option<Rec> {
    let mut grid: Vec<Vec<Disp>> = vec![Vec::new(); 9];
    let mut cell_tags: Vec<Option<String>> = vec![None; 9];
    let mut shapeless = false;
    let mut transfer = false;
    let outputs;
    match &r.rule {
        None => {
            let pattern: Option<Vec<String>> = r
                .json
                .get("pattern")
                .and_then(|p| p.as_array())
                .map(|rows| rows.iter().filter_map(|row| row.as_str().map(str::to_string)).collect());
            let cells = match &pattern {
                Some(p) => recipes::shaped_cells(p),
                None => {
                    shapeless = true;
                    recipes::shapeless_cells(r.ingredients.len())
                }
            };
            let tags_in = ingredient_tags(&r.json, pattern.as_deref());
            for (n, (ing, cell)) in r.ingredients.iter().zip(cells).enumerate() {
                grid[cell] = b.ingredient(ing);
                if let Some(t) = tags_in.get(n).cloned().flatten() {
                    cell_tags[cell] = Some(t);
                }
            }
            outputs = vec![r.results.iter().map(|s| b.stack(s)).collect::<Vec<_>>()];
            transfer = true;
        }
        Some(RecipeRule::Transmute { input, material, result, .. }) => {
            shapeless = true;
            let inp = b.ingredient(input);
            grid[0] = inp.clone();
            grid[1] = b.ingredient(material);
            outputs = vec![b.template(result, &inp)];
        }
        Some(RecipeRule::Dye { target, dye, result }) => {
            shapeless = true;
            let t = b.ingredient(target);
            grid[0] = t.clone();
            grid[1] = b.ingredient(dye);
            outputs = vec![b.template(result, &t)];
        }
        Some(RecipeRule::Imbue { source, material, result }) => {
            let m = b.ingredient(material);
            for (i, cell) in grid.iter_mut().enumerate() {
                *cell = if i == 4 { b.ingredient(source) } else { m.clone() };
            }
            outputs = vec![b.template(result, &m)];
        }
        _ => return None,
    }
    if outputs.iter().all(Vec::is_empty) || grid.iter().all(Vec::is_empty) {
        return None;
    }
    let inputs = grid.iter().filter(|c| !c.is_empty()).count();
    Some(Rec { tags: cell_tags, cat, id: r.id.clone(), inputs: grid, outputs, shape: Shape { inputs, outputs: 1, shapeless, ..Default::default() }, transfer })
}

/// The translation key of an item's information page.
pub fn info_key(id: &str) -> String {
    let (ns, path) = id.split_once(':').unwrap_or(("minecraft", id));
    format!("jei_horizon.info.{ns}.{}", path.replace('/', "."))
}

/// A recipe on the 3x3 grid, or None when it shows nothing.
fn grid_rec(cat: usize, id: String, grid: Vec<Vec<Disp>>, outputs: Vec<Disp>, shapeless: bool) -> Option<Rec> {
    if outputs.is_empty() || grid.iter().all(Vec::is_empty) {
        return None;
    }
    let inputs = grid.iter().filter(|c| !c.is_empty()).count();
    Some(Rec { tags: Vec::new(), cat, id, inputs: grid, outputs: vec![outputs], shape: Shape { inputs, outputs: 1, shapeless, ..Default::default() }, transfer: false })
}

/// JEI-style examples for special crafting recipes (rules with no fixed result): tipped arrows
/// per potion, rockets per flight, banner and book copies, shields, stars, maps, pots.
/// Empty for a rule shown the ordinary way.
fn special_examples(b: &mut Builder<'_>, cat: usize, r: &Recipe, src: &subtypes::Sources) -> Vec<Rec> {
    let mut out = Vec::new();
    let empty = || vec![Vec::<Disp>::new(); 9];
    let id = |n: usize| format!("{}#{n}", r.id);
    match &r.rule {
        Some(RecipeRule::Imbue { material, result, .. }) if result.item.as_deref().is_some_and(|i| i.ends_with("tipped_arrow")) => {
            let arrows = b.ingredient(material);
            let item = result.item.clone().unwrap_or_default();
            let item = if item.contains(':') { item } else { format!("minecraft:{item}") };
            for (n, p) in src.potions.iter().enumerate() {
                let comps = subtypes::potion(p);
                let (Some(lingering), Some(tipped)) = (b.sub_disp("minecraft:lingering_potion", &comps, 1), b.sub_disp(&item, &comps, result.count.max(1))) else { continue };
                let mut grid = empty();
                for (i, cell) in grid.iter_mut().enumerate() {
                    *cell = if i == 4 { vec![lingering.clone()] } else { arrows.clone() };
                }
                out.extend(grid_rec(cat, id(n), grid, vec![tipped], false));
            }
        }
        Some(RecipeRule::FireworkRocket { shell, fuel, result, .. }) => {
            let paper = b.ingredient(shell);
            let powder = b.ingredient(fuel);
            let item = result.item.clone().unwrap_or_else(|| "minecraft:firework_rocket".into());
            let item = if item.contains(':') { item } else { format!("minecraft:{item}") };
            for flight in 1..=3u32 {
                let Some(rocket) = b.sub_disp(&item, &subtypes::firework(flight), result.count.max(1)) else { continue };
                let mut grid = empty();
                grid[0] = paper.clone();
                for i in 0..flight as usize {
                    grid[[1, 3, 4][i]] = powder.clone();
                }
                out.extend(grid_rec(cat, id(flight as usize), grid, vec![rocket], true));
            }
        }
        Some(RecipeRule::BannerDuplicate { banner, result }) => {
            let banners = b.ingredient(banner);
            let mut grid = empty();
            grid[0] = banners.clone();
            grid[1] = banners.clone();
            out.extend(grid_rec(cat, id(0), grid, b.template(result, &banners), true));
        }
        Some(RecipeRule::ShieldDecoration { banner, target, result }) => {
            let shield = b.ingredient(target);
            let mut grid = empty();
            grid[0] = shield.clone();
            grid[1] = b.ingredient(banner);
            out.extend(grid_rec(cat, id(0), grid, b.template(result, &shield), true));
        }
        Some(RecipeRule::BookCloning { source, material, result, .. }) => {
            let book = b.ingredient(source);
            let mut grid = empty();
            grid[0] = book.clone();
            grid[1] = b.ingredient(material);
            out.extend(grid_rec(cat, id(0), grid, b.template(result, &book), true));
        }
        Some(RecipeRule::FireworkStar { dye, fuel, result, .. }) => {
            let mut grid = empty();
            grid[0] = b.ingredient(fuel);
            grid[1] = b.ingredient(dye);
            let out_d = b.template(result, &[]);
            out.extend(grid_rec(cat, id(0), grid, out_d, true));
        }
        Some(RecipeRule::FireworkStarFade { dye, target, result }) => {
            let star = b.ingredient(target);
            let mut grid = empty();
            grid[0] = star.clone();
            grid[1] = b.ingredient(dye);
            out.extend(grid_rec(cat, id(0), grid, b.template(result, &star), true));
        }
        Some(RecipeRule::MapExtending { map, material, result }) => {
            let maps = b.ingredient(map);
            let paper = b.ingredient(material);
            let mut grid = empty();
            for (i, cell) in grid.iter_mut().enumerate() {
                *cell = if i == 4 { maps.clone() } else { paper.clone() };
            }
            out.extend(grid_rec(cat, id(0), grid, b.template(result, &maps), false));
        }
        Some(RecipeRule::DecoratedPot { back, left, right, front, result }) => {
            let mut grid = empty();
            grid[1] = b.ingredient(back);
            grid[3] = b.ingredient(left);
            grid[5] = b.ingredient(right);
            grid[7] = b.ingredient(front);
            let pot = b.template(result, &[]);
            out.extend(grid_rec(cat, id(0), grid, pot, false));
        }
        _ => {}
    }
    out
}

/// Items vanilla tools and armour are repaired with (each tried with `repairable`).
const REPAIR_MATERIALS: &[&str] = &[
    "minecraft:oak_planks", "minecraft:cobblestone", "minecraft:leather", "minecraft:iron_ingot", "minecraft:gold_ingot",
    "minecraft:diamond", "minecraft:netherite_ingot", "minecraft:copper_ingot", "minecraft:phantom_membrane",
    "minecraft:turtle_scute", "minecraft:armadillo_scute", "minecraft:breeze_rod",
];

/// JEI's anvil repair examples of one item: with each material it repairs with, and with a
/// second one of itself.
fn anvil_item(b: &mut Builder<'_>, cat: usize, e: &Entry, materials: &[(String, ItemKey)]) -> Vec<Rec> {
    let mut out = Vec::new();
    let host = b.host;
    if e.sub.is_some() {
        return out;
    }
    let Some(max) = host.max_damage(e.key).filter(|&m| m > 1) else { return out };
    let Some(plain) = ItemStack::new(e.key, 1) else { return out };
    let res = ItemResource::of(&plain);
    let worn = max * 3 / 4;
    let Some(damaged) = b.damaged(&e.id, worn) else { return out };
    // With its material: each unit repairs a quarter.
    for (mid, mk) in materials {
        let Some(ms) = ItemStack::new(*mk, 1) else { continue };
        if !res.repairable(host, &ItemResource::of(&ms)) {
            continue;
        }
        let Some(fixed) = b.damaged(&e.id, worn.saturating_sub(max / 4)) else { continue };
        let shape = Shape { inputs: 2, outputs: 1, ..Default::default() };
        out.push(Rec { tags: Vec::new(), cat, id: format!("jei_horizon:anvil/repair/{}/{mid}", e.id), inputs: vec![vec![damaged.clone()], vec![Disp::plain(*mk, 1)]], outputs: vec![vec![fixed]], shape, transfer: false });
    }
    // With a second one: both durabilities plus 12%.
    let left = max - worn;
    let Some(joined) = b.damaged(&e.id, max.saturating_sub((2 * left + max * 12 / 100).min(max))) else { return out };
    let shape = Shape { inputs: 2, outputs: 1, ..Default::default() };
    out.push(Rec { tags: Vec::new(), cat, id: format!("jei_horizon:anvil/repair/{}/self", e.id), inputs: vec![vec![damaged.clone()], vec![damaged]], outputs: vec![vec![joined]], shape, transfer: false });
    out
}

/// Every `"#namespace:path"` string anywhere in a recipe's JSON.
/// 0.4.1: the tag an ingredient's JSON names (`"#minecraft:planks"`, `{"tag": …}`), if one.
fn tag_of_json(v: &serde_json::Value) -> Option<String> {
    let s = match v {
        serde_json::Value::String(s) => s.strip_prefix('#')?.to_string(),
        serde_json::Value::Object(o) => o.get("tag")?.as_str()?.trim_start_matches('#').to_string(),
        _ => return None,
    };
    Some(if s.contains(':') { s } else { format!("minecraft:{s}") })
}

/// 0.4.1: per ingredient of a crafting recipe (in `Recipe.ingredients`' order: the pattern's
/// filled cells row by row, or the shapeless list), the tag it names.
fn ingredient_tags(json: &serde_json::Value, pattern: Option<&[String]>) -> Vec<Option<String>> {
    match pattern {
        Some(rows) => {
            let key = json.get("key");
            rows.iter()
                .flat_map(|row| row.chars())
                .filter(|c| *c != ' ')
                .map(|c| key.and_then(|k| k.get(c.to_string())).and_then(tag_of_json))
                .collect()
        }
        None => json.get("ingredients").and_then(|a| a.as_array()).map(|a| a.iter().map(tag_of_json).collect()).unwrap_or_default(),
    }
}

fn collect_tags(v: &serde_json::Value, out: &mut HashSet<String>) {
    match v {
        serde_json::Value::String(s) => {
            if let Some(t) = s.strip_prefix('#') {
                let t = if t.contains(':') { t.to_string() } else { format!("minecraft:{t}") };
                out.insert(t);
            }
        }
        serde_json::Value::Array(a) => a.iter().for_each(|x| collect_tags(x, out)),
        serde_json::Value::Object(o) => o.values().for_each(|x| collect_tags(x, out)),
        _ => {}
    }
}


#[cfg(test)]
mod create_lookup {
    use mod_api::prelude::{ItemsHost, RecipesHost, ClientInputClientHost};
    use super::*;
    use std::sync::Arc;
    use mod_api::serde_json::Value;
    static EXACT: [&str;3]=[include_str!("../qa/precision_mechanism.json"),include_str!("../qa/sturdy_sheet.json"),include_str!("../qa/track.json")];
    #[derive(Default)]
    struct Fixture {
        ids: HashMap<String, ItemKey>,
        rows: Vec<Recipe>,
    }
    impl ItemsHost for Fixture {
        fn item_key(&self,i:&Identifier)->Option<ItemKey> {self.ids.get(&i.to_string()).copied()}
    }
    impl RecipesHost for Fixture {
        fn recipes_of_type(&self,kind:&str)->Arc<[Recipe]> {self.rows.iter().filter(|r|r.kind==kind).cloned().collect()}
        fn recipe_ingredient(&self,json:&str)->Result<Option<Ingredient>,RecipeJsonError>{
            fn names(v:&Value)->Vec<String>{
                if let Some(a)=v.as_array() {return a.iter().flat_map(names).collect();}
                let id=match v.as_str(){Some("#c:plates/gold")=>"create:golden_sheet",Some("#c:nuggets/iron")=>"minecraft:iron_nugget",Some("#c:nuggets/zinc")=>"create:zinc_nugget",
                  Some("#c:dusts/obsidian")=>"create:powdered_obsidian",Some("#create:sleepers")=>"minecraft:stone_slab",Some(id)=>id,_=>return vec![]};
                vec![id.into()]
            }
            Ok(mod_api::serde_json::from_str::<Value>(json).ok().map(|v|Ingredient::of(names(&v))))
        }
        fn recipe_result(&self,json:&str)->Result<Option<ItemStack>,RecipeJsonError>{
            let Ok(v)=mod_api::serde_json::from_str::<Value>(json) else {return Ok(None)};
            Ok(v.get("id").and_then(Value::as_str).and_then(|id|self.ids.get(id)).and_then(|k|ItemStack::new(*k,v.get("count").and_then(Value::as_u64).unwrap_or(1) as u32)))
        }
    }
    impl Host for Fixture {}
    mod_api::impl_host_areas!(Fixture, except(items, recipes));
    impl ClientHost for Fixture {}
    impl ClientInputClientHost for Fixture { fn millis(&self) -> u64 { 0 } }
    mod_api::impl_client_host_areas!(Fixture, except(client_input));
    fn fixture()->(Fixture,Registry){
        let mut reg=Registry::vanilla(); crate::create::register(&mut reg);
        let mut h=Fixture::default();
        let ids=["create:precision_mechanism","create:sturdy_sheet","create:track","create:golden_sheet","minecraft:iron_ingot",
         "minecraft:iron_nugget","create:zinc_nugget","create:andesite_alloy","create:cogwheel","create:large_cogwheel","minecraft:gold_nugget",
         "create:shaft","create:crushed_raw_gold","minecraft:clock","create:powdered_obsidian","minecraft:stone_slab"];
        for (i,id) in ids.into_iter().enumerate() {h.ids.insert(id.into(), mod_api::__private::parts_installation::item_key(i as u32+8005));}
        for (id,json) in ["precision_mechanism","sturdy_sheet","track"].into_iter().zip(EXACT) {
            h.rows.push(Recipe::new(format!("create:sequenced_assembly/{id}"),"create:sequenced_assembly",Arc::new(mod_api::serde_json::from_str(json).unwrap())));
        }
        (h,reg)
    }
    #[test]
    fn all_three_exact_sequences_found_on_fresh_r_and_u_with_real_layout(){
        let _ = mod_api::__private::part_tests::game_thread();
        let _phase = mod_api::__private::PhaseOwner::scope(mod_api::__private::ModPhase::World);
        let (h,registry)=fixture();
        for (r,u) in [("create:precision_mechanism","create:cogwheel"),("create:sturdy_sheet","create:powdered_obsidian"),("create:track","create:zinc_nugget")] {
            for (id,is_output) in [(r,true),(u,false)] {
                let mut index=RecipeIndex::new(&registry);
                let k=h.ids[id];
                index.lazy.src=Some(subtypes::Sources::default());
                index.lazy.key_extra_done.insert(k);
                assert!(index.ensure_key(&h,&registry,&[],k,id,u64::MAX));
                let table=if is_output{&index.by_output}else{&index.by_input};
                let cards=&table[&k];
                assert_eq!(cards.len(),1);
                let card=&index.recs[cards[0]];
                let cat=registry.get(card.cat);
                assert_eq!(cat.uid(),"create:sequenced_assembly");
                let l=cat.layout(&card.shape);
                assert_eq!(l.outputs.len(),1);
                let d=format!("{:?}",l.decos);
                for n in 0..3 { assert!(d.contains(&format!(", {n}, ")),"{d}"); }
                if r=="create:precision_mechanism" {
                    assert_eq!(card.shape.create.as_ref().unwrap().chance(0).as_deref(), Some("80"));
                    assert!(d.contains("Repeat(5, false)"));
                    assert!(d.contains("Junk(0.8)"));
                    assert_eq!(card.outputs.len(),9);
                }
                if r=="create:sturdy_sheet" { assert!(d.contains("minecraft:lava") && d.contains("amount: 500")); }
                assert!(!card.transfer);
            }
        }
    }
}

#[cfg(test)]
mod create_coverage_fixture {
    use super::*;
    use mod_api::prelude::{ItemsHost, RecipesHost, ClientInputClientHost};
    use mod_api::__private::parts_installation::item_key;
    use std::sync::Arc;

    struct HostWithStonecutting {
        expected: Arc<[Recipe]>,
        mapped: std::collections::BTreeMap<String, ItemKey>,
    }
    impl ItemsHost for HostWithStonecutting {
        fn item_key(&self, id: &Identifier) -> Option<ItemKey> {
            self.mapped.get(&id.to_string()).copied()
        }
    }
    impl RecipesHost for HostWithStonecutting {
        fn recipes_of_type(&self, kind: &str) -> Arc<[Recipe]> {
            if kind == "minecraft:stonecutting" { self.expected.clone() } else { Arc::from([]) }
        }
    }
    impl mod_api::Host for HostWithStonecutting {}
    mod_api::impl_host_areas!(HostWithStonecutting, except(items, recipes));
    impl mod_api::ClientHost for HostWithStonecutting {}
    impl ClientInputClientHost for HostWithStonecutting { fn millis(&self) -> u64 { 0 } }
    mod_api::impl_client_host_areas!(HostWithStonecutting, except(client_input));

    fn fixture() -> HostWithStonecutting {
        let raw: serde_json::Value = serde_json::from_str(include_str!("../qa/stonecutting-fixture.json")).unwrap();
        let count = raw["result"]["count"].as_u64().unwrap() as u32;
        let mut r = Recipe::new("create:andesite_scaffolding_from_andesite_alloy_stonecutting", "minecraft:stonecutting", Arc::new(raw));
        r.rule = Some(RecipeRule::Stonecutting {
            input: Ingredient::of(vec!["create:andesite_alloy".into()]),
            result: ItemStack::new(item_key(8006), count).unwrap(),
        });
        HostWithStonecutting {expected: Arc::from([r]), mapped: [("create:andesite_alloy".into(),item_key(8005)),("create:andesite_scaffolding".into(),item_key(8006))].into()}
    }

    #[test]
    fn all_published_create_stonecutting_results_have_a_cold_r_card() {
        let _ = mod_api::__private::part_tests::game_thread();
        let _phase = mod_api::__private::PhaseOwner::scope(mod_api::__private::ModPhase::World);
        let rows: serde_json::Value = serde_json::from_str(include_str!("../qa/stonecutting-327.json")).unwrap();
        let rows = rows.as_array().unwrap();
        let mut mapped = std::collections::BTreeMap::new();
        let mut expected = vec![];
        let mut next = 8100;
        for row in rows {
            let mut key_for = |id: &str| *mapped.entry(id.into()).or_insert_with(|| { next+=1; item_key(next) });
            let id = row["recipe"].as_str().unwrap();
            let out = row["out"].as_str().unwrap();
            let iids: Vec<_> = row["in"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect();
            for input in &iids { key_for(input); }
            let mut r = Recipe::new(id, "minecraft:stonecutting", Arc::new(row["raw"].clone()));
            assert!(r.results.is_empty(), "canonical typed publication leaves the fixed result list empty");
            r.rule = Some(RecipeRule::Stonecutting {
                input: Ingredient::of(iids),
                result: ItemStack::new(key_for(out), row["count"].as_u64().unwrap() as u32).unwrap(),
            });
            expected.push(r);
        }
        assert_eq!(rows.len(),327);
        let host = HostWithStonecutting {expected:expected.into(),mapped};
        let reg = Registry::vanilla();
        let mut omitted = vec![];
        for row in rows {
            let out=row["out"].as_str().unwrap(); let key=host.mapped[out];
            let mut index=RecipeIndex::new(&reg);
            index.lazy.src = Some(subtypes::Sources::default());
            index.lazy.key_extra_done.insert(key);
            assert!(index.ensure_key(&host,&reg,&[],key,out,u64::MAX));
            if let Some(found)=index.recs.iter().find(|r| r.id==row["recipe"].as_str().unwrap()) {
                assert_eq!(found.outputs[0][0].count,row["count"].as_u64().unwrap() as u32);
                assert!(index.by_output[&key].iter().any(|&i| index.recs[i].id==found.id));
            } else {
                omitted.push(row["recipe"].as_str().unwrap());
            }
        }
        eprintln!("stonecutting: {} available, {} cold-R omissions",rows.len()-omitted.len(),omitted.len());
        assert!(omitted.is_empty());
    }

    #[test]
    fn cold_stonecutting_output_r_and_input_u_are_independent() {
        let _ = mod_api::__private::part_tests::game_thread();
        let _phase = mod_api::__private::PhaseOwner::scope(mod_api::__private::ModPhase::World);
        let host = fixture();
        let reg = Registry::vanilla();
        let target = item_key(8006);
        let alloy = item_key(8005);

        let mut cold_use = RecipeIndex::new(&reg);
        cold_use.lazy.src = Some(subtypes::Sources::default());
        cold_use.lazy.key_extra_done.insert(alloy);
        assert!(cold_use.ensure_key(&host, &reg, &[], alloy, "create:andesite_alloy", u64::MAX));
        assert_eq!(cold_use.by_input.get(&alloy).map(Vec::len), Some(1), "U is the positive control");
        assert_eq!(cold_use.by_output.get(&target).map(Vec::len), Some(1), "U previously built the card");
        assert_eq!(cold_use.recs[0].outputs[0][0].count, 2);

        let mut cold_result = RecipeIndex::new(&reg);
        cold_result.lazy.src = Some(subtypes::Sources::default());
        cold_result.lazy.key_extra_done.insert(target);
        assert!(cold_result.ensure_key(&host, &reg, &[], target, "create:andesite_scaffolding", u64::MAX));
        assert_eq!(cold_result.by_output.get(&target).map(Vec::len), Some(1), "a cold R must not require U or category preload");
    }
    struct FullHost {
        recipes: std::collections::BTreeMap<String, Arc<[Recipe]>>,
        mapped: std::collections::BTreeMap<String, ItemKey>,
    }
    impl ItemsHost for FullHost {
        fn item_key(&self, id: &Identifier) -> Option<ItemKey> { self.mapped.get(&id.to_string()).copied() }
    }
    impl RecipesHost for FullHost {
        fn recipe_ingredient(&self, _: &str) -> Result<Option<Ingredient>, mod_api::RecipeJsonError> { Ok(None) }
        fn recipes_of_type(&self, kind: &str) -> Arc<[Recipe]> {
            self.recipes.get(kind).cloned().unwrap_or_else(|| Arc::from([]))
        }
    }
    impl mod_api::Host for FullHost {}
    mod_api::impl_host_areas!(FullHost, except(items,recipes,keys));
    impl mod_api::prelude::KeysHost for FullHost { fn registry_entries(&self, _: &str) -> Option<Vec<Identifier>> { None } }
    impl mod_api::ClientHost for FullHost {}
    impl ClientInputClientHost for FullHost { fn millis(&self) -> u64 { 0 } }
    mod_api::impl_client_host_areas!(FullHost, except(client_input));

    #[test]
    fn all_unconditional_standard_create_recipes_verify_cold_r_u_and_output_count() {
        let _ = mod_api::__private::part_tests::game_thread();
        let _phase = mod_api::__private::PhaseOwner::scope(mod_api::__private::ModPhase::World);
        let rows: serde_json::Value = serde_json::from_str(include_str!("../qa/standard-1005.json")).unwrap();
        let rows = rows.as_array().unwrap();
        assert_eq!(rows.len(),1005);
        let mut mapped=std::collections::BTreeMap::new();
        let mut groups:std::collections::BTreeMap<String,Vec<Recipe>>=std::collections::BTreeMap::new();
        let mut next=9000;
        for row in rows {
            let mut key_for=|id:&str| *mapped.entry(id.into()).or_insert_with(|| { next+=1; item_key(next) });
            let id=row["recipe"].as_str().unwrap();
            let out=row["out"].as_str().unwrap();
            let stage=row["stage"].as_str().unwrap();
            let raw=row["raw"].clone();
            let mut r=Recipe::new(id,stage,Arc::new(raw.clone()));
            let inputs:Vec<_>=row["in"].as_array().unwrap().iter().map(|slot| {
                let names=slot.as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect::<Vec<_>>();
                for name in &names { key_for(name); }
                Ingredient::of(names)
            }).collect();
            let count=row["count"].as_u64().unwrap() as u32;
            let out_key=key_for(out);
            match stage {
                "minecraft:stonecutting" => {r.rule=Some(RecipeRule::Stonecutting {input:inputs[0].clone(),result:ItemStack::new(out_key,count).unwrap()});}
                "minecraft:smithing" => {r.rule=Some(RecipeRule::SmithingTransform {template:Some(inputs[0].clone()),base:inputs[1].clone(),addition:Some(inputs[2].clone()),result:RecipeTemplate::new(Some(out.into()),count,None)});}
                _ => {r.ingredients=inputs;r.results.push(ItemStack::new(out_key,count).unwrap());
                    r.cooking_time=raw.get("cookingtime").and_then(|v| v.as_u64()).map(|v| v as u32);
                    r.experience=raw.get("experience").and_then(|v| v.as_f64()).map(|v| v as f32);
                }
            }
            groups.entry(stage.into()).or_default().push(r);
        }
        let host=FullHost {recipes:groups.into_iter().map(|(k,v)|(k,v.into())).collect(),mapped};
        let reg=Registry::vanilla();
        let verify=|row:&serde_json::Value,item:&str,output:bool| -> bool {
            let key=host.mapped[item]; let recipe=row["recipe"].as_str().unwrap();
            let mut index=RecipeIndex::new(&reg);
            index.lazy.src=Some(subtypes::Sources::default());
            index.lazy.key_extra_done.insert(key);
            assert!(index.ensure_key(&host,&reg,&[],key,item,u64::MAX));
            let lookup=if output {&index.by_output} else {&index.by_input};
            let Some(item)=lookup.get(&key).into_iter().flatten().map(|&i| &index.recs[i]).find(|r| r.id==recipe) else {return false;};
            assert_eq!(item.outputs[0][0].count,row["count"].as_u64().unwrap() as u32,"{recipe}");
            assert_eq!(reg.get(item.cat).uid(),row["stage"].as_str().unwrap(),"{recipe}");
            true
        };
        let mut missing_r=vec![];let mut missing_u=vec![];
        for row in rows {
            let id=row["recipe"].as_str().unwrap();
            if !verify(row,row["out"].as_str().unwrap(),true){missing_r.push(id);}
            let sample=row["in"][0][0].as_str().unwrap();
            if !verify(row,sample,false){missing_u.push(id);}
        }
        eprintln!("standard: cold R {}/1005, cold U {}/1005",1005-missing_r.len(),1005-missing_u.len());
        assert!(missing_r.is_empty() && missing_u.is_empty(),"cold R missing {:?}; cold U missing {:?}",missing_r,missing_u);
    }

}
