//! Create (MIT) — GoggleOverlayRenderer, IHaveGoggleInformation, IHaveHoveringInformation, IRotate (SpeedLevel,
//! StressImpact), TooltipHelper и `addToGoggleTooltip` / `addToTooltip` блок-сущностей; RemovedGuiUtils.
//! Подсказка у прицела: сведения о блоке в инженерных очках и советы, видные без них.
//! Тексты — строки Create на языке игрока.

use super::*;
use crate::kinetics::Kind;
use mod_api::{ClientHost, Compound, DrawContext, Tag};

/// Кусок строки и его цвет.
pub(crate) type Span = (String, u32);

pub(crate) const WHITE: u32 = 0xFF_FFFFFF;
pub(crate) const GRAY: u32 = 0xFF_AAAAAA;
pub(crate) const DARK_GRAY: u32 = 0xFF_555555;
const GOLD: u32 = 0xFF_FFAA00;
pub(crate) const AQUA: u32 = 0xFF_55FFFF;
pub(crate) const BLUE: u32 = 0xFF_5555FF;
pub(crate) const GREEN: u32 = 0xFF_55FF55;
const YELLOW: u32 = 0xFF_FFFF55;
const RED: u32 = 0xFF_FF5555;
const PINK: u32 = 0xFF_FF55FF;
pub(crate) const DARK_GREEN: u32 = 0xFF_00AA00;
pub(crate) const DARK_RED: u32 = 0xFF_AA0000;

/// Блок под прицелом.
pub(crate) struct Target {
    /// Тело (0 — мир) и клетка в его сетке.
    pub body: u64,
    pub pos: IVec3,
    /// Настоящая клетка блока; None — участок тела ещё не пришёл.
    pub real: Option<IVec3>,
    pub state: String,
}

#[derive(Default)]
pub(crate) struct Tip {
    lines: Vec<Vec<Span>>,
    /// Зачёркнутая строка (`ChatFormatting.STRIKETHROUGH`).
    struck: Option<usize>,
}

impl Tip {
    /// `LangBuilder.forGoggles`: отступ 4 пробела (место под значок) и ещё `indent`.
    pub fn push(&mut self, indent: usize, spans: Vec<Span>) {
        let mut line = vec![(" ".repeat(4 + indent), WHITE)];
        line.extend(spans);
        self.lines.push(line);
    }

    pub fn blank(&mut self) {
        self.lines.push(Vec::new());
    }
}

/// `CreateLang.translateDirect(key).getString()`.
pub(crate) fn tr(host: &dyn ClientHost, key: &str) -> String {
    host.translate(&format!("create.{key}")).unwrap_or_else(|| format!("create.{key}"))
}

/// Перевод с подставленными кусками своего цвета.
pub(crate) fn fill(pattern: &str, color: u32, args: &[Span]) -> Vec<Span> {
    let mut out = Vec::new();
    let mut rest = pattern;
    let mut plain = 0;
    loop {
        let next = args
            .iter()
            .enumerate()
            .filter_map(|(i, a)| {
                let mark = format!("%{}$s", i + 1);
                rest.find(&mark).map(|at| (at, mark.len(), a))
            })
            .min_by_key(|(at, ..)| *at);
        // У надписей Create Simulated место без номера.
        let next = next.or_else(|| Some((rest.find("%s")?, 2, args.get(plain)?)));
        let Some((at, len, arg)) = next else { break };
        if at > 0 {
            out.push((rest[..at].to_owned(), color));
        }
        out.push(arg.clone());
        plain += 1;
        rest = &rest[at + len..];
    }
    if !rest.is_empty() {
        out.push((rest.to_owned(), color));
    }
    out
}

/// `LangNumberFormat.format`: до двух знаков дроби, разряды по правилам языка.
pub(crate) fn number(host: &dyn ClientHost, v: f64) -> String {
    let russian = host.client_session().client_language().is_some_and(|l| l.starts_with("ru"));
    let (group, point) = if russian { (' ', ',') } else { (',', '.') };
    let hundredths = (v.abs() * 100.0).round_ties_even() as u64;
    let whole = (hundredths / 100).to_string();
    let mut out = String::new();
    if v < 0.0 && hundredths > 0 {
        out.push('-');
    }
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i) % 3 == 0 {
            out.push(group);
        }
        out.push(c);
    }
    let part = format!("{:02}", hundredths % 100);
    let part = part.trim_end_matches('0');
    if !part.is_empty() {
        out.push(point);
        out.push_str(part);
    }
    out
}

