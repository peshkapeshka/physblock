// ClientTickPost recorded a genuine editable train hit with attack held.
// Only use the normal local item- and effect-aware animation, not a packet
// or a second attack. Ordinary world mining remains on the vanilla path.
fn physblock_train_mine_swing(game: &mut Game<'_>) {
    if !mod_physblock::client::take_train_mine_swing()
        || game.using.is_some()
        || game.held().is_some_and(|stack| horizon_client::spear::Kinetic::of(&stack.item).is_some())
    {
        return;
    }
    game.swing_hand(horizon_client::first_person::Hand::Main, horizon_client::first_person::SwingAnimation::DEFAULT);
}
