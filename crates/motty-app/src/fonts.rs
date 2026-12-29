//! Bundled fonts, user font folders, and choosing the terminal font family.

use std::borrow::Cow;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use gpui::App;
use motty_theme::{Config, Theme};

const BUNDLED: [&[u8]; 4] = [
    include_bytes!("../assets/fonts/jetbrains-mono/JetBrainsMono-Regular.ttf"),
    include_bytes!("../assets/fonts/jetbrains-mono/JetBrainsMono-Bold.ttf"),
    include_bytes!("../assets/fonts/jetbrains-mono/JetBrainsMono-Italic.ttf"),
    include_bytes!("../assets/fonts/jetbrains-mono/JetBrainsMono-BoldItalic.ttf"),
];

/// The bundled family, and its files as a web page loads them: name,
/// bytes, CSS weight and whether it's italic.
pub const BUNDLED_FAMILY: &str = "JetBrains Mono";
pub const BUNDLED_FILES: [(&str, &[u8], u16, bool); 4] = [
    ("JetBrainsMono-Regular.ttf", BUNDLED[0], 400, false),
    ("JetBrainsMono-Bold.ttf", BUNDLED[1], 700, false),
    ("JetBrainsMono-Italic.ttf", BUNDLED[2], 400, true),
    ("JetBrainsMono-BoldItalic.ttf", BUNDLED[3], 700, true),
];

/// The user font files registered so far.
static LOADED: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

/// The installed families, listed once: CoreText takes tens of ms to list
/// them, and every new terminal asks. Registering fonts clears it.
static FAMILIES: Mutex<Option<Arc<[String]>>> = Mutex::new(None);

/// Every font family the app can use, installed or registered.
pub fn families(cx: &App) -> Arc<[String]> {
    FAMILIES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_with(|| cx.text_system().all_font_names().into())
        .clone()
}

/// Lists the families again on next use: fonts were registered, or may
/// have been installed since.
fn forget_families() {
    *FAMILIES.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// Registers bundled fonts plus any files in `~/.config/{motty,otty}/fonts`.
pub fn load(cx: &mut App) {
    let fonts = BUNDLED.iter().map(|b| Cow::Borrowed(*b)).collect();
    if let Err(e) = cx.text_system().add_fonts(fonts) {
        tracing::warn!("failed to register fonts: {e:#}");
    }
    forget_families();
    load_user(cx);
}

/// Registers font files added to the fonts folders since the last call
/// (`motty font import`, or a file dropped in), on config reload.
pub fn load_user(cx: &mut App) {
    // Called on config reload too, which is also when a newly installed
    // family is looked for.
    forget_families();
    let mut loaded = LOADED.lock().unwrap_or_else(|e| e.into_inner());
    let mut fonts: Vec<Cow<'static, [u8]>> = Vec::new();
    for dir in [
        motty_theme::config::motty_dir(),
        motty_theme::config::otty_dir(),
    ] {
        let Ok(entries) = std::fs::read_dir(dir.join("fonts")) else {
            continue;
        };
        for path in entries.flatten().map(|e| e.path()) {
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .map(str::to_ascii_lowercase);
            if matches!(ext.as_deref(), Some("ttf" | "otf" | "ttc" | "otc"))
                && !loaded.contains(&path)
                && let Ok(bytes) = std::fs::read(&path)
            {
                fonts.push(Cow::Owned(bytes));
                loaded.push(path);
            }
        }
    }
    if !fonts.is_empty()
        && let Err(e) = cx.text_system().add_fonts(fonts)
    {
        tracing::warn!("failed to register fonts: {e:#}");
    }
}

/// First installed family among the config's `font-family` and the theme's
/// `font-mono` list, else the one always there.
pub fn terminal_family(config: &Config, theme: &Theme, cx: &App) -> String {
    terminal_family_in(config, theme, &families(cx))
}

/// [`terminal_family`] among `available`, for callers that listed the
/// installed families once (listing them takes CoreText tens of ms).
pub fn terminal_family_in(config: &Config, theme: &Theme, available: &[String]) -> String {
    config
        .font_family
        .iter()
        .chain(theme.token.font_mono.iter())
        .find(|name| available.iter().any(|a| a.eq_ignore_ascii_case(name)))
        .cloned()
        .unwrap_or_else(|| crate::platform::MONO.into())
}

/// First available family in a CSS-style `font-ui` list. The CSS
/// system-font keywords all mean the platform UI font.
pub fn ui_family(list: &[String], cx: &App) -> String {
    let available = families(cx);
    for name in list {
        match name.as_str() {
            "-apple-system" | "BlinkMacSystemFont" | "system-ui" | "SF Pro" | "SF Pro Text"
            | "sans-serif" => {
                return system_ui(cx).into();
            }
            other if available.iter().any(|a| a.eq_ignore_ascii_case(other)) => {
                return other.to_owned();
            }
            _ => {}
        }
    }
    system_ui(cx).into()
}

/// The interface's font: the system's own on a Mac, else the first of the
/// usual desktops' that's installed.
pub fn system_ui(cx: &App) -> &'static str {
    const GPUI_DEFAULT: &str = ".SystemUIFont";
    if cfg!(target_os = "macos") {
        return GPUI_DEFAULT;
    }
    let available = families(cx);
    [
        "Ubuntu Sans",
        "Ubuntu",
        "Adwaita Sans",
        "Cantarell",
        "Inter",
        "Noto Sans",
        "Open Sans",
        "DejaVu Sans",
    ]
    .into_iter()
    .find(|name| available.iter().any(|a| a == name))
    .unwrap_or(GPUI_DEFAULT)
}
