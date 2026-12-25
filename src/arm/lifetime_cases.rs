static LOCAL_SELECTION_SCENE: std::sync::Mutex<()> = std::sync::Mutex::new(());
use super::*;
use mod_api::prelude::*;
use mod_api::{BlockState, BlockStateRecord, Hand, ItemKey, PlayerRef};
struct ClientScene {
    f: mod_api::testing::FakeHost,
    l: LevelRef,
    p: PlayerRef,
    held: Option<ItemStack>,
    cooldown: Option<f32>,
    selected: Option<usize>,
    slots: Option<Vec<(u32, ItemStack)>>,
    at: IVec3,
}
impl Host for ClientScene {
    fn backend(&self) -> Option<mod_api::BackendRef<'_>> {
        Some(mod_api::__private::parts_installation::backend_ref(self))
    }
}
impl mod_api::prelude::LevelsClientBackend for ClientScene {
    fn level_tick_rate(&self, _: mod_api::LevelRef) -> Result<Option<f32>, mod_api::LevelReadError> {
        unreachable!()
    }
}
impl mod_api::Backend for ClientScene {}
mod_api::impl_host_areas!(ClientScene, except(block_states));
mod_api::impl_backend_areas!(ClientScene, except(keys, entities, levels, living, players));
impl ClientHost for ClientScene {}
mod_api::impl_client_host_areas!(ClientScene, except(menus, client_view));
impl ClientViewClientHost for ClientScene {
    fn local_held_stack(&self, hand: Hand) -> Option<ItemStack> {
        assert_eq!(hand, Hand::Main);
        self.held.clone()
    }
    fn local_held_cooldown_percent(&self, hand: Hand) -> Option<f32> {
        assert_eq!(hand, Hand::Main);
        self.cooldown
    }
}
impl MenusClientHost for ClientScene {
    fn local_player(&self) -> Option<PlayerRef> {
        Some(self.p)
    }
}
impl KeysBackend for ClientScene {
    fn item_key_id(&self, key: ItemKey) -> String {
        key.id(&self.f)
    }
}
impl EntitiesBackend for ClientScene {
    fn entity_level(&self, e: EntityRef) -> Option<LevelRef> {
        (e == self.p.entity()).then_some(self.l)
    }
}
impl PlayersClientBackend for ClientScene {}
impl PlayersBackend for ClientScene {
    fn player_selected_slot(&self, p: PlayerRef) -> Option<usize> {
        assert_eq!(p, self.p);
        self.selected
    }
    fn player_inventory_slots(&self, p: PlayerRef) -> Option<Vec<(u32, ItemStack)>> {
        assert_eq!(p, self.p);
        self.slots.clone()
    }
}
impl LivingClientBackend for ClientScene {}
impl LivingBackend for ClientScene {
    fn living_hand_item(&self, v: LivingRef, hand: Hand) -> Option<ItemStack> {
        if v == LivingRef::new(self.p.entity()) && hand == Hand::Main {
            self.held.clone()
        } else {
            None
        }
    }
}
impl LevelsBackend for ClientScene {
    fn level_is_loaded(&self, l: LevelRef, pos: [i32; 3]) -> bool {
        l == self.l && pos == self.at.to_array()
    }
    fn level_block_state(&self, l: LevelRef, pos: [i32; 3]) -> Option<BlockState> {
        self.level_is_loaded(l, pos).then(|| {
            BlockStateRecord::new(mod_api::__private::parts_installation::block_key(1), 0).into()
        })
    }
}
impl BlockStatesHost for ClientScene {
    fn block_state_string(&self, _: BlockState) -> Option<String> {
        Some("create:depot".to_string())
    }
}
#[test]
fn confirmed_other_tool_then_return_must_not_resurrect_unplaced_arm_point() {
    let _exclusive = LOCAL_SELECTION_SCENE
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let mut f = mod_api::testing::FakeHost::new();
    f.registries
        .resolve_items([ARM, "minecraft:iron_pickaxe"].map(|id| Identifier::parse(id).unwrap()))
        .unwrap();
    let l = f.level.level();
    f.players.join(0xa17a, 7, l);
    let p = f.player(0xa17a).unwrap();
    let arm = crate::sawing::stack_of(&f, ARM, 1).unwrap();
    let pick = crate::sawing::stack_of(&f, "minecraft:iron_pickaxe", 1).unwrap();
    let at = IVec3::new(1, 2, 3);
    let mut w = ClientScene {
        f,
        l,
        p,
        at,
        held: Some(arm.clone()),
        cooldown: Some(0.0),
        selected: Some(0),
        slots: None,
    };
    clear_client_selection();
    bind(&mut CLIENT_POINTS.lock().unwrap(), at, false);
    let frame = |w: &ClientScene| {
        client_tick_selection(w);
        crate::create_outlines::refresh_arm(w, |_| vec![[0., 0., 0., 1., 1., 1.]]);
        outlined_points(w, w.l).1
    };
    assert_eq!(frame(&w), vec![(at, true)]);
    w.held = Some(pick);
    assert!(frame(&w).is_empty());
    w.held = Some(arm);
    let actual = frame(&w);
    clear_client_selection();
    assert!(
        actual.is_empty(),
        "previous unplaced depot resurfaced after a confirmed non-arm tick: {actual:?}"
    );
}

