//! Create 6.0.10 (MIT): SchematicTableBlock/Entity/Menu/Screen, SchematicItem,
//! SchematicUploadPacket, SchematicSyncPacket, PlacementToolBase and DeployTool.
use super::*;
use crate::schematic_io as io;
use mod_api::{
    BlockEntityPart, BlockEntityRef, BlockPart, BlockUpdateFlags, Compound, HostTransaction,
    InteractionResult, ItemStack, LivingRef, MenuPart, PayloadCodec, Tag, Text,
};
pub const TABLE: &str = "create:schematic_table";
pub const CANNON: &str = "create:schematicannon";
pub const EMPTY: &str = "create:empty_schematic";
pub const QUILL: &str = "create:schematic_and_quill";
pub const BLUEPRINT: &str = "create:schematic";
pub const FILE: &str = "create:schematic_file";
const OWNER: &str = "create:schematic_owner";
pub const BOUNDS: &str = "create:schematic_bounds";
const ANCHOR: &str = "create:schematic_anchor";
const ROT: &str = "create:schematic_rotation";
const MIRROR: &str = "create:schematic_mirror";
const DEPLOYED: &str = "create:schematic_deployed";
const HASH: &str = "physblock:schematic_digest";
pub const TYPES: [&str; 8] = [FILE, OWNER, BOUNDS, ANCHOR, ROT, MIRROR, DEPLOYED, HASH];
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct Message {
    pub kind: u8,
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub a: i32,
    pub b: i32,
    pub name: String,
    pub bytes: Vec<u8>,
}
pub static SEND: OnceLock<ToServer<Message>> = OnceLock::new();
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Placement {
    pub anchor: [i32; 3],
    pub rot: u8,
    pub mirror: u8,
    pub deployed: bool,
}
const ROTATION: [&str; 4] = [
    "none",
    "clockwise_90",
    "clockwise_180",
    "counterclockwise_90",
];
const MIRRORS: [&str; 3] = ["none", "left_right", "front_back"];
fn own(s: &ItemStack, k: &str) -> Option<Tag> {
    crate::package::own(s, k)
}
fn sown(s: &ItemStack, k: &str) -> Option<String> {
    io::string(own(s, k).as_ref())
}
pub fn bounds(s: &ItemStack) -> Option<[i32; 3]> {
    io::xyz(&own(s, BOUNDS)?)
}
pub fn placement(s: &ItemStack) -> Placement {
    Placement {
        anchor: own(s, ANCHOR)
            .as_ref()
            .and_then(io::xyz)
            .unwrap_or_default(),
        rot: sown(s, ROT)
            .and_then(|v| ROTATION.iter().position(|&s| s == v))
            .unwrap_or(0) as u8,
        mirror: sown(s, MIRROR)
            .and_then(|v| MIRRORS.iter().position(|&s| s == v))
            .unwrap_or(0) as u8,
        deployed: matches!(own(s, DEPLOYED), Some(Tag::Byte(1))),
    }
}
pub fn set_placement(s: &mut ItemStack, p: Placement) {
    let c = Compound::from_iter([
        (ANCHOR.into(), io::list_xyz(p.anchor)),
        (DEPLOYED.into(), Tag::Byte(i8::from(p.deployed))),
        (ROT.into(), Tag::String(ROTATION[p.rot as usize].into())),
        (
            MIRROR.into(),
            Tag::String(MIRRORS[p.mirror as usize].into()),
        ),
    ]);
    let _ = s.apply_components(&c);
}
pub fn content_key(s: &ItemStack) -> Option<(u128, String)> {
    let o = u128::from_str_radix(&sown(s, OWNER)?, 16).ok()?;
    let d = sown(s, HASH)?;
    io::address(&d)?;
    Some((o, d))
}
pub fn verified_bytes(s: &ItemStack, client: bool) -> Option<Vec<u8>> {
    let (o, d) = content_key(s)?;
    if !client {
        return io::uploaded(o, &d);
    }
    let b = io::read(&sown(s, FILE)?)?;
    (io::digest(&b) == d).then_some(b)
}
pub fn create_item(
    h: &dyn Host,
    n: &str,
    id: u128,
    t: &io::Template,
    b: &[u8],
) -> Option<ItemStack> {
    let mut s = crate::sawing::stack_of(h, BLUEPRINT, 1)?;
    let owner = format!("{id:032x}");
    let c = Compound::from_iter([
        (FILE.into(), Tag::String(n.into())),
        (OWNER.into(), Tag::String(owner.as_str().into())),
        (BOUNDS.into(), io::list_xyz(t.size)),
        (HASH.into(), Tag::String(io::digest(b).as_str().into())),
    ]);
    s.apply_components(&c).ok()?;
    set_placement(&mut s, Placement::default());
    Some(s)
}
// Rotation/Mirror are about the StructureTemplate's local origin; the anchor is the
// resulting local [0,0,0] in the world. States use the engine's vanilla transforms.
pub fn transform(p: Placement, cell: [i32; 3]) -> Option<[i32; 3]> {
    let [mut x, y, mut z] = cell;
    if p.mirror == 1 {
        z = z.checked_neg()?;
    }
    if p.mirror == 2 {
        x = x.checked_neg()?;
    }
    let [x, z] = match p.rot {
        1 => [z.checked_neg()?, x],
        2 => [x.checked_neg()?, z.checked_neg()?],
        3 => [z, x.checked_neg()?],
        _ => [x, z],
    };
    Some([
        p.anchor[0].checked_add(x)?,
        p.anchor[1].checked_add(y)?,
        p.anchor[2].checked_add(z)?,
    ])
}
pub fn model_state(h: &dyn Host, s: &str, p: Placement) -> Option<BlockState> {
    let text = h.block_state_string(schematic_data::known(h, s)?)?;
    let st = mirror_state(&text, p.mirror);
    h.block_state_id(&crate::rotate_state_string(&st, (4 - p.rot) % 4))
}

