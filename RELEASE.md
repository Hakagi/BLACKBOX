**BLACKBOX is a Windows game diagnostics app built in Rust to stay lightweight.** Capture a rough stretch of gameplay, compare two runs and check what changed after a patch.

**1.0.1** updates the About screen and guides. Recording and frame analysis are unchanged.

### Start here

Download **BLACKBOX-v1.0.1-win64.zip** under Assets, extract the entire folder and open **Blackbox.exe**. Leave **BlackboxCore.exe** alongside it. If you tried an earlier version, exit it from the tray first.

- Try **See example** for a simulated comparison, or press **F1** for the six-step tour.
- In your game, press **Ctrl + Shift + F9**, play the same route for 60 seconds and review the result. Choose **Set baseline** and try one change at a time.
- **Ctrl + Shift + Space** holds the last minute of system readings. **Ctrl + Shift + H** toggles the optional HUD with the dashboard open.

### What’s in 1.0

- Game tests with 30, 60 or 120 second runs, a pinned baseline and optional checks for nearby Windows errors.
- StutterSnap frame analysis, PresentMon CSV import and PatchDNA read-only settings comparisons.
- A compact or full HUD, four corners, recorder self-audit and Eco sampling.
- Local reports, a replayable tour, examples and a Windows startup check.

### Before you play

Windows 10/11 x64. The binaries are unsigned. Verify the ZIP against the separate SHA-256 file. Frame timing requires a supported DXGI stream and Windows trace access. Hardware readings still work when timing is unavailable. GPU counters require a compatible NVIDIA driver. Real-game performance impact has not been benchmarked. Close to keep recording or **Exit BLACKBOX** from the tray to stop.

[User guide](https://github.com/Hakagi/BLACKBOX/blob/v1.0.1/README.txt) · [Report a bug](https://github.com/Hakagi/BLACKBOX/issues/new/choose) · [MIT license](https://github.com/Hakagi/BLACKBOX/blob/v1.0.1/LICENSE)
