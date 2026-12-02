#!/usr/bin/env bash
# build-xcframework.sh — Build XCFramework for Apple platforms from the ldgr-ffi Rust crate.
#
# Produces slices for: iOS (device), iOS simulator (arm64+x86_64), macOS (arm64+x86_64),
# watchOS (device), and watchOS simulator (arm64).
#
# Prerequisites:
#   - Xcode (with iOS, macOS and watchOS SDKs)
#   - Rust targets: rustup target add aarch64-apple-ios aarch64-apple-ios-sim x86_64-apple-ios \
#                                     aarch64-apple-darwin x86_64-apple-darwin \
#                                     aarch64-apple-watchos aarch64-apple-watchos-sim
#   - uniffi-bindgen workspace crate (crates/uniffi-bindgen)
#
# Usage:
#   cd bindings/swift
#   ./build-xcframework.sh [--release]
#
#   The self-hosted server sync client is dormant in alpha builds (ADR-012 D-11)
#   and is left out by default. To build it in for the dormant server path:
#     LDGR_FFI_FEATURES=server-sync ./build-xcframework.sh
#   and compile LdgrSwift and the app with LDGR_SERVER_SYNC=1 / -D LDGR_SERVER_SYNC.
#
# Output:
#   Frameworks/ldgr_ffiFFI.xcframework   — fat XCFramework
#   Sources/LdgrFFI/ldgr.swift           — generated Swift bindings (library mode)

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"
OUT_DIR="$SCRIPT_DIR/Frameworks"
SWIFT_OUT="$SCRIPT_DIR/Sources/LdgrFFI"

PROFILE="debug"
CARGO_FLAGS=""
if [[ "${1:-}" == "--release" ]]; then
    PROFILE="release"
    CARGO_FLAGS="--release"
fi
if [[ -n "${LDGR_FFI_FEATURES:-}" ]]; then
    CARGO_FLAGS="$CARGO_FLAGS --features $LDGR_FFI_FEATURES"
fi

# ── Deployment targets ──────────────────────────────────────────────────────────
# Pin a minimum OS version for every Apple slice. This is REQUIRED now that
# ldgr-ffi links SQLCipher's vendored OpenSSL (issues #295/#315): those C objects
# are built for the host SDK and reference `___chkstk_darwin`, a libSystem
# stack-probe symbol that only exists from iOS 12 / watchOS 5 onward. Without an
# explicit target, cargo/rustc default to the ancient iOS 10.0 baseline, where
# that symbol is undefined and the link fails ("Undefined symbols:
# ___chkstk_darwin"). These values match the minimums declared in Package.swift
# so the framework links against the same floor the Swift package advertises, and
# each is overridable via `${VAR:-default}`. Each `cargo build --target` reads the
# env var matching its platform at link time.
export IPHONEOS_DEPLOYMENT_TARGET="${IPHONEOS_DEPLOYMENT_TARGET:-16.0}"
export MACOSX_DEPLOYMENT_TARGET="${MACOSX_DEPLOYMENT_TARGET:-13.0}"
export WATCHOS_DEPLOYMENT_TARGET="${WATCHOS_DEPLOYMENT_TARGET:-10.0}"

echo "╔══════════════════════════════════════════════════╗"
echo "║  ldgr — Building XCFramework ($PROFILE)         ║"
echo "╚══════════════════════════════════════════════════╝"
echo ""

# ── Step 0: Ensure required Rust targets are installed ──────────────────────────
# Self-sufficient so this works both locally and in CI (the CI toolchain step only
# pre-installs the iOS targets). `rustup target add` is idempotent — a no-op when
# a target is already present.
RUST_TARGETS=(
    aarch64-apple-ios
    aarch64-apple-ios-sim
    x86_64-apple-ios
    aarch64-apple-darwin
    x86_64-apple-darwin
    aarch64-apple-watchos
    aarch64-apple-watchos-sim
)
if command -v rustup >/dev/null 2>&1; then
    echo "▸ Ensuring Rust targets are installed…"
    rustup target add "${RUST_TARGETS[@]}"
