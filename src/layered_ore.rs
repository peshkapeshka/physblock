//! Слоистые залежи Create (`create:layered_ore`): тип фичи генерации мира.
//!
//! Перенесено из Create 6.0.10 (MIT): `infrastructure/worldgen/LayeredOreFeature`,
//! `LayeredOreConfiguration`, `LayerPattern` (`rollNext`, `Layer.rollBlock`). Данные фич —
//! `data/create/worldgen/feature/striated_ores_{overworld,nether}.json` из сгенерированных
//! ресурсов Create, без обёртки `config` (в 26.3 конфиг фичи плоский).
//!
//! Шум Simplex написан заново по общедоступному описанию алгоритма (Stefan Gustavson,
//! «Simplex noise demystified», общественное достояние) с тем же порядком розыгрыша
//! перестановки, что и у игры, чтобы рисунок слоёв зависел от зерна так же.
//!
//! Чего нет в API Horizon и как обойдено:
//! * у `FeatureContext` нет поиска блока по id и ключа тега по имени: оба словаря
//!   заполняются в `server_about_to_start` (до создания уровней) из хоста;
//! * запись без обновлений (`BulkSectionAccess`) недоступна — блоки ставятся с
//!   `NEIGHBORS | CLIENTS`, как пишет ванильная фича.

use crate::cfg;
use mod_api::feature::{FeatureContext, FeatureError, FeatureType, RandomSource};
use mod_api::{
    BlockKey, BlockState, BlockUpdateFlags, DatapackEntry, DatapackField, DatapackFieldKind,
    DatapackValue, HeightmapType, Identifier, Registrar, ServerHost, TagKey,
};
use std::collections::HashMap;
use std::sync::RwLock;

const MAX_LAYER_DISPLACEMENT: f32 = 1.75;
const LAYER_NOISE_FREQUENCY: f32 = 0.125;
const MAX_RADIAL_THRESHOLD_REDUCTION: f32 = 0.25;
const RADIAL_NOISE_FREQUENCY: f32 = 0.125;

/// Теги, которые называют штатные данные Create (`TagMatchTest` в `LayerPattern.Layer.Builder`).
const KNOWN_TAGS: [&str; 3] = [
    "minecraft:stone_ore_replaceables",
    "minecraft:deepslate_ore_replaceables",
    "minecraft:base_stone_nether",
];

#[derive(Default)]
struct Lookup {
    blocks: HashMap<String, BlockKey>,
    tags: HashMap<String, TagKey>,
}

static LOOKUP: RwLock<Option<Lookup>> = RwLock::new(None);

pub(crate) fn register(r: &mut dyn Registrar) {
    r.register_feature_type("create:layered_ore", config_schema(), LayeredOre);
    r.register_placement_modifier_type("create:config_filter", Vec::new(), ConfigFilter);
}

/// `ConfigPlacementFilter`: `disableWorldGen` общих настроек.
struct ConfigFilter;

impl mod_api::PlacementModifierType for ConfigFilter {
    fn positions(&self, _: &mut dyn mod_api::PlacementModifierContext, origin: [i32; 3]) -> Result<Vec<[i32; 3]>, FeatureError> {
        Ok(if cfg::DISABLE_WORLD_GEN.get() { Vec::new() } else { vec![origin] })
    }
}

/// Словари id → ключ для рабочих потоков генерации. Зовётся из `server_about_to_start`.
pub(crate) fn server_about_to_start(host: &mut dyn ServerHost) {
    let mut lookup = Lookup::default();
    for key in host.block_keys() {
        lookup.blocks.insert(key.id(&*host), key);
    }
    for tag in KNOWN_TAGS {
        if let Ok(id) = Identifier::parse(tag) {
            if let Some(key) = host.tags().key(&id) {
                lookup.tags.insert(tag.to_owned(), key);
            }
        }
    }
    if let Ok(mut slot) = LOOKUP.write() {
        *slot = Some(lookup);
    }
}

