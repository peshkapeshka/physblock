//! Create 6.0.10-280 (MIT): ScheduleRuntime.setSchedule, tick,
//! destinationReached, write and read. These are observed transit ticks;
//! this module alone does not supply a departure display or an ETA.
use super::*;

#[derive(Clone, Debug, PartialEq)]
pub(super) struct TransitTimes {
    elapsed: i32,
    samples: Vec<i32>,
}

impl TransitTimes {
    pub(super) fn fresh(entries: usize) -> Self {
        Self { elapsed: 0, samples: vec![-1; entries] }
    }

    pub(super) fn read(c: &Compound, entries: usize) -> Self {
        let mut ret = Self::fresh(entries);
        if let Some(Tag::IntArray(a)) = c.get(&"TransitTimes".into())
            && a.len() == entries
            && a.iter().all(|&ticks| ticks == -1 || ticks > 0)
        {
            ret.samples.clone_from(a);
        }
        ret
    }

    pub(super) fn write(&self, c: &mut Compound) {
        c.insert("TransitTimes".into(), Tag::IntArray(self.samples.clone()));
    }

    pub(super) fn observed(&self, index: usize) -> Option<i32> {
        self.samples.get(index).copied().filter(|&ticks| ticks > 0)
    }

    pub(super) fn start(&mut self) {
        self.elapsed = 0;
    }

    pub(super) fn tick(&mut self) {
        self.elapsed = self.elapsed.saturating_add(1);
    }

    pub(super) fn arrived(&mut self, index: usize) {
        let Some(old) = self.samples.get_mut(index) else { return };
        if self.elapsed > 0 {
            // Original keeps the integer mean in ticksInTransit as well.
            if *old > 0 {
                self.elapsed = ((i64::from(*old) + i64::from(self.elapsed)) / 2) as i32;
            }
            *old = self.elapsed;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn original_transit_clock_includes_stationary_ticks_under_navigation_and_smooths_per_entry() {
        let mut transit = TransitTimes::fresh(3);
        transit.arrived(2);
        assert_eq!(transit.samples, [-1,-1,-1]);
        for _ in 0..19 { transit.tick(); }
        transit.start(); // interrupted or redirected; partial run isn't a measured arrival
        for _ in 0..48 { transit.tick(); }
        transit.arrived(1);
        transit.start();
        for _ in 0..53 { transit.tick(); }
        transit.arrived(1);
        assert_eq!(transit.samples, [-1,50,-1]);
        // Same-station instructions call destinationReached without starting
        // navigation in Create. Preserve its retained, already-smoothed sample.
        transit.arrived(2);
        assert_eq!(transit.samples, [-1,50,50]);
    }

    #[test]
    fn real_runtime_records_only_the_matching_active_navigation_and_resets_cargo_idle_on_arrival() {
        let mut h = mod_api::testing::FakeHost::new();
        let level = h.level.level();
        let mut rt = Runtime::new(Schedule { entries: vec![Entry::new(Instr::Go("Dock".into()))], cyclic:true, progress:0 },false);
        rt.phase = Phase::Transit(17);
        let mut train = train::TrainSnapshot { home:true, id:83, name:"Train".into(), speed:0., derailed:false,
            wheels:vec![], station:None, destination:Some(17), navigation:None, manually_controlled:false, conductor:true,
            conductor_sides:[true,false], route:vec![], trail:vec![], gaps:vec![], cargo:vec![], passengers:0 };
        for now in 0..15 { rt.step(&mut h,level,"fixture",&train,now,&[]); }
        assert_eq!(rt.phase,Phase::Transit(17)); // signal wait, genuine destination still exists
        train.derailed=true;
        rt.step(&mut h,level,"fixture",&train,15,&[]);
        assert_eq!(rt.transit.elapsed,15);
        train.derailed=false; train.destination=None; train.station=Some(17);
        rt.cargo=Some((42,0));
        rt.step(&mut h,level,"fixture",&train,16,&[]);
        assert!(matches!(rt.phase,Phase::Waiting{station:17,..}));
        assert_eq!(rt.cargo,None);
        assert_eq!(rt.transit.samples,[15]);
        assert_eq!(Runtime::read(&rt.write()).unwrap().transit.samples,[15]);
    }

    #[test]
    fn persisted_observations_require_same_schedule_length_and_do_not_restore_inflight_ticks() {
        let mut rt = TransitTimes::fresh(2);
        rt.tick(); rt.arrived(1);
        rt.start(); rt.tick(); rt.tick();
        let mut c = Compound::new(); rt.write(&mut c);
        let restored = TransitTimes::read(&c, 2);
        assert_eq!(restored.samples, [-1,1]);
        assert_eq!(restored.elapsed, 0);
        assert_eq!(TransitTimes::read(&c, 1), TransitTimes::fresh(1));
        assert_eq!(TransitTimes::read(&Compound::new(), 1), TransitTimes::fresh(1));
    }
}
