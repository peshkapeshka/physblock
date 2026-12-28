//! Механический сборщик Create (MIT). MechanicalCrafterBlock, MechanicalCrafterBlockEntity,
//! MechanicalCrafterRenderer, RecipeGridHandler, MechanicalCraftingInput, CrafterHelper,
//! ConnectedInputHandler, EdgeInteractionBehaviour, EdgeInteractionHandler, EdgeInteractionRenderer,
//! AllBlocks, AllItems, AllPartialModels, AllSoundEvents, AllRecipeTypes, CRecipes,
//! Pointing (catnip, MIT). Свои механические рецепты мод не регистрирует.

use super::*;
use mod_api::{
    BlockEntityDrawContext, Compound, HostTransaction, ITEMS, Identifier, InteractionResult, ItemResource, ItemStack, ParticleKey,
    ParticleOptions, RecipeInput, ResourceHandler, Tag, Transaction,
};
use transport::{dir_of, facing_vec, state_at};

pub const ID: &str = "create:mechanical_crafter";
pub(crate) const RECIPE_KIND: &str = "create:mechanical_crafting";
const COVER: &str = "create:crafter_slot_cover";
const KEY: &str = "PbCrafter";
pub const ARROW: &str = "create:block/mechanical_crafter/arrow";
pub const BELT: &str = "create:block/mechanical_crafter/belt_animated";
pub const FRAME: &str = "create:block/mechanical_crafter/belt";
pub const LID: &str = "create:block/mechanical_crafter/lid";
const POINTS: [&str; 4] = ["up", "left", "down", "right"];
const SIDES: [IVec3; 6] = [IVec3::NEG_Y, IVec3::Y, IVec3::NEG_Z, IVec3::Z, IVec3::NEG_X, IVec3::X];
static CRIT: OnceLock<ParticleKey> = OnceLock::new();
static ITEM: OnceLock<ParticleKey> = OnceLock::new();

fn right(f: IVec3) -> IVec3 {
    IVec3::new(f.z, 0, -f.x)
}
fn pointing(face: IVec3, f: IVec3) -> usize {
    if face == IVec3::NEG_Y {
        0
    } else if face == IVec3::Y {
        2
    } else if (face.x - face.z > 0) == (f.x + f.z > 0) {
        1
    } else {
        3
    }
}
#[derive(Clone, Copy, Debug)]
struct Layout {
    front: IVec3,
    point: usize,
}
impl Layout {
    fn read(state: &str) -> Option<Self> {
        if kinetics::block_of(state) != ID {
            return None;
        }
        let value = kinetics::prop(state, "pointing")?;
        Some(Self {
            front: facing_vec(state)?,
            point: POINTS.iter().position(|p| *p == value)?,
        })
    }
    fn output(self) -> IVec3 {
        [IVec3::Y, -right(self.front), IVec3::NEG_Y, right(self.front)][self.point]
    }
    fn step(self) -> (i32, i32) {
        [(0, -1), (1, 0), (0, 1), (-1, 0)][self.point]
    }
}
/// Куда сборщик отдаёт и как сдвигается его набор (`Pointing`).
pub(crate) fn output_of(state: &str) -> Option<(IVec3, (i32, i32))> {
    Layout::read(state).map(|a| (a.output(), a.step()))
}
pub(crate) fn placement(l: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
    let s = l.state_string(e.state)?;
    if kinetics::block_of(&s) != ID {
        return None;
    }
    let c = e.context;
    let pos = IVec3::new(c.pos.x, c.pos.y, c.pos.z);
    let face = create::direction_vec(c.face);
    let other = l
        .block_state((pos - face).to_array())
        .and_then(|b| l.state_string(b))
        .and_then(|s| Layout::read(&s))
        .filter(|_| !c.sneaking);
    let front = other.map_or_else(|| -nixie::horizontal_of(c.yaw), |o| o.front);
    let point = if other.is_none() && face == front {
        0
    } else {
        pointing(face, front)
    };
    let s = plotsrv::with_prop(&s, "facing", nixie::name_of(front));
    Some(l.block_state_id(&plotsrv::with_prop(&s, "pointing", POINTS[point])))
}

#[derive(Clone, Copy, Default, PartialEq, Debug)]
enum Phase {
    #[default]
    Idle,
    Accepting,
    Assembling,
    Exporting,
    Waiting,
    Crafting,
    Inserting,
}
use Phase::*;
type Grid = Vec<(i32, i32, Option<ItemStack>)>;
#[derive(Default, Clone, Debug, PartialEq)]
struct Data {
    phase: Phase,
    count: i32,
    cover: bool,
    // Побитовые взаимные связи между соседями. Вся связная группа — один вход.
    links: i32,
    item: Option<ItemStack>,
    grid: Grid,
    before: Grid,
}
fn int(c: &Compound, k: &str) -> i32 {
    match c.get(&k.into()) {
        Some(Tag::Int(i)) => *i,
        _ => 0,
    }
}
fn payload(nbt: &Compound) -> Option<&Compound> {
    match nbt.get(&KEY.into()) {
        Some(Tag::Compound(c)) => Some(c),
        _ => None,
    }
}
fn read_grid(host: &dyn Host, c: &Compound, key: &str) -> Grid {
    let Some(Tag::List(l)) = c.get(&key.into()) else {
        return Vec::new();
    };
    l.iter()
        .filter_map(|t| {
            let Tag::Compound(v) = t else { return None };
            let item = match v.get(&"Item".into()) {
                Some(Tag::Compound(i)) => ItemStack::from_nbt(host, i),
                _ => None,
            };
            Some((int(v, "X"), int(v, "Y"), item))
        })
        .collect()
}
fn write_grid(host: &dyn Host, grid: &Grid) -> Tag {
    Tag::List(
        grid.iter()
            .map(|(x, y, st)| {
                let mut c = Compound::new();
                c.insert("X".into(), Tag::Int(*x));
                c.insert("Y".into(), Tag::Int(*y));
                if let Some(i) = st.as_ref().and_then(|s| s.to_nbt(host)) {
                    c.insert("Item".into(), Tag::Compound(i));
                }
                Tag::Compound(c)
            })
            .collect(),
    )
}
impl Data {
    fn read(h: &dyn Host, n: &Compound) -> Self {
        let Some(c) = payload(n) else { return Self::default() };
        Self {
            item: filters::slot_load(h, c, "Inventory"),
            grid: read_grid(h, c, "GroupedItems"),
            before: read_grid(h, c, "BeforeCraft"),
            ..Self::read_metadata(c)
        }
    }
    fn read_metadata(c: &Compound) -> Self {
        Self {
            phase: [Idle, Accepting, Assembling, Exporting, Waiting, Crafting, Inserting]
                .get(int(c, "Phase") as usize)
                .copied()
                .unwrap_or_default(),
            count: int(c, "CountDown"),
            cover: int(c, "Cover") != 0,
            links: int(c, "ConnectedInput"),
            ..Self::default()
        }
    }
    fn metadata(&self) -> Compound {
        let mut c = Compound::new();
        for (k, v) in [
            ("Phase", self.phase as i32),
            ("CountDown", self.count),
            ("Cover", self.cover as i32),
            ("ConnectedInput", self.links),
        ] {
            c.insert(k.into(), Tag::Int(v));
        }
        c
    }
    fn tag(&self, h: &dyn Host) -> Compound {
        let mut c = self.metadata();
        filters::slot_save(h, &mut c, "Inventory", self.item.as_ref());
        c.insert("GroupedItems".into(), write_grid(h, &self.grid));
        c.insert("BeforeCraft".into(), write_grid(h, &self.before));
        let mut n = Compound::new();
        n.insert(KEY.into(), Tag::Compound(c));
        n
    }
}
pub(crate) fn update_tag(n: &Compound) -> Option<Compound> {
    let mut c = Compound::new();
    c.insert(KEY.into(), n.get(&KEY.into())?.clone());
    Some(c)
}