#[test]
fn confirmed_placement_reserves_only_its_own_points_before_reequip_and_reload_consumes_once() {
    let mut h = mod_api::testing::FakeHost::new();
    let l = h.level.level();
    let owner = 0xc5a471;
    let peer = owner + 1;
    h.players.join(owner, 21, l);
    h.players.join(peer, 22, l);
    let p = h.player(owner).unwrap();
    let dim = p.dimension(&h).unwrap().to_string();
    let pos = IVec3::new(10, 20, 30);
    let a = Point {
        pos: pos + IVec3::X,
        take: true,
    };
    let b = Point {
        pos: pos + IVec3::Z,
        take: false,
    };
    let far = Point {
        pos: pos + 5 * IVec3::X,
        take: true,
    };
    let setup = |id, points: Vec<Point>| {
        SELECTIONS
            .lock()
            .unwrap()
            .get_or_insert_with(HashMap::new)
            .insert(id, (dim.clone(), points));
    };
    let get = |id| {
        SELECTIONS
            .lock()
            .unwrap()
            .as_ref()
            .and_then(|v| v.get(&id).cloned())
            .map(|(_, v)| v)
    };
    setup(owner, vec![a, far]);
    setup(peer, vec![b]);
    assert!(!reserve_placement(&mut h, p, &dim, pos, |_, _| false));
    assert_eq!(get(owner), Some(vec![a, far]));
    assert!(h.players.get(owner).unwrap().action_bar.is_empty());
    let mut stored = Compound::new();
    assert!(reserve_placement(&mut h, p, &dim, pos, |_, data| {
        stored = data;
        true
    }));
    assert!(get(owner).is_none());
    assert_eq!(get(peer), Some(vec![b]));
    assert_eq!(h.players.get(owner).unwrap().action_bar.len(), 1);
    let copy = stored.clone();
    // Rebinding before the new BE's first tick must not change its saved custody.
    setup(owner, vec![b]);
    assert_eq!(take_staged(&mut stored, &dim, pos), (true, Some(vec![a])));
    assert_eq!(take_staged(&mut stored, &dim, pos), (false, None)); // exact second read / restart
    assert_eq!(get(owner), Some(vec![b]));
    assert_eq!(get(peer), Some(vec![b]));
    for (other_dim, other_pos, peer_be) in [
        ("wrong", pos, false),
        (dim.as_str(), pos + IVec3::X, false),
        (dim.as_str(), pos, true),
    ] {
        let mut bad = copy.clone();
        if peer_be {
            crate::advancements::set_owner(&mut bad, h.player(peer).unwrap());
        }
        assert_eq!(take_staged(&mut bad, other_dim, other_pos), (true, None));
    }
    // An old owner-tagged BE (including one never ticked) cannot borrow a current selection.
    let mut legacy = Compound::new();
    crate::advancements::set_owner(&mut legacy, p);
    assert_eq!(take_staged(&mut legacy, &dim, pos), (false, None));
    assert_eq!(get(owner), Some(vec![b]));
    leave_player(owner);
    leave_player(peer);
}

