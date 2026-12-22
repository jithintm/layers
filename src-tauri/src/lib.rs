mod app;
pub mod doc;
pub mod files;
mod filter;
mod menu;
pub mod onedrive;
#[cfg(test)]
mod onedrive_tests;
mod quick;
#[cfg(test)]
mod tests;

use tauri::RunEvent;
use tauri_plugin_dialog::DialogExt;

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .manage(app::App::default())
        .manage(app::Cloud::default())
        .menu(menu::build)
        .on_menu_event(|app, event| menu::handle(app, event.id().as_ref()))
        .invoke_handler(tauri::generate_handler![
            app::tabs,
            app::new_tab,
            app::select_tab,
            app::close_tab,
            app::info,
            app::cells,
            app::layout,
            app::content,
            app::stats,
            app::find,
            app::region,
            app::copy,
            app::edit,
            app::open,
            app::save,
            app::recent,
            app::onedrive_folder,
            app::quick_files,
            app::search_files,
            app::filter_values,
            app::open_external,
            app::onedrive_status,
            app::onedrive_set_client,
            app::onedrive_sign_in,
            app::onedrive_sign_out,
            app::onedrive_list,
            app::onedrive_open,
            app::onedrive_save,
        ])
        .build(tauri::generate_context!())
        .expect("failed to start Sheaf")
        .run(|app, event| {
            if let RunEvent::Opened { urls } = event {
                for url in urls {
                    let Ok(path) = url.to_file_path() else {
                        continue;
                    };
                    if let Err(message) = app::open_path(app, None, &path) {
                        app.dialog().message(message).title("Sheaf").show(|_| {});
                    }
                }
            }
        });
}
