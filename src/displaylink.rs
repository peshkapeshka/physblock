//! Create (MIT) — StationSummaryDisplaySource (original flap rows, source options and layout).
//! Create (MIT) — ObservedTrainNameSource and TrainStatusDisplaySource.
//! Передатчик информации Create (`create:display_link`). Порт (Create, MIT):
//! `DisplayLinkBlock` (установка на грань, `POWERED`, `shouldBePowered`, `notifyGatherers`,
//! `sendToGatherers`, окно по клику), `DisplayLinkBlockEntity` (`TargetOffset`, `TargetLine`,
//! `Source`, `tickSource`, `onNoLongerPowered`, `updateGatheredData`), `LinkWithBulbBlockEntity`
//! и `LinkBulbRenderer` (лампочка), `ClickToLinkBlockItem` и `DisplayLinkBlockItem` (выбор цели
//! кликом, дальность 64, рамка цели), `DisplayLinkConfigurationPacket`, `DisplayLinkScreen`,
//! `ModularGuiLine`/`ModularGuiLineBuilder`, `ScrollInput`, `SelectionScrollInput`, `Label`
//! (виджеты окна), `DisplaySource`, `SingleLineDisplaySource`,
//! `NumericSingleLineDisplaySource`, `PercentOrProgressBarDisplaySource`,
//! `RedstonePowerDisplaySource`, `TimeOfDayDisplaySource`, `StopWatchDisplaySource`,
//! `KineticSpeedDisplaySource`, `NixieTubeDisplaySource`, `DisplayTarget`,
//! `DisplayTargetStats`, `SignDisplayTarget`, `LecternDisplayTarget`,
//! `SingleLineDisplayTarget`, `NixieTubeDisplayTarget`, `DisplayBoardTarget` (вместе с
//! `flapdisplay.rs`). Источники данных: `AllDisplaySources`, `ValueListDisplaySource`,
//! `ItemNameDisplaySource`, `ItemCountDisplaySource`, `ItemListDisplaySource`,
//! `FluidAmountDisplaySource`, `FluidListDisplaySource`, `CountedItemStackList`, `FluidFormatter`,
//! `PackageAddressDisplaySource`, `AccumulatedItemCountDisplaySource`, `ItemThroughputDisplaySource`,
//! `ScoreboardDisplaySource`, `StatTrackingDisplaySource`, `DeathCounterDisplaySource`,
//! `CurrentFloorDisplaySource`, `EntityNameDisplaySource`, `EnchantPowerDisplaySource`,
//! `FillLevelDisplaySource`, `FactoryGaugeDisplaySource`, `KineticStressDisplaySource`.

use crate::cfg;
use super::*;
use crate::createui::{MOD_ID, UiMsg};
use crate::flapdisplay::{self, Layout, Section};
mod station_summary;
use crate::{kinetics, transport};
use mod_api::{
    BlockEntityPart, BlockEntitySubmitEvent, BlockEntityTickEvent, BlockEntityTickReply, BlockEntityTicksEvent, BlockPart, ClientHost, Compound, DrawContext, HostSide,
    InteractionResult, ItemStack, PlayerRef, Tag, Text, text::TextStyle,
};
use std::collections::{HashMap, HashSet};

pub(crate) const LINK: &str = "create:display_link";
/// `AllDataComponents.CLICK_TO_LINK_DATA`.
pub(crate) const LINK_DATA: &str = "create:click_to_link_data";
const SEP: char = '\u{1f}';
const SUB: char = '\u{1e}';
const DIRS: [IVec3; 6] = [IVec3::NEG_Y, IVec3::Y, IVec3::NEG_Z, IVec3::Z, IVec3::NEG_X, IVec3::X];

// ───────────────────────── текст ─────────────────────────

/// Строка для цели: простой текст или текстовый компонент в JSON (`{"…"}`/`[…]`). JSON
/// разбирает клиент (табло, трубки Никси) или `text_from_json` (табличка, кафедра), так что
/// переводы (`getHoverName`, единицы) показываются на языке игрока, как в Create.
pub(crate) fn is_json(s: &str) -> bool {
    let (a, b) = (s.trim_start(), s.trim_end());
    (a.starts_with("{\"") && b.ends_with('}')) || (a.starts_with('[') && b.ends_with(']'))
}

fn quote(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

fn literal_json(s: &str) -> String {
    format!("{{\"text\":{}}}", quote(s))
}

fn part(s: &str) -> String {
    if is_json(s) { s.to_owned() } else { quote(s) }
}

/// `MutableComponent.append`: подряд.
pub(crate) fn join(parts: &[String]) -> String {
    if !parts.iter().any(|p| is_json(p)) {
        return parts.concat();
    }
    let inner: Vec<String> = parts.iter().filter(|p| !p.is_empty()).map(|p| part(p)).collect();
    format!("[\"\",{}]", inner.join(","))
}

/// `Component.translatable(key, args)`.
pub(crate) fn tr_json(key: &str, args: &[String]) -> String {
    if args.is_empty() {
        format!("{{\"translate\":{}}}", quote(key))
    } else {
        let a: Vec<String> = args.iter().map(|x| part(x)).collect();
        format!("{{\"translate\":{},\"with\":[{}]}}", quote(key), a.join(","))
    }
}

/// NBT текста (компоненты предмета) → JSON.
fn tag_json(t: &Tag) -> String {
    match t {
        Tag::String(s) => quote(&s.to_string_lossy()),
        Tag::Compound(c) => {
            let v: Vec<String> = c.iter().map(|(k, v)| format!("{}:{}", quote(&k.to_string_lossy()), tag_json(v))).collect();
            format!("{{{}}}", v.join(","))
        }
        Tag::List(l) => format!("[{}]", l.iter().map(tag_json).collect::<Vec<_>>().join(",")),
        Tag::Byte(b) => (if *b != 0 { "true" } else { "false" }).into(),
        Tag::Short(v) => v.to_string(),
        Tag::Int(v) => v.to_string(),
        Tag::Long(v) => v.to_string(),
        Tag::Float(v) => f32::from_bits(*v).to_string(),
        Tag::Double(v) => f64::from_bits(*v).to_string(),
        _ => "\"\"".into(),
    }
}

/// Ключ перевода имени блока: у блоков аддонов имя записано в их предмете (`minecraft:item_name`).
pub(crate) fn block_name_key(host: &dyn Host, block: &str) -> String {
    let named = || {
        let stack = ItemStack::new(host.block_item(host.block_key(block)?)?, 1)?;
        match mod_api::ItemResource::of(&stack).value(host, &mod_api::ComponentId::new("minecraft:item_name")?)? {
            Tag::Compound(c) => match c.get(&"translate".into())? {
                Tag::String(s) => s.to_string().ok(),
                _ => None,
            },
            _ => None,
        }
    };
    let plain = || format!("block.{}", block.replace([':', '/'], "."));
    // У своих и ванильных блоков имя всегда по названию.
    if block.starts_with("minecraft:") || block.starts_with("create:") { plain() } else { named().unwrap_or_else(plain) }
}

/// `ItemStack.getHoverName()`: своё имя, иначе `minecraft:item_name` (перевод).
pub(crate) fn item_name_json(host: &dyn Host, stack: &ItemStack) -> String {
    if let Some(t) = crate::package::own(stack, "minecraft:custom_name") {
        return tag_json(&t);
    }
    if let Some(t) = mod_api::ComponentId::new("minecraft:item_name").and_then(|c| mod_api::ItemResource::of(stack).value(host, &c)) {
        return tag_json(&t);
    }
    let id = stack.item().id(host).to_string();
    let (ns, path) = id.split_once(':').unwrap_or(("minecraft", &id));
    let kind = if host.item_block(stack.item()).is_some() { "block" } else { "item" };
    tr_json(&format!("{kind}.{ns}.{path}"), &[])
}

/// `FluidStack.getHoverName()`.
fn fluid_name_json(id: &str) -> String {
    let (ns, path) = id.split_once(':').unwrap_or(("minecraft", id));
    let path = path.strip_prefix("flowing_").unwrap_or(path);
    if ns == "minecraft" {
        return tr_json(&format!("block.minecraft.{path}"), &[]);
    }
    tr_json(&format!("fluid.{ns}.{path}"), &[])
}

/// `FluidFormatter.asComponents`: (число, единица).
fn fluid_parts(amount: i64, shorten: bool) -> (String, String) {
    if shorten && amount >= 1000 {
        return (format!("{:.1}", amount as f64 / 1000.0).replace('.', ","), tr_json("create.generic.unit.buckets", &[]));
    }
    (amount.to_string(), tr_json("create.generic.unit.millibuckets", &[]))
}

/// `FluidFormatter.asString`: длина строки на клиенте.
fn fluid_len(amount: i64, shorten: bool) -> usize {
    let (n, _) = fluid_parts(amount, shorten);
    n.chars().count() + 1 + if shorten && amount >= 1000 { 1 } else { 2 }
}

// ───────────────────────── источники ─────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Src {
    /// Источник аддона (`api::display`): имя его блока.
    Addon(&'static str),
    DeathCount,
    Scoreboard,
    EnchantPower,
    Redstone,
    Nixie,
    ItemNames,
    Boiler,
    CurrentFloor,
    FillLevel,
    GaugeStatus,
    EntityName,
    TimeOfDay,
    StopWatch,
    KineticSpeed,
    KineticStress,
    Accumulate,
    Throughput,
    CountItems,
    ListItems,
    CountFluids,
    ListFluids,
    PackageAddress,
    ObservedTrain,
    TrainStatus,
    StationSummary,
}

const ALL: [Src; 25] = [
    Src::DeathCount,
    Src::Scoreboard,
    Src::EnchantPower,
    Src::Redstone,
    Src::Nixie,
    Src::ItemNames,
    Src::Boiler,
    Src::CurrentFloor,
    Src::FillLevel,
    Src::GaugeStatus,
    Src::EntityName,
    Src::TimeOfDay,
    Src::StopWatch,
    Src::KineticSpeed,
    Src::KineticStress,
    Src::Accumulate,
    Src::Throughput,
    Src::CountItems,
    Src::ListItems,
    Src::CountFluids,
    Src::ListFluids,
    Src::PackageAddress,
    Src::ObservedTrain,
    Src::TrainStatus,
    Src::StationSummary,
];

impl Src {
    fn id(self) -> &'static str {
        match self {
            Src::Addon(block) => block,
            Src::DeathCount => "create:death_count",
            Src::Scoreboard => "create:scoreboard",
            Src::EnchantPower => "create:enchant_power",
            Src::Redstone => "create:redstone_power",
            Src::Nixie => "create:nixie_tube",
            Src::ItemNames => "create:item_names",
            Src::Boiler => "create:boiler",
            Src::CurrentFloor => "create:current_floor",
            Src::FillLevel => "create:fill_level",
            Src::GaugeStatus => "create:gauge_status",
            Src::EntityName => "create:entity_name",
            Src::TimeOfDay => "create:time_of_day",
            Src::StopWatch => "create:stopwatch",
            Src::KineticSpeed => "create:kinetic_speed",
            Src::KineticStress => "create:kinetic_stress",
            Src::Accumulate => "create:accumulate_items",
            Src::Throughput => "create:item_throughput",
            Src::CountItems => "create:count_items",
            Src::ListItems => "create:list_items",
            Src::CountFluids => "create:count_fluids",
            Src::ListFluids => "create:list_fluids",
            Src::PackageAddress => "create:read_package_address",
            Src::ObservedTrain => "create:observed_train_name",
            Src::TrainStatus => "create:train_status",
            Src::StationSummary => "create:station_summary",
        }
    }

    /// `getTranslationKey`.
    fn key(self) -> &'static str {
        match self {
            Src::Addon(block) => crate::api::display::of(block).map_or("", |s| s.title),
            Src::DeathCount => "player_deaths",
            Src::Scoreboard => "scoreboard",
            Src::EnchantPower => "max_enchant_level",
            Src::Redstone => "redstone_power",
            Src::Nixie => "nixie_tube",
            Src::ItemNames => "combine_item_names",
            Src::Boiler => "boiler_status",
            Src::CurrentFloor => "current_floor",
            Src::FillLevel => "fill_level",
            Src::GaugeStatus => "gauge_status",
            Src::EntityName => "entity_name",
            Src::TimeOfDay => "time_of_day",
            Src::StopWatch => "stop_watch",
            Src::KineticSpeed => "kinetic_speed",
            Src::KineticStress => "kinetic_stress",
            Src::Accumulate => "accumulate_items",
            Src::Throughput => "item_throughput",
            Src::CountItems => "count_items",
            Src::ListItems => "list_items",
            Src::CountFluids => "fluid_amount",
            Src::ListFluids => "list_fluids",
            Src::PackageAddress => "read_package_address",
            Src::ObservedTrain => "observed_train_name",
            Src::TrainStatus => "train_status",
            Src::StationSummary => "station_summary",
        }
    }

    /// `DisplaySource.get` (со старыми именами `AllDisplaySources.LEGACY_NAMES`).
    fn from_id(id: &str) -> Option<Src> {
        if let Some(s) = crate::api::display::of(id) {
            return Some(Src::Addon(s.block));
        }
        let path = id.strip_prefix("create:")?;
        if let Some(s) = ALL.iter().find(|s| s.id() == id) {
            return Some(*s);
        }
        if path.ends_with("_seat_source_entity_name") {
            return Some(Src::EntityName);
        }
        Some(match path {
            "track_station_source_train_status" => Src::TrainStatus,
            "track_station_source_station_summary" => Src::StationSummary,
            "track_observer_source_observed_train_name" => Src::ObservedTrain,
            "death_count_display_source" => Src::DeathCount,
            "scoreboard_display_source" => Src::Scoreboard,
            "enchant_power_display_source" => Src::EnchantPower,
            "redstone_power_display_source" => Src::Redstone,
            "nixie_tube_source" => Src::Nixie,
            "belt_source_combine_item_names" | "depot_source_combine_item_names" | "weighted_ejector_source_combine_item_names" => Src::ItemNames,
            "cuckoo_clock_source_time_of_day" => Src::TimeOfDay,
            "cuckoo_clock_source_stop_watch" => Src::StopWatch,
            "speedometer_source_kinetic_speed" => Src::KineticSpeed,
            "stressometer_source_kinetic_stress" => Src::KineticStress,
            "fluid_tank_source_boiler_status" => Src::Boiler,
            "elevator_contact_source_current_floor" => Src::CurrentFloor,
            "andesite_tunnel_source_accumulate_items" | "brass_tunnel_source_accumulate_items" => Src::Accumulate,
            "andesite_tunnel_source_item_throughput" | "brass_tunnel_source_item_throughput" => Src::Throughput,
            "content_observer_source_count_items" => Src::CountItems,
            "content_observer_source_list_items" => Src::ListItems,
            "content_observer_source_count_fluids" => Src::CountFluids,
            "content_observer_source_list_fluids" => Src::ListFluids,
            "stockpile_switch_source_fill_level" => Src::FillLevel,
            "factory_gauge_source_gauge_status" => Src::GaugeStatus,
            _ => return None,
        })
    }

    fn passive_ticks(self) -> i32 {
        match self {
            Src::StopWatch => 20,
            Src::Accumulate | Src::Throughput => 200,
            Src::ObservedTrain => 400,
            _ => 100,
        }
    }

    /// `ValueListDisplaySource`.
    fn value_list(self) -> bool {
        matches!(self, Src::DeathCount | Src::Scoreboard | Src::GaugeStatus | Src::ListItems | Src::ListFluids)
    }

    /// `valueFirst`.
    fn value_first(self) -> bool {
        matches!(self, Src::ListItems | Src::GaugeStatus)
    }

    /// `shortenNumbers`.
    fn shorten(self, cfg: &Compound) -> bool {
        self != Src::DeathCount && int(cfg, "Format") == 0
    }

    /// `allowsLabeling`.
    fn labeling(self, target: Option<Target>) -> bool {
        match self {
            Src::Nixie => target != Some(Target::Nixie),
            Src::CurrentFloor | Src::TrainStatus | Src::StationSummary => false,
            s => !s.value_list() && s != Src::Boiler,
        }
    }

    /// `SingleLineDisplaySource`.
    fn single_line(self) -> bool {
        !self.value_list() && !matches!(self,Src::Boiler|Src::StationSummary)
    }

    /// `NumericSingleLineDisplaySource`.
    fn numeric(self) -> bool {
        if let Src::Addon(block) = self {
            return crate::api::display::of(block).is_some_and(|s| s.numeric);
        }
        matches!(
            self,
            Src::Redstone | Src::KineticSpeed | Src::KineticStress | Src::FillLevel | Src::CountItems | Src::Accumulate | Src::Throughput | Src::EnchantPower
        )
    }

    /// `PercentOrProgressBarDisplaySource.progressBarActive`.
    fn progress_bar(self, cfg: &Compound) -> bool {
        match self {
            Src::Redstone | Src::FillLevel => int(cfg, "Mode") != 0,
            Src::KineticStress => int(cfg, "Mode") == 0,
            Src::Addon(block) => crate::api::display::of(block).is_some_and(|s| match (&s.bar, s.choice) {
                (Some((bar, _)), Some((key, _))) => int(cfg, key) == *bar as i32,
                _ => false,
            }),
            _ => false,
        }
    }

    /// `getFlapDisplayLayoutName`.
    fn layout_name(self, cfg: &Compound, numeric_text: bool) -> &'static str {
        if self.progress_bar(cfg) {
            return "Progress";
        }
        match self {
            s if s.numeric() => "Number",
            Src::ItemNames => "Number",
            Src::TimeOfDay | Src::StopWatch => "Instant",
            Src::Nixie if numeric_text => "Number",
            _ => "Default",
        }
    }

    /// `createSectionForValue`.
    fn value_section(self, cfg: &Compound, size: i32, numeric_text: bool) -> Section {
        let w = size as f32 * 7.0;
        if self.progress_bar(cfg) {
            return Section::new(w, "pixel", false, false).wide_flaps();
        }
        match self {
            s if s.numeric() => Section::new(w, "numeric", false, false),
            Src::TimeOfDay | Src::StopWatch => Section::new(w, "instant", false, false),
            Src::Nixie if numeric_text => Section::new(w, "numeric", false, false),
            _ => Section::new(w, "alphabet", false, false),
        }
    }

    /// `initConfigurationWidgets` (строка 0 и 1), без надписи `Label` одиночных источников.
    fn widgets(self, first: bool) -> Vec<WSpec> {
        let select = |x: f32, w: f32, opts: &'static [&'static str], title: Option<&'static str>, key: &'static str| WSpec::Select { x, w, opts, title, key };
        const FORMAT: &[&str] = &["display_source.value_list.shortened", "display_source.value_list.full_number"];
        let format = || select(0.0, 75.0, FORMAT, Some("display_source.value_list.display"), "Format");
        match (self, first) {
            (Src::ListItems | Src::ListFluids | Src::GaugeStatus, true) => vec![format()],
            (Src::Scoreboard, true) => vec![WSpec::Text { x: 0.0, w: 137.0, key: "Objective", tip: "display_source.scoreboard.objective" }],
            (Src::Scoreboard, false) => vec![format()],
            (Src::Redstone, false) => vec![select(
                0.0,
                120.0,
                &["display_source.redstone_power.number", "display_source.redstone_power.progress_bar"],
                Some("display_source.redstone_power.display"),
                "Mode",
            )],
            (Src::TimeOfDay, false) => vec![select(0.0, 60.0, &["display_source.time.12_hour", "display_source.time.24_hour"], Some("display_source.time.format"), "Cycle")],
            (Src::KineticSpeed, false) => {
                vec![select(0.0, 95.0, &["display_source.kinetic_speed.absolute", "display_source.kinetic_speed.directional"], None, "Directional")]
            }
            (Src::KineticStress, false) => vec![select(
                0.0,
                120.0,
                &[
                    "display_source.kinetic_stress.progress_bar",
                    "display_source.kinetic_stress.percent",
                    "display_source.kinetic_stress.current",
                    "display_source.kinetic_stress.max",
                    "display_source.kinetic_stress.remaining",
                ],
                Some("display_source.kinetic_stress.display"),
                "Mode",
            )],
            (Src::FillLevel, false) => vec![select(
                0.0,
                120.0,
                &["display_source.fill_level.percent", "display_source.fill_level.progress_bar"],
                Some("display_source.fill_level.display"),
                "Mode",
            )],
            (Src::Throughput, false) => vec![select(
                0.0,
                80.0,
                &["display_source.item_throughput.interval.second", "display_source.item_throughput.interval.minute", "display_source.item_throughput.interval.hour"],
                Some("display_source.item_throughput.interval"),
                "Interval",
            )],
            (Src::StationSummary,true) => vec![WSpec::Text{x:0.,w:137.,key:"Filter",tip:"display_source.station_summary.filter"}],
            (Src::StationSummary,false) => vec![
                WSpec::Number{x:0.,w:32.,key:"NameColumn",title:"display_source.station_summary.train_name_column",max:station_summary::NAME_MAX,step:12,suffix:"%"},
                WSpec::Number{x:36.,w:22.,key:"PlatformColumn",title:"display_source.station_summary.platform_column",max:station_summary::PLATFORM_MAX,step:4,suffix:""},
            ],
            (Src::Addon(block), false) => {
                let choice = crate::api::display::of(block).and_then(|s| s.choice);
                choice.map(|(key, opts)| select(0.0, 95.0, opts, None, key)).into_iter().collect()
            }
            (Src::Boiler, _) => Vec::new(),
            _ => Vec::new(),
        }
    }
}

