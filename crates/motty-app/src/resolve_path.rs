//! Tab to Resolve Paths (`autocomplete-tab-resolve-path`): when nothing in
//! the folder starts with the path typed at the prompt, Tab reads each
//! part of it as a typo (`Dcouments/Projcets`) or as Finglish, Persian
//! typed in Latin letters (`proje` → `پروژه`), and writes the real path.
//! Only a single best match is written; anything else is left to the shell.

use std::path::{Path, PathBuf};

/// What Tab writes in place of the path typed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Resolution {
    /// The last word of the line, as typed.
    pub typed: String,
    /// The real path, escaped for the shell, `/` after a folder.
    pub path: String,
}

/// The path the line ends with, resolved under `cwd`. `None` when the line
/// has no argument yet, when the path is already right (or the shell can
/// complete it), or when a part matches nothing or more than one entry
/// equally well.
pub fn resolve(line: &str, cwd: &Path, home: Option<&Path>) -> Option<Resolution> {
    let typed = last_word(line)?;
    let (mut dir, rest, mut out) = match typed.strip_prefix('~') {
        Some(rest) if rest.is_empty() || rest.starts_with('/') => (
            home?.to_path_buf(),
            rest.trim_start_matches('/'),
            String::from("~/"),
        ),
        _ if typed.starts_with('/') => (PathBuf::from("/"), &typed[1..], String::from("/")),
        _ => (cwd.to_path_buf(), typed, String::new()),
    };
    let parts: Vec<&str> = rest.split('/').collect();
    let mut changed = false;
    for (i, part) in parts.iter().enumerate() {
        let last = i + 1 == parts.len();
        if part.is_empty() {
            if last {
                break;
            }
            continue;
        }
        let entries = entries(&dir);
        let is_dir;
        let name = if let Some((name, d)) = entries.iter().find(|(n, _)| n == part) {
            is_dir = *d;
            name.clone()
        } else {
            // What the shell would complete is the shell's.
            if last && entries.iter().any(|(n, _)| n.starts_with(part)) {
                return None;
            }
            let (name, d) = best(part, &entries, !last)?;
            changed = true;
            is_dir = d;
            name
        };
        out.push_str(&escape(&name));
        dir.push(&name);
        if !last || is_dir {
            out.push('/');
        }
        if !is_dir && !last {
            return None;
        }
    }
    changed.then(|| Resolution {
        typed: typed.to_owned(),
        path: out,
    })
}

/// The word the cursor ends, when it isn't the command itself.
fn last_word(line: &str) -> Option<&str> {
    if line.ends_with(char::is_whitespace) {
        return None;
    }
    let start = line.rfind(char::is_whitespace)? + 1;
    let word = &line[start..];
    // Quotes and escapes are the shell's to read.
    (!word.is_empty() && !word.contains(['\'', '"', '\\', '$', '*', '?'])).then_some(word)
}

fn entries(dir: &Path) -> Vec<(String, bool)> {
    let Ok(read) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    read.flatten()
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let dir = e.path().is_dir();
            Some((name, dir))
        })
        .collect()
}

/// The one entry `part` most likely means: the lowest cost, and only when
/// no other entry costs as little. Folders only when `dirs_only`.
fn best(part: &str, entries: &[(String, bool)], dirs_only: bool) -> Option<(String, bool)> {
    let mut scored: Vec<(u32, &(String, bool))> = entries
        .iter()
        // Hidden entries only for a part that starts with a dot.
        .filter(|(n, d)| (*d || !dirs_only) && (!n.starts_with('.') || part.starts_with('.')))
        .filter_map(|e| Some((cost(part, &e.0)?, e)))
        .collect();
    scored.sort_by_key(|(c, _)| *c);
    match scored.as_slice() {
        [(c, e), rest @ ..] if rest.first().is_none_or(|(c2, _)| c2 > c) => Some((*e).clone()),
        _ => None,
    }
}

/// How far `typed` is from meaning `name`, within what still counts as a
/// match: a few edits, or Finglish for a Persian name.
pub fn cost(typed: &str, name: &str) -> Option<u32> {
    if name.chars().any(is_persian) {
        return finglish_cost(typed, name);
    }
    let (t, n) = (typed.to_lowercase(), name.to_lowercase());
    if t == n {
        return Some(0);
    }
    let len = t.chars().count();
    let allowed = match len {
        0..=2 => 0,
        3..=4 => 1,
        5..=8 => 2,
        _ => 3,
    };
    let d = edit_distance(&t, &n);
    (d <= allowed && d > 0).then_some(d * 10)
}

