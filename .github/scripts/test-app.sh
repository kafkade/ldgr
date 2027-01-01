#!/usr/bin/env bash
# Runs the app's hosted tests (ldgrTests) and the planned UI tests, then checks in the log that
# they really ran: xcodebuild succeeds when a selected test doesn't exist.
#
# Usage: UI_TESTS=<plan> test-app.sh <name> <xcodebuild arguments>...
#   UI_TESTS   a plan from ui-test-plan.sh: `full`, `none`, or `Class` and `Class/testMethod`
#   <name>     names the build folder, log and result bundle in $RUNNER_TEMP
#
# Run it in apps/ios, after `xcodegen generate`.
set -euo pipefail

name=$1
shift
out="$RUNNER_TEMP/$name"

# What must have passed, as it appears in the log.
expected=(
  "AppTests testVaultLifecycleAndRelaunch]' passed"
  "AppTests testAppWorkingStoreEncryptedAtRest]' passed"
  "AppTests testHostUsesTemporaryVaultDirectory]' passed"
)
# The accessibility audits run on their own (run-audits.py): their verdicts vary, so they mustn't
# decide whether this passes. Every finding on the Mac is advisory, so there CI doesn't run them.
select=(
  -skip-testing:ldgrUITests/ExportUITests/testExportPassesAccessibilityAudit
  -skip-testing:ldgrUITests/ReportsUITests/testReportsPassAccessibilityAudit
  -skip-testing:ldgrUITests/VaultUITests/testVaultScreensPassAccessibilityAudit
  -skip-testing:ldgrUITests/AccountsUITests/testAccountsPassAccessibilityAudit
  -skip-testing:ldgrUITests/DashboardUITests/testDashboardPassesAccessibilityAudit
)
case "$UI_TESTS" in
  "") echo "::error::UI_TESTS is empty: no plan for the UI tests"; exit 1 ;;
  full)
    expected+=(
      "VaultUITests testCreateVaultThenUnlockAfterRelaunch]' passed"
      "AccountsUITests testDemoAccountBalancesAndRegister]' passed"
      "TransactionsUITests testAddFromToEditNoteAndTagThenDelete]' passed"
      "ImportUITests testImportAStatementDecideAndReimport]' passed"
      "JournalImportUITests testPreviewAndImportAJournal]' passed"
      "JournalImportUITests testAJournalWithProblemsImportsNothing]' passed"
    ) ;;
  none) select+=(-skip-testing:ldgrUITests) ;;
  *)
    select+=(-only-testing:ldgrTests)
    for test in $UI_TESTS; do
      select+=("-only-testing:ldgrUITests/$test")
      case "$test" in
        */*) expected+=("${test%%/*} ${test#*/}]' passed") ;;
        # Some classes skip their tests unless asked (ScreenshotsUITests); the suite still passes.
        *) expected+=("Test Suite '$test' passed") ;;
      esac
    done ;;
esac

echo "UI tests: $UI_TESTS"
# The job checked this when it started, but building takes minutes, in which another project's
# tests can start (Dec 24, 2026: two overlapping runs lost testmanagerd in the same second).
if [ "${RUNNER_ENVIRONMENT:-}" = self-hosted ]; then
  "$(dirname "${BASH_SOURCE[0]}")/wait-for-xcodebuild.sh"
fi
xcodebuild test -project ldgr.xcodeproj -scheme ldgr \
  -derivedDataPath "$out" -resultBundlePath "$out.xcresult" \
  "${select[@]}" "$@" | tee "$out.log"

missing=0
for line in "${expected[@]}"; do
  if ! grep -qF "$line" "$out.log"; then
    echo "::error::$name: not found in the log: $line"
    missing=1
  fi
done
exit "$missing"
