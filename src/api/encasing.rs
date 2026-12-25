//! Корпус на вал: клик предметом превращает вал Create в блок аддона, ключ с Shift — обратно.

use super::Table;

pub(crate) struct Casing {
    pub encased: String,
    /// Предмет тратится (в выживании) и возвращается, когда корпус снимают.
    pub consumed: bool,
}

static CASINGS: Table<Casing> = Table::new();
static RETURNS: Table<String> = Table::new();

/// Клик предметом `item` по валу ставит `encased` с той же осью. `returned` — что отдать за
/// снятый корпус; тогда и сам предмет тратится.
pub fn shaft(item: &str, encased: &str, returned: Option<&str>) {
    CASINGS.set(item, Casing { encased: encased.to_owned(), consumed: returned.is_some() });
    if let Some(r) = returned {
        RETURNS.set(encased, r.to_owned());
    }
}

pub(crate) fn of(state: &str, held: &str) -> Option<&'static Casing> {
    (crate::kinetics::block_of(state) == "create:shaft").then(|| CASINGS.get(held)).flatten()
}

pub(crate) fn returned(block: &str) -> Option<&'static str> {
    RETURNS.get(block).map(String::as_str)
}
