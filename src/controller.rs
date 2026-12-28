//! Контроллер частот Create (`create:linked_controller`). Порт (Create, MIT):
//! `LinkedControllerItem` (включение, меню с Shift, привязка по клику на редстоун-связь),
//! `LinkedControllerClientHandler` (режимы, опрос шести клавиш движения, пакеты раз в
//! `PACKET_RATE` тиков, режим привязки с рамкой и подсказкой), `LinkedControllerServerHandler`
//! (ручные частоты с `TIMEOUT` 30 тиков), `LinkedControllerInputPacket`,
//! `LinkedControllerBindPacket`, `LinkedControllerPacketBase`, `ControlsUtil.getControls`.
//! `LinkedControllerItemRenderer`, `CustomRenderedItemModel`, `PartialItemModelRenderer`
//! (поза в руке, корпус и кнопки); `LerpedFloat.Chaser.EXP` (Catnip, MIT).
//! Меню (`LinkedControllerMenu`, `LinkedControllerScreen`) — в `filters.rs`/`filterui.rs`.

use super::*;
use crate::createui::{UI_CONTROLLER, UiMsg};
use crate::redlink::Frequency;
use mod_api::{
    BlockEntityDrawContext, HostSide, InteractionResult, ItemStack, PlayerRef, RenderHandEvent, TerrainModelOptions, Text,
};
use std::collections::{BTreeSet, HashMap};

pub(crate) const CONTROLLER: &str = "create:linked_controller";
/// `LinkedControllerServerHandler.TIMEOUT`.
const TIMEOUT: i32 = 30;
/// `LinkedControllerClientHandler.PACKET_RATE`.
const PACKET_RATE: i32 = 5;
/// `ControlsUtil.getControls`: вперёд, назад, влево, вправо, прыжок, присесть.
pub(crate) const CONTROLS: [&str; 6] = ["key.forward", "key.back", "key.left", "key.right", "key.jump", "key.sneak"];

const OP_INPUT: i32 = 0;
const OP_BIND: i32 = 1;
const OP_STATUS: i32 = 2;
/// `LinkedControllerStopLecternPacket`.
const OP_STOP_LECTERN: i32 = 3;

// ───────────────────────── сервер ─────────────────────────

/// `ManualFrequencyEntry`: (клетка игрока, частота, оставшиеся тики).
struct Entry {
    pos: IVec3,
    freq: [Frequency; 2],
    ttl: i32,
}

static INPUTS: Mutex<Option<HashMap<(String, u128), Vec<Entry>>>> = Mutex::new(None);

fn inputs<R>(f: impl FnOnce(&mut HashMap<(String, u128), Vec<Entry>>) -> R) -> R {
    let mut g = INPUTS.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(HashMap::new))
}

/// `LinkedControllerServerHandler.tick`.
pub(crate) fn server_tick(dim: &str) {
    inputs(|m| {
        for list in m.iter_mut().filter(|((d, _), _)| d == dim).map(|(_, l)| l) {
            for e in list.iter_mut() {
                e.ttl -= 1;
            }
            list.retain(|e| e.ttl > 0);
        }
        m.retain(|_, l| !l.is_empty());
    });
}

