//! Create 6.0.10 (MIT): SuperGlueSelectionPacket, SuperGlueSelectionHelper,
//! SuperGlueSelectionHandler, SuperGlueItem and SuperGlueEntity.isValidFace. Native, authenticated clicks supply the
//! endpoints; the old convenience packet is not a Create Glue write path.
use crate::{
    advancements::{Builtin, award},
    contraption::{DIRS, Search, attached_towards, not_supportive},
    create::{GlueBox, glue_boxes},
    kinetics::{block_of, prop},
};
use mod_api::{
    BlockClick, EntityRef, Hand, Host, HostSide, HostTransaction, InteractionResult, ItemPlace,
    ItemResource, ItemStack, LevelRef, PlayerRef, ServerHost, SoundSource, Tag,
};
use rapier3d_f64::glamx::IVec3;
use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::{
        LazyLock, Mutex,
        atomic::{AtomicU64, Ordering},
    },
};

pub(crate) const ID: &str = "create:super_glue";
const VISIT_BUDGET: usize = 32_768;
static SERIAL: AtomicU64 = AtomicU64::new(1);
static SLIME: std::sync::OnceLock<mod_api::ParticleKey> = std::sync::OnceLock::new();

pub(crate) fn register(r: &mut dyn mod_api::Registrar) {
    let _ = SLIME.set(r.particle_key("minecraft:item_slime"));
}


#[derive(Clone, Copy)]
struct First {
    level: LevelRef,
    pos: IVec3,
}
static FIRST: LazyLock<Mutex<HashMap<u128, First>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

pub(crate) fn cancel(player: u128) {
    FIRST
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(&player);
}

pub(crate) fn clear() {
    FIRST.lock().unwrap_or_else(|e| e.into_inner()).clear();
}

fn span_fits(a: IVec3, b: IVec3) -> bool {
    closer(a, b, 25)
}

/// `Vec3i.closerThan`.
fn closer(a: IVec3, b: IVec3, distance: i64) -> bool {
    // Avoid signed overflow before accepting native coordinates.
    let mut distance_squared = 0;
    for (x, y) in a.to_array().into_iter().zip(b.to_array()) {
        let delta = i64::from(x) - i64::from(y);
        if delta.abs() >= distance {
            return false;
        }
        distance_squared += delta * delta;
    }
    distance_squared < distance * distance
}

fn valid_face(search: &Search<'_>, p: IVec3, state: &str, d: IVec3) -> bool {
    attached_towards(state, d) || (search.necessary(p, state) && !not_supportive(state, d))
}

fn sticky_side(state: &str, d: IVec3) -> bool {
    let face = prop(state, "facing").and_then(crate::contraption::dir_of);
    match block_of(state) {
        "minecraft:slime_block" | "minecraft:honey_block" => true,
        "create:cart_assembler" => d == IVec3::Y,
        "create:sticky_mechanical_piston"
        | "create:sticker"
        | "create:gantry_carriage"
        | "create:mechanical_bearing"
        | "create:windmill_bearing"
        | "create:clockwork_bearing" => face == Some(d),
        "create:linear_chassis" | "create:secondary_linear_chassis" | "create:radial_chassis" => {
            crate::contraption::glueable_side(state, d)
                .is_some_and(|key| prop(state, key) == Some("true"))
        }
        _ => false,
    }
}

fn eligible(h: &dyn Host, l: LevelRef, p: IVec3) -> bool {
    !crate::plot::in_area(p.x, p.z)
        && l.is_loaded(h, p.to_array())
        && !crate::railway::train::journal::guarded(l.dimension_id(), p)
}

fn connected(h: &dyn Host, l: LevelRef, a: IVec3, b: IVec3, area: GlueBox) -> bool {
    let search = Search {
        host: h,
        level: l,
        glue: &[],
        running: &|_| false,
        loose: false, steady: crate::stabil::NONE
    };
    if !eligible(h, l, a)
        || !eligible(h, l, b)
        || !search.necessary(a, &search.state(a))
        || !search.necessary(b, &search.state(b))
    {
        return false;
    }
    has_path(a, b, |p, d, q| {
        if !eligible(h, l, q) {
            return false;
        }
        let next = search.state(q);
        // includeOther=false: only the neighbor's actual sticky face can
        // extend this validation outside the two chosen corners.
        (area.contains(q) || sticky_side(&next, -d))
            && search.necessary(q, &next)
            && valid_face(&search, p, &search.state(p), d)
            && valid_face(&search, q, &next, -d)
    })
}

