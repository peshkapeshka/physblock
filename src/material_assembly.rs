//! Create 6.0.10 (MIT): CreateSequencedAssemblyRecipeGen, SequencedAssemblyRecipe
//! (appliesTo, getNextRecipe, advance, rollResult, addToTooltip) and its serializer.
//! The three original recipes are data; pack replacements use their registered IDs.
use std::sync::{Arc, Mutex};

use mod_api::{ClientHost, Host, Identifier, Ingredient, ItemKey, ItemStack, Recipe, Tag, Text};
use mod_api::serde_json::Value;

use crate::{fx, package, sawing::stack_of};
use super::SEQUENCED_ASSEMBLY;

const MAX_STAGES: usize = 4096;
const MAX_POOL: usize = 256;

struct Matcher {
    value: Ingredient,
    keys: Option<Arc<[ItemKey]>>,
}
impl Matcher {
    fn parse(host: &dyn Host, json: &Value) -> Option<Self> {
        let value = host.recipe_ingredient(&json.to_string()).ok()??;
        let keys = value.item_keys(host).ok();
        Some(Self { value, keys })
    }

    fn test(&self, host: &dyn Host, stack: &ItemStack) -> bool {
        match &self.keys {
            Some(keys) => keys.contains(&stack.item()),
            None => self.value.test(host, stack),
        }
    }

    fn sample(&self, host: &dyn Host) -> Option<ItemStack> {
        self.value.order.iter().find_map(|id| stack_of(host, id, 1))
    }
}

#[derive(Clone)]
enum Step {
    Apply(Arc<Matcher>),
    Fill(String, u32),
    Press,
    /// `processing_time`; по умолчанию 0.
    Cut(f32),
}
struct Sequence {
    id: String,
    start: Matcher,
    intermediate: ItemStack,
    steps: Vec<Step>,
    total: usize,
    pool: Vec<(ItemStack, f32)>,
    weight: f32,
}
impl Sequence {
    fn parse(host: &dyn Host, recipe: &Recipe) -> Option<Self> {
        let json = &recipe.json;
        let start = Matcher::parse(host, json.get("ingredient")?)?;
        let intermediate = result(host, json.get("transitional_item")?)?;
        let raw_steps = json.get("sequence")?.as_array()?;
        let loops = match json.get("loops") {
            Some(value) => usize::try_from(value.as_u64()?).ok()?,
            None => 1,
        };
        let total = raw_steps.len().checked_mul(loops)?;
        if !(1..=MAX_STAGES).contains(&total) {
            return None;
        }

        let mut steps = Vec::with_capacity(raw_steps.len());
        for raw in raw_steps {
            let inputs = raw.get("ingredients")?.as_array()?;
            let [output] = raw.get("results")?.as_array()?.as_slice() else {
                return None;
            };
            // The inner input and output describe the intermediate; runtime
            // replaces the inner output with the next stage or weighted result.
            if output.get("id")?.as_str()? != intermediate.item().id(host) ||
                !Matcher::parse(host, inputs.first()?)?.test(host, &intermediate) {
                return None;
            }
            steps.push(match (raw.get("type")?.as_str()?, inputs.as_slice()) {
                ("create:deploying", [_, held]) => Step::Apply(Arc::new(Matcher::parse(host, held)?)),
                ("create:pressing", [_]) => Step::Press,
                ("create:cutting", [_]) => Step::Cut(raw.get("processing_time").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32),
                ("create:filling", [_, fluid]) => {
                    let id = fluid.get("fluid")?.as_str()?;
                    let amount = u32::try_from(fluid.get("amount")?.as_u64()?).ok()?;
                    if amount == 0 || fluid.as_object()?.len() != 2 {
                        return None;
                    }
                    host.fluid_key(id)?;
                    Step::Fill(id.to_owned(), amount)
                }
                _ => return None,
            });
        }

        let results = json.get("results")?.as_array()?;
        if !(1..=MAX_POOL).contains(&results.len()) {
            return None;
        }
        let mut weight = 0.;
        let mut pool = Vec::with_capacity(results.len());
        for raw in results {
            let mut entry = raw.as_object()?.clone();
            let next_weight = match entry.remove("chance") {
                Some(n) => n.as_f64()? as f32,
                None => 1.,
            };
            if !next_weight.is_finite() || next_weight <= 0. {
                return None;
            }
            weight += next_weight;
            pool.push((result(host, &Value::Object(entry))?, next_weight));
        }
        if !weight.is_finite() {
            return None;
        }
        Some(Self { id: recipe.id.clone(), start, intermediate, steps, total, pool, weight })
    }
}

