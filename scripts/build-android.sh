#!/usr/bin/env bash
# Builds the Android app into target/android/two-op-fm-keys.apk: the native library for each ABI
# (crates/android), the activity (android/src) compiled to dex, and the manifest and icon.
#
# Needs the Android SDK with an NDK, a platform and build-tools, a JDK, and the Rust targets:
#   sdkmanager "platforms;android-36" "build-tools;36.1.0" "ndk;29.0.14206865"
#   rustup target add aarch64-linux-android x86_64-linux-android
# The SDK is found through ANDROID_HOME (or ANDROID_SDK_ROOT); the newest NDK, platform and
# build-tools in it are used. ABIS picks the ABIs (default "arm64-v8a x86_64"; armeabi-v7a also
# works, with its Rust target armv7-linux-androideabi).
#
# Signing: KEYSTORE (default ~/.android/debug.keystore, made if missing, as Android Studio does),
# KEYSTORE_PASS (default "android") and KEY_ALIAS (default "androiddebugkey"). An installed copy
# only updates from an APK signed with the same key.
set -euo pipefail
cd "$(dirname "$0")/.."

SDK=${ANDROID_HOME:-${ANDROID_SDK_ROOT:-$HOME/Android/Sdk}}
newest() { ls -d "$1"/* 2>/dev/null | sort -V | tail -1; }
BT=$(newest "$SDK/build-tools")
JAR=$(newest "$SDK/platforms")/android.jar
NDK=${ANDROID_NDK_HOME:-$(newest "$SDK/ndk")}
[ -x "$BT/aapt2" ] && [ -f "$JAR" ] && [ -d "$NDK" ] || { echo "Android SDK, platform, build-tools or NDK missing under $SDK" >&2; exit 1; }
case "$(uname -s)" in
  Linux) HOST=linux-x86_64 ;;
  Darwin) HOST=darwin-x86_64 ;;
  *) HOST=windows-x86_64 ;;
esac
TC=$NDK/toolchains/llvm/prebuilt/$HOST/bin
MIN_SDK=26
TARGET_SDK=34
ABIS=${ABIS:-"arm64-v8a x86_64"}

VERSION=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -1)
IFS=. read -r MA MI PA <<<"$VERSION"
VERSION_CODE=$((MA * 10000 + MI * 100 + PA))

OUT=target/android
rm -rf "$OUT/apk" "$OUT/classes"
mkdir -p "$OUT/apk" "$OUT/classes"

# The native library, once per ABI.
for abi in $ABIS; do
  case $abi in
    arm64-v8a) triple=aarch64-linux-android; clang=aarch64-linux-android ;;
    armeabi-v7a) triple=armv7-linux-androideabi; clang=armv7a-linux-androideabi ;;
    x86_64) triple=x86_64-linux-android; clang=x86_64-linux-android ;;
    x86) triple=i686-linux-android; clang=i686-linux-android ;;
    *) echo "unknown ABI $abi" >&2; exit 1 ;;
  esac
  up=$(echo "$triple" | tr 'a-z-' 'A-Z_')
  low=$(echo "$triple" | tr '-' '_')
  export "CARGO_TARGET_${up}_LINKER=$TC/${clang}${MIN_SDK}-clang"
  export "CC_${low}=$TC/${clang}${MIN_SDK}-clang"
  export "AR_${low}=$TC/llvm-ar"
  cargo build -p fm-keys-android --profile android --target "$triple"
  mkdir -p "$OUT/apk/lib/$abi"
  cp "target/$triple/android/libfmkeys.so" "$OUT/apk/lib/$abi/"
done

# The activity.
javac --release 8 -Xlint:-options -classpath "$JAR" -d "$OUT/classes" \
  $(find android/src -name '*.java')
"$BT/d8" --release --min-api $MIN_SDK --lib "$JAR" --output "$OUT/apk" \
  $(find "$OUT/classes" -name '*.class')

# Manifest and resources, then the code and libraries (stored, so they load straight from the APK).
"$BT/aapt2" compile --dir android/res -o "$OUT/res.zip"
"$BT/aapt2" link -o "$OUT/unsigned.apk" -I "$JAR" --manifest android/AndroidManifest.xml \
  --min-sdk-version $MIN_SDK --target-sdk-version $TARGET_SDK \
  --version-code $VERSION_CODE --version-name "$VERSION" "$OUT/res.zip"
(cd "$OUT/apk" && zip -q -X ../unsigned.apk classes.dex && zip -q -X -0 -r ../unsigned.apk lib)
"$BT/zipalign" -f -P 16 4 "$OUT/unsigned.apk" "$OUT/aligned.apk"

KEYSTORE=${KEYSTORE:-$HOME/.android/debug.keystore}
KEYSTORE_PASS=${KEYSTORE_PASS:-android}
KEY_ALIAS=${KEY_ALIAS:-androiddebugkey}
if [ ! -f "$KEYSTORE" ]; then
  mkdir -p "$(dirname "$KEYSTORE")"
  keytool -genkeypair -keystore "$KEYSTORE" -storepass "$KEYSTORE_PASS" -keypass "$KEYSTORE_PASS" \
    -alias "$KEY_ALIAS" -keyalg RSA -keysize 2048 -validity 10000 -dname "CN=Android Debug,O=Android,C=US"
fi
"$BT/apksigner" sign --ks "$KEYSTORE" --ks-pass "pass:$KEYSTORE_PASS" --ks-key-alias "$KEY_ALIAS" \
  --out "$OUT/two-op-fm-keys.apk" "$OUT/aligned.apk"
rm -f "$OUT/unsigned.apk" "$OUT/aligned.apk" "$OUT/aligned.apk.idsig"
echo "Built $OUT/two-op-fm-keys.apk ($VERSION, ABIs: $ABIS)"
