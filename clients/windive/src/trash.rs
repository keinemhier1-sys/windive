//! "Lösch die Datei einkauf.txt auf dem Desktop": the file by its exact name,
//! a question that names it, then the recycle bin. No model and no mouse:
//! the model took a desktop icon behind a folder window for the file and was
//! about to press Delete on whatever was selected (19.12.2026).

use std::path::{Path, PathBuf};

use windows::Win32::UI::Shell::{
    FO_DELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FOF_WANTNUKEWARNING, SHFILEOPSTRUCTW,
    SHFileOperationW,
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

/// The file name and, when said, the folder. Only a whole request for one
/// file with its extension; anything else stays a task for the model.
pub fn parse(text: &str) -> Option<(String, Option<&'static str>)> {
    let t = text.trim().trim_end_matches(['.', '!', '?']).trim();
    let t = t.strip_suffix(" bitte").unwrap_or(t);
    let low = t.to_lowercase();
    let lead = [
        "lösche die datei ",
        "lösch die datei ",
        "lösche bitte die datei ",
        "lösch bitte die datei ",
        "bitte lösche die datei ",
        "bitte lösch die datei ",
    ]
    .iter()
    .find(|l| low.starts_with(*l))?;
    // Lower-casing keeps the byte length of the German letters used here.
    let mut name = t.get(lead.len()..)?.trim().to_string();
    let mut place = None;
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
    let name = name
        .replace(" punkt ", ".")
        .trim_matches(['"', '„', '“', ' '])
        .to_string();
    let plain = !name.is_empty()
        && !name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
        && !name.contains(" und ")
        && Path::new(&name).extension().is_some();
    plain.then_some((name, place))
}

/// Files called `name` in `dir`, or in all the places.
pub fn find(home: &Path, name: &str, dir: Option<&str>) -> Vec<PathBuf> {
    let dirs = dir.map_or_else(|| vec!["Desktop", "Downloads", "Documents"], |d| vec![d]);
    dirs.iter()
        .filter_map(|d| std::fs::read_dir(home.join(d)).ok())
        .flat_map(|entries| entries.flatten())
        .filter(|e| e.file_name().to_string_lossy().to_lowercase() == name.to_lowercase())
        .map(|e| e.path())
        .filter(|p| p.is_file())
        .collect()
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
        for t in [
            "Lösch die Datei",
            "Lösch die Dateien auf dem Desktop",
            "Lösch die Datei *.txt auf dem Desktop",
            "Lösch die Datei ..\\x.txt",
            "Lösch die Datei a.txt und b.txt",
            "Lösch die Datei einkauf auf dem Desktop",
            "Lösch die Mail Test",
        ] {
            assert_eq!(p(t), None, "{t}");
        }
    }

    #[test]
    fn finds_by_exact_name_only() {
        let home = std::env::temp_dir().join(format!("windive-trash-{}", std::process::id()));
        for d in ["Desktop", "Downloads"] {
            std::fs::create_dir_all(home.join(d)).unwrap();
            std::fs::write(home.join(d).join("Test.txt"), b"x").unwrap();
        }
        std::fs::write(home.join("Desktop").join("test.txt.bak"), b"x").unwrap();
        assert_eq!(find(&home, "test.txt", Some("Desktop")).len(), 1);
        assert_eq!(find(&home, "test.txt", None).len(), 2);
        assert!(find(&home, "tes.txt", None).is_empty());
        let _ = std::fs::remove_dir_all(&home);
    }
}
