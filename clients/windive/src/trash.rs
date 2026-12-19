//! "Lösch die Datei einkauf.txt auf dem Desktop": the file by its exact name,
//! a question that names it, then the recycle bin. No model and no mouse:
//! the model took a desktop icon behind a folder window for the file and was
//! about to press Delete on whatever was selected (19.12.2026).

use std::path::{Path, PathBuf};

use windows::Win32::UI::Shell::{
    FO_DELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FOF_WANTNUKEWARNING, SHERB_NOCONFIRMATION,
    SHERB_NOPROGRESSUI, SHERB_NOSOUND, SHEmptyRecycleBinW, SHFILEOPSTRUCTW, SHFileOperationW, SHQUERYRBINFO,
    SHQueryRecycleBinW,
};
use windows::core::PCWSTR;

/// Said places and their folder under the user's profile.
const PLACES: [(&str, &str); 5] = [
    ("desktop", "Desktop"),
    ("schreibtisch", "Desktop"),
    ("downloads", "Downloads"),
    ("dokumente", "Documents"),
    ("dokumenten", "Documents"),
];

/// The file's name as it was said and, when said, the folder. Only a whole
/// request for one file: "Datei" or an extension is in it. Anything else
/// stays a task for the model. Speech recognition writes "Hallo Welt.Text",
/// "Hallo Welt-Textdatei", "HalloWelt.text" (19.12.2026): `find` copes.
pub fn parse(text: &str) -> Option<(String, Option<&'static str>)> {
    let t = text.trim().trim_end_matches(['.', '!', '?']).trim();
    let t = t.strip_suffix(" bitte").unwrap_or(t);
    // Lower-casing keeps the byte length of the German letters used here.
    let mut t = t;
    let mut place = None;
    // "Gehe zum Desktop und lösche …"
    if let Some((first, rest)) = t.split_once(" und ") {
        let first = first.to_lowercase();
        if let Some((_, dir)) = PLACES.iter().find(|(said, _)| {
            [
                "gehe zum ",
                "geh zum ",
                "gehe auf den ",
                "geh auf den ",
                "gehe zu ",
                "geh zu ",
            ]
            .iter()
            .any(|g| first == format!("{g}{said}"))
        }) {
            place = Some(*dir);
            t = rest;
        }
    }
    let low = t.to_lowercase();
    if low.len() != t.len() {
        return None;
    }
    let start = [
        "bitte lösche ",
        "bitte lösch ",
        "lösche bitte ",
        "lösch bitte ",
        "lösche ",
        "lösch ",
    ]
    .iter()
    .find(|l| low.starts_with(*l))
    .map(|l| l.len());
    let t = match start {
        Some(n) => t.get(n..)?,
        // "Die Datei einkauf.txt löschen"
        None => t.get(..low.strip_suffix(" löschen")?.len())?,
    };
    let low = t.to_lowercase();
    let (article, is_file) = [
        ("die datei ", true),
        ("die textdatei ", true),
        ("die ", false),
        ("das ", false),
        ("den ", false),
    ]
    .into_iter()
    .find(|(a, _)| low.starts_with(a))?;
    let mut is_file = is_file;
    let mut name = t.get(article.len()..)?.trim().to_string();
    for (said, dir) in PLACES {
        for pre in [
            "auf dem",
            "vom",
            "von dem",
            "in",
            "im",
            "im ordner",
            "aus",
            "aus dem ordner",
            "in den",
            "aus den",
        ] {
            let tail = format!(" {pre} {said}");
            if name.to_lowercase().ends_with(&tail) {
                name.truncate(name.len() - tail.len());
                place = Some(dir);
            }
        }
    }
    for (tail, ext) in [
        ("textdatei", ".txt"),
        ("pdf-datei", ".pdf"),
        ("pdf datei", ".pdf"),
        ("datei", ""),
    ] {
        let low = name.to_lowercase();
        if low.ends_with(&format!(" {tail}")) || low.ends_with(&format!("-{tail}")) {
            name.truncate(name.len() - tail.len() - 1);
            if Path::new(&name).extension().is_none() {
                name.push_str(ext);
            }
            is_file = true;
            break;
        }
    }
    let name = name
        .replace(" punkt ", ".")
        .replace(" Punkt ", ".")
        .replace(". ", ".")
        .trim_matches(['"', '„', '“', ' '])
        .to_string();
    let plain = !name.is_empty()
        && !name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
        && !name.contains(" und ")
        && (is_file || has_extension(&name));
    plain.then_some((name, place))
}

/// Whether the name ends in an extension ("x.txt", "x.text").
pub fn has_extension(name: &str) -> bool {
    Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| (1..=5).contains(&e.len()) && e.chars().all(|c| c.is_ascii_alphanumeric()))
}

/// Letters and digits of the name, and its extension as files carry it.
fn sounds(name: &str) -> (String, Option<String>) {
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) if has_extension(name) => (s, Some(e.to_lowercase())),
        _ => (name, None),
    };
    let ext = ext.map(|e| match e.as_str() {
        "text" => "txt".into(),
        "jpeg" => "jpg".into(),
        "word" => "docx".into(),
        "excel" => "xlsx".into(),
        _ => e,
    });
    let stem = stem.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect();
    (stem, ext)
}

