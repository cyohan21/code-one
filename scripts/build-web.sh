#!/bin/sh
set -eu
: "${WASI_SDK_PATH:?Set WASI_SDK_PATH to the extracted WASI SDK 33 directory}"
cd "$(dirname "$0")/.."
export CC_wasm32_unknown_unknown="$WASI_SDK_PATH/bin/clang"
export CXX_wasm32_unknown_unknown="$WASI_SDK_PATH/bin/clang++"
export AR_wasm32_unknown_unknown="$WASI_SDK_PATH/bin/llvm-ar"
export CFLAGS_wasm32_unknown_unknown="--target=wasm32-wasip1"
export CXXFLAGS_wasm32_unknown_unknown="--target=wasm32-wasip1 -fexceptions -fwasm-exceptions -mllvm -wasm-use-legacy-eh=false"
export CXXSTDLIB_wasm32_unknown_unknown=c++
export CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUSTFLAGS="-C link-arg=-zstack-size=2097152"
assets=${CODE_ONE_DIST:-dist}
trunk build --locked --dist "$assets" "$@"
python3 scripts/notices.py "$assets/third-party-notices.txt" wasm32-unknown-unknown --web-fonts
case " $* " in
    *" --release "*)
        for file in "$assets"/*.wasm "$assets"/*.js "$assets"/*.ttf; do
            [ -f "$file" ] || continue
            gzip -nc -9 "$file" > "$file.gz.tmp"
            mv "$file.gz.tmp" "$file.gz"
        done
        ;;
esac
