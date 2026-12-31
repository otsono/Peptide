use super::*;

/// the text with every comment blanked out, byte for byte, so a place found in it is the same
/// place in the text itself.
pub(super) fn blank_comments(text: &str) -> String {
    let b = text.as_bytes();
    let mut out = b.to_vec();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c == b'"' || c == b'\'' {
            i += 1;
            while i < b.len() && b[i] != c { if b[i] == b'\\' { i += 1; } i += 1; }
            i += 1;
        } else if c == b'/' && b.get(i + 1) == Some(&b'/') {
            while i < b.len() && b[i] != b'\n' { out[i] = b' '; i += 1; }
        } else if c == b'/' && b.get(i + 1) == Some(&b'*') {
            while i < b.len() && !(b[i] == b'*' && b.get(i + 1) == Some(&b'/')) { if b[i] != b'\n' { out[i] = b' '; } i += 1; }
            for slot in out.iter_mut().take(i + 2).skip(i) { *slot = b' '; }
            i += 2;
        } else { i += 1; }
    }
    String::from_utf8(out).unwrap_or_else(|_| text.to_string())
}

/// the script with one more entry at the end of its trail list, set out like the entries
/// already there. None when the list is not found.
fn with_entry_added(text: &str, entry: &str) -> Option<String> {
    let code = blank_comments(text);
    let at = code.find("exports.trails")?;
    let open = at + code[at..].find('[')?;
    if code[at + "exports.trails".len()..open].trim() != "=" { return None; }
    with_item_added(text, &code, open, entry)
}

/// the text with one more item at the end of the list whose bracket is at `open`
pub(super) fn with_item_added(text: &str, code: &str, open: usize, entry: &str) -> Option<String> {
    let close = open + bracketed(code, open)?.len() - 1;
    // after the last thing written in the list (an entry, or the bracket of an empty list)
    let last = code[..close].rfind(|c: char| !c.is_whitespace())?;
    let line = &text[text[..last].rfind('\n').map_or(0, |n| n + 1)..];
    let indent: String = if last == open { "\t\t".into() } else { line.chars().take_while(|c| *c == ' ' || *c == '\t').collect() };
    let lead = if last == open || code.as_bytes()[last] == b',' { "" } else { "," };
    Some(format!("{}{lead}\n{indent}{entry}{}", &text[..=last], &text[last + 1..]))
}

/// where `<name> = [ ... ]` (or `{ ... }`, by `open`) is written: its brackets and what is between them
fn span_of(code: &str, name: &str, open: char) -> Option<(usize, usize)> {
    code.match_indices(name).find_map(|(at, _)| {
        let from = at + name.len() + code[at + name.len()..].find(open)?;
        if code[at + name.len()..from].trim() != "=" { return None; }
        Some((from, from + bracketed(code, from)?.len()))
    })
}
pub(super) fn looks_span(text: &str) -> Option<(usize, usize)> { span_of(&blank_comments(text), "exports.trailLooks", '[') }
/// (the settings every trail starts from)
pub(super) fn defaults_span(text: &str) -> Option<(usize, usize)> { span_of(&blank_comments(text), "exports.trailDefaults", '{') }

/// the objects of the list assigned to `name`, each just as the script writes it
pub(super) fn items(text: &str, name: &str) -> Vec<String> {
    let code = blank_comments(text);
    let Some((from, to)) = span_of(&code, name, '[') else { return Vec::new() };
    let (mut out, mut i, mut fresh) = (Vec::new(), from + 1, true);
    while i < to - 1 {
        let c = code.as_bytes()[i];
        if matches!(c, b'{' | b'[' | b'(') {
            let Some(part) = bracketed(&code, i) else { break };
            if fresh && c == b'{' { out.push(text[i..i + part.len()].to_string()); }
            i += part.len();
            fresh = false;
            continue;
        }
        if c == b',' { fresh = true } else if !c.is_ascii_whitespace() { fresh = false }
        i += 1;
    }
    out
}
/// whether they can be written: they are there as an object, or not there at all
pub(super) fn defaults_can(text: &str) -> bool { defaults_span(text).is_some() || !blank_comments(text).contains("exports.trailDefaults") }

/// the looks as the page changed them from `was` to `looks`, put into the ones the script lists by now: a look written
/// in the script since then stays
fn looks_into(now: &str, was: &str, looks: &str) -> Option<String> {
    let list = |t: &str| -> Vec<(Option<String>, String)> {
        list_after(&blank_comments(&format!("exports.trailLooks = {t}")), "exports.trailLooks").unwrap_or_default().into_iter()
            .map(|l| (fields(&l).iter().find(|(k, _)| k == "name").map(|(_, v)| unquote(v)), l.trim().to_string())).collect()
    };
    let (before, after) = (list(was), list(looks));
    let mut out = now.to_string();
    for (name, _) in before.iter().filter(|b| !after.iter().any(|a| a.0 == b.0)) {
        if let Some((_, text)) = list(&out).iter().find(|l| l.0 == *name) { out = with_entry_removed(&out, text)?; }
    }
    for (name, look) in after.iter().filter(|a| !before.contains(a)) {
        out = match list(&out).iter().find(|l| l.0 == *name) {
            Some((_, text)) => if out.matches(text.as_str()).count() == 1 { out.replacen(text.as_str(), look, 1) } else { return None },
            None => with_item_added(&out, &blank_comments(&out), 0, look)?,
        };
    }
    Some(out)
}

