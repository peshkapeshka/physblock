//! Create 6.0.10-280 (MIT): TrainStatusDisplaySource.provideLine,
//! ScheduleRuntime.getWaitingStatus, and the nine original wait conditions.
use super::*;
use crate::displaylink::{join, tr_json};

static LINES: LazyLock<Mutex<HashMap<String,HashMap<IVec3,String>>>> = LazyLock::new(Default::default);

pub(crate) fn line(dim: &str, at: IVec3) -> Option<String> {
    LINES.lock().unwrap_or_else(|e| e.into_inner()).get(dim)?.get(&at).cloned()
}
pub(super) fn unload(dim: &str) {
    LINES.lock().unwrap_or_else(|e| e.into_inner()).remove(dim);
}
pub(super) fn publish(h: &dyn Host, l: LevelRef, dim: &str, now: HashMap<IVec3,String>) {
    let changed = {
        let mut g = LINES.lock().unwrap_or_else(|e| e.into_inner());
        let old = g.entry(dim.to_owned()).or_default();
        let changed: HashSet<_> = old.keys().chain(now.keys()).copied()
            .filter(|key| old.get(key) != now.get(key)).collect();
        *old = now;
        changed
    };
    for at in changed { crate::displaylink::notify_gatherers(h, dim, l, at); }
}

fn trans(s: &str, args: &[String]) -> String { tr_json(&format!("create.{s}"), args) }
fn time_left(ticks: u64) -> String {
    let minutes = ticks >= 1200;
    let n = if minutes { ticks / 1200 } else { ticks.div_ceil(100) * 5 };
    let unit = match (minutes,n) {
        (true,1) => "generic.daytime.minute", (true,_) => "generic.unit.minutes",
        (false,1) => "generic.daytime.second", (false,_) => "generic.unit.seconds",
    };
    join(&[format!("{n} "), trans(unit, &[])])
}

fn threshold(found: u64, target: u32, op: u8, unit: &str) -> String {
    let goal = match op { 0 => i64::from(target)+1, 1 => (i64::from(target)-1).max(0), _ => i64::from(target) };
    trans("schedule.condition.threshold.status", &[found.to_string(),goal.to_string(),
        trans(&format!("schedule.condition.threshold.{unit}"), &[])])
}

fn clock(hour: u8, minute: u8, rotation: u8, day: i64) -> String {
    let rotation = [24000,12000,6000,4000,3000,2000,1000,750,500,250][usize::from(rotation)];
    let target = (((i64::from(hour)+18)%24)*1000 + (i64::from(minute)*1000+59)/60) % rotation;
    let wait = (target - day.rem_euclid(rotation)).rem_euclid(rotation);
    let depart = (day.rem_euclid(24000) + wait)%24000;
    let h=(depart/1000+6)%24;
    let m=depart%1000*60/1000;
    let h12=if h%12==0 {12} else{h%12};
    join(&[trans("schedule.condition.time_of_day.status",&[]),
        trans("schedule.condition.time_of_day.digital_format",&[
            h12.to_string(), h.to_string(), format!("{m:02}"),
            trans(if h>11 {"generic.daytime.pm"} else {"generic.daytime.am"}, &[]),
        ])])
}

pub(super) fn render(rt: &Runtime, present: Option<u128>, manual: bool, passengers: usize, day: Option<i64>, now: i64) -> Option<String> {
    if rt.paused || manual || (!rt.schedule.cyclic && rt.index+1==rt.schedule.entries.len()) {return None;}
    let Phase::Waiting{station,and}= &rt.phase else{return None;};
    if present != Some(*station) {return None;}
    let (progress,elapsed) = *and.first()?;
    let condition=rt.schedule.entries.get(rt.index)?.conditions.first()?.get(progress)?;
    Some(match condition {
        Condition::Delay(..) => trans("schedule.condition.delay.status",
            &[time_left(condition.ticks()?.saturating_sub(elapsed))]),
        Condition::Idle(..) => {
            let idle=rt.cargo.map_or(0,|(_,at)| now.saturating_sub(at).max(0) as u64);
            trans("schedule.condition.idle.status", &[time_left(condition.ticks()?.saturating_sub(idle))])
        }
        Condition::Time(h,m,r) => clock(*h,*m,*r,day?),
        Condition::Passengers(n,_) => trans("schedule.condition.player_count.status",
            &[passengers.to_string(),n.to_string()]),
        Condition::Powered => trans("schedule.condition.powered.status",&[]),
        Condition::Unloaded => trans("schedule.condition.unloaded.status",&[]),
        Condition::Link(..) => trans("schedule.condition.redstone_link.status",&[]),
        Condition::Item(n,op,stacks,_) => threshold(rt.snapshot?,*n,*op,if *stacks{"stacks"}else{"items"}),
        Condition::Fluid(n,op,_) => threshold(rt.snapshot?,*n,*op,"buckets"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn waiting(condition: Condition) -> Runtime {
        let e=Entry{instr:Instr::Go("Central".into()),conditions:vec![vec![condition],vec![Condition::Powered]]};
        let mut rt=Runtime::new(Schedule{entries:vec![e],cyclic:true,progress:0},false);
        rt.wait(82);
        rt
    }
    #[test]
    fn status_is_only_for_the_docked_active_schedule_and_first_condition_column() {
        let mut rt=waiting(Condition::Passengers(3,true));
        let show=|rt:&Runtime| render(rt,Some(82),false,2,Some(0),0);
        let expected=trans("schedule.condition.player_count.status",&["2".into(),"3".into()]);
        assert_eq!(show(&rt),Some(expected.clone()));
        assert_eq!(render(&rt,Some(83),false,2,None,0),None);
        assert_eq!(render(&rt,Some(82),true,2,None,0),None);
        rt.schedule.cyclic=false;
        assert_eq!(show(&rt),None);
        rt.schedule.entries.push(Entry::new(Instr::Go("Depot".into())));
        assert_eq!(show(&rt),Some(expected));
        if let Phase::Waiting{and,..}=&mut rt.phase {and[0].0=1;} else {panic!()}
        assert_eq!(show(&rt),None); // second OR column is not substituted.
        rt.phase=Phase::Ready;
        assert_eq!(show(&rt),None);
    }
    #[test]
    fn waiting_status_uses_original_rounding_and_real_sample_not_an_invented_zero() {
        let f=|rt:&Runtime|render(rt,Some(82),false,0,Some(17999),0);
        let timed=waiting(Condition::Delay(1199,0));
        assert_eq!(f(&timed),Some(trans("schedule.condition.delay.status",&[join(&["60 ".into(),trans("generic.unit.seconds",&[])])])));
        assert_eq!(time_left(1200),join(&["1 ".into(),trans("generic.daytime.minute",&[])]));
        assert_eq!(time_left(100),join(&["5 ".into(),trans("generic.unit.seconds",&[])]));
        let clocked=waiting(Condition::Time(0,0,0));
        let c=f(&clocked).unwrap();
        assert!(c.contains("digital_format") && c.contains("daytime.am") && c.contains("12"));
        let mut items=waiting(Condition::Item(3,0,true,None));
        assert_eq!(f(&items),None);
        items.snapshot=Some(2);
        assert_eq!(f(&items),Some(threshold(2,3,0,"stacks")));
        let restored=Runtime::read(&items.write()).unwrap();
        assert_eq!(f(&restored),f(&items));
        let mut fluid=waiting(Condition::Fluid(0,1,None));fluid.snapshot=Some(0);
        let text=f(&fluid).unwrap();
        assert!(text.contains("threshold.buckets") && !text.contains("-1"));
    }
}
