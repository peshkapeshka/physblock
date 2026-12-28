//! Create 6.0.10 (MIT): BlueprintItem, BlueprintEntity, BlueprintMenu,
//! BlueprintScreen, BlueprintRenderer, BlueprintOverlayRenderer,
//! BlueprintAssignCompleteRecipePacket, BlueprintTransferHandler.
use super::*;
use mod_api::{
    AttachmentCodec, AttachmentType, BlockFace, Compound, DrawContext, Holder, HostTransaction,
    InteractionResult, ItemPlace, ItemResource, ItemStack, LivingRef, PayloadCodec, RecipeInput,
    RecipeMatch, Tag,
};

pub const ID: &str = "create:crafting_blueprint";
pub const MODELS: [&str; 3] = [
    "create:entity/crafting_blueprint_small",
    "create:entity/crafting_blueprint_medium",
    "create:entity/crafting_blueprint_large",
];
static DATA: AttachmentType<Compound> = AttachmentType {
    namespace: "physblock",
    name: "crafting_blueprint",
    default: Compound::new,
    codec: Some(AttachmentCodec {
        encode: |c| Ok(c.clone()),
        decode: |c| Ok(c.clone()),
    }),
    copy_on_death: false,
    sync: true,
};
type Cell = [Option<ItemStack>; 11];
#[derive(Clone, Copy, Debug)]
pub(crate) struct Frame {
    pub anchor: IVec3,
    pub normal: IVec3,
    pub up: IVec3,
    pub n: i32,
}
fn get<'a>(c: &'a Compound, k: &str) -> Option<&'a Tag> {
    c.get(&k.into())
}
fn point(c: &Compound, k: &str) -> Option<IVec3> {
    crate::schematic_io::xyz(get(c, k)?).map(IVec3::from_array)
}
pub(crate) fn valid_axis(v: IVec3) -> bool {
    v.as_dvec3().length_squared() == 1.
}
impl Frame {
    /// From the entity's middle to its flat model.
    pub(crate) fn pose(self, d: &mut dyn mod_api::BlockEntityDrawContext) {
        let n = self.normal;
        let yaw = if n.y == 0 {
            (n.x as f32).atan2(n.z as f32).to_degrees()
        } else {
            (self.up.x as f32).atan2(self.up.z as f32).to_degrees()
        };
        d.rotate_about([0., 1., 0.], yaw, [0.; 3]);
        d.rotate_about([1., 0., 0.], 90. - 90. * n.y as f32, [0.; 3]);
        d.translate([-0.5, -1. / 32., -0.5]);
        if self.n == 2 {
            d.translate([0.5, 0., -0.5]);
        }
    }
    fn right(self) -> IVec3 {
        self.up.cross(self.normal)
    }
    pub(crate) fn base(self) -> DVec3 {
        self.anchor.as_dvec3() + 0.5 - self.normal.as_dvec3() * 0.46875
    }
    pub(crate) fn center(self) -> DVec3 {
        self.base()
            + if self.n == 2 {
                (self.right() + self.up).as_dvec3() * 0.5
            } else {
                DVec3::ZERO
            }
    }
    pub(crate) fn read(c: &Compound) -> Option<Self> {
        let anchor = point(c, "At")?;
        let normal = point(c, "Facing")?;
        let up = point(c, "Up")?;
        let n = crate::schematic_io::int(get(c, "Size"))?;
        (anchor.x.unsigned_abs() < 30_000_000
            && anchor.z.unsigned_abs() < 30_000_000
            && anchor.y.unsigned_abs() < 2048
            && valid_axis(normal)
            && valid_axis(up)
            && up.dot(normal) == 0
            && (1..=3).contains(&n))
        .then_some(Self {
            anchor,
            normal,
            up,
            n,
        })
    }
    pub(crate) fn write(self) -> Compound {
        Compound::from_iter([
            (
                "At".into(),
                crate::schematic_io::list_xyz(self.anchor.to_array()),
            ),
            (
                "Facing".into(),
                crate::schematic_io::list_xyz(self.normal.to_array()),
            ),
            (
                "Up".into(),
                crate::schematic_io::list_xyz(self.up.to_array()),
            ),
            ("Size".into(), Tag::Int(self.n)),
        ])
    }
    pub(crate) fn cells(self) -> impl Iterator<Item = IVec3> {
        (0..self.n).flat_map(move |v| {
            (0..self.n).map(move |u| {
                self.anchor
                    + self.right() * (u - (self.n - 1) / 2)
                    + self.up * (v - (self.n - 1) / 2)
            })
        })
    }
    pub(crate) fn extent(self) -> DVec3 {
        let size = f64::from(self.n) * 0.5;
        DVec3::splat(size) - self.normal.as_dvec3().abs() * (size - 1. / 32.)
    }
    pub(crate) fn overlaps(self, other: Self) -> bool {
        (self.center() - other.center())
            .abs()
            .cmplt(self.extent() + other.extent() - DVec3::splat(1e-6))
            .all()
    }
    pub(crate) fn hit(self, src: DVec3, dir: DVec3, max: f64) -> Option<(f64, usize)> {
        let normal = self.normal.as_dvec3();
        let dot = dir.dot(normal);
        if dot >= -0.000001 {
            return None;
        }
        let t = (self.center() - src).dot(normal) / dot;
        if !(0. ..=max).contains(&t) {
            return None;
        }
        let offset = src + t * dir - self.center();
        let half = f64::from(self.n) * 0.5;
        let u = offset.dot(self.right().as_dvec3()) + half;
        let v = offset.dot(self.up.as_dvec3()) + half;
        if !(0. ..2. * half).contains(&u) || !(0. ..2. * half).contains(&v) {
            return None;
        }
        Some((
            t,
            (u.floor() as usize) + (v.floor() as usize) * self.n as usize,
        ))
    }
}
fn cell(c: &Compound, h: &dyn Host, n: usize) -> Cell {
    let key = format!("C{n}");
    let section = get(c, &key);
    std::array::from_fn(|i| {
        let k = i.to_string();
        let Some(Tag::Compound(s)) = section.and_then(|c| c.get(&k)) else {
            return None;
        };
        ItemStack::from_nbt(h, s)
    })
}
fn set_cell(c: &mut Compound, h: &dyn Host, n: usize, items: &Cell) {
    let a = Compound::from_iter(items.iter().enumerate().filter_map(|(i, s)| {
        let n = i.to_string();
        Some((n.as_str().into(), Tag::Compound(s.as_ref()?.to_nbt(h)?)))
    }));
    c.insert(format!("C{n}").as_str().into(), Tag::Compound(a));
}
pub(crate) fn face(v: IVec3) -> BlockFace {
    match v {
        IVec3::X => BlockFace::East,
        IVec3::NEG_X => BlockFace::West,
        IVec3::Y => BlockFace::Up,
        IVec3::NEG_Y => BlockFace::Down,
        IVec3::Z => BlockFace::South,
        _ => BlockFace::North,
    }
}
fn supports(h: &dyn Host, l: LevelRef, f: Frame) -> Option<bool> {
    for p in f.cells() {
        let behind = p - f.normal;
        if !l.is_loaded(h, p.to_array()) || !l.is_loaded(h, behind.to_array()) {
            return None;
        }
        if crate::plot::in_area(p.x, p.z)
            || !crate::schematics::air(&crate::schematics::state(h, l, p.to_array()))
            || !(l
                .block_face_sturdy(
                    h,
                    behind.to_array(),
                    face(f.normal),
                    mod_api::SupportType::Center,
                )
                .unwrap_or(false)
                || l.is_redstone_conductor(h, behind.to_array())
                    .unwrap_or(false))
        {
            return Some(false);
        }
    }
    Some(true)
}
fn item(h: &dyn Host, n: u32) -> Option<ItemStack> {
    crate::sawing::stack_of(h, ID, n)
}
fn drop_item(h: &mut dyn ServerHost, l: LevelRef, e: EntityRef, creative: bool) {
    let pos = e.position(h);
    if e.discard(h)
        && let Some([x, y, z]) = pos
    {
        let _ = l.play_sound(
            h,
            "minecraft:entity.painting.break",
            [x, y, z],
            mod_api::SoundSource::Blocks,
            1.,
            1.,
        );
        if !creative
            && crate::fx::rule(h, l, "entity_drops")
            && let Some(s) = item(h, 1)
        {
            let _ = l.spawn_item(h, x, y, z, s, 10);
        }
    }
}
struct Item;
#[mod_api::horizon_part]
impl mod_api::ItemPart for Item {
    fn use_on(&self, h: HostSide, e: &mut mod_api::UseOnEvent<'_>) -> Option<InteractionResult> {
        let HostSide::Server(h) = h else {
            return Some(InteractionResult::Success);
        };
        let p = h.player(e.player)?;
        let l = p.level(h)?;
        let f = IVec3::from_array(e.face);
        if !valid_axis(f) || p.may_build(h) != Some(true) {
            return Some(InteractionResult::Fail);
        }
        let a = IVec3::from_array(e.pos) + f;
        let at = p.entity().eye_position(h)?;
        if a.as_dvec3().distance(DVec3::from_array(at)) > 8. || crate::plot::in_area(a.x, a.z) {
            return Some(InteractionResult::Fail);
        }
        let view = p
            .entity()
            .rotation(h)
            .map(|[yaw, _]| crate::packager::ordered_by_nearest(yaw, 0.)[0])
            .unwrap_or(IVec3::Z);
        let up = if f.y == 0 { IVec3::Y } else { view * f.y };
        let frame = (1..=3)
            .rev()
            .map(|n| Frame {
                anchor: a,
                normal: f,
                up,
                n,
            })
            .find(|frame| {
                if supports(h, l, *frame) != Some(true) {
                    return false;
                }
                let c = frame.center();
                let search = frame.extent() + DVec3::splat(2.);
                let Some(v) = l.entities_in(h, (c - search).to_array(), (c + search).to_array())
                else {
                    return false;
                };
                if v.len() > 256 {
                    return false;
                }
                for e in v {
                    if e.kind(h).is_none_or(|k| k.id(h) != ID) {
                        continue;
                    }
                    if DATA
                        .get_existing(h, Holder::Entity(e.id()))
                        .ok()
                        .flatten()
                        .as_ref()
                        .and_then(Frame::read)
                        .is_some_and(|o| frame.overlaps(o))
                    {
                        return false;
                    }
                }
                true
            });
        let Some(frame) = frame else {
            return Some(InteractionResult::Fail);
        };
        let pos = frame.base().to_array();
        let dim = l.dimension().id(h)?;
        let nbt = Compound::from_iter([
            ("NoGravity".into(), Tag::Byte(1)),
            ("NoAI".into(), Tag::Byte(1)),
            ("Silent".into(), Tag::Byte(1)),
            ("PersistenceRequired".into(), Tag::Byte(1)),
        ]);
        let id = h.summon(&dim, ID, pos, nbt)?;
        let mob = h.entity(id)?;
        let data = frame.write();
        if DATA.set(h, Holder::Entity(id), data).is_err() {
            let _ = mob.discard(h);
            return Some(InteractionResult::Fail);
        }
        let _ = mob.set_no_gravity(h, true);
        let _ = mod_api::MobRef::new(mob).set_ai_paused(h, true);
        if p.is_creative(h) != Some(true) {
            let place = ItemPlace::PlayerHand {
                player: p.uuid(),
                hand: e.hand,
            };
            let res = ItemResource::of(e.stack);
            let ok = h
                .transaction(|h, tx| {
                    if place.extract(h, tx, &res, 1) == 1 {
                        Ok(true)
                    } else {
                        Err(())
                    }
                })
                .unwrap_or(false);
            if !ok {
                let _ = mob.discard(h);
                return Some(InteractionResult::Fail);
            }
        }
        let _ = l.play_sound(
            h,
            "minecraft:entity.painting.place",
            pos,
            mod_api::SoundSource::Blocks,
            1.,
            1.,
        );
        Some(InteractionResult::Success)
    }
}
static PENDING_BREAK: Mutex<Vec<u32>> = Mutex::new(Vec::new());
pub fn damage(e: &mod_api::LivingIncomingDamageEvent<'_>) -> Flow {
    if e.kind != ID && e.kind != crate::simulated::diagram::ID {
        return Flow::Continue;
    }
    if matches!(
        e.source.damage_type,
        "minecraft:generic_kill" | "minecraft:out_of_world"
    ) {
        return Flow::Continue;
    }
    if matches!(
        e.source.damage_type,
        "minecraft:explosion"
            | "minecraft:player_explosion"
            | "minecraft:arrow"
            | "minecraft:trident"
    ) {
        let mut t = PENDING_BREAK.lock().unwrap_or_else(|e| e.into_inner());
        if t.len() < 256 {
            t.push(e.entity as u32);
        }
    }
    Flow::Cancel
}
/// Something broke this one.
pub(crate) fn hurt(id: u32) -> bool {
    let mut q = PENDING_BREAK.lock().unwrap_or_else(|e| e.into_inner());
    q.iter().position(|i| *i == id).is_some_and(|i| {
        q.swap_remove(i);
        true
    })
}
pub fn entity_tick(h: &mut dyn ServerHost, e: EntityRef) {
    let Some(l) = e.level(h) else { return };
    let id = e.id();
    if hurt(id) {
        drop_item(h, l, e, false);
        return;
    }
    let Some(c) = DATA.get_existing(h, Holder::Entity(id)).ok().flatten() else {
        return;
    };
    let Some(f) = Frame::read(&c) else { return };
    if (l.game_time(h).unwrap_or_default() as u32).wrapping_add(id) & 15 == 0
        && supports(h, l, f) == Some(false)
    {
        drop_item(h, l, e, false);
        return;
    }
    let _ = e.set_velocity(h, [0.; 3]);
}
fn recipe(h: &dyn Host, l: LevelRef, grid: &[Option<ItemStack>]) -> Option<RecipeMatch> {
    if grid.len() != 9 {
        return None;
    }
    let i: Vec<_> = grid
        .iter()
        .enumerate()
        .filter_map(|(i, x)| x.as_ref().map(|_| i))
        .collect();
    let x0 = i.iter().map(|i| i % 3).min()?;
    let x1 = i.iter().map(|i| i % 3).max()?;
    let y0 = i.iter().map(|i| i / 3).min()?;
    let y1 = i.iter().map(|i| i / 3).max()?;
    let v = (y0..=y1)
        .flat_map(|y| (x0..=x1).map(move |x| grid[y * 3 + x].clone()))
        .collect();
    let k = mod_api::Identifier::parse("minecraft:crafting").ok()?;
    l.recipe_for(
        h,
        &k,
        &RecipeInput::Crafting {
            width: (x1 + 1 - x0) as u32,
            height: (y1 + 1 - y0) as u32,
            slots: v,
        },
    )
    .ok()?
}
fn ingredients(
    h: &mut dyn ServerHost,
    l: LevelRef,
    p: PlayerRef,
    filters: &Cell,
) -> Option<(Vec<(u32, ItemStack)>, RecipeMatch)> {
    let mut inv = p
        .inventory_slots(h)?
        .into_iter()
        .filter(|(i, _)| *i < 36)
        .map(|(i, s)| (i, Some(s)))
        .collect::<Vec<_>>();
    let mut used = vec![];
    let mut grid = vec![];
    for f in &filters[..9] {
        let Some(f) = f else {
            grid.push(None);
            continue;
        };
        let Some((i, slot)) = inv.iter_mut().find(|(_, s)| {
            s.as_ref()
                .is_some_and(|s| crate::filters::test(h, l, Some(f), s))
        }) else {
            return None;
        };
        let mut one = slot.as_ref()?.clone();
        one.set_count(1).ok()?;
        *slot = slot.take().and_then(|s| s.shrink(1));
        used.push((*i, one.clone()));
        grid.push(Some(one));
    }
    Some((used, recipe(h, l, &grid)?))
}
fn craft(h: &mut dyn ServerHost, l: LevelRef, p: PlayerRef, filters: &Cell) {
    let mut crafted = 0;
    for _ in 0..64 {
        let Some((used, result)) = ingredients(h, l, p, filters) else {
            break;
        };
        if crafted + result.output.count() > 64 {
            break;
        }
        let ok = h
            .transaction(|h, tx| {
                for (idx, s) in used {
                    let place = ItemPlace::PlayerSlot {
                        player: p.uuid(),
                        slot: idx as i32,
                    };
                    let res = ItemResource::of(&s);
                    if place.extract(h, tx, &res, 1) != 1 {
                        return Err(());
                    }
                }
                Ok(true)
            })
            .unwrap_or(false);
        if !ok {
            break;
        }
        let pos = p.entity().position(h).unwrap_or([0.; 3]);
        if crafted == 0 {
            let _ = l.play_sound(
                h,
                "minecraft:entity.item.pickup",
                pos,
                mod_api::SoundSource::Players,
                0.2,
                1.4,
            );
        }
        crafted += result.output.count();
        let _ = p.give_stack(h, result.output);
        for x in result.remainders.into_iter().flatten() {
            let _ = p.give_stack(h, x);
        }
        if p.entity().is_shift_key_down(h) != Some(true) {
            break;
        }
    }
}
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct Act {
    pub item: i32,
    pub region: i32,
    pub slot: i32,
    pub kind: u8,
    pub nonce: i64,
    /// Вид 5: стак для слота; вид 6: id рецепта.
    pub stack: Vec<u8>,
    pub recipe: String,
}
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct Open {
    pub item: i32,
    pub region: i32,
    pub nonce: i64,
    /// Инвентарь игрока: клиенту номера слотов вне окна контейнера недоступны.
    pub inv: Vec<InvSlot>,
}
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct InvSlot {
    pub slot: i32,
    pub stack: Vec<u8>,
}
fn inventory(h: &dyn Host, p: PlayerRef) -> Vec<InvSlot> {
    let slots = p.inventory_slots(h).unwrap_or_default().into_iter().filter(|(i, _)| *i < 36);
    slots.map(|(i, s)| InvSlot { slot: i as i32, stack: crate::filters::encode(h, Some(&s)) }).collect()
}
/// Пока окно открыто, инвентарь в нём живой.
fn refresh_inventory(h: &mut dyn ServerHost, l: LevelRef) {
    let open: Vec<_> = EDIT.lock().unwrap_or_else(|e| e.into_inner()).iter().filter(|(_, b)| b.l == l).map(|(u, b)| (*u, b.clone())).collect();
    for (u, b) in open {
        let Some(p) = h.player(u).filter(|p| p.level(h) == Some(l)) else {
            EDIT.lock().unwrap_or_else(|e| e.into_inner()).remove(&u);
            continue;
        };
        let inv = inventory(h, p);
        if inv == b.inv {
            continue;
        }
        if let Some(b) = EDIT.lock().unwrap_or_else(|e| e.into_inner()).get_mut(&u) {
            b.inv = inv.clone();
        }
        if let Some(t) = CLIENT.get() {
            let _ = t.send(h, p, &Open { item: b.ent.id() as i32, region: b.idx as i32, nonce: b.nonce, inv });
        }
    }
}
pub static SERVER: OnceLock<ToServer<Act>> = OnceLock::new();
pub static CLIENT: OnceLock<ToClient<Open>> = OnceLock::new();
static Q: Mutex<Vec<(u128, Act)>> = Mutex::new(Vec::new());
pub fn queue(p: u128, a: Act) {
    let mut q = Q.lock().unwrap_or_else(|e| e.into_inner());
    if q.len() < 128 && q.iter().filter(|(id, _)| *id == p).count() < 16 {
        q.push((p, a));
    }
}
#[derive(Clone)]
struct Bound {
    ent: EntityRef,
    idx: usize,
    l: LevelRef,
    nonce: i64,
    inv: Vec<InvSlot>,
}
static EDIT: LazyLock<Mutex<HashMap<u128, Bound>>> = LazyLock::new(Default::default);
fn line(h: &dyn Host, l: LevelRef, p: PlayerRef, f: Frame) -> Option<(f64, usize)> {
    let eye = DVec3::from_array(p.entity().eye_position(h)?);
    let dir = DVec3::from_array(p.entity().view_vector(h)?);
    let (d, i) = f.hit(
        eye,
        dir,
        if p.is_creative(h) == Some(true) {
            5.
        } else {
            4.5
        },
    )?;
    let to = eye + dir * (d - 0.005);
    if l.clip(
        h,
        eye.to_array(),
        to.to_array(),
        mod_api::ClipBlock::Outline,
        mod_api::ClipFluid::None,
    )
    .is_some_and(|x| !x.miss || x.world_border)
    {
        return None;
    }
    Some((d, i))
}
pub fn tick(h: &mut dyn ServerHost, l: LevelRef) {
    refresh_inventory(h, l);
    let events = {
        let mut q = Q.lock().unwrap_or_else(|e| e.into_inner());
        let (mut work, mut keep) = (vec![], vec![]);
        for (u, a) in std::mem::take(&mut *q) {
            if let Some(p) = h.player(u) {
                if p.level(h) == Some(l) {
                    work.push((p, a));
                } else {
                    keep.push((u, a));
                }
            }
        }
        *q = keep;
        work
    };
    for (p, a) in events {
        if p.is_spectator(h) == Some(true)
            || p.may_build(h) != Some(true)
            || p.is_fake(h) == Some(true)
        {
            continue;
        }
        let Ok(id) = u32::try_from(a.item) else {
            continue;
        };
        let Some(e) = h.entity(id) else { continue };
        if e.level(h) != Some(l) || e.kind(h).is_none_or(|k| k.id(h) != ID) {
            continue;
        }
        let key = Holder::Entity(id);
        let Some(mut data) = DATA.get_existing(h, key).ok().flatten() else {
            continue;
        };
        let Some(f) = Frame::read(&data) else {
            continue;
        };
        let i = a.region as usize;
        if i >= (f.n * f.n) as usize {
            continue;
        }
        let mut c = cell(&data, h, i);
        if a.kind <= 1 {
            if line(h, l, p, f).is_none_or(|(_, r)| r != i) {
                continue;
            }
            if a.kind == 1 {
                if c[9].is_none() {
                    {
                        let creative = p.is_creative(h) == Some(true);
                        drop_item(h, l, e, creative);
                    }
                } else {
                    set_cell(&mut data, h, i, &Default::default());
                    let _ = DATA.set(h, key, data);
                }
                continue;
            }
            let wrench = LivingRef::new(p.entity())
                .hand_item(h, Hand::Main)
                .is_some_and(|s| s.item().id(h) == "create:wrench");
            if !wrench && c[9].is_some() {
                craft(h, l, p, &c);
                continue;
            }
            let nonce = crate::stocklink::random_uuid() as i64;
            let inv = inventory(h, p);
            EDIT.lock().unwrap_or_else(|e| e.into_inner()).insert(
                p.uuid(),
                Bound {
                    ent: e,
                    idx: i,
                    l,
                    nonce,
                    inv: inv.clone(),
                },
            );
            if let Some(t) = CLIENT.get() {
                let _ = t.send(
                    h,
                    p,
                    &Open {
                        item: a.item,
                        region: a.region,
                        nonce,
                        inv,
                    },
                );
            }
        } else {
            let b = EDIT
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get(&p.uuid())
                .cloned();
            if b.is_none_or(|b| {
                b.ent != e
                    || b.l != l
                    || b.idx != i
                    || b.nonce != a.nonce
            }) || p
                .entity()
                .eye_position(h)
                .is_none_or(|v| DVec3::from_array(v).distance(f.center()) > 8.)
            {
                continue;
            }
            if a.kind == 4 {
                EDIT.lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .remove(&p.uuid());
                continue;
            }
            if a.kind == 3 {
                c = Default::default();
                data.insert(format!("Inferred{i}").as_str().into(), Tag::Byte(0));
            } else if a.kind == 6 {
                let Some(filled) = complete_recipe(h, &a.recipe) else { continue };
                c[..10].clone_from_slice(&filled);
            } else if !matches!(a.kind, 2 | 5) || !(0..1024).contains(&a.slot) {
                continue;
            }
            if matches!(a.kind, 2 | 5) {
                let dst = a.slot as usize & 15;
                let from = a.slot >> 4;
                let Some(slot) = c.get_mut(dst) else { continue };
                *slot = if a.kind == 5 {
                    // `GhostItemSubmitPacket`.
                    crate::filters::decode(h, &a.stack).and_then(|mut s| s.set_count(1).ok().map(|_| s))
                } else if (0..36).contains(&from) {
                    p.inventory_slots(h)
                        .into_iter()
                        .flatten()
                        .find(|(n, _)| *n == from as u32)
                        .map(|(_, mut s)| {
                            let _ = s.set_count(1);
                            s
                        })
                } else {
                    None
                };
                if dst < 9 {
                    let ik = format!("Inferred{i}");
                    let inferred = matches!(get(&data, &ik), Some(Tag::Byte(1)));
                    if let Some(r) = recipe(h, l, &c[..9]) {
                        c[9] = Some(r.output);
                        data.insert(ik.as_str().into(), Tag::Byte(1));
                    } else if inferred {
                        c[9] = None;
                        data.insert(ik.as_str().into(), Tag::Byte(0));
                    }
                } else if dst == 9 {
                    data.insert(format!("Inferred{i}").as_str().into(), Tag::Byte(0));
                }
            }
            set_cell(&mut data, h, i, &c);
            if Vec::<u8>::try_from(&Tag::Compound(data.clone())).is_ok_and(|b| b.len() <= 32768) {
                let _ = DATA.set(h, key, data);
            }
        }
    }
}
/// `BlueprintItem.assignCompleteRecipe`: слоты 0..9 и результат рецепта `id`.
fn complete_recipe(h: &dyn Host, id: &str) -> Option<[Option<ItemStack>; 10]> {
    let list = h.recipes_of_type("minecraft:crafting");
    let r = list.iter().find(|r| r.id == id)?;
    let mut out: [Option<ItemStack>; 10] = Default::default();
    out[9] = r.results.first().cloned();
    for (cell, json) in cells(&r.json)? {
        *out.get_mut(cell).filter(|_| cell < 9)? = ingredient_filter(h, json);
    }
    Some(out)
}

