//! Create 6.0.10-280 (MIT): StationSummaryDisplaySource (configuration,
//! arrival-time formatting, rows and FlapDisplayLayout).
use super::*;
use crate::railway::{operations::schedule::predictions, station};

const WIDTH: f32 = 7.;
const GAP: f32 = 8.;
pub(super) const NAME_MAX: i32 = 73;
pub(super) const PLATFORM_MAX: i32 = 16;

pub(super) fn populate(host: &dyn Host, l: LevelRef, source: IVec3, cfg: &mut Compound) {
    cfg.entry("NameColumn".into()).or_insert(Tag::Int(50));
    cfg.entry("PlatformColumn".into()).or_insert(Tag::Int(3));
    if !cfg.contains_key(&"Filter".into())
        && let Some(n) = station::display_name(host, l, source)
    {
        cfg.insert("Filter".into(), Tag::String(n.as_str().into()));
    }
}

fn has_platform(cfg: &Compound) -> bool {
    string(cfg, "Filter").contains('*')
}

fn time_cells(ticks: i32) -> [String; 2] {
    const KEY: &str = "create.display_source.station_summary";
    if ticks == -1 || ticks >= 11700 {
        return [" ".into(), " ~ ".into()];
    }
    if ticks < 200 {
        return [" ".into(), tr_json(&format!("{KEY}.now"), &[])];
    }
    let mut minutes = ticks / 1200;
    let seconds = ((ticks / 20) % 60 + 14) / 15 * 15;
    let seconds = if seconds == 60 {
        minutes += 1;
        0
    } else {
        seconds
    };
    if minutes > 0 {
        [minutes.to_string(), tr_json(&format!("{KEY}.minutes"), &[])]
    } else {
        [
            " ".into(),
            tr_json(&format!("{KEY}.seconds"), &[seconds.to_string()]),
        ]
    }
}

fn platform_label(filter: &str, dest: &str) -> String {
    let mut value = dest.to_string();
    for part in filter.split('*').filter(|part| !part.is_empty()) {
        value = value.replace(part, "");
    }
    value.replace('*', "?").trim().into()
}

pub(super) fn rows(cfg: &Compound, max: usize) -> (Vec<Vec<String>>, bool) {
    let filter = string(cfg, "Filter");
    if !cfg.contains_key(&"Filter".into()) {
        return (vec![], false);
    }
    render_rows(&filter, predictions::prepare(&filter, max), max)
}

fn render_rows(
    filter: &str,
    predictions: Vec<predictions::Arrival>,
    max: usize,
) -> (Vec<Vec<String>>, bool) {
    let platform = filter.contains('*');
    // StationSummaryDisplaySource checks the selected predictions before it
    // adds empty layout padding. TBD is a real record without a known time.
    let received = !predictions.is_empty();
    let mut data = predictions
        .into_iter()
        .map(|a| {
            let [min, time] = time_cells(a.ticks);
            let mut row = vec![min, time, literal_json(&a.name), literal_json(&a.title)];
            if platform {
                row.push(literal_json(&platform_label(filter, &a.destination)));
            }
            row
        })
        .collect::<Vec<_>>();
    data.resize_with(max, || {
        let mut row = vec![" ".into(), " . ".into(), " ".into(), " ".into()];
        if platform {
            row.push(" ".into());
        }
        row
    });
    (data, received)
}

