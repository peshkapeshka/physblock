//! Create Simulated (MIT) — HoneyGlueClientHandler, HoneyGlueMaxSizing, HoneyGlueItem,
//! HoneyGlueEntity.spawnParticles, HoneyGlueSpawnPacket, HoneyGlueChangeBoundsPacket,
//! SimNeoForgeClientEvents.playerInteractRightClickBlock.
//! Медовый клей: два угла области, Alt — угол в воздухе, Ctrl+колесо двигает грань, ЛКМ
//! убирает область.

use super::*;
use create::GlueBox;
use createui::UiMsg;

pub(crate) const ID: &str = "simulated:honey_glue";
/// `SimAssembly.honeyGlueRange`: и сторона области, и дальность показа.

const ADDED: &str = "simulated:item.honey_glue.use";

fn fits(lo: IVec3, hi: IVec3) -> bool {
    let size = hi.as_i64vec3() - lo.as_i64vec3() + 1;
    size.cmple(rapier3d_f64::glamx::I64Vec3::splat(crate::cfg::SIM_HONEY_GLUE_RANGE.get() as i64)).all()
}

// ───────────────────────── сервер ─────────────────────────

fn hand(host: &dyn Host, p: PlayerRef) -> Option<Hand> {
    let living = mod_api::LivingRef::new(p.entity());
    [Hand::Main, Hand::Off].into_iter().find(|h| living.hand_item(host, *h).is_some_and(|s| s.item().id(host) == ID))
}

/// Середина области там, где её видно (у тела — на теле).
fn seen(host: &dyn ServerHost, world: &LevelWorld, dim: &str, b: GlueBox) -> Option<DVec3> {
    let center = (b.lo.as_dvec3() + b.hi.as_dvec3() + 1.0) * 0.5;
    if !plot::in_area(b.lo.x, b.lo.z) {
        return Some(center);
    }
    world.subs.iter().find_map(|(id, s)| {
        let base = s.plot.filter(|p| plot::slot_of(*p) == plot::slot_of(b.lo))?;
        create::body_glue(host, dim, s).contains(&b.shift(-base)).then(|| world.scene.pose(*id).map(|p| p.to_world(center - base.as_dvec3())))?
    })
}

fn particles(host: &mut dyn ServerHost, level: LevelRef, b: GlueBox) {
    let Some(opts) = sawing::stack_of(&*host, "minecraft:honey_block", 1).and_then(|s| fx::item_options(&s)) else { return };
    super_glue::entity_particles(host, level, b, &opts);
}

/// `HoneyGlueSpawnPacket`: клетки (x, y, z) и (a, b, c) — в сетке тела `m.body`.
pub(crate) fn spawn(host: &mut dyn ServerHost, level: LevelRef, dim: &str, p: PlayerRef, m: &UiMsg, base: IVec3) {
    let Some(hand) = hand(&*host, p).filter(|_| p.is_spectator(&*host) == Some(false)) else { return };
    let b = GlueBox { honey: true, ..GlueBox::new(m.pos() + base, m.other() + base) };
    if !fits(m.pos().min(m.other()), m.pos().max(m.other())) {
        return;
    }
    let at = arr((m.other() + base).as_dvec3() + 0.5);
    for (id, volume, pitch) in [(ADDED, 0.5, 0.95), ("minecraft:entity.item_frame.add_item", 0.75, 1.0)] {
        crate::sounds::play(host, level, id, at, mod_api::SoundSource::Blocks, volume, pitch);
    }
    let slot = if hand == Hand::Main { mod_api::EquipmentSlot::MainHand } else { mod_api::EquipmentSlot::OffHand };
    if p.is_creative(&*host) != Some(true) {
        let _ = mod_api::LivingRef::new(p.entity()).hurt_and_break(host, slot, 1);
    }
    create::add_glue(host, dim, b);
    particles(host, level, b);
    let _ = p.award_stat(host, mod_api::StatType::Used, ID, 1);
    crate::simulated::awards::award(host, p, "not_gonna_sugarcoat_it");
}

