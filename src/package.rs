//! Create (MIT) — AllDataComponents (AutoRequestData, ShoppingListItem).
//! Посылки Create: предмет-коробка с содержимым и адресом (`PackageItem`, `PackageStyles`).
//! Порт из Create (MIT, см. THIRD_PARTY_NOTICES.md). Модели и названия берутся из jar-файла
//! Create.
//!
//! Данные коробки лежат в компонентах `create:package_contents` (как `minecraft:container`:
//! список `{slot, item}`) и `create:package_address` (строка) — их регистрирует мод
//! (`component_types`), как Create регистрирует `AllDataComponents`.

use super::*;
use mod_api::text::TextStyle;
use mod_api::{ClientHost, Compound, HostSide, ItemStack, Tag, Text};

/// `AllDataComponents.PACKAGE_CONTENTS` / `PACKAGE_ADDRESS`.
pub(crate) const CONTENTS: &str = "create:package_contents";
pub(crate) const ADDRESS: &str = "create:package_address";
/// `PackageItem.SLOTS`.
pub(crate) const SLOTS: usize = 9;

/// `PackageStyles.PackageStyle`: тип, ширина и высота (в 1/16), отступ крюка, редкая ли.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Style {
    pub kind: &'static str,
    pub width: u32,
    pub height: u32,
    pub rigging: f32,
    pub rare: bool,
}

const fn std(w: u32, h: u32, rig: f32) -> Style {
    Style { kind: "cardboard", width: w, height: h, rigging: rig, rare: false }
}

const fn rare(name: &'static str) -> Style {
    Style { kind: name, width: 12, height: 10, rigging: 21.0, rare: true }
}

/// `PackageStyles.STYLES`, в том же порядке.
pub(crate) const STYLES: [Style; 14] = [
    std(12, 12, 23.0),
    std(10, 12, 22.0),
    std(10, 8, 18.0),
    std(12, 10, 21.0),
    rare("rare_creeper"),
    rare("rare_darcy"),
    rare("rare_evan"),
    rare("rare_jinx"),
    rare("rare_kryppers"),
    rare("rare_simi"),
    rare("rare_starlotte"),
    rare("rare_thunder"),
    rare("rare_up"),
    rare("rare_vector"),
];

/// `PackageStyles.RARE_CHANCE`.
const RARE_CHANCE: u32 = 7500;

impl Style {
    /// `PackageStyle.getItemId`.
    pub(crate) fn item_id(&self) -> String {
        if self.rare { format!("create:{}_package", self.kind) } else { format!("create:{}_package_{}x{}", self.kind, self.width, self.height) }
    }

    /// `PackageStyle.getRiggingModel`.
    pub(crate) fn rigging_model(&self) -> String {
        format!("create:item/package/rigging_{}x{}", self.width, self.height)
    }
}

/// Стиль коробки по id предмета; `None` — не посылка (`PackageItem.isPackage`).
pub(crate) fn style_of(id: &str) -> Option<Style> {
    STYLES.iter().copied().find(|s| s.item_id() == id)
}

pub(crate) fn is_package(host: &dyn Host, stack: &ItemStack) -> bool {
    style_of(crate::filters::id_of(host, stack).as_str()).is_some()
}

fn style(host: &dyn Host, stack: &ItemStack) -> Option<Style> {
    style_of(crate::filters::id_of(host, stack).as_str())
}

/// `PackageItem.getWidth` / `getHeight` / `getHookDistance` (в блоках; 1 — не посылка).
pub(crate) fn width(host: &dyn Host, stack: &ItemStack) -> f32 {
    style(host, stack).map_or(1.0, |s| s.width as f32 / 16.0)
}

pub(crate) fn height(host: &dyn Host, stack: &ItemStack) -> f32 {
    style(host, stack).map_or(1.0, |s| s.height as f32 / 16.0)
}

pub(crate) fn hook_distance(host: &dyn Host, stack: &ItemStack) -> f32 {
    style(host, stack).map_or(1.0, |s| s.rigging / 16.0)
}

// ───────────────────────── случайность ─────────────────────────

