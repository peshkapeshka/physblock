//! `LinkedTypewriterBlock`: a keyboard whose keys transmit redstone link frequencies while a player
//! sits at it. The windows are in `typewriter_ui`.

use super::typewriter_ui as window;
use super::*;
use crate::createui::{UI_SIM, UiMsg};
use crate::redlink::Frequency;
use mod_api::{HostSide, ItemStack, KeyAction, PlayerRef, SoundPlay, SoundSource, Text};

pub(crate) const ID: &str = "simulated:linked_typewriter";
const CONTROLLER: &str = "create:linked_controller";
pub(super) const KEYS: &str = "Keys";
const TYPED: &str = "typedEntry";
const BE_DATA: &str = "minecraft:block_entity_data";
const KEY: &str = "simulated:block/linked_typewriter/key";
const SPACEBAR: &str = "simulated:block/linked_typewriter/key_spacebar";
const ESCAPE: i32 = 256;

/// What a message (`UiMsg::c`) asks for.
const OP_KEY: i32 = 0;
const OP_LEAVE: i32 = 1;
const OP_COPY: i32 = 2;
const OP_BIND: i32 = 3;

/// One bound key (`LinkedTypewriterEntries.KeyboardEntry`).
#[derive(Clone)]
pub(super) struct Entry {
    pub code: i32,
    pub items: [Option<ItemStack>; 2],
}

pub(super) fn read_keys(host: &dyn Host, data: &Compound) -> Vec<Entry> {
    let Some(Tag::List(list)) = data.get(&KEYS.into()) else { return Vec::new() };
    let mut out = Vec::new();
    for t in list.iter() {
        let Tag::Compound(c) = t else { continue };
        let item = |k: &str| match c.get(&k.into()) {
            Some(Tag::Compound(s)) if !s.is_empty() => ItemStack::from_nbt(host, s),
            _ => None,
        };
        put_key(&mut out, Entry { code: int(c, "GLFWKey", -1), items: [item("FirstItem"), item("SecondItem")] });
    }
    out
}

/// `LinkedHashMap.put`: a known key keeps its place.
pub(super) fn put_key(keys: &mut Vec<Entry>, e: Entry) {
    match keys.iter_mut().find(|k| k.code == e.code) {
        Some(k) => *k = e,
        None => keys.push(e),
    }
}

pub(super) fn save_keys(host: &dyn Host, keys: &[Entry]) -> Tag {
    let item = |s: &Option<ItemStack>| {
        let one = s.clone().and_then(|mut s| s.set_count(1).ok().map(|_| s));
        Tag::Compound(one.and_then(|s| s.to_nbt(host)).unwrap_or_default())
    };
    Tag::List(
        keys.iter()
            .map(|e| {
                let mut c = Compound::new();
                c.insert("FirstItem".into(), item(&e.items[0]));
                c.insert("SecondItem".into(), item(&e.items[1]));
                c.insert("GLFWKey".into(), Tag::Int(e.code));
                Tag::Compound(c)
            })
            .collect(),
    )
}

// ───────────────────────── server ─────────────────────────

struct Use {
    player: u128,
    /// The middle of the block in the world.
    at: DVec3,
    /// The keys held, and what they transmit.
    pressed: Vec<(i32, Option<[Frequency; 2]>)>,
}

static USES: LazyLock<Mutex<HashMap<Cell, Use>>> = LazyLock::new(Default::default);

fn uses<R>(f: impl FnOnce(&mut HashMap<Cell, Use>) -> R) -> R {
    f(&mut USES.lock().unwrap_or_else(|e| e.into_inner()))
}

pub(super) fn clear_server() {
    uses(HashMap::clear);
}

/// Where this pair of frequencies is transmitted from.
pub(crate) fn sources(dim: &str, freq: &[Frequency; 2]) -> Vec<DVec3> {
    uses(|m| m.iter().filter(|((d, _), u)| d == dim && u.pressed.iter().any(|(_, f)| f.as_ref() == Some(freq))).map(|(_, u)| u.at).collect())
}

