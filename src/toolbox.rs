//! Create 6.0.10 (MIT): ToolboxBlock, ToolboxInventory, ToolboxMenu, ToolboxScreen,
//! ToolboxBlockEntity, ToolboxRenderer and ToolboxDisposeAllPacket. Native storage (8 × 4).
use super::*;
use mod_api::HostTransaction;
use mod_api::item::menu::MenuContainer;
use mod_api::{
    BlockEntityPart, BlockEntityRef, BlockPart, BlockUpdateFlags, Compound, InteractionResult,
    ItemStack, MenuPart, Tag,
};
pub const INV: &str = "create:toolbox_inventory";
pub const UUID: &str = "create:toolbox_uuid";
const PICK: &str = "PbToolboxPick";
pub(crate) const COUNT: &str = "PbToolboxCounts";
const MENU: &str = "create:toolbox";
const F: &str = "PbToolboxFilters";
pub(crate) const U: &str = "PbToolboxId";
pub(crate) const NAME: &str = "PbToolboxName";
const OPEN: &str = "PbToolboxOpen";
const VIEW_TARGET: &str = "PbToolboxTarget";
const DRAWER: &str = "PbToolboxDrawer";
const SLOT: [[f32; 2]; 8] = [
    [79., 37.],
    [112., 31.],
    [145., 37.],
    [151., 70.],
    [145., 103.],
    [112., 109.],
    [79., 103.],
    [73., 70.],
];
pub(crate) fn get<'a>(c: &'a Compound, k: &str) -> Option<&'a Tag> {
    c.get(&k.into())
}
pub(crate) fn color(id: &str) -> Option<&str> {
    id.strip_prefix("create:")?
        .strip_suffix("_toolbox")
        .filter(|n| frogport::COLORS.contains(n))
}
pub fn takes(s: &str, sh: bool) -> bool {
    !sh && color(kinetics::block_of(s)).is_some()
}
fn stack_tag(h: &dyn Host, s: &ItemStack) -> Option<Tag> {
    s.to_nbt(h).map(Tag::Compound)
}
fn stack(h: &dyn Host, t: Option<&Tag>) -> Option<ItemStack> {
    if let Some(Tag::Compound(c)) = t {
        ItemStack::from_nbt(h, c)
    } else {
        None
    }
}
fn one(s: &ItemStack) -> ItemStack {
    let mut s = s.clone();
    let _ = s.set_count(1);
    s
}
fn fkey(i: usize) -> String {
    format!("C{i}")
}
pub(crate) fn pick_hint(h:&dyn Host, n:&Compound, i:usize)->Option<ItemStack> {
    stack(h,get(n,PICK)?.get(&fkey(i)))
}
pub(crate) fn ghost(h: &dyn Host, c: &Compound, i: usize) -> Option<ItemStack> {
    stack(h, get(c, F)?.get(&fkey(i)))
}
pub(crate) fn accepted(h: &dyn Host, s: &ItemStack) -> bool {
    let id = s.item().id(h);
    color(&id).is_none() && !id.ends_with("shulker_box") && !package::is_package(h, s)
}
pub(crate) fn share(h: &dyn Host, a: &ItemStack, b: &ItemStack) -> bool {
    a.is_stackable_with(b)
        || (a.same_item(b)
            && (a.item().id(h) == "create:belt_connector"
                || (filters::damage_of(h, a).is_some()
                    && filters::damage_of(h, b).is_some()
                    && filters::max_stack(h, a) == 1
                    && filters::max_stack(h, b) == 1)))
}
pub(crate) fn max_of(h: &dyn Host, s: &ItemStack) -> u32 { filters::max_stack(h,s) }
// Compact without ever replacing components of non-identical stacks (including damaged tools).
pub(crate) fn settle(slots: &mut [Option<ItemStack>], mut max: impl FnMut(&ItemStack) -> u32) -> bool {
    let mut changed = false;
    for i in 0..slots.len() {
        for j in i + 1..slots.len() {
            let Some(b) = slots[j].as_ref() else { continue };
            if let Some(a) = slots[i].as_ref() {
                if !a.is_stackable_with(b) {
                    continue;
                }
                let n = b.count().min(max(a).saturating_sub(a.count()));
                if n == 0 {
                    continue;
                }
                if slots[i].as_mut().unwrap().grow(n).is_err() {
                    continue;
                }
                slots[j] = slots[j].take().and_then(|s| s.shrink(n));
            } else {
                slots[i] = slots[j].take();
            }
            changed = true;
        }
    }
    changed
}
fn pack(h: &dyn Host, l: LevelRef, pos: [i32; 3], id: &str) -> Option<ItemStack> {
    let be = h.block_entity(l, pos)?;
    let data = be.data(h)?;
    let slots = (0..32)
        .map(|i| be.item_slot(h, i).ok())
        .collect::<Option<Vec<_>>>()?;
    encode(h, id, &data, &slots)
}
fn encode(
    h: &dyn Host,
    id: &str,
    data: &Compound,
    input: &[Option<ItemStack>],
) -> Option<ItemStack> {
    if input.len() != 32 {
        return None;
    }
    let mut items = Compound::new();
    let mut filters = vec![];
    for (i, opt) in input.iter().enumerate() {
        if let Some(s) = opt {
            items.insert(i.to_string().as_str().into(), stack_tag(h, s)?);
        }
    }
    for i in 0..8 {
        filters.push(
            ghost(h, &data, i)
                .and_then(|s| stack_tag(h, &s))
                .unwrap_or_else(|| Tag::Compound(Compound::new())),
        )
    }
    let mut slots = Compound::new();
    slots.insert("items".into(), Tag::Compound(items));
    slots.insert("size".into(), Tag::Int(32));
    let mut contents = Compound::new();
    contents.insert("items".into(), Tag::Compound(slots));
    contents.insert("filters".into(), Tag::List(filters.into()));
    let mut s = sawing::stack_of(h, id, 1)?;
    let mut patch = Compound::new();
    patch.insert(INV.into(), Tag::Compound(contents));
    if let Some(v) = get(data, U) {
        patch.insert(UUID.into(), v.clone());
    }
    if let Some(v) = get(data, NAME) {
        patch.insert("minecraft:custom_name".into(), v.clone());
    }
    s.apply_components(&patch).ok()?;
    Some(s)
}
fn decode(h: &dyn Host, s: &ItemStack) -> Option<(Compound, Vec<(u32, ItemStack)>)> {
    let inv = package::own(s, INV);
    let mut set = vec![];
    if let Some(inv) = &inv {
        if !matches!(
            inv.get("items").and_then(|v| v.get("size")),
            Some(Tag::Int(0..=32))
        ) {
            return None;
        }

        let Some(Tag::Compound(m)) = inv.get("items").and_then(|v| v.get("items")) else {
            return None;
        };
        for (k, v) in m.iter() {
            let Some(i) = k.to_string_lossy().parse::<u32>().ok().filter(|i| *i < 32) else {
                return None;
            };
            let Some(b) = stack(h, Some(v)) else {
                return None;
            };
            if !accepted(h, &b) || b.count() > filters::max_stack(h, &b) {
                return None;
            }
            set.push((i, b));
        }
    }
    let mut f = Compound::new();
    if let Some(Tag::List(fs)) = inv.as_ref().and_then(|t| t.get("filters")) {
        for (i, t) in fs.iter().take(8).enumerate() {
            if stack(h, Some(t)).is_some() {
                f.insert(fkey(i).as_str().into(), t.clone());
            }
        }
    }
    let mut c = Compound::new();
    c.insert(F.into(), Tag::Compound(f));
    c.insert(
        U.into(),
        package::own(s, UUID).unwrap_or_else(|| stocklink::uuid_tag(stocklink::random_uuid())),
    );
    if let Some(n) = package::own(s, "minecraft:custom_name") {
        c.insert(NAME.into(), n);
    }
    Some((c, set))
}
fn unpack(h: &mut dyn ServerHost, be: BlockEntityRef, s: &ItemStack) -> bool {
    let Some((c, set)) = decode(h, s) else {
        return false;
    };
    h.transaction(|h, tx| {
        be.merge_data(h, c.clone()).map_err(|_| ())?;
        let got = be.data(h).ok_or(())?;
        if !c.iter().all(|(k, v)| got.get(k) == Some(v)) {
            return Err(());
        }

        for (i, b) in set {
            be.set_item_slot(h, tx, i, Some(b.clone()))
                .map_err(|_| ())?;
            if be.item_slot(h, i).ok().flatten() != Some(b) {
                return Err(());
            }
        }
        Ok::<_, ()>(true)
    })
    .unwrap_or(false)
}
fn flags() -> BlockUpdateFlags {
    BlockUpdateFlags::CLIENTS
        | BlockUpdateFlags::NEIGHBORS
        | BlockUpdateFlags::SKIP_BLOCK_ENTITY_SIDE_EFFECTS
}
fn remove(h: &mut dyn ServerHost, l: LevelRef, pos: [i32; 3], state: &str) -> bool {
    let id = if state.contains("waterlogged=true") {
        "minecraft:water"
    } else {
        "minecraft:air"
    };
    h.block_state_id(id)
        .is_some_and(|s| l.set_block(h, pos, s, flags()) == Ok(true))
}
pub fn attack(h: &mut dyn ServerHost, e: &mod_api::LeftClickBlockEvent) -> bool {
    let Some(s) = h.block_state_string(e.state) else {
        return false;
    };
    let id = kinetics::block_of(&s);
    if color(id).is_none() {
        return false;
    }
    let Some(p) = h.players().acting_player() else {
        return true;
    };
    if p.is_fake(h) == Some(true) {
        return false;
    }
    let Some(l) = p.level(h) else { return true };
    toolbelt::forget_box_links(h,l,e.pos);
    let Some(b) = pack(h, l, e.pos, id) else {
        return true;
    };
    if remove(h, l, e.pos, &s) && p.give_stack(h, b.clone()).is_err() {
        let [x, y, z] = e.pos;
        let _ = l.spawn_item(h, x as f64 + 0.5, y as f64 + 0.5, z as f64 + 0.5, b, 10);
    }
    true
}
struct Part;
// A nil slot write is a no-op on a short vector. The pinned SDK silently grows it to
// the declared capacity on a real slot write, and clearing the slot retains that length.
// Both operations are journaled together, invisible to menus and automation; any refusal
// aborts the whole transaction and opening is refused. A nonempty final slot is proof of size.
fn pad_tail<T: Clone>(
    old: Option<T>,
    temporary: T,
    mut put: impl FnMut(Option<T>) -> bool,
) -> bool {
    old.is_some() || (put(Some(temporary)) && put(None))
}
fn ensure_menu_storage(h: &mut dyn ServerHost, be: BlockEntityRef) -> bool {
    let Ok(old) = be.item_slot(h, 31) else {
        return false;
    };
    if old.is_some() {
        return true;
    }
    let Some(temp) = sawing::stack_of(h, "minecraft:stone", 1) else {
        return false;
    };
    h.transaction(|h, tx| {
        if !pad_tail(old, temp, |next| {
            matches!(be.set_item_slot(h, tx, 31, next), Ok(true))
        }) || be.item_slot(h, 31).ok() != Some(None)
        {
            return Err(());
        }
        Ok(true)
    })
    .unwrap_or(false)
}
fn click(h: &mut dyn ServerHost, c: &mod_api::BlockClick<'_>) -> Option<InteractionResult> {
    let p = h.player(c.player)?;
    let l = p.level(h)?;
    let st = transport::state_at(h, l, IVec3::from_array(c.pos));
    let id = kinetics::block_of(&st);
    if !takes(&st, p.entity().is_shift_key_down(h) == Some(true)) {
        return None;
    }
    if let Some(d) = c
        .stack
        .map(|s| s.item().id(h).to_string())
        .as_deref()
        .and_then(|n| n.strip_prefix("minecraft:"))
        .and_then(|n| n.strip_suffix("_dye"))
        .filter(|d| frogport::COLORS.contains(d) && Some(*d) != color(id))
    {
        let backup = pack(h, l, c.pos, id)?;
        let next = st.replacen(id, &format!("create:{d}_toolbox"), 1);
        let old = h.block_state_id(&st)?;
        let n = h.block_state_id(&next)?;
        if l.set_block(h, c.pos, n, flags()) == Ok(true) {
            let ok = h
                .block_entity(l, c.pos)
                .is_some_and(|b| unpack(h, b, &backup));
            if !ok {
                let _ = l.set_block(h, c.pos, old, flags());
                let restored = h
                    .block_entity(l, c.pos)
                    .is_some_and(|b| unpack(h, b, &backup));
                if !restored && remove(h, l, c.pos, &st) {
                    let _ = p.give_stack(h, backup);
                }
            }
        }
    } else if p.is_fake(h) != Some(true) {
        let be = h.block_entity(l, c.pos)?;
        // PlayerRef::open_menu bypasses Game::open_mod_menu's padding of trailing empty
        // slots. The server must write exactly 32 slots before it writes the 36 inventory
        // slots; a sparse/empty prefix would otherwise be decoded as real player inventory.
        if ensure_menu_storage(h, be) {
            let _ = p.open_menu(h, be);
        }
    }
    Some(InteractionResult::Success)
}
#[mod_api::horizon_part]
impl BlockPart for Part {
    fn has_analog_output(&self, _: &dyn mod_api::LevelHost, e: &mut mod_api::HasAnalogOutputEvent) {
        e.output = true;
    }
    fn analog_output(&self, _: &dyn mod_api::LevelHost, e: &mut mod_api::AnalogOutputEvent) {
        e.output = SIGNAL
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&(
                e.dimension.key().id().to_owned(),
                [e.pos.x, e.pos.y, e.pos.z],
            ))
            .copied()
            .unwrap_or(0);
    }

    fn state_for_placement(
        &self,
        l: &dyn mod_api::LevelHost,
        e: &mut mod_api::StateForPlacementEvent<'_>,
    ) -> Option<Option<BlockState>> {
        let c = e.context;
        let s = l.state_string(e.state)?;
        let face = -packager::ordered_by_nearest(c.yaw, 0.)[0];
        let pos = IVec3::new(c.pos.x, c.pos.y, c.pos.z);
        Some(l.block_state_id(&format!(
            "{}[facing={},waterlogged={}]",
            kinetics::block_of(&s),
            plotsrv::direction_name(face),
            fluids::placed_in_water(l, pos)
        )))
    }
    fn use_without_item(
        &self,
        h: &mut dyn ServerHost,
        e: &mut mod_api::UseWithoutItemEvent<'_>,
    ) -> Option<InteractionResult> {
        click(h, e.click)
    }
    fn use_item_on(
        &self,
        h: &mut dyn ServerHost,
        e: &mut mod_api::UseItemOnEvent<'_>,
    ) -> Option<InteractionResult> {
        click(h, e.click)
    }
}
struct BlockItem;
#[mod_api::horizon_part]
impl mod_api::ItemPart for BlockItem {
    fn can_fit_inside_container_items(
        &self,
        _cx: &dyn mod_api::LoopContext,
        e: &mut mod_api::CanFitInsideContainerItemsEvent<'_>,
    ) {
        e.fits = false
    }
    fn on_block_placed_by(
        &self,
        h: &mut dyn ServerHost,
        e: &mut mod_api::OnBlockPlacedByEvent<'_>,
    ) {
        let dim = h.dimension().to_owned();
        let Some(l) = level_of(h, &dim) else { return };
        if h.block_entity(l, e.pos)
            .is_some_and(|be| unpack(h, be, e.stack))
        {
            return;
        }
        // Do not consume a *packed* box if this runtime rejected its restored data. All slot
        // writes above are a single transaction. On refusal remove only our matching shell.
        if package::own(e.stack, INV).is_none() {
            return;
        }
        let st = transport::state_at(h, l, IVec3::from_array(e.pos));
        if kinetics::block_of(&st) != e.stack.item().id(h) || !remove(h, l, e.pos, &st) {
            return;
        }
        if e.placer.is_some_and(|p| p.is_creative(h) == Some(true)) {
            return;
        }
        let mut saved = e.stack.clone();
        let _ = saved.set_count(1);
        if e.placer
            .is_some_and(|p| p.give_stack(h, saved.clone()).is_ok())
        {
            return;
        }
        let [x, y, z] = e.pos;
        let _ = l.spawn_item(h, x as f64 + 0.5, y as f64 + 0.5, z as f64 + 0.5, saved, 10);
    }
}
struct Slots;
#[mod_api::horizon_part]
impl MenuPart for Slots {
    fn menu_slot_rules(&self, h: &dyn Host, e: &mut mod_api::MenuSlotRulesEvent<'_>) {
        if e.container != MenuContainer::Main {
            return;
        }
        if e.slot >= 32 || !accepted(h, e.stack) {
            e.may_place = false;
            return;
        }
        let i = e.slot / 4;
        let filter = e
            .context
            .player
            .and_then(|u| h.player(u))
            .and_then(|p| p.level(h))
            .and_then(|l| h.block_entity(l, e.context.pos?))
            .and_then(|b| b.data(h))
            .and_then(|c| ghost(h, &c, i));
        if filter.as_ref().is_some_and(|s| !share(h, s, e.stack))
            || (i * 4..i * 4 + 4)
                .filter_map(|j| e.context.slot(MenuContainer::Main, j))
                .any(|s| !share(h, s, e.stack))
        {
            e.may_place = false;
        }
    }
}
const DRAWERM: &str = "create:block/toolbox/drawer";
fn val(c: &Compound, k: &str) -> i32 {
    if let Some(Tag::Int(n)) = get(c, k) {
        *n
    } else {
        0
    }
}
fn draw_block(h: &dyn ClientHost, e: &mut mod_api::BlockEntitySubmitEvent<'_>) {
    let Some(s) = h.block_state_string(e.state) else {
        return;
    };
    let Some(color) = color(kinetics::block_of(&s)) else {
        return;
    };
    let yaw = if s.contains("facing=east") {
        -90.
    } else if s.contains("facing=south") {
        180.
    } else if s.contains("facing=west") {
        90.
    } else {
        0.
    };
    let draw = &mut *e.draw;
    let opts = || {
        mod_api::TerrainModelOptions::default()
            .with_material(mod_api::TerrainMaterial::CutoutMipped)
    };
    draw.push();
    draw.rotate_about([0., 1., 0.], yaw, [0.5; 3]);
    if let Some(m) = create::model_ref(&format!("create:block/toolbox/lid/{color}")) {
        draw.push();
        draw.rotate_about(
            [1., 0., 0.],
            135. * val(&e.entity.nbt, OPEN) as f32 / 1000.,
            [0., 0.375, 0.75],
        );
        let _ = crate::create::terrain(draw, m, opts());
        draw.pop();
    }
    if let Some(m) = create::model_ref(DRAWERM) {
        for i in [0., 1.] {
            draw.push();
            draw.translate([
                0.,
                i / 8.,
                -0.175 * (2. - i) * val(&e.entity.nbt, DRAWER) as f32 / 1000.,
            ]);
            let _ = crate::create::terrain(draw, m, opts());
            draw.pop();
        }
    }
    draw.pop();
}
/// Last chest clicked on the client; used only to draw synced ghost entries.
static LAST: Mutex<Option<[i32; 3]>> = Mutex::new(None);
pub fn client_click(s: &str, sh: bool, pos: [i32; 3]) -> bool {
    if !takes(s, sh) {
        return false;
    }
    *LAST.lock().unwrap_or_else(|e| e.into_inner()) = Some(pos);
    true
}
fn inside(x: [f32; 2], p: [f32; 2], sz: f32) -> bool {
    x[0] <= p[0] && p[0] < x[0] + sz && x[1] <= p[1] && p[1] < x[1] + sz
}
fn hover(pos: [f32; 2], point: [f32; 2]) -> Option<usize> {
    SLOT.iter()
        .position(|p| inside([pos[0] + p[0], pos[1] + p[1]], point, 16.))
}
fn bg(h: &dyn ClientHost, e: &mut mod_api::ScreenDrawEvent<'_>) {
    let d = &mut *e.draw;
    let [x, y] = e.origin;
    d.sprite(
        "create:gui/toolbox",
        [0., 0., 188., 171.],
        [x + 30., y, 188., 171.],
        None,
    );
    d.sprite(
        "create:gui/player_inventory",
        [0., 0., 176., 108.],
        [x, y + 147., 176., 108.],
        None,
    );
    let tr = |s: &str| h.translate(s).unwrap_or_else(|| s.to_owned());
    let c = client_data(h);
    let title = c
        .as_ref()
        .and_then(|c| get(c, NAME))
        .map(filters::plain_text)
        .unwrap_or_else(|| {
            tr(&format!(
                "block.create.{}",
                e.block.trim_start_matches("create:")
            ))
        });
    d.text(&title, [x + 45., y + 4.], 0xff592424, false);
    d.text(
        &tr("container.inventory"),
        [x + 8., y + 153.],
        0xff404040,
        false,
    );
    if let Some(k) = mod_api::Identifier::parse(e.block)
        .ok()
        .and_then(|i| h.item_key(&i))
    {
        d.item(k, [x + 220., y + 116.], 60.);
    }
    for (at, uv) in [([185., 147.], [0., 16.]), ([111., 69.], [176., 48.])] {
        d.sprite(
            "create:gui/widgets",
            [0., 0., 18., 18.],
            [x + at[0], y + at[1], 18., 18.],
            None,
        );
        d.sprite(
            "create:gui/icons",
            [uv[0], uv[1], 16., 16.],
            [x + at[0] + 1., y + at[1] + 1., 16., 16.],
            None,
        );
    }
    if let Some(menu) = h.local_player().and_then(|p| p.container_menu(h)) {
        for (i, p) in SLOT.iter().enumerate() {
            if menu.slot(h, i * 4) == Some(None) {
                if let Some(f) = c.as_ref().and_then(|c| ghost(h, c, i)) {
                    let a = [x + p[0], y + p[1]];
                    d.item_stack(&f, a, 16.);
                    d.text("0", [a[0] + 11., a[1] + 9.], 0xffffffff, true);
                }
            }
        }
    }
}
fn client_data(h: &dyn ClientHost) -> Option<Compound> {
    let pos = h.screen_pos().or_else(|| *LAST.lock().unwrap_or_else(|e|e.into_inner()))?;
    let l = h.local_player()?.level(h)?;
    h.block_entity(l, pos)?.data(h)
}
// Native click-button packets are bound to the live container id by the game.
// Only the alternate pickup for the *hidden* last slot is submitted as a regular inventory click.
enum Op {
    Button(i32),
    Pickup(usize, bool),
}
static QUEUE: Mutex<Vec<(mod_api::MenuRef, Op)>> = Mutex::new(Vec::new());
pub fn mouse(h: &dyn ClientHost, e: &mod_api::ScreenMouseButtonPressedPreEvent<'_>) -> bool {
    if e.screen.menu != Some(MENU) || !(0..=1).contains(&e.button) {
        return false;
    }
    let Some(m) = h.local_player().and_then(|p| p.container_menu(h)) else {
        return false;
    };
    let [x, y, _, _] = e.screen.rect;
    let at = e.screen.mouse;
    let op = if inside([x + 185., y + 147.], at, 18.) {
        Op::Button(0)
    } else if inside([x + 111., y + 69.], at, 18.) {
        Op::Button(1)
    } else if let Some(i) = hover([x, y], at) {
        match (m.carried(h), m.slot(h, 4 * i)) {
            (Some(Some(a)), Some(Some(b))) if share(h, &a, &b) => {
                Op::Pickup(4 * i + 3, e.button == 1)
            }
            (Some(None), Some(None)) => Op::Button(10 + i as i32),
            _ => return false,
        }
    } else {
        return false;
    };
    QUEUE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push((m, op));
    true
}
pub fn client_tick(h: &mut dyn ClientHost) {
    let ops = std::mem::take(&mut *QUEUE.lock().unwrap_or_else(|e| e.into_inner()));
    for (m, op) in ops {
        match op {
            Op::Button(0) => {
                m.close(h);
            }
            Op::Button(i) => {
                m.click_button(h, i);
            }
            Op::Pickup(i, right) => {
                use mod_api::item::menu::{MenuClick, MouseButton};
                m.click(
                    h,
                    &[MenuClick::Pickup {
                        slot: Some(i),
                        button: if right {
                            MouseButton::Right
                        } else {
                            MouseButton::Left
                        },
                    }],
                );
            }
        }
    }
}
pub fn overlay(h: &dyn ClientHost, e: &mut mod_api::ScreenRenderPostEvent<'_>) {
    if e.screen.menu != Some(MENU) {
        return;
    }
    let Some(m) = h.local_player().and_then(|p| p.container_menu(h)) else {
        return;
    };
    let [x, y, _, _] = e.screen.rect;
    for (i, p) in SLOT.iter().enumerate() {
        let Some(s) = m.slot(h, 4 * i).flatten() else {
            continue;
        };
        let n = (0..4)
            .filter_map(|j| m.slot(h, 4 * i + j).flatten())
            .map(|s| s.count())
            .sum::<u32>();
        let [a, b] = [x + p[0], y + p[1]];
        e.draw.sprite(
            "create:gui/toolbox",
            [p[0] - 30., p[1], 16., 16.],
            [a, b, 16., 16.],
            None,
        );
        e.draw.item_stack(&one(&s), [a, b], 16.);
        let t = n.to_string();
        let w = e.draw.text_width(&t);
        e.draw.text(&t, [a + 17. - w, b + 9.], 0xffffffff, true);
    }
}
pub(crate) fn put(h: &dyn Host, inv: &mut [Option<ItemStack>], s: &ItemStack, allowed: &[bool; 8]) -> u32 {
    let mut left = s.count();
    for occupied in [true, false] {
        for (i, dst) in inv.iter_mut().take(32).enumerate() {
            if left == 0 {
                return 0;
            }
            if !allowed[i / 4] || dst.is_some() != occupied {
                continue;
            }
            let old = dst.as_ref().map_or(0, ItemStack::count);
            if dst.as_ref().is_some_and(|a| !a.is_stackable_with(s)) {
                continue;
            }
            let n = left.min(filters::max_stack(h, s).saturating_sub(old));
            if n == 0 {
                continue;
            }
            let mut b = s.clone();
            if b.set_count(old + n).is_ok() {
                *dst = Some(b);
                left -= n
            }
        }
    }
    left
}
#[mod_api::horizon_part]
impl BlockEntityPart for Part {
    fn block_entity_ticks(&self, _: &dyn Host, e: &mut mod_api::BlockEntityTicksEvent<'_>) {
        e.ticks = true
    }
    fn block_entity_tick(&self, h: &mut dyn ServerHost, e: &mut mod_api::BlockEntityTickEvent<'_>) {
        *e.reply = mod_api::BlockEntityTickReply::Unchanged;
        // Sparse saved vectors must be expanded before clearing, retaining real items.
        if e.entity.items.len() > 32 { return; }
        let mut dirty = e.entity.items.len() < 32;
        e.entity.items.resize(32,None);
        let mut show = false;
        let mut fs = match get(&e.entity.nbt, F) {
            Some(Tag::Compound(c)) => c.clone(),
            _ => Compound::new(),
        };
        for i in 0..8 {
            if let Some(s) = e.entity.items[i * 4..i * 4 + 4].iter().flatten().next() {
                if get(&fs, &fkey(i)).is_none() {
                    if let Some(t) = stack_tag(h, &one(s)) {
                        fs.insert(fkey(i).as_str().into(), t);
                        show = true;
                    }
                }
            }
            if e.entity.items[i * 4 + 1..i * 4 + 4]
                .iter()
                .any(Option::is_some)
            {
                dirty |= settle(&mut e.entity.items[i * 4..i * 4 + 4], |s| {
                    filters::max_stack(h, s)
                });
            }
        }
        let counts=Tag::IntArray(e.entity.items.chunks_exact(4).map(|bin|
            bin.iter().flatten().map(|s|s.count() as i32).sum()).collect());
        if get(&e.entity.nbt,COUNT)!=Some(&counts) {
            e.entity.nbt.insert(COUNT.into(),counts); show=true;
        }
        let mut tail=Compound::new();
        for (i,bin) in e.entity.items.chunks_exact(4).enumerate() {
            if let Some(x)=bin.iter().rev().flatten().next().and_then(|s|stack_tag(h,&one(s))) {
                tail.insert(fkey(i).as_str().into(),x);
            }
        }
        let hints=Tag::Compound(tail);
        if get(&e.entity.nbt,PICK)!=Some(&hints) {
            e.entity.nbt.insert(PICK.into(),hints); show=true;
        }
        if show {
            e.entity.nbt.insert(F.into(), Tag::Compound(fs));
        }
        if get(&e.entity.nbt, U).is_none() {
            e.entity
                .nbt
                .insert(U.into(), stocklink::uuid_tag(stocklink::random_uuid()));
            dirty = true;
        }
        let d = h.dimension().to_owned();
        toolbelt::advertise(&d,e.pos);
        if let Some(l) = level_of(h, &d) {
            update_signal(h, l, &d, e.pos, &e.entity.items);
        }
        let viewers = level_of(h, &d)
            .and_then(|l| h.block_entity_identity(l, e.pos))
            .and_then(|be| be.viewers(h));
        if let Some(v) = viewers {
            let t = if v.is_empty() { 0 } else { 1000 };
            let old = val(&e.entity.nbt, OPEN);
            let lid = old + (t - old).clamp(-200, 200);
            let prior=val(&e.entity.nbt,VIEW_TARGET);
            if prior!=t { e.entity.nbt.insert(VIEW_TARGET.into(),Tag::Int(t)); dirty=true; }
            if let Some(l)=level_of(h,&d) {
                let at=e.pos.map(|n|f64::from(n)+0.5);
                let mut play=|sound,volume,base|{
                    let _=l.play_sound(h,sound,at,mod_api::SoundSource::Blocks,volume,base+0.1*fx::rand() as f32);
                };
                if t==1000 && old==0 && prior==0 {
                    play("minecraft:block.iron_door.open",0.25,1.2);
                    play("minecraft:block.chest.open",0.10,1.1);
                }
                if t==0 && old==1000 && prior==1000 { play("minecraft:block.chest.close",0.10,1.1); }
                if t==0 && prior==0 && old>62 && lid<62 { play("minecraft:block.iron_door.close",0.25,1.2); }
            }
            let last = val(&e.entity.nbt, DRAWER);
            let next = if (t - last).abs() < 6 {
                t
            } else {
                last + (t - last) / 5
            };
            if old != lid || last != next {
                e.entity.nbt.insert(OPEN.into(), Tag::Int(lid));
                e.entity.nbt.insert(DRAWER.into(), Tag::Int(next));
                show = true;
            }
        }
        if dirty || show {
            *e.reply = mod_api::BlockEntityTickReply::Changed;
        }
        if show {
            h.block_entity_sync(e.pos);
        }
    }
    fn block_entity_update_tag(
        &self,
        e: &mut mod_api::BlockEntityUpdateTagEvent<'_>,
    ) -> Option<Compound> {
        let mut c = Compound::new();
        for key in [F, U, NAME, OPEN, DRAWER, COUNT, PICK] {
            if let Some(v) = get(&e.entity.nbt, key) {
                c.insert(key.into(), v.clone());
            }
        }
        Some(c)
    }
    fn block_entity_submit(&self, h: &dyn ClientHost, e: &mut mod_api::BlockEntitySubmitEvent<'_>) {
        draw_block(h, e)
    }
    fn screen(&self, _: &dyn Host, _: &mut mod_api::ScreenEvent<'_>) -> Option<mod_api::Screen> {
        Some(mod_api::Screen {
            width: 218.,
            height: 255.,
            inventory_x: 8.,
            inventory_y: 165.,
            own_labels: true,
            own_background: true,
            slots: (0..32)
                .map(|i| {
                    Some(if i % 4 == 0 {
                        SLOT[i / 4]
                    } else {
                        [-10000., -10000.]
                    })
                })
                .collect(),
            recipe_book: None,
            recipe_book_toggle: None,
        })
    }
    fn screen_draw(&self, h: &dyn ClientHost, e: &mut mod_api::ScreenDrawEvent<'_>) {
        bg(h, e)
    }
    fn screen_tooltip(&self, h: &dyn ClientHost, e: &mut mod_api::ScreenTooltipEvent<'_>) {
        if inside([111., 69.], e.at, 18.) {
            if let Some(t) = h.translate("create.toolbox.depositBox") {
                e.lines.push(t);
            }
        }
    }
    fn menu_button(&self, h: &mut dyn ServerHost, e: &mut mod_api::MenuButtonEvent<'_>) {
        let p = match h.player(e.context.player) {
            Some(p) if p.is_spectator(h) != Some(true) => p,
            _ => return,
        };
        if e.entity.items.len() != 32 {
            return;
        }
        match e.context.id {
            i @ 10..=17 => {
                let i = (i - 10) as usize;
                if e.carried.is_none()
                    && e.entity.items[i * 4..i * 4 + 4].iter().all(Option::is_none)
                {
                    if let Some(Tag::Compound(fs)) = e.entity.nbt.get_mut(&F.into()) {
                        fs.remove(&fkey(i).as_str().into());
                    }
                    h.block_entity_sync(e.context.pos);
                }
            }
            1 => toolbelt::queue_menu_deposit(&*h,p,&e.context,&e.entity.nbt),
            _ => {}
        }
    }
}
pub fn register(r: &mut dyn Registrar) {
    let ids: Vec<_> = frogport::COLORS
        .iter()
        .map(|c| format!("create:{c}_toolbox"))
        .collect();
    let refs: Vec<_> = ids.iter().map(String::as_str).collect();
    let ty = r.block_entity_type(MENU).blocks(&refs).build();
    let _ = r.block_entity_part(&ty, Part);
    r.menu_part(MENU, Slots);
    for id in &refs {
        let key = r.block_key(id);
        r.block_container(
            &key,
            mod_api::ModContainer {
                slots: 32,
                faces: std::array::from_fn(|_| Vec::new()),
                inputs: vec![],
                outputs: vec![],
                menu: Some(MENU.into()),
            },
        );
        r.block_capability_before_game(&mod_api::ITEMS, &key, |_h, side, _state, _be| {
            Some(Box::new(Items {
                level: side.level,
                pos: side.pos,
            })
                as Box<dyn mod_api::ResourceHandler<mod_api::ItemResource>>)
        });
        let item = r.item_key(id);
        r.item_part(item, BlockItem);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use mod_api::testing::FakeHost;
    fn fixture() -> FakeHost {
        let mut h = FakeHost::new();
        h.registries
            .resolve_items(
                [
                    "minecraft:stone",
                    "minecraft:iron_pickaxe",
                    "minecraft:diamond",
                    "create:red_toolbox",
                    "minecraft:shulker_box",
                ]
                .into_iter()
                .map(|s| mod_api::Identifier::parse(s).unwrap()),
            )
            .unwrap();
        h.registries.item_component(
            "minecraft:iron_pickaxe",
            "minecraft:max_damage",
            Tag::Int(250),
        );
        h.registries.item_component(
            "minecraft:iron_pickaxe",
            "minecraft:max_stack_size",
            Tag::Int(1),
        );
        h
    }
    #[test]
    fn empty_sparse_and_full_wire_prefix_keeps_all_player_slots_at_32() {
        // A saved mod BE trims empty tails; emulate the pinned host's silent set_item_slot
        // storage expansion. The comparison includes all 36 distinguishable player slots.
        let player: Vec<_> = (0..36).map(|i| Some(100 + i)).collect();
        for len in 0..=32 {
            let mut slots = vec![None; len];
            if len > 0 {
                slots[len - 1] = Some(7);
            }
            let mut want = slots.clone();
            want.resize(32, None);
            let tail = slots.get(31).copied().flatten();
            assert!(pad_tail(tail, 999, |v| {
                if slots.get(31).copied().flatten() == v {
                    return false;
                }
                slots.resize(32, None);
                slots[31] = v;
                true
            }));
            assert_eq!(slots, want);
            slots.extend_from_slice(&player);
            assert_eq!(&slots[32..], player.as_slice());
        }
        let mut calls = 0;
        assert!(!pad_tail(None, 999, |_| {
            calls += 1;
            false
        }));
        assert_eq!(calls, 1);
    }
    #[test]
    fn portable_inventory_round_trip_item_nbt() {
        let h = fixture();
        let mut slots = vec![None; 32];
        let mut pick = sawing::stack_of(&h, "minecraft:iron_pickaxe", 1).unwrap();
        pick.set_damage(91);
        package::set_component(
            &mut pick,
            "minecraft:custom_name",
            Some(Tag::String("Кирка".into())),
        );
        let stone = sawing::stack_of(&h, "minecraft:stone", 61).unwrap();
        slots[2] = Some(pick.clone());
        slots[31] = Some(stone.clone());
        let mut f = Compound::new();
        f.insert("C0".into(), stack_tag(&h, &one(&pick)).unwrap());
        f.insert("C7".into(), stack_tag(&h, &one(&stone)).unwrap());
        let mut data = Compound::new();
        data.insert(F.into(), Tag::Compound(f));
        data.insert(U.into(), stocklink::uuid_tag(123456));
        data.insert(NAME.into(), Tag::String("Мой ящик".into()));
        let packed = encode(&h, "create:red_toolbox", &data, &slots).unwrap();
        // Round trip through the actual ItemStack persistence boundary, not just its in-memory fields.
        let saved = packed.to_nbt(&h).unwrap();
        let reloaded = ItemStack::from_nbt(&h, &saved).unwrap();
        let (meta, items) = decode(&h, &reloaded).unwrap();
        let mut restored = vec![None; 32];
        for (i, s) in items {
            restored[i as usize] = Some(s);
        }
        assert_eq!(restored, slots);
        assert_eq!(meta, data);
    }
    #[test]
    fn settle_conserves_counts_and_components() {
        let h = fixture();
        let s = sawing::stack_of(&h, "minecraft:stone", 1).unwrap();
        let mut s40 = s.clone();
        s40.set_count(40).unwrap();
        let mut slots = [None, Some(s40.clone()), None, Some(s40)];
        assert!(settle(&mut slots, |_| 64));
        assert_eq!(slots.map(|x| x.map_or(0, |s| s.count())), [64, 16, 0, 0]);
        let a = sawing::stack_of(&h, "minecraft:iron_pickaxe", 1).unwrap();
        let mut b = a.clone();
        b.set_damage(91);
        assert!(share(&h, &a, &b));
        let mut tools = [None, Some(b.clone()), None, Some(a.clone())];
        settle(&mut tools, |_| 1);
        assert_eq!(tools, [Some(b), Some(a), None, None]);
    }
    #[test]
    fn deposit_only_matching_compartments_and_never_more_than_capacity() {
        let h = fixture();
        let s = sawing::stack_of(&h, "minecraft:stone", 64).unwrap();
        let mut slots = vec![None; 32];
        let allowed = std::array::from_fn(|i| i == 2);
        for _ in 0..4 {
            assert_eq!(put(&h, &mut slots, &s, &allowed), 0)
        }
        assert_eq!(put(&h, &mut slots, &s, &allowed), 64);
        assert_eq!(
            slots.iter().flatten().map(ItemStack::count).sum::<u32>(),
            256
        );
        assert!(slots[..8].iter().all(Option::is_none) && slots[12..].iter().all(Option::is_none));
    }
    #[test]
    fn toolbox_items_do_not_nest_and_clicks_match() {
        let h = fixture();
        for id in ["create:red_toolbox", "minecraft:shulker_box"] {
            assert!(!accepted(&h, &sawing::stack_of(&h, id, 1).unwrap()));
        }
        for c in frogport::COLORS {
            let s = format!("create:{c}_toolbox[facing=north,waterlogged=false]");
            assert!(takes(&s, false));
            assert!(!takes(&s, true));
        }
        assert!(!takes("minecraft:chest", false));
    }
}

// ToolboxBlockEntity.registerCapabilities: the complete filtered inventory on every side.
struct Items {
    level: LevelRef,
    pos: [i32; 3],
}
impl Items {
    fn be(&self, h: &dyn Host) -> Option<BlockEntityRef> {
        h.block_entity(self.level, self.pos)
    }
    fn slot(&self, h: &dyn Host, n: usize) -> Option<ItemStack> {
        if n >= 32 {
            return None;
        }
        self.be(h)?.item_slot(h, n as u32).ok().flatten()
    }
    fn valid(&self, h: &dyn Host, n: usize, s: &ItemStack) -> bool {
        if n >= 32 || !accepted(h, s) {
            return false;
        }
        let Some(be) = self.be(h) else { return false };
        let i = n / 4;
        let Some(d) = be.data(h) else { return false };
        ghost(h, &d, i).is_none_or(|a| share(h, &a, s))
            && (i * 4..i * 4 + 4)
                .filter_map(|i| self.slot(h, i))
                .all(|a| share(h, &a, s))
    }
}
impl mod_api::ResourceHandler<mod_api::ItemResource> for Items {
    fn size(&self, _: &mut dyn ServerHost) -> usize {
        32
    }
    fn resource(&self, h: &mut dyn ServerHost, i: usize) -> Option<mod_api::ItemResource> {
        self.slot(h, i).as_ref().map(mod_api::ItemResource::of)
    }
    fn amount(&self, h: &mut dyn ServerHost, i: usize) -> u32 {
        self.slot(h, i).as_ref().map_or(0, ItemStack::count)
    }
    fn capacity(&self, h: &mut dyn ServerHost, i: usize, r: &mod_api::ItemResource) -> u32 {
        if i >= 32 {
            0
        } else {
            filters::max_stack(h, r.as_stack())
        }
    }
    fn is_valid(&self, h: &mut dyn ServerHost, i: usize, r: &mod_api::ItemResource) -> bool {
        self.valid(h, i, r.as_stack())
    }
    fn insert(
        &self,
        h: &mut dyn ServerHost,
        tx: &mod_api::Transaction,
        i: usize,
        r: &mod_api::ItemResource,
        amt: u32,
    ) -> u32 {
        let s = r.as_stack();
        if amt == 0 || !self.valid(h, i, s) {
            return 0;
        }
        let Some(be) = self.be(h) else { return 0 };
        let Ok(old) = be.item_slot(h, i as u32) else {
            return 0;
        };
        if old.as_ref().is_some_and(|a| !a.is_stackable_with(s)) {
            return 0;
        }
        let was = old.as_ref().map_or(0, ItemStack::count);
        let n = amt.min(filters::max_stack(h, s).saturating_sub(was));
        if n == 0 {
            return 0;
        }
        let mut b = s.clone();
        if b.set_count(n + was).is_err() || be.set_item_slot(h, tx, i as u32, Some(b)) != Ok(true) {
            return 0;
        }
        // Bind the filter on the *same* transaction as first insertion, even if removed before the next tick.
        if let Some(d) = be.data(h) {
            if ghost(h, &d, i / 4).is_none() {
                let mut fs = match get(&d, F) {
                    Some(Tag::Compound(c)) => c.clone(),
                    _ => Compound::new(),
                };
                if let Some(t) = stack_tag(h, &one(s)) {
                    fs.insert(fkey(i / 4).as_str().into(), t);
                    let mut c = Compound::new();
                    c.insert(F.into(), Tag::Compound(fs));
                    let _ = be.merge_data(h, c);
                }
            }
        }
        n
    }
    fn extract(
        &self,
        h: &mut dyn ServerHost,
        tx: &mod_api::Transaction,
        i: usize,
        r: &mod_api::ItemResource,
        amt: u32,
    ) -> u32 {
        let Some(s) = self.slot(h, i) else { return 0 };
        if amt == 0 || !s.is_stackable_with(r.as_stack()) {
            return 0;
        }
        let n = s.count().min(amt);
        let Some(be) = self.be(h) else { return 0 };
        if be.set_item_slot(h, tx, i as u32, s.shrink(n)) == Ok(true) {
            n
        } else {
            0
        }
    }
}
static SIGNAL: std::sync::LazyLock<Mutex<std::collections::HashMap<(String, [i32; 3]), i32>>> =
    std::sync::LazyLock::new(|| Mutex::new(Default::default()));
pub fn clear() {
    SIGNAL.lock().unwrap_or_else(|e| e.into_inner()).clear();
    QUEUE.lock().unwrap_or_else(|e| e.into_inner()).clear();
    *LAST.lock().unwrap_or_else(|e| e.into_inner()) = None;
}
fn update_signal(
    h: &mut dyn ServerHost,
    level: LevelRef,
    d: &str,
    pos: [i32; 3],
    items: &[Option<ItemStack>],
) {
    let mut occupied = false;
    let mut sum = 0.0f32;
    for s in items.iter().flatten() {
        occupied = true;
        sum += s.count() as f32 / filters::max_stack(h, s).min(64) as f32;
    }
    let output = (sum * 14. / 32.).floor() as i32 + i32::from(occupied);
    let old = SIGNAL
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert((d.into(), pos), output)
        .unwrap_or(0);
    if old != output {
        if let Some(be) = h.block_entity_identity(level, pos) {
            let _ = be.set_changed(h);
        }
    }
}

/// `ToolboxScreen.getExtraAreas`: the picture of the toolbox beside the window.
pub(crate) fn extra_areas(screen: &mod_api::ScreenView<'_>) -> Option<[f32; 4]> {
    let [x, y, _, _] = screen.rect;
    (screen.menu == Some(MENU)).then_some([x + 218., y + 116., 72., 68.])
}
