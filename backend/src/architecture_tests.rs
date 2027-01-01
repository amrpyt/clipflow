//! Layering rules. A failure here means code landed in the wrong place:
//! see `docs/ARCHITECTURE.md`.

use std::path::{Path, PathBuf};

/// (folder, what its production code must not import)
const RULES: &[(&str, &[&str])] = &[
    (
        "domain",
        &["adapters", "api", "desktop", "ports", "services"],
    ),
    ("ports", &["adapters", "api", "desktop", "services"]),
    ("adapters", &["api", "desktop", "services"]),
    ("services", &["api", "desktop"]),
];

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).expect("source folder") {
        let path = entry.expect("source entry").path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            out.push(path);
        }
    }
}

#[test]
fn layers_only_import_inwards() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut broken = Vec::new();
    for (folder, forbidden) in RULES {
        let mut files = Vec::new();
        rust_files(&src.join(folder), &mut files);
        assert!(!files.is_empty(), "{folder} has no source files");
        for file in files {
            let text = std::fs::read_to_string(&file).expect("source file");
            // A Windows checkout may end lines with CRLF.
            let text = text.replace("\r\n", "\n");
            // Tests may wire real adapters into domain code.
            let production = text.split("#[cfg(test)]\nmod ").next().unwrap_or_default();
            // A grouped import would slip past the check below.
            if production.contains("crate::{") {
                broken.push(format!(
                    "{}: import one crate path per line",
                    file.display()
                ));
            }
            for target in *forbidden {
                if production.contains(&format!("crate::{target}::")) {
                    broken.push(format!("{} imports crate::{target}", file.display()));
                }
            }
        }
    }
    assert!(broken.is_empty(), "{}", broken.join("\n"));
}
