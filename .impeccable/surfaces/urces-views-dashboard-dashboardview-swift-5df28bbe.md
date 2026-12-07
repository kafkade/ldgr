---
version: 1
slug: "urces-views-dashboard-dashboardview-swift-5df28bbe"
primary_target: "apps/ios/ldgr/Sources/Views/Dashboard/DashboardView.swift"
related_targets: ["apps/ios/ldgr/Sources/Views/Mac/MacRootView.swift"]
---

# Dashboard (iPhone + Mac) — surface brief

Mode: Operate. Audience: the vault owner, finance-literate; must feel like a competent app, never a spreadsheet. Job: see where you stand and what's coming due. Constraints: native SwiftUI navigation and controls (NavigationSplitView sidebar on Mac, tab bar on iPhone), Dynamic Type, Dark Mode, SF for UI; brand per brand/brand-guidelines.md. Chosen by the user on 2026-12-05: "Departure Board" with the "Cash forecast" chart (the clock version was rejected as confusing). Supersedes the earlier Private Letter + navy two-tone choice, which stays the fallback. Reference sketch: .impeccable/mocks/decision/r4-forecast.html (Mac window + iPhone, sample data).

Dependency: "Next due" and the forecast need scheduled/recurring transactions, which the alpha does not have yet; until then the board shows an empty state and the chart shows recorded history only, never an unlabelled estimate.

## Direction contract

THESIS: what's coming due, set like a station departure board, with the month's cash read as a forecast — refusing the card-grid fintech dashboard and the spreadsheet register.

OWN-WORLD: light grey ground #F6F6F4 with white cards; one navy #163B66 departure board (paper type, light-blue #9FB6D0 secondary, ember #D14D41 dot on the next departure); forecast in navy, solid for recorded history, dashed for the estimate, red dots at bills, ember point for today, lowest point labelled; ldgr mark in the iPhone header.

STORY: the owner sees net worth, how Checking will run through the month and its low point, what's due next and from which account, then recent activity and account balances; taps a departure to open the scheduled transaction.

FIRST VIEWPORT: Mac — sidebar (Dashboard, Transactions, Accounts, Investments, Budget); toolbar search and add; hero card with net worth and "Checking through December" forecast; below, Next due board (Due / Payee / From / Amount) beside Recent; account tiles row. iPhone — ldgr mark and "December · day 5"; hero card with net worth, month change and forecast; Next due board (3 rows); Recent; Liquid Glass tab bar.

FORM: impeccable's pick of the second roll (Swiss railway timetable), chart chosen in a follow-up round; seed:27a8c2435f58708d.

FINISH: unreviewed and undocumented is unfinished; this build ends with the finish review, the verdict, DESIGN.md, and every shipping raster carrying its provenance
