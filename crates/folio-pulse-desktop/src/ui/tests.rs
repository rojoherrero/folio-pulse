use super::file_dialog::run_in_tokio;

#[test]
fn tokio_runtime_helper_runs_async_future() {
    let value = run_in_tokio(async { 42usize }).unwrap();
    assert_eq!(value, 42);
}
