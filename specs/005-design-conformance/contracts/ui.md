# UI contract: Design conformance (spec 005)

What each in-scope screen must look like and keep, per platform. "Keep" lists what doesn't
change (FR-011). Pieces in *italics* are the design layer in [data-model.md](../data-model.md).
Boards: iPhone [01](../mockups/01-vault-threshold.png) [02](../mockups/02-settings-security.png)
[03](../mockups/03-accounts.png) [04](../mockups/04-export.png) [05](../mockups/05-dark.png);
Mac [06](../mockups/06-mac-vault.png) [07](../mockups/07-mac-settings.png)
[08](../mockups/08-mac-accounts.png) [09](../mockups/09-mac-dark.png).

Every screen: no system red, green, orange or blue, and no system accent (FR-002); errors in
*EmberMessage*; amounts in *AmountText*; dates in *CivilDateText*; text from text styles
(Dynamic Type); at accessibility sizes rows stack rather than truncate; long names and messages
wrap rather than clip.

## Vault threshold

### Vault setup (`VaultSetupView`, D1: night)

- **iPhone and Mac**: *NightConcourse* with the subtitle "Create Your Vault" and the existing
  explanation; fields in *LockFieldStyle* with their placeholders inside ("e.g. Personal
  Finances", "Master password", "Confirm password"); section labels "Vault Name" and "Master
  Password" in board secondary; *StrengthMeter* (night); mismatch as *EmberMessage* (night
  form: paper text with the ember dot); Continue as *PaperButtonStyle*, stepping down when
  unavailable; "Preparing…" while creating. Mac: no window title (as Unlock).
- **Keep**: `setup.name`, `setup.password`, `setup.confirm`, `setup.continue`; the strength
  check and its 150 ms debounce; the two-step creation and the lock behaviour.

### Recovery code (`RecoveryCodeView`, D7: day sheet)

- **iPhone**: sheet on the ground; instruction on the ground; the code on a white card in ink,
  monospaced, three groups per line; toggle tinted navy; Continue and "Confirm and Create
  Vault" (or "Save New Code") as *ProminentFormButtonStyle*; typo as *EmberMessage*; "Show the
  Code Again" as a plain ink action.
- **Mac**: a 480 pt sheet; the same cards; Continue / Confirm in the bottom bar with
  *.ledgerDefaultAction()* beside Cancel.
- **Keep**: `recovery.code`, `recovery.wroteItDown`, `recovery.continue`, `recovery.entry`,
  `recovery.confirm`, `recovery.error`; no copy or share button, `textSelection(.disabled)`,
  `.privacySensitive()`; the spoken code.

### Recovery unlock (`RecoveryUnlockView`, D7: day sheet)

- **iPhone and Mac**: day sheet over Unlock; instruction, one secure field on a card, the error
  as *EmberMessage*, Open Vault as *ProminentFormButtonStyle* (iPhone) or the default button
  (Mac, 480 pt, sized to its content).
- **Keep**: `recovery.unlockEntry`, `recovery.unlock`, `recovery.unlockError`, `unlock.repair`.

### New master password after recovery (`NewPasswordView` `.afterRecovery`, D1: night)

- **iPhone and Mac**: *NightConcourse* titled "New Master Password" with "Your recovery code
  opened the vault. Choose a new master password to continue."; Lock at the top leading edge
  (iPhone) or trailing (Mac toolbar) as today; fields in *LockFieldStyle*; *StrengthMeter*
  (night); "Save and Continue" as *PaperButtonStyle*.
- **Keep**: `newPassword.password`, `newPassword.confirm`, `newPassword.save`; the ledger stays
  closed until saved; `interactiveDismissDisabled`.

### Vault Can't Be Opened (`StoreProblemView`)

- **iPhone**: ground; the message as *EmberMessage* on a card, the detail in muted text; Reset…,
  then the RESET field, Delete Vault Data (Ember Text, enabled only once RESET is typed) and
  Cancel (ink) on one card; the footer as today.
- **Mac**: a 480 pt column of *MacCard*s centred on the ground, the same contents.
- **Keep**: `storeProblem.message`, `storeProblem.reset`, `storeProblem.confirmReset`,
  `storeProblem.delete`; every message; no reset for "too new" and "unsafe".

## Settings and security (day)

### Settings (`SettingsView`)

- **iPhone**: grouped list on the ground; sections Security, Statement Import, Data, Vault, then
  Lock Vault in Ember Text; no row icons (D6); no Sync row (D2).
- **Mac**: a 760 × 560 pt sheet (D11) in two columns of *MacCard*s (left: Security, Statement
  Import; right: Data, Vault, Lock Vault), section labels Subheadline semibold secondary, Done
  as the default button; Payee Rules and CSV Profiles open inside the sheet at its size (R5).
- **Keep**: `settings.changePassword`, `settings.newCode`, `settings.rules`, `settings.export`;
  the device-unlock toggle behaviour, the two lock pickers, footers' copy.

### Change Master Password (`NewPasswordView` `.change`)

