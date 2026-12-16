---
version: 1
slug: "r-sources-views-reports-reportsview-swift-1f54b870"
primary_target: "apps/ios/ldgr/Sources/Views/Reports/ReportsView.swift"
related_targets: ["apps/ios/ldgr/Sources/Views/Mac/MacRootView.swift","apps/ios/ldgr/Sources/Views/MainTabView.swift"]
---

# Reports (iPhone + Mac) — surface brief

Mode: Operate. Audience: the vault owner, on iPhone (a quick look) and Mac (going through the numbers) equally. Job: see the balance sheet at a date, the income statement for a period, and net worth over time (R-10, spec specs/001-reports). Must not feel like a spreadsheet, must not let a chart hide the numbers, must not be crowded; the owner can dig deeper (sections fold open, a line opens its register) and reach explanations (Learn links to documentation written later).

Chosen by the owner on 2026-12-15: structure A, "The Ledger Book", without C's question titles. Reference sketches: .impeccable/mocks/reports/A-light.png and A-sheet.png (invented figures).

## Direction contract

THESIS: one report at a time, its equation posted on the departure board, sections that fold open underneath — refusing the debit/credit grid and the chart-first dashboard.

OWN-WORLD: the established Departure Board world (DESIGN.md): concourse grey ground, white cards, one navy board per screen with paper figures and board-secondary labels, the strip stating completeness in words (ember dot only when something is partial or missing), ink amounts in tabular figures with the true minus, no red/green.

STORY: the owner picks Balance Sheet, Income Statement or Net Worth; reads the equation on the board (Assets − Liabilities = Net worth; Income − Expenses = Net income; net worth now and its change); reads the strip for anything not converted; opens a section's accounts; follows a Learn link when a term needs explaining.

FIRST VIEWPORT: Mac — sidebar (Reports, Transactions, Accounts); toolbar with the segmented report picker, the date or period, and "Value in"; the board full width with the three figures and its strip; below, two columns of section cards (Assets opened; Liabilities, Equity with "Net income, not closed", Learn). iPhone — large title Reports, date and value-in buttons, segmented picker; the board led by net worth with assets and liabilities beneath (three figures don't fit across); folded section cards; at the largest text sizes the board's figures stack and rows put the amount under the name.

NET WORTH: a line chart always paired with a table of the same numbers; partial points shown hollow and named "partial" in words.
