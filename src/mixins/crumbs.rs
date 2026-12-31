fn physblock_crumbs(game: &Game<'_>, state: BlockStateId, pos: [i32; 3]) -> std::ops::ControlFlow<Option<(String, u32)>> {
    // У копикетов пустая модель, и спрайта для крошек игра в ней не находит: ломались они молча.
    let data = match game.world.block_entities.get(&(pos[0], pos[1], pos[2])) {
        Some(horizon_client::containers::BlockEntity::Mod(entity)) => Some(&entity.nbt),
        _ => None,
    };
    let Some(shown) = mod_physblock::client::crumbs(&game.res.facts().get(state).name, data) else {
        return std::ops::ControlFlow::Continue(());
    };
    match horizon_client::block_sprites::parse_state(&game.pack.assets.registry, &shown) {
        Some(shown) if shown != state => std::ops::ControlFlow::Break(game.particle_sprite(shown, pos)),
        _ => std::ops::ControlFlow::Continue(()),
    }
}
