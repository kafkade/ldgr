# Dormant Apple surfaces

The alpha ships one iPhone + Mac app ([ADR-012](../../docs/adr/012-iphone-mac-first-product-direction.md), D-01 and D-11). These parts of `apps/ios` are **dormant**:

| Surface | Sources | Status |
| --- | --- | --- |
| Apple Watch app and complications | `ldgrWatch/` (incl. `ldgrWatch/Widgets/`, target `ldgrWatchWidgets`) | Still in `project.yml` and embedded by the iOS target until the targets are consolidated (#360). |
| iOS widgets | `ldgrWidgets/` | Same as above. They read financial summaries from the App Group, a plaintext side channel the alpha removes (#375). |
| Siri / App Intents | `ldgr/Sources/Intents/` | Compiled into the iOS app target (not a separate target) until #360 removes them. |
| Self-hosted server sync UI | `ldgr/Sources/Services/ServerConfig.swift`, `ldgr/Sources/Views/Sync/EmergencyKitView.swift`, the server parts of `SyncSettingsView.swift` and `SyncManager.swift` | Compiled only with `LDGR_SERVER_SYNC`; off in alpha builds. |

To build the server sync UI for the dormant server path:

```sh
(cd bindings/swift && LDGR_FFI_FEATURES=server-sync ./build-xcframework.sh)
(cd apps/ios && xcodegen generate)
LDGR_SERVER_SYNC=1 xcodebuild build -project apps/ios/ldgr.xcodeproj -scheme ldgr-macos \
  SWIFT_ACTIVE_COMPILATION_CONDITIONS='$(inherited) LDGR_SERVER_SYNC'
```

Don't add features to dormant surfaces; fix them only for security or to keep the shipped app building.