fn has_path(a: IVec3, b: IVec3, mut connected: impl FnMut(IVec3, IVec3, IVec3) -> bool) -> bool {
    let mut seen = HashSet::from([a]);
    let mut todo = VecDeque::from([a]);
    while let Some(p) = todo.pop_front() {
        for d in DIRS {
            let q = p + d;
            if seen.contains(&q) || !connected(p, d, q) {
                continue;
            }
            if q == b || a == b {
                return true;
            }
            if seen.len() >= VISIT_BUDGET {
                return false;
            }
            seen.insert(q);
            todo.push_back(q);
        }
    }
    false
}

fn hold(h: &dyn Host, s: &ItemStack, k: &str) -> Option<Tag> {
    let patch = s.components().map(|c| c.as_nbt());
    if patch.is_some_and(|p| p.contains_key(&format!("!{k}").as_str().into())) {
        return None;
    }
    patch
        .and_then(|p| p.get(&k.into()))
        .cloned()
        .or_else(|| h.item_default_component(s.item(), k))
}

fn marker_with(h: &dyn Host, l: LevelRef, nonce: &str, geometry: &str) -> Option<EntityRef> {
    l.all_entities(h)?.into_iter().find(|e| {
        e.kind(h).is_some_and(|k| k.id(h) == "minecraft:marker")
            && e.tags(h).is_some_and(|tags| {
                tags.iter().any(|s| s == nonce) && tags.iter().any(|s| s == geometry)
            })
    })
}

fn persist(
    h: &mut dyn ServerHost,
    l: LevelRef,
    p: PlayerRef,
    hand: Hand,
    held: &ItemStack,
    area: GlueBox,
) -> bool {
    if h.transaction_current().is_some() {
        // Do not publish an eager world side effect inside someone else's
        // savepoint. The ordinary native block click has no outer journal.
        return false;
    }
    let Some(creative) = p.is_creative(h) else {
        return false;
    };
    let keep = creative || hold(h, held, "minecraft:unbreakable").is_some();
    let action = if keep {
        None
    } else {
        let maximum = match hold(h, held, "minecraft:max_damage") {
            Some(Tag::Int(n)) if n > 0 => n as u32,
            Some(Tag::Long(n)) if n > 0 && n <= i64::from(u32::MAX) => n as u32,
            _ => return false,
        };
        if held.count() != 1 || held.damage() >= maximum {
            return false;
        }
        Some((held.damage() + 1, maximum))
    };
    let hand = ItemPlace::PlayerHand {
        player: p.uuid(),
        hand,
    };
    let dim = l.dimension_id();
    let center = (area.lo.as_dvec3() + area.hi.as_dvec3() + 1.0) * 0.5;
    if !l.is_loaded(h, center.floor().as_ivec3().to_array()) {
        return false;
    }
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |now| now.as_nanos());
    let nonce = format!(
        "pbgtry_{:032x}_{stamp:032x}_{:016x}",
        p.uuid(),
        SERIAL.fetch_add(1, Ordering::Relaxed)
    );
    let geometry = area.tag();
    let owner = format!("pbgowner_{:032x}", p.uuid());
    // Let the native spawn finish admission *before* any deduction. A
    // pending marker without pbglue never becomes visible or usable glue.
    let admitted = crate::plotsrv::run_logged(
        h,
        &format!(
            r#"execute in {dim} run summon minecraft:marker {:.1} {:.1} {:.1} {{Tags:["{nonce}","{geometry}","{owner}"]}}"#,
            center.x, center.y, center.z
        ),
    );
    let marker = marker_with(&*h, l, &nonce, &geometry).filter(|e| {
        e.tags(&*h)
            .is_some_and(|tags| tags.iter().any(|s| s == &owner))
    });
    let remove_pending = |h: &mut dyn ServerHost| {
        if let Some(e) = marker {
            let _ = e.remove_tag(h, "pbglue");
            let _ = e.discard(h);
        } else {
            // Exact per-attempt tag only; never remove another player's box.
            let _ = crate::plotsrv::run_logged(
                h,
                &format!(
                    "execute in {dim} run kill @e[type=minecraft:marker,tag={nonce},tag={geometry},tag={owner},tag=!pbglue]"
                ),
            );
        }
    };
    let Some(e) = marker.filter(|_| admitted) else {
        remove_pending(h);
        return false;
    };
    let result = h.transaction(|h, tx| {
        if hand.stack(h).as_ref() != Some(held)
            || p.entity().level(h) != Some(l)
            || !e
                .tags(&*h)
                .is_some_and(|tags| tags.iter().any(|s| s == &owner))
        {
            return Err(());
        }
        if let Some((damage, maximum)) = action {
            let done = if damage == maximum {
                hand.extract(h, tx, &ItemResource::of(held), 1) == 1
            } else {
                hand.edit(h, tx, |s| {
                    s.set_damage(damage);
                })
            };
            if !done {
                return Err(());
            }
        }
        let _ = e.add_tag(h, "pbglue");
        if e.tags(&*h)
            .is_none_or(|tags| !tags.iter().any(|s| s == "pbglue"))
        {
            return Err(());
        }
        Ok(())
    });
    if result.is_err() {
        remove_pending(h);
        return false;
    }
    let _ = e.remove_tag(h, &nonce);
    crate::create::record_verified_glue(dim, area);
    if action.is_some_and(|(damage, max)| damage == max) {
        let _ = l.play_sound(
            h,
            "minecraft:entity.item.break",
            center.to_array(),
            SoundSource::Players,
            0.8,
            1.0,
        );
    }
    true
}

