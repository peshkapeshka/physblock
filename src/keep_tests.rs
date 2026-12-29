//! Постройка в игрушечном мире: чанки выгружаются и загружаются (display-сущность каждый раз
//! получает новую ссылку, как в игре), запись мира обрывается, участок оказывается пуст.
use super::*;
use mod_api::prelude::*;
use mod_api::testing::FakeHost;
use mod_api::{Backend, BackendMut, BackendMutRef, BackendRef, BlockKey, ChunkRef, Commands, LevelDimensionShape, NeighbourUpdate, Transformation};
use std::collections::BTreeMap;

const NAMES: [&str; 11] = [
    "minecraft:air",
    "minecraft:stone",
    "minecraft:chest",
    "minecraft:oak_planks",
    "minecraft:barrier",
    "minecraft:comparator",
    "minecraft:water[level=0]",
    "simulated:rope_connector[facing=down]",
    "create:mechanical_bearing[facing=up]",
    "physblock:test_swivel[assembled=true,facing=up]",
    "physblock:test_plate[facing=up]",
];

#[derive(Clone)]
struct Ent {
    pos: DVec3,
    tags: Vec<String>,
    state: BlockState,
    turn: Transformation,
    /// Вагонетка, а не display: её номер и скорость.
    cart: Option<(u128, DVec3)>,
}

struct Sim {
    fake: FakeHost,
    dir: std::path::PathBuf,
    blocks: HashMap<[i32; 3], BlockState>,
    data: HashMap<[i32; 3], Compound>,
    chunks: HashSet<[i32; 2]>,
    /// Кому сказали, что сосед изменился.
    told: Vec<[i32; 3]>,
    /// Участки грузятся командой forceload сразу; false — диск «думает».
    disk: bool,
    here: BTreeMap<u32, Ent>,
    away: Vec<Ent>,
    next: u32,
    /// Низ и высота измерения; None — игра их не говорит.
    shape: Option<LevelDimensionShape>,
    /// Игрок и его дальность обзора в чанках: `stream` грузит мир вокруг него.
    player: Option<(DVec3, i32)>,
    /// Вода от земли до этой высоты.
    sea: i32,
}

fn state_of(name: &str) -> BlockState {
    let n = NAMES.iter().position(|x| *x == name).unwrap_or_else(|| panic!("нет блока {name}"));
    mod_api::BlockStateRecord::new(mod_api::__private::parts_installation::block_key(n as _), 0).into()
}
fn name_of(s: BlockState) -> &'static str {
    NAMES.iter().copied().find(|n| state_of(n) == s).unwrap()
}
fn chunk_at(p: DVec3) -> [i32; 2] {
    [(p.x / 16.0).floor() as i32, (p.z / 16.0).floor() as i32]
}

impl Sim {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("physblock-keep-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Sim { fake: FakeHost::new(), dir, blocks: HashMap::new(), data: HashMap::new(), told: Vec::new(), chunks: HashSet::new(), disk: true, here: BTreeMap::new(), away: Vec::new(), next: 1, shape: None, player: None, sea: i32::MIN }
    }
    fn level(&self) -> LevelRef {
        self.fake.level.level()
    }
    fn load(&mut self, c: [i32; 2]) {
        self.chunks.insert(c);
        for e in std::mem::take(&mut self.away) {
            if self.chunks.contains(&chunk_at(e.pos)) { self.add(e) } else { self.away.push(e) }
        }
    }
    fn unload(&mut self, c: [i32; 2]) {
        self.chunks.remove(&c);
        let gone: Vec<u32> = self.here.iter().filter(|(_, e)| chunk_at(e.pos) == c).map(|(i, _)| *i).collect();
        for i in gone {
            self.away.push(self.here.remove(&i).unwrap());
        }
    }
    fn add(&mut self, e: Ent) {
        self.here.insert(self.next, e);
        self.next += 1;
    }
    fn ent(&self, e: EntityRef) -> Option<&Ent> {
        self.here.get(&e.id())
    }
    fn at(&self, p: [i32; 3]) -> BlockState {
        let water = (-60..self.sea).contains(&p[1]) && !plot::in_area(p[0], p[2]);
        self.blocks.get(&p).copied().unwrap_or(state_of(NAMES[if water { 6 } else { 0 }]))
    }
    fn block(&self, p: IVec3) -> &'static str {
        name_of(self.at(p.to_array()))
    }
    /// Сохранённая постройка из `cells`: её сущности, как их пишет мод.
    fn saved(&mut self, base: Option<IVec3>, com: DVec3, uid: u64, cells: &[(IVec3, &str)]) {
        let mid = cells.iter().map(|c| c.0.as_dvec3() + 0.5).sum::<DVec3>() / cells.len() as f64;
        for (i, (local, name)) in cells.iter().enumerate() {
            let mut tags = vec![TAG.to_owned(), TAG_V.to_owned(), format!("pb{}", uid + i as u64), cell_tag("pbl", *local)];
            tags.extend(base.map(|b| cell_tag("pbq", b)));
            let mut turn = Transformation::IDENTITY;
            turn.translation = (local.as_dvec3() - mid).as_vec3().to_array();
            let e = Ent { pos: com, tags, state: state_of(name), turn, cart: None };
            if self.chunks.contains(&chunk_at(com)) { self.add(e) } else { self.away.push(e) }
        }
    }
    fn fill_plot(&mut self, base: IVec3, cells: &[(IVec3, &str)]) {
        for (local, name) in cells {
            self.blocks.insert((base + *local).to_array(), state_of(name));
        }
    }
    fn uids(&self) -> Vec<u64> {
        let mut v: Vec<u64> = self.here.values().chain(&self.away).filter_map(|e| uid_of(&e.tags)).collect();
        v.sort_unstable();
        v
    }
}

