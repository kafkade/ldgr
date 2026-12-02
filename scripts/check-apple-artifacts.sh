#!/usr/bin/env bash
# check-apple-artifacts.sh — verify what the iPhone + Mac app ships (#359, #361).
#
#   scripts/check-apple-artifacts.sh manifests
#       No Swift package or Xcode project links the system SQLite.
#   scripts/check-apple-artifacts.sh xcframework
#       bindings/swift/Frameworks/ldgr_ffiFFI.xcframework has exactly the iOS,
#       iOS Simulator and macOS slices; every architecture of every slice carries
#       SQLCipher with the CommonCrypto provider (no OpenSSL) and no dormant
#       server-sync client; the generated bindings have no server client either.
#   scripts/check-apple-artifacts.sh app [--archs "arm64 x86_64"] <App.app>...
#       Each built app links no system libsqlite3 and contains the bundled
#       SQLCipher (CommonCrypto) in one of its own Mach-O images, in every
#       architecture of that image (and at least the --archs given). Expects
#       unstripped (Debug, as CI builds) binaries: stripped Release images may
#       hide these symbols from `nm` and fail the check.
#
# Plain SQLite silently ignores `PRAGMA key` and writes the ledger in plaintext;
# ldgr-ffi also refuses to open the store at runtime in that case (see
# docs/validations/apple-xcframework-sqlcipher.md). Run from the repository root.

set -euo pipefail

fail() { echo "::error::$*" >&2; exit 1; }

# Apple's nm can't parse some Rust std objects (newer LLVM bitcode) and exits
# non-zero even though the ldgr objects parse; callers prove a successful read by
# requiring known symbols, so nm's exit status is ignored here.
symbols() { nm -gU "$@" 2>/dev/null || true; }

check_manifests() {
    local hits
    hits=$(grep -nE -- '-lsqlite3|libsqlite3|linkedLibrary\("sqlite3"\)|sqlite3\.tbd' \
        bindings/swift/Package.swift apps/ios/project.yml \
        $(ls apps/ios/*.xcodeproj/project.pbxproj 2>/dev/null) \
        | grep -vE '^[^:]+:[0-9]+:[[:space:]]*(//|#)' || true)
    [ -z "$hits" ] || fail "system SQLite linkage found (it would bypass SQLCipher):
$hits"
    echo "manifests: no system SQLite linkage"
}

check_xcframework() {
    local xcf=bindings/swift/Frameworks/ldgr_ffiFFI.xcframework
    local bindings=bindings/swift/Sources/LdgrFFI/ldgr.swift
    [ -f "$xcf/Info.plist" ] || fail "$xcf not built"

    local ids
    ids=$(/usr/libexec/PlistBuddy -c "Print :AvailableLibraries" "$xcf/Info.plist" \
        | sed -nE 's/^ *LibraryIdentifier = (.*)$/\1/p' | sort | tr '\n' ' ')
    [ "$ids" = "ios-arm64 ios-arm64_x86_64-simulator macos-arm64_x86_64 " ] \
        || fail "unexpected XCFramework slices: $ids"

    [ -s "$bindings" ] || fail "$bindings missing"
    if grep -Eq '(class|protocol) (LdgrSyncClient|FfiHttpSender)\b' "$bindings"; then
        fail "generated Swift bindings contain the dormant server-sync client"
    fi

    local lib arch syms checked=0
    for lib in "$xcf"/*/libldgr_ffi.a; do
        for arch in $(lipo -archs "$lib"); do
            syms=$(symbols -arch "$arch" "$lib")
            grep -q "uniffi_ldgr_ffi_fn" <<<"$syms" || fail "$lib ($arch): no UniFFI symbols read"
            grep -qE " _sqlcipher_cc_setup$" <<<"$syms" \
                || fail "$lib ($arch): SQLCipher CommonCrypto provider missing"
            if grep -qE " _sqlcipher_openssl_setup$| _EVP_" <<<"$syms"; then
                fail "$lib ($arch): OpenSSL found; Apple builds must use CommonCrypto"
            fi
            if grep -Eqi "ldgrsyncclient|ffihttpsender" <<<"$syms"; then
                fail "$lib ($arch): exports the dormant server-sync client"
            fi
            echo "xcframework: $(basename "$(dirname "$lib")") $arch ok"
            checked=$((checked + 1))
        done
    done
    [ "$checked" -eq 5 ] || fail "expected 5 slice architectures, checked $checked"
}

check_app() {
    local want_archs="$1"; shift
    local app image links archs arch syms found
    for app in "$@"; do
        [ -d "$app" ] || fail "$app not found"
        found=0
        # The app's own Mach-O images (main binary and, in debug builds, its
        # .debug.dylib); embedded watch apps and extensions are not the app.
        while IFS= read -r image; do
            file -b "$image" | grep -q "Mach-O" || continue
            # Capture before matching: with pipefail, a producer error or SIGPIPE
            # after an early `grep -q` match must not read as "no match".
            links=$(otool -arch all -L "$image") || fail "$image: otool failed"
            if grep -q "libsqlite3" <<<"$links"; then
                fail "$image links the system libsqlite3"
            fi
            archs=$(lipo -archs "$image") || fail "$image: lipo failed"
            syms=$(symbols -arch "$(cut -d' ' -f1 <<<"$archs")" "$image")
            grep -qE " _sqlcipher_cc_setup$" <<<"$syms" || continue
            for arch in $archs; do
                syms=$(symbols -arch "$arch" "$image")
                grep -qE " _sqlcipher_cc_setup$" <<<"$syms" \
                    || fail "$image ($arch): SQLCipher CommonCrypto provider missing"
                grep -qE " _sqlite3_open_v2$" <<<"$syms" \
                    || fail "$image ($arch): SQLCipher provider without sqlite3_open_v2"
            done
            for arch in $want_archs; do
                grep -qw "$arch" <<<"$archs" || fail "$image: missing architecture $arch ($archs)"
            done
            echo "app: $image [$archs] ok"
            found=1
        done < <(find "$app" -type f \( -perm -u+x -o -name "*.dylib" \) \
            -not -path "*/Watch/*" -not -path "*/PlugIns/*")
        [ "$found" -eq 1 ] || fail "$app: no image contains SQLCipher (CommonCrypto)"
    done
}

case "${1:-}" in
    manifests) check_manifests ;;
    xcframework) check_xcframework ;;
    app)
        shift
        archs=""
        if [ "${1:-}" = "--archs" ]; then archs="${2:-}"; shift 2; fi
        [ "$#" -gt 0 ] || fail "usage: $0 app [--archs \"arm64 x86_64\"] <App.app>..."
        check_app "$archs" "$@" ;;
    *) fail "usage: $0 manifests | xcframework | app [--archs \"...\"] <App.app>..." ;;
esac
