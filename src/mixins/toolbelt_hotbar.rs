// Create 6.0.10 RadialToolboxMenu.keyPressed (MIT). The stock Controls
// bindings stay in Horizon; no reading of options.txt or alternate entry.
fn physblock_toolbelt_hotbar(
    game: &Game<'_>,
    screen: &ScreenView<'_>,
    key: &str,
    repeat: bool,
    modifiers: u32,
    canceled: &mut bool,
) -> ::core::ops::ControlFlow<()> {
    if game.mod_screen() != Some("physblock") || !mod_physblock::toolbox_radial_has_view() {
        return ::core::ops::ControlFlow::Continue(());
    }
    let index = mod_physblock::toolbox_hotbar_slot(&mut |mapping| game.settings.keys.get(mapping) == key);
    mod_physblock::with_toolbelt_hotbar_key(index, &mut || {
        game.fire_screen_key_pressed_pre(screen, key, repeat, modifiers, canceled);
    });
    ::core::ops::ControlFlow::Break(())
}