impl Host for Sim {
    fn backend(&self) -> Option<BackendRef<'_>> {
        Some(mod_api::__private::parts_installation::backend_ref(self))
    }
}
impl ServerHost for Sim {
    fn backend_mut(&mut self) -> Option<BackendMutRef<'_>> {
        Some(mod_api::__private::parts_installation::backend_mut_ref(self))
    }
}
impl Backend for Sim {}
impl LevelsClientBackend for Sim {}
impl BackendMut for Sim {}
mod_api::impl_host_areas!(Sim, except(block_states, entities, item_entities, levels, mod_state, block_entities));
mod_api::impl_server_host_areas!(Sim, except(config, displays, entities, minecarts, services));
mod_api::impl_backend_areas!(Sim, except(block_entities, block_states, displays, entities, keys, levels));
mod_api::impl_backend_mut_areas!(Sim, except(displays, entities, levels, block_entities));

impl ModStateHost for Sim {
    fn attachments(&mut self) -> &mut dyn mod_api::AttachmentStore {
        self.fake.attachments()
    }
}
impl ConfigServerHost for Sim {
    fn world_dir(&self) -> Option<std::path::PathBuf> {
        Some(self.dir.clone())
    }
}
impl ServicesServerHost for Sim {
    fn commands(&mut self) -> &mut dyn Commands {
        self
    }
    fn players(&self) -> &dyn Players {
        self.fake.players()
    }
}
impl Commands for Sim {
    fn run_command(&mut self, line: &str) -> bool {
        let words: Vec<&str> = line.split_whitespace().collect();
        let run = words.iter().position(|w| *w == "run").unwrap() + 1;
        let n = |i: usize| words[run + i].parse::<f64>().unwrap();
        match words[run] {
            "forceload" if words[run + 1] == "add" && self.disk => {
                let (a, b) = (chunk_at(DVec3::new(n(2), 0.0, n(3))), chunk_at(DVec3::new(n(4), 0.0, n(5))));
                for x in a[0]..=b[0] {
                    for z in a[1]..=b[1] {
                        self.load([x, z]);
                    }
                }
            }
            "fill" => {
                let (a, b) = (DVec3::new(n(1), n(2), n(3)).as_ivec3(), DVec3::new(n(4), n(5), n(6)).as_ivec3());
                self.blocks.retain(|p, _| !(IVec3::from(*p).cmpge(a).all() && IVec3::from(*p).cmple(b).all()));
            }
            "data" if words[run + 1] == "merge" && words[run + 2] == "block" => {
                let out = words[run + 6].trim_start_matches("{OutputSignal:").trim_end_matches('}').parse().unwrap();
                self.data.insert(DVec3::new(n(3), n(4), n(5)).as_ivec3().to_array(), output(out));
            }
            "summon" if words[run + 1] == "minecraft:block_display" => {
                let tags = line.split("Tags:[").nth(1).unwrap().split(']').next().unwrap();
                let name = NAMES.iter().find(|x| line.contains(&format!("\"{}\"", x.split('[').next().unwrap()))).unwrap();
                let e = Ent { pos: DVec3::new(n(2), n(3), n(4)), tags: tags.split("\",\"").map(|t| t.trim_matches('"').to_owned()).collect(), state: state_of(name), turn: Transformation::IDENTITY, cart: None };
                assert!(self.chunks.contains(&chunk_at(e.pos)), "сущность создана в выгруженном чанке");
                self.add(e);
            }
            _ => {}
        }
        true
    }
}
impl BlockStatesHost for Sim {
    fn block_state_id(&self, name: &str) -> Option<BlockState> {
        NAMES.contains(&name).then(|| state_of(name))
    }
    fn block_state_string(&self, state: BlockState) -> Option<String> {
        Some(name_of(state).to_owned())
    }
}
impl BlockStatesBackend for Sim {
    fn block_state_destroy_speed(&self, _: BlockState) -> Option<f32> {
        Some(1.0)
    }
}
impl KeysBackend for Sim {
    fn block_key_id(&self, key: BlockKey) -> String {
        kinetics::block_of(NAMES.iter().find(|n| state_of(n).block() == key).unwrap()).to_string()
    }
}
/// Вагонетка здесь без своих особенностей: печной тяги у неё нет.
impl MinecartsServerHost for Sim {
    fn minecart(&self, _: EntityRef) -> Option<mod_api::MinecartRef> {
        None
    }
}
impl EntitiesServerHost for Sim {
    fn entity_by_uuid(&self, id: mod_api::EntityUuid) -> Option<EntityRef> {
        let i = self.here.iter().find(|(_, e)| e.cart.is_some_and(|c| c.0 == id.0))?.0;
        self.entity(*i)
    }
}
impl EntitiesHost for Sim {
    fn level(&self, _: &str) -> Option<LevelRef> {
        Some(self.fake.level.level())
    }
    fn entity(&self, id: u32) -> Option<EntityRef> {
        self.here.contains_key(&id).then(|| EntityRef::new(self.fake.level.level().epoch(), id))
    }
}
impl LevelsHost for Sim {
    fn chunk(&self, level: LevelRef, pos: [i32; 2]) -> Option<ChunkRef> {
        self.chunks.contains(&pos).then(|| ChunkRef::new(level, pos))
    }
}
impl LevelsBackend for Sim {
    fn level_all_entities(&self, level: LevelRef) -> Option<Vec<EntityRef>> {
        Some(self.here.keys().map(|i| EntityRef::new(level.epoch(), *i)).collect())
    }
    fn level_block_state(&self, _: LevelRef, p: [i32; 3]) -> Option<BlockState> {
        self.chunks.contains(&[p[0].div_euclid(16), p[2].div_euclid(16)]).then(|| self.at(p))
    }
    /// Компаратор отдаёт свой выход на запад.
    fn level_signal(&self, _: LevelRef, p: [i32; 3], d: mod_api::Direction) -> Option<i32> {
        let out = self.data.get(&p).and_then(|c| c.get(&"OutputSignal".into()));
        Some(match out {
            Some(Tag::Int(n)) if d == mod_api::Direction::West && self.block(p.into()) == "minecraft:comparator" => *n,
            _ => 0,
        })
    }
    fn level_dimension_shape(&self, _: LevelRef) -> Option<LevelDimensionShape> {
        self.shape
    }
    /// Воду читают по блоку (`material_fluids::at`).
    fn level_fluid_state(&self, _: LevelRef, _: [i32; 3]) -> Option<mod_api::FluidState> {
        None
    }
    fn level_fluid_height(&self, _: LevelRef, _: [i32; 3]) -> Option<f32> {
        Some(0.9)
    }
    fn level_fluid_flow(&self, _: LevelRef, _: [i32; 3]) -> Option<mod_api::Vec3> {
        None
    }
    fn level_entities_in(&self, level: LevelRef, a: [f64; 3], b: [f64; 3]) -> Option<Vec<EntityRef>> {
        let (a, b) = (DVec3::from_array(a), DVec3::from_array(b));
        Some(self.here.iter().filter(|(_, e)| e.pos.cmpge(a).all() && e.pos.cmple(b).all()).map(|(i, _)| EntityRef::new(level.epoch(), *i)).collect())
    }
    fn level_collision_boxes(&self, _: LevelRef, b: [f64; 6]) -> Option<Vec<[f64; 6]>> {
        let p = DVec3::new(b[0], b[1], b[2]).floor();
        if b[3] - b[0] > 1.5 {
            // Секция целиком: плоская земля из четырёх слоёв; выгруженное игра отдаёт пустым.
            if !self.chunks.contains(&chunk_at(p)) { return Some(Vec::new()) }
            let n = (b[3] - b[0]).ceil() as i32;
            let cells = (0..n * n * n).map(|i| p + IVec3::new(i % n, i / (n * n), i / n % n).as_dvec3());
            let solid = |p: &DVec3| (-64.0..-60.0).contains(&p.y) || !matches!(self.block(p.as_ivec3()), "minecraft:air" | "minecraft:water[level=0]");
            return Some(cells.filter(solid).map(|p| [p.x, p.y, p.z, p.x + 1.0, p.y + 1.0, p.z + 1.0]).collect());
        }
        Some(vec![[p.x, p.y, p.z, p.x + 1.0, p.y + 1.0, p.z + 1.0]])
    }
}
impl LevelsBackendMut for Sim {
    fn level_set_block(&mut self, _: LevelRef, p: [i32; 3], s: BlockState, _: BlockUpdateFlags) -> Result<bool, mod_api::LevelWriteError> {
        assert!(self.chunks.contains(&[p[0].div_euclid(16), p[2].div_euclid(16)]), "блок ставится в выгруженный чанк");
        if name_of(s) == "minecraft:air" {
            self.data.remove(&p);
        }
        self.blocks.insert(p, s);
        Ok(true)
    }
    fn level_neighbor_changed(&mut self, _: LevelRef, p: [i32; 3], _: BlockState) -> Result<bool, mod_api::LevelWriteError> {
        self.told.push(p);
        Ok(true)
    }
    fn level_update_neighbors(&mut self, _: LevelRef, _: [i32; 3], _: BlockState, _: NeighbourUpdate) -> Result<bool, mod_api::LevelWriteError> {
        Ok(true)
    }
}
impl BlockEntitiesHost for Sim {
    fn block_entity(&self, level: LevelRef, p: [i32; 3]) -> Option<mod_api::BlockEntityRef> {
        (self.block(p.into()) == "minecraft:chest").then(|| mod_api::__private::game::block_entity_ref(level, p, 1))
    }
}
impl BlockEntitiesBackend for Sim {
    fn block_entity_data(&self, e: mod_api::BlockEntityRef) -> Option<Compound> {
        use mod_api::__private::game::Fields;
        self.data.get(&e.fields().position).cloned()
    }
}
impl BlockEntitiesBackendMut for Sim {
    fn block_entity_merge_data(&mut self, e: mod_api::BlockEntityRef, data: Compound) -> Result<bool, mod_api::BlockEntityError> {
        use mod_api::__private::game::Fields;
        self.data.insert(e.fields().position, data);
        Ok(true)
    }
}
impl DisplaysServerHost for Sim {
    fn display(&self, e: EntityRef) -> Option<DisplayRef> {
        self.ent(e).map(|_| DisplayRef::new(e))
    }
}
impl DisplaysBackend for Sim {
    fn display_transformation(&self, d: DisplayRef) -> Option<Transformation> {
        Some(self.ent(d.entity())?.turn.clone())
    }
    fn display_block_state(&self, d: DisplayRef) -> Option<BlockState> {
        Some(self.ent(d.entity())?.state)
    }
}
impl DisplaysBackendMut for Sim {
    fn display_set_view_range(&mut self, d: DisplayRef, _: f32) -> bool {
        self.ent(d.entity()).is_some()
    }
    fn display_set_block_state(&mut self, d: DisplayRef, s: BlockState) -> bool {
        self.here.get_mut(&d.entity().id()).map(|e| e.state = s).is_some()
    }
    fn display_set_interpolation_duration(&mut self, d: DisplayRef, _: i32) -> bool {
        self.ent(d.entity()).is_some()
    }
    fn display_set_teleport_duration(&mut self, d: DisplayRef, _: i32) -> bool {
        self.ent(d.entity()).is_some()
    }
    fn display_set_transformation(&mut self, d: DisplayRef, t: Transformation) -> bool {
        self.here.get_mut(&d.entity().id()).map(|e| e.turn = t).is_some()
    }
}
impl ItemEntitiesHost for Sim {
    fn item_entity(&self, _: EntityRef) -> Option<mod_api::ItemEntityRef> {
        None
    }
}
impl EntitiesBackend for Sim {
    fn entity_tags(&self, e: EntityRef) -> Option<Vec<String>> {
        Some(self.ent(e)?.tags.clone())
    }
    fn entity_position(&self, e: EntityRef) -> Option<[f64; 3]> {
        Some(self.ent(e)?.pos.to_array())
    }
    fn entity_kind(&self, _: EntityRef) -> Option<mod_api::EntityTypeKey> {
        None
    }
    fn entity_velocity(&self, e: EntityRef) -> Option<[f64; 3]> {
        Some(self.ent(e)?.cart?.1.to_array())
    }
}
impl EntitiesBackendMut for Sim {
    fn entity_discard(&mut self, e: EntityRef) -> bool {
        self.here.remove(&e.id()).is_some()
    }
    fn entity_add_tag(&mut self, e: EntityRef, t: &str) -> bool {
        self.here.get_mut(&e.id()).map(|e| e.tags.push(t.to_owned())).is_some()
    }
    fn entity_remove_tag(&mut self, e: EntityRef, t: &str) -> bool {
        self.here.get_mut(&e.id()).map(|e| e.tags.retain(|x| x != t)).is_some()
    }
    /// В выгруженном чанке сущности нет: она ушла вместе с ним на диск.
    fn entity_teleport_to(&mut self, e: EntityRef, at: [f64; 3], _: Option<[f32; 2]>) -> bool {
        let Some(mut x) = self.here.remove(&e.id()) else { return false };
        x.pos = at.into();
        if self.chunks.contains(&chunk_at(x.pos)) {
            self.here.insert(e.id(), x);
        } else {
            self.away.push(x);
        }
        true
    }
    fn entity_set_velocity(&mut self, e: EntityRef, v: [f64; 3]) -> bool {
        self.here.get_mut(&e.id()).and_then(|e| e.cart.as_mut()).map(|c| c.1 = v.into()).is_some()
    }
    fn entity_uuid(&mut self, e: EntityRef) -> Option<u128> {
        Some(self.ent(e)?.cart?.0)
    }
}