/// Виджет строки настроек окна (`ModularGuiLineBuilder`).
#[derive(Clone, Copy)]
pub(crate) enum WSpec {
    Number {x:f32,w:f32,key:&'static str,title:&'static str,max:i32,step:i32,suffix:&'static str},
    Text { x: f32, w: f32, key: &'static str, tip: &'static str },
    Select { x: f32, w: f32, opts: &'static [&'static str], title: Option<&'static str>, key: &'static str },
}

fn int(c: &Compound, k: &str) -> i32 {
    match c.get(&k.into()) {
        Some(Tag::Int(v)) => *v,
        Some(Tag::Byte(v)) => *v as i32,
        Some(Tag::Short(v)) => *v as i32,
        Some(Tag::Long(v)) => *v as i32,
        _ => 0,
    }
}

fn long(c: &Compound, k: &str) -> i64 {
    match c.get(&k.into()) {
        Some(Tag::Long(v)) => *v,
        Some(Tag::Int(v)) => *v as i64,
        _ => 0,
    }
}

fn float(c: &Compound, k: &str) -> f32 {
    match c.get(&k.into()) {
        Some(Tag::Float(v)) => f32::from_bits(*v),
        Some(Tag::Double(v)) => f64::from_bits(*v) as f32,
        Some(Tag::Int(v)) => *v as f32,
        _ => 0.0,
    }
}

fn string(c: &Compound, k: &str) -> String {
    match c.get(&k.into()) {
        Some(Tag::String(s)) => s.to_string_lossy(),
        _ => String::new(),
    }
}

/// `DisplaySource.getAll`: источники блока в `pos` (порядок регистрации Create).
pub(crate) fn sources_at(host: &dyn Host, level: LevelRef, pos: IVec3) -> Vec<Src> {
    let s = transport::state_at(host, level, pos);
    match kinetics::block_of(&s) {
        "minecraft:respawn_anchor" => vec![Src::DeathCount],
        "minecraft:command_block" | "minecraft:chain_command_block" | "minecraft:repeating_command_block" => vec![Src::Scoreboard],
        "minecraft:enchanting_table" => vec![Src::EnchantPower],
        "minecraft:target" => vec![Src::Redstone],
        "create:belt" | crate::logistics::DEPOT | crate::ejector::EJECTOR => vec![Src::ItemNames],
        b if crate::fluids::boils(b) => vec![Src::Boiler],
        crate::railway::operations::OBSERVER => vec![Src::ObservedTrain],
        "create:track_station" => vec![Src::StationSummary,Src::TrainStatus],
        crate::elevator::ELEVATOR_CONTACT => vec![Src::CurrentFloor],
        crate::detector::SWITCH => vec![Src::FillLevel],
        crate::factory::GAUGE => vec![Src::GaugeStatus],
        "create:cuckoo_clock" => vec![Src::TimeOfDay, Src::StopWatch],
        "create:speedometer" => vec![Src::KineticSpeed],
        "create:stressometer" => vec![Src::KineticStress],
        "create:andesite_tunnel" | "create:brass_tunnel" => vec![Src::Accumulate, Src::Throughput],
        crate::detector::OBS => vec![Src::CountItems, Src::ListItems, Src::CountFluids, Src::ListFluids, Src::PackageAddress],
        b if crate::nixie::is_nixie(b) => vec![Src::Nixie],
        b if crate::seat::is_seat(b) => vec![Src::EntityName],
        b => crate::api::display::of(b).map(|s| Src::Addon(s.block)).into_iter().collect(),
    }
}

// ───────────────────────── цели ─────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Target {
    Board,
    Sign,
    Lectern,
    Nixie,
    Addon(&'static str),
}

/// `DisplayTarget.get`.
pub(crate) fn target_at(host: &dyn Host, level: LevelRef, pos: IVec3) -> Option<Target> {
    let s = transport::state_at(host, level, pos);
    let b = kinetics::block_of(&s);
    if b == flapdisplay::BOARD {
        return Some(Target::Board);
    }
    if b == "minecraft:lectern" {
        return Some(Target::Lectern);
    }
    if crate::nixie::is_nixie(b) {
        return Some(Target::Nixie);
    }
    // `SignBlockEntity` (и висячие таблички).
    if b.starts_with("minecraft:") && b.ends_with("_sign") {
        return Some(Target::Sign);
    }
    crate::api::display::target_of(b).map(|t| Target::Addon(t.block))
}

/// Почему цель сейчас не принимает строк (`ConditionalDisplayTarget.getErrorMessage`): ключ перевода.
fn refusal(host: &dyn Host, level: LevelRef, t: Target, pos: IVec3) -> Option<&'static str> {
    let Target::Addon(b) = t else { return None };
    (crate::api::display::target_of(b)?.refuse)(host, level, pos.to_array())
}

/// `provideStats`: (строк, столбцов).
fn stats(host: &dyn Host, dim: &str, level: LevelRef, t: Target, pos: IVec3) -> (i32, i32) {
    match t {
        Target::Board => flapdisplay::stats(host, dim, level, pos),
        Target::Sign => (4, 15),
        Target::Lectern => (50, 256),
        Target::Nixie => (1, 2 * crate::nixie::row_len(host, level, pos) as i32),
        Target::Addon(b) => crate::api::display::target_of(b).map_or((0, 0), |t| (t.rows, t.columns)),
    }
}

/// `getLineOptionText`.
fn line_option(host: &dyn ClientHost, t: Target, line: i32) -> String {
    let (k, n) = match t {
        Target::Lectern => ("create.display_target.page", line + 1),
        Target::Nixie => return tr(host, "create.display_target.single_line"),
        Target::Addon(b) if crate::api::display::target_of(b).is_some_and(|t| t.rows == 1) => return tr(host, "create.display_target.single_line"),
        _ => ("create.display_target.line", line + 1),
    };
    tr(host, k).replace("%1$s", &n.to_string())
}

// ───────────────────────── контекст ─────────────────────────

struct Ctx<'a> {
    host: &'a mut dyn ServerHost,
    dim: &'a str,
    level: LevelRef,
    link: IVec3,
    source: IVec3,
    target: IVec3,
    target_kind: Option<Target>,
    cfg: &'a mut Compound,
    /// `factoryPanelSupport.getLinkedPanels`.
    panels: Vec<crate::factory::PPos>,
}

impl Ctx<'_> {
    fn source_block(&self) -> String {
        kinetics::block_of(&transport::state_at(&*self.host, self.level, self.source)).to_owned()
    }
}

/// `CreateLang.number`: до двух знаков после запятой.
fn number(v: f64) -> String {
    let r = (v * 100.0).round() / 100.0;
    if r.fract() == 0.0 { format!("{}", r as i64) } else { format!("{r}").replace('.', ",") }
}

/// `PercentOrProgressBarDisplaySource.getProgress`; None — пустая строка.
fn progress(ctx: &mut Ctx<'_>, src: Src) -> Option<f32> {
    match src {
        Src::Addon(block) => (crate::api::display::of(block)?.bar.as_ref()?.1)(ctx.host, ctx.level, ctx.source.to_array()),
        Src::Redstone => {
            let s = transport::state_at(&*ctx.host, ctx.level, ctx.source);
            let direct = ctx.level.direct_signal_to(&*ctx.host, ctx.source.to_array()).unwrap_or(0);
            let power = kinetics::prop(&s, "power").and_then(|p| p.parse::<i32>().ok()).unwrap_or(0);
            Some(direct.max(power) as f32 / 15.0)
        }
        Src::KineticStress => {
            if ctx.source_block() != "create:stressometer" {
                return None;
            }
            let (stress, cap) = crate::mech::stress_at(ctx.dim, ctx.source);
            if cap == 0.0 {
                return Some(0.0);
            }
            Some(match int(ctx.cfg, "Mode") {
                0 | 1 => stress / cap,
                2 => stress,
                3 => cap,
                4 => cap - stress,
                _ => 0.0,
            } as f32)
        }
        Src::FillLevel => {
            if ctx.source_block() != crate::detector::SWITCH {
                return None;
            }
            let data = ctx.host.block_entity(ctx.level, ctx.source.to_array()).and_then(|b| b.data(&*ctx.host)).unwrap_or_default();
            let r = crate::detector::Switch::read(&data).reading;
            Some(((r.count - r.min) as f32 / (r.max - r.min) as f32).max(0.0))
        }
        _ => None,
    }
}

/// `formatNumeric`.
fn format_numeric(ctx: &Ctx<'_>, src: Src, v: f32) -> String {
    match src {
        Src::Redstone => ((v * 15.0) as i32).to_string(),
        Src::KineticStress if int(ctx.cfg, "Mode") != 1 => {
            let mut parts = vec![number(v as f64)];
            if ctx.target_kind == Some(Target::Board) {
                parts.push(" ".into());
            }
            parts.push(tr_json("create.generic.unit.stress", &[]));
            join(&parts)
        }
        _ => format!("{}%", ((v * 100.0) as i32).clamp(0, 100)),
    }
}

/// Обработчик предметов, на который смотрит умный наблюдатель (`InvManipulationBehaviour`).
fn observed(ctx: &mut Ctx<'_>) -> Option<(IVec3, Option<ItemStack>)> {
    let s = transport::state_at(&*ctx.host, ctx.level, ctx.source);
    if kinetics::block_of(&s) != crate::detector::OBS {
        return None;
    }
    let filter = crate::detector::observer_filter(&*ctx.host, ctx.level, ctx.source);
    Some((ctx.source + crate::detector::target(&s), filter))
}

