//! Create 6.0.10 TreesDreamWorld, in the native game mirror (not a mod module).
use crate::game::api_values::{TryIntoApi, TryIntoEngine};
use horizon_core::{position::BlockPos, random::LegacyRandom};
use horizon_world::{
    level::{BlockEntityNeighbors, LevelAccess, Ticks},
    registry::BlockStateId,
};
use std::collections::{BTreeMap, BTreeSet};

struct Dream {
    soil: BlockStateId,
    air: BlockStateId,
    podzol: BlockStateId,
    seeds: BTreeMap<[i32; 3], BlockStateId>,
    writes: BTreeMap<[i32; 3], BlockStateId>,
    aborted: bool,
    random: LegacyRandom,
    // isBonemealSuccess consumes one next_float. The actual generator's
    // random stream must start at the variant selection, not at this roll.
    success_rng: Option<LegacyRandom>,
    roll: LegacyRandom,
}
impl Dream {
    fn baseline(&self, pos: [i32; 3]) -> BlockStateId {
        if pos[1] <= 9 {
            self.soil
        } else {
            self.seeds.get(&pos).copied().unwrap_or(self.air)
        }
    }
}

impl BlockEntityNeighbors for Dream {}
impl LevelAccess for Dream {
    fn block_state(&self, from: BlockPos) -> BlockStateId {
        if from.y <= 9 {
            return self.soil;
        }
        let coord = [from.x, from.y, from.z];
        self.writes
            .get(&coord)
            .copied()
            .unwrap_or_else(|| self.baseline(coord))
    }
    fn is_loaded(&self, _: BlockPos) -> bool {
        true
    }
    fn set_raw(&mut self, at: BlockPos, state: BlockStateId) -> Option<BlockStateId> {
        let pos = [at.x, at.y, at.z];
        if !mod_physblock::tree_fertilizer::bounded(pos)
            || (!self.writes.contains_key(&pos)
                && self.writes.len() >= mod_physblock::tree_fertilizer::maximum_writes())
        {
            self.aborted = true;
            return None;
        }
        let old = self.block_state(at);
        if state != self.podzol {
            self.writes.insert(pos, state);
        }
        Some(old)
    }
    fn min_y(&self) -> i32 {
        -64
    }
    fn max_y(&self) -> i32 {
        49
    }
    fn game_time(&self) -> i64 {
        0
    }
    fn sky_light(&self, _: BlockPos) -> i32 {
        15
    }
    fn random(&mut self) -> &mut LegacyRandom {
        if let Some(one) = self.success_rng.take() {
            self.roll = one;
            &mut self.roll
        } else {
            &mut self.random
        }
    }
}

fn simulate(game: &mut super::Game<'_>, level: mod_api::LevelRef, p: [i32; 3]) -> bool {
    let b = game.res.behaviours();
    let at = BlockPos::new(0, 10, 0);
    let state = game.world.block(p[0], p[1], p[2]);
    let table = &b.table;
    let named = |id: &str| table.block_by_name(id).map(|id| table.default_state(id));
    let (Some(air), Some(podzol), Some(dirt), Some(features)) = (
        named("minecraft:air"),
        named("minecraft:podzol"),
        named("minecraft:dirt"),
        b.live_features(),
    ) else {
        return false;
    };
    if b.bone_meal_spreads(state) != Some(false)
        || !b
            .tag("minecraft:saplings")
            .is_some_and(|s| s.contains(table.block(state)))
        || features.configured("minecraft:oak").is_none()
    {
        return false;
    }
    let seed = table.set_int(state, b.props.stage, 1);
    let mut soil = game.world.block(p[0], p[1] - 1, p[2]);
    if b.tag("minecraft:dirt")
        .is_some_and(|s| s.contains(table.block(soil)))
    {
        soil = dirt;
    }
    let before = (&*game.world.random).into();
    let mut dream = Dream {
        soil,
        air,
        podzol,
        seeds: BTreeMap::new(),
        writes: BTreeMap::new(),
        aborted: false,
        random: (*game.world.random).clone(),
        success_rng: None,
        roll: LegacyRandom::from_state(0),
    };
    for x in -1..=1 {
        for z in -1..=1 {
            let near = [p[0] + x, p[1], p[2] + z];
            // A one-block chunk boundary must not turn an unknown 2x2 into
            // a different tree. This only examines already present terrain.
            if !game.world.loaded(near[0], near[2]) {
                return false;
            }
            let sample = game.world.block(near[0], near[1], near[2]);
            if table.block(sample) == table.block(seed) {
                dream.seeds.insert([x, 10, z], seed);
            }
        }
    }
    let check = b.is_valid_bonemeal_target(&mut dream, at, false);
    dream.random = (*game.world.random).clone();
    dream.success_rng = Some(LegacyRandom::from_state(0));
    let _ = b.grow_crop(&mut dream, &mut Ticks::default(), at, Some(check));
    if dream.aborted {
        return false;
    }

    let tagged = |state, tag: &str| b.tag(tag).is_some_and(|s| s.contains(table.block(state)));
    let mut plan = Vec::with_capacity(dream.writes.len());
    let ticks = Ticks::default();
    let signals = b.signals(&dream, &ticks);
    for (&[x, y, z], &s) in &dream.writes {
        // A seed inserted solely to find a 2x2, or restored by vanilla
        // after failed growth, is not a changed real-world sapling.
        if s == dream.baseline([x, y, z]) {
            continue;
        }
        // The installed game's feature registry is extensible, but this tool
        // brings out regular tree cells, never arbitrary datapack block data.
        let name = table.name(s);
        if !(b.is_air(s)
            || name.starts_with("minecraft:")
                && (tagged(s, "minecraft:logs")
                    || tagged(s, "minecraft:leaves")
                    || tagged(s, "minecraft:dirt"))
            || matches!(
                name,
                "minecraft:vine"
                    | "minecraft:cocoa"
                    | "minecraft:bee_nest"
                    | "minecraft:mangrove_propagule"
                    | "minecraft:mangrove_roots"
                    | "minecraft:muddy_mangrove_roots"
                    | "minecraft:moss_carpet"
                    | "minecraft:rooted_dirt"
                    | "minecraft:hanging_roots"
                    | "minecraft:water"
                    | "minecraft:pale_hanging_moss"
                    | "minecraft:creaking_heart"
            ))
        {
            return false;
        }
        let Ok(api) = s.try_into_api() else {
            return false;
        };
        let conductive = signals.is_redstone_conductor(s, BlockPos::new(x, y, z));
        plan.push(([p[0] + x, p[1] + y - 10, p[2] + z], api, conductive));
    }
    mod_physblock::tree_fertilizer::complete(level, p, plan, before, (&dream.random).into())
}

