//! Create 6.0.10 (MIT): ClipboardValueSettingsHandler and ClipboardBlock.canSurvive.
//! Create 6.0.10 (MIT): ClipboardContent, ClipboardEntry, ClipboardBlockItem, ClipboardBlock,
//! ClipboardBlockEntity, ClipboardEditPacket, ClipboardOverrides. Pure-text checklists.
use super::*;
use mod_api::{BlockEntityPart, BlockPart};
use mod_api::{BlockUpdateFlags, Compound, InteractionResult, ItemStack, LivingRef, Tag};
pub const ID: &str = "create:clipboard";
pub const CONTENT: &str = "create:clipboard_content";
const KEY: &str = "PbClipboard";
#[derive(Default, Clone, Debug, PartialEq)]
pub struct Entry {
    pub checked: bool,
    pub text: String,
    // Only the server-owned component/BE can supply these; never accepted on
    // the client edit wire. ClipboardEntry.copy retains styled text but not icons.
    pub(crate) rich: Option<Tag>,
    pub(crate) icon: Option<Compound>,
    /// `itemAmount` (список материалов чертежа).
    pub(crate) amount: i32,
}
#[derive(Default, Clone, Debug, PartialEq)]
pub struct Book {
    pub pages: Vec<Vec<Entry>>,
    pub index: usize,
    pub readonly: bool,
}
pub fn read(t: Option<&Tag>) -> Book {
    let Some(t) = t else { return Book::default() };
    let mut b = Book {
        readonly: matches!(t.get("read_only"),Some(Tag::Byte(n)) if *n!=0),
        ..Book::default()
    };
    if let Some(Tag::List(pages)) = t.get("pages") {
        for p in pages.iter().take(51) {
            if let Tag::List(entries) = p {
                b.pages.push(
                    entries
                        .iter()
                        .take(16)
                        .map(|e| Entry {
                            checked: matches!(e.get("checked"),Some(Tag::Byte(n)) if *n!=0),
                            text: e.get("text").map(filters::plain_text).unwrap_or_default(),
                            rich: e
                                .get("text")
                                .filter(|v| !matches!(v, Tag::String(_)))
                                .cloned(),
                            icon: match e.get("icon") {
                                Some(Tag::Compound(c)) if c.get(&"id".into()).is_some() => {
                                    Some(c.clone())
                                }
                                _ => None,
                            },
                            amount: match e.get("item_amount") {
                                Some(Tag::Int(n)) => *n,
                                _ => 0,
                            },
                        })
                        .collect(),
                )
            }
        }
    }
    if let Some(Tag::Int(i)) = t.get("previously_opened_page") {
        b.index = (*i).max(0) as usize;
    }
    b.index = b.index.min(b.pages.len().saturating_sub(1));
    b
}
pub(crate) fn write(b: &Book, old: Option<&Tag>, editing: bool) -> Option<Tag> {
    if !editing && b.pages.is_empty() {
        return None;
    }
    let mut c = match old {
        Some(Tag::Compound(c)) => c.clone(),
        _ => Compound::new(),
    };
    c.insert(
        "type".into(),
        Tag::String(if editing { "editing" } else { "written" }.into()),
    );
    c.insert("previously_opened_page".into(), Tag::Int(b.index as i32));
    c.insert("read_only".into(), Tag::Byte(i8::from(b.readonly)));
    let mut originals: std::collections::HashMap<String, std::collections::VecDeque<Compound>> =
        Default::default();
    if let Some(Tag::List(pages)) = old.and_then(|v| v.get("pages")) {
        for page in pages {
            if let Tag::List(entries) = page {
                for entry in entries {
                    if let (Tag::Compound(c), Some(t)) = (entry, entry.get("text")) {
                        originals
                            .entry(filters::plain_text(t))
                            .or_default()
                            .push_back(c.clone());
                    }
                }
            }
        }
    }
    let pages: Vec<_> = b
        .pages
        .iter()
        .map(|page| {
            let rows: Vec<_> = page
                .iter()
                .map(|r| {
                    let mut e = originals
                        .get_mut(&r.text)
                        .and_then(|v| v.pop_front())
                        .unwrap_or_default();
                    e.insert("checked".into(), Tag::Byte(i8::from(r.checked)));
                    e.entry("text".into()).or_insert_with(|| {
                        r.rich
                            .clone()
                            .filter(|t| filters::plain_text(t) == r.text)
                            .unwrap_or_else(|| Tag::String(r.text.as_str().into()))
                    });

                    e.entry("item_amount".into()).or_insert(Tag::Int(0));
                    e.entry("icon".into())
                        .or_insert_with(|| Tag::Compound(Compound::new()));
                    Tag::Compound(e)
                })
                .collect();
            Tag::List(rows.into())
        })
        .collect();
    c.insert("pages".into(), Tag::List(pages.into()));
    Some(Tag::Compound(c))
}
// Prefix fields by byte length. Never accept arbitrary SNBT or clickable text from clients.
pub fn wire(b: &Book) -> String {
    let mut s = format!("{};{};", b.index, b.pages.len());
    for page in &b.pages {
        s.push_str(&format!("{};", page.len()));
        for e in page {
            s.push_str(&format!("{};{};", u8::from(e.checked), e.text.len()));
            s.push_str(&e.text)
        }
    }
    s
}
fn parse(mut s: &str) -> Option<Book> {
    if s.len() > 64000 {
        return None;
    }
    fn num(s: &mut &str) -> Option<usize> {
        let (v, rest) = s.split_once(';')?;
        if v.len() > 6 {
            return None;
        }
        *s = rest;
        v.parse().ok()
    }
    let index = num(&mut s)?;
    let np = num(&mut s)?;
    if np > 51 || index > np.saturating_sub(1) {
        return None;
    }
    let mut pages = vec![];
    for _ in 0..np {
        let n = num(&mut s)?;
        if n > 16 {
            return None;
        }
        let mut page = vec![];
        for _ in 0..n {
            let on = num(&mut s)?;
            let len = num(&mut s)?;
            if on > 1 || len > 4096 {
                return None;
            }
            let txt = s.get(..len)?;
            if txt.chars().any(|c| c.is_control() && c != '\n') {
                return None;
            }
            page.push(Entry {
                checked: on != 0,
                text: txt.into(),
                ..Entry::default()
            });
            s = &s[len..];
        }
        pages.push(page);
    }
    s.is_empty().then_some(Book {
        pages,
        index,
        readonly: false,
    })
}
const BOARD: &str = "PbClipboardBoard";
const REV: &str = "PbClipboardRevision";
const EDITOR: &str = "PbClipboardLastEdit";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Stamp {
    pub board: i64,
    pub revision: i64,
    pub editor: Option<u128>,
}

