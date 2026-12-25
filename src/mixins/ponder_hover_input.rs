fn physblock_ponder_hover_input(
    game: &mut Game<'_>,
    event: &WindowEvent,
) -> ::core::ops::ControlFlow<()> {
    if crate::game::fnr_physblock_ponder_hover::input(game, event) {
        // Перехваченное событие игра дальше не видит: какие клавиши и кнопки зажаты, отмечаем сами.
        match event {
            WindowEvent::KeyboardInput { event, .. } => {
                if let winit::keyboard::PhysicalKey::Code(key) = event.physical_key {
                    if event.state == winit::event::ElementState::Pressed {
                        game.physical_keys.insert(key);
                    } else {
                        game.physical_keys.remove(&key);
                    }
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                if *state == winit::event::ElementState::Pressed {
                    game.raw_physical_buttons.insert(*button);
                    game.physical_buttons.insert(*button);
                } else {
                    game.raw_physical_buttons.remove(button);
                    game.physical_buttons.remove(button);
                }
            }
            _ => {}
        }
        ::core::ops::ControlFlow::Break(())
    } else {
        ::core::ops::ControlFlow::Continue(())
    }
}