/// the script with its own looks written as `looks`, on the line before its trail list where it has none yet
pub(super) fn with_looks(text: &str, looks: &str) -> Option<String> {
    with_named(text, "trailLooks", looks_span(text), looks)
}
/// the script with `exports.<name>` written as `value`: over what is at `span`, or just before its trail list. (after it, where
/// the list is all that an `if` with no braces runs)
pub(super) fn with_named(text: &str, name: &str, span: Option<(usize, usize)>, value: &str) -> Option<String> {
    if let Some((from, to)) = span { return Some(format!("{}{value}{}", &text[..from], &text[to..])); }
    let code = blank_comments(text);
    let at = code.find("exports.trails")?;
    let line = text[..at].rfind('\n').map_or(0, |n| n + 1);
    let indent: String = text[line..].chars().take_while(|c| *c == ' ' || *c == '\t').collect();
    let start = code[line..at].rfind(|c: char| !c.is_alphanumeric() && c != '_' && c != '.').map_or(line, |n| line + n + 1);
    let set = format!("{}exports.{name} = {};", &text[start..at], value.replace('\n', &format!("\n{indent}")));
    if !matches!(code[..start].trim_end().chars().last(), None | Some(';' | '{' | '}')) {
        let mut end = span_of(&code, "exports.trails", '[')?.1;
        if code[end..].trim_start().starts_with(';') { end += code[end..].find(';')? + 1; }
        return Some(format!("{}\n{indent}{set}{}", &text[..end], &text[end..]));
    }
    if !text[line..start].trim().is_empty() { return Some(format!("{}{set} {}", &text[..start], &text[start..])); }
    Some(format!("{}{indent}{set}\n{}", &text[..line], &text[line..]))
}

/// the script with one entry of its trail list taken out, with the comma that parted it from the
/// next one (or, for the last, the one before), and its line when nothing else is left on it.
/// None unless the entry is written once.
pub(super) fn with_entry_removed(text: &str, old: &str) -> Option<String> {
    if old.is_empty() || text.matches(old).count() != 1 { return None; }
    let b = text.as_bytes();
    let (mut start, mut end) = (text.find(old)?, 0);
    end += start + old.len();
    let mut j = end;
    while j < b.len() && (b[j] == b' ' || b[j] == b'\t') { j += 1; }
    if j < b.len() && b[j] == b',' { end = j + 1; } else {
        let mut k = start;
        while k > 0 && b[k - 1].is_ascii_whitespace() { k -= 1; }
        if k > 0 && b[k - 1] == b',' { start = k - 1; }
    }
    let from = text[..start].rfind('\n').map_or(0, |n| n + 1);
    let to = text[end..].find('\n').map_or(text.len(), |n| end + n);
    if text[from..start].trim().is_empty() && text[end..to].trim().is_empty() {
        return Some(format!("{}{}", &text[..from], &text[(to + 1).min(text.len())..]));
    }
    Some(format!("{}{}", &text[..start], &text[end..]))
}

/// a collision body's own fields: where its head, foot and hips are
pub(super) const BODY_FIELDS: &[&str] = &["head", "foot", "hipWidth", "hipXOffset", "hipYOffset"];

/// the fields the editor may set, by the list they are in: only ones an entity file already
/// holds for that kind of thing, so a saved file is one the editor reads as its own.
pub(super) fn settable(list: &str, key: &str, value: &Value) -> bool {
    match (list, key) {
        ("layers", "hidden" | "locked") => value.is_boolean(),
        ("layers", "name") => value.is_string(),
        ("layers", "pluginMetadata") => value.is_object(),
        ("keyframes", "length") => value.as_u64().is_some_and(|n| n >= 1),
        ("keyframes", "code" | "name") => value.is_string(),
        ("keyframes", "tweened") => value.is_boolean(),
        ("keyframes", "tweenType") => value.as_str().is_some_and(|t| TWEENS.contains(&t)),
        ("keyframes", "pluginMetadata") => value.is_object(),
        ("symbols", "imageAsset") => value.is_string(),
        ("symbols", "x" | "y" | "scaleX" | "scaleY" | "rotation" | "pivotX" | "pivotY" | "alpha" | "head" | "foot" | "hipWidth" | "hipXOffset" | "hipYOffset") => value.is_number(),
        // a line segment's corners, two numbers each, at least two of them
        ("symbols", "points") => value.as_array().is_some_and(|a| a.len() >= 4 && a.len() % 2 == 0 && a.iter().all(Value::is_number)),
        ("symbols", "pluginMetadata") => value.is_object(),
        _ => false,
    }
}

/// where the object that holds `"$id": "<id>"` starts and ends in an entity's text.
fn object_span(text: &str, id: &str) -> Option<(usize, usize)> {
    let at = [format!("\"$id\": \"{id}\""), format!("\"$id\":\"{id}\"")].iter().find_map(|k| text.find(k.as_str()))?;
    let b = text.as_bytes();
    // the brace that opens it is the nearest one before the id that is still open at the id
    let mut open = at;
    for _ in 0..64 {
        open = text[..open].rfind('{')?;
        let (mut depth, mut i, mut at_id) = (0i32, open, -1i32);
        while i < b.len() {
            if i == at { at_id = depth; }
            match b[i] {
                b'"' => { i += 1; while i < b.len() && b[i] != b'"' { if b[i] == b'\\' { i += 1; } i += 1; } }
                b'{' | b'[' => depth += 1,
                b'}' | b']' => { depth -= 1; if depth == 0 { break; } }
                _ => {}
            }
            i += 1;
        }
        if at_id == 1 && i < b.len() { return Some((open, i + 1)); }
    }
    None
}

