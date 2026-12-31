# Quickstart: checking spec 005

How to see and check the result on both platforms. Commands are the repository's
([AGENTS.md](../../AGENTS.md) Build & Test, [apps/ios/README.md](../../apps/ios/README.md)).

## Prerequisites

- macOS with Xcode 26; `xcodegen`; an iPhone simulator on iOS 26 or later.
- On the Mac, don't use the keyboard or mouse while Mac UI tests run: it ends Automation Mode.
- No other project's UI tests running (`ps aux | grep "xcodebuild test"`).

## 1. Build

```sh
(cd bindings/swift && ./build-xcframework.sh && swift test)
(cd apps/ios && xcodegen generate)
scripts/check-apple-artifacts.sh project      # includes the design check (SC-001)
```

## 2. Unit and Rust checks

```sh
cargo test -p ldgr-core storage::register     # counterpart account ids
cargo test -p ldgr-ffi -p uniffi-bindgen
```

App-hosted tests (`ldgrTests`) cover `CommodityAmount.shown(_:)`, `CivilDateText` and the
strength meter's words; they run with the `ldgr` scheme below.

## 3. Screenshots of every in-scope screen

```sh
cd apps/ios
# iPhone (replace SIMULATOR_UDID)
TEST_RUNNER_LDGR_SCREENSHOTS=1 xcodebuild test -scheme ldgr -destination 'id=SIMULATOR_UDID' \
  CODE_SIGNING_ALLOWED=NO -only-testing:ldgrUITests/ScreenshotsUITests -resultBundlePath /tmp/shots-ios.xcresult
# Mac
TEST_RUNNER_LDGR_SCREENSHOTS=1 xcodebuild test -scheme ldgr -destination 'platform=macOS,arch=arm64' \
  CODE_SIGN_IDENTITY=- CODE_SIGN_STYLE=Manual DEVELOPMENT_TEAM= \
  LDGR_MACOS_ENTITLEMENTS=ldgr-macos/ldgr-macos-adhoc.entitlements \
  -only-testing:ldgrUITests/ScreenshotsUITests -resultBundlePath /tmp/shots-mac.xcresult
xcrun xcresulttool export attachments --path /tmp/shots-ios.xcresult --output-path /tmp/shots-ios
xcrun xcresulttool export attachments --path /tmp/shots-mac.xcresult --output-path /tmp/shots-mac
```

Expected: light, dark and large-text images of each screen in [contracts/ui.md](contracts/ui.md).
Compare them with the boards in [mockups/](mockups/) (SC-004, the maintainer's judgement).

## 4. What to look for

- No red, green, orange or system blue on any in-scope screen; errors and Lock Vault in ember
  text.
- Amounts in navy ink (pale ink in dark) with "−" for negatives; "inferred" as a muted word.
- Dates such as "Dec 10" and "Dec 1, 2026", never `2026-12-10`.
- Setup and the new password after recovery on the navy, with the glyph and wordmark and, on the
  Mac, no window title.
- Mac: no clipped labels; Payee Rules full size inside Settings; Save and Continue in the bottom
  bar; no "Sync off" footer and no "Sync Now" menu item.

## 5. Full suites and audits

```sh
cd apps/ios
xcodebuild test -scheme ldgr -destination 'id=SIMULATOR_UDID' CODE_SIGNING_ALLOWED=NO
xcodebuild test -scheme ldgr -destination 'platform=macOS,arch=arm64' \
  CODE_SIGN_IDENTITY=- CODE_SIGN_STYLE=Manual DEVELOPMENT_TEAM= \
  LDGR_MACOS_ENTITLEMENTS=ldgr-macos/ldgr-macos-adhoc.entitlements
```

Expected: everything passes, including the iPhone accessibility audits (SC-005, SC-006).

## 6. Dormant sync still builds

Build once with `LDGR_SERVER_SYNC` as [apps/ios/DORMANT.md](../../apps/ios/DORMANT.md)
describes; the sync entries reappear there and nowhere in the alpha build (FR-010).
