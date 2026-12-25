//! Create 6.0.10-280 (MIT): ScheduleRuntime.submitPredictions, predictForEntry,
//! estimateStayDuration, createPrediction; GlobalTrainDisplayData.refresh and prepare.
use super::*;

const TBD: i32 = -1;
const INVALID: i32 = -2;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Arrival {
    pub ticks: i32,
    pub name: String,
    pub title: String,
    pub destination: String,
}

// Trains are collected by dimension but the original destination query searches
// all loaded railway graphs. Names may legitimately be shared across dimensions.
type Timetable = HashMap<String, Vec<Arrival>>;
static PREDICTIONS: LazyLock<Mutex<HashMap<String, Timetable>>> = LazyLock::new(Default::default);

pub(super) fn unload(dim: &str) {
    PREDICTIONS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(dim);
}
pub(super) fn publish(dim: &str, now: Timetable) {
    PREDICTIONS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(dim.to_owned(), now);
}
fn time_sort(ticks: i32) -> i32 {
    if ticks == TBD {
        i32::MAX
    } else if ticks < 200 {
        0
    } else {
        ticks
    }
}
pub(crate) fn prepare(filter: &str, max: usize) -> Vec<Arrival> {
    let cache = PREDICTIONS.lock().unwrap_or_else(|e| e.into_inner());
    let mut rows = cache
        .values()
        .flat_map(|d| d.iter())
        .filter(|(target, _)| package::glob_matches(filter, target))
        .flat_map(|(_, rows)| rows)
        .collect::<Vec<_>>();
    rows.sort_by(|a, b| {
        time_sort(a.ticks)
            .cmp(&time_sort(b.ticks))
            .then_with(|| a.name.encode_utf16().cmp(b.name.encode_utf16()))
    });
    rows.into_iter().take(max).cloned().collect()
}

fn estimate(rt: &Runtime, index: usize) -> i32 {
    let index = if index >= rt.schedule.entries.len() {
        if rt.schedule.cyclic {
            0
        } else {
            return INVALID;
        }
    } else {
        index
    };
    rt.schedule.entries[index]
        .conditions
        .iter()
        .find_map(|and| {
            and.iter().try_fold(0i32, |sum, c| {
                if let Condition::Delay(..) = c {
                    Some(sum.saturating_add(c.ticks()?.min(i32::MAX as u64) as i32))
                } else {
                    None
                }
            })
        })
        .unwrap_or(INVALID)
}
fn title(rt: &Runtime, index: usize, override_: &str) -> String {
    let size = rt.schedule.entries.len();
    if index >= size && !rt.schedule.cyclic {
        return " ".into();
    }
    if !override_.trim().is_empty() {
        return override_.into();
    }
    (1..size)
        .find_map(|i| {
            let Instr::Go(filter) = &rt.schedule.entries[(i + index) % size].instr else {
                return None;
            };
            Some(filter.replace('*', "").trim().to_owned())
        })
        .unwrap_or_default()
}
fn push(
    rows: &mut Timetable,
    rt: &Runtime,
    index: usize,
    override_: &str,
    name: &str,
    destination: &str,
    ticks: i32,
) {
    if ticks == INVALID {
        return;
    }
    rows.entry(destination.to_owned())
        .or_default()
        .push(Arrival {
            ticks,
            name: name.into(),
            title: title(rt, index, override_),
            destination: destination.into(),
        });
}
fn upcoming(
    rows: &mut Timetable,
    rt: &Runtime,
    index: usize,
    override_: &str,
    name: &str,
    accumulated: i32,
) -> i32 {
    let Instr::Go(filter) = &rt.schedule.entries[index].instr else {
        return accumulated;
    };
    let stay = estimate(rt, index);
    if accumulated < 0 {
        push(rows, rt, index, override_, name, filter, accumulated);
        return accumulated.min(stay);
    }
    let at = rt
        .transit
        .observed(index)
        .map_or(TBD, |ticks| accumulated.saturating_add(ticks));
    push(rows, rt, index, override_, name, filter, at);
    if stay == INVALID {
        INVALID
    } else if at == TBD {
        TBD
    } else {
        at.saturating_add(stay)
    }
}

fn route_time(n: train::ProjectedTravel, observed: Option<i32>) -> Option<i32> {
    let train::RouteProgress { remaining, started } = n.distance;
    if !remaining.is_finite() || remaining < 0. || !n.speed.is_finite() || n.speed <= 0. {
        return None;
    }
    let fallback = ((remaining / n.speed) as i32).saturating_mul(2);
    Some(
        match observed.filter(|_| started > 0. && started.is_finite()) {
            Some(previous) => {
                let measured = (f64::from(previous as f32) * (remaining / started).clamp(0., 1.))
                    as f32 as i32;
                ((i64::from(fallback) + i64::from(measured)) / 2) as i32
            }
            None => fallback,
        },
    )
}

