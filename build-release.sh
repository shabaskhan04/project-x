#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
export LC_ALL=C TZ=UTC SOURCE_DATE_EPOCH=0 PATH="$HOME/.cargo/bin:$PATH"
export ANDROID_NDK_HOME=${ANDROID_NDK_HOME:-$HOME/android-ndk/android-ndk-r26d}
mkdir -p target/j16 dist
ci/models.sh
(
  cd target/j16
  source_tree() {
    local name=${1##*/} file
    file=$name.tar.gz
    if [[ ! -f $file ]]; then
      curl -q -fsSL --proto '=https' --retry 2 --max-time 300 \
        "https://codeload.github.com/$1/tar.gz/refs/tags/$2" -o "$file.tmp"
      mv "$file.tmp" "$file"
    fi
    grep -F "  $file" ../../tools/sources.sha256 | sha256sum -c -
    if [[ ! -f $name/.verified ]]; then
      tar xf "$file" --one-top-level="$name" --strip-components=1
      # Upstream fetches an unpinned optional dependency even when disabled.
      if [[ $name == espeak-ng ]]; then
        sed -i '/^  FetchContent_Declare(sonic-git/,/^  set(SONIC_INC/c\  set(HAVE_LIBSONIC OFF)' espeak-ng/cmake/deps.cmake
      fi
      touch "$name/.verified"
    fi
  }
  source_tree ggml-org/llama.cpp b5046
  source_tree ggml-org/whisper.cpp v1.7.5
  source_tree espeak-ng/espeak-ng 1.52.0
)
cargo ndk -t arm64-v8a -t armeabi-v7a --platform 28 build --release --locked -p jarvis-gateway -p jarvis-services --bin jarvis --bin jarvisd
cmake -S target/j16/espeak-ng -B target/speech -DCMAKE_POLICY_VERSION_MINIMUM=3.5 -DUSE_LIBSONIC=OFF -DUSE_LIBPCAUDIO=OFF
cmake --build target/speech --parallel 2
bash tools/build-engines.sh target/j16
python3 tools/package.py
ci/release.sh
