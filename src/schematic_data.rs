//! Create 6.0.10 (MIT): what a schematic keeps besides the blocks: the settings of a block
//! (BlockHelper.prepareBlockEntityData, `writeSafe`), the glue (SuperGlueEntity, HoneyGlueEntity,
//! SchematicAndQuillItem.clampGlueBoxes) and what each block costs (ItemRequirement).
//! Files of the original mods name some settings differently: `native` and `original` translate.
use crate::kinetics::{Belt, Part, Slope, block_of, prop};
use crate::api::schematics as api;
use crate::{create::GlueBox, schematic_io as io, schematics::Placement};
use mod_api::{Compound, Host, Tag};
use rapier3d_f64::glamx::IVec3;

const COPYCAT: &str = "PbCopycatMaterial";
const BRACKET: &str = "PbBracket";
const FREQ: &str = "PbFreq";
const TIRE: &str = "PbTire";
const STRENGTH: &str = "PbStrength";
const ARM: &str = "PbArm";
/// The same targets as a player's game knows them, where the quill saves.
const ARM_SHOW: &str = "PbArmShow";
const BELT: &str = crate::beltcase::KEY;
const GLUES: [(&str, bool); 2] = [("create:super_glue", false), ("simulated:honey_glue", true)];

fn get<'a>(c: &'a Compound, k: &str) -> Option<&'a Tag> {
    c.get(&k.into())
}
fn text(s: &str) -> Tag {
    Tag::String(s.into())
}
fn string(c: &Compound, k: &str) -> Option<String> {
    io::string(get(c, k)).filter(|s| !s.is_empty())
}
fn part<'a>(c: &'a Compound, k: &str) -> Option<&'a Compound> {
    match get(c, k)? {
        Tag::Compound(c) => Some(c),
        _ => None,
    }
}
fn compound<const N: usize>(rows: [(&str, Tag); N]) -> Tag {
    Tag::Compound(Compound::from_iter(rows.map(|(k, v)| (k.into(), v))))
}
use crate::copycats::is_copycat;
/// A slot of a filter as `filters::slot_save` keeps it.
fn slot(c: Option<&Compound>) -> Tag {
    Tag::List(c.filter(|c| string(c, "id").is_some()).cloned().map(Tag::Compound).into_iter().collect())
}

/// The data of the original block entity under the names our blocks read.
pub(crate) fn native(id: &str, mut c: Compound) -> Compound {
    if c.keys().any(|k| k.to_string_lossy().starts_with("Pb")) {
        return c;
    }
    let mut put = |c: &mut Compound, k: &str, v: Tag| {
        c.insert(k.into(), v);
    };
    if is_copycat(id) {
        if let Some(s) = get(&c, "Material").and_then(io::state) {
            put(&mut c, COPYCAT, text(&s));
        }
    }
    if let Some(s) = get(&c, "Bracket").and_then(io::state) {
        put(&mut c, BRACKET, text(&s));
    }
    if get(&c, "FrequencyFirst").is_some() || get(&c, "FrequencyLast").is_some() {
        let one = |k: &str| {
            let Some(s) = part(&c, k) else { return compound([("Item", text(""))]) };
            compound([("Item", text(&string(s, "id").unwrap_or_default())), ("Sample", Tag::Compound(s.clone()))])
        };
        let l = Tag::List([one("FrequencyFirst"), one("FrequencyLast")].into_iter().collect());
        put(&mut c, FREQ, l);
    }
    if id == "offroad:wheel_mount" {
        if let Some(s) = part(&c, "CurrentStack").and_then(|s| string(s, "id")) {
            put(&mut c, TIRE, text(&s));
        }
        if let Some(n) = io::int(get(&c, "ScrollValue")) {
            put(&mut c, STRENGTH, Tag::Int(n));
        }
    }
    let filter = part(&c, "Filter").cloned();
    let count = [("FilterAmount", io::int(get(&c, "FilterAmount"))), ("UpTo", match get(&c, "UpTo") {
        Some(Tag::Byte(b)) => Some(*b as i32),
        _ => None,
    })];
    let own = |item: &str| {
        let mut o = Compound::new();
        o.insert(item.into(), slot(filter.as_ref()));
        for (k, v) in &count {
            if let Some(v) = v {
                o.insert((*k).into(), Tag::Int(*v));
            }
        }
        o
    };
    match id {
        "create:brass_funnel" | "create:brass_belt_funnel" => {
            let mut o = own("FilterItem");
            let id = filter.as_ref().and_then(|f| string(f, "id")).unwrap_or_default();
            o.insert("Filter".into(), text(&id));
            put(&mut c, "PbFunnel", Tag::Compound(o));
        }
        "create:smart_chute" => put(&mut c, "PbSmartChute", Tag::Compound(own("Filter"))),
        "create:mechanical_saw" => put(&mut c, "PbSaw", Tag::Compound(own("FilterItem"))),
        "create:basin" => put(&mut c, "PbBasin", Tag::Compound(own("FilterItem"))),
        "create:deployer" => {
            let mut o = own("FilterItem");
            o.insert("Mode".into(), Tag::Int((string(&c, "Mode").as_deref() == Some("PUNCH")) as i32));
            put(&mut c, "PbDeployer", Tag::Compound(o));
        }
        "create:belt" => {
            if let Some(s) = string(&c, "Casing") {
                put(&mut c, BELT, compound([("Casing", text(&s))]));
            }
        }
        "create:mechanical_arm" => {
            if let Some(Tag::List(l)) = get(&c, "InteractionPoints") {
                let points = l.iter().filter_map(|t| {
                    let take = io::string(t.get("Mode")).as_deref() == Some("TAKE");
                    Some(arm_point(io::xyz(t.get("Pos")?)?, take))
                });
                let points = Tag::List(points.collect());
                put(&mut c, ARM, compound([("Points", points)]));
            }
        }
        "create:sequenced_gearshift" => {
            if let Some(l) = get(&c, "Instructions").cloned() {
                put(&mut c, "PbSequencer", compound([("Instructions", l)]));
            }
        }
        _ => {}
    }
    c.remove(&"Filter".into());
    c
}

