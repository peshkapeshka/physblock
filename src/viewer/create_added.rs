//! The recipes of the mods in `crate::addons` and of Create: Aeronautics: on Create's own pages and
//! on theirs (`CreateAdditionJEI`, `vectorwing.farmersdelight.integration.jei.JEIPlugin`).
//! Read from the recipes the server sent, so those of a mod that is switched off are not there.

use mod_api::serde_json::Value;
use mod_api::{ClientHost, Host, Ingredient, Recipe};

use super::{FLUIDS, Out, Spec, one, takes};
use crate::processing::FluidMatch;

/// Recipe type and the page it goes on.
pub(crate) const KINDS: [(&str, &str); 19] = [
    ("create:milling", "create:milling"),
    ("create:crushing", "create:crushing"),
    ("create:pressing", "create:pressing"),
    ("create:splashing", "create:fan_washing"),
    ("create:haunting", "create:fan_haunting"),
    ("create:mixing", "create:mixing"),
    ("create:compacting", "create:packing"),
    ("create:cutting", "create:sawing"),
    ("create:sandpaper_polishing", "create:sandpaper_polishing"),
    ("create:item_application", "create:item_application"),
    ("create:deploying", "create:deploying"),
    ("create:filling", "create:spout_filling"),
    ("create:emptying", "create:draining"),
    ("create:mechanical_crafting", "create:mechanical_crafting"),
    ("create:sequenced_assembly", "create:sequenced_assembly"),
    ("createaddition:charging", CHARGING),
    ("createaddition:rolling", ROLLING),
    ("createaddition:liquid_burning", BURNING),
    ("farmersdelight:cooking", COOKING),
];
pub(super) const CHARGING: &str = "createaddition:charging";
pub(super) const ROLLING: &str = "createaddition:rolling";
pub(super) const BURNING: &str = "createaddition:liquid_burning";
pub(super) const COOKING: &str = "farmersdelight:cooking";
pub(super) const CUTTING: &str = "farmersdelight:cutting";

pub(super) fn read(host: &dyn ClientHost, kind: &str, page: &'static str) -> Vec<Spec> {
    if page == COOKING {
        return crate::addons::farmers::shown(host).into_iter().map(farmers).collect();
    }
    let list = host.recipes_of_type(kind);
    let mut out = Vec::new();
    // Create's own are in the table.
    for r in list.iter().filter(|r| !r.id.starts_with("create:")) {
        let made = match page {
            "create:mechanical_crafting" => pattern(host, r),
            "create:sequenced_assembly" => sequence(host, r),
            BURNING => burning(host, r),
            _ => machine(host, r, page),
        };
        let Some(made) = made else {
            eprintln!("physblock: jei: recipe {} not understood", r.id);
            continue;
        };
        if page == "create:item_application" {
            // `ManualApplicationRecipe.asDeploying`
            out.push(Spec { cat: "create:deploying", id: format!("{}_using_deployer", made.id), ..made.clone() });
        }
        out.push(made);
    }
    out
}

/// Every fluid of these pages that `m` takes, `|` between.
fn fluids(host: &dyn Host, m: &FluidMatch) -> Option<String> {
    let all: Vec<&str> = match m {
        FluidMatch::Id(id) if id == "create:milk" => vec!["minecraft:milk"],
        FluidMatch::Id(id) => vec![id.as_str()],
        FluidMatch::Tag(t) => FLUIDS.iter().map(|f| f.0).filter(|f| host.fluid_in_tag(if *f == "minecraft:milk" { "create:milk" } else { f }, t) == Some(true)).collect(),
        FluidMatch::Exact(_) => return None,
    };
    (!all.is_empty()).then(|| all.join("|"))
}

fn machine(host: &dyn Host, r: &Recipe, page: &'static str) -> Option<Spec> {
    let rec = crate::processing::processing(host, r)?;
    let outs = rec.out.iter().map(|(s, c)| (vec![Out::Stack(s.clone())], *c)).collect();
    let mut s = Spec::new(page, r.id.clone(), rec.ings.iter().map(takes).collect(), outs);
    for f in &rec.fluids {
        s.fluids.push((fluids(host, &f.m)?, f.amount));
    }
    s.fluids_out = rec.fluid_out.iter().map(|(f, n)| (f.id().to_string(), *n)).collect();
    s.heat = rec.heat;
    if r.json.get("keep_held_item").and_then(Value::as_bool) == Some(true) {
        s.extra = "keep".into();
    }
    if page == CHARGING {
        s.extra = format!("{}⚡", crate::addons::crafts::short(r.json.get("energy")?.as_i64()? as i32));
    }
    Some(s)
}

