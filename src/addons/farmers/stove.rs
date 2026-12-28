//! `AbstractStoveBlock`, `StoveBlock`, `AbstractStoveBlockEntity`, `StoveBlockEntity`, `DefaultStoveRenderer`.

use super::{ADDON, opposite_yaw, placed, set_slot, stack_of, stack_tag};
use crate::fx;
use crate::kinetics::prop;
use crate::plotsrv::with_prop;
use glamx::{DVec3, IVec3};
use mod_api::{BlockEntityPart, BlockPart, BlockState, ClientHost, Compound, Host, InteractionResult, ItemStack, LevelRef, Registrar, ServerHost, SoundSource, Tag};
use rapier3d_f64::glamx;

const ID: &str = "farmersdelight:stove";
const SLOTS: usize = 6;
const ITEMS: &str = "Shown";
const DONE: &str = "CookingTimes";
const TOTAL: &str = "CookingTotalTimes";
/// `getStoveItemOffset`
const OFFSETS: [[f32; 2]; SLOTS] = [[0.3, 0.2], [0.0, 0.2], [-0.3, 0.2], [0.3, -0.2], [0.0, -0.2], [-0.3, -0.2]];

struct Stove;

pub(super) fn register(r: &mut dyn Registrar) {
    let ty = r.block_entity_type(ID).blocks(&[ID]).build();
    if let Err(e) = r.block_entity_part(&ty, Stove) {
        eprintln!("physblock: stove not registered: {e:?}");
    }
    let key = r.block_key(ID);
    r.block_container(&key, mod_api::ModContainer { slots: SLOTS, faces: std::array::from_fn(|_| vec![]), inputs: vec![], outputs: vec![], menu: None });
}

fn times(c: &Compound, key: &str) -> [i32; SLOTS] {
    let mut out = [0; SLOTS];
    if let Some(Tag::IntArray(a)) = c.get(&key.into()) {
        out.iter_mut().zip(a.iter()).for_each(|(o, v)| *o = *v);
    }
    out
}

/// What the campfire makes of one `stack`, and how long it takes.
fn campfire(host: &dyn Host, level: LevelRef, stack: &ItemStack) -> Option<(ItemStack, i32)> {
    const KIND: &str = "minecraft:campfire_cooking";
    let one = ItemStack::new(stack.item(), 1)?;
    let found = level.recipe_for(host, &mod_api::Identifier::parse(KIND).ok()?, &mod_api::RecipeInput::Single(one)).ok()??;
    let id = found.recipe.to_string();
    let time = host.recipes_of_type(KIND).iter().find(|r| r.id == id).and_then(|r| r.cooking_time);
    Some((found.output, time.unwrap_or(100) as i32))
}

/// `isStoveTopCovered`: something over the middle of the top.
fn covered(host: &dyn Host, level: LevelRef, pos: IVec3) -> bool {
    let above = (pos + IVec3::Y).to_array();
    let Some(s) = level.block_state(host, above) else { return false };
    level.block_shape(host, s, above, mod_api::BlockShapeKind::Outline).unwrap_or_default().iter().any(|b| {
        let (lo, hi) = (DVec3::new(3.0, 0.0, 3.0) / 16.0, DVec3::new(13.0, 1.0, 13.0) / 16.0);
        (0..3).all(|i| b[i] < hi[i] && b[i + 3] > lo[i])
    })
}

fn light(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3], state: &str, on: bool) {
    if let Some(next) = host.block_state_id(&with_prop(state, "lit", if on { "true" } else { "false" })) {
        let _ = level.set_block(host, pos, next, mod_api::BlockUpdateFlags::CLIENTS | mod_api::BlockUpdateFlags::NEIGHBORS);
    }
}

fn click(host: &mut dyn ServerHost, c: &mod_api::BlockClick<'_>) -> Option<InteractionResult> {
    let held = c.stack.filter(|s| s.count() > 0 && ADDON.on())?.clone();
    let player = host.player(c.player)?;
    let living = mod_api::LivingRef::new(player.entity());
    let level = player.entity().level(&*host)?;
    let state = level.block_state(&*host, c.pos).and_then(|b| host.block_state_string(b))?;
    let creative = player.is_creative(&*host).unwrap_or(false);
    let id = held.item().id(&*host).to_string();
    let at = (IVec3::from_array(c.pos).as_dvec3() + 0.5).to_array();
    let slot = if c.hand == mod_api::Hand::Main { mod_api::EquipmentSlot::MainHand } else { mod_api::EquipmentSlot::OffHand };
    let r = || fx::rand() as f32;
    let tagged = |t| super::tagged(&*host, &held, t);
    let (shovel, water) = (tagged("minecraft:shovels"), tagged("c:buckets/water"));
    // What it does to the fire: the sound, its pitch, and what becomes of the thing held.
    let (on, sound, pitch, wear) = match (prop(&state, "lit") == Some("true"), id.as_str()) {
        (false, "minecraft:flint_and_steel") => (true, "minecraft:item.flintandsteel.use", r() * 0.4 + 0.8, true),
        (false, "minecraft:fire_charge") => (true, "minecraft:item.firecharge.use", (r() - r()) * 0.2 + 1.0, false),
        (true, _) if shovel => (false, "minecraft:block.fire.extinguish", 2.6 + (r() - r()) * 0.8, true),
        (true, _) if water => (false, "minecraft:entity.generic.extinguish_fire", 1.0, false),
        _ => return place(host, level, c, &held, creative, at),
    };
    let _ = level.play_sound(host, sound, at, SoundSource::Blocks, if shovel { 0.5 } else { 1.0 }, pitch);
    light(host, level, c.pos, &state, on);
    if creative {
    } else if wear {
        let _ = living.hurt_and_break(host, slot, 1);
    } else {
        let left = if on { held.shrink(1) } else { host.item_crafting_remainder(&held) };
        let _ = living.set_hand_item(host, c.hand, left);
    }
    Some(InteractionResult::Success)
}