/// Предметы инвентаря цели наблюдателя: (предмет, сколько можно вынуть).
fn observed_items(ctx: &mut Ctx<'_>) -> Option<Vec<ItemStack>> {
    let (at, filter) = observed(ctx)?;
    let cap = ctx.level.capability(ctx.host, &mod_api::ITEMS, at.to_array(), None)?;
    let mut out = Vec::new();
    for i in 0..cap.size(ctx.host) {
        let Some(r) = cap.resource(ctx.host, i) else { continue };
        let n = cap.amount(ctx.host, i);
        if n == 0 {
            continue;
        }
        let mut st = r.as_stack().clone();
        if st.set_count(n).is_err() {
            continue;
        }
        if !crate::filters::test(&*ctx.host, ctx.level, filter.as_ref(), &st) {
            continue;
        }
        out.push(st);
    }
    Some(out)
}

/// Баки цели наблюдателя (`TankManipulationBehaviour`): (жидкость, мВ).
fn observed_fluids(ctx: &mut Ctx<'_>) -> Option<Vec<(String, i64)>> {
    let (at, filter) = observed(ctx)?;
    let b = kinetics::block_of(&transport::state_at(&*ctx.host, ctx.level, at)).to_owned();
    let tanks = crate::detector::tanks(ctx.host, ctx.level, ctx.dim, at, &b);
    if tanks.is_empty() {
        return None;
    }
    Some(
        tanks
            .into_iter()
            .filter_map(|(t, _)| t)
            .filter(|(id, n)| *n > 0 && crate::filters::test_fluid(&*ctx.host, filter.as_ref(), id))
            .map(|(id, n)| (id, n as i64))
            .collect(),
    )
}

/// `TransportedItemStackHandlerBehaviour.handleCenteredProcessingOnAllItems(.25)`.
fn centered_item(ctx: &mut Ctx<'_>, p: IVec3) -> Option<Option<ItemStack>> {
    let b = kinetics::block_of(&transport::state_at(&*ctx.host, ctx.level, p)).to_owned();
    match b.as_str() {
        "create:belt" => Some(crate::beltinv::centered_within(&*ctx.host, ctx.dim, ctx.level, p, 0.25).into_iter().last()),
        crate::logistics::DEPOT => Some(crate::logistics::depot_held(&*ctx.host, ctx.level, p)),
        crate::ejector::EJECTOR => Some(crate::ejector::held_item(ctx.dim, p)),
        _ => None,
    }
}

/// `EnchantmentHelper.getEnchantmentCost(random, 2, power, DIAMOND_PICKAXE)`.
fn enchant_cost(power: i32) -> i32 {
    let rnd = |n: i32| (crate::fx::rand() * n as f64) as i32;
    let power = power.min(15);
    let i = rnd(8) + 1 + (power >> 1) + rnd(power + 1);
    i.max(power * 2)
}

/// `provideLine`; None — `EMPTY_LINE`.
/// Название источника в окне; у аддона — его собственный ключ.
fn source_name(host: &dyn ClientHost, s: Src) -> String {
    match s {
        Src::Addon(_) => host.translate(s.key()).unwrap_or_else(|| s.key().to_owned()),
        _ => ctr(host, &format!("display_source.{}", s.key())),
    }
}

fn provide_line(ctx: &mut Ctx<'_>, src: Src, cols: i32) -> Option<String> {
    match src {
        Src::Addon(block) if !src.progress_bar(ctx.cfg) => {
            let source = crate::api::display::of(block)?;
            let chosen = source.choice.map_or(0, |(key, _)| int(ctx.cfg, key).max(0) as usize);
            (source.text)(ctx.host, ctx.level, ctx.source.to_array(), chosen)
        }
        Src::Addon(_) | Src::Redstone | Src::KineticStress | Src::FillLevel => {
            let raw = progress(ctx, src)?;
            if !src.progress_bar(ctx.cfg) {
                return Some(format_numeric(ctx, src, raw));
            }
            // `PercentOrProgressBarDisplaySource.provideLine`.
            let label = string(ctx.cfg, "Label");
            let label_size = if label.is_empty() { 0 } else { label.chars().count() as i32 + 1 };
            let mut len = (cols - label_size).min(128);
            match ctx.target_kind {
                Some(Target::Sign) => len = (len as f32 * 6.0 / 9.0) as i32,
                Some(Target::Board) => len = (len as f32 * 7.0 / 9.0) as i32,
                _ => {}
            }
            let level = raw.clamp(0.0, 1.0);
            let filled = (level * len as f32) as i32;
            if len < 1 {
                return None;
            }
            Some("\u{2588}".repeat(filled.max(0) as usize) + &"\u{2592}".repeat((len - filled).max(0) as usize))
        }
        Src::TimeOfDay | Src::StopWatch => {
            let speed = crate::mech::speed_at(ctx.dim, ctx.source);
            if ctx.source_block() != "create:cuckoo_clock" || speed == 0.0 {
                return Some("--:--".into());
            }
            if src == Src::StopWatch {
                if !ctx.cfg.contains_key(&"StartTime".into()) {
                    on_signal_reset(ctx, src);
                }
                let started = long(ctx.cfg, "StartTime");
                let now = ctx.level.game_time(&*ctx.host).unwrap_or(0);
                let diff = (now - started) as i32;
                let hours = diff / 60 / 60 / 20;
                let minutes = (diff / 60 / 20) % 60;
                let seconds = (diff / 20) % 60;
                return Some(format!(
                    "{}{}{}:{}{}",
                    if hours == 0 { String::new() } else { format!("{}{}:", if hours < 10 { " " } else { "" }, hours) },
                    if minutes < 10 {
                        if hours == 0 { " " } else { "0" }
                    } else {
                        ""
                    },
                    minutes,
                    if seconds < 10 { "0" } else { "" },
                    seconds
                ));
            }
            let c12 = int(ctx.cfg, "Cycle") == 0;
            let natural = ctx.level.dimension_type(&*ctx.host).is_none_or(|t| t.has_skylight && !t.has_ceiling);
            let day = (ctx.level.day_time(&*ctx.host).unwrap_or(0).rem_euclid(24000)) as i32;
            let mut hours = (day / 1000 + 6) % 24;
            let mut minutes = (day % 1000) * 60 / 1000;
            let suffix = if hours > 11 { "create.generic.daytime.pm" } else { "create.generic.daytime.am" };
            minutes = minutes / 5 * 5;
            if c12 {
                hours %= 12;
                if hours == 0 {
                    hours = 12;
                }
            }
            if !natural {
                hours = (crate::fx::rand() * 70.0) as i32 + 24;
                minutes = (crate::fx::rand() * 40.0) as i32 + 60;
            }
            let s = format!("{}{}:{}{}{}", if hours < 10 { " " } else { "" }, hours, if minutes < 10 { "0" } else { "" }, minutes, if c12 { " " } else { "" });
            Some(if c12 { join(&[s, tr_json(suffix, &[])]) } else { s })
        }
        Src::KineticSpeed => {
            if ctx.source_block() != "create:speedometer" {
                return Some("0".into());
            }
            let mut speed = crate::mech::speed_at(ctx.dim, ctx.source);
            if int(ctx.cfg, "Directional") == 0 {
                speed = speed.abs();
            }
            Some(join(&[number(speed), " ".into(), tr_json("create.generic.unit.rpm", &[])]))
        }
        Src::Nixie => Some(crate::nixie::full_text(&*ctx.host, ctx.level, ctx.source)),
        Src::CountItems => {
            let Some(items) = observed_items(ctx) else { return Some("0".into()) };
            // `extractItem(slot, slotLimit, true)`: не больше стопки из ячейки.
            let n: u64 = items.iter().map(|s| (s.count() as u64).min(crate::filters::max_stack(&*ctx.host, s) as u64)).sum();
            Some(n.to_string())
        }
        Src::CountFluids => {
            let fl = observed_fluids(ctx)?;
            let total: i64 = fl.iter().map(|(_, n)| *n).sum();
            let (n, unit) = fluid_parts(total, false);
            Some(join(&[n, " ".into(), unit]))
        }
        Src::PackageAddress => {
            let (at, filter) = observed(ctx)?;
            let Some(items) = observed_items(ctx) else {
                // Нет инвентаря: посылки, что кружат на цепном конвейере.
                if kinetics::block_of(&transport::state_at(&*ctx.host, ctx.level, at)) == "create:chain_conveyor" {
                    for it in crate::chainpkg::looping_items(ctx.dim, at) {
                        if crate::filters::test(&*ctx.host, ctx.level, filter.as_ref(), &it) {
                            return Some(literal_json(&crate::package::address(&it)));
                        }
                    }
                }
                return None;
            };
            items
                .iter()
                .find(|s| crate::package::is_package(&*ctx.host, s))
                .map(|s| literal_json(&crate::package::address(s)))
        }
        Src::StationSummary => None,
        Src::TrainStatus => crate::railway::operations::schedule::status::line(ctx.dim,ctx.source),
        Src::ObservedTrain => crate::railway::operations::observed_train(ctx.dim,ctx.source)
            .map(|name|literal_json(&name)),
        Src::ItemNames => {
            // Источник и дальше по направлению `getDirection` (от передатчика), до 32 блоков.
            let dir = -facing(&transport::state_at(&*ctx.host, ctx.level, ctx.link));
            let mut p = ctx.source;
            let mut parts = Vec::new();
            for _ in 0..32 {
                let item = centered_item(ctx, p);
                p += dir;
                let Some(item) = item else { break };
                if let Some(st) = item.filter(|s| s.count() > 0) {
                    parts.push(item_name_json(&*ctx.host, &st));
                }
            }
            Some(join(&parts))
        }
        Src::Accumulate => Some(int(ctx.cfg, "Collected").to_string()),
        Src::Throughput => {
            if ctx.cfg.contains_key(&"Inactive".into()) {
                return Some("0".into());
            }
            let interval = 20.0 * 60f64.powi(int(ctx.cfg, "Interval"));
            let rate = float(ctx.cfg, "Rate") as f64 * interval;
            if rate > 0.0 {
                let prev = long(ctx.cfg, "LastReceived");
                let now = ctx.level.game_time(&*ctx.host).unwrap_or(0);
                let diff = (now - prev) as i32;
                if diff > 0 {
                    let last = int(ctx.cfg, "LastReceivedAmount");
                    let between = last as f64 / rate;
                    if diff as f64 > between * 2.0 {
                        ctx.cfg.insert("Inactive".into(), Tag::Byte(1));
                    }
                }
            }
            Some(number(rate))
        }
        Src::EntityName => {
            let seat = crate::seat::seats_in(&*ctx.host, ctx.level, ctx.source, false).into_iter().next()?;
            let rider = crate::seat::riders(&*ctx.host, seat, false).into_iter().next()?;
            Some(literal_json(&rider.name(&*ctx.host).unwrap_or_default()))
        }
        Src::CurrentFloor => {
            if ctx.source_block() != crate::elevator::ELEVATOR_CONTACT {
                return None;
            }
            Some(crate::elevator::reported_floor(&*ctx.host, ctx.level, ctx.source))
        }
        Src::EnchantPower => {
            if ctx.source_block() != "minecraft:enchanting_table" {
                return Some("0".into());
            }
            let in_tag = |h: &dyn Host, p: IVec3, tag: &str| ctx.level.block_state(h, p.to_array()).is_some_and(|b| h.block_in_tag(b.block(), tag).unwrap_or(false));
            let mut power = 0;
            for x in -2..=2 {
                for y in 0..=1 {
                    for z in -2..=2 {
                        if x * x != 4 && z * z != 4 {
                            continue;
                        }
                        let o = IVec3::new(x, y, z);
                        // `EnchantingTableBlock.isValidBookShelf`.
                        if in_tag(&*ctx.host, ctx.source + o, "minecraft:enchantment_power_provider")
                            && in_tag(&*ctx.host, ctx.source + IVec3::new(x / 2, y, z / 2), "minecraft:enchantment_power_transmitter")
                        {
                            power += 1;
                        }
                    }
                }
            }
            Some(enchant_cost(power).to_string())
        }
        _ => None,
    }
}

fn on_signal_reset(ctx: &mut Ctx<'_>, src: Src) {
    match src {
        Src::StopWatch => {
            let now = ctx.level.game_time(&*ctx.host).unwrap_or(0);
            ctx.cfg.insert("StartTime".into(), Tag::Long(now));
        }
        Src::Accumulate | Src::Throughput => {
            ctx.cfg.remove(&"Collected".into());
        }
        _ => {}
    }
}

/// `itemReceived` у источников туннеля; true — обновить цель.
fn record_item_received(src: Src, cfg: &mut Compound, amount: i32, now: i64) -> bool {
    match src {
        Src::Accumulate => {
            let c = int(cfg, "Collected");
            cfg.insert("Collected".into(), Tag::Int(c.wrapping_add(amount)));
            true
        }
        Src::Throughput => {
            if !cfg.contains_key(&"LastReceived".into()) {
                cfg.insert("LastReceived".into(), Tag::Long(now));
                return false;
            }
            let prev = long(cfg, "LastReceived");
            if now <= prev {
                let pending = int(cfg, "PendingAmount").saturating_add(amount);
                cfg.insert("PendingAmount".into(), Tag::Int(pending));
                return false;
            }
            let amount = amount.saturating_add(int(cfg, "PendingAmount"));
            cfg.remove(&"PendingAmount".into());
            let mut rates: Vec<f32> = match cfg.get(&"PrevRates".into()) {
                Some(Tag::List(l)) => l
                    .iter()
                    .map(|t| match t {
                        Tag::Float(v) => f32::from_bits(*v),
                        _ => -1.0,
                    })
                    .collect(),
                _ => Vec::new(),
            };
            if rates.len() != 10 {
                rates = vec![-1.0; 10];
            }
            let idx = (int(cfg, "Index") % 10).max(0) as usize;
            rates[idx] = (amount as f64 / (now - prev) as f64) as f32;
            let valid: Vec<f32> = rates.iter().copied().filter(|r| *r >= 0.0).collect();
            cfg.remove(&"Rate".into());
            if !valid.is_empty() {
                let rate = valid.iter().sum::<f32>() / valid.len() as f32;
                cfg.insert("Rate".into(), Tag::Float(rate.to_bits()));
            }
            cfg.remove(&"Inactive".into());
            cfg.insert("LastReceivedAmount".into(), Tag::Int(amount));
            cfg.insert("LastReceived".into(), Tag::Long(now));
            cfg.insert("Index".into(), Tag::Int(idx as i32 + 1));
            cfg.insert("PrevRates".into(), Tag::List(rates.into_iter().map(|r| Tag::Float(r.to_bits())).collect()));
            true
        }
        _ => false,
    }
}

// ───────────────────────── списки значений ─────────────────────────

/// Команды Horizon принимают имя цели как одно непустое слово Brigadier.
fn objective_name(name: &str) -> bool {
    !name.is_empty() && name.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b'.' | b'+'))
}

/// Владелец счёта передаётся как буквальное имя. Селекторы и маска здесь не нужны.
fn score_holder(name: &str) -> bool {
    !name.is_empty() && name != "*" && !name.starts_with('@') && !name.contains(|c: char| c.is_whitespace() || c.is_control())
}

fn missing_objective(objective: &str) -> Vec<(i32, String)> {
    let name = literal_json(objective);
    vec![(404, tr_json("create.display_source.scoreboard.objective_not_found", &[name]))]
}

