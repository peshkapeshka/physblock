//! Create 6.0.10 (MIT): CurvedTrackInteraction, CurvedTrackDestroyPacket,
//! BezierConnection.addItemsToPlayer/spawnItems/spawnDestroyParticles.
//! Кривая ломается удержанием ЛКМ (в 8 раз медленнее рельса) и снимается Shift + ключом.
use super::*;
use crate::createui::UiMsg;
use mod_api::{InteractionKey, InteractionKeyMappingTriggeredEvent, ParticleKey, ParticleOptions};

pub(crate) const UI: u8 = 77;
/// `particle` модели рельса (`block/track/x_ortho`).
const SPRITE: &str = "create:block/palettes/stone_types/polished/andesite_cut_polished";
/// Номер трещины своего игрока: занятых сервером он не пересекает.
const BREAKER: i32 = -0x7261;

static PARTICLE: std::sync::OnceLock<ParticleKey> = std::sync::OnceLock::new();

pub(super) fn register(r: &mut dyn Registrar) {
    let _ = PARTICLE.set(r.particle_key("minecraft:block"));
}

#[derive(Default)]
struct Break {
    ticks: u32,
    timeout: u32,
    progress: f32,
    pos: Option<(LevelRef, IVec3)>,
}
static BREAK: LazyLock<Mutex<Break>> = LazyLock::new(Default::default);

fn message(a: IVec3, b: IVec3, at: DVec3, wrench: bool) -> UiMsg {
    let mut m = UiMsg::at(UI, a);
    (m.a, m.b, m.c) = (b.x, b.y, b.z);
    m.value = i32::from(wrench);
    let q = at.floor().as_ivec3();
    m.state = format!("{} {} {}", q.x, q.y, q.z);
    m
}

fn sound_source(s: &str) -> Option<IVec3> {
    let mut v = s.split(' ').map(|x| x.parse::<i32>().ok());
    let q = IVec3::new(v.next()??, v.next()??, v.next()??);
    v.next().is_none().then_some(q)
}

fn reset(host: &mut dyn ClientHost) {
    let old = std::mem::take(&mut *BREAK.lock().unwrap_or_else(|e| e.into_inner()));
    if let Some((level, p)) = old.pos {
        let _ = level.set_client_break_progress(host, BREAKER, p.to_array(), -1);
    }
}

pub(crate) fn clear() {
    *BREAK.lock().unwrap_or_else(|e| e.into_inner()) = Break::default();
}

/// `CurvedTrackInteraction.onClickInput`; рельс и устройства в руке забирает `use_on_visible_curve`.
pub(crate) fn interaction(host: &mut dyn ClientHost, e: &mut InteractionKeyMappingTriggeredEvent) -> bool {
    if e.hand != Hand::Main || !matches!(e.key, InteractionKey::Attack | InteractionKey::Use) {
        return false;
    }
    let Some(player) = host.local_player() else { return false };
    if e.key == InteractionKey::Use {
        let wrench = LivingRef::new(player.entity())
            .hand_item(&*host, Hand::Main)
            .is_some_and(|s| s.item().id(&*host) == "create:wrench");
        if !wrench || player.entity().is_shift_key_down(&*host) != Some(true) {
            return false;
        }
    }
    let Some((a, b, at)) = curve_point::hovered(&*host) else { return false };
    if e.key == InteractionKey::Use {
        crate::createui::send(message(a, b, at, true));
        reset(host);
    }
    e.swing_hand = true;
    true
}

