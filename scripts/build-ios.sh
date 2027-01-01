#!/bin/sh
# Builds Glyph for the iOS Simulator or a device IPA.
#   ./scripts/build-ios.sh              # simulator, debug UI + Rust
#   ./scripts/build-ios.sh --device     # unsigned IPA for sideloading
#   ./scripts/build-ios.sh --run        # install and launch on the booted simulator
#   ./scripts/build-ios.sh --check      # only check that Rust and Swift compile
#   ./scripts/build-ios.sh --device --rust-only   # only the Rust library (CI cache)
set -eu

ROOT=$(CDPATH= cd -- "$(dirname "$0")/.." && pwd)
IOS="$ROOT/mobile/ios"
DEVICE=0
RUN=0
RELEASE=0
CHECK=0
RUST_ONLY=0

for arg in "$@"; do
  case "$arg" in
    --device) DEVICE=1; RELEASE=1 ;;
    --run) RUN=1 ;;
    --release) RELEASE=1 ;;
    --check) CHECK=1 ;;
    --rust-only) RUST_ONLY=1 ;;
    *) echo "unknown option: $arg" >&2; exit 1 ;;
  esac
done

if [ "$DEVICE" -eq 1 ]; then
  TARGET=aarch64-apple-ios
  SDK=iphoneos
  PLATFORM=iphoneos
  DEST="generic/platform=iOS"
else
  TARGET=aarch64-apple-ios-sim
  SDK=iphonesimulator
  PLATFORM=iphonesimulator
  DEST="generic/platform=iOS Simulator"
  if [ "$RUN" -eq 1 ]; then
    BOOTED=$(xcrun simctl list devices booted | awk -F '[()]' '/Booted/{print $2; exit}')
    if [ -n "$BOOTED" ]; then
      DEST="id=$BOOTED"
    fi
  fi
fi

export IPHONEOS_DEPLOYMENT_TARGET="${IPHONEOS_DEPLOYMENT_TARGET:-16.0}"
SDKROOT=$(xcrun --sdk "$SDK" --show-sdk-path)
if [ "$DEVICE" -eq 1 ]; then
  export BINDGEN_EXTRA_CLANG_ARGS_aarch64_apple_ios="--target=arm64-apple-ios${IPHONEOS_DEPLOYMENT_TARGET} -isysroot $SDKROOT"
else
  export BINDGEN_EXTRA_CLANG_ARGS_aarch64_apple_ios_sim="--target=arm64-apple-ios${IPHONEOS_DEPLOYMENT_TARGET}-simulator -isysroot $SDKROOT"
fi

PROFILE=debug
CARGO_FLAGS="-p glyph-ios --target $TARGET"
if [ "$RELEASE" -eq 1 ]; then
  PROFILE=release
  CARGO_FLAGS="$CARGO_FLAGS --release"
fi