/// Optimal string alignment distance: insertions, deletions, substitutions
/// and swaps of two neighbours (`Dcouments`) each count one.
pub fn edit_distance(a: &str, b: &str) -> u32 {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut d = vec![vec![0u32; b.len() + 1]; a.len() + 1];
    for (i, row) in d.iter_mut().enumerate() {
        row[0] = i as u32;
    }
    for (j, cell) in d[0].iter_mut().enumerate() {
        *cell = j as u32;
    }
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            let sub = u32::from(a[i - 1] != b[j - 1]);
            let mut v = (d[i - 1][j] + 1)
                .min(d[i][j - 1] + 1)
                .min(d[i - 1][j - 1] + sub);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                v = v.min(d[i - 2][j - 2] + 1);
            }
            d[i][j] = v;
        }
    }
    d[a.len()][b.len()]
}

fn is_persian(c: char) -> bool {
    matches!(c, '\u{0600}'..='\u{06FF}' | '\u{FB50}'..='\u{FDFF}' | '\u{FE70}'..='\u{FEFF}')
}

/// The Latin spellings a Persian letter is typed with. Short vowels aren't
/// written in Persian, so typed vowels may also stand for nothing.
fn spellings(c: char) -> &'static [&'static str] {
    match c {
        'ا' | 'أ' | 'إ' => &["a", "aa", "e", "o", ""],
        'آ' => &["a", "aa"],
        'ب' => &["b"],
        'پ' => &["p"],
        'ت' | 'ط' => &["t"],
        'ث' | 'س' | 'ص' => &["s", "c"],
        'ج' => &["j", "g"],
        'چ' => &["ch", "c"],
        'ح' | 'ه' | 'ۀ' => &["h", "e", "a", ""],
        'خ' => &["kh", "x", "h"],
        'د' => &["d"],
        'ذ' | 'ز' | 'ض' | 'ظ' => &["z"],
        'ر' => &["r"],
        'ژ' => &["zh", "j", "z"],
        'ش' => &["sh", "s"],
        'ع' => &["a", "e", "o", "'", ""],
        'غ' | 'ق' => &["gh", "q", "g"],
        'ف' => &["f"],
        'ک' | 'ك' => &["k", "c"],
        'گ' => &["g"],
        'ل' => &["l"],
        'م' => &["m"],
        'ن' => &["n"],
        'و' => &["v", "u", "o", "oo", "w"],
        'ی' | 'ي' | 'ى' => &["y", "i", "ee", "e"],
        'ئ' => &["y", "e", ""],
        'ء' | 'ٔ' => &["", "'"],
        'ة' => &["e", "t", "h"],
        '\u{200C}' | ' ' => &["", " ", "-", "_"],
        '۰' | '٠' => &["0"],
        '۱' | '١' => &["1"],
        '۲' | '٢' => &["2"],
        '۳' | '٣' => &["3"],
        '۴' | '٤' => &["4"],
        '۵' | '٥' => &["5"],
        '۶' | '٦' => &["6"],
        '۷' | '٧' => &["7"],
        '۸' | '٨' => &["8"],
        '۹' | '٩' => &["9"],
        _ => &[],
    }
}

/// Matches Latin `typed` against the start of a Persian `name`: each name
/// letter takes one of its spellings, typed vowels may stand for unwritten
/// short vowels, and anything else costs one edit. The whole of `typed`
/// must be used; the name may go on (`proje` is `پروژه‌ها`'s start too, at
/// a cost of one per letter left, so whole names win).
fn finglish_cost(typed: &str, name: &str) -> Option<u32> {
    let t: Vec<char> = typed.to_lowercase().chars().collect();
    let n: Vec<char> = name.chars().filter(|c| !is_diacritic(*c)).collect();
    if t.len() < 2 || t.iter().any(|c| !c.is_ascii()) {
        return None;
    }
    const FAR: u32 = u32::MAX / 4;
    // An edit outweighs any number of silent or untyped letters, so the
    // edits are the cost's hundreds.
    const EDIT: u32 = 100;
    const SILENT: u32 = 1;
    const UNTYPED: u32 = 2;
    // d[i][j]: cost of typed[..i] standing for name[..j].
    let mut d = vec![vec![FAR; n.len() + 1]; t.len() + 1];
    d[0][0] = 0;
    for i in 0..=t.len() {
        for j in 0..=n.len() {
            let here = d[i][j];
            if here >= FAR {
                continue;
            }
            // A typed short vowel the name doesn't write.
            if i < t.len() && matches!(t[i], 'a' | 'e' | 'o' | 'i' | 'u') {
                d[i + 1][j] = d[i + 1][j].min(here);
            }
            if j < n.len() {
                // Latin letters, digits and dots in the name are typed as is.
                if n[j].is_ascii() && i < t.len() && t[i] == n[j].to_ascii_lowercase() {
                    d[i + 1][j + 1] = d[i + 1][j + 1].min(here);
                }
                for s in spellings(n[j]) {
                    let s: Vec<char> = s.chars().collect();
                    if t[i..].starts_with(&s) {
                        let k = i + s.len();
                        // A letter read as nothing is a little less likely.
                        let step = if s.is_empty() { SILENT } else { 0 };
                        d[k][j + 1] = d[k][j + 1].min(here + step);
                    }
                }
                // Edits: a wrong letter, a letter left out, one too many.
                if i < t.len() {
                    d[i + 1][j + 1] = d[i + 1][j + 1].min(here + EDIT);
                }
                d[i][j + 1] = d[i][j + 1].min(here + EDIT);
            }
            if i < t.len() {
                d[i + 1][j] = d[i + 1][j].min(here + EDIT);
            }
        }
    }
    let (best, j) = (1..=n.len())
        .map(|j| (d[t.len()][j] + (n.len() - j) as u32 * UNTYPED, j))
        .min()?;
    let allowed = if t.len() >= 6 {
        2
    } else if t.len() >= 4 {
        1
    } else {
        0
    };
    // Most of the name has to be typed for a prefix to count.
    // On the same scale as a typo's: ten per edit, the rest breaking ties.
    let scaled = best / EDIT * 10 + (best % EDIT).min(9);
    (d[t.len()][j] / EDIT <= allowed && j * 2 >= n.len()).then_some(scaled)
}

