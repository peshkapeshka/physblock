//! Create 6.0.10 (MIT): ToolboxHandler, ToolboxEquipPacket, ToolboxDisposeAllPacket,
//! ToolboxBlockEntity.tickPlayers/unequip, ToolboxInventory.takeFromCompartment,
//! ItemReturnInvWrapper. Servers validate all coordinates/identities and own the transfers.
use crate::cfg;
use super::*;
use mod_api::{AttachmentCodec, AttachmentType, BlockEntityRef, Compound, Holder, HostTransaction,
    ItemStack, MenuRef, MenuSlotBacking, PayloadCodec, Tag};

#[path = "toolbelt_ui.rs"]
pub(crate) mod ui;

pub(super) const SLOTS: usize = 9;
type Pos = [i32; 3];
type Bins = [Option<Link>; SLOTS];

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Link {
    pub dim: String,
    pub pos: Pos,
    pub id: u128,
    pub bin: u8,
}
impl Link {
    fn same_box(&self, b: &Self) -> bool {
        self.dim == b.dim && self.pos == b.pos && self.id == b.id
    }
    fn encode(&self) -> Tag {
        Tag::compound([("Dimension", Tag::String(self.dim.as_str().into())),
            ("Pos", Tag::IntArray(self.pos.to_vec())), ("UUID", stocklink::uuid_tag(self.id)),
            ("Slot", Tag::Int(self.bin.into()))])
    }
    fn decode(t: &Tag) -> Option<Self> {
        let Tag::String(dim) = t.get("Dimension")? else { return None };
        let Tag::IntArray(p) = t.get("Pos")? else { return None };
        let Tag::Int(bin) = t.get("Slot")? else { return None };
        let dim = dim.to_string_lossy();
        if mod_api::Identifier::parse(&dim).is_err() || !(0..8).contains(bin) { return None }
        Some(Self { dim, pos: p.as_slice().try_into().ok()?, id: stocklink::uuid_from(t.get("UUID"))?, bin: *bin as u8 })
    }
}

static SAVED: AttachmentType<Compound> = AttachmentType {
    namespace: "physblock", name: "toolbox_links", default: Compound::new,
    codec: Some(AttachmentCodec { encode: |c| Ok(c.clone()), decode: |c| Ok(c.clone()) }),
    // NeoForge's CreateToolboxData is lost on death. Only send it to its owner.
    copy_on_death: false, sync: false,
};
fn decode(c: &Compound) -> Bins {
    std::array::from_fn(|i| c.get(&i.to_string().as_str().into()).and_then(Link::decode))
}
fn encode(links: &Bins) -> Compound {
    links.iter().enumerate().filter_map(|(i, l)| Some((i.to_string().as_str().into(), l.as_ref()?.encode()))).collect()
}
fn owner(p: PlayerRef) -> Holder {
    // Horizon deliberately excludes players from resident Entity attachments.
    // Player state lives in a persistent UUID slot, even across entity-id changes.
    Holder::Player(p.uuid())
}
fn read(h: &mut dyn ServerHost, p: PlayerRef) -> Option<Bins> {
    SAVED.get_existing(h, owner(p)).ok().map(|v| v.as_ref().map(decode).unwrap_or_else(|| std::array::from_fn(|_| None)))
}
fn write(h: &mut dyn ServerHost, p: PlayerRef, links: &Bins) -> Result<(), ()> {
    let holder = owner(p);
    if links.iter().any(Option::is_some) { SAVED.set(h, holder, encode(links)).map_err(|_| ()) }
    else { SAVED.remove(h, holder).map(|_| ()).map_err(|_| ()) }
}

pub(super) const EQUIP: u8 = 0;
pub(super) const UNEQUIP: u8 = 1;
pub(super) const DETACH: u8 = 2;
pub(super) const DEPOSIT: u8 = 3;
pub(super) const NEARBY: u8 = 4;

#[derive(Clone, Copy, Debug, Eq, PartialEq, PayloadCodec)]
pub(super) struct Target { x:i32, y:i32, z:i32, hi:i64, lo:i64 }
impl Target {
    fn new(p:Pos,id:u128) -> Self { Self{x:p[0],y:p[1],z:p[2],hi:(id>>64) as i64,lo:id as i64} }
    fn pos(self) -> Pos { [self.x,self.y,self.z] }
    fn id(self) -> u128 { (u128::from(self.hi as u64)<<64) | u128::from(self.lo as u64) }
}

