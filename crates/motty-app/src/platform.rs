//! What differs between systems in how Motty itself looks and behaves.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;

use gpui::{Modifiers, SharedString};

/// Whether Motty draws what macOS provides: pop-up menus, the main menu and
/// the window's buttons, with Ctrl shortcuts. `MOTTY_DRAWN_UI=1` turns it
/// on in a debug build on a Mac, to work on it there.
pub fn drawn_ui() -> bool {
    static PREVIEW: OnceLock<bool> = OnceLock::new();
    !cfg!(target_os = "macos")
        || cfg!(debug_assertions)
            && *PREVIEW.get_or_init(|| std::env::var_os("MOTTY_DRAWN_UI").is_some())
}

/// The key that goes with commands is down: ⌘ on a Mac, Ctrl elsewhere.
pub fn cmd(m: &Modifiers) -> bool {
    if drawn_ui() { m.control } else { m.platform }
}

/// The other one of ⌘ and Ctrl is down, so it isn't the plain command key.
pub fn not_cmd(m: &Modifiers) -> bool {
    if drawn_ui() { m.platform } else { m.control }
}

/// `text` naming keys as this system does: "⌘⇧-Click" is "Ctrl+Shift+Click"
/// where the keys have names instead of symbols.
pub fn keys(text: &str) -> SharedString {
    if drawn_ui() {
        named_keys(text).into()
    } else {
        text.to_owned().into()
    }
}

fn named_keys(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '⌘' | '⌃' | '⌥' | '⇧' => {
                let (mut ctrl, mut alt, mut shift) = (false, false, false);
                let mut next = Some(c);
                while let Some(m) = next {
                    match m {
                        '⌥' => alt = true,
                        '⇧' => shift = true,
                        _ => ctrl = true,
                    }
                    next = chars.next_if(|c| matches!(c, '⌘' | '⌃' | '⌥' | '⇧'));
                }
                let names: Vec<&str> = [(ctrl, "Ctrl"), (alt, "Alt"), (shift, "Shift")]
                    .into_iter()
                    .filter_map(|(on, name)| on.then_some(name))
                    .collect();
                out.push_str(&names.join("+"));
                // The key they go with, if one follows.
                let dash = chars.next_if_eq(&'-').is_some();
                if dash
                    || chars
                        .peek()
                        .is_some_and(|c| c.is_alphanumeric() || matches!(c, '↩' | '⎋'))
                {
                    out.push('+');
                }
            }
            '↩' => out.push_str("Enter"),
            '⎋' => out.push_str("Esc"),
            c => out.push(c),
        }
    }
    out
}

/// Where macOS puts its window buttons: `at` from the top left, or out of
/// sight in the preview, which has buttons of its own.
pub fn traffic_lights(at: f32) -> gpui::Point<gpui::Pixels> {
    let at = gpui::px(if drawn_ui() { -100. } else { at });
    gpui::point(at, at)
}

/// Actions that ask macOS for something GPUI can't ask other systems, left out
/// of the menus and the command palette there.
pub fn only_on_mac(action: &dyn gpui::Action) -> bool {
    use gpui::Action as _;

    use crate::actions::*;
    let name = action.name();
    drawn_ui()
        && [
            HideApp::name_for_type(),
            HideOthers::name_for_type(),
            ShowAll::name_for_type(),
            MinimizeAll::name_for_type(),
            PinWindow::name_for_type(),
            ToggleSecureKeyboardEntry::name_for_type(),
            NewWebBrowser::name_for_type(),
            InsertScreenshot::name_for_type(),
        ]
        .contains(&name)
}

/// A monospaced font that is always there.
pub const MONO: &str = if cfg!(target_os = "macos") {
    "Menlo"
} else {
    crate::fonts::BUNDLED_FAMILY
};

/// Whether pages show in Motty itself. Without web views they open in the
/// browser, and files only Quick Look can show open in their own app.
pub const fn web_views() -> bool {
    cfg!(target_os = "macos")
}

/// `theme` as this system can draw it.
pub fn theme(theme: motty_theme::Theme) -> motty_theme::Theme {
    if cfg!(target_os = "macos") {
        theme
    } else {
        theme.without_materials()
    }
}

/// What the file manager is called in menus.
pub const REVEAL: &str = if cfg!(target_os = "macos") {
    "Reveal in Finder"
} else {
    "Show in Files"
};

