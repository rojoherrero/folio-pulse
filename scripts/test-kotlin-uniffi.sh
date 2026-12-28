#!/usr/bin/env bash
# End-to-end Rust-to-Kotlin UniFFI verification runner on the host JVM.
# Builds the host `folio-pulse-uniffi` cdylib, generates Kotlin bindings,
# verifies parity with Android bindings when present, compiles with `-Werror`,
# seeds an isolated SQLite fixture, and runs `FolioPulseCoreFfiTest.kt`.

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"
# shellcheck source=lib/kotlin-toolchain.sh
source "${SCRIPT_DIR}/lib/kotlin-toolchain.sh"

PROFILE="debug"
OUT_DIR="${REPO_ROOT}/target/kotlin-uniffi-test"
ANDROID_OUT_DIR="${REPO_ROOT}/target/android-uniffi"
TOOLS_DIR="${XDG_CACHE_HOME:-${HOME}/.cache}/folio-pulse/kotlin-uniffi-tools"
KOTLINC_ARG=""
JNA_JAR_ARG=""
USE_LOCKED=0
USE_OFFLINE=0
CHECK_ONLY=0
TMP_TEST_DIR=""

usage() {
    cat <<'EOF'
Usage: scripts/test-kotlin-uniffi.sh [OPTIONS]

Run end-to-end Kotlin/JVM FFI tests against the compiled `folio-pulse-uniffi` library.

Options:
  --profile <debug|release>   Cargo build profile (default: debug)
  --out-dir <path>            Output dir for generated Kotlin & JARs (default: target/kotlin-uniffi-test)
  --android-out-dir <path>    Android UniFFI output dir for parity diff (default: target/android-uniffi)
  --tools-dir <path>          Cache dir for pinned Kotlin/JNA tools
  --kotlinc <path>            Explicit kotlinc binary override
  --jna-jar <path>            Explicit JNA JAR override
  --locked                    Pass --locked to Cargo commands
  --offline                   Pass --offline to Cargo and disallow downloads
  --check                     Verify JVM, Cargo, Kotlin, and JNA prerequisites only
  -h, --help                  Show this help message and exit
EOF
}

