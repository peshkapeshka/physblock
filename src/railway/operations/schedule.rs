//! Create 6.0.10 (MIT): Schedule, ScheduleEntry, ScheduleItem, ScheduleRuntime,
//! ScheduleItemEntityInteraction, ConductorBlockInteractionBehavior,
//! DestinationInstruction, ChangeTitleInstruction, ChangeThrottleInstruction,
//! DeliverPackagesInstruction, FetchPackagesInstruction, TrainStatus (сообщения о пути),
//! ScheduledDelay/TimedWaitCondition, TimeOfDayCondition, PlayerPassengerCondition,
//! StationPoweredCondition, StationUnloadedCondition, CargoThresholdCondition,
//! ItemThresholdCondition, FluidThresholdCondition, RedstoneLinkCondition,
//! IdleCargoCondition. ScheduleScreen is in ui.rs.
use super::*;
use mod_api::HostTransaction;
pub(crate) mod ui;
pub(crate) mod status;
mod transit;
pub(crate) mod predictions;
pub(crate) const ID: &str="create:schedule";
pub(crate) const COMPONENT: &str="create:train_schedule";
pub(crate) const EDIT: u8=crate::createui::UI_TRAIN_SCHEDULE;
const MAX: usize=64;
const MAX_OR: usize=8;
const MAX_AND: usize=8;
const MAX_TEXT: usize=80;