/// The AppImage Motty runs from, if it does.
pub fn appimage() -> Option<&'static Path> {
    static IMAGE: OnceLock<Option<PathBuf>> = OnceLock::new();
    IMAGE
        .get_or_init(|| {
            let image = std::env::var_os("APPIMAGE").map(PathBuf::from)?;
            // Set for something else's AppImage when that started Motty.
            let mount = std::env::var_os("APPDIR").map(PathBuf::from)?;
            let ours = std::env::current_exe().is_ok_and(|exe| exe.starts_with(mount));
            (ours && cfg!(target_os = "linux")).then_some(image)
        })
        .as_deref()
}

/// What the system starts Motty with: links and files, as URLs. `None` when
/// it was started with options (`-e`), which are for a Motty of its own.
#[cfg(not(target_os = "macos"))]
pub fn arguments() -> Option<Vec<String>> {
    let options = std::env::args().nth(1).is_some_and(|a| a.starts_with('-'));
    (!options).then(urls_given)
}

#[cfg(not(target_os = "macos"))]
fn urls_given() -> Vec<String> {
    std::env::args_os()
        .skip(1)
        .filter_map(|arg| {
            let text = arg.to_string_lossy();
            if text.contains("://") {
                return Some(text.into_owned());
            }
            let path = std::path::absolute(&arg).ok()?;
            path.exists().then(|| crate::preview::file_url(&path))
        })
        .collect()
}

/// Hands `urls` to the Motty that already runs, or asks it for a window
/// when there are none. False when there isn't one.
#[cfg(not(target_os = "macos"))]
pub fn hand_over(urls: &[String]) -> bool {
    use motty_ipc::{Client, NewWindowParams, OpenParams, PaneRef, Place, method};
    use serde_json::Value;
    // A build being worked on runs beside the installed one.
    if cfg!(debug_assertions) {
        return false;
    }
    let Ok(mut client) = Client::connect_at(&motty_ipc::default_socket_path()) else {
        return false;
    };
    let _ = client.set_timeout(Some(std::time::Duration::from_secs(5)));
    if urls.is_empty() {
        let params = NewWindowParams {
            cwd: None,
            line: None,
            title: None,
        };
        return client.call::<_, Value>(method::NEW_WINDOW, &params).is_ok();
    }
    let token = std::env::var("XDG_ACTIVATION_TOKEN").ok();
    for url in urls {
        let target = match url.strip_prefix("file://") {
            Some(path) => crate::percent_decode(path),
            None => url.clone(),
        };
        let params = OpenParams {
            pane: PaneRef::default(),
            target,
            place: Place::Tab,
            activation_token: token.clone(),
        };
        if let Err(e) = client.call::<_, Value>(method::OPEN, &params) {
            tracing::warn!("couldn't open {url}: {e:#}");
        }
    }
    true
}

/// Starts a program that goes on without Motty.
pub fn spawn(command: &mut Command) -> std::io::Result<()> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    // Waited for, so it doesn't stay behind as a zombie.
    std::thread::spawn(move || child.wait());
    Ok(())
}

/// Opens a text file in the user's text editor.
pub fn open_text(path: &Path) -> std::io::Result<()> {
    if cfg!(target_os = "macos") {
        spawn(Command::new("/usr/bin/open").arg("-t").arg(path))
    } else {
        spawn(Command::new("xdg-open").arg(path))
    }
}

/// Whether `program` is on Motty's PATH.
#[cfg(not(target_os = "macos"))]
pub fn on_path(program: &str) -> bool {
    std::env::var_os("PATH")
        .is_some_and(|path| std::env::split_paths(&path).any(|dir| dir.join(program).is_file()))
}

#[cfg(test)]
mod tests {
    use super::named_keys;

    #[test]
    fn keys_by_name() {
        assert_eq!(named_keys("⌘-Click"), "Ctrl+Click");
        assert_eq!(
            named_keys("⌘⇧-Click on a Path"),
            "Ctrl+Shift+Click on a Path"
        );
        assert_eq!(
            named_keys("⌥⌘↩ Queue   Esc Dock"),
            "Ctrl+Alt+Enter Queue   Esc Dock"
        );
        assert_eq!(named_keys("⌃U ⌃D"), "Ctrl+U Ctrl+D");
        assert_eq!(named_keys("⌥ sends Esc"), "Alt sends Esc");
        assert_eq!(named_keys("Quick Select ⌘"), "Quick Select Ctrl");
        assert_eq!(named_keys("press ↩ to search"), "press Enter to search");
    }
}
