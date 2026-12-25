//! Create (MIT) — MountedStorageManager.attachExternal and MovementBehaviour.collectOrDropItem.
//! Механический каток Create (MIT). RollerBlock, AttachedActorBlock, RollerBlockItem,
//! PoleHelper, RollerBlockEntity (RollingMode, RollerValueBox), RollerRenderer,
//! RollerMovementBehaviour, FilteringBehaviour, ValueSettingsBehaviour, AllBlocks,
//! SharedProperties, AllPartialModels, AllSoundEvents, CKinetics, CEquipment.
//! ValueSettingsScreen, AllGuiTextures, AllIcons и ValueBox.IconValueBox.
//! Движение и трещины — actors.rs; рельсовый профиль — railway/roller_profile.rs.

use crate::cfg;
use super::*;
use kinetics::{block_of, prop};
use mod_api::{BlockShapeKind, Compound, InteractionResult, ItemPart, ItemStack, RandomSource, Tag};
use transport::{facing_vec, state_at};

pub(crate) const ID: &str = "create:mechanical_roller";
pub(crate) const BASE: &str = "create:block/mechanical_roller/block";
pub(crate) const FRAME: &str = "create:block/mechanical_roller/frame";
// В OBJ есть ещё два служебных объёма до 76 блоков. Наследник прячет их и оставляет Wheel.003.
pub(crate) const WHEEL: &str = "create:block/mechanical_roller/drum";
pub(crate) const KEY: &str = "PbRoller";

pub(crate) const MODES: bearing::ModeSet = bearing::ModeSet {
    title: "contraptions.roller_mode",
    prop: "ScrollValue",
    values: &[
        ("tunnel_pave", "contraptions.roller_mode.tunnel_pave"),
        ("straight_fill", "contraptions.roller_mode.straight_fill"),
        ("wide_fill", "contraptions.roller_mode.wide_fill"),
    ],
    icons: &[[9, 4], [10, 4], [11, 4]],
};

#[derive(Default)]
pub(crate) struct Settings {
    pub mode: usize,
    pub filter: Option<ItemStack>,
}

pub(crate) fn update_tag(nbt: &Compound) -> Option<Compound> {
    let mut out = Compound::new();
    out.insert(KEY.into(), nbt.get(&KEY.into())?.clone());
    Some(out)
}

fn read(host: &dyn Host, nbt: &Compound) -> Settings {
    let Some(Tag::Compound(data)) = nbt.get(&KEY.into()) else {
        return Settings::default();
    };
    let mode = match data.get(&"ScrollValue".into()) {
        Some(Tag::Int(x)) if (0..=2).contains(x) => *x as usize,
        _ => 0,
    };
    Settings {
        mode,
        filter: filters::slot_load(host, data, "Filter"),
    }
}

pub(crate) fn settings(host: &dyn Host, level: LevelRef, pos: IVec3) -> Option<Settings> {
    Some(read(host, &host.block_entity(level, pos.to_array())?.data(host)?))
}

// Поворачиваем направления по часовой стрелке в координатах мира.
fn side(f: IVec3) -> IVec3 {
    IVec3::new(-f.z, 0, f.x)
}

fn share(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, s: &str, settings: Settings) {
    let Some(f) = facing_vec(s) else { return };
    let mut c = Compound::new();
    c.insert("ScrollValue".into(), Tag::Int(settings.mode as i32));
    filters::slot_save(host, &mut c, "Filter", settings.filter.as_ref());
    let mut data = Compound::new();
    data.insert(KEY.into(), Tag::Compound(c));
    let mut write = |at: IVec3| {
        if state_at(host, level, at) != s {
            return false;
        }
        let Some(be) = host.block_entity(level, at.to_array()) else { return false };
        if be.merge_data(host, data.clone()).is_err() {
            return false;
        }
        host.block_entity_sync(at.to_array());
        true
    };
    write(pos);
    for d in [side(f), -side(f)] {
        for i in 1..100 {
            if !write(pos + d * i) {
                break;
            }
        }
    }
}

fn placed(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, s: &str) {
    let Some(f) = facing_vec(s) else { return };
    for d in [side(f), -side(f)] {
        if state_at(host, level, pos + d) == s
            && let Some(v) = settings(host, level, pos + d)
        {
            share(host, level, pos, s, v);
            break;
        }
    }
}