fn int(min: i64, max: i64) -> DatapackFieldKind {
    DatapackFieldKind::Int { min, max }
}

fn object(fields: Vec<DatapackField>) -> DatapackFieldKind {
    DatapackFieldKind::Object { fields, max_len: 1 << 20 }
}

fn list(element: DatapackFieldKind, max_len: u32) -> DatapackFieldKind {
    DatapackFieldKind::List { element: Box::new(element), max_len }
}

/// Схема `LayeredOreConfiguration.CODEC`: `layer_patterns` — список `LayerPattern` (список
/// `Layer`), у слоя `targets` — список вариантов, вариант — список `TargetBlockState`.
fn config_schema() -> Vec<DatapackField> {
    let state = object(vec![
        DatapackField::required("Name", DatapackFieldKind::Identifier),
        DatapackField::with_default(
            "Properties",
            object(vec![DatapackField::with_default(
                "axis",
                DatapackFieldKind::Text { max_len: 16 },
                DatapackValue::Text(String::new()),
            )]),
            DatapackValue::Object(vec![("axis".into(), DatapackValue::Text(String::new()))]),
        ),
    ]);
    let target = object(vec![
        DatapackField::required("predicate_type", DatapackFieldKind::Identifier),
        DatapackField::with_default(
            "tag",
            DatapackFieldKind::Identifier,
            DatapackValue::Text(String::new()),
        ),
        DatapackField::with_default(
            "block",
            DatapackFieldKind::Identifier,
            DatapackValue::Text(String::new()),
        ),
    ]);
    let target_state = object(vec![
        DatapackField::required("state", state),
        DatapackField::required("target", target),
    ]);
    let layer = object(vec![
        DatapackField::required("targets", list(list(target_state, 64), 64)),
        DatapackField::required("min_size", int(0, i32::MAX as i64)),
        DatapackField::required("max_size", int(0, i32::MAX as i64)),
        DatapackField::required("weight", int(0, i32::MAX as i64)),
    ]);
    vec![
        DatapackField::required("layer_patterns", list(list(layer, 64), 64)),
        DatapackField::required("size", int(0, 64)),
        DatapackField::required(
            "discard_chance_on_air_exposure",
            DatapackFieldKind::Float { min: 0.0, max: 1.0 },
        ),
    ]
}

// ---------- разобранный конфиг ----------

enum RuleTest {
    Tag(String),
    Block(String),
    Always,
}

struct Target {
    test: RuleTest,
    state: Option<BlockState>,
}

struct Layer {
    targets: Vec<Vec<Target>>,
    min_size: i32,
    max_size: i32,
    weight: i32,
}

fn field<'a>(v: &'a DatapackValue, name: &str) -> Option<&'a DatapackValue> {
    match v {
        DatapackValue::Object(fields) => fields.iter().find(|(n, _)| n == name).map(|(_, v)| v),
        _ => None,
    }
}

fn as_list(v: Option<&DatapackValue>) -> &[DatapackValue] {
    match v {
        Some(DatapackValue::List(items)) => items,
        _ => &[],
    }
}

fn as_text(v: Option<&DatapackValue>) -> &str {
    match v {
        Some(DatapackValue::Text(t)) => t,
        _ => "",
    }
}

fn as_int(v: Option<&DatapackValue>) -> i64 {
    match v {
        Some(DatapackValue::Int(i)) => *i,
        _ => 0,
    }
}

fn entry_int(e: &DatapackEntry, name: &str) -> i64 {
    as_int(e.get(name))
}

fn entry_float(e: &DatapackEntry, name: &str) -> f64 {
    match e.get(name) {
        Some(DatapackValue::Float(f)) => *f,
        Some(DatapackValue::Int(i)) => *i as f64,
        _ => 0.0,
    }
}

