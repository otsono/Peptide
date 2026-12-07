//! the trail plugin's two halves state the same settings: every setting, what it starts as and
//! what each mode changes are written once in each half's TrailController, and this holds them to
//! the same text. a change to one that is not made to the other fails here.

use std::path::Path;

/// the settings part of a TrailController: from `settingsFor` to the end of `modeChanges`, with what
/// only the language changes taken out (types, `public static`, the default boxes' names)
fn settings_part(text: &str) -> Vec<String> {
    let start = text.find("function settingsFor(").expect("a TrailController states settingsFor");
    let rest = &text[start..];
    let modes = rest.find("function modeChanges(").expect("a TrailController states modeChanges");
    // (modeChanges ends at the first line at its own depth that closes it)
    let line_start = text[..start + modes].rfind('\n').map_or(0, |i| i + 1);
    let line = &text[line_start..start + modes];
    let indent = &line[..line.len() - line.trim_start().len()];
    let close = format!("\n{indent}}}");
    let end = modes + rest[modes..].find(&close).expect("modeChanges closes");
    rest[..end].lines().map(|l| plain(l.trim())).filter(|l| !l.is_empty()).collect()
}

fn plain(line: &str) -> String {
    let l = line.replace("public static function ", "function ")
        .replace("FRONT_BOX", "CollisionBoxType.CUSTOMB").replace("BACK_BOX", "CollisionBoxType.CUSTOMA");
    // a type after a name (`var sword:Boolean`, `(asked:*, mode:*):Object`)
    let mut out = String::with_capacity(l.len());
    let b: Vec<char> = l.chars().collect();
    let mut i = 0;
    let mut in_text = None;
    while i < b.len() {
        let c = b[i];
        if let Some(q) = in_text { out.push(c); if c == q { in_text = None; } i += 1; continue; }
        if c == '"' || c == '\'' { in_text = Some(c); out.push(c); i += 1; continue; }
        if c == ':' && i > 0 && (b[i - 1].is_alphanumeric() || b[i - 1] == ')' || b[i - 1] == '_') {
            let mut j = i + 1;
            if j < b.len() && (b[j] == '*' || b[j].is_ascii_uppercase()) {
                while j < b.len() && (b[j].is_alphanumeric() || b[j] == '*' || b[j] == '.' || b[j] == '<' || b[j] == '>') { j += 1; }
                i = j;
                continue;
            }
        }
        out.push(c);
        i += 1;
    }
    out
}

#[test]
fn both_halves_state_the_same_settings_and_modes() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("plugins/trail");
    let hx = std::fs::read_to_string(root.join("fraymakers/scripts/TrailController.hx")).unwrap();
    let as3 = std::fs::read_to_string(root.join("ssf2/peptide/trail/TrailController.as")).unwrap();
    let (a, b) = (settings_part(&hx), settings_part(&as3));
    for (n, (x, y)) in a.iter().zip(&b).enumerate() {
        assert_eq!(x, y, "line {} of the settings differs between TrailController.hx and TrailController.as", n + 1);
    }
    assert_eq!(a.len(), b.len(), "TrailController.hx and TrailController.as state a different number of settings lines");
}