/// `TooltipHelper.makeProgressBar`.
fn progress(filled: usize) -> String {
    format!(" {}{} ", "\u{2588}".repeat(filled), "\u{2592}".repeat(3 - filled))
}

/// `TooltipHelper.cutTextComponent` с `Palette.GRAY_AND_WHITE`.
fn cut(tip: &mut Tip, text: &str, width: &dyn Fn(&str) -> f32) {
    for row in crate::exception::cut(text, width) {
        tip.push(0, row.into_iter().map(|(t, lit)| (t, if lit { WHITE } else { GRAY })).collect());
    }
}

/// `TooltipHelper.addHint`.
fn hint(host: &dyn ClientHost, tip: &mut Tip, key: &str, width: &dyn Fn(&str) -> f32) {
    tip.push(0, vec![(tr(host, &format!("{key}.title")), GOLD)]);
    cut(tip, &tr(host, key), width);
}

/// `Component.translatable(stack.getDescriptionId())`.
fn item_name(host: &dyn ClientHost, id: &str) -> String {
    let stack = mod_api::Identifier::parse(id).ok().and_then(|i| host.item_key(&i)).and_then(|k| mod_api::ItemStack::new(k, 1));
    stack.map_or_else(|| id.to_owned(), |s| host.hover_name(&s))
}

/// `FluidStack.getHoverName`; у зелья — `PotionFluidType.getDescriptionId`.
pub(crate) fn fluid_name(host: &dyn ClientHost, kind: &crate::material_potions::Kind) -> String {
    let id = kind.id();
    let key = if id == crate::material_potions::POTION {
        let data = kind.tag();
        let text = |t: Option<&Tag>| match t {
            Some(Tag::String(s)) => Some(s.to_string_lossy()),
            _ => None,
        };
        let bottle = text(data.as_ref().and_then(|d| d.get(crate::material_potions::BOTTLE)));
        let item = match bottle.as_deref().map(str::to_lowercase).as_deref() {
            Some("splash") => "splash_potion",
            Some("lingering") => "lingering_potion",
            _ => "potion",
        };
        let potion = text(data.as_ref().and_then(|d| d.get("minecraft:potion_contents")).and_then(|c| c.get("potion")));
        format!("item.minecraft.{item}.effect.{}", potion_name(potion.as_deref()))
    } else {
        let (ns, path) = id.split_once(':').unwrap_or(("minecraft", id));
        let path = path.strip_prefix("flowing_").unwrap_or(path);
        let kind = if ns == "minecraft" { "block" } else { "fluid" };
        format!("{kind}.{ns}.{path}")
    };
    host.translate(&key).unwrap_or(key)
}

/// `Potion.getName`: у долгих и сильных зелий имя общее; без зелья — `empty`.
fn potion_name(id: Option<&str>) -> &str {
    let Some(id) = id else { return "empty" };
    let path = id.split_once(':').map_or(id, |(_, p)| p);
    path.strip_prefix("long_").or_else(|| path.strip_prefix("strong_")).unwrap_or(path)
}

fn nbt(host: &dyn ClientHost, p: IVec3) -> Option<Compound> {
    let level = host.local_player()?.entity().level(host)?;
    host.block_entity(level, p.to_array())?.data(host)
}

/// `IHaveGoggleInformation.containedFluidTooltip`.
pub(crate) fn contained_fluid(host: &dyn ClientHost, tip: &mut Tip, fluid: Option<(crate::material_potions::Kind, u32)>, capacity: u32) {
    let mb = tr(host, "generic.unit.millibuckets");
    let amount = |n: u32| format!("{}{mb}", number(host, n as f64));
    tip.push(0, vec![(tr(host, "gui.goggles.fluid_container"), WHITE)]);
    if let Some((kind, n)) = fluid {
        tip.push(1, vec![(fluid_name(host, &kind), GRAY)]);
        tip.push(1, vec![(amount(n), GOLD), (" / ".into(), GRAY), (amount(capacity), DARK_GRAY)]);
    } else {
        tip.push(1, vec![(tr(host, "gui.goggles.fluid_container.capacity"), GRAY), (amount(capacity), GOLD)]);
    }
}

