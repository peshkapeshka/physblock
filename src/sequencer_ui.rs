//! Create (MIT) — SequencedGearshiftScreen, SequencerInstructions, InstructionSpeedModifiers,
//! ScrollInput, SelectionScrollInput, IconButton, AllGuiTextures, AllIcons,
//! ConfigureSequencedGearshiftPacket.
use super::*;
use crate::createui::{MOD_ID, UI_SEQUENCE, UiMsg};
use crate::sequencer::{self, BLOCK, Instruction, Op, Sequence};
use mod_api::{DrawContext, Text, text::TextStyle};

const TYPES: [&str; 8] = ["turn_angle", "turn_distance", "delay", "await", "end", "turn_await", "turn_time", "loop"];
const DIRECTIONS: [&str; 4] = ["forward_fast", "forward", "back", "back_fast"];
const ARROWS: [&str; 4] = [">>", "->", "<-", "<<"];
const WIDTH: f32 = 173.;
const HEIGHT: f32 = 161.;

#[derive(Default)]
struct Ui {
    open: Option<IVec3>,
    view: Option<View>,
    out: Vec<UiMsg>,
    close: bool,
}
struct View {
    pos: IVec3,
    rows: Vec<Instruction>,
    origin: [f32; 2],
    down: bool,
    sound: Option<(usize, Field)>,
}
static UI: LazyLock<Mutex<Ui>> = LazyLock::new(Default::default);
fn ui() -> std::sync::MutexGuard<'static, Ui> {
    UI.lock().unwrap_or_else(|e| e.into_inner())
}
pub(crate) fn open(pos: IVec3) {
    ui().open = Some(pos);
}
pub(crate) fn clear() {
    *ui() = Ui::default();
}
pub(crate) fn closing() {
    let mut u = ui();
    if let Some(v) = u.view.take() {
        let mut m = UiMsg::at(UI_SEQUENCE, v.pos);
        m.state = sequencer::encode(&v.rows);
        u.out.push(m);
    }
}
pub(crate) fn tick(host: &mut dyn ClientHost) {
    let p = ui().open.take();
    if let Some(pos) = p
        && let Some(level) = host.local_player().and_then(|pl| pl.entity().level(host))
        && kinetics::block_of(&transport::state_at(host, level, pos)) == BLOCK
        && let Some(be) = host.block_entity(level, pos.to_array())
    {
        let rows = Sequence::read(&be.data(host).unwrap_or_default()).program;
        if host.mod_screen_open(MOD_ID) {
            ui().view = Some(View {
                pos,
                rows,
                origin: [0.; 2],
                down: false,
                sound: None,
            });
        }
    }
    let close = {
        let mut u = ui();
        if let Some(v) = &mut u.view {
            v.sound = None;
        }
        std::mem::take(&mut u.close)
    };
    if close || host.mod_screen() != Some(MOD_ID) {
        closing();
        if close && host.mod_screen() == Some(MOD_ID) {
            host.mod_screen_close(MOD_ID);
        }
    }
    let out = std::mem::take(&mut ui().out);
    if let Some(tok) = createui::TO_SERVER_UI.get() {
        for m in out {
            let _ = tok.send(host, &m);
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Field {
    Type,
    Value,
    Speed,
}
impl View {
    fn confirm(&self, m: [f32; 2]) -> bool {
        let x = m[0] - self.origin[0] - (WIDTH - 33.);
        let y = m[1] - self.origin[1] - (HEIGHT - 24.);
        (0.0..18.).contains(&x) && (0.0..18.).contains(&y)
    }
    fn hit(&self, m: [f32; 2]) -> Option<(usize, Field)> {
        let x = m[0] - self.origin[0];
        let y = m[1] - self.origin[1] - 20.;
        if y < 0. || y % 22. >= 18. {
            return None;
        }
        let row = (y / 22.) as usize;
        let i = self.rows.get(row)?;
        let field = if (30.0..80.).contains(&x) {
            Field::Type
        } else if (88.0..116.).contains(&x) && i.op.maximum() > 0 {
            Field::Value
        } else if (118.0..146.).contains(&x) && i.op.moves() {
            Field::Speed
        } else {
            return None;
        };
        Some((row, field))
    }
    fn change(&mut self, row: usize, field: Field, dy: i32, shift: bool) -> Option<f32> {
        let i = self.rows[row];
        let ops = sequencer::available();
        let (old, min, max, sign, step, align) = match field {
            Field::Type => (ops.iter().position(|o| *o == i.op).unwrap_or(0) as i32, 0, ops.len() as i32, -dy, 5, 5),
            Field::Speed => (i.speed as i32, 0, 4, -dy, 5, 5),
            Field::Value => {
                let timed = matches!(i.op, Op::Delay | Op::Time);
                let align = if timed { 20 } else { [45, 5][i.op as usize] };
                let seconds = timed && i.value - i32::from(dy < 0) >= 20;
                let step = if seconds {
                    if shift { 100 } else { 20 }
                } else if shift {
                    align
                } else {
                    1
                };
                (i.value, 1, i.op.maximum() + 1, dy, step, align)
            }
        };
        let mut value = old
            + sign
                * if shift || field == Field::Value {
                    step
                } else {
                    1
                };
        if shift {
            value -= value % align;
        }
        value = value.clamp(min, max - 1);
        if value == old {
            return None;
        }
        match field {
            Field::Type => {
                let op = ops[value as usize];
                let mut instruction = op.instruction();
                instruction.speed = i.speed;
                if op == Op::End {
                    instruction.value = -1;
                }
                self.rows[row] = instruction;
                if op.ends() {
                    self.rows.truncate(row + 1);
                } else if row + 1 == self.rows.len() && self.rows.len() < 5 {
                    self.rows.push(Op::End.instruction());
                }
            }
            Field::Speed => self.rows[row].speed = value as usize,
            Field::Value => self.rows[row].value = value,
        }
        Some(1.5 + 0.1 * (value - min) as f32 / (max - min) as f32)
    }
}

pub(crate) fn scroll(host: &dyn ClientHost, m: [f32; 2], dy: f64) -> bool {
    let mut u = ui();
    let Some(v) = &mut u.view else {
        return false;
    };
    let shift =
        host.is_key_down("key.keyboard.left.shift") || host.is_key_down("key.keyboard.right.shift");
    if dy != 0.
        && let Some((row, field)) = v.hit(m)
        && let Some(pitch) = v.change(row, field, dy.signum() as i32, shift)
        && v.sound != Some((row, field))
    {
        v.sound = Some((row, field));
        let _ = host.play_local_sound(
            &mod_api::SoundPlay::ui("create:scroll_value")
                .with_volume(0.25)
                .with_pitch(pitch),
            0,
        );
    }
    true
}
pub(crate) fn mouse(host: &dyn ClientHost, m: [f32; 2], button: i32, up: bool) -> bool {
    let mut u = ui();
    let Some(v) = &mut u.view else {
        return false;
    };
    if button == 0 {
        v.down = !up;
        if !up && v.confirm(m) {
            u.close = true;
            let _ = host.play_local_sound(&mod_api::SoundPlay::ui("minecraft:ui.button.click"), 0);
        }
    }
    true
}
pub(crate) fn key(k: &str) -> bool {
    let mut u = ui();
    if u.view.is_none() || k == "key.keyboard.escape" {
        return false;
    }
    if k == "key.keyboard.e" {
        u.close = true;
    }
    true
}

fn tr(host: &dyn ClientHost, key: &str) -> String {
    host.translate(&format!("create.gui.sequenced_gearshift.{key}"))
        .unwrap_or_else(|| key.to_owned())
}
fn style(s: String, color: &str, italic: bool) -> Text {
    let mut t = TextStyle::default();
    t.color = Some(color.to_owned());
    t.italic = Some(italic);
    Text::literal(s).with_style(t)
}
fn tooltip(host: &dyn ClientHost, i: Instruction, field: Field) -> Vec<Text> {
    let title = match field {
        Field::Type => tr(host, "instruction"),
        Field::Speed => tr(host, "speed"),
        Field::Value => tr(
            host,
            &format!(
                "instruction.{}.{}",
                TYPES[i.op as usize],
                match i.op {
                    Op::Angle => "angle",
                    Op::Distance => "distance",
                    _ => "duration",
                }
            ),
        ),
    };
    let mut tip = vec![style(title, "#5391E1", false)];
    let hint = |key: &str| {
        style(
            host.translate(&format!("create.gui.scrollInput.{key}"))
                .unwrap_or_default(),
            "dark_gray",
            true,
        )
    };
    if field == Field::Value {
        tip.push(hint("scrollToModify"));
        tip.push(hint("shiftScrollsFaster"));
    } else {
        let ops = sequencer::available();
        let (names, current) = if field == Field::Type {
            (ops.iter().map(|o| TYPES[*o as usize]).collect(), ops.iter().position(|o| *o == i.op).unwrap_or(0))
        } else {
            (DIRECTIONS.to_vec(), i.speed)
        };
        for (index, name) in names.iter().enumerate() {
            let key = if field == Field::Type {
                format!("instruction.{name}.descriptive")
            } else {
                format!("speed.{name}")
            };
            let label = tr(host, &key);
            tip.push(if current == index {
                style(format!("-> {label}"), "white", false)
            } else {
                style(format!("> {label}"), "gray", false)
            });
        }
        tip.push(hint("scrollToSelect"));
    }
    tip
}

pub(crate) fn render(host: &dyn ClientHost, draw: &mut dyn DrawContext, m: [f32; 2]) {
    let mut u = ui();
    let Some(v) = &mut u.view else {
        return;
    };
    let [w, h] = draw.size();
    let x = ((w - WIDTH) * 0.5).floor() - 20.;
    let y = ((h - HEIGHT) * 0.5).floor();
    v.origin = [x, y];
    let bg = "create:gui/sequencer";
    draw.fill_gradient([0., 0., w, h], 0xc0101010, 0xd0101010);
    draw.sprite(bg, [0., 0., WIDTH, HEIGHT], [x, y, WIDTH, HEIGHT], None);
    for row in 0..5 {
        let top = y + 16. + 22. * row as f32;
        draw.sprite(bg, [0., 104., 162., 22.], [x, top, 162., 22.], None);
        let Some(i) = v.rows.get(row) else {
            continue;
        };
        let src = [16., 16., 60., 162., 82., 16., 16., 82.][i.op as usize];
        draw.sprite(bg, [0., src, 162., 22.], [x, top, 162., 22.], None);
        let label = tr(host, &format!("instruction.{}", TYPES[i.op as usize]));
        draw.text(&label, [x + 36., top + 9.], 0xffffffee, true);
        let n = i.value;
        let text = match i.op {
            Op::Angle => format!("{n}°"),
            Op::Distance => format!("{n}m"),
            Op::Delay | Op::Time if n >= 20 => format!("{}s", n / 20),
            Op::Delay | Op::Time => format!("{n}t"),
            _ => String::new(),
        };
        draw.text(
            &text,
            [x + 102. - (draw.text_width(&text) * 0.5).floor(), top + 9.],
            0xffffffee,
            true,
        );
        if i.op.moves() {
            draw.text(ARROWS[i.speed], [x + 127., top + 9.], 0xffffffee, true);
        }
    }
    let title = tr(host, "title");
    draw.text(
        &title,
        [x + 82. - (draw.text_width(&title) * 0.5).floor(), y + 4.],
        0xff592424,
        false,
    );
    let bx = x + WIDTH - 33.;
    let by = y + HEIGHT - 24.;
    let src = if !v.confirm(m) {
        0.
    } else if v.down {
        36.
    } else {
        18.
    };
    draw.sprite(
        "create:gui/widgets",
        [src, 0., 18., 18.],
        [bx, by, 18., 18.],
        None,
    );
    draw.sprite(
        "create:gui/icons",
        [0., 16., 16., 16.],
        [bx + 1., by + 1., 16., 16.],
        None,
    );
    if let Ok(id) = mod_api::Identifier::parse(BLOCK)
        && let Some(key) = host.item_key(&id)
    {
        draw.item(key, [x + WIDTH + 6., y + HEIGHT - 56.], 80.);
    }
    if let Some((row, field)) = v.hit(m) {
        let _ = draw.gui_tooltip(&tooltip(host, v.rows[row], field), m);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shift_steps_and_dynamic_rows() {
        let mut v = View {
            pos: IVec3::ZERO,
            rows: Sequence::default().program,
            origin: [0.; 2],
            down: false,
            sound: None,
        };
        assert_eq!(v.hit([92., 28.]).map(|v| v.0), Some(0));
        v.change(0, Field::Value, 1, true);
        assert_eq!(v.rows[0].value, 135);
        v.change(0, Field::Speed, -1, false);
        assert_eq!(v.rows[0].speed, 2);
        for row in 1..5 {
            v.change(row, Field::Type, 1, false);
            assert_eq!(v.rows[row].op, Op::Await);
        }
        assert_eq!(v.rows.len(), 5);
        v.change(1, Field::Type, 1, false);
        assert_eq!(v.rows[1].value, 10);
        for (dy, shift, value) in [
            (1, true, 20),
            (1, false, 40),
            (1, true, 140),
            (-1, true, 40),
            (-1, false, 20),
            (-1, false, 19),
        ] {
            v.change(1, Field::Value, dy, shift);
            assert_eq!(v.rows[1].value, value);
        }
        // Без Shift: длину списка меняют дополнительные шаги, которые включает соседняя проверка.
        v.change(1, Field::Type, -1, false);
        v.change(1, Field::Type, -1, false);
        assert_eq!(v.rows.len(), 2);
        assert_eq!(v.rows[1].op, Op::End);
    }
}
