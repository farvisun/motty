//! Updates from GitHub releases: a daily check (`check-for-updates`) and
//! Motty › Check for Updates…. Installing downloads this system's [`ASSET`]
//! (Motty.dmg, or the AppImage), checks its SHA-256 and its Ed25519 signature
//! (made in the release workflow with the key whose public half is
//! [`PUBLIC_KEY`]), swaps the app in place and restarts; the running copy
//! keeps working until then. A Motty from a `.deb` only says there's a new
//! one: the package manager's files aren't ours to replace.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use ed25519_dalek::{Signature, VerifyingKey};
use gpui::{App, AsyncApp, PromptLevel, WindowHandle};
use sha2::{Digest, Sha256};

use crate::workspace::Workspace;

const LATEST: &str = "https://api.github.com/repos/farvisun/motty/releases/latest";
const ASSET: &str = if cfg!(target_os = "macos") {
    "Motty.dmg"
} else if cfg!(target_arch = "aarch64") {
    "Motty-aarch64.AppImage"
} else {
    "Motty-x86_64.AppImage"
};
const SUMS: &str = "SHA256SUMS.txt";
/// Sparkle-format EdDSA key (`generate_keys --account motty`, login Keychain);
/// the private half is the MOTTY_ED_PRIVATE_KEY secret of the release workflow.
const PUBLIC_KEY: &str = "GNDDdFMCrQGu2suZq/EiE7BKhgbtl34DbuDejoF+22k=";
const FIRST_CHECK: Duration = Duration::from_secs(30);
const INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);

#[derive(Debug, Clone, PartialEq)]
struct Release {
    version: String,
    notes: String,
    page: String,
    /// Where [`ASSET`] is.
    download: String,
    /// From the asset's digest, or SHA256SUMS.txt.
    sha256: Option<String>,
    /// The asset's `.sig`: its base64 Ed25519 signature.
    signature: Option<String>,
}

/// How this Motty was installed.
#[derive(Clone, Debug, PartialEq)]
enum Installed {
    /// An app bundle or an AppImage, which can be replaced.
    App(PathBuf),
    /// By the system's package manager.
    Package,
    /// It wasn't: a cargo build.
    No,
}

fn installed() -> Installed {
    if let Some(app) = app_bundle().or_else(|| crate::platform::appimage().map(Path::to_path_buf)) {
        return Installed::App(app);
    }
    let packaged = std::env::current_exe().is_ok_and(|exe| exe == Path::new("/usr/bin/motty-app"));
    if packaged {
        Installed::Package
    } else {
        Installed::No
    }
}

/// The daily check. Only an installed Motty checks; `cargo run` doesn't.
pub fn start(cx: &mut App) {
    if installed() == Installed::No {
        return;
    }
    cx.spawn(async move |cx| {
        cx.background_executor().timer(FIRST_CHECK).await;
        // Asked about once per run; a new version asks again.
        let mut offered = String::new();
        loop {
            if crate::load_config().check_for_updates
                && let Ok(Some(release)) = fetch(cx).await
                && release.version != offered
            {
                offered = release.version.clone();
                offer(release, cx).await;
            }
            cx.background_executor().timer(INTERVAL).await;
        }
    })
    .detach();
}

/// Motty › Check for Updates…: says so when there's nothing new.
pub fn check_now(cx: &mut App) {
    cx.spawn(async move |cx| match fetch(cx).await {
        Ok(Some(release)) => offer(release, cx).await,
        Ok(None) => {
            let detail = format!("Motty {} is the newest version.", env!("CARGO_PKG_VERSION"));
            let _ = ask(cx, PromptLevel::Info, "You're up to date", &detail, &["OK"]).await;
        }
        Err(e) => {
            let _ = ask(
                cx,
                PromptLevel::Warning,
                "Couldn't check for updates",
                &e,
                &["OK"],
            )
            .await;
        }
    })
    .detach();
}

