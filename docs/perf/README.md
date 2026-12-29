# Performance measurements

`cargo xtask perf` runs the same scenarios in Motty and Otty and writes a
table to `docs/perf/<date>-<label>.md`.

```sh
cargo build --release -p motty-app -p motty-cli
cargo xtask perf --motty target/release/motty-app --label after   # Motty + Otty
cargo xtask perf --motty /Applications/Motty.app --only motty     # one app
```

Options: `--runs N` (launches for the startup median, default 10),
`--growth-mins M` (length of the repaint run, default 5, 0 skips it),
`--only motty|otty`, `--label TEXT`.

## How it runs

- Each app starts from a fresh home (`/tmp/mperf-m`, `/tmp/mperf-o`) with
  its own config and control socket. The user's running Motty or Otty,
  their settings and sessions are never touched. The home is deleted
  afterwards.
- Shells are `/bin/sh`, so shell startup files don't weigh on the numbers.
  The configured `command` is a script that notes when each shell started.
- The windows open on screen and take focus while it runs.

## What each row means

| Row | How |
|---|---|
| Launch → window | From exec until the first window of at least 200×200 pt is on screen (CoreGraphics window list, no Screen Recording needed). |
| Launch → shell running | Until the first shell has started. |
| New tab, CLI round trip | `tab new` through each app's own CLI, median of 9. |
| Memory | Physical footprint (`footprint`), what Activity Monitor shows. |
| CPU | CPU time the app used over 20 s, as a percentage. Child processes (`lsof`, `git`) aren't counted. |
| One tab marked running | `tab badge --kind running`: the sidebar spinner an agent at work shows. |
| 40-row repaint at 10 Hz | A script redrawing a 40-row screen in place, as Claude Code does. |
| Motty-only rows | From `MOTTY_PERF` (below). |

## `MOTTY_PERF`

Launched with `MOTTY_PERF=/path/to/file.json`, Motty records:

- each terminal frame's prepaint and paint time;
- input latency: from the write to the pty until the first frame painted
  after the program answered (keystrokes, pastes and `send-text`);
- launch marks: `run` (app started), `fonts`, `setup`, `window` (first
  window opened) and `first_paint`, in ms since `main`.

Every second while frames are drawn it writes the totals (count, p50, p90,
p99 and max, in µs) to that file. Creating `<file>.reset` (same name,
`.reset` extension) starts the series over. Without the variable each hook
costs one flag check.

## Results, 2026-12-12

[before](2026-12-12-before.md) is Motty 0.4.0 (`/Applications/Motty.app`) and
Otty 1.6.5; [after](2026-12-12-after.md) is this branch, bundled the same way.

| Scenario | Motty 0.4.0 | Motty now | Otty 1.6.5 |
|---|---|---|---|
| Launch → window (median) | 627 ms | 374 ms | 582 ms |
| Launch → shell running (median) | 637 ms | 441 ms | 466 ms |
| New tab, CLI round trip | 136 ms | 8 ms | 28 ms |
| Memory, 1 window | 71 MB | 65 MB | 124 MB |
| Memory, 10 idle tabs | 85 MB | 84 MB | 291 MB |
| Memory, + 10 tabs × 10k lines | 418 MB | 418 MB | 572 MB |
| CPU idle, 10 tabs | 1.0 % | 0.6 % | 0.2 % |
| CPU, one tab marked running (spinner) | 21.2 % | 2.4 % | 0.2 % |
| Keystroke → echo painted, p50 / p99 | — | 3.2 / 8.5 ms | — |
| Frame build while paging up, p50 / p99 | — | 4.4 / 6.4 ms | — |

What changed:

- New terminals no longer list every installed font through CoreText
  (gpui's `all_font_names`, ~40–100 ms a call): the list is kept until
  fonts are registered or the config reloads. New tabs, splits and the
  first window all asked for it, the first window three times.
- The tab spinner turns in twelve steps of 75 ms instead of an animation,
  which redrew the whole window at the display's refresh rate (120 Hz on
  ProMotion) for as long as an agent worked.
- The menus' Shell › Ports lookup (`lsof`, twice) runs at most every 15 s
  while the panes' processes stay the same; it ran every 5 s per window.
- Release bundles and the DMG precompile gpui's Metal shaders. Compiling
  them at launch costs 0.3–0.7 s whenever macOS's shader cache is cold
  (the first launch after an update). Not reflected in the table: this
  machine has no Metal toolchain, so both Motty columns compile at launch.

Noise: the 10 Hz repaint row varies by several points between runs. Run
side by side, 0.4.0 and this branch both use 8.2–8.7 % there (Otty 5.4 %
in its run), so it's left out above.

Still behind Otty: CPU while a spinner shows (each step redraws the whole
window, terminals included), idle CPU, and the repaint case, where CoreText
shaping of changed rows is ~90 % of the frame.

## Linux

First numbers, from a desktop with Ubuntu 26.04: [2026-12-29](2026-12-29-linux.md).