- **iPhone**: sheet on the ground; one card with Current, New and Confirm; *StrengthMeter*
  (day); the footer; Save as *ProminentFormButtonStyle*; errors as *EmberMessage*; the changed
  state "Master password changed." with an ink check and Done.
- **Mac**: a 480 pt sheet; labelled rows on one *MacCard*; Cancel and Save (default) in the
  bottom bar; no Save inside the form.
- **Keep**: `changePassword.current`, `changePassword.new`, `changePassword.confirm`,
  `changePassword.save`.

### New Recovery Code (`NewRecoveryCodeFlow`)

- **iPhone and Mac**: the current-password step as a day sheet (Mac 480 pt) with Continue
  prominent; then the recovery code screens above; the saved state on a card.
- **Keep**: `newCode.current`, `newCode.continue`, `newCode.saved`, `newCode.done`.

### Payee Rules and CSV Profiles (`ImportRulesView`)

- **Mac**: inside the Settings sheet at its size (R5); "Add Rule" visible in the bottom bar.
- **Keep**: `rule.add`, `rule.row.*`, `rule.account`, `rule.save`, `rule.error`; the iPhone
  layout (already conforming).

## Accounts

### Accounts (`AccountListView`)

- **iPhone**: ground; one card per account type (D6); disclosure chevrons in ink; every total
  as *AmountText* (ink, "−"), stacked commodities with the commodity in muted text.
- **Mac**: the same cards in two columns when the content is at least 700 pt wide, one column
  below that (D8); no "Sync off" footer in the sidebar (D2).
- **Attention and actions**: the partial-total mark (orange today) is an Ember Text word;
  errors are *EmberMessage*. iPhone swipe actions: Restore tinted Accent Fill, Archive tinted
  Muted, Rename the system default; no system blue or orange.
- **Keep**: `account.<name>`; order, collapsing, archived filter, toolbar actions.

### Register (`AccountRegisterView`)

- **iPhone**: the balance on a card with the amount-display figure (D3); rows in the transaction
  list grammar: payee semibold (and "Pending" when pending), "Dec 10 · Utilities ← Checking"
  in muted footnote, the amount trailing as *AmountText* with "inferred" in muted caption before
  it, the running balance in muted footnote; no status icons.
- **Mac**: the balance on a *MacCard*; a `Table` (D9) with Date, Description (payee + muted
  route; "Pending" when pending), Account (only with sub-accounts), Amount (muted "inferred" +
  ink amount, trailing) and Balance (trailing); no Status column, no alternating backgrounds;
  "Showing N of M" and Load More as today.
- **Unknown amount**: "Amount unknown" (orange today) is an Ember Text word.
- **Keep**: `register.balance`, `register.row`; search, filters, paging, double-click / tap to
  edit, VoiceOver row labels (which already say "inferred").

### New / Edit Account (`AccountFormView`)

- **iPhone**: ground; Type, then Name and "Commodity (optional)" with visible labels on one card;
  the hint as the footer; errors as *EmberMessage* without the "Conflict:" prefix.
- **Mac**: a 480 pt sheet, labels aligned on one *MacCard*, Add / Save as the default button.

### Opening Balances (`OpeningBalancesView`)

- **iPhone**: ground; Date and Offset Account on one card; each balance with Account and a
  visible "Amount" label, the amount field ink, semibold, monospaced, the commodity muted;
  footer example "−250.00".
- **Mac**: a 760 pt sheet in two columns (left: date, offset and its footer; right: balances),
  no visible "Commodity" label (VoiceOver keeps it), Save as the default button.

### Commodities & Prices (`CommoditiesView`)

- **iPhone and Mac**: ground; rows: symbol semibold, "N decimal places" in muted footnote, the
  latest price as *AmountText* trailing with its date in `.full` muted; the single-commodity
  screen: definition card, Remove Definition in Ember Text, prices with `.full` dates.

## Export (`ExportFlow`)

- **iPhone and Mac**: "What to export" reads "Everything" / "Dates and accounts" (D4, D12); at
  accessibility sizes it becomes a two-row list; account checkmarks in ink (no
  `Color.accentColor`); reconciliation figures as *AmountText*; Mac review gains column
  headings Opening, Increases, Decreases, Closing.
- **Mac sheet cards** (D10, revised 2026-12-31): the export sheet and the statement and journal
  import sheets (`StatementImportView`, `JournalImportView`) keep the grouped form's own section
  fill, now on the concourse ground; their boards and content don't change.
- **Keep**: `export.*` and `import.*` / `journal.*` identifiers; the warning alert; the staging
  and cleanup behaviour.

## Dormant sync (D2)

Compiled only with `LDGR_SERVER_SYNC`: the Settings "Sync" row, the iPhone toolbar sync
indicator, the Mac sidebar footer and its button, and the Vault menu's "Sync Now" (⌘R). The
Mac gear's help text is "Settings".

## Register row field (FFI)

`FfiRegisterRow` gains `sequence<string> counterpart_account_ids` (`ldgr.udl`), surfaced as
`RegisterRow.counterpartAccountIds` in `LdgrSwift` ([data-model.md](../data-model.md)).