async fn fetch(cx: &mut AsyncApp) -> Result<Option<Release>, String> {
    cx.background_executor()
        .spawn(async move {
            let json = fetch_text(LATEST)?;
            // Before looking for the download: an older release may have
            // none for this system.
            let latest = parse_version(&json)?;
            if !newer(&latest, env!("CARGO_PKG_VERSION")) {
                return Ok(None);
            }
            parse_release(&json).map(Some)
        })
        .await
}

async fn offer(release: Release, cx: &mut AsyncApp) {
    let installed = installed();
    let app = match &installed {
        Installed::App(app) => Some(app.clone()),
        _ => None,
    };
    let detail = format!(
        "You have {}.{}\n\n{}",
        env!("CARGO_PKG_VERSION"),
        match installed {
            Installed::App(_) => "",
            Installed::Package => " Download the new .deb and install it over this one.",
            Installed::No => " This Motty isn't an installed one, so it can't update itself.",
        },
        excerpt(&release.notes, 900)
    );
    let title = format!("Motty {} is available", release.version);
    let buttons: &[&str] = match installed {
        Installed::App(_) => &["Install and Restart", "Release Notes", "Later"],
        Installed::Package => &["Open Download Page", "Later"],
        Installed::No => &["Release Notes", "Later"],
    };
    let Some(answer) = ask(cx, PromptLevel::Info, &title, &detail, buttons).await else {
        return;
    };
    match (buttons[answer], app) {
        ("Install and Restart", Some(app)) => install(release, app, cx).await,
        ("Release Notes" | "Open Download Page", _) => {
            cx.update(|cx| cx.open_url(&release.page));
        }
        _ => {}
    }
}

async fn install(release: Release, app: PathBuf, cx: &mut AsyncApp) {
    let target = app.clone();
    let done = cx
        .background_executor()
        .spawn(async move { replace(&release, &target, PUBLIC_KEY) })
        .await;
    if let Err(e) = done {
        tracing::error!("update failed: {e}");
        let _ = ask(
            cx,
            PromptLevel::Critical,
            "Motty couldn't update",
            &e,
            &["OK"],
        )
        .await;
        return;
    }
    relaunch_after_exit(&app);
    cx.update(|cx| cx.quit());
}

/// Downloads the release's app to `to` and makes sure it's Motty's.
/// Blocking; runs off the main thread.
fn download(release: &Release, to: &Path, key: &str) -> Result<(), String> {
    let expected = release.sha256.as_deref().ok_or_else(|| {
        format!("The release lists no SHA-256 for {ASSET}, so the download can't be checked.")
    })?;
    fetch_file(&release.download, to)?;
    let actual = sha256_file(to)?;
    if !actual.eq_ignore_ascii_case(expected) {
        return Err(format!(
            "The download doesn't match the release's SHA-256 ({actual}).",
        ));
    }
    let signature = release.signature.as_deref().ok_or_else(|| {
        format!("The release has no signature for {ASSET}, so it can't be trusted.")
    })?;
    let signature = fetch_text(signature)?;
    let bytes = std::fs::read(to).map_err(|e| e.to_string())?;
    verify(&bytes, &signature, key)
}

/// Downloads, verifies and swaps the AppImage. The new file takes the old
/// one's name in one step; the running copy keeps the old file open.
#[cfg(not(target_os = "macos"))]
fn replace(release: &Release, image: &Path, key: &str) -> Result<(), String> {
    let new = image.with_extension(format!("update-{}", std::process::id()));
    let result = download(release, &new, key).and_then(|()| {
        make_executable(&new)
            .and_then(|()| std::fs::rename(&new, image))
            .map_err(|e| format!("Couldn't replace {}: {e}", image.display()))
    });
    if result.is_err() {
        let _ = std::fs::remove_file(&new);
    }
    result
}

