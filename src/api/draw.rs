//! Отрисовка в `block_entity_submit` аддона теми же средствами, что и у Create.

use crate::kinetics as net;
use mod_api::{BlockEntityDrawContext, Direction};
use rapier3d_f64::glamx::IVec3;
use std::sync::Mutex;

static MODELS: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());

/// Где камера в координатах клетки, которую сейчас рисуют: у блока постройки — на её участке. По ней и считайте
/// расстояние до `pos`.
pub fn camera(host: &dyn mod_api::ClientHost) -> Option<[f64; 3]> {
    crate::client::plot_camera().or_else(|| Some(host.camera()?.position))
}

/// Загрузить отдельную модель (`mymod:block/mill/head`), чтобы потом рисовать её [`model`].
/// Звать в `register` аддона. Модели деталей `KineticBlock` загружаются сами.
pub fn load_model(name: &str) {
    MODELS.lock().unwrap_or_else(|e| e.into_inner()).push(Box::leak(name.to_owned().into_boxed_str()));
}

pub(crate) fn models() -> Vec<&'static str> {
    MODELS.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Нарисовать модель как есть. Можно рисовать и модели Create из списка загруженных модом:
/// `create:block/shaft`, `create:block/shaft_half`, `create:block/cogwheel_shaftless`…
pub fn model(draw: &mut dyn BlockEntityDrawContext, name: &str) {
    crate::create::draw_model(draw, name, &[], None);
}

/// Модель, сделанная лицом вверх, — лицом в сторону `side`.
pub fn model_up(draw: &mut dyn BlockEntityDrawContext, name: &str, side: Direction) {
    let (axis, dir) = net::axis_sign(super::vec_of(side));
    crate::create::draw_model(draw, name, &net::turn_steps(net::facing_turns_up(axis, dir)), None);
}

/// Модель, сделанная лицом на юг, — лицом в сторону `side`.
pub fn model_south(draw: &mut dyn BlockEntityDrawContext, name: &str, side: Direction) {
    let (axis, dir) = net::axis_sign(super::vec_of(side));
    crate::create::draw_model(draw, name, &net::turn_steps(net::facing_turns_south(axis, dir)), None);
}

/// Дальше рисовать крутящимся вокруг середины клетки со скоростью `rpm`; отменяет
/// `draw.still()`. `pos` нужен, чтобы угол совпал с соседними валами.
pub fn spin(draw: &mut dyn BlockEntityDrawContext, axis: super::Axis, rpm: f32, pos: [i32; 3]) {
    let mut v = [0.0; 3];
    v[axis.index()] = 1.0;
    crate::create::spin(draw, v, [0.5; 3], rpm * 0.3, net::phase(net::Kind::Shaft, axis.index(), IVec3::from_array(pos)));
}

/// Модель, умноженная на цвет `0xAARRGGBB`; с прозрачностью ниже `FF` рисуется полупрозрачной.
pub fn tinted(draw: &mut dyn BlockEntityDrawContext, name: &str, argb: u32) {
    if let Some(m) = crate::create::model_ref(name) {
        let _ = draw.terrain_model_colored(m, mod_api::TerrainModelOptions::default(), argb);
    }
}

/// То же, но без затенения граней: светящиеся линзы, лампочки, экраны.
pub fn flat(draw: &mut dyn BlockEntityDrawContext, name: &str, argb: u32) {
    if let Some(m) = crate::create::model_ref(name) {
        let mut options = mod_api::TerrainModelOptions::default();
        options.shade = mod_api::TerrainShade::Off;
        let _ = draw.terrain_model_colored(m, options, argb);
    }
}
