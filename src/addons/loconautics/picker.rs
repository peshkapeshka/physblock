//! `ScrollPickerHandler`, `ScrollMenu`, `BlockVariantPickerScreen`, `BlockVariantRegistry`: hold the key with a block
//! that has variants in the hand and turn the wheel for its colour, or click for the window with all kinds, colours
//! and wraps. Letting the key go takes the choice.

use super::ADDON;
use mod_api::serde_json;
use mod_api::{ClientHost, Compound, Tag, DrawContext, Hand, Host, ItemStack, LevelRef, LivingRef, PayloadCodec, PayloadId, PlayerRef, Registrar, ServerHost, Text, ToServer};
use std::sync::{LazyLock, Mutex, MutexGuard, OnceLock};

const MOD: &str = "physblock";
const KEY: &str = "variant_picker";
const LABEL: &str = "key.loconautics.variant_picker";
const WIDGETS: &str = "create:gui/widgets";

/// `variant_families/`: a file per family.
const FILES: [&str; 2] = [
    include_str!("../../../data/loconautics/variant_families/bolted_casing.json"),
    include_str!("../../../data/loconautics/variant_families/grate.json"),
];
/// `ColorOrder`
const ORDER: [&str; 21] = [
    "white", "light_gray", "gray", "black", "brown", "red", "orange", "yellow", "lime", "green", "cyan", "light_blue", "blue", "purple",
    "magenta", "pink", "industrial", "andesite", "brass", "copper", "zinc",
];

/// `VariantType`: one kind of block in all its colours; `materials` are the values of its property `state`.
struct Kind {
    name: String,
    state: String,
    materials: Vec<String>,
    colors: Vec<Option<String>>,
}

/// `Location`; `material` is none for a kind without wraps, and in the window for "none chosen".
#[derive(Clone, Copy, Debug, PartialEq)]
struct Place {
    family: usize,
    kind: usize,
    color: usize,
    material: Option<usize>,
}

static FAMILIES: LazyLock<Vec<Vec<Kind>>> = LazyLock::new(|| {
    let text = |v: &serde_json::Value| v.as_str().unwrap_or_default().to_owned();
    let kind = |t: &serde_json::Value| Kind {
        name: text(&t["name"]),
        state: text(&t["state"]),
        materials: t["materials"].as_array().map(|m| m.iter().map(text).collect()).unwrap_or_default(),
        colors: ORDER.iter().map(|c| t["colors"][*c].as_str().map(str::to_owned)).collect(),
    };
    FILES
        .iter()
        .filter_map(|f| serde_json::from_str::<serde_json::Value>(f).ok())
        .map(|v| v["types"].as_array().map(|t| t.iter().map(kind).collect()).unwrap_or_default())
        .collect()
});

/// `BlockVariantRegistry.locate(Block)`
fn locate(block: &str) -> Option<Place> {
    FAMILIES.iter().enumerate().find_map(|(family, kinds)| {
        kinds.iter().enumerate().find_map(|(kind, k)| {
            let color = k.colors.iter().position(|c| c.as_deref() == Some(block))?;
            Some(Place { family, kind, color, material: None })
        })
    })
}

/// `BlockVariantRegistry.locate(ItemStack)`
fn locate_stack(host: &dyn Host, stack: &ItemStack) -> Option<Place> {
    let place = locate(stack.item().id(host).as_str())?;
    let k = &FAMILIES[place.family][place.kind];
    if k.state.is_empty() {
        return Some(place);
    }
    let value = stack.components().and_then(|c| match c.as_nbt().get(&"minecraft:block_state".into()) {
        Some(Tag::Compound(s)) => match s.get(&k.state.as_str().into()) {
            Some(Tag::String(v)) => Some(v.to_string_lossy().to_string()),
            _ => None,
        },
        _ => None,
    });
    let at = value.and_then(|v| k.materials.iter().position(|m| *m == v)).unwrap_or(0);
    Some(Place { material: Some(at), ..place })
}