// При замене блока LevelHost уже не видит его NBT. Родной контейнер сам
// роняет предмет неподвижного слота. Группу и крышку учитываем отдельно.
#[derive(Default)]
struct Cache {
    last: HashMap<IVec3, Data>,
    removed: Vec<(IVec3, Layout, Data)>,
    powered: HashMap<IVec3, bool>,
}
static CACHE: LazyLock<Mutex<HashMap<String, Cache>>> = LazyLock::new(Default::default);
fn cache<R>(dim: &str, f: impl FnOnce(&mut Cache) -> R) -> R {
    f(CACHE.lock().unwrap_or_else(|e| e.into_inner()).entry(dim.to_owned()).or_default())
}
pub(crate) fn clear_server() {
    CACHE.lock().unwrap_or_else(|e| e.into_inner()).clear()
}
pub(crate) fn removed(dim: &str, p: IVec3, s: &str) {
    let Some(l) = Layout::read(s) else { return };
    cache(dim, |c| {
        c.powered.remove(&p);
        let d = c.last.remove(&p).unwrap_or_default();
        c.removed.push((p, l, d));
    });
}
fn read(h: &dyn Host, l: LevelRef, p: IVec3) -> Option<Data> {
    let be = h.block_entity(l, p.to_array())?;
    Some(Data::read(h, &be.data(h)?))
}
// При передаче между сборщиками и переключении входов транзакция охватывает
// обе стороны. Кеш для дропа и пакеты клиентам обновляем только после commit.
fn commit(h: &mut dyn ServerHost, l: LevelRef, updates: &[(IVec3, &Data)], take_slots: bool) -> bool {
    let result = h.transaction(|h, tx| {
        for &(p, d) in updates {
            let be = h.block_entity(l, p.to_array()).ok_or(())?;
            if take_slots && d.grid.first().is_some_and(|cell| cell.2.is_some()) && !be.set_item_slot(h, tx, 0, None).map_err(|_| ())? {
                return Err(());
            }
            let tag = d.tag(h);
            if !be.merge_data(h, tag).map_err(|_| ())? {
                return Err(());
            }
        }
        Ok(())
    });
    if result.is_err() {
        return false;
    }
    cache(h.dimension(), |c| {
        for &(p, d) in updates {
            c.last.insert(p, d.clone());
        }
    });
    for &(p, _) in updates {
        h.block_entity_sync(p.to_array());
    }
    true
}
fn save(h: &mut dyn ServerHost, l: LevelRef, p: IVec3, d: &Data) -> bool {
    commit(h, l, &[(p, d)], false)
}

fn bit(d: IVec3) -> i32 {
    1 << SIDES.iter().position(|s| *s == d).unwrap()
}
fn links(h: &dyn Host, l: LevelRef, p: IVec3) -> i32 {
    h.block_entity(l, p.to_array())
        .and_then(|be| be.data(h))
        .as_ref()
        .and_then(payload)
        .map_or(0, |c| int(c, "ConnectedInput"))
}
fn flood(start: IVec3, can: impl Fn(IVec3, IVec3) -> bool) -> HashSet<IVec3> {
    let mut seen = HashSet::from([start]);
    let mut todo = vec![start];
    while let Some(p) = todo.pop() {
        for d in SIDES {
            if !seen.contains(&(p + d)) && can(p, d) {
                seen.insert(p + d);
                todo.push(p + d)
            }
        }
    }
    seen
}
fn inputs(h: &dyn Host, l: LevelRef, p: IVec3) -> HashSet<IVec3> {
    let initial = links(h, l, p);
    if initial == 0 {
        return HashSet::from([p]);
    }
    flood(p, |a, d| links(h, l, a) & bit(d) != 0 && links(h, l, a + d) & bit(-d) != 0)
}
fn link_mask(a: IVec3, all: &HashSet<IVec3>, split: &HashSet<IVec3>) -> i32 {
    SIDES
        .into_iter()
        .filter(|&d| all.contains(&(a + d)) && split.contains(&(a + d)) == split.contains(&a))
        .fold(0, |b, d| b | bit(d))
}
fn toggle(h: &mut dyn ServerHost, l: LevelRef, p: IVec3, q: IVec3) {
    let mut all = inputs(h, l, p);
    let split = if all.contains(&q) {
        flood(q, |a, d| a + d != p && all.contains(&(a + d)))
    } else {
        all.extend(inputs(h, l, q));
        HashSet::new()
    };
    let mut changes = Vec::new();
    for &a in &all {
        let Some(mut data) = read(h, l, a) else { return };
        let mask = link_mask(a, &all, &split);
        if mask != data.links {
            data.links = mask;
            changes.push((a, data));
        }
    }
    let updates: Vec<_> = changes.iter().map(|(a, data)| (*a, data)).collect();
    commit(h, l, &updates, false);
}
pub(crate) struct Edge {
    pub center: DVec3,
    pub half: DVec3,
    pub hit: bool,
    pub linked: bool,
    dir: IVec3,
}
pub(crate) fn edge(h: &dyn Host, l: LevelRef, p: IVec3, s: &str, face: IVec3, hit: DVec3, hover: bool) -> Option<Edge> {
    let f = Layout::read(s)?.front;
    let solid = |p| mech::cell_boxes(h, l, p).is_some_and(|b| beltinv::face_solid(&b, -face));
    if f == face || solid(p + face) {
        return None;
    }
    let center = p.as_dvec3() + 0.5;
    let mut best = None;
    let mut distance = f64::INFINITY;
    for d in SIDES {
        if d.dot(f) != 0 || d.dot(face) != 0 || !Layout::read(&state_at(h, l, p + d)).is_some_and(|n| n.front == f) || solid(p + d + face) {
            continue;
        }
        let delta = hit - center;
        let dist = delta.distance_squared(d.as_dvec3());
        if dist > distance {
            continue;
        }
        let c = center + d.as_dvec3() * 0.5;
        let half = DVec3::splat(0.5 + 1. / 256.) - d.abs().as_dvec3() * (5. / 16.);
        let active = (hit - c).abs().cmple(half).all();
        let e = Edge {
            center: c,
            half,
            hit: active,
            linked: links(h, l, p) & bit(d) != 0 && links(h, l, p + d) & bit(-d) != 0,
            dir: d,
        };
        if !hover && active {
            return Some(e);
        }
        if hover {
            best = Some(e);
            distance = dist;
        }
    }
    best
}
fn sound(h: &mut dyn ServerHost, l: LevelRef, p: IVec3, s: &str, volume: f32, pitch: f32) {
    crate::sounds::play(h, l, s, arr(p.as_dvec3() + 0.5), mod_api::SoundSource::Blocks, volume, pitch);
}
pub(crate) fn wrenched(h: &mut dyn ServerHost, l: LevelRef, p: IVec3, s: &str, face: IVec3, hit: DVec3) -> Option<InteractionResult> {
    let a = Layout::read(s)?;
    if face == a.front {
        let next = plotsrv::with_prop(s, "pointing", POINTS[(a.point + 1) % 4]);
        let dim = h.dimension();
        create::set_state_pub(h, dim, p.to_array(), &next);
    } else {
        let d = edge(h, l, p, s, face, hit, false)?.dir;
        toggle(h, l, p, p + d);
        sound(h, l, p, "minecraft:entity.item_frame.add_item", 0.25, 0.1);
    }
    Some(InteractionResult::Success)
}
pub(crate) fn takes(s: &str, held: &str, shift: bool, face: IVec3) -> bool {
    kinetics::block_of(s) == ID
        && (!shift || held.is_empty())
        && held != "create:mechanical_arm"
        && held != "create:wrench"
        && facing_vec(s) == Some(face)
}
pub(crate) fn click(h: &mut dyn ServerHost, c: &mod_api::BlockClick<'_>, s: &str) -> Option<InteractionResult> {
    let player = h.player(c.player)?;
    let l = player.entity().level(h)?;
    let p = IVec3::from_array(c.pos);
    let stack = c.stack.filter(|s| s.count() > 0);
    let held = stack.map(|s| s.item().id(h)).unwrap_or_default();
    if !takes(
        s,
        &held,
        player.entity().is_shift_key_down(h).unwrap_or(false),
        IVec3::from_array(c.hit.face),
    ) {
        return None;
    }
    let be = h.block_entity(l, c.pos)?;
    let mut data = read(h, l, p)?;
    let creative = player.is_creative(h).unwrap_or(false);
    let living = mod_api::LivingRef::new(player.entity());
    if data.phase != Idle {
        eject_chain(h, l, p);
    } else if let Some(stack) = stack {
        if held == COVER {
            if data.cover || be.item_slot(h, 0).ok()?.is_some() {
                return None;
            }
            data.cover = true;
            if !save(h, l, p, &data) {
                return None;
            }
            if !creative {
                let _ = living.set_hand_item(h, c.hand, stack.clone().shrink(1));
            }
        } else {
            let rest = transport::insert_at(h, l, p, None, stack.clone());
            if rest.as_ref() != Some(stack) {
                let _ = living.set_hand_item(h, c.hand, rest);
            }
        }
    } else if let Some(item) = be.item_slot(h, 0).ok()? {
        if h.transaction(|h, tx| be.set_item_slot(h, tx, 0, None)).ok()? {
            data.item = None;
            save(h, l, p, &data);
            let _ = player.give_stack(h, item);
        }
    } else if data.cover {
        data.cover = false;
        if !save(h, l, p, &data) {
            return None;
        }
        if !creative && let Some(st) = sawing::stack_of(h, COVER, 1) {
            let _ = player.give_stack(h, st);
        }
    } else {
        return None;
    }
    Some(InteractionResult::Success)
}