pub(crate) fn power(dim: &str, at: DVec3, freq: &[Frequency; 2], range: f64) -> i32 {
    if sources(dim, freq).into_iter().any(|p| p.distance_squared(at) < range * range) { 15 } else { 0 }
}

/// The same in any dimension, for a train's schedule.
pub(crate) fn transmits(freq: &[Frequency; 2]) -> bool {
    uses(|m| m.values().any(|u| u.pressed.iter().any(|(_, f)| f.as_ref() == Some(freq))))
}

pub(super) fn output(dim: &str, pos: IVec3) -> i32 {
    if uses(|m| m.contains_key(&(dim.to_owned(), pos))) { 15 } else { 0 }
}

fn title(host: &dyn ServerHost, level: LevelRef, pos: IVec3) -> Text {
    host.block_entity(level, pos.to_array())
        .and_then(|b| b.data(host))
        .and_then(|d| custom_name(&d))
        .map_or_else(|| Text::translate("simulated.linked_typewriter.title", Vec::new()), |n| Text::literal(crate::filters::plain_text(&n)))
}

fn custom_name(data: &Compound) -> Option<Tag> {
    match data.get(&"components".into()) {
        Some(Tag::Compound(c)) => c.get(&"minecraft:custom_name".into()).cloned(),
        _ => None,
    }
}

fn say(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, player: PlayerRef, key: &str) {
    let name = title(&*host, level, pos);
    let _ = player.action_bar(host, Text::translate(format!("simulated.linked_typewriter.{key}").as_str(), vec![name]));
}

fn chime(host: &mut dyn ServerHost, dim: &str, pos: IVec3, sound: &str) {
    let pitch = 0.95 + 0.1 * crate::fx::rand() as f32;
    create::play_at_pub(host, dim, sound, pos.as_dvec3() + 0.5, 1.0, pitch);
}

/// `checkAndStartUsing`.
fn start(host: &mut dyn ServerHost, level: LevelRef, dim: &str, pos: IVec3, player: PlayerRef) -> bool {
    let cell = (dim.to_owned(), pos);
    if uses(|m| m.contains_key(&cell)) {
        return false;
    }
    let before: Vec<Cell> = uses(|m| m.iter().filter(|(_, u)| u.player == player.uuid()).map(|(c, _)| c.clone()).collect());
    for (d, p) in before {
        if let Some(l) = level_of(&*host, &d) {
            leave(host, l, &d, p);
        }
    }
    uses(|m| m.insert(cell, Use { player: player.uuid(), at: crate::plot::seen_center(pos), pressed: Vec::new() }));
    chime(host, dim, pos, "create:controller_put");
    say(host, level, pos, player, "start_controlling");
    true
}

/// `disconnectUser`.
fn leave(host: &mut dyn ServerHost, level: LevelRef, dim: &str, pos: IVec3) {
    let Some(u) = uses(|m| m.remove(&(dim.to_owned(), pos))) else { return };
    chime(host, dim, pos, "simulated:block.linked_typewriter.ding");
    if let Some(p) = host.player(u.player) {
        say(host, level, pos, p, "stop_controlling");
    }
}

fn mine(dim: &str, pos: IVec3, player: u128) -> bool {
    uses(|m| m.get(&(dim.to_owned(), pos)).is_some_and(|u| u.player == player))
}

pub(super) fn click(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, held: &str, sneaking: bool, click: &mod_api::BlockClick<'_>) -> bool {
    let (Some(player), Some(dim)) = (host.player(click.player), level.dimension().id(&*host).map(|d| d.as_str().to_owned())) else { return false };
    if holds(&*host, player.entity(), CONTROLLER) {
        // The keys come from the player's game, which knows the movement keys.
        return true;
    }
    if !(held.is_empty() || held == "minecraft:air") || click.hand != Hand::Main {
        return false;
    }
    if start(host, level, &dim, pos, player) {
        if sneaking {
            crate::filters::open_typewriter(host, player, dim, pos);
        }
        return true;
    }
    if mine(&dim, pos, player.uuid()) {
        leave(host, level, &dim, pos);
        return true;
    }
    false
}

