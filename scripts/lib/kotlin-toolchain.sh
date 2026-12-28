#!/usr/bin/env bash
# Shared constants and JVM / Kotlin / JNA toolchain helpers (sourced by scripts/).

KOTLIN_VERSION="2.5.0"
KOTLIN_ZIP_SHA256="eed3e0c994d7588d27f74e80c5623a97118006d78ed2c5bb756af97903815a27"
KOTLIN_ZIP_URL="https://github.com/JetBrains/kotlin/releases/download/v${KOTLIN_VERSION}/kotlin-compiler-${KOTLIN_VERSION}.zip"

JNA_VERSION="5.18.1"
JNA_JAR_SHA256="260c4b1e22b1db9e110ee441c4f13ce115f841fa48c41d78750986214b395557"
JNA_JAR_URL="https://repo1.maven.org/maven2/net/java/dev/jna/jna/${JNA_VERSION}/jna-${JNA_VERSION}.jar"

KT_CRATE_NAME="folio-pulse-uniffi"
KT_PKG_PATH="uniffi/folio_pulse_uniffi"
KT_FILE="folio_pulse_uniffi.kt"

log_kt() { printf '[kotlin-uniffi] %s\n' "$*"; }
die_kt() { printf '[kotlin-uniffi] ERROR: %s\n' "$*" >&2; exit 1; }

verify_sha256() {
    local file="$1" expected="$2" actual
    if command -v sha256sum >/dev/null 2>&1; then
        actual="$(sha256sum "${file}" | awk '{print $1}')"
    elif command -v shasum >/dev/null 2>&1; then
        actual="$(shasum -a 256 "${file}" | awk '{print $1}')"
    else
        die_kt "Neither sha256sum nor shasum found to verify ${file}."
    fi
    if [[ "${actual}" != "${expected}" ]]; then
        die_kt "SHA-256 mismatch for ${file}: expected ${expected}, got ${actual}."
    fi
}

download_verified_file() {
    local url="$1" dest="$2" expected_sha="$3"
    command -v curl >/dev/null 2>&1 || die_kt "curl not found (needed to download ${url})."
    mkdir -p "$(dirname "${dest}")"
    local tmp="${dest}.part.$$"
    log_kt "Downloading ${url}..."
    if ! curl -fsSL -o "${tmp}" "${url}"; then
        rm -f "${tmp}"
        die_kt "Failed to download ${url}."
    fi
    verify_sha256 "${tmp}" "${expected_sha}"
    mv -f "${tmp}" "${dest}"
}

detect_java_major() {
    local version_line version_token major
    version_line="$(java -version 2>&1 | head -n 1 || true)"
    version_token="$(sed -n 's/.*version "\([^"]*\)".*/\1/p' <<< "${version_line}")"
    [[ -n "${version_token}" ]] || die_kt "Unable to parse Java version from: ${version_line}"
    if [[ "${version_token}" == 1.* ]]; then
        major="$(cut -d. -f2 <<< "${version_token}")"
    else
        major="$(cut -d. -f1 <<< "${version_token}")"
    fi
    [[ "${major}" =~ ^[0-9]+$ ]] || die_kt "Unexpected Java major version '${major}'."
    echo "${major}"
}

host_cdylib_filename() {
    case "$(uname -s)" in
        Linux)  echo "libfolio_pulse_uniffi.so" ;;
        Darwin) echo "libfolio_pulse_uniffi.dylib" ;;
        *)      die_kt "Unsupported host OS '$(uname -s)' for JVM FFI test runner." ;;
    esac
}

