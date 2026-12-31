# Quickstart: validating amounts in the owner's number format

How to show the feature works. Rules are in [data-model.md](data-model.md); the surfaces and
APIs in [contracts/showing-amounts.md](contracts/showing-amounts.md).

## 1. Rust rule and FFI

```sh
cargo test -p ldgr-core --all-features accounting::quantity   # display_localized cases and round-trip property
cargo test -p ldgr-core --all-features storage::register      # search in a number format
cargo test -p ldgr-ffi -- show_amount register                # FFI export and query field
```

Expected: `display_localized` gives `55,182.63` (en_US), `55.182,63` (de_DE), `55 182,63` with
U+202F (fr_FR), `12,34,567.00` (en_IN), `1234,50` and `12.345,50` (es_ES), `−1,284.33` for a
negative, `0.00` for −0.004 at two places, the stored decimals unchanged with no precision, and
an error for clashing separators.

## 2. LdgrSwift

```sh
(cd bindings/swift && ./build-xcframework.sh && swift test)
```

Expected: `NumberFormat(locale:)` reads the R2 table (separators, group sizes, minimum grouping
2 for es_ES and pl_PL); `LdgrAmount.shown` matches section 1; a register search for `1.950,00`
with the de_DE format finds 1950.00, `12.50` with it doesn't.

## 3. The app, in US English and three other regions

```sh
(cd apps/ios && xcodegen generate)
# iOS (pick an idle simulator; see apps/ios/README.md)
xcodebuild test -project apps/ios/ldgr.xcodeproj -scheme ldgr -destination 'id=SIMULATOR_UDID' \
  CODE_SIGNING_ALLOWED=NO -skip-testing:ldgrUITests                       # hosted tests
xcodebuild test -project apps/ios/ldgr.xcodeproj -scheme ldgr -destination 'id=SIMULATOR_UDID' \
  CODE_SIGNING_ALLOWED=NO \
  -only-testing:ldgrUITests/NumberFormatUITests \
  -only-testing:ldgrUITests/ReportsUITests -only-testing:ldgrUITests/AccountsUITests
# macOS: the same -only-testing set, ad hoc signed (apps/ios/README.md)
```

Expected: in US English the balance sheet shows `55,182.63`; `NumberFormatUITests` shows
`55.182,63` (de_DE), `55 182,63` (fr_FR) and the en_IN grouping on Reports, Accounts, the
register and the transactions list, with Checking's balance identical on all four (SC-001,
SC-002), and finds the rent by searching the amount as shown (SC-005).

Run a region by hand: Xcode scheme → Run → Options → App Region, or add
`-AppleLocale de_DE -AppleLanguages (en)` to the launch arguments.

## 4. Nothing stored or exported changes

- `cargo test -p ldgr-core --all-features export` passes unchanged (SC-003): export takes no
  number format.
- Hosted `TransactionDraftTests`: opening and saving each demo transaction in en_US, de_DE,
  fr_FR and en_IN leaves every stored amount unchanged (SC-004).

## 5. VoiceOver (owner, on iPhone and Mac)

With VoiceOver on and the region set to US English, then Germany, then France: move through the
balance sheet, Checking's register and the transactions list. Each amount should be spoken as
one number with its commodity (SC-006). Record the result in the plan's Verification table.

## 6. Screenshots for review

```sh
TEST_RUNNER_LDGR_SCREENSHOTS=1 xcodebuild test -project apps/ios/ldgr.xcodeproj -scheme ldgr \
  -destination 'id=SIMULATOR_UDID' CODE_SIGNING_ALLOWED=NO \
  -only-testing:ldgrUITests/ScreenshotsUITests
```

Compare the Reports, Accounts, register and transactions shots before and after; large figures
must still fit (the 28-digit edge case shrinks as today).
