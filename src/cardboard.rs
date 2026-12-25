//! Create 6.0.10 (MIT): CardboardArmorItem, CardboardArmorHandler, CardboardArmorHandlerClient,
//! CardboardArmorStealthOverlay, PackageRenderer.renderBox and TickBasedCache. Armor rendering and
//! remote equipment sync share diving::SuitLayer. Models and overlay referenced from the Create jar.
//! SmithingMenuMixin.onTake (MIT): award only when a cardboard result is actually taken.
use mod_api::{ClientHost, EntityRef, EquipmentSlot, Flow, Host, LivingRef, PlayerRef, ServerHost};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

pub(crate) const PIECES: [(&str, EquipmentSlot); 4] = [
    ("create:cardboard_helmet", EquipmentSlot::Head),
    ("create:cardboard_chestplate", EquipmentSlot::Chest),
    ("create:cardboard_leggings", EquipmentSlot::Legs),
    ("create:cardboard_boots", EquipmentSlot::Feet),
];

fn is_armor(id: &str) -> bool {
    PIECES.iter().any(|(name, _)| *name == id)
}

/// Create's SmithingMenuMixin checks the real onTake result's item; the
/// preview and inventories never award it. Normal trim recipes supply the trim.
pub(crate) fn smithed(h: &mut dyn ServerHost, e: &mod_api::PlayerItemSmithedEvent<'_>) {
    let Some(p) = smithing_recipient(h, e.player, e.player_entity_id, &e.result.item().id(h)) else {
        return;
    };
    crate::advancements::award(h, p, crate::advancements::Builtin::CardboardArmorTrim);
}

fn smithing_recipient(h: &dyn Host, uuid: u128, entity: i32, result: &str) -> Option<PlayerRef> {
    if !is_armor(result) {
        return None;
    }
    h.player(uuid).filter(|p| i32::try_from(p.entity().id()) == Ok(entity))
}

pub(crate) fn mask(ids: [&str; 4]) -> u8 {
    ids.into_iter()
        .enumerate()
        .fold(0, |m, (i, id)| m | (u8::from(is_armor(id)) << i))
}

fn mask_for(host: &dyn Host, living: LivingRef) -> u8 {
    PIECES.iter().enumerate().fold(0, |m, (i, (_, slot))| {
        let worn = living
            .equipment(host, *slot)
            .is_some_and(|s| is_armor(&s.item().id(host)));
        m | (u8::from(worn) << i)
    })
}

fn stealth(mask: u8, crouch: bool, flying: bool) -> bool {
    mask == 15 && crouch && !flying
}

static LOCAL: Mutex<Option<PlayerRef>> = Mutex::new(None);

fn flying(h: &dyn Host, e: EntityRef) -> bool {
    let cached = *LOCAL.lock().unwrap_or_else(|err| err.into_inner());
    if let Some(a) = cached
        .filter(|p| p.entity() == e)
        .and_then(|p| p.abilities(h))
    {
        return a.flying;
    }
    e.level(h)
        .and_then(|l| l.online_players(h))
        .unwrap_or_default()
        .into_iter()
        .find(|p| p.entity() == e)
        .and_then(|p| p.abilities(h))
        .is_some_and(|a| a.flying)
}

pub(crate) fn hiding(host: &dyn Host, e: EntityRef, mask: u8) -> bool {
    mask == 15 && stealth(mask, e.pose(host) == Some("crouching"), flying(host, e))
}

pub(crate) fn size(host: &dyn Host, e: &mut mod_api::EntitySizeEvent<'_>) {
    if e.pose != mod_api::Pose::Crouching {
        return;
    }
    let living = LivingRef::new(e.entity);
    if stealth(mask_for(host, living), true, flying(host, e.entity)) {
        let s = living
            .attribute_value(host, "minecraft:scale")
            .unwrap_or(1.) as f32;
        *e.size = [0.6 * s, 0.8 * s, 0.6 * s];
    }
}

pub(crate) fn visibility(host: &dyn Host, e: &mut mod_api::LivingVisibilityEvent) {
    if e.entity.entity().pose(host) == Some("crouching")
        && hiding(host, e.entity.entity(), mask_for(host, e.entity))
    {
        e.visibility = 0.;
    }
}

pub(crate) fn mob_tick(host: &mut dyn ServerHost, id: u32) {
    let Some(e) = host.entity(id) else { return };
    if !e.tick_count(host).is_some_and(|t| t % 16 == 0) {
        return;
    }
    let Some(m) = host.mob(e) else { return };
    let Some(target) = m.target(host) else { return };
    if target.entity().pose(host) == Some("crouching")
        && hiding(host, target.entity(), mask_for(host, target))
    {
        m.set_target(host, None);
    }
}

#[derive(Default)]
struct View {
    // local ticks, independent of server time (which can jump on world change)
    tick: u64,
    prev_alpha: f32,
    alpha: f32,
    target: bool,
    boxes: HashMap<u32, Disguise>,
}

#[derive(Clone, Copy)]
struct Disguise {
    last: u64,
    model: usize,
    position: [f64; 3],
    movement: f32,
}

static VIEW: LazyLock<Mutex<View>> = LazyLock::new(|| Mutex::new(View::default()));
pub(crate) const OVERLAY: &str = "create:cardboard_stealth";

