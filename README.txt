BLACKBOX   /   Windows x64   /   1.0.0
===================================================================================

Made by ChatGPT. Built in Rust to stay lightweight.
BLACKBOX helps PC players investigate stutters, review the last minute of
system activity and test whether changing one setting improves frame pacing.
https://github.com/Hakagi/BLACKBOX

Start here
----------
Upgrading from an earlier build? Export any snapshot you want to keep. Right-click the
BLACKBOX tray icon and choose Exit BLACKBOX before launching this version.
Extract the full ZIP to a folder you control. Open Blackbox.exe as a normal user.
It starts BlackboxCore.exe from the same folder. Keep them together.
This package is unsigned. No installer, startup item or cloud service.
Windows 10/11 x64 is the intended platform. No administrator rights requested.

Try a test
----------
Open Blackbox.exe and wait for Recording. The Game test page is home.
Click See example if you want a dry run. Select See run A and Compare run B
to see how the same simulated game compares across two runs. Leave example
returns to your own report. The demo doesn't start a trace or change a file.

1. Load a scene in your game. Click Start 60 s test in BLACKBOX. It minimizes.
2. Return to your game within 90 seconds. Play that scene for a minute.
   Automatic mode looks for a foreground window covering at least 98% of the
   monitor in both dimensions, excluding common launchers and desktop apps.
   A HUD pin takes priority. A full-screen app can be mistaken for a game.
3. For a windowed game or a missed detection, press Ctrl + Shift + F9 with
   the game in focus. This targets that process and overrides auto detection.
   Press again during the test to stop early. Switching apps also ends a test
   when detected, so keep the game focused. Avoid menus during comparisons.
4. Restore BLACKBOX from the taskbar. Choose Save report to keep a text copy.
   Test results are held in dashboard memory. Closing the dashboard discards
   them. Minimize instead to keep them available.
5. Change ONE setting, repeat the same route, and compare. Use Set baseline
   to keep this run for several comparisons. Release baseline returns to
   comparing consecutive tests. Only two reports are held at once. Inspect frames sends valid results to
   StutterSnap. App names in the dashboard are omitted from text exports.
   Review any export before sharing. It includes performance and event summaries.

What the test measures
----------------------
Timing Auto tries a temporary Windows trace for DXGI Present starts in the
target process. No game hooks, injections, ETL files, services or automatic
elevation. You can click Timing Auto to select Hardware only before testing.
Windows may deny a trace to a normal user. The hardware test still works.
If necessary, import a single-stream PresentMon CSV in StutterSnap. The test
never bypasses an access restriction. There is no bundled third-party collector.

FPS here is the rate of submission attempts, which can differ from delivered
frames, especially with frame generation, drops, overlays or failed presents.
Live FPS in the HUD is a recent estimate during a timed test. It can lag as
Windows delivers events in batches. Only conventional DXGI PresentStart v0
is measured. Other APIs and multiple swap chains can leave timing unavailable.
The session is bounded to 65,536 events. The result rejects lost trace buffers,
mixed streams, invalid ordering, overflow and fewer than 30 intervals.
A crash can leave the named trace active until Windows restarts. If another
trace has the same name, BLACKBOX does not stop or take ownership of it.

P99 is the frame interval at the 99th percentile. Lower is smoother at the
slow end. Worst delay is timed from the first captured present. For a P99
comparison, use the same executable name and metric, at least five seconds
of intervals in each capture and durations within 10% of the longer one.
Repeat matched runs. A comparison does not establish that a setting caused
an improvement. Hardware-only comparisons show sampled resource peaks.

CPU and RAM refer to the whole machine. Game CPU is the process share of total
CPU capacity. Game reads include cached and other I/O. They do not measure
physical storage latency. GPU readings are adapter-wide and may be unavailable.
Independent peaks need not coincide with a slow frame. Three adjacent high
samples can suggest an experiment. Thresholds are 95% RAM or VRAM, 92% CPU,
or 96% GPU. A read rate at or above 100 MiB/s can flag a busy interval.
These are screening hints, never proof of shader work, streaming, thermal
throttling, a disk bottleneck, paging or the cause of a specific frame.
Missing counters appear as dashes. Report exports include sampled values.

