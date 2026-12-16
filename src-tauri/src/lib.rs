mod commands;
mod db;
mod media_server;
mod models;
mod sidecar;

use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let data_dir = app.path().app_data_dir()?;
            let database = db::open(&data_dir).map_err(|e| e.to_string())?;
            app.manage(database);
            media_server::start(data_dir);
            commands::queue::start_worker(app.handle().clone());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::open_url::open_url,
            commands::channels::add_channel,
            commands::channels::refresh_channel,
            commands::channels::list_channels,
            commands::channels::remove_channel,
            commands::channels::reorder_channels,
            commands::channels::list_videos,
            commands::channels::fetch_video_meta,
            commands::instagram::fetch_more_channel,
            commands::instagram::cancel_ig_ingest,
            commands::download::download_video,
            commands::local_import::import_local_files,
            commands::download::extract_frames,
            commands::download::preview_url,
            commands::drafts::list_drafts,
            commands::drafts::create_draft,
            commands::drafts::save_draft,
            commands::drafts::delete_draft,
            commands::drafts::delete_drafts,
            commands::drafts::reorder_drafts,
            commands::drafts::set_draft_thumbnail,
            commands::auth::connect_destination,
            commands::auth::list_destinations,
            commands::auth::refresh_destination,
            commands::auth::disconnect_destination,
            commands::auth::set_default_destination,
            commands::auth::reorder_destinations,
            commands::queue::list_queue,
            commands::queue::enqueue_draft,
            commands::queue::post_now,
            commands::queue::remove_queue_item,
            commands::queue::retry_queue_item,
            commands::queue::retry_queue_comment,
            commands::queue::reorder_queue,
            commands::queue::bulk_enqueue_drafts,
            commands::queue::queue_stats,
            commands::queue::clear_queued,
            commands::settings::get_settings,
            commands::settings::save_settings,
            commands::settings::update_yt_dlp,
            commands::settings::update_gallery_dl,
            commands::update::app_version,
            commands::update::check_for_update,
            commands::update::download_and_install_update,
            commands::video_edit::draft_media_info,
            commands::video_edit::apply_video_edit,
            commands::video_edit::reset_video_edit,
            commands::video_edit::convert_draft_to_shorts,
        ])
        .run(tauri::generate_context!())
        .expect("error while running instant-yt");
}
