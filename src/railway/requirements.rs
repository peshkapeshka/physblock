//! Create 6.0.10: TrackPlacement.clientTick/tryConnect and
//! BlueprintOverlayRenderer.displayTrackRequirements/renderOverlay. A server-only
//! collision query and the server's saved graph determine pavement and curve
//! cost. The only synchronization here is a read-only, per-holder quote of that
//! holder's current block ray. It never places, pays, loads or accepts requests.
use super::*;
use mod_api::{DrawContext, PayloadCodec, ToClient};

const REFRESH: u64 = 4;
const LEASE: u8 = 9;
type Address = device_hint::Address;

#[derive(Clone, Debug, PartialEq, Eq, PayloadCodec)]
struct Key {
    dim: String,
    off_hand: bool,
    off_item: String,
    first: Address,
    first_axis: Address,
    source_shape: String,
    second: Address,
    second_axis: Address,
    target_shape: String,
    heading: String,
    hit: Address,
    face: Address,
}
fn key(
    l: LevelRef,
    h: &dyn Host,
    hand: Hand,
    off: Option<&str>,
    a: End,
    b: End,
    shapes: [&str; 2],
    heading: &str,
    hit: IVec3,
    face: IVec3,
) -> Option<Key> {
    Some(Key {
        dim: l.dimension().id(h)?.to_string(),
        off_hand: hand == Hand::Off,
        off_item: off.unwrap_or("").to_owned(),
        first: a.pos.into(),
        first_axis: a.axis.into(),
        source_shape: shapes[0].to_owned(),
        second: b.pos.into(),
        second_axis: b.axis.into(),
        target_shape: shapes[1].to_owned(),
        heading: heading.to_owned(),
        hit: hit.into(),
        face: face.into(),
    })
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PayloadCodec)]
struct Cost {
    tracks: u16,
    pavement: u16,
}
impl Cost {
    fn quote(
        h: &dyn Host,
        l: LevelRef,
        p: PlayerRef,
        plan: &Plan,
        shapes: [&str; 2],
    ) -> Option<Self> {
        let (_, tracks, _, _) = prepare(h, l, plan, shapes[0], shapes[1]).ok()?;
        let pavement = paving::plan(h, l, p, plan).map_or(0, |v| v.cost);
        Some(Self {
            tracks: tracks.try_into().ok()?,
            pavement: pavement.try_into().ok()?,
        })
    }
}
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub(crate) struct Notice {
    key: Key,
    normal: Option<Cost>,
    extended: Option<Cost>,
}
pub(crate) static PACKET: OnceLock<ToClient<Notice>> = OnceLock::new();
fn paying(creative: Option<bool>, spectator: Option<bool>) -> bool {
    creative == Some(false) && spectator == Some(false)
}
fn quote(h: &dyn Host, l: LevelRef, p: PlayerRef) -> Option<Notice> {
    let pl = p.entity();
    let living = LivingRef::new(pl);
    let main = living.hand_item(h, Hand::Main);
    let off = living.hand_item(h, Hand::Off);
    let main_id = main.as_ref().map(|s| s.item().id(h));
    let off_id = off.as_ref().map(|s| s.item().id(h));
    let hand = preview::preview_track_hand(main_id.as_deref(), off_id.as_deref())?;
    let a = sel(if hand == Hand::Main {
        main.as_ref()?
    } else {
        off.as_ref()?
    })?;
    if !paying(p.is_creative(h), p.is_spectator(h)) {
        return None;
    }
    let reach = living.attribute_value(h, "minecraft:block_interaction_range")?;
    if !reach.is_finite() || reach <= 0. || reach > 64. {
        return None;
    }
    let hit = pl.pick(h, reach)?;
    if hit.miss || hit.world_border || !l.is_loaded(h, hit.block) {
        return None;
    }
    let at = IVec3::from_array(hit.block);
    use mod_api::BlockFace::*;
    let face = match hit.face {
        Down => IVec3::NEG_Y,
        Up => IVec3::Y,
        West => IVec3::NEG_X,
        East => IVec3::X,
        North => IVec3::NEG_Z,
        South => IVec3::Z,
        _ => return None,
    };
    // Never probe a player-provided anchor far from the legitimate plan.
    if a.pos.as_dvec3().distance_squared(at.as_dvec3()) > 33. * 33.
        || !l.is_loaded(h, a.pos.to_array())
    {
        return None;
    }
    let state = l.block_state(h, hit.block)?;
    let st = h.block_state_string(state)?;
    let look = DVec3::from_array(pl.view_vector(h)?);
    let (to, s) = if block_of(&st) == ID {
        (at, shape(&st))
    } else {
        // Create.clientTick does not acquire a preview from a directly-hit replaceable non-track.
        if h.block_states().replaceable(state) != Some(false) {
            return None;
        }
        let to = at + face;
        if !l.is_loaded(h, to.to_array()) {
            return None;
        }
        (
            to,
            placed_shape(h, l, to, mech::look_vec(pl.rotation(h)?[0], 0.)),
        )
    };
    let b = End::from(to, s, look)?;
    let first = state_at(h, l, a.pos);
    if block_of(&first) != ID {
        return None;
    }
    let shapes = [shape(&first), s];
    let heading = if block_of(&st) == ID {
        ""
    } else {
        shape_for(mech::look_vec(pl.rotation(h)?[0], 0.), |_| false)
    };
    let k = key(
        l,
        h,
        hand,
        off_id.as_deref(),
        a,
        b,
        shapes,
        heading,
        at,
        face,
    )?;
    let n = Plan::solve(a, b, false).ok();
    let e = Plan::solve(a, b, true).ok();
    let normal = n.as_ref().and_then(|v| Cost::quote(h, l, p, v, shapes));
    // Straight/equivalent geometry is measured only once.
    let extended = match (n.as_ref(), e.as_ref()) {
        (Some(a), Some(b)) if a.ends == b.ends && a.extent == b.extent && a.curved == b.curved => {
            normal
        }
        (_, Some(v)) => Cost::quote(h, l, p, v, shapes),
        (_, None) => None,
    };
    Some(Notice {
        key: k,
        normal,
        extended,
    })
}
pub(crate) fn refresh(h: &mut dyn ServerHost, l: LevelRef, tick: u64) {
    if tick % REFRESH != 0 {
        return;
    }
    let Some(packet) = PACKET.get() else {
        return;
    };
    for p in crate::level_players(h, l) {
        if let Some(notice) = quote(h, l, p) {
            let _ = packet.send(h, p, &notice);
        }
    }
}
#[derive(Default)]
struct Ui {
    receipt: Option<Notice>,
    age: u8,
    rows: Vec<(ItemStack, bool)>,
    hit: Option<(IVec3, IVec3)>,
    selected: Option<(Hand, End, Option<ItemStack>)>,
}
impl Ui {
    fn age(&mut self) {
        self.rows.clear();
        self.hit = None;
        self.selected = None;
        self.age = self.age.saturating_add(1);
        if self.age > LEASE {
            self.receipt = None;
        }
    }
    fn matched(&self, key: &Key, ext: bool) -> Option<Cost> {
        let n = self
            .receipt
            .as_ref()
            .filter(|n| &n.key == key && self.age <= LEASE)?;
        if ext { n.extended } else { n.normal }
    }
}
static UI: LazyLock<Mutex<Ui>> = LazyLock::new(Default::default);
pub(crate) fn receive(n: Notice) {
    let mut ui = UI.lock().unwrap();
    if ui.receipt.as_ref() != Some(&n) {
        ui.rows.clear();
        ui.hit = None;
        ui.selected = None;
    }
    ui.age = 0;
    ui.receipt = Some(n);
}
pub(crate) fn clear() {
    *UI.lock().unwrap() = Ui::default();
}
pub(super) fn age() {
    UI.lock().unwrap().age();
}