/// A target of a mechanical arm, counted from the arm.
fn arm_point([x, y, z]: [i32; 3], take: bool) -> Tag {
    compound([("X", Tag::Int(x)), ("Y", Tag::Int(y)), ("Z", Tag::Int(z)), ("Take", Tag::Int(take as i32))])
}
/// `ArmBlockEntity.transform`: the targets turn with the plan.
pub(crate) fn turned(mut c: Compound, p: Placement) -> Compound {
    let at = Placement { anchor: [0; 3], ..p };
    let Some(Tag::Compound(arm)) = c.get_mut(&ARM.into()) else { return c };
    if let Some(Tag::List(l)) = get(arm, "Points") {
        let points = l.iter().filter_map(|t| {
            let n = |k| io::int(t.get(k));
            Some(arm_point(crate::schematics::transform(at, [n("X")?, n("Y")?, n("Z")?])?, n("Take")? == 1))
        });
        let points = Tag::List(points.collect());
        arm.insert("Points".into(), points);
    }
    c
}

/// Modes that are a property of our block are a number (`ScrollValue`) in the block entity of the original:
/// the place in the enum, or the range itself for a chassis. `None`: nothing to change.
pub(crate) fn mode_state(state: &str, scroll: Option<i32>) -> Option<String> {
    let set = crate::bearing::mode_set(block_of(state))?;
    if prop(state, set.prop).is_some() {
        return None;
    }
    let n = usize::try_from(scroll?).ok()?;
    let (value, _) = set.values.get(if set.prop == "range" { n.checked_sub(1)? } else { n })?;
    Some(match state.strip_suffix(']') {
        Some(s) => format!("{s},{}={value}]", set.prop),
        None => format!("{state}[{}={value}]", set.prop),
    })
}

/// The way back, for the original mod.
pub(crate) fn mode_number(state: &str) -> Option<i32> {
    let set = crate::bearing::mode_set(block_of(state))?;
    let mode = prop(state, set.prop)?;
    let n = set.values.iter().position(|v| v.0 == mode)? as i32;
    Some(if set.prop == "range" { n + 1 } else { n })
}