/// an object's text with one of its own fields set to `value` (already written as JSON): the
/// value is swapped where the field is, or the field is added at the object's end. everything
/// else in the text stays as it is.
pub(super) fn with_field(object: &str, key: &str, value: &str) -> String {
    let b = object.as_bytes();
    let (mut depth, mut i) = (0i32, 0usize);
    let name = format!("\"{key}\"");
    while i < b.len() {
        match b[i] {
            b'"' => {
                let start = i;
                i += 1;
                while i < b.len() && b[i] != b'"' { if b[i] == b'\\' { i += 1; } i += 1; }
                if depth == 1 && &object[start..=i.min(b.len() - 1)] == name.as_str() {
                    let after = &object[i + 1..];
                    if after.trim_start().starts_with(':') {
                        // the value runs from after the colon to the comma or brace that ends the field
                        let from = i + 1 + after.find(':').unwrap_or(0) + 1;
                        let from = from + object[from..].len() - object[from..].trim_start().len();
                        let (mut d, mut j) = (0i32, from);
                        while j < b.len() {
                            match b[j] {
                                b'"' => { j += 1; while j < b.len() && b[j] != b'"' { if b[j] == b'\\' { j += 1; } j += 1; } }
                                b'{' | b'[' => d += 1,
                                b'}' | b']' if d == 0 => break,
                                b'}' | b']' => d -= 1,
                                b',' if d == 0 => break,
                                _ => {}
                            }
                            j += 1;
                        }
                        let end = from + object[from..j].trim_end().len();
                        return format!("{}{value}{}", &object[..from], &object[end..]);
                    }
                }
            }
            b'{' | b'[' => depth += 1,
            b'}' | b']' => depth -= 1,
            _ => {}
        }
        i += 1;
    }
    // not there: after the last field, set out as the others are
    let close = object.rfind('}').unwrap_or(object.len());
    let last = object[..close].trim_end().len();
    let spaced = object.contains("\": ");
    let indent: String = object.find('"').map(|q| object[..q].rsplit('\n').next().unwrap_or("").to_string()).filter(|w| w.chars().all(char::is_whitespace)).unwrap_or_default();
    let lead = if object.contains('\n') { format!(",\n{indent}") } else { ",".to_string() };
    format!("{}{lead}\"{key}\":{}{value}{}", &object[..last], if spaced { " " } else { "" }, &object[last..])
}


/// where the array a top-level field of an entity holds starts (its `[`) and ends (after its `]`).
fn list_span(text: &str, key: &str) -> Option<(usize, usize)> {
    let open = text.find(&format!("\n  \"{key}\": ["))? + key.len() + 7;
    let b = text.as_bytes();
    let (mut depth, mut i) = (0i32, open);
    while i < b.len() {
        match b[i] {
            b'"' => { i += 1; while i < b.len() && b[i] != b'"' { if b[i] == b'\\' { i += 1; } i += 1; } }
            b'{' | b'[' => depth += 1,
            b'}' | b']' => { depth -= 1; if depth == 0 { return Some((open, i + 1)); } }
            _ => {}
        }
        i += 1;
    }
    None
}

/// an object as an entity writes one: two spaces a level, its fields in order of name, set in
/// by `indent`.
fn written(value: &Value, indent: &str) -> String {
    let pretty = serde_json::to_string_pretty(value).unwrap_or_default();
    pretty.lines().map(|l| format!("{indent}{l}")).collect::<Vec<_>>().join("\n")
}

/// one more object on the end of a top-level list of the entity.
fn list_push(text: &mut String, key: &str, value: &Value) -> Result<(), String> {
    let (open, end) = list_span(text, key).ok_or_else(|| format!("the entity has no list of {key}"))?;
    let inner = text[open + 1..end - 1].trim_end().len();
    let piece = written(value, "    ");
    if text[open + 1..end - 1].trim().is_empty() { text.replace_range(open..end, &format!("[\n{piece}\n  ]")); }
    else { text.insert_str(open + 1 + inner, &format!(",\n{piece}")); }
    Ok(())
}

/// one more object in a top-level list of the entity, just after the object with the id `after`.
fn list_insert_after(text: &mut String, after: &str, value: &Value) -> Result<(), String> {
    let (from, to) = object_span(text, after).ok_or_else(|| format!("nothing with the id {after} to put something after"))?;
    let indent: String = text[..from].rsplit('\n').next().unwrap_or("").chars().take_while(|c| c.is_whitespace()).collect();
    text.insert_str(to, &format!(",\n{}", written(value, &indent)));
    Ok(())
}

/// an entity's text made to hold `after` where it held `before`, by changing only what differs where it stands: objects
/// taken out of its lists, new ones put in (an animation after the one before it, the rest on the end), fields of the
/// others set. None when that cannot be done in place or does not come out as `after`, so the caller writes it afresh.
pub(super) fn entity_text_changed(text: &str, before: &Value, after: &Value) -> Option<String> {
    let mut out = text.to_string();
    let ids = |v: &Value, list: &str| -> Vec<String> { v[list].as_array().into_iter().flatten().filter_map(|o| o["$id"].as_str().map(str::to_string)).collect() };
    for list in ["animations", "layers", "keyframes", "symbols"] {
        let (was, now) = (ids(before, list), ids(after, list));
        for gone in was.iter().filter(|i| !now.contains(i)) { list_drop(&mut out, gone).ok()?; }
        let objects = after[list].as_array()?;
        for (n, o) in objects.iter().enumerate() {
            let id = o["$id"].as_str()?;
            match before[list].as_array().and_then(|a| a.iter().find(|x| x["$id"] == id)) {
                Some(old) if old == o => {}
                Some(old) => {
                    for (key, value) in o.as_object()? {
                        if old.get(key) != Some(value) { set_field(&mut out, id, key, &written(value, "").trim_start().replace('\n', "\n      ")).ok()?; }
                    }
                    if old.as_object()?.keys().any(|k| o.get(k).is_none()) { return None; }
                }
                None if list == "animations" && n > 0 => list_insert_after(&mut out, objects[n - 1]["$id"].as_str()?, o).ok()?,
                None => list_push(&mut out, list, o).ok()?,
            }
        }
    }
    (serde_json::from_str::<Value>(&out).ok()? == *after).then_some(out)
}

/// the object with this id out of the list it is in, with the comma that parted it from its neighbour.
pub(super) fn list_drop(text: &mut String, id: &str) -> Result<(), String> {
    let (from, to) = object_span(text, id).ok_or_else(|| format!("nothing with the id {id} to take out"))?;
    let start = text[..from].rfind('\n').unwrap_or(from);       // (its own line's start: the line break before it goes too)
    if text[to..].starts_with(',') { text.replace_range(start..to + 1, ""); }
    else {
        // the last of its list: the comma after the one before it has nothing to part now
        let before = text[..start].trim_end();
        let cut = if before.ends_with(',') { before.len() - 1 } else { start };
        text.replace_range(cut..to, "");
    }
    Ok(())
}

