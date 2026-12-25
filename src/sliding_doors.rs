//! Двери Create 6.0.10 (MIT): SlidingDoorBlock, SlidingDoorBlockEntity,
//! SlidingDoorShapes, SlidingDoorRenderer, AllBlocks, AllPartialModels, IWrenchable.
//! Стационарная механика. Движение вагона и открытие у платформы — другой обработчик.
use super::*;
use crate::{
    kinetics::{block_of, prop},
    plotsrv::with_prop,
    transport::state_at,
};
use mod_api::{BlockEntityPart, BlockPart, InteractionResult, ItemPart, SoundSource, Tag};

pub(crate) const IDS: [&str; 5] = [
    "create:andesite_door",
    "create:brass_door",
    "create:copper_door",
    "create:train_door",
    "create:framed_glass_door",
];
pub(crate) fn is_door(id: &str) -> bool {
    IDS.contains(&id)
}
fn upper(s: &str) -> bool {
    prop(s, "half") == Some("upper")
}
fn flag(s: &str, k: &str) -> bool {
    prop(s, k) == Some("true")
}
fn right(s: &str) -> bool {
    prop(s, "hinge") == Some("right")
}
fn cw(f: IVec3) -> IVec3 {
    IVec3::new(-f.z, 0, f.x)
}
fn face(s: &str) -> IVec3 {
    transport::facing_vec(s).unwrap_or(IVec3::NEG_Z)
}
fn side(s: &str) -> IVec3 {
    cw(face(s)) * if right(s) { -1 } else { 1 }
}
fn pair(a: &str, b: &str) -> bool {
    block_of(a) == block_of(b)
        && right(a) != right(b)
        && face(a) == face(b)
        && upper(a) == upper(b)
        && flag(a, "open") == flag(b, "open")
}
pub(crate) fn takes(s: &str, held: &str, sneak: bool) -> bool {
    is_door(block_of(s))
        && held != "create:wrench"
        && (!sneak || held.is_empty() || held == "minecraft:air")
}

fn hinge(f: IVec3, x: f64, z: f64, left: bool, right: bool, balance: i32) -> &'static str {
    if (left && !right) || balance > 0 {
        return "right";
    }
    if (right && !left) || balance < 0 {
        return "left";
    }
    if (f.x >= 0 || z >= 0.5)
        && (f.x <= 0 || z <= 0.5)
        && (f.z >= 0 || x <= 0.5)
        && (f.z <= 0 || x >= 0.5)
    {
        "left"
    } else {
        "right"
    }
}
fn write(h: &mut dyn ServerHost, l: LevelRef, p: IVec3, s: &str) {
    if let Some(id) = h.block_state_id(s) {
        let _ = l.set_block(h, p.to_array(), id, BlockUpdateFlags::CLIENTS);
    }
}
fn change(h: &mut dyn ServerHost, l: LevelRef, p: IVec3, s: &str, open: bool, power: Option<bool>) {
    let mut n = with_prop(s, "open", if open { "true" } else { "false" });
    if open {
        n = with_prop(&n, "visible", "false");
    }
    if let Some(b) = power {
        n = with_prop(&n, "powered", if b { "true" } else { "false" });
    }
    write(h, l, p, &n);
}
/// Mounted sliding doors use the same paired-bottom state/collision transition
/// as their stationary block. Sound for automatic opening is emitted at wagon.
pub(crate) fn mounted_change(h:&mut dyn ServerHost,l:LevelRef,p:IVec3,open:bool)->bool{
   let s=state_at(h,l,p);if !is_door(block_of(&s))||upper(&s)||flag(&s,"open")==open{return false}
   change(h,l,p,&s,open,None);
   prop(&state_at(h,l,p),"open")==Some(if open{"true"}else{"false"})
}
fn noise(h: &mut dyn ServerHost, l: LevelRef, p: IVec3, open: bool, vol: f32, pitch: f32) {
    let _ = l.play_sound(
        h,
        if open {
            "minecraft:block.iron_door.open"
        } else {
            "minecraft:block.iron_door.close"
        },
        (p.as_dvec3() + 0.5).to_array(),
        SoundSource::Blocks,
        vol,
        pitch,
    );
}
fn event(h: &mut dyn ServerHost, l: LevelRef, p: IVec3, b: bool, src: Option<EntityRef>) {
    l.game_event(
        h,
        if b {
            "minecraft:block_open"
        } else {
            "minecraft:block_close"
        },
        (p.as_dvec3() + 0.5).to_array(),
        mod_api::GameEventContext {
            source_entity: src,
            affected_state: None,
        },
    );
}
fn clicked(h: &mut dyn ServerHost, c: &mod_api::BlockClick<'_>) -> Option<InteractionResult> {
    let l = level_of(h, c.dimension.key().id())?;
    let player = h.player(c.player)?.entity();
    let p = IVec3::from_array(c.pos);
    let s = state_at(h, l, p);
    let held = c
        .stack
        .filter(|v| v.count() > 0)
        .map(|v| v.item().id(h).to_string())
        .unwrap_or_default();
    if !takes(&s, &held, player.is_shift_key_down(h).unwrap_or(false)) {
        return None;
    }
    let q = p + side(&s);
    let other = state_at(h, l, q);
    let b = !flag(&s, "open");
    change(h, l, p, &s, b, None);
    event(h, l, p, b, Some(player));
    let last = if pair(&s, &other) {
        change(h, l, q, &other, b, None);
        event(h, l, q, b, Some(player));
        q
    } else {
        p
    };
    if b {
        noise(h, l, last, true, 1., 0.9 + fx::rand() as f32 * 0.1);
        event(h, l, last, true, Some(player));
    }
    Some(InteractionResult::Success)
}