pub(crate) fn takes(held: &str) -> bool {
    held == ID
}

pub(crate) fn register(r: &mut dyn Registrar) {
    let item = r.item_key(ID);
    r.item_part(item, RollerItem);
}

pub(crate) fn extension(host: &dyn Host, level: LevelRef, living: mod_api::LivingRef, p: IVec3, f: IVec3, hit: DVec3) -> Option<IVec3> {
    let mut dir = side(f);
    if dir.as_dvec3().dot(hit - p.as_dvec3() - 0.5) < 0.0 {
        dir = -dir;
    }
    let range = if crate::extendo::single_range(host, living) { 16 } else { 12 };
    for d in [dir, -dir] {
        for i in 1..=range {
            let q = p + d * i;
            let Some(bs) = level.block_state(host, q.to_array()) else { break };
            let s = host.block_state_string(bs).unwrap_or_default();
            if block_of(&s) == ID && facing_vec(&s).is_some_and(|g| f.abs() == g.abs()) {
                continue;
            }
            if host.block_states().replaceable(bs) == Some(true) {
                return Some(q);
            }
            break;
        }
    }
    None
}

struct RollerItem;

#[mod_api::horizon_part]
impl ItemPart for RollerItem {
    fn use_on(&self, host: mod_api::HostSide, e: &mut mod_api::UseOnEvent<'_>) -> Option<InteractionResult> {
        let mod_api::HostSide::Server(host) = host else {
            return Some(InteractionResult::Success);
        };
        if !takes(&e.stack.item().id(host)) {
            return None;
        }
        let p = host.player(e.player)?;
        if !p.may_build(host).unwrap_or(false) {
            return Some(InteractionResult::Fail);
        }
        let level = p.entity().level(host)?;
        let pos = IVec3::from_array(e.pos);
        let clicked = level.block_state(host, e.pos)?;
        let s = host.block_state_string(clicked)?;
        let (q, f) = if block_of(&s) == ID && !p.entity().is_shift_key_down(host).unwrap_or(false) {
            let f = facing_vec(&s)?;
            let Some(q) = extension(host, level, mod_api::LivingRef::new(p.entity()), pos, f, v3(e.hit.point)) else {
                return Some(InteractionResult::Success);
            };
            (q, f)
        } else {
            let mut q = if host.block_states().replaceable(clicked) == Some(true) {
                pos
            } else {
                pos + IVec3::from_array(e.face)
            };
            // RollerBlockItem.place поднимает место установки на один блок над полной гранью.
            if level.block_face_sturdy(host, (q - IVec3::Y).to_array(), mod_api::BlockFace::Up, mod_api::SupportType::Full) == Some(true) {
                q += IVec3::Y;
            }
            let [yaw, _] = p.entity().rotation(host)?;
            (q, -mech::nearest_dir(mech::look_vec(yaw, 0.)))
        };
        let Some(old) = level.block_state(host, q.to_array()) else {
            return Some(InteractionResult::Fail);
        };
        if host.block_states().replaceable(old) != Some(true) {
            return Some(InteractionResult::Fail);
        }
        let water = block_of(&host.block_state_string(old)?) == "minecraft:water";
        let (a, sg) = kinetics::axis_sign(f);
        let state = format!("{ID}[facing={},waterlogged={water}]", mech::facing_name(a, sg));
        let bs = host.block_state_id(&state)?;
        if p.place_block(host, level, q.to_array(), bs, true).is_err() {
            return Some(InteractionResult::Fail);
        }
        let state = state_at(host, level, q);
        placed(host, level, q, &state);
        if !p.is_creative(host).unwrap_or(false) {
            let _ = mod_api::LivingRef::new(p.entity()).set_hand_item(host, e.hand, e.stack.clone().shrink(1));
        }
        let _ = level.play_sound(
            host,
            "minecraft:block.stone.place",
            arr(q.as_dvec3() + 0.5),
            mod_api::SoundSource::Blocks,
            1.,
            0.8,
        );
        Some(InteractionResult::Success)
    }
}

/// RollerValueBox. Оба окошка повёрнуты верхом к передней части катка.
fn slot(f: IVec3, filter: bool) -> DVec3 {
    DVec3::new(0.5, 15.5 / 16., 0.5) + (side(f).as_dvec3() * (if filter { 3. } else { -3. }) - f.as_dvec3() * 3.) / 16.
}