After each real test BLACKBOX briefly checks local Windows logs for an app
error or hang matching the executable name (1000/1002) or a display recovery
(4101) around that time. This can miss delayed entries or match another
instance. Only a short summary is retained. Raw event messages stay out of
the export. Clear test reports removes the two results from Game test.
A StutterSnap copy and any files you saved remain separate.

Optional six-step tour
----------------------
Choose Take the tour or press F1. Skip all returns to your previous page.
1. Overview shows CPU and RAM use. Once samples appear, click Try practice
   snapshot or press P. The global Ctrl + Shift + Space shortcut always takes
   a REAL snapshot, including while the tour is open.
2. Replay shows your practice copy. P refreshes it. Practice copies disappear
   when you leave the tour. Open Replay to see your real snapshot.
3. StutterSnap lets you switch between two simulated captures with the button
   above the graph or B. Both use the same scale. Look at the spike count.
4. PatchDNA highlights the three settings that changed in two sample INIs.
5. Self-audit shows the recorder's own CPU and memory usage.
6. Game HUD explains how to show hardware readings while you play.

Choose Back or Next, use the arrow keys or press Enter to advance. Click any
sidebar page or press 1 through 6 to jump. Skip all (Esc) and Finish return to
your previous page. Open followed by a page name exits directly to that tool.
Click Quick tour or press F1 to start over. Try example opens the corresponding
lesson on the empty StutterSnap and PatchDNA screens. No sample files to pick.
The tour never enables the HUD or imports demo data into your real results.

Finishing, skipping or opening a tool from the tour saves one empty file at
%LOCALAPPDATA%\BLACKBOX\tour-v1.done. This remembers your choice on this PC.
Opening the tour is always optional.

Navigation
----------
Press 0 for Game test. Keys 1 to 6 open the tools. Press 7 for Settings & About.
Click a value to cycle test length (60 seconds by default, 30 or 120 optional),
HUD corner, compact or full detail, Windows event checks and timing mode.
Preferences are six bytes in %LOCALAPPDATA%\BLACKBOX\options-v1.bin.
Use Settings & About to open GitHub releases, source code or bug reports.
Close the dashboard to keep only the tray recorder running. Double-click its
cube icon to reopen. Right-click the icon and choose Exit BLACKBOX to stop.
If you want the HUD, minimize the window instead of closing it.

Game HUD   /   optional
-----------------------
1. Open Blackbox.exe and let it reach Recording. Minimize with Esc.
2. Switch to a windowed or borderless game and press Ctrl + Shift + H once.
   This pins the foreground process and enables the HUD. Press again to hide.
   If a shortcut is taken, use Game HUD > Pin recent app and Enable HUD.
3. For automatic mode use Unpin process if needed, then Enable HUD in Game HUD.
   A foreground app covering at least 98% of both monitor dimensions is a
   candidate. Common browsers, desktop apps and launchers are excluded.
   A full-screen app may be misidentified. Pinning overrides this guess.
4. The click-through window hides on a focus change at the next UI check.
   Allow a sample interval for data to appear. A game restart may need a new pin.
   Exclusive fullscreen is unsupported. If a game blocks overlays, leave it off.

CPU and RAM are whole-system readings. GPU name, usage, used/total VRAM and GPU
temperature use the first NVIDIA adapter available through the installed NVML
driver. The GPU may differ from the one rendering your game. On other systems
the Windows primary adapter name can appear with unavailable counters.
CPU temperature uses the hottest reported core from an already running Core
Temp instance in absolute temperature mode, single socket. No driver or sensor
software is installed. N/A means a reading was unavailable or rejected.
The HUD and Game test may wake a sleeping GPU. The HUD starts off. Both
features can add overhead. Hardware only disables the DXGI trace.

