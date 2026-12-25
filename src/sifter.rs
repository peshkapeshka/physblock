//! Просеиватель — машина: берёт вращение снизу, гравий превращает в кремень.
//! Предметы лежат в обычном хранилище Horizon, поэтому воронки, шлюзы, руки, ремни и бункеры
//! работают с ним без единой строки кода.

use mod_api::{
    BlockEntityPart, BlockEntityTickEvent, BlockEntityTickReply, BlockEntityTicksEvent, BlockEntityUpdateTagEvent, BlockPart, Compound, Host, Identifier, ItemStack,
    ModContainer, Registrar, ServerHost, Tag,
};
use physblock::api::prelude::*;
use physblock::api::{arm, display, goggles, kinetics};

const ID: &str = "gearworks:sifter";
const INPUT: usize = 0;
const OUTPUT: usize = 1;
/// Работы на один предмет: при 64 об/мин — 5 секунд.
const WORK: i32 = 6400;
/// Медленнее не просеивает.
const SLOWEST: f32 = 16.0;

pub fn register(r: &mut dyn Registrar) {
    let kind = KineticBlock::new(ID)
        .bottom_shaft()
        .stress_impact(4.0)
        .minimum_speed(SLOWEST)
        .part(Part::fixed("gearworks:block/sifter_drum"))
        .register(r);
    // Своя часть на том же типе блок-сущности: работа с предметами.
    let _ = r.block_entity_part(&kind, Sifter);

    let key = r.block_key(ID);
    r.block_container(
        &key,
        ModContainer { slots: 2, faces: std::array::from_fn(|_| vec![INPUT, OUTPUT]), inputs: vec![INPUT], outputs: vec![OUTPUT], menu: None },
    );

    arm::point(ID, |_| Some(ArmPoint::top()));

    display::source(ID, "gearworks.display.sifted", |host, level, pos| {
        let made = number(&host.block_entity(level, pos)?.data(host)?, "Made");
        Some(made.to_string())
    });

    goggles::info(ID, |host, target, tip| {
        let Some(data) = target.data(host) else { return };
        tip.title(host.translate("gearworks.goggles.sifted").unwrap_or_default());
        tip.value(number(&data, "Made").to_string(), goggles::GOLD);
    });
}

fn number(data: &Compound, key: &str) -> i32 {
    match data.get(&key.into()) {
        Some(Tag::Int(v)) => *v,
        _ => 0,
    }
}

struct Sifter;

#[mod_api::horizon_part]
impl BlockEntityPart for Sifter {
    fn block_entity_ticks(&self, _host: &dyn Host, e: &mut BlockEntityTicksEvent<'_>) {
        e.ticks = true;
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut BlockEntityTickEvent<'_>) {
        // Ничего не менялось — не сохранять и не рассылать.
        *e.reply = BlockEntityTickReply::Unchanged;
        let speed = kinetics::speed(&*host, e.pos).abs();
        if speed < SLOWEST {
            return;
        }
        let item = |id: &str| Identifier::parse(id).ok().and_then(|id| host.item_key(&id));
        let (Some(gravel), Some(flint)) = (item("minecraft:gravel"), item("minecraft:flint")) else { return };
        if e.entity.items.len() <= OUTPUT || !e.entity.items[INPUT].as_ref().is_some_and(|s| s.item() == gravel) {
            return;
        }
        let free = e.entity.items[OUTPUT].as_ref().is_none_or(|s| s.item() == flint && s.count() < 64);
        if !free {
            return;
        }
        let work = number(&e.entity.nbt, "Work") + speed as i32;
        if work < WORK {
            e.entity.nbt.insert("Work".into(), Tag::Int(work));
            *e.reply = BlockEntityTickReply::Changed;
            return;
        }
        let (left, done) = (e.entity.items[INPUT].as_ref().map_or(0, |s| s.count()) - 1, e.entity.items[OUTPUT].as_ref().map_or(0, |s| s.count()) + 1);
        e.entity.items[INPUT] = ItemStack::new(gravel, left);
        e.entity.items[OUTPUT] = ItemStack::new(flint, done);
        e.entity.nbt.insert("Work".into(), Tag::Int(0));
        let made = number(&e.entity.nbt, "Made") + 1;
        e.entity.nbt.insert("Made".into(), Tag::Int(made));
        *e.reply = BlockEntityTickReply::Changed;
        host.block_entity_sync(e.pos);
    }

    /// Клиенту нужен только счётчик — для очков.
    fn block_entity_update_tag(&self, e: &mut BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let mut out = Compound::new();
        out.insert("Made".into(), Tag::Int(number(&e.entity.nbt, "Made")));
        Some(out)
    }
}

#[mod_api::horizon_part]
impl BlockPart for Sifter {}
