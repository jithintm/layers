#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    if std::env::args().nth(1).as_deref() == Some("mcp") {
        sheaf_lib::mcp::serve();
    } else {
        sheaf_lib::run();
    }
}