resolve_kotlinc() {
    local explicit="${1:-}" tools_dir="$2" offline="$3"
    if [[ -n "${explicit}" ]]; then
        [[ -x "${explicit}" ]] || die_kt "--kotlinc path '${explicit}' is not executable."
        echo "${explicit}"
        return 0
    fi
    if [[ -n "${KOTLINC:-}" ]]; then
        [[ -x "${KOTLINC}" ]] || die_kt "KOTLINC='${KOTLINC}' is not executable."
        echo "${KOTLINC}"
        return 0
    fi
    if command -v kotlinc >/dev/null 2>&1; then
        command -v kotlinc
        return 0
    fi

    local sdkman_kotlinc="${SDKMAN_DIR:-${HOME}/.sdkman}/candidates/kotlin/current/bin/kotlinc"
    if [[ -x "${sdkman_kotlinc}" ]]; then
        echo "${sdkman_kotlinc}"
        return 0
    fi

    local cached_nested="${tools_dir}/kotlinc-${KOTLIN_VERSION}/kotlinc/bin/kotlinc"
    local cached_flat="${tools_dir}/kotlinc-${KOTLIN_VERSION}/bin/kotlinc"
    if [[ -x "${cached_nested}" ]]; then
        echo "${cached_nested}"
        return 0
    fi
    if [[ -x "${cached_flat}" ]]; then
        echo "${cached_flat}"
        return 0
    fi

    if (( offline == 1 )); then
        die_kt "kotlinc not found on PATH or in ${tools_dir} (running with --offline)."
    fi
    command -v unzip >/dev/null 2>&1 || die_kt "unzip not found (needed to extract Kotlin compiler)."
    local zip_path="${tools_dir}/kotlin-compiler-${KOTLIN_VERSION}.zip"
    if [[ ! -f "${zip_path}" ]]; then
        download_verified_file "${KOTLIN_ZIP_URL}" "${zip_path}" "${KOTLIN_ZIP_SHA256}"
    else
        verify_sha256 "${zip_path}" "${KOTLIN_ZIP_SHA256}"
    fi
    mkdir -p "${tools_dir}/kotlinc-${KOTLIN_VERSION}"
    unzip -q -o "${zip_path}" -d "${tools_dir}/kotlinc-${KOTLIN_VERSION}"
    [[ -x "${cached_nested}" ]] || die_kt "Expected kotlinc binary not found at ${cached_nested} after extraction."
    echo "${cached_nested}"
}

resolve_kotlin_stdlib_jar() {
    local kotlinc_bin="$1"
    local real_bin bin_dir kt_home stdlib_jar
    real_bin="$(readlink -f "${kotlinc_bin}" 2>/dev/null || echo "${kotlinc_bin}")"
    bin_dir="$(cd "$(dirname "${real_bin}")" && pwd)"
    kt_home="$(cd "${bin_dir}/.." && pwd)"
    stdlib_jar="${kt_home}/lib/kotlin-stdlib.jar"
    [[ -f "${stdlib_jar}" ]] || die_kt "kotlin-stdlib.jar not found at ${stdlib_jar}."
    echo "${stdlib_jar}"
}

resolve_jna_jar() {
    local explicit="${1:-}" tools_dir="$2" offline="$3"
    if [[ -n "${explicit}" ]]; then
        [[ -f "${explicit}" ]] || die_kt "--jna-jar path '${explicit}' does not exist."
        echo "${explicit}"
        return 0
    fi
    if [[ -n "${JNA_JAR:-}" ]]; then
        [[ -f "${JNA_JAR}" ]] || die_kt "JNA_JAR='${JNA_JAR}' does not exist."
        echo "${JNA_JAR}"
        return 0
    fi

    local cached_jar="${tools_dir}/jna-${JNA_VERSION}.jar"
    if [[ -f "${cached_jar}" ]]; then
        verify_sha256 "${cached_jar}" "${JNA_JAR_SHA256}"
        echo "${cached_jar}"
        return 0
    fi
    if (( offline == 1 )); then
        die_kt "jna-${JNA_VERSION}.jar not found at ${cached_jar} (running with --offline)."
    fi
    download_verified_file "${JNA_JAR_URL}" "${cached_jar}" "${JNA_JAR_SHA256}"
    echo "${cached_jar}"
}
