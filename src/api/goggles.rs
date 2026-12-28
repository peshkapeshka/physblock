//! Подсказка инженерных очков.

use super::{State, Table};
use crate::goggles::Tip;
use mod_api::{ClientHost, Compound};

/// Блок под прицелом.
pub struct Target<'a> {
    /// Клетка, по которой читаются данные блок-сущности (`host.block_entity`). У блока на
    /// постройке это клетка его настоящей копии; None — она ещё не пришла с сервера.
    pub pos: Option<[i32; 3]>,
    pub state: State<'a>,
    /// Игрок держит Shift.
    pub sneaking: bool,
}

impl Target<'_> {
    /// Данные блок-сущности, как их прислал сервер (`block_entity_update_tag`).
    pub fn data(&self, host: &dyn ClientHost) -> Option<Compound> {
        let level = host.local_player()?.entity().level(host)?;
        host.block_entity(level, self.pos?)?.data(host)
    }
}

/// Строки подсказки. Цвета — `0xAARRGGBB`.
pub struct Tooltip<'a>(pub(crate) &'a mut Tip);

pub const WHITE: u32 = 0xFFFF_FFFF;
pub const GRAY: u32 = 0xFFAA_AAAA;
pub const DARK_GRAY: u32 = 0xFF55_5555;
pub const GOLD: u32 = 0xFFFF_AA00;
pub const GREEN: u32 = 0xFF55_FF55;
pub const AQUA: u32 = 0xFF55_FFFF;
pub const RED: u32 = 0xFFFF_5555;

impl Tooltip<'_> {
    /// Заголовок (белый).
    pub fn title(&mut self, text: impl Into<String>) {
        self.0.push(0, vec![(text.into(), WHITE)]);
    }

    /// Обычная строка (серая).
    pub fn line(&mut self, text: impl Into<String>) {
        self.0.push(0, vec![(text.into(), GRAY)]);
    }

    /// Значение под строкой: с отступом, цветом `color`, как «8su при текущей скорости».
    pub fn value(&mut self, text: impl Into<String>, color: u32) {
        self.0.push(1, vec![(text.into(), color)]);
    }

    /// Строка из кусков разного цвета.
    pub fn spans(&mut self, indent: usize, spans: Vec<(String, u32)>) {
        self.0.push(indent, spans);
    }

    /// Длинный текст с переносом, как у подсказок Create: серый, `_выделенное_` — белым.
    pub fn wrapped(&mut self, host: &dyn ClientHost, text: &str) {
        let width = |s: &str| host.text_width(&mod_api::Text::literal(s)).map_or(0.0, |w| w as f32);
        for row in crate::exception::cut(text, &width) {
            self.0.push(0, row.into_iter().map(|(t, lit)| (t, if lit { WHITE } else { GRAY })).collect());
        }
    }

    /// Пустая строка.
    pub fn blank(&mut self) {
        self.0.blank();
    }
}

type Provider = Box<dyn Fn(&dyn ClientHost, &Target<'_>, &mut Tooltip<'_>) + Send + Sync>;

static WORN: Table<()> = Table::new();

/// Предмет `item`, надетый на голову, показывает то же, что инженерные очки. Звать в `register`.
pub fn wearable(item: &str) {
    WORN.set(item, ());
}

pub(crate) fn is_goggles(item: &str) -> bool {
    item == crate::createui::GOGGLES || WORN.get(item).is_some()
}

type Su = dyn Fn(&Compound) -> f64 + Send + Sync;
pub(crate) static STRESS: Table<Box<Su>> = Table::new();

/// The impact or capacity per rpm of a block that sets it with `set_stress_impact` or `set_stress_capacity`,
/// from the data of its block entity.
pub fn stress(block: &str, su: impl Fn(&Compound) -> f64 + Send + Sync + 'static) {
    STRESS.set(block, Box::new(su));
}

static GOGGLES: Table<Provider> = Table::new();
static AFTER: Table<Provider> = Table::new();
static HOVER: Table<Provider> = Table::new();

/// Клиент: надеты ли на игрока очки (или то, что их заменяет).
pub fn worn(host: &dyn ClientHost) -> bool {
    crate::createui::wears_goggles(host)
}

/// Строки, видные в очках. Нагрузку и мощность блок `KineticBlock` показывает и без этого —
/// они пойдут следом.
pub fn info(block: &str, lines: impl Fn(&dyn ClientHost, &Target<'_>, &mut Tooltip<'_>) + Send + Sync + 'static) {
    GOGGLES.set(block, Box::new(lines));
}

/// То же, но после нагрузки и мощности, как у блоков, чьи строки идут за `super.addToGoggleTooltip`.
pub fn after(block: &str, lines: impl Fn(&dyn ClientHost, &Target<'_>, &mut Tooltip<'_>) + Send + Sync + 'static) {
    AFTER.set(block, Box::new(lines));
}

/// Строки, видные и без очков: предупреждения вроде «недостаточно быстро».
pub fn hover(block: &str, lines: impl Fn(&dyn ClientHost, &Target<'_>, &mut Tooltip<'_>) + Send + Sync + 'static) {
    HOVER.set(block, Box::new(lines));
}

fn run(table: &'static Table<Provider>, host: &dyn ClientHost, t: &crate::goggles::Target, tip: &mut Tip) -> bool {
    let Some(f) = table.get(crate::kinetics::block_of(&t.state)) else { return false };
    let sneaking = host.local_player().and_then(|p| p.entity().is_shift_key_down(host)).unwrap_or(false);
    f(host, &Target { pos: t.real.map(|p| p.to_array()), state: State::new(&t.state), sneaking }, &mut Tooltip(tip));
    true
}

/// Строки аддона; `false` — он об этом блоке ничего не говорил.
pub(crate) fn fill(host: &dyn ClientHost, t: &crate::goggles::Target, tip: &mut Tip) -> bool {
    run(&GOGGLES, host, t, tip)
}

pub(crate) fn fill_after(host: &dyn ClientHost, t: &crate::goggles::Target, tip: &mut Tip) -> bool {
    run(&AFTER, host, t, tip)
}

pub(crate) fn fill_hover(host: &dyn ClientHost, t: &crate::goggles::Target, tip: &mut Tip) {
    run(&HOVER, host, t, tip);
}
