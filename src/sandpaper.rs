//! Наждачная бумага Create 6.0.10 (MIT): SandPaperItem, SandPaperItemComponent,
//! SandPaperItemRenderer, SandPaperPolishingRecipe (`canPolish`, `applyPolish`),
//! AllSoundEvents.SANDING_SHORT/SANDING_LONG, рецепт `sandpaper_polishing/rose_quartz` (в
//! `procrecipes.rs`). Активатор с бумагой полирует по тем же рецептам
//! (`DeployerApplicationRecipe.convert` → `deployer.rs`).
//!
//! ПКМ: полирует предмет во второй руке или лежащий в метре от точки взгляда (не дальше 3 блоков
//! от игрока); 32 тика «еды», затем результат в инвентарь и −1 прочности. ПКМ по окисленной или
//! вощёной меди — счищает слой (`AXE_SCRAPE`, `AXE_WAX_OFF`).
use super::*;
use mod_api::{EquipmentSlot, InteractionResult, ItemStack, SoundPlay, SoundSource, Tag};

pub(crate) const SAND_PAPER: &str = "create:sand_paper";
pub(crate) const RED_SAND_PAPER: &str = "create:red_sand_paper";
/// Create Crafts & Additions: the same with 1024 uses.
const DIAMOND_GRIT: &str = "createaddition:diamond_grit_sandpaper";
/// `AllDataComponents.SAND_PAPER_POLISHING`: `{item: <стопка>}`.
const POLISHING: &str = "create:sand_paper_polishing";
const DURATION: i32 = 32;

pub(crate) fn is_sandpaper(id: &str) -> bool {
    matches!(id, SAND_PAPER | RED_SAND_PAPER | DIAMOND_GRIT)
}

// ───────────────────────── рецепты ─────────────────────────

/// `SandPaperPolishingRecipe.getMatchingRecipes(...).get(0).assemble`: рецепты мира
/// (`create:sandpaper_polishing`), включая их переопределения в мире.
pub(crate) fn polish_result(host: &dyn Host, stack: &ItemStack) -> Option<ItemStack> {
    polish_result_with(host, stack, false)
}

pub(crate) fn polish_result_automated(host: &dyn Host, stack: &ItemStack) -> Option<ItemStack> {
    polish_result_with(host, stack, true)
}

fn polish_result_with(host: &dyn Host, stack: &ItemStack, automated: bool) -> Option<ItemStack> {
    if stack.count() == 0 {
        return None;
    }
    for r in host.recipes_of_type("create:sandpaper_polishing").iter() {
        if automated && r.id.ends_with("_manual_only") { continue; }
        let j = &r.json;
        let Some(ing) = j.get("ingredients").and_then(|v| v.as_array()).and_then(|a| a.first()) else { continue };
        if !host.recipe_ingredient(&ing.to_string()).ok().flatten().is_some_and(|i| i.test(host, stack)) {
            continue;
        }
        let res = j.get("results").and_then(|v| v.as_array()).and_then(|a| a.first())?;
        return host.recipe_result(&res.to_string()).ok().flatten();
    }

    None
}

fn can_polish(host: &dyn Host, stack: &ItemStack) -> bool {
    polish_result(host, stack).is_some()
}

// ───────────────────────── компонент ─────────────────────────

pub(crate) fn polishing(host: &dyn Host, stack: &ItemStack) -> Option<ItemStack> {
    let Some(Tag::Compound(c)) = crate::package::own(stack, POLISHING) else { return None };
    let Some(Tag::Compound(item)) = c.iter().find(|(k, _)| k.to_string_lossy() == "item").map(|(_, v)| v) else { return None };
    ItemStack::from_nbt(host, item)
}

/// Клиент: что полирует игрок этого окна. Сервер кладёт компонент в стопку, но в руке клиента
/// стопка до конца использования не обновляется — запоминаем сами, как клиентская ветка
/// `SandPaperItem.use` (там компонент ставится и на клиенте).
static CLIENT: Mutex<Option<(ItemStack, i64)>> = Mutex::new(None);

