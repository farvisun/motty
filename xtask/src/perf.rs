//! `cargo xtask perf`: the same scenarios in Motty and Otty, side by side.
//!
//! Each app runs from a fresh temporary home (`/tmp/mperf-<app>`) with its
//! own config and its own control socket, so nothing touches the user's
//! running Motty or Otty, their settings or their sessions. Shells are
//! `/bin/sh` (the configured `command`), so the user's shell startup files
//! don't weigh on the numbers.
//!
//! Options:
//! - `--motty PATH`: the Motty.app (or `motty-app` binary) to measure;
//!   default `/Applications/Motty.app`. Its CLI is found next to it.
//! - `--only motty|otty`: measure one app.
//! - `--runs N`: launches for the startup median (default 10).
//! - `--growth-mins M`: minutes of the repaint run (default 5, 0 skips it).
//! - `--label TEXT`: goes into the report's file name and title.
//!
//! Writes `docs/perf/<date>-<label>.md` and prints the same table.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail};

use crate::{pause, root, run, swift_tool};

struct App {
    name: &'static str,
    bin: PathBuf,
    cli: PathBuf,
    home: PathBuf,
}

impl App {
    fn motty(path: &Path) -> Result<Self> {
        let (bin, cli) = if path.extension().is_some_and(|e| e == "app") {
            (
                path.join("Contents/MacOS/Motty"),
                path.join("Contents/Resources/bin/motty"),
            )
        } else {
            (path.to_path_buf(), path.with_file_name("motty"))
        };
        Ok(Self {
            name: "Motty",
            bin,
            cli,
            home: PathBuf::from("/tmp/mperf-m"),
        })
    }

    fn otty() -> Self {
        Self {
            name: "Otty",
            bin: "/Applications/Otty.app/Contents/MacOS/Otty".into(),
            cli: "/Applications/Otty.app/Contents/MacOS/otty-cli".into(),
            home: PathBuf::from("/tmp/mperf-o"),
        }
    }

    fn is_motty(&self) -> bool {
        self.name == "Motty"
    }

    fn socket(&self) -> PathBuf {
        let dir = if self.is_motty() {
            "Motty/motty.sock"
        } else {
            "io.appmakes.otty/otty.sock"
        };
        self.home.join("Library/Application Support").join(dir)
    }

    /// Where Motty writes its frame timings (`MOTTY_PERF`).
    fn perf_file(&self) -> PathBuf {
        self.home.join("perf.json")
    }

    /// Starts Motty's timings over.
    fn perf_reset(&self) -> Result<()> {
        std::fs::write(self.perf_file().with_extension("reset"), "")?;
        // Motty notices within a second of its next frame.
        pause(1500);
        Ok(())
    }

    /// Motty's timings since the last reset.
    fn perf_read(&self) -> Option<serde_json::Value> {
        // Written each second while frames are drawn.
        pause(1200);
        serde_json::from_str(&std::fs::read_to_string(self.perf_file()).ok()?).ok()
    }

    fn ready_file(&self) -> PathBuf {
        self.home.join("ready")
    }

    /// A clean home: config, and Motty's welcome guide marked as seen.
    fn reset_home(&self) -> Result<()> {
        let _ = std::fs::remove_dir_all(&self.home);
        let support = self.home.join("Library/Application Support");
        let config_dir = self.home.join(if self.is_motty() {
            ".config/motty"
        } else {
            ".config/otty"
        });
        std::fs::create_dir_all(&config_dir)?;
        std::fs::create_dir_all(support.join("Motty"))?;
        std::fs::write(support.join("Motty/onboarding.json"), "{\"version\":1}\n")?;
        // Every shell notes when it started, then waits as a plain sh.
        let start = self.home.join("start.sh");
        std::fs::write(
            &start,
            format!(
                "#!/bin/sh\ndate +%s.%N >> {}\nexec /bin/sh\n",
                self.ready_file().display()
            ),
        )?;
        std::fs::set_permissions(&start, std::os::unix::fs::PermissionsExt::from_mode(0o755))?;
        let mut config = format!(
            "on-launch = new_window\ncommand = \"{}\"\nscrollback-lines = 10000\n",
            start.display()
        );
        if self.is_motty() {
            config.push_str("check-for-updates = false\nquick-terminal-key = \"\"\nconfirm-close-window = never\nipc-allow-send-keys = true\n");
        } else {
            config.push_str("auto-update = false\nconfirm-close-window = never\n");
        }
        std::fs::write(config_dir.join("config.toml"), config)?;
        Ok(())
    }