Overview & Replay
-----------------
System CPU, physical RAM and the sampled foreground executable name are kept
in a rolling minute of RAM. The time is elapsed recorder time. A short focus
switch may fall between polls. A foreground switch alone cannot identify why
an app took focus. No screen, voice, typed text, document titles or network
traffic are recorded. The app uses three registered hotkeys. It never logs keys.
The dashboard and recorder share session-local memory. Treat local app names
as private. A pinned or last candidate can stay in the dashboard until cleared.

Ctrl + Shift + Space holds one snapshot in memory, replacing the previous one.
Open Replay and use Export CSV to keep a copy. Choose a NEW filename. The export
omits process names and IDs. Pausing holds prior history. Exiting discards it.
First CPU readings after startup or resume may be blank until a second sample.
Replay summarizes the last ten seconds before a snapshot. App history lets
you check focus changes. If the snapshot shortcut is taken, use the tray menu.
Self-audit > Clear recorder data clears recorder history. Game tests and
manual exports are separate.

StutterSnap
-----------
Open Examples/Simulated-A.csv then Compare B with Simulated-B.csv. These are
synthetic data, never a benchmark of BLACKBOX. Expect A to show 600 intervals,
11 spikes and a 184 ms maximum on data row 445. B has one spike.
Use a single-stream PresentMon CSV for real measurements. Required headers
are Application, ProcessID, SwapChainAddress and one of FrameTime,
MsBetweenAppStart or MsBetweenPresents. Use a UTF-8 comma-separated export
with one process and swap chain. Up to 128 MiB, one million positive intervals.
Zero and NA intervals are skipped. P99 is nearest rank. Spike threshold is
the higher of twice the median and 1000/30 ms. Graph bars preserve bucket peaks.
Record the same scene using the same metric and settings. Neither these
intervals nor 1-second CPU samples prove a specific cause of a stutter.

PatchDNA
--------
Pick Examples/Before.ini and After.ini. Three settings should differ. Supply
two local copies of your own INI files or simple flat XML to inspect changes.
No automatic scanning or writes. Up to 1 MiB and 4096 settings. Repeated keys,
nested XML and unsupported formats are rejected. Sensitive-value masking is
best effort. Never share a screenshot containing private data.

Measure impact before relying on this
-------------------------------------
The recorder polls once a second. Eco polls every five seconds. Three
consecutive polls taking 2.5 ms or more activate Eco for that session. Self-audit
shows the recorder only. Its poll clock excludes IPC, presentation and overlay
costs. A low average CPU reading does not guarantee stutter-free playback.

Try the same repeatable offline game scene after a warm-up. Keep PresentMon
settings identical across runs. Record a baseline with both BLACKBOX processes
exited, then recorder alone, then HUD, then Game test. Alternate test order, repeat
each condition at least three times, and compare P99, worst frames and spike
counts over equal durations. Analyze after playing. If results regress
consistently, disable the HUD or exit both processes and keep the captures
for diagnosis. This build has no verified gaming overhead figures.

Optional Windows check
----------------------
tools/Check-Windows.ps1 verifies the EXE hashes, tests dashboard startup and
close-to-tray, and measures the recorder CPU share and working set. Run it
only after exiting any existing session. It leaves the tray recorder running.
You can also check the two hashes yourself using Get-FileHash in PowerShell.
Checksums detect changes to the files. These hashes do not verify the publisher.

Build from source
-----------------
Source includes Cargo.toml, Cargo.lock, build.rs, src/ and test fixtures.
Use stable Rust. From the source directory run
cargo test --locked
cargo build --release --locked
On Windows x64 the programs will be under target/release. A resource compiler
(rc.exe for MSVC or windres for GNU) embeds the icons. Keep both programs
together. Linux native builds are development harnesses only.

Limitations and removal
-----------------------
Real-game overhead and hardware compatibility depend on your PC. To remove
BLACKBOX, exit from the tray and delete the extracted folder. Remove the
options-v1.bin and tour-v1.done files under %LOCALAPPDATA%\BLACKBOX if you
also want to reset preferences. Keep separately exported reports as needed.
Report bugs at https://github.com/Hakagi/BLACKBOX/issues/new/choose
Never include raw game configs, private paths or full Windows logs.