fn holds(host: &dyn Host, e: mod_api::EntityRef, item: &str) -> bool {
    let living = mod_api::LivingRef::new(e);
    [Hand::Main, Hand::Off].into_iter().any(|h| living.hand_item(host, h).is_some_and(|s| s.count() > 0 && s.item().id(host) == item))
}

/// The window stays open while its player uses the typewriter and is near it.
pub(crate) fn allowed(host: &dyn ServerHost, player: PlayerRef, dim: &str, pos: IVec3) -> Option<LevelRef> {
    let level = player.entity().level(host)?;
    (level.dimension().id(host)? == dim && mine(dim, pos, player.uuid())).then_some(level)
}

/// The window was closed.
pub(crate) fn closed(host: &mut dyn ServerHost, player: PlayerRef, dim: &str, pos: IVec3) {
    if let Some(level) = level_of(&*host, dim).filter(|_| mine(dim, pos, player.uuid())) {
        leave(host, level, dim, pos);
    }
}

/// `TypewriterKeySavePacket`.
pub(crate) fn save(host: &mut dyn ServerHost, player: PlayerRef, dim: &str, pos: IVec3, bytes: &[u8]) {
    let Some(level) = allowed(&*host, player, dim, pos) else { return };
    let Ok((Tag::Compound(sent), _)) = Tag::from_network_bytes(bytes, None) else { return };
    let mut keys = read_keys(&*host, &sent);
    keys.truncate(128);
    write(host, level, pos, &keys);
    if keys.len() >= 26 {
        awards::award(host, player, "i_paid_for_the_whole_typewriter");
    }
}

fn write(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, keys: &[Entry]) {
    let Some(be) = host.block_entity(level, pos.to_array()) else { return };
    let mut data = Compound::new();
    data.insert(KEYS.into(), save_keys(&*host, keys));
    let _ = be.merge_data(host, data);
    host.block_entity_sync(pos.to_array());
}

pub(super) fn message(host: &mut dyn ServerHost, level: LevelRef, player: PlayerRef, pos: IVec3, m: &UiMsg) {
    let Some(dim) = level.dimension().id(&*host).map(|d| d.as_str().to_owned()) else { return };
    match m.c {
        OP_KEY if mine(&dim, pos, player.uuid()) => {
            if m.b == 1 {
                awards::stat(host, player, "typewriter_key_presses");
            }
            press(host, level, &dim, pos, m.a, m.b == 1);
        }
        OP_LEAVE if mine(&dim, pos, player.uuid()) => leave(host, level, &dim, pos),
        OP_COPY => copy(host, level, player, pos, &m.state),
        _ => {}
    }
}

/// `pressKey` and `releaseKey`.
fn press(host: &mut dyn ServerHost, level: LevelRef, dim: &str, pos: IVec3, code: i32, down: bool) {
    let cell = (dim.to_owned(), pos);
    if !down {
        uses(|m| if let Some(u) = m.get_mut(&cell) {
            u.pressed.retain(|(k, _)| *k != code);
        });
        return;
    }
    let Some(be) = host.block_entity(level, pos.to_array()) else { return };
    let data = be.data(&*host).unwrap_or_default();
    let freq = read_keys(&*host, &data).into_iter().find(|e| e.code == code).map(|e| e.items.each_ref().map(|i| Frequency::of(&*host, i.as_ref())));
    uses(|m| if let Some(u) = m.get_mut(&cell)
        && !u.pressed.iter().any(|(k, _)| *k == code)
        && u.pressed.len() < 64
    {
        u.pressed.push((code, freq));
    });
    let mut change = Compound::new();
    change.insert(TYPED.into(), Tag::String(typed(&text(&data), code).as_str().into()));
    let _ = be.merge_data(host, change);
}

fn text(data: &Compound) -> String {
    match data.get(&TYPED.into()) {
        Some(Tag::String(s)) => s.to_string_lossy().to_string(),
        _ => String::new(),
    }
}

