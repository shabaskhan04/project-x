#!/usr/bin/env bash
set -euo pipefail
sources=${1:?pass the parent of llama.cpp, whisper.cpp and espeak-ng}
ndk=${ANDROID_NDK_HOME:?set ANDROID_NDK_HOME to NDK r26 or newer}
revision=$(awk '/Pkg.Revision/{print int($3)}' "$ndk/source.properties")
[[ $revision -ge 26 ]] || { echo "NDK r26+ required" >&2; exit 1; }
# espeak-ng 1.52 tries to fetch sonic over the network at configure time.
# The engines do not need sonic; disable it for both cross and host builds.
python3 - "$sources/espeak-ng/cmake/deps.cmake" <<'PY'
import re, sys
p = sys.argv[1]
s = open(p).read()
if 'FetchContent_MakeAvailable(sonic-git)' in s:
    s2 = re.sub(r'(?ms)^if \(SONIC_LIB AND SONIC_INC\).*?^endif\(\)\n', 'set(HAVE_LIBSONIC OFF)\n', s)
    if 'FetchContent_MakeAvailable(sonic-git)' in s2:
        raise SystemExit('could not disable sonic fetch in espeak-ng')
    open(p, 'w').write(s2)
PY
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
# espeak-ng dictionaries and phoneme data are architecture-independent. Build
# the host binary once and compile the runtime data set, so the Android package
# ships en_dict plus phondata/phonindex/phontab/intonations and lang/voices.
host_out="target/host-espeak"
cmake -S "$sources/espeak-ng" -B "$host_out" \
    -DCMAKE_BUILD_TYPE=Release -DCMAKE_POLICY_VERSION_MINIMUM=3.5 \
    -DUSE_LIBSONIC=OFF -DUSE_ASYNC=OFF -DUSE_MBROLA=OFF -DUSE_LIBPCAUDIO=OFF -DUSE_SPEECHPLAYER=OFF
cmake --build "$host_out" --target espeak-ng-bin data --parallel 2
speech="target/speech/espeak-ng-data"
rm -rf "$speech"
mkdir -p "$speech"
cp -r "$host_out/espeak-ng-data/lang" "$host_out/espeak-ng-data/voices" "$speech/"
for f in en_dict phondata phonindex phontab intonations phondata-manifest; do
    cp "$host_out/espeak-ng-data/$f" "$speech/$f"
done
