# Contributing to BLACKBOX

For a bug, use the [issue form](https://github.com/Hakagi/BLACKBOX/issues/new/choose). Include a short reproduction and Windows version. Replace real game names or account paths if needed. Keep captures, settings and event logs private.

Build with stable Rust and the Windows SDK on x64 Windows. Run `cargo fmt --check`, `cargo test --locked`, `cargo clippy --locked --all-targets` and `cargo build --release --locked`. With Python 3.11 or newer run `python tools/package.py`, extract the ZIP and run `./tools/Check-Windows.ps1 -Seconds 10` inside the extracted folder. Exit from the tray afterwards. Linux can exercise the portable tests. Its command-line harness does not run the Windows dashboard.

Keep the recorder small. Bound memory, treat missing counters as unavailable and test malformed input. Include a synthetic regression case when possible. Never write to game files, add background network requests or require elevation for a fallback. For performance changes, follow the repeated scene protocol in [the guide](README.txt). Include timings and hardware details only if measured.