fn stress_line(host: &dyn ClientHost, tip: &mut Tip, total: f64) {
    tip.push(1, vec![
        (format!("{}{} ", number(host, total), tr(host, "generic.unit.stress")), AQUA),
        (tr(host, "gui.goggles.at_current_speed"), DARK_GRAY),
    ]);
}

/// `KineticBlockEntity.addStressImpactStats`.
fn stress_impact(host: &dyn ClientHost, tip: &mut Tip, total: f64) {
    tip.push(0, vec![(tr(host, "tooltip.stressImpact"), GRAY)]);
    stress_line(host, tip, total);
}

/// `GeneratingKineticBlockEntity.addToGoggleTooltip`.
fn generator(host: &dyn ClientHost, tip: &mut Tip, total: f64) {
    tip.push(0, vec![(tr(host, "gui.goggles.generator_stats"), WHITE)]);
    tip.push(0, vec![(tr(host, "tooltip.capacityProvided"), GRAY)]);
    stress_line(host, tip, total);
}

/// `SpeedLevel.of`: (ключ, закрашено делений, цвет).
fn speed_level(speed: f32) -> (&'static str, usize, u32) {
    match speed.abs() {
        s if s >= cfg::FAST_SPEED.get() => ("fast", 3, PINK),
        s if s >= cfg::MEDIUM_SPEED.get() => ("medium", 2, AQUA),
        s if s >= 1.0 => ("slow", 1, GREEN),
        _ => ("none", 0, DARK_GRAY),
    }
}

/// `StressImpact.of`: (ключ, закрашено делений, `relativeColor`).
fn stress_level(share: f64) -> (&'static str, usize, u32) {
    if share > 1.0 {
        ("overstressed", 3, RED)
    } else if share > 0.75 {
        ("high", 3, GOLD)
    } else if share > 0.5 {
        ("medium", 2, YELLOW)
    } else {
        ("low", 1, GREEN)
    }
}

/// `addToGoggleTooltip`: добавлено ли что-нибудь.
fn goggle_info(host: &dyn ClientHost, t: &Target, tip: &mut Tip, width: &dyn Fn(&str) -> f32) -> Option<()> {
    let block = kinetics::block_of(&t.state);
    // Блок аддона: его строки, потом нагрузка и мощность.
    let mut own = Tip::default();
    if crate::api::goggles::fill_after(host, t, &mut own) {
        kinetic(host, t, tip, width);
        tip.lines.append(&mut own.lines);
        return (!tip.lines.is_empty()).then_some(());
    }
    if crate::api::goggles::fill(host, t, tip) {
        let mut stats = Tip::default();
        if kinetic(host, t, &mut stats, width).is_some() {
            if !tip.lines.is_empty() {
                tip.blank();
            }
            tip.lines.append(&mut stats.lines);
        }
        return (!tip.lines.is_empty()).then_some(());
    }
    if block == crate::redstone::ANALOG_LEVER {
        let v = crate::redstone::client_lever_state(t.real?)?;
        tip.push(0, fill(&tr(host, "tooltip.analogStrength"), WHITE, &[(v.to_string(), WHITE)]));
        return Some(());
    }
    if block == crate::whistle::ID {
        let notes = tr(host, "generic.notes");
        let notes: Vec<&str> = notes.split(';').collect();
        let note = notes[crate::whistle::client_pitch(host, t.real?)? % notes.len()];
        tip.push(0, fill(&tr(host, "generic.pitch"), WHITE, &[(note.to_owned(), WHITE)]));
        return Some(());
    }
    if block == crate::engine::ID {
        generator(host, tip, crate::engine::goggle_power(host, t.real?, &t.state)? as f64);
        return Some(());
    }
    if let Some((fluid, capacity)) = t.real.and_then(|p| crate::fluids::client_contents(host, p, &t.state)) {
        if !crate::steam::goggles(host, t.real?, tip) {
            contained_fluid(host, tip, fluid, capacity);
        }
        return Some(());
    }
    if block == crate::processing::BASIN {
        return basin(host, tip, t.real?);
    }
    if crate::transport::is_chute_block(block) {
        return chute(host, tip, t.real?);
    }
    if let Some(stacks) = t.real.and_then(|p| crate::tunnel::client_group(host, p, &t.state)) {
        tip.push(0, vec![(tr(host, "tooltip.brass_tunnel.contains"), WHITE)]);
        for s in stacks {
            let args = [(host.hover_name(&s), GRAY), (s.count().to_string(), GRAY)];
            tip.push(0, fill(&tr(host, "tooltip.brass_tunnel.contains_entry"), GRAY, &args));
        }
        tip.push(0, vec![(tr(host, "tooltip.brass_tunnel.retrieve"), DARK_GRAY)]);
        return Some(());
    }
    kinetic(host, t, tip, width)
}

