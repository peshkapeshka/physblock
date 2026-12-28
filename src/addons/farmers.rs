//! Farmer's Delight by vectorwing (MIT), commit 44d06e4. Its data, pictures and sounds come from
//! `tools/import_farmers_delight.py`.

mod board;
pub(crate) mod pot;
mod stove;

use super::Addon;
use crate::plotsrv::with_prop;
use crate::processing;
use glamx::IVec3;
use mod_api::{BlockState, Compound, Host, HostTransaction, ItemStack, Registrar, ServerHost, Tag};
use rapier3d_f64::glamx;
use std::sync::{Arc, Mutex};

pub(crate) const ADDON: Addon = Addon { id: "farmersdelight", namespace: "farmersdelight" };

pub(crate) fn register(r: &mut dyn Registrar) {
    board::register(r);
    stove::register(r);
    pot::register(r);
    for kind in ["farmersdelight:cooking", "farmersdelight:cutting"] {
        r.register_recipe_type(kind);
        r.register_raw_recipe_serializer(kind, kind);
    }
    for id in WILD {
        let key = r.block_key(&format!("farmersdelight:{id}"));
        r.block_part(key, Wild);
    }
}

const WILD: [&str; 7] = ["wild_cabbages", "wild_onions", "wild_tomatoes", "wild_carrots", "wild_potatoes", "wild_beetroots", "sandy_shrub"];

struct Wild;

#[mod_api::horizon_part]
impl mod_api::BlockPart for Wild {
    /// `WildCropBlock.mayPlaceOn`, `SandyShrubBlock.mayPlaceOn`
    fn can_survive(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::CanSurviveEvent) -> Option<bool> {
        let shrub = level.state_string(e.state).is_some_and(|s| s.contains("sandy_shrub"));
        let below = level.block_state([e.pos.x, e.pos.y - 1, e.pos.z])?.block();
        let on = |tag| level.block_in_tag(below, tag) == Some(true);
        Some(on("minecraft:sand") || !shrub && on("minecraft:substrate_overworld"))
    }
}

/// `getHorizontalDirection().getOpposite()` and water: how the kitchen blocks stand when placed.
fn placed(level: &dyn mod_api::LevelHost, e: &mod_api::StateForPlacementEvent<'_>, wet: bool) -> Option<String> {
    let c = &e.context;
    let facing = crate::plotsrv::direction_name(-super::crafts::ahead(c.yaw));
    let s = with_prop(&level.state_string(e.state)?, "facing", facing);
    if !wet {
        return Some(s);
    }
    let water = crate::fluids::placed_in_water(level, IVec3::new(c.pos.x, c.pos.y, c.pos.z));
    Some(with_prop(&s, "waterlogged", if water { "true" } else { "false" }))
}

/// `Direction.toYRot` of the side opposite to where the block faces.
fn opposite_yaw(state: &str) -> f32 {
    match crate::kinetics::prop(state, "facing") {
        Some("south") => 180.0,
        Some("west") => 270.0,
        Some("east") => 90.0,
        _ => 0.0,
    }
}

/// The side to the left of the block's face (`getCounterClockWise`).
fn left_of(state: &str) -> IVec3 {
    let f = crate::transport::facing_vec(state).unwrap_or(IVec3::NEG_Z);
    IVec3::new(f.z, 0, -f.x)
}

/// `HeatableBlockEntity.isHeated`
fn heated(host: &dyn Host, level: mod_api::LevelRef, pos: IVec3) -> bool {
    let lit = |b: BlockState| host.block_state_string(b).is_some_and(|s| crate::kinetics::prop(&s, "lit") != Some("false"));
    let is = |b: BlockState, tag: &str| host.block_in_tag(b.block(), tag).unwrap_or(false);
    let Some(below) = level.block_state(host, (pos - IVec3::Y).to_array()) else { return false };
    if is(below, "farmersdelight:heat_sources") {
        return lit(below);
    }
    is(below, "farmersdelight:heat_conductors")
        && level.block_state(host, (pos - IVec3::Y * 2).to_array()).is_some_and(|b| is(b, "farmersdelight:heat_sources") && lit(b))
}

fn tagged(host: &dyn Host, s: &ItemStack, tag: &str) -> bool {
    crate::filters::in_tag(host, s, tag)
}

fn stack_tag(host: &dyn Host, s: Option<&ItemStack>) -> Tag {
    Tag::Compound(s.and_then(|s| s.to_nbt(host)).unwrap_or_default())
}

fn stack_of(host: &dyn Host, c: &Compound, key: &str) -> Option<ItemStack> {
    match c.get(&key.into()) {
        Some(Tag::Compound(c)) if !c.is_empty() => ItemStack::from_nbt(host, c),
        _ => None,
    }
}

fn set_slot(host: &mut dyn ServerHost, be: mod_api::BlockEntityRef, slot: u32, item: Option<ItemStack>) -> bool {
    host.transaction(|h, tx| be.set_item_slot(h, tx, slot, item).map_err(|_| ())).unwrap_or(false)
}

/// One of `cooking` and `cutting`, read from its file.
pub(crate) struct Shown {
    pub id: String,
    pub inputs: Vec<mod_api::Ingredient>,
    pub tool: Option<mod_api::Ingredient>,
    /// With the chance of each.
    pub out: Vec<(ItemStack, f32)>,
    pub sound: Option<String>,
    pub container: Option<ItemStack>,
    pub time: i32,
    pub experience: f32,
}