pub(super) fn collect(
    rows: &mut Timetable,
    rt: &Runtime,
    t: &train::TrainSnapshot,
    stations: &[network::StationTarget],
) {
    if rt.paused || t.derailed || t.wheels.is_empty() || t.manually_controlled || matches!(rt.phase, Phase::Done)
    {
        return;
    }
    let size = rt.schedule.entries.len();
    let index = rt.index;
    if index >= size {
        return;
    }
    let name_of = |id| {
        stations
            .iter()
            .find(|s| s.id == id)
            .map(|p| p.name.as_str())
    };
    let title_initial = &rt.title;
    let mut time = 0;
    if let Phase::Waiting { station, .. } = rt.phase {
        if let Some(name) = t.station.filter(|&id| id == station).and_then(name_of) {
            push(rows, rt, index, title_initial, &t.name, name, 0);
            time = estimate(rt, index);
        } else {
            return;
        }
    } else if let Phase::Transit(id) = rt.phase {
        if t.destination != Some(id) {
            return;
        } // Do not show stale transits during a retarget.
        if let Some(destination) = name_of(id) {
            let transit = t
                .navigation
                .and_then(|n| route_time(n, rt.transit.observed(index)))
                .unwrap_or(TBD);
            push(
                rows,
                rt,
                index,
                title_initial,
                &t.name,
                destination,
                transit,
            );
            let stay = estimate(rt, index);
            time = if stay == INVALID {
                INVALID
            } else if transit == TBD {
                TBD
            } else {
                transit.saturating_add(stay)
            };
        } else {
            return;
        }
    } else {
        // Create predicts this pending entry for the board but does not consume
        // its time from the upcoming loop until genuinely navigating.
        upcoming(rows, rt, index, title_initial, &t.name, time);
    }
    let mut title: &str = title_initial;
    for i in 1..size {
        let next = (index + i) % size;
        if next == 0 && !rt.schedule.cyclic {
            break;
        }
        if let Instr::Title(s) = &rt.schedule.entries[next].instr {
            title = s;
            continue;
        }
        time = upcoming(rows, rt, next, title, &t.name, time);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn train() -> train::TrainSnapshot {
        train::TrainSnapshot {
            home: true,
            id: 1,
            name: "Голубой".into(),
            speed: 0.,
            derailed: false,
            wheels: vec![network::EdgePosition {
                graph: 12,
                nodes: [[0, 0, 0], [16, 0, 0]],
                distance: 0.5,
            }],
            station: None,
            destination: None,
            navigation: None,
            passengers: 0,
            manually_controlled: false,
            conductor: true,
            conductor_sides: [true, true],
            route: vec![],
            trail: vec![],
            gaps: vec![],
            cargo: vec![],
        }
    }
    fn station(id: u128, name: &str) -> network::StationTarget {
        network::StationTarget {
            id,
            name: name.into(),
            block: IVec3::ZERO,
            track: IVec3::Z,
            front: true,
        }
    }
    fn runtime(cyclic: bool, wait: Vec<Vec<Condition>>) -> Runtime {
        Runtime::new(
            Schedule {
                entries: vec![
                    Entry {
                        instr: Instr::Go("Гавань *".into()),
                        conditions: wait,
                    },
                    Entry::new(Instr::Title("Экспресс".into())),
                    Entry {
                        instr: Instr::Go("Депо *".into()),
                        conditions: vec![vec![Condition::Delay(1, 1)]],
                    },
                ],
                cyclic,
                progress: 0,
            },
            false,
        )
    }
    #[test]
    fn current_projection_uses_real_arc_progress_and_observations() {
        let mut rt = runtime(true, vec![vec![Condition::Delay(5, 1)]]);
        rt.phase = Phase::Transit(11);
        for _ in 0..500 {
            rt.transit.tick()
        }
        rt.transit.arrived(0);
        rt.transit.start();
        for _ in 0..620 {
            rt.transit.tick()
        }
        rt.transit.arrived(2);
        let mut t = train();
        let geo = train::ProjectedTravel {
            distance: train::RouteProgress {
                remaining: 90.5,
                started: 181.,
            },
            speed: 0.75,
        };
        t.navigation = Some(geo);
        t.destination = Some(11);
        let stations = [station(11, "Гавань Север")];
        let mut table = HashMap::new();
        collect(&mut table, &rt, &t, &stations);
        assert_eq!(table["Гавань Север"][0].ticks, (240 + 250) / 2);
        assert_eq!(table["Гавань Север"][0].title, "Депо");
        assert_eq!(table["Депо *"][0].ticks, 245 + 100 + 620);
        assert_eq!(table["Депо *"][0].title, "Экспресс");
        t.navigation = None;
        table.clear();
        collect(&mut table, &rt, &t, &stations);
        assert_eq!(table["Гавань Север"][0].ticks, TBD);
        assert_eq!(table["Депо *"][0].ticks, TBD);
        t.navigation = Some(geo);
        t.destination = Some(12);
        table.clear();
        collect(&mut table, &rt, &t, &stations);
        assert!(table.is_empty()); // invalid target id, do not reuse the old route
        t.destination = Some(11);
        collect(&mut table, &rt, &t, &[]);
        assert!(table.is_empty()); // station vanished from the registered graph
    }
    #[test]
    fn unknown_motion_and_unpredictable_wait_are_not_guessed_or_conflated() {
        let stop = [station(11, "Гавань 1")];
        let mut rt = runtime(
            false,
            vec![
                vec![Condition::Powered],
                vec![Condition::Delay(5, 1), Condition::Delay(2, 0)],
            ],
        );
        assert_eq!(estimate(&rt, 0), 102);
        rt.wait(11);
        let mut t = train();
        t.station = Some(11);
        let mut table = HashMap::new();
        collect(&mut table, &rt, &t, &stop);
        assert_eq!(table["Гавань 1"][0].ticks, 0);
        assert_eq!(table["Депо *"][0].ticks, TBD);
        rt.schedule.entries[0].conditions.pop();
        assert_eq!(estimate(&rt, 0), INVALID);
        table.clear();
        collect(&mut table, &rt, &t, &stop);
        assert_eq!(table["Гавань 1"][0].ticks, 0);
        assert!(!table.contains_key("Депо *"));
        for phase in [
            Phase::Done,
            Phase::Waiting {
                station: 99,
                and: vec![],
            },
        ] {
            rt.phase = phase;
            table.clear();
            collect(&mut table, &rt, &t, &stop);
            assert!(table.is_empty());
        }
    }
    #[test]
    fn actual_schedule_unknown_row_is_eligible_but_paused_invalid_empty_or_unmatched_is_not() {
        let owner = "qa_exact_board_criterion_67a";
        let name = "QA schedule 67a";
        let emitted =
            |filter, max| crate::displaylink::summary_emits_prediction_for_test(filter, max);
        let mut t = train();
        let mut rt = Runtime::new(
            Schedule {
                entries: vec![Entry::new(Instr::Go(name.into()))],
                cyclic: true,
                progress: 0,
            },
            false,
        );
        let mut table = HashMap::new();
        collect(&mut table, &rt, &t, &[]);
        assert_eq!(table[name][0].ticks, TBD);
        publish(owner, table);
        assert!(emitted(name, 2));
        assert!(!emitted(name, 0)); // board has no capacity for a matching row
        assert!(!emitted("Qa schedule 67a", 2)); // no match; padding only
        for mode in 0..5 {
            t.manually_controlled = mode == 0;
            t.derailed = mode == 1;
            if mode == 2 {
                t.wheels.clear();
            }
            if mode >= 3 {
                t = train();
            }
            if mode == 3 {
                rt.phase = Phase::Done;
            }
            if mode == 4 {
                rt.phase = Phase::Ready;
                rt.schedule.entries.clear();
            }
            let mut table = HashMap::new();
            collect(&mut table, &rt, &t, &[]);
            publish(owner, table);
            assert!(!emitted(name, 2));
        }
        unload(owner);
    }

    #[test]
    fn global_board_filters_then_sorts_now_by_name_and_unknown_last() {
        let row = |name: &str, ticks| Arrival {
            ticks,
            name: name.into(),
            title: String::new(),
            destination: "Юг 1".into(),
        };
        let k = "station_board_predictions_unique_fixture";
        let a = vec![row("Б", 0), row("А", 199), row("В", TBD), row("Я", 200)];
        publish(
            k,
            HashMap::from([
                ("Юг 1".into(), a),
                ("Север".into(), vec![row("лишнее", 0)]),
                ("юг 1".into(), vec![row("нижний регистр", 0)]),
            ]),
        );
        assert_eq!(
            prepare("Юг *", 3)
                .iter()
                .map(|a| &*a.name)
                .collect::<Vec<_>>(),
            ["А", "Б", "Я"]
        );
        assert_eq!(prepare("Юг 1", 10).len(), 4); // same-spelled actual platforms are not deduplicated.
        assert_eq!(prepare("юг 1", 10).len(), 1); // original case-sensitive Glob.
        unload(k);
        assert!(prepare("Юг *", 3).is_empty());
    }
}
