//! Create Simulated (MIT) — MergingGlueBlock, MergingGlueBlockEntity, MergingGlueItemHandler,
//! PlaceMergingGluePacket, MergingGlueRenderer. Слизь на гранях двух тел сводит их за полсекунды
//! и делает одним телом.
use super::*;
use crate::spring::client::Spot;
use crate::spring::{block_face, facing_of, pack, seen, side, side_code, unpack};
use createui::UiMsg;
use mod_api::{BlockEntityPart, BlockPart, Compound, Registrar, Tag};
use rapier3d_f64::glamx::DQuat;
use std::sync::{LazyLock, Mutex};

pub(crate) const ID: &str = "simulated:merging_glue";
/// Тег `simulated:merging_glue` — `#c:slime_balls`.
const ITEM: &str = "minecraft:slime_ball";
/// `SimAssembly.mergingGlueRange`
/// `DURATION`, `WAIT_ASSEMBLE`
const DURATION: f64 = 10.0;
const WAIT: u32 = 2;
/// Сколько тиков ждать, пока снятая слизь уйдёт из блоков тел.
const GIVE_UP: u32 = 40;

/// `getCenter`: середина грани под слизью.
fn center(cell: IVec3, facing: IVec3) -> DVec3 {
    cell.as_dvec3() + 0.5 - facing.as_dvec3() * 0.5
}

// ───────────────────────── сервер ─────────────────────────

/// Пара, которую сводит первая слизь.
#[derive(Clone, Copy, Debug)]
struct Pair {
    own: IVec3,
    facing: IVec3,
    other: IVec3,
    other_facing: IVec3,
    age: u32,
    /// Каким станет поворот второго тела в сетке первого.
    turn: DQuat,
    broken: bool,
    /// `startPartnerPosition`, `startPartnerOrientation`: в сетке первого тела.
    start: Option<(DVec3, DQuat)>,
}

static PAIRS: LazyLock<Mutex<HashMap<String, Vec<Pair>>>> = LazyLock::new(Default::default);

fn with<R>(f: impl FnOnce(&mut HashMap<String, Vec<Pair>>) -> R) -> R {
    f(&mut PAIRS.lock().unwrap_or_else(|e| e.into_inner()))
}

pub(crate) fn clear_server() {
    with(HashMap::clear);
}

/// `startControlling`: ближайший поворот на 90°, при котором грани смотрят друг на друга.
fn end_turn(facing: IVec3, other: IVec3, now: DQuat) -> DQuat {
    use std::f64::consts::{FRAC_PI_2, PI};
    if facing.y != 0 {
        // `getClosestYaw`
        let yaw = 2.0 * (-now.y).atan2(now.w);
        return DQuat::from_rotation_y(-(yaw / FRAC_PI_2 + 0.5).floor() * FRAC_PI_2);
    }
    let yaw = |v: IVec3| f64::from(v.x).atan2(f64::from(v.z));
    let turn = yaw(other) - yaw(facing);
    DQuat::from_rotation_y(if (facing.x != 0) == (other.x != 0) { turn + PI } else { turn })
}

/// Доля пути к тику `age` у сдвига и у поворота (поворот идёт вдвое быстрее).
fn progress(age: u32) -> (f64, f64) {
    let at = (f64::from(age) / DURATION).powi(5).clamp(0.0, 1.0);
    (at, (at * 2.0).clamp(0.0, 1.0))
}

fn is_glue(host: &dyn Host, level: LevelRef, p: IVec3) -> bool {
    kinetics::block_of(&crate::transport::state_at(host, level, p)) == ID
}

fn break_glue(host: &mut dyn ServerHost, level: LevelRef, cells: [IVec3; 2]) {
    for q in cells {
        if is_glue(&*host, level, q) {
            let _ = level.destroy_block(host, q.to_array(), true, None, false);
        }
    }
}

fn tick(host: &mut dyn ServerHost, b: &mut crate::api::bodies::Bodies<'_>) {
    let dim = b.dimension.to_owned();
    let mut pairs = with(|p| p.remove(&dim)).unwrap_or_default();
    if pairs.is_empty() {
        return;
    }
    pairs.retain_mut(|p| step(host, b, p));
    if !pairs.is_empty() {
        // Новые пары могли встать, пока старые двигались.
        with(|all| all.entry(dim).or_default().append(&mut pairs));
    }
}