/// Хранилище одно на процесс: тесты с ним идут по одному.
static ONE: Mutex<()> = Mutex::new(());

struct Game {
    sim: Sim,
    st: State,
    dim: String,
}

const HOME: DVec3 = DVec3::new(8.0, 100.0, 8.0);

fn plot_base(n: i32) -> IVec3 {
    IVec3::new(plot::X0 + 64 * n, 100, plot::Z0)
}
fn house() -> Vec<(IVec3, &'static str)> {
    vec![(IVec3::ZERO, "minecraft:stone"), (IVec3::X, "minecraft:chest"), (IVec3::X * 2, "minecraft:oak_planks")]
}
fn output(n: i32) -> Compound {
    let mut c = Compound::new();
    c.insert("OutputSignal".into(), Tag::Int(n));
    c
}
fn chest(n: i32) -> Compound {
    let mut c = Compound::new();
    c.insert("Marker".into(), Tag::Int(n));
    c
}

impl Game {
    fn new(name: &str) -> Self {
        let sim = Sim::new(name);
        bind_world(Some(sim.dir.clone()));
        Game { sim, st: State::default(), dim: format!("qa:keep-{name}") }.open()
    }
    fn open(mut self) -> Self {
        let mut world = LevelWorld::new();
        world.scene.kill_y = -192.0;
        self.st.worlds.insert(self.dim.clone(), world);
        self.st.next_uid = 1000;
        self
    }
    /// Выйти из мира и зайти снова: память мода пуста, чанки выгружены.
    fn reopen(mut self) -> Self {
        before_exit(&mut self.sim, &mut self.st);
        for c in self.sim.chunks.clone() {
            self.sim.unload(c);
        }
        self.st = State::default();
        bind_world(Some(self.sim.dir.clone()));
        self.open()
    }
    fn world(&mut self) -> &mut LevelWorld {
        self.st.worlds.get_mut(&self.dim).unwrap()
    }
    fn adopt(&mut self) -> usize {
        let level = self.sim.level();
        adopt_saved_bodies(&mut self.sim, &self.dim, level, &mut self.st)
    }
    fn jobs(&mut self, ticks: u64) {
        let level = self.sim.level();
        for _ in 0..ticks {
            let world = self.st.worlds.get_mut(&self.dim).unwrap();
            world.tick += 1;
            plotsrv::run_jobs(&mut self.sim, &self.dim, level, world);
        }
    }
    fn only(&mut self) -> u64 {
        let ids: Vec<u64> = self.world().subs.keys().copied().collect();
        assert_eq!(ids.len(), 1, "постройка одна");
        ids[0]
    }
    fn shown(&mut self, id: u64) -> Vec<(IVec3, &'static str)> {
        let mut v: Vec<_> = self.world().subs[&id].visuals.iter().map(|v| (v.local, name_of(v.state))).collect();
        v.sort_by_key(|v| v.0.to_array());
        v
    }
    fn on_plot(&self, base: IVec3) -> Vec<(IVec3, &'static str)> {
        house().iter().map(|c| (c.0, self.sim.block(base + c.0))).collect()
    }
}