/// У SDK нет доступа к таблице счёта. Читаем владельцев и значения командами
/// с перехватом ответа, без сообщений в игровой чат.
fn show_scoreboard(host: &mut dyn ServerHost, objective: &str, max: usize) -> Vec<(i32, String)> {
    if !objective_name(objective) {
        return missing_objective(objective);
    }
    let commands = host.commands();
    let probe = commands.run_command_with_output(&format!("scoreboard players get #create_display_probe {objective}"));
    if probe.feedback.iter().any(|line| {
        let lower = line.to_lowercase();
        lower.contains("arguments.objective.notfound") || lower.starts_with("unknown scoreboard objective")
            || lower.starts_with("неизвестная задача") || lower.starts_with("неизвестная цель")
    }) {
        return missing_objective(objective);
    }

    let list = commands.run_command_with_output("scoreboard players list");
    let mut out = Vec::new();
    for line in &list.feedback {
        let Some((_, holders)) = line.split_once([':', '：']) else { continue };
        for name in holders.split(", ").map(str::trim).filter(|name| score_holder(name)) {
            let r = commands.run_command_with_output(&format!("scoreboard players get {name} {objective}"));
            if !r.success {
                continue;
            }
            // Имя может содержать цифры. Разбираем только часть после имени.
            let value = r.feedback.iter().find_map(|line| {
                let numeric = line.split_once(name)?.1;
                numeric.split(|c: char| !c.is_ascii_digit() && c != '-').find_map(|s| s.parse::<i32>().ok())
            });
            if let Some(value) = value {
                out.push((value, literal_json(name)));
            }
        }
    }
    out.sort_by_key(|e| std::cmp::Reverse(e.0));
    out.truncate(max);
    out
}

/// `provideEntries`.
fn entries(ctx: &mut Ctx<'_>, src: Src, max: usize) -> Vec<(i32, String)> {
    match src {
        Src::ListItems => {
            let Some(items) = observed_items(ctx) else { return Vec::new() };
            // `CountedItemStackList`: предмет с компонентами → сумма, по убыванию.
            let mut groups: Vec<(ItemStack, i64)> = Vec::new();
            for s in items {
                match groups.iter_mut().find(|(g, _)| g.is_stackable_with(&s)) {
                    Some(g) => g.1 += s.count() as i64,
                    None => {
                        let n = s.count() as i64;
                        groups.push((s, n));
                    }
                }
            }
            groups.sort_by(|a, b| b.1.cmp(&a.1));
            groups.into_iter().take(max).map(|(s, n)| (n.min(i32::MAX as i64) as i32, item_name_json(&*ctx.host, &s))).collect()
        }
        Src::ListFluids => {
            let Some(fl) = observed_fluids(ctx) else { return Vec::new() };
            let mut sums: Vec<(String, i64)> = Vec::new();
            for (id, n) in fl {
                match sums.iter_mut().find(|(i, _)| *i == id) {
                    Some(e) => e.1 += n,
                    None => sums.push((id, n)),
                }
            }
            sums.sort_by(|a, b| b.1.cmp(&a.1));
            sums.into_iter().take(max).map(|(id, n)| (n.min(i32::MAX as i64) as i32, fluid_name_json(&id))).collect()
        }
        Src::Scoreboard => {
            let obj = string(ctx.cfg, "Objective");
            show_scoreboard(ctx.host, &obj, max)
        }
        Src::DeathCount => {
            // `StatTrackingDisplaySource`: цель `create_auto_deaths` со смертями игроков.
            let name = "create_auto_deaths";
            let display_name = tr_json("create.display_source.scoreboard.objective.deaths", &[]);
            let _ = ctx.host.commands().run_command(&format!("scoreboard objectives add {name} dummy {display_name}"));
            for p in ctx.host.players().server_players() {
                let Some(n) = p.name(&*ctx.host).filter(|n| score_holder(n)) else { continue };
                let v = p.stat(&*ctx.host, mod_api::StatType::Custom, "minecraft:deaths").unwrap_or(0);
                ctx.host.commands().run_command(&format!("scoreboard players set {n} {name} {v}"));
            }
            show_scoreboard(ctx.host, name, max)
        }
        Src::GaugeStatus => {
            let mut out = Vec::new();
            for pp in ctx.panels.clone() {
                if out.len() >= max {
                    break;
                }
                let Some(panel) = crate::factory::panel_at(&*ctx.host, ctx.level, pp) else { continue };
                let restocker = crate::factory::gauge_at(&*ctx.host, ctx.level, pp.pos).is_some_and(|g| g.restocker);
                let demand = panel.demand(&*ctx.host);
                let glyph = if demand == 0 {
                    " "
                } else if panel.satisfied {
                    "\u{2714}"
                } else if panel.last_promised != 0 {
                    "\u{2191}"
                } else {
                    "\u{25aa}"
                };
                let name = panel.filter.as_ref().map(|f| item_name_json(&*ctx.host, f)).unwrap_or_default();
                let head = format!("{{\"text\":{},\"color\":\"#{:06X}\"}}", quote(&format!("{glyph} ")), panel.ingredient_color(restocker) & 0xFFFFFF);
                let tail = format!("{{\"text\":\"\",\"color\":\"white\",\"extra\":[{}]}}", part(&name));
                out.push((panel.last_level, format!("[\"\",{head},{tail}]")));
            }
            out
        }
        _ => Vec::new(),
    }
}

/// `createComponentsFromEntry`.
fn entry_parts(cfg: &Compound, src: Src, e: &(i32, String)) -> Vec<String> {
    let (n, name) = e;
    let shorten = src.shorten(cfg);
    let name = join(&[name.clone(), " ".into()]);
    if src == Src::ListFluids {
        let (num, unit) = fluid_parts(*n as i64, shorten);
        return vec![num, unit, name];
    }
    if shorten {
        let (a, b) = if *n >= 1_000_000 {
            ((n / 1_000_000).to_string(), join(&[tr_json("create.display_source.value_list.million", &[]), " ".into()]))
        } else if *n >= 1000 {
            ((n / 1000).to_string(), join(&[tr_json("create.display_source.value_list.thousand", &[]), " ".into()]))
        } else {
            (n.to_string(), " ".into())
        };
        return if src.value_first() { vec![a, b, name] } else { vec![name, a, b] };
    }
    let num = format!("{n} ");
    if src.value_first() { vec![num, name] } else { vec![name, num] }
}

/// `ValueListDisplaySource.provideText` (8 записей на страницу книги).
fn value_text(ctx: &mut Ctx<'_>, src: Src, rows: i32) -> Vec<String> {
    let book = ctx.target_kind == Some(Target::Lectern);
    let es = entries(ctx, src, (rows.max(0) * if book { 8 } else { 1 }) as usize);
    let list: Vec<String> = es.iter().map(|e| join(&entry_parts(ctx.cfg, src, e))).collect();
    if !book {
        return list;
    }
    let mut out = Vec::new();
    let mut cur: Option<Vec<String>> = None;
    for (i, l) in list.into_iter().enumerate() {
        match cur.as_mut() {
            None => cur = Some(vec![l]),
            Some(c) => {
                c.push("\n".into());
                c.push(l);
                if (i + 1) % 8 == 0 {
                    out.push(join(&cur.take().unwrap_or_default()));
                }
            }
        }
    }
    if let Some(c) = cur {
        out.push(join(&c));
    }
    out
}

/// `SingleLineDisplaySource.provideText`.
fn provide_text(ctx: &mut Ctx<'_>, src: Src, rows: i32, cols: i32) -> Vec<String> {
    if src.value_list() {
        return value_text(ctx, src, rows);
    }
    if src == Src::Boiler {
        return crate::steam::boiler_text(&*ctx.host, ctx.dim, ctx.level, ctx.source, rows, ctx.target_kind == Some(Target::Lectern));
    }
    let Some(mut line) = provide_line(ctx, src, cols) else { return Vec::new() };
    if src.labeling(ctx.target_kind) {
        let label = string(ctx.cfg, "Label");
        if !label.is_empty() {
            line = join(&[format!("{label} "), line]);
        }
    }
    vec![line]
}

/// `provideFlapDisplayText`; второе — наибольшее значение списка (`flapDisplayContext`).
fn provide_flap_text(ctx: &mut Ctx<'_>, src: Src, rows: i32, cols: i32) -> (Vec<Vec<String>>, i64) {
    if src.value_list() {
        let es = entries(ctx, src, rows.max(0) as usize);
        let highest = es.iter().map(|e| e.0 as i64).max().unwrap_or(0).max(0);
        return (es.iter().map(|e| entry_parts(ctx.cfg, src, e)).collect(), highest);
    }
    if src == Src::Boiler {
        let t = crate::steam::boiler_flap_text(&*ctx.host, ctx.dim, ctx.level, ctx.source, rows, cols);
        let layout_mode = if t.len() < 4 { -1 } else { 0 };
        return (t, layout_mode);
    }
    if src.labeling(ctx.target_kind) {
        let label = string(ctx.cfg, "Label");
        if !label.is_empty() {
            let line = provide_line(ctx, src, cols).unwrap_or_default();
            return (vec![vec![format!("{label} "), line]], 0);
        }
    }
    (provide_text(ctx, src, rows, cols).into_iter().map(|l| vec![l]).collect(), 0)
}

/// `loadFlapDisplayLayout`.
fn load_layout(src: Src, cfg: &Compound, target: Option<Target>, numeric: bool, highest: i64, b: &flapdisplay::Board, layout: &mut Layout, line: usize) {
    if src == Src::ListFluids {
        // `FluidListDisplaySource.loadFlapDisplayLayout`.
        let shorten = src.shorten(cfg);
        let len = fluid_len(highest, shorten) as i32;
        let key = format!("FluidList_{len}");
        if layout.is(&key) {
            return;
        }
        let max = b.max_chars(1);
        let num = max.min(3.max(len - 2));
        let name = (max - num - 2).max(0);
        layout.configure(
            &key,
            vec![
                Section::new(7.0 * num as f32, "number", false, false).right_aligned(),
                Section::new(14.0, "fluid_units", true, true),
                Section::new(7.0 * name as f32, "alphabet", false, false),
            ],
        );
        return;
    }
    if src.value_list() {
        // `ValueListDisplaySource.loadFlapDisplayLayout`.
        let vf = src.value_first();
        let shorten = src.shorten(cfg);
        let fmt = if shorten { 0 } else { 4.max(1 + (highest.max(1) as f64).log10() as i32) };
        let key = format!("ValueList_{vf}_{fmt}");
        if layout.is(&key) {
            return;
        }
        let max = b.max_chars(1);
        let num = max.min(3.max(fmt));
        let name_len = (max - num - if shorten { 1 } else { 0 }).max(0);
        let name = Section::new(7.0 * name_len as f32, "alphabet", false, !vf);
        let value = Section::new(7.0 * num as f32, "number", false, !shorten && vf).right_aligned();
        if shorten {
            let suffix = Section::new(7.0, "shortened_numbers", false, vf);
            layout.configure(&key, if vf { vec![value, suffix, name] } else { vec![name, value, suffix] });
        } else {
            layout.configure(&key, if vf { vec![value, name] } else { vec![name, value] });
        }
        return;
    }
    if src == Src::Boiler {
        crate::steam::boiler_layout(b, layout, line, highest < 0);
        return;
    }
    let key = src.layout_name(cfg, numeric);
    let max = b.max_chars(0);
    let label = string(cfg, "Label");
    if !src.labeling(target) || label.is_empty() {
        if !layout.is(key) {
            layout.configure(key, vec![src.value_section(cfg, max, numeric)]);
        }
        return;
    }
    let n = label.chars().count() as i32;
    let name = format!("{n}_Labeled_{key}");
    if layout.is(&name) {
        return;
    }
    let label_section = Section::new(max.min(n + 1) as f32 * 7.0, "alphabet", false, false);
    if n + 1 < max {
        layout.configure(&name, vec![label_section, src.value_section(cfg, max - n - 1, numeric)]);
    } else {
        layout.configure(&name, vec![label_section]);
    }
}

#[cfg(test)]
pub(crate) fn summary_emits_prediction_for_test(filter:&str,max:usize)->bool {
    let cfg=Compound::from_iter([("Filter".into(),Tag::String(filter.into()))]);
    station_summary::rows(&cfg,max).1
}

/// `DisplaySource.transferData`.
fn transfer(ctx: &mut Ctx<'_>, src: Src, target: Target, line: i32) -> bool {
    let (rows, cols) = stats(&*ctx.host, ctx.dim, ctx.level, target, ctx.target);
    let line = line.max(0) as usize;
    if src == Src::StationSummary && target == Target::Board {
        let (text, received)=station_summary::rows(ctx.cfg,rows.max(0) as usize);
        let layout=|b:&flapdisplay::Board,l:&mut Layout,_:usize|station_summary::layout(ctx.cfg,b,l);
        flapdisplay::accept_flap_text(&*ctx.host,ctx.dim,ctx.level,ctx.target,line,&text,&layout,false,ctx.link);
        // Like Create: before the display accepts the rows, after the source
        // has filtered its real predictions. Layout padding does not count.
        return received;
    }
    if target == Target::Board {
        let (text, highest) = provide_flap_text(ctx, src, rows, cols);
        // `NixieTubeDisplaySource`: числа — раскладка «Number».
        let numeric = src == Src::Nixie && text.first().and_then(|r| r.first()).is_some_and(|s| !s.is_empty() && s.trim().parse::<f64>().is_ok());
        let cfg = ctx.cfg.clone();
        let tk = ctx.target_kind;
        let layout = move |b: &flapdisplay::Board, l: &mut Layout, i: usize| load_layout(src, &cfg, tk, numeric, highest, b, l, i);
        flapdisplay::accept_flap_text(&*ctx.host, ctx.dim, ctx.level, ctx.target, line, &text, &layout, src.single_line(), ctx.link);
    }
    let mut text = provide_text(ctx, src, rows, cols);
    if text.is_empty() {
        text = vec![String::new()];
    }
    accept_text(ctx.host, ctx.dim, ctx.level, target, ctx.target, line, &text, ctx.link);
    false
}

/// Строка цели → текст таблички или страницы книги.
fn text_tag(host: &dyn Host, s: &str, cut: Option<usize>) -> Tag {
    if is_json(s)
        && let Some(t) = host.text_from_json(s).ok().flatten()
        && let Ok(tag) = host.text_to_nbt(&t)
    {
        return tag;
    }
    match cut {
        Some(n) => Tag::String(s.chars().take(n).collect::<String>().as_str().into()),
        None => Tag::String(s.into()),
    }
}