/// `SuperGlueEntity.spawnParticles`: слизь по рёбрам области через полблока.
pub(crate) fn entity_particles(h: &mut dyn ServerHost, l: LevelRef, area: GlueBox, opts: &mod_api::ParticleOptions) {
    let origin = area.lo.as_dvec3();
    let size = (area.hi - area.lo + 1).as_dvec3();
    for a in 0..3 {
        for (b, c) in [((a + 1) % 3, (a + 2) % 3), ((a + 2) % 3, (a + 1) % 3)] {
            for i in 0..=(size[a] * 2.0) as i32 {
                for (o1, o2) in [(0.0, 0.0), (0.0, 1.0), (1.0, 0.0), (1.0, 1.0)] {
                    let mut v = origin;
                    v[a] += f64::from(i) / 2.0;
                    v[b] += size[b] * o1;
                    v[c] += size[c] * o2;
                    let _ = l.send_particles(h, opts, None, v.to_array(), [0.; 3], 0., 1);
                }
            }
        }
    }
}

/// `SuperGlueSelectionHandler`: по липкой стороне шасси клик уходит самому шасси.
fn chassis_side(state: &str, face: IVec3) -> bool {
    crate::contraption::is_chassis(block_of(state)) && crate::contraption::glueable_side(state, face).is_some()
}

fn click_server(
    h: &mut dyn ServerHost,
    click: BlockClick<'_>,
    held: &ItemStack,
) -> InteractionResult {
    let Some(p) = h.player(click.player) else {
        return InteractionResult::Fail;
    };
    let Some(l) = p.entity().level(h) else {
        return InteractionResult::Fail;
    };
    let pos = IVec3::from_array(click.pos);
    if p.entity().id() != click.player_entity_id as u32
        || l.dimension_id() != click.dimension.key().id()
        || p.may_build(h) != Some(true)
        || p.is_spectator(h) != Some(false)
        || !eligible(h, l, pos)
    {
        cancel(p.uuid());
        return InteractionResult::Fail;
    }
    if p.entity().is_shift_key_down(h) == Some(true) {
        cancel(p.uuid());
        return InteractionResult::Consume;
    }
    let first = {
        let mut f = FIRST.lock().unwrap_or_else(|e| e.into_inner());
        let old = f.remove(&p.uuid()).filter(|old| old.level == l);
        if old.is_none() {
            f.insert(p.uuid(), First { level: l, pos });
        }
        old
    };
    let Some(first) = first else {
        // Звук, частицы и сообщение первого угла Create показывает только самому игроку.
        return InteractionResult::Success;
    };
    let a = first.pos;
    let b = GlueBox::new(a, pos);
    if !span_fits(a, pos)
        || !connected(h, l, a, pos, b)
        || glue_boxes(h, l.dimension_id()).contains(&b)
        || !persist(h, l, p, click.hand, held, b)
    {
        return InteractionResult::Fail;
    }
    if let Some(&k) = SLIME.get() {
        entity_particles(h, l, b, &mod_api::ParticleOptions::simple(k));
    }
    award(h, p, Builtin::SuperGlue);
    InteractionResult::Success
}