#[derive(Clone,Debug,PartialEq,Eq)]
enum Instr { Go(String), Title(String), Throttle(u8), Deliver, Fetch(String) }
impl Instr {
    /// `supportsConditions`: поезд едет к станции и ждёт там.
    fn travels(&self)->bool{matches!(self,Self::Go(_)|Self::Deliver|Self::Fetch(_))}
}
#[derive(Clone,Debug,PartialEq,Eq)]
enum Condition {
    Delay(u32,u8), Time(u8,u8,u8), Passengers(u8,bool), Powered, Unloaded,
    Fluid(u32,u8,Option<Compound>), Item(u32,u8,bool,Option<Compound>),
    Link(bool,[Option<Compound>;2]), Idle(u32,u8),
}
impl Condition {
    const TYPES: [&'static str;9]=["delay","time_of_day","player_count","powered","unloaded","fluid_threshold","item_threshold","redstone_link","idle"];
    fn index(&self)->usize {match self {Self::Delay(..)=>0,Self::Time(..)=>1,Self::Passengers(..)=>2,Self::Powered=>3,Self::Unloaded=>4,Self::Fluid(..)=>5,Self::Item(..)=>6,Self::Link(..)=>7,Self::Idle(..)=>8}}
    fn defaults(i:usize)->Self {match i {1=>Self::Time(8,0,5),2=>Self::Passengers(0,true),3=>Self::Powered,4=>Self::Unloaded,5=>Self::Fluid(10,0,None),6=>Self::Item(10,0,false,None),7=>Self::Link(false,[None,None]),8=>Self::Idle(5,1),_=>Self::Delay(5,1)}}
    fn summary(&self)->String {match self {
        Self::Delay(n,u)|Self::Idle(n,u)=>format!("{n} {}",["t","s","m"][*u as usize]),
        Self::Time(h,m,_)=>format!("{h:02}:{m:02}"),
        Self::Passengers(x,at_least)=>format!("{}{x}",if *at_least{"≥"}else{"="}),
        Self::Fluid(n,op,_)=>format!("{}{n} b",[" >", " <", " ="][*op as usize]),
        Self::Item(n,op,stacks,_)=>format!("{}{n}{}",[" >", " <", " ="][*op as usize],if *stacks{" ▤"}else{""}),
        _=>String::new(),
    }}
    fn nbt(&self)->Tag {
        use Condition::*;
        let fields=match *self {
            Delay(v,u)|Idle(v,u)=>vec![("Value",v as i32),("TimeUnit",u as i32)],
            Time(h,m,r)=>vec![("Hour",h as i32),("Minute",m as i32),("Rotation",r as i32)],
            Passengers(n,o)=>vec![("Count",n as i32),("Exact",o as i32)],
            Powered|Unloaded=>vec![],
            Fluid(_,op,_)=>vec![("Operator",op as i32)],
            Item(_,op,stacks,_)=>vec![("Operator",op as i32),("Measure",stacks as i32)],
            Link(low,_)=>vec![("Inverted",low as i32)],
        };
        let mut values:Compound=fields.into_iter().map(|(k,v)|(k.into(),Tag::Int(v))).collect();
        match self {
            Fluid(n,_,sample)|Item(n,_,_,sample)=>{
                values.insert("Threshold".into(),tag_s(&n.to_string()));
                let key=if matches!(self,Fluid(..)){"Bucket"}else{"Item"};
                values.insert(key.into(),Tag::Compound(sample.clone().unwrap_or_default()));
            }
            Link(_,freq)=>{values.insert("Frequency".into(),Tag::List(freq.iter().map(|f|Tag::Compound(f.clone().unwrap_or_default())).collect()));}
            _=>{}
        }
        field(Self::TYPES[self.index()],values)
    }
    fn read(t:&Tag)->Option<Self> {
        let (id,c)=read_field(t)?;
        let read=|k,lo,hi|{let x=tag_i(c,k);(lo..=hi).contains(&x).then_some(x)};
        let sample=|k:&str|read_sample(c.get(&k.into()));
        let amount=||txt(c,"Threshold")?.parse::<u32>().ok().filter(|&n|n<=99999);
        Some(match id.as_str() {
            "create:delay"=>Self::Delay(read("Value",0,99999)? as u32,read("TimeUnit",0,2)? as u8),
            "create:time_of_day"=>Self::Time(read("Hour",0,23)? as u8,read("Minute",0,59)? as u8,read("Rotation",0,9)? as u8),
            "create:player_count"=>Self::Passengers(read("Count",0,100)? as u8,read("Exact",0,1)?!=0),
            "create:powered"=>Self::Powered,
            "create:unloaded"=>Self::Unloaded,
            "create:idle"=>Self::Idle(read("Value",0,99999)? as u32,read("TimeUnit",0,2)? as u8),
            "create:fluid_threshold"=>Self::Fluid(amount()?,read("Operator",0,2)? as u8,sample("Bucket")),
            "create:item_threshold"=>Self::Item(amount()?,read("Operator",0,2)? as u8,read("Measure",0,1)?!=0,sample("Item")),
            "create:redstone_link"=>{
                let Some(Tag::List(f))=c.get(&"Frequency".into())else{return None};
                let [a,b]=f.as_slice()else{return None};
                Self::Link(read("Inverted",0,1)?!=0,[read_sample(Some(a)),read_sample(Some(b))])
            }
            _=>return None,
        })
    }
    fn ticks(&self)->Option<u64> {if let Self::Delay(v,u)|Self::Idle(v,u)=self {Some(u64::from(*v)*[1,20,1200][*u as usize])}else{None}}
    fn matches(&self,h:&mut dyn ServerHost,l:LevelRef,t:&train::TrainSnapshot,station:Option<IVec3>,elapsed:u64,idle:u64,snapshot:&mut Option<u64>)->bool{
        match *self{
            Self::Delay(..)=>elapsed>=self.ticks().unwrap_or(0),
            Self::Time(hour,minute,rotation)=>{
                let interval=[24000,12000,6000,4000,3000,2000,1000,750,500,250][rotation as usize];
                let target=(((i64::from(hour)+18)%24)*1000+(i64::from(minute)*1000+59)/60)%interval;
                l.day_time(h).is_some_and(|tick|(0..=40).contains(&(tick.rem_euclid(interval)-target)))
            }
            Self::Passengers(n,over)=>if over {t.passengers>=n as usize}else{t.passengers==n as usize},
            Self::Powered=>station.is_some_and(|p|l.is_loaded(h,p.to_array())&&l.has_neighbor_signal(h,p.to_array())),
            Self::Unloaded=>station.is_some_and(|p|l.entity_ticking(h,p.to_array())==Some(false)
                || l.dimension().id(h).is_some_and(|d|train::only_for_trains(h,l,&d.to_string(),p))),
            Self::Idle(..)=>idle>self.ticks().unwrap_or(0),
            Self::Fluid(n,op,ref sample)=>{
                if elapsed%20!=0{return false;}
                let sample=sample.as_ref().and_then(|c|ItemStack::from_nbt(h,c));
                let dim=h.dimension().to_owned();
                let count=cargo_fluids(h,l,&dim,t).into_iter().filter(|(kind,_)|filters::test_fluid_kind(h,sample.as_ref(),kind)).map(|(_,n)|u64::from(n)).sum();
                *snapshot=Some(count/1000);
                compare(op,count,u64::from(n)*1000)
            }
            Self::Item(n,op,stacks,ref sample)=>{
                if elapsed%20!=0{return false;}
                let sample=sample.as_ref().and_then(|c|ItemStack::from_nbt(h,c));
                let mut count=0;
                for (st,amt) in cargo_items(h,l,t){
                    if filters::test(h,l,sample.as_ref(),&st){
                        count+=if stacks{u64::from(amt==filters::max_stack(h,&st))}else{u64::from(amt)};
                    }
                }
                *snapshot=Some(count);
                compare(op,count,u64::from(n))
            }
            Self::Link(low,ref f)=>{
                let freq=f.each_ref().map(|c| {
                    let st=c.as_ref().and_then(|c|ItemStack::from_nbt(h,c));
                    redlink::Frequency::of(h,st.as_ref())
                });
                redlink::schedule_power(h,&freq)!=low
            }
        }
    }
    fn sample(&self,slot:usize)->Option<&Compound>{
        match self{Self::Fluid(_,_,s)|Self::Item(_,_,_,s) if slot==0=>s.as_ref(),Self::Link(_,f)=>f.get(slot)?.as_ref(),_=>None}
    }
    fn set_sample(&mut self,slot:usize,tag:Option<Compound>){
        match self{Self::Fluid(_,_,s)|Self::Item(_,_,_,s) if slot==0=>*s=tag,
            Self::Link(_,f)=>if let Some(s)=f.get_mut(slot){*s=tag;},_=>{}}
    }
    fn sample_count(&self)->usize{match self{Self::Fluid(..)|Self::Item(..)=>1,Self::Link(..)=>2,_=>0}}
}
fn read_sample(t:Option<&Tag>)->Option<Compound>{
    match t {Some(Tag::Compound(c)) if !c.is_empty()=>Some(c.clone()),_=>None}
}
fn compare(op:u8,n:u64,target:u64)->bool{match op{0=>n>target,1=>n<target,2=>n==target,_=>false}}
fn cargo_items(h:&mut dyn ServerHost,l:LevelRef,t:&train::TrainSnapshot)->Vec<(ItemStack,u32)>{
    let mut out=Vec::new();
    let mut seen=HashSet::new();
    for &q in &t.cargo{
        if !seen.insert(q){continue;}
        if block_of(&state_at(h,l,q))==crate::vault::VAULT {
            seen.extend(crate::vault::cargo_members(h,l,q));
        }
        let Some(cap)=l.capability(h,&mod_api::ITEMS,q.to_array(),None)else{continue};
        for i in 0..cap.size(h).min(crate::vault::max_cargo_slots()){
            let n=cap.amount(h,i);
            if n>0 && let Some(r)=cap.resource(h,i){out.push((r.as_stack().clone(),n));}
        }
    }
    out
}
fn cargo_fluids(h:&dyn Host,l:LevelRef,dim:&str,t:&train::TrainSnapshot)->Vec<(crate::material_potions::Kind,u32)>{
    let mut out=vec![];
    let mut seen=HashSet::new();
    for &q in &t.cargo{
        if !fluids::is_tank(block_of(&state_at(h,l,q))){continue;}
        let q=fluids::tank_base_at(h,l,q).unwrap_or(q);
        if seen.insert(q) && let Some(content)=fluids::mounted_tank(h,l,dim,q){out.push(content);}
    }
    out
}
fn cargo_hash(h:&mut dyn ServerHost,l:LevelRef,t:&train::TrainSnapshot)->u64 {
    use std::hash::{Hash,Hasher};
    let mut s=std::collections::hash_map::DefaultHasher::new();
    for (stack,amount) in cargo_items(h,l,t){mod_api::ItemResource::of(&stack).hash(&mut s);amount.hash(&mut s);}
    for (kind,amount) in cargo_fluids(h,l,h.dimension(),t){
        kind.id().hash(&mut s);
        kind.tag().and_then(|tag|tag.to_network_bytes().ok()).hash(&mut s);
        amount.hash(&mut s);
    }
    s.finish()
}

#[derive(Clone,Debug,PartialEq,Eq)]
struct Entry { instr:Instr, conditions:Vec<Vec<Condition>> }
impl Entry {
    fn new(instr:Instr)->Self{
        Self{conditions:if instr.travels(){vec![vec![Condition::Delay(5,1)]]}else{vec![]},instr}
    }
}
#[derive(Clone,Debug,PartialEq,Eq)]
struct Schedule { entries:Vec<Entry>, cyclic:bool, progress: usize }
impl Default for Schedule {fn default()->Self{Self {entries:vec![],cyclic:true,progress:0}}}
fn txt(c:&Compound,k:&str)->Option<String>{
    let Tag::String(s)=c.get(&k.into())? else{return None};
    let s=s.to_string_lossy();
    (s.chars().count()<=MAX_TEXT && !s.chars().any(char::is_control)).then_some(s)
}
fn tag_s(s:&str)->Tag{Tag::String(s.into())}
fn field(id:&str,data:Compound)->Tag{Tag::Compound(Compound::from_iter([
    ("Id".into(),tag_s(&format!("create:{id}"))),("Data".into(),Tag::Compound(data))
]))}
fn read_field(t:&Tag)->Option<(String,&Compound)>{
    let Tag::Compound(c)=t else{return None};
    let Tag::Compound(data)=c.get(&"Data".into())? else{return None};
    Some((txt(c,"Id")?,data))
}
impl Schedule {
    fn load(st:&ItemStack)->Option<Self>{Self::read(&package::own(st,COMPONENT)?)}
    fn nbt(&self)->Tag {
        let entries=self.entries.iter().map(|e|{
            let (id,data)=match &e.instr {
                Instr::Go(s)=>("destination",Compound::from_iter([("Text".into(),tag_s(s))])),
                Instr::Title(s)=>("rename",Compound::from_iter([("Text".into(),tag_s(s))])),
                Instr::Deliver=>("package_delivery",Compound::new()),
                Instr::Fetch(s)=>("package_retrieval",Compound::from_iter([("Text".into(),tag_s(s))])),
                Instr::Throttle(n)=>("throttle",Compound::from_iter([("Value".into(),Tag::Int(*n as i32))])),
            };
            let mut c=Compound::from_iter([("Instruction".into(),field(id,data))]);
            if e.instr.travels() {
                c.insert("Conditions".into(),Tag::List(e.conditions.iter().map(|or|Tag::List(or.iter().map(Condition::nbt).collect())).collect()));
            }
            Tag::Compound(c)
        }).collect();
        Tag::Compound(Compound::from_iter([("Entries".into(),Tag::List(entries)),("Cyclic".into(),Tag::Byte(self.cyclic as i8)),("Progress".into(),Tag::Int(self.progress as i32))]))
    }
    fn read(t:&Tag)->Option<Self>{
        let Tag::Compound(c)=t else{return None};
        let Some(Tag::List(xs))=c.get(&"Entries".into()) else{return None};
        if xs.len()>MAX{return None;}
        let mut entries=vec![];
        for t in xs {
            let Tag::Compound(c)=t else{return None};
            let (id,d)=read_field(c.get(&"Instruction".into())?)?;
            let instr=match id.as_str(){
                "create:destination"=>Instr::Go(txt(d,"Text")?),
                "create:package_delivery"=>Instr::Deliver,
                "create:package_retrieval"=>Instr::Fetch(txt(d,"Text").unwrap_or_default()),
                "create:rename"=>Instr::Title(txt(d,"Text")?),
                "create:throttle"=>{let x=tag_i(d,"Value");if !(5..=100).contains(&x)||x%5!=0{return None;}Instr::Throttle(x as u8)},
                _=>return None,
            };
            let mut conditions=vec![];
            if instr.travels() && let Some(Tag::List(or))=c.get(&"Conditions".into()) {
                if or.len()>MAX_OR{return None;}
                for group in or{
                    let Tag::List(and)=group else{return None};
                    if and.len()>MAX_AND{return None;}
                    conditions.push(and.iter().map(Condition::read).collect::<Option<_>>()?);
                }
            }
            entries.push(Entry{instr,conditions});
        }
        let progress=(tag_i(c,"Progress").max(0) as usize).min(entries.len().saturating_sub(1));
        Some(Self{entries,cyclic:flag(c,"Cyclic"),progress})
    }
    fn wire(&self)->String{
        let bytes=self.nbt().to_network_bytes().unwrap_or_default();
        let mut out=String::with_capacity(bytes.len()*2);
        for b in bytes{use std::fmt::Write;let _=write!(out,"{b:02x}");}
        out
    }
    fn unwire(s:&str)->Option<Self>{
        if s.len()>32_768 || !s.is_ascii() || s.len()%2!=0{return None;}
        let bytes=(0..s.len()).step_by(2).map(|i|u8::from_str_radix(s.get(i..i+2)?,16).ok()).collect::<Option<Vec<_>>>()?;
        let (tag,read)=Tag::from_network_bytes(&bytes,Some(262_144)).ok()?;
        (read==bytes.len()).then(||Self::read(&tag)).flatten()
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Phase { Ready, Transit(u128), Waiting {station:u128, and:Vec<(usize,u64)>}, Done }
#[derive(Clone,Debug,PartialEq)]
struct Runtime { schedule:Schedule, index:usize, phase:Phase, retry:i64, title:String, automatic:bool, cargo:Option<(u64,i64)>, snapshot:Option<u64>, transit:transit::TransitTimes, paused:bool }
impl Runtime {
    fn new(schedule:Schedule,automatic:bool)->Self{
        let transit=transit::TransitTimes::fresh(schedule.entries.len());
        Self {index:schedule.progress,schedule,phase:Phase::Ready,retry:0,title:String::new(),automatic,cargo:None,snapshot:None,transit,paused:false}
    }
    fn advance(&mut self) {
        self.snapshot=None;
        self.index+=1;
        self.phase=Phase::Ready;
        if self.index>=self.schedule.entries.len(){
            self.index=0;
            if !self.schedule.cyclic{self.phase=Phase::Done;}
        }
    }
    fn wait(&mut self,station:u128){
        self.cargo=None; // original resets all carriage idle trackers at each arrival
        self.snapshot=None;
        self.transit.arrived(self.index);
        let n=self.schedule.entries[self.index].conditions.len();
        self.phase=Phase::Waiting{station,and:vec![(0,0);n]};
    }
    fn pause_for_manual(&mut self) -> bool {
        if self.paused || matches!(self.phase, Phase::Done) { return false; }
        self.paused = true;
        // The original cancels its navigation on takeover, but not the waiting
        // condition progress of a train already at a station.
        if matches!(self.phase, Phase::Transit(_)) {
            self.phase = Phase::Ready;
            self.retry = 0;
            self.transit.start();
        }
        true
    }
    fn can_resume(&self) -> bool { self.paused && !matches!(self.phase, Phase::Done) }
    fn resume(&mut self) -> bool {
        if !self.can_resume() { return false; }
        self.paused = false;
        true
    }
    /// Поехать к ближайшей из станций `valid` (`Navigation.findPathTo` и `ScheduleRuntime.tick`).
    /// `none` — сообщение, когда ехать некуда.
    fn travel(&mut self,dim:&str,t:&train::TrainSnapshot,now:i64,valid:&[u128],none:Option<(&'static str,Option<String>)>){
        let mut stops:Vec<_>=valid.iter().filter_map(|&id|{
            if t.station==Some(id){Some((0.,id))}
            else{train::route_cost(dim,t.id,id).map(|cost|(cost,id))}
        }).collect();
        stops.sort_by(|a,b|a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        for (_,station) in stops{
            let here=t.station==Some(station);
            if !here && !train::navigate(dim,t.id,station){continue;}
            if !here {train::status::found_conductor(t.id);}
            train::status::successful_navigation(t.id);
            if here{self.wait(station);}
            else{self.transit.start();self.phase=Phase::Transit(station);}
            return;
        }
        let (key,arg)=none.unwrap_or(("no_path",None));
        train::status::failed_navigation(t.id,key,arg);
        self.retry=now+40;
    }
    fn step(&mut self,h:&mut dyn ServerHost,l:LevelRef,dim:&str,t:&train::TrainSnapshot,now:i64,st:&[network::StationTarget]){
        if self.paused || t.manually_controlled || t.derailed { return; }
        if let Phase::Transit(target)=self.phase && t.destination==Some(target) {
            self.transit.tick(); // counts a real active navigation even when a signal holds it
            return;
        }
        if self.retry>now{return;}
        let Some(e)=self.schedule.entries.get(self.index).cloned() else{return};
        let idle=if matches!(self.phase,Phase::Waiting{..}) && e.conditions.iter().flatten().any(|c|matches!(c,Condition::Idle(..))){
            let hash=cargo_hash(h,l,t);
            let at=self.cargo.filter(|(last,_)|*last==hash).map_or(now,|(_,at)|at);
            self.cargo=Some((hash,at));now.saturating_sub(at).max(0) as u64
        }else{0};
        match &mut self.phase {
            Phase::Done=>{},
            Phase::Ready=>{
                // Ехать без машиниста нельзя; заголовок, скорость и ожидание ему не нужны.
                if matches!(e.instr,Instr::Go(_)|Instr::Deliver|Instr::Fetch(_)) && !t.conductor {
                    if train::status::conductor_known(t.id){
                        train::status::missing_conductor(t.id,false);
                        self.retry=now+40;
                    }
                    return;
                }
                match &e.instr{
                    Instr::Title(text)=>{self.title=text.clone();self.advance();}
                    Instr::Throttle(speed)=>{train::set_throttle(dim,t.id,f64::from(*speed)/100.);self.advance();}
                    Instr::Go(glob)=>{
                        let valid:Vec<_>=st.iter().filter(|p|package::glob_matches(glob,&p.name)).map(|p|p.id).collect();
                        let key=if valid.is_empty(){Some(("no_match",Some(glob.clone())))}else{None};
                        self.travel(dim,t,now,&valid,key);
                    }
                    Instr::Deliver=>{
                        let mail=crate::frogport::mail::deliver(h,l,dim,&t.cargo,&same_graph(dim,t,st));
                        match mail.first {
                            None=>self.advance(), // везти нечего
                            Some(address)=>{
                                let key=mail.stations.is_empty().then_some(("no_package_target",Some(address)));
                                self.travel(dim,t,now,&mail.stations,key);
                            }
                        }
                    }
                    Instr::Fetch(filter)=>{
                        let mail=crate::frogport::mail::fetch(h,l,dim,filter,&same_graph(dim,t,st));
                        if mail.stations.is_empty(){
                            self.advance();
                            self.retry=now+40;
                        }else{self.travel(dim,t,now,&mail.stations,None);}
                    }
                }
            }
            Phase::Transit(station)=>{
                let station=*station;
                if t.station==Some(station) && t.speed.abs()<1e-6{self.wait(station);}
                else if t.route.is_empty() && t.speed.abs()<1e-6 {self.phase=Phase::Ready;self.retry=now+40;}
            }
            Phase::Waiting{station,and}=>{
                if t.station!=Some(*station){self.phase=Phase::Ready;return;}
                let pos=st.iter().find(|p|p.id==*station).map(|p|p.block);
                if e.conditions.is_empty(){self.advance();return;}
                for (j,group) in e.conditions.iter().enumerate(){
                    let Some((i,elapsed))=and.get_mut(j) else{continue};
                    if *i>=group.len(){self.advance();return;}
                    let mut sample=None;
                    if group[*i].matches(h,l,t,pos,*elapsed,idle,&mut sample){
                        *i+=1;*elapsed=0;
                        if j==0 {self.snapshot=None;}
                    } else {
                        *elapsed=elapsed.saturating_add(1);
                        if j==0 && sample.is_some(){self.snapshot=sample;}
                    }
                }
            }
        }
    }
}
/// Станции путей, на которых стоит поезд (`train.graph.getPoints(STATION)`).
fn same_graph(dim:&str,t:&train::TrainSnapshot,st:&[network::StationTarget])->Vec<network::StationTarget>{
    let Some(graph)=t.wheels.first().map(|w|w.graph) else{return vec![]};
    st.iter().filter(|s|network::station_position(dim,s.id).is_some_and(|p|p.graph==graph)).cloned().collect()
}
type Arrivals=HashMap<(String,u128),(Option<u128>,Option<u64>)>;
static ARRIVALS:LazyLock<Mutex<Arrivals>>=LazyLock::new(Default::default);
static RUNTIME:LazyLock<Mutex<HashMap<String,HashMap<u128,Runtime>>>>=LazyLock::new(Default::default);
fn runtimes()->std::sync::MutexGuard<'static,HashMap<String,HashMap<u128,Runtime>>>{
    RUNTIME.lock().unwrap_or_else(|e|e.into_inner())
}
static RUNTIME_SAVED: AttachmentType<Compound>=AttachmentType {
    namespace:"physblock",name:"railway_schedules",default:Compound::new,
    codec:Some(AttachmentCodec{encode:|c|Ok(c.clone()),decode:|c|Ok(c.clone())}),copy_on_death:false,sync:false,
};

impl Runtime{
    fn write(&self)->Compound{
        let mut c=Compound::from_iter([
            ("Schedule".into(),self.schedule.nbt()),("Index".into(),Tag::Int(self.index as i32)),
            ("Title".into(),tag_s(&self.title)),("Automatic".into(),Tag::Byte(self.automatic as i8)),
            ("Paused".into(),Tag::Byte(self.paused as i8)),
        ]);
        self.transit.write(&mut c);
        if let Some(n)=self.snapshot { c.insert("DisplaySnapshot".into(),Tag::Long(n as i64)); }
        let phase=match &self.phase{
            Phase::Ready=>0,Phase::Transit(id)=>{c.insert("Station".into(),stocklink::uuid_tag(*id));1}
            Phase::Waiting{station,and}=>{
                c.insert("Station".into(),stocklink::uuid_tag(*station));
                c.insert("Conditions".into(),Tag::List(and.iter().map(|(p,t)|
                    Tag::IntArray(vec![*p as i32,(*t).min(i32::MAX as u64) as i32])).collect()));2
            }
            Phase::Done=>3,
        };
        c.insert("Phase".into(),Tag::Int(phase));c
    }
    fn read(c:&Compound)->Option<Self>{
        let schedule=Schedule::read(c.get(&"Schedule".into())?)?;
        let index=tag_i(c,"Index") as usize;
        let e=schedule.entries.get(index)?;
        let phase=match tag_i(c,"Phase"){
            0=>Phase::Ready,
            1=>Phase::Transit(stocklink::uuid_from(c.get(&"Station".into()))?),
            2=>{
                let station=stocklink::uuid_from(c.get(&"Station".into()))?;
                let Some(Tag::List(saved))=c.get(&"Conditions".into())else{return None};
                if saved.len()!=e.conditions.len(){return None;}
                let mut and=vec![];
                for (a,g) in saved.iter().zip(&e.conditions){
                    let Tag::IntArray(nums)=a else{return None};
                    let &[p,t]=nums.as_slice() else{return None};
                    if p<0 || t<0 || p as usize>g.len(){return None;}
                    and.push((p as usize,t as u64));
                }
                Phase::Waiting{station,and}
            }
            3=>Phase::Done,_=>return None,
        };
        let transit=transit::TransitTimes::read(c,schedule.entries.len());
        let paused=match c.get(&"Paused".into()) {
            None | Some(Tag::Byte(0)) => false, // migration from C16
            Some(Tag::Byte(1)) => true,
            _ => return None, // do not silently start a malformed paused schedule
        };
        Some(Self{schedule,index,phase,transit,retry:0,title:txt(c,"Title").unwrap_or_default(),automatic:flag(c,"Automatic"),cargo:None,
            snapshot:match c.get(&"DisplaySnapshot".into()){Some(Tag::Long(n))=>u64::try_from(*n).ok(),_=>None},
            paused})
    }
}
fn ensure(h:&mut dyn ServerHost,dim:&str)->bool{
    if runtimes().contains_key(dim){return true;}
    let mut m=HashMap::new();
    match RUNTIME_SAVED.get_existing(h,Holder::Level) {
        Ok(Some(c))=> {
            let Some(Tag::List(xs))=c.get(&"Trains".into())else{return false};
            if xs.len()>4096{return false;}
            for x in xs{
                let Tag::Compound(c)=x else{return false};
                let Some(id)=stocklink::uuid_from(c.get(&"Id".into()))else{return false};
                let Some(rt)=Runtime::read(c)else{return false};
                m.insert(id,rt);
            }
        }
        Ok(None)=>{},Err(_)=>return false,
    }
    runtimes().insert(dim.to_owned(),m);
    true
}
fn save_state(h:&mut dyn ServerHost,m:&HashMap<u128,Runtime>){
    let mut ordered:Vec<_>=m.iter().collect();ordered.sort_by_key(|(id,_)|**id);
    let c=Compound::from_iter([("Trains".into(),Tag::List(ordered.into_iter().map(|(&id,rt)|{
        let mut c=rt.write();c.insert("Id".into(),stocklink::uuid_tag(id));Tag::Compound(c)
    }).collect()))]);
    let _=RUNTIME_SAVED.set(h,Holder::Level,c);
}
/// Only the server's real control activation calls this, after dropping the
/// train table lock. Persist immediately: even a very short lease or a restart
/// must not make an interrupted automatic train leave without permission.
// Keep the brakes engaged between scheduled legs, including dwell time.
pub(crate) fn controls_motion(dim: &str, id: u128) -> bool {
    runtimes().get(dim).and_then(|rows| rows.get(&id)).is_some_and(|r| !r.paused)
}

pub(crate) fn manual_takeover(h: &mut dyn ServerHost, dim: &str, id: u128) {
    if !ensure(h, dim) { return; }
    let mut rows = runtimes().remove(dim).unwrap_or_default();
    if rows.get_mut(&id).is_some_and(Runtime::pause_for_manual) {
        train::status::manual_controls(id);
        save_state(h, &rows);
    }
    runtimes().insert(dim.to_owned(), rows);
}
pub(super) fn unload(dim:&str){
    status::unload(dim);
    predictions::unload(dim);
    runtimes().remove(dim);
    ARRIVALS.lock().unwrap_or_else(|e|e.into_inner()).retain(|(d,_),_|d!=dim);
}
pub(super) fn tick(h:&mut dyn ServerHost,l:LevelRef,dim:&str,now:i64,trains:Vec<train::TrainSnapshot>){
    if !ensure(h,dim){return;}
    let mut rows=runtimes().remove(dim).unwrap_or_default();
    let stations=network::station_targets(dim);
    let mut changed=MOVED.lock().unwrap_or_else(|e|e.into_inner()).remove(dim);
    let mut lines=HashMap::new();
    let day=l.day_time(h);
    let mut arrivals=(now%100==0).then(HashMap::new);
    for t in trains{
        let station=t.station.and_then(|s|stations.iter().find(|p|p.id==s).map(|s|s.block));
        let program=station.and_then(|p|auto_item(h,l,p)).as_ref().and_then(Schedule::load)
            .filter(|x|!x.entries.is_empty());
        let pair=(t.station,program.as_ref().map(digest));
        let arrival=ARRIVALS.lock().unwrap_or_else(|e|e.into_inner()).insert((dim.to_owned(),t.id),pair);
        if let Some(program)=program
            && match arrival {Some(last)=>last!=pair,None=>!rows.contains_key(&t.id)}
        {
            train::cancel_navigation(dim,t.id);
            rows.insert(t.id,Runtime::new(program,true));
            train::status::new_schedule(t.id);
            if let Some(p)=station{
                crate::advancements::machine_event(h,l,p.to_array(),crate::advancements::Builtin::Conductor);
                noise(h,l,p,"create:confirm",1.,1.);}
            changed=true;
        }
        if let Some(rt)=rows.get_mut(&t.id){
            let before=(rt.index,rt.phase.clone());
            rt.step(h,l,dim,&t,now,&stations);
            changed|=before!=(rt.index,rt.phase.clone());
            if let Some(rows)=&mut arrivals
                && t.wheels.first().is_some_and(|w|network::graph(dim,w.graph).is_some())
            {
                predictions::collect(rows,rt,&t,&stations);
            }
            if let Some(p)=station && let Some(line)=status::render(rt, t.station, t.manually_controlled, t.passengers, day, now) {
                lines.insert(p,line);
            }
        }
    }
    status::publish(h,l,dim,lines);
    if let Some(arrivals)=arrivals{predictions::publish(dim,arrivals);}
    if changed{save_state(h,&rows);}
    runtimes().insert(dim.to_owned(),rows);
}
static MOVED:LazyLock<Mutex<HashSet<String>>>=LazyLock::new(Default::default);
/// Поезд сменил измерение, в котором записан: расписание идёт за ним.
pub(crate) fn rehome(from:&str,to:&str,id:u128)->bool{
    let mut all=runtimes();
    if !all.contains_key(from)||!all.contains_key(to){return false;}
    if let Some(rt)=all.get_mut(from).and_then(|r|r.remove(&id)){
        all.get_mut(to).expect("checked above").insert(id,rt);
    }
    drop(all);
    let mut a=ARRIVALS.lock().unwrap_or_else(|e|e.into_inner());
    if let Some(p)=a.remove(&(from.to_owned(),id)){a.insert((to.to_owned(),id),p);}
    MOVED.lock().unwrap_or_else(|e|e.into_inner()).extend([from.to_owned(),to.to_owned()]);
    true
}

/// The train no longer exists.
pub(crate) fn forget(id:u128){
    let mut moved=MOVED.lock().unwrap_or_else(|e|e.into_inner());
    for (dim,rows) in runtimes().iter_mut(){
        if rows.remove(&id).is_some(){moved.insert(dim.clone());}
    }
    ARRIVALS.lock().unwrap_or_else(|e|e.into_inner()).retain(|(_,t),_|*t!=id);
}
/// `ScheduleRuntime.currentEntry` and its state as `/create trains` words it.
pub(crate) fn entry(id:u128)->Option<(usize,&'static str)>{
    runtimes().values().find_map(|m|m.get(&id)).map(|r|(r.index,match r.phase{
        _ if r.paused=>"Paused",
        Phase::Done=>"Paused",
        Phase::Ready=>"PRE TRANSIT",
        Phase::Transit(_)=>"IN TRANSIT",
        Phase::Waiting{..}=>"POST TRANSIT",
    }))
}
/// Original seated and burner conductors both resume before removing an
/// existing schedule. Their only difference here is a seated interaction's
/// ScheduleItem handler, which rejects a second physical schedule first.
#[derive(Clone, Copy)]
enum Conductor { Seated, Burner }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ConductorAction { Pass, Resume, Reject, Apply, Remove }
fn conductor_action(rt: Option<&Runtime>, who: Conductor, hand: Hand, has_item: bool, schedule: bool) -> ConductorAction {
    use ConductorAction::*;
    if hand != Hand::Main && (!matches!(who, Conductor::Seated) || !schedule) { return Pass; }
    match rt {
        Some(rt) if rt.can_resume() && (matches!(who, Conductor::Burner) || !schedule) => Resume,
        Some(_) if has_item => Reject,
        Some(_) => Remove,
        None if schedule => Apply,
        None => Pass,
    }
}
fn gives(
    h: &mut dyn ServerHost, l: LevelRef, p: PlayerRef, t: u128, hand: Hand,
    stack: Option<&ItemStack>, who: Conductor,
) -> Option<InteractionResult> {
    if p.is_spectator(h) != Some(false)
        || matches!(who, Conductor::Seated) && p.has_item_cooldown(h, ID) == Some(true)
    { return None; }
    let dim = h.dimension().to_owned();
    let stack = stack.filter(|st| st.count() > 0);
    let holding = stack.filter(|st| st.item().id(h)==ID)
        .and_then(|st| Some((st, Schedule::load(st)?)));
    if !ensure(h,&dim) { return None; }
    let target = LivingRef::new(p.entity());
    let mut rows = runtimes().remove(&dim).unwrap_or_default();
    let mut changed = false;
    let sound = |h: &mut dyn ServerHost, id| {
        if let Some(at) = p.entity().position(h) { noise(h,l,v3(at).floor().as_ivec3(),id,1.,1.); }
    };
    let action = conductor_action(rows.get(&t), who, hand, stack.is_some(), holding.is_some());
    match action {
        ConductorAction::Pass => {}
        ConductorAction::Resume => {
            if rows.get_mut(&t).is_some_and(Runtime::resume) {
                changed = true;
                msg(h,p,"schedule.continued");
                sound(h,"create:confirm");
            }
        }
        ConductorAction::Reject => {
            msg(h,p,"schedule.remove_with_empty_hand");
            sound(h,"create:deny");
        }
        ConductorAction::Apply => {
            if let Some((s, schedule)) = holding.filter(|(_,s)| !s.entries.is_empty())
            {
                if matches!(target.set_hand_item(h,hand,s.clone().shrink(1)),Ok(true)) {
                    rows.insert(t,Runtime::new(schedule,false));
                    train::status::new_schedule(t);
                    changed = true;
                    crate::advancements::award(h,p,crate::advancements::Builtin::Conductor);
                    msg(h,p,"schedule.applied_to_train");
                    sound(h,"create:confirm");
                }
            } else {
                msg(h,p,"schedule.no_stops");
                sound(h,"create:deny");
            }
        }
        ConductorAction::Remove => {
            if let Some(rt) = rows.remove(&t) {
                let mut prog=rt.schedule.clone();
                prog.progress=rt.index;
                if rt.automatic {
                    train::cancel_navigation(&dim,t);
                    changed = true;
                    msg(h,p,"schedule.auto_removed_from_train");
                } else if let Some(mut s)=sawing::stack_of(h,ID,1) {
                    package::set_component(&mut s,COMPONENT,Some(prog.nbt()));
                    if p.give_stack(h,s).is_ok() {
                        train::cancel_navigation(&dim,t);
                        changed = true;
                        msg(h,p,"schedule.removed_from_train");
                    }
                }
                if !changed { rows.insert(t,rt); }
            }
        }
    }
    if changed { save_state(h,&rows); }
    runtimes().insert(dim,rows);
    if action == ConductorAction::Pass { return None; }
    if matches!(who, Conductor::Seated) { let _ = p.set_item_cooldown(h, ID, 5); }
    Some(InteractionResult::Success)
}
/// A stored manual program represents the one physical Schedule item taken
/// from a player. Disassembly must return that item with its actual progress;
/// an automatic program was copied from the station slot, never consumed.
/// `runtime.getSchedule() != null`; внутри — `isAutoSchedule`.
pub(crate) fn program(id:u128)->Option<bool>{
    runtimes().values().find_map(|m|m.get(&id)).map(|r|r.automatic)
}
/// `StationBlockEntity.dropSchedule` по кнопке окна.
pub(crate) fn station_drop(h:&mut dyn ServerHost,l:LevelRef,dim:&str,stop:u128,p:PlayerRef,at:IVec3){
    let Some(id)=train::present_train(dim,stop) else{return};
    if program(id).is_none(){return;}
    train::cancel_navigation(dim,id);
    disassembled(h,l,dim,id,Some(p),at);
}
pub(crate) fn disassembled(h:&mut dyn ServerHost,l:LevelRef,dim:&str,id:u128,p:Option<PlayerRef>,at:IVec3){
    if !ensure(h,dim){return;}
    let mut rows=runtimes().remove(dim).unwrap_or_default();
    if let Some(rt)=rows.get(&id) {
        let returned=if rt.automatic{true}else{
            if let Some(mut stack)=sawing::stack_of(h,ID,1){
                let mut progress=rt.schedule.clone();
                progress.progress=rt.index;
                package::set_component(&mut stack,COMPONENT,Some(progress.nbt()));
                // Пустая рука — в инвентарь, иначе предмет ложится у станции.
                p.is_some_and(|p|LivingRef::new(p.entity()).hand_item(h,Hand::Main).is_none() && p.give_stack(h,stack.clone()).is_ok()) || {
                    let q=at.as_dvec3()+DVec3::splat(0.5);
                    matches!(l.spawn_item_with_motion(h,q.x,q.y,q.z,stack,[0.;3],10),Ok(Some(_)))
                }
            }else{false}
        };
        if returned {
            rows.remove(&id);
            save_state(h,&rows);
            ARRIVALS.lock().unwrap_or_else(|e|e.into_inner()).remove(&(dim.to_owned(),id));
        }
    }
    runtimes().insert(dim.to_owned(),rows);
}
pub(crate) fn no_controls(h:&mut dyn ServerHost,l:LevelRef,p:PlayerRef){
    msg(h,p,"schedule.non_controlling_seat");
    if let Some(at)=p.entity().position(h) {noise(h,l,v3(at).floor().as_ivec3(),"create:deny",1.,1.);}
}
pub(super) fn conductor_click(h:&mut dyn ServerHost,l:LevelRef,_:&str,id:u128,p:PlayerRef)->bool{
    let st=LivingRef::new(p.entity()).hand_item(h,Hand::Main);
    gives(h,l,p,id,Hand::Main,st.as_ref(),Conductor::Burner).is_some()
}
pub(crate) fn entity_interact(host:HostSide,e:&mut mod_api::EntityInteractEvent<'_>)->Option<InteractionResult>{
    let HostSide::Server(h)=host else{return None};
    let ent=h.entity(e.entity as u32)?;
    let p=h.players().acting_player()?;
    let l=p.entity().level(h)?;
    let Some(train)=train::conductor_train(e.dimension,ent) else {
        // `ScheduleItem.handScheduleTo`: сиденье без пульта перед ним.
        if e.stack.is_none_or(|s|s.item().id(h)!=ID||Schedule::load(s).is_none())
            || p.is_spectator(h)!=Some(false) || p.has_item_cooldown(h,ID)==Some(true) || ent==p.entity() || !train::plain_seat(h,ent) {return None;}
        no_controls(h,l,p);
        let _=p.set_item_cooldown(h,ID,5);
        return Some(InteractionResult::Success);
    };
    gives(h,l,p,train,e.hand,e.stack,Conductor::Seated)
}
/// Расписание, лежащее на станции, для клиента.
pub(crate) const SHOWN:&str="PbAutoSchedule";
pub(crate) fn shown_item(h:&dyn Host,nbt:&Compound)->Option<ItemStack>{
    let Some(Tag::Compound(c))=nbt.get(&SHOWN.into()) else{return None};
    ItemStack::from_nbt(h,c)
}
pub(crate) fn show_on_station(h:&dyn Host,n:&mut Compound,s:Option<&ItemStack>){
    if let Some(c)=s.and_then(|s|s.to_nbt(h)) {n.insert(SHOWN.into(),Tag::Compound(c));}
}
/// Лежит ли оно на станции `pos` — для предсказания клика на клиенте.
pub(crate) fn has_auto(h:&dyn Host,l:LevelRef,pos:IVec3)->bool{
    h.block_entity(l,pos.to_array()).and_then(|b|b.data(h)).is_some_and(|d|matches!(d.get(&SHOWN.into()),Some(Tag::Compound(_))))
}
/// Брошенное на станцию расписание ложится в неё (`SharedDepotBlockMethods.onLanded`).
pub(crate) fn land(h:&mut dyn ServerHost,l:LevelRef,pos:IVec3){
    let lo=pos.as_dvec3()+DVec3::new(0.,0.7,0.);
    for ent in l.entities_in(h,lo.to_array(),(lo+DVec3::new(1.,0.6,1.)).to_array()).unwrap_or_default() {
        if h.item_entity(ent).is_none(){continue;}
        let (Some(p),Some(v))=(ent.position(h),ent.velocity(h)) else{continue};
        let at=v3(p).floor().as_ivec3();
        if v[1]>0.01||at!=pos&&at!=pos+IVec3::Y{continue;}
        let Some(s)=h.item_entity(ent).and_then(|i|i.stack(h)).filter(|s|s.item().id(h)==ID) else{continue};
        let Some(be)=h.block_entity(l,pos.to_array()).filter(|b|b.item_slot(h,0)==Ok(None)) else{return};
        if h.transaction(|h,tx|if be.set_item_slot(h,tx,0,Some(s))==Ok(true){Ok(())}else{Err(())}).is_ok(){let _=ent.discard(h);}
        return;
    }
}
pub(crate) fn auto_item(h:&dyn Host,l:LevelRef,pos:IVec3)->Option<ItemStack>{
    h.block_entity(l,pos.to_array())?.item_slot(h,0).ok().flatten().filter(|s|s.item().id(h)==ID)
}
pub(crate) fn station_click(h:&mut dyn ServerHost,c:&mod_api::BlockClick<'_>)->Option<InteractionResult>{
    let p=h.player(c.player)?;let l=p.entity().level(h)?;
    if p.entity().is_shift_key_down(h)==Some(true)
        || c.stack.is_some_and(|s|matches!(s.item().id(h).as_str(),"create:wrench"|"minecraft:filled_map")){return None;}
    let at=IVec3::from_array(c.pos);
    let be=h.block_entity(l,c.pos)?;
    if let Some(s)=auto_item(h,l,at){
        let saved=h.transaction(|h,tx|if be.set_item_slot(h,tx,0,None)==Ok(true)
            && p.give_stack(h,s).is_ok(){Ok(())}else{Err(())});
        if saved.is_ok(){h.block_entity_sync(c.pos);}
        return Some(InteractionResult::Success);
    }
    None
}
struct StationSlot(mod_api::BlockEntityRef);
impl mod_api::ResourceHandler<mod_api::ItemResource> for StationSlot{
    fn size(&self,_:&mut dyn ServerHost)->usize{1}
    fn resource(&self,h:&mut dyn ServerHost,i:usize)->Option<mod_api::ItemResource>{
        if i!=0{return None;}
        self.0.item_slot(h,0).ok().flatten().as_ref().map(mod_api::ItemResource::of)
    }
    fn amount(&self,h:&mut dyn ServerHost,i:usize)->u32{if i!=0{0}else{self.0.item_slot(h,0).ok().flatten().map_or(0,|s|s.count())}}
    fn capacity(&self,h:&mut dyn ServerHost,i:usize,r:&mod_api::ItemResource)->u32{if i==0&&r.item().id(h)==ID{h.max_stack_size(r.item()).unwrap_or(64)}else{0}}
    fn insert(&self,h:&mut dyn ServerHost,tx:&mod_api::Transaction,i:usize,r:&mod_api::ItemResource,n:u32)->u32{
        if i!=0||n==0||r.item().id(h)!=ID||self.0.item_slot(h,0)!=Ok(None){return 0;}
        let n=n.min(self.capacity(h,i,r));
        if self.0.set_item_slot(h,tx,0,r.to_stack(n))==Ok(true){n}else{0}
    }
    fn extract(&self,h:&mut dyn ServerHost,tx:&mod_api::Transaction,i:usize,r:&mod_api::ItemResource,n:u32)->u32{
        if i!=0||n==0{return 0;}
        let Some(s)=self.0.item_slot(h,0).ok().flatten().filter(|s|r.matches(s)) else{return 0};
        let n=n.min(s.count());
        if self.0.set_item_slot(h,tx,0,s.shrink(n))==Ok(true){n}else{0}
    }
}
pub(crate) fn register_station(r:&mut dyn Registrar){
    let key=r.block_key(station::ID);
    r.block_container(&key,mod_api::ModContainer{slots:1,faces:std::array::from_fn(|_|vec![]),inputs:vec![],outputs:vec![],menu:None});
    r.block_capability_before_game(&mod_api::ITEMS,&key,|h,side,_,be|{
        let be=be.or_else(||h.block_entity(side.level,side.pos))?;
        Some(Box::new(StationSlot(be)) as Box<dyn mod_api::ResourceHandler<mod_api::ItemResource>>)
    });
}

pub(crate) fn item_takes(held:&str,sneak:bool,hand:Hand)->bool{held==ID&&!sneak&&hand==Hand::Main}
struct Item;
#[mod_api::horizon_part]
impl ItemPart for Item{
    /// `ScheduleItem.appendHoverText`: пункты назначения, текущий — стрелкой.
    fn tooltip(&self,_:&dyn ClientHost,e:&mut mod_api::TooltipEvent<'_>){
        let Some(s)=Schedule::load(e.stack) else{return};
        let paint=|t:String,c|mod_api::Text::literal(t).with_style(package::color(c));
        for (i,entry) in s.entries.iter().enumerate(){
            let Instr::Go(to)=&entry.instr else{continue};
            let now=i==s.progress&&s.entries.len()>1;
            e.lines.push((paint(if now{"-> "}else{"> "}.into(),"gray").append(paint(to.clone(),if now{"yellow"}else{"gold"})),0));
        }
    }
    fn use_item(&self,host:HostSide,e:&mut mod_api::UseItemEvent<'_>)->Option<InteractionResult>{
        open(host,e.player,e.hand,e.stack)
    }
    fn use_on(&self,host:HostSide,e:&mut mod_api::UseOnEvent<'_>)->Option<InteractionResult>{
        open(host,e.player,e.hand,e.stack)
    }
}
fn open(host:HostSide,uuid:u128,hand:Hand,s:&ItemStack)->Option<InteractionResult>{
    let sneak=match host{
        HostSide::Server(h)=>h.player(uuid)?.entity().is_shift_key_down(h).unwrap_or(false),
        HostSide::Client(h)=>{
            let p=h.local_player()?;
            let sneak=p.entity().is_shift_key_down(h).unwrap_or(false);
            if item_takes(s.item().id(h).as_str(),sneak,hand){ui::open(h,s);}
            sneak
        }
    };
    item_takes(ID,sneak,hand).then_some(InteractionResult::Success)
}
pub(crate) fn save_edit(h:&mut dyn ServerHost,p:PlayerRef,m:&createui::UiMsg){
    let Ok(slot)=u32::try_from(m.a) else{return};
    if slot>8{return;}
    let Some((_,mut s))=p.inventory_slots(h).unwrap_or_default().into_iter()
        .find(|(i,s)|*i==slot && s.item().id(h)==ID)else{return};
    let before=Schedule::load(&s).unwrap_or_default();
    let Some((hash,body))=m.state.split_once('\n')else{return};
    if m.state.len()>32_800{return;}
    if hash.parse::<u64>().ok()!=Some(digest(&before)){return;}
    let Some(prog)=Schedule::unwire(body)else{return};
    package::set_component(&mut s,COMPONENT,Some(prog.nbt()));
    let _=p.set_inventory_slot(h,slot,Some(s));
}
fn digest(x:&Schedule)->u64{
    use std::hash::{Hash,Hasher};
    let mut h=std::collections::hash_map::DefaultHasher::new();
    x.wire().hash(&mut h);h.finish()
}
pub(super) fn register(r:&mut dyn Registrar){
    let key=r.item_key(ID);r.item_part(key,Item);
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn schedule_keeps_unicode_progress_groups_and_advance_gate(){
        let x=Schedule{entries:vec![Entry{instr:Instr::Go("Гавань *".into()),conditions:vec![vec![Condition::Delay(5,1),Condition::Powered],vec![Condition::Passengers(2,false)]]},Entry::new(Instr::Throttle(60))],cyclic:false,progress:1};
        assert_eq!(Schedule::read(&x.nbt()),Some(x.clone()));
        assert_eq!(Schedule::unwire(&x.wire()),Some(x.clone()));
        let mut r=Runtime::new(x,false);r.advance();assert_eq!(r.phase,Phase::Done);
    }
    #[test]fn cargo_conditions_round_trip_samples_without_coercing_nbt(){
        let st=Compound::from_iter([("id".into(),tag_s("minecraft:water_bucket")),("count".into(),Tag::Int(1))]);
        let menu=Schedule{entries:vec![Entry{instr:Instr::Go("Порт *".into()),conditions:vec![vec![
            Condition::Fluid(12,0,Some(st.clone())),Condition::Item(5,2,true,Some(st.clone())),
            Condition::Link(true,[Some(st),None]),Condition::Idle(6,1),
        ]]}],cyclic:true,progress:0};
        assert_eq!(Schedule::unwire(&menu.wire()),Some(menu.clone()));
        assert_eq!(Schedule::read(&menu.nbt()),Some(menu));
        assert!(Schedule::unwire("FF").is_none());
    }
    #[test]fn potion_cargo_uses_the_original_component_sensitive_bottle_filter(){
        use mod_api::testing::FakeHost;
        mod_api::__private::initialize().unwrap();
        let _phase=mod_api::__private::PhaseOwner::scope(mod_api::__private::ModPhase::World);
        let mut h=FakeHost::new();
        h.registries.resolve_items(["minecraft:potion","minecraft:splash_potion","minecraft:glass_bottle"]
            .into_iter().map(|s|mod_api::Identifier::parse(s).unwrap())).unwrap();
        h.registries.resolve_fluids(["create:potion","minecraft:water","minecraft:empty"]).unwrap();
        let bottle=|item:&str,effect:&str|{
            let mut stack=sawing::stack_of(&h,item,1).unwrap();
            package::set_component(&mut stack,"minecraft:potion_contents",Some(Tag::String(effect.into())));
            stack
        };
        let wanted=bottle("minecraft:potion","minecraft:swiftness");
        let different=bottle("minecraft:potion","minecraft:strength");
        let splash=bottle("minecraft:splash_potion","minecraft:swiftness");
        let nominal=crate::material_potions::from_item(&h,&wanted).unwrap();
        let other=crate::material_potions::from_item(&h,&different).unwrap();
        let other_bottle=crate::material_potions::from_item(&h,&splash).unwrap();
        assert_eq!(nominal.id(),other.id());
        assert!(filters::test_fluid_kind(&h,Some(&wanted),&nominal));
        assert!(!filters::test_fluid_kind(&h,Some(&wanted),&other));
        assert!(!filters::test_fluid_kind(&h,Some(&wanted),&other_bottle));
        assert!(!filters::test_fluid_kind(&h,Some(&wanted),&crate::material_potions::Kind::plain(nominal.id())));
    }
    #[test]fn glob_anchors_pattern_and_does_not_interpret_regex(){
        assert!(package::glob_matches("Вокзал ?", "Вокзал А"));
        assert!(package::glob_matches("Станция *", "Станция Мост"));
        assert!(!package::glob_matches("Станция *", "До Станция Мост"));
        assert!(package::glob_matches("a(b)", "a(b)"));
        assert!(package::glob_matches("***", "x"));
    }
    #[test]
    fn armed_signal_wait_is_not_station_status_or_platform_permission() {
        const DIM: &str = "rail_qa_7b_signal_station_door_pause";
        let nodes = [[0,0,0],[20,0,0]];
        let edges = [Edge { nodes, len: 20. }];
        let mut cut = Cut { nodes, at: 7., cell: IVec3::ZERO, cross: false, power: true };
        let mut sections = Graph::build(&edges,&[cut]);
        let mut h = mod_api::testing::FakeHost::new();
        let level = h.level.level();
        let plan = network::StationTarget { id: 42, name: "B".into(), block: IVec3::X * 15,
            track: IVec3::X * 18, front: true };
        let mut rt = Runtime::new(Schedule {
            entries: vec![Entry { instr: Instr::Go("B".into()), conditions: vec![vec![Condition::Delay(100,0)]] },
                Entry::new(Instr::Go("A".into()))], cyclic: true, progress: 0,
        }, false);
        rt.phase = Phase::Transit(plan.id);
        let mut t = train::TrainSnapshot { home: true, id: 7, name: "Rail QA".into(), speed: 0., derailed: false,
            station: None, destination: Some(plan.id), navigation: None, manually_controlled: false,
            conductor: true, conductor_sides: [true,false], route: vec![nodes], trail: vec![nodes],
            wheels: vec![EdgePosition{graph: 10,nodes,distance:6.}], gaps: vec![],
            cargo: vec![], passengers: 0 };
        let planned_end = Some((nodes,18.));
        assert_eq!(sections.scout(t.id,nodes,6.,&t.route,8.,planned_end,0),Some(1.));
        assert!(!sections.permit(t.id,nodes,6.,8.,&t.route,planned_end,0));
        rt.step(&mut h,level,"fixture",&t,0,&[plan.clone()]);
        assert_eq!(rt.phase,Phase::Transit(plan.id));
        assert_eq!(status::render(&rt,t.station,false,0,None,0),None);
        assert_eq!(train::door_station(t.station,t.speed,t.derailed),None);

        cut.power = false;
        sections = Graph::build(&edges,&[cut]);
        assert_eq!(sections.scout(t.id,nodes,6.,&t.route,8.,planned_end,1),None);
        assert!(sections.permit(t.id,nodes,6.,8.,&t.route,planned_end,1));
        assert_eq!(train::door_station(t.station,t.speed,t.derailed),None);
        // Only an actual arrival snapshot at the bound berth opens the station
        // door request and renders POST_TRANSIT waiting text, not a green lamp.
        t.wheels[0].distance = 18.;
        t.destination = None;
        t.station = Some(plan.id);
        rt.step(&mut h,level,"fixture",&t,2,&[plan.clone()]);
        let saved_line = status::render(&rt,t.station,false,0,None,2);
        assert!(saved_line.as_deref().is_some_and(|x| x.contains("create.schedule.condition.delay.status")));
        status::publish(&h,level,DIM,HashMap::from([(plan.block,saved_line.clone().unwrap())]));
        assert_eq!(status::line(DIM,plan.block),saved_line);
        assert_eq!(train::door_station(t.station,t.speed,t.derailed),Some(plan.id));
        assert!(rt.pause_for_manual());
        assert!(!rt.pause_for_manual());
        let mut restored = Runtime::read(&rt.write()).unwrap();
        let phase = restored.phase.clone();
        // Lease no longer exists, but the original waiting progress and gate
        // are still paused. A platform door is controlled by the berth, not ETA.
        for now in 3..300 { restored.step(&mut h,level,"fixture",&t,now,&[plan.clone()]); }
        assert!(restored.paused);
        assert_eq!(restored.phase,phase);
        assert_eq!(restored.index,0);
        assert_eq!(status::render(&restored,t.station,false,0,None,300),None);
        status::publish(&h,level,DIM,HashMap::new());
        assert_eq!(status::line(DIM,plan.block),None);
        let mut table = HashMap::new();
        predictions::collect(&mut table,&restored,&t,&[plan.clone()]);
        assert!(table.is_empty());
        assert_eq!(train::door_station(t.station,t.speed,t.derailed),Some(plan.id));

        assert_eq!(conductor_action(Some(&restored),Conductor::Seated,Hand::Main,false,false),ConductorAction::Resume);
        assert!(restored.resume());
        assert_eq!(status::render(&restored,t.station,false,0,None,300),saved_line);
        predictions::collect(&mut table,&restored,&t,&[plan]);
        assert_eq!(table["B"][0].ticks,0);
        status::unload(DIM);
    }