/// `PackageStyles.STYLE_PICKER`: свой генератор (xorshift), засеянный временем.
fn next_int(bound: u32) -> u32 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static STATE: AtomicU64 = AtomicU64::new(0);
    let mut x = STATE.load(Ordering::Relaxed);
    if x == 0 {
        x = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0x9E37_79B9_7F4A_7C15, |d| d.as_nanos() as u64) | 1;
    }
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    STATE.store(x, Ordering::Relaxed);
    ((x >> 32) % bound as u64) as u32
}

/// `PackageStyles.getRandomBox`.
pub(crate) fn random_box(host: &dyn Host) -> Option<ItemStack> {
    let pool: Vec<&Style> = if next_int(RARE_CHANCE) == 0 { STYLES.iter().filter(|s| s.rare).collect() } else { STYLES.iter().filter(|s| !s.rare).collect() };
    let s = pool[next_int(pool.len() as u32) as usize];
    crate::sawing::stack_of(host, &s.item_id(), 1)
}

// ───────────────────────── данные ─────────────────────────

pub(crate) fn own(stack: &ItemStack, id: &str) -> Option<Tag> {
    stack.components().and_then(|c| c.as_nbt().iter().find(|(k, _)| k.to_string_lossy() == id).map(|(_, v)| v.clone()))
}

fn get<'a>(c: &'a Compound, k: &str) -> Option<&'a Tag> {
    c.iter().find(|(key, _)| key.to_string_lossy() == k).map(|(_, v)| v)
}

pub(crate) fn color(c: &str) -> TextStyle {
    let mut s = TextStyle::default();
    s.color = Some(c.into());
    s
}

fn italic() -> TextStyle {
    let mut s = TextStyle::default();
    s.italic = Some(true);
    s
}

pub(crate) fn set_component(stack: &mut ItemStack, id: &str, value: Option<Tag>) {
    let mut patch = Compound::new();
    match value {
        Some(v) => {
            patch.insert(id.into(), v);
        }
        None => {
            // `ItemStack.remove`: у прототипов наших предметов этих компонентов нет, поэтому
            // запись просто уходит из патча (без маркера `!id`, иначе предмет не сложится с чистым).
            stack.remove(&Raw(id));
            return;
        }
    }
    let _ = stack.apply_components(&patch);
}

/// Компонент по имени, только для `ItemStack::remove`.
struct Raw<'a>(&'a str);

impl mod_api::Component for Raw<'_> {
    type Value = Tag;
    fn id(&self) -> &str {
        self.0
    }
    fn decode(&self, value: &Tag) -> Option<Tag> {
        Some(value.clone())
    }
    fn encode(&self, value: Tag) -> Tag {
        value
    }
}

/// `PackageItem.getContents`: 9 ячеек.
pub(crate) fn contents(host: &dyn Host, stack: &ItemStack) -> Vec<Option<ItemStack>> {
    let mut out = vec![None; SLOTS];
    let Some(Tag::List(list)) = own(stack, CONTENTS) else { return out };
    for t in list.iter() {
        let Tag::Compound(c) = t else { continue };
        let slot = match get(c, "slot") {
            Some(Tag::Int(v)) => *v,
            Some(Tag::Byte(v)) => *v as i32,
            _ => continue,
        };
        let Some(Tag::Compound(item)) = get(c, "item") else { continue };
        if (0..SLOTS as i32).contains(&slot)
            && let Some(s) = ItemStack::from_nbt(host, item)
        {
            out[slot as usize] = Some(s);
        }
    }
    out
}

/// Записать содержимое (`ItemHelper.containerContentsFromHandler`): непустые ячейки по порядку.
pub(crate) fn set_contents(host: &dyn Host, stack: &mut ItemStack, slots: &[Option<ItemStack>]) {
    let mut list = Vec::new();
    for (i, s) in slots.iter().enumerate() {
        let Some(s) = s else { continue };
        let Some(nbt) = s.to_nbt(host) else { continue };
        let mut c = Compound::new();
        c.insert("slot".into(), Tag::Int(i as i32));
        c.insert("item".into(), Tag::Compound(nbt));
        list.push(Tag::Compound(c));
    }
    set_component(stack, CONTENTS, Some(Tag::List(list.into())));
}

pub(crate) fn has_contents(stack: &ItemStack) -> bool {
    own(stack, CONTENTS).is_some()
}

