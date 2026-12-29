//! Create (MIT) — LinkBehaviour.readFromClipboard/writeToClipboard.
//! Редстоун-связь Create (`create:redstone_link`). Порт `RedstoneLinkBlock`,
//! `RedstoneLinkBlockEntity`, `RedstoneLinkNetworkHandler` и `RedstoneLinkFrequencySlot`
//! из Create (MIT, см. THIRD_PARTY_NOTICES.md).
//!
//! Передатчик читает сигнал соседей; приёмник отдаёт наибольшую силу среди передатчиков
//! с той же парой частот (два предмета, порядок важен) ближе 256 блоков в том же мире.
//! Частоты задаются кликом предметом по окошку (пустой рукой — очистить); Shift + клик
//! пустой рукой или ключом — переключить передатчик/приёмник.
//!
//! Частота сравнивает тип предмета и его цвет окраски, как Frequency в Create.

use crate::cfg;
use super::*;
use mod_api::{
    BlockEntityPart, BlockEntitySubmitEvent, BlockEntityTickEvent, BlockEntityTickReply, BlockEntityTicksEvent, BlockEntityUpdateTagEvent, BlockPart,
    Compound, InteractionResult, ItemStack, Tag, UseItemOnEvent, UseWithoutItemEvent,
};

pub(crate) const LINK: &str = "create:redstone_link";
const FREQ_KEY: &str = "PbFreq";
/// Радиус попадания по окошку частоты, в блоках (`scale / 3.5`).
const HIT: f64 = 0.4975 / 3.5;

#[derive(Clone, Debug, Default, Eq, Hash, PartialEq)]
pub(crate) struct Frequency {
    item: String,
    dyed_rgb: Option<i32>,
}

fn rgb(value: &Tag) -> Option<i32> {
    let value = match value {
        Tag::Compound(c) => c.get(&"rgb".into())?,
        value => value,
    };
    if let Tag::Int(rgb) = value { Some(*rgb) } else { None }
}
impl Frequency {
    pub(crate) fn of(host: &dyn Host, stack: Option<&ItemStack>) -> Self {
        let Some(stack) = stack else { return Self::default(); };
        let item=stack.item().id(host);
        if item=="minecraft:air" || item.is_empty() {return Self::default();}
        let dyed_rgb=stack.components().and_then(|c|c.as_nbt().get(&"minecraft:dyed_color".into())).and_then(rgb);
        Self{item,dyed_rgb}
    }
}

/// Preserve the item seen in the slot and used by the clipboard/controller,
/// without adding its damage/name/other components to the network identity.
#[derive(Clone, Default)]
struct Slot {
    key: Frequency,
    stack: Option<Compound>,
}
impl Slot {
    fn new(h:&dyn Host,s:Option<&ItemStack>)->Self {
        let key=Frequency::of(h,s);
        if key.item.is_empty(){return Self::default();}
        let stack=s.and_then(|s|{
            let mut s=s.clone();
            s.set_count(1).ok()?;
            s.to_nbt(h)
        });
        Self {key,stack}
    }
    fn read(h:&dyn Host,tag:&Tag)->Self {
        match tag {
            // Existing saves encoded only the uncoloured item identity.
            Tag::String(s)=>Self{key:Frequency{item:s.to_string_lossy(),dyed_rgb:None},stack:None},
            Tag::Compound(c)=>{
                let Some(Tag::String(id))=c.get(&"Item".into())else{return Self::default();};
                let key=Frequency{item:id.to_string_lossy(),dyed_rgb:c.get(&"Color".into()).and_then(rgb)};
                let stack=if let Some(Tag::Compound(n))=c.get(&"Sample".into())
                    && ItemStack::from_nbt(h,n).is_some_and(|s|Frequency::of(h,Some(&s))==key) {
                    Some(n.clone())
                }else{None};
                Self{key,stack}
            }
            _=>Self::default(),
        }
    }
    fn tag(&self)->Tag {
        let mut c=Compound::new();
        c.insert("Item".into(),Tag::String(self.key.item.as_str().into()));
        if let Some(rgb)=self.key.dyed_rgb{c.insert("Color".into(),Tag::Int(rgb));}
        if let Some(s)=&self.stack{c.insert("Sample".into(),Tag::Compound(s.clone()));}
        Tag::Compound(c)
    }
    fn display(&self,h:&dyn Host)->Option<ItemStack>{
        if let Some(s)=self.stack.as_ref().and_then(|n|ItemStack::from_nbt(h,n)){return Some(s);}
        let mut s=crate::sawing::stack_of(h,&self.key.item,1)?;
        if let Some(rgb)=self.key.dyed_rgb {
            let dye=Compound::from_iter([("rgb".into(),Tag::Int(rgb))]);
            s.apply_components(&Compound::from_iter([("minecraft:dyed_color".into(),Tag::Compound(dye))])).ok()?;
        }
        Some(s)
    }
}

