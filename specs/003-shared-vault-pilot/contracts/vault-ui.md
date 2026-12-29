# Contract: vault screens

Screens, copy and identifiers for spec 003 on iPhone and Mac (one SwiftUI target). Mockups:
[vault-iphone.png](../mockups/vault-iphone.png), [vault-mac.png](../mockups/vault-mac.png). Existing identifiers
keep their names; new ones follow `screen.element`. Copy is final unless the maintainer changes it at plan review.

## Words

"Recovery key" becomes **recovery code** in every screen, test and doc string. The vault stays "vault" in the UI.

## Creation (changed)

| Step | Content | Identifiers |
| --- | --- | --- |
| Setup | Unchanged: name, master password, confirm. The policy message is unchanged | `setup.name`, `setup.password`, `setup.confirm`, `setup.continue` |
| Recovery code | Title "Recovery Code". The code in six groups of five, monospaced, selectable off, no copy or share button. "If you forget your master password, this code is the only way back into your vault. Write it on paper and keep it somewhere safe." Toggle "I've written it down" | `recovery.code` (was `recovery.key`), `recovery.wroteItDown`, `recovery.continue` |
| Confirm | "Type the recovery code from your paper. Spaces and dashes don't matter." Field shows a count, "12 of 30 characters". Wrong: "That has a typo. Check each character against your paper." (C1), "A recovery code has 30 characters." (C2) | `recovery.entry`, `recovery.confirm` |

## Unlock (changed)

| Element | Content | Identifiers |
| --- | --- | --- |
| Password | Unchanged | `unlock.password`, `unlock.submit` |
| Recovery link | Button "Use Recovery Code" under Unlock | `unlock.useCode` |
| Errors | Wrong password: "That password doesn't open this vault." (K2–K4). Busy: "ldgr is open somewhere else. Close it there and try again." Rolled back: "This vault's key file is older than one this device has used, so ldgr won't open it." | `unlock.error` |
| Repair question | Alert "Repair and Open?" "ldgr stopped while saving last time. It can finish repairing the vault before opening it." Repair / Cancel | `unlock.repair` |

## Recovery (new)

| Step | Content | Identifiers |
| --- | --- | --- |
| Enter code | Title "Recovery Code". Field (secure, no autocorrect), "Open Vault". Errors: C1 and C2 as above; "This code needs a newer version of ldgr." (C3); "This code doesn't open this vault." (C4, C8) | `recovery.unlockEntry`, `recovery.unlock` |
| New password | Title "New Master Password". "Your recovery code opened the vault. Choose a new master password to continue." Password, confirm, policy message, "Save and Continue". No way to the ledger before saving; locking returns to Unlock with the old password still valid | `newPassword.password`, `newPassword.confirm`, `newPassword.save` |

## Settings › Security (new rows)

| Row | Flow | Identifiers |
| --- | --- | --- |
| "Change Master Password…" | Sheet: current password, new, confirm, Save. Wrong current: K2 message. Done: "Master password changed." | `settings.changePassword`, `changePassword.current`, `changePassword.new`, `changePassword.confirm`, `changePassword.save` |
| "New Recovery Code…" | Sheet: current password, Continue → new code (as in creation) → confirm → "New recovery code saved. Your old code no longer opens this vault, but someone who saw it could still open an older copy of it. A new code doesn't change the vault's key." | `settings.newCode`, `newCode.current`, `newCode.continue`, then `recovery.*` as in creation, `newCode.done` |

The Security footer stays: "Locking closes the vault and clears what's on screen. The master password always
works." Device unlock (Face ID / Touch ID) is unchanged in look; after a password change it keeps working
(the vault key doesn't change).

## Store problem (changed)

Title stays "Vault Can't Be Opened". Body by case; reset stays the typed "RESET" confirmation.

| Case | Body | Reset |
| --- | --- | --- |
| Earlier build (v1 files) | "This vault was made by an earlier test build of ldgr and can't be opened. ldgr hasn't changed it." | Yes |
| Damaged | "The vault's data looks damaged. ldgr hasn't changed it." | Yes |
| Mismatch | "The vault's data doesn't belong to its key file. ldgr hasn't changed it." | Yes |
| Missing / orphan / unreadable | As today | Yes |
| Too new | "This vault was made by a newer version of ldgr. Update ldgr to open it." | No |
| Unsafe engine | "This build of ldgr can't open encrypted data safely. Install ldgr again." | No |

Identifiers: `storeProblem.message`, `storeProblem.reset` (new; reset confirmation keeps its current controls).

## Mac

Same views in the main window and sheets. Settings rows sit in the Security section of the Settings window.
The unlock window shows "Use Recovery Code" as a link-style button under Unlock. No new menu commands.

## Test hooks (Debug only, `UITestHooks`)

| Hook | Effect |
| --- | --- |
| `LDGR_FIXTURE=v1-vault` | Writes a fake vault v1 (`vault.ldgr`, `vault.db`) before launch |
| `LDGR_FIXTURE=damaged-library` | Creates a library and flips one bit of page 1 |
| `LDGR_FIXTURE=needs-repair` | Creates a library and leaves a hot journal |
| `LDGR_FIXTURE=newer-header` | Writes a `library.khdr` with a newer version |

Tests read the recovery code from `recovery.code` on screen, as today; no hook writes a code or key anywhere.

Each hook use stays inside `#if DEBUG` as its nearest directive (`scripts/check-apple-artifacts.sh project`).
