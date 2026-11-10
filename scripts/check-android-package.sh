#!/usr/bin/env bash
# Verifies the properties of the Android native package that fail silently
# until a device tries to load the library.
set -euo pipefail

MIN_PAGE_SIZE=16384
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
MODE=""
LIB=""
ABI=""
JNI_LIBS="$ROOT/apps/android/app/src/main/jniLibs"

usage() {
  cat <<'USAGE'
usage: check-android-package.sh --lib <path/to/libportal_uniffi.so> [abi]
       check-android-package.sh --jniLibs [directory]

Checks:
  --lib       ELF machine matches the ABI, every PT_LOAD is >= 16 KiB aligned
  --jniLibs   each built ABI directory contains libportal_uniffi.so

Environment:
  ANDROID_MIN_PAGE_SIZE   minimum PT_LOAD alignment (default 16384)
USAGE
}

case "${ANDROID_MIN_PAGE_SIZE:-}" in
  "") ;;
  *) MIN_PAGE_SIZE="$ANDROID_MIN_PAGE_SIZE" ;;
esac

while [[ $# -gt 0 ]]; do
  case "$1" in
    --lib)
      MODE="lib"
      LIB="${2:-}"
      shift 2 || shift
      if [[ $# -gt 0 && "$1" != --* ]]; then
        ABI="$1"
        shift
      fi
      ;;
    --jniLibs)
      MODE="jniLibs"
      if [[ $# -ge 2 && "$2" != --* ]]; then
        JNI_LIBS="$2"
        shift
      fi
      shift
      ;;
    -h | --help)
      usage
      exit 0
      ;;
    *)
      echo "unknown argument: $1" >&2
      usage >&2
      exit 2
      ;;
  esac
done

fail() {
  echo "package check failed: $*" >&2
  exit 1
}

# Maps an Android ABI directory name to the ELF machine it must contain.
abi_machine() {
  case "$1" in
    arm64-v8a) echo AArch64 ;;
    x86_64) echo X86_64 ;;
    *) fail "unsupported ABI '$1' (expected arm64-v8a or x86_64)" ;;
  esac
}

page_alignment() {
  local lib="$1"
  local abi="${2:-}"
  local machine
  machine="$(readelf -h "$lib" | sed -n 's/^ *Machine: *//p')"
  case "$machine" in
    AArch64) EXPECTED=AArch64 ;;
    *X86-64*) EXPECTED=X86_64 ;;
    *) fail "unexpected ELF machine '$machine' in $lib" ;;
  esac
  echo "abi=$EXPECTED"
  if [[ -n "$abi" ]]; then
    local want
    want="$(abi_machine "$abi")"
    [[ "$EXPECTED" == "$want" ]] || fail "$lib is $EXPECTED but sits under ABI $abi ($want)"
  fi

  local load_count=0
  while read -r align; do
    load_count=$((load_count + 1))
    if (( align < MIN_PAGE_SIZE )); then
      fail "$lib has PT_LOAD alignment $align, below $MIN_PAGE_SIZE"
    fi
  done < <(readelf -lW "$lib" | awk '/^  LOAD/ {print $NF}')
  (( load_count > 0 )) || fail "$lib has no PT_LOAD segments"
  echo "load_segments=$load_count min_page_size=$MIN_PAGE_SIZE"
}

case "$MODE" in
  lib)
    [[ -n "$LIB" ]] || fail "no library path given"
    [[ -f "$LIB" ]] || fail "library not found: $LIB"
    command -v readelf >/dev/null || fail "readelf is required"
    page_alignment "$LIB" "$ABI"
    echo "ok: $LIB"
    ;;
  jniLibs)
    [[ -d "$JNI_LIBS" ]] || fail "jniLibs directory not found: $JNI_LIBS"
    found=0
    for abi in arm64-v8a x86_64; do
      target="$JNI_LIBS/$abi/libportal_uniffi.so"
      if [[ -f "$target" ]]; then
        found=$((found + 1))
        command -v readelf >/dev/null || fail "readelf is required"
        echo "abi_dir=$abi"
        page_alignment "$target" "$abi"
      fi
    done
    (( found > 0 )) || fail "no libportal_uniffi.so under $JNI_LIBS/<abi>/"
    echo "ok: $JNI_LIBS"
    ;;
  *)
    usage >&2
    exit 2
    ;;
esac