    /// Runs the app's CLI against the test socket, retrying a busy socket.
    fn cli(&self, args: &[&str]) -> Result<String> {
        let mut last = None;
        for _ in 0..10 {
            match self.cli_once(args) {
                Ok(out) => return Ok(out),
                Err(e) => last = Some(e),
            }
            pause(300);
        }
        Err(last.unwrap())
    }

    fn cli_once(&self, args: &[&str]) -> Result<String> {
        run(Command::new(&self.cli)
            .arg("--socket")
            .arg(self.socket())
            .args(["--timeout", "60000"])
            .args(args)
            .env("HOME", &self.home)
            .env_remove("MOTTY_SOCKET")
            .env_remove("MOTTY_PANE_ID")
            .env_remove("OTTY_SOCKET")
            .env_remove("OTTY_PANE_ID"))
    }
}

/// A running app under test, killed on drop.
struct Running {
    child: Child,
    started: SystemTime,
    clock: Instant,
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Running {
    fn pid(&self) -> u32 {
        self.child.id()
    }
}

fn launch(app: &App) -> Result<Running> {
    let log = std::fs::File::create(app.home.join("app.log"))?;
    let started = SystemTime::now();
    let clock = Instant::now();
    let child = Command::new(&app.bin)
        .env("HOME", &app.home)
        .env("MOTTY_PERF", app.perf_file())
        .env_remove("MOTTY_SOCKET")
        .env_remove("MOTTY_PANE_ID")
        .env_remove("OTTY_SOCKET")
        .env_remove("OTTY_PANE_ID")
        .stdout(Stdio::from(log.try_clone()?))
        .stderr(Stdio::from(log))
        .spawn()
        .with_context(|| format!("starting {}", app.bin.display()))?;
    Ok(Running {
        child,
        started,
        clock,
    })
}

/// Milliseconds from launch until the first window is on screen.
fn wait_window(r: &mut Running) -> Result<f64> {
    let tool = swift_tool("winpid")?;
    let pid = r.pid().to_string();
    while r.clock.elapsed() < Duration::from_secs(30) {
        if let Ok(Some(status)) = r.child.try_wait() {
            bail!("the app exited ({status}) before showing a window");
        }
        if Command::new(&tool)
            .arg(&pid)
            .stdout(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
        {
            return Ok(r.clock.elapsed().as_secs_f64() * 1e3);
        }
        pause(5);
    }
    bail!("no window after 30 s")
}

/// Shells started so far, from the ready file.
fn shells(app: &App) -> Vec<f64> {
    std::fs::read_to_string(app.ready_file())
        .unwrap_or_default()
        .lines()
        .filter_map(|l| l.trim().parse().ok())
        .collect()
}

/// Milliseconds from launch until `n` shells have started.
fn wait_shells(app: &App, r: &Running, n: usize) -> Result<f64> {
    while r.clock.elapsed() < Duration::from_secs(60) {
        let started = shells(app);
        if started.len() >= n {
            let launch = r.started.duration_since(UNIX_EPOCH)?.as_secs_f64();
            return Ok((started[n - 1] - launch) * 1e3);
        }
        pause(5);
    }
    bail!("{n} shells didn't start within 60 s")
}

/// Physical footprint in MB, as Activity Monitor's Memory column shows it.
fn footprint_mb(pid: u32) -> Result<f64> {
    let out = run(Command::new("footprint").arg(pid.to_string()))?;
    let line = out
        .lines()
        .find(|l| l.contains("Footprint:"))
        .context("no footprint line")?;
    let value = line.split("Footprint:").nth(1).context("footprint")?.trim();
    let mut parts = value.split_whitespace();
    let n: f64 = parts.next().context("footprint value")?.parse()?;
    Ok(match parts.next() {
        Some("KB") => n / 1024.,
        Some("GB") => n * 1024.,
        Some("B") => n / 1024. / 1024.,
        _ => n,
    })
}

/// CPU seconds the process has used.
fn cpu_secs(pid: u32) -> Result<f64> {
    let out = run(Command::new("ps").args(["-o", "cputime=", "-p", &pid.to_string()]))?;
    // [[dd-]hh:]mm:ss.cc
    let mut secs = 0.;
    for part in out.trim().split(':') {
        secs = secs * 60. + part.parse::<f64>().context("cputime")?;
    }
    Ok(secs)
}

/// Average CPU % over `secs`.
fn cpu_percent(pid: u32, secs: u64) -> Result<f64> {
    let before = cpu_secs(pid)?;
    let clock = Instant::now();
    pause(secs * 1000);
    let used = cpu_secs(pid)? - before;
    Ok(used / clock.elapsed().as_secs_f64() * 100.)
}

/// (p50, p99) of one of Motty's series, in ms.
fn series(json: &Option<serde_json::Value>, name: &str) -> Option<(f64, f64)> {
    let s = json.as_ref()?.get(name)?;
    if s.get("n")?.as_u64()? == 0 {
        return None;
    }
    let ms = |k: &str| {
        s.get(k)
            .and_then(serde_json::Value::as_f64)
            .map(|us| us / 1000.)
    };
    Some((ms("p50")?, ms("p99")?))
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    if v.is_empty() {
        return f64::NAN;
    }
    v[v.len() / 2]
}

/// A screen redrawn in place ten times a second, as Claude Code does.
const REPAINT: &str = r#"python3 -c '
import sys, time, itertools
spin = itertools.cycle("|/-\\")
n = 0
while True:
    n += 1
    out = ["\x1b[H"]
    for row in range(40):
        out.append("\x1b[2K%s row %3d frame %8d  lorem ipsum dolor sit amet consectetur\r\n" % (next(spin), row, n))
    sys.stdout.write("".join(out)); sys.stdout.flush()
    time.sleep(0.1)
'"#;

/// Ten thousand lines of 80-odd columns.
const LINES: &str = "seq -f 'line %g lorem ipsum dolor sit amet, consectetur adipiscing elit, sed do eiusmod tempor' 1 10000; exec sleep 3600";

#[derive(Default)]
struct Results {
    window_ms: Vec<f64>,
    shell_ms: Vec<f64>,
    mem_one: f64,
    cpu_one: f64,
    mem_ten: f64,
    tab_ms: Vec<f64>,
    cpu_ten: f64,
    cpu_spinner: f64,
    mem_lines: f64,
    cpu_repaint: f64,
    /// Motty only: (p50, p99) in ms.
    typing: Option<(f64, f64)>,
    scroll_frame: Option<(f64, f64)>,
    repaint_frame: Option<(f64, f64)>,
    growth: Vec<(f64, f64)>,
}

fn measure(app: &App, runs: usize, growth_mins: u64) -> Result<Results> {
    let mut r = Results::default();
    eprintln!("{}: startup ×{runs}", app.name);
    for i in 0..runs {
        app.reset_home()?;
        let mut running = launch(app)?;
        let window = wait_window(&mut running)?;
        let shell = wait_shells(app, &running, 1)?;
        eprintln!(
            "  run {}: window {window:.0} ms, shell {shell:.0} ms",
            i + 1
        );
        r.window_ms.push(window);
        r.shell_ms.push(shell);
        drop(running);
        pause(500);
    }

    eprintln!("{}: steady state", app.name);
    app.reset_home()?;
    let running = launch(app)?;
    wait_shells(app, &running, 1)?;
    let pid = running.pid();
    for _ in 0..40 {
        if app.socket().exists() {
            break;
        }
        pause(250);
    }
    pause(5000);
    r.mem_one = footprint_mb(pid)?;
    r.cpu_one = cpu_percent(pid, 20)?;

    if app.is_motty() {
        // Keystrokes into a plain sh: the tty echoes each one.
        app.perf_reset()?;
        for c in "the quick brown fox jumps over the lazy dog 0123456789".chars() {
            app.cli(&["pane", "send-text", &c.to_string()])?;
            pause(60);
        }
        r.typing = series(&app.perf_read(), "input_us");
        app.cli(&["pane", "send-text", "\\x15"])?;
    }

    for _ in 1..10 {
        let clock = Instant::now();
        app.cli(&["tab", "new"])?;
        r.tab_ms.push(clock.elapsed().as_secs_f64() * 1e3);
    }
    wait_shells(app, &running, 10)?;
    pause(5000);
    r.mem_ten = footprint_mb(pid)?;
    r.cpu_ten = cpu_percent(pid, 20)?;

    // A tab marked running, as an agent at work shows it.
    app.cli(&["tab", "badge", "--tab", "1", "--kind", "running"])?;
    pause(2000);
    r.cpu_spinner = cpu_percent(pid, 20)?;
    app.cli(&["tab", "badge", "--tab", "1", "--clear"])?;

    for _ in 0..10 {
        app.cli(&["tab", "new", "--command", LINES])?;
    }
    pause(8000);
    r.mem_lines = footprint_mb(pid)?;

    if app.is_motty() {
        // Paging up through the last tab's 10k lines.
        app.perf_reset()?;
        for _ in 0..60 {
            app.cli(&["pane", "action", "scroll_page_up"])?;
            pause(30);
        }
        r.scroll_frame = series(&app.perf_read(), "prepaint_us");
        app.cli(&["pane", "action", "scroll_to_bottom"])?;
    }

    if growth_mins > 0 {
        eprintln!("{}: repaint run, {growth_mins} min", app.name);
        app.cli(&["tab", "new", "--command", REPAINT])?;
        pause(3000);
        if app.is_motty() {
            app.perf_reset()?;
        }
        r.cpu_repaint = cpu_percent(pid, 20)?;
        if app.is_motty() {
            r.repaint_frame = series(&app.perf_read(), "prepaint_us");
        }
        let clock = Instant::now();
        while clock.elapsed() < Duration::from_secs(growth_mins * 60) {
            r.growth
                .push((clock.elapsed().as_secs_f64() / 60., footprint_mb(pid)?));
            pause(30_000);
        }
        r.growth
            .push((clock.elapsed().as_secs_f64() / 60., footprint_mb(pid)?));
    }
    drop(running);
    let _ = std::fs::remove_dir_all(&app.home);
    Ok(r)
}

fn cell(v: f64, unit: &str) -> String {
    if v.is_nan() || v == 0. && unit != "%" {
        "—".into()
    } else if unit == "%" {
        format!("{v:.1} %")
    } else {
        format!("{v:.0} {unit}")
    }
}

fn pair(v: Option<(f64, f64)>) -> String {
    v.map_or("—".into(), |(a, b)| format!("{a:.2} / {b:.2} ms"))
}

fn report(label: &str, apps: &[(&App, Results)], runs: usize) -> String {
    let mut out = String::new();
    let date = run(Command::new("date").arg("+%Y-%m-%d %H:%M")).unwrap_or_default();
    let _ = writeln!(out, "# Performance: {label}\n");
    let _ = writeln!(
        out,
        "Measured {date} with `cargo xtask perf`. Each app runs from a fresh home with `/bin/sh` shells; startup is the median of {runs} launches. Memory is the physical footprint; CPU is averaged over 20 s.\n"
    );
    for (app, _) in apps {
        let _ = writeln!(out, "- {}: `{}`", app.name, app.bin.display());
    }
    let _ = writeln!(out);
    let names: Vec<&str> = apps.iter().map(|(a, _)| a.name).collect();
    let _ = writeln!(out, "| Scenario | {} |", names.join(" | "));
    let _ = writeln!(out, "|---|{}", "---|".repeat(apps.len()));
    type Row<'a> = (&'a str, Box<dyn Fn(&Results) -> String>);
    let rows: Vec<Row> = vec![
        (
            "Launch → window (median)",
            Box::new(|r| cell(median(r.window_ms.clone()), "ms")),
        ),
        (
            "Launch → window (best)",
            Box::new(|r| cell(r.window_ms.iter().copied().fold(f64::NAN, f64::min), "ms")),
        ),
        (
            "Launch → shell running (median)",
            Box::new(|r| cell(median(r.shell_ms.clone()), "ms")),
        ),
        (
            "New tab, CLI round trip (median)",
            Box::new(|r| cell(median(r.tab_ms.clone()), "ms")),
        ),
        ("Memory, 1 window", Box::new(|r| cell(r.mem_one, "MB"))),
        ("Memory, 10 idle tabs", Box::new(|r| cell(r.mem_ten, "MB"))),
        (
            "Memory, + 10 tabs × 10k lines",
            Box::new(|r| cell(r.mem_lines, "MB")),
        ),
        ("CPU idle, 1 tab", Box::new(|r| cell(r.cpu_one, "%"))),
        ("CPU idle, 10 tabs", Box::new(|r| cell(r.cpu_ten, "%"))),
        (
            "CPU, 10 tabs, one marked running (spinner)",
            Box::new(|r| cell(r.cpu_spinner, "%")),
        ),
        (
            "CPU, 40-row repaint at 10 Hz",
            Box::new(|r| cell(r.cpu_repaint, "%")),
        ),
        (
            "Keystroke → echo painted, p50 / p99 (Motty only)",
            Box::new(|r| pair(r.typing)),
        ),
        (
            "Frame build while paging up, p50 / p99 (Motty only)",
            Box::new(|r| pair(r.scroll_frame)),
        ),
        (
            "Frame build during repaint, p50 / p99 (Motty only)",
            Box::new(|r| pair(r.repaint_frame)),
        ),
        (
            "Memory, repaint run start",
            Box::new(|r| r.growth.first().map_or("—".into(), |g| cell(g.1, "MB"))),
        ),
        (
            "Memory, repaint run end",
            Box::new(|r| {
                r.growth
                    .last()
                    .map_or("—".into(), |g| format!("{:.0} MB at {:.0} min", g.1, g.0))
            }),
        ),
    ];
    for (name, f) in rows {
        let cells: Vec<String> = apps.iter().map(|(_, r)| f(r)).collect();
        let _ = writeln!(out, "| {name} | {} |", cells.join(" | "));
    }
    out
}

pub fn perf(args: &[String]) -> Result<()> {
    let flag = |name: &str| {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1))
            .cloned()
    };
    let motty_path =
        PathBuf::from(flag("--motty").unwrap_or_else(|| "/Applications/Motty.app".into()));
    let runs: usize = flag("--runs").map_or(Ok(10), |s| s.parse())?;
    let growth: u64 = flag("--growth-mins").map_or(Ok(5), |s| s.parse())?;
    let label = flag("--label").unwrap_or_else(|| "baseline".into());
    let only = flag("--only");

    let motty = App::motty(&motty_path)?;
    let otty = App::otty();
    let mut apps: Vec<&App> = Vec::new();
    if only.as_deref() != Some("otty") {
        apps.push(&motty);
    }
    if only.as_deref() != Some("motty") {
        apps.push(&otty);
    }
    let mut results = Vec::new();
    for app in apps {
        for path in [&app.bin, &app.cli] {
            if !path.exists() {
                bail!("{} isn't there", path.display());
            }
        }
        results.push((app, measure(app, runs, growth)?));
    }
    let text = report(&label, &results, runs);
    print!("{text}");
    let date = run(Command::new("date").arg("+%Y-%m-%d"))?;
    let dir = root().join("docs/perf");
    std::fs::create_dir_all(&dir)?;
    let slug: String = label
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    let file = dir.join(format!("{date}-{slug}.md"));
    std::fs::write(&file, text)?;
    eprintln!("wrote {}", file.display());
    Ok(())
}
