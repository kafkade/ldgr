# Dormant Apple surfaces

The alpha ships one iPhone + Mac app ([ADR-012](../../docs/adr/012-iphone-mac-first-product-direction.md), D-01 and D-11). These parts of `apps/ios` are **dormant**:

| Surface | Sources | Status |
| --- | --- | --- |
| Apple Watch app and complications | `ldgrWatch/` (incl. `ldgrWatch/Widgets/`, former target `ldgrWatchWidgets`) | No generated targets or embedded payloads. |
| iOS widgets | `ldgrWidgets/` | No generated target or embedded extension. Legacy App Group cleanup is tracked in #375. |
| Siri / App Intents | `ldgr/Sources/Intents/` | Excluded from the app's sources. |
| Summary writers and transport | `ldgr/Sources/Services/WidgetDataManager.swift`, `WatchConnectivityManager.swift`, `LdgrShared/` | Excluded from the app; no activation, environment injection or summary updates. |
| Separate Mac target | `ldgr-macos/Info.plist` | Unused legacy plist; the single `ldgr` target uses shared resources. `ldgr-macos.entitlements` remains active for the Mac SDK. |
| Budget and Investments screens, legacy Home | `ldgr/Sources/Views/Budget/`, `Views/Investments/`, `Views/HomeView.swift` | Excluded from the app's sources; Reports replaced them (spec 001-reports, D7). They used the removed `balance()` FFI call and `LedgerSnapshot.balances`; reviving them means moving to the report calls (`balanceSheet`, `incomeStatement`, `netWorthSeries`). Budgets and investments are out of the alpha. The Dashboard returned in spec 008 as a new screen over `dashboard(today)`. |
| Self-hosted server sync UI | `ldgr/Sources/Services/ServerConfig.swift`, `ldgr/Sources/Views/Sync/EmergencyKitView.swift`, the server parts of `SyncSettingsView.swift` and `SyncManager.swift` | Compiled only with `LDGR_SERVER_SYNC`; off in alpha builds. |

To build the server sync UI for the dormant server path:

```sh
(cd bindings/swift && LDGR_FFI_FEATURES=server-sync ./build-xcframework.sh)
(cd apps/ios && xcodegen generate)
LDGR_SERVER_SYNC=1 xcodebuild build -project apps/ios/ldgr.xcodeproj -scheme ldgr \
  -destination 'platform=macOS' \
  CODE_SIGNING_ALLOWED=NO \
  SWIFT_ACTIVE_COMPILATION_CONDITIONS='$(inherited) LDGR_SERVER_SYNC'
```

Don't add features to dormant surfaces; fix them only for security or to keep the shipped app building.

Legacy cleanup (#375) must reach old App Group containers on **both** platforms:
`group.com.kafkade.ldgr` (iOS and Mac) and `group.com.kafkade.ldgr.watch` (iOS).
That requires restoring cleanup-only access in the entitlements and relaxing the
project check's current no-App-Groups rule, without compiling or re-enabling any
summary writer. App Group entitlements themselves do not provide read-only access.
