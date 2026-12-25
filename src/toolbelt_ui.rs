//! Create 6.0.10 (MIT): AllKeys.TOOLBELT, ToolboxHandlerClient (radial / pick
//! / HUD), RadialToolboxMenu, AllGuiTextures, AllIcons. Sprites remain in Create.jar.
use super::*;
use std::cell::Cell;
use mod_api::{DrawContext, InteractionKeyMappingTriggeredEvent, ScreenView};

const MOD: &str = "physblock";
const KEY: &str = "toolbelt";
const UNEQUIP_SLOT: i32 = -5;
const DEPOSIT_SLOT: i32 = -7;
const NONE: i32 = -1;
const WIDGETS: &str = "create:gui/widgets";
const ICONS: &str = "create:gui/icons";
const TOOLBOX_ICON: [f32; 2] = [176.,48.];
const FLIP: [f32;2] = [128.,64.];
const REFRESH: [f32;2] = [48.,16.];
const DISABLE: [f32;2] = [128.,160.];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum State { Boxes, Items, Unequip, Detach }
#[derive(Clone)]
struct Radial {
    state: State,
    selected: Option<Link>,
    boxes: Vec<Link>,
    value: i32,
    scroll: Option<i32>,
    previous: i32,
    age: u32,
    closing: bool,
}
#[derive(Default)]
struct Ui {
    view: Option<Radial>,
    links: Vec<Option<Link>>,
    nearby: Vec<Link>,
    queue: Vec<Request>,
    physical: Option<String>,
    key_held: bool,
    opening: u8,
    cooldown: u8,
}
static UI: LazyLock<Mutex<Ui>> = LazyLock::new(Default::default);
fn ui() -> std::sync::MutexGuard<'static, Ui> { UI.lock().unwrap_or_else(|e| e.into_inner()) }
pub(crate) fn clear() { *ui()=Ui::default(); }
pub(super) fn receive(m: Snapshot) {
    if m.links.len()!=SLOTS || m.nearby.len()>8 { return }
    let mut u=ui();
    u.links=m.links.into_iter().map(|l|l.map(Link::from)).collect();
    u.nearby=m.nearby.into_iter().map(Link::from).collect();
}
fn local(h:&dyn ClientHost) -> Option<(PlayerRef,LevelRef,String,[f64;3],usize)> {
    let p=h.local_player()?;
    if p.is_spectator(h)==Some(true) { return None }
    let (l,d,at)=level(h,p)?;
    Some((p,l,d,at,p.selected_slot(h)?.min(SLOTS-1)))
}
fn within(b:&Link,d:&str,at:[f64;3]) -> bool { b.dim==d && dist(at,b.pos)<super::range()*super::range() }
fn available(h:&dyn ClientHost,l:LevelRef,b:&Link) -> Option<(String,Compound)> {
    // A loaded-client BE read already establishes its chunk is present. Do
    // not require the server-oriented Level::is_loaded query on this side.
    let state=transport::state_at(h,l,IVec3::from_array(b.pos));
    let id=kinetics::block_of(&state);
    toolbox::color(id)?;
    let nbt=h.block_entity(l,b.pos)?.data(h)?;
    (stocklink::uuid_from(nbt.get(&toolbox::U.into()))?==b.id).then(||(id.into(),nbt))
}
fn data(h:&dyn ClientHost,l:LevelRef,b:&Link,i:usize) -> Option<(ItemStack,u32)> {
    let (_,nbt)=available(h,l,b)?;
    let item=toolbox::ghost(h,&nbt,i)?;
    let count=match nbt.get(&toolbox::COUNT.into()) { Some(Tag::IntArray(v))=>v.get(i).copied().unwrap_or(0).max(0) as u32,_=>0 };
    Some((item,count))
}
// Java UUID.compareTo, used by ToolboxHandlerClient.onKeyInput, orders the two
// signed long halves separately. The nearest-eight set remains distance based.
fn radial_uuid_order(uuid: u128) -> (i64, i64) {
    ((uuid >> 64) as i64, uuid as i64)
}

