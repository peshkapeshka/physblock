//! Шлемы аддонов, нарисованные моделью ванильной брони с текстурой из jar.

use std::sync::{Mutex, MutexGuard};

static HELMETS: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());

fn helmets() -> MutexGuard<'static, Vec<(String, String)>> {
    HELMETS.lock().unwrap_or_else(|e| e.into_inner())
}

/// Надетый на голову предмет `item` рисуется текстурой `texture` (`mymod:models/armor/hat_layer_1`).
/// Звать в `register`: порядок должен быть одинаков на сервере и клиенте.
pub fn helmet(item: &str, texture: &str) {
    helmets().push((item.to_owned(), texture.to_owned()));
}

/// Номер шлема с единицы; 0 — не шлем аддона.
pub(crate) fn number(item: &str) -> u8 {
    helmets().iter().position(|(i, _)| i == item).and_then(|i| u8::try_from(i + 1).ok()).unwrap_or(0)
}

pub(crate) fn texture(number: u8) -> Option<String> {
    helmets().get(usize::from(number).checked_sub(1)?).map(|(_, t)| t.clone())
}