/// `ItemHandlerHelper.insertItemStacked`: сначала долить в такие же, потом в пустые ячейки.
pub(crate) fn insert_stacked(host: &dyn Host, slots: &mut [Option<ItemStack>], stack: ItemStack) -> Option<ItemStack> {
    let mut rest = stack;
    let max = |s: &ItemStack| crate::filters::max_stack(host, s);
    for s in slots.iter_mut().flatten() {
        if !s.is_stackable_with(&rest) {
            continue;
        }
        let room = max(s).saturating_sub(s.count());
        let n = room.min(rest.count());
        if n == 0 {
            continue;
        }
        let _ = s.grow(n);
        match rest.shrink(n) {
            Some(r) => rest = r,
            None => return None,
        }
    }
    for s in slots.iter_mut() {
        if s.is_some() {
            continue;
        }
        let m = max(&rest);
        if rest.count() <= m {
            *s = Some(rest);
            return None;
        }
        let mut part = rest.clone();
        let _ = part.set_count(m);
        *s = Some(part);
        rest = rest.shrink(m)?;
    }
    Some(rest)
}

/// `PackageItem.containing(List)`.
pub(crate) fn containing(host: &dyn Host, stacks: Vec<ItemStack>) -> Option<ItemStack> {
    let mut slots = vec![None; SLOTS];
    for s in stacks {
        let _ = insert_stacked(host, &mut slots, s);
    }
    containing_slots(host, &slots)
}

/// `PackageItem.containing(ItemStackHandler)`.
pub(crate) fn containing_slots(host: &dyn Host, slots: &[Option<ItemStack>]) -> Option<ItemStack> {
    let mut b = random_box(host)?;
    set_contents(host, &mut b, slots);
    Some(b)
}

/// `PackageItem.getAddress`.
pub(crate) fn address(stack: &ItemStack) -> String {
    match own(stack, ADDRESS) {
        Some(Tag::String(s)) => s.to_string_lossy(),
        _ => String::new(),
    }
}

pub(crate) fn has_address(stack: &ItemStack) -> bool {
    own(stack, ADDRESS).is_some()
}

/// `PackageItem.addAddress` / `clearAddress`.
pub(crate) fn set_address(stack: &mut ItemStack, address: &str) {
    set_component(stack, ADDRESS, Some(Tag::String(address.into())));
}

pub(crate) fn clear_address(stack: &mut ItemStack) {
    set_component(stack, ADDRESS, None);
}

/// `PackageItem.matchAddress(String, String)`.
pub(crate) fn match_address(box_address: &str, address: &str) -> bool {
    if address.trim().is_empty() {
        return box_address.trim().is_empty();
    }
    if address == "*" || box_address == "*" {
        return true;
    }
    if address == box_address {
        return true;
    }
    glob_matches(box_address, address) || glob_matches(address, box_address)
}

/// `text.matches(Glob.toRegexPattern(glob, ""))` (catnip `Glob`): `*` — любая строка, `?` — один
/// символ, `[...]` — набор (`!`/`^` — отрицание, `a-z` — диапазон), `\x` — буквальный символ,
/// `{a,b}` — один из вариантов (без вложенности). Ошибочный шаблон не совпадает ни с чем.
pub(crate) fn glob_matches(glob: &str, text: &str) -> bool {
    let Some(pat) = parse_glob(&glob.chars().collect::<Vec<_>>()) else { return false };
    let t: Vec<char> = text.chars().collect();
    match_seq(&pat, 0, &t, 0, &[])
}

#[derive(Clone, Debug)]
enum G {
    Lit(char),
    One,
    Star,
    Set(bool, Vec<(char, char)>),
    Group(Vec<Vec<G>>),
}