macro_rules! in_world {
    () => {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let _phase = mod_api::__private::PhaseOwner::scope(mod_api::__private::ModPhase::World);
    };
}

#[path = "keep_play_tests.rs"]
mod play;

/// То, что стирало постройки: вид на диске есть, а участок пуст.
#[test]
fn a_saved_structure_whose_plot_is_empty_gets_its_blocks_back() {
    in_world!();
    let (mut g, base) = (Game::new("empty"), plot_base(1));
    g.sim.load([0, 0]);
    g.sim.saved(Some(base), HOME, 1, &house());
    assert_eq!(g.adopt(), 1);
    g.jobs(30);
    let id = g.only();
    assert_eq!(g.on_plot(base)[0].1, "minecraft:air", "сперва подождать диск");
    assert!(!g.world().subs[&id].plot_ready);
    g.jobs(60);
    assert_eq!(g.on_plot(base), house());
    assert_eq!(g.shown(id), house());
    assert!(g.world().subs[&id].plot_ready);
}

#[test]
fn a_plot_that_kept_only_some_blocks_is_completed_and_the_rest_is_untouched() {
    in_world!();
    let (mut g, base) = (Game::new("partial"), plot_base(2));
    g.sim.load([0, 0]);
    g.sim.saved(Some(base), HOME, 1, &house());
    g.sim.fill_plot(base, &[(IVec3::X, "minecraft:chest")]);
    g.sim.data.insert((base + IVec3::X).to_array(), chest(7));
    g.adopt();
    g.jobs(2);
    assert_eq!(g.on_plot(base), house());
    assert_eq!(g.sim.data[&(base + IVec3::X).to_array()], chest(7), "содержимое не тронуто");
}

