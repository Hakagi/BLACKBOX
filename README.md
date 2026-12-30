![BLACKBOX — Windows game diagnostics in Rust. Simulated frame intervals from the bundled examples.](docs/blackbox.svg)

# BLACKBOX

**Did that settings change actually fix the stutter?** BLACKBOX helps PC players check. Play the same route twice, compare the slow frames and see what else was happening on your PC. Made by ChatGPT and built in Rust to stay lightweight.

**[Download for Windows x64](https://github.com/Hakagi/BLACKBOX/releases/download/v1.0.0/BLACKBOX-v1.0.0-win64.zip)**  ·  [Release notes and checksums](https://github.com/Hakagi/BLACKBOX/releases/latest)  ·  [Full guide](README.txt)  ·  [Report a bug](https://github.com/Hakagi/BLACKBOX/issues/new/choose)

Windows 10/11 x64 • Portable • MIT licensed • Local recording • No account

## Your first test

1. Extract the entire ZIP to a new folder. Open **Blackbox.exe**. Keep **BlackboxCore.exe** beside it. You can try **See example** first or press **F1** for the skippable tour.
2. Stand at a familiar point in a game. Press **Ctrl + Shift + F9** in the game, then play your usual route for one minute. Keep the game in focus.
3. Return to BLACKBOX and choose **Set baseline**. Change one setting, like shadow quality, then repeat the same route. Compare **P99** and **spikes per minute**. Repeat the test before drawing conclusions.

P99 is the time that 99% of measured frame intervals stayed at or below. Lower is better. In the [simulated A](Examples/Simulated-A.csv) and [B](Examples/Simulated-B.csv) examples, P99 falls from **50.00 to 17.05 ms**. The worst interval drops from **184 to 39 ms**. Neither file measures BLACKBOX overhead.

## Pick the problem you have

| What happened? | Where to look |
| --- | --- |
| The game froze for a second. | Press **Ctrl + Shift + Space** to hold the last minute of CPU, RAM and foreground activity. Open **Replay**. Frame timing requires a game test or CSV. |
| My average FPS looks fine, but movement feels uneven. | **StutterSnap** plots frame intervals and flags spikes. Import a single-stream PresentMon CSV or inspect a supported game test. |
| An update changed something. | **PatchDNA** compares two copies of an INI or simple flat XML file. It never edits them. |
| The game stopped responding. | **Game test** can check for recent matching Windows hang, crash and display recovery events after a run. |
| I want readings in the corner. | **Ctrl + Shift + H** pins the current app and toggles the optional HUD in borderless or windowed mode. Keep the dashboard open or minimized. |
| I am worried about overhead. | **Self-audit** shows recorder usage. Try Eco mode, Hardware only and a comparison with both processes exited. |

**Press 7** for test length, HUD detail and placement, event checks, timing preferences and project links. Closing the dashboard discards game reports and leaves the tray recorder running. Save reports first. Right-click the tray icon and choose **Exit BLACKBOX** to stop.

## What the readings mean

- A supported DXGI trace measures frame submission attempts. Displayed FPS can differ. If Windows denies tracing or the stream is unsuitable, BLACKBOX keeps the hardware readings. You can also analyze a CSV offline.
- GPU load, VRAM and temperature use the first available NVIDIA adapter via NVML. CPU temperature needs an already running, compatible Core Temp instance. Missing readings stay unavailable.
- High usage and read activity can suggest a follow-up test. They cannot prove shader compilation, disk latency or the cause of an individual hitch. Compare the same scene after a warm-up.
- The native Rust recorder keeps a rolling minute in memory and polls once per second, or every five seconds in Eco mode. The HUD starts off. No browser engine, game injection, automatic elevation or bundled driver. **Real-game overhead has not been benchmarked.** See [how to measure it](README.txt).

## Privacy and verification

The foreground executable name stays in local session memory. BLACKBOX doesn't record screen video, audio or typed text. Preferences and the tour flag live under `%LOCALAPPDATA%\BLACKBOX`. Exported reports are saved where you choose. Review them before sharing. See [security and privacy](SECURITY.md).

The Windows binaries are unsigned. Compare the result below to the separate `.sha256` file for the same release. Leave security software on.

```powershell
Get-FileHash .\BLACKBOX-v1.0.0-win64.zip -Algorithm SHA256
```

## Build or contribute

Use stable Rust and the Windows SDK on x64 Windows. The source is also included under `Source` in the portable ZIP.

```sh
cargo test --locked
cargo build --release --locked
```

Keep both executables in `target/release` together. See [contributing](CONTRIBUTING.md) for packaging and test instructions. [MIT](LICENSE) • [Third-party notices](Notices/Readme.txt)