fn resolve_state(ctx: &dyn FeatureContext, lookup: &Lookup, v: &DatapackValue) -> Option<BlockState> {
    let name = as_text(field(v, "Name"));
    let key = *lookup.blocks.get(name)?;
    let axis = as_text(field(v, "Properties").and_then(|p| field(p, "axis")));
    Some(if axis.is_empty() { ctx.state(key) } else { ctx.state_with(key, &[("axis", axis)]) })
}

fn resolve_target(ctx: &dyn FeatureContext, lookup: &Lookup, v: &DatapackValue) -> Target {
    let target = field(v, "target");
    let kind = as_text(target.and_then(|t| field(t, "predicate_type")));
    let test = match kind {
        "minecraft:tag_match" => RuleTest::Tag(as_text(target.and_then(|t| field(t, "tag"))).to_owned()),
        "minecraft:block_match" => {
            RuleTest::Block(as_text(target.and_then(|t| field(t, "block"))).to_owned())
        }
        _ => RuleTest::Always,
    };
    Target { test, state: field(v, "state").and_then(|s| resolve_state(ctx, lookup, s)) }
}

fn resolve_pattern(ctx: &dyn FeatureContext, lookup: &Lookup, v: &DatapackValue) -> Vec<Layer> {
    as_list(Some(v))
        .iter()
        .map(|layer| Layer {
            targets: as_list(field(layer, "targets"))
                .iter()
                .map(|group| as_list(Some(group)).iter().map(|t| resolve_target(ctx, lookup, t)).collect())
                .collect(),
            min_size: as_int(field(layer, "min_size")) as i32,
            max_size: as_int(field(layer, "max_size")) as i32,
            weight: as_int(field(layer, "weight")) as i32,
        })
        .collect()
}

/// `LayerPattern.rollNext`: взвешенный выбор слоя, не равного предыдущему.
fn roll_next(layers: &[Layer], previous: Option<usize>, random: &mut dyn RandomSource) -> Option<usize> {
    let total: i32 = layers.iter().enumerate().filter(|(i, _)| Some(*i) != previous).map(|(_, l)| l.weight).sum();
    let mut rolled = random.next_int_bound(total);
    for (i, layer) in layers.iter().enumerate() {
        if Some(i) == previous {
            continue;
        }
        rolled -= layer.weight;
        if rolled < 0 {
            return Some(i);
        }
    }
    None
}

/// `Mth.randomBetween`.
fn random_between(random: &mut dyn RandomSource, min: f32, max: f32) -> f32 {
    random.next_float() * (max - min) + min
}

// ---------- шум Simplex ----------

const GRADIENT: [[i32; 3]; 16] = [
    [1, 1, 0], [-1, 1, 0], [1, -1, 0], [-1, -1, 0],
    [1, 0, 1], [-1, 0, 1], [1, 0, -1], [-1, 0, -1],
    [0, 1, 1], [0, -1, 1], [0, 1, -1], [0, -1, -1],
    [1, 1, 0], [0, -1, 1], [-1, 1, 0], [0, -1, -1],
];

struct Simplex {
    p: [i32; 512],
}

impl Simplex {
    fn new(random: &mut dyn RandomSource) -> Self {
        // Смещения игра тоже разыгрывает (три `nextDouble`), хотя трёхмерный шум их не использует.
        for _ in 0..3 {
            random.next_double();
        }
        let mut p = [0i32; 512];
        for (i, v) in p.iter_mut().take(256).enumerate() {
            *v = i as i32;
        }
        for i in 0..256 {
            let j = random.next_int_bound(256 - i as i32) as usize;
            p.swap(i, i + j);
        }
        Self { p }
    }

    fn perm(&self, i: i32) -> i32 {
        self.p[(i & 255) as usize]
    }