/// Один тик пары; `false` — она закончила.
fn step(host: &mut dyn ServerHost, b: &mut crate::api::bodies::Bodies<'_>, p: &mut Pair) -> bool {
    let level = b.level;
    let (Some(own), Some(other)) = (b.at_plot(p.own.to_array()), b.at_plot(p.other.to_array())) else {
        break_glue(host, level, [p.own, p.other]);
        return false;
    };
    if own == other || (!p.broken && !(is_glue(&*host, level, p.own) && is_glue(&*host, level, p.other))) {
        break_glue(host, level, [p.own, p.other]);
        return false;
    }
    let (to, at) = (center(p.own, p.facing).to_array(), center(p.other, p.other_facing).to_array());
    // Путь отсчитан от начала, а не от того, где тела оказались: вес и толчки его не сбивают.
    if p.start.is_none() {
        p.start = b.relative(other, own, at).map(|(at, turn)| (DVec3::from_array(at), DQuat::from_array(turn)));
    }
    p.age += 1;
    if let Some((from, spin)) = p.start {
        let (moved, turned) = progress(p.age);
        let goal = from.lerp(DVec3::from_array(to), moved);
        b.pull_together(other, own, at, goal.to_array(), spin.slerp(p.turn, turned).to_array());
    }
    if p.age <= DURATION as u32 + WAIT {
        return true;
    }
    if !p.broken {
        break_glue(host, level, [p.own, p.other]);
        p.broken = true;
        return true;
    }
    // Снятый блок уходит из тела не сразу, а до того занимал бы место.
    if b.at(p.own.to_array()).is_some() || b.at(p.other.to_array()).is_some() {
        return p.age < GIVE_UP;
    }
    // Лёгкое тело становится частью тяжёлого; но то, что держит поворотный подшипник, остаётся на нём.
    let held = |id: u64| b.world.subs.get(&id).is_some_and(crate::transport::is_contraption);
    let own_stays = if held(own) == held(other) { b.mass(other) < b.mass(own) } else { held(own) };
    if own_stays {
        b.merge(host, other, own, at, to, p.turn.to_array());
    } else {
        b.merge(host, own, other, to, at, p.turn.inverse().to_array());
    }
    false
}

