fn physblock_native_use_entity() -> std::ops::ControlFlow<bool> {
    // Клик по чужому блоку тела: сущность за телом под прицелом не мешает.
    if mod_physblock::native_use::click().is_some() { std::ops::ControlFlow::Break(false) } else { std::ops::ControlFlow::Continue(()) }
}
