//! A terminal session: PTY + child process + VT state, with parsing done on
//! our PTY reader thread ([`pty_loop`]). UI layers hold a [`Session`] and receive
//! [`SessionEvent`]s; content wakeups are coalesced so a flood of output
//! produces at most one pending notification.

use std::collections::HashMap;
use std::os::fd::{AsRawFd, RawFd};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use alacritty_terminal::event::{Event, EventListener, WindowSize};
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line, Point};
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::{self, Term, TermMode};
use alacritty_terminal::tty;
use alacritty_terminal::vte::ansi::CursorStyle;

pub mod clipboard;
mod graphemes;
pub mod graphics;
/// Pointer shapes programs ask for with OSC 22.
pub use alacritty_terminal::vte::ansi::cursor_icon::CursorIcon;
pub mod input;
mod kitty_keys;
pub mod links;
#[cfg(target_os = "linux")]
pub mod linux;
mod modify_other_keys;
pub mod perf;
mod pty_loop;
mod pty_reader;
pub mod repaint;
pub mod search;
pub mod shell;
pub mod snapshot;
pub mod system;
pub mod vt;

#[cfg(target_os = "linux")]
use linux::{children, process_cwd, process_name, process_start};
use pty_loop::{LoopSender, Msg, PtyLoop};

pub use alacritty_terminal;
pub use system::SystemState;

pub type Terminal = Term<EventProxy>;

/// Events delivered to the UI thread.
pub enum SessionEvent {
    /// Terminal content changed. Re-arm with [`Session::take_wakeup`].
    Wakeup,
    Title(Option<String>),
    Bell,
    ClipboardStore(String),
    /// The application asked to read the clipboard; reply via `Session::write`
    /// with `format(contents)`.
    ClipboardLoad(Arc<dyn Fn(&str) -> String + Send + Sync>),
    /// Reply needed: the formatter turns an RGB color into the response sequence.
    ColorRequest(
        usize,
        Arc<dyn Fn(alacritty_terminal::vte::ansi::Rgb) -> String + Send + Sync>,
    ),
    TextAreaSizeRequest(Arc<dyn Fn(WindowSize) -> String + Send + Sync>),
    CursorBlinkingChange,
    Exited(Option<i32>),
    /// A command run from an integrated shell finished.
    CommandFinished {
        exit: Option<i32>,
        duration: Option<std::time::Duration>,
    },
    /// OSC 9 / OSC 777 desktop notification.
    Notification {
        title: Option<String>,
        body: String,
    },
    /// The shell reported a new cwd or progress; see [`Session::shell`].
    ShellChanged,
    /// A program reported its status (OSC 7501).
    ProgramStatus(shell::ProgramStatus),
    /// The shell is at a fresh prompt, ready for input.
    PromptReady,
    /// A program used the kitty clipboard protocol (OSC 5522); answer with
    /// `Session::write` and the request's reply.
    Clipboard(clipboard::Request),
}

impl std::fmt::Debug for SessionEvent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Wakeup => f.write_str("Wakeup"),
            Self::Title(t) => write!(f, "Title({t:?})"),
            Self::Bell => f.write_str("Bell"),
            Self::ClipboardStore(_) => f.write_str("ClipboardStore"),
            Self::ClipboardLoad(_) => f.write_str("ClipboardLoad"),
            Self::ColorRequest(i, _) => write!(f, "ColorRequest({i})"),
            Self::TextAreaSizeRequest(_) => f.write_str("TextAreaSizeRequest"),
            Self::CursorBlinkingChange => f.write_str("CursorBlinkingChange"),
            Self::Exited(code) => write!(f, "Exited({code:?})"),
            Self::CommandFinished { exit, duration } => {
                write!(f, "CommandFinished({exit:?}, {duration:?})")
            }
            Self::Notification { title, body } => write!(f, "Notification({title:?}, {body:?})"),
            Self::ShellChanged => f.write_str("ShellChanged"),
            Self::ProgramStatus(s) => write!(f, "ProgramStatus({s:?})"),
            Self::PromptReady => f.write_str("PromptReady"),
            Self::Clipboard(_) => f.write_str("Clipboard"),
        }
    }
}