struct Input {
    level: LevelRef,
    slots: Vec<IVec3>,
}
impl Input {
    fn be(&self, h: &dyn Host, i: usize) -> Option<mod_api::BlockEntityRef> {
        h.block_entity(self.level, self.slots.get(i)?.to_array())
    }
    fn item(&self, h: &dyn Host, i: usize) -> Option<ItemStack> {
        self.be(h, i)?.item_slot(h, 0).ok().flatten()
    }
}
impl ResourceHandler<ItemResource> for Input {
    fn size(&self, _: &mut dyn ServerHost) -> usize {
        self.slots.len()
    }
    fn resource(&self, h: &mut dyn ServerHost, i: usize) -> Option<ItemResource> {
        self.item(h, i).as_ref().map(ItemResource::of)
    }
    fn amount(&self, h: &mut dyn ServerHost, i: usize) -> u32 {
        self.item(h, i).map_or(0, |s| s.count())
    }
    fn capacity(&self, _: &mut dyn ServerHost, i: usize, _: &ItemResource) -> u32 {
        u32::from(i < self.slots.len())
    }
    fn extract(&self, _: &mut dyn ServerHost, _: &Transaction, _: usize, _: &ItemResource, _: u32) -> u32 {
        0
    }
    fn insert(&self, h: &mut dyn ServerHost, tx: &Transaction, i: usize, r: &ItemResource, n: u32) -> u32 {
        let Some(be) = self.be(h, i) else { return 0 };
        if n == 0 || be.item_slot(h, 0) != Ok(None) {
            return 0;
        }
        let Some(data) = be.data(h) else { return 0 };
        if payload(&data).is_some_and(|c| int(c, "Phase") != 0 || int(c, "Cover") != 0) {
            return 0;
        }
        let mut st = r.as_stack().clone();
        if st.set_count(1).is_err() {
            return 0;
        }
        u32::from(be.set_item_slot(h, tx, 0, Some(st)) == Ok(true))
    }
}
pub(crate) fn register(r: &mut dyn Registrar) {
    r.register_recipe_type(RECIPE_KIND);
    r.register_raw_recipe_serializer(RECIPE_KIND, RECIPE_KIND);
    let _ = CRIT.set(r.particle_key("minecraft:crit"));
    let _ = ITEM.set(r.particle_key("minecraft:item"));
    let key = r.block_key(ID);
    r.block_container(
        &key,
        mod_api::ModContainer {
            slots: 1,
            faces: std::array::from_fn(|_| Vec::new()),
            inputs: Vec::new(),
            outputs: Vec::new(),
            menu: None,
        },
    );
    r.block_capability_before_game(&ITEMS, &key, |h, side, _state, _be| {
        let l = side.level;
        let p = IVec3::from_array(side.pos);
        let f = facing_vec(&state_at(h, l, p))?;
        let mut slots: Vec<_> = inputs(h, l, p).into_iter().collect();
        slots.sort_by_key(|q| (-q.y, q.dot(right(f))));
        Some(Box::new(Input { level: l, slots }) as Box<dyn ResourceHandler<ItemResource>>)
    });
}

