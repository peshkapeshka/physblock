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
fn cut(host: &dyn ClientHost, text: &str, indent: &str, out: &mut Vec<Text>) {
    let width = |s: &str| host.text_width(&Text::literal(s)).unwrap_or(0) as f32;
    for row in crate::exception::cut(text, &width) {
        out.push(row.into_iter().fold(Text::literal(indent), |line, (part, lit)| line.append(styled(&part, if lit { HIGHLIGHT } else { PRIMARY }))));
    }
}

/// `ItemDescription.Builder.build` для нажатых сейчас клавиш.
fn description(host: &dyn ClientHost, key: &str, shift: bool, ctrl: bool) -> Vec<Text> {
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
        cut(host, &summary, "", &mut out);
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
        cut(host, &body, " ", &mut out);
    }
    out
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
    let mut part = |v: f64, at: usize, shade: usize, name: &str| {
        out.push(styled(&tr(host, &format!("tooltip.{name}")), "gray"));
        let text = if goggles { amount(v) } else { tr(host, &format!("tooltip.{name}.{}", NAMES[at])) };
        out.push(styled(&(bar(at + 1) + &text), COLORS[shade]));
    };
    if let Some(v) = cfg::stress("impact", path).filter(|v| *v > 0.0) {
        let at = level(v, cfg::MEDIUM_STRESS_IMPACT.get(), cfg::HIGH_STRESS_IMPACT.get());
        part(v, at, at, "stressImpact");
    }
    if let Some(v) = cfg::stress("capacity", path).filter(|v| *v > 0.0) {
        let at = level(v, cfg::MEDIUM_CAPACITY.get(), cfg::HIGH_CAPACITY.get());
        part(v, at, 2 - at, "capacityProvided");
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
    let Some(path) = id.strip_prefix("create:") else { return };
    let held = host.modifiers();
    if let Some(key) = key(host, path) {
        let lines = description(host, &key, held.shift(), held.control());
        let at = e.elements.len().min(1);
        e.elements.splice(at..at, lines.into_iter().map(|t| TooltipElement::Text(t, 0xFFFF_FFFF)));
    }
    e.elements.extend(kinetic(host, path).into_iter().map(|t| TooltipElement::Text(t, 0xFFFF_FFFF)));
}
