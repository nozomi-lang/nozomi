#!/bin/sh
# For the first release: there is nothing to download yet. The README says how to
# build Nozomi from source.
set -eu

REPO="nozomi-lang/nozomi"
INSTALL_DIR="${NOZOMI_INSTALL_DIR:-${HOME}/.local/bin}"
MIN_RUSTC_MINOR=85
MIN_RUSTC_MINOR_FOR_ALL=95

err() {
  printf 'error: %s\n' "$1" >&2
  exit 1
}

need_cmd() {
  command -v "$1" >/dev/null 2>&1 || err "missing required command: $1"
}

detect_target() {
  os=$(uname -s)
  arch=$(uname -m)
  case "$os" in
    Linux)
      case "$arch" in
        x86_64|amd64) printf '%s\n' "x86_64-unknown-linux-gnu" ;;
        aarch64|arm64) printf '%s\n' "aarch64-unknown-linux-gnu" ;;
        *) err "unsupported Linux architecture: $arch" ;;
      esac
      ;;
    Darwin)
      case "$arch" in
        arm64|aarch64) printf '%s\n' "aarch64-apple-darwin" ;;
        x86_64) printf '%s\n' "x86_64-apple-darwin" ;;
        *) err "unsupported macOS architecture: $arch" ;;
      esac
      ;;
    *)
      err "unsupported operating system: $os"
      ;;
  esac
}

sha256_file() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1" | awk '{print $1}'
  elif command -v shasum >/dev/null 2>&1; then
    shasum -a 256 "$1" | awk '{print $1}'
  else
    err "cannot verify checksum: neither sha256sum nor shasum is available"
  fi
}

lookup_checksum() {
  sums_file=$1
  archive_name=$2
  awk -v target="$archive_name" '
    {
      name = $2
      sub(/^\*/, "", name)
      if (name == target) {
        print $1
        exit 0
      }
    }
  ' "$sums_file"
}

print_rustc_help() {
  printf 'Nozomi can download Rust by itself, into a folder of its own. It asks when a\n'
  printf 'program needs it. To do it now:\n'
  printf '  nozomi toolchain install\n'
}

check_rustc() {
  if ! command -v rustc >/dev/null 2>&1; then
    printf '\nNote: `rustc` was not found on PATH.\n'
    printf '`nozomi build` (and `nozomi run` for async, `par for`, and Rust crates)\n'
    printf 'needs rustc 1.%d or newer.\n' "$MIN_RUSTC_MINOR"
    print_rustc_help
    return
  fi

  version_line=$(rustc --version 2>/dev/null || true)
  if [ -z "$version_line" ]; then
    printf '\nNote: `rustc` is on PATH, but no working toolchain is configured.\n'
    printf '`nozomi build` needs rustc 1.%d or newer.\n' "$MIN_RUSTC_MINOR"
    print_rustc_help
    return
  fi
  version=$(printf '%s\n' "$version_line" | awk '{print $2}' | cut -d- -f1)
  major=$(printf '%s\n' "$version" | cut -d. -f1)
  minor=$(printf '%s\n' "$version" | cut -d. -f2)

  case "$major:$minor" in
    1:[0-9]*)
      if [ "$minor" -lt "$MIN_RUSTC_MINOR" ]; then
        printf '\nNote: found `rustc` %s, but `nozomi build` needs 1.%d or newer.\n' "$version" "$MIN_RUSTC_MINOR"
        print_rustc_help
      elif [ "$minor" -lt "$MIN_RUSTC_MINOR_FOR_ALL" ]; then
        printf '\nNote: found `rustc` %s, which `nozomi build` works with.\n' "$version"
        printf 'SIMD types and Rust crates need 1.%d or newer.\n' "$MIN_RUSTC_MINOR_FOR_ALL"
        print_rustc_help
      fi
      ;;
    *)
      printf '\nNote: could not determine `rustc` version from `%s`.\n' "$version_line"
      printf '`nozomi build` needs rustc 1.%d or newer.\n' "$MIN_RUSTC_MINOR"
      print_rustc_help
      ;;
  esac
}

main() {
  need_cmd curl
  need_cmd tar

  target=$(detect_target)
  archive="nozomi-${target}.tar.gz"

  if [ -n "${NOZOMI_DOWNLOAD_BASE:-}" ]; then
    base=$(printf '%s' "$NOZOMI_DOWNLOAD_BASE" | sed 's:/*$::')
  elif [ -n "${NOZOMI_VERSION:-}" ]; then
    base="https://github.com/${REPO}/releases/download/${NOZOMI_VERSION}"
  else
    base="https://github.com/${REPO}/releases/latest/download"
  fi

  tmpdir=$(mktemp -d)
  trap 'rm -rf "$tmpdir"' EXIT INT TERM

  printf 'Downloading %s...\n' "$archive"
  curl -fsSL "${base}/${archive}" -o "${tmpdir}/${archive}" || err "failed to download ${base}/${archive}. If there is no release yet, build from source: https://github.com/${REPO}#install"
  curl -fsSL "${base}/SHA256SUMS" -o "${tmpdir}/SHA256SUMS" || err "failed to download ${base}/SHA256SUMS"

  expected=$(lookup_checksum "${tmpdir}/SHA256SUMS" "$archive")
  [ -n "$expected" ] || err "no checksum entry for ${archive} in SHA256SUMS"

  actual=$(sha256_file "${tmpdir}/${archive}")
  if [ "$actual" != "$expected" ]; then
    err "checksum mismatch for ${archive}: expected ${expected}, got ${actual}"
  fi

  tar -xzf "${tmpdir}/${archive}" -C "$tmpdir" nozomi
  mkdir -p "$INSTALL_DIR"
  cp "${tmpdir}/nozomi" "${INSTALL_DIR}/nozomi.tmp.$$"
  chmod 755 "${INSTALL_DIR}/nozomi.tmp.$$"
  mv "${INSTALL_DIR}/nozomi.tmp.$$" "${INSTALL_DIR}/nozomi"

  printf 'Installed nozomi to %s/nozomi\n' "$INSTALL_DIR"

  case ":${PATH:-}:" in
    *":${INSTALL_DIR}:"*) ;;
    *)
      printf '\nAdd %s to your PATH to run `nozomi` directly:\n' "$INSTALL_DIR"
      printf '  export PATH="%s:$PATH"\n' "$INSTALL_DIR"
      ;;
  esac

  check_rustc
}

main "$@"
