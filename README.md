<p align="center">
  <img src="crates/motty-app/assets/icon/motty-256.png" width="128" height="128" alt="Motty icon">
</p>

<h1 align="center">Motty</h1>

<p align="center">
  A fast, GPU-accelerated terminal for macOS and Linux (beta), built in Rust on
  <a href="https://gpui.rs">GPUI</a> and <a href="https://crates.io/crates/alacritty_terminal"><code>alacritty_terminal</code></a>,
  with first-class support for coding agents.
</p>

<p align="center">
  <a href="https://farvisun.github.io/motty/">Website</a> ·
  <a href="https://github.com/farvisun/motty/releases/latest">Download</a> ·
  <a href="CHANGELOG.md">Changelog</a> ·
  <a href="CONTRIBUTING.md">Contributing</a>
</p>

<p align="center">
  <a href="https://github.com/farvisun/motty/actions/workflows/ci.yml"><img src="https://github.com/farvisun/motty/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <a href="https://github.com/farvisun/motty/releases/latest"><img src="https://img.shields.io/github/v/release/farvisun/motty?color=f4bf6a" alt="Latest release"></a>
  <a href="#license"><img src="https://img.shields.io/badge/license-Apache--2.0-blue" alt="License: Apache-2.0"></a>
</p>

![Motty with a tabs sidebar and three split panes](site/assets/shots/hero.webp)

## Install

### macOS

