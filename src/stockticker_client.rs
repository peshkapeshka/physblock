// Create (MIT) — `StockKeeperRequestScreen` (включая визуальное представление BlazeBurner),
// `PackageOrderRequestPacket`. См. THIRD_PARTY_NOTICES.md.
// Клиент складского тикера: окно заказа (`StockKeeperRequestScreen`) и окно категорий
// (`StockKeeperCategoryScreen`). Подключается в `stockticker.rs` через `include!`.

const MOD_ID: &str = crate::createui::MOD_ID;
const TEX: &str = "create:gui/stock_keeper";
const TEX_CAT: &str = "create:gui/stock_keeper_categories";

// `AllGuiTextures`: [x, y, w, h] в `stock_keeper.png` / `stock_keeper_categories.png`.
const HEADER: [f32; 4] = [0.0, 0.0, 256.0, 36.0];
const BODY: [f32; 4] = [0.0, 48.0, 256.0, 20.0];
const FOOTER: [f32; 4] = [0.0, 80.0, 256.0, 80.0];
const SEARCH: [f32; 4] = [57.0, 17.0, 142.0, 18.0];
const LOCKED: [f32; 4] = [16.0, 176.0, 15.0, 16.0];
const UNLOCKED: [f32; 4] = [32.0, 176.0, 15.0, 16.0];
const SLOT: [f32; 4] = [32.0, 200.0, 18.0, 18.0];
const SEND_HOVER: [f32; 4] = [55.0, 200.0, 80.0, 20.0];
const SCROLL_TOP: [f32; 4] = [219.0, 192.0, 5.0, 4.0];
const SCROLL_PAD: [f32; 4] = [219.0, 196.0, 5.0, 1.0];
const SCROLL_MID: [f32; 4] = [219.0, 197.0, 5.0, 9.0];
const SCROLL_BOT: [f32; 4] = [219.0, 207.0, 5.0, 5.0];
const BLUEPRINT_L: [f32; 4] = [28.0, 220.0, 10.0, 25.0];
const BLUEPRINT_M: [f32; 4] = [38.0, 220.0, 4.0, 25.0];
const BLUEPRINT_R: [f32; 4] = [42.0, 220.0, 10.0, 25.0];
const BANNER_L: [f32; 4] = [64.0, 228.0, 8.0, 16.0];
const BANNER_M: [f32; 4] = [73.0, 228.0, 1.0, 16.0];
const BANNER_R: [f32; 4] = [75.0, 228.0, 8.0, 16.0];
const REQ_BG: [f32; 4] = [37.0, 48.0, 182.0, 20.0];
const CAT_HIDDEN: [f32; 4] = [143.0, 176.0, 8.0, 8.0];
const CAT_SHOWN: [f32; 4] = [151.0, 176.0, 8.0, 8.0];
const NUMBERS: [f32; 4] = [48.0, 176.0, 5.0, 8.0];

const CATEGORY: [f32; 4] = [32.0, 32.0, 192.0, 20.0];
const CAT_SAYS: [f32; 4] = [238.0, 86.0, 14.0, 20.0];
const CAT_HEADER: [f32; 4] = [32.0, 0.0, 192.0, 18.0];
const CAT_EDIT: [f32; 4] = [32.0, 208.0, 192.0, 38.0];
const CAT_FOOTER: [f32; 4] = [32.0, 79.0, 200.0, 33.0];
const CAT_NEW: [f32; 4] = [38.0, 127.0, 27.0, 18.0];
const CAT_ENTRY: [f32; 4] = [38.0, 159.0, 171.0, 18.0];
const CAT_UP: [f32; 4] = [211.0, 160.0, 8.0, 8.0];
const CAT_DOWN: [f32; 4] = [211.0, 169.0, 8.0, 8.0];

const INV_W: f32 = 176.0;
const INV_H: f32 = 108.0;
/// `AllIcons.I_CONFIRM`.
const I_CONFIRM: [f32; 2] = [0.0, 16.0];
/// `ScrollInput.HEADER_RGB`.
const HEADER_RGB: &str = "#5391E1";

const ROWS_COLS: i32 = 9;
const ROW_H: f32 = 20.0;
const COL_W: f32 = 20.0;
const INF: i32 = crate::summary::INF;

/// `LerpedFloat` с `Chaser.EXP`.
#[derive(Clone, Copy, Default)]
struct Lerp {
    prev: f32,
    value: f32,
    target: f32,
    speed: f32,
}

impl Lerp {
    fn start(&mut self, v: f32) {
        *self = Lerp { prev: v, value: v, target: v, speed: 0.0 };
    }
    fn chase(&mut self, t: f32, speed: f32) {
        self.target = t;
        self.speed = speed;
    }
    fn tick(&mut self) {
        self.prev = self.value;
        self.value += (self.target - self.value) * self.speed;
    }
    fn get(&self, partial: f32) -> f32 {
        self.prev + (self.value - self.prev) * partial
    }
    fn settled(&self) -> bool {
        (self.value - self.target).abs() < 1.0 / 1024.0
    }
}

#[derive(Clone)]
struct Entry {
    stack: ItemStack,
    count: i32,
}

/// `CraftableBigItemStack`: рецепт из JEI и сколько его предметов заказано.
#[derive(Clone)]
struct Craft {
    recipe: std::sync::Arc<crate::stockcraft::Recipe>,
    count: i32,
}

impl Craft {
    fn output(&self) -> i32 {
        self.recipe.result.count().max(1) as i32
    }
}

#[derive(Clone)]
struct CatEntry {
    hidden: bool,
    name: String,
    y: f32,
    target: i32,
}

/// Текстовое поле (`EditBox`): курсор всегда в конце.
#[derive(Clone, Default)]
struct Field {
    value: String,
    focused: bool,
    max: usize,
}

impl Field {
    fn new(max: usize) -> Self {
        Field { value: String::new(), focused: false, max }
    }
    fn type_char(&mut self, c: char) -> bool {
        if !self.focused || c.is_control() || c == '§' {
            return false;
        }
        if self.value.chars().count() < self.max {
            self.value.push(c);
        }
        true
    }
    fn key(&mut self, key: &str, ctrl: bool) -> bool {
        if !self.focused {
            return false;
        }
        match key {
            "key.keyboard.backspace" => {
                if ctrl {
                    // `deleteWords(-1)`.
                    let t = self.value.trim_end().to_owned();
                    let cut = t.rfind(' ').map_or(0, |i| i + 1);
                    self.value.truncate(cut);
                } else {
                    self.value.pop();
                }
                true
            }
            _ => false,
        }
    }
}

#[derive(Default)]
struct Req {
    /// `clipboardItem`: список материалов из планшета в руке; `Some` — режим списка.
    list: Option<Vec<(ItemStack, i32)>>,
    program: Option<ItemStack>,
    pos: IVec3,
    admin: bool,
    locked: bool,
    hidden: std::collections::BTreeSet<i32>,
    search: Field,
    address: crate::address::Address,
    /// Снимок запасов (`lastClientsideStockSnapshot`): по категориям и «прочее».
    snapshot: Option<Vec<Vec<Entry>>>,
    summary: Vec<Entry>,
    names: Vec<String>,
    active_links: i32,
    snap_gen: u64,
    seen_gen: u64,
    seen_source: bool,
    displayed: Vec<Vec<Entry>>,
    categories: Vec<CatEntry>,
    order: Vec<Entry>,
    /// `recipesToOrder`.
    recipes: Vec<Craft>,
    /// `canRequestCraftingPackage`.
    can_package: bool,
    /// `previousJEISearchText`.
    jei_text: String,
    forced: Vec<Entry>,
    scroll: Lerp,
    empty_ticks: i32,
    success_ticks: i32,
    ticks_since_update: i32,
    refresh_next: bool,
    move_top_next: bool,
    scroll_handle: bool,
    ignore_text: bool,
    keeper: Option<EntityRef>,
    burner: Option<IVec3>,
    sounds_played: bool,
}

#[derive(Default)]
struct Cat {
    pos: IVec3,
    schedule: Vec<Option<ItemStack>>,
    scroll: Lerp,
    editing: Option<i32>,
    field: Field,
    inv: Vec<Option<ItemStack>>,
    carried: Option<ItemStack>,
    proxy: Option<ItemStack>,
    quick: Option<(i32, Vec<i32>)>,
    last_click: Option<(i32, u64, i32)>,
    doubleclick: bool,
}

#[derive(Default)]
struct Client {
    req: Option<Req>,
    cat: Option<Cat>,
    buf: Vec<(Entry, i32)>,
    generation: u64,
    outbox: Vec<TickerAct>,
    sounds: Vec<(&'static str, f32, f32)>,
    incoming: Vec<TickerMsg>,
    close: bool,
    mouse: [f32; 2],
    size: [f32; 2],
    partial: f32,
}

static CLIENT: Mutex<Option<Client>> = Mutex::new(None);

/// Имена тегов предметов (`ItemStack.getTags`): хост каждый раз перебирает все теги.
type TagNames = std::collections::HashMap<mod_api::ItemKey, Vec<String>>;
static TAGS: Mutex<Option<TagNames>> = Mutex::new(None);

pub(crate) fn invalidate_tags() {
    *TAGS.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

fn tag_names<R: Default>(host: &dyn ClientHost, item: mod_api::ItemKey, read: impl FnOnce(&[String]) -> R) -> R {
    let mut g = TAGS.lock().unwrap_or_else(|e| e.into_inner());
    let m = g.get_or_insert_with(Default::default);
    if !m.contains_key(&item) {
        // Теги ещё не пришли — не запоминать.
        let Some(keys) = host.tags().item_tags(item) else { return R::default() };
        m.insert(item, keys.into_iter().filter_map(|k| host.tags().name(k)).map(|n| n.to_string()).collect());
    }
    m.get(&item).map(|t| read(t)).unwrap_or_default()
}

fn client<R>(f: impl FnOnce(&mut Client) -> R) -> R {
    let mut g = CLIENT.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Client::default))
}