/// `PlaceMergingGluePacket.handle`; слизь при этом не тратится, как и у Simulated.
pub(crate) fn from_player(host: &mut dyn ServerHost, world: &LevelWorld, level: LevelRef, dim: &str, p: PlayerRef, m: &UiMsg) {
    let hand = if m.value / 36 == 1 { Hand::Off } else { Hand::Main };
    let living = mod_api::LivingRef::new(p.entity());
    if living.hand_item(&*host, hand).is_none_or(|s| s.count() == 0 || s.item().id(&*host) != ITEM) {
        return;
    }
    if p.is_spectator(&*host) != Some(false) || p.may_build(&*host) != Some(true) {
        return;
    }
    let Some(eye) = p.entity().eye_position(&*host).map(v3) else { return };
    let (near, far) = (side(m.value % 6), side(m.value / 6 % 6));
    let (a, b) = (m.pos() + near, m.other() + far);
    let body = |q: IVec3| bearing::parent_of(world, q, 0).map(|(id, _)| id);
    let (Some(own), Some(other)) = (body(m.pos()), body(m.other())) else { return };
    // Постройка механизма Create — не физическое тело; плита поворотного подшипника — тело.
    let mechanism = |id: u64| {
        world.subs.get(&id).is_some_and(|s| {
            crate::transport::is_contraption(s) && s.bearing.is_none_or(|(at, _)| kinetics::block_of(&crate::transport::state_at(&*host, level, at)) != crate::swivel::ID)
        })
    };
    let swung = |id: u64| world.subs.get(&id).is_some_and(|s| s.bearing.is_some());
    if mechanism(own) || mechanism(other) || swung(own) && swung(other) {
        return;
    }
    let (Some(from), Some(to)) = (seen(world, m.pos()), seen(world, m.other())) else { return };
    let reach = living.attribute_value(&*host, "minecraft:block_interaction_range").unwrap_or(4.5) + 4.0;
    let fits = if near.y != 0 { far == -near } else { far.y == 0 };
    if own == other || a == b || !fits || to.distance(eye) > reach + 1.0 || from.distance_squared(to) > crate::cfg::SIM_MERGING_GLUE_RANGE.wide() * crate::cfg::SIM_MERGING_GLUE_RANGE.wide() {
        return;
    }
    let free = |q: IVec3| level.block_state(&*host, q.to_array()).is_some_and(|s| host.block_states().replaceable(s) == Some(true));
    if !free(a) || !free(b) {
        return;
    }
    for (at, facing, goal, controller) in [(a, near, b, true), (b, far, a, false)] {
        let (axis, sign) = kinetics::axis_sign(facing);
        let state = format!("{ID}[facing={}]", mech::facing_name(axis, sign));
        let done = host.block_state_id(&state).is_some_and(|s| level.set_block(host, at.to_array(), s, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS).is_ok());
        let Some(be) = host.block_entity(level, at.to_array()).filter(|_| done) else {
            break_glue(host, level, [a, b]);
            return;
        };
        let mut c = Compound::new();
        c.insert("Controller".into(), Tag::Byte(controller as i8));
        c.insert("PartnerPosition".into(), Tag::Long(pack(goal)));
        let _ = be.merge_data(host, c);
        host.block_entity_sync(at.to_array());
    }
    let _ = p.award_stat(host, mod_api::StatType::Used, ITEM, 1);
    let (Some(x), Some(y)) = (world.scene.pose(own), world.scene.pose(other)) else { return };
    let turn = end_turn(near, far, x.rotation.inverse() * y.rotation);
    with(|all| all.entry(dim.to_owned()).or_default().push(Pair { own: a, facing: near, other: b, other_facing: far, age: 0, turn, broken: false, start: None }));
}

struct Glue;

#[mod_api::horizon_part]
impl BlockPart for Glue {
    fn can_survive(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::CanSurviveEvent) -> Option<bool> {
        let s = level.state_string(e.state).filter(|s| kinetics::block_of(s) == ID)?;
        let f = facing_of(&s);
        let under = IVec3::new(e.pos.x, e.pos.y, e.pos.z) - f;
        Some(level.face_sturdy(under.to_array(), block_face(f), mod_api::SupportType::Full).unwrap_or(true))
    }

    fn update_shape(&self, level: &mut dyn mod_api::LevelTicksHost, e: &mut mod_api::UpdateShapeEvent) -> Option<mod_api::BlockState> {
        let s = level.state_string(e.state).filter(|s| kinetics::block_of(s) == ID)?;
        let f = facing_of(&s);
        let under = IVec3::new(e.pos.x, e.pos.y, e.pos.z) - f;
        let gone = crate::api::vec_of(e.direction) == -f && level.face_sturdy(under.to_array(), block_face(f), mod_api::SupportType::Full) == Some(false);
        if gone { level.block_state_id("minecraft:air") } else { None }
    }
}

#[mod_api::horizon_part]
impl BlockEntityPart for Glue {
    fn block_entity_ticks(&self, _: &dyn Host, e: &mut mod_api::BlockEntityTicksEvent<'_>) {
        e.ticks = true;
    }

    /// Слизь без пары (после перезапуска мира или снятой второй) пропадает.
    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut mod_api::BlockEntityTickEvent<'_>) {
        *e.reply = mod_api::BlockEntityTickReply::Unchanged;
        let pos = IVec3::from_array(e.pos);
        let dim = host.dimension().to_owned();
        // Пару, которую сейчас двигают, на миг нет в списке: тела и блоки ходят по очереди.
        if with(|all| all.get(&dim).is_some_and(|l| l.iter().any(|p| p.own == pos || p.other == pos))) {
            return;
        }
        let Some(level) = level_of(&*host, &dim) else { return };
        let _ = level.destroy_block(host, e.pos, true, None, false);
    }

    fn block_entity_update_tag(&self, e: &mut mod_api::BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let mut c = Compound::new();
        for k in ["Controller", "PartnerPosition"] {
            if let Some(v) = e.entity.nbt.get(&k.into()) {
                c.insert(k.into(), v.clone());
            }
        }
        Some(c)
    }

    fn block_entity_render_bounding_box(&self, _: &dyn mod_api::ClientHost, e: &mut mod_api::BlockEntityRenderBoundingBoxEvent<'_>) {
        *e.bounds = [-8.0, -8.0, -8.0, 9.0, 9.0, 9.0];
    }

    fn block_entity_submit(&self, host: &dyn mod_api::ClientHost, e: &mut mod_api::BlockEntitySubmitEvent<'_>) {
        client::draw_strands(host, e);
    }
}

