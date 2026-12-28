//! `NavTableBlock`, its block entity and renderer, and the four `NavigationTarget`s.
//!
//! Not here: banners on maps (the game does not give a map's banners to mods). A lodestone that moves
//! with a contraption is followed by the tables that already point at it, not by compasses elsewhere.

use super::*;
use mod_api::ItemStack;

const STACK: &str = "CurrentStack";
pub(super) const ANGLE: &str = "RelativeAngle";
pub(super) const POWERS: &str = "PbPowers";
/// Who put the recovery compass in, and where they died last.
const PLACER: &str = "PbPlacer";
const DEATH: &str = "PbDeath";
const DEATH_DIM: &str = "PbDeathDim";
const TARGET: &str = "CurrentTarget";
const INDICATOR: &str = "simulated:block/navigation_table/redstone_indicator";
const POINTER_MODEL: &str = "simulated:block/navigation_table/nav_table_pointer";

const COMPASS: &str = "minecraft:compass";
const RECOVERY: &str = "minecraft:recovery_compass";
const MAP: &str = "minecraft:filled_map";

/// Items with `SimDataComponents.TARGET`.
pub(super) fn is_target(item: &str) -> bool {
    matches!(item, COMPASS | RECOVERY | MAP | MAGNET)
}

fn stack(host: &dyn Host, data: &Compound) -> Option<ItemStack> {
    crate::filters::slot_load(host, data, STACK)
}

fn id_of(host: &dyn Host, s: &ItemStack) -> String {
    s.item().id(host).as_str().to_owned()
}

/// Distances to the target for the display link: now, half a second ago, ticks since.
static AWAY: LazyLock<Mutex<HashMap<Cell, (f64, f64, i32)>>> = LazyLock::new(Default::default);
/// Lodestones pointed at, and where they have gone.
static STONES: LazyLock<Mutex<HashMap<Cell, IVec3>>> = LazyLock::new(Default::default);

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub(super) fn clear_server() {
    lock(&AWAY).clear();
    lock(&STONES).clear();
    lock(&HELD).clear();
}

fn get<'a>(c: &'a Compound, key: &str) -> Option<&'a Tag> {
    c.get(&key.into())
}

/// The lodestone a compass is bound to, in this dimension.
fn lodestone(item: &ItemStack, dim: &str) -> Option<IVec3> {
    let Tag::Compound(tracker) = crate::package::own(item, "minecraft:lodestone_tracker")? else { return None };
    let Some(Tag::Compound(target)) = get(&tracker, "target") else { return None };
    let Some(Tag::String(there)) = get(target, "dimension") else { return None };
    let Some(Tag::IntArray(p)) = get(target, "pos") else { return None };
    (there.to_string_lossy() == dim && p.len() == 3).then(|| IVec3::new(p[0], p[1], p[2]))
}

/// The nearest marker of `nav_table_findable` on a map.
fn on_map(item: &ItemStack, from: DVec3) -> Option<DVec3> {
    crate::package::own(item, "minecraft:map_id")?;
    let Tag::Compound(marks) = crate::package::own(item, "minecraft:map_decorations")? else { return None };
    let real = |t: Option<&Tag>| match t {
        Some(Tag::Double(v)) => Some(f64::from_bits(*v)),
        _ => None,
    };
    marks
        .iter()
        .filter_map(|(_, m)| {
            let Tag::Compound(m) = m else { return None };
            let Some(Tag::String(kind)) = get(m, "type") else { return None };
            FINDABLE.contains(&kind.to_string_lossy().trim_start_matches("minecraft:")).then_some(())?;
            Some(DVec3::new(real(get(m, "x"))?, from.y, real(get(m, "z"))?))
        })
        .min_by(|a, b| a.distance_squared(from).total_cmp(&b.distance_squared(from)))
}

/// `simulated:nav_table_findable`.
const FINDABLE: [&str; 11] = [
    "village_desert", "village_plains", "village_savanna", "village_snowy", "village_taiga", "jungle_temple", "swamp_hut", "trial_chambers", "mansion", "monument", "red_x",
];

fn center(p: IVec3) -> DVec3 {
    p.as_dvec3() + 0.5
}

