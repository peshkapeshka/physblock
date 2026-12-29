//! Корпус: клик предметом превращает вал Create или блок аддона в блок аддона, ключ с Shift — обратно.

use super::Table;

pub(crate) struct Casing {
    pub encased: String,
    /// Предмет тратится (в выживании) и возвращается, когда корпус снимают.
    pub consumed: bool,
}

/// Ключ — «что одевают» и предмет через пробел.
static CASINGS: Table<Casing> = Table::new();
static RETURNS: Table<String> = Table::new();
/// Что остаётся под снятым корпусом.
static BARE: Table<String> = Table::new();

const SHAFT: &str = "create:shaft";

/// Клик предметом `item` по валу ставит `encased` с той же осью. `returned` — что отдать за
/// снятый корпус; тогда и сам предмет тратится.
pub fn shaft(item: &str, encased: &str, returned: Option<&str>) {
    CASINGS.set(&key(SHAFT, item), Casing { encased: encased.to_owned(), consumed: returned.is_some() });
    BARE.set(encased, SHAFT.to_owned());
    if let Some(r) = returned {
        RETURNS.set(encased, r.to_owned());
    }
}

/// То же для своего блока `bare` вместо вала. Корпус не тратится, как у корпусов Create.
pub fn block(bare: &str, item: &str, encased: &str) {
    CASINGS.set(&key(bare, item), Casing { encased: encased.to_owned(), consumed: false });
    BARE.set(encased, bare.to_owned());
}

fn key(bare: &str, item: &str) -> String {
    format!("{bare} {item}")
}

pub(crate) fn of(state: &str, held: &str) -> Option<&'static Casing> {
    if held.is_empty() {
        return None;
    }
    CASINGS.get(&key(crate::kinetics::block_of(state), held))
}

/// Блок под корпусом `block`.
pub(crate) fn bare(block: &str) -> Option<&'static str> {
    BARE.get(block).map(String::as_str)
}

pub(crate) fn returned(block: &str) -> Option<&'static str> {
    RETURNS.get(block).map(String::as_str)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn casing_fits_only_its_block() {
        shaft("t:casing", "t:cased_shaft", Some("t:casing"));
        block("t:cross", "t:casing", "t:cased_cross");
        assert_eq!(of("create:shaft[axis=x]", "t:casing").map(|c| (c.encased.as_str(), c.consumed)), Some(("t:cased_shaft", true)));
        assert_eq!(of("t:cross[axis=x]", "t:casing").map(|c| (c.encased.as_str(), c.consumed)), Some(("t:cased_cross", false)));
        assert!(of("t:other", "t:casing").is_none() && of("t:cross", "").is_none());
        assert_eq!((bare("t:cased_cross"), bare("t:cased_shaft"), returned("t:cased_cross")), (Some("t:cross"), Some("create:shaft"), None));
    }
}
