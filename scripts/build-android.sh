#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
ROOT="$(pwd)"
export CC_aarch64_linux_android="$ROOT/scripts/android-aarch64-clang.sh"
export CXX_aarch64_linux_android="$ROOT/scripts/android-aarch64-clang.sh"
export AR_aarch64_linux_android="$(command -v llvm-ar || command -v ar)"
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$ROOT/scripts/android-aarch64-clang.sh"
cargo build --manifest-path rust/Cargo.toml -p secretvault-jni --target aarch64-linux-android --release
mkdir -p android/app/src/main/jniLibs/arm64-v8a
cp rust/target/aarch64-linux-android/release/libsecretvault_jni.so android/app/src/main/jniLibs/arm64-v8a/libsecretvault_jni.so
ls -lh android/app/src/main/jniLibs/arm64-v8a/libsecretvault_jni.so
