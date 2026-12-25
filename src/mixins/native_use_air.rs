fn physblock_native_use_air() -> std::ops::ControlFlow<bool> {
    if mod_physblock::native_use::no_air_use() { std::ops::ControlFlow::Break(false) } else { std::ops::ControlFlow::Continue(()) }
}
