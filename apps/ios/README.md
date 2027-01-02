# ldgr Apple App

SwiftUI app for zero-knowledge personal finance on iOS, iPadOS and macOS.

## Prerequisites

- Xcode 26+ (iOS and macOS SDKs); the app targets iOS 26 / macOS 26
- [XcodeGen](https://github.com/yonaskolb/XcodeGen) for project generation
- Built XCFramework from `bindings/swift/build-xcframework.sh`

The generated `ldgr_ffiFFI.xcframework` bundles slices for iOS (device),
iOS simulator (arm64 + x86_64) and macOS (arm64 + x86_64). SQLCipher uses
Apple's CommonCrypto; never link the system `libsqlite3`, which would bypass
encryption (see `docs/validations/apple-xcframework-sqlcipher.md`). The dormant
watchOS sources are excluded from the generated project.

## Quick Start

```sh
# 1. Build the Rust XCFramework (from repo root)
cd bindings/swift && ./build-xcframework.sh

# 2. Generate the Xcode project
cd apps/ios
brew install xcodegen  # if not installed
xcodegen generate

# 3. Open in Xcode
open ldgr.xcodeproj
```

## Target and tests

The XcodeGen project (`project.yml`) defines **one native multiplatform app target**
(N-06) and app-hosted tests (N-07):

| Scheme | Platform | Notes |
| ------ | -------- | ----- |
| `ldgr` | iOS 26+ / macOS 26+ | Shared SwiftUI sources and assets; native Mac navigation and commands |
| `ldgr` (test action) | iOS Simulator / macOS | Hosted `ldgrTests`: vault lifecycle, relaunch and app-linked SQLCipher ciphertext. `ldgrUITests`: the app's screens driven with XCUITest |

The iOS and macOS destinations share the same SwiftUI views. Genuinely platform-specific
APIs (UIKit colours, tab-bar toolbar placements, `UIPasteboard`, keyboard
modifiers) are isolated behind `#if os(iOS)` / `#if os(macOS)`
guards, with the cross-platform shims collected in `ldgr/Sources/PlatformCompat.swift`.
Watch, widgets, Siri and their summary writers are excluded entirely; see
[DORMANT.md](DORMANT.md). The only App Group entitlement, `group.com.kafkade.ldgr`, exists so
`LegacyCleanup` can remove summaries earlier builds left there; nothing writes to it
(`scripts/check-apple-artifacts.sh project` enforces this).

### Building and testing

```sh
xcodegen generate
xcodebuild build -scheme ldgr -destination 'platform=macOS' CODE_SIGNING_ALLOWED=NO
xcodebuild build -scheme ldgr -destination 'generic/platform=iOS Simulator' \
  CODE_SIGNING_ALLOWED=NO
# macOS: UI tests need a signed runner, so sign ad hoc with the sandbox-only entitlements.
xcodebuild test -scheme ldgr -destination 'platform=macOS,arch=arm64' \
  CODE_SIGN_IDENTITY=- CODE_SIGN_STYLE=Manual DEVELOPMENT_TEAM= \
  LDGR_MACOS_ENTITLEMENTS=ldgr-macos/ldgr-macos-adhoc.entitlements
# Replace SIMULATOR_UDID with an available iPhone simulator from `xcrun simctl list`.
xcodebuild test -scheme ldgr -destination 'id=SIMULATOR_UDID' \
  CODE_SIGNING_ALLOWED=NO
# Only the UI tests (or only the hosted tests): add -only-testing:ldgrUITests
# (or -skip-testing:ldgrUITests).
```

Running the Mac UI tests takes over the mouse and keyboard for a couple of minutes. Use
a Simulator no other project is driving: a shared booted Simulator can send the app to
the background mid-test.

Both destinations use bundle ID `com.kafkade.ldgr`. The shared, committed
`ldgr/Info.plist` is not rewritten by XcodeGen. SDK-specific entitlements configure
the Mac sandbox (`ldgr-macos/ldgr-macos.entitlements`), iOS complete Data Protection
(`ldgr/ldgr.entitlements`), CloudKit container `iCloud.com.kafkade.ldgr` and the
prefixed `com.kafkade.ldgr` Keychain group. The vault lives in Documents inside
the signed app's container.

kafkade-core's Swift package `KafkadeKit` (tag `v0.4.0`, `exactVersion: 0.4.0` in
`project.yml`; AGPL-3.0-only, kafkade's own) provides `KafkadeKeychain` and
`KafkadeProtection` to the app and `KafkadeTestSupport` to `ldgrTests` only. The app
finds its Keychain group in `ldgr/Info.plist`'s `LdgrKeychainAccessGroup`, which the
build fills in as `$(AppIdentifierPrefix)com.kafkade.ldgr`, the same value as the
entitlement, so signed and ad-hoc signed builds agree.

CI builds Mac, iOS Simulator and unsigned iOS-device apps, checks their SQLCipher
linkage and dormant containment, and runs package, app and UI tests on both platforms.
Pull requests run only some of the UI tests: see
[`docs/ci-ui-tests.md`](../../docs/ci-ui-tests.md).
CI's iOS tests are unsigned and its Mac tests ad-hoc signed with the sandbox-only
entitlements; neither tests Keychain, biometrics or CloudKit access. `ldgrTests` check the
Keychain items against `KafkadeTestSupport`'s `KeychainDouble` (`AppState(keychain:)`);
the tests that use the real Keychain skip where the host can't reach it, and run in an
ad-hoc signed Simulator build (`CODE_SIGN_IDENTITY=- CODE_SIGN_STYLE=Manual DEVELOPMENT_TEAM=`). Those require
provisioned builds (#358/#385); entitlement configuration alone does not enable sync or
implement key custody.
Debug XCTest hosts use an isolated temporary vault path, never the developer's
Documents vault.

### UI tests

`ldgrUITests` follows the pattern of kafkade/toku's UI tests. Each test launches the
app on a fresh vault from Debug-only launch hooks (`ldgr/Sources/Services/UITestHooks.swift`,
compiled out of Release; `scripts/check-apple-artifacts.sh project` enforces this):

| Hook | Effect |
| ---- | ------ |
| `LDGR_DATA_DIR=<name>` | The vault lives in `<name>` inside the app's temporary directory; only a bare folder name is accepted. |
| `LDGR_FIXTURE=demo` | On first launch, creates that vault with the fixture password and imports the demo journal (`UITestHooks.demoJournal`, expected balances in its comment), then leaves it locked. |
| `LDGR_FIXTURE=reports\|flags` | The demo journal plus `reportsJournal` (EUR with a price, a fund without one, a parent account with its own postings) or `flagsJournal` (a total too large to represent exactly). |
| `LDGR_FIXTURE=v1-vault` | Writes an earlier build's vault (`vault.ldgr`, `vault.db`, made-up bytes) into the empty folder: the "earlier test build" store problem. |
| `LDGR_FIXTURE=damaged-library` | Creates a library behind the fixture password and flips one bit of `library.db`'s first page: unlocking shows "damaged". |
| `LDGR_FIXTURE=needs-repair` | Creates a library behind the fixture password and leaves a hot `library.db-journal`: unlocking asks "Repair and Open?". |
| `LDGR_FIXTURE=newer-header` | Creates a library and marks `library.khdr` as a newer key-header version: "made by a newer version", no reset. |
| `LDGR_FIXTURE=n09` | The N-09 ledger: 50,000 transactions and 150,000 postings over ten years (`n09Journal`, the shape of the Rust `report_performance_baseline`). |
| `LDGR_TODAY=YYYY-MM-DD` | The day reports and new transactions treat as today. |
| `LDGR_PERF=1` | Reports exposes `reports.debug.shown`: the last report drawn and its request-to-drawn time, no amounts. The window exposes `vault.debug.timing`: the last vault creation's and password unlock's time in the core and the app's peak memory, no secrets. |
| `LDGR_APPEARANCE=light\|dark` | Forces the colour scheme, for screenshots. |
| `LDGR_WINDOW_SIZE=WxH` | Mac: the window's size at launch (`LdgrUITestCase` uses 1024×674, the hosted runners' screen). |
| `LDGR_IMPORT_FIXTURE=csv` | Bank statement import opens `UITestHooks.importStatementCSV` instead of the system file picker. |
| `LDGR_IMPORT_FIXTURE=journal\|journal-bad` | Journal import opens a valid or invalid `UITestHooks` journal instead of the system file picker. |
| `LDGR_FIXTURE=export-problem` | The demo journal plus a transaction whose description contains `;`, which an exported journal can't hold. |
| `LDGR_EXPORT_DIR=<name>` | Export's Save skips the system picker or save panel: the iPhone stages the file and copies it to `<name>` in the app's temporary directory; the Mac writes it there. |
| `LDGR_EXPORT_FAIL=1` | With `LDGR_EXPORT_DIR`, that write fails (a file stands where the folder should be). |
| `LDGR_EXPORT_HOLD=1` | iPhone: Save stages the file and stops before the picker (the forced-quit cleanup test). |
| `LDGR_EXPORT_SLOW=1` | Preparing an export waits until it is cancelled (or a lock ends it) before starting, so a test can cancel it. |
| `LDGR_EXPORT_DEBUG=1` | Shows `export.debug.staging`: files in the export staging folder, and bytes and names saved under `LDGR_EXPORT_DIR`; no ledger data. |

`LdgrUITestCase.makeApp` sets both, turns device unlock off and pins auto-lock so a run
never depends on earlier ones. Its helpers hide the platform differences (tap or click, tab
bar or sidebar, label or value), confirm keyboard focus and the typed length in secure
fields, scroll lazily built rows into view, and on a timeout attach the accessibility tree
and a screenshot and say which screen is showing. Screens carry accessibility identifiers
named `screen.element` (`setup.password`, `recovery.code`, `unlock.submit`,
`sidebar.accounts`, `account.Assets:Bank:Checking`, `register.balance`).

A `Label` with an SF Symbol and a message (an error, a warning) gets
`.accessibilityElement(children: .ignore)`, so it is one element whose label is the message.
Otherwise the symbol is a separate element labelled "Warning", and on iOS 26.5 a test
looking for the message, or VoiceOver, can land on the symbol instead
(`RecoveryCodeView`, `RecoveryUnlockView`, `StoreProblemView`).

No hook writes a recovery code or key anywhere: tests read the recovery code from
`recovery.code` on screen (its spoken label, six groups of five characters) and keep it in
memory. `LdgrUITestCase.createVault()` creates a vault through setup and returns the code.

Covered so far: vault creation with the 30-character recovery code typed back (a typo
refused), relaunch and password unlock (J1); recovery with the code and a new master
password, changing the password and making a new recovery code in Settings › Security,
and the store-problem screens with each `LDGR_FIXTURE` above (`VaultUITests`); the demo
ledger's account balances and a register (J2, J4), and adding a transaction From → To, a
note and tag, the Mac inspector's unsaved-change prompt and a confirmed delete (J3), and importing a checking statement over the demo ledger with a
possible duplicate decided, then finding nothing new on a second import (J5), and the
plaintext export (J12, `ExportUITests`): the warning every time, journal and CSV saved,
problems that stop a journal, a selection's reconciliation, and an empty staging folder
after cancel, lock, a failed write and a forced quit, plus an accessibility audit of each
step. Biometrics,
Keychain custody and CloudKit need provisioned builds (#385) and stay out of these tests.

#### Screenshots for design review

`ScreenshotsUITests` captures the transaction, unlock, import, report and export screens in
light, dark and large text
(Dynamic Type applies on iOS only) as test attachments. It is skipped unless asked for:

```sh
TEST_RUNNER_LDGR_SCREENSHOTS=1 xcodebuild test -project ldgr.xcodeproj -scheme ldgr \
  -destination "id=$SIM_UDID" -only-testing:ldgrUITests/ScreenshotsUITests \
  -resultBundlePath /tmp/shots.xcresult CODE_SIGNING_ALLOWED=NO
xcrun xcresulttool export attachments --path /tmp/shots.xcresult --output-path /tmp/shots
```

On the Mac, screenshots (these and the failure ones) capture the app's window only.

#### Report performance (N-09)

`ReportsPerformanceUITests` times the Dashboard and each report on the N-09 ledger: the
balance sheet, a one-year income statement and ten years of monthly net worth, native and
valued in USD. The Dashboard, the first screen, is sampled cold after unlock (and after a
relaunch); the balance sheet when Reports first opens, and the others after a preset or
currency change and while switching between reports. Each sample is
timed in the app, from the first request not yet answered to the main-queue turn after
the update that shows the report (diagnostic; not a frame-presented signal; the test
fails at 1 s or more), and from the UI test's action until it sees the report (an upper
bound dominated by XCUITest's own waits). The first launch imports the ledger. Build the XCFramework with
`--release` first, so the Rust core is optimized as in a shipped build:

```sh
(cd ../../bindings/swift && ./build-xcframework.sh --release)
TEST_RUNNER_LDGR_PERF=1 xcodebuild test -project ldgr.xcodeproj -scheme ldgr \
  -destination "id=$DEVICE_UDID" -only-testing:ldgrUITests/ReportsPerformanceUITests \
  -resultBundlePath /tmp/perf.xcresult
xcrun xcresulttool export attachments --path /tmp/perf.xcresult --output-path /tmp/perf
```

The timings are printed as `N09 …` lines and attached as "N-09 report timings".

#### Password hashing (spec 003, User Story 5)

`VaultPerformanceUITests` times password hashing at kafkade-core's default settings
(128 MiB, 3 passes, 1 lane) on the device: ten vault creations (each on a fresh folder,
both steps) and ten password unlocks after relaunches, read from the Debug-only
`vault.debug.timing` element (the core call's time and the app's peak memory). Like
the N-09 run it is opt-in and wants the
release XCFramework; run it on the slowest iPhone iOS 26 supports (A13) and on a Mac:

```sh
(cd ../../bindings/swift && ./build-xcframework.sh --release)
TEST_RUNNER_LDGR_PERF=1 xcodebuild test -project ldgr.xcodeproj -scheme ldgr \
  -destination "id=$DEVICE_UDID" -only-testing:ldgrUITests/VaultPerformanceUITests \
  -resultBundlePath /tmp/vault-perf.xcresult
```

It prints `VAULT create|unlock lanes=1 median=… max=… peak_mb=…` lines, attached as
"Vault timings", to compare with the host's `key_header_unlock_baseline`
(`cargo test -p ldgr-ffi --release key_header_unlock_baseline -- --ignored --nocapture`).

### App icon and accent colour

The app icon is the Icon Composer document `ldgr/Resources/AppIcon.icon`: the brand's
cut-paper ember dot and equals layers on navy, with dark (night tile, light-blue equals) and
tinted appearances; the layers are flat and the system adds the shadows and Liquid Glass
highlights. It is a brand file (see `brand/brand-guidelines.md`), listed in
`brand/SHA256SUMS`, so don't edit it here. `BrandGlyph` draws the same two layers
(`BrandGlyphDot`, `BrandGlyphEquals` in the asset catalog) with the icon's light and
shadows; `scripts/check-apple-artifacts.sh project` fails if any copy differs from the
brand's layers. Preview an appearance without building:

```sh
"$(xcode-select -p)/../Applications/Icon Composer.app/Contents/Executables/ictool" \
  ldgr/Resources/AppIcon.icon --export-image --output-file /tmp/icon.png \
  --platform iOS --rendition Dark --width 1024 --height 1024 --scale 1
```

The accent colour (`Assets.xcassets/AccentColor`) is navy `#163B66` in light mode and
light blue `#66A0C8` in dark mode. Buttons filled with `Color.brandAccent` (the asset itself, which a Mac user's
system accent doesn't replace) label with `Color.onAccent`
(`OnAccent`: paper on navy, night on light blue), because white on the light blue is
about 2.8:1. Colours that encode state (errors, warnings, sync
status, the two sides of a conflict) stay semantic and are always paired with text or a
symbol.

## Architecture

The app is a thin SwiftUI layer over `LdgrClient` (from `bindings/swift/`):

```text     ┌────────────┐     ┌──────────┐
│  SwiftUI    │ ──► │ LdgrClient │ ──► │ ldgr-ffi │ (Rust, via UniFFI)
│  Views      │     │ (async)    │     │          │
└─────────────┘     └────────────┘     └──────────┘
                          │
                    ┌─────┴──────┐
                    │  Keychain  │ (vault key, Face ID / passcode)
                    └────────────┘
```

### Key Files

| File | Purpose |
| ---- | ------- |
| `Sources/LdgrApp.swift` | App entry, scene phase monitoring, auto-lock |
| `Sources/AppState.swift` | Observable state machine (noVault → locked → unlocked) |
| `Sources/Services/VaultKeychain.swift` | The vault key and remembered revision items, through `KafkadeKeychain` |
| `Sources/Services/KeychainManager.swift` | Existence check, sweeps, earlier builds' items and the dormant server credentials |
| `Sources/Services/BiometricManager.swift` | Face ID / Touch ID capability detection |
| `Sources/Views/VaultSetupView.swift` | Create vault flow with recovery code display |
| `Sources/Views/RecoveryCodeView.swift` | The recovery code, shown once and typed back |
| `Sources/Views/UnlockView.swift` | Password + biometric unlock, "Use Recovery Code", repair |
| `Sources/Views/RecoveryUnlockView.swift` | Unlock with the recovery code |
| `Sources/Views/NewPasswordView.swift` | New master password after recovery; change it in Settings |
| `Sources/Views/NewRecoveryCodeFlow.swift` | A new recovery code from Settings |
| `Sources/Views/StoreProblemView.swift` | A vault the app won't open, with an explicit reset |
| `Sources/Views/MainTabView.swift` | Adaptive tab bar (iPhone) / sidebar (iPad) navigation |
| `Sources/Views/Reports/ReportsView.swift` | Balance sheet, income statement, net worth over time (R-10) |
| `Sources/Views/Transactions/TransactionListView.swift` | Searchable/filterable transaction list; delete with confirmation |
| `Sources/Views/Transactions/TransactionFormView.swift` | Add/edit sheet and the shared versioned save/delete |
| `Sources/Views/Transactions/TransactionEditor.swift` | From → To or split postings, balance line, note and tags |
| `Sources/Views/Transactions/TransactionDraft.swift` | Form state: locale amounts, keeps untouched postings as stored |
| `Sources/Views/Transactions/TransactionInspector.swift` | Mac inspector editing beside the list |
| `Sources/Views/Transactions/LedgerTextField.swift` | Text field with corrections, predictions and substitutions off (N-03) |
| `Sources/Views/Accounts/AccountListView.swift` | Accounts grouped by type with balances |
| `Sources/Views/Accounts/AccountRegisterView.swift` | Transaction register for a single account |
| `Sources/Services/VaultDataStore.swift` | Shared observable store for vault data across tabs |
| `Sources/Views/SettingsView.swift` | Biometric toggle, auto-lock interval |

### Security Model

- **Vault key in Keychain**: With device unlock on, after a password or recovery-code
  unlock the 32-byte vault key is stored in the device-only item `vault.<library id>`
  (`KafkadeKeychain`'s `KeychainItem.vaultKey`, service `com.kafkade.ldgr`, the app's
  group, `whileUnlocked`, `FaceID.userPresence`: Face ID, Touch ID or the passcode).
  Without a device passcode it can't be saved and device unlock stays off. If it can't be
  used again or stops opening the vault, it is deleted, device unlock turns off and the
  password is asked for; a cancelled prompt or a locked device changes nothing.
- **Remembered revision**: `header-seen.<library id>` (`KeychainItem.headerSeen`,
  device-only, `afterFirstUnlock`) holds the key-header revision Rust returned. The
  library id is read from the key header without a key, before every unlock. It is passed
  into every unlock, so an older key file is refused, and Swift saves what the unlock
  returns as it is (Rust never returns a lower revision than it was given). A reset
  deletes the library's two items and every other ldgr Keychain item. `LegacyCleanup`
  deletes earlier builds' `vault-device-key-v1`, `vault-key.<hex>` and `key-header.<hex>`.
- **Biometric gating**: The Keychain access control itself triggers the biometric
  prompt — there is no separate `LAContext.evaluatePolicy` call. Enrolling a new face or
  finger doesn't invalidate the item, which also opens with the passcode.
- **File protection**: The vault folder gets iOS's complete file protection
  (`KafkadeProtection`'s `FileProtector`) once it exists, and stays in device backups
  (ADR-013 §8). macOS has no protection classes.
- **Auto-lock**: The vault is locked when the app enters the background (configurable
  delay: immediate / 1 min / 5 min / 15 min).
- **Privacy overlay**: Sensitive content is hidden in the app switcher by an opaque
  window above every sheet whenever `KafkadeProtection`'s `shouldCover(_:)` says so
  (any scene phase but `.active`).