struct Door;
#[mod_api::horizon_part]
impl BlockPart for Door {
    fn state_for_placement(
        &self,
        l: &dyn mod_api::LevelHost,
        e: &mut mod_api::StateForPlacementEvent<'_>,
    ) -> Option<Option<BlockState>> {
        let c = e.context;
        let p = IVec3::new(c.pos.x, c.pos.y, c.pos.z);
        if p.y >= l.min_y() + l.height() - 1 {
            return Some(None);
        }
        let cell = l.block_state((p + IVec3::Y).to_array())?;
        if !l.state_block(cell).is_some_and(is_air)
            && l.block_in_tag(cell.block(), "minecraft:replaceable") != Some(true)
        {
            return Some(None);
        }
        let f = packager::ordered_by_nearest(c.yaw, 0.)[0];
        let h = hinge(
            f,
            c.hit[0] - p.x as f64,
            c.hit[2] - p.z as f64,
            false,
            false,
            0,
        );
        let state = l.state_with_property(e.state, "facing", plotsrv::direction_name(f))?;
        Some(l.state_with_property(state, "hinge", h))
    }
    fn can_survive(
        &self,
        l: &dyn mod_api::LevelHost,
        e: &mut mod_api::CanSurviveEvent,
    ) -> Option<bool> {
        let s = l.state_string(e.state)?;
        Some(
            !upper(&s)
                || l.block_state([e.pos.x, e.pos.y - 1, e.pos.z])
                    .is_some_and(|v| v.block() == e.state.block()),
        )
    }
    fn update_shape(
        &self,
        l: &mut dyn mod_api::LevelTicksHost,
        e: &mut mod_api::UpdateShapeEvent,
    ) -> Option<BlockState> {
        let s = l.state_string(e.state)?;
        let d = create::direction_vec(e.direction);
        if d != if upper(&s) { IVec3::NEG_Y } else { IVec3::Y } {
            return Some(e.state);
        }
        let t = l.state_string(e.neighbour)?;
        if block_of(&t) != block_of(&s) || upper(&t) == upper(&s) {
            return l.block_state_id("minecraft:air");
        }
        l.state_with_property(
            e.neighbour,
            "half",
            if upper(&s) { "upper" } else { "lower" },
        )
    }
    fn use_without_item(
        &self,
        h: &mut dyn ServerHost,
        e: &mut mod_api::UseWithoutItemEvent<'_>,
    ) -> Option<InteractionResult> {
        clicked(h, e.click)
    }
    fn use_item_on(
        &self,
        h: &mut dyn ServerHost,
        e: &mut mod_api::UseItemOnEvent<'_>,
    ) -> Option<InteractionResult> {
        clicked(h, e.click)
    }
}

