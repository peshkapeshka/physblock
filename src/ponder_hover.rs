//! Inventory transition/hold curve from Ponder 1.0.82 PonderTooltipHandler (MIT).
//! The native parent is never closed, reopened, replaced or sent an action.
use std::{cell::RefCell, collections::HashSet};

pub const OWNER: &str = "physblock";
pub const KEY: &str = "ponder";

pub fn recipe_overlay_open() -> bool {
    #[cfg(feature = "jei")]
    {
        jei::native_route::recipe_screen_open()
    }
    #[cfg(not(feature = "jei"))]
    {
        false
    }
}

pub fn overlay_key(h: &dyn mod_api::ClientHost, key: &str) {
    let _ = crate::ponder::key(h, key);
}
pub fn overlay_click(h: &dyn mod_api::ClientHost, mouse: [f32; 2]) {
    let _ = crate::ponder::mouse(h, mouse, 0);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Parent {
    pub epoch: u64,
    pub window: i32,
    pub generation: u64,
    pub creative_tab: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hover {
    pub parent: Parent,
    pub slot: usize,
    pub subject: &'static str,
}

#[derive(Default)]
struct Hold {
    frame: Option<Hover>,
    visible: Option<Hover>,
    target: Option<Hover>,
    // Start only on an admitted fresh press, never a key held while walking.
    pressed: bool,
    progress: f32,
    active: Option<Parent>,
}
impl Hold {
    fn eligible(&self, hover: Option<Hover>) -> Option<Hover> {
        hover.filter(|h| self.visible == Some(*h))
    }
    fn press(&mut self, hover: Option<Hover>) -> bool {
        let Some(hover) = self.eligible(hover) else {
            return false;
        };
        if self.target != Some(hover) {
            self.progress = 0.;
        }
        self.target = Some(hover);
        self.pressed = true;
        true
    }
    fn step(&mut self, hover: Option<Hover>, down: bool) -> Option<&'static str> {
        let hover = self.eligible(hover);
        if self.target != hover || hover.is_none() {
            self.target = hover;
            self.pressed = false;
            self.progress = 0.;
        }
        let hover = hover?;
        if !down {
            self.pressed = false;
        }
        if self.pressed {
            if self.progress >= 1. {
                self.active = Some(hover.parent);
                self.pressed = false;
                self.progress = 0.;
                return Some(hover.subject);
            }
            self.progress = (self.progress + self.progress.max(0.25) * 0.25).min(1.);
        } else {
            self.progress = (self.progress - 0.05).max(0.);
        }
        None
    }
}

// Kept apart from Hold so closing/failing a modal cannot leak the rest of a
// consumed physical input sequence into its still-open parent.
#[derive(Default)]
struct Edges(HashSet<String>);

impl Edges {
    fn took_press(&mut self, name: String) {
        self.0.insert(name);
    }
    fn tail(&mut self, name: &str, pressed: bool, repeat: bool) -> bool {
        if pressed {
            repeat && self.0.contains(name)
        } else {
            self.0.remove(name)
        }
    }
}

thread_local! { static EDGES: RefCell<Edges> = RefCell::new(Edges::default()); }

pub fn took_press(name: String) {
    EDGES.with(|s| s.borrow_mut().took_press(name));
}
pub fn took_tail(name: &str, pressed: bool, repeat: bool) -> bool {
    EDGES.with(|s| s.borrow_mut().tail(name, pressed, repeat))
}
pub fn focus_lost() {
    EDGES.with(|s| s.borrow_mut().0.clear());
    dismiss();
}

thread_local! { static HOLD: RefCell<Hold> = RefCell::new(Hold::default()); }

pub fn subject(id: &str) -> Option<&'static str> {
    crate::ponder_story::subjects()
        .iter()
        .find(|(known, scenes)| *known == id && !scenes.is_empty())
        .map(|(known, _)| *known)
}
/// Ordinary inventory/container lookup; a borrowed stack is supplied only for
/// a tooltip really drawn at the live cursor, never for a recipe note.
pub fn stock_target(h: &dyn mod_api::ClientHost, parent: Parent, shown: Option<&mod_api::ItemStack>) -> Option<Hover> {
    crate::ponder::stock_hover::target(h, parent, shown)
}
pub fn observed(hover: Hover) {
    HOLD.with(|s| s.borrow_mut().frame = Some(hover));
}
pub(crate) fn finish_frame(focused: bool) {
    HOLD.with(|s| {
        let mut s = s.borrow_mut();
        let now = s.frame.take();
        s.visible = now.filter(|_| focused);
    });
}
pub fn press(hover: Option<Hover>) -> bool {
    HOLD.with(|s| s.borrow_mut().press(hover))
}
pub fn release() {
    HOLD.with(|s| s.borrow_mut().pressed = false);
}
pub fn tick(parent: Option<Parent>, hover: Option<Hover>, down: bool) {
    if let Some(open) = parent_of_overlay() {
        if Some(open) != parent {
            dismiss();
        }
        return;
    }
    if let Some(subject) = HOLD.with(|s| s.borrow_mut().step(hover, down)) {
        crate::ponder::inventory_subject(subject);
    }
}
pub fn parent_of_overlay() -> Option<Parent> {
    HOLD.with(|s| s.borrow().active)
}
pub fn dismiss() {
    let open = HOLD.with(|s| std::mem::take(&mut *s.borrow_mut()).active.is_some());
    if open {
        crate::ponder::clear_overlay();
    }
}
pub(crate) fn tooltip(
    h: &dyn mod_api::ClientHost,
    e: &mut mod_api::RenderTooltipGatherComponentsEvent<'_>,
) {
    let id = e.stack.item().id(h);
    let progress = HOLD.with(|s| {
        let s = s.borrow();
        let f = s.frame.filter(|f| f.subject == id)?;
        (s.active.is_none()).then_some((s.target == Some(f)).then_some(s.progress).unwrap_or(0.))
    });
    let Some(progress) = progress else { return };
    // Horizon resolves the actual bound key/mouse chord, including modifiers,
    // in the same way as its Controls screen. Unbound inputs have no prompt.
    let Some(glyph)=h.mod_input_glyph(OWNER,KEY) else {return;};
    let label=glyph.label();
    let text = if progress > 0. {
        let n = (progress * (8. / 7.) * 18.).clamp(0., 18.) as usize;
        let bar = format!("§7{}§8{}", "|".repeat(n), "|".repeat(18 - n));
        h.text_from_legacy(&bar)
            .unwrap_or_else(|_| mod_api::Text::literal(&bar))
    } else {
        mod_api::Text::translate(
            "ponder.ui.hold_to_ponder",
            vec![mod_api::Text::literal(label)],
        )
    };
    let text = match NEW_SCENES.iter().find(|(item, _)| *item == id) {
        Some((_, scene)) if !seen(|s| s.contains(*scene)) => text
            .append(mod_api::Text::literal(" "))
            .append(mod_api::Text::translate("simulated.tooltip.new_ponder", vec![]).with_style(crate::package::color("gold"))),
        _ => text,
    };
    e.elements.insert(
        e.elements.len().min(1),
        mod_api::TooltipElement::Text(text, 0xffaaaaaa),
    );
}