/// Files called `name` in `dir`, or in all the places. By the exact name;
/// when there is none, by how it sounds (no spaces or hyphens, "text" for
/// txt, any extension when none was said). The question names the full path.
pub fn find(home: &Path, name: &str, dir: Option<&str>) -> Vec<PathBuf> {
    let dirs = dir.map_or_else(|| vec!["Desktop", "Downloads", "Documents"], |d| vec![d]);
    let files: Vec<(String, PathBuf)> = dirs
        .iter()
        .filter_map(|d| std::fs::read_dir(home.join(d)).ok())
        .flat_map(|entries| entries.flatten())
        .map(|e| (e.file_name().to_string_lossy().into_owned(), e.path()))
        .filter(|(_, p)| p.is_file())
        .collect();
    let pick = |same: &dyn Fn(&str) -> bool| -> Vec<PathBuf> {
        files.iter().filter(|(n, _)| same(n)).map(|(_, p)| p.clone()).collect()
    };
    let exact = pick(&|n| n.to_lowercase() == name.to_lowercase());
    if !exact.is_empty() {
        return exact;
    }
    let (stem, ext) = sounds(name);
    if stem.is_empty() {
        return Vec::new();
    }
    pick(&|n| {
        let (s, e) = sounds(n);
        s == stem && (ext.is_none() || ext == e)
    })
}

/// Into the recycle bin, never for good: Windows asks itself when a file
/// does not fit into it.
pub fn trash(path: &Path) -> Result<(), String> {
    let mut from: Vec<u16> = path.to_string_lossy().encode_utf16().collect();
    from.extend([0, 0]);
    let mut op = SHFILEOPSTRUCTW {
        wFunc: FO_DELETE,
        pFrom: PCWSTR(from.as_ptr()),
        fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI | FOF_WANTNUKEWARNING).0 as u16,
        ..Default::default()
    };
    // SAFETY: `from` is double NUL-terminated and outlives the call.
    let r = unsafe { SHFileOperationW(&mut op) };
    if r == 0 && !op.fAnyOperationsAborted.as_bool() && !path.exists() {
        Ok(())
    } else {
        Err(format!("Windows hat das Löschen abgelehnt (Code {r})"))
    }
}

/// Files in the recycle bin.
pub fn bin_count() -> Option<i64> {
    let mut info = SHQUERYRBINFO {
        cbSize: std::mem::size_of::<SHQUERYRBINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: a sized struct; no path means every drive's bin.
    unsafe { SHQueryRecycleBinW(PCWSTR::null(), &mut info) }.ok()?;
    Some(info.i64NumItems)
}

/// Empties it for good. Only after the user clicked "Ja".
pub fn empty_bin() -> Result<(), String> {
    // SAFETY: no window, no path (every drive); Windows asks nothing again.
    unsafe {
        SHEmptyRecycleBinW(
            None,
            PCWSTR::null(),
            SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI | SHERB_NOSOUND,
        )
    }
    .map_err(|e| e.message())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_named_file_and_nothing_else() {
        let p = |t: &str| parse(t);
        assert_eq!(
            p("Lösch die Datei einkauf.txt auf dem Desktop"),
            Some(("einkauf.txt".into(), Some("Desktop")))
        );
        assert_eq!(
            p("Lösche die Datei Rechnung 12.pdf aus dem Ordner Downloads."),
            Some(("Rechnung 12.pdf".into(), Some("Downloads")))
        );
        assert_eq!(
            p("lösch die datei einkauf punkt txt"),
            Some(("einkauf.txt".into(), None))
        );
        // As speech recognition wrote it on 19.12.2026.
        for (t, name, place) in [
            (
                "Lösche die Hallo Welt.Text auf dem Desktop.",
                "Hallo Welt.Text",
                Some("Desktop"),
            ),
            ("Die Datei HalloWelt.text löschen.", "HalloWelt.text", None),
            (
                "gehe zum Desktop und lösche die Datei halloWelt.text.",
                "halloWelt.text",
                Some("Desktop"),
            ),
            (
                "Lösche die Hallo Welt-Textdatei auf dem Desktop.",
                "Hallo Welt.txt",
                Some("Desktop"),
            ),
            ("Lösch die Datei einkauf auf dem Desktop", "einkauf", Some("Desktop")),
        ] {
            assert_eq!(p(t), Some((name.into(), place)), "{t}");
        }
        for t in [
            "Lösch die Datei",
            "Lösch die Dateien auf dem Desktop",
            "Lösch die Datei *.txt auf dem Desktop",
            "Lösch die Datei ..\\x.txt",
            "Lösch die Datei a.txt und b.txt",
            "Lösch die letzte Zeile",
            "Lösche das Wort Hallo",
            "Lösch die Mail Test",
        ] {
            assert_eq!(p(t), None, "{t}");
        }
    }

    #[test]
    fn finds_by_name_or_by_its_sound() {
        let home = std::env::temp_dir().join(format!("windive-trash-{}", std::process::id()));
        for d in ["Desktop", "Downloads"] {
            std::fs::create_dir_all(home.join(d)).unwrap();
            std::fs::write(home.join(d).join("Test.txt"), b"x").unwrap();
        }
        std::fs::write(home.join("Desktop").join("test.txt.bak"), b"x").unwrap();
        assert_eq!(find(&home, "test.txt", Some("Desktop")).len(), 1);
        assert_eq!(find(&home, "test.txt", None).len(), 2);
        assert!(find(&home, "tes.txt", None).is_empty());
        std::fs::write(home.join("Desktop").join("Hallo Welt.txt"), b"x").unwrap();
        for said in ["Hallo Welt.Text", "HalloWelt.text", "Hallo-Welt.txt", "hallo welt"] {
            assert_eq!(find(&home, said, None).len(), 1, "{said}");
        }
        assert!(find(&home, "Hallo Welt.pdf", None).is_empty());
        assert!(find(&home, "Hallo", None).is_empty());
        let _ = std::fs::remove_dir_all(&home);
    }
}