/// Выход до того, как загрузились чанки участка: блоки были только в памяти.
#[test]
fn an_exit_before_the_plot_is_written_keeps_blocks_and_contents() {
    in_world!();
    let (mut g, base) = (Game::new("unwritten"), plot_base(3));
    g.sim.load([0, 0]);
    g.sim.disk = false;
    g.sim.saved(Some(base), HOME, 1, &house());
    g.adopt();
    let tick = g.world().tick;
    let write = house().iter().map(|(l, n)| (*l, state_of(n), (*n == "minecraft:chest").then(|| chest(5)))).collect();
    g.world().jobs = vec![plotsrv::Job::new(base, IVec3::ZERO, IVec3::X * 2, Some(write), tick)];
    g.jobs(5);
    let mut g = g.reopen();
    assert_eq!(g.on_plot(base)[0].1, "minecraft:air");
    g.sim.disk = true;
    g.sim.load([0, 0]);
    assert_eq!(g.adopt(), 1);
    g.jobs(3);
    assert_eq!(g.on_plot(base), house());
    assert_eq!(g.sim.data[&(base + IVec3::X).to_array()], chest(5));
    // Дописано: в следующий раз файл уже не нужен, и новое содержимое он не затирает.
    save(&g.sim, &g.st);
    assert!(!g.sim.dir.join("physblock/unwritten.nbt").exists());
}

#[test]
fn a_leftover_write_never_replaces_a_plot_that_was_saved_after_all() {
    in_world!();
    let (mut g, base) = (Game::new("late"), plot_base(4));
    g.sim.load([0, 0]);
    g.sim.disk = false;
    g.sim.saved(Some(base), HOME, 1, &house());
    g.adopt();
    let write = house().iter().map(|(l, n)| (*l, state_of(n), (*n == "minecraft:chest").then(|| chest(5)))).collect();
    g.world().jobs = vec![plotsrv::Job::new(base, IVec3::ZERO, IVec3::X * 2, Some(write), 0)];
    let mut g = g.reopen();
    g.sim.fill_plot(base, &house());
    g.sim.data.insert((base + IVec3::X).to_array(), chest(9));
    g.sim.disk = true;
    g.sim.load([0, 0]);
    g.adopt();
    g.jobs(3);
    assert_eq!(g.sim.data[&(base + IVec3::X).to_array()], chest(9));
}

