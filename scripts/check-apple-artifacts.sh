#!/usr/bin/env bash
# check-apple-artifacts.sh — verify what the iPhone + Mac app ships (#359, #361).
#
#   scripts/check-apple-artifacts.sh manifests
#       No Swift package or Xcode project links the system SQLite.
#   scripts/check-apple-artifacts.sh project
#       One generated iPhone + Mac app and its hosted tests, correct floors and
#       capabilities, UI tests and their Debug-only hooks (#426), no dormant
#       targets or source files (#360, N-06/N-07); the
#       app icon is the generated AppIcon.icon, its layers equal to the brand's (#401).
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
#       hide these symbols from `nm` and fail the check. Its compiled asset
#       catalog has the light, dark and tinted app icon and the accent colour.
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
require(set(targets) == {"ldgr", "ldgrTests", "ldgrUITests"}, f"unexpected targets: {list(targets)}")
require(targets["ldgr"]["productType"] == "com.apple.product-type.application",
        "ldgr must be an app")
require(targets["ldgrTests"]["productType"] == "com.apple.product-type.bundle.unit-test",
        "ldgrTests must be hosted unit tests")
require(targets["ldgrUITests"]["productType"] == "com.apple.product-type.bundle.ui-testing",
        "ldgrUITests must be UI tests")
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
            require(settings.get("ASSETCATALOG_COMPILER_APPICON_NAME") == "AppIcon",
                    "the app icon must be AppIcon")
            require(settings.get("ASSETCATALOG_COMPILER_GLOBAL_ACCENT_COLOR_NAME") == "AccentColor",
                    "the accent colour must be AccentColor")
            # The Mac entitlements are chosen through LDGR_MACOS_ENTITLEMENTS so
            # ad-hoc signed test builds can swap in the sandbox-only file.
            for sdk, path in (("iphone*", "ldgr/ldgr.entitlements"),
                              ("macosx*", "$(LDGR_MACOS_ENTITLEMENTS)")):
                require(settings[f"CODE_SIGN_ENTITLEMENTS[sdk={sdk}]"] == path,
                        f"wrong {sdk} entitlements")
            require(settings.get("LDGR_MACOS_ENTITLEMENTS") == "ldgr-macos/ldgr-macos.entitlements",
                    "the default Mac entitlements must be ldgr-macos/ldgr-macos.entitlements")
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
require(sorted(t.find("BuildableReference").get("BlueprintName") for t in tests
               if t.get("skipped") == "NO") == ["ldgrTests", "ldgrUITests"],
        "ldgr scheme must run ldgrTests and ldgrUITests")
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
# Ad-hoc signed test builds get the App Sandbox and nothing that needs a
# provisioning profile.
with (root / "ldgr-macos/ldgr-macos-adhoc.entitlements").open("rb") as file:
    adhoc = plistlib.load(file)
require(adhoc == {"com.apple.security.app-sandbox": True,
                  "com.apple.security.network.client": True,
                  "com.apple.security.files.user-selected.read-write": True},
        "ldgr-macos-adhoc.entitlements must be the sandbox without iCloud, App Groups or Keychain")
# UI-test hooks (#426) exist only in Debug builds.
hooks = (root / "ldgr/Sources/Services/UITestHooks.swift").read_text().strip().splitlines()
require(hooks[0] == "#if DEBUG" and hooks[-1] == "#endif",
        "UITestHooks.swift must be compiled only in Debug")
for source in (root / "ldgr/Sources").rglob("*.swift"):
    if source.name == "UITestHooks.swift":
        continue
    lines = source.read_text().splitlines()
    for number, text in enumerate(lines):
        if "UITestHooks" in text:
            above = [l.strip() for l in lines[:number] if l.strip().startswith("#")]
            require(above and above[-1] == "#if DEBUG",
                    f"{source.relative_to(root)}:{number + 1}: UITestHooks used outside #if DEBUG")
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
# The app icon is the brand's Icon Composer document (#401, brand/SHA256SUMS); its
# layers must match the brand masters, and no asset-catalog icon may shadow it.
resources = [objects[objects[f]["fileRef"]]
             for p in targets["ldgr"]["buildPhases"]
             if objects[p]["isa"] == "PBXResourcesBuildPhase"
             for f in objects[p]["files"]]
require(any(r.get("path") == "AppIcon.icon" and r.get("lastKnownFileType") == "wrapper.icon"
            for r in resources), "ldgr must bundle AppIcon.icon as a resource")
require(not list((root / "ldgr/Resources").rglob("AppIcon.appiconset")),
        "AppIcon.appiconset would duplicate AppIcon.icon")
# BrandGlyph draws the same layers, bundled as vector images.
for layer, copy in (("dot.svg", "BrandGlyphDot.imageset/dot.svg"),
                    ("equals.svg", "BrandGlyphEquals.imageset/equals.svg")):
    brand_layer = (Path("brand/assets/app-icon/layers") / layer).read_bytes()
    require((root / "ldgr/Resources/AppIcon.icon/Assets" / layer).read_bytes() == brand_layer,
            f"AppIcon.icon/Assets/{layer} differs from the brand layer; copy the brand files in again")
    require((root / "ldgr/Resources/Assets.xcassets" / copy).read_bytes() == brand_layer,
            f"Assets.xcassets/{copy} differs from the brand layer; copy it from brand/assets/app-icon/layers/")