pub(crate) fn client_clear() {
    *CLIENT.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

pub(crate) fn on_msg(m: TickerMsg) {
    client(|c| c.incoming.push(m));
}

fn act(kind: u8, pos: IVec3) -> TickerAct {
    TickerAct { kind, x: pos.x, y: pos.y, z: pos.z, a: 0, b: 0, flag: false, text: String::new(), ints: Vec::new(), items: Vec::new(), counts: Vec::new(), crafts: Vec::new() }
}

fn push_act(a: TickerAct) {
    client(|c| c.outbox.push(a));
}

/// `playUiSound(sound, volume, pitch)`: `SimpleSoundInstance.forUI(sound, pitch, volume * .25)`.
fn ui_sound(id: &'static str, volume: f32, pitch: f32) {
    client(|c| c.sounds.push((id, volume * 0.25, pitch)));
}

fn shift(host: &dyn ClientHost) -> bool {
    host.is_key_down("key.keyboard.left.shift") || host.is_key_down("key.keyboard.right.shift")
}

fn ctrl(host: &dyn ClientHost) -> bool {
    host.is_key_down("key.keyboard.left.control") || host.is_key_down("key.keyboard.right.control")
}

fn ours_req(host: &dyn ClientHost) -> bool {
    host.mod_screen() == Some(MOD_ID) && client(|c| c.req.is_some())
}

fn ours_cat(host: &dyn ClientHost) -> bool {
    host.mod_screen() == Some(MOD_ID) && client(|c| c.cat.is_some())
}

fn inside(at: [f32; 2], m: [f32; 2], w: f32, h: f32) -> bool {
    m[0] >= at[0] && m[1] >= at[1] && m[0] < at[0] + w && m[1] < at[1] + h
}

fn styled(t: impl Into<String>, color: Option<&str>, italic: bool) -> Text {
    let mut st = mod_api::text::TextStyle::default();
    st.color = color.map(str::to_owned);
    if italic {
        st.italic = Some(true);
    }
    Text::literal(t.into()).with_style(st)
}

fn item_tooltip(host: &dyn ClientHost, s: &ItemStack) -> Vec<Text> {
    let creative = host.local_player().and_then(|p| p.is_creative(host)).unwrap_or(false);
    let lines = mod_api::ItemResource::of(s).tooltip(host, false, creative).unwrap_or_default();
    let out: Vec<Text> = lines
        .into_iter()
        .filter_map(|e| match e {
            mod_api::TooltipElement::Text(t, _) => Some(t),
            _ => None,
        })
        .collect();
    if out.is_empty() { vec![Text::literal(host.hover_name(s))] } else { out }
}

fn icon_button(draw: &mut dyn DrawContext, at: [f32; 2], icon: [f32; 2], mouse: [f32; 2], down: bool) {
    let hov = inside(at, mouse, 18.0, 18.0);
    let src = if hov && down { 36.0 } else if hov { 18.0 } else { 0.0 };
    draw.sprite("create:gui/widgets", [src, 0.0, 18.0, 18.0], [at[0], at[1], 18.0, 18.0], None);
    draw.sprite("create:gui/icons", [icon[0], icon[1], 16.0, 16.0], [at[0] + 1.0, at[1] + 1.0, 16.0, 16.0], None);
}

fn same_stack(a: &ItemStack, b: &ItemStack) -> bool {
    crate::summary::same(a, b)
}

fn count_in(list: &[Entry], s: &ItemStack) -> i32 {
    list.iter().find(|e| same_stack(&e.stack, s)).map_or(0, |e| e.count)
}

/// Тик клиента: сообщения сервера, открытие и закрытие окон, звуки, отправка.
pub(crate) fn client_tick(host: &mut dyn ClientHost) {
    let incoming = client(|c| std::mem::take(&mut c.incoming));
    for m in incoming {
        handle(host, m);
    }
    // Окно закрыли не мы (Escape, другое окно).
    if host.mod_screen() != Some(MOD_ID) {
        let (had_req, had_cat) = client(|c| (c.req.is_some(), c.cat.is_some()));
        if had_req {
            req_removed();
        }
        if had_cat {
            cat_removed(&*host);
        }
    }
    if client(|c| std::mem::take(&mut c.close)) {
        let (had_req, had_cat) = client(|c| (c.req.is_some(), c.cat.is_some()));
        if had_req || had_cat {
            host.mod_screen_close(MOD_ID);
            if had_req {
                req_removed();
            }
            if had_cat {
                cat_removed(&*host);
            }
        }
    }
    if client(|c| c.req.is_some()) {
        req_tick(host);
    }
    client(|c| {
        if let Some(k) = c.cat.as_mut() {
            k.scroll.tick();
        }
    });
    cat_tick(host);
    let sounds = client(|c| std::mem::take(&mut c.sounds));
    for (id, vol, pitch) in sounds {
        let s = mod_api::SoundPlay::ui(id).with_volume(vol).with_pitch(pitch);
        let _ = host.play_local_sound(&s, 0);
    }
    let out = client(|c| std::mem::take(&mut c.outbox));
    if let Some(tok) = TO_SERVER.get() {
        for a in &out {
            let _ = tok.send(host, a);
        }
    }
}

fn handle(host: &mut dyn ClientHost, m: TickerMsg) {
    let pos = IVec3::new(m.x, m.y, m.z);
    match m.kind {
        M_OPEN_REQUEST => {
            if !host.mod_screen_open(MOD_ID) {
                return;
            }
            let level = host.local_player().and_then(|p| p.entity().level(&*host));
            let keeper = level.and_then(|l| keeper_of(&*host, l, pos, true));
            let burner = level.and_then(|l| crate::stockticker::burner_keeper_at(&*host, l, pos));
            let list = host.local_player().and_then(|p| host.living(p.entity())).and_then(|l| l.hand_item(&*host, mod_api::Hand::Main)).and_then(|s| clipboard_list(&*host, &s));
            let mut r = Req {
                list,
                program: m.extra.first().and_then(|b| crate::filters::decode(host,b)),
                pos,
                admin: m.flag_a,
                locked: m.flag_b,
                hidden: m.ints.iter().copied().collect(),
                search: Field::new(50),
                address: crate::address::Address::suggesting(&m.text, true, None),
                ticks_since_update: 15,
                refresh_next: true,
                move_top_next: true,
                keeper,
                burner,
                ..Default::default()
            };
            sync_jei(&mut r, true);
            client(|c| {
                c.cat = None;
                c.buf.clear();
                c.req = Some(r);
            });
            // `init`, первый раз.
            ui_sound("minecraft:block.wood.hit", 0.5, 1.5);
            ui_sound("minecraft:item.book.page_turn", 1.0, 1.0);
        }
        M_STOCK => {
            let names: Vec<String> = m.extra.iter().map(|b| crate::filters::decode(&*host, b).map(|s| host.hover_name(&s)).unwrap_or_default()).collect();
            let entries: Vec<(Entry, i32)> = m
                .items
                .iter()
                .zip(m.counts.iter())
                .zip(m.ints.iter())
                .filter_map(|((b, n), cat)| crate::filters::decode(&*host, b).map(|s| (Entry { stack: s, count: *n }, *cat)))
                .collect();
            client(|c| {
                c.buf.extend(entries);
                if !m.flag_a {
                    return;
                }
                let buf = std::mem::take(&mut c.buf);
                c.generation += 1;
                let g = c.generation;
                let Some(r) = c.req.as_mut().filter(|r| r.pos == pos) else { return };
                // `receiveStockPacket`.
                let ncat = names.len();
                let mut snap: Vec<Vec<Entry>> = vec![Vec::new(); ncat + 1];
                let mut summary: Vec<Entry> = Vec::new();
                for (e, cat) in buf {
                    match summary.iter_mut().find(|s| same_stack(&s.stack, &e.stack)) {
                        Some(s) => s.count = s.count.saturating_add(e.count).min(INF),
                        None => summary.push(e.clone()),
                    }
                    let i = (cat.max(0) as usize).min(ncat);
                    snap[i].push(e);
                }
                let ids = summary.iter().map(|e| (crate::filters::id_of(&*host, &e.stack), e.count)).collect();
                crate::jei::set_stock(ids);
                r.snapshot = Some(snap);
                r.summary = summary;
                r.names = names;
                r.active_links = m.value;
                r.snap_gen = g;
            });
        }
        M_OPEN_CATEGORIES => {
            if !host.mod_screen_open(MOD_ID) {
                push_act(act(A_CAT_CLOSE, pos));
                return;
            }
            let schedule: Vec<Option<ItemStack>> = m.items.iter().map(|b| crate::filters::decode(&*host, b)).collect();
            client(|c| {
                c.req = None;
                c.cat = Some(Cat { pos, schedule, field: Field::new(28), inv: vec![None; 36], ..Default::default() });
            });
        }
        M_CAT_SYNC => {
            let items: Vec<Option<ItemStack>> = m.items.iter().map(|b| crate::filters::decode(&*host, b)).collect();
            client(|c| {
                let Some(k) = c.cat.as_mut().filter(|k| k.pos == pos) else { return };
                if items.len() >= 38 {
                    k.inv = items[..36].to_vec();
                    k.carried = items[36].clone();
                    k.proxy = items[37].clone();
                }
            });
        }
        M_CLOSE => {
            client(|c| c.close = true);
        }
        _ => {}
    }
}

// ───────────────────────── окно заказа ─────────────────────────

struct ReqLayout {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    items_x: f32,
    items_y: f32,
    order_y: f32,
    lock_x: f32,
    beside_y: f32,
}

/// `StockKeeperRequestScreen.init`.
fn req_layout(size: [f32; 2]) -> ReqLayout {
    let mut h = size[1].floor() as i32 - 10;
    h -= (h - HEADER[3] as i32 - FOOTER[3] as i32).rem_euclid(BODY[3] as i32);
    h = h.min(HEADER[3] as i32 + FOOTER[3] as i32 + BODY[3] as i32 * 17);
    let w = 226;
    let x = ((size[0].floor() as i32 - w) / 2) as f32;
    let y = ((size[1].floor() as i32 - h) / 2) as f32;
    let (w, h) = (w as f32, h as f32);
    ReqLayout {
        x,
        y,
        w,
        h,
        items_x: x + ((w as i32 - ROWS_COLS * COL_W as i32) / 2 + 1) as f32,
        items_y: y + 33.0,
        order_y: y + h - 72.0,
        lock_x: x + 186.0,
        beside_y: y + 18.0,
    }
}

/// `getMaxScroll`.
fn max_scroll(r: &Req, l: &ReqLayout) -> i32 {
    let visible = l.h as i32 - 84;
    let mut rows = 2;
    for (i, list) in r.displayed.iter().enumerate() {
        if list.is_empty() {
            continue;
        }
        rows += 1;
        if r.categories.get(i).is_some_and(|c| c.hidden) {
            continue;
        }
        rows += (list.len() as f32 / ROWS_COLS as f32).ceil() as i32;
    }
    ((rows * ROW_H as i32 - visible + 50) / ROW_H as i32).max(0)
}

fn clamp_scroll(r: &mut Req, l: &ReqLayout) {
    let max = max_scroll(r, l) as f32;
    let prev = r.scroll.target;
    let t = prev.clamp(0.0, max);
    if prev != t {
        r.scroll.start(t);
    }
}

/// `refreshSearchResults`.
/// Строки планшета с предметами; `None` — предметов в нём нет.
fn clipboard_list(host: &dyn ClientHost, s: &ItemStack) -> Option<Vec<(ItemStack, i32)>> {
    if s.item().id(host) != crate::clipboard::ID {
        return None;
    }
    let book = crate::clipboard::read(crate::package::own(s, crate::clipboard::CONTENT).as_ref());
    let list: Vec<_> = book.pages.iter().flatten().filter_map(|e| Some((ItemStack::from_nbt(host, e.icon.as_ref()?)?, e.amount))).collect();
    (!list.is_empty()).then_some(list)
}

/// `requestSchematicList`.
fn request_list(r: &mut Req) {
    let Some(list) = &r.list else { return };
    r.order = list
        .iter()
        .map(|(s, n)| Entry { stack: s.clone(), count: (*n).min(count_in(&r.summary, s)) })
        .filter(|e| e.count > 0)
        .collect();
}

fn refresh(host: &dyn ClientHost, r: &mut Req, l: &ReqLayout, back_up: bool) {
    r.displayed = Vec::new();
    if back_up {
        r.scroll.start(0.0);
    }
    let Some(source) = r.snapshot.clone() else {
        clamp_scroll(r, l);
        return;
    };
    if r.list.is_some() {
        clamp_scroll(r, l);
        request_list(r);
        return;
    }
    r.categories = Vec::new();
    for (i, name) in r.names.iter().enumerate() {
        r.categories.push(CatEntry { hidden: r.hidden.contains(&(i as i32)), name: name.clone(), y: 0.0, target: i as i32 });
    }
    r.categories.push(CatEntry { hidden: r.hidden.contains(&-1), name: tr(host, "create.gui.stock_keeper.unsorted_category"), y: 0.0, target: -1 });
    let raw = r.search.value.clone();
    let mut any_in_category = false;
    let mut cat_y = 0.0;
    if raw.trim().is_empty() {
        r.displayed = source.clone();
    } else {
        let (mod_search, tag_search, rest) = if let Some(s) = raw.strip_prefix('@') {
            (true, false, s)
        } else if let Some(s) = raw.strip_prefix('#') {
            (false, true, s)
        } else {
            (false, false, raw.as_str())
        };
        let value = rest.to_lowercase();
        r.displayed = source.iter().map(|_| Vec::new()).collect();
        for (ci, cat) in source.iter().enumerate() {
            for e in cat {
                let id = e.stack.item().id(host).to_string();
                let (ns, path) = id.split_once(':').unwrap_or(("minecraft", &id));
                let hit = if mod_search {
                    ns.contains(&value)
                } else if tag_search {
                    tag_names(host, e.stack.item(), |t| t.iter().any(|t| t.contains(&value)))
                } else {
                    host.hover_name(&e.stack).to_lowercase().contains(&value) || path.contains(&value)
                };
                if hit {
                    r.displayed[ci].push(e.clone());
                }
            }
        }
    }
    let n = source.len();
    for ci in 0..r.displayed.len() {
        if let Some(c) = r.categories.get_mut(ci) {
            c.y = cat_y;
        }
        let list = &r.displayed[ci];
        if list.is_empty() {
            continue;
        }
        if ci < n - 1 {
            any_in_category = true;
        }
        cat_y += ROW_H;
        if !r.categories.get(ci).is_some_and(|c| c.hidden) {
            cat_y += (list.len() as f32 / ROWS_COLS as f32).ceil() * ROW_H;
        }
    }
    if !any_in_category {
        r.categories.clear();
    }
    clamp_scroll(r, l);
    update_craftable(host, r);
}

/// `syncJEI`.
fn sync_jei(r: &mut Req, from_jei: bool) {
    use crate::jei::SyncMode::{Both, FromJei, FromStockKeeper};
    let mode = crate::jei::mode();
    if !crate::jei::loaded() {
        return;
    }
    if matches!(mode, Both | FromJei) && from_jei {
        r.jei_text = crate::jei::search().unwrap_or_default();
        r.search.value = r.jei_text.chars().take(r.search.max).collect();
    } else if matches!(mode, Both | FromStockKeeper) && !from_jei {
        crate::jei::set_search(&r.search.value);
    }
}

fn as_pairs(list: &[Entry]) -> Vec<(ItemStack, i32)> {
    list.iter().map(|e| (e.stack.clone(), e.count)).collect()
}

/// `maxCraftable`.
fn max_craftable(host: &dyn ClientHost, r: &Req, craft: &Craft, summary: &[(ItemStack, i32)], modify: &dyn Fn(&ItemStack) -> i32, limit: i32) -> (i32, Vec<Vec<(usize, i32)>>) {
    let list: Vec<&mod_api::Ingredient> = craft.recipe.ingredients.iter().flatten().collect();
    crate::stockcraft::max_craftable(
        list.len(),
        &|i, s: &ItemStack| list[i].test(host, s),
        craft.output(),
        summary,
        modify,
        &|s| r.order.iter().any(|e| same_stack(&e.stack, s)),
        limit,
    )
}

/// `requestCraftable`.
fn request_craftable(host: &dyn ClientHost, r: &mut Req, i: usize, diff: i32) {
    let craft = r.recipes[i].clone();
    let away = diff < 0;
    let diff = if away { diff.max(-craft.count) } else { diff };
    if diff == 0 {
        return;
    }
    let summary = as_pairs(if away { &r.order } else { &r.summary });
    let modify = |s: &ItemStack| if away { 0 } else { -count_in(&r.order, s) };
    let limit = if away { -1 } else { ROWS_COLS - r.order.len() as i32 };
    let (max, lists) = max_craftable(host, r, &craft, &summary, &modify, limit);
    let out = craft.output();
    let max = max.min((diff.abs() + out - 1) / out * out);
    if max == 0 {
        return;
    }
    r.recipes[i].count += if away { -max } else { max };
    for list in lists {
        let mut remaining = max / out;
        for (e, n) in list {
            if remaining <= 0 {
                break;
            }
            let part = remaining.min(n);
            let stack = &summary[e].0;
            match order_for(r, stack) {
                Some(o) => o.count += if away { -part } else { part },
                None if !away => r.order.push(Entry { stack: crate::summary::with_count(stack, 1), count: part }),
                None => {}
            }
            remaining -= n;
        }
    }
    if away {
        r.order.retain(|e| e.count != 0);
    }
    update_craftable(host, r);
}

/// `updateCraftableAmounts`: рецепты — не больше, чем позволяет заказ.
fn update_craftable(host: &dyn ClientHost, r: &mut Req) {
    let available = as_pairs(&r.order);
    let mut used: Vec<Entry> = Vec::new();
    for i in 0..r.recipes.len() {
        let craft = r.recipes[i].clone();
        let (max, lists) = max_craftable(host, r, &craft, &available, &|s| -count_in(&used, s), -1);
        let count = craft.count.min(max);
        r.recipes[i].count = count;
        for list in lists {
            let mut remaining = count / craft.output();
            for (e, n) in list {
                if remaining <= 0 {
                    break;
                }
                let part = remaining.min(n);
                match used.iter_mut().find(|u| same_stack(&u.stack, &available[e].0)) {
                    Some(u) => u.count += part,
                    None => used.push(Entry { stack: available[e].0.clone(), count: part }),
                }
                remaining -= n;
            }
        }
    }
    r.can_package = r.order.iter().all(|o| count_in(&used, &o.stack) == o.count);
}

/// Место рецептов в окне: левый край первого.
fn recipes_x(r: &Req, l: &ReqLayout) -> f32 {
    l.x + ((l.w as i32 - COL_W as i32 * r.recipes.len() as i32) / 2 + 1) as f32
}

/// `StockKeeperTransferHandler`: рецепт из JEI в заказ.
pub(crate) fn jei_recipe(host: &dyn ClientHost, id: &str, max: bool) {
    let Some(recipe) = crate::stockcraft::find(host, id) else { return };
    let Some(mut r) = client(|c| c.req.take()) else { return };
    let cells = recipe.ingredients.len();
    let fits = r.snapshot.is_some() && (1..=9).contains(&cells) && r.order.len() < 9 && !r.recipes.iter().any(|c| c.recipe.id == id);
    if fits {
        let n = if max { crate::filters::max_stack(host, &recipe.result) as i32 } else { 1 };
        r.recipes.push(Craft { recipe: std::sync::Arc::new(recipe), count: 0 });
        r.search.value.clear();
        r.refresh_next = true;
        let at = r.recipes.len() - 1;
        request_craftable(host, &mut r, at, n);
    }
    client(|c| c.req = Some(r));
}

/// Окно для JEI (`StockKeeperRequestScreen.getExtraAreas`, `getHoveredIngredient`;
/// `StockKeeperCategoryScreen.getExtraAreas`).
pub(crate) fn jei_view(host: &dyn ClientHost, size: [f32; 2], m: [f32; 2]) -> Option<crate::jei::View> {
    let id = |s: &ItemStack| crate::filters::id_of(host, s);
    if ours_req(host) {
        let l = req_layout(size);
        return client(|c| {
            let r = c.req.as_ref()?;
            let tall = r.keeper.and_then(|k| k.bounding_box(host)).map_or(40.0, |[a, b]| ((b[1] - a[1]).max(0.0) * 50.0).floor() as f32);
            let mut extra = vec![[0.0, l.y + l.h - 15.0 - tall, l.x, size[1]]];
            if r.program.is_some() {
                extra.push([l.x + l.w, l.y + l.h - 65.0, 60.0, 50.0]);
            }
            let hover = hovered(r, &l, m).and_then(|(k, i)| match k {
                -2 => r.recipes.get(i).map(|c| id(&c.recipe.result)),
                -1 => r.order.get(i).map(|e| id(&e.stack)),
                k => r.displayed.get(k as usize)?.get(i).map(|e| id(&e.stack)),
            });
            Some(crate::jei::View {
                kind: "stock",
                rect: [l.x, l.y, l.w, l.h],
                extra,
                hover,
                typing: r.search.focused || r.address.focused,
                ordered: r.recipes.iter().map(|c| c.recipe.id.clone()).collect(),
                types: r.order.len(),
                ..Default::default()
            })
        });
    }
    if ours_cat(host) {
        let l = cat_layout(size);
        return client(|c| {
            let k = c.cat.as_ref()?;
            let hover = k.editing.and_then(|_| cat_slot_item(k, cat_hovered_slot(&l, m)?));
            Some(crate::jei::View {
                kind: "screen",
                rect: [l.x, l.y, l.w, l.h],
                extra: vec![[l.x + l.w, l.y + l.h - 40.0, 48.0, 40.0]],
                hover: hover.map(|s| id(&s)),
                typing: k.field.focused,
                ..Default::default()
            })
        });
    }
    None
}

/// `revalidateOrders`.
fn revalidate(r: &mut Req) {
    if r.snapshot.is_none() {
        r.order.clear();
        return;
    }
    let summary = r.summary.clone();
    for e in &mut r.order {
        e.count = count_in(&summary, &e.stack).min(e.count);
    }
    r.order.retain(|e| e.count > 0);
}

/// `containerTick`.
fn req_tick(host: &mut dyn ClientHost) {
    let size = client(|c| c.size);
    let l = req_layout(size);
    client(|c| {
        let Some(r) = c.req.as_mut() else { return };
        r.sounds_played = false;
        // `forcedEntries`: снять, когда запасы упали до ожидаемого.
        let summary = r.summary.clone();
        r.forced.retain(|f| {
            let limited = -f.count - 1;
            count_in(&summary, &f.stack) > limited
        });
        let all_empty = r.displayed.iter().all(|l| l.is_empty());
        r.empty_ticks = if all_empty { r.empty_ticks + 1 } else { 0 };
        r.success_ticks = if r.success_ticks > 0 && r.order.is_empty() { r.success_ticks + 1 } else { 0 };
    });
    let changed = client(|c| c.req.as_ref().is_some_and(|r| r.snap_gen != r.seen_gen || (r.snapshot.is_some() != r.seen_source)));
    if changed {
        client(|c| {
            if let Some(r) = c.req.as_mut() {
                r.seen_gen = r.snap_gen;
                r.seen_source = r.snapshot.is_some();
            }
        });
        let mut r = client(|c| c.req.take());
        if let Some(r) = r.as_mut() {
            refresh(&*host, r, &l, false);
            revalidate(r);
        }
        client(|c| c.req = r);
    }
    // `shouldSyncFromJEI`.
    if let Some(text) = crate::jei::focused_search() {
        client(|c| {
            if let Some(r) = c.req.as_mut().filter(|r| r.jei_text != text) {
                r.refresh_next = true;
                r.move_top_next = true;
                sync_jei(r, true);
            }
        });
    }
    let refresh_now = client(|c| c.req.as_mut().map(|r| (std::mem::take(&mut r.refresh_next), r.move_top_next)).filter(|(f, _)| *f));
    if let Some((_, top)) = refresh_now {
        let mut r = client(|c| c.req.take());
        if let Some(r) = r.as_mut() {
            refresh(&*host, r, &l, top);
        }
        client(|c| c.req = r);
    }
    let (pos, want_stock) = client(|c| {
        let Some(r) = c.req.as_mut() else { return (IVec3::ZERO, false) };
        r.scroll.tick();
        if (r.scroll.value - r.scroll.target).abs() < 1.0 / 16.0 {
            r.scroll.value = r.scroll.target;
        }
        // `StockTickerBlockEntity.tick` (клиент): счётчик до 100.
        if r.ticks_since_update < 100 {
            r.ticks_since_update += 1;
        }
        let want = r.ticks_since_update > 15;
        if want {
            r.ticks_since_update = 0;
        }
        (r.pos, want)
    });
    if want_stock {
        push_act(act(A_STOCK, pos));
    }
    // Кладовщик ушёл или умер — закрыть.
    let (keeper, burner) = client(|c| c.req.as_ref().map_or((None, None), |r| (r.keeper, r.burner)));
    // Здоровье клиенту может быть неизвестно: тогда жив, пока сущность есть в мире.
    let person_alive = keeper.is_some_and(|k| k.position(&*host).is_some() && host.living(k).and_then(|lv| lv.health(&*host)).is_none_or(|h| h > 0.0));
    let burner_alive = burner.is_some_and(|b| host.local_player().and_then(|p| p.entity().level(&*host)).is_some_and(|l| crate::stockticker::is_burner_keeper(&*host, l, b)));
    if !person_alive && !burner_alive {
        client(|c| c.close = true);
    }
}

fn req_removed() {
    // `removed`: пустой заказ (сохранить адрес) и скрытые категории.
    let Some(r) = client(|c| c.req.take()) else { return };
    let mut a = act(A_ORDER, r.pos);
    a.text = r.address.value.clone();
    push_act(a);
    let mut h = act(A_HIDE, r.pos);
    h.ints = r.hidden.iter().copied().collect();
    push_act(h);
}

/// `getHoveredSlot`: (-1, i) — заказ, (k, i) — запись категории `k`.
fn hovered(r: &Req, l: &ReqLayout, m: [f32; 2]) -> Option<(i32, usize)> {
    if r.list.is_some() {
        return None;
    }
    let x = m[0].floor() + 1.0;
    let y = m[1].floor();
    if x < l.items_x || x >= l.items_x + ROWS_COLS as f32 * COL_W {
        return None;
    }
    if y >= l.order_y && y < l.order_y + ROW_H {
        let col = ((x - l.items_x) / COL_W) as usize;
        if r.order.len() <= col {
            return None;
        }
        return Some((-1, col));
    }
    if y >= l.order_y - 31.0 && y < l.order_y - 31.0 + ROW_H {
        let col = ((x - recipes_x(r, l)) / COL_W).floor();
        if col >= 0.0 && (col as usize) < r.recipes.len() {
            return Some((-2, col as usize));
        }
    }
    if y < l.y + 16.0 || y > l.y + l.h - 80.0 {
        return None;
    }
    if !r.scroll.settled() {
        return None;
    }
    let local_y = y - l.items_y;
    for (ci, list) in r.displayed.iter().enumerate() {
        let (hidden, cy) = if r.categories.is_empty() { (false, 0.0) } else { (r.categories[ci].hidden, r.categories[ci].y) };
        if hidden {
            continue;
        }
        let off = if r.categories.is_empty() { 4.0 } else { ROW_H };
        let row = ((local_y - off - cy) / ROW_H + r.scroll.target).floor() as i32;
        let col = ((x - l.items_x) / COL_W) as i32;
        let slot = row * ROWS_COLS + col;
        if slot < 0 {
            return None;
        }
        if list.len() <= slot as usize {
            continue;
        }
        return Some((ci as i32, slot as usize));
    }
    None
}

fn order_for<'a>(r: &'a mut Req, s: &ItemStack) -> Option<&'a mut Entry> {
    r.order.iter_mut().find(|e| same_stack(&e.stack, s))
}