/// What the display link shows after this key: every key adds its code as a character.
fn typed(old: &str, code: i32) -> String {
    let mut out: Vec<char> = old.chars().collect();
    if code == 259 {
        out.pop();
    } else {
        out.extend(char::from_u32(code as u32 & 0xFFFF));
    }
    if out.len() >= 25 {
        out.remove(0);
    }
    out.into_iter().collect()
}

/// `sendLinkedControllerData`: the movement keys, two frequencies each. The other keys go.
fn copy(host: &mut dyn ServerHost, level: LevelRef, player: PlayerRef, pos: IVec3, codes: &str) {
    let living = mod_api::LivingRef::new(player.entity());
    let held = [Hand::Main, Hand::Off].into_iter().find_map(|h| living.hand_item(&*host, h).filter(|s| s.item().id(&*host) == CONTROLLER));
    let Some(stack) = held else { return };
    let items = crate::filters::list_data(&*host, &stack).items;
    let mut keys = Vec::new();
    for (i, code) in codes.split(',').take(6).enumerate() {
        if let Ok(code) = code.parse() {
            put_key(&mut keys, Entry { code, items: [2 * i, 2 * i + 1].map(|n| items.get(n).cloned().flatten()) });
        }
    }
    write(host, level, pos, &keys);
    let _ = player.action_bar(host, Text::translate("simulated.linked_typewriter.linked_controller_copy", Vec::new()));
}

/// `TypewriterSaveKeyToItemPacket`: a key bound to the frequency of a link, on the item.
pub(super) fn bind(host: &mut dyn ServerHost, level: LevelRef, player: PlayerRef, pos: IVec3, m: &UiMsg) -> bool {
    if m.c != OP_BIND {
        return false;
    }
    let Some(items) = level.dimension().id(&*host).and_then(|dim| crate::redlink::link_stacks(&*host, &dim, pos)) else { return true };
    let hand = if m.b == 1 { Hand::Off } else { Hand::Main };
    let living = mod_api::LivingRef::new(player.entity());
    let Some(mut stack) = living.hand_item(&*host, hand).filter(|s| s.item().id(&*host) == ID) else { return true };
    let mut data = match crate::package::own(&stack, BE_DATA) {
        Some(Tag::Compound(c)) => c,
        _ => Compound::new(),
    };
    let mut keys = read_keys(&*host, &data);
    put_key(&mut keys, Entry { code: m.a, items });
    data.insert("id".into(), Tag::String(ID.into()));
    data.insert(KEYS.into(), save_keys(&*host, &keys));
    crate::package::set_component(&mut stack, BE_DATA, Some(Tag::Compound(data)));
    let _ = living.set_hand_item(host, hand, Some(stack));
    let _ = player.action_bar(host, Text::translate("simulated.linked_typewriter.bind_success", vec![Text::literal(m.state.clone())]));
    true
}

fn range(host: &dyn Host, player: PlayerRef) -> f64 {
    mod_api::LivingRef::new(player.entity()).attribute_value(host, "minecraft:block_interaction_range").unwrap_or(4.5)
}

pub(super) fn tick(t: &mut Ticked<'_>) {
    let cell = (t.dim.to_owned(), t.pos);
    let user = uses(|m| m.get(&cell).map(|u| u.player));
    if let Some(user) = user {
        // Not `probe`: that has no answer on the first tick, and the user would be let go as too far away.
        let at = crate::plot::seen_center(t.pos);
        uses(|m| if let Some(u) = m.get_mut(&cell) {
            u.at = at;
        });
        let near = t.host.player(user).is_some_and(|p| {
            let there = p.entity().level(&*t.host) == Some(t.level);
            there && p.entity().eye_position(&*t.host).is_some_and(|e| DVec3::from_array(e).distance(at) < range(&*t.host, p))
        });
        if !near {
            leave(t.host, t.level, t.dim, t.pos);
        }
    }
    let on = uses(|m| m.contains_key(&cell));
    if State::new(t.state).is("powered") != on {
        let s = t.state.replace(if on { "powered=false" } else { "powered=true" }, if on { "powered=true" } else { "powered=false" });
        set_state(t.host, t.level, t.pos, &s, BlockUpdateFlags::NEIGHBORS | BlockUpdateFlags::CLIENTS);
    }
}