/// Клетки сетки 3×3 и их ингредиенты: рисунок — по местам, без рисунка — подряд.
fn cells(json: &mod_api::serde_json::Value) -> Option<Vec<(usize, &mod_api::serde_json::Value)>> {
    if let Some(pattern) = json.get("pattern").and_then(|p| p.as_array()) {
        let key = json.get("key")?;
        let mut out = Vec::new();
        for (row, line) in pattern.iter().enumerate() {
            for (col, c) in line.as_str()?.chars().enumerate() {
                if c != ' ' {
                    out.push((row * 3 + col, key.get(c.to_string())?));
                }
            }
        }
        return (pattern.len() <= 3 && out.iter().all(|(i, _)| *i < 9)).then_some(out);
    }
    Some(json.get("ingredients")?.as_array()?.iter().enumerate().collect())
}

/// `convertIngredientToFilter`.
fn ingredient_filter(h: &dyn Host, json: &mod_api::serde_json::Value) -> Option<ItemStack> {
    let Some(list) = json.as_array() else { return value_filter(h, json) };
    match list.len() {
        0 | 19.. => None,
        1 => value_filter(h, &list[0]),
        _ => {
            let items: Vec<_> = list.iter().map(|v| value_filter(h, v)).collect();
            let mut out = crate::sawing::stack_of(h, crate::filters::FILTER, 1)?;
            crate::filters::save_items(h, &mut out, &items);
            Some(out)
        }
    }
}