/// `tryToPlaceFoodItem`
fn place(host: &mut dyn ServerHost, level: LevelRef, c: &mod_api::BlockClick<'_>, held: &ItemStack, creative: bool, at: [f64; 3]) -> Option<InteractionResult> {
    if covered(&*host, level, IVec3::from_array(c.pos)) {
        return None;
    }
    let (_, time) = campfire(&*host, level, held)?;
    let be = host.block_entity(level, c.pos)?;
    let Some(free) = (0..SLOTS as u32).find(|i| matches!(be.item_slot(&*host, *i), Ok(None))) else { return Some(InteractionResult::Consume) };
    let mut one = held.clone();
    one.set_count(1).ok()?;
    let data = be.data(&*host).unwrap_or_default();
    let (mut done, mut total) = (times(&data, DONE), times(&data, TOTAL));
    (done[free as usize], total[free as usize]) = (0, time);
    if !set_slot(host, be, free, Some(one)) {
        return Some(InteractionResult::Fail);
    }
    let mut data = Compound::new();
    data.insert(DONE.into(), Tag::IntArray(done.to_vec().into()));
    data.insert(TOTAL.into(), Tag::IntArray(total.to_vec().into()));
    let _ = be.merge_data(host, data);
    if !creative {
        let player = host.player(c.player)?;
        let _ = mod_api::LivingRef::new(player.entity()).set_hand_item(host, c.hand, held.clone().shrink(1));
    }
    let _ = level.play_sound(host, "minecraft:block.lantern.place", at, SoundSource::Blocks, 0.5, 1.0);
    Some(InteractionResult::Success)
}

#[mod_api::horizon_part]
impl BlockPart for Stove {
    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        level.block_state_id(&with_prop(&placed(level, e, false)?, "lit", "true")).map(Some)
    }

    fn use_item_on(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseItemOnEvent<'_>) -> Option<InteractionResult> {
        click(host, e.click)
    }
}

/// `DefaultStoveRenderer.SIZE`
const SIZE: f32 = 0.375;

fn shown(host: &dyn Host, c: &Compound, i: usize) -> Option<ItemStack> {
    match c.get(&ITEMS.into()) {
        Some(Tag::Compound(all)) => stack_of(host, all, &i.to_string()),
        _ => None,
    }
}

#[mod_api::horizon_part]
impl BlockEntityPart for Stove {
    fn block_entity_ticks(&self, _: &dyn Host, e: &mut mod_api::BlockEntityTicksEvent<'_>) {
        e.ticks = true;
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut mod_api::BlockEntityTickEvent<'_>) {
        *e.reply = mod_api::BlockEntityTickReply::Unchanged;
        let dim = host.dimension().to_owned();
        let Some(level) = crate::level_of(&*host, &dim) else { return };
        let pos = IVec3::from_array(e.pos);
        let lit = crate::transport::state_at(&*host, level, pos).contains("lit=true");
        if lit {
            burn(host, level, pos);
        }
        e.entity.items.resize(SLOTS, None);
        let (mut done, total) = (times(&e.entity.nbt, DONE), times(&e.entity.nbt, TOTAL));
        let before = done;
        if e.entity.items.iter().any(Option::is_some) {
            if covered(&*host, level, pos) {
                for s in e.entity.items.iter_mut().filter_map(Option::take) {
                    let at = pos.as_dvec3() + 0.5;
                    let _ = level.spawn_item(host, at.x, at.y + 0.5, at.z, s, 10);
                }
            } else {
                for i in 0..SLOTS {
                    let Some(item) = e.entity.items[i].clone() else { continue };
                    if !lit {
                        done[i] = (done[i] - 2).clamp(0, total[i].max(0));
                        continue;
                    }
                    done[i] += 1;
                    if done[i] < total[i] {
                        continue;
                    }
                    let out = campfire(&*host, level, &item).map_or(item, |(s, _)| s);
                    let g = || (fx::rand() + fx::rand() + fx::rand() - 1.5) * 0.02;
                    let at = pos.as_dvec3() + DVec3::new(0.5, 1.0, 0.5);
                    let _ = level.spawn_item_with_motion(host, at.x, at.y, at.z, out, [g(), 0.1, g()], 10);
                    e.entity.items[i] = None;
                }
            }
        }
        if before != done {
            e.entity.nbt.insert(DONE.into(), Tag::IntArray(done.to_vec().into()));
            *e.reply = mod_api::BlockEntityTickReply::Changed;
        }
        let mut now = Compound::new();
        for (i, s) in e.entity.items.iter().enumerate().filter(|(_, s)| s.is_some()) {
            now.insert(i.to_string().as_str().into(), stack_tag(&*host, s.as_ref()));
        }
        let now = Tag::Compound(now);
        if e.entity.nbt.get(&ITEMS.into()).unwrap_or(&Tag::Compound(Compound::new())) != &now {
            e.entity.nbt.insert(ITEMS.into(), now);
            *e.reply = mod_api::BlockEntityTickReply::Changed;
            host.block_entity_sync(e.pos);
        }
    }