type Recipe = Shown;

struct Book {
    cooking: Vec<Recipe>,
    cutting: Vec<Recipe>,
}

static BOOK: Mutex<Option<(u64, Arc<Book>)>> = Mutex::new(None);

fn read(host: &dyn Host, r: &mod_api::Recipe) -> Option<Recipe> {
    let j = &r.json;
    let ingredient = |v: &mod_api::serde_json::Value| host.recipe_ingredient(&v.to_string()).ok().flatten();
    let stack = |v: &mod_api::serde_json::Value| host.recipe_result(&v.to_string()).ok().flatten();
    let inputs = j.get("ingredients")?.as_array()?.iter().map(ingredient).collect::<Option<Vec<_>>>()?;
    let out = match j.get("result")? {
        mod_api::serde_json::Value::Array(all) => all
            .iter()
            .map(|r| Some((stack(r.get("item")?)?, r.get("chance").and_then(|c| c.as_f64()).unwrap_or(1.0) as f32)))
            .collect::<Option<Vec<_>>>()?,
        one => vec![(stack(one)?, 1.0)],
    };
    let container = match j.get("container") {
        Some(c) => stack(c),
        None => out.first().and_then(|(s, _)| host.item_crafting_remainder(s)).filter(|s| s.count() > 0),
    };
    Some(Recipe {
        id: r.id.clone(),
        inputs,
        tool: j.get("tool").and_then(ingredient),
        out,
        sound: j.get("sound").and_then(|s| s.get("sound_id")).and_then(|s| s.as_str()).map(str::to_owned),
        container,
        time: j.get("cookingtime").and_then(|t| t.as_i64()).unwrap_or(200) as i32,
        experience: j.get("experience").and_then(|t| t.as_f64()).unwrap_or(0.0) as f32,
    })
}

/// The recipes of the open world, read again after a reload.
fn book(host: &dyn Host) -> Arc<Book> {
    let now = processing::recipe_generation();
    let mut g = BOOK.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, b)) = g.as_ref().filter(|(n, _)| *n == now) {
        return b.clone();
    }
    let all = |kind: &str| {
        let list = host.recipes_of_type(kind);
        list.iter()
            .filter_map(|r| {
                let got = read(host, r);
                if got.is_none() {
                    eprintln!("physblock: recipe {} not understood", r.id);
                }
                got
            })
            .collect::<Vec<_>>()
    };
    let b = Arc::new(Book { cooking: all("farmersdelight:cooking"), cutting: all("farmersdelight:cutting") });
    *g = Some((now, b.clone()));
    b
}

/// Every recipe, for the recipe viewer.
pub(crate) fn shown(host: &dyn Host) -> Vec<Shown> {
    let all = |kind: &str| host.recipes_of_type(kind).iter().filter_map(|r| read(host, r)).collect::<Vec<_>>();
    let mut out = all("farmersdelight:cooking");
    out.extend(all("farmersdelight:cutting"));
    out
}

pub(crate) fn clear_server() {
    *BOOK.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// Whether every one of `n` things can be given a want of its own (`RecipeMatcher.findMatches`).
fn all_matched(n: usize, wants: usize, fits: impl Fn(usize, usize) -> bool) -> bool {
    fn place(i: usize, taken: &mut [Option<usize>], tried: &mut [bool], fits: &dyn Fn(usize, usize) -> bool) -> bool {
        for w in 0..taken.len() {
            if tried[w] || !fits(i, w) {
                continue;
            }
            tried[w] = true;
            if taken[w].is_none_or(|other| place(other, taken, tried, fits)) {
                taken[w] = Some(i);
                return true;
            }
        }
        false
    }
    let mut taken = vec![None; wants];
    n == wants && (0..n).all(|i| place(i, &mut taken, &mut vec![false; wants], &fits))
}

/// `NourishmentEffect.applyEffectTick`, for every player.
pub(crate) fn server_tick(host: &mut dyn ServerHost) {
    let Some(effect) = host.effect_key("farmersdelight:nourishment") else { return };
    for p in host.players().server_players() {
        let living = mod_api::LivingRef::new(p.entity());
        if living.effect(&*host, effect).is_none() {
            continue;
        }
        let (Some(food), Some(level)) = (p.food(&*host), p.entity().level(&*host)) else { continue };
        let hurt = living.health(&*host).zip(living.max_health(&*host)).is_some_and(|(h, m)| h > 0.0 && h < m);
        if !(food.saturation > 0.0 && hurt && crate::fx::rule(&*host, level, "natural_health_regeneration")) {
            let _ = p.set_exhaustion(host, 0.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pot_finds_a_place_for_each_ingredient() {
        // 0 fits both wants, 1 only the first: 0 has to give way.
        let fits = |i: usize, w: usize| i == 0 || w == 0;
        assert!(all_matched(2, 2, fits));
        assert!(!all_matched(2, 2, |_, w| w == 0));
        assert!(!all_matched(1, 2, fits));
    }

    #[test]
    fn results_leave_to_the_left() {
        // `Direction.getCounterClockWise`: north, west, south, east.
        assert_eq!(left_of("farmersdelight:cutting_board[facing=north]"), IVec3::NEG_X);
        assert_eq!(left_of("farmersdelight:cutting_board[facing=west]"), IVec3::Z);
        assert_eq!(left_of("farmersdelight:cutting_board[facing=south]"), IVec3::X);
    }
}
