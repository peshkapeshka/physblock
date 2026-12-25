//! Horizon 7ec3f5b: journal selection-component changes on the actual hand,
//! without removing/re-equipping its stack. No placement, stack exchange or
//! item count change is performed by these edits.
use super::*;
use mod_api::{HostTransaction, ItemPlace};

pub(crate) fn edit(
    h: &mut dyn ServerHost,
    p: PlayerRef,
    hand: Hand,
    id: &str,
    accepts: impl FnOnce(&ItemStack) -> bool,
    write: impl FnOnce(&mut ItemStack),
) -> bool {
    let place = ItemPlace::PlayerHand {
        player: p.uuid(),
        hand,
    };
    h.transaction(|h, tx| {
        let before = place.stack(h).ok_or(())?;
        if before.item().id(h) != id || !accepts(&before) {
            return Err(());
        }
        let mut matched = false;
        let ok = place.edit(h, tx, |live| {
            if *live == before {
                matched = true;
                write(live);
            }
        });
        (ok && matched).then_some(()).ok_or(())
    })
    .is_ok()
}

pub(super) fn device(
    h: &mut dyn ServerHost,
    p: PlayerRef,
    hand: Hand,
    id: &str,
    data: Option<(IVec3, bool, Option<curve_point::CurvePoint>)>,
) -> bool {
    edit(
        h,
        p,
        hand,
        id,
        |_| true,
        |st| {
            package::set_component(
                st,
                station::SELECT,
                data.map(|(pos, _, _)| Tag::IntArray(pos.to_array().to_vec())),
            );
            package::set_component(
                st,
                station::DIRECTION,
                data.map(|(_, f, _)| Tag::Byte(f as i8)),
            );
            package::set_component(
                st,
                curve_point::COMPONENT,
                data.and_then(|(rail, _, c)| c.map(|pt| Tag::Compound(pt.nbt(rail)))),
            );
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use mod_api::{prelude::PlayersHost, testing::FakeHost};

    #[test]
    fn held_component_edit_preserves_nine_items_and_other_hand_and_follows_outer_rollback() {
        let mut h = FakeHost::new();
        let ids = [ID, station::ID, operations::SIGNAL, operations::OBSERVER];
        h.registries
            .resolve_items(ids.map(|s| mod_api::Identifier::parse(s).unwrap()))
            .unwrap();
        let mut rail = crate::sawing::stack_of(&h, ID, 9).unwrap();
        package::set_component(
            &mut rail,
            "minecraft:custom_name",
            Some(Tag::String("rail fixture".into())),
        );
        let other = crate::sawing::stack_of(&h, station::ID, 3).unwrap();
        let q = IVec3::new(5, 4, 3);
        let end = End::from(q, "xo", DVec3::X).unwrap();
        let l = h.level.level();
        h.players.join(83, 14, l);
        let p = h.player(83).unwrap();
        let f = h.players.get_mut(83).unwrap();
        f.slots.insert(0, rail.clone());
        f.slots.insert(-106, other.clone());
        let before = f.slots.clone();
        let abort: Result<(), ()> = h.transaction(|h, _| {
            assert!(put_sel(h, p, Some(end)));
            assert!(device(h, p, Hand::Off, station::ID, Some((q, true, None))));
            assert_eq!(
                sel(&ItemPlace::PlayerHand {
                    player: p.uuid(),
                    hand: Hand::Main
                }
                .stack(h)
                .unwrap()),
                Some(end)
            );
            Err(())
        });
        assert!(abort.is_err());
        assert_eq!(h.players.get(83).unwrap().slots, before);
        assert!(put_sel(&mut h, p, Some(end)));
        let f = h.players.get(83).unwrap();
        assert_eq!(f.slots.get(&-106), Some(&other));
        let s = f.slots.get(&0).unwrap();
        assert_eq!(s.count(), 9);
        assert_eq!(
            package::own(s, "minecraft:custom_name"),
            package::own(&rail, "minecraft:custom_name")
        );
        assert_eq!(sel(s), Some(end));
        assert!(put_sel(&mut h, p, None));
        assert_eq!(h.players.get(83).unwrap().slots, before);
        assert!(!device(
            &mut h,
            p,
            Hand::Main,
            station::ID,
            Some((q, true, None))
        ));
        assert_eq!(h.players.get(83).unwrap().slots, before);
    }
}
