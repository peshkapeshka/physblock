use super::*;
use mod_api::client::widgets::{TextFieldLayout, TextFieldView};
use mod_api::prelude::{ClientInputClientHost, ClientTextClientHost, ItemsHost, MenusClientHost};
use mod_api::{GuiClipRefusal, TextFormError, text::TextContent};
use std::cell::RefCell;

#[derive(Default)]
struct UiHost {
    clipboard: RefCell<String>,
}
impl Host for UiHost {}
mod_api::impl_host_areas!(UiHost, except(items));
impl ItemsHost for UiHost {
    fn item_key(&self, _: &mod_api::Identifier) -> Option<mod_api::ItemKey> {
        None
    }
}
impl ClientHost for UiHost {}
mod_api::impl_client_host_areas!(UiHost, except(client_input, client_text, menus));
impl MenusClientHost for UiHost {
    fn local_player(&self) -> Option<PlayerRef> {
        None
    }
}
impl ClientInputClientHost for UiHost {
    fn millis(&self) -> u64 {
        1200
    }
    fn clipboard_text(&self) -> Option<String> {
        Some(self.clipboard.borrow().clone())
    }
    fn set_clipboard_text(&self, text: &str) -> bool {
        *self.clipboard.borrow_mut() = text.into();
        true
    }
}
impl ClientTextClientHost for UiHost {
    fn text_string(&self, text: &Text) -> Result<String, TextFormError> {
        Ok(match &text.content {
            TextContent::Literal(s) => s.clone(),
            TextContent::Translatable { key, .. } => match key.as_str() {
                "item.create.schedule" => "Расписание поезда",
                "create.schedule.instruction.editor" => "Редактор инструкций",
                "create.schedule.condition.editor" => "Редактор условий",
                "create.schedule.condition.redstone_link" => "Дистанционный сигнал редстоуна",
                "create.schedule.condition.redstone_link.powered" => "Включён",
                "create.schedule.condition.redstone_link.unpowered" => "Выключен",
                "container.inventory" => "Инвентарь",
                "create.schedule.condition.delay_short" => "Ожидание: 5 секунд",
                _ => key,
            }
            .to_owned(),
            _ => String::new(),
        })
    }
}

#[derive(Debug)]
enum Draw {
    Sprite(String, Rect, Rect),
    Shade(u32),
    Words(String, [f32; 2]),
}
struct Recorder {
    size: [f32; 2],
    draw: Vec<Draw>,
    scissors: Vec<Rect>,
}
impl Recorder {
    fn new(size: [f32; 2]) -> Self {
        Self {
            size,
            draw: vec![],
            scissors: vec![],
        }
    }
    fn has_sprite(&self, id: &str, src: Rect, dst: Rect) -> bool {
        self.draw
            .iter()
            .any(|a| matches!(a, Draw::Sprite(n,s,d) if n==id && *s==src && *d==dst))
    }
}
impl DrawContext for Recorder {
    fn size(&self) -> [f32; 2] {
        self.size
    }
    fn fill(&mut self, _r: Rect, _argb: u32) {}
    fn fill_gradient(&mut self, _r: Rect, top: u32, _bottom: u32) {
        self.draw.push(Draw::Shade(top));
    }
    fn sprite(&mut self, name: &str, src: Rect, dst: Rect, _: Option<u32>) -> bool {
        self.draw.push(Draw::Sprite(name.to_owned(), src, dst));
        true
    }
    fn text(&mut self, text: &str, at: [f32; 2], _: u32, _: bool) {
        self.draw.push(Draw::Words(text.into(), at));
    }
    fn text_width(&self, text: &str) -> f32 {
        text.chars().count() as f32 * 6.
    }
    fn item_stack(&mut self, _: &ItemStack, _: [f32; 2], _: f32) -> bool {
        true
    }
    fn push_clip(&mut self, r: Rect) -> Result<(), GuiClipRefusal> {
        self.scissors.push(r);
        Ok(())
    }
    fn pop_clip(&mut self) -> Result<(), GuiClipRefusal> {
        self.scissors
            .pop()
            .map(|_| ())
            .ok_or(GuiClipRefusal::NoneOpen)
    }
    fn gui_tooltip(&mut self, _: &[Text], _: [f32; 2]) -> Result<(), TextFormError> {
        Ok(())
    }
    fn widget_text_field(&mut self, w: &TextFieldView) -> TextFieldLayout {
        let left = w.rect[0];
        let shown = (w.value.chars().count() - w.scroll).min((w.rect[2] / 6.) as usize);
        TextFieldLayout::new(
            w.scroll,
            (0..=shown).map(|i| left + i as f32 * 6.).collect(),
        )
    }
}