/// `DisplayTarget.acceptText`.
#[allow(clippy::too_many_arguments)]
fn accept_text(host: &mut dyn ServerHost, dim: &str, level: LevelRef, target: Target, pos: IVec3, line: usize, text: &[String], link: IVec3) {
    match target {
        Target::Board => {}
        Target::Nixie => crate::nixie::display_row_text(host, level, pos, &text[0]),
        Target::Addon(b) => {
            let Some(t) = crate::api::display::target_of(b) else { return };
            let mut lines: Vec<String> = text
                .iter()
                .map(|s| {
                    let text = if is_json(s) { host.text_from_json(s).ok().flatten() } else { None };
                    text.and_then(|t| host.text_string(&t).ok()).unwrap_or_else(|| s.clone())
                })
                .collect();
            // Свою первую строку передатчик занимает, до чужой — останавливается.
            if t.rows > 1 {
                if (line as i32) < t.rows {
                    flapdisplay::reserve(dim, pos, line, link);
                }
                let fits = (0..lines.len())
                    .take_while(|i| ((line + i) as i32) < t.rows && (*i == 0 || !flapdisplay::is_reserved(&*host, dim, level, pos, line + i, link)))
                    .count();
                lines.truncate(fits);
                if lines.is_empty() {
                    return;
                }
            }
            (t.accept)(host, level, pos.to_array(), line, &lines);
        }
        Target::Sign => {
            let Some(be) = host.block_entity(level, pos.to_array()) else { return };
            let Some(mut data) = be.data(&*host) else { return };
            let mut changed = false;
            let mut lines: [Option<Tag>; 4] = Default::default();
            for (i, t) in text.iter().enumerate() {
                if i + line >= 4 {
                    break;
                }
                if i == 0 {
                    flapdisplay::reserve(dim, pos, i + line, link);
                }
                if i > 0 && flapdisplay::is_reserved(&*host, dim, level, pos, i + line, link) {
                    break;
                }
                // `getString(maxTextLineWidth)`: не длиннее 90 знаков.
                lines[i + line] = Some(text_tag(&*host, t, Some(90)));
                changed = true;
            }
            if !changed {
                return;
            }
            for side in ["front_text", "back_text"] {
                let mut sc = match data.get(&side.into()) {
                    Some(Tag::Compound(c)) => c.clone(),
                    _ => Compound::new(),
                };
                let mut msgs = match sc.get(&"messages".into()) {
                    Some(Tag::List(l)) => l.clone(),
                    _ => vec![Tag::String("".into()); 4],
                };
                msgs.resize(4, Tag::String("".into()));
                for (i, l) in lines.iter().enumerate() {
                    if let Some(l) = l {
                        msgs[i] = l.clone();
                    }
                }
                sc.insert("messages".into(), Tag::List(msgs));
                data.insert(side.into(), Tag::Compound(sc));
            }
            let _ = be.replace_data(host, data);
        }
        Target::Lectern => {
            let Some(be) = host.block_entity(level, pos.to_array()) else { return };
            let Some(mut data) = be.data(&*host) else { return };
            let Some(Tag::Compound(mut book)) = data.get(&"Book".into()).cloned() else { return };
            let id = string(&book, "id");
            let mut comps = match book.get(&"components".into()) {
                Some(Tag::Compound(c)) => c.clone(),
                _ => Compound::new(),
            };
            let page_of = |t: &Tag| -> Tag { t.clone() };
            if id == "minecraft:writable_book" {
                // `WRITABLE_BOOK` → «Printed Book» от «Data Gatherer».
                let pages: Vec<Tag> = match comps.get(&"minecraft:writable_book_content".into()) {
                    Some(Tag::Compound(c)) => match c.get(&"pages".into()) {
                        Some(Tag::List(l)) => l
                            .iter()
                            .map(|p| match p {
                                Tag::Compound(pc) => {
                                    let mut n = Compound::new();
                                    n.insert("raw".into(), Tag::String(string(pc, "raw").as_str().into()));
                                    Tag::Compound(n)
                                }
                                Tag::String(s) => {
                                    let mut n = Compound::new();
                                    n.insert("raw".into(), Tag::String(s.clone()));
                                    Tag::Compound(n)
                                }
                                o => page_of(o),
                            })
                            .collect(),
                        _ => Vec::new(),
                    },
                    _ => Vec::new(),
                };
                comps.remove(&"minecraft:writable_book_content".into());
                let mut w = Compound::new();
                let mut title = Compound::new();
                title.insert("raw".into(), Tag::String("Printed Book".into()));
                w.insert("title".into(), Tag::Compound(title));
                w.insert("author".into(), Tag::String("Data Gatherer".into()));
                w.insert("generation".into(), Tag::Int(0));
                w.insert("resolved".into(), Tag::Byte(1));
                w.insert("pages".into(), Tag::List(pages));
                comps.insert("minecraft:written_book_content".into(), Tag::Compound(w));
                book.insert("id".into(), Tag::String("minecraft:written_book".into()));
            } else if id != "minecraft:written_book" {
                return;
            }
            let Some(Tag::Compound(mut w)) = comps.get(&"minecraft:written_book_content".into()).cloned() else { return };
            let mut pages = match w.get(&"pages".into()) {
                Some(Tag::List(l)) => l.clone(),
                _ => Vec::new(),
            };
            let page = |s: &str| {
                let mut n = Compound::new();
                n.insert("raw".into(), text_tag(&*host, s, None));
                Tag::Compound(n)
            };
            let mut changed = false;
            let mut i = 0usize;
            while (i as i64 - line as i64) < text.len() as i64 && i < 50 {
                if pages.len() <= i {
                    pages.push(if i < line { page("") } else { page(&text[i - line]) });
                } else if i >= line {
                    if i - line == 0 {
                        flapdisplay::reserve(dim, pos, i, link);
                    }
                    if i - line > 0 && flapdisplay::is_reserved(&*host, dim, level, pos, i - line, link) {
                        break;
                    }
                    pages[i] = page(&text[i - line]);
                }
                changed = true;
                i += 1;
            }
            w.insert("pages".into(), Tag::List(pages));
            comps.insert("minecraft:written_book_content".into(), Tag::Compound(w));
            book.insert("components".into(), Tag::Compound(comps));
            data.insert("Book".into(), Tag::Compound(book));
            if changed {
                let _ = be.replace_data(host, data);
            }
        }
    }
}

// ───────────────────────── сервер: передатчик ─────────────────────────

fn facing(state: &str) -> IVec3 {
    transport::facing_vec(state).unwrap_or(IVec3::Y)
}

fn read_offset(c: &Compound) -> IVec3 {
    match c.get(&"TargetOffset".into()) {
        Some(Tag::IntArray(v)) if v.len() >= 3 => IVec3::new(v[0], v[1], v[2]),
        Some(Tag::Compound(p)) => IVec3::new(int(p, "X"), int(p, "Y"), int(p, "Z")),
        _ => IVec3::ZERO,
    }
}

/// `shouldBePowered`: сигнал с любой стороны, кроме источника.
fn should_be_powered(host: &dyn Host, level: LevelRef, pos: IVec3, facing: IVec3) -> bool {
    DIRS.iter().any(|d| *d != -facing && transport::dir_of(*d).is_some_and(|dir| level.signal(host, (pos + *d).to_array(), dir).unwrap_or(0) != 0))
}

#[derive(Default)]
struct Rt {
    refresh: i32,
    /// Сигнал источника-цели редстоуна (вместо `neighborChanged` по клетке источника).
    signal: Option<i32>,
}

static RT: Mutex<Option<HashMap<(String, IVec3), Rt>>> = Mutex::new(None);
static PENDING: Mutex<Option<HashSet<(String, IVec3)>>> = Mutex::new(None);
/// `sendToGatherers(..., itemReceived)`: (количество, время) для тика передатчика.
static RECEIVED: Mutex<Option<HashMap<(String, IVec3), Vec<(i32, i64)>>>> = Mutex::new(None);

fn rt<R>(f: impl FnOnce(&mut HashMap<(String, IVec3), Rt>) -> R) -> R {
    let mut g = RT.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(HashMap::new))
}

pub(crate) fn clear_server() {
    *RT.lock().unwrap_or_else(|e| e.into_inner()) = None;
    *PENDING.lock().unwrap_or_else(|e| e.into_inner()) = None;
    *RECEIVED.lock().unwrap_or_else(|e| e.into_inner()) = None;
    flapdisplay::clear_reserved();
}

/// Передатчики, у которых источник — блок `pos` (`forEachAttachedGatherer`).
fn attached(host: &dyn Host, level: LevelRef, pos: IVec3) -> Vec<IVec3> {
    DIRS.iter()
        .map(|d| pos + *d)
        .filter(|at| {
            let s = transport::state_at(host, level, *at);
            kinetics::block_of(&s) == LINK && *at - facing(&s) == pos
        })
        .collect()
}

/// `DisplayLinkBlock.notifyGatherers`: блок в `pos` изменился — передатчики на нём
/// обновятся (в своём тике).
pub(crate) fn notify_gatherers(host: &dyn Host, dim: &str, level: LevelRef, pos: IVec3) {
    for at in attached(host, level, pos) {
        let mut g = PENDING.lock().unwrap_or_else(|e| e.into_inner());
        g.get_or_insert_with(HashSet::new).insert((dim.to_owned(), at));
    }
}

/// Туннель `pos` пропустил `amount` предметов (`AccumulatedItemCountDisplaySource.itemReceived`).
pub(crate) fn item_received(host: &dyn Host, dim: &str, level: LevelRef, pos: IVec3, amount: i32) {
    let now = level.game_time(host).unwrap_or(0);
    for at in attached(host, level, pos) {
        let mut g = RECEIVED.lock().unwrap_or_else(|e| e.into_inner());
        g.get_or_insert_with(HashMap::new).entry((dim.to_owned(), at)).or_default().push((amount, now));
    }
}

/// `FactoryPanelSupportBehaviour.notifyLink` у передатчика в `pos`.
pub(crate) fn notify_link(host: &dyn Host, dim: &str, level: LevelRef, pos: IVec3) {
    if kinetics::block_of(&transport::state_at(host, level, pos)) == LINK {
        let mut g = PENDING.lock().unwrap_or_else(|e| e.into_inner());
        g.get_or_insert_with(HashSet::new).insert((dim.to_owned(), pos));
    }
}

/// В клетке `pos` — передатчик информации.
pub(crate) fn is_link_at(host: &dyn Host, dim: &str, pos: IVec3) -> bool {
    crate::level_of(host, dim).is_some_and(|l| kinetics::block_of(&transport::state_at(host, l, pos)) == LINK)
}

const GAUGES_KEY: &str = "LinkedGauges";

/// `factoryPanelSupport.linkedPanels`.
fn linked_panels(nbt: &Compound) -> Vec<crate::factory::PPos> {
    let Some(Tag::List(l)) = nbt.get(&GAUGES_KEY.into()) else { return Vec::new() };
    l.iter()
        .filter_map(|t| {
            let Tag::Compound(c) = t else { return None };
            let Some(Tag::IntArray(v)) = c.get(&"pos".into()) else { return None };
            let slot = crate::factory::SLOTS.iter().position(|(n, _, _)| *n == string(c, "slot"))?;
            (v.len() >= 3).then(|| crate::factory::PPos { pos: IVec3::new(v[0], v[1], v[2]), slot })
        })
        .collect()
}

fn panels_tag(v: &[crate::factory::PPos]) -> Tag {
    Tag::List(
        v.iter()
            .map(|p| {
                let mut c = Compound::new();
                c.insert("pos".into(), Tag::IntArray(vec![p.pos.x, p.pos.y, p.pos.z]));
                c.insert("slot".into(), Tag::String(crate::factory::SLOTS[p.slot].0.into()));
                Tag::Compound(c)
            })
            .collect(),
    )
}

/// `FactoryPanelSupportBehaviour.connect`/`disconnect` (`add` — связать).
pub(crate) fn connect_panel(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, panel: crate::factory::PPos, add: bool) {
    let Some(be) = host.block_entity(level, pos.to_array()) else { return };
    let Some(mut data) = be.data(&*host) else { return };
    let mut v = linked_panels(&data);
    let before = v.len();
    if add {
        if !v.contains(&panel) {
            v.push(panel);
        }
    } else {
        v.retain(|p| *p != panel);
    }
    if v.len() == before {
        return;
    }
    data.insert(GAUGES_KEY.into(), panels_tag(&v));
    let _ = be.replace_data(host, data);
    // `tick`: `changed` → `notifyLink` (`updateGatheredData`).
    let dim = level.dimension().id(&*host).unwrap_or_default();
    notify_link(&*host, &dim, level, pos);
}

/// `getSourcePosition`: первая связанная панель контроллера, иначе блок позади.
fn source_of(nbt: &Compound, pos: IVec3, state: &str) -> IVec3 {
    linked_panels(nbt).first().map(|p| p.pos).unwrap_or(pos - facing(state))
}

/// `updateGatheredData`: прочитать источник и передать цели. True — данные изменены.
fn update_gathered(host: &mut dyn ServerHost, dim: &str, level: LevelRef, pos: IVec3, state: &str, nbt: &mut Compound) -> bool {
    let offset = read_offset(nbt);
    let target = pos + offset;
    let source = source_of(nbt, pos, state);
    if !level.is_loaded(host, source.to_array()) || !level.is_loaded(host, target.to_array()) {
        return false;
    }
    let target_kind = target_at(&*host, level, target);
    let sources = sources_at(&*host, level, source);
    let Some(Tag::Compound(mut cfg)) = nbt.get(&"Source".into()).cloned() else { return false };
    let Some(active) = Src::from_id(&string(&cfg, "Id")) else { return false };
    if !sources.contains(&active) {
        nbt.remove(&"Source".into());
        return true;
    }
    let Some(tk) = target_kind else { return false };
    if refusal(&*host, level, tk, target).is_some() {
        return false;
    }
    let line = int(nbt, "TargetLine");
    let panels = linked_panels(nbt);
    if active==Src::StationSummary {
        station_summary::populate(&*host,level,source,&mut cfg);
    }
    let predictions={
        let mut ctx = Ctx { host, dim, level, link: pos, source, target, target_kind, cfg: &mut cfg, panels };
        transfer(&mut ctx, active, tk, line)
    };
    if !crate::plot::in_area(pos.x, pos.z) {
        crate::advancements::owned_event(&*host, level, nbt, crate::advancements::Builtin::DisplayLink);
        if predictions {
            crate::advancements::owned_event(&*host, level, nbt, crate::advancements::Builtin::DisplayBoard);
        }
    }
    cfg.insert("Id".into(), Tag::String(active.id().into()));
    nbt.insert("Source".into(), Tag::Compound(cfg));
    // `sendPulseNextSync`.
    let pulse = int(nbt, "PbPulse").wrapping_add(1);
    nbt.insert("PbPulse".into(), Tag::Int(pulse));
    true
}

/// Тик блок-сущности передатчика (сервер).
fn link_tick(host: &mut dyn ServerHost, e: &mut BlockEntityTickEvent<'_>) -> bool {
    let dim = host.dimension().to_owned();
    let Some(level) = crate::level_of(&*host, &dim) else { return false };
    let pos = IVec3::from_array(e.pos);
    let mut state = transport::state_at(&*host, level, pos);
    if kinetics::block_of(&state) != LINK {
        return false;
    }
    let f = facing(&state);
    let mut changed = false;
    // `neighborChanged`: сигнал со сторон.
    let powered = should_be_powered(&*host, level, pos, f);
    let was = kinetics::prop(&state, "powered") == Some("true");
    let received = RECEIVED.lock().unwrap_or_else(|e| e.into_inner()).as_mut().and_then(|m| m.remove(&(dim.clone(), pos))).unwrap_or_default();
    if powered != was {
        let new = crate::plotsrv::with_prop(&state, "powered", if powered { "true" } else { "false" });
        if let Some(id) = host.block_state_id(&new) {
            let _ = level.set_block(host, e.pos, id, mod_api::BlockUpdateFlags::CLIENTS);
        }
        state = new;
        if !powered {
            // `onNoLongerPowered`.
            rt(|m| m.entry((dim.clone(), pos)).or_default().refresh = 0);
            if let Some(Tag::Compound(mut cfg)) = e.entity.nbt.get(&"Source".into()).cloned()
                && let Some(src) = Src::from_id(&string(&cfg, "Id"))
            {
                let source = source_of(&e.entity.nbt, pos, &state);
                let target = pos + read_offset(&e.entity.nbt);
                let tk = target_at(&*host, level, target);
                let panels = linked_panels(&e.entity.nbt);
                let mut ctx = Ctx { host: &mut *host, dim: &dim, level, link: pos, source, target, target_kind: tk, cfg: &mut cfg, panels };
                on_signal_reset(&mut ctx, src);
                e.entity.nbt.insert("Source".into(), Tag::Compound(cfg));
            }
            changed |= update_gathered(host, &dim, level, pos, &state, &mut e.entity.nbt);
        }
    }
    let Some(Tag::Compound(mut cfg)) = e.entity.nbt.get(&"Source".into()).cloned() else { return changed };
    let Some(src) = Src::from_id(&string(&cfg, "Id")) else { return changed };
    let mut tick_now = false;
    // `itemReceived`: туннель пропустил предметы (не под сигналом).
    if !received.is_empty() && !powered {
        let mut any = false;
        for (n, t) in received {
            any |= record_item_received(src, &mut cfg, n, t);
        }
        e.entity.nbt.insert("Source".into(), Tag::Compound(cfg));
        changed = true;
        if any {
            changed |= update_gathered(host, &dim, level, pos, &state, &mut e.entity.nbt);
        }
    }
    // `sendToGatherers(..., RedstonePowerDisplaySource)` при изменении соседа-источника.
    if src == Src::Redstone {
        let source = pos - f;
        let s = transport::state_at(&*host, level, source);
        let direct = level.direct_signal_to(&*host, source.to_array()).unwrap_or(0);
        let power = kinetics::prop(&s, "power").and_then(|p| p.parse::<i32>().ok()).unwrap_or(0);
        let v = direct.max(power);
        let prev = rt(|m| m.entry((dim.clone(), pos)).or_default().signal.replace(v));
        if prev.is_some_and(|p| p != v) {
            tick_now = true;
        }
    }
    if PENDING.lock().unwrap_or_else(|e| e.into_inner()).as_mut().is_some_and(|p| p.remove(&(dim.clone(), pos))) {
        tick_now = true;
    }
    // `tick`: пассивное обновление.
    let refresh = rt(|m| {
        let r = m.entry((dim.clone(), pos)).or_default();
        r.refresh += 1;
        r.refresh
    });
    if refresh >= src.passive_ticks() {
        tick_now = true;
    }
    if tick_now {
        // `tickSource`.
        rt(|m| m.entry((dim.clone(), pos)).or_default().refresh = 0);
        if !powered {
            changed |= update_gathered(host, &dim, level, pos, &state, &mut e.entity.nbt);
        }
    }
    changed
}