With [Homebrew](https://brew.sh): `brew install --cask farvisun/tap/motty` (also links the `motty`
command). Or download **Motty.dmg** from the [latest release](https://github.com/farvisun/motty/releases/latest),
open it and drag Motty to Applications. It's one universal build for Apple silicon and Intel Macs
on macOS 13 or later.

The build is signed ad hoc but not notarized yet, so the first launch needs a confirmation:
right-click Motty in Applications and choose **Open**, or run
`xattr -dr com.apple.quarantine /Applications/Motty.app`.

From 0.3.0 Motty updates itself: once a day (`check-for-updates`, Settings › General) and from
**Motty › Check for Updates…** it looks at the latest GitHub release. **Install and Restart**
downloads Motty.dmg, checks its SHA-256 and its Ed25519 signature (0.3.1 and later), replaces the
app and reopens it.

### Linux (beta)

For Ubuntu 22.04 or newer on x86_64, on Wayland or X11. From the
[latest release](https://github.com/farvisun/motty/releases/latest), either:

- **motty_amd64.deb**: `sudo apt install ./motty_amd64.deb`. It includes the `motty` command. Motty
  tells you when there's a new version; install its `.deb` over this one.
- **Motty-x86_64.AppImage**: `chmod +x Motty-x86_64.AppImage`, then run it. It updates itself, and
  links the `motty` command into `~/.local/bin`.

What differs from the Mac:

- Shortcuts are Ctrl+Shift instead of ⌘, as in Ubuntu's own terminal: Ctrl+Shift+T opens a tab,
  Ctrl+Shift+C and V copy and paste, Alt+1…9 picks a tab. Settings › Key Bindings lists and changes
  them. The rest of this page names the Mac's.
- The ☰ button holds the menus.
- Web pages, Markdown and HTML previews and agents' History open in your browser, and PDFs in their
  own app.
- `motty quick-terminal` shows and hides the Quick Terminal. Give it a key in Ubuntu's Settings ›
  Keyboard › Custom Shortcuts. On Wayland it opens as an ordinary window.
- Middle-click pastes what you last selected.
- Not there: AppleScript, Share, Secure Keyboard Entry, Pin Window, Insert › Screenshot and
  see-through theme materials. Programs in the terminal can only copy plain text.
- Known problem: on X11 without a graphics driver (some virtual machines) the window stays black.
  Use the Wayland session, or start Motty with `VK_ICD_FILENAMES=/none`.

## Build and run

```sh
cargo run -p motty-app                    # login shell
cargo run -p motty-app -- -e htop         # run a command instead
cargo build --release -p motty-app        # optimized build: target/release/motty-app
cargo xtask bundle --release              # app bundle: target/release/Motty.app
```

On Ubuntu, building needs `sudo apt install build-essential pkg-config libxkbcommon-x11-dev
libxcb1-dev libfontconfig-dev`; `scripts/package-linux.sh` makes the `.deb` and the AppImage.

Development builds compile Metal shaders at launch (`runtime-shaders` feature), so Xcode's
Metal toolchain isn't required. For release packaging, install it with
`xcodebuild -downloadComponent MetalToolchain` and build with `--no-default-features`.

## Welcome guide

The first launch opens a short guide over the window. It covers:

- what opens at launch;
- a theme, with a live preview;
- the commands that add Motty's MCP server to Claude Code or Codex;
- installing the `motty` command in `/usr/local/bin`;
- the shortcuts worth knowing.

Your choices go straight into `~/.config/motty/config.toml`. Only the lines it sets change. If
you've only had Otty's config so far, that file is copied first, so nothing it set is lost.

The guide keeps coming back until you finish or skip it. To open it again, choose **Welcome
Guide** in the command palette or run `motty action show_welcome`.

## Configuration

Motty reads `~/.config/motty/config.toml`, or an existing `~/.config/otty/config.toml`, with
`config.local.toml` from the same folder applied on top.
Themes are `.ottytheme` TOML files, loaded from `~/.config/motty/themes` and
`~/.config/otty/themes`. Font files dropped into `~/.config/{motty,otty}/fonts` are
registered automatically. Saving a config or theme file applies it to open windows right away.

| Key | Meaning |
|---|---|
| `theme`, `theme-dark` | Theme names for light and dark system appearance |
| `font-family`, `font-size`, `font-ligatures` (`off`, `calt`, `dlig`) | Terminal font |
| `foreground`, `background`, `palette-0`…`palette-15` | Terminal colors when no `theme` is set (a theme's own colors win, as in Otty) |
| `macos-option-as-alt` | Send Option+key as Esc-prefixed (default `false`) |
| `cursor-style` | `block` (default), `bar`, `underline`, `block_hollow`; programs may switch it |
| `cursor-style-blink` | `default_off` (default) and `default_on` let programs turn blinking on or off; `always_off` and `always_on` don't |
| `cursor-color`, `cursor-text` | Cursor colors for themes that don't set their own |
| `cursor-animation` | `off` (default) or `smooth`: the caret glides along its row and pops on click and focus |
| `window-hide-dirty-indicator` | Hide the close button's dot while a command runs |
| `sidebar-visible` | Open windows with the tabs sidebar (default `true`; toggle with ⌘⇧L) |
| `unfocused-split-opacity` | Opacity of split panes without focus (default `0.6`) |
| `on-launch` | `restore_session` (default) reopens last session's windows; `new_window` starts fresh |
| `scrollback-lines`, `shell` | Behaviour |
| `terminal-scroll-smooth` | Scroll by the pixel, snapping to a row when the gesture ends (default `true`) |
| `output-scroll-animation` | How output that scrolls the screen moves: `auto` (follows smooth scroll), `off`, `smooth` |
| `terminal-scroll-past-end`, `terminal-scroll-past-first-line` | Scroll past the last or first line, Otty's modes (default `disabled`) |
| `terminal-scrollbar-hide-on-auto-scroll` | Show the scrollbar only while scrolled away from the live output |
| `dedup-repaint-scrollback` | Drop the stale copies apps that repaint more than the window (Claude Code) leave in scrollback (default `true`) |

### Key bindings

Add `keybind = <trigger>=<action>` lines (repeat the key for more); they apply on save:

```toml
keybind = cmd+shift+k=split_right
keybind = cmd+1=goto_tab:1
# free ⌘D (split right by default)
keybind = cmd+d=unbind
# send bytes: text:..., csi:17~ (ESC [ 17~), esc:O (ESC O)
keybind = ctrl+shift+x=text:git status\n
```

Modifiers are `cmd`, `ctrl`, `alt` (or `opt`) and `shift`, joined with `+`; keys are characters
or names like `enter`, `escape`, `tab`, `space`, `backspace`, `delete`, `left`, `page_up`, `f6`.
Actions are the names `motty action --list` prints (Otty's and Ghostty's spellings such as
`new_split:right` work too). Comments go on their own line: a trailing `#` is part of the
action. Lines Motty can't read are logged and skipped.

## Shell integration

zsh, bash and fish started by Motty load a small script that reports prompts, commands with
their exit status (OSC 133) and the working directory (OSC 7). zsh and fish get it through
`ZDOTDIR` or `XDG_DATA_DIRS`, undone before your startup files run. bash (3.2 and later) is
started with `--rcfile`, and the script runs the login startup files (`/etc/profile`, then
`~/.bash_profile`, `~/.bash_login` or `~/.profile`) before hooking in; it works alongside
bash-preexec. Programs can also send OSC 9 / OSC 777 notifications and OSC 9;4 progress. Turn
it off with `shell-integration = false`, or per shell with
`shell-integration-disabled-shells = ["fish"]`.

## Control from the shell (`motty`)

Motty listens on a Unix socket; shells it starts get `$MOTTY_SOCKET`, `$MOTTY_PANE_ID` and the
`motty` CLI on `PATH`, so scripts and coding agents can drive it:

```sh
motty panes                               # panes in every window (also windows, tabs; --json)
motty pane exec -- cargo test             # run in this pane's shell, wait, print output, exit with its status
motty pane capture --last-command         # output of the last command (also --lines N, --scrollback)
motty pane split -d down --command htop   # new pane; prints its id (--size 30, --cwd, --no-focus)
motty pane send-keys --pane 3 -- q key:Enter   # type into a pane (send-text for text with C escapes)
motty pane wait --pane 3 --tab            # block until every pane of its tab is idle
motty pane mode read-only --pane 3        # lock a pane (also vi, hints, normal)
motty pane find -e 'error\[E\d+\]'        # search screen and scrollback (-c case, -w words, --show opens the bar)
motty pane link --last-command            # motty://pane/12?line=1204; `motty pane focus <link>` goes back there
motty tab new --cwd ~/src; motty tab badge --kind awaiting-input; motty tab close --tab t_4
motty window list; motty window rename --window title:api API; motty open ~/src/api
motty view --right build.log; motty edit src/main.rs
motty watch -- cargo build                # spinner on the tab, then a badge and a notification
motty jump api                            # cd to the best-ranked folder matching "api"
motty pane action split_right             # run any action, as its key would (motty pane action --list)
motty pane wait --pane 3 --text 'ready on \d+' --regex   # block until new output matches (exit 9 on timeout)
motty pane send-text --pane 3 --submit=tab "git pull"   # type and press Return in every pane of its tab
motty agents                              # coding agents in every pane, waiting ones first (alias: activity)
motty worktree new feat/login             # worktree in .worktrees/feat-login, opened in a new tab
motty worktree remove feat/login          # after its teardown script; refused with uncommitted changes
```

`motty worktree` keeps worktrees in the repository's `.worktrees/` folder (left out of git with
`info/exclude`). A `.motty/worktree.toml` in the main checkout can name a `setup` script, run in
each new worktree, and a `teardown` script, run before one is removed; they get
`$MOTTY_WORKTREE_ROOT`, `$MOTTY_WORKTREE` and `$MOTTY_WORKTREE_BRANCH`, and run only once you
approve the file as it is (`motty worktree trust`, or the prompt). Git › New Worktree… types the
command for you.

Panes, tabs and windows are picked with `--pane`, `--tab` and `--window`: an id (`12`, `t_3`,
`w_1`), `index:<n>` for a pane, a 1-based index for a tab or window, `current`, and for
windows also `last` and `title:<pattern>`. A selector that matches nothing exits with status
4. Without one, commands act on the pane they run in. The flat verbs from before (`motty list`,
`run`, `read`, `send`, `split`, `new-tab`, `wait`, `quit`, …) still work. `motty completions
zsh` prints a completion script; `motty features list` shows terminal feature demos.

`motty mcp` serves the same operations to coding agents as MCP tools (`list_panes`, `read_pane`,
`find_in_pane`, `run_command`, `send_text`, `split_pane`, `new_tab`, `focus_pane`, `close_pane`):

```sh
claude mcp add motty -- motty mcp      # Claude Code; Codex: [mcp_servers.motty] command = "motty", args = ["mcp"]
```

Agents can't type into their own pane through it; they split one off and work there.

`run` and `--last-command` need shell integration. `--json` prints machine-readable output; the
protocol (JSON lines) is in `crates/motty-ipc`.

## Settings

Open settings with ⌘, (**Motty ▸ Settings…**). The window has a sidebar of sections:
General, Shell, Controls, Editor, Agents, Appearance, Key Bindings and Advanced. Type anywhere
in the window to search every setting.

Each change is written to `~/.config/motty/config.toml` right away and applies to all open
windows. Only the line for that key changes. A "Default" choice removes the key from the file.

## Menus

The menu bar has Motty, Shell, Edit, View, Window and Help menus. Each item shows its current
shortcut, including any you've rebound with `keybind`.

Right-click in a terminal opens a native menu:

- **Open Link / Copy Link:** when the pointer is on a URL. On a path you get Open, Reveal in
  Finder and Copy Path instead.
- **Copy, Paste, Select All, Find… and Clear Screen.**
- **Split Pane ▸**
- **Read-Only**

A program that captures the mouse (vim, htop, tmux) gets the right-click instead. ⌃-click
always opens the menu.

Set `right-click-action` to change what a plain right-click does: `context-menu` (the
default), `copy`, `paste`, `copy-or-paste` or `ignore`.

## Command palette

⇧⌘P lists every action, with or without a shortcut, grouped (working directory, view, window,
pane, terminal, settings) and showing its keys. Type to narrow it; ↑↓ (or ⌃P/⌃N) pick, ↩ runs
in the focused pane, ⌘↩ runs and keeps the palette open, Esc closes.

## Open Quickly

⇧⌘O jumps to anything: open windows and tabs, recently closed tabs, frequent folders (ranked by
how often and how lately panes visited them), hosts from `~/.ssh/config`, the focused pane's
commands and links, and the files in its folder (what git tracks, newest first). Filters run
across the top: ⌘0 All, ⌘W Opened, ⌘R Recent, ⌘Z Folders, ⌘S SSH, ⌘J Current, ⌘P Files; Tab
cycles them. ⌘J opens straight to Current. ↩ switches, reopens, `cd`s, connects, jumps to the
command or opens the file; hold ⌘ to see ⌘1–⌘9 for the first nine. A path typed from `/` or `~`
gets its own row.

## Autocomplete

At a prompt (with shell integration), Motty suggests the rest of the line from commands you ran
before, as dim text after the cursor: this folder's commands first, any folder's when it has
none. When two are about as likely it shows only the next word they share. Tab accepts, Esc hides
it until you change the line; the `accept_suggestion` action can be bound too. Commands that don't
exist (exit 127) and ones typed after a space aren't remembered. History is kept in
`~/Library/Application Support/Motty/history.json`.

| Key | Meaning |
|---|---|
| `autocomplete-shortcut` | `tab` (default), `tab+right-arrow`, `right-arrow` (Tab stays with the shell), `ctrl+space`, `disable` |
| `autocomplete-inline-suggestion` | Draw the suggestion (default `true`) |
| `autocomplete-on-device-learning` | Remember commands at all (default `true`) |
| `autocomplete-skip-secrets` | Don't remember commands that look like they carry a password, token or key |
| `autocomplete-history-ignore` | Globs never remembered, e.g. `["ssh *", "export *TOKEN*"]` |

## Details panel

⌘⇧R (or the button at the titlebar's right end) opens a panel about the focused pane:

- **Info**: the working directory with Copy Path, Reveal in Finder and Open in… (your
  `open-with-app = "Name|bundle.id"` entries, else VS Code, Cursor, Zed or Xcode when installed),
  the processes running in the pane, and the TCP ports they listen on (click to open). With a
  coding agent in the pane, its group shows what the session has spent, read from the agent's
  own log: context in use, running tokens, and cost when the agent logs one. Claude Code, Codex
  and omp also show their plan quota (from `claude -p "/usage"`, `codex app-server` and
  `omp usage --json`, every 5 minutes and when a task finishes; click to read it again). Turn
  it off per agent under Settings › Agents (`agent-quota-off = claude`) or with Show Plan Quota.
- **Outline**: the pane's commands, newest last; click one to scroll to it.
- **Git**: branch, lines added and removed, the remote, and staged, unstaged and untracked files.
  In the commit field, Write with… has your coding agent write the message for what's staged
  (`claude -p`, `codex exec` or `opencode run`, whichever is installed; `git-ai-command` picks
  another). With `gh` (GitHub) or `glab` (GitLab) logged in, the branch's pull request shows with
  its state and checks, Open and Merge…; without one, Create Pull Request… has the agent write
  the title and description after the repository's template, shows them, then pushes and
  creates it.
- **Files**: a tree of the working directory (↑ goes up a folder; the eye shows dotfiles).
- **Agents**: every coding agent in every window, grouped by project, those waiting for you
  first, with how long each has been working, waiting or idle. Click one to go to its pane.

The `details_info`, `details_outline`, `details_git`, `details_files` and `details_agents` actions
open a tab directly. The panel's width is `details-panel-width`, and whether it's open is kept with the
session.

## Find

⌘F opens the find bar on the focused pane: it searches the screen and scrollback as you type,
highlights every match and counts them. ↩ / ⌘G go to the next match, ⇧↩ / ⇧⌘G the previous,
Esc closes. `Aa` matches case, `ab` whole words, `.*` treats the query as a Rust regex. A
one-line selection seeds the query.

## Vi mode and read-only mode

⌃⇧Space puts the focused pane in vi mode: keys move a cursor through the screen and scrollback
instead of reaching the shell. `hjkl` (or arrows), `w b e`, `W B E`, `0 ^ $`, `H M L`, `gg G`,
`%`, `{ }`, ⌃U/⌃D/⌃B/⌃F, with counts (`5j`). `v`, `V` and ⌃V select (character, line, block),
`o` swaps ends, `y` or ↩ copies and leaves. `/` and `?` open the find bar; after Esc, `n`/`N` step
through matches. Esc or `q` leaves. A bar at the bottom lists the keys; ⌘/ hides or shows it.

In vi mode `f` starts hint mode: every link and path on screen gets a label (home-row letters,
in the cell before it); type one to open it, with ⇧ on the last letter to copy instead. Backspace
undoes a letter, Esc leaves. The `hint_open`, `hint_copy`, `hint_paste` (words) and `hint_reveal`
(paths) actions have no default keys yet; `motty mode hints` starts it from the shell.

Read-only mode refuses typing, paste and mouse reporting (with a beep) while output keeps
streaming. Both show a pill in the titlebar; its × turns the mode off. From the shell:
`motty mode vi | read-only | hints | normal`.

## Links

Hold ⌘ to underline the URL or file path under the pointer (`path:line:column` too; relative
paths resolve against the shell's directory) and see its target at the bottom left. ⌘-click
opens it; ⌘⇧-click reveals a path in Finder or copies a URL. OSC 8 hyperlinks are always
underlined. Config: `link-detection = off`, `link-cmd-click = open | copy | nothing`,
`link-cmd-shift-click = reveal-finder | open-system-default`.

## Session recovery

Windows, tabs, splits and each pane's folder are saved every few seconds, and with each pane's
scrollback (colors included, up to 10 000 lines) on quit, to
`~/Library/Application Support/Motty`. The next launch reopens them; set `on-launch =
"new_window"` to start fresh. After a crash the last snapshot comes back either way. Runs
started with `-e`, `--bounds` or another socket leave the saved session alone.

## Notifications

OSC 9 and OSC 777 notifications show as macOS notifications when their pane isn't the one in
front; clicking one goes to its pane. macOS asks for permission the first time; allow banners
for Motty in System Settings › Notifications.

Coding agents report their state through Motty's hooks. Without one, a program can say what it's
doing with the program status protocol (OSC 7501, `ESC ] 7501 ; state=working:app=claude-code
ST`), and a known agent's state is read from its screen (`agent-screen-detection`, on by
default). Hooks win over status reports, which win over the screen.

## Quick Terminal

A system-wide shortcut, ctrl+` unless `quick-terminal-key` says otherwise (empty turns it off),
drops a Motty window down from the top of the screen over any app; the same shortcut hides it, and
so does switching away, unless it's pinned (View › Pin Window). Window › Quick Terminal opens it
too. It isn't saved with the session.

## Composer and project layouts

The Composer (⇧⌘E) sends with ⌘↩, and to every pane of the tab with ⇧⌘↩ (or All Panes),
skipping panes in Read Only mode or at a password prompt. Its draft is kept with the session.

A project can keep layouts in `.motty/layouts/*.toml` (recipe files, as File › Recipe ›
Export… writes them). They show under File › Recipe and in Open Quickly for panes in that
project; their commands run only once you approve the file as it is, and relative pane folders
(or `{{project_folder}}`) are the project's.

## Splits

| Keys | Action |
|---|---|
| ⌘D, ⌘⌥D, ⇧⌘D, ⌥⇧⌘D | Split right, left, down, up (the new pane starts in the focused pane's folder) |
| ⌃⌘←→↑↓, ⌘], ⌘[ | Focus the pane in that direction, the next or the previous one |
| ⌃⌘=, ⇧⌘↩ | Equalize splits, zoom the focused pane |
| ⌘W | Close the focused pane (the tab with its last one) |
| ⇧⌘T | Reopen the last closed tab, with its splits, folders and scrollback (`motty new-tab --reopen`) |

Drag a divider to resize. Themes set the divider with `[divider] color`, `width`.

## Layout

| Crate | Role |
|---|---|
| `motty-theme` | Theme and config parsing (CSS colors, shadows, borders, edges) |
| `motty-term` | PTY session, VT state, key/mouse/paste encoding |
| `motty-render` | The terminal grid as a GPUI element |
| `motty-app` | The application: windows, chrome, input |

## License

Licensed under [Apache-2.0](LICENSE). Keep the [NOTICE](NOTICE) and credit Mohammad Askari in any redistribution or derivative work.
Bundled JetBrains Mono is under the [SIL Open Font License](crates/motty-app/assets/fonts/jetbrains-mono/OFL.txt).

## Pixel parity

With Otty installed, `cargo xtask parity` renders `xtask/fixtures/render.sh` in both apps at
the same window bounds, captures both windows and prints per-region diff stats; images land
in `target/parity/`. Add `--tabs` to compare a three-tab sidebar, `--split right|down` to split the fixture pane, `--background CMD` (repeatable) to open tabs behind the fixture's, `--wait MS` to delay the captures, `--theme NAME` to switch both
apps to a theme, `--backdrop RRGGBB` to put a solid color behind the window (for materials), and
`--set key=value` (repeatable) to change a config key in both apps, and `--hover x,y` to rest the
pointer on a window point (hover-only chrome; apps may not see a warped pointer move). Otty's config is restored
byte for byte afterwards. Captures are local only.
