#!/usr/bin/env bash
# Builds the GDExtension library and puts it where sim_bridge.gdextension looks.
#
#   ci/build-godot-bridge.sh [debug|release] [linux|android]
#
# `android` cross-compiles for arm64 with the NDK in ANDROID_NDK_HOME.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

profile=${1:-debug}
platform=${2:-linux}
case $profile in
  debug) cargo_profile=() ;;
  release) cargo_profile=(--release) ;;
  *) echo "unknown profile: $profile" >&2 && exit 2 ;;
esac

case $platform in
  linux)
    if [[ $(uname -sm) != "Linux x86_64" ]]; then
      echo "only a Linux x86_64 host is supported" >&2 && exit 2
    fi
    triple=x86_64-unknown-linux-gnu
    directory=linux-x86_64
    ;;
  android)
    triple=aarch64-linux-android
    directory=android-arm64
    ndk=${ANDROID_NDK_HOME:-$HOME/Android/Sdk/ndk/30.0.16248370}
    clang=$ndk/toolchains/llvm/prebuilt/linux-x86_64/bin/aarch64-linux-android29-clang
    if [[ ! -x $clang ]]; then
      echo "NDK compiler not found: $clang (set ANDROID_NDK_HOME)" >&2 && exit 2
    fi
    if [[ ! -d $(rustc --print target-libdir --target $triple) ]]; then
      echo "the active toolchain has no $triple target. Run" >&2
      echo "  rustup target add $triple" >&2
      echo "or set RUSTUP_TOOLCHAIN to a toolchain of the same version that has it." >&2
      exit 2
    fi
    export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER=$clang
    export CC_aarch64_linux_android=$clang
    ;;
  *) echo "unknown platform: $platform" >&2 && exit 2 ;;
esac

cargo build --locked -p godot-bridge --target "$triple" "${cargo_profile[@]}"

target=${CARGO_TARGET_DIR:-target}
output=apps/godot-project/bin/$directory/$profile
mkdir -p "$output"
cp "$target/$triple/$profile/libgodot_bridge.so" "$output/"
# Register the extension up front. When Godot 4.7.2 discovers it during the first
# scan of a fresh checkout, `--import` aborts while exiting.
list=apps/godot-project/.godot/extension_list.cfg
if [[ ! -f $list ]]; then
  mkdir -p "${list%/*}"
  printf 'res://sim_bridge.gdextension\n' >"$list"
fi
echo "$output/libgodot_bridge.so"