pub(crate) fn clear() {
    *VIEW.lock().unwrap_or_else(|e| e.into_inner()) = View::default();
    *LOCAL.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

pub(crate) fn tick(host: &dyn ClientHost) {
    let p = host.local_player();
    *LOCAL.lock().unwrap_or_else(|e| e.into_inner()) = p;
    let mut v = VIEW.lock().unwrap_or_else(|e| e.into_inner());
    v.tick += 1;
    let t = v.tick;
    v.boxes.retain(|_, b| t.saturating_sub(b.last) <= 20);
    v.prev_alpha = v.alpha;
    let target = f32::from(v.target);
    v.alpha += (target - v.alpha) * 0.25;
    if (target - v.alpha).abs() < 1e-5 {
        v.alpha = target;
    }
    v.target = p.is_some_and(|p| crate::diving::disguised(p.entity().id()));
}

// Called for hidden players, including when out of view: keep their chosen model for 20 ticks.
pub(crate) fn keep_box(id: u32, pos: [f64; 3]) {
    let mut v = VIEW.lock().unwrap_or_else(|e| e.into_inner());
    let t = v.tick;
    let b = v.boxes.entry(id).or_insert_with(|| Disguise {
        last: t,
        model: (crate::fx::rand() * 4.) as usize,
        position: pos,
        movement: 0.,
    });
    b.movement = (0..3)
        .map(|i| (pos[i] - b.position[i]).powi(2))
        .sum::<f64>()
        .sqrt() as f32;
    b.position = pos;
    b.last = t;
}

pub(crate) fn player_render(
    host: &dyn ClientHost,
    e: &mut mod_api::RenderPlayerPreEvent<'_>,
) -> Flow {
    if !crate::diving::disguised(e.player.id) {
        return Flow::Continue;
    }
    if e.who.local && host.camera_type().is_first_person() {
        return Flow::Cancel;
    }
    let Some(b) = VIEW
        .lock()
        .unwrap_or_else(|x| x.into_inner())
        .boxes
        .get(&e.player.id)
        .copied()
    else {
        return Flow::Continue;
    };
    let style = crate::package::STYLES[b.model];
    let id = style.item_id();
    let Some(model) = crate::create::model_ref(&format!("create:item/{}", &id[7..])) else {
        return Flow::Continue;
    };
    let scale = host
        .entity(e.player.id)
        .and_then(|e| LivingRef::new(e).attribute_value(host, "minecraft:scale"))
        .unwrap_or(1.) as f32;
    let d = &mut e.draw;
    d.push();
    if e.player.on_ground {
        let time = (d.game_time() as f32 + e.player.partial) % 256.;
        // Native draw starts at the feet, not the vanilla crouched render offset.
        d.translate([
            0.,
            ((time * 0.5).cos().abs() * 0.125 * scale).min(b.movement * 5.),
            0.,
        ]);
    }
    d.scale([scale; 3]);
    d.translate([-0.5, 0., -0.5]);
    // Frame is already rotated by -body_yaw; head_yaw is relative to it.
    d.rotate_about([0., 1., 0.], -(e.player.head_yaw + 90.), [0.5, 0., 0.5]);
    let _ = crate::create::terrain(&mut **d, model, mod_api::TerrainModelOptions::default());
    d.pop();
    Flow::Cancel
}

pub(crate) fn overlay(host: &dyn ClientHost, draw: &mut dyn mod_api::DrawContext) {
    if !host.camera_type().is_first_person() {
        return;
    }
    let Some(p) = host.local_player() else { return };
    if !LivingRef::new(p.entity())
        .equipment(host, EquipmentSlot::Head)
        .is_some_and(|s| s.item().id(host) == PIECES[0].0)
    {
        return;
    }
    let v = VIEW.lock().unwrap_or_else(|e| e.into_inner());
    let partial = host.camera().map_or(1., |c| c.partial_tick);
    let a = (((v.prev_alpha + (v.alpha - v.prev_alpha) * partial) * 255.) as u32).min(255);
    if a == 0 {
        return;
    }
    let [w, h] = draw.size();
    draw.sprite(
        "create:misc/package_blur",
        [0., 0., 256., 256.],
        [0., 0., w, h],
        Some(a << 24 | 0xffffff),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn real_smithing_result_only_matches_four_armor_items_and_exact_recipient() {
        let mut h = mod_api::testing::FakeHost::new();
        h.join(7, 127);
        h.join(9, 129);
        for (piece, _) in PIECES {
            assert_eq!(smithing_recipient(&h, 7, 127, piece).unwrap().uuid(), 7);
            assert!(smithing_recipient(&h, 7, 129, piece).is_none());
            assert!(smithing_recipient(&h, 99, 127, piece).is_none());
        }
        for other in ["minecraft:iron_helmet", "create:cardboard", "create:cardboard_sword", "other:cardboard_helmet"] {
            assert!(smithing_recipient(&h, 7, 127, other).is_none());
        }
    }

    #[test]
    fn full_suit_only_while_crouched_on_foot() {
        let ids = PIECES.map(|p| p.0);
        assert_eq!(mask(ids), 15);
        for i in 0..4 {
            let mut partial = ids;
            partial[i] = "create:copper_diving_boots";
            assert!(!stealth(mask(partial), true, false));
        }
        assert!(stealth(15, true, false));
        assert!(!stealth(15, false, false));
        assert!(!stealth(15, true, true));
    }
}