#[test]
fn authoritative_hand_releases_only_owner_and_confirmed_empty_not_an_unavailable_snapshot() {
    let mut f = mod_api::testing::FakeHost::new();
    f.registries
        .resolve_items([ARM, "minecraft:iron_pickaxe"].map(|id| Identifier::parse(id).unwrap()))
        .unwrap();
    let l = f.level.level();
    f.players.join(0x60517a, 31, l);
    let p = f.player(0x60517a).unwrap();
    let arm = crate::sawing::stack_of(&f, ARM, 1).unwrap();
    let pick = crate::sawing::stack_of(&f, "minecraft:iron_pickaxe", 1).unwrap();
    let at = IVec3::new(7, 8, 9);
    let mut w = ClientScene {
        f,
        l,
        p,
        at,
        held: Some(arm.clone()),
        cooldown: Some(0.0),
        selected: Some(0),
        slots: None,
    };
    let id = p.uuid();
    let peer = id + 1;
    let attach = |u| {
        SELECTIONS
            .lock()
            .unwrap()
            .get_or_insert_with(HashMap::new)
            .insert(
                u,
                (
                    "minecraft:overworld".into(),
                    vec![Point {
                        pos: at,
                        take: true,
                    }],
                ),
            );
    };
    let has = |u| {
        SELECTIONS
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|m| m.contains_key(&u))
    };
    attach(id);
    attach(peer);
    server_tick_selection(&w, p);
    assert!(has(id));
    w.held = None;
    server_tick_selection(&w, p);
    assert!(has(id)); // missing stock slot snapshot
    w.slots = Some(vec![(0, arm)]);
    server_tick_selection(&w, p);
    assert!(has(id)); // ambiguous
    w.slots = Some(vec![(1, pick.clone())]);
    server_tick_selection(&w, p);
    assert!(!has(id)); // genuine empty
    assert!(has(peer));
    attach(id);
    w.held = Some(pick);
    server_tick_selection(&w, p);
    assert!(!has(id));
    assert!(has(peer));
    leave_player(peer);
}

#[test]
fn empty_window_hand_uses_live_window_signal_not_server_only_inventory_or_missing_session() {
    let _exclusive = LOCAL_SELECTION_SCENE
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let mut f = mod_api::testing::FakeHost::new();
    f.registries
        .resolve_items([ARM].map(|id| Identifier::parse(id).unwrap()))
        .unwrap();
    let l = f.level.level();
    f.players.join(0x7ec772, 42, l);
    let p = f.player(0x7ec772).unwrap();
    let arm = crate::sawing::stack_of(&f, ARM, 1).unwrap();
    let at = IVec3::new(3, 4, 5);
    let mut w = ClientScene {
        f,
        l,
        p,
        at,
        held: Some(arm),
        cooldown: Some(0.0),
        selected: None,
        slots: None,
    };
    clear_client_selection();
    bind(&mut CLIENT_POINTS.lock().unwrap(), at, false);
    let points = || CLIENT_POINTS.lock().unwrap().clone();
    client_tick_selection(&w);
    assert_eq!(
        points(),
        [Point {
            pos: at,
            take: true
        }]
    );
    w.held = None;
    w.cooldown = None;
    client_tick_selection(&w);
    assert_eq!(
        points(),
        [Point {
            pos: at,
            take: true
        }]
    ); // world teardown
    w.cooldown = Some(0.6);
    client_tick_selection(&w);
    assert_eq!(
        points(),
        [Point {
            pos: at,
            take: true
        }]
    ); // contradictory to empty
    w.cooldown = Some(0.0);
    client_tick_selection(&w);
    assert!(points().is_empty()); // real empty, no numbered client inventory
}
