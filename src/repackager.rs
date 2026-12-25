//! Create (MIT) — PackageOrder, BigItemStack.
//! Переупаковщик Create: сборка фрагментов заказа в коробки (`PackageRepackageHelper`,
//! `PackageItem.PackageOrderData`, `PackageOrderWithCrafts`, `InventorySummary`).
//! Порт из Create (MIT, см. THIRD_PARTY_NOTICES.md). Сам блок — в `packager.rs`
//! (`RepackagerBlock` в Create тоже наследует упаковщик).
//!
//! Данные заказа лежат в компоненте `create:package_order_data`
//! (`{order_id, link_index, is_final_link, fragment_index, is_final, order_context?}`),
//! контекст заказа — в том же виде, что пишет кодек Create
//! (`{ordered_stacks: {entries: [{item_stack, count}]}, ordered_crafts: [{pattern, count}]}`).

use crate::package;
use crate::summary::{same, with_count, Big, Summary};
use mod_api::{Compound, Host, ItemStack, Tag};

/// `AllDataComponents.PACKAGE_ORDER_DATA` / `PACKAGE_ORDER_CONTEXT`.
pub(crate) const ORDER_DATA: &str = "create:package_order_data";
pub(crate) const ORDER_CONTEXT: &str = "create:package_order_context";
fn get<'a>(c: &'a Compound, k: &str) -> Option<&'a Tag> {
    c.iter().find(|(key, _)| key.to_string_lossy() == k).map(|(_, v)| v)
}

fn int(c: &Compound, k: &str) -> i32 {
    match get(c, k) {
        Some(Tag::Int(v)) => *v,
        Some(Tag::Byte(v)) => *v as i32,
        Some(Tag::Short(v)) => *v as i32,
        Some(Tag::Long(v)) => *v as i32,
        _ => 0,
    }
}

fn bool_of(c: &Compound, k: &str) -> bool {
    int(c, k) != 0
}

// ───────────────────────── данные заказа ─────────────────────────

/// `PackageOrderData`.
struct OrderData {
    order_id: i32,
    link_index: i32,
    is_final_link: bool,
    fragment_index: i32,
    is_final: bool,
    context: Option<Tag>,
}

fn order_data(stack: &ItemStack) -> Option<OrderData> {
    let Some(Tag::Compound(c)) = package::own(stack, ORDER_DATA) else { return None };
    Some(OrderData {
        order_id: int(&c, "order_id"),
        link_index: int(&c, "link_index"),
        is_final_link: bool_of(&c, "is_final_link"),
        fragment_index: int(&c, "fragment_index"),
        is_final: bool_of(&c, "is_final"),
        context: get(&c, "order_context").cloned(),
    })
}

/// `PackageItem.getOrderId`.
pub(crate) fn order_id(stack: &ItemStack) -> i32 {
    order_data(stack).map_or(-1, |d| d.order_id)
}

/// `PackageRepackageHelper.isFragmented` (`box.has(PACKAGE_ORDER_DATA)`).
pub(crate) fn is_fragmented(stack: &ItemStack) -> bool {
    package::own(stack, ORDER_DATA).is_some()
}

/// `PackageItem.setOrder`.
pub(crate) fn set_order(stack: &mut ItemStack, order_id: i32, link_index: i32, is_final_link: bool, fragment_index: i32, is_final: bool, context: Option<Tag>) {
    let mut c = Compound::new();
    c.insert("order_id".into(), Tag::Int(order_id));
    c.insert("link_index".into(), Tag::Int(link_index));
    c.insert("is_final_link".into(), Tag::Byte(is_final_link as i8));
    c.insert("fragment_index".into(), Tag::Int(fragment_index));
    c.insert("is_final".into(), Tag::Byte(is_final as i8));
    if let Some(t) = context {
        c.insert("order_context".into(), t);
    }
    package::set_component(stack, ORDER_DATA, Some(Tag::Compound(c)));
}

/// `BigItemStack.CODEC` (`ItemStack.OPTIONAL_CODEC`: пустой предмет — пустой словарь).
fn big_from(host: &dyn Host, t: &Tag) -> Option<Big> {
    let Tag::Compound(c) = t else { return None };
    let stack = match get(c, "item_stack") {
        Some(Tag::Compound(s)) if !s.is_empty() => ItemStack::from_nbt(host, s),
        _ => None,
    };
    Some(Big { stack, count: int(c, "count") })
}

fn big_tag(host: &dyn Host, b: &Big) -> Tag {
    let mut c = Compound::new();
    c.insert("item_stack".into(), Tag::Compound(b.stack.as_ref().and_then(|s| s.to_nbt(host)).unwrap_or_default()));
    c.insert("count".into(), Tag::Int(b.count));
    Tag::Compound(c)
}

