# Contributing

Branch from main and submit a focused pull request with verification steps. Use synthetic runner data. Review staged files for private information.

When initializing the Rust application, commit Cargo.lock. Before submitting Rust changes, run cargo fmt --all -- --check, cargo clippy --locked --all-targets -- -D warnings and cargo test --locked --all-targets on Windows 11 x64.
