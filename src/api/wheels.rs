//! Шины для крепления колеса Offroad (`offroad:wheel_mount`): предмет аддона надевается как колесо.

use std::sync::RwLock;

pub(crate) type Tire = (&'static str, f64, &'static str, f32);

static TIRES: RwLock<Vec<&'static Tire>> = RwLock::new(Vec::new());

/// Предмет `item` надевается на крепление колеса: радиус в блоках и модель. Модель рисуется
/// лёжа, как модель шины или водяного колеса: ось колеса — вертикаль модели.
/// Звать в `register`, в одном порядке на клиенте и сервере.
pub fn tire(item: &str, radius: f64, model: &str) {
    let leak = |s: &str| -> &'static str { Box::leak(s.to_owned().into_boxed_str()) };
    super::draw::load_model(model);
    let mut all = TIRES.write().unwrap_or_else(|e| e.into_inner());
    if all.iter().all(|t| t.0 != item) {
        all.push(Box::leak(Box::new((leak(item), radius, leak(model), 90.0))));
    }
}

pub(crate) fn index(item: &str) -> Option<usize> {
    TIRES.read().unwrap_or_else(|e| e.into_inner()).iter().position(|t| t.0 == item)
}

pub(crate) fn get(index: usize) -> Option<&'static Tire> {
    TIRES.read().unwrap_or_else(|e| e.into_inner()).get(index).copied()
}
