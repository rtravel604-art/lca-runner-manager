# Deployment, recovery and acceptance

## Trusted setup

Use a dedicated disposable Windows machine, a trusted private test repository and reviewed workflows. Disable fork and untrusted pull request execution upstream first. Keep owner credentials outside the service profile. GitHub CLI must be authenticated for the interactive operator. Check Security diagnostics and verify the repository. Installation is a one-time administrator operation. Run the verified binary elevated only for installation or required service actions. Close it and reopen unelevated afterwards.

Confirm fresh installation only when ready for jobs to start. The fixed adapter verifies the official Windows x64 archive against its release asset SHA-256 digest. It refuses an existing installation. The official listener receives a temporary token in child environment, removes input variables during argument processing and owns its configuration and credential files. Configuration can start a service immediately. Do not configure untrusted workflows. Administrator access to child process memory remains sensitive.

The current layout supports C:\actions-runner on NTFS, the standard _work folder, computer name and label lca-ci. Require Network Service SID S-1-5-20. Check service account and image in Windows Services and local Administrators membership independently. The direct membership check cannot certify every nested membership, user right or group policy. Network Service is shared. Use a dedicated VM. Protect the service binaries, GitHub CLI and Manager settings with account ACLs. Run actual compiler, SDK and workflow probes inside an approved private job. Manager tool discovery reflects the operator's PATH.

## Recovery

On interruption, inspect the Windows service, local .runner status and GitHub runner list before retrying. Avoid replacing existing files. If partially registered, drain work, remove the registration using GitHub's official config.cmd remove wizard with a fresh removal token, then archive the installation separately. Manager uninstall preserves the runner. A Service Control Manager error can indicate a mismatched image, renamed service, insufficient rights or unexpected account. Check these before attempting to start again.

An expired session requires gh auth login. A failed API refresh leaves results stale. Recheck the exact run ID on GitHub after a write timeout. Redo diagnostics after any service change. After a storage interruption, Manager starts with automatic deletion disabled and no file approvals. Inspect free space, reanalyze and approve the remaining files again. Interrupted deletion cannot be undone. A crash can leave incomplete cleanup history.

## Cleanup boundary

Only generated runner-owned files in the five storage categories qualify. Build and Cargo cleanup assume dedicated _work\_build and _work\_cargo locations configured by the workflow. Use trusted workloads exclusively. Windows SID ownership alone cannot establish provenance. Only approve known generated files. The application's approval records bind each path to volume, file index, length and write timestamp. Files outside the boundaries, multiply linked files and reparse points are rejected. Maintenance requires the exact service stopped and disabled and exclusive image locks. The application rechecks service and process state immediately before disposition by file handle. The lock applies to the installed official binaries. Do not share the root with other installations, concurrent administrators or manually launched copies.

## Acceptance gates

1. From an isolated private fixture, test setup with a clean root and a rejected public target. Validate the service identity and verify the same agent ID remotely. Run a trusted job and inspect actual tool output.
2. Stop after draining, disable startup, verify blocked admission and path replacement under load, then restore startup. Confirm a new listener can reopen the binaries. Check failed jobs, API outage, cancellation, retry and tray restore.
3. Verify silent installer, startup shortcut, toggle behavior, corrupted state recovery and uninstall. Review the uninstaller prompt interactively. The CI smoke script uses a disposable profile and skips optional shortcut creation.
4. Test organization-specific group policy and endpoint protection separately. Never certify job isolation solely from service account identity.

## Proposed private migration

Keep pre-merge builds for untrusted changes on GitHub-hosted Windows. Use a dedicated private test runner and a new trusted post-merge workflow first.

~~~yaml
runs-on: [self-hosted, Windows, X64, lca-ci]
~~~

Verify all existing checks, repository-specific requirements, SDK versions and branch rules locally. Move trusted pre-merge checks only after equivalent results, preserving required status names. Retire Ubuntu triggers only after parity. Roll back to windows-latest and drain the private service. This proposal makes no repository changes.