/// `NavigationTarget.getTarget`, in the world.
fn target(t: &mut Ticked<'_>, item: &ItemStack, at: DVec3) -> Option<DVec3> {
    match id_of(&*t.host, item).as_str() {
        MAGNET => Some(at + DVec3::NEG_Z * 10.0),
        MAP => on_map(item, at),
        COMPASS => {
            if let Some(stone) = lodestone(item, t.dim) {
                let now = *lock(&STONES).entry((t.dim.to_owned(), stone)).or_insert(stone);
                return Some(probe(t.dim, now, Want::Pose).map_or(center(now), |g| g.at));
            }
            t.level.respawn_data(&*t.host).map(|r| center(IVec3::from_array(r.pos)))
        }
        RECOVERY => {
            let Some(Tag::IntArray(who)) = t.data.get(&PLACER.into()).cloned() else { return None };
            let who = who.iter().fold(0u128, |v, i| v << 32 | u128::from(*i as u32));
            let players = t.host.players().server_players();
            if let Some(p) = players.into_iter().find(|p| p.uuid() == who) {
                let Some(place) = p.last_death_location(&*t.host) else {
                    t.changed |= t.data.remove(&DEATH.into()).is_some();
                    return None;
                };
                let b = place.pos();
                t.put(DEATH, Tag::IntArray(vec![b.x, b.y, b.z]), false);
                t.put(DEATH_DIM, Tag::String(place.dimension().to_string().as_str().into()), false);
            }
            let (Some(Tag::IntArray(p)), Some(Tag::String(d))) = (t.data.get(&DEATH.into()), t.data.get(&DEATH_DIM.into())) else { return None };
            (d.to_string_lossy() == t.dim && p.len() == 3).then(|| center(IVec3::new(p[0], p[1], p[2])))
        }
        _ => None,
    }
}

/// `Direction.getRotation`.
fn rotation(d: Direction) -> DQuat {
    let z = match d {
        Direction::Up => return DQuat::IDENTITY,
        Direction::Down => return DQuat::from_rotation_x(std::f64::consts::PI),
        Direction::North => 180.0f64,
        Direction::South => 0.0,
        Direction::West => 90.0,
        Direction::East => -90.0,
    };
    DQuat::from_rotation_x(std::f64::consts::FRAC_PI_2) * DQuat::from_rotation_z(z.to_radians())
}

/// `updateCurrentAngle`; `way` leads to the target, in the block's own axes.
fn angle(facing: Direction, way: DVec3) -> f32 {
    let v = rotation(facing).inverse() * way.normalize_or_zero();
    (360.0 + v.z.atan2(v.x).to_degrees() as f32) % 360.0
}

/// `calculateSideStrength` for each side that is asked: the most towards the target.
fn powers(facing: Direction, way: DVec3) -> [i32; 6] {
    let up = vec(facing).as_dvec3();
    let flat = way - up * way.dot(up);
    let distance = flat.length();
    SIDES.map(|d| {
        if distance < 2.0 - 1e-4 || axis_of(d) == axis_of(facing) {
            return 0;
        }
        let dot = (flat.dot(vec(d).as_dvec3()) / distance).clamp(-1.0, 1.0);
        ((dot.asin() / std::f64::consts::PI * 30.0 + 0.5) as i32).max(0)
    })
}

pub(super) fn tick(t: &mut Ticked<'_>) {
    let facing = State::new(t.state).facing().unwrap_or(Direction::Up);
    let item = stack(&*t.host, t.data);
    match (&item, t.data.get(&STACK.into())) {
        (Some(i), Some(tag)) => {
            let mut held = lock(&HELD);
            if held.get(&t.pos).is_none_or(|h| h.0 != *tag) {
                held.insert(t.pos, (tag.clone(), i.clone()));
            }
        }
        _ => {
            lock(&HELD).remove(&t.pos);
        }
    }
    // Without a body the pose is known at once.
    let got = probe(t.dim, t.pos, Want::Pose).unwrap_or(Got { at: center(t.pos), axes: DMat3::IDENTITY, ..Got::default() });
    let goal = item.as_ref().and_then(|i| target(t, i, got.at));
    if goal.is_some_and(|g| g.distance(got.at) >= 5000.0) && t.level.game_time(&*t.host).is_some_and(|n| n % 40 == 0) {
        awards::nearby(t.host, t.level, t.pos, "far_from_home", 10.0);
    }
    let way = goal.map(|g| got.axes.transpose() * (g - got.at));
    let turned = way.map_or(0.0, |w| angle(facing, w));
    if (float(t.data, ANGLE, 0.0) - turned).abs() > 0.02 {
        t.put(ANGLE, Tag::Float(turned.to_bits()), true);
    }
    let key = (t.dim.to_owned(), t.pos);
    if item.is_some() {
        let mut away = lock(&AWAY);
        let a = away.entry(key).or_insert((0.0, 0.0, 0));
        if a.2 > 10 {
            *a = (goal.map_or(-1.0, |g| g.distance(got.at)), a.0, 0);
        }
        a.2 += 1;
    } else {
        lock(&AWAY).remove(&key);
    }
    let power = way.map_or([0; 6], |w| powers(facing, w));
    t.put(POWERS, Tag::IntArray(power.to_vec()), true);
    if goal.is_some() != t.data.get(&TARGET.into()).is_some() {
        t.changed = true;
        t.sync = true;
        if goal.is_some() {
            t.data.insert(TARGET.into(), Tag::Byte(1));
        } else {
            t.data.remove(&TARGET.into());
        }
    }
    if give(t.dim, t.pos, power) {
        let mut cells = vec![t.pos];
        cells.extend(SIDES.into_iter().filter(|d| axis_of(*d) != axis_of(facing)).map(|d| t.pos + vec(d)));
        t.update(t.state, &cells);
    }
}

