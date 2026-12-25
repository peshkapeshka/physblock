//! Рецепты в заказе кладовщика: Create (MIT) — `CraftableBigItemStack`,
//! `StockKeeperRequestScreen` (`maxCraftable`, `removeLeastEssentialItemStack`,
//! `resolveIngredientAmounts`, `sendIt`), `FactoryPanelScreen.convertRecipeToPackageOrderContext`.
//! Чистый расчёт, без окна.

use mod_api::{ClientHost, Host, Ingredient, ItemStack, RecipeRule};

/// `Recipe.getIngredients` и `getResultItem`; у рецептов по рисунку — его размер.
#[derive(Clone)]
pub struct Recipe {
    pub id: String,
    pub ingredients: Vec<Option<Ingredient>>,
    pub shape: Option<(usize, usize)>,
    pub result: ItemStack,
    /// `CraftingRecipe`: только такие уходят раскладкой верстака.
    pub crafting: bool,
}

/// Виды рецептов, которые показывает JEI (`RecipeHolder` с предметами на входе).
const KINDS: [&str; 20] = [
    "minecraft:crafting", "minecraft:smelting", "minecraft:blasting", "minecraft:smoking", "minecraft:campfire_cooking", "minecraft:stonecutting",
    "create:pressing", "create:milling", "create:crushing", "create:splashing", "create:haunting", "create:mixing", "create:compacting",
    "create:cutting", "create:sandpaper_polishing", "create:item_application", "create:deploying", "create:filling", "create:emptying",
    "create:mechanical_crafting",
];

pub fn find(host: &dyn ClientHost, id: &str) -> Option<Recipe> {
    KINDS.iter().find_map(|k| host.recipes_of_type(k).iter().find(|r| r.id == id).and_then(|r| read(host, r)))
}

pub(crate) fn read(host: &dyn Host, r: &mod_api::Recipe) -> Option<Recipe> {
    let crafting = matches!(r.kind.as_str(), "minecraft:crafting" | "create:mechanical_crafting");
    let make = |ingredients, shape, result| Some(Recipe { id: r.id.clone(), ingredients, shape, result, crafting });
    if let Some(rule) = &r.rule {
        return match rule {
            RecipeRule::Stonecutting { input, result } => make(vec![Some(input.clone())], None, result.clone()),
            _ => None,
        };
    }
    let parse = |v: &mod_api::serde_json::Value| host.recipe_ingredient(&v.to_string()).ok().flatten();
    if let Some(pattern) = r.json.get("pattern").and_then(|p| p.as_array()) {
        let key = r.json.get("key")?;
        let rows: Vec<Vec<char>> = pattern.iter().map(|l| Some(l.as_str()?.chars().collect())).collect::<Option<_>>()?;
        let w = rows.iter().map(Vec::len).max()?;
        let mut cells = Vec::new();
        for row in &rows {
            for x in 0..w {
                let c = row.get(x).copied().unwrap_or(' ');
                cells.push(if c == ' ' { None } else { Some(parse(key.get(c.to_string())?)?) });
            }
        }
        let result = r.results.first().cloned().or_else(|| host.recipe_result(&r.json.get("result")?.to_string()).ok().flatten())?;
        return make(cells, Some((w, rows.len())), result);
    }
    if !r.ingredients.is_empty() {
        return make(r.ingredients.iter().cloned().map(Some).collect(), None, r.results.first()?.clone());
    }
    // `ProcessingRecipe`: предметы без жидкостей, результат — первый из списка.
    let list = r.json.get("ingredients")?.as_array()?;
    let fluid = |v: &mod_api::serde_json::Value| v.get("amount").is_some() || v.get("fluid").is_some() || v.get("fluid_tag").is_some();
    let items: Vec<_> = list.iter().filter(|v| !fluid(v)).map(|v| parse(v).map(Some)).collect::<Option<_>>()?;
    let first = r.json.get("results")?.as_array()?.iter().find(|v| !fluid(v))?;
    let result = host.recipe_result(&first.to_string()).ok().flatten()?;
    make(items, None, result)
}

