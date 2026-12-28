#!/usr/bin/env bash
# Reproducible Android cross-compilation pipeline for `folio-pulse-uniffi`.
# Orchestrates preflight checks, cargo-ndk builds, uniffi-bindgen Kotlin
# generation, NDK stripping, and artifact verification.

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"
# shellcheck source=lib/android-toolchain.sh
source "${SCRIPT_DIR}/lib/android-toolchain.sh"

OUT_DIR="${REPO_ROOT}/target/android-uniffi"
PROFILE="release"
PLATFORM="${ANDROID_MIN_SDK:-26}"
TARGETS_CSV="arm64-v8a,x86_64"
NDK_HOME_ARG=""
USE_LOCKED=0
USE_OFFLINE=0
CHECK_ONLY=0
SKIP_VERIFY=0

usage() {
    cat <<'EOF'
Usage: scripts/build-android-uniffi.sh [OPTIONS]

Build Android `.so` libraries and Kotlin UniFFI bindings for `folio-pulse-uniffi`.

Options:
  --out-dir <path>           Output directory (default: target/android-uniffi)
  --profile <release|debug>  Cargo build profile (default: release)
  --platform <api>           Android API level / minSdk (default: $ANDROID_MIN_SDK or 26)
  --targets <csv>            Comma-separated ABIs (default: arm64-v8a,x86_64)
                             Supported: arm64-v8a, x86_64, armeabi-v7a, x86
  --ndk-home <path>          Explicit Android NDK directory override
  --locked                   Pass --locked to Cargo commands
  --offline                  Pass --offline to Cargo commands
  --check                    Run toolchain & NDK preflight checks only (no build)
  --skip-verify              Skip post-build ELF and Kotlin binding verification
  -h, --help                 Show this help message and exit

Outputs:
  <out-dir>/jniLibs/<abi>/libfolio_pulse_uniffi.so
  <out-dir>/kotlin/uniffi/folio_pulse_uniffi/folio_pulse_uniffi.kt
EOF
}

parse_args() {
    while [[ $# -gt 0 ]]; do
        case "$1" in
            --out-dir)     [[ $# -ge 2 ]] || die "--out-dir requires a value."; OUT_DIR="$2"; shift 2 ;;
            --profile)     [[ $# -ge 2 ]] || die "--profile requires a value."; PROFILE="$2"; shift 2 ;;
            --platform)    [[ $# -ge 2 ]] || die "--platform requires a value."; PLATFORM="$2"; shift 2 ;;
            --targets)     [[ $# -ge 2 ]] || die "--targets requires a value."; TARGETS_CSV="$2"; shift 2 ;;
            --ndk-home)    [[ $# -ge 2 ]] || die "--ndk-home requires a value."; NDK_HOME_ARG="$2"; shift 2 ;;
            --locked)      USE_LOCKED=1; shift ;;
            --offline)     USE_OFFLINE=1; shift ;;
            --check)       CHECK_ONLY=1; shift ;;
            --skip-verify) SKIP_VERIFY=1; shift ;;
            -h|--help)     usage; exit 0 ;;
            *)             die "Unknown argument '$1'. Run with --help for usage." ;;
        esac
    done

    [[ "${PROFILE}" == "release" || "${PROFILE}" == "debug" ]] || die "Invalid --profile '${PROFILE}' (expected release or debug)."
    [[ "${PLATFORM}" =~ ^[0-9]+$ ]] && (( PLATFORM >= 21 )) || die "Invalid --platform '${PLATFORM}' (expected numeric API level >= 21)."
}

main() {
    parse_args "$@"
    parse_android_targets "${TARGETS_CSV}"
    preflight_android_toolchain "${NDK_HOME_ARG}" "${PLATFORM}" "${PROFILE}"

    if (( CHECK_ONLY == 1 )); then
        log "Preflight check passed."
        exit 0
    fi

    local cargo_extra_args=()
    (( USE_LOCKED == 1 )) && cargo_extra_args+=(--locked)
    (( USE_OFFLINE == 1 )) && cargo_extra_args+=(--offline)

    local ndk_target_args=() abi
    for abi in "${ABIS[@]}"; do
        rm -f "${OUT_DIR}/jniLibs/${abi}/${LIB_NAME}"
        ndk_target_args+=(-t "${abi}")
    done
    mkdir -p "${OUT_DIR}/jniLibs" "${OUT_DIR}/kotlin"
    OUT_DIR="$(cd "${OUT_DIR}" && pwd)"

    # Scope 16 KB page-size linker flags to Android targets only (do not touch global RUSTFLAGS).
    local target rustflag_var
    for target in "${RUST_TARGETS[@]}"; do
        if [[ "${target}" == "aarch64-linux-android" || "${target}" == "x86_64-linux-android" ]]; then
            rustflag_var="CARGO_TARGET_$(tr '[:lower:]-' '[:upper:]_' <<< "${target}")_RUSTFLAGS"
            append_target_rustflag "${rustflag_var}" "${PAGE_SIZE_FLAG}"
        fi
    done

    local profile_args=()
    [[ "${PROFILE}" == "release" ]] && profile_args+=(--release)

    cd "${REPO_ROOT}"

    log "Building ${LIB_NAME} via cargo-ndk..."
    # Keep release symbols until after uniffi-bindgen reads UNIFFI_META_* (Cargo.toml sets strip = true).
    CARGO_PROFILE_RELEASE_STRIP=none cargo ndk \
        --platform "${PLATFORM}" "${ndk_target_args[@]}" \
        --output-dir "${OUT_DIR}/jniLibs" \
        --manifest-path "${REPO_ROOT}/Cargo.toml" \
        build \
        --package "${CRATE_NAME}" "${profile_args[@]}" "${cargo_extra_args[@]}"

    local bindgen_so="${OUT_DIR}/jniLibs/${ABIS[0]}/${LIB_NAME}"
    [[ -s "${bindgen_so}" ]] || die "Expected built library not found at ${bindgen_so}."

    log "Generating Kotlin bindings via workspace uniffi-bindgen from ${bindgen_so}..."
    rm -rf "${OUT_DIR}/kotlin/${KOTLIN_PKG_PATH}"
    cargo run \
        --manifest-path "${REPO_ROOT}/Cargo.toml" \
        --package "${CRATE_NAME}" --features bindgen-cli --bin uniffi-bindgen \
        "${cargo_extra_args[@]}" -- \
        generate --library "${bindgen_so}" --language kotlin --no-format --out-dir "${OUT_DIR}/kotlin"

    if [[ "${PROFILE}" == "release" ]]; then
        local strip_bin
        strip_bin="$(find_ndk_tool llvm-strip || true)"
        [[ -n "${strip_bin}" ]] || die "NDK llvm-strip not found under ${ANDROID_NDK_HOME}."
        log "Stripping release artifacts with ${strip_bin}..."
        for abi in "${ABIS[@]}"; do
            "${strip_bin}" --strip-unneeded "${OUT_DIR}/jniLibs/${abi}/${LIB_NAME}"
        done
    fi

    if (( SKIP_VERIFY == 0 )); then
        "${SCRIPT_DIR}/verify-android-uniffi.sh" \
            --out-dir "${OUT_DIR}" \
            --targets "${TARGETS_CSV}" \
            --ndk-home "${ANDROID_NDK_HOME}"
    fi

    log "Build complete. Output directory: ${OUT_DIR}"
}

main "$@"
