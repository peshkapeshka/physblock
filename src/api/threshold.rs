//! Пороговый переключатель: показание блока, у которого нет ни предметов, ни жидкости.

use super::Table;
use mod_api::{LevelRef, ServerHost};

/// Показание блока и его пределы.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reading {
    pub min: i32,
    pub value: i32,
    pub max: i32,
}

type Read = Box<dyn Fn(&mut dyn ServerHost, LevelRef, [i32; 3]) -> Option<Reading> + Send + Sync>;

static BLOCKS: Table<(&'static str, Read)> = Table::new();

/// Пороговый переключатель следит за блоком. `unit` — ключ перевода единицы, её пишут после числа.
pub fn observable(block: &str, unit: &'static str, read: impl Fn(&mut dyn ServerHost, LevelRef, [i32; 3]) -> Option<Reading> + Send + Sync + 'static) {
    BLOCKS.set(block, (unit, Box::new(read)));
}

pub(crate) fn read(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3], block: &str) -> Option<Reading> {
    BLOCKS.get(block)?.1(host, level, pos)
}

pub(crate) fn unit(block: &str) -> Option<&'static str> {
    BLOCKS.get(block).map(|b| b.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn observable_blocks_keep_their_unit_and_reading() {
        observable("apitest:boiler", "apitest.bar", |_, _, pos| Some(Reading { min: 0, value: pos[1], max: 100 }));
        let mut host = mod_api::testing::FakeHost::new();
        let level = host.level.level();
        assert_eq!(read(&mut host, level, [0, 7, 0], "apitest:boiler"), Some(Reading { min: 0, value: 7, max: 100 }));
        assert_eq!(read(&mut host, level, [0, 7, 0], "apitest:other"), None);
        assert_eq!(unit("apitest:boiler"), Some("apitest.bar"));
    }
}
