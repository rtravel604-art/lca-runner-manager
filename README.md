# LCA Runner Manager

Windows x64 storage preview for the official GitHub Actions runner. Rust and eframe. The current development build implements storage, cleanup history and storage settings. Other runner-management integrations are pending.

## Build

Use stable Rust MSVC and Visual Studio C++ Build Tools. Run cargo build --release. For the per-user installer use cargo build --release --target x86_64-pc-windows-msvc then ISCC installer/setup.iss with Inno Setup 6. CI is manually dispatched on Windows and retains artifacts for seven days. Builds are unsigned.

## Storage

Only use a dedicated, trusted, single-service installation at C:\actions-runner with the standard _work directory. Never place personal data or source repositories in cleanup folders. Keep development and secrets outside this tree. Do not use shared roots, interactive runners or concurrent administrative changes. A filename alone cannot establish ownership.

Enter the full actions.runner. service name in Settings. Drain jobs, stop the service and set startup to Disabled in Windows Services before maintenance. Manager requires the matching service path, checks local runner processes and holds the listener files exclusively. Restore startup after maintenance. Manager never stops the service for you.

Analyze after changing retention or presets. Sizes are logical bytes under _work and _diag, excluding inaccessible entries and reparse points. Other workspace includes checkouts. Projected savings assume successful removal. Volume free-space delta includes other concurrent writes.

- Quick targets aged .tmp files under _work\_temp.
- Recommended adds old Worker and Runner logs in _diag and stale incremental objects in _work\_build\incremental.
- Deep includes retained-age Cargo archives in _work\_cargo\registry\cache and preserves compiled dependencies.
- Custom selects categories independently.
- Full Build Reset includes generated hashed dependencies under _work\_build\deps and bypasses age only for manual build products. It leaves other target directories untouched.

The build and Cargo directories are opt-in workflow conventions. Existing checkouts and runner tools are measurement only. Review every candidate. Deletion is permanent. Auto runs while Manager is open, respects retention and requires separate approval. Apply settings to persist. Review Logs for skips. Settings and the latest 5000 history lines are local to the Windows profile. Protect that profile and restrict runner write access. A crash can interrupt history recording.

## Private CI migration proposal

Keep hosted Windows checks until a restricted service account passes a private, trusted workflow toolchain probe. Verify Git, Rust, MSVC, SDK and repository-specific tools from that job. Use the official runner configuration wizard locally with a short-lived repository token and a dedicated account. Never register to this public project. Restricted accounts do not isolate hostile code like VMs.

For trusted post-merge jobs trial runs-on: [self-hosted, Windows, X64, lca-ci]. Keep untrusted pre-merge changes on hosted Windows. Verify check names and required gates before switching any trusted pre-merge jobs or retiring Ubuntu triggers. Preserve every verification gate. Roll back by restoring windows-latest and draining the runner. Repository rules require local review.