/// `VariantType.stack`
fn stack_of(host: &dyn Host, block: &str, material: usize, count: u32) -> Option<ItemStack> {
    let place = locate(block)?;
    let k = &FAMILIES[place.family][place.kind];
    let mut stack = crate::sawing::stack_of(host, block, count)?;
    if !k.state.is_empty() && material > 0 && let Some(value) = k.materials.get(material) {
        let state = Compound::from_iter([(k.state.as_str().into(), Tag::String(value.as_str().into()))]);
        stack.apply_components(&Compound::from_iter([("minecraft:block_state".into(), Tag::Compound(state))])).ok()?;
    }
    Some(stack)
}

/// `ScrollPickerHandler.choices`: the colours of the kind in the hand, or the kinds when it has one colour.
fn choices(at: Place) -> (Vec<Option<String>>, usize) {
    let kinds = &FAMILIES[at.family];
    let colors: Vec<usize> = (0..ORDER.len()).filter(|c| kinds[at.kind].colors[*c].is_some()).collect();
    if colors.len() >= 2 {
        let selected = colors.iter().position(|c| *c == at.color).unwrap_or(0);
        return (colors.iter().map(|c| kinds[at.kind].colors[*c].clone()).collect(), selected);
    }
    (kinds.iter().map(|k| k.colors[at.color].clone()).collect(), at.kind)
}

/// `BlockVariantRegistry.hasColorChoice`
fn has_color_choice(family: usize) -> bool {
    FAMILIES[family].iter().any(|k| k.colors.iter().flatten().count() > 1 || !k.materials.is_empty())
}

// ── server ──

/// `BlockVariantApplyPacket`
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
struct Apply {
    off_hand: bool,
    block: String,
    trim: u8,
}

static SEND: OnceLock<ToServer<Apply>> = OnceLock::new();
static ASKED: Mutex<Vec<(PlayerRef, Apply)>> = Mutex::new(Vec::new());

pub(super) fn register(r: &mut dyn Registrar) {
    r.register_key_mapping(
        mod_api::KeyRegistration::new(KEY, "key.keyboard.left.alt").label(LABEL).category("key.categories.loconautics").context(mod_api::KeyConflictContext::InGame),
    );
    let mut payloads = r.payload_handlers();
    let mut v = payloads.registrar("1");
    let _ = SEND.set(v.play_to_server_typed(PayloadId("physblock:block_variant_apply".into()), |msg: Apply, cx| {
        let p = cx.player().map_err(|e| format!("{e:?}"))?;
        let mut q = ASKED.lock().unwrap_or_else(|e| e.into_inner());
        if q.len() < 256 && msg.block.len() < 128 {
            q.push((p, msg));
        }
        Ok(())
    }));
}

/// Whether what is in the hand may become `block` with `trim`.
fn may_become(held: Place, block: &str, trim: usize) -> bool {
    locate(block).is_some_and(|new| {
        let k = &FAMILIES[new.family][new.kind];
        new.family == held.family && (k.state.is_empty() || trim == 0 || trim < k.materials.len())
    })
}

/// `BlockVariantApplyPacket.handle`, in the tick of the player's level.
pub(crate) fn run(host: &mut dyn ServerHost, level: LevelRef) {
    let mine: Vec<(PlayerRef, Apply)> = {
        let mut q = ASKED.lock().unwrap_or_else(|e| e.into_inner());
        if q.is_empty() {
            return;
        }
        let (mine, rest): (Vec<_>, Vec<_>) = q.drain(..).partition(|(p, _)| p.level(&*host) == Some(level));
        *q = rest.into_iter().filter(|(p, _)| p.level(&*host).is_some()).collect();
        mine
    };
    for (p, m) in mine {
        let hand = if m.off_hand { Hand::Off } else { Hand::Main };
        let living = LivingRef::new(p.entity());
        let Some(held) = living.hand_item(&*host, hand).filter(|_| ADDON.on()) else { continue };
        let Some(now) = locate_stack(&*host, &held) else { continue };
        if !may_become(now, &m.block, m.trim as usize) {
            continue;
        }
        let Some(new) = stack_of(&*host, &m.block, m.trim as usize, held.count()) else { continue };
        if new.is_stackable_with(&held) {
            continue;
        }
        let _ = living.set_hand_item(host, hand, Some(new));
    }
}

// ── client ──

/// `LerpedFloat` with `Chaser.EXP`
#[derive(Clone, Copy)]
struct Lerp {
    old: f32,
    now: f32,
}

