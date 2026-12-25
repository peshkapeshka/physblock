//! Read the local client's existing vanilla inventory window without opening
//! a menu, transferring stacks or asking the server for another snapshot.
use super::*;
use mod_api::__private::game::Fields;
use mod_api::MenuRef;

const INVENTORY_SLOTS: usize = 36;
const VANILLA_WINDOW_SLOTS: usize = 46;

fn menu_index(slot: u32) -> Option<usize> {
    match slot {
        0..=8 => Some(slot as usize + 36),
        9..=35 => Some(slot as usize),
        _ => None,
    }
}

fn valid_window(player: PlayerRef, menu: MenuRef, count: Option<usize>) -> bool {
    // The pinned public container_id() is server-only. Read only the window
    // discriminator on the real returned handle: no fabricated handles,
    // no access to engine memory, no stack writes.
    let fields = menu.fields();
    fields.player == player && fields.window == 0 && count == Some(VANILLA_WINDOW_SLOTS)
}

fn active_menu(h: &dyn ClientHost) -> Option<MenuRef> {
    let player = h.local_player()?;
    // Horizon 2b77287's native_menu_refs explicitly returns this local
    // handle on a client, also in Screen::Mod; the SDK doc for the accessor
    // still says it refuses clients. MenuRef::slot is a supported client read.
    let menu = player.container_menu(h)?;
    valid_window(player, menu, menu.slot_count(h)).then_some(menu)
}

fn collect_exact<T>(mut read: impl FnMut(usize) -> Option<Option<T>>) -> Option<Vec<Option<T>>> {
    (0..INVENTORY_SLOTS as u32)
        .map(|slot| read(menu_index(slot)?))
        .collect()
}

pub(super) struct Tray {
    menu: MenuRef,
    slots: Vec<Option<ItemStack>>,
}

impl Tray {
    pub fn read(h: &dyn ClientHost) -> Option<Self> {
        let menu = active_menu(h)?;
        let slots = collect_exact(|i| menu.slot(h, i))?;
        Some(Self { menu, slots })
    }

    pub fn slots(&self) -> impl Iterator<Item = (u32, &Option<ItemStack>)> {
        self.slots
            .iter()
            .enumerate()
            .map(|(i, stack)| (i as u32, stack))
    }

    pub fn current(&self, h: &dyn ClientHost, slot: u32) -> Option<Option<Compound>> {
        let menu = active_menu(h)?;
        let now = unchanged_slot(self.menu, menu, self.slots.get(slot as usize)?, || {
            menu.slot(h, menu_index(slot)?)
        })?;
        match now {
            None => Some(None),
            Some(stack) => Some(Some(sample_nbt(h, stack)?)),
        }
    }
}

fn unchanged_slot<T: PartialEq>(
    displayed_menu: MenuRef,
    current_menu: MenuRef,
    displayed: &Option<T>,
    reread: impl FnOnce() -> Option<Option<T>>,
) -> Option<Option<T>> {
    if displayed_menu != current_menu {
        return None;
    }
    let now = reread()?;
    (&now == displayed).then_some(now)
}

fn sample_nbt(h: &dyn Host, mut stack: ItemStack) -> Option<Compound> {
    stack.set_count(1).ok()?;
    let nbt = stack.to_nbt(h)?;
    Tag::Compound(nbt.clone())
        .to_network_bytes()
        .is_ok_and(|bytes| bytes.len() <= 2048)
        .then_some(nbt)
}

#[cfg(test)]
mod tests {
    use super::*;
    use mod_api::__private::game::{menu_ref, player_ref};
    use mod_api::testing::FakeHost;

    #[test]
    fn vanilla_tray_has_real_empty_cells_disjoint_from_equipment_and_crafting() {
        let mut reads = vec![];
        let slots = collect_exact(|i| {
            reads.push(i);
            Some(match i {
                36 => Some("schedule"),
                43 => Some("gearbox"),
                10 => Some("backtank"),
                34 => Some("filter"),
                _ => None,
            })
        })
        .unwrap();
        assert_eq!(reads, (36..=44).chain(9..=35).collect::<Vec<_>>());
        assert_eq!(
            slots
                .iter()
                .enumerate()
                .filter_map(|(i, s)| s.map(|x| (i, x)))
                .collect::<Vec<_>>(),
            vec![
                (0, "schedule"),
                (7, "gearbox"),
                (10, "backtank"),
                (34, "filter")
            ]
        );
        assert!(slots[1].is_none() && slots[9].is_none() && slots[35].is_none());
        assert!(collect_exact(|i| if i == 44 { None } else { Some(None::<()>) }).is_none());
        assert_eq!(menu_index(36), None);
    }

    #[test]
    fn replacing_a_window_or_stack_does_not_apply_a_stale_ghost_pick() {
        use mod_api::{EntityRef, WorldEpoch};
        let p = player_ref(EntityRef::new(WorldEpoch::new(8), 1), 12);
        let other = player_ref(EntityRef::new(WorldEpoch::new(8), 2), 13);
        let window = menu_ref(p, 0, 7);
        let new = menu_ref(p, 0, 8);
        assert!(valid_window(p, window, Some(46)));
        assert!(!valid_window(p, menu_ref(p, 2, 7), Some(46)));
        assert!(!valid_window(other, window, Some(46)));
        assert!(!valid_window(p, window, Some(45)));
        let a = Some(("minecraft:paper", "first component", 16));
        let b = Some(("minecraft:paper", "different component", 16));
        assert_eq!(unchanged_slot(window, window, &a, || Some(a)), Some(a));
        assert!(unchanged_slot(window, window, &a, || Some(b)).is_none());
        assert!(unchanged_slot(window, window, &a, || Some(None)).is_none());
        assert!(unchanged_slot(window, new, &a, || panic!("read from replacement")).is_none());
        assert_eq!(
            unchanged_slot(window, window, &None::<()>, || Some(None)),
            Some(None)
        );
    }

    #[test]
    fn ghost_keeps_components_and_only_copies_one_from_the_actual_stack() {
        mod_api::__private::initialize().unwrap();
        let _phase = mod_api::__private::PhaseOwner::scope(mod_api::__private::ModPhase::World);
        let mut h = FakeHost::new();
        h.registries
            .resolve_items([mod_api::Identifier::parse("minecraft:paper").unwrap()])
            .unwrap();
        let input = Compound::from_iter([
            ("id".into(), tag_s("minecraft:paper")),
            ("count".into(), Tag::Int(12)),
            (
                "components".into(),
                Tag::Compound(Compound::from_iter([(
                    "minecraft:custom_data".into(),
                    Tag::Compound(Compound::from_iter([(
                        "test_marker".into(),
                        tag_s("fixture-name"),
                    )])),
                )])),
            ),
        ]);
        let source = ItemStack::from_nbt(&h, &input).unwrap();
        let sample = sample_nbt(&h, source.clone()).unwrap();
        assert_eq!(source.count(), 12);
        let copy = ItemStack::from_nbt(&h, &sample).unwrap();
        assert_eq!(copy.count(), 1);
        assert!(copy.same_item(&source) && copy.same_components(&source));
        assert!(sample.contains_key(&"components".into()));
    }
}
