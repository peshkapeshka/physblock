//! Подсказки предметов Create: сводка по Shift, управление по Ctrl, нагрузка и мощность.
//!
//! Перенесено из Create 6.0.10 (MIT): `foundation/item/ItemDescription`, `KineticStats`,
//! `TooltipHelper.cutTextComponent`. Тексты — из jar Create.

use crate::cfg;
use crate::createui::{self, tr};
use crate::package::color;
use mod_api::{ClientHost, Text, TooltipElement};

/// `FontHelper.Palette.STANDARD_CREATE`: обычный и выделенный.
const PRIMARY: &str = "#C9974C";
const HIGHLIGHT: &str = "#F1DD79";

/// `BlockStressValues.setGeneratorSpeed`: скорость и бывает ли она меньше.
fn generated(block: &str) -> Option<(f64, bool)> {
    Some(match block {
        "creative_motor" => (256.0, true),
        "water_wheel" => (8.0, false),
        "large_water_wheel" => (4.0, false),
        "hand_crank" | "copper_valve_handle" => (32.0, false),
        "steam_engine" => (64.0, true),
        "windmill_bearing" => (16.0, true),
        "simulated:steering_wheel" => (16.0, false),
        p if crate::portable::color(p).is_some() => (32.0, false),
        _ => return None,
    })
}

/// Ключ описания предмета (`ItemDescription.useKey`, `referKey`), без `.tooltip`.
fn key(host: &dyn ClientHost, path: &str) -> Option<String> {
    let own = |s: &str| [format!("block.create.{s}"), format!("item.create.{s}")].into_iter().find(|k| host.translate(&format!("{k}.tooltip.summary")).is_some());
    let shared = if path.ends_with("_postbox") {
        "package_postbox"
    } else if path.ends_with("_toolbox") {
        "toolbox"
    } else if path.ends_with("_table_cloth") {
        "table_cloth"
    } else if path.ends_with("_seat") {
        "seat"
    } else {
        match path {
            "cardboard_helmet" | "cardboard_chestplate" | "cardboard_leggings" | "cardboard_boots" => "cardboard_armor",
            "red_sand_paper" => "sand_paper",
            "mysterious_cuckoo_clock" => "cuckoo_clock",
            _ => path,
        }
    };
    own(shared)
}

fn styled(text: &str, c: &str) -> Text {
    Text::literal(text).with_style(color(c))
}

/// `cutTextComponent`: строки не шире 200, `_выделенное_` — другим цветом.
fn cut(host: &dyn ClientHost, text: &str, indent: &str, [plain, bright]: [&str; 2], out: &mut Vec<Text>) {
    let width = |s: &str| host.text_width(&Text::literal(s)).unwrap_or(0) as f32;
    for row in crate::exception::cut(text, &width) {
        out.push(row.into_iter().fold(Text::literal(indent), |line, (part, lit)| line.append(styled(&part, if lit { bright } else { plain }))));
    }
}

/// `ItemDescription.Builder.build` для нажатых сейчас клавиш.
fn description(host: &dyn ClientHost, key: &str, palette: [&str; 2], shift: bool, ctrl: bool) -> Vec<Text> {
    let get = |s: String| host.translate(&format!("{key}.tooltip.{s}"));
    let pairs = |head: &str, body: &str| -> Vec<(String, String)> {
        (1..100).map_while(|i| get(format!("{head}{i}")).map(|h| (h, get(format!("{body}{i}")).unwrap_or_default()))).collect()
    };
    let Some(summary) = get("summary".into()) else { return Vec::new() };
    let controls = pairs("control", "action");
    let ctrl = ctrl && !shift && !controls.is_empty();
    let hold = |line: &str, name: &str, on: bool| {
        let text = host.translate(line).unwrap_or_default();
        let name = tr(host, name);
        let (a, b) = text.split_once("%1$s").or_else(|| text.split_once("%s")).unwrap_or((&text, ""));
        styled(a, "dark_gray").append(styled(&name, if on { "white" } else { "gray" })).append(styled(b, "dark_gray"))
    };
    let mut out = vec![hold("create.tooltip.holdForDescription", "tooltip.keyShift", shift)];
    if !controls.is_empty() {
        out.push(hold("create.tooltip.holdForControls", "tooltip.keyCtrl", ctrl));
    }
    let list = if shift {
        out.push(Text::literal(""));
        cut(host, &summary, "", palette, &mut out);
        let list = pairs("condition", "behaviour");
        if !list.is_empty() {
            out.push(Text::literal(""));
        }
        list
    } else if ctrl {
        out.push(Text::literal(""));
        controls
    } else {
        Vec::new()
    };
    for (head, body) in list {
        out.push(styled(&head, "gray"));
        cut(host, &body, " ", palette, &mut out);
    }
    out
}

/// The same for the items of Simulated, Aeronautics and Offroad.
fn flying_key(host: &dyn ClientHost, id: &str) -> Option<String> {
    let (ns, path) = id.split_once(':').filter(|(ns, _)| matches!(*ns, "simulated" | "aeronautics" | "offroad"))?;
    let path = match path {
        p if p.ends_with("_nameplate") => "nameplate",
        p if p.ends_with("_handle") => "handle",
        p => p,
    };
    ["block", "item"].iter().map(|kind| format!("{kind}.{ns}.{path}")).find(|k| host.translate(&format!("{k}.tooltip.summary")).is_some())
}