fn game_time(host: &dyn ClientHost) -> Option<i64> {
    host.local_player().and_then(|p| p.entity().level(host)).and_then(|l| l.game_time(host))
}

fn client_start(host: &dyn ClientHost, item: ItemStack) {
    let now = game_time(host).unwrap_or(0);
    *CLIENT.lock().unwrap_or_else(|e| e.into_inner()) = Some((item, now));
}

/// Клиент: сколько тиков использования осталось (`getUseItemRemainingTicks`; у клиента хост
/// его не отдаёт — считаем от тика начала).
fn client_remaining(host: &dyn ClientHost) -> Option<i32> {
    let p = host.local_player()?;
    mod_api::LivingRef::new(p.entity()).used_item_hand(host)?;
    let start = CLIENT.lock().unwrap_or_else(|e| e.into_inner()).as_ref()?.1;
    let r = DURATION - (game_time(host)? - start) as i32;
    (r > 0).then_some(r)
}

fn client_polishing(host: &dyn ClientHost, stack: &ItemStack) -> Option<ItemStack> {
    if let Some(item) = polishing(host, stack) {
        return Some(item);
    }
    client_remaining(host)?;
    CLIENT.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|c| c.0.clone())
}

fn with_polishing(host: &dyn Host, stack: &ItemStack, item: Option<&ItemStack>) -> ItemStack {
    let mut s = stack.clone();
    match item.and_then(|i| i.to_nbt(host)) {
        Some(nbt) => {
            let mut c = mod_api::Compound::new();
            c.insert("item".into(), Tag::Compound(nbt));
            crate::package::set_component(&mut s, POLISHING, Some(Tag::Compound(c)));
        }
        None => {
            // `stack.remove(...)` без пометки удаления: стопка снова сравнима с новой бумагой.
            if let Some(fresh) = ItemStack::new(s.item(), 1) {
                s.copy_component_from(&fresh, POLISHING);
            }
        }
    }
    s
}

fn other(hand: Hand) -> Hand {
    if hand == Hand::Main { Hand::Off } else { Hand::Main }
}

fn slot_of(hand: Hand) -> EquipmentSlot {
    if hand == Hand::Main { EquipmentSlot::MainHand } else { EquipmentSlot::OffHand }
}

/// `placeItemBackInInventory`: в инвентарь, не влезло — под ноги.
fn give_back(host: &mut dyn ServerHost, p: PlayerRef, stack: ItemStack) {
    if stack.count() == 0 {
        return;
    }
    if p.give_stack(host, stack.clone()).is_err() {
        let _ = p.drop_stack(host, stack, false);
    }
}

/// Лежащий предмет для полировки: в метре от точки взгляда, не дальше 3 блоков от игрока.
/// `lying` reads the stack of a dropped item: each side of the game has its own way.
fn ground_item(host: &dyn Host, entity: EntityRef, lying: impl Fn(EntityRef) -> Option<ItemStack>) -> Option<(EntityRef, ItemStack)> {
    let level = entity.level(host)?;
    let reach = mod_api::LivingRef::new(entity).attribute_value(host, "minecraft:block_interaction_range").unwrap_or(4.5);
    let hit = entity.pick(host, reach)?;
    let at = DVec3::from_array(hit.location);
    let me = DVec3::from_array(entity.position(host)?);
    for e in level.entities_in(host, (at - 1.0).to_array(), (at + 1.0).to_array()).unwrap_or_default() {
        if e.position(host).map(DVec3::from_array).is_none_or(|p| p.distance(me) > 3.0) {
            continue;
        }
        let Some(stack) = lying(e) else { continue };
        if can_polish(host, &stack) {
            return Some((e, stack));
        }
    }
    None
}

// ───────────────────────── частицы и звук ─────────────────────────

