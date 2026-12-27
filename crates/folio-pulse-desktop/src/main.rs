mod sync_runtime;
mod ui;
mod worker;

use crate::sync_runtime::DesktopSyncHandle;
use crate::ui::app::FolioPulseApp;
use crate::worker::WorkerHandle;
use folio_pulse_core::bootstrap::open_sqlite_runtime;
use std::path::PathBuf;

fn default_db_path() -> PathBuf {
    dirs::data_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("folio-pulse")
        .join("folio_pulse.db")
}

fn main() -> eframe::Result<()> {
    let db_path = default_db_path();
    let runtime =
        open_sqlite_runtime(&db_path).expect("failed to initialize SQLite database");

    let worker = WorkerHandle::spawn(runtime.portfolio);
    let sync = DesktopSyncHandle::spawn(runtime.sync_store);

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Folio Pulse — EUR Portfolio Tracker")
            .with_inner_size([1240.0, 820.0])
            .with_min_inner_size([920.0, 620.0]),
        ..Default::default()
    };

    eframe::run_native(
        "Folio Pulse",
        options,
        Box::new(move |cc| Ok(Box::new(FolioPulseApp::new(cc, worker, sync, db_path)))),
    )
}