impl Lerp {
    fn at(v: f32) -> Self {
        Self { old: v, now: v }
    }
    fn chase(&mut self, target: f32, speed: f32) {
        self.old = self.now;
        self.now += (target - self.now) * speed;
        if (target - self.now).abs() < 1.0 / 512.0 {
            self.now = target;
        }
    }
    fn get(self, partial: f32) -> f32 {
        self.old + (self.now - self.old) * partial
    }
}

/// `ScrollMenu`
struct Row {
    off_hand: bool,
    entries: Vec<(Option<String>, Option<ItemStack>, String)>,
    original: usize,
    selected: usize,
    idle: u32,
    open: bool,
    alpha: Lerp,
    scale: Lerp,
}

/// `BlockVariantPickerData`
struct Window {
    off_hand: bool,
    target: ItemStack,
    title: String,
    at: Place,
    ticks: u32,
    alpha: Lerp,
    scale: Lerp,
    appear: Vec<Lerp>,
    hover: Vec<Lerp>,
    under: Option<usize>,
}

/// The name of the thing in the hand: `renderSelectedItemName` shows it for two seconds.
#[derive(Default)]
struct Hint {
    shown: String,
    left: u32,
    text: Option<String>,
}

#[derive(Default)]
struct Ui {
    row: Option<Row>,
    window: Option<Window>,
    held: bool,
    hint: Hint,
    /// When the last tick was: the drawing hook of the HUD does not say how far the next one is.
    ticked: Option<std::time::Instant>,
}

static UI: LazyLock<Mutex<Ui>> = LazyLock::new(Default::default);

fn ui() -> MutexGuard<'static, Ui> {
    UI.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) fn clear() {
    *ui() = Ui::default();
}

pub(crate) fn active(h: &dyn ClientHost) -> bool {
    h.mod_screen() == Some(MOD) && ui().window.is_some()
}

fn say(h: &dyn ClientHost, key: &str, args: Vec<Text>) -> String {
    h.text_string(&Text::translate(key, args)).unwrap_or_else(|_| key.to_owned())
}

/// `pickHand`
fn in_hand(h: &dyn ClientHost) -> Option<(bool, ItemStack, Place)> {
    let p = h.local_player()?;
    let living = LivingRef::new(p.entity());
    let of = |hand| living.hand_item(h, hand).and_then(|s| locate_stack(h, &s).map(|at| (s, at)));
    of(Hand::Main).map(|(s, at)| (false, s, at)).or_else(|| of(Hand::Off).map(|(s, at)| (true, s, at)))
}

/// The physical key, also when it is a modifier itself.
fn key_down(h: &dyn ClientHost) -> bool {
    h.is_down(MOD, KEY) || h.mod_key(MOD, KEY).is_some_and(|(k, _)| h.is_key_down(&k))
}

/// `ScrollPickerHandler.tryOpen`
fn row(h: &dyn ClientHost) -> Option<Row> {
    let (off_hand, _, at) = in_hand(h)?;
    let (blocks, selected) = choices(at);
    if blocks.len() < 2 {
        return None;
    }
    let entries = blocks
        .into_iter()
        .enumerate()
        .map(|(i, b)| {
            let stack = b.as_deref().and_then(|b| stack_of(h, b, 0, 1));
            let name = stack.as_ref().map(|s| h.hover_name(s)).unwrap_or_else(|| say(h, &FAMILIES[at.family][i].name, vec![]));
            (b, stack, name)
        })
        .collect();
    Some(Row { off_hand, entries, original: selected, selected, idle: 0, open: true, alpha: Lerp::at(0.0), scale: Lerp::at(0.9) })
}

fn send(h: &mut dyn ClientHost, off_hand: bool, block: String, trim: usize) {
    if let Some(tx) = SEND.get() {
        let _ = tx.send(h, &Apply { off_hand, block, trim: trim as u8 });
    }
}