/// `isConfirmHovered`.
fn confirm_hovered(l: &ReqLayout, m: [f32; 2]) -> bool {
    let (mx, my) = (m[0].floor(), m[1].floor());
    let (cx, cy) = (l.x + 143.0, l.y + l.h - 39.0);
    mx >= cx && mx < cx + 78.0 && my >= cy && my < cy + 18.0
}

/// `drawItemCount`.
fn draw_count(draw: &mut dyn DrawContext, at: [f32; 2], count: i32) {
    let text = if count >= INF {
        "+".to_owned()
    } else if count >= 1_000_000 {
        format!("{}m", count / 1_000_000)
    } else if count >= 10_000 {
        format!("{}k", count / 1000)
    } else if count >= 1000 {
        format!("{:?}k", ((count * 10) / 1000) as f32 / 10.0)
    } else if count >= 100 {
        count.to_string()
    } else {
        format!(" {count}")
    };
    if text.trim().is_empty() {
        return;
    }
    let mut x = (-(text.chars().count() as f32) * 2.5).floor();
    for c in text.chars() {
        let (off, w) = match c {
            ' ' => {
                x += 4.0;
                continue;
            }
            '.' => (60.0, 3.0),
            'k' => (64.0, NUMBERS[2]),
            'm' => (70.0, 7.0),
            '+' => (84.0, 9.0),
            d => ((d as i32 - '0' as i32) as f32 * 6.0, NUMBERS[2]),
        };
        draw.sprite(TEX, [NUMBERS[0] + off, NUMBERS[1], w, NUMBERS[3]], [at[0] + 14.0 + x, at[1] + 10.0, w, NUMBERS[3]], None);
        x += w - 1.0;
    }
}

