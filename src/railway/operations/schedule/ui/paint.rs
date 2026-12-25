//! ScheduleScreen rendered with the existing Create atlases; their sprites
//! are referenced from the resource jar, not shipped in the mod.
use super::*;

const SHEET: &str = "create:gui/schedule";
const EDITOR: &str = "create:gui/schedule_2";
const PAPER_TEXT: u32 = 0xff505050;
const CHIP_TEXT: u32 = 0xfff2f2ee;
const DARK: [f32; 2] = [5., 233.];
const MEDIUM: [f32; 2] = [6., 233.];
const LIGHT: [f32; 2] = [7., 233.];

fn t(key: &str) -> Text {
    Text::translate(key, vec![])
}
fn translated(h: &dyn ClientHost, key: &str) -> String {
    h.text_string(&t(key)).unwrap_or_else(|_| key.into())
}
fn formatted(h: &dyn ClientHost, key: &str, args: Vec<Text>) -> String {
    h.text_string(&Text::translate(key, args))
        .unwrap_or_else(|_| key.into())
}
fn part(d: &mut dyn DrawContext, tex: &str, src: Rect, dst: Rect) {
    d.sprite(tex, src, dst, None);
}
fn sprite(d: &mut dyn DrawContext, src: Rect, at: [f32; 2]) {
    part(d, SHEET, src, [at[0], at[1], src[2], src[3]]);
}
fn fill(d: &mut dyn DrawContext, src: [f32; 2], rect: Rect) {
    part(d, SHEET, [src[0], src[1], 1., 1.], rect);
}
fn centered(d: &mut dyn DrawContext, text: &str, center: f32, y: f32, color: u32) {
    let left = (center - d.text_width(text) * 0.5).floor();
    d.text(text, [left, y], color, false);
}
fn clipped(d: &dyn DrawContext, s: &str, width: f32) -> String {
    if width <= 0. {
        return String::new();
    }
    if d.text_width(s) <= width {
        return s.to_owned();
    }
    let suffix = if d.text_width("…") <= width {
        "…"
    } else {
        return String::new();
    };
    let mut r = s.to_owned();
    while r.pop().is_some() {
        let with = format!("{r}{suffix}");
        if d.text_width(&with) <= width {
            return with;
        }
    }
    suffix.into()
}
fn caption(d: &mut dyn DrawContext, s: &str, at: [f32; 2], w: f32, color: u32, shadow: bool) {
    let limited = clipped(d, s, w);
    d.text(&limited, at, color, shadow);
}
fn button(
    d: &mut dyn DrawContext,
    xy: [f32; 2],
    i: [f32; 2],
    enabled: bool,
    green: bool,
    hover: bool,
) {
    let [x, y] = xy;
    let u = if !enabled {
        90.
    } else if green {
        72.
    } else if hover {
        18.
    } else {
        0.
    };
    part(d, "create:gui/widgets", [u, 0., 18., 18.], [x, y, 18., 18.]);
    part(
        d,
        "create:gui/icons",
        [i[0], i[1], 16., 16.],
        [x + 1., y + 1., 16., 16.],
    );
}
fn zone(out: &mut Vec<Hit>, r: Rect, a: Act, tip: Vec<Text>) {
    out.push(Hit {
        rect: r,
        act: a,
        tip,
    });
}
fn clipped_zone(out: &mut Vec<Hit>, clip: Rect, r: Rect, a: Act, tip: Vec<Text>) {
    if let Some(r) = layout::intersect(r, clip) {
        zone(out, r, a, tip);
    }
}
fn instruction_key(instr: &Instr) -> &'static str {
    match instr {
        Instr::Go(_) => "create.schedule.instruction.destination",
        Instr::Title(_) => "create.schedule.instruction.rename",
        Instr::Throttle(_) => "create.schedule.instruction.throttle",
        Instr::Deliver => "create.schedule.instruction.package_delivery",
        Instr::Fetch(_) => "create.schedule.instruction.package_retrieval",
    }
}
fn tinted(x: Text, color: &str) -> Text {
    x.with_style(package::color(color))
}
/// `getTitleAs("instruction")`: строки подсказки карточки.
fn instruction_tip(instr: &Instr) -> Vec<Text> {
    let key = instruction_key(instr);
    let quoted = |s: &str| Text::translate("create.generic.in_quotes", vec![Text::literal(s)]);
    let line = |n: &str| Text::translate(format!("{key}.{n}"), vec![]);
    match instr {
        Instr::Go(s) | Instr::Title(s) => vec![tinted(line("summary"), "gold"), quoted(s)],
        Instr::Throttle(n) => vec![tinted(Text::translate(format!("{key}.summary"), vec![tinted(Text::literal(format!("{n}%")), "white")]), "gold")],
        Instr::Deliver => vec![tinted(line("summary"), "gold"), tinted(line("summary_1"), "gray"), tinted(line("summary_2"), "gray")],
        Instr::Fetch(s) => vec![tinted(line("summary"), "gold"), quoted(s), tinted(line("summary_1"), "gray"), tinted(line("summary_2"), "gray")],
    }
}
/// `clickToEdit` / `rClickToDelete`.
fn hint(key: &str) -> Text {
    let mut s = package::color("dark_gray");
    s.italic = Some(true);
    t(&format!("create.gui.schedule.{key}")).with_style(s)
}
fn condition_key(c: &Condition) -> String {
    format!("create.schedule.condition.{}", Condition::TYPES[c.index()])
}
/// `getTitleAs("condition")` каждого вида условия.
fn condition_tip(h: &dyn ClientHost, c: &Condition) -> Vec<Text> {
    const C: &str = "create.schedule.condition";
    let say = |k: &str, a: Vec<Text>| Text::translate(format!("{C}.{k}"), a);
    let sample = |i: usize| c.sample(i).and_then(|n| ItemStack::from_nbt(h, n));
    let aqua = |x: Text| tinted(x, "dark_aqua");
    match c {
        Condition::Delay(n, u) | Condition::Idle(n, u) => {
            vec![t(&condition_key(c)), aqua(say("for_x_time", vec![Text::literal(format!("{n} ")).append(t(UNITS[*u as usize]))]))]
        }
        Condition::Time(hr, min, r) => vec![
            say("time_of_day.scheduled", vec![]),
            aqua(Text::literal(digital(h, *hr, *min, false)))
                .append(tinted(Text::literal(" -> "), "dark_gray"))
                .append(tinted(say(&format!("time_of_day.rotation.{}", ROTATIONS[*r as usize]), vec![]), "gray")),
        ],
        Condition::Passengers(n, _) => vec![say("player_count.seated", vec![say(
            if *n == 1 { "player_count.summary" } else { "player_count.summary_plural" },
            vec![aqua(Text::literal(n.to_string()))],
        )])],
        Condition::Fluid(n, op, _) | Condition::Item(n, op, ..) => {
            let what = match sample(0) {
                None => say("threshold.anything", vec![]),
                Some(s) if s.item().id(h).ends_with("filter") && s.item().id(h).starts_with("create:") => say("threshold.matching_content", vec![]),
                Some(s) if matches!(c, Condition::Fluid(..)) => crate::fluids::emptying(h, &s).map_or_else(|| t("block.minecraft.air"), |(k, ..)| Text::literal(crate::goggles::fluid_name(h, &k))),
                Some(s) => Text::literal(h.hover_name(&s)),
            };
            vec![
                say("threshold.train_holds", vec![say(["threshold.greater", "threshold.less", "threshold.equal"][*op as usize], vec![])]),
                aqua(say("threshold.x_units_of_item", vec![Text::literal(n.to_string()), t(measure(c)), what])),
            ]
        }
        Condition::Link(low, _) => {
            let row = |i: usize| {
                let name = sample(i).map_or_else(|| t("block.minecraft.air"), |s| Text::literal(h.hover_name(&s)));
                tinted(Text::literal(format!(" #{} ", i + 1)), "gray").append(aqua(name))
            };
            vec![say(if *low { "redstone_link.frequency_unpowered" } else { "redstone_link.frequency_powered" }, vec![]), row(0), row(1)]
        }
        Condition::Powered | Condition::Unloaded => vec![t(&condition_key(c))],
    }
}
/// `getSecondLineTooltip`: пояснение к полю инструкции.
fn second_line(i: &Instr) -> Vec<Text> {
    let (k, rest): (&str, &[&str]) = match i {
        Instr::Go(_) => ("filter_edit_box", &["gray", "dark_gray", "dark_gray"]),
        Instr::Fetch(_) => ("address_filter_edit_box", &["gray", "dark_gray", "dark_gray"]),
        Instr::Title(_) => ("name_edit_box", &["gray", "dark_gray"]),
        Instr::Throttle(_) => ("throttle_edit_box", &["gray"]),
        Instr::Deliver => return vec![],
    };
    let line = |n: String| t(&format!("create.schedule.instruction.{k}{n}"));
    std::iter::once(line(String::new())).chain(rest.iter().enumerate().map(|(i, c)| tinted(line(format!("_{}", i + 1)), c))).collect()
}
fn show_stack(h: &dyn ClientHost, id: &str) -> Option<ItemStack> {
    sawing::stack_of(h, id, 1)
}