/// `switchStacks`.
pub(super) fn click(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, click: &mod_api::BlockClick<'_>) -> bool {
    let (Some(player), Some(be)) = (host.player(click.player), host.block_entity(level, pos.to_array())) else { return false };
    let mut data = be.data(&*host).unwrap_or_default();
    let old = stack(&*host, &data);
    let held = click.stack.filter(|s| s.count() > 0);
    let wanted = held.map(|s| id_of(&*host, s));
    if wanted.as_deref().is_some_and(|w| !is_target(w)) || wanted.is_none() && old.is_none() {
        return false;
    }
    crate::filters::slot_save(&*host, &mut data, STACK, held);
    let empty = Tag::IntArray(Vec::new());
    let placer = if wanted.as_deref() == Some(RECOVERY) {
        let id = player.uuid();
        Tag::IntArray([96, 64, 32, 0].map(|s| (id >> s) as u32 as i32).to_vec())
    } else {
        empty.clone()
    };
    data.insert(PLACER.into(), placer);
    data.insert(DEATH.into(), empty);
    if be.merge_data(host, data).is_err() {
        return false;
    }
    host.block_entity_sync(pos.to_array());
    if let Some(s) = held
        && player.is_creative(&*host) != Some(true)
    {
        let _ = mod_api::LivingRef::new(player.entity()).set_hand_item(host, click.hand, s.clone().shrink(1));
    }
    let sound = if held.is_some() { "minecraft:entity.item_frame.add_item" } else { "minecraft:entity.item.pickup" };
    if let Some(s) = old {
        crate::stockticker::give_back(host, player, s);
    }
    crate::sounds::play(host, level, sound, center(pos).to_array(), mod_api::SoundSource::Players, 0.75, 0.8 + crate::fx::rand() as f32 * 0.4);
    true
}

/// What lies in the tables, for `dropHeldItem`: the game asks for it where stacks cannot be read.
static HELD: LazyLock<Mutex<HashMap<IVec3, (Tag, ItemStack)>>> = LazyLock::new(Default::default);

pub(super) fn dropped(pos: IVec3, data: &Compound) -> Option<ItemStack> {
    let mut held = lock(&HELD);
    let there = held.get(&pos).is_some_and(|h| data.get(&STACK.into()) == Some(&h.0));
    if there { held.remove(&pos).map(|h| h.1) } else { None }
}

pub(super) fn sent(data: &Compound, out: &mut Compound) {
    for k in [STACK, TARGET] {
        if let Some(v) = data.get(&k.into()) {
            out.insert(k.into(), v.clone());
        }
    }
}

// ───────────────────────── client ─────────────────────────