#[cfg(not(target_os = "macos"))]
fn make_executable(file: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::set_permissions(file, std::fs::Permissions::from_mode(0o755))
}

/// Downloads, verifies and swaps the bundle.
#[cfg(target_os = "macos")]
fn replace(release: &Release, bundle: &Path, key: &str) -> Result<(), String> {
    let tmp = std::env::temp_dir().join(format!("motty-update-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
    let result = (|| {
        let dmg = tmp.join(ASSET);
        download(release, &dmg, key)?;
        let mount = tmp.join("mnt");
        run(
            "hdiutil",
            &[
                "attach",
                "-nobrowse",
                "-readonly",
                "-noautoopen",
                "-mountpoint",
                path_str(&mount)?,
                path_str(&dmg)?,
            ],
        )?;
        let staged = bundle.with_extension("app.new");
        let _ = std::fs::remove_dir_all(&staged);
        let copied = run(
            "ditto",
            &[path_str(&mount.join("Motty.app"))?, path_str(&staged)?],
        );
        let _ = run("hdiutil", &["detach", "-quiet", path_str(&mount)?]);
        copied?;
        let _ = run(
            "xattr",
            &["-dr", "com.apple.quarantine", path_str(&staged)?],
        );
        if let Err(e) = run(
            "codesign",
            &["--verify", "--deep", "--strict", path_str(&staged)?],
        ) {
            let _ = std::fs::remove_dir_all(&staged);
            return Err(format!("The new app's signature doesn't verify: {e}"));
        }
        swap(bundle, &staged)
    })();
    let _ = std::fs::remove_dir_all(&tmp);
    result
}

/// Moves the new bundle into place, putting the old one back if that fails.
#[cfg(target_os = "macos")]
fn swap(bundle: &Path, staged: &Path) -> Result<(), String> {
    let old = bundle.with_extension("app.old");
    let _ = std::fs::remove_dir_all(&old);
    std::fs::rename(bundle, &old)
        .map_err(|e| format!("Couldn't move {}: {e}", bundle.display()))?;
    if let Err(e) = std::fs::rename(staged, bundle) {
        let _ = std::fs::rename(&old, bundle);
        return Err(format!("Couldn't put the new app in place: {e}"));
    }
    let _ = std::fs::remove_dir_all(&old);
    Ok(())
}

/// Opens the app again once this process is gone (gives up after ten
/// minutes, in case quitting was cancelled).
fn relaunch_after_exit(app: &Path) {
    let open = if cfg!(target_os = "macos") {
        "open \"$1\""
    } else {
        "exec \"$1\""
    };
    let script = format!(
        "i=0; while kill -0 \"$0\" 2>/dev/null && [ $i -lt 3000 ]; do sleep 0.2; i=$((i+1)); done; \
         kill -0 \"$0\" 2>/dev/null || {open}"
    );
    let _ = Command::new("/bin/sh")
        .args(["-c", &script, &std::process::id().to_string()])
        .arg(app)
        .spawn();
}

/// A prompt on the frontmost Motty window; `None` without one or when dismissed.
async fn ask(
    cx: &mut AsyncApp,
    level: PromptLevel,
    title: &str,
    detail: &str,
    buttons: &[&str],
) -> Option<usize> {
    let answer = cx.update(|cx| {
        let window: WindowHandle<Workspace> = cx
            .window_stack()
            .into_iter()
            .flatten()
            .chain(cx.windows())
            .find_map(|w| w.downcast::<Workspace>())?;
        window
            .update(cx, |_, window, cx| {
                window.prompt(level, title, Some(detail), buttons, cx)
            })
            .ok()
    })?;
    answer.await.ok()
}

/// `/Applications/Motty.app` when running from an app bundle.
fn app_bundle() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?.canonicalize().ok()?;
    exe.ancestors()
        .find(|p| p.extension().is_some_and(|e| e == "app"))
        .map(Path::to_path_buf)
}

fn parse_json(json: &str) -> Result<serde_json::Value, String> {
    serde_json::from_str(json).map_err(|e| format!("Unexpected reply from GitHub: {e}"))
}

fn version_of(release: &serde_json::Value) -> Result<String, String> {
    let tag = release["tag_name"].as_str();
    let tag = tag.ok_or("GitHub's reply has no release tag.")?;
    Ok(tag.trim_start_matches('v').to_owned())
}

fn parse_version(json: &str) -> Result<String, String> {
    version_of(&parse_json(json)?)
}

fn parse_release(json: &str) -> Result<Release, String> {
    let v = parse_json(json)?;
    let version = version_of(&v)?;
    let assets = v["assets"].as_array().cloned().unwrap_or_default();
    let asset = |name: &str| assets.iter().find(|a| a["name"].as_str() == Some(name));
    let app = asset(ASSET).ok_or_else(|| format!("Motty {version} has no {ASSET}."))?;
    let mut sha256 = app["digest"]
        .as_str()
        .and_then(|d| d.strip_prefix("sha256:"))
        .map(str::to_owned);
    if sha256.is_none()
        && let Some(url) = asset(SUMS).and_then(|a| a["browser_download_url"].as_str())
        && let Ok(sums) = fetch_text(url)
    {
        sha256 = sum_for(&sums, ASSET);
    }
    Ok(Release {
        version,
        notes: v["body"].as_str().unwrap_or_default().to_owned(),
        page: v["html_url"]
            .as_str()
            .unwrap_or("https://github.com/farvisun/motty/releases/latest")
            .to_owned(),
        download: app["browser_download_url"]
            .as_str()
            .ok_or_else(|| format!("{ASSET} has no download link."))?
            .to_owned(),
        sha256,
        signature: asset(&format!("{ASSET}.sig"))
            .and_then(|a| a["browser_download_url"].as_str())
            .map(str::to_owned),
    })
}

/// Checks a Sparkle-style signature: base64 Ed25519 over the whole file.
fn verify(data: &[u8], signature: &str, public_key: &str) -> Result<(), String> {
    let bad = "The download's signature doesn't match Motty's release key.";
    let key: [u8; 32] = BASE64
        .decode(public_key)
        .ok()
        .and_then(|k| k.try_into().ok())
        .ok_or("Motty's release key is malformed.")?;
    let sig: [u8; 64] = BASE64
        .decode(signature.trim())
        .ok()
        .and_then(|s| s.try_into().ok())
        .ok_or(bad)?;
    VerifyingKey::from_bytes(&key)
        .map_err(|_| "Motty's release key is malformed.")?
        .verify_strict(data, &Signature::from_bytes(&sig))
        .map_err(|_| bad.to_owned())
}

/// The hash for `name` in `shasum -a 256` output.
fn sum_for(sums: &str, name: &str) -> Option<String> {
    sums.lines().find_map(|l| {
        let (hash, file) = l.split_once(char::is_whitespace)?;
        let file = file.trim_start().trim_start_matches('*');
        (file.rsplit('/').next() == Some(name)).then(|| hash.to_owned())
    })
}

/// `a` is a later version than `b` (dotted numbers, pre-release ignored).
fn newer(a: &str, b: &str) -> bool {
    let parts = |s: &str| -> Vec<u64> {
        s.split(['-', '+'])
            .next()
            .unwrap_or_default()
            .split('.')
            .map(|p| p.parse().unwrap_or(0))
            .collect()
    };
    let (a, b) = (parts(a), parts(b));
    for i in 0..a.len().max(b.len()) {
        let (x, y) = (
            a.get(i).copied().unwrap_or(0),
            b.get(i).copied().unwrap_or(0),
        );
        if x != y {
            return x > y;
        }
    }
    false
}

/// The start of the release notes, cut at a line break.
fn excerpt(notes: &str, max: usize) -> String {
    let notes = notes.trim();
    if notes.len() <= max {
        return notes.to_owned();
    }
    let mut end = max;
    while !notes.is_char_boundary(end) {
        end -= 1;
    }
    let cut = notes[..end].rfind('\n').unwrap_or(end);
    format!("{}\n…", notes[..cut].trim_end())
}

const AGENT: &str = concat!("Motty/", env!("CARGO_PKG_VERSION"));

fn fetch_text(url: &str) -> Result<String, String> {
    fetch_url(url, None)
}

fn fetch_file(url: &str, to: &Path) -> Result<(), String> {
    fetch_url(url, Some(to)).map(drop)
}

/// Downloads `url` with curl, else wget (Ubuntu's desktop comes with that
/// one only); returns the text when it isn't for a file.
fn fetch_url(url: &str, to: Option<&Path>) -> Result<String, String> {
    // GUI apps don't see the shell's proxy variables; use the system proxy.
    let proxy =
        if std::env::var_os("https_proxy").is_none() && std::env::var_os("HTTPS_PROXY").is_none() {
            system_proxy()
        } else {
            None
        };
    let time = if to.is_some() { "900" } else { "60" };
    let file = to.map(path_str).transpose()?;
    let mut curl = Command::new(if cfg!(target_os = "macos") {
        "/usr/bin/curl"
    } else {
        "curl"
    });
    curl.args(["-fsSL", "--connect-timeout", "15", "--max-time", time]);
    curl.args(["-A", AGENT]);
    if let Some(proxy) = &proxy {
        curl.args(["--proxy", proxy]);
    }
    if let Some(file) = file {
        curl.args(["-o", file]);
    }
    let out = match curl.arg(url).output() {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let mut wget = Command::new("wget");
            wget.args(["-nv", "--timeout", "15", "--tries", "2", "-U", AGENT]);
            // It takes no SOCKS proxy.
            if let Some(proxy) = proxy.filter(|p| p.starts_with("http")) {
                wget.env("https_proxy", proxy);
            }
            wget.args(["-O", file.unwrap_or("-"), url]).output()
        }
        out => out,
    }
    .map_err(|e| e.to_string())?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_owned();
        return Err(if err.is_empty() {
            "The download failed.".into()
        } else {
            err
        });
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// The HTTPS (or SOCKS) proxy from GNOME's settings.
#[cfg(not(target_os = "macos"))]
fn system_proxy() -> Option<String> {
    let get = |schema: &str, key: &str| {
        let out = Command::new("gsettings")
            .args(["get", schema, key])
            .output()
            .ok()?;
        let text = String::from_utf8_lossy(&out.stdout);
        let value = text.trim().trim_matches('\'').to_owned();
        (!value.is_empty() && value != "0").then_some(value)
    };
    if get("org.gnome.system.proxy", "mode")? != "manual" {
        return None;
    }
    let of = |kind: &str, scheme: &str| {
        let schema = format!("org.gnome.system.proxy.{kind}");
        Some(format!(
            "{scheme}://{}:{}",
            get(&schema, "host")?,
            get(&schema, "port")?
        ))
    };
    of("https", "http").or_else(|| of("socks", "socks5h"))
}

/// The HTTPS (or SOCKS) proxy from System Settings, as a curl `--proxy` value.
#[cfg(target_os = "macos")]
fn system_proxy() -> Option<String> {
    let out = Command::new("/usr/sbin/scutil")
        .arg("--proxy")
        .output()
        .ok()?;
    parse_scutil_proxy(&String::from_utf8_lossy(&out.stdout))
}

#[cfg(any(target_os = "macos", test))]
fn parse_scutil_proxy(text: &str) -> Option<String> {
    let get = |key: &str| {
        text.lines().find_map(|l| {
            let (k, v) = l.split_once(" : ")?;
            (k.trim() == key).then(|| v.trim().to_owned())
        })
    };
    if get("HTTPSEnable").as_deref() == Some("1") {
        return Some(format!(
            "http://{}:{}",
            get("HTTPSProxy")?,
            get("HTTPSPort")?
        ));
    }
    if get("SOCKSEnable").as_deref() == Some("1") {
        return Some(format!(
            "socks5h://{}:{}",
            get("SOCKSProxy")?,
            get("SOCKSPort")?
        ));
    }
    None
}

#[cfg(target_os = "macos")]
fn run(program: &str, args: &[&str]) -> Result<(), String> {
    let out = Command::new(program)
        .args(args)
        .output()
        .map_err(|e| format!("{program}: {e}"))?;
    if out.status.success() {
        return Ok(());
    }
    Err(format!(
        "{program} failed: {}",
        String::from_utf8_lossy(&out.stderr).trim()
    ))
}

fn sha256_file(path: &Path) -> Result<String, String> {
    let mut file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0; 1 << 16];
    loop {
        let n = std::io::Read::read(&mut file, &mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

fn path_str(p: &Path) -> Result<&str, String> {
    p.to_str()
        .ok_or_else(|| format!("Path isn't UTF-8: {}", p.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_versions() {
        assert!(newer("0.3.0", "0.2.0"));
        assert!(newer("0.10.0", "0.9.9"));
        assert!(newer("1.0", "0.9.9"));
        assert!(!newer("0.2.0", "0.2.0"));
        assert!(!newer("0.2.0-beta", "0.2.0"));
        assert!(!newer("0.1.9", "0.2.0"));
    }

    #[test]
    fn reads_a_release() {
        let json = r#"{"tag_name":"v0.3.0","body":"notes","html_url":"https://x/r","assets":[
            {"name":"Motty.dmg","browser_download_url":"https://x/Motty.dmg","digest":"sha256:mac"},
            {"name":"Motty.dmg.sig","browser_download_url":"https://x/mac.sig"},
            {"name":"Motty-x86_64.AppImage","browser_download_url":"https://x/pc","digest":"sha256:pc"},
            {"name":"Motty-x86_64.AppImage.sig","browser_download_url":"https://x/pc.sig"},
            {"name":"Motty-aarch64.AppImage","browser_download_url":"https://x/arm","digest":"sha256:arm"},
            {"name":"Motty-aarch64.AppImage.sig","browser_download_url":"https://x/arm.sig"}]}"#;
        let (download, sha, sig) = if cfg!(target_os = "macos") {
            ("https://x/Motty.dmg", "mac", "https://x/mac.sig")
        } else if cfg!(target_arch = "aarch64") {
            ("https://x/arm", "arm", "https://x/arm.sig")
        } else {
            ("https://x/pc", "pc", "https://x/pc.sig")
        };
        let r = parse_release(json).unwrap();
        assert_eq!(r.version, "0.3.0");
        assert_eq!(r.download, download);
        assert_eq!(r.sha256.as_deref(), Some(sha));
        assert_eq!(r.signature.as_deref(), Some(sig));
        // One without this system's download still says which it is.
        let other = r#"{"tag_name":"v1","assets":[]}"#;
        assert!(parse_release(other).is_err());
        assert_eq!(parse_version(other).as_deref(), Ok("1"));
    }

    #[test]
    fn an_unsigned_download_is_refused() {
        let dir = std::env::temp_dir().join(format!("motty-unsigned-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let served = dir.join("served");
        std::fs::write(&served, "test\n").unwrap();
        let mut release = Release {
            version: "9".into(),
            notes: String::new(),
            page: String::new(),
            download: format!("file://{}", served.display()),
            sha256: Some(sha256_file(&served).unwrap()),
            signature: None,
        };
        let to = dir.join("new");
        let refused = |r: &Release| download(r, &to, PUBLIC_KEY).unwrap_err();
        assert!(refused(&release).contains("no signature"));
        let bad = dir.join("bad.sig");
        std::fs::write(&bad, BASE64.encode([7u8; 64])).unwrap();
        release.signature = Some(format!("file://{}", bad.display()));
        assert!(refused(&release).contains("doesn't match Motty's release key"));
        release.sha256 = Some("00".into());
        assert!(refused(&release).contains("SHA-256"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn a_signed_appimage_takes_the_old_ones_place() {
        use ed25519_dalek::{Signer as _, SigningKey};
        use std::os::unix::fs::PermissionsExt as _;
        let dir = std::env::temp_dir().join(format!("motty-replace-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (image, served, sig) = (dir.join("Motty.AppImage"), dir.join("new"), dir.join("sig"));
        std::fs::write(&image, "old").unwrap();
        std::fs::write(&served, "new").unwrap();
        let signer = SigningKey::from_bytes(&[7; 32]);
        let key = BASE64.encode(signer.verifying_key().as_bytes());
        let release = Release {
            version: "9".into(),
            notes: String::new(),
            page: String::new(),
            download: format!("file://{}", served.display()),
            sha256: Some(sha256_file(&served).unwrap()),
            signature: Some(format!("file://{}", sig.display())),
        };
        // Signed by someone else: the old one stays, and nothing is left.
        std::fs::write(&sig, BASE64.encode([1u8; 64])).unwrap();
        assert!(replace(&release, &image, &key).is_err());
        assert_eq!(std::fs::read(&image).unwrap(), b"old");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 3);

        std::fs::write(&sig, BASE64.encode(signer.sign(b"new").to_bytes())).unwrap();
        replace(&release, &image, &key).unwrap();
        assert_eq!(std::fs::read(&image).unwrap(), b"new");
        let mode = std::fs::metadata(&image).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o755);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn verifies_sparkle_signatures() {
        // `sign_update -p` over "test\n" with the release key.
        let sig = "+qb9KPxu2CQtLN1ASnnfdWi/BHPKtjyy5YKep+ZNdGoQ4f7zcuNtBN11mvs8rmNjmx9WkXaAKpE7db0cCJshCw==";
        assert!(verify(b"test\n", sig, PUBLIC_KEY).is_ok());
        assert!(verify(b"tampered\n", sig, PUBLIC_KEY).is_err());
        assert!(verify(b"test\n", "not base64", PUBLIC_KEY).is_err());
        assert!(verify(b"test\n", sig, "AAAA").is_err());
    }

    #[test]
    fn finds_a_sum() {
        let sums = "111  dist/Motty-0.3.0-universal.dmg\n222  dist/Motty.dmg\n";
        assert_eq!(sum_for(sums, "Motty.dmg").as_deref(), Some("222"));
        assert_eq!(
            sum_for("333 *Motty.dmg", "Motty.dmg").as_deref(),
            Some("333")
        );
        assert_eq!(sum_for(sums, "Other.dmg"), None);
    }

    #[test]
    fn reads_the_system_proxy() {
        let https =
            "<dictionary> {\n  HTTPSEnable : 1\n  HTTPSPort : 7779\n  HTTPSProxy : 127.0.0.1\n}";
        assert_eq!(
            parse_scutil_proxy(https).as_deref(),
            Some("http://127.0.0.1:7779")
        );
        let socks =
            "  HTTPSEnable : 0\n  SOCKSEnable : 1\n  SOCKSPort : 1080\n  SOCKSProxy : localhost\n";
        assert_eq!(
            parse_scutil_proxy(socks).as_deref(),
            Some("socks5h://localhost:1080")
        );
        assert_eq!(parse_scutil_proxy("  HTTPEnable : 0\n"), None);
    }

    #[test]
    fn cuts_long_notes_at_a_line() {
        let notes = "first line\nsecond line\nthird";
        assert_eq!(excerpt(notes, 15), "first line\n…");
        assert_eq!(excerpt("short", 15), "short");
    }
}