/// `saveToItem`: the item keeps the keys, what was typed and the name.
fn keep(stack: &mut ItemStack, data: &Compound) {
    let mut saved = Compound::new();
    saved.insert("id".into(), Tag::String(ID.into()));
    saved.insert(TYPED.into(), Tag::String(text(data).as_str().into()));
    saved.insert(KEYS.into(), data.get(&KEYS.into()).cloned().unwrap_or_else(|| Tag::List(Default::default())));
    crate::package::set_component(stack, BE_DATA, Some(Tag::Compound(saved)));
    if let Some(name) = custom_name(data) {
        crate::package::set_component(stack, "minecraft:custom_name", Some(name));
    }
}

pub(super) fn clone(host: &dyn Host, data: &Compound) -> Option<ItemStack> {
    let mut stack = ItemStack::new(host.item_key(&mod_api::Identifier::parse(ID).ok()?)?, 1)?;
    keep(&mut stack, data);
    Some(stack)
}

/// `playerWillDestroy`: a creative player gets the item only if there is something on it.
pub(super) fn broken(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3], player: PlayerRef) {
    let Some(data) = host.block_entity(level, pos).and_then(|b| b.data(&*host)) else { return };
    let bound = matches!(data.get(&KEYS.into()), Some(Tag::List(l)) if l.iter().next().is_some());
    if player.is_creative(&*host) == Some(true)
        && (bound || custom_name(&data).is_some())
        && let Some(stack) = clone(&*host, &data)
    {
        let _ = level.spawn_item(host, f64::from(pos[0]) + 0.5, f64::from(pos[1]) + 0.5, f64::from(pos[2]) + 0.5, stack, 10);
    }
}

pub(crate) fn loot(host: &mut dyn ServerHost, e: &mut mod_api::LootDropsEvent<'_>) {
    let Some((at, state)) = e.context.block else { return };
    if host.block_state_string(state).is_none_or(|s| kinetics::block_of(&s) != ID) {
        return;
    }
    let Some(data) = crate::dropped_data(&*host, e.context.dimension, at) else { return };
    for stack in e.drops.iter_mut() {
        if stack.item().id(&*host) == ID {
            keep(stack, &data);
        }
    }
}

// ───────────────────────── client ─────────────────────────

#[derive(Clone, Copy, PartialEq, Default)]
enum Mode {
    #[default]
    Idle,
    /// Typing on this one, for so many ticks.
    Active(IVec3, u32),
    /// Waiting for the key to bind to the frequency of this link.
    Binding(IVec3),
}

#[derive(Default)]
struct Typing {
    mode: Mode,
    /// Codes of the keys bound on the typewriter in use.
    bound: Vec<i32>,
    /// Drawn keys that are down, and how far each stands.
    pressed: Vec<usize>,
    keys: [(f32, f32); 14],
}

static TYPING: LazyLock<Mutex<Typing>> = LazyLock::new(Default::default);

fn typing<R>(f: impl FnOnce(&mut Typing) -> R) -> R {
    f(&mut TYPING.lock().unwrap_or_else(|e| e.into_inner()))
}

pub(super) fn clear() {
    typing(|t| *t = Typing::default());
    window::clear();
}

fn active() -> Option<IVec3> {
    typing(|t| if let Mode::Active(p, _) = t.mode { Some(p) } else { None })
}

fn stop(t: &mut Typing) {
    *t = Typing::default();
}

fn post(pos: IVec3, op: i32, a: i32, b: i32, state: String) {
    let mut m = UiMsg::at(UI_SIM, pos);
    (m.c, m.a, m.b, m.state) = (op, a, b, state);
    ui::send(m);
}

/// The window was closed: nobody types any more.
pub(super) fn window_closed() {
    typing(stop);
}