/// `convertIItemListToFilter`: предмет — он сам, тег — фильтр атрибутов «есть тег».
fn value_filter(h: &dyn Host, json: &mod_api::serde_json::Value) -> Option<ItemStack> {
    let name = json.as_str().or_else(|| json.get("item")?.as_str());
    let tag = name.and_then(|n| n.strip_prefix('#')).or_else(|| json.get("tag")?.as_str());
    match (tag, name) {
        (Some(tag), _) => crate::filters::tag_filter(h, tag),
        (None, Some(id)) => crate::sawing::stack_of(h, id, 1),
        _ => None,
    }
}

// ───────────────────────── JEI ─────────────────────────

/// Окно для JEI (`BlueprintScreen.getExtraAreas`: x + ширина, y + высота − 36, 56×44).
pub fn jei_view(h: &dyn ClientHost, size: [f32; 2], m: [f32; 2]) -> Option<crate::jei::View> {
    if h.mod_screen() != Some(crate::createui::MOD_ID) {
        return None;
    }
    let [x, y] = origin(size);
    let over = |(a, b): (f32, f32)| m[0] >= x + a - 1. && m[0] < x + a + 17. && m[1] >= y + b - 1. && m[1] < y + b + 17.;
    let ghost = ui(|u| {
        let e = u.edit.as_ref()?;
        let i = (0..11).find(|&i| over(xy(i)));
        Some(i.and_then(|i| u.cache.get(&(e.item as u32))?.2.get(e.region as usize)?[i].clone()))
    })?;
    let hover = ghost.or_else(|| {
        let i = (0..36).find(|&i| over(inv_xy(i)))?;
        ui(|u| u.inv.iter().find(|(n, _)| *n == i).map(|(_, s)| s.clone()))
    });
    Some(crate::jei::View {
        kind: "blueprint",
        rect: [x, y, 179., 221.],
        extra: vec![[x + 179., y + 109. - 36., 56., 44.]],
        ghosts: (0..11).map(|i| (i as i32, [x + xy(i).0, y + xy(i).1, 16., 16.])).collect(),
        hover: hover.map(|s| crate::filters::id_of(h, &s)),
        ..Default::default()
    })
}