fn tag_stamp(nbt: &Compound) -> Stamp {
    let long = |k: &str| match nbt.get(&k.into()) {
        Some(Tag::Long(n)) => *n,
        _ => 0,
    };
    Stamp {
        board: long(BOARD),
        revision: long(REV),
        editor: stocklink::uuid_from(nbt.get(&EDITOR.into())),
    }
}

fn content(nbt: &Compound) -> Option<&Tag> {
    nbt.get(&KEY.into())
        .filter(|v| matches!(v, Tag::Compound(_)))
}

pub fn blocktag(host: &dyn Host, l: LevelRef, pos: [i32; 3]) -> Option<Tag> {
    content(&host.block_entity(l, pos)?.data(host)?).cloned()
}

pub(crate) fn visible_board(
    host: &dyn Host,
    level: LevelRef,
    pos: [i32; 3],
) -> Option<(mod_api::BlockEntityRef, Stamp, Book)> {
    let handle = host.block_entity(level, pos)?;
    let nbt = handle.data(host)?;
    Some((handle, tag_stamp(&nbt), read(content(&nbt))))
}

fn board_reach(eye: [f64; 3], pos: [i32; 3], reach: f64, extra: f64) -> bool {
    let d2 = eye
        .into_iter()
        .zip(pos)
        .map(|(v, p)| {
            let low = f64::from(p);
            (v - v.clamp(low, low + 1.)).powi(2)
        })
        .sum::<f64>();
    d2 < (reach + extra).powi(2)
}

pub(crate) fn reaches(h: &dyn Host, p: PlayerRef, pos: [i32; 3], extra: f64) -> bool {
    let reach = LivingRef::new(p.entity())
        .attribute_value(h, "minecraft:block_interaction_range")
        .unwrap_or(4.5);
    p.entity()
        .eye_position(h)
        .is_some_and(|eye| board_reach(eye, pos, reach, extra))
}