/// a list of ids as an object of the entity writes it (`at`: how far in that object's fields are).
fn id_list(ids: &[&str], at: &str) -> String {
    if ids.is_empty() { return "[]".into(); }
    format!("[\n{}\n{at}]", ids.iter().map(|i| format!("{at}  \"{i}\"")).collect::<Vec<_>>().join(",\n"))
}

pub(super) fn set_field(text: &mut String, id: &str, key: &str, value: &str) -> Result<(), String> {
    let (from, to) = object_span(text, id).ok_or_else(|| format!("nothing with the id {id} to change"))?;
    let changed = with_field(&text[from..to], key, value);
    text.replace_range(from..to, &changed);
    Ok(())
}

/// what a point layer of this kind says where the file has none to go by (the fade is a new stage's)
fn plain_point(kind: &str) -> Value {
    match kind {
        "ENTRANCE_POINT" | "RESPAWN_POINT" | "CUSTOM_BOX_A" | "CUSTOM_BOX_B" | "CUSTOM_BOX_C" => json!({ "index": 0, "pointType": kind }),
        "SHADOW_LIGHT_POINT" => json!({ "index": 0, "pointType": kind, "shadowFadeEndRadius": 1400.0, "shadowFadeStartRadius": 1200.0, "shadowLayerIds": [] }),
        _ => json!({ "pointType": kind }),
    }
}

