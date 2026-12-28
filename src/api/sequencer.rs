//! Дополнительные шаги секвенсорной передачи Create: сами по себе их в её окне нет, список открывает аддон.

use crate::sequencer::Op;

/// Шаг программы. Подписи — `create.gui.sequenced_gearshift.instruction.<ключ>` и `….descriptive`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// Крутить до следующего импульса (`turn_await`).
    Sustain,
    /// Крутить заданное время (`turn_time`, подпись числа — `turn_time.duration`).
    Time,
    /// Начать программу сначала (`loop`).
    Loop,
}

/// Показать шаг в окне передачи. Зовите из `register` — на сервере и у клиента.
pub fn allow(step: Step) {
    crate::sequencer::allow(match step {
        Step::Sustain => Op::Sustain,
        Step::Time => Op::Time,
        Step::Loop => Op::Loop,
    });
}