pub fn execute(
    game: &mut super::Game<'_>,
    level: mod_api::LevelRef,
    at: [i32; 3],
    request: mod_physblock::tree_fertilizer::Request,
) -> bool {
    use mod_physblock::tree_fertilizer::{Request, acknowledge, maximum_writes};
    match request {
        Request::Plan => simulate(game, level, at),
        Request::Stage(writes, before, after) => {
            // SDK level.set_block/destroy_block are eager, even inside HostTransaction.
            // This native bridge instead uses Horizon's real tentative world-state journal.
            // Only our own root frame may publish drops; an outer savepoint is refused.
            let current: (u64, Option<f64>) = (&*game.world.random).into();
            if game.transactions.len() != 1 || writes.len() > maximum_writes() || current != before
            {
                return false;
            }
            let mut seen = BTreeSet::new();
            let mut checked = Vec::with_capacity(writes.len());
            for (pos, old, new) in writes {
                let (Ok(old), Ok(new)): (Result<BlockStateId, _>, Result<BlockStateId, _>) =
                    (old.try_into_engine(&()), new.try_into_engine(&()))
                else {
                    return false;
                };
                if !seen.insert(pos)
                    || !mod_physblock::tree_fertilizer::bounded([
                        pos[0].saturating_sub(at[0]),
                        pos[1].saturating_sub(at[1]).saturating_add(10),
                        pos[2].saturating_sub(at[2]),
                    ])
                    || !game.native_level_write_allowed(level, pos)
                    || game.world.block(pos[0], pos[1], pos[2]) != old
                    || game.world.block_entities.stateful_entity(old.0)
                    || crate::game::spill::saved_entity(&game.world, pos).is_some()
                    || game
                        .world
                        .block_entities
                        .get(&(pos[0], pos[1], pos[2]))
                        .is_some()
                {
                    // Never discard an inventory, spawner, carried block, or other saved
                    // state merely to get growth through it. No write has happened yet.
                    return false;
                }
                checked.push((pos, new));
            }
            for (pos, new) in checked {
                if !game.journal_set_block(pos, new) {
                    return false;
                }
            }
            if !acknowledge(level, at) {
                return false;
            }
            // No remaining fallible step before the root frame closes successfully.
            *game.world.random = LegacyRandom::from(after);
            true
        }
        Request::PublishDrops(writes) => {
            if !game.transactions.is_empty() || writes.len() > maximum_writes() {
                return false;
            }
            let drop_resources = game.level_rules().block_drops;
            game.with_level(|b, live, _ticks| {
                for (pos, old, _new) in writes {
                    let Ok(old): Result<BlockStateId, _> = old.try_into_engine(&()) else {
                        continue;
                    };
                    let p = BlockPos::new(pos[0], pos[1], pos[2]);
                    // A neighbor callback could have reverted this cell as the
                    // journal committed. Never pay out a still-standing block.
                    if b.is_air(old) || live.block_state(p) == old {
                        continue;
                    }
                    if drop_resources {
                        live.drop_resources_now(p, old);
                    }
                }
            });
            acknowledge(level, at)
        }
    }
}