/// `HoneyGlueChangeBoundsPacket`: область (x, y, z)..(a, b, c) в настоящих клетках; новая — в
/// `state`, пусто — убрать.
pub(crate) fn change(host: &mut dyn ServerHost, world: &LevelWorld, level: LevelRef, dim: &str, p: PlayerRef, m: &UiMsg) {
    let old = GlueBox { honey: true, ..GlueBox::new(m.pos(), m.other()) };
    if hand(&*host, p).is_none() || p.is_spectator(&*host) != Some(false) || !create::glue_boxes(&*host, dim).contains(&old) {
        return;
    }
    let near = seen(&*host, world, dim, old)
        .zip(p.entity().eye_position(&*host))
        .is_some_and(|(c, e)| c.distance(v3(e)) <= crate::cfg::SIM_HONEY_GLUE_RANGE.get() as f64 * 2.0);
    if !near {
        return;
    }
    if m.state.is_empty() {
        let c = (old.lo.as_dvec3() + old.hi.as_dvec3() + 1.0) * 0.5;
        create::play_at_pub(host, dim, ADDED, c, 0.5, 0.5);
        particles(host, level, old);
        create::remove_glue(host, dim, old);
        return;
    }
    // Клиент двигает одну грань: область остаётся в пределах и не уезжает.
    let Some(new) = GlueBox::from_tag(&m.state).filter(|n| n.honey && n.lo.cmple(n.hi).all() && fits(n.lo, n.hi)) else { return };
    if new.lo.cmple(old.hi).all() && new.hi.cmpge(old.lo).all() {
        create::remove_glue(host, dim, old);
        create::add_glue(host, dim, new);
    }
}

// ───────────────────────── клиент ─────────────────────────

pub(crate) mod client {
    use super::*;
    use crate::chassisrange::HONEY;
    use crate::create_outlines::{Prism, draw_prisms};
    use mod_api::{ClipBlock, ClipFluid, Text, WorldDrawContext};

    const ACTIVE: u32 = 0xFF_EB85;
    const PASSIVE: u32 = 0xFF_C966;
    const DISCARD: u32 = 0xFF_A166;
    const NUH_UH: u32 = 0xFF_7171;

    /// Область: настоящие клетки, тело (0 — мир) и клетки в его сетке.
    #[derive(Clone, Copy, Debug, PartialEq)]
    struct Area {
        real: GlueBox,
        body: u64,
        lo: IVec3,
        hi: IVec3,
    }

    #[derive(Default)]
    struct St {
        /// `selectedPos` (состояние BINDING).
        first: Option<(u64, IVec3)>,
        areas: Vec<Area>,
        hovered: Option<(Area, IVec3)>,
        /// Рамка выбора.
        shown: Option<(u64, IVec3, IVec3, u32)>,
        /// `chaseAABB`: рамка области под прицелом догоняет её размер.
        chase: Option<(u64, [DVec3; 2], [DVec3; 2])>,
    }

    static ST: Mutex<Option<St>> = Mutex::new(None);

    fn with<R>(f: impl FnOnce(&mut St) -> R) -> R {
        f(ST.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(St::default))
    }

    pub(crate) fn clear() {
        with(|s| *s = St::default());
    }

    /// Клей в руке — и чем Create отвечает на клик по блоку этой рукой.
    fn held(host: &dyn ClientHost) -> Option<(PlayerRef, Hand)> {
        let p = host.local_player()?;
        Some((p, hand(host, p)?))
    }

    struct Eye {
        at: DVec3,
        dir: DVec3,
        reach: f64,
    }

    fn eye(host: &dyn ClientHost, p: PlayerRef) -> Option<Eye> {
        let ent = p.entity();
        Some(Eye {
            at: v3(ent.eye_position(host)?),
            dir: v3(ent.view_vector(host)?).normalize_or_zero(),
            reach: mod_api::LivingRef::new(ent).attribute_value(host, "minecraft:block_interaction_range").unwrap_or(4.5),
        })
    }

    /// `getHitResult`: клетка под прицелом и промах ли это (тогда — клетка на конце луча).
    fn target(host: &dyn ClientHost, p: PlayerRef) -> Option<(u64, IVec3, bool)> {
        if let Some(h) = crate::client::aimed() {
            return Some((h.body, h.cell, false));
        }
        let e = eye(host, p)?;
        let end = e.at + e.dir * e.reach;
        let hit = p.entity().level(host)?.clip(host, e.at.to_array(), end.to_array(), ClipBlock::Collider, ClipFluid::None)?;
        Some(if hit.miss { (0, end.floor().as_ivec3(), true) } else { (0, IVec3::from_array(hit.block), false) })
    }

    fn sounds(host: &dyn ClientHost, (body, cell): (u64, IVec3)) {
        let c = cell.as_dvec3() + 0.5;
        let c = if body == 0 { c } else { crate::client::body_pose(body).map_or(c, |p| p.to_world(c)) };
        createui::play(host, ADDED, c, 0.5, 0.95);
        createui::play(host, "minecraft:entity.item_frame.add_item", c, 0.75, 1.0);
    }