// Keep JEI's description downstream of the same validation, tag resolution
// and weight accumulation that runtime Stage::advance uses.
#[cfg(any(test, feature = "jei"))]
pub(crate) enum DisplayStep {
    Deploy(Ingredient),
    Fill(String, u32),
    Press,
    Cut,
}

#[cfg(any(test, feature = "jei"))]
pub(crate) struct DisplayRecipe {
    pub start: Ingredient,
    pub intermediate: ItemStack,
    pub steps: Vec<DisplayStep>,
    pub loops: usize,
    pub pool: Vec<(ItemStack, f32)>,
    pub total_weight: f32,
}

#[cfg(any(test, feature = "jei"))]
pub(crate) fn display_recipe(host: &dyn Host, recipe: &Recipe) -> Option<DisplayRecipe> {
    if recipe.kind != SEQUENCED_ASSEMBLY {
        return None;
    }
    let r = Sequence::parse(host, recipe)?;
    let loops = r.total / r.steps.len();
    Some(DisplayRecipe {
        start: r.start.value,
        intermediate: r.intermediate,
        steps: r.steps.into_iter().map(|step| match step {
            Step::Apply(matcher) => DisplayStep::Deploy(matcher.value.clone()),
            Step::Fill(id, amount) => DisplayStep::Fill(id, amount),
            Step::Press => DisplayStep::Press,
            Step::Cut(_) => DisplayStep::Cut,
        }).collect(),
        loops,
        pool: r.pool,
        total_weight: r.weight,
    })
}

fn result(host: &dyn Host, value: &Value) -> Option<ItemStack> {
    host.recipe_result(&value.to_string()).ok().flatten()
}

type Sequences = Arc<[Arc<Sequence>]>;
static SERVER: Mutex<Option<Sequences>> = Mutex::new(None);
static CLIENT: Mutex<Option<Sequences>> = Mutex::new(None);

pub(crate) fn invalidate(client: bool) {
    let cache = if client { &CLIENT } else { &SERVER };
    *cache.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = None;
}

fn sequences(host: &dyn Host, client: bool) -> Sequences {
    let cache = if client { &CLIENT } else { &SERVER };
    let mut cached = cache.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    cached.get_or_insert_with(|| host.recipes_of_type(SEQUENCED_ASSEMBLY).iter()
        .filter_map(|recipe| Sequence::parse(host, recipe).map(Arc::new)).collect()).clone()
}

pub(crate) struct Stage(Arc<Sequence>, usize);
impl Stage {
    fn step(&self) -> &Step {
        &self.0.steps[self.1 % self.0.steps.len()]
    }

    fn advance(self) -> Option<ItemStack> {
        let (recipe, step) = (self.0, self.1 + 1);
        if step == recipe.total {
            // Create rolls a single weighted result, not independent chances.
            let roll = fx::rand() as f32 * recipe.weight;
            let index = choose(recipe.pool.iter().map(|(_, w)| *w), roll)
                .unwrap_or(recipe.pool.len() - 1);
            return Some(recipe.pool[index].0.clone());
        }
        let mut out = recipe.intermediate.clone();
        out.set_count(1).ok()?;
        let value = Tag::compound([
            ("id", Tag::String(recipe.id.as_str().into())),
            ("step", Tag::Int(step as i32)),
            ("progress", Tag::Float((step as f32 / recipe.total as f32).to_bits())),
        ]);
        package::set_component(&mut out, SEQUENCED_ASSEMBLY, Some(value));
        Some(out)
    }
}

fn choose(pool: impl IntoIterator<Item = f32>, mut roll: f32) -> Option<usize> {
    pool.into_iter().position(|weight| {
        roll -= weight;
        roll < 0.
    })
}