/// `BasinBlockEntity.addToGoggleTooltip`.
fn basin(host: &dyn ClientHost, tip: &mut Tip, p: IVec3) -> Option<()> {
    let (items, fluids) = crate::processing::client_contents(&nbt(host, p)?);
    if items.is_empty() && fluids.is_empty() {
        return None;
    }
    tip.push(0, vec![(tr(host, "gui.goggles.basin_contents"), WHITE)]);
    for (id, n) in items {
        tip.push(1, vec![(item_name(host, &id), GRAY), (format!(" x{n}"), GREEN)]);
    }
    let mb = tr(host, "generic.unit.millibuckets");
    for (kind, n) in fluids {
        tip.push(1, vec![(format!("{} ", fluid_name(host, &kind)), GRAY), (format!("{}{mb}", number(host, n as f64)), BLUE)]);
    }
    Some(())
}

/// `ChuteBlockEntity.addToGoggleTooltip`.
fn chute(host: &dyn ClientHost, tip: &mut Tip, p: IVec3) -> Option<()> {
    let c = crate::chute::client_info(&nbt(host, p)?);
    tip.push(0, vec![(tr(host, "tooltip.chute.header"), WHITE)]);
    let mut say = |key: &str| tip.push(0, vec![(tr(host, &format!("tooltip.chute.{key}")), GRAY)]);
    if c.pull == 0.0 && c.push == 0.0 {
        say("no_fans_attached");
    }
    if c.pull != 0.0 {
        say(if c.pull > 0.0 { "fans_pull_up" } else { "fans_push_down" });
    }
    if c.push != 0.0 {
        say(if c.push > 0.0 { "fans_push_up" } else { "fans_pull_down" });
    }
    let way = if crate::chute::item_motion(c.pull, c.push) < 0.0 { "down" } else { "up" };
    tip.push(0, vec![(format!("-> {}", tr(host, &format!("tooltip.chute.items_move_{way}"))), YELLOW)]);
    if let Some((id, n)) = c.item {
        let args = [(item_name(host, &id), GREEN), (n.to_string(), GREEN)];
        tip.push(0, fill(&tr(host, "tooltip.chute.contains"), GREEN, &args));
    }
    Some(())
}

/// Скорость без перегрузки (`getTheoreticalSpeed`) и сеть: нагрузка, мощность.
fn network(t: &Target) -> (f32, Option<(f32, f32)>) {
    match kinetics::client_net(t.body, t.pos) {
        Some((stress, capacity, speed)) => (speed, Some((stress, capacity))),
        None if t.body == 0 => (kinetics::world_speed(t.pos), None),
        None => (kinetics::body_speed(t.body, t.pos), None),
    }
}

fn overstressed(net: Option<(f32, f32)>) -> bool {
    net.is_some_and(|(stress, capacity)| stress > capacity + 1e-3)
}