/// `DisplayLinkConfigurationPacket.applySettings`.
pub(crate) fn ui(host: &mut dyn ServerHost, level: LevelRef, p: PlayerRef, pos: IVec3, m: &UiMsg) {
    let dim = level.dimension().id(&*host).unwrap_or_default();
    if kinetics::block_of(&transport::state_at(&*host, level, pos)) != LINK {
        return;
    }
    // `canInteractWithBlock(pos, 20)`.
    if let Some(at) = p.entity().position(&*host)
        && DVec3::from_array(at).distance(crate::plot::seen_center(pos)) > 20.0 + 4.5
    {
        return;
    }
    let Some(be) = host.block_entity(level, pos.to_array()) else { return };
    let Some(mut data) = be.data(&*host) else { return };
    data.insert("TargetLine".into(), Tag::Int(m.value.max(0)));
    let mut fields = m.state.split(SEP);
    let id = fields.next().unwrap_or_default();
    let mut incoming = Compound::new();
    for f in fields {
        let mut parts = f.split(SUB);
        let (Some(k), Some(t), Some(v)) = (parts.next(), parts.next(), parts.next()) else { continue };
        match t {
            "i" => {
                incoming.insert(k.into(), Tag::Int(v.parse().unwrap_or(0)));
            }
            _ => {
                incoming.insert(k.into(), Tag::String(v.into()));
            }
        }
    }
    if let Some(src) = Src::from_id(id) {
        let active = match data.get(&"Source".into()) {
            Some(Tag::Compound(c)) => Src::from_id(&string(c, "Id")),
            _ => None,
        };
        let cfg = if active != Some(src) {
            incoming
        } else {
            let mut c = match data.get(&"Source".into()) {
                Some(Tag::Compound(c)) => c.clone(),
                _ => Compound::new(),
            };
            for (k, v) in incoming.iter() {
                c.insert(k.clone(), v.clone());
            }
            c
        };
        let mut cfg = cfg;
        cfg.insert("Id".into(), Tag::String(src.id().into()));
        data.insert("Source".into(), Tag::Compound(cfg));
        let state = transport::state_at(&*host, level, pos);
        update_gathered(host, &dim, level, pos, &state, &mut data);
    }
    let _ = be.replace_data(host, data);
    host.block_entity_sync(pos.to_array());
}

// ───────────────────────── предмет ─────────────────────────

fn link_data(stack: &ItemStack) -> Option<(IVec3, String)> {
    let Some(Tag::Compound(c)) = crate::package::own(stack, LINK_DATA) else { return None };
    let pos = match c.get(&"selected_pos".into()) {
        Some(Tag::IntArray(v)) if v.len() >= 3 => IVec3::new(v[0], v[1], v[2]),
        _ => return None,
    };
    Some((pos, string(&c, "selected_dim")))
}

fn set_link_data(stack: &mut ItemStack, data: Option<(IVec3, &str)>) {
    let mut patch = Compound::new();
    match data {
        Some((p, dim)) => {
            let mut c = Compound::new();
            c.insert("selected_pos".into(), Tag::IntArray(vec![p.x, p.y, p.z]));
            c.insert("selected_dim".into(), Tag::String(dim.into()));
            patch.insert(LINK_DATA.into(), Tag::Compound(c));
        }
        None => {
            // `stack.remove(CLICK_TO_LINK_DATA)`: без пометки удаления, чтобы стопка складывалась
            // с новыми предметами.
            if let Some(fresh) = ItemStack::new(stack.item(), 1) {
                stack.copy_component_from(&fresh, LINK_DATA);
            }
            return;
        }
    }
    let _ = stack.apply_components(&patch);
}

/// Предмет в руке игрока поменять (`stack.set/remove` компонента у Create).
fn update_held(host: &mut dyn ServerHost, p: PlayerRef, hand: mod_api::Hand, data: Option<(IVec3, &str)>) {
    let living = mod_api::LivingRef::new(p.entity());
    let Some(mut held) = living.hand_item(&*host, hand) else { return };
    set_link_data(&mut held, data);
    let _ = living.set_hand_item(host, hand, Some(held));
}

fn bar(host: &mut dyn ServerHost, p: PlayerRef, key: &str, color: Option<&str>) {
    let mut t = Text::translate(key, vec![]);
    if let Some(c) = color {
        let mut s = TextStyle::default();
        s.color = Some(c.into());
        t = t.with_style(s);
    }
    let _ = p.action_bar(host, t);
}

/// `ClickToLinkBlockItem.linkableItemAlwaysPlacesWhenUsed`: блок в клике не участвует.
pub(crate) fn skips_block(host: &dyn Host, click: &mod_api::BlockClick<'_>) -> bool {
    let Some(stack) = click.stack else { return false };
    if stack.item().id(host) != LINK {
        return false;
    }
    let Some(lvl) = host_level(host, click) else { return false };
    kinetics::block_of(&transport::state_at(host, lvl, IVec3::from_array(click.pos))) != LINK
}

fn host_level(host: &dyn Host, click: &mod_api::BlockClick<'_>) -> Option<LevelRef> {
    crate::level_of(host, click.dimension.key().id())
}

struct LinkItem;

#[mod_api::horizon_part]
impl mod_api::ItemPart for LinkItem {
    /// `ClickToLinkBlockItem.useOn`.
    fn use_on(&self, host: HostSide, e: &mut mod_api::UseOnEvent<'_>) -> Option<InteractionResult> {
        let clicked = IVec3::from_array(e.pos);
        match host {
            HostSide::Client(h) => {
                let p = h.local_player()?;
                let stack = mod_api::LivingRef::new(p.entity()).hand_item(&*h, e.hand)?;
                let data = link_data(&stack);
                let sneaking = p.entity().is_shift_key_down(&*h).unwrap_or(false);
                if sneaking && data.is_some() {
                    return Some(InteractionResult::Success);
                }
                let Some((sel, _)) = data else { return Some(InteractionResult::Success) };
                let level = p.entity().level(&*h)?;
                let st = transport::state_at(&*h, level, clicked);
                let placed = if crate::machines::replaceable(&st) { clicked } else { clicked + IVec3::from_array(e.face) };
                if sel.as_dvec3().distance_squared(placed.as_dvec3()) >= (cfg::DISPLAY_LINK_RANGE.get() as f64) * (cfg::DISPLAY_LINK_RANGE.get() as f64) {
                    return Some(InteractionResult::Fail);
                }
                None
            }
            HostSide::Server(h) => {
                let p = h.player(e.player)?;
                let level = p.entity().level(&*h)?;
                let dim = level.dimension().id(&*h)?;
                let stack = mod_api::LivingRef::new(p.entity()).hand_item(&*h, e.hand)?;
                let data = link_data(&stack);
                let sneaking = p.entity().is_shift_key_down(&*h).unwrap_or(false);
                if sneaking && data.is_some() {
                    bar(h, p, "create.display_link.clear", None);
                    update_held(h, p, e.hand, None);
                    return Some(InteractionResult::Success);
                }
                let Some((sel, sel_dim)) = data else {
                    bar(h, p, "create.display_link.set", None);
                    update_held(h, p, e.hand, Some((clicked, &dim)));
                    return Some(InteractionResult::Success);
                };
                let st = transport::state_at(&*h, level, clicked);
                let placed = if crate::machines::replaceable(&st) { clicked } else { clicked + IVec3::from_array(e.face) };
                // `closerThan`: строго меньше 64.
                if sel.as_dvec3().distance_squared(placed.as_dvec3()) >= (cfg::DISPLAY_LINK_RANGE.get() as f64) * (cfg::DISPLAY_LINK_RANGE.get() as f64) || sel_dim != dim {
                    bar(h, p, "create.display_link.too_far", Some("red"));
                    return Some(InteractionResult::Fail);
                }
                None
            }
        }
    }

    /// Блок поставлен: `TargetOffset` из выбора, данные выбора стираются, «Успешно…».
    fn on_block_placed_by(&self, host: &mut dyn ServerHost, e: &mut mod_api::OnBlockPlacedByEvent<'_>) {
        let Some((sel, _)) = link_data(e.stack) else { return };
        let pos = IVec3::from_array(e.pos);
        let Some(p) = e.placer else { return };
        let Some(level) = p.entity().level(&*host) else { return };
        if let Some(be) = host.block_entity(level, e.pos) {
            let mut c = Compound::new();
            let off = sel - pos;
            c.insert("TargetOffset".into(), Tag::IntArray(vec![off.x, off.y, off.z]));
            if !crate::plot::in_area(pos.x, pos.z) {
                crate::advancements::set_owner(&mut c, p);
            }
            let _ = be.merge_data(host, c);
            host.block_entity_sync(e.pos);
        }
        // `itemInHand` не пуст (творческий режим) — снять выбор с него.
        for hand in [mod_api::Hand::Main, mod_api::Hand::Off] {
            let living = mod_api::LivingRef::new(p.entity());
            if let Some(h) = living.hand_item(&*host, hand)
                && h.item().id(&*host) == LINK
                && link_data(&h).is_some()
            {
                update_held(host, p, hand, None);
                break;
            }
        }
        bar(host, p, "create.display_link.success", Some("green"));
    }
}

// ───────────────────────── блок и блок-сущность ─────────────────────────

struct Link;

#[mod_api::horizon_part]
impl BlockEntityPart for Link {
    fn block_entity_ticks(&self, _host: &dyn Host, e: &mut BlockEntityTicksEvent<'_>) {
        e.ticks = true;
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut BlockEntityTickEvent<'_>) {
        *e.reply = BlockEntityTickReply::Unchanged;
        if link_tick(host, e) {
            *e.reply = BlockEntityTickReply::Changed;
            host.block_entity_sync(e.pos);
        }
    }

    fn block_entity_update_tag(&self, e: &mut mod_api::BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let mut c = Compound::new();
        for k in ["TargetOffset", "TargetLine", "Source", "PbPulse", GAUGES_KEY] {
            if let Some(v) = e.entity.nbt.get(&k.into()) {
                c.insert(k.into(), v.clone());
            }
        }
        Some(c)
    }

    fn block_entity_client_ticks(&self, _host: &dyn ClientHost, e: &mut mod_api::BlockEntityClientTicksEvent<'_>) {
        e.ticks = true;
    }

    /// `LinkWithBulbBlockEntity.tick`: свечение гаснет (`Chaser.EXP` 0.5), импульс — 2.
    fn block_entity_client_tick(&self, _host: &mut dyn ClientHost, e: &mut mod_api::BlockEntityClientTickEvent<'_>) {
        let pos = IVec3::from_array(e.pos);
        let pulse = int(&e.entity.nbt, "PbPulse");
        client(|c| {
            let g = c.glow.entry(pos).or_insert((0.0, 0.0, pulse));
            g.0 = g.1;
            if g.2 != pulse {
                g.2 = pulse;
                g.1 = 2.0;
                g.0 = 2.0;
            } else {
                g.1 += (0.0 - g.1) * 0.5;
            }
        });
    }

    /// `LinkBulbRenderer.renderSafe`.
    fn block_entity_submit(&self, host: &dyn ClientHost, e: &mut BlockEntitySubmitEvent<'_>) {
        let Some(state) = host.block_state_string(e.state) else { return };
        let pos = IVec3::from_array(e.pos);
        let draw = &mut *e.draw;
        let pt = draw.partial();
        let glow = crate::ponder::show::flash_of(pos.to_array()).or_else(|| client(|c| c.glow.get(&pos).map(|g| g.0 + (g.1 - g.0) * pt))).unwrap_or(0.0);
        if glow < 0.125 {
            return;
        }
        let g = (1.0 - 2.0 * (glow - 0.75).powi(2)).clamp(-1.0, 1.0);
        let glow_color = ((200.0 * g) as i32).min(255);
        let f = facing(&state);
        let vertical = f.y != 0;
        let h = if vertical { 0.0 } else { transport::horizontal_angle(f) };
        let v = match f.y {
            1 => -90.0,
            -1 => 90.0,
            _ => 0.0,
        };
        let offset = if vertical { [5.0, 7.0, 11.0] } else { [11.0, 7.0, 5.0] };
        let light = draw.light();
        draw.push();
        draw.rotate_about([0.0, 1.0, 0.0], h + 180.0, [0.5; 3]);
        draw.rotate_about([1.0, 0.0, 0.0], -v - 90.0, [0.5; 3]);
        draw.translate([offset[0] / 16.0, offset[1] / 16.0, offset[2] / 16.0]);
        draw.set_light(0x00F0_00F0);
        let tex = "create:block/link_details";
        let faces = |side: [f32; 4], up: [f32; 4], down: [f32; 4]| {
            [
                Some(mod_api::CubeFace::new(tex).with_uv(down)),
                Some(mod_api::CubeFace::new(tex).with_uv(up)),
                Some(mod_api::CubeFace::new(tex).with_uv([16.0, 2.5, 13.5, 5.0])),
                Some(mod_api::CubeFace::new(tex).with_uv(side)),
                Some(mod_api::CubeFace::new(tex).with_uv(side)),
                Some(mod_api::CubeFace::new(tex).with_uv([16.0, 2.5, 13.5, 5.0])),
            ]
        };
        let fs = faces([13.5, 2.5, 16.0, 5.0], [13.5, 0.0, 16.0, 2.5], [13.5, 5.0, 16.0, 7.5]);
        let _ = draw.cube([-2.5, 0.0, -2.5], [2.5, 5.0, 2.5], fs, 0xFFFFFF);
        // Свечение Create рисует аддитивно (`RenderTypes.additive`): чёрное не видно. Такого
        // режима у хоста нет — слой рисуется обычным, тёмный (≤ 0) пропускается.
        if glow_color > 0 {
            let color = glow_color as u32;
            let fs = faces([13.5, 2.5, 16.0, 5.0], [13.5, 0.0, 16.0, 2.5], [13.5, 5.0, 16.0, 7.5]);
            let _ = draw.cube([-3.0, -0.5, -3.0], [3.0, 5.5, 3.0], fs, (color << 16) | (color << 8) | color);
        }
        draw.pop();
        draw.set_light(light);
    }
}