/// `SimStress`, `AeroStress` and `OffroadStress`: impact and capacity as set for the block. A machine tells its
/// network the impact of the moment (sails, wheels), so the item cannot ask it.
fn flying_stress(id: &str) -> Option<(f64, f64)> {
    let [impact, capacity] = ["impact", "capacity"].map(|part| cfg::addon_stress(part, id).map(|s| s.get()));
    (impact.is_some() || capacity.is_some()).then(|| (impact.unwrap_or(0.0), capacity.unwrap_or(0.0)))
}

/// `CustomStressImpactTooltipProvider`: length of the bar and what the impact grows with.
fn growing(id: &str) -> Option<(usize, &'static str)> {
    match id {
        "aeronautics:propeller_bearing" | "aeronautics:gyroscopic_propeller_bearing" => Some((3, "aeronautics.propeller.sails")),
        "offroad:borehead_bearing" => Some((4, "offroad.tooltip.borehead_bearing_stress")),
        _ => None,
    }
}

/// `KineticStats.getKineticStats`.
fn kinetic(host: &dyn ClientHost, path: &str) -> Vec<Text> {
    let mut out = Vec::new();
    if cfg::DISABLE_STRESS.get() {
        return out;
    }
    let path = if path.ends_with("_valve_handle") { "copper_valve_handle" } else { path };
    let bar = |n: usize| format!(" {}{} ", "\u{2588}".repeat(n), "\u{2592}".repeat(3 - n));
    let level = |v: f64, medium: f32, high: f32| if v >= high as f64 { 2 } else { usize::from(v >= medium as f64) };
    const NAMES: [&str; 3] = ["low", "medium", "high"];
    const COLORS: [&str; 3] = ["yellow", "gold", "red"];
    let goggles = createui::wears_goggles(host);
    let amount = |v: f64| format!("{}x {}", crate::goggles::number(host, v), tr(host, "generic.unit.rpm"));
    let part = |out: &mut Vec<Text>, v: f64, at: usize, shade: usize, name: &str| {
        out.push(styled(&tr(host, &format!("tooltip.{name}")), "gray"));
        let text = if goggles { amount(v) } else { tr(host, &format!("tooltip.{name}.{}", NAMES[at])) };
        out.push(styled(&(bar(at + 1) + &text), COLORS[shade]));
    };
    let addon = flying_stress(path);
    if let Some(v) = cfg::stress("impact", path).or(addon.map(|a| a.0)).filter(|v| *v > 0.0) {
        let at = level(v, cfg::MEDIUM_STRESS_IMPACT.get(), cfg::HIGH_STRESS_IMPACT.get());
        if let Some((long, by)) = growing(path) {
            let say = |k: &str| host.translate(k).unwrap_or_else(|| k.to_owned());
            let text = if goggles { format!("{} x {}", amount(v), say(by)) } else { format!(" {}", say("simulated.tooltip.dynamic_stress_impact")) };
            out.push(styled(&tr(host, "tooltip.stressImpact"), "gray"));
            out.push(styled(&format!(" {} {text}", "\u{2588}".repeat(long)), COLORS[at]));
        } else {
            part(&mut out, v, at, at, "stressImpact");
        }
    }
    if let Some(v) = cfg::stress("capacity", path).or(addon.map(|a| a.1)).filter(|v| *v > 0.0) {
        let at = level(v, cfg::MEDIUM_CAPACITY.get(), cfg::HIGH_CAPACITY.get());
        part(&mut out, v, at, 2 - at, "capacityProvided");
        if let Some((rpm, less)) = generated(path).filter(|_| goggles) {
            let amount = format!("{}{}", crate::goggles::number(host, v * rpm), tr(host, "generic.unit.stress"));
            let amount = if less { tr(host, "tooltip.up_to").replace("%1$s", &amount).replace("%s", &amount) } else { amount };
            out.push(styled(&format!(" -> {amount}"), "dark_gray"));
        }
    }
    if !out.is_empty() {
        out.insert(0, Text::literal(""));
    }
    out
}

/// `ClientEvents.addToItemTooltip` (`enableTooltips`).
pub(crate) fn gather(host: &dyn ClientHost, e: &mut mod_api::RenderTooltipGatherComponentsEvent<'_>) {
    if !cfg::ENABLE_TOOLTIPS.get() {
        return;
    }
    let id = e.stack.item().id(host).to_string();
    let own = id.strip_prefix("create:");
    let path = own.unwrap_or(&id);
    let held = host.modifiers();
    if let Some(key) = own.map_or_else(|| flying_key(host, &id), |p| key(host, p)) {
        // `SimColors.EPIC_OURPLE` and the colour of an epic item.
        let palette = if id == "simulated:creative_physics_staff" { ["#A500AA", "light_purple"] } else { [PRIMARY, HIGHLIGHT] };
        let lines = description(host, &key, palette, held.shift(), held.control());
        let at = e.elements.len().min(1);
        e.elements.splice(at..at, lines.into_iter().map(|t| TooltipElement::Text(t, 0xFFFF_FFFF)));
    }
    e.elements.extend(kinetic(host, path).into_iter().map(|t| TooltipElement::Text(t, 0xFFFF_FFFF)));
}