#[derive(Clone)]
pub struct EventProxy {
    tx: async_channel::Sender<SessionEvent>,
    wakeup_pending: Arc<AtomicBool>,
    /// Output batches parsed so far (for `perf`'s input timing).
    outputs: Arc<std::sync::atomic::AtomicU64>,
    pty_tx: Arc<std::sync::OnceLock<LoopSender>>,
    /// The session's VT options, which replies follow.
    vt: Arc<std::sync::Mutex<vt::VtOptions>>,
}

impl EventProxy {
    fn send_session_event(&self, event: SessionEvent) {
        let _ = self.tx.try_send(event);
    }

    fn vt(&self) -> std::sync::MutexGuard<'_, vt::VtOptions> {
        self.vt.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl EventListener for EventProxy {
    fn send_event(&self, event: Event) {
        let ev = match event {
            Event::Wakeup => {
                if perf::enabled() {
                    self.outputs.fetch_add(1, Ordering::AcqRel);
                }
                if self.wakeup_pending.swap(true, Ordering::AcqRel) {
                    return;
                }
                SessionEvent::Wakeup
            }
            // Replies the terminal generates itself (DSR, DA) go straight back.
            Event::PtyWrite(text) => {
                tracing::trace!(?text, "pty reply");
                if let Some(tx) = self.pty_tx.get() {
                    tx.send(Msg::Input(text.into_bytes().into()));
                }
                return;
            }
            Event::Title(t) => SessionEvent::Title(Some(t)),
            Event::ResetTitle => SessionEvent::Title(None),
            Event::Bell => SessionEvent::Bell,
            Event::ClipboardStore(_, s) => SessionEvent::ClipboardStore(s),
            Event::ClipboardLoad(_, f) => SessionEvent::ClipboardLoad(f),
            Event::ColorRequest(i, f) => {
                let report = self.vt().color_report;
                if report == vt::ColorReport::None {
                    return;
                }
                SessionEvent::ColorRequest(
                    i,
                    Arc::new(move |rgb| report.apply(f(rgb)).unwrap_or_default()),
                )
            }
            Event::TextAreaSizeRequest(f) => SessionEvent::TextAreaSizeRequest(f),
            Event::CursorBlinkingChange => SessionEvent::CursorBlinkingChange,
            Event::ChildExit(status) => SessionEvent::Exited(status.code()),
            Event::Exit => SessionEvent::Exited(None),
            Event::MouseCursorDirty => return,
        };
        let _ = self.tx.try_send(ev);
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GridSize {
    pub cols: u16,
    pub rows: u16,
    pub cell_width: f32,
    pub cell_height: f32,
}

impl GridSize {
    fn window_size(self) -> WindowSize {
        WindowSize {
            num_cols: self.cols,
            num_lines: self.rows,
            cell_width: self.cell_width.round() as u16,
            cell_height: self.cell_height.round() as u16,
        }
    }
}

impl Dimensions for GridSize {
    fn total_lines(&self) -> usize {
        self.rows as usize
    }

    fn screen_lines(&self) -> usize {
        self.rows as usize
    }

    fn columns(&self) -> usize {
        self.cols as usize
    }
}

#[derive(Clone, Debug, Default)]
pub struct SessionConfig {
    /// Program and arguments; `None` runs the user's login shell.
    pub command: Option<(String, Vec<String>)>,
    pub working_directory: Option<PathBuf>,
    pub env: HashMap<String, String>,
    pub scrollback: usize,
    /// Shape and blinking until the program asks for another (DECSCUSR).
    pub cursor_style: CursorStyle,
    /// Output to show before the program's (restored scrollback).
    pub preload: Option<Vec<u8>>,
    pub vt: vt::VtOptions,
    /// East-Asian-Ambiguous characters in these ranges take two cells
    /// (`widen-ambiguous`). Fixed for the session's life: changing widths
    /// under a running program would desync its cursor.
    pub wide_ambiguous: Vec<std::ops::RangeInclusive<char>>,
}

/// The Term's config for Motty's options.
fn term_config(
    cursor_style: CursorStyle,
    scrollback: usize,
    vt: &vt::VtOptions,
    wide_ambiguous: &[std::ops::RangeInclusive<char>],
) -> term::Config {
    term::Config {
        scrolling_history: if scrollback == 0 { 10_000 } else { scrollback },
        default_cursor_style: cursor_style,
        // Both directions reach the app, which applies the clipboard
        // privileges (read asks by default).
        osc52: term::Osc52::CopyPaste,
        kitty_keyboard: vt.kitty_keyboard,
        wide_ambiguous: wide_ambiguous.to_vec(),
        ..Default::default()
    }
}

pub struct Session {
    pub term: Arc<FairMutex<Terminal>>,
    pty_tx: LoopSender,
    wakeup_pending: Arc<AtomicBool>,
    outputs: Arc<std::sync::atomic::AtomicU64>,
    /// When `perf` is on: the first input not yet answered, and the output
    /// count then.
    input_mark: std::sync::Mutex<Option<(std::time::Instant, u64)>>,
    size: GridSize,
    pid: u32,
    /// PTY master, kept for foreground-process queries. Owned by the event loop.
    master_fd: RawFd,
    shell: Arc<std::sync::Mutex<shell::ShellState>>,
    vt: Arc<std::sync::Mutex<vt::VtOptions>>,
    /// Bumped by the PTY thread whenever the program redraws in place.
    redraws: Arc<AtomicU64>,
    /// `dedup-repaint-scrollback`.
    dedup_repaints: Arc<AtomicBool>,
    wide_ambiguous: Vec<std::ops::RangeInclusive<char>>,
    graphics: Arc<std::sync::Mutex<graphics::Graphics>>,
}

impl Session {
    pub fn spawn(
        config: SessionConfig,
        size: GridSize,
    ) -> anyhow::Result<(Self, async_channel::Receiver<SessionEvent>)> {
        let (tx, rx) = async_channel::unbounded();
        let wakeup_pending = Arc::new(AtomicBool::new(false));
        let outputs = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let pty_tx_cell = Arc::new(std::sync::OnceLock::new());
        let vt = Arc::new(std::sync::Mutex::new(config.vt.clone()));
        let proxy = EventProxy {
            tx,
            wakeup_pending: wakeup_pending.clone(),
            outputs: outputs.clone(),
            pty_tx: pty_tx_cell.clone(),
            vt: vt.clone(),
        };

        let mut env = config.env.clone();
        // The app may pick another `$TERM` (the `term` key).
        env.entry("TERM".into())
            .or_insert_with(|| "xterm-256color".into());
        env.insert("COLORTERM".into(), "truecolor".into());
        env.insert("TERM_PROGRAM".into(), "motty".into());
        // Amazon Q / Fig exec their own terminal mid-.zshrc unless this is
        // set, which would drop the shell integration's marks.
        env.insert("CW_TERM".into(), "motty".into());
        env.insert(
            "TERM_PROGRAM_VERSION".into(),
            env!("CARGO_PKG_VERSION").into(),
        );

        let options = tty::Options {
            shell: config
                .command
                .clone()
                .map(|(program, args)| tty::Shell::new(program, args)),
            working_directory: config.working_directory.clone(),
            drain_on_exit: true,
            env,
        };
        let pty = tty::new(&options, size.window_size(), 0)?;
        let pid = pty.child().id();
        let master_fd = pty.file().as_raw_fd();

        let term_config = term_config(
            config.cursor_style,
            config.scrollback,
            &config.vt,
            &config.wide_ambiguous,
        );
        let mut terminal = Term::new(term_config, &size, proxy.clone());
        if let Some(bytes) = &config.preload {
            let mut parser: alacritty_terminal::vte::ansi::Processor =
                alacritty_terminal::vte::ansi::Processor::new();
            parser.advance(&mut terminal, bytes);
        }
        let term = Arc::new(FairMutex::new(terminal));
        let shell = Arc::new(std::sync::Mutex::new(shell::ShellState::default()));
        let repaint = repaint::Repaint::default();
        let (redraws, dedup_repaints) = (repaint.redraws(), repaint.enabled());
        let mut images = graphics::Graphics::default();
        let window = size.window_size();
        images.set_cell_size(window.cell_width, window.cell_height);
        let graphics = Arc::new(std::sync::Mutex::new(images));
        let (pty_loop, pty_tx) = PtyLoop::new(
            pty,
            term.clone(),
            proxy,
            shell.clone(),
            window,
            repaint,
            graphics.clone(),
        )?;
        let _ = pty_tx_cell.set(pty_tx.clone());
        pty_loop.spawn();

        Ok((
            Self {
                term,
                pty_tx,
                wakeup_pending,
                outputs,
                input_mark: Default::default(),
                size,
                pid,
                master_fd,
                shell,
                vt,
                redraws,
                dedup_repaints,
                wide_ambiguous: config.wide_ambiguous,
                graphics,
            },
            rx,
        ))
    }

    /// Applies changed config to a running terminal; the cursor style only
    /// matters until a program sets its own.
    pub fn set_options(&self, cursor_style: CursorStyle, scrollback: usize, vt: vt::VtOptions) {
        let options = term_config(cursor_style, scrollback, &vt, &self.wide_ambiguous);
        *self.vt.lock().unwrap_or_else(|e| e.into_inner()) = vt;
        self.term.lock().set_options(options);
    }

    /// The VT options this session follows.
    pub fn vt(&self) -> vt::VtOptions {
        self.vt.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// The mode to encode keys in, or `None` while the program has locked
    /// the keyboard (KAM).
    pub fn key_mode(&self) -> Option<TermMode> {
        let mode = *self.term.lock().mode();
        let vt = self.vt.lock().unwrap_or_else(|e| e.into_inner());
        (!vt.keyboard_locked(mode)).then(|| vt.key_mode(mode))
    }

    /// How many times the program has redrawn in place (moved the cursor
    /// up, inserted or deleted lines, cleared the screen) so far: output
    /// between two readings that changed it wasn't plain scrolling.
    pub fn redraws(&self) -> u64 {
        self.redraws.load(Ordering::Relaxed)
    }

    /// `dedup-repaint-scrollback`: drop the stale copies of repaints taller
    /// than the window (see [`repaint`]).
    pub fn set_dedup_repaints(&self, on: bool) {
        self.dedup_repaints.store(on, Ordering::Relaxed);
    }

    /// Re-arms content wakeups. Call before reading the terminal for a frame,
    /// so output arriving during the frame schedules another one.
    pub fn take_wakeup(&self) {
        self.wakeup_pending.store(false, Ordering::Release);
    }

    pub fn write(&self, bytes: impl Into<std::borrow::Cow<'static, [u8]>>) {
        let bytes = bytes.into();
        tracing::trace!(bytes = ?String::from_utf8_lossy(&bytes), "pty write");
        if !bytes.is_empty() {
            if perf::enabled() {
                let mut mark = self.input_mark.lock().unwrap_or_else(|e| e.into_inner());
                mark.get_or_insert((
                    std::time::Instant::now(),
                    self.outputs.load(Ordering::Acquire),
                ));
            }
            self.pty_tx.send(Msg::Input(bytes));
        }
    }

    /// When `perf` is on: the time of the input the program has answered
    /// since, once. The frame being drawn shows the answer.
    pub fn take_answered_input(&self) -> Option<std::time::Instant> {
        if !perf::enabled() {
            return None;
        }
        let mut mark = self.input_mark.lock().unwrap_or_else(|e| e.into_inner());
        let (at, outputs) = (*mark)?;
        if self.outputs.load(Ordering::Acquire) > outputs {
            *mark = None;
            return Some(at);
        }
        None
    }

    pub fn size(&self) -> GridSize {
        self.size
    }

    pub fn resize(&mut self, size: GridSize) {
        if size == self.size || size.cols == 0 || size.rows == 0 {
            return;
        }
        self.size = size;
        self.term.lock().resize(size);
        self.pty_tx.send(Msg::Resize(size.window_size()));
    }

    /// Inline images. Lock the terminal first when holding both.
    pub fn graphics(&self) -> std::sync::MutexGuard<'_, graphics::Graphics> {
        self.graphics.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The images, shared, for the terminal element.
    pub fn graphics_handle(&self) -> Arc<std::sync::Mutex<graphics::Graphics>> {
        self.graphics.clone()
    }

    pub fn pid(&self) -> u32 {
        self.pid
    }

    /// Process group currently in the foreground of the PTY (the running
    /// command, or the shell when idle).
    pub fn foreground_pid(&self) -> Option<i32> {
        // SAFETY: tcgetpgrp only reads from the descriptor.
        let pgid = unsafe { libc::tcgetpgrp(self.master_fd) };
        (pgid > 0).then_some(pgid)
    }

    /// Whether the program reading the terminal hides what's typed, as a
    /// password prompt does (sudo, ssh, login): echo off, line mode on.
    pub fn reading_secret(&self) -> bool {
        // SAFETY: tcgetattr only fills the struct from the descriptor.
        let mut t: libc::termios = unsafe { std::mem::zeroed() };
        if unsafe { libc::tcgetattr(self.master_fd, &mut t) } != 0 {
            return false;
        }
        t.c_lflag & libc::ECHO == 0 && t.c_lflag & libc::ICANON != 0
    }

    /// Short name of the foreground process, e.g. `zsh` or `vim`.
    pub fn foreground_process_name(&self) -> Option<String> {
        process_name(self.foreground_pid()?)
    }

    /// The shell's pid. On macOS the default shell is started through
    /// `/usr/bin/login`, so the spawned process is `login` (root-owned, so
    /// its name is unreadable) and the shell is its child.
    fn shell_pid(&self) -> i32 {
        let pid = self.pid as i32;
        match process_name(pid).as_deref() {
            None | Some("login") => first_child(pid).unwrap_or(pid),
            _ => pid,
        }
    }

    /// Sudo, SSH and caffeinate among the shell's descendants.
    pub fn system_state(&self) -> SystemState {
        let procs = self.processes();
        SystemState::from_processes(
            procs.iter().skip(1).map(|p| (p.pid, p.name.as_str())),
            system::process_args,
        )
    }

    /// Short name of the shell, e.g. `zsh`.
    pub fn shell_name(&self) -> Option<String> {
        process_name(self.shell_pid())
    }

    /// The shell and every process under it, parents before children.
    pub fn processes(&self) -> Vec<ProcessInfo> {
        let mut out = Vec::new();
        let mut queue = vec![self.shell_pid()];
        while let Some(pid) = queue.pop() {
            if out.len() >= 64 {
                break;
            }
            let Some(name) = process_name(pid) else {
                continue;
            };
            out.push(ProcessInfo {
                pid,
                name,
                started: process_start(pid),
            });
            let mut children = children(pid);
            children.reverse();
            queue.extend(children);
        }
        out
    }

    /// Whether the shell is running a command rather than waiting at a
    /// prompt. Non-interactive shells keep children in their own process
    /// group, so child processes are checked as well as the foreground group.
    pub fn is_busy(&self) -> bool {
        // With shell integration the marks say exactly; children of the
        // shell may be prompt helpers (async git status and the like).
        {
            let state = self.shell();
            if state.integrated {
                return state
                    .blocks
                    .back()
                    .is_some_and(|b| b.started.is_some() && b.finished.is_none());
            }
        }
        let shell = self.shell_pid();
        self.foreground_pid().is_some_and(|pgid| pgid != shell) || first_child(shell).is_some()
    }

    /// What shell integration has reported (cwd, command blocks).
    pub fn shell(&self) -> std::sync::MutexGuard<'_, shell::ShellState> {
        self.shell.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The visible screen as text, without trailing blank lines.
    pub fn screen_text(&self) -> String {
        let term = self.term.lock();
        let last = term.screen_lines() as i32 - 1;
        text_between(&term, Line(0), Line(last))
            .trim_end_matches('\n')
            .to_owned()
    }

    /// The last `n` lines, scrollback included, without trailing blank lines.
    pub fn last_lines(&self, n: usize) -> String {
        let term = self.term.lock();
        // Blank rows under the cursor aren't lines yet.
        let mut bottom = term.bottommost_line();
        let cursor = term.grid().cursor.point.line;
        while bottom > cursor && term.grid()[bottom].is_clear() {
            bottom -= 1;
        }
        // Saturating, so `usize::MAX` means everything.
        let n = i32::try_from(n).unwrap_or(i32::MAX);
        let top = Line(
            bottom
                .0
                .saturating_sub(n)
                .saturating_add(1)
                .max(term.topmost_line().0),
        );
        text_between(&term, top, bottom)
            .trim_end_matches('\n')
            .to_owned()
    }

    /// What `block`'s command printed, if those rows are still there.
    pub fn block_output(&self, block: &shell::Block) -> Option<String> {
        let (start, end) = (block.output_row?, block.end_row?);
        let term = self.term.lock();
        let pushed = term.grid().lines_pushed() as i64;
        let line = |row: u64| Line((row as i64 - pushed) as i32);
        let (first, after) = (line(start), line(end));
        if first < term.topmost_line() || after.0 <= first.0 {
            return (after.0 == first.0).then(String::new);
        }
        Some(text_between(&term, first, Line(after.0 - 1)))
    }

    /// The command typed at `block`'s prompt (from where input started to
    /// where its output did), if it's still in the scrollback.
    pub fn block_command(&self, block: &shell::Block) -> Option<String> {
        let text = self.block_input(block)?;
        let text = text.trim();
        (!text.is_empty()).then(|| text.to_owned())
    }

    /// Like [`Self::block_command`], but keeping leading spaces (shells
    /// leave a command typed after a space out of their history).
    pub fn block_input(&self, block: &shell::Block) -> Option<String> {
        let ((row, col), out) = (block.input?, block.output_row?);
        let term = self.term.lock();
        let pushed = term.grid().lines_pushed() as i64;
        let line = |row: u64| Line((row as i64 - pushed) as i32);
        let (first, last) = (line(row), line(out.max(row + 1)) - 1);
        if first < term.topmost_line() || last < first {
            return None;
        }
        let end = Point::new(last, Column(term.columns().saturating_sub(1)));
        let text = term.bounds_to_string(Point::new(first, Column(col)), end);
        let text = text.trim_end();
        (!text.trim_start().is_empty()).then(|| text.to_owned())
    }

    /// What's typed at the prompt so far, when the shell is waiting at one
    /// and the cursor is at the end of the input (trailing spaces kept).
    pub fn prompt_input(&self) -> Option<String> {
        let (row, col) = {
            let shell = self.shell();
            let block = shell.blocks.back().filter(|_| shell.integrated)?;
            if block.output_row.is_some() {
                return None;
            }
            block.input?
        };
        let term = self.term.lock();
        if term.mode().contains(TermMode::ALT_SCREEN) || term.grid().display_offset() != 0 {
            return None;
        }
        let grid = term.grid();
        let pushed = grid.lines_pushed() as i64;
        let start = Point::new(Line((row as i64 - pushed) as i32), Column(col));
        let cursor = grid.cursor.point;
        if cursor < start || start.line < term.topmost_line() {
            return None;
        }
        // Something drawn at the cursor (a shell's own suggestion) wins.
        let cols = term.columns();
        if grid[cursor.line][cursor.column].c != ' ' {
            return None;
        }
        let mut text = String::new();
        let mut at = start;
        while at < cursor {
            let cell = &grid[at.line][at.column];
            if !cell
                .flags
                .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
            {
                text.push(cell.c);
                text.extend(cell.zerowidth().into_iter().flatten());
            }
            at.column += 1;
            if at.column.0 >= cols {
                at = Point::new(at.line + 1, Column(0));
            }
        }
        Some(text)
    }

    /// Working directory of the foreground process.
    pub fn foreground_cwd(&self) -> Option<PathBuf> {
        process_cwd(self.foreground_pid()?)
    }

    /// The PTY's device, e.g. `/dev/ttys003`.
    #[cfg(target_os = "macos")]
    pub fn tty(&self) -> Option<String> {
        let mut name = [0 as libc::c_char; 128];
        // SAFETY: TIOCPTYGNAME writes a NUL-terminated name of at most 128
        // bytes into the buffer.
        if unsafe { libc::ioctl(self.master_fd, libc::TIOCPTYGNAME as _, name.as_mut_ptr()) } != 0 {
            return None;
        }
        // SAFETY: the kernel NUL-terminated it.
        let name = unsafe { std::ffi::CStr::from_ptr(name.as_ptr()) };
        Some(name.to_string_lossy().into_owned())
    }

    /// The PTY's device, e.g. `/dev/pts/3`.
    #[cfg(target_os = "linux")]
    pub fn tty(&self) -> Option<String> {
        let mut name = [0 as libc::c_char; 128];
        // SAFETY: ptsname_r writes a NUL-terminated name of at most the
        // given length into the buffer.
        if unsafe { libc::ptsname_r(self.master_fd, name.as_mut_ptr(), name.len()) } != 0 {
            return None;
        }
        // SAFETY: ptsname_r NUL-terminated it.
        let name = unsafe { std::ffi::CStr::from_ptr(name.as_ptr()) };
        Some(name.to_string_lossy().into_owned())
    }

    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    pub fn tty(&self) -> Option<String> {
        None
    }
}

/// Whole lines `top..=bottom` as text, joining wrapped lines.
fn text_between(term: &Terminal, top: Line, bottom: Line) -> String {
    let end = Point::new(bottom, Column(term.columns().saturating_sub(1)));
    term.bounds_to_string(Point::new(top, Column(0)), end)
}

#[cfg(target_os = "macos")]
fn process_name(pid: i32) -> Option<String> {
    let mut buf = [0u8; 256];
    // SAFETY: the buffer is valid for its full length.
    let n = unsafe { libc::proc_name(pid, buf.as_mut_ptr().cast(), buf.len() as u32) };
    if n > 0 {
        return Some(String::from_utf8_lossy(&buf[..n as usize]).into_owned());
    }
    // proc_name refuses another user's process (sudo runs as root); the
    // short BSD info, which ps reads too, doesn't.
    let mut info: libc::proc_bsdshortinfo = unsafe { std::mem::zeroed() };
    let size = std::mem::size_of::<libc::proc_bsdshortinfo>() as i32;
    // SAFETY: `info` is a properly sized, writable proc_bsdshortinfo.
    let n = unsafe {
        libc::proc_pidinfo(
            pid,
            libc::PROC_PIDT_SHORTBSDINFO,
            0,
            (&raw mut info).cast(),
            size,
        )
    };
    if n != size {
        return None;
    }
    let comm = &info.pbsi_comm;
    let len = comm.iter().position(|&c| c == 0).unwrap_or(comm.len());
    let bytes: Vec<u8> = comm[..len].iter().map(|&c| c as u8).collect();
    (!bytes.is_empty()).then(|| String::from_utf8_lossy(&bytes).into_owned())
}

#[cfg(target_os = "macos")]
fn process_cwd(pid: i32) -> Option<PathBuf> {
    use std::ffi::CStr;
    let mut info: libc::proc_vnodepathinfo = unsafe { std::mem::zeroed() };
    let size = std::mem::size_of::<libc::proc_vnodepathinfo>() as i32;
    // SAFETY: `info` is a properly sized, writable proc_vnodepathinfo.
    let n = unsafe {
        libc::proc_pidinfo(
            pid,
            libc::PROC_PIDVNODEPATHINFO,
            0,
            (&raw mut info).cast(),
            size,
        )
    };
    if n != size {
        return None;
    }
    // SAFETY: the kernel NUL-terminates vip_path.
    let path = unsafe { CStr::from_ptr(info.pvi_cdir.vip_path.as_ptr().cast()) };
    Some(PathBuf::from(path.to_string_lossy().into_owned()))
}

/// A process running in a pane.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProcessInfo {
    pub pid: i32,
    pub name: String,
    pub started: Option<std::time::SystemTime>,
}

#[cfg(target_os = "macos")]
fn process_start(pid: i32) -> Option<std::time::SystemTime> {
    let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
    let size = std::mem::size_of::<libc::proc_bsdinfo>() as i32;
    // SAFETY: `info` is a properly sized, writable proc_bsdinfo.
    let n =
        unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDTBSDINFO, 0, (&raw mut info).cast(), size) };
    (n == size).then(|| {
        std::time::UNIX_EPOCH
            + std::time::Duration::new(info.pbi_start_tvsec, info.pbi_start_tvusec as u32 * 1000)
    })
}

#[cfg(target_os = "macos")]
fn children(pid: i32) -> Vec<i32> {
    let mut buf = [0 as libc::pid_t; 64];
    let size = std::mem::size_of_val(&buf) as i32;
    // SAFETY: the buffer is valid for `size` bytes.
    let n = unsafe { libc::proc_listchildpids(pid, buf.as_mut_ptr().cast(), size) };
    let mut pids: Vec<i32> = buf[..n.clamp(0, 64) as usize]
        .iter()
        .copied()
        .filter(|&p| p > 0)
        .collect();
    pids.sort_unstable();
    pids
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn process_start(_pid: i32) -> Option<std::time::SystemTime> {
    None
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn children(_pid: i32) -> Vec<i32> {
    Vec::new()
}

#[cfg(target_os = "macos")]
fn first_child(pid: i32) -> Option<i32> {
    let mut buf = [0 as libc::pid_t; 16];
    let size = std::mem::size_of_val(&buf) as i32;
    // SAFETY: the buffer is valid for `size` bytes.
    let n = unsafe { libc::proc_listchildpids(pid, buf.as_mut_ptr().cast(), size) };
    (n > 0 && buf[0] > 0).then_some(buf[0])
}

#[cfg(target_os = "linux")]
fn first_child(pid: i32) -> Option<i32> {
    children(pid).first().copied()
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn first_child(_pid: i32) -> Option<i32> {
    None
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn process_name(_pid: i32) -> Option<String> {
    None
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn process_cwd(_pid: i32) -> Option<PathBuf> {
    None
}

impl Drop for Session {
    fn drop(&mut self) {
        self.pty_tx.send(Msg::Shutdown);
    }
}