/// What the player's own game does at a click on a typewriter.
pub(super) fn client_click(host: &dyn ClientHost, pos: IVec3, state: &str, held: &str, sneaking: bool) -> bool {
    let Some(player) = host.local_player() else { return false };
    if holds(host, player.entity(), CONTROLLER) {
        let binds = host.all_keybinds();
        let codes: Vec<String> = crate::controller::CONTROLS
            .iter()
            .map(|c| binds.iter().find(|b| b.id == *c).and_then(|b| window::code_of(&b.key)).unwrap_or(-1).to_string())
            .collect();
        post(pos, OP_COPY, 0, 0, codes.join(","));
        return true;
    }
    if !held.is_empty() {
        return false;
    }
    if active() == Some(pos) {
        typing(stop);
    } else if !State::new(state).is("powered") && !sneaking {
        typing(|t| {
            stop(t);
            t.mode = Mode::Active(pos, 0);
        });
    }
    true
}

fn data_at(host: &dyn ClientHost, pos: IVec3) -> Option<(String, Compound)> {
    let level = host.local_player()?.entity().level(host)?;
    let s = state_at(host, level, pos).filter(|s| kinetics::block_of(s) == ID)?;
    Some((s, host.block_entity(level, pos.to_array())?.data(host).unwrap_or_default()))
}

/// The keys bound on the typewriter at `pos`, as the client knows them.
pub(super) fn keys_at(host: &dyn ClientHost, pos: IVec3) -> Vec<Entry> {
    data_at(host, pos).map(|(_, d)| read_keys(host, &d)).unwrap_or_default()
}

pub(super) fn client_tick(host: &mut dyn ClientHost) {
    window::tick(host.millis());
    let paused = host.is_paused();
    let mode = typing(|t| {
        if t.mode != Mode::Idle && !paused {
            for i in 0..t.keys.len() {
                let goal = f32::from(u8::from(t.pressed.contains(&i)));
                t.keys[i] = (t.keys[i].1, t.keys[i].1 + (goal - t.keys[i].1) * 0.4);
            }
        }
        t.mode
    });
    let screen = host.mod_screen().is_some() || host.observed_screen_id().is_some();
    match mode {
        Mode::Idle => {}
        Mode::Active(pos, ticks) => {
            let found = data_at(&*host, pos);
            let there = found.as_ref().is_some_and(|(s, _)| ticks < 20 || State::new(s).is("powered"));
            let near = host.local_player().is_some_and(|p| {
                p.entity().eye_position(&*host).is_some_and(|e| {
                    let at = DVec3::from_array(bodies::shown((pos.as_dvec3() + 0.5).to_array()));
                    DVec3::from_array(e).distance(at) < range(&*host, p)
                })
            });
            if !there || !near || screen {
                if there {
                    post(pos, OP_LEAVE, 0, 0, String::new());
                }
                return typing(stop);
            }
            let bound = found.map(|(_, d)| read_keys(&*host, &d).into_iter().map(|e| e.code).collect()).unwrap_or_default();
            typing(|t| {
                t.bound = bound;
                t.mode = Mode::Active(pos, ticks + 1);
            });
        }
        Mode::Binding(pos) => {
            let holding = host.local_player().is_some_and(|p| holds(&*host, p.entity(), ID));
            let link = host.local_player().and_then(|p| p.entity().level(&*host)).and_then(|l| state_at(&*host, l, pos)).is_some_and(|s| crate::redlink::is_link(&s));
            if screen || !holding || !link {
                typing(stop);
            }
        }
    }
}