/// Телепорт туда и обратно: сущности те же, ссылки новые.
#[test]
fn a_reloaded_chunk_gives_the_structure_its_displays_back() {
    in_world!();
    let (mut g, base) = (Game::new("reload"), plot_base(5));
    g.sim.load([0, 0]);
    g.sim.saved(Some(base), HOME, 1, &house());
    g.sim.fill_plot(base, &house());
    g.adopt();
    g.jobs(2);
    let id = g.only();
    for _ in 0..4 {
        g.sim.unload([0, 0]);
        g.adopt();
        g.sim.load([0, 0]);
        g.adopt();
    }
    assert_eq!(g.only(), id);
    assert_eq!(g.sim.uids(), [1, 2, 3], "ни пропавших, ни лишних");
    let live = g.world().subs[&id].visuals.iter().map(|v| v.display.unwrap()).collect::<Vec<_>>();
    assert!(live.iter().all(|d| g.sim.ent(d.entity()).is_some()), "ссылки живые");
    // И после выхода она на месте.
    let mut g = g.reopen();
    g.sim.load([0, 0]);
    assert_eq!(g.adopt(), 1);
    g.jobs(2);
    let id = g.only();
    assert_eq!(g.shown(id), house());
    assert_eq!(g.on_plot(base), house());
}

/// Блок убран, пока его сущность выгружена: она не должна вернуться второй постройкой.
#[test]
fn a_block_removed_while_its_display_is_unloaded_does_not_come_back() {
    in_world!();
    let (mut g, base) = (Game::new("gone"), plot_base(6));
    g.sim.load([0, 0]);
    g.sim.saved(Some(base), HOME, 1, &house());
    g.sim.fill_plot(base, &house());
    g.adopt();
    g.jobs(2);
    let id = g.only();
    g.sim.unload([0, 0]);
    let world = g.st.worlds.get_mut(&g.dim).unwrap();
    remove_visuals(&mut g.sim, &g.dim, world, id);
    // Память об этом переживает и выход.
    let mut g = g.reopen();
    g.sim.load([0, 0]);
    assert_eq!(g.adopt(), 0);
    assert!(g.world().subs.is_empty() && g.sim.uids().is_empty());
}

#[test]
fn displays_lost_from_a_loaded_place_are_made_again_before_the_exit() {
    in_world!();
    let (mut g, base) = (Game::new("heal"), plot_base(7));
    g.sim.load([0, 0]);
    g.sim.saved(Some(base), HOME, 1, &house());
    g.sim.fill_plot(base, &house());
    g.adopt();
    g.jobs(2);
    g.sim.here.clear();
    // Чанк мог ещё грузиться: сразу ничего не создаётся.
    g.adopt();
    assert!(g.sim.here.is_empty());
    g.world().tick += 30;
    g.adopt();
    assert!(g.sim.here.is_empty());
    let mut g = g.reopen();
    assert_eq!(g.sim.uids().len(), 3);
    g.sim.load([0, 0]);
    assert_eq!(g.adopt(), 1);
    let id = g.only();
    assert_eq!(g.shown(id), house());
}

#[test]
fn displays_lost_for_long_are_made_again_during_play_once() {
    in_world!();
    let (mut g, base) = (Game::new("heal2"), plot_base(8));
    g.sim.load([0, 0]);
    g.sim.saved(Some(base), HOME, 1, &house());
    g.sim.fill_plot(base, &house());
    g.adopt();
    g.jobs(2);
    let first = *g.sim.here.keys().next().unwrap();
    g.sim.here.remove(&first);
    for _ in 0..6 {
        g.world().tick += 30;
        g.adopt();
    }
    assert_eq!(g.sim.uids().len(), 3, "одна новая сущность, без копий");
    // Прежняя всё-таки нашлась: она лишняя.
    g.sim.saved(Some(base), HOME, 1, &house()[..1]);
    g.adopt();
    assert_eq!(g.sim.uids().len(), 3);
    assert_eq!(g.world().subs.len(), 1);
}

/// Ротор внутри корпуса: один центр масс, участки разные.
#[test]
fn two_structures_around_one_centre_stay_two() {
    in_world!();
    let (mut g, a, b) = (Game::new("nested"), plot_base(9), plot_base(10));
    g.sim.load([0, 0]);
    let hull = [(IVec3::ZERO, "minecraft:stone"), (IVec3::X, "minecraft:stone"), (IVec3::X * 2, "minecraft:stone")];
    let rotor = [(IVec3::ZERO, "minecraft:oak_planks")];
    g.sim.saved(Some(a), HOME, 1, &hull);
    g.sim.saved(Some(b), HOME, 11, &rotor);
    g.sim.fill_plot(a, &hull);
    g.sim.fill_plot(b, &rotor);
    assert_eq!(g.adopt(), 2);
    let mut sizes: Vec<usize> = g.world().subs.values().map(|s| s.visuals.len()).collect();
    sizes.sort_unstable();
    assert_eq!(sizes, [1, 3]);
    assert_eq!(g.sim.uids().len(), 4, "ни один блок не выброшен");
}

/// Сущности тела сохранились в разных чанках и загрузились порознь.
#[test]
fn a_part_that_loads_later_joins_its_structure() {
    in_world!();
    let (mut g, base) = (Game::new("late-part"), plot_base(11));
    g.sim.load([0, 0]);
    g.sim.saved(Some(base), HOME, 1, &house());
    g.sim.fill_plot(base, &house());
    let last = *g.sim.here.keys().last().unwrap();
    let part = g.sim.here.remove(&last).unwrap();
    assert_eq!(g.adopt(), 1);
    g.jobs(2);
    g.sim.add(part);
    g.adopt();
    g.jobs(2);
    let id = g.only();
    assert_eq!(g.shown(id), house());
    assert_eq!(g.on_plot(base), house());
}

