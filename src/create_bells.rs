//! Create 6.0.10 (MIT): AbstractBellBlock, AbstractBellBlockEntity,
//! PeculiarBellBlock, HauntedBellBlock, HauntedBellBlockEntity, BellRenderer,
//! HauntedBellPulser, SoulPulseEffect/Handler, SoulParticle. Vanilla mount/
//! attachment updates stay native; only these two IDs replace vanilla ring.
use super::*;
use crate::kinetics::{block_of, prop};
use mod_api::{
    BlockEntityPart, BlockPart, BlockUpdateFlags, Compound, InteractionResult, LightLayer,
    ParticleOptions, RandomSource, SoundSource, Tag,
};
use std::collections::{BTreeMap, HashSet};
use std::sync::{Arc, LazyLock, OnceLock};

pub(crate) const PECULIAR: &str = "create:peculiar_bell";
pub(crate) const HAUNTED: &str = "create:haunted_bell";
const SOUND: [&str; 2] = ["create:peculiar_bell_use", "create:haunted_bell_use"];
const MODEL: [&str; 2] = ["create:block/peculiar_bell", "create:block/haunted_bell"];
const TICK: &str = "PbBellAt";
const RING: &str = "PbBellSide";
const RING_TICKS: i64 = 74;
pub(crate) const RECHARGE: i64 = 65;
const EFFECT: i64 = 20;
const SOUL: &str = "create:soul";
const WARMUP: i64 = 10;
static PARTICLES: OnceLock<[mod_api::ParticleKey; 3]> = OnceLock::new();
static QUEUED: LazyLock<Mutex<HashMap<String, BTreeMap<[i32; 3], u8>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
static PLAYER: LazyLock<Mutex<HashMap<PlayerRef, (LevelRef, i64, i64)>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
static PULSES: Mutex<Vec<(LevelRef, Pulse)>> = Mutex::new(Vec::new());
// Part registration emits both listeners for the two actual block entities.
struct Bell;

