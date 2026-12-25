use std::future::Future;
use std::path::PathBuf;

/// Executes an `rfd::AsyncFileDialog` future inside a current-thread Tokio runtime,
/// required by `rfd`'s `xdg-portal` + `tokio` backend on Linux.
fn run_in_tokio<F, T>(fut: F) -> Result<T, String>
where
    F: Future<Output = T>,
{
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| format!("Failed to initialize file dialog runtime: {e}"))?;
    Ok(rt.block_on(fut))
}

/// Opens a native OS file chooser to pick a CSV file and returns `(filename, contents)`.
pub fn pick_csv_file() -> Result<Option<(String, String)>, String> {
    let handle = run_in_tokio(
        rfd::AsyncFileDialog::new()
            .set_title("Import Transactions from CSV")
            .add_filter("CSV files", &["csv", "txt"])
            .pick_file(),
    )?;

    let Some(file) = handle else {
        return Ok(None);
    };

    read_csv_path(file.path()).map(Some)
}

pub fn read_csv_path(path: &std::path::Path) -> Result<(String, String), String> {
    let filename = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("import.csv")
        .to_string();
    let content = std::fs::read_to_string(path)
        .map_err(|e| format!("Failed to read '{}': {e}", path.display()))?;
    Ok((filename, content))
}

/// Opens a native OS save dialog and writes CSV content to the chosen path.
pub fn save_csv_file(default_name: &str, content: &str) -> Result<Option<PathBuf>, String> {
    let handle = run_in_tokio(
        rfd::AsyncFileDialog::new()
            .set_title("Save CSV File")
            .set_file_name(default_name)
            .add_filter("CSV files", &["csv"])
            .save_file(),
    )?;

    let Some(file) = handle else {
        return Ok(None);
    };

    let path = file.path().to_path_buf();
    std::fs::write(&path, content)
        .map_err(|e| format!("Failed to write '{}': {e}", path.display()))?;
    Ok(Some(path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokio_runtime_helper_runs_async_future() {
        let value = run_in_tokio(async { 42usize }).unwrap();
        assert_eq!(value, 42);
    }
}