pub(crate) fn hit(s: &str, p: IVec3, point: [f64; 3]) -> Option<(bool, [f64; 3])> {
    let f = facing_vec(s)?;
    for filter in [true, false] {
        let center = p.as_dvec3() + slot(f, filter);
        let d = v3(point).distance(center);
        // Мимо окошек показан только режим: материал рисует `render`.
        if d < 0.5 / 3. || !filter && createui::near(d, 0.5 / 3.) {
            return Some((filter, center.to_array()));
        }
    }
    None
}

pub(crate) fn render(host: &dyn ClientHost, draw: &mut dyn mod_api::BlockEntityDrawContext, nbt: &Compound, s: &str, pos: IVec3) {
    let Some(f) = facing_vec(s) else { return };
    let yaw = transport::horizontal_angle(f);
    draw.still();
    create::draw_model(draw, FRAME, &[(1, yaw + 180.)], None);
    // Центр модели после translate(0, -.5, .5) и поворота на 90° по Y.
    draw.push();
    draw.translate((f.as_vec3() * (9. / 16.)).to_array());
    draw.translate([0., -0.75, 0.]);
    create::draw_model(draw, WHEEL, &[(1, yaw + 90.)], None);
    draw.pop();
    let v = read(host, nbt);
    createui::submit_box(draw, pos);
    if let Some(stack) = v.filter.filter(|_| createui::filter_near(host, pos.to_array())) {
        let id = stack.item().id(host);
        let block = beltinv::item_is_3d(host, &id, stack.item());
        draw.push();
        draw.translate(slot(f, true).as_vec3().to_array());
        draw.rotate_about([0., 1., 0.], yaw + 180., [0.; 3]);
        draw.rotate_about([1., 0., 0.], 90., [0.; 3]);
        draw.scale([0.5 * ((if block { 1. } else { 0.5 }) + 1. / 64.); 3]);
        draw.translate([0., 0., (if block { 0. } else { -0.15 }) + transport::custom_z_offset(&id)]);
        draw.item(&stack, mod_api::ItemDisplayContext::Fixed, None, 0);
        draw.pop();
    }
}

fn full_bounds(boxes: &[[f64; 6]]) -> bool {
    (0..3).all(|i| boxes.iter().map(|b| b[i]).fold(f64::INFINITY, f64::min) == 0. && boxes.iter().map(|b| b[i + 3]).fold(f64::NEG_INFINITY, f64::max) == 1.)
}

fn material(host: &dyn Host, level: LevelRef, p: IVec3, item: &ItemStack) -> Option<BlockState> {
    let mut b = host.block_state_default(host.item_block(item.item())?)?;
    let state = host.block_state_string(b)?;
    if is_air(block_of(&state)) || block_of(&state).ends_with("_stairs") || host.block_states().has_block_entity(b)? {
        return None;
    }
    if block_of(&state).ends_with("_slab") && prop(&state, "type").is_some() {
        b = host.block_state_id(&plotsrv::with_prop(&state, "type", "double"))?;
    }
    (full_bounds(&level.block_shape(host, b, p.to_array(), BlockShapeKind::Outline)?)
        && !level.block_shape(host, b, p.to_array(), BlockShapeKind::Collision)?.is_empty())
    .then_some(b)
}

pub(crate) fn put_filter(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, f: Option<ItemStack>) -> bool {
    let s = state_at(host, level, pos);
    let Some(mut v) = settings(host, level, pos) else { return false };
    if f.as_ref().is_some_and(|f| material(host, level, pos, f).is_none()) {
        return false;
    }
    v.filter = f;
    share(host, level, pos, &s, v);
    true
}