    fn say(host: &mut dyn ClientHost, mut line: Text, rgb: u32) {
        line.style.color = Some(format!("#{rgb:06x}"));
        let _ = host.show_action_bar(line);
    }

    /// `selectPos`; false — вторая точка не годится.
    fn select(host: &dyn ClientHost, at: (u64, IVec3), sneaking: bool) -> bool {
        let first = with(|s| s.first);
        match first {
            None => with(|s| s.first = Some(at)),
            Some((body, a)) => {
                if sneaking || body != at.0 || !fits(a.min(at.1), a.max(at.1)) {
                    return false;
                }
                let mut m = UiMsg::at(createui::UI_GLUE_ADD, a);
                m.body = body as i64;
                (m.a, m.b, m.c) = (at.1.x, at.1.y, at.1.z);
                createui::send(m);
                with(|s| s.first = None);
                // Звук второго угла всем, и этому игроку, шлёт сервер.
                return true;
            }
        }
        sounds(host, at);
        true
    }

    /// ПКМ. Some(махнуть ли рукой) — клик наш. `aim` — блок под прицелом.
    pub(crate) fn press_use(host: &dyn ClientHost, press: bool, with_hand: Hand, aim: Option<(u64, IVec3)>) -> Option<bool> {
        let (p, hand) = held(host)?;
        if press && with_hand == Hand::Main {
            if p.entity().is_shift_key_down(host) == Some(true) {
                with(|s| s.first = None);
                return Some(true);
            }
            if aim.is_none() && host.modifiers().alt() {
                let (body, cell, miss) = target(host, p)?;
                if miss && select(host, (body, cell), false) {
                    return Some(true);
                }
            }
        }
        // `RightClickBlock`: сам блок клик не получает.
        let aim = aim.filter(|_| hand == with_hand)?;
        if press {
            select(host, aim, false);
        }
        Some(press)
    }

    /// ЛКМ: убрать область под прицелом; блоки клеем не ломают.
    pub(crate) fn press_attack(host: &dyn ClientHost, press: bool, aim: bool) -> Option<bool> {
        let (_, hand) = held(host)?;
        if press && let Some((a, _)) = with(|s| s.hovered) {
            let mut m = UiMsg::at(createui::UI_HONEY, a.real.lo);
            (m.a, m.b, m.c) = (a.real.hi.x, a.real.hi.y, a.real.hi.z);
            createui::send(m);
            with(|s| s.first = None);
            return Some(true);
        }
        (aim && hand == Hand::Main).then_some(press)
    }

    /// Сдвинуть грань `face` на `delta` клеток внутрь (`extendHoneyBB`).
    fn moved(b: GlueBox, face: IVec3, delta: i32) -> GlueBox {
        let mut out = b;
        if face.element_sum() > 0 {
            out.hi -= face * delta;
        } else {
            out.lo -= face * delta;
        }
        out
    }

    /// Ctrl+колесо; true — прокрутка наша.
    pub(crate) fn scroll(host: &mut dyn ClientHost, delta: f64, modifiers: u32) -> bool {
        let Some((p, _)) = held(&*host).filter(|_| modifiers & 2 != 0) else { return false };
        let Some((area, face)) = with(|s| s.hovered.filter(|_| s.first.is_none())) else { return true };
        let Some(at) = eye(&*host, p).map(|e| local(area.body, e.at)) else { return true };
        let inside = |q: DVec3| q.cmpge(area.lo.as_dvec3()).all() && q.cmplt(area.hi.as_dvec3() + 1.0).all();
        let delta = if at.is_some_and(inside) { -delta } else { delta } as i32;
        let new = moved(area.real, face, delta);
        let wrong = if !new.lo.cmple(new.hi).all() {
            "Contracted area is too small"
        } else if !fits(new.lo, new.hi) {
            "Expanded area is too large"
        } else {
            ""
        };
        if !wrong.is_empty() {
            say(host, Text::literal(wrong), NUH_UH);
        } else if new != area.real {
            let mut m = UiMsg::at(createui::UI_HONEY, area.real.lo);
            (m.a, m.b, m.c) = (area.real.hi.x, area.real.hi.y, area.real.hi.z);
            m.state = new.tag();
            createui::send(m);
            createui::glue_changed(area.real, new);
            let next = moved(GlueBox::new(area.lo, area.hi), face, delta);
            with(|s| s.hovered = Some((Area { real: new, body: area.body, lo: next.lo, hi: next.hi }, face)));
        }
        true
    }