/// `CurvedTrackInteraction.clientTick`.
pub(crate) fn tick(host: &mut dyn ClientHost) {
    let Some(player) = host.local_player() else { return clear() };
    if player.may_build(&*host) != Some(true) || player.is_spectator(&*host) == Some(true) {
        return;
    }
    let down = host.playing() && host.mapping("key.attack").ok().flatten().is_some_and(|m| m.down);
    let hit = down.then(|| curve_point::hovered(&*host)).flatten();
    let Some((a, b, at)) = hit else {
        let over = {
            let mut s = BREAK.lock().unwrap_or_else(|e| e.into_inner());
            if s.timeout == 0 {
                return;
            }
            s.timeout -= 1;
            s.timeout == 0
        };
        if over {
            reset(host);
        }
        return;
    };
    let Some(level) = player.entity().level(&*host) else { return };
    let Some(state) = level.block_state(&*host, a.to_array()) else { return reset(host) };
    if BREAK.lock().unwrap_or_else(|e| e.into_inner()).pos.is_some_and(|p| p != (level, a)) {
        // Трещина прошлой кривой не должна остаться висеть на её рельсе.
        let old = BREAK.lock().unwrap_or_else(|e| e.into_inner()).pos;
        if let Some((l, p)) = old {
            let _ = l.set_client_break_progress(host, BREAKER, p.to_array(), -1);
        }
    }
    let step = if player.is_creative(&*host) == Some(true) {
        0.125
    } else {
        crate::plotsrv::dig_delta(&*host, player, level, Some(a.to_array()), state) / 8.
    };
    let (sound, progress) = {
        let mut s = BREAK.lock().unwrap_or_else(|e| e.into_inner());
        s.pos = Some((level, a));
        let sound = s.ticks % 4 == 0;
        s.ticks += 1;
        s.timeout = 2;
        s.progress += step;
        (sound, s.progress)
    };
    if sound && let Some(k) = host.block_states().sound(state) {
        crate::createui::play(&*host, &k.hit, at.floor() + 0.5, (k.volume + 1.) / 8., k.pitch * 0.5);
    }
    if let Some(&key) = PARTICLE.get() {
        // `VecHelper.offsetRandomly`: до четверти блока по каждой оси.
        let r = || (crate::fx::rand() - 0.5) * 2. * 0.25;
        let v = at + DVec3::new(r(), r(), r());
        host.add_particle(&ParticleOptions::block(key, SPRITE.into(), 0xFF_FFFF), v.to_array(), [0.; 3]);
    }
    let _ = level.set_client_break_progress(host, BREAKER, a.to_array(), (progress * 10.) as i32 - 1);
    crate::client::request_swing();
    if progress >= 1. {
        crate::createui::send(message(a, b, at, false));
        reset(host);
    }
}

/// `CurvedTrackDestroyPacket.applySettings`.
pub(crate) fn destroy(host: &mut dyn ServerHost, level: LevelRef, p: PlayerRef, m: &UiMsg) {
    let (a, b) = (m.pos(), m.other());
    let Some(source) = sound_source(&m.state) else { return };
    if p.may_build(host) != Some(true) || p.is_spectator(host) != Some(false) {
        return;
    }
    let near = p.entity().position(host).is_some_and(|q| {
        DVec3::from_array(q).distance_squared(a.as_dvec3() + 0.5) < curve_point::range().powi(2)
    });
    if !near || !level.is_loaded(host, a.to_array()) {
        return;
    }
    let state = state_at(host, level, a);
    if block_of(&state) != ID {
        return;
    }
    let mine = saved(host, level, a);
    let Some(&(curve, _)) = mine.iter().find(|(c, primary)| *primary && c.b.pos == b) else { return };
    // Звук — у самой кривой: клиент не выбирает произвольное место.
    let mid = curve.sample(0.5).0;
    let source = if source.as_dvec3().distance(mid) <= curve.length() { source } else { mid.floor().as_ivec3() };
    let same = |c: &Curve| c.a.pos == curve.a.pos && c.b.pos == curve.b.pos;
    let left: Vec<_> = mine.into_iter().filter(|(c, _)| !same(c)).collect();
    if !remove(host, level, a, &left) {
        return;
    }
    if level.is_loaded(host, b.to_array()) && block_of(&state_at(host, level, b)) == ID {
        let left: Vec<_> = saved(host, level, b).into_iter().filter(|(c, _)| !same(c)).collect();
        remove(host, level, b, &left);
    }
    let creative = p.is_creative(host) == Some(true);
    let at = (source.as_dvec3() + 0.5).to_array();
    if m.value == 1 {
        let pitch = crate::fx::rand() as f32 * 0.5 + 0.5;
        crate::sounds::play(host, level, "create:wrench_remove", at, SoundSource::Blocks, 1., pitch);
        if !creative {
            for (key, n) in [
                (TRACK_ITEM.get(), track_cost(curve)),
                (GIRDER_ITEM.get(), if curve.girder { curve.beam_count() } else { 0 }),
            ] {
                let Some(&key) = key else { continue };
                for count in stacks(n) {
                    let Some(st) = ItemStack::new(key, count) else { continue };
                    if p.give_stack(host, st.clone()).is_err() {
                        let _ = p.drop_stack(host, st, false);
                    }
                }
            }
        }
    } else if !creative && crate::fx::rule(host, level, "block_drops") {
        for (st, v) in curve_items(curve) {
            let r = |k: f64| (crate::fx::rand() - 0.5) * 2. * k;
            let v = v + DVec3::new(r(0.125), r(0.125), r(0.125));
            let motion = [r(0.1), 0.2, r(0.1)];
            let _ = level.spawn_item_with_motion(host, v.x, v.y, v.z, st, motion, 10);
        }
    }
    particles(host, level, curve);
    if let Some(k) = host.block_state_id(&state).and_then(|s| host.block_states().sound(s)) {
        crate::sounds::play(host, level, &k.break_sound, at, SoundSource::Blocks, (k.volume + 1.) / 2., k.pitch * 0.8);
    }
}