#[derive(Clone, Default)]
struct Link {
    freq: [Slot; 2],
    receiver: bool,
    /// Сила передатчика.
    transmit: i32,
    /// Принятая сила (приёмник).
    received: i32,
    /// Что насчитал приёмник аддона.
    heard: i32,
    /// Игровое время последнего тика.
    seen: i64,
    loaded: bool,
    /// The frequencies as the block entity had them at the last tick.
    saved: Option<Tag>,
    /// `FactoryPanelSupportBehaviour.linkedPanels`: панели контроллеров, связанные со связью.
    panels: Vec<crate::factory::PPos>,
    /// Где связь на самом деле, если она на постройке.
    world: Option<DVec3>,
}

impl Link {
    fn at(&self, pos: IVec3) -> DVec3 {
        self.world.unwrap_or(pos.as_dvec3() + 0.5)
    }
}

const GAUGES_KEY: &str = "LinkedGauges";

fn panels_tag(l: &Link) -> Tag {
    Tag::List(
        l.panels
            .iter()
            .map(|p| {
                let mut c = Compound::new();
                c.insert("pos".into(), Tag::IntArray(vec![p.pos.x, p.pos.y, p.pos.z]));
                c.insert("slot".into(), Tag::String(crate::factory::SLOTS[p.slot].0.into()));
                Tag::Compound(c)
            })
            .collect(),
    )
}

/// Контроллер: связь в клетке `pos` — (`isOutput` — приёмник, `shouldPanelBePowered`);
/// None — связи нет или она не загружена.
pub(crate) fn panel_link(_host: &dyn Host, dim: &str, pos: IVec3) -> Option<(bool, bool)> {
    with(|m| m.get(&(dim.to_owned(), pos)).map(|l| (l.receiver, l.received > 0)))
}

/// `FactoryPanelSupportBehaviour.connect`.
pub(crate) fn connect_panel(host: &mut dyn ServerHost, level: LevelRef, dim: &str, pos: IVec3, panel: crate::factory::PPos) {
    edit_panels(host, level, dim, pos, |v| {
        if !v.contains(&panel) {
            v.push(panel);
        }
    });
}

/// `FactoryPanelSupportBehaviour.disconnect`.
pub(crate) fn disconnect_panel(host: &mut dyn ServerHost, level: LevelRef, dim: &str, pos: IVec3, panel: crate::factory::PPos) {
    edit_panels(host, level, dim, pos, |v| v.retain(|p| *p != panel));
}

fn edit_panels(host: &mut dyn ServerHost, level: LevelRef, dim: &str, pos: IVec3, f: impl FnOnce(&mut Vec<crate::factory::PPos>)) {
    let key = (dim.to_owned(), pos);
    let mut l = with(|m| m.get(&key).cloned());
    if l.is_none() {
        // Ещё не тикала: прочитать данные.
        let mut fresh = Link::default();
        if let Some(d) = host.block_entity(level, pos.to_array()).and_then(|be| be.data(&*host)) {
            load(host,&d,&mut fresh);
        }
        l = Some(fresh);
    }
    let mut l = l.unwrap();
    f(&mut l.panels);
    let tag = panels_tag(&l);
    with(|m| m.insert(key, l));
    if let Some(be) = host.block_entity(level, pos.to_array()) {
        let mut c = Compound::new();
        c.insert(GAUGES_KEY.into(), tag);
        let _ = be.merge_data(host, c);
    }
}

static LINKS: LazyLock<Mutex<HashMap<(String, IVec3), Link>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

fn with<R>(f: impl FnOnce(&mut HashMap<(String, IVec3), Link>) -> R) -> R {
    f(&mut LINKS.lock().unwrap_or_else(|e| e.into_inner()))
}

pub(crate) fn clear_server() {
    with(|m| m.clear());
}

fn facing(s: &str) -> IVec3 {
    kinetics::prop(s, "facing").and_then(plotsrv::direction_named).unwrap_or(IVec3::NEG_Z)
}

fn is_receiver(s: &str) -> bool {
    kinetics::prop(s, "receiver") == Some("true") || own(s).is_some()
}

/// Приёмник аддона: силу сигнала считает он сам.
fn own(s: &str) -> Option<&'static crate::api::links::Strength> {
    crate::api::links::of(kinetics::block_of(s))
}

pub(crate) fn is_link(s: &str) -> bool {
    kinetics::block_of(s) == LINK || own(s).is_some()
}

/// Передатчик аддона: силу и окошки даёт он сам.
fn sender(s: &str) -> Option<&'static crate::api::links::Transmitter> {
    crate::api::links::sender(kinetics::block_of(s))
}

fn has_slots(s: &str) -> bool {
    is_link(s) || sender(s).is_some()
}

/// Центры открытых окошек частот; у закрытого передатчика их нет.
fn open_slots(s: &str) -> Option<[DVec3; 2]> {
    match sender(s) {
        Some(t) => t.windows(s).map(|w| w.map(|w| DVec3::from_array(w.center))),
        None => Some(slots(s)),
    }
}