    fn corner(gi: usize, x: f64, y: f64, z: f64, offset: f64) -> f64 {
        let t = offset - x * x - y * y - z * z;
        if t < 0.0 {
            return 0.0;
        }
        let t = t * t;
        let g = GRADIENT[gi];
        t * t * (g[0] as f64 * x + g[1] as f64 * y + g[2] as f64 * z)
    }

    fn value(&self, x: f64, y: f64, z: f64) -> f64 {
        const F3: f64 = 1.0 / 3.0;
        const G3: f64 = 1.0 / 6.0;
        let s = (x + y + z) * F3;
        let i = (x + s).floor() as i32;
        let j = (y + s).floor() as i32;
        let k = (z + s).floor() as i32;
        let t = (i + j + k) as f64 * G3;
        let x0 = x - (i as f64 - t);
        let y0 = y - (j as f64 - t);
        let z0 = z - (k as f64 - t);
        let (i1, j1, k1, i2, j2, k2) = if x0 >= y0 {
            if y0 >= z0 {
                (1, 0, 0, 1, 1, 0)
            } else if x0 >= z0 {
                (1, 0, 0, 1, 0, 1)
            } else {
                (0, 0, 1, 1, 0, 1)
            }
        } else if y0 < z0 {
            (0, 0, 1, 0, 1, 1)
        } else if x0 < z0 {
            (0, 1, 0, 0, 1, 1)
        } else {
            (0, 1, 0, 1, 1, 0)
        };
        let x1 = x0 - i1 as f64 + G3;
        let y1 = y0 - j1 as f64 + G3;
        let z1 = z0 - k1 as f64 + G3;
        let x2 = x0 - i2 as f64 + 2.0 * G3;
        let y2 = y0 - j2 as f64 + 2.0 * G3;
        let z2 = z0 - k2 as f64 + 2.0 * G3;
        let x3 = x0 - 1.0 + 3.0 * G3;
        let y3 = y0 - 1.0 + 3.0 * G3;
        let z3 = z0 - 1.0 + 3.0 * G3;
        let ii = i & 255;
        let jj = j & 255;
        let kk = k & 255;
        let g0 = (self.perm(ii + self.perm(jj + self.perm(kk))) % 12) as usize;
        let g1 = (self.perm(ii + i1 + self.perm(jj + j1 + self.perm(kk + k1))) % 12) as usize;
        let g2 = (self.perm(ii + i2 + self.perm(jj + j2 + self.perm(kk + k2))) % 12) as usize;
        let g3 = (self.perm(ii + 1 + self.perm(jj + 1 + self.perm(kk + 1))) % 12) as usize;
        let n = Self::corner(g0, x0, y0, z0, 0.6)
            + Self::corner(g1, x1, y1, z1, 0.6)
            + Self::corner(g2, x2, y2, z2, 0.6)
            + Self::corner(g3, x3, y3, z3, 0.6);
        32.0 * n
    }
}

// ---------- сама фича ----------

struct LayeredOre;

struct Resolved {
    layer: usize,
    radial_threshold_multiplier: f32,
    ramp_start_value: f32,
}

#[derive(Debug)]
struct NoLookup;
impl std::fmt::Display for NoLookup {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("create:layered_ore: block ids are not resolved yet")
    }
}
impl std::error::Error for NoLookup {}

fn matches(ctx: &mut dyn FeatureContext, lookup: &Lookup, test: &RuleTest, pos: [i32; 3], here: BlockState) -> bool {
    match test {
        RuleTest::Always => true,
        RuleTest::Block(id) => lookup.blocks.get(id).is_some_and(|k| here.block() == *k),
        RuleTest::Tag(tag) => {
            if let Some(answer) = lookup.tags.get(tag).and_then(|key| ctx.block_in_tag(pos, *key)) {
                return answer;
            }
            // Рабочий поток генерации может не знать тегов (`block_in_tag` → None): тогда —
            // ванильный состав тегов, которые называют данные Create.
            let Ok(name) = ctx.metadata().name(here.block()) else { return false };
            vanilla_members(tag).contains(&name)
        }
    }
}

