//! every name the page's script uses is one it defines or one the browser has. a name that is
//! neither only fails on the screen that reaches it, so it is found here instead.

use oxc_allocator::Allocator;
use oxc_parser::Parser;
use oxc_semantic::SemanticBuilder;
use oxc_span::SourceType;

/// what the webview gives a page: add a name here when the page starts using another of its APIs
const BROWSER: &[&str] = &[
    "Function", "MessageChannel", "Reflect", "globalThis",
    "Array", "Audio", "Blob", "Boolean", "Date", "DeviceOrientationEvent", "Error", "Event", "Float32Array", "Image", "ImageData",
    "Int16Array", "Int32Array", "IntersectionObserver", "JSON", "Map", "Math", "MouseEvent", "MutationObserver", "NaN", "Number",
    "Object", "PointerEvent", "Promise", "Proxy", "RegExp", "ResizeObserver", "Set", "String", "Uint8Array", "Uint8ClampedArray",
    "WeakMap", "WebSocket", "arguments", "cancelAnimationFrame", "clearTimeout", "crypto", "devicePixelRatio", "document",
    "encodeURIComponent", "fetch", "getComputedStyle", "innerHeight", "innerWidth", "isFinite", "isNaN", "localStorage", "matchMedia",
    "navigator", "parseFloat", "parseInt", "performance", "requestAnimationFrame", "setInterval", "setTimeout", "undefined", "window",
];

#[test]
fn the_page_uses_no_name_it_does_not_have() {
    let ui = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/ui");
    // (the files in the order the page is built from them, as one script)
    let files = ["dock_glass.js", "look_examples.js", "project_palette.js", "editor.js", "script_editor.js", "look_wizard.js", "app.js"];
    let mut there: Vec<String> = std::fs::read_dir(&ui).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).filter(|n| n.ends_with(".js")).collect();
    let mut read = files.to_vec();
    there.sort();
    read.sort();
    assert_eq!(there, read, "the page's scripts are not the ones read here");
    let script: String = files.iter().map(|f| std::fs::read_to_string(ui.join(f)).unwrap()).collect();
    let alloc = Allocator::default();
    let parsed = Parser::new(&alloc, &script, SourceType::cjs()).parse();
    assert!(parsed.diagnostics.is_empty(), "the page's script does not parse: {:?}", parsed.diagnostics);
    let built = SemanticBuilder::new().build(&parsed.program);
    let mut unknown: Vec<String> = built.semantic.scoping().root_unresolved_references().keys()
        .map(|n| n.to_string())
        // (a name the page puts on the window itself is one it has)
        .filter(|n| !BROWSER.contains(&n.as_str()) && !script.contains(&format!("window.{n}=")) && !script.contains(&format!("window.{n} =")))
        .collect();
    unknown.sort();
    assert!(unknown.is_empty(), "names the page uses and nothing defines: {unknown:?}");
}

/// a project's scripts are run in one place, and that place is only ever sent to the sealed worker
#[test]
fn a_project_s_scripts_never_run_in_the_page() {
    let ui = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/ui");
    let app = std::fs::read_to_string(ui.join("app.js")).unwrap();
    let runs = |t: &str| t.matches("new Function").count() + t.matches(" eval(").count() + t.matches("=eval(").count();
    let all: usize = std::fs::read_dir(&ui).unwrap().flatten().filter(|e| e.path().extension().is_some_and(|x| x == "js"))
        .map(|e| runs(&std::fs::read_to_string(e.path()).unwrap())).sum();
    let world = &app[app.find("function trailWorld(").unwrap()..];
    assert_eq!((all, runs(&world[..world.find("\n  }\n").unwrap()])), (1, 1), "text is run as code outside trailWorld");
    // (what plays a trail is named by the worker's text and by the worker, and called by nothing else)
    assert_eq!((app.matches("trailWorld(").count(), app.matches("trailSim(").count()), (2, 2), "trailWorld or trailSim is called from the page");
    assert!(app.contains("setAttribute(\"sandbox\", \"allow-scripts\")") && app.contains("default-src 'none'"), "the worker's frame is not sealed");
}

/// Validate reads scripts that are not open: the first thing the game would stop at, with its line, and nothing for one that reads
#[test]
fn a_script_that_is_not_open_is_read_for_mistakes() {
    let src = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/ui/script_editor.js")).unwrap();
    let part = |from: &str, to: &str| { let a = src.find(from).expect(from); &src[a..a + src[a..].find(to).expect(to)] };
    let js = format!("const TRAIL={{}};\n{}\n{}\nHX.api={{ types:{{}}, vars:{{}} }}; HX.lang='as3';\n\
        for(const t of ['function initialize( {{', 'var a = 1;\\nvar b = (2;\\n', 'var x = 1;\\nif(x > 0) {{ x = 2; }}\\nvar final_ = {{ a: 1 }};\\n', '{{ hitbox0: {{ damage: .5, angle: 4.0e2 }} }}', 'for(i in 0...5) {{ a = -.25; }}', '']) console.log(JSON.stringify(hxErrorIn(t)));\n\
        console.log(HX.lang, !!HX.api);", part("  const HX = {", "  // what the game itself has reported"), part("  // the text as pieces:", "  // ── the editor's own parts"));
    let said = test_content::node::run(["-e", &js]);
    let lines: Vec<&str> = said.lines().collect();
    assert!(lines[0].starts_with("{\"line\":1,") && lines[1].starts_with("{\"line\":2,"), "{said}");
    assert_eq!(lines[2..], ["null", "null", "null", "null", "as3 true"], "{said}");
}