/// Каждый тик до блоков: где связи построек в мире и что слышат приёмники аддонов.
pub(crate) fn bodies_tick(host: &mut dyn ServerHost, b: &mut crate::api::bodies::Bodies<'_>) {
    let dim = b.dimension;
    let now = b.level.game_time(&*host).unwrap_or(0);
    let mine: Vec<IVec3> = with(|m| m.keys().filter(|k| k.0 == dim).map(|k| k.1).collect());
    let placed: Vec<_> = mine.into_iter().map(|p| {
        let body = b.at(p.to_array());
        (p, body, body.and_then(|id| b.to_world(id, (p.as_dvec3() + 0.5).to_array())).map(DVec3::from_array))
    }).collect();
    let mut listening = Vec::new();
    with(|m| {
        for (p, body, world) in placed {
            if let Some(l) = m.get_mut(&(dim.to_owned(), p)) {
                l.world = world;
                if l.receiver && l.loaded {
                    listening.push((p, body, l.at(p), l.freq.each_ref().map(|slot| slot.key.clone())));
                }
            }
        }
    });
    for (p, body, at, freq) in listening {
        let s = crate::transport::state_at(&*host, b.level, p);
        let Some(strength) = own(&s) else { continue };
        let mut from: Vec<(DVec3, i32)> = with(|m| {
            m.iter().filter(|((d, _), l)| d == dim && !l.receiver && l.transmit > 0 && reaches(l, &freq) && now.abs_diff(l.seen) <= 2).map(|((_, q), l)| (l.at(*q), l.transmit)).collect()
        });
        from.extend(crate::controller::sources(dim, &freq).into_iter().map(|q| (q.as_dvec3() + 0.5, 15)));
        let turn = body.and_then(|id| b.world.scene.pose(id)).map(|pose| pose.rotation.inverse());
        let sources: Vec<_> = from.into_iter().map(|(q, power)| {
            let d = q - at;
            crate::api::links::Source { offset: turn.map_or(d, |t| t * d).to_array(), power }
        }).collect();
        let got = strength(&crate::api::links::Heard { dimension: dim, pos: p.to_array(), state: crate::api::State::new(&s), sources: &sources }).clamp(0, 15);
        with(|m| {
            if let Some(l) = m.get_mut(&(dim.to_owned(), p)) {
                l.heard = got;
            }
        });
    }
}

/// Центры окошек частот (первое, второе) в координатах блока (`RedstoneLinkFrequencySlot`).
fn slots(s: &str) -> [DVec3; 2] {
    let f = facing(s);
    let c = DVec3::splat(0.5);
    // `LinkedReceiverFrequencySlot`.
    if own(s).is_some() {
        return [10.0 / 16.0, 0.0].map(|first| match f.y {
            1 => DVec3::new(11.0 / 16.0, 2.5 / 16.0, 3.0 / 16.0 + first),
            -1 => DVec3::new(11.0 / 16.0, 1.0 - 2.5 / 16.0, 1.0 - 3.0 / 16.0 - first),
            _ => {
                let (x, z) = (5.0 / 16.0 - 0.5, 2.5 / 16.0 - 0.5);
                let (sin, cos) = (f64::from(f.x), f64::from(f.z));
                c + DVec3::new(cos * x + sin * z, 3.0 / 16.0 + first - 0.5, cos * z - sin * x)
            }
        });
    }
    let depth = (8.0 - 3.01) / 16.0;
    let gap = 2.5 / 16.0;
    match (f.x, f.y, f.z) {
        (0, 1, 0) => [c - DVec3::Y * depth + DVec3::Z * gap, c - DVec3::Y * depth - DVec3::Z * gap],
        (0, -1, 0) => [c + DVec3::Y * depth - DVec3::Z * gap, c + DVec3::Y * depth + DVec3::Z * gap],
        _ => {
            let back = -f.as_dvec3() * depth;
            [c + back + DVec3::Y * gap, c + back - DVec3::Y * gap]
        }
    }
}

/// Поворот предметов в окошках связи: вокруг вертикали и вокруг X.
fn slot_turn(f: IVec3) -> [f32; 2] {
    match (f.x, f.y, f.z) {
        (0, 1, 0) => [0.0, 90.0],
        (0, -1, 0) => [0.0, 270.0],
        // `AngleHelper.horizontalAngle` + 180.
        (0, _, 1) => [180.0, 0.0],
        (-1, _, 0) => [270.0, 0.0],
        (0, _, -1) => [0.0, 0.0],
        _ => [90.0, 0.0],
    }
}

fn load(h:&dyn Host,nbt: &Compound, l: &mut Link) {
    if let Some(Tag::List(list)) = nbt.get(&FREQ_KEY.into()) {
        for (i, t) in list.iter().take(2).enumerate() {
            l.freq[i]=Slot::read(h,t);
        }
    }
    if let Some(Tag::List(list)) = nbt.get(&GAUGES_KEY.into()) {
        l.panels = list
            .iter()
            .filter_map(|t| {
                let Tag::Compound(c) = t else { return None };
                let Some(Tag::IntArray(v)) = c.get(&"pos".into()) else { return None };
                let Some(Tag::String(name)) = c.get(&"slot".into()) else { return None };
                let name = name.to_string_lossy();
                let slot = crate::factory::SLOTS.iter().position(|s| s.0 == name)?;
                (v.len() == 3).then(|| crate::factory::PPos { pos: IVec3::new(v[0], v[1], v[2]), slot })
            })
            .collect();
    }
    l.loaded = true;
}