fn setbe(h: &mut dyn ServerHost, l: LevelRef, pos: [i32; 3], v: Option<Tag>, editor: Option<u128>) {
    let Some(be) = h.block_entity(l, pos) else {
        return;
    };
    let Some(old) = be.data(h) else { return };
    let stamp = tag_stamp(&old);
    // Initialize an identity on placement, even when blank. A legacy board
    // receives one on the next genuine write; a replacement is never board 0.
    if stamp.board != 0 && content(&old) == v.as_ref() {
        return;
    }
    let board = if stamp.board == 0 {
        (stocklink::random_uuid() as i64 & i64::MAX).max(1)
    } else {
        stamp.board
    };
    let set = v.is_some();
    let mut c = Compound::new();
    c.insert(KEY.into(), v.unwrap_or(Tag::Byte(0)));
    c.insert(BOARD.into(), Tag::Long(board));
    c.insert(REV.into(), Tag::Long(stamp.revision.saturating_add(1)));
    c.insert(
        EDITOR.into(),
        editor.map(stocklink::uuid_tag).unwrap_or(Tag::Byte(0)),
    );
    if be.merge_data(h, c) != Ok(true) {
        return;
    }
    if let Some(s) = l.block_state(h, pos).and_then(|s| h.block_state_string(s)) {
        let name = crate::plotsrv::with_prop(&s, "written", if set { "true" } else { "false" });
        if name != s
            && let Some(state) = h.block_state_id(&name)
        {
            let _ = l.set_block(
                h,
                pos,
                state,
                BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS,
            );
        }
    }
    h.block_entity_sync(pos);
}

fn board_payload<'a>(dimension: &str, stamp: Stamp, id: i64, wire: &'a str) -> Option<&'a str> {
    let (target, contents) = wire.split_once(';')?;
    (target == dimension && stamp.board == id).then_some(contents)
}

