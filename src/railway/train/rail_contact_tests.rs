//! Independent Rapier contact regressions, also checked against the installed build.

    use super::*;
    use crate::physics::{BlockSpec,Material};
    use crate::DT;
    fn blocks(n:i32)->Vec<BlockSpec>{(0..n).map(|z|BlockSpec::full(IVec3::Z*z,Material::DEFAULT)).collect()}
    fn add(s:&mut Scene,q:DVec3,n:i32)->u64{s.add_body(&blocks(n),q,DQuat::IDENTITY,DVec3::ZERO,DVec3::ZERO).unwrap()}
    #[test]
    fn rail_wagon_passes_a_static_wall_even_after_edits() {
        for reshape in [false,true] {
            let mut s=Scene::new();s.set_gravity(0.); let id=add(&mut s,DVec3::ZERO,2);s.set_track_driven(id);
            if reshape {assert!(s.set_blocks(id,&blocks(3))); assert!(s.set_blocks(id,&blocks(1)));}
            s.set_section(IVec3::ZERO,&[[3.,0.,0.,3.125,2.,5.]]);
            for _ in 0..12 {s.drive_rail_body(id,DVec3::X*40.,DVec3::ZERO,DVec3::X);s.step(DT,2);s.park_rail_body(id);}
            let p=s.pose(id).unwrap().origin;println!("thinwall {reshape}: {p:?}");assert!((p.x-24.).abs()<1e-6,"stopped by the world: {p:?}");
        }
    }
    #[test]
    fn rail_receives_impulse_from_free_body_then_free_control() {
        for rail in [false,true] {
            let mut s=Scene::new();s.set_gravity(0.);
            let id=add(&mut s,DVec3::X*3.,1);if rail{s.set_track_driven(id);s.drive_rail_body(id,DVec3::ZERO,DVec3::ZERO,DVec3::X);}
            let projectile=add(&mut s,DVec3::ZERO,1);s.set_velocity(projectile,DVec3::X*13.,DVec3::ZERO);
            let mut max=0f64;
            for _ in 0..12 {s.step(DT,2);max=max.max(s.linvel(id).x);}
            let x=s.pose(id).unwrap().origin.x;println!("receiver rail={rail} maxv={max} x={x}");assert!(max>1. && x>3.1);
        }
    }
    #[test]
    fn rail_wagons_leave_collisions_to_the_track_crash() {
        let mut s=Scene::new();s.set_gravity(0.);
        let a=add(&mut s,DVec3::ZERO,2);let b=add(&mut s,DVec3::X*4.,2);s.set_track_driven(a);s.set_track_driven(b);
        // Удар поездов решает `crash::resolve` по рельсам, а соседние вагоны на кривой друг друга не держат.
        for _ in 0..6 {s.drive_rail_body(a,DVec3::X*28.,DVec3::ZERO,DVec3::X);s.drive_rail_body(b,-DVec3::X*28.,DVec3::ZERO,DVec3::X);s.step(DT,2);
            s.park_rail_body(a);s.park_rail_body(b);}
        assert!((s.pose(a).unwrap().origin.x-8.4).abs()<1e-6 && (s.pose(b).unwrap().origin.x+4.4).abs()<1e-6);
    }
    /// Вагон касается земли брюхом и задевает склон на повороте: Create проводит его сквозь блоки
    /// (`supportsTerrainCollision` верно только для поступательных построек).
    #[test]
    fn terrain_neither_stops_nor_shakes_a_wagon() {
        let mut s=Scene::new();s.set_gravity(0.);
        let id=add(&mut s,DVec3::ZERO,4);s.set_track_driven(id);
        s.set_section(IVec3::ZERO,&[[0.,-1.,0.,16.,0.,16.],[3.,0.,2.,5.,1.,6.]]);
        for edit in [false,true] {
            if edit {assert!(s.set_blocks(id,&blocks(3)));}
            for _ in 0..30 {
                let start=s.pose(id).unwrap();
                let (go,turn)=(DVec3::X*0.2,DVec3::Y*0.03);
                s.drive_rail_body(id,go/DT,turn/DT,DVec3::X);
                s.step(DT,crate::SUBSTEPS);
                let f=solved_fraction(start,s.pose(id).unwrap(),go,turn);
                s.park_rail_body(id);
                assert_eq!(f,1.,"at {:?}",start.origin);
            }
        }
    }
    /// Запись поворота меняет знак (`q` и `-q` — одно и то же): это не полный оборот за тик.
    #[test]
    fn a_flipped_quaternion_is_not_a_full_turn() {
        let q=DQuat::from_rotation_y(1.5707);
        let next=DQuat::from_rotation_y(1.5708);
        for (a,b) in [(q,next),(q,-next),(-q,next)] {
            assert!((crate::shape::turn_between(a,b)-DVec3::Y*1e-4).length()<1e-9);
        }
        let mut s=Scene::new();
        let id=add(&mut s,DVec3::ZERO,4);s.set_track_driven(id);
        s.set_pose(id,DVec3::ZERO,q);
        let start=s.pose(id).unwrap();
        let (go,turn)=(DVec3::X*0.26,crate::shape::turn_between(start.rotation,-next));
        s.drive_rail_body(id,go/DT,turn/DT,DVec3::X);
        s.step(DT,crate::SUBSTEPS);
        assert_eq!(solved_fraction(start,s.pose(id).unwrap(),go,turn),1.);
    }