/// Кинетические блоки.
fn kinetic(host: &dyn ClientHost, t: &Target, tip: &mut Tip, width: &dyn Fn(&str) -> f32) -> Option<()> {
    let n = kinetics::parse(&t.state)?;
    let (speed, net) = network(t);
    match n.kind {
        Kind::Gauge { valve: true, .. } => return None,
        Kind::Gauge { stress: true, .. } => {
            stressometer(host, tip, speed, net);
            return Some(());
        }
        Kind::Gauge { .. } => {
            tip.push(0, vec![(tr(host, "gui.gauge.info_header"), WHITE)]);
            tip.push(0, vec![(tr(host, "gui.speedometer.title"), GRAY)]);
            // `GaugeBlockEntity` берёт `speed`, поэтому при перегрузке — прежняя скорость серым.
            let (key, bars, color) = speed_level(speed);
            let text = format!(
                "{}{} ({} {}) ",
                progress(bars),
                tr(host, &format!("tooltip.speedRequirement.{key}")),
                number(host, speed.abs() as f64),
                tr(host, "generic.unit.rpm")
            );
            let stuck = overstressed(net);
            tip.push(0, vec![(text, if stuck { DARK_GRAY } else { color })]);
            tip.struck = stuck.then_some(tip.lines.len() - 1);
            return Some(());
        }
        _ => {}
    }
    // A block that sets its stress itself: the client only knows what was described.
    let own_su = |described: f64| {
        let f = crate::api::goggles::STRESS.get(kinetics::block_of(&t.state)).filter(|_| described != 0.0);
        f.map_or(described, |f| t.real.and_then(|p| nbt(host, p)).map_or(0.0, |c| f(&c)))
    };
    let per_rpm = own_su(kinetics::impact(n.kind));
    let impact = per_rpm * speed.abs() as f64;
    let has_impact = per_rpm != 0.0;
    if let Kind::Deployer { .. } = n.kind {
        let d = crate::deployer::client_info(&nbt(host, t.real?)?);
        tip.push(0, vec![(tr(host, "tooltip.deployer.header"), WHITE)]);
        tip.push(0, vec![(tr(host, if d.punch { "tooltip.deployer.punching" } else { "tooltip.deployer.using" }), YELLOW)]);
        if let Some((id, count)) = d.held {
            let args = [(item_name(host, &id), GREEN), (count.to_string(), GREEN)];
            tip.push(0, fill(&tr(host, "tooltip.deployer.contains"), GREEN, &args));
        }
        if has_impact {
            tip.blank();
            stress_impact(host, tip, impact);
        }
        return Some(());
    }
    if has_impact {
        tip.push(0, vec![(tr(host, "gui.goggles.kinetic_stats"), WHITE)]);
        stress_impact(host, tip, impact);
    }
    let capacity = own_su(kinetics::capacity(n.kind));
    if capacity != 0.0 {
        // `getGeneratedSpeed`: если сеть крутит другой источник, считается своя скорость.
        let own = kinetics::fixed_speed(&n).filter(|s| *s != 0.0 && speed != 0.0).unwrap_or(speed as f64);
        generator(host, tip, capacity * own.abs());
    }
    // Второй вал (`ExtraKinetics`): его строки после своих.
    if let Some(power) = (kinetics::block_of(&t.state) == crate::torsion::ID).then(|| crate::torsion::output_power(t.real)).flatten() {
        if !tip.lines.is_empty() {
            tip.blank();
        }
        let name = host.translate("simulated.extra_kinetics.torsion_output").unwrap_or_default();
        let head = host.translate("simulated.extra_kinetics.information").unwrap_or_default();
        tip.push(0, fill(&head, WHITE, &[(name, AQUA)]));
        generator(host, tip, power);
    }
    if matches!(n.kind, Kind::Hose { .. }) && t.real.is_some_and(|p| crate::hose::client_infinite(host, p)) {
        hint(host, tip, "hint.hose_pulley", width);
    }
    (!tip.lines.is_empty()).then_some(())
}

/// `StressGaugeBlockEntity.addToGoggleTooltip`.
fn stressometer(host: &dyn ClientHost, tip: &mut Tip, speed: f32, net: Option<(f32, f32)>) {
    tip.push(0, vec![(tr(host, "gui.gauge.info_header"), WHITE)]);
    tip.push(0, vec![(tr(host, "gui.stressometer.title"), GRAY)]);
    if speed == 0.0 {
        tip.push(0, vec![(format!("{}{}", progress(0), tr(host, "gui.stressometer.no_rotation")), DARK_GRAY)]);
        return;
    }
    let (stress, capacity) = net.unwrap_or_default();
    let (stress, capacity) = (stress as f64, capacity as f64);
    let share = stress / if capacity == 0.0 { 1.0 } else { capacity };
    let (key, bars, color) = stress_level(share);
    let text = format!("{}{} ({}%) ", progress(bars), tr(host, &format!("tooltip.stressImpact.{key}")), (share * 100.0) as i32);
    tip.push(0, vec![(text, color)]);
    tip.push(0, vec![(tr(host, "gui.stressometer.capacity"), GRAY)]);
    let su = tr(host, "generic.unit.stress");
    let left = capacity - stress;
    let mut line = vec![(format!("{}{su}", number(host, left)), color)];
    if left != capacity {
        line.push((" / ".into(), GRAY));
        line.push((format!("{}{su}", number(host, capacity)), DARK_GRAY));
    }
    tip.push(1, line);
}