fi

# ── Step 1: Build for iOS targets ───────────────────────────────────────────────

echo "▸ Building for aarch64-apple-ios (device)…"
cargo build -p ldgr-ffi --target aarch64-apple-ios $CARGO_FLAGS

echo "▸ Building for aarch64-apple-ios-sim (ARM simulator)…"
cargo build -p ldgr-ffi --target aarch64-apple-ios-sim $CARGO_FLAGS

echo "▸ Building for x86_64-apple-ios (Intel simulator)…"
cargo build -p ldgr-ffi --target x86_64-apple-ios $CARGO_FLAGS

echo "▸ Building for aarch64-apple-darwin (macOS Apple Silicon)…"
cargo build -p ldgr-ffi --target aarch64-apple-darwin $CARGO_FLAGS

echo "▸ Building for x86_64-apple-darwin (macOS Intel)…"
cargo build -p ldgr-ffi --target x86_64-apple-darwin $CARGO_FLAGS

echo "▸ Building for aarch64-apple-watchos (watchOS device)…"
cargo build -p ldgr-ffi --target aarch64-apple-watchos $CARGO_FLAGS

echo "▸ Building for aarch64-apple-watchos-sim (watchOS simulator)…"
cargo build -p ldgr-ffi --target aarch64-apple-watchos-sim $CARGO_FLAGS

DEVICE_LIB="$REPO_ROOT/target/aarch64-apple-ios/$PROFILE/libldgr_ffi.a"
SIM_ARM_LIB="$REPO_ROOT/target/aarch64-apple-ios-sim/$PROFILE/libldgr_ffi.a"
SIM_X86_LIB="$REPO_ROOT/target/x86_64-apple-ios/$PROFILE/libldgr_ffi.a"
MAC_ARM_LIB="$REPO_ROOT/target/aarch64-apple-darwin/$PROFILE/libldgr_ffi.a"
MAC_X86_LIB="$REPO_ROOT/target/x86_64-apple-darwin/$PROFILE/libldgr_ffi.a"
WATCH_LIB="$REPO_ROOT/target/aarch64-apple-watchos/$PROFILE/libldgr_ffi.a"
WATCH_SIM_LIB="$REPO_ROOT/target/aarch64-apple-watchos-sim/$PROFILE/libldgr_ffi.a"

for lib in "$DEVICE_LIB" "$SIM_ARM_LIB" "$SIM_X86_LIB" "$MAC_ARM_LIB" "$MAC_X86_LIB" \
           "$WATCH_LIB" "$WATCH_SIM_LIB"; do
    if [[ ! -f "$lib" ]]; then
        echo "ERROR: Expected library not found: $lib"
        exit 1
    fi
done

# Create universal simulator library
echo "▸ Creating universal simulator library (arm64 + x86_64)…"
SIM_UNIVERSAL="$REPO_ROOT/target/universal-sim/$PROFILE"
mkdir -p "$SIM_UNIVERSAL"
lipo -create "$SIM_ARM_LIB" "$SIM_X86_LIB" \
     -output "$SIM_UNIVERSAL/libldgr_ffi.a"

SIM_LIB="$SIM_UNIVERSAL/libldgr_ffi.a"

# Create universal macOS library
echo "▸ Creating universal macOS library (arm64 + x86_64)…"
MAC_UNIVERSAL="$REPO_ROOT/target/universal-macos/$PROFILE"
mkdir -p "$MAC_UNIVERSAL"
lipo -create "$MAC_ARM_LIB" "$MAC_X86_LIB" \
     -output "$MAC_UNIVERSAL/libldgr_ffi.a"

MAC_LIB="$MAC_UNIVERSAL/libldgr_ffi.a"

# ── Step 2: Generate Swift bindings ─────────────────────────────────────────────

echo "▸ Generating Swift bindings…"
mkdir -p "$SWIFT_OUT"

