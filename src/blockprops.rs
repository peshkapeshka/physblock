//! Create Simulated 1.3.3 (MIT, The Simulated Team): `BlockPropertiesTooltip` (what a block weighs and how it
//! behaves on a contraption, shown to who wears goggles) and the values of `SimItemAttributeTypes`.
//! Create Aeronautics: `AeroSituationalMusic`.
use crate::package::color;
use mod_api::{HostBlockStates, ClientHost, Host, ItemStack, StateCollision, Text, TooltipElement};

/// `SimColors.NUH_UH_RED`.
const RED: &str = "#FF7171";

fn block(host: &dyn Host, s: &ItemStack) -> Option<String> {
    host.item_block(s.item()).map(|b| b.id(host).to_string()).filter(|b| !crate::is_air(b))
}

/// `DecimalFormat` with at most two decimals.
fn decimal(v: f64) -> String {
    let s = format!("{v:.2}");
    let (whole, part) = s.split_once('.').unwrap_or((&s, ""));
    let mut out = String::new();
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    let part = part.trim_end_matches('0');
    if part.is_empty() { out } else { format!("{out}.{part}") }
}

/// Name and colour for a mass; a common one has none.
fn weight(mass: f64) -> Option<(&'static str, &'static str)> {
    Some(match mass {
        m if m == 1.0 => return None,
        m if m <= 0.0 => ("mass.none", "gray"),
        m if m <= 0.25 => ("mass.super_light", "aqua"),
        m if m <= 0.5 => ("mass.light", "green"),
        m if m < 4.0 => ("mass.heavy", "yellow"),
        m if m < 50.0 => ("mass.super_heavy", RED),
        _ => ("mass.absurdly_heavy", RED),
    })
}

/// What the block of a stack weighs, in the state it has by itself.
fn material(host: &dyn Host, id: &str, s: &ItemStack) -> crate::physics::Material {
    let state = host.item_block(s.item()).and_then(|b| host.block_state_default(b));
    state.map_or_else(|| crate::material_for(id), |b| crate::weights::of(host, b))
}

/// Name, colour, and the number with its unit.
type Line = (&'static str, &'static str, Option<(&'static str, f64)>);

fn lines(id: &str, m: crate::physics::Material, solid: bool) -> Vec<Line> {
    let mass = if solid { m.mass } else { 0.0 };
    let mut out: Vec<Line> = weight(mass).map(|(name, c)| (name, c, Some(("mass", mass)))).into_iter().collect();
    if m.friction != 1.0 {
        let (name, c) = if m.friction < 1.0 { ("friction.slippery", "aqua") } else { ("friction.sticky", "dark_green") };
        out.push((name, c, Some(("friction", m.friction))));
    }
    if m.restitution != 0.0 {
        out.push(("bouncy", "green", Some(("restitution", m.restitution * 100.0))));
    }
    if m.fragile {
        out.push(("fragile", RED, None));
    }
    if crate::balloon::is_airtight(id) {
        out.push(("airtight", "white", None));
    }
    if let Some(f) = crate::api::materials::floating(id).filter(|f| f.lift_strength > 0.0) {
        out.push(("floating", "dark_green", Some(("floating", f.lift_strength))));
    }
    out
}

pub(crate) fn tooltip(host: &dyn ClientHost, e: &mut mod_api::RenderTooltipGatherComponentsEvent<'_>) {
    // `BlockPropertiesTooltip.Condition`: always, Shift, goggles, both, never.
    let shift = || host.modifiers().shift();
    let goggles = || crate::createui::wears_goggles(host);
    let shown = match crate::cfg::SIM_DISPLAY_PROPERTIES.get() {
        "ALWAYS" => true,
        "SHIFT" => shift(),
        "SHIFT_GOGGLES" => shift() && goggles(),
        "NEVER" => false,
        _ => goggles(),
    };
    if !shown {
        return;
    }
    let Some(id) = block(host, &e.stack) else { return };
    let shape = host.item_block(e.stack.item()).and_then(|b| host.block_state_default(b)).and_then(|s| host.block_states().collision(s));
    // A single layer of snow has no box, but it is no block without collision.
    let solid = id == "minecraft:snow" || !matches!(shape, Some(StateCollision::Fixed(b)) if b.is_empty());
    for (name, c, value) in lines(&id, material(host, &id, &e.stack), solid) {
        let tr = |k: String| host.translate(&k).unwrap_or(k);
        let mut text = Text::literal(" ").append(Text::literal(tr(format!("simulated.tooltip.{name}"))).with_style(color(c)));
        if let Some((unit, v)) = value {
            let v = tr(format!("simulated.unit.{unit}")).replace("%s", &decimal(v)).replace("%%", "%");
            text = text.append(Text::literal(format!(" ({v})")).with_style(color("dark_gray")));
        }
        e.elements.push(TooltipElement::Text(text, 0xFFFF_FFFF));
    }
}

pub(crate) const ATTRIBUTES: [&str; 3] = ["block_mass", "block_friction", "block_bounciness"];

/// What `createAttribute` takes from a stack, as Java writes a double.
pub(crate) fn attribute(host: &dyn Host, kind: &str, s: &ItemStack) -> Option<String> {
    let m = material(host, &block(host, s)?, s);
    let v = match kind {
        "block_mass" => m.mass,
        "block_friction" => m.friction,
        "block_bounciness" => m.restitution,
        _ => return None,
    };
    Some(format!("{v:?}"))
}

/// `appliesTo`. The one for bounciness compares the friction, in the original too.
pub(crate) fn applies(host: &dyn Host, kind: &str, value: &str, s: &ItemStack) -> bool {
    let kind = if kind == "block_bounciness" { "block_friction" } else { kind };
    attribute(host, kind, s).is_some_and(|v| v == value)
}

/// `MinecraftMixin`: only in place of the common music of the game.
pub(crate) fn music(host: &dyn ClientHost, music: &mut Option<mod_api::Music>) {
    if music.as_ref().is_none_or(|m| m.sound != "minecraft:music.game") || !crate::client::riding_any() {
        return;
    }
    let Some(p) = host.local_player().map(|p| p.entity()) else { return };
    let (Some(at), Some(level)) = (p.position(host), p.level(host)) else { return };
    let rain = level.is_raining(host).unwrap_or(false);
    // `testRain` asks for height only in a thunderstorm; there the rain has already answered.
    if rain || at[1] > 100.0 && crate::fx::rand() > 0.25 {
        let name = if rain { "aeronautics:music.rain" } else { "aeronautics:music.clear" };
        *music = Some(mod_api::Music::new(name, 180_000, 240_000, false));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_short() {
        assert_eq!([0.25, 4.0, 1000.0, 1.65, 1234567.5].map(decimal), ["0.25", "4", "1,000", "1.65", "1,234,567.5"]);
    }

    #[test]
    fn a_block_says_what_is_special_about_it() {
        let names = |id: &str| lines(id, crate::material_for(id), true).into_iter().map(|l| l.0).collect::<Vec<_>>();
        assert!(names("minecraft:dirt").is_empty());
        assert_eq!(names("minecraft:slime_block").last(), Some(&"bouncy"));
        assert_eq!(names("minecraft:white_wool"), ["mass.super_light", "airtight"]);
        assert_eq!(lines("minecraft:dirt", crate::material_for("minecraft:dirt"), false)[0].0, "mass.none");
    }
}