fn block_at(h: &dyn Host, click: BlockClick<'_>) -> Option<String> {
    let l = h.entity(click.player_entity_id as u32)?.level(h)?;
    Some(crate::transport::state_at(h, l, IVec3::from_array(click.pos)))
}

pub(crate) fn click(host: &mut HostSide<'_>, click: BlockClick<'_>) -> Option<InteractionResult> {
    let h: &dyn Host = match host {
        HostSide::Client(h) => &**h,
        HostSide::Server(h) => &**h,
    };
    let held = click.stack.filter(|s| s.item().id(h) == ID)?;
    if block_at(h, click).is_some_and(|s| chassis_side(&s, IVec3::from_array(click.hit.face))) {
        return None;
    }
    // Клеит только предмет в основной руке.
    if click.hand != Hand::Main {
        return Some(InteractionResult::Fail);
    }
    Some(match host {
        HostSide::Client(_) => InteractionResult::Success,
        HostSide::Server(h) => click_server(&mut **h, click, held),
    })
}

/// `SuperGlueSelectionHandler`: выбор двух углов на клиенте.
pub(crate) mod select {
    use super::*;
    use crate::chassisrange::{GLUE, cluster_edges, tiles, wires};
    use crate::create_outlines::{Prism, draw_prisms, opacity};
    use mod_api::{ClientHost, LivingRef, SoundPlay, Text, WorldDrawContext};
    use rapier3d_f64::glamx::DVec3;

    const PASSIVE: u32 = 0x4D_9162;
    const HIGHLIGHT: u32 = 0x68_C586;
    const FAIL: u32 = 0xC5_B548;

    struct Cluster {
        cells: HashSet<IVec3>,
        edges: Vec<(IVec3, usize)>,
    }
    #[derive(Default)]
    struct State {
        level: Option<LevelRef>,
        first: Option<IVec3>,
        hovered: Option<IVec3>,
        current: Option<Cluster>,
        /// Рамка текущего тика: углы и цвет.
        shown: Option<(IVec3, IVec3, u32)>,
        /// Склеенное: держится `cooldown` тиков и гаснет.
        done: Option<Cluster>,
        cooldown: i32,
        fade: i32,
    }
    static STATE: LazyLock<Mutex<State>> = LazyLock::new(Default::default);
    fn state() -> std::sync::MutexGuard<'static, State> {
        STATE.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub(crate) fn clear() {
        *state() = State::default();
    }

    fn say(h: &mut dyn ClientHost, key: &str, rgb: Option<u32>) {
        let mut line = Text::translate(format!("create.super_glue.{key}"), vec![]);
        line.style.color = rgb.map(|c| format!("#{c:06x}"));
        let _ = h.show_action_bar(line);
    }
    fn sounds(h: &dyn ClientHost, p: IVec3, pitch: f32) {
        let at = (p.as_dvec3() + 0.5).to_array();
        for (id, volume, pitch) in [("create:slime_added", 0.5, pitch), ("minecraft:entity.item_frame.add_item", 0.75, 1.0)] {
            let _ = h.play_local_sound(&SoundPlay::at(id, SoundSource::Blocks, at).with_volume(volume).with_pitch(pitch), 0);
        }
    }
    fn holding(h: &dyn ClientHost, p: PlayerRef) -> bool {
        LivingRef::new(p.entity()).hand_item(h, Hand::Main).is_some_and(|s| s.item().id(h) == ID)
    }

