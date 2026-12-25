//! Клиент: то, что display-сущности тел сами не показывают, — крышки сундуков и трещины.
//!
//! Блоки тела рисуются display-сущностями. Сундук display рисует отрисовщиком блок-сущности,
//! но всегда закрытым; трещин у display нет вовсе. Сервер сообщает, какой сундук тела открыт
//! и кто какой блок тела ломает; клиент ведёт крышку как ванильный `ChestLidController`,
//! а миксины отрисовки (`src/mixins/chest_lid.rs`, `src/mixins/cracks.rs`) берут отсюда
//! раскрытие крышки и трещины с позой тела.

use crate::client;
use mod_api::PayloadCodec;
use rapier3d_f64::glamx::{DVec3, IVec3};
use std::collections::HashMap;
use std::sync::Mutex;

/// Сундук тела открыт или закрыт (сервер → клиент).
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct LidMsg {
    pub dim: String,
    pub body: i64,
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub open: bool,
}

/// Трещина на блоке тела (сервер → клиент): стадия 0..9, иначе трещины нет.
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct CrackMsg {
    pub dim: String,
    /// Кто ломает: у каждого ломающего своя трещина.
    pub breaker: i64,
    pub body: i64,
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub stage: i32,
    /// Доля блока за тик, с которой его ломают (клиент ломающего предсказывает конец).
    pub rate: f32,
    /// Блок, на котором трещина (`minecraft:stone`, `minecraft:chest[facing=north,...]`).
    pub state: String,
}

/// `ChestLidController`: крышка открывается и закрывается на 0.1 за тик.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Lid {
    open: bool,
    old: f32,
    now: f32,
}

impl Lid {
    fn tick(&mut self) {
        self.old = self.now;
        self.now = if self.open { (self.now + 0.1).min(1.0) } else { (self.now - 0.1).max(0.0) };
    }
    fn at(&self, partial: f32) -> f32 {
        self.old + (self.now - self.old) * partial
    }
}

#[derive(Clone, Debug)]
struct Crack {
    body: u64,
    cell: IVec3,
    stage: u32,
    state: String,
    at: std::time::Instant,
}

#[derive(Default)]
struct Look {
    lids: HashMap<(u64, IVec3), Lid>,
    cracks: HashMap<i64, Crack>,
    camera: [f64; 3],
    partial: f32,
}

static LOOK: Mutex<Option<Look>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut Look) -> R) -> R {
    let mut g = LOOK.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Look::default))
}

pub fn clear() {
    with(|l| {
        l.lids.clear();
        l.cracks.clear();
    });
}

pub fn on_lid(msg: LidMsg) {
    if !client::in_dim(&msg.dim) {
        return;
    }
    with(|l| l.lids.entry((msg.body as u64, IVec3::new(msg.x, msg.y, msg.z))).or_default().open = msg.open);
}

pub fn on_crack(msg: CrackMsg) {
    if !client::in_dim(&msg.dim) {
        return;
    }
    if (0..10).contains(&msg.stage) && msg.rate > 0.0 && client::stale_own_crack(msg.body as u64, IVec3::new(msg.x, msg.y, msg.z)) {
        return;
    }
    if (0..10).contains(&msg.stage) {
        client::set_mine_rate(msg.body as u64, IVec3::new(msg.x, msg.y, msg.z), msg.rate);
    }
    with(|l| {
        if (0..10).contains(&msg.stage) {
            l.cracks.insert(
                msg.breaker,
                Crack {
                    body: msg.body as u64,
                    cell: IVec3::new(msg.x, msg.y, msg.z),
                    stage: msg.stage as u32,
                    state: msg.state,
                    at: std::time::Instant::now(),
                },
            );
        } else {
            l.cracks.remove(&msg.breaker);
        }
    });
}

/// Тик клиента: крышки едут, закрытые забываются; трещины без обновления 20 с гаснут
/// (как ванильные через 400 тиков).
pub fn tick() {
    with(|l| {
        for lid in l.lids.values_mut() {
            lid.tick();
        }
        l.lids.retain(|_, lid| lid.open || lid.now > 0.0 || lid.old > 0.0);
        l.cracks.retain(|_, c| c.at.elapsed().as_secs() < 20);
    });
}

/// Начало сборки геометрии кадра: камера и доля тика.
pub fn frame(camera: [f64; 3], partial: f32) {
    with(|l| {
        l.camera = camera;
        l.partial = partial;
    });
}

/// Камера кадра и доля тика (что запомнил `frame`).
pub fn camera() -> ([f64; 3], f32) {
    with(|l| (l.camera, l.partial))
}

/// Раскрытие крышки сундука, чей display рисуется с центром `center` (относительно камеры
/// кадра). 0 — у тел нет открытого сундука в этом месте.
pub fn lid_at(center: [f32; 3]) -> f32 {
    let drawing = client::drawing();
    with(|l| {
        if l.lids.is_empty() {
            return 0.0;
        }
        if let Some(d) = drawing {
            return l.lids.get(&d).map_or(0.0, |lid| lid.at(l.partial));
        }
        let p = DVec3::new(center[0] as f64, center[1] as f64, center[2] as f64) + DVec3::from_array(l.camera);
        let mut best = (0.75, 0.0);
        for (&(body, cell), lid) in &l.lids {
            let Some(pose) = client::body_pose(body) else { continue };
            let d = pose.to_world(cell.as_dvec3() + 0.5).distance(p);
            if d < best.0 {
                best = (d, lid.at(l.partial));
            }
        }
        best.1
    })
}

/// Трещина для отрисовки: блок, стадия и где он сейчас — угол клетки относительно камеры
/// и поворот тела.
#[derive(Clone, Debug)]
pub struct CrackDraw {
    pub state: String,
    pub stage: u32,
    pub corner: [f32; 3],
    /// Кватернион xyzw.
    pub rotation: [f32; 4],
}

pub fn cracks() -> Vec<CrackDraw> {
    with(|l| {
        let camera = DVec3::from_array(l.camera);
        l.cracks
            .values()
            .filter_map(|c| {
                let pose = client::frame_pose(c.body, l.partial as f64)?;
                let corner = pose.to_world(c.cell.as_dvec3()) - camera;
                if corner.length_squared() > 1024.0 {
                    return None;
                }
                let q = pose.rotation;
                Some(CrackDraw {
                    state: c.state.clone(),
                    stage: c.stage,
                    corner: corner.as_vec3().to_array(),
                    rotation: [q.x as f32, q.y as f32, q.z as f32, q.w as f32],
                })
            })
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lid_opens_and_closes_like_vanilla() {
        let mut lid = Lid { open: true, ..Default::default() };
        for _ in 0..10 {
            lid.tick();
        }
        assert_eq!(lid.now, 1.0);
        assert!((lid.at(0.5) - 0.95).abs() < 1e-6);
        lid.open = false;
        lid.tick();
        assert!((lid.now - 0.9).abs() < 1e-6);
    }
}
