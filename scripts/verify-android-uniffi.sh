#!/usr/bin/env bash
# Standalone verifier for Android `.so` artifacts and Kotlin UniFFI bindings.
# Checks ELF architecture, DT_NEEDED allowlist (zero OpenSSL / system SQLite),
# 16 KB LOAD segment alignment, exported UniFFI symbols, and Kotlin API tokens.

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"
# shellcheck source=lib/android-toolchain.sh
source "${SCRIPT_DIR}/lib/android-toolchain.sh"

OUT_DIR="${REPO_ROOT}/target/android-uniffi"
TARGETS_CSV="arm64-v8a,x86_64"
NDK_HOME_ARG=""

usage() {
    cat <<'EOF'
Usage: scripts/verify-android-uniffi.sh [OPTIONS]

Verify compiled Android `.so` artifacts and generated Kotlin UniFFI bindings.

Options:
  --out-dir <path>   Output directory to inspect (default: target/android-uniffi)
  --targets <csv>    Comma-separated ABIs (default: arm64-v8a,x86_64)
  --ndk-home <path>  Optional Android NDK directory to prefer NDK llvm-readelf
  -h, --help         Show this help message and exit
EOF
}

parse_args() {
    while [[ $# -gt 0 ]]; do
        case "$1" in
            --out-dir)  [[ $# -ge 2 ]] || die "--out-dir requires a value."; OUT_DIR="$2"; shift 2 ;;
            --targets)  [[ $# -ge 2 ]] || die "--targets requires a value."; TARGETS_CSV="$2"; shift 2 ;;
            --ndk-home) [[ $# -ge 2 ]] || die "--ndk-home requires a value."; NDK_HOME_ARG="$2"; shift 2 ;;
            -h|--help)  usage; exit 0 ;;
            *)          die "Unknown argument '$1'. Run with --help for usage." ;;
        esac
    done
}

resolve_readelf() {
    local ndk_candidate readelf_bin=""
    ndk_candidate="$(detect_ndk_candidate "${NDK_HOME_ARG}")"
    if [[ -n "${ndk_candidate}" ]]; then
        readelf_bin="$(find_ndk_tool llvm-readelf "${ndk_candidate}" || true)"
    fi
    if [[ -z "${readelf_bin}" ]]; then
        readelf_bin="$(command -v readelf || true)"
    fi
    [[ -n "${readelf_bin}" ]] || die "Neither NDK llvm-readelf nor system readelf found."
    echo "${readelf_bin}"
}

verify_so_artifact() {
    local abi="$1" readelf_bin="$2"
    local so_path="${OUT_DIR}/jniLibs/${abi}/${LIB_NAME}"
    local expected_machine
    expected_machine="$(abi_to_elf_machine "${abi}")"

    [[ -s "${so_path}" ]] || die "Missing or empty artifact: ${so_path}"
    local header dyn_syms
    header="$("${readelf_bin}" -h "${so_path}")"
    grep -q "Machine:.*${expected_machine}" <<< "${header}" \
        || die "${so_path}: unexpected ELF machine (expected '${expected_machine}')."

    local needed_raw needed_libs=() lib
    needed_raw="$("${readelf_bin}" -d "${so_path}" | sed -n 's/.*(NEEDED).*Shared library: \[\([^]]*\)\].*/\1/p')"
    while IFS= read -r lib; do
        [[ -n "${lib}" ]] || continue
        needed_libs+=("${lib}")
        [[ "${lib}" =~ (ssl|crypto|openssl|sqlite) ]] \
            && die "${so_path}: forbidden dynamic dependency '${lib}' (must use bundled rusqlite and rustls/ring)."
        case "${lib}" in
            libc.so|libdl.so|libm.so|liblog.so|libandroid.so|libz.so) ;;
            *) die "${so_path}: unexpected DT_NEEDED library '${lib}' outside Android Bionic/NDK allowlist." ;;
        esac
    done <<< "${needed_raw}"

    if [[ "${abi}" == "arm64-v8a" || "${abi}" == "x86_64" ]]; then
        local align
        while IFS= read -r align; do
            [[ -n "${align}" ]] || continue
            (( align >= 16384 )) || die "${so_path}: LOAD segment alignment below 16 KB (0x4000): ${align}"
        done <<< "$("${readelf_bin}" -l -W "${so_path}" | awk '$1 == "LOAD" { print $NF }')"
    fi

    dyn_syms="$("${readelf_bin}" --dyn-syms -W "${so_path}")"
    grep -q "uniffi_folio_pulse_uniffi_" <<< "${dyn_syms}" \
        || die "${so_path}: no exported uniffi_folio_pulse_uniffi_ dynamic symbols found."

    local size_human
    size_human="$(du -h "${so_path}" | awk '{print $1}')"
    log "Verified ${abi}: ${so_path} (${size_human}), DT_NEEDED=[${needed_libs[*]}], 16KB LOAD align OK"
}

verify_kotlin_bindings() {
    local kt_path="${OUT_DIR}/kotlin/${KOTLIN_PKG_PATH}/${KOTLIN_FILE}"
    [[ -s "${kt_path}" ]] || die "Missing or empty Kotlin bindings: ${kt_path}"

    local token
    for token in "package uniffi.folio_pulse_uniffi" "class FolioPulseCore" "FfiDashboardSnapshot" "pairWithQrPayload" "syncWithPeer"; do
        grep -q "${token}" "${kt_path}" || die "${kt_path}: expected token '${token}' not found."
    done

    local size_human
    size_human="$(du -h "${kt_path}" | awk '{print $1}')"
    log "Verified Kotlin bindings: ${kt_path} (${size_human})"
}

main() {
    parse_args "$@"
    parse_android_targets "${TARGETS_CSV}"

    local readelf_bin abi
    readelf_bin="$(resolve_readelf)"
    log "Verifying artifacts with ${readelf_bin}..."
    for abi in "${ABIS[@]}"; do
        verify_so_artifact "${abi}" "${readelf_bin}"
    done
    verify_kotlin_bindings
}

main "$@"
