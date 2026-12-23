#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    if std::env::args().nth(1).as_deref() == Some("mcp") {
        trellis_lib::mcp::serve();
    } else {
        trellis_lib::run();
    }
}
