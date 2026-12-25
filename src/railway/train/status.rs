//! Create 6.0.10 (MIT): TrainStatus — сообщения владельцу поезда в чат, не больше трёх за раз
//! и без повторов, пока причина не ушла.
use super::*;

struct Line {
    key: &'static str,
    args: Vec<String>,
    good: bool,
}

#[derive(Default)]
struct Status {
    navigation: bool,
    track: bool,
    conductor: bool,
    /// `StatusMessage`: одно сообщение — несколько строк.
    queued: Vec<Vec<Line>>,
    /// После загрузки мира пассажиры появляются не сразу: до этого машиниста не ищут.
    seen: bool,
    waited: u32,
    dim: String,
    owner: u128,
    name: String,
}

static ALL: LazyLock<Mutex<HashMap<u128, Status>>> = LazyLock::new(Default::default);

fn with<T>(id: u128, f: impl FnOnce(&mut Status) -> T) -> T {
    f(ALL.lock().unwrap_or_else(|e| e.into_inner()).entry(id).or_default())
}

impl Status {
    fn add(&mut self, lines: Vec<Line>) {
        self.queued.push(lines);
        if self.queued.len() > 3 {
            self.queued.remove(0);
        }
    }

    fn show(&mut self, key: &'static str, good: bool, arg: Option<String>) {
        self.add(vec![Line { key, args: arg.into_iter().collect(), good }]);
    }
}

/// `failedNavigation`, `failedNavigationNoTarget`, `failedPackageNoTarget`.
pub(crate) fn failed_navigation(id: u128, key: &'static str, arg: Option<String>) {
    with(id, |s| {
        if !std::mem::replace(&mut s.navigation, true) {
            s.show(key, false, arg);
        }
    });
}

pub(crate) fn successful_navigation(id: u128) {
    with(id, |s| {
        if std::mem::take(&mut s.navigation) {
            s.show("navigation_success", true, None);
        }
    });
}

pub(crate) fn found_conductor(id: u128) {
    with(id, |s| {
        if std::mem::take(&mut s.conductor) {
            s.show("found_driver", true, None);
        }
    });
}

/// `missingConductor`; `opposite` — `missingCorrectConductor`.
pub(crate) fn missing_conductor(id: u128, opposite: bool) {
    with(id, |s| {
        if !std::mem::replace(&mut s.conductor, true) {
            s.show(if opposite { "opposite_driver" } else { "missing_driver" }, false, None);
        }
    });
}

pub(crate) fn manual_controls(id: u128) {
    with(id, |s| s.show("paused_for_manual", true, None));
}

/// `failedMigration`, `doublePortal`, `endOfTrack`: общий признак `track`.
pub(crate) fn track_problem(id: u128, key: &'static str) {
    with(id, |s| {
        if !std::mem::replace(&mut s.track, true) {
            s.show(key, false, None);
        }
    });
}

pub(crate) fn successful_migration(id: u128) {
    with(id, |s| {
        if std::mem::take(&mut s.track) {
            s.show("back_on_track", true, None);
        }
    });
}

pub(crate) fn track_ok(id: u128) {
    with(id, |s| s.track = false);
}

pub(crate) fn new_schedule(id: u128) {
    with(id, |s| (s.navigation, s.conductor) = (false, false));
}

/// `TrainStatus.crash`: где искать каждый кусок поезда.
pub(super) fn crash(t: &Train, dim: &str) {
    let mut lines = vec![Line { key: "collision", args: vec![], good: false }];
    let mut seen: Vec<String> = vec![];
    for a in t.cars.iter().flat_map(|c| &c.axles) {
        let (place, at) = match super::super::portal::linked(dim).filter(|_| !network::home_at(a.contact)) {
            Some(o) => (o, network::convert(a.contact, dim, o)),
            None => (dim, a.contact),
        };
        if seen.iter().any(|d| d == place) {
            continue;
        }
        seen.push(place.to_owned());
        let at = at.floor().as_ivec3();
        lines.push(Line { key: "collision.where", args: vec![place.to_owned(), format!("{}, {}, {}", at.x, at.y, at.z)], good: false });
    }
    with(t.id, |s| s.add(lines));
}

/// Имя и владелец — для вывода (зовётся, пока поезд под рукой).
fn describe(dim: &str) {
    let trains: Vec<(u128, u128, String)> = db().get(dim).into_iter().flat_map(|l| l.trains.values()).map(|t| (t.id, t.owner, t.name.clone())).collect();
    let mut all = ALL.lock().unwrap_or_else(|e| e.into_inner());
    for (id, owner, name) in trains {
        if let Some(s) = all.get_mut(&id).filter(|s| !s.queued.is_empty()) {
            (s.owner, s.name, s.dim) = (owner, name, dim.to_owned());
        }
    }
}

/// `tick`: раздать накопленное.
pub(super) fn tick(h: &mut dyn ServerHost, dim: &str) {
    describe(dim);
    let ready: Vec<(u128, String, Vec<Vec<Line>>)> = {
        let mut all = ALL.lock().unwrap_or_else(|e| e.into_inner());
        all.values_mut().filter(|s| s.dim == dim && !s.queued.is_empty() && h.player(s.owner).is_some()).map(|s| (s.owner, s.name.clone(), std::mem::take(&mut s.queued))).collect()
    };
    let paint = |t: mod_api::Text, color: u32| {
        let mut style = mod_api::text::TextStyle::default();
        style.color = Some(format!("#{color:06X}"));
        t.with_style(style)
    };
    for (owner, name, messages) in ready {
        let Some(p) = h.player(owner) else { continue };
        let head = mod_api::Text::translate("create.train.status", vec![super::name_text(&name)]);
        let _ = p.tell(h, paint(head, 0xFFAA00));
        for l in messages.into_iter().flatten() {
            let args = l.args.into_iter().map(mod_api::Text::literal).collect();
            let body = paint(mod_api::Text::translate(&format!("create.train.status.{}", l.key), args), if l.good { 0xD5ECC2 } else { 0xFFD3B4 });
            let _ = p.tell(h, paint(mod_api::Text::literal(" - "), 0xAAAAAA).append(body));
        }
    }
}

/// Есть ли машинист — каждый тик, до проверок расписания.
pub(super) fn observe(id: u128, dim: &str, conductor: bool) {
    with(id, |s| {
        if s.dim != dim {
            s.dim = dim.to_owned();
        }
        s.waited += u32::from(!s.seen);
        s.seen |= conductor || s.waited >= 100;
    });
}

pub(crate) fn conductor_known(id: u128) -> bool {
    with(id, |s| s.seen)
}

pub(super) fn unload(dim: &str) {
    ALL.lock().unwrap_or_else(|e| e.into_inner()).retain(|_, s| s.dim != dim);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn queued(id: u128) -> Vec<&'static str> {
        with(id, |s| s.queued.iter().flatten().map(|l| l.key).collect())
    }

    #[test]
    fn messages_repeat_only_after_the_cause_is_gone() {
        let id = 0xA11_0001;
        missing_conductor(id, false);
        missing_conductor(id, true);
        assert_eq!(queued(id), ["missing_driver"]);
        found_conductor(id);
        found_conductor(id);
        missing_conductor(id, true);
        assert_eq!(queued(id), ["missing_driver", "found_driver", "opposite_driver"]);
        // Не больше трёх: старые уходят.
        track_problem(id, "end_of_track");
        assert_eq!(queued(id), ["found_driver", "opposite_driver", "end_of_track"]);
        track_ok(id);
        successful_migration(id);
        assert_eq!(queued(id).len(), 3);
    }
}