/// `renderItemEntry`.
fn draw_entry(draw: &mut dyn DrawContext, r: &Req, at: [f32; 2], e: &Entry, hovered: bool, orders: bool) {
    let mut custom = e.count;
    if !orders {
        if e.count < INF {
            let forced = count_in(&r.forced, &e.stack);
            if forced != 0 {
                custom = custom.min(-forced - 1);
            }
            if let Some(o) = r.order.iter().find(|o| same_stack(&o.stack, &e.stack)) {
                custom -= o.count;
            }
            custom = custom.max(0);
        }
        draw.sprite(TEX, SLOT, [at[0], at[1], SLOT[2], SLOT[3]], None);
    }
    let base = [at[0] + 1.0, at[1] + 1.0];
    if custom != 0 {
        let st = crate::summary::with_count(&e.stack, (custom.clamp(1, 99)) as u32);
        let size = if hovered { 16.0 * 1.075 } else { 16.0 };
        let off = (size - 16.0) / 2.0;
        draw.item_stack(&st, [base[0] - off, base[1] - off], size);
    }
    if custom > 1 {
        draw_count(draw, at, custom);
    }
}

pub(crate) fn screen_render(host: &dyn ClientHost, draw: &mut dyn DrawContext, screen: &mod_api::ScreenView<'_>) {
    if ours_req(host) {
        req_render(host, draw, screen);
    } else if ours_cat(host) {
        cat_render(host, draw, screen);
    }
}

fn req_render(host: &dyn ClientHost, draw: &mut dyn DrawContext, screen: &mod_api::ScreenView<'_>) {
    let size = draw.size();
    let m = screen.mouse;
    let partial = screen.partial_tick;
    client(|c| {
        c.size = size;
        c.mouse = m;
        c.partial = partial;
    });
    let l = req_layout(size);
    let Some(r) = client(|c| c.req.take()) else { return };
    let mut r = r;
    req_draw(host, draw, &mut r, &l, m, partial);
    client(|c| {
        if c.req.is_none() {
            c.req = Some(r);
        }
    });
}