fn parse_glob(p: &[char]) -> Option<Vec<G>> {
    let mut out = Vec::new();
    let mut alts: Option<Vec<Vec<G>>> = None;
    let mut cur: Vec<G> = Vec::new();
    let mut i = 0;
    while i < p.len() {
        let c = p[i];
        i += 1;
        let tok = match c {
            '*' => G::Star,
            '?' => G::One,
            '\\' => G::Lit(*p.get(i).inspect(|_| i += 1)?),
            '[' => {
                let mut neg = false;
                if matches!(p.get(i), Some('!') | Some('^')) {
                    neg = true;
                    i += 1;
                }
                let mut items = Vec::new();
                let mut closed = false;
                while i < p.len() {
                    let mut a = p[i];
                    i += 1;
                    if a == ']' && !items.is_empty() {
                        closed = true;
                        break;
                    }
                    if a == '\\' {
                        a = *p.get(i)?;
                        i += 1;
                    }
                    if p.get(i) == Some(&'-') && p.get(i + 1).is_some_and(|&n| n != ']') {
                        let b = p[i + 1];
                        i += 2;
                        if b < a {
                            return None;
                        }
                        items.push((a, b));
                    } else {
                        items.push((a, a));
                    }
                }
                if !closed {
                    return None;
                }
                G::Set(neg, items)
            }
            '{' => {
                if alts.is_some() {
                    return None;
                }
                out.append(&mut cur);
                alts = Some(Vec::new());
                continue;
            }
            ',' if alts.is_some() => {
                alts.as_mut()?.push(std::mem::take(&mut cur));
                continue;
            }
            '}' if alts.is_some() => {
                let mut a = alts.take()?;
                a.push(std::mem::take(&mut cur));
                out.push(G::Group(a));
                continue;
            }
            c => G::Lit(c),
        };
        cur.push(tok);
    }
    if alts.is_some() {
        return None;
    }
    out.append(&mut cur);
    Some(out)
}

/// Совпадает ли `t[ti..]` с `p[pi..]`, за которым следует `rest` (продолжение после группы).
fn match_seq(p: &[G], pi: usize, t: &[char], ti: usize, rest: &[&[G]]) -> bool {
    if pi == p.len() {
        return match rest.split_first() {
            Some((next, more)) => match_seq(next, 0, t, ti, more),
            None => ti == t.len(),
        };
    }
    match &p[pi] {
        G::Lit(c) => ti < t.len() && t[ti] == *c && match_seq(p, pi + 1, t, ti + 1, rest),
        G::One => ti < t.len() && match_seq(p, pi + 1, t, ti + 1, rest),
        G::Set(neg, items) => {
            ti < t.len() && items.iter().any(|(a, b)| (*a..=*b).contains(&t[ti])) != *neg && match_seq(p, pi + 1, t, ti + 1, rest)
        }
        G::Star => (ti..=t.len()).any(|k| match_seq(p, pi + 1, t, k, rest)),
        G::Group(alts) => {
            let tail = &p[pi + 1..];
            alts.iter().any(|a| {
                let mut r: Vec<&[G]> = vec![tail];
                r.extend_from_slice(rest);
                match_seq(a, 0, t, ti, &r)
            })
        }
    }
}

// ───────────────────────── предмет ─────────────────────────

/// Адрес коробки (пустая строка — без адреса).
pub(crate) fn address_of(_host: &dyn Host, stack: &ItemStack) -> String {
    address(stack)
}

/// Коробка-сущность в мире (`PackageEntity.fromItemStack` + `addFreshEntity`).
pub(crate) fn spawn_entity(host: &mut dyn ServerHost, level: mod_api::LevelRef, at: DVec3, stack: ItemStack, motion: DVec3, yaw: Option<f32>) {
    let _ = crate::pkgentity::spawn(host, level, at, stack, motion, yaw);
}

/// `PackageItem.getPackageVelocity`.
pub(crate) fn package_velocity(ticks: i32) -> f32 {
    let mut f = ticks as f32 / 20.0;
    f = (f * f + f * 2.0) / 3.0;
    f.min(1.0)
}

/// `AllSoundEvents.PACKAGE_POP.playOnServer`.
pub(crate) fn play_pop(host: &mut dyn ServerHost, level: mod_api::LevelRef, at: IVec3) {
    let c = (at.as_dvec3() + DVec3::splat(0.5)).to_array();
    let _ = level.play_sound(host, "minecraft:block.chiseled_bookshelf.break", c, mod_api::SoundSource::Blocks, 0.75, 1.0);
    let _ = level.play_sound(host, "minecraft:block.wool.break", c, mod_api::SoundSource::Blocks, 0.25, 1.15);
}