// Рёбра рецепта не зависят от объединённых инвентарей. В компоненте без
// цикла ровно один выход наружу, остальные стрелки ведут к нему.
fn chain(root: IVec3, at: impl Fn(IVec3) -> Option<Layout>) -> Option<Vec<(IVec3, Layout)>> {
    let mut seen = HashSet::from([root]);
    let mut todo = vec![root];
    let mut cells = Vec::new();
    let mut exits = 0;
    while let Some(p) = todo.pop() {
        let a = at(p)?;
        cells.push((p, a));
        let mut has_target = false;
        for d in SIDES {
            let q = p + d;
            if d.dot(a.front) != 0 {
                continue;
            }
            let Some(b) = at(q).filter(|b| b.front == a.front) else { continue };
            has_target |= a.output() == d;
            if (a.output() == d || b.output() == -d) && seen.insert(q) {
                todo.push(q);
            }
        }
        if !has_target {
            exits += 1
        }
    }
    (exits == 1).then_some(cells)
}
fn at(h: &dyn Host, l: LevelRef, p: IVec3) -> Option<Layout> {
    Layout::read(&state_at(h, l, p))
}
fn preceding(h: &dyn Host, l: LevelRef, p: IVec3, a: Layout) -> impl Iterator<Item = IVec3> {
    SIDES
        .into_iter()
        .filter(move |&d| d.dot(a.front) == 0 && d != a.output() && at(h, l, p + d).is_some_and(|b| b.front == a.front && b.output() == -d))
        .map(move |d| p + d)
}
fn drop_items(h: &mut dyn ServerHost, l: LevelRef, p: IVec3, f: IVec3, d: Data) {
    let v = p.as_dvec3() + 0.5 + f.as_dvec3() * 0.75;
    for st in d.grid.into_iter().filter_map(|(_, _, item)| item).chain(d.item) {
        let _ = l.spawn_item(h, v.x, v.y, v.z, st, 10);
    }
}
fn eject(h: &mut dyn ServerHost, l: LevelRef, p: IVec3, a: Layout) {
    let Some(mut d) = read(h, l, p) else { return };
    let Some(be) = h.block_entity(l, p.to_array()) else { return };
    d.item = be.item_slot(h, 0).ok().flatten();
    if d.item.is_some() && h.transaction(|h, tx| be.set_item_slot(h, tx, 0, None)) != Ok(true) {
        return;
    }
    let idle = Data {
        links: d.links,
        cover: d.cover,
        ..Default::default()
    };
    if d.phase != Idle && !save(h, l, p, &idle) {
        return;
    }
    if d.phase == Idle && d.item.is_some() {
        save(h, l, p, &idle);
    }
    drop_items(h, l, p, a.front, d);
}
fn eject_chain(h: &mut dyn ServerHost, l: LevelRef, p: IVec3) {
    if let Some(cells) = chain(p, |q| at(h, l, q)) {
        for (q, a) in cells {
            eject(h, l, q, a)
        }
    }
}
fn on_remove(h: &mut dyn ServerHost, l: LevelRef, p: IVec3, a: Layout, mut data: Data) {
    data.item = None;
    if data.cover {
        data.item = sawing::stack_of(h, COVER, 1)
    }
    drop_items(h, l, p, a.front, data);
    if let Some(cells) = chain(p, |q| if q == p { Some(a) } else { at(h, l, q) }) {
        for (q, b) in cells {
            if q != p {
                eject(h, l, q, b)
            }
        }
    }
    for d in SIDES {
        if at(h, l, p + d).is_some()
            && let Some(mut n) = read(h, l, p + d)
            && n.links & bit(-d) != 0
        {
            n.links &= !bit(-d);
            save(h, l, p + d, &n);
        }
    }
}
fn begin(h: &mut dyn ServerHost, l: LevelRef, p: IVec3, pulse: bool) -> bool {
    let Some(cells) = chain(p, |q| at(h, l, q)) else { return false };
    let mut slots = Vec::new();
    let mut any = false;
    for (q, a) in cells {
        let Some(mut d) = read(h, l, q) else { return false };
        let Some(be) = h.block_entity(l, q.to_array()) else { return false };
        let Ok(item) = be.item_slot(h, 0) else { return false };
        if d.phase != Idle || (!pulse && item.is_none() && !d.cover) {
            return false;
        }
        any |= item.is_some();
        d.phase = if preceding(h, l, q, a).next().is_none() {
            Assembling
        } else {
            Accepting
        };
        d.count = if d.phase == Assembling { 1 } else { 0 };
        d.item = None;
        d.grid = vec![(0, 0, item)];
        let play_sound = d.grid[0].2.is_some() && q != p && !cache(h.dimension(), |c| c.last.get(&q).is_some_and(|v| v.item.is_some()));
        slots.push((q, d, play_sound));
    }
    if !any {
        return false;
    }
    let updates: Vec<_> = slots.iter().map(|(q, d, _)| (*q, d)).collect();
    if !commit(h, l, &updates, true) {
        return false;
    }
    for (q, _, play_sound) in slots {
        if play_sound {
            sound(h, l, q, "minecraft:entity.item_frame.add_item", 0.25, 0.5);
        }
    }
    true
}
fn bounds<T>(grid: &[(i32, i32, Option<T>)], include_empty: bool) -> Option<(i32, i32, i32, i32)> {
    let mut cells = grid.iter().filter(|(_, _, v)| include_empty || v.is_some());
    let &(x, y, _) = cells.next()?;
    Some(cells.fold((x, x, y, y), |(x0, x1, y0, y1), (x, y, _)| {
        (x0.min(*x), x1.max(*x), y0.min(*y), y1.max(*y))
    }))
}
const MAX_PATTERN: usize = 9; // AllRecipeTypes calls ShapedRecipePattern.setCraftingSize(9, 9).

fn packed_input<T: Clone>(grid: &[(i32, i32, Option<T>)],max:usize) -> Option<(usize, usize, Vec<Option<T>>)> {
    let (x0, x1, y0, y1) = bounds(grid, false)?;
    let width = usize::try_from(x1.checked_sub(x0)?.checked_add(1)?).ok()?;
    let height = usize::try_from(y1.checked_sub(y0)?.checked_add(1)?).ok()?;
    if width == 0 || height == 0 || width > max || height > max { return None }
    let mut slots = vec![None; width.checked_mul(height)?];
    for (x, y, s) in grid {
        if let Some(item)=s {
            let row=usize::try_from(y1.checked_sub(*y)?).ok()?;
            let col=usize::try_from(x.checked_sub(x0)?).ok()?;
            let slot=slots.get_mut(row.checked_mul(width)?.checked_add(col)?)?;
            if slot.is_some() { return None } // malformed state is not a valid craft
            *slot=Some(item.clone());
        }
    }
    Some((width,height,slots))
}

#[cfg(test)]
fn recipe_input<T: Clone>(grid: &[(i32, i32, Option<T>)]) -> Option<(u32,u32,Vec<Option<T>>)> {
    let (w,h,s)=packed_input(grid,3)?;
    Some((w as u32,h as u32,s))
}

fn pattern_rows(pattern:&mod_api::serde_json::Value) -> Option<Vec<&[u8]>> {
    let rows=pattern.as_array()?;
    if rows.len()>MAX_PATTERN {return None}
    let rows=rows.iter().map(|r|r.as_str().map(str::as_bytes)).collect::<Option<Vec<_>>>()?;
    let width=rows.first()?.len();
    if width==0 || width>MAX_PATTERN || rows.iter().any(|r|r.len()!=width || !r.is_ascii()) { return None }
    let min=rows.iter().flat_map(|r| r.iter().enumerate().filter_map(|(i,s)|(*s!=b' ').then_some(i))).min()?;
    let max=rows.iter().flat_map(|r| r.iter().enumerate().filter_map(|(i,s)|(*s!=b' ').then_some(i))).max()?;
    let y0=rows.iter().position(|r|r.iter().any(|c|*c!=b' '))?;
    let y1=rows.iter().rposition(|r|r.iter().any(|c|*c!=b' '))?;
    Some(rows[y0..=y1].iter().map(|r|&r[min..=max]).collect())
}

fn pattern_match<T>(rows:&[&[u8]],slots:&[Option<T>],w:usize,h:usize,mirror:bool,
                    compare:impl Fn(u8,&T)->bool) -> bool {
    if rows.len()!=h || rows.first().is_none_or(|r|r.len()!=w) || slots.len()!=w*h { return false }
    for reverse in [false,true].into_iter().filter(|r|!*r||mirror) {
        if rows.iter().enumerate().all(|(y,r)|
            r.iter().enumerate().all(|(x,s)|{
                let col=if reverse {w-1-x} else {x};
                match (s, slots[y*w+col].as_ref()) {
                    (b' ',None)=>true,
                    (b' ',Some(_))|(_,None)=>false,
                    (&symbol,Some(i))=>compare(symbol,i),
                }
            })) { return true }
    }
    false
}