fn open(h:&mut dyn ClientHost) -> bool {
    let Some((_,l,d,at,slot))=local(h) else { return false };
    let (mut boxes, equipped)={let u=ui();(u.nearby.clone(),u.links.get(slot).cloned().flatten())};
    boxes.retain(|b|within(b,&d,at) && available(h,l,b).is_some());
    boxes.sort_by_key(|b|radial_uuid_order(b.id));
    let (state,selected,previous)=if let Some(b)=equipped {
        let prev=i32::from(b.bin);
        if within(&b,&d,at) && available(h,l,&b).is_some() { (State::Unequip,Some(b),prev) }
        else { (State::Detach,Some(b),0) }
    } else if boxes.len()==1 { (State::Items,boxes.first().cloned(),0) }
    else if boxes.is_empty() { return false } else { (State::Boxes,None,0) };
    if !h.mod_screen_open(MOD) { return false }
    let mut u=ui();
    u.view=Some(Radial{state,selected,boxes,value:NONE,scroll:None,previous,age:0,closing:false});
    true
}
pub(crate) fn tick(h:&mut dyn ClientHost) {
    let requests=std::mem::take(&mut ui().queue);
    if let Some(tx)=SEND.get() { for m in requests { let _=tx.send(h,&m); } }
    if h.mod_screen()==Some(MOD) && ui().view.is_some() {
        let release=ui().physical.as_ref().is_some_and(|k| !h.is_key_down(k)) && h.window_focused();
        let close={
            let mut u=ui(); let r=u.view.as_mut().unwrap();
            r.age=r.age.saturating_add(1);
            r.closing || (release && r.age>1)
        };
        if close { commit(h); h.mod_screen_close(MOD); }
        return;
    }
    if ui().view.is_some() { ui().view=None; }
    if !h.playing() || local(h).is_none() { let mut u=ui(); u.opening=0; u.key_held=false; return }
    let key=h.mod_key(MOD,KEY);
    let raw=key.as_ref().is_some_and(|(k,mods)| h.is_key_down(k)
        && physical_modifiers(k,h.modifiers().bits,mods.bits));
    let down=h.is_down(MOD,KEY)||raw;
    let fresh={
        let mut u=ui();
        let old=u.key_held;
        u.key_held=down;
        if !down { u.cooldown=u.cooldown.saturating_sub(1); }
        down && !old
    };
    // Raw fallback for a modifier bound as the primary key (Left Alt in
    // Create). The physical key press itself may set the Alt modifier bit.
    if (h.consume_click(MOD,KEY) || fresh) && ui().cooldown==0 {
        let key=key.map(|v|v.0);
        if key.is_none() { return }
        if open(h) { ui().physical=key; return }
        if let (Some(tx),Some((_,_,_,_,i)))=(SEND.get(),local(h)) {
            let _=tx.send(h,&Request::new(NEARBY,i,None,0));
            let mut u=ui(); u.opening=12; u.physical=key;
        }
    }
    let pending={let mut u=ui(); let old=u.opening;u.opening=old.saturating_sub(1);old>0};
    if pending && down && open(h) { ui().opening=0; }
}
fn physical_modifiers(key:&str, active:u32, required:u32) -> bool {
    let primary=match key {
        "key.keyboard.left.shift"|"key.keyboard.right.shift"=>1,
        "key.keyboard.left.control"|"key.keyboard.right.control"=>2,
        "key.keyboard.left.alt"|"key.keyboard.right.alt"=>4,
        "key.keyboard.left.win"|"key.keyboard.right.win"=>8,
        _=>0,
    };
    active & 15 & !primary == required & 15 & !primary
}
fn choice(x:f32,y:f32, state:State) -> i32 {
    if state==State::Detach {
        return if x>-20.&&x<20.&&y>-80.&&y< -20. { UNEQUIP_SLOT } else { NONE };
    }
    if (60. ..100.).contains(&x)&&(-20. ..20.).contains(&y) { return DEPOSIT_SLOT }
    let d=x*x+y*y;
    if state==State::Unequip && d<=150. { return UNEQUIP_SLOT }
    if d<=25.||d>=10000. { return NONE }
    ((y.atan2(x).to_degrees()+157.5).rem_euclid(360.).floor() as i32)/45
}
fn active(h:&dyn ClientHost) -> bool { h.mod_screen()==Some(MOD)&&ui().view.is_some() }
pub(crate) fn override_bg(h:&dyn ClientHost) -> bool { active(h) }
pub(crate) fn has_view() -> bool { ui().view.is_some() }
fn selected(r:&Radial, e:&ScreenView<'_>) -> i32 {
    let [x,y,w,h]=e.rect;
    let [mx,my]=e.mouse;
    let (dx,dy)=(mx-x-w/2.,my-y-h/2.);
    if dx*dx+dy*dy<=150. { r.scroll.unwrap_or_else(||choice(dx,dy,r.state)) } else { choice(dx,dy,r.state) }
}
fn usable(h:&dyn ClientHost,l:LevelRef,r:&Radial,i:usize) -> bool {
    match r.state {
        State::Boxes=>i<r.boxes.len(),
        State::Items|State::Unequip=>r.selected.as_ref().and_then(|b|data(h,l,b,i)).is_some_and(|(_,n)|n>0),
        State::Detach=>false
    }
}
fn push(m: Request) { ui().queue.push(m); }
fn commit(h:&dyn ClientHost) {
    let Some(r)=ui().view.take() else { return };
    let Some((_,l,_,_,hotbar))=local(h) else { return };
    let i=r.value;
    if i==DEPOSIT_SLOT {
        if r.state==State::Boxes { for b in &r.boxes { push(Request::new(DEPOSIT,hotbar,Some(b),0)); } }
        else if let Some(b)=r.selected.as_ref() { push(Request::new(DEPOSIT,hotbar,Some(b),0)); }
    } else if i==UNEQUIP_SLOT {
        if r.state==State::Detach { push(Request::new(DETACH,hotbar,r.selected.as_ref(),0)); }
        if r.state==State::Unequip { push(Request::new(UNEQUIP,hotbar,r.selected.as_ref(),0)); }
    } else if (0..8).contains(&i)&&matches!(r.state,State::Items|State::Unequip)&&usable(h,l,&r,i as usize) {
        push(Request::new(EQUIP,hotbar,r.selected.as_ref(),i as u8));
    }
}
pub(crate) fn closing(h:&dyn ClientHost) {
    if active(h) { commit(h); }
}
fn click_selection(r:&mut Radial, hotbar:usize, i:i32, button:i32) -> Option<Request> {
    if button==0 {
        if r.state==State::Boxes && (i>=0) && (i as usize)<r.boxes.len() {
            r.selected=Some(r.boxes[i as usize].clone());r.state=State::Items;
        } else if i==DEPOSIT_SLOT || i==UNEQUIP_SLOT || (i>=0&&r.state!=State::Boxes) {
            r.value=i;r.closing=true;
        }
    } else if button==1 && r.boxes.len()>1 {
        if r.state==State::Items { r.state=State::Boxes; }
        else if r.state==State::Unequip&&i==UNEQUIP_SLOT {
            let m=Request::new(UNEQUIP,hotbar,r.selected.as_ref(),0);
            r.state=State::Boxes;
            return Some(m);
        }
    } else if button==1 && r.state==State::Unequip&&i==UNEQUIP_SLOT {
        r.value=i;r.closing=true;
    }
    None
}
pub(crate) fn mouse(h:&dyn ClientHost,e:&ScreenView<'_>,button:i32) -> bool {
    if !active(h) { return false }
    let Some((_,_,_,_,hotbar))=local(h) else { return true };
    let mut u=ui();
    if let Some(r)=u.view.as_mut() {
        let i=selected(r,e);
        if let Some(m)=click_selection(r,hotbar,i,button) { u.queue.push(m); }
        if u.view.as_ref().is_some_and(|r|r.closing) { u.cooldown=2; }
    }
    true
}
pub(crate) fn release(h:&dyn ClientHost,key:&str) -> bool {
    if !active(h) { return false }
    let mut u=ui();
    if u.physical.as_deref()!=Some(key) { return false }
    if let Some(r)=u.view.as_mut() { r.closing=true; }
    true
}
// The SDK's mapping helpers return labels, not physical identities. The
// scoped native bridge lends just the matched index for this one key event.
thread_local! {
    static HOTBAR_KEY: Cell<Option<usize>> = const { Cell::new(None) };
}
pub(crate) fn hotbar_key_scope(index: Option<usize>, dispatch: &mut dyn FnMut()) {
    struct Reset(Option<usize>);
    impl Drop for Reset {
        fn drop(&mut self) {
            HOTBAR_KEY.set(self.0);
        }
    }
    let _reset = Reset(HOTBAR_KEY.replace(index.filter(|&i| i < 8)));
    dispatch();
}
/// A hotbar selection is an ordinary left click in the original menu. Picking
/// a box carries its scroll slot into the item screen; picking an item closes
/// once. A positive index in the detached screen closes without disconnecting.
fn hotbar_click(r: &mut Radial, hotbar: usize, i: usize) {
    r.scroll=Some(i as i32);
    r.value=i as i32;
    let _=click_selection(r, hotbar, i as i32, 0);
}