#[mod_api::horizon_part]
impl BlockPart for Link {
    /// `getStateForPlacement`: на нажатую грань, `POWERED` по соседям.
    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<mod_api::BlockState>> {
        let s = level.state_string(e.state)?;
        if kinetics::block_of(&s) != LINK {
            return None;
        }
        let c = e.context;
        let f = crate::create::direction_vec(c.face);
        // `LevelHost` установки не видит сигналов: `POWERED` выставит первый тик блок-сущности.
        let powered = false;
        let mut new = crate::plotsrv::with_prop(&s, "facing", crate::nixie::name_of(f));
        new = crate::plotsrv::with_prop(&new, "powered", if powered { "true" } else { "false" });
        Some(level.block_state_id(&new))
    }

    /// `useWithoutItem`: окно открывает клиент; без цели — сообщение.
    fn use_without_item(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        let p = host.player(e.click.player)?;
        if p.entity().is_shift_key_down(&*host).unwrap_or(false) {
            return None;
        }
        let level = p.entity().level(&*host)?;
        let data = host.block_entity(level, e.click.pos).and_then(|b| b.data(&*host)).unwrap_or_default();
        if read_offset(&data) == IVec3::ZERO {
            bar(host, p, "create.display_link.invalid", None);
        }
        Some(InteractionResult::Success)
    }

    fn use_item_on(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseItemOnEvent<'_>) -> Option<InteractionResult> {
        let p = host.player(e.click.player)?;
        if p.entity().is_shift_key_down(&*host).unwrap_or(false) {
            return None;
        }
        // `PASS_TO_DEFAULT_BLOCK_INTERACTION` → `useWithoutItem`.
        let level = p.entity().level(&*host)?;
        let data = host.block_entity(level, e.click.pos).and_then(|b| b.data(&*host)).unwrap_or_default();
        if read_offset(&data) == IVec3::ZERO {
            bar(host, p, "create.display_link.invalid", None);
        }
        Some(InteractionResult::Success)
    }
}

/// Клик по передатчику забирает сервер (окно), кроме Shift.
pub(crate) fn takes_click(state: &str, sneaking: bool) -> bool {
    kinetics::block_of(state) == LINK && !sneaking
}

// ───────────────────────── клиент ─────────────────────────

#[derive(Clone)]
enum Widget {
    Number {key:String,x:f32,w:f32,title:String,max:i32,step:i32,suffix:&'static str,state:i32},
    Text { key: String, x: f32, w: f32, field: crate::address::Address, tip: Vec<(String, Option<String>, bool)> },
    Select { key: String, x: f32, w: f32, options: Vec<String>, title: Option<String>, state: i32 },
}

struct Screen {
    pos: IVec3,
    source_pos: IVec3,
    target_pos: IVec3,
    source_block: String,
    target_block: String,
    sources: Vec<Src>,
    target: Option<Target>,
    /// Почему цель не принимает строк.
    refusal: Option<&'static str>,
    rows: i32,
    src_state: i32,
    line_state: i32,
    widgets: [Vec<Widget>; 2],
    origin: [f32; 2],
    down: bool,
    sound_played: bool,
}

#[derive(Default)]
struct Client {
    /// Свечение лампочки: прошлое, текущее, счётчик импульсов.
    glow: HashMap<IVec3, (f32, f32, i32)>,
    open: Option<IVec3>,
    screen: Option<Screen>,
    close: bool,
    out: Vec<UiMsg>,
}

static CLIENT: Mutex<Option<Client>> = Mutex::new(None);

fn client<R>(f: impl FnOnce(&mut Client) -> R) -> R {
    let mut g = CLIENT.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Client::default))
}