#[derive(Clone, Debug, Eq, PartialEq, PayloadCodec)]
pub(super) struct WireLink { dim:String, target:Target, bin:u8 }
impl From<&Link> for WireLink {
    fn from(l: &Link) -> Self { Self{dim:l.dim.clone(),target:Target::new(l.pos,l.id),bin:l.bin} }
}
impl From<WireLink> for Link {
    fn from(l: WireLink) -> Self { Self{dim:l.dim,pos:l.target.pos(),id:l.target.id(),bin:l.bin} }
}

#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub(super) struct Request { op:u8, hotbar:u8, target:Target, bin:u8 }
impl Request {
    fn new(op:u8, hotbar:usize, link:Option<&Link>, bin:u8) -> Self {
        let target=link.map_or_else(||Target::new([0;3],0),|l|Target::new(l.pos,l.id));
        Self{op,hotbar:hotbar as u8,target,bin}
    }
}
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub(super) struct Snapshot { links:Vec<Option<WireLink>>, nearby:Vec<WireLink> }
pub(super) static SEND: OnceLock<ToServer<Request>> = OnceLock::new();
static SYNC: OnceLock<ToClient<Snapshot>> = OnceLock::new();

// Separate from incoming radial packets: this intent is produced only by
// the server-validated button of the already open toolbox container.
#[derive(Clone, Debug)]
struct MenuDeposit {
    player: PlayerRef,
    level: LevelRef,
    box_ref: BlockEntityRef,
    target: Link,
    at: i64,
}
const MAX_MENU_DEPOSITS: usize = 128;
const MENU_DEPOSIT_TICKS: i64 = 2;
#[derive(Default)]
struct Runtime {
    boxes: HashMap<(String, [i32; 2]), HashSet<Pos>>,
    actions: HashMap<u128, Vec<Request>>,
    menu_deposits: Vec<MenuDeposit>,
    last: HashMap<u128, Snapshot>,
}
static SERVER: LazyLock<Mutex<Runtime>> = LazyLock::new(Default::default);
fn server() -> std::sync::MutexGuard<'static, Runtime> { SERVER.lock().unwrap_or_else(|e| e.into_inner()) }
fn chunk(p: Pos) -> [i32; 2] { [p[0].div_euclid(16), p[2].div_euclid(16)] }
pub(crate) fn advertise(dim: &str, p: Pos) {
    server().boxes.entry((dim.into(),chunk(p))).or_default().insert(p);
}
pub(crate) fn unload(dim: &str, c: Option<[i32; 2]>) {
    let mut s = server();
    s.boxes.retain(|(d, k), _| d != dim || c.is_some_and(|c| *k != c));
    s.menu_deposits.retain(|q| q.target.dim != dim || c.is_some_and(|c| chunk(q.target.pos) != c));
}
pub(crate) fn removed(dim: &str, p: Pos) {
    let mut s = server();
    if let Some(positions) = s.boxes.get_mut(&(dim.into(), chunk(p))) { positions.remove(&p); }
    s.menu_deposits.retain(|q| q.target.dim != dim || q.target.pos != p);
}
pub(crate) fn logout(id: u128) {
    let mut s = server();
    s.actions.remove(&id);
    s.menu_deposits.retain(|q| q.player.uuid()!=id);
    s.last.remove(&id);
}
pub(crate) fn clear() { *server() = Runtime::default(); ui::clear(); }

pub(crate) fn register(r: &mut dyn Registrar) {
    r.register_key_mapping(mod_api::KeyRegistration::new("toolbelt", "key.keyboard.left.alt")
        .label("create.keyinfo.toolbelt").context(mod_api::KeyConflictContext::InGame));
    let mut payloads = r.payload_handlers();
    let mut v = payloads.registrar("1");
    let _ = SEND.set(v.play_to_server_typed(PayloadId("physblock:toolbox_request".into()), |msg: Request, cx| {
        if msg.hotbar >= 9 || msg.bin >= 8 || msg.op > NEARBY { return Ok(()) }
        let id = cx.player().map_err(|e| format!("{e:?}"))?.uuid();
        let mut s = server();
        if s.actions.len() < 1024 || s.actions.contains_key(&id) {
            let queue = s.actions.entry(id).or_default();
            if queue.len() < 12 { queue.push(msg); }
        }
        Ok(())
    }));
    let _ = SYNC.set(v.play_to_client_typed(PayloadId("physblock:toolbox_snapshot".into()), |msg: Snapshot, _| {
        ui::receive(msg);
        Ok(())
    }));
}

/// `CEquipment.toolboxRange`.
pub(super) fn range() -> f64 {
    cfg::TOOLBOX_RANGE.get() as f64
}

