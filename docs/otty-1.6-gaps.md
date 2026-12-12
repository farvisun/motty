# Otty 1.6.x gaps

Compared on 2026-12-12: Motty 0.4.0 (`main`) against Otty 1.6.5 (changelog up to November 10,
2026, and `otty-cli config schema --json` from the installed app). Otty's schema has 253 keys;
123 of them are not in `crates/motty-theme/src/schema.rs`.

Size: S (under a day), M (a few days), L (a week or more). Priority 1 (later) to 5 (next).

## Already in Motty

| Otty feature | Where in Motty |
|---|---|
| Program status (OSC 7501) on badge, Dock, Inbox, notifications | `motty-term/src/shell.rs`, `motty-app/src/terminal_view.rs` |
| Inbox with Continue group, tab hover card | `workspace/hover_card.rs`, sidebar |
| About this Pane / About this Tab (id, process, copy id) | `workspace/tabs.rs` |
| Pane capsule: click fans out Split Right, Split Bottom, Zoom | `workspace/pane_drag.rs` |
| Theme picker as a grid with live preview | `workspace/theme_picker.rs` |
| Settings search over every row | `settings.rs` |
| `focus-follows-mouse` (terminals) | `motty-theme/src/schema.rs` |
| Close confirmation ignores idle coding agents | `workspace/closing.rs` |
| Terminal identity (`term`, identification answers) | `motty-term`, Settings ▸ Shell |
| `recipe list` / `recipe apply`, `config schema`, unknown-key refusal in `config set` | `motty-cli/src/catalog.rs`, `config_cmd.rs` |
| Save Selection to Recipe | `actions.rs`, `menus.rs`, palette |
| Frecency folders, `motty jump` | `folders.rs`, `motty-cli/src/folders.rs` |
| Sixel, BiDi/RTL, kitty clipboard | `motty-term/src/graphics`, `motty-render/src/bidi.rs` |
| Copilot, CodeBuddy, Antigravity, Grok, Reasonix agents | `agents.rs`, `agents/hooks.rs` |
| Tab rules (alias, icon, title template), Project Alias | `settings/tab_rules.rs` |
| `tab-icon-placement` (combined / separate) | schema; Otty's default is now `separate` |

## Gaps from the 1.6.x changelog

