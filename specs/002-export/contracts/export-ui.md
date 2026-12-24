# Contract: export UI (iPhone and Mac)

One sheet, three steps. Mockups: [mockups/](../mockups/). Identifiers follow `screen.element`.

## Entry points

| Where | Control | Identifier | Notes |
| --- | --- | --- | --- |
| Settings (iPhone and Mac), new **Data** section | **Export…** row | `settings.export` | Closes Settings, then the window shows the warning and the export sheet (never nested in Settings). |
| Mac menu bar, File | **Export…** ⇧⌘E | — | Via `LdgrWindowActions`; disabled while locked or while a sheet is open. |

## Step 1 — Warning (FR-002)

- Title: **Export without encryption?**
- Body: "The file you export isn't encrypted. Anyone, or any app, that gets it can read every
  amount, account, payee, note and tag in it. Once it's saved, ldgr can't protect it or delete
  it."
- Buttons: **Continue** (`export.warning.continue`), **Cancel** (`export.warning.cancel`, the
  default cancel action).
- Shown every time; no "don't show again".

## Step 2 — Options (FR-003, FR-017)

| Control | Identifier | Values |
| --- | --- | --- |
| Format | `export.format` | **hledger journal** (default), **CSV** |
| What to export | `export.scope` | **Everything** (default), **Choose dates and accounts** |
| From / To | `export.begin`, `export.end` | Shown for "Choose…"; each can be left empty ("Beginning", "Latest"). |
| Accounts | `export.accounts` | Account tree with a checkmark per account and an **Include subaccounts** toggle per checked parent (`export.account.<name>`, `export.subaccounts.<name>`); none checked means every account. |
| Prepare | `export.prepare` | Disabled for an invalid range, with the reason under the dates. |
| Cancel | `export.cancel` | Closes the sheet. |

Footnote under the format: journal "Accounts, commodities, prices and transactions. hledger
reads it; ldgr can import it again." CSV "One row per posting, for spreadsheets."

## Step 3 — Review (FR-018, FR-008)

- While preparing: a spinner with "Preparing…" and **Cancel** (calls `cancelExport()`);
  identifier `export.preparing`.
- Summary line (`export.review.summary`): "1,250 transactions · Dec 1 – Dec 31, 2026 · hledger
  journal".
- **Reconciliation** (selection only), `export.reconciliation`: one row per account and commodity
  with Opening, Increases, Decreases and Closing (ledger signs: a credit card's balance is
  negative, as in the register), amounts formatted with the commodity's display precision
  (`accounting::quantity::display`), monospaced digits. VoiceOver reads each row
  as one element: "Checking, US dollars: opening 5,000.00, increases 0.00, decreases
  2,012.18, closing 2,987.82".
- **Notices** (`export.notices`): e.g. "2 balance assertions no longer hold. They're kept as
  comments in the file."
- **Problems** (`export.problems`), replacing Save: "These transactions can't be exported exactly.
  Edit them, then try again." Each row (`export.problem.<n>`, one element) shows the date,
  description and the reason in words (e.g. "The description contains a semicolon (;)").
- **Save to Files…** on iPhone / **Save…** on Mac (`export.save`), suggested name
  `<vault name> <export date>.journal` or `.csv` (characters not allowed in file names replaced
  with `-`).
- **Back** returns to options and drops the prepared bytes.

## Saving (FR-009, FR-010)

- iPhone: the staging file is written, then the system's export picker opens; any outcome
  deletes the staging file and closes the sheet on success ("Exported." confirmation shown
  briefly).
- Mac: `NSSavePanel` as a sheet on the window; the bytes are written to the chosen URL; a failed
  write removes the partial file and shows the error.

## Lock and cancel (FR-011)

- A lock in any step closes the sheet (the unlocked views are replaced), cancels a running
  export, drops the bytes and empties the staging folder; the picker or save panel is dismissed.
- Cancel in any step does the same without locking.

## Accessibility (N-10)

- Every control has a label; the reconciliation table works at the largest text sizes by
  stacking each row's figures; colours carry no meaning on their own (problems use an icon and
  text).

## Debug-only test hooks (`UITestHooks`, `#if DEBUG`)

| Environment | Effect |
| --- | --- |
| `LDGR_EXPORT_DIR=<name>` | Save skips the picker or panel: iPhone stages the file, copies it to `<tmp>/<name>/`, deletes the staging file; Mac writes to `<tmp>/<name>/`. |
| `LDGR_EXPORT_HOLD=1` | iPhone: after staging, wait instead of presenting the picker (for the forced-quit test). |
| `LDGR_EXPORT_DEBUG=1` | Shows a 1 pt element `export.debug.staging` at the window root with the staging folder's file count and, after a save under `LDGR_EXPORT_DIR`, the saved file's byte count. |