fn dist(at: [f64; 3], pos: Pos) -> f64 {
    let [x,y,z] = at;
    // Ящик на теле — там, где тело (клиент знает его позу сам).
    if plot::in_area(pos[0],pos[2]) {
        let p = IVec3::from_array(pos);
        let c = crate::plot::plot_to_world((p.as_dvec3()+0.5).to_array()).map_or_else(|| crate::client::seen_center(p), |(_,w)| w);
        return (x-c.x).powi(2)+(y-c.y+0.5).powi(2)+(z-c.z).powi(2);
    }
    let [px,py,pz] = pos.map(f64::from);
    (x - px - 0.5).powi(2) + (y - py).powi(2) + (z - pz - 0.5).powi(2)
}
fn level(h: &dyn Host, p: PlayerRef) -> Option<(LevelRef, String, [f64; 3])> {
    let l = p.level(h)?;
    Some((l, l.dimension().id(h)?, p.entity().position(h)?))
}
fn valid_box(h: &dyn Host, l: LevelRef, pos: Pos) -> Option<(BlockEntityRef, Compound, u128)> {
    if !l.is_loaded(h, pos) { return None }
    let state = transport::state_at(h, l, IVec3::from_array(pos));
    toolbox::color(kinetics::block_of(&state))?;
    let be = h.block_entity(l,pos)?;
    let nbt = be.data(h)?;
    let id = stocklink::uuid_from(nbt.get(&toolbox::U.into()))?;
    Some((be, nbt, id))
}

