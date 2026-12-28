//! Ponder 1.0.82 (MIT): PonderCommand, PonderIndexScreen, PonderUI,
//! PonderProgressBar, PonderButton, PonderGuiTextures, PonderScene.SceneTransform.
//! TextWindowElement, KeyframeInstruction, Catnip UIRenderHelper and BoxElement.
//! Isolated GUI scenes; no server messages or real world edits. Exact asset
//! paths, source timings and subject mapping live in ponder_story. See AGENTS
//! for the missing SDK hooks; this is a playable slice, not full Ponder.
use crate::ponder_story::{self as story, Action, Loaded, Step};
use mod_api::{
    ClientHost, Command, DrawContext, Flow, Identifier, Scene, SceneBlock, SceneBlockEntity,
    SceneView,
};
use std::cell::RefCell;
use std::sync::{LazyLock, Mutex, OnceLock};

pub(crate) mod belt;
pub(crate) mod rotors;
pub(crate) mod water;
mod water_mesh;
mod water_quads;
pub(crate) mod fan;
pub(crate) mod sails;
mod fan_parrot;
mod fan_flow;
mod bounds;
mod native_sections;
pub(crate) mod stock_hover;
pub(crate) mod stress;
mod index_grid;
mod pulse;
pub(crate) mod cogcase;
pub(crate) mod bigwater;
mod orbit;
pub(crate) mod script;
pub(crate) mod library;
pub(crate) mod show;
pub(crate) mod looks;
mod adapt;
pub(crate) mod stage;
pub(crate) fn register_provider(e:&mut mod_api::RegisterParticleProvidersEvent<'_>) {orbit::register_provider(e);fan_flow::register_provider(e);}
pub(crate) fn sail_assets(h:&dyn ClientHost,s:&story::Story)->Option<()> {sails::preflight(h,s)}
pub(crate) fn fan_bake(h:&dyn ClientHost)->Option<mod_api::ModelPart>{fan_parrot::bake(h)}

/// Движок открывает экран только под именем самого мода; своё окно узнаём ещё и по открытой странице.
const MOD: &str = crate::createui::MOD_ID;
// Catnip 1.0.82 UIRenderHelper and PonderUI palettes.
const WHITE: u32 = 0xffee_eeee;
const MUTED: u32 = 0xffa3_a3a3;
const CHROME: (u32, u32) = (0x40ff_eedd, 0x20ff_eedd);
const SPEECH: (u32, u32) = (0x607a_6000, 0x207a_6000);
const WIDGETS: &str = "ponder:gui/widgets";
const LOGO: &str = "ponder:gui/logo";
static DUST: OnceLock<mod_api::ParticleKey> = OnceLock::new();
pub(crate) fn register(r: &mut dyn mod_api::Registrar) {
    let _ = DUST.set(r.particle_key("minecraft:dust"));
    rotors::register(r);
    orbit::register(r);
    fan_flow::register(r);
    show::register(r);
    r.register_key_mapping(
        mod_api::KeyRegistration::new(crate::ponder_hover::KEY, "key.keyboard.w")
            .label("key.ponder.ponder")
            .category("key.categories.ponder")
            .context(mod_api::KeyConflictContext::Gui),
    );
}
fn burst(story: &story::Story, t: u16, sim:u32) -> Vec<mod_api::SceneParticle> {
    let mut out = Vec::new();
    if story.id==fan::STORY.id {fan_flow::add(&mut out,sim);}
    for &Step(at, a) in story.steps.iter() {
        let (pos, colour) = match a {
            Action::Success(pos) => (pos, [128. / 255., 1., 170. / 255.]),
            Action::Redstone(pos) => (pos, [1., 0.125, 0.125]),
            Action::RotationSpeed(pos, axis, rpm) | Action::RotationSpeedSmall(pos, axis, rpm) | Action::RotationDirection(pos, axis, rpm) => {
                if at == t {
                    let direction = matches!(a, Action::RotationDirection(..));
                    orbit::emit(&mut out, pos, axis, rpm, direction, direction || matches!(a, Action::RotationSpeedSmall(..)));
                }
                continue;
            }
            _ => continue,
        };
        if let Some(k) = DUST.get() && (at..at + 2).contains(&t) {
            for i in 0..10u32 {
                let p = std::array::from_fn(|j| {
                    // A repeatable scene seed keeps paused/replayed frames stable.
                    let mut n =
                        (u32::from(t) + i * 1013 + j as u32 * 5939).wrapping_mul(0x9e3779b9);
                    n = (n ^ (n >> 16)).wrapping_mul(0x7feb352d);
                    f64::from(pos[j]) + f64::from(n >> 8) / 16777216.
                });
                out.push(mod_api::SceneParticle::new(
                    mod_api::ParticleOptions::dust(*k, colour, 1.),
                    p,
                    [0.; 3],
                ));
            }
        }
    }
    out
}

// Original Ponder 1.0.82 assets/ponder/lang/{en_us,ru_ru}.json
// for the keys actually used by this preview. A selected resource pack
// translation takes precedence. Last three keys are preview-only.
const UI_TEXT: &[(&str, &str, &str)] = &[
    (
        "welcome",
        "Welcome to Ponder",
        "Добро пожаловать в размышления!",
    ),
    ("index_title", "Ponder Index", "Все размышления"),
    (
        "index_description",
        "Click one of the icons below to learn about its associated Items and Blocks",
        "Кликните по одной из иконок, чтобы узнать о связанных с ней предметах и блоках",
    ),
    ("pondering", "Pondering about...", "Размышляем над..."),
    ("identify", "Identify", "Определить"),
    ("previous", "Previous Scene", "Предыдущая сцена"),
    ("close", "Close", "Закрыть"),
    ("next", "Next Scene", "Следующая сцена"),
    ("replay", "Replay", "Повторить сцену"),
    ("slow_text", "Comfy Reading", "Удобное чтение"),
    ("next_up", "Up Next:", "Размышлять дальше над:"),
    ("identify_mode", "Identify mode active.\nUnpause with [%1$s]", "Режим идентификации включён.\nСнять паузу: [%1$s]"),
    (
        "missing_scene",
        "This Ponder scene is unavailable on the current Horizon build.",
        "Эта сцена Ponder пока недоступна на текущем Horizon.",
    ),
    (
        "missing_art",
        "Original Ponder art unavailable",
        "Оригинальная графика Ponder недоступна",
    ),
    (
        "missing_icon",
        "Original Ponder icon unavailable",
        "Иконка оригинального Ponder недоступна",
    ),
];
fn fallback_ui(key: &str, russian: bool) -> &str {
    UI_TEXT
        .iter()
        .find(|(k, _, _)| *k == key)
        .map_or(key, |(_, en, ru)| if russian { *ru } else { *en })
}
fn is_russian(h: &dyn ClientHost) -> bool {
    h.client_session().client_language().as_deref() == Some("ru_ru")
}
fn lang(h: &dyn ClientHost, key: &str) -> String {
    h.translate(&format!("ponder.ui.{key}"))
        .unwrap_or_else(|| fallback_ui(key, is_russian(h)).to_owned())
}
fn create_lang(h: &dyn ClientHost, id: &str, key: &str) -> String {
    let k = if key.starts_with("shared.") { format!("create.ponder.{key}") } else { format!("create.ponder.{id}.{key}") };
    h.translate(&k).unwrap_or(k)
}

fn tag_lang(h: &dyn ClientHost, id: &str, tail: &str) -> String {
    let (ns, path) = id.split_once(':').unwrap_or(("create", id));
    let k = format!("{ns}.ponder.tag.{path}{tail}");
    h.translate(&k).unwrap_or(k)
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Topic(usize);
impl Topic {
    fn of(self) -> &'static library::Tag { &library::get().tags[self.0.min(library::get().tags.len() - 1)] }
    /// Категории первой страницы (`addToIndex`).
    fn listed() -> Vec<Topic> { (0..library::get().tags.len()).map(Topic).filter(|t| t.of().index).collect() }
    fn icon(self) -> &'static str { self.of().icon }
    fn items(self) -> &'static [&'static str] { &self.of().items }
    fn title(self, h: &dyn ClientHost) -> String { tag_lang(h, self.of().id, "") }
    fn description(self, h: &dyn ClientHost) -> String { tag_lang(h, self.of().id, ".description") }
    fn includes(self, subject: &str) -> bool { self.items().contains(&subject) }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page {
    Tags,
    Index,
    IndexPage(usize),
    Tag(Topic),
    Story(&'static str, usize),
}
impl Page {
    fn index_no(self)->Option<usize>{match self{Page::Index=>Some(0),Page::IndexPage(i)=>Some(i),_=>None}}
    fn index_at(i:usize)->Self{if i==0{Self::Index}else{Self::IndexPage(i)}}
}
#[derive(Default)]
struct Ui {
    pending: Option<Page>,
    /// С какого тика начать (`/ponder предмет сцена тик`).
    start: Option<u32>,
    page: Option<Page>,
    replaced: Vec<Page>,
    loaded: Option<Loaded>,
    show: Option<show::Show>,
    bird_variant:usize,
    fan_tail:u32,
    encased_icons: [Option<&'static str>; 2],
    tick: u16,
    identify: bool,
    slow: bool,
    slow_wait: u16,
    ponder_clock: u32,
    size: [f32; 2],
    close: bool,
}
static UI: LazyLock<Mutex<Ui>> = LazyLock::new(Default::default);
fn ui() -> std::sync::MutexGuard<'static, Ui> {
    UI.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) fn register_commands(out: &mut Vec<Command>) {
    for usage in [
        "ponder",
        "ponder index",
        "ponder tags",
        "ponder reload",
        "ponder check",
        "ponder check <mod:word>",
        "ponder <subject:word>",
        "ponder <subject:word> <scene:integer>",
        "ponder <subject:word> <scene:integer> <tick:integer>",
    ] {
        out.push(Command::new(usage));
    }
}
pub(crate) fn command(h: &mut dyn ClientHost, input: &str) -> Flow {
    let mut args = input.trim_start_matches('/').split_ascii_whitespace();
    if args.next() != Some("ponder") {
        return Flow::Continue;
    }
    let target = args.next();
    if target == Some("check") {
        // Для авторов сцен: разобрать и проиграть все сцены, назвать ошибки.
        for line in show::check(&*h, args.next()) {
            let _ = h.chat_line(mod_api::Text::literal(&line));
        }
        return Flow::Cancel;
    }
    // Номер сцены предмета (с единицы) и тик: сразу к нужному месту.
    let (scene, tick) = (args.next().and_then(|v| v.parse::<usize>().ok()), args.next().and_then(|v| v.parse::<u32>().ok()));
    if args.next().is_some() {
        return Flow::Continue;
    } // Original op-target form isn't implemented.
    let page = match target {
        None | Some("tags") | Some("ponder:tags") => Page::Tags,
        Some("index") | Some("ponder:index") => Page::Index,
        Some("reload") => ui().page.unwrap_or(Page::Index),
        Some(subject) => {
            let Some((known, _)) = story::subjects().iter().find(|s| s.0 == subject) else {
                let _ = h.chat_line(mod_api::Text::literal(&lang(h, "missing_scene")));
                return Flow::Cancel;
            };
            let n = story::choices(known).map_or(1, <[usize]>::len);
            Page::Story(known, scene.unwrap_or(1).clamp(1, n) - 1)
        }
    };
    let mut u = ui();
    u.pending = Some(page);
    u.start = tick;
    drop(u);
    Flow::Cancel
}

fn current(p: Page) -> Option<(usize, &'static story::Story)> {
    let Page::Story(item, ix) = p else {
        return None;
    };
    let id = *story::choices(item)?.get(ix)?;
    Some((id, story::at_scene(id)?))
}

/// Сцена из файла (`assets/<мод>/ponder/scenes`), если на странице не сцена из кода.
fn file_scene(p: Page) -> Option<&'static str> {
    let Page::Story(item, ix) = p else { return None };
    library::file(*story::choices(item)?.get(ix)?)
}
/// Рисовать модель со своим прокручиваемым спрайтом: в окне сцены сдвиг UV движка не действует.
pub(crate) fn scrolled(draw: &mut dyn mod_api::BlockEntityDrawContext, model: mod_api::ModelRef, shift: &mod_api::TerrainUvShift<'_>) -> bool {
    show::frame().is_some() && belt::scrolled(draw, model, shift)
}

// Opening from the inventory (including the W hint) is not itself a scene.
// Query the actual owner on each draw: Escape or a replacement screen can
// clear it before our next tick, and the world HUD must immediately resume.
pub(crate) fn replaces_player_view(h: &dyn ClientHost) -> bool {
    h.mod_screen() == Some(MOD) && {
        let u = ui();
        u.show.is_some() || u.loaded.is_some() && u.page.and_then(current).is_some()
    }
}

pub(crate) fn hud_layer(h: &dyn ClientHost, layer: &str) -> Flow {
    // Pinned Horizon's vanilla play HUD, not its screen/foreground dispatch.
    // Leave accessibility subtitles, sleep effects, and third-party layers alone.
    if matches!(
        layer,
        "minecraft:crosshair"
            | "minecraft:hotbar"
            | "minecraft:effects"
            | "minecraft:boss_overlay"
            | "minecraft:vehicle_health"
            | "minecraft:contextual_info_bar"
            | "minecraft:player_health"
            | "minecraft:selected_item_name"
            | "minecraft:overlay_message"
            | "minecraft:title"
            | "minecraft:scoreboard_sidebar"
            | "minecraft:chat"
            | "minecraft:tab_list"
    ) && replaces_player_view(h)
    {
        Flow::Cancel
    } else {
        Flow::Continue
    }
}

pub(crate) fn inventory_subject(subject: &'static str) {
    let mut u = ui();
    let slow = u.slow;
    *u = Ui { pending: Some(Page::Story(subject, 0)), slow, ..Default::default() };
}
pub(crate) fn clear_overlay() {
    let mut u = ui();
    let slow = u.slow;
    *u = Ui { slow, ..Default::default() };
}
fn overlay() -> bool {
    crate::ponder_hover::parent_of_overlay().is_some()
}
fn showing(h: &dyn ClientHost) -> bool {
    match h.mod_screen() {
        None => overlay(),
        Some(owner) => owner == MOD && ui().page.is_some(),
    }
}
pub(crate) fn tick(h: &mut dyn ClientHost) {
    // A screen chosen while the overlay was pending wins immediately; do
    // not open or close that mod's screen under Ponder.
    if overlay() && h.mod_screen().is_some() {
        crate::ponder_hover::dismiss();
        return;
    }
    // Never hold UI state across game screen-open/close callbacks.
    let (close, pending) = {
        let mut u = ui();
        (std::mem::take(&mut u.close), u.pending.take())
    };
    if close && overlay() {
        crate::ponder_hover::dismiss();
        return;
    }
    if close && h.mod_screen() == Some(MOD) {
        h.mod_screen_close(MOD);
        return;
    }
    if let Some(p) = pending {
        let mut file = None;
        if let Some(id) = file_scene(p) {
            file = show::Show::open(&*h, id);
            if file.is_none() {
                if overlay() && ui().page.is_none() {
                    crate::ponder_hover::dismiss();
                }
                let _ = h.chat_line(mod_api::Text::literal(&lang(h, "missing_scene")));
                return;
            }
        }
        let data = match current(p) {
            Some((_, s)) => {
                let Some(loaded) = Loaded::load(&*h, s) else {
                    // On admission failure let the real inventory retain every input.
                    if overlay() && ui().page.is_none() {
                        crate::ponder_hover::dismiss();
                    }
                    let _ = h.chat_line(mod_api::Text::literal(&lang(h, "missing_scene")));
                    return;
                };
                Some(loaded)
            }
            None => None,
        };
        let encased_icons = ENCASED_ICONS.map(|icon| {
            verify_icon(icon, |id| {
                h.resource(
                    mod_api::PackType::ClientResources,
                    &Identifier::parse(id).ok()?,
                )
            })
            .err()
        });
        if showing(h) || h.mod_screen_open(MOD) {
            let mut u = ui();
            u.encased_icons = encased_icons;
            u.page = Some(p);
            if let Some(scene) = file_scene(p) {
                crate::ponder_hover::watched(scene);
            }
            u.tick = 0;
            u.fan_tail=0;
            u.loaded = data;
            u.show = file;
            let start = u.start.take();
            if let Some(tick) = start {
                match &mut u.show {
                    Some(s) => s.rewind = Some(tick),
                    None => u.tick = tick.min(u32::from(u16::MAX)) as _,
                }
            }
            if p==Page::Story("create:encased_fan",0) {u.bird_variant=fan_parrot::choose(u.ponder_clock);}
            u.identify = false;
            u.slow_wait = 0;
        }
        return;
    }
    let visible = showing(h);
    let mut u = ui();
    let (paused, slow) = (u.identify, u.slow);
    if visible && let Some(s) = &mut u.show {
        s.tick(&*h, paused, slow);
        return;
    }
    if !visible {
        let slow = u.slow;
        let ponder_clock = u.ponder_clock;
        *u = Ui {
            slow, ponder_clock,
            ..Default::default()
        };
        return;
    }
    if !u.identify && u.page.and_then(current).is_some_and(|(_,s)|s.id==fan::STORY.id && u.tick>=s.ticks) {
        u.fan_tail=u.fan_tail.saturating_add(1);
    } else if u.tick<fan::STORY.ticks {
        u.fan_tail=0;
    }
    if !u.identify && u.page.and_then(current).is_some() {
        u.ponder_clock = u.ponder_clock.wrapping_add(1);
    }
    if let Some((_, s)) = u.page.and_then(current)
        && !u.identify
        && u.tick < s.ticks
    {
        let speaking = s.steps.iter().any(|&Step(at, a)| {
            a.speaking()
                .is_some_and(|(len, _, _, _)| at <= u.tick && u.tick < at + len)
        });
        if u.slow && speaking && u.slow_wait == 0 {
            u.slow_wait = 1;
        } else {
            u.slow_wait = 0;
            u.tick += 1;
        }
    }
}

// The world renderer's own kinetic state is NEVER consulted for blocks drawn
// by Ponder. This scope lives for just one synchronous draw_scene call.
thread_local! {
    static KINETICS: RefCell<Option<(usize,u16,u32)>> = const{RefCell::new(None)};
}
pub(crate) fn scene_rendering() -> bool {
    KINETICS.with(|k| k.borrow().is_some()) || show::frame().is_some()
}
pub(crate) fn kinetic_pose(pos: [i32; 3]) -> Option<(f32, f32)> {
    KINETICS.with(|k| {
        let (id, t, clock) = (*k.borrow())?;
        let lesson = story::at_scene(id)?;
        let (phase,rpm) = story::phase(lesson,pos,t);
        Some((if matches!(lesson.id,"water_wheel"|"large_water_wheel"|"cogwheel_casing"|"fan_direction") { water::angle(clock,rpm) } else { phase }, rpm))
    })
}
/// Draw only within the original scoped Fan scene. Missing BEs, sprites or assets
/// must not produce a successful but hollow lesson; normal world fans retain their renderer.
pub(crate) fn sail_bearing(d:&mut dyn mod_api::BlockEntityDrawContext,p:[i32;3])->bool{
    let Some((ss,t))=KINETICS.with(|k|{let(id,t,_)=(*k.borrow())?;let s=story::at_scene(id)?;(sails::is(s)&&p==sails::BEARING).then_some((s,t))})else{return false};
    let ok=crate::create::model_ref("create:block/shaft_half").zip(crate::create::model_ref(crate::kinetics::BEARING_TOP_WOODEN)).is_some_and(|(shaft,top)|sails::draw(d,ss,t,shaft,top));
    rotors::submitted_actor(p,ok);
    true
}
pub(crate) fn fan_parts(draw:&mut dyn mod_api::BlockEntityDrawContext,pos:[i32;3])->bool {
    let Some((t,clock))=KINETICS.with(|k|{let(id,t,c)=(*k.borrow())?;(story::at_scene(id)?.id==fan::STORY.id && pos==fan::FAN).then_some((t,c))})else{return false};
    let ok=crate::create::model_ref("create:block/shaft_half").zip(crate::create::model_ref(crate::kinetics::FAN_PROPELLER))
        .is_some_and(|(shaft,blade)|fan::parts(draw,shaft,blade,t,clock));
    rotors::submitted_actor(pos,ok);
    true
}
pub(crate) fn split_port_angle(pos: [i32; 3], axis: usize, sign: i32) -> Option<f32> {
    KINETICS.with(|k| {
        let (id, t, clock) = (*k.borrow())?;
        let lesson=story::at_scene(id)?;
        if lesson.id==fan::STORY.id && pos==[3,1,4] && axis==2 && matches!(sign,-1|1) {
            return Some(water::angle(clock,story::phase(lesson,[3,1,4+sign],t).1))
        }
        story::split_port_phase(lesson, pos, axis, sign, t)
    })
}
pub(crate) fn deployer_offset(pos: [i32; 3]) -> Option<f32> {
    KINETICS.with(|k| {
        let (id, t, _) = (*k.borrow())?;
        story::deployer_offset(story::at_scene(id)?, pos, t)
    })
}
pub(crate) fn analog_pose(pos: [i32; 3]) -> Option<f32> {
    KINETICS.with(|k| {
        let (id,t,_) = (*k.borrow())?;
        story::analog_value(story::at_scene(id)?, pos, t)
    })
}
pub(crate) fn pulse_pose(pos: [i32; 3], block: &str) -> Option<(i32, i32)> {
    KINETICS.with(|k| {
        let (id,t,_) = (*k.borrow())?;
        pulse::gauge(story::at_scene(id)?, pos, block, t)
    })
}

pub(crate) fn draw_pulse_box(pos: [i32;3],block:&str,draw:&mut dyn mod_api::BlockEntityDrawContext) {
    KINETICS.with(|k| {
        if let Some((id,t,_))=*k.borrow() && let Some(story)=story::at_scene(id)
            && pulse::gauge(story,pos,block,t).is_some() {
            rotors::submitted_pulse(pos,pulse::highlight_submit(story,t,draw));
        }
    });
}
pub(crate) fn gauge_dial(pos: [i32; 3],partial:f32) -> Option<f32> {
    KINETICS.with(|k| {
        let (id, t, _) = (*k.borrow())?;
        let s=story::at_scene(id)?;
        Some(if s.id=="stressometer" && pos==stress::GAUGE {stress::dial(t,partial)}else{story::dial(s,pos,t)})
    })
}
fn draw_scene(
    d: &mut dyn DrawContext,
    rect: [f32; 4],
    scene: Scene,
    view: SceneView,
    id: usize,
    tick: u16,
    clock: u32,
    rotors: rotors::Rotors,
    pulse: Option<[i32;3]>,
    sections: &native_sections::PoseList,
    water: &[mod_api::SceneTexturedQuad],
) -> bool {
    struct Reset(Option<(usize, u16, u32)>);
    impl Drop for Reset {
        fn drop(&mut self) {
            KINETICS.with(|k| k.replace(self.0));
        }
    }
    let _reset = Reset(KINETICS.with(|k| k.replace(Some((id, tick, clock)))));
    rotors::with_frame_and_pulse(rotors, pulse, || water_quads::draw(d, rect, &scene, view, sections, water))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Activate {
    Back,
    Subject(&'static str),
    Previous,
    Next,
    Restart,
    Identify,
    Slow,
    Tag(Topic),
}
type Button = ([f32; 4], Activate, bool);

fn buttons(page: Page, size: [f32; 2]) -> Vec<Button> {
    let [w, h] = size;
    let mut b = Vec::new();
    let mut push = |x, y, a, on| b.push(([x, y, 20., 20.], a, on));
    match page {
        Page::Tags => {
            let cols=(((w-30.)/34.).floor() as usize).clamp(3,7);
            let topics=Topic::listed();
            let rows=topics.len().div_ceil(cols);
            let pitch=((h-108.)/rows as f32).clamp(21.,36.);
            for (i,&topic) in topics.iter().enumerate() {
                let row=i/cols;
                let n=cols.min(topics.len()-row*cols);
                let x=w/2.-10.+(i as f32%cols as f32-(n-1) as f32/2.)*34.;
                let y=h/2.-6.+(row as f32-(rows-1) as f32/2.)*pitch;
                push(x,y,Activate::Tag(topic),true);
            }
            push(20., h - 51., Activate::Back, true);
        }
        Page::Index | Page::IndexPage(_) => {
            let mut items:Vec<_>=story::subjects().iter().map(|(s,_)|*s).collect();
            items.sort_unstable();
            let g=index_grid::grid(size,items.len(),page.index_no().unwrap_or(0));
            let back=g.back(size);
            for (ix,[x,y]) in g.items { push(x,y,Activate::Subject(items[ix]),true); }
            if g.pages>1 {
                push(g.prev[0],g.prev[1],Activate::Previous,g.page>0);
                push(g.next[0],g.next[1],Activate::Next,g.page+1<g.pages);
            }
            push(back[0],back[1],Activate::Back,true);
        }
        Page::Tag(topic) => {
            let items=topic.items();
            let regular = ((w - 80.) / 36.).floor().max(1.) as usize;
            let regular_rows = items.len().div_ceil(regular).max(1);
            // Keep the established positions at the normal game resolution.
            // As lessons are added, a narrow page may need more columns to
            // keep the text above the first row without hiding input.
            let upper_icon_y = h / 2. - 10. - (regular_rows - 1) as f32 * 18.;
            let max = if upper_icon_y < 46. {
                // 20 px cells and 16 px gutters; keep a 12 px edge margin.
                regular.max((((w - 24. - 20.) / 36.).floor() + 1.).max(1.) as usize)
            } else {
                regular
            };
            // A fully occupied extra row would collide with the original header.
            // Balance 20–22 items across two rows when the exact widths permit;
            // 19 and all earlier layouts keep their existing positions.
            let physical=(((w-24.-20.)/36.).floor()+1.).max(1.) as usize;
            let max=if items.len()>2*max+1 && items.len()<=2*physical && items.len().div_ceil(max)==3 {
                items.len()/2
            } else { max };
            let preferred_rows = items.len().div_ceil(max).max(1);
            // If just one new icon would introduce a third row, put it in the
            // preceding row when that full row still has its actual gutters.
            // All earlier rows and the intro retain their vertical positions.
            let spare_width = w - (max as f32 * 36. + 20.);
            let joins_last = preferred_rows > 2 && items.len() % max == 1
                && upper_icon_y >= 46. && spare_width >= 24.;
            let rows = preferred_rows - usize::from(joins_last);
            for (i, item) in items.iter().enumerate() {
                let row = (i / max).min(rows - 1);
                let start = row * max;
                let n = if row + 1 == rows { items.len() - start } else { max };
                let y = h / 2. - 10. + (row as f32 - (rows - 1) as f32 / 2.) * 36.;
                let x = w / 2. - 10. + ((i - start) as f32 - (n - 1) as f32 / 2.) * 36.;
                push(x, y, Activate::Subject(item), true);
            }
            push(20., h - 51., Activate::Back, true);
        }
        Page::Story(item, idx) => {
            let count = story::choices(item).map_or(0, |x| x.len());
            let x = (w - 20.) / 2. - 86.;
            let y = h - 51.;
            push(x, y, Activate::Identify, true);
            push(x + 58., y, Activate::Previous, idx > 0);
            push(x + 86., y, Activate::Back, true);
            push(x + 114., y, Activate::Next, idx + 1 < count);
            push(x + 172., y, Activate::Restart, true);
            push(w - 51., y, Activate::Slow, true);
            for (number,topic) in (0..library::get().tags.len()).map(Topic).filter(|topic|topic.includes(item)).enumerate() {
                push(31.,81.+number as f32*30.,Activate::Tag(topic),true);
            }
        }
    }
    b
}
fn inside([x, y, w, h]: [f32; 4], [a, b]: [f32; 2]) -> bool {
    a >= x && b >= y && a < x + w && b < y + h
}
/// Catnip BoxElement, borderOffset=2: contents, four one-pixel outer
/// edges, one-pixel colored inner border. No fill across its cut corners.
pub(crate) fn box_element(d: &mut dyn DrawContext, [x, y, w, h]: [f32; 4], bg: u32, (top, bot): (u32, u32)) {
    if w < 0. || h < 0. {
        return;
    }
    d.fill([x - 3., y - 4., w + 6., 1.], bg);
    d.fill([x - 4., y - 3., w + 8., h + 6.], bg);
    d.fill([x - 3., y + h + 3., w + 6., 1.], bg);
    d.fill([x - 3., y - 3., w + 6., 1.], top);
    d.fill([x - 3., y + h + 2., w + 6., 1.], bot);
    d.fill_gradient([x - 3., y - 2., 1., h + 4.], top, bot);
    d.fill_gradient([x + w + 2., y - 2., 1., h + 4.], top, bot);
}
fn frame(d: &mut dyn DrawContext, r: [f32; 4], hot: bool, on: bool) {
    let border = if !on {
        (0x8090_9090, 0x2090_9090)
    } else if hot {
        (0xf0c0_c0ff, 0xa0c0_c0ff)
    } else {
        (0x60c0_c0ff, 0x30c0_c0ff)
    };
    box_element(d, r, 0xdd00_0000, border);
}

fn alpha(color: u32, opacity: f32) -> u32 {
    (color & 0x00ff_ffff) | (((color >> 24) as f32 * opacity).clamp(0., 255.) as u32) << 24
}

/// Catnip UIRenderHelper.streak: the SDK has no horizontal color gradient.
/// Column rectangles sample the original piecewise stops in one GuiDraw batch.
fn streak(d: &mut dyn DrawContext, x: f32, y: f32, height: f32, right: f32, left: f32) {
    let mut draw = Vec::with_capacity((right + left).ceil() as usize);
    for (width, dir) in [(right, 1), (left, -1)] {
        for i in 0..width.floor() as i32 {
            let t = (i as f32 + 0.5) / width;
            let stops = [(0., 0.625), (0.5, 0.5), (0.75, 0.0625), (1., 0.)];
            let opacity = stops
                .windows(2)
                .find_map(|a| {
                    let [(a0, c0), (a1, c1)] = [a[0], a[1]];
                    (t <= a1).then_some(c0 + (c1 - c0) * (t - a0) / (a1 - a0))
                })
                .unwrap_or(0.);
            let x = x as i32 + if dir == 1 { i } else { -1 - i };
            draw.push(mod_api::GuiDraw::Fill {
                x0: x,
                y0: y as i32,
                x1: x + 1,
                y1: (y + height) as i32,
                color: alpha(0xff10_1010, opacity),
            });
        }
    }
    let _ = d.gui_paint(&draw);
}

fn glyph(d: &mut dyn DrawContext, icon: usize, r: [f32; 4], fallback: &str, on: bool) {
    let [x, y, _, _] = r;
    if !d.sprite(
        WIDGETS,
        [16. * icon as f32, 32., 16., 16.],
        [x + 2., y + 2., 16., 16.],
        if on { None } else { Some(0x80ffffff) },
    ) {
        // Text is only an accessibility fallback. render() exposes the
        // precise missing-atlas status, not an invented matching icon.
        let w = d.text_width(fallback);
        d.text(
            fallback,
            [x + 10. - w / 2., y + 7.],
            if on { WHITE } else { MUTED },
            false,
        );
    }
}
pub(crate) fn center(d: &mut dyn DrawContext, text: &str, x: f32, y: f32, color: u32) {
    let w = d.text_width(text);
    d.text(text, [x - w / 2., y], color, true);
}
const INDEX_TEXT_MARGIN: f32 = 12.;
const INDEX_LINE_HEIGHT: f32 = 10.;

struct IndexLine {
    text: String,
    width: f32,
}

fn wrap_index_text(
    text: &str,
    limit: f32,
    measure: &impl Fn(&str) -> f32,
) -> Option<Vec<IndexLine>> {
    let mut lines = Vec::new();
    for paragraph in text.lines() {
        let mut line = String::new();
        let mut width = 0.;
        // Keep non-breaking spaces in a word. For very long words or
        // writing systems without spaces, the outer layout may scale down.
        for word in paragraph
            .split(|c: char| c.is_whitespace() && !matches!(c, '\u{a0}' | '\u{202f}'))
            .filter(|s| !s.is_empty())
        {
            let before = line.len();
            if before != 0 {
                line.push(' ');
            }
            line.push_str(word);
            let candidate = measure(&line);
            if candidate <= limit {
                width = candidate;
                continue;
            }
            if before == 0 {
                return None;
            }
            line.truncate(before);
            lines.push(IndexLine { text: line, width });
            width = measure(word);
            if width > limit {
                return None;
            }
            line = word.to_owned();
        }
        lines.push(IndexLine { text: line, width });
    }
    Some(lines)
}

struct IndexIntro {
    scale: f32,
    start: f32,
    title: Vec<IndexLine>,
    description: Vec<IndexLine>,
}

fn index_intro_layout(
    [w, h]: [f32; 2],
    targets: &[Button],
    title: &str,
    description: &str,
    measure: impl Fn(&str) -> f32,
) -> Option<IndexIntro> {
    if !w.is_finite() || !h.is_finite() || w <= INDEX_TEXT_MARGIN * 2. {
        return None;
    }
    // Index cells draw 24 px icons 2 px outside their 20 px hitboxes.
    // Keep the actual draw bounds and the common status label at y=7 clear.
    let (mut first, mut last) = (h, 22_f32);
    for &(r, action, _) in targets {
        let edge = if matches!(action, Activate::Subject(_)) {
            2.
        } else {
            0.
        };
        first = first.min(r[1] - edge);
        last = last.max(r[1] + r[3] + edge);
    }
    let bands = [(22., first - 3.), (last + 4., h - 6.)];
    // Keep the full native font when it fits. Only a truly constrained
    // viewport/narrow font layout uses scaled text in an unoccupied band.
    for scale in [1., 0.875, 0.75, 0.625, 0.5, 0.375, 0.25] {
        let limit = (w - INDEX_TEXT_MARGIN * 2.) / scale;
        let Some(title) = wrap_index_text(title, limit, &measure) else {
            continue;
        };
        let Some(description) = wrap_index_text(description, limit, &measure) else {
            continue;
        };
        let height = (((title.len() + description.len()) as f32) * INDEX_LINE_HEIGHT + 4.) * scale;
        for (top, bottom) in bands {
            if bottom - top >= height {
                return Some(IndexIntro {
                    scale,
                    start: 55_f32.clamp(top, bottom - height),
                    title,
                    description,
                });
            }
        }
    }
    None
}

fn draw_index_intro(d: &mut dyn DrawContext, w: f32, info: &IndexIntro) {
    let mut offset = 0;
    let mut batch = Vec::new();
    let scale = info.scale;
    if scale != 1. {
        batch.push(mod_api::GuiDraw::Push(vec![
            mod_api::client::hud_layout::PoseOp::Translate(0., info.start),
            mod_api::client::hud_layout::PoseOp::Scale(scale, scale),
        ]));
    }
    for (lines, color) in [(&info.title, WHITE), (&info.description, MUTED)] {
        for line in lines {
            let x = (w / scale - line.width) * 0.5;
            if scale == 1. {
                d.text(&line.text, [x, info.start + offset as f32], color, true);
            } else {
                batch.push(mod_api::GuiDraw::Text {
                    text: mod_api::Text::literal(&line.text),
                    x: x.floor() as i32,
                    y: offset,
                    color,
                    shadow: true,
                });
            }
            offset += INDEX_LINE_HEIGHT as i32;
        }
        offset += 4;
    }
    if scale != 1. {
        batch.push(mod_api::GuiDraw::Pop);
        let _ = d.gui_paint(&batch);
    }
}

fn projection(view: SceneView, [w, h]: [f32; 2], pos: [f32; 3]) -> [f32; 3] {
    let [x, y, z] = std::array::from_fn(|i| pos[i] - view.center[i]);
    let (sy, cy) = view.yaw.to_radians().sin_cos();
    let (sp, cp) = view.pitch.to_radians().sin_cos();
    let xr = cy * x + sy * z;
    let zr = cy * z - sy * x;
    [
        w / 2. - view.scale * xr,
        h / 2. - view.scale * (cp * y + sp * zr),
        -view.scale * (cp * zr - sp * y),
    ]
}
/// Ponder 1.0.82 FadeInOutInstruction: five quadratic ticks on each
/// side of the actual authored input-window duration.
fn overlay_fade(age: u16, hold: u16) -> f32 {
    (f32::from(age.min(hold.saturating_add(10).saturating_sub(age)).min(5)) / 5.).powi(2)
}

/// InputWindowElement with exactly one itemless ICON_RMB, Pointing.DOWN.
fn latch_input(d: &mut dyn DrawContext, [x, y]: [f32; 2], fade: f32, label: Option<&str>) {
    if fade < 1. / 16. {
        return;
    }
    let y = y - 10. * (1. - fade);
    let text_w = label.map_or(0., |s| d.text_width(s).ceil());
    let r = [x - (24. + text_w) / 2., y - 34., 24. + text_w, 24.];
    box_element(d, r, 0xff00_0000, CHROME);
    let divot = [x - 4., y - 9., 8., 8.];
    d.sprite(WIDGETS, [0., 24., 8., 8.], divot, None);
    d.sprite(WIDGETS, [8., 24., 8., 8.], divot, Some(CHROME.1));
    if let Some(label) = label {
        d.text(label, [r[0]+2.,r[1]+9.], alpha(WHITE,fade), false);
    }
    d.sprite(WIDGETS, [32., 64., 16., 16.], [r[0]+text_w,r[1],24.,24.], None);
}

/// InputWindowElement: withItem only, Pointing.RIGHT. Rotate the original
/// 8×8 pointer by 270° via sprite texels; the HUD pose has no rotation op.
fn gauge_item(h: &dyn ClientHost, d: &mut dyn DrawContext, [x,y]: [f32;2], fade: f32, item: &str) {
    if fade < 1./16. { return; }
    let x = x - 10. * (1. - fade);
    let rect = [x-34., y-12., 24., 24.];
    box_element(d, rect, 0xff00_0000, CHROME);
    let color = 0x30ff_eedd;
    for (u,tint) in [(0.,None), (8.,Some(color))] {
        for sy in 0..8 {
            for sx in 0..8 {
                d.sprite(WIDGETS, [u+sx as f32,24.+sy as f32,1.,1.],
                    [x-9.+sy as f32,y+3.-sx as f32,1.,1.],tint);
            }
        }
    }
    if let Some(key) = item_key(h, item) {
        d.item(key, [rect[0],rect[1]], 24.);
    }
}

/// Original InputWindowElement (RMB + item): only these three directions are
/// used in the cog encasing script. Return card bounds, tip bounds, clockwise turns.
fn cog_input_geom([x,y]:[f32;2],fade:f32,point:cogcase::Point)->([f32;4],[f32;2],u8,u32) {
    use cogcase::Point::*;
    let offset=10.*(1.-fade);
    match point {
        Down=>([x-24.,y-offset-34.,48.,24.],[x-4.,y-offset-9.],0,CHROME.1),
        Up=>([x-24.,y+offset+10.,48.,24.],[x-4.,y+offset+1.],2,CHROME.0),
        Right=>([x-offset-58.,y-12.,48.,24.],[x-offset-9.,y-4.],3,0x30ff_eedd),
    }
}
fn cog_rmb_item(h:&dyn ClientHost,d:&mut dyn DrawContext,pos:[f32;2],fade:f32,item:&str,point:cogcase::Point) {
    if fade<1./16.{return;}
    let (r,[x,y],rot,tint)=cog_input_geom(pos,fade,point);
    box_element(d,r,0xff00_0000,CHROME);
    for (u,color) in [(0.,None),(8.,Some(tint))] {
        if rot==0 {d.sprite(WIDGETS,[u,24.,8.,8.],[x,y,8.,8.],color);continue;}
        for sy in 0..8 {for sx in 0..8 {
            let (dx,dy)=if rot==2 {(7-sx,7-sy)} else {(sy,7-sx)};
            d.sprite(WIDGETS,[u+sx as f32,24.+sy as f32,1.,1.],[x+dx as f32,y+dy as f32,1.,1.],color);
        }}
    }
    d.sprite(WIDGETS,[32.,64.,16.,16.],[r[0],r[1],24.,24.],None);
    if let Some(key)=item_key(h,item){d.item(key,[r[0]+24.,r[1]],24.);}
}

/// Original Pointing.DOWN InputWindowElement with RMB and an item.
fn authored_rmb_item(h: &dyn ClientHost, d: &mut dyn DrawContext, [x,y]:[f32;2], fade:f32, item:&str) {
    if fade < 1./16. { return; }
    let y = y - 10. * (1. - fade);
    let r = [x-24.,y-34.,48.,24.];
    box_element(d,r,0xff00_0000,CHROME);
    let tip = [x-4.,y-9.,8.,8.];
    d.sprite(WIDGETS,[0.,24.,8.,8.],tip,None);
    d.sprite(WIDGETS,[8.,24.,8.,8.],tip,Some(CHROME.1));
    d.sprite(WIDGETS,[32.,64.,16.,16.],[r[0],r[1],24.,24.],None);
    if let Some(key) = item_key(h,item) { d.item(key,[r[0]+24.,r[1]],24.); }
}

/// Project the source AABB as a screen wireframe. The SDK cannot put
/// Ponder's animated Outliner into the native scene's depth pass.
fn circuit_outline(
    d: &mut dyn DrawContext,
    view: SceneView,
    size: [f32; 2],
    lo: [f32; 3],
    hi: [f32; 3],
    color: u32,
) {
    let corners: [[f32; 3]; 8] = std::array::from_fn(|i| {
        projection(
            view,
            size,
            std::array::from_fn(|j| if i & (1 << j) == 0 { lo[j] } else { hi[j] }),
        )
    });
    for (i, p) in corners.iter().enumerate() {
        for j in 0..3 {
            let bit = 1 << j;
            if i & bit != 0 {
                continue;
            }
            let q = corners[i | bit];
            let [dx, dy] = [q[0] - p[0], q[1] - p[1]];
            let len = dx.hypot(dy);
            if len <= 0.001 {
                continue;
            }
            let [x, y] = [dy * 0.45 / len, -dx * 0.45 / len];
            d.quad(
                [
                    [p[0] - x, p[1] - y],
                    [q[0] - x, q[1] - y],
                    [q[0] + x, q[1] + y],
                    [p[0] + x, p[1] + y],
                ],
                color,
            );
        }
    }
}

/// Source configureBasePlate; SDK retains these original coordinates.
fn plate_origin(s: &story::Story) -> [f32; 2] {
    match s.id {
        "large_cogwheel" | "gearbox" => [1., 1.],
        "fan_direction" => [0.,1.],
        "speedometer" | "stressometer" => [1., 0.],
        _ => [0., 0.],
    }
}
fn original_scene_view(s: &story::Story, t: u16) -> SceneView {
    // source = Rx(-35) * Ry(145+delta) * flipY; SDK substitutes
    // -I for flipY and must therefore add 180 degrees around Y.
    let yaw = s.steps.iter().fold(325., |yaw, &Step(at, a)| {
        if let Action::CameraY(delta) = a
            && at <= t
        {
            yaw + delta * (1. - 0.9f32.powi(i32::from(t - at)))
        } else {
            yaw
        }
    });
    let [x,z] = plate_origin(s).map(|n| n + 2.5);
    SceneView::new([x, if s.id == "gearbox" { 2. } else { 1. }, z], yaw, 35., if sails::is(s){27.}else{30.})
}

/// Java PonderUI draws a shadow below y=0, from alpha 0x66 to zero
/// over four blocks on the front-facing edges of the 5×5 base plate.
/// Project it before the geometry so the native base can cover it;
/// projected shadows don't have Java's shared per-pixel depth.
fn platform_shadow(d: &mut dyn DrawContext, view: SceneView, size: [f32; 2], [x,z]: [f32; 2]) {
    platform_shadow_of(d, view, size, [x, z, 5.], 0.);
}
/// То же для подложки со стороной `side`; `flash` — вспышка в конце сцены (`finishingFlash`).
fn platform_shadow_of(d: &mut dyn DrawContext, view: SceneView, size: [f32; 2], [x,z,side]: [f32; 3], flash: f32) {
    let [hx,hz] = [x+side, z+side];
    let depth0 = projection(view, size, [0.; 3])[2];
    for (normal, a, b) in [
        ([0., 0., -1.], [x, 0., z], [hx, 0., z]),
        ([0., 0., 1.], [x, 0., hz], [hx, 0., hz]),
        ([-1., 0., 0.], [x, 0., z], [x, 0., hz]),
        ([1., 0., 0.], [hx, 0., z], [hx, 0., hz]),
    ] {
        if projection(view, size, normal)[2] <= depth0 {
            continue;
        }
        let point = |p: [f32; 3], y| {
            let [x, y, _] = projection(
                view,
                size,
                [p[0] + normal[0] / 1024., y, p[2] + normal[2] / 1024.],
            );
            [x, y]
        };
        for i in 0..48 {
            let y0 = -4. * i as f32 / 48.;
            let y1 = -4. * (i + 1) as f32 / 48.;
            d.quad(
                [point(a, y0), point(b, y0), point(b, y1), point(a, y1)],
                alpha(0x6600_0000, 1. - (i as f32 + 0.5) / 48.),
            );
        }
        if flash > 1. / 64. {
            // `PonderUI.renderScene`: полоса света от подложки вверх, растёт и сходит на нет.
            let k = 1. - (2. * flash * flash - 1.).powi(2);
            let high = 0.5 + k * 0.75;
            if k > 0. {
                for i in 0..16 {
                    let y = |i: i32| high * i as f32 / 16.;
                    d.quad([point(a, y(i + 1)), point(b, y(i + 1)), point(b, y(i)), point(a, y(i))], alpha(0xaac6_ffc9, flash * (1. - (i as f32 + 0.5) / 16.)));
                }
            }
        }
    }
}

fn speech_x([w, h]: [f32; 2], at: [f32; 2], near: bool) -> f32 {
    let dy = (h / 2. - at[1] - 10.) / 100.;
    let x = w * (6. / 8. - (1. / 8.) * dy * dy);
    (if near { x.min(at[0] + 50.) } else { x }).floor()
}

fn speech_color(tint: Option<u32>) -> u32 {
    let color = tint.unwrap_or(WHITE);
    let mut mixed = 0xff00_0000;
    for i in [0, 8, 16] {
        mixed |= (((color >> i & 0xff) + (0xffff_dd >> i & 0xff)) / 2) << i;
    }
    mixed
}

// PonderProgressBar + KeyframeInstruction: addKeyframe is immediate; only lazy markers add 6.
// Totals are the original blocked idle time, not the partial player's
// extra hold/fade. Extracted with Schedule from each pinned original method.
fn source_progress(s: &story::Story) -> (u16, &'static [u16]) {
    match s.id {
        "shaft" => (65, &[]),
        "shaft_casing" => (124, &[]),
        "clutch" => (195, &[131]),
        "gearshift" => (315, &[141]),
        "creative_motor" => (185, &[121]),
        "hand_crank" => (279, &[138, 205]),
        "cogwheel" => (205, &[141]),
        "deployer_redstone" => (358, &[109, 293]),
        "powered_latch" | "powered_toggle_latch" => (354, &[36, 250]),
        "large_cogwheel" => (190, &[]),
        "gearbox" => (360, &[156]),
        "speedometer" => (431, &[45,177,307]),
        "stressometer" => (456, &[45,202,332]),
        // MarkAsFinishedInstruction.onScheduled() stops inclusive timeline counting here; playback continues to 298.
        "fan_direction" => (198, &[83,167]),
        "sail"=>(418,&[50,130,273,377]),
        "sail_frame"=>(164,&[50,130]),
        "analog_lever" => (384, &[41,152,263]),
        "chain_drive" => (302, &[76,235]),
        "cog_speedup" => (390, &[101,261]),
        "cogwheel_casing" => (395, &[107,202,296]),
        // Two scene.addKeyframe() calls; 391 is the settling playback tail, not the progress-bar end.
        "water_wheel" => (386, &[145, 245]),
        "large_water_wheel" => (569, &[155,276,428]),
        "pulse_extender" => (456, &[36,269]),
        "pulse_repeater" => (351, &[84,164]),
        _ => (s.ticks, &[]),
    }
}

fn progress_rect([w, h]: [f32; 2]) -> [f32; 4] {
    let width = (w - 12.).clamp(2., 220.);
    [(w / 2.).floor() - width / 2., h - 27., width, 1.]
}

fn seek_target(s: &story::Story, r: [f32; 4], point: [f32; 2]) -> Option<u16> {
    let (total, frames) = source_progress(s);
    seek_to(total, frames, r, point)
}
fn seek_to(total: u16, frames: &[u16], [x, y, w, h]: [f32; 4], point: [f32; 2]) -> Option<u16> {
    let &last = frames.last()?;
    if !inside([x, y - 3., w + 4., h + 23.], point) {
        return None;
    }
    let at = (((point[0] - x) / (w + 4.)) * f32::from(total)) as u16;
    if at >= total || (at > last && total - at < (at - last) / 2) {
        return Some(total);
    }
    Some(
        frames
            .iter()
            .copied()
            .take_while(|&f| f <= at)
            .last()
            .unwrap_or(0),
    )
}

fn progress(d: &mut dyn DrawContext, (total, frames): (u16, &[u16]), size: [f32; 2], t: u16, mouse: [f32; 2]) {
    let r @ [x, y, w, _] = progress_rect(size);
    box_element(d, r, 0xff00_0000, CHROME);
    let tx = t.min(total);
    let now = (f32::from(tx) - 1. + 0.5_f32.powi(i32::from(tx))).max(0.);
    let fill = if t > total {
        1.
    } else {
        now / f32::from(total.max(1))
    };
    let left = x - 2.;
    let top = y - 2.;
    d.fill([left, top + 1., (w + 4.) * fill, 2.], 0x80aa_aadd);
    d.fill([left, top + 3., (w + 4.) * fill, 1.], 0x50aa_aadd);
    let hover = seek_to(total, frames, r, mouse);
    let draw_mark = |d: &mut dyn DrawContext, at: u16, mark: f32, selected: bool| {
        let (a, b) = if selected {
            (0xe0ff_ffff, 0xe0d0_d0d0)
        } else {
            (0x70ff_ffff, 0x70d0_d0d0)
        };
        d.fill_gradient([mark, top, 2., if selected { 9. } else { 5. }], a, b);
        if selected {
            d.fill_gradient([mark, top + 9., 2., 8.], b, a);
            let label = if t < at { ">" } else { "<" };
            let lx = if t < at {
                mark - 2. - d.text_width(label)
            } else {
                mark + 4.
            };
            d.text(label, [lx, top + 10.], b, false);
        }
    };
    if hover == Some(0) {
        draw_mark(d, 0, left, true);
    }
    for &at in frames {
        let pos = (f32::from(at) / f32::from(total.max(1)) * (w + 2.)).floor();
        draw_mark(d, at, left + pos, hover == Some(at));
    }
    if hover == Some(total) {
        draw_mark(d, total, left + w + 4., true);
    }
}

fn box_text(
    d: &mut dyn DrawContext,
    text: &str,
    at: [f32; 2],
    size: [f32; 2],
    tint: Option<u32>,
    near: bool,
    bare: bool,
    fade: f32,
) {
    if fade < 1. / 16. || size[0] < 40. || size[1] < 60. {
        return;
    }
    // TextWindowElement uses a box to the right of the target and a two-pixel
    // stroke, not a tooltip placed above the component.
    let x = speech_x(size, at, near).clamp(14., (size[0] - 60.).max(14.));
    let Some(lines) = wrap_index_text(text, (size[0] - x).min(180.), &|line| d.text_width(line))
    else {
        return;
    };
    let width = lines.iter().map(|line| line.width).fold(0., f32::max);
    let height = (9. * lines.len() as f32 - 1.).max(0.);
    let y = at[1].floor().clamp(48., (size[1] - height - 57.).max(48.));
    let text_color = speech_color(tint);
    box_element(d, [x - 10., y + 3., width, height], 0xff00_0000, SPEECH);
    let x1 = at[0].clamp(0., size[0]);
    let x2 = x1 + (x - x1) * fade;
    if !bare && (x1 - x2).abs() > 0.01 {
        let left = x1.min(x2);
        let len = (x1 - x2).abs();
        d.fill([left, y, len, 1.], text_color);
        d.fill_gradient([left, y + 1., len, 1.], 0xff49_4949, 0xff39_3939);
    }
    for (i, line) in lines.iter().enumerate() {
        d.text(
            &line.text,
            [x - 10., y + 3. + 9. * i as f32],
            alpha(text_color, fade),
            false,
        );
    }
}

/// `TextWindowElement` без цели (`independent`): посередине, без линии.
fn free_text(d: &mut dyn DrawContext, text: &str, size: [f32; 2], y: f32, tint: Option<u32>, fade: f32) {
    if fade < 1. / 16. || size[0] < 40. {
        return;
    }
    let x = speech_x(size, [size[0] / 2., y], false).clamp(14., (size[0] - 60.).max(14.));
    let Some(lines) = wrap_index_text(text, (size[0] - x).min(180.), &|line| d.text_width(line)) else { return };
    let width = lines.iter().map(|line| line.width).fold(0., f32::max);
    let color = speech_color(tint);
    box_element(d, [x - 10., y + 3., width, (9. * lines.len() as f32 - 1.).max(0.)], 0xff00_0000, SPEECH);
    for (i, line) in lines.iter().enumerate() {
        d.text(&line.text, [x - 10., y + 3. + 9. * i as f32], alpha(color, fade), false);
    }
}
/// Уголок окошка 8×8 из `ponder:gui/widgets`, повёрнутый на `turns` четвертей по часовой стрелке.
fn turned_tip(d: &mut dyn DrawContext, u: f32, [x, y]: [f32; 2], turns: u8, tint: Option<u32>) {
    if turns == 0 {
        d.sprite(WIDGETS, [u, 24., 8., 8.], [x, y, 8., 8.], tint);
        return;
    }
    for sy in 0..8 {
        for sx in 0..8 {
            let (dx, dy) = match turns {
                1 => (7 - sy, sx),
                2 => (7 - sx, 7 - sy),
                _ => (sy, 7 - sx),
            };
            d.sprite(WIDGETS, [u + sx as f32, 24. + sy as f32, 1., 1.], [x + dx as f32, y + dy as f32, 1., 1.], tint);
        }
    }
}

fn item_key(h: &dyn ClientHost, key: &str) -> Option<mod_api::ItemKey> {
    let id = Identifier::parse(key).ok()?;
    h.item_key(&id)
}
// Create's encased shafts are blocks without a registered inventory item.
// Use the real original item meshes via two private item-model definitions.
// The ordinary shaft ItemKey is only the local GUI renderer's required
// carrier; its own model is never drawn as a substitute.
#[derive(Clone, Copy)]
struct EncasedIcon {
    subject: &'static str,
    definition_id: &'static str,
    definition_file: &'static str,
    model_id: &'static str,
    model_file: &'static str,
    part_id: &'static str,
    part_file: &'static str,
    textures: [&'static str; 4],
}
const ENCASED_ICONS: [EncasedIcon; 2] = [
    EncasedIcon {
        subject: "create:andesite_encased_shaft",
        definition_id: "physblock:ponder_andesite_encased_shaft",
        definition_file: "physblock:items/ponder_andesite_encased_shaft.json",
        model_id: "create:item/andesite_encased_shaft",
        model_file: "create:models/item/andesite_encased_shaft.json",
        part_id: "create:block/encased_shaft/item_andesite",
        part_file: "create:models/block/encased_shaft/item_andesite.json",
        textures: [
            "create:textures/block/andesite_casing.png",
            "create:textures/block/gearbox.png",
            "create:textures/block/axis.png",
            "create:textures/block/axis_top.png",
        ],
    },
    EncasedIcon {
        subject: "create:brass_encased_shaft",
        definition_id: "physblock:ponder_brass_encased_shaft",
        definition_file: "physblock:items/ponder_brass_encased_shaft.json",
        model_id: "create:item/brass_encased_shaft",
        model_file: "create:models/item/brass_encased_shaft.json",
        part_id: "create:block/encased_shaft/item_brass",
        part_file: "create:models/block/encased_shaft/item_brass.json",
        textures: [
            "create:textures/block/brass_casing.png",
            "create:textures/block/brass_gearbox.png",
            "create:textures/block/axis.png",
            "create:textures/block/axis_top.png",
        ],
    },
];
fn encased_icon(subject: &str) -> Option<usize> {
    ENCASED_ICONS
        .iter()
        .position(|icon| icon.subject == subject)
}
fn verify_icon(
    icon: EncasedIcon,
    mut resource: impl FnMut(&str) -> Option<Vec<u8>>,
) -> Result<(), &'static str> {
    let json = |r: &mut dyn FnMut(&str) -> Option<Vec<u8>>, id: &'static str| {
        let b = r(id).ok_or(id)?;
        mod_api::serde_json::from_slice::<mod_api::serde_json::Value>(&b).map_err(|_| id)
    };
    let d = json(&mut resource, icon.definition_file)?;
    if d["model"]["type"].as_str() != Some("minecraft:model")
        || d["model"]["model"].as_str() != Some(icon.model_id)
    {
        return Err(icon.definition_file);
    }
    if json(&mut resource, icon.model_file)?["parent"].as_str() != Some(icon.part_id) {
        return Err(icon.model_file);
    }
    if json(&mut resource, icon.part_file)?["parent"].as_str()
        != Some("create:block/encased_shaft/item")
    {
        return Err(icon.part_file);
    }
    const GEOMETRY: &str = "create:models/block/encased_shaft/item.json";
    if json(&mut resource, GEOMETRY)?["elements"]
        .as_array()
        .is_none_or(|xs| xs.is_empty())
    {
        return Err(GEOMETRY);
    }
    for tex in icon.textures {
        if resource(tex).is_none_or(|raw| !raw.starts_with(b"\x89PNG\r\n\x1a\n")) {
            return Err(tex);
        }
    }
    Ok(())
}
fn draw_subject_icon(
    h: &dyn ClientHost,
    d: &mut dyn DrawContext,
    u: &Ui,
    subject: &str,
    at: [f32; 2],
    size: f32,
) -> Option<&'static str> {
    if let Some(slot) = encased_icon(subject) {
        let icon = ENCASED_ICONS[slot];
        let bad = u.encased_icons[slot].or_else(|| match item_key(h, story::SHAFT) {
            Some(carrier) if d.item_model(carrier, icon.definition_id, at, size) => None,
            Some(_) => Some(icon.definition_file),
            None => Some(story::SHAFT),
        });
        if bad.is_some() {
            center(d, "!", at[0] + size * 0.5, at[1] + size * 0.25, WHITE);
        }
        bad
    } else {
        if let Some(k) = item_key(h, subject) {
            d.item(k, at, size);
        }
        None
    }
}

fn localized_item(h: &dyn ClientHost, id: &str) -> String {
    h.translate(&crate::displaylink::block_name_key(h, id))
        .or_else(|| h.translate(&format!("item.{}", id.replace(':', "."))))
        .unwrap_or_else(|| id.to_owned())
}

/// `PonderUI.renderSceneInformation`: значок предмета, «Размышляем над…» и название сцены.
fn scene_info(h: &dyn ClientHost, d: &mut dyn DrawContext, u: &Ui, title: &str, subject: &str, mouse: [f32; 2]) {
    let w = u.size[0];
    let lines = wrap_index_text(title, (w - 70.).clamp(10., 180.), &|line| {
        d.text_width(line)
    });
    let title_width = lines.as_ref().map_or(0., |lines| {
        lines.iter().map(|line| line.width).fold(0., f32::max)
    });
    let title_height = lines.as_ref().map_or(9., |lines| lines.len() as f32 * 9.);
    streak(d, 55., 19., 26. + title_height, 70. + title_width, 30.);
    box_element(d, [21., 21., 30., 30.], 0xff00_0000, CHROME);
    if let Some(id) = draw_subject_icon(h, d, u, subject, [20., 20.], 32.)
        && inside([17., 17., 38., 38.], mouse)
    {
        let text = format!("{}: {id}", lang(h, "missing_icon"));
        let _ = d.gui_tooltip(&[mod_api::Text::literal(&text)], mouse);
    }
    d.text(&lang(h, "pondering"), [59., 25.], MUTED, false);
    if let Some(lines) = lines {
        for (i, line) in lines.iter().enumerate() {
            d.text(&line.text, [59., 39. + 9. * i as f32], WHITE, false);
        }
    }
}

/// Сцена из файла.
fn draw_file(h: &dyn ClientHost, d: &mut dyn DrawContext, u: &mut Ui, page: Page, mouse: [f32; 2]) {
    let Some(mut s) = u.show.take() else { return };
    let Page::Story(subject, ix) = page else { return };
    let size @ [w, hgt] = u.size;
    let find = u.identify.then_some(mouse);
    let found = s.draw(h, d, size, find);
    let (total, frames, now) = s.progress();
    if let Some(found) = found {
        scene_info(h, d, u, &s.title(h), subject, mouse);
        progress(d, (total, &frames), size, now, mouse);
        if !u.identify {
            s.overlays(h, d, size);
        } else if mouse[1] < hgt - 80. && !buttons(page, size).iter().any(|b| inside(b.0, mouse)) {
            let tip = match found {
                Some(state) => localized_item(h, crate::kinetics::block_of(&state)),
                None => lang(h, "identify_mode").replacen("%1$s", "Q", 1).replacen("%s", "Q", 1),
            };
            let _ = d.gui_tooltip(&[mod_api::Text::literal(&tip)], mouse);
        }
        // `PonderUI.renderNextUp`.
        let up = show::next_up(s.after);
        if up > 1. / 16. && let Some(next) = scene_title(h, subject, ix + 1) {
            let right = buttons(page, size).into_iter().find(|b| b.1 == Activate::Next).map_or([w / 2., hgt - 51.], |b| [b.0[0] + 10., b.0[1]]);
            let words = lang(h, "next_up");
            let wide = d.text_width(&next).max(d.text_width(&words)) + 5.;
            let [x, y] = [right[0], right[1] - 6. + up * 5.];
            box_element(d, [x - wide / 2., y - 30., wide, 20.], 0xff00_0000, CHROME);
            for (u, tint) in [(0., None), (8., Some(CHROME.1))] {
                turned_tip(d, u, [x - 4., y - 9.], 0, tint);
            }
            for (i, (line, color)) in [(words, MUTED), (next, WHITE)].into_iter().enumerate() {
                let tw = d.text_width(&line);
                d.text(&line, [x - tw / 2., y - 29. + 10. * i as f32], color, true);
            }
        }
    } else {
        center(d, &lang(h, "missing_scene"), w / 2., hgt / 2., WHITE);
        // Автору сцены: что именно не понравилось движку.
        if let Some(e) = &s.error {
            center(d, e, w / 2., hgt / 2. + 12., MUTED);
        }
    }
    u.show = Some(s);
}
/// Название сцены предмета по номеру.
fn scene_title(h: &dyn ClientHost, subject: &str, ix: usize) -> Option<String> {
    let id = *story::choices(subject)?.get(ix)?;
    if let Some(s) = story::at_scene(id) {
        return Some(create_lang(h, s.id, "header"));
    }
    let (ns, name) = library::file(id)?.split_once(':')?;
    // Свои файлы описывают сцены Create: их названия лежат в языке Create.
    let ns = if ns == "physblock" { "create" } else { ns };
    h.translate(&format!("{ns}.ponder.{name}.header"))
}

fn draw_story(
    h: &dyn ClientHost,
    d: &mut dyn DrawContext,
    u: &Ui,
    id: usize,
    s: &story::Story,
    subject: &str,
    mouse: [f32; 2],
) {
    let Some(loaded) = &u.loaded else { return };
    let [w, hgt] = u.size;
    if s.id==fan::STORY.id && !d.sprite(fan_parrot::SKINS[u.bird_variant],[0.,0.,1.,1.],[w+1.,hgt+1.,1.,1.],None){
        center(d,&lang(h,"missing_scene"),w/2.,hgt/2.,WHITE);return;
    }
    let scroll_available = loaded.1.is_some() && d.sprite(belt::ATLAS_SCROLL, [0., 0., 1., 1.], [w + 1., hgt + 1., 1., 1.], None);
    if s.id == "gearbox" && !scroll_available {
        // Verify the actual GUI atlas, not merely the existence of the PNG in
        // the pack. This offscreen probe cannot paint a substitute belt.
        center(d, &lang(h, "missing_scene"), w / 2., hgt / 2., WHITE);
        return;
    }
    let t = u.tick;
    let view = original_scene_view(s, t);
    if matches!(s.id,"pulse_extender"|"pulse_repeater") && !d.sprite(bounds::WHITE_SPRITE,
        [0.,0.,1.,1.],[w+1.,hgt+1.,1.,1.],None) {
        center(d, &lang(h,"missing_scene"), w/2.,hgt/2.,WHITE);
        return;
    }
    if sails::is(s) && !d.sprite(bounds::WHITE_SPRITE,[0.,0.,1.,1.],[w+1.,hgt+1.,1.,1.],None){center(d,&lang(h,"missing_scene"),w/2.,hgt/2.,WHITE);return;}
    let large_wheel=s.id==bigwater::STORY.id;
    let is_water = s.id == water::WATER.id || large_wheel;
    let current_level=|pos|if large_wheel{bigwater::level(pos)}else{water::level(pos)};
    let current_wheel=if large_wheel{bigwater::WHEEL}else{water::WHEEL};
    if is_water && ![water_mesh::FLOW, water_mesh::STILL,bounds::WHITE_SPRITE].into_iter().all(|sprite| d.sprite(sprite, [0.,0.,1.,1.], [w + 1.,hgt + 1.,1.,1.], None)) {
        center(d, &lang(h, "missing_scene"), w / 2., hgt / 2., WHITE);
        return;
    }
    let water_frame = is_water.then(|| if large_wheel {bigwater::cells(h,&loaded.0,t)}else{water::local_cells(h, &loaded.0, t)});
    let mut shown = Vec::with_capacity(loaded.0.len());
    let mut identified = Vec::with_capacity(loaded.0.len());
    let mut rotation = rotors::Rotors::new();
    let mut sections = native_sections::PoseList::default();
    let mut expected_diode=None;
    let empty = h.block_state_id(rotors::CARRIER);
    for (&pos, &first) in &loaded.0 {
        let Some((offset, fade)) = story::reveal_track(s, pos, f32::from(t)) else {
            continue;
        };
        let belt_cell = s.id == "gearbox" && pos[0] == 3 && pos[2] == 6;
        let fake_floor=large_wheel && bigwater::strip(pos) && t<30;
        let moved = fake_floor || matches!(s.id, "large_cogwheel" | "gearbox") && (pos[1] == 2 || belt_cell)
            || s.id == "chain_drive" && story::chain_slide(pos)
            || s.id == "cog_speedup" && matches!(pos,[3,1,2] | [3,2,3])
            || s.id == cogcase::STORY.id && pos[1]>0
            || is_water && (current_level(pos).is_some() || pos == current_wheel || !large_wheel && Some(first) == empty);
        // Bespoke independent pieces retain their existing local transformations.
        // All other blocks, including arbitrary baked terrain/real BEs, can now
        // slide with the source section even when only partly revealed.
        if !sections.reveal(shown.len(),offset,fade,moved){continue;}
        let sail_turn=if sails::is(s) && sails::moving(pos){sails::angle(s,t)}else{0.};
        if sail_turn!=0. && !sections.rotate(shown.len(),[0.,sail_turn,0.],sails::PIVOT){center(d,&lang(h,"missing_scene"),w/2.,hgt/2.,WHITE);return;}
        let mut state = first;
        if s.circuit() {
            if let Some(next) = story::circuit_state(s, pos, t) {
                let Some(resolved) = h.block_state_id(next) else {
                    center(d, &lang(h, "missing_scene"), w / 2., hgt / 2., WHITE);
                    return;
                };
                state = resolved;
            }
        } else {
            for &Step(at, a) in s.steps.iter() {
                if at > t {
                    break;
                }
                match a {
                    Action::Set(p, block) if p == pos => {
                        if let Some(replacement) = h.block_state_id(block) {
                            state = replacement;
                        }
                    }
                    Action::WirePower(p, value) if p == pos => {
                        let replaced = h.block_state_string(state)
                            .and_then(|before| story::wire_power(&before, value))
                            .and_then(|next| h.block_state_id(&next));
                        let Some(replacement) = replaced else {
                            center(d, &lang(h, "missing_scene"), w / 2., hgt / 2., WHITE);
                            return;
                        };
                        state = replacement;
                    }
                    Action::Power(area, active) if area.has(pos) => {
                        if let Some(before) = h.block_state_string(state)
                            && let Some(changed) = story::power_state(&before, active)
                            && let Some(replacement) = h.block_state_id(&changed)
                        {
                            state = replacement;
                        }
                    }
                    _ => {}
                }
            }
        }
        // Picking/Identify retains the genuine cell/state, never the GUI carrier.
        let swap = story::cog_swap(s,pos,t);
        let mut center_pos = std::array::from_fn(|i| pos[i] as f32 + 0.5 + offset[i]);
        if let Some((shift,angle)) = swap {
            let from: [f32;3] = std::array::from_fn(|i| pos[i] as f32 + 0.5 - story::COG_PIVOT[i]);
            let m = crate::kinetics::rot(0, angle);
            center_pos = std::array::from_fn(|i| {
                story::COG_PIVOT[i] + shift[i] + (0..3).map(|j| m[i][j]*from[j]).sum::<f32>()
            });
        }
        if sail_turn!=0. {center_pos=sails::identify(pos,center_pos,sail_turn);}
        let extra_shift = if s.id==cogcase::STORY.id { [0.,cogcase::shift(pos,t),0.] } else if is_water && current_level(pos).is_some() {if large_wheel{bigwater::shift(t)}else{water::shift(t)}} else { [0.;3] };
        for i in 0..3 { center_pos[i] += extra_shift[i]; }
        // Original Ponder's Identify ray has ClipContext.Fluid.NONE.
        if !is_water || current_level(pos).is_none() {
            identified.push((center_pos, state, (is_water && Some(first) == empty).then_some(water::SCAFFOLD)));
        }
        let state_name = h.block_state_string(state);
        if s.id=="stressometer" && let Some((rotation,pivot))=state_name.as_deref().and_then(|name|stress::crusher(pos,name,t,u.ponder_clock)) {
            // Both real replacements are after their original section reveal; nothing
            // else occupies this index. Bail instead of presenting overlapping poses.
            if !sections.rotate(shown.len(),rotation,pivot) {
                center(d,&lang(h,"missing_scene"),w/2.,hgt/2.,WHITE);return;
            }
            shown.push(native_sections::lit(SceneBlock::new(pos,state,None),fade));continue;
        }
        let kinetic = state_name.as_deref().and_then(crate::kinetics::parse);
        let slide = if moved && s.id==cogcase::STORY.id {std::array::from_fn(|i|offset[i]+extra_shift[i])} else if moved { offset } else { [0.; 3] };
        let water_piece = water_frame.as_ref().and_then(|cells| {
            if current_level(pos).is_some() {
                Some(rotors::Piece::Water(water_mesh::mesh(pos, |p| cells.get(&p).copied().unwrap_or(water_mesh::Cell::Air)), std::array::from_fn(|i| slide[i] + extra_shift[i])))
            } else if pos == current_wheel {
                Some(if large_wheel {rotors::Piece::BigWaterWheel{tick:t,slide}} else {rotors::Piece::WaterWheel {tick:t,slide}})
            } else if fake_floor {
                let name=state_name.as_deref()?;
                if !matches!(name,"minecraft:snow_block"|"minecraft:white_concrete"){return None;}
                Some(rotors::Piece::BigWaterStrip(h.block_key(name)?,bigwater::strip_offsets(t)?))
            } else if !large_wheel && Some(first) == empty {
                Some(rotors::Piece::WaterScaffold(slide))
            } else { None }
        });
        let case_piece=(s.id==cogcase::STORY.id && pos[1]>0).then(|| cogcase::piece(h,state_name.as_deref()?)).flatten().map(|case|rotors::Piece::CogCase(case,slide));
        let piece = case_piece.or(water_piece).or_else(|| kinetic.and_then(|node| {
            let name = state_name.as_deref()?;
            let piece = if s.id == "gearbox" && story::gearbox_center(pos) && node.kind == crate::kinetics::Kind::Gearbox {
                rotors::Piece::Gearbox { slide, tick: t }
            } else if belt_cell {
                let degrees = -32. * 0.3 * f32::from(t);
                rotors::Piece::Belt { art: loaded.1.as_ref()?.clone(), belt: crate::kinetics::parse_belt(name)?, view, degrees, slide }
            } else {
                let rotor = rotors::Rotor::from_block(name, node)?;
                if let Some((shift,turn_x)) = swap {
                    rotors::Piece::SectionRotor { rotor, shift, turn_x }
                } else {
                    rotors::Piece::Rotor(rotor, slide)
                }
            };
            Some(piece)
        }));
        if let Some(piece) = piece {
            let Some(empty) = empty else {
                center(d, &lang(h, "missing_scene"), w / 2., hgt / 2., WHITE);
                return;
            };
            rotation.insert(pos, piece);
            shown.push(native_sections::lit(rotors::carrier(pos, empty),fade));
            continue;
        }
        if belt_cell || moved && fade < 1. {
            // A missing/unexpected moving part is an unavailable exact scene,
            // not permission to animate an unrelated proxy.
            center(d, &lang(h, "missing_scene"), w / 2., hgt / 2., WHITE);
            return;
        }
        let analog = story::analog_lever_at(s,pos) && state_name.as_deref().is_some_and(|st| {
            crate::kinetics::block_of(st) == crate::redstone::ANALOG_LEVER
        });
        let pulse = state_name.as_deref().map(crate::kinetics::block_of).filter(|n| pulse::gauge(s,pos,n,t).is_some());
        if pulse.is_some() || s.id==fan::STORY.id && pos==fan::FAN || sails::is(s)&&pos==sails::BEARING {expected_diode=Some(pos);}
        let entity = (kinetic.is_some() || analog || pulse.is_some()).then(|| {
            SceneBlockEntity::new(
                Identifier::parse(if let Some(name) = pulse { name } else if analog {
                    crate::redstone::ANALOG_LEVER
                } else if story::deployer_offset(s, pos, t).is_some() {
                    crate::deployer::DEPLOYER
                } else {
                    "create:kinetic"
                })
                .expect("fixed id"),
                mod_api::item::containers::ModBlockEntityFields {
                    nbt: Default::default(),
                    items: vec![],
                    data: vec![],
                },
            )
        });
        shown.push(native_sections::lit(SceneBlock::new(pos, state, entity),fade));
    }
    if s.id==fan::STORY.id {
        let (Some(empty),Some(art))=(empty,loaded.2.as_ref())else {center(d,&lang(h,"missing_scene"),w/2.,hgt/2.,WHITE);return;};
        // An original air cell, never in Identify; its stationary neutral carrier keeps
        // the same seeds across the bird's reveal, movement and skin rendering.
        if rotation.insert(fan::BIRD,rotors::Piece::FanBird {art:art.clone(),tick:t,clock:u.ponder_clock,variant:u.bird_variant}).is_some(){return;}
        shown.push(native_sections::lit(rotors::carrier(fan::BIRD,empty),fan::bird_fade(t)));
    }
    let hovered = if u.identify {
        identified
            .iter()
            .filter_map(|&(point, state, name)| {
                let p = projection(view, u.size, point);
                let dist = (p[0] - mouse[0]).powi(2) + (p[1] - mouse[1]).powi(2);
                (dist < (view.scale * 0.5).powi(2)).then_some((p[2], state, name))
            })
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, state, name)| (state, name))
    } else {
        None
    };
    let water_quads = if is_water { water_quads::take(&sections, &shown, &mut rotation) } else { Vec::new() };
    let any_geometry = !shown.is_empty() || !water_quads.is_empty();
    let [x,z] = plate_origin(s).map(|n| n as i32);
    let settled_floor = [[x, 0, z], [x, 0, z+4], [x+4, 0, z], [x+4, 0, z+4]]
        .into_iter()
        .all(|p| {
            loaded.0.contains_key(&p)
                && story::reveal_track(s, p, f32::from(t)).is_some_and(|(_, fade)| fade >= 1.)
        });
    if settled_floor {
        platform_shadow(d, view, u.size, plate_origin(s));
    }
    // The authored final bird flight stops at 298, but the real Fan and its
    // particle world continue to tick; Identify holds both and Replay rewinds.
    let sim=u32::from(t).saturating_add(if s.id==fan::STORY.id && t>=s.ticks {u.fan_tail}else{0});
    let scene = Scene::new(shown)
        .with_clock(mod_api::SceneClock::new((id + 1) as u32, u64::from(sim), 0.))
        .with_particles(burst(s, t,sim));
    if !draw_scene(d, [0., 0., w, hgt], scene, view, id, t, u.ponder_clock, rotation, expected_diode,&sections,&water_quads) && any_geometry {
        center(d, &lang(h, "missing_scene"), w / 2., hgt / 2., WHITE);
        return;
    }
    scene_info(h, d, u, &create_lang(h, s.id, "header"), subject, mouse);
    progress(d, source_progress(s), u.size, t, mouse);
    if let Some((state, name)) = hovered
        && let Some(name) = name.map(ToOwned::to_owned).or_else(|| h.block_state_string(state))
    {
        let at = localized_item(h, crate::kinetics::block_of(&name));
        let _ = d.gui_tooltip(&[mod_api::Text::literal(&at)], mouse);
    }
    if !u.identify {
        for &Step(at, a) in s.steps.iter() {
            if at > t {
                break;
            }
            if let Some((len, key, point, tint)) = a.speaking()
                && (t < at + len || matches!(s.id, "large_cogwheel" | "gearbox" | "speedometer" | "stressometer" | "analog_lever" | "chain_drive" | "cog_speedup" | "pulse_extender" | "pulse_repeater" | "cogwheel_casing" | "large_water_wheel" | "fan_direction" | "sail" | "sail_frame") && t < at + len + 10)
            {
                let [x, y, _] = projection(view, u.size, point);
                let near = !(s.id == "cogwheel" && key == "text_1");
                let tint = if matches!((s.id, key), ("clutch" | "gearshift", "text_2")) {
                    Some(0xffff_5d6c)
                } else {
                    tint
                };
                let dt = f32::from(t - at) + 1.;
                let fade = if matches!(s.id, "large_cogwheel" | "gearbox" | "speedometer" | "stressometer" | "analog_lever" | "chain_drive" | "cog_speedup" | "pulse_extender" | "pulse_repeater" | "cogwheel_casing" | "large_water_wheel" | "fan_direction" | "sail" | "sail_frame") {
                    overlay_fade(t - at, len)
                } else {
                    (dt / 5.).min(1.).powi(2)
                };
                box_text(
                    d,
                    &create_lang(h, s.id, key),
                    [x, y],
                    u.size,
                    tint,
                    near, false,
                    fade,
                );
            }
            match a {
                Action::PointedRmb(len,point,item,direction) => {
                    let [x,y,_]=projection(view,u.size,point);
                    cog_rmb_item(h,d,[x,y],overlay_fade(t-at,len),item,direction);
                }
                Action::RightClick {
                    len,
                    item,
                    at: point,
                    down: _,
                } if matches!(s.id, "chain_drive" | "water_wheel" | "large_water_wheel") => {
                    let [x,y,_] = projection(view,u.size,point);
                    authored_rmb_item(h,d,[x,y],overlay_fade(t-at,len),item);
                }
                Action::RightClick {len, item, at:point, down } if t < at + len => {
                    let [x, y, _] = projection(view, u.size, point);
                    let y = if down { y - 23. } else { y + 2. };
                    frame(d, [x - 16., y, 36., 20.], false, true);
                    if let Some(k) = item_key(h, item) {
                        d.item(k, [x - 13., y + 2.], 16.);
                    }
                    if !d.sprite(
                        WIDGETS,
                        [32., 64., 16., 16.],
                        [x + 3., y + 2., 16., 16.],
                        None,
                    ) {
                        d.text("RMB", [x + 1., y + 6.], WHITE, true);
                    }
                }
                Action::RightItem(len, point, item) => {
                    let [x,y,_] = projection(view, u.size, point);
                    gauge_item(h,d,[x,y],overlay_fade(t-at,len),item);
                }
                Action::Outline(len, color, lo, hi) if !is_water && t < at + len => {
                    circuit_outline(d, view, u.size, lo, hi, color);
                }
                Action::Hands(len, point) | Action::SneakHands(len, point) => {
                    let [x, y, _] = projection(view, u.size, point);
                    let text = matches!(a, Action::SneakHands(..)).then(|| {
                        h.translate("ponder.ponder.shared.sneak_and").unwrap_or_else(|| "Shift +".to_owned())
                    });
                    latch_input(d, [x, y], overlay_fade(t - at, len), text.as_deref());
                }
                Action::Click {
                    len,
                    at: point,
                    sneak,
                } if t < at + len => {
                    let [x, y, _] = projection(view, u.size, point);
                    let russian = is_russian(h);
                    let label = match (russian, sneak) {
                        (true, true) => "Shift + ПКМ",
                        (true, false) => "ПКМ",
                        (false, true) => "Shift + RMB",
                        (false, false) => "RMB",
                    };
                    let width = d.text_width(label) + 8.;
                    frame(d, [x - width / 2., y - 22., width, 18.], false, true);
                    center(d, label, x, y - 17., WHITE);
                }
                _ => {}
            }
        }
    }
}

