  // ── THE LOOK WIZARD: a look made from start to name beside a picture of the open move in it, playing. what it makes is an
  // entry of the project's `trailLooks`: a mode, the recipe it starts from with what was changed, and its colours. the trails
  // that name it follow it, so one made here can be opened and changed again
  const LW={ on:false, step:0, d:null, was:null, sim:null, soon:0, raf:0, at:0, asked:0 };
  const LW_STEPS=["Start", "Shape", "Color", "Details", "Name"];
  // the numbers of a recipe offered, each with its name, its ends, and which trails it does something on. (its ends keep it
  // to what looks right: the script takes any)
  const LW_NUMBERS={
    Shape:[["baseLength", "Length", 2, 16, 1, "sword"], ["baseLength", "Length", 3, 40, 1, "comet"], ["baseSize", "Width", .4, 2, .05], ["reachFrom", "Starts At", 0, .9, .05, "sword"], ["tailCurve", "Tail Narrowing", .4, 3, .1, "drawn"], ["bandTail", "Tail Width", 0, 1, .05, "band"]],
    Details:[["baseOpacity", "Opacity", .2, 1, .05], ["glowSize", "Glow", 0, 2.5, .05], ["glowOpacity", "Strength", 0, 1, .05, "sword"], ["rimWidth", "Edge Line", 0, 12, 1, "sword"], ["streaks", "Streaks", 0, 8, 1, "sword"], ["streakOpacity", "Strength", 0, 1, .05, "sword"],
      ["strands", "Strands", 0, 7, 1, "comet"], ["headSize", "Bright Head", 0, 1.5, .05, "comet"], ["sparkles", "Sparkles", 0, 1, .05], ["fadeFrames", "Fade Frames", 1, 20, 1], ["roundness", "Roundness", 0, 1, .05], ["momentum", "Momentum", 0, 1, .05]] };
  const LW_PANEL=["baseSize", "baseLength", "baseOpacity", "sparkles", "roundness"];      // (the panel has a setting for each of these above)
  const LW_COLORS=[["color", "Color"], ["innerColor", "Inner", "drawn"], ["tailColor", "Tail", "drawn"], ["tail", "Tail", "band"]];
  // those that are a part of another, shown under it: its name, its own if it is a colour, and the least of it that shows them (an
  // edge colour is on a drawn body with no line; a comet's glow is behind it until it is as wide)
  const LW_UNDER={ glowOpacity:["glowSize", "Glow"], glowColor:["glowSize", "Glow", "Color"], streakOpacity:["streaks", "Streaks"], rimColor:["rimWidth", "Edge Line", "Color", "sword"] };
  function lwLeast(k){ return k==="glowSize"?/sword/.test(lwGet("shape")||"")||/true/.test(lwGet("blade")||"")&&!lwTexture()?.1:1:k==="rimWidth"&&!lwTexture()?0:1; }
  function lwRaise(k){ const up=LW_UNDER[k]&&LW_UNDER[k][0]; if(up&&(lwGet(up)!==undefined?Number(lwGet(up)):lwNow(up))<lwLeast(up)) lwPut(up, String(lwLeast(up))); }
  function lwCan(){ const d=TRAIL.data; return !!(d&&d.looksRead&&d.textures); }
  function lwGet(k){ return trkOwn(LW.d.recipe, k); }
  function lwPut(k, v){ LW.d.recipe=trkPut(LW.d.recipe, k, v); }
  function lwTexture(){ return trkUnquote(lwGet("texture")); }
  function lwFits(when){ const sword=/sword/.test(lwGet("shape")||""); return !when||when==="comet"||when==="band"?!when||!sword&&(when==="comet"||!trkOwn(LW.d.base, "slices")):sword; }
  // what does nothing on the look as it is: a texture comes with its own body and tail, a drawing in slices or a torn tail with its own end
  function lwOff(k){ return !!lwTexture()&&["tails", "tailCurve", "bandTail", "innerColor", "tailColor", "tail"].includes(k)||k==="tailCurve"&&(lwGet("slices")!==undefined||lwTailOf()==="torn"); }
  function lwHas(k){ return (TRAIL.data.settings||{})[k]!==undefined||(TRAIL.data.fallbacks||{})[k]!==undefined; }
  // the look as the list has it. (its name while it is being made is one nothing else has)
  function lwText(name){ const over=lwOver(LW.d.recipe, LW.d.own), own=over.own; LW.d.recipe=over.recipe; return "{ name: "+JSON.stringify(name)+", mode: "+JSON.stringify(LW.d.recipe!==TRAIL.data.modeTexts[LW.d.mode]&&trkCustom()?"CUSTOM":LW.d.mode)+(LW.d.recipe===TRAIL.data.modeTexts[LW.d.mode]?"":", recipe: "+LW.d.recipe)+Object.keys(own).map(k=>", "+k+": "+own[k]).join("")+" }"; }
  // (a setting the project's author gave the script is not one it takes from a look by name. it goes in the recipe where the
  // script reads it there, and else stays on the trail's own line)
  function lwNamed(k){ const reads=TRAIL.data.lookReads||[]; return !reads.length||reads.includes(k); }
  function lwStays(k){ return k!=="recipe"&&(TRAIL.data.settings||{})[k]!==undefined&&!lwNamed(k)&&(!(TRAIL.data.recipeReads||[]).includes(k)||trkDefaults().some(x=>x.key===k)); }
  function lwOver(recipe, own){ const keep={}; Object.keys(own).forEach(k=>{ if(lwStays(k)) return; if(lwNamed(k)) keep[k]=own[k]; else recipe=trkPut(recipe, k, own[k]); }); return { recipe:recipe, own:keep }; }
  function lwModes(){ return (TRAIL.data.modes||[]).filter(m=>m!=="CUSTOM"&&lwPlain(TRAIL.data.modeTexts[m])); }
  function lwPlain(row){ return trkOwn(row, "sprite")===undefined; }      // (one that smears a picture of its own has none of these parts)

  // a trail's line as a look: the recipe it is drawn from, what it sets over it, and the mode it is nearest to. (`all`: with what
  // the project's defaults say of a part, which is over any recipe)
  function lwTake(text, all){
    const mode=trkMode(text), l=trkLook(mode), row=trkRowOf(text), kind=l?l.mode:mode, d={ name:"", mode:kind, recipe:row, base:TRAIL.data.modeTexts[kind==="CUSTOM"?trkNear(row):kind]||row, own:{} };
    trkKept().slice(1).forEach(k=>{ const v=trkOwn(text, k), w=v!==undefined?v:l&&(trkNames(text)||lwAll(k)===undefined)?trkOwn(l.text, k):undefined; if(w!==undefined&&w!==null) d.own[k]=w; });
    lwParts().forEach(k=>{ const v=trkOwn(text, k), w=v!==undefined?v:all?lwAll(k):undefined; if(w!==undefined) d.recipe=trkPut(d.recipe, k, w); });
    const c=trkOwn(d.recipe, "colors")||""; d.tail=!/sword/.test(trkOwn(d.recipe, "shape")||"")&&/^\[[^,]*,[^,]*\]$/.test(c)&&c!==trkOwn(d.base, "colors"); return d; }
  function lwAll(k){ return (trkDefaults().find(q=>q.key===k)||{}).value; }
  // the parts of a recipe there is a control for
  function lwParts(){ return [].concat(...Object.values(LW_NUMBERS)).map(n=>n[0]).filter((k, i, a)=>a.indexOf(k)===i&&!(TRAIL.data.settings||{})[k]).concat("texture", "crescent", "wisps", "tornTail"); }
  // and that look as the line of a trail of its own
  function lwInto(text, d){ let t=trkPut(trkPut(text, "mode", '"CUSTOM"'), "recipe", d.recipe); trkKept().slice(1).forEach(k=>{ t=trkPut(t, k, d.own[k]===undefined?null:d.own[k]); });
    lwParts().forEach(k=>{ const v=lwAll(k)!==undefined?trkOwn(d.recipe, k):undefined; t=trkPut(t, k, v===undefined?null:v); }); return t; }

  // ── in the Properties panel: the same controls on the open trail. changing one makes the trail CUSTOM, as it was but for that
  function lwPanel(){ return lwCan()&&trkCustom()&&lwPlain(trkRowOf(trkText())); }
  function lwHold(){ if(!LW.on){ LW.d=lwTake(trkText(), true); LW.d.was=JSON.stringify([LW.d.recipe, LW.d.own]); } }
  function lwOut(done){
    const was=trkMode(trkText()), e=TRAIL.data.entries[TRAIL.entry]; if(JSON.stringify([LW.d.recipe, LW.d.own])===LW.d.was) return done?trkSync():undefined;
    if(was!=="CUSTOM"){ toast("Changed to Custom"); if(e&&e.added) e.mode="CUSTOM"; } trkDragTo(lwInto(trkText(), LW.d)); if(done) lwDone(); }
  function lwDone(){ const from=trkFrom(); if(LW.on||!from) return; const key=trkKey(); TRK.held=false; TRK.base=null; trkTell(from); fxCommit(key, fxText(key)); trailVars(); trailLanes(); histSoon(); }
  function lwKeep(){ if(LW.on) lwShow(); else lwOut(true); }

  function lwOpen(name){
    if(!lwCan()) return; const l=name?trkLook(name):null; if(l&&!lwPlain(trkRow(name))) return;
    LW.d=lwTake(l?"{ mode: "+JSON.stringify(name)+" }":trkFlat(trailEntryText())); if(l) LW.d.name=name; if(!lwPlain(LW.d.recipe)) lwStart(lwModes()[0]);
    LW.was=l?l.name:null; LW.step=l?1:0; LW.on=true; if(TRAIL.playing) trailPlay(); $("lw-title").textContent=l?"Edit Style":"New Style"; $("look-overlay").classList.add("show"); trkArt(); lwShow(); lwPlay();
  }
  function lwShut(){ LW.on=false; LW.sim=null; LW.asked++; $("look-overlay").classList.remove("show"); if(LW.raf) cancelAnimationFrame(LW.raf); LW.raf=0; trkPics(); }
  function lwStart(mode){ LW.d.mode=mode; LW.d.recipe=LW.d.base=TRAIL.data.modeTexts[mode]; LW.d.own={}; LW.d.tail=false; }
  function lwPick(mode){ lwStart(mode); lwShow(); }
  function lwGo(n){ LW.step=Math.max(0, Math.min(n, LW_STEPS.length-1)); lwShow(); const f=LW.step===4&&$("lw-name"); if(f) f.focus(); }
  function lwNext(){ if(LW.step===LW_STEPS.length-1) lwSave(); else lwGo(LW.step+1); }

  // a texture put on the look in place of its drawn body, or taken off again
  function lwWrap(name){
    lwHold(); const t=TRAIL.data.textures[name]; if(!t){ if(lwGet("texture")!==undefined) lwPut("texture", '""'); return lwKeep(); }
    // (as wide as the drawing it takes the place of, its glow no bigger, and there for the whole fade)
    const tall=lwGet("slices")===undefined?1:+(lwGet("sliceSize")||1); if(tall!==1){ lwPut("baseSize", String(+(lwNow("baseSize")*tall).toFixed(3))); lwPut("glowSize", String(+(lwNow("glowSize")/tall).toFixed(3))); } lwPut("fadeStages", null);
    // (a glowing blade is thin in its box, and a picture there is all of it)
    if(/true/.test(lwGet("blade")||"")){ lwPut("baseSize", String(+(lwNow("baseSize")*1.6).toFixed(3))); lwPut("fadeFrames", "4"); lwPut("textureAhead", "0.5"); lwPut("fadeTrim", "1"); ["blade", "bladeFade", "bladeEdge", "bladeCurve", "bladeSplit", "bladeFlicker", "bladeFlash", "glowSize", "strands"].forEach(k=>lwPut(k, null)); }
    const hex="0x"+t.color.toString(16).toUpperCase().padStart(6, "0"); ["slices", "slicesUnder", "sliceSize", "sliceUnderSize", "colors", "recolored", "tornTail", "crescent", "wisps", "tailCurve", "bandTail", "fadeTurn", "fadeThin"].forEach(k=>lwPut(k, null));
    [["texture", JSON.stringify(name)], ["color", hex], ["drawnIn", hex], ["glowColor", hex], ["baseOpacity", "0.9"], ["rimWidth", "0"], ["streaks", "0"]].forEach(f=>lwPut(f[0], f[1])); LW.d.tail=false; ["color", "glowColor", "innerColor", "tailColor"].forEach(k=>delete LW.d.own[k]); lwKeep(); }
  function lwTail(kind){      // how a drawn sword's tail ends
    lwHold(); ["crescent", "wisps", "tornTail"].forEach(k=>lwPut(k, null)); if(kind==="crescent"){ lwPut("crescent", "0.6"); lwPut("wisps", "0.1"); } if(kind==="torn"){ lwPut("tornTail", "true"); lwPut("maxPoints", "14"); } lwKeep(); }
  function lwTailOf(){ return /true/.test(lwGet("tornTail")||"")?"torn":+(lwGet("crescent")||0)>0?"crescent":"point"; }
  // what a number or a colour is now, as the project's own script works it out
  function lwNow(k){ const s=LW.on?LW.sim&&LW.sim.sim.settings:lwSet(); if(k==="sparkles"||k==="roundness"){ const o=LW.d.own[k]; return o!==undefined?+o:s?+s[k]:0; }
    if(k==="tail") return s&&s.colors?s.colors[s.colors.length-1]:0xFFFFFF; const own=lwGet(k), color=/Color$|^color$/.test(k), start=String((TRAIL.data.fallbacks||{})[k]).replace(/^pick\(.*,\s*([-\d.]+)\)$/, "$1");
    return !color&&isFinite(own)?Number(own):!color&&isFinite(start)?Number(start):s&&s[k]!==undefined?s[k]:0; }
  function lwSet(){ const now=trailNow(); return (TRAIL.run&&now&&now.move&&now.entry&&trailSimNow()||{}).settings; }
  function lwNumber(k, v){ lwHold(); if(!isFinite(parseFloat(v))) return LW.on?lwShow():trkSync(); v=String(+(+v).toFixed(3)); lwRaise(k); if(k==="sparkles"||k==="roundness") LW.d.own[k]=v; else lwPut(k, v); lwSoon(); }
  function lwColor(k, v){
    lwHold(); const c=v===null?null:fxHex(String(v).replace("#", "").trim(), true); if(v!==null&&!/^0x[0-9A-F]{6}$/.test(c)) return LW.on?lwShow():trkSync(); if(c!==null) lwRaise(k);
    // (a comet's band runs from its colour to its tail's: once the tail is set the two are its whole list)
    if(k==="tail"||k==="color"&&LW.d.tail&&c){ const hex=n=>"0x"+(Number(n)&0xFFFFFF).toString(16).toUpperCase().padStart(6, "0"), head=k==="color"?c:hex(lwNow("color")), tail=k==="tail"?(c||trkOwn(LW.d.base, "colors")):hex(lwNow("tail"));
      LW.d.tail=!(k==="tail"&&!c); if(LW.d.tail){ lwPut("color", head); lwShades(head); lwPut("colors", "["+head+", "+tail+"]"); delete LW.d.own.color; } else lwPut("colors", tail||null); }
    else if(c===null) delete LW.d.own[k]; else LW.d.own[k]=c; lwSoon(); }

  // (the parts a mode names a colour for go with its main one, as the trail's own script shades them)
  function lwShades(to){ const at=(c, s)=>c>>s&255, light=c=>(at(c, 16)*.3+at(c, 8)*.59+at(c, 0)*.11)/255, mix=(a, b, k)=>[16, 8, 0].reduce((o, s)=>o|Math.round(at(a, s)*(1-k)+at(b, s)*k)<<s, 0), main=Number(trkOwn(LW.d.base, "color")), c=Number(to);
    ["innerColor", "rimColor", "glowColor"].forEach(k=>{ const own=trkOwn(LW.d.base, k); if(own===undefined) return; const part=Number(own), was=light(part), of=light(main);
      lwPut(k, "0x"+(c===main?part:part===main?c:was<=of?mix(0, c, was/of):mix(c, 0xFFFFFF, (was-of)/(1-of))).toString(16).toUpperCase().padStart(6, "0")); }); }

  // ── the picture: the open move in the look, playing over and over at the game's speed. a move with no box to draw from
  // shows the example its look has in the panel
  function lwSim(){
    const n=++LW.asked, d=TRAIL.data, name="\u0001", was=TRAIL.edits.looks, text=fxText("looks"), rest=trkLooks().filter(l=>l.name!==LW.was).map(l=>l.text); TRAIL.edits.looks="["+rest.concat([lwText(name)]).join(", ")+"]";
    const put=(sim, move, fps, art)=>({ sim:sim, move:move, fps:fps, art:art, any:sim.frames.some(f=>f.any) }), jobs=[];
    try{
      const e=d.entries[TRAIL.entry], entry=e&&trkTo(trkBare(fxText("entry:"+TRAIL.entry)), name);
      if(e&&!LW.example&&d.moves[e.move]&&d.moves[e.move].raw) jobs.push([trailJob(d, TRAIL.entry, { text:entry }), d.moves[e.move], +d.fps||60, null]);
      { const scene=LOOK_FOR[LW.d.mode==="CUSTOM"?trkNear(LW.d.recipe):LW.d.mode]||"slash", move=LOOK_MOVES[scene];
        const one="{ move: \""+scene+"\", mode: "+JSON.stringify(name)+", frontBox: CollisionBoxType.CUSTOMB"+(move.raw.CUSTOMC?", backBox: CollisionBoxType.CUSTOMC":"")+" }";
        jobs.push([trailJob({ entries:[{ move:scene }], moves:{ [scene]:move }, defaults:[], looksRead:true, run:trkRun(d), fps:60 }, 0, { text:one }), move, 60, TRK.art]); }
    } finally{ if(was===undefined) delete TRAIL.edits.looks; else TRAIL.edits.looks=was; TRK.looks=null; }
    const next=was=>{ const j=jobs.shift(); trailAsk("look", j[0], res=>{ if(LW.asked!==n||!LW.on) return; const out=put(res, j[1], j[2], j[3]); if(out.any||!jobs.length){ LW.sim=lwBox(out.any||!was?out:was); return lwSync(); } next(out); }); }; next(null); }
  function lwBox(out){      // how far it all reaches, so it stays put as it plays
    const k=1/(out.sim.scale||1), b={ x0:-40, y0:-70, x1:40, y1:5 }, own=TRAIL.imgs; if(out.art) TRAIL.imgs=Object.assign({}, own, out.art);
    try{ trailReach(out.sim.frames, (x, y)=>{ b.x0=Math.min(b.x0, x*k); b.y0=Math.min(b.y0, y*k); b.x1=Math.max(b.x1, x*k); b.y1=Math.max(b.y1, y*k); }); } finally{ TRAIL.imgs=own; }
    out.box=b; return out; }
  function lwSoon(){ if(!LW.on) return lwOut(false); if(!LW.soon) LW.soon=requestAnimationFrame(()=>{ LW.soon=0; if(!LW.on) return; lwSim(); }); }
  // it plays round and round from the frame that was open, or the first with a trail on it if that has none. stepping or dragging stops it
  function lwPlay(){
    LW.at=-1; LW.drawn=null; lwRun(true);
    const step=now=>{ if(!LW.on) return; LW.raf=requestAnimationFrame(step); const s=LW.sim, n=s?s.sim.frames.length:0; if(!n) return;
      if(LW.at<0){ const f=s.sim.frames, open=TRAIL.frame-1; LW.at=f[open]&&f[open].any?open:Math.max(0, f.findIndex(x=>x.any)); LW.clock=now; }
      if(LW.playing){ const by=Math.floor((now-LW.clock)*s.fps/1000); if(by>0){ LW.clock+=by*1000/s.fps; LW.at=(LW.at+by)%n; } } lwDraw(); };
    LW.raf=requestAnimationFrame(step); }
  function lwRun(on){ LW.playing=on; LW.clock=performance.now(); const b=$("lw-play"); b.innerHTML=TRAIL_ICONS[on?"pause":"play"]; b.title=on?"Pause":"Play"; }
  function lwSeek(i){ const n=LW.sim?LW.sim.sim.frames.length:0; if(!n) return; lwRun(false); LW.at=((i%n)+n)%n; lwDraw(); }
  function lwDraw(){
    const s=LW.sim, n=s.sim.frames.length, cv=$("lw-stage"), bar=$("lw-scrub"); LW.at=Math.min(LW.at, n-1); if(LW.at===LW.drawnAt&&LW.drawn===s) return;
    // (the frames it draws on are marked along the bar)
    if(LW.drawn!==s){ bar.max=n; let h="", a=-1; for(let i=0;i<=n;i++){ const any=i<n&&s.sim.frames[i].any; if(any&&a<0) a=i; if(!any&&a>=0){ h+="<i style='left:"+a/n*100+"%;width:"+(i-a)/n*100+"%'></i>"; a=-1; } } $("lw-marks").innerHTML=h; }
    LW.drawnAt=LW.at; LW.drawn=s; bar.value=LW.at+1; $("lw-clock").textContent=(LW.at+1)+" / "+n; lwPaint(cv, s, s.sim.frames[LW.at]); }
  document.addEventListener("keydown", e=>{ const a=document.activeElement; if(!LW.on||e.metaKey||e.ctrlKey||e.altKey||$("ask")||a&&a.tagName==="INPUT"||e.key===" "&&a&&a.tagName==="BUTTON") return;
    if(e.key===" ") lwRun(!LW.playing); else if(e.key==="ArrowLeft"||e.key===",") lwSeek(LW.at-1); else if(e.key==="ArrowRight"||e.key===".") lwSeek(LW.at+1); else return; e.preventDefault(); });
  function lwPaint(cv, s, fr){
    const dpr=Math.min(window.devicePixelRatio||1, 2), W=Math.round(cv.clientWidth*dpr), H=Math.round(cv.clientHeight*dpr); if(!W||!H) return; if(cv.width!==W||cv.height!==H){ cv.width=W; cv.height=H; }
    const ctx=cv.getContext("2d"), b=s.box, k=1/(s.sim.scale||1), Z=Math.min(4*dpr, (W-24*dpr)/(b.x1-b.x0), (H-24*dpr)/(b.y1-b.y0)), x=W/2-(b.x0+b.x1)/2*Z, y=H/2-(b.y0+b.y1)/2*Z, own=TRAIL.imgs, pool=TRAIL.scratch;
    if(s.art) TRAIL.imgs=Object.assign({}, own, s.art); TRAIL.scratch=LW.scratch||(LW.scratch=[]);
    try{ ctx.setTransform(1,0,0,1,0,0); ctx.globalAlpha=1; ctx.imageSmoothingEnabled=false; ctx.clearRect(0, 0, W, H); const put=steps=>{ trailPaint(ctx, steps, [Z*k, x-fr.x*Z*k, y-fr.y*Z*k], 1, 0); ctx.setTransform(1,0,0,1,0,0); ctx.globalAlpha=1; };
      put(fr.layers.back); trailPose(ctx, s.move, fr.f, Z, x, y, 1, 1); put(fr.layers.front); put(fr.layers.screen);
    } finally{ TRAIL.imgs=own; TRAIL.scratch=pool; } }

  // ── its controls, one row each: the wizard's, and the panel's
  function lwSeg(list, on, act, k){ return "<div class='lw-seg'"+(k?" data-off='"+k+"'":"")+">"+list.map(o=>"<button class='inj-act"+(o[0]===on?" on":"")+"' aria-pressed='"+(o[0]===on)+"' onclick='"+act+"(\""+o[0]+"\")'>"+o[1]+"</button>").join("")+"</div>"; }
  function lwColorRow(c, up){ const said=up?up[1]+" "+c[1]:c[1]; return "<div class='lk-row own"+(up?" sub":"")+"' data-c='"+c[0]+"'><span class='k'>"+c[1]+"</span><span class='fx-color'><input type='color' title='"+said+"' oninput='lwColor(\""+c[0]+"\", this.value)' onchange='lwDone()'><input class='v' spellcheck='false' title='"+said+" Code' onchange='lwColor(\""+c[0]+"\", this.value); lwDone()'></span><button class='fx-x' title='Reset' onclick='lwColor(\""+c[0]+"\", null); lwDone()'>×</button></div>"; }
  function lwNumberRows(step){
    return (LW_NUMBERS[step]||[]).filter(n=>lwHas(n[0])&&lwFits(n[5])&&(LW.on||!LW_PANEL.includes(n[0]))).map(n=>{ const up=LW_UNDER[n[0]], said=up?up[1]+" "+n[1]:n[1], lim="min='"+n[2]+"' max='"+n[3]+"' step='"+n[4]+"'";
      return "<div class='lk-row own"+(up?" sub":"")+"' data-n='"+n[0]+"'><span class='k'>"+n[1]+"</span><input type='range' title='"+said+"' "+lim+" oninput='lwNumber(\""+n[0]+"\", this.value)' onchange='lwDone()'><input type='number' class='v' title='"+said+"' "+lim+" onchange='lwNumber(\""+n[0]+"\", Math.min(Math.max(this.value, "+n[2]+"), "+n[3]+")); lwDone()'></div>"
        +Object.keys(LW_UNDER).filter(k=>LW_UNDER[k][2]&&LW_UNDER[k][0]===n[0]&&lwFits(LW_UNDER[k][3])).map(k=>lwColorRow([k, LW_UNDER[k][2]], LW_UNDER[k])).join(""); }).join(""); }
  function lwShape(){
    const tex=lwTexture(), all=TRAIL.data.textures;
    return "<div class='l-label'>Body</div>"+lwSeg([["drawn", "Drawn"], ["texture", "Texture"]], tex?"texture":"drawn", "lwBody")
      +(tex?"<div class='lk-tiles lw-tex'>"+Object.keys(all).map(n=>"<button class='lk-tile"+(n===tex?" on":"")+"' aria-pressed='"+(n===tex)+"' data-of='"+trailEsc(n)+"' onclick='lwWrap(this.dataset.of)'><img alt='' src='"+all[n].picture+"'><span>"+trailEsc(trkWords(n))+"</span></button>").join("")+"</div><div class='tv-row'><button class='inj-act' onclick='lwChoose()'>Choose Texture…</button><button class='inj-act' onclick='ipcSend(\"@@trail:texture-sample\")'>Download Template…</button></div>":"")
      +(lwFits("drawn")?"<div class='l-label'>Tail</div>"+lwSeg([["point", "Point"], ["crescent", "Crescent"], ["torn", "Torn"]], tex?"":lwTailOf(), "lwTail", "tails"):"")+lwNumberRows("Shape"); }
  function lwColors(){ return LW_COLORS.filter(c=>lwFits(c[2])&&(LW.on||c[0]!=="color")).map(c=>lwColorRow(c)).join(""); }
  function lwMore(){ lwHold(); const open=LW.more===undefined?LW.d.mode==="CUSTOM":LW.more;
    return "<div class='fx-grp lw-more' onclick='LW.more="+!open+"; trkDraw()'>"+TRAIL_ICONS[open?"down":"right"]+"<span class='nm'>More Settings</span></div>"+(open?"<div class='lw-step'>"+lwShape()+lwColors()+lwNumberRows("Details")+"</div>":""); }

  // ── its steps
  function lwShow(){
    const box=$("lw-step"), step=LW_STEPS[LW.step]; if(!LW.on) return; lwSim();
    $("lw-tabs").innerHTML=LW_STEPS.map((s, i)=>"<button class='"+(i===LW.step?"on":"")+"' aria-pressed='"+(i===LW.step)+"' onclick='lwGo("+i+")'>"+s+"</button>").join("");
    let html=lwNumberRows(step);
    if(step==="Start") html=trkKinds(lwModes(), m=>"<button class='lk-tile"+(m===LW.d.mode?" on":"")+"' aria-pressed='"+(m===LW.d.mode)+"' data-mode='"+trailEsc(m)+"' onclick='lwPick(this.dataset.mode)'><canvas width='192' height='112'></canvas><span>"+trailEsc(trkName(m))+"</span></button>");
    if(step==="Shape") html=lwShape();
    if(step==="Color") html=lwColors();
    if(step==="Name") html="<input id='lw-name' class='l-input' spellcheck='false' placeholder='Style Name' value='"+trailEsc(LW.d.name).replace(/'/g, "&#39;")+"' oninput='LW.d.name=this.value; $(\"lw-err\").textContent=\"\"'><div id='lw-err' class='err'></div>";
    box.innerHTML=html; if(LW.step!==LW.shown){ box.scrollTop=0; LW.shown=LW.step; }
    box.querySelectorAll("[data-mode] canvas").forEach(c=>{ const p=TRK.pics[c.parentNode.dataset.mode]; if(p&&p.width===c.width) c.getContext("2d").drawImage(p, 0, 0); });
    $("lw-back").style.visibility=LW.step?"":"hidden"; $("lw-next").textContent=LW.step===LW_STEPS.length-1?"Save":"Next"; lwSync();
  }
  function lwSync(box){      // its controls as the look is now
    box=box||$("lw-step"); box.querySelectorAll("[data-n]").forEach(r=>{ const v=lwNow(r.dataset.n), n=r.querySelector(".v"); if(document.activeElement!==r.querySelector("[type=range]")) r.querySelector("[type=range]").value=v; n.value=String(+(+v).toFixed(2)); });
    box.querySelectorAll("[data-c]").forEach(r=>{ const h=trkHex(lwNow(r.dataset.c))||"#ffffff", w=r.querySelector("[type=color]"); if(document.activeElement!==w) w.value=h; r.querySelector(".v").value=h.toUpperCase(); r.querySelector(".fx-x").style.visibility=(r.dataset.c==="tail"?LW.d.tail:LW.d.own[r.dataset.c]!==undefined)?"":"hidden"; });
    box.querySelectorAll("[data-n], [data-c], [data-off]").forEach(r=>{ const off=lwOff(r.dataset.n||r.dataset.c||r.dataset.off); r.classList.toggle("off", off); r.title=!off?"":lwTexture()?"Doesn't Work With Texture Trails":"Doesn't Work With This Tail"; r.querySelectorAll("input, button").forEach(x=>{ x.disabled=off; }); });
    if(!LW.on) return; const e=LW.sim&&LW.sim.sim.error; $("lw-note").textContent=e||""; }
  function lwBody(kind){ lwHold(); const names=Object.keys(TRAIL.data.textures); if(kind==="texture"){ if(!lwTexture()) lwWrap([/true/.test(lwGet("blade")||"")?"trail_fire_direct":"", /true/.test(lwGet("thrust")||"")?"trail_fire_lunge":"", names[0]].find(n=>names.includes(n))); return; }
    if(lwTexture()){ const near=trkNear(LW.d.recipe), m=LW.d.mode==="CUSTOM"||!TRAIL.data.modeTexts[LW.d.mode]?near:LW.d.mode, to=trkOwn(TRAIL.data.modeTexts[m], "texture")?lwDrawn(m):m; if(!LW.on) return trkWear(to); lwStart(to); lwShow(); } }
  // (the drawn look of the same kind that is nearest, but for the colours a picture brings its own of)
  function lwDrawn(m){ const like=lwModes().filter(x=>!trkOwn(TRAIL.data.modeTexts[x], "texture")&&trkKind(x)===trkKind(m)); return like.length?trkNear(["color", "glowColor"].reduce((r, k)=>trkPut(r, k, null), LW.d.recipe), like):m; }
  function lwChoose(){ LW.want=LW.on?null:TRAIL.entry; ipcSend("@@trail:texture:"+TRAIL.data.path); }
  // (a texture was added to the project: it is taken in as it is, so nothing unsaved is lost to reading the project again)
  window.onTrailTexture=function(t){ const d=TRAIL.data; if(!d||d.path!==t.project||!d.textures||!d.run) return; d.textures=t.textures; const more=r=>Object.assign({}, r, { sprites:Object.assign({}, r.sprites, { [t.name]:t.sprite }) }); d.run=d.run.kit?Object.assign({}, d.run, { kit:more(d.run.kit) }):more(d.run);
    let left=Object.keys(t.images).length; Object.keys(t.images).forEach(id=>{ const im=new Image(); im.onload=im.onerror=()=>{ if(--left) return; if(LW.on||LW.want===TRAIL.entry&&trkKey()&&lwPanel()) lwWrap(t.name); LW.want=null; }; im.src=t.images[id]; TRAIL.imgs[id]=im; (TRAIL.raw=TRAIL.raw||{})[id]=im; }); toast("Added "+t.name); };

  function lwSave(){
    const name=LW.d.name===LW.was?LW.was:LW.d.name.replace(/[^\p{L}\p{N} _.+-]/gu, "").trim(), same=x=>x.toLowerCase()===name.toLowerCase(), no=t=>{ if(LW.step!==4) lwGo(4); $("lw-err").textContent=t; $("lw-name").focus(); };
    if(!name) return no("Give the style a name."); if(name!==LW.was&&(TRAIL.data.modes||[]).some(m=>same(m)||same(trkName(m)))) return no(name+" is a built-in style."); if(trkLooks().some(l=>same(l.name)&&l.name!==LW.was)) return no(name+" is already a style.");
    if(LW.was&&name!==LW.was&&trkMode("{}")===LW.was&&!trkAllCan()) return no(LW.was+" is the default style, so it keeps its name.");
    const text=lwText(name), was=LW.was&&trkLook(LW.was), now=fxText("looks"), list=trkLooks(), last=list[list.length-1], key=trkKey();
    if(was) trkLooksPut(now.slice(0, was.s)+text+now.slice(was.e)); else trkLooksPut(last?now.slice(0, last.comma||last.e)+(last.comma?"":",")+"\n\t"+text+now.slice(last.comma||last.e):"[\n\t"+text+"\n]");
    if(was&&was.name!==name) TRAIL.data.entries.forEach((e, i)=>{ const k="entry:"+i; if(fxText(k)&&trkUnquote(trkOwn(fxText(k), "mode"))===was.name) TRAIL.edits[k]=trkPut(fxText(k), "mode", JSON.stringify(name)); });
    if(was&&was.name!==name&&trkUnquote(trkOwn(trkAllText(), "mode"))===was.name) trkAllPut(trkPut(trkAllText(), "mode", JSON.stringify(name)));
    lwShut(); TRK.held=false; TRAIL.sims={}; if(key&&was) fxCommit(key, fxText(key)); else if(key) trkWrite(trkTo(trkBare(trkText(), true), name)); trailVars(); trailLanes(); trailDraw(); histSoon(); trailSaveShow();
  }