    fn local(body: u64, p: DVec3) -> Option<DVec3> {
        if body == 0 { Some(p) } else { Some(crate::client::body_pose(body)?.to_local(p)) }
    }

    /// Где отрезок `a`..`b` входит в коробку: доля пути и грань (`AABB.clip`).
    fn clip(lo: DVec3, hi: DVec3, a: DVec3, b: DVec3) -> Option<(f64, IVec3)> {
        let d = b - a;
        let mut best: Option<(f64, IVec3)> = None;
        for axis in 0..3 {
            if d[axis].abs() < 1e-7 {
                continue;
            }
            let (plane, sign) = if d[axis] > 0.0 { (lo[axis], -1) } else { (hi[axis], 1) };
            let t = (plane - a[axis]) / d[axis];
            let q = a + d * t;
            let within = (0..3).all(|k| k == axis || (q[k] > lo[k] - 1e-7 && q[k] < hi[k] + 1e-7));
            if t > 0.0 && t < best.map_or(1.0, |x| x.0) && within {
                best = Some((t, kinetics::unit(axis) * sign));
            }
        }
        best
    }

    /// `updateHovered`: ближайшая область на луче впятеро длиннее руки.
    fn hovered(areas: &[Area], e: &Eye) -> Option<(Area, IVec3)> {
        areas
            .iter()
            .filter_map(|a| {
                let (from, to) = (local(a.body, e.at)?, local(a.body, e.at + e.dir * e.reach * 5.0)?);
                let (lo, hi) = (a.lo.as_dvec3(), a.hi.as_dvec3() + 1.0);
                let inside = from.cmpge(lo).all() && from.cmplt(hi).all();
                let (start, end) = if inside { (to, from) } else { (from, to) };
                let (t, face) = clip(lo, hi, start, end)?;
                Some((start.lerp(end, t).distance_squared(from), *a, face))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, a, f)| (a, f))
    }

    /// `clientTick`.
    pub(crate) fn tick(host: &mut dyn ClientHost, glue: &[GlueBox]) {
        let Some((p, _)) = held(&*host) else { return clear() };
        let (Some(e), Some((body, cell, miss))) = (eye(&*host, p), target(&*host, p)) else { return clear() };
        let sneaking = p.entity().is_shift_key_down(&*host) == Some(true);
        let alt = host.modifiers().alt();
        let first = with(|s| s.first);
        let color = if sneaking { DISCARD } else { ACTIVE };
        let shown = match first {
            None => (alt && !host.modifiers().shift()).then_some((body, cell, cell, color)),
            Some((b, a)) => ((alt || !miss) && b == body).then(|| (body, a.min(cell), a.max(cell), color)),
        };
        let areas: Vec<Area> = glue
            .iter()
            .filter(|b| b.honey)
            .filter_map(|b| {
                let (body, lo) = kinetics::client_key(b.lo);
                if body == 0 && plot::in_area(b.lo.x, b.lo.z) {
                    return None;
                }
                let hi = lo + (b.hi - b.lo);
                let at = local(body, e.at)?;
                let gap = at.clamp(lo.as_dvec3(), hi.as_dvec3() + 1.0) - at;
                (gap.abs().max_element() <= crate::cfg::SIM_HONEY_GLUE_RANGE.get() as f64).then_some(Area { real: *b, body, lo, hi })
            })
            .collect();
        let hot = hovered(&areas, &e);
        with(|s| {
            s.areas = areas;
            s.shown = shown;
            s.hovered = hot;
            s.chase = hot.map(|(a, _)| {
                let goal = [a.lo.as_dvec3(), a.hi.as_dvec3() + 1.0];
                // Та же область — та, у которой на месте хотя бы один угол.
                match s.chase {
                    Some((b, _, now)) if b == a.body && (now[0].distance(goal[0]) < 0.01 || now[1].distance(goal[1]) < 0.01) => {
                        (b, now, [now[0].lerp(goal[0], 0.5), now[1].lerp(goal[1], 0.5)])
                    }
                    _ => (a.body, goal, goal),
                }
            });
        });
        // `checkBBValidity`.
        if let Some((_, a)) = first
            && (alt || !miss)
        {
            let (key, dot, rgb) = if !fits(a.min(cell), a.max(cell)) {
                ("too_far", false, DISCARD)
            } else if sneaking {
                ("click_to_discard", true, DISCARD)
            } else {
                ("click_to_confirm", false, ACTIVE)
            };
            let mut line = Text::translate(format!("create.super_glue.{key}"), vec![]);
            if dot {
                line = line.append(Text::literal("."));
            }
            say(host, line, rgb);
        }
    }