/// `pickerHint`
fn hint(h: &dyn ClientHost, stack: &ItemStack, down: bool) -> Option<String> {
    let at = locate_stack(h, stack)?;
    if choices(at).0.len() < 2 {
        return None;
    }
    let key = if has_color_choice(at.family) && down {
        say(h, "gui.loconautics.variant_picker.right_click", vec![])
    } else {
        say(h, &h.mod_key(MOD, KEY)?.0, vec![])
    };
    Some(format!("[{key}]"))
}

pub(crate) fn tick(h: &mut dyn ClientHost) {
    if active(h) {
        let down = key_down(h) || !h.window_focused();
        let mut u = ui();
        let Some(w) = u.window.as_mut() else { return };
        if down {
            w.animate();
            return;
        }
        // `confirm`
        let (off_hand, at, target) = (w.off_hand, w.at, w.target.clone());
        u.window = None;
        drop(u);
        let k = &FAMILIES[at.family][at.kind];
        let trim = at.material.unwrap_or(0);
        if let Some(block) = k.colors[at.color].clone()
            && stack_of(h, &block, trim, 1).is_some_and(|s| !s.is_stackable_with(&target))
        {
            send(h, off_hand, block, trim);
        }
        h.mod_screen_close(MOD);
        return;
    }
    if !ADDON.on() || !h.playing() {
        clear();
        return;
    }
    let down = key_down(h);
    let fresh = {
        let mut u = ui();
        u.window = None;
        u.ticked = Some(std::time::Instant::now());
        !std::mem::replace(&mut u.held, down) && down
    };
    let free = h.mod_screen().is_none();
    if fresh && free && ui().row.as_ref().is_none_or(|r| !r.open) {
        let new = row(h);
        let mut u = ui();
        if new.is_some() {
            u.row = new;
        }
    }
    // `ScrollMenuHandler.tick`
    let mut chosen = None;
    {
        let mut u = ui();
        if let Some(r) = u.row.as_mut() {
            if r.open {
                r.idle += 1;
                if !down || r.idle >= 100 {
                    if r.selected != r.original {
                        chosen = r.entries[r.selected].0.clone().map(|b| (r.off_hand, b));
                    }
                    r.open = false;
                }
            }
            r.alpha.chase(f32::from(u8::from(r.open)), if r.open { 0.5 } else { 0.4 });
            r.scale.chase(if r.open { 1.0 } else { 0.9 }, 0.5);
            if !r.open && r.alpha.now < 0.02 {
                u.row = None;
            }
        }
    }
    if let Some((off_hand, block)) = chosen {
        send(h, off_hand, block, 0);
    }
    // The hint above the name of the block in the hand.
    let main = h.local_player().and_then(|p| LivingRef::new(p.entity()).hand_item(&*h, Hand::Main));
    let name = main.as_ref().map(|s| format!("{} {}", s.item().id(&*h), h.hover_name(s))).unwrap_or_default();
    let mut u = ui();
    if name != u.hint.shown {
        u.hint.left = if name.is_empty() { 0 } else { 40 };
        u.hint.shown = name;
    } else if u.row.as_ref().is_some_and(|r| r.open) {
        u.hint.left = 40;
    } else {
        u.hint.left = u.hint.left.saturating_sub(1);
    }
    let wanted = u.hint.left > 0;
    drop(u);
    let text = main.filter(|_| wanted).and_then(|s| hint(&*h, &s, down));
    ui().hint.text = text;
}

/// `ScrollMenuHandler.onScroll`
pub(crate) fn world_scroll(h: &dyn ClientHost, dy: f64) -> bool {
    if dy == 0.0 || h.mod_screen().is_some() {
        return false;
    }
    let mut u = ui();
    let Some(r) = u.row.as_mut().filter(|r| r.open) else { return false };
    let n = r.entries.len();
    r.selected = (r.selected + if dy > 0.0 { n - 1 } else { 1 }) % n;
    r.idle = 0;
    true
}

