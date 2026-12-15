#!/bin/zsh
# Builds the app as the shared library the Activity loads (libquiet_md.so) for each ABI in
# $ABIS (default arm64-v8a; the emulator on Intel wants x86_64) and puts it in the Gradle
# project's jniLibs. The root crate is a binary (rustc won't make a cdylib of it beside the bin):
# it is linked with -shared instead, a library whose exports are the JNI entry points
# (src/android.rs, vendor/gpui_android). 16 KB pages, as
# Android 15+ devices require. PROFILE: release (default) or dist (what ships).
set -e
cd "${0:A:h}/../.."
source packaging/android/env.sh
profile=${PROFILE:-release}
abis=(${=ABIS:-arm64-v8a})
for abi in $abis; do
  case $abi in
    arm64-v8a) target=aarch64-linux-android ;;
    x86_64) target=x86_64-linux-android ;;
    *) echo "unknown ABI $abi" >&2; exit 1 ;;
  esac
  CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-6} nice -n 10 cargo rustc -p kiku --bin kiku --target $target --profile $profile --locked -- \
    -C link-arg=-shared -C 'link-arg=-Wl,--export-dynamic-symbol=Java_*' -C link-arg=-Wl,-z,max-page-size=16384 -C link-arg=-Wl,-z,common-page-size=16384 -C link-arg=-Wl,-soname,libkiku.so -C link-arg=-Wno-unused-command-line-argument
  dir=target/$target/$profile
  lib=$dir/kiku
  out=packaging/android/app/src/main/jniLibs/$abi
  mkdir -p $out
  cp $lib $out/libkiku.so
  # The shipped library goes without its symbol table (a release's is kept beside the APK).
  if [[ $profile == dist ]]; then cp $lib $dir/libkiku.full.so; $STRIP_ANDROID --strip-all $out/libkiku.so; fi
  ls -l $out/libkiku.so
done
