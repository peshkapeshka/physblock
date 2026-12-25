// Use the pick action itself, while its tick's targeting result is current.
// Game::pick() alone cannot be this hook: it is also used every frame and its
// vanilla result can be a deliberate miss when a moving body is in front.
fn physblock_moving_pick_input(
    input: &mut RemoteInputWorld<'_, '_>,
) -> ::core::ops::ControlFlow<()> {
    let game = &mut *input.0;
    let ctrl = game.has_control_down();
    if mod_physblock::moving_pick::press(game, ctrl) {
        ::core::ops::ControlFlow::Break(())
    } else {
        ::core::ops::ControlFlow::Continue(())
    }
}
