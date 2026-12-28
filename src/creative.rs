//! Творческий ящик Create (`create:creative_crate`). Порт `CrateBlock`,
//! `WrenchableDirectionalBlock` (установка по взгляду), `CreativeCrateBlock`,
//! `CreativeCrateBlockEntity` (фильтр-окошко сверху с подписью «Бесконечное снабжение») и
//! `BottomlessItemHandler` (Create, MIT): из ящика без конца берётся предмет фильтра, а всё,
//! что в него кладут, исчезает.

use super::*;
use mod_api::{BlockEntityPart, BlockEntitySubmitEvent, BlockPart, Compound, ItemResource, ItemStack, ResourceHandler, Transaction, ITEMS};

use crate::{kinetics, transport};

pub(crate) const CRATE: &str = "create:creative_crate";
/// Фильтр ящика в данных блок-сущности.
pub(crate) const KEY: &str = "PbCreativeCrate";
/// `getLocalOffset`: (0.5, 13.5 / 16, 0.5), окошко лёжа (`rotateXDegrees(90)`).
const SLOT: [f64; 3] = [0.5, 13.5 / 16.0, 0.5];

/// Клиент: окошко фильтра под точкой `point` (клетка `pos`): середина окошка
/// (`ValueBoxTransform.testHit`: ближе `scale / 2` = 0.25).
pub(crate) fn filter_box(state: &str, pos: IVec3, point: [f64; 3]) -> Option<[f64; 3]> {
    if kinetics::block_of(state) != CRATE {
        return None;
    }
    let local = DVec3::from_array(point) - pos.as_dvec3();
    (local.distance(DVec3::from_array(SLOT)) < 0.25).then(|| (pos.as_dvec3() + DVec3::from_array(SLOT)).to_array())
}

/// Клиент: есть ли у ящика `pos` фильтр.
pub(crate) fn client_has_filter(host: &dyn ClientHost, pos: IVec3) -> bool {
    let Some(level) = host.local_player().and_then(|p| p.entity().level(host)) else { return false };
    host.block_entity(level, pos.to_array()).and_then(|be| be.data(host)).is_some_and(|d| crate::hatch::filter_in(host, &d, KEY).is_some())
}

/// `BottomlessItemHandler`: два слота; в первом — предмет фильтра полной стопкой, второй
/// всегда пуст. Вставка в любой слот принимает всё и ничего не хранит.
struct Bottomless {
    filter: Option<ItemStack>,
}

impl Bottomless {
    fn max(&self, host: &dyn Host) -> u32 {
        self.filter.as_ref().map_or(0, |f| host.max_stack_size(f.item()).unwrap_or(64))
    }
}

impl ResourceHandler<ItemResource> for Bottomless {
    fn size(&self, _host: &mut dyn ServerHost) -> usize {
        2
    }
    fn resource(&self, _host: &mut dyn ServerHost, index: usize) -> Option<ItemResource> {
        if index != 0 {
            return None;
        }
        self.filter.as_ref().map(ItemResource::of)
    }
    fn amount(&self, host: &mut dyn ServerHost, index: usize) -> u32 {
        if index != 0 { 0 } else { self.max(&*host) }
    }
    fn capacity(&self, host: &mut dyn ServerHost, _index: usize, resource: &ItemResource) -> u32 {
        host.max_stack_size(resource.item()).unwrap_or(64)
    }
    fn insert(&self, _host: &mut dyn ServerHost, _tx: &Transaction, _index: usize, _resource: &ItemResource, amount: u32) -> u32 {
        amount
    }
    fn extract(&self, host: &mut dyn ServerHost, _tx: &Transaction, index: usize, resource: &ItemResource, amount: u32) -> u32 {
        let Some(f) = &self.filter else { return 0 };
        if index != 0 {
            return 0;
        }
        let want = resource.as_stack();
        if !(f.same_item(want) && f.same_components(want)) {
            return 0;
        }
        amount.min(self.max(&*host))
    }
}

struct Crate;

#[mod_api::horizon_part]
impl BlockEntityPart for Crate {
    fn block_entity_update_tag(&self, e: &mut mod_api::BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let t = e.entity.nbt.get(&KEY.into())?.clone();
        let mut c = Compound::new();
        c.insert(KEY.into(), t);
        Some(c)
    }

    /// `FilteringRenderer`: предмет фильтра лёжа сверху.
    fn block_entity_submit(&self, host: &dyn ClientHost, e: &mut BlockEntitySubmitEvent<'_>) {
        let Some(stack) = crate::hatch::filter_in(host, &e.entity.nbt, KEY).filter(|_| crate::createui::filter_near(host, e.pos)) else { return };
        let id = stack.item().id(host).to_string();
        let block3d = crate::beltinv::item_is_3d(host, &id, stack.item());
        let draw = &mut *e.draw;
        draw.still();
        draw.push();
        draw.translate([SLOT[0] as f32, SLOT[1] as f32, SLOT[2] as f32]);
        draw.rotate_about([1.0, 0.0, 0.0], 90.0, [0.0; 3]);
        // `ValueBoxRenderer.renderItemIntoValueBox` (масштаб окошка 0.5).
        let k = 0.5 * (if block3d { 1.0 } else { 0.5 } + 1.0 / 64.0);
        draw.scale([k; 3]);
        let z = (if block3d { 0.0 } else { -0.15 }) + transport::custom_z_offset(&id);
        draw.translate([0.0, 0.0, z]);
        draw.item(&stack, mod_api::ItemDisplayContext::Fixed, None, 0);
        draw.pop();
    }
}

#[mod_api::horizon_part]
impl BlockPart for Crate {
    /// `WrenchableDirectionalBlock.getStateForPlacement`: `FACING` — куда ближе всего смотрит игрок.
    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<mod_api::BlockState>> {
        let s = level.state_string(e.state)?;
        if kinetics::block_of(&s) != CRATE {
            return None;
        }
        let c = e.context;
        let look = crate::packager::nearest_looking(c.yaw, c.pitch, IVec3::ZERO, true)[0];
        Some(level.block_state_id(&plotsrv::with_prop(&s, "facing", plotsrv::direction_name(look))))
    }

    /// `FilteringBehaviour.destroy`: предмет-фильтр выпадает.
    fn on_destroyed_by_player(&self, host: &mut dyn ServerHost, e: &mut mod_api::OnDestroyedByPlayerEvent<'_>) -> Option<bool> {
        let level = host.player(e.player)?.entity().level(&*host)?;
        let pos = IVec3::from_array(e.pos);
        let filter = host.block_entity(level, e.pos).and_then(|be| be.data(&*host)).and_then(|d| crate::hatch::filter_in(&*host, &d, KEY));
        if let Some(f) = filter.filter(|f| crate::filters::is_filter_item(&*host, f)) {
            let c = pos.as_dvec3() + 0.5;
            let _ = level.spawn_item(host, c.x, c.y, c.z, f, 10);
        }
        None
    }
}

pub(crate) fn register(r: &mut dyn Registrar) {
    let ty = r.block_entity_type(CRATE).blocks(&[CRATE]).build();
    if let Err(e) = r.block_entity_part(&ty, Crate) {
        eprintln!("physblock: creative crate not registered: {e:?}");
    }
    let key = r.block_key(CRATE);
    r.block_capability_before_game(&ITEMS, &key, |host, _side, _state, be| {
        let filter = be?.data(&*host).and_then(|d| crate::hatch::filter_in(&*host, &d, KEY));
        Some(Box::new(Bottomless { filter }) as Box<dyn ResourceHandler<ItemResource>>)
    });
}
