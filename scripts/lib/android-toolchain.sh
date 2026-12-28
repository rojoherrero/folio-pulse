#!/usr/bin/env bash
# Shared constants and Android NDK / Rust toolchain helpers (sourced by scripts/).

CRATE_NAME="folio-pulse-uniffi"
LIB_NAME="libfolio_pulse_uniffi.so"
KOTLIN_PKG_PATH="uniffi/folio_pulse_uniffi"
KOTLIN_FILE="folio_pulse_uniffi.kt"
MIN_NDK_MAJOR=27
PAGE_SIZE_FLAG="-C link-arg=-Wl,-z,max-page-size=16384"

log() { printf '[android-uniffi] %s\n' "$*"; }
die() { printf '[android-uniffi] ERROR: %s\n' "$*" >&2; exit 1; }

abi_to_rust_target() {
    case "$1" in
        arm64-v8a)   echo "aarch64-linux-android" ;;
        x86_64)      echo "x86_64-linux-android" ;;
        armeabi-v7a) echo "armv7-linux-androideabi" ;;
        x86)         echo "i686-linux-android" ;;
        *)           die "Unsupported Android ABI '$1' (expected arm64-v8a, x86_64, armeabi-v7a, or x86)." ;;
    esac
}

abi_to_elf_machine() {
    case "$1" in
        arm64-v8a)   echo "AArch64" ;;
        x86_64)      echo "Advanced Micro Devices X86-64" ;;
        armeabi-v7a) echo "ARM" ;;
        x86)         echo "Intel 80386" ;;
        *)           die "No ELF machine mapping for ABI '$1'." ;;
    esac
}

parse_android_targets() {
    local csv="$1"
    ABIS=()
    RUST_TARGETS=()
    local raw_abi abi
    IFS=',' read -r -a raw_abis <<< "${csv}"
    for raw_abi in "${raw_abis[@]}"; do
        abi="${raw_abi//[[:space:]]/}"
        [[ -n "${abi}" ]] || continue
        ABIS+=("${abi}")
        RUST_TARGETS+=("$(abi_to_rust_target "${abi}")")
    done
    [[ ${#ABIS[@]} -gt 0 ]] || die "No Android ABIs specified via --targets."
}

append_target_rustflag() {
    local var_name="$1" flag="$2" current="${!1:-}"
    if [[ " ${current} " != *" ${flag} "* ]]; then
        export "${var_name}=${current:+${current} }${flag}"
    fi
}

detect_ndk_candidate() {
    local explicit="${1:-}"
    if [[ -n "${explicit}" ]]; then
        echo "${explicit}"
    elif [[ -n "${ANDROID_NDK_HOME:-}" ]]; then
        echo "${ANDROID_NDK_HOME}"
    elif [[ -n "${ANDROID_NDK_ROOT:-}" ]]; then
        echo "${ANDROID_NDK_ROOT}"
    elif [[ -n "${NDK_HOME:-}" ]]; then
        echo "${NDK_HOME}"
    else
        local sdk_root="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-${HOME}/Android/Sdk}}"
        if [[ -d "${sdk_root}/ndk" ]]; then
            find "${sdk_root}/ndk" -mindepth 1 -maxdepth 1 -type d | sort -V | tail -n 1 || true
        fi
    fi
}

resolve_ndk_home() {
    local candidate
    candidate="$(detect_ndk_candidate "${1:-}")"
    if [[ -z "${candidate}" || ! -f "${candidate}/source.properties" ]]; then
        cat >&2 <<'EOF'
[android-uniffi] ERROR: Android NDK not found (checked --ndk-home, ANDROID_NDK_HOME, ANDROID_NDK_ROOT, NDK_HOME, and $ANDROID_HOME/ndk/*).
Install Android NDK r27c (27.2.12479018) via:
  sdkmanager "ndk;27.2.12479018"
or download from https://developer.android.com/ndk/downloads and export ANDROID_NDK_HOME.
EOF
        exit 1
    fi

    export ANDROID_NDK_HOME="${candidate}"
    NDK_REVISION="$(awk -F= '/^[[:space:]]*Pkg\.Revision[[:space:]]*=/ { gsub(/^[[:space:]]+|[[:space:]]+$/, "", $2); print $2 }' "${ANDROID_NDK_HOME}/source.properties")"
    [[ -n "${NDK_REVISION}" ]] || die "Could not parse Pkg.Revision from ${ANDROID_NDK_HOME}/source.properties."

    local ndk_major="${NDK_REVISION%%.*}"
    [[ "${ndk_major}" =~ ^[0-9]+$ ]] || die "Unexpected Android NDK revision '${NDK_REVISION}'."
    if (( ndk_major < MIN_NDK_MAJOR )); then
        die "Android NDK ${NDK_REVISION} is older than required r${MIN_NDK_MAJOR}+ (needed for 16 KB page-size support)."
    fi
}

# Matches both regular files and symlinks (NDK r27+ ships llvm-strip as a symlink).
find_ndk_tool() {
    local tool="$1" ndk_home="${2:-${ANDROID_NDK_HOME:-}}"
    [[ -n "${ndk_home}" && -d "${ndk_home}/toolchains/llvm/prebuilt" ]] || return 1
    local match
    match="$(find "${ndk_home}/toolchains/llvm/prebuilt" -maxdepth 3 \( -type f -o -type l \) -name "${tool}" 2>/dev/null | head -n 1 || true)"
    [[ -n "${match}" && -x "${match}" ]] && echo "${match}"
}

preflight_android_toolchain() {
    local ndk_arg="${1:-}" platform="$2" profile="$3"
    command -v cargo >/dev/null 2>&1 || die "cargo not found on PATH."
    command -v rustup >/dev/null 2>&1 || die "rustup not found on PATH."
    cargo ndk --version >/dev/null 2>&1 || die "cargo-ndk not found. Install with: cargo install --locked cargo-ndk"
    resolve_ndk_home "${ndk_arg}"

    local installed_targets missing=() target
    installed_targets="$(rustup target list --installed)"
    for target in "${RUST_TARGETS[@]}"; do
        grep -qx "${target}" <<< "${installed_targets}" || missing+=("${target}")
    done
    [[ ${#missing[@]} -eq 0 ]] || die "Missing Rust target(s): ${missing[*]}. Install with: rustup target add ${missing[*]}"

    log "Toolchain OK: $(rustc --version)"
    log "cargo-ndk OK: $(cargo ndk --version)"
    log "Android NDK OK: ${NDK_REVISION} (${ANDROID_NDK_HOME})"
    log "Targets: ${ABIS[*]} (API ${platform}, profile=${profile})"
}