/// `NavTableRenderer`.
pub(super) fn draw(host: &dyn ClientHost, draw: &mut dyn mod_api::BlockEntityDrawContext, pos: IVec3, s: &State<'_>, data: &Compound) {
    let facing = s.facing().unwrap_or(Direction::Up);
    let partial = draw.partial();
    let arrow = -crate::ponder::show::anim(pos.to_array(), crate::ponder::script::Anim::Needle).unwrap_or_else(|| ease_angle(pos, 0, float(data, ANGLE, 0.0), 0.8, partial)) - 90.0;
    let power = match data.get(&POWERS.into()) {
        Some(Tag::IntArray(p)) if p.len() == 6 => [p[0], p[1], p[2], p[3], p[4], p[5]],
        _ => [0; 6],
    };
    draw.push();
    face(draw, facing);
    draw.translate([0.5; 3]);
    for d in [Direction::North, Direction::South, Direction::West, Direction::East] {
        // It shows the strength the block gives on the other side.
        let way = -(rotation(facing) * vec(d).as_dvec3());
        let there = SIDES.into_iter().max_by(|a, b| vec(*a).as_dvec3().dot(way).total_cmp(&vec(*b).as_dvec3().dot(way))).unwrap_or(d);
        draw.push();
        draw.translate([0.0, -0.5, 0.0]);
        draw.rotate_about([0.0, 1.0, 0.0], horizontal_angle(d), [0.0; 3]);
        draw.translate([0.0, 0.0, 0.5]);
        crate::api::draw::tinted(draw, INDICATOR, redstone_color(power[there as usize] as f32 / 15.0));
        draw.pop();
    }
    draw.translate([0.0, 0.3, 0.0]);
    draw.push();
    draw.rotate_about([0.0, 1.0, 0.0], arrow, [0.0; 3]);
    create::draw_model(draw, POINTER_MODEL, &[], None);
    draw.pop();
    if let Some(item) = stack(host, data) {
        let id = id_of(host, &item);
        let solid = crate::beltinv::item_is_3d(host, &id, item.item());
        draw.translate([0.0, if solid { 0.25 } else { 0.15 }, 0.0]);
        draw.rotate_about([1.0, 0.0, 0.0], -90.0, [0.0; 3]);
        draw.scale([if solid { 0.5 } else { 0.375 }; 3]);
        // `rotate_with_nav_arrow`.
        if id != MAP {
            draw.rotate_about([0.0, 0.0, 1.0], arrow, [0.0; 3]);
        }
        draw.item(&item, mod_api::ItemDisplayContext::Fixed, None, 0);
    }
    draw.pop();
}

/// `eta_real`: minutes and seconds, with hours when there are any.
fn eta(now: f64, before: f64) -> String {
    let change = before - now;
    let seconds = (now / (change / 0.5)) as i32;
    if seconds < 0 || change < 0.001 {
        return "N/A".to_owned();
    }
    let hours = seconds / 3600 % 24;
    let rest = format!("{:02}:{:02}", seconds / 60 % 60, seconds % 60);
    if hours > 0 { format!("{hours:02}:{rest}") } else { rest }
}

pub(super) fn register() {
    for m in [INDICATOR, POINTER_MODEL] {
        crate::api::draw::load_model(m);
    }
    bodies::on_moved(|dim, map| {
        for ((d, _), now) in lock(&STONES).iter_mut() {
            if d == dim && let Some(to) = map.get(&now.to_array()) {
                *now = IVec3::from_array(*to);
            }
        }
    });
    crate::api::display::choice(
        TABLE,
        "simulated.display_source.navigation_table.data",
        "NavTableSelection",
        &["simulated.display_source.navigation_table.distance", "simulated.display_source.navigation_table.eta_real"],
        |host, level, pos, i| {
            let dim = level.dimension().id(&*host)?.as_str().to_owned();
            let Some((now, before, _)) = lock(&AWAY).get(&(dim, IVec3::from_array(pos))).copied() else { return Some(String::new()) };
            Some(if i == 0 { (now as i32).to_string() } else { eta(now, before) })
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strongest_towards_the_target() {
        let p = powers(Direction::Up, DVec3::new(50.0, 30.0, 0.0));
        assert_eq!((p[Direction::East as usize], p[Direction::West as usize], p[Direction::Up as usize]), (15, 0, 0));
        let p = powers(Direction::Up, DVec3::new(50.0, 0.0, -49.0));
        assert_eq!((p[Direction::East as usize], p[Direction::North as usize]), (8, 7));
        // Nearer than the dead zone nothing comes out.
        assert_eq!(powers(Direction::Up, DVec3::new(1.0, 9.0, 1.0)), [0; 6]);
    }

    #[test]
    fn arrow_angle_on_the_floor() {
        assert_eq!(angle(Direction::Up, DVec3::X).round(), 0.0);
        assert_eq!(angle(Direction::Up, DVec3::Z).round(), 90.0);
        assert_eq!(angle(Direction::Up, DVec3::NEG_Z).round(), 270.0);
        // On a wall the way out of the wall does not count.
        assert_eq!(angle(Direction::South, DVec3::new(1.0, 0.0, 0.1)).round(), 0.0);
    }

    #[test]
    fn arrival() {
        assert_eq!(eta(100.0, 101.0), "00:50");
        assert_eq!(eta(100.0, 100.0), "N/A");
        assert_eq!(eta(8000.0, 8001.0), "01:06:40");
    }
}
