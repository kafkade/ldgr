---
version: 1
slug: "ws-transactions-transactionformview-swift-7f8ddf17"
primary_target: "apps/ios/ldgr/Sources/Views/Transactions/TransactionFormView.swift"
related_targets: ["apps/ios/ldgr/Sources/Views/Transactions/TransactionListView.swift","apps/ios/ldgr/Sources/Views/Mac/MacRootView.swift"]
---

# Transactions: entry and detail (iPhone + Mac) — surface brief

Mode: Operate. World: Departure Board (see the Dashboard brief): light grey ground #F6F6F4, white cards, one navy #163B66 board (paper type, #9FB6D0 secondary, #0F2A4A strip), ember #D14D41 only for attention, SF throughout, native controls. Job (R-05): add, edit and delete balanced transactions with payee, date, status, note and tags; locale-aware exact amounts; nothing like a spreadsheet. Chosen by the user on 2026-12-06: "From → To" for entry, and on the Mac the transaction detail as the "Edit in context" right-hand inspector. Sketches: .impeccable/mocks/decision/form-fromto.html (entry), form-context.html (Mac inspector).

## Direction contract

THESIS: an everyday entry moves one amount from one account to another, typed once and balanced by construction; full double entry is one tap away and always shows whether it balances — refusing the debit/credit grid.

OWN-WORLD: white cards on light grey; postings on the navy board as rows (account, kind, amount; inferred amounts in italic light blue with the word "inferred" for VoiceOver); a dark-navy balance strip under the board stating the balance in words with a dot (light blue when balanced, ember when not); tag chips in light-blue tint; the amount figure large, light weight, tabular, in navy.

STORY: the owner taps +, types the amount, picks From and To, checks payee/date/status, optionally a note and tags, and adds. On the Mac, selecting a transaction shows it in the inspector beside the list to correct and save in place, or delete with confirmation.

FIRST VIEWPORT: iPhone sheet — Cancel / New transaction / Add; Amount card (large figure + commodity); navy board with From (−) and To (+) and "Split into more postings…", balance strip; details card (payee, date, status); note and tags card. Split mode replaces From/To with posting rows, "Add posting", and the live strip ("Balanced", "Off by 12.50 USD", "One amount will be inferred: 86.42 USD"). Mac — list on the left, inspector on the right (title, Save, details card, postings board, note and tags, Delete…); + / ⌘N opens the From → To sheet.

FORM: surface round over the Departure Board world; dealt structures "Edit in context" (lead), "From → To", "Amount first"; user chose From → To with the Mac detail as Edit in context; seed: none (pinned) — "I like the From -> To option but the transaction detail view in the mac I'd like to be more like the "Edit in context" in the right panel".

FINISH: unreviewed and undocumented is unfinished; this build ends with the finish review, the verdict, DESIGN.md, and every shipping raster carrying its provenance