pub(crate) fn register(r: &mut dyn Registrar) {
    let ty = r.block_entity_type(ID).blocks(&[ID]).build();
    if let Err(e) = r.block_entity_part(&ty, Glue) {
        eprintln!("physblock: merging glue not registered: {e:?}");
    }
    crate::api::bodies::on_tick(tick);
}

// ───────────────────────── клиент ─────────────────────────

pub(crate) mod client {
    use super::*;
    use mod_api::{ClientHost, Text, WorldDrawContext};

    const LIME: u32 = 0x9E_DE73;
    const RED: u32 = 0xFF_7171;
    const ORANGE: u32 = 0xFF_A166;

    #[derive(Default)]
    struct St {
        first: Option<Spot>,
        aim: Option<(Spot, u32)>,
        /// Клик видит игру только для чтения: надпись показывает следующий тик.
        say: Option<Text>,
    }

    static ST: Mutex<St> = Mutex::new(St { first: None, aim: None, say: None });

    fn st<R>(f: impl FnOnce(&mut St) -> R) -> R {
        f(&mut ST.lock().unwrap_or_else(|e| e.into_inner()))
    }

    pub(crate) fn clear() {
        st(|s| *s = St::default());
    }

    fn holds(host: &dyn ClientHost, hand: Hand) -> bool {
        host.local_player().and_then(|p| mod_api::LivingRef::new(p.entity()).hand_item(host, hand)).is_some_and(|s| s.item().id(host) == ITEM)
    }

    fn say(key: &str, rgb: u32) {
        let mut line = Text::translate(format!("simulated.merging_glue.{key}"), vec![]);
        line.style.color = Some(format!("#{rgb:06x}"));
        st(|s| s.say = Some(line));
    }

    fn reset(tell: bool) {
        if st(|s| s.first.take()).is_some() && tell {
            say("connection_terminated", ORANGE);
        }
    }

    fn apart(a: &Spot, b: &Spot) -> f64 {
        let at = |s: &Spot| {
            let c = s.cell.as_dvec3() + 0.5;
            if s.body == 0 { Some(c) } else { crate::client::body_pose(s.body).map(|p| p.to_world(c)) }
        };
        at(a).zip(at(b)).map_or(f64::INFINITY, |(a, b)| a.distance_squared(b))
    }