/// `addToTooltip`: подсказки, видные и без очков.
fn hover_info(host: &dyn ClientHost, t: &Target, sneaking: bool, tip: &mut Tip, width: &dyn Fn(&str) -> f32) -> Option<()> {
    let block = kinetics::block_of(&t.state);
    if block == crate::frogport::FROGPORT {
        crate::frogport::client_failed(&nbt(host, t.real?)?).then(|| hint(host, tip, "hint.blocked_frogport", width))?;
        return Some(());
    }
    if block == crate::stockticker::TICKER {
        let me = host.local_player()?.uuid();
        let payments = crate::stockticker::client_payments(&nbt(host, t.real?)?, me)?;
        tip.push(0, vec![(tr(host, "stock_ticker.contains_payments"), WHITE)]);
        for (id, n) in payments {
            tip.push(0, vec![(format!("{} x{n}", item_name(host, &id)), GREEN)]);
        }
        tip.push(0, vec![(tr(host, "stock_ticker.click_to_retrieve"), GRAY)]);
        return Some(());
    }
    let Some(n) = kinetics::parse(&t.state) else {
        crate::api::goggles::fill_hover(host, t, tip);
        return (!tip.lines.is_empty()).then_some(());
    };
    let (theoretical, net) = network(t);
    if overstressed(net) && cfg::ENABLE_OVERSTRESSED_TOOLTIP.get() {
        tip.push(0, vec![(tr(host, "gui.stressometer.overstressed"), GOLD)]);
        cut(tip, &tr(host, "gui.contraptions.network_overstressed"), width);
        return Some(());
    }
    // `getMinimumRequiredSpeedLevel`: миксер и табло — не ниже средней скорости.
    let minimum = match n.kind {
        Kind::Mixer | Kind::Board { .. } => cfg::MEDIUM_SPEED.get(),
        Kind::Addon(a) => a.minimum(),
        _ => 0.0,
    };
    if theoretical != 0.0 && theoretical.abs() < minimum {
        tip.push(0, vec![(tr(host, "tooltip.speedRequirement"), GOLD)]);
        let name = host.translate(&crate::displaylink::block_name_key(host, block)).unwrap_or_else(|| block.to_owned());
        cut(tip, &tr(host, "gui.contraptions.not_fast_enough").replace("%1$s", &name), width);
        return Some(());
    }
    match n.kind {
        Kind::Addon(_) => {
            crate::api::goggles::fill_hover(host, t, tip);
            (!tip.lines.is_empty()).then_some(())
        }
        Kind::Deployer { .. } => {
            let full = theoretical != 0.0 && crate::deployer::client_info(&nbt(host, t.real?)?).overflow;
            full.then(|| hint(host, tip, "hint.full_deployer", width))
        }
        Kind::Arm => (!sneaking && crate::arm::client_no_targets(&nbt(host, t.real?)?)).then(|| hint(host, tip, "hint.mechanical_arm_no_targets", width)),
        Kind::Bearing { windmill } => {
            if sneaking || (!windmill && theoretical == 0.0) || kinetics::bearing_running(t.body, t.pos) {
                return None;
            }
            let level = host.local_player()?.entity().level(host)?;
            let front = t.real? + crate::transport::facing_vec(&t.state)?;
            let st = level.block_state(host, front.to_array())?;
            let free = host.block_state_string(st).is_none_or(|s| kinetics::block_of(&s).ends_with(":air")) || host.block_states().replaceable(st) == Some(true);
            (!free).then(|| hint(host, tip, "hint.empty_bearing", width))
        }
        _ => None,
    }
}

