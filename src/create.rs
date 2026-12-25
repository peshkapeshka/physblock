//! Create 6.0.10-280 `compat/jei` (CreateJEI, `category/*`, MIT): the categories in its order,
//! what each page shows and its tooltips. No bundled assets: the enabled Create pack owns its
//! textures and models. Only the live Horizon recipe tables are read.

use crate::{
    index::{Builder, Disp, Rec},
    recipes::{Category, Layout, Registry, Shape},
};
use mod_api::{ClientHost, DrawContext, Identifier, Recipe, Text, serde_json::Value};

pub(crate) mod derived;
mod machine_layout;
mod machine_scene;
mod potion_palette;
pub(crate) fn resources_reloaded() {
    machine_scene::clear();
}

const SEQUENCE: &str = "create:sequenced_assembly";
pub(super) const TYPES: &[&str] = &[
    SEQUENCE, "create:pressing", "create:milling", "create:crushing",
    "create:splashing", "create:haunting", "create:mixing", "create:compacting", "create:cutting",
    "create:sandpaper_polishing", "create:item_application", "create:deploying",
    "create:filling", "create:emptying", "create:mechanical_crafting",
];
pub(super) fn is_type(id: &str) -> bool {
    TYPES.contains(&id)
}

/// A category as `CreateJEI.loadCategories` builds it.
struct Page {
    uid: &'static str,
    title: &'static str,
    icon: [&'static str; 2],
    catalysts: &'static [&'static str],
}
const fn page(uid: &'static str, title: &'static str, icon: [&'static str; 2], catalysts: &'static [&'static str]) -> Page {
    Page { uid, title, icon, catalysts }
}
const PRESS: &str = "create:mechanical_press";
const MIXER: &str = "create:mechanical_mixer";
const SAW: &str = "create:mechanical_saw";
const BASIN: &str = "create:basin";
const PROPELLER: &str = "create:propeller";
const CRAFTER: &str = "create:mechanical_crafter";
const FAN: &[&str] = &["create:encased_fan"];
static PAGES: &[Page] = &[
    page("create:milling", "create.recipe.milling", ["create:millstone", "create:wheat_flour"], &["create:millstone"]),
    page("create:crushing", "create.recipe.crushing", ["create:crushing_wheel", "create:crushed_raw_gold"], &["create:crushing_wheel"]),
    page("create:pressing", "create.recipe.pressing", [PRESS, "create:iron_sheet"], &[PRESS]),
    page("create:splashing", "create.recipe.fan_washing", [PROPELLER, "minecraft:water_bucket"], FAN),
    page("create:fan_smoking", "create.recipe.fan_smoking", [PROPELLER, "minecraft:campfire"], FAN),
    page("create:fan_blasting", "create.recipe.fan_blasting", [PROPELLER, "minecraft:lava_bucket"], FAN),
    page("create:haunting", "create.recipe.fan_haunting", [PROPELLER, "minecraft:soul_campfire"], FAN),
    page("create:mixing", "create.recipe.mixing", [MIXER, BASIN], &[MIXER, BASIN]),
    page("create:automatic_shapeless", "create.recipe.automatic_shapeless", [MIXER, "minecraft:crafting_table"], &[MIXER, BASIN]),
    page("create:automatic_brewing", "create.recipe.automatic_brewing", [MIXER, "minecraft:brewing_stand"], &[MIXER, BASIN]),
    page("create:compacting", "create.recipe.packing", [PRESS, BASIN], &[PRESS, BASIN]),
    page("create:automatic_packing", "create.recipe.automatic_packing", [PRESS, "minecraft:crafting_table"], &[PRESS, BASIN]),
    page("create:cutting", "create.recipe.sawing", [SAW, "minecraft:oak_log"], &[SAW]),
    page("create:block_cutting", "create.recipe.block_cutting", [SAW, "minecraft:stone_brick_stairs"], &[SAW]),
    page("create:sandpaper_polishing", "create.recipe.sandpaper_polishing", ["create:sand_paper", ""], &["create:sand_paper", "create:red_sand_paper"]),
    page("create:item_application", "create.recipe.item_application", ["create:brass_hand", ""], &[]),
    page("create:deploying", "create.recipe.deploying", ["create:deployer", ""], &["create:deployer", "create:depot", "create:belt_connector"]),
    page("create:filling", "create.recipe.spout_filling", ["create:spout", "minecraft:water_bucket"], &["create:spout"]),
    page("create:emptying", "create.recipe.draining", ["create:item_drain", "minecraft:water_bucket"], &["create:item_drain"]),
    page("create:automatic_shaped", "create.recipe.automatic_shaped", [CRAFTER, ""], &[CRAFTER]),
    page("create:mechanical_crafting", "create.recipe.mechanical_crafting", [CRAFTER, ""], &[CRAFTER]),
    page(SEQUENCE, "create.recipe.sequenced_assembly", ["create:precision_mechanism", ""], &[]),
    page("create:mystery_conversion", "create.recipe.mystery_conversion", ["create:peculiar_bell", ""], &[]),
];
pub(super) fn register(r: &mut Registry) {
    for p in PAGES {
        r.register(Box::new(p));
    }
}
impl Category for &'static Page {
    fn uid(&self) -> &'static str {
        self.uid
    }
    fn title_key(&self) -> &'static str {
        self.title
    }
    fn icon(&self) -> &'static str {
        self.icon[0]
    }
    fn small_icon(&self) -> Option<&'static str> {
        Some(self.icon[1]).filter(|i| !i.is_empty())
    }
    fn catalysts(&self) -> &'static [&'static str] {
        self.catalysts
    }
    fn catalyst_name(&self) -> Option<&'static str> {
        // `ProcessingViaFanCategory.getFan`.
        Some(match self.uid {
            "create:splashing" => "create.recipe.fan_washing.fan",
            "create:fan_smoking" => "create.recipe.fan_smoking.fan",
            "create:fan_blasting" => "create.recipe.fan_blasting.fan",
            "create:haunting" => "create.recipe.fan_haunting.fan",
            _ => return None,
        })
    }
    fn size(&self) -> (f32, f32) {
        machine_layout::size(self.uid)
    }
    fn layout(&self, shape: &Shape) -> Layout {
        shape.create.as_ref().and_then(|v| machine_layout::layout(v, self.uid, shape)).unwrap_or_default()
    }
}

