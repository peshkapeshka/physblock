//! Read-only stock inventory route on Horizon. Use the live screen's
//! menu and its own cursor hit, rather than guessing a GUI grid or using
//! inventory slot numbers for a chest. Creative has no addressable MenuRef.
use crate::ponder_hover::{Hover, Parent, subject};
use mod_api::{ClientHost, ItemStack};

pub(crate) fn target(
    host: &dyn ClientHost,
    parent: Parent,
    shown: Option<&ItemStack>,
) -> Option<Hover> {
    if parent.creative_tab.is_some() {
        return None;
    }
    let menu = host.screen_menu()?;
    // Read both from the same handle; hidden, replaced and stale menu refs
    // are rejected by the engine. None means unavailable, not an empty cursor.
    let slot = menu.hovered_slot(host)?;
    let stack = menu.slot(host, slot)??;
    exact(parent, slot, &stack, shown, |s| subject(&s.item().id(host)))
}
fn exact<T: PartialEq>(
    parent: Parent,
    slot: usize,
    stack: &T,
    shown: Option<&T>,
    route: impl FnOnce(&T) -> Option<&'static str>,
) -> Option<Hover> {
    if shown.is_some_and(|s| s != stack) {
        return None;
    }
    Some(Hover {
        parent,
        slot,
        subject: route(stack)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_cursor_stack_component_and_count_are_not_interchangeable() {
        let p = Parent {
            epoch: 31,
            window: 7,
            generation: 15,
            creative_tab: None,
        };
        let a = ("create:stressometer", 2, "component 1");
        let route = |s: &(&str, u32, &str)| subject(s.0);
        assert_eq!(
            exact(p, 38, &a, Some(&a), route),
            Some(Hover {
                parent: p,
                slot: 38,
                subject: "create:stressometer"
            })
        );
        assert_eq!(exact(p, 38, &a, None, route).unwrap().slot, 38);
        for b in [
            ("create:stressometer", 1, "component 1"),
            ("create:stressometer", 2, "component 2"),
            ("create:speedometer", 2, "component 1"),
        ] {
            assert_eq!(exact(p, 38, &a, Some(&b), route), None);
        }
        let x = ("minecraft:stone", 2, "component 1");
        assert_eq!(exact(p, 38, &x, Some(&x), route), None);
    }
}

#[cfg(test)]
mod sdk {
    use super::*;
    use mod_api::__private::game::{menu_ref, player_ref};
    use mod_api::prelude::{
        ItemsHost, KeysBackend, MenusBackend, MenusClientBackend, MenusClientHost,
    };
    use mod_api::testing::FakeHost;
    use mod_api::{Backend, BackendRef, EntityRef, Host, Identifier, ItemKey, MenuRef, WorldEpoch};
    use std::cell::Cell;
    struct ReadHost {
        base: FakeHost,
        shown: Option<MenuRef>,
        current: MenuRef,
        pointer: Option<usize>,
        content: Option<ItemStack>,
        reads: Cell<usize>,
    }
    impl Host for ReadHost {
        fn backend(&self) -> Option<BackendRef<'_>> {
            Some(mod_api::__private::parts_installation::backend_ref(self))
        }
    }
    impl ClientHost for ReadHost {}
    impl Backend for ReadHost {}
    mod_api::impl_host_areas!(ReadHost);
    mod_api::impl_client_host_areas!(ReadHost, except(menus));
    mod_api::impl_backend_areas!(ReadHost, except(menus, keys));
    impl MenusClientHost for ReadHost {
        fn screen_menu(&self) -> Option<MenuRef> {
            self.shown
        }
    }
    impl MenusClientBackend for ReadHost {
        fn menu_hovered_slot(&self, m: MenuRef) -> Option<usize> {
            (m == self.current).then_some(())?;
            self.pointer
        }
    }
    impl MenusBackend for ReadHost {
        fn menu_slot(&self, m: MenuRef, i: usize) -> Option<Option<ItemStack>> {
            assert_eq!(Some(i), self.pointer);
            self.reads.set(self.reads.get() + 1);
            (m == self.current).then(|| self.content.clone())
        }
    }
    impl KeysBackend for ReadHost {
        fn item_key_id(&self, k: ItemKey) -> String {
            k.id(&self.base)
        }
    }
    #[test]
    fn real_api_hits_only_live_visible_normal_menu_slot_and_compares_full_stack() {
        mod_api::__private::initialize().unwrap();
        let _world = mod_api::__private::PhaseOwner::scope(mod_api::__private::ModPhase::World);
        let mut base = FakeHost::new();
        let id = Identifier::parse("create:large_water_wheel").unwrap();
        base.registries.resolve_items([id.clone()]).unwrap();
        let a = ItemStack::new(base.item_key(&id).unwrap(), 3).unwrap();
        let player = player_ref(EntityRef::new(WorldEpoch::new(11), 7), 42);
        let m = menu_ref(player, 7, 16);
        let p = Parent {
            epoch: 11,
            window: 7,
            generation: 16,
            creative_tab: None,
        };
        let mut h = ReadHost {
            base,
            shown: Some(m),
            current: m,
            pointer: Some(38),
            content: Some(a.clone()),
            reads: Cell::new(0),
        };
        let auth = Hover {
            parent: p,
            slot: 38,
            subject: "create:large_water_wheel",
        };
        assert_eq!(target(&h, p, Some(&a)), Some(auth));
        assert_eq!(target(&h, p, None), Some(auth));
        let mut wrong = a.clone();
        wrong.set_count(1).unwrap();
        assert_eq!(target(&h, p, Some(&wrong)), None);
        let mut wrong = a.clone();
        wrong.set_damage(1);
        assert_eq!(target(&h, p, Some(&wrong)), None);
        h.content = None;
        assert_eq!(target(&h, p, None), None);
        let total = h.reads.get();
        h.pointer = None;
        assert_eq!(target(&h, p, None), None);
        h.pointer = Some(38);
        h.shown = Some(menu_ref(player, 7, 15));
        assert_eq!(target(&h, p, None), None);
        h.shown = None;
        assert_eq!(target(&h, p, None), None);
        h.shown = Some(m);
        assert_eq!(
            target(
                &h,
                Parent {
                    creative_tab: Some(1),
                    ..p
                },
                None
            ),
            None
        );
        assert_eq!(h.reads.get(), total);
    }
}