pub(crate) fn mirror_state(s: &str, mirror: u8) -> String {
    if mirror == 0 {
        return s.into();
    }
    let Some((id, kvs)) = s.split_once('[') else {
        return s.into();
    };
    let axis = if mirror == 1 {
        ["north", "south"]
    } else {
        ["west", "east"]
    };
    let flip = |n: &str| {
        if n == axis[0] {
            axis[1].to_owned()
        } else if n == axis[1] {
            axis[0].to_owned()
        } else {
            n.to_owned()
        }
    };
    let props = kvs
        .trim_end_matches(']')
        .split(',')
        .filter_map(|v| v.split_once('='))
        .map(|(k, v)| {
            let value = match k {
                "facing" | "horizontal_facing" => flip(v),
                "rotation" => v
                    .parse::<i32>()
                    .map(|n| ((if mirror == 1 { 8 } else { 16 } - n).rem_euclid(16)).to_string())
                    .unwrap_or_else(|_| v.into()),
                "hinge" => {
                    if v == "left" {
                        "right".into()
                    } else {
                        "left".into()
                    }
                }
                "shape" if v.ends_with("_left") || v.ends_with("_right") => v
                    .replace("_left", "_TMP")
                    .replace("_right", "_left")
                    .replace("_TMP", "_right"),
                "shape" if id.ends_with("rail") => {
                    if let Some((a, b)) = v.split_once('_') {
                        if plotsrv::direction_named(a).is_some()
                            && plotsrv::direction_named(b).is_some()
                        {
                            let a = flip(a);
                            let b = flip(b);
                            if a == "west" || a == "east" {
                                format!("{b}_{a}")
                            } else {
                                format!("{a}_{b}")
                            }
                        } else if a == "ascending" {
                            format!("ascending_{}", flip(b))
                        } else {
                            v.into()
                        }
                    } else {
                        v.into()
                    }
                }
                _ => v.into(),
            };
            format!("{}={value}", flip(k))
        })
        .collect::<Vec<_>>();
    format!("{id}[{}]", props.join(","))
}
fn pos_close(a: [f64; 3], b: [i32; 3], range: f64) -> bool {
    DVec3::from_array(a).distance_squared(crate::plot::seen_center(IVec3::from_array(b))) <= range * range
}
pub fn state(h: &dyn Host, l: LevelRef, p: [i32; 3]) -> String {
    crate::transport::state_at(h, l, IVec3::from_array(p))
}
pub fn air(s: &str) -> bool {
    matches!(
        kinetics::block_of(s),
        "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air"
    )
}
pub fn safe_source(s: &str) -> bool {
    let id = kinetics::block_of(s);
    !matches!(
        id,
        "minecraft:structure_void"
            | "minecraft:structure_block"
            | "minecraft:jigsaw"
            | "minecraft:barrier"
            | "minecraft:light"
            | "minecraft:bedrock"
            | "minecraft:spawner"
            | "minecraft:trial_spawner"
            | "minecraft:vault"
            | "minecraft:piston_head"
            | "minecraft:moving_piston"
            | "minecraft:nether_portal"
            | "minecraft:end_portal"
            | "minecraft:end_gateway"
    ) && !id.contains("command_block")
        && !id.contains("double_plant")
}
pub fn protected(h: &dyn Host, l: LevelRef, p: [i32; 3], s: &str) -> bool {
    !safe_source(s) || h.block_entity(l, p).is_some()
}
pub fn mat(h: &dyn Host, s: BlockState) -> Option<ItemStack> {
    let k = h.block_item(s.block())?;
    (k.id(h) != "minecraft:air")
        .then(|| ItemStack::new(k, 1))
        .flatten()
}
pub fn takes(block: &str, sneak: bool) -> bool {
    matches!(kinetics::block_of(block), TABLE | CANNON) && !sneak
}
pub(crate) fn menu_ready(h: &mut dyn ServerHost, be: BlockEntityRef, n: u32) -> bool {
    let Ok(v) = be.item_slot(h, n - 1) else {
        return false;
    };
    if v.is_some() {
        return true;
    }
    let Some(temp) = crate::sawing::stack_of(h, "minecraft:stone", 1) else {
        return false;
    };
    h.transaction(|h, tx| {
        if be.set_item_slot(h, tx, n - 1, Some(temp)) != Ok(true)
            || be.set_item_slot(h, tx, n - 1, None) != Ok(true)
            || be.item_slot(h, n - 1) != Ok(None)
        {
            return Err(());
        }
        Ok(true)
    })
    .unwrap_or(false)
}
pub fn open(
    h: &mut dyn ServerHost,
    c: &mod_api::BlockClick<'_>,
    n: u32,
) -> Option<InteractionResult> {
    let p = h.player(c.player)?;
    let l = p.level(h)?;
    if !takes(
        &state(h, l, c.pos),
        p.entity().is_shift_key_down(h) == Some(true),
    ) {
        return None;
    }
    let be = h.block_entity(l, c.pos)?;
    if menu_ready(h, be, n) {
        let _ = p.open_menu(h, be);
    }
    Some(InteractionResult::Success)
}
pub fn active_menu(
    h: &dyn Host,
    p: PlayerRef,
    id: &str,
) -> Option<(LevelRef, [i32; 3], BlockEntityRef, mod_api::MenuRef)> {
    use mod_api::MenuSlotBacking;
    let m = p.container_menu(h)?;
    if m.kind(h)?.as_deref() != Some(id) {
        return None;
    }
    let MenuSlotBacking::BlockEntity { level, pos, .. } = m.slot_backing(h, 0)? else {
        return None;
    };
    if p.level(h)? != level
        || kinetics::block_of(&state(h, level, pos)) != id
        || !pos_close(p.entity().eye_position(h)?, pos, 12.)
    {
        return None;
    }
    Some((level, pos, h.block_entity(level, pos)?, m))
}
struct Incoming {
    uid: u128,
    msg: Message,
}
static INCOMING: Mutex<Vec<Incoming>> = Mutex::new(Vec::new());
pub fn queue(uid: u128, m: Message) {
    if m.bytes.len() > io::chunk() || m.name.len() > 180 {
        return;
    }
    let mut q = INCOMING.lock().unwrap_or_else(|e| e.into_inner());
    if q.len() < 512 && q.iter().filter(|p| p.uid == uid).count() < 24 {
        q.push(Incoming { uid, msg: m });
    }
}
struct Upload {
    item: ItemStack,
    pos: [i32; 3],
    level: LevelRef,
    menu: mod_api::MenuRef,
    be: BlockEntityRef,
    until: u64,
    name: String,
    size: usize,
    data: Vec<u8>,
}
static UP: LazyLock<Mutex<HashMap<u128, Upload>>> = LazyLock::new(Default::default);
fn text(h: &mut dyn ServerHost, p: PlayerRef, k: &str) {
    let _ = p.action_bar(h, Text::translate(format!("create.schematics.{k}"), vec![]));
}
fn positive_size(n: i32) -> Option<usize> {
    (1..=io::max() as i32).contains(&n).then_some(n as usize)
}
fn table_input(h: &dyn Host, be: BlockEntityRef) -> Option<ItemStack> {
    if be.item_slot(h, 1).ok()?.is_some() {
        return None;
    }
    let s = be.item_slot(h, 0).ok()??;
    matches!(s.item().id(h).as_str(), EMPTY | QUILL | BLUEPRINT).then_some(s)
}
fn upl(h: &mut dyn ServerHost, p: PlayerRef, now: u64, m: Message) {
    if p.may_build(h) != Some(true) {
        drop_upload(p.uuid());
        return;
    }
    let Some((l, pos, be, menu)) = active_menu(h, p, TABLE) else {
        drop_upload(p.uuid());
        return;
    };
    let uid = p.uuid();
    let mut ups = UP.lock().unwrap_or_else(|e| e.into_inner());
    match m.kind {
        0 => {
            let Some(n) = positive_size(m.a) else { return };
            if !io::name(&m.name) || ups.len() >= 32 {
                return;
            }
            let Some(item) = table_input(h, be) else {
                return;
            };
            ups.insert(
                uid,
                Upload {
                    item,
                    pos,
                    level: l,
                    menu,
                    be,
                    until: now + cfg::SCHEMATIC_IDLE_TIMEOUT.get() as u64,
                    name: m.name,
                    size: n,
                    data: Vec::with_capacity(n),
                },
            );
        }
        1 => {
            let Some(u) = ups
                .get_mut(&uid)
                .filter(|u| u.pos == pos && u.level == l && u.menu == menu && u.be == be)
            else {
                return;
            };
            if u.data.len() != m.a as usize
                || u.data.len() + m.bytes.len() > u.size
                || m.bytes.is_empty()
            {
                ups.remove(&uid);
                return;
            }
            u.data.extend(m.bytes);
            u.until = now + cfg::SCHEMATIC_IDLE_TIMEOUT.get() as u64;
        }
        2 => {
            let Some(u) = ups.remove(&uid).filter(|u| {
                u.pos == pos
                    && u.level == l
                    && u.menu == menu
                    && u.be == be
                    && u.data.len() == u.size
            }) else {
                return;
            };
            drop(ups);
            let Some(t) = io::decode(&u.data) else {
                text(h, p, "wrongFormat");
                return;
            };
            // `NbtUtils.readBlockState`: an unknown block is air, an unknown property is left out. Neither
            // makes the file unusable.
            for s in t.palette.iter().filter(|s| h.block_state_id(s).is_none()) {
                let used = schematic_data::known(h, s).and_then(|b| h.block_state_string(b));
                eprintln!("physblock: schematic {}: {s} becomes {}", u.name, used.as_deref().unwrap_or("air"));
            }
            if table_input(h, be) != Some(u.item) {
                return;
            }
            let Some(out) = create_item(h, &u.name, uid, &t, &u.data) else {
                return;
            };
            if !io::write(uid, &io::digest(&u.data), &u.data) {
                text(h, p, "uploadTooLarge");
                return;
            }
            let ok = h
                .transaction(|h, tx| {
                    if be.set_item_slot(h, tx, 1, Some(out)) != Ok(true)
                        || be.set_item_slot(h, tx, 0, None) != Ok(true)
                    {
                        return Err(());
                    }
                    Ok(true)
                })
                .unwrap_or(false);
            if ok {
                let _ = be.set_changed(h);
            }
        }
        _ => {}
    }
}
pub fn tick(h: &mut dyn ServerHost, l: LevelRef, now: u64) {
    let work = {
        let mut q = INCOMING.lock().unwrap_or_else(|e| e.into_inner());
        let (work, keep): (Vec<_>, Vec<_>) = std::mem::take(&mut *q).into_iter().partition(|v| {
            h.player(v.uid)
                .and_then(|p| p.level(h))
                .is_none_or(|w| w == l)
        });
        *q = keep;
        work
    };
    UP.lock()
        .unwrap_or_else(|e| e.into_inner())
        .retain(|id, u| {
            u.level != l
                || (u.until >= now
                    && h.player(*id).is_some_and(|p| {
                        p.may_build(h) == Some(true)
                            && active_menu(h, p, TABLE)
                                .is_some_and(|(_, _, be, m)| be == u.be && m == u.menu)
                    }))
        });
    for v in work {
        let Some(p) = h.player(v.uid) else { continue };
        if p.is_spectator(h) == Some(true) {
            continue;
        }
        match v.msg.kind {
            0..=2 => upl(h, p, now, v.msg),
            3 | 4 => adjust(h, p, l, v.msg),
            5 => export(h, p, l, v.msg),
            _ => {}
        }
    }
}
pub fn clear() {
    INCOMING.lock().unwrap_or_else(|e| e.into_inner()).clear();
    UP.lock().unwrap_or_else(|e| e.into_inner()).clear();
}
pub fn range_ok(l: LevelRef, h: &dyn Host, a: [i32; 3]) -> bool {
    !crate::plot::in_area(a[0], a[2])
        && a[0].unsigned_abs() < 29_999_000
        && a[2].unsigned_abs() < 29_999_000
        && (-2032..=2032).contains(&a[1])
        && l.is_loaded(h, a)
        && l.world_border(h)
            .is_some_and(|[min_x, min_z, max_x, max_z]| {
                a[0] as f64 >= min_x
                    && a[2] as f64 >= min_z
                    && (a[0] as f64) < max_x
                    && (a[2] as f64) < max_z
            })
}
fn adjust(h: &mut dyn ServerHost, p: PlayerRef, l: LevelRef, m: Message) {
    if p.may_build(h) != Some(true) {
        return;
    }
    let r = LivingRef::new(p.entity());
    let Some(mut s) = r
        .hand_item(h, Hand::Main)
        .filter(|s| s.item().id(h) == BLUEPRINT && sown(s, FILE).is_some())
    else {
        return;
    };
    let a = [m.x, m.y, m.z];
    if !range_ok(l, h, a)
        || !p
            .entity()
            .eye_position(h)
            .is_some_and(|eye| pos_close(eye, a, 128.))
    {
        return;
    }
    if !(0..4).contains(&m.a) || !(0..3).contains(&m.b) {
        return;
    }
    let pstate = Placement {
        anchor: a,
        rot: m.a as u8,
        mirror: m.b as u8,
        deployed: true,
    };
    if m.kind == 3 {
        set_placement(&mut s, pstate);
        let _ = r.set_hand_item(h, Hand::Main, Some(s));
        return;
    }
    if p.is_creative(h) != Some(true) || placement(&s) != pstate {
        return;
    }
    let Some(t) = verified_bytes(&s, false).and_then(|b| io::decode(&b)) else {
        return;
    };
    let Some(plan) = project(h, &t, pstate) else {
        return;
    };
    // `SchematicPlacePacket`: a cell that cannot be replaced is left as it is, the rest is printed.
    for &(pos, st, is_air) in &plan.cells {
        if is_air && !cfg::CREATIVE_PRINT_INCLUDES_AIR.get() || !range_ok(l, h, pos) || !safe_source(&state(h, l, pos)) {
            continue;
        }
        put(h, l, pos, st, plan.data.get(&pos));
    }
    if let Some(dim) = l.dimension().id(h) {
        for g in &plan.glue {
            if range_ok(l, h, g.lo.to_array()) && range_ok(l, h, g.hi.to_array()) {
                create::add_glue(h, &dim, *g);
            }
        }
    }
}
pub fn project(
    h: &dyn Host,
    t: &io::Template,
    p: Placement,
) -> Option<Projection> {
    let states = t
        .palette
        .iter()
        .map(|s| {
            if safe_source(s) {
                model_state(h, &schematic_data::settled(s), p)
            } else {
                None
            }
        })
        .collect::<Vec<_>>();
    let mut out = Projection::default();
    for &(q, i) in &t.blocks {
        if let Some(s) = states[i] {
            let at = transform(p, q)?;
            out.cells.push((at, s, air(&t.palette[i])));
            if let Some(c) = t.data.get(&q).and_then(|c| schematic_data::safe(h, kinetics::block_of(&t.palette[i]), c)) {
                out.data.insert(at, schematic_data::turned(c, p));
            }
        }
    }
    // `SchematicPrinter`: layer by layer, what hangs on other blocks last.
    out.cells.sort_by_cached_key(|&([x, y, z], s, _)| {
        (h.block_state_string(s).is_some_and(|s| schematic_data::deferred(&s)), y, z, x)
    });
    out.glue = t.glue.iter().filter_map(|g| schematic_data::placed_glue(g, p)).collect();
    Some(out)
}
/// A schematic where it stands: its blocks in the order of printing, their settings and the glue.
#[derive(Default)]
pub struct Projection {
    pub cells: Vec<([i32; 3], BlockState, bool)>,
    pub data: HashMap<[i32; 3], Compound>,
    pub(crate) glue: Vec<create::GlueBox>,
}
/// `BlockHelper.placeSchematicBlock`: the block and its settings.
pub fn put(h: &mut dyn ServerHost, l: LevelRef, at: [i32; 3], st: BlockState, data: Option<&Compound>) -> bool {
    let placed = l.set_block(h, at, st, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS) == Ok(true);
    if let Some(c) = data.filter(|_| placed) {
        if h.block_entity(l, at).is_some_and(|b| b.merge_data(h, c.clone()).is_ok()) {
            h.block_entity_sync(at);
        }
    }
    placed
}