// Parsing is shared with the optional JEI note/legend; the matcher remains
// authoritative about pattern holes and permitted horizontal mirroring.
pub(crate) struct MechanicalRecipe<'a> {
    pub pattern: Vec<&'a [u8]>,
    pub keys: HashMap<u8, mod_api::Ingredient>,
    pub mirror: bool,
    result: &'a mod_api::serde_json::Value,
}

impl<'a> MechanicalRecipe<'a> {
    pub(crate) fn parse(h: &dyn Host, r: &'a mod_api::Recipe) -> Option<Self> {
        if r.kind != RECIPE_KIND {
            return None;
        }
        let pattern = pattern_rows(r.json.get("pattern")?)?;
        let key = r.json.get("key")?.as_object()?;
        let mirror = r.json.get("accept_mirrored")?.as_bool()?;
        let result = r.json.get("result")?;
        let mut keys = HashMap::new();
        for &symbol in pattern.iter().flat_map(|row| row.iter()).filter(|&&s| s != b' ') {
            if let std::collections::hash_map::Entry::Vacant(entry) = keys.entry(symbol) {
                let source = key.get(&char::from(symbol).to_string())?;
                entry.insert(h.recipe_ingredient(&source.to_string()).ok()??);
            }
        }
        Some(Self { pattern, keys, mirror, result })
    }

    pub(crate) fn output(&self, h: &dyn Host) -> Option<ItemStack> {
        h.recipe_result(&self.result.to_string()).ok().flatten()
    }
}

fn mechanical(h:&dyn Host,w:usize,n:usize,slots:&[Option<ItemStack>])->Option<ItemStack> {
    for raw in h.recipes_of_type(RECIPE_KIND).iter() {
        let Some(r) = MechanicalRecipe::parse(h, raw) else { continue };
        if !pattern_match(&r.pattern, slots, w, n, r.mirror, |symbol, stack| {
            r.keys.get(&symbol).is_some_and(|i| i.test(h, stack))
        }) {
            continue;
        }
        if let Some(output) = r.output(h) {
            return Some(output);
        }
    }
    None
}

// Horizon's authoritative native crafting lookup takes at most 3×3 even though
// Create's mechanical grid is wider. Loaded normal shapeless recipes do not
// depend on geometry. Never compact an oversized grid into a native menu lookup:
// that could accept a shaped recipe that the actual layout does not match.
fn wide_shapeless(h: &dyn Host, slots: &[Option<ItemStack>]) -> Option<ItemStack> {
    let stacks: Vec<_> = slots.iter().flatten().collect();
    let n = stacks.len();
    if !(1..=9).contains(&n) {
        return None;
    }
    for r in h.recipes_of_type("minecraft:crafting").iter() {
        if !matches!(
            r.json.get("type").and_then(|v| v.as_str()),
            Some("minecraft:crafting_shapeless" | "crafting_shapeless")
        ) || r.ingredients.len() != n
        {
            continue;
        }
        let candidates: Vec<_> = r
            .ingredients
            .iter()
            .map(|ingredient| {
                stacks.iter().enumerate().fold(0usize, |bits, (i, stack)| {
                    if ingredient.test(h, stack) {
                        bits | (1 << i)
                    } else {
                        bits
                    }
                })
            })
            .collect();
        if full_ingredient_assignment(&candidates) {
            // As in the normal path, reject the first matching manual-only
            // recipe at the automation boundary; do not select a later rival.
            return match r.results.as_slice() {
                [result] if !r.id.ends_with("_manual_only") => Some(result.clone()),
                _ => None,
            };
        }
    }
    None
}

// Perfect matching over concrete stacks using the engine's Ingredient
// predicate. Greedy matching is wrong when a tag overlaps a fixed input.
fn full_ingredient_assignment(candidates: &[usize]) -> bool {
    let n = candidates.len();
    if !(1..=9).contains(&n) {
        return false;
    }
    let end = (1 << n) - 1;
    let mut reachable = [false; 1 << 9];
    reachable[0] = true;
    for (index, &matches) in candidates.iter().enumerate() {
        if matches == 0 {
            return false;
        }
        for used in 0..=end {
            if !reachable[used] || used.count_ones() as usize != index {
                continue;
            }
            for i in 0..n {
                let bit = 1 << i;
                if used & bit == 0 && matches & bit != 0 {
                    reachable[used | bit] = true;
                }
            }
        }
    }
    reachable[end]
}

fn craft(h: &dyn Host, l: LevelRef, grid: &Grid) -> Option<Grid> {
    let (w,n,slots)=packed_input(grid,MAX_PATTERN)?;
    // `maxFireworkIngredientsInCrafter`: ракеты из большего числа предметов не собираются.
    let filled = slots.iter().flatten().count() as i32;
    let vanilla=if !cfg::ALLOW_REGULAR_CRAFTING_IN_CRAFTER.get() {
        None
    } else if w<=3 && n<=3 {
        Identifier::parse("minecraft:crafting").ok().and_then(|id|
            l.recipe_for(h,&id,&RecipeInput::Crafting {width:w as u32,height:n as u32,slots:slots.clone()}).ok().flatten())
            .filter(|r|!r.recipe.to_string().ends_with("_manual_only")).map(|r|r.output)
            .filter(|out| filled <= cfg::MAX_FIREWORK_INGREDIENTS_IN_CRAFTER.get() || out.item().id(h) != "minecraft:firework_rocket")
    } else {
        wide_shapeless(h, &slots)
    };
    let result=vanilla.or_else(||mechanical(h,w,n,&slots))?;
    let mut output = vec![(0, 0, Some(result))];
    for item in grid
        .iter()
        .filter_map(|(_, _, s)| s.as_ref().and_then(|s| h.item_crafting_remainder(s)))
    {
        output.push((output.len() as i32, 0, Some(item)));
    }
    Some(output)
}