    /// `searchGlueGroup(level, start, end, true)`: всё, что держится вместе с первым углом.
    fn search_group(h: &dyn Host, l: LevelRef, start: IVec3, end: IVec3, glued: &[GlueBox]) -> Option<HashSet<IVec3>> {
        let area = GlueBox::new(start, end);
        let search = Search { host: h, level: l, glue: &[], running: &|_| false, loose: false, steady: crate::stabil::NONE };
        let mut states: HashMap<IVec3, String> = HashMap::new();
        let mut state = |p: IVec3| states.entry(p).or_insert_with(|| search.state(p)).clone();
        let mut seen = HashSet::from([start]);
        let mut todo = VecDeque::from([start]);
        while let Some(p) = todo.pop_front() {
            let here = state(p);
            for d in DIRS {
                let q = p + d;
                if seen.contains(&q) || seen.len() >= VISIT_BUDGET {
                    continue;
                }
                let next = state(q);
                let held = sticky_side(&here, d) || sticky_side(&next, -d) || glued.iter().any(|b| b.contains(p) && b.contains(q));
                if (held || area.contains(q))
                    && search.necessary(q, &next)
                    && valid_face(&search, p, &here, d)
                    && valid_face(&search, q, &next, -d)
                {
                    seen.insert(q);
                    todo.push_back(q);
                }
            }
        }
        (seen.len() >= 2 || !seen.contains(&end)).then_some(seen)
    }

    /// `tick`; `aim` — блок мира под прицелом, `glued` — склеенные области рядом.
    pub(crate) fn tick(h: &mut dyn ClientHost, aim: Option<IVec3>, sneaking: bool, glued: &[GlueBox]) {
        let Some(p) = h.local_player() else { return clear() };
        let level = p.entity().level(h);
        let mut s = state();
        if s.level != level {
            *s = State { level, ..Default::default() };
        }
        let Some(level) = level else { return };
        // `Outliner.keep` only while the glue is held: put away, the outline fades at once.
        let held = holding(h, p);
        if held && s.cooldown > 0 {
            s.fade = 0;
        } else if s.done.is_some() {
            s.fade -= 1;
            if s.fade < -8 {
                s.done = None;
            }
        }
        s.shown = None;
        if !held {
            if s.first.is_some() {
                discard(&mut s, h);
            }
            return;
        }
        if s.cooldown > 0 {
            if s.cooldown == 25 {
                let _ = h.show_action_bar(Text::literal(""));
            }
            s.cooldown -= 1;
        }
        let Some(q) = aim else {
            s.hovered = None;
            return;
        };
        if s.first.is_some_and(|f| !closer(f, q, 24)) {
            say(h, "too_far", Some(FAIL));
            return;
        }
        if sneaking && s.first.is_none() {
            return;
        }
        if s.hovered != Some(q) {
            s.hovered = Some(q);
            s.current = s.first.and_then(|f| search_group(h, level, f, q, glued)).map(|cells| Cluster { edges: cluster_edges(&cells), cells });
            return;
        }
        let Some(c) = &s.current else { return };
        // Клей в руке — хотя бы один заряд, поэтому `not_enough` здесь не бывает.
        let (key, rgb) = if !c.cells.contains(&q) {
            ("cannot_reach", FAIL)
        } else if sneaking {
            ("click_to_discard", FAIL)
        } else {
            ("click_to_confirm", HIGHLIGHT)
        };
        s.shown = s.first.map(|f| (f.min(q), f.max(q), rgb));
        say(h, key, Some(rgb));
    }

    fn discard(s: &mut State, h: &mut dyn ClientHost) {
        s.current = None;
        s.first = None;
        s.cooldown = 0;
        say(h, "abort", None);
    }

    /// Что делать с кликом: `None` — отдать игре, `Some(true)` — погасить и забыть угол на сервере.
    pub(crate) fn press(h: &mut dyn ClientHost, sneaking: bool, face: IVec3) -> Option<bool> {
        let p = h.local_player().filter(|p| p.may_build(h) == Some(true) && holding(h, *p))?;
        let level = p.entity().level(h)?;
        let mut s = state();
        if sneaking {
            return s.first.is_some().then(|| {
                discard(&mut s, h);
                true
            });
        }
        let q = s.hovered?;
        let block = crate::transport::state_at(h, level, q);
        if chassis_side(&block, face) {
            return None;
        }
        if s.first.is_some() && s.current.is_some() {
            if !s.current.as_ref().is_some_and(|c| c.cells.contains(&q)) {
                return Some(false);
            }
            sounds(h, q, 0.95);
            s.done = s.current.take();
            s.fade = 0;
            discard(&mut s, h);
            say(h, "success", None);
            s.cooldown = 40;
            // Второй угол сервер берёт из самого клика.
            return None;
        }
        if s.first.is_some() {
            // Тот же блок сразу после первого клика: набор ещё не посчитан.
            return Some(false);
        }
        s.first = Some(q);
        s.hovered = None;
        crate::sticker::glue_particles(h, q, face);
        say(h, "first_pos", None);
        sounds(h, q, 0.85);
        None
    }