# The design's colour rules (DESIGN.md; spec 005 SC-001): screens brought onto
# the Departure Board use ldgr's colour assets, never the system's red, green,
# orange or blue, or a Mac's system accent in place of navy.
import re
designed = [
    "Views/Design", "Views/VaultSetupView.swift", "Views/RecoveryCodeView.swift",
    "Views/RecoveryUnlockView.swift", "Views/NewPasswordView.swift",
    "Views/NewRecoveryCodeFlow.swift", "Views/StoreProblemView.swift",
    "Views/UnlockView.swift", "Views/SettingsView.swift",
    "Views/Accounts/AccountListView.swift", "Views/Accounts/AccountRegisterView.swift",
    "Views/Accounts/AccountFormView.swift", "Views/Accounts/OpeningBalancesView.swift",
    "Views/Commodities/CommoditiesView.swift", "Views/Export/ExportFlow.swift",
    "Views/Import/StatementImportView.swift", "Views/Import/JournalImportView.swift",
    "Views/Import/ImportRulesView.swift",
]
system_colour = re.compile(
    r"(?<![\w\"])\.(red|green|orange|blue|yellow|pink|purple)\b|Color\.(red|green|orange|blue|accentColor)\b")
for entry in designed:
    path = sources / entry
    files = sorted(path.rglob("*.swift")) if path.is_dir() else [path]
    require(files and all(f.exists() for f in files), f"{entry}: in the design check but missing")
    for source in files:
        for number, text in enumerate(source.read_text().splitlines(), 1):
            code = text.split("//", 1)[0]
            match = system_colour.search(code)
            require(match is None,
                    f"{source.relative_to(sources)}:{number}: system colour {match.group(0) if match else ''}"
                    " (use ldgr's colour assets: DESIGN.md)")
# No plaintext side channels (release-alpha N-03) in the code the app ships:
# ldgr/Sources less project.yml's excludes and the dormant LDGR_SERVER_SYNC
# code. PrivacyTests and PrivacyUITests check what needs the running app.
import fnmatch
yml = (root / "project.yml").read_text()
excludes = re.findall(r'-\s*"([^"]+)"', yml.split("excludes:", 1)[1].split("- path: ldgr/Resources", 1)[0])
side_channels = {
    # Signposts (the N-09 timings) are allowed with fixed names and no data.
    "logging": re.compile(
        r"\b(print|debugPrint|dump|NSLog|os_log)\(|\b(Logger|OSLog)\(|signposter\.\w+\([^)]*\\\("),
    "Spotlight, Handoff or saved scene state": re.compile(
        r"CoreSpotlight|CSSearchable|NSUserActivity|\buserActivity\(|onContinueUserActivity|@SceneStorage"
        r"|handlesExternalEvents"),
    "the clipboard or sharing": re.compile(
        r"UIPasteboard|NSPasteboard|ShareLink|UIActivityViewController|NSSharingService"
        r"|\.textSelection\(\.enabled\)"),
}
for source in sorted(sources.rglob("*.swift")):
    rel = source.relative_to(sources).as_posix()
    if any(fnmatch.fnmatch(rel, pattern) for pattern in excludes):
        continue
    lines = source.read_text().splitlines()
    branches = []  # (condition, in the #else) for each open #if
    for number, text in enumerate(lines, 1):
        directive = text.strip()
        if directive.startswith("#if"):
            branches.append([directive, False])
            continue
        if directive.startswith(("#else", "#elseif")) and branches:
            branches[-1][1] = True
            continue
        if directive.startswith("#endif") and branches:
            branches.pop()
            continue
        if any("LDGR_SERVER_SYNC" in condition and not other for condition, other in branches):
            continue
        code = text.split("//", 1)[0]
        for what, pattern in side_channels.items():
            match = pattern.search(code)
            require(match is None, f"{source.relative_to(root)}:{number}: {match.group(0) if match else ''}"
                    f" — {what} (release-alpha N-03)")
        # Typed text the keyboard could learn: every TextField turns
        # autocorrection off (amount and payee fields use LedgerTextField).
        if re.search(r"\bTextField\(", code):
            chain = "\n".join(lines[number - 1:number + 11])
            require("autocorrectionDisabled" in chain,
                    f"{source.relative_to(root)}:{number}: a TextField without .autocorrectionDisabled() (N-03)")
require(".restorationBehavior(.disabled)" in (sources / "LdgrApp.swift").read_text(),
        "LdgrApp's scene must not save state for restoration (N-03)")
print("project: one iPhone + Mac app, hosted and UI tests, capabilities, app icon, design colours, side channels and dormant exclusions ok")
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

# The compiled catalog carries the app icon in its light, dark and tinted
# appearances and the accent colour with its dark variant (#401).
check_app_assets() {
    local app="$1" car info
    car="$app/Assets.car"
    [ -f "$car" ] || car="$app/Contents/Resources/Assets.car"
    [ -f "$car" ] || fail "$app: no compiled asset catalog"
    info=$(xcrun assetutil --info "$car") || fail "$car: assetutil failed"
    python3 -c '
import json, sys
assets = json.load(sys.stdin)[1:]
def appearances(name, kind):
    return {a.get("Appearance", "") for a in assets
            if a.get("Name") == name and a.get("AssetType") == kind}
icon = appearances("AppIcon", "IconImageStack")
accent = appearances("AccentColor", "Color")
missing = []
if not icon & {"UIAppearanceLight", "NSAppearanceNameAqua"}: missing.append("light icon")
if not icon & {"UIAppearanceDark", "NSAppearanceNameDarkAqua"}: missing.append("dark icon")
if "ISAppearanceTintable" not in icon: missing.append("tinted icon")
if "" not in accent: missing.append("accent colour")
if not accent & {"UIAppearanceDark", "NSAppearanceNameDarkAqua"}: missing.append("dark accent colour")
if missing:
    sys.exit("::error::" + sys.argv[1] + ": missing " + ", ".join(missing))
' "$app" <<<"$info" || exit 1
    echo "app: $app icon (light, dark, tinted) and accent colour ok"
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
        check_app_assets "$app"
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