parse_args() {
    while [[ $# -gt 0 ]]; do
        case "$1" in
            --profile)         [[ $# -ge 2 ]] || die_kt "--profile requires a value."; PROFILE="$2"; shift 2 ;;
            --out-dir)         [[ $# -ge 2 ]] || die_kt "--out-dir requires a value."; OUT_DIR="$2"; shift 2 ;;
            --android-out-dir) [[ $# -ge 2 ]] || die_kt "--android-out-dir requires a value."; ANDROID_OUT_DIR="$2"; shift 2 ;;
            --tools-dir)       [[ $# -ge 2 ]] || die_kt "--tools-dir requires a value."; TOOLS_DIR="$2"; shift 2 ;;
            --kotlinc)         [[ $# -ge 2 ]] || die_kt "--kotlinc requires a value."; KOTLINC_ARG="$2"; shift 2 ;;
            --jna-jar)         [[ $# -ge 2 ]] || die_kt "--jna-jar requires a value."; JNA_JAR_ARG="$2"; shift 2 ;;
            --locked)          USE_LOCKED=1; shift ;;
            --offline)         USE_OFFLINE=1; shift ;;
            --check)           CHECK_ONLY=1; shift ;;
            -h|--help)         usage; exit 0 ;;
            *)                 die_kt "Unknown argument '$1'. Run with --help for usage." ;;
        esac
    done

    [[ "${PROFILE}" == "debug" || "${PROFILE}" == "release" ]] \
        || die_kt "Invalid --profile '${PROFILE}' (expected debug or release)."
}

compute_buy_date_utc() {
    if date -u -d '10 days ago' +%Y-%m-%d >/dev/null 2>&1; then
        date -u -d '10 days ago' +%Y-%m-%d
    elif command -v python3 >/dev/null 2>&1; then
        python3 -c 'import datetime as dt; print((dt.datetime.now(dt.timezone.utc).date() - dt.timedelta(days=10)).isoformat())'
    else
        die_kt "Unable to compute UTC date 10 days ago (need GNU date or python3)."
    fi
}

cleanup() {
    if [[ -n "${TMP_TEST_DIR}" && -d "${TMP_TEST_DIR}" ]]; then
        rm -rf "${TMP_TEST_DIR}"
    fi
}

main() {
    parse_args "$@"
    command -v java >/dev/null 2>&1 || die_kt "java not found on PATH."
    command -v cargo >/dev/null 2>&1 || die_kt "cargo not found on PATH."

    local java_major kotlinc_bin stdlib_jar jna_jar
    java_major="$(detect_java_major)"
    kotlinc_bin="$(resolve_kotlinc "${KOTLINC_ARG}" "${TOOLS_DIR}" "${USE_OFFLINE}")"
    stdlib_jar="$(resolve_kotlin_stdlib_jar "${kotlinc_bin}")"
    jna_jar="$(resolve_jna_jar "${JNA_JAR_ARG}" "${TOOLS_DIR}" "${USE_OFFLINE}")"

    log_kt "Java OK: major ${java_major} ($(command -v java))"
    log_kt "kotlinc OK: ${kotlinc_bin}"
    log_kt "JNA OK: ${jna_jar}"
    if (( CHECK_ONLY == 1 )); then
        log_kt "Preflight check passed."
        exit 0
    fi

    local cargo_extra_args=()
    (( USE_LOCKED == 1 )) && cargo_extra_args+=(--locked)
    (( USE_OFFLINE == 1 )) && cargo_extra_args+=(--offline)
    local profile_args=()
    [[ "${PROFILE}" == "release" ]] && profile_args+=(--release)

    local host_target_dir="${REPO_ROOT}/target/${PROFILE}"
    local host_lib="${host_target_dir}/$(host_cdylib_filename)"

    mkdir -p "${OUT_DIR}/kotlin"
    OUT_DIR="$(cd "${OUT_DIR}" && pwd)"

    log_kt "Building host ${KT_CRATE_NAME} (${PROFILE})..."
    CARGO_PROFILE_RELEASE_STRIP=none cargo build \
        --manifest-path "${REPO_ROOT}/Cargo.toml" \
        --package "${KT_CRATE_NAME}" "${profile_args[@]}" "${cargo_extra_args[@]}"
    [[ -s "${host_lib}" ]] || die_kt "Expected host library not found at ${host_lib}."

    log_kt "Generating Kotlin bindings from ${host_lib}..."
    rm -rf "${OUT_DIR}/kotlin/${KT_PKG_PATH}"
    cargo run \
        --manifest-path "${REPO_ROOT}/Cargo.toml" \
        --package "${KT_CRATE_NAME}" --features bindgen-cli --bin uniffi-bindgen \
        "${cargo_extra_args[@]}" -- \
        generate --library "${host_lib}" --language kotlin --no-format --out-dir "${OUT_DIR}/kotlin"

    local host_kt="${OUT_DIR}/kotlin/${KT_PKG_PATH}/${KT_FILE}"
    local android_kt="${ANDROID_OUT_DIR}/kotlin/${KT_PKG_PATH}/${KT_FILE}"
    if [[ -f "${android_kt}" ]]; then
        log_kt "Checking byte-for-byte parity with Android bindings (${android_kt})..."
        diff -u "${android_kt}" "${host_kt}" || die_kt "Generated Kotlin bindings differ from Android bindings."
        log_kt "Bindings parity OK (zero diff)."
    else
        log_kt "Android bindings not found at ${android_kt}; skipping parity diff."
    fi

    log_kt "Compiling generated Kotlin bindings..."
    "${kotlinc_bin}" -jvm-target 17 -cp "${jna_jar}" -d "${OUT_DIR}/bindings.jar" "${host_kt}"

    local test_src="${REPO_ROOT}/crates/folio-pulse-uniffi/tests/kotlin/FolioPulseCoreFfiTest.kt"
    [[ -f "${test_src}" ]] || die_kt "Kotlin FFI test source not found: ${test_src}"

    log_kt "Compiling Kotlin FFI test suite with -Werror..."
    "${kotlinc_bin}" -jvm-target 17 -Werror -cp "${OUT_DIR}/bindings.jar:${jna_jar}" \
        -d "${OUT_DIR}/ffi-tests.jar" "${test_src}"

    TMP_TEST_DIR="$(mktemp -d -t folio-pulse-kotlin-ffi.XXXXXX)"
    trap cleanup EXIT

    local dca_date buy_date fresh_root seeded_db seeded_keys
    dca_date="$(date -u +%Y-%m-%d)"
    buy_date="$(compute_buy_date_utc)"
    fresh_root="${TMP_TEST_DIR}/fresh"
    seeded_db="${TMP_TEST_DIR}/seeded/folio_pulse.db"
    seeded_keys="${TMP_TEST_DIR}/seeded/keys"

    log_kt "Seeding offline SQLite fixture (buy_date=${buy_date}, dca_date=${dca_date})..."
    cargo run \
        --manifest-path "${REPO_ROOT}/Cargo.toml" \
        --package "${KT_CRATE_NAME}" --example seed_ffi_fixture \
        "${cargo_extra_args[@]}" -- "${seeded_db}" "${buy_date}" "${dca_date}"

    local java_flags=()
    if (( java_major >= 24 )); then
        java_flags+=(--enable-native-access=ALL-UNNAMED)
    fi

    log_kt "Running end-to-end JVM Kotlin FFI tests..."
    java "${java_flags[@]}" \
        "-Djna.library.path=${host_target_dir}" \
        -cp "${OUT_DIR}/ffi-tests.jar:${OUT_DIR}/bindings.jar:${jna_jar}:${stdlib_jar}" \
        FolioPulseCoreFfiTestKt \
        "${fresh_root}" "${seeded_db}" "${seeded_keys}" "${buy_date}" "${dca_date}"
}

main "$@"