pub fn save(h: &mut dyn ServerHost, l: LevelRef, p: PlayerRef, m: &crate::createui::UiMsg) {
    let pos = m.pos().to_array();
    let placed = matches!(m.value, 1 | 2);
    let (old, payload) = if placed {
        if p.is_spectator(h) != Some(false)
            || !reaches(h, p, pos, 20.)
            || !l.is_loaded(h, pos)
            || kinetics::block_of(&transport::state_at(h, l, m.pos())) != ID
        {
            return;
        }
        let Some(nbt) = h.block_entity(l, pos).and_then(|be| be.data(h)) else {
            return;
        };
        let Some(dim) = l.dimension().id(h) else {
            return;
        };
        let Some(payload) = board_payload(&dim, tag_stamp(&nbt), m.body, &m.state) else {
            return;
        };
        (content(&nbt).cloned(), payload)
    } else {
        if m.value != 0 || !(0..9).contains(&m.a) {
            return;
        }
        let Some((_, s)) = p
            .inventory_slots(h)
            .unwrap_or_default()
            .into_iter()
            .find(|(i, s)| *i == m.a as u32 && s.item().id(h) == ID)
        else {
            return;
        };
        (crate::package::own(&s, CONTENT), m.state.as_str())
    };
    let Some(mut book) = parse(payload) else {
        return;
    };
    let before = read(old.as_ref());
    if before.readonly {
        if before.pages.len() != book.pages.len()
            || !before
                .pages
                .iter()
                .zip(&book.pages)
                .all(|(a, b)| a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.text == y.text))
        {
            return;
        }
        book.readonly = true;
    }
    let v = write(&book, old.as_ref(), false);
    if placed {
        setbe(h, l, pos, v, Some(p.uuid()))
    } else if let Some((_, mut s)) = p
        .inventory_slots(h)
        .unwrap_or_default()
        .into_iter()
        .find(|(i, s)| *i == m.a as u32 && s.item().id(h) == ID)
    {
        set_item(&mut s, v);
        let _ = p.set_inventory_slot(h, m.a as u32, Some(s));
    }
}
fn set_item(s: &mut ItemStack, v: Option<Tag>) {
    let model = if matches!(v.as_ref().and_then(|t|t.get("type")),Some(Tag::String(n)) if n.to_string_lossy()=="editing")
    {
        "physblock:clipboard_editing"
    } else {
        "physblock:clipboard_written"
    };
    crate::package::set_component(
        s,
        "minecraft:item_model",
        v.as_ref().map(|_| Tag::String(model.into())),
    );
    crate::package::set_component(s, CONTENT, v);
}
fn edit_item(h: &mut dyn ServerHost, p: PlayerRef, held: &ItemStack) {
    let mut s = held.clone();
    let mut c = match crate::package::own(&s, CONTENT) {
        Some(Tag::Compound(c)) => c,
        _ => match write(&Book::default(), None, true) {
            Some(Tag::Compound(c)) => c,
            _ => return,
        },
    };
    c.insert("type".into(), Tag::String("editing".into()));
    set_item(&mut s, Some(Tag::Compound(c)));
    let group = h.item_cooldown_group(&s);
    let _ = p.set_item_cooldown(h, &group, 10);
    let _ = LivingRef::new(p.entity()).set_hand_item(h, Hand::Main, Some(s));
}
pub fn takes(state: &str, id: &str, shift: bool, main: bool) -> bool {
    kinetics::block_of(state) == ID || (id == ID && !shift && main)
}
pub fn client_click(
    h: &dyn ClientHost,
    c: &mod_api::BlockClick<'_>,
    state: &str,
    id: &str,
    shift: bool,
) -> bool {
    if !takes(state, id, shift, c.hand == Hand::Main) {
        return false;
    }
    if kinetics::block_of(state) == ID {
        if !shift {
            let Some(l) = h.local_player().and_then(|p| p.level(h)) else {
                return true;
            };
            crate::clipboard_ui::open_block(h, l, c.pos);
        }
    } else if let Some(s) = c.stack {
        crate::clipboard_ui::open_item(h, s);
    }
    true
}
fn pick(h: &mut dyn ServerHost, p: PlayerRef, l: LevelRef, pos: [i32; 3]) -> bool {
    let Some(mut s) = crate::sawing::stack_of(h, ID, 1) else {
        return false;
    };
    set_item(&mut s, blocktag(h, l, pos));
    let old = l.block_state(h, pos);
    let _ = l.destroy_block(h, pos, false, None, false);
    if l.block_state(h, pos) == old {
        return false;
    }
    let _ = p.give_stack(h, s);
    true
}
pub fn attack(h: &mut dyn ServerHost, e: &mod_api::LeftClickBlockEvent) -> bool {
    let Some(st) = h.block_state_string(e.state) else {
        return false;
    };
    let b = kinetics::block_of(&st);
    if !copies(&st) {
        return false;
    }
    let Some(p) = h.players().acting_player() else {
        return false;
    };
    let Some(l) = p.level(h) else { return false };
    if let Some(s) = LivingRef::new(p.entity()).hand_item(h, Hand::Main) {
        if interact(h, p, l, e.pos, IVec3::from_array(e.face), &st, &s, true, Hand::Main) {
            return true;
        }
    }
    b == ID && pick(h, p, l, e.pos)
}
pub fn loot(h: &mut dyn ServerHost, e: &mut mod_api::LootDropsEvent<'_>) {
    let Some((pos, state)) = e.context.block else {
        return;
    };
    if h.block_state_string(state)
        .is_none_or(|s| kinetics::block_of(&s) != ID)
    {
        return;
    }
    let Some(l) = level_of(h, e.context.dimension) else {
        return;
    };
    let v = blocktag(h, l, pos);
    for s in e.drops.iter_mut() {
        if s.item().id(h) == ID {
            set_item(s, v.clone())
        }
    }
}
struct Item;
#[mod_api::horizon_part]
impl mod_api::ItemPart for Item {
    fn use_item(
        &self,
        h: HostSide,
        e: &mut mod_api::UseItemEvent<'_>,
    ) -> Option<InteractionResult> {
        if e.hand != Hand::Main {
            return None;
        }
        match h {
            HostSide::Client(h) => crate::clipboard_ui::open_item(h, e.stack),
            HostSide::Server(h) => {
                let p = h.player(e.player)?;
                edit_item(h, p, e.stack);
            }
        }
        Some(InteractionResult::Success)
    }
    fn use_on(&self, h: HostSide, e: &mut mod_api::UseOnEvent<'_>) -> Option<InteractionResult> {
        if e.hand != Hand::Main {
            return None;
        }
        match h {
            HostSide::Client(h) => {
                let p = h.local_player()?;
                if p.entity().is_shift_key_down(h) == Some(true) {
                    return None;
                }
                crate::clipboard_ui::open_item(h, e.stack)
            }
            HostSide::Server(h) => {
                let p = h.player(e.player)?;
                if p.entity().is_shift_key_down(h) == Some(true) {
                    return None;
                }
                edit_item(h, p, e.stack);
            }
        }
        Some(InteractionResult::Success)
    }
    fn on_block_placed_by(
        &self,
        h: &mut dyn ServerHost,
        e: &mut mod_api::OnBlockPlacedByEvent<'_>,
    ) {
        let dim = h.dimension().to_owned();
        if let Some(l) = level_of(h, &dim) {
            setbe(h, l, e.pos, crate::package::own(e.stack, CONTENT), None);
        }
    }
}
struct Part;
fn click(h: &mut dyn ServerHost, c: &mod_api::BlockClick<'_>) -> Option<InteractionResult> {
    let p = h.player(c.player)?;
    if p.entity().is_shift_key_down(h) == Some(true) {
        let l = p.level(h)?;
        pick(h, p, l, c.pos);
    }
    Some(InteractionResult::Success)
}
#[mod_api::horizon_part]
impl BlockPart for Part {
    fn update_shape(
        &self,
        l: &mut dyn mod_api::LevelTicksHost,
        e: &mut mod_api::UpdateShapeEvent,
    ) -> Option<BlockState> {
        let st = l.state_string(e.state)?;
        let connected = match kinetics::prop(&st, "face")? {
            "floor" => IVec3::Y,
            "ceiling" => IVec3::NEG_Y,
            _ => plotsrv::direction_named(kinetics::prop(&st, "facing")?)?,
        };
        if create::direction_vec(e.direction) == -connected
            && l.state_string(e.neighbour)
                .is_some_and(|s| machines::replaceable(&s))
        {
            l.block_state_id("minecraft:air")
        } else {
            None
        }
    }

