#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
NDK="${ANDROID_NDK_HOME:-${ANDROID_NDK_ROOT:-}}"
if [[ -z "$NDK" ]]; then
  echo "Set ANDROID_NDK_HOME to an Android NDK r27+ directory" >&2
  exit 1
fi

TOOLCHAIN="$NDK/toolchains/llvm/prebuilt/linux-x86_64"
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$TOOLCHAIN/bin/clang"
export CARGO_TARGET_AARCH64_LINUX_ANDROID_RUSTFLAGS="-C link-arg=--target=aarch64-linux-android29 -C link-arg=--sysroot=$TOOLCHAIN/sysroot"
export CC_aarch64_linux_android="$TOOLCHAIN/bin/clang"
export AR_aarch64_linux_android="$TOOLCHAIN/bin/llvm-ar"

cd "$ROOT"
cargo build -p portal-core -p portal-uniffi --target aarch64-linux-android --release