| # | Feature | Otty key / values | Motty status | Size | Prio | Phase |
|---|---|---|---|---|---|---|
| A1 | Kiro CLI: V3 hooks, badges, notifications, History, Open Quickly, resume, fork | — | partial: hooks, badges, resume done (`ecb370f`); History and Fork wait for Kiro's V3 journal format | M | 4 | A |
| A2 | Agent profiles: several config homes per agent, Connect for detected folders, pane remembers its home, open profile in new tab | `agent-profile` (list, `id\|name\|path`) | missing (single `<agent>.home` exists) | L | 4 | A |
| A3 | Waiting on background work: quiet arc, `>_` for shells, hover card names it; Claude waiting on another session stays busy | — | missing | M | 3 | A |
| A4 | Agent notifications as one choice: Off / When Awaiting Input / When Completes or Awaiting Input | UI over `privilege-notify-agent-task-complete` + `-awaiting-input` | has (`e3de8b8`) | S | 3 | A |
| A5 | Agent icons on Open Quickly session rows | — | missing | S | 2 | A |
| B1 | Tab icon plates | `tab-icon-style` auto/none/orb/rectangle/square/bare; `tab-icon-color` auto/dark/light/tinted; `tab-icon-dim-inactive` no-dim/dim/borderless; `tab-icon-placement` default `separate` | missing | M | 4 | B |
| B2 | Split tab avatar stack (+N, animated); Inbox rows wear plates | — | missing | M | 3 | B |
| B3 | Sidebar Group By submenu (tab menu, new-tab menu, hover preview); By Project captions with rename → Project Alias and drag to reorder; By Date with Inbox headings; divider `+` opens in section folder | — | partial: Group By in the tab menu, renamable By Project headings (Project Alias), split tab keeps its first pane's group (`312084e`); dragging headings, Group By in the new-tab menu and hover preview still missing | L | 4 | B |
| C1 | History reads like a conversation; bottom glass bar (History, Resume, Send to Chat, Open In, Copy); ⌘A | — | partial (toolbar) | M | 3 | C |
| C2 | Folder tab glass footer (Back/Forward, Go Up, Go to Folder, Hidden Files, Find, Send to Chat, Open In); restored folder stays a folder | — | partial | M | 2 | C |
| C3 | Files panel: single click expands; keyboard (←/→, Return/⌘↓, ⌘↑, Esc, ↓ from filter); hover row buttons; Quick Look follows ↑/↓; tree kept on new tab/split | `files-file-action`, `files-folder-action` otty/default-app/reveal | partial | M | 4 | C |
| C4 | Terminate the running program from About this Pane | — | has (`da00081`) | S | 3 | C |
| C5 | Mouse-over focus in every pane kind; not while a button is held or over a divider | `focus-follows-mouse` | has: every pane kind follows the pointer (`panes.rs`); web pane not checked by hand | S | 2 | C |
| C6 | Settings search: ⌘F, "Card › Setting" results with highlight, title matches first, finds recipes | — | has: ⌘F, ranked results, "Section › Group" headings, highlighted match, recipes found (`c6e4e0a`) | S | 3 | C |
| C7 | Theme picker: miniature cards, Light/Dark apart, opens on Current; "Light Theme" group name with a dark theme set | — | partial | M | 2 | C |
| D1 | Tab to Resolve Paths: typos + Finglish, highlight, Esc/⌘Z undo, candidate list | `autocomplete-tab-resolve-path` (bool, off) | partial: typos + Finglish, Esc/⌘Z undo (`4e2c4da`); no highlight on the written path, several matches fall back to the shell instead of a candidate list | M | 4 | D |
| D2 | Plain ssh panes report their prompt (Prompt Queue, waits) | — | missing | M | 3 | D |
| D3 | `theme list --json` with colours; `config set` refuses bad enum values | — | has: `theme list --json` carries colours; `config set` rejects bad enum values and unknown themes | S | 2 | D |

