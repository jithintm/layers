mod app;
pub mod doc;
mod adds;
mod extras;
mod extras_write;
mod pivot;
#[cfg(test)]
mod extras_tests;
pub mod files;
mod filter;
mod icon;
pub mod mcp;
mod menu;
pub mod onedrive;
mod preserve;
#[cfg(test)]
mod preserve_tests;
#[cfg(test)]
mod onedrive_tests;
mod query;
mod quick;
mod recovery;
#[cfg(test)]
mod tests;
mod tools;
mod versions;
mod update;

use tauri::{Manager, RunEvent};
use tauri_plugin_dialog::DialogExt;

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(update::Installed::default())
        .manage(app::App::default())
        .manage(app::Cloud::default())
        .menu(menu::build)
        .on_menu_event(|app, event| menu::handle(app, event.id().as_ref()))
        .setup(|app| {
            let on = app::agent::allowed(app.handle());
            app.state::<app::agent::Switch>().0.set_checked(on)?;
            app::agent::listen(app.handle().clone());
            app::start_icon(app.handle());
            app::show_theme(app.handle());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            app::tabs,
            app::new_tab,
            app::select_tab,
            app::close_tab,
            app::set_editing,
            app::info,
            app::cells,
            app::layout,
            app::content,
            app::choices,
            app::agent::picture_done,
            app::list_preview,
            app::try_input,
            app::autosave,
            app::set_autosave,
            app::versions,
            app::open_version,
            app::check_at,
            app::completions,
            app::names,
            app::pivot_source,
            app::pivot_values,
            app::pivot_stale,
            app::open_link,
            app::clipboard_text,
            app::stats,
            app::find_all,
            app::edge,
            app::place,
            app::auto_sum,
            app::column_summary,
            app::convertible,
            app::conversion,
            app::rules,
            app::replace,
            app::charts,
            app::set_charts,
            app::discard_recovered,
            app::keep_recovered,
            app::move_tab,
            app::print,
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
            app::chart_tables,
            app::chart_data,
            app::add_summary,
            app::copy_text,
            app::copy_image,
            app::save_image,
            app::open_external,
            app::onedrive_status,
            app::onedrive_set_client,
            app::onedrive_sign_in,
            app::onedrive_sign_out,
            app::onedrive_list,
            app::onedrive_open,
            app::onedrive_save,
            app::restart,
            app::app_icon,
            app::theme,
            app::set_theme,
            app::set_app_icon,
            update::update_installed,
            update::check_update,
            update::install_update,
        ])
        .build(tauri::generate_context!())
        .expect("failed to start Layers")
        .run(|app, event| {
            if let RunEvent::Exit = event {
                app::end(app);
            }
            if let RunEvent::Opened { urls } = event {
                for url in urls {
                    let Ok(path) = url.to_file_path() else {
                        continue;
                    };
                    if let Err(message) = app::open_path(app, None, &path) {
                        app.dialog().message(message).title("Layers").show(|_| {});
                    }
                }
            }
        });
}