#[test]
fn screen_centers_and_all_original_field_widths_clear_their_hits() {
    let expected: [&[f32]; 9] = [
        &[31., 85.],
        &[16., 16., 62.],
        &[31., 85.],
        &[],
        &[],
        &[24., 41., 50.],
        &[24., 41., 50.],
        &[101.],
        &[31., 85.],
    ];
    for (size, origin) in [([414., 247.], [79., 10.]), ([658., 346.], [201., 60.])] {
        let s = Sheet::new(size);
        assert_eq!([s.x, s.y], origin);
        assert_eq!(s.viewport(), [origin[0] + 16., origin[1] + 16., 220., 173.]);
        assert_eq!(
            s.inventory(9),
            [origin[0] + 45., origin[1] + 139., 18., 18.]
        );
        assert_eq!(
            s.inventory(0),
            [origin[0] + 45., origin[1] + 197., 18., 18.]
        );
        for (i, widths) in expected.iter().enumerate() {
            let c = Condition::defaults(i);
            let fields = layout::fields(&Edit::Condition(0, 0, 0, c.clone()));
            assert_eq!(fields.iter().map(|f| f.width).collect::<Vec<_>>(), *widths);
            for (a, f) in fields.iter().enumerate() {
                let r = f.rect(s);
                for other in fields.iter().skip(a + 1) {
                    assert!(layout::intersect(r, other.rect(s)).is_none());
                }
                for n in 0..c.sample_count() {
                    assert!(layout::intersect(r, s.ghost(n)).is_none());
                }
            }
        }
        let old = s.rect(77., 92., 121., 16.);
        assert_eq!(layout::intersect(old, s.ghost(1)).unwrap()[2..], [14., 13.]);
        assert_eq!(
            layout::fields(&Edit::Condition(0, 0, 0, Condition::defaults(7)))[0].rect(s),
            s.rect(97., 87., 101., 18.)
        );
    }
}

#[test]
fn modal_draws_real_cards_behind_it_and_separates_live_link_controls() {
    let h = UiHost::default();
    let mut v = View::new(Schedule::default(), 0);
    let station = "Длинная станция между Полярным вокзалом и Озёрной";
    let mut e = Entry::new(Instr::Go(station.into()));
    e.conditions = vec![vec![Condition::Link(false, [None, None])]];
    v.prog.entries.push(e);
    v.xs.push(0);
    for size in [[414., 247.], [658., 346.]] {
        v.start(Edit::Condition(
            0,
            0,
            0,
            Condition::Link(false, [None, None]),
        ));
        let s = Sheet::new(size);
        let mut d = Recorder::new(size);
        paint::render(&h, &mut d, [0., 0.], &mut v);
        assert!(d.scissors.is_empty());
        let background=d.draw.iter().position(|a|matches!(a,Draw::Words(w,_) if w.starts_with("Длинная станция") && w.ends_with("…"))).unwrap();
        let shade = d
            .draw
            .iter()
            .position(|a| matches!(a, Draw::Shade(0xc0100010)))
            .unwrap();
        let modal = d
            .draw
            .iter()
            .position(|a| {
                matches!(a,Draw::Words(w,[x,y]) if w=="Редактор условий"
            && *x==(s.x+124.-w.chars().count() as f32 * 3.).floor() && *y==s.y+44.)
            })
            .unwrap();
        assert!(background < shade && shade < modal);
        assert!(d.has_sprite(
            "create:gui/player_inventory",
            [0., 0., 176., 108.],
            s.rect(38., 122., 176., 108.)
        ));
        for i in 0..2 {
            assert!(d.has_sprite(
                "create:gui/schedule_2",
                [55., 47., 32., 18.],
                s.rect(53. + 20. * i as f32, 87., 32., 18.)
            ));
        }
        assert_eq!(v.action([s.x + 79., s.y + 96.]), Some(Act::Sample(1)));
        assert_eq!(v.action([s.x + 101., s.y + 96.]), Some(Act::Field(0)));
        assert!(!v.hits.iter().any(|h| matches!(
            h.act,
            Act::Instr(_) | Act::Cond(..) | Act::Confirm | Act::New
        )));
        invoke(&mut v, Act::Sample(1), 0, false);
        invoke(&mut v, Act::Field(0), 0, false);
        assert!(matches!(
            v.edit,
            Some(Edit::Condition(
                _,
                _,
                _,
                Condition::Link(true, [None, None])
            ))
        ));
        assert_eq!(v.sample_slot, Some(1));
    }
}

