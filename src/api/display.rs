//! Передатчик информации: блок аддона как источник строки для табло, табличек и трубок — и как цель.

use super::Table;
use mod_api::{Host, LevelRef, ServerHost};

type Text = Box<dyn Fn(&mut dyn ServerHost, LevelRef, [i32; 3], usize) -> Option<String> + Send + Sync>;

pub(crate) struct Source {
    pub block: &'static str,
    pub title: &'static str,
    pub text: Text,
    /// Число: цифровая разметка строки табло (`NumericSingleLineDisplaySource`).
    pub numeric: bool,
    /// Ключ выбора в данных передатчика и переводы вариантов.
    pub choice: Option<(&'static str, &'static [&'static str])>,
}

static BLOCKS: Table<Source> = Table::new();

/// Передатчик, поставленный на блок `block`, показывает строку `text`. `title` — ключ перевода
/// названия источника в его окне. Строка обновляется раз в 100 тиков.
pub fn source(block: &str, title: &str, text: impl Fn(&mut dyn ServerHost, LevelRef, [i32; 3]) -> Option<String> + Send + Sync + 'static) {
    put(block, title, false, None, Box::new(move |host, level, pos, _| text(host, level, pos)));
}

/// То же для числа: на табло оно стоит на цифровых пластинках.
pub fn number(block: &str, title: &str, text: impl Fn(&mut dyn ServerHost, LevelRef, [i32; 3]) -> Option<String> + Send + Sync + 'static) {
    put(block, title, true, None, Box::new(move |host, level, pos, _| text(host, level, pos)));
}

/// Число с выбором показания в окне передатчика: `options` — ключи перевода вариантов, `key` — под
/// каким именем выбор хранит передатчик. Последний аргумент `text` — номер выбранного варианта.
pub fn choice(
    block: &str,
    title: &str,
    key: &'static str,
    options: &'static [&'static str],
    text: impl Fn(&mut dyn ServerHost, LevelRef, [i32; 3], usize) -> Option<String> + Send + Sync + 'static,
) {
    put(block, title, true, Some((key, options)), Box::new(text));
}

/// Название блока для табло; каждый игрок видит его на своём языке.
pub fn block_name(host: &dyn mod_api::Host, block: &str) -> Option<String> {
    let id = mod_api::Identifier::parse(block).ok()?;
    let stack = mod_api::ItemStack::new(host.item_key(&id)?, 1)?;
    Some(crate::displaylink::item_name_json(host, &stack))
}

type Refuse = Box<dyn Fn(&dyn Host, LevelRef, [i32; 3]) -> Option<&'static str> + Send + Sync>;
type Accept = Box<dyn Fn(&mut dyn ServerHost, LevelRef, [i32; 3], usize, &[String]) + Send + Sync>;

pub(crate) struct Target {
    pub block: &'static str,
    pub rows: i32,
    pub columns: i32,
    pub refuse: Refuse,
    pub accept: Accept,
}

static TARGETS: Table<Target> = Table::new();

/// Блок `block` принимает строки передатчика, как табло или табличка: `rows` строк по `columns`
/// знаков (ширина нужна только полоскам заполнения). `refuse` — почему сейчас писать нельзя, ключ
/// перевода: его покажет окно передатчика, а строки не придут. `accept` получает номер первой
/// строки и сами строки простым текстом.
pub fn target(
    block: &str,
    rows: i32,
    columns: i32,
    refuse: impl Fn(&dyn Host, LevelRef, [i32; 3]) -> Option<&'static str> + Send + Sync + 'static,
    accept: impl Fn(&mut dyn ServerHost, LevelRef, [i32; 3], usize, &[String]) + Send + Sync + 'static,
) {
    let block: &'static str = Box::leak(block.to_owned().into_boxed_str());
    TARGETS.set(block, Target { block, rows, columns, refuse: Box::new(refuse), accept: Box::new(accept) });
}

pub(crate) fn target_of(block: &str) -> Option<&'static Target> {
    TARGETS.get(block)
}

fn put(block: &str, title: &str, numeric: bool, choice: Option<(&'static str, &'static [&'static str])>, text: Text) {
    let block: &'static str = Box::leak(block.to_owned().into_boxed_str());
    BLOCKS.set(block, Source { block, title: Box::leak(title.to_owned().into_boxed_str()), text, numeric, choice });
}

pub(crate) fn of(block: &str) -> Option<&'static Source> {
    BLOCKS.get(block)
}
