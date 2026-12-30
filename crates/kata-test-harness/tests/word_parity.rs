//! Keeps `docs/10-word-parity-check.md` true: what it names has to exist, and its sums must be right.
use std::collections::BTreeMap;
use std::path::Path;

use kata_ui::overlays::all_palette_commands;

fn read(path: &str) -> String {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    std::fs::read_to_string(root.join(path)).unwrap()
}

#[test]
fn the_comparison_with_word_is_true() {
    let doc = read("docs/10-word-parity-check.md");
    let commands: Vec<&str> = all_palette_commands()
        .iter()
        .map(|c| c.title.trim())
        .collect();
    // Buttons have no list of their own; their labels are in the code that draws them.
    let places = [
        "ribbon/tabs",
        "ribbon/objects",
        "ribbon/tools",
        "gallery",
        "gallery/menus",
        "widgets",
        "overlays",
        "forms/text",
        "forms/page",
        "forms/styles",
        "forms/lists",
        "forms/edit",
    ];
    let code = places.map(|p| read(&format!("crates/kata-ui/src/{p}.rs")));
    let buttons = code.concat();
    let exists = |name: &str| commands.contains(&name) || buttons.contains(&format!("\"{name}\""));

    let mut area = String::new();
    let mut counts: BTreeMap<String, [usize; 3]> = BTreeMap::new();
    let mut sums: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    let mut unknown = Vec::new();
    for line in doc.lines() {
        if let Some(title) = line.strip_prefix("## ") {
            area = title.to_string();
        }
        let cells: Vec<&str> = line.trim_matches('|').split(" | ").map(str::trim).collect();
        let is_row = line.starts_with("| ");
        if is_row && area.is_empty() && cells.len() == 5 && cells[0] != "Area" {
            let numbers = cells[1..]
                .iter()
                .map(|n| n.trim_matches('*').parse().unwrap());
            sums.insert(cells[0].trim_matches('*').to_string(), numbers.collect());
        }
        if !is_row || area.is_empty() || cells[0] == "Group" {
            continue;
        }
        assert!(cells.len() >= 3, "{line}");
        let kind = ["yes", "partly", "no"].iter().position(|k| *k == cells[2]);
        let kind = kind.unwrap_or_else(|| panic!("{line}"));
        counts.entry(area.clone()).or_default()[kind] += 1;
        let place = cells.get(3).copied().unwrap_or("");
        assert!(kind != 1 || !place.is_empty(), "says too little: {line}");
        let names = place.split('`').skip(1).step_by(2);
        unknown.extend(names.filter(|n| !exists(n)).map(|n| format!("{n}: {line}")));
    }
    assert!(
        unknown.is_empty(),
        "no such command or button:\n{}",
        unknown.join("\n")
    );
    let mut all = [0; 3];
    for (area, count) in &counts {
        let sum = count.iter().sum::<usize>();
        assert_eq!(sums[area], [count[0], count[1], count[2], sum], "{area}");
        for (total, n) in all.iter_mut().zip(count) {
            *total += n;
        }
    }
    assert_eq!(sums.len(), counts.len() + 1);
    assert_eq!(sums["All"][..3], all);
}