/// `PackageOrder.CODEC`: `{entries: [...]}`.
pub(crate) fn order_from(host: &dyn Host, t: Option<&Tag>) -> Vec<Big> {
    let Some(Tag::Compound(c)) = t else { return Vec::new() };
    let Some(Tag::List(l)) = get(c, "entries") else { return Vec::new() };
    l.iter().filter_map(|e| big_from(host, e)).collect()
}

fn order_tag(host: &dyn Host, stacks: &[Big]) -> Tag {
    let mut c = Compound::new();
    c.insert("entries".into(), Tag::List(stacks.iter().map(|b| big_tag(host, b)).collect::<Vec<_>>().into()));
    Tag::Compound(c)
}

/// `PackageOrderWithCrafts`: заказанные предметы и рецепты (шаблон, сколько раз).
struct Context {
    stacks: Vec<Big>,
    crafts: Vec<(Vec<Big>, i32)>,
}

impl Context {
    /// `PackageOrderWithCrafts.CODEC`, со старым видом (6.0.0–6.0.2): `{entries: [...]}`.
    fn parse(host: &dyn Host, t: &Tag) -> Option<Self> {
        let Tag::Compound(c) = t else { return None };
        if get(c, "ordered_stacks").is_none() {
            return Some(Context { stacks: order_from(host, Some(t)), crafts: Vec::new() });
        }
        let mut crafts = Vec::new();
        if let Some(Tag::List(l)) = get(c, "ordered_crafts") {
            for e in l.iter() {
                let Tag::Compound(e) = e else { continue };
                crafts.push((order_from(host, get(e, "pattern")), int(e, "count")));
            }
        }
        Some(Context { stacks: order_from(host, get(c, "ordered_stacks")), crafts })
    }

    /// `PackageOrderWithCrafts.isEmpty`.
    fn is_empty(&self) -> bool {
        self.stacks.is_empty()
    }
}

/// `PackageOrderWithCrafts.singleRecipe`.
fn single_recipe(host: &dyn Host, pattern: &[Big]) -> Tag {
    let mut craft = Compound::new();
    craft.insert("pattern".into(), order_tag(host, pattern));
    craft.insert("count".into(), Tag::Int(1));
    let mut c = Compound::new();
    c.insert("ordered_stacks".into(), order_tag(host, &[]));
    c.insert("ordered_crafts".into(), Tag::List(vec![Tag::Compound(craft)].into()));
    Tag::Compound(c)
}

// ───────────────────────── сборка ─────────────────────────

/// `PackageRepackageHelper`.
#[derive(Default)]
pub(crate) struct Helper {
    collected: Vec<(i32, Vec<ItemStack>)>,
}

impl Helper {
    pub(crate) fn clear(&mut self) {
        self.collected.clear();
    }

    fn order(&self, id: i32) -> &[ItemStack] {
        self.collected.iter().find(|(i, _)| *i == id).map_or(&[], |(_, v)| v.as_slice())
    }

    /// `addPackageFragment`: номер заказа, если он теперь собран целиком, иначе −1.
    pub(crate) fn add_fragment(&mut self, b: &ItemStack) -> i32 {
        let id = order_id(b);
        if id == -1 {
            return -1;
        }
        match self.collected.iter_mut().find(|(i, _)| *i == id) {
            Some((_, v)) => v.push(b.clone()),
            None => self.collected.push((id, vec![b.clone()])),
        }
        if !self.is_order_complete(id) {
            return -1;
        }
        id
    }

    /// `isOrderComplete`: есть все фрагменты всех звеньев до последнего.
    fn is_order_complete(&self, id: i32) -> bool {
        let data: Vec<OrderData> = self.order(id).iter().filter_map(order_data).collect();
        complete(&data)
    }