# Library mode (required for UniFFI 0.31): bindgen reads the FFI metadata
# embedded in the compiled staticlib. This is mandatory because the server-sync
# surface is defined with proc-macro `#[uniffi::export]` (async + foreign
# callback interfaces) mixed with the legacy `.udl` — UDL-source mode would only
# see the `.udl` types and miss the proc-macro exports. The old `--lib-file`
# flag was removed in 0.31.
cargo run -p uniffi-bindgen -- generate \
    --library "$DEVICE_LIB" \
    --language swift \
    --out-dir "$SWIFT_OUT"

# Locate generated header and modulemap (namespace-named: ldgrFFI.h / .modulemap).
HEADER="$SWIFT_OUT/ldgrFFI.h"
MODULEMAP="$SWIFT_OUT/ldgrFFI.modulemap"

if [[ ! -f "$HEADER" ]]; then
    HEADER=$(find "$SWIFT_OUT" -name "*.h" | head -1)
    MODULEMAP=$(find "$SWIFT_OUT" -name "*.modulemap" | head -1)
fi

# ── Step 3: Create XCFramework ──────────────────────────────────────────────────

echo "▸ Packaging XCFramework…"
rm -rf "$OUT_DIR/ldgr_ffiFFI.xcframework"

# Prepare header directories (must be named module.modulemap for xcframework)
DEVICE_HEADERS="$OUT_DIR/headers-device"
SIM_HEADERS="$OUT_DIR/headers-sim"
MAC_HEADERS="$OUT_DIR/headers-macos"
WATCH_HEADERS="$OUT_DIR/headers-watchos"
WATCH_SIM_HEADERS="$OUT_DIR/headers-watchos-sim"
rm -rf "$DEVICE_HEADERS" "$SIM_HEADERS" "$MAC_HEADERS" "$WATCH_HEADERS" "$WATCH_SIM_HEADERS"
mkdir -p "$DEVICE_HEADERS" "$SIM_HEADERS" "$MAC_HEADERS" "$WATCH_HEADERS" "$WATCH_SIM_HEADERS"

if [[ -n "${HEADER:-}" && -f "$HEADER" ]]; then
    cp "$HEADER" "$DEVICE_HEADERS/"
    cp "$HEADER" "$SIM_HEADERS/"
    cp "$HEADER" "$MAC_HEADERS/"
    cp "$HEADER" "$WATCH_HEADERS/"
    cp "$HEADER" "$WATCH_SIM_HEADERS/"
    if [[ -n "${MODULEMAP:-}" && -f "$MODULEMAP" ]]; then
        cp "$MODULEMAP" "$DEVICE_HEADERS/module.modulemap"
        cp "$MODULEMAP" "$SIM_HEADERS/module.modulemap"
        cp "$MODULEMAP" "$MAC_HEADERS/module.modulemap"
        cp "$MODULEMAP" "$WATCH_HEADERS/module.modulemap"
        cp "$MODULEMAP" "$WATCH_SIM_HEADERS/module.modulemap"
    fi
fi

xcodebuild -create-xcframework \
    -library "$DEVICE_LIB" \
    -headers "$DEVICE_HEADERS" \
    -library "$SIM_LIB" \
    -headers "$SIM_HEADERS" \
    -library "$MAC_LIB" \
    -headers "$MAC_HEADERS" \
    -library "$WATCH_LIB" \
    -headers "$WATCH_HEADERS" \
    -library "$WATCH_SIM_LIB" \
    -headers "$WATCH_SIM_HEADERS" \
    -output "$OUT_DIR/ldgr_ffiFFI.xcframework"

# Clean up temp dirs
rm -rf "$DEVICE_HEADERS" "$SIM_HEADERS" "$MAC_HEADERS" "$WATCH_HEADERS" "$WATCH_SIM_HEADERS"

echo ""
echo "✓ XCFramework built: $OUT_DIR/ldgr_ffiFFI.xcframework"
echo "✓ Swift bindings:    $SWIFT_OUT/"
echo ""
echo "Add to your Xcode project:"
echo "  1. Open Package.swift in Xcode"
echo "  2. Or: .package(path: \"bindings/swift\")"
