# CI on a self-hosted Mac (temporary)

When GitHub's hosted macOS runners are short of capacity, the macOS jobs can run on the
maintainer's own Mac instead. It's a switch, not a second CI: the jobs, their names, and the
required `CI` check stay the same, so branch protection (`kafkade/github-infra`) needs no
change.

| Workflow | Job | Hosted runner |
| --- | --- | --- |
| `ci.yml` | Apple (macOS) | `macos-latest` |
| `ci.yml` | Apple (iOS) | `macos-latest` |

## How the switch works

- The repository variable `MACOS_RUNNER` holds the runner's labels as a JSON list. When it's
  unset, the macOS jobs run on GitHub's images. The choice is made once per run (*Detect changes*)
  and logged as a notice.
- **A fork's pull request always runs on GitHub's runners.** The repository is public, and a
  self-hosted runner runs a pull request's code as the maintainer's user. Only pull requests from
  this repository's own branches and runs started by hand go to the Mac.
- **The nightly run always uses GitHub's runners**, and a merge to `main` doesn't run these jobs
  ([which UI tests run when](ci-ui-tests.md)).
- **Pull requests run no Mac UI tests here**, because those take over the pointer and keyboard.
  The iPhone's key journeys still run, in the simulator. The label `full-ui` or a run started by
  hand runs all of them, on the Mac too.
- The iOS tests use the simulator named in `MACOS_RUNNER_SIMULATOR`, so other projects' tests
  don't interrupt them. When it's unset they take the newest iPhone, as on hosted runners.
- Before the Apple jobs build, and again right before the app tests,
  `.github/scripts/wait-for-xcodebuild.sh` waits up to 30 minutes for
  other projects' `xcodebuild test` runs. Concurrent UI test runs fail each other.
- The Rust build cache is skipped on the Mac: it would prune the runner's cargo registry and
  upload its builds for GitHub's runners to restore.

## Set up the runner (once)

1. Require approval for every outside contributor's workflow runs, a second guard behind the
   fork check:

   ```sh
   gh api -X PUT repos/kafkade/ldgr/actions/permissions/fork-pr-contributor-approval \
     -f approval_policy=all_external_contributors
   ```

2. Download the runner into a folder of its own, with the commands from *Settings → Actions →
   Runners → New self-hosted runner* (macOS, ARM64), then register it as `ldgr-mac`:

   ```sh
   ./config.sh --url https://github.com/kafkade/ldgr --name ldgr-mac --labels ldgr-mac \
     --work _work --unattended \
     --token "$(gh api -X POST repos/kafkade/ldgr/actions/runners/registration-token -q .token)"
   ```

3. Give it its own Rust setup, so jobs don't install into `~/.cargo` and `~/.rustup`. In the
   runner folder's `.env`, with absolute paths (`~` isn't expanded):

   ```text
   CARGO_HOME=<runner folder>/_rust/cargo
   RUSTUP_HOME=<runner folder>/_rust/rustup
   ```

4. Let Mac UI tests run without a password prompt (once per Mac). Without it they fail with
   *Timed out while enabling automation mode*:

   ```sh
   automationmodetool enable-automationmode-without-authentication
   ```

5. Create the simulator the iOS tests use:

   ```sh
   xcrun simctl create "ldgr UI tests (iPhone 17 Pro)" "iPhone 17 Pro"
   ```

## Turn it on

```sh
./svc.sh install && ./svc.sh start      # in the runner folder, while logged in
gh variable set MACOS_RUNNER_SIMULATOR -R kafkade/ldgr --body "ldgr UI tests (iPhone 17 Pro)"
gh variable set MACOS_RUNNER -R kafkade/ldgr --body '["self-hosted", "macOS", "ARM64", "ldgr-mac"]'
```

Set `MACOS_RUNNER` last, once the runner shows as online: from then on new runs wait for it.
Jobs already queued for a hosted runner stay there; push a commit to choose again.

## Turn it off

```sh
gh variable delete MACOS_RUNNER -R kafkade/ldgr
gh variable delete MACOS_RUNNER_SIMULATOR -R kafkade/ldgr
./svc.sh stop                           # in the runner folder, once it's idle
```

## While it's on

- One runner runs one job at a time, so the macOS jobs run one after another.
- Keep the Mac awake and logged in. During a full run (label `full-ui`, or started by hand) leave
  it alone and unlocked: the Mac UI tests use the pointer and keyboard.
- `ci-retry.yml` doesn't apply: a job waiting for the Mac stays queued instead of being
  cancelled after 15 minutes.
- The Mac uses the Xcode it has, which can be newer than the hosted image's. Note it in the pull
  request when a failure happens on only one of them.