    /// `repack`: коробки на выход (коробка, сколько штук).
    pub(crate) fn repack(&self, host: &dyn Host, id: i32) -> Vec<(ItemStack, u32)> {
        let mut exporting: Vec<(ItemStack, u32)> = Vec::new();
        let mut address = String::new();
        let mut context: Option<(Context, Tag)> = None;
        let mut summary = Summary::default();

        for b in self.order(id) {
            address = package::address(b);
            if let Some(d) = order_data(b)
                && let Some(t) = d.context
                && let Some(c) = Context::parse(host, &t)
                && !c.is_empty()
            {
                context = Some((c, t));
            }
            for s in package::contents(host, b).into_iter().flatten() {
                let n = s.count() as i32;
                summary.add(host, &s, n);
            }
        }

        let mut ordered: std::collections::VecDeque<Big> = Default::default();
        if let Some((c, _)) = &context {
            let split = repack_based_on_recipes(host, &mut summary, c);
            let none = split.is_empty();
            exporting.extend(split);
            if none {
                ordered.extend(c.stacks.iter().cloned());
            }
        }

        let mut all = summary.items;
        let mut out: Vec<ItemStack> = Vec::new();
        'repack: loop {
            all.retain(|e| e.count != 0);
            if all.is_empty() {
                break;
            }
            let mut targeted = ordered.pop_front();
            'search: for entry in all.iter_mut() {
                let mut target = entry.count;
                if target == 0 {
                    continue;
                }
                let Some(es) = entry.stack.clone() else { continue };
                if let Some(t) = &targeted {
                    target = t.count;
                    if !t.stack.as_ref().is_some_and(|ts| same(&es, ts)) {
                        continue;
                    }
                }
                let max = crate::filters::max_stack(host, &es) as i32;
                while target > 0 {
                    let removed = target.min(max).min(entry.count);
                    if removed == 0 {
                        continue 'search;
                    }
                    out.push(with_count(&es, removed as u32));
                    target -= removed;
                    if let Some(t) = &mut targeted {
                        t.count = target;
                    }
                    entry.count -= removed;
                }
                continue 'repack;
            }
        }

        // По предмету в ячейку, по девять ячеек в коробку.
        for chunk in out.chunks(package::SLOTS) {
            let mut slots: Vec<Option<ItemStack>> = vec![None; package::SLOTS];
            for (i, s) in chunk.iter().enumerate() {
                slots[i] = Some(s.clone());
            }
            if let Some(b) = package::containing_slots(host, &slots) {
                exporting.push((b, 1));
            }
        }

        for (b, _) in &mut exporting {
            package::set_address(b, &address);
        }
        let last = exporting.len().saturating_sub(1);
        for (i, (b, _)) in exporting.iter_mut().enumerate() {
            let outbound = if i == last { context.as_ref().map(|(_, t)| t.clone()) } else { None };
            if order_id(b) == -1 {
                set_order(b, id, 0, true, 0, true, outbound);
            }
        }
        exporting
    }
}

/// `isOrderComplete`: есть все фрагменты всех звеньев до последнего.
fn complete(data: &[OrderData]) -> bool {
    let mut final_link_reached = false;
    'links: for link in 0..1000 {
        if final_link_reached {
            break;
        }
        'packages: for package in 0..1000 {
            for d in data {
                if link != d.link_index || package != d.fragment_index {
                    continue;
                }
                final_link_reached = d.is_final_link;
                if d.is_final {
                    continue 'links;
                }
                continue 'packages;
            }
            return false;
        }
    }
    true
}

/// `repackBasedOnRecipes`: по коробке на рецепт (ингредиенты по одному в ячейку).
fn repack_based_on_recipes(host: &dyn Host, summary: &mut Summary, order: &Context) -> Vec<(ItemStack, u32)> {
    let mut packages = Vec::new();
    if order.crafts.is_empty() {
        return packages;
    }
    for (pattern, count) in &order.crafts {
        let mut to_create = 0u32;
        'crafts: for _ in 0..*count {
            for required in pattern {
                let Some(r) = &required.stack else { continue };
                if summary.count_of(r) <= 0 {
                    break 'crafts;
                }
                summary.add(host, r, -1);
            }
            to_create += 1;
        }
        let mut slots: Vec<Option<ItemStack>> = vec![None; package::SLOTS];
        for (i, b) in pattern.iter().take(package::SLOTS).enumerate() {
            slots[i] = b.stack.as_ref().map(|s| with_count(s, 1));
        }
        let Some(mut b) = package::containing_slots(host, &slots) else { continue };
        let id = (crate::fx::rand() * 4_294_967_296.0) as u32 as i32;
        set_order(&mut b, id, 0, true, 0, true, Some(single_recipe(host, pattern)));
        packages.push((b, to_create));
    }
    packages
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(link: i32, frag: i32, final_link: bool, is_final: bool) -> OrderData {
        OrderData { order_id: 1, link_index: link, is_final_link: final_link, fragment_index: frag, is_final, context: None }
    }

    #[test]
    fn order_completeness_like_create() {
        assert!(complete(&[d(0, 0, true, true)]));
        assert!(!complete(&[d(0, 1, true, true)]));
        assert!(complete(&[d(0, 0, false, false), d(0, 1, false, true), d(1, 0, true, true)]));
        assert!(!complete(&[d(0, 0, false, true)]));
        assert!(!complete(&[d(0, 0, false, false), d(1, 0, true, true)]));
    }
}
