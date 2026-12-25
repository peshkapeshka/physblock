//! Встроенные рецепты помола и дробления с ванильными предметами — данные рецептов
//! `create:milling` и `create:crushing` из Create (MIT, см. THIRD_PARTY_NOTICES.md).
//! Работают, пока таких рецептов нет в данных мира; рецепты из данных идут первыми.
//! Ниже — смешивание и прессование в чаше.

#[cfg(test)]
#[path = "material_recipes.rs"]
mod materials;

#[cfg(test)]
pub(crate) fn single_input() -> impl Iterator<Item = &'static Fixed> {
    RECIPES.iter().chain(materials::MATERIAL)
}

/// (тип, ингредиент JSON (`"id"` или `"#тег"`), результаты (id, штук, шанс), время обработки).
#[cfg(test)]
pub(crate) type Fixed = (&'static str, &'static str, &'static [(&'static str, u32, f32)], u32);

#[cfg(test)]
pub(crate) const RECIPES: &[Fixed] = &[
    ("create:sandpaper_polishing", "\"create:rose_quartz\"", &[("create:polished_rose_quartz", 1, 1.0)], 0),
    ("create:milling", "\"minecraft:allium\"", &[("minecraft:magenta_dye", 2, 1.0), ("minecraft:purple_dye", 2, 0.1), ("minecraft:pink_dye", 1, 0.1)], 50),
    ("create:milling", "\"minecraft:andesite\"", &[("minecraft:cobblestone", 1, 1.0)], 200),
    ("create:milling", "\"minecraft:azure_bluet\"", &[("minecraft:light_gray_dye", 2, 1.0), ("minecraft:white_dye", 2, 0.1)], 50),
    ("create:milling", "\"minecraft:beetroot\"", &[("minecraft:red_dye", 2, 1.0), ("minecraft:beetroot_seeds", 1, 0.1)], 70),
    ("create:milling", "\"minecraft:blue_orchid\"", &[("minecraft:light_blue_dye", 2, 1.0), ("minecraft:light_gray_dye", 1, 0.05)], 50),
    ("create:milling", "\"minecraft:bone\"", &[("minecraft:bone_meal", 3, 1.0), ("minecraft:white_dye", 1, 0.25), ("minecraft:bone_meal", 3, 0.25)], 100),
    ("create:milling", "\"minecraft:bone_meal\"", &[("minecraft:white_dye", 2, 1.0), ("minecraft:light_gray_dye", 1, 0.1)], 70),
    ("create:milling", "\"minecraft:cactus\"", &[("minecraft:green_dye", 2, 1.0), ("minecraft:green_dye", 1, 0.1)], 50),
    ("create:milling", "\"minecraft:calcite\"", &[("minecraft:bone_meal", 1, 0.75)], 250),
    ("create:milling", "\"minecraft:charcoal\"", &[("minecraft:black_dye", 1, 1.0), ("minecraft:gray_dye", 2, 0.1)], 100),
    ("create:milling", "\"minecraft:clay\"", &[("minecraft:clay_ball", 4, 1.0)], 50),
    ("create:milling", "\"minecraft:coal\"", &[("minecraft:black_dye", 2, 1.0), ("minecraft:gray_dye", 1, 0.1)], 100),
    ("create:milling", "\"minecraft:cobblestone\"", &[("minecraft:gravel", 1, 1.0)], 250),
    ("create:milling", "\"minecraft:cocoa_beans\"", &[("minecraft:brown_dye", 2, 1.0), ("minecraft:brown_dye", 1, 0.1)], 70),
    ("create:milling", "\"minecraft:cornflower\"", &[("minecraft:blue_dye", 2, 1.0)], 50),
    ("create:milling", "\"minecraft:dandelion\"", &[("minecraft:yellow_dye", 2, 1.0), ("minecraft:yellow_dye", 1, 0.05)], 50),
    ("create:milling", "\"minecraft:dripstone_block\"", &[("minecraft:clay_ball", 1, 1.0)], 250),
    ("create:milling", "\"minecraft:fern\"", &[("minecraft:green_dye", 1, 1.0), ("minecraft:wheat_seeds", 1, 0.1)], 50),
    ("create:milling", "\"minecraft:granite\"", &[("minecraft:red_sand", 1, 1.0)], 200),
    ("create:milling", "\"minecraft:gravel\"", &[("minecraft:flint", 1, 1.0)], 250),
    ("create:milling", "\"minecraft:ink_sac\"", &[("minecraft:black_dye", 2, 1.0), ("minecraft:gray_dye", 1, 0.1)], 100),
    ("create:milling", "\"minecraft:lapis_lazuli\"", &[("minecraft:blue_dye", 2, 1.0), ("minecraft:blue_dye", 1, 0.1)], 100),
    ("create:milling", "\"minecraft:large_fern\"", &[("minecraft:green_dye", 2, 1.0), ("minecraft:green_dye", 1, 0.5), ("minecraft:wheat_seeds", 1, 0.1)], 50),
    ("create:milling", "\"minecraft:lilac\"", &[("minecraft:magenta_dye", 3, 1.0), ("minecraft:magenta_dye", 1, 0.25), ("minecraft:purple_dye", 1, 0.25)], 100),
    ("create:milling", "\"minecraft:lily_of_the_valley\"", &[("minecraft:white_dye", 2, 1.0), ("minecraft:lime_dye", 1, 0.1), ("minecraft:white_dye", 1, 0.1)], 50),
    ("create:milling", "\"minecraft:orange_tulip\"", &[("minecraft:orange_dye", 2, 1.0), ("minecraft:lime_dye", 1, 0.1)], 50),
    ("create:milling", "\"minecraft:oxeye_daisy\"", &[("minecraft:light_gray_dye", 2, 1.0), ("minecraft:white_dye", 1, 0.2), ("minecraft:yellow_dye", 1, 0.05)], 50),
    ("create:milling", "\"minecraft:peony\"", &[("minecraft:pink_dye", 3, 1.0), ("minecraft:magenta_dye", 1, 0.25), ("minecraft:pink_dye", 1, 0.25)], 100),
    ("create:milling", "\"minecraft:pink_petals\"", &[("minecraft:pink_dye", 2, 1.0), ("minecraft:lime_dye", 1, 0.1)], 50),
    ("create:milling", "\"minecraft:pink_tulip\"", &[("minecraft:pink_dye", 2, 1.0), ("minecraft:lime_dye", 1, 0.1)], 50),
    ("create:milling", "\"minecraft:pitcher_plant\"", &[("minecraft:cyan_dye", 4, 1.0), ("minecraft:purple_dye", 1, 0.1)], 50),
    ("create:milling", "\"minecraft:poppy\"", &[("minecraft:red_dye", 2, 1.0), ("minecraft:green_dye", 1, 0.05)], 50),
    ("create:milling", "\"minecraft:red_tulip\"", &[("minecraft:red_dye", 2, 1.0), ("minecraft:lime_dye", 1, 0.1)], 50),
    ("create:milling", "\"minecraft:rose_bush\"", &[("minecraft:red_dye", 3, 1.0), ("minecraft:green_dye", 2, 0.05), ("minecraft:red_dye", 2, 0.25)], 50),
    ("create:milling", "\"minecraft:saddle\"", &[("minecraft:leather", 2, 1.0), ("minecraft:leather", 2, 0.5)], 200),
    ("create:milling", "\"minecraft:sandstone\"", &[("minecraft:sand", 1, 1.0)], 150),
    ("create:milling", "\"minecraft:sea_pickle\"", &[("minecraft:lime_dye", 2, 1.0), ("minecraft:green_dye", 1, 0.1)], 50),
    ("create:milling", "\"minecraft:short_grass\"", &[("minecraft:wheat_seeds", 1, 0.25)], 50),
    ("create:milling", "\"minecraft:sugar_cane\"", &[("minecraft:sugar", 2, 1.0), ("minecraft:sugar", 1, 0.1)], 50),
    ("create:milling", "\"minecraft:sunflower\"", &[("minecraft:yellow_dye", 3, 1.0), ("minecraft:orange_dye", 1, 0.25), ("minecraft:yellow_dye", 1, 0.25)], 100),
    ("create:milling", "\"minecraft:tall_grass\"", &[("minecraft:wheat_seeds", 1, 0.5)], 100),
    ("create:milling", "\"minecraft:terracotta\"", &[("minecraft:red_sand", 1, 1.0)], 200),
    ("create:milling", "\"minecraft:torchflower\"", &[("minecraft:orange_dye", 2, 1.0), ("minecraft:green_dye", 1, 0.1)], 50),
    ("create:milling", "\"minecraft:white_tulip\"", &[("minecraft:white_dye", 2, 1.0), ("minecraft:lime_dye", 1, 0.1)], 50),
    ("create:milling", "\"minecraft:wither_rose\"", &[("minecraft:black_dye", 2, 1.0), ("minecraft:black_dye", 1, 0.1)], 50),
    ("create:milling", "\"#minecraft:wool\"", &[("minecraft:string", 1, 1.0)], 100),
    ("create:crushing", "\"minecraft:amethyst_block\"", &[("minecraft:amethyst_shard", 3, 1.0), ("minecraft:amethyst_shard", 1, 0.5)], 150),
    ("create:crushing", "\"minecraft:amethyst_cluster\"", &[("minecraft:amethyst_shard", 7, 1.0), ("minecraft:amethyst_shard", 1, 0.5)], 150),
    ("create:crushing", "\"minecraft:blaze_rod\"", &[("minecraft:blaze_powder", 3, 1.0), ("minecraft:blaze_powder", 3, 0.25)], 100),
    ("create:crushing", "\"minecraft:diamond_horse_armor\"", &[("minecraft:diamond", 1, 1.0), ("minecraft:leather", 2, 0.5), ("minecraft:diamond", 3, 0.1), ("minecraft:string", 2, 0.25)], 200),
    ("create:crushing", "\"minecraft:glowstone\"", &[("minecraft:glowstone_dust", 3, 1.0), ("minecraft:glowstone_dust", 1, 0.5)], 150),
    ("create:crushing", "\"minecraft:golden_horse_armor\"", &[("minecraft:gold_ingot", 2, 1.0), ("minecraft:leather", 2, 0.5), ("minecraft:gold_ingot", 2, 0.5), ("minecraft:string", 2, 0.25), ("minecraft:gold_nugget", 8, 0.25)], 200),
    ("create:crushing", "\"minecraft:gravel\"", &[("minecraft:sand", 1, 1.0), ("minecraft:flint", 1, 0.1), ("minecraft:clay_ball", 1, 0.05)], 250),
    ("create:crushing", "\"minecraft:iron_horse_armor\"", &[("minecraft:iron_ingot", 2, 1.0), ("minecraft:leather", 1, 0.5), ("minecraft:iron_ingot", 1, 0.5), ("minecraft:string", 2, 0.25), ("minecraft:iron_nugget", 4, 0.25)], 200),
    ("create:crushing", "\"minecraft:leather_horse_armor\"", &[("minecraft:leather", 2, 1.0), ("minecraft:leather", 2, 0.5)], 200),
    ("create:crushing", "\"minecraft:nether_wart_block\"", &[("minecraft:nether_wart", 1, 0.25)], 150),
    ("create:crushing", "\"minecraft:prismarine_crystals\"", &[("minecraft:quartz", 1, 1.0), ("minecraft:quartz", 2, 0.5), ("minecraft:glowstone_dust", 2, 0.1)], 150),
    ("create:crushing", "\"#minecraft:wool\"", &[("minecraft:string", 2, 1.0), ("minecraft:string", 1, 0.5)], 100),
];