fn freq_tag(l: &Link) -> Tag {
    Tag::List(l.freq.iter().map(Slot::tag).collect())
}

fn tuned(l:&Link,freq:&[Frequency;2])->bool {
    l.freq[0].key==freq[0] && l.freq[1].key==freq[1]
}

/// Слышат ли частоты друг друга: равны или у одной из них подстановка аддона вместо любого предмета.
pub(crate) fn heard(a: [&Frequency; 2], b: [&Frequency; 2]) -> bool {
    if a == b {
        return true;
    }
    let any = |f: &Frequency| crate::api::links::is_wildcard(&f.item);
    let covers = |x: [&Frequency; 2], y: [&Frequency; 2]| (0..2).all(|i| any(x[i]) || x[i] == y[i]);
    !a.iter().all(|f| any(f)) && !b.iter().all(|f| any(f)) && (covers(a, b) || covers(b, a))
}

fn reaches(l: &Link, freq: &[Frequency; 2]) -> bool {
    heard([&l.freq[0].key, &l.freq[1].key], [&freq[0], &freq[1]])
}
pub(crate) fn link_stacks(h:&dyn Host,dim:&str,pos:IVec3)->Option<[Option<ItemStack>;2]>{
    let slots=with(|m|m.get(&(dim.to_owned(),pos)).filter(|l|l.loaded).map(|l|l.freq.clone()))
        .or_else(||{
            let level=level_of(h,dim)?;
            let data=h.block_entity(level,pos.to_array())?.data(h)?;
            let mut fresh=Link::default();
            load(h,&data,&mut fresh);
            Some(fresh.freq)
        })?;
    Some(slots.each_ref().map(|slot|slot.display(h)))
}

/// RedstoneLinkCondition uses every loaded network, including controllers and
/// other dimensions. Normal receivers still use their local world and range.
fn schedule_sources(m:&HashMap<(String,IVec3),Link>,freq:&[Frequency;2])->Vec<(String,IVec3)>{
    m.iter().filter_map(|((dim,p),l)|
        (l.loaded && !l.receiver && l.transmit>0 && tuned(l,freq)).then_some((dim.clone(),*p))).collect()
}
pub(crate) fn schedule_power(h:&dyn ServerHost,freq:&[Frequency;2])->bool {
    let matches=with(|m|schedule_sources(m,freq));
    matches.into_iter().any(|(dim,p)|{
        let Some(level)=level_of(h,&dim)else{return false;};
        if !level.is_loaded(h,p.to_array()){return false;}
        let state=crate::transport::state_at(h,level,p);
        kinetics::block_of(&state)==LINK && !is_receiver(&state) && kinetics::prop(&state,"powered")==Some("true")
    }) || crate::controller::schedule_power(h,freq)
}
/// The controller awards only on a newly registered input with an actual
/// listening link in the same frequency network, not on binding a button.
pub(crate) fn listens_at(host: &dyn Host, level: LevelRef, dim: &str, pos: IVec3, freq: &[Frequency; 2]) -> bool {
    let candidates = with(|m| {
        m.iter().filter(|((d, p), l)| {
            d == dim && l.loaded && l.receiver && tuned(l,freq)
                && (l.at(*p) - (pos.as_dvec3() + 0.5)).length_squared() < (cfg::LINK_RANGE.get() as f64) * (cfg::LINK_RANGE.get() as f64)
        }).map(|((_, p), _)| *p).collect::<Vec<_>>()
    });
    candidates.into_iter().any(|p| {
        let s = crate::transport::state_at(host, level, p);
        is_link(&s) && is_receiver(&s)
    })
}

/// Наибольшая сила передатчиков той же частоты рядом (`RedstoneLinkNetworkHandler.updateNetworkOf`).
fn network_power(m: &HashMap<(String, IVec3), Link>, dim: &str, at: DVec3, freq: &[Frequency; 2], now: i64) -> i32 {
    let pos = at.floor().as_ivec3();
    m.iter()
        .filter(|((d, p), l)| d == dim && !l.receiver && reaches(l,freq) && now.abs_diff(l.seen)<=2 && (l.at(*p) - at).length_squared() < (cfg::LINK_RANGE.get() as f64) * (cfg::LINK_RANGE.get() as f64))
        .map(|(_, l)| l.transmit)
        .max()
        .unwrap_or(0)
        .max(crate::controller::power(dim, pos, freq, cfg::LINK_RANGE.get() as f64))
        .clamp(0, 15)
}

fn set_state(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, s: &str) {
    if let Some(id) = host.block_state_id(s) {
        let _ = level.set_block(host, pos.to_array(), id, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS);
    }
}