    #[test]
    fn original_resume_precedes_removal_and_does_not_apply_a_second_schedule() {
        use ConductorAction::*;
        let mut rt = Runtime::new(Schedule { entries:vec![Entry::new(Instr::Go("B".into()))],
            cyclic: true, progress: 0 },false);
        rt.phase = Phase::Transit(42);
        rt.transit.tick();
        assert!(rt.pause_for_manual());
        let mut restored = Runtime::read(&rt.write()).unwrap();
        assert_eq!(restored.phase,Phase::Ready);
        assert!(restored.paused);
        assert_eq!(conductor_action(Some(&restored),Conductor::Seated,Hand::Main,true,true),Reject);
        assert_eq!(conductor_action(Some(&restored),Conductor::Seated,Hand::Main,true,false),Resume);
        assert_eq!(conductor_action(Some(&restored),Conductor::Seated,Hand::Off,false,false),Pass);
        assert_eq!(conductor_action(Some(&restored),Conductor::Burner,Hand::Main,true,true),Resume);
        assert!(restored.resume());
        assert!(!restored.resume());
        assert_eq!(conductor_action(Some(&restored),Conductor::Seated,Hand::Main,false,false),Remove);
        restored.paused = true;
        restored.phase = Phase::Done;
        assert_eq!(conductor_action(Some(&restored),Conductor::Burner,Hand::Main,false,false),Remove);
        assert!(!restored.resume());
        let mut legacy = restored.write();
        legacy.remove(&"Paused".into());
        assert!(!Runtime::read(&legacy).unwrap().paused);
        legacy.insert("Paused".into(),Tag::Byte(2));
        assert!(Runtime::read(&legacy).is_none());
    }