/// `maxCraftable`: сколько предметов получится и чем занят каждый ингредиент. `fits(i, s)` —
/// `ingredient.test`, `modify` — `countModifier`, `limit` — сколько новых видов влезет (−1 — не
/// считать).
pub fn max_craftable<S>(
    ingredients: usize,
    fits: &dyn Fn(usize, &S) -> bool,
    output: i32,
    summary: &[(S, i32)],
    modify: &dyn Fn(&S) -> i32,
    ordered: &dyn Fn(&S) -> bool,
    limit: i32,
) -> (i32, Vec<Vec<(usize, i32)>>) {
    // Запись запасов общая для всех ингредиентов, которым подходит: счёт у них один.
    let mut left: Vec<i32> = summary.iter().map(|(s, n)| n + modify(s)).collect();
    let mut valid: Vec<Vec<usize>> = Vec::new();
    for i in 0..ingredients {
        let mut list: Vec<usize> = (0..summary.len()).filter(|&e| left[e] > 0 && fits(i, &summary[e].0)).collect();
        if list.is_empty() {
            return (0, Vec::new());
        }
        list.sort_by_key(|&e| std::cmp::Reverse(summary[e].1));
        valid.push(list);
    }
    if limit != -1 {
        let mut new: Vec<usize> = valid.iter().flatten().copied().filter(|&e| !ordered(&summary[e].0)).collect();
        new.sort_unstable();
        new.dedup();
        for _ in 0..new.len() as i32 - limit {
            remove_least_essential(&mut valid, &|e| ordered(&summary[e].0));
        }
    }
    let resolved = resolve_amounts(&valid, &mut left);
    let min = resolved.iter().map(|l| l.iter().map(|(_, n)| n).sum::<i32>()).min().unwrap_or(0);
    if min == 0 {
        return (0, Vec::new());
    }
    (min.saturating_mul(output), resolved)
}

/// `removeLeastEssentialItemStack`.
fn remove_least_essential(valid: &mut [Vec<usize>], ordered: &dyn Fn(usize) -> bool) {
    let mut longest: Option<(usize, usize)> = None;
    for (i, list) in valid.iter().enumerate() {
        let n = list.iter().filter(|&&e| !ordered(e)).count();
        if longest.is_none_or(|(_, most)| n > most) {
            longest = Some((i, n));
        }
    }
    let Some(chosen) = longest.and_then(|(i, _)| valid[i].iter().rev().copied().find(|&e| !ordered(e))) else { return };
    for list in valid {
        list.retain(|&e| e != chosen);
    }
}

/// `resolveIngredientAmounts`: общие запасы делятся по одному по кругу.
fn resolve_amounts(valid: &[Vec<usize>], left: &mut [i32]) -> Vec<Vec<(usize, i32)>> {
    let mut out: Vec<Vec<(usize, i32)>> = vec![Vec::new(); valid.len()];
    // Кругов может быть миллиард (творческий ящик), поэтому одинаковые круги идут разом.
    loop {
        let live: Vec<(usize, usize)> = valid.iter().enumerate().filter_map(|(i, l)| Some((i, *l.iter().find(|&&e| left[e] > 0)?))).collect();
        if live.is_empty() {
            return out;
        }
        // Столько полных кругов подряд никто не сменит запись.
        let rounds = live
            .iter()
            .map(|(_, e)| left[*e] / live.iter().filter(|(_, o)| o == e).count() as i32)
            .min()
            .unwrap_or(0);
        if rounds > 0 {
            for (i, e) in live {
                left[e] -= rounds;
                add(&mut out[i], e, rounds);
            }
            continue;
        }
        // Неполный круг — по одному, в порядке ингредиентов.
        for (i, list) in valid.iter().enumerate() {
            if let Some(&e) = list.iter().find(|&&e| left[e] > 0) {
                left[e] -= 1;
                add(&mut out[i], e, 1);
            }
        }
    }
}

fn add(list: &mut Vec<(usize, i32)>, e: usize, n: i32) {
    match list.iter_mut().find(|(o, _)| *o == e) {
        Some((_, m)) => *m += n,
        None => list.push((e, n)),
    }
}

/// `convertRecipeToPackageOrderContext(recipe, inputs, true)`: девять клеток верстака; число —
/// запись `left`, из которой взят предмет.
pub fn pattern(ingredients: usize, empty: &dyn Fn(usize) -> bool, fits: &dyn Fn(usize, usize) -> bool, shape: Option<(usize, usize)>, left: &[i32]) -> Vec<Option<usize>> {
    let mut left = left.to_vec();
    let (width, height) = shape.unwrap_or((ingredients.min(3), (ingredients / 3 + 1).min(3)));
    let mut out: Vec<Option<usize>> = Vec::new();
    if height == 1 {
        out.extend([None; 3]);
    }
    if width == 1 {
        out.push(None);
    }
    for i in 0..ingredients {
        let found = if empty(i) { None } else { (0..left.len()).find(|&e| left[e] > 0 && fits(i, e)) };
        if let Some(e) = found {
            left[e] -= 1;
        }
        out.push(found);
        if width < 3 && (i + 1) % width == 0 {
            for _ in 0..3 - width {
                if out.len() < 9 {
                    out.push(None);
                }
            }
        }
    }
    while out.len() < 9 {
        out.push(None);
    }
    out
}