/// `LivingEntity.spawnItemParticles(stack, count)`: крошки у рта.
fn mouth_particles(host: &mut dyn ClientHost, entity: EntityRef, stack: &ItemStack, count: u32) {
    let Some(opts) = host.item_particle_options(stack) else { return };
    let (Some(pos), Some(eye), Some([yaw, pitch])) = (entity.position(&*host), entity.eye_position(&*host), entity.rotation(&*host)) else { return };
    let (xr, yr) = (-(pitch as f64).to_radians(), -(yaw as f64).to_radians());
    let rot = |v: DVec3| {
        // `Vec3.xRot`, затем `Vec3.yRot`.
        let (s, c) = xr.sin_cos();
        let v = DVec3::new(v.x, v.y * c + v.z * s, v.z * c - v.y * s);
        let (s, c) = yr.sin_cos();
        DVec3::new(v.x * c + v.z * s, v.y, v.z * c - v.x * s)
    };
    for _ in 0..count {
        let v = rot(DVec3::new((fx::rand() - 0.5) * 0.1, fx::rand() * 0.1 + 0.1, 0.0));
        let d0 = -fx::rand() * 0.6 - 0.3;
        let p = rot(DVec3::new((fx::rand() - 0.5) * 0.3, d0, 0.6)) + DVec3::new(pos[0], eye[1], pos[2]);
        host.add_particle(&opts, p.to_array(), [v.x, v.y + 0.05, v.z]);
    }
}

/// `SandPaperItem.spawnParticles`: 20 крошек отполированного предмета перед глазами.
fn finish_particles(host: &mut dyn ClientHost, entity: EntityRef, stack: &ItemStack) {
    let Some(opts) = host.item_particle_options(stack) else { return };
    let (Some(eye), Some(look)) = (entity.eye_position(&*host), entity.view_vector(&*host)) else { return };
    let at = DVec3::from_array(eye) + DVec3::from_array(look) * 0.5;
    for _ in 0..20 {
        // `VecHelper.offsetRandomly(ZERO, r, 1/8)`.
        let m = DVec3::new(fx::rand() - 0.5, fx::rand() - 0.5, fx::rand() - 0.5) * 2.0 / 8.0;
        host.add_particle(&opts, at.to_array(), m.to_array());
    }
}

fn sanding_short(host: &mut dyn ClientHost, entity: EntityRef) {
    let Some(at) = entity.position(&*host) else { return };
    let volume = 0.9 + 0.2 * fx::rand() as f32;
    let pitch = fx::rand() as f32 * 0.2 + 0.9;
    let sound = SoundPlay::at("create:sanding_short", SoundSource::Players, at).with_volume(volume).with_pitch(pitch);
    let _ = host.play_local_sound(&sound, 0);
}

// ───────────────────────── медь ─────────────────────────

/// `getToolModifiedState(AXE_SCRAPE)`, затем `AXE_WAX_OFF`: блок на ступень моложе или без воска.
/// Второе — тип частиц (`LevelEvent.PARTICLES_SCRAPE` 3005, `PARTICLES_WAX_OFF` 3004).
pub(crate) fn scraped(host: &dyn Host, state: &str) -> Option<(String, i32)> {
    let (id, props) = state.split_once('[').map_or((state, ""), |(a, b)| (a, b));
    let (ns, name) = id.split_once(':')?;
    let (target, event) = if let Some(rest) = name.strip_prefix("waxed_") {
        (rest.to_string(), 3004)
    } else {
        let younger = |from: &str, to: &str| name.strip_prefix(from).map(|r| format!("{to}{r}"));
        let t = younger("oxidized_", "weathered_").or_else(|| younger("weathered_", "exposed_")).or_else(|| {
            let r = name.strip_prefix("exposed_")?;
            Some(if r == "copper" { "copper_block".to_string() } else { r.to_string() })
        })?;
        (t, 3005)
    };
    let new = if props.is_empty() { format!("{ns}:{target}") } else { format!("{ns}:{target}[{props}") };
    host.block_state_id(&new)?;
    Some((new, event))
}

// ───────────────────────── предмет ─────────────────────────

struct SandPaper;

