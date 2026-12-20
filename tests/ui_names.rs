//! every name the page's script uses is one it defines or one the browser has. a name that is
//! neither only fails on the screen that reaches it, so it is found here instead.

use oxc_allocator::Allocator;
use oxc_parser::Parser;
use oxc_semantic::SemanticBuilder;
use oxc_span::SourceType;

/// what the webview gives a page: add a name here when the page starts using another of its APIs
const BROWSER: &[&str] = &[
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
    let script: String = ["dock_glass.js", "project_palette.js", "editor.js", "script_editor.js", "app.js"].iter()
        .map(|f| std::fs::read_to_string(ui.join(f)).unwrap()).collect();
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