pub fn signature(s: &ItemStack) -> Option<i32> {
    let (_, d) = content_key(s)?;
    u32::from_str_radix(&d[..8], 16).ok().map(|x| x as i32)
}
pub fn drop_upload(id: u128) {
    UP.lock().unwrap_or_else(|e| e.into_inner()).remove(&id);
}

pub fn capture(h: &dyn Host, l: LevelRef, a: [i32; 3], b: [i32; 3], glue: &[create::GlueBox]) -> Option<io::Template> {
    let x = IVec3::from_array(a);
    let y = IVec3::from_array(b);
    let x0 = x.min(y);
    let y0 = x.max(y);
    let size = y0.checked_sub(x0)?.checked_add(IVec3::ONE)?;
    if size.min_element() < 1
        || size.max_element() > 1024
        || (i64::from(size.x) * i64::from(size.y) * i64::from(size.z)) > 65536
    {
        return None;
    }
    let mut data = std::collections::BTreeMap::new();
    let mut blocks = vec![];
    let mut map = HashMap::new();
    let mut palette = vec![];
    for w in 0..size.y {
        for j in 0..size.z {
            for i in 0..size.x {
                let rel = [i, w, j];
                let pos = (x0 + IVec3::from_array(rel)).to_array();
                if !l.is_loaded(h, pos) {
                    return None;
                }
                let st = state(h, l, pos);
                if !safe_source(&st) {
                    continue;
                }
                if let Some(c) = h.block_entity(l, pos).and_then(|b| b.data(h)).and_then(|c| schematic_data::safe(h, kinetics::block_of(&st), &c)) {
                    data.insert(rel, c);
                }
                let slot = *map.entry(st.clone()).or_insert_with(|| {
                    let i = palette.len();
                    palette.push(st);
                    i
                });
                blocks.push((rel, slot));
            }
        }
    }
    if palette.is_empty() || palette.len() > 8192 {
        return None;
    }
    Some(io::Template {
        size: size.to_array(),
        palette,
        blocks,
        version: 3955,
        data,
        glue: schematic_data::cropped(glue, x0, y0),
    })
}
fn export(h: &mut dyn ServerHost, p: PlayerRef, l: LevelRef, m: Message) {
    if !io::name(&m.name) || p.may_build(h) != Some(true) {
        return;
    }
    let Ok(ez): Result<[u8; 4], _> = m.bytes.try_into() else {
        return;
    };
    let a = [m.x, m.y, m.z];
    let b = [m.a, m.b, i32::from_le_bytes(ez)];
    let Some(eye) = p.entity().eye_position(h) else {
        return;
    };
    if !pos_close(eye, a, 96.)
        || !pos_close(eye, b, 96.)
        || !range_ok(l, h, a)
        || !range_ok(l, h, b)
    {
        return;
    }
    let live = LivingRef::new(p.entity());
    if live
        .hand_item(h, Hand::Main)
        .is_none_or(|s| s.item().id(h) != QUILL)
    {
        return;
    }
    let Some(dim) = l.dimension().id(h) else { return };
    let glue = create::glue_boxes(h, &dim);
    let Some(t) = capture(h, l, a, b, &glue) else { return };
    let Some(bytes) = io::encode(&t) else { return };
    let Some(s) = create_item(h, &m.name, p.uuid(), &t, &bytes) else {
        return;
    };
    if io::write(p.uuid(), &io::digest(&bytes), &bytes) {
        let _ = live.set_hand_item(h, Hand::Main, Some(s));
    }
}