#[test]
fn a_hidden_block_takes_its_look_from_the_plot_and_foreign_displays_are_left_alone() {
    in_world!();
    let (mut g, base) = (Game::new("hidden"), plot_base(12));
    g.sim.load([0, 0]);
    g.sim.saved(Some(base), HOME, 1, &house());
    g.sim.fill_plot(base, &house());
    let first = *g.sim.here.keys().next().unwrap();
    g.sim.here.get_mut(&first).unwrap().state = state_of("minecraft:air");
    g.sim.add(Ent { pos: HOME, tags: vec![TAG.into(), "pb77".into()], state: state_of("minecraft:stone"), turn: Transformation::IDENTITY, cart: None });
    // Участок ещё не прочитан: блок ждёт, а не стирается.
    g.adopt();
    assert_eq!(g.sim.uids().len(), 4);
    g.jobs(2);
    g.adopt();
    let id = g.only();
    assert_eq!(g.shown(id), house());
    assert!(g.sim.uids().contains(&77));
}

/// Край загруженного мира: в выгруженном чанке для физики нет земли, и тело упало бы.
#[test]
fn a_structure_waits_at_an_unloaded_place_and_goes_on_with_its_speed() {
    in_world!();
    let (mut g, base) = (Game::new("edge"), plot_base(13));
    g.sim.load([0, 0]);
    g.sim.saved(Some(base), HOME, 1, &house());
    g.sim.fill_plot(base, &house());
    g.adopt();
    g.jobs(2);
    let id = g.only();
    let all = |_: [i32; 2]| true;
    wake_saved(g.world(), &all);
    assert!(g.world().waking.is_empty());
    let speed = DVec3::new(1.0, 0.0, 0.5);
    g.world().scene.set_velocity(id, speed, DVec3::ZERO);
    let at = g.world().scene.pose(id).unwrap().origin;
    let none = |_: [i32; 2]| false;
    for _ in 0..400 {
        let w = g.world();
        w.tick += 1;
        hold_at_edge(w, &none);
        wake_saved(w, &none);
        w.scene.step(DT, SUBSTEPS);
    }
    assert!(g.world().scene.pose(id).unwrap().origin.distance(at) < 1e-6, "стоит, сколько бы ни ждали");
    let w = g.world();
    wake_saved(w, &all);
    assert!(w.waking.is_empty());
    assert!((w.scene.linvel(id) - speed).length() < 1e-6);
}

/// Разборка в выгруженном месте теряла блоки: ставить их некуда.
#[test]
fn a_structure_is_not_settled_where_the_world_is_not_loaded() {
    in_world!();
    let (mut g, base) = (Game::new("settle"), plot_base(14));
    g.sim.load([0, 0]);
    g.sim.saved(Some(base), HOME, 1, &house());
    g.sim.fill_plot(base, &house());
    g.adopt();
    let id = g.only();
    let settle = |g: &mut Game| {
        let world = g.st.worlds.get_mut(&g.dim).unwrap();
        settle_body(&mut g.sim, &g.dim, world, id, Settle::Force)
    };
    assert!(!settle(&mut g), "участок ещё не прочитан");
    g.jobs(2);
    g.sim.unload([0, 0]);
    assert!(!settle(&mut g), "место выгружено");
    assert_eq!(g.shown(id), house());
    assert_eq!(g.on_plot(base), house());
}

#[test]
fn the_leftover_file_round_trips() {
    let mut a = Store::default();
    a.cells.insert(("qa:x".into(), IVec3::new(1, -2, 3)), vec![(IVec3::new(-4, 5, 6), "minecraft:chest[facing=east]".into(), Some(chest(3))), (IVec3::ZERO, "minecraft:stone".into(), None)]);
    a.gone.extend([1, u64::MAX, 77]);
    let bytes = Tag::Compound(a.encode()).to_network_bytes().unwrap();
    let Ok((Tag::Compound(root), _)) = Tag::from_network_bytes(&bytes, Some(u64::MAX)) else { panic!() };
    let mut b = Store::default();
    b.decode(&root);
    assert_eq!(a.cells, b.cells);
    assert_eq!(a.gone, b.gone);
}

impl Game {
    /// Тик физики, как в `tick_world`: прочитать мир у тел, придержать, шагнуть. Что упало за мир.
    fn play(&mut self, ticks: u64, held: bool) -> Vec<u64> {
        let level = self.sim.level();
        let Game { sim, st, dim } = self;
        let w = st.worlds.get_mut(dim.as_str()).unwrap();
        let chunk = |c: [i32; 2]| sim.chunks.contains(&c);
        let mut fell = Vec::new();
        for _ in 0..ticks {
            w.tick += 1;
            for k in w.scene.needed_sections(2.0, true) {
                if !w.scene.has_section(k) || w.provisional.contains(&k) {
                    if reload_section(sim, level, w, k) { w.provisional.insert(k) } else { w.provisional.remove(&k) };
                }
            }
            if held {
                hold_at_edge(w, &chunk);
                wake_saved(w, &chunk);
            }
            fell.extend(w.scene.step(DT, SUBSTEPS));
        }
        fell
    }
    /// Постройка на земле плоского мира, только что собранная из сохранения.
    fn on_ground(&mut self, base: IVec3) -> u64 {
        self.sim.load([0, 0]);
        self.sim.saved(Some(base), DVec3::new(8.0, -59.0, 8.0), 1, &house());
        self.sim.fill_plot(base, &house());
        self.adopt();
        self.jobs(2);
        self.only()
    }
}

