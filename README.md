# LCA Runner Manager 0.3

Windows x64 desktop manager for a dedicated official GitHub Actions runner. A Rust/eframe frontend communicates with Windows Service Control Manager, the official runner and GitHub CLI. Windows-only preview, unsigned. Use isolated acceptance machines before production rollout.

## Setup

Install the per-user setup or launch the portable executable. Authenticate the official GitHub CLI installed in Program Files using gh auth login in your interactive Windows profile. Use the OS credential store. The Manager consumes the existing CLI session. Keep separate read-only and administration scopes. Repository runner listing requires repository administration read permission. Actions write permission is needed for job changes.

Enter owner/repository in Overview, then Refresh. The dashboard reads recent repository actions and runner availability. CI Jobs shows running and queued jobs above five recently completed workflow runs. Expand Details for errors, step results, commit IDs and GitHub logs. See [Dashboard guide](CI-JOBS.md). Confirm every cancellation and rerun. A rerun can execute code again. Logs and runner configuration stay local.

For fresh setup, use only a disposable trusted Windows machine. See [installation and recovery](OPERATIONS.md). The manager never registers a runner on launch. Use Settings to enter the official service name, then Apply. Closing Manager and uninstalling leave the runner intact.

## Monitoring and cleanup

Resources samples CPU, RAM, network counters and process I/O every two seconds. Runner totals require a matching configured service and executable. Manager keeps 90 samples. Settings can hide the dashboard in the Windows notification area. Right-click the icon to restore the window, request service changes or exit.

Storage scans the runner work and diagnostic roots. Select eligible generated files under session approvals. Select manual or scheduled categories. Analyze again after retention changes and review the entire manual deletion list. Quick covers temporary files. Recommended includes logs and incremental builds. Deep adds Cargo archives. Custom enables individual groups. Full Build Reset includes compiled dependencies and bypasses age for manual builds. The tool cache and normal source directories remain excluded.

Scheduled cleanup requires session approval and only operates while Manager is open. New files always require new approval. Schedule deletion never inherits the manual reset age override. Disable service startup and stop the service after jobs drain. Manager blocks on unrecognized installations, uncertain state, unsafe links or active runners. Restore startup separately. Logs distinguish deleted file lengths from changes in free volume space, which include unrelated writes.

## Verification

Use the stable Rust MSVC x64 toolchain with Visual Studio C++ Build Tools. Run cargo fmt --check, cargo clippy --locked --all-targets --all-features -- -D warnings, cargo test --locked --all-targets and cargo build --locked --release. Run tests/adapters.ps1 from PowerShell. The acceptance feature captures application frames only when MANAGER_ACCEPTANCE=1. Always use an isolated LOCALAPPDATA directory and a clean host. Keep captures and private settings out of Git.

Manual Windows CI also runs cargo audit and builds a per-user Inno Setup installer. The installer smoke test runs on a disposable Windows worker. Verify SHA256SUMS before installation. No automatic release publishing.
