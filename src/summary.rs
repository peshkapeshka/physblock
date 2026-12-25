//! Сводка инвентаря Create (`InventorySummary`, `BigItemStack`): сколько каких предметов,
//! с количеством сверх размера стопки. Порт из Create (MIT, см. THIRD_PARTY_NOTICES.md).

use mod_api::{Host, ItemStack};

/// `BigItemStack.INF`.
pub(crate) const INF: i32 = 1_000_000_000;

/// `BigItemStack`: предмет (пустой — `None`) и количество.
#[derive(Clone)]
pub(crate) struct Big {
    pub stack: Option<ItemStack>,
    pub count: i32,
}

/// `ItemStack.isSameItemSameComponents`.
pub(crate) fn same(a: &ItemStack, b: &ItemStack) -> bool {
    a.is_stackable_with(b)
}

pub(crate) fn with_count(s: &ItemStack, n: u32) -> ItemStack {
    let mut c = s.clone();
    let _ = c.set_count(n);
    c
}

/// `InventorySummary`. Порядок — первого появления (в Create — порядок хеш-таблицы).
#[derive(Clone, Default)]
pub(crate) struct Summary {
    pub items: Vec<Big>,
    pub total: i32,
    pub contributing_links: i32,
}

impl Summary {
    /// `add(ItemStack, int)`.
    pub(crate) fn add(&mut self, host: &dyn Host, stack: &ItemStack, count: i32) {
        if count == 0 {
            return;
        }
        if self.total < INF {
            self.total += count;
        }
        for e in &mut self.items {
            if e.stack.as_ref().is_some_and(|s| same(s, stack)) {
                if e.count < INF {
                    e.count += count;
                }
                return;
            }
        }
        let max = crate::filters::max_stack(host, stack);
        let stack = if stack.count() > max { with_count(stack, 1) } else { stack.clone() };
        self.items.push(Big { stack: Some(stack), count });
    }

    /// `add(ItemStack)`.
    pub(crate) fn add_stack(&mut self, host: &dyn Host, stack: &ItemStack) {
        self.add(host, stack, stack.count() as i32);
    }

    /// `add(InventorySummary)`.
    pub(crate) fn add_summary(&mut self, host: &dyn Host, other: &Summary) {
        for e in &other.items {
            if let Some(s) = &e.stack {
                self.add(host, s, e.count);
            }
        }
        self.contributing_links += other.contributing_links;
    }

    /// `getCountOf`.
    pub(crate) fn count_of(&self, stack: &ItemStack) -> i32 {
        self.items.iter().find(|e| e.stack.as_ref().is_some_and(|s| same(s, stack))).map_or(0, |e| e.count)
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}