/// Сила сменилась: обновить соседей и блок, к которому прикреплено (`updateSelfAndAttached`).
fn notify(host: &mut dyn ServerHost, level: LevelRef, pos: IVec3, s: &str) {
    let attached = pos - facing(s);
    if let Some(id) = host.block_state_id(s) {
        let _ = level.update_neighbors(host, pos.to_array(), id, mod_api::NeighbourUpdate::Neighbours);
    }
    if let Some(b) = level.block_state(&*host, attached.to_array()) {
        let _ = level.update_neighbors(host, attached.to_array(), b, mod_api::NeighbourUpdate::Neighbours);
    }
}

struct RedLink;

#[mod_api::horizon_part]
impl BlockEntityPart for RedLink {
    fn block_entity_ticks(&self, _host: &dyn Host, e: &mut BlockEntityTicksEvent<'_>) {
        e.ticks = true;
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, e: &mut BlockEntityTickEvent<'_>) {
        *e.reply = BlockEntityTickReply::Unchanged;
        let dim = host.dimension().to_owned();
        let Some(level) = level_of(&*host, &dim) else { return };
        let pos = IVec3::from_array(e.pos);
        let Some(s) = level.block_state(&*host, e.pos).and_then(|b| host.block_state_string(b)) else { return };
        if !has_slots(&s) {
            return;
        }
        let custom = own(&s).is_some();
        let now = level.game_time(&*host).unwrap_or(0);
        let receiver = is_receiver(&s);
        let powered = kinetics::prop(&s, "powered") == Some("true");
        let key = (dim.clone(), pos);
        let mut l = with(|m| {
            // Забыть сломанные связи.
            if now % 200 == 0 {
                m.retain(|(d,_),l|*d!=dim || now.abs_diff(l.seen)<=100);
            }
            m.get(&key).cloned()
        })
        .unwrap_or_default();
        // Частоты пишутся в первый же тик: нет их — здесь новый блок, а память осталась от прежнего.
        if l.loaded && !e.entity.nbt.contains_key(&FREQ_KEY.into()) {
            l = Link { world: l.world, ..Link::default() };
        }
        if !l.loaded {
            load(host,&e.entity.nbt,&mut l);
        } else if e.entity.nbt.get(&FREQ_KEY.into()) != l.saved.as_ref() {
            // Written from outside (a schematic, a command) or another link in the same place.
            l.freq = Default::default();
            load(host,&e.entity.nbt,&mut l);
        }
        let was_receiver = l.receiver;
        l.receiver = receiver;
        l.seen = now;
        if receiver {
            l.transmit = 0;
            let freq=l.freq.each_ref().map(|slot|slot.key.clone());
            let p=with(|m|if custom { l.heard } else { network_power(m,&dim,l.at(pos),&freq,now) });
            let changed = p != l.received || was_receiver != receiver;
            l.received = p;
            with(|m| m.insert(key, l.clone()));
            if (p > 0) != powered {
                set_state(host, level, pos, &plotsrv::with_prop(&s, "powered", if p > 0 { "true" } else { "false" }));
            }
            if changed {
                notify(host, level, pos, &s);
                // `panelSupport.notifyPanels()`.
                for panel in &l.panels {
                    crate::factory::notify_panel(&dim, *panel);
                }
            }
        } else if let Some(t) = sender(&s) {
            if let Some(p) = t.power(&s, &e.entity.nbt) {
                l.transmit = p;
            }
            with(|m| m.insert(key, l.clone()));
        } else {
            let mut p = level.best_neighbor_signal(&*host, e.pos).unwrap_or(0).clamp(0, 15);
            // `shouldBePoweredTristate`: горящая панель контроллера включает передатчик; панель
            // не загружена — сила прежняя.
            if !l.panels.is_empty() {
                match crate::factory::should_be_powered(&*host, level, &l.panels) {
                    Some(true) => p = 15,
                    Some(false) => {}
                    None => p = l.transmit,
                }
            }
            l.transmit = p;
            l.received = 0;
            with(|m| m.insert(key, l.clone()));
            if (p > 0) != powered {
                set_state(host, level, pos, &plotsrv::with_prop(&s, "powered", if p > 0 { "true" } else { "false" }));
            }
            if was_receiver {
                notify(host, level, pos, &s);
            }
        }
        // Частоты — в данные блока и клиентам.
        let gauges = panels_tag(&l);
        if e.entity.nbt.get(&GAUGES_KEY.into()) != Some(&gauges) {
            e.entity.nbt.insert(GAUGES_KEY.into(), gauges);
            *e.reply = BlockEntityTickReply::Changed;
        }
        let tag = freq_tag(&l);
        with(|m| {
            if let Some(l) = m.get_mut(&(dim, pos)) {
                l.saved = Some(tag.clone());
            }
        });
        if e.entity.nbt.get(&FREQ_KEY.into()) != Some(&tag) {
            e.entity.nbt.insert(FREQ_KEY.into(), tag);
            host.block_entity_sync(e.pos);
            *e.reply = BlockEntityTickReply::Changed;
        }
    }