/// Часть `sendIt`: на какие раскладки делятся `target` повторов рецепта.
pub fn split_crafts(target: i32, order: &[i32], pattern: &dyn Fn(&[i32]) -> Vec<Option<usize>>) -> Vec<(Vec<Option<usize>>, i32)> {
    let mut left = order.to_vec();
    let mut out = Vec::new();
    let mut done = 0;
    while done < target {
        let cells = pattern(&left);
        let mut need = vec![0; left.len()];
        for &e in cells.iter().flatten() {
            need[e] += 1;
        }
        let max = target - done;
        let n = need.iter().zip(&left).filter(|(n, _)| **n > 0).map(|(n, l)| l / n).min().unwrap_or(0).min(max);
        if n == 0 {
            break;
        }
        for (l, k) in left.iter_mut().zip(&need) {
            *l -= k * n;
        }
        out.push((cells, n));
        done += n;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn max(ing: &[&[u8]], out: i32, stock: &[(u8, i32)], ordered: &[u8], limit: i32) -> (i32, Vec<Vec<(usize, i32)>>) {
        max_craftable(ing.len(), &|i, s: &u8| ing[i].contains(s), out, stock, &|_| 0, &|s| ordered.contains(s), limit)
    }

    #[test]
    fn shared_items_are_divided_between_cells() {
        // Верстак: четыре доски; семь досок — один верстак.
        let planks: &[u8] = &[1, 2];
        assert_eq!(max(&[planks; 4], 1, &[(1, 7)], &[], 9).0, 1);
        // Две породы складываются.
        assert_eq!(max(&[planks; 4], 1, &[(1, 6), (2, 2)], &[], 9).0, 2);
        // Факел: 4 за раз, палок мало.
        assert_eq!(max(&[&[1, 2], &[3]], 4, &[(1, 5), (2, 5), (3, 3)], &[], 9), (12, vec![vec![(0, 5), (1, 5)], vec![(2, 3)]]));
        assert_eq!(max(&[&[1], &[4]], 1, &[(1, 5)], &[], 9), (0, vec![]));
    }

    #[test]
    fn endless_stock_does_not_loop() {
        assert_eq!(max(&[&[1], &[1], &[2]], 1, &[(1, 1_000_000_000), (2, 5)], &[], 9).0, 5);
    }

    #[test]
    fn new_kinds_are_trimmed_to_free_slots() {
        // Свободна одна клетка: из двух пород остаётся большая.
        let r = max(&[&[1, 2]], 1, &[(1, 9), (2, 4)], &[], 1);
        assert_eq!(r, (9, vec![vec![(0, 9)]]));
        // Уже заказанный вид места не занимает.
        assert_eq!(max(&[&[1, 2]], 1, &[(1, 9), (2, 4)], &[2], 1).0, 13);
    }

    #[test]
    fn patterns_follow_the_crafting_grid() {
        let p = |n, shape, left: &[i32]| pattern(n, &|_| false, &|_, _| true, shape, left);
        // Столбик 1×2 (палки): посередине.
        assert_eq!(p(2, Some((1, 2)), &[9]), [None, Some(0), None, None, Some(0), None, None, None, None]);
        // Ряд 3×1 — во второй строке.
        assert_eq!(p(3, Some((3, 1)), &[9])[3..6], [Some(0); 3]);
        // Без рисунка — подряд; чего не хватило — пусто.
        assert_eq!(p(5, None, &[2, 1])[..5], [Some(0), Some(0), Some(1), None, None]);
    }

    #[test]
    fn crafts_split_when_an_item_runs_out() {
        let p = |left: &[i32]| pattern(1, &|_| false, &|_, _| true, None, left);
        let got: Vec<i32> = split_crafts(7, &[3, 9], &p).into_iter().map(|(_, n)| n).collect();
        assert_eq!(got, [3, 4]);
        assert!(split_crafts(2, &[0], &p).is_empty());
    }
}