    fn block_entity_update_tag(&self, e: &mut mod_api::BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        Some([ITEMS].iter().filter_map(|k| Some(((*k).into(), e.entity.nbt.get(&(*k).into())?.clone()))).collect())
    }

    fn block_entity_client_ticks(&self, _: &dyn ClientHost, e: &mut mod_api::BlockEntityClientTicksEvent<'_>) {
        e.ticks = true;
    }

    fn block_entity_client_tick(&self, host: &mut dyn ClientHost, e: &mut mod_api::BlockEntityClientTickEvent<'_>) {
        let Some(level) = host.local_player().and_then(|p| p.entity().level(&*host)) else { return };
        let pos = IVec3::from_array(e.pos);
        let state = crate::transport::state_at(&*host, level, pos);
        let Some(keys) = super::pot::KEYS.get() else { return };
        let facing = crate::transport::facing_vec(&state).unwrap_or(IVec3::NEG_Z);
        if !state.contains("lit=true") {
            return;
        }
        let smoke = mod_api::ParticleOptions::simple(keys.smoke);
        let base = pos.as_dvec3();
        let (f, right) = (facing.as_dvec3(), DVec3::new(-f64::from(facing.z), 0.0, f64::from(facing.x)));
        for i in (0..SLOTS).filter(|i| shown(&*host, &e.entity.nbt, *i).is_some()).collect::<Vec<_>>() {
            if fx::rand() >= 0.2 {
                continue;
            }
            // `addSmokeParticles`
            let [mut x, mut y] = OFFSETS[i].map(f64::from);
            if matches!(prop(&state, "facing"), Some("west" | "east")) {
                (x, y) = (y, x);
            }
            let at = [base.x + 0.5 - f.x * x + right.x * x, base.y + 1.0, base.z + 0.5 - f.z * y + right.z * y];
            for _ in 0..3 {
                host.add_particle(&smoke, at, [0.0, 5.0e-4, 0.0]);
            }
        }
        // `animateTick`, for a block near the player.
        if !super::pot::picked(&*host, base) {
            return;
        }
        if fx::rand() < 0.1 {
            crate::sounds::play_local(&*host, "farmersdelight:block.stove.crackle", [base.x + 0.5, base.y, base.z + 0.5], SoundSource::Blocks, 1.0, 1.0);
        }
        let along = fx::rand() * 0.6 - 0.3;
        let at = base + DVec3::new(0.5, fx::rand() * 6.0 / 16.0, 0.5) + f * 0.52 + DVec3::new(f.z.abs(), 0.0, f.x.abs()) * along;
        host.add_particle(&smoke, at.to_array(), [0.0; 3]);
        host.add_particle(&mod_api::ParticleOptions::simple(keys.flame), at.to_array(), [0.0; 3]);
    }

    fn block_entity_submit(&self, host: &dyn ClientHost, e: &mut mod_api::BlockEntitySubmitEvent<'_>) {
        let Some(state) = host.block_state_string(e.state) else { return };
        let yaw = -opposite_yaw(&state);
        for (i, [x, y]) in OFFSETS.into_iter().enumerate() {
            let Some(item) = shown(host, &e.entity.nbt, i) else { continue };
            let draw = &mut *e.draw;
            draw.push();
            draw.translate([0.5, 1.02, 0.5]);
            draw.rotate_about([0.0, 1.0, 0.0], yaw, [0.0; 3]);
            draw.rotate_about([1.0, 0.0, 0.0], 90.0, [0.0; 3]);
            draw.translate([x, y, 0.0]);
            draw.scale([SIZE; 3]);
            draw.item(&item, mod_api::ItemDisplayContext::Fixed, None, i as i32);
            draw.pop();
        }
    }
}

/// `burnEntitySteppingOnStove`
fn burn(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3) {
    let p = pos.as_dvec3();
    let (lo, hi) = (p + DVec3::new(3.0, 16.0, 3.0) / 16.0, p + DVec3::new(13.0, 17.0, 13.0) / 16.0);
    for ent in level.entities_in(&*host, lo.to_array(), hi.to_array()).unwrap_or_default() {
        if host.living(ent).is_some() && ent.on_ground(&*host) == Some(true) && ent.is_shift_key_down(&*host) != Some(true) {
            fx::hurt_typed(host, ent, "farmersdelight:stove_burn", "minecraft:hot_floor", 1.0, None, None);
        }
    }
}
