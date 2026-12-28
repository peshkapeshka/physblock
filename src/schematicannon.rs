//! Create 6.0.10 (MIT): SchematicannonBlock/Entity/Inventory/Menu/Screen,
//! SchematicannonRenderer, LaunchedItem, ItemRequirement and ConfigureSchematicannonPacket.
use super::*;
use crate::{schematic_io as io, schematics as sch};
use mod_api::{
    BlockEntityPart, BlockPart, Compound, InteractionResult, ItemStack, Tag,
};
const STATE: &str = "PbSchematicannon";
const MODEL: &str = "create:block/schematicannon/connector";
const PIPE: &str = "create:block/schematicannon/pipe";
const STOCK: usize = 5;
pub const SLOTS: usize = 37;
const DIR: [IVec3; 6] = [
    IVec3::NEG_Y,
    IVec3::Y,
    IVec3::NEG_Z,
    IVec3::Z,
    IVec3::NEG_X,
    IVec3::X,
];
const IDLE: i32 = 0;
const RUN: i32 = 1;
const PAUSE: i32 = 2;
const STATUS: [&str; 18] = [
    "idle",
    "running",
    "paused",
    "stopped",
    "schematicInvalid",
    "schematicNotPlaced",
    "targetOutsideRange",
    "noGunpowder",
    "targetNotLoaded",
    "missingBlock",
    "placing",
    "finished",
    "schematicErrored",
    "ready",
    "searching",
    "skipping",
    "clearing",
    "schematicExpired",
];
const READY: i32 = 13;
const SEARCHING: i32 = 14;
const SKIPPING: i32 = 15;
const CLEARING: i32 = 16;
const EXPIRED: i32 = 17;
pub fn label(id: i32) -> &'static str {
    STATUS.get(id.max(0) as usize).copied().unwrap_or(STATUS[0])
}
fn get<'a>(c: &'a Compound, k: &str) -> Option<&'a Tag> {
    c.get(&k.into())
}
fn num(c: &Compound, k: &str) -> i32 {
    io::int(get(c, k)).unwrap_or(0)
}
fn set(c: &mut Compound, k: &str, v: i32) {
    c.insert(k.into(), Tag::Int(v));
}
fn tags(h: &dyn Host, s: &ItemStack) -> Option<Tag> {
    s.to_nbt(h).map(Tag::Compound)
}
fn stack(h: &dyn Host, t: Option<&Tag>) -> Option<ItemStack> {
    let Tag::Compound(c) = t? else { return None };
    ItemStack::from_nbt(h, c)
}
pub fn data(n: &Compound) -> Compound {
    if let Some(Tag::Compound(c)) = get(n, STATE) {
        c.clone()
    } else {
        Compound::new()
    }
}
fn dimension(h: &dyn ServerHost) -> Option<LevelRef> {
    level_of(h, h.dimension())
}
fn neighbor(h: &mut dyn ServerHost, l: LevelRef, from: [i32; 3], id: &str) -> Option<ItemStack> {
    for d in DIR {
        let p = IVec3::from_array(from) + d;
        if l.is_loaded(h, p.to_array())
            && kinetics::block_of(&sch::state(h, l, p.to_array())) != sch::CANNON
        {
            if let Some(s) = transport::extract_at(h, l, p, transport::dir_of(-d), 1, &|h, s| {
                s.item().id(h) == id
            }) {
                return Some(s);
            }
        }
    }
    None
}
fn glue_item(g: &create::GlueBox) -> &'static str {
    if g.honey { crate::honey::ID } else { crate::super_glue::ID }
}
fn cost(h: &dyn Host, name: &str, st: BlockState, data: Option<&Compound>) -> Option<Vec<(String, u32)>> {
    schematic_data::cost(name, sch::mat(h, st).map(|s| s.item().id(h)), data)
}
/// What the storages beside the cannon hold of one item.
fn stock(h: &mut dyn ServerHost, l: LevelRef, at: [i32; 3], id: &str) -> u32 {
    let mut n = 0;
    for d in DIR {
        let pos = (IVec3::from_array(at) + d).to_array();
        // Те же хранилища, из которых берёт `neighbor`: иначе блок ставился бы даром.
        if !l.is_loaded(h, pos) || kinetics::block_of(&sch::state(h, l, pos)) == sch::CANNON {
            continue;
        }
        let Some(cap) = l.capability(h, &mod_api::ITEMS, pos, transport::dir_of(-d)) else { continue };
        for i in 0..cap.size(h).min(4096) {
            if cap.resource(h, i).is_some_and(|r| r.item().id(h) == id) {
                n += cap.amount(h, i);
            }
        }
    }
    n
}
/// `ItemUseType.DAMAGE`: the item stays in the storage and wears off.
fn wear(h: &mut dyn ServerHost, l: LevelRef, from: [i32; 3], id: &str) -> bool {
    for d in DIR {
        let p = IVec3::from_array(from) + d;
        let side = transport::dir_of(-d);
        if !l.is_loaded(h, p.to_array()) || kinetics::block_of(&sch::state(h, l, p.to_array())) == sch::CANNON {
            continue;
        }
        let Some(mut s) = transport::extract_at(h, l, p, side, 1, &|h, s| s.item().id(h) == id) else { continue };
        let worn = s.damage() + 1;
        if h.max_damage(s.item()).is_none_or(|m| worn < m) {
            s.set_damage(worn);
            let left = transport::insert_at(h, l, p, side, s);
            refund(h, l, from, left);
        }
        return true;
    }
    false
}
fn mode(m: i32, air: bool, normal: bool, old_conducts: bool) -> bool {
    match m {
        3 => true,
        2 => !air,
        1 => !air && (normal || !old_conducts),
        _ => !air && !old_conducts,
    }
}
fn in_range(at: [i32; 3], pos: [i32; 3]) -> bool {
    let n = IVec3::from_array(at)
        .as_dvec3()
        .distance_squared(IVec3::from_array(pos).as_dvec3());
    (4. ..65536.).contains(&n)
}
fn valid_destination(h: &dyn Host, l: LevelRef, p: [i32; 3], replace_be: bool) -> bool {
    sch::range_ok(l, h, p)
        && sch::safe_source(&sch::state(h, l, p))
        && (replace_be || h.block_entity(l, p).is_none())
}
#[derive(Clone)]
struct Plan {
    key: (u128, String),
    p: sch::Placement,
    data: std::sync::Arc<sch::Projection>,
}
static PLANS: LazyLock<Mutex<HashMap<(String, [i32; 3]), Plan>>> = LazyLock::new(Default::default);
fn plan(h: &dyn Host, l: LevelRef, from: [i32; 3], s: &ItemStack) -> Option<Plan> {
    let p = sch::placement(s);
    let key = sch::content_key(s)?;
    let k = (l.dimension().id(h)?, from);
    if let Some(a) = PLANS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&k)
        .filter(|a| a.key == key && a.p == p)
    {
        return Some(a.clone());
    }
    let t = sch::verified_bytes(s, false).and_then(|b| io::decode(&b))?;
    let data = std::sync::Arc::new(sch::project(h, &t, p)?);
    let mut map = PLANS.lock().unwrap_or_else(|e| e.into_inner());
    if map.len() >= 64 {
        map.clear();
    }
    let a = Plan { key, p, data };
    map.insert(k, a.clone());
    Some(a)
}
pub fn clear() {
    PLANS.lock().unwrap_or_else(|e| e.into_inner()).clear();
}
fn refund(h: &mut dyn ServerHost, l: LevelRef, at: [i32; 3], s: Option<ItemStack>) {
    if let Some(s) = s {
        let [x, y, z] = IVec3::from_array(at).as_dvec3().to_array();
        let _ = l.spawn_item(h, x + 0.5, y + 1., z + 0.5, s, 10);
    }
}
fn ready_returns(h: &dyn Host, it: &[Option<ItemStack>]) -> bool {
    it[1]
        .as_ref()
        .is_none_or(|s| s.item().id(h) == sch::EMPTY && s.count() < filters::max_stack(h, s))
}
// MaterialChecklist: group by actual item kind, subtract accessible adjacent stock,
// and mark completed requirements. Pages are capped by the native item codecs.
fn checklist(
    h: &mut dyn ServerHost,
    l: LevelRef,
    at: [i32; 3],
    plan: &Plan,
    cursor: usize,
    settings: i32,
    clipboard: bool,
) -> Option<ItemStack> {
    let mut needs = std::collections::BTreeMap::<String, (u32, bool)>::new();
    let me = IVec3::from_array(at).as_dvec3();
    let mut not_loaded = false;
    for &(p, b, a) in plan.data.cells.iter().skip(cursor) {
        if !in_range(at, p) {
            continue;
        }
        if a || IVec3::from_array(p).as_dvec3().distance(me) < 2. {
            continue;
        }
        if !l.is_loaded(h, p) {
            not_loaded = true;
            continue;
        }
        let st = h.block_state_string(b)?;
        if !printable(&st)
            || st == sch::state(h, l, p)
            || !valid_destination(h, l, p, settings & 8 != 0)
            || !mode(
                settings & 3,
                false,
                normal(&st),
                l.is_redstone_conductor(h, p).unwrap_or(true),
            )
        {
            continue;
        }
        for (id, n) in cost(h, &st, b, plan.data.data.get(&p)).unwrap_or_default() {
            needs.entry(id).or_default().0 += n;
        }
    }
    // `markAllEntityRequirements`: one glue of each kind lasts for many areas.
    for g in &plan.data.glue {
        needs.entry(glue_item(g).to_owned()).or_default().0 = 1;
    }
    let mut gathered = HashMap::new();
    for d in DIR {
        let pos = (IVec3::from_array(at) + d).to_array();
        if let Some(cap) = l.capability(h, &mod_api::ITEMS, pos, transport::dir_of(-d)) {
            for i in 0..cap.size(h).min(4096) {
                if let Some(r) = cap.resource(h, i) {
                    let name = r.item().id(h);
                    if needs.contains_key(&name) {
                        *gathered.entry(name).or_insert(0u32) += cap.amount(h, i);
                    }
                }
            }
        }
    }
    for (name, (n, ok)) in &mut needs {
        let supplied = gathered.get(name).copied().unwrap_or(0);
        *ok = supplied >= *n;
        if !*ok {
            *n -= supplied;
        }
    }
    let title = Tag::compound([
        ("translate", Tag::String("create.materialChecklist".into())),
        ("italic", Tag::Byte(0)),
    ]);
    let mut needs = needs.into_iter().collect::<Vec<_>>();
    needs.sort_by_key(|(_, (_, full))| *full);
    if clipboard {
        let mut s = sawing::stack_of(h, crate::clipboard::ID, 1)?;
        let mut rows = Vec::new();
        if not_loaded {
            rows.push(Tag::compound([
                (
                    "text",
                    Tag::String("Unloaded chunks may contain more materials.".into()),
                ),
                ("icon", Tag::Compound(Compound::new())),
                ("item_amount", Tag::Int(0)),
                ("checked", Tag::Byte(0)),
            ]));
        }
        for (name, (n, ok)) in needs.into_iter().take(350) {
            let id = name.split_once(':').map_or(name.as_str(), |(_, s)| s);
            let line = format!("{} ×{n}", id.replace('_', " "));
            let item = sawing::stack_of(h, &name, 1)
                .and_then(|s| s.to_nbt(h))
                .unwrap_or_default();
            rows.push(Tag::compound([
                ("text", Tag::String(line.as_str().into())),
                ("icon", Tag::Compound(item)),
                ("item_amount", Tag::Int(n as i32)),
                ("checked", Tag::Byte(i8::from(ok))),
            ]));
        }
        let lists: Vec<_> = rows
            .chunks(7)
            .map(|p| Tag::List(p.to_vec().into()))
            .collect();
        let code = Tag::compound([
            ("type", Tag::String("written".into())),
            ("read_only", Tag::Byte(1)),
            ("previously_opened_page", Tag::Int(0)),
            ("pages", Tag::List(lists.into())),
        ]);
        crate::package::set_component(&mut s, crate::clipboard::CONTENT, Some(code));
        crate::package::set_component(
            &mut s,
            "minecraft:item_model",
            Some(Tag::String("physblock:clipboard_written".into())),
        );
        crate::package::set_component(&mut s, "minecraft:custom_name", Some(title));
        Some(s)
    } else {
        let mut s = sawing::stack_of(h, "minecraft:written_book", 1)?;
        let mut rows = Vec::new();
        if not_loaded {
            rows.push(Tag::compound([
                (
                    "translate",
                    Tag::String("create.materialChecklist.blocksNotLoaded".into()),
                ),
                ("color", Tag::String("red".into())),
            ]));
        }
        for (id, (n, ok)) in needs.into_iter().take(495) {
            let it = sawing::stack_of(h, &id, 1)?;
            let block = h
                .block_state_id(&id)
                .is_some_and(|b| h.block_item(b.block()) == Some(it.item()));
            let tr = format!(
                "{}.{}",
                if block { "block" } else { "item" },
                id.replace(':', ".")
            );
            let count = format!(
                "{}
 ×{n} | {}▤ +{}
",
                if ok { " ✔" } else { "" },
                n / 64,
                n % 64
            );
            let txt = Tag::compound([
                ("text", Tag::String(count.as_str().into())),
                ("color", Tag::String("gray".into())),
            ]);
            rows.push(Tag::compound([
                ("translate", Tag::String(tr.as_str().into())),
                (
                    "color",
                    Tag::String(if ok { "dark_green" } else { "blue" }.into()),
                ),
                ("extra", Tag::List(vec![txt].into())),
            ]));
        }
        let mut pages: Vec<_> = rows
            .chunks(5)
            .map(|p| {
                Tag::compound([(
                    "raw",
                    Tag::compound([
                        ("text", Tag::String("".into())),
                        ("extra", Tag::List(p.to_vec().into())),
                    ]),
                )])
            })
            .collect();
        if pages.is_empty() {
            pages.push(Tag::compound([("raw", title.clone())]));
        }
        let book = Tag::compound([
            (
                "title",
                Tag::compound([("raw", Tag::String("Material Checklist".into()))]),
            ),
            ("author", Tag::String("Schematicannon".into())),
            ("generation", Tag::Int(0)),
            ("resolved", Tag::Byte(1)),
            ("pages", Tag::List(pages.into())),
        ]);
        crate::package::set_component(&mut s, "minecraft:written_book_content", Some(book));
        crate::package::set_component(&mut s, "minecraft:custom_name", Some(title));
        Some(s)
    }
}
fn printable(name: &str) -> bool {
    let b = kinetics::block_of(name);
    !(b == "create:belt" && name.contains("part=middle")
        || name.contains("half=upper") || name.contains("part=head"))
}
/// What a belt's last shot carries: the segments with their casings.
fn belt_load(h: &dyn Host, plan: &Plan, pos: [i32; 3], b: kinetics::Belt) -> Option<Tag> {
    let at = |q: IVec3| {
        let cell = plan.data.cells.iter().find(|c| c.0 == q.to_array())?;
        kinetics::parse_belt(&h.block_state_string(cell.1)?)
    };
    let run = schematic_data::belt_run(IVec3::from_array(pos), b, at);
    let rows = run.iter().map(|(p, b)| {
        let mut c = Compound::new();
        c.insert("Pos".into(), io::list_xyz(p.to_array()));
        c.insert("Block".into(), Tag::String(b.state_string().as_str().into()));
        if let Some(d) = plan.data.data.get(&p.to_array()) {
            c.insert("Data".into(), Tag::Compound(d.clone()));
        }
        Tag::Compound(c)
    });
    (run.len() > 1).then(|| Tag::List(rows.collect()))
}
/// `LaunchedItem.ForBelt.place`, with `BeltConnectorItem.createBelts`.
fn lay_belt(h: &mut dyn ServerHost, l: LevelRef, from: [i32; 3], rows: &Tag) -> bool {
    let Tag::List(rows) = rows else { return false };
    let mut run = vec![];
    for r in rows.iter().take(256) {
        let (Some(p), Some(mut b)) = (r.get("Pos").and_then(io::xyz), io::string(r.get("Block")).and_then(|s| kinetics::parse_belt(&s))) else { return false };
        if !in_range(from, p) || !l.is_loaded(h, p) || !valid_destination(h, l, p, true) {
            return false;
        }
        // A pulley needs its shaft to stand there.
        if b.part == kinetics::Part::Pulley && !kinetics::block_of(&sch::state(h, l, p)).ends_with("shaft") {
            b.part = kinetics::Part::Middle;
        }
        let data = match r.get("Data") {
            Some(Tag::Compound(c)) => schematic_data::safe(h, "create:belt", c),
            _ => None,
        };
        run.push((p, b, data));
    }
    let (Some(a), Some(z)) = (run.first(), run.last()) else { return false };
    let mid = (IVec3::from_array(a.0) + IVec3::from_array(z.0)).as_dvec3() * 0.5 + 0.5;
    crate::sounds::play(h, l, "minecraft:block.wool.place", mid.to_array(), mod_api::SoundSource::Blocks, 0.5, 1.);
    for (p, b, data) in run {
        let old = sch::state(h, l, p);
        if !crate::createui::replaceable(kinetics::block_of(&old)) {
            let _ = l.destroy_block(h, p, false, None, false);
        }
        if let Some(st) = h.block_state_id(&b.state_string()) {
            sch::put(h, l, p, st, data.as_ref());
        }
    }
    true
}
/// `placeSchematicBlock` calls `setPlacedBy`: doors and beds bring their other half.
fn other_half(h: &mut dyn ServerHost, l: LevelRef, p: [i32; 3], st: &str) {
    let (d, s) = if st.contains("half=lower") {
        (IVec3::Y, st.replace("half=lower", "half=upper"))
    } else if st.contains("part=foot") {
        let Some(d) = kinetics::prop(st, "facing").and_then(crate::plotsrv::direction_named) else { return };
        (d, st.replace("part=foot", "part=head"))
    } else {
        return;
    };
    let at = (IVec3::from_array(p) + d).to_array();
    if sch::air(&sch::state(h, l, at)) {
        if let Some(b) = h.block_state_id(&s) {
            sch::put(h, l, at, b, None);
        }
    }
}
fn flight(from: [i32; 3], to: [i32; 3]) -> i32 {
    let dist = IVec3::from_array(to).as_dvec3().distance(IVec3::from_array(from).as_dvec3());
    (dist.sqrt() * 4.).max(10.) as i32
}
fn normal(name: &str) -> bool {
    !name.contains("shape=") && !kinetics::block_of(name).ends_with("_slab")
}
fn paper_tick(
    h: &mut dyn ServerHost,
    l: LevelRef,
    at: [i32; 3],
    d: &mut Compound,
    it: &mut [Option<ItemStack>],
    b: &ItemStack,
) {
    let Some(paper) = it[2].as_ref().filter(|s| {
        matches!(
            s.item().id(h).as_str(),
            "minecraft:book" | "minecraft:written_book" | crate::clipboard::ID
        )
    }) else {
        if num(d, "Paper") != 0 {
            set(d, "Paper", 0);
        }
        return;
    };
    if it[3].is_some() || !sch::placement(b).deployed {
        set(d, "Paper", 0);
        return;
    }
    let progress = num(d, "Paper") + 1;
    if progress >= 20 {
        if let Some(plan) = plan(h, l, at, b) {
            let is_board = paper.item().id(h) == crate::clipboard::ID;
            if let Some(out) = checklist(
                h,
                l,
                at,
                &plan,
                num(d, "Index").max(0) as usize,
                num(d, "Settings"),
                is_board,
            ) {
                it[2] = it[2].take().and_then(|s| s.shrink(1));
                it[3] = Some(out);
            }
        }
        set(d, "Paper", 0);
    } else {
        set(d, "Paper", progress);
    }
}
/// `resetPrinter`.
fn reset(d: &mut Compound) {
    d.remove(&"Identity".into());
    d.remove(&"Missing".into());
    set(d, "Unloaded", 0);
    set(d, "Index", 0);
    set(d, "Total", 0);
}
/// `finishedPrinting`.
fn finish(h: &mut dyn ServerHost, l: LevelRef, from: [i32; 3], d: &mut Compound, it: &mut [Option<ItemStack>]) {
    if !ready_returns(h, it) {
        return;
    }
    it[0] = None;
    it[1] = sawing::stack_of(h, sch::EMPTY, it[1].as_ref().map_or(1, |s| s.count() + 1));
    set(d, "State", IDLE);
    set(d, "Status", 11);
    reset(d);
    let at = IVec3::from_array(from).as_dvec3().to_array();
    crate::sounds::play(h, l, "create:schematicannon_finish", at, mod_api::SoundSource::Blocks, 1., 1.);
}
/// `refillFuelIfPossible`: порох уходит сразу, как кончился прежний заряд; из соседнего
/// хранилища — только пока пушка не остановлена.
fn refill(h: &mut dyn ServerHost, l: LevelRef, from: [i32; 3], d: &mut Compound, it: &mut [Option<ItemStack>], creative: bool) {
    if creative || num(d, "Fuel") > 0 {
        return;
    }
    if it[4].as_ref().is_some_and(|s| s.item().id(h) == "minecraft:gunpowder") {
        it[4] = it[4].take().and_then(|s| s.shrink(1));
    } else if num(d, "State") == IDLE || neighbor(h, l, from, "minecraft:gunpowder").is_none() {
        return;
    }
    set(d, "Fuel", cfg::SCHEMATICANNON_SHOTS_PER_GUNPOWDER.get());
    if num(d, "Status") == 7 {
        if num(d, "Index") > 0 {
            set(d, "State", RUN);
        }
        set(d, "Status", READY);
    }
}
fn step(
    h: &mut dyn ServerHost,
    l: LevelRef,
    from: [i32; 3],
    d: &mut Compound,
    it: &mut [Option<ItemStack>],
) {
    let settings = num(d, "Settings");
    let replace_be = settings & 8 != 0;
    let skip = settings & 4 != 0;
    let creative = DIR.into_iter().any(|v| {
        kinetics::block_of(&sch::state(h, l, (v + IVec3::from_array(from)).to_array()))
            == "create:creative_crate"
    });
    set(d, "Creative", i32::from(creative));
    refill(h, l, from, d, it, creative);
    // Pending blocks persist through saves. Revalidate the destination and never apply arbitrary NBT.
    let mut remaining = vec![];
    if let Some(Tag::List(list)) = get(d, "Flight") {
        for f in list.iter().take(64) {
            let Some(p) = f.get("Pos").and_then(io::xyz) else {
                continue;
            };
            let glue = io::string(f.get("Glue")).and_then(|t| create::GlueBox::from_tag(&t));
            let Some(st) = io::string(f.get("Block")).or_else(|| glue.map(|_| String::new())) else {
                continue;
            };
            let n = io::int(f.get("Left")).unwrap_or(0);
            let Some(Tag::Compound(mut f)) = Some(f.clone()) else {
                continue;
            };
            if n > 1 {
                set(&mut f, "Left", n - 1);
                remaining.push(Tag::Compound(f));
                continue;
            }
            if let Some(g) = glue {
                if let Some(dim) = l.dimension().id(h).filter(|_| in_range(from, p) && l.is_loaded(h, p)) {
                    create::add_glue(h, &dim, g);
                }
                continue;
            }
            let target = sch::state(h, l, p);
            let before = io::string(get(&f, "Before"));
            if in_range(from, p) && !l.is_loaded(h, p) {
                remaining.push(Tag::Compound(f));
                continue;
            }
            let placed = sch::safe_source(&st)
                && in_range(from, p)
                && valid_destination(h, l, p, replace_be)
                && before.as_deref() == Some(target.as_str())
                && if let Some(rows) = get(&f, "Belt") {
                    lay_belt(h, l, from, rows)
                } else { h.block_state_id(&st).is_some_and(|b| {
                    let data = match get(&f, "Data") {
                        Some(Tag::Compound(c)) => schematic_data::safe(h, kinetics::block_of(&st), c),
                        _ => None,
                    };
                    sch::put(h, l, p, b, data.as_ref())
                }) };
            let paid = usize::try_from(num(&f, "Reserve"))
                .ok()
                .filter(|i| (STOCK..it.len()).contains(i))
                .and_then(|i| it[i].take());
            if placed {
                other_half(h, l, p, &st);
            } else {
                refund(h, l, from, paid);
                if let Some(Tag::List(more)) = get(&f, "Paid") {
                    for t in more.iter() {
                        let s = stack(h, Some(t));
                        refund(h, l, from, s);
                    }
                }
            }
        }
    }
    d.insert("Flight".into(), Tag::List(remaining.clone().into()));
    let Some(s) = it[0]
        .as_ref()
        .filter(|s| s.item().id(h) == sch::BLUEPRINT)
        .cloned()
    else {
        if it[1].is_none() {
            set(d, "Status", 0);
        }
        set(d, "State", IDLE);
        set(d, "Index", 0);
        set(d, "Total", 0);
        return;
    };
    paper_tick(h, l, from, d, it, &s);
    if num(d, "State") == IDLE {
        // `resetPrinter`.
        if get(d, "Identity").is_some() {
            reset(d);
        }
        return;
    }
    let waiting = get(d, "Missing").is_some() || num(d, "Unloaded") != 0;
    if num(d, "State") == PAUSE && !waiting && num(d, "Fuel") > 0 {
        return;
    }
    let p = sch::placement(&s);
    let loaded = plan(h, l, from, &s);
    let ident = sch::content_key(&s).map(|(owner, digest)| {
        let text = format!("{owner:032x}:{digest}:{:?}:{}:{}", p.anchor, p.rot, p.mirror);
        Tag::String(text.as_str().into())
    });
    if ident.is_none() || get(d, "Identity") != ident.as_ref() {
        // `initializePrinter`.
        let stop = |d: &mut Compound, status: i32| {
            set(d, "State", IDLE);
            set(d, "Status", status);
        };
        let Some(ident) = ident else { return stop(d, 4) };
        if !p.deployed {
            return stop(d, 5);
        }
        let Some(plan) = loaded else {
            // Файла больше нет — «устарела», файл не прочитать — «несовместимые блоки»; чертёж
            // в обоих случаях становится пустым.
            let status = if sch::verified_bytes(&s, false).is_none() { EXPIRED } else { 12 };
            if ready_returns(h, it) {
                it[0] = None;
                it[1] = sawing::stack_of(h, sch::EMPTY, it[1].as_ref().map_or(1, |s| s.count() + 1));
            }
            return stop(d, status);
        };
        let far = IVec3::from_array(p.anchor).as_dvec3().distance(IVec3::from_array(from).as_dvec3()) >= 256.;
        if far {
            return stop(d, 6);
        }
        d.insert("Identity".into(), ident);
        set(d, "Index", 0);
        set(d, "Total", plan.data.cells.len() as i32);
        set(d, "State", PAUSE);
        set(d, "Status", READY);
        return;
    }
    let Some(plan) = loaded else {
        set(d, "State", IDLE);
        set(d, "Status", 12);
        return;
    };
    let mut cursor = num(d, "Index").max(0) as usize;
    let cd = num(d, "Cooldown");
    if cd > 0 {
        set(d, "Cooldown", cd - 1);
        return;
    }
    if creative {
        set(d, "Fuel", 0);
        if d.remove(&"Missing".into()).is_some() {
            set(d, "State", RUN);
        }
    } else if num(d, "Fuel") <= 0 {
        set(d, "State", PAUSE);
        set(d, "Status", 7);
        return;
    }
    let blocks = plan.data.cells.len();
    if cursor >= blocks + plan.data.glue.len() {
        return finish(h, l, from, d, it);
    }
    let Some(reserve) = (STOCK..it.len()).find(|&i| it[i].is_none()) else {
        return;
    };
    if remaining.len() >= 32 {
        return;
    }
    let mut fuel = num(d, "Fuel").clamp(0, cfg::SCHEMATICANNON_SHOTS_PER_GUNPOWDER.get());
    for _ in 0..1000 {
        let Some(&(pos, st, air)) = plan.data.cells.get(cursor) else {
            // `PrintStage.ENTITIES`: the glue comes once the blocks stand.
            let Some(g) = plan.data.glue.get(cursor - blocks) else {
                set(d, "Fuel", fuel);
                return finish(h, l, from, d, it);
            };
            if !remaining.is_empty() {
                break;
            }
            let pos = ((g.lo + g.hi) / 2).to_array();
            let id = glue_item(g);
            if !in_range(from, pos) || !l.is_loaded(h, pos) {
                cursor += 1;
                continue;
            }
            let tool = sawing::stack_of(h, id, 1).and_then(|s| tags(h, &s));
            if !creative && !wear(h, l, from, id) {
                if skip {
                    set(d, "Status", SKIPPING);
                    if d.remove(&"Missing".into()).is_some() {
                        set(d, "State", RUN);
                    }
                    cursor += 1;
                    continue;
                }
                if let Some(t) = tool {
                    d.insert("Missing".into(), t);
                }
                set(d, "Status", 9);
                set(d, "State", PAUSE);
                break;
            }
            d.remove(&"Missing".into());
            let mut f = Compound::new();
            f.insert("Pos".into(), io::list_xyz(pos));
            f.insert("Glue".into(), Tag::String(g.tag().as_str().into()));
            if let Some(t) = tool {
                f.insert("Render".into(), t);
            }
            let total = flight(from, pos);
            set(&mut f, "Left", total);
            set(&mut f, "Total", total);
            remaining.push(Tag::Compound(f));
            d.insert("Target".into(), io::list_xyz(pos));
            if !creative {
                fuel -= 1;
            }
            set(d, "State", RUN);
            set(d, "Status", 10);
            set(d, "Cooldown", cfg::SCHEMATICANNON_DELAY.get());
            crate::sounds::play(h, l, "create:schematicannon_launch_block", IVec3::from_array(from).as_dvec3().to_array(), mod_api::SoundSource::Blocks, 1., 1.);
            cursor += 1;
            break;
        };
        if !l.is_loaded(h, pos) {
            set(d, "Unloaded", 1);
            set(d, "Status", 8);
            set(d, "State", PAUSE);
            break;
        }
        if num(d, "Unloaded") != 0 {
            set(d, "Unloaded", 0);
            set(d, "State", RUN);
        }
        let name = h.block_state_string(st).unwrap_or_default();
        let old = sch::state(h, l, pos);
        let settings_of = plan.data.data.get(&pos);
        let required = if air { None } else { cost(h, &name, st, settings_of) };
        if name.is_empty()
            || !in_range(from, pos)
            || !printable(&name)
            || name == old
            || !valid_destination(h, l, pos, replace_be)
            || !mode(
                settings & 3,
                air,
                normal(&name),
                l.is_redstone_conductor(h, pos).unwrap_or(true),
            )
            || !air && required.is_none()
        {
            set(d, "Status", SEARCHING);
            cursor += 1;
            continue;
        }
        let required = required.unwrap_or_default();
        let lacks = if creative { None } else { required.iter().find(|(id, n)| stock(h, l, from, id) < *n).cloned() };
        if let Some((lacks, _)) = lacks {
            if skip {
                set(d, "Status", SKIPPING);
                if d.remove(&"Missing".into()).is_some() {
                    set(d, "State", RUN);
                }
                cursor += 1;
                continue;
            }
            if let Some(t) = sawing::stack_of(h, &lacks, 1).and_then(|s| tags(h, &s)) {
                d.insert("Missing".into(), t);
            }
            set(d, "Status", 9);
            set(d, "State", PAUSE);
            break;
        }
        d.remove(&"Missing".into());
        let mut paid = vec![];
        if !creative {
            for (id, n) in &required {
                for _ in 0..*n {
                    paid.extend(neighbor(h, l, from, id));
                }
            }
        }
        let mut paid = paid.into_iter();
        let total = flight(from, pos);
        let mut f = Compound::new();
        f.insert("Pos".into(), io::list_xyz(pos));
        let belt = kinetics::parse_belt(&name);
        let load = belt.filter(schematic_data::last_of_belt).and_then(|b| belt_load(h, &plan, pos, b));
        let sent = belt.filter(|_| load.is_none()).map_or(name, |b| schematic_data::shaft_of_belt(&b));
        f.insert("Block".into(), Tag::String(sent.as_str().into()));
        f.insert("Before".into(), Tag::String(old.as_str().into()));
        if let Some(c) = settings_of.filter(|_| belt.is_none()) {
            f.insert("Data".into(), Tag::Compound(c.clone()));
        }
        if let Some(item) = paid.next() {
            if let Some(t) = tags(h, &item) {
                f.insert("Render".into(), t);
            }
            it[reserve] = Some(item);
            set(&mut f, "Reserve", reserve as i32);
        }
        if let Some(rows) = load {
            f.insert("Belt".into(), rows);
            if let Some(t) = sawing::stack_of(h, "create:belt_connector", 1).and_then(|s| tags(h, &s)) {
                f.insert("Render".into(), t);
            }
        }
        // Blocks made of several items: the others travel along.
        let more: Vec<Tag> = paid.filter_map(|s| tags(h, &s)).collect();
        if !more.is_empty() {
            f.insert("Paid".into(), Tag::List(more.into_iter().collect()));
        }
        set(&mut f, "Left", total);
        set(&mut f, "Total", total);
        remaining.push(Tag::Compound(f));
        d.insert("Target".into(), io::list_xyz(pos));
        if !creative {
            fuel -= 1;
        }
        set(d, "State", RUN);
        set(d, "Status", if air { CLEARING } else { 10 });
        set(d, "Cooldown", cfg::SCHEMATICANNON_DELAY.get());
        crate::sounds::play(h, l, "create:schematicannon_launch_block", IVec3::from_array(from).as_dvec3().to_array(), mod_api::SoundSource::Blocks, 1., 1.);
        cursor += 1;
        break;
    }
    d.insert("Flight".into(), Tag::List(remaining.into()));
    set(d, "Fuel", fuel);
    set(d, "Index", cursor as i32);
}
struct Cannon;
#[mod_api::horizon_part]
impl BlockPart for Cannon {
    fn use_without_item(
        &self,
        h: &mut dyn ServerHost,
        e: &mut mod_api::UseWithoutItemEvent<'_>,
    ) -> Option<InteractionResult> {
        sch::open(h, e.click, SLOTS as u32)
    }
}
#[mod_api::horizon_part]
impl BlockEntityPart for Cannon {
    fn block_entity_ticks(&self, _: &dyn Host, e: &mut mod_api::BlockEntityTicksEvent<'_>) {
        e.ticks = true;
    }
    fn block_entity_tick(&self, h: &mut dyn ServerHost, e: &mut mod_api::BlockEntityTickEvent<'_>) {
        *e.reply = mod_api::BlockEntityTickReply::Unchanged;
        let Some(l) = dimension(h) else { return };
        if e.entity.items.len() != SLOTS {
            return;
        }
        let before = data(&e.entity.nbt);
        let mut n = before.clone();
        if get(&n, "Settings").is_none() {
            set(&mut n, "Settings", 2);
        }
        step(h, l, e.pos, &mut n, &mut e.entity.items);
        if n != before {
            e.entity.nbt.insert(STATE.into(), Tag::Compound(n.clone()));
            *e.reply = mod_api::BlockEntityTickReply::Changed;
            h.block_entity_sync(e.pos);
        }
    }
    fn block_entity_update_tag(
        &self,
        e: &mut mod_api::BlockEntityUpdateTagEvent<'_>,
    ) -> Option<Compound> {
        Some(Compound::from_iter([(
            STATE.into(),
            Tag::Compound(data(&e.entity.nbt)),
        )]))
    }
    fn menu_button(&self, h: &mut dyn ServerHost, e: &mut mod_api::MenuButtonEvent<'_>) {
        let Some(p) = h.player(e.context.player) else {
            return;
        };
        if p.is_spectator(h) == Some(true) || p.may_build(h) != Some(true) {
            return;
        }
        let mut n = data(&e.entity.nbt);
        let op = e.context.id;
        let s = num(&n, "Settings");
        match op {
            0..=3 => set(&mut n, "Settings", (s & !3) | op),
            4 => set(&mut n, "Settings", s ^ 4),
            5 => set(&mut n, "Settings", s ^ 8),
            6 => {
                set(&mut n, "State", RUN);
                set(&mut n, "Status", 1);
            }
            7 => {
                set(&mut n, "State", PAUSE);
                set(&mut n, "Status", 2);
            }
            8 => {
                set(&mut n, "State", IDLE);
                set(&mut n, "Status", 3);
                set(&mut n, "Index", 0);
                set(&mut n, "Total", 0);
            }
            _ => return,
        }
        e.entity.nbt.insert(STATE.into(), Tag::Compound(n));
        h.block_entity_sync(e.context.pos);
    }
    fn screen(&self, _: &dyn Host, _: &mut mod_api::ScreenEvent<'_>) -> Option<mod_api::Screen> {
        Some(mod_api::Screen {
            width: 213.,
            height: 251.,
            slots: vec![
                Some([15., 65.]),
                Some([171., 65.]),
                Some([134., 19.]),
                Some([174., 19.]),
                Some([15., 19.]),
            ]
            .into_iter()
            .chain((STOCK..SLOTS).map(|_| None))
            .collect(),
            inventory_x: 37.,
            inventory_y: 161.,
            own_labels: true,
            own_background: true,
            recipe_book: None,
            recipe_book_toggle: None,
        })
    }
    fn screen_draw(&self, h: &dyn ClientHost, e: &mut mod_api::ScreenDrawEvent<'_>) {
        crate::schematic_ui::cannon(h, e);
    }
    fn block_entity_submit(&self, h: &dyn ClientHost, e: &mut mod_api::BlockEntitySubmitEvent<'_>) {
        let n = data(&e.entity.nbt);
        let (yaw, pitch) = if let Some(p) = get(&n, "Target").and_then(io::xyz) {
            let d = IVec3::from_array(p).as_dvec3() - IVec3::from_array(e.pos).as_dvec3();
            let dist = d.x.hypot(d.z);
            (
                d.x.atan2(d.z).to_degrees() as f32 + 90.,
                (dist.atan2(3. * d.y + 2. * dist).to_degrees() + 10.) as f32,
            )
        } else {
            (num(&n, "Yaw") as f32 + 90., 40.)
        };
        let opts = mod_api::TerrainModelOptions::default()
            .with_material(mod_api::TerrainMaterial::CutoutMipped);
        if let Some(m) = create::model_ref(MODEL) {
            e.draw.push();
            e.draw.rotate_about([0., 1., 0.], yaw, [0.5, 0., 0.5]);
            let _ = crate::create::terrain(&mut *e.draw, m, opts.clone());
            e.draw.pop();
        }
        if let Some(m) = create::model_ref(PIPE) {
            e.draw.push();
            e.draw
                .rotate_about([0., 1., 0.], yaw, [0.5, 15. / 16., 0.5]);
            e.draw
                .rotate_about([0., 0., 1.], pitch, [0.5, 15. / 16., 0.5]);
            let _ = crate::create::terrain(&mut *e.draw, m, opts);
            e.draw.pop();
        }
        if let Some(Tag::List(items)) = get(&n, "Flight") {
            for t in items.iter().take(32) {
                let Some(p) = t.get("Pos").and_then(io::xyz) else {
                    continue;
                };
                let Some(item) = stack(h, t.get("Render")).or_else(|| {
                    io::string(t.get("Block"))
                        .and_then(|s| h.block_state_id(&s))
                        .and_then(|s| sch::mat(h, s))
                }) else {
                    continue;
                };
                let total = io::int(t.get("Total")).unwrap_or(1).max(1) as f32;
                let left = io::int(t.get("Left")).unwrap_or(0) as f32;
                let f = (1. - (left - e.draw.partial()) / total).clamp(0., 1.);
                let [x, y, z] = (IVec3::from_array(p) - IVec3::from_array(e.pos))
                    .as_vec3()
                    .to_array();
                e.draw.push();
                e.draw.translate([
                    0.5 + x * f,
                    1. + y * f + f * (1. - f) * x.hypot(z),
                    0.5 + z * f,
                ]);
                e.draw.scale([0.35; 3]);
                let _ = e
                    .draw
                    .item(&item, mod_api::ItemDisplayContext::Ground, None, 0);
                e.draw.pop();
            }
        }
    }
}
pub fn register(r: &mut dyn Registrar) {
    let ty = r
        .block_entity_type(sch::CANNON)
        .blocks(&[sch::CANNON])
        .build();
    let _ = r.block_entity_part(&ty, Cannon);
}
pub fn number(c: &Compound, k: &str) -> i32 {
    num(c, k)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn four_replacement_options_respect_air_and_nonconducting_targets() {
        assert!(!mode(0, false, true, true));
        assert!(mode(0, false, false, false));
        assert!(!mode(1, false, false, true));
        assert!(mode(1, false, true, true));
        assert!(mode(2, false, false, true));
        assert!(!mode(2, true, true, false));
        assert!(mode(3, true, false, true));
    }
}