#[mod_api::horizon_part]
impl mod_api::ItemPart for SandPaper {
    /// `SandPaperItem.use`.
    fn use_item(&self, host: HostSide, e: &mut mod_api::UseItemEvent<'_>) -> Option<InteractionResult> {
        match host {
            HostSide::Client(h) => {
                let p = h.local_player()?;
                if let Some(item) = polishing(&*h, e.stack) {
                    client_start(&*h, item);
                    return None;
                }
                let off = mod_api::LivingRef::new(p.entity()).hand_item(&*h, other(e.hand)).filter(|s| can_polish(&*h, s));
                let found = off.or_else(|| ground_item(&*h, p.entity(), |e| h.client_item_entity_stack(e)).map(|(_, s)| s));
                let Some(mut one) = found else { return Some(InteractionResult::Fail) };
                let _ = one.set_count(1);
                client_start(&*h, one);
                None
            }
            HostSide::Server(h) => {
                let p = h.player(e.player)?;
                if polishing(&*h, e.stack).is_some() {
                    return None;
                }
                let living = mod_api::LivingRef::new(p.entity());
                let off_hand = other(e.hand);
                if let Some(off) = living.hand_item(&*h, off_hand).filter(|s| can_polish(&*h, s)) {
                    let mut one = off.clone();
                    let _ = one.set_count(1);
                    let rest = off.shrink(1);
                    let paper = with_polishing(&*h, e.stack, Some(&one));
                    let _ = living.set_hand_item(h, e.hand, Some(paper));
                    let _ = living.set_hand_item(h, off_hand, rest);
                    return None;
                }
                let Some((ent, stack)) = ground_item(&*h, p.entity(), |e| h.item_entity(e)?.stack(&*h)) else { return Some(InteractionResult::Fail) };
                let mut one = stack.clone();
                let _ = one.set_count(1);
                let paper = with_polishing(&*h, e.stack, Some(&one));
                let _ = living.set_hand_item(h, e.hand, Some(paper));
                match stack.shrink(1) {
                    Some(rest) => {
                        if let Some(item) = h.item_entity(ent) {
                            let _ = item.set_stack(h, rest);
                        }
                    }
                    None => {
                        let _ = ent.discard(h);
                    }
                }
                None
            }
        }
    }

    /// `useOn`: снять слой окиси или воск.
    fn use_on(&self, host: HostSide, e: &mut mod_api::UseOnEvent<'_>) -> Option<InteractionResult> {
        match host {
            HostSide::Client(h) => {
                let level = h.local_player()?.entity().level(&*h)?;
                let state = h.block_state_string(level.block_state(&*h, e.pos)?)?;
                scraped(&*h, &state).map(|_| InteractionResult::Success)
            }
            HostSide::Server(h) => {
                let p = h.player(e.player)?;
                let level = p.entity().level(&*h)?;
                let state = h.block_state_string(level.block_state(&*h, e.pos)?)?;
                let (new, event) = scraped(&*h, &state)?;
                let at = (IVec3::from_array(e.pos).as_dvec3() + 0.5).to_array();
                let pitch = 1.0 + (fx::rand() as f32 * 0.5 - 1.0) / 5.0;
                crate::sounds::play(h, level, "create:sanding_long", at, SoundSource::Blocks, 1.0, pitch);
                let _ = level.level_event(h, event, e.pos, 0);
                if let Some(id) = h.block_state_id(&new) {
                    let _ = level.set_block(h, e.pos, id, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS);
                }
                let _ = mod_api::LivingRef::new(p.entity()).hurt_and_break(h, slot_of(e.hand), 1);
                Some(InteractionResult::Success)
            }
        }
    }

    fn use_duration(&self, _: &dyn Host, e: &mut mod_api::UseDurationEvent<'_>) {
        e.duration = DURATION;
    }

    fn use_animation(&self, _: &dyn ClientHost, e: &mut mod_api::UseAnimationEvent<'_>) {
        *e.animation = mod_api::UseAnimation::Eat;
    }

    /// `triggerUseEffects` каждый тик: крошки полируемого и шорох через 6, затем каждые 7 тиков.
    fn on_use_tick(&self, host: HostSide, e: &mut mod_api::OnUseTickEvent<'_>) {
        let HostSide::Client(h) = host else { return };
        // `entity` None — игрок этого окна.
        let Some(ent) = (match e.entity { Some(id) => h.entity(id as u32), None => h.local_player().map(|p| p.entity()) }) else { return };
        if let Some(item) = client_polishing(&*h, e.stack) {
            mouth_particles(h, ent, &item, 1);
        }
        let ticks = DURATION - e.remaining;
        if (ticks - 6) % 7 == 0 {
            sanding_short(h, ent);
        }
    }