/// `NewPonderTooltipManager`: items of Create for which Create Simulated has another scene.
const NEW_SCENES: [(&str, &str); 3] = [
    ("create:white_sail", "simulated:symmetric_sail"),
    ("create:nozzle", "simulated:nozzle"),
    ("create:encased_fan", "simulated:nozzle"),
];
const WATCHED: &str = "ponders_watched.json";
static SEEN: std::sync::Mutex<Option<std::collections::BTreeSet<String>>> = std::sync::Mutex::new(None);

/// The scenes in `ponders_watched.json`, read the first time.
fn seen<R>(f: impl FnOnce(&mut std::collections::BTreeSet<String>) -> R) -> R {
    let mut s = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    f(s.get_or_insert_with(|| std::fs::read_to_string(WATCHED).ok().and_then(|t| mod_api::serde_json::from_str(&t).ok()).unwrap_or_default()))
}

/// The scene the original knows a file of ours by, if it is one of the new ones.
fn new_scene(file: &str) -> Option<&'static str> {
    let name = file.rsplit('/').next()?;
    NEW_SCENES.iter().map(|s| s.1).find(|s| s.strip_prefix("simulated:") == Some(name))
}

/// `setSceneWatched`.
pub(crate) fn watched(file: &str) {
    let Some(scene) = new_scene(file) else { return };
    seen(|s| {
        if s.insert(scene.to_owned())
            && let Ok(text) = mod_api::serde_json::to_string(s)
        {
            let _ = crate::cfg::replace(std::path::Path::new(WATCHED), &text);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    fn hover(slot: usize) -> Hover {
        Hover {
            parent: Parent {
                epoch: 2,
                window: 7,
                generation: 8,
                creative_tab: None,
            },
            slot,
            subject: "create:deployer",
        }
    }
    #[test]
    fn only_scenes_added_to_items_of_create_are_new() {
        assert_eq!(new_scene("physblock:flying/nozzle"), Some("simulated:nozzle"));
        assert_eq!(new_scene("physblock:flying/symmetric_sail"), Some("simulated:symmetric_sail"));
        assert_eq!(new_scene("physblock:flying/symmetric_sail_windmill"), None);
        assert_eq!(new_scene("physblock:fan_direction"), None);
    }
    #[test]
    fn swallowed_escape_and_close_click_end_without_a_parent_action() {
        let mut edges = Edges::default();
        let esc = "key.keyboard.escape";
        let left = "key.mouse.left";
        let other = "key.keyboard.q";
        edges.took_press(esc.into());
        edges.took_press(left.into());

        // A modal close or a failed load clears Hold, not the tail of input.
        assert!(edges.tail(esc, true, true));
        assert!(edges.tail(esc, true, true));
        assert!(edges.tail(left, false, false));
        assert!(!edges.tail(other, false, false));
        assert!(edges.tail(esc, false, false));
        assert!(!edges.tail(esc, true, false)); // fresh Escape belongs to the parent
        assert!(!edges.tail(esc, true, true));
        assert!(!edges.tail(left, false, false));
    }

    #[test]
    fn original_hold_rate_and_no_world_key_carryover() {
        let h = hover(2);
        let mut s = Hold {
            visible: Some(h),
            ..Default::default()
        };
        for _ in 0..20 {
            assert_eq!(s.step(Some(h), true), None);
        }
        assert!(s.press(Some(h)));
        for _ in 0..11 {
            assert_eq!(s.step(Some(h), true), None);
        }
        assert_eq!(s.step(Some(h), true), Some(h.subject));
        assert_eq!(s.active, Some(h.parent));
    }
    #[test]
    fn fails_closed_on_no_render_new_slot_and_release() {
        let h = hover(2);
        let mut s = Hold::default();
        assert!(!s.press(Some(h)));
        s.visible = Some(h);
        assert!(s.press(Some(h)));
        for _ in 0..5 {
            s.step(Some(h), true);
        }
        let p = s.progress;
        s.step(Some(h), false);
        assert!(s.progress < p);
        assert_eq!(s.step(Some(hover(3)), true), None);
        assert_eq!(s.progress, 0.);
        assert!(!s.pressed);
    }
}