fn jei_act(kind: u8, slot: i32, stack: Vec<u8>, recipe: String) -> bool {
    ui(|u| {
        let Some(e) = u.edit.clone() else { return false };
        u.q.push(Act { item: e.item, region: e.region, slot, kind, nonce: e.nonce, stack, recipe });
        true
    })
}

pub fn jei_ghost(h: &dyn ClientHost, slot: i32, stack: &ItemStack) -> bool {
    (0..11).contains(&slot) && jei_act(5, slot, crate::filters::encode(h, Some(stack)), String::new())
}

/// `BlueprintTransferHandler`.
pub fn jei_recipe(id: String) {
    jei_act(6, 0, Vec::new(), id);
}

#[derive(Default)]
struct Ui {
    cache: HashMap<u32, (u64, Compound, [Cell; 9])>,
    request: HashSet<u32>,
    open: Option<Open>,
    edit: Option<Open>,
    inv: Vec<(u32, ItemStack)>,
    /// Последнее закрытое окно.
    done: Option<i64>,
    cursor: Option<u32>,
    at: [f32; 2],
    q: Vec<Act>,
    time: u64,
    close: bool,
}
static UI: LazyLock<Mutex<Ui>> = LazyLock::new(Default::default);
fn ui<R>(f: impl FnOnce(&mut Ui) -> R) -> R {
    f(&mut UI.lock().unwrap_or_else(|e| e.into_inner()))
}
pub fn open(m: Open) {
    ui(|u| u.open = Some(m));
}
pub fn clear() {
    PENDING_BREAK
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clear();
    ui(|u| *u = Ui::default());
    Q.lock().unwrap_or_else(|e| e.into_inner()).clear();
    EDIT.lock().unwrap_or_else(|e| e.into_inner()).clear();
}
pub fn closed() {
    ui(|u| {
        if let Some(e) = u.edit.take() {
            u.done = Some(e.nonce);
            u.inv.clear();
            u.q.push(Act {
                kind: 4,
                item: e.item,
                region: e.region,
                slot: 0,
                nonce: e.nonce,
                stack: Vec::new(),
                recipe: String::new(),
            });
            u.cursor = None;
        }
    });
}
pub fn client_input(
    h: &mut dyn ClientHost,
    e: &mod_api::InteractionKeyMappingTriggeredEvent,
) -> bool {
    let kind = match e.key {
        InteractionKey::Use => 0,
        InteractionKey::Attack => 1,
        _ => return false,
    };
    if e.hand != Hand::Main {
        return false;
    }
    let Some(p) = h.local_player() else {
        return false;
    };
    let Some(l) = p.level(h) else { return false };
    let hit = ui(|u| {
        u.cache
            .iter()
            .filter_map(|(&id, (_, c, _))| line(h, l, p, Frame::read(c)?).map(|(d, i)| (d, id, i)))
            .min_by(|a, b| a.0.total_cmp(&b.0))
    });
    if let Some((_, id, region)) = hit {
        if let Some(s) = SERVER.get() {
            let _ = s.send(
                h,
                &Act {
                    item: id as i32,
                    region: region as i32,
                    slot: 0,
                    kind,
                    nonce: 0,
                    stack: Vec::new(),
                    recipe: String::new(),
                },
            );
        }
        return true;
    }
    false
}
pub fn client_tick(h: &mut dyn ClientHost) {
    let (req, op, close, q) = ui(|u| {
        u.time += 1;
        let time = u.time;
        u.cache.retain(|_, (last, _, _)| time - *last <= 40);
        (
            std::mem::take(&mut u.request),
            u.open.take(),
            std::mem::take(&mut u.close),
            std::mem::take(&mut u.q),
        )
    });
    let edit = ui(|u| u.edit.clone()).and_then(|m| u32::try_from(m.item).ok());
    // `containerTick`: чертёж сняли — окно закрывается.
    let close = close || edit.is_some_and(|i| h.entity(i).is_none());
    for i in req.into_iter().chain(edit) {
        if let Ok(Some(c)) = DATA.get_existing(h, Holder::Entity(i)) {
            let pages = std::array::from_fn(|i| cell(&c, h, i));
            ui(|u| {
                u.cache.insert(i, (u.time, c, pages));
            });
        }
    }
    if let Some(m) = op {
        let inv = m.inv.iter().filter_map(|s| Some((u32::try_from(s.slot).ok()?, crate::filters::decode(h, &s.stack)?))).collect();
        let same = ui(|u| u.edit.as_ref().is_some_and(|e| e.nonce == m.nonce));
        // Обновление инвентаря закрытого окна само окно не открывает.
        if same || !ui(|u| u.done == Some(m.nonce)) && h.mod_screen_open(crate::createui::MOD_ID) {
            ui(|u| {
                u.edit = Some(m);
                u.inv = inv;
            });
        }
    }
    if close {
        h.mod_screen_close(crate::createui::MOD_ID);
        closed();
    }
    for a in q {
        if let Some(t) = SERVER.get() {
            let _ = t.send(h, &a);
        }
    }
}
pub fn screen(h: &dyn ClientHost, d: &mut dyn DrawContext, m: [f32; 2]) {
    ui(|u| {
        let Some(e) = &u.edit else { return };
        let [x, y] = d.size();
        let [x, y] = origin([x, y]);
        u.at = [x, y];
        d.sprite(
            "create:gui/curiosities_2",
            [0., 109., 179., 109.],
            [x, y, 179., 109.],
            None,
        );
        d.sprite(
            "create:gui/player_inventory",
            [0., 0., 176., 108.],
            [x, y + 113., 176., 108.],
            None,
        );
        d.text(&tr(h, "container.inventory"), [x + 8., y + 119.], 0xff404040, false);
        let name = h
            .translate("item.create.crafting_blueprint")
            .unwrap_or_else(|| "Crafting Blueprint".into());
        d.text(&name, [x + 15., y + 4.], 0xffffffff, false);
        for i in 0..2 {
            let a = x + 117. + i as f32 * 29.;
            d.sprite(
                "create:gui/widgets",
                [0., 0., 18., 18.],
                [a, y + 85., 18., 18.],
                None,
            );
            d.sprite(
                "create:gui/icons",
                if i == 0 {
                    [16., 0., 16., 16.]
                } else {
                    [0., 16., 16., 16.]
                },
                [a + 1., y + 86., 16., 16.],
                None,
            );
        }
        if let Some((_, _, c)) = u.cache.get(&(e.item as u32)) {
            if let Some(c) = c.get(e.region as usize) {
                for (i, s) in c.iter().enumerate() {
                    if let Some(s) = s {
                        let (a, b) = xy(i);
                        crate::filterui::draw_stack(d, s, [x + a, y + b]);
                    }
                }
            }
        }
        for (i, s) in &u.inv {
            let (a, b) = inv_xy(*i);
            crate::filterui::draw_stack(d, s, [x + a, y + b]);
        }
        if let Some((_, s)) = u.cursor.and_then(|c| u.inv.iter().find(|(j, _)| *j == c)) {
            crate::filterui::draw_stack(d, s, [m[0] - 8., m[1] - 8.]);
            return;
        }
        let over = |(a, b): (f32, f32)| m[0] >= x + a - 1. && m[0] < x + a + 17. && m[1] >= y + b - 1. && m[1] < y + b + 17.;
        if let Some(i) = (0..11).find(|&i| over(xy(i))) {
            let stack = u.cache.get(&(e.item as u32)).and_then(|(_, _, cells)| cells.get(e.region as usize)?[i].clone());
            let mut lines = stack.as_ref().map(|s| crate::filterui::item_tooltip(h, s)).unwrap_or_default();
            lines.extend(slot_lines(i).iter().map(|&(key, gold)| {
                let mut style = mod_api::text::TextStyle::default();
                style.color = Some(if gold { "gold" } else { "gray" }.into());
                mod_api::Text::translate(&format!("create.crafting_blueprint.{key}"), Vec::new()).with_style(style)
            }));
            let _ = d.gui_tooltip(&lines, m);
        } else if let Some((_, s)) = u.inv.iter().find(|(i, _)| over(inv_xy(*i))) {
            let _ = d.gui_tooltip(&crate::filterui::item_tooltip(h, s), m);
        }
    });
}
fn tr(h: &dyn ClientHost, key: &str) -> String {
    h.translate(key).unwrap_or_else(|| key.to_owned())
}
/// `BlueprintScreen.addToTooltip`: строка и золотая ли она. Create всегда зовёт его с
/// `isEmptySlot = true`, поэтому строки одни и те же у пустой и занятой ячейки.
fn slot_lines(i: usize) -> &'static [(&'static str, bool)] {
    match i {
        0..=8 => &[("crafting_slot", true), ("filter_items_viable", false)],
        9 => &[("display_slot", true)],
        _ => &[("secondary_display_slot", true), ("optional", false)],
    }
}
/// `setWindowSize(179, 221)`, `setWindowOffset(1, 0)`.
fn origin(size: [f32; 2]) -> [f32; 2] {
    [((size[0] - 179.) / 2.).floor() + 1., ((size[1] - 221.) / 2.).floor()]
}
fn xy(i: usize) -> (f32, f32) {
    match i {
        0..=8 => (29. + 18. * (i % 3) as f32, 21. + 18. * (i / 3) as f32),
        9 => (123., 40.),
        _ => (135., 57.),
    }
}
fn inv_xy(i: u32) -> (f32, f32) {
    (
        8. + (i % 9) as f32 * 18.,
        if i < 9 {
            189.
        } else {
            131. + (i / 9 - 1) as f32 * 18.
        },
    )
}
pub fn mouse(m: [f32; 2], button: i32) -> bool {
    ui(|u| {
        let Some(e) = u.edit.clone() else {
            return false;
        };
        if !(0..=1).contains(&button) {
            return true;
        }
        let [x, y] = u.at;
        let on = |a: f32, b: f32, w: f32| {
            m[0] >= x + a && m[0] < x + a + w && m[1] >= y + b && m[1] < y + b + w
        };
        if on(146., 85., 18.) {
            u.close = true;
            return true;
        }
        let mut kind = 2;
        let mut slot = 0;
        if on(117., 85., 18.) {
            kind = 3
        } else if let Some(i) = (0..11).find(|&i| {
            let (a, b) = xy(i);
            on(a, b, 16.)
        }) {
            slot = i as i32
                + 16 * if button == 0 {
                    u.cursor.map_or(63, |v| v as i32)
                } else {
                    63
                };
        } else if let Some(i) = (0..36).find(|&i| {
            let (a, b) = inv_xy(i);
            on(a, b, 16.)
        }) {
            u.cursor = Some(i);
            return true;
        } else {
            return true;
        }
        u.q.push(Act {
            item: e.item,
            region: e.region,
            slot,
            kind,
            nonce: e.nonce,
            stack: Vec::new(),
            recipe: String::new(),
        });
        true
    })
}
struct Renderer;
impl mod_api::EntityRenderer for Renderer {
    fn submit(
        &self,
        e: &mod_api::EntityRenderState,
        d: &mut dyn mod_api::BlockEntityDrawContext,
    ) -> Result<(), String> {
        let Some((f, display)) = ui(|u| {
            u.request.insert(e.id);
            let n = u.time;
            let (t, c, g) = u.cache.get_mut(&e.id)?;
            *t = n;
            Some((Frame::read(c)?, g.clone()))
        }) else {
            return Ok(());
        };
        let Some(m) = crate::create::model_ref(MODELS[(f.n - 1) as usize]) else {
            return Ok(());
        };
        d.push();
        f.pose(d);
        let _ = crate::create::terrain(d, m, mod_api::TerrainModelOptions::default());
        for j in 0..f.n {
            for i in 0..f.n {
                let c = &display[(i + j * f.n) as usize];
                if let Some(s) = &c[9] {
                    d.push();
                    d.translate([
                        i as f32 - (f.n - 1) as f32 / 2. + 0.5,
                        0.0625,
                        j as f32 - (f.n - 1) as f32 / 2. + 0.5,
                    ]);
                    d.rotate_about([1., 0., 0.], 90., [0.; 3]);
                    d.scale([0.45; 3]);
                    let _ = d.item(s, mod_api::ItemDisplayContext::Gui, None, 0);
                    d.pop();
                }
            }
        }
        d.pop();
        Ok(())
    }
}
pub fn renderer(e: &mut mod_api::RegisterEntityRenderersEvent<'_>) {
    e.renderers
        .register(ID.into(), std::sync::Arc::new(Renderer));
}
pub fn register(r: &mut dyn Registrar) {
    let k = r.item_key(ID);
    r.item_part(k, Item);
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn window_stands_where_the_original_does() {
        // setWindowOffset(1, 0): окно на пиксель правее середины.
        assert_eq!(origin([658., 346.]), [240., 62.]);
        assert_eq!((slot_lines(0).len(), slot_lines(9).len(), slot_lines(10).len()), (2, 1, 2));
        // Двойник пояса — нижний ряд инвентаря.
        assert_eq!((inv_xy(0), inv_xy(9), inv_xy(35)), ((8., 189.), (8., 131.), (152., 167.)));
    }
    #[test]
    fn frame_uses_each_original_grid_section_and_front_only() {
        let f = Frame {
            anchor: IVec3::new(4, 75, 4),
            normal: IVec3::Z,
            up: IVec3::Y,
            n: 3,
        };
        let c = f.center();
        assert_eq!(f.cells().count(), 9);
        assert_eq!(f.hit(c + DVec3::Z * 4., DVec3::NEG_Z, 4.5).unwrap().1, 4);
        assert_eq!(
            f.hit(c + DVec3::Z * 4. + DVec3::X - DVec3::Y, DVec3::NEG_Z, 4.5)
                .unwrap()
                .1,
            2
        );
        assert!(f.hit(c - DVec3::Z, DVec3::Z, 4.5).is_none());
        assert!(f.hit(c + DVec3::Z * 5., DVec3::NEG_Z, 4.5).is_none());
        assert!(f.overlaps(Frame {
            anchor: f.anchor + IVec3::X * 2,
            ..f
        }));
        assert!(!f.overlaps(Frame {
            anchor: f.anchor + IVec3::X * 3,
            ..f
        }));
        assert!(Frame::read(&f.write()).is_some());
    }
}