struct Chip {
    label: String,
    item: Option<ItemStack>,
    clock: Option<(u8, u8)>,
}
impl Chip {
    fn width(&self, d: &dyn DrawContext, min: f32) -> f32 {
        layout::field_width(
            d.text_width(&self.label),
            self.item.is_some() || self.clock.is_some(),
            min,
        )
    }
    fn paint(&self, d: &mut dyn DrawContext, x: f32, y: f32, w: f32, clean: bool) {
        part(d, SHEET, [123., 239., 1., 16.], [x, y, w, 16.]);
        if clean {
            sprite(d, [147., 239., 2., 16.], [x, y]);
        } else {
            sprite(d, [116., 239., 6., 16.], [x - 3., y]);
        }
        sprite(d, [144., 239., 2., 16.], [x + w - 2., y]);
        let at = if self.item.is_some() || self.clock.is_some() {
            sprite(d, [125., 239., 18., 16.], [x + 3., y]);
            self.icon(d, [x + 4., y]);
            28.
        } else {
            8.
        };
        caption(
            d,
            &self.label,
            [x + at, y + 4.],
            (w - at - 4.).min(120.),
            CHIP_TEXT,
            true,
        );
    }
    fn icon(&self, d: &mut dyn DrawContext, at: [f32; 2]) {
        if let Some((hr, min)) = self.clock {
            let frame = ((u16::from((hr + 12) % 24) * 60 + u16::from(min)) * 64 / 1440).min(63);
            // Clock animation frames may not be on Horizon's GUI
            // atlas. Never leave a blank chip if they are unavailable.
            if d.sprite(
                &format!("minecraft:item/clock_{frame:02}"),
                [0., 0., 16., 16.],
                [at[0], at[1], 16., 16.],
                None,
            ) {
                return;
            }
        }
        if let Some(stack) = &self.item {
            d.item_stack(stack, at, 16.);
        }
    }
}
fn instruction_chip(h: &dyn ClientHost, i: &Instr) -> Chip {
    let (text, id) = match i {
        Instr::Go(s) => (s.clone(), station::ID),
        Instr::Title(s) => (s.clone(), "minecraft:name_tag"),
        Instr::Throttle(n) => (format!("{n}%"), "create:controls"),
        Instr::Deliver => (translated(h, instruction_key(i)), "create:white_postbox"),
        Instr::Fetch(_) => (translated(h, instruction_key(i)), "create:cardboard_package_12x12"),
    };
    Chip {
        label: text,
        item: show_stack(h, id),
        clock: None,
    }
}
const UNITS: [&str; 3] = [
    "create.generic.unit.ticks",
    "create.generic.unit.seconds",
    "create.generic.unit.minutes",
];
const ROTATIONS: [&str; 10] = [
    "every_24",
    "every_12",
    "every_6",
    "every_4",
    "every_3",
    "every_2",
    "every_1",
    "every_0_45",
    "every_0_30",
    "every_0_15",
];
fn digital(h: &dyn ClientHost, hr: u8, min: u8, double_digit: bool) -> String {
    let hr12 = if hr % 12 == 0 { 12 } else { hr % 12 };
    let fmt = |n| {
        if double_digit {
            format!("{n:02}")
        } else {
            format!("{n}")
        }
    };
    formatted(
        h,
        "create.schedule.condition.time_of_day.digital_format",
        vec![
            Text::literal(fmt(hr12)),
            Text::literal(fmt(hr)),
            Text::literal(format!("{min:02}")),
            t(if hr >= 12 {
                "create.generic.daytime.pm"
            } else {
                "create.generic.daytime.am"
            }),
        ],
    )
}
fn condition_chip(h: &dyn ClientHost, c: &Condition) -> Chip {
    let mut icon = None;
    let mut clock = None;
    let label = match c {
        Condition::Delay(n, u) | Condition::Idle(n, u) => {
            let key = if matches!(c, Condition::Delay(..)) {
                "create.schedule.condition.delay_short"
            } else {
                "create.schedule.condition.idle_short"
            };
            formatted(
                h,
                key,
                vec![Text::literal(format!(
                    "{n}{}",
                    ["t", "s", "min"][*u as usize]
                ))],
            )
        }
        Condition::Time(hr, min, _) => {
            icon = show_stack(h, "minecraft:clock");
            clock = Some((*hr, *min));
            digital(h, *hr, *min, false)
        }
        Condition::Passengers(n, _) => {
            icon = show_stack(h, "create:yellow_seat");
            formatted(
                h,
                if *n == 1 {
                    "create.schedule.condition.player_count.summary"
                } else {
                    "create.schedule.condition.player_count.summary_plural"
                },
                vec![Text::literal(n.to_string())],
            )
        }
        Condition::Fluid(n, o, _) | Condition::Item(n, o, _, _) => {
            icon = c.sample(0).and_then(|n| ItemStack::from_nbt(h, n));
            let suffix = match c {
                Condition::Fluid(..) => "b",
                Condition::Item(_, _, true, _) => "▤",
                _ => "",
            };
            format!("{} {}{}", [">", "<", "="][*o as usize], n, suffix)
        }
        Condition::Link(low, _) => {
            icon = show_stack(h, "create:redstone_link");
            translated(
                h,
                if *low {
                    "create.schedule.condition.redstone_link_off"
                } else {
                    "create.schedule.condition.redstone_link_on"
                },
            )
        }
        Condition::Powered | Condition::Unloaded => translated(h, &condition_key(c)),
    };
    Chip {
        label,
        item: icon,
        clock,
    }
}
fn measure(c: &Condition) -> &'static str {
    match c {
        Condition::Fluid(..) => "create.schedule.condition.threshold.buckets",
        Condition::Item(_, _, true, _) => "create.schedule.condition.threshold.stacks",
        _ => "create.schedule.condition.threshold.items",
    }
}