    fn block_entity_update_tag(&self, e: &mut BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let t = e.entity.nbt.get(&FREQ_KEY.into())?.clone();
        let mut c = Compound::new();
        c.insert(FREQ_KEY.into(), t);
        crate::api::links::synced(&e.entity.nbt, &mut c);
        Some(c)
    }

    /// `LinkRenderer`: предметы частот в окошках.
    fn block_entity_submit(&self, host: &dyn ClientHost, e: &mut BlockEntitySubmitEvent<'_>) {
        let Some(Tag::List(list)) = e.entity.nbt.get(&FREQ_KEY.into()) else { return };
        let Some(s) = host.block_state_string(e.state) else { return };
        if !crate::createui::filter_near(host, e.pos) {
            return;
        }
        let turns = match sender(&s) {
            Some(t) => match t.windows(&s) {
                Some(w) => w.map(|w| w.turn),
                None => return,
            },
            None => [slot_turn(facing(&s)); 2],
        };
        let Some(spots) = open_slots(&s) else { return };
        let draw = &mut *e.draw;
        draw.still();
        for (i, t) in list.iter().take(2).enumerate() {
            let sample=Slot::read(host,t);
            let Some(stack)=sample.display(host)else{continue;};
            let block=beltinv::item_is_3d(host,&sample.key.item,stack.item());
            let at = spots[i];
            draw.push();
            draw.translate([at.x as f32, at.y as f32, at.z as f32]);
            let [yaw, pitch] = turns[i];
            draw.rotate_about([0.0, 1.0, 0.0], yaw, [0.0; 3]);
            draw.rotate_about([1.0, 0.0, 0.0], pitch, [0.0; 3]);
            draw.scale([0.4975; 3]);
            // `ValueBoxRenderer.renderItemIntoValueBox`.
            let k = if block { 1.0 } else { 0.5 } + 1.0 / 64.0;
            draw.scale([k; 3]);
            if !block {
                draw.translate([0.0, 0.0, -0.15]);
            }
            draw.item(&stack, mod_api::ItemDisplayContext::Fixed, None, e.pos[0] ^ e.pos[2] ^ i as i32);
            draw.pop();
        }
    }
}

/// Клиент: заберёт ли связь этот клик (тогда клиент не ставит блок и не пробует второй рукой).
pub(crate) fn client_takes_click(host: &dyn mod_api::ClientHost, click: &mod_api::BlockClick<'_>) -> bool {
    let Some(player) = host.local_player() else { return false };
    let Some(level) = player.entity().level(host) else { return false };
    let Some(s) = level.block_state(host, click.pos).and_then(|b| host.block_state_string(b)) else { return false };
    if !has_slots(&s) {
        return false;
    }
    let custom = own(&s).is_some() || sender(&s).is_some();
    let held = click.stack.map(|st| st.item().id(host).as_str().to_owned()).filter(|id| id != "minecraft:air" && !id.is_empty());
    let sneak = player.entity().is_shift_key_down(host).unwrap_or(false);
    if !custom && (held.as_deref() == Some("create:wrench") || (sneak && held.is_none())) {
        return true;
    }
    if sneak {
        return false;
    }
    let local = DVec3::from_array(click.hit.point) - IVec3::from_array(click.pos).as_dvec3();
    open_slots(&s).is_some_and(|all| all.iter().any(|c| (local - *c).length() < HIT))
}

/// Клик: по окошку — частота, Shift пустой рукой или ключом — режим.
fn click(host: &mut dyn ServerHost, click: &mod_api::BlockClick<'_>) -> Option<InteractionResult> {
    let dim = click.dimension.key().id().to_owned();
    let level = level_of(&*host, &dim)?;
    let pos = IVec3::from_array(click.pos);
    let s = level.block_state(&*host, click.pos).and_then(|b| host.block_state_string(b))?;
    if !has_slots(&s) {
        return None;
    }
    let custom = own(&s).is_some() || sender(&s).is_some();
    // Пустая рука может прийти как стак воздуха.
    let held = click.stack.map(|st| st.item().id(&*host).as_str().to_owned()).filter(|id| id != "minecraft:air" && !id.is_empty());
    let wrench = held.as_deref() == Some("create:wrench");
    let sneak = create::sneaking(&*host, click.player_entity_id);
    if custom && wrench {
        return None;
    }
    if !custom && (wrench || (sneak && held.is_none())) {
        // `RedstoneLinkBlock.toggleMode`.
        let receiver = !is_receiver(&s);
        let signal = level.has_neighbor_signal(&*host, click.pos);
        let new = plotsrv::with_prop(&plotsrv::with_prop(&s, "receiver", if receiver { "true" } else { "false" }), "powered", if signal { "true" } else { "false" });
        set_state(host, level, pos, &new);
        notify(host, level, pos, &new);
        return Some(InteractionResult::Success);
    }
    if sneak {
        return None;
    }
    let local = DVec3::from_array(click.hit.point) - pos.as_dvec3();
    let i = open_slots(&s)?.iter().position(|c| (local - *c).length() < HIT)?;
    let key = (dim.clone(), pos);
    let sample=Slot::new(host,click.stack);
    // Данные блока ещё не прочитаны (не было тика) — подождать.
    with(|m| {
        let l = m.get_mut(&key).filter(|l| l.loaded)?;
        l.freq[i]=sample;
        Some(())
    })?;
    let _ = level.play_sound(host, "minecraft:entity.item_frame.add_item", (pos.as_dvec3() + 0.5).to_array(), mod_api::SoundSource::Blocks, 0.25, 0.1);
    Some(InteractionResult::Success)
}