pub(crate) fn configure(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, player: mod_api::PlayerRef, mode: Option<i32>) {
    let s = state_at(host, level, pos);
    if block_of(&s) != ID || !player.may_build(host).unwrap_or(false) {
        return;
    }
    let Some(mut v) = settings(host, level, pos) else { return };
    let at = arr(pos.as_dvec3() + 0.5);
    let source = mod_api::SoundSource::Blocks;
    if let Some(mode) = mode {
        if !(0..=2).contains(&mode) || mode as usize == v.mode {
            return;
        }
        v.mode = mode as usize;
        let _ = level.play_sound(host, "minecraft:block.note_block.iron_xylophone", at, source, 0.03, 1.125);
    } else {
        if player.entity().is_shift_key_down(host).unwrap_or(false) {
            return;
        }
        let held = mod_api::LivingRef::new(player.entity())
            .hand_item(host, mod_api::Hand::Main)
            .filter(|s| s.count() > 0 && s.item().id(host) != "minecraft:air");
        if let Some(stack) = &held {
            if matches!(stack.item().id(host).as_str(), "create:wrench" | "create:mechanical_arm") {
                return;
            }
            if material(host, level, pos, stack).is_none() {
                let _ = player.action_bar(host, mod_api::Text::translate("create.logistics.filter.invalid_item", Vec::new()));
                let _ = level.play_sound(host, "minecraft:block.note_block.bass", at, mod_api::SoundSource::Players, 1., 0.5);
                return;
            }
        }
        v.filter = held;
    }
    share(host, level, pos, &s, v);
    let _ = level.play_sound(
        host,
        "minecraft:entity.item_frame.add_item",
        at,
        source,
        0.25,
        if mode.is_some() { 2. } else { 0.1 },
    );
}

/// Материал, двойная плита (если в фильтре плита), связанная с блоком полуплита.
struct Material {
    filter: ItemStack,
    state: BlockState,
    slab: Option<BlockState>,
    falling: bool,
}

fn slab_names(id: &str) -> impl Iterator<Item = String> + '_ {
    [Some(id), id.strip_suffix('s'), id.strip_suffix("_planks")]
        .into_iter()
        .flatten()
        .map(|s| format!("{s}_slab"))
}

pub(crate) struct Paver<'a> {
    level: LevelRef,
    cells: &'a [IVec3],
    carts: &'a [u128],
    mode: usize,
    material: Option<Material>,
    rail: Option<crate::railway::roller_profile::Profile>,
}

impl<'a> Paver<'a> {
    pub fn new(host: &dyn Host, level: LevelRef, pos: IVec3, cells: &'a [IVec3],carts:&'a [u128]) -> Self {
        let v = settings(host, level, pos).unwrap_or_default();
        let material = v.filter.and_then(|filter| {
            let state = material(host, level, pos, &filter)?;
            let s = host.block_state_string(state)?;
            let slab = if prop(&s, "type") == Some("double") {
                host.block_state_id(&crate::plotsrv::with_prop(&s, "type", "bottom"))
            } else {
                slab_names(block_of(&s)).find_map(|id| host.block_key(&id).and_then(|b| host.block_state_default(b)))
            };
            Some(Material {
                filter,
                state,
                slab,
                falling: actors::is_falling(&s),
            })
        });
        Self {
            level,
            cells,
            carts,
            mode: v.mode,
            material,
            rail: None,
        }
    }

    pub(crate) fn on_train(mut self, rail: Option<crate::railway::roller_profile::Profile>) -> Self {
        self.rail = rail;
        self
    }

    fn extract(&self, host: &mut dyn ServerHost, mat: &Material, simulate: bool) -> Option<ItemStack> {
        let test = |h: &dyn ServerHost, s: &ItemStack| filters::test(h, self.level, Some(&mat.filter), s);
        self.cells.iter().find_map(|&c| {
            if simulate {
                transport::extract_peek(host, self.level, c, None, &test)
            } else {
                transport::extract_at(host, self.level, c, None, 1, &test)
            }
        }).or_else(||transport::extract_cart_item(host,self.level,self.carts,simulate,&test))
    }

