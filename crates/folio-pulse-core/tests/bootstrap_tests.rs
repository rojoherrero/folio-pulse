use folio_pulse_core::bootstrap::{build_sqlite_portfolio_service, build_sqlite_runtime};
use folio_pulse_core::infra::sqlite::db::SqliteDatabase;

#[test]
fn builds_service_over_in_memory_sqlite_and_loads_empty_dashboard() {
    let db = SqliteDatabase::open_in_memory().expect("in-memory sqlite");
    let service = build_sqlite_portfolio_service(db);
    let data = service.load_dashboard().expect("load dashboard");
    assert!(data.assets.is_empty());
    assert!(data.transactions.is_empty());
}

#[test]
fn builds_shared_runtime_with_portfolio_service_and_sync_store() {
    let db = SqliteDatabase::open_in_memory().expect("in-memory sqlite");
    let runtime = build_sqlite_runtime(db);
    let (identity, _) = runtime.sync_store.load_identity().expect("sync identity");
    assert!(!identity.device_id.is_empty());
    let data = runtime.portfolio.load_dashboard().expect("load dashboard");
    assert!(data.assets.is_empty());
}