#[test]
fn source_condition_order_has_no_wire_effect_and_numeric_edits_are_validated() {
    let mut v = View::new(Schedule::default(), 0);
    v.start(Edit::Condition(0, 0, 0, Condition::defaults(0)));
    for &id in &CONDITION_ORDER {
        let Some(Edit::Condition(_, _, _, c)) = &v.edit else {
            panic!()
        };
        assert_eq!(c.index(), id);
        assert_eq!(Condition::read(&c.nbt()).as_ref(), Some(c));
        cycle(&mut v, 1);
    }
    assert!(matches!(
        v.edit,
        Some(Edit::Condition(_, _, _, Condition::Delay(..)))
    ));
    let mut edit = Edit::Condition(0, 0, 0, Condition::Fluid(10, 1, None));
    for bad in ["-2", "100000", "десять"] {
        assert!(!edit.update_text(bad));
    }
    assert!(edit.update_text("12345"));
    assert!(matches!(
        edit,
        Edit::Condition(_, _, _, Condition::Fluid(12345, 1, None))
    ));
}

#[test]
fn long_cyrillic_station_supports_clipboard_caret_and_wire_roundtrip() {
    let h = UiHost::default();
    let mut v = View::new(Schedule::default(), 0);
    v.start(Edit::Instruction(0, Instr::Go("*".into())));
    let size = [414., 247.];
    let mut d = Recorder::new(size);
    paint::render(&h, &mut d, [0., 0.], &mut v);
    let name = "Очень длинное название проверочной станции*: северное отправление";
    h.set_clipboard_text(name);
    assert!(v.widgets.key_pressed(&h, "key.keyboard.a", 2).handled());
    assert!(matches!(
        v.widgets.key_pressed(&h, "key.keyboard.v", 2),
        Outcome::Changed(_)
    ));
    sync_text(&mut v);
    assert_eq!(
        v.edit.as_ref().and_then(Edit::text_value).as_deref(),
        Some(name)
    );
    assert!(v.widgets.key_pressed(&h, "key.keyboard.home", 0).handled());
    assert!(matches!(v.widgets.char_typed(&h, 'Я'), Outcome::Changed(_)));
    sync_text(&mut v);
    let wanted = format!("Я{name}");
    confirm(&mut v);
    assert_eq!(v.prog.entries[0].instr, Instr::Go(wanted.clone()));
    let roundtrip = Schedule::read(&v.prog.nbt()).unwrap();
    assert_eq!(roundtrip.entries[0].instr, Instr::Go(wanted));
}

#[test]
fn clipped_or_columns_and_long_lists_reach_their_add_targets() {
    assert_eq!(layout::columns(&[150.]), vec![0., 23.]);
    let h = UiHost::default();
    let mut v = View::new(Schedule::default(), 0);
    for i in 0..12 {
        let mut e = Entry::new(Instr::Go(format!("Станция-{i}")));
        e.conditions = vec![vec![Condition::Delay(5, 1)]; 4];
        v.prog.entries.push(e);
        v.xs.push(0);
    }
    for size in [[414., 247.], [658., 346.]] {
        let s = Sheet::new(size);
        let mut d = Recorder::new(size);
        v.y = 0.;
        v.xs.fill(0);
        paint::render(&h, &mut d, [0., 0.], &mut v);
        assert!(v.hits.iter().any(|h| matches!(h.act, Act::Col(0, 1))));
        assert!(
            v.hits
                .iter()
                .all(|h| !matches!(h.act, Act::Cond(5, _, _) | Act::Instr(7) | Act::New))
        );
        assert!(v.shift_column(0, 20));
        paint::render(&h, &mut d, [0., 0.], &mut v);
        assert!(v.hits.iter().any(|h| matches!(h.act, Act::NewCond(0, 4))));
        let visible = s.rect(43., 16., 161., 173.);
        for h in v
            .hits
            .iter()
            .filter(|h| matches!(h.act, Act::Cond(..) | Act::NewCond(..)))
        {
            assert_eq!(layout::intersect(h.rect, visible), Some(h.rect));
        }
        v.y = 100000.;
        paint::render(&h, &mut d, [0., 0.], &mut v);
        assert_eq!(v.y, layout::max_vertical(&v.prog.entries));
        assert!(v.hits.iter().any(|h| h.act == Act::New));
        assert!(v.hits.iter().all(|h| !matches!(h.act, Act::Instr(0))));
    }
}