pub(super) fn render(h: &dyn ClientHost, d: &mut dyn DrawContext, mouse: [f32; 2], v: &mut View) {
    v.hits.clear();
    v.scroll_areas.clear();
    let [w, height] = d.size();
    let s = Sheet::new([w, height]);
    d.fill([0., 0., w, height], 0x99000000);
    sprite(d, [0., 0., 256., 226.], [s.x, s.y]);
    centered(
        d,
        &translated(h, "item.create.schedule"),
        s.x + 124.,
        s.y + 4.,
        PAPER_TEXT,
    );
    let edit = v.edit.clone();
    render_list(h, d, s, v);
    if edit.is_none() {
        let progress = v.prog.progress;
        let n = v.prog.entries.len();
        for (dx, a, uv, label, active, green) in [
            (
                21.,
                Act::Cycle,
                [48., 16.],
                "create.schedule.loop",
                true,
                v.prog.cyclic,
            ),
            (
                45.,
                Act::Reset,
                [112., 0.],
                "create.schedule.reset",
                progress > 0 && n > 0,
                false,
            ),
            (
                63.,
                Act::Skip,
                [80., 0.],
                "create.schedule.skip",
                n > 1,
                false,
            ),
            (214., Act::Confirm, [0., 16.], "gui.done", true, false),
        ] {
            let r = s.rect(dx, 196., 18., 18.);
            button(d, [r[0], r[1]], uv, active, green, hit(mouse, r));
            if active {
                let tip = if matches!(a, Act::Cycle) {
                    let on = v.prog.cyclic;
                    vec![
                        t(label),
                        tinted(t(if on { "create.gui.schematicannon.optionEnabled" } else { "create.gui.schematicannon.optionDisabled" }), if on { "dark_green" } else { "red" }),
                        tinted(t("create.schedule.loop1"), "gray"),
                        tinted(t("create.schedule.loop2"), "gray"),
                    ]
                } else {
                    vec![t(label)]
                };
                zone(&mut v.hits, r, a, tip);
            }
        }
        if let Some(icon) = show_stack(h, ID) {
            d.item_stack(&icon, [s.x + 256., s.y + 170.], 48.);
        }
    } else if let Some(e) = edit {
        // List remains visible under the modal, never clickable.
        v.hits.clear();
        v.scroll_areas.clear();
        d.fill_gradient([0., 0., w, height], 0xc0100010, 0xd0100010);
        render_editor(h, d, mouse, v, s, &e);
    }
    if let Some(s) = v.suggest.as_mut() {
        s.draw(d, Sheet::new([w, height]).suggestions(), mouse);
    }
    if let Some(tip) = v
        .hits
        .iter()
        .rev()
        .find(|h| hit(mouse, h.rect) && !h.tip.is_empty())
        .map(|h| &h.tip)
    {
        let _ = d.gui_tooltip(tip, mouse);
    }
}
fn render_list(h: &dyn ClientHost, d: &mut dyn DrawContext, s: Sheet, v: &mut View) {
    v.clamp_scroll();
    v.x_steps = vec![1; v.prog.entries.len()];
    let cut = s.viewport();
    part(d, SHEET, [5., 235., 3., 1.], s.rect(33., 16., 3., 173.));
    if d.push_clip(cut).is_err() {
        return;
    }
    part(
        d,
        SHEET,
        [5., 237., 3., 1.],
        s.rect(33., 16. - v.y, 3., 10.),
    );
    let mut y = s.y + 25. - v.y;
    let mut progress_y = None;
    for (i, e) in v.prog.entries.iter().enumerate() {
        let height = layout::height(e);
        let a = s.x + 25.;
        if i == v.prog.progress {
            progress_y = Some(y + 4.);
        }
        if y + height + 10. > cut[1] && y < cut[1] + cut[3] {
            let travel = e.instr.travels();
            let width = layout::CARD_WIDTH;
            fill(d, LIGHT, [a, y + 1., width, height - 2.]);
            fill(d, LIGHT, [a + 1., y, width - 2., height]);
            fill(d, DARK, [a + 1., y + 1., width - 2., height - 2.]);
            fill(d, MEDIUM, [a + 2., y + 2., width - 4., height - 4.]);
            fill(
                d,
                if travel { LIGHT } else { MEDIUM },
                [a + 2., y + 2., width - 4., layout::HEADER],
            );
            part(
                d,
                SHEET,
                [5., 237., 3., 1.],
                [
                    a + 8.,
                    y,
                    3.,
                    height
                        + if i + 1 < v.prog.entries.len() {
                            10.
                        } else {
                            0.
                        },
                ],
            );
            sprite(
                d,
                [if travel { 12. } else { 209. }, 239., 11., 16.],
                [a + 4., y + 6.],
            );
            if travel {
                sprite(d, [1., 239., 11., 16.], [a + 4., y + 28.]);
            }
            let chip = instruction_chip(h, &e.instr);
            let width = chip.width(d, 100.);
            chip.paint(d, a + 26., y + 5., width, false);
            clipped_zone(
                &mut v.hits,
                cut,
                [a + 26., y + 5., width, 16.],
                Act::Instr(i),
                {
                    let mut tip = instruction_tip(&e.instr);
                    tip.push(Text::literal(""));
                    tip.push(hint("lmb_edit"));
                    tip
                },
            );
            for (dx, dy, uv, ok, a0, label) in [
                (
                    181.,
                    2.,
                    [51., 243.],
                    true,
                    Act::Del(i),
                    "create.gui.schedule.remove_entry",
                ),
                (
                    181.,
                    height - 14.,
                    [65., 243.],
                    v.prog.entries.len() < MAX,
                    Act::Dup(i),
                    "create.gui.schedule.duplicate",
                ),
                (
                    195.,
                    8.,
                    [51., 230.],
                    i > 0,
                    Act::Move(i, -1),
                    "create.gui.schedule.move_up",
                ),
                (
                    195.,
                    22.,
                    [65., 230.],
                    i + 1 < v.prog.entries.len(),
                    Act::Move(i, 1),
                    "create.gui.schedule.move_down",
                ),
            ] {
                if !ok {
                    continue;
                }
                sprite(d, [uv[0], uv[1], 12., 12.], [a + dx, y + dy]);
                clipped_zone(
                    &mut v.hits,
                    cut,
                    [a + dx, y + dy, 12., 12.],
                    a0,
                    vec![t(label)],
                );
            }
            if travel {
                render_columns(
                    h,
                    d,
                    s,
                    i,
                    e,
                    y,
                    height,
                    cut,
                    &mut v.xs[i],
                    &mut v.x_steps[i],
                    &mut v.scroll_areas,
                    &mut v.hits,
                );
            }
            if i + 1 < v.prog.entries.len() {
                sprite(d, [23., 239., 11., 16.], [s.x + 29., y + height - 3.]);
            }
        }
        y += height + 10.;
    }
    let y = s.y + layout::add_top(&v.prog.entries) - v.y;
    sprite(d, [34., 239., 11., 16.], [s.x + 29., y]);
    if v.prog.entries.len() < MAX {
        sprite(d, [79., 239., 16., 16.], [s.x + 43., y]);
        clipped_zone(
            &mut v.hits,
            cut,
            [s.x + 43., y, 16., 16.],
            Act::New,
            vec![t("create.gui.schedule.add_entry")],
        );
    }
    let _ = d.pop_clip();
    d.fill_gradient(s.rect(16., 16., 220., 10.), 0x77000000, 0x00000000);
    d.fill_gradient(s.rect(16., 179., 220., 10.), 0x00000000, 0x77000000);
    if let Some(p) = progress_y {
        let y = p.clamp(s.y + 18., s.y + 170.);
        sprite(
            d,
            if y == p {
                [185., 239., 21., 16.]
            } else {
                [171., 239., 13., 16.]
            },
            [s.x, y],
        );
    }
}
fn render_columns(
    h: &dyn ClientHost,
    d: &mut dyn DrawContext,
    s: Sheet,
    i: usize,
    e: &Entry,
    y: f32,
    height: f32,
    cut: Rect,
    displayed: &mut usize,
    step_count: &mut usize,
    scroll_areas: &mut Vec<(usize, Rect)>,
    hits: &mut Vec<Hit>,
) {
    let condition_clip = s.rect(43., 16., 161., 173.);
    let Some(visible) = layout::intersect(cut, condition_clip) else {
        return;
    };
    let columns: Vec<_> = e
        .conditions
        .iter()
        .map(|g| g.iter().map(|c| condition_chip(h, c)).collect::<Vec<_>>())
        .collect();
    let widths = columns
        .iter()
        .map(|g| g.iter().map(|c| c.width(d, 32.)).fold(32., f32::max))
        .collect::<Vec<_>>();
    let steps = layout::columns(&widths);
    let index = (*displayed).min(steps.len() - 1);
    *step_count = steps.len();
    *displayed = index;
    if steps.len() > 1
        && let Some(r) = layout::intersect([s.x + 25., y + 24., 180., height - 24.], cut)
    {
        scroll_areas.push((i, r));
    }
    let a = s.x + 25.;
    if d.push_clip(visible).is_ok() {
        let mut x = s.x + layout::CONTENT_START - steps[index];
        for (j, and) in columns.iter().enumerate() {
            let width = widths[j];
            for (k, c) in and.iter().enumerate() {
                let row = y + 29. + 18. * k as f32;
                c.paint(d, x, row, width, k != 0);
                let mut tip = vec![tinted(t("create.schedule.condition_type"), "gray")];
                tip.extend(condition_tip(h, &e.conditions[j][k]));
                tip.push(Text::literal(""));
                tip.push(hint("lmb_edit"));
                if and.len() > 1 || e.conditions.len() > 1 {
                    tip.push(hint("rmb_remove"));
                }
                clipped_zone(hits, visible, [x, row, width, 16.], Act::Cond(i, j, k), tip);
            }
            if and.len() < MAX_AND {
                let row = y + 29. + 18. * and.len() as f32;
                let at = x + (width - 10.) * 0.5;
                sprite(d, [150., 245., 10., 10.], [at, row]);
                clipped_zone(
                    hits,
                    visible,
                    [at, row, 10., 10.],
                    Act::NewCond(i, j),
                    vec![t("create.gui.schedule.add_condition")],
                );
            }
            x += width + 10.;
        }
        if columns.len() < MAX_OR {
            sprite(d, [96., 239., 19., 16.], [x - 3., y + 29.]);
            clipped_zone(
                hits,
                visible,
                [x - 3., y + 29., 19., 16.],
                Act::NewCond(i, columns.len()),
                vec![t("create.gui.schedule.alternative_condition")],
            );
        }
        let _ = d.pop_clip();
    }
    let row = y + ((height - 8. + layout::HEADER) * 0.5).floor();
    for (x, dir, u, active) in [
        (a + 15., -1, 161., index > 0),
        (a + 178., 1, 166., index + 1 < steps.len()),
    ] {
        if active {
            sprite(d, [u, 247., 4., 8.], [x, row]);
            clipped_zone(
                hits,
                cut,
                [x - 2., row - 1., 8., 10.],
                Act::Col(i, dir),
                vec![t("create.gui.schedule.alternative_condition")],
            );
        }
    }
}