    fn state_for_placement(
        &self,
        l: &dyn mod_api::LevelHost,
        e: &mut mod_api::StateForPlacementEvent<'_>,
    ) -> Option<Option<BlockState>> {
        let c = e.context;
        let pos = IVec3::new(c.pos.x, c.pos.y, c.pos.z);
        let face = create::direction_vec(c.face);
        let Some(attach) = packager::nearest_looking(c.yaw, c.pitch, face, c.replace_clicked)
            .into_iter()
            .find(|v| {
                l.block_state((pos + *v).to_array())
                    .and_then(|b| l.state_string(b))
                    .is_some_and(|s| !machines::replaceable(&s))
            })
        else {
            return Some(None);
        };
        let face = -attach;
        let f = if face.y != 0 {
            -packager::ordered_by_nearest(c.yaw, 0.)[0]
        } else {
            face
        };
        let face_name = match face.y {
            1 => "floor",
            -1 => "ceiling",
            _ => "wall",
        };
        Some(l.block_state_id(&format!(
            "{ID}[face={face_name},facing={},waterlogged={},written=false]",
            plotsrv::direction_name(f),
            fluids::placed_in_water(l, pos)
        )))
    }
    fn use_without_item(
        &self,
        h: &mut dyn ServerHost,
        e: &mut mod_api::UseWithoutItemEvent<'_>,
    ) -> Option<InteractionResult> {
        click(h, e.click)
    }
    fn use_item_on(
        &self,
        h: &mut dyn ServerHost,
        e: &mut mod_api::UseItemOnEvent<'_>,
    ) -> Option<InteractionResult> {
        click(h, e.click)
    }
}
#[mod_api::horizon_part]
impl BlockEntityPart for Part {
    fn block_entity_update_tag(
        &self,
        e: &mut mod_api::BlockEntityUpdateTagEvent<'_>,
    ) -> Option<Compound> {
        let mut c = Compound::new();
        for key in [KEY, BOARD, REV, EDITOR] {
            if let Some(v) = e.entity.nbt.get(&key.into()) {
                c.insert(key.into(), v.clone());
            }
        }
        Some(c)
    }
}
pub fn register(r: &mut dyn Registrar) {
    let ty = r.block_entity_type(ID).blocks(&[ID]).build();
    let _ = r.block_entity_part(&ty, Part);
    let k = r.item_key(ID);
    r.item_part(k, Item);
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn block_range_uses_distance_to_block_bounds_with_player_reach_plus_padding() {
        assert!(board_reach([14.49, 0.5, 0.5], [0, 0, 0], 3.5, 10.));
        assert!(!board_reach([14.5, 0.5, 0.5], [0, 0, 0], 3.5, 10.));
        assert!(board_reach([0.5, 20., 0.5], [0, 0, 0], 4.5, 20.));
    }

    #[test]
    fn writes_bind_to_original_dimension_and_board_even_when_same_block_type_replaced() {
        let data = "minecraft:overworld;0;0;";
        let stamp = Stamp {
            board: 77,
            revision: 6,
            editor: Some(5),
        };
        assert_eq!(
            board_payload("minecraft:overworld", stamp, 77, data),
            Some("0;0;")
        );
        assert_eq!(board_payload("minecraft:the_nether", stamp, 77, data), None);
        assert_eq!(
            board_payload(
                "minecraft:overworld",
                Stamp { board: 78, ..stamp },
                77,
                data
            ),
            None
        );
        assert_eq!(board_payload("minecraft:overworld", stamp, 0, data), None);
        assert_eq!(
            board_payload("minecraft:overworld", Stamp::default(), 0, data),
            Some("0;0;")
        );
        assert_eq!(
            board_payload("minecraft:overworld", stamp, 77, "0;0;"),
            None
        );
    }
    #[test]
    fn literal_checklists_roundtrip() {
        let b = Book {
            index: 1,
            pages: vec![
                vec![Entry {
                    text: "закупить;\n🍊".into(),
                    checked: true,
                    ..Entry::default()
                }],
                vec![Entry {
                    text: "# Киев".into(),
                    checked: false,
                    ..Entry::default()
                }],
            ],
            readonly: false,
        };
        assert_eq!(parse(&wire(&b)), Some(b.clone()));
        assert_eq!(read(write(&b, None, false).as_ref()), b);
    }
    #[test]
    fn chalk_mark_keeps_authoritative_text_icon_amount_and_selection() {
        let rich = Tag::Compound(
            [
                ("text".into(), Tag::String("Buy ".into())),
                (
                    "extra".into(),
                    Tag::List(
                        vec![Tag::Compound(
                            [
                                ("text".into(), Tag::String("🍎".into())),
                                ("color".into(), Tag::String("red".into())),
                            ]
                            .into_iter()
                            .collect(),
                        )]
                        .into(),
                    ),
                ),
            ]
            .into_iter()
            .collect(),
        );
        let icon: Compound = [
            ("id".into(), Tag::String("minecraft:apple".into())),
            ("count".into(), Tag::Int(1)),
            (
                "components".into(),
                Tag::Compound(
                    [(
                        "minecraft:custom_name".into(),
                        Tag::String("Test apple".into()),
                    )]
                    .into_iter()
                    .collect(),
                ),
            ),
        ]
        .into_iter()
        .collect();
        let row = Tag::Compound(
            [
                ("checked".into(), Tag::Byte(0)),
                ("text".into(), rich.clone()),
                ("icon".into(), Tag::Compound(icon.clone())),
                ("item_amount".into(), Tag::Int(40)),
            ]
            .into_iter()
            .collect(),
        );
        let old = Tag::Compound(
            [(
                "pages".into(),
                Tag::List(vec![Tag::List(vec![row].into())].into()),
            )]
            .into_iter()
            .collect(),
        );
        let book = read(Some(&old));
        assert_eq!(book.pages[0][0].text, "Buy 🍎");
        assert_eq!(book.pages[0][0].icon.as_ref(), Some(&icon));
        // Client wire still transports nothing but checklist text/checkmarks.
        let mut back = parse(&wire(&book)).unwrap();
        assert!(back.pages[0][0].rich.is_none() && back.pages[0][0].icon.is_none());
        back.pages[0][0].checked = true;
        let get_row = |t: Tag| {
            let Some(Tag::List(pages)) = t.get("pages") else {
                panic!()
            };
            let Tag::List(rows) = &pages[0] else { panic!() };
            rows[0].clone()
        };
        let stayed = get_row(write(&back, Some(&old), false).unwrap());
        assert_eq!(stayed.get("icon"), Some(&Tag::Compound(icon)));
        assert_eq!(stayed.get("item_amount"), Some(&Tag::Int(40)));
        assert_eq!(stayed.get("text"), Some(&rich));
        assert_eq!(stayed.get("checked"), Some(&Tag::Byte(1)));
        // Copying the wall clipboard into another is deliberately different:
        // new ClipboardEntry(checked, text) copies rich text, not the icon/amount.
        let mut copied = Book::default();
        merge_pages(&mut copied, &book);
        let new = get_row(write(&copied, None, false).unwrap());
        assert_eq!(new.get("text"), Some(&rich));
        assert_eq!(new.get("icon"), Some(&Tag::Compound(Compound::new())));
        assert_eq!(new.get("item_amount"), Some(&Tag::Int(0)));
    }
    #[test]
    fn reject_bad_input() {
        for s in [
            "0;52;",
            "0;1;1;0;9;ш",
            "0;1;1;0;1;ш",
            "0;0;extra",
            "0;1;1;1;1;\0",
        ] {
            assert!(parse(s).is_none(), "{s}")
        }
    }
}

