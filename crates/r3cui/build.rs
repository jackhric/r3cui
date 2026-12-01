use std::fmt::Write as _;
use std::path::Path;
use std::process::Command;

/// `<lang>/LC_MESSAGES/r3cui.po` under it, for Slint's `@tr` and for `i18n::tr` alike.
const TRANSLATIONS: &str = "translations";

fn main() {
    // No context: a string is translated once, wherever it is, and Rust's `tr` finds it by the same key.
    let config = slint_build::CompilerConfiguration::new()
        .with_bundled_translations(TRANSLATIONS)
        .with_default_translation_context(slint_build::DefaultTranslationContext::None);
    slint_build::compile_with_config("ui/app.slint", config).expect("compile slint");
    write_translations();
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    // A commit or a tag changes the answers; these are where git records them.
    for watched in [".git/HEAD", ".git/refs", ".git/packed-refs", "Cargo.toml", "scripts/version.sh"] {
        let path = repo.join(watched);
        if path.exists() {
            println!("cargo:rerun-if-changed={}", path.display());
        }
    }
    println!("cargo:rerun-if-env-changed=R3CUI_VERSION");
    println!("cargo:rerun-if-env-changed=R3CUI_COMMIT");
    let version = ask(&repo, &[]).unwrap_or_else(|| std::env::var("CARGO_PKG_VERSION").expect("cargo sets it"));
    println!("cargo:rustc-env=R3CUI_VERSION={version}");
    println!("cargo:rustc-env=R3CUI_COMMIT={}", ask(&repo, &["--commit"]).unwrap_or_default());
}

/// What `scripts/version.sh` says, so the binary and the archive's name agree.
fn ask(repo: &Path, args: &[&str]) -> Option<String> {
    Command::new("sh")
        .arg(repo.join("scripts/version.sh"))
        .args(args)
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

/// `$OUT_DIR/translations.rs`: each language's translated strings, sorted by the English, for `i18n::tr`. An empty or
/// fuzzy translation is left out, so the English shows.
fn write_translations() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join(TRANSLATIONS);
    println!("cargo:rerun-if-changed={}", dir.display());
    let mut languages: Vec<(String, Vec<(String, String)>)> = Vec::new();
    for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
        let po = entry.path().join("LC_MESSAGES/r3cui.po");
        let Ok(text) = std::fs::read_to_string(&po) else { continue };
        println!("cargo:rerun-if-changed={}", po.display());
        let mut pairs = parse_po(&text);
        pairs.sort();
        pairs.dedup_by(|a, b| a.0 == b.0);
        languages.push((entry.file_name().to_string_lossy().into_owned(), pairs));
    }
    languages.sort();
    let mut out = String::from("pub(super) static TABLES: &[(&str, &[(&str, &str)])] = &[\n");
    for (code, pairs) in &languages {
        writeln!(out, "    ({code:?}, &[").unwrap();
        for (english, translated) in pairs {
            writeln!(out, "        ({english:?}, {translated:?}),").unwrap();
        }
        out += "    ]),\n";
    }
    out += "];\n";
    std::fs::write(Path::new(&std::env::var("OUT_DIR").unwrap()).join("translations.rs"), out).unwrap();
}

/// The `msgid`/`msgstr` pairs of a gettext file: enough of the format for what `scripts/i18n.py` writes.
fn parse_po(text: &str) -> Vec<(String, String)> {
    #[derive(Default)]
    struct Entry {
        id: Option<String>,
        string: Option<String>,
        fuzzy: bool,
        in_string: bool,
    }
    let (mut pairs, mut entry, mut fuzzy_next) = (Vec::new(), Entry::default(), false);
    let mut finish = |entry: &mut Entry| {
        let done = std::mem::take(entry);
        if let (Some(id), Some(string)) = (done.id, done.string) {
            if !id.is_empty() && !string.is_empty() && !done.fuzzy {
                pairs.push((id, string));
            }
        }
    };
    for line in text.lines().map(str::trim) {
        if let Some(rest) = line.strip_prefix("msgid ") {
            finish(&mut entry);
            entry = Entry { id: Some(unquote(rest)), fuzzy: std::mem::take(&mut fuzzy_next), ..Entry::default() };
        } else if let Some(rest) = line.strip_prefix("msgstr ") {
            entry.string = Some(unquote(rest));
            entry.in_string = true;
        } else if line.starts_with('"') {
            let target = if entry.in_string { &mut entry.string } else { &mut entry.id };
            if let Some(t) = target {
                t.push_str(&unquote(line));
            }
        } else if line.starts_with("#,") && line.contains("fuzzy") {
            fuzzy_next = true;
        }
    }
    finish(&mut entry);
    pairs
}

fn unquote(quoted: &str) -> String {
    let inner = quoted.trim();
    let inner = inner.strip_prefix('"').and_then(|i| i.strip_suffix('"')).unwrap_or(inner);
    let mut out = String::new();
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some(other) => out.push(other),
            None => {}
        }
    }
    out
}
