# Design model: Design conformance (spec 005)

No persisted entities change. This file describes the presentation pieces the plan adds
([research R1](research.md#r1-a-small-shared-design-layer-instead-of-per-screen-styling)) and
the one additive FFI field ([R6](research.md#r6-the-register-route-needs-one-field-from-rust)).
Colours are the assets in `apps/ios/ldgr/Resources/Assets.xcassets`; the rules are DESIGN.md's.

## Design layer (`apps/ios/ldgr/Sources/Views/Design/`)

| Piece | What it does | Used by | Rules |
| --- | --- | --- | --- |
| `.ledgerGround()` | Hides the scroll background and puts Concourse Grey (`LedgerGround`) behind the content | every in-scope day screen | Concourse ground |
| `.ledgerForm()` | `.ledgerGround()` plus `.formStyle(.grouped)` on the Mac | in-scope forms | R4 |
| `MacCard` | `controlBackgroundColor` fill, 10 pt radius, 50% separator hairline, 12 × 9 pt rows (moved from `TransactionEditor`) | Mac Settings, Accounts, register balance, Commodities, sheets (D10) | Tonal Step, Mac cards |
| `ProminentFormButtonStyle` | iPhone in-form primary action: full width, Accent Fill with the white label, 50 pt tall; disabled steps down in tone (a paler fill and muted label) | setup (day pieces), change password, recovery code, recovery unlock, New Recovery Code | Brand Accent, FR-008 |
| `.ledgerDefaultAction()` | Mac bottom-bar default button: `.borderedProminent` tinted Accent Fill, `.keyboardShortcut(.defaultAction)` | every in-scope Mac sheet | Brand Accent, #432 |
| `PaperButtonStyle` | Paper capsule on navy (moved from `UnlockView`) | Unlock, setup, new password after recovery | Night concourse |
| `NightConcourse` | Navy ground edge to edge, glyph, wordmark, a subtitle, a column at most 420 pt wide that scrolls at large text, no Mac window title, `.preferredColorScheme(.dark)` | Unlock, setup, new password after recovery (D1) | Night concourse, FR-007 |
| `LockFieldStyle` | Lock Field fill, 10 pt radius, paper text and caret, board-secondary placeholder | the three night screens' fields | Night concourse |
| `EmberMessage` | Icon and text in Ember Text as one accessibility element whose label is the message | every error and attention message in scope | Ember Text Rule; memory: one element |
| `StrengthMeter` | Four segments and a word ("Too short", "Too easy to guess", "Good", "Strong"); segments in ink (day) or paper (night); a weak word in Ember Text (day) or with an ember dot (night); warning and suggestions in muted text | setup, both password screens | Words First, FR-006 |
| `AmountText` | A `CommodityAmount` as `shown(_:)`: semibold, monospaced digits, ink (paper on a board), commodity optionally muted | Accounts, register, Opening Balances, Commodities, Export review | Ink Not Red, True Minus, Tabular Figures |
| `CivilDateText` | A civil date as `.day` ("Dec 10") or `.full` ("Dec 1, 2026"), Gregorian, user locale | register, Commodities | FR-005 |

### `CommodityAmount.shown(_:)`

- **Input**: the exact amount and commodity, the display precisions.
- **Output**: `display(_:)` with a leading `-` replaced by `−` (U+2212). Never changes the
  stored amount; `display` stays the exact text for spoken labels and tests.
- **Validation**: an amount that rounds to zero shows no sign, as `isNegative` already defines.

### `AmountText` and accessibility

- **Shown text**: `shown(_:)`, so the element's visible text and its accessibility value read
  "−1284.33 USD". UI tests that read an amount see the true minus.
- **VoiceOver label**: unchanged where a row already builds one from `display` (for example the
  register's "amount -120.00 USD, inferred", which VoiceOver reads as "minus"); `display` stays the exact
  text for those labels and for unit tests.

## Register row: counterpart accounts

| Layer | Field | Meaning |
| --- | --- | --- |
| `ldgr-core` `storage::register::RegisterRow` | `counterpart_account_ids: Vec<String>` | Account ids of the transaction's other postings, in posting order, without the row's own account |
| `ldgr-ffi` `FfiRegisterRow` (`ldgr.udl`) | `sequence<string> counterpart_account_ids` | Same |
| `LdgrSwift` `RegisterRow` | `counterpartAccountIds: [String]` | Same |

- **Filled by** the query that builds the page, from postings it already reads; no extra query
  per row (N-09).
- **Shown as** "To ← From" with leaf names when there is exactly one counterpart (the arrow
  points by the row's sign), otherwise "N postings", like the transaction list row.
- **Unchanged**: persisted data, the register's order `(date, id)` and paging.
