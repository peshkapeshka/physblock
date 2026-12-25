//! Снаряды картофельной пушки: чем можно стрелять и выстрел из блока.

use mod_api::{ItemStack, ServerHost};
use rapier3d_f64::glamx::DVec3;

/// Свойства снаряда (`PotatoCannonProjectileType` Create).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ammo {
    pub reload_ticks: i32,
    pub damage: i32,
    /// Сколько снарядов вылетает за выстрел.
    pub split: i32,
    pub knockback: f32,
    pub velocity: f32,
    pub sound_pitch: f32,
}

/// Снаряд из предмета `item`; None — им не стреляют.
pub fn ammo(item: &str) -> Option<Ammo> {
    crate::potato::ammo_of(item)
}

/// Выстрелить предметом из точки мира `at` со скоростью `motion` (блоков за тик): вылетает
/// `split` снарядов без стрелка. `damage` — множитель урона, предмет вы забираете сами.
pub fn launch(host: &mut dyn ServerHost, dimension: &str, at: [f64; 3], motion: [f64; 3], stack: &ItemStack, damage: f32) {
    crate::potato::launch(host, dimension, DVec3::from_array(at), DVec3::from_array(motion), stack, damage);
}