fn stage(host: &dyn Host, input: &ItemStack, client: bool, accepts: impl Fn(&Step) -> bool) -> Option<Stage> {
    let saved = package::own(input, SEQUENCED_ASSEMBLY);
    let saved = match saved {
        Some(Tag::Compound(c)) => {
            let Tag::String(id) = c.get(&"id".into())? else { return None };
            let Tag::Int(step) = c.get(&"step".into())? else { return None };
            Some((id.to_string_lossy(), usize::try_from(*step).ok()?))
        }
        None => None,
        Some(_) => return None,
    };
    let all = sequences(host, client);
    for recipe in all.iter() {
        let step = match &saved {
            Some((id, step)) if input.item() == recipe.intermediate.item() && *id == recipe.id => *step,
            None if recipe.start.test(host, input) => 0,
            _ => continue,
        };
        if step >= recipe.total {
            continue;
        }
        let stage = Stage(recipe.clone(), step);
        if accepts(stage.step()) {
            return Some(stage);
        }
    }
    None
}

pub(crate) fn deploy(host: &dyn Host, input: &ItemStack, held: &ItemStack) -> Option<Stage> {
    stage(host, input, false, |step| matches!(step, Step::Apply(ing) if ing.test(host, held)))
}

pub(crate) fn apply_deploy(_host: &dyn Host, stage: Stage) -> Option<ItemStack> {
    stage.advance()
}

fn press_stage(host: &dyn Host, input: &ItemStack) -> Option<Stage> {
    stage(host, input, false, |step| matches!(step, Step::Press))
}

pub(crate) fn can_press(host: &dyn Host, input: &ItemStack) -> bool {
    press_stage(host, input).is_some()
}

pub(crate) fn press(host: &dyn Host, input: &ItemStack) -> Option<ItemStack> {
    press_stage(host, input)?.advance()
}

/// Шаг распила для `SawBlockEntity.getRecipes`: предмет для фильтра (`getResultItem`) и время.
pub(crate) fn cutting(host: &dyn Host, input: &ItemStack) -> Option<(ItemStack, f32)> {
    let stage = stage(host, input, false, |step| matches!(step, Step::Cut(_)))?;
    let Step::Cut(time) = stage.step() else { return None };
    Some((stage.0.intermediate.clone(), *time))
}

pub(crate) fn cut(host: &dyn Host, input: &ItemStack) -> Option<ItemStack> {
    stage(host, input, false, |step| matches!(step, Step::Cut(_)))?.advance()
}

pub(crate) fn can_fill(host: &dyn Host, input: &ItemStack) -> bool {
    stage(host, input, false, |step| matches!(step, Step::Fill(_, _))).is_some()
}

pub(crate) fn fill(host: &dyn Host, input: &ItemStack, fluid: &str) -> Option<(ItemStack, u32)> {
    let stage = stage(host, input, false, |step| matches!(step, Step::Fill(f, _) if host.fluid_is_same(f, fluid)))?;
    let Step::Fill(_, cost) = stage.step() else { return None };
    let cost = *cost;
    Some((stage.advance()?, cost))
}

pub(super) fn tooltip(h: &dyn ClientHost, e: &mut mod_api::TooltipEvent<'_>) {
    let Some(Stage(r, step)) = stage(h, e.stack, true, |_| true) else { return };
    if step == 0 { return }
    let mut line = |text: Text, color| e.lines.push((text.with_style(package::color(color)), 0));
    line(Text::literal(""), "gray");
    line(Text::translate("create.recipe.sequenced_assembly", vec![]), "gray");
    line(Text::translate("create.recipe.assembly.progress", vec![
        Text::literal(step.to_string()), Text::literal(r.total.to_string())]), "dark_gray");
    for (j, index) in (step..r.total).take(r.steps.len()).enumerate() {
        let text = match &r.steps[index % r.steps.len()] {
            Step::Press => Text::translate("create.recipe.assembly.pressing", vec![]),
            Step::Cut(_) => Text::translate("create.recipe.assembly.cutting", vec![]),
            Step::Fill(id, _) => {
                let Ok(id) = Identifier::parse(id) else { continue };
                let name = format!("block.{}.{}", id.namespace(), id.path().replace('/', "."));
                Text::translate("create.recipe.assembly.spout_filling_fluid", vec![Text::translate(name, vec![])])
            }
            Step::Apply(ingredient) => {
                let name = ingredient.sample(h).map(|s| h.hover_name(&s)).unwrap_or_else(|| "Invalid".into());
                Text::translate("create.recipe.assembly.deploying_item", vec![Text::literal(name)])
            }
        };
        if j == 0 { line(Text::translate("create.recipe.assembly.next", vec![text]), "aqua"); }
        else { line(Text::literal("-> ").append(text), "dark_aqua"); }
    }
}

