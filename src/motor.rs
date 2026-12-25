//! Заводной мотор — источник вращения целиком из описания, без своей блок-сущности.
//! Скорость игрок выбирает окошком на боку: оно меняет свойство `gear` (1–8).

use mod_api::Registrar;
use physblock::api::prelude::*;
use physblock::api::{goggles, values};

const ID: &str = "gearworks:clockwork_motor";

/// Скорость на передаче: 16 об/мин за каждую.
fn rpm(state: &State<'_>) -> f32 {
    state.number("gear").unwrap_or(1) as f32 * 16.0
}

pub fn register(r: &mut dyn Registrar) {
    KineticBlock::new(ID)
        .front_shaft()
        .generates(rpm)
        .stress_capacity(16.0)
        .register(r);

    values::Modes::number("gear", "gearworks.gear", 1..=8).register(ID);

    // Мощность в очках physblock покажет сам, здесь — только своя строка.
    goggles::info(ID, |host, target, tip| {
        let label = host.translate("gearworks.goggles.gear").unwrap_or_default();
        tip.title(label);
        tip.value(format!("{} × 16", target.state.number("gear").unwrap_or(1)), goggles::AQUA);
    });
}