pub(super) fn layout(cfg: &Compound, board: &flapdisplay::Board, layout: &mut Layout) {
    let name = int(cfg, "NameColumn").clamp(0, NAME_MAX - 1);
    let platform = int(cfg, "PlatformColumn").clamp(0, PLATFORM_MAX - 1);
    let with_platform = has_platform(cfg);
    let key = format!("StationSummary{name}{with_platform}{platform}");
    if layout.is(&key) {
        return;
    }
    let fixed = 20.;
    let mut total = board.x as f32 * 32. - 4. - GAP * 2. - fixed - WIDTH;
    // Negative pixel widths from very narrow boards in the original translate
    // to zero movable flaps. Clamp before configuring the native sections.
    let pw = (platform as f32 * WIDTH).min(total - GAP);
    let pw = (pw / WIDTH) as i32;
    let pw = pw as f32 * WIDTH;
    if with_platform {
        total -= GAP + pw;
    }
    if with_platform && pw == 0. {
        total += GAP;
    }
    let share = name as f32 / 100.;
    let train = ((share * total / WIDTH) as i32).max(0);
    let dest = ((1. - share) * total / WIDTH).round().max(0.) as i32;
    let mut sections = vec![
        Section::new(WIDTH, "numeric", false, false),
        Section::new(fixed, "arrival_time", true, true),
        Section::new(train as f32 * WIDTH, "alphabet", false, train > 0),
        Section::new(
            dest as f32 * WIDTH,
            "alphabet",
            false,
            with_platform && dest > 0 && pw > 0.,
        ),
    ];
    if with_platform {
        sections.push(Section::new(pw.max(0.), "numeric", false, false).right_aligned());
    }
    layout.configure(&key, sections);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn arrival_labels_use_original_rounding_localization_and_platform_tokens() {
        assert!(time_cells(199)[1].contains(".now"));
        assert_eq!(time_cells(11700)[1], " ~ ");
        assert_eq!(time_cells(-1)[1], " ~ ");
        assert!(time_cells(200)[1].contains("\"15\""));
        assert!(time_cells(319)[1].contains("\"15\""));
        assert!(time_cells(320)[1].contains("\"30\""));
        assert_eq!(time_cells(1120)[0], "1");
        assert!(time_cells(1120)[1].contains(".minutes"));
        assert_eq!(
            platform_label("Гавань * Платформа *", "Гавань Восток Платформа *"),
            "Восток?"
        );
    }
    #[test]
    fn matching_tbd_is_a_real_row_while_empty_board_padding_is_not() {
        let row = |ticks, destination: &str| predictions::Arrival {
            name: "Poезд".into(),
            title: "Север".into(),
            destination: destination.into(),
            ticks,
        };
        let (unknown, award) = render_rows("Вокзал *", vec![row(-1, "Вокзал *")], 2);
        assert!(award);
        assert_eq!(
            unknown[0],
            [
                " ",
                " ~ ",
                &literal_json("Poезд"),
                &literal_json("Север"),
                &literal_json("?")
            ]
        );
        assert_eq!(unknown[1], [" ", " . ", " ", " ", " "]);
        let (empty, award) = render_rows("Вокзал *", Vec::new(), 2);
        assert!(!award);
        assert!(empty.iter().all(|r| r == &[" ", " . ", " ", " ", " "]));
        let (est, award) = render_rows("Вокзал *", vec![row(619, "Вокзал 7")], 1);
        assert!(award);
        assert_eq!(
            est[0][1],
            tr_json(
                "create.display_source.station_summary.seconds",
                &["30".into()]
            )
        );
        assert_eq!(est[0][4], literal_json("7"));
    }
    #[test]
    fn source_layout_has_4_or_5_sections_and_original_bounded_widgets() {
        let g = mod_api::testing::FakeHost::new();
        let l = g.level.level();
        let mut cfg = Compound::new();
        populate(&g, l, IVec3::ZERO, &mut cfg);
        assert_eq!(int(&cfg, "NameColumn"), 50);
        assert_eq!(int(&cfg, "PlatformColumn"), 3);
        let mut b = flapdisplay::Board::default();
        b.x = 4;
        cfg.insert("Filter".into(), Tag::String("Dock".into()));
        assert_eq!(
            rows(&cfg, 2),
            (
                vec![vec![" ".into(), " . ".into(), " ".into(), " ".into()]; 2],
                false
            )
        );
        let mut layout_data = Layout::default_for(2);
        layout(&cfg, &b, &mut layout_data);
        assert!(layout_data.is("StationSummary50false3"));
        assert_eq!(layout_data.sections.len(), 4);
        cfg.insert("Filter".into(), Tag::String("Dock *".into()));
        layout(&cfg, &b, &mut layout_data);
        assert!(layout_data.is("StationSummary50true3"));
        assert_eq!(layout_data.sections.len(), 5);
        assert_eq!(rows(&cfg, 2).0[0].len(), 5);
    }
}