/// one animation's layers, keyframes and symbols made to be what `shape` says:
/// `{ animation, layers: [{ id, name, type, kind, index, hidden, locked, pluginMetadata, keyframes: [{ id, length,
/// name, code, tweened, tweenType, pluginMetadata, symbol: { "$id", ... } | null }] }] }`. what the file has and the
/// shape lacks is taken out; what the shape has and the file lacks is put in, each new layer and keyframe written
/// as one of the same type already in the file is (so it carries every field its kind has) with its own tween and
/// metadata, a new symbol as the shape gives it; the lists that name them are rewritten, and a keyframe's length,
/// symbol, code or label where they differ. nothing else in the file's text changes.
pub(super) fn sync_shape(text: &mut String, shape: &Value) -> Result<(), String> {
    let entity: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    let name = shape["animation"].as_str().ok_or("a shape needs its animation's name")?;
    let anim = entity["animations"].as_array().into_iter().flatten().find(|a| a["name"] == name).ok_or_else(|| format!("there's no animation called {name}"))?;
    let by_id = |list: &str| -> BTreeMap<String, &Value> { entity[list].as_array().into_iter().flatten().filter_map(|v| v["$id"].as_str().map(|i| (i.to_string(), v))).collect() };
    let (layers, keys, syms) = (by_id("layers"), by_id("keyframes"), by_id("symbols"));
    let ids = |v: &Value| -> Vec<String> { v.as_array().into_iter().flatten().filter_map(|x| x.as_str().map(str::to_string)).collect() };
    let want: Vec<&Value> = shape["layers"].as_array().ok_or("a shape needs its layers")?.iter().collect();
    let meta = "com.fraymakers.FraymakersMetadata";
    let had_layers = ids(&anim["layers"]);
    let want_layers: Vec<&str> = want.iter().filter_map(|l| l["id"].as_str()).collect();
    if want_layers.len() != want.len() { return Err("every layer of a shape needs an id".into()); }

    // what goes: layers the shape no longer has, the keyframes of those and of kept layers that it
    // no longer has, and (below) the symbols nothing shows any more
    let mut gone_keys: Vec<String> = Vec::new();
    let mut gone_layers: Vec<String> = Vec::new();
    for id in &had_layers { if !want_layers.contains(&id.as_str()) { gone_layers.push(id.clone()); if let Some(l) = layers.get(id) { gone_keys.extend(ids(&l["keyframes"])); } } }
    let mut new_layers: Vec<Value> = Vec::new();
    let mut new_keys: Vec<Value> = Vec::new();
    let mut new_syms: Vec<Value> = Vec::new();
    let mut sets: Vec<(String, &str, String)> = Vec::new();        // (id, field, value as written)
    let mut shown: Vec<String> = Vec::new();                       // every symbol the shape shows
    for l in &want {
        let lid = l["id"].as_str().unwrap_or("");
        let ty = l["type"].as_str().unwrap_or("");
        let want_keys: Vec<&Value> = l["keyframes"].as_array().into_iter().flatten().collect();
        let key_ids: Vec<&str> = want_keys.iter().filter_map(|k| k["id"].as_str()).collect();
        if key_ids.len() != want_keys.len() { return Err("every keyframe of a shape needs an id".into()); }
        match layers.get(lid) {
            Some(have) => {
                let had = ids(&have["keyframes"]);
                for k in &had { if !key_ids.contains(&k.as_str()) { gone_keys.push(k.clone()); } }
                if had.iter().map(String::as_str).ne(key_ids.iter().copied()) { sets.push((lid.to_string(), "keyframes", id_list(&key_ids, "      "))); }
            }
            None => {
                // a layer of the same type (the same kind of box or point, if there is one) is what a new one is written as
                let kind = l["kind"].as_str();
                let of_kind = |v: &&Value| kind.is_some() && super::layer_kind(v) == kind;
                let like = entity["layers"].as_array().into_iter().flatten().filter(|v| v["type"] == ty);
                let mut made = like.clone().find(of_kind).or_else(|| like.clone().next()).cloned()
                    .unwrap_or_else(|| json!({ "hidden": false, "locked": false, "pluginMetadata": {}, "type": ty }));
                made["$id"] = json!(lid); made["name"] = l["name"].clone(); made["hidden"] = json!(l["hidden"].as_bool().unwrap_or(false)); made["locked"] = json!(l["locked"].as_bool().unwrap_or(false));
                // (what Peptide keeps on a layer is the new layer's own, not the one it is modelled on)
                if let Some(m) = made["pluginMetadata"].as_object_mut() { m.remove(ssf2_converter::image_map::META); }
                if let (Some(mine), Some(m)) = (l["pluginMetadata"].get(ssf2_converter::image_map::META).filter(|v| v.is_object()), made["pluginMetadata"].as_object_mut()) { m.insert(ssf2_converter::image_map::META.into(), mine.clone()); }
                made["keyframes"] = json!(key_ids);
                // (a frame script layer is in the language the page says, else the one it was written as)
                if let Some(lang) = l["language"].as_str() { made["language"] = json!(lang); }
                // its number among the boxes or points of its kind on this animation: the one the page gave it, else the first one free
                let number = |v: &Value| (v["type"] == ty && super::layer_kind(v) == kind).then(|| v["pluginMetadata"][meta]["index"].as_i64()).flatten();
                let made_now: Vec<i64> = new_layers.iter().filter_map(number).collect();
                let stays = |n: i64| had_layers.iter().any(|i| want_layers.contains(&i.as_str()) && layers.get(i).copied().and_then(number) == Some(n));
                let asked = want.iter().filter(|o| o["id"] != lid && o["type"] == ty && o["kind"].as_str() == kind && !o["id"].as_str().is_some_and(|i| layers.contains_key(i))).filter_map(|o| o["index"].as_i64());
                let used: Vec<i64> = had_layers.iter().filter_map(|i| layers.get(i).copied()).filter_map(number).chain(made_now.iter().copied()).chain(asked).collect();
                let index = l["index"].as_i64().filter(|n| !made_now.contains(n) && !stays(*n)).unwrap_or_else(|| (0..).find(|i| !used.contains(i)).unwrap_or(0));
                if let (Some(kind), "COLLISION_BOX") = (kind, ty) {
                    // (a box only SSF2 has is kept as the type Fraymakers has nearest it, and says which it is in what Peptide keeps)
                    let own = ssf2_converter::sprite_parser::own_box_type(kind);
                    made["pluginMetadata"] = json!({ meta: { "collisionBoxType": own.unwrap_or(kind), "index": index } });
                    if own.is_some() { made["pluginMetadata"][ssf2_converter::image_map::META] = json!({ "box": kind }); }
                }
                // a point has the fields of its kind, no more and no fewer: as the one it copies has them, else one in the file, else a plain one
                if ty == "POINT" {
                    let mut says = match kind {
                        None => json!({}),
                        Some(kind) => Some(&l["pluginMetadata"][meta]).filter(|m| m["pointType"] == kind)
                            .or_else(|| like.clone().find(of_kind).map(|v| &v["pluginMetadata"][meta])).cloned().unwrap_or_else(|| plain_point(kind)),
                    };
                    if says.get("index").is_some() { says["index"] = json!(index); }
                    made["pluginMetadata"] = if kind.is_some() { json!({ meta: says }) } else { says };
                }
                // a line segment layer the editor reads carries its segment type; a new one with none is a structure
                if ty == "LINE_SEGMENT" && made["pluginMetadata"][meta]["lineSegmentType"].is_null() {
                    made["pluginMetadata"] = json!({ meta: { "lineSegmentType": "LINE_SEGMENT_STRUCTURE" } });
                }
                new_layers.push(made);
            }
        }
        for k in want_keys {
            let kid = k["id"].as_str().unwrap_or("");
            let length = k["length"].as_u64().filter(|n| *n >= 1).ok_or("a keyframe is at least one frame long")?;
            let sym = k["symbol"]["$id"].as_str();
            if let Some(sid) = sym { shown.push(sid.to_string()); if !syms.contains_key(sid) && !new_syms.iter().any(|v| v["$id"] == sid) { new_syms.push(k["symbol"].clone()); } }
            let sym_text = sym.map(|i| format!("\"{i}\"")).unwrap_or_else(|| "null".into());
            match keys.get(kid) {
                Some(have) => {
                    if have["length"].as_u64() != Some(length) { sets.push((kid.to_string(), "length", length.to_string())); }
                    if have.get("symbol").is_some() && have["symbol"].as_str() != sym { sets.push((kid.to_string(), "symbol", sym_text)); }
                    let says = match ty { "FRAME_SCRIPT" => "code", "LABEL" => "name", _ => "" };
                    if let Some(text) = k[says].as_str().filter(|t| have[says].as_str().unwrap_or("") != *t) { sets.push((kid.to_string(), says, json!(text).to_string())); }
                }
                None => {
                    let mut made = entity["keyframes"].as_array().into_iter().flatten().find(|v| v["type"] == ty).cloned().unwrap_or_else(|| json!({ "pluginMetadata": {}, "type": ty }));
                    made["$id"] = json!(kid); made["length"] = json!(length);
                    match ty {
                        "FRAME_SCRIPT" => { made["code"] = json!(k["code"].as_str().unwrap_or("")); }
                        "LABEL" => { made["name"] = json!(k["name"].as_str().unwrap_or("")); }
                        _ => {
                            made["symbol"] = sym.map(|i| json!(i)).unwrap_or(Value::Null);
                            if fra_pack::tweens(ty) || made.get("tweened").is_some() {
                                made["tweened"] = json!(k["tweened"].as_bool().unwrap_or(false));
                                made["tweenType"] = json!(k["tweenType"].as_str().unwrap_or("LINEAR"));
                            }
                        }
                    }
                    // (what is kept on a keyframe, such as a tween's step, is the new one's own, not the one it is modelled on)
                    made["pluginMetadata"] = Some(&k["pluginMetadata"]).filter(|m| m.is_object()).cloned().unwrap_or_else(|| json!({}));
                    new_keys.push(made);
                }
            }
        }
    }
    // a symbol goes when no keyframe left in the whole file shows it
    let still: Vec<&str> = entity["keyframes"].as_array().into_iter().flatten().filter(|k| !k["$id"].as_str().is_some_and(|i| gone_keys.iter().any(|g| g == i) || want.iter().any(|l| l["keyframes"].as_array().into_iter().flatten().any(|w| w["id"] == i))))
        .filter_map(|k| k["symbol"].as_str()).collect();
    let mut gone_syms: Vec<String> = Vec::new();
    let was_shown = want.iter().flat_map(|l| l["keyframes"].as_array().into_iter().flatten()).filter_map(|w| w["id"].as_str()).filter_map(|i| keys.get(i)).filter_map(|k| k["symbol"].as_str())
        .chain(gone_keys.iter().filter_map(|i| keys.get(i)).filter_map(|k| k["symbol"].as_str()));
    for sid in was_shown { if !shown.iter().any(|s| s == sid) && !still.contains(&sid) && !gone_syms.iter().any(|g| g == sid) { gone_syms.push(sid.to_string()); } }

    for v in &new_syms { if v["type"].as_str().is_none() { return Err("a new symbol needs its type".into()); } list_push(text, "symbols", v)?; }
    for v in &new_keys { list_push(text, "keyframes", v)?; }
    for v in &new_layers { list_push(text, "layers", v)?; }
    for (id, field, value) in &sets { set_field(text, id, field, value)?; }
    if had_layers.iter().map(String::as_str).ne(want_layers.iter().copied()) {
        let aid = anim["$id"].as_str().ok_or("the animation has no id")?;
        set_field(text, aid, "layers", &id_list(&want_layers, "      "))?;
    }
    for id in gone_layers.iter().chain(gone_keys.iter()).chain(gone_syms.iter()) { list_drop(text, id)?; }
    Ok(())
}

