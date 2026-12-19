#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")" && pwd)"
SDK=/usr/lib/android-sdk
BT="$SDK/build-tools/29.0.3"
PLATFORM_JAR="${PLATFORM_JAR:-/tmp/android-tools/android-34.jar}"
D8_JAR="${D8_JAR:-/tmp/android-tools/d8.jar}"

OUT="$ROOT/build"
GEN="$OUT/gen"
OBJ="$OUT/obj"
APK_DIR="$OUT/apk"

rm -rf "$OUT"
mkdir -p "$GEN" "$OBJ" "$APK_DIR"

echo "==> aapt2 compile"
"$BT/aapt2" compile --dir "$ROOT/app/src/main/res" -o "$OUT/res.zip"

echo "==> aapt2 link"
"$BT/aapt2" link \
  -o "$OUT/base.apk" \
  -I "$PLATFORM_JAR" \
  --manifest "$ROOT/app/src/main/AndroidManifest.xml" \
  --java "$GEN" \
  --auto-add-overlay \
  "$OUT/res.zip"

echo "==> javac"
find "$ROOT/app/src/main/java" "$GEN" -name '*.java' | sort > "$OUT/sources.txt"
javac -source 1.8 -target 1.8 -Xlint:-options \
  -classpath "$PLATFORM_JAR" \
  -d "$OBJ" \
  @"$OUT/sources.txt"

echo "==> d8"
find "$OBJ" -name '*.class' > "$OUT/classes.txt"
java -cp "$D8_JAR" com.android.tools.r8.D8 \
  --lib "$PLATFORM_JAR" \
  --min-api 24 \
  --output "$APK_DIR" \
  $(cat "$OUT/classes.txt")

echo "==> package"
cp "$OUT/base.apk" "$OUT/app-unsigned.apk"
cd "$APK_DIR"
zip -u "$OUT/app-unsigned.apk" classes.dex >/dev/null
cd "$ROOT"
# Add rserver as a native library so Android extracts it to an executable
# nativeLibraryDir (app data dirs are mounted noexec on modern Android).
cd "$ROOT/app/src/main"
zip -u "$OUT/app-unsigned.apk" jniLibs/arm64-v8a/librserver.so >/dev/null
cd "$ROOT"
# Move it to the APK's lib/<abi>/ path expected by the package installer.
python3 - "$OUT/app-unsigned.apk" <<'PY'
import sys, zipfile, shutil
path = sys.argv[1]
src = 'jniLibs/arm64-v8a/librserver.so'
dst = 'lib/arm64-v8a/librserver.so'
with zipfile.ZipFile(path) as z:
    data = z.read(src)
    names = z.namelist()
    entries = [(i, z.read(i.filename)) for i in z.infolist()]
tmp = path + '.tmp'
with zipfile.ZipFile(tmp, 'w') as z:
    for info, blob in entries:
        if info.filename == src:
            continue
        z.writestr(info, blob)
    z.writestr(dst, data)
shutil.move(tmp, path)
PY

echo "==> zipalign"
"$BT/zipalign" -f 4 "$OUT/app-unsigned.apk" "$OUT/app-aligned.apk"

echo "==> sign"
KEY="$OUT/debug.keystore"
if [ ! -f "$KEY" ]; then
  keytool -genkeypair -keystore "$KEY" -storepass android -keypass android \
    -alias androiddebugkey -keyalg RSA -keysize 2048 -validity 10000 \
    -dname "CN=Android Debug,O=Android,C=US" >/dev/null 2>&1
fi
apksigner sign --ks "$KEY" --ks-pass pass:android --key-pass pass:android \
  --out "$OUT/rserver-debug.apk" "$OUT/app-aligned.apk"

echo "==> done"
ls -lh "$OUT/rserver-debug.apk"
