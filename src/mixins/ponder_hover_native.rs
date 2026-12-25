// In the exact client's game module, reading native screen/keyboard state only.
use super::{Game, api_values::TryIntoApi};
use horizon_client::{creative::Creative, hud::HudBatch, items::ItemStack, keybinds};
use mod_physblock::ponder_hover as hover;
use winit::{
    event::{ElementState, WindowEvent},
    keyboard::PhysicalKey,
};

fn edge(event: &WindowEvent) -> Option<(String, bool, bool)> {
    let (name, pressed, repeat) = match event {
        WindowEvent::KeyboardInput { event, .. } => {
            let PhysicalKey::Code(k) = event.physical_key else {
                return None;
            };
            (
                keybinds::key_name(k)?.to_owned(),
                event.state == ElementState::Pressed,
                event.repeat,
            )
        }
        WindowEvent::MouseInput { state, button, .. } => (
            keybinds::mouse_name(*button),
            *state == ElementState::Pressed,
            false,
        ),
        _ => return None,
    };
    Some((name, pressed, repeat))
}

fn parent(game: &Game<'_>) -> Option<hover::Parent> {
    if !matches!(
        game.screen,
        super::Screen::Inventory | super::Screen::Creative
    ) || !game.focused
        || game.title.is_some()
        || game.screen_over_playing()
        || game.remote_loading()
        || game.native_screen_shown()
        || hover::recipe_overlay_open()
    {
        return None;
    }
    let remote = game.remote.as_ref()?;
    let epoch = game.native_lifecycle.epoch()?.get();
    Some(hover::Parent {
        epoch,
        window: remote.menu.as_ref().map_or(0, |(window, _)| *window),
        generation: remote.menu.generation,
        creative_tab: (game.screen == super::Screen::Creative)
            .then_some(game.creative_screen.selected),
    })
}

fn stable_pointer(game: &Game<'_>) -> bool {
    game.carried.is_none()
        && game.inv_drag.is_none()
        && game.drag_button.is_none()
        && !game.creative_screen.scrolling
}
/// Only Creative exposes a scrolled catalog instead of the stock menu slot IDs.
fn creative_slot(game: &Game<'_>, parent: hover::Parent) -> Option<(usize, ItemStack)> {
    parent.creative_tab?;
    let r = game.renderer.as_ref()?;
    let batch = HudBatch::new(
        [r.config.width, r.config.height],
        game.settings.gui_scale_inputs(),
    );
    let (x, y) = game.cursor.input();
    let slot = game.slot_at(&batch, x, y)?;
    let stack = if parent.creative_tab.is_some()
        && (Creative::DISPLAY..Creative::DISPLAY + 45).contains(&slot)
    {
        game.creative_screen.display_window(&game.pack.names).stack(slot)?.clone()
    } else {
        game.slot_view(slot)?
    };
    (stack.count != 0).then_some((slot, stack))
}

fn hovered(game: &Game<'_>, parent: hover::Parent) -> Option<hover::Hover> {
    if !stable_pointer(game) {
        return None;
    }
    if parent.creative_tab.is_none() {
        return hover::stock_target(game, parent, None);
    }
    let (slot, stack) = creative_slot(game, parent)?;
    let subject = hover::subject(&stack.item)?;
    Some(hover::Hover {
        parent,
        slot,
        subject,
    })
}

pub fn observe(game: &Game<'_>, displayed: &ItemStack, at: [f32; 2]) {
    // Only the actual drawn item tooltip of this actual slot, not a GUI item
    // drawn elsewhere, a hidden backing inventory, a recipe note or an icon.
    if game.cursor.pixel() != (at[0], at[1]) {
        return;
    }
    let Some(parent) = parent(game) else { return };
    if !stable_pointer(game) {
        return;
    }
    if parent.creative_tab.is_none() {
        let Ok(stack) = displayed.try_into_api() else {
            return;
        };
        if let Some(hit) = hover::stock_target(game, parent, Some(&stack)) {
            hover::observed(hit);
        }
        return;
    }
    let Some((slot, stack)) = creative_slot(game, parent) else {
        return;
    };
    if stack != *displayed {
        return;
    }
    if let Some(subject) = hover::subject(&stack.item) {
        hover::observed(hover::Hover {
            parent,
            slot,
            subject,
        });
    }
}

fn bind(game: &Game<'_>) -> Option<String> {
    let (name, required) = game.mod_key(hover::OWNER, hover::KEY)?;
    ((game.modifiers().bits & required.bits) == required.bits).then_some(name)
}

pub fn tick(game: &mut Game<'_>) {
    let parent = parent(game).filter(|_| !game.text_field_focused());
    let target = parent.and_then(|p| hovered(game, p));
    let down = bind(game).is_some_and(|key| {
        keybinds::key_code(&key).is_some_and(|k| game.physical_keys.contains(&k))
            || keybinds::mouse_button(&key).is_some_and(|b| game.physical_buttons.contains(&b))
    });
    hover::tick(parent, target, down);
}

pub fn input(game: &mut Game<'_>, event: &WindowEvent) -> bool {
    if matches!(event, WindowEvent::Focused(false)) {
        hover::focus_lost();
        return false; // let the game release its actual held inputs.
    }
    let edge = edge(event);
    if let Some((name, pressed, repeat)) = &edge
        && hover::took_tail(name, *pressed, *repeat)
    {
        if !*pressed
            && game
                .mod_key(hover::OWNER, hover::KEY)
                .is_some_and(|(bound, _)| bound == *name)
        {
            hover::release();
        }
        return true;
    }
    let parent = parent(game).filter(|_| !game.text_field_focused());
    if let Some(active) = hover::parent_of_overlay() {
        if parent != Some(active) {
            hover::dismiss();
            return false;
        }
        if let Some((name, true, false)) = &edge {
            hover::took_press(name.clone());
        }
        return match event {
            WindowEvent::KeyboardInput { event, .. } => {
                if event.state == ElementState::Pressed
                    && !event.repeat
                    && let PhysicalKey::Code(k) = event.physical_key
                    && let Some(name) = keybinds::key_name(k)
                {
                    if name == "key.keyboard.escape" {
                        hover::dismiss();
                    } else {
                        mod_physblock::ponder_hover::overlay_key(game, name);
                    }
                }
                true
            }
            WindowEvent::MouseInput { state, button, .. } => {
                if *state == ElementState::Pressed && *button == winit::event::MouseButton::Left {
                    mod_physblock::ponder_hover::overlay_click(
                        game,
                        game.cursor.input().into(),
                    );
                }
                true
            }
            WindowEvent::MouseWheel { .. } | WindowEvent::Ime(_) => true,
            // Keep the cursor, modifiers, redraws and focus housekeeping native.
            _ => false,
        };
    }
    let Some(parent) = parent else { return false };
    if game.pad_synthetic_input() {
        return false;
    }
    let Some((name, pressed, repeat)) = edge else {
        return false;
    };
    if !pressed || repeat || bind(game).as_deref() != Some(name.as_str()) {
        return false;
    }
    if !hover::press(hovered(game, parent)) {
        return false;
    }
    hover::took_press(name);
    true
}
