fn physblock_stock_track_outline(
    game: &Game<'_>,
    pos: [i32; 3],
    state: BlockStateId,
    canceled: &mut bool,
) {
    if *canceled || !game.border.contains(f64::from(pos[0]), f64::from(pos[2])) {
        return;
    }
    use crate::game::api_values::TryIntoApi;
    let Ok(state) = state.try_into_api() else {
        return;
    };
    let width = game.renderer.as_ref().map_or(1920, |r| r.config.width);
    *canceled = mod_physblock::create_outlines::stage_track(
        game,
        pos,
        state,
        horizon_client::gfx::outline_width(width),
    );
}