    /// `releaseUsing`: недополированное — обратно в инвентарь.
    fn release_using(&self, host: HostSide, e: &mut mod_api::ReleaseUsingEvent<'_>) {
        let h = match host {
            HostSide::Server(h) => h,
            HostSide::Client(_) => {
                *CLIENT.lock().unwrap_or_else(|e| e.into_inner()) = None;
                return;
            }
        };
        let Some(item) = polishing(&*h, e.stack) else { return };
        // `entity` None — действующий игрок.
        let Some(p) = (match e.entity { Some(id) => h.entity(id as u32).and_then(|ent| ent.uuid(h)).and_then(|u| h.player(u)), None => h.players().acting_player() }) else { return };
        let ent = p.entity();
        give_back(h, p, item);
        let living = mod_api::LivingRef::new(ent);
        for hand in [Hand::Main, Hand::Off] {
            if living.hand_item(&*h, hand).is_some_and(|s| polishing(&*h, &s).is_some()) {
                let clean = with_polishing(&*h, e.stack, None);
                let _ = living.set_hand_item(h, hand, Some(clean));
                break;
            }
        }
    }

    /// `SandPaperItemRenderer` в GUI: полируемый предмет на 3/4 размера, выше на 0.2 и ближе.
    fn item_decorations(&self, host: &dyn ClientHost, e: &mut mod_api::ItemDecorationsEvent<'_>) {
        let Some(item) = client_polishing(host, e.stack) else { return };
        let mut y = e.y - 0.2 * 16.0;
        // Обратное покачивание, как у `getUseItemRemainingTicks`.
        if let Some(rem) = client_remaining(host) {
            let time = rem as f32 + 1.0;
            if time / (DURATION as f32) < 0.8 {
                let bob = -((time / 4.0 * std::f32::consts::PI).cos() * 0.1).abs() * 16.0;
                y += -bob;
                let _ = e.draw.item_stack(&item, [e.x + 2.0 + bob, y + 2.0], 12.0);
                return;
            }
        }
        let _ = e.draw.item_stack(&item, [e.x + 2.0, y + 2.0], 12.0);
    }
}

/// `finishUsingItem`: отполированное в инвентарь, бумага −1 прочности.
pub(crate) fn use_finish(host: HostSide, e: &mut mod_api::LivingEntityUseItemFinishEvent<'_>) {
    let id = match &host {
        HostSide::Server(h) => e.stack.item().id(&**h).to_string(),
        HostSide::Client(h) => e.stack.item().id(&**h).to_string(),
    };
    if !is_sandpaper(&id) {
        return;
    }
    match host {
        HostSide::Client(h) => {
            let Some(item) = polishing(&*h, e.stack).or_else(|| CLIENT.lock().unwrap_or_else(|e| e.into_inner()).take().map(|c| c.0)) else { return };
            if let Some(ent) = match e.entity { Some(i) => h.entity(i as u32), None => h.local_player().map(|p| p.entity()) } {
                finish_particles(h, ent, &item);
            }
        }
        HostSide::Server(h) => {
            let Some(item) = polishing(&*h, e.stack) else { return };
            let Some(p) = (match e.entity { Some(i) => h.entity(i as u32).and_then(|ent| ent.uuid(h)).and_then(|u| h.player(u)), None => h.players().acting_player() }) else { return };
            let ent = p.entity();
            if let Some(out) = polish_result(&*h, &item) {
                give_back(h, p, out);
            }
            let mut paper = with_polishing(&*h, e.stack, None);
            let creative = p.is_creative(&*h).unwrap_or(false);
            if !creative {
                let max = h.max_damage(paper.item()).unwrap_or(0);
                let dmg = paper.damage() + 1;
                if max > 0 && dmg >= max {
                    let _ = ent.play_sound(h, "minecraft:entity.item.break", 0.8, 0.8 + fx::rand() as f32 * 0.4);
                    *e.result = None;
                    return;
                }
                paper.set_damage(dmg);
            }
            *e.result = Some(paper);
        }
    }
}