    pub fn targets(&self, host: &mut dyn ServerHost, pos: IVec3) -> Vec<(IVec3, f32)> {
        if self.mode != 0 {
            return Vec::new();
        }
        let pave = self.material.as_ref().is_some_and(|mat| self.extract(host, mat, true).is_some());
        let fallback = [(pos, false)];
        let profile = self.rail.as_deref().unwrap_or(&fallback);
        let mut start = if pave { 0 } else { 1 };
        let mut visited = HashSet::new();
        let mut targets = Vec::new();
        for &(base, half) in profile {
            // A half-height profile has one extra clearance block. With no
            // stock, the original leaves an existing bottom slab above it.
            if start == 1 && half
                && prop(&state_at(host, self.level, base + IVec3::Y), "type") == Some("bottom")
            {
                start = 2;
            }
            for i in start..=if half { 3 } else { 2 } {
                let q = base + IVec3::Y * i;
                let Some(b) = self.level.block_state(host, q.to_array()) else { continue };
                if self.material.as_ref().is_some_and(|m| i == 0 && b.block() == m.state.block()
                    || i == 1 && m.slab.is_some_and(|s| s.block() == b.block()))
                {
                    continue;
                }
                let Some(state) = host.block_state_string(b) else { continue };
                if let Some(h) = actors::breakable(host, b, &state)
                    && can_break(host, self.level, q, b) && visited.insert(q)
                {
                    targets.push((q,h));
                }
            }
        }
        targets
    }

    fn try_fill(&self, host: &mut dyn ServerHost, q: IVec3, m: &Material, placed: BlockState) -> Result<bool, ()> {
        if !self.level.is_loaded(host, q.to_array()) {
            return Err(());
        }
        let b = self.level.block_state(host, q.to_array()).ok_or(())?;
        if b.block() == placed.block() {
            return Ok(false);
        }
        if host.block_in_tag(b.block(), "create:tracks") == Some(true) || b.block().id(host) == crate::railway::ID {
            return Err(());
        }
        if !host.block_in_tag(b.block(), "minecraft:leaves").unwrap_or(false)
            && !host.block_states().replaceable(b).unwrap_or(false)
            && (portal(host, b)
                || !self
                    .level
                    .block_shape(host, b, q.to_array(), BlockShapeKind::Collision)
                    .is_some_and(|s| s.is_empty()))
        {
            return Err(());
        }
        let item = self.extract(host, m, false).ok_or(())?;
        if !matches!(
            self.level
                .set_block(host, q.to_array(), placed, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS),
            Ok(true)
        ) {
            transport::store_with_carts(host, self.level, self.cells,self.carts, q.as_dvec3() + 0.5, vec![item]);
            return Err(());
        }
        Ok(true)
    }

    /// При успехе машина останавливается на два тика и повторяет посещение столбца.
    pub fn fill(&self, host: &mut dyn ServerHost, pos: IVec3) -> bool {
        let Some(m) = &self.material else { return false };
        let fallback = [(pos, false)];
        fill_layers(self.mode, m.falling, self.rail.as_deref().unwrap_or(&fallback), |q, half| {
            if half && let Some(slab) = m.slab {
                let _ = self.try_fill(host, q + IVec3::Y, m, slab);
            }
            self.try_fill(host, q, m, m.state)
        })
    }
}

fn fill_layers(mode: usize, falling: bool, profile: &[(IVec3, bool)], mut fill: impl FnMut(IVec3, bool) -> Result<bool, ()>) -> bool {
    if profile.is_empty() { return false; }
    for depth in 0..=cfg::ROLLER_FILL_DEPTH.get() {
        let radius = if mode == 2 { (depth + 1) / 2 } else { 0 };
        let mut layer = std::collections::BTreeMap::<[i32;3], bool>::new();
        for &(base, half) in profile {
            for dx in -radius..=radius {
                let width = radius - dx.abs();
                for dz in -width..=width {
                    let q = (base + IVec3::new(dx, -depth, dz)).to_array();
                    *layer.entry(q).or_default() |= half && depth == 0;
                }
            }
        }
        let mut blocked = true;
        let mut placed = false;
        for (q, half) in layer {
            if let Ok(changed) = fill(IVec3::from_array(q), half) {
                blocked = false;
                placed |= changed;
            }
        }
        if placed && !falling {
            return true;
        }
        if mode == 0 || blocked && depth > 0 {
            break;
        }
    }
    false
}

fn portal(host: &dyn Host, b: BlockState) -> bool {
    host.block_in_tag(b.block(), "minecraft:portals").unwrap_or(false)
}

pub(crate) fn can_break(host: &dyn Host, level: LevelRef, p: IVec3, b: BlockState) -> bool {
    b.block().id(host) != crate::railway::ID
        && !host.block_in_tag(b.block(), "create:tracks").unwrap_or(false)
        && level
            .block_shape(host, b, p.to_array(), BlockShapeKind::Collision)
            .is_some_and(|x| !x.is_empty())
        && !contraption::DIRS
            .iter()
            .any(|&d| level.block_state(host, (p + d).to_array()).is_some_and(|b| portal(host, b)))
}