/// Adds the original's names, so the original mod can read a file of ours.
pub(crate) fn original(id: &str, mut c: Compound) -> Compound {
    if is_copycat(id) {
        if let Some(s) = string(&c, COPYCAT) {
            c.insert("Material".into(), io::palette_tag(&s));
            c.insert("Item".into(), compound([("id", text(block_of(&s))), ("count", Tag::Int(1))]));
        }
    }
    if let Some(s) = part(&c, BELT).and_then(|b| string(b, "Casing")) {
        c.insert("Casing".into(), text(&s));
    }
    if let Some(s) = string(&c, BRACKET) {
        c.insert("Bracket".into(), io::palette_tag(&s));
    }
    if let Some(Tag::List(l)) = get(&c, FREQ).cloned() {
        for (k, t) in ["FrequencyFirst", "FrequencyLast"].into_iter().zip(l.iter()) {
            let Tag::Compound(s) = t else { continue };
            let sample = part(s, "Sample").cloned().map(Tag::Compound);
            let plain = || Some(compound([("id", text(&string(s, "Item")?)), ("count", Tag::Int(1))]));
            if let Some(v) = sample.or_else(plain) {
                c.insert(k.into(), v);
            }
        }
    }
    c
}

/// Settings only: nothing that holds items, links to a body or is just running. Lists with items in a
/// filter slot are left out as well, since those are real items.
pub(crate) fn safe(h: &dyn Host, id: &str, c: &Compound) -> Option<Compound> {
    const WHOLE: [&str; 14] = [
        "ScrollValue", COPYCAT, BRACKET, FREQ, TIRE, STRENGTH, "Window", "front_text", "back_text", "is_waxed", "patterns", "base_color", "PbLastTrainName", "PbTrainPostbox",
    ];
    const FILTERS: [&str; 5] = ["Filter", "FilterItem", "PbFilter", "PbDetectorFilter", "PbSmartPipeFilter"];
    const INNER: [&str; 7] = ["Instructions", "FilterAmount", "UpTo", "Max", "Mode", "Casing", "Points"];
    let ghost = |t: &Tag| match t {
        Tag::List(l) => l.iter().all(|t| match t {
            Tag::Compound(s) => mod_api::ItemStack::from_nbt(h, s).is_some_and(|s| !is_list_filter(&s.item().id(h))),
            _ => true,
        }),
        Tag::Compound(s) => string(s, "id").is_none_or(|i| !is_list_filter(&i)),
        Tag::String(s) => !is_list_filter(&s.to_string_lossy()),
        _ => false,
    };
    let mut out = Compound::new();
    for (k, v) in c.iter() {
        let name = k.to_string_lossy();
        // `NBTProcessors.signProcessor`: табличка из чужого файла не должна выполнять команды.
        if matches!(name.as_str(), "front_text" | "back_text") && clicks(v) {
            continue;
        }
        let filter = FILTERS.contains(&name.as_str()) || api::filters(id, &name);
        if WHOLE.contains(&name.as_str()) || api::keeps(id, &name) || filter && ghost(v) {
            out.insert(k.clone(), v.clone());
        } else if name == "Material" && !is_copycat(id) {
            // Water wheels.
            out.insert(k.clone(), v.clone());
        } else if name == "State" && id == "create:analog_lever" {
            out.insert(k.clone(), v.clone());
        } else if let (true, Tag::Compound(inner)) = (name.starts_with("Pb"), v) {
            let mut keep: Compound = inner
                .iter()
                .filter(|(k, v)| {
                    let k = k.to_string_lossy();
                    INNER.contains(&k.as_str()) || k.starts_with("Filter") && ghost(v)
                })
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect();
            if name == ARM || name == ARM_SHOW {
                // No target picked yet.
                keep.insert("Index".into(), Tag::Int(-1));
            }
            if !keep.is_empty() {
                let k = if name == ARM_SHOW { ARM.into() } else { k.clone() };
                out.insert(k, Tag::Compound(keep));
            }
        }
    }
    (!out.is_empty()).then_some(out)
}
/// Есть ли в тексте таблички действие по клику.
fn clicks(t: &Tag) -> bool {
    let key = |s: &str| s.contains("click_event") || s.contains("clickEvent");
    match t {
        Tag::Compound(c) => c.iter().any(|(k, v)| key(&k.to_string_lossy()) || clicks(v)),
        Tag::List(l) => l.iter().any(clicks),
        // В JSON ключ могли записать через `\\u`.
        Tag::String(s) => key(&s.to_string_lossy()) || s.to_string_lossy().contains("\\u"),
        _ => false,
    }
}
fn is_list_filter(id: &str) -> bool {
    matches!(id, "create:filter" | "create:attribute_filter" | "create:package_filter")
}

