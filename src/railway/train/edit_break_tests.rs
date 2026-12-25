//! The same removal function runs on the native post-break readback and again
//! on the deferred plot event. Exactly one of them may edit a mounted carriage.
use super::*;
use mod_api::{BlockStateRecord, testing::FakeHost};

#[test]
fn mounted_glued_and_added_cells_reconcile_once_keep_train_and_persist() {
    mod_api::__private::part_tests::game_thread();
    let _phase = mod_api::__private::PhaseOwner::scope(mod_api::__private::ModPhase::World);
    const DIM: &str = "physblock:qa_edit_break_glued";
    let mut host = FakeHost::new();
    let (_, mut t) = super::tests::fixtures();
    let train = t.id;
    let c = &mut t.cars[0];
    let base = c.plot;
    // An unrelated original cell could have been mounted by a chassis.
    let unglued = IVec3::Z * 3;
    let glued = IVec3::Y;
    let intact_glue = [IVec3::X, IVec3::X + IVec3::Y];
    c.cells.extend([unglued, intact_glue[0], intact_glue[1]]);
    c.glue.push(intact_glue);
    let original = c.cells.clone();
    let add = IVec3::Y + IVec3::Z;
    let mut w = LevelWorld::new();
    let mut mounted = original.clone();
    mounted.push(add);
    let block: BlockState =
        BlockStateRecord::new(mod_api::__private::parts_installation::block_key(701), 0).into();
    let specs = mounted
        .iter()
        .map(|&local| BlockSpec {
            local,
            boxes: vec![[0., 0., 0., 1., 1., 1.]],
            material: material_for("minecraft:stone"),
        })
        .collect::<Vec<_>>();
    let id = w
        .scene
        .add_body(&specs, c.origin, c.rotation, DVec3::ZERO, DVec3::ZERO)
        .unwrap();
    w.scene.set_track_driven(id);
    c.body = Some(id);
    let visuals = mounted
        .iter()
        .map(|&local| Visual {
            local,
            state: block,
            uid: 0,
            display: None,
            slide: None,
            light: None,
        })
        .collect();
    let mut sub = SubLevel::new(visuals, DVec3::ZERO);
    sub.train = Some(train);
    sub.plot = Some(base);
    sub.plot_ready = true;
    w.subs.insert(id, sub);
    db().insert(
        DIM.into(),
        LevelTrains {
            loaded: true,
            trains: BTreeMap::from([(train, t)]),
            ..Default::default()
        },
    );
    assert!(cells::remember_added(
        &mut host,
        DIM,
        train,
        Some(id),
        base,
        add
    ));
    let rev = w.subs[&id].rev;
    assert!(
        crate::train_mining::reconcile(&mut host, DIM, &mut w, id, add, |_, _, _| false).is_none(),
        "canceled/no native mutation"
    );
    assert!(
        crate::train_mining::reconcile(&mut host, DIM, &mut w, id, original[0], |_, _, _| true)
            .is_none(),
        "bogey protected"
    );
    assert!(
        crate::train_mining::reconcile(&mut host, DIM, &mut w, id, unglued, |_, _, _| false)
            .is_none(),
        "a chassis-captured cell still requires an authenticated native break"
    );
    assert!(
        crate::train_mining::reconcile(&mut host, DIM, &mut w, id, glued, |_, _, _| false)
            .is_none(),
        "glued cell cannot change without verified native break"
    );
    assert_eq!(w.subs[&id].rev, rev);
    assert!(!cells::can_remove_editable(DIM, train + 1, id, base, glued));
    assert!(!cells::can_remove_editable(DIM, train, id, base + IVec3::X, glued));
    assert!(cells::can_remove_editable(DIM, train, id, base, glued));
    assert!(
        crate::train_mining::reconcile(&mut host, DIM, &mut w, id, glued, |_, at, _| at == base + glued)
            .is_some()
    );
    assert!(
        crate::train_mining::reconcile(&mut host, DIM, &mut w, id, glued, |_, _, _| true)
            .is_none(),
        "no double removal of a glued cell"
    );
    assert!(
        crate::train_mining::reconcile(&mut host, DIM, &mut w, id, add, |_, at, _| at == base + add)
            .is_some()
    );
    assert!(
        crate::train_mining::reconcile(&mut host, DIM, &mut w, id, add, |_, _, _| true).is_none(),
        "deferred change/replayed break"
    );
    assert_ne!(w.subs[&id].rev, rev);
    assert!(cells::removable_snapshot(DIM,train,id,base).contains(&unglued));
    assert!(crate::train_mining::reconcile(&mut host,DIM,&mut w,id,unglued,|_,at,_|at==base+unglued).is_some());
    assert!(crate::train_mining::reconcile(&mut host,DIM,&mut w,id,unglued,|_,_,_|true).is_none());
    let remaining: Vec<_> = original.into_iter().filter(|&p| p != glued && p != unglued).collect();
    assert_eq!(
        w.subs[&id]
            .visuals
            .iter()
            .map(|v| v.local)
            .collect::<Vec<_>>(),
        remaining
    );
    assert_eq!(w.scene.body_ids(), vec![id]);
    assert!(w.scene.body(id).unwrap().carried);
    assert!(!w.scene.body(id).unwrap().specs.contains_key(&add));
    assert!(!w.scene.body(id).unwrap().specs.contains_key(&glued));
    let saved = db().remove(DIM).unwrap();
    assert_eq!(saved.trains[&train].cars[0].cells, remaining);
    assert!(persist::load(&mut host, DIM));
    let restored = db().remove(DIM).unwrap();
    assert_eq!(restored.trains[&train].owner, 44);
    let c = &restored.trains[&train].cars[0];
    assert_eq!(c.cells, remaining);
    assert_eq!(c.bogeys, [IVec3::ZERO]);
    assert_eq!(c.axles.len(), 2);
    assert!(c.added.is_empty());
    assert_eq!(c.surviving_glue(), [intact_glue]);
    assert_eq!(c.glue, [[IVec3::ZERO, glued], intact_glue]);
    let positions = assemble::disassembly_positions(c, &w.scene.pose(id).unwrap())
        .collect::<HashMap<_, _>>();
    assert_eq!(positions.len(), remaining.len());
    assert!(!positions.contains_key(&(base + glued)));
}