#[mod_api::horizon_part]
impl BlockPart for RedLink {
    /// Смотрит от блока, по которому кликнули (`DirectionalBlock`, грань клика).
    fn state_for_placement(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::StateForPlacementEvent<'_>) -> Option<Option<mod_api::BlockState>> {
        let f = plotsrv::direction_name(create::direction_vec(e.context.face));
        let s = level.state_string(e.state)?;
        if sender(&s).is_some() {
            return None;
        }
        if own(&s).is_some() {
            return level.block_state_id(&plotsrv::with_prop(&s, "facing", f)).map(Some);
        }
        level.block_state_id(&format!("{LINK}[facing={f},powered=false,receiver=false]")).map(Some)
    }

    /// Опора пропала — блок ломается (`RedstoneLinkBlock.canSurvive`).
    fn update_shape(&self, level: &mut dyn mod_api::LevelTicksHost, e: &mut mod_api::UpdateShapeEvent) -> Option<mod_api::BlockState> {
        let s = level.state_string(e.state)?;
        if !is_link(&s) || create::direction_vec(e.direction) != -facing(&s) {
            return None;
        }
        let other = level.state_string(e.neighbour)?;
        let gone = matches!(kinetics::block_of(&other), "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air" | "minecraft:water" | "minecraft:lava");
        if gone { level.block_state_id("minecraft:air") } else { None }
    }

    fn is_signal_source(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::IsSignalSourceEvent) {
        if let Some(s) = level.state_string(e.state) {
            if is_link(&s) {
                e.source = is_receiver(&s);
            }
        }
    }

    /// Приёмник: слабый сигнал во все стороны, сильный — в блок, к которому прикреплён.
    fn block_signal(&self, level: &dyn mod_api::LevelHost, e: &mut mod_api::BlockSignalEvent) {
        let Some(s) = level.state_string(e.state) else { return };
        if !is_receiver(&s) || !is_link(&s) {
            return;
        }
        if e.direct && create::direction_vec(e.face) != -facing(&s) {
            e.signal = 0;
            return;
        }
        let dim = e.dimension.key().id().to_owned();
        let pos = IVec3::new(e.pos.x, e.pos.y, e.pos.z);
        e.signal = with(|m| m.get(&(dim, pos)).map_or(0, |l| l.received));
    }

    fn use_item_on(&self, host: &mut dyn ServerHost, e: &mut UseItemOnEvent<'_>) -> Option<InteractionResult> {
        click(host, e.click)
    }

    fn use_without_item(&self, host: &mut dyn ServerHost, e: &mut UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        click(host, e.click)
    }
}

/// Частоты из данных блока — клиенту.
pub(crate) fn synced_slots(nbt: &Compound, out: &mut Compound) {
    if let Some(t) = nbt.get(&FREQ_KEY.into()) {
        out.insert(FREQ_KEY.into(), t.clone());
    }
}

/// Вид блока аддона — приёмник или передатчик.
pub(crate) fn attach(r: &mut dyn Registrar, kind: &mod_api::BlockEntityTypeKey) {
    if let Err(e) = r.block_entity_part(kind, RedLink) {
        eprintln!("physblock: связь аддона не подключена: {e:?}");
    }
}

pub(crate) fn register(r: &mut dyn Registrar) {
    let ty = r.block_entity_type("create:redstone_link").blocks(&[LINK]).build();
    if let Err(e) = r.block_entity_part(&ty, RedLink) {
        eprintln!("physblock: редстоун-связь не подключена: {e:?}");
    }
}

// Create 6.0.10 (MIT), LinkBehaviour.writeToClipboard/readFromClipboard.
pub(crate) fn clipboard_copy(h:&dyn Host,l:LevelRef,pos:[i32;3])->Option<Tag>{
    let dim=l.dimension().id(h)?;
    let slots=link_stacks(h,&dim,IVec3::from_array(pos))?;
    let mut c=Compound::new();
    for (i,k) in ["First","Last"].iter().enumerate(){
        let saved=if let Some(s)=&slots[i]{s.to_nbt(h)?}else{Compound::new()};
        c.insert((*k).into(),Tag::Compound(saved));
    }
    Some(Tag::Compound(c))
}
pub(crate) fn clipboard_paste(h:&mut dyn ServerHost,l:LevelRef,pos:[i32;3],tag:&Tag)->bool{
    let mut freq=[Slot::default(),Slot::default()];
    for (i,k) in ["First","Last"].iter().enumerate(){
        let Some(Tag::Compound(c))=tag.get(k)else{return false;};
        if !c.is_empty(){
            let Some(s)=ItemStack::from_nbt(h,c)else{return false;};
            freq[i]=Slot::new(h,Some(&s));
        }
    }
    let Some(dim)=l.dimension().id(h)else{return false;};
    let Some(be)=h.block_entity(l,pos)else{return false;};
    let Some(nbt)=be.data(h)else{return false;};
    let key=(dim,IVec3::from_array(pos));
    let link=with(|m|{
        let mut link=m.get(&key).cloned().unwrap_or_default();
        if !link.loaded{load(h,&nbt,&mut link);}
        link.freq=freq;
        m.insert(key,link.clone());
        link
    });
    let mut c=Compound::new();
    c.insert(FREQ_KEY.into(),freq_tag(&link));
    let _=be.merge_data(h,c);
    h.block_entity_sync(pos);
    true
}