pub(crate) fn clear_server() {
    *INPUTS.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// Сила ручных частот для приёмника `pos` (`getTransmittedStrength`: 15, пока жива).
pub(crate) fn power(dim: &str, pos: IVec3, freq: &[Frequency; 2], range: f64) -> i32 {
    inputs(|m| {
        m.iter()
            .filter(|((d, _), _)| d == dim)
            .flat_map(|(_, l)| l.iter())
            .any(|e| e.ttl > 0 && e.freq == *freq && (e.pos - pos).as_dvec3().length_squared() < range * range)
    }) as i32
        * 15
}

/// Где сейчас жмут эту пару частот.
pub(crate) fn sources(dim: &str, freq: &[Frequency; 2]) -> Vec<IVec3> {
    inputs(|m| m.iter().filter(|((d, _), _)| d == dim).flat_map(|(_, l)| l.iter()).filter(|e| e.ttl > 0 && e.freq == *freq).map(|e| e.pos).collect())
}

/// LinkedControllerServerHandler registers a temporary network transmitter
/// even when it has no nearby receiver or isn't in the train's dimension.
pub(crate) fn schedule_power(h:&dyn ServerHost,freq:&[Frequency;2])->bool{
    let positions=inputs(|m|m.iter().flat_map(|((d,_),list)|
        list.iter().filter(|e|e.ttl>0 && e.freq==*freq).map(|e|(d.clone(),e.pos))).collect::<Vec<_>>());
    positions.into_iter().any(|(d,p)|level_of(h,&d).is_some_and(|l|l.is_loaded(h,p.to_array())))
}

/// `receivePressed`.
fn receive(dim: &str, player: u128, pos: IVec3, freqs: Vec<[Frequency; 2]>, pressed: bool) -> Vec<[Frequency; 2]> {
    inputs(|m| {
        let mut started = Vec::new();
        let list = m.entry((dim.to_owned(), player)).or_default();
        'next: for f in freqs {
            for e in list.iter_mut() {
                if e.freq == f {
                    if pressed {
                        e.pos = pos;
                        e.ttl = TIMEOUT;
                    } else {
                        e.ttl = 0;
                    }
                    continue 'next;
                }
            }
            if pressed {
                started.push(f.clone());
                list.push(Entry { pos, freq: f, ttl: TIMEOUT });
            }
        }
        started
    })
}

/// Частоты кнопки `i` (`toFrequency`): предметы слотов 2i и 2i + 1 (пустой — пустая частота).
fn freq_of(host: &dyn Host, stack: &ItemStack, i: usize) -> [Frequency; 2] {
    let l = crate::filters::list_data(host, stack);
    [i*2,i*2+1].map(|n|Frequency::of(host,l.items.get(n).and_then(Option::as_ref)))
}

/// `LinkedControllerPacketBase.handle`: контроллер в главной или второй руке (и номер слота).
fn held(host: &dyn ServerHost, p: PlayerRef) -> Option<(ItemStack, u32)> {
    let living = mod_api::LivingRef::new(p.entity());
    let main = living.hand_item(host, mod_api::Hand::Main).filter(|s| s.item().id(host) == CONTROLLER);
    if let Some(s) = main {
        return Some((s, p.selected_slot(host).unwrap_or(0) as u32));
    }
    living.hand_item(host, mod_api::Hand::Off).filter(|s| s.item().id(host) == CONTROLLER).map(|s| (s, 40))
}