// PlacementContext in LevelHost has no collision shapes; resolve vanilla's hinge balance
// from the actual shapes in the item hook, before installing the top half.
fn full(h: &dyn Host, l: LevelRef, p: IVec3) -> bool {
    let Some(b) = l.block_state(h, p.to_array()) else {
        return false;
    };
    let Some(boxes) = l.block_shape(h, b, p.to_array(), mod_api::BlockShapeKind::Collision) else {
        return false;
    };
    if boxes.is_empty() {
        return false;
    }
    let mut cuts = [vec![0., 1.], vec![0., 1.], vec![0., 1.]];
    for b in &boxes {
        for i in 0..3 {
            for v in [b[i], b[i + 3]] {
                if v > 0. && v < 1. {
                    cuts[i].push(v);
                }
            }
        }
    }
    for a in &mut cuts {
        a.sort_by(f64::total_cmp);
        a.dedup();
    }
    cuts[0].windows(2).all(|x| {
        cuts[1].windows(2).all(|y| {
            cuts[2].windows(2).all(|z| {
                boxes.iter().any(|b| {
                    x[0] >= b[0]
                        && x[1] <= b[3]
                        && y[0] >= b[1]
                        && y[1] <= b[4]
                        && z[0] >= b[2]
                        && z[1] <= b[5]
                })
            })
        })
    })
}

struct DoorItem;
#[mod_api::horizon_part]
impl ItemPart for DoorItem {
    fn on_block_placed_by(
        &self,
        h: &mut dyn ServerHost,
        e: &mut mod_api::OnBlockPlacedByEvent<'_>,
    ) {
        let Some(l) = level_of(h, h.dimension()) else {
            return;
        };
        let p = IVec3::from_array(e.pos);
        let s = state_at(h, l, p);
        if !is_door(block_of(&s)) || upper(&s) {
            return;
        }
        let f = face(&s);
        let left = p - cw(f);
        let right = p + cw(f);
        let lower = |q| {
            let n = state_at(h, l, q);
            prop(&n, "half") == Some("lower") && block_of(&n) == block_of(&s)
        };
        let balance = full(h, l, right) as i32 + full(h, l, right + IVec3::Y) as i32
            - full(h, l, left) as i32
            - full(h, l, left + IVec3::Y) as i32;
        let hit = e.click;
        let v = hinge(
            f,
            hit[0] - p.x as f64,
            hit[2] - p.z as f64,
            lower(left),
            lower(right),
            balance,
        );
        let s = with_prop(&s, "hinge", v);
        let top = with_prop(&s, "half", "upper");
        // Top first: its shape update synchronizes the lower half. Do not notify a missing top.
        write(h, l, p + IVec3::Y, &top);
        if state_at(h, l, p) != s {
            write(h, l, p, &s);
        }
    }
}

