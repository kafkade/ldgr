#!/usr/bin/env bash
# Decides which UI tests a CI run needs (docs/ci-ui-tests.md). UI tests take most of the Apple
# jobs' time, so a pull request runs the key journeys plus the test classes it edits; the whole
# suite runs every night, on demand, and on a pull request labelled `full-ui`.
#
# Input (environment):
#   EVENT      the workflow's event: pull_request, push, schedule, or workflow_dispatch
#   LABELS     the pull request's labels, one per line
#   UI_FILES   JSON list of the files under ldgrUITests (and UITestHooks.swift) it adds or changes
#   LOCAL_MAC  not empty when the Apple jobs run on the maintainer's Mac
#
# Output: `ui-ios=<plan>` and `ui-macos=<plan>`. A plan is `full`, `none`, or a list of
# `Class` and `Class/testMethod` in the ldgrUITests target, for test-app.sh.
# `audits=true` or `false`: whether to run the accessibility audits too (run-audits.py), which are
# in no plan. Their verdicts vary from run to run, so not even editing their class runs them.
set -euo pipefail

# One pass through what the app is for: create a vault and unlock it, read accounts and a
# register, add, edit and delete a transaction. Keep this list short.
KEY_JOURNEYS=(
  VaultUITests/testCreateVaultThenUnlockAfterRelaunch
  AccountsUITests/testDemoAccountBalancesAndRegister
  TransactionsUITests/testAddFromToEditNoteAndTagThenDelete
)

plan() {
  if [ "$1" = full ]; then
    echo "::notice::UI tests: the whole suite ($2)." >&2
    echo "ui-ios=full"
    echo "ui-macos=full"
    return
  fi
  echo "::notice::UI tests on iOS: $1." >&2
  echo "ui-ios=$1"
  if [ -n "${LOCAL_MAC:-}" ]; then
    # They take over the pointer and keyboard of the Mac somebody is working on.
    echo "::notice::No UI tests on macOS: the job runs on the maintainer's Mac. The nightly run covers them." >&2
    echo "ui-macos=none"
  else
    echo "ui-macos=$1"
  fi
}

if [ "$EVENT" != pull_request ]; then
  echo "audits=true"
  plan full "$EVENT"
  exit 0
fi
if grep -qx "full-ui" <<<"${LABELS:-}"; then
  echo "audits=true"
  plan full "label full-ui"
  exit 0
fi
echo "audits=false"

edited=()
files=$(jq -r '.[]' <<<"${UI_FILES:-[]}")
while IFS= read -r file; do
  [ -n "$file" ] || continue
  name=$(basename "$file" .swift)
  # Anything that isn't a plain class name can't be selected safely.
  [[ "$name" =~ ^[A-Za-z0-9_]+$ ]] || { plan full "unusual file name"; exit 0; }
  case "$file" in
    # Each file holds the class it's named after.
    *UITests.swift) edited+=("$name") ;;
    # Helpers and launch hooks that every test uses.
    *) plan full "$name changed"; exit 0 ;;
  esac
done <<<"$files"

tests=(${edited[@]+"${edited[@]}"})
for journey in "${KEY_JOURNEYS[@]}"; do
  case " ${edited[*]-} " in
    *" ${journey%%/*} "*) ;; # its whole class runs already
    *) tests+=("$journey") ;;
  esac
done
plan "${tests[*]}"