fn is_diacritic(c: char) -> bool {
    matches!(c, '\u{064B}'..='\u{065F}' | '\u{0670}')
}

/// `name` as one shell word.
fn escape(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for c in name.chars() {
        if c.is_whitespace() || "'\"\\$`!&*?()[]{};|<>#~".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str, dirs: &[&str], files: &[&str]) -> PathBuf {
        let root =
            std::env::temp_dir().join(format!("motty-resolve-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for d in dirs {
            std::fs::create_dir_all(root.join(d)).unwrap();
        }
        for f in files {
            std::fs::write(root.join(f), "").unwrap();
        }
        root
    }

    #[test]
    fn distance_counts_swaps_once() {
        assert_eq!(edit_distance("dcouments", "documents"), 1);
        assert_eq!(edit_distance("projcets", "projects"), 1);
        assert_eq!(edit_distance("abc", "abc"), 0);
        assert_eq!(edit_distance("", "ab"), 2);
    }

    #[test]
    fn fixes_typos_along_the_path() {
        let root = temp("typos", &["Documents/Projects/motty", "Downloads"], &[]);
        let r = resolve("cd Dcouments/Projcets", &root, None).unwrap();
        assert_eq!(r.typed, "Dcouments/Projcets");
        assert_eq!(r.path, "Documents/Projects/");
        // Right already, or the shell's to complete: nothing to do.
        assert_eq!(resolve("cd Documents/Projects", &root, None), None);
        assert_eq!(resolve("cd Doc", &root, None), None);
        // The command itself isn't a path.
        assert_eq!(resolve("Dcouments", &root, None), None);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn reads_finglish() {
        let root = temp("finglish", &["پروژه", "اسناد", "عکس‌ها"], &["گزارش.txt"]);
        assert_eq!(resolve("cd proje", &root, None).unwrap().path, "پروژه/");
        assert_eq!(resolve("cd asnad", &root, None).unwrap().path, "اسناد/");
        assert_eq!(resolve("cd aksha", &root, None).unwrap().path, "عکس‌ها/");
        assert_eq!(
            resolve("cat gozaresh.txt", &root, None).unwrap().path,
            "گزارش.txt"
        );
        assert_eq!(resolve("cd zzzz", &root, None), None);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn finglish_cost_prefers_whole_names() {
        assert!(finglish_cost("proje", "پروژه").is_some());
        let whole = finglish_cost("proje", "پروژه").unwrap();
        assert!(whole < finglish_cost("proje", "پروژه‌ها").unwrap());
        assert_eq!(finglish_cost("x", "خ"), None);
        assert_eq!(finglish_cost("tehran", "شیراز"), None);
    }

    #[test]
    fn several_equal_matches_are_left_alone() {
        let root = temp("ties", &["data1", "data2"], &[]);
        assert_eq!(resolve("cd dat3", &root, None), None);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn home_and_escapes() {
        let root = temp("home", &["My Files"], &[]);
        let r = resolve("ls ~/my-files", Path::new("/"), Some(&root)).unwrap();
        assert_eq!(r.path, "~/My\\ Files/");
        let _ = std::fs::remove_dir_all(root);
    }
}