fn speed(rpm: f64) -> i32 {
    if rpm == 0. { 0 } else { (rpm.abs() as i32).clamp(4, 250) }
}
fn click_sound(h: &mut dyn ServerHost, l: LevelRef, p: IVec3, pitch: f32) {
    sound(h, l, p, "minecraft:block.netherite_block.hit", 0.25, pitch);
    sound(h, l, p, "minecraft:block.wooden_trapdoor.open", 0.125, pitch);
}
fn crit(h: &mut dyn ServerHost, l: LevelRef, c: DVec3) {
    if let Some(&k) = CRIT.get() {
        let _ = l.send_particles(h, &ParticleOptions::simple(k), None, c.to_array(), [0.; 3], 0., 1);
    }
}
fn plane(f: IVec3) -> DVec3 {
    let r = DVec3::from_array([0; 3].map(|_| fx::rand() - 0.5));
    (r * (DVec3::ONE - f.abs().as_dvec3())).normalize_or_zero()
}
fn output(h: &mut dyn ServerHost, dim: &str, l: LevelRef, p: IVec3, a: Layout, d: &mut Data, lazy: bool) {
    let dir = a.output();
    let q = p + dir;
    let belt = tunnel::can_from_side(h, dim, l, q, dir) == Some(true);
    if d.phase == Inserting && !lazy && !belt {
        return;
    }
    if belt || l.capability(h, &ITEMS, q.to_array(), dir_of(-dir)).is_some() {
        d.grid.retain_mut(|(_, _, s)| {
            *s = s.as_ref().and_then(|st| tunnel::handle_insertion(h, dim, l, q, dir, st, false));
            s.is_some()
        });
    }
    d.phase = Inserting;
    save(h, l, p, d);
    if d.grid.is_empty() || (!belt && l.capability(h, &ITEMS, q.to_array(), dir_of(-dir)).is_none()) {
        eject_chain(h, l, p);
    }
}
fn tick_one(h: &mut dyn ServerHost, dim: &str, l: LevelRef, p: IVec3, a: Layout, rpm: f64, lazy: bool) {
    let Some(mut d) = read(h, l, p) else { return };
    // После загрузки даже ожидающий сборщик уже может держать часть сетки.
    if d.cover || !d.grid.is_empty() {
        cache(dim, |c| {
            c.last.entry(p).or_insert_with(|| d.clone());
        });
    }
    if d.phase == Accepting {
        return;
    }
    let powered = l.has_neighbor_signal(h, p.to_array());
    let pulse = cache(dim, |c| c.powered.insert(p, powered) == Some(false) && powered);
    let step = speed(rpm);
    if d.phase == Idle {
        let Some(be) = h.block_entity(l, p.to_array()) else { return };
        let Ok(item) = be.item_slot(h, 0) else { return };
        let changed = item != d.item;
        d.item = item;
        if changed && d.item.is_some() {
            sound(h, l, p, "minecraft:entity.item_frame.add_item", 0.25, 0.5)
        }
        if step > 0 && (pulse || d.item.is_some() && (lazy || changed)) && begin(h, l, p, pulse) {
            return;
        }
        if changed {
            save(h, l, p, &d);
        }
        return;
    }
    if d.phase == Inserting {
        return output(h, dim, l, p, a, &mut d, lazy);
    }
    if d.phase == Waiting || step == 0 {
        return;
    }
    let prev = d.count;
    d.count = (prev - step).max(0);
    let q = p + a.output();
    let center = p.as_dvec3() + 0.5 + a.front.as_dvec3() * 0.65;
    match d.phase {
        Assembling if prev < step => {
            if at(h, l, q).is_some_and(|b| b.front == a.front) {
                d.phase = Exporting;
                d.count = if d.grid.iter().any(|(_, _, s)| s.is_some()) { 1000 } else { 0 };
            } else if let Some(result) = craft(h, l, &d.grid) {
                d.before = std::mem::replace(&mut d.grid, result);
                d.phase = Crafting;
                d.count = 2000;
            } else {
                return eject_chain(h, l, p);
            }
        }
        Exporting if prev < step => {
            let Some(b) = at(h, l, q).filter(|b| b.front == a.front) else {
                return eject_chain(h, l, p);
            };
            let Some(mut next) = read(h, l, q) else { return };
            if next.phase != Accepting {
                return eject_chain(h, l, p);
            }
            let (dx, dy) = a.step();
            let any = d.grid.iter().any(|(_, _, s)| s.is_some());
            next.grid.extend(d.grid.drain(..).map(|(x, y, s)| (x + dx, y + dy, s)));
            d.phase = Waiting;
            if preceding(h, l, q, b).all(|r| r == p || read(h, l, r).is_some_and(|c| c.phase == Waiting)) {
                next.phase = Assembling;
                next.count = 1;
            }
            if commit(h, l, &[(q, &next), (p, &d)], false) && any {
                click_sound(h, l, p, 0.5 + next.grid.len() as f32 / 16.);
                crit(h, l, q.as_dvec3() + 0.5 + a.front.as_dvec3() * 0.75)
            }
            return;
        }
        Crafting => {
            if prev > 1000 {
                crit(h, l, center + plane(a.front) * prev as f64 / 4000.)
            }
            if prev >= 1000 && d.count < 1000 {
                click_sound(h, l, p, 2.);
                sound(h, l, p, "minecraft:entity.item.break", 0.125, 0.75);
                if let Some(&k) = ITEM.get() {
                    let mut opts = ParticleOptions::simple(k);
                    opts.item_stack = d.grid.first().and_then(|(_, _, i)| i.clone());
                    for _ in 0..10 {
                        let delta = plane(a.front) * 0.25;
                        let _ = l.send_particles(h, &opts, None, (center + delta).to_array(), delta.to_array(), 0.35, 0);
                    }
                }
                d.before.clear();
            }
            if prev < step {
                return output(h, dim, l, p, a, &mut d, true);
            }
        }
        _ => {}
    }
    save(h, l, p, &d);
}
pub(crate) fn server_tick(
    h: &mut dyn ServerHost,
    dim: &str,
    l: LevelRef,
    states: &HashMap<IVec3, String>,
    speeds: &HashMap<IVec3, f64>,
    tick: u64,
) {
    for (p, a, d) in cache(dim, |c| std::mem::take(&mut c.removed)) {
        on_remove(h, l, p, a, d)
    }
    for (&p, s) in states {
        if kinetics::block_of(s) != ID {
            continue;
        }
        let Some(a) = at(h, l, p) else { continue };
        tick_one(h, dim, l, p, a, speeds.get(&p).copied().unwrap_or(0.), tick % 20 == 0);
    }
}

fn show(draw: &mut dyn BlockEntityDrawContext, item: &ItemStack, offset: [f32; 3]) {
    draw.push();
    draw.translate(offset);
    draw.rotate_about([0., 1., 0.], 180., [0.; 3]);
    draw.item(item, mod_api::ItemDisplayContext::Fixed, None, 0);
    draw.pop();
}
pub(crate) fn render(h: &dyn ClientHost, draw: &mut dyn BlockEntityDrawContext, nbt: &Compound, s: &str, p: IVec3, rpm: f32) {
    let Some(a) = Layout::read(s) else { return };
    let d = Data::read(h, nbt);
    let yaw = transport::horizontal_angle(a.front);
    let steps = [(1, yaw + 90.), (0, [0., 270., 180., 90.][a.point])];
    if (d.cover || d.phase != Idle) && !matches!(d.phase, Crafting | Inserting) {
        create::draw_model(draw, LID, &steps, None);
    }
    let target = h
        .local_player()
        .and_then(|pl| pl.entity().level(h))
        .and_then(|l| at(h, l, p + a.output()));
    let step = speed(rpm as f64) as f32;
    if target.is_some_and(|t| t.front == a.front && t.output() != -a.output()) {
        let shift = (d.phase == Exporting).then(|| {
            let offset = (step / 128. * crate::create::game_time(&*draw) as f32) as i32 % 4;
            let tex = "create:block/crafter_thingies";
            mod_api::TerrainUvShift::new(tex, tex, [1., 1.], [offset as f32 / 4., 0.])
        });
        create::draw_model(draw, BELT, &steps, shift);
        create::draw_model(draw, FRAME, &steps, None);
    } else {
        create::draw_model(draw, ARROW, &steps, None);
    }
    if d.item.is_none() && d.grid.is_empty() {
        return;
    }
    let partial = step * draw.partial();
    let progress = |start: f32| ((start - d.count as f32 + partial) / 1000.).clamp(0., 1.);
    let mut center = DVec3::splat(0.5) + a.front.as_dvec3() * 0.58;
    if d.phase == Exporting {
        center += a.output().as_dvec3() * progress(1000.) as f64 * 0.75
    }
    draw.push();
    draw.translate(center.as_vec3().to_array());
    draw.scale([0.5; 3]);
    draw.rotate_about([0., 1., 0.], yaw, [0.; 3]);
    if d.phase == Idle {
        if let Some(item) = d.item.as_ref() {
            show(draw, item, [0., 0., -1. / 256.])
        }
    } else {
        let grid = if d.phase == Crafting { &d.before } else { &d.grid };
        draw.push();
        let mut space = 0.5;
        if d.phase == Crafting
            && let Some((x0, x1, y0, y1)) = bounds(grid, true)
        {
            let t = progress(2000.);
            let early = (t * 2.).min(1.);
            let late = (t * 2. - 1.).max(0.);
            draw.scale([1. - late; 3]);
            draw.translate([-(x0 + x1) as f32 * 0.25 * early, -(y0 + y1) as f32 * 0.25 * early, 0.]);
            space += t * (1. - t);
        }
        let offset = if d.phase == Exporting { [-1, 2, 1, -2][a.point] } else { 0 };
        for (x, y, item) in grid {
            if d.phase == Inserting && (*x != 0 || *y != 0) {
                continue;
            }
            if let Some(item) = item {
                show(
                    draw,
                    item,
                    [*x as f32 * space, *y as f32 * space, -(*x + *y * 3 + offset * 9) as f32 / 1024.],
                );
            }
        }
        draw.pop();
        if d.phase == Crafting
            && let Some((_, _, Some(item))) = d.grid.first()
        {
            let t = progress(1000.);
            let early = (t * 2.).min(1.);
            let late = (t * 2. - 1.).max(0.);
            if early > 0. {
                draw.rotate_about([0., 0., 1.], 720. * early, [0.; 3]);
                draw.scale([early * 1.125 * (1. + (1. - late) * 0.125); 3]);
                show(draw, item, [0.; 3]);
            }
        }
    }
    draw.pop();
}