/// `onKeyPress`.
pub(crate) fn key(host: &mut dyn ClientHost, e: &mod_api::InputKeyEvent<'_>) {
    let (mode, bound) = typing(|t| (t.mode, t.bound.clone()));
    let Some(code) = window::code_of(e.key) else { return };
    match mode {
        Mode::Idle => {}
        Mode::Active(pos, _) => {
            if code == ESCAPE {
                post(pos, OP_LEAVE, 0, 0, String::new());
                return typing(stop);
            }
            if !bound.contains(&code) || e.action == KeyAction::Repeat {
                return;
            }
            let down = e.action == KeyAction::Press;
            post(pos, OP_KEY, code, i32::from(down), String::new());
            let sound = if down { "simulated:block.linked_typewriter.tap" } else { "simulated:block.linked_typewriter.untap" };
            if let Some(at) = host.local_player().and_then(|p| p.entity().position(&*host)) {
                let at = at.map(|v| v.floor() + 0.5);
                let _ = host.play_local_sound(&SoundPlay::at(sound, SoundSource::Blocks, at), 0);
            }
            let i = drawn_key(code);
            typing(|t| {
                if down {
                    t.pressed.push(i);
                } else if let Some(n) = t.pressed.iter().position(|p| *p == i) {
                    t.pressed.remove(n);
                }
            });
        }
        Mode::Binding(pos) if e.action == KeyAction::Press => {
            typing(stop);
            let Some(player) = host.local_player().filter(|_| code != ESCAPE) else { return };
            let main = mod_api::LivingRef::new(player.entity()).hand_item(&*host, Hand::Main).is_some_and(|s| s.item().id(&*host) == ID);
            post(pos, OP_BIND, code, i32::from(!main), window::key_text(&*host, code));
        }
        Mode::Binding(_) => {}
    }
}

/// Bound and movement keys do nothing else while the typewriter is in use.
pub(crate) fn swallows(host: &dyn ClientHost, e: &mod_api::KeyMappingPreEvent<'_>) -> bool {
    let (mode, bound) = typing(|t| (t.mode, t.bound.clone()));
    match mode {
        Mode::Idle => false,
        Mode::Binding(_) => e.pressed && !e.mapping.starts_with("key.attack") && !e.mapping.starts_with("key.use"),
        Mode::Active(..) => {
            e.pressed
                && (crate::controller::CONTROLS.contains(&e.mapping)
                    || host.all_keybinds().iter().any(|b| b.id == e.mapping && window::code_of(&b.key).is_some_and(|c| bound.contains(&c))))
        }
    }
}

/// Escape leaves the typewriter, it does not pause the game.
pub(crate) fn keeps_playing(e: &mod_api::ScreenOpeningEvent<'_>) -> bool {
    e.new.id == "paused" && typing(|t| t.mode != Mode::Idle)
}

pub(crate) fn movement_input(e: &mut mod_api::MovementInputEvent) {
    if active().is_none() {
        return;
    }
    (e.forward, e.strafe) = (0.0, 0.0);
    (e.jump, e.sneak, e.sprint) = (false, false, false);
    (e.forward_key, e.backward_key, e.left_key, e.right_key) = (false, false, false, false);
}

/// `checkKeyCodeAndSetPressed`: which of the drawn keys goes down.
fn drawn_key(code: i32) -> usize {
    match code {
        81 => 0,
        87 => 1,
        69 => 2,
        65 => 6,
        83 => 7,
        68 => 8,
        265 => 4,
        263 => 10,
        264 => 11,
        262 => 12,
        32 => 13,
        48 | 320 => 12,
        49..58 => (code - 49) as usize,
        321..330 => (code - 321) as usize,
        _ => random13(code),
    }
}

/// `RandomSource.create(seed).nextInt(13)`.
fn random13(seed: i32) -> usize {
    const MASK: i64 = (1 << 48) - 1;
    let mut s = (i64::from(seed) ^ 0x5_DEEC_E66D) & MASK;
    loop {
        s = (s.wrapping_mul(0x5_DEEC_E66D) + 11) & MASK;
        let i = (s >> 17) as i32;
        let v = i % 13;
        if i.wrapping_sub(v).wrapping_add(12) >= 0 {
            return v as usize;
        }
    }
}

