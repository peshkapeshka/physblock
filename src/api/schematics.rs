//! Чертежи Create.

/// Разрешить папки внутри `schematics`, не глубже `depth`: стол показывает чертежи из них как `папка/имя.nbt`,
/// а перо с черновиком сохраняет туда по имени с `/`. Зовите из `register` — на сервере и у клиента.
pub fn folders(depth: usize) {
    crate::schematic_io::allow_folders(depth);
}
