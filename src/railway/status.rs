//! Create 6.0.10 TrackPlacement.clientTick (the in-world action bar, not the
//! separate smooth-curve tooltip). No text is written on aim loss and no
//! foreign overlay is replaced simply because this player is holding track.
use super::*;
use mod_api::Text;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Funding {
    Enough,
    MissingTrack,
    MissingPavement,
}
impl Funding {
    pub(super) fn measured(required: [u32; 2], have: [u32; 2]) -> Self {
        if have[0] < required[0] {
            Self::MissingTrack
        } else if have[1] < required[1] {
            Self::MissingPavement
        } else {
            Self::Enough
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Line {
    Valid,
    Same,
    Deny(&'static str),
}
impl Line {
    fn text(self) -> Text {
        let (key, color) = match self {
            Self::Valid => ("valid_connection", "green"),
            Self::Same => ("second_point", "white"),
            Self::Deny(k) => (k, "red"),
        };
        let mut t = Text::translate(format!("create.track.{key}"), vec![]);
        t.style.color = Some(color.into());
        t
    }
}
/// Clear, proven target only. For server-only placement support or geometry
/// awaiting a matching quote do not guess a green/checkmark. For an already
/// installed target track the two exact clicked shapes determine solve errors.
pub(super) fn classify(
    a: End,
    b: End,
    original: bool,
    known_target: bool,
    solved: Result<(), &'static str>,
    funding: Option<Funding>,
) -> Option<Line> {
    if a.pos == b.pos {
        return Some(Line::Same);
    }
    if a.pos.as_dvec3().distance_squared(b.pos.as_dvec3()) > f64::from(cfg::MAX_TRACK_PLACEMENT_LENGTH.get()).powi(2) {
        return Some(Line::Deny("too_far"));
    }
    if !original {
        return Some(Line::Deny("original_missing"));
    }
    if let Some(f) = funding {
        return match f {
            Funding::Enough => Some(Line::Valid),
            Funding::MissingTrack => Some(Line::Deny("not_enough_tracks")),
            Funding::MissingPavement => Some(Line::Deny("not_enough_pavement")),
        };
    }
    if !known_target {
        return None;
    }
    let key = solved.err()?;
    match key {
        "too_sharp"
        | "too_steep"
        | "ascending_s_curve"
        | "slope_turn"
        | "opposing_slopes"
        | "leave_slope_ascending"
        | "leave_slope_descending"
        | "perpendicular"
        | "turn_90" => Some(Line::Deny(key)),
        _ => None,
    }
}
#[derive(Default)]
struct Owned {
    last: Option<Text>,
    pending: Option<Line>,
}
impl Owned {
    /// Only refresh a native 60-tick overlay we actually posted; on a free
    /// bar it is safe to start. A different current component (including
    /// style/children) owns the bar. No clear/restore after aim is lost.
    fn allowed(&mut self, current: Option<&Text>, wanted: Line) -> Option<Text> {
        if current.is_some() && current != self.last.as_ref() {
            self.last = None;
            return None;
        }
        Some(wanted.text())
    }
}
static STATE: LazyLock<Mutex<Owned>> = LazyLock::new(Default::default);
pub(crate) fn clear() {
    *STATE.lock().unwrap() = Default::default();
}
pub(super) fn queue(line: Option<Line>) {
    STATE.lock().unwrap().pending = line;
}
pub(crate) fn flush(h: &mut dyn ClientHost) {
    flush_with(h, &STATE);
}
fn flush_with(h: &mut dyn ClientHost, state: &Mutex<Owned>) {
    let Some(wanted) = state.lock().unwrap().pending.take() else {
        return;
    };
    if !h.playing() || h.is_paused() || h.mod_screen().is_some() {
        return;
    }
    let Some(titles) = h.client_session().client_titles() else {
        return;
    };
    let Some(line) = state
        .lock()
        .unwrap()
        .allowed(titles.action_bar.as_ref(), wanted)
    else {
        return;
    };
    if h.show_action_bar(line.clone()).is_ok() {
        state.lock().unwrap().last = Some(line);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn endpoint(x: i32) -> End {
        End::from(IVec3::new(x, 1, 0), "xo", DVec3::X).unwrap()
    }
    #[test]
    fn actual_geometry_scope_original_first_failure_and_paid_status() {
        let (a, b) = (endpoint(0), endpoint(4));
        assert_eq!(
            classify(a, a, false, true, Err("original_missing"), None),
            Some(Line::Same)
        );
        assert_eq!(
            classify(a, endpoint(33), false, true, Ok(()), None),
            Some(Line::Deny("too_far"))
        );
        assert_eq!(
            classify(a, b, false, true, Ok(()), None),
            Some(Line::Deny("original_missing"))
        );
        assert_eq!(classify(a, b, true, false, Err("too_sharp"), None), None);
        assert_eq!(
            classify(a, b, true, true, Err("too_sharp"), None),
            Some(Line::Deny("too_sharp"))
        );
        assert_eq!(classify(a, b, true, true, Ok(()), None), None);
        for (have, want) in [
            ([2, 0], Line::Deny("not_enough_tracks")),
            ([3, 13], Line::Deny("not_enough_pavement")),
            ([3, 14], Line::Valid),
        ] {
            assert_eq!(
                classify(
                    a,
                    b,
                    true,
                    true,
                    Ok(()),
                    Some(Funding::measured([3, 14], have))
                ),
                Some(want)
            );
        }
        for (k, line, color) in [
            ("valid_connection", Line::Valid, "green"),
            ("second_point", Line::Same, "white"),
            ("too_steep", Line::Deny("too_steep"), "red"),
        ] {
            let mut t = Text::translate(format!("create.track.{k}"), vec![]);
            t.style.color = Some(color.into());
            assert_eq!(line.text(), t);
        }
    }
    #[test]
    fn owned_message_refreshes_each_tick_without_touching_other_sessions_or_styles() {
        let mut own = Owned::default();
        let first = own.allowed(None, Line::Valid).unwrap();
        own.last = Some(first.clone());
        for _ in 0..70 {
            assert_eq!(own.allowed(Some(&first), Line::Valid), Some(first.clone()));
        }
        let mut other = first.clone();
        other.style.color = Some("red".into());
        assert!(own.allowed(Some(&other), Line::Same).is_none());
        assert!(own.allowed(Some(&first), Line::Valid).is_none()); // attribution is gone
        let foreign = Text::literal("now playing");
        assert!(own.allowed(Some(&foreign), Line::Deny("too_far")).is_none());
        let current = own.allowed(None, Line::Same).unwrap();
        assert_eq!(current, Line::Same.text());
        assert!(own.pending.is_none()); // no deferred clear or empty write
    }

    #[derive(Default)]
    struct Game {
        bar: Option<Text>,
        playing: bool,
        paused: bool,
        screen: bool,
        session: bool,
        writes: Vec<Text>,
    }
    impl Host for Game {}
    mod_api::impl_host_areas!(Game);
    impl ClientHost for Game {}
    mod_api::impl_client_host_areas!(Game, except(client_input, client_view, services, screens));
    impl mod_api::prelude::ServicesClientHost for Game {
        fn client_session(&self) -> &dyn mod_api::ClientSession {
            self
        }
    }
    impl mod_api::prelude::ClientInputClientHost for Game {
        fn playing(&self) -> bool {
            self.playing
        }
    }
    impl mod_api::prelude::ClientViewClientHost for Game {
        fn is_paused(&self) -> bool {
            self.paused
        }
        fn show_action_bar(&mut self, line: Text) -> Result<(), mod_api::text::TextFormError> {
            self.bar = Some(line.clone());
            self.writes.push(line);
            Ok(())
        }
    }
    impl mod_api::prelude::ScreensClientHost for Game {
        fn mod_screen(&self) -> Option<&str> {
            self.screen.then_some("menu")
        }
    }
    impl mod_api::ClientSession for Game {
        fn client_titles(&self) -> Option<mod_api::ClientTitles> {
            self.session
                .then(|| mod_api::ClientTitles::new(None, None, self.bar.clone()))
        }
    }
    #[test]
    fn sdk_action_bar_dispatch_refreshes_once_per_tick_keeps_foreign_prompt_and_never_sends_clear()
    {
        let mut g = Game {
            playing: true,
            session: true,
            ..Default::default()
        };
        let held = Mutex::new(Owned::default());
        let tick = |game: &mut Game, line: Option<Line>| {
            held.lock().unwrap().pending = line;
            flush_with(game, &held);
        };
        tick(&mut g, Some(Line::Valid));
        tick(&mut g, Some(Line::Valid));
        assert_eq!(g.writes, vec![Line::Valid.text(), Line::Valid.text()]);
        tick(&mut g, Some(Line::Same));
        assert_eq!(g.bar, Some(Line::Same.text()));
        tick(&mut g, None);
        assert_eq!(g.writes.len(), 3);
        assert_eq!(g.bar, Some(Line::Same.text()));
        let external = Text::translate("gui.radio_other_message", vec![]);
        g.bar = Some(external.clone());
        tick(&mut g, Some(Line::Deny("too_far")));
        assert_eq!(g.writes.len(), 3);
        assert_eq!(g.bar, Some(external));
        g.bar = None;
        g.paused = true;
        tick(&mut g, Some(Line::Valid));
        g.paused = false;
        g.screen = true;
        tick(&mut g, Some(Line::Valid));
        g.screen = false;
        g.session = false;
        tick(&mut g, Some(Line::Valid));
        g.session = true;
        g.playing = false;
        tick(&mut g, Some(Line::Valid));
        assert_eq!(g.writes.len(), 3);
        g.playing = true;
        tick(&mut g, Some(Line::Deny("not_enough_tracks")));
        assert_eq!(g.writes.len(), 4);
    }
}