/// Glue areas of a file, in its own cells.
pub(crate) fn read_glue(root: &Tag) -> Vec<GlueBox> {
    let Some(Tag::List(l)) = root.get("entities") else { return vec![] };
    let xyz = |t: Option<&Tag>| -> Option<[f64; 3]> {
        let Tag::List(l) = t? else { return None };
        let v: Vec<f64> = l
            .iter()
            .map(|t| match t {
                Tag::Double(d) => Some(f64::from_bits(*d)),
                Tag::Float(f) => Some(f32::from_bits(*f) as f64),
                _ => None,
            })
            .collect::<Option<_>>()?;
        v.try_into().ok().filter(|v: &[f64; 3]| v.iter().all(|x| x.abs() < 2048.))
    };
    l.iter()
        .take(4096)
        .filter_map(|e| {
            let nbt = e.get("nbt")?;
            let id = io::string(nbt.get("id"))?;
            let honey = GLUES.iter().find(|g| g.0 == id)?.1;
            let (at, from, to) = (xyz(e.get("pos"))?, xyz(nbt.get("From"))?, xyz(nbt.get("To"))?);
            let lo = IVec3::from_array(std::array::from_fn(|i| (at[i] + from[i]).round() as i32));
            let hi = IVec3::from_array(std::array::from_fn(|i| (at[i] + to[i]).round() as i32 - 1));
            lo.cmple(hi).all().then_some(GlueBox { lo, hi, honey })
        })
        .collect()
}
pub(crate) fn write_glue(all: &[GlueBox]) -> Tag {
    let list = |v: [f64; 3]| Tag::List(v.map(|x| Tag::Double(x.to_bits())).into_iter().collect());
    Tag::List(
        all.iter()
            .map(|b| {
                // The position of the entity: the middle of the bottom.
                let (lo, hi) = (b.lo.as_dvec3(), b.hi.as_dvec3() + 1.);
                let at = [(lo.x + hi.x) / 2., lo.y, (lo.z + hi.z) / 2.];
                let id = GLUES[b.honey as usize].0;
                compound([
                    ("pos", list(at)),
                    ("blockPos", io::list_xyz(at.map(|v| v.floor() as i32))),
                    ("nbt", compound([
                        ("id", text(id)),
                        ("Pos", list(at)),
                        ("From", list([lo.x - at[0], lo.y - at[1], lo.z - at[2]])),
                        ("To", list([hi.x - at[0], hi.y - at[1], hi.z - at[2]])),
                    ])),
                ])
            })
            .collect(),
    )
}
/// `SuperGlueEntity.collectCropped`: the part of each area inside the selection.
pub(crate) fn cropped(all: &[GlueBox], lo: IVec3, hi: IVec3) -> Vec<GlueBox> {
    all.iter()
        .filter(|b| b.lo.cmple(hi).all() && b.hi.cmpge(lo).all())
        .map(|b| GlueBox { lo: b.lo.max(lo) - lo, hi: b.hi.min(hi) - lo, honey: b.honey })
        .collect()
}
pub(crate) fn placed_glue(b: &GlueBox, p: Placement) -> Option<GlueBox> {
    let at = |c: IVec3| crate::schematics::transform(p, c.to_array()).map(IVec3::from_array);
    Some(GlueBox { honey: b.honey, ..GlueBox::new(at(b.lo)?, at(b.hi)?) })
}