pub(crate) fn register(r: &mut dyn Registrar) {
    let _ = PARTICLES
        .set(["minecraft:soul", "minecraft:soul_fire_flame", SOUL].map(|s| r.particle_key(s)));
    for id in [PECULIAR, HAUNTED] {
        let ty = r.block_entity_type(id).blocks(&[id]).build();
        if let Err(err) = r.block_entity_part(&ty, Bell) {
            eprintln!("physblock: custom bell part {id}: {err:?}");
        }
    }
}
fn bell(s: &str) -> bool {
    matches!(block_of(s), PECULIAR | HAUNTED)
}
fn facing(s: &str) -> IVec3 {
    transport::facing_vec(s).unwrap_or(IVec3::Z)
}
fn wall(s: &str) -> bool {
    matches!(prop(s, "attachment"), Some("single_wall" | "double_wall"))
}
fn clockwise(d: IVec3) -> IVec3 {
    IVec3::new(-d.z, 0, d.x)
}
fn proper(s: &str, d: IVec3, dy: f64) -> bool {
    if !bell(s) || d.y != 0 || d == IVec3::ZERO || dy > 0.8124 {
        return false;
    }
    ((facing(s).x != 0) == (d.x != 0)) != wall(s)
}
fn age(n: &Compound, t: i64) -> Option<i64> {
    let Tag::Long(start) = n.get(&TICK.into())? else {
        return None;
    };
    Some(t.saturating_sub(*start).max(0))
}
fn can_ring(h: &dyn Host, l: LevelRef, p: [i32; 3], s: &str) -> bool {
    block_of(s) != HAUNTED
        || h.block_entity(l, p)
            .and_then(|b| b.data(h))
            .and_then(|nbt| age(&nbt, l.game_time(h)?))
            .is_none_or(|a| a >= RECHARGE)
}
pub(crate) fn takes(
    h: &dyn Host,
    l: LevelRef,
    p: PlayerRef,
    s: &str,
    c: &mod_api::BlockClick<'_>,
) -> bool {
    c.stack
        .is_none_or(|_| p.entity().is_shift_key_down(h) != Some(true))
        && proper(
            s,
            IVec3::from_array(c.hit.face),
            c.hit.point[1] - f64::from(c.pos[1]),
        )
        && can_ring(h, l, c.pos, s)
}
fn play(h: &mut dyn ServerHost, l: LevelRef, p: [i32; 3], s: &str, volume: f32, pitch: f32) {
    let _ = l.play_sound(
        h,
        s,
        (IVec3::from_array(p).as_dvec3() + 0.5).to_array(),
        SoundSource::Blocks,
        volume,
        pitch,
    );
}
fn ring(
    h: &mut dyn ServerHost,
    l: LevelRef,
    p: [i32; 3],
    s: &str,
    d: IVec3,
    player: Option<PlayerRef>,
) -> Option<()> {
    if !can_ring(&*h, l, p, s) {
        return None;
    }
    let be = h.block_entity(l, p)?;
    let now = l.game_time(&*h)?;
    let mut n = Compound::new();
    n.insert(TICK.into(), Tag::Long(now));
    n.insert(RING.into(), Tag::String(plotsrv::direction_name(d).into()));
    // Ringing again the same tick follows Create's audible re-hit path.
    be.merge_data(h, n).ok()?;
    h.block_entity_sync(p);
    let haunted = block_of(s) == HAUNTED;
    play(
        h,
        l,
        p,
        SOUND[haunted as usize],
        if haunted { 4. } else { 2. },
        if haunted { 1. } else { 0.94 },
    );
    if haunted {
        add_pulse(l, crate::plot::seen_center(IVec3::from_array(p)).floor().as_ivec3(), 10, now);
        EFFECTS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push((l, p, now));
    }
    if let Some(p) = player {
        let _ = p.award_stat(h, mod_api::StatType::Custom, "minecraft:bell_ring", 1);
        if haunted {
            crate::advancements::award(h, p, crate::advancements::Builtin::HauntedBell);
        }
    }
    Some(())
}
pub(crate) fn cancel_native(l: &dyn mod_api::LevelHost, e: &mut mod_api::BellRingEvent) -> Flow {
    let p = [e.pos.x, e.pos.y, e.pos.z];
    if l.block_state(p)
        .and_then(|st| l.state_string(st))
        .is_some_and(|s| bell(&s))
    {
        Flow::Cancel
    } else {
        Flow::Continue
    }
}
pub(crate) fn projectile(h: &mut dyn ServerHost, e: &mod_api::ProjectileImpactEvent<'_>) {
    if e.entity.is_some() {
        return;
    }
    let Some(l) = h.level(e.dimension) else {
        return;
    };
    let s = transport::state_at(&*h, l, IVec3::from_array(e.block));
    let d = IVec3::from_array(e.face);
    if proper(&s, d, e.at[1] - f64::from(e.block[1])) {
        // BellBlock.onProjectileHit forwards the owner only if it is a player.
        let player = (e.owner != 0)
            .then(|| l.online_players(&*h))
            .flatten()
            .and_then(|players| players.into_iter().find(|p| p.entity().id() == e.owner));
        let _ = ring(h, l, e.block, &s, d, player);
    }
}
const CONVERT: u8 = 1;
const POWER: u8 = 2;
const EFFECT_BEGIN: u8 = 4;
fn queue(dim: &str, p: [i32; 3], mask: u8) {
    *QUEUED
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .entry(dim.to_owned())
        .or_default()
        .entry(p)
        .or_default() |= mask;
}
fn soul_fire(s: &str) -> bool {
    matches!(
        block_of(s),
        "minecraft:soul_fire" | "minecraft:soul_campfire"
    )
}
pub(crate) fn changed(l: &dyn mod_api::LevelHost, e: &mod_api::BlockChangedEvent) {
    let Some(old) = l.state_string(e.old) else {
        return;
    };
    let Some(new) = l.state_string(e.new) else {
        return;
    };
    let p = [e.pos.x, e.pos.y, e.pos.z];
    let dim = e.dimension.key().id();
    if block_of(&new) == PECULIAR && block_of(&old) != PECULIAR {
        queue(dim, p, CONVERT);
    }
    if block_of(&new) == HAUNTED && block_of(&old) != HAUNTED {
        queue(dim, p, EFFECT_BEGIN);
    }
    if bell(&new) && prop(&new, "powered") == Some("true") && prop(&old, "powered") == Some("false")
    {
        queue(dim, p, POWER);
    }
    if soul_fire(&new) || soul_fire(&old) {
        let q = [p[0], p[1] + 1, p[2]];
        if l.block_state(q)
            .and_then(|st| l.state_string(st))
            .is_some_and(|s| block_of(&s) == PECULIAR)
        {
            queue(dim, q, CONVERT);
        }
    }
}
fn convert(h: &mut dyn ServerHost, l: LevelRef, p: [i32; 3], s: &str) -> bool {
    if block_of(s) != PECULIAR
        || !soul_fire(&transport::state_at(
            &*h,
            l,
            IVec3::from_array(p) - IVec3::Y,
        ))
    {
        return false;
    }
    let Some(st) = h.block_state_id(&s.replacen(PECULIAR, HAUNTED, 1)) else {
        return false;
    };
    if l.set_block(
        h,
        p,
        st,
        BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS,
    )
    .ok()
        != Some(true)
    {
        return false;
    }
    play(h, l, p, "create:haunted_bell_convert", 1., 1.);
    let at = (IVec3::from_array(p).as_dvec3() + 0.5).to_array();
    if let (Some(k), Some(mut rand)) = (PARTICLES.get(), l.random(&*h)) {
        let n = rand.next_int_bound(10).unwrap_or(0) + 15;
        for _ in 0..n {
            let pitch = rand.next_float() * 120. - 90.;
            let yaw = rand.next_float() * 360.;
            let v = crate::mech::look_vec(yaw, pitch) * (rand.next_double() * 0.1 + 0.1);
            let _ = l.send_particles(
                h,
                &ParticleOptions::simple(k[1]),
                None,
                at,
                v.to_array(),
                1.,
                0,
            );
        }
        l.set_random(h, rand);
    }
    true
}
#[mod_api::horizon_part]
impl BlockPart for Bell {
    fn use_without_item(
        &self,
        h: &mut dyn ServerHost,
        e: &mut mod_api::UseWithoutItemEvent<'_>,
    ) -> Option<InteractionResult> {
        let p = h.player(e.click.player)?;
        let l = p.entity().level(&*h)?;
        let s = h.block_state_string(e.state)?;
        if !takes(&*h, l, p, &s, e.click) {
            return None;
        }
        let d = IVec3::from_array(e.click.hit.face);
        ring(h, l, e.click.pos, &s, d, Some(p))?;
        Some(InteractionResult::SuccessServer)
    }
}
#[mod_api::horizon_part]
impl BlockEntityPart for Bell {
    fn block_entity_update_tag(
        &self,
        e: &mut mod_api::BlockEntityUpdateTagEvent<'_>,
    ) -> Option<Compound> {
        let mut n = Compound::new();
        for k in [TICK, RING] {
            if let Some(v) = e.entity.nbt.get(&k.into()) {
                n.insert(k.into(), v.clone());
            }
        }
        Some(n)
    }
    fn block_entity_submit(&self, h: &dyn ClientHost, e: &mut mod_api::BlockEntitySubmitEvent<'_>) {
        let Some(s) = h.block_state_string(e.state) else {
            return;
        };
        let f = facing(&s);
        let rot = transport::horizontal_angle(f) + if wall(&s) { 90. } else { 0. };
        let draw = &mut *e.draw;
        draw.still();
        draw.push();
        draw.rotate_about([0., 1., 0.], rot, [0.5; 3]);
        if let Some(t) = age(&e.entity.nbt, crate::create::game_time(&*draw)).filter(|t| *t < RING_TICKS)
            && let Some(Tag::String(d)) = e.entity.nbt.get(&RING.into())
            && let Some(d) = plotsrv::direction_named(&d.to_string_lossy())
        {
            let a = (-clockwise(d)).as_vec3().to_array();
            draw.rotate_about(a, swing(t as f32 + draw.partial()).to_degrees(), [0.5; 3]);
        }
        create::draw_model(draw, MODEL[(block_of(&s) == HAUNTED) as usize], &[], None);
        draw.pop();
    }
}
fn swing(t: f32) -> f32 {
    let t = t / 1.5;
    1.2 * (t / std::f32::consts::PI).sin() / (2.5 + t / 3.)
}
#[derive(Debug)]
struct Pulse {
    center: IVec3,
    distance: i32,
    t: i64,
    added: HashSet<IVec3>,
}
fn add_pulse(l: LevelRef, p: IVec3, distance: i32, now: i64) {
    let mut a = PULSES.lock().unwrap_or_else(|e| e.into_inner());
    if a.len() < 256 {
        a.push((
            l,
            Pulse {
                center: p,
                distance,
                t: now,
                added: HashSet::new(),
            },
        ));
    }
}
/// `HauntedBellPulser.sendPulse` колокола на постройке (`DISTANCE` 3).
pub(crate) fn pulse_at(h: &dyn Host, l: LevelRef, p: IVec3) {
    if let Some(now) = l.game_time(h) {
        add_pulse(l, p, 3, now);
    }
}
const MAX: i32 = 11;
fn layer(q: IVec3) -> i32 {
    ((q.length_squared() as f64).sqrt().round() as i32).max(1)
}
static SPHERES: LazyLock<[Vec<IVec3>; 11]> = LazyLock::new(|| {
    let mut v = std::array::from_fn(|_| Vec::new());
    for x in -10..=10 {
        for y in -10..=10 {
            for z in -10..=10 {
                let q = IVec3::new(x, y, z);
                let i = layer(q);
                if i <= MAX {
                    v[(i - 1) as usize].push(q);
                }
            }
        }
    }
    v
});
fn eligible(h: &dyn Host, l: LevelRef, p: IVec3) -> bool {
    let below = (p - IVec3::Y).to_array();
    let at = p.to_array();
    if !l.is_loaded(h, at)
        || l.fluid_state(h, at).is_none_or(|f| !f.is_empty())
        || l.block_face_sturdy(h, below, mod_api::BlockFace::Up, mod_api::SupportType::Full)
            != Some(true)
    {
        return false;
    }
    let p = p.as_dvec3();
    !l.has_collisions(
        h,
        [p.x + 0.4, p.y, p.z + 0.4, p.x + 0.6, p.y + 0.75, p.z + 0.6],
    )
    .unwrap_or(true)
}
fn wave(h: &mut dyn ServerHost, l: LevelRef, now: i64) {
    let Some(keys) = PARTICLES.get() else {
        return;
    };
    let mut all = PULSES.lock().unwrap_or_else(|e| e.into_inner());
    all.retain(|(a, p)| *a != l || now - p.t < i64::from(6 * p.distance + 100));
    let mut occupied: HashSet<IVec3> = all
        .iter()
        .filter(|(a, _)| *a == l)
        .flat_map(|(_, p)| p.added.iter().copied())
        .collect();
    for (_, p) in all.iter_mut().filter(|(a, _)| *a == l) {
        let elapsed = now - p.t;
        if elapsed <= 0 || elapsed % 6 != 0 {
            continue;
        }
        let mut d = elapsed as i32 / 6;
        if d > p.distance {
            continue;
        }
        // Empty layers in Create complete in this tick, including when moving the center.
        let cells = loop {
            let hits: Vec<_> = SPHERES[(d - 1) as usize]
                .iter()
                .map(|q| p.center + *q)
                .filter(|&q| eligible(&*h, l, q))
                .collect();
            if !hits.is_empty() || d == p.distance {
                break hits;
            }
            p.t -= 6;
            d += 1;
        };
        for q in cells {
            if !occupied.insert(q) {
                continue;
            }
            p.added.insert(q);
            if l.brightness(&*h, LightLayer::Block, q.to_array()) == Some(0) {
                let at = (q.as_dvec3() + 0.5).to_array();
                let _ = l.send_particles(
                    h,
                    &ParticleOptions::simple(keys[2]),
                    None,
                    at,
                    [0.; 3],
                    0.,
                    1,
                );
            }
        }
    }
}
fn wisp(h: &mut dyn ServerHost, l: LevelRef, p: [i32; 3]) {
    let (Some(k), Some(mut r)) = (PARTICLES.get(), l.random(&*h)) else {
        return;
    };
    if r.next_float() <= 0.25 {
        let at =
            IVec3::from_array(p).as_dvec3() + DVec3::new(r.next_double(), 0.5, r.next_double());
        let v = [
            r.next_double() * 0.04 - 0.02,
            0.1,
            r.next_double() * 0.04 - 0.02,
        ];
        let _ = l.send_particles(
            h,
            &ParticleOptions::simple(k[0]),
            None,
            at.to_array(),
            v,
            1.,
            0,
        );
        let vol = if r.next_float() * 0.4 + r.next_float() > 0.9 {
            0.6
        } else {
            0.
        };
        let pitch = 0.6 + r.next_float() * 0.4;
        if vol > 0. {
            play(h, l, p, "minecraft:particle.soul_escape", vol, pitch);
        }
    }
    l.set_random(h, r);
}
static EFFECTS: Mutex<Vec<(LevelRef, [i32; 3], i64)>> = Mutex::new(Vec::new());
pub(crate) fn settle(h: &mut dyn ServerHost, l: LevelRef) {
    let (Some(dim), Some(now)) = (l.dimension().id(&*h), l.game_time(&*h)) else {
        return;
    };
    let work = QUEUED
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(&dim)
        .unwrap_or_default();
    for (p, mask) in work {
        let mut s = transport::state_at(&*h, l, IVec3::from_array(p));
        if mask & CONVERT != 0 && convert(h, l, p, &s) {
            s = transport::state_at(&*h, l, IVec3::from_array(p));
        }
        if mask & EFFECT_BEGIN != 0 && block_of(&s) == HAUNTED {
            EFFECTS
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push((l, p, now));
        }
        if mask & POWER != 0 && bell(&s) && prop(&s, "powered") == Some("true") {
            let f = facing(&s);
            let _ = ring(h, l, p, &s, if wall(&s) { clockwise(f) } else { f }, None);
        }
    }
    let mut eff = EFFECTS.lock().unwrap_or_else(|e| e.into_inner());
    eff.retain(|(ll, p, t)| {
        *ll != l
            || ((now - *t) < EFFECT
                && block_of(&transport::state_at(&*h, l, IVec3::from_array(*p))) == HAUNTED)
    });
    for (ll, p, _) in eff.iter() {
        if *ll == l {
            wisp(h, l, *p);
        }
    }
    drop(eff);
    wave(h, l, now);
}
pub(crate) fn player_tick(h: &mut dyn ServerHost, p: PlayerRef) {
    let e = p.entity();
    let living = mod_api::LivingRef::new(e);
    let holding = p.is_spectator(&*h) != Some(true)
        && [Hand::Main, Hand::Off].iter().any(|&hand| {
            living
                .hand_item(&*h, hand)
                .is_some_and(|st| st.item().id(&*h) == HAUNTED)
        });
    let Some(l) = e.level(&*h) else {
        return;
    };
    let Some(now) = l.game_time(&*h) else {
        return;
    };
    let mut entries = PLAYER.lock().unwrap_or_else(|e| e.into_inner());
    if !holding {
        entries.remove(&p);
        return;
    }
    let (level, since, last) = entries.entry(p).or_insert((l, now, now));
    if *level != l || now.saturating_sub(*last) > 5 {
        *level = l;
        *since = now;
    }
    *last = now;
    if now - *since < WARMUP - 1 || (now - *since != WARMUP - 1 && now % 8 == 0) {
        return;
    }
    drop(entries);
    if let Some(pos) = e.position(&*h) {
        add_pulse(l, DVec3::from_array(pos).floor().as_ivec3(), 3, now);
    }
}
pub(crate) fn unload(h: &dyn Host, dim: &str) {
    if let Some(l) = h.level(dim) {
        PULSES
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|(ll, _)| *ll != l);
        PLAYER
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|_, (ll, _, _)| *ll != l);
        EFFECTS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|(ll, _, _)| *ll != l);
    }
    QUEUED.lock().unwrap_or_else(|e| e.into_inner()).remove(dim);
}
struct Soul;
impl mod_api::ParticleProvider for Soul {
    fn tick(&self, p: &mut mod_api::ModParticle) {
        let fr = if p.age < 34 {
            p.age / 2
        } else if p.age < 98 {
            17 + ((p.age - 34) / 2) % 16
        } else {
            33 + (p.age - 98) / 2
        };
        p.frame = fr.clamp(0, 52) as u32;
        p.size = 0.5;
        p.lifetime = 136;
    }
}
pub(crate) fn register_particles(e: &mut mod_api::RegisterParticleProvidersEvent<'_>) {
    e.providers.register(SOUL.into(), Arc::new(Soul));
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ring_faces_and_height_match_create() {
        let n = "create:peculiar_bell[attachment=ceiling,facing=east]";
        assert!(proper(n, IVec3::X, 0.8124));
        assert!(!proper(n, IVec3::Z, 0.5));
        assert!(!proper(n, IVec3::X, 0.812401));
        let s = "create:haunted_bell[attachment=single_wall,facing=east]";
        assert!(proper(s, IVec3::Z, 0.5));
        assert!(!proper(s, IVec3::X, 0.5));
        assert!(!proper(s, IVec3::Y, 0.5));
    }
    #[test]
    fn shells_are_disjoint_and_bounded() {
        let mut all = HashSet::new();
        for (i, points) in SPHERES.iter().enumerate() {
            for p in points {
                assert_eq!(layer(*p), i as i32 + 1);
                assert!(all.insert(*p));
            }
        }
        assert!(
            all.contains(&IVec3::ZERO)
                && all.contains(&IVec3::splat(3))
                && !all.contains(&IVec3::splat(7))
        );
        assert_eq!(swing(0.), 0.);
        assert!(swing(8.) > 0.);
    }
}