/// `ScrollPickerHandler.tryOpenFull`: the use button with the key held.
pub(crate) fn use_button(h: &mut dyn ClientHost) -> bool {
    if SEND.get().is_none() || !ADDON.on() || h.mod_screen().is_some() || !key_down(h) {
        return false;
    }
    let Some((off_hand, target, at)) = in_hand(h).filter(|(_, _, at)| has_color_choice(at.family)) else { return false };
    let k = &FAMILIES[at.family][at.kind];
    let title = trimmed(h, &target, k, at.material.unwrap_or(0));
    if !h.mod_screen_open(MOD) {
        return false;
    }
    let slots = FAMILIES[at.family].len() + ORDER.len() + 9;
    let mut u = ui();
    u.row = None;
    u.window = Some(Window {
        off_hand,
        target,
        title,
        at,
        ticks: 0,
        alpha: Lerp::at(0.0),
        scale: Lerp::at(0.85),
        appear: vec![Lerp::at(0.6); slots],
        hover: vec![Lerp::at(1.0); slots],
        under: None,
    });
    true
}

pub(crate) fn closing() {
    ui().window = None;
}

/// `trimmedName`
fn trimmed(h: &dyn ClientHost, stack: &ItemStack, k: &Kind, trim: usize) -> String {
    let name = h.hover_name(stack);
    match k.materials.get(trim).filter(|_| trim > 0 && !k.state.is_empty()) {
        Some(m) => {
            let with = Text::translate(&format!("gui.loconautics.variant_picker.{}.{m}", k.state), vec![]);
            say(h, "gui.loconautics.variant_picker.trimmed", vec![Text::literal(name), with])
        }
        None => name,
    }
}

const SLOT: f32 = 22.0;
const STRIDE: f32 = 28.0;
const COLUMNS: usize = 6;

/// `BlockVariantPickerScreen.Layout`: the corners of the slots.
struct Layout {
    center: [f32; 2],
    width: f32,
    header: f32,
    name: f32,
    divider: f32,
    hint: f32,
    kinds: Vec<[f32; 2]>,
    colors: Vec<(usize, [f32; 2])>,
    wraps: Vec<[f32; 2]>,
}