struct Table;
#[mod_api::horizon_part]
impl BlockPart for Table {
    fn state_for_placement(
        &self,
        l: &dyn mod_api::LevelHost,
        e: &mut mod_api::StateForPlacementEvent<'_>,
    ) -> Option<Option<BlockState>> {
        let f = -crate::packager::ordered_by_nearest(e.context.yaw, 0.)[0];
        Some(l.block_state_id(&format!(
            "{TABLE}[facing={}]",
            crate::plotsrv::direction_name(f)
        )))
    }
    fn use_without_item(
        &self,
        h: &mut dyn ServerHost,
        e: &mut mod_api::UseWithoutItemEvent<'_>,
    ) -> Option<InteractionResult> {
        open(h, e.click, 2)
    }
}
#[mod_api::horizon_part]
impl BlockEntityPart for Table {
    fn screen(&self, _: &dyn Host, _: &mut mod_api::ScreenEvent<'_>) -> Option<mod_api::Screen> {
        Some(mod_api::Screen {
            width: 214.,
            height: 197.,
            slots: vec![Some([21., 59.]), Some([166., 59.])],
            inventory_x: 38.,
            inventory_y: 107.,
            own_labels: true,
            own_background: true,
            recipe_book: None,
            recipe_book_toggle: None,
        })
    }
    fn screen_draw(&self, h: &dyn ClientHost, e: &mut mod_api::ScreenDrawEvent<'_>) {
        crate::schematic_ui::table(h, e);
    }
}
struct Rules;
#[mod_api::horizon_part]
impl MenuPart for Rules {
    fn menu_slot_rules(&self, h: &dyn Host, e: &mut mod_api::MenuSlotRulesEvent<'_>) {
        if e.container != mod_api::item::menu::MenuContainer::Main {
            return;
        }
        let id = e.stack.item().id(h);
        e.may_place &= match (e.menu, e.slot) {
            (TABLE, 0) => matches!(id.as_str(), EMPTY | QUILL | BLUEPRINT),
            (CANNON, 0) => id == BLUEPRINT,
            (CANNON, 2) => matches!(
                id.as_str(),
                "minecraft:book" | "minecraft:written_book" | crate::clipboard::ID
            ),
            (CANNON, 4) => id == "minecraft:gunpowder",
            _ => false,
        };
    }
}
pub fn register(r: &mut dyn Registrar) {
    let ty = r.block_entity_type(TABLE).blocks(&[TABLE]).build();
    let _ = r.block_entity_part(&ty, Table);
    for (id, n) in [(TABLE, 2), (CANNON, crate::schematicannon::SLOTS)] {
        r.menu_part(id, Rules);
        let k = r.block_key(id);
        r.block_container(
            &k,
            mod_api::ModContainer {
                slots: n,
                faces: std::array::from_fn(|_| vec![]),
                inputs: vec![],
                outputs: vec![],
                menu: Some(id.into()),
            },
        );
    }
    crate::schematicannon::register(r);
    crate::schematic_ui::register(r);
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn coordinates_and_block_angles_are_consistent() {
        use mod_api::testing::FakeHost;
        let p = Placement {
            anchor: [10, 74, -15],
            rot: 1,
            mirror: 1,
            deployed: true,
        };
        assert_eq!(transform(p, [2, 3, 4]), Some([14, 77, -13]));
        assert_eq!(
            transform(
                Placement {
                    anchor: [i32::MAX, 0, 0],
                    ..Placement::default()
                },
                [1, 0, 0]
            ),
            None
        );
        let f = mirror_state("minecraft:rail[shape=north_east]", 1);
        assert_eq!(f, "minecraft:rail[shape=south_east]");
        let s = crate::rotate_state_string(
            &mirror_state("minecraft:oak_stairs[facing=south,shape=inner_left]", 1),
            3,
        );
        assert!(s.contains("facing=east") && s.contains("shape=inner_right"));
        let mut h = FakeHost::new();
        h.registries
            .resolve_items([mod_api::Identifier::parse(BLUEPRINT).unwrap()])
            .unwrap();
        let b = create_item(
            &h,
            "Fixture.nbt",
            34,
            &io::Template {
                size: [1, 1, 1],
                palette: vec![],
                blocks: vec![],
                version: 3955,
                data: Default::default(),
                glue: vec![],
            },
            b"test",
        )
        .unwrap();
        assert_eq!(bounds(&b), Some([1, 1, 1]));
        let mut b = ItemStack::from_nbt(&h, &b.to_nbt(&h).unwrap()).unwrap();
        set_placement(&mut b, p);
        assert_eq!(placement(&b), p);
    }
}