/// The still fluids the game has.
fn fluid_ids(host: &dyn ClientHost) -> Vec<String> {
    let ids = host.registry_entries("minecraft:fluid").unwrap_or_default();
    ids.iter().map(|i| i.to_string()).filter(|i| !i.contains(":flowing_") && !i.ends_with("_flowing") && i != "minecraft:empty").collect()
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Fluid {
    /// Empty when the tag it was asked by holds nothing.
    id: String,
    amount: u32,
    components: Option<Value>,
}
/// What names a fluid where items have their id (the list, lookups, bookmarks).
pub(crate) const FLUID: &str = "fluid:";
impl Fluid {
    /// `PotionFluidSubtypeInterpreter`: a potion apart from the others by its contents and bottle.
    pub(crate) fn uid(&self) -> String {
        match self.potion() {
            Some(p) => format!("{FLUID}{}{{{p},{}}}", self.id, self.bottle()),
            None => format!("{FLUID}{}", self.id),
        }
    }
    pub(crate) fn from_uid(uid: &str) -> Option<Self> {
        let rest = uid.strip_prefix(FLUID)?;
        let Some((id, sub)) = rest.split_once('{') else { return Some(Self::plain(rest)) };
        let (potion, bottle) = sub.strip_suffix('}')?.split_once(',')?;
        let bottle = match bottle {
            "splash_potion" => "splash",
            "lingering_potion" => "lingering",
            _ => "regular",
        };
        Some(Self { id: id.into(), ..derived::potion_fluid(bottle, potion, false) })
    }
    pub(crate) fn id(&self) -> &str {
        &self.id
    }
    /// The slot or list entry showing it. The key is only a stand-in (a bucket).
    pub(crate) fn disp(&self, host: &dyn mod_api::Host) -> Option<Disp> {
        let key = Identifier::parse("minecraft:bucket").ok().and_then(|i| host.item_key(&i))?;
        (!self.id.is_empty()).then(|| Disp { key, stack: None, count: 1, sub: Some(self.uid()) })
    }
    pub(crate) fn draw(&self, draw: &mut dyn DrawContext, at: [f32; 2]) {
        let Some((sprite, tint)) = self.look() else { return };
        if !draw.sprite(&sprite, [0., 0., 16., 16.], [at[0], at[1], 16., 16.], Some(tint)) {
            draw.fluid(&self.id, at, 16.);
        }
    }
    fn plain(id: &str) -> Self {
        Self { id: id.into(), amount: 1000, components: None }
    }
    fn parse(host: &dyn ClientHost, v: &Value, result: bool) -> Option<Self> {
        let amount = u32::try_from(v.get("amount")?.as_u64()?).ok().filter(|a| *a > 0)?;
        let id = v.get(if result { "id" } else { "fluid" }).and_then(Value::as_str);
        let id = match id {
            Some(id) => id.to_string(),
            None => {
                let tag = v.get("fluid_tag").or_else(|| v.get("tag")).and_then(Value::as_str)?;
                fluid_ids(host).into_iter().find(|f| host.fluid_in_tag(f, tag) == Some(true)).unwrap_or_default()
            }
        };
        Some(Self { id, amount, components: v.get("components").cloned() })
    }
    fn potion(&self) -> Option<&str> {
        self.components.as_ref()?.pointer("/minecraft:potion_contents/potion")?.as_str()
    }
    fn bottle(&self) -> &'static str {
        match self.components.as_ref().and_then(|c| c.get("create:potion_fluid_bottle_type")).and_then(Value::as_str) {
            Some("splash") => "splash_potion",
            Some("lingering") => "lingering_potion",
            _ => "potion",
        }
    }
    /// The sprite it is drawn with and its colour.
    fn look(&self) -> Option<(String, u32)> {
        Some(match self.id.as_str() {
            "" => return None,
            "minecraft:water" => ("block/water_still".into(), 0xFF3F_76E4),
            "minecraft:lava" => ("block/lava_still".into(), 0xFFFF_FFFF),
            "create:potion" => ("create:fluid/potion_still".into(), 0xFF00_0000 | self.potion().map_or(0x38_5DC6, potion_color)),
            id => (format!("{}_still", id.replacen(':', ":fluid/", 1)), 0xFFFF_FFFF),
        })
    }
    pub(crate) fn name(&self, host: &dyn ClientHost) -> String {
        if let Some(p) = self.potion() {
            // `PotionFluidType.getDescriptionId`: the bottle's own name for it.
            let p = p.split_once(':').map_or(p, |(_, p)| p);
            let base = p.strip_prefix("long_").or_else(|| p.strip_prefix("strong_")).unwrap_or(p);
            if let Some(n) = host.translate(&format!("item.minecraft.{}.effect.{base}", self.bottle())) {
                return n;
            }
        }
        host.fluid_name(&self.id)
    }
    /// JEI's fluid tooltip, with the potion's lines after the name (`addPotionTooltip`).
    pub(crate) fn tooltip(&self, host: &dyn ClientHost, amount: bool) -> Vec<Text> {
        let mut tip = vec![Text::literal(self.name(host))];
        if let Some(p) = self.potion()
            && let Some(s) = host.item_from_snbt(&crate::subtypes::stack_snbt("minecraft:potion", &crate::subtypes::potion(p), 1))
        {
            let mut lines = crate::item_tooltip_lines(host, &Disp { key: s.item(), stack: Some(s), count: 1, sub: None }, &[]);
            if host.setting_bool("nombre_mod").unwrap_or(true) {
                lines.pop();
            }
            tip.extend(lines.into_iter().skip(1));
        }
        if amount {
            tip.push(crate::styled(format!("{} mB", self.amount), "gray", false));
        }
        if host.setting_bool("nombre_mod").unwrap_or(true) {
            let ns = self.id.split(':').next().unwrap_or("");
            tip.push(crate::styled(if ns == "create" { "Create".into() } else if ns == "minecraft" { "Minecraft".into() } else { ns.to_string() }, "blue", true));
        }
        tip
    }
}
/// JEI's fluid list (every still fluid) and `CreateJEI.registerExtraIngredients`: the regular
/// bottle of each potion, once per set of effects.
pub(crate) fn listed_fluids(host: &dyn ClientHost, potions: &[String]) -> Vec<Fluid> {
    let mut out: Vec<Fluid> = fluid_ids(host).iter().map(|id| Fluid::plain(id)).collect();
    if host.fluid_key("create:potion").is_some() {
        out.extend(distinct_potions(potions).into_iter().map(|p| derived::potion_fluid("regular", p, false)));
    }
    out
}
/// A potion's long and strong kinds have its effects: only the first of them stays.
fn distinct_potions(potions: &[String]) -> Vec<&str> {
    let mut seen = std::collections::HashSet::new();
    potions
        .iter()
        .map(String::as_str)
        .filter(|p| {
            let (ns, path) = p.split_once(':').unwrap_or(("minecraft", p));
            let base = path.strip_prefix("long_").or_else(|| path.strip_prefix("strong_")).unwrap_or(path);
            seen.insert((ns, base))
        })
        .collect()
}
/// `PotionContents.getColorOptional`: its effects' colours, each weighed by its level.
fn potion_color(id: &str) -> u32 {
    let list = potion_palette::potion_colors(id).unwrap_or(&[]);
    let total: u32 = list.iter().map(|(_, n)| n).sum();
    if total == 0 {
        return 0x38_5DC6;
    }
    let ch = |s: u32| list.iter().map(|(c, n)| (c >> s & 255) * n).sum::<u32>() / total << s;
    ch(16) | ch(8) | ch(0)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Op { Deploy, Press, Cut, Fill }
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Stage { op: Op, input: Option<usize>, fluid: Option<Fluid> }
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct View {
    stages: Vec<Stage>,
    loops: u32,
    probabilities: Vec<f32>,
    fluids_in: Vec<Fluid>,
    fluids_out: Vec<Fluid>,
    cols: usize,
    heat: Option<String>,
    tool_kept: bool,
}
impl View {
    /// The number of result `i`'s "% Chance" line, when it isn't certain.
    pub(crate) fn chance(&self, i: usize) -> Option<String> {
        let c = self.probabilities.get(i).copied().filter(|c| *c != 1.)?;
        Some(if self.stages.is_empty() {
            // `addStochasticTooltip`.
            if c < 0.01 { "<1".into() } else { ((c * 100.) as i32).to_string() }
        } else {
            step_chance(c)
        })
    }
    /// The fluids it takes (its steps' too) or makes.
    pub(crate) fn fluids(&self, made: bool) -> Vec<&Fluid> {
        if made {
            return self.fluids_out.iter().collect();
        }
        self.fluids_in.iter().chain(self.stages.iter().filter_map(|s| s.fluid.as_ref())).collect()
    }
    /// Inputs that are only shown: the blaze cake of a superheated recipe.
    pub(crate) fn shown_only(&self) -> usize {
        usize::from(self.heat.as_deref() == Some("superheated"))
    }
    /// Whether input `i` is the held item the recipe keeps.
    pub(crate) fn kept(&self, i: usize) -> bool {
        self.tool_kept && i == 1
    }
}
/// `SequencedAssemblyCategory.chanceComponent`.
fn step_chance(c: f32) -> String {
    if c < 0.01 {
        "<1".into()
    } else if c > 0.99 {
        ">99".into()
    } else {
        (c * 100.).round().to_string()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Graphic {
    /// A part of `create:gui/jei/widgets`.
    Widget([f32; 4]),
    Scene(machine_scene::Machine, f32),
    /// A fluid's slot.
    Fluid(Fluid),
    Words(&'static str, u32),
    /// An item only shown.
    Item(&'static str),
    /// The sandpaper with the item it polishes.
    Polishing,
    /// The first input as a block.
    AppliedBlock,
    /// How many crafters the recipe takes.
    CellCount,
    Repeat(u32, bool),
    Junk(f32),
    /// A step's numeral and tooltip.
    Step(Op, usize, Option<Fluid>, Option<usize>),
}

fn roman(n: usize) -> String {
    let mut n = n;
    let mut out = String::new();
    for (v, s) in [(10, "X"), (9, "IX"), (5, "V"), (4, "IV"), (1, "I")] {
        while n >= v {
            out.push_str(s);
            n -= v;
        }
    }
    out
}

pub(super) fn draw(host: &dyn ClientHost, draw: &mut dyn DrawContext, g: &Graphic, [x, y]: [f32; 2], mouse: [f32; 2], millis: u64, rec: Option<&Rec>) -> Option<Vec<Text>> {
    let over = |x0: f32, y0: f32, x1: f32, y1: f32| x0 <= mouse[0] && mouse[0] < x1 && y0 <= mouse[1] && mouse[1] < y1;
    let widget = "create:gui/jei/widgets";
    let shown = |i: usize| rec.and_then(|r| r.inputs.get(i)).filter(|a| !a.is_empty()).map(|a| &a[crate::recipes::cycle_index(a.len(), millis)]);
    let key = |id: &str| Identifier::parse(id).ok().and_then(|id| host.item_key(&id));
    match g {
        Graphic::Widget(src) => {
            draw.sprite(widget, *src, [x, y, src[2], src[3]], None);
        }
        Graphic::Scene(machine, k) => {
            machine_scene::draw(host, draw, [x, y], *k, machine, millis);
        }
        Graphic::Fluid(f) => {
            draw.sprite(widget, [0., 0., 18., 18.], [x, y, 18., 18.], None);
            f.look()?;
            f.draw(draw, [x + 1., y + 1.]);
            if over(x, y, x + 18., y + 18.) {
                draw.fill([x + 1., y + 1., 16., 16.], crate::HOVER_FILL);
                return Some(f.tooltip(host, true));
            }
        }
        Graphic::Words(k, color) => draw.text(&crate::tr(host, k, &[]), [x, y], *color, false),
        Graphic::Item(id) => {
            let item = key(id)?;
            draw.item(item, [x, y], 16.);
            if over(x - 1., y - 1., x + 17., y + 17.) {
                draw.fill([x, y, 16., 16.], crate::HOVER_FILL);
                return Some(crate::item_tooltip_lines(host, &Disp::plain(item, 1), &[]));
            }
        }
        Graphic::Polishing => {
            if let Some(paper) = key("create:sand_paper") {
                draw.item(paper, [x, y], 32.);
            }
            // `SandPaperItemRenderer`, its JEI mode: over the paper, at three quarters.
            if let Some(d) = rec.and_then(|r| r.inputs.first()).and_then(|a| a.first()) {
                let time = 1. - (millis % 1600) as f32 / 50.;
                let bob = (time / 4. * std::f32::consts::PI).cos().abs() * 0.1 * 24.;
                draw.item(d.key, [x + 4. - bob, y + 4. - 6.4 + bob], 24.);
            }
        }
        Graphic::AppliedBlock => {
            let block = host.item_block(shown(0)?.key)?;
            let state = host.block_state_id(&block.id(host).to_string())?;
            machine_scene::draw_block(host, draw, [x, y], state);
        }
        Graphic::CellCount => {
            let n = rec.map_or(0, |r| r.inputs.iter().filter(|i| !i.is_empty()).count());
            draw.text(&n.to_string(), [x, y], 0xFFFF_FFFF, true);
        }
        Graphic::Repeat(n, sure) => {
            draw.sprite("create:gui/icons", [16., 128., 16., 16.], [x, y, 16., 16.], None);
            draw.text(&format!("x{n}"), [x + 16., y + 5.], 0xFF88_8888, false);
            let left = x - if *sure { 17. } else { 10. };
            if over(left, y - 7., left + 65., y + 17.) {
                return Some(vec![Text::literal(crate::tr(host, "create.recipe.assembly.repeat", &[n.to_string()]))]);
            }
        }
        Graphic::Junk(chance) => {
            draw.sprite(widget, [20., 156., 18., 18.], [x, y, 18., 18.], None);
            // Bold: drawn once more a pixel along.
            let left = x + 8. - ((draw.text_width("?") + 1.) / 2.).trunc();
            for dx in [0., 1.] {
                draw.text("?", [left + dx, y + 5.], 0xFFEF_EFEF, dx == 0.);
            }
            if over(x, y, x + 18., y + 18.) {
                return Some(vec![
                    Text::literal(crate::tr(host, "create.recipe.assembly.junk", &[])),
                    crate::styled(crate::tr(host, "create.recipe.processing.chance", &[step_chance(1. - chance)]), "gold", false),
                ]);
            }
        }
        Graphic::Step(op, i, fluid, input) => {
            let n = roman(i + 1);
            draw.text(&n, [x + 12. - (draw.text_width(&n) / 2.).trunc(), y + 2.], 0xFF88_8888, false);
            if over(x, y + 5., x + machine_layout::STEP as f32, y + 84.) {
                let what = match op {
                    Op::Press => crate::tr(host, "create.recipe.assembly.pressing", &[]),
                    Op::Cut => crate::tr(host, "create.recipe.assembly.cutting", &[]),
                    Op::Fill => crate::tr(host, "create.recipe.assembly.spout_filling_fluid", &[fluid.as_ref().map(|f| f.name(host)).unwrap_or_default()]),
                    Op::Deploy => {
                        let d = input.and_then(|i| rec?.inputs.get(i)?.first());
                        let name = d.and_then(|d| mod_api::ItemStack::new(d.key, 1)).map(|s| host.hover_name(&s)).unwrap_or_default();
                        crate::tr(host, "create.recipe.assembly.deploying_item", &[name])
                    }
                };
                return Some(vec![
                    Text::literal(crate::tr(host, "create.recipe.assembly.step", &[(i + 1).to_string()])),
                    crate::styled(what, "dark_green", false),
                ]);
            }
        }
    }
    None
}

fn probability(v: &Value) -> Option<f32> {
    let n = v.get("chance").map_or(Some(1.), Value::as_f64)? as f32;
    (n.is_finite() && n >= 0.).then_some(n)
}

/// `ItemHelper.condenseIngredients`: equal ingredients once, with their count.
fn condense(inputs: Vec<Vec<Disp>>) -> Vec<Vec<Disp>> {
    let mut out: Vec<(Vec<Disp>, u32)> = Vec::new();
    for i in inputs {
        match out.iter_mut().find(|(o, _)| *o == i) {
            Some((_, n)) => *n += 1,
            None => out.push((i, 1)),
        }
    }
    out.into_iter().map(|(i, n)| i.into_iter().map(|d| Disp { count: d.count * n, ..d }).collect()).collect()
}

/// A stack of our own making (`derived::stack_json`), else what the game reads.
fn ingredient(b: &mut Builder<'_>, v: &Value) -> Option<Vec<Disp>> {
    match v.get(derived::STACK) {
        Some(s) => own_stack(b, s).map(|d| vec![d]),
        None => b.resolve_custom_ingredient(v),
    }
}
fn result(b: &mut Builder<'_>, v: &Value) -> Option<Disp> {
    match v.get(derived::STACK) {
        Some(s) => own_stack(b, s),
        None => b.resolve_custom_result(v),
    }
}
fn own_stack(b: &Builder<'_>, s: &Value) -> Option<Disp> {
    let mut d = b.sub_disp(s.get("item")?.as_str()?, s.get("components")?.as_str()?, 1)?;
    if s.get("subtype").and_then(Value::as_bool) != Some(true) {
        d.sub = None;
    }
    Some(d)
}

pub(super) fn convert(b: &mut Builder<'_>, cat: usize, raw: &Recipe) -> Option<Rec> {
    if !is_type(&raw.kind) {
        return None;
    }
    let json = &raw.json;
    let mut inputs = Vec::<Vec<Disp>>::new();
    let mut tags = Vec::new();
    let mut outputs = Vec::new();
    let mut view = View { loops: 1, ..Default::default() };
    let mut add = |b: &mut Builder<'_>, v: &Value| -> Option<()> {
        inputs.push(ingredient(b, v)?);
        tags.push(v.as_str().and_then(|s| s.strip_prefix('#')).map(str::to_string));
        Some(())
    };
    if raw.kind == SEQUENCE {
        add(b, json.get("ingredient")?)?;
        let steps = json.get("sequence")?.as_array()?;
        if steps.is_empty() || steps.len() > 32 {
            return None;
        }
        view.loops = u32::try_from(json.get("loops").map_or(Some(1), Value::as_u64)?).ok()?.max(1);
        let mut idx = 0;
        for s in steps {
            let used = s.get("ingredients")?.as_array()?;
            let (op, input, fluid) = match s.get("type")?.as_str()? {
                "create:deploying" => {
                    add(b, used.get(1)?)?;
                    idx += 1;
                    (Op::Deploy, Some(idx), None)
                }
                "create:pressing" => (Op::Press, None, None),
                "create:cutting" => (Op::Cut, None, None),
                "create:filling" => (Op::Fill, None, Some(Fluid::parse(b.host, used.get(1)?, false)?)),
                _ => return None,
            };
            view.stages.push(Stage { op, input, fluid });
        }
    } else if raw.kind == "create:mechanical_crafting" {
        let pattern = json.get("pattern")?.as_array()?;
        let key = json.get("key")?;
        view.cols = pattern.first()?.as_str()?.chars().count();
        if view.cols == 0 || view.cols > 9 || pattern.len() > 9 {
            return None;
        }
        for row in pattern {
            let row = row.as_str()?;
            if row.chars().count() != view.cols {
                return None;
            }
            for c in row.chars() {
                add(b, if c == ' ' { &Value::Null } else { key.get(c.to_string())? })?;
            }
        }
    } else {
        for v in json.get("ingredients")?.as_array()?.iter().take(64) {
            if let Some(f) = Fluid::parse(b.host, v, false) {
                view.fluids_in.push(f);
            } else {
                add(b, v)?;
            }
        }
        view.heat = json.get("heat_requirement").and_then(Value::as_str).map(str::to_string);
        view.tool_kept = json.get("keep_held_item").and_then(Value::as_bool).unwrap_or(false);
        if matches!(raw.kind.as_str(), "create:mixing" | "create:compacting") {
            let before = inputs.len();
            inputs = condense(inputs);
            if inputs.len() != before {
                tags.clear();
            }
            if view.heat.as_deref() == Some("superheated") {
                inputs.push(b.resolve_custom_ingredient(&"create:blaze_cake".into())?);
            }
        }
    }

    let res = match json.get("results").and_then(Value::as_array) {
        Some(rr) => rr.iter().collect::<Vec<_>>(),
        None => vec![json.get("result")?],
    };
    if res.len() > 32 {
        return None;
    }
    for v in res {
        if let Some(f) = Fluid::parse(b.host, v, true) {
            view.fluids_out.push(f);
            continue;
        }
        let chance = probability(v)?;
        if chance == 0. {
            continue;
        }
        if raw.kind != SEQUENCE && chance > 1. {
            return None;
        }
        outputs.push(vec![result(b, v)?]);
        view.probabilities.push(chance);
    }
    if outputs.is_empty() && view.fluids_out.is_empty() {
        return None;
    }
    if raw.kind == SEQUENCE {
        let total: f32 = view.probabilities.iter().sum();
        if outputs.is_empty() || total <= 0. || !total.is_finite() {
            return None;
        }
        for chance in &mut view.probabilities {
            *chance /= total;
        }
    }
    let shape = Shape { inputs: inputs.len(), outputs: outputs.len(), create: Some(view), ..Default::default() };
    Some(Rec { cat, id: raw.id.clone(), tags, inputs, outputs, shape, transfer: false })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numerals_chances_and_colours() {
        assert_eq!([1, 4, 5, 9, 14].map(roman), ["I", "IV", "V", "IX", "XIV"]);
        let v = View { probabilities: vec![1., 0.125, 0.005], ..Default::default() };
        assert_eq!([0, 1, 2].map(|i| v.chance(i)), [None, Some("12".into()), Some("<1".into())]);
        assert_eq!([0.8, 0.999].map(step_chance), ["80", ">99"]);
        assert_eq!(potion_color("minecraft:strength"), 0xFF_C700);
        assert_eq!(potion_color("minecraft:awkward"), 0x38_5DC6);
    }

    #[test]
    fn fluids_are_named_and_read_back() {
        for uid in ["fluid:minecraft:lava", "fluid:create:potion{minecraft:swiftness,potion}", "fluid:create:potion{minecraft:harming,splash_potion}"] {
            assert_eq!(Fluid::from_uid(uid).unwrap().uid(), uid);
            assert!(crate::bookmarks::valid_entry(uid), "{uid}");
        }
        assert!(Fluid::from_uid("minecraft:lava").is_none());
        let p: Vec<String> = ["minecraft:water", "minecraft:swiftness", "minecraft:long_swiftness", "minecraft:strong_swiftness"].map(String::from).into();
        assert_eq!(distinct_potions(&p), ["minecraft:water", "minecraft:swiftness"]);
    }

    #[test]
    fn every_page_lays_out() {
        for p in PAGES {
            let shape = |inputs, outputs, view| Shape { inputs, outputs, create: Some(view), ..Default::default() };
            let f = Fluid::plain("minecraft:water");
            let view = View {
                stages: if p.uid == SEQUENCE { vec![Stage { op: Op::Cut, input: None, fluid: None }] } else { vec![] },
                loops: 1,
                probabilities: vec![1.],
                fluids_in: vec![f.clone()],
                fluids_out: vec![f],
                cols: 1,
                ..Default::default()
            };
            let l = (&p).layout(&shape(if matches!(p.uid, "create:deploying" | "create:item_application") { 2 } else { 1 }, 1, view));
            assert_eq!(l.outputs.len(), 1, "{}", p.uid);
            assert!(!l.inputs.is_empty() && !l.decos.is_empty(), "{}", p.uid);
            let (w, h) = p.size();
            for s in l.inputs.iter().chain(&l.outputs) {
                assert!(s.x >= 0. && s.y >= -1. && s.x + 18. <= w + 1. && s.y + 18. <= h + 1., "{} {s:?}", p.uid);
            }
        }
    }
}