fn layout(at: Place, [w, h]: [f32; 2]) -> Layout {
    let kinds = &FAMILIES[at.family];
    let k = &kinds[at.kind];
    let present: Vec<usize> = (0..ORDER.len()).filter(|c| k.colors[*c].is_some()).collect();
    let row = |n: usize| n as f32 * STRIDE - 6.0;
    let (p, mats) = (present.len(), k.materials.len());
    let color_h = row(p.div_ceil(COLUMNS).max(1));
    let content = row(kinds.len()).max(row(p.clamp(1, COLUMNS))).max(if mats > 0 { row(mats) } else { 0.0 });
    let height = 16.0 + 6.0 + SLOT + 30.0 + 12.0 + 18.0 + color_h + if mats > 0 { 16.0 + SLOT } else { 0.0 } + 24.0 + 28.0;
    let cx = (w / 2.0).floor();
    let top = (h / 2.0).floor() - (height / 2.0).floor();
    let line = |n: usize, y: f32| (0..n).map(move |i| [cx - (row(n) / 2.0).floor() + i as f32 * STRIDE, y]);
    let header = top + 14.0;
    let kind_y = header + 22.0;
    let name = kind_y + SLOT;
    let divider = name + 42.0;
    let color_y = divider + 18.0;
    let wrap_y = color_y + color_h + 16.0;
    let places = present.chunks(COLUMNS).enumerate().flat_map(|(r, c)| line(c.len(), color_y + r as f32 * STRIDE));
    Layout {
        center: [cx, top + (height / 2.0).floor()],
        width: content + 28.0,
        header,
        name,
        divider,
        hint: color_y + color_h + if mats > 0 { 16.0 + SLOT } else { 0.0 } + 12.0,
        kinds: line(kinds.len(), kind_y).collect(),
        colors: present.iter().copied().zip(places).collect(),
        wraps: line(mats, wrap_y).collect(),
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Slot {
    Kind(usize),
    Color(usize),
    Wrap(usize),
}

impl Slot {
    /// Its number in the lists of the animations.
    fn flat(self, kinds: usize) -> usize {
        match self {
            Slot::Kind(i) => i,
            Slot::Color(i) => kinds + i,
            Slot::Wrap(i) => kinds + ORDER.len() + i,
        }
    }
}

impl Layout {
    fn slots(&self) -> impl Iterator<Item = (Slot, [f32; 2])> + '_ {
        let kinds = self.kinds.iter().enumerate().map(|(i, p)| (Slot::Kind(i), *p));
        kinds.chain(self.colors.iter().map(|(c, p)| (Slot::Color(*c), *p))).chain(self.wraps.iter().enumerate().map(|(i, p)| (Slot::Wrap(i), *p)))
    }
    fn under(&self, [x, y]: [f32; 2]) -> Option<Slot> {
        self.slots().find(|(_, p)| x >= p[0] && x < p[0] + SLOT && y >= p[1] && y < p[1] + SLOT).map(|(s, _)| s)
    }
}

/// `selectType`, `selectColor`, `selectMaterial`
fn select(at: Place, slot: Slot) -> Place {
    let mut new = at;
    match slot {
        Slot::Kind(i) => {
            new.kind = i;
            let k = &FAMILIES[at.family][i];
            if k.colors[at.color].is_none() {
                new.color = k.colors.iter().position(Option::is_some).unwrap_or(at.color);
            }
            new.material = at.material.filter(|m| *m < k.materials.len());
        }
        Slot::Color(i) => new.color = i,
        Slot::Wrap(i) => new.material = (at.material != Some(i)).then_some(i),
    }
    new
}

impl Window {
    fn animate(&mut self) {
        self.alpha.chase(1.0, 0.6);
        self.scale.chase(1.0, 0.6);
        let kinds = FAMILIES[self.at.family].len();
        for i in 0..self.appear.len() {
            let from = if i < kinds {
                (i as f32 - (kinds as f32 - 1.0) / 2.0).abs() * 0.15
            } else if i < kinds + ORDER.len() {
                let c = i - kinds;
                ((c % COLUMNS) as f32 - 2.5).hypot((c / COLUMNS) as f32 - 1.0) * 0.15
            } else {
                (i - kinds - ORDER.len()) as f32 * 0.1
            };
            if self.ticks as f32 >= from {
                self.appear[i].chase(1.0, 0.6);
            }
            self.hover[i].chase(if self.under == Some(i) { 1.1 } else { 1.0 }, 0.6);
        }
        self.ticks += 1;
    }
}

pub(crate) fn mouse(h: &dyn ClientHost, screen: &mod_api::ScreenView<'_>, button: i32) -> bool {
    if !active(h) {
        return false;
    }
    if let Some(w) = ui().window.as_mut().filter(|_| button == 0) {
        let [x, y, ww, wh] = screen.rect;
        let m = [screen.mouse[0] - x, screen.mouse[1] - y];
        if let Some(slot) = layout(w.at, [ww, wh]).under(m) {
            w.at = select(w.at, slot);
        }
    }
    true
}

pub(crate) fn scroll(h: &dyn ClientHost, dy: f64) -> bool {
    if !active(h) || dy == 0.0 {
        return false;
    }
    if let Some(w) = ui().window.as_mut() {
        let n = FAMILIES[w.at.family].len();
        w.at = select(w.at, Slot::Kind((w.at.kind + if dy > 0.0 { n - 1 } else { 1 }) % n));
    }
    true
}

fn argb(rgb: u32, alpha: f32) -> u32 {
    (((alpha.clamp(0.0, 1.0) * 255.0).round() as u32) << 24) | rgb
}

/// Moves and grows what is drawn, as the pose of the original does.
#[derive(Clone, Copy)]
struct Zoom {
    center: [f32; 2],
    by: f32,
}

impl Zoom {
    fn at(self, p: [f32; 2]) -> [f32; 2] {
        [0, 1].map(|i| self.center[i] + (p[i] - self.center[i]) * self.by)
    }
    fn sprite(self, d: &mut dyn DrawContext, src: [f32; 4], p: [f32; 2], alpha: f32) {
        let [x, y] = self.at(p);
        d.sprite(WIDGETS, src, [x, y, src[2] * self.by, src[3] * self.by], Some(argb(0xFFFFFF, alpha)));
    }
    /// A line of text around its middle; the letters keep their size.
    fn text(self, d: &mut dyn DrawContext, text: &str, x: f32, y: f32, color: u32) {
        if color >> 24 > 3 {
            let [x, y] = self.at([x, y]);
            d.text(text, [x - (d.text_width(text) / 2.0).floor(), y], color, true);
        }
    }
    /// `TOOLBELT_SLOT` or `TOOLBELT_INACTIVE_SLOT` with the item in it, `f` times its size.
    fn slot(self, d: &mut dyn DrawContext, p: [f32; 2], stack: Option<&ItemStack>, f: f32, alpha: f32, chosen: bool) {
        let own = Zoom { center: self.at([p[0] + 11.0, p[1] + 11.0]), by: self.by * f };
        let corner = |inset: f32| [own.center[0] - 11.0 + inset, own.center[1] - 11.0 + inset];
        own.sprite(d, if stack.is_some() { [0.0, 68.0, 22.0, 22.0] } else { [52.0, 98.0, 22.0, 22.0] }, corner(0.0), alpha);
        // Items lie above all slots.
        if chosen {
            self.highlight(d, p, alpha);
        }
        if let Some(s) = stack {
            d.item_stack(s, own.at(corner(3.0)), 16.0 * own.by);
        }
    }
    fn highlight(self, d: &mut dyn DrawContext, p: [f32; 2], alpha: f32) {
        self.sprite(d, [27.0, 67.0, 24.0, 24.0], [p[0] - 1.0, p[1] - 1.0], alpha);
    }
}

/// `BlockVariantPickerScreen.render`
pub(crate) fn render(h: &dyn ClientHost, d: &mut dyn DrawContext, screen: &mod_api::ScreenView<'_>) {
    let mut u = ui();
    let Some(w) = u.window.as_mut() else { return };
    let [x, y, ww, wh] = screen.rect;
    d.fill([x, y, ww, wh], 0xD8_060606);
    let l = layout(w.at, [ww, wh]);
    let at = w.at;
    let kinds = &FAMILIES[at.family];
    let under = l.under(screen.mouse);
    w.under = under.map(|s| s.flat(kinds.len()));
    let pt = screen.partial_tick;
    let (alpha, z) = (w.alpha.get(pt), Zoom { center: l.center, by: w.scale.get(pt) });
    z.text(d, &w.title, l.center[0], l.header, argb(0xFFFFFF, alpha));
    let trim = at.material.unwrap_or(0);
    let show = |p: Place| kinds[p.kind].colors[p.color].as_deref().and_then(|b| stack_of(h, b, p.material.unwrap_or(0), 1));
    for (slot, p) in l.slots() {
        let (stack, chosen) = match slot {
            Slot::Kind(i) => (show(select(Place { material: Some(trim), ..at }, Slot::Kind(i))), i == at.kind),
            Slot::Color(c) => (show(Place { color: c, ..at }), c == at.color),
            Slot::Wrap(m) => (show(Place { material: Some(m), ..at }), Some(m) == at.material),
        };
        let i = slot.flat(kinds.len());
        let f = if chosen { 1.0 } else { w.appear[i].get(pt) * w.hover[i].get(pt) };
        z.slot(d, p, stack.as_ref(), f, alpha, chosen);
    }
    // `hoveredStack`, and `changingName`, which takes the wrap that is chosen.
    let pointed = match under {
        Some(Slot::Kind(i)) if kinds[i].colors[at.color].is_some() => Place { kind: i, ..at },
        Some(Slot::Color(c)) => Place { color: c, ..at },
        _ => at,
    };
    if let Some(s) = show(pointed) {
        let name = trimmed(h, &s, &kinds[at.kind], trim);
        z.text(d, &name, l.center[0], l.name + 16.0, argb(0xFFD700, alpha));
    }
    let [ax, ay] = z.at([l.center[0] - (l.width / 2.0).floor() + 14.0, l.divider]);
    d.fill([ax, ay, (l.width - 28.0) * z.by, z.by], argb(0x555555, alpha));
    if let Some((key, _)) = h.mod_key(MOD, KEY) {
        let hint = say(h, "gui.loconautics.variant_picker.hint", vec![Text::translate(&key, vec![])]);
        z.text(d, &hint, l.center[0], l.hint, argb(0xBBBBBB, alpha));
    }
}

/// `ScrollMenuRenderer` and the hint of `GuiSelectedItemNameMixin`
pub(crate) fn hud(h: &dyn ClientHost, d: &mut dyn DrawContext) {
    let u = ui();
    let pt = u.ticked.map_or(1.0, |t| (t.elapsed().as_secs_f32() * 20.0).min(1.0));
    let [w, gh] = d.size();
    let cx = (w / 2.0).floor();
    if u.hint.left > 0 && h.mod_screen().is_none() && let Some(text) = &u.hint.text {
        let creative = h.local_player().is_some_and(|p| p.is_creative(h) == Some(true) || p.is_spectator(h) == Some(true));
        let y = gh - 59.0 - 10.0 + if creative { 14.0 } else { 0.0 };
        let alpha = (u.hint.left as f32 / 10.0).min(1.0);
        d.text(text, [((w - d.text_width(text)) / 2.0).floor(), y], argb(0xFFD700, alpha), true);
    }
    let Some(r) = u.row.as_ref() else { return };
    let alpha = r.alpha.get(pt);
    if alpha <= 0.01 {
        return;
    }
    let y = gh - 59.0 - 16.0 - SLOT + 6.0;
    let z = Zoom { center: [cx, y + 11.0], by: r.scale.get(pt) };
    z.text(d, &r.entries[r.selected].2, cx, y - 19.0, argb(0xFFD700, alpha));
    let n = r.entries.len();
    for (i, e) in [(r.selected + n - 1) % n, r.selected, (r.selected + 1) % n].into_iter().enumerate() {
        let p = [cx - 37.0 + i as f32 * 26.0, y];
        z.sprite(d, [0.0, 68.0, 22.0, 22.0], p, alpha);
        if i == 1 {
            z.highlight(d, p, alpha);
        }
        if let Some(s) = &r.entries[e].1 {
            d.item_stack(s, z.at([p[0] + 3.0, p[1] + 3.0]), 16.0 * z.by);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn families_hold_our_blocks() {
        assert_eq!(FAMILIES.iter().map(Vec::len).collect::<Vec<_>>(), [1, 8]);
        for id in super::super::kinds_for_the_picker() {
            assert!(locate(&id).is_some(), "{id}");
        }
        assert_eq!(locate("loconautics:red_bolted_encased_shaft"), None);
        assert_eq!(locate("minecraft:stone"), None);
    }

    #[test]
    fn the_wheel_goes_through_the_colours() {
        let (blocks, at) = choices(locate("loconautics:light_gray_mesh_grate").unwrap());
        assert_eq!((blocks.len(), at), (17, 1));
        assert_eq!(blocks[16].as_deref(), Some("loconautics:industrial_mesh_grate"));
    }

    #[test]
    fn the_window_changes_one_thing_at_a_time() {
        let at = Place { material: Some(0), ..locate("loconautics:red_mesh_grate").unwrap() };
        let gold = select(at, Slot::Wrap(5));
        assert_eq!(FAMILIES[gold.family][gold.kind].materials[5], "gold");
        assert_eq!(select(gold, Slot::Wrap(5)).material, None);
        let kind = select(select(gold, Slot::Color(0)), Slot::Kind(1));
        assert_eq!(FAMILIES[kind.family][kind.kind].colors[kind.color].as_deref(), Some("loconautics:white_brace_grate"));
        assert_eq!(kind.material, Some(5));
    }

    #[test]
    fn slots_do_not_overlap_and_answer_to_the_mouse() {
        let at = Place { material: Some(0), ..locate("loconautics:red_mesh_grate").unwrap() };
        let l = layout(at, [640.0, 360.0]);
        assert_eq!((l.kinds.len(), l.colors.len(), l.wraps.len()), (8, 17, 9));
        for (slot, p) in l.slots() {
            assert_eq!(l.under([p[0] + 21.0, p[1] + 21.0]), Some(slot));
        }
        assert_eq!(l.under([1.0, 1.0]), None);
    }

    #[test]
    fn only_the_same_family_may_be_asked_for() {
        let held = locate("loconautics:red_mesh_grate").unwrap();
        assert!(may_become(held, "loconautics:blue_plain_grate", 8));
        assert!(!may_become(held, "loconautics:blue_plain_grate", 9));
        assert!(!may_become(held, "loconautics:blue_bolted_casing", 0));
        assert!(!may_become(held, "minecraft:diamond_block", 0));
    }
}