/// Ванильный состав тегов `stone_ore_replaceables`, `deepslate_ore_replaceables`,
/// `base_stone_nether` (26.3).
fn vanilla_members(tag: &str) -> &'static [&'static str] {
    match tag {
        "minecraft:stone_ore_replaceables" => &["minecraft:stone", "minecraft:granite", "minecraft:diorite", "minecraft:andesite"],
        "minecraft:deepslate_ore_replaceables" => &["minecraft:deepslate", "minecraft:tuff"],
        "minecraft:base_stone_nether" => &["minecraft:netherrack", "minecraft:basalt", "minecraft:blackstone"],
        _ => &[],
    }
}

fn adjacent_to_air(ctx: &mut dyn FeatureContext, [x, y, z]: [i32; 3]) -> bool {
    for d in [[0, -1, 0], [0, 1, 0], [0, 0, -1], [0, 0, 1], [-1, 0, 0], [1, 0, 0]] {
        if let Some(s) = ctx.block([x + d[0], y + d[1], z + d[2]]) {
            if ctx.is_air(s) {
                return true;
            }
        }
    }
    false
}

impl FeatureType for LayeredOre {
    fn place(&self, ctx: &mut dyn FeatureContext, origin: [i32; 3]) -> Result<bool, FeatureError> {
        let guard = LOOKUP.read().map_err(|_| FeatureError::new(NoLookup))?;
        let Some(lookup) = guard.as_ref() else { return Err(FeatureError::new(NoLookup)) };

        let config = ctx.config().clone();
        let patterns = as_list(config.get("layer_patterns"));
        if patterns.is_empty() {
            return Ok(false);
        }
        let config_size = entry_int(&config, "size") as i32;
        let discard = entry_float(&config, "discard_chance_on_air_exposure") as f32;

        let pick = ctx.random().next_int_bound(patterns.len() as i32) as usize;
        let layers = resolve_pattern(ctx, lookup, &patterns[pick]);
        if layers.is_empty() || layers.iter().map(|l| l.weight).sum::<i32>() <= 0 {
            return Ok(false);
        }

        let mut placed = 0;
        let size = config_size + 1;
        let radius = config_size as f32 * 0.5;
        let radius_bound = radius.ceil() as i32 - 1;
        let [x0, y0, z0] = origin;

        let floor = ctx.height(HeightmapType::OceanFloorWg, x0, z0);
        if floor.is_some_and(|h| y0 >= h) {
            return Ok(false);
        }

        let mut temp: Vec<(usize, f32)> = Vec::new();
        let mut total = 0.0f32;
        let mut current = None;
        while total < size as f32 {
            let Some(next) = roll_next(&layers, current, ctx.random()) else { break };
            let l = &layers[next];
            let layer_size = random_between(ctx.random(), l.min_size as f32, l.max_size as f32);
            temp.push((next, layer_size));
            total += layer_size;
            current = Some(next);
        }
        if temp.is_empty() {
            return Ok(false);
        }

        let mut resolved: Vec<Resolved> = Vec::with_capacity(temp.len());
        let mut cumulative = -(total - size as f32) * ctx.random().next_float();
        for (layer, layer_size) in temp {
            let ramp_start_value = if resolved.is_empty() {
                f32::NEG_INFINITY
            } else {
                cumulative * (2.0 / size as f32) - 1.0
            };
            cumulative += layer_size;
            if cumulative < 0.0 {
                continue;
            }
            let radial_threshold_multiplier = random_between(ctx.random(), 0.5, 1.0);
            resolved.push(Resolved { layer, radial_threshold_multiplier, ramp_start_value });
        }
        if resolved.is_empty() {
            return Ok(false);
        }

        // Направление наслоения: чаще горизонтальное.
        let gy = random_between(ctx.random(), -1.0, 1.0).cbrt();
        let xz_rescale = (1.0 - gy * gy).sqrt();
        let theta = ctx.random().next_float() * std::f32::consts::TAU;
        let gx = theta.cos() * xz_rescale;
        let gz = theta.sin() * xz_rescale;

        let displacement = Simplex::new(ctx.random());
        let radius_noise = Simplex::new(ctx.random());
        let (min_y, max_y) = (ctx.min_y(), ctx.max_y());
        let flags = BlockUpdateFlags::NEIGHBORS | BlockUpdateFlags::CLIENTS;

        for dz_block in -radius_bound..=radius_bound {
            let dz = dz_block as f32 * (1.0 / radius);
            if dz * dz > 1.0 {
                continue;
            }
            for dx_block in -radius_bound..=radius_bound {
                let dx = dx_block as f32 * (1.0 / radius);
                if dz * dz + dx * dx > 1.0 {
                    continue;
                }
                for dy_block in -radius_bound..=radius_bound {
                    let dy = dy_block as f32 * (1.0 / radius);
                    let distance_sq = dz * dz + dx * dx + dy * dy;
                    if distance_sq > 1.0 {
                        continue;
                    }
                    let y = y0 + dy_block;
                    if min_y.is_some_and(|m| y < m) || max_y.is_some_and(|m| y > m) {
                        continue;
                    }
                    let (x, z) = (x0 + dx_block, z0 + dz_block);

                    let f = LAYER_NOISE_FREQUENCY as f64;
                    let ramp = gx * dx + gy * dy + gz * dz
                        + (displacement.value(x as f64 * f, y as f64 * f, z as f64 * f)
                            * (MAX_LAYER_DISPLACEMENT / size as f32) as f64) as f32;

                    // `Collections.binarySearch` + `-2 - index`: последний слой с началом ≤ ramp.
                    let index = resolved.partition_point(|r| r.ramp_start_value <= ramp).saturating_sub(1);
                    let entry = &resolved[index];
                    if distance_sq > entry.radial_threshold_multiplier {
                        continue;
                    }
                    let rf = RADIAL_NOISE_FREQUENCY as f64;
                    let noise = radius_noise.value(x as f64 * rf, y as f64 * rf, z as f64 * rf) as f32;
                    // `Mth.map(noise, -1, 1, 1 - MAX_REDUCTION, 1)`.
                    let threshold = (1.0 - MAX_RADIAL_THRESHOLD_REDUCTION)
                        + (noise + 1.0) / 2.0 * MAX_RADIAL_THRESHOLD_REDUCTION;
                    if distance_sq > entry.radial_threshold_multiplier * threshold {
                        continue;
                    }

                    let layer = &layers[entry.layer];
                    let group = if layer.targets.len() == 1 {
                        0
                    } else {
                        ctx.random().next_int_bound(layer.targets.len() as i32) as usize
                    };
                    let Some(targets) = layer.targets.get(group) else { continue };

                    let pos = [x, y, z];
                    if !ctx.ensure_can_write(pos) {
                        continue;
                    }
                    let Some(here) = ctx.block(pos) else { continue };

                    for target in targets {
                        if !matches(ctx, lookup, &target.test, pos, here) {
                            continue;
                        }
                        // `shouldSkipAirCheck`: при шансе 0 проверка воздуха пропускается без розыгрыша.
                        let skip_air = if discard <= 0.0 {
                            true
                        } else if discard >= 1.0 {
                            false
                        } else {
                            ctx.random().next_float() >= discard
                        };
                        if !skip_air && adjacent_to_air(ctx, pos) {
                            continue;
                        }
                        let Some(state) = target.state else { continue };
                        if ctx.is_air(state) {
                            continue;
                        }
                        if ctx.set_block(pos, state, flags) {
                            placed += 1;
                        }
                        break;
                    }
                }
            }
        }
        Ok(placed > 0)
    }
}
