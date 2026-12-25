fn physblock_tree_fertilizer(
    game: &mut Game<'_>,
    level: LevelRef,
    pos: [i32; 3],
) -> ::core::ops::ControlFlow<bool> {
    let Some(request) = mod_physblock::tree_fertilizer::take_request(level, pos) else {
        return ::core::ops::ControlFlow::Continue(());
    };
    if !game.native_level_write_allowed(level, pos)
        || game.dim.key() != level.dimension()
        || game.world_debug
    {
        return ::core::ops::ControlFlow::Break(false);
    }
    ::core::ops::ControlFlow::Break(self::fnr_tree_fertilizer::execute(
        game, level, pos, request,
    ))
}