/// Сообщение `UI_CONTROLLER` от клиента.
pub(crate) fn ui(host: &mut dyn ServerHost, level: LevelRef, p: PlayerRef, m: &UiMsg) {
    let Some(dim) = level.dimension().id(&*host) else { return };
    match m.a {
        OP_INPUT => {
            // `value` 1 — контроллер на кафедре `pos` (`handleLectern`).
            let stack = if m.value == 1 { crate::lectern::controller_of(&*host, level, m.pos(), p) } else { held(&*host, p).map(|h| h.0) };
            let Some(stack) = stack else { return };
            if p.is_spectator(&*host).unwrap_or(false) && m.b == 1 {
                return;
            }
            let at = p.entity().position(&*host).map(DVec3::from_array).unwrap_or_default();
            let pos = IVec3::new(at.x.floor() as i32, at.y.floor() as i32, at.z.floor() as i32);
            let freqs = m.state.split(',').filter_map(|s| s.parse::<usize>().ok()).filter(|i| *i < 6).map(|i| freq_of(&*host, &stack, i)).collect();
            let started = receive(&dim, p.uuid(), pos, freqs, m.b == 1);
            if started.iter().any(|freq| crate::redlink::listens_at(&*host, level, &dim, pos, freq)) {
                crate::advancements::award(host, p, crate::advancements::Builtin::LinkedController);
            }
        }
        OP_BIND => {
            // `LinkedControllerBindPacket.handleItem`.
            if p.is_spectator(&*host).unwrap_or(false) {
                return;
            }
            let Some((mut stack, slot)) = held(&*host, p) else { return };
            let Some(freq) = crate::redlink::link_stacks(host,&dim,m.pos()) else { return };
            let button = m.value.clamp(0, 5) as usize;
            let mut l = crate::filters::list_data(&*host, &stack);
            for (k, sample) in freq.into_iter().enumerate() {
                l.items[button * 2 + k]=sample;
            }
            crate::filters::save_items(&*host, &mut stack, &l.items);
            let _ = p.set_inventory_slot(host, slot, Some(stack));
        }
        OP_STOP_LECTERN => crate::lectern::try_stop(host, level, m.pos(), p),
        OP_STATUS => {
            let text = Text::translate("create.linked_controller.key_bound", vec![Text::literal(m.state.clone())]);
            let _ = p.action_bar(host, text);
        }
        _ => {}
    }
}

// ───────────────────────── клиент ─────────────────────────

#[derive(Clone, Copy, PartialEq, Default)]
enum Mode {
    #[default]
    Idle,
    Active,
    Bind,
}

#[derive(Default)]
struct Client {
    mode: Mode,
    selected: IVec3,
    pressed: BTreeSet<usize>,
    cooldown: i32,
    /// Клавиши, нажатые на самом деле (`isActuallyPressed`), из последнего опроса движения.
    raw: [bool; 6],
    /// `lecternPos`: контроллер на кафедре.
    lectern: Option<IVec3>,
    equipment: AnimatedValue,
    buttons: [AnimatedValue; 6],
    out: Vec<UiMsg>,
}

static CLIENT: Mutex<Option<Client>> = Mutex::new(None);

fn client<R>(f: impl FnOnce(&mut Client) -> R) -> R {
    let mut g = CLIENT.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Client::default))
}

