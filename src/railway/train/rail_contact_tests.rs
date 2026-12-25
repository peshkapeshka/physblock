//! Independent Rapier contact regressions, also checked against the installed build.

    use super::*;
    use crate::physics::{BlockSpec,Material};
    use crate::DT;
    fn blocks(n:i32)->Vec<BlockSpec>{(0..n).map(|z|BlockSpec::full(IVec3::Z*z,Material::DEFAULT)).collect()}
    fn add(s:&mut Scene,q:DVec3,n:i32)->u64{s.add_body(&blocks(n),q,DQuat::IDENTITY,DVec3::ZERO,DVec3::ZERO).unwrap()}
    #[test]
    fn edit_on_rail_still_hits_thin_static_wall_at_top_speed() {
        for reshape in [false,true] {
            let mut s=Scene::new();s.set_gravity(0.); let id=add(&mut s,DVec3::ZERO,2);s.set_track_driven(id);
            if reshape {assert!(s.set_blocks(id,&blocks(3))); assert!(s.set_blocks(id,&blocks(1)));}
            s.set_section(IVec3::ZERO,&[[3.,0.,0.,3.125,2.,5.]]);
            for _ in 0..12 {s.drive_rail_body(id,DVec3::X*40.,DVec3::ZERO,DVec3::X);s.step(DT,2);s.park_rail_body(id);}
            let p=s.pose(id).unwrap().origin;println!("thinwall {reshape}: {p:?}");assert!(p.x>=1.4 && p.x<2.12,"tunnel: {p:?}");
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
    fn two_rail_wagons_meet_before_crossing_at_head_on_speed() {
        let mut s=Scene::new();s.set_gravity(0.);
        let a=add(&mut s,DVec3::ZERO,2);let b=add(&mut s,DVec3::X*4.,2);s.set_track_driven(a);s.set_track_driven(b);
        let mut mingap=f64::INFINITY;
        for _ in 0..6 {s.drive_rail_body(a,DVec3::X*28.,DVec3::ZERO,DVec3::X);s.drive_rail_body(b,-DVec3::X*28.,DVec3::ZERO,DVec3::X);s.step(DT,2);
            let gap=s.pose(b).unwrap().origin.x-s.pose(a).unwrap().origin.x;mingap=mingap.min(gap);
            s.park_rail_body(a);s.park_rail_body(b);}
        println!("head-on min origins gap={mingap}");assert!(mingap>=0.86);
    }
