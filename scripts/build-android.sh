#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
NDK="${ANDROID_NDK_HOME:-${ANDROID_NDK_ROOT:-}}"
if [[ -z "$NDK" ]]; then
  echo "Set ANDROID_NDK_HOME to an Android NDK r27+ directory" >&2
  exit 1
fi

API=29
MAX_PAGE_SIZE=16384

case "$(uname -s)" in
  Linux) HOST=linux-x86_64 ;;
  Darwin) HOST=darwin-x86_64 ;;
  MINGW* | MSYS* | CYGWIN*) HOST=windows-x86_64 ;;
  *)
    echo "Unsupported host: $(uname -s)" >&2
    exit 1
    ;;
esac

TOOLCHAIN="$NDK/toolchains/llvm/prebuilt/$HOST"
if [[ ! -d "$TOOLCHAIN" ]]; then
  echo "NDK toolchain not found at $TOOLCHAIN" >&2
  exit 1
fi

TARGETS=("$@")
if [[ ${#TARGETS[@]} -eq 0 ]]; then
  # arm64 for devices, x86_64 for the emulator.
  TARGETS=(aarch64-linux-android x86_64-linux-android)
fi

cd "$ROOT"

for TARGET in "${TARGETS[@]}"; do
  UPPER="$(echo "$TARGET" | tr 'a-z-' 'A-Z_')"
  LINKER="$TOOLCHAIN/bin/clang"
  if [[ "$HOST" == windows-* ]]; then
    LINKER="$LINKER.exe"
  fi

  # NDK r28+ rejects unversioned target triples in C dependencies, and 16 KiB
  # page devices need every PT_LOAD segment aligned to at least 16 KiB.
  export "CARGO_TARGET_${UPPER}_LINKER=$LINKER"
  export "CARGO_TARGET_${UPPER}_RUSTFLAGS=-C link-arg=--target=$TARGET$API -C link-arg=--sysroot=$TOOLCHAIN/sysroot -C link-arg=-Wl,-z,max-page-size=$MAX_PAGE_SIZE"
  export "CC_${TARGET//-/_}=$LINKER"
  export "CFLAGS_${TARGET//-/_}=--target=$TARGET$API"
  export "AR_${TARGET//-/_}=$TOOLCHAIN/bin/llvm-ar"

  echo "building $TARGET (API $API, max-page-size $MAX_PAGE_SIZE)"
  cargo build -p portal-core -p portal-uniffi --target "$TARGET" --release

  LIB="target/$TARGET/release/libportal_uniffi.so"
  if [[ -f "$LIB" ]]; then
    while read -r align; do
      if (( align < MAX_PAGE_SIZE )); then
        echo "$LIB: PT_LOAD alignment $align is below $MAX_PAGE_SIZE" >&2
        exit 1
      fi
    done < <(readelf -lW "$LIB" | awk '/^  LOAD/ {print $NF}')
    echo "$LIB: 16 KiB page alignment ok"
  fi
done
