  // ── FIELDS. a script that is one object and nothing else (a stats file, a trail's entry) can be worked on as fields
  // instead of text: each thing it sets, with its value. only what the script itself says is listed (what it leaves to the
  // game or to a trail's mode is not there until it is added), every field can be taken out, and a value typed here is
  // put into the script's own text where the old one was, so comments and layout stay as they are
  const FX = { fold:{}, view:{} };
  function fxParse(text){           // the object the text is: { open, close, fields: [{ key, ks, vs, ve, comma, obj }] }, or null if it is not just that
    const T=hxLex(text).toks.filter(t=>t.t!=="com"); let p=0; const is=(i, v)=>!!T[i]&&T[i].t==="p"&&T[i].v===v;
    if(!is(0, "{")) return null;
    function obj(){
      const open=T[p++], fields=[];
      while(p<T.length&&!is(p, "}")){
        const k=T[p]; if((k.t!=="id"&&k.t!=="str"&&k.t!=="kw")||!is(p+1, ":")||!T[p+2]) return null; p+=2;
        const vs=T[p].s; let child=null, d=0;
        if(is(p, "{")){ const back=p, c=obj(); if(c&&(is(p, ",")||is(p, "}"))) child=c; else p=back; }
        if(!child) for(;p<T.length;p++){ const t=T[p]; if(t.t!=="p") continue; if(t.v==="("||t.v==="["||t.v==="{") d++; else if(t.v===")"||t.v==="]"||t.v==="}"){ if(!d) break; d--; } else if(t.v===","&&!d) break; }
        if(p>=T.length) return null; const ve=T[p-1].e; let comma=0; if(is(p, ",")){ comma=T[p].e; p++; }
        fields.push({ key:k.t==="str"?k.v.slice(1, -1):k.v, ks:k.s, vs:vs, ve:ve, comma:comma, obj:child });
      }
      if(!is(p, "}")) return null; const close=T[p++]; return { open:open.s, close:close.s, end:close.e, fields:fields };
    }
    const root=obj(); if(!root) return null; while(is(p, ";")) p++; return p>=T.length?root:null;
  }
  function fxAt(root, path){ let o=root; for(let i=0;i<path.length&&o;i++){ const f=o.fields.find(x=>x.key===path[i]); o=f?f.obj:null; } return o; }
  function fxField(root, path){ const o=fxAt(root, path.slice(0, -1)); return o?o.fields.find(x=>x.key===path[path.length-1])||null:null; }
  function fxSetText(text, path, value){ const f=fxField(fxParse(text), path); return f?text.slice(0, f.vs)+value+text.slice(f.ve):text; }
  function fxRemoveText(text, path){
    const o=fxAt(fxParse(text), path.slice(0, -1)); if(!o) return text; const i=o.fields.findIndex(x=>x.key===path[path.length-1]); if(i<0) return text; const f=o.fields[i];
    let a=f.ks, b=f.comma||f.ve, out=text;
    // (its whole line goes with it, if nothing else is on that line)
    let la=a; while(la>0&&(out[la-1]===" "||out[la-1]==="\t")) la--; let lb=b; while(lb<out.length&&(out[lb]===" "||out[lb]==="\t")) lb++;
    if((la===0||out[la-1]==="\n")&&(lb>=out.length||out[lb]==="\n")){ a=la; b=Math.min(out.length, lb+1); } else if(out[b]===" ") b++;
    out=out.slice(0, a)+out.slice(b);
    if(!f.comma&&i>0){ const prev=o.fields[i-1]; if(prev.comma) out=out.slice(0, prev.comma-1)+out.slice(prev.comma); }       // (the last of them: the comma before it has nothing to part now)
    return out;
  }
  function fxAddText(text, path, key, value){
    const o=fxAt(fxParse(text), path); if(!o) return text; const piece=key+": "+value;
    if(!o.fields.length) return text.slice(0, o.open+1)+" "+piece+" "+text.slice(o.close);
    const last=o.fields[o.fields.length-1], at=last.comma||last.ve; let ls=last.ks; while(ls>0&&text[ls-1]!=="\n") ls--; const lead=text.slice(ls, last.ks), lines=/^[ \t]*$/.test(lead)&&text.slice(o.open, o.close).indexOf("\n")>=0;
    return text.slice(0, at)+(last.comma?"":",")+(lines?"\n"+lead:" ")+piece+text.slice(at);
  }
  function fxText(key){ return TRAIL.edits[key]!==undefined?TRAIL.edits[key]:trailCodeOnDisk(key); }
  function fxPathOf(key){ const d=TRAIL.data; return key.indexOf("file:")===0?key.slice(5):key.indexOf("obj:")===0?(((d.run||{}).paths||{})[key.slice(4)]||""):(d.script||""); }
  // what a field at `path` could be, by what the script is: a trail's entry takes the trail's settings; a stats script takes
  // what the api says that kind of stats holds (its own, an animation's, a hitbox's)
  function fxKind(key, path){
    const d=TRAIL.data; if(key.indexOf("entry:")===0) return path.length?null:{ trail:true };
    const role=(d.scriptRoles||{})[fxPathOf(key)]; if(!role||!HX.api) return null;
    const pascal=t=>String(t||"").replace(/(^|_)([a-z])/g, (m, a, c)=>c.toUpperCase()).replace(/^./, c=>c.toUpperCase());
    const depth={ objectStats:0, animationStats:1, hitboxStats:2 }[role.role]; if(depth===undefined||path.length!==depth) return null;
    const names=role.role==="hitboxStats"?["HitboxStatsProps"]:role.role==="animationStats"?[pascal(role.type)+"AnimationStatsProps", "AnimationStatsProps"]:[pascal(role.type)+"StatsProps", "GameObjectStatsProps"];
    const ty=names.find(n=>HX.api.types[n]); return ty?{ type:ty }:null;
  }
  function fxAvail(key, path){      // [{ n, value (what to start it as), d (what it is) }]
    const d=TRAIL.data, kind=fxKind(key, path); if(!kind) return [];
    if(kind.trail){ const own=trailFields(fxText(key)), find=k=>{ const q=own.find(x=>x[0]===k); return q?q[1]:undefined; }, named=find("mode")||((d.defaults||[]).find(q=>q.key==="mode")||{}).value||"", modeText=trkOn()?trkRow(String(named).replace(/["']/g, "")):(d.modeTexts||{})[String(named).replace(/["']/g, "")], mode=trailFields(modeText||"{}"), falls=d.fallbacks||{}, notes=d.notes||{}, out=[], seen={}, can=d.settings||{};
      // (a settings script that says which settings there are: every mode takes them all, its row has what it starts them as)
      if(Object.keys(can).length){ Object.keys(can).sort((a, b)=>can[a].at-can[b].at).forEach(k=>{ const m=mode.find(q=>q[0]===k); out.push({ n:k, value:m?m[1]:can[k].start!=="null"?can[k].start:find("color")||(mode.find(q=>q[0]==="color")||[])[1]||"0xFFFFFF", d:notes[k]||"", s:can[k] }); });
        mode.filter(m=>m[1]==='""').forEach(m=>out.push({ n:m[0], value:m[1], d:notes[m[0]]||"" }));      // (one its row leaves empty is each move's to give)
        ["frames", "backBox"].forEach(k=>out.push({ n:k, value:k==="frames"?"[1, 10]":"CollisionBoxType.CUSTOMC", d:notes[k]||"" })); if(!find("mode")) out.unshift({ n:"mode", value:named||JSON.stringify((d.modes||[])[0]||""), d:"" }); return out; }
      mode.map(m=>[m[0], m[1]]).concat(Object.keys(falls).map(k=>[k, falls[k]])).forEach(q=>{ if(q[0]!=="move"&&!seen[q[0]]){ seen[q[0]]=1; out.push({ n:q[0], value:String(q[1]===undefined||q[1]===null?"null":q[1]), d:notes[q[0]]||"" }); } });
      if(!seen.mode) out.unshift({ n:"mode", value:JSON.stringify((d.modes||[])[0]||""), d:"" }); return out; }
    return hxMembers(kind.type).filter(m=>m.k==="v").map(m=>({ n:m.n, value:/^(number|Number|Int|int|uint|Float)$/.test(m.t)?"0":/^(boolean|Boolean|Bool)$/.test(m.t)?"false":/^(string|String)$/.test(m.t)?'""':"null", d:m.d||m.t }));
  }
  // the api's enum a stat's value is one of: the one its value names (`AttackLimb.FOOT`), else the
  // one the field is named for (`landType` LandType, `limb` AttackLimb), where just one is
  function fxEnum(name, v){
    const types=HX.api&&HX.api.types; if(!types) return null;
    const vals=t=>types[t]?(types[t].m||[]).filter(m=>m.k==="v"&&(m.st||/^[A-Z][A-Z0-9_]*$/.test(m.n))).map(m=>m.n):[];
    const named=/^([A-Z]\w*)\.\w+$/.exec(v); if(named&&vals(named[1]).length) return named[1];
    const p=name.charAt(0).toUpperCase()+name.slice(1), one=p.replace(/s$/, "");
    const hits=Object.keys(types).filter(t=>vals(t).length&&[p, one].some(q=>t===q||t.endsWith(q)));
    return hits.length===1?hits[0]:null;
  }
  function fxDraw(box, key, at){    // the fields of the script under `key` (from the object at path `at` in it), into `box`. false if there is no such object
    at=at||[]; const d=TRAIL.data, text=fxText(key), root=fxAt(fxParse(text), at); if(!box) return !!root; if(!root){ box.innerHTML=""; return false; }
    const esc=t=>trailEsc(t).replace(/"/g, "&quot;").replace(/'/g, "&#39;"), dk=esc(key);
    const walk=(o, path)=>{ const avail=fxAvail(key, path), about={}, kind=fxKind(key, path), stats=!!kind&&!kind.trail, looked=box.id==="trail-fx"&&!path.length&&trkOn(); avail.forEach(a=>{ about[a.n]=a.d; }); const trailCan=kind&&kind.trail&&d.settings||{}; let h="";
      o.fields.forEach(f=>{ if(looked&&(f.key==="mode"||TRK_PARTS.includes(f.key)&&lwPanel()||trailCan[f.key]&&(trailCan[f.key].color||trailCan[f.key].least!==null))) return;      // (the look above has it)
        const here=path.concat([f.key]), pj=esc(JSON.stringify(here)), tip=about[f.key]?' title="'+esc(about[f.key])+'"':"";
        if(f.obj){ const id=key+"|"+here.join("/"), open=!!FX.fold[id];
          h+='<div class="fx-grp" data-doc="'+dk+'" data-path="'+pj+'" onclick="fxFold(this)"'+tip+'>'+TRAIL_ICONS[open?"down":"right"]+'<span class="nm">'+trailEsc(f.key)+'</span><button class="fx-x" title="Remove" onclick="event.stopPropagation(); fxRemove(this.parentNode)">×</button></div>';
          if(open) h+='<div class="fx-kids">'+walk(f.obj, here)+'</div>'; return; }
        const v=text.slice(f.vs, f.ve), set=trailCan[f.key], mine=avail.find(a=>a.n===f.key), idle=!!set&&!mine;
        const field=(v==="true"||v==="false")?'<select onchange="fxEdit(this)"><option'+(v==="true"?" selected":"")+'>true</option><option'+(v==="false"?" selected":"")+'>false</option></select>'
          :(key.indexOf("entry:")===0&&f.key==="mode"&&!path.length)?'<select onchange="fxMode(this)">'+((trkOn()?trkAll():d.modes||[]).some(m=>JSON.stringify(m)===v.replace(/'/g, '"'))?"":'<option selected disabled>'+trailEsc(v.replace(/^["\']|["\']$/g, ""))+'</option>')+(trkOn()?trkAll():d.modes||[]).map(m=>'<option'+(JSON.stringify(m)===v.replace(/'/g, '"')?" selected":"")+'>'+trailEsc(m)+'</option>').join("")+'</select>'
          :set&&set.color&&/^(0x[0-9a-f]{1,6}|\d+)$/i.test(v)?'<span class="fx-color"><input type="color" value="#'+(Number(v)&0xFFFFFF).toString(16).padStart(6, "0")+'" onchange="fxColor(this)"><input value="'+esc(v)+'" spellcheck="false" onchange="fxEdit(this)"></span>'
          :set&&set.least!==null&&!set.color&&/^-?(\d+\.?\d*|\.\d+)$/.test(v)?'<input type="number" value="'+esc(v)+'" min="'+set.least+'" max="'+set.most+'" step="'+(set.whole?1:set.most>4?0.5:0.05)+'" onchange="fxNumber(this)">'
          :(()=>{ const en=stats?fxEnum(f.key, v):null; if(!en) return '<input value="'+esc(v)+'" spellcheck="false" onchange="fxEdit(this)">';
            const lid="fx-en-"+Math.abs(hxHash(key+"|"+here.join("/"))), opts=HX.api.types[en].m.filter(m=>m.k==="v"&&(m.st||/^[A-Z][A-Z0-9_]*$/.test(m.n))).map(m=>'<option value="'+esc(en+"."+m.n)+'">').join("");
            return '<input value="'+esc(v)+'" list="'+lid+'" spellcheck="false" onchange="fxEdit(this)"><datalist id="'+lid+'">'+opts+'</datalist>'; })();
        h+='<div class="fx-row'+(idle?" idle":"")+'" data-doc="'+dk+'" data-path="'+pj+'"'+(idle?' title="Not Used by This Mode"':tip)+'><span class="k">'+trailEsc(f.key)+'</span>'+field+'<button class="fx-x" title="Remove" onclick="fxRemove(this.parentNode)">×</button></div>'; });
      const left=avail.filter(a=>!o.fields.some(f=>f.key===a.n)&&!(looked&&(a.n==="mode"||trailCan[a.n]))), lid="fx-dl-"+Math.abs(hxHash(key+"|"+path.join("/")));
      h+='<div class="fx-new" data-doc="'+dk+'" data-path="'+esc(JSON.stringify(path))+'"><input placeholder="Add…" list="'+lid+'" spellcheck="false" onchange="fxAdd(this)" onkeydown="if(event.key===\'Enter\'){ event.preventDefault(); fxAdd(this); }"><datalist id="'+lid+'">'+left.map(a=>'<option value="'+esc(a.n)+'">').join("")+'</datalist></div>';
      return h; };
    const top=box.scrollTop; box.innerHTML='<div class="fx">'+walk(root, at)+'</div>'; box.scrollTop=top; return true;
  }
  function hxHash(t){ let h=0; for(let i=0;i<t.length;i++) h=(h*31+t.charCodeAt(i))|0; return h; }
  function fxRowOf(el){ const row=el.closest("[data-doc]"); return { key:row.dataset.doc, path:JSON.parse(row.dataset.path) }; }
  function fxCommit(key, text){     // the script's text is now this: an unsaved edit, shown everywhere it shows
    const entry=key.indexOf("entry:")===0?TRAIL.data.entries[+key.slice(6)]:null;
    if(text===trailCodeOnDisk(key)&&!(entry&&entry.added)) delete TRAIL.edits[key]; else TRAIL.edits[key]=text;
    TRAIL.sims={}; if(trailCodeKeyOf()===key&&$("trail-code-text")){ $("trail-code-text").value=text; TRAIL.boxWas=$("trail-code-text").value; hxInput(true); trailCodeNote(); }
    fxShow(); trailDraw(); peerSoon();
  }
  // a colour as it is copied from elsewhere (#FF7FB8, #F7B; in a colour's own field FF7FB8 too), as a script writes it
  function fxHex(v, bare){ const x=c=>"0x"+(c.length===3?c.replace(/./g, "$&$&"):c).toUpperCase(); if(bare&&/^[0-9a-f]{6}$/i.test(v)) return x(v);
    return /["']/.test(v)?v:v.replace(/#([0-9a-f]{6}|[0-9a-f]{3})(?![0-9a-z])/gi, (_, c)=>x(c)); }
  function fxEdit(el, quoted){ const r=fxRowOf(el), v=quoted?JSON.stringify(el.value):fxHex(el.value.trim(), !!el.closest(".fx-color")); if(v==="") return fxRemove(el.closest("[data-doc]")); fxCommit(r.key, fxSetText(fxText(r.key), r.path, v)); }
  function fxMode(el){ const r=fxRowOf(el); if(!trkOn()) return fxEdit(el, true); fxCommit(r.key, trkGive(fxText(r.key), el.value)); trailVars(); trailLanes(); }
  function fxColor(el){ const r=fxRowOf(el); fxCommit(r.key, fxSetText(fxText(r.key), r.path, "0x"+el.value.slice(1).toUpperCase())); }
  function fxNumber(el){     // (kept to what the setting can be. half a number, like `-`, puts back what was there)
    if(el.validity.badInput){ fxShow(); trailDraw(); return; }
    const s=(TRAIL.data.settings||{})[fxRowOf(el).path[0]]; let n=el.value.trim()===""?NaN:Number(el.value); if(!isFinite(n)) return fxEdit(el);
    n=Math.min(Math.max(n, s.least), s.most); el.value=String(s.whole?Math.round(n):n); fxEdit(el); }
  function fxRemove(row){ const r=fxRowOf(row); fxCommit(r.key, fxRemoveText(fxText(r.key), r.path)); }
  function fxAdd(el){
    const r=fxRowOf(el), name=el.value.trim(); if(!name) return; el.value=""; if(!/^[A-Za-z_$][\w$]*$/.test(name)){ trailStatus("Names can only have letters, numbers and _"); return; }
    const text=fxText(r.key), o=fxAt(fxParse(text), r.path); if(!o||o.fields.some(f=>f.key===name)) return;
    const a=fxAvail(r.key, r.path).find(x=>x.n===name), kind=fxKind(r.key, r.path), below=fxKind(r.key, r.path.concat([name]))||(!kind&&r.path.length<2&&(TRAIL.data.scriptRoles||{})[fxPathOf(r.key)]);
    fxCommit(r.key, fxAddText(text, r.path, name, a?a.value:(below?"{}":"null")));
    if(below){ FX.fold[r.key+"|"+r.path.concat([name]).join("/")]=true; fxShow(); }
    const want=JSON.stringify(r.path.concat([name])); document.querySelectorAll(".fx-row").forEach(row=>{ if(row.dataset.doc===r.key&&row.dataset.path===want){ const i=row.querySelector("input, select"); if(i){ i.focus(); if(i.select) i.select(); } } });
  }
  // ── A TRAIL'S LOOK: a picture of the open move in each of the modes, its colours, and a slider for each number a move
  // sets, wherever the project's settings script says which settings there are. what it leaves out is what the mode has
  const TRK={ pics:{}, sims:null, entry:-1, raf:0, soon:0, held:false, scratch:[] };
  const TRK_HUES=["0xFFFFFF", "0xFFD84A", "0xFF9838", "0xF0463C", "0xFF7FB8", "0xA66BF0", "0x5A78FF", "0x40A0FF", "0x4CE0E8", "0x5CDC78"];
  const TRK_PARTS=["innerColor", "rimColor", "glowColor", "tailColor"];
  function trkOn(){ const d=TRAIL.data; return !!d&&Object.keys(d.settings||{}).length>0&&(d.modes||[]).length>0; }
  function trkWords(t){ return t.split(/[_\s]+/).filter(Boolean).map(w=>/\d/.test(w)?w:w.charAt(0).toUpperCase()+w.slice(1).toLowerCase()).join(" "); }
  function trkName(m){ if(trkLook(m)) return m; if(m==="ATTACK_TRAIL_ARC") return "Crescent"; const all=(TRAIL.data.modes||[]).map(x=>x.split("_")), left=m.split("_").filter(w=>all.length<2||all.filter(a=>a.includes(w)).length<all.length*.75); return trkWords(left.length?left.join("_"):m); }
  // the looks saved here: each a name for one of the modes with some of its settings, written beside the trail list
  function trkLooks(){
    const text=TRAIL.data.looksRead?fxText("looks"):""; if(TRK.looks&&TRK.looks.of===text) return TRK.looks.list; const T=hxLex(text).toks.filter(t=>t.t!=="com"), list=[]; let d=0, from=null;
    const end=(i, comma)=>{ if(from===null) return; const own=text.slice(T[from].s, T[i-1].e), say=k=>trkUnquote(trkOwn(own, k)); if(say("name")) list.push({ name:say("name"), mode:say("mode"), text:own, s:T[from].s, e:T[i-1].e, comma:comma }); from=null; };
    T.forEach((t, i)=>{ const v=t.t==="p"?t.v:""; if(d===1&&v===",") return end(i, t.e); if(v==="]"&&d===1) end(i, 0); if(d===1&&from===null&&v!=="]") from=i; if("([{".indexOf(v)>=0&&v) d++; else if(")]}".indexOf(v)>=0&&v) d--; });
    TRK.looks={ of:text, list:list }; return list; }
  function trkLook(m){ return trkLooks().find(l=>l.name===m); }
  function trkCustom(){ return (TRAIL.data.modes||[]).includes("CUSTOM"); }      // (a look on a trail's own line: what one is once a part of its mode is changed)
  function trkAll(){ return (TRAIL.data.modes||[]).filter(m=>m!=="CUSTOM").concat(trkLooks().map(l=>l.name), trkCustom()?["CUSTOM"]:[]); }
  // a look's kind, from what it is made of: a straight streak along its box's way or a sweep of the box, and whether it is a sword's, as the mode it comes from is
  function trkKind(m){ const l=trkLook(m), row=trkRow(m), base=l?l.mode==="CUSTOM"?trkNear(row):l.mode:m, has=k=>{ const v=trkOwn(row, k); return v!==undefined&&v!=="false"; }, blade=/sword/.test(trkOwn(row, "shape")||""), sword=/^SWORD/.test(base)||blade&&!/^ATTACK/.test(base);
    return has("thrust")?(sword?"Sword Direct":"Attack Direct"):blade||/limb/.test(trkOwn(row, "follows")||"")?(sword?"Sword Arc":"Attack Arc"):"Trailing"; }
  function trkKinds(all, tile, more){      // the tiles under their kinds
    const of=k=>all.filter(m=>m!=="CUSTOM"&&trkKind(m)===k), put=(k, inner)=>inner?"<div class='l-label'>"+k+"</div><div class='lk-tiles'>"+inner+"</div>":"";
    return ["Sword Arc", "Sword Direct", "Attack Arc", "Attack Direct", "Trailing"].map(k=>put(k, of(k).map(tile).join(""))).join("")+put("Custom", (all.includes("CUSTOM")?tile("CUSTOM"):"")+(more||"")); }
  function trkRowOf(text){ return trkOwn(text, "recipe")||!trkNames(text)&&(trkDefaults().find(q=>q.key==="recipe")||{}).value||trkRow(trkMode(text)); }
  // the mode a recipe is nearest to: the one with the most parts the same
  function trkNear(row, among){ const own=trailFields(row), score=m=>{ const r=trailFields(TRAIL.data.modeTexts[m]); return r.reduce((n, f)=>{ const o=own.find(q=>q[0]===f[0]); return n+(o&&o[1]===f[1]?1:f[0]==="shape"||f[0]==="texture"||f[0]==="sprite"&&!o?-99:-1); }, 0); };
    return (among||(TRAIL.data.modes||[]).filter(m=>m!=="CUSTOM")).map(m=>[m, score(m)]).sort((a, b)=>b[1]-a[1])[0][0]; }
  function trkRow(m){ const l=trkLook(m), own=l&&trkOwn(l.text, "recipe"); return own||(TRAIL.data.modeTexts||{})[l?l.mode:m]||"{}"; }
  // (all a look can hold beside its name and mode)
  function trkKept(){ return ["recipe"].concat(Object.keys(TRAIL.data.settings||{}), TRK_PARTS); }
  function trkLooksPut(text){ if(text===trailCodeOnDisk("looks")) delete TRAIL.edits.looks; else TRAIL.edits.looks=text; }
  function trkLooksLess(l){      // the list without one of them, and without its line
    const text=fxText("looks"); let a=l.s, b=l.comma||l.e; while(a>0&&/[ \t]/.test(text[a-1])) a--; if(text[a-1]==="\n") a--; let out=text.slice(0, a)+text.slice(b); if(!l.comma) out=out.slice(0, a).replace(/,\s*$/, "")+out.slice(a); return trkLooksPut(out); }
  // the open trail's settings as a look of their own, which the trail then wears
  function trkSave(){
    const text=trkText(), mode=trkMode(text), on=trkLook(mode), base=on?on.mode:mode; if(!(TRAIL.data.modeTexts||{})[base]) return;
    appPrompt("New Style", "", "Save", name=>{
      name=name.replace(/[^\p{L}\p{N} _.+-]/gu, "").trim(); if(!name) return; const same=x=>x.toLowerCase()===name.toLowerCase(); if((TRAIL.data.modes||[]).some(m=>same(m)||same(trkName(m)))){ toast(name+" is a built-in style"); return; }
      const flat=trkFlat(text), keep=trkKept().map(k=>[k, trkOwn(flat, k)!==undefined?trkOwn(flat, k):on&&trkOwn(on.text, k)]).filter(f=>f[1]), was=trkLooks().find(l=>same(l.name));
      const row=(keep.find(f=>f[0]==="recipe")||[])[1], over=lwOver(row||trkRow(base), Object.fromEntries(keep.filter(f=>f[0]!=="recipe"))), kept=(row||over.recipe!==trkRow(base)?[["recipe", over.recipe]]:[]).concat(Object.entries(over.own));
      const go=()=>{ if(was){ name=was.name; trkLooksLess(was); } const own="{ name: "+JSON.stringify(name)+", mode: "+JSON.stringify(base)+kept.map(f=>", "+f[0]+": "+f[1]).join("")+" }", now=fxText("looks"), list=trkLooks(), last=list[list.length-1];
        trkLooksPut(last?now.slice(0, last.comma||last.e)+(last.comma?"":",")+"\n\t"+own+now.slice(last.comma||last.e):"[\n\t"+own+"\n]"); trkDress(name, trkBare(trkPut(text, "mode", JSON.stringify(name)), true)); trailLanes(); histSoon(); };
      if(was) appAsk("Replace "+was.name+"?", "Every trail with this style changes.", [{ label:"Cancel", quiet:true }, { label:"Replace", primary:true, act:go }]); else go(); });
  }
  // one of them gone: the trails that had it keep how they look
  function trkLookDrop(name){
    const l=trkLook(name), key=trkKey(); if(!l||!key) return; const L=trkMap(l.text), mode=JSON.stringify(l.mode), all=trkAllText(), D=trkMap(all), raws=trkEntries().map(i=>[i, fxText("entry:"+i)]), is=v=>trkUnquote(v)===name;
    const wants=raws.map(r=>{ const w=trkDrawn(trkMap(r[1]), D); if(is(w.mode)){ w.mode=mode; if(w.recipe===undefined&&L.recipe!==undefined) w.recipe=L.recipe; } return w; }), keep=trkKept().filter(k=>L[k]!==undefined&&(!trkNames("{}")||k==="recipe"?D[k]===undefined:true)), lost=L.recipe!==undefined&&!trkShared("recipe");
    trkLooksLess(l); TRK.looks=null; trkMake(raws, is(D.mode)?keep.filter(k=>k!=="recipe"||!lost).reduce((t, k)=>trkPut(t, k, L[k]), trkPut(all, "mode", lost?null:mode)):all, wants, raws.map(()=>[])); fxCommit(key, fxText(key)); trailLanes(); histSoon();
  }
  // ── ALL MOVES AND THIS MOVE. a change goes to `trailDefaults`, which every move starts from, unless This Move is chosen: then it
  // goes on the open move's own line. a move that said the same as the open one follows it, and one that says something else keeps it
  function trkAllCan(){ return !!TRAIL.data.defaultsCan; }
  function trkScope(){ return trkAllCan()&&TRK.scope!=="this"?"all":"this"; }
  function trkScopeSet(s){ TRK.scope=s; TRK.held=false; trkDraw(); }
  function trkAllText(){ return fxText("defaults")||"{}"; }
  function trkAllPut(text){ trkEdit("defaults", text===("{}")&&!TRAIL.data.defaultsText?"":text); }
  function trkEdit(key, text){ const e=key.indexOf("entry:")===0&&TRAIL.data.entries[+key.slice(6)]; if(text===trailCodeOnDisk(key)&&!(e&&e.added)) delete TRAIL.edits[key]; else TRAIL.edits[key]=text; }
  // (what an object says, as a map. a value of null is one it leaves unsaid)
  function trkMap(text){ const m=TRK.maps=TRK.maps&&TRK.maps.size<3000?TRK.maps:new Map(); if(!m.has(text)) m.set(text, Object.fromEntries(trailFields(text).filter(f=>f[1]!=="null"))); return m.get(text); }
  function trkDefaults(){ const t=trkAllText(); return t==="{}"&&TRAIL.edits.defaults===undefined?TRAIL.data.defaults||[]:Object.entries(trkMap(t)).map(f=>({ key:f[0], value:f[1] })); }
  // whether the look a move has is over `trailDefaults`: one it names itself is. (in a script from before moves took a recipe from there, any is)
  function trkNames(text){ return trkMap(text).mode!==undefined||!trkShared("recipe"); }
  function trkFixed(k){ return /^(move|frames|frontBox|backBox|name)$/.test(k); }
  function trkWorn(own, all){ const l=trkLook(trkUnquote(own.mode===undefined?all.mode:own.mode)); return l?trkMap(l.text):{}; }
  // a move's line with what it gets from `trailDefaults` written out
  function trkFlat(text, all){ if(!fxParse(text)) return text; all=trkMap(all||trkAllText()); const own=trkMap(text), names=trkNames(text), look=names?trkWorn(own, all):{};
    return Object.keys(all).reduce((t, k)=>trkFixed(k)||own[k]!==undefined||names&&k==="recipe"||k!=="mode"&&look[k]!==undefined?t:trkPut(t, k, all[k]), text); }
  // all a move is drawn with: its mode, a recipe over that mode's, and each setting something says
  function trkDrawn(own, all){ const names=own.mode!==undefined||!trkShared("recipe"), look=trkWorn(own, all), out={}, one=(...v)=>v.find(x=>x!==undefined);
    Object.keys(Object.assign({}, look, all, own)).filter(k=>!trkFixed(k)).forEach(k=>{ const v=k==="mode"?one(own[k], all[k]):k==="recipe"?one(own[k], names?undefined:all[k]):names?one(own[k], look[k], all[k]):one(own[k], all[k], look[k]); if(v!==undefined) out[k]=v; }); return out; }
  function trkSame(a, b){ return Object.keys(Object.assign({}, a, b)).every(k=>a[k]===b[k]); }
  function trkText(){ const t=fxText(trkKey()); return trkScope()==="all"?trkFlat(t):t; }
  // whether `trailDefaults` can hold it: what the script reads there, but for a part a mode leaves each move to give
  function trkShared(k){ return k==="mode"||(TRAIL.data.defaultReads||[]).includes(k)&&!trkFixed(k)&&!trkGiven(k); }
  function trkGiven(k){ return Object.values(TRAIL.data.modeTexts||{}).some(r=>trkMap(r)[k]==='""'); }
  function trkEntries(){ return TRAIL.data.entries.map((e, i)=>i).filter(i=>!entryGone(i)&&fxParse(fxText("entry:"+i))); }
  function trkShot(){ return { flat:trkText(), all:trkAllText(), raws:trkEntries().map(i=>[i, fxText("entry:"+i)]) }; }
  // `trailDefaults` and every move's line, written so that each move is drawn as `wants` has it. (`drops`: what a move no longer
  // needs to say, if the defaults say it. what only some of them are to have goes on their own lines)
  function trkMake(raws, all, wants, drops){
    Object.keys(trkMap(all)).filter(k=>!trkFixed(k)&&k!=="recipe"&&wants.some(w=>w[k]===undefined)).forEach(k=>{ all=trkPut(all, k, null); }); trkAllPut(all); const D=trkMap(all);
    raws.forEach(([i, t], n)=>{ const w=wants[n]; t=drops[n].reduce((x, k)=>trkPut(x, k, null), t); let e=trkDrawn(trkMap(t), D);
      if(e.mode!==w.mode||e.recipe!==w.recipe){ ["mode", "recipe"].forEach(k=>{ t=trkPut(t, k, w[k]===undefined?null:w[k]); }); e=trkDrawn(trkMap(t), D); }
      Object.keys(Object.assign({}, e, w)).forEach(k=>{ if(e[k]!==w[k]) t=trkPut(t, k, w[k]===undefined?null:w[k]); }); trkEdit("entry:"+i, t); }); }
  // the open move as `text` has it, and with it the moves that say nothing else for themselves. a new look goes to those that had the same one
  function trkSpread(shot, text){
    if(trkScope()==="this") return trkEdit(trkKey(), text);
    const was=trkMap(shot.flat), now=trkMap(text), D=trkMap(shot.all), keys=Object.keys(Object.assign({}, was, now)).filter(k=>!trkFixed(k)&&was[k]!==now[k]), pair=["mode", "recipe"], pairs=keys.some(k=>pair.includes(k)), at=trkDrawn(was, D), parts=keys.filter(k=>!pair.includes(k)&&(pairs||now[k]===undefined||now[k]!==at[k]));      // (what it is drawn with already is no change)
    const over=parts.filter(k=>trkShared(k)||now[k]===undefined).concat(pairs&&(now.recipe===undefined||trkShared("recipe"))?pair:[]), all=over.reduce((t, k)=>trkPut(t, k, now[k]===undefined?null:now[k]), shot.all), next=trkMap(all);
    const wants=[], drops=[]; shot.raws.forEach(([i, t])=>{ const own=trkMap(t), had=trkDrawn(own, D), look=own.mode!==undefined?trkWorn(own, D):{};
      if(i===TRAIL.entry){ wants.push(trkDrawn(now, next)); drops.push(keys); return; }
      const same=pairs&&(own.mode===undefined&&own.recipe===undefined||pair.every(k=>had[k]===at[k])); if(pairs&&!same){ wants.push(had); drops.push([]); return; }
      const line=Object.assign({}, trkMap(trkFlat(t, shot.all))), put=(k, v)=>{ if(v===undefined) delete line[k]; else line[k]=v; }, takes=parts.filter(k=>trkShared(k)?own[k]===undefined&&look[k]===undefined||had[k]===at[k]:pairs&&now[k]===undefined);
      takes.concat(same?pair:[]).forEach(k=>put(k, now[k])); wants.push(trkDrawn(line, next)); drops.push(takes.concat(same?pair:[])); });
    trkMake(shot.raws, all, wants, drops); }
  // how everything was before the drag that has not been set yet. (the button is let go of before the setting is told of it)
  function trkFrom(){ return TRK.base&&TRK.to===trkState()?TRK.base:null; }
  function trkWrite(text){ const shot=trkShot(), from=trkFrom()||shot, key=trkKey(); TRK.held=false; TRK.base=null; trkSpread(shot, text); trkTell(from); fxCommit(key, fxText(key)); }
  // what a change to all moves did, said until something else is changed: how many are drawn another way, and how many say something else for themselves
  function trkState(){ return JSON.stringify([trkScope(), TRAIL.entry, trkAllText()].concat(trkEntries().map(i=>fxText("entry:"+i)))); }
  function trkTell(from){ TRK.note=null; if(trkScope()!=="all") return; const was=trkMap(from.all), D=trkMap(trkAllText()), old=new Map(from.raws), raws=trkEntries().map(i=>[i, fxText("entry:"+i)]).filter(r=>old.has(r[0])), had=raws.map(r=>trkDrawn(trkMap(old.get(r[0])), was)), has=raws.map(r=>trkDrawn(trkMap(r[1]), D)), n=raws.findIndex(r=>r[0]===TRAIL.entry); if(n<0) return;
    const pair=["mode", "recipe"], all=Object.keys(Object.assign({}, had[n], has[n])).filter(k=>had[n][k]!==has[n][k]&&!trkGiven(k)), keys=all.some(k=>pair.includes(k))?pair:all; if(!keys.length) return;
    const kept=raws.filter((q, i)=>keys.some(k=>has[i][k]!==has[n][k]&&(has[n][k]!==undefined||trkMap(q[1])[k]!==undefined))).map(q=>q[0]); TRK.note={ keys:keys, changed:has.filter((h, i)=>!trkSame(h, had[i])).length, kept:kept, at:trkState() }; }
  // the same change to those that kept their own
  function trkToo(){ const note=TRK.note, key=trkKey(), all=trkAllText(), D=trkMap(all); if(!note||note.at!==trkState()) return; const open=trkDrawn(trkMap(fxText(key)), D), raws=trkEntries().map(i=>[i, fxText("entry:"+i)]), pairs=note.keys.includes("mode"), does=r=>note.kept.includes(r[0]);
    const wants=raws.map(r=>{ const own=trkMap(r[1]); if(!does(r)) return trkDrawn(own, D); const line=Object.assign({}, trkMap(trkFlat(r[1]))), put=(k, v)=>{ if(v===undefined) delete line[k]; else line[k]=v; }; note.keys.forEach(k=>put(k, open[k]));
      if(pairs) Object.keys(Object.assign({}, line, open)).filter(k=>k!=="mode"&&trkGiven(k)).forEach(k=>put(k, open[k]===undefined?undefined:own[k]===undefined?open[k]:own[k])); return trkDrawn(line, D); });
    trkMake(raws, all, wants, raws.map(r=>does(r)?note.keys:[])); TRK.note={ keys:note.keys, changed:note.changed+note.kept.length, kept:[], at:trkState() }; fxCommit(key, fxText(key)); trailVars(); trailLanes(); histSoon(); }
  // the open move's settings are now the look `name`, which it wears as `text`. in Default so does each move that had the same look, where it stays as it was
  function trkDress(name, text){ if(trkScope()==="this") return trkWrite(text);
    const key=trkKey(), raw=fxText(key), all=trkAllText(), D=trkMap(all), L=trkMap(trkLook(name).text), at=trkDrawn(trkMap(raw), D), kept=trkKept(), mode=JSON.stringify(name), raws=trkEntries().map(i=>[i, fxText("entry:"+i)]), mine=trkMap(raw).mode!==undefined||trkMap(raw).recipe!==undefined;
    const had=raws.map(r=>trkDrawn(trkMap(r[1]), D)), does=had.map((h, n)=>raws[n][0]===TRAIL.entry||["mode", "recipe"].every(k=>h[k]===at[k])&&kept.slice(1).every(k=>L[k]!==undefined?h[k]!==undefined:h[k]===at[k]||lwStays(k)));
    const next=mine?all:kept.filter(k=>L[k]!==undefined&&D[k]===L[k]).reduce((t, k)=>trkPut(t, k, null), trkPut(trkPut(all, "recipe", null), "mode", mode));
    trkMake(raws, next, raws.map((r, n)=>{ if(!does[n]) return had[n]; const w=Object.assign({}, had[n], { mode:mode }); delete w.recipe; if(r[0]===TRAIL.entry) kept.slice(1).forEach(k=>{ if(L[k]!==undefined) w[k]=L[k]; else if(!lwStays(k)) delete w[k]; }); return w; }),
      had.map((h, n)=>does[n]?["mode", "recipe"].concat(kept.filter(k=>h[k]===L[k])):[])); fxCommit(key, fxText(key)); }
  // whether the open move is set apart from most of the others in this: said on its own line, and not what they have
  function trkApart(raw, k, rest){ if(trkMap(raw)[k]===undefined) return false; const v=trkMap(raw)[k]; return rest.filter(d=>d[k]===v).length*2<rest.length; }
  // one setting of the open move, given to every move
  function trkShare(k){ const key=trkKey(), raw=fxText(key), own=trkOwn(raw, k), v=own!==undefined?own:trkFalls(raw, k); if(v==null) return; const all=trkAllText(), raws=trkEntries().map(i=>[i, fxText("entry:"+i)]);
    trkMake(raws, trkShared(k)?trkPut(all, k, v):all, raws.map(r=>Object.assign(trkDrawn(trkMap(r[1]), trkMap(all)), { [k]:v })), raws.map(()=>[k])); fxCommit(key, fxText(key)); trailVars(); histSoon(); }
  function trkModeOf(text){ return trkUnquote(trkOwn(text, "mode")||(trkDefaults().find(q=>q.key==="mode")||{}).value); }
  function trkBare(text, stay){ return trkKept().filter(k=>!stay||!lwStays(k)).reduce((t, k)=>trkPut(t, k, null), text); }
  // (a move that has every move's look goes back to that, mode and all)
  function trkClean(text){ if(trkScope()==="this"&&trkDefaults().some(q=>q.key==="mode")) return lwParts().concat("mode", Object.keys(trkMap(trkRowOf(text))).filter(trkGiven)).reduce((t, k)=>trkPut(t, k, null), trkBare(text)); return trkBare(trkMode(text)==="CUSTOM"?trkTo(text, trkNear(trkRowOf(text))):text); }
  function trkReset(){ trkWrite(trkClean(trkText())); trailVars(); trailLanes(); histSoon(); }
  function trkKey(){ const b=$("trail-look"); return b&&b.dataset.doc; }
  function trkOwn(text, k){ const o=fxParse(text), f=o&&(o.fields||[]).find(x=>x.key===k); return f?text.slice(f.vs, f.ve):undefined; }
  function trkUnquote(v){ v=String(v||"").trim(); return /^(["'])[^]*\1$/.test(v)?v.slice(1, -1).replace(/\\([^])/g, "$1"):v; }
  // the look a trail has: its own, the defaults', else what the kit starts one with
  function trkMode(text){ const m=trkUnquote(trkOwn(text, "mode")||(trkDefaults().find(q=>q.key==="mode")||{}).value); return trkAll().includes(m)?m:/sword/.test(trkOwn(text, "shape")||"")?"SWORD_TRAIL":"COMET_TRAIL"; }
  // what a setting is where the entry does not say: the character's defaults, the mode's row, what the setting starts as
  function trkFalls(text, k){ const d=TRAIL.data, all=trkDefaults().find(q=>q.key===k), row=trkOwn(trkRowOf(text), k), l=trkLook(trkMode(text)), look=l&&trkMap(l.text)[k]; return look!=null&&(trkNames(text)||!all)?look:all?all.value:row!==undefined?row:d.settings[k].start; }
  function trkPut(text, k, v){ const o=fxAt(fxParse(text), []); if(!o) return text; const has=o.fields.some(f=>f.key===k); return v===null?(has?fxRemoveText(text, [k]):text):has?fxSetText(text, [k], v):fxAddText(text, [], k, v); }
  function trkSet(k, v){ trkWrite(trkPut(trkText(), k, v)); histSoon(); }
  // (while it is dragged: drawn once a frame, and written as an edit when it is let go)
  function trkDrag(k, v){ trkDragTo(trkPut(trkText(), k, v)); }
  function trkDragTo(text){ if(text===trkText()) return; if(!TRK.held) TRK.base=trkFrom()||trkShot(); TRK.held=true; trkSpread(TRK.base, text); TRK.to=trkState(); TRAIL.sims={}; trkSync(); peerSoon(); if(!TRK.soon) TRK.soon=requestAnimationFrame(()=>{ TRK.soon=0; trailSimNow(); }); }      // (drawn as its answer comes)
  // (what its old mode left each move to give goes with that mode)
  function trkTo(text, mode){ const was=trkMode(text), left=trailFields(trkRowOf(text)).filter(f=>f[1]==='""'&&trkOwn(trkRow(mode), f[0])===undefined);
    if(mode==="CUSTOM") return was===mode&&trkOwn(text, "recipe")?text:lwInto(text, lwTake(text));      // (as it is now, on a line of its own)
    if(was==="CUSTOM") text=lwParts().concat(TRK_PARTS).reduce((t, k)=>trkPut(t, k, null), text);
    return left.reduce((t, f)=>trkPut(t, f[0], null), trkPut(trkPut(text, "recipe", null), "mode", JSON.stringify(mode))); }
  function trkGive(text, mode){ text=trkTo(text, mode);
    trailFields(trkRow(mode)).forEach(f=>{ if(f[1]==='""'&&trkOwn(text, f[0])===undefined) text=trkPut(text, f[0], f[1]); }); return text; }      // (one its row leaves empty is each move's to give)
  function trkWear(mode){ const e=TRAIL.data.entries[TRAIL.entry]; if(e&&e.added) e.mode=mode; trkWrite(trkGive(trkText(), mode)); trailLanes(); histSoon(); }
  function trkHex(v){ return /^(0x[0-9a-f]{1,6}|\d+)$/i.test(String(v))?"#"+(Number(v)&0xFFFFFF).toString(16).padStart(6, "0"):null; }
  function trkSwatches(){ const d=TRAIL.data, out=[], far=(a, b)=>[1, 3, 5].reduce((t, i)=>t+Math.abs(parseInt(a.substr(i, 2), 16)-parseInt(b.substr(i, 2), 16)), 0); const add=v=>{ const h=trkHex(v); if(h&&out.every(o=>far(o, h)>70)) out.push(h); };
    d.entries.forEach((e, i)=>["color", "accent"].forEach(k=>add(trkOwn(fxText("entry:"+i), k)))); ["color", "accent"].forEach(k=>add(trkOwn(trkAllText(), k))); out.length=Math.min(out.length, 6); TRK_HUES.forEach(add); return out.slice(0, 12); }
  function trkDraw(){
    const box=$("trail-look"), d=TRAIL.data; if(!box) return; if(!trkOn()||!fxParse(fxText(box.dataset.doc))){ box.innerHTML=""; return; } if(LW.on&&box.firstChild) return;
    const can=Object.keys(d.settings).sort((a, b)=>d.settings[a].at-d.settings[b].at), x=k=>"<button class='fx-x' title='Reset' onclick='trkSet(\""+k+"\", null)'>×</button>", say=k=>trailEsc(trkWords(k.replace(/([a-z])([A-Z])/g, "$1 $2")));
    const html=(trkAllCan()?"<div class='lk-top'><div class='tb-seg lk-scope' role='group' aria-label='Edit'>"+[["all", "Default"], ["this", "This Move"]].map(q=>"<button class='tv-seg"+(trkScope()===q[0]?" on":"")+"' aria-pressed='"+(trkScope()===q[0])+"' onclick='trkScopeSet(\""+q[0]+"\")'>"+q[1]+"</button>").join("")+"</div><div class='lk-note' role='status'><span></span><button class='inj-act' onclick='trkToo()'>Change Those Too</button></div></div>":"")+trkKinds(trkAll(), m=>"<button class='lk-tile' data-mode='"+trailEsc(m)+"' onclick='trkWear(this.dataset.mode)'><span>"+trailEsc(trkName(m))+"</span></button>", lwCan()?"<button class='lk-tile lk-plus' title='New Style' onclick='lwOpen()'><b>+</b></button>":"")
      +can.filter(k=>d.settings[k].color).map(k=>"<div class='lk-row' data-k='"+k+"'><span class='k'>"+say(k)+"</span><span class='fx-color'><input type='color' title='"+say(k)+"' oninput='trkDrag(\""+k+"\", \"0x\"+this.value.slice(1).toUpperCase())' onchange='trkSet(\""+k+"\", \"0x\"+this.value.slice(1).toUpperCase())'><input class='v' placeholder='Auto' spellcheck='false' onchange='trkSet(\""+k+"\", this.value.trim()===\"\"?null:fxHex(this.value.trim(), true))'></span>"+x(k)
        +"<span class='lk-sw'></span></div>").join("")
      +can.filter(k=>!d.settings[k].color&&d.settings[k].least!==null).map(k=>{ const s=d.settings[k], lim="min='"+s.least+"' max='"+s.most+"' step='"+(s.whole?1:0.01)+"'";
        return "<div class='lk-row' data-k='"+k+"'><span class='k'>"+say(k)+"</span><input type='range' title='"+say(k)+"' "+lim+" oninput='trkDrag(\""+k+"\", this.value)' onchange='trkSet(\""+k+"\", this.value)'><input type='number' class='v' "+lim+" onchange='trkNumber(this)'>"+x(k)+"</div>"; }).join("")
      +(lwPanel()?lwMore():"")
      +"<div class='tv-row lk-do'>"+(d.looksRead?"<button class='inj-act' data-do='save' onclick='trkSave()'>Save as New Style</button>":"")+"<button class='inj-act' data-do='reset' onclick='trkReset()'>"+(trkScope()==="this"&&trkDefaults().some(q=>q.key==="mode")?"Use Default":"Reset Style")+"</button>"+"</div>";
    if(box.has===html&&box.firstChild) return trkSync(); box.has=html; box.innerHTML=html;
    box.querySelectorAll(".lk-tile[data-mode]").forEach(t=>{ const p=TRK.pics[t.dataset.mode]||(TRK.pics[t.dataset.mode]=document.createElement("canvas")); t.prepend(p); });
    trkSync();
  }
  function trkNumber(el){ const k=el.closest(".lk-row").dataset.k, s=TRAIL.data.settings[k], n=parseFloat(el.value); if(!isFinite(n)) return trkSet(k, null); trkSet(k, String(s.whole?Math.round(n):Math.min(Math.max(n, s.least), s.most))); }
  function trkSync(){      // the controls as the entry has them now
    const box=$("trail-look"); if(!box||!box.firstChild) return; const raw=fxText(box.dataset.doc), text=trkText(), mode=trkMode(text), sw=trkSwatches(); const all=trkMap(trkAllText()), rest=trkAllCan()&&trkEntries().filter(i=>i!==TRAIL.entry).map(i=>trkDrawn(trkMap(fxText("entry:"+i)), all));
    const top=box.querySelector(".lk-note"), note=!TRK.held&&TRK.note&&TRK.note.at===trkState()?TRK.note:null, moves=n=>n+" move"+(n===1?"":"s"); if(top){ top.classList.toggle("on", !!note); if(note){ top.firstChild.textContent=moves(note.changed)+" changed"+(note.kept.length?", "+note.kept.length+" kept "+(note.kept.length===1?"its":"their")+" own":""); top.lastChild.style.display=note.kept.length?"":"none"; } }
    box.querySelectorAll(".lk-tile[data-mode]").forEach(t=>{ const on=t.dataset.mode===mode; t.classList.toggle("on", on); t.setAttribute("aria-pressed", on); });
    box.querySelectorAll(".lk-do button").forEach(b=>{ b.disabled=b.dataset.do==="reset"?trkClean(text)===text:trkBare(text)===text; });
    if(box.querySelector(".lw-step")&&!LW.on){ lwHold(); lwSync(box.querySelector(".lw-step")); }
    box.querySelectorAll(".lk-row").forEach(r=>{ const k=r.dataset.k, set=(TRAIL.data.settings||{})[k]; if(!set) return; const own=trkOwn(text, k), v=own!==undefined?own:trkFalls(text, k); r.classList.toggle("own", own!==undefined); const from=rest&&trkApart(raw, k, rest)?"This Move":""; if(r.dataset.from!==from) r.dataset.from=from;
      if(set.color){ const h=trkHex(v), well=r.querySelector("input[type=color]"); if(document.activeElement!==well) well.value=h||"#000000"; well.classList.toggle("none", !h); r.querySelector(".v").value=own!==undefined?(trkHex(own)||own).toUpperCase():""; r.querySelector(".v").placeholder=h?h.toUpperCase():"Auto";
        const s=r.querySelector(".lk-sw"), sig=sw.join()+"|"+h; if(s.dataset.sig!==sig){ s.dataset.sig=sig; s.innerHTML=sw.map(c=>"<button style='background:"+c+"' title='"+c.toUpperCase()+"'"+(c===h?" class='on'":"")+" onclick='trkSet(\""+k+"\", \"0x"+c.slice(1).toUpperCase()+"\")'></button>").join(""); } }
      else { r.querySelector("input[type=range]").value=v; r.querySelector(".v").value=isFinite(+v)?String(+(+v).toFixed(2)):v; } });
  }
  // the pictures, one a frame, whenever what they show has changed and no slider is held
  function trkPics(){
    if(TRK.held||TRK.raf||TRK.sims===TRAIL.sims&&TRK.entry===TRAIL.entry) return; const box=$("trail-look"); if(!box||!box.firstChild||!box.offsetParent||!trkArt()) return;
    const todo=trkAll(), of=TRAIL.sims, at=TRAIL.entry; TRK.sims=of; TRK.entry=at;
    const next=()=>{ TRK.raf=0; if(TRAIL.sims!==of||TRAIL.entry!==at){ TRK.sims=null; return trkPics(); } const m=todo.shift(); if(!m) return; try{ trkPic(m, res=>{ if(TRK.sims===of&&TRK.entry===at&&!TRK.raf&&!res.stopped) TRK.raf=requestAnimationFrame(next); }); }catch(e){ TRK.raf=requestAnimationFrame(next); } };
    TRK.raf=requestAnimationFrame(next);
  }
  ["pointerup", "keyup"].forEach(ev=>window.addEventListener(ev, ()=>{ if(TRK.held){ TRK.held=false; requestAnimationFrame(trailDraw); } }));
  // which example shows a look best: the kit's own as `LOOK_FOR` has them, any other by what its row is made of: a picture left behind on a run, a straight streak on a
  // punch, a limb's sweep on a kick, a blade's on a sword, and a comet on something thrown
  function trkScene(mode, own){ const l=trkLook(mode), row=own||trkRow(mode), of=l?l.mode:mode, as=LOOK_FOR[of==="CUSTOM"?trkNear(row):of]; if(as) return as; const has=k=>trkOwn(row, k)!==undefined, sword=/sword/.test(trkOwn(row, "shape")||""); return has("sprite")?"run":has("thrust")||has("lead")?"punch":has("follows")||(sword&&has("reachFrom"))?"kick":sword?"slash":"egg"; }
  function trkArt(){      // the examples' pictures, read once
    if(!TRK.art){ TRK.art={}; let left=0; Object.keys(LOOK_PICS).forEach(k=>{ const im=TRK.art[k]=new Image(); left++; im.onload=im.onerror=()=>{ if(!--left){ TRK.ready=true; trkPics(); } }; im.src=LOOK_PICS[k]; }); }
    return TRK.ready;
  }
  // what the examples are played with: the project's trail on a fighter of their size, and a picture for one that smears its own
  function trkRun(d){ if(TRK.runOf!==d.run){ TRK.runOf=d.run; TRK.run=Object.assign({}, d.run, d.run.kit||{}, { kit:null, stats:{ floorHeadPosition:60 } }); TRK.run.sprites=Object.assign({}, TRK.run.sprites, { lookShoe:{ smear:{ total:1, frames:[[0]], syms:[{ img:"shoe", x:-7.5, y:-4.5, sx:1, sy:1, rot:0 }] } } }); } return TRK.run; }
  // one look on its example, with the open trail's own settings
  function trkPic(mode, then){
    const d=TRAIL.data, cv=TRK.pics[mode]; if(!cv||!d.run) return then({}); const worn=trkTo(trkFlat(fxText("entry:"+TRAIL.entry)), mode), scene=trkScene(mode, trkOwn(worn, "recipe")), move=LOOK_MOVES[scene];
    let text=worn; const put={ move:'"'+scene+'"', frontBox:"CollisionBoxType.CUSTOMB", backBox:move.raw.CUSTOMC?"CollisionBoxType.CUSTOMC":null, frames:null };
    if(scene==="run") Object.assign(put, { sprite:'"lookShoe"', spriteAnimation:'"smear"', spriteSize:"[15, 9]", stretch:"0", spacing:"4", bandStrength:"[[0, 0.6], [1, 0]]" }); Object.keys(put).forEach(k=>{ text=trkPut(text, k, put[k]); });
    trailAsk("tile", trailJob({ entries:[{ move:scene }], moves:{ [scene]:move }, defaults:trkDefaults(), looksRead:d.looksRead, run:trkRun(d), fps:60 }, 0, { text:text }), sim=>{ try{ trkPaint(cv, sim, move); } finally{ then(sim); } }); }
  function trkPaint(cv, sim, move){
    const was=TRAIL.imgs, pool=TRAIL.scratch, W=192, H=112, ctx=cv.getContext("2d"); TRAIL.imgs=Object.assign({}, was, TRK.art); TRAIL.scratch=TRK.scratch;
    try{
      const k=1/(sim.scale||1); cv.width=W; cv.height=H; ctx.imageSmoothingEnabled=false;
      let best=null; sim.frames.forEach(fr=>{ if(!fr.any||fr.after) return; const b={ x0:1e9, y0:1e9, x1:-1e9, y1:-1e9 }; trailReach([fr], (x, y)=>{ b.x0=Math.min(b.x0, x*k); b.y0=Math.min(b.y0, y*k); b.x1=Math.max(b.x1, x*k); b.y1=Math.max(b.y1, y*k); });
        const a=(b.x1-b.x0)*(b.y1-b.y0); if(!best||fr.f===move.show||(a>best.a&&best.fr.f!==move.show)) best={ a:a, fr:fr }; });      // (the frame the move is best seen at, else where the trail is largest)
      if(!best) return; const fr=best.fr, L=fr.layers, put1=(steps, g)=>{ trailPaint(ctx, steps, [g.Z*k, g.x-fr.x*g.Z*k, g.y-fr.y*g.Z*k], 1, 0); ctx.setTransform(1,0,0,1,0,0); ctx.globalAlpha=1; };
      const draw=g=>{ ctx.clearRect(0, 0, W, H); const pose=()=>{ trailPose(ctx, move, fr.f, g.Z, g.x, g.y, 1, 1); ctx.setTransform(1,0,0,1,0,0); }; put1(L.back, g); if(!move.over) pose(); put1(L.front, g); put1(L.screen, g); if(move.over) pose(); };
      let g={ Z:.5, x:W/2, y:H*.7 }; draw(g);      // (once small, to see how far what shows reaches, then to fill the tile)
      const p=ctx.getImageData(0, 0, W, H).data, q={ x0:W, y0:H, x1:0, y1:0 }; for(let y=0;y<H;y++) for(let x=0;x<W;x++) if(p[(y*W+x)*4+3]>40){ q.x0=Math.min(q.x0, x); q.y0=Math.min(q.y0, y); q.x1=Math.max(q.x1, x+1); q.y1=Math.max(q.y1, y+1); }
      const b=[(q.x0-g.x)/g.Z, (q.y0-g.y)/g.Z, (q.x1-g.x)/g.Z, (q.y1-g.y)/g.Z], Z=Math.min(3, (W-8)/(b[2]-b[0]), (H-8)/(b[3]-b[1])); draw({ Z:Z, x:W/2-(b[0]+b[2])/2*Z, y:H/2-(b[1]+b[3])/2*Z });
    } finally{ TRAIL.imgs=was; TRAIL.scratch=pool; }
  }
  function fxFold(el){ const r=fxRowOf(el), id=r.key+"|"+r.path.join("/"); FX.fold[id]=!FX.fold[id]; fxShow(); }
  // the Script panel: fields or text, for a script that can be either. (the Properties panel shows a trail's fields too)
  function fxShow(){
    const d=TRAIL.data, seg=$("fx-seg"), box=$("fx-box"), ed=$("hx-ed"); if(!d||!seg) return; const key=trailCodeKeyOf();
    const can=!!fxParse(fxText(key))&&(key.indexOf("entry:")===0||/Stats$/.test(((d.scriptRoles||{})[fxPathOf(key)]||{}).role||""));
    if(FX.view[key]===undefined) FX.view[key]=can?"fields":"script"; const fields=can&&FX.view[key]==="fields";
    seg.style.display=can?"":"none"; trailSwitch("fx-seg-fields", fields); trailSwitch("fx-seg-script", !fields);
    box.style.display=fields?"":"none"; ed.style.display=fields?"none":""; $("trail-code-run").style.display=fields||$("trail-code-text").readOnly?"none":""; document.querySelector('.zm[data-zoom="script"]').style.display=fields?"none":"";
    if(fields) fxDraw(box, key); else if(TRAIL.codeOn) hxPaint();
    const props=$("trail-fx"); if(props&&props.dataset.doc) fxDraw(props, props.dataset.doc); trkSync();
    if($("trail-anim-fx")) edAnimStatsFill();
  }
  function fxView(which){ const key=trailCodeKeyOf(), ta=$("trail-code-text"); if(which==="fields"&&ta.value!==fxText(key)) trailCodeRun(); FX.view[key]=which; fxShow(); if(which==="script") hxInput(true); }
  // ── THE SCRIPT EDITOR: colours a script as it is typed, checks it the way the game's script reader
  // reads it (the first thing it would stop at, said in words, where it is), and completes from the
  // published api, which Rust fetches from the community reference.
  const HX = { api:null, apiFm:null, apiAs3:null, lang:"hscript", as3probs:null, as3for:null, clipTy:null, apiNote:"", asked:false, on:false, lex:null, probs:[], probsFor:null, vars:{}, selfTy:null, pop:null, timer:0, LH:18, PAD:10 };
  const HX_KW = new Set("var final function if else for while do return break continue new switch case default try catch throw in true false null this inline cast untyped".split(" "));
  const AS3_KW = new Set("var const function if else for each while do return break continue new delete switch case default try catch finally throw in is as typeof instanceof void true false null undefined this super class interface extends implements package import public private protected internal static override final dynamic native get set with".split(" "));
  function hxKw(){ return HX.lang==="as3"?AS3_KW:HX_KW; }
  const HX_OPS = [">>>=", "===", "!==", "...", ">>>", "<<=", ">>=", "=>", "->", "==", "!=", "<=", ">=", "&&", "||", "++", "--", "+=", "-=", "*=", "/=", "%=", "|=", "&=", "^=", "<<", ">>", "??", "?."];
  const HX_GLOBALS = { match:"Match", camera:"Camera", stage:"Stage" };
  function hxGlobals(){ return HX.lang==="as3"?{}:HX_GLOBALS; }      // (the game's own globals: a package's code has none of them)
  const HX_BUILTIN = new Set("trace Math Std String Array Int Float Bool Dynamic StringTools Type Lambda Date Map haxe".split(" "));   // (the script language's own)
  // what the game itself has reported (the More Hscript Errors patch writes its script errors into a session's log)
  window.onTrailErrors = function(list){ HX.game = list||[]; if((HX.on||HX.json)&&TRAIL.codeOn){ hxProblems(); hxPaint(); } else hxGameOnly(); if(window.__peerQuiet) setTimeout(peerSoon, 0); };
  function hxGameOnly(){            // (no script is shown to check: what the game reported is shown all the same)
    if(!peerOwns("script")){ hxRowsDraw(HX.rowsPeer||null); return; }
    HX.rows=Object.assign({}, HX.on&&HX.rows&&!HX.rows.bare?HX.rows:{ bare:true, errs:0 }, { game:hxGameRows() });
    hxRowsDraw(HX.rows); if(!PEER.pane) hxConsoleAuto(hxErrSig([], HX.rows.game)); peerSoon();
  }
  function hxDocPath(){ const d=TRAIL.data; if(!d) return ""; const key=trailCodeKeyOf(); return key.indexOf("file:")===0?key.slice(5):key.indexOf("obj:")===0?(((d.run||{}).paths||{})[key.slice(4)]||""):(d.script||""); }
  function hxGame(){                // each report, and where in the open script it points (if it is this script's)
    const d=TRAIL.data||{}, cs=d.contentScripts||{}, ids=d.scriptIds||{}, path=hxDocPath(), none=!Object.keys(ids).length;
    // an origin is a script by its mod's id and its own ("hero/heroScript"), or a frame of one ("hero/hero:jab:frame3"); a warning names the content alone
    const of=e=>{ const o=String(e.origin||""), at=o.indexOf("/"), parts=o.slice(at+1).split(":"); return { mod:o.slice(0, Math.max(0, at)), parts:parts, file:ids[parts[0]]||cs[parts[0]] }; };
    return (HX.game||[]).filter(e=>{ const o=of(e); return (!e.origin||none||(o.mod?o.mod===d.resourceId:o.file!==undefined||/^(debugger|hscript)$/.test(o.parts[0]))); }).map(e=>{
      const o=of(e), parts=o.parts, inFrame=parts.length>=3, here=!inFrame&&!!o.file&&o.file===path&&e.line>0&&HX.starts&&e.line<=HX.starts.length;
      // (an error in a frame script names its animation and frame: the keyframe that holds that frame is the script to open)
      let frame=null; if(inFrame&&d.moves){ const n=+String(parts[2]).replace(/\D/g, ""), move=d.moves[parts[1]]; (move&&move.layers||[]).forEach(l=>{ if(l.type!=="FRAME_SCRIPT"||frame) return;
        const k=l.keyframes.find(q=>q.code&&n>=q.start&&n<q.start+q.length)||l.keyframes.find(q=>q.code&&n-1>=q.start&&n-1<q.start+q.length); if(k) frame=[parts[1], l.id, k.id, e.line||1]; }); }
      return { e:e, here:here, frame:frame, file:!here&&!inFrame&&o.file&&e.line>0?[o.file, e.line]:null, line:here?e.line:0, where:inFrame?"frame script of "+parts[1]+", "+parts[2].replace("frame", "frame ")+(e.line?", line "+e.line:""):(e.origin&&!here?parts[0]+(e.line?", line "+e.line:""):"") }; });
  }
  window.onTrailApi = function(table, err){
    HX.apiFm = table||null; if(HX.lang!=="as3"){ HX.api=HX.apiFm; HX.apiNote = table ? "api: "+(table.from||"") : (err||"no api"); }
    if(HX.on) hxCheck(true);
  };
  // a project kept as an SSF2 package: its own classes, to complete its ActionScript from
  window.onTrailAs3Api = function(table, err){
    HX.apiAs3 = table||null; if(HX.lang==="as3"){ HX.api=HX.apiAs3; HX.apiNote = table ? "api: "+(table.from||"") : (err||"no api"); }
    if(HX.on) hxCheck(true);
  };
  // what the compiler found in the frame's ActionScript (for the text it was asked about)
  window.onTrailAs3Check = function(code, res){
    if(HX.lang!=="as3"||code!==HX.src) return; const st=HX.starts||[0];
    HX.as3for=code; HX.as3probs=((res&&res.probs)||[]).map(p=>{ const ls=st[Math.min(st.length, p.line)-1]||0, le=p.line<st.length?st[p.line]-1:HX.src.length; return { s:Math.min(le, ls+p.col-1), e:le, m:p.message, lv:"err" }; });
    if(res&&res.error) HX.as3probs=[];
    hxCheck(true);
  };
  // the text as pieces: comments, strings, numbers, words and marks, each with where it starts and ends
  const BOM="\ufeff";      // (what Windows editors start a file with)
  function hxLex(src){
    const toks=[], errs=[], n=src.length; let i=0;
    const push=(t,s,e)=>toks.push({ t:t, v:src.slice(s,e), s:s, e:e });
    while(i<n){
      const c=src[i], s=i;
      if(c===" "||c==="\t"||c==="\n"||c==="\r"||c===BOM){ i++; continue; }
      if(c==="/"&&src[i+1]==="/"){ while(i<n&&src[i]!=="\n") i++; push("com",s,i); continue; }
      if(c==="/"&&src[i+1]==="*"){ const e=src.indexOf("*/",i+2); if(e<0){ errs.push({ s:s, e:s+2, m:"This comment is never closed", lv:"error" }); i=n; } else i=e+2; push("com",s,i); continue; }
      if(c==='"'||c==="'"){
        i++; while(i<n&&src[i]!==c){ if(src[i]==="\\") i++; i++; }
        if(i>=n){ errs.push({ s:s, e:s+1, m:"This string is never closed", lv:"error" }); i=n; } else i++;
        push("str",s,i); continue;
      }
      if((c>="0"&&c<="9")||(c==="."&&/[0-9]/.test(src[i+1]||""))){
        const m=/^(0[xX][0-9a-fA-F]+|(?:[0-9]+(?:\.(?![.A-Za-z_$])[0-9]*)?|\.[0-9]+)(?:[eE][+-]?[0-9]+)?)/.exec(src.slice(i,i+48)); i+=m[0].length; push("num",s,i); continue;
      }
      if(/[A-Za-z_$]/.test(c)){ i++; while(i<n&&/[\w$]/.test(src[i])) i++; push(hxKw().has(src.slice(s,i))?"kw":"id",s,i); continue; }
      let op=null; for(let k=0;k<HX_OPS.length;k++) if(src.startsWith(HX_OPS[k],i)){ op=HX_OPS[k]; break; }
      if(op){ i+=op.length; push("op",s,i); continue; }
      if("(){}[];,.:?@".indexOf(c)>=0){ i++; push("p",s,i); continue; }
      if("+-*/%=<>!&|^~".indexOf(c)>=0){ i++; push("op",s,i); continue; }
      errs.push({ s:s, e:s+1, m:"`"+c+"` doesn't belong here", lv:"error" }); i++; push("bad",s,i);
    }
    return { toks:toks, errs:errs };
  }
  // ── what the api says about a type
  function hxTypeOf(text){          // a declared type, as the class it names (and whether it is a list of them)
    const t=String(text||"").trim(), types=HX.api?HX.api.types:{};
    const arr=/^([A-Za-z_]\w*)\[\]$/.exec(t)||/^Array<([A-Za-z_]\w*)>$/.exec(t); if(arr) return { ty:null, arr:types[arr[1]]?arr[1]:null };
    const one=/^([A-Za-z_]\w*)$/.exec(t); return { ty:one&&types[one[1]]?one[1]:null, arr:null };
  }
  function hxLine(ty, seen){ const types=HX.api?HX.api.types:{}, out=[]; seen=seen||{}; if(!types[ty]||seen[ty]) return out; seen[ty]=1; out.push(ty);
    (types[ty].ext||[]).forEach(e=>{ hxLine(e, seen).forEach(x=>out.push(x)); }); return out; }
  function hxMember(ty, name){ const types=HX.api.types, line=hxLine(ty); for(let i=0;i<line.length;i++){ const m=types[line[i]].m.find(x=>x.n===name); if(m) return m; } return null; }
  function hxMembers(ty){ const types=HX.api.types, seen={}, out=[]; hxLine(ty).forEach(t=>types[t].m.forEach(m=>{ if(!seen[m.n]){ seen[m.n]=1; out.push(m); } })); return out; }
  // (every type it builds on is in the table, so a name it lacks is a name the api lacks)
  function hxClosed(ty){ const types=HX.api.types, seen={}; const walk=t=>{ if(seen[t]) return true; seen[t]=1; return !!types[t]&&(types[t].ext||[]).every(walk); }; return walk(ty); }
  function hxBase(name, vars, decl){ // what a bare name is: a variable of the script's, one the game hands it, or a class
    if(!HX.api) return { ty:null };
    if(decl[name]||Object.prototype.hasOwnProperty.call(vars, name)){ const v=vars[name]; if(!v) return { ty:null, name:name }; return v.slice(-2)==="[]"?{ ty:null, arr:v.slice(0,-2), name:name }:{ ty:v, name:name }; }
    if(name==="self") return { ty:HX.selfTy, name:name };
    if(HX.lang==="as3"&&HX.clipTy){ const m=hxMember(HX.clipTy, name); if(m) return m.k==="f"?{ fn:m, ty:null, name:name }:Object.assign({ name:name }, hxTypeOf(m.t)); }
    if(hxGlobals()[name]&&HX.api.types[hxGlobals()[name]]) return { ty:hxGlobals()[name], name:name };
    if(HX.api.vars[name]) return Object.assign({ name:name }, hxTypeOf(HX.api.vars[name]));
    if(HX.api.types[name]) return { ty:name, stat:true, name:name };
    return { ty:null, name:name };
  }
  // ── the check. it reads the script the way the game's reader does: one statement after another, each
  // ended by a ; unless it ends in a block, and stops at the first thing that reader would stop at
  function hxParse(src, lex){
    const T=lex.toks.filter(t=>t.t!=="com"), probs=lex.errs.slice(), vars={}, decl={}, unknown=[]; let p=0, mute=probs.length>0;
    function Stop(){}
    const peek=k=>T[p+(k||0)], is=(v,k)=>{ const t=T[p+(k||0)]; return !!t&&t.t!=="str"&&t.v===v; };
    const found=t=>t?", found `"+t.v+"`":", but the script ends";
    const fail=(tok, msg)=>{ if(!mute){ mute=true; const last=T[T.length-1]||{ s:0, e:0 }; probs.push({ s:tok?tok.s:Math.max(0,last.e-1), e:tok?tok.e:last.e, m:msg, lv:"error" }); } throw new Stop(); };
    const warn=(tok, msg)=>{ if(!mute) probs.push({ s:tok.s, e:tok.e, m:msg, lv:"warn" }); };
    const hint=(tok, msg)=>{ if(!mute) probs.push({ s:tok.s, e:tok.e, m:msg, lv:"hint" }); };
    const want=(v, why)=>{ if(is(v)) return T[p++]; const t=peek(); fail(t||null, "Expected `"+v+"` "+(why||"")+found(t)); };
    const setVar=(name, e)=>{ const ty=e?(e.arr?e.arr+"[]":(e.stat?null:e.ty))||null:null; vars[name]=Object.prototype.hasOwnProperty.call(vars, name)&&vars[name]!==ty?null:ty; };
    (HX.shared||[]).forEach(n=>{ decl[n]=1; });      // (a frame script runs among the names its entity's own script makes)
    // names the script makes its own anywhere in it (a class's name used for a variable is the variable)
    for(let i=0;i<T.length-1;i++){ const a=T[i], b=T[i+1]; if(b.t!=="id") continue;
      if(a.t==="kw"&&(a.v==="var"||a.v==="final"||a.v==="function"||a.v==="catch")) decl[b.v]=1;
      if(a.v==="("&&T[i-1]&&(T[i-1].v==="for"||T[i-1].v==="catch")) decl[b.v]=1; }
    // brackets first: one left open or closed twice is the clearest thing to say
    (function(){ const open=[], pair={ ")":"(", "]":"[", "}":"{" };
      for(let i=0;i<T.length;i++){ const t=T[i]; if(t.t!=="p") continue;
        if(t.v==="("||t.v==="["||t.v==="{") open.push(t);
        else if(pair[t.v]){ const o=open.pop(); if(!o){ if(!mute){ probs.push({ s:t.s, e:t.e, m:"There's nothing open for this `"+t.v+"` to close", lv:"error" }); mute=true; } return; }
          if(o.v!==pair[t.v]){ if(!mute){ probs.push({ s:t.s, e:t.e, m:"This `"+t.v+"` doesn't match the `"+o.v+"` on line "+hxLineOf(src, o.s)+", which needs a `"+({ "(":")", "[":"]", "{":"}" })[o.v]+"`", lv:"error" }); mute=true; } return; } } }
      if(open.length&&!mute){ const o=open[open.length-1]; probs.push({ s:o.s, e:o.e, m:"This `"+o.v+"` is never closed", lv:"error" }); mute=true; } })();
    function closeAngle(){ const t=peek(); if(t&&(t.v===">>"||t.v===">>>"||t.v===">=")){ const rest=t.v.slice(1); T.splice(p, 1, { t:"op", v:">", s:t.s, e:t.s+1 }, { t:"op", v:rest, s:t.s+1, e:t.e }); } want(">", "to close the type's <"); }
    function type(){
      if(is("?")) p++;
      if(is("(")){ p++; if(!is(")")){ type(); while(is(",")){ p++; type(); } } want(")", "to close the type"); }
      else if(is("{")){ p++; while(!is("}")){ if(!peek()) fail(null, "This type's `{` is never closed"); if(is("?")) p++; if(is("var")) p++; p++; if(is(":")){ p++; type(); } if(is(",")||is(";")) p++; } p++; }
      else { const t=peek(); if(!t||(t.t!=="id"&&t.t!=="kw")) fail(t||null, "Expected a type"+found(t)); p++; while(is(".")&&peek(1)&&peek(1).t==="id") p+=2;
        if(is("<")){ p++; type(); while(is(",")){ p++; type(); } closeAngle(); } }
      while(is("->")){ p++; type(); }
    }
    function params(){
      while(!is(")")){ if(is("?")) p++; const n=peek(); if(!n||n.t!=="id") fail(n||null, "Expected an argument's name"+found(n)); p++; decl[n.v]=1; vars[n.v]=null;
        if(is(":")){ p++; type(); } if(is("=")){ p++; expr(); } if(is(",")) p++; else break; }
      want(")", "to close the arguments");
    }
    function args(c){
      let n=0; if(is(c)){ p++; return 0; }
      for(;;){ expr(); n++; if(is(",")){ const k=T[p++]; if(is(c)){ if(c==="]") break; warn(k, "Extra `,` before the `)`"); break; } continue; } break; }      // (a list may end in a comma)
      want(c, c===")"?"to close the call":"to close the list"); return n;
    }
    function field(e, f){
      if(!HX.api||!e.ty) return { ty:null, blk:false };
      const m=hxMember(e.ty, f.v);
      if(!m){ if(hxClosed(e.ty)) hint(f, "`"+f.v+"` isn't in the "+e.ty+" api"+(e.name?" (`"+e.name+"` is a "+e.ty+" here)":"")); return { ty:null, blk:false }; }
      if(m.k==="f") return { fn:m, own:e.name==="self", ty:null, blk:false };
      return Object.assign({ blk:false }, hxTypeOf(m.t));
    }
    function call(e, n, at, lit){
      if(!e.fn) return { ty:null, blk:false };
      if(e.own&&lit&&HX.anims&&e.fn.n==="playAnimation"){ const name=lit.v.slice(1, -1); if(!HX.anims[name]) warn(lit, "This entity has no animation called "+lit.v); }
      const a=e.fn.a; if(n<a[0]||(a[1]!==null&&n>a[1])) warn(at, "`"+e.fn.n+"` takes "+(a[1]===null?a[0]+" or more":a[0]===a[1]?a[0]:a[0]+" to "+a[1])+" argument"+(a[1]===1?"":"s")+", not "+n);
      return Object.assign({ blk:false }, hxTypeOf(e.fn.t));
    }
    function fn(){
      if(peek()&&peek().t==="id"){ decl[peek().v]=1; p++; }
      want("(", "for the function's arguments"); params(); if(is(":")){ p++; type(); }
      const b=expr(); return { blk:b.blk, ty:null };
    }
    function struct(t){
      const v=t.v, name=n=>{ if(!n||n.t!=="id") fail(n||null, "Expected a name"+found(n)); p++; decl[n.v]=1; return n.v; };
      if(t.t==="kw") switch(v){
        case "if": { want("(", "after `if`"); expr(); want(")", "to close the test"); const a=expr(); if(is(";")&&is("else", 1)) p++; if(is("else")){ p++; const b=expr(); return { blk:b.blk, ty:null }; } return { blk:a.blk, ty:null }; }
        case "var": case "final": { const n=name(peek()); if(is(":")){ p++; type(); } if(is("=")){ p++; const r=expr(); setVar(n, r); return { blk:r.blk, ty:null }; } return { blk:false, ty:null }; }
        case "while": { want("(", "after `while`"); expr(); want(")", "to close the test"); const b=expr(); return { blk:b.blk, ty:null }; }
        case "do": { expr(); if(is(";")&&is("while", 1)) p++; if(!is("while")) fail(peek()||null, "Expected `while` after the body of `do`"+found(peek())); p++; want("(", "after `while`"); expr(); want(")", "to close the test"); return { blk:false, ty:null }; }
        case "for": { want("(", "after `for`"); const n=name(peek()); let two=false; if(is("=>")){ p++; vars[name(peek())]=null; two=true; }
          if(!is("in")) fail(peek()||null, "Expected `in` after the name"+found(peek())); p++; const it=expr(); if(two||!it.arr) vars[n]=null; else setVar(n, { ty:it.arr });
          want(")", "to close the `for (`"); const b=expr(); return { blk:b.blk, ty:null }; }
        case "break": case "continue": return { blk:false, ty:null };
        case "else": fail(t, "This `else` has no `if` before it");
        case "inline": if(!is("function")) fail(peek()||null, "Expected `function` after `inline`"+found(peek())); p++; return fn();
        case "function": return fn();
        case "return": { if(is(";")) return { blk:false, ty:null }; const r=expr(); return { blk:r.blk, ty:null }; }
        case "new": { let last=peek(); if(!last||last.t!=="id") fail(last||null, "Expected a class after `new`"+found(last)); p++;
          while(is(".")){ p++; last=peek(); if(!last||last.t!=="id") fail(last||null, "Expected a name after the `.`"+found(last)); p++; }
          if(is("<")){ p++; type(); while(is(",")){ p++; type(); } closeAngle(); }
          want("(", "after the class"); args(")"); return { blk:false, ty:HX.api&&HX.api.types[last.v]&&!decl[last.v]?last.v:null }; }
        case "throw": { expr(); return { blk:false, ty:null }; }
        case "try": { expr(); let b=null; while(is("catch")){ p++; want("(", "after `catch`"); vars[name(peek())]=null; if(is(":")){ p++; type(); } want(")", "to close the `catch (`"); b=expr(); }
          if(!b) fail(peek()||null, "Expected `catch` after the body of `try`"+found(peek())); return { blk:b.blk, ty:null }; }
        case "switch": { expr(); want("{", "after what is switched on");
          for(;;){ const c=peek(); if(!c) fail(null, "This switch's `{` is never closed"); if(c.v==="}"&&c.t==="p"){ p++; break; }
            if(c.v==="case"){ p++; for(;;){ expr(); if(is(",")){ p++; continue; } break; } want(":", "after the case's values"); }
            else if(c.v==="default"){ p++; want(":", "after `default`"); }
            else fail(c, "Expected `case` or `default`"+found(c));
            while(peek()&&!is("case")&&!is("default")&&!is("}")) full(); }
          return { blk:true, ty:null }; }
        case "case": case "default": case "catch": case "in": fail(t, "`"+v+"` can't go here");
        default: return { ty:null, blk:false, name:v };          // (true, false, null, this, cast, untyped)
      }
      if(HX.api&&!mute&&!decl[v]&&!Object.prototype.hasOwnProperty.call(vars, v)&&v!=="self"&&!hxGlobals()[v]&&!HX.api.vars[v]&&!HX.api.types[v]&&!HX_BUILTIN.has(v)) unknown.push(t);
      return Object.assign({ blk:false }, hxBase(v, vars, decl));
    }
    function expr(){
      const t=peek(); if(!t) fail(null, "The script ends too soon: a value is missing");
      if(t.t==="num"||t.t==="str"||t.t==="bad"){ p++; return next({ ty:null, blk:false }); }
      if(t.t==="kw"||t.t==="id"){ p++; return next(struct(t)); }
      if(t.v==="("){ p++;
        const close=hxClose(T, p-1); if(close>=0&&T[close+1]&&T[close+1].v==="->"){ params(); want("->"); const b=expr(); return { blk:b.blk, ty:null }; }
        const e=expr(); if(is(":")){ p++; type(); } want(")", "to close the `(`"); return next({ ty:e.ty, arr:e.arr, fn:e.fn, paren:true, blk:false }); }
      if(t.v==="{"){ p++;
        if(is("}")){ p++; return next({ blk:true, obj:true, ty:null }); }
        const a=peek(), b=peek(1);
        if(a&&(a.t==="id"||a.t==="str"||a.t==="kw")&&b&&b.v===":"&&b.t==="p"){
          for(;;){ const k=peek(); if(!k||(k.t!=="id"&&k.t!=="str"&&k.t!=="kw")) fail(k||null, "Expected a field's name"+found(k)); p++; want(":", "after the field's name"); expr(); if(is(",")){ p++; if(is("}")) break; continue; } break; }
          want("}", "to close the object (or a `,` before its next field)"); return next({ blk:true, obj:true, ty:null }); }
        while(!is("}")){ if(!peek()) fail(null, "There's a `{` that never gets closed"); full(); }
        p++; return { blk:true, ty:null }; }
      if(t.v==="["){ p++; args("]"); return next({ ty:null, blk:false }); }
      if(t.v==="@"){ p++; if(is(":")) p++; p++; if(is("(")){ p++; args(")"); } return expr(); }
      if(t.t==="op"&&(t.v==="-"||t.v==="!"||t.v==="++"||t.v==="--"||t.v==="~")){ p++; expr(); return { blk:false, ty:null }; }
      fail(t, "`"+t.v+"` can't go here");
    }
    function next(e){
      const t=peek(); if(!t) return e;
      if(t.t==="op"){
        if(t.v==="->"){ p++; if(e.name) decl[e.name]=1; const b=expr(); return { blk:b.blk, ty:null }; }
        if(t.v==="++"||t.v==="--"){ if(e.blk||e.paren) return e; p++; return next({ blk:false, ty:null }); }
        p++; const r=expr(); if(t.v==="="&&e.name&&(e.name!=="self"||decl.self)){ if(decl[e.name]) setVar(e.name, r); else decl[e.name]=1; }   // (a name first written to is made by that, but `self` is the game's)
        return { blk:r.blk, ty:null };
      }
      if(t.t!=="p") return e;
      if(t.v==="."||t.v==="?."){ p++; const f=peek(); if(!f||(f.t!=="id"&&f.t!=="kw")) fail(f||null, "Expected a name after the `.`"+found(f)); p++; return next(field(e, f)); }
      if(t.v==="("){
        if(e.blk&&!e.obj&&/\n/.test(src.slice(T[p-1].e, t.s))) warn(t, "this `(` is read as a call of the block above it: put a `;` after the `}`");
        p++; const lit=peek()&&peek().t==="str"&&peek(1)&&(peek(1).v===","||peek(1).v===")")?peek():null; const n=args(")"); return next(call(e, n, t, lit)); }
      if(t.v==="["){ p++; expr(); want("]", "to close the `[`"); return next({ blk:false, ty:e.arr||null }); }
      if(t.v==="?"){ p++; expr(); want(":", "for the other side of the `?`"); const b=expr(); return { blk:b.blk, ty:null }; }
      return e;
    }
    function full(){
      const e=expr(), t=peek(); if(t&&t.v===";"&&t.t==="p"){ p++; return; } if(!t||e.blk) return;
      const prev=T[p-1]; fail(prev, "a `;` is missing after `"+prev.v+"`");
    }
    while(p<T.length){
      const was=p;
      try{ full(); }catch(x){ if(!(x instanceof Stop)) throw x; while(p<T.length&&T[p].v!==";") p++; p++; }
      if(p<=was) p=was+1;
    }
    // a name nothing in the script makes and the api does not have: the game stops there, and More Hscript Errors shows it
    const told={}; unknown.forEach(t=>{ if(decl[t.v]||told[t.v]) return; told[t.v]=1; probs.push({ s:t.s, e:t.e, m:"Unknown variable: "+t.v, lv:"warn" }); });
    return { probs:probs, vars:vars, decl:decl };
  }
  // the first thing the game's reader would stop at in a script that is not the open one: its line and what it is
  function hxErrorIn(code){
    const was=[HX.api, HX.lang]; HX.api=null; HX.lang="hscript";
    try{ const p=hxParse(code, hxLex(code)).probs.find(x=>x.lv==="error"); return p?{ line:hxLineOf(code, p.s), msg:p.m }:null; }catch(x){ return null; } finally{ HX.api=was[0]; HX.lang=was[1]; }
  }
  function hxClose(T, i){ let d=0; for(let k=i;k<T.length;k++){ const t=T[k]; if(t.t!=="p") continue; if(t.v==="("||t.v==="["||t.v==="{") d++; else if(t.v===")"||t.v==="]"||t.v==="}"){ d--; if(d===0) return k; } } return -1; }
  function hxLineOf(src, at){
    // (the open script's lines are already known by where they start: counting to each name from the top was most of a keystroke)
    if(src===HX.src&&HX.startsOf===src){ let lo=0, hi=HX.starts.length; while(lo<hi){ const m=(lo+hi)>>1; if(HX.starts[m]<=at) lo=m+1; else hi=m; } return Math.max(1, lo); }
    let n=1; for(let i=0;i<at&&i<src.length;i++) if(src.charCodeAt(i)===10) n++; return n; }
  // ── the editor's own parts
  function hxEls(){ return { ta:$("trail-code-text"), hl:$("hx-hl"), gut:$("hx-gut"), probs:$("hx-probs"), sig:$("hx-sig"), box:$("hx-ed") }; }
  function hxSelfOf(){              // what `self` is in the open script: the kind of object the project says runs it
    const d=TRAIL.data; if(!d||!HX.api) return null; const key=trailCodeKeyOf();
    if(HX.lang==="as3"){ const c=hxClipOf(key); HX.clipTy=c&&HX.api.types[c.short]?c.short:null; const m=HX.clipTy&&hxMember(HX.clipTy, "self"); return m&&m.t&&HX.api.types[m.t]?m.t:null; }
    const fr=frameDoc(key); if(fr){ const ent=(d.entities||[]).find(x=>x.file===fr.move.entity), kind=String((ent&&ent.kind)||"").toLowerCase().split("_").map(w=>w.charAt(0).toUpperCase()+w.slice(1)).join(""); return HX.api.types[kind]?kind:null; }
    const path=key.indexOf("file:")===0?key.slice(5):key.indexOf("obj:")===0?((d.run||{}).paths||{})[key.slice(4)]:(d.script||"");
    const f=(d.files||[]).find(x=>x.path===path); if(!f||!f.object) return null;
    const cls=String(f.object).toLowerCase().split("_").map(w=>w.charAt(0).toUpperCase()+w.slice(1)).join(""); return HX.api.types[cls]?cls:null;
  }
  // the language a script is in: a frame script's layer says, a file's .meta says, else it is the game's script
  function hxLangOf(key){
    const fr=frameDoc(key); if(fr) return fr.layer.language||"hscript";
    if(key.indexOf("file:")===0&&/\.(json|fraytools|entity|meta|palettes)$/i.test(key)) return "json";      // (the format's own files are json)
    const path=key.indexOf("file:")===0?key.slice(5):hxDocPath(), f=((TRAIL.data||{}).files||[]).find(x=>x.path===path);
    return (f&&f.language)||(/\.as$/i.test(path)?"as3":"hscript");
  }
  // the clip a frame's ActionScript runs in (a project kept as an SSF2 package says which clip each animation shows)
  function hxClipOf(key){
    const fr=frameDoc(key), d=TRAIL.data; if(!fr||!d) return null;
    const c=(d.frameClasses||[]).find(x=>x.anim===fr.name.split("::").pop()&&edEntKey(String(x.entity))===fr.move.entity);
    return c?{ entity:c.entity, anim:c.anim, cls:c["class"], short:String(c["class"]).split(".").pop(), start:fr.kf.start }:null;
  }
  function hxOpen(){                // (the code view shows another text)
    fxShow();
    const el=hxEls(); if(!el.ta) return; const key=trailCodeKeyOf(); if(SH.open&&SH.open.key!==key) shClose();
    HX.lang = hxLangOf(key); HX.on = (key.indexOf("file:")!==0 || /\.(hx|as)$/.test(key)) && (HX.lang==="hscript" || HX.lang==="as3");
    HX.api = HX.lang==="as3" ? HX.apiAs3 : HX.apiFm; HX.as3probs=null; HX.as3for=null;
    if(HX.lang==="as3"&&!HX.apiAs3&&HX.as3asked!==(TRAIL.data||{}).path&&TRAIL.data){ HX.as3asked=TRAIL.data.path; ipcSend("@@trail:as3api:"+JSON.stringify({ project:TRAIL.data.path })); } HX.wrap = TRAIL.code==="entry"; HX.probs=[]; HX.probsFor=null; hxPopShut();
    HX.json=HX.lang==="json"; el.box.classList.toggle("plain", !HX.on&&!HX.json); el.box.classList.toggle("wrap", HX.wrap);
    if(!HX.apiFm&&!HX.asked){ HX.asked=true; ipcSend("@@trail:api"); }
    ipcSend("@@trail:errors");
    el.ta.scrollTop=0; el.ta.scrollLeft=0; hxInput(true); hxGoPending();
  }
  function hxInput(now){
    const el=hxEls(); HX.src=el.ta.value; HX.lex=HX.on?hxLex(HX.src):HX.json?jsonLex(HX.src):{ toks:[], errs:[] };
    HX.starts=[0]; for(let i=HX.src.indexOf("\n"); i>=0; i=HX.src.indexOf("\n", i+1)) HX.starts.push(i+1); HX.startsOf=HX.src;
    hxPaint(); if(SH.open&&$("sh-pop")) shDraw(); clearTimeout(HX.timer); if(now) hxCheck(); else HX.timer=setTimeout(hxCheck, 220); hxFnsSoon();
  }
  function hxCheck(){
    const el=hxEls(); if(!el.ta) return;
    if(HX.json){ HX.probs=jsonCheck(HX.src, HX.lex||jsonLex(HX.src)).concat(jsonTypes(HX.lex||jsonLex(HX.src))).sort((a, b)=>a.s-b.s); HX.probsFor=HX.src; HX.vars={}; HX.decl={}; hxPaint(); hxProblems(); return; }
    if(!HX.on){ HX.probs=[]; el.probs.innerHTML=""; el.sig.textContent=""; return; }
    HX.selfTy=hxSelfOf(); HX.anims=null; HX.shared=null;
    { const fr=frameDoc(trailCodeKeyOf()); if(fr&&TRAIL.data){ const path=(TRAIL.data.contentScripts||{})[fr.move.entityId]; HX.shared=(TRAIL.data.scriptNames||{})[path]||null; HX.anims={}; ((TRAIL.data.entities||[]).find(x=>x.file===fr.move.entity)||{ animations:[] }).animations.forEach(a=>{ HX.anims[a]=1; }); } }
    if(TRAIL.data&&hxDocPath()===TRAIL.data.script){ HX.anims={}; (TRAIL.data.animations||[]).forEach(a=>{ HX.anims[a]=1; }); }
    let out; try{ out=hxParse(HX.src, HX.lex||hxLex(HX.src)); }catch(x){ out={ probs:[{ s:0, e:0, m:"Couldn't check this script: "+x.message, lv:"warn" }], vars:{}, decl:{} }; }
    // ActionScript is checked by compiling it into its clip, the way publishing does: what the compiler says, and the text's own unclosed brackets and strings
    if(HX.lang==="as3"){ out.probs=((HX.lex&&HX.lex.errs)||[]).concat(HX.as3for===HX.src?(HX.as3probs||[]):[]); hxAs3Ask(); }
    const caret=el.ta.selectionStart;        // (a name still being typed is not yet a name to remark on)
    HX.probs=out.probs.filter(x=>!(x.lv==="hint"&&x.e===caret&&document.activeElement===el.ta)).sort((a,b)=>a.s-b.s); HX.probsFor=HX.src; HX.vars=out.vars; HX.decl=out.decl; hxPaint(); hxProblems();
  }
  // ── what the format has at each place of its own files (`formatKeys`, from src/fraytools_format.jsonc), by the kind of
  // file open: a manifest, an entity, a .meta, the project file, a palette collection
  function jsonSpec(){ const m=/^file:(?:.*\/)?(manifest\.json)$|\.(entity|meta|fraytools|palettes)$/i.exec(TRAIL.code||""); return (m&&((TRAIL.data||{}).formatKeys||{})[m[1]?"manifest":m[2].toLowerCase()])||{}; }
  // the file read word by word: the keys each object has and the texts each place holds, every value with its place, and
  // where the caret is (in an object where a key goes, or at a value's place), with the word it is in
  function jsonWalk(lex, caret){
    const toks=lex.toks.filter(t=>t.t!=="com"), st=[], keys={}, texts={}, vals=[]; let at=null;
    // (each open object or list keeps the place it is at, so a value's place is one join)
    const inside=()=>st.length?st[st.length-1].at:"", here=()=>{ const top=st[st.length-1]; return !top?"":(top.at?top.at+"/":"")+(top.arr?"[]":top.key); };
    const see=()=>{ const top=st[st.length-1]; return !top?{ want:"value", path:"" }:(!top.arr&&top.want==="key")?{ want:"key", path:inside(), has:top.keys.slice() }:(top.arr||top.want==="value")?{ want:"value", path:here() }:null; };
    for(const t of toks){
      const top=st[st.length-1], word=t.t==="str"||t.t==="bad"||t.t==="id"||t.t==="num"||t.t==="kw";
      if(caret!==undefined&&!at&&t.s>=caret) at=Object.assign({ from:caret, to:caret, word:"" }, see()||{ want:null });
      if(caret!==undefined&&!at&&word&&t.s<caret&&caret<=t.e){ const k=(t.key&&top)?{ want:"key", path:inside(), has:top.keys.filter(x=>x!==t.v.slice(1, -1)), named:true }:see();
        at=Object.assign({ from:t.s, to:t.t==="bad"?caret:t.e, word:t.v.slice(0, caret-t.s).replace(/^"/, ""), own:t.v.replace(/^"|"$/g, "") }, k||{ want:null }); }
      if(t.v==="{"||t.v==="["){ vals.push({ t:t, path:here(), is:t.v==="{"?"object":"array" }); const p=here(); if(top&&!top.arr) top.want="comma"; st.push(t.v==="["?{ arr:true, at:p }:{ arr:false, at:p, key:null, want:"key", keys:[] }); continue; }
      if(t.v==="}"||t.v==="]"){ st.pop(); continue; }
      if(!top) continue;
      if(t.v===":"&&!top.arr){ top.want="value"; continue; }
      if(t.v===","){ if(!top.arr){ top.want="key"; top.key=null; } continue; }
      if(!word) continue;
      if(!top.arr&&(t.key||top.want==="key")){ top.key=t.v.replace(/^"|"$/g, ""); top.keys.push(top.key); (keys[inside()]=keys[inside()]||{})[top.key]=1; continue; }
      const p=here(); vals.push({ t:t, path:p, is:t.t==="num"?"number":t.t==="kw"?(t.v==="null"?"null":"boolean"):"string" });
      if(t.t==="str"){ (texts[p]=texts[p]||{})[t.v.slice(1, -1)]=1; } if(!top.arr) top.want="comma";
    }
    if(caret!==undefined&&!at) at=Object.assign({ from:caret, to:caret, word:"" }, see()||{ want:null });
    return { keys:keys, texts:texts, vals:vals, at:at };
  }
  // what a place of the format takes: its json types, and the texts it lists or finds
  function jsonTakes(spec, texts){
    if(Array.isArray(spec)) return { types:["string"], texts:spec };
    if(typeof spec!=="string"||!spec) return null;
    if(spec[0]==="=") return { types:["string", "null"], texts:Object.keys(texts[spec.slice(1)]||{}) };
    if(spec==="@id") return { types:["string", "null"], texts:Object.keys((TRAIL.data||{}).scriptIds||{}).sort() };
    return { types:spec.split("|"), texts:[] };
  }
  // a value of another json type than the format has at its place
  function jsonTypes(lex){
    const spec=jsonSpec(), w=jsonWalk(lex), a={ object:"an object", array:"a list", string:"text in double quotes", number:"a number", boolean:"true or false", null:"null" };
    return w.vals.filter(v=>v.t.t!=="bad"&&v.t.t!=="id").map(v=>{ const k=jsonTakes(spec[v.path], w.texts); if(!k||k.types.indexOf(v.is)>=0) return null;
      const name=v.path.split("/").filter(x=>x!=="[]").pop()||"this"; return { s:v.t.s, e:v.t.e, m:name+" takes "+k.types.map(x=>a[x]||x).join(" or "), lv:"warn" }; }).filter(Boolean);
  }
  // completion in one of the format's files: the keys its place has (the format's and the ones the file uses there
  // already), or the values its place takes
  function jsonComplete(forced){
    const el=hxEls(), ta=el.ta; if(ta.readOnly||ta.selectionStart!==ta.selectionEnd){ hxPopShut(); return; }
    const src=ta.value, caret=ta.selectionStart, w=jsonWalk(HX.src===src&&HX.lex?HX.lex:jsonLex(src), caret), at=w.at, spec=jsonSpec(); if(!at||!at.want){ hxPopShut(); return; }
    let items=[];
    if(at.want==="key"){
      const pre=at.path?at.path+"/":"", all={}; Object.keys(spec).forEach(p=>{ if(p.indexOf(pre)===0&&p.slice(pre.length).indexOf("/")<0) all[p.slice(pre.length)]=spec[p]; });
      Object.keys(w.keys[at.path]||{}).forEach(k=>{ if(!(k in all)) all[k]=""; });
      const colon=/^\s*:/.test(src.slice(at.to));
      items=Object.keys(all).filter(k=>k!=="[]"&&at.has.indexOf(k)<0&&!(all[k]===""&&k===at.own)).map(k=>{ const takes=jsonTakes(all[k], w.texts), ty=takes?takes.types.filter(x=>x!=="null")[0]:"", opens=!colon&&!at.named&&(ty==="object"||ty==="array"||ty==="string");
        return { n:k, k:"v", s:takes?(Array.isArray(all[k])?all[k].join(" | "):takes.types.join(" | ")):"in this file", d:"", put:JSON.stringify(k)+(colon||at.named?"":": "+(ty==="object"?"{}":ty==="array"?"[]":ty==="string"?'""':"")), back:opens?1:0 }; });
    } else {
      const takes=jsonTakes(spec[at.path], w.texts)||{ types:[], texts:[] }, seen={}, add=(n, put, s)=>{ if(!seen[n]){ seen[n]=1; items.push({ n:n, k:"l", s:s, d:"", put:put }); } };
      takes.texts.forEach(v=>add(v, JSON.stringify(v), ""));
      Object.keys(w.texts[at.path]||{}).forEach(v=>{ if(v!==at.word&&v.length<60) add(v, JSON.stringify(v), "in this file"); });
      if(takes.types.indexOf("boolean")>=0){ add("true", "true", ""); add("false", "false", ""); }
      if(takes.types.indexOf("null")>=0) add("null", "null", "");
    }
    items=items.map(x=>{ const m=at.word?hxMatch(x.n, at.word):{ rank:0, at:null }; if(m) x.hit=m.at; return m?[m.rank, x]:null; }).filter(Boolean).sort((p, q)=>p[0]-q[0]||(p[1].n<q[1].n?-1:p[1].n>q[1].n?1:0)).map(p=>p[1]);
    if(!items.length||(!forced&&!at.word&&src[caret-1]!=='"')||(items.length===1&&items[0].n===at.word&&at.to===caret)){ hxPopShut(); return; }
    HX.pop={ items:items.slice(0, 200), sel:0, from:at.from, to:at.to, at:caret, of:"" }; hxPaint(); hxPopDraw();
  }
  // ── JSON (a project's .fraytools, its manifest, an entity): its words as the highlighter paints them (a key as a type, a
  // string, a number, true/false/null as a keyword), and what is wrong with it: where it stops being json, and a key given twice
  function jsonLex(src){
    const toks=[], n=src.length; let i=0;
    while(i<n){ const c=src[i];
      if(c===" "||c==="\t"||c==="\n"||c==="\r"||c===BOM){ i++; continue; }
      if(c==="/"&&src[i+1]==="/"){ let j=src.indexOf("\n", i); if(j<0) j=n; toks.push({ t:"com", s:i, e:j }); i=j; continue; }
      if(c==="/"&&src[i+1]==="*"){ let j=src.indexOf("*/", i+2); j=j<0?n:j+2; toks.push({ t:"com", s:i, e:j }); i=j; continue; }
      if(c==='"'){ let j=i+1; while(j<n&&src[j]!=='"'&&src[j]!=="\n"){ if(src[j]==="\\") j++; j++; } const ok=src[j]==='"'; toks.push({ t:ok?"str":"bad", s:i, e:ok?j+1:j, v:src.slice(i, ok?j+1:j) }); i=ok?j+1:j; continue; }
      const num=/^-?(0|[1-9]\d*)(\.\d+)?([eE][+-]?\d+)?/.exec(src.slice(i, i+64)); if(num&&num[0]&&num[0]!=="-"){ toks.push({ t:"num", s:i, e:i+num[0].length, v:num[0] }); i+=num[0].length; continue; }
      const w=/^[A-Za-z_$][\w$]*/.exec(src.slice(i, i+64)); if(w){ toks.push({ t:/^(true|false|null)$/.test(w[0])?"kw":"id", s:i, e:i+w[0].length, v:w[0] }); i+=w[0].length; continue; }
      toks.push({ t:"p", s:i, e:i+1, v:c }); i++; }
    // (a string before a colon is a key: painted as a name, not as text)
    const code=toks.filter(t=>t.t!=="com"); for(let k=0;k<code.length-1;k++) if(code[k].t==="str"&&code[k+1].v===":") code[k].key=true;
    toks.forEach(t=>{ if(t.key) t.t="id"; }); return { toks:toks, errs:[] };
  }
  function jsonCheck(src, lex){
    const toks=lex.toks.filter(t=>t.t!=="com"), probs=[]; let i=0;
    const err=(t, m)=>{ throw { s:t?t.s:src.length, e:t?t.e:src.length, m:m, lv:"error" }; }, peek=()=>toks[i], next=()=>toks[i++];
    const value=()=>{ const t=next(); if(!t) err(null, "the file ends where a value should be");
      if(t.v==="{"){ const seen={}; if(peek()&&peek().v==="}"){ i++; return; }
        for(;;){ const k=next(); if(!k||!(k.key||k.t==="str")) err(k, k&&k.t==="bad"?"a string that is never closed":"a key (a string in double quotes) should be here");
          const name=k.v.slice(1, -1); if(seen[name]) probs.push({ s:k.s, e:k.e, m:"\""+name+"\" is in here twice. Only the last one counts.", lv:"warn" }); seen[name]=1;
          const c=next(); if(!c||c.v!==":") err(c||k, "a colon should follow the key"); value();
          const d=next(); if(d&&d.v==="}") return; if(!d||d.v!==",") err(d, "a comma or } should be here"); if(peek()&&peek().v==="}") err(d, "a comma before } is not json"); } }
      if(t.v==="["){ if(peek()&&peek().v==="]"){ i++; return; }
        for(;;){ value(); const d=next(); if(d&&d.v==="]") return; if(!d||d.v!==",") err(d, "a comma or ] should be here"); if(peek()&&peek().v==="]") err(d, "a comma before ] is not json"); } }
      if(t.t==="str"||t.t==="num"||t.t==="kw") return; if(t.t==="bad") err(t, "a string that is never closed");
      err(t, t.t==="id"?"\""+t.v+"\" is not a json value (a string needs double quotes)":"\""+t.v+"\" should not be here"); };
    try{ if(!toks.length) return []; value(); if(i<toks.length) err(toks[i], "more after the end of the json"); }catch(x){ if(x&&x.m) probs.push(x); else throw x; }
    // (json allows no comments, though some tools write them)
    lex.toks.filter(t=>t.t==="com").forEach(t=>probs.push({ s:t.s, e:t.e, m:"JSON can't have comments", lv:"warn" }));
    return probs.sort((a, b)=>a.s-b.s);
  }
  function hxAs3Ask(){
    const c=hxClipOf(trailCodeKeyOf()); if(!c||!TRAIL.data||HX.as3sent===HX.src) return; HX.as3sent=HX.src;
    ipcSend("@@trail:as3check:"+JSON.stringify({ project:TRAIL.data.path, entity:c.entity, anim:c.anim, start:c.start, code:HX.src }));
  }
  function hxGameRows(){
    return hxGame().slice(0, 40).map(g=>{
        // what the game said, with what can be told about it here: the check's own findings on that line of the open script, the
        // calls the line makes (where the game names no function), and what the script language's usual messages mean
        const m=String(g.e.message||""), hint=[];
        if(g.here){
          HX.probs.filter(x=>hxLineOf(HX.src, x.s)===g.line).forEach(x=>hint.push(x.m));
          const text=HX.src.slice(HX.starts[g.line-1]||0, g.line<HX.starts.length?HX.starts[g.line]-1:HX.src.length).replace(/\/\/.*$/, "");
          const calls=(text.match(/[A-Za-z_][\w.]*(?=\s*\()/g)||[]).filter(c=>!/^(if|for|while|switch|function|return|catch|new|trace)$/.test(c));
          if(/^Invalid function null/i.test(m)&&calls.length) hint.push("This line calls "+calls.map(c=>"`"+c+"()`").join(", ")+". One of them is null or misspelt.");
        }
        if(!hint.length){
          if(/^Invalid function null/i.test(m)) hint.push("Something being called here is null. Usually a misspelt name, or the thing before the `.` is null.");
          else if(/^Invalid access to field/i.test(m)) hint.push("This reads a field from something that's null, or that doesn't have that field.");
          else if(/^Unknown variable/i.test(m)) hint.push("Nothing in the script defines this name, and the game doesn't have one either.");
          else if(/^Invalid iterator/i.test(m)) hint.push("This `for` loop is going over something that isn't a list or a range.");
          else if(/^Unexpected/i.test(m)) hint.push("The script stops making sense here. Check for a missing `;`, `)` or `}` just before it.");
        }
        return { here:g.here, frame:g.frame, file:g.file, line:g.line, message:m, hint:hint.join("; "), count:g.e.count, where:g.where, warn:!!g.e.warning }; });
  }
  function hxProblems(){            // what the check found, as rows any window can show (the script may be in another one)
    if(!peerOwns("script")){ hxRowsDraw(HX.rowsPeer||null); return; }
    const count=lv=>HX.probs.filter(x=>x.lv===lv).length, errs=count("error"), warns=count("warn"), notes=count("hint");
    const say=(n, word)=>n?[n+" "+word+(n>1?"s":"")]:[];
    HX.rows={ doc:hxDocPath().split("/").pop()||"", head:HX.probs.length?say(errs, "error").concat(say(warns, "warning"), say(notes, "note")).join(", "):"no problems found", errs:errs, warns:warns,
      api:HX.apiNote||(HX.asked?"reading the api…":""), list:HX.probs.slice(0, 60).map(x=>({ lv:x.lv, m:x.m, line:hxLineOf(HX.src, x.s), s:x.s, e:x.e })),
      game:hxGameRows() };
    hxRowsDraw(HX.rows); if(!PEER.pane) hxConsoleAuto(hxErrSig(HX.probs.filter(x=>x.lv==="error").map(x=>x.m+"@"+hxLineOf(HX.src, x.s)), HX.rows.game)); peerSoon();
  }
  // the console stays away until something is wrong: an error (the check's, or the game's) brings it up under the code. closed
  // by hand it stays closed for the errors it showed, and comes back for a new one. clean again, it goes if it came by itself
  function hxErrSig(errs, game){ return errs.concat((game||[]).map(g=>"game:"+g.message+"@"+(g.where||g.line))).sort().join("\n"); }
  function hxConsoleAuto(sig){
    const s=dkState(), seen=HX.conSeen||{};
    if(!sig){ HX.conSeen={}; if(HX.conAuto&&!s.hidden.console){ HX.conAuto=false; dkShut("console", true); } return; }
    const fresh=sig.split("\n").filter(k=>!seen[k]); HX.conSeen={}; sig.split("\n").forEach(k=>{ HX.conSeen[k]=1; });
    if(!fresh.length||!s.hidden.console) return;
    if(s.hidden.script) dkOpen("console"); else dkUnder("console", "script"); HX.conAuto=true;
  }
  // a message on a page: what stands between backticks in it is code
  const hxSaid = t=>trailEsc(t).replace(/`([^`]+)`/g, "<code>$1</code>");
  function hxRowsDraw(r){
    // (the project's own problems, when Validate Project or opening it found some, head the list whatever script is open)
    const iss=TRAIL.issues||[], ierr=iss.filter(it=>it.level==="error").length;
    const proj=iss.length?'<div class="hx-phead'+(ierr?" bad":" soso")+'">Project<span>'+iss.length+'</span></div>'
      +iss.map((it, i)=>'<button class="hx-prob '+(it.level==="error"?"error":"warn")+'"'+(it.anim||it.file?' onclick="projectIssueOpen('+i+')"':'')+'><b>'+(it.level==="error"?"!":"?")+'</b><span>'+hxSaid(it.msg)+(it.fix?' <i class="hx-fix" onclick="event.stopPropagation(); libOp(TRAIL.issues['+i+'].fix)">'+(it.fix.op==="trail"?"Replace":it.fix.mend?"Fix .meta":"Add .meta")+'</i>':'')+'</span></button>').join(""):"";
    const box=$("hx-probs"), sum=$("hx-sum"), game=$("hx-game");
    // what the game reported goes with the game's own lines, under Game
    if(game) game.innerHTML=((r&&r.game)||[]).map((g,i)=>'<button class="hx-prob '+(g.warn?"warn":"game")+'" '+(g.here?'onclick="hxRowGo('+g.line+')"':g.frame||g.file?'onclick="hxRowFrame('+i+')"':'')+'><b>'+(g.here?g.line:g.warn?"?":"·")+'</b><span>'+hxSaid(g.message)+(g.count>1?' <i>×'+g.count+'</i>':'')+(g.hint?'<em>'+hxSaid(g.hint)+'</em>':'')+(g.where?'<em>'+hxSaid(g.where)+'</em>':'')+'</span></button>').join("");
    liveConSync();
    if(!r||r.bare){ if(box) box.innerHTML=proj; if(sum){ sum.textContent=iss.length?iss.length+" issue"+(iss.length===1?"":"s"):""; sum.className="hx-sum"+(ierr?" bad":""); } return; }
    if(sum){ sum.textContent=r.list.length?r.head:"no problems"; sum.className="hx-sum"+(r.errs?" bad":r.warns?" soso":""); }
    if(!box) return;
    const h='<div class="hx-phead'+(r.errs?" bad":r.warns?" soso":"")+'">'+trailEsc(r.doc)+" · "+r.head+'<span>'+trailEsc(/^(api: |reading the api)/.test(r.api)?"":r.api)+'</span></div>'
      +r.list.map(x=>'<button class="hx-prob '+x.lv+'" onclick="hxRowGo('+x.line+','+x.s+','+x.e+')"><b>'+x.line+'</b><span>'+hxSaid(x.m)+'</span></button>').join("");
    box.innerHTML=proj+h;
  }
  function hxRowFrame(i){           // (an error the game reported in a script that is not the one open: open that script at its line)
    const r=peerOwns("script")?HX.rows:HX.rowsPeer, g=r&&r.game[i], to=g&&(g.frame||g.file), fn=g&&g.frame?"hxFrameOpen":"hxFileOpen"; if(!to) return;
    if(PEER.pane){ peerCall("main", fn, to); return; } window[fn].apply(null, to);
  }
  window.hxFileOpen = function(path, line){
    dkReveal("script"); if(!peerOwns("script")) peerCall("script", "hxGoSoon", [path, line]); hxGoSoon(path, line); trailOpenFile(path, "script");
  };
  window.hxGoSoon = function(path, line){ TRAIL.goLine={ path:path, line:line }; };
  window.hxFrameOpen = function(move, layerId, kfId, line){
    const d=TRAIL.data; if(!d||!d.moves[move]) return; if(trailNow().name!==move){ const i=(d.entries||[]).findIndex(e=>e.move===move); if(i>=0) trailPick(i); else { TRAIL.anim=move; TRAIL.frame=1; trailDraw(); } }
    dkReveal("script"); edOpenFrame(layerId, kfId); setTimeout(()=>{ if(peerOwns("script")) hxGoLine(line); else peerCall("script", "hxGoLine", [line]); }, 60);
  };
  // a row clicked goes to its line, in whichever window the script is in
  function hxRowGo(line, s, e){
    if(!peerOwns("script")){ peerCall(PEER.pane?(PEER.rowsFrom||"main"):"script", "hxRowGo", [line, s, e]); return; }
    if(!PEER.pane) dkReveal("script");      // (it may be behind the tab the row is in)
    if(s===undefined){ hxGoLine(line); return; } const el=hxEls(); el.ta.focus(); el.ta.setSelectionRange(s, Math.max(e, s)); el.ta.scrollTop=Math.max(0, (line-1)*HX.LH-el.ta.clientHeight/2); hxPaint();
  }
  function hxGoLine(n){ const el=hxEls(), s=HX.starts[n-1]||0, e=n<HX.starts.length?HX.starts[n]-1:HX.src.length; el.ta.focus(); el.ta.setSelectionRange(s, e); el.ta.scrollTop=Math.max(0, (n-1)*HX.LH-el.ta.clientHeight/2); hxPaint(); }
  // the code painted again for a new size of its box, from the box's own resize watch (after layout: asking its size from a
  // panel's resize step would have the page laid out an extra time, a long script's lines and all), and only once what it
  // shows reaches past what was painted: a paint covers 20 lines either side of the view, so a box growing or shrinking a
  // little needs none. lines that wrap follow the width, so there any new width paints
  function hxSizeKey(ta){ return [ta.scrollTop, ta.scrollLeft, Math.floor(Math.ceil((ta.scrollTop+ta.clientHeight)/(HX.LH||1))/10), HX.wrap?ta.clientWidth:0].join(); }
  function hxPaintSized(){ const ta=hxEls().ta; if(!ta||!TRAIL.codeOn) return;
    if(HX.sized&&HX.sized.key===hxSizeKey(ta)&&HX.sized.src===(HX.src===undefined?ta.value:HX.src)) return; hxPaint(); }
  function hxPaint(){
    { const ta=hxEls().ta; if(ta){ HX.sized={ key:hxSizeKey(ta), src:HX.src===undefined?ta.value:HX.src };
      if(!ta._ro&&window.ResizeObserver){ ta._ro=new ResizeObserver(hxPaintSized); ta._ro.observe(ta); } } }
    const el=hxEls(); if(!el.ta||!el.hl) return; const src=HX.src===undefined?el.ta.value:HX.src, ta=el.ta, LH=HX.LH;
    const lines=HX.starts?HX.starts.length:1, first=HX.wrap?0:Math.max(0, Math.floor(ta.scrollTop/LH)-20), last=HX.wrap?lines-1:Math.min(lines-1, Math.ceil((ta.scrollTop+ta.clientHeight)/LH)+20);
    const a=HX.starts?HX.starts[first]:0, b=last+1<lines?HX.starts[last+1]:src.length;
    const fresh=HX.probsFor===src?HX.probs:[], marks=fresh.filter(x=>x.e>a&&x.s<b), caret=HX.pop?HX.pop.at:-1; let html="", at=a;
    const text=(s,e,cls)=>{ if(e<=s) return; let cut=[s,e]; if(caret>s&&caret<e) cut=[s,caret,e];
      for(let k=0;k<cut.length-1;k++){ const piece=trailEsc(src.slice(cut[k],cut[k+1])); html+=cls?'<span class="'+cls+'">'+piece+'</span>':piece; if(k<cut.length-2) html+='<i id="hx-caret"></i>'; } };
    const plain=(s,e)=>{ if(caret===s&&s>=a) html+='<i id="hx-caret"></i>'; text(s,e,""); };
    const toks=HX.lex?HX.lex.toks:[]; let lo=0, hi=toks.length; while(lo<hi){ const mid=(lo+hi)>>1; if(toks[mid].e<=a) lo=mid+1; else hi=mid; }
    for(let i=lo;i<toks.length&&toks[i].s<b;i++){
      const t=toks[i], s=Math.max(t.s,a), e=Math.min(t.e,b); plain(at, s);
      let cls=t.t==="kw"?"hx-k":t.t==="str"?"hx-s":t.t==="num"?"hx-n":t.t==="com"?"hx-c":t.t==="bad"?"hx-e":"";
      if(t.t==="id"&&HX.json) cls="hx-t"; else if(t.t==="id"){ const nx=toks[i+1]; cls=(t.v==="self"||hxGlobals()[t.v])?"hx-g":(HX.api&&HX.api.types[t.v]&&!(HX.decl||{})[t.v])?"hx-t":(nx&&nx.v==="("&&nx.s===t.e)?"hx-f":""; }
      const m=marks.find(x=>x.s<t.e&&x.e>t.s); if(m) cls+=(cls?" ":"")+(m.lv==="error"?"hx-e":m.lv==="warn"?"hx-w":"hx-h");
      if(caret===s) html+='<i id="hx-caret"></i>';
      text(s, e, cls); at=e;
    }
    plain(at, b); if(caret===b) html+='<i id="hx-caret"></i>';
    el.hl.innerHTML=html+"\n";
    el.hl.style.transform="translate("+(-ta.scrollLeft)+"px,"+(first*LH-ta.scrollTop)+"px)"; el.hl.style.width=HX.wrap?(ta.clientWidth)+"px":"";
    // the gutter: line numbers for what shows, a mark on a line with something to say
    if(HX.wrap||(!HX.on&&!HX.json)){ el.gut.innerHTML=""; return; }
    const bad={}; fresh.forEach(x=>{ if(x.lv==="hint"||x.s<a||x.s>=b) return; const l=hxLineOf(src, x.s)-1; if(bad[l]!=="error") bad[l]=x.lv; });
    hxGame().forEach(x=>{ if(x.here&&!bad[x.line-1]) bad[x.line-1]="game"; });
    const bolts=HX.json?{}:shScan(src); let g=""; for(let l=first;l<=last;l++) g+='<div'+(bad[l]?' class="'+bad[l]+'"':'')+'>'+(bolts[l]?'<b class="hx-bolt'+(SH.open&&SH.open.line===l?' on':'')+'" data-l="'+l+'" title="'+bolts[l].map(id=>SHS.find(h=>h.id===id).name).join(", ")+'">'+shBolt()+'</b>':'')+(l+1)+'</div>';
    el.gut.innerHTML='<div style="transform:translateY('+(first*LH-ta.scrollTop)+'px)">'+g+'</div>';
  }
  // ── SCRIPT HELPERS. a line of a script the editor knows the shape of (a projectile fired, a sound played, a hitbox's
  // stats changed...) gets a bolt in the gutter; clicked, it opens a small panel that sets what the line says, and where
  // the line puts something on the fighter, a handle on the stage to drag it there. every one reads and writes the plain
  // Fraymakers api as the line is written, so it works on any project's scripts, and a line it cannot read is left alone
  const SH = { open:null, cache:null, drag:null };
  const SH_NUM=/^\s*(-?\d+(?:\.\d+)?)\s*$/;
  function shFmt(v){ return String(Math.round((+v||0)*100)/100); }
  function shBolt(){ return "<svg viewBox='0 0 24 24' aria-hidden='true'><path d='M13 2L4 14h7l-1 8 9-12h-7l1-8z'/></svg>"; }
  function shClose(){ const was=!!SH.open; SH.open=null; SH.drag=null; const p=$("sh-pop"); if(p) p.remove(); if(was){ hxPaint(); if(TRAIL.data) trailStage(); } }
  // what the open script is on: its animation and frame for a frame script, the entity a script file belongs to
  function shWhere(){
    const d=TRAIL.data, key=trailCodeKeyOf(), fr=frameDoc(key); if(fr) return { move:fr.move, name:fr.name, frame:fr.kf.start+1, entity:fr.move.entity };
    const path=key.indexOf("file:")===0?key.slice(5):"", ids=d.contentScripts||{}, id=Object.keys(ids).find(k=>ids[k]===path), ent=id&&(d.entities||[]).find(e=>e.id===id);
    return { move:null, name:null, frame:null, entity:ent?ent.file:TRAIL.home };
  }
  // the brackets a call opened at `open` closes at, and its arguments split at the top level: { s, e } each
  function shArgs(src, open){
    const out=[]; let d=0, q=null, from=open+1;
    for(let i=open;i<src.length;i++){ const c=src[i];
      if(q){ if(c==="\\") i++; else if(c===q) q=null; continue; }
      if(c==='"'||c==="'"){ q=c; continue; }
      if(c==="("||c==="["||c==="{") d++;
      else if(c===")"||c==="]"||c==="}"){ d--; if(d===0){ if(src.slice(from, i).trim()) out.push({ s:from, e:i }); return { close:i, args:out }; } }
      else if(c===","&&d===1){ out.push({ s:from, e:i }); from=i+1; } }
    return null;
  }
  // an object literal's own fields, by name: where each value is, and where a new one goes
  function shObj(src, open){
    const a=shArgs(src, open); if(!a) return null; const fields={};
    a.args.forEach(p=>{ const t=src.slice(p.s, p.e), m=/^\s*["']?(\w+)["']?\s*:/.exec(t); if(m){ const r=shTrim(src, p.s+m[0].length, p.e); fields[m[1]]={ s:r.s, e:r.e, v:src.slice(r.s, r.e) }; } });
    return { open:open, close:a.close, fields:fields, empty:!a.args.length };
  }
  // a slot for a number field of an object: set in place, or added before the object's close
  function shObjNum(src, o, key, dflt){
    const f=o.fields[key]; if(f){ const m=SH_NUM.exec(src.slice(f.s, f.e)); return m?{ s:f.s, e:f.e, v:+m[1], put:v=>shFmt(v) }:{ v:null, fixed:true }; }
    let at=o.close; while(at>o.open+1&&/\s/.test(src[at-1])) at--; const lead=src[at-1]==="{"?"":src[at-1]===","?" ":", ";
    return { v:dflt, at:at, add:v=>lead+key+": "+shFmt(v) };
  }
  function shTrim(src, s, e){ while(s<e&&/\s/.test(src[s])) s++; while(e>s&&/\s/.test(src[e-1])) e--; return { s:s, e:e }; }
  function shLine(src, n){ const st=HX.starts||[0]; return { s:st[n]||0, e:n+1<st.length?st[n+1]-1:src.length }; }
  function shCode(t){ return t.replace(/\/\/.*$/, ""); }
  function shIndent(src, s){ return src.slice(s).match(/^[ \t]*/)[0]; }
  function shStatementEnd(src, from){ const i=src.indexOf(";", from); const nl=src.indexOf("\n", from); return i<0?(nl<0?src.length:nl):i+1; }
  function shAnims(entity){ const e=(TRAIL.data.entities||[]).find(x=>x.file===entity); return e?(e.animations||[]):[]; }

  const SHS=[
    { id:"proj", name:"Projectile", test:/\b(\w+)\s*=\s*match\.createProjectile\s*\(/, stage:"point",
      match(src, L){
        const m=this.test.exec(shCode(src.slice(L.s, L.e))); if(!m) return null; const v=m[1], call=src.indexOf("createProjectile", L.s), a=shArgs(src, src.indexOf("(", call)); if(!a) return null;
        const what=/getContent\(\s*["']([^"']+)["']/.exec(src.slice(call, a.close)), stop=shStatementEnd(src, a.close), near=src.slice(stop, Math.min(src.length, stop+1200)), slots={};
        const one=(axis, line)=>{ const at=near.search(new RegExp("\\b"+v+"\\.set"+axis+"\\s*\\(")); if(at<0) return null; const open=stop+near.indexOf("(", at), b=shArgs(src, open); if(!b) return null;
          const t=src.slice(open+1, b.close), get=axis==="X"?"getX":"getY", fm=new RegExp("^\\s*self\\."+get+"\\(\\)\\s*(?:([+-])\\s*(?:self\\.flipX\\(\\s*(-?\\d+(?:\\.\\d+)?)\\s*\\)|(-?\\d+(?:\\.\\d+)?)))?\\s*$").exec(t);
          if(!fm) return { v:null, fixed:true }; const n=fm[2]!==undefined?+fm[2]:fm[3]!==undefined?+fm[3]:0, val=(fm[1]==="-"?-1:1)*n, flip=axis==="X"&&(fm[2]!==undefined||fm[3]===undefined);
          return { s:open+1, e:b.close, v:val, put:x=>"self."+get+"() "+(x<0?"-":"+")+" "+(flip?"self.flipX("+shFmt(Math.abs(x))+")":shFmt(Math.abs(x))) }; };
        const ind=shIndent(src, L.s);
        slots.x=one("X")||{ v:0, at:stop, add:x=>"\n"+ind+v+".setX(self.getX() + self.flipX("+shFmt(x)+"));" };
        slots.y=one("Y")||{ v:0, at:stop, add:y=>"\n"+ind+v+".setY(self.getY() "+(y<0?"-":"+")+" "+shFmt(Math.abs(y))+");" };
        return { slots:slots, label:what?what[1]:v, art:what?{ content:what[1] }:null };
      },
      ui:()=>[{ t:"num", key:"x", label:"X", tip:"Forward from Fighter" }, { t:"num", key:"y", label:"Y", tip:"Down from Feet" }] },

    { id:"vfx", name:"Effect", test:/\bcreateVfx\s*\(/, stage:"point",
      match(src, L){
        const call=src.indexOf("createVfx", L.s); if(call<0||call>L.e) return null; const a=shArgs(src, src.indexOf("(", call)); if(!a) return null;
        const open=src.indexOf("{", call); if(open<0||open>a.close) return null; const o=shObj(src, open); if(!o) return null;
        const anim=o.fields.animation&&/["']([^"']*)["']/.exec(o.fields.animation.v), sprite=o.fields.spriteContent&&/getContent\(\s*["']([^"']+)["']/.exec(o.fields.spriteContent.v);
        return { slots:{ x:shObjNum(src, o, "x", 0), y:shObjNum(src, o, "y", 0), scaleX:shObjNum(src, o, "scaleX", 1), scaleY:shObjNum(src, o, "scaleY", 1), rotation:shObjNum(src, o, "rotation", 0), timeout:shObjNum(src, o, "timeout", -1) },
          label:anim?anim[1]:"effect", art:sprite?{ content:sprite[1], anim:anim?anim[1]:null }:null };
      },
      ui:()=>[{ t:"num", key:"x", label:"X", tip:"Forward from Fighter" }, { t:"num", key:"y", label:"Y", tip:"Down from Feet" }, { t:"num", key:"scaleX", label:"Scale X", step:0.1 }, { t:"num", key:"scaleY", label:"Scale Y", step:0.1 }, { t:"num", key:"rotation", label:"Turn", tip:"Degrees" }, { t:"num", key:"timeout", label:"Frames", tip:"-1: Whole Animation" }] },

    { id:"speed", name:"Speed", lang:"*", test:/\bself\.set[XY]Speed\(\s*(?:-?\d+(?:\.\d+)?|self\.flipX\(\s*-?\d+(?:\.\d+)?\s*\))\s*\)/, stage:"arrow",
      match(src, L){
        const st=HX.starts||[0], n=st.findIndex((s, i)=>s<=L.s&&(i+1>=st.length||st[i+1]>L.s)), from=st[Math.max(0, n-2)], to=n+3<st.length?st[n+3]:src.length, near=src.slice(from, to), slots={};
        ["X","Y"].forEach(axis=>{ const re=new RegExp("\\bself\\.set"+axis+"Speed\\(\\s*(?:(-?\\d+(?:\\.\\d+)?)|self\\.flipX\\(\\s*(-?\\d+(?:\\.\\d+)?)\\s*\\))\\s*\\)"), m=re.exec(near); if(!m) return;
          const s=from+m.index+m[0].indexOf("(")+1, e=from+m.index+m[0].length-1, flip=m[2]!==undefined;
          slots[axis.toLowerCase()]={ s:s, e:e, v:+(flip?m[2]:m[1]), put:v=>flip?"self.flipX("+shFmt(v)+")":shFmt(v) }; });
        return Object.keys(slots).length?{ slots:slots }:null;
      },
      ui:h=>["x","y"].filter(k=>h.slots[k]).map(k=>({ t:"num", key:k, label:k==="x"?"Across":"Down", step:0.5, tip:k==="x"?"Pixels per Frame":"Pixels per Frame" })) },

    { id:"hit", name:"Hitbox", test:/\bupdateHitboxStats\(\s*\d+\s*,\s*\{/, stage:"angle",
      match(src, L){
        const call=src.indexOf("updateHitboxStats", L.s), m=/updateHitboxStats\(\s*(\d+)\s*,/.exec(src.slice(call, call+60)); if(!m) return null; const open=src.indexOf("{", call), o=shObj(src, open); if(!o) return null;
        return { index:+m[1], slots:{ damage:shObjNum(src, o, "damage", 0), angle:shObjNum(src, o, "angle", 0), baseKnockback:shObjNum(src, o, "baseKnockback", 0), knockbackGrowth:shObjNum(src, o, "knockbackGrowth", 0), hitstop:shObjNum(src, o, "hitstop", -1) } };
      },
      ui:()=>[{ t:"num", key:"damage", label:"Damage" }, { t:"num", key:"angle", label:"Angle", tip:"Degrees (0 Forward, 90 Up)" }, { t:"num", key:"baseKnockback", label:"Base Knockback" }, { t:"num", key:"knockbackGrowth", label:"Growth" }, { t:"num", key:"hitstop", label:"Hitstop", tip:"-1: From Damage" }] },

    { id:"shake", name:"Camera shake", test:/\b(?:getCamera\(\)|camera)\.(?:shake|horizontalShake|verticalShake)\s*\(/,
      match(src, L){
        const m=/\.(shake|horizontalShake|verticalShake)\s*\(/.exec(src.slice(L.s, L.e)); if(!m) return null; const open=L.s+m.index+m[0].length-1, a=shArgs(src, open); if(!a) return null;
        const num=p=>{ if(!p) return null; const r=shTrim(src, p.s, p.e), t=SH_NUM.exec(src.slice(r.s, r.e)); return t?{ s:r.s, e:r.e, v:+t[1], put:v=>shFmt(v) }:{ v:null, fixed:true }; };
        const slots={ intensity:num(a.args[0])||{ v:10, at:open+1, add:v=>shFmt(v) } };
        slots.duration=num(a.args[1])||(a.args[0]?{ v:12, at:a.args[0].e, add:v=>", "+shFmt(v) }:{ v:null, fixed:true });
        return { slots:slots, way:m[1] };
      },
      ui:()=>[{ t:"num", key:"intensity", label:"Strength" }, { t:"num", key:"duration", label:"Frames" }, { t:"act", label:"Try", run:h=>shShake(h) }] },

    { id:"sound", name:"Sound", test:/AudioClip\.play\([^;\n]*?getContent\(\s*["'][^"']+["']/,
      match(src, L){ const m=/getContent\(\s*(["'])([^"']+)\1/.exec(src.slice(L.s, L.e)); if(!m) return null; const s=L.s+m.index+m[0].indexOf(m[1])+1;
        return { slots:{ id:{ s:s, e:s+m[2].length, v:m[2], put:v=>v } } }; },
      ui:()=>[{ t:"list", key:"id", items:()=>(TRAIL.data.files||[]).filter(f=>f.kind==="sound"&&f.id).map(f=>f.id).sort() }, { t:"act", label:"Play", run:h=>shPlay(h.slots.id.v) }] },

    { id:"anim", name:"Animation", test:/\.playAnimation\(\s*["'][^"']*["']\s*\)/,
      match(src, L){ const m=/\.playAnimation\(\s*(["'])([^"']*)\1/.exec(src.slice(L.s, L.e)); if(!m) return null; const s=L.s+m.index+m[0].indexOf(m[1])+1;
        return { slots:{ name:{ s:s, e:s+m[2].length, v:m[2], put:v=>v } } }; },
      ui:()=>[{ t:"list", key:"name", items:()=>shAnims(shWhere().entity) }, { t:"act", label:"Open", run:h=>edOpenAnim(shWhere().entity, h.slots.name.v) }] },

    { id:"frame", name:"Frame", test:/\.playFrame(?:Label)?\(\s*(?:\d+|["'][^"']*["'])\s*\)/,
      match(src, L){
        const t=src.slice(L.s, L.e), n=/\.playFrame\(\s*(\d+)\s*\)/.exec(t), l=/\.playFrameLabel\(\s*(["'])([^"']*)\1\s*\)/.exec(t);
        if(n){ const s=L.s+n.index+n[0].indexOf(n[1]); return { slots:{ frame:{ s:s, e:s+n[1].length, v:+n[1], put:v=>String(Math.max(1, Math.round(v))) } } }; }
        if(l){ const s=L.s+l.index+l[0].indexOf(l[1])+1; return { slots:{ label:{ s:s, e:s+l[2].length, v:l[2], put:v=>v } } }; }
        return null;
      },
      ui:h=>h.slots.frame?[{ t:"num", key:"frame", label:"Frame", step:1 }, { t:"act", label:"Show", run:h2=>shSeek(h2.slots.frame.v) }]
        :[{ t:"list", key:"label", items:()=>shLabels().map(x=>x.name) }, { t:"act", label:"Show", run:h2=>{ const x=shLabels().find(q=>q.name===h2.slots.label.v); if(x) shSeek(x.frame); } }] },

    { id:"state", name:"State", test:/\.toState(?:FromInput)?\(\s*CState\.[A-Z_]+/,
      match(src, L){ const m=/\.toState(?:FromInput)?\(\s*CState\.([A-Z_]+)/.exec(src.slice(L.s, L.e)); if(!m) return null; const s=L.s+m.index+m[0].length-m[1].length;
        return { slots:{ state:{ s:s, e:s+m[1].length, v:m[1], put:v=>v } } }; },
      ui:()=>[{ t:"list", key:"state", items:()=>{ const t=HX.api&&HX.api.types.CState; return t?t.m.map(x=>x.n).filter(n=>/^[A-Z_]+$/.test(n)).sort():[]; } }] },

    { id:"color", name:"Colour", lang:"*", test:/\b0x[0-9A-Fa-f]{6}\b/,
      match(src, L){ const slots={}, re=/\b0x([0-9A-Fa-f]{6})\b/g, t=shCode(src.slice(L.s, L.e)); let m, i=0; while((m=re.exec(t))){ const s=L.s+m.index+2; slots["c"+(i++)]={ s:s, e:s+6, v:"#"+m[1].toLowerCase(), put:v=>String(v).replace("#", "").toUpperCase() }; }
        return i?{ slots:slots }:null; },
      ui:h=>Object.keys(h.slots).map(k=>({ t:"color", key:k })) },

    // ── the same helpers for an SSF2 package's ActionScript, as its frame code writes them
    { id:"proj", lang:"as3", name:"Projectile", test:/\bfireProjectile\(\s*["']/, stage:"point",
      match(src, L){
        const call=src.indexOf("fireProjectile", L.s); if(call<0||call>L.e) return null; const a=shArgs(src, src.indexOf("(", call)); if(!a||!a.args.length) return null;
        const what=/^\s*["']([^"']+)["']/.exec(src.slice(a.args[0].s, a.args[0].e)), num=(p, k)=>{ const r=shTrim(src, p.s, p.e), t=SH_NUM.exec(src.slice(r.s, r.e)); return t?{ s:r.s, e:r.e, v:+t[1], put:v=>shFmt(v) }:{ v:null, fixed:true }; };
        // (its x is the way the fighter faces already: the game turns it)
        // (neither written: whichever is set first writes both)
        const both=(k, v, all)=>{ const w=Object.assign({ x:0, y:0 }, all||{}, { [k]:v }); return (all&&"x" in all&&k!=="x")?"":", "+shFmt(w.x)+", "+shFmt(w.y); };
        const slots={ x:a.args[1]?num(a.args[1]):{ v:0, at:a.args[0].e, add:(v, all)=>both("x", v, all) },
          y:a.args[2]?num(a.args[2]):a.args[1]?{ v:0, at:a.args[1].e, add:v=>", "+shFmt(v) }:{ v:0, at:a.args[0].e, add:(v, all)=>both("y", v, all) } };
        const id=what&&(((TRAIL.data||{}).contentNames||{})[what[1].replace(/_/g, "").toLowerCase()]||what[1]);
        return { slots:slots, label:what?what[1]:"projectile", art:id?{ content:id }:null };
      },
      ui:()=>[{ t:"num", key:"x", label:"X", tip:"Forward from Fighter" }, { t:"num", key:"y", label:"Y", tip:"Down from Feet" }] },

    { id:"vfx", lang:"as3", name:"Effect", test:/\battachEffect\(\s*["']/, stage:"point",
      match(src, L){
        const call=src.indexOf("attachEffect", L.s); if(call<0||call>L.e) return null; const a=shArgs(src, src.indexOf("(", call)); if(!a||!a.args.length) return null;
        const what=/^\s*["']([^"']+)["']/.exec(src.slice(a.args[0].s, a.args[0].e)), open=a.args[1]?src.indexOf("{", a.args[1].s):-1, o=open>=0&&open<a.close?shObj(src, open):null;
        let slots;
        if(o){ const f=o.fields.x, xm=f&&/^self\.flipX\(\s*(-?\d+(?:\.\d+)?)\s*\)$/.exec(src.slice(f.s, f.e)), xs=xm?{ s:f.s, e:f.e, v:+xm[1], put:v=>"self.flipX("+shFmt(v)+")" }:shObjNum(src, o, "x", 0);
          if(!f){ const lead=xs.add; xs.add=v=>lead(0).replace(/0$/, "self.flipX("+shFmt(v)+")"); }
          slots={ x:xs, y:shObjNum(src, o, "y", 0), scaleX:shObjNum(src, o, "scaleX", 1), scaleY:shObjNum(src, o, "scaleY", 1) }; }
        else { // (no options yet: the first value set writes them all)
          const at=a.args[0].e, keys=["x","y","scaleX","scaleY"], add=(k, v, all)=>{ const want=Object.assign({ x:0, y:0 }, all||{}, { [k]:v }), first=keys.find(q=>all&&q in all)||k; if(first!==k) return "";
            return ", { "+keys.filter(q=>q in want).map(q=>q+": "+(q==="x"?"self.flipX("+shFmt(want[q])+")":shFmt(want[q]))).join(", ")+" }"; };
          slots={}; keys.forEach(k=>{ slots[k]={ v:k.indexOf("scale")===0?1:0, at:at, add:(v, all)=>add(k, v, all) }; }); }
        return { slots:slots, label:what?what[1]:"effect", art:what?{ content:what[1] }:null };
      },
      ui:()=>[{ t:"num", key:"x", label:"X", tip:"Forward from Fighter" }, { t:"num", key:"y", label:"Y", tip:"Down from Feet" }, { t:"num", key:"scaleX", label:"Scale X", step:0.1 }, { t:"num", key:"scaleY", label:"Scale Y", step:0.1 }] },

    { id:"hit", lang:"as3", name:"Hitbox", test:/\bupdateAttackBoxStats\(\s*\d+\s*,\s*\{/, stage:"angle",
      match(src, L){
        const call=src.indexOf("updateAttackBoxStats", L.s), m=/updateAttackBoxStats\(\s*(\d+)\s*,/.exec(src.slice(call, call+60)); if(!m) return null; const open=src.indexOf("{", call), o=shObj(src, open); if(!o) return null;
        // (its boxes count from 1)
        return { index:+m[1]-1, slots:{ damage:shObjNum(src, o, "damage", 0), angle:shObjNum(src, o, "direction", 0), baseKnockback:shObjNum(src, o, "power", 0), knockbackGrowth:shObjNum(src, o, "kbConstant", 0), hitstop:shObjNum(src, o, "hitStun", 0) } };
      },
      ui:()=>[{ t:"num", key:"damage", label:"Damage" }, { t:"num", key:"angle", label:"Angle", tip:"Degrees (0 Forward, 90 Up)" }, { t:"num", key:"baseKnockback", label:"Base Knockback" }, { t:"num", key:"knockbackGrowth", label:"Growth" }, { t:"num", key:"hitstop", label:"Hitstop" }] },

    { id:"shake", lang:"as3", name:"Camera shake", test:/\bgetCamera\(\)\.shake\s*\(/,
      match(src, L){
        const m=/\.shake\s*\(/.exec(src.slice(L.s, L.e)); if(!m) return null; const open=L.s+m.index+m[0].length-1, a=shArgs(src, open); if(!a) return null;
        const p=a.args[0], r=p&&shTrim(src, p.s, p.e), t=r&&SH_NUM.exec(src.slice(r.s, r.e));
        return { slots:{ intensity:p?(t?{ s:r.s, e:r.e, v:+t[1], put:v=>shFmt(v) }:{ v:null, fixed:true }):{ v:10, at:open+1, add:v=>shFmt(v) }, duration:{ v:12, fixed:true } }, way:"shake" };
      },
      ui:()=>[{ t:"num", key:"intensity", label:"Strength" }, { t:"act", label:"Try", run:h=>shShake(h) }] },

    { id:"sound", lang:"as3", name:"Sound", test:/\bplaySound\(\s*["'][^"']+["']/,
      match(src, L){ const m=/playSound\(\s*(["'])([^"']+)\1/.exec(src.slice(L.s, L.e)); if(!m) return null; const s=L.s+m.index+m[0].indexOf(m[1])+1;
        return { slots:{ id:{ s:s, e:s+m[2].length, v:m[2], put:v=>v } } }; },
      ui:()=>[{ t:"list", key:"id", items:()=>(TRAIL.data.files||[]).filter(f=>f.kind==="sound"&&f.id).map(f=>f.id).sort() }, { t:"act", label:"Play", run:h=>shPlay(h.slots.id.v) }] },

    { id:"frame", lang:"as3", name:"Frame", test:/\bgoto(?:AndPlay|AndStop)\(\s*(?:\d+|["'][^"']*["'])\s*\)/,
      match(src, L){
        const t=src.slice(L.s, L.e), n=/goto(?:AndPlay|AndStop)\(\s*(\d+)\s*\)/.exec(t), l=/goto(?:AndPlay|AndStop)\(\s*(["'])([^"']*)\1\s*\)/.exec(t);
        if(n){ const s=L.s+n.index+n[0].indexOf(n[1]); return { slots:{ frame:{ s:s, e:s+n[1].length, v:+n[1], put:v=>String(Math.max(1, Math.round(v))) } } }; }
        if(l){ const s=L.s+l.index+l[0].indexOf(l[1])+1; return { slots:{ label:{ s:s, e:s+l[2].length, v:l[2], put:v=>v } } }; }
        return null;
      },
      ui:h=>h.slots.frame?[{ t:"num", key:"frame", label:"Frame", step:1 }]
        :[{ t:"list", key:"label", items:()=>shLabels().map(x=>x.name) }, { t:"act", label:"Show", run:h2=>{ const x=shLabels().find(q=>q.name===h2.slots.label.v); if(x) shSeek(x.frame); } }] },

    { id:"state", lang:"as3", name:"State", test:/\bsetState\(\s*CState\.[A-Z_]+/,
      match(src, L){ const m=/setState\(\s*CState\.([A-Z_]+)/.exec(src.slice(L.s, L.e)); if(!m) return null; const s=L.s+m.index+m[0].length-m[1].length;
        return { slots:{ state:{ s:s, e:s+m[1].length, v:m[1], put:v=>v } } }; },
      ui:()=>[{ t:"list", key:"state", items:()=>{ const t=HX.api&&HX.api.types.CState; return t?t.m.map(x=>x.n).filter(n=>/^[A-Z_]+$/.test(n)).sort():[]; } }] }
  ];
  // a helper is for the language its line is in
  function shFor(h){ const l=h.lang||"hscript"; return l==="*"||l===HX.lang; }

  // the bolts on the lines that show: which helpers each line has (looked for again only when the text changes)
  function shScan(src){
    const key=TRAIL.data?trailCodeKeyOf():""; if(!HX.on||!(key.indexOf("frame:")===0||key.indexOf("file:")===0)) return {};
    if(SH.cache&&SH.cache.src===src&&SH.cache.key===key) return SH.cache.lines; const lines={}, st=HX.starts||[0];
    st.forEach((s, n)=>{ const t=shCode(src.slice(s, n+1<st.length?st[n+1]-1:src.length)); if(t.indexOf("(")<0&&t.indexOf("0x")<0) return; const ids=SHS.filter(h=>shFor(h)&&h.test.test(t)).map(h=>h.id); if(ids.length) lines[n]=ids; });
    SH.cache={ src:src, key:key, lines:lines }; return lines;
  }
  function shHits(n){        // the helpers of a line, each read from the text as it is now
    const ta=hxEls().ta, src=ta?ta.value:"", L=shLine(src, n), ids=(shScan(src)[n])||[];
    return ids.map(id=>{ const h=SHS.find(x=>x.id===id&&shFor(x)), hit=h.match(src, L); return hit?Object.assign(hit, { h:h }):null; }).filter(Boolean);
  }
  function shOpen(n, from){
    SH.open={ line:n, key:trailCodeKeyOf() }; const w=shWhere();
    // (a frame script's helpers show its frame: the stage is on the pose the line runs on)
    if(w.frame&&TRAIL.data&&trailNow()&&trailNow().move===w.move&&TRAIL.frame!==w.frame) shSeek(w.frame);
    shDraw(from&&from.getBoundingClientRect()); hxPaint(); trailStage();
  }
  function shSeek(f){ const now=trailNow(); if(!now||!now.move) return; trailSeek(Math.max(1, Math.min(TRAIL.most||now.move.total, Math.round(f)))); }
  function shLabels(){ const w=shWhere(), move=w.move||(trailNow()||{}).move, out=[]; if(!move) return out;
    (move.layers||[]).forEach(l=>{ if(l.type==="LABEL") l.keyframes.forEach(k=>{ if(k.name) out.push({ name:k.name, frame:k.start+1 }); }); }); return out; }
  // values written into the line: each slot set where it stands, a missing one added; from the end back, so the places hold
  function shSet(id, vals){
    if(!SH.open) return; const hit=shHits(SH.open.line).find(x=>x.h.id===id); if(!hit) return; const ta=hxEls().ta, puts=[];
    Object.keys(vals).forEach(k=>{ const sl=hit.slots[k]; if(!sl||sl.fixed) return; if(sl.put) puts.push({ s:sl.s, e:sl.e, text:sl.put(vals[k]) }); else if(sl.add) puts.push({ s:sl.at, e:sl.at, text:sl.add(vals[k], vals) }); });
    puts.sort((a, b)=>b.s-a.s||b.e-a.e); const keep=[ta.selectionStart, ta.selectionEnd], sc=ta.scrollTop;
    puts.forEach(p=>{ if(ta.value.slice(p.s, p.e)!==p.text) hxPut(ta, p.s, p.e, p.text); });
    try{ ta.setSelectionRange(Math.min(keep[0], ta.value.length), Math.min(keep[1], ta.value.length)); }catch(x){} ta.scrollTop=sc;
    hxInput(); shDraw(); trailStage();
  }
  function shDraw(at){
    if(!SH.open) return; const hits=shHits(SH.open.line); if(!hits.length){ shClose(); return; }
    let pop=$("sh-pop"); const made=!pop; if(made){ pop=document.createElement("div"); pop.id="sh-pop"; pop.className="sh-pop"; document.body.appendChild(pop); }
    const esc=t=>trailEsc(String(t)).replace(/"/g, "&quot;").replace(/'/g, "&#39;"), was=document.activeElement&&pop.contains(document.activeElement)?document.activeElement.dataset.k:null, find=(pop.querySelector(".sh-find")||{}).value||"";
    pop.innerHTML=hits.map((hit, hi)=>"<div class='sh-sec' data-h='"+hi+"'><div class='sh-ttl'>"+shBolt()+"<span>"+esc(hit.h.name)+(hit.label?" · "+esc(hit.label):"")+"</span></div>"+hit.h.ui(hit).map(u=>{
      const sl=hit.slots[u.key];
      if(u.t==="num") return "<label class='sh-row'"+(u.tip?" title='"+esc(u.tip)+"'":"")+"><span>"+esc(u.label)+"</span><input class='l-input' type='number' step='"+(u.step||1)+"' data-k='"+hi+":"+u.key+"' value='"+(sl&&sl.v!=null?shFmt(sl.v):"")+"'"+(sl&&!sl.fixed?"":" disabled title='Set by its code'")+"></label>";
      if(u.t==="color") return "<label class='sh-row'><span class='sh-hex'>"+esc(String(sl.v).toUpperCase())+"</span><input type='color' data-k='"+hi+":"+u.key+"' value='"+esc(sl.v)+"'></label>";
      if(u.t==="act") return "<button class='inj-act quiet sh-act' data-act='"+hi+":"+hit.h.ui(hit).indexOf(u)+"'>"+esc(u.label)+"</button>";
      if(u.t==="list"){ const all=u.items(), want=find.toLowerCase(), show=all.filter(x=>!want||x.toLowerCase().indexOf(want)>=0).slice(0, 200);
        return "<input class='l-input sh-find' placeholder='Find' value='"+esc(find)+"' data-k='find'><div class='sh-list'>"+(all.indexOf(sl.v)<0?"<button class='sh-it on' disabled>"+esc(sl.v)+"</button>":"")
          +show.map(x=>"<button class='sh-it"+(x===sl.v?" on":"")+"' data-pick='"+hi+":"+u.key+"' data-v='"+esc(x)+"'>"+esc(x)+"</button>").join("")+"</div>"; }
      return ""; }).join("")+"</div>").join("");
    pop.querySelectorAll("input[data-k]").forEach(i=>{ const k=i.dataset.k; if(k==="find"){ i.oninput=()=>shDraw(); return; } const [hi, key]=k.split(":"), id=hits[+hi].h.id;
      const go=()=>{ if(i.type==="number"&&i.value==="") return; const o={}; o[key]=i.type==="number"?+i.value:i.value; shSet(id, o); };
      if(i.type==="color") i.oninput=go; else i.onchange=go; i.onkeydown=e=>{ if(e.key==="Enter") go(); }; });
    pop.querySelectorAll("[data-pick]").forEach(b=>{ b.onclick=()=>{ const [hi, key]=b.dataset.pick.split(":"), o={}; o[key]=b.dataset.v; shSet(hits[+hi].h.id, o); }; });
    pop.querySelectorAll("[data-act]").forEach(b=>{ b.onclick=()=>{ const [hi, j]=b.dataset.act.split(":"), hit=hits[+hi]; hit.h.ui(hit)[+j].run(hit); }; });
    if(was){ const f=pop.querySelector("[data-k='"+was+"']"); if(f){ f.focus(); if(was==="find") f.setSelectionRange(f.value.length, f.value.length); } }
    if(at){ const r={ width:pop.offsetWidth, height:pop.offsetHeight }; pop.style.left=Math.max(8, Math.min(innerWidth-r.width-8, at.right+6))+"px"; pop.style.top=Math.max(8, Math.min(innerHeight-r.height-8, at.top-8))+"px"; }
  }
  function shPlay(id){ const p=sndPath(id), a=p&&ED.snd&&ED.snd[p]; if(a&&a.play){ a.currentTime=0; a.play(); return; } SH.playWant=p; sndInfo(id); }      // (one not here yet plays when it comes)
  // the stage's shake, as the line asks for it: the picture jolted by its strength and settling over its frames
  function shShake(hit){ const cv=$("trail-stage"); if(!cv||!MOTION_OK()) return; const amp=Math.min(40, +hit.slots.intensity.v||0), n=Math.max(1, Math.round(+(hit.slots.duration&&hit.slots.duration.v)||12)), way=hit.way; let f=0;
    const step=()=>{ if(f>=n){ cv.style.transform=""; return; } const k=amp*(1-f/n)*(f%2?-1:1)*0.5, r=Math.random()*2-1; cv.style.transform="translate("+(way==="verticalShake"?0:k)+"px,"+(way==="horizontalShake"?0:k*r)+"px)"; f++; requestAnimationFrame(step); }; step(); }

  // ── the handle on the stage: a point (where something starts), an arrow (a speed), or a hit's angle on its box
  function shStageHit(){ if(!SH.open||!peerOwns("script")) return null; return shHits(SH.open.line).find(x=>x.h.stage)||null; }
  function shHitAt(hit, move, f){     // a hitbox's centre on a frame: the hit box layer with that index
    const l=(move.layers||[]).find(q=>q.type==="COLLISION_BOX"&&q.kind==="HIT_BOX"&&(q.index===hit.index||(q.index==null&&/\d+$/.test(q.name||"")&&+(/\d+$/.exec(q.name)[0])===hit.index)));
    const s=l&&edSymAt(l, f); if(!s) return [0, -30]; const c=edCorners(s); return [(c[0][0]+c[2][0])/2, (c[0][1]+c[2][1])/2];
  }
  function shStageMarks(move, f){      // where the handle is drawn, in animation units: { from, to } for an arrow, { at } for a point
    const hit=shStageHit(); if(!hit) return null; const v=k=>{ const d=SH.drag&&SH.drag.vals&&SH.drag.vals[k]; return d!=null?d:(hit.slots[k]&&hit.slots[k].v!=null?hit.slots[k].v:0); };
    const fs=shFs(move);
    if(hit.h.stage==="point") return { hit:hit, at:[v("x")/fs, v("y")/fs] };
    if(hit.h.stage==="arrow") return { hit:hit, from:[0, -30], to:[v("x")*8/fs, -30+v("y")*8/fs] };
    const c=shHitAt(hit, move, f), a=v("angle")*Math.PI/180, len=14+v("baseKnockback")*0.5; return { hit:hit, from:c, to:[c[0]+Math.cos(a)*len, c[1]-Math.sin(a)*len] };
  }
  // what a point's line makes, to draw under its handle: the entity its content id names, at the animation the line asks
  // for (else its first). one not read yet is asked for, and drawn once it comes
  // an entity's base scale, as its stats file says (1 until that file is read; it is asked for)
  function shScaleOf(ent){
    const d=TRAIL.data; if(!d||!ent) return 1;
    let m=null; try{ m=JSON.parse(d.manifestText||"null"); }catch(x){}
    const c=((m&&m.content)||[]).find(x=>x.id===ent.id&&x.objectStatsId), path=c&&(d.scriptIds||{})[c.objectStatsId]; if(!path) return 1;
    const text=TRAIL.edits["file:"+path]!==undefined?TRAIL.edits["file:"+path]:TRAIL.docs[path];
    if(text===undefined){ ED.statAsked=ED.statAsked||{}; if(!ED.statAsked[path]){ ED.statAsked[path]=true; ipcSend("@@trail:file:"+JSON.stringify({ project:d.path, path:path })); } return 1; }
    const n=/\bbaseScaleX\s*:\s*([\d.]+)/.exec(text); return n&&+n[1]>0?+n[1]:1;
  }
  // the game reads a line's numbers in world units; the stage draws the animation unscaled, so they're divided by the fighter's scale
  function shFs(move){ const d=TRAIL.data; return shScaleOf(((d&&d.entities)||[]).find(e=>e.file===(move&&move.entity))); }
  function shArt(hit){
    const d=TRAIL.data, a=hit.art; if(!a||!a.content) return null; const e=(d.entities||[]).find(x=>x.id===a.content); if(!e||!(e.animations||[]).length) return null;
    const anim=a.anim&&e.animations.indexOf(a.anim)>=0?a.anim:e.animations[0], m=stageMove(e.file, anim); if(m){ m.artScale=hit.h.id==="proj"?shScaleOf(e):1; return m; }
    if(TRAIL.also.indexOf(e.file+"::"+anim)<0) animAsk(d, e.file, anim); return null;
  }
  function shStageDraw(ctx, move, f, Z, ox, oy){
    const m=shStageMarks(move, f); if(!m) return;
    // (it plays from the frame its line runs on, as it would in the game)
    if(m.at){ const art=shArt(m.hit), w=shWhere(), v=k=>{ const sl=m.hit.slots[k]; return sl&&sl.v!=null?sl.v:1; };
      if(art&&art.total){ const fi=((f-(w.frame?w.frame-1:0))%art.total+art.total)%art.total; trailPose(ctx, art, fi, Z*(art.artScale||1)*Math.abs(m.hit.slots.scaleX?v("scaleX"):1)/shFs(move), ox+m.at[0]*Z, oy+m.at[1]*Z, window.devicePixelRatio||1, 0.9); } } const at=p=>[ox+p[0]*Z, oy+p[1]*Z], ink=tcA(1), acc=getComputedStyle(document.documentElement).getPropertyValue("--accent").trim()||"#d97757";
    ctx.save(); ctx.lineWidth=2; ctx.strokeStyle=acc; ctx.fillStyle=acc;
    if(m.at){ const p=at(m.at); ctx.beginPath(); ctx.arc(p[0], p[1], 7, 0, Math.PI*2); ctx.globalAlpha=.25; ctx.fill(); ctx.globalAlpha=1; ctx.stroke();
      ctx.beginPath(); ctx.moveTo(p[0]-11, p[1]); ctx.lineTo(p[0]+11, p[1]); ctx.moveTo(p[0], p[1]-11); ctx.lineTo(p[0], p[1]+11); ctx.lineWidth=1; ctx.stroke();
      const o=at([0, 0]); ctx.setLineDash([3, 3]); ctx.globalAlpha=.6; ctx.beginPath(); ctx.moveTo(o[0], o[1]); ctx.lineTo(p[0], p[1]); ctx.stroke(); ctx.setLineDash([]); ctx.globalAlpha=1;
      if(m.hit.label){ ctx.font="11px "+getComputedStyle(document.body).fontFamily; ctx.fillStyle=ink; ctx.fillText(m.hit.label, p[0]+10, p[1]-10); }
      SH.grab=p; }
    else { const a=at(m.from), b=at(m.to), ang=Math.atan2(b[1]-a[1], b[0]-a[0]);
      if(m.hit.h.stage==="arrow"){ ctx.globalAlpha=.5; for(let i=1;i<=8;i++){ const q=[a[0]+(b[0]-a[0])*i/8, a[1]+(b[1]-a[1])*i/8]; ctx.beginPath(); ctx.arc(q[0], q[1], 1.6, 0, Math.PI*2); ctx.fill(); } ctx.globalAlpha=1; }
      ctx.beginPath(); ctx.moveTo(a[0], a[1]); ctx.lineTo(b[0], b[1]); ctx.stroke();
      ctx.beginPath(); ctx.moveTo(b[0], b[1]); ctx.lineTo(b[0]-9*Math.cos(ang-0.45), b[1]-9*Math.sin(ang-0.45)); ctx.lineTo(b[0]-9*Math.cos(ang+0.45), b[1]-9*Math.sin(ang+0.45)); ctx.closePath(); ctx.fill();
      ctx.beginPath(); ctx.arc(a[0], a[1], 3, 0, Math.PI*2); ctx.fill(); SH.grab=b; }
    ctx.restore();
  }
  function shStageDown(e){
    const hit=shStageHit(), g=SH.grab; if(!hit||!g||!TRAIL.geo) return false; const cv=$("trail-stage"), r=cv.getBoundingClientRect();
    if(Math.hypot(e.clientX-r.left-g[0], e.clientY-r.top-g[1])>10) return false; const G=TRAIL.geo, now=trailNow(), f=Math.min(TRAIL.frame, now.move.total)-1, id=hit.h.id; cv.setPointerCapture(e.pointerId);
    const fs=shFs(now.move), unit=ev=>[(ev.clientX-r.left-G.ox)/G.Z, (ev.clientY-r.top-G.oy)/G.Z]; SH.drag={ vals:{} };
    cv.onpointermove=ev=>{ const p=unit(ev), snap=v=>ev.altKey?Math.round(v/5)*5:Math.round(v);
      if(hit.h.stage==="point") SH.drag.vals={ x:snap(p[0]*fs), y:snap(p[1]*fs) };
      else if(hit.h.stage==="arrow"){ const o={}; if(hit.slots.x) o.x=Math.round(p[0]*fs/8*2)/2; if(hit.slots.y) o.y=Math.round((p[1]+30)*fs/8*2)/2; SH.drag.vals=o; }
      else { const c=shHitAt(hit, now.move, f), dx=p[0]-c[0], dy=p[1]-c[1]; if(Math.hypot(dx, dy)*G.Z<4) return; let ang=Math.atan2(-dy, dx)*180/Math.PI; ang=Math.round(((ang%360)+360)%360/(ev.altKey?15:1))*(ev.altKey?15:1)%360;
        const o={ angle:ang }; if(ev.shiftKey) o.baseKnockback=Math.max(0, Math.round((Math.hypot(dx, dy)-14)/0.5)); SH.drag.vals=o; }
      trailStage(); };
    cv.onpointerup=cv.onpointercancel=()=>{ cv.onpointermove=cv.onpointerup=cv.onpointercancel=null; const vals=SH.drag&&SH.drag.vals; SH.drag=null; if(vals&&Object.keys(vals).length) shSet(id, vals); else trailStage(); };
    return true;
  }
  document.addEventListener("pointerdown", e=>{ const b=e.target.closest&&e.target.closest(".hx-bolt");
    if(b){ e.preventDefault(); e.stopPropagation(); const n=+b.dataset.l; if(SH.open&&SH.open.line===n){ shClose(); return; } shOpen(n, b); return; }
    const pop=$("sh-pop"); if(pop&&!pop.contains(e.target)&&!(e.target.closest&&e.target.closest("#trail-stage, #hx-ed"))) shClose(); }, true);
  document.addEventListener("keydown", e=>{ if(e.key==="Escape"&&SH.open){ e.preventDefault(); e.stopPropagation(); shClose(); } }, true);
  // ── completion
  function hxBack(src, i){ let d=0; for(let k=i;k>=0;k--){ const c=src[k]; if(c===")"||c==="]") d++; else if(c==="("||c==="["){ d--; if(d===0) return k; } } return -1; }
  function hxResolve(chain){        // what a written chain (a.b(c).d) is, by the api and by what the script's own variables hold
    const T=hxLex(chain).toks.filter(t=>t.t!=="com"); if(!T.length||!HX.api) return null;
    if(T[0].t!=="id"&&T[0].t!=="kw") return null; let e=hxBase(T[0].v, HX.vars||{}, HX.decl||{}), i=1;
    while(i<T.length){ const t=T[i];
      if(t.v==="."||t.v==="?."){ const f=T[i+1]; if(!f) return null; i+=2; if(!e.ty) return null; const m=hxMember(e.ty, f.v); if(!m) return null; e=m.k==="f"?{ fn:m, ty:null }:hxTypeOf(m.t); continue; }
      if(t.v==="("){ const c=hxClose(T, i); if(c<0) return null; i=c+1; e=e.fn?hxTypeOf(e.fn.t):{ ty:null }; continue; }
      if(t.v==="["){ const c=hxClose(T, i); if(c<0) return null; i=c+1; e={ ty:e.arr||null }; continue; }
      return null; }
    return e;
  }
  function hxChainBefore(src, dot){ // the chain written before a dot at `dot`
    let s=dot;
    for(;;){
      if(s>0&&(src[s-1]===")"||src[s-1]==="]")){ const o=hxBack(src, s-1); if(o<0) return null; s=o; continue; }
      let q=s; while(q>0&&/[\w$]/.test(src[q-1])) q--; if(q===s) break; s=q;
      if(s>0&&src[s-1]==="."){ s--; if(s>0&&src[s-1]==="?") s--; continue; } break;
    }
    return s<dot?src.slice(s, dot):null;
  }
  function hxComplete(forced){
    if(HX.json) return jsonComplete(forced);
    const el=hxEls(), ta=el.ta; if(!HX.on||ta.readOnly||ta.selectionStart!==ta.selectionEnd){ hxPopShut(); return; }
    const src=ta.value, caret=ta.selectionStart; const inTok=(HX.lex?HX.lex.toks:[]).find(t=>t.s<caret&&t.e>=caret&&(t.t==="str"||t.t==="com")); if(inTok&&!(inTok.t==="str"&&inTok.e===caret)){ hxPopShut(); return; }
    let i=caret; while(i>0&&/[\w$]/.test(src[i-1])) i--; const word=src.slice(i, caret), low=word.toLowerCase(); let items=[], of="";
    const dotted=i>0&&src[i-1]===".";
    if(dotted){
      if(HX.probsFor!==src){ clearTimeout(HX.timer); hxCheck(); }      // (what the script's variables hold, as of this keystroke)
      const dot=src[i-2]==="?"?i-2:i-1, chain=hxChainBefore(src, dot), e=chain?hxResolve(chain):null;
      if(!e||!e.ty){ hxPopShut(); return; }
      of=e.ty; let all=hxMembers(e.ty); const stat=all.filter(m=>m.st), inst=all.filter(m=>!m.st); all=e.stat&&stat.length?stat:(!e.stat&&inst.length?inst:all);
      items=all.map(m=>({ n:m.n, k:m.k, s:m.s, d:m.d, fn:m.k==="f", none:m.k==="f"&&m.a[1]===0 }));
    } else {
      if(!forced&&word.length<2){ hxPopShut(); return; }
      const seen={}, add=(n,k,s,d)=>{ if(!seen[n]&&n!==word){ seen[n]=1; items.push({ n:n, k:k, s:s||"", d:d||"" }); } };
      const mine=hxLocals(); Object.keys(mine).forEach(n=>{ const m=mine[n]; if(n!==word&&!seen[n]){ seen[n]=1; items.push({ n:n, k:m.k==="f"?"f":"l", s:m.s, d:m.d, fn:m.k==="f", none:m.k==="f"&&/\(\s*\)$/.test(m.s), mine:true }); } });
      (HX.lex?HX.lex.toks:[]).forEach(t=>{ if(t.t==="id"&&!(t.e===caret&&t.s===i)) add(t.v, "l", (HX.vars||{})[t.v]?"a "+HX.vars[t.v]:"in this script"); });
      if(HX.api){ add("self", "g", HX.selfTy||""); Object.keys(hxGlobals()).forEach(g=>add(g, "g", hxGlobals()[g])); Object.keys(HX.api.vars).forEach(v=>add(v, "g", HX.api.vars[v])); Object.keys(HX.api.types).forEach(t=>add(t, "c", "class")); }
      hxKw().forEach(k=>add(k, "w", "keyword"));
    }
    items=items.map(x=>{ const m=hxMatch(x.n, word); if(m) x.hit=m.at; return m?[m.rank, x]:null; }).filter(Boolean).sort((p,q)=>p[0]-q[0]||(p[1].n<q[1].n?-1:p[1].n>q[1].n?1:0)).map(p=>p[1]);
    if(!items.length||(items.length===1&&items[0].n===word)){ hxPopShut(); return; }
    HX.pop={ items:items.slice(0, 200), sel:0, from:i, at:caret, of:of }; hxPaint(); hxPopDraw();
  }
  // a comment's words taken apart: what it says, then each @param (or "- name - text" under "Parameters:"), what it
  // gives back, and any other tag (@deprecated, @see, @example, @throws, @since ...) under its own name
  function hxDocParts(text){
    const out={ said:[], params:[], gives:"", tags:[] }; let cur=null, listing=false;
    String(text||"").split("\n").forEach(raw=>{ const line=raw.trim(); if(!line){ if(cur&&cur.k==="example") cur.t+="\n"; return; }
      let m;
      if((m=/^@(?:param|arg|argument)\s+(?:\{[^}]*\}\s*)?\[?([\w$.]+)\]?\s*-?\s*(.*)$/.exec(line))){ cur={ k:"param", n:m[1], t:m[2] }; out.params.push(cur); listing=false; return; }
      if((m=/^@(?:returns?|return)\s*(?:\{[^}]*\}\s*)?(.*)$/.exec(line))){ cur={ k:"return", t:m[1] }; out.gives=cur; listing=false; return; }
      if((m=/^@(\w+)\s*(.*)$/.exec(line))){ cur={ k:m[1].toLowerCase(), t:m[2] }; out.tags.push(cur); listing=false; return; }
      if(/^parameters:?$/i.test(line)){ listing=true; cur=null; return; }
      if(listing&&(m=/^-\s*([\w$.]+)\s*-\s*(.*)$/.exec(line))){ cur={ k:"param", n:m[1], t:m[2] }; out.params.push(cur); return; }
      if(cur&&!listing) cur.t+=(cur.k==="example"?"\n":" ")+(cur.k==="example"?raw:line); else if(cur) cur.t+=" "+line; else out.said.push(line); });
    if(out.gives) out.gives=out.gives.t; return out;
  }
  function hxDocHtml(text, at){     // (at: the argument the caret is on, lit)
    const d=hxDocParts(text), code=t=>trailEsc(t).replace(/`([^`]+)`/g, "<code>$1</code>"), label={ deprecated:"Deprecated", see:"See", example:"Example", throws:"Throws", since:"Since", default:"Default", note:"Note", todo:"To do" };
    let h=d.said.length?'<p>'+code(d.said.join("\n")).replace(/\n/g, "<br>")+'</p>':"";
    if(d.params.length) h+='<dl>'+d.params.map(q=>'<dt'+(q.n===at?' class="on"':'')+'>'+trailEsc(q.n)+'</dt><dd>'+code(q.t)+'</dd>').join("")+'</dl>';
    if(d.gives) h+='<p class="tag"><b>Returns</b> '+code(d.gives)+'</p>';
    d.tags.forEach(t=>{ h+=t.k==="example"?'<p class="tag"><b>Example</b></p><pre>'+trailEsc(t.t.replace(/^\n+|\n+$/g, ""))+'</pre>':'<p class="tag'+(t.k==="deprecated"?" old":"")+'"><b>'+(label[t.k]||t.k.charAt(0).toUpperCase()+t.k.slice(1))+'</b> '+code(t.t)+'</p>'; });
    return h;
  }
  // the script's own functions and variables, with the comment written over each (a /** */ block, or // lines)
  function hxLocals(){
    const toks=HX.lex?HX.lex.toks:[], src=HX.src||"", out={};
    for(let i=0;i<toks.length;i++){ const t=toks[i]; if(t.t!=="kw"||(t.v!=="function"&&t.v!=="var"&&t.v!=="final")) continue; const n=toks[i+1]; if(!n||n.t!=="id") continue;
      let doc="", k=i-1; const parts=[];
      while(k>=0&&toks[k].t==="com"&&!/\n\s*\n/.test(src.slice(toks[k].e, toks[k+1].s))){ const c=toks[k].v; if(c.indexOf("/*")===0){ parts.unshift(c.replace(/^\/\*+|\*+\/$/g, "").split("\n").map(l=>l.replace(/^\s*\*? ?/, "")).join("\n").trim()); break; } parts.unshift(c.replace(/^\/\/+ ?/, "")); k--; }
      doc=parts.join("\n").trim();
      if(t.v==="function"){ const open=toks[i+2]; if(!open||open.v!=="(") continue; let d=0, j=i+2; for(;j<toks.length;j++){ if(toks[j].v==="("&&toks[j].t==="p") d++; else if(toks[j].v===")"&&toks[j].t==="p"){ d--; if(!d) break; } }
        if(j<toks.length&&!out[n.v]) out[n.v]={ n:n.v, k:"f", s:src.slice(n.s, toks[j].e).replace(/\s+/g, " "), d:doc, line:hxLineOf(src, n.s) }; }
      else if(!out[n.v]&&doc) out[n.v]={ n:n.v, k:"v", s:n.v, d:doc, line:hxLineOf(src, n.s) }; }
    return out;
  }
  function hxPopDraw(){
    const P=HX.pop; if(!P) return; if(hxSuggDraw()) return; let box=$("hx-pop"); if(!box){ box=document.createElement("div"); box.id="hx-pop"; box.className="hx-pop"; document.body.appendChild(box); }
    const icon={ f:"ƒ", v:"•", l:"x", g:"◆", c:"C", w:"k" }, it=P.items[P.sel];
    box.innerHTML='<div class="hx-list">'+P.items.map((x,i)=>'<button class="'+(i===P.sel?"on":"")+'" onmousedown="event.preventDefault(); hxPopPick('+i+')"><i class="k-'+x.k+'">'+(icon[x.k]||"")+'</i><b>'+trailEsc(x.n)+'</b><span>'+trailEsc(x.k==="f"||x.k==="v"?x.s.slice(x.n.length):x.s)+'</span></button>').join("")+'</div>'
      +(it&&(it.d||it.s)?'<div class="hx-doc"><code>'+trailEsc(it.s||it.n)+'</code>'+hxDocHtml(it.d)+(P.of?'<em>'+trailEsc(P.of)+'</em>':"")+'</div>':"");
    const mark=$("hx-caret"), r=mark?mark.getBoundingClientRect():hxEls().ta.getBoundingClientRect(), w=box.offsetWidth, h=box.offsetHeight;
    box.style.left=Math.max(6, Math.min(r.left, window.innerWidth-w-6))+"px"; box.style.top=(r.bottom+HX.LH+h>window.innerHeight&&r.top-h-4>0?r.top-h-4:r.top+HX.LH+2)+"px";
    const on=box.querySelector(".hx-list .on"); if(on&&on.scrollIntoView) on.scrollIntoView({ block:"nearest" });
  }
  function hxPopShut(){ const had=!!HX.pop; HX.pop=null; const box=$("hx-pop"); if(box) box.remove(); const sg=$("hx-sugg"); if(sg) sg.innerHTML=""; if(had) hxPaint(); }
  function hxPopPick(i){
    const P=HX.pop, ta=hxEls().ta; if(!P) return; const x=P.items[i===undefined?P.sel:i]; if(!x) return;
    const tail=x.fn?(ta.value[ta.selectionStart]==="("?"":(x.none?"()":"(")):""; hxPopShut();
    // (a json key or value: put whole over the word the caret is in, the caret left inside what it opens)
    if(x.put!==undefined){ hxPut(ta, P.from, Math.max(P.to, ta.selectionStart), x.put); if(x.back) ta.selectionStart=ta.selectionEnd=ta.selectionStart-x.back; hxInput(); return; }
    hxPut(ta, P.from, ta.selectionStart, x.n+tail); hxInput(); hxSig();
  }
  function hxPut(ta, from, to, text){ ta.focus(); ta.setSelectionRange(from, to); let ok=false; try{ ok=document.execCommand("insertText", false, text); }catch(x){}
    if(!ok){ ta.value=ta.value.slice(0, from)+text+ta.value.slice(to); ta.selectionStart=ta.selectionEnd=from+text.length; } }
  function hxSig(){                 // inside a call's brackets: what the function wants, and which argument the caret is on
    const el=hxEls(), ta=el.ta; if(!el.sig) return; if(!HX.on||!HX.api){ el.sig.textContent=""; return; }
    const src=ta.value, caret=ta.selectionStart; let d=0, open=-1, arg=0;
    for(let k=caret-1;k>=0&&k>caret-600;k--){ const c=src[k]; if(c===")"||c==="]"||c==="}") d++; else if(c==="("||c==="["||c==="{"){ if(d===0){ if(c==="(") open=k; break; } d--; } else if(c===","&&d===0) arg++; else if(c===";"&&d===0) break; }
    if(open<1){ el.sig.textContent=""; return; }
    let q=open; while(q>0&&/[\w$]/.test(src[q-1])) q--; const name=src.slice(q, open); if(!name){ el.sig.textContent=""; return; }
    let m=null;
    if(src[q-1]==="."){ const dot=src[q-2]==="?"?q-2:q-1, chain=hxChainBefore(src, dot), e=chain?hxResolve(chain):null; m=e&&e.ty?hxMember(e.ty, name):null; }
    else if(!/function\s*$/.test(src.slice(Math.max(0, q-12), q))) m=hxLocals()[name]||null;
    if(!m||m.k!=="f"){ el.sig.textContent=""; return; }
    const inner=m.s.slice(m.s.indexOf("(")+1, m.s.lastIndexOf(")")); let parts=[], depth=0, cur="";
    for(const c of inner){ if("({[<".indexOf(c)>=0) depth++; else if(")}]>".indexOf(c)>=0&&!(c===">"&&cur.slice(-1)==="=")) depth--; if(c===","&&depth===0){ parts.push(cur); cur=""; } else cur+=c; } if(cur.trim()) parts.push(cur);
    el.sig.innerHTML='<code>'+trailEsc(m.n)+'('+parts.map((a,i)=>i===arg?'<b>'+trailEsc(a.trim())+'</b>':trailEsc(a.trim())).join(", ")+')'+trailEsc(m.s.slice(m.s.lastIndexOf(")")+1))+'</code>';
    const doc=hxDocParts(m.d), argName=((parts[arg]||"").trim().replace(/^[?.]+/, "").split(/[:?= ]/)[0])||"", about=doc.params.find(p=>p.n===argName);
    const says=about&&about.t?argName+": "+about.t:(doc.said[0]||""); if(says) el.sig.innerHTML+=' <span>'+trailEsc(says)+'</span>';
  }
  function hxKey(e){                // (true when the key was the editor's own)
    const ta=e.target, P=HX.pop; hxTipShut();
    if(e.key==="F12"){ e.preventDefault(); hxDefine(ta.selectionStart>0&&!/[\w$]/.test(ta.value[ta.selectionStart]||"")?ta.selectionStart-1:ta.selectionStart); return true; }
    if(P){
      if(e.key==="ArrowDown"||e.key==="ArrowUp"){ e.preventDefault(); P.sel=(P.sel+(e.key==="ArrowDown"?1:P.items.length-1))%P.items.length; hxPopDraw(); return true; }
      if((e.key==="Enter"&&!e.metaKey&&!e.ctrlKey)||e.key==="Tab"){ e.preventDefault(); hxPopPick(); return true; }
      if(e.key==="Escape"){ e.preventDefault(); e.stopPropagation(); hxPopShut(); return true; }
    }
    if(e.key===" "&&e.ctrlKey){ e.preventDefault(); hxComplete(true); return true; }
    if(e.key==="Enter"&&!e.metaKey&&!e.ctrlKey&&!e.shiftKey&&HX.on&&!HX.wrap&&!ta.readOnly){   // a new line starts where the last one did, one step in after a {
      const v=ta.value, a=ta.selectionStart, ls=v.lastIndexOf("\n", a-1)+1, lead=/^[ \t]*/.exec(v.slice(ls, a))[0], deeper=/[{(\[]\s*$/.test(v.slice(ls, a));
      e.preventDefault(); hxPut(ta, a, ta.selectionEnd, "\n"+lead+(deeper?"\t":"")); hxInput(); return true; }
    return false;
  }
  // ── find and replace, in the script that is open
  function hxFindOpen(){ const bar=$("hx-find"), ta=hxEls().ta; if(!bar||!HX.on&&!ta.value) return; bar.style.display=""; const q=$("hx-find-q"), sel=ta.value.slice(ta.selectionStart, ta.selectionEnd); if(sel&&sel.indexOf("\n")<0) q.value=sel; q.focus(); q.select(); hxFind(0); }
  function hxFindShut(){ $("hx-find").style.display="none"; hxEls().ta.focus(); }
  function hxFindAll(){ const q=$("hx-find-q").value, t=hxEls().ta.value, out=[]; if(!q) return out; const low=t.toLowerCase(), ql=q.toLowerCase(); for(let i=low.indexOf(ql);i>=0&&out.length<5000;i=low.indexOf(ql, i+ql.length)) out.push(i); return out; }
  function hxFind(dir){             // the match at or after the caret (0), the next (1) or the one before (-1): picked, and scrolled to
    const ta=hxEls().ta, hits=hxFindAll(), q=$("hx-find-q").value, n=$("hx-find-n"); if(!hits.length){ n.textContent=q?"0":""; return; }
    const at=dir<0?ta.selectionStart:(dir>0?ta.selectionEnd:ta.selectionStart); let i=dir<0?hits.length-1:0;
    if(dir<0){ for(let k=hits.length-1;k>=0;k--) if(hits[k]<at){ i=k; break; } } else { const k=hits.findIndex(h=>h>=at); i=k<0?0:k; }
    ta.setSelectionRange(hits[i], hits[i]+q.length); const line=hxLineOf(ta.value, hits[i])-1; if(line*HX.LH<ta.scrollTop||line*HX.LH>ta.scrollTop+ta.clientHeight-HX.LH*2) ta.scrollTop=Math.max(0, line*HX.LH-ta.clientHeight/2);
    n.textContent=(i+1)+"/"+hits.length; hxPaint();
  }
  function hxFindKey(e, inReplace){ if(e.key==="Escape"){ e.preventDefault(); e.stopPropagation(); hxFindShut(); } else if(e.key==="Enter"){ e.preventDefault(); if(inReplace) hxReplace(false); else hxFind(e.shiftKey?-1:1); } }
  function hxReplace(all){
    const ta=hxEls().ta, q=$("hx-find-q").value, r=$("hx-find-r").value; if(!q||ta.readOnly) return;
    if(all){ const hits=hxFindAll(); if(!hits.length) return; let t=ta.value, out="", last=0; hits.forEach(h=>{ out+=t.slice(last, h)+r; last=h+q.length; }); out+=t.slice(last); hxPut(ta, 0, t.length, out); }
    else { if(ta.value.slice(ta.selectionStart, ta.selectionEnd).toLowerCase()!==q.toLowerCase()){ hxFind(0); return; } hxPut(ta, ta.selectionStart, ta.selectionEnd, r); }
    hxInput(); trailCodeNote(); $("trail-code-text").blur(); hxFind(0);
  }
  // ── where the mouse is in the text, what is there, and where that was made
  function hxOffsetAt(e){
    const ta=hxEls().ta, r=ta.getBoundingClientRect(); if(HX.wrap||!HX.starts) return -1; const cs=getComputedStyle(ta);
    if(HX.cwFor!==cs.font){ const c=document.createElement("canvas").getContext("2d"); c.font=cs.font; HX.cw=c.measureText("MMMMMMMMMM").width/10; HX.cwFor=cs.font; }
    const x=e.clientX-r.left-12+ta.scrollLeft, y=e.clientY-r.top-10+ta.scrollTop, line=Math.floor(y/HX.LH); if(x<0||y<0||line>=HX.starts.length) return -1;
    const from=HX.starts[line], to=line+1<HX.starts.length?HX.starts[line+1]-1:HX.src.length, want=x/HX.cw; let col=0;
    for(let i=from;i<to;i++){ const w=HX.src[i]==="\t"?4-(col%4):1; if(want<col+w) return i; col+=w; } return -1;
  }
  function hxWordAt(at){            // the name at a place in the text, and what it is: { name, s, e, m (a member of the api or of this script), of }
    const src=HX.src||""; if(at<0||!/[\w$]/.test(src[at]||"")) return null; let s=at, e=at; while(s>0&&/[\w$]/.test(src[s-1])) s--; while(e<src.length&&/[\w$]/.test(src[e])) e++;
    const tok=(HX.lex?HX.lex.toks:[]).find(t=>t.s<=at&&t.e>at); if(!tok||(tok.t!=="id"&&tok.t!=="kw")) return null; const name=src.slice(s, e); let m=null, of="";
    if(src[s-1]==="."&&HX.api){ const dot=src[s-2]==="?"?s-2:s-1, chain=hxChainBefore(src, dot), r=chain?hxResolve(chain):null; if(r&&r.ty){ m=hxMember(r.ty, name); of=r.ty; } }
    else { const mine=hxLocals()[name]; if(mine) m=Object.assign({ mine:true }, mine);
      else if(HX.api){ const b=hxBase(name, HX.vars||{}, HX.decl||{}); if(b.ty||b.arr) m={ n:name, k:"v", s:name+": "+(b.arr?b.arr+"[]":b.ty)+(b.stat?" (class)":""), d:"" }; } }
    return { name:name, s:s, e:e, m:m, of:of };
  }
  function hxTipShut(){ clearTimeout(HX.tipT); const t=$("hx-tip"); if(t) t.remove(); }
  function hxHover(e){              // a rest of the mouse on a name shows what it is
    hxTipShut(); if(!HX.on||HX.pop||e.buttons) return; const x=e.clientX, y=e.clientY;
    HX.tipT=setTimeout(()=>{ const w=hxWordAt(hxOffsetAt({ clientX:x, clientY:y })); if(!w||!w.m) return;
      const tip=document.createElement("div"); tip.id="hx-tip"; tip.className="hx-tip"; tip.innerHTML='<div class="hx-doc"><code>'+trailEsc(w.m.s||w.name)+'</code>'+hxDocHtml(w.m.d)+(w.of?'<em>'+trailEsc(w.of)+'</em>':"")+'</div>'; document.body.appendChild(tip);
      const r=tip.getBoundingClientRect(); tip.style.left=Math.max(6, Math.min(x+10, window.innerWidth-r.width-6))+"px"; tip.style.top=(y+18+r.height>window.innerHeight?Math.max(6, y-r.height-10):y+18)+"px"; }, 380);
  }
  function hxDefine(at){            // go to where the name at `at` is made: in this script, or (from a frame script) in its entity's own
    const w=hxWordAt(at); if(!w) return false; const src=HX.src, toks=HX.lex?HX.lex.toks:[];
    for(let i=0;i<toks.length-1;i++){ const a=toks[i], b=toks[i+1]; if(a.t==="kw"&&(a.v==="function"||a.v==="var"||a.v==="final")&&b.t==="id"&&b.v===w.name&&b.s!==w.s){ const ta=hxEls().ta; ta.focus(); ta.setSelectionRange(b.s, b.e); ta.scrollTop=Math.max(0, (hxLineOf(src, b.s)-1)*HX.LH-ta.clientHeight/2); hxPaint(); return true; } }
    const fr=frameDoc(trailCodeKeyOf()), d=TRAIL.data; if(fr&&d){ const path=(d.contentScripts||{})[fr.move.entityId]; if(path&&((d.scriptNames||{})[path]||[]).indexOf(w.name)>=0){ HX.goTo=w.name; if(TRAIL.docs[path]!==undefined){ TRAIL.code="file:"+path; trailCodeFill(); } else trailOpenFile(path, "script"); return true; } }
    return false;
  }
  function hxGoPending(){ const name=HX.goTo; if(!name) return; HX.goTo=null; const toks=HX.lex?HX.lex.toks:[]; for(let i=0;i<toks.length-1;i++){ const a=toks[i], b=toks[i+1]; if(a.t==="kw"&&(a.v==="function"||a.v==="var"||a.v==="final")&&b.t==="id"&&b.v===name){ const ta=hxEls().ta; ta.focus(); ta.setSelectionRange(b.s, b.e); ta.scrollTop=Math.max(0, (hxLineOf(HX.src, b.s)-1)*HX.LH-ta.clientHeight/2); hxPaint(); return; } } }
  function hxTyped(){ hxInput(); const ta=hxEls().ta, c=ta.value[ta.selectionStart-1]||""; if(/[\w$.]/.test(c)||(HX.json&&c==='"')) hxComplete(false); else hxPopShut(); hxSig(); }
  function hxMoved(){ if(HX.pop&&hxEls().ta.selectionStart!==HX.pop.at) hxPopShut(); hxSig(); hxFnsSoon(); }
  window.hxState = function(){ return { probs:HX.probs, pop:HX.pop?HX.pop.items.slice(0, 12).map(x=>x.n):null, of:HX.pop?HX.pop.of:"", self:HX.selfTy, api:!!HX.api }; };   // test hook