pub(crate) fn clear_client() {
    *CLIENT.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

fn indices(s: &BTreeSet<usize>) -> String {
    s.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(",")
}

fn input_msg(host: &dyn ClientHost, keys: &BTreeSet<usize>, press: bool, lectern: Option<IVec3>) -> Option<UiMsg> {
    let at = host.local_player()?.entity().position(host).map(DVec3::from_array)?;
    let mut m = UiMsg::at(UI_CONTROLLER, lectern.unwrap_or(IVec3::new(at.x.floor() as i32, at.y.floor() as i32, at.z.floor() as i32)));
    m.value = lectern.is_some() as i32;
    m.a = OP_INPUT;
    m.b = press as i32;
    m.state = indices(keys);
    Some(m)
}

/// `onReset`: отпущенные кнопки — серверу.
fn reset(host: &dyn ClientHost, c: &mut Client) {
    c.cooldown = 0;
    c.selected = IVec3::ZERO;
    if let Some(at) = c.lectern.take() {
        let mut m = UiMsg::at(UI_CONTROLLER, at);
        m.a = OP_STOP_LECTERN;
        c.out.push(m);
    }
    // `new LinkedControllerInputPacket(currentlyPressed, false)` — без кафедры.
    if !c.pressed.is_empty()
        && let Some(m) = input_msg(host, &c.pressed, false, None)
    {
        c.out.push(m);
    }
    c.pressed.clear();
    c.buttons = [AnimatedValue::default(); 6];
}

/// `toggleBindMode`.
fn toggle_bind(host: &dyn ClientHost, pos: IVec3) {
    client(|c| {
        if c.mode == Mode::Idle {
            c.mode = Mode::Bind;
            c.selected = pos;
        } else {
            c.mode = Mode::Idle;
            reset(host, c);
        }
    });
}

/// `toggle`.
fn toggle(host: &dyn ClientHost) {
    client(|c| {
        if c.mode == Mode::Idle {
            c.mode = Mode::Active;
            c.lectern = None;
        } else {
            c.mode = Mode::Idle;
            reset(host, c);
        }
    });
}

/// `activateInLectern`.
pub(crate) fn activate_in_lectern(pos: IVec3) {
    client(|c| {
        if c.mode == Mode::Idle {
            c.mode = Mode::Active;
            c.lectern = Some(pos);
        }
    });
}

/// `deactivateInLectern`.
pub(crate) fn deactivate_in_lectern(host: &dyn ClientHost) {
    client(|c| {
        if c.mode == Mode::Active && c.lectern.is_some() {
            c.mode = Mode::Idle;
            reset(host, c);
        }
    });
}

/// `LerpedFloat`: предыдущее значение нужно для частичных тиков кадра.
#[derive(Clone, Copy, Default)]
struct AnimatedValue {
    previous: f32,
    current: f32,
}

impl AnimatedValue {
    fn chase(&mut self, target: bool, speed: f32) {
        self.previous = self.current;
        let target = u8::from(target) as f32;
        let difference = f64::from(target) - f64::from(self.current);
        self.current = if difference.abs() < 1e-5 {
            target
        } else {
            (f64::from(self.current) + difference * f64::from(speed)) as f32
        };
    }

    fn sample(self, partial: f32) -> f32 {
        self.previous + (self.current - self.previous) * partial
    }
}

const MODEL: &str = "create:item/linked_controller/item";
const POWERED: &str = "create:item/linked_controller/powered";
const BUTTON: &str = "create:item/linked_controller/button";
const Y: [f32; 3] = [0.0, 1.0, 0.0];
const Z: [f32; 3] = [0.0, 0.0, 1.0];

/// `LinkedControllerItemRenderer.render` и `renderButton`.
/// Начало координат — центр модели. Корпус и кнопки берутся из Create jar.
pub(crate) fn draw_controller(
    draw: &mut dyn BlockEntityDrawContext, active: bool, buttons: [f32; 6], binding: bool, hand: bool,
) -> bool {
    let Some(body) = crate::create::model_ref(if active { POWERED } else { MODEL }) else { return false };
    let button = if active {
        let Some(button) = crate::create::model_ref(BUTTON) else { return false };
        Some(button)
    } else {
        None
    };

    let options = TerrainModelOptions::default();
    draw.push();
    draw.translate([-0.5; 3]);
    // В проходе руки материалы ландшафта недоступны (вершины руки идут со своим атласом):
    // там модель рисуется как у блок-сущности, `model`.
    let put = |draw: &mut dyn BlockEntityDrawContext, m| if hand { draw.model(m, 0xFFFF_FFFF).is_ok() } else { crate::create::terrain(draw, m, options) };
    let rendered = put(draw, body);
    if rendered && let Some(button) = button {
        let light = draw.light();
        if binding {
            // `Mth.lerp((sin(t / 4) + 1) / 2, 5, 15)`: только небесный свет, как в Create.
            let sky = (5.0 + 5.0 * ((draw.animation_time() as f32 / 4.0).sin() + 1.0)) as u32;
            draw.set_light(sky << 4);
        }
        for ((x, z), depression) in [(2.0, 8.0), (6.0, 8.0), (4.0, 10.0), (4.0, 6.0), (3.0, 3.0), (5.0, 3.0)]
            .into_iter()
            .zip(buttons)
        {
            draw.push();
            draw.translate([x / 16.0, -0.75 * depression / 16.0, z / 16.0]);
            let _ = put(draw, button);
            draw.pop();
        }
        if binding {
            draw.set_light(light);
        }
    }
    draw.pop();
    rendered
}

pub(crate) fn button_animation(partial: f32) -> [f32; 6] {
    client(|c| c.buttons.map(|button| button.sample(partial)))
}

/// Хук Horizon начинается в пространстве камеры, до обычной позы предмета.
/// После взмаха и `display` базовой модели применяем наклон из `LinkedControllerItemRenderer`.
pub(crate) fn render_hand(host: &dyn ClientHost, e: &mut RenderHandEvent<'_, '_>) -> Flow {
    let render = &*e.render;
    if !render.stack.is_some_and(|stack| stack.item().id(host) == CONTROLLER) {
        return Flow::Continue;
    }
    if render.hand == mod_api::Hand::Off
        && host.local_player().is_some_and(|p| {
            mod_api::LivingRef::new(p.entity())
                .hand_item(host, mod_api::Hand::Main)
                .is_some_and(|s| s.item().id(host) == CONTROLLER)
        })
    {
        return Flow::Continue;
    }

    let (mode, equip, buttons) = client(|c| {
        let partial = render.partial;
        (c.mode, c.equipment.sample(partial), c.buttons.map(|button| button.sample(partial)))
    });
    if mode == Mode::Idle && equip == 0.0 {
        return Flow::Continue;
    }
    let left = host.gui_options().main_hand_left != (render.hand == mod_api::Hand::Off);
    let side = if left { -1.0 } else { 1.0 };
    let swing = render.swing.clamp(0.0, 1.0);
    let arc = swing.sqrt() * std::f32::consts::PI;
    let bend = arc.sin();
    let draw = &mut *e.draw;
    draw.push();
    draw.translate([
        side * (0.56 - 0.4 * bend),
        -0.52 - 0.6 * render.equip + 0.2 * (2.0 * arc).sin(),
        -0.72 - 0.2 * (std::f32::consts::PI * swing).sin(),
    ]);
    draw.rotate_about(Y, side * (45.0 - 20.0 * (std::f32::consts::PI * swing * swing).sin()), [0.0; 3]);
    draw.rotate_about(Z, -20.0 * side * bend, [0.0; 3]);
    draw.rotate_about([1.0, 0.0, 0.0], -80.0 * bend, [0.0; 3]);
    draw.rotate_about(Y, -45.0 * side, [0.0; 3]);

    // `CustomRenderedItemModel.applyTransform`: используется display исходной модели
    // даже когда поверх неё рисуются POWERED и BUTTON.
    let (yaw, roll) = if left { (71.0, 17.0) } else { (-90.0, -13.0) };
    draw.translate([side * 1.13 / 16.0, 3.0 / 16.0, 1.13 / 16.0]);
    draw.rotate_about(Y, side * yaw, [0.0; 3]);
    draw.rotate_about(Z, side * roll, [0.0; 3]);
    draw.scale([0.68; 3]);
    draw.translate([0.0, equip / 4.0, side * equip / 4.0]);
    draw.rotate_about(Y, -30.0 * equip * side, [0.0; 3]);
    draw.rotate_about(Z, -30.0 * equip, [0.0; 3]);
    let rendered = draw_controller(draw, mode != Mode::Idle, buttons, mode == Mode::Bind, true);
    draw.pop();

    if rendered { Flow::Cancel } else { Flow::Continue }
}

/// Хук движения: запомнить настоящие нажатия; пока контроллер включён, движение гасится
/// (`kb.setDown(false)`).
pub(crate) fn movement_input(e: &mut mod_api::MovementInputEvent) {
    let active = client(|c| {
        c.raw = [e.forward_key, e.backward_key, e.left_key, e.right_key, e.jump, e.sneak];
        c.mode != Mode::Idle
    });
    if active {
        e.forward = 0.0;
        e.strafe = 0.0;
        e.jump = false;
        e.sneak = false;
        e.forward_key = false;
        e.backward_key = false;
        e.left_key = false;
        e.right_key = false;
        e.sprint = false;
    }
}

fn click_sound(host: &dyn ClientHost, pitch: f32) {
    // `CONTROLLER_CLICK` = звук рамки (0.35, 1) × (1, pitch).
    let Some(at) = host.local_player().and_then(|p| p.entity().position(host)) else { return };
    let at = [at[0].floor() + 0.5, at[1].floor() + 0.5, at[2].floor() + 0.5];
    let s = mod_api::SoundPlay::at("minecraft:entity.item_frame.add_item", mod_api::SoundSource::Blocks, at).with_volume(0.35).with_pitch(pitch);
    let _ = host.play_local_sound(&s, 0);
}

fn key_name(host: &dyn ClientHost, i: usize) -> String {
    host.text_string(&Text::new(mod_api::text::TextContent::Keybind(CONTROLS[i].into()))).unwrap_or_else(|_| CONTROLS[i].into())
}

/// `LinkedControllerClientHandler.tick`.
pub(crate) fn tick(host: &mut dyn ClientHost) {
    // В Create рендер обновляет догоняющие значения до чтения клавиш текущего тика.
    let paused = host.is_paused();
    let mode = client(|c| {
        let active = c.mode != Mode::Idle;
        if !paused {
            c.equipment.chase(active, 0.2);
            if active {
                for (i, button) in c.buttons.iter_mut().enumerate() {
                    button.chase(c.pressed.contains(&i), 0.4);
                }
            }
        }
        c.mode
    });
    if mode != Mode::Idle {
        tick_active(&*host);
    }
    let out = client(|c| std::mem::take(&mut c.out));
    if let Some(tok) = crate::createui::TO_SERVER_UI.get() {
        for m in &out {
            let _ = tok.send(host, m);
        }
    }
}

fn tick_active(host: &dyn ClientHost) {
    let Some(player) = host.local_player() else { return };
    let idle = |host: &dyn ClientHost| {
        client(|c| {
            c.mode = Mode::Idle;
            reset(host, c);
        })
    };
    client(|c| c.cooldown = (c.cooldown - 1).max(0));
    if player.is_spectator(host).unwrap_or(false) {
        return idle(host);
    }
    let lectern = client(|c| c.lectern);
    let living = mod_api::LivingRef::new(player.entity());
    let holds = |h| living.hand_item(host, h).is_some_and(|s| s.count() > 0 && s.item().id(host) == CONTROLLER);
    if lectern.is_none() && !holds(mod_api::Hand::Main) && !holds(mod_api::Hand::Off) {
        return idle(host);
    }
    if let Some(at) = lectern
        && !crate::lectern::used_by_local(host, at)
    {
        return deactivate_in_lectern(host);
    }
    if host.mod_screen().is_some() || host.observed_screen_id().is_some() {
        return idle(host);
    }
    if host.is_key_down("key.keyboard.escape") {
        return idle(host);
    }
    let (mode, raw, before, selected) = client(|c| (c.mode, c.raw, c.pressed.clone(), c.selected));
    let pressed: BTreeSet<usize> = (0..6).filter(|i| raw[*i]).collect();
    let new: BTreeSet<usize> = pressed.difference(&before).copied().collect();
    let released: BTreeSet<usize> = before.difference(&pressed).copied().collect();
    if mode == Mode::Active {
        if !released.is_empty()
            && let Some(m) = input_msg(host, &released, false, lectern)
        {
            client(|c| c.out.push(m));
            click_sound(host, 0.5);
        }
        if !new.is_empty()
            && let Some(m) = input_msg(host, &new, true, lectern)
        {
            client(|c| {
                c.out.push(m);
                c.cooldown = PACKET_RATE;
            });
            click_sound(host, 0.75);
        }
        if client(|c| c.cooldown == 0)
            && !pressed.is_empty()
            && let Some(m) = input_msg(host, &pressed, true, lectern)
        {
            client(|c| {
                c.out.push(m);
                c.cooldown = PACKET_RATE;
            });
        }
    }
    if mode == Mode::Bind
        && let Some(&i) = new.iter().next()
    {
        let link = player.entity().level(host).is_some_and(|l| crate::redlink::is_link(&crate::transport::state_at(host, l, selected)));
        if link {
            let mut m = UiMsg::at(UI_CONTROLLER, selected);
            m.a = OP_BIND;
            m.value = i as i32;
            let mut s = UiMsg::at(UI_CONTROLLER, selected);
            s.a = OP_STATUS;
            s.state = key_name(host, i);
            client(|c| {
                c.out.push(m);
                c.out.push(s);
            });
        }
        client(|c| c.mode = Mode::Idle);
    }
    client(|c| c.pressed = pressed);
}

/// Рамка выбранной связи в режиме привязки (0xB73C2D).
pub(crate) fn draw_world(host: &dyn ClientHost, out: &mut Vec<mod_api::WorldLine>) {
    let (mode, pos) = client(|c| (c.mode, c.selected));
    if mode == Mode::Bind {
        outline(host, pos, out);
    }
}

/// The box of the block that waits for a key.
pub(crate) fn outline(host: &dyn ClientHost, pos: IVec3, out: &mut Vec<mod_api::WorldLine>) {
    let boxes = host.block_collision(pos.to_array());
    if boxes.is_empty() {
        return;
    }
    let mut lo = DVec3::splat(f64::MAX);
    let mut hi = DVec3::splat(f64::MIN);
    for b in &boxes {
        lo = lo.min(DVec3::new(b[0], b[1], b[2]));
        hi = hi.max(DVec3::new(b[3], b[4], b[5]));
    }
    let o = pos.as_dvec3();
    for (a, b) in crate::chainconv::box_edges(o + lo, o + hi) {
        out.push(mod_api::WorldLine::new(a.to_array(), b.to_array(), 0xFF_B73C2D, 1.0, mod_api::WorldDepth::Tested));
    }
}

/// `renderOverlay`: подсказка режима привязки.
pub(crate) fn hud(host: &dyn ClientHost, draw: &mut dyn mod_api::DrawContext, gui_hidden: bool) {
    if gui_hidden || client(|c| c.mode) != Mode::Bind {
        return;
    }
    let keys: Vec<Text> = (0..6).map(|i| Text::literal(key_name(host, i))).collect();
    let full = host.text_string(&Text::translate("create.linked_controller.press_keybind", keys)).unwrap_or_default();
    bind_tip(host, draw, &full);
}

pub(crate) fn bind_tip(host: &dyn ClientHost, draw: &mut dyn mod_api::DrawContext, full: &str) {
    let mut gold = mod_api::text::TextStyle::default();
    gold.color = Some("gold".into());
    let mut gray = mod_api::text::TextStyle::default();
    gray.color = Some("gray".into());
    let mut lines = vec![Text::translate("create.linked_controller.bind_mode", Vec::new()).with_style(gold)];
    // `TooltipHelper.cutTextComponent`: по словам, не шире 200 пикселей.
    let mut cur = String::new();
    for w in full.split(' ') {
        let probe = if cur.is_empty() { w.to_owned() } else { format!("{cur} {w}") };
        if !cur.is_empty() && host.text_width(&Text::literal(probe.clone())).unwrap_or(0) > 200 {
            lines.push(Text::literal(std::mem::take(&mut cur)).with_style(gray.clone()));
            cur = w.to_owned();
        } else {
            cur = probe;
        }
    }
    if !cur.is_empty() {
        lines.push(Text::literal(cur).with_style(gray));
    }
    let size = draw.size();
    let width = lines.iter().map(|l| host.text_width(l).unwrap_or(0)).max().unwrap_or(0) as f32;
    let height = lines.len() as f32 * 9.0;
    let x = (size[0] / 3.0).floor() - (width / 2.0).floor();
    let y = size[1] - height - 24.0;
    let _ = draw.gui_tooltip(&lines, [x, y]);
}

// ───────────────────────── предмет ─────────────────────────

struct ControllerItem;

#[mod_api::horizon_part]
impl mod_api::ItemPart for ControllerItem {
    /// `LinkedControllerItem.use`: Shift — меню; иначе включить/выключить (на клиенте).
    fn use_item(&self, host: HostSide, e: &mut mod_api::UseItemEvent<'_>) -> Option<InteractionResult> {
        match host {
            HostSide::Server(h) => {
                let sneaking = crate::create::sneaking(&*h, e.player_entity_id);
                if sneaking && e.hand == mod_api::Hand::Main {
                    if let Some(p) = h.player(e.player)
                        && p.may_build(&*h).unwrap_or(true)
                    {
                        crate::filters::open(h, p);
                    }
                    return Some(InteractionResult::Success);
                }
                Some(InteractionResult::Pass)
            }
            HostSide::Client(h) => {
                let sneaking = h.local_player().and_then(|p| p.entity().is_shift_key_down(&*h)).unwrap_or(false);
                if sneaking {
                    return Some(if e.hand == mod_api::Hand::Main { InteractionResult::Success } else { InteractionResult::Pass });
                }
                toggle(&*h);
                Some(InteractionResult::Pass)
            }
        }
    }

    /// `onItemUseFirst` (сервер): Shift по кафедре с контроллером — обмен; без Shift по
    /// кафедре без книги — поставить контроллер. Кафедра забирает клик раньше `use_on`.
    fn on_item_use_first(&self, host: &mut dyn ServerHost, e: &mut mod_api::OnItemUseFirstEvent<'_>) -> Option<InteractionResult> {
        let c = e.click;
        let p = host.player(c.player)?;
        if !p.may_build(&*host).unwrap_or(true) {
            return None;
        }
        let level = p.entity().level(&*host)?;
        let pos = IVec3::from_array(c.pos);
        let state = crate::transport::state_at(&*host, level, pos);
        let sneaking = crate::create::sneaking(&*host, c.player_entity_id);
        if sneaking && crate::lectern::takes_click(&state) {
            crate::lectern::swap_click(host, c);
            return Some(InteractionResult::Success);
        }
        if !sneaking && crate::lectern::empty_lectern(&state) {
            crate::lectern::use_on_lectern(host, p, c.hand, pos);
            return Some(InteractionResult::Success);
        }
        None
    }

    /// `onItemUseFirst`: по редстоун-связи (без Shift) — режим привязки.
    fn use_on(&self, host: HostSide, e: &mut mod_api::UseOnEvent<'_>) -> Option<InteractionResult> {
        let pos = IVec3::from_array(e.pos);
        match host {
            HostSide::Client(h) => {
                let p = h.local_player()?;
                let sneaking = p.entity().is_shift_key_down(&*h).unwrap_or(false);
                let level = p.entity().level(&*h)?;
                let state = crate::transport::state_at(&*h, level, pos);
                if !sneaking && crate::redlink::is_link(&state) {
                    toggle_bind(&*h, pos);
                    return Some(InteractionResult::Success);
                }
                if !sneaking && crate::lectern::empty_lectern(&state) {
                    return Some(InteractionResult::Success);
                }
                None
            }
            HostSide::Server(h) => {
                let p = h.player(e.player)?;
                let level = p.entity().level(&*h)?;
                let sneaking = crate::create::sneaking(&*h, e.player_entity_id);
                let state = crate::transport::state_at(&*h, level, pos);
                if !sneaking && crate::redlink::is_link(&state) {
                    return Some(InteractionResult::Success);
                }
                None
            }
        }
    }
}

pub(crate) fn register(r: &mut dyn Registrar) {
    let k = r.item_key(CONTROLLER);
    r.item_part(k, ControllerItem);
}