/// `ItemRequirement.of(state, blockEntity)`: the items and how many of each; nothing for a block that
/// costs nothing, `None` for one the cannon cannot print.
pub(crate) fn cost(state: &str, item: Option<String>, data: Option<&Compound>) -> Option<Vec<(String, u32)>> {
    let id = block_of(state);
    let (space, name) = id.split_once(':')?;
    let one = |s: &str| vec![(s.to_owned(), 1)];
    let number = |k: &str| prop(state, k).and_then(|v| v.parse::<u32>().ok()).unwrap_or(1);
    let mut out = match (space, name) {
        _ if let Some(rows) = api::cost(state) => rows,
        ("create", "metal_girder_encased_shaft") => vec![("create:shaft".into(), 1), ("create:metal_girder".into(), 1)],
        ("create", n) if n.ends_with("_encased_shaft") => one("create:shaft"),
        ("create", n) if n.ends_with("_encased_large_cogwheel") => one("create:large_cogwheel"),
        ("create", n) if n.ends_with("_encased_cogwheel") => one("create:cogwheel"),
        ("create", "encased_fluid_pipe" | "glass_fluid_pipe") => one("create:fluid_pipe"),
        ("create", "andesite_belt_funnel") => one("create:andesite_funnel"),
        ("create", "brass_belt_funnel") => one("create:brass_funnel"),
        ("create", "belt") => match prop(state, "part") {
            Some("middle") => vec![],
            Some("start") => vec![("create:shaft".into(), 1), ("create:belt_connector".into(), 1)],
            _ => one("create:shaft"),
        },
        ("create", "elevator_contact") => one("create:redstone_contact"),
        ("create", "small_bogey" | "large_bogey") => one("create:railway_casing"),
        ("create", n) if n.ends_with("nixie_tube") => one("create:nixie_tube"),
        // `BlankSailBlockItem.registerBlocks`: the white sail is the item of every colour.
        ("create", n) if n.ends_with("_sail") => one("create:white_sail"),
        // `BacktankBlock.getRequiredItems`: worn and placed are one item.
        ("create", "copper_backtank" | "netherite_backtank") => one(id),
        ("create", "lectern_controller") => vec![("minecraft:lectern".into(), 1), ("create:linked_controller".into(), 1)],
        ("create", "blaze_burner") => one(if prop(state, "blaze") == Some("none") { "create:empty_blaze_burner" } else { "create:blaze_burner" }),
        ("create", "cart_assembler") => {
            let rail = match prop(state, "rail_type") {
                Some(s) if s.contains("powered") => "minecraft:powered_rail",
                Some(s) if s.contains("detector") => "minecraft:detector_rail",
                Some(s) if s.contains("activator") => "minecraft:activator_rail",
                Some(s) if s.contains("control") => "create:controller_rail",
                _ => "minecraft:rail",
            };
            vec![(rail.into(), 1), (id.into(), 1)]
        }
        ("minecraft", "farmland" | "dirt_path") => one("minecraft:dirt"),
        _ => {
            let n = if prop(state, "type") == Some("double") && name.ends_with("_slab") {
                2
            } else {
                match id {
                    "minecraft:turtle_egg" => number("eggs"),
                    "minecraft:sea_pickle" => number("pickles"),
                    "minecraft:snow" => number("layers"),
                    _ => 1,
                }
            };
            vec![(item?, n)]
        }
    };
    let mut also = |s: Option<String>| {
        if let Some(s) = s.filter(|s| block_of(s) != "create:copycat_base") {
            out.push((block_of(&s).to_owned(), 1));
        }
    };
    if let Some(d) = data {
        also(string(d, COPYCAT).filter(|_| is_copycat(id)));
        also(string(d, BRACKET));
        also(string(d, TIRE).filter(|_| id == "offroad:wheel_mount"));
    }
    // One row per kind.
    let mut rows: Vec<(String, u32)> = vec![];
    for (s, n) in out {
        match rows.iter_mut().find(|r| r.0 == s) {
            Some(r) => r.1 += n,
            None => rows.push((s, n)),
        }
    }
    Some(rows)
}

/// `NbtUtils.readBlockState`: the state of that name; properties and values this game does not know
/// stay at their default. `None` for an unknown block.
pub(crate) fn known(h: &dyn Host, s: &str) -> Option<mod_api::BlockState> {
    if let Some(b) = h.block_state_id(s) {
        return Some(b);
    }
    let mut best = h.block_state_id(block_of(s))?;
    let props = s.split_once('[').and_then(|(_, p)| p.strip_suffix(']')).unwrap_or_default();
    for (k, v) in props.split(',').filter_map(|p| p.split_once('=')) {
        let now = h.block_state_string(best)?;
        let Some(old) = prop(&now, k) else { continue };
        let (from, to) = (format!("{k}={old}"), format!("{k}={v}"));
        let Some((id, rest)) = now.split_once('[') else { continue };
        let rest: Vec<&str> = rest.trim_end_matches(']').split(',').map(|p| if p == from { to.as_str() } else { p }).collect();
        if let Some(b) = h.block_state_id(&format!("{id}[{}]", rest.join(","))) {
            best = b;
        }
    }
    Some(best)
}