/// Первое лицо (`SandPaperItemRenderer` с `ItemInHandRenderer.applyEatTransform`): при
/// полировке в руке рисуется и полируемый предмет, а бумага повёрнута к нему.
pub(crate) fn render_hand(host: &dyn ClientHost, e: &mut mod_api::RenderHandEvent<'_, '_>) -> Flow {
    let render = &*e.render;
    let Some(stack) = render.stack else { return Flow::Continue };
    if !is_sandpaper(stack.item().id(host).as_str()) {
        return Flow::Continue;
    }
    let Some(item) = client_polishing(host, stack) else { return Flow::Continue };
    let Some(player) = host.local_player() else { return Flow::Continue };
    let living = mod_api::LivingRef::new(player.entity());
    let remaining = client_remaining(host).unwrap_or(0);
    if remaining <= 0 || living.used_item_hand(host) != Some(render.hand) {
        return Flow::Continue;
    }
    let left = host.gui_options().main_hand_left != (render.hand == Hand::Off);
    let side: f32 = if left { -1.0 } else { 1.0 };
    const X: [f32; 3] = [1.0, 0.0, 0.0];
    const Y: [f32; 3] = [0.0, 1.0, 0.0];
    const Z: [f32; 3] = [0.0, 0.0, 1.0];
    let draw = &mut *e.draw;
    draw.push();
    // `applyEatTransform`.
    let time = remaining as f32 - render.partial + 1.0;
    let pct = time / DURATION as f32;
    let bob = if pct < 0.8 { ((time / 4.0 * std::f32::consts::PI).cos() * 0.1).abs() } else { 0.0 };
    draw.translate([0.0, bob, 0.0]);
    let f2 = 1.0 - pct.powf(27.0);
    draw.translate([f2 * 0.6 * side, f2 * -0.5, 0.0]);
    draw.rotate_about(Y, side * f2 * 90.0, [0.0; 3]);
    draw.rotate_about(X, f2 * 10.0, [0.0; 3]);
    draw.rotate_about(Z, side * f2 * 30.0, [0.0; 3]);
    // `applyItemArmTransform`.
    draw.translate([side * 0.56, -0.52 + render.equip * -0.6, -0.72]);
    // `item/generated`: firstperson_righthand / lefthand.
    draw.translate([side * 1.13 / 16.0, 3.2 / 16.0, 1.13 / 16.0]);
    draw.rotate_about(Y, -90.0 * side, [0.0; 3]);
    draw.rotate_about(Z, 25.0 * side, [0.0; 3]);
    draw.scale([0.68; 3]);
    // Полируемый предмет: поворот на 40° и обратное покачивание.
    draw.push();
    draw.rotate_about(Y, side * 40.0, [0.0; 3]);
    if pct < 0.8 {
        draw.translate([0.0, -bob, 0.0]);
    }
    draw.item(&item, mod_api::ItemDisplayContext::Gui, None, 0);
    draw.pop();
    // Сама бумага.
    draw.translate([side * 0.5, 0.0, -0.25]);
    draw.rotate_about(Z, side * 40.0, [0.0; 3]);
    draw.rotate_about(X, side * 10.0, [0.0; 3]);
    draw.rotate_about(Y, side * 90.0, [0.0; 3]);
    draw.item(stack, mod_api::ItemDisplayContext::None, None, 0);
    draw.pop();
    Flow::Cancel
}

pub(crate) fn register(r: &mut dyn Registrar) {
    r.register_recipe_type("create:sandpaper_polishing");
    r.register_raw_recipe_serializer("create:sandpaper_polishing", "create:sandpaper_polishing");
    for id in [SAND_PAPER, RED_SAND_PAPER, DIAMOND_GRIT] {
        let key = r.item_key(id);
        r.item_part(key, SandPaper);
    }
}
