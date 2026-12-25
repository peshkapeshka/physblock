//! Create 6.0.10 (MIT): ContraptionCollider.handleDamageFromTrain, TrainCollisionPacket,
//! AbstractContraptionEntity.canCollideWith. Игрока, как в Create, проверяет его клиент
//! (`client::carry`), остальных — сервер.
use super::*;
use crate::walk;
use mod_api::{MobCategory, PayloadCodec, SoundSource, ToServer};

/// Медленнее поезд никого не ранит (блоков за тик).
pub(crate) const MIN_SPEED: f64 = 0.35;

#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub(crate) struct Message {
    pub(crate) body: i64,
    /// Ход игрока в миг удара.
    pub(crate) x: f64,
    pub(crate) y: f64,
    pub(crate) z: f64,
}
pub(crate) static PACKET: OnceLock<ToServer<Message>> = OnceLock::new();
static PLAYER_HITS: Mutex<Vec<(PlayerRef, Message)>> = Mutex::new(Vec::new());

pub(crate) fn queue(p: PlayerRef, m: Message) {
    let mut q = PLAYER_HITS.lock().unwrap_or_else(|e| e.into_inner());
    if q.len() < 256 {
        q.push((p, m));
    }
}

/// Урон и новая скорость сбитого; None — удар слабый.
fn blow(train: DVec3, own: DVec3, monster: bool) -> Option<(f32, DVec3)> {
    let diff = train - own;
    if diff.length() <= MIN_SPEED || train.length() <= MIN_SPEED {
        return None;
    }
    let damage = diff.length() * if monster { 2. } else { 1. };
    let v = own + (train.with_y(0.).normalize_or_zero() + DVec3::Y * 0.25) * (damage * 4.) + diff;
    Some(((damage * 16.) as i32 as f32, v.clamp(DVec3::splat(-3.), DVec3::splat(3.))))
}

fn hit(h: &mut dyn ServerHost, l: LevelRef, e: EntityRef, driver: Option<Driver>, damage: f32, v: DVec3) {
    crate::fx::hurt_typed(h, e, "create:run_over", "minecraft:generic", damage, None, None);
    if let Some(at) = e.position(h) {
        let _ = l.play_sound(h, "minecraft:entity.player.attack.crit", at, SoundSource::Neutral, 1., 0.75);
    }
    if h.living(e).is_some_and(|x| x.health(h).is_some_and(|x| x <= 0.)) {
        // Сбил насмерть тот, кто сейчас за пультом.
        if let Some(p) = driver.and_then(|d| h.player(d.player).filter(|p| controls::peer(d, *p))) {
            crate::advancements::award(h, p, crate::advancements::Builtin::TrainRoadkill);
        }
    } else {
        crate::fx::set_velocity(h, e, v.to_array());
    }
}

fn hittable(h: &dyn Host, e: EntityRef) -> bool {
    let id = e.kind(h).map(|k| k.id(h).to_string()).unwrap_or_default();
    (h.living(e).is_some() || id.ends_with("_boat") || id.ends_with("_raft") || id.ends_with("minecart"))
        && id != "minecraft:player"
        && e.on_ground(h) == Some(true)
        && e.is_passenger(h) != Some(true)
        // Невидимые опоры сидений.
        && !(id == crate::seat::KIND && (e.is_vehicle(h) == Some(true) || e.tags(h).is_some_and(|t| !t.is_empty())))
}