#[cfg(test)]
mod parity_tests {
    use super::*;
    #[test]
    fn a_wildcard_hears_everything_but_two_hear_only_each_other() {
        crate::api::links::wildcard("t:any");
        let f = |item: &str| Frequency { item: item.into(), dyed_rgb: None };
        let (w, a, b, none) = (f("t:any"), f("t:a"), f("t:b"), Frequency::default());
        let both = |x: [&Frequency; 2], y: [&Frequency; 2]| {
            assert_eq!(heard(x, y), heard(y, x));
            heard(x, y)
        };
        assert!(both([&a, &b], [&a, &b]) && !both([&a, &b], [&b, &a]));
        assert!(both([&w, &b], [&a, &b]) && both([&w, &none], [&a, &none]) && !both([&w, &b], [&a, &a]));
        // Подстановки в разных окошках друг друга не дополняют.
        assert!(!both([&w, &b], [&a, &w]) && both([&w, &b], [&w, &b]));
        assert!(!both([&w, &w], [&a, &b]) && both([&w, &w], [&w, &w]));
    }
    #[test]
    fn frequencies_ignore_cosmetic_tags_but_keep_exact_dyed_color_and_legacy_saves(){
        use mod_api::testing::FakeHost;
        mod_api::__private::part_tests::game_thread();
        let _phase=mod_api::__private::PhaseOwner::scope(mod_api::__private::ModPhase::World);
        let mut h=FakeHost::new();
        h.registries.resolve_items(["minecraft:leather_helmet"].into_iter()
            .map(|s|mod_api::Identifier::parse(s).unwrap())).unwrap();
        let mut a=crate::sawing::stack_of(&h,"minecraft:leather_helmet",1).unwrap();
        let undyed=Slot::read(&h,&Tag::String("minecraft:leather_helmet".into()));
        assert_eq!(undyed.key,Frequency::of(&h,Some(&a)));
        let dye=|value:i32|("minecraft:dyed_color".into(),Tag::Compound(Compound::from_iter([("rgb".into(),Tag::Int(value))])));
        a.apply_components(&Compound::from_iter([dye(0xA82244)])).unwrap();
        let mut b=a.clone();
        b.apply_components(&Compound::from_iter([("minecraft:custom_name".into(),Tag::String("renamed".into()))])).unwrap();
        assert_eq!(Frequency::of(&h,Some(&a)),Frequency::of(&h,Some(&b)));
        assert_ne!(Frequency::of(&h,Some(&a)),undyed.key);
        b.apply_components(&Compound::from_iter([dye(0x22AACC)])).unwrap();
        assert_ne!(Frequency::of(&h,Some(&a)),Frequency::of(&h,Some(&b)));
        let saved=Slot::new(&h,Some(&a));
        let back=Slot::read(&h,&saved.tag());
        assert_eq!(saved.key,back.key);
        assert_eq!(back.display(&h),Some(a));
    }

    #[test]
    fn schedule_powers_globally_while_receivers_remain_local_and_frequency_is_ordered(){
        let dye=|rgb|Frequency{item:"minecraft:leather_helmet".into(),dyed_rgb:Some(rgb)};
        let freq=[dye(0xA82244),Frequency::default()];
        let blocks=HashMap::from([
            (("minecraft:the_nether".into(),IVec3::X),Link{
                freq:freq.clone().map(|key|Slot{key,stack:None}),loaded:true,transmit:15,seen:12,..Default::default()
            }),
            (("minecraft:overworld".into(),IVec3::Y),Link{
                freq:[dye(5),Frequency::default()].map(|key|Slot{key,stack:None}),loaded:true,transmit:12,seen:12,..Default::default()
            }),
        ]);
        assert_eq!(schedule_sources(&blocks,&freq),[("minecraft:the_nether".into(),IVec3::X)]);
        assert_eq!(network_power(&blocks,"minecraft:overworld",(IVec3::X+IVec3::Y).as_dvec3()+0.5,&freq,12),0);
        assert_eq!(network_power(&blocks,"minecraft:the_nether",(IVec3::X+IVec3::Y).as_dvec3()+0.5,&freq,12),15);
        assert!(schedule_sources(&blocks,&[freq[1].clone(),freq[0].clone()]).is_empty());
    }
}