    /// `onItemUseBlock`: первое, что мешает, — в том же порядке, что у Simulated.
    fn wrong(host: &dyn ClientHost, s: &Spot, first: Option<&Spot>) -> Option<&'static str> {
        if s.body == 0 {
            return Some("only_between_sub_levels");
        }
        let level = host.local_player()?.entity().level(host)?;
        if first.is_some_and(|f| apart(f, s) > crate::cfg::SIM_MERGING_GLUE_RANGE.wide() * crate::cfg::SIM_MERGING_GLUE_RANGE.wide()) {
            return Some("out_of_range");
        }
        if first.is_some_and(|f| f.real + f.face == s.real + s.face) {
            return Some("same_block");
        }
        if level.block_state(host, (s.real + s.face).to_array()).is_some_and(|b| host.block_states().replaceable(b) == Some(false)) {
            return Some("block_exists");
        }
        if let Some(f) = first {
            if (f.face.y == 0) != (s.face.y == 0) {
                return Some("invalid_directions.horizontal_vertical");
            }
            if f.face == s.face && s.face.y != 0 {
                return Some(if s.face.y > 0 { "invalid_directions.up_up" } else { "invalid_directions.down_down" });
            }
            if f.body == s.body {
                return Some("same_sub_level");
            }
        }
        // `canSupportGlue`: касается ли форма блока этой грани.
        let axis = kinetics::axis_sign(s.face).0;
        // Форму даёт само состояние: клетки участка у клиента коллизий не отдают.
        let boxes = level.block_state(host, s.real.to_array()).and_then(|b| level.block_shape(host, b, s.real.to_array(), mod_api::BlockShapeKind::Collision));
        let touches = boxes.is_none_or(|all| all.iter().any(|b| if s.face[axis] > 0 { b[axis + 3] > 0.999 } else { b[axis] < 0.001 }));
        (!touches).then_some("not_enough_support")
    }

    /// ПКМ. Some(махнуть ли рукой) — клик наш.
    pub(crate) fn press_use(host: &dyn ClientHost, press: bool, hand: Hand, aim: Option<Spot>, sneaking: bool) -> Option<bool> {
        if !holds(host, hand) {
            return None;
        }
        if sneaking {
            if press {
                reset(true);
            }
            return None;
        }
        let spot = aim?;
        let first = st(|s| s.first);
        if let Some(why) = wrong(host, &spot, first.as_ref()) {
            // Без первой метки о слабой опоре Simulated молчит.
            if press && !(first.is_none() && why == "not_enough_support") {
                say(why, RED);
            }
            return None;
        }
        if press {
            match first {
                None => st(|s| s.first = Some(spot)),
                Some(f) => {
                    let mut m = UiMsg::at(createui::UI_MERGE, f.real);
                    (m.a, m.b, m.c) = (spot.real.x, spot.real.y, spot.real.z);
                    m.value = side_code(f.face) + side_code(spot.face) * 6 + if hand == Hand::Off { 36 } else { 0 };
                    createui::send(m);
                    st(|s| s.first = None);
                }
            }
        }
        Some(press)
    }

    /// Метка: грань блока, 0.8 на 0.8 и толщиной 0.2.
    fn mark(s: &Spot) -> [DVec3; 2] {
        let f = s.face.as_dvec3();
        let c = s.cell.as_dvec3() + 0.5 + f * 0.5;
        let half = DVec3::splat(0.4) - f.abs() * 0.3;
        [c - half, c + half]
    }

    pub(crate) fn tick(host: &mut dyn ClientHost, aim: Option<Spot>) {
        if !holds(&*host, Hand::Main) && !holds(&*host, Hand::Off) {
            reset(true);
        }
        if let Some(line) = st(|s| s.say.take()) {
            let _ = host.show_action_bar(line);
        }
        let first = st(|s| s.first);
        let shown = first.zip(aim.filter(|a| a.body != 0)).map(|(f, a)| (a, if wrong(&*host, &a, Some(&f)).is_some() { RED } else { LIME }));
        st(|s| s.aim = shown);
        let (Some(f), Some((a, rgb)), Some(key)) = (first, shown, crate::spring::client::DUST.get()) else { return };
        let point = |s: &Spot| {
            let [lo, hi] = mark(s);
            crate::client::body_pose(s.body).map(|p| p.to_world((lo + hi) / 2.0))
        };
        let (Some(from), Some(to)) = (point(&f), point(&a)) else { return };
        let color = [16, 8, 0].map(|s| ((rgb >> s) & 0xFF) as f32 / 255.0);
        let mut wave = || 0.8 * (crate::fx::rand() * 0.5 - 0.25);
        let spread = DVec3::new(wave(), wave(), wave());
        let at = from.lerp(to, crate::fx::rand() * 0.8 + 0.1) + spread;
        host.add_particle(&mod_api::ParticleOptions::dust(key.clone(), color, 1.0), at.to_array(), [0.0; 3]);
    }

    pub(crate) fn draw(draw: &mut dyn WorldDrawContext, camera: DVec3, partial: f32) {
        let (first, aim) = st(|s| (s.first, s.aim));
        for (s, rgb) in first.map(|f| (f, LIME)).into_iter().chain(aim) {
            crate::spring::client::outline(draw, camera, partial, &s, mark(&s), rgb);
        }
    }

    /// `getClockWise`
    fn clockwise(f: DVec3) -> DVec3 {
        DVec3::new(-f.z, 0.0, f.x)
    }

    /// `MergingGlueRenderer`: две нити крест-накрест между гранями.
    pub(super) fn draw_strands(host: &dyn ClientHost, e: &mut mod_api::BlockEntitySubmitEvent<'_>) {
        let nbt = &e.entity.nbt;
        if !matches!(nbt.get(&"Controller".into()), Some(Tag::Byte(1))) {
            return;
        }
        let Some(Tag::Long(goal)) = nbt.get(&"PartnerPosition".into()) else { return };
        let (goal, pos) = (unpack(*goal), IVec3::from_array(e.pos));
        let Some(level) = host.local_player().and_then(|p| p.entity().level(host)) else { return };
        let (Some(state), there) = (host.block_state_string(e.state), crate::transport::state_at(host, level, goal)) else { return };
        if kinetics::block_of(&there) != ID {
            return;
        }
        let partial = e.draw.partial();
        let ((body, cell), (far_body, far_cell)) = (kinetics::client_key(pos), kinetics::client_key(goal));
        let pose = |id: u64| if id == 0 { None } else { crate::client::frame_pose(id, partial as f64) };
        let (Some(own), Some(other)) = (pose(body), pose(far_body)) else { return };
        let (facing, far_facing) = (facing_of(&state), facing_of(&there));
        let flat = facing.y == 0;
        let (right, up) = if flat { (clockwise(facing.as_dvec3()), DVec3::Y) } else { (DVec3::Z, DVec3::X) };
        let (far_right, far_up) = if flat { (-clockwise(far_facing.as_dvec3()), DVec3::Y) } else { (DVec3::Z, DVec3::X) };
        let turn = own.rotation.inverse() * other.rotation;
        let (far_right, far_up) = (turn * far_right, turn * far_up);
        let start = center(cell, facing) - cell.as_dvec3();
        let end = own.to_local(other.to_world(center(far_cell, far_facing))) - cell.as_dvec3();
        for ((x, y), (z, w)) in [((0.25, 0.25), (0.45, 0.3)), ((0.6, 0.6), (0.65, 0.7))] {
            let shift = |v: f64| (v - 0.5) * 0.75;
            let a = start + right * shift(x) + up * shift(y);
            let b = end + far_right * shift(z) + far_up * shift(w);
            for (from, to) in [(up, far_up), (right, far_right)] {
                let p = |v: DVec3| [v.x as f32, v.y as f32, v.z as f32];
                let c = [p(a - from * 0.5), p(a + from * 0.5), p(b + to * 0.5), p(b - to * 0.5)];
                // Углы (u, v): (0,0) (0,16) (16,16) (16,0); вторая сторона — в обратном порядке.
                e.draw.quad("simulated:block/merging_glue/strand", c, [0.0, 0.0, 16.0, 16.0], 0xFF_FFFF);
                e.draw.quad("simulated:block/merging_glue/strand", [c[3], c[2], c[1], c[0]], [16.0, 0.0, 0.0, 16.0], 0xFF_FFFF);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn faces_end_up_looking_at_each_other() {
        let sides = [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z];
        for a in sides {
            for b in sides {
                let got = end_turn(a, b, DQuat::IDENTITY) * b.as_dvec3();
                assert!(got.distance(-a.as_dvec3()) < 1e-9, "{a} {b} {got}");
            }
        }
    }

    #[test]
    fn upright_pair_takes_the_nearest_quarter() {
        for deg in [-170.0_f64, -80.0, -10.0, 0.0, 44.0, 46.0, 100.0, 179.0] {
            let q = end_turn(IVec3::Y, IVec3::NEG_Y, DQuat::from_rotation_y(deg.to_radians()));
            let want = DQuat::from_rotation_y((deg / 90.0).round().to_radians() * 90.0);
            assert!(q.dot(want).abs() > 1.0 - 1e-9, "{deg}");
        }
    }

    #[test]
    fn pull_starts_slow_and_arrives_in_ten_ticks() {
        assert_eq!(progress(0), (0.0, 0.0));
        assert!(progress(5).0 < 0.04);
        assert_eq!(progress(10), (1.0, 1.0));
    }
}
