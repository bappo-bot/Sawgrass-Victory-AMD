# Sawgrass-Victory-AMD

An Xbox Series compatibility layer for Windows, forked from VIctory and tuned for AMD RDNA2 graphics cards. All results here were measured on one Radeon RX 6800.

It is tested with one Xbox Series title (Xbox build 1.0.2.1) on a Windows 11 PC. This repository holds source code only: no game files, keys, saves or shader caches. You need your own dump of a title you own.

**Goal:** 33 ms per frame (30 fps) in rendered frames, with no frame generation, first at 1080p output and now at 1440p output.

**In progress:** raising the render scale at 1440p output to 1.0 (a native 2560x1440 picture, no upscaling) at 33 ms per frame. Today's 1440p results use render scale 0.5, which renders 1280x720 and upscales.

## Status, 30 November 2026

All results are self-reported from one PC. Nobody has reproduced them, and no screen recording is published yet.

Test PC: Radeon RX 6800 (16 GB), Ryzen 5 7600X (6 cores, 12 threads), 32 GB RAM, Windows 11.

| Step with the tested title | State on the test PC |
| --- | --- |
| Exe loads and runs | Yes |
| First frame | Yes |
| Main menu | Yes |
| In the world | Yes. The world loads and is drawn lit, with textures, people, vehicles, vegetation and water |
| Playable | Yes. A player controls the character with a pad or the keyboard |
| Story progress | Not measured past the Prologue. All test runs start from a Prologue autosave |
| Rendering | Lit and textured, with the glitches listed under [Known issues](#known-issues) |
| Performance | 34.2 fps median at 1080p output and 32.9 fps at 1440p output in the boat scene. About 23 fps in the forest scene |
| Stability | 2 crashes in 18 runs of 300 seconds on 30 November. Longer sessions are not measured |

## Current best build

Commit `e8a821a` of this repository, built with `cargo build --release`, with the settings under [How to run](#how-to-run).

| Scene and output | Result with the best settings |
| --- | --- |
| Boat scene, Series X profile, 1080p output | 29.7 ms median (34.2 fps) |
| Boat scene, Series X profile, 1440p output, render scale 0.5 | 30.6 ms median (32.9 fps), best 29.4 ms, worst 35.9 ms |
| Forest scene, Series X profile, 1080p output | about 44 ms (about 23 fps), GPU at 99% |

Method: a scripted run of 300 seconds from a save, with the player moving. The result is the median of the last 12 samples, each 5 seconds long. Frames are rendered frames; frame generation is off.

## Results over time

| Build | Scene and settings | Result |
| --- | --- | --- |
| Stock VIctory-6700XT, same PC, 27 November | Series X, 4K output, Safe preset | 11.5 to 12.4 fps median |
| Upstream ports merged, before this fork's own changes | Series X, warm shader cache | 102 to 112 ms (about 10 fps) |
| This fork, 29 November | Boat scene, 1080p output, 60 Hz title timing | 32.0 ms (31.8 fps) |
| This fork, 29 November | Boat scene, 1440p output, render scale 0.5 | 34.9 ms (28.9 fps) |
| This fork, 30 November, base switches | Boat scene, 1080p output | 32.5 ms |
| This fork, 30 November, all CPU switches | Boat scene, 1080p output | 30.7 ms |
| This fork, 30 November, all CPU switches and closed plan | Boat scene, 1080p output | 29.7 ms (34.2 fps) |
| This fork, 30 November, all CPU switches and closed plan | Boat scene, 1440p output, render scale 0.5 | 30.6 ms (32.9 fps) |
| This fork, 30 November | Boat scene, 1440p output, render scale 0.667, base switches | 34.0 ms (30.5 fps) |

Read these with care:

- The stock runs used 4K output and a different scene, so the gap is not a clean before and after.
- Each row is one run. Run-to-run spread is about 1 to 2 ms.

Per-frame costs on the same PC, before and after this fork's changes:

| Cost per frame | Before | After |
| --- | --- | --- |
| Copy-back of shader writes | 11.6 ms | 0.4 ms |
| Submit thread | 32.6 ms | 24.9 ms |
| Title waits | 13.1 ms | 4.8 ms |

Start-up, measured on 30 November with a warm cache:

- All shaders come from the disk cache: 4,394 from the cache, 0 translated again.
- About 4,000 host pipelines are still built in the first 45 seconds of every launch.
- The world appears about 115 seconds after launch.
- The first 40 seconds in the world are slower. At 1440p output with render scale 0.5: 26.1 and 28.2 fps average with the base switches (two runs), 31.0 fps with `VICTORY_DSTORAGE_PRIORITY=-1` alone, 30.6 fps with the other CPU switches alone, 30.6 fps with all of them.
- Every run still has one sample near 20 fps in that window (12 fps at worst with the base switches), and no switch shortens the wait before the world appears.

## What this fork adds

Every switch is an environment variable and is off unless noted, so the default behaviour stays that of the upstream tree.

Speed:

- `VICTORY_CLOSED_PLAN=1`: a list's refreshes are found when it closes, and the submission takes them if nothing changed since. Measured: 30.7 ms to 29.7 ms.
- `VICTORY_QUICK_SWEEP=1`: the pass over a heap's buffer views reuses the previous pass's result for slots whose inputs did not change.
- `VICTORY_SHARE_TABLES=1` and `VICTORY_DSTORAGE_PRIORITY=-1`: part of the "all CPU switches" set. Measured together with `VICTORY_QUICK_SWEEP`: 32.5 ms to 30.7 ms.
- `VICTORY_MIRROR_LATE=1`: the title's descriptor writes are recorded and made into host slots by a separate thread, flushed before the heap passes and each submission.
- Descriptor records no longer take the queue lock once the host heap exists.
- `VICTORY_VIEW_MAX_MB`: caps how much one view of `XMemMapPhysicalPages` shows, so a changed page remaps less.
- Streaming workers keep their read and zlib buffers between requests.
- `VICTORY_SKIP_RAYS=1` and `VICTORY_SKIP_NAMES`: leave out ray passes that run without built structures, and pipelines chosen by shader name.

Picture:

- `VICTORY_RAW_SKEW=1`: raw twin views that do not begin on a 16 byte boundary are served from mirrors of their buffers instead of being left null. On the RX 6800 about 466 such views per frame are served, and 7 to 9 are still left null. It targets the flashing trees and black objects. The newer path copies each mirror once per submission; with the 30 fps cap on, runs with it measured 33.3 to 34.2 ms against 33.3 ms without.
- `VICTORY_RAW_MOVE_AMD=1`: moves a raw view inside the record its descriptor points at. Built and run; 33.3 ms with the cap on.
- `VICTORY_UI_FIT=1`: the title's interface size follows the output size. Built and run at 33.3 ms; the log confirms the size was set, but the result is not checked by eye yet.
- `VICTORY_UI_PROBE=1`: a read-only report of the interface size. It crashed one run; leave it off.
- `VICTORY_RAW_PROBE=1`: reports what a raw view's descriptor holds where it could not be moved.
- `VICTORY_VSYNC=<n>`: presents wait for the display's n-th vertical blank.

Input and tools:

- `VICTORY_KEYS_YIELD_S=<s>`: the keyboard's stand-in pad stays still while a real pad is in use, and for that many seconds after.
- Title memory calls are timed per kind, with lock waits and host calls, one line every 5 seconds.
- The shader GPU profile (`VICTORY_SHADER_GPU_PROFILE=1`) names passes by the title's own shader names.
- Fixes: a copy touched before it was listed is now listed too (touched list); `VICTORY_INPLACE_HIGH`; an honest count of waiting textures.

## How to run

You need Windows 10 or 11, a Direct3D 12 graphics card (tested on a Radeon RX 6800 only), the Rust toolchain, PowerShell, and your own dump of the title. 32 GB of RAM is the tested amount; the process holds about 20 GB.

1. Clone the repository and build it from its root:

   ```powershell
   cargo build --release
   ```

2. Start the title with the best measured settings. Change the path to your own dump's `game_scarlett_master.exe`:

   ```powershell
   scripts\play-rdna.ps1 -Exe D:\path\to\game_scarlett_master.exe -Console series-x -Output 1920x1080 -More @{
     VICTORY_VIEW_FAST='1'; VICTORY_PLACED_FAST='1'; VICTORY_PORT_HIGH_BUFFERS='0'
     VICTORY_SECTION_MB='256'; VICTORY_WC_NO_BACK='1'; VICTORY_FRAME_INTERVAL_MS='16.667'
     VICTORY_DSTORAGE_PRIORITY='-1'; VICTORY_QUICK_SWEEP='1'; VICTORY_SHARE_TABLES='1'; VICTORY_CLOSED_PLAN='1'
     VICTORY_REFLECT_BOUND='1'; VICTORY_PIPELINE_BOOK='1'; VICTORY_HEAP_SYNC='0'; VICTORY_THIN_THREADS='10'
     VICTORY_KEYS_YIELD_S='10'
   }
   ```

3. For 1440p output, use `-Output 2560x1440` and add `VICTORY_RENDER_SCALE='0.5'` inside `-More`. That renders at about the same internal size as the 1080p settings.

4. To try the tree fix, add `VICTORY_RAW_SKEW='1'; VICTORY_RAW_MOVE_AMD='1'` inside `-More`.

Notes:

- The first launch translates every shader and is slow. Later launches read the cache.
- `-Log .\run.log` writes the log to a file. `-Console series-s` picks the Series S profile. `-Safe` uses the conservative preset. The other options are listed at the top of `scripts\play-rdna.ps1`.
- `VICTORY_THIN_THREADS='10'` fits a 12 thread CPU. Leave it out on other CPUs.
- The tree has unit tests: `cargo test --workspace`.

## Known issues

- **Heavy scenes miss the goal.** The forest scene runs at about 44 ms with the GPU at 99%.
- **Trees still flicker a little**, and some objects draw black, on RDNA2. Traced to null raw twin views. `VICTORY_RAW_SKEW=1` serves most of them; a before and after comparison by eye is not done yet.
- **The in-game phone screen is black.**
- **The HUD and minimap are too large below 4K.** The title draws its interface at a fixed 2160p size. `VICTORY_UI_FIT=1` is the candidate fix, not yet checked by eye.
- **Shadows pop in**, and **hair renders wrongly**.
- **The first scene starts slowly.** The world appears about 115 seconds after launch, and the first 40 seconds in it run below the later frame rate, so an opening cutscene can start late.
- **Crashes.** Two in 18 runs on 30 November, both inside the title's image: a breakpoint exception (`0x80000003`) in the first run after a warm-up, and an access violation (`0xc0000005`) with `VICTORY_UI_PROBE=1`. One earlier crash was seen with 60 Hz title timing, vsync and full screen together.
- **Frame drops in new areas** while pipelines are built. The pipeline book and a warm-up run reduce them.
- **Memory:** the process holds about 20 GB. A 32 GB PC is left with about 4 GB free.
- **Frame generation** was ported once and then parked because of ghosting.
- Closing the window suspends the title, which ends a run early.
- Tested on one PC and one graphics card. Other cards, Linux and the Series S profile are untested here.

## Credits

This fork stands on other people's work. Thank you to the authors of:

- [XaviFortes/VIctory-RDNA](https://github.com/XaviFortes/VIctory-RDNA): the base tree, and the renderer, translator and shader translator changes ported from `0acbf5d4..3fcc41e9`.
- [kyokyotosh/VIctory-6700XT](https://github.com/kyokyotosh/VIctory-6700XT): `VICTORY_TITLE_TIME` and shared placed-texture lookups (`802b4e6`, `f3c4809`).
- [Keel62155/VIctoryUnified](https://github.com/Keel62155/VIctoryUnified): launcher defaults, `VICTORY_SECTION_MB`, `VICTORY_TOUCHED_LIST`, `VICTORY_SKIP_<GROUP>`, `VICTORY_E5_TARGETS`, `VICTORY_GPU_BACK_MAX_KB` and the FidelityFX jitter fix.
- [voidopcode/vilocity](https://github.com/voidopcode/vilocity): the sectioned physical pages that `VICTORY_SECTION_MB` comes from.
- [MTrv0/VIctory-AMD-UM](https://github.com/MTrv0/VIctory-AMD-UM): `VICTORY_WC_NO_BACK`, the streaming worker switches, moved list twins and the raw view report.
- [DevMau5x/VIctory-RDNA2-6950XT](https://github.com/DevMau5x/VIctory-RDNA2-6950XT): `VICTORY_WORKING_SET_TITLE`.
- avatarmanz's VIctory-7900XTX, which the RDNA forks above are built on, and Belobug's AMD fork, which VIctory-RDNA credits.

## Licence

GPL-3.0, the same as the trees this fork is built on. See [LICENSE](LICENSE).

Fan-made and unofficial. Not affiliated with Microsoft or any game publisher.