pub(crate) fn destroy(host: &mut dyn ServerHost, level: LevelRef, p: IVec3, cells: &[IVec3],carts:&[u128]) {
    let Some(b) = level.block_state(host, p.to_array()) else { return };
    let no_harvest = ["minecraft:needs_stone_tool", "minecraft:needs_iron_tool", "minecraft:needs_diamond_tool"]
        .iter()
        .any(|tag| host.block_in_tag(b.block(), tag).unwrap_or(false));
    if let Ok(Some(mut drops)) = level.destroy_block(host, p.to_array(), true, None, true)
        && !no_harvest
    {
        drops.retain(|_| level.with_random(host, |r| !r.next_boolean()).unwrap_or(false));
        transport::store_with_carts(host, level, cells,carts, p.as_dvec3() + 0.5, drops);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn top_slots_rotate_and_do_not_overlap() {
        for (name, f) in [("north", IVec3::NEG_Z), ("east", IVec3::X), ("south", IVec3::Z), ("west", IVec3::NEG_X)] {
            let s = format!("{ID}[facing={name},waterlogged=false]");
            let p = IVec3::new(13, 78, -22);
            for filter in [true, false] {
                let mut at = p.as_dvec3() + slot(f, filter);
                at.y = p.y as f64 + 1.;
                assert_eq!(hit(&s, p, at.to_array()).unwrap().0, filter);
            }
            assert!(hit(&s, p, (p.as_dvec3() + DVec3::new(0.5, 1., 0.5)).to_array()).is_none());
        }
    }

    #[test]
    fn full_outline_and_slab_variants() {
        assert!(!full_bounds(&[]));
        assert!(!full_bounds(&[[0., 0., 0., 1., 0.5, 1.]]));
        assert!(full_bounds(&[[0., 0., 0., 1., 0.5, 1.], [0., 0.5, 0., 1., 1., 1.]]));
        assert_eq!(slab_names("minecraft:oak_planks").last().unwrap(), "minecraft:oak_slab");
        assert_eq!(slab_names("minecraft:stone_bricks").last().unwrap(), "minecraft:stone_brick_slab");
    }

    #[test]
    fn fill_stops_after_success_or_blocked_layer() {
        for mode in 0..=2 {
            let mut cells = Vec::new();
            let wait = fill_layers(mode, false, &[(IVec3::ZERO, false)], |q, _| {
                cells.push(q);
                if q.y == 0 { Err(()) } else { Ok(true) }
            });
            assert_eq!(wait, mode != 0);
            assert_eq!(cells.len(), [1, 2, 6][mode]);
        }
        let mut visited = Vec::new();
        assert!(!fill_layers(1, false, &[(IVec3::ZERO, false)], |q, _| {
            visited.push(q.y);
            if q.y == -2 { Err(()) } else { Ok(false) }
        }));
        assert_eq!(visited, vec![0, -1, -2]);
    }

    #[test]
    fn mixed_height_profile_keeps_top_slab_and_deduplicates_wide_fill() {
        let mut seen = Vec::new();
        let anchors = [(IVec3::ZERO, true), (IVec3::X, false)];
        assert!(fill_layers(2, false, &anchors, |p, slab| {
            seen.push((p,slab));
            if p.y == 0 { Ok(false) } else { Ok(true) }
        }));
        assert_eq!(&seen[..2], &anchors);
        assert_eq!(seen.len(), 10);
        assert!(seen[2..].iter().all(|(p,half)|p.y == -1 && !half));
        assert!(!fill_layers(0, false, &[], |_,_| panic!("no substitute world cell")));
    }

    #[test]
    fn falling_material_fills_through_twelve_without_wait() {
        let mut layers = [0; 13];
        assert!(!fill_layers(2, true, &[(IVec3::ZERO, false)], |q, _| {
            layers[(-q.y) as usize] += 1;
            Ok(true)
        }));
        assert_eq!(layers, [1, 5, 5, 13, 13, 25, 25, 41, 41, 61, 61, 85, 85]);
    }
}
