//! docs/FEATURES.md against the scenes that record its pictures
//! (docker/demo/scenes/*.tape) and the pictures themselves
//! (docs/assets/features/, written by `just demo`): no picture without a
//! scene, no scene picture the document leaves out, no link into nowhere.
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

/// Every `<after>...<until>` in `text`: the part between the two.
fn between<'a>(text: &'a str, after: &str, until: char) -> Vec<&'a str> {
    text.split(after)
        .skip(1)
        .filter_map(|rest| rest.split(until).next())
        .collect()
}

#[test]
fn features_document_matches_scenes_and_pictures() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let doc = fs::read_to_string(root.join("docs/FEATURES.md")).unwrap();

    let named: BTreeSet<String> = between(&doc, "src=\"assets/features/", '"')
        .into_iter()
        .map(String::from)
        .collect();
    let mut taken = BTreeSet::new();
    for entry in fs::read_dir(root.join("docker/demo/scenes")).unwrap() {
        let tape = fs::read_to_string(entry.unwrap().path()).unwrap();
        for line in tape.lines() {
            if let Some(file) = line.strip_prefix("Screenshot ") {
                assert!(taken.insert(file.trim().to_string()), "{file}: taken twice");
            }
        }
    }
    assert_eq!(
        named, taken,
        "pictures in docs/FEATURES.md vs Screenshot lines of the scenes"
    );
    for file in &named {
        assert!(
            root.join("docs/assets/features").join(file).is_file(),
            "docs/assets/features/{file} is missing: just demo"
        );
    }

    // links: the file exists, and a README anchor is one of its headings
    let readme = fs::read_to_string(root.join("README.md")).unwrap();
    let anchors: BTreeSet<String> = readme
        .lines()
        .filter_map(|l| l.strip_prefix('#'))
        .map(|l| {
            l.trim_start_matches('#')
                .trim()
                .to_lowercase()
                .chars()
                .filter(|c| c.is_alphanumeric() || *c == ' ' || *c == '-' || *c == '_')
                .map(|c| if c == ' ' { '-' } else { c })
                .collect()
        })
        .collect();
    for link in between(&doc, "](", ')') {
        let (file, anchor) = link.split_once('#').unwrap_or((link, ""));
        assert!(
            root.join("docs").join(file).exists(),
            "{link}: no such file"
        );
        if file == "../README.md" && !anchor.is_empty() {
            assert!(
                anchors.contains(anchor),
                "{link}: no such heading in README.md"
            );
        }
    }
}