fn req_draw(host: &dyn ClientHost, draw: &mut dyn DrawContext, r: &mut Req, l: &ReqLayout, m: [f32; 2], partial: f32) {
    // `renderBackground`.
    draw.fill_gradient([0.0, 0.0, draw.size()[0], draw.size()[1]], 0xC0_101010, 0xD0_101010);
    let scroll = r.scroll.get(partial);
    let hov = hovered(r, l, m);
    let (x, mut y) = (l.x, l.y);
    draw.sprite(TEX, HEADER, [x - 15.0, y, HEADER[2], HEADER[3]], None);
    y += HEADER[3];
    let bodies = ((l.h - HEADER[3] - FOOTER[3]) / BODY[3]) as i32;
    for _ in 0..bodies {
        draw.sprite(TEX, BODY, [x - 15.0, y, BODY[2], BODY[3]], None);
        y += BODY[3];
    }
    draw.sprite(TEX, FOOTER, [x - 15.0, y, FOOTER[2], FOOTER[3]], None);
    let y = l.y;
    let addr_at = [x + 27.0, y + l.h - 36.0];
    if r.address.value.trim().is_empty() && !r.address.focused {
        let t = styled(tr(host, "create.gui.stock_keeper.package_address"), None, true);
        let _ = draw.gui_paint(&[mod_api::GuiDraw::Text { text: t, x: addr_at[0] as i32, y: addr_at[1] as i32, color: 0xFF_CDBCA8, shadow: false }]);
    }
    // Кладовщик (`renderEntityInInventoryFollowsMouse`).
    if let Some(k) = r.keeper
        && let Some([[x0, y0, z0], [x1, y1, z1]]) = k.bounding_box(host)
    {
        let _ = z0;
        let _ = z1;
        let w = (x1 - x0) as f32;
        let hgt = (y1 - y0) as f32;
        let ox = ((w - 1.0).max(0.0) * 50.0).floor();
        let oy = ((hgt - 1.0).max(0.0) * 25.0).floor();
        let ex = x - 35.0 - ox;
        let ey = y + l.h - 47.0 - oy;
        let look = mod_api::GuiEntityLook::At([m[0], m[1].clamp(ey - 50.0, ey + 10.0)]);
        let view = mod_api::GuiEntityView::new([ex - 100.0, ey - 100.0, ex + 100.0, ey + 100.0], 50.0, 0.0, look);
        let _ = draw.entity(&mod_api::GuiEntity::existing(k), view);
    }
    // Horizon cannot render a block entity through the GUI's entity viewport; show its registered
    // Create item model in the same keeper area while the real burner remains the window anchor.
    if r.burner.is_some()
        && let Some(key) = mod_api::Identifier::parse(crate::burner::BURNER).ok().and_then(|id| host.item_key(&id))
        && let Some(stack) = ItemStack::new(key, 1)
    {
        let _ = draw.item_stack(&stack, [x - 58.0, y + l.h - 88.0], 46.0);
    }
    if let Some(s) = r.program.as_ref() {
        draw.item_stack(s,[x+l.w+5.0,y+l.h-70.0],56.0);
    }
    // Заказ.
    for (i, e) in r.order.iter().enumerate().take(ROWS_COLS as usize) {
        let h = hov == Some((-1, i));
        draw_entry(draw, r, [l.items_x + i as f32 * COL_W, l.order_y], e, h, true);
    }
    if r.order.len() > 9 {
        draw.text(&format!("[+{}]", r.order.len() - 9), [x + l.w - 40.0, l.order_y + 21.0], 0xFF_F8F8EC, true);
    }
    let just_sent = r.order.is_empty() && r.success_ticks > 0;
    if confirm_hovered(l, m) && !just_sent {
        draw.sprite(TEX, SEND_HOVER, [x + l.w - 81.0, y + l.h - 41.0, SEND_HOVER[2], SEND_HOVER[3]], None);
    }
    let title = tr(host, "create.gui.stock_keeper.title");
    let tw = draw.text_width(&title);
    draw.text(&title, [x + (l.w / 2.0).floor() - (tw / 2.0).floor(), y + 4.0], 0xFF_714A40, false);
    let send = tr(host, if r.program.is_some() { "create.gui.stock_keeper.configure" } else { "create.gui.stock_keeper.send" });
    let sw = draw.text_width(&send);
    let sx = x + l.w - 42.0 - (sw / 2.0).floor();
    if just_sent {
        let a = ((r.success_ticks as f32 + partial - 5.0) / 5.0).clamp(0.0, 1.0);
        if r.success_ticks < 10 {
            let alpha = (((1.0 - a * a) * 255.0) as u32).max(4) << 24;
            draw.text(&send, [sx + a * a * 50.0, y + l.h - 35.0], alpha | 0x252525, false);
        }
        let msgt = tr(host, "create.gui.stock_keeper.request_sent");
        let a = ((r.success_ticks as f32 + partial - 10.0) / 5.0).clamp(0.0, 1.0);
        let mw = draw.text_width(&msgt);
        let mx = x + (l.w / 2.0).floor() - ((mw + 10.0) / 2.0).floor();
        let my = l.order_y + 5.0;
        if a > 0.0 {
            draw.sprite(TEX, BANNER_L, [mx - 8.0, my - 4.0, BANNER_L[2], BANNER_L[3]], None);
            draw.sprite(TEX, BANNER_M, [mx, my - 4.0, mw + 14.0, 16.0], None);
            draw.sprite(TEX, BANNER_R, [mx + mw + 10.0, my - 4.0, BANNER_R[2], BANNER_R[3]], None);
            let alpha = (((a * 255.0) as u32).max(4)) << 24;
            draw.text(&msgt, [mx + 5.0, my], alpha | 0x8C5D4B, false);
        }
    } else {
        draw.text(&send, [sx, y + l.h - 35.0], 0xFF_252525, false);
    }
    // Окно с запасами (`enableScissor`).
    let wx = x + 21.0;
    let wx2 = wx + 184.0;
    let wy = y + 17.0;
    let wy2 = y + l.h - 80.0;
    let _ = draw.push_clip([wx - 5.0, wy, wx2 + 10.0 - (wx - 5.0), wy2 - wy]);
    let shift_y = -scroll * ROW_H;
    let max = max_scroll(r, l);
    let mut slice = -2.0;
    while slice < max as f32 * ROW_H + l.h - 72.0 {
        let sy = slice - scroll * ROW_H;
        if sy >= -20.0 && sy <= l.h - 72.0 {
            draw.sprite(TEX, REQ_BG, [x + 22.0, y + slice + 18.0 + shift_y, REQ_BG[2], REQ_BG[3]], None);
        }
        slice += REQ_BG[3];
    }
    let search_y = y + 22.0;
    draw.sprite(TEX, SEARCH, [x + 42.0, search_y - 5.0 + shift_y, SEARCH[2], SEARCH[3]], None);
    draw_field(draw, &r.search, [x + 71.0, search_y + shift_y], 0xFF_4A2D31);
    if r.search.value.trim().is_empty() && !r.search.focused {
        let label = tr(host, "create.gui.stock_keeper.search_items");
        let lw = draw.text_width(&label);
        draw.text(&label, [x + (l.w / 2.0).floor() - (lw / 2.0).floor(), search_y + shift_y], 0xFF_4A2D31, false);
    }
    if r.displayed.iter().all(|d| d.is_empty()) {
        let msgt = trouble(host, r);
        let a = ((r.empty_ticks as f32 - 10.0) / 5.0).clamp(0.0, 1.0);
        if a > 0.0 {
            let alpha = (((a * 255.0) as u32).max(4)) << 24;
            for (i, line) in wrap(draw, &msgt, 160.0).iter().enumerate() {
                let lw = draw.text_width(line);
                let lx = x + (l.w / 2.0).floor() - (lw / 2.0).floor();
                let ly = l.items_y + 20.0 + i as f32 * 10.0 + shift_y;
                draw.text(line, [lx + 1.0, ly + 1.0], alpha | 0x4A2D31, false);
                draw.text(line, [lx, ly], alpha | 0xF8F8EC, false);
            }
        }
    }
    for (ci, list) in r.displayed.iter().enumerate() {
        let entry = if r.categories.is_empty() { None } else { r.categories.get(ci) };
        let cy = entry.map_or(0.0, |e| e.y);
        if list.is_empty() {
            continue;
        }
        if let Some(e) = entry {
            let tex = if e.hidden { CAT_HIDDEN } else { CAT_SHOWN };
            draw.sprite(TEX, tex, [l.items_x, l.items_y + cy + 6.0 + shift_y, tex[2], tex[3]], None);
            draw.text(&e.name, [l.items_x + 10.0, l.items_y + cy + 8.0 + shift_y], 0xFF_4A2D31, false);
            draw.text(&e.name, [l.items_x + 9.0, l.items_y + cy + 7.0 + shift_y], 0xFF_F8F8EC, false);
            if e.hidden {
                continue;
            }
        }
        for (i, it) in list.iter().enumerate() {
            let off = if r.categories.is_empty() { 4.0 } else { ROW_H };
            let py = l.items_y + cy + off + (i as i32 / ROWS_COLS) as f32 * ROW_H;
            let cull = py - scroll * ROW_H;
            if cull < y {
                continue;
            }
            if cull > y + l.h - 72.0 {
                break;
            }
            let h = hov == Some((ci as i32, i));
            draw_entry(draw, r, [l.items_x + (i as i32 % ROWS_COLS) as f32 * COL_W, py + shift_y], it, h, false);
        }
    }
    if r.admin {
        let tex = if r.locked { LOCKED } else { UNLOCKED };
        draw.sprite(TEX, tex, [l.lock_x, l.beside_y + shift_y, tex[2], tex[3]], None);
    }
    if crate::jei::loaded() {
        let x = match crate::jei::mode() {
            crate::jei::SyncMode::Both => 160.0,
            crate::jei::SyncMode::FromStockKeeper => 176.0,
            crate::jei::SyncMode::FromJei => 192.0,
            crate::jei::SyncMode::None => 208.0,
        };
        draw.sprite(TEX, [x, 176.0, 15.0, 16.0], [l.x + 25.0, l.beside_y + shift_y, 15.0, 16.0], None);
    }
    let _ = draw.pop_clip();
    // Полоса прокрутки.
    let win_h = l.h - 92.0;
    let total = max as f32 * ROW_H + win_h;
    let bar = ((win_h / total * (win_h - 2.0)).floor()).max(5.0);
    if bar < win_h - 2.0 {
        let bx = l.items_x + ROWS_COLS as f32 * COL_W;
        let by = y + 15.0 + (scroll * ROW_H) / total * (win_h - 2.0);
        draw.sprite(TEX, SCROLL_PAD, [bx, by, SCROLL_PAD[2], bar], None);
        draw.sprite(TEX, SCROLL_TOP, [bx, by, SCROLL_TOP[2], SCROLL_TOP[3]], None);
        if bar > 16.0 {
            draw.sprite(TEX, SCROLL_MID, [bx, by + (bar / 2.0).floor() - 4.0, SCROLL_MID[2], SCROLL_MID[3]], None);
        }
        draw.sprite(TEX, SCROLL_BOT, [bx, by + bar - 5.0, SCROLL_BOT[2], SCROLL_BOT[3]], None);
    }
    // Рецепты из JEI.
    if !r.recipes.is_empty() {
        let (jx, jy) = (recipes_x(r, l), l.order_y - 31.0);
        let mut px = jx - 3.0;
        draw.sprite(TEX, BLUEPRINT_L, [px, jy - 3.0, BLUEPRINT_L[2], BLUEPRINT_L[3]], None);
        px += 10.0;
        for _ in 0..=(r.recipes.len() - 1) * 5 {
            draw.sprite(TEX, BLUEPRINT_M, [px, jy - 3.0, BLUEPRINT_M[2], BLUEPRINT_M[3]], None);
            px += 4.0;
        }
        draw.sprite(TEX, BLUEPRINT_R, [px, jy - 3.0, BLUEPRINT_R[2], BLUEPRINT_R[3]], None);
        for (i, c) in r.recipes.iter().enumerate() {
            // `renderItemEntry`: предмет и число видны и при нуле.
            let at = [jx + i as f32 * COL_W, jy];
            let size = if hov == Some((-2, i)) { 16.0 * 1.075 } else { 16.0 };
            let off = (size - 16.0) / 2.0;
            draw.item_stack(&crate::summary::with_count(&c.recipe.result, 1), [at[0] + 2.0 - off, at[1] + 2.0 - off], size);
            draw_count(draw, [at[0] + 1.0, at[1] + 1.0], c.count);
        }
    }
    // Поле адреса (виджет).
    r.address.draw(draw, addr_at, 92.0, 0xFF_714A40, false);
    // `renderForeground`: подсказки.
    if let Some((k, i)) = hov {
        if let Some(c) = (k == -2).then(|| r.recipes.get(i)).flatten() {
            let mut lines = item_tooltip(host, &c.recipe.result);
            if let Some(first) = lines.first_mut() {
                *first = Text::literal(tr(host, "create.gui.stock_keeper.craft").replace("%1$s", &host.hover_name(&c.recipe.result)));
            }
            let _ = draw.gui_tooltip(&lines, m);
        }
        let e = if k == -2 { None } else if k == -1 { r.order.get(i) } else { r.displayed.get(k as usize).and_then(|l| l.get(i)) };
        if let Some(e) = e {
            let _ = draw.gui_tooltip(&item_tooltip(host, &e.stack), m);
        }
    }
    if scroll < 1.0 && m[1] > l.beside_y && m[1] <= l.beside_y + 15.0 && crate::jei::loaded() && m[0] > l.x + 25.0 && m[0] <= l.x + 40.0 {
        let key = format!("create.gui.stock_keeper.jei_sync.{}", crate::jei::mode().name());
        let lines = vec![
            Text::literal(tr(host, &key)),
            styled(tr(host, &format!("{key}.description")), Some("gray"), false),
            styled(tr(host, "create.gui.stock_keeper.click_to_cycle"), Some("dark_gray"), true),
        ];
        let _ = draw.gui_tooltip(&lines, m);
    }
    if scroll < 1.0 && m[1] > l.beside_y && m[1] <= l.beside_y + 15.0 && r.admin && m[0] > l.lock_x && m[0] <= l.lock_x + 15.0 {
        let head = if r.locked { "create.gui.stock_keeper.network_locked" } else { "create.gui.stock_keeper.network_open" };
        let lines = vec![
            Text::literal(tr(host, head)),
            styled(tr(host, "create.gui.stock_keeper.network_lock_tip"), Some("gray"), false),
            styled(tr(host, "create.gui.stock_keeper.network_lock_tip_1"), Some("gray"), false),
            styled(tr(host, "create.gui.stock_keeper.network_lock_tip_2"), Some("dark_gray"), true),
        ];
        let _ = draw.gui_tooltip(&lines, m);
    }
    if r.address.value.trim().is_empty() && !r.address.focused && inside(addr_at, m, 92.0, 10.0) {
        let lines = vec![
            styled(tr(host, "create.gui.factory_panel.restocker_address"), Some(HEADER_RGB), false),
            styled(tr(host, "create.gui.schedule.lmb_edit"), Some("dark_gray"), true),
        ];
        let _ = draw.gui_tooltip(&lines, m);
    }
    r.address.draw_popup(host, draw, m);
}

/// `getTroubleshootingMessage`.
fn trouble(host: &dyn ClientHost, r: &Req) -> String {
    let key = match &r.snapshot {
        None => "checking_stocks",
        Some(_) if r.active_links == 0 => "no_packagers_linked",
        Some(s) if s.iter().all(|c| c.is_empty()) && s.len() <= 1 => "inventories_empty",
        Some(s) if s.iter().all(|c| c.is_empty()) => "inventories_empty",
        _ if r.list.is_some() && r.order.is_empty() => "schematic_list.no_results",
        _ if r.list.is_some() => "schematic_list.requesting",
        _ => "no_search_results",
    };
    tr(host, &format!("create.gui.stock_keeper.{key}"))
}