/// `PackageItem.open`, сервер: коробка из руки, содержимое — в инвентарь, звук.
fn open_server(host: &mut dyn ServerHost, p: PlayerRef, hand: Hand) {
    let slot = match hand {
        Hand::Main => p.selected_slot(&*host).unwrap_or(0) as u32,
        Hand::Off => 40,
    };
    let Some(boxed) = p.inventory_slots(&*host).and_then(|v| v.into_iter().find(|(i, _)| *i == slot).map(|(_, s)| s)) else { return };
    if !is_package(&*host, &boxed) {
        return;
    }
    let items = contents(&*host, &boxed);
    let rest = boxed.clone().shrink(1);
    let _ = p.set_inventory_slot(host, slot, rest);
    let e = p.entity();
    let dim = e.level(&*host).and_then(|l| l.dimension().id(&*host)).unwrap_or_default();
    let at = e.position(&*host).map(DVec3::from_array).unwrap_or_default();
    let rot = e.rotation(&*host).unwrap_or([0.0, 0.0]);
    let ahead = look_angle(rot[0], rot[1]) * DVec3::new(1.0, 0.0, 1.0);
    let egg_at = at + ahead.normalize_or_zero();
    for mut s in items.into_iter().flatten() {
        // Яйцо призыва — существо перед игроком (`EntityType.spawn(..., SPAWN_EGG)`).
        if crate::pkgentity::spawn_egg(host, &dim, &s, egg_at) {
            match s.clone().shrink(1) {
                Some(r) => s = r,
                None => continue,
            }
        }
        // `placeItemBackInInventory`: что не влезло — выпадает у игрока.
        let _ = p.give_stack(host, s);
    }
    if let (Some(pos), Some(level)) = (e.position(&*host), e.level(&*host)) {
        play_pop(host, level, DVec3::from_array(pos).floor().as_ivec3());
    }
}

/// `PackageItem.open`, клиент: 10 частиц предмета перед игроком.
fn open_client(host: &mut dyn ClientHost, stack: &ItemStack) {
    let Some(p) = host.local_player() else { return };
    let e = p.entity();
    let (Some(pos), Some(rot)) = (e.position(&*host), e.rotation(&*host)) else { return };
    let Some(opts) = host.item_particle_options(stack) else { return };
    let look = look_angle(rot[0], rot[1]);
    for _ in 0..10 {
        // `VecHelper.offsetRandomly(Vec3.ZERO, r, .125f)`.
        let m = DVec3::new(rand_signed(), rand_signed(), rand_signed()) * 0.125;
        let at = DVec3::from_array(pos) + DVec3::new(0.0, 0.5, 0.0) + look * 0.5 + m * 4.0;
        host.add_particle(&opts, at.to_array(), m.to_array());
    }
}

/// `Entity.getLookAngle` (`calculateViewVector(xRot, yRot)`).
pub(crate) fn look_angle(yaw: f32, pitch: f32) -> DVec3 {
    let (p, y) = ((pitch as f64).to_radians(), (-yaw as f64).to_radians());
    let (yc, ys, pc, ps) = (y.cos(), y.sin(), p.cos(), p.sin());
    DVec3::new(ys * pc, -ps, yc * pc)
}

fn rand_signed() -> f64 {
    (next_int(1 << 24) as f64 / (1u32 << 24) as f64) * 2.0 - 1.0
}

pub(crate) fn sneaking(host: &HostSide, entity: i32) -> bool {
    match host {
        HostSide::Server(h) => crate::create::sneaking(&**h, entity),
        HostSide::Client(h) => h.local_player().and_then(|p| p.entity().is_shift_key_down(&**h)).unwrap_or(false),
    }
}

struct PackageItemPart;

#[mod_api::horizon_part]
impl mod_api::ItemPart for PackageItemPart {
    /// `PackageItem.use`: с Shift — открыть, иначе — натягивать бросок (`use_duration`).
    fn use_item(&self, host: HostSide, e: &mut mod_api::UseItemEvent<'_>) -> Option<mod_api::InteractionResult> {
        if !sneaking(&host, e.player_entity_id) {
            return None;
        }
        Some(open(host, e.player, e.hand, e.stack))
    }

    /// `PackageItem.useOn`: с Shift — открыть; без Shift — поставить коробку-сущность.
    fn use_on(&self, host: HostSide, e: &mut mod_api::UseOnEvent<'_>) -> Option<mod_api::InteractionResult> {
        if !sneaking(&host, e.player_entity_id) {
            return crate::pkgentity::place(host, e);
        }
        Some(open(host, e.player, e.hand, e.stack))
    }