pub(crate) fn key(h:&dyn ClientHost,_e:&ScreenView<'_>) -> bool {
    if !active(h) { return false }
    let Some((_,l,_,_,hotbar))=local(h) else { return false };
    let Some(i)=HOTBAR_KEY.get() else { return false };
    let mut u=ui();
    let Some(r)=u.view.as_mut() else { return false };
    if r.state!=State::Detach && !usable(h,l,r,i) { return false }
    hotbar_click(r, hotbar, i);
    if r.closing { u.cooldown=2; }
    true
}
pub(crate) fn scroll(h:&dyn ClientHost,e:&ScreenView<'_>,dy:f64) -> bool {
    if !active(h) { return false }
    let Some((_,l,_,_,_))=local(h) else { return true };
    let [x,y,w,z]=e.rect;let [mx,my]=e.mouse;
    if (mx-x-w/2.).powi(2)+(my-y-z/2.).powi(2)>150. || dy==0. { return false }
    let mut u=ui();
    let Some(r)=u.view.as_mut() else { return true };
    if r.state==State::Detach { return true }
    let step=if dy>0. {-1} else {1};
    let first=(r.scroll.unwrap_or(r.previous)+step).rem_euclid(8);
    if let Some(i)=(0..8).map(|i|(first+i*step).rem_euclid(8)).find(|&i|usable(h,l,r,i as usize)) {
        r.scroll=Some(i);r.value=i;
    }
    true
}
fn sprite(d:&mut dyn DrawContext,uv:[f32;4],p:[f32;2]) { d.sprite(WIDGETS,uv,[p[0],p[1],uv[2],uv[3]],None); }
fn icon(d:&mut dyn DrawContext,uv:[f32;2],p:[f32;2]) { d.sprite(ICONS,[uv[0],uv[1],16.,16.],[p[0],p[1],16.,16.],None); }
fn circle_sprite(d:&mut dyn DrawContext,p:[f32;2],kind:u8,highlight:bool) {
    let uv=match kind {0=>[27.,98.,22.,22.],1=>[52.,98.,22.,22.],_=>[0.,68.,22.,22.]};
    sprite(d,uv,[p[0]-12.,p[1]-12.]);
    if highlight { sprite(d,[27.,67.,24.,24.],[p[0]-13.,p[1]-13.]); }
}
fn translate(h:&dyn ClientHost,key:&str,args:Vec<Text>) -> String {
    h.text_string(&Text::translate(key,args)).unwrap_or_else(|_|key.to_owned())
}
pub(crate) fn render(h:&dyn ClientHost,d:&mut dyn DrawContext,e:&ScreenView<'_>) {
    if !active(h) { return }
    let Some((p,l,_,_,_))=local(h) else { return };
    let mut u=ui();
    let Some(r)=u.view.as_mut() else { return };
    let [x,y,w,z]=e.rect;
    let [mx,my]=e.mouse;
    if !r.closing {
        if (mx-x-w/2.).powi(2)+(my-y-z/2.).powi(2)>150. { r.scroll=None; }
        r.value=selected(r,e);
    }
    let [cx,cy]=[x+w/2.,y+z/2.];
    let ticks=r.age as f32+e.partial_tick;
    let fade=(ticks/10.).clamp(1./512.,1.);
    d.fill([x,y,w,z],((ticks/20.).clamp(0.,1.)*174.) as u32 * 0x01000000);
    let mut tip=None;
    let r0=40.-10.*(1.-fade).powi(2);
    if r.state==State::Detach {
        circle_sprite(d,[cx,cy],1,false);
        if let Some(s)=sawing::stack_of(h,"create:brown_toolbox",1) { d.item(s.item(),[cx-9.,cy-9.],16.); }
        let selected=r.value==UNEQUIP_SLOT;
        circle_sprite(d,[cx,cy-r0],2,selected);
        icon(d,DISABLE,[cx-9.5,cy-r0-8.5]);
        tip=Some((translate(h,if selected {"create.toolbox.detach"} else {"create.toolbox.outOfRange"},vec![]),selected));
    } else {
        let dx=80.-5.*(1.-fade).powi(2);
        circle_sprite(d,[cx+dx,cy],2,r.value==DEPOSIT_SLOT);
        icon(d,TOOLBOX_ICON,[cx+dx-9.5,cy-8.5]);
        if r.value==DEPOSIT_SLOT { tip=Some((translate(h,if r.state==State::Boxes {"create.toolbox.depositAll"} else {"create.toolbox.depositBox"},vec![]),true)); }
        for i in 0..8 {
            let a=(i as f32*45.-45.).to_radians();
            let c=[cx + a.sin()*r0,cy - a.cos()*r0];
            let value=if r.state==State::Boxes {
                r.boxes.get(i).and_then(|b|available(h,l,b)).and_then(|(id,nbt)| {
                    let item=sawing::stack_of(h,&id,1)?;
                    let name=toolbox::get(&nbt,toolbox::NAME).map(filters::plain_text).unwrap_or_else(||h.hover_name(&item));
                    Some((item,name,1))
                })
            } else {
                r.selected.as_ref().and_then(|b|data(h,l,b,i)).map(|(item,n)| {let name=h.hover_name(&item);(item,name,n)})
            };
            let is_selected=r.value==i as i32;
            let kind=value.as_ref().map(|v|if v.2==0 {1} else {2}).unwrap_or(0);
            circle_sprite(d,c,kind,is_selected&&kind==2);
            if let Some((item,name,n))=value {
                d.item_stack(&item,[c[0]-9.,c[1]-9.],16.);
                if is_selected&&n>0 { tip=Some((name,false)); }
            }
        }
        if r.state==State::Unequip {
            let selected=r.value==UNEQUIP_SLOT;
            circle_sprite(d,[cx,cy],2,selected);
            icon(d,if r.scroll.is_some(){REFRESH}else{FLIP},[cx-9.,cy-9.]);
            if selected {
                let name=h.living(p.entity()).and_then(|e|e.hand_item(h,Hand::Main)).map(|s|h.hover_name(&s)).unwrap_or_default();
                tip=Some((translate(h,"create.toolbox.unequip",vec![Text::literal(name)]),true));
            }
        }
    }
    if let Some((t,gold))=tip {
        let width=d.text_width(&t);
        let color=((fade*255.) as u32)<<24 | if gold {0x00ff_aa00}else{0x00ff_ffff};
        if fade>8./255. { d.text(&t,[cx-(width/2.).round(),y+z-72.],color,false); }
    }
}
pub(crate) fn hud(h:&dyn ClientHost,d:&mut dyn DrawContext,hidden:bool) {
    if hidden { return }
    let Some((_,_,dim,at,selected))=local(h) else { return };
    let [width,height]=d.size();
    for (i,b) in ui().links.iter().enumerate().filter_map(|(i,p)|Some((i,p.as_ref()?))) {
        let active=within(b,&dim,at);
        let selected=selected==i;
        let p=[width/2.-90.+i as f32*20.-f32::from(selected),height-23.+f32::from(selected)];
        let uv=match (selected,active) {
            (false,false)=>[0.,130.,20.,24.],(false,true)=>[20.,130.,20.,24.],
            (true,false)=>[0.,155.,22.,22.],(true,true)=>[22.,155.,22.,22.],
        };
        sprite(d,uv,p);
    }
}
pub(crate) fn pick(h:&mut dyn ClientHost,e:&mut InteractionKeyMappingTriggeredEvent) -> bool {
    if e.key != InteractionKey::PickBlock || client::aimed().is_some() { return false }
    let Some((p,l,dim,at,hotbar))=local(h) else { return false };
    if p.is_creative(h)!=Some(false) { return false }
    let Some(CrosshairTarget::Block{state,..})=h.crosshair_target() else { return false };
    let Some(want)=h.block_item(state.block()).and_then(|key|ItemStack::new(key,1)) else { return false };
    let mut boxes=ui().nearby.clone();
    boxes.retain(|b|within(b,&dim,at));
    boxes.sort_by(|a,b|dist(at,a.pos).total_cmp(&dist(at,b.pos)));
    let Some((target,bin))=boxes.iter().find_map(|b| {
        let (_,nbt)=available(h,l,b)?;
        (0..8).find(|&i| {
            // The BE update tag cannot expose full inventory. The synchronized
            // tail representative equals a one-item creative pick exactly.
            toolbox::pick_hint(h,&nbt,i).as_ref().is_some_and(|s|s.is_stackable_with(&want))
        }).map(|bin|(b,bin))
    }) else { return false };
    SEND.get().is_some_and(|tx|tx.send(h,&Request::new(EQUIP,hotbar,Some(target),bin as u8)).is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_mapping_order_uses_actual_bindings_and_ninth_slot_is_not_radial() {
        let mut remapped = std::collections::HashMap::from([
            ("key.hotbar.1","key.keyboard.u"),
            ("key.hotbar.2","key.keyboard.2"),
            ("key.hotbar.8","key.keyboard.u"),
            ("key.hotbar.9","key.keyboard.9"),
        ]);
        let slot = |map: &std::collections::HashMap<&str,&str>, key: &str| {
            crate::toolbox_hotbar_slot(&mut |mapping| map.get(mapping)==Some(&key))
        };
        assert_eq!(slot(&remapped,"key.keyboard.1"),None);
        assert_eq!(slot(&remapped,"key.keyboard.u"),Some(0));
        assert_eq!(slot(&remapped,"key.keyboard.9"),None);
        remapped.insert("key.hotbar.1","key.keyboard.1");
        assert_eq!(slot(&remapped,"key.keyboard.1"),Some(0));
        assert_eq!(slot(&remapped,"key.keyboard.u"),Some(7));
    }

    #[test]
    fn java_uuid_sort_is_signed_in_both_halves() {
        let high = 1u128 << 127;
        let low = 1u128 << 63;
        let mut ids = [0, low, high, high | low, 1, high | 1];
        ids.sort_by_key(|id|radial_uuid_order(*id));
        assert_eq!(ids, [high | low, high, high | 1, low, 0, 1]);
    }

    #[test]
    fn keyboard_box_choice_preserves_slot_until_item_choice_and_detach_is_not_unequip() {
        let boxes=(0..3).map(|i|Link{dim:"minecraft:overworld".into(),pos:[i,65,1],id:i as u128,bin:0}).collect();
        let mut r=Radial{state:State::Boxes,selected:None,boxes,value:NONE,scroll:None,previous:0,age:9,closing:false};
        hotbar_click(&mut r, 0, 1);
        assert_eq!(r.state,State::Items);
        assert_eq!(r.selected.as_ref().unwrap().id,1);
        assert_eq!((r.scroll,r.value,r.closing),(Some(1),1,false));
        hotbar_click(&mut r, 0, 2);
        assert_eq!((r.scroll,r.value,r.closing),(Some(2),2,true));
        r.state=State::Detach;
        r.closing=false;
        hotbar_click(&mut r, 0, 2);
        assert!(r.closing);
        assert_ne!(r.value,UNEQUIP_SLOT);
    }

    #[test]
    fn modifier_can_itself_be_primary_key() {
        assert!(physical_modifiers("key.keyboard.left.alt",4,0));
        assert!(!physical_modifiers("key.keyboard.left.alt",5,0));
        assert!(physical_modifiers("key.keyboard.x",4,4));
        assert!(!physical_modifiers("key.keyboard.x",0,4));
    }
    #[test]
    fn physical_hotbar_slot_is_only_lent_for_the_live_key_callback() {
        assert_eq!(HOTBAR_KEY.get(), None);
        hotbar_key_scope(Some(2), &mut || {
            assert_eq!(HOTBAR_KEY.get(), Some(2));
            hotbar_key_scope(None, &mut || assert_eq!(HOTBAR_KEY.get(), None));
            assert_eq!(HOTBAR_KEY.get(), Some(2));
        });
        hotbar_key_scope(Some(8), &mut || assert_eq!(HOTBAR_KEY.get(), None));
        let _caught = std::panic::catch_unwind(|| {
            hotbar_key_scope(Some(7), &mut || panic!("test callback unwind"));
        });
        assert_eq!(HOTBAR_KEY.get(), None);
    }
    #[test]
    fn original_wedge_order_and_special_regions() {
        assert_eq!(choice(-28.,-28.,State::Items),0);
        assert_eq!(choice(0.,-40.,State::Items),1);
        assert_eq!(choice(40.,0.,State::Items),3);
        assert_eq!(choice(0.,40.,State::Items),5);
        assert_eq!(choice(-40.,0.,State::Items),7);
        assert_eq!(choice(80.,0.,State::Items),DEPOSIT_SLOT);
        assert_eq!(choice(0.,0.,State::Unequip),UNEQUIP_SLOT);
        assert_eq!(choice(0.,-40.,State::Detach),UNEQUIP_SLOT);
    }
}