fn rows(
    cost: Cost,
    track: &ItemStack,
    off: Option<&ItemStack>,
    available: [u32; 2],
) -> Option<Vec<(ItemStack, bool)>> {
    let tracks_ok = available[0] >= u32::from(cost.tracks);
    // The original early returns not_enough_tracks first, before clearing the
    // hasRequiredPavement flag. Don't invent two simultaneous gold warnings.
    let pavement_ok = !tracks_ok || available[1] >= u32::from(cost.pavement);
    let mut out = vec![];
    for (mut n, base, ok) in [
        (cost.tracks, Some(track), tracks_ok),
        (cost.pavement, off, pavement_ok),
    ] {
        while n > 0 {
            let count = n.min(64);
            let mut st = base?.clone();
            st.set_count(u32::from(count)).ok()?;
            out.push((st, ok));
            n -= count;
        }
    }
    Some(out)
}

pub(super) fn hover(
    h: &dyn ClientHost,
    p: PlayerRef,
    l: LevelRef,
    hand: Hand,
    track: &ItemStack,
    off: Option<&ItemStack>,
    a: End,
    q: IVec3,
    first: &str,
    clicked_shape: Option<&str>,
    heading: &str,
    look: DVec3,
    hit: IVec3,
    face: IVec3,
    ext: bool,
    count: impl Fn(&str) -> Option<u32>,
) -> Option<(String, status::Funding)> {
    if !h.playing() || !paying(p.is_creative(h), p.is_spectator(h)) {
        return None;
    }
    let off_id = off.map(|st| st.item().id(h));
    // The client cannot query gameplay face support, so never substitute a
    // flat slope for the server's measured shape. Re-evaluate the original
    // nearest axis from the actual local look. A changed yaw sector on a
    // block to be placed, or a changed clicked track, is a different quote.
    let Some(shape) = UI
        .lock()
        .unwrap()
        .receipt
        .as_ref()
        .map(|n| n.key.target_shape.clone())
    else {
        return None;
    };
    if clicked_shape.is_some_and(|s| s != shape) {
        return None;
    }
    let Some(b) = End::from(q, &shape, look) else {
        return None;
    };
    let Some(key) = key(
        l,
        h,
        hand,
        off_id.as_deref(),
        a,
        b,
        [first, &shape],
        heading,
        hit,
        face,
    ) else {
        return None;
    };
    let Some(cost) = UI.lock().unwrap().matched(&key, ext) else {
        return None;
    };
    let track = ItemStack::new(track.item(), 1)?;
    let supply = [
        count(ID)?,
        match off_id.as_deref() {
            Some(id) if id != ID => count(id)?,
            _ => 0,
        },
    ];
    let funding =
        status::Funding::measured([u32::from(cost.tracks), u32::from(cost.pavement)], supply);
    if let Some(rows) = rows(cost, &track, off, supply) {
        let mut ui = UI.lock().unwrap();
        if ui.matched(&key, ext) == Some(cost) {
            ui.rows = rows;
            ui.hit = Some((hit, face));
            ui.selected = Some((hand, a, off.cloned()));
            return Some((shape, funding));
        }
    }
    None
}
fn paint(d: &mut dyn DrawContext, rows: &[(ItemStack, bool)]) {
    if rows.is_empty() {
        return;
    }
    let [w, h] = d.size();
    let mut x = ((w as i32 - 21 * rows.len() as i32) / 2) as f32;
    let y = h as i32 as f32 - 100.;
    for (stack, ok) in rows {
        d.sprite(
            "create:gui/widgets",
            [0., if *ok { 46. } else { 68. }, 22., 22.],
            [x, y, 22., 22.],
            None,
        );
        // Native draws the actual component-bearing icon and decorations once.
        // Do not draw an item and then replay a second bar/cooldown pass.
        let label = (!*ok).then(|| format!("§6{}", stack.count()));
        d.gui_draw_item_with(stack, [x + 3., y + 3.], label.as_deref());
        x += 21.;
    }
}
pub(crate) fn render(h: &dyn ClientHost, d: &mut dyn DrawContext, hidden: bool) -> bool {
    if hidden || UI.lock().unwrap().hit.is_none() || !h.playing() || h.mod_screen().is_some() {
        return false;
    }
    let Some(p) = h.local_player() else {
        return false;
    };
    if !paying(p.is_creative(h), p.is_spectator(h)) {
        return false;
    }
    // Respect real entity hits, including the blueprint overlay, never the
    // outline of a block behind it. Do not hold UI across native draw callbacks.
    let Some(mod_api::CrosshairTarget::Block { pos, hit, .. }) = h.crosshair_target() else {
        return false;
    };
    let hit = (IVec3::new(pos.x, pos.y, pos.z), IVec3::from_array(hit.face));
    let living = LivingRef::new(p.entity());
    let main = living.hand_item(h, Hand::Main);
    let off = living.hand_item(h, Hand::Off);
    let main_id = main.as_ref().map(|v| v.item().id(h));
    let off_id = off.as_ref().map(|v| v.item().id(h));
    let Some(hand) = preview::preview_track_hand(main_id.as_deref(), off_id.as_deref()) else {
        return false;
    };
    let Some(a) = (if hand == Hand::Main {
        main.as_ref()
    } else {
        off.as_ref()
    })
    .and_then(sel) else {
        return false;
    };
    let rows = {
        let ui = UI.lock().unwrap();
        if ui.hit != Some(hit)
            || !ui.selected.as_ref().is_some_and(|(expected, end, sample)| {
                *expected == hand && *end == a && sample.as_ref() == off.as_ref()
            })
        {
            return false;
        }
        ui.rows.clone()
    };
    paint(d, &rows);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use mod_api::{
        BlockKey, BlockState, BlockStateRecord, Identifier, ItemKey, prelude::*, testing::FakeHost,
    };
    fn stacks() -> (FakeHost, ItemStack, ItemStack) {
        let mut h = FakeHost::new();
        h.registries
            .resolve_items([ID, "minecraft:stone"].map(|v| Identifier::parse(v).unwrap()))
            .unwrap();
        let track = crate::sawing::stack_of(&h, ID, 1).unwrap();
        let mut pavement = crate::sawing::stack_of(&h, "minecraft:stone", 7).unwrap();
        package::set_component(
            &mut pavement,
            "minecraft:custom_name",
            Some(Tag::String("Actual paving".into())),
        );
        (h, track, pavement)
    }
    #[derive(Default)]
    struct Draw {
        sprites: Vec<([f32; 4], [f32; 4])>,
        stacks: Vec<(ItemStack, [f32; 2], Option<String>)>,
    }
    impl DrawContext for Draw {
        fn size(&self) -> [f32; 2] {
            [321., 241.]
        }
        fn sprite(&mut self, n: &str, src: [f32; 4], dst: [f32; 4], t: Option<u32>) -> bool {
            assert_eq!(n, "create:gui/widgets");
            assert_eq!(t, None);
            self.sprites.push((src, dst));
            true
        }
        fn gui_draw_item_with(&mut self, s: &ItemStack, at: [f32; 2], text: Option<&str>) {
            self.stacks.push((s.clone(), at, text.map(str::to_owned)));
        }
    }
    #[test]
    fn original_amounts_split_by_64_order_shade_gold_one_and_copy_live_offhand_components() {
        let (_, track, pavement) = stacks();
        let need = Cost {
            tracks: 130,
            pavement: 65,
        };
        let before = pavement.clone();
        let r = rows(need, &track, Some(&pavement), [130, 64]).unwrap();
        let mut d = Draw::default();
        paint(&mut d, &r);
        let mut x = 108.; // (321−5×21)/2
        assert_eq!(d.stacks.len(), 5);
        assert_eq!(d.sprites.len(), 5);
        for (i, (n, ok)) in [(64, true), (64, true), (2, true), (64, false), (1, false)]
            .iter()
            .copied()
            .enumerate()
        {
            assert_eq!(
                d.sprites[i],
                (
                    [0., if ok { 46. } else { 68. }, 22., 22.],
                    [x, 141., 22., 22.]
                )
            );
            let (st, at, label) = &d.stacks[i];
            assert_eq!(st.count(), n);
            assert_eq!(*at, [x + 3., 144.]);
            assert_eq!(label.as_ref(), (!ok).then(|| format!("§6{n}")).as_ref());
            let source = if i < 3 { &track } else { &pavement };
            assert_eq!(st.item(), source.item());
            assert!(st.same_components(source));
            x += 21.;
        }
        assert_eq!(pavement, before);
        assert_eq!(track.count(), 1);
    }
    #[test]
    fn insufficient_tracks_precede_paving_original_early_return_no_empty_phantom_or_arrow() {
        let (_, track, pavement) = stacks();
        let cost = Cost {
            tracks: 1,
            pavement: 1,
        };
        for (available, want) in [
            ([0, 0], [false, true]),
            ([1, 0], [true, false]),
            ([1, 1], [true, true]),
        ] {
            let r = rows(cost, &track, Some(&pavement), available).unwrap();
            assert_eq!(r.iter().map(|e| e.1).collect::<Vec<_>>(), want);
            let mut draw = Draw::default();
            paint(&mut draw, &r);
            for (i, ok) in want.into_iter().enumerate() {
                assert_eq!(
                    draw.stacks[i].2.as_deref(),
                    if ok { None } else { Some("§61") }
                );
            }
        }
        assert!(rows(cost, &track, None, [1, 1]).is_none());
        let zero = rows(
            Cost {
                tracks: 0,
                pavement: 0,
            },
            &track,
            None,
            [0, 0],
        )
        .unwrap();
        let mut draw = Draw::default();
        paint(&mut draw, &zero);
        assert!(draw.stacks.is_empty() && draw.sprites.is_empty());
    }
    fn receipt() -> (Key, Ui) {
        let xyz: Address = IVec3::ONE.into();
        let k = Key {
            dim: "minecraft:overworld".into(),
            off_hand: false,
            off_item: "minecraft:stone".into(),
            first: IVec3::ZERO.into(),
            first_axis: IVec3::X.into(),
            source_shape: "xo".into(),
            second: xyz.clone(),
            second_axis: IVec3::X.into(),
            target_shape: "xo".into(),
            heading: "xo".into(),
            hit: xyz,
            face: IVec3::Y.into(),
        };
        (
            k.clone(),
            Ui {
                receipt: Some(Notice {
                    key: k,
                    normal: Some(Cost {
                        tracks: 3,
                        pavement: 5,
                    }),
                    extended: None,
                }),
                ..Default::default()
            },
        )
    }
    #[test]
    fn creative_spectator_and_unknown_hidden_changed_dimension_hand_anchor_aim_ext_or_expiry_refuse()
     {
        for c in [None, Some(false), Some(true)] {
            for s in [None, Some(false), Some(true)] {
                assert_eq!(paying(c, s), c == Some(false) && s == Some(false));
            }
        }
        let (k, mut ui) = receipt();
        assert_eq!(
            ui.matched(&k, false),
            Some(Cost {
                tracks: 3,
                pavement: 5
            })
        );
        assert!(ui.matched(&k, true).is_none());
        for op in 0..10 {
            let mut k = k.clone();
            match op {
                0 => k.dim = "minecraft:the_nether".into(),
                1 => k.off_hand = true,
                2 => k.first = IVec3::Y.into(),
                3 => k.first_axis = IVec3::Z.into(),
                4 => k.hit = IVec3::X.into(),
                5 => k.face = IVec3::NEG_Y.into(),
                6 => k.second = IVec3::Y.into(),
                7 => k.off_item = "minecraft:dirt".into(),
                8 => k.heading = "zo".into(),
                _ => k.target_shape = "ae".into(),
            }
            assert!(ui.matched(&k, false).is_none());
        }
        for _ in 0..LEASE {
            ui.age();
        }
        assert!(ui.matched(&k, false).is_some());
        ui.age();
        assert!(ui.matched(&k, false).is_none());
    }

    // A level fixture with two already-installed endpoint rails, one occupied
    // under-rail paving cell and a real offhand stack. Use production plan,
    // prepare and paving directly, not canned cost numbers.
    struct World {
        f: FakeHost,
        l: LevelRef,
        p: PlayerRef,
        item: Option<ItemStack>,
        main: Option<ItemStack>,
        hit: mod_api::ClipHit,
        creative: bool,
        spectator: bool,
        missing: Option<[i32; 3]>,
        end_x: i32,
        paving_shape: bool,
        read: std::cell::RefCell<Vec<[i32; 3]>>,
    }
    fn state(n: u32) -> BlockState {
        BlockStateRecord::new(mod_api::__private::parts_installation::block_key(n), 0).into()
    }
    impl Host for World {
        fn backend(&self) -> Option<mod_api::BackendRef<'_>> {
            Some(mod_api::__private::parts_installation::backend_ref(self))
        }
    }
    impl mod_api::prelude::LevelsClientBackend for World {
        fn level_tick_rate(&self, _: mod_api::LevelRef) -> Result<Option<f32>, mod_api::LevelReadError> {
            unreachable!()
        }
    }
    impl mod_api::Backend for World {}
    mod_api::impl_host_areas!(World, except(block_states, tags));
    mod_api::impl_backend_areas!(
        World,
        except(block_states, levels, keys, living, entities, players)
    );
    impl KeysBackend for World {
        fn item_key_id(&self, key: ItemKey) -> String {
            key.id(&self.f)
        }
    }
    impl BlockStatesBackend for World {
        fn block_state_has_block_entity(&self, _: BlockState) -> Option<bool> {
            Some(false)
        }
        fn block_state_replaceable(&self, s: BlockState) -> Option<bool> {
            Some(s == state(1))
        }
    }
    impl TagsHost for World {
        fn block_in_tag(&self, _: BlockKey, _: &str) -> Option<bool> {
            Some(false)
        }
    }
    impl BlockStatesHost for World {
        fn block_state_string(&self, s: BlockState) -> Option<String> {
            Some(
                if s == state(1) {
                    "minecraft:air"
                } else if s == state(2) {
                    "create:track[shape=xo]"
                } else {
                    "minecraft:stone"
                }
                .into(),
            )
        }
        fn item_block(&self, key: ItemKey) -> Option<BlockKey> {
            self.item
                .as_ref()
                .filter(|v| v.item() == key)
                .map(|_| state(3).block())
        }
        fn block_state_default(&self, b: BlockKey) -> Option<BlockState> {
            (b == state(3).block()).then(|| state(3))
        }
    }
    impl PlayersClientBackend for World {}
    impl PlayersBackend for World {
        fn player_is_creative(&self, p: PlayerRef) -> Option<bool> {
            assert_eq!(p, self.p);
            Some(self.creative)
        }
        fn player_is_spectator(&self, p: PlayerRef) -> Option<bool> {
            assert_eq!(p, self.p);
            Some(self.spectator)
        }
    }
    impl LivingBackend for World {
        fn living_attribute_value(&self, _: LivingRef, id: &str) -> Option<f64> {
            assert_eq!(id, "minecraft:block_interaction_range");
            Some(4.5)
        }
        fn living_hand_item(&self, l: LivingRef, hand: Hand) -> Option<ItemStack> {
            assert_eq!(l, LivingRef::new(self.p.entity()));
            if hand == Hand::Main {
                self.main.clone()
            } else {
                self.item.clone()
            }
        }
    }
    impl LivingClientBackend for World {}
    impl EntitiesBackend for World {
        fn entity_pick(&self, e: EntityRef, dist: f64) -> Option<mod_api::ClipHit> {
            assert_eq!(e, self.p.entity());
            assert_eq!(dist, 4.5);
            Some(self.hit)
        }
        fn entity_view_vector(&self, e: EntityRef) -> Option<[f64; 3]> {
            assert_eq!(e, self.p.entity());
            Some([1., 0., 0.])
        }
        fn entity_position(&self, _: EntityRef) -> Option<[f64; 3]> {
            Some([self.end_x as f64, 2., 0.])
        }
    }
    impl LevelsBackend for World {
        fn dimension_key_id(&self, key: mod_api::DimensionKey) -> Option<String> {
            (key == self.l.dimension()).then(|| "minecraft:overworld".into())
        }
        fn level_fluid_state(&self, _: LevelRef, _: [i32; 3]) -> Option<mod_api::FluidState> {
            None
        }
        fn level_is_loaded(&self, l: LevelRef, pos: [i32; 3]) -> bool {
            l == self.l && self.missing != Some(pos)
        }
        fn level_block_state(&self, l: LevelRef, pos: [i32; 3]) -> Option<BlockState> {
            if l != self.l || self.missing == Some(pos) {
                return None;
            }
            self.read.borrow_mut().push(pos);
            Some(if pos == [0, 1, 0] || pos == [self.end_x, 1, 0] {
                state(2)
            } else if pos == [2, 0, 1] {
                state(3)
            } else {
                state(1)
            })
        }
        fn level_block_shape(
            &self,
            l: LevelRef,
            s: BlockState,
            pos: [i32; 3],
            kind: mod_api::BlockShapeKind,
        ) -> Option<Vec<[f64; 6]>> {
            assert_eq!(l, self.l);
            assert_eq!(s, state(3));
            assert_eq!(pos, [0, 1, 0]);
            assert_eq!(kind, mod_api::BlockShapeKind::Collision);
            Some(if self.paving_shape {
                vec![[0., 0., 0., 1., 1., 1.]]
            } else {
                vec![]
            })
        }
    }
    fn sample_world() -> (World, ItemStack, ItemStack) {
        let (mut f, track, stone) = stacks();
        let l = f.level.level();
        f.players.join(71, 19, l);
        let p = f.player(71).unwrap();
        let hit = mod_api::ClipHit {
            miss: false,
            block: [4, 1, 0],
            face: mod_api::BlockFace::Up,
            location: [4.5, 1.1, 0.5],
            world_border: false,
            inside: false,
        };
        (
            World {
                f,
                l,
                p,
                item: Some(stone.clone()),
                main: None,
                hit,
                creative: false,
                spectator: false,
                missing: None,
                end_x: 4,
                paving_shape: true,
                read: Default::default(),
            },
            track,
            stone,
        )
    }
    #[test]
    fn physical_player_pick_only_no_unbound_miss_border_fake_distant_anchor_or_creative_quote() {
        let (mut w, mut rail, stone) = sample_world();
        let (l, p) = (w.l, w.p);
        w.main = Some(rail.clone());
        assert!(quote(&w, l, p).is_none());
        let a = End::from(IVec3::new(0, 1, 0), "xo", DVec3::X).unwrap();
        package::set_component(&mut rail, FROM, Some(encode(a)));
        w.main = Some(rail.clone());
        let n = quote(&w, l, p).unwrap();
        assert_eq!(
            n.normal,
            Some(Cost {
                tracks: 3,
                pavement: 14
            })
        );
        assert_eq!(n.extended, n.normal);
        assert_eq!(n.key.off_item, "minecraft:stone");
        assert!(!n.key.off_hand);
        assert_eq!(n.key.target_shape, "xo");
        assert_eq!(w.main, Some(rail.clone()));
        assert_eq!(w.item, Some(stone));
        // None of the refused paths should inspect the scenery beyond the crosshair.
        w.read.borrow_mut().clear();
        w.creative = true;
        assert!(quote(&w, l, p).is_none());
        w.creative = false;
        w.spectator = true;
        assert!(quote(&w, l, p).is_none());
        w.spectator = false;
        w.hit.miss = true;
        assert!(quote(&w, l, p).is_none());
        w.hit.miss = false;
        w.hit.world_border = true;
        assert!(quote(&w, l, p).is_none());
        w.hit.world_border = false;
        w.missing = Some([4, 1, 0]);
        assert!(quote(&w, l, p).is_none());
        w.missing = None;
        let far = End::from(IVec3::new(44, 1, 0), "xo", DVec3::X).unwrap();
        package::set_component(&mut rail, FROM, Some(encode(far)));
        w.main = Some(rail);
        assert!(quote(&w, l, p).is_none());
        assert!(w.read.borrow().is_empty());
    }
    #[test]
    fn long_straight_actual_holder_receipt_matches_unique_occupied_bed_and_three_real_gui_stacks() {
        let (mut w, mut rail, stone) = sample_world();
        w.end_x = 22;
        w.hit.block = [22, 1, 0];
        w.hit.location = [22.5, 1.1, 0.5];
        let a = End::from(IVec3::new(0, 1, 0), "xo", DVec3::X).unwrap();
        let b = End::from(IVec3::new(22, 1, 0), "xo", DVec3::X).unwrap();
        let display_track = rail.clone(); // original icon is a clean unbound stack
        package::set_component(&mut rail, FROM, Some(encode(a)));
        w.main = Some(rail.clone());
        let notice = quote(&w, w.l, w.p).unwrap();
        let expected = Cost {
            tracks: 21,
            pavement: 68,
        };
        assert_eq!(notice.normal, Some(expected));
        assert_eq!(notice.extended, notice.normal);
        let plan = Plan::solve(a, b, false).unwrap();
        let bed = paving::plan(&w, w.l, w.p, &plan).unwrap();
        let want: std::collections::BTreeSet<_> = (0..=22)
            .flat_map(|x| (-1..=1).map(move |z| [x, 0, z]))
            .filter(|pos| *pos != [2, 0, 1])
            .collect();
        let actual: std::collections::BTreeSet<_> =
            bed.blocks.iter().map(|(q, _)| q.to_array()).collect();
        assert_eq!(actual, want);
        assert_eq!(bed.blocks.len(), want.len());
        for (held, indicators) in [
            ([21, 68], [true, true, true]),
            ([21, 67], [true, false, false]),
            ([20, 67], [false, true, true]),
        ] {
            let mut d = Draw::default();
            paint(
                &mut d,
                &rows(expected, &display_track, Some(&stone), held).unwrap(),
            );
            assert_eq!(d.stacks.len(), 3);
            for (i, (count, ok)) in [21, 64, 4].into_iter().zip(indicators).enumerate() {
                assert_eq!(
                    d.sprites[i],
                    (
                        [0., if ok { 46. } else { 68. }, 22., 22.],
                        [129. + i as f32 * 21., 141., 22., 22.]
                    )
                );
                let (item, pos, label) = &d.stacks[i];
                assert_eq!(item.count(), count);
                assert_eq!(*pos, [132. + i as f32 * 21., 144.]);
                assert_eq!(*label, (!ok).then(|| format!("§6{count}")));
                let base = if i == 0 { &display_track } else { &stone };
                assert_eq!(item.item(), base.item());
                assert!(item.same_components(base));
            }
        }
        assert_eq!(w.main.as_ref(), Some(&rail));
        assert_eq!(w.item.as_ref(), Some(&stone));
    }
    #[test]
    fn real_four_span_excludes_installed_rails_occupied_paving_and_non_colliding_offhand_without_writes()
     {
        let (mut world, _, stone) = sample_world();
        let (l, p) = (world.l, world.p);
        let (a, b) = (
            End::from(IVec3::new(0, 1, 0), "xo", DVec3::X).unwrap(),
            End::from(IVec3::new(4, 1, 0), "xo", DVec3::X).unwrap(),
        );
        let plan = Plan::solve(a, b, false).unwrap();
        // Five track cells: three missing. The original three-wide bed
        // needs 5×3 cells, minus the one already filled with its material.
        assert_eq!(
            Cost::quote(&world, l, p, &plan, ["xo", "xo"]),
            Some(Cost {
                tracks: 3,
                pavement: 14
            })
        );
        assert!(world.read.borrow().contains(&[2, 0, 1]));
        assert_eq!(world.item, Some(stone.clone()));
        world.paving_shape = false;
        assert_eq!(
            Cost::quote(&world, l, p, &plan, ["xo", "xo"]),
            Some(Cost {
                tracks: 3,
                pavement: 0
            })
        );
        world.item = None;
        assert_eq!(
            Cost::quote(&world, l, p, &plan, ["xo", "xo"]),
            Some(Cost {
                tracks: 3,
                pavement: 0
            })
        );
        world.missing = Some([3, 1, 0]);
        assert!(Cost::quote(&world, l, p, &plan, ["xo", "xo"]).is_none());
    }
}
