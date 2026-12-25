fn physblock_frame(camera: glam::DVec3, alpha: f64) {
    mod_physblock::look::frame([camera.x, camera.y, camera.z], alpha as f32);
}
