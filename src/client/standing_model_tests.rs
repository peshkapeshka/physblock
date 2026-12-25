// Tests use actual deck poses, carry/contact state and the render helper.
// The native caller merely gates perspective/passenger and adds the returned camera delta.
#[test]
fn standing_model_tracks_rotation_arc_and_distinct_clocks() {
    let _g = tests_lock();
    clear();
    on_shape(slab_msg());
    let send = |x: f64, y_rot: f64| {
        let mut p = pose_msg(x, 64.);
        (p.qy, p.qw) = (y_rot * 0.5).sin_cos();
        on_sync(SyncMsg { dim: "test".into(), train_control: None, seat: None, reset: false, removed: vec![], poses: vec![p] });
    };
    let old = [2.,65.,2.];
    send(0.,0.); let _ = carry(old,[0.;3],true,false);
    assert!(standing_model_camera_delta(old,old,0.4,0.4).is_none());
    let yaw = 0.11; send(0.25,yaw);
    let end = carry(old,[0.;3],true,false).unwrap();
    let old_vec = DVec3::from_array(old);
    let end_vec = DVec3::from_array(end);
    let mut baseline_max: f64 = 0.;
    for frame in 0..=32 {
        let a = f64::from(frame)/32.;
        // Both ordinary and intentionally distinct player/world partial ticks.
        for pa in [a, 0.25, 0.8] {
            let chord=old_vec.lerp(end_vec,pa);
            let expected = DVec3::new(0.25*a,64.,0.) + DQuat::from_rotation_y(yaw*a)*DVec3::new(2.,1.,2.);
            let delta = standing_model_camera_delta(old,end,pa,a).unwrap();
            assert!((chord-DVec3::from_array(delta)).distance(expected) < 1e-9);
            if pa == a { baseline_max=baseline_max.max(chord.distance(expected)); }
        }
    }
    assert!((baseline_max-0.004276917667).abs()<1e-7,"{baseline_max}");
    let mut stepped=end; stepped[0]+=0.08;
    assert!(standing_model_camera_delta(old,stepped,0.5,0.5).is_none());
    let mut jump=end; jump[1]+=0.4;
    assert!(standing_model_camera_delta(old,jump,0.5,0.5).is_none());
    assert!(standing_model_camera_delta(old,end,f64::NAN,0.5).is_none());
    let _=carry(jump,[0.;3],false,false);
    assert!(standing_model_camera_delta(old,end,0.5,0.5).is_none());
    clear();
}

/// Vanilla motion has no rigid-deck floor. Its trial Y is NOT the model sample:
/// the same contact correction used for the final camera must run before tick_player_model.
#[test]
fn grounded_model_samples_corrected_height_before_the_native_tick() {
    let _g=tests_lock();
    clear(); on_shape(slab_msg());
    on_sync(SyncMsg{dim:"test".into(),train_control:None,seat:None,reset:false,removed:vec![],poses:vec![pose_msg(0.,64.)]});
    let feet=[2.,65.,2.]; let _=carry(feet,[0.;3],true,false);
    for dy in [-0.0784,-0.03,-0.001] {
        let vanilla_trial = [feet[0], feet[1]+dy, feet[2]];
        let final_state=after_move_sneak(feet,true,vanilla_trial,[0.,dy,0.],false,0.6,false).unwrap();
        assert!(final_state.on_ground);
        assert!((final_state.position[1]-feet[1]).abs()<1e-9);
        // Stock 1518315c captures trial for the body, then sends the corrected feet position.
        for step in 1..=16 {
            let a=f64::from(step)/16.;
            let old_model=feet[1]+(vanilla_trial[1]-feet[1])*a;
            let corrected_model=feet[1]+(final_state.position[1]-feet[1])*a;
            assert!((old_model-corrected_model-dy*a).abs()<1e-10);
        }
    }
    clear();
}
