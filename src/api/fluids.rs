//! Жидкости аддонов, которые стоят в мире: туман, встреча с лавой, трубы, баки и водяное колесо.

use super::Table;

/// Жидкость `mymod:oil` из `data/mymod/horizon/fluid/oil.json` с `world`.
pub struct Fluid {
    still: String,
    flow: Option<String>,
    fog: Option<([f32; 3], fn() -> f32)>,
    rock: Option<&'static str>,
    backwards: bool,
}

impl Fluid {
    /// `still` — текстура стоячей жидкости: ею рисуются баки и трубы.
    pub fn new(still: &str) -> Fluid {
        Fluid { still: still.to_owned(), flow: None, fog: None, rock: None, backwards: false }
    }

    /// Текстура текущей жидкости: ею рисуются бока в обучающих сценах.
    pub fn flow(mut self, sprite: &str) -> Fluid {
        self.flow = Some(sprite.to_owned());
        self
    }

    /// Туман для глаз внутри: цвет `0xRRGGBB` и дальность в блоках.
    pub fn fog(mut self, color: u32, distance: fn() -> f32) -> Fluid {
        self.fog = Some(([16, 8, 0].map(|s| (color >> s & 255) as f32 / 255.0), distance));
        self
    }

    /// Во что превращается текущая лава рядом (источник лавы всегда становится обсидианом).
    pub fn rock(mut self, block: &'static str) -> Fluid {
        self.rock = Some(block);
        self
    }

    /// Водяное колесо крутится от неё в обратную сторону.
    pub fn backwards(mut self) -> Fluid {
        self.backwards = true;
        self
    }
}

static FLUIDS: Table<Fluid> = Table::new();

/// Звать в `register`.
pub fn world(id: &str, fluid: Fluid) {
    FLUIDS.set(id, fluid);
}

/// Множитель прозрачности шоколада из настроек клиента: им же меряют туман густые жидкости аддонов.
pub fn chocolate_transparency() -> f32 {
    crate::cfg::CHOCOLATE.get()
}

/// Имя источника для текущей жидкости: `mymod:flowing_oil` → `mymod:oil`.
fn source(id: &str) -> String {
    id.replacen(":flowing_", ":", 1)
}

fn of(id: &str) -> Option<&'static Fluid> {
    if FLUIDS.is_empty() || id.starts_with("minecraft:") {
        return None;
    }
    FLUIDS.get(id).or_else(|| FLUIDS.get(&source(id)))
}

pub(crate) fn placeable(id: &str) -> bool {
    FLUIDS.get(id).is_some()
}

pub(crate) fn sprite(id: &str) -> Option<&'static str> {
    of(id).map(|f| f.still.as_str())
}

pub(crate) fn flow(id: &str) -> Option<&'static str> {
    let f = of(id)?;
    Some(f.flow.as_deref().unwrap_or(&f.still))
}

pub(crate) fn fog(id: &str) -> Option<([f32; 3], f32)> {
    of(id)?.fog.map(|(c, d)| (c, d()))
}

pub(crate) fn rock(id: &str) -> Option<&'static str> {
    of(id)?.rock
}

pub(crate) fn backwards(id: &str) -> bool {
    of(id).is_some_and(|f| f.backwards)
}

/// Жидкость в клетке, источник или поток: имя самой жидкости.
pub fn at(host: &dyn mod_api::Host, level: mod_api::LevelRef, pos: [i32; 3]) -> Option<String> {
    crate::material_fluids::at(host, level, pos).map(|f| source(&f.id))
}

/// Жидкость, чьё ведро — предмет `item`.
pub(crate) fn in_bucket(host: &dyn mod_api::Host, item: &str) -> Option<&'static str> {
    FLUIDS.ids().into_iter().find(|f| host.fluid_bucket(f).is_some_and(|k| k.id(host) == item))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flowing_fluid_is_its_source() {
        world("apitest:oil", Fluid::new("apitest:fluid/oil").fog(0xFF8000, || 3.0).rock("minecraft:tuff").backwards());
        assert_eq!(rock("apitest:flowing_oil"), Some("minecraft:tuff"));
        assert!(backwards("apitest:flowing_oil") && placeable("apitest:oil") && !placeable("apitest:flowing_oil"));
        assert_eq!(fog("apitest:oil"), Some(([1.0, 128.0 / 255.0, 0.0], 3.0)));
        assert_eq!((rock("minecraft:water"), sprite("apitest:other")), (None, None));
    }
}
