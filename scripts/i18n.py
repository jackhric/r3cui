#!/usr/bin/env python3
"""Gathers every string r3cui puts on screen into its translation files.

Slint's are the @tr("...") in crates/r3cui/ui, Rust's the tr("...") and trf("...", ...) in the app and its crates
(crates/r3cui/src, crates/r3cui/*/src), and the languages' English names in i18n/src/lib.rs. They go into crates/r3cui/translations/ui.pot, and into each language's
<code>/LC_MESSAGES/ui.po: a translation already there is kept, a new string comes in untranslated (it shows in English),
and a string no longer used is dropped.

    python3 scripts/i18n.py           # update the files
    python3 scripts/i18n.py --check   # fail if they are not up to date (CI)
"""
import re
import sys
from pathlib import Path

CRATE = Path(__file__).resolve().parent.parent / "crates" / "r3cui"
OUT = CRATE / "translations"
LANGUAGES = CRATE / "i18n" / "src" / "lib.rs"
# slint-build names the files after the crate that compiles the .slint files, ui.
DOMAIN = "ui"
STRING = r'"((?:[^"\\]|\\.)*)"'
SLINT = re.compile(r'@tr\(\s*' + STRING)
RUST = re.compile(r'(?<![\w:])(?:i18n::)?trf?\(\s*' + STRING)
LANGUAGE = re.compile(r'(?:draft\(|Language \{ code: )"(\w+)",\s*(?:native: )?"[^"]*",\s*(?:english: )?"([^"]*)"')
# gettext's names for how a language counts, for the files' headers.
PLURALS = {
    "da": "nplurals=2; plural=(n != 1);", "de": "nplurals=2; plural=(n != 1);", "es": "nplurals=2; plural=(n != 1);",
    "fi": "nplurals=2; plural=(n != 1);", "fr": "nplurals=2; plural=(n > 1);", "hu": "nplurals=2; plural=(n != 1);",
    "it": "nplurals=2; plural=(n != 1);", "nl": "nplurals=2; plural=(n != 1);", "no": "nplurals=2; plural=(n != 1);",
    "pl": "nplurals=3; plural=(n==1 ? 0 : n%10>=2 && n%10<=4 && (n%100<10 || n%100>=20) ? 1 : 2);",
    "pt": "nplurals=2; plural=(n != 1);", "sv": "nplurals=2; plural=(n != 1);",
}


def unescape(s):
    """A Slint or Rust string literal's text."""
    out, i = [], 0
    while i < len(s):
        c = s[i]
        if c == "\\" and i + 1 < len(s):
            nxt = s[i + 1]
            out.append({"n": "\n", "t": "\t"}.get(nxt, nxt))
            i += 2
        else:
            out.append(c)
            i += 1
    return "".join(out)


def po_quote(s):
    return '"' + s.replace("\\", "\\\\").replace('"', '\\"').replace("\n", "\\n").replace("\t", "\\t") + '"'


def gather():
    """English → the files it is in, in the order first seen."""
    found = {}
    def add(text, where):
        found.setdefault(text, [])
        if where not in found[text]:
            found[text].append(where)
    for path in sorted((CRATE / "ui").rglob("*.slint")):
        for m in SLINT.finditer(path.read_text()):
            add(unescape(m.group(1)), path.relative_to(CRATE).as_posix())
    for path in sorted(CRATE.glob("**/src/**/*.rs")):
        text = path.read_text()
        # Tests say what they check in plain strings, never through tr.
        text = text.split("#[cfg(test)]")[0]
        for m in RUST.finditer(text):
            add(unescape(m.group(1)), path.relative_to(CRATE).as_posix())
    languages = LANGUAGE.findall(LANGUAGES.read_text())
    for _, english in languages:
        add(english, LANGUAGES.relative_to(CRATE).as_posix())
    return found, [code for code, _ in languages if code != "en_US"]


def read_po(path):
    """English → (translation, fuzzy) of a .po file, as far as this script writes them."""
    if not path.exists():
        return {}
    entries, msgid, msgstr, fuzzy, field = {}, None, None, False, None
    def finish():
        if msgid:
            entries[msgid] = (msgstr or "", fuzzy)
    for line in path.read_text().splitlines():
        line = line.strip()
        if line.startswith("#,") and "fuzzy" in line:
            finish()
            msgid, msgstr, fuzzy, field = None, None, True, None
        elif line.startswith("msgid "):
            if msgstr is not None:
                finish()
                fuzzy = False
            msgid, msgstr, field = unescape(line[7:-1]), None, "id"
        elif line.startswith("msgstr "):
            msgstr, field = unescape(line[8:-1]), "str"
        elif line.startswith('"') and field:
            if field == "id":
                msgid += unescape(line[1:-1])
            else:
                msgstr += unescape(line[1:-1])
        elif not line:
            finish()
            msgid, msgstr, fuzzy, field = None, None, False, None
    finish()
    return entries


def render(found, code, old):
    header = ["Project-Id-Version: r3cui", "MIME-Version: 1.0", "Content-Type: text/plain; charset=UTF-8",
              "Content-Transfer-Encoding: 8bit"]
    if code:
        header += [f"Language: {code}", f"Plural-Forms: {PLURALS[code.split('_')[0]]}"]
    lines = ['msgid ""', 'msgstr ""'] + [po_quote(h + "\n") for h in header] + [""]
    for english, where in found.items():
        translated, fuzzy = old.get(english, ("", False))
        lines.append("#: " + " ".join(where))
        if fuzzy:
            lines.append("#, fuzzy")
        lines += ["msgid " + po_quote(english), "msgstr " + po_quote(translated), ""]
    return "\n".join(lines)


def main():
    check = "--check" in sys.argv
    found, codes = gather()
    files = {OUT / f"{DOMAIN}.pot": render(found, None, {})}
    for code in codes:
        path = OUT / code / "LC_MESSAGES" / f"{DOMAIN}.po"
        files[path] = render(found, code, read_po(path))
    stale = [p for p, text in files.items() if not p.exists() or p.read_text() != text]
    if check:
        for p in stale:
            print(f"out of date: {p.relative_to(CRATE)} (run scripts/i18n.py)")
        sys.exit(1 if stale else 0)
    for p in stale:
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_text(files[p])
    done = {code: sum(1 for e in found if read_po(OUT / code / "LC_MESSAGES" / f"{DOMAIN}.po").get(e, ("", False))[0]) for code in codes}
    print(f"{len(found)} strings; translated: " + ", ".join(f"{c} {n}" for c, n in done.items()))


if __name__ == "__main__":
    main()
