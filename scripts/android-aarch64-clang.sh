#!/bin/sh
# Build linker/compiler wrapper for aarch64 Android 26+ on this aarch64 host.
NDK=/root/.toolchains/android-sdk/ndk/28.2.13676358
exec clang --target=aarch64-linux-android26 \
  --sysroot="$NDK/toolchains/llvm/prebuilt/linux-x86_64/sysroot" \
  -fuse-ld=lld -rtlib=compiler-rt \
  -L"$NDK/toolchains/llvm/prebuilt/linux-x86_64/lib/clang/19/lib/linux/aarch64" \
  -Wl,-z,max-page-size=16384 -Wl,-z,common-page-size=16384 "$@"