    /// `PackageItem.releaseUsing`: бросок.
    fn release_using(&self, host: HostSide, e: &mut mod_api::ReleaseUsingEvent<'_>) {
        crate::pkgentity::release(host, e);
    }

    fn use_duration(&self, _host: &dyn Host, e: &mut mod_api::UseDurationEvent<'_>) {
        e.duration = 72000;
    }

    fn use_animation(&self, _host: &dyn ClientHost, e: &mut mod_api::UseAnimationEvent<'_>) {
        *e.animation = mod_api::UseAnimation::Bow;
    }

    fn can_fit_inside_container_items(&self, _cx: &dyn mod_api::LoopContext, e: &mut mod_api::CanFitInsideContainerItemsEvent<'_>) {
        e.fits = false;
    }

    /// `PackageItem.appendHoverText`.
    fn tooltip(&self, host: &dyn ClientHost, e: &mut mod_api::TooltipEvent<'_>) {
        if has_address(e.stack) {
            e.lines.push((Text::literal(format!("\u{2192} {}", address(e.stack))).with_style(color("gold")), 0));
        }
        if !has_contents(e.stack) {
            return;
        }
        let (mut visible, mut skipped) = (0, 0);
        for s in contents(host, e.stack).into_iter().flatten() {
            if crate::filters::id_of(host, &s).as_str().ends_with("_spawn_egg") {
                continue;
            }
            if visible > 2 {
                skipped += 1;
                continue;
            }
            visible += 1;
            e.lines.push((Text::literal(format!("{} x{}", host.hover_name(&s), s.count())).with_style(color("gray")), 0));
        }
        if skipped > 0 {
            e.lines.push((Text::translate("container.shulkerBox.more", vec![Text::literal(skipped.to_string())]).with_style(italic()), 0));
        }
    }
}

fn open(host: HostSide, player: u128, hand: Hand, stack: &ItemStack) -> mod_api::InteractionResult {
    match host {
        HostSide::Server(h) => {
            if let Some(p) = h.player(player) {
                open_server(h, p, hand);
            }
            mod_api::InteractionResult::Success
        }
        HostSide::Client(h) => {
            open_client(h, stack);
            mod_api::InteractionResult::Success
        }
    }
}

pub(crate) fn register(r: &mut dyn Registrar) {
    for s in STYLES {
        let k = r.item_key(&s.item_id());
        r.item_part(k, PackageItemPart);
    }
}

/// Типы компонентов коробки (`AllDataComponents`).
pub(crate) fn component_types(out: &mut Vec<String>) {
    out.push(CONTENTS.into());
    out.push(ADDRESS.into());
    out.push(crate::requester::AUTO.into());
    out.extend([crate::shop::LIST.into(), crate::shop::ADDRESS.into()]);
    out.push(crate::repackager::ORDER_DATA.into());
    out.push(crate::repackager::ORDER_CONTEXT.into());
    out.push(crate::displaylink::LINK_DATA.into());
    out.push(crate::frogport::mail::SELECT.into());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_like_create() {
        assert_eq!(STYLES[0].item_id(), "create:cardboard_package_12x12");
        assert_eq!(STYLES[2].item_id(), "create:cardboard_package_10x8");
        assert_eq!(STYLES[4].item_id(), "create:rare_creeper_package");
        assert_eq!(STYLES[3].rigging_model(), "create:item/package/rigging_12x10");
    }

    #[test]
    fn address_matching() {
        assert!(match_address("", ""));
        assert!(!match_address("a", ""));
        assert!(match_address("Base", "*"));
        assert!(match_address("Base", "Base"));
        assert!(match_address("Ba*", "Base"));
        assert!(match_address("Base", "B?se"));
        assert!(!match_address("Base", "Home"));
        assert!(match_address("{Home,Base}", "Base"));
        assert!(match_address("Base[0-9]", "Base7"));
        assert!(!match_address("Base[!0-9]", "Base7"));
        assert!(match_address("a\\*b", "a*b"));
        assert!(!glob_matches("a\\*b", "axb"));
        assert!(glob_matches("x{a,b}*y", "xbzzy"));
    }

    #[test]
    fn velocity_curve() {
        assert_eq!(package_velocity(0), 0.0);
        assert!((package_velocity(10) - (0.25 + 1.0) / 3.0).abs() < 1e-6);
        assert_eq!(package_velocity(40), 1.0);
    }
}
