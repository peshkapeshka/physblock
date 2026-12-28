//! Эффекты Create: частицы удара пресса (`PressingBehaviour.spawnParticles`), воздух сопла
//! (`NozzleBlockEntity.spawnParticles`) и звуки часов с кукушкой. Поведение по мотивам
//! Create (MIT, см. THIRD_PARTY_NOTICES.md); числа подобраны заново.

use super::*;
use mod_api::{ClientHost, ItemStack, ParticleKey, ParticleOptions, SoundPlay, SoundSource};
use std::sync::atomic::{AtomicU64, Ordering};

struct Keys {
    item: ParticleKey,
    poof: ParticleKey,
    block: ParticleKey,
}

static KEYS: OnceLock<Keys> = OnceLock::new();

pub(crate) fn register(r: &mut dyn Registrar) {
    let item = r.particle_key("minecraft:item");
    let poof = r.particle_key("minecraft:poof");
    let block = r.particle_key("minecraft:block");
    let _ = KEYS.set(Keys { item, poof, block });
}

static SEED: AtomicU64 = AtomicU64::new(0x9E37_79B9_7F4A_7C15);

#[cfg(test)]
thread_local! {
    static FIXTURE_ROLLS: std::cell::RefCell<Option<std::collections::VecDeque<f64>>> = const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
pub(crate) fn with_fixture_rolls<T>(rolls: &[f64], run: impl FnOnce() -> T) -> T {
    struct Restore;
    impl Drop for Restore {
        fn drop(&mut self) { FIXTURE_ROLLS.with(|q| { q.replace(None); }); }
    }
    assert!(FIXTURE_ROLLS.with(|q| q.replace(Some(rolls.iter().copied().collect())).is_none()));
    let _restore = Restore;
    let out = run();
    assert!(FIXTURE_ROLLS.with(|q| q.borrow().as_ref().is_some_and(|values| values.is_empty())), "unconsumed fixture roll");
    out
}

/// Случайное число в [0, 1).
pub(crate) fn rand() -> f64 {
    #[cfg(test)]
    if let Some(value) = FIXTURE_ROLLS.with(|q| q.borrow_mut().as_mut().map(|rolls| rolls.pop_front().expect("unexpected preview/impact RNG draw"))) {
        return value;
    }
    let mut x = SEED.load(Ordering::Relaxed);
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    SEED.store(x, Ordering::Relaxed);
    (x >> 11) as f64 / (1u64 << 53) as f64
}

/// Случайное направление на единичной сфере.
fn rand_dir() -> DVec3 {
    let z = rand() * 2.0 - 1.0;
    let a = rand() * std::f64::consts::TAU;
    let r = (1.0 - z * z).max(0.0).sqrt();
    DVec3::new(r * a.cos(), z, r * a.sin())
}

// ───────────────────────── пресс ─────────────────────────

/// Удары пресса, ждущие частиц: измерение, клетка пресса, сдвиг точки от его угла, предмет.
static HITS: Mutex<Vec<(String, IVec3, DVec3, ItemStack)>> = Mutex::new(Vec::new());

/// Пресс в `press` ударил по `stack` в точке `off` от угла своей клетки (частицы уйдут в
/// тике прессов, где известно, на каком теле пресс).
pub(crate) fn press_hit(dim: &str, press: IVec3, off: DVec3, stack: &ItemStack) {
    let Some(one) = ItemStack::new(stack.item(), 1) else { return };
    HITS.lock().unwrap_or_else(|e| e.into_inner()).push((dim.to_owned(), press, off, one));
}

/// Разослать частицы ударов в измерении `dim`; `world` переводит (клетку, сдвиг) в мир.
pub(crate) fn flush_hits(host: &mut dyn ServerHost, dim: &str, level: LevelRef, world: impl Fn(IVec3, DVec3) -> DVec3) {
    let mine: Vec<_> = {
        let mut g = HITS.lock().unwrap_or_else(|e| e.into_inner());
        let (mine, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut *g).into_iter().partition(|h| h.0 == dim);
        *g = rest;
        mine
    };
    for (_, p, off, stack) in mine {
        pressing(host, level, world(p, off), &stack, 15, 0.125, 0.125);
    }
}

// ───────────────────────── сопло ─────────────────────────

/// Клубы воздуха вокруг сопла: дует — расходятся от него, тянет — сходятся к нему.
pub(crate) fn nozzle_particles(host: &mut dyn ClientHost, nz: &crate::logistics::NozzleFlow) {
    let Some(keys) = KEYS.get() else { return };
    if nz.range < 1.0 {
        return;
    }
    // Чем дальше бьёт, тем гуще.
    let chance = (nz.range / 12.0).clamp(0.15, 0.9);
    if rand() > chance {
        return;
    }
    let dir = rand_dir();
    let speed = (nz.range * 0.02).clamp(0.04, 0.3);
    let (start, vel) = if nz.pushing {
        (nz.center + dir * (0.6 + rand() * 0.4), dir * speed)
    } else {
        (nz.center + dir * (nz.range * (0.4 + rand() * 0.3)), -dir * speed * 1.5)
    };
    host.add_particle(&ParticleOptions::simple(keys.poof), start.to_array(), vel.to_array());
}

// ───────────────────────── часы с кукушкой ─────────────────────────

/// Последний тик суток, озвученный у часов (чтобы не повторять звук).
static CUCKOO_HEARD: LazyLock<Mutex<HashMap<IVec3, i64>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

fn sound(host: &dyn ClientHost, id: &str, at: DVec3, volume: f32, pitch: f32) {
    let mut s = SoundPlay::at(id, SoundSource::Blocks, at.to_array());
    s.volume = volume;
    s.pitch = pitch;
    let _ = host.play_local_sound(&s, 0);
}

/// Звуки часов с кукушкой рядом с игроком: тиканье, бой, дверцы и фигурка — в такт
/// анимации `kinetics::cuckoo_view` (полдень — свинка, 18:32 — крипер).
/// `day` — время суток мира, `clocks` — (клетка, точка мира, скорость).
pub(crate) fn cuckoo_sounds(host: &dyn ClientHost, day: i64, clocks: &[(IVec3, DVec3, f32)]) {
    let mut heard = CUCKOO_HEARD.lock().unwrap_or_else(|e| e.into_inner());
    heard.retain(|p, _| clocks.iter().any(|c| c.0 == *p));
    let t = day.rem_euclid(24000);
    for &(p, at, speed) in clocks {
        if speed == 0.0 || heard.get(&p) == Some(&t) {
            continue;
        }
        heard.insert(p, t);
        // Тик-так: чем быстрее вал, тем чаще.
        let period = if speed.abs() > 64.0 { 8 } else { 16 };
        if t % period == 0 {
            sound(host, "minecraft:block.note_block.hat", at, 0.08, if t % (period * 2) == 0 { 1.6 } else { 1.4 });
        }
        let (pig, start) = if (6000..6100).contains(&t) { (true, 6000) } else { (false, 12534) };
        let v = t - start;
        if !(0..=100).contains(&v) {
            continue;
        }
        if v == 1 || v == 11 || v == 21 {
            sound(host, "minecraft:block.note_block.bell", at, 0.6, if v == 11 { 0.94 } else { 0.79 });
        }
        for phase in [30, 45, 60] {
            if v == phase - 5 {
                sound(host, "minecraft:block.chest.open", at, 0.25, 1.4);
            } else if v == phase {
                if pig {
                    sound(host, "minecraft:entity.pig.ambient", at, 0.5, 1.2);
                } else {
                    sound(host, "minecraft:entity.creeper.hurt", at, 0.5, 1.2);
                }
            } else if v == phase + 5 {
                sound(host, "minecraft:block.chest.close", at, 0.25, 1.4);
            }
        }
        if !pig && v == 60 {
            sound(host, "minecraft:entity.creeper.primed", at, 0.4, 1.0);
        }
    }
}

/// Крошки предмета `stack` вокруг `at`: разброс `spread`, скорость `speed`, `count` штук.
pub(crate) fn item_options(stack: &ItemStack) -> Option<ParticleOptions> {
    let mut o = ParticleOptions::simple(KEYS.get()?.item);
    o.item_stack = Some(ItemStack::new(stack.item(), 1)?);
    Some(o)
}

/// One crumb of `stack` flying with `motion`, like `Level.addParticle` on every client.
pub(crate) fn item_crumb(host: &mut dyn ServerHost, level: LevelRef, at: DVec3, stack: &ItemStack, motion: DVec3) {
    let Some(o) = item_options(stack) else { return };
    let _ = level.send_particles(host, &o, None, at.to_array(), motion.to_array(), 1.0, 0);
}

/// The same, with the pieces of the block for a block item. True for a block.
pub(crate) fn crumb(host: &mut dyn ServerHost, level: LevelRef, at: DVec3, stack: &ItemStack, motion: DVec3) -> bool {
    if is_block(&*host, stack)
        && let Some(state) = host.block_state_id(&stack.item().id(&*host))
        && let Some(keys) = KEYS.get()
    {
        return level.send_particles(host, &ParticleOptions::simple(keys.block), Some(state), at.to_array(), motion.to_array(), 1.0, 0);
    }
    item_crumb(host, level, at, stack, motion);
    false
}

pub(crate) fn is_block(host: &dyn mod_api::Host, stack: &ItemStack) -> bool {
    host.item_block(stack.item()).is_some()
}

/// `MillstoneBlockEntity.spawnParticles`, `MechanicalMixerBlockEntity.spillParticle`: a crumb on a
/// circle around `at`, pushed the way the machine turns.
pub(crate) fn swirl(host: &mut dyn ServerHost, level: LevelRef, at: DVec3, stack: &ItemStack, radius: f64, speed: f64, up: f64) {
    let (offset, motion) = swirl_path(radius, speed, up);
    item_crumb(host, level, at + offset, stack, motion);
}

/// Where such a crumb starts, from the middle, and its motion.
pub(crate) fn swirl_path(radius: f64, speed: f64, up: f64) -> (DVec3, DVec3) {
    let turn = |a: f64| DVec3::new(a.sin(), 0.0, a.cos()) * radius;
    let angle = rand() * std::f64::consts::TAU;
    let offset = turn(angle);
    let target = turn(angle + if speed > 0.0 { 25f64 } else { -25.0 }.to_radians()) + DVec3::Y * up;
    (offset, crate::potato::offset_randomly(target - offset, 1.0 / 128.0))
}

/// `PressingBehaviour.makePressingParticleEffect` (`amount` 15) and `makeCompactingParticleEffect`.
pub(crate) fn pressing(host: &mut dyn ServerHost, level: LevelRef, at: DVec3, stack: &ItemStack, amount: u32, spread: f64, up: f64) {
    for _ in 0..amount {
        let m = crate::potato::offset_randomly(DVec3::ZERO, spread);
        item_crumb(host, level, at, stack, DVec3::new(m.x, up, m.z));
    }
}

/// Урон типом Create (`CreateDamageSources`), если он есть в живом реестре
/// `minecraft:damage_type`, иначе запасным ванильным `fallback`. `EntityRef::hurt` для
/// незарегистрированного типа отвечает `Some(false)`, а не None, поэтому проверять по ответу
/// нельзя: так же неудачей отвечает и защищённая цель.
pub(crate) fn hurt_typed(
    host: &mut dyn ServerHost,
    ent: mod_api::EntityRef,
    ty: &str,
    fallback: &str,
    amount: f32,
    direct: Option<mod_api::EntityRef>,
    causing: Option<mod_api::EntityRef>,
) -> Option<bool> {
    let known = host.registry_entry("minecraft:damage_type", ty).is_some();
    ent.hurt(host, if known { ty } else { fallback }, amount, direct, causing)
}

/// Скорость сущности; игроку — через `PlayerRef::set_velocity` (у игрока движение ведёт
/// клиент, и `EntityRef::set_velocity` игроков не берёт).
pub(crate) fn set_velocity(host: &mut dyn mod_api::ServerHost, ent: mod_api::EntityRef, v: [f64; 3]) -> bool {
    if let Some(pl) = ent.uuid(host).and_then(|u| host.player(u)) {
        return pl.set_velocity(host, v);
    }
    ent.set_velocity(host, v)
}

/// Частицы сломанного блока `block` в клетке `p` (`levelEvent(2001)`; звук — его же).
pub(crate) fn block_broken(host: &mut dyn ServerHost, level: LevelRef, p: IVec3, block: &str) {
    let Some(keys) = KEYS.get() else { return };
    let Some(state) = host.block_state_id(block) else { return };
    let o = ParticleOptions::simple(keys.block);
    let _ = level.send_particles(host, &o, Some(state), (p.as_dvec3() + 0.5).to_array(), [0.25; 3], 0.05, 64);
    let _ = level.play_sound(host, "minecraft:block.netherite_block.break", (p.as_dvec3() + 0.5).to_array(), mod_api::SoundSource::Blocks, 1.0, 0.8);
}

/// Крошки блока `block` вокруг `at` (`BlockParticleOption`).
pub(crate) fn block_dust(host: &mut dyn ServerHost, level: LevelRef, at: DVec3, block: &str, spread: f64, speed: f64, count: i32) {
    let (Some(keys), Some(state)) = (KEYS.get(), host.block_state_id(block)) else { return };
    let _ = level.send_particles(host, &ParticleOptions::simple(keys.block), Some(state), at.to_array(), [spread; 3], speed, count);
}

/// `levelEvent(PARTICLES_DESTROY_BLOCK)`: частицы и звук самого блока.
pub(crate) fn destroyed(host: &mut dyn ServerHost, level: LevelRef, p: IVec3, block: &str) {
    let Some(state) = host.block_state_id(block) else { return };
    let at = (p.as_dvec3() + 0.5).to_array();
    if let Some(keys) = KEYS.get() {
        let o = ParticleOptions::simple(keys.block);
        let _ = level.send_particles(host, &o, Some(state), at, [0.25; 3], 0.05, 64);
    }
    if let Some(s) = host.block_states().sound(state) {
        crate::sounds::play(host, level, &s.break_sound, at, mod_api::SoundSource::Blocks, (s.volume + 1.0) / 2.0, s.pitch * 0.8);
    }
}

/// `FluidFX.splash`: 20 частиц блока жидкости из центра клетки (`BlockParticleOption` с её
/// блоком), разлёт до 0.25.
pub(crate) fn fluid_splash(host: &mut dyn ServerHost, level: LevelRef, p: IVec3, fluid: &str) {
    fluid_splash_at(host, level, p.as_dvec3() + 0.5, fluid);
}

pub(crate) fn fluid_splash_at(host: &mut dyn ServerHost, level: LevelRef, c: DVec3, fluid: &str) {
    let Some(keys) = KEYS.get() else { return };
    let Some(state) = host.block_state_id(fluid) else { return };
    let o = ParticleOptions::simple(keys.block);
    let _ = level.send_particles(host, &o, Some(state), [c.x, c.y, c.z], [0.125, 0.125, 0.125], 0.15, 20);
}

/// Включено ли игровое правило (`block_drops`, `entity_drops`); неизвестное считается включённым.
pub(crate) fn rule(host: &dyn mod_api::Host, level: LevelRef, name: &str) -> bool {
    level.game_rules(host).ok().is_none_or(|rules| {
        !rules.iter().any(|(id, v)| {
            id.strip_prefix("minecraft:").unwrap_or(id) == name && matches!(v, mod_api::GameRuleValue::Bool(false))
        })
    })
}