fn field_tip(e: &Edit, i: usize) -> &'static str {
    match e {
        Edit::Instruction(_, Instr::Go(_)) => "create.schedule.instruction.filter_edit_box",
        Edit::Instruction(_, Instr::Fetch(_)) => "create.schedule.instruction.address_filter_edit_box",
        Edit::Instruction(_, Instr::Title(_)) => "create.schedule.instruction.name_edit_box",
        Edit::Instruction(_, Instr::Throttle(_)) => "create.schedule.instruction.throttle_edit_box",
        Edit::Condition(_, _, _, Condition::Delay(..) | Condition::Idle(..)) => {
            if i == 0 {
                "create.generic.duration"
            } else {
                "create.generic.timeUnit"
            }
        }
        Edit::Condition(_, _, _, Condition::Time(..)) => [
            "create.generic.daytime.hour",
            "create.generic.daytime.minute",
            "create.schedule.condition.time_of_day.rotation",
        ][i],
        Edit::Condition(_, _, _, Condition::Passengers(..)) => {
            if i == 0 {
                "create.schedule.condition.player_count.players"
            } else {
                "create.schedule.condition.player_count.condition"
            }
        }
        Edit::Condition(_, _, _, Condition::Link(..)) => {
            "create.schedule.condition.redstone_link.frequency_state"
        }
        _ => {
            if i == 2 {
                "create.schedule.condition.threshold.item_measure"
            } else {
                "create.schedule.instruction.editor"
            }
        }
    }
}
fn value(h: &dyn ClientHost, e: &Edit, i: usize) -> String {
    match e {
        Edit::Instruction(_, Instr::Throttle(n)) => format!("{n}%"),
        Edit::Condition(_, _, _, c) => match c {
            Condition::Delay(n, u) | Condition::Idle(n, u) => {
                if i == 0 {
                    n.to_string()
                } else {
                    translated(h, UNITS[*u as usize])
                }
            }
            Condition::Time(a, b, r) => match i {
                0 => format!("{a:02}"),
                1 => format!("{b:02}"),
                _ => translated(
                    h,
                    &format!(
                        "create.schedule.condition.time_of_day.rotation.{}",
                        ROTATIONS[*r as usize]
                    ),
                ),
            },
            Condition::Passengers(n, b) => {
                if i == 0 {
                    n.to_string()
                } else {
                    translated(
                        h,
                        if *b {
                            "create.schedule.condition.player_count.or_above"
                        } else {
                            "create.schedule.condition.player_count.exactly"
                        },
                    )
                }
            }
            Condition::Fluid(_, o, _) | Condition::Item(_, o, _, _) => {
                if i == 1 {
                    [">", "<", "="][*o as usize].into()
                } else {
                    translated(h, measure(c))
                }
            }
            Condition::Link(low, _) => translated(
                h,
                if *low {
                    "create.schedule.condition.redstone_link.unpowered"
                } else {
                    "create.schedule.condition.redstone_link.powered"
                },
            ),
            _ => String::new(),
        },
        _ => String::new(),
    }
}
fn render_editor(
    h: &dyn ClientHost,
    d: &mut dyn DrawContext,
    mouse: [f32; 2],
    v: &mut View,
    s: Sheet,
    e: &Edit,
) {
    part(d, EDITOR, [0., 0., 256., 89.], s.rect(-2., 40., 256., 89.));
    part(
        d,
        "create:gui/player_inventory",
        [0., 0., 176., 108.],
        s.rect(38., 122., 176., 108.),
    );
    d.text(
        &translated(h, "container.inventory"),
        [s.x + 46., s.y + 128.],
        PAPER_TEXT,
        false,
    );
    let instruction = matches!(e, Edit::Instruction(..));
    centered(
        d,
        &translated(
            h,
            if instruction {
                "create.schedule.instruction.editor"
            } else {
                "create.schedule.condition.editor"
            },
        ),
        s.x + 124.,
        s.y + 44.,
        PAPER_TEXT,
    );
    let type_label = match e {
        Edit::Instruction(_, i) => translated(h, instruction_key(i)),
        Edit::Condition(_, _, _, c) => translated(h, &condition_key(c)),
    };
    caption(
        d,
        &type_label,
        [s.x + 67., s.y + 69.],
        122.,
        CHIP_TEXT,
        true,
    );
    let r = s.type_field();
    sprite(d, [161., 247., 4., 8.], [r[0] + 3., r[1] + 4.]);
    sprite(d, [166., 247., 4., 8.], [r[0] + r[2] - 7., r[1] + 4.]);
    let type_tip = vec![
        t(if instruction {
            "create.schedule.instruction_type"
        } else {
            "create.schedule.condition_type"
        }),
        Text::literal(type_label),
    ];
    zone(&mut v.hits, r, Act::Type(1), type_tip.clone());
    zone(
        &mut v.hits,
        [r[0], r[1], 10., r[3]],
        Act::Type(-1),
        type_tip,
    );

    let condition = match e {
        Edit::Condition(_, _, _, c) => Some(c),
        _ => None,
    };
    let count = condition.map_or(0, Condition::sample_count);
    if count == 0 {
        let mut chip = match e {
            Edit::Instruction(_, i) => instruction_chip(h, i),
            Edit::Condition(_, _, _, c) => condition_chip(h, c),
        };
        if matches!(condition, Some(Condition::Delay(..) | Condition::Idle(..))) {
            chip.item = show_stack(h, "minecraft:repeater");
        }
        if chip.item.is_none() && chip.clock.is_none() {
            part(d, EDITOR, [0., 91., 18., 18.], s.ghost(0));
        } else {
            chip.icon(d, [s.x + 54., s.y + 88.]);
        }
        let tip = match e {
            Edit::Instruction(_, i) => second_line(i),
            Edit::Condition(_, _, _, Condition::Delay(..) | Condition::Idle(..)) => vec![t("create.generic.duration")],
            _ => vec![],
        };
        if !tip.is_empty() {
            zone(&mut v.hits, s.ghost(0), Act::Nothing, tip);
        }
    }
    for i in 0..count {
        let r = s.ghost(i);
        // The 32-pixel art includes the bubble tail; only the 18-pixel well
        // is a target. Draw later wells atop the preceding tail, like Create.
        part(d, EDITOR, [55., 47., 32., 18.], [r[0], r[1], 32., 18.]);
        if v.sample_slot == Some(i) {
            d.fill([r[0] + 1., r[1] + 1., 16., 16.], 0x559edc64);
        }
        if let Some(st) = condition
            .and_then(|c| c.sample(i))
            .and_then(|n| ItemStack::from_nbt(h, n))
        {
            d.item_stack(&st, [r[0] + 1., r[1] + 1.], 16.);
        }
        // Подсказка пустой ячейки; с образцом — сам предмет.
        let held = condition.and_then(|c| c.sample(i)).and_then(|n| ItemStack::from_nbt(h, n));
        let tip = if let Some(s) = held {
            crate::filterui::item_tooltip(h, &s)
        } else if count == 2 {
            vec![tinted(t(if i == 0 { "create.logistics.firstFrequency" } else { "create.logistics.secondFrequency" }), "red")]
        } else {
            let line = |n: &str| t(&format!("create.schedule.condition.threshold.place_item{n}"));
            vec![line(""), tinted(line("_2"), "gray"), tinted(line("_3"), "gray")]
        };
        zone(&mut v.hits, r, Act::Sample(i), tip);
    }
    for &f in layout::fields(e) {
        let r = f.rect(s);
        let message = translated(h, field_tip(e, f.i));
        let focused = v.focus == f.i && v.text.is_none();
        d.fill(r, if focused { 0x553e3b31 } else { 0x33242118 });
        if f.kind == FieldKind::Text || f.kind == FieldKind::Integer {
            if f.kind == FieldKind::Integer {
                zone(
                    &mut v.hits,
                    r,
                    Act::Field(f.i),
                    vec![Text::literal(message.clone())],
                );
            }
            use_text_widget(h, v, s, f, message);
            continue;
        }
        let text = value(h, e, f.i);
        if !matches!(e, Edit::Condition(_, _, _, Condition::Time(..))) || f.i == 2 {
            caption(d, &text, [r[0] + 3., s.y + 92.], r[2] - 6., CHIP_TEXT, true);
        }
        if f.kind == FieldKind::Value {
            zone(
                &mut v.hits,
                r,
                Act::Field(f.i),
                vec![Text::literal(message), Text::literal(text)],
            );
        }
    }
    if let Some(Condition::Time(hr, min, _)) = condition {
        caption(
            d,
            &digital(h, *hr, *min, true),
            [s.x + 78., s.y + 92.],
            49.,
            CHIP_TEXT,
            true,
        );
    }
    super::tick_suggestions(v);
    let _ = v.widgets.draw(d, h, mouse);

    v.tray = inventory::Tray::read(h);
    if let Some(tray) = &v.tray {
        for (slot, stack) in tray.slots() {
            let r = s.inventory(slot);
            if let Some(stack) = stack
                && d.item_stack(stack, [r[0] + 1., r[1] + 1.], 16.)
                && stack.count() > 1
            {
                let count = stack.count().to_string();
                let x = r[0] + 17. - d.text_width(&count);
                d.text(&count, [x, r[1] + 10.], 0xffffffff, true);
            }
            if v.sample_slot.is_some() {
                zone(&mut v.hits, r, Act::Pick(slot), vec![]);
            }
        }
    }
    for (x, a, uv, key, active) in [
        (224., Act::Save, [0., 16.], "gui.done", true),
        (
            11.,
            Act::Delete,
            [16., 0.],
            "create.gui.schedule.rmb_remove",
            e.may_delete(&v.prog),
        ),
    ] {
        if !active {
            continue;
        }
        let r = s.rect(x, 87., 18., 18.);
        button(d, [r[0], r[1]], uv, true, false, hit(mouse, r));
        zone(&mut v.hits, r, a, vec![t(key)]);
    }
}