#[cfg(test)]
pub(crate) fn fixture_sequence_serial() -> std::sync::MutexGuard<'static, ()> {
    static SERIAL: Mutex<()> = Mutex::new(());
    SERIAL.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    use mod_api::prelude::{BlockStatesHost, ItemsHost, KeysBackend, RecipesBackend, RecipesHost, TagsHost};
    use mod_api::testing::FakeHost;
    use mod_api::{Backend, BackendRef, FluidKey, IngredientKeysError, RecipeJsonError};

    const PRECISION: &str = include_str!("../data/create/recipe/sequenced_assembly/precision_mechanism.json");
    const TRACK: &str = include_str!("../data/create/recipe/sequenced_assembly/track.json");
    const STURDY: &str = include_str!("../data/create/recipe/sequenced_assembly/sturdy_sheet.json");
    struct Recipes { fake: FakeHost, files: Arc<[Recipe]> }

    impl Host for Recipes {
        fn backend(&self) -> Option<BackendRef<'_>> { Some(mod_api::__private::parts_installation::backend_ref(self)) }
    }
    impl Backend for Recipes {}
    mod_api::impl_host_areas!(Recipes, except(recipes, items, block_states, tags));
    mod_api::impl_backend_areas!(Recipes, except(recipes, keys));
    impl ItemsHost for Recipes {
        fn item_key(&self, id: &Identifier) -> Option<ItemKey> { self.fake.item_key(id) }
    }
    impl BlockStatesHost for Recipes {
        fn fluid_key(&self, id: &str) -> Option<FluidKey> { self.fake.fluid_key(id) }
    }
    impl TagsHost for Recipes {
        fn fluid_is_same(&self, a: &str, b: &str) -> bool { a == b }
    }
    impl KeysBackend for Recipes {
        fn item_key_id(&self, key: ItemKey) -> String { key.id(&self.fake) }
    }
    impl RecipesBackend for Recipes {
        fn recipe_ingredient_item_keys(&self, i: &Ingredient) -> Result<Arc<[ItemKey]>, IngredientKeysError> {
            Ok(i.order.iter().filter_map(|id| self.item_key(&Identifier::parse(id).unwrap())).collect())
        }
    }
    impl RecipesHost for Recipes {
        fn recipes_of_type(&self, kind: &str) -> Arc<[Recipe]> {
            if kind == SEQUENCED_ASSEMBLY { self.files.clone() } else { Arc::default() }
        }
        fn recipe_result(&self, json: &str) -> Result<Option<ItemStack>, RecipeJsonError> {
            let v: Value = mod_api::serde_json::from_str(json).map_err(|_| RecipeJsonError::InvalidJson)?;
            let id = v["id"].as_str().unwrap_or("");
            Ok(stack_of(self, id, v["count"].as_u64().unwrap_or(1) as u32))
        }
        fn recipe_ingredient(&self, json: &str) -> Result<Option<Ingredient>, RecipeJsonError> {
            let v: Value = mod_api::serde_json::from_str(json).map_err(|_| RecipeJsonError::InvalidJson)?;
            let members = v.as_array().map(Vec::as_slice).unwrap_or(std::slice::from_ref(&v));
            let Some(members) = members.iter().map(|m| Some(match m.as_str()? {
                "#c:nuggets/iron" => "example:iron_nugget",
                "#c:nuggets/zinc" => "create:zinc_nugget",
                "#c:dusts/obsidian" => "create:powdered_obsidian",
                "#create:sleepers" => "minecraft:stone_slab",
                "#c:plates/gold" => "create:golden_sheet",
                m => m,
            }.to_owned())).collect::<Option<Vec<_>>>() else { return Ok(None) };
            Ok(Some(Ingredient::of(members)))
        }
    }

    fn read(path: &str, text: &str) -> Recipe {
        Recipe::new(format!("create:sequenced_assembly/{path}"), SEQUENCED_ASSEMBLY,
            Arc::new(mod_api::serde_json::from_str(text).unwrap()))
    }

    fn recipes() -> Recipes {
        let mut fake = FakeHost::new();
        fake.registries.resolve_items([
            "create:incomplete_precision_mechanism", "create:unprocessed_obsidian_sheet",
            "create:incomplete_track", "create:precision_mechanism", "create:golden_sheet",
            "create:andesite_alloy", "create:cogwheel", "create:large_cogwheel", "minecraft:gold_nugget",
            "create:shaft", "create:crushed_raw_gold", "minecraft:iron_ingot", "minecraft:clock",
            "create:sturdy_sheet", "create:track", "example:iron_nugget", "create:zinc_nugget",
            "create:powdered_obsidian", "minecraft:stone_slab",
        ].map(|id| Identifier::parse(id).unwrap())).unwrap();
        fake.registries.resolve_fluids(["minecraft:lava"]).unwrap();
        Recipes { fake, files: [read("precision_mechanism", PRECISION), read("track", TRACK), read("sturdy_sheet", STURDY)].into() }
    }

    // One test for global cache lifecycle; other tests parse isolated documents directly.
    #[test]
    fn original_fluid_and_alternative_nuggets_advance_and_reload_removes_the_recipe() {
        let _serial = fixture_sequence_serial();
        let mut h = recipes();
        invalidate(false);
        let stone_slab = stack_of(&h, "minecraft:stone_slab", 1).unwrap();
        let zinc = stack_of(&h, "create:zinc_nugget", 1).unwrap();
        let iron = stack_of(&h, "example:iron_nugget", 1).unwrap();
        let golden = stack_of(&h, "create:golden_sheet", 1).unwrap();
        assert!(deploy(&h, &stone_slab, &golden).is_none());
        let stage = deploy(&h, &stone_slab, &zinc).unwrap();
        let intermediate = stage.advance().unwrap();
        assert_eq!(intermediate.item().id(&h), "create:incomplete_track");
        assert_eq!(stage_data(&intermediate), (1, 1. / 3.));
        assert!(press(&h, &intermediate).is_none());
        let intermediate = deploy(&h, &intermediate, &iron).unwrap().advance().unwrap();
        assert_eq!(stage_data(&intermediate), (2, 2. / 3.));
        assert_eq!(press(&h, &intermediate).unwrap().item().id(&h), "create:track");

        let powder = stack_of(&h, "create:powdered_obsidian", 1).unwrap();
        assert!(can_fill(&h, &powder));
        assert!(fill(&h, &powder, "minecraft:water").is_none());
        let (half, amount) = fill(&h, &powder, "minecraft:lava").unwrap();
        assert_eq!(amount, 500);
        assert_eq!(half.item().id(&h), "create:unprocessed_obsidian_sheet");
        let almost = press(&h, &half).unwrap();
        assert_eq!(stage_data(&almost), (2, 2. / 3.));
        h.files = Arc::from([]);
        invalidate(false);
        assert!(press(&h, &almost).is_none());
        assert!(!can_fill(&h, &powder));
        invalidate(false);
    }

    fn stage_data(stack: &ItemStack) -> (i32, f32) {
        let Tag::Compound(c) = package::own(stack, SEQUENCED_ASSEMBLY).unwrap() else { panic!() };
        let Tag::Int(step) = c[&"step".into()] else { panic!() };
        let Tag::Float(fraction) = c[&"progress".into()] else { panic!() };
        (step, f32::from_bits(fraction))
    }

    #[test]
    fn weighted_precision_output_full_original_pool_and_strict_malformed_refusal() {
        let h = recipes();
        let recipe = Sequence::parse(&h, &h.files[0]).unwrap();
        assert_eq!(recipe.total, 15);
        assert_eq!(recipe.weight, 150.);
        let weights: Vec<_> = recipe.pool.iter().map(|p| p.1).collect();
        assert_eq!(weights, [120., 8., 8., 5., 3., 2., 2., 1., 1.]);
        let mut n = 0.;
        for (i, w) in weights.iter().enumerate() {
            assert_eq!(choose(weights.iter().copied(), n), Some(i));
            n += w;
            assert_eq!(choose(weights.iter().copied(), n - 0.5), Some(i));
        }
        assert_eq!(choose(weights.iter().copied(), n), None);
        let mut invalid = h.files[0].clone();
        Arc::make_mut(&mut invalid.json)["loops"] = Value::from(u64::MAX);
        assert!(Sequence::parse(&h, &invalid).is_none());
        let mut invalid = h.files[0].clone();
        Arc::make_mut(&mut invalid.json)["results"][0]["id"] = Value::from("create:no_such_item");
        assert!(Sequence::parse(&h, &invalid).is_none());
    }
}