pub(super) fn draw(draw: &mut dyn mod_api::BlockEntityDrawContext, pos: IVec3, s: &State<'_>) {
    let partial = draw.partial();
    let down = typing(|t| {
        let own = matches!(t.mode, Mode::Active(p, _) if p == pos);
        t.keys.map(|(old, now)| if own { old + (now - old) * partial } else { 0.0 })
    });
    draw.push();
    draw.translate([0.5, 0.25, 0.5]);
    draw.rotate_about([0.0, 1.0, 0.0], horizontal_angle(s.facing().unwrap_or(Direction::North)), [0.0; 3]);
    for (i, d) in down.into_iter().enumerate() {
        // Six keys, seven below them, the space bar.
        let (x, y, z) = match i {
            0..6 => (-0.4375 + 0.125 * (i + 1) as f32, 0.0625, 0.125),
            6..13 => (-0.5 + 0.125 * (i - 5) as f32, 0.0, 0.25),
            _ => (0.0, -0.0625, 0.375),
        };
        draw.push();
        draw.translate([x, y - 0.046875 * d, z]);
        create::draw_model(draw, if i == 13 { SPACEBAR } else { KEY }, &[], None);
        draw.pop();
    }
    draw.pop();
}

/// The link that waits for a key, outlined.
pub(crate) fn outline(host: &dyn ClientHost, out: &mut Vec<mod_api::WorldLine>) {
    if let Mode::Binding(pos) = typing(|t| t.mode) {
        crate::controller::outline(host, pos, out);
    }
}

pub(crate) fn hud(host: &dyn ClientHost, draw: &mut dyn mod_api::DrawContext) {
    if matches!(typing(|t| t.mode), Mode::Binding(_)) {
        let text = host.translate("simulated.linked_typewriter.bind_item").unwrap_or_default();
        crate::controller::bind_tip(host, draw, &text);
    }
}

/// `LinkedTypewriterItem.useOn`: on a link it starts to bind a key instead of being placed.
struct Item;

#[mod_api::horizon_part]
impl mod_api::ItemPart for Item {
    fn tooltip(&self, host: &dyn ClientHost, e: &mut mod_api::TooltipEvent<'_>) {
        let Some(Tag::Compound(data)) = crate::package::own(e.stack, BE_DATA) else { return };
        let count = read_keys(host, &data).len();
        if count > 0 {
            let mut gold = mod_api::text::TextStyle::default();
            gold.color = Some("gold".to_owned());
            e.lines.push((Text::translate("simulated.linked_typewriter.key_count", vec![Text::literal(count.to_string())]).with_style(gold), 0xFFFF_AA00));
        }
    }

    fn use_on(&self, host: HostSide, e: &mut mod_api::UseOnEvent<'_>) -> Option<InteractionResult> {
        let pos = IVec3::from_array(e.pos);
        match host {
            HostSide::Client(h) => {
                let level = h.local_player()?.entity().level(&*h)?;
                let link = state_at(&*h, level, pos).is_some_and(|s| crate::redlink::is_link(&s));
                typing(|t| {
                    let waiting = matches!(t.mode, Mode::Binding(_));
                    stop(t);
                    if link && !waiting {
                        t.mode = Mode::Binding(pos);
                    }
                });
                link.then_some(InteractionResult::Success)
            }
            HostSide::Server(h) => {
                let level = h.player(e.player)?.entity().level(&*h)?;
                state_at(&*h, level, pos).is_some_and(|s| crate::redlink::is_link(&s)).then_some(InteractionResult::Success)
            }
        }
    }
}

pub(super) fn register(r: &mut dyn Registrar) {
    for m in [KEY, SPACEBAR] {
        crate::api::draw::load_model(m);
    }
    let k = r.item_key(ID);
    r.item_part(k, Item);
    crate::api::clipboard::settings(ID, "TypewriterKeys", &[KEYS]);
    crate::api::display::source(ID, "simulated.display_source.typewriter.typed_text", |host, level, pos| {
        Some(text(&host.block_entity(level, pos)?.data(&*host)?))
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing_keeps_the_last_characters() {
        assert_eq!(typed("AB", 67), "ABC");
        assert_eq!(typed("AB", 259), "A");
        assert_eq!(typed("", 259), "");
        assert_eq!(typed(&"x".repeat(24), 65), format!("{}A", "x".repeat(23)));
    }

    #[test]
    fn other_keys_go_down_like_in_java() {
        // `new Random(n).nextInt(13)`: the first values of java.util.Random.
        assert!((0..400).all(|k| random13(k) < 13));
        assert_eq!((drawn_key(32), drawn_key(49), drawn_key(329)), (13, 0, 8));
    }
}
