//! Удержание ПКМ на блоке: мышь двигает деталь вместо взгляда (`BlockHoldInteraction` Create
//! Simulated, MIT). Всё здесь — на клиенте; значение серверу аддон шлёт сам.

use super::{State, Table, bodies};
use mod_api::{ClientHost, DrawContext};
use std::sync::Mutex;

/// Что делает блок, пока его держат. `pos` — клетка настоящего блока, на постройке — участка.
pub trait Hold: Send + Sync {
    /// Взялись за блок; `item` — предмет в руке. `false` — клик не наш.
    fn start(&self, host: &dyn ClientHost, pos: [i32; 3], item: &str) -> bool;
    /// Поворот мыши. `true` — взгляд не поворачивать.
    fn turn(&self, host: &dyn ClientHost, yaw: f64, pitch: f64) -> bool;
    /// Каждый тик; `false` — отпустить.
    fn tick(&self, _host: &dyn ClientHost, _pos: [i32; 3]) -> bool {
        true
    }
    /// Отпустили; `released` — игрок сам, а не отошёл и не открыл окно.
    fn stop(&self, _host: &dyn ClientHost, _pos: [i32; 3], _released: bool) {}
    /// Колесо мыши; `true` — слот в руке не менять.
    fn scroll(&self, _host: &dyn ClientHost, _by: f64) -> bool {
        false
    }
    /// Можно ли схватиться с уже нажатой кнопкой, пролетая мимо.
    fn catches(&self) -> bool {
        false
    }
    /// Шкала у прицела.
    fn hud(&self, _draw: &mut dyn DrawContext) {}
    /// Ключ перевода подсказки под прицелом.
    fn tip(&self, _state: &State<'_>) -> Option<&'static str> {
        None
    }
    /// Деталь за пределами клетки, на которую смотрит игрок: её блок и расстояние до точки.
    fn grab(&self, _host: &dyn ClientHost, _eye: [f64; 3], _look: [f64; 3], _reach: f64) -> Option<([i32; 3], f64)> {
        None
    }
    /// Рамка этой детали, отрезками в мире.
    fn outline(&self, _pos: [i32; 3], _partial: f32) -> Vec<([f64; 3], [f64; 3])> {
        Vec::new()
    }
}

type Kind = &'static Box<dyn Hold>;

static BLOCKS: Table<Box<dyn Hold>> = Table::new();
static ACTIVE: Mutex<Option<([i32; 3], Kind)>> = Mutex::new(None);
static GRABBED: Mutex<Option<([i32; 3], Kind)>> = Mutex::new(None);

/// Насколько дальше обычного можно отойти, не отпустив.
const SLACK: f64 = 4.0;

pub fn register(block: &str, hold: impl Hold + 'static) {
    BLOCKS.set(block, Box::new(hold));
}

/// Держит ли игрок блок в этой клетке.
pub fn holds(pos: [i32; 3]) -> bool {
    get(&ACTIVE).is_some_and(|(p, _)| p == pos)
}

fn get(m: &Mutex<Option<([i32; 3], Kind)>>) -> Option<([i32; 3], Kind)> {
    *m.lock().unwrap_or_else(|e| e.into_inner())
}

fn put(m: &Mutex<Option<([i32; 3], Kind)>>, v: Option<([i32; 3], Kind)>) {
    *m.lock().unwrap_or_else(|e| e.into_inner()) = v;
}

pub(crate) fn active() -> bool {
    get(&ACTIVE).is_some()
}

pub(crate) fn clear() {
    put(&ACTIVE, None);
    put(&GRABBED, None);
}

fn state_at(host: &dyn ClientHost, pos: [i32; 3]) -> Option<String> {
    let level = host.local_player()?.entity().level(host)?;
    host.block_state_string(level.block_state(host, pos)?)
}

fn reach(host: &dyn ClientHost) -> Option<f64> {
    mod_api::LivingRef::new(host.local_player()?.entity()).attribute_value(host, "minecraft:block_interaction_range")
}

/// Каждый тик: деталь под прицелом ближе того, во что он упёрся (`hit` — расстояние).
pub(crate) fn look(host: &dyn ClientHost, hit: Option<f64>) {
    let found = (|| {
        if BLOCKS.is_empty() {
            return None;
        }
        let player = host.local_player()?.entity();
        let (eye, look, reach) = (player.eye_position(host)?, player.view_vector(host)?, reach(host)?);
        let all = BLOCKS.ids().into_iter().filter_map(|id| BLOCKS.get(id));
        let near = all.filter_map(|h| h.grab(host, eye, look, reach).map(|(pos, d)| (d, pos, h))).min_by(|a, b| a.0.total_cmp(&b.0))?;
        hit.is_none_or(|d| near.0 < d).then_some((near.1, near.2))
    })();
    put(&GRABBED, found);
}

/// Нажатие ПКМ: `aim` — блок под прицелом. Ответ — махнуть ли рукой; None — клик не наш.
pub(crate) fn press(host: &dyn ClientHost, press: bool, main: bool, item: &str, aim: Option<([i32; 3], &str)>) -> Option<bool> {
    if active() {
        return Some(false);
    }
    let aimed = || aim.and_then(|(pos, s)| Some((pos, BLOCKS.get(crate::kinetics::block_of(s))?)));
    let (pos, hold) = get(&GRABBED).or_else(aimed)?;
    if !(press || hold.catches()) || !main {
        return Some(false);
    }
    if !hold.start(host, pos, item) {
        return None;
    }
    put(&ACTIVE, Some((pos, hold)));
    Some(true)
}

pub(crate) fn turn(host: &dyn ClientHost, yaw: f64, pitch: f64) -> bool {
    get(&ACTIVE).is_some_and(|(_, h)| h.turn(host, yaw, pitch))
}

pub(crate) fn tick(host: &dyn ClientHost, down: bool, screen: bool) {
    let Some((pos, hold)) = get(&ACTIVE) else { return };
    let near = (|| {
        let eye = host.local_player()?.entity().eye_position(host)?;
        let at = bodies::shown(pos.map(|v| f64::from(v) + 0.5));
        Some((0..3).map(|i| (at[i] - eye[i]).powi(2)).sum::<f64>().sqrt() < reach(host)? + SLACK)
    })() == Some(true);
    let there = state_at(host, pos).is_some_and(|s| BLOCKS.get(crate::kinetics::block_of(&s)).is_some_and(|h| std::ptr::eq(h, hold)));
    if !down || screen || !near || !there || !hold.tick(host, pos) {
        put(&ACTIVE, None);
        hold.stop(host, pos, !down && near && there);
    }
}

pub(crate) fn scroll(host: &dyn ClientHost, by: f64) -> bool {
    get(&ACTIVE).is_some_and(|(_, h)| h.scroll(host, by))
}

pub(crate) fn hud(draw: &mut dyn DrawContext) {
    if let Some((_, h)) = get(&ACTIVE) {
        h.hud(draw);
    }
}

/// Подсказка для блока под прицелом.
pub(crate) fn tip(host: &dyn ClientHost, aim: Option<&str>) -> Option<Vec<(String, u32)>> {
    let grabbed = get(&GRABBED).and_then(|(pos, h)| Some((h, state_at(host, pos)?)));
    let (hold, state) = grabbed.or_else(|| aim.and_then(|s| Some((BLOCKS.get(crate::kinetics::block_of(s))?, s.to_owned()))))?;
    let key = hold.tip(&State::new(&state))?;
    Some(vec![(String::new(), 0xFF_FFFF), (host.translate(key).unwrap_or_default(), 0xFF_FFFF)])
}

pub(crate) fn outline(partial: f32) -> Vec<([f64; 3], [f64; 3])> {
    get(&GRABBED).map(|(pos, h)| h.outline(pos, partial)).unwrap_or_default()
}