Not planned from the changelog: pinyin, romaji and Hangul in D1 (Finglish instead); Windows beta;
tailcat links (Otty's own service).

## Other Otty keys Motty lacks

Built after phases A–D, in this order: rendering and colours, shell and links, window and session,
then Profiles and Spaces. Keys marked *won't do* are Windows-only, or tied to Otty's own cloud
services (Remote Access, Data Sync, apps.otty.sh). `privilege-caffeinate-lid-closed` needs a
privileged helper and gets its own design check first.

### Appearance

| Key | Values | Default | Description |
|---|---|---|---|
| `font-family-fallback` | list | [] | Fallback fonts tried in order when the primary font can't render a glyph. |
| `font-family-fallback-bold` | list | [] | Optional separate fallback chain for bold cells. Empty falls back to the regular fallback list. |
| `font-family-fallback-italic` | list | [] | Optional separate fallback chain for italic cells. Empty falls back to the regular fallback list. |
| `font-family-fallback-bold-italic` | list | [] | Optional separate fallback chain for bold-italic cells. Empty falls back to the regular fallback list. |
| `window-size` | remember/grid/frame | remember | How new windows decide their initial dimensions: remember last size, fixed by grid (cell counts), or fixed by frame (pixel dimensions) |
| `window-width-px` | number | 1000 | Initial window width in pixels (used when window-size = frame) |
| `window-height-px` | number | 600 | Initial window height in pixels (used when window-size = frame) |
| `window-cols` | number | 80 | Cell columns of the terminal grid when window-size = grid |
| `window-rows` | number | 24 | Cell rows of the terminal grid when window-size = grid |
| `selection-foreground` | cell-foreground |  | Selection text color, or "cell-foreground" / empty to preserve each cell's own foreground |
| `selection-background` | color |  | Selection background color |
| `cursor-opacity` | number | 1 | Cursor opacity (0.0–1.0) |
| `auto-theme-dark-mode` | bool | true | Use `theme` for light and `theme-dark` for dark, switching automatically with the OS appearance. |

### Advanced

| Key | Values | Default | Description |
|---|---|---|---|
| `windows-text-rendering` *(won't do)* | natural/natural-symmetric/gdi/cleartype/aliased | natural | DirectWrite rasterization on Windows: grayscale, ClearType, GDI, or aliased. |
| `live-resize-sigwinch-delay-ms` | number | 50 | How long a live window drag must stay still before a mid-drag SIGWINCH. `0` waits until drag-end. |
| `tab-project-icon` | bool | true | Show each project's own icon (app icon, favicon, README logo) on project cards in the tabs panel's By Project (Expanded) view. Off = rule… |
| `session-log-size-mb` | number | 5 | Maximum session log file size in megabytes for recover & scrollback history |
| `session-log-mode` | plain/redacted/off | redacted | `plain` stores raw output; `redacted` masks secrets; `off` records nothing. |
| `freeze-inactive-tab` | bool | false | Release inactive terminal GPU surfaces and recreate them on switch; off by default for smoother tab switching |
| `max-fps` | number | 0 | Redraw cap. `0` follows the display; `60` uses less CPU on a ProMotion panel. |
| `bold-color` | bright | none | Bold text color (empty=none, "bright", or hex) |
| `faint-opacity` | number | 0.5 | Opacity for dim/faint text (0.0–1.0) |
| `mouse-reporting` | bool | true | Enable mouse event reporting |
| `mouse-scroll-multiplier` | string | discrete:3,precision:1 | Scroll speed for Otty's own scrollback. Does not scale events sent to mouse-aware apps. |
| `ctrl-hold-threshold-ms` *(won't do)* | number | 1500 | Hold duration before a Ctrl chord goes to the shell, when `ctrl-shortcuts` is `hold`. |
| `scroll-to-bottom` | keystroke/output/no-keystroke/no-output | ["keystroke", "no-output"] | When the viewport snaps back to the bottom. Comma-separated subset of `keystroke`, `output`, with `no-`-prefixed forms to disable. |
| `flow-control` | bool | false | Let Ctrl+S pause output and Ctrl+Q resume it. Off by default — it usually looks like a freeze. |
| `feature-preview` *(won't do)* | bool | false | Unlock in-development features in this build (Otty Anywhere, Data Sync, ottyd sessions, and on macOS Spaces, Chat View and Command GUI). |
| `login-greeting` | bool | false | Suppress macOS’s `motd` / "Last login" greeting in shells Otty launches. |
| `background-opacity` | number | 1 | Terminal background opacity (0.5u20131.0). Takes effect on the next window open. |
| `window-opacity` | number | 1 | Entire window opacity (0.5u20131.0). Takes effect on the next window open. |
| `taskbar-progress` *(won't do)* | bool | true | Fill the taskbar button while a session reports progress (OSC 9;4) |
| `taskbar-error-badge` *(won't do)* | bool | true | Turn the taskbar button red when a command fails; click it to jump to the failing tab |
| `autocomplete-inline-provider` *(won't do)* | otty/psreadline | otty | Who draws the faded preview at a PowerShell prompt. |
| `autocomplete-description-language` | system/english/chinese | system | Language used for autocomplete spec descriptions. `system` follows the UI language. |
| `privilege-badge-activity` | bool | true | Show error alert on tab when a command fails |
| `detect-awaiting-input` | bool | true | Detect [y/n], password and ENTER prompts and show the awaiting-input badge |
| `quick-terminal-persist-session` | bool | false | Keep the Quick Terminal session alive across show/hide cycles instead of starting fresh each time. |
| `quick-terminal-cwd` | current-pane/last-used | current-pane | CWD strategy when the Quick Terminal opens: `current-pane` follows the focused pane; `last-used` keeps the last directory the Quick Termi… |
| `open-quickly-folders-limit` | number | 12 | Maximum number of frecency-ranked folders surfaced in the Open Quickly picker. |

### (hidden)

| Key | Values | Default | Description |
|---|---|---|---|
| `window-profile` *(won't do)* | string |  | Profile id a new window's first pane uses. Empty = default-profile. |
| `tab-profile` *(won't do)* | string |  | Profile id a new tab uses. Empty = default-profile. |
| `split-profile` *(won't do)* | string |  | Profile id a new split pane uses. Empty = default-profile. |
| `scrollback-limit` | number |  | Scrollback as a byte budget (Ghostty's spelling): divided by 80 to set scrollback-lines. |
| `agent-profile` | list | [] | Extra config homes for a coding agent, one per entry (e.g. claude\|claude2\|~/.claude2). Otty installs hooks into, detects and resumes se… |
| `hint-pattern` | list | [] | Named regular expressions Hint Mode scans for, one per entry. Reusing a name replaces that pattern. |
| `palette` | list | ["0=#282a36", "1=#ff5555", "2=#50fa7b",  | ANSI palette entries 0–15. Each `palette = N=#rrggbb` line sets one entry; the theme supplies the rest. |
| `mouse-shift-to-select` *(won't do)* | bool | true | Deprecated: true = Shift bypasses mouse reporting, false = nothing does. Use bypass-mouse-reporting-modifiers. |
| `remote-access-pin-required` *(won't do)* | bool | true | Deprecated and ignored: each Remote Access share link now carries its own code. |
| `remote-relay-url` *(won't do)* | string | https://anywhere.otty.sh | Remote Access signaling / relay service URL. Must not be empty. |
| `open-with-command` | list | [] | Add a TUI command (e.g. `yazi`, `lazygit`) to "Open in" submenus; it runs in a new tab rooted at the target. `{}` in the command is repla… |
| `profile` *(won't do)* | list | [] | Profile ids, in menu order, one per entry. Each profile's settings live in <config dir>/profiles/<id>.toml. |
| `default-profile` *(won't do)* | string |  | Id of the profile new panes use. Empty = the first profile. |
| `ui-panel-background` | color |  | Chrome frame behind the terminal grid. (Not the app's main background — that's `background`.) |
| `ui-panel-surface` | color |  | Surface/card background. |
| `ui-panel-border` | color |  | Panel border. Accepts 8-digit `#rrggbbaa` for a translucent border. |
| `ui-border-subtle` | color |  | Subtle/secondary border. |
| `ui-text-primary` | color |  | Primary UI text. |
| `ui-text-secondary` | color |  | Secondary UI text. |
| `ui-text-tertiary` | color |  | Tertiary/muted UI text. |
| `ui-hover` | color |  | Hover highlight. |
| `ui-active` | color |  | Active/pressed highlight. |
| `ui-accent` | color |  | Accent color (defaults to blue). |
| `ui-font-family` | string |  | Font family for UI chrome text. |
| `ui-font-size` | number |  | Font size for UI chrome text in points. |
| `stay-in-tray` *(won't do)* | bool | false | Windows only. Keep Otty running after the last window closes, reachable from the tray icon. |
| `show-tray-icon` *(won't do)* | bool | true | Windows only. Show the notification-area (tray) icon. Forced on while `stay-in-tray` is set. |
| `quick-access` *(won't do)* | list | [] | Pinned entries for the `+` menu, the tray menu and the Jump List, one per line: `quick-access = 'kind="folder" value="C:\dev\otty" label=… |
| `zoxide-local-path` | string |  | Explicit path to the `zoxide` binary. Empty = auto-detect. Settings-hidden. |

### Shell

| Key | Values | Default | Description |
|---|---|---|---|
| `xtversion` | string | auto | Terminal name answered to XTVERSION (`CSI > q`). `auto` answers otty(<version>); `kitty` / `ghostty` impersonate those terminals; anythin… |
| `session-restore-multiplayer` | bool | true | Reattach multiplexer sessions when restoring a window. Currently only tmux is supported. |
| `session-restore-processes` | none/whitelist/all | none | Re-launch pane commands when a window is restored: none, whitelist, or all. |
| `session-restore-process-allowlist` | list | [] | Command prefixes re-run when restore is set to `whitelist`. |
| `terminal-resume-protocol` | bool | true | Let editors, SSH, and coding agents declare how to relaunch themselves on restart (OSC 88). |
| `ssh-integration` | bool | true | Wrap SSH commands to forward env, install terminfo, and enable remote file/git access |
| `ssh-session-persistence` *(won't do)* | bool | false | Keep shells running on the host when the connection drops, and reconnect where you left off. The default for hosts you have not set indiv… |
| `omit-otty-prefix` | bool | false | Type `edit foo.txt` instead of `otty edit foo.txt` in shells Otty launches. |
| `cli-allow-overwrite` | bool | false | Let omit-prefix / custom aliases replace existing shell functions of the same name. |
| `cli-alias` | list | [] | Rename built-in CLI subcommands (e.g. `v=view`). Takes effect in a new shell. |
| `notification-attention` | bool | true | Bounce the Dock icon when a notification arrives and Otty isn't the active app |
| `notification-sound` | error/finish/app | [] | Which notification categories play a sound. Empty is silent. |
| `frecency-auto-record` | bool | true | Record every CWD change in an Otty pane into the jump database. Powers `otty jump` and the Folders tab in Open Quickly. |
| `zoxide-enabled` | bool | true | Also remove paths from your local `zoxide` database when you run `otty ignore` or "Forget this folder" (if zoxide is installed). |

### View

| Key | Values | Default | Description |
|---|---|---|---|
| `tab-icon-style` | auto/none/orb/rectangle/square/bare | none | The shape behind a tab's logo: orb, rectangle or square. Logo Only removes the backplate; None hides the logo. Auto uses the style the th… |
| `tab-icon-color` | auto/dark/light/tinted | auto | The backplate colour for Orb, Rectangle and Square. Follow Theme adapts to the theme and preserves Orb's program colours. |
| `tab-icon-dim-inactive` | no-dim/dim/borderless | no-dim | Choose how idle tab icons appear. Dim only makes the backplate transparent; Borderless uses Logo Only. Selected or hovered tabs and proce… |
| `enable-spaces` | bool | false | Group each window's tabs into Spaces you can switch between from the tabs sidebar. |
| `spaces-footer` | updated/always/hover | updated | When the Spaces footer at the bottom of the tabs sidebar is visible. |
| `files-file-action` | otty/default-app/reveal | otty | The button shown left of "…" when hovering a file in the Details panel Files tab |
| `files-folder-action` | otty/default-app/reveal | default-app | The button shown left of "…" when hovering a folder in the Details panel Files tab |
| `web-pane-persist-cookies` | bool | true | Keep web-pane cookies on disk so a sign-in survives close and restart. |

### Controls

| Key | Values | Default | Description |
|---|---|---|---|
| `ctrl-shortcuts` *(won't do)* | shell/hold/left/right | shell | How a bare Ctrl chord is split between a Windows shortcut and the control byte the shell reads. |
| `ctrl-c-action` *(won't do)* | shell/copy-selection | copy-selection | Whether Ctrl+C copies a selection (Windows Terminal style) or always sends ^C to the shell. |
| `bypass-mouse-reporting-modifiers` | none/shift/ctrl/alt/ctrl+shift/super | shift | Hold this modifier while clicking to select text or open a link even when the running app captures the mouse |
| `link-click-over-mouse-mode` | bool | true | Ctrl-click a link to open it even when a full-screen app has mouse reporting on |
| `cursor-click-to-move` | bool | true | Click in the prompt to move the shell cursor by sending arrow keys |
| `link-open-with` | browser/otty | browser | Where Cmd+click and the right-click "Open Link" item open a URL |
| `file-open-with` | default-app/otty | default-app | Where Cmd+click and the right-click "Open File" item open a file path |
| `folder-open-with` | default-app/otty | default-app | Where Cmd+click and the right-click "Open Folder" item open a folder path |
| `script-open-action` | run/edit | run | Run or edit an executable script opened with Otty from Finder (double-click, Open With, `open script.sh`). Text files that are not execut… |
| `link-schemes` | all/custom | all | Extra URL schemes to underline and make clickable. `http(s)`, `file`, and `mailto` are always detected. |
| `link-scheme-allowlist` | list | [] | Extra URL schemes to auto-detect when "Auto-Detect Link Schemes" is set to `custom` (e.g. `codex`, `ssh`, `vscode`). Bare scheme names, n… |
| `link-previews` | bool | true | Show a corner pill with the hovered link. Off keeps links clickable but hides the preview. |
| `otty-gui-download-rules` *(won't do)* | bool | true | When a command opens as a form, fetch its rules from apps.otty.sh. Checks each app at most once a day |
| `selection-backspace-deletes` | bool | true | When Backspace is pressed with text selected on the prompt line, delete the selection instead of a single character at the cursor |
| `command-history-scope` | follow-shell/shared/per-pane | per-pane | Whether panes share command history as you type, or each keeps its own |
| `history-up-arrow` | auto/sequential/prefix-search | auto | Whether the Up arrow walks history entry by entry or filters by what you have typed |
| `default-git-client` | string |  | Preferred git GUI for Details ▸ Git “Open in”. Empty uses the first installed client. |
| `autocomplete-show-candidates` | disable/auto/escape/option-escape | escape | When to show the candidate panel |
| `autocomplete-tab-resolve-path` | bool | false | Turns pinyin, romaji, and typos into the real path |

### Remote

| Key | Values | Default | Description |
|---|---|---|---|
| `remote-access` *(won't do)* | bool | false | Master switch for being taken over. Off: nothing here can be taken over — this device can still take over others and approve new ones. |
| `remote-access-takeover` *(won't do)* | off/ask/always | ask | What happens when one of your devices wants a pane here: off, ask (Allow / Deny on this device), or always let it in. Only applies while … |
| `remote-access-session-timeout` *(won't do)* | number | 0 | Minutes an idle shared session lasts before it ends, and how long a share link with a PIN stays valid. 0 = never. |
| `remote-access-direct-port` *(won't do)* | number | 0 | Port the direct listener binds so paired devices can skip the relay. 0 picks a free port; a fixed one is easier to open on a firewall. |
| `remote-helper-policy` *(won't do)* | never/ask/always | ask | Keeps sessions running when the connection drops, and adds completions, host stats, the file tree and code search. Otty installs under ~/… |

### Data

| Key | Values | Default | Description |
|---|---|---|---|
| `data-sync` *(won't do)* | bool | false | Keep configuration and dotfiles the same on every device, end-to-end encrypted. |

### Key Bindings

| Key | Values | Default | Description |
|---|---|---|---|
| `global-hotkey-open-window` | string |  | System-wide shortcut that brings Otty to the foreground. Empty = none. |
| `global-hotkey-toggle-visibility` | string |  | System-wide shortcut that shows Otty in the background and hides it when in front. Empty = none. |

### General

| Key | Values | Default | Description |
|---|---|---|---|
| `language` | system/chinese/english | system | UI language |
| `auto-update` | bool | true | Check for updates in the background and prompt to install |
| `new-window-when-all-windows-closed` | bool | false | Open a new window when the last one is closed |

### Agents

| Key | Values | Default | Description |
|---|---|---|---|
| `privilege-caffeinate-lid-closed` | bool | false | Extend keep-awake to a closed lid. Needs a privileged helper you approve once; without it macOS sleeps a closed Mac no matter what Otty h… |

### Editor

| Key | Values | Default | Description |
|---|---|---|---|
| `editor-vim` | bool | false | Modal editing in file / editor panes: open in Normal mode (h j k l to move, i / a to insert, v for Visual, d / c / y operators). Esc retu… |
