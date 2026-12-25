fn physblock_manual_application(
    game: &mut Game<'_>,
    level: LevelRef,
    pos: [i32; 3],
    state: BlockStateId,
) -> ::core::ops::ControlFlow<Result<bool, mod_api::LevelWriteError>> {
    use crate::game::api_values::{TryIntoApi, TryIntoEngine};
    use ::core::ops::ControlFlow::{Break, Continue};
    let Ok(old) = state.try_into_api() else {
        return Continue(());
    };
    let Some(new) = mod_physblock::manual_application::take_native(level, pos, old) else {
        return Continue(());
    };
    let Ok(new): Result<BlockStateId, _> = new.try_into_engine(&()) else {
        return Break(Ok(false));
    };
    if game.transactions.len() != 1
        || game.world_debug
        || !game.native_level_write_allowed(level, pos)
        || game.dim.key() != level.dimension()
        || game.world.block(pos[0], pos[1], pos[2]) != state
        || state == new
        || game.world.block_entities.stateful_entity(state.0)
        || game.world.block_entities.stateful_entity(new.0)
        || crate::game::spill::saved_entity(&game.world, pos).is_some()
        || game
            .world
            .block_entities
            .get(&(pos[0], pos[1], pos[2]))
            .is_some()
    {
        return Break(Ok(false));
    }
    Break(Ok(game.journal_set_block(pos, new)))
}
