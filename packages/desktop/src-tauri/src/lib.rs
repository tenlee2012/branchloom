#[cfg(desktop)]
mod ai_tools;
#[cfg(mobile)]
mod ai_tools_mobile;
mod commands;
mod credentials;
mod exchange_files;
mod external_links;
mod locale;
mod open_archive;
mod runtime;

#[cfg(mobile)]
use ai_tools_mobile as ai_tools;

pub use branchloom_core::{core, storage};

use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default();
    #[cfg(desktop)]
    let builder = builder.plugin(tauri_plugin_single_instance::init(|app, argv, cwd| {
        let base_dir = if cwd.trim().is_empty() {
            None
        } else {
            Some(std::path::Path::new(cwd.as_str()))
        };
        let requests =
            open_archive::extract_requests_from_str_args(argv.into_iter().skip(1), base_dir);
        if requests.is_empty() {
            open_archive::focus_main_window(app);
        } else {
            open_archive::enqueue_and_notify(app, requests);
        }
    }));

    builder
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(
            tauri_plugin_opener::Builder::new()
                .open_js_links_on_click(false)
                .build(),
        )
        .manage(open_archive::PendingOpenArchives::default())
        .setup(|app| {
            let session = commands::open_desktop_project_session(app.handle())
                .map_err(std::io::Error::other)?;
            app.manage(session);
            #[cfg(desktop)]
            {
                let ai_tools = ai_tools::AiToolsState::from_app(app.handle())
                    .map_err(std::io::Error::other)?;
                app.manage(ai_tools);
                let cwd = std::env::current_dir().ok();
                let startup_requests = open_archive::extract_requests_from_os_args(
                    std::env::args_os().skip(1),
                    cwd.as_deref(),
                );
                if !startup_requests.is_empty() {
                    app.state::<open_archive::PendingOpenArchives>()
                        .enqueue(startup_requests);
                }
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::load_normalized_state,
            commands::data_revision,
            commands::list_duplicate_candidates,
            commands::list_relation_types,
            commands::save_relation_type,
            commands::delete_relation_type,
            commands::get_relation_type_usage,
            commands::import_relation_type_preset,
            commands::synchronize_normalized_state,
            commands::apply_desktop_mutation,
            commands::import_attachment,
            commands::attachment_exists,
            commands::set_local_attachment,
            commands::read_attachment,
            commands::export_project_archive,
            commands::publication_request,
            commands::save_publication_pdf,
            commands::take_pending_open_archives,
            commands::dismiss_open_archive,
            commands::preview_project_archive,
            commands::import_project_archive,
            commands::import_project_archive_as_copy,
            commands::export_project_gedcom,
            commands::import_project_gedcom,
            commands::create_manual_snapshot,
            commands::connect_github,
            commands::get_github_connection,
            commands::preview_github_project_import,
            commands::apply_github_project_import,
            commands::preview_github_sync,
            commands::apply_github_sync,
            runtime::runtime_capabilities,
            runtime::system_locale,
            ai_tools::get_ai_tools_status,
            ai_tools::preview_ai_tools_change,
            ai_tools::apply_ai_tools_change,
            external_links::open_external_url,
        ])
        .build(tauri::generate_context!())
        .expect("error while building Branchloom")
        .run(|_app_handle, _event| {
            #[cfg(any(target_os = "macos", target_os = "ios"))]
            if let tauri::RunEvent::Opened { urls } = _event {
                open_archive::handle_opened_urls(_app_handle, urls);
            }
        });
}