fn ingredient(host: &dyn Host, v: &Value) -> Option<Ingredient> {
    host.recipe_ingredient(&v.to_string()).ok().flatten()
}

fn result(host: &dyn Host, v: &Value) -> Option<Out> {
    host.recipe_result(&v.to_string()).ok().flatten().map(Out::Stack)
}

fn pattern(host: &dyn Host, r: &Recipe) -> Option<Spec> {
    let rows: Vec<Vec<char>> = r.json.get("pattern")?.as_array()?.iter().filter_map(Value::as_str).map(|l| l.chars().collect()).collect();
    let width = rows.iter().map(Vec::len).max()?;
    let mut cells = Vec::new();
    for row in &rows {
        for i in 0..width {
            cells.push(match row.get(i) {
                None | Some(' ') => Vec::new(),
                Some(c) => takes(&ingredient(host, r.json.get("key")?.get(c.to_string())?)?),
            });
        }
    }
    let out = result(host, r.json.get("result")?)?;
    Some(Spec { extra: width.to_string(), ..Spec::new("create:mechanical_crafting", r.id.clone(), cells, vec![(vec![out], 1.0)]) })
}

fn sequence(host: &dyn Host, r: &Recipe) -> Option<Spec> {
    let j = &r.json;
    let results = j.get("results")?.as_array()?;
    let weight = |v: &Value| v.get("chance").and_then(Value::as_f64).unwrap_or(1.0);
    let main = results.first()?;
    let chance = weight(main) / results.iter().map(weight).sum::<f64>();
    let first = takes(&ingredient(host, j.get("ingredient")?)?);
    let mut s = Spec::new("create:sequenced_assembly", r.id.clone(), vec![first], vec![(vec![result(host, main)?], chance as f32)]);
    let mut steps = String::new();
    for step in j.get("sequence")?.as_array()? {
        // The first ingredient is the unfinished item.
        let second = step.get("ingredients")?.as_array()?.get(1);
        steps.push(match step.get("type")?.as_str()? {
            "create:pressing" => 'p',
            "create:cutting" => 'c',
            "create:deploying" => {
                s.ins.push(takes(&ingredient(host, second?)?));
                if step.get("keep_held_item").and_then(Value::as_bool) == Some(true) { 'D' } else { 'd' }
            }
            "create:filling" => {
                s.fluids.push(fluid(host, second?)?);
                'f'
            }
            _ => return None,
        });
    }
    s.extra = format!("{},{steps}", j.get("loops").and_then(Value::as_u64).unwrap_or(5));
    Some(s)
}

fn fluid(host: &dyn Host, v: &Value) -> Option<(String, u32)> {
    let text = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_owned);
    let m = text("fluid").map(FluidMatch::Id).or_else(|| text("tag").map(FluidMatch::Tag))?;
    Some((fluids(host, &m)?, v.get("amount")?.as_u64()? as u32))
}

fn burning(host: &dyn Host, r: &Recipe) -> Option<Spec> {
    let f = fluid(host, r.json.get("ingredients")?.as_array()?.first()?)?;
    let buckets = f.0.split('|').map(|f| super::holder(f).to_string()).collect();
    let time = r.json.get("burn_time")?.as_i64()? as i32;
    Some(Spec {
        fluids: vec![f],
        heat: if r.json.get("superheated").and_then(Value::as_bool) == Some(true) { 2 } else { 1 },
        extra: crate::addons::crafts::coil::time(time),
        ..Spec::new(BURNING, r.id.clone(), vec![one("createaddition:straw"), buckets], Vec::new())
    })
}

/// A recipe of the Cooking Pot or the Cutting Board.
fn farmers(r: crate::addons::farmers::Shown) -> Spec {
    let mut ins: Vec<Vec<String>> = r.inputs.iter().map(takes).collect();
    let mut outs: Vec<(Vec<Out>, f32)> = r.out.into_iter().map(|(s, c)| (vec![Out::Stack(s)], c)).collect();
    let Some(tool) = &r.tool else {
        // The meal is shown in the pot and served.
        outs.truncate(1);
        outs.extend(outs.first().cloned());
        let mut s = Spec::new(COOKING, r.id, ins, outs);
        s.extra = format!("{},{}", r.time, r.experience);
        s.container = r.container;
        return s;
    };
    ins.insert(0, takes(tool));
    Spec::new(CUTTING, r.id, ins, outs)
}