/// `TrackBlockEntity.removeConnection`.
fn remove(h: &mut dyn ServerHost, l: LevelRef, q: IVec3, left: &[(Curve, bool)]) -> bool {
    if !save(h, l, q, left) {
        return false;
    }
    let state = state_at(h, l, q);
    if left.is_empty() && !matches!(shape(&state), "tn" | "ts" | "te" | "tw") {
        prop_write(h, l, q, &with_prop(&state, "turn", "false"));
    }
    true
}

/// `getTrackItemCost`.
fn track_cost(c: Curve) -> u32 {
    (c.count() as u32).div_ceil(2)
}

fn stacks(n: u32) -> impl Iterator<Item = u32> {
    (0..n.div_ceil(64)).map(move |i| (n - i * 64).min(64))
}

/// `spawnDestroyParticles`: по частице с обеих сторон каждого отрезка.
fn particles(host: &mut dyn ServerHost, level: LevelRef, c: Curve) {
    let Some(&key) = PARTICLE.get() else { return };
    let o = ParticleOptions::simple(key);
    let track = host.block_state_id(ID);
    let girder = host.block_state_id("create:metal_girder").filter(|_| c.girder);
    for t in c.segment_ts() {
        let (pos, dir) = c.sample(t);
        let side = up(c, t).cross(dir).normalize_or_zero();
        let pos = pos + DVec3::Y * (3. / 16.);
        for sign in [1., -1.] {
            let v = pos + side * (14. / 16. * sign);
            for (state, v) in [(track, v), (girder, v - DVec3::Y * 0.5)] {
                if state.is_some() {
                    let _ = level.send_particles(host, &o, state, v.to_array(), [0.; 3], 0., 1);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn curve() -> Curve {
        Curve::new(
            End::from(IVec3::ZERO, "xo", DVec3::X).unwrap(),
            End::from(IVec3::new(9, 0, 9), "zo", DVec3::NEG_Z).unwrap(),
        )
    }

    #[test]
    fn refund_equals_the_price_and_splits_by_stacks() {
        let c = curve();
        assert_eq!(track_cost(c) as usize, (c.count() + 1) / 2);
        assert_eq!((0..c.count()).step_by(2).count() as u32, track_cost(c), "дроп и возврат ключом равны");
        assert_eq!(stacks(130).collect::<Vec<_>>(), [64, 64, 2]);
        assert_eq!(stacks(64).collect::<Vec<_>>(), [64]);
        assert_eq!(stacks(0).count(), 0);
    }

    #[test]
    fn message_round_trips_negative_cells_and_rejects_garbage() {
        let m = message(IVec3::new(-3, 60, 4), IVec3::new(5, 61, -9), DVec3::new(-0.5, 60.9, 3.2), true);
        assert_eq!((m.pos(), m.other(), m.value), (IVec3::new(-3, 60, 4), IVec3::new(5, 61, -9), 1));
        assert_eq!(sound_source(&m.state), Some(IVec3::new(-1, 60, 3)));
        for bad in ["", "1 2", "1 2 3 4", "a b c"] {
            assert_eq!(sound_source(bad), None, "{bad}");
        }
    }
}
