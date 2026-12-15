#!/usr/bin/env bash
set -euo pipefail
sources=${1:?pass the parent of llama.cpp, whisper.cpp and espeak-ng}
ndk=${ANDROID_NDK_HOME:?set ANDROID_NDK_HOME to NDK r26 or newer}
revision=$(awk '/Pkg.Revision/{print int($3)}' "$ndk/source.properties")
[[ $revision -ge 26 ]] || { echo "NDK r26+ required" >&2; exit 1; }
for abi in arm64-v8a armeabi-v7a; do
    flags=-march=armv8-a
    cpu=(-DGGML_CPU_ARM_ARCH=armv8-a)
    if [[ $abi == armeabi-v7a ]]; then
        cpu=(-DGGML_CPU_ARM_ARCH= -DGGML_LLAMAFILE=OFF)
        flags="-march=armv7-a -mfpu=neon"
    fi
    for engine in llama.cpp whisper.cpp espeak-ng; do
        case $engine in
            llama.cpp) target="llama-server llama-embedding" ;;
            whisper.cpp) target=whisper-cli ;;
            espeak-ng) target=espeak-ng-bin ;;
        esac
        out="target/native/$abi/$engine"
        cmake -S "$sources/$engine" -B "$out" \
            -DCMAKE_TOOLCHAIN_FILE="$ndk/build/cmake/android.toolchain.cmake" \
            -DANDROID_PLATFORM=android-28 -DANDROID_ABI="$abi" -DANDROID_ARM_NEON=ON \
            -DCMAKE_BUILD_TYPE=Release -DANDROID_STL=c++_static -DBUILD_SHARED_LIBS=OFF \
            -DCMAKE_C_FLAGS="$flags" -DCMAKE_CXX_FLAGS="$flags" \
            -DGGML_NATIVE=OFF "${cpu[@]}" -DGGML_OPENMP=OFF \
            -DGGML_VULKAN=OFF -DGGML_OPENCL=OFF -DGGML_CUDA=OFF \
            -DLLAMA_CURL=OFF -DLLAMA_BUILD_SERVER=ON -DLLAMA_BUILD_TESTS=OFF \
            -DWHISPER_BUILD_EXAMPLES=ON -DWHISPER_BUILD_TESTS=OFF \
            -DCMAKE_POLICY_VERSION_MINIMUM=3.5 -DUSE_LIBSONIC=OFF -DFETCHCONTENT_FULLY_DISCONNECTED=ON -DUSE_ASYNC=OFF -DUSE_MBROLA=OFF -DUSE_LIBPCAUDIO=OFF -DUSE_SPEECHPLAYER=OFF
        cmake --build "$out" --target $target --parallel 2
    done
done
