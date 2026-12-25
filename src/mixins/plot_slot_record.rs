fn physblock_plot_slot_record(pos: (i32, i32)) -> std::ops::ControlFlow<()> {
    if mod_physblock::plot::chunk_in_area(pos.0, pos.1) { std::ops::ControlFlow::Break(()) } else { std::ops::ControlFlow::Continue(()) }
}
