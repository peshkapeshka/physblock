fn physblock_mounted_dispense(
    game: &mut Game<'_>,
    dimension: &str,
    pos: [i32; 3],
    facing: Direction,
    stack: &ItemStack,
) -> ::core::ops::ControlFlow<Option<ItemStack>> {
    use ::core::ops::ControlFlow::{Break, Continue};
    use mod_physblock::mounted::{Native, Outcome, native_done, take_native};
    let Some(what) = take_native() else {
        return Continue(());
    };
    let stack = stack.clone();
    let here: Pos = (pos[0], pos[1], pos[2]);
    if !(game.serving.is_some() || game.options.dedicated.is_some())
        || dimension != game.dim.id()
        || !game.world.chunks.contains_key(&(pos[0] >> 4, pos[2] >> 4))
        || stack.count == 0
    {
        return Break(Some(stack));
    }
    let one = ItemStack {
        count: 1,
        ..stack.clone()
    };
    match what {
        Native::Shoot {
            at,
            dir,
            power,
            uncertainty,
        } => {
            game.shoot_projectile_item(Vec3::new(at[0], at[1], at[2]), dir, &one, power, uncertainty);
            native_done(Outcome::Done);
            Break(Some(stack))
        }
        Native::Egg { motion } => {
            let before: Vec<u32> = game.mobs.iter().map(|m| m.id).collect();
            let _ = game.dispense_spawn_egg(here, facing, one);
            for m in game.mobs.iter_mut().filter(|m| !before.contains(&m.id)) {
                m.velocity = Vec3::new(motion[0], motion[1], motion[2]);
            }
            native_done(Outcome::Done);
            Break(None)
        }
        Native::Bucket => {
            let front = offset(here, facing);
            let state = game.block_at(front);
            let name = game.dispenser_block_name(front).to_string();
            let target = Game::pos_of(front);
            // Every BucketPickup block takes the bucket, even when it gives nothing.
            let pickup = matches!(
                name.as_str(),
                "minecraft:water" | "minecraft:lava" | "minecraft:powder_snow" | "minecraft:bubble_column"
            ) || game.prop(state, "waterlogged").is_some();
            let picked = game.with_level(|b, level, ticks| b.bucket_pickup(level, ticks, target, false));
            let _ = game.process_level_events();
            if picked.is_none() && !pickup {
                native_done(Outcome::Plain);
                return Break(Some(stack));
            }
            native_done(Outcome::Done);
            Break(picked.map(|filled| ItemStack::new(filled, 1)))
        }
        Native::Bottle => {
            let front = offset(here, facing);
            let state = game.block_at(front);
            let name = game.dispenser_block_name(front);
            let honey = game
                .prop(state, "honey_level")
                .and_then(|v| v.parse::<i32>().ok())
                .is_some_and(|level| level >= 5)
                && game.in_block_tag("minecraft:beehives", &name);
            if !honey && !game.water_at(front) {
                native_done(Outcome::Plain);
                return Break(Some(stack));
            }
            // A single bottle comes back filled.
            let filled = match game.dispense_glass_bottle(here, facing, one) {
                Ok(DispenseResult::Success(filled)) => filled,
                Ok(DispenseResult::Pass(s) | DispenseResult::Stop(s) | DispenseResult::Cancelled(s)) => Some(s),
                Err(_) => None,
            };
            native_done(Outcome::Done);
            Break(filled)
        }
        Native::Vanilla => {
            let item = stack.item.to_string();
            let listed = matches!(
                item.as_str(),
                "minecraft:armor_stand"
                    | "minecraft:chest"
                    | "minecraft:flint_and_steel"
                    | "minecraft:bone_meal"
                    | "minecraft:wither_skeleton_skull"
                    | "minecraft:carved_pumpkin"
                    | "minecraft:glowstone"
                    | "minecraft:brush"
                    | "minecraft:honeycomb"
                    | "minecraft:potion"
            ) || item.ends_with("shulker_box")
                || game.stack_shears(&stack, ability::SHEARS_HARVEST)
                || game.dispenses_as_filled_bucket(&item)
                || (item.starts_with("minecraft:") && item.ends_with("_bucket") && item != "minecraft:milk_bucket")
                || super::boats::any_boat_wood(&item).is_some()
                || super::minecarts::CartKind::from_id(&item).is_some()
                || equippable(game.items(), &stack).is_some();
            if !listed {
                native_done(Outcome::Plain);
                return Break(Some(stack));
            }
            let left = match game.dispense_item(here, facing, stack.clone()) {
                Ok(left) => left,
                Err(_) => Some(stack),
            };
            native_done(Outcome::Done);
            Break(left)
        }
    }
}
