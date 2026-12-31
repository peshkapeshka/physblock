fn physblock_guest_target(game: &Game<'_>) -> ::core::ops::ControlFlow<Option<CrosshairTarget>> {
    use crate::game::api_values::TryIntoApi;
    use ::core::ops::ControlFlow::{Break, Continue};
    let owner = mod_api::content::crash::current_native_mod();
    // Ответ игры — той же функцией: на второй вызов мы молчим.
    let Some(target) = mod_physblock::native_use::guest_asks(owner, || game.crosshair_target()) else { return Continue(()) };
    let at = match &target {
        Some(CrosshairTarget::Block { hit, .. }) => Some(hit.point),
        Some(CrosshairTarget::Entity { point, .. }) => Some(*point),
        _ => None,
    };
    // Без мира и игрока игра не отвечает сама — и мы молчим.
    let Some((eye, _)) = game.player.as_ref().and_then(|_| game.aim()) else { return Break(target) };
    let Some(hit) = mod_physblock::native_use::guest_target(eye, at) else { return Break(target) };
    let [x, y, z] = hit.pos;
    let Ok(state) = game.world.block(x, y, z).try_into_api() else { return Break(target) };
    let seen = crate::game::Hit { pos: hit.pos, face: hit.face, point: hit.point, inside: false };
    Break(Some(CrosshairTarget::Block { pos: horizon_core::position::BlockPos::new(x, y, z), state, hit: seen.native() }))
}