// ClipboardValueSettingsHandler.rightClickToCopy/leftClickToPaste
fn merge_pages(to: &mut Book, from: &Book) {
    let old: std::collections::HashSet<_> =
        to.pages.iter().flatten().map(|r| r.text.clone()).collect();
    for r in from
        .pages
        .iter()
        .flatten()
        .filter(|r| !old.contains(&r.text))
    {
        let i = to
            .pages
            .iter()
            .position(|p| p.len() < 12)
            .unwrap_or(to.pages.len());
        if i >= 51 {
            break;
        }
        if i == to.pages.len() {
            to.pages.push(Vec::new())
        }
        // Upstream copies new ClipboardEntry(checked, text), not the stock-list
        // icon or itemAmount. Existing destination rows retain their metadata.
        to.pages[i].push(Entry {
            checked: r.checked,
            text: r.text.clone(),
            rich: r.rich.clone(),
            icon: None,
            amount: 0,
        });
    }
}
/// Блоки, с которых буфер копирует (`ClipboardValueSettingsHandler.interact`: `anyValid`).
pub(crate) fn copies(state: &str) -> bool {
    kinetics::block_of(state) == ID || crate::valuesettings::of(state).is_some()
}

/// `ClipboardValueSettingsHandler.clientTick`: что можно сделать с блоком под прицелом.
pub(crate) fn tip(h: &dyn ClientHost, p: PlayerRef, pos: IVec3, state: &str, side: IVec3, body: bool) -> Option<Vec<(String, u32)>> {
    let key = |k: &str| h.mapping(k).ok().flatten().map(|m| h.text_string(&m.label).unwrap_or_else(|_| m.label.plain())).unwrap_or_default();
    let tr = |k: &str, arg: &str| h.translate(&format!("create.clipboard.{k}")).unwrap_or_else(|| k.to_owned()).replace("%1$s", arg).replace("%s", arg);
    let title = (tr("actions", ""), 0xFB_DC7D);
    if kinetics::block_of(state) == ID {
        return Some(vec![title, (tr("copy_other_clipboard", &key("key.use")), 0xFF_FFFF)]);
    }
    let what = crate::valuesettings::of(state)?;
    let held = LivingRef::new(p.entity()).hand_item(h, Hand::Main)?;
    // У нетронутого буфера подсказки нет (`content == null`).
    let content = package::own(&held, CONTENT)?;
    let copied = content.get("copied_values");
    let _ = (pos, side);
    let mut lines = vec![title];
    if !what.is_empty() {
        lines.push((tr("to_copy", &key("key.use")), 0xFF_FFFF));
    }
    if !body && what.iter().any(|w| crate::valuesettings::fits(*w, copied.and_then(|c| c.get(w.key())))) {
        lines.push((tr("to_paste", &key("key.attack")), 0xFF_FFFF));
    }
    (lines.len() > 1).then_some(lines)
}