#[cfg(test)]
mod tests {
    use super::*;
    fn south(point: usize) -> Layout {
        Layout { front: IVec3::Z, point }
    }
    #[test]
    fn placement_and_offsets_follow_the_face() {
        for f in [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z] {
            for side in [IVec3::Y, IVec3::NEG_Y, right(f), -right(f)] {
                let a = Layout {
                    front: f,
                    point: pointing(side, f),
                };
                assert_eq!(a.output(), -side);
                assert_eq!(a.step(), (side.dot(right(f)), side.y));
            }
        }
    }
    #[test]
    fn trim_empty_edges_keep_internal_holes_and_reverse_y() {
        let grid = [
            (-3, 2, None),
            (-1, 1, Some('a')),
            (1, 1, Some('b')),
            (0, 0, Some('c')),
            (3, -2, None),
        ];
        assert_eq!(
            recipe_input(&grid),
            Some((3, 2, vec![Some('a'), None, Some('b'), None, Some('c'), None]))
        );
        assert!(recipe_input(&[(0, 0, Some(1)), (3, 0, Some(2))]).is_none());
        assert!(recipe_input::<i32>(&[(1, 1, None)]).is_none());
    }
    #[test]
    fn arrows_collect_only_their_own_branches() {
        let p = IVec3::ZERO;
        let mut map = HashMap::from([
            (p, south(2)),
            (IVec3::Y, south(2)),
            (IVec3::X, south(1)),
            (IVec3::NEG_X, south(2)),
            (
                IVec3::X + IVec3::Y,
                Layout {
                    front: IVec3::NEG_Z,
                    point: 2,
                },
            ),
        ]);
        let cells = chain(p, |q| map.get(&q).copied()).unwrap();
        assert_eq!(cells.len(), 3);
        map.insert(p, south(0));
        assert!(chain(p, |q| map.get(&q).copied()).is_none());
        map.extend([(p, south(3)), (IVec3::X, south(0)), (IVec3::X + IVec3::Y, south(1))]);
        assert!(chain(p, |q| map.get(&q).copied()).is_none());
    }
    #[test]
    fn original_mechanical_pattern_holes_mirroring_and_dimensions() {
        use mod_api::serde_json::json;
        let pattern=json!([" LRSSS "," CC    "]);
        let p=pattern_rows(&pattern).unwrap();
        let orig=[Some(b'L'),Some(b'R'),Some(b'S'),Some(b'S'),Some(b'S'),
            Some(b'C'),Some(b'C'),None,None,None];
        let mirrored=[Some(b'S'),Some(b'S'),Some(b'S'),Some(b'R'),Some(b'L'),
            None,None,None,Some(b'C'),Some(b'C')];
        let cmp=|sym,slot:&u8|sym==*slot;
        assert!(pattern_match(&p,&orig,5,2,false,cmp));
        assert!(pattern_match(&p,&mirrored,5,2,true,cmp));
        assert!(!pattern_match(&p,&mirrored,5,2,false,cmp));
        let mut blocked=orig;blocked[7]=Some(b'C');
        assert!(!pattern_match(&p,&blocked,5,2,true,cmp));
        assert!(packed_input(&[(0,0,Some(1)),(8,0,Some(2))],9).is_some());
        assert!(packed_input(&[(0,0,Some(1)),(9,0,Some(2))],9).is_none());
    }

    #[test]
    fn wide_shapeless_assigns_each_physical_item_once_even_if_a_tag_overlaps() {
        assert!(full_ingredient_assignment(&[0b11, 0b01]));
        assert!(!full_ingredient_assignment(&[0b001, 0b111, 0b001]));
        assert!(!full_ingredient_assignment(&[0b111, 0, 0b111]));
        assert!(full_ingredient_assignment(&[0x1fe, 1, 0x1fe, 0x1fe, 0x1fe, 0x1fe, 0x1fe, 0x1fe, 0x1fe]));
        assert!(!full_ingredient_assignment(&[usize::MAX; 10]));
    }