    /// Рамка коробки в сетке тела; `faces` — с медовой текстурой и выделенной гранью.
    fn frame(draw: &mut dyn WorldDrawContext, camera: DVec3, pose: Option<&physics::BodyPose>, [a, b]: [DVec3; 2], rgb: u32, width: f64, faces: Option<IVec3>) {
        let shown = |p: DVec3| pose.map_or(p, |f| f.to_world(p));
        if let Some(hot) = faces {
            crate::chassisrange::box_faces(draw, camera, HONEY, rgb, [a, b], hot, pose);
        }
        draw_prisms(draw, camera, (0..3).flat_map(|axis| {
            [(0, 0), (0, 1), (1, 0), (1, 1)].into_iter().map(move |(u, v)| {
                let mut from = a;
                from[(axis + 1) % 3] = if u == 0 { a } else { b }[(axis + 1) % 3];
                from[(axis + 2) % 3] = if v == 0 { a } else { b }[(axis + 2) % 3];
                let mut to = from;
                to[axis] = b[axis];
                (from, to)
            })
        }).map(|(from, to)| Prism { a: shown(from), b: shown(to), width, rgb }));
    }

    pub(crate) fn draw(draw: &mut dyn WorldDrawContext, camera: DVec3, partial: f32) {
        let (areas, hot, shown, chase) = with(|s| {
            let free = s.first.is_none();
            (if free { s.areas.clone() } else { Vec::new() }, s.hovered.filter(|_| free), s.shown, s.chase)
        });
        let t = partial as f64;
        // None — тела уже нет.
        let pose = |body: u64| if body == 0 { Some(None) } else { crate::client::frame_pose(body, t).map(Some) };
        let full = |lo: IVec3, hi: IVec3| [lo.as_dvec3(), hi.as_dvec3() + 1.0];
        for a in areas.iter().filter(|a| hot.is_none_or(|h| h.0 != **a)) {
            let Some(f) = pose(a.body) else { continue };
            frame(draw, camera, f.as_ref(), full(a.lo, a.hi), PASSIVE, 1.0 / 64.0, None);
        }
        if let Some((a, face)) = hot && let Some(f) = pose(a.body) {
            let b = chase.map_or(full(a.lo, a.hi), |(_, old, now)| [old[0].lerp(now[0], t), old[1].lerp(now[1], t)]);
            frame(draw, camera, f.as_ref(), b, ACTIVE, 1.0 / 16.0, Some(face));
        }
        if let Some((body, lo, hi, rgb)) = shown && let Some(f) = pose(body) {
            frame(draw, camera, f.as_ref(), full(lo, hi), rgb, 1.0 / 16.0, Some(IVec3::ZERO));
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn scroll_moves_only_the_aimed_face() {
            let b = GlueBox::new(IVec3::ZERO, IVec3::splat(3));
            assert_eq!(moved(b, IVec3::X, 1), GlueBox::new(IVec3::ZERO, IVec3::new(2, 3, 3)));
            assert_eq!(moved(b, IVec3::X, -2), GlueBox::new(IVec3::ZERO, IVec3::new(5, 3, 3)));
            assert_eq!(moved(b, IVec3::NEG_Y, 1), GlueBox::new(IVec3::Y, IVec3::splat(3)));
            assert_eq!(moved(b, IVec3::NEG_Y, -1), GlueBox::new(IVec3::NEG_Y, IVec3::splat(3)));
        }

        #[test]
        fn aim_from_inside_finds_the_far_face() {
            let a = Area { real: GlueBox::new(IVec3::ZERO, IVec3::splat(3)), body: 0, lo: IVec3::ZERO, hi: IVec3::splat(3) };
            let look = |at: DVec3| hovered(&[a], &Eye { at, dir: DVec3::X, reach: 4.5 }).map(|x| x.1);
            assert_eq!(look(DVec3::new(-3.0, 1.5, 1.5)), Some(IVec3::NEG_X));
            assert_eq!(look(DVec3::splat(1.5)), Some(IVec3::X));
            assert_eq!(look(DVec3::new(-30.0, 1.5, 1.5)), None);
        }

        #[test]
        fn side_limit() {
            assert!(fits(IVec3::ZERO, IVec3::splat(47)));
            assert!(!fits(IVec3::ZERO, IVec3::new(48, 0, 0)));
            assert!(!fits(IVec3::splat(i32::MIN), IVec3::splat(i32::MAX)));
        }
    }
}