/// Рецепт для чаши: (тип, ингредиенты JSON, жидкости (id, мВ), результаты (id, штук), нагрев (0/1/2)).
#[cfg(test)]
pub(crate) type BasinFixed = (&'static str, &'static [&'static str], &'static [(&'static str, u32)], &'static [(&'static str, u32)], u8);

/// Встроенные рецепты `create:mixing` и `create:compacting` с ванильными предметами и
/// жидкостями (CreateMixingRecipeGen, CreateCompactingRecipeGen; Create, MIT).
#[cfg(test)]
pub(crate) const BASIN: &[BasinFixed] = &[
    ("create:mixing", &["\"minecraft:dirt\""], &[("minecraft:water", 250)], &[("minecraft:mud", 1)], 0),
    ("create:mixing", &["\"minecraft:coarse_dirt\""], &[("minecraft:water", 250)], &[("minecraft:mud", 1)], 0),
    ("create:mixing", &["\"minecraft:rooted_dirt\""], &[("minecraft:water", 250)], &[("minecraft:mud", 1)], 0),
    ("create:mixing", &["\"minecraft:andesite\"", "\"#c:nuggets/iron\""], &[], &[("create:andesite_alloy", 1)], 0),
    ("create:mixing", &["\"minecraft:andesite\"", "\"#c:nuggets/zinc\""], &[], &[("create:andesite_alloy", 1)], 0),
    ("create:mixing", &["\"#c:ingots/copper\"", "\"#c:ingots/zinc\""], &[], &[("create:brass_ingot", 2)], 1),
    ("create:mixing", &["\"#c:flours/wheat\""], &[("minecraft:water", 1000)], &[("create:dough", 1)], 0),
    ("create:mixing", &["\"#create:pulpifiable\""; 4], &[("minecraft:water", 250)], &[("create:pulp", 1)], 0),
    ("create:compacting", &["\"#c:eggs\"", "\"minecraft:sugar\"", "\"create:cinder_flour\""], &[], &[("create:blaze_cake_base", 1)], 0),
    ("create:compacting", &["\"minecraft:flint\"", "\"minecraft:flint\"", "\"minecraft:gravel\""], &[("minecraft:lava", 100)], &[("minecraft:andesite", 1)], 0),
    ("create:compacting", &["\"minecraft:flint\"", "\"minecraft:flint\"", "\"minecraft:calcite\""], &[("minecraft:lava", 100)], &[("minecraft:diorite", 1)], 0),
    ("create:compacting", &["\"minecraft:flint\"", "\"minecraft:flint\"", "\"minecraft:red_sand\""], &[("minecraft:lava", 100)], &[("minecraft:granite", 1)], 0),
    (
        "create:compacting",
        &[
            "\"minecraft:snow_block\"",
            "\"minecraft:snow_block\"",
            "\"minecraft:snow_block\"",
            "\"minecraft:snow_block\"",
            "\"minecraft:snow_block\"",
            "\"minecraft:snow_block\"",
            "\"minecraft:snow_block\"",
            "\"minecraft:snow_block\"",
            "\"minecraft:snow_block\"",
        ],
        &[],
        &[("minecraft:ice", 1)],
        0,
    ),
];


/// CreateMixingRecipeGen / CreateCompactingRecipeGen: liquid chains.
/// Matchers with # use the NeoForge common tag and preserve third-party fluid support.
#[cfg(test)]
pub(crate) type LiquidBasin = (&'static str, &'static [&'static str], &'static [(&'static str, u32)],
    &'static [(&'static str, u32)], &'static [(&'static str, u32)], u8);
#[cfg(test)]
pub(crate) const LIQUID_BASIN: &[LiquidBasin] = &[
    ("create:mixing", &["\"#minecraft:leaves\""], &[("minecraft:water",250),("#c:milk",250)], &[], &[("create:tea",500)], 1),
    ("create:mixing", &["\"minecraft:cocoa_beans\"","\"minecraft:sugar\""], &[("#c:milk",250)], &[], &[("create:chocolate",250)], 1),
    ("create:mixing", &["\"create:bar_of_chocolate\""], &[], &[], &[("create:chocolate",250)], 1),
    ("create:mixing", &["\"minecraft:honey_block\""], &[], &[], &[("create:honey",1000)], 1),
    ("create:compacting", &[], &[("create:chocolate",250)], &[("create:bar_of_chocolate",1)], &[], 0),
    ("create:compacting", &[], &[("#c:honey",1000)], &[("minecraft:honey_block",1)], &[], 0),
];
#[cfg(test)]
pub(crate) const EMPTYING: &[(&str,&str,u32,&str)] = &[
    ("minecraft:honey_bottle","create:honey",250,"minecraft:glass_bottle"),
    ("create:builders_tea","create:tea",250,"minecraft:glass_bottle"),
];

/// CreateFillingRecipeGen: (предмет, жидкость или #тег, мБ, результат).
/// Никаких подстановок: если мода с указанной жидкостью нет, рецепта не будет.
#[cfg(test)]
pub(crate) const FILLING: &[(&str, &str, u32, &str)] = &[
    ("create:blaze_cake_base", "minecraft:lava", 250, "create:blaze_cake"),
    ("minecraft:glass_bottle", "#c:honey", 250, "minecraft:honey_bottle"),
    ("minecraft:glass_bottle", "create:tea", 250, "create:builders_tea"),
    ("minecraft:bread", "#c:milk", 250, "create:sweet_roll"),
    ("minecraft:apple", "#c:honey", 250, "create:honeyed_apple"),
    ("minecraft:sweet_berries", "create:chocolate", 250, "create:chocolate_glazed_berries"),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn primary_material_routes_keep_create_quantities() {
        let find = |kind, ing| single_input().find(|(k, i, _, _)| *k == kind && *i == ing).unwrap();
        let (_, _, wheat, time) = find("create:milling", "\"minecraft:wheat\"");
        assert_eq!((*time, wheat[0], wheat[1]), (150, ("create:wheat_flour", 1, 1.0), ("create:wheat_flour", 2, 0.25)));
        let (_, _, iron, time) = find("create:crushing", "\"#c:storage_blocks/raw_iron\"");
        assert_eq!((*time, iron[0], iron[1]), (400, ("create:crushed_raw_iron", 9, 1.0), ("create:experience_nugget", 9, 0.75)));
        let (_, _, washed, _) = find("create:splashing", "\"create:crushed_raw_iron\"");
        assert_eq!(washed[0], ("minecraft:iron_nugget", 9, 1.0));
        assert_eq!(washed[1], ("minecraft:redstone", 1, 0.75));
        let brass = BASIN.iter().find(|r| r.3 == [("create:brass_ingot", 2)]).unwrap();
        assert_eq!((brass.1.len(), brass.4), (2, 1));
    }
}