const KEY: &str = "PbSlidingDoor";
fn chase(v: f32, b: bool) -> f32 {
    if b {
        (v + 0.15).min(1.)
    } else {
        (v - 0.15).max(0.)
    }
}
#[derive(Clone, Copy)]
struct Anim {
    prev: f32,
    cur: f32,
    bridge: u8,
    last: i64,
}
static ANIM: LazyLock<Mutex<HashMap<IVec3, Anim>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
pub(crate) fn clear() {
    ANIM.lock().unwrap().clear();
}
pub(crate) fn client_tick(h: &dyn ClientHost) {
    if let Some(t) = h
        .local_player()
        .and_then(|p| p.entity().level(h))
        .and_then(|l| l.game_time(h))
    {
        ANIM.lock().unwrap().retain(|_, v| (t - v.last).abs() <= 2);
    }
}
#[mod_api::horizon_part]
impl BlockEntityPart for Door {
    fn block_entity_ticks(&self, _: &dyn Host, e: &mut mod_api::BlockEntityTicksEvent<'_>) {
        e.ticks = true;
    }
    fn block_entity_tick(&self, h: &mut dyn ServerHost, e: &mut mod_api::BlockEntityTickEvent<'_>) {
        *e.reply = mod_api::BlockEntityTickReply::Unchanged;
        let Some(l) = level_of(h, h.dimension()) else {
            return;
        };
        let p = IVec3::from_array(e.pos);
        let mut s = state_at(h, l, p);
        if upper(&s) || !is_door(block_of(&s)) {
            return;
        }
        let mut open = flag(&s, "open");
        let prev = e
            .entity
            .nbt
            .get(&KEY.into())
            .and_then(|t| {
                if let Tag::Float(v) = t {
                    Some(f32::from_bits(*v))
                } else {
                    None
                }
            })
            .unwrap_or(open as u8 as f32);
        let q = p + side(&s);
        let other = state_at(h, l, q);
        let near = |at: IVec3| {
            l.has_neighbor_signal(h, at.to_array())
                || l.has_neighbor_signal(h, (at + IVec3::Y).to_array())
        };
        let mounted=e.entity.nbt.contains_key(&"PbTrainDoorOpen".into());
        let powered = if mounted {flag(&s,"powered")}else{near(p) || (pair(&s, &other) && near(q))};
        if powered != flag(&s, "powered") {
            if powered != open {
                noise(h, l, p, powered, 1., 0.9 + fx::rand() as f32 * 0.1);
                event(h, l, p, powered, None);
                if pair(&s, &other) {
                    change(h, l, q, &other, powered, Some(powered));
                }
            }
            change(h, l, p, &s, powered, Some(powered));
            open = powered;
            s = state_at(h, l, p);
        }
        let v = chase(prev, open);
        if v != prev || !e.entity.nbt.contains_key(&KEY.into()) {
            e.entity.nbt.insert(KEY.into(), Tag::Float(v.to_bits()));
            *e.reply = mod_api::BlockEntityTickReply::Changed;
        }
        if !open && v == 0. && !flag(&s, "visible") {
            write(h, l, p, &with_prop(&s, "visible", "true"));
            noise(h, l, p, false, 0.5, 1.);
        }
    }
    fn block_entity_client_ticks(
        &self,
        _: &dyn ClientHost,
        e: &mut mod_api::BlockEntityClientTicksEvent<'_>,
    ) {
        e.ticks = true;
    }
    fn block_entity_client_tick(
        &self,
        h: &mut dyn ClientHost,
        e: &mut mod_api::BlockEntityClientTickEvent<'_>,
    ) {
        let Some(s) = h.block_state_string(e.state) else {
            return;
        };
        if upper(&s) {
            return;
        }
        let Some(t) = h
            .local_player()
            .and_then(|p| p.entity().level(h))
            .and_then(|l| l.game_time(h))
        else {
            return;
        };
        let open = flag(&s, "open");
        let mut all = ANIM.lock().unwrap();
        let v = all.entry(IVec3::from_array(e.pos)).or_insert(Anim {
            prev: open as u8 as f32,
            cur: open as u8 as f32,
            bridge: 0,
            last: t,
        });
        v.last = t;
        v.prev = v.cur;
        v.cur = chase(v.cur, open);
        if open {
            v.bridge = (v.bridge + 1).min(2);
        } else if flag(&s, "visible") {
            v.bridge = v.bridge.saturating_sub(1);
        }
    }
    fn block_entity_submit(&self, h: &dyn ClientHost, e: &mut mod_api::BlockEntitySubmitEvent<'_>) {
        let Some(s) = h.block_state_string(e.state) else {
            return;
        };
        if upper(&s) {
            return;
        }
        let draw = &mut *e.draw;
        let a = ANIM.lock().unwrap().get(&IVec3::from_array(e.pos)).copied();
        if flag(&s, "visible") && a.is_none_or(|v| v.bridge == 0) {
            return;
        }
        let v = a
            .map(|a| a.prev + (a.cur - a.prev) * draw.partial())
            .unwrap_or(flag(&s, "open") as u8 as f32);
        let id = block_of(&s).strip_prefix("create:").unwrap();
        let f = face(&s);
        let outset = f.as_vec3() * (v * 10.).clamp(0., 1.) / 32.;
        let v2 = v * v;
        let folding = id == "andesite_door" || id == "copper_door";
        let flip = right(&s);
        if folding {
            for left in [true, false] {
                let sign = if flip { -1. } else { 1. };
                draw.push();
                draw.translate((outset - IVec3::Y.as_vec3() / 512.).to_array());
                draw.rotate_about([0., 1., 0.], transport::horizontal_angle(cw(f)), [0.5; 3]);
                if flip {
                    draw.translate([0., 0., 1.]);
                }
                draw.rotate_about([0., 1., 0.], 91. * sign * v2, [0.; 3]);
                if !left {
                    draw.translate([0., 0., sign / 2.]);
                    draw.rotate_about([0., 1., 0.], -181. * sign * v2, [0.; 3]);
                }
                if flip {
                    draw.translate([0., 0., -0.5]);
                }
                let leaf = if left ^ flip { "left" } else { "right" };
                create::draw_model(draw, &format!("create:block/{id}/fold_{leaf}"), &[], None);
                draw.pop();
            }
        } else {
            let off = outset - side(&s).as_vec3() * (v2 * 13. / 16.);
            let y = match (f.x, f.z) {
                (1, 0) => 0,
                (0, 1) => 90,
                (-1, 0) => 180,
                _ => 270,
            };
            for (half, dy) in [("bottom", 0.), ("top", 1. - 1. / 512.)] {
                draw.push();
                draw.translate((off + IVec3::Y.as_vec3() * dy).to_array());
                create::draw_model(
                    draw,
                    &format!("create:block/{id}/block_{half}"),
                    &kinetics::turn_steps((0, y)),
                    None,
                );
                draw.pop();
            }
        }
    }
}