/// `SchematicannonBlockEntity.stripBeltIfNotLast`: a belt is printed as shafts; the shot at its highest
/// or most positive end then lays the belt.
pub(crate) fn last_of_belt(b: &Belt) -> bool {
    match b.slope {
        Slope::Downward => b.part == Part::Start,
        Slope::Upward => b.part == Part::End,
        _ if b.facing_vec().element_sum() > 0 => b.part == Part::End,
        _ => b.part == Part::Start,
    }
}
pub(crate) fn shaft_of_belt(b: &Belt) -> String {
    let axis = match b.slope {
        Slope::Sideways => "y",
        _ if b.facing_vec().x != 0 => "z",
        _ => "x",
    };
    format!("create:shaft[axis={axis},waterlogged=false]")
}
/// All segments of the belt that ends at `pos`, from there on.
pub(crate) fn belt_run(pos: IVec3, b: Belt, at: impl Fn(IVec3) -> Option<Belt>) -> Vec<(IVec3, Belt)> {
    let forward = b.part == Part::Start;
    let mut run = vec![(pos, b)];
    while let Some(q) = run.last().and_then(|(p, b)| b.next(*p, forward)).filter(|_| run.len() < 256) {
        let Some(next) = at(q) else { break };
        run.push((q, next));
    }
    run
}

