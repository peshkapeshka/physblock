//! Вес и поведение блока на физическом теле. Без записи physblock судит по названию блока.

use super::Table;
use crate::physics;

/// Свойства блока; незаданные — как у обычного блока.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Material {
    body: physics::Material,
    air_drag: f64,
    floating: Option<Floating>,
}

impl Material {
    /// Масса в kpg: обычный 1, тяжёлый 2, сверхтяжёлый 4, лёгкий 0.5, сверхлёгкий 0.25.
    pub fn weight(mass: f64) -> Self {
        Self { body: physics::Material { mass, ..physics::Material::DEFAULT }, air_drag: 0.0, floating: None }
    }

    /// Множитель трения: обычный 1, лёд 0, липкие 1.65.
    pub fn friction(mut self, friction: f64) -> Self {
        self.body.friction = friction;
        self
    }

    /// Упругость при ударе о другое тело или мир: слизь 0.5.
    pub fn restitution(mut self, restitution: f64) -> Self {
        self.body.restitution = restitution;
        self
    }

    /// Объём для плавучести: полный блок 1, тонкий 0.25.
    pub fn volume(mut self, volume: f64) -> Self {
        self.body.volume = volume;
        self
    }

    /// Сопротивление воздуха: сила торможения при скорости 1 м/с у моря. С высотой слабеет вместе
    /// с давлением.
    pub fn air_drag(mut self, drag: f64) -> Self {
        self.air_drag = drag;
        self
    }

    /// Парит: держит до `lift_strength` кпг и вязко сопротивляется движению.
    pub fn floating(mut self, floating: Floating) -> Self {
        self.floating = Some(floating);
        self
    }

    /// Ломается от сильного удара, как листва.
    pub fn fragile(mut self) -> Self {
        self.body.fragile = true;
        self
    }
}

pub use crate::levitation::Floating;

static MATERIALS: Table<Material> = Table::new();

/// Задать свойства блока `block`. Звать в `register`.
pub fn set(block: &str, material: Material) {
    MATERIALS.set(block, material);
}

pub(crate) fn of(block: &str) -> Option<physics::Material> {
    MATERIALS.get(block).map(|m| m.body)
}

/// Сопротивление воздуха блока; 0 — его нет.
pub(crate) fn air_drag(block: &str) -> f64 {
    MATERIALS.get(block).map_or(0.0, |m| m.air_drag)
}

pub(crate) fn floating(block: &str) -> Option<Floating> {
    MATERIALS.get(block).and_then(|m| m.floating)
}

pub(crate) fn any() -> bool {
    !MATERIALS.is_empty()
}