pub(crate) fn clear_client() {
    *CLIENT.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

fn tr(host: &dyn ClientHost, k: &str) -> String {
    host.translate(k).unwrap_or_else(|| k.to_owned())
}

fn ctr(host: &dyn ClientHost, k: &str) -> String {
    tr(host, &format!("create.{k}"))
}

fn styled(s: impl Into<String>, color: Option<&str>, italic: bool) -> Text {
    let mut t = TextStyle::default();
    t.color = color.map(str::to_owned);
    if italic {
        t.italic = Some(true);
    }
    Text::literal(s).with_style(t)
}

fn level(host: &dyn ClientHost) -> Option<LevelRef> {
    host.local_player().and_then(|p| p.entity().level(host))
}

/// Клик по передатчику на клиенте: открыть окно (`displayScreen`).
pub(crate) fn client_click(host: &dyn ClientHost, pos: IVec3) {
    let Some(l) = level(host) else { return };
    let data = host.block_entity(l, pos.to_array()).and_then(|b| b.data(host)).unwrap_or_default();
    if read_offset(&data) == IVec3::ZERO {
        return;
    }
    client(|c| c.open = Some(pos));
}

/// `initGathererOptions`.
fn build(host: &dyn ClientHost, pos: IVec3, keep: Option<&Screen>) -> Option<Screen> {
    let l = level(host)?;
    let state = transport::state_at(host, l, pos);
    if kinetics::block_of(&state) != LINK {
        return None;
    }
    let data = host.block_entity(l, pos.to_array()).and_then(|b| b.data(host)).unwrap_or_default();
    let source_pos = source_of(&data, pos, &state);
    let target_pos = pos + read_offset(&data);
    let sources = sources_at(host, l, source_pos);
    let target = target_at(host, l, target_pos);
    let dim = l.dimension().id(host).unwrap_or_default();
    let rows = target.map(|t| stats(host, &dim, l, t, target_pos).0).unwrap_or(0);
    let cfg = match data.get(&"Source".into()) {
        Some(Tag::Compound(c)) => c.clone(),
        _ => Compound::new(),
    };
    let active = Src::from_id(&string(&cfg, "Id"));
    let src_state = active.and_then(|a| sources.iter().position(|s| *s == a)).unwrap_or(0) as i32;
    let line_state = int(&data, "TargetLine").min(rows).max(0);
    let mut s = Screen {
        pos,
        source_pos,
        target_pos,
        source_block: kinetics::block_of(&transport::state_at(host, l, source_pos)).to_owned(),
        target_block: kinetics::block_of(&transport::state_at(host, l, target_pos)).to_owned(),
        sources,
        target,
        refusal: target.and_then(|t| refusal(host, l, t, target_pos)),
        rows,
        src_state,
        line_state,
        widgets: [Vec::new(), Vec::new()],
        origin: keep.map(|k| k.origin).unwrap_or_default(),
        down: false,
        sound_played: false,
    };
    sub_options(host, &mut s, &cfg);
    Some(s)
}

/// `initGathererSourceSubOptions`: виджеты строк настройки и их значения из `sourceConfig`.
fn sub_options(host: &dyn ClientHost, s: &mut Screen, cfg: &Compound) {
    s.widgets = [Vec::new(), Vec::new()];
    let Some(src) = s.sources.get(s.src_state as usize).copied() else { return };
    let mut cfg=cfg.clone();
    if src==Src::StationSummary && let Some(l)=level(host) {
        station_summary::populate(host,l,s.source_pos,&mut cfg);
    }
    let cfg=&cfg;
    if src.labeling(s.target) {
        let mut f = crate::address::Address::with_max(&string(cfg, "Label"), 32);
        f.focused = false;
        s.widgets[0].push(Widget::Text {
            key: "Label".into(),
            x: 0.0,
            w: 137.0,
            field: f,
            tip: vec![(ctr(host, "display_source.label"), Some("#5391E1".into()), false), (ctr(host, "gui.schedule.lmb_edit"), Some("dark_gray".into()), true)],
        });
    }
    for (line, first) in [(0usize, true), (1, false)] {
        for w in src.widgets(first) {
            match w {
                WSpec::Text { x, w, key, tip } => {
                    let mut f = crate::address::Address::with_max(&string(cfg, key), 32);
                    f.focused = false;
                    s.widgets[line].push(Widget::Text {
                        key: key.into(),
                        x,
                        w,
                        field: f,
                        tip: vec![(ctr(host, tip), Some("#5391E1".into()), false), (ctr(host, "gui.schedule.lmb_edit"), Some("dark_gray".into()), true)],
                    });
                }
                WSpec::Number {x,w,key,title,max,step,suffix} => s.widgets[line].push(
                    Widget::Number{key:key.into(),x,w,title:ctr(host,title),max,step,suffix,state:int(cfg,key).clamp(0,max-1)}),
                WSpec::Select { x, w, opts, title, key } => {
                    // У аддона ключи полные.
                    let options: Vec<String> = opts.iter().map(|k| if matches!(src, Src::Addon(_)) { tr(host, k) } else { ctr(host, k) }).collect();
                    let max = options.len() as i32;
                    s.widgets[line].push(Widget::Select { key: key.into(), x, w, options, title: title.map(|t| ctr(host, t)), state: int(cfg, key).clamp(0, (max - 1).max(0)) });
                }
            }
        }
    }
}

/// `onClose`: настройки — серверу.
fn send(s: &Screen) -> UiMsg {
    let mut m = UiMsg::at(crate::createui::UI_DISPLAY_LINK, s.pos);
    m.value = if s.target.is_some() && s.rows > 1 { s.line_state } else { 0 };
    let mut out = String::new();
    if let Some(src) = s.sources.get(s.src_state as usize) {
        out.push_str(src.id());
        for w in s.widgets.iter().flatten() {
            out.push(SEP);
            match w {
                Widget::Text { key, field, .. } => out.push_str(&format!("{key}{SUB}s{SUB}{}", field.value)),
                Widget::Number { key, state, .. } | Widget::Select { key, state, .. } => out.push_str(&format!("{key}{SUB}i{SUB}{state}")),
            }
        }
    }
    m.state = out;
    m
}

pub(crate) fn closing(_host: &dyn ClientHost) {
    if let Some(s) = client(|c| c.screen.take()) {
        let m = send(&s);
        client(|c| {
            c.out.push(m);
            c.close = true;
        });
    }
}

fn ours(host: &dyn ClientHost) -> bool {
    host.mod_screen() == Some(MOD_ID) && client(|c| c.screen.is_some())
}

pub(crate) fn tick(host: &mut dyn ClientHost) {
    if let Some(pos) = client(|c| c.open.take())
        && let Some(s) = build(&*host, pos, None)
        && host.mod_screen_open(MOD_ID)
    {
        client(|c| c.screen = Some(s));
    }
    let open = client(|c| c.screen.as_ref().map(|s| (s.pos, s.source_pos, s.target_pos, s.source_block.clone(), s.target_block.clone())));
    if let Some((pos, sp, tp, sb, tb)) = open {
        if host.mod_screen() != Some(MOD_ID) {
            closing(&*host);
        } else if let Some(l) = level(&*host) {
            client(|c| {
                if let Some(s) = c.screen.as_mut() {
                    s.sound_played = false;
                }
            });
            // `tick`: блок источника или цели сменился — заново.
            let now_s = kinetics::block_of(&transport::state_at(&*host, l, sp)).to_owned();
            let now_t = kinetics::block_of(&transport::state_at(&*host, l, tp)).to_owned();
            if now_s != sb || now_t != tb {
                let old = client(|c| c.screen.take());
                if let Some(s) = build(&*host, pos, old.as_ref()) {
                    client(|c| c.screen = Some(s));
                }
            }
        }
    }
    if client(|c| std::mem::take(&mut c.close)) && host.mod_screen() == Some(MOD_ID) && client(|c| c.screen.is_none()) {
        host.mod_screen_close(MOD_ID);
    }
    let out = client(|c| std::mem::take(&mut c.out));
    if let Some(tok) = crate::createui::TO_SERVER_UI.get() {
        for m in &out {
            let _ = tok.send(host, m);
        }
    }
}

const W: f32 = 235.0;
const H: f32 = 162.0;
const TEX: &str = "create:gui/display_link";

fn over(m: [f32; 2], x: f32, y: f32, w: f32, h: f32) -> bool {
    m[0] >= x && m[0] < x + w && m[1] >= y && m[1] < y + h
}

/// `ModularGuiLine.box`.
fn data_box(draw: &mut dyn DrawContext, x: f32, y: f32, w: f32) {
    draw.sprite(TEX, [3.0, 163.0, 1.0, 18.0], [x, y, w, 18.0], None);
    draw.sprite(TEX, [0.0, 163.0, 2.0, 18.0], [x, y, 2.0, 18.0], None);
    draw.sprite(TEX, [5.0, 163.0, 2.0, 18.0], [x + w - 2.0, y, 2.0, 18.0], None);
}

fn item_for(host: &dyn ClientHost, block: &str) -> Option<mod_api::ItemKey> {
    let id = match block {
        "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air" => "minecraft:barrier",
        b if b.ends_with("_wall_sign") => return mod_api::Identifier::parse(&b.replace("_wall_sign", "_sign")).ok().and_then(|i| host.item_key(&i)),
        b => b,
    };
    mod_api::Identifier::parse(id).ok().and_then(|i| host.item_key(&i)).or_else(|| mod_api::Identifier::parse("minecraft:barrier").ok().and_then(|i| host.item_key(&i)))
}

fn block_name(host: &dyn ClientHost, block: &str) -> String {
    let key = block.replacen(':', ".", 1);
    tr(host, &format!("block.{key}"))
}

/// `SelectionScrollInput.updateTooltip`.
pub(crate) fn select_tip(title: &str, options: &[String], state: i32) -> Vec<Text> {
    let mut out = vec![styled(title, Some("#5391E1"), false)];
    let n = options.len() as i32;
    let mut lo = (n - 16).min(state - 7);
    let mut hi = 16.max(state + 8);
    lo = lo.max(0);
    hi = hi.min(n);
    if lo == 1 {
        lo -= 1;
    }
    if lo > 0 {
        out.push(styled("> ...", Some("gray"), false));
    }
    if n - 1 == hi {
        hi += 1;
    }
    for i in lo..hi {
        let o = &options[i as usize];
        out.push(if i == state { styled(format!("-> {o}"), Some("white"), false) } else { styled(format!("> {o}"), Some("gray"), false) });
    }
    if hi < n {
        out.push(styled("> ...", Some("gray"), false));
    }
    out
}

pub(crate) fn render_screen(host: &dyn ClientHost, draw: &mut dyn DrawContext, m: [f32; 2]) {
    if !ours(host) {
        return;
    }
    let size = draw.size();
    let origin = [((size[0] - W) / 2.0).floor(), ((size[1] - H) / 2.0).floor()];
    let Some((pos, sources, target, refusal, rows, src_state, line_state, widgets, sb, tb, down)) = client(|c| {
        let s = c.screen.as_mut()?;
        s.origin = origin;
        Some((s.pos, s.sources.clone(), s.target, s.refusal, s.rows, s.src_state, s.line_state, s.widgets.clone(), s.source_block.clone(), s.target_block.clone(), s.down))
    }) else {
        return;
    };
    let [x, y] = origin;
    draw.fill_gradient([0.0, 0.0, size[0], size[1]], 0xC0_101010, 0xD0_101010);
    draw.sprite(TEX, [0.0, 0.0, W, H], [x, y, W, H], None);
    let title = ctr(host, "display_link.title");
    draw.text(&title, [x + (W / 2.0).floor() - (draw.text_width(&title) / 2.0).floor(), y + 4.0], 0xFF_592424, false);
    let mut tip: Vec<Text> = Vec::new();
    // Источник.
    if sources.is_empty() {
        draw.text(&ctr(host, "display_link.no_source"), [x + 65.0, y + 30.0], 0xFF_D3D3D3, true);
    } else {
        let name = source_name(host, sources[src_state as usize]);
        draw.text(&name, [x + 65.0, y + 30.0], 0xFFFFFFFF, true);
        if sources.len() > 1 && over(m, x + 61.0, y + 26.0, 135.0, 16.0) {
            let names: Vec<String> = sources.iter().map(|s| source_name(host, *s)).collect();
            tip = select_tip(&ctr(host, "display_link.information_type"), &names, src_state);
            tip.push(styled(ctr(host, "gui.scrollInput.scrollToSelect"), Some("dark_gray"), true));
        }
    }
    // Цель.
    match target {
        None => draw.text(&ctr(host, "display_link.no_target"), [x + 65.0, y + 109.0], 0xFF_D3D3D3, true),
        Some(t) => {
            let (line, color) = match refusal {
                Some(key) => (tr(host, key), 0xFF_FF5D6C),
                None => (line_option(host, t, line_state), 0xFFFFFFFF),
            };
            draw.text(&line, [x + 65.0, y + 109.0], color, true);
            if rows > 1 && over(m, x + 61.0, y + 105.0, 135.0, 16.0) {
                let multi = sources.get(src_state as usize).is_some_and(|s| !s.single_line());
                tip = vec![
                    styled(ctr(host, if multi { "display_link.display_on_multiline" } else { "display_link.display_on" }), Some("#5391E1"), false),
                    styled(ctr(host, "gui.scrollInput.scrollToModify"), Some("dark_gray"), true),
                    styled(ctr(host, "gui.scrollInput.shiftScrollsFaster"), Some("dark_gray"), true),
                ];
            }
        }
    }
    // Значки источника и цели (`ElementWidget`).
    for (ix, iy, block, reading, empty) in [(37.0, 26.0, &sb, true, sources.is_empty()), (37.0, 105.0, &tb, false, target.is_none())] {
        if let Some(k) = item_for(host, block) {
            draw.item(k, [x + ix, y + iy], 16.0);
        }
        if over(m, x + ix, y + iy, 16.0, 16.0) {
            let color = if empty { "#F68989" } else { "#F2C16D" };
            tip = vec![
                Text::literal(ctr(host, if reading { "display_link.reading_from" } else { "display_link.writing_to" })),
                styled(block_name(host, block), Some(color), false),
                Text::literal(ctr(host, if reading { "display_link.attached_side" } else { "display_link.targeted_location" })),
                styled(ctr(host, "display_link.view_compatible"), Some("gray"), false),
            ];
        }
    }
    // Строки настройки.
    for (row, list) in widgets.iter().enumerate() {
        let base = y + if row == 0 { 51.0 } else { 72.0 };
        let ox = x + 60.0;
        for w in list {
            match w {
                Widget::Text { x: wx, w: ww, .. } => data_box(draw, ox + wx, base - 5.0, *ww),
                Widget::Number { x: wx, w: ww, .. } | Widget::Select { x: wx, w: ww, .. } => data_box(draw, ox + wx, base - 4.0, *ww),
            }
        }
        for (wi, w) in list.iter().enumerate() {
            match w {
                Widget::Text { x: wx, w: ww, tip: t, field, .. } => {
                    let at = [ox + wx + 5.0, base];
                    client(|c| {
                        if let Some(Widget::Text { field, .. }) = c.screen.as_mut().and_then(|s| s.widgets[row].get_mut(wi)) {
                            field.draw(draw, at, ww - 9.0, 0xFFFFFFFF, true);
                        }
                    });
                    if !field.focused && over(m, ox + wx, base - 4.0, *ww, 18.0) {
                        tip = t.iter().map(|(s, c, i)| styled(s.clone(), c.as_deref(), *i)).collect();
                    }
                }
                Widget::Number { x:wx, w:ww, title, suffix,state, .. } => {
                    let value=format!("{state}{suffix}");
                    draw.text(&value, [ox + wx + 5.0, base], 0xFFFFFFFF, true);
                    if over(m, ox+wx,base-4.,*ww,18.) {
                        tip=vec![styled(title.clone(),Some("#5391E1"),false),
                            styled(value,Some("gray"),false),
                            styled(ctr(host,"gui.scrollInput.scrollToModify"),Some("dark_gray"),true),
                            styled(ctr(host,"gui.scrollInput.shiftScrollsFaster"),Some("dark_gray"),true)];
                    }
                }
                Widget::Select { x: wx, w: ww, options, title, state, .. } => {
                    if let Some(o) = options.get(*state as usize) {
                        draw.text(o, [ox + wx + 5.0, base], 0xFFFFFFFF, true);
                    }
                    if over(m, ox + wx, base - 4.0, *ww, 18.0) {
                        let t = title.clone().unwrap_or_else(|| ctr(host, "gui.scrollInput.defaultTitle"));
                        tip = select_tip(&t, options, *state);
                        tip.push(styled(ctr(host, "gui.scrollInput.scrollToSelect"), Some("dark_gray"), true));
                    }
                }
            }
        }
    }
    // Кнопка подтверждения.
    let (bx, by) = (x + W - 33.0, y + H - 24.0);
    let hov = over(m, bx, by, 18.0, 18.0);
    let src = if hov && down {
        36.0
    } else if hov {
        18.0
    } else {
        0.0
    };
    draw.sprite("create:gui/widgets", [src, 0.0, 18.0, 18.0], [bx, by, 18.0, 18.0], None);
    draw.sprite("create:gui/icons", [0.0, 16.0, 16.0, 16.0], [bx + 1.0, by + 1.0, 16.0, 16.0], None);
    // Блок справа внизу (`GuiGameElement` передатчика на «верх»).
    if let Some(l) = level(host)
        && let Some(s) = host.block_state_id(&crate::plotsrv::with_prop(&transport::state_at(host, l, pos), "facing", "up"))
    {
        let scene = mod_api::Scene::new(vec![mod_api::SceneBlock::new([0, 0, 0], s, None)]);
        let view = mod_api::SceneView::new([0.5, 0.5, 0.5], 63.0, 22.0, 40.0);
        let (cx, cy) = (x + W + 4.0, y + H + 4.0);
        let _ = draw.draw_scene([cx - 40.0, cy - 60.0, cx + 40.0, cy + 20.0], &scene, view);
    }
    if !tip.is_empty() {
        let _ = draw.gui_tooltip(&tip, m);
    }
}

pub(crate) fn mouse(host: &dyn ClientHost, m: [f32; 2], button: i32, released: bool) -> bool {
    if !ours(host) {
        return false;
    }
    client(|c| {
        if let Some(s) = c.screen.as_mut() {
            s.down = !released && button == 0;
        }
    });
    if released {
        return true;
    }
    let Some([x, y]) = client(|c| c.screen.as_ref().map(|s| s.origin)) else { return true };
    // Поля ввода.
    client(|c| {
        let Some(s) = c.screen.as_mut() else { return };
        for (row, list) in s.widgets.iter_mut().enumerate() {
            let base = y + if row == 0 { 51.0 } else { 72.0 };
            for w in list.iter_mut() {
                if let Widget::Text { x: wx, w: ww, field, .. } = w {
                    let inside = over(m, x + 60.0 + *wx + 5.0, base, *ww - 9.0, 9.0);
                    if button == 0 || !inside {
                        field.click(inside, 0, m[0] - (x + 60.0 + *wx + 5.0), host);
                    }
                }
            }
        }
    });
    if button == 0 && over(m, x + W - 33.0, y + H - 24.0, 18.0, 18.0) {
        let s = mod_api::SoundPlay::ui("minecraft:ui.button.click").with_volume(0.25).with_pitch(1.0);
        let _ = host.play_local_sound(&s, 0);
        closing(host);
    }
    true
}

fn shift(host: &dyn ClientHost) -> bool {
    host.is_key_down("key.keyboard.left.shift") || host.is_key_down("key.keyboard.right.shift")
}

/// `ScrollInput.mouseScrolled`: (новое состояние, звук).
fn scroll_state(state: i32, min: i32, max: i32, dy: f64, inverted: bool, shift: bool) -> i32 {
    let dy = if inverted { -dy } else { dy };
    let step = if shift { 5 } else { 1 };
    let mut s = state + dy.signum() as i32 * step;
    if shift {
        s -= s % 5;
    }
    if s >= max {
        s = max - 1;
    }
    if s < min {
        s = min;
    }
    s
}

pub(crate) fn scroll(host: &dyn ClientHost, m: [f32; 2], dy: f64) -> bool {
    if !ours(host) {
        return false;
    }
    if dy == 0.0 {
        return true;
    }
    let sh = shift(host);
    let mut rebuild = false;
    let played = client(|c| {
        let s = c.screen.as_mut()?;
        let [x, y] = s.origin;
        let mut pitch = None;
        if s.sources.len() > 1 && over(m, x + 61.0, y + 26.0, 135.0, 16.0) {
            let n = scroll_state(s.src_state, 0, s.sources.len() as i32, dy, true, sh);
            if n != s.src_state {
                s.src_state = n;
                pitch = Some(1.5 + 0.1 * n as f32 / s.sources.len() as f32);
                rebuild = true;
            }
        } else if s.target.is_some() && s.rows > 1 && over(m, x + 61.0, y + 105.0, 135.0, 16.0) {
            let n = scroll_state(s.line_state, 0, s.rows, dy, true, sh);
            if n != s.line_state {
                s.line_state = n;
                pitch = Some(1.5 + 0.1 * n as f32 / s.rows as f32);
            }
        } else {
            for (row, list) in s.widgets.iter_mut().enumerate() {
                let base = y + if row == 0 { 51.0 } else { 72.0 };
                for w in list.iter_mut() {
                    if let Widget::Number { x:wx,w:ww,state,step,max,.. } = w
                        && over(m,x+60.+*wx,base-4.,*ww,18.)
                    {
                        let step=if sh{*step}else{1};
                        let mut n=*state+dy.signum() as i32*step;
                        if sh{n-=n%step;}
                        let n=n.clamp(0,*max-1);
                        if n!=*state {
                            *state=n;
                            pitch=Some(1.5+0.1*n as f32 / *max as f32);
                        }
                    }
                    if let Widget::Select { x: wx, w: ww, options, state, .. } = w
                        && over(m, x + 60.0 + *wx, base - 4.0, *ww, 18.0)
                    {
                        let n = scroll_state(*state, 0, options.len() as i32, dy, true, sh);
                        if n != *state {
                            *state = n;
                            pitch = Some(1.5 + 0.1 * n as f32 / options.len() as f32);
                        }
                    }
                }
            }
        }
        let p = pitch?;
        if s.sound_played {
            return None;
        }
        s.sound_played = true;
        Some(p)
    });
    if rebuild {
        // `calling(initGathererSourceSubOptions)`: виджеты нового источника из данных блока.
        let pos = client(|c| c.screen.as_ref().map(|s| s.pos));
        if let (Some(pos), Some(l)) = (pos, level(host)) {
            let data = host.block_entity(l, pos.to_array()).and_then(|b| b.data(host)).unwrap_or_default();
            let cfg = match data.get(&"Source".into()) {
                Some(Tag::Compound(c)) => c.clone(),
                _ => Compound::new(),
            };
            client(|c| {
                if let Some(s) = c.screen.as_mut() {
                    sub_options(host, s, &cfg);
                }
            });
        }
    }
    if let Some(p) = played {
        let s = mod_api::SoundPlay::ui("create:scroll_value").with_volume(0.25).with_pitch(p);
        let _ = host.play_local_sound(&s, 0);
    }
    true
}

pub(crate) fn key(host: &dyn ClientHost, k: &str, mods: u32) -> bool {
    if !ours(host) {
        return false;
    }
    let taken = client(|c| {
        c.screen.as_mut().is_some_and(|s| s.widgets.iter_mut().flatten().any(|w| match w { Widget::Text { field, .. } if field.focused => field.key(host, k, mods), _ => false }))
    });
    if taken {
        return true;
    }
    if k == "key.keyboard.escape" {
        return false;
    }
    if k == "key.keyboard.e" {
        closing(host);
    }
    true
}

pub(crate) fn char_typed(host: &dyn ClientHost, ch: char) -> bool {
    if !ours(host) {
        return false;
    }
    client(|c| c.screen.as_mut().is_some_and(|s| s.widgets.iter_mut().flatten().any(|w| match w { Widget::Text { field, .. } if field.focused => field.typed(ch), _ => false })))
}

/// `ClickToLinkBlockItem.clientTick`: рамка выбранной цели (0xFFCB74).
pub(crate) fn draw_world(host: &dyn ClientHost, out: &mut Vec<mod_api::WorldLine>) {
    let Some(p) = host.local_player() else { return };
    let Some(stack) = mod_api::LivingRef::new(p.entity()).hand_item(host, mod_api::Hand::Main) else { return };
    if stack.item().id(host) != LINK {
        return;
    }
    let Some((pos, _)) = link_data(&stack) else { return };
    let Some(l) = level(host) else { return };
    let (lo, hi) = selection_bounds(host, l, pos);
    for (a, b) in crate::chainconv::box_edges(lo, hi) {
        out.push(mod_api::WorldLine::new(a.to_array(), b.to_array(), 0xFF_FFCB74, 1.0, mod_api::WorldDepth::Tested));
    }
}

/// `getSelectionBounds`: табло — целиком, остальное — по форме блока.
fn selection_bounds(host: &dyn ClientHost, l: LevelRef, pos: IVec3) -> (DVec3, DVec3) {
    let s = transport::state_at(host, l, pos);
    let dim = l.dimension().id(host).unwrap_or_default();
    if kinetics::block_of(&s) == flapdisplay::BOARD
        && let Some(c) = flapdisplay::controller_of(host, &dim, l, pos)
        && let Some(b) = flapdisplay::board_at(host, &dim, l, c)
    {
        let cs = transport::state_at(host, l, c);
        let f = transport::facing_vec(&cs).unwrap_or(IVec3::Z);
        let normal = IVec3::new(f.z, 0, -f.x);
        let (lo0, hi0) = shape_bounds(host, c);
        let ext = DVec3::new((normal.x * (b.x - 1)) as f64, (1 - b.y) as f64, (normal.z * (b.x - 1)) as f64);
        return (lo0.min(lo0 + ext), hi0.max(hi0 + ext));
    }
    shape_bounds(host, pos)
}

fn shape_bounds(host: &dyn ClientHost, pos: IVec3) -> (DVec3, DVec3) {
    let boxes = host.block_collision(pos.to_array());
    let o = pos.as_dvec3();
    if boxes.is_empty() {
        // Формы обводки у хоста нет, только столкновений: у блока без них (табличка) — клетка.
        return (o, o + DVec3::ONE);
    }
    let mut lo = DVec3::splat(f64::MAX);
    let mut hi = DVec3::splat(f64::MIN);
    for b in &boxes {
        lo = lo.min(DVec3::new(b[0], b[1], b[2]));
        hi = hi.max(DVec3::new(b[3], b[4], b[5]));
    }
    (o + lo, o + hi)
}

pub(crate) fn register(r: &mut dyn Registrar) {
    let ty = r.block_entity_type("create:display_link").blocks(&[LINK]).build();
    if let Err(e) = r.block_entity_part(&ty, Link) {
        eprintln!("physblock: передатчик информации не подключён: {e:?}");
    }
    let k = r.item_key(LINK);
    r.item_part(k, LinkItem);
}

#[cfg(test)]
mod train_source_ids {
    use super::*;
    #[test]
    fn train_sources_accept_original_and_legacy_ids_but_write_canonical_names() {
        for (source,canonical,old) in [
            (Src::TrainStatus,"create:train_status","create:track_station_source_train_status"),
            (Src::StationSummary,"create:station_summary","create:track_station_source_station_summary"),
            (Src::ObservedTrain,"create:observed_train_name","create:track_observer_source_observed_train_name"),
        ] {
            assert_eq!(Src::from_id(canonical),Some(source));
            assert_eq!(Src::from_id(old),Some(source));
            assert_eq!(source.id(),canonical);
        }
        assert!(!Src::TrainStatus.labeling(None));
        assert!(Src::ObservedTrain.labeling(None));
    }
}