/// Чанки 3×3 вокруг места постройки.
fn around(x: i32) -> Vec<[i32; 2]> {
    (x - 1..=x + 1).flat_map(|x| (-1..=1).map(move |z| [x, z])).collect()
}

/// Так пропадали постройки после прыжка: игрок уже улетел, чанк выгружен, а тело только что собрано
/// из сохранения. Земли под ним нет, оно падало под мир, и его удаляли вместе с участком.
#[test]
fn a_loaded_structure_does_not_fall_where_the_ground_is_not_loaded() {
    in_world!();
    for held in [false, true] {
        let (mut g, base) = (Game::new(if held { "sink-held" } else { "sink-free" }), plot_base(15));
        let id = g.on_ground(base);
        let rest = g.world().scene.pose(id).unwrap().origin;
        g.sim.unload([0, 0]);
        if !held {
            g.world().waking.clear();
            g.world().scene.set_carried(id, false);
            assert_eq!(g.play(200, false), [id], "без защиты падает за мир");
            continue;
        }
        assert!(g.play(400, true).is_empty());
        assert_eq!(g.world().scene.pose(id).unwrap().origin, rest);
        around(0).iter().for_each(|c| g.sim.load(*c));
        assert!(g.play(200, true).is_empty() && g.world().waking.is_empty());
        let end = g.world().scene.pose(id).unwrap().origin;
        assert!((end.y + 60.0).abs() < 0.05, "стоит на земле: {end}");
    }
}

/// Старая постройка далеко и выгружена, игрок собирает новую: сборка перечитывала мир вокруг всех
/// тел, выгруженная земля под старой читалась пустой, и та за 3–7 секунд падала под мир.
#[test]
fn assembling_far_away_leaves_an_unloaded_structure_alone() {
    in_world!();
    let (mut g, base) = (Game::new("far-assembly"), plot_base(21));
    let old = g.on_ground(base);
    around(0).iter().for_each(|c| g.sim.load(*c));
    assert!(g.play(200, true).is_empty());
    let rest = g.world().scene.pose(old).unwrap().origin;
    assert!(g.world().scene.is_sleeping(old) && g.world().waking.is_empty());

    // Игрок ушёл: место старой постройки выгружено; далеко от неё он собирает новую.
    around(0).iter().for_each(|c| g.sim.unload(*c));
    around(30).iter().for_each(|c| g.sim.load(*c));
    let at = IVec3::new(488, -60, 8);
    g.sim.blocks.insert(at.to_array(), state_of("minecraft:stone"));
    let dim = g.dim.clone();
    let made = g.st.assemble(&mut g.sim, &dim, &[at], |_| DVec3::ZERO, |_| DVec3::ZERO, true);
    assert_eq!(made, (1, 1));
    // Без `hold_at_edge`: сама сборка не должна тревожить старую.
    assert_eq!(g.play(200, false), Vec::<u64>::new(), "постройка упала за мир");
    let end = g.world().scene.pose(old).unwrap().origin;
    assert!((end - rest).length() < 1e-6, "сдвинулась: {rest} {end}");
}

/// Выход компаратора лежит отдельно от блока: сборка его теряла, и он показывал 0.
#[test]
fn a_comparator_keeps_its_output_when_it_moves_to_a_plot() {
    in_world!();
    let (mut g, base) = (Game::new("comparator"), plot_base(20));
    let (from, stone) = (IVec3::new(3, 90, 3), IVec3::new(4, 90, 3));
    g.sim.load([0, 0]);
    let comparator = state_of("minecraft:comparator");
    g.sim.blocks.insert(from.to_array(), comparator);
    g.sim.blocks.insert(stone.to_array(), state_of("minecraft:stone"));
    g.sim.data.insert(from.to_array(), output(11));
    let level = g.sim.level();
    let data = plotsrv::comparator_data(&g.sim, level, from, comparator);
    assert_eq!(data, Some(output(11)));
    assert_eq!(plotsrv::comparator_data(&g.sim, level, stone, state_of("minecraft:stone")), None);

    g.sim.saved(Some(base), HOME, 1, &[(IVec3::ZERO, "minecraft:comparator")]);
    assert_eq!(g.adopt(), 1);
    let write = vec![(IVec3::ZERO, comparator, data)];
    g.world().jobs = vec![plotsrv::Job::new(base, IVec3::ZERO, IVec3::ZERO, Some(write), 0)];
    g.jobs(2);
    assert_eq!(g.sim.block(base), "minecraft:comparator");
    assert_eq!(g.sim.data[&base.to_array()], output(11));

    // Потом его просят свериться с соседями: сундук рядом мог встать позже.
    for _ in 0..60 {
        let world = g.st.worlds.get_mut(&g.dim).unwrap();
        world.tick += 1;
        plotsrv::recheck(&mut g.sim, level, world);
    }
    assert!(g.sim.told.contains(&base.to_array()));
    assert!(g.world().recheck.is_empty());
}
