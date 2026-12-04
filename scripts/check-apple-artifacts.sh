#!/usr/bin/env bash
# check-apple-artifacts.sh — verify what the iPhone + Mac app ships (#359, #361).
#
#   scripts/check-apple-artifacts.sh manifests
#       No Swift package or Xcode project links the system SQLite.
#   scripts/check-apple-artifacts.sh project
#       One generated iPhone + Mac app and its hosted tests, correct floors and
#       capabilities, no dormant targets or source files (#360, N-06/N-07).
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

check_project() {
    python3 - <<'PY'
import json
import plistlib
import subprocess
import xml.etree.ElementTree as ET
from pathlib import Path

root = Path("apps/ios")
project = root / "ldgr.xcodeproj"
objects = json.loads(subprocess.check_output(
    ["plutil", "-convert", "json", "-o", "-", str(project / "project.pbxproj")]
))["objects"]
project_object = next(obj for obj in objects.values() if obj.get("isa") == "PBXProject")
project_configs = {
    objects[config]["name"]: objects[config]["buildSettings"]
    for config in objects[project_object["buildConfigurationList"]]["buildConfigurations"]
}

def require(condition, message):
    if not condition:
        raise SystemExit(f"::error::{message}")

targets = {obj["name"]: obj for obj in objects.values()
           if obj.get("isa") == "PBXNativeTarget"}
require(set(targets) == {"ldgr", "ldgrTests"}, f"unexpected targets: {list(targets)}")
require(targets["ldgr"]["productType"] == "com.apple.product-type.application",
        "ldgr must be an app")
require(targets["ldgrTests"]["productType"] == "com.apple.product-type.bundle.unit-test",
        "ldgrTests must be hosted unit tests")
for name, target in targets.items():
    configs = objects[target["buildConfigurationList"]]["buildConfigurations"]
    for config in configs:
        config = objects[config]
        settings = project_configs[config["name"]] | config["buildSettings"]
        require(set(settings["SUPPORTED_PLATFORMS"].split()) ==
                {"iphoneos", "iphonesimulator", "macosx"}, f"{name}: wrong platforms")
        for key in ("IPHONEOS_DEPLOYMENT_TARGET", "MACOSX_DEPLOYMENT_TARGET"):
            require(settings[key] == "26.0", f"{name}: {key} must be 26.0")
        for key in ("SUPPORTS_MACCATALYST", "SUPPORTS_MAC_DESIGNED_FOR_IPHONE_IPAD",
                    "SUPPORTS_XR_DESIGNED_FOR_IPHONE_IPAD"):
            require(settings[key] == "NO", f"{name}: {key} must be disabled")
        require(settings["CODE_SIGN_IDENTITY"] == "Apple Development",
                f"{name}: wrong signing identity")
        if name == "ldgr":
            require(settings["PRODUCT_BUNDLE_IDENTIFIER"] == "com.kafkade.ldgr",
                    "wrong bundle identifier")
            for sdk, path in (("iphone*", "ldgr/ldgr.entitlements"),
                              ("macosx*", "ldgr-macos/ldgr-macos.entitlements")):
                require(settings[f"CODE_SIGN_ENTITLEMENTS[sdk={sdk}]"] == path,
                        f"wrong {sdk} entitlements")
    for phase in target["buildPhases"]:
        phase = objects[phase]
        if phase["isa"] != "PBXSourcesBuildPhase":
            continue
        for build_file in phase["files"]:
            path = objects[objects[build_file]["fileRef"]]["path"]
            require(not any(part in path for part in (
                "Intent", "Shortcuts", "Watch", "Widget",
            )), f"dormant source compiled: {path}")

scheme = ET.parse(project / "xcshareddata/xcschemes/ldgr.xcscheme")
tests = scheme.findall(".//TestAction/Testables/TestableReference")
require(len(tests) == 1 and tests[0].get("skipped") == "NO" and
        tests[0].find("BuildableReference").get("BlueprintName") == "ldgrTests",
        "ldgr scheme must run ldgrTests")
for path in ("ldgr/ldgr.entitlements", "ldgr-macos/ldgr-macos.entitlements"):
    with (root / path).open("rb") as file:
        entitlements = plistlib.load(file)
    # Only the legacy group, kept so LegacyCleanup can reach summaries earlier
    # builds left there (R-03); nothing may write to it.
    require(entitlements.get("com.apple.security.application-groups") ==
            ["group.com.kafkade.ldgr"],
            f"{path}: App Groups are only for legacy cleanup")
    require(entitlements["com.apple.developer.icloud-container-identifiers"] ==
            ["iCloud.com.kafkade.ldgr"], f"{path}: wrong iCloud container")
    require(entitlements["com.apple.developer.icloud-services"] == ["CloudKit"],
            f"{path}: wrong iCloud services")
    require(entitlements["keychain-access-groups"] ==
            ["$(AppIdentifierPrefix)com.kafkade.ldgr"], f"{path}: wrong Keychain group")
    if path.startswith("ldgr/"):
        require(entitlements["com.apple.developer.default-data-protection"] ==
                "NSFileProtectionComplete", "iOS needs complete Data Protection")
    else:
        require(entitlements["com.apple.security.app-sandbox"] is True,
                "macOS needs App Sandbox")
# The App Group is reachable only from the cleanup, which only removes.
sources = root / "ldgr/Sources"
for source in sources.rglob("*.swift"):
    rel = source.relative_to(sources).as_posix()
    if rel.startswith("Intents/") or rel in (
            "Services/WatchConnectivityManager.swift", "Services/WidgetDataManager.swift"):
        continue
    text = source.read_text()
    if "suiteName" in text or "forSecurityApplicationGroupIdentifier" in text:
        require(rel == "Services/LegacyCleanup.swift",
                f"{rel}: only LegacyCleanup may open the App Group")
cleanup = (sources / "Services/LegacyCleanup.swift").read_text()
require(not any(w in cleanup for w in (".set(", "write(", "createFile(", "register(")),
        "LegacyCleanup must only remove legacy data")
print("project: one iPhone + Mac app, hosted tests, capabilities and dormant exclusions ok")
PY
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
    local app image links archs arch syms found dormant
    for app in "$@"; do
        [ -d "$app" ] || fail "$app not found"
        local plist="$app/Info.plist"
        [ ! -f "$app/Contents/Info.plist" ] || plist="$app/Contents/Info.plist"
        [ "$(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$plist")" = "com.kafkade.ldgr" ] \
            || fail "$app: wrong or missing bundle identifier"
        [ "$(/usr/libexec/PlistBuddy -c 'Print :CFBundlePackageType' "$plist")" = "APPL" ] \
            || fail "$app: wrong or missing package type"
        [ "$(/usr/libexec/PlistBuddy -c 'Print :CFBundleExecutable' "$plist")" = "ldgr" ] \
            || fail "$app: wrong or missing executable"
        dormant=$(find "$app" \( -name "*.appex" -o -name "Watch" -o -name "Metadata.appintents" \) \
            -print) || fail "$app: could not inspect payloads"
        [ -z "$dormant" ] || fail "$app: contains dormant extensions, watch or App Intents"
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
            if grep -Eq '/(WatchConnectivity|WidgetKit|AppIntents)\.framework/' <<<"$links"; then
                fail "$image links a dormant Apple surface"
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
    project) check_project ;;
    xcframework) check_xcframework ;;
    app)
        shift
        archs=""
        if [ "${1:-}" = "--archs" ]; then archs="${2:-}"; shift 2; fi
        [ "$#" -gt 0 ] || fail "usage: $0 app [--archs \"arm64 x86_64\"] <App.app>..."
        check_app "$archs" "$@" ;;
    *) fail "usage: $0 manifests | project | xcframework | app [--archs \"...\"] <App.app>..." ;;
esac