pub(crate) fn register(r: &mut dyn Registrar) {
    let ty = r
        .block_entity_type("create:sliding_door")
        .blocks(&IDS)
        .build();
    if let Err(e) = r.block_entity_part(&ty, Door) {
        eprintln!("physblock: sliding doors: {e:?}");
    }
    for id in IDS {
        let k = r.item_key(id);
        r.item_part(k, DoorItem);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn door(id: &str, hinge: &str, half: &str, open: bool) -> String {
        format!(
            "create:{id}_door[facing=north,half={half},hinge={hinge},open={open},powered=false,visible=true]"
        )
    }
    #[test]
    fn matching_pairs_are_symmetric_and_only_toggle_same_open_state() {
        let l = door("train", "left", "lower", false);
        let r = door("train", "right", "lower", false);
        assert!(pair(&l, &r) && pair(&r, &l));
        assert_eq!(side(&l), IVec3::X);
        assert_eq!(side(&r), IVec3::NEG_X);
        for bad in [
            l.clone(),
            door("brass", "right", "lower", false),
            door("train", "right", "upper", false),
            door("train", "right", "lower", true),
            with_prop(&r, "facing", "south"),
        ] {
            assert!(!pair(&l, &bad));
        }
    }
    #[test]
    fn hinge_uses_companion_and_obstruction_before_hit_point() {
        let f = IVec3::NEG_Z;
        assert_eq!(hinge(f, 0.1, 0.5, true, false, 0), "right");
        assert_eq!(hinge(f, 0.9, 0.5, false, true, 0), "left");
        assert_eq!(hinge(f, 0.1, 0.5, false, false, 1), "right");
        assert_eq!(hinge(f, 0.9, 0.5, false, false, -1), "left");
        assert_eq!(hinge(f, 0.1, 0.5, false, false, 0), "left");
        assert_eq!(hinge(f, 0.9, 0.5, false, false, 0), "right");
    }
    #[test]
    fn seven_ticks_to_open_and_reverse_mid_travel() {
        let mut v = 0.;
        for _ in 0..6 {
            v = chase(v, true);
        }
        assert!((v - 0.9).abs() < 1e-6);
        assert!((chase(v, false) - 0.75).abs() < 1e-6);
        v = chase(v, true);
        assert_eq!(v, 1.);
        for _ in 0..7 {
            v = chase(v, false);
        }
        assert_eq!(v, 0.);
    }
    #[test]
    fn secondary_use_preserves_block_placement() {
        let s = door("train", "left", "upper", true);
        assert!(!takes(&s, "minecraft:stone", true));
        assert!(takes(&s, "", true));
        assert!(takes(&s, "minecraft:stone", false));
        assert!(!takes(&s, "create:wrench", false));
    }
}
