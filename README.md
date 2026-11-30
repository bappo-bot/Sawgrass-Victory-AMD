# Belobug-remix

A fork of the VIctory Xbox Series compatibility layer, tuned for AMD RDNA2 cards and measured on a Radeon RX 6800.

**Goal:** 33 ms per frame (30 fps) with the Series X profile at 1080p output, in rendered frames, with no frame generation.

**Status, 30 November 2026:** the goal is met in one measured scene and missed in another. The title is not playable from start to finish. See [Known issues](#known-issues).

This repository holds source only. It contains no game files, keys, saves or shader caches. You need your own dump of a title you own.

## Results

Test machine: Radeon RX 6800, Ryzen 5 7600X (6 cores, 12 threads), 32 GB RAM, Windows 11.
Title: the Xbox build 1.0.2.1. Method: a 300 second scripted run from a save, median of the last 12 samples.

| Build | Scene and settings | Result |
| --- | --- | --- |
| This fork | Boat scene, Series X, 1080p output, 60 Hz title timing | 32.0 ms median (31.8 fps), best 28.9 ms, worst 36.5 ms |
| This fork | Boat scene, Series X, 1080p output, default 30 fps cap | 33.3 ms |
| This fork | Boat scene, 1440p output, render scale 0.5 | 34.9 ms (28.9 fps) |
| This fork | Forest scene, Series X, 1080p output | 44 ms (about 23 fps), GPU at 99% |
| Upstream ports merged, before this fork's own changes | Series X, warm shader cache | 102 to 112 ms (about 10 fps) |
| Stock VIctory-6700XT, same machine, 27 November | Series X, 4K output, Safe preset | 11.5 to 12.4 fps median |

Read these with care:

- The stock runs used 4K output and a different scene, so the gap is not a clean before and after. A same-scene, same-resolution comparison has not been run yet.
- All figures come from one machine and are self-measured. Nobody has confirmed them independently.

Per-frame costs on the same machine, before and after the changes listed below:

| Cost per frame | Before | After |
| --- | --- | --- |
| Copy-back of shader writes | 11.6 ms | 0.4 ms |
| Submit thread | 32.6 ms | 24.9 ms |
| Title waits | 13.1 ms | 4.8 ms |

## What this fork adds

Every switch is an environment variable and is off unless noted, so the default behaviour stays that of the upstream tree.

Speed:

- `VICTORY_CLOSED_PLAN=1`: a list's refreshes are found when it closes, and the submission takes them if nothing changed since.
- `VICTORY_QUICK_SWEEP=1`: the pass over a heap's buffer views reuses the previous pass's result for slots whose inputs did not change.
- `VICTORY_MIRROR_LATE=1`: the title's descriptor writes are recorded and made into host slots by a separate thread, flushed before the heap passes and each submission.
- Descriptor records no longer take the queue lock once the host heap exists.
- `VICTORY_VIEW_MAX_MB`: caps how much one view of `XMemMapPhysicalPages` shows, so a changed page remaps less.
- Streaming workers keep their read and zlib buffers between requests.
- `VICTORY_SKIP_RAYS=1` and `VICTORY_SKIP_NAMES`: leave out ray passes that run without built structures, and pipelines chosen by shader name.

Picture:

- `VICTORY_RAW_SKEW=1`: raw twin views that do not begin on a 16 byte boundary are served from mirrors of their buffers instead of being left null. On the RX 6800 this cuts null twins from about 780 to about 8 per frame, and costs 2.4 to 3.7 ms per frame. It targets the flashing trees and black objects. The fix has not been confirmed by eye yet.
- `VICTORY_RAW_PROBE=1`: reports what a raw view's descriptor holds where it could not be moved.
- `VICTORY_VSYNC=<n>`: presents wait for the display's n-th vertical blank.

Input and tools:

- `VICTORY_KEYS_YIELD_S=<s>`: the keyboard's stand-in pad stays still while a real pad is in use, and for that many seconds after.
- Title memory calls are timed per kind, with lock waits and host calls, one line every 5 seconds.
- The shader GPU profile names passes by the title's own shader names.
- Fixes: a copy touched before it was listed is now listed too (touched list); `VICTORY_INPLACE_HIGH`; an honest count of waiting textures.

Not built or run yet. These three are in the newest commit and are untested on Windows:

- A cheaper `VICTORY_RAW_SKEW` path that copies each mirror once per submission.
- `VICTORY_RAW_MOVE_AMD=1`: moves a raw view inside the record its descriptor points at.
- `VICTORY_UI_FIT=1` and `VICTORY_UI_PROBE=1`: the title's interface size follows the output size; the probe is read-only.

## Settings used for the results

```powershell
scripts\play-rdna.ps1 -Exe <path to your title's exe> -Console series-x -Output 1920x1080 -More @{
  VICTORY_VIEW_FAST='1'; VICTORY_PLACED_FAST='1'; VICTORY_PORT_HIGH_BUFFERS='0'
  VICTORY_SECTION_MB='256'; VICTORY_WC_NO_BACK='1'; VICTORY_FRAME_INTERVAL_MS='16.667'
  VICTORY_REFLECT_BOUND='1'; VICTORY_PIPELINE_BOOK='1'; VICTORY_HEAP_SYNC='0'; VICTORY_THIN_THREADS='10'
}
```

Build first with `cargo build --release` from the repository root (Rust, Windows, Direct3D 12). `scripts\play-rdna.ps1` lists its other options at the top of the file.

## Known issues

- **Forest and other heavy scenes miss the goal.** 44 ms with the GPU at 99%.
- **Flashing trees and black objects** on RDNA2. Traced to null raw twin views; `VICTORY_RAW_SKEW=1` is the candidate fix, not yet confirmed by eye.
- **The in-game phone screen is black.**
- **The HUD and minimap are too large below 4K.** The title draws its interface at a fixed 2160p size whatever the output size. `VICTORY_UI_FIT` is the candidate fix, untested.
- **Shadows pop in**, and **hair renders wrongly**.
- **One crash** was seen with 60 Hz title timing, vsync and full screen together. It has not been reproduced.
- **Frame drops in new areas** while shaders compile. The pipeline book and a warm-up run reduce them.
- **Memory:** the process holds about 20 GB. A 32 GB machine is left with about 4 GB free.
- **Frame generation** was ported once and then parked because of ghosting.
- Closing the window suspends the title, which ends a run early.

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