    fn frame(draw: &mut dyn WorldDrawContext, camera: DVec3, lo: IVec3, hi: IVec3, rgb: u32, width: f64, textured: bool) {
        let (a, b) = (lo.as_dvec3(), hi.as_dvec3() + 1.0);
        let inside = camera.cmpge(a).all() && camera.cmple(b).all();
        if textured {
            let area = GlueBox::new(lo, hi);
            let shell = (lo.x..=hi.x).flat_map(move |x| (lo.y..=hi.y).flat_map(move |y| (lo.z..=hi.z).map(move |z| IVec3::new(x, y, z))))
                .filter(move |p| p.cmpeq(lo).any() || p.cmpeq(hi).any());
            tiles(draw, camera, GLUE, 0x80 << 24 | rgb, shell, &|q| area.contains(q), inside);
        }
        draw_prisms(draw, camera, (0..3).flat_map(|axis| {
            [(0, 0), (0, 1), (1, 0), (1, 1)].into_iter().map(move |(u, v)| {
                let mut from = a;
                from[(axis + 1) % 3] = if u == 0 { a } else { b }[(axis + 1) % 3];
                from[(axis + 2) % 3] = if v == 0 { a } else { b }[(axis + 2) % 3];
                let mut to = from;
                to[axis] = b[axis];
                Prism { a: from, b: to, width, rgb }
            })
        }));
    }

    pub(crate) fn draw(draw: &mut dyn WorldDrawContext, camera: DVec3, partial: f32, glued: &[(IVec3, IVec3)], selected: Option<(IVec3, IVec3)>) {
        let s = state();
        if s.first.is_none() {
            for &(lo, hi) in glued {
                // `scanArea`: 32 × 16 × 32 вокруг игрока.
                let near = camera.clamp(lo.as_dvec3(), hi.as_dvec3() + 1.0) - camera;
                if near.abs().cmpgt(DVec3::new(32.0, 16.0, 32.0)).any() {
                    continue;
                }
                let hot = s.cooldown == 0 && selected == Some((lo, hi));
                frame(draw, camera, lo, hi, if hot { HIGHLIGHT } else { PASSIVE }, if hot { 1.0 / 16.0 } else { 1.0 / 64.0 }, hot);
            }
        }
        if let Some((lo, hi, rgb)) = s.shown {
            frame(draw, camera, lo, hi, rgb, 1.0 / 16.0, true);
            if let Some(c) = &s.current {
                wires(draw, camera, &c.edges, 1.0 / 64.0, PASSIVE);
            }
        }
        if let Some(c) = &s.done {
            let alpha = opacity(s.fade, partial);
            if alpha > 0.0 {
                let argb = ((alpha * 255.0) as u32) << 24 | 0xB5_F2C6;
                tiles(draw, camera, GLUE, argb, c.cells.iter().copied(), &|q| c.cells.contains(&q), false);
                wires(draw, camera, &c.edges, alpha / 24.0, 0xB5_F2C6);
            }
        }
    }
    pub(crate) fn busy() -> bool {
        state().first.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selection_is_strict_euclidean_and_bounded() {
        assert!(span_fits(IVec3::ZERO, IVec3::new(24, 0, 0)));
        assert!(!span_fits(IVec3::ZERO, IVec3::new(25, 0, 0)));
        assert!(!span_fits(IVec3::ZERO, IVec3::new(18, 0, 18)));
        assert!(!span_fits(IVec3::splat(i32::MIN), IVec3::splat(i32::MAX)));
    }

    #[test]
    fn connectivity_requires_actual_face_steps_and_not_one_isolated_cell() {
        let occupied = |q: IVec3| [IVec3::X, IVec3::X * 2].contains(&q);
        assert!(has_path(IVec3::ZERO, IVec3::X * 2, |_, _, q| occupied(q)));
        assert!(!has_path(IVec3::ZERO, IVec3::X * 2, |_, _, q| q == IVec3::X * 2));
        assert!(!has_path(IVec3::ZERO, IVec3::ZERO, |_, _, _| false));
    }
}