fn original_art(d: &mut dyn DrawContext, [w, h]: [f32; 2], logo: bool) -> bool {
    let probe = |d: &mut dyn DrawContext, id| {
        d.sprite(id, [0., 0., 1., 1.], [w + 1., h + 1., 1., 1.], None)
    };
    probe(d, WIDGETS) && (!logo || probe(d, LOGO))
}

pub(crate) fn render(h: &dyn ClientHost, d: &mut dyn DrawContext, mouse: [f32; 2]) {
    if !showing(h) {
        return;
    }
    let mut u = ui();
    let Some(page) = u.page else { return };
    u.size = d.size();
    let [w, hgt] = u.size;
    // Ponder uses the game's menu background. The pinned SDK can't render
    // Java's framebuffer blur; use the native in-world menu background.
    d.draw_menu_background([0., 0., w, hgt], true);
    // An offscreen lookup checks the actual UI atlas sprite, not just
    // the existence of a file in an archive. It paints no visible substitute.
    let has_art = original_art(d, u.size, page == Page::Tags);
    if !has_art {
        let label = lang(h, "missing_art");
        d.text(
            &label,
            [(w - d.text_width(&label) - 8.).max(0.), 7.],
            MUTED,
            false,
        );
    }
    let targets = buttons(page, u.size);

    if u.show.is_some() {
        draw_file(h, d, &mut u, page, mouse);
    } else if let Some((i, s)) = current(page) {
        let Page::Story(item, _) = page else { return };
        draw_story(h, d, &u, i, s, item, mouse);
    } else if page.index_no().is_some() {
        let title = lang(h, "index_title");
        let description = lang(h, "index_description");
        if let Some(intro) = index_intro_layout(u.size, &targets, &title, &description, |line| {
            d.text_width(line)
        }) {
            if intro.scale == 1. {
                let width = intro.title.iter().map(|line| line.width).fold(0., f32::max);
                streak(
                    d,
                    w / 2.,
                    intro.start - 5.,
                    20.,
                    width / 2. + 36.,
                    width / 2. + 36.,
                );
            }
            draw_index_intro(d, w, &intro);
        }
        let g=index_grid::grid(u.size,story::subjects().len(),page.index_no().unwrap_or(0));
        if g.pages>1 {
            let text=format!("Page {}/{}",g.page+1,g.pages);
            let width=d.text_width(&text);
            let y=g.prev[1]+4.;
            let x=(w*0.5).floor();
            // Source page number at the bottom of maxScreenArea+14, scale 1.5.
            let _=d.gui_paint(&[
                mod_api::GuiDraw::Push(vec![mod_api::client::hud_layout::PoseOp::Translate(x,y),mod_api::client::hud_layout::PoseOp::Scale(1.5,1.5)]),
                mod_api::GuiDraw::Text{text:mod_api::Text::literal(text),x:-(width as i32/2),y:0,color:WHITE,shadow:false},mod_api::GuiDraw::Pop]);
        }
    } else {
        let text = match page {
            Page::Tag(topic) => topic.title(h),
            _ => lang(h, "welcome"),
        };
        if page == Page::Tags && w >= 270. {
            let left = w / 2. - 120.;
            box_element(d, [left, 30., 30., 30.], 0xff00_0000, CHROME);
            streak(d, left + 34., 27., 36., (w - left - 34.).min(280.), 0.);
            let _ = d.sprite(LOGO, [0., 0., 32., 32.], [left - 1., 29., 32., 32.], None);
            d.text(&text, [left + 40., 40.], WHITE, false);
        } else {
            center(d, &text, w / 2., 55., WHITE);
        }
    }
    for (r, a, on) in targets {
        if !on && page.index_no().is_none() && matches!(a, Activate::Previous | Activate::Next) {
            continue;
        }
        let hot = inside(r, mouse);
        frame(d, r, hot, on);
        let [x, y, _, _] = r;
        let tip = match a {
            Activate::Subject(item) => {
                let title = localized_item(h, item);
                if let Some(id) = draw_subject_icon(h, d, &u, item, [x - 2., y - 2.], 24.) {
                    format!("{title}\n{}: {id}", lang(h, "missing_icon"))
                } else {
                    title
                }
            }
            Activate::Tag(topic) => {
                if let Some(k) = item_key(h, topic.icon()) {
                    d.item(k, [x - 2., y - 2.], 24.);
                }
                topic.title(h)
            }
            a => {
                let (n, f, k) = match a {
                    Activate::Previous => (0, "<", "previous"),
                    Activate::Back => (1, "×", "close"),
                    Activate::Next => (2, ">", "next"),
                    Activate::Identify => (3, "?", "identify"),
                    Activate::Restart => (4, "↻", "replay"),
                    Activate::Slow => (6, "••", "slow_text"),
                    _ => unreachable!(),
                };
                glyph(d, n, r, f, on);
                lang(h, k)
            }
        };
        if hot && !tip.is_empty() {
            if matches!(a, Activate::Subject(_)) {
                let _ = d.gui_tooltip(&[mod_api::Text::literal(&tip)], mouse);
            } else {
                let width = d.text_width(&tip);
                let left = (r[0] + r[2] / 2. - width / 2.).clamp(0., (w - width).max(0.));
                // Ponder's actual control labels sit under their button.
                d.text(
                    &tip,
                    [left, (r[1] + r[3] + 14.).min(hgt - 11.)],
                    MUTED,
                    false,
                );
            }
        }
    }
}
fn activate(u: &mut Ui, a: Activate) {
    let Some(p) = u.page else { return };
    match a {
        Activate::Back => {
            if let Some(back) = u.replaced.pop() {
                u.pending = Some(back);
            } else {
                u.close = true;
            }
        }
        Activate::Tag(topic) => {
            if u.replaced.len() < 8 {
                u.replaced.push(p);
            }
            u.pending = Some(Page::Tag(topic));
        }
        Activate::Subject(item) => {
            if u.replaced.len() < 8 {
                u.replaced.push(p);
            }
            u.pending = Some(Page::Story(item, 0));
        }
        Activate::Identify => u.identify = !u.identify,
        Activate::Slow => u.slow = !u.slow,
        Activate::Restart => {
            u.tick = 0;
            u.fan_tail=0;
            u.identify = false;
            if let Some(s) = &mut u.show {
                s.rewind = Some(0);
            }
        }
        a => {
            if let Some(page)=p.index_no() {
                let g=index_grid::grid(u.size,story::subjects().len(),page);
                if a==Activate::Next && g.page+1<g.pages { u.pending=Some(Page::index_at(g.page+1)); }
                else if a==Activate::Previous && g.page>0 {u.pending=Some(Page::index_at(g.page-1));}
            } else if let Page::Story(item, i) = p {
                let next = if a == Activate::Next {
                    i.checked_add(1)
                } else {
                    i.checked_sub(1)
                };
                if let Some(n) = next
                    && story::choices(item).is_some_and(|l| n < l.len())
                {
                    u.pending = Some(Page::Story(item, n));
                }
            }
        }
    }
}
pub(crate) fn mouse(h: &dyn ClientHost, point: [f32; 2], button: i32) -> bool {
    if !showing(h) || button != 0 {
        return false;
    }
    let mut u = ui();
    let Some(p) = u.page else { return false };
    if let Some((_, a, true)) = buttons(p, u.size).into_iter().find(|b| inside(b.0, point)) {
        activate(&mut u, a);
    } else if u.show.is_some() {
        let size = u.size;
        if let Some(s) = &mut u.show {
            let (total, frames, _) = s.progress();
            if let Some(at) = seek_to(total, &frames, progress_rect(size), point) {
                s.seek(h, u32::from(at));
            }
        }
    } else if let Some((_, s)) = current(p)
        && let Some(tick) = seek_target(s, progress_rect(u.size), point)
    {
        u.tick = tick;
        u.fan_tail=0;
    }
    true
}
fn key_action(key: &str) -> Option<Activate> {
    // Horizon's physical ScreenKeyPressedPreEvent names are key.keyboard.*.
    // Bare/Java aliases still describe the same keys, not remapped controls.
    let key = key.strip_prefix("key.keyboard.").unwrap_or(key);
    Some(match key {
        "left" | "ArrowLeft" => Activate::Previous,
        "right" | "ArrowRight" => Activate::Next,
        "down" | "ArrowDown" => Activate::Restart,
        "q" => Activate::Identify,
        "escape" | "Escape" | "e" => Activate::Back,
        _ => return None,
    })
}
pub(crate) fn key(h: &dyn ClientHost, key: &str) -> bool {
    if !showing(h) {
        return false;
    }
    let Some(action) = key_action(key) else {
        return false;
    };
    activate(&mut ui(), action);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    static UI_TESTS: Mutex<()> = Mutex::new(());

    #[test]
    fn inventory_modal_loads_and_closes_without_transferring_screen_ownership() {
        use crate::ponder_hover as hold;
        use mod_api::{
            Host, PackType, Text, TextFormError,
            prelude::{ConfigClientHost, NetworkClientHost, ResourcesHost, ScreensClientHost},
        };

        #[derive(Default)]
        struct MenuHost {
            resource: Option<Vec<u8>>,
            native_owner: Option<&'static str>,
            opened: usize,
            closed: usize,
            hints: usize,
        }
        impl Host for MenuHost {}
        impl ClientHost for MenuHost {}
        mod_api::impl_host_areas!(MenuHost, except(resources));
        mod_api::impl_client_host_areas!(MenuHost, except(config, network, screens));
        impl ResourcesHost for MenuHost {
            fn resource(&self, pack: PackType, id: &Identifier) -> Option<Vec<u8>> {
                let source = current(Page::Story(story::SHAFT, 0))?.1.resource;
                (pack == PackType::ClientResources && *id == Identifier::parse(source).ok()?)
                    .then(|| self.resource.clone())
                    .flatten()
            }
        }
        impl ScreensClientHost for MenuHost {
            fn mod_screen(&self) -> Option<&str> { self.native_owner }
            fn mod_screen_open(&mut self, _: &str) -> bool { self.opened += 1; false }
            fn mod_screen_close(&mut self, _: &str) { self.closed += 1; }
        }
        impl ConfigClientHost for MenuHost {
            fn translate(&self, _: &str) -> Option<String> { Some("diagnostic".into()) }
        }
        impl NetworkClientHost for MenuHost {
            fn chat_line(&mut self, _: Text) -> Result<(), TextFormError> { self.hints += 1; Ok(()) }
        }

        let _serial = UI_TESTS.lock().unwrap_or_else(|e| e.into_inner());
        hold::focus_lost();
        clear_overlay();
        let parent = hold::Parent { epoch: 8, window: 14, generation: 2, creative_tab: None };
        let target = hold::Hover { parent, slot: 19, subject: story::SHAFT };
        let charge = || {
            hold::observed(target);
            hold::finish_frame(true);
            assert!(hold::press(Some(target)));
            for _ in 0..12 { hold::tick(Some(parent), Some(target), true); }
            assert_eq!(hold::parent_of_overlay(), Some(parent));
        };

        // A synthetically tiny source validates real loading without any world
        // or player, and a same-item menu generation remains independently owned.
        let saved = crate::schematic_io::encode(&crate::schematic_io::Template {
            size: [1, 1, 1],
            palette: vec!["minecraft:air".into()],
            blocks: vec![([0, 0, 0], 0)],
            version: 3955,
            data: Default::default(),
            glue: vec![],
        }).expect("small valid structure");
        let mut host = MenuHost { resource: Some(saved), ..Default::default() };
        charge();
        tick(&mut host);
        assert_eq!(ui().page, Some(Page::Story(story::SHAFT, 0)));
        assert!(ui().loaded.is_some());
        assert!(!replaces_player_view(&host));
        // Same window and creative flags, new server-side menu generation.
        hold::tick(Some(hold::Parent { generation: 3, ..parent }), None, false);
        assert_eq!(hold::parent_of_overlay(), None);
        assert!(ui().page.is_none());

        charge();
        tick(&mut host);
        let size = [414., 247.];
        ui().size = size;
        let ([x, y, w, h], _, _) = buttons(Page::Story(story::SHAFT, 0), size)
            .into_iter().find(|(_, a, on)| *on && matches!(a, Activate::Back))
            .expect("source close button");
        assert!(mouse(&host, [x + w / 2., y + h / 2.], 0));
        tick(&mut host);
        assert!(hold::parent_of_overlay().is_none());

        charge();
        host.native_owner = Some("jei");
        assert!(!showing(&host));
        tick(&mut host);
        assert_eq!(host.native_owner, Some("jei"));
        assert!(hold::parent_of_overlay().is_none());

        host.native_owner = None;
        host.resource = None;
        charge();
        tick(&mut host);
        assert!(hold::parent_of_overlay().is_none()); // failed load also releases
        assert_eq!((host.opened, host.closed, host.hints), (0, 0, 1));
        hold::focus_lost();
    }

    #[test]
    fn real_small_water_subject_can_be_charged_only_over_the_same_observed_slot() {
        use crate::ponder_hover as hold;
        let _serial = UI_TESTS.lock().unwrap_or_else(|e| e.into_inner());
        hold::focus_lost();
        clear_overlay();
        let parent=hold::Parent {epoch:2, window:15, generation:3, creative_tab:None};
        let target=hold::Hover {parent,slot:11,subject:hold::subject("create:water_wheel").unwrap()};
        let neighbor=hold::Hover {slot:12,..target};
        assert_eq!(hold::subject("create:large_water_wheel"),Some(bigwater::SUBJECT));
        assert!(hold::subject("create:pulse_timer").is_some());
        assert!(hold::subject("minecraft:water_bucket").is_none());
        assert!(hold::subject("physblock:qa_water_wheel").is_none());
        hold::observed(target); hold::finish_frame(true);
        assert!(hold::press(Some(target)));
        for _ in 0..6 { hold::tick(Some(parent),Some(target),true); }
        hold::observed(neighbor); hold::finish_frame(true);
        for _ in 0..15 { hold::tick(Some(parent),Some(neighbor),true); }
        assert!(hold::parent_of_overlay().is_none());
        assert!(ui().pending.is_none());
        assert!(hold::press(Some(neighbor)));
        for _ in 0..11 { hold::tick(Some(parent),Some(neighbor),true); }
        assert!(ui().pending.is_none());
        hold::tick(Some(parent),Some(neighbor),true);
        assert_eq!(hold::parent_of_overlay(),Some(parent));
        assert_eq!(ui().pending,Some(Page::Story(water::SUBJECT,0)));
        assert_eq!(current(Page::Story(water::SUBJECT,0)).unwrap().1.resource,water::WATER.resource);
        // A replaced container generation is never reopened.
        hold::tick(Some(hold::Parent{generation:4,..parent}),Some(neighbor),true);
        assert!(hold::parent_of_overlay().is_none());
        assert!(ui().pending.is_none());
        hold::focus_lost();
    }

    #[test]
    fn actual_hooks_only_cancel_vanilla_play_layers_and_visible_story_hands() {
        let _serial = UI_TESTS.lock().unwrap_or_else(|e| e.into_inner());
        use mod_api::{
            BlockEntityDrawContext, GuiLayerPreEvent, Hand, HandRender, Hooks, Host, ItemStack,
            RenderHandEvent,
            prelude::{MenusClientHost, ScreensClientHost},
        };

        struct Screen(Option<&'static str>);
        impl Host for Screen {}
        impl ClientHost for Screen {}
        mod_api::impl_host_areas!(Screen);
        mod_api::impl_client_host_areas!(Screen, except(menus, screens));
        impl MenusClientHost for Screen {
            fn local_player(&self) -> Option<mod_api::PlayerRef> {
                None
            }
        }
        impl ScreensClientHost for Screen {
            fn mod_screen(&self) -> Option<&str> {
                self.0
            }
        }
        struct NoPainting;
        impl DrawContext for NoPainting {}
        impl BlockEntityDrawContext for NoPainting {}

        let layer = |owner, layer| {
            crate::Mod.gui_layer_pre(
                &Screen(owner),
                &mut GuiLayerPreEvent { layer, draw: &mut NoPainting, cancelled: false },
            )
        };
        let hand = |owner, hand, stack| {
            crate::Mod.render_hand(
                &Screen(owner),
                &mut RenderHandEvent {
                    render: &mut HandRender {
                        player: 1,
                        player_entity_id: 2,
                        hand,
                        stack,
                        partial: 0.,
                        interpolated_pitch: 0.,
                        swing: 0.,
                        equip: 0.,
                        packed_light: 0,
                        translation: [0.; 3],
                        rotation: [0.; 3],
                        scale: 1.,
                    },
                    draw: &mut NoPainting,
                    cancelled: false,
                },
            )
        };

        let scene = Page::Story("create:shaft", 0);
        *ui() = Ui { pending: Some(scene), ..Ui::default() };
        assert_eq!(layer(None, "minecraft:hotbar"), Flow::Continue); // world or vanilla container
        assert_eq!(layer(Some(MOD), "minecraft:hotbar"), Flow::Continue); // opening, not loaded
        ui().page = Some(scene);
        assert_eq!(layer(Some(MOD), "minecraft:hotbar"), Flow::Continue); // missing schematic
        {
            let mut u = ui();
            u.pending = None;
            u.loaded = Some(Loaded(Default::default(), None,None));
        }
        for owned in ["minecraft:hotbar", "minecraft:player_health", "minecraft:contextual_info_bar"] {
            assert_eq!(layer(Some(MOD), owned), Flow::Cancel);
        }
        let stack = ItemStack::of(mod_api::__private::parts_installation::item_key(42));
        assert_eq!(hand(Some(MOD), Hand::Main, None), Flow::Cancel); // the vanilla bare arm
        assert_eq!(hand(Some(MOD), Hand::Main, Some(&stack)), Flow::Cancel);
        assert_eq!(hand(Some(MOD), Hand::Off, Some(&stack)), Flow::Cancel);
        for preserved in ["minecraft:subtitle_overlay", "minecraft:sleep_overlay", "jei:hotbar"] {
            assert_eq!(layer(Some(MOD), preserved), Flow::Continue);
        }
        for other in [None, Some("jei"), Some("create:toolbox")] {
            // The owner changes before any Ponder tick has discarded the loaded view.
            assert_eq!(layer(other, "minecraft:hotbar"), Flow::Continue);
            assert_eq!(hand(other, Hand::Main, None), Flow::Continue);
        }
        ui().page = Some(Page::Index);
        assert_eq!(layer(Some(MOD), "minecraft:hotbar"), Flow::Continue);
        assert_eq!(hand(Some(MOD), Hand::Main, None), Flow::Continue);
        *ui() = Ui::default();
    }

    #[test]
    fn chrome_camera_basis_matches_java_menu_flip_not_the_old_reverse_angle() {
        use rapier3d_f64::glamx::glam::{Mat3, Vec3};
        let s = &story::STORIES[0];
        let size = [414., 247.];
        for t in [0, 25, 26, 45, 65] {
            let view = original_scene_view(s, t);
            let rotation = if t < 25 {
                0.
            } else {
                70. * (1. - 0.9_f32.powi(i32::from(t - 25)))
            };
            let source = Mat3::from_rotation_x((-35_f32).to_radians())
                * Mat3::from_rotation_y((145. + rotation).to_radians())
                * Mat3::from_diagonal(Vec3::new(1., -1., 1.))
                * 30.;
            let scene_center = Vec3::new(2.5, 1., 2.5);
            let screen_center = Vec3::new(size[0] / 2., size[1] / 2., 0.);
            for point in [Vec3::X, Vec3::Y, Vec3::Z, Vec3::new(3., 1., 4.)] {
                let got = Vec3::from_array(projection(view, size, point.to_array()));
                let want = screen_center + source * (point - scene_center);
                assert!((got - want).length() < 0.0005, "{got:?} != {want:?} @ {t}");
            }
        }
    }

    #[test]
    fn source_timeline_seeks_previous_keyframe_or_close_enough_end() {
        let r = progress_rect([414., 247.]);
        let story = &story::STORIES[7];
        let (total, key) = source_progress(story);
        assert_eq!((total, key), (358, &[109, 293][..]));
        let click = |t: f32| [r[0] + (t + 0.4) / f32::from(total) * (r[2] + 4.), r[1]];
        for (at, expected) in [
            (0., 0),
            (108., 0),
            (109., 109),
            (292., 109),
            (293., 293),
            (331., 293),
            (350., 358),
        ] {
            assert_eq!(seek_target(story, r, click(at)), Some(expected));
        }
        assert_eq!(seek_target(story, r, [r[0], r[1] - 4.]), None);
        assert_eq!(seek_target(&story::STORIES[0], r, click(60.)), None);
    }

    #[test]
    fn water_markers_seek_the_authored_phases_without_confusing_the_settling_tail() {
        let scene = &water::WATER;
        let (end, frames) = source_progress(scene);
        let authored: Vec<_> = scene.steps.iter().filter_map(|step|
            matches!(step.1, story::Action::Marker).then_some(step.0)).collect();
        assert_eq!(frames, authored.as_slice());
        assert_eq!((end, frames, scene.ticks), (386, &[145, 245][..], 391));
        // Left and right edges, the tick *before* and *on* either real marker,
        // both sides of the last-marker/end switch, and an out-of-bar click.
        // Production mouse() uses this function only after ordinary controls.
        let r = progress_rect([414., 247.]);
        let click = |tick: u16| [r[0]+(f32::from(tick)+0.4)/f32::from(end)*(r[2]+4.), r[1]];
        for (t, expected) in [(0,0), (144,0), (145,145), (244,145),
            (245,245), (339,245), (340,386), (385,386)] {
            assert_eq!(seek_target(scene,r,click(t)), Some(expected), "t={t}");
        }
        assert_eq!(seek_target(scene, r, [r[0]-1.,r[1]]), None);
        assert_eq!(current(Page::Story(water::SUBJECT,0)).unwrap().1.resource, scene.resource);
    }

    #[test]
    fn small_wheel_uses_the_original_sources_icon_and_both_normal_navigation_paths() {
        let size=[414.,247.];
        let grid=buttons(Page::Index,size);
        let icons:Vec<_>=grid.iter().filter(|(_,a,_)| matches!(a,Activate::Subject(_))).map(|(r,_,_)| r).collect();
        assert!(icons.iter().all(|r| r[0]>=12. && r[0]+r[2]<=size[0]-12.));
        let n=icons.len();assert_eq!(n,index_grid::grid(size,story::subjects().len(),0).items.len());
        for (j,y) in [59.,95.,131.,167.].into_iter().enumerate(){assert_eq!(icons.iter().filter(|r|r[1]==y).count(),n/4+usize::from(j<n%4));}
        for (i,a) in icons.iter().enumerate() { for b in &icons[i+1..] {
            assert!((b[0]-a[0]).abs()>=a[2] || (b[1]-a[1]).abs()>=a[3]);
        } }
        assert_eq!(Topic(1).icon(),"create:water_wheel");
        assert_eq!(Topic(1).of().id,"create:kinetic_sources");
        let mut u=Ui { page: Some(Page::Tags), ..Ui::default() };
        for (page,next) in [
            (Page::Tags, Activate::Tag(Topic(1))),
            (Page::Tag(Topic(1)), Activate::Subject(water::SUBJECT)),
            (Page::Story(water::SUBJECT,0), Activate::Tag(Topic(1))),
            (Page::index_at((0..index_grid::grid(size,story::subjects().len(),0).pages).find(|&i| buttons(Page::index_at(i),size).iter().any(|(_,a,_)|*a==Activate::Subject(water::SUBJECT))).unwrap()), Activate::Subject(water::SUBJECT)),
        ] {
            u.page=Some(page);
            let (_,click,enabled)=buttons(page,size).into_iter().find(|(_,a,_)| *a==next).unwrap();
            assert!(enabled);
            activate(&mut u,click);
            let result=u.pending.take().unwrap();
            assert!(matches!(result,Page::Tag(Topic(1))|Page::Story("create:water_wheel",0)));
        }
        for subject in ["create:creative_motor","create:hand_crank",water::SUBJECT,bigwater::SUBJECT] {
            assert!(buttons(Page::Tag(Topic(1)),size).iter().any(|(_,a,on)| *on && *a==Activate::Subject(subject)));
        }
        let ordered: Vec<_>=buttons(Page::Tag(Topic(1)),size).into_iter()
            .filter_map(|(_,a,on)| if let (Activate::Subject(item),true)=(a,on) {Some(item)} else {None}).collect();
        assert_eq!(ordered, ["create:hand_crank","create:copper_valve_handle",water::SUBJECT,bigwater::SUBJECT,"create:windmill_bearing","create:steam_engine","create:creative_motor","simulated:steering_wheel","simulated:red_portable_engine"]);
        assert!(!buttons(Page::Tag(Topic(0)),size).iter().any(|(_,a,_)| *a==Activate::Subject(water::SUBJECT)));
        assert!(current(Page::Story(water::SUBJECT,1)).is_none());
    }

    #[test]
    fn private_combo_regular_ids_w_aliases_redstone_tag_and_real_next_page() {
        let size=[414.,247.];
        assert_eq!(Topic(6).icon(),"minecraft:redstone");
        assert_eq!(Topic(6).of().id,"create:redstone");
        assert!(buttons(Page::Tags,size).iter().any(|(_,a,on)|*on&&*a==Activate::Tag(Topic(6))));
        let tagitems:Vec<_>=buttons(Page::Tag(Topic(6)),size).iter().filter_map(|(_,a,on)| match a {
            Activate::Subject(id) if *on=>Some(*id),_=>None
        }).collect();
        assert_eq!(tagitems,Topic(6).items());
        for &id in Topic(6).items() {
            assert!(buttons(Page::Story(id,0),size).iter().any(|(_,a,on)|*on&&*a==Activate::Tag(Topic(6))));
        }
        for cog in ["create:cogwheel","create:large_cogwheel"] {
            assert_eq!(current(Page::Story(cog,2)).unwrap().1.id,"cogwheel_casing");
            assert!(buttons(Page::Story(cog,1),size).iter().any(|(_,a,on)|*on&&*a==Activate::Next));
            assert!(buttons(Page::Story(cog,2),size).iter().any(|(_,a,on)| !*on&&*a==Activate::Next));
        }
        for (id,res) in [("create:pulse_extender","pulse_extender"),("create:pulse_repeater","pulse_repeater")] {
            assert_eq!(current(Page::Story(id,0)).unwrap().1.id,res);
        }
        assert!(story::choices("create:qa_water_wheel").is_none() && story::choices("create:pulse_timer").is_some());
    }
    #[test]
    fn source_caption_positions_and_native_atlas_absence_are_observable() {
        assert_eq!(speech_x([414., 247.], [180., 113.5], true), 230.);
        assert_eq!(speech_x([414., 247.], [180., 113.5], false), 310.);
        assert_eq!(speech_color(Some(0xffff_5d6c)), 0xffff_aea4);
        struct Sprite {
            target: Option<&'static str>,
            hits: Vec<String>,
        }
        impl DrawContext for Sprite {
            fn sprite(&mut self, id: &str, src: [f32; 4], dst: [f32; 4], _: Option<u32>) -> bool {
                assert_eq!(src, [0., 0., 1., 1.]);
                assert_eq!(dst, [415., 248., 1., 1.]);
                self.hits.push(id.to_owned());
                self.target != Some(id)
            }
        }
        for (missing, show_logo, ok, expected) in [
            (None, false, true, vec![WIDGETS]),
            (None, true, true, vec![WIDGETS, LOGO]),
            (Some(WIDGETS), true, false, vec![WIDGETS]),
            (Some(LOGO), true, false, vec![WIDGETS, LOGO]),
        ] {
            let mut draw = Sprite {
                target: missing,
                hits: Vec::new(),
            };
            assert_eq!(original_art(&mut draw, [414., 247.], show_logo), ok);
            assert_eq!(draw.hits, expected);
        }
    }

    #[test]
    fn original_input_widget_has_quadratic_lead_and_tail() {
        let opacity = |age| overlay_fade(age, 40);
        for (age, expected) in [(0, 0.), (1, 0.04), (2, 0.16), (5, 1.), (45, 1.), (48, 0.16), (50, 0.), (60, 0.)] {
            assert!((opacity(age) - expected).abs() < 1e-6,
                "original input fade at tick {age}");
        }
    }

    // Proportional metric, deliberately wider Cyrillic than ASCII and a
    // narrower real space, like testing with a Unicode resource-pack font.
    fn index_font(s: &str) -> f32 {
        s.chars()
            .map(|c| match c {
                ' ' | '\u{a0}' => 4.,
                'i' | 'l' | 'I' | '.' | ',' => 2.,
                _ if c.is_ascii() => 6.,
                _ => 8.,
            })
            .sum()
    }

    #[derive(Default)]
    struct IntroDraw {
        text: Vec<(String, [f32; 2])>,
        batch: Vec<mod_api::GuiDraw>,
    }
    impl DrawContext for IntroDraw {
        fn text(&mut self, text: &str, at: [f32; 2], _color: u32, _shadow: bool) {
            self.text.push((text.to_owned(), at));
        }
        fn gui_paint(&mut self, draws: &[mod_api::GuiDraw]) -> Result<(), mod_api::TextFormError> {
            self.batch.extend_from_slice(draws);
            Ok(())
        }
    }

    #[test]
    fn ponder_index_native_size_wraps_complete_russian_above_authentic_four_rows() {
        let size = [414., 247.];
        let targets = buttons(Page::Index, size);
        let body = fallback_ui("index_description", true);
        assert!(index_font(body) > size[0]);
        let intro = index_intro_layout(
            size,
            &targets,
            fallback_ui("index_title", true),
            body,
            index_font,
        )
        .unwrap();
        let mut draw = IntroDraw::default();
        draw_index_intro(&mut draw, size[0], &intro);
        // The original four rows at this size start at y=59. Preserve the whole
        // Russian help above them, without squeezing buttons into two fake rows.
        assert_eq!(intro.scale,0.875);
        assert!(draw.text.is_empty() && matches!(draw.batch.first(),Some(mod_api::GuiDraw::Push(_))) && matches!(draw.batch.last(),Some(mod_api::GuiDraw::Pop)));
        assert_eq!(draw.batch.iter().filter(|p| matches!(p,mod_api::GuiDraw::Text{..})).count(),intro.title.len()+intro.description.len());
        assert_eq!(intro.description.iter().map(|l|l.text.as_str()).collect::<Vec<_>>().join(" "),body);
        assert!(intro.start>=22.);
        let bottom=intro.start+((intro.title.len()+intro.description.len()) as f32*INDEX_LINE_HEIGHT+4.)*intro.scale;
        assert!(bottom < targets[0].0[1]-2.);
        for line in intro.title.iter().chain(&intro.description) {assert!(line.width*intro.scale<=size[0]-2.*INDEX_TEXT_MARGIN*intro.scale);}
        // The actual original button rectangles still drive hit-testing.
        assert_eq!(targets[0].0, [89., 59., 20., 20.]);
        let (_, action, _) = targets
            .iter()
            .copied()
            .find(|(r, _, _)| inside(*r, [99., 69.]))
            .unwrap();
        let mut u = Ui {
            page: Some(Page::Index),
            ..Ui::default()
        };
        activate(&mut u, action);
        assert_eq!(u.pending, Some(Page::Story("aeronautics:adjustable_burner", 0)));
    }

    #[test]
    fn ponder_index_narrow_keeps_translation_intact_and_avoids_all_hitboxes() {
        for size in [[236., 196.], [190., 247.]] {
            let targets = buttons(Page::Index, size);
            for russian in [true, false] {
                let body = fallback_ui("index_description", russian);
                let intro = index_intro_layout(
                    size,
                    &targets,
                    fallback_ui("index_title", russian),
                    body,
                    index_font,
                )
                .unwrap_or_else(||panic!("no header size {size:?} locale {russian}: {:?}", targets.iter().map(|t| t.0).collect::<Vec<_>>()));
                let mut draw = IntroDraw::default();
                draw_index_intro(&mut draw, size[0], &intro);
                assert_eq!(
                    intro
                        .description
                        .iter()
                        .map(|l| l.text.as_str())
                        .collect::<Vec<_>>()
                        .join(" "),
                    body
                );
                assert!(intro.scale < 1.);
                assert!(draw.text.is_empty());
                assert!(matches!(
                    draw.batch.first(),
                    Some(mod_api::GuiDraw::Push(_))
                ));
                assert!(matches!(draw.batch.last(), Some(mod_api::GuiDraw::Pop)));
                let end = intro.start
                    + (((intro.title.len() + intro.description.len()) as f32) * INDEX_LINE_HEIGHT
                        + 4.)
                        * intro.scale;
                assert!(intro.start >= 22.);
                assert!(end <= size[1] - 6.);
                for (r, _, _) in &targets {
                    assert!(end <= r[1] - 2. || intro.start >= r[1] + r[3] + 2.);
                }
                assert!(
                    intro
                        .description
                        .iter()
                        .all(|line| line.width * intro.scale <= size[0] - 2. * INDEX_TEXT_MARGIN)
                );
            }
        }
        // Break neither a long single word nor a protected no-break pair.
        let long = "Ж".repeat(75);
        let size = [236., 196.];
        let intro = index_intro_layout(
            size,
            &buttons(Page::Index, size),
            "Индекс",
            &long,
            index_font,
        )
        .unwrap();
        assert_eq!(intro.description[0].text, long);
        let protected = "этот\u{a0}пример";
        let lines = wrap_index_text(&format!("найди {protected}"), 88., &index_font).unwrap();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[1].text, protected);
    }

    #[test]
    fn native_physical_arrow_repeat_and_escape_dispatch_real_page_actions() {
        let mut u = Ui {
            page: Some(Page::Story(story::SHAFT, 0)),
            ..Ui::default()
        };
        let press = |u: &mut Ui, key| activate(u, key_action(key).unwrap());
        press(&mut u, "key.keyboard.right");
        assert_eq!(u.pending.take(), Some(Page::Story(story::SHAFT, 1)));
        u.page = Some(Page::Story(story::SHAFT, 1));
        press(&mut u, "key.keyboard.left");
        assert_eq!(u.pending.take(), Some(Page::Story(story::SHAFT, 0)));
        u.tick = 42;
        press(&mut u, "key.keyboard.down");
        assert_eq!(u.tick, 0);
        press(&mut u, "key.keyboard.q");
        assert!(u.identify);
        u.replaced.push(Page::Index);
        press(&mut u, "key.keyboard.escape");
        assert_eq!(u.pending.take(), Some(Page::Index));
        assert!(!u.close);
        press(&mut u, "key.keyboard.escape");
        assert!(u.close);
        assert!(key_action("key.keyboard.left.shift").is_none());
        assert!(key_action("key.mouse.right").is_none());
        assert!(key_action("key.keyboard.w").is_none());
    }

    #[test]
    fn russian_fallback_uses_original_titles() {
        assert_eq!(fallback_ui("index_title", true), "Все размышления");
        assert_eq!(fallback_ui("next", true), "Следующая сцена");
        assert_eq!(fallback_ui("replay", true), "Повторить сцену");
        assert_eq!(fallback_ui("replay", false), "Replay");
    }

    fn test_icon_resource(icon: EncasedIcon, id: &str) -> Option<Vec<u8>> {
        let value = if id == icon.definition_file {
            format!(
                r#"{{"model":{{"type":"minecraft:model","model":"{}"}}}}"#,
                icon.model_id
            )
        } else if id == icon.model_file {
            format!(r#"{{"parent":"{}"}}"#, icon.part_id)
        } else if id == icon.part_file {
            r#"{"parent":"create:block/encased_shaft/item"}"#.to_owned()
        } else if id == "create:models/block/encased_shaft/item.json" {
            r#"{"elements":[{}]}"#.to_owned()
        } else if icon.textures.contains(&id) {
            return Some(b"\x89PNG\r\n\x1a\n".to_vec());
        } else {
            return None;
        };
        Some(value.into_bytes())
    }

    #[test]
    fn missing_or_replaced_model_returns_the_exact_id_never_substitutes_a_shaft() {
        let [andesite, brass] = ENCASED_ICONS;
        assert_eq!(encased_icon(andesite.subject), Some(0));
        assert_eq!(encased_icon(brass.subject), Some(1));
        assert_eq!(encased_icon(story::SHAFT), None);
        assert_ne!(andesite.model_id, brass.model_id);
        for icon in ENCASED_ICONS {
            assert_eq!(verify_icon(icon, |id| test_icon_resource(icon, id)), Ok(()));
            for missing in [
                icon.definition_file,
                icon.model_file,
                icon.part_file,
                icon.textures[1],
            ] {
                for _ in 0..2 {
                    assert_eq!(
                        verify_icon(icon, |id| (id != missing)
                            .then(|| test_icon_resource(icon, id))
                            .flatten()),
                        Err(missing)
                    );
                }
            }
            assert_eq!(
                verify_icon(icon, |id| {
                    if id == icon.definition_file {
                        Some(
                            br#"{"model":{"type":"minecraft:model","model":"create:item/shaft"}}"#
                                .to_vec(),
                        )
                    } else {
                        test_icon_resource(icon, id)
                    }
                }),
                Err(icon.definition_file)
            );
        }
    }

    #[test]
    #[ignore = "uses the already pinned assets-only Create and original Ponder language files"]
    fn pinned_icon_resource_chain_and_original_labels() {
        let root = std::path::PathBuf::from(
            std::env::var_os("PB_PONDER_ICON_FIXTURES").expect("asset root"),
        );
        let ru =
            std::fs::read(std::env::var_os("PB_PONDER_RU_ORIGINAL").expect("Ponder ru_ru fixture"))
                .unwrap();
        let ru: mod_api::serde_json::Value = mod_api::serde_json::from_slice(&ru).unwrap();
        for &(key, _, text) in &UI_TEXT[..10] {
            assert_eq!(ru[format!("ponder.ui.{key}")].as_str(), Some(text));
        }
        for icon in ENCASED_ICONS {
            assert_eq!(
                verify_icon(icon, |id| {
                    let (ns, tail) = id.split_once(':')?;
                    let source = if ns == "physblock" {
                        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                            .join("assets/physblock")
                            .join(tail)
                    } else {
                        root.join(ns).join(tail)
                    };
                    std::fs::read(source).ok()
                }),
                Ok(())
            );
        }
    }
}