if [ "$CHECK" -eq 1 ]; then
  # shellcheck disable=SC2086
  ( cd "$ROOT" && cargo check $CARGO_FLAGS )
  SWIFT_TARGET="arm64-apple-ios${IPHONEOS_DEPLOYMENT_TARGET}"
  if [ "$DEVICE" -eq 0 ]; then
    SWIFT_TARGET="$SWIFT_TARGET-simulator"
  fi
  xcrun --sdk "$SDK" swiftc -typecheck -swift-version 5 -module-name Glyph \
    -target "$SWIFT_TARGET" \
    -import-objc-header "$IOS/Glyph/Glyph-Bridging-Header.h" \
    "$IOS"/Glyph/*.swift
  exit 0
fi

if [ "$RUST_ONLY" -eq 1 ]; then
  # shellcheck disable=SC2086
  ( cd "$ROOT" && cargo build $CARGO_FLAGS )
  exit 0
fi

if [ ! -d "$ROOT/glyph-ui/node_modules" ]; then
  npm --prefix "$ROOT/glyph-ui" ci
fi
if [ ! -f "$ROOT/glyph-ui/dist/index.html" ]; then
  npm --prefix "$ROOT/glyph-ui" run build
fi

mkdir -p "$IOS/Glyph/ui" "$IOS/lib/$PLATFORM"
rm -rf "$IOS/Glyph/ui"
mkdir -p "$IOS/Glyph/ui"
cp -R "$ROOT/glyph-ui/dist/." "$IOS/Glyph/ui/"

if [ ! -f "$IOS/Glyph/Assets.xcassets/AppIcon.appiconset/AppIcon.png" ]; then
  sips -z 1024 1024 "$ROOT/assets/icons/icon-1024.png" --out "$IOS/Glyph/Assets.xcassets/AppIcon.appiconset/AppIcon.png" >/dev/null
fi

# shellcheck disable=SC2086
( cd "$ROOT" && cargo build $CARGO_FLAGS )
cp "$ROOT/target/$TARGET/$PROFILE/libglyph_ios.a" "$IOS/lib/$PLATFORM/libglyph_ios.a"

VERSION=$(python3 -c "import pathlib,re; t=pathlib.Path('$ROOT/Cargo.toml').read_text(); print(re.search(r'(?m)^version\\s*=\\s*\"([^\"]+)\"', t).group(1))")
# Bundle versions are numbers only: 1.2.3-beta becomes 1.2.3.
NUMERIC=${VERSION%%[-+]*}
BUILD=$(python3 -c "v='$NUMERIC'.split('.'); print(int(v[0])*10000+int(v[1])*100+int(v[2]))")
( cd "$IOS" && xcodegen generate )

CONFIG=Debug
if [ "$RELEASE" -eq 1 ]; then
  CONFIG=Release
fi

DERIVED="$IOS/build"
xcodebuild \
  -project "$IOS/Glyph.xcodeproj" \
  -scheme Glyph \
  -configuration "$CONFIG" \
  -sdk "$SDK" \
  -destination "$DEST" \
  -derivedDataPath "$DERIVED" \
  CODE_SIGNING_ALLOWED=NO \
  CODE_SIGNING_REQUIRED=NO \
  CODE_SIGN_IDENTITY="" \
  MARKETING_VERSION="$NUMERIC" \
  CURRENT_PROJECT_VERSION="$BUILD" \
  OTHER_LDFLAGS="-lc++ -liconv -lresolv -framework Security -framework AudioToolbox -framework AVFoundation -framework MediaPlayer -framework WebKit -framework UIKit -framework Foundation -framework CoreAudio -framework CoreMedia -framework CFNetwork -framework SystemConfiguration -framework UserNotifications -framework UniformTypeIdentifiers -framework Photos -force_load $IOS/lib/$PLATFORM/libglyph_ios.a" \
  build

APP="$DERIVED/Build/Products/${CONFIG}-${PLATFORM}/Glyph.app"
if [ "$DEVICE" -eq 1 ]; then
  OUT="$ROOT/target/ios"
  mkdir -p "$OUT"
  STAGE="$OUT/ipa"
  rm -rf "$STAGE"
  mkdir -p "$STAGE/Payload"
  cp -R "$APP" "$STAGE/Payload/Glyph.app"
  IPA="$OUT/glyph-${VERSION}-ios.ipa"
  rm -f "$IPA"
  ( cd "$STAGE" && zip -qry "$IPA" Payload )
  echo "IPA: $IPA"
else
  echo "Simulator app: $APP"
  if [ "$RUN" -eq 1 ]; then
    BOOTED=$(xcrun simctl list devices booted | awk -F '[()]' '/Booted/{print $2; exit}')
    if [ -z "$BOOTED" ]; then
      echo "no booted simulator" >&2
      exit 1
    fi
    xcrun simctl install "$BOOTED" "$APP"
    xcrun simctl launch "$BOOTED" com.glyphmusic.glyph
  fi
fi