/// changes to one entity: each `{ list, id, set: { field: value } }` sets fields of the layer,
/// keyframe or symbol with that id. the values are changed where they stand in the file's
/// text, so not one other byte of it differs (an entity is megabytes of someone's work, and a
/// file written out afresh would reorder its keys and reround its numbers).
pub(crate) fn prepare_entity(fraytools: &Path, stem: &str, changes: &[&Value]) -> Result<(PathBuf, String, String), String> {
    let dir = fraytools.parent().ok_or_else(|| "project path has no parent".to_string())?;
    let found = find_entity(&dir.join("library"), stem).ok_or_else(|| format!("there's no entity called {stem} in this project"))?;
    let path = &found;
    let mut text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    // what the entity itself says first: which palette file and which of its costumes it wears (`{ top: { paletteMap: { paletteCollection, paletteMap } } }`)
    for change in changes.iter().filter(|c| c["top"].is_object()) {
        for (key, value) in change["top"].as_object().into_iter().flatten() {
            let ok = key == "paletteMap" && value.as_object().is_some_and(|o| o.iter().all(|(k, v)| (k == "paletteCollection" || k == "paletteMap") && (v.is_string() || v.is_null())));
            if !ok { return Err(format!("{key} of an entity is not something the editor sets")); }
            let written = if value.as_object().is_some_and(|o| o.is_empty()) { "{}".to_string() } else { written(value, "  ").trim_start().to_string() };
            text = with_field(&text, key, &written);
        }
    }
    // an animation's shape next (layers, keyframes and boxes put in or taken out), then the fields
    for change in changes.iter().filter(|c| c["shape"].is_object()) {
        // (a box only SSF2 has goes in a project kept in it and no other)
        if change["shape"]["layers"].as_array().into_iter().flatten().filter_map(|l| l["kind"].as_str()).any(|k| ssf2_converter::sprite_parser::own_box_type(k).is_some()) {
            crate::native_project::require(dir, "ownBoxes").map_err(|e| e.to_string())?;
        }
        sync_shape(&mut text, &change["shape"])?;
    }
    let entity: Value = serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    for change in changes.iter().filter(|c| !c["shape"].is_object() && !c["top"].is_object()) {
        let (Some(list), Some(id), Some(set)) = (change["list"].as_str(), change["id"].as_str(), change["set"].as_object()) else { return Err("an entity change needs a list, an id and what to set".into()) };
        if !entity[list].as_array().is_some_and(|a| a.iter().any(|v| v["$id"].as_str() == Some(id))) { return Err(format!("{stem} has nothing in its {list} with the id {id}")); }
        // (a box only SSF2 has that is known by its name alone says which it is before that changes)
        if list == "layers" && set.contains_key("name") && !set.contains_key("pluginMetadata") {
            let was: Vec<Value> = entity[list].as_array().into_iter().flatten().filter(|v| v["$id"].as_str() == Some(id)).cloned().collect();
            let mut said = json!(was);
            super::say_own(&mut said, crate::native_project::own_boxes(dir).as_ref());
            if let (Some((from, to)), true) = (object_span(&text, id), ssf2_converter::box_map::own_kind(&said[0]) != ssf2_converter::box_map::own_kind(&was[0])) {
                let marked = with_field(&text[from..to], "pluginMetadata", &serde_json::to_string(&said[0]["pluginMetadata"]).map_err(|e| e.to_string())?);
                text.replace_range(from..to, &marked);
            }
        }
        for (key, value) in set {
            if !settable(list, key, value) { return Err(format!("{key} of {list} is not something the editor sets")); }
            if list == "symbols" && BODY_FIELDS.contains(&key.as_str()) { crate::native_project::require(dir, "collisionBody").map_err(|e| e.to_string())?; }
            let (from, to) = object_span(&text, id).ok_or_else(|| format!("the {list} entry {id} was not found in the file's text"))?;
            let changed = with_field(&text[from..to], key, &serde_json::to_string(value).map_err(|e| e.to_string())?);
            text.replace_range(from..to, &changed);
        }
    }
    // what is written must still be an entity, and whole: every layer, keyframe and symbol something names is there
    let after: Value = serde_json::from_str(&text).map_err(|e| format!("the change would have broken {}: {e}", path.display()))?;
    let have = |list: &str| -> std::collections::BTreeSet<&str> { after[list].as_array().into_iter().flatten().filter_map(|v| v["$id"].as_str()).collect() };
    let (layers, keys, syms) = (have("layers"), have("keyframes"), have("symbols"));
    let named = |list: &str, field: &str| -> Vec<&str> { after[list].as_array().into_iter().flatten().flat_map(|v| v[field].as_array().into_iter().flatten()).filter_map(|x| x.as_str()).collect() };
    if let Some(lost) = named("animations", "layers").into_iter().find(|i| !layers.contains(i)) { return Err(format!("the change would leave an animation naming a layer that is not there ({lost})")); }
    if let Some(lost) = named("layers", "keyframes").into_iter().find(|i| !keys.contains(i)) { return Err(format!("the change would leave a layer naming a keyframe that is not there ({lost})")); }
    if let Some(lost) = after["keyframes"].as_array().into_iter().flatten().filter_map(|k| k["symbol"].as_str()).find(|i| !syms.contains(i)) { return Err(format!("the change would leave a keyframe showing a symbol that is not there ({lost})")); }
    let rel = path.strip_prefix(dir).unwrap_or(path).display().to_string().replace('\\', "/");
    Ok((path.clone(), rel, text))
}