fn target(block: &str, stack: &ItemStack, h: &dyn Host, p: PlayerRef) -> bool {
    copies(block)
        && stack.item().id(h) == ID
        && p.entity().is_shift_key_down(h) != Some(true)
        && p.is_spectator(h) != Some(true)
}
fn interact(
    h: &mut dyn ServerHost,
    p: PlayerRef,
    l: LevelRef,
    pos: [i32; 3],
    side: IVec3,
    state: &str,
    s: &ItemStack,
    paste: bool,
    hand: Hand,
) -> bool {
    let block = kinetics::block_of(state);
    if !target(state, s, h, p) {
        return false;
    }
    let mut held = s.clone();
    let old = package::own(s, CONTENT);
    let status = if block == ID {
        let mut book = read(old.as_ref());
        let source = read(blocktag(h, l, pos).as_ref());
        merge_pages(&mut book, &source);
        if !book.pages.is_empty() {
            set_item(&mut held, write(&book, old.as_ref(), false));
        }
        "create.clipboard.copied_from_clipboard"
    } else if paste {
        let Some(t) = old.as_ref().and_then(|v| v.get("copied_values")) else {
            return false;
        };
        if !crate::valuesettings::paste(h, l, p, IVec3::from_array(pos), side, t) {
            return true;
        }
        "create.clipboard.pasted_to"
    } else {
        let Some(dim) = l.dimension().id(h) else { return true };
        let copied = crate::valuesettings::copy(h, l, &dim, IVec3::from_array(pos), state, side);
        if copied.is_empty() {
            return true;
        }
        let mut c = match old {
            Some(Tag::Compound(c)) => c,
            _ => Compound::new(),
        };
        c.insert("type".into(), Tag::String("written".into()));
        c.insert("copied_values".into(), Tag::Compound(copied));
        set_item(&mut held, Some(Tag::Compound(c)));
        "create.clipboard.copied_from"
    };
    if !paste && held != *s {
        let _ = LivingRef::new(p.entity()).set_hand_item(h, hand, Some(held));
    }
    let mut white = mod_api::text::TextStyle::default();
    white.color = Some("white".into());
    let mut green = mod_api::text::TextStyle::default();
    green.color = Some("green".into());
    let name = mod_api::Text::translate(format!("block.{}", block.replace(':', ".")), vec![])
        .with_style(white);
    let _ = p.action_bar(
        h,
        mod_api::Text::translate(status, vec![name]).with_style(green),
    );
    true
}
pub fn copy_block(host: &mut HostSide, c: &mod_api::BlockClick<'_>) -> bool {
    let Some(stack) = c.stack else { return false };
    let h: &dyn Host = match &*host {
        HostSide::Client(h) => &**h,
        HostSide::Server(h) => &**h,
    };
    if stack.item().id(h) != ID {
        return false;
    }
    let Some(p) = (match &host {
        HostSide::Client(h) => h.local_player(),
        HostSide::Server(_) => h.player(c.player),
    }) else {
        return false;
    };
    let Some(l) = p.level(h) else { return false };
    let Some(st) = l
        .block_state(h, c.pos)
        .and_then(|s| h.block_state_string(s))
    else {
        return false;
    };
    if !target(&st, stack, h, p) {
        return false;
    }
    match host {
        HostSide::Client(_) => true,
        HostSide::Server(h) => interact(*h, p, l, c.pos, IVec3::from_array(c.hit.face), &st, stack, false, c.hand),
    }
}
#[cfg(test)]
mod clone_tests {
    use super::*;
    #[test]
    fn merges_only_entries_missing_on_destination_and_wraps_at_twelve() {
        let make = |i: usize| Entry {
            text: format!("Ключ {i}"),
            checked: i % 2 == 1,
            ..Entry::default()
        };
        let mut to = Book {
            pages: vec![(0..11).map(make).collect()],
            ..Default::default()
        };
        let from = Book {
            pages: vec![vec![make(0), make(11), make(12)]],
            ..Default::default()
        };
        merge_pages(&mut to, &from);
        assert_eq!(to.pages.iter().map(Vec::len).collect::<Vec<_>>(), [12, 1]);
        assert_eq!(to.pages[0][11], make(11));
        assert_eq!(to.pages[1][0], make(12));
    }
}