fn nearest(h: &dyn Host, l: LevelRef, dim: &str, at: [f64; 3]) -> Vec<Link> {
    let near = [(at[0] - range()).floor() as i32, (at[2] - range()).floor() as i32];
    let far = [(at[0] + range()).floor() as i32, (at[2] + range()).floor() as i32];
    let mut list: Vec<_> = {
        let cache = server();
        (near[0].div_euclid(16)..=far[0].div_euclid(16)).flat_map(|x|
            (near[1].div_euclid(16)..=far[1].div_euclid(16)).map(move |z| [x,z]))
            .filter_map(|c| cache.boxes.get(&(dim.into(), c)))
            .chain(cache.boxes.iter().filter(|((d,c),_)| d==dim && plot::chunk_in_area(c[0],c[1])).map(|(_,b)| b)).flatten()
            .filter_map(|&pos| { let d = dist(at,pos); (d < range()*range()).then_some((d,pos)) }).collect()
    };
    list.sort_by(|a,b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    list.into_iter().filter_map(|(_,pos)| {
        let (_,_,id) = valid_box(h,l,pos)?;
        Some(Link { dim: dim.into(), pos, id, bin: 0 })
    }).take(8).collect()
}
fn sync(h: &mut dyn ServerHost, p: PlayerRef, uuid: u128, links: &Bins, nearby: Vec<Link>, force: bool) {
    let msg = Snapshot { links: links.iter().map(|l|l.as_ref().map(WireLink::from)).collect(), nearby: nearby.iter().map(WireLink::from).collect() };
    if !force && server().last.get(&uuid) == Some(&msg) { return }
    if let Some(tx) = SYNC.get() {
        if tx.send(h, p, &msg).is_ok() {
            server().last.insert(uuid,msg);
        }
    }
}
fn slots(h: &dyn Host, be: BlockEntityRef) -> Option<Vec<Option<ItemStack>>> {
    (0..32).map(|i| be.item_slot(h,i).ok()).collect()
}
fn player_slots(h: &dyn Host, p: PlayerRef) -> Option<Vec<Option<ItemStack>>> {
    let mut inv = vec![None;36];
    for (i,s) in p.inventory_slots(h)? { if i < 36 { inv[i as usize] = Some(s); } }
    Some(inv)
}
fn filter(h: &dyn Host, n: &Compound, b: &[Option<ItemStack>], bin: usize) -> Option<ItemStack> {
    toolbox::ghost(h,n,bin).or_else(|| b[4*bin..4*bin+4].iter().flatten().next().cloned())
}
fn apply_box(h: &mut dyn ServerHost, tx: &mod_api::Transaction, be: BlockEntityRef, before: &[Option<ItemStack>], after: &[Option<ItemStack>]) -> Result<(), ()> {
    for (i,(old,new)) in before.iter().zip(after).enumerate() {
        if old != new && be.set_item_slot(h,tx,i as u32,new.clone()) != Ok(true) { return Err(()) }
    }
    Ok(())
}
fn apply_player(h: &mut dyn ServerHost, p: PlayerRef, before: &[Option<ItemStack>], after: &[Option<ItemStack>]) -> Result<(), ()> {
    // Inventory is journaled, but the engine can eagerly end active item use
    // when its slot is replaced. Process the selected slot after all others.
    let selected = p.selected_slot(h);
    for selected_pass in [false, true] {
        for (i,(old,new)) in before.iter().zip(after).enumerate() {
            if (Some(i) == selected) == selected_pass && old != new {
                p.set_inventory_slot(h,i as u32,new.clone()).map_err(|_| ())?;
            }
        }
    }
    Ok(())
}
/// Restock from the tail; matching tools can share a compartment but their individual damage,
/// names and other components are never overwritten or merged into a different stack.
fn take(src: &mut [Option<ItemStack>], wanted: u32, current: &Option<ItemStack>) -> Option<ItemStack> {
    let mut out = current.clone();
    let mut left = wanted;
    for slot in src.iter_mut().rev() {
        let Some(st) = slot.as_ref() else { continue };
        if out.as_ref().is_some_and(|o| !o.is_stackable_with(st)) { continue }
        let n = left.min(st.count());
        if n == 0 { break }
        let old = out.as_ref().map_or(0,ItemStack::count);
        let mut item = st.clone();
        item.set_count(old+n).ok()?;
        out = Some(item);
        let st = slot.take()?;
        *slot = st.shrink(n);
        left -= n;
    }
    out
}
fn give_bin(h: &dyn Host, filter: &ItemStack, slots: &mut [Option<ItemStack>], offered: &ItemStack) -> u32 {
    if !toolbox::accepted(h,offered) || !toolbox::share(h,filter,offered) { return offered.count() }
    let mut left = offered.count();
    // NeoForge ToolboxInventory.distributeToCompartment works from the last slot.
    // Existing partial stacks first, then empty slots. settle compacts on commit.
    for has_item in [true,false] {
        for s in slots.iter_mut().rev() {
            if s.is_some() != has_item || s.as_ref().is_some_and(|old| !old.is_stackable_with(offered)) { continue }
            let old = s.as_ref().map_or(0,ItemStack::count);
            let n = left.min(toolbox::max_of(h,offered).saturating_sub(old));
            if n > 0 {
                let mut st = offered.clone();
                if st.set_count(old+n).is_ok() { *s = Some(st); left -= n; }
            }
        }
    }
    left
}
fn non_hotbar(h: &dyn Host, inv: &mut [Option<ItemStack>], offered: &ItemStack) -> u32 {
    let mut left = offered.count();
    for has_item in [true,false] {
        for s in &mut inv[9..36] {
            if s.is_some() != has_item || s.as_ref().is_some_and(|st| !st.is_stackable_with(offered)) { continue }
            let old = s.as_ref().map_or(0,ItemStack::count);
            let n = left.min(toolbox::max_of(h,offered).saturating_sub(old));
            if n > 0 {
                let mut st = offered.clone();
                if st.set_count(old+n).is_ok() { *s = Some(st); left -= n; }
            }
        }
    }
    left
}
fn compact(h: &dyn Host,b: &mut [Option<ItemStack>]) {
    for bin in b.chunks_exact_mut(4) { toolbox::settle(bin,|s| toolbox::max_of(h,s)); }
}
fn writable(h: &dyn Host, p: PlayerRef) -> bool {
    p.is_spectator(h) == Some(false) && p.is_fake(h) != Some(true)
}
fn detach(h: &mut dyn ServerHost, p: PlayerRef, links: &mut Bins, hotbar: usize, keep: bool) -> Result<(), ()> {
    let Some(link) = links[hotbar].as_ref() else { return Ok(()) };
    let linked = (!keep).then(|| {
        let (l,d,at) = level(h,p)?;
        if d != link.dim || dist(at,link.pos) >= range()*range() { return None }
        let (be,nbt,id) = valid_box(h,l,link.pos)?;
        (id == link.id).then_some((be,nbt))
    }).flatten();
    let mut out = links.clone();
    out[hotbar] = None;
    h.transaction(|h,tx| {
        // Resolve and journal the binding before any stock or held-slot writes.
        write(h,p,&out)?;
        if let Some((be,ref nbt)) = linked {
            let inv = player_slots(h,p).ok_or(())?;
            if let Some(s) = &inv[hotbar] {
                let old = slots(h,be).ok_or(())?;
                let bin = usize::from(link.bin);
                if let Some(f) = filter(h,nbt,&old,bin) {
                    let mut new = old.clone(); let mut stack = s.clone();
                    // BeltConnector's working selection, if supplied by another port, is not returned.
                    if stack.item().id(h) == "create:belt_connector" {
                        package::set_component(&mut stack,"create:belt_first_shaft",None);
                    }
                    let left = give_bin(h,&f,&mut new[4*bin..4*bin+4],&stack);
                    if left < s.count() {
                        compact(h,&mut new);
                        apply_box(h,tx,be,&old,&new)?;
                        p.set_inventory_slot(h,hotbar as u32,stack.shrink(s.count()-left)).map_err(|_| ())?;
                    }
                }
            }
        }
        Ok::<_,()>(())
    })?;
    *links = out;
    Ok(())
}
fn transaction_links<H: ServerHost + ?Sized>(
    h: &mut H,
    links: &mut Bins,
    op: impl FnOnce(&mut H, &mod_api::Transaction, &mut Bins) -> Result<(), ()>,
) -> Result<(), ()> {
    let mut staged = links.clone();
    h.transaction(|h, tx| op(h, tx, &mut staged))?;
    *links = staged;
    Ok(())
}
fn equip(h: &mut dyn ServerHost,p: PlayerRef,links: &mut Bins,hotbar: usize,target: Link,be: BlockEntityRef,nbt: &Compound) -> Result<(),()> {
    let bin = usize::from(target.bin);
    let incoming = slots(h,be).ok_or(())?;
    let reference = filter(h,nbt,&incoming,bin).ok_or(())?;
    if incoming[4*bin..4*bin+4].iter().all(Option::is_none) { return Err(()) }
    // An identical equip should not return and re-fetch a tool.
    if links[hotbar].as_ref() == Some(&target) { return Ok(()) }
    transaction_links(h, links, |h, tx, next| {
        // Inner detaches may return tools to different boxes. Their snapshots
        // and the binding live under the same outer savepoint as replacement.
        detach(h,p,next,hotbar,false)?;
        if let Some(other) = next.iter().position(|l| l.as_ref() == Some(&target)) {
            detach(h,p,next,other,false)?;
        }
        next[hotbar] = Some(target);
        let old = slots(h,be).ok_or(())?;
        let before = player_slots(h,p).ok_or(())?;
        let mut b = old.clone();
        let mut i = before.clone();
        if let Some(s) = before[hotbar].as_ref().filter(|s| !toolbox::share(h,s,&reference)) {
            let allowed = std::array::from_fn(|i| filter(h,nbt,&old,i).is_some_and(|f|toolbox::accepted(h,s)&&toolbox::share(h,&f,s)));
            let n = toolbox::put(h,&mut b,s,&allowed);
            let left = s.clone().shrink(s.count()-n).map(|s| non_hotbar(h,&mut i,&s)).unwrap_or(0);
            if left != 0 { return Err(()) }
            i[hotbar] = None;
        }
        compact(h,&mut b);
        write(h,p,next)?;
        apply_box(h,tx,be,&old,&b)?;
        apply_player(h,p,&before,&i)
    })
}
fn matching_box(links: &mut Bins, target: &Link) {
    for l in links.iter_mut() { if l.as_ref().is_some_and(|l| l.same_box(target)) { *l = None; } }
}
fn deposit(h: &mut dyn ServerHost,p: PlayerRef, links: &mut Bins,target: &Link,be: BlockEntityRef,nbt: &Compound) -> Result<(),()> {
    let mut out = links.clone();
    matching_box(&mut out,target);
    h.transaction(|h,tx| {
        let old = slots(h,be).ok_or(())?;
        let before = player_slots(h,p).ok_or(())?;
        let mut b = old.clone();
        let mut i = before.clone();
        for s in &mut i {
            let Some(current) = s.as_ref().filter(|s| toolbox::accepted(h,s)) else { continue };
            let allowed = std::array::from_fn(|i| filter(h,nbt,&old,i).is_some_and(|f| toolbox::share(h,&f,current)));
            let n = toolbox::put(h,&mut b,current,&allowed);
            *s = current.clone().shrink(current.count()-n);
        }
        compact(h,&mut b);
        if out != *links { write(h,p,&out)?; }
        apply_box(h,tx,be,&old,&b)?;
        apply_player(h,p,&before,&i)
    }).map_err(|_| ())?;
    *links = out;
    Ok(())
}

fn restock(h: &mut dyn ServerHost,p: PlayerRef,links: &mut Bins,hotbar: usize,l: LevelRef,dim: &str,at: [f64;3]) {
    let Some(link) = links[hotbar].as_ref() else { return };
    if link.dim != dim || !l.is_loaded(h,link.pos) { return }
    // Only inspect boxes within reach on most ticks. Broken/replaced loaded boxes also
    // invalidate old links when outside reach, matching ToolboxHandler's validation pass.
    let in_range = dist(at, link.pos) < range() * range();
    if !in_range && p.entity().tick_count(h).is_some_and(|n| n%20 != 0) { return }
    let Some((be,nbt,_)) = valid_box(h,l,link.pos).filter(|x| x.2 == link.id) else {
        let _ = detach(h,p,links,hotbar,true);
        return;
    };
    let Some(old) = slots(h,be) else { return };
    let bin = usize::from(link.bin);
    let Some(reference) = filter(h,&nbt,&old,bin) else { let _=detach(h,p,links,hotbar,true); return };
    if !in_range { return }
    let Some(inv) = player_slots(h,p) else { return };
    let current = &inv[hotbar];
    if current.as_ref().is_some_and(|s| !toolbox::share(h,s,&reference)) {
        let _=detach(h,p,links,hotbar,true);
        return;
    }
    let count = current.as_ref().map_or(0,ItemStack::count);
    let goal = toolbox::max_of(h,&reference).div_ceil(2);
    let mut b = old.clone();
    let slots = &mut b[bin*4..bin*4+4];
    let new = if count < goal { take(slots, goal-count, current) }
    else if let Some(s) = current.as_ref().filter(|_| count > goal) {
        let mut offered = s.clone();
        if offered.set_count(count-goal).is_err() { return }
        let n = give_bin(h,&reference,slots,&offered);
        s.clone().shrink(offered.count()-n)
    } else { return };
    if &new == current { return }
    if be.viewers(h).is_some_and(|v| v.contains(&p)) {
        let _=detach(h,p,links,hotbar,count>goal);
        return;
    }
    compact(h,&mut b);
    let _=h.transaction(|h,tx| {
        apply_box(h,tx,be,&old,&b)?;
        p.set_inventory_slot(h,hotbar as u32,new).map_err(|_| ())
    });
}

pub(crate) fn tick(h: &mut dyn ServerHost,p: PlayerRef) {
    let id = p.uuid();
    let actions = server().actions.remove(&id).unwrap_or_default();
    let Some((l,dim,at)) = level(h,p) else { return };
    if !writable(h,p) { return }
    let Some(mut links) = read(h,p) else { return };
    let force = !actions.is_empty();
    let old_links=links.clone();
    for m in actions {
        let hotbar = usize::from(m.hotbar);
        if m.op == NEARBY { continue }
        if m.op != DEPOSIT && p.selected_slot(h) != Some(hotbar) { continue }
        if matches!(m.op, UNEQUIP|DETACH) {
            if !links[hotbar].as_ref().is_some_and(|link|link.id==m.target.id()&&link.pos==m.target.pos()) { continue; }
            let _=detach(h,p,&mut links,hotbar,m.op==DETACH);
            continue;
        }
        if dist(at,m.target.pos()) >= range()*range() { continue }
        let Some((be,nbt,uid)) = valid_box(h,l,m.target.pos()).filter(|x| x.2==m.target.id()) else { continue };
        let target = Link { dim: dim.clone(), pos: m.target.pos(), id: uid, bin: m.bin };
        if m.op == EQUIP { let _=equip(h,p,&mut links,hotbar,target,be,&nbt); }
        else if m.op == DEPOSIT { let _=deposit(h,p,&mut links,&target,be,&nbt); }
    }
    for slot in 0..SLOTS { restock(h,p,&mut links,slot,l,&dim,at); }
    if force || links!=old_links || p.entity().tick_count(h).is_none_or(|n| n%10==0) || !server().last.contains_key(&id) {
        let boxes = nearest(h,l,&dim,at);
        sync(h,p,id,&links,boxes,force);
    }
}
pub(crate) fn forget_box_links(h: &mut dyn ServerHost, l: LevelRef, pos: Pos) {
    let Some((_,_,uid))=valid_box(h,l,pos) else { return };
    let Some(dim)=l.dimension().id(h) else { return };
    let target=Link{dim,pos,id:uid,bin:0};
    for p in l.online_players(h).unwrap_or_default() {
        let Some(mut links)=read(h,p) else { continue };
        for i in 0..SLOTS { if links[i].as_ref().is_some_and(|link|link.same_box(&target)) {
            let _=detach(h,p,&mut links,i,false);
        }}
    }
}

pub(crate) fn queue_menu_deposit(
    h: &dyn ServerHost,
    p: PlayerRef,
    context: &mod_api::item::menu::MenuButtonContext,
    nbt: &Compound,
) {
    if context.id != 1 || p.uuid() != context.player
        || u32::try_from(context.player_entity_id) != Ok(p.entity().id())
        || !writable(h,p)
    {
        return;
    }
    let Some((l,dim,at)) = level(h,p) else { return };
    let pos = context.pos;
    if dist(at,pos) >= range()*range() || !l.is_loaded(h,pos) {
        return;
    }
    let Some(nonce)=stocklink::uuid_from(nbt.get(&toolbox::U.into())) else { return };
    // The ordinary MenuButton route temporarily lends out this BE. Identity
    // still resolves through the retained generation (contents are not read).
    let Some(box_ref)=h.block_entity_identity(l,pos) else { return };
    let Some(at)=l.game_time(h) else { return };
    let target=Link { dim,pos,id:nonce,bin:0 };
    enqueue_menu(&mut server().menu_deposits, MenuDeposit{ player:p,level:l,box_ref,target,at });
}
fn enqueue_menu(pending:&mut Vec<MenuDeposit>, deposit:MenuDeposit) {
    if let Some(i)=pending.iter().position(|q| q.player.uuid()==deposit.player.uuid()) {
        pending.remove(i);
    } else if pending.len()>=MAX_MENU_DEPOSITS {
        return;
    }
    // Across distinct owners process in click order, not hash iteration order.
    pending.push(deposit);
}
fn take_menu(pending:&mut Vec<MenuDeposit>, l:LevelRef, dim:&str, now:i64) -> Vec<MenuDeposit> {
    let mut jobs=Vec::new();
    pending.retain(|q| {
        if q.target.dim != dim { return true }
        if q.level==l && (q.at..=q.at.saturating_add(MENU_DEPOSIT_TICKS)).contains(&now) {
            jobs.push(q.clone());
        }
        false // consumed or expired; no replay on another level incarnation
    });
    jobs
}

fn is_current_toolbox_menu(h:&dyn Host, menu:MenuRef, l:LevelRef, at:Pos) -> bool {
    menu.kind(h).is_some_and(|k| k.as_deref()==Some("create:toolbox"))
        && matches!(menu.slot_backing(h,0),
            Some(MenuSlotBacking::BlockEntity{level,pos,..}) if level==l && pos==at)
}
pub(crate) fn menu_deposits(h:&mut dyn ServerHost,l:LevelRef) {
    if server().menu_deposits.is_empty() { return }
    let Some(dim)=l.dimension().id(h) else { return };
    let Some(now)=l.game_time(h) else { return };
    let jobs=take_menu(&mut server().menu_deposits,l,&dim,now);
    for q in jobs {
        let Some(p)=h.player(q.player.uuid()).filter(|p| *p==q.player && writable(h,*p)) else { continue };
        let Some((pl,d,at))=level(h,p) else { continue };
        let pos=q.target.pos;
        if pl!=l || d!=dim || dist(at,pos)>=range()*range() {
            continue;
        }
        // Recheck the current, live menu outside the acting-player turn and
        // after the callback returned the entity to the world. A closed
        // menu or a different position/entity generation is never serviced.
        if !p.container_menu(h).is_some_and(|m| is_current_toolbox_menu(h,m,l,pos)) {
            continue;
        }
        let Some((be,nbt,_))=valid_box(h,l,pos).filter(|it| it.0==q.box_ref && it.2==q.target.id) else { continue };
        let Some(mut links)=read(h,p) else { continue };
        if deposit(h,p,&mut links,&q.target,be,&nbt).is_ok() {
            let nearby=nearest(h,l,&dim,at);
            sync(h,p,p.uuid(),&links,nearby,true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn owner_storage_uses_player_uuid_not_the_window_entity() {
        let mut h = mod_api::testing::FakeHost::new();
        let uuid = 0xfedcba9876543210_u128;
        h.join(uuid, 22);
        h.join(uuid + 1, 23);
        let handle = |h: &dyn Host, id| h.player(id).unwrap();
        let first = handle(&h, uuid);
        assert_eq!(owner(first), Holder::Player(uuid));
        assert_ne!(owner(first), owner(handle(&h, uuid + 1)));
        assert_eq!(read(&mut h, first), Some(std::array::from_fn(|_| None)));
        h.players.get_mut(uuid).unwrap().entity = 25;
        let replacement = handle(&h, uuid);
        assert_ne!(first.entity(), replacement.entity());
        assert_eq!(owner(first), owner(replacement));
    }

    #[test]
    fn persist_sparse_slots_and_separate_replacement_identity() {
        let link = Link{dim:"minecraft:overworld".into(),pos:[-35,69,12],id:5,bin:7};
        let mut data: Bins = std::array::from_fn(|_|None);
        data[8]=Some(link.clone()); data[2]=Some(Link{bin:3,..link.clone()});
        assert_eq!(decode(&encode(&data)),data);
        matching_box(&mut data,&Link{id:6,..link.clone()});
        assert_eq!(data[8],Some(link.clone()));
        matching_box(&mut data,&Link{dim:"minecraft:the_nether".into(),..link.clone()});
        assert_eq!(data[8],Some(link.clone()));
        matching_box(&mut data,&link);
        assert!(data.iter().all(Option::is_none));
        assert!(Link::decode(&Link{bin:8,..link}.encode()).is_none());
    }

    #[test]
    fn late_equip_refusal_restores_nested_stores_and_link_view() {
        use mod_api::testing::{FakeContainer, FakeHost};
        let mut h = FakeHost::new();
        let uuid = 44;
        h.join(uuid, 17);
        h.registries.resolve_items([mod_api::Identifier::parse("minecraft:stone").unwrap()]).unwrap();
        let item = crate::sawing::stack_of(&h, "minecraft:stone", 1).unwrap();
        let p = (&h as &dyn Host).player(uuid).unwrap();
        let pos = [2, 65, 3];
        let mut links: Bins = std::array::from_fn(|_| None);
        links[0] = Some(Link { dim:"minecraft:overworld".into(),pos,id:9,bin:0 });
        write(&mut h, p, &links).unwrap();
        h.level.block_entity(pos).items = Some(FakeContainer::new(32));
        h.players.get_mut(uuid).unwrap().slots.insert(0, item.clone());
        let before = links.clone();
        let result = transaction_links(&mut h, &mut links, |h, _, next| {
            h.transaction(|h, _| {
                // Emulate a successful independent detach under this savepoint.
                h.players.get_mut(uuid).unwrap().slots.remove(&0);
                h.level.block_entity(pos).items.as_mut().unwrap().slots[0] = Some(item.clone());
                next[0] = None;
                write(h, p, next)
            })?;
            Err(()) // e.g. replacement cannot return the previous selected item
        });
        assert_eq!(result, Err(()));
        assert_eq!(links, before);
        assert_eq!(read(&mut h, p), Some(before));
        assert_eq!(h.players.get(uuid).unwrap().slots.get(&0), Some(&item));
        assert!(h.level.block_entity_at(pos).unwrap().items.as_ref().unwrap().slots[0].is_none());
    }

    #[test]
    fn menu_queue_bounds_keeps_order_expires_and_consumes_once() {
        use mod_api::testing::{FakeHost, FakeLevel};
        let mut h=FakeHost::new();
        let level=h.level.level();
        let other=FakeLevel::new("minecraft:the_nether").level();
        let pos=[0,64,0];
        let job=|h:&mut FakeHost, id:u128, at:i64| {
            h.join(id, id as u32);
            let p=(&*h as &dyn Host).player(id).unwrap();
            let target=Link{dim:"minecraft:overworld".into(),pos,id:71,bin:0};
            let box_ref=mod_api::__private::game::block_entity_ref(level,pos,1);
            MenuDeposit{player:p,level,box_ref,target,at}
        };
        let mut pending=Vec::new();
        enqueue_menu(&mut pending,job(&mut h,1,10));
        enqueue_menu(&mut pending,job(&mut h,2,10));
        enqueue_menu(&mut pending,job(&mut h,1,11));
        assert!(take_menu(&mut pending,other,"minecraft:the_nether",11).is_empty());
        assert_eq!(take_menu(&mut pending,level,"minecraft:overworld",11)
            .iter().map(|j|j.player.uuid()).collect::<Vec<_>>(),vec![2,1]);
        assert!(take_menu(&mut pending,level,"minecraft:overworld",11).is_empty());
        for id in 1..=MAX_MENU_DEPOSITS as u128 + 1 {
            enqueue_menu(&mut pending,job(&mut h,id,20));
        }
        assert_eq!(pending.len(),MAX_MENU_DEPOSITS);
        assert_eq!(pending.last().unwrap().player.uuid(),MAX_MENU_DEPOSITS as u128);
        assert!(take_menu(&mut pending,level,"minecraft:overworld",23).is_empty());
        assert!(pending.is_empty());
    }

    #[test]
    fn signed_chunk_lookup_and_strict_range() {
        assert_eq!(chunk([-35,31,-16]),[-3,-1]);
        assert_eq!(dist([0.5,3.,0.5],[0,3,0]),0.);
        assert_eq!(dist([10.5,3.,0.5],[0,3,0]),range()*range());
    }
}