    // Ordinary SDK suite: a real Create loaded shapeless recipe on the actual
    // craft callback. The test double supplies data/keys only; it never matches
    // oversized grids. Full nine-actor drive/ejection is covered separately.
    #[test]
    fn wide_crafter_uses_original_rose_quartz_and_preserves_unmatched_input() {
        use std::sync::Arc;
        use mod_api::prelude::{BlockStatesHost, LevelsBackend, RecipesBackend, RecipesHost};
        use mod_api::{Backend, BackendRef, Ingredient, Recipe, RecipeLookupError, RecipeMatch};
        struct HostFixture {
            recipes: Vec<Recipe>,
            native: Option<RecipeMatch>,
        }
        impl Host for HostFixture {
            fn backend(&self) -> Option<BackendRef<'_>> {
                Some(mod_api::__private::parts_installation::backend_ref(self))
            }
        }
        impl mod_api::prelude::LevelsClientBackend for HostFixture {
            fn level_tick_rate(&self, _: mod_api::LevelRef) -> Result<Option<f32>, mod_api::LevelReadError> {
                unreachable!()
            }
        }
        impl Backend for HostFixture {}
        mod_api::impl_host_areas!(HostFixture, except(block_states, recipes));
        mod_api::impl_backend_areas!(HostFixture, except(levels, recipes));
        impl BlockStatesHost for HostFixture {
            fn item_crafting_remainder(&self, _: &ItemStack) -> Option<ItemStack> {
                None
            }
        }
        impl RecipesHost for HostFixture {
            fn recipes_of_type(&self, kind: &str) -> Arc<[Recipe]> {
                self.recipes
                    .iter()
                    .filter(|r| r.kind == kind)
                    .cloned()
                    .collect()
            }
        }
        impl RecipesBackend for HostFixture {
            fn recipe_ingredient_test(&self, ing: &Ingredient, s: &ItemStack) -> bool {
                mod_api::__private::item_key_id(s.item()).is_some_and(|id| ing.items.contains(id))
            }
        }
        impl LevelsBackend for HostFixture {
            fn level_recipe_for(
                &self,
                _: LevelRef,
                _: &Identifier,
                input: &RecipeInput,
            ) -> Result<Option<RecipeMatch>, RecipeLookupError> {
                let RecipeInput::Crafting { width, height, .. } = input else {
                    unreachable!()
                };
                assert!(
                    *width <= 3 && *height <= 3,
                    "don't compact or forward a wide grid"
                );
                Ok(self.native.clone())
            }
        }
        let _world = mod_api::__private::PhaseOwner::scope(mod_api::__private::ModPhase::World);
        let mut fake = mod_api::testing::FakeHost::new();
        fake.registries
            .resolve_items(
                [
                    "minecraft:quartz",
                    "minecraft:redstone",
                    "minecraft:clock",
                    "create:rose_quartz",
                ]
                .map(|s| Identifier::parse(s).unwrap()),
            )
            .unwrap();
        let stack = |id| ItemStack::of(mod_api::__private::item_key(id).expect("registered item"));
        let red = stack("minecraft:redstone");
        let output = stack("create:rose_quartz");
        let raw: mod_api::serde_json::Value = mod_api::serde_json::from_str(include_str!(
            "../data/create/recipe/crafting/materials/rose_quartz.json"
        ))
        .unwrap();
        let mut recipe = Recipe::new(
            "create:crafting/materials/rose_quartz",
            "minecraft:crafting",
            Arc::new(raw),
        );
        recipe.ingredients = std::iter::once(Ingredient::of(vec!["minecraft:quartz".into()]))
            .chain(std::iter::repeat_n(
                Ingredient::of(vec!["minecraft:redstone".into()]),
                8,
            ))
            .collect();
        recipe.results.push(output.clone());
        let mut h = HostFixture {
            recipes: vec![recipe.clone()],
            native: None,
        };
        let l = fake.level.level();
        let grid: Grid = (0..9)
            .map(|i| {
                (
                    i,
                    0,
                    Some(if i == 0 {
                        stack("minecraft:quartz")
                    } else {
                        red.clone()
                    }),
                )
            })
            .collect();
        assert_eq!(
            craft(&h, l, &grid),
            Some(vec![(0, 0, Some(output.clone()))])
        );
        let mut bad = grid.clone();
        bad[4].2 = Some(stack("minecraft:clock"));
        let before = bad.clone();
        assert!(craft(&h, l, &bad).is_none());
        assert_eq!(bad, before);
        let mut manual = recipe.clone();
        manual.id.push_str("_manual_only");
        h.recipes.insert(0, manual);
        assert!(
            craft(&h, l, &grid).is_none(),
            "preserve first match opt-out"
        );
        h.native = Some(RecipeMatch::new(
            Identifier::parse(&recipe.id).unwrap(),
            output.clone(),
            vec![None; 9],
            0.,
            0,
        ));
        let small: Grid = grid
            .into_iter()
            .enumerate()
            .map(|(i, (_, _, s))| ((i % 3) as i32, (i / 3) as i32, s))
            .collect();
        assert_eq!(craft(&h, l, &small), Some(vec![(0, 0, Some(output))]));
    }

    // A complete workbench pattern as seen from its working side. Feed through
    // the actual arrows rather than assuming that world X is recipe X. The
    // covered middle is carried by its assembling crafter as an empty cell.
    #[test]
    fn workbench_ring_keeps_its_hole_and_orientation_on_every_wall() {
        for front in [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z] {
            let mut wall = HashMap::new();
            for row in 0..3 {
                for col in 0..3 {
                    let pos = right(front) * col - IVec3::Y * row;
                    let point = if col < 2 { 3 } else { 2 };
                    let item = ((row, col) != (1, 1)).then_some(3 * row + col);
                    wall.insert(pos, (Layout { front, point }, item));
                }
            }
            let group = chain(IVec3::ZERO, |p| wall.get(&p).map(|(a, _)| *a)).unwrap();
            assert_eq!(group.len(), 9);
            let end = right(front) * 2 - IVec3::Y * 2;
            let grid: Vec<_> = group.into_iter().map(|(pos, _)| {
                let (mut p, mut x, mut y) = (pos, 0, 0);
                while p != end {
                    let a = wall[&p].0;
                    let (dx, dy) = a.step();
                    x += dx;
                    y += dy;
                    p += a.output();
                }
                (x, y, wall[&pos].1)
            }).collect();
            assert_eq!(recipe_input(&grid), Some((3, 3, (0..9).map(|n| (n != 4).then_some(n)).collect())));
        }
    }

    #[test]
    fn split_on_a_corner_of_a_square_keeps_the_far_branch() {
        let p = IVec3::ZERO;
        let all = HashSet::from([p, IVec3::Y, IVec3::X, IVec3::X + IVec3::Y, IVec3::NEG_X]);
        let side = flood(IVec3::X, |a, d| a + d != p && all.contains(&(a + d)));
        assert_eq!(side, HashSet::from([IVec3::Y, IVec3::X, IVec3::X + IVec3::Y]));
        assert_eq!(link_mask(p, &all, &side), bit(IVec3::NEG_X));
        assert_eq!(link_mask(IVec3::X, &all, &side), bit(IVec3::Y));
        for &a in &all {
            for d in SIDES {
                let linked = link_mask(a, &all, &side) & bit(d) != 0;
                assert_eq!(linked, all.contains(&(a + d)) && link_mask(a + d, &all, &side) & bit(-d) != 0);
            }
        }
    }
    #[test]
    fn cover_links_and_phase_survive_sync() {
        for phase in [Idle, Accepting, Assembling, Exporting, Waiting, Crafting, Inserting] {
            for cover in [true, false] {
                let d = Data {
                    phase,
                    cover,
                    links: bit(IVec3::NEG_Z) | bit(IVec3::Y),
                    count: 745,
                    ..Default::default()
                };
                let mut n = Compound::new();
                n.insert(KEY.into(), Tag::Compound(d.metadata()));
                n.insert("Other".into(), Tag::Int(23));
                let synced = update_tag(&n).unwrap();
                assert_eq!(synced.len(), 1);
                assert_eq!(Data::read_metadata(payload(&synced).unwrap()), d);
            }
        }
    }
    #[test]
    fn only_a_side_cog_powers_the_grid() {
        let a = kinetics::parse("create:mechanical_crafter[facing=south,pointing=down]").unwrap();
        let motor = kinetics::parse("create:creative_motor[facing=south,rpm=p64]").unwrap();
        let mut nodes = HashMap::from([(IVec3::ZERO, a), (IVec3::Y, a), (IVec3::NEG_Z, motor)]);
        assert!(!kinetics::solve(&nodes).contains_key(&IVec3::ZERO));
        nodes.remove(&IVec3::NEG_Z);
        nodes.insert(IVec3::X - IVec3::Z, motor);
        nodes.insert(IVec3::X, kinetics::parse("create:cogwheel[axis=z]").unwrap());
        let speeds = kinetics::solve(&nodes);
        assert_eq!(speeds[&IVec3::ZERO], -64.);
        assert_eq!(speeds[&IVec3::Y], 64.);
        assert_eq!(kinetics::impact(a.kind), 2.);
        assert_eq!([0., -1., -64., 256.].map(speed), [0, 4, 64, 250]);
    }
}