/// После шага физики (`trainsCauseDamage`): `before` — позы тел до него.
pub(crate) fn tick(h: &mut dyn ServerHost, l: LevelRef, dim: &str, w: &LevelWorld, before: &HashMap<u64, BodyPose>) {
    if !cfg::TRAINS_CAUSE_DAMAGE.get() {
        PLAYER_HITS.lock().unwrap_or_else(|e| e.into_inner()).clear();
        return;
    }
    let ghosts = halves::ghosts(dim);
    let cars: Vec<(u64, Option<Driver>, f64)> = {
        let all = db();
        let real = transfer::cars_in(&all, dim)
            .filter(|(t, ..)| !journal::frozen(dim, t.id))
            .filter_map(|(t, c, home)| Some((c.body_in(home)?, t.driver, t.speed)));
        // Половины вагонов, вышедшие из портала.
        let half = ghosts.iter().filter_map(|g| {
            let t = all.values().find_map(|l| l.trains.get(&g.train))?;
            Some((g.id, t.driver, t.speed))
        });
        real.chain(half).collect()
    };
    let ghost = |body: u64| ghosts.iter().find(|g| g.id == body);
    let poses = |body: u64| match ghost(body) {
        Some(g) => Some((g.prev, g.pose)),
        None => Some((*before.get(&body)?, w.scene.pose(body)?)),
    };
    let motion = |body: u64| poses(body).map(|(a, b)| (b.origin - a.origin, b));
    let shape_of = |body: u64| match ghost(body) {
        Some(g) => Some(&g.shape),
        None => w.subs.get(&body)?.shape.as_ref().map(|s| &s.1),
    };
    // Перестановка ключом — не ход: ход вагона не бывает заметно больше скорости поезда.
    let real = |m: DVec3, speed: f64| m.length() > MIN_SPEED && m.length() <= speed.abs() + 1.;
    for &(body, driver, speed) in &cars {
        let Some((m, pose)) = motion(body).filter(|x| real(x.0, speed)) else { continue };
        let Some(shape) = shape_of(body) else { continue };
        let (lo, hi) = shape.world_aabb(&pose);
        for e in l.entities_in(h, (lo - 1.).to_array(), (hi + 1.).to_array()).unwrap_or_default() {
            if !hittable(h, e) {
                continue;
            }
            let (Some(at), Some([width, height])) = (e.position(h).map(DVec3::from_array), e.dimensions(h)) else { continue };
            let size = walk::Size { half: width / 2., height };
            let Some((prev, _)) = poses(body) else { continue };
            if walk::rests_on_box(shape, &prev, at, size, 0.1)
                || walk::rests_on_box(shape, &pose, at, size, 0.1)
                || !walk::overlaps_box(shape, &pose, at, size)
            {
                continue;
            }
            let own = e.velocity(h).map_or(DVec3::ZERO, DVec3::from_array);
            let monster = e.classification(h) == Some(MobCategory::Monster);
            if let Some((damage, v)) = blow(m, own, monster) {
                hit(h, l, e, driver, damage, v);
            }
        }
    }
    let hits: Vec<_> = {
        let mut q = PLAYER_HITS.lock().unwrap_or_else(|e| e.into_inner());
        let (mine, rest) = std::mem::take(&mut *q).into_iter().partition(|(p, _)| p.entity().level(h) == Some(l));
        *q = rest;
        mine
    };
    for (p, msg) in hits {
        // Клиент видит вагон на тик-два позже: сверяем скорость поезда, а не точный ход.
        let Some(&(body, driver, speed)) = cars.iter().find(|c| c.0 as i64 == msg.body) else { continue };
        let own = DVec3::new(msg.x, msg.y, msg.z);
        if speed.abs() <= MIN_SPEED || !own.is_finite() || p.is_creative(h) != Some(false) || p.is_spectator(h) != Some(false) {
            continue;
        }
        let Some((m, pose)) = motion(body) else { continue };
        let Some(shape) = shape_of(body) else { continue };
        let Some(at) = p.entity().position(h).map(DVec3::from_array) else { continue };
        let (lo, hi) = shape.world_aabb(&pose);
        if at.cmplt(lo - 6.).any() || at.cmpgt(hi + 6.).any() {
            continue;
        }
        let m = if real(m, speed) { m } else { m.normalize_or_zero() * speed.abs() };
        if let Some((damage, v)) = blow(m, own.clamp_length_max(1.), false) {
            hit(h, l, p.entity(), driver, damage, v);
        }
    }
}

#[test]
fn blow_matches_create_numbers() {
    assert!(blow(DVec3::X * 0.35, DVec3::ZERO, false).is_none());
    // Игрок убегает от поезда почти с его скоростью.
    assert!(blow(DVec3::X * 0.5, DVec3::X * 0.3, false).is_none());
    let (d, v) = blow(DVec3::X * 0.5, DVec3::ZERO, false).unwrap();
    assert_eq!(d, 8.);
    assert!((v - DVec3::new(2.5, 0.5, 0.)).length() < 1e-9);
    let (d, v) = blow(DVec3::X, DVec3::ZERO, true).unwrap();
    assert_eq!(d, 32.);
    assert_eq!(v, DVec3::new(3., 2., 0.));
}