/// `Font.split(msg, width)`: по словам.
fn wrap(draw: &dyn DrawContext, s: &str, width: f32) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for word in s.split(' ') {
        let cand = if cur.is_empty() { word.to_owned() } else { format!("{cur} {word}") };
        if draw.text_width(&cand) > width && !cur.is_empty() {
            out.push(std::mem::take(&mut cur));
            cur = word.to_owned();
        } else {
            cur = cand;
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// `EditBox.renderWidget` без рамки и тени: текст и мигающий курсор.
fn draw_field(draw: &mut dyn DrawContext, f: &Field, at: [f32; 2], color: u32) {
    draw.text(&f.value, at, color, false);
    let blink = (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0) / 300) % 2 == 0;
    if f.focused && blink {
        let w = draw.text_width(&f.value);
        draw.text("_", [at[0] + w, at[1]], color, false);
    }
}

fn req_mouse(host: &dyn ClientHost, button: i32, m: [f32; 2]) -> bool {
    let size = client(|c| c.size);
    let l = req_layout(size);
    let shift = shift(host);
    let ctrl = ctrl(host);
    client(|c| {
        let Some(r) = c.req.as_mut() else { return true };
        let lmb = button == 0;
        let rmb = button == 1;
        let search_at = [l.x + 71.0, l.y + 22.0];
        let addr_at = [l.x + 27.0, l.y + l.h - 36.0];
        let over_search = inside(search_at, m, 100.0, 9.0);
        let over_addr = inside(addr_at, m, 92.0, 10.0);
        if r.address.popup_click(m) {
            return true;
        }
        if rmb && over_search {
            r.search.value.clear();
            r.refresh_next = true;
            r.move_top_next = true;
            r.search.focused = true;
            sync_jei(r, false);
            return true;
        }
        // `AddressEditBox`: ПКМ — очистить.
        if rmb && over_addr {
            r.address.click(true, button, m[0] - addr_at[0], host);
            r.search.focused = false;
            return true;
        }
        if lmb && over_addr {
            r.address.click(true, button, m[0] - addr_at[0], host);
            r.search.focused = false;
            return true;
        }
        r.address.focused = false;
        if lmb && over_search {
            r.search.focused = true;
            return true;
        }
        r.search.focused = false;
        let max = max_scroll(r, &l);
        let bar_x = l.items_x + ROWS_COLS as f32 * COL_W - 1.0;
        if max > 0 && lmb && m[0] > bar_x && m[0] <= bar_x + 8.0 && m[1] > l.y + 15.0 && m[1] < l.y + l.h - 82.0 {
            r.scroll_handle = true;
            return true;
        }
        let hov = hovered(r, &l, m);
        if r.scroll.target == 0.0 && lmb && m[1] > l.beside_y && m[1] <= l.beside_y + 15.0 && crate::jei::loaded() && m[0] > l.x + 25.0 && m[0] <= l.x + 40.0 {
            crate::jei::cycle();
            r.refresh_next = true;
            r.move_top_next = true;
            sync_jei(r, false);
            c.sounds.push(("minecraft:ui.button.click", 0.25, 1.0));
            return true;
        }
        if r.scroll.target == 0.0 && lmb && m[1] > l.beside_y && m[1] <= l.beside_y + 15.0 && r.admin && m[0] > l.lock_x && m[0] <= l.lock_x + 15.0 {
            r.locked = !r.locked;
            let mut a = act(A_LOCK, r.pos);
            a.flag = r.locked;
            c.outbox.push(a);
            c.sounds.push(("minecraft:ui.button.click", 0.25, 1.0));
            return true;
        }
        if lmb && confirm_hovered(&l, m) {
            send_it(c, host);
            c.sounds.push(("minecraft:ui.button.click", 0.25, 1.0));
            return true;
        }
        let Some(r) = c.req.as_mut() else { return true };
        let local_y = m[1] - l.items_y;
        if r.scroll.settled() && lmb && !r.categories.is_empty() && m[0] >= l.items_x && m[0] < l.items_x + ROWS_COLS as f32 * COL_W && m[1] >= l.y + 16.0 && m[1] <= l.y + l.h - 80.0 {
            for ci in 0..r.displayed.len() {
                let e = r.categories[ci].clone();
                if ((local_y - e.y) / ROW_H + r.scroll.target).floor() != 0.0 {
                    continue;
                }
                if r.displayed[ci].is_empty() {
                    continue;
                }
                if e.target >= r.names.len() as i32 {
                    continue;
                }
                if !e.hidden {
                    r.hidden.insert(e.target);
                    c.sounds.push(("minecraft:entity.item_frame.rotate_item", 0.25, 1.5));
                } else {
                    r.hidden.remove(&e.target);
                    c.sounds.push(("minecraft:entity.item_frame.rotate_item", 0.25, 0.675));
                }
                r.refresh_next = true;
                r.move_top_next = false;
                return true;
            }
        }
        let Some((k, i)) = hov else { return true };
        if !lmb && !rmb {
            return true;
        }
        if k == -2 {
            let count = r.recipes[i].count;
            if rmb && count == 0 {
                r.recipes.remove(i);
                return true;
            }
            let n = if shift { crate::filters::max_stack(&*host, &r.recipes[i].recipe.result) as i32 } else if ctrl { 10 } else { 1 };
            request_craftable(host, r, i, if rmb { -n } else { n });
            return true;
        }
        let order_clicked = k == -1;
        let entry = if order_clicked { r.order[i].clone() } else { r.displayed[k as usize][i].clone() };
        let transfer = if shift { crate::filters::max_stack(&*host, &entry.stack) as i32 } else if ctrl { 10 } else { 1 };
        if order_for(r, &entry.stack).is_none() {
            if r.order.len() >= ROWS_COLS as usize || rmb {
                return true;
            }
            r.order.push(Entry { stack: crate::summary::with_count(&entry.stack, 1), count: 0 });
            c.sounds.push(("minecraft:block.wool.step", 0.75 * 0.25, 1.2));
            c.sounds.push(("minecraft:block.bamboo_wood.step", 0.75 * 0.25, 0.8));
        }
        let Some(r) = c.req.as_mut() else { return true };
        let Some(o) = order_for(r, &entry.stack) else { return true };
        let current = o.count;
        if rmb || order_clicked {
            o.count = current - transfer;
            if o.count <= 0 {
                r.order.retain(|e| !same_stack(&e.stack, &entry.stack));
                c.sounds.push(("minecraft:block.wool.step", 0.75 * 0.25, 1.8));
                c.sounds.push(("minecraft:block.bamboo_wood.step", 0.75 * 0.25, 1.8));
            }
            return true;
        }
        o.count = current + transfer.min(entry.count - current);
        true
    })
}

/// `sendIt`.
fn send_it(c: &mut Client, host: &dyn ClientHost) {
    let Some(r) = c.req.as_mut() else { return };
    revalidate(r);
    if r.order.is_empty() {
        return;
    }
    r.forced = Vec::new();
    for o in &r.order {
        let n = count_in(&r.summary, &o.stack);
        if n == INF {
            continue;
        }
        r.forced.push(Entry { stack: o.stack.clone(), count: -1 - (n - o.count).max(0) });
    }
    let mut a = act(A_ORDER, r.pos);
    a.text = r.address.value.clone();
    a.counts = r.order.iter().map(|e| e.count).collect();
    a.flag = r.program.is_some();
    if a.flag || r.list.is_some() { c.close = true; }
    a.items = r.order.iter().map(|e| crate::filters::encode(host, Some(&e.stack))).collect();
    if r.can_package {
        for c in r.recipes.iter().filter(|c| c.recipe.crafting) {
            let order: Vec<i32> = r.order.iter().map(|e| e.count).collect();
            let list = &c.recipe.ingredients;
            let fits = |i: usize, e: usize| list[i].as_ref().is_some_and(|g| g.test(host, &r.order[e].stack));
            let pattern = |left: &[i32]| crate::stockcraft::pattern(list.len(), &|i| list[i].is_none(), &fits, c.recipe.shape, left);
            for (cells, n) in crate::stockcraft::split_crafts(c.count / c.output(), &order, &pattern) {
                a.ints.push(n);
                a.crafts.extend(cells.into_iter().map(|e| crate::filters::encode(host, e.map(|e| &r.order[e].stack))));
            }
        }
    }
    r.recipes.clear();
    r.order.clear();
    r.ticks_since_update = 10;
    r.success_ticks = 1;
    c.outbox.push(a);
}

fn req_scroll(host: &dyn ClientHost, dy: f64, m: [f32; 2]) -> bool {
    let size = client(|c| c.size);
    let l = req_layout(size);
    let shift = shift(host);
    let ctrl = ctrl(host);
    client(|c| {
        let Some(r) = c.req.as_mut() else { return true };
        if r.address.popup_scroll(m, dy) {
            return true;
        }
        let hov = hovered(r, &l, m);
        let max = max_scroll(r, &l);
        let no_hover = hov.is_none();
        if no_hover || hov.is_some_and(|(k, _)| k >= 0) && !shift && max != 0 {
            let dir = (dy.abs().ceil() * -dy.signum()) as f32;
            let t = (r.scroll.target + dir).round().clamp(0.0, max as f32);
            r.scroll.chase(t, 0.5);
            return true;
        }
        let Some((k, i)) = hov else { return true };
        let remove = dy < 0.0;
        let transfer = dy.abs().ceil() as i32 * if ctrl { 10 } else { 1 };
        if k == -2 {
            request_craftable(host, r, i, if remove { -transfer } else { transfer });
            return true;
        }
        let order_clicked = k == -1;
        let entry = if order_clicked { r.order[i].clone() } else { r.displayed[k as usize][i].clone() };
        if order_for(r, &entry.stack).is_none() {
            if r.order.len() >= ROWS_COLS as usize || remove {
                return true;
            }
            r.order.push(Entry { stack: crate::summary::with_count(&entry.stack, 1), count: 0 });
            c.sounds.push(("minecraft:block.wool.step", 0.75 * 0.25, 1.2));
            c.sounds.push(("minecraft:block.bamboo_wood.step", 0.75 * 0.25, 0.8));
        }
        let Some(r) = c.req.as_mut() else { return true };
        let avail = count_in(&r.summary, &entry.stack);
        let Some(o) = order_for(r, &entry.stack) else { return true };
        let current = o.count;
        if remove {
            o.count = current - transfer;
            if o.count <= 0 {
                r.order.retain(|e| !same_stack(&e.stack, &entry.stack));
                c.sounds.push(("minecraft:block.wool.step", 0.75 * 0.25, 1.8));
                c.sounds.push(("minecraft:block.bamboo_wood.step", 0.75 * 0.25, 1.8));
            } else if o.count != current {
                c.sounds.push(("create:scroll_value", 0.25 * 0.25, 1.2));
            }
            return true;
        }
        o.count = current + transfer.min(avail - current);
        if o.count != current && current != 0 {
            c.sounds.push(("create:scroll_value", 0.25 * 0.25, 1.2));
        }
        true
    })
}

fn req_dragged(m: [f32; 2]) {
    let size = client(|c| c.size);
    let l = req_layout(size);
    client(|c| {
        let Some(r) = c.req.as_mut() else { return };
        if !r.scroll_handle {
            return;
        }
        let max = max_scroll(r, &l);
        let win_h = l.h - 92.0;
        let total = max as f32 * ROW_H + win_h;
        let bar = ((win_h / total * (win_h - 2.0)).floor()).max(5.0);
        if bar >= win_h - 2.0 {
            return;
        }
        let t = (m[1] - l.y - 15.0 - bar / 2.0) * total / (win_h - 2.0) / ROW_H;
        r.scroll.chase(t.clamp(0.0, max as f32), 0.8);
    });
}

fn req_key(host: &dyn ClientHost, key: &str) -> bool {
    let shift = shift(host);
    let ctrl = ctrl(host);
    client(|c| {
        let Some(r) = c.req.as_mut() else { return false };
        r.ignore_text = false;
        // `keyChat` (T): фокус в поиск.
        if !r.address.focused && !r.search.focused && key == "key.keyboard.t" {
            r.ignore_text = true;
            r.search.focused = true;
            return true;
        }
        let enter = key == "key.keyboard.enter" || key == "key.keyboard.keypad.enter";
        if enter && r.search.focused {
            r.search.focused = false;
            return true;
        }
        if enter && shift {
            send_it(c, host);
            return true;
        }
        let Some(r) = c.req.as_mut() else { return false };
        if r.address.focused {
            let mods = u32::from(shift) | u32::from(ctrl) << 1;
            if r.address.key(host, key, mods) {
                return true;
            }
            return key != "key.keyboard.escape";
        }
        if r.search.focused {
            if r.search.key(key, ctrl) {
                r.refresh_next = true;
                r.move_top_next = true;
                sync_jei(r, false);
                return true;
            }
            return key != "key.keyboard.escape";
        }
        // `AbstractContainerScreen.keyPressed`: инвентарь закрывает.
        if key == "key.keyboard.e" {
            c.close = true;
            return true;
        }
        false
    })
}

fn req_char(ch: char) -> bool {
    client(|c| {
        let Some(r) = c.req.as_mut() else { return false };
        if r.ignore_text {
            return false;
        }
        if r.address.focused && r.address.typed(ch) {
            return true;
        }
        let before = r.search.value.clone();
        if !r.search.type_char(ch) {
            return false;
        }
        if before != r.search.value {
            r.refresh_next = true;
            r.move_top_next = true;
            sync_jei(r, false);
        }
        true
    })
}

// ───────────────────────── окно категорий ─────────────────────────

const CARD_HEADER: f32 = 20.0;
const SLICES: i32 = 4;

struct CatLayout {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

fn cat_layout(size: [f32; 2]) -> CatLayout {
    let w = CATEGORY[2] as i32;
    let h = CATEGORY[3] as i32 * SLICES + CAT_HEADER[3] as i32 + CAT_FOOTER[3] as i32;
    CatLayout { x: ((size[0].floor() as i32 - w) / 2) as f32, y: ((size[1].floor() as i32 - h) / 2) as f32, w: w as f32, h: h as f32 }
}

/// Слоты окна правки: 0 — посредник (16, 24), 1..=36 — инвентарь (18, 106).
fn cat_slot_pos(slot: i32) -> [f32; 2] {
    if slot == 0 {
        return [16.0, 24.0];
    }
    let i = slot - 1;
    if i < 27 {
        [18.0 + (i % 9) as f32 * 18.0, 106.0 + (i / 9) as f32 * 18.0]
    } else {
        [18.0 + (i - 27) as f32 * 18.0, 106.0 + 58.0]
    }
}

/// Слот меню → номер в `Inventory`.
fn cat_inv_index(slot: i32) -> Option<usize> {
    match slot - 1 {
        s @ 0..27 => Some(s as usize + 9),
        s @ 27..36 => Some(s as usize - 27),
        _ => None,
    }
}

fn cat_slot_item(k: &Cat, slot: i32) -> Option<ItemStack> {
    if slot == 0 {
        return k.proxy.clone();
    }
    cat_inv_index(slot).and_then(|i| k.inv.get(i).cloned().flatten())
}

fn cat_hovered_slot(l: &CatLayout, m: [f32; 2]) -> Option<i32> {
    (0..=36).find(|s| {
        let p = cat_slot_pos(*s);
        let (x, y) = (l.x + p[0], l.y + p[1]);
        m[0] >= x - 1.0 && m[0] < x + 17.0 && m[1] >= y - 1.0 && m[1] < y + 17.0
    })
}

fn entry_name(host: &dyn ClientHost, e: &Option<ItemStack>) -> String {
    match e {
        None => tr(host, "create.gui.stock_ticker.empty_category_name_placeholder"),
        Some(s) => {
            let n = host.hover_name(s);
            let short: String = n.chars().take(20).collect::<String>().trim_end().to_owned();
            if n.chars().count() > 20 { format!("{short}...") } else { short }
        }
    }
}

fn cat_render(host: &dyn ClientHost, draw: &mut dyn DrawContext, screen: &mod_api::ScreenView<'_>) {
    let size = draw.size();
    let m = screen.mouse;
    let partial = screen.partial_tick;
    client(|c| {
        c.size = size;
        c.mouse = m;
        c.partial = partial;
    });
    let l = cat_layout(size);
    let Some(k) = client(|c| c.cat.take()) else { return };
    cat_draw(host, draw, &k, &l, m, partial);
    client(|c| {
        if c.cat.is_none() {
            c.cat = Some(k);
        }
    });
}

fn block_name(host: &dyn ClientHost) -> String {
    tr(host, "block.create.stock_ticker")
}

fn cat_draw(host: &dyn ClientHost, draw: &mut dyn DrawContext, k: &Cat, l: &CatLayout, m: [f32; 2], partial: f32) {
    let (sw, sh) = (draw.size()[0], draw.size()[1]);
    draw.fill_gradient([0.0, 0.0, sw, sh], 0xC0_101010, 0xD0_101010);
    let (x, mut y) = (l.x, l.y);
    draw.sprite(TEX_CAT, CAT_HEADER, [x, y, CAT_HEADER[2], CAT_HEADER[3]], None);
    y += CAT_HEADER[3];
    for _ in 0..SLICES {
        draw.sprite(TEX_CAT, CATEGORY, [x, y, CATEGORY[2], CATEGORY[3]], None);
        y += CATEGORY[3];
    }
    draw.sprite(TEX_CAT, CAT_FOOTER, [x, y, CAT_FOOTER[2], CAT_FOOTER[3]], None);
    draw.sprite(TEX_CAT, CAT_SAYS, [x + l.w - 6.0, y + 7.0, CAT_SAYS[2], CAT_SAYS[3]], None);
    let name = block_name(host);
    let center = x + (CATEGORY[2] / 2.0).floor();
    let nw = draw.text_width(&name);
    draw.text(&name, [center - (nw / 2.0).floor(), l.y + 4.0], 0xFF_3D3C48, false);
    let editing = k.editing.is_some();
    if !editing {
        // `renderCategories`.
        let _ = draw.push_clip([x + 3.0, l.y + 16.0, 184.0, 3.0 + CATEGORY[3] * SLICES as f32]);
        let off = -k.scroll.get(partial);
        let mut yo = 25.0;
        for i in 0..=k.schedule.len() {
            if i == k.schedule.len() {
                draw.sprite(TEX_CAT, CAT_NEW, [x + 7.0, l.y + yo + off, CAT_NEW[2], CAT_NEW[3]], None);
                break;
            }
            let (cx, cy) = (x + 7.0, l.y + yo + off);
            draw.sprite(TEX_CAT, CAT_ENTRY, [cx, cy, CAT_ENTRY[2], CAT_ENTRY[3]], None);
            if i > 0 {
                draw.sprite(TEX_CAT, CAT_UP, [cx + 160.0 + 12.0, cy + CARD_HEADER - 18.0, 8.0, 8.0], None);
            }
            if i + 1 < k.schedule.len() {
                draw.sprite(TEX_CAT, CAT_DOWN, [cx + 160.0 + 12.0, cy + CARD_HEADER - 9.0, 8.0, 8.0], None);
            }
            if let Some(s) = &k.schedule[i] {
                draw.item_stack(s, [cx + 14.0, cy + 1.0], 16.0);
            }
            draw.text(&entry_name(host, &k.schedule[i]), [cx + 35.0, cy + 5.0], 0xFF_656565, false);
            yo += CARD_HEADER;
        }
        let _ = draw.pop_clip();
        icon_button(draw, [x + CATEGORY[2] - 25.0, l.y + l.h - 25.0], I_CONFIRM, m, false);
    } else {
        draw.fill_gradient([0.0, 0.0, sw, sh], 0xC0_101010, 0xD0_101010);
        let mut y = l.y - 5.0;
        draw.sprite(TEX_CAT, CAT_HEADER, [x, y, CAT_HEADER[2], CAT_HEADER[3]], None);
        y += CAT_HEADER[3];
        draw.sprite(TEX_CAT, CAT_EDIT, [x, y, CAT_EDIT[2], CAT_EDIT[3]], None);
        y += CAT_EDIT[3];
        draw.sprite(TEX_CAT, CAT_FOOTER, [x, y, CAT_FOOTER[2], CAT_FOOTER[3]], None);
        // `renderPlayerInventory(x + 10, y + 88)`.
        let (ix, iy) = (x + 10.0, l.y + 88.0);
        draw.sprite("create:gui/player_inventory", [0.0, 0.0, INV_W, INV_H], [ix, iy, INV_W, INV_H], None);
        draw.text(&tr(host, "container.inventory"), [ix + 8.0, iy + 6.0], 0xFF_404040, false);
        let t = tr(host, "create.gui.stock_ticker.category_editor");
        let tw = draw.text_width(&t);
        draw.text(&t, [center - (tw / 2.0).floor(), l.y - 1.0], 0xFF_3D3C48, false);
        // Слоты.
        let hov = cat_hovered_slot(l, m);
        let quick: Vec<i32> = k.quick.as_ref().map(|q| q.1.clone()).unwrap_or_default();
        for s in 0..=36 {
            let p = cat_slot_pos(s);
            let at = [x + p[0], l.y + p[1]];
            if let Some(st) = cat_slot_item(k, s) {
                draw_stack(draw, &st, at);
            }
            if hov == Some(s) || quick.contains(&s) {
                draw.fill([at[0], at[1], 16.0, 16.0], 0x80_FFFFFF);
            }
        }
        icon_button(draw, [x + 36.0 + 131.0, l.y + 59.0], I_CONFIRM, m, false);
        // Поле имени (`EditBox`, с тенью).
        let at = [x + 47.0, l.y + 28.0];
        draw.text(&k.field.value, at, 0xFF_EEEEEE, true);
        let blink = (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0) / 300) % 2 == 0;
        if k.field.focused && blink {
            let w = draw.text_width(&k.field.value);
            draw.text("_", [at[0] + w, at[1]], 0xFF_EEEEEE, true);
        }
    }
    // `renderForeground`: тикер справа, втрое крупнее.
    if let Some(key) = mod_api::Identifier::parse(TICKER).ok().and_then(|i| host.item_key(&i)) {
        draw.item(key, [x + CATEGORY[2] + 12.0, l.y + l.h - 39.0], 48.0);
    }
    if !editing {
        cat_action(host, Some(draw), k, l, m, -1, false);
        return;
    }
    // Предмет на курсоре.
    if let Some(c) = &k.carried {
        draw_stack(draw, c, [m[0] - 8.0, m[1] - 8.0]);
        return;
    }
    let hov = cat_hovered_slot(l, m);
    if hov == Some(0) && k.proxy.is_none() {
        let lines = vec![
            styled(tr(host, "create.gui.stock_ticker.category_filter"), Some(HEADER_RGB), false),
            styled(tr(host, "create.gui.stock_ticker.category_filter_tip"), Some("gray"), false),
            styled(tr(host, "create.gui.stock_ticker.category_filter_tip_1"), Some("gray"), false),
        ];
        let _ = draw.gui_tooltip(&lines, m);
    } else if let Some(s) = hov
        && let Some(st) = cat_slot_item(k, s)
    {
        let mut lines = item_tooltip(host, &st);
        if s == 0 && !lines.is_empty() {
            lines[0] = styled(tr(host, "create.gui.stock_ticker.category_filter"), Some(HEADER_RGB), false);
        }
        let _ = draw.gui_tooltip(&lines, m);
    }
    if inside([x + 47.0, l.y + 28.0], m, 124.0, 10.0) && !k.field.focused {
        let lines = vec![
            styled(tr(host, "create.gui.stock_ticker.category_name"), Some(HEADER_RGB), false),
            styled(tr(host, "create.gui.schedule.lmb_edit"), Some("dark_gray"), true),
        ];
        let _ = draw.gui_tooltip(&lines, m);
    }
}

fn draw_stack(draw: &mut dyn DrawContext, s: &ItemStack, at: [f32; 2]) {
    if s.count() != 1 {
        draw.gui_draw_item_with(s, at, Some(&s.count().to_string()));
    } else {
        draw.item_stack(s, at, 16.0);
    }
}

enum CatAction {
    Edit(usize),
    Delete(usize),
    Up(usize),
    Down(usize),
    New,
}

/// `StockKeeperCategoryScreen.action`: подсказка (`draw`) или действие (`click == 0`).
fn cat_action(host: &dyn ClientHost, draw: Option<&mut dyn DrawContext>, k: &Cat, l: &CatLayout, m: [f32; 2], click: i32, shift: bool) -> Option<CatAction> {
    if m[0] < l.x || m[0] >= l.x + l.w || m[1] < l.y + 15.0 || m[1] >= l.y + 99.0 {
        return None;
    }
    if k.editing.is_some() {
        return None;
    }
    let (mx, my) = (m[0].floor(), m[1].floor());
    let mut x = mx - l.x - 20.0;
    let mut y = my - l.y - 24.0;
    if !(0.0..196.0).contains(&x) || !(0.0..143.0).contains(&y) {
        return None;
    }
    y += k.scroll.get(0.0);
    let tip = |draw: Option<&mut dyn DrawContext>, lines: Vec<Text>| {
        if let Some(d) = draw {
            let _ = d.gui_tooltip(&lines, m);
        }
    };
    let click_to_edit = styled(tr(host, "create.gui.schedule.lmb_edit"), Some("dark_gray"), true);
    let mut draw = draw;
    for (i, e) in k.schedule.iter().enumerate() {
        if y >= CARD_HEADER {
            y -= CARD_HEADER;
            if y < 0.0 {
                return None;
            }
            continue;
        }
        let field = 140.0;
        if x > 0.0 && x <= field && y > 0.0 && y <= 16.0 {
            let name = match e {
                None => Text::literal(tr(host, "create.gui.stock_ticker.empty_category_name_placeholder")),
                Some(s) => Text::literal(host.hover_name(s)),
            };
            tip(draw.take(), vec![name, click_to_edit]);
            return (click == 0).then_some(CatAction::Edit(i));
        }
        if x > field && x <= field + 16.0 && y > 0.0 && y <= 16.0 {
            tip(draw.take(), vec![Text::literal(tr(host, "create.gui.stock_ticker.delete_category"))]);
            return (click == 0).then_some(CatAction::Delete(i));
        }
        if x > 158.0 && x < 170.0 {
            if y > 2.0 && y <= 10.0 && i > 0 {
                tip(draw.take(), vec![Text::literal(tr(host, "create.gui.schedule.move_up")), styled(tr(host, "create.gui.stock_ticker.shift_moves_top"), Some("dark_gray"), true)]);
                return (click == 0).then_some(CatAction::Up(i));
            }
            if y > 10.0 && y <= 22.0 && i + 1 < k.schedule.len() {
                tip(draw.take(), vec![Text::literal(tr(host, "create.gui.schedule.move_down")), styled(tr(host, "create.gui.stock_ticker.shift_moves_bottom"), Some("dark_gray"), true)]);
                return (click == 0).then_some(CatAction::Down(i));
            }
        }
        x -= 18.0;
        y -= 28.0;
        if x < 0.0 || y < 0.0 || x > 160.0 {
            return None;
        }
    }
    let _ = shift;
    if x > 0.0 && x <= 16.0 && y > 0.0 && y <= 16.0 {
        tip(draw.take(), vec![Text::literal(tr(host, "create.gui.stock_ticker.new_category"))]);
        return (click == 0).then_some(CatAction::New);
    }
    None
}

/// `startEditing`.
fn start_editing(host: &dyn ClientHost, k: &mut Cat, index: i32) -> TickerAct {
    k.editing = Some(index);
    let item = if index < 0 { None } else { k.schedule.get(index as usize).cloned().flatten() };
    k.field = Field::new(28);
    k.field.value = match &item {
        None => tr(host, "create.gui.stock_ticker.new_category"),
        Some(s) => host.hover_name(s),
    };
    k.proxy = item.clone();
    let mut a = act(A_GHOST, k.pos);
    a.items = vec![crate::filters::encode(host, item.as_ref())];
    a
}

/// `stopEditing`.
fn stop_editing(host: &dyn ClientHost, k: &mut Cat) -> TickerAct {
    let index = k.editing.take().unwrap_or(-1);
    let st = k.proxy.take();
    match st {
        None => {
            if index >= 0 && (index as usize) < k.schedule.len() {
                k.schedule.remove(index as usize);
            }
        }
        Some(mut s) => {
            let v = k.field.value.clone();
            if v.trim().is_empty() {
                crate::package::set_component(&mut s, "minecraft:custom_name", None);
            } else {
                let mut c = Compound::new();
                c.insert("text".into(), Tag::String(v.as_str().into()));
                crate::package::set_component(&mut s, "minecraft:custom_name", Some(Tag::Compound(c)));
            }
            if index < 0 {
                k.schedule.push(Some(s));
            } else if (index as usize) < k.schedule.len() {
                k.schedule[index as usize] = Some(s);
            }
        }
    }
    k.field.focused = false;
    let mut a = act(A_GHOST, k.pos);
    a.items = vec![Vec::new()];
    let _ = host;
    a
}

fn cat_tick(host: &mut dyn ClientHost) {
    // `containerTick`: «Новая категория» — по имени фильтра в слоте.
    let new_name = tr(&*host, "create.gui.stock_ticker.new_category");
    let rename = client(|c| {
        let k = c.cat.as_ref()?;
        k.editing?;
        if k.field.value != new_name {
            return None;
        }
        let p = k.proxy.as_ref()?;
        Some(p.clone())
    });
    if let Some(p) = rename
        && crate::filters::comp_of(&*host, &p, "minecraft:custom_name").is_some()
    {
        let n = host.hover_name(&p);
        client(|c| {
            if let Some(k) = c.cat.as_mut() {
                k.field.value = n;
            }
        });
    }
}

fn cat_removed(host: &dyn ClientHost) {
    // `removed`: категории — серверу.
    let Some(k) = client(|c| c.cat.take()) else { return };
    let mut a = act(A_CAT_EDIT, k.pos);
    a.items = k.schedule.iter().map(|s| crate::filters::encode(host, s.as_ref())).collect();
    push_act(a);
    push_act(act(A_CAT_CLOSE, k.pos));
}

fn cat_mouse(host: &dyn ClientHost, button: i32, released: bool, m: [f32; 2]) -> bool {
    let size = client(|c| c.size);
    let l = cat_layout(size);
    let shift = shift(host);
    let now = host.millis();
    let Some(k) = client(|c| c.cat.take()) else { return true };
    let mut k = k;
    let mut out: Vec<TickerAct> = Vec::new();
    let mut sounds: Vec<(&'static str, f32, f32)> = Vec::new();
    let mut close = false;
    'done: {
        if released {
            if k.editing.is_none() {
                break 'done;
            }
            let quick = k.quick.take();
            let dbl = std::mem::replace(&mut k.doubleclick, false);
            let hov = cat_hovered_slot(&l, m);
            let qb = |t: i32| match t {
                0 => 0,
                1 => 1,
                _ => 2,
            };
            if let Some((ty, qs)) = quick
                && qb(ty) == button
            {
                if qs.len() > 1 {
                    let mut a = act(A_DRAG, k.pos);
                    a.a = ty;
                    a.ints = qs;
                    out.push(a);
                    break 'done;
                }
                let target = hov.unwrap_or(if cat_outside(&l, m) { SLOT_OUTSIDE } else { -1 });
                if target == -1 {
                    break 'done;
                }
                let ty = if button == 2 { CLICK_CLONE } else if target != SLOT_OUTSIDE && shift { CLICK_QUICK_MOVE } else { CLICK_PICKUP };
                out.push(click_act(k.pos, target, button.min(1), ty));
                break 'done;
            }
            if dbl && button == 0 && let Some(s) = hov {
                out.push(click_act(k.pos, s, 0, CLICK_PICKUP_ALL));
            }
            break 'done;
        }
        if k.editing.is_some() {
            // `editorConfirm`.
            if button == 0 && inside([l.x + 167.0, l.y + 59.0], m, 18.0, 18.0) {
                out.push(stop_editing(host, &mut k));
                sounds.push(("minecraft:ui.button.click", 0.25, 1.0));
                break 'done;
            }
            let over_field = inside([l.x + 47.0, l.y + 28.0], m, 124.0, 10.0);
            k.field.focused = over_field && button == 0;
            if over_field {
                break 'done;
            }
            let hov = cat_hovered_slot(&l, m);
            let target = hov.unwrap_or(if cat_outside(&l, m) { SLOT_OUTSIDE } else { -1 });
            k.doubleclick = k.last_click.is_some_and(|(s, t, b)| s == target && now.saturating_sub(t) < 250 && b == button);
            k.last_click = Some((target, now, button));
            if target == -1 {
                break 'done;
            }
            if k.carried.is_none() {
                if target == SLOT_OUTSIDE {
                    break 'done;
                }
                let ty = if button == 2 { CLICK_CLONE } else if shift { CLICK_QUICK_MOVE } else { CLICK_PICKUP };
                if button <= 2 {
                    out.push(click_act(k.pos, target, button, ty));
                }
            } else {
                k.quick = Some((button.min(2), Vec::new()));
            }
            break 'done;
        }
        // Обычный вид: кнопка «готово», карточки.
        if button == 0 && inside([l.x + CATEGORY[2] - 25.0, l.y + l.h - 25.0], m, 18.0, 18.0) {
            sounds.push(("minecraft:ui.button.click", 0.25, 1.0));
            close = true;
            break 'done;
        }
        match cat_action(host, None, &k, &l, m, button, shift) {
            Some(CatAction::Edit(i)) => out.push(start_editing(host, &mut k, i as i32)),
            Some(CatAction::Delete(i)) => {
                if let Some(Some(s)) = k.schedule.get(i) {
                    let mut a = act(A_REFUND, k.pos);
                    a.items = vec![crate::filters::encode(host, Some(s))];
                    out.push(a);
                }
                k.schedule.remove(i);
            }
            Some(CatAction::Up(i)) => {
                let e = k.schedule.remove(i);
                k.schedule.insert(if shift { 0 } else { i - 1 }, e);
            }
            Some(CatAction::Down(i)) => {
                let e = k.schedule.remove(i);
                let to = if shift { k.schedule.len() } else { i + 1 };
                k.schedule.insert(to, e);
            }
            Some(CatAction::New) => {
                sounds.push(("minecraft:ui.button.click", 0.25, 1.0));
                out.push(start_editing(host, &mut k, -1));
            }
            None => break 'done,
        }
        sounds.push(("minecraft:ui.button.click", 0.25, 1.0));
    }
    client(|c| {
        if c.cat.is_none() {
            c.cat = Some(k);
        }
        c.outbox.extend(out);
        c.sounds.extend(sounds);
        if close {
            c.close = true;
        }
    });
    true
}

fn click_act(pos: IVec3, slot: i32, button: i32, ty: i32) -> TickerAct {
    let mut a = act(A_CLICK, pos);
    a.a = slot;
    a.b = button;
    a.ints = vec![ty];
    a
}

/// За пределами окна правки (`hasClickedOutside`).
fn cat_outside(l: &CatLayout, m: [f32; 2]) -> bool {
    m[0] < l.x || m[1] < l.y - 5.0 || m[0] >= l.x + l.w || m[1] >= l.y + 88.0 + INV_H
}

fn cat_dragged(m: [f32; 2]) {
    let size = client(|c| c.size);
    let l = cat_layout(size);
    client(|c| {
        let Some(k) = c.cat.as_mut() else { return };
        let Some(carried) = k.carried.clone() else { return };
        let Some(slot) = cat_hovered_slot(&l, m) else { return };
        let item = cat_slot_item(k, slot);
        let Some((ty, qs)) = k.quick.as_mut() else { return };
        if qs.contains(&slot) {
            return;
        }
        let fits = item.as_ref().is_none_or(|s| same_stack(s, &carried));
        if fits && (carried.count() as usize > qs.len() || *ty == 2) {
            qs.push(slot);
        }
    });
}

fn cat_scroll(dy: f64) -> bool {
    client(|c| {
        let Some(k) = c.cat.as_mut() else { return true };
        if k.editing.is_some() {
            return true;
        }
        let mut t = k.scroll.target;
        let mut max = 40.0 - (3.0 + CATEGORY[3] * SLICES as f32);
        max += k.schedule.len() as f32 * CARD_HEADER + 24.0;
        if max > 0.0 {
            t -= dy as f32 * 12.0;
            t = t.clamp(0.0, max);
            k.scroll.chase(t.trunc(), 0.7);
        } else {
            k.scroll.chase(0.0, 0.7);
        }
        true
    })
}

fn cat_key(host: &dyn ClientHost, key: &str, modifiers: u32) -> bool {
    let ctrl = ctrl(host);
    let size = client(|c| c.size);
    let l = cat_layout(size);
    let mut out = Vec::new();
    let r = client(|c| {
        let Some(k) = c.cat.as_mut() else { return false };
        if k.editing.is_none() {
            if key == "key.keyboard.e" {
                c.close = true;
                return true;
            }
            return false;
        }
        let enter = key == "key.keyboard.enter" || key == "key.keyboard.keypad.enter";
        let esc = key == "key.keyboard.escape";
        let hit_e = !k.field.focused && key == "key.keyboard.e";
        if (enter && k.field.focused) || esc || hit_e {
            out.push(stop_editing(host, k));
            c.sounds.push(("minecraft:ui.button.click", 0.25, 1.0));
            return true;
        }
        if k.field.key(key, ctrl) {
            return true;
        }
        if k.field.focused {
            return true;
        }
        // Цифры, F и Q над слотом.
        let Some(slot) = cat_hovered_slot(&l, c.mouse) else { return true };
        if k.carried.is_some() {
            return true;
        }
        if let Some(n) = key.strip_prefix("key.keyboard.").and_then(|d| d.parse::<i32>().ok())
            && (1..=9).contains(&n)
        {
            out.push(click_act(k.pos, slot, n - 1, CLICK_SWAP));
        } else if key == "key.keyboard.f" {
            out.push(click_act(k.pos, slot, 40, CLICK_SWAP));
        } else if key == "key.keyboard.q" {
            out.push(click_act(k.pos, slot, (modifiers & 2 != 0) as i32, CLICK_THROW));
        }
        true
    });
    client(|c| c.outbox.extend(out));
    r
}

fn cat_char(ch: char) -> bool {
    client(|c| c.cat.as_mut().is_some_and(|k| k.editing.is_some() && k.field.type_char(ch)))
}

// ───────────────────────── хуки экрана ─────────────────────────

pub(crate) fn mouse_pressed(host: &dyn ClientHost, button: i32, m: [f32; 2]) -> bool {
    if ours_req(host) {
        return req_mouse(host, button, m);
    }
    if ours_cat(host) {
        return cat_mouse(host, button, false, m);
    }
    false
}

pub(crate) fn mouse_released(host: &dyn ClientHost, button: i32, m: [f32; 2]) -> bool {
    if ours_req(host) {
        client(|c| {
            if let Some(r) = c.req.as_mut()
                && button == 0
            {
                r.scroll_handle = false;
            }
        });
        return true;
    }
    if ours_cat(host) {
        return cat_mouse(host, button, true, m);
    }
    false
}

pub(crate) fn mouse_dragged(host: &dyn ClientHost, m: [f32; 2]) {
    if ours_req(host) {
        req_dragged(m);
    } else if ours_cat(host) {
        cat_dragged(m);
    }
}

pub(crate) fn scroll(host: &dyn ClientHost, dy: f64, m: [f32; 2]) -> bool {
    if ours_req(host) {
        return req_scroll(host, dy, m);
    }
    if ours_cat(host) {
        return cat_scroll(dy);
    }
    false
}

pub(crate) fn key(host: &dyn ClientHost, key: &str, modifiers: u32) -> bool {
    if ours_req(host) {
        return req_key(host, key);
    }
    if ours_cat(host) {
        return cat_key(host, key, modifiers);
    }
    false
}

pub(crate) fn char_typed(host: &dyn ClientHost, ch: char) -> bool {
    if ours_req(host) {
        return req_char(ch);
    }
    if ours_cat(host) {
        return cat_char(ch);
    }
    false
}