/// `SchematicPrinter.shouldDeferBlock`: what hangs on other blocks comes after them.
pub(crate) fn deferred(state: &str) -> bool {
    matches!(block_of(state), "create:gantry_carriage" | "create:mechanical_arm") || crate::contraption::brittle(state)
}
/// `BlockHelper.placeSchematicBlock`: neither water nor an extended piston is placed.
pub(crate) fn settled(state: &str) -> String {
    let s = state.replace("waterlogged=true", "waterlogged=false").replace("extended=true", "extended=false");
    if block_of(&s).ends_with("_cauldron") { "minecraft:cauldron".into() } else { s }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// A block without an item of its own is left out of the print, so each one needs a rule in `cost`.
    #[test]
    fn blocks_without_an_item_have_a_price() {
        // Without one in the original too: parts of something bigger, or made by the game itself.
        const NONE: [&str; 10] = [
            "create:copycat_bars", "create:copycat_base", "create:lit_blaze_burner", "create:mechanical_piston_head",
            "create:minecart_anchor", "create:powered_shaft", "create:pulley_magnet", "create:rope", "create:steam_whistle_extension",
            "create:water_wheel_structure",
        ];
        let mut lost = vec![];
        let mut seen = 0;
        for space in std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/data")).unwrap().flatten() {
            let Ok(files) = std::fs::read_dir(space.path().join("horizon/block")) else { continue };
            for f in files.flatten() {
                let text = std::fs::read_to_string(f.path()).unwrap().replace("\": ", "\":");
                let id = format!("{}:{}", space.file_name().to_string_lossy(), f.path().file_stem().unwrap().to_string_lossy());
                if !text.contains("\"item\":false") || id.starts_with("physblock:") {
                    continue;
                }
                seen += 1;
                if cost(&id, None, None).is_none() && !NONE.contains(&id.as_str()) {
                    lost.push(id);
                }
            }
        }
        assert!(seen > 30, "only {seen} blocks read");
        assert!(lost.is_empty(), "the cannon would leave out {lost:?}");
        let one = |s: &str| Some(vec![(s.to_owned(), 1)]);
        assert_eq!(cost("create:orange_sail[facing=up,waterlogged=false]", None, None), one("create:white_sail"));
        assert_eq!(cost("create:sail_frame[facing=up]", Some("create:sail_frame".into()), None), one("create:sail_frame"));
    }
    /// The game no longer reads the condition by its old name, and the whole table is lost with it.
    #[test]
    fn block_drops_use_the_condition_the_game_reads() {
        let mut dirs = vec![std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/data"))];
        let mut seen = 0;
        while let Some(d) = dirs.pop() {
            for f in std::fs::read_dir(&d).unwrap().flatten().map(|f| f.path()) {
                if f.is_dir() {
                    dirs.push(f);
                } else if f.components().any(|c| c.as_os_str() == "loot_table") {
                    seen += 1;
                    let text = std::fs::read_to_string(&f).unwrap();
                    assert!(!text.contains("block_state_property"), "{}", f.display());
                }
            }
        }
        assert!(seen > 100, "only {seen} loot tables read");
    }
    #[test]
    fn only_settings_are_kept() {
        let h = mod_api::testing::FakeHost::new();
        let lever = Compound::from_iter([("State".into(), Tag::Int(7)), ("Items".into(), Tag::List(Default::default()))]);
        let out = safe(&h, "create:analog_lever", &lever).unwrap();
        assert_eq!((out.len(), get(&out, "State")), (1, get(&lever, "State")));
        assert!(safe(&h, "minecraft:chest", &lever).is_none());
    }
    #[test]
    fn addon_blocks_have_their_own_settings_and_price() {
        api::Rules::new().keep("Steps").filter("Left").cost(|s| vec![("t:tile".into(), if s.is("up") { 2 } else { 1 })]).register("schemtest:tile");
        let h = mod_api::testing::FakeHost::new();
        let slot = |id: &str| compound([("id", text(id)), ("count", Tag::Int(1))]);
        let c = Compound::from_iter([("Steps".into(), Tag::Int(1)), ("Left".into(), slot("minecraft:stone")), ("Items".into(), Tag::Int(2))]);
        let out = safe(&h, "schemtest:tile", &c).unwrap();
        assert!(out.len() == 2 && get(&out, "Items").is_none());
        let c = Compound::from_iter([("Left".into(), slot("create:filter"))]);
        assert!(safe(&h, "schemtest:tile", &c).is_none());
        assert_eq!(cost("schemtest:tile[up=true]", None, None), Some(vec![("t:tile".into(), 2)]));
    }
    /// Иначе пушка ставила бы материал копикета аддона даром.
    #[test]
    fn material_of_an_addon_copycat_is_paid_for() {
        crate::api::copycats::declare("schemtest:cat");
        let d = Compound::from_iter([(COPYCAT.into(), text("minecraft:gold_block"))]);
        assert_eq!(cost("schemtest:cat", Some("schemtest:cat".into()), Some(&d)), Some(vec![("schemtest:cat".into(), 1), ("minecraft:gold_block".into(), 1)]));
    }
    #[test]
    fn a_sign_from_a_file_runs_no_commands() {
        let h = mod_api::testing::FakeHost::new();
        let side = |t: Tag| Tag::compound([("messages", Tag::List([t].into_iter().collect()))]);
        let plain = side(text("Hello"));
        let json = side(text(r#"{"text":"x","clickEvent":{"action":"run_command","value":"/op me"}}"#));
        let hidden = side(text(r#"{"text":"x","click\u0045vent":{"action":"run_command","value":"/op me"}}"#));
        let tag = side(Tag::compound([("text", text("x")), ("click_event", Tag::compound([("action", text("run_command"))]))]));
        for bad in [json, hidden, tag] {
            let c = Compound::from_iter([("front_text".into(), plain.clone()), ("back_text".into(), bad)]);
            let kept = safe(&h, "minecraft:oak_sign", &c).unwrap();
            assert_eq!((get(&kept, "front_text"), get(&kept, "back_text")), (Some(&plain), None));
        }
    }
    #[test]
    fn original_settings_are_translated_and_back() {
        let material = Tag::compound([("Name", text("minecraft:oak_log")), ("Properties", Tag::compound([("axis", text("x"))]))]);
        let c = Compound::from_iter([("Material".into(), material.clone())]);
        let n = native("create:copycat_panel", c);
        assert_eq!(string(&n, COPYCAT).as_deref(), Some("minecraft:oak_log[axis=x]"));
        let mut only = Compound::new();
        only.insert(COPYCAT.into(), get(&n, COPYCAT).unwrap().clone());
        assert_eq!(get(&original("create:copycat_panel", only), "Material"), Some(&material));
        let link = |s: &str| Tag::compound([("id", text(s)), ("count", Tag::Int(1))]);
        let c = Compound::from_iter([("FrequencyFirst".into(), link("minecraft:stone")), ("FrequencyLast".into(), link("minecraft:dirt"))]);
        let n = native("create:redstone_link", c.clone());
        let Some(Tag::List(l)) = get(&n, FREQ) else { panic!() };
        assert_eq!(l.iter().filter_map(|t| io::string(t.get("Item"))).collect::<Vec<_>>(), ["minecraft:stone", "minecraft:dirt"]);
        let mut only = Compound::new();
        only.insert(FREQ.into(), get(&n, FREQ).unwrap().clone());
        assert_eq!(get(&original("create:redstone_link", only), "FrequencyLast"), get(&c, "FrequencyLast"));
    }
    #[test]
    fn modes_of_the_original_become_properties_and_back() {
        for (state, n, want) in [
            ("create:mechanical_bearing[facing=north]", 2, "create:mechanical_bearing[facing=north,mode=never_place]"),
            ("create:rope_pulley[axis=x]", 1, "create:rope_pulley[axis=x,mode=place_returned]"),
            ("create:linear_chassis", 3, "create:linear_chassis[range=3]"),
        ] {
            assert_eq!(mode_state(state, Some(n)).as_deref(), Some(want));
            assert_eq!(mode_number(want), Some(n));
            assert_eq!(mode_state(want, Some(0)), None);
        }
        assert_eq!(mode_state("create:mechanical_bearing[facing=north]", Some(9)), None);
    }
    #[test]
    fn a_belt_is_laid_from_its_last_end() {
        let belt = |facing, part, slope| crate::kinetics::parse_belt(&format!("create:belt[casing=false,facing={facing},part={part},slope={slope},waterlogged=false]")).unwrap();
        for (facing, slope, last) in [("east", "horizontal", "end"), ("west", "horizontal", "start"), ("west", "upward", "end"), ("east", "downward", "start")] {
            let parts = ["start", "middle", "pulley", "end"];
            let first = belt(facing, "start", slope);
            let cells: Vec<_> = (0..4).map(|i| (first.step(true) * i as i32, belt(facing, parts[i], slope))).collect();
            let at = |p| cells.iter().find(|c| c.0 == p).map(|c| c.1);
            for (p, b) in &cells {
                assert_eq!(last_of_belt(b), b.part == belt(facing, last, slope).part);
                if last_of_belt(b) {
                    let mut run = belt_run(*p, *b, at);
                    run.sort_by_key(|c| (c.0 - cells[0].0).abs().element_sum());
                    assert_eq!(run, cells);
                }
            }
        }
        assert!(shaft_of_belt(&belt("north", "start", "horizontal")).contains("axis=x"));
        assert!(shaft_of_belt(&belt("north", "start", "sideways")).contains("axis=y"));
    }
    #[test]
    fn arm_targets_turn_with_the_plan() {
        let point = Tag::compound([("Type", text("create:depot")), ("Pos", io::list_xyz([2, 0, 1])), ("Mode", text("TAKE"))]);
        let c = native("create:mechanical_arm", Compound::from_iter([("InteractionPoints".into(), Tag::List([point].into_iter().collect()))]));
        let c = turned(c, Placement { anchor: [100, 64, 100], rot: 1, mirror: 0, deployed: true });
        let Some(Tag::List(l)) = part(&c, ARM).and_then(|a| get(a, "Points")) else { panic!() };
        assert_eq!(l.iter().cloned().collect::<Vec<_>>(), [arm_point([-1, 0, 2], true)]);
    }
    #[test]
    fn arm_targets_saved_by_a_player_are_kept() {
        let points = Tag::List([arm_point([0, 0, -2], true)].into_iter().collect());
        let seen = compound([("Phase", Tag::Int(2)), ("Held", compound([])), ("Points", points.clone())]);
        let h = mod_api::testing::FakeHost::new();
        let kept = safe(&h, "create:mechanical_arm", &Compound::from_iter([(ARM_SHOW.into(), seen)])).unwrap();
        assert_eq!(kept.iter().count(), 1);
        let arm = part(&kept, ARM).unwrap();
        assert_eq!((get(arm, "Points"), get(arm, "Index"), arm.iter().count()), (Some(&points), Some(&Tag::Int(-1)), 2));
    }
    #[test]
    fn glue_keeps_its_cells_and_turns_with_the_plan() {
        let all = [GlueBox::new(IVec3::ZERO, IVec3::new(2, 0, 1)), GlueBox { honey: true, ..GlueBox::new(IVec3::new(1, 2, 3), IVec3::new(4, 5, 6)) }];
        let root = Tag::compound([("entities", write_glue(&all))]);
        assert_eq!(read_glue(&root), all);
        let p = Placement { anchor: [10, 64, 10], rot: 1, mirror: 0, deployed: true };
        let g = placed_glue(&all[0], p).unwrap();
        assert_eq!((g.lo, g.hi), (IVec3::new(9, 64, 10), IVec3::new(10, 64, 12)));
        let part = cropped(&all, IVec3::new(1, 0, 0), IVec3::new(1, 0, 0));
        assert_eq!(part, [GlueBox::new(IVec3::ZERO, IVec3::ZERO)]);
    }
}