fn stage_non_entity_edit(fraytools: &Path, edit: &Value, staged: &mut BTreeMap<PathBuf, (String, String)>) -> Result<String, String> {
    let dir = fraytools.parent().ok_or_else(|| "project path has no parent".to_string())?;
    if let (Some(file), Some(text)) = (edit["file"].as_str(), edit["text"].as_str()) {
        // (the project's own file and its manifest are settings: each stays one object, and the manifest keeps its list of content)
        // (and so is `peptide.json`, how Peptide itself keeps the project: made where the project has none)
        if fraytools.file_name().and_then(|n| n.to_str()) == Some(file) || file == "library/manifest.json" || file == "peptide.json" {
            let mut v: Value = serde_json::from_str(text).map_err(|e| format!("the change would have broken {file}: {e}"))?;
            if !v.is_object() || (file == "library/manifest.json" && !v["content"].is_array()) { return Err(format!("the change would have broken {file}")); }
            if file == "library/manifest.json" { staged.insert(dir.join(file), (file.to_string(), text.to_string())); return Ok(file.to_string()); }
            // (Peptide's own notes are in the project file, and the page keeps the two apart: its notes
            // go into the project file as it is now, and the project file keeps the notes it has now)
            let name = fraytools.file_name().and_then(|n| n.to_str()).unwrap_or(file).to_string();
            let now: Value = staged.get(fraytools).map(|(_, t)| t.clone()).or_else(|| std::fs::read_to_string(fraytools).ok()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null);
            let notes = crate::native_project::NOTES;
            let mut text = text.to_string();
            if file == "peptide.json" {
                // (what it keeps by script goes to that script's `.meta`)
                let now_text = serde_json::to_string(&now).map_err(|e| e.to_string())?;
                let mut files = crate::native_project::notes_files(dir, v, Some(&now_text)).map_err(|e| format!("{e:#}"))?;
                text = files.remove(0).1;
                for (path, meta) in files { let rel = path.strip_prefix(dir).unwrap_or(&path).to_string_lossy().to_string(); staged.insert(path, (rel, meta)); }
            } else if now["pluginMetadata"][notes].is_object() {
                if !v["pluginMetadata"].is_object() { v["pluginMetadata"] = json!({}); }
                v["pluginMetadata"][notes] = now["pluginMetadata"][notes].clone();
                text = serde_json::to_string_pretty(&v).map_err(|e| e.to_string())?;
            }
            staged.insert(fraytools.to_path_buf(), (name, text));
            return Ok(file.to_string());
        }
        // (a palette file is the project's too: its costumes' colours are edited as its text, which must stay what it is)
        if file.ends_with(".palettes") {
            let path = library_path(dir, file)?;
            if !path.is_file() { return Err(format!("{file} isn't one of this project's palette files")); }
            serde_json::from_str::<Value>(text).map_err(|e| format!("the change would have broken {file}: {e}"))?;
            staged.insert(path, (file.to_string(), text.to_string()));
            return Ok(file.to_string());
        }
        // (a script in either language, or a data file of the library, which must stay what it is)
        let path = library_path(dir, file)?;
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
        if !path.is_file() || !["hx", "as", "json"].contains(&ext.as_str()) { return Err(format!("{file} isn't one of this project's scripts")); }
        if ext == "json" { serde_json::from_str::<Value>(text).map_err(|e| format!("the change would have broken {file}: {e}"))?; }
        staged.insert(path, (file.to_string(), text.to_string()));
        return Ok(file.to_string());
    }
    let (_, _, lister) = trail_scripts(&dir.join("library"));
    let (path, _) = lister.ok_or_else(|| "no script in this project has a trail list".to_string())?;
    let text = match staged.get(&path) {
        Some((_, t)) => t.clone(),
        None => std::fs::read_to_string(&path).map_err(|e| e.to_string())?.replace("\r\n", "\n"),
    };
    let rel = path.strip_prefix(dir).unwrap_or(&path).display().to_string().replace('\\', "/");
    if let Some(entry) = edit["add"].as_str() {
        let added = with_entry_added(&text, entry.trim()).ok_or_else(|| format!("couldn't find the trail list in {rel}, so the new trail wasn't saved"))?;
        staged.insert(path, (rel.clone(), added));
        return Ok(rel);
    }
    if let Some(looks) = edit["looks"].as_str() {
        if !looks.starts_with('[') || bracketed(&blank_comments(looks), 0).is_none_or(|b| b.len() != looks.len()) { return Err("the styles are not a list".into()); }
        // (the script may have been edited since the page read its looks, and be saved here too)
        let looks = match (looks_span(&text).map(|(a, b)| &text[a..b]), edit["was"].as_str()) {
            (Some(now), Some(was)) if now != was => looks_into(now, was, looks).ok_or_else(|| format!("the styles in {rel} were changed too, so edit them in that file"))?,
            _ => looks.to_string(),
        };
        let with = with_looks(&text, &looks).ok_or_else(|| format!("couldn't find the trail list in {rel}, so the style wasn't saved"))?;
        staged.insert(path, (rel.clone(), with));
        return Ok(rel);
    }
    if let Some(defaults) = edit["defaults"].as_str() {
        if !defaults.starts_with('{') || bracketed(&blank_comments(defaults), 0).is_none_or(|b| b.len() != defaults.len()) { return Err("the settings for every trail are not an object".into()); }
        let span = defaults_span(&text);
        if !defaults_can(&text) || span.is_some_and(|(a, b)| edit["was"].as_str().is_some_and(|was| was != &text[a..b])) { return Err(format!("trailDefaults in {rel} was changed too, so edit it in that file")); }
        let with = with_named(&text, "trailDefaults", span, defaults).ok_or_else(|| format!("couldn't find the trail list in {rel}, so the default settings weren't saved"))?;
        staged.insert(path, (rel.clone(), with));
        return Ok(rel);
    }
    if let Some(old) = edit["remove"].as_str() {
        let left = with_entry_removed(&text, old).ok_or_else(|| format!("couldn't match this trail in {rel} (it has a comment inside, or is in there twice), so remove it in that file"))?;
        staged.insert(path, (rel.clone(), left));
        return Ok(rel);
    }
    let (Some(old), Some(new)) = (edit["old"].as_str(), edit["new"].as_str()) else { return Err("Nothing to save".into()) };
    if text.matches(old).count() != 1 {
        return Err(format!("couldn't match this trail in {rel} (it has a comment inside, or is in there twice), so edit it in that file"));
    }
    staged.insert(path, (rel.clone(), text.replacen(old, new, 1)));
    Ok(rel)
}