/// `GoggleOverlayRenderer`: длина штока поршня, если по обе стороны есть поршень.
fn pole_length(host: &dyn ClientHost, t: &Target) -> Option<i32> {
    if kinetics::block_of(&t.state) != crate::bearing::POLE {
        return None;
    }
    let level = host.local_player()?.entity().level(host)?;
    let at = |p: IVec3| crate::transport::state_at(host, level, p);
    let (p, f) = (t.real?, crate::transport::facing_vec(&t.state)?);
    let (mut poles, mut piston) = (1, false);
    for dir in [f, -f] {
        let mut q = p + dir;
        // `PoleHelper.attachedPoles`: штоки той же оси.
        while (q - p).abs().max_element() <= 256 {
            let s = at(q);
            if kinetics::block_of(&s) != crate::bearing::POLE || crate::transport::facing_vec(&s).is_none_or(|g| g.abs() != f.abs()) {
                break;
            }
            poles += 1;
            q += dir;
        }
        piston |= matches!(kinetics::block_of(&at(q)), "create:mechanical_piston" | "create:sticky_mechanical_piston");
    }
    piston.then_some(poles)
}

/// Все строки подсказки (`GoggleOverlayRenderer.renderOverlay`).
fn collect(host: &dyn ClientHost, t: &Target, goggles: bool, sneaking: bool, width: &dyn Fn(&str) -> f32) -> Tip {
    // `IProxyHoveringInformation`: часть большого водяного колеса показывает его ось.
    let master = t.real.filter(|_| kinetics::block_of(&t.state) == "create:water_wheel_structure").and_then(|p| wheel_master(host, p));
    let master = master.map(|(d, state)| Target { body: t.body, pos: t.pos + d, real: t.real.map(|p| p + d), state });
    let t = master.as_ref().unwrap_or(t);
    let mut tip = Tip::default();
    if goggles && goggle_info(host, t, &mut tip, width).is_none() {
        tip = Tip::default();
    }
    if goggles {
        crate::propellers::tooltip(host, t.body, t.pos, &t.state, &mut tip);
    }
    let mut hover = Tip::default();
    if hover_info(host, t, sneaking, &mut hover, width).is_some() {
        if !tip.lines.is_empty() {
            tip.blank();
        }
        tip.lines.append(&mut hover.lines);
    } else if t.body != 0 && crate::railway::train::visual::derailed(t.body) {
        if !tip.lines.is_empty() {
            tip.blank();
        }
        hint(host, &mut tip, "hint.derailed_train", width);
    }
    // `IDisplayAssemblyExceptions.addExceptionToTooltip`.
    if let Some((title, rows)) = t.real.and_then(|p| crate::exception::tooltip(host, p, width)) {
        if !tip.lines.is_empty() {
            tip.blank();
        }
        tip.push(0, vec![(title, GOLD)]);
        for row in rows {
            tip.push(0, row.into_iter().map(|(t, lit)| (t, if lit { WHITE } else { GRAY })).collect());
        }
    }
    if goggles && let Some(poles) = pole_length(host, t) {
        if !tip.lines.is_empty() {
            tip.blank();
        }
        tip.push(0, vec![(format!("{} {poles}", tr(host, "gui.goggles.pole_length")), WHITE)]);
    }
    tip
}

/// `WaterWheelStructuralBlock.getMaster`: сдвиг до оси большого колеса и её состояние.
fn wheel_master(host: &dyn ClientHost, p: IVec3) -> Option<(IVec3, String)> {
    let level = host.local_player()?.entity().level(host)?;
    let mut q = p;
    for _ in 0..3 {
        let s = crate::transport::state_at(host, level, q);
        match kinetics::block_of(&s) {
            "create:water_wheel_structure" => q += crate::transport::facing_vec(&s)?,
            "create:large_water_wheel" => return Some((q - p, s)),
            _ => return None,
        }
    }
    None
}

/// `hoverTicks`: кадры, пока подсказка видна.
static HOVER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

pub(crate) fn hidden() {
    HOVER.store(0, std::sync::atomic::Ordering::Relaxed);
}

