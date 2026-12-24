#!/bin/sh
# 使い方: ./build.sh  (Linux、mingw-w64 と rustup target x86_64-pc-windows-gnu が必要)
set -e
cd "$(dirname "$0")"
RUSTFLAGS="--remap-path-prefix=$HOME=." cargo build --release --target x86_64-pc-windows-gnu
ls -l target/x86_64-pc-windows-gnu/release/*.exe
