//! Передатчик информации: блок аддона как источник строки для табло, табличек и трубок.

use super::Table;
use mod_api::{LevelRef, ServerHost};

type Text = Box<dyn Fn(&mut dyn ServerHost, LevelRef, [i32; 3]) -> Option<String> + Send + Sync>;

pub(crate) struct Source {
    pub block: &'static str,
    pub title: &'static str,
    pub text: Text,
}

static BLOCKS: Table<Source> = Table::new();

/// Передатчик, поставленный на блок `block`, показывает строку `text`. `title` — ключ перевода
/// названия источника в его окне. Строка обновляется раз в 100 тиков.
pub fn source(block: &str, title: &str, text: impl Fn(&mut dyn ServerHost, LevelRef, [i32; 3]) -> Option<String> + Send + Sync + 'static) {
    let block: &'static str = Box::leak(block.to_owned().into_boxed_str());
    BLOCKS.set(block, Source { block, title: Box::leak(title.to_owned().into_boxed_str()), text: Box::new(text) });
}

pub(crate) fn of(block: &str) -> Option<&'static Source> {
    BLOCKS.get(block)
}
