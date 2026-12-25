//! Буфер обмена Create: какие настройки блока аддона он переносит на такой же блок.

use super::Table;
use mod_api::{BlockEntityRef, Compound, Host, ServerHost, Tag};

/// `ClipboardCloneable`: имя настройки в буфере и ключи данных блок-сущности.
struct Copied {
    name: &'static str,
    keys: &'static [&'static str],
}

static BLOCKS: Table<Copied> = Table::new();

/// ПКМ буфером копирует ключи `keys` из данных блок-сущности `block`, ЛКМ — вставляет. `name` —
/// имя настройки в буфере (`getClipboardKey`): вставить можно в любой блок с тем же именем.
pub fn settings(block: &str, name: &'static str, keys: &'static [&'static str]) {
    BLOCKS.set(block, Copied { name, keys });
}

pub(crate) fn name(block: &str) -> Option<&'static str> {
    BLOCKS.get(block).map(|c| c.name)
}

pub(crate) fn copy(host: &dyn Host, block: &str, be: BlockEntityRef) -> Option<Tag> {
    let data = be.data(host)?;
    let mut out = Compound::new();
    for key in BLOCKS.get(block)?.keys {
        if let Some(v) = data.get(&(*key).into()) {
            out.insert((*key).into(), v.clone());
        }
    }
    (!out.is_empty()).then_some(Tag::Compound(out))
}

pub(crate) fn paste(host: &mut dyn ServerHost, block: &str, be: BlockEntityRef, copied: &Tag) -> bool {
    let Some(set) = BLOCKS.get(block) else { return false };
    let mut change = Compound::new();
    for key in set.keys {
        if let Some(v) = copied.get(key) {
            change.insert((*key).into(), v.clone());
        }
    }
    !change.is_empty() && be.merge_data(host, change).is_ok()
}