/// writes an edit from the viewer into the project. `{ file, text }` replaces one of the
/// project's scripts whole; `{ old, new }` replaces one trail entry where the listing script
/// writes it; `{ add }` puts one more entry at the end of its list; `{ batch: [...] }` does
/// several of those, in order; `{ entity, list, id, set }` sets fields of a layer, keyframe or
/// symbol in an entity. nothing outside the project's scripts and entities is ever written.
pub fn save(fraytools: &Path, edit: &Value) -> Result<String, String> {
    crate::native_project::opened(fraytools);
    let wrote = save_staged(fraytools, edit)?;
    Ok(wrote)
}

/// the prefix of the error a save gives when a file it would write was changed on disk since the project was read
pub const CHANGED_ON_DISK: &str = "changed on disk: ";

/// what a file of the project says, as a mark of its content: the page is handed one with each text it is given, and a save
/// is refused when a file it was made over has another by then. the project file's is taken less Peptide's own notes, which
/// the page has as a document of their own (`peptide.json`). a file that is not there has an empty one.
pub(super) fn stamp_of(fraytools: &Path, rel: &str) -> String {
    let dir = fraytools.parent().unwrap_or(Path::new("."));
    if rel == "peptide.json" { return staged::hash(crate::native_project::notes_text(dir).unwrap_or_default().as_bytes()); }
    let Ok(bytes) = std::fs::read(dir.join(rel)) else { return String::new() };
    if fraytools.file_name().and_then(|n| n.to_str()) == Some(rel) {
        if let Ok(mut v) = serde_json::from_slice::<Value>(&bytes) {
            if let Some(o) = v.as_object_mut() {
                let own = o.get_mut("pluginMetadata").and_then(Value::as_object_mut);
                if own.is_some_and(|m| { m.remove(crate::native_project::NOTES); m.is_empty() }) { o.remove("pluginMetadata"); }
            }
            return staged::hash(v.to_string().as_bytes());
        }
    }
    staged::hash(&bytes)
}

/// the text with the line endings the file has on disk (the ones most of its lines have). a new file's are left as they are
fn with_endings_of(path: &Path, text: String) -> String {
    let Ok(was) = std::fs::read(path) else { return text };
    let ends = was.iter().filter(|b| **b == b'\n').count();
    if ends == 0 { return text; }
    let plain = text.replace("\r\n", "\n");
    if was.windows(2).filter(|w| w == b"\r\n").count() * 2 > ends { plain.replace('\n', "\r\n") } else { plain }
}

fn save_staged(fraytools: &Path, edit: &Value) -> Result<String, String> {
    let mut batch: Vec<&Value> = edit["batch"].as_array().map(|b| b.iter().collect()).unwrap_or_else(|| vec![edit]);
    // (Peptide's notes go into the project file as this save leaves it)
    batch.sort_by_key(|e| e["file"] == "peptide.json");
    let mut files: Vec<String> = Vec::new();
    let mut staged: BTreeMap<PathBuf, (String, String)> = BTreeMap::new();
    // changes to an entity are made together, so its file is read and validated once;
    // every file in the batch is validated before anything touches disk.
    // (a file replaced whole goes first, so a change to a trail in its list is made to the new text)
    let mut by_entity: BTreeMap<String, Vec<&Value>> = BTreeMap::new();
    for one in batch.iter().filter(|e| e["text"].is_string()).chain(batch.iter().filter(|e| !e["text"].is_string())) {
        match one["entity"].as_str() {
            Some(stem) => by_entity.entry(stem.to_string()).or_default().push(one),
            None => {
                let f = stage_non_entity_edit(fraytools, one, &mut staged)?;
                if !files.contains(&f) { files.push(f); }
            }
        }
    }
    for (stem, changes) in by_entity {
        let (path, rel, text) = prepare_entity(fraytools, &stem, &changes)?;
        staged.insert(path, (rel.clone(), text));
        if !files.contains(&rel) { files.push(rel); }
    }
    if files.is_empty() { return Err("Nothing to save".into()); }
    // a file changed by something else (FrayTools, a text editor, a sync) since the page read it is not written over
    // unasked: `read` is each file these edits were made over, with its stamp as read, and `force` writes regardless
    if edit["force"].as_bool() != Some(true) {
        let changed: Vec<&str> = edit["read"].as_object().into_iter().flatten().filter(|(rel, was)| *was != &stamp_of(fraytools, rel)).map(|(rel, _)| rel.as_str()).collect();
        if !changed.is_empty() { return Err(format!("{CHANGED_ON_DISK}{}", changed.join(", "))); }
    }
    for (path, (_, text)) in staged.iter_mut() { *text = with_endings_of(path, std::mem::take(text)); }
    let write: Vec<(&Path, &[u8])> = staged.iter().map(|(path, (_, text))| (path.as_path(), text.as_bytes())).collect();
    crate::platform::write_all_atomic(&write).map_err(|e| format!("nothing was saved. {e}"))?;
    Ok(files.join(", "))
}
