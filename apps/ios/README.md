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
| `ldgr` (test action) | iOS Simulator / macOS | Hosted `ldgrTests`: vault lifecycle, relaunch and app-linked SQLCipher ciphertext |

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
xcodebuild test -scheme ldgr -destination 'platform=macOS,arch=arm64' \
  CODE_SIGNING_ALLOWED=NO
# Replace SIMULATOR_UDID with an available iPhone simulator from `xcrun simctl list`.
xcodebuild test -scheme ldgr -destination 'id=SIMULATOR_UDID' \
  CODE_SIGNING_ALLOWED=NO
```

Both destinations use bundle ID `com.kafkade.ldgr`. The shared, committed
`ldgr/Info.plist` is not rewritten by XcodeGen. SDK-specific entitlements configure
the Mac sandbox (`ldgr-macos/ldgr-macos.entitlements`), iOS complete Data Protection
(`ldgr/ldgr.entitlements`), CloudKit container `iCloud.com.kafkade.ldgr` and the
prefixed `com.kafkade.ldgr` Keychain group. The vault lives in Documents inside
the signed app's container.

CI builds Mac, iOS Simulator and unsigned iOS-device apps, checks their SQLCipher
linkage and dormant containment, and runs package and app tests on both platforms.
CI tests are unsigned and do not test Keychain, biometrics, sandbox enforcement or
CloudKit access. Those require provisioned builds (#358/#385); entitlement
configuration alone does not enable sync or implement key custody.
Debug XCTest hosts use an isolated temporary vault path, never the developer's
Documents vault.

## Architecture

The app is a thin SwiftUI layer over `LdgrClient` (from `bindings/swift/`):

```text     ┌────────────┐     ┌──────────┐
│  SwiftUI    │ ──► │ LdgrClient │ ──► │ ldgr-ffi │ (Rust, via UniFFI)
│  Views      │     │ (async)    │     │          │
└─────────────┘     └────────────┘     └──────────┘
                          │
                    ┌─────┴──────┐
                    │  Keychain  │ (session key, biometric ACL)
                    └────────────┘
```

### Key Files

| File | Purpose |
| ---- | ------- |
| `Sources/LdgrApp.swift` | App entry, scene phase monitoring, auto-lock |
| `Sources/AppState.swift` | Observable state machine (noVault → locked → unlocked) |
| `Sources/Services/KeychainManager.swift` | Session key storage with biometric access control |
| `Sources/Services/BiometricManager.swift` | Face ID / Touch ID capability detection |
| `Sources/Views/VaultSetupView.swift` | Create vault flow with recovery key display |
| `Sources/Views/UnlockView.swift` | Password + biometric unlock |
| `Sources/Views/HomeView.swift` | Legacy single-screen view (superseded by tab views) |
| `Sources/Views/MainTabView.swift` | Adaptive tab bar (iPhone) / sidebar (iPad) navigation |
| `Sources/Views/Dashboard/DashboardView.swift` | Net worth, recent transactions, quick stats |
| `Sources/Views/Transactions/TransactionListView.swift` | Searchable/filterable transaction list |
| `Sources/Views/Transactions/TransactionFormView.swift` | Add/correct transaction form |
| `Sources/Views/Accounts/AccountListView.swift` | Accounts grouped by type with balances |
| `Sources/Views/Accounts/AccountRegisterView.swift` | Transaction register for a single account |
| `Sources/Views/Investments/InvestmentsView.swift` | Portfolio holdings and allocation chart |
| `Sources/Views/Budget/BudgetView.swift` | Expense category progress bars (current month) |
| `Sources/Services/VaultDataStore.swift` | Shared observable store for vault data across tabs |
| `Sources/Views/SettingsView.swift` | Biometric toggle, auto-lock interval |

### Security Model

- **Session key in Keychain**: After password unlock, the 32-byte vault key is stored
  in the iOS Keychain with `kSecAttrAccessibleWhenUnlockedThisDeviceOnly` and
  `SecAccessControl(.biometryCurrentSet)`.
- **Biometric gating**: The Keychain access control itself triggers the biometric
  prompt — there is no separate `LAContext.evaluatePolicy` call.
- **`.biometryCurrentSet`**: If biometrics change (new fingerprint/face), the Keychain
  item is invalidated. The user must re-enter their password.
- **Auto-lock**: The vault is locked when the app enters the background (configurable
  delay: immediate / 1 min / 5 min / 15 min).
- **Privacy overlay**: Sensitive content is hidden in the app switcher via an opaque
  overlay on `scenePhase == .inactive`.