/// Нарисовать подсказку о блоке `t`.
pub(crate) fn render(host: &dyn ClientHost, draw: &mut dyn DrawContext, t: &Target, goggles: bool, sneaking: bool) {
    let Tip { lines, struck } = collect(host, t, goggles, sneaking, &|s| draw.text_width(s));
    if lines.is_empty() {
        return hidden();
    }
    let ticks = HOVER.fetch_add(1, std::sync::atomic::Ordering::Relaxed).saturating_add(1);
    let [sw, sh] = draw.size();
    let w = lines.iter().map(|l| l.iter().map(|(t, _)| draw.text_width(t)).sum::<f32>()).fold(0.0, f32::max);
    let h = 8.0 + if lines.len() > 1 { 2.0 + (lines.len() - 1) as f32 * 10.0 } else { 0.0 };
    let (ox, oy) = (cfg::OVERLAY_OFFSET_X.get() as f32, cfg::OVERLAY_OFFSET_Y.get() as f32);
    let x0 = ((sw / 2.0).floor() + ox).min(sw - w - 20.0);
    let y0 = ((sh / 2.0).floor() + oy).min(sh - h - 20.0);
    let fade = (ticks as f32 / 24.0).min(1.0);
    let x0 = x0 + (1.0 - fade).powi(3) * (ox + 0.5).signum() * 8.0;
    // `RemovedGuiUtils.drawHoveringText`.
    let x = if x0 + 12.0 + w + 4.0 > sw { (x0 - 16.0 - w).max(4.0) } else { x0 + 12.0 };
    let y = (y0 - 12.0).max(4.0).min((sh - h - 4.0).max(4.0));
    let shade = |argb: u32| ((argb >> 24) as f32 * fade) as u32 & 0xFF;
    let alpha = |argb: u32| shade(argb) << 24 | argb & 0xFF_FFFF;
    let (back, top, bottom) = if cfg::CUSTOM_COLORS_OVERLAY.get() {
        (cfg::CUSTOM_BACKGROUND_OVERLAY.get() as u32, cfg::CUSTOM_BORDER_TOP_OVERLAY.get() as u32, cfg::CUSTOM_BORDER_BOT_OVERLAY.get() as u32)
    } else {
        (0xB4_100010, 0x50_5000FF, 0x50_28007F)
    };
    let (back, top, bottom) = (alpha(back), alpha(top), alpha(bottom));
    draw.fill([x - 3.0, y - 4.0, w + 6.0, 1.0], back);
    draw.fill([x - 3.0, y + h + 3.0, w + 6.0, 1.0], back);
    draw.fill([x - 4.0, y - 3.0, w + 8.0, h + 6.0], back);
    draw.fill_gradient([x - 3.0, y - 2.0, 1.0, h + 4.0], top, bottom);
    draw.fill_gradient([x + w + 2.0, y - 2.0, 1.0, h + 4.0], top, bottom);
    draw.fill([x - 3.0, y - 3.0, w + 6.0, 1.0], top);
    draw.fill([x - 3.0, y + h + 2.0, w + 6.0, 1.0], bottom);
    let mut ty = y;
    for (i, line) in lines.iter().enumerate() {
        let mut tx = x;
        for (text, color) in line {
            draw.text(text, [tx, ty], *color, true);
            let w = draw.text_width(text);
            if struck == Some(i) && !text.trim().is_empty() {
                draw.fill([tx - 1.0, ty + 3.5, w + 1.0, 1.0], *color);
            }
            tx += w;
        }
        ty += if i == 0 { 12.0 } else { 10.0 };
    }
    if let Some(key) = mod_api::Identifier::parse(crate::createui::GOGGLES).ok().and_then(|i| host.item_key(&i)) {
        draw.item(key, [x0 + 10.0, y0 - 16.0], 16.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments_keep_their_colors() {
        assert_eq!(fill("> %1$s x%2$s", GRAY, &[("Dirt".into(), RED), ("3".into(), GRAY)]), vec![
            ("> ".to_owned(), GRAY),
            ("Dirt".to_owned(), RED),
            (" x".to_owned(), GRAY),
            ("3".to_owned(), GRAY)
        ]);
        assert_eq!(fill("%2$s:%1$s", GRAY, &[("a".into(), RED), ("b".into(), RED)])[0].0, "b");
    }

    #[test]
    fn levels_match_create_thresholds() {
        assert_eq!([0.5, 1.0, -30.0, 100.0].map(|s| speed_level(s).0), ["none", "slow", "medium", "fast"]);
        assert_eq!([0.5, 0.75, 1.0, 1.01].map(|s| stress_level(s).0), ["low", "medium", "high", "overstressed"]);
        assert_eq!(progress(2), " \u{2588}\u{2588}\u{2592} ");
    }

    #[test]
    fn potion_names_drop_strength_and_length() {
        assert_eq!(potion_name(Some("minecraft:strong_healing")), "healing");
        assert_eq!(potion_name(Some("minecraft:long_night_vision")), "night_vision");
        assert_eq!(potion_name(None), "empty");
    }
}