    #[test]
    fn acknowledged_control_hook_persists_pause_in_real_level_attachment() {
        use mod_api::testing::FakeHost;
        mod_api::__private::part_tests::game_thread();
        let _phase = mod_api::__private::PhaseOwner::scope(mod_api::__private::ModPhase::World);
        const DIM: &str = "rail_qa_529_persist_manual_takeover";
        let mut host = FakeHost::new();
        let program = Schedule {
            entries: vec![Entry::new(Instr::Go("Dock".into()))], cyclic: true, progress: 0
        };
        let mut active = Runtime::new(program.clone(), false);
        active.phase = Phase::Transit(46);
        save_state(&mut host, &HashMap::from([(33,active),(34,Runtime::new(program,true))]));
        manual_takeover(&mut host,DIM,33);
        unload(DIM); // discard the in-memory map, not the level attachment
        assert!(ensure(&mut host,DIM));
        {
            let g = runtimes();
            assert!(g[DIM][&33].paused);
            assert_eq!(g[DIM][&33].phase,Phase::Ready);
            assert!(!g[DIM][&34].paused);
            assert!(g[DIM][&34].automatic);
        }
        unload(DIM);
    }

}

#[cfg(test)]
mod parcel_tests {
    use super::*;
    #[test]
    fn parcel_instructions_survive_saving_and_keep_their_conditions() {
        let mut s=Schedule::default();
        s.entries=vec![Entry::new(Instr::Deliver),Entry::new(Instr::Fetch("Порт *".into())),Entry::new(Instr::Title("x".into()))];
        assert_eq!(s.entries[0].conditions,vec![vec![Condition::Delay(5,1)]]);
        assert!(s.entries[2].conditions.is_empty());
        assert_eq!(Schedule::read(&s.nbt()),Some(s.clone()));
        assert_eq!(Schedule::unwire(&s.wire()),Some(s));
    }
}
