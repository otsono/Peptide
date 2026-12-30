  // ── AN ERROR IN THE PAGE IS SAID: in the app's log, and on the screen (the same one once, not every frame of Play)
  window.pageFailed=function(e){
    const text=e&&e.message||String(e), at=String(e&&e.stack||"").split("\n").slice(0, 8).join(" < ");
    if(window.ipc) window.ipc.postMessage("@@log:page error"+(window.__PANE__?" in the "+window.__PANE__+" window":"")+": "+text+" "+at);
    if(pageFailed.last===text) return; pageFailed.last=text;
    if(typeof toast==="function") toast("Something went wrong: "+text, "err");
  };
  window.addEventListener("error", e=>pageFailed(e.error||{ message:e.message+" @"+e.lineno }));
  window.addEventListener("unhandledrejection", e=>pageFailed(e.reason));
  // (a panel that fails leaves the rest of the screen drawn)
  function pageTry(fill){ try{ fill(); }catch(e){ pageFailed(e); } }
  const $ = (id)=>document.getElementById(id);
  const messages = $("messages"), scroll = $("scroll");
  let spawned = false, charName = "", port = (window.__PORT__||0);  // no character is selected by default
  let engineName = "Fraymakers";          // which engine the live console is attached to
  let manualDisconnect = false;           // set when the user disconnects via the status menu
  let launchEngine = "fraymakers";        // engine chosen in the Launch modal
  let CFG = {}; // last config snapshot from Rust (bootRoute / onSetupSaved)

  // ── screen router ───────────────────────────────────────
  // Setup is no longer a screen — it's the wizard MODAL (openSetupModal).
  const SUBTITLES = {
    home:"Fraymakers editor", convert:"SSF2 → Fraymakers",
    console:"Test Project", trail:"Editor",
  };
  let consoleBooted = false; // the engine is launched lazily on first console visit
  function appTitle(){              // the window's own title: the open project in the editor and on the test page, the app's name anywhere else
    const on=(document.querySelector(".screen.active")||{}).id, d=typeof TRAIL!=="undefined"?TRAIL.data:null, name=d?String(d.projectFile||"").replace(/\.fraytools$/i, ""):"";
    const title=(name&&(on==="screen-trail"||on==="screen-console"))?name+" - Peptide":"Peptide"; if(appTitle.was===title) return; appTitle.was=title; document.title=title; ipcSend("@@title:"+title);
  }
  // going between screens: forward slides left, back slides right, and a card that was pressed to get there grows into
  // the screen it opened (the browser's view transitions; a plain switch where there are none, or motion is turned down)
  const SCREEN_ORDER={ home:0, convert:1, stage:1, trail:2, console:3 }, SCREEN_HERO={ el:null, at:0 };
  function screenHero(el){ SCREEN_HERO.el=el; SCREEN_HERO.at=Date.now(); }
  function screenGo(name){       // (from what the user pressed only: the switch lands a frame later, so code that reads the screen next calls showScreen)
    const cur=document.querySelector(".screen.active"), from=cur?cur.id.replace(/^screen-/, ""):null, to=$("screen-"+name);
    let hero=SCREEN_HERO.el; SCREEN_HERO.el=null; if(hero&&(!hero.isConnected||!hero.getClientRects().length||Date.now()-SCREEN_HERO.at>8000)) hero=null;
    if(!from||from===name||!to||!document.startViewTransition||!MOTION_OK()||document.hidden){ showScreen(name); return; }
    const root=document.documentElement; root.dataset.vt=(SCREEN_ORDER[name]??1)>=(SCREEN_ORDER[from]??1)?"fwd":"back";
    if(hero){ hero.style.viewTransitionName="vt-hero"; root.dataset.vtHero="1"; }
    let t; try{ t=document.startViewTransition(()=>{ if(hero) hero.style.viewTransitionName=""; showScreen(name); if(hero) to.style.viewTransitionName="vt-hero"; }); }
    catch(e){ if(hero) hero.style.viewTransitionName=""; showScreen(name); delete root.dataset.vt; delete root.dataset.vtHero; return; }
    const end=()=>{ to.style.viewTransitionName=""; delete root.dataset.vt; delete root.dataset.vtHero; }; t.finished.then(end, end);
  }
  function showScreen(name){
    document.querySelectorAll(".screen").forEach(s=>s.classList.remove("active"));
    const el=$("screen-"+name); if(el) el.classList.add("active");
    $("app-acts").style.display = (name==="trail") ? "" : "none";       // (Save and Export are the editor's, kept at the top right of the app)
    if(name==="trail") setTimeout(()=>{ dkLay(); dkTold(); }, 0);      // (its panels size themselves once the screen shows; the app's View menu lists them)
    else{ ipcSend("@@trail:panels:[]"); setTimeout(appMenuTell, 0); }
    appTitle(); if(name==="home"){ homeDraw(); homeAsk(); } if(name==="trail"){ trailEmptyDraw(); if(!TRAIL.data&&!HOME.data) homeAsk(); } if(typeof gameViewSync==="function") setTimeout(gameViewSync, 0);
    // header chrome: the live pill + gear only make sense on certain screens
    $("pill").style.display = (name==="console") ? "" : "none";
    $("filepill").style.display = (name==="console") ? "" : "none";
    $("gear").style.display = (name==="home") ? "" : "none";
    $("injections-btn").style.display = (name==="home") ? "" : "none";
    // The connection modal belongs to the console screen; navigating elsewhere
    // dismisses it (the engine keeps running in the background regardless).
    if(name!=="console" && typeof hideModal==="function"){ hideModal(); }
    if(name==="console" && typeof refreshUi==="function"){ refreshUi(); } // reflect connection state
    // Pre-fill path fields from the configured setup so every screen reflects the
    // same source of truth (Rust still falls back to the configured output dir if
    // these are left blank). Only fill an empty field so we never clobber the
    // user's own edit.
    if(name==="convert" && !$("c-output").value){ $("c-output").value = CFG.outputDir || ""; }
    if(name==="convert" && !$("c-misc").value){ $("c-misc").value = CFG.miscSsf || ""; }
    if(name==="stage"){ if(typeof stageStartLoop==="function") stageStartLoop(); if(typeof STAGE!=="undefined" && !STAGE.loaded) stageStatus(""); }
    else if(name!=="stage" && typeof stageStopLoop==="function"){ stageStopLoop(); }
    if(name==="trail"){ if(TRAIL.data) trailDraw(); else trailStatus(""); if(TRAIL.liveOn&&TRAIL.livePaused){ TRAIL.livePaused=false; trailLiveGo(); } }
    // leaving the editor ends Live's games; Live left on starts again once the editor is back
    else { try { if(TRAIL.liveOn&&!TRAIL.livePaused){ TRAIL.livePaused=true; TRAIL.liveState="loading"; if(typeof liveLoadShow==="function") liveLoadShow(false); liveLetGo(); ipcSend("@@trail:live-stop"); } } catch(e){} ipcSend("@@trail:left"); }
  }
  // what is kept between runs (the panels' places, the zooms, the projects opened lately): the app keeps it in a file,
  // since a page shown from its own text has no storage; a browser showing the page keeps it itself
  function prefGet(k){ const p=window.__PREFS__||{}; if(typeof p[k]==="string") return p[k]; try{ return localStorage["getItem"](k); }catch(x){ return null; } }
  function prefSet(k, v){ (window.__PREFS__=window.__PREFS__||{})[k]=String(v); try{ localStorage["setItem"](k, String(v)); }catch(x){} if(window.ipc&&window.ipc.postMessage) window.ipc.postMessage("@@prefs:"+JSON.stringify({ k:k, v:String(v) })); }
  function ipcSend(m){
    if(window.__PANE__&&String(m).indexOf("@@peer:")!==0){ if(!window.__peerQuiet) ipcSend("@@peer:"+JSON.stringify({ to:"main", msg:{ ipc:String(m) } })); return; }
    if(window.ipc && window.ipc.postMessage) window.ipc.postMessage(m);
  }

  // ── RIGHT-CLICK MENUS ────────────────────────────────────────────────────
  // one menu for the whole app: a right click asks what is under it (`ctxFor`) and shows that thing's own
  // actions, every one of them something a button or a key already does. text being typed keeps the
  // system's own menu (cut, copy, paste).
  function ctxClose(){ ctxSubClose(); const m=document.getElementById("ctx"); if(m){ ctxClose.from=m.dataset.from||""; ctxClose.at=Date.now(); m.remove(); } }
  // the icons a menu gives its common actions, so they can be found at a glance
  const MENU_IC={ list:"M9 6h11M9 12h11M9 18h11M4.5 6h.01M4.5 12h.01M4.5 18h.01", props:"M4 7h9M17 7h3M4 17h3M11 17h9M15 5v4M9 15v4", code:"M8 7l-5 5 5 5M16 7l5 5-5 5", palette:"M12 3a9 9 0 1 0 0 18c1 0 1.5-.8 1.5-1.6 0-1.2-1-1.5-1-2.6 0-.9.7-1.4 1.6-1.4H17a4 4 0 0 0 4-4c0-4.6-4-8.4-9-8.4zM7.5 11.5h.01M10 7.5h.01M15 7.5h.01", console:"M4 6l5 6-5 6M12 18h8", undo:"M9 14L4 9l5-5M4 9h11a5 5 0 0 1 0 10h-3", redo:"M15 14l5-5-5-5M20 9H9a5 5 0 0 0 0 10h3", save:"M12 4v11M7 10l5 5 5-5M5 20h14",
    export:"M12 15V4M7 9l5-5 5 5M5 14v5h14v-5", open:"M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z", reload:"M20 11a8 8 0 1 0-2.3 5.7M20 4v7h-7",
    publish:"M4 12l16-8-6 16-2-6z", project:"M4 6h16M4 12h16M4 18h10", github:"M20 12a8 8 0 0 1-14 5.3M4 12a8 8 0 0 1 14-5.3M18 3v4h-4M6 21v-4h4", settings:"M12 15a3 3 0 1 0 0-6 3 3 0 0 0 0 6zM12 3v3M12 18v3M3 12h3M18 12h3M5.6 5.6l2.1 2.1M16.3 16.3l2.1 2.1M5.6 18.4l2.1-2.1M16.3 7.7l2.1-2.1",
    grid:"M4 4h16v16H4zM4 9.33h16M4 14.67h16M9.33 4v16M14.67 4v16", onion:"M15 12a6 6 0 1 1-12 0 6 6 0 0 1 12 0zM21 12a6 6 0 1 1-12 0 6 6 0 0 1 12 0z", tiles:"M3 4h7v7H3zM14 4h7v7h-7zM3 13h7v7H3zM14 13h7v7h-7z",
    inject:"M14 4l6 6M17 7l-9 9-4 1 1-4 9-9" };
  // an item with `sub` opens a menu of its own beside it (one level deep): pointed at, clicked, or with → or Enter
  function ctxBuild(items, root){
    const m=document.createElement("div"); m.className="ctx";
    items.forEach(it=>{
      if(!it) return;
      if(it.sep){ if(m.lastChild&&m.lastChild.tagName!=="HR"&&m.children.length) m.appendChild(document.createElement("hr")); return; }
      if(it.title){ const t=document.createElement("div"); t.className="ttl"; t.textContent=it.title; m.appendChild(t); return; }
      const sub=it.sub?it.sub.filter(Boolean):null;
      const b=document.createElement("button"); if(it.off||(sub&&!sub.some(x=>x.label&&!x.off))) b.disabled=true; if(it.danger) b.className="danger";
      if(it.on!==undefined){ const k=document.createElement("span"); k.className="tick"; k.textContent=it.on?"✓":""; b.appendChild(k); }
      if(it.ic&&MENU_IC[it.ic]){ b.insertAdjacentHTML("beforeend", '<svg class="mi" viewBox="0 0 24 24" aria-hidden="true"><path d="'+MENU_IC[it.ic]+'"/></svg>'); }
      b.appendChild(document.createTextNode(it.label));
      if(it.hint){ const h=document.createElement("span"); h.className="hint"; h.textContent=it.hint; b.appendChild(h); }
      if(sub){ b.classList.add("has-sub"); b._sub=sub; const r=document.createElement("span"); r.className="arr"; r.setAttribute("aria-hidden", "true"); r.textContent="›"; b.appendChild(r);
        b.onclick=()=>ctxSubOpen(b, true); b.addEventListener("mouseenter", ()=>{ ctxHi(b); ctxSubOpen(b, false); }); }
      else { b.onclick=()=>{ ctxClose(); if(it.act) it.act(); }; b.addEventListener("mouseenter", ()=>{ ctxHi(b); if(root) ctxSubClose(); }); }
      m.appendChild(b);
    });
    while(m.lastChild&&m.lastChild.tagName==="HR") m.removeChild(m.lastChild);
    return m;
  }
  function ctxOpen(e, items){
    ctxClose(); const m=ctxBuild(items, true); m.id="ctx";
    if(!m.children.length) return;
    document.body.appendChild(m);
    const r={ width:m.offsetWidth, height:m.offsetHeight };      // (its laid-out size: the opening spring scales what the box reads)
    const x=Math.max(6, Math.min(e.clientX, window.innerWidth-r.width-6)), y=Math.max(6, Math.min(e.clientY, window.innerHeight-r.height-6));
    m.style.left=x+"px"; m.style.top=y+"px"; m.style.transformOrigin=(e.clientX-x)+"px "+(e.clientY-y)+"px";      // (it opens out of where it was asked for)
  }
  // the submenu sits beside its item, on the right where it fits and on the left where it does not
  function ctxSubOpen(b, kb){
    const was=document.getElementById("ctx-sub");
    if(!(was&&was._from===b)){
      ctxSubClose(); const s=ctxBuild(b._sub, false); s.id="ctx-sub"; s._from=b; if(!s.children.length) return; document.body.appendChild(s); b.classList.add("open");
      const br=b.getBoundingClientRect(), pr=b.closest(".ctx").getBoundingClientRect(), w=s.offsetWidth, h=s.offsetHeight, right=pr.right-3+w<=window.innerWidth-6;
      const x=right?pr.right-3:Math.max(6, pr.left+3-w), y=Math.max(6, Math.min(br.top-6, window.innerHeight-h-6));
      s.style.left=x+"px"; s.style.top=y+"px"; s.style.transformOrigin=(right?"left ":"right ")+(br.top-y+br.height/2)+"px";
    }
    if(kb){ CTXK.sub=true; const f=document.querySelector("#ctx-sub button:not([disabled])"); if(f) ctxHi(f, true); }
  }
  function ctxSubClose(){ const s=document.getElementById("ctx-sub"); if(s){ if(s._from) s._from.classList.remove("open"); s.remove(); } if(CTXK) CTXK.sub=false; }
  window.addEventListener("pointerdown", e=>{ if(!e.target.closest||!e.target.closest("#ctx, #ctx-sub")) ctxClose(); }, true);
  // (the keys: arrows move, Home and End jump, Enter or Space picks, letters jump to an item, Esc or Tab leave)
  var CTXK = { typed:"", at:0, sub:false };      // (var: closing a menu reads it, and a menu can close before this line has run)
  function ctxHi(b, kb){ const m=b?b.closest(".ctx"):document.getElementById("ctx"); if(!m) return; m.classList.toggle("kb", !!kb); m.querySelectorAll("button.hi").forEach(x=>x.classList.remove("hi")); if(b){ b.classList.add("hi"); if(kb) b.scrollIntoView({ block:"nearest" }); } }
  window.addEventListener("keydown", e=>{
    const root=document.getElementById("ctx"); if(!root) return; const sub=document.getElementById("ctx-sub"), m=CTXK.sub&&sub?sub:root;
    const k=e.key, bs=Array.from(m.querySelectorAll("button:not([disabled])")), at=bs.indexOf(m.querySelector("button.hi")), hi=at>=0?bs[at]:null;
    e.stopPropagation();
    if(m===sub&&(k==="ArrowLeft"||k==="Escape")){ e.preventDefault(); const from=sub._from; ctxSubClose(); if(from) ctxHi(from, true); }
    else if(k==="ArrowRight"||((k==="Enter"||k===" ")&&hi&&hi._sub)){ e.preventDefault(); if(hi&&hi._sub) ctxSubOpen(hi, true); }
    else if(k==="ArrowLeft"){ e.preventDefault(); }
    else if(k==="Escape"||k==="Tab"){ e.preventDefault(); ctxClose(); }
    else if(k==="ArrowDown"||k==="ArrowUp"){ e.preventDefault(); if(m===root) ctxSubClose(); if(bs.length) ctxHi(bs[at<0?(k==="ArrowDown"?0:bs.length-1):(at+(k==="ArrowDown"?1:bs.length-1))%bs.length], true); }
    else if(k==="Home"||k==="End"){ e.preventDefault(); if(bs.length) ctxHi(bs[k==="Home"?0:bs.length-1], true); }
    else if(k==="Enter"||(k===" "&&!(CTXK.typed&&Date.now()-CTXK.at<700))){ e.preventDefault(); if(at>=0) bs[at].click(); }
    else if(k.length===1&&!e.metaKey&&!e.ctrlKey&&!e.altKey){ e.preventDefault(); const now=Date.now(); CTXK.typed=(now-CTXK.at<700?CTXK.typed:"")+k.toLowerCase(); CTXK.at=now;
      const nm=b=>Array.from(b.childNodes).filter(n=>n.nodeType===3).map(n=>n.textContent).join("").trim().toLowerCase(), hit=bs.find(b=>nm(b).indexOf(CTXK.typed)===0); if(hit) ctxHi(hit, true); }
    else if(k!=="Shift"&&k!=="Meta"&&k!=="Control"&&k!=="Alt") ctxClose();
  }, true);
  window.addEventListener("mousemove", e=>{ const m=e.target.closest&&e.target.closest("#ctx, #ctx-sub"); if(m&&m.classList.contains("kb")){ if(m.id==="ctx") CTXK.sub=false; ctxHi(e.target.closest("button:not([disabled])")); } }, { passive:true });
  window.addEventListener("blur", ctxClose); window.addEventListener("resize", ctxClose); window.addEventListener("wheel", ctxClose, { passive:true });
  window.addEventListener("contextmenu", e=>{
    const t=e.target; if(!t||!t.closest) return;
    if(t.closest("input, textarea, select, [contenteditable]")) return;       // (typing: the system's own menu)
    e.preventDefault(); const items=ctxFor(t, e); if(items&&items.length) ctxOpen(e, items);
  });
  function ctxCopy(text){
    const done=()=>{ const s=document.querySelector(".screen.active .tv-status"); if(s) s.textContent="copied"; };
    if(navigator.clipboard&&navigator.clipboard.writeText){ navigator.clipboard.writeText(String(text)).then(done, ()=>ctxCopyOld(text)); } else ctxCopyOld(text);
  }
  function ctxCopyOld(text){ const a=document.createElement("textarea"); a.value=String(text); a.style.position="fixed"; a.style.opacity="0"; document.body.appendChild(a); a.select(); try{ document.execCommand("copy"); }catch(x){} a.remove(); }
  // where to go from anywhere
  function ctxPlaces(){
    const here=(document.querySelector(".screen.active")||{}).id||"", go=(name, label, act)=>({ label:label, on:here==="screen-"+name, act:act||(()=>screenGo(name)) });
    return [{ title:"Peptide" }, go("home","Home"), go("trail","Editor"), go("convert","Convert SSF2 → FM"), { sep:1 },
      { label:"Injections…", act:()=>openInjectionsModal() }, { label:"Settings…", act:()=>openSetupModal() }, { label:"About Peptide", act:()=>aboutShow(true) }];
  }
  function ctxFor(t, e){
    const screen=t.closest(".screen"), id=screen?screen.id:"";
    // a dialog on top answers first
    const card=t.closest(".inj-card");
    if(card){ const on=card.classList.contains("on"), inj=card.dataset.inj; return [{ title:inj },
      { label:on?"Turn Off":"Turn On", off:!card.dataset.installed, hint:card.dataset.installed?"":"not installed", act:()=>{ toggleInjection(inj, !on); drawInjections(); } },
      { label:card.classList.contains("open")?"Collapse":"Expand", act:()=>{ injOpen=card.classList.contains("open")?"":inj; drawInjections(); } }, { sep:1 }, { label:"Copy ID", act:()=>ctxCopy(inj) }]; }
    if(t.closest("#injections-modal")) return [{ label:"Close", act:()=>closeInjectionsModal() }];
    if(t.closest("#about-modal")) return [{ label:"Close", act:()=>aboutShow(false) }];
    if(t.closest("#launch-modal")) return [{ label:"Start", act:()=>launchChosen() }, { label:"Close", act:()=>closeLaunchModal() }];
    if(t.closest("#setup-modal")) return [{ label:"Close", act:()=>closeSetupModal() }];
    if(t.closest(".overlay.show")) return [];
    if(id==="screen-trail") return ctxEditor(t, e);
    if(id==="screen-console"){
      const msg=t.closest(".msg"), all=()=>Array.prototype.map.call(document.querySelectorAll("#messages .msg"), m=>m.textContent).join("\n");
      const items=[]; if(msg){ items.push({ label:"Copy Message", act:()=>ctxCopy(msg.textContent) });
        if(msg.classList.contains("you")) items.push({ label:"Resend", act:()=>send(msg.textContent) }, { label:"Edit Again", act:()=>{ const i=$("input"); i.value=msg.textContent; i.focus(); } }); }
      items.push({ label:"Copy All", act:()=>ctxCopy(all()) }, { sep:1 }, { label:"Run Script…", off:!connected, act:()=>batchPick() }, { label:"Start Match…", act:()=>openLaunchModal() },
        { label:engineName==="SSF2"&&!connected?"Boot SSF2…":"Reconnect", act:()=>startReconnect() }, { label:"Show Overlay", off:!connected, act:()=>ipcSend("@@overlay:show") }, { label:"Disconnect", danger:true, off:!connected, act:()=>connMenuDisconnect() }, { sep:1 });
      return items.concat(ctxPlaces());
    }
    if(id==="screen-stage"){
      return [{ label:"Open Stage…", act:()=>ipcSend("@@stage:open") }, { sep:1 }, { label:"Add Camera Target", act:()=>stageAddTarget() }, { label:"Clear Camera Targets", act:()=>stageClearTargets() }, { sep:1 },
        { label:"SSF2 Camera", on:$("stage-eng-ssf2").classList.contains("on"), act:()=>stageSetEngine("ssf2") },
        { label:"Fraymakers Camera", on:$("stage-eng-fm").classList.contains("on"), act:()=>stageSetEngine("fraymakers") }, { sep:1 }].concat(ctxPlaces());
    }
    const hc=t.closest(".home-card");
    if(hc){ const path=hc.dataset.path, name=(hc.querySelector(".nm")||{}).textContent||path.split(/[\\/]/).pop(); return [{ title:name }, { label:"Open", act:()=>hc.click() }, { label:"Project Settings…", act:()=>psetOpen(path, name) }, { sep:1 }, { label:"Copy Path", act:()=>ctxCopy(path) }]; }
    if(id==="screen-home"){ const big=t.closest(".bigbtn"); return (big?[{ label:"Open", act:()=>big.click() }, { sep:1 }]:[]).concat(ctxPlaces()); }
    // the form screens: the field under the pointer, then the screen's own action
    const field=t.closest(".field"), items=[];
    if(field){ const box=field.querySelector("input"), browse=field.querySelector(".btn-sm");
      if(browse) items.push({ label:"Browse…", act:()=>browse.click() });
      if(box) items.push({ label:"Copy", off:!box.value, act:()=>ctxCopy(box.value) }, { label:"Clear", off:!box.value, act:()=>{ box.value=""; box.dispatchEvent(new Event("input", { bubbles:true })); } }, { sep:1 }); }
    if(id==="screen-convert") items.push({ label:"Convert", act:()=>runConvert() }, { sep:1 });
    return items.concat(ctxPlaces());
  }
  // the editor's menus: an animation in the library, a layer, a keyframe, a trail, the stage, a setting, the bar
  function ctxEditor(t, e){
    const set=t.closest("#trail-look .lk-row[data-k]"); if(set&&trkAllCan()&&!/^(INPUT|TEXTAREA)$/.test(t.tagName)){ const k=set.dataset.k; return [{ title:set.querySelector(".k").textContent }, { label:"Apply to All Moves", act:()=>trkShare(k) }, { label:"Reset", off:!set.classList.contains("own"), act:()=>trkSet(k, null) }]; }
    const tile=t.closest(".lk-tile"); if(tile&&trkLook(tile.dataset.mode)) return [{ title:tile.dataset.mode }, { label:"Use", act:()=>trkWear(tile.dataset.mode) }, lwCan()&&lwPlain(trkRow(tile.dataset.mode))?{ label:"Edit…", act:()=>lwOpen(tile.dataset.mode) }:null, { label:"Delete", off:trkMode("{}")===tile.dataset.mode&&!trkAllCan(), act:()=>trkLookDrop(tile.dataset.mode) }];
    const d=TRAIL.data, now=d?trailNow():null, move=now&&now.move, file=[{ label:"Save", hint:(Object.keys(TRAIL.edits).length+Object.keys(ED.ops).length)||"", act:()=>trailSaveAll(false) },
      { label:"Export", act:()=>trailSaveAll(true) }, { label:"Quick Export", act:()=>trailSaveAll("quick") }, { label:"Publish", act:()=>appGuard(()=>runPack(d.path)) },
      { label:"Project Settings…", act:()=>projOpen() }, { label:"Reload", act:()=>appGuard(trailReload) }, { label:"Open Project…", act:()=>openAsk() }];
    if(!d) return [{ label:"Open Project…", act:()=>openAsk() }, { sep:1 }].concat(ctxPlaces());
    const K=APP_MAC?"⌘":"Ctrl+", KS=APP_MAC?"⇧⌘":"Ctrl+Shift+", KA=APP_MAC?"⌥":"Alt+";
    const redraw=fn=>()=>{ fn(); trailVars(); trailLanes(); histMark(); };
    // what is done to what is picked on the stage. asked for on a name in the timeline, it is for all of that layer or trail, with the others picked by name
    const placedItems=(run, off)=>[["Align to Stage", ()=>edAlign()], ["Align Each to Stage", ()=>edAlign(true)], ["Center on Origin", ()=>edCenterOrigin()], ["Flip Horizontally", ()=>edFlip()]].map(q=>({ label:q[0], off:!!off, act:run(q[1]) }));
    const withPicked=ids=>{ const was=edLaysPicked(trailNow()); return ED.lays&&ids.every(q=>was.includes(q))?was:ids; }, fixed=ids=>!move.layers.some(l=>withPicked(ids).includes(l.id)&&!l.locked&&!l.hidden&&edPlaced(l));
    const wholly=(ids, sel)=>fn=>()=>{ const at=trailNow(); edPickLays(at, withPicked(ids), sel); const p=edKeysOr(at), k=p.length===1&&p[0].key; if(k&&(TRAIL.frame<=k.start||TRAIL.frame>k.start+k.length)) trailSeek(k.start+1); fn(); };      // (one keyframe alone is done where the playhead is)
    const layerItems=(l, inner)=>{
      const trails=edTrails(now), mine=l.type==="COLLISION_BOX"&&l.kind?trails.find(x=>{ const k=trailBoxKey(l.kind); return k===x.live.front||k===x.live.back; }):null, custom=l.type==="COLLISION_BOX"&&l.kind&&l.kind.indexOf("CUSTOM")===0&&!trailKitWhyNot()&&!trailBoxesTaken(move.entity)[trailBoxKey(l.kind)];
      return [inner?null:{ title:l.name||l.type }, inner?null:{ label:"Properties", act:()=>edSelect({ kind:"layer", id:l.id }) },
        inner?null:mine?{ label:"Trail Settings", act:()=>edSelect({ kind:"trail", entry:mine.i }) }:(custom?{ label:"Make Trail Layer", act:()=>{ trailAdd(trailBoxKey(l.kind)); ED.open[TRAIL.entry]=true; ED.sel={ kind:"trail", entry:TRAIL.entry }; trailVars(); trailLanes(); histMark(); } }:null), { sep:1 },
        { label:"Hidden", on:!!l.hidden, act:()=>edSet("layers", l.id, { hidden:!l.hidden }) }, { label:"Locked", on:!!l.locked, act:()=>edSet("layers", l.id, { locked:!l.locked }) },
        l.type==="IMAGE"&&edCan("masks")?{ label:"Mask", on:edMaskOf(l)==="mask", act:()=>edMaskRole(l.id, edMaskOf(l)==="mask"?"":"mask") }:null,
        l.type==="IMAGE"&&edCan("masks")?{ label:"Masked", on:!!edMaskOf(l)&&edMaskOf(l)!=="mask", off:!edMaskUnder(move, l), act:()=>edMaskRole(l.id, edMaskOf(l)&&edMaskOf(l)!=="mask"?"":"masked") }:null, { sep:1 }].concat(!inner&&edPlaced(l)&&l.type!=="COLLISION_BODY"?placedItems(wholly([l.id], { kind:"layer", id:l.id }), fixed([l.id])).concat([{ sep:1 }]):[], [
        { label:"Rename", act:()=>{ edSelect({ kind:"layer", id:l.id }); const i=document.querySelector("#trail-vars input"); if(i){ i.focus(); i.select(); } } }, { label:"Select All Keyframes", act:()=>{ ED.keys={}; (l.keyframes||[]).forEach(k=>{ ED.keys[k.id]=1; }); ED.sel={ kind:"layer", id:l.id }; trailVars(); trailLanes(); trailStage(); } }, { label:"Duplicate Layer", act:()=>edLayerDuplicate(l.id) }, { label:"Copy Name", act:()=>ctxCopy(l.name||"") }, { sep:1 },
        { label:"New Layer…", act:()=>setTimeout(()=>edLayerMenu(e), 0) }, { label:"Delete Layer", danger:true, act:()=>edLayerDeleteAsk(l.id) }]);
    };
    const boxy=l=>l.type==="COLLISION_BOX"||l.type==="POINT"||l.type==="LINE_SEGMENT";
    // a frame of a layer: what goes in on that frame, and the keyframe it falls in (with others picked, what is done to them all)
    const frameItems=(l, f, part)=>{
      const k=edKeyAt(l, f), lock=!!l.locked, at=k&&k.start===f, many=k&&ED.keys&&ED.keys[k.id]&&Object.keys(ED.keys).length>1, one=part!=="key"&&edPart(now), clip=!!(ED.clip&&ED.clip.length), i=k?l.keyframes.indexOf(k):-1;
      const pick=fn=>()=>{ if(k&&!(ED.keys&&ED.keys[k.id])){ ED.keys={}; ED.keys[k.id]=1; } fn(); };
      const on=fn=>redraw(()=>{ if(!(ED.keys&&ED.keys[k.id])) ED.keys={}; ED.sel={ kind:"layer", id:l.id }; fn(); });      // (for this one, or for the group it is in)
      const sym=k&&k.symbol, plain=l.type==="FRAME_SCRIPT"||l.type==="LABEL";
      const timing=[{ label:"Insert Frame", hint:"F5", off:lock||!k, act:redraw(()=>edSet("keyframes", k.id, { length:k.length+1 })) }, 
        { label:"Move Earlier", hint:KA+"←", off:lock||i<1, act:redraw(pick(()=>edKeyMove(-1))) }, { label:"Move Later", hint:KA+"→", off:lock||i<0||i>=l.keyframes.length-1, act:redraw(pick(()=>edKeyMove(1))) }];
      const drawn=[boxy(l)?(sym?{ label:l.type==="POINT"?"Remove Point":l.type==="LINE_SEGMENT"?"Remove Line":"Remove Box", off:lock, act:redraw(()=>edBoxRemove(l.id, k.id)) }:{ label:l.type==="POINT"?"Add Point":l.type==="LINE_SEGMENT"?"Add Line":"Add Box", off:lock||!k, act:redraw(()=>edBoxAdd(l.id, k.id)) }):null,
        sym&&edPlaced(l)&&l.type!=="COLLISION_BODY"?{ label:"Align to Stage", off:lock, act:on(()=>edAlign()) }:null, sym&&many&&edGroup(now).length?{ label:"Align Each to Stage", off:lock, act:on(()=>edAlign(true)) }:null,
        sym&&edPlaced(l)&&l.type!=="COLLISION_BODY"?{ label:"Center on Origin", off:lock, act:on(()=>edCenterOrigin()) }:null, sym&&edPlaced(l)?{ label:"Flip Horizontally", off:lock, act:on(()=>edFlip()) }:null,
        sym&&typeof sym.x==="number"?{ label:"Copy Position", hint:Math.round(sym.x)+", "+Math.round(sym.y), act:()=>ctxCopy(Math.round(sym.x*100)/100+", "+Math.round(sym.y*100)/100) }:null];
      if(part==="drawn") return drawn;
      const key=[
        { label:"Add Keyframe", hint:"F6", off:lock||at, act:redraw(()=>edKeyInsert(l.id, f, false)) }, { label:"Add Blank Keyframe", hint:"F7", off:lock||at, act:redraw(()=>edKeyInsert(l.id, f, true)) },
        // (one frame goes and its keyframe stays, so a keyframe of one frame keeps it)
        { label:"Delete Frame", hint:"⇧F5", off:lock||!k||k.length<2, act:redraw(()=>{ ED.keys={}; edSet("keyframes", k.id, { length:k.length-1 }); }) },
        one?{ label:"Clear Frame", off:lock||edEmpty(k), act:redraw(()=>edFrameClear(l.id, f)) }
          :{ label:many?"Clear Keyframes":"Clear Keyframe", off:!k||!(many?edKeysOr(now):[{ layer:l, key:k }]).some(x=>!x.layer.locked&&!edEmpty(x.key)), act:redraw(()=>edKeysClear(many?edKeysOr(now):[{ layer:l, key:k }])) }, { sep:1 },
        { label:"Cut", hint:K+"X", off:lock||!k, act:redraw(pick(edKeyCut)) }, { label:"Copy", hint:K+"C", off:!k, act:redraw(pick(edKeyCopy)) },
        { label:"Paste", hint:K+"V", off:lock||!clip, act:redraw(()=>{ ED.sel={ kind:"layer", id:l.id }; edKeyPaste(); }) },
        { label:"Paste Over", hint:KS+"V", off:lock||!clip, act:redraw(()=>{ ED.sel={ kind:"layer", id:l.id }; edKeyPaste(true); }) }, { sep:1 }].concat(part==="key"?timing:[{ label:"Frames", sub:timing }], [
        !plain?{ label:"Tween", on:!!(k&&k.tweened), off:lock||!sym, act:()=>edTweenSet(k.id, k.tweened?"":(k.tweenType||"LINEAR")) }:null,
        l.type==="FRAME_SCRIPT"?{ sep:1 }:null, l.type==="FRAME_SCRIPT"?{ label:"Edit Script", off:!k, act:()=>edOpenFrame(l.id, k.id) }:null]);
      if(part==="key") return key;
      return [{ title:"Frame "+(f+1) }].concat(key, [{ sep:1 }], drawn);
    };
    const trailItems=(i, whole)=>{ const own=edTrailLays(now, i).map(l=>l.id), e2=d.entries[i], text=TRAIL.edits["entry:"+i]!==undefined?TRAIL.edits["entry:"+i]:e2.text;
      return [{ title:String(trkModeOf(text)||"trail").replace(/_/g," ").toLowerCase() }, { label:"Trail Settings", act:()=>edSelect({ kind:"trail", entry:i }) },
        { label:"Edit as Code", act:()=>{ edSelect({ kind:"trail", entry:i }); TRAIL.code="entry"; if(!TRAIL.codeOn) trailToggleCode(); else trailCodeFill(); } }, { sep:1 },
        { label:"Show Boxes", on:!!ED.open[i], act:()=>{ ED.open[i]=!ED.open[i]; trailLanes(); } },
        { label:"Show Trail", on:!!TRAIL.run, act:()=>trailEye("trail") }, { sep:1 }].concat(own.length?placedItems(whole?wholly(own, { kind:"trail", entry:i, boxes:true }):fn=>fn, whole?fixed(own):!edTargets(trailNow()).length).concat([{ sep:1 }]):[], [
        { label:"Add Back Box", off:!trailBehindFree(i), act:()=>trailBehindAdd(i) }, { label:"Copy Entry", act:()=>ctxCopy(text) }, { sep:1 },
        { label:"Delete Trail Layer", danger:true, act:()=>trailLayerRemove(i) }]); };
    const dkBar=t.closest(".dk-bar");
    if(dkBar){ const tab=t.closest(".dk-tab"), id=tab?tab.dataset.tab:dkBar.parentNode.dataset.pane, out=!!dkState().float[id], at=dkZoneOf(id), to=(z, label)=>({ label:label, on:!out&&at===z, act:()=>dkGo(id, z) });
      return [{ title:DK.panes[id] }, { label:out?"Dock":"Pop Out", act:()=>dkGo(id) }, { label:"Open in New Window", off:!!(dkState().float[id]||{}).os||dkFrontOf(id)!==id||!dkCanOwn(id), act:()=>dkGo(id, null, true) }, { sep:1 },
        to("left", "Dock Left"), to("right", "Dock Right"), to("bottom", "Dock Bottom"), { sep:1 }, { label:"Close Panel", act:()=>dkShut(id) }, { sep:1 }].concat(dkPanelItems()); }
    if(t.closest(".tv-bar")&&!t.closest("button")) return dkPanelItems();
    const lane=t.closest(".tv-lane");
    if(lane&&lane.dataset.trail!==undefined){ const i=+lane.dataset.trail; if(t.closest(".hd")||!move) return trailItems(i, true);
      // (on its frames, for its boxes there, or for what is picked when they are part of it)
      const f=Math.min(laneFrameAt(e.clientX, e.clientY)||0, Math.max(0, (TRAIL.most||1)-1)); if(TRAIL.playing) trailPlay();
      const ks=edTrailKeys(now, i, f); if(!ks.length||!ks.every(x=>ED.keys&&ED.keys[x.key.id])) edSelect({ kind:"trail", entry:i, boxes:true }); trailSeek(f+1); trailLanes(); return trailItems(i); }
    const clipEl=t.closest(".snd-clip"), c=clipEl&&ED.clips?ED.clips[+clipEl.dataset.clip]:null;
    if(c&&move) return [{ title:c.id }, { label:"Edit Script", act:()=>edOpenFrame(c.layer.id, c.key.id) }, { label:"Copy Name", act:()=>ctxCopy(c.id) }, { sep:1 },
      { label:"Delete Sound", danger:true, off:c.fixed, act:()=>{ ED.sndSel=null; edSoundRemove(c.layer.id, c.key.id, c.id); } }];
    if(lane&&lane.dataset.layer&&move){ const l=edLayer(move, lane.dataset.layer); if(l){
      if(t.closest(".hd")) return layerItems(l);
      // (a right press on a frame goes there and picks it, as a left press does, so what the menu does is done there. on what
      // is picked already it keeps that)
      const f=Math.min(laneFrameAt(e.clientX, e.clientY)||0, Math.max(0, (TRAIL.most||1)-1)), k=edKeyAt(l, f);
      if(TRAIL.playing) trailPlay();
      const was=edPart(now); ED.sel={ kind:"layer", id:l.id }; if(!k) ED.keys={}; else if(was||!(ED.keys&&ED.keys[k.id])){ ED.lays=null; ED.keys={}; ED.keys[k.id]=1; ED.part={ key:k.id, f:f-k.start }; }
      trailSeek(f+1); trailVars(); trailLanes();
      return frameItems(l, f); } }
    if(t.closest("#trail-lanes")&&move&&!TRAIL.over) return [{ label:"New Layer…", act:()=>setTimeout(()=>edLayerMenu(e), 0) }, trailKitWhyNot()?null:{ label:"New Trail Layer", act:()=>trailLayerAdd() }, { sep:1 }, { label:TRAIL.playing?"Pause":"Play", act:()=>trailPlay() }];
    if(t.id==="trail-stage"&&move){
      if(Object.keys(ED.keys||{}).length>1&&edGroupHit(e)) return [{ title:edGroup(now).length+" Keyframes" }].concat(placedItems(fn=>fn), [{ sep:1 },
        { label:"Cut", hint:K+"X", act:redraw(edKeyCut) }, { label:"Copy", hint:K+"C", act:()=>edKeyCopy() }, { label:"Clear Keyframes", act:redraw(()=>edKeysClear(edKeysOr(now))) }, { sep:1 }, { label:"Play", act:()=>trailPlay() }]);
      const hit=edStageHit(e), items=[], f0=Math.min(TRAIL.frame, move.total||1)-1, l=hit&&hit.layer;
      if(l){ const lk=l.type==="COLLISION_BOX"&&l.kind?edTrails(now).find(x=>{ const k=trailBoxKey(l.kind); return k===x.live.front||k===x.live.back; }):null;
        items.push({ title:l.name||l.type }, { label:"Properties", act:()=>edSelect({ kind:"layer", id:l.id }) }, lk?{ label:"Trail Settings", act:()=>edSelect({ kind:"trail", entry:lk.i }) }:null);
        items.push.apply(items, frameItems(l, f0, "drawn"));
        items.push({ sep:1 }, { label:"Keyframe", sub:frameItems(l, f0, "key") }, { label:"Layer", sub:layerItems(l, true) }, { sep:1 }); }
      else if(now.entry) items.push({ label:"Trail Settings", act:()=>edSelect({ kind:"trail", entry:TRAIL.entry }) }, { sep:1 });
      items.push({ label:"Play in Game", act:()=>{ if(gameNeeded(TRAIL.liveGame)) trailLive(false, false); } }, { label:TRAIL.playing?"Pause":"Play", act:()=>trailPlay() }, { sep:1 });
      items.push({ label:"View", sub:[{ label:"Grid", on:TRAIL.grid, act:()=>trailToggleGrid() }, { label:"Every Frame", on:TRAIL.tiles, act:()=>trailToggleTiles() },
          stageOpen()?{ sep:1 }:null, stageOpen()?{ label:"Rounded Camera Bounds", on:!!TRAIL.roundCam, act:()=>trailToggleRoundCam() }:null, stageOpen()?{ label:"Game Camera Limits", on:!!TRAIL.camLock, act:()=>trailToggleCamLock() }:null, stageOpen()?{ label:"Continue Backdrop", on:!!TRAIL.bgRun, act:()=>trailToggleBgRun() }:null] },
        { label:"Sound", sub:[{ label:"Sounds", on:!TRAIL.mute, act:()=>{ TRAIL.mute=!TRAIL.mute; } }, { label:"Conditional Sounds", on:!!TRAIL.sndAll, off:!!TRAIL.mute, act:()=>{ TRAIL.sndAll=!TRAIL.sndAll; trailLanes(); if(TRAIL.playing) sndReady(); } }] },
        hit?{ label:"Copy Stage Point", hint:Math.round(hit.at[0])+", "+Math.round(hit.at[1]), act:()=>ctxCopy(Math.round(hit.at[0]*100)/100+", "+Math.round(hit.at[1]*100)/100) }:null);
      return items;
    }
    const prow=t.closest(".pal-row"), ppair=t.closest(".pal-pair");
    if(prow){ const id=prow.dataset.map, p=(d.palettes||[]).find(x=>x.path===PAL.path), now2=p&&palNow(p), i=now2?now2.maps.findIndex(m=>m.id===id):-1; if(i>=0) return [{ title:now2.maps[i].name||"costume" }, { label:"Edit", off:palSettings(now2)&&!now2.maps[i].adjust, act:()=>palEdit(id) }, { label:"Duplicate", act:()=>palMapAdd(id) },
      { label:"Move Up", off:i<1, act:()=>palMove("map", id, -1) }, { label:"Move Down", off:i>=now2.maps.length-1, act:()=>palMove("map", id, 1) }, { sep:1 }, { label:"Delete", danger:true, off:palMapKept(now2, id), act:()=>palMapDelete(id) }]; }
    if(ppair){ const id=ppair.dataset.color, p=(d.palettes||[]).find(x=>x.path===PAL.path), now2=p&&palNow(p), i=now2?now2.colors.findIndex(c=>c[0]===id):-1; if(i>=0) return [{ title:now2.colors[i][2]||"Color" },
      { label:"Move Earlier", off:i<1||PAL.sorted!==false, act:()=>palMove("color", id, -1) }, { label:"Move Later", off:i>=now2.colors.length-1||PAL.sorted!==false, act:()=>palMove("color", id, 1) }, { label:"Save This Order", act:()=>palSortFile() }, { sep:1 }, { label:"Delete", danger:true, act:()=>palColorDelete(id) }]; }
    const node=t.closest(".tv-node");
    if(node){ const path=node.dataset.path, folder=node.classList.contains("tv-folder");
      const into=folder?path:path.split("/").slice(0, -1).join("/"), stem=node.dataset.kind==="entity"?edEntKey(path):null, wears=stem&&!edIsStage(stem)&&edEntityPalette(stem).collection;
      return [{ title:path.split("/").pop() }, folder?{ label:TRAIL.tree[path]?"Collapse":"Expand", act:()=>trailFold(path) }:{ label:"Open", act:()=>trailOpenFile(path, node.dataset.kind) },
        wears?{ label:"Edit Palette", act:()=>palOpenFor(stem) }:null, stem&&animHeld()?{ label:"Paste Animations", off:!animCanPaste(stem), act:()=>animPaste(stem) }:null,
        { sep:1 },
        { label:"New Script…", act:()=>libNew(into, false) }, { label:stem?"New Entity Like This…":"New Entity…", act:()=>entityNew(into, stem) }, { label:"New Folder…", act:()=>libNew(into, true) }, { label:"Import…", act:()=>libOp({ op:"import", into:into }) }, { sep:1 },
        { label:"Rename…", off:path==="library", act:()=>libRename(path) }, { label:"Delete…", danger:true, off:path==="library", act:()=>libDelete(path) }, { sep:1 }, { label:"Undo Library Change…", act:()=>trashOpen(e, false) }, { label:"Restore from Trash…", act:()=>trashOpen(e, true) }, { sep:1 }, { label:"Copy Path", act:()=>ctxCopy(path) }, libViewItem()]; }
    if(t.closest("#trail-tree")&&d) return [{ label:"New Script…", act:()=>libNew("library/scripts", false) }, { label:"New Entity…", act:()=>entityNew("library/entities", null) }, { label:"New Folder…", act:()=>libNew("library", true) }, { label:"Import…", act:()=>libOp({ op:"import", into:"library" }) }, { sep:1 }, { label:"Undo Library Change…", act:()=>trashOpen(e, false) }, { label:"Restore from Trash…", act:()=>trashOpen(e, true) }, { sep:1 }, libViewItem()];
    const item=t.closest(".tv-item");
    if(item){ const name=item.dataset.name;
      const names=animPicked(name), stem=TRAIL.entityOpen||TRAIL.home, K=APP_MAC?"⌘":"Ctrl+";
      return [{ title:animCalled(names) }, { label:"Open", act:()=>edOpenAnim(stem, name) }, { sep:1 },
        { label:"Cut", hint:K+"X", off:!edCan("animationsAnywhere"), act:()=>animCopy(names, true) }, { label:"Copy", hint:K+"C", act:()=>animCopy(names) }, { label:"Paste", hint:K+"V", off:!animCanPaste(stem), act:()=>animPaste(stem) }, { sep:1 },
        { label:"New Animation…", act:()=>animOp("new") }, { label:"Duplicate…", act:()=>animOp("duplicate", name) }, { label:"Copy to Entity…", off:!animTargets().length&&!edCan("animationsAnywhere"), act:()=>animSend(name) }, { label:"Flip Horizontally", act:()=>edFlipAnims(stem, names) }, { label:"Rename…", act:()=>animOp("rename", name) }, { label:"Delete…", danger:true, act:()=>animOp("delete", name) }, { sep:1 }, { label:"Copy Name", act:()=>ctxCopy(name) }]; }
    if(t.closest("#trail-lib")&&d) return [{ label:"New Animation…", act:()=>animOp("new") }, { label:"Paste", hint:APP_MAC?"⌘V":"Ctrl+V", off:!animCanPaste(TRAIL.entityOpen||TRAIL.home), act:()=>animPaste() }];
    const row=t.closest("#trail-vars tr[data-name]");
    if(row&&now&&now.entry){ const input=row.querySelector("input, select"), key=input&&input.dataset.key, own=row.classList.contains("own");
      if(key) return [{ title:key }, { label:"Reset to Default", off:!own||key==="mode", act:()=>trailSetVar(key, "") }, { label:"Copy Value", act:()=>ctxCopy(input.value) }, { label:"Copy Name", act:()=>ctxCopy(key) }, row.title?{ sep:1 }:null, row.title?{ label:row.title, off:true }:null]; }
    if(t.closest("#trail-scroll")) return [{ label:"Zoom In", act:()=>trailZoom(1) }, { label:"Zoom Out", act:()=>trailZoom(-1) }, { sep:1 }, { label:"Close Sheet", act:()=>trailToggleTiles() }];
    return file.concat([{ sep:1 }], ctxPlaces());
  }

  // ── TRAIL BOX VIEWER ─────────────────────────────────────────────────────
  // Rust reads the project (onTrailView): the trail list in the character's script, each
  // mode's settings and every fallback in the settings script, and each listed move's poses
  // and boxes from the entity. Nothing here knows a mode or a box type by name: what the
  // files did not state is shown as unread. Each tile is one frame: its pose, the boxes on
  // it, the boxes of the frames before (fading) and the path of their middles.
  const TRAIL = { data:null, entry:0, grid:true, run:true, zoom:0, imgs:{}, back:6, sims:{}, vx:0, vy:0, edits:{}, stamps:{}, code:"", saving:null, range:null,
    tree:{ "library":true, "library/entities":true }, entityOpen:null, home:null, docs:{}, fileSel:null,
    frame:1, playing:false, loop:true, onionRange:2, rate:60, fps:60, boxes:true, tiles:false, most:1, hidden:{}, anim:null, also:[], find:"", bounds:null, wide:null };
  // the pictures' own colours, from the page's: the ground a tile is on, its labels, quieter labels, a heading
  let TRAIL_PAPER="#181817", TRAIL_INK="rgba(242,240,232,.92)", TRAIL_MUTED="rgba(242,240,232,.58)";
  const TC={ ink:"242,240,232", red:"#FF6961" };      // the canvases' colours, read from the theme's tokens (tcRead runs again when the theme changes)
  const tcA=a=>"rgba("+TC.ink+","+a+")";
  function tcRead(){ const cs=getComputedStyle(document.documentElement), v=k=>cs.getPropertyValue(k).trim();
    TC.ink=v("--ink-rgb")||TC.ink; TC.red=v("--red")||TC.red; TRAIL_PAPER=v("--well")||TRAIL_PAPER; TRAIL_INK=tcA(.92); TRAIL_MUTED=tcA(.58);
    if(typeof ED_HUE!=="undefined") ED_HUE.POINT=TC.ink; }
  const TRAIL_FONT=getComputedStyle(document.documentElement).getPropertyValue("--font").trim()||"system-ui,sans-serif";      // (the canvas draws in the app's own font)
  const TRAIL_ICONS = {"warn": "<svg viewBox=\"0 0 24 24\" aria-hidden=\"true\"><path d=\"M12 4l9.5 16h-19zM12 10v4.5M12 17.2v.01\"/></svg>", "refresh": "<svg viewBox=\"0 0 24 24\" aria-hidden=\"true\"><path d=\"M20 11a8 8 0 1 0-2.3 5.7M20 4v7h-7\"/></svg>", "back": "<svg viewBox=\"0 0 24 24\" aria-hidden=\"true\"><path d=\"M16 6l-8 6 8 6V6zM6 6v12\"/></svg>", "on": "<svg viewBox=\"0 0 24 24\" aria-hidden=\"true\"><path d=\"M8 6l8 6-8 6V6zM18 6v12\"/></svg>", "play": "<svg viewBox=\"0 0 24 24\" aria-hidden=\"true\"><path d=\"M8 5l11 7-11 7V5z\" fill=\"currentColor\"/></svg>", "pause": "<svg viewBox=\"0 0 24 24\" aria-hidden=\"true\"><path d=\"M8 5v14M16 5v14\"/></svg>", "eye": "<svg viewBox=\"0 0 24 24\" aria-hidden=\"true\"><path d=\"M2 12s3.6-7 10-7 10 7 10 7-3.6 7-10 7S2 12 2 12z\"/><circle cx=\"12\" cy=\"12\" r=\"3\"/></svg>", "eyeoff": "<svg viewBox=\"0 0 24 24\" aria-hidden=\"true\"><path d=\"M3 3l18 18M10.6 5.2A10.6 10.6 0 0 1 12 5c6.4 0 10 7 10 7a17 17 0 0 1-3.2 4M6.2 6.8A17 17 0 0 0 2 12s3.6 7 10 7a10 10 0 0 0 4-.8M9.9 9.9a3 3 0 0 0 4.2 4.2\"/></svg>", "grid": "<svg viewBox=\"0 0 24 24\" aria-hidden=\"true\"><path d=\"M4 4h16v16H4zM4 9.33h16M4 14.67h16M9.33 4v16M14.67 4v16\"/></svg>", "sheet": "<svg viewBox=\"0 0 24 24\" aria-hidden=\"true\"><rect x=\"3\" y=\"4\" width=\"7\" height=\"7\" rx=\"1.5\"/><rect x=\"14\" y=\"4\" width=\"7\" height=\"7\" rx=\"1.5\"/><rect x=\"3\" y=\"14\" width=\"7\" height=\"6\" rx=\"1.5\"/><rect x=\"14\" y=\"14\" width=\"7\" height=\"6\" rx=\"1.5\"/></svg>", "code": "<svg viewBox=\"0 0 24 24\" aria-hidden=\"true\"><path d=\"M8 7l-5 5 5 5M16 7l5 5-5 5M13.5 5l-3 14\"/></svg>", "plus": "<svg viewBox=\"0 0 24 24\" aria-hidden=\"true\"><path d=\"M12 5v14M5 12h14\"/></svg>", "minus": "<svg viewBox=\"0 0 24 24\" aria-hidden=\"true\"><path d=\"M5 12h14\"/></svg>", "lock": "<svg viewBox=\"0 0 24 24\" aria-hidden=\"true\"><rect x=\"5\" y=\"11\" width=\"14\" height=\"9\" rx=\"2\"/><path d=\"M8 11V8a4 4 0 0 1 8 0v3\"/></svg>", "down": "<svg viewBox=\"0 0 24 24\" aria-hidden=\"true\"><path d=\"M6 9l6 6 6-6\"/></svg>", "right": "<svg viewBox=\"0 0 24 24\" aria-hidden=\"true\"><path d=\"M9 6l6 6-6 6\"/></svg>", "entity": "<svg viewBox=\"0 0 24 24\" aria-hidden=\"true\"><path d=\"M4 8l8-4 8 4v8l-8 4-8-4V8zM4 8l8 4 8-4M12 12v8\"/></svg>", "script": "<svg viewBox=\"0 0 24 24\" aria-hidden=\"true\"><path d=\"M8 7l-5 5 5 5M16 7l5 5-5 5M13.5 5l-3 14\"/></svg>", "picture": "<svg viewBox=\"0 0 24 24\" aria-hidden=\"true\"><rect x=\"3\" y=\"5\" width=\"18\" height=\"14\" rx=\"2\"/><path d=\"M3 16l5-5 4 4 3-3 6 6\"/><circle cx=\"9\" cy=\"9.5\" r=\"1.4\"/></svg>", "sound": "<svg viewBox=\"0 0 24 24\" aria-hidden=\"true\"><path d=\"M4 10v4h4l5 4V6L8 10H4zM16.5 9a4 4 0 0 1 0 6\"/></svg>", "soundoff": "<svg viewBox=\"0 0 24 24\" aria-hidden=\"true\"><path d=\"M4 10v4h4l5 4V6L8 10H4zM16 9.5l5 5M21 9.5l-5 5\"/></svg>", "palettes": "<svg viewBox=\"0 0 24 24\" aria-hidden=\"true\"><circle cx=\"12\" cy=\"12\" r=\"8\"/><circle cx=\"9\" cy=\"10\" r=\"1\"/><circle cx=\"14\" cy=\"9\" r=\"1\"/><circle cx=\"15.5\" cy=\"13.5\" r=\"1\"/></svg>", "file": "<svg viewBox=\"0 0 24 24\" aria-hidden=\"true\"><path d=\"M7 3h7l4 4v14H7V3zM14 3v4h4\"/></svg>", "folder": "<svg viewBox=\"0 0 24 24\" aria-hidden=\"true\"><path d=\"M3 7h6l2 2h10v10H3V7z\"/></svg>", "clip": "<svg viewBox=\"0 0 24 24\" aria-hidden=\"true\"><rect x=\"3\" y=\"5\" width=\"18\" height=\"14\" rx=\"2\"/><path d=\"M7.5 5v14M16.5 5v14M3 9.5h4.5M3 14.5h4.5M16.5 9.5H21M16.5 14.5H21\"/></svg>"};
  const TRAIL_COLORS = ["90,150,255", "255,160,60", "120,220,150", "230,120,220", "240,220,110"];
  function trailStatus(t){ const e=$("trail-status"); if(e){ e.textContent=t; e.title=t||""; } }
  // what went wrong is said where it cannot be missed, as well as in the bar
  function trailFail(t){ trailStatus(t); toast(t, "err"); }
  function trailEsc(t){ return String(t==null?"":t).replace(/[&<>"']/g, c=>({"&":"&amp;","<":"&lt;",">":"&gt;",'"':"&quot;","'":"&#39;"}[c])); }
  // text as an argument of a call written into a page's `onclick`. (escaped for the page alone it would be read back as it was
  // before the call is run, and could end the string it is in)
  function jsArg(v){ return trailEsc(JSON.stringify(String(v==null?"":v))); }
  // what a save or an export came to, said
  function trailSaid(how){ if(how.exportError) trailFail((how.saved?"saved, but the export failed: ":"the export failed: ")+how.exportError); else toast(how.exported||"Saved", "ok"); warnSaid(how.exportWarnings); }
  // what went through with something left out or wrong is said a line each, with the console brought up for it
  function warnSaid(lines, head){ if(!lines||!lines.length) return; if(head) toast(head, "warn"); lines.forEach(l=>toast(l, "warn")); if($("screen-trail").classList.contains("active")) dkReveal("console"); }
  // whether the project read again has other files than when it was last read (`moved`: those whose text changed)
  function liveStale(was, now, moved){ const had=was.imageStamps||{}, has=now.imageStamps||{}; return moved.length>0||JSON.stringify(was.files)!==JSON.stringify(now.files)||Object.keys(has).some(g=>had[g]!==undefined&&had[g]!==has[g]); }
  // (`from`: the project it was asked for, and whether what failed was a save or an export)
  window.onTrailViewError = function(msg, from){
    if(TRAIL.putWas){ const w=TRAIL.putWas; TRAIL.putWas=null; TRAIL.also=w.also; TRAIL.seq=w.seq; TRAIL.anim=w.anim; ED.anims=w.held; trailLibrary(); trailDraw(); peerSoon(); }
    const save=!!(from&&from.save), changed="changed on disk: ", exp=TRAIL.liveAfter;
    if(save&&(!TRAIL.data||TRAIL.data.path!==from.project)){ toast("error: "+msg, "err"); return false; }
    TRAIL.kitWait=null; TRAIL.newWait=false; TRAIL.clipThen=null; TRAIL.clipSel=null; if(!save){ trailFail("error: "+msg); return; }
    TRAIL.saving=TRAIL.saveAgain=TRAIL.sent=null; TRAIL.liveAfter=false; if(TRAIL.missed){ TRAIL.missed=false; trailReload(); }
    const then=TRAIL.afterSave, fail=TRAIL.afterSaveFail; TRAIL.afterSave=TRAIL.afterSaveFail=null;      // (a save that failed calls off what waited on it, a close included)
    // (a file the save would write was changed by something else since it was read: reading it again keeps these edits, and
    // the question comes back with the next save until they are written over it or dropped)
    if(String(msg).indexOf(changed)===0&&!PEER.pane){
      trailStatus("");
      appAsk("Files Changed on Disk", String(msg).slice(changed.length)+" changed since this project was opened.", [
        { label:"Cancel", quiet:true, cancel:true },
        { label:"Reload", act:()=>{ if(fail) fail(); trailReload(); } },
        { label:"Overwrite", primary:true, act:()=>{ TRAIL.afterSave=then; TRAIL.afterSaveFail=fail; TRAIL.forceSave=true; trailSaveAll(exp); } }],
        ()=>{ if(fail) fail(); });
      return; }
    if(fail) fail(); if(!PEER.pane) trailFail("error: "+msg); };
  window.onTrailView = function(data, how){
    lqWarm();
    how=how||{}; const open=TRAIL.data, answer=how.saved||how.exported||how.exportError;
    // (an answer for a project no longer open is said, and changes nothing here)
    if(how.keep&&open&&open.path!==data.path){ if(how.saved&&!PEER.pane) recClear(data.path); if(answer) trailSaid(how); return false; }
    const keep=how.keep&&!!open;
    if(keep&&TRAIL.saving&&!answer){ TRAIL.missed=true; return false; }      // (a save is on its way back with the project read again)
    // (what was changed here while the other project was being read is asked about too)
    if(!keep&&open&&!PEER.pane&&appDirty()){ appGuard(()=>onTrailView(data, how), ()=>trailGoRead(true)); return false; }
    if(keep) trailCodeFlush(); else { TRAIL.boxWas=$("trail-code-text").value; PEER.typed=null; }
    // what the save was sent with is what the files hold now; whatever is different here since is still unsaved, over that
    const sent=how.saved&&keep?(how.sent=how.sent||TRAIL.sent||{ edits:{}, ops:{}, shapes:{}, orig:{}, tops:{}, disk:{}, pals:{}, entries:[], paths:[] }):null;
    const trails=keep?entriesOver(open.entries.concat(sent?sent.entries.slice(open.entries.length):[]), sent?sent.edits:{}, TRAIL.edits, data.entries):{ edits:{}, add:[] };
    const now={ edits:{}, ops:ED.ops, shapes:keep?edShapesNow():{}, tops:ED.tops }; if(keep) Object.keys(TRAIL.edits).forEach(k=>{ if(k.indexOf("entry:")!==0) now.edits[k]=TRAIL.edits[k]; });
    const live=!keep?{ edits:{}, ops:{}, shapes:{}, tops:{} }:sent?stepOver(now, sent):now, gone=[];
    if(keep) TRAIL.also.forEach(a=>{ const p=a.split("::"); if(p.length===2&&p[0]===TRAIL.home&&!data.moves[p[1]]&&data.moves[a]) data.moves[p[1]]=data.moves[a]; });
    // (an animation with changed layers that the read left out is kept as it was read before; one the project no longer has goes, and is said)
    Object.keys(live.shapes).forEach(k=>{ const name=live.shapes[k].move, m=open.moves[name]; if(data.moves[name]||!m) return;
      const e=(data.entities||[]).find(x=>x.file===m.entity); if(!e||(e.animations||[]).indexOf(m.name)<0){ gone.push(m.name); return; }
      data.moves[name]=Object.assign(m, { layers:JSON.parse(sent&&sent.shapes[k]?sent.shapes[k].layers:ED.orig[k]) }); });
    TRAIL.edits=Object.assign(live.edits, trails.edits); ED.ops=live.ops; ED.tops=live.tops||{}; ED.shapes={}; ED.orig={}; if(!keep){ ED.sel=null; ED.open={}; }
    edReapply(data, sent&&sent.ops, live.shapes);
    if(!keep){ TRAIL.code=""; trailFresh(); TRAIL.saveAgain=TRAIL.afterSave=TRAIL.afterSaveFail=null; TRAIL.missed=false; ghAsk("opened", null, data.path); } if(!keep||answer){ TRAIL.saving=TRAIL.sent=null; TRAIL.missed=false; }
    TRAIL.liveGame=data.native==="ssf2"?"ssf2":"fm";      // (Live plays the game the project is native to)
    // (and the editor plays at the project's own rate: an SSF2 project's is its package's)
    { const fps=+data.fps||60; if(TRAIL.fps!==fps){ TRAIL.fps=TRAIL.rate=fps; const r=$("trail-rate"); if(r) r.textContent=TRAIL.rate+" fps"; } }
    { const k=$("ed-kind"); if(k){ k.textContent=data.native==="ssf2"?"SSF2":"Fraymakers"; k.className="ed-kind "+TRAIL.liveGame; } }
    { const was=TRAIL.home; TRAIL.home=keep&&(data.entities||[]).some(e=>e.file===was)?was:trailHomeOf(data); TRAIL.putWas=null; } recentAdd(data.path); tintFrom(data.path); setTimeout(()=>{ homeDraw(); trailEmptyDraw(); appTitle(); dropWantNow(); }, 0); if(!keep){ TRAIL.entityOpen=null; TRAIL.fileSel=null; TRAIL.docs={}; TRAIL.stamps={}; ED.statAsked={}; }
    // (a file saved from here now reads as it was saved. one the save changed in other ways, a trail in its list, is read
    // again, and a text edited since over what it held before keeps its old stamp: the save of that asks)
    if(sent) sent.paths.forEach(p=>{ const whole=sent.edits["file:"+p], old=TRAIL.docs[p]!==undefined&&(whole===undefined||(p===data.script&&Object.keys(sent.edits).some(k=>k.indexOf("entry:")===0||k==="looks"||k==="defaults")));
      if(old&&(TRAIL.edits["file:"+p]!==undefined||!editsHeld()[p])) return;
      TRAIL.stamps[p]=(data.stamps||{})[p]; if(old){ ED.statAsked[p]=true; if(!PEER.pane) ipcSend("@@trail:file:"+JSON.stringify({ project:data.path, path:p })); } else if(TRAIL.docs[p]!==undefined) TRAIL.docs[p]=docsOwn(data)[p]!=null?docsOwn(data)[p]:whole; });
    // (the files something else changed since the project was last read here)
    const was=keep?open.stamps||{}:{}, moved=Object.keys(Object.assign({}, was, data.stamps)).filter(p=>was[p]!==(data.stamps||{})[p]&&!(sent&&sent.paths.indexOf(p)>=0));
    // (an animation the read left out, asked for before that animation was opened, stays open and is read again; one the project no longer has is closed)
    if(!keep){ TRAIL.anim=null; TRAIL.also=[]; TRAIL.seq=[]; TRAIL.frame=1; } else if(TRAIL.anim&&!data.moves[TRAIL.anim]){ const p=TRAIL.anim.split("::"), stem=p.length>1?p[0]:TRAIL.home, name=p.length>1?p.slice(1).join("::"):TRAIL.anim, ent=(data.entities||[]).find(e=>e.file===stem);
      if(ent&&(ent.animations||[]).indexOf(name)>=0) animAsk(data, stem, name); else TRAIL.anim=null; }
    TRAIL.data=data; TRAIL.imgs={}; TRAIL.sims={}; TRAIL.tints=null; edShapesTake(live.shapes);
    trailSegs();
    trails.add.forEach(trailPutAdded); docsFresh();
    TRAIL.entry=keep?Math.min(TRAIL.entry, Math.max(data.entries.length-1,0)):0;
    picTake(data); const ids=Object.keys(data.images||{}); let pending=ids.length;
    trailStatus("loading…");
    trailFillPickers();
    if(!keep) PAL.asked=null; if(!dkState().hidden.palette) palDraw();
    const done=()=>{ trailStatus(""); if(how.saved&&!PEER.pane){ if(appDirty()) recSave(); else recClear(data.path); }
      if(answer) trailSaid(how); if(how.updated){ if(how.updated.error) trailFail(how.updated.error); else toast(how.updated.said, "ok"); } if(gone.length) trailFail("Your changes to these were dropped, because they're not in the project any more: "+gone.join(", "));
      // (a project just opened shows its entity's timeline, at the first animation)
      if(!keep){ const ent=(data.entities||[]).find(e=>e.file===TRAIL.home), first=ent&&(ent.animations||[])[0]; if(first){ overEnter(TRAIL.home, first)||edOpenAnim(TRAIL.home, first); trailFillPickers(); } }
      // (a project read again keeps its entity's timeline where it was, reading that animation again when the read left it out)
      else if(TRAIL.over) overSeek(TRAIL.over.at);
      trailCodeFill(); trailDraw();
      if(!keep||(sent&&sent.force)||histOver(moved)) histStart(); else if(sent){ if(!histRebase(sent)) histStart(); } else histMark();
      if(!keep){ const now=trailNow(); if(!now||!now.name) edOpenLast(TRAIL.home); else { TRAIL.originWant=true; TRAIL.panX=TRAIL.panY=0; zoomSet("stage", 100); } }
      { const now=trailNow(); if(!now||!now.name||now.move) trailGoRead(false); }
      if(TRAIL.newWait&&!keep){ TRAIL.newWait=false; screenGo("trail"); }      // (the editor goes on screen once the animation it opens at is read too)
      if(!keep){ if(!PEER.pane) recAsk(data.path); } else if(REC.want&&REC.want.path===data.path) recRestore(data.path);
      // (a project the game would not load says why as it opens; a list shown is brought up to date as the files change)
      // (so does a trail script an update could not be put into, with its button to replace it)
      const held=!keep&&(data.check||[]).some(p=>p.fix&&p.fix.op==="trail");
      if(!keep) TRAIL.issues=null; if(held||(data.check||[]).some(p=>p.level==="error")||TRAIL.issues) projectValidate(true); if(held) dkOpen("console");
      if(how.exportError) TRAIL.liveAfter=false; else if(how.exported&&TRAIL.liveAfter){ TRAIL.liveAfter=false; trailLive(true, true); }      // (an export: if a game session is running, it plays this animation from the new package)
      if(keep&&TRAIL.liveOn&&(how.saved?!how.exported:liveStale(open, data, moved))) liveDraft(true);      // (saved while Live, or files changed on disk: what the match does not have of them yet goes in now)
      // (a save asked for while that one ran, or one something waits on with more changed since: again, before what waits goes on)
      if(answer&&!TRAIL.saving){ const again=TRAIL.saveAgain; TRAIL.saveAgain=null;
        if(again||(TRAIL.afterSave&&appDirty())) trailSaveAll(again==="quick"?"quick":again==="export");
        else if(how.saved&&TRAIL.afterSave){ const then=TRAIL.afterSave; TRAIL.afterSave=TRAIL.afterSaveFail=null; then(); } }
      if(TRAIL.clipSel){ const p=TRAIL.clipSel; TRAIL.clipSel=null; if((data.clipFolders||{})[p]) clipSelect(p); } else if(ED.sel&&ED.sel.kind==="clip"){ if((data.clipFolders||{})[ED.sel.folder]) clipAsk(); else ED.sel=null; }
      if(TRAIL.clipThen){ const c=TRAIL.clipThen; TRAIL.clipThen=null; const list=(data.files||[]).filter(f=>f.kind==="picture"&&f.path.indexOf(c.path+"/")===0&&f.path.indexOf("/", c.path.length+1)<0).map(f=>f.path).sort((a, b)=>a.localeCompare(b, undefined, { numeric:true })); if(keep&&list.length) edPlaceAsk(list, c.frame, c.pt, c.layer); } };
    if(!pending) done();
    TRAIL.raw={};
    ids.forEach(id=>picLoad(id, data.images[id], (data.imageStamps||{})[id], ()=>{ if(--pending===0) done(); }));
  };
  window.onTrailNote = function(text){
    if($("screen-console").classList.contains("active")&&text){ add("system", text); return; }
    if(/; not brought in: /.test(text)) trailFail(text); else trailStatus(text);      // (an import that left something behind)
    if(TRAIL.liveOn&&TRAIL.liveState==="loading"&&text){
      const sub=$("trail-live-load-sub");
      if(sub) sub.textContent=text.charAt(0).toUpperCase()+text.slice(1);
    }
  };
  // the two pickers: the trails listed (and the ones added here), and every animation, the ones with a trail marked
  function trailFillPickers(){ trailTree(); trailLibrary(); }
  // the library: every animation of the fighter, the ones with trails counted. one click opens it
  // the fighter's own entity: the one the listed trails' animations are in (its animations go by their plain names)
  function trailHomeOf(d){ const e=(d.entries||[])[0], m=e&&d.moves[e.move], is=f=>(d.entities||[]).some(x=>x.file===f&&x.kind==="CHARACTER"); if(m&&m.entity&&(is(m.entity)||!(d.entities||[]).some(x=>x.kind==="CHARACTER"))) return m.entity;
    // (else the fighter, else the entity of the kind the manifest's content is first declared as, a stage's own before its menu art, else the first)
    let first=null; try{ const c=(JSON.parse(d.manifestText||"null")||{}).content; first=c&&c[0]&&String(c[0].type||"").toUpperCase(); }catch(x){}
    const ents=d.entities||[], c=ents.find(x=>x.kind==="CHARACTER")||(first&&ents.find(x=>x.kind===first))||ents.find(x=>x.kind)||ents[0]; return c?c.file:null; }
  // the library: the project's files as they are on disk, folders folded. an entity opens as its animations
  // (below); a script opens in the code editor; a picture or a sound shows on the right
  function trailTree(){
    // (the row that had the keyboard keeps it through the redraw)
    const box=$("trail-tree"), a=document.activeElement, key=box&&a&&box.contains(a)&&a.dataset&&(a.dataset.sec||a.dataset.path); trailTreeDraw();
    const n=key&&[...box.querySelectorAll(".tv-node")].find(x=>(x.dataset.sec||x.dataset.path)===key); if(n) n.focus({ preventScroll:true });
  }
  function trailTreeDraw(){
    const d=TRAIL.data, box=$("trail-tree"); if(!d||!box) return; const want=($("trail-lib-find").value||"").trim().toLowerCase(), files=d.files||[];
    const esc=t=>trailEsc(t).replace(/"/g,"&quot;"), open=TRAIL.entityOpen||TRAIL.home;
    const file=(f, depth, label, extra)=>{ const name=f.path.split("/").pop(), on=f.kind==="entity"?edEntKey(f.path)===open:TRAIL.fileSel===f.path, bad=f.kind==="entity"&&(edEntOf(f.path)||{}).broken;
      return "<button class='tv-node tv-file"+(on?" on":"")+(bad?" tv-broken":"")+"'"+" style='padding-left:"+(6+depth*14)+"px;' data-path=\""+esc(f.path)+"\" data-kind='"+f.kind+"' onclick='trailPickFile(this)' ondblclick='trailOpenRow(this)' title=\""+esc(bad?f.path+": "+bad:f.path)+"\">"+TRAIL_ICONS[f.kind]+"<span class='nm'>"+trailEsc(label||name)+"</span>"+(extra||"")+"</button>"; };
    if(want){ const hits=files.filter(f=>f.path.toLowerCase().indexOf(want)>=0); box.innerHTML=hits.map(f=>file(f,0)).join("")||"<div class='tv-sub' style='margin:4px 8px;'>no file by that name</div>"; return; }
    if(!TRAIL.treeDisk){ const was=box.scrollTop; box.innerHTML=libByKind(d, file, esc); box.scrollTop=was; return; }
    // folders from the paths
    const root={ dirs:{}, files:[] }; files.forEach(f=>{ const parts=f.path.split("/"); let at=root; parts.slice(0,-1).forEach(p=>{ at=at.dirs[p]||(at.dirs[p]={ dirs:{}, files:[] }); }); at.files.push(f); });
    const count=n=>n.files.length+Object.keys(n.dirs).reduce((t,k)=>t+count(n.dirs[k]), 0);
    const walk=(node, path, depth)=>{ let h="";
      Object.keys(node.dirs).sort().forEach(k=>{ const p=path?path+"/"+k:k, isOpen=!!TRAIL.tree[p];
        const pics=libPics(node.dirs[k]); h+="<button class='tv-node tv-folder' style='padding-left:"+(6+depth*14)+"px;' data-path=\""+esc(p)+"\" onclick='trailFold(this.dataset.path)'"+libClipTip(pics)+">"+TRAIL_ICONS[isOpen?"down":"right"]+(pics>1?TRAIL_ICONS.clip:"")+"<span class='nm'>"+trailEsc(k)+"</span></button>";
        if(isOpen) h+=walk(node.dirs[k], p, depth+1); });
      h+=node.files.map(f=>file(f, depth)).join("");
      return h; };
    const was=box.scrollTop; box.innerHTML=walk(root, "", 0); box.scrollTop=was;
  }
  // the library by keyboard: up and down move between rows, right opens a folder (or steps into it), left closes it (or
  // steps out to the folder it is in), return or space opens the row as a click does
  function libDepth(n){ const p=parseFloat(n.style.paddingLeft); return isNaN(p)?0:Math.round((p-6)/14); }
  function libFold(n, open){
    if(n.dataset.clip){ if(open) libClipOpen(n); return; }
    const ent=n.querySelector(".tv-fold[onclick]"); TRAIL.tree[n.dataset.sec||(ent?"§e:"+edEntKey(n.dataset.path):n.dataset.path)]=open; trailTree();
  }
  document.addEventListener("pointerdown", e=>{ const n=e.target.closest&&e.target.closest("#trail-tree .tv-node"); if(n) n.focus({ preventScroll:true }); }, true);
  document.addEventListener("keydown", e=>{
    const n=e.target.closest&&e.target.closest("#trail-tree .tv-node"); if(!n||e.metaKey||e.ctrlKey||e.altKey) return;
    const rows=[...$("trail-tree").querySelectorAll(".tv-node")], i=rows.indexOf(n), d=libDepth(n), next=rows[i+1], kids=!!next&&libDepth(next)>d, k=e.key;
    const folder=n.classList.contains("tv-folder")||!!n.querySelector(".tv-fold[onclick]"), go=r=>{ if(r){ r.focus({ preventScroll:true }); r.scrollIntoView({ block:"nearest" }); } };
    if(k==="ArrowDown") go(rows[i+1]); else if(k==="ArrowUp") go(rows[i-1]); else if(k==="Home") go(rows[0]); else if(k==="End") go(rows[rows.length-1]);
    else if(k==="ArrowRight"){ if(kids) go(next); else if(folder) libFold(n, true); }
    else if(k==="ArrowLeft"){ if(folder&&kids) libFold(n, false); else go(rows.slice(0, i).reverse().find(r=>libDepth(r)<d)); }
    else if(k==="Enter"||k===" ") n.click();
    else return;
    e.preventDefault(); e.stopPropagation();
  });
  // the left column's tabs. which are open and which one shows is kept for next time
  // ── THE EDITOR'S PANELS. each sits in a zone at an edge of the stage (left, right, bottom), or floats in a window
  // of its own. a title bar drags a panel: onto one of the lines that light up to dock it there, anywhere else to
  // float it. the edges between things drag to resize. where everything is, and how big, is kept for next time
  const DK_STAGE_KEEP=240;      // (the least of the stage the side columns leave)
  const DK = { panes:{ library:"Library", animations:"Animations", timeline:"Timeline", props:"Properties", script:"Script", console:"Console", palette:"Palette" }, zones:["left","right","bottom"], els:{}, st:null, drag:null, top:20 };
  // (v: a layout kept from before the panels' defaults last changed is put back to them once)
  function dkDefault(){ return { v:2, zones:{ left:["library"], right:["script","palette"], bottom:["timeline"] }, stacks:{ library:["library", "animations"], script:["script", "props", "console"] }, size:{ left:272, right:600, bottom:300 }, w:{}, float:{}, hidden:{ palette:true }, last:{}, tuck:{} }; }
  function dkState(){
    if(DK.st) return DK.st; DK.st=dkDefault();
    try{ const kept=JSON.parse(prefGet("peptide.editor.dock")||"null"); if(kept&&kept.zones&&kept.size&&kept.v===DK.st.v) DK.st=kept; }catch(x){}
    const s=DK.st, seen={}, first=dkDefault(); s.float=s.float||{}; s.hidden=s.hidden||{};
    s.w=s.w||{}; s.last=s.last||{}; s.stacks=s.stacks||{}; s.tuck=s.tuck||{};
    // (every panel is somewhere, once: in a column, in a window, or behind the front one of a stack)
    const behind={}; Object.keys(s.stacks).forEach(f=>(s.stacks[f]||[]).forEach(id=>{ if(id!==f) behind[id]=1; }));
    DK.zones.forEach(z=>{ s.zones[z]=(s.zones[z]||[]).filter(id=>DK.panes[id]&&!seen[id]&&!s.float[id]&&!behind[id]&&(seen[id]=1)); if(!(s.size[z]>0)) s.size[z]=first.size[z]; });
    Object.keys(s.float).forEach(id=>{ if(!DK.panes[id]||seen[id]||behind[id]) delete s.float[id]; else seen[id]=1; });
    Object.keys(s.stacks).forEach(f=>{ const list=(s.stacks[f]||[]).filter((id, i, a)=>DK.panes[id]&&a.indexOf(id)===i&&(id===f||(!seen[id]&&!s.hidden[id])));
      if(!seen[f]||s.hidden[f]||list.indexOf(f)<0||list.length<2){ delete s.stacks[f]; return; } list.forEach(id=>{ seen[id]=1; }); s.stacks[f]=list; });
    // (a panel new since this was kept goes where it starts: behind its stack's panel if that is out, in its column otherwise)
    Object.keys(DK.panes).forEach(id=>{ if(seen[id]) return; const with_=Object.keys(first.stacks).find(f=>first.stacks[f].indexOf(id)>=0), mate=with_&&first.stacks[with_].find(m=>m!==id&&seen[m]), f=mate&&dkFrontOf(mate);
      if(f&&!s.hidden[f]){ s.stacks[f]=(s.stacks[f]||[f]).concat([id]); seen[id]=1; return; }
      seen[id]=1; s.zones[DK.zones.find(z=>first.zones[z].indexOf(id)>=0)||"left"].push(id); });
    return s;
  }
  // every panel in one place only: a column lists a stack once, by its front, and never a tab behind it
  function dkOnce(){ const s=DK.st; if(!s) return; const behind={}, seen={}; Object.keys(s.stacks||{}).forEach(f=>(s.stacks[f]||[]).forEach(id=>{ if(id!==f) behind[id]=1; }));
    DK.zones.forEach(z=>{ s.zones[z]=(s.zones[z]||[]).filter(id=>!behind[id]&&!s.float[id]&&!seen[id]&&(seen[id]=1)); }); }
  function dkAway(fn, args){ if(!PEER.pane) return false; if(!window.__peerQuiet) peerCall("main", fn, Array.prototype.slice.call(args)); return true; }
  // (kept once a resize is let go, not on each step of it, and only when it changed: each keep is written to disk by the app)
  function dkKeep(){ if(PEER.pane||(DK.drag&&DK.drag.kind!=="pane")) return; try{ const j=JSON.stringify(DK.st); if(j===DK.kept) return; DK.kept=j; prefSet("peptide.editor.dock", j); }catch(x){} }
  function dkZoneOf(id){ const s=dkState(); return DK.zones.find(z=>s.zones[z].indexOf(id)>=0)||null; }
  // a stack: the panels sharing one place as tabs, named by its front one (the one shown, and the one the column or window holds)
  function dkTabs(f){ const s=DK.st||{}; return (s.stacks&&s.stacks[f])||[f]; }
  function dkFrontOf(id){ const st=(DK.st||{}).stacks||{}; return Object.keys(st).find(f=>st[f].indexOf(id)>=0)||id; }
  // `to` takes `from`'s place: its spot in a column or its window, its share of the column, its stack
  function dkSwapFront(from, to){ const s=dkState(); if(from===to) return;
    DK.zones.forEach(z=>{ const i=s.zones[z].indexOf(from); if(i>=0) s.zones[z][i]=to; });
    if(s.float[from]){ s.float[to]=s.float[from]; delete s.float[from]; } if(s.w[from]>0) s.w[to]=s.w[from]; else delete s.w[to];      // (the place keeps its size, whichever tab it shows)
    if(s.stacks[from]){ s.stacks[to]=s.stacks[from]; delete s.stacks[from]; } }
  // show a tab: it becomes the front of its stack
  function dkTabShow(id){ if(dkAway("dkTabShow", arguments)) return; const f=dkFrontOf(id); if(f===id) return; DK.thumbFrom=dkThumbAt(f, id); dkSwapFront(f, id); dkLay(); dkShown(id); dkFrontIn(id); }
  // take one panel out of its stack, the rest keeping the place (the tab next to it shown, if it was)
  function dkUnstack(id){
    const s=dkState(), f=dkFrontOf(id), list=dkTabs(f); if(list.length<2) return false; const i=list.indexOf(id), rest=list.filter(x=>x!==id);
    s.last[id]=Object.assign(s.last[id]||{}, { with:rest[Math.min(i, rest.length-1)] });
    let front=f; if(f===id){ front=rest[Math.min(i, rest.length-1)]; dkSwapFront(id, front); }
    if(rest.length<2) delete s.stacks[front]; else s.stacks[front]=rest; return true;
  }
  // put a panel into a stack, at `at` among its tabs, shown
  function dkStack(id, f, at){ const s=dkState(), list=dkTabs(f).filter(x=>x!==id); list.splice(Math.min(at===undefined?list.length:at, list.length), 0, id); s.stacks[f]=list; dkSwapFront(f, id); }
  // what a panel needs once it is shown again
  function dkShown(id){ if(id==="script"){ trailCodeFill(); hxKeysMake(); } if(id==="palette"){ palDraw(); palRetint(); } if(id==="props") trailVars(); if(id==="timeline") trailLanes(); if(id==="animations"||id==="library"){ if(TRAIL.data) trailDraw(); } }
  // each shown panel's bar: a tab for each panel in its stack
  function dkBarsDraw(){
    Object.keys(DK.panes).forEach(id=>{ const el=DK.els[id], box=el&&el.querySelector(".dk-bar>.dk-tabs"); if(!box) return; const list=PEER.pane?[id]:dkTabs(id), k=list.join(",")+"|"+id; if(box.dataset.k===k) return; box.dataset.k=k;
      box.innerHTML=list.map(m=>'<span class="dk-tab'+(m===id?" on":"")+'" data-tab="'+m+'"><span class="t"></span><button class="dk-b dk-x" data-act="shut" data-tab="'+m+'" title="Close Panel"><svg viewBox="0 0 24 24" aria-hidden="true"><path d="M5 5l14 14M19 5L5 19"/></svg></button></span>').join("");
      box.querySelectorAll(".dk-tab").forEach(t=>{ t.firstChild.textContent=DK.panes[t.dataset.tab]; });
      box.classList.toggle("many", list.length>1); if(list.length>1) box.insertAdjacentHTML("afterbegin", '<span class="dk-thumb still"></span>'); });
    dkThumbs();
  }
  // the lozenge under each shown bar's shown tab; DK.thumbFrom (where the last one was) has it slide over from there
  function dkThumbs(){
    const from=DK.thumbFrom; DK.thumbFrom=null;
    // (all measured, then all moved: measured in turn, each one moved has the page laid out again for the next)
    const at=Object.keys(DK.panes).map(id=>{ const el=DK.els[id], th=el&&el.querySelector(".dk-bar>.dk-tabs>.dk-thumb"), on=th&&el.offsetParent&&th.parentNode.querySelector(".dk-tab.on"); return on?{ id:id, th:th, to:[on.offsetLeft, on.offsetWidth] }:null; }).filter(Boolean);
    at.forEach(({ id, th, to })=>{ const go=from&&from.id===id&&MOTION_OK();
      if(go){ th.classList.add("still"); th.style.left=from.left+"px"; th.style.width=from.width+"px"; void th.offsetWidth; th.classList.remove("still");
        moveBy(th, [{ transform:"none" }, { transform:"scale(1.12,.88)", offset:.3 }, { transform:"scale(.98,1.02)", offset:.7 }, { transform:"none" }], { duration:480, easing:"ease-out" }); }
      th.style.left=to[0]+"px"; th.style.width=to[1]+"px"; if(!go&&th.classList.contains("still")) requestAnimationFrame(()=>th.classList.remove("still")); });
  }
  // where the lozenge of the stack `f` shows now, for the panel `to` that will be shown in its place
  function dkThumbAt(f, to){ const th=DK.els[f]&&DK.els[f].querySelector(".dk-bar>.dk-tabs>.dk-thumb"); if(!th||!th.offsetParent) return null; return { id:to, left:th.offsetLeft, width:th.offsetWidth }; }
  // a panel coming to the front of its stack: what is in it comes up as the lozenge slides to its tab
  function dkFrontIn(id){ const el=DK.els[id], body=el&&el.querySelector(".dk-in"); if(body) moveBy(body, [{ opacity:0, transform:"translateY(3px)" }, { opacity:1, transform:"none" }], { duration:240, easing:ease("ease-out") }); }

  // ── motion: the sliding segmented selections, the light that follows the pointer on glass, panels that morph
  const MOTION_MQ=window.matchMedia?window.matchMedia("(prefers-reduced-motion: reduce)"):null; let motionReduced=!!(MOTION_MQ&&MOTION_MQ.matches);
  if(MOTION_MQ&&MOTION_MQ.addEventListener) MOTION_MQ.addEventListener("change", e=>{ motionReduced=e.matches; });
  const MOTION_OK=()=>!motionReduced;
  // the motion tokens for script-run animations: the same springs the stylesheet uses ("spring", "spring-soft", "spring-bouncy", "ease-out")
  const _ease={}; function ease(name){ if(!_ease[name]) _ease[name]=getComputedStyle(document.documentElement).getPropertyValue("--"+name).trim()||"ease-out"; return _ease[name]; }
  // a list drawn fresh comes in one after another instead of all at once (the first dozen; the rest are already there)
  function stagger(root, sel, max){ if(!root||!MOTION_OK()) return; Array.prototype.slice.call(root.querySelectorAll(sel), 0, max||14).forEach((el, i)=>{ el.style.setProperty("--i", i); el.classList.remove("rise"); void el.offsetWidth; el.classList.add("rise"); }); }
  function moveBy(el, frames, opts){ if(!el||!el.animate||!MOTION_OK()) return null; return el.animate(frames, Object.assign({ duration:420, easing:ease("spring") }, opts||{})); }
  function segSync(){
    document.querySelectorAll(".tv-corner,.inj-scopes,.tb-seg,.pick-cards.live-cards").forEach(c=>{
      if(c.classList.contains("pick-cards")&&c.querySelector(".pc-sub")) return;      // (cards that say more than a name stay cards)
      const bs=Array.from(c.children).filter(b=>b.classList.contains("tv-seg")||b.classList.contains("inj-scope")||b.classList.contains("pick-card")); if(bs.length<2) return;
      let th=c.querySelector(":scope>.seg-thumb"); const fresh=!th;
      if(fresh){ th=document.createElement("span"); th.className="seg-thumb still"; c.insertBefore(th, c.firstChild); c.classList.add("has-thumb"); }
      const on=bs.find(b=>(b.classList.contains("on")||b.classList.contains("active"))&&b.offsetParent); if(!on||!c.offsetParent){ th.style.opacity=0; return; }
      const was=th.style.opacity==="0"||fresh; if(was) th.classList.add("still");
      // travelling, the lozenge stretches along the way it goes and settles back like a drop
      const from=parseFloat(th.style.left), go=on.offsetLeft-from;
      if(!was&&isFinite(from)&&Math.abs(go)>2) moveBy(th, [{ transform:"none" }, { transform:"scale(1.16,.86)", offset:.32 }, { transform:"scale(.97,1.03)", offset:.68 }, { transform:"none" }],
        { duration:520, easing:"ease-out" });
      th.style.opacity=1; th.style.left=on.offsetLeft+"px"; th.style.top=on.offsetTop+"px"; th.style.width=on.offsetWidth+"px"; th.style.height=on.offsetHeight+"px";
      if(was) requestAnimationFrame(()=>requestAnimationFrame(()=>th.classList.remove("still")));
    });
  }
  // (only what adds or takes away a segmented control, or one of its segments: text changing anywhere, as a frame
  // number does every frame of Play, leaves them where they are)
  const SEG_SEL=".tv-seg,.inj-scope,.pick-card,.tv-corner,.inj-scopes,.tb-seg,.pick-cards";
  function segTouched(m){ if(m.target.matches&&m.target.matches(SEG_SEL)) return true;
    for(const list of [m.addedNodes, m.removedNodes]) for(const n of list) if(n.nodeType===1&&(n.matches(SEG_SEL)||n.querySelector(SEG_SEL))) return true; return false; }
  let _segQ=0; function segSoon(){ if(_segQ) return; _segQ=requestAnimationFrame(()=>{ _segQ=0; segSync(); }); }
  new MutationObserver(ms=>{ for(const m of ms){ const t=m.target; if(t.classList&&(t.classList.contains("tv-seg")||t.classList.contains("inj-scope")||t.classList.contains("pick-card"))){ segSoon(); return; } if(m.type==="childList"&&segTouched(m)){ segSoon(); return; } } })
    .observe(document.body, { subtree:true, attributes:true, attributeFilter:["class"], childList:true });
  window.addEventListener("resize", segSoon); segSoon();
  document.addEventListener("pointerdown", e=>{ const b=e.target.closest&&e.target.closest(".has-thumb>.tv-seg.on,.has-thumb>.inj-scope.on,.has-thumb>.pick-card.active"); if(b){ const th=b.parentNode.querySelector(":scope>.seg-thumb"); if(th){ th.classList.add("held"); const up=()=>{ th.classList.remove("held"); window.removeEventListener("pointerup", up); }; window.addEventListener("pointerup", up); } } }, true);
  const GLASS_LIT=".ctx,.hx-pop,.modal,.dk-pane,.tv-corner,.tv-strip,.home-go,.home-corner,.app-acts,.tb-group,.tb-seg,.ask .card,#screen-convert .wrap,.test-side,.inputrow,.mstat";
  let _lit=null, _litRect=null, _litEv=null, _litQ=0;
  window.addEventListener("resize", ()=>{ _litRect=null; }, { passive:true });
  window.addEventListener("scroll", ()=>{ _litRect=null; }, { passive:true, capture:true });
  document.addEventListener("pointermove", e=>{ _litEv=e; if(!_litQ) _litQ=requestAnimationFrame(litRun); }, { passive:true });
  function litRun(){
    _litQ=0; if(document.documentElement.dataset.glass==="off"||document.body.classList.contains("dk-busy")) return;
    const e=_litEv; if(!e) return; const g=e.target.closest?e.target.closest(GLASS_LIT):null;
    if(_lit&&_lit!==g){ _lit.style.removeProperty("--mx"); _lit.style.removeProperty("--my"); _lit.classList.remove("lit"); _litRect=null; }
    if(_lit&&_lit!==g){ const o=_lit.querySelector(":scope>.glint"); if(o) o.classList.remove("on"); }
    if(_lit!==g){ _lit=g; _litRect=null; } if(!g) return;
    const r=_litRect||(_litRect=g.getBoundingClientRect()), x=(e.clientX-r.left)+"px", y=(e.clientY-r.top)+"px"; g.style.setProperty("--mx", x); g.style.setProperty("--my", y); g.classList.add("lit");
    // the edge's glint: lit toward the pointer, reaching far enough round a big panel that its nearest edge always catches some
    let gl=g.querySelector(":scope>.glint"); if(!gl){ gl=document.createElement("i"); gl.className="glint"; gl.setAttribute("aria-hidden", "true"); g.appendChild(gl); }
    gl.style.setProperty("--mx", x); gl.style.setProperty("--my", y); gl.style.setProperty("--gr", Math.round(Math.max(120, Math.max(r.width, r.height)*0.55))+"px"); gl.classList.add("on");
  }
  // a panel that moves (docks, floats, opens, makes room) slides and stretches from where it was to where it is
  function dkRects(){ const m={}; Object.keys(DK.els||{}).forEach(id=>{ const el=DK.els[id]; if(el&&el.isConnected&&el.getClientRects().length) m[id]=el.getBoundingClientRect(); }); return m; }
  function dkFlip(first){
    Object.keys(DK.els||{}).forEach(id=>{
      const el=DK.els[id]; if(!el||!el.isConnected||!el.getClientRects().length) return; const b=el.getBoundingClientRect(), a=first[id]; if(DK.from&&DK.from.id===id) return;
      if(!a){ el.animate([{ opacity:0, transform:"scale(.94)", filter:"blur(6px)" }, { opacity:1, transform:"none", filter:"none" }], { duration:420, easing:ease("spring") }); return; }
      const dx=a.left-b.left, dy=a.top-b.top, sx=a.width/Math.max(1,b.width), sy=a.height/Math.max(1,b.height);
      if(Math.abs(dx)<1&&Math.abs(dy)<1&&Math.abs(sx-1)<.01&&Math.abs(sy-1)<.01) return;
      // (the shape stretches on the spring; what is in it is softened while it moves, so nothing reads as stretched type)
      const soft=Math.min(3, 1+Math.abs(Math.log(sx*sy))*3);
      el.animate([{ transformOrigin:"0 0", transform:"translate("+dx+"px,"+dy+"px) scale("+sx+","+sy+")", filter:"blur("+soft.toFixed(1)+"px)", opacity:.82 },
        { offset:.55, filter:"blur(0px)", opacity:1 }, { transformOrigin:"0 0", transform:"none", filter:"blur(0px)", opacity:1 }], { duration:480, easing:ease("spring-soft") });
    });
    DK.from=null;
  }
  // ── the timeline's ends. it runs the full width under the side columns; its end dragged in past half a column tucks
  // that side (the column runs the full height and the timeline stops beside it), dragged back out it runs under again.
  // the end follows the hand up to the halfway point and the column follows the state, both easing when let go
  function dkTuckShow(){ const s=dkState(), root=$("dk-root"); if(!root) return;
    ["left", "right"].forEach(z=>{ const k=z==="left"?"l":"r", on=s.tuck[z]?1:0; root.style.setProperty("--dk-sk"+k, on); if(!DK.tuck||DK.tuck.z!==z) root.style.setProperty("--dk-tk"+k, on); }); }
  function dkTuckDown(e){
    if(e.button!==0) return; const z=e.currentTarget.dataset.side, root=$("dk-root"), w=(parseFloat(getComputedStyle(root).getPropertyValue(z==="left"?"--dk-lw":"--dk-rw"))||-8)+8; if(w<40) return;
    e.preventDefault(); e.stopPropagation(); try{ e.currentTarget.setPointerCapture(e.pointerId); }catch(x){} root.classList.add("tucking");
    DK.tuck={ z:z, w:w, R:root.getBoundingClientRect() };
    const move=ev=>{ const t=DK.tuck; if(!t) return; const d=z==="left"?ev.clientX-t.R.left-8:t.R.right-8-ev.clientX, f=Math.max(0, Math.min(1, d/t.w)), s=dkState(), on=f>=0.5;
      if(!!s.tuck[z]!==on){ s.tuck[z]=on; dkTuckShow(); }
      root.style.setProperty("--dk-tk"+(z==="left"?"l":"r"), on?1:f); };
    const up=ev=>{ e.target.removeEventListener("pointermove", move); e.target.removeEventListener("pointerup", up); e.target.removeEventListener("pointercancel", up);
      root.classList.remove("tucking"); DK.tuck=null; dkTuckShow(); dkKeep(); };
    e.target.addEventListener("pointermove", move); e.target.addEventListener("pointerup", up); e.target.addEventListener("pointercancel", up);
  }
  function dkLay(){                 // put every panel where the state says it is
    const edging=!!DK.drag&&DK.drag.kind==="edge"&&!DK.drag.store; if(!edging) dkFlowVarsDone(); dkOnce();
    if(PANEMAX&&PANEMAX.id) return;      // (the script has the whole screen: the panels are placed again when it gives it back)
    if(PEER.pane){ TRAIL.codeOn=PEER.pane==="script"; dkBarsDraw(); dkDrawn(); return; }
    // (a switch between the phone layout and the desktop's: the stage's room changes shape, so its view is put round the origin again)
    const cm=dkCompactMode(), was=document.documentElement.dataset.compact||""; { const r=document.documentElement; if(cm&&r.dataset.layout!=="detached"){ DKC.layoutWas=r.dataset.layout||""; r.dataset.layout="detached"; } else if(!cm&&DKC.layoutWas!=null){ r.dataset.layout=DKC.layoutWas; DKC.layoutWas=null; } }      // (a phone always floats its panels over the stage)
    if(was!==cm){ if(cm) document.documentElement.dataset.compact=cm; else delete document.documentElement.dataset.compact; if(DK.laidOnce) DK.recenter=true; try{ zoomApply("timeline"); zoomApply("script"); }catch(x){} } DK.laidOnce=true;
    if(cm){ DK.morph=false; DK.osFrom=null; dkLayCompact(cm); return; }
    { const tabs=$("dk-ctabs"); if(tabs) tabs.remove(); }
    const first=DK.morph&&MOTION_OK()?dkRects():null; DK.morph=false;
    if(first&&DK.osFrom) first[DK.osFrom.id]=DK.osFrom.r; DK.osFrom=null;      // (a panel back from its own window flies in from where that window was)
    const s=dkState(), root=$("dk-root"); if(!root||!DK.els.library) return; const R=root.getBoundingClientRect(); if(R.width<80||R.height<80) return;      // (not on screen: there is no room to size the panels to, and what is kept must not be squeezed for it)
    const had=document.activeElement, hadIn=had&&had.closest&&had.closest(".dk-pane")?{ el:had, a:had.selectionStart, b:had.selectionEnd, top:had.scrollTop, left:had.scrollLeft }:null;
    // a narrow window: the side columns give way (each in proportion, never under 120) so the stage keeps some room;
    // their sizes as set are kept for when there is room again, until one is resized (see dkDown)
    const on=z=>s.zones[z].some(id=>!s.hidden[id]), keep=DK_STAGE_KEEP, cap=v=>Math.min(Math.max(160, R.width*0.7), v), sides=(on("left")?cap(s.size.left):0)+(on("right")?cap(s.size.right):0), give=sides>0?Math.min(1, Math.max(0, R.width-keep)/sides):1;
    const bottomGive=on("bottom")&&s.size.bottom>0?Math.min(1, Math.max(0, R.height-200)/s.size.bottom):1;
    DK.zones.forEach(z=>{
      const zone=$("dk-"+z), shown=s.zones[z].filter(id=>!s.hidden[id]&&id!==DK.carry), across=z==="bottom", most=Math.max(160, (across?R.height:R.width)*0.7);
      s.size[z]=Math.max(140, s.size[z]); const size=Math.max(120, Math.round(Math.min(most, s.size[z])*(across?bottomGive:give)));
      // (a panel already in its place is left where it is: taking it out and putting it back would drop the caret and the scrolling in it)
      // (the gaps flowing open or shut while a panel is carried sit among the panels, each before the first panel at or past its place)
      const gaps=DK.gaps.filter(g=>g.zone===z), all=s.zones[z].filter(p=>p!==DK.carry), seq=[];
      shown.forEach(id=>{ gaps.forEach(g=>{ if(!g.placed&&g.at<=all.indexOf(id)){ g.placed=true; seq.push(g.el); } }); seq.push(DK.els[id]); });
      gaps.forEach(g=>{ if(!g.placed) seq.push(g.el); g.placed=false; });
      // (the zone already holding these panels in this order, with a gap between each two, is left as it is: a resize lays
      // the panels out on every step of the drag, and taking the gaps out and making them again each time is a layout of its own)
      const same=!gaps.length&&zone.children.length===seq.length*2-1&&seq.every((el,i)=>{ if(zone.children[i*2]!==el) return false; if(!i) return true; const sp=zone.children[i*2-1];
        return sp.classList.contains("dk-split")&&sp.dataset.a===seq[i-1].dataset.pane&&sp.dataset.b===el.dataset.pane; });
      if(!same){
        Array.from(zone.children).forEach(c=>{ if(c.classList.contains("dk-split")||(c.classList.contains("dk-gap")&&seq.indexOf(c)<0)) c.remove(); else if(c.classList.contains("dk-pane")&&shown.indexOf(c.dataset.pane)<0&&c.dataset.pane!==DK.carry) $("dk-hold").appendChild(c); });
        seq.forEach((el,i)=>{ if(zone.children[i]!==el) zone.insertBefore(el, zone.children[i]||null); });
      }
      shown.forEach(id=>{ const el=DK.els[id]; el.classList.remove("float"); dkPlace(el, "flex:"+(s.w[id]>0?s.w[id]:1)+" 1 0px;"); });
      if(!same) seq.forEach((el,i)=>{ if(!i) return; const sp=document.createElement("div"), a=seq[i-1].dataset.pane, b=el.dataset.pane; sp.className="dk-split";
        if(a&&b){ sp.dataset.a=a; sp.dataset.b=b; } else sp.classList.add("still"); zone.insertBefore(sp, el); });
      gaps.forEach(g=>{ const sp=g.el.previousElementSibling&&g.el.previousElementSibling.classList.contains("dk-split")?g.el.previousElementSibling:g.el.nextElementSibling;
        g.side=sp===g.el.previousElementSibling?"before":"after"; g.split=0;
        if(sp&&sp.classList.contains("dk-split")){ const r=sp.getBoundingClientRect(), cs=getComputedStyle(sp); g.split=across?r.width+parseFloat(cs.marginLeft)+parseFloat(cs.marginRight):r.height+parseFloat(cs.marginTop)+parseFloat(cs.marginBottom); } });
      const lit=seq.length>0||!!DK.zf[z]; if(DK.zf[z]) DK.zf[z].size=size;
      zone.style.display=lit?"":"none"; zone.style[across?"height":"width"]=size+"px";
      { const k=across?"--dk-bh":z==="left"?"--dk-lw":"--dk-rw", v=(lit?size:-8)+"px"; if(!edging) root.style.setProperty(k, v); else if(((DK.flowVars||{})[k]||root.style.getPropertyValue(k))!==v) dkEdgeVar(z, k, v, s); }      // (detached: what the stage keeps clear; an empty side leaves its 8 of gap)
      const edge=root.querySelector('.dk-split[data-split="'+z+'"]'); if(edge) edge.style.display=lit?"":"none";
    });
    dkTuckShow(); dkFlowApply(); dkBarsDraw();
    Object.keys(DK.panes).forEach(id=>{
      const el=DK.els[id], f=s.float[id];
      if(id===DK.carry){ if(f&&!f.os) dkFloatFit(f); const c=$("dk-carrier"); if(c&&el.parentNode!==c) dkMoveKeep(el, ()=>c.appendChild(el)); el.classList.remove("float"); return; }
      if(s.hidden[id]||(f&&f.os)||dkFrontOf(id)!==id){ if(el.parentNode!==$("dk-hold")) $("dk-hold").appendChild(el); return; } if(!f) return;
      if(f.os) return;
      dkFloatFit(f);
      el.classList.add("float"); dkPlace(el, "left:"+f.x+"px;top:"+f.y+"px;width:calc("+f.w+"px - var(--sq-l,0px) - var(--sq-r,0px));height:calc("+f.h+"px - var(--sq-t,0px) - var(--sq-b,0px));z-index:"+(f.z||20)+";"); if(el.parentNode!==$("dk-float")) $("dk-float").appendChild(el); });
    // a panel out in a window of its own: the app is asked for that window, and for it to go when the panel comes back
    const want={}; Object.keys(s.float).forEach(id=>{ if(s.float[id].os&&!s.hidden[id]) want[id]=1; });
    Object.keys(want).forEach(id=>{ if(PEER.win[id]) return; PEER.win[id]=1; paneWarm(id); paneShow(id); });
    Object.keys(PEER.win).forEach(id=>{ if(want[id]) return; delete PEER.win[id]; paneShut(id); });
    if(hadIn&&document.activeElement!==hadIn.el&&hadIn.el.isConnected&&hadIn.el.offsetParent){ hadIn.el.focus({ preventScroll:true }); try{ hadIn.el.setSelectionRange(hadIn.a, hadIn.b); }catch(x){} hadIn.el.scrollTop=hadIn.top; hadIn.el.scrollLeft=hadIn.left; }
    TRAIL.codeOn=!s.hidden.script; trailSwitch("trail-code-btn", TRAIL.codeOn); dkKeep(); dkDrawn(); dkCuts(); trailSwitch("tb-side", !s.hidden.library&&!s.float.library);
    if(first) dkFlip(first);
  }
  // a panel's place set anew, keeping its outline mask and the squeeze a resize is giving it: wiping the mask had every
  // panel masked again on each step of a drag (half the frames late) and, while the next mask decoded, drawn with none
  // (and a panel whose style nothing has touched since it was placed the same way is left alone: setting it again would have
  // the page work out every panel's style afresh on each step of a resize)
  function dkPlace(el, css){ if(el._placed===css&&el._placedText===el.style.cssText) return;
    const keep=["--cut-t","--cut-b","--sq-t","--sq-r","--sq-b","--sq-l"].map(k=>[k, el.style.getPropertyValue(k)]);
    el.style.cssText=css; keep.forEach(([k, v])=>{ if(v) el.style.setProperty(k, v); });
    el._placed=css; el._placedText=el.style.cssText; }
  // ── A SMALL SCREEN (a phone, the open or closed iphone duo, a window made small): the stage keeps the room and one
  // panel at a time shows in a sheet, under the stage when the screen is tall and beside it when it is wide, picked from
  // a row of tabs. tapping the open tab folds the sheet down to the tabs (when it is under the stage). where the panels
  // go on a big screen is kept as it was, and comes back when there is room again
  // the sheet (under the stage) rests at one of three heights: folded to its tabs, half the screen, or the whole screen under
  // the toolbar. dragged by its grabber it follows the finger and settles on the nearest when let go
  var DKC={ pick:null, detent:"half", kb:0, layoutWas:null };      // (var: the look is applied before this line has run)
  // (a touch screen takes the sheet sooner than a window on a desktop, which keeps its columns down to a smaller size)
  function dkCompactMode(){ if(PEER.pane) return ""; const w=window.innerWidth, h=window.innerHeight, touch=window.matchMedia&&matchMedia("(pointer:coarse)").matches; return w<720&&!(h<520&&w>h*1.2)?"tall":(h<520||w<(touch?960:800))?"wide":""; }      // (held sideways and short, even a narrow screen puts its panels at the side)
  function dkCompactIds(){ const s=dkState(); return Object.keys(DK.panes).filter(id=>!(s.float[id]&&s.float[id].os&&PEER.win[id])); }
  // ── THE PHONE. not the desktop's panels in a sheet: a project opens on the animation it was left at, with the timeline
  // always along the bottom; back goes to the project's animations and files, a list of its own that fills the screen;
  // what is tapped on the stage or the timeline gets its settings in a card over the timeline (the inspector), and with
  // nothing tapped there is no card; the script, the palette and the console each take the whole screen while in use
  var PH={ view:"edit", seg:"animations", insp:false, inspSig:"", shutSig:"", laid:null };
  function phListing(){ return PH.view==="list"||!trailNow(); }
  function dkCompactOpen(id){
    if(id==="library"||id==="animations"){ PH.view="list"; PH.seg=id; }
    else if(id==="timeline"){ PH.view="edit"; if(DKC.detent==="fold") DKC.detent="half"; }
    else if(id==="props"){ PH.view="edit"; PH.insp=true; PH.shutSig=""; }
    else { paneMax(id, true); return; }
    dkLay(); dkShown(id);
  }
  function dkCompactShut(id){
    if(id==="library"||id==="animations"){ PH.view="edit"; }
    else if(id==="timeline"){ if(dkCompactMode()==="tall") DKC.detent="fold"; }
    else if(id==="props"){ PH.insp=false; PH.shutSig=phSelSig(); }
    else { paneMax(id, false); return; }
    dkLay();
  }
  function dkCompactShown(id){ const l=phListing(); return id==="library"||id==="animations"?l&&PH.seg===id:id==="timeline"?!l:id==="props"?!l&&PH.insp:PANEMAX.id===id||id==="console"&&PANEMAX.con; }
  function dkCompactPick(id){ if(dkCompactShown(id)) dkCompactShut(id); else dkCompactOpen(id); }
  function dkDetent(d){ if(DKC.detent===d) return; DKC.detent=d; dkLay(); }
  // (what is picked, as one string: a new one brings the inspector up, the same one closed by hand keeps it down)
  function phSelSig(){ const x=ED.sel; if(!x||!/^(layer|clip|trail)$/.test(x.kind)) return ""; return x.kind+":"+(x.id||x.file||x.name||"")+":"+Object.keys(ED.keys||{}).join(","); }
  function phSel(){
    if(!dkCompactMode()) return; if(phListing()!==PH.laid){ requestAnimationFrame(()=>dkLay()); return; }
    if(PH.laid) return; const sig=phSelSig(); if(sig===PH.inspSig) return; PH.inspSig=sig;
    const want=!!sig&&sig!==PH.shutSig; if(want!==PH.insp){ PH.insp=want; requestAnimationFrame(()=>dkLay()); }
  }
  function edBack(){ if(dkCompactMode()&&!phListing()){ dkCompactOpen("animations"); return; }
    // (a picture or sound open, or another entity than the project's own: back to the project's own entity first)
    if(TRAIL.data&&(TRAIL.view||(TRAIL.entityOpen&&TRAIL.entityOpen!==TRAIL.home))){ fileClose(); TRAIL.entityOpen=null; TRAIL.fileSel=null; TRAIL.libShown=null; if(TRAIL.home){ edOpenLast(TRAIL.home); ED.sel={ kind:"entity", file:TRAIL.home }; } trailTree(); trailLibrary(); trailVars(); trailLanes(); return; }
    screenGo("home"); }
  // the project's animations and files, the whole screen: back to home, or on to the animation open
  function phList(on){
    let host=$("ph-list");
    if(!on){ if(host){ host.querySelectorAll(".ph-body>.dk-pane").forEach(el=>$("dk-hold").appendChild(el)); host.remove(); } return; }
    if(!host){ host=document.createElement("div"); host.id="ph-list"; host.className="ph-list";
      host.innerHTML='<div class="ph-head"><button type="button" class="tv-ic" data-k="home" title="Home"><svg viewBox="0 0 24 24" aria-hidden="true"><path d="M15 5l-7 7 7 7"/></svg></button><div class="ph-title"><b></b><span></span></div><button type="button" class="tv-ic" data-k="edit" title="Back to the animation"><svg viewBox="0 0 24 24" aria-hidden="true"><path d="M9 5l7 7-7 7"/></svg></button></div>'
        +'<div class="ph-seg"><button type="button" class="tv-seg" data-seg="animations">Animations</button><button type="button" class="tv-seg" data-seg="library">Files</button></div><div class="ph-body"></div>';
      host.addEventListener("click", e=>{ const b=e.target.closest(".ph-head button,.ph-seg button"); if(!b) return;
        if(b.dataset.k==="home") screenGo("home"); else if(b.dataset.k==="edit") dkCompactOpen("timeline"); else if(b.dataset.seg) dkCompactOpen(b.dataset.seg); });
      $("screen-trail").appendChild(host); }
    const d=TRAIL.data, now=trailNow();
    host.querySelector(".ph-title b").textContent=d&&d.path?String(d.path).split(/[\\/]/).pop().replace(/\.fraytools$/i, ""):"";
    host.querySelector(".ph-title span").textContent=now&&now.name?String(now.name).split("::").pop():"";
    host.querySelector('[data-k="edit"]').style.visibility=now?"":"hidden";
    host.querySelectorAll(".ph-seg button").forEach(b=>b.classList.toggle("on", b.dataset.seg===PH.seg));
    const body=host.querySelector(".ph-body"), el=DK.els[PH.seg]; body.querySelectorAll(":scope>.dk-pane").forEach(x=>{ if(x!==el) $("dk-hold").appendChild(x); });
    if(el&&el.parentNode!==body){ body.appendChild(el); } if(el) el.style.cssText="";
  }
  function dkLayCompact(cm){
    { const q=DK.lq; if(q){ DK.lq=null; DK.carry=null; if(DK.drag===q) DK.drag=null; document.body.classList.remove("dk-busy"); if(DK.flowRaf===-1) DK.flowRaf=0; dkLiquidEnd(q); } DK.gaps.forEach(g=>g.el.remove()); DK.gaps=[]; DK.zf={}; }      // (no drop is carried here: the panel is where it was, or where it was going)
    const s=dkState(), root=$("dk-root"); if(!root||!DK.els.library) return; const R=root.getBoundingClientRect(); if(R.width<80||R.height<80) return;
    const tall=cm==="tall", ids=dkCompactIds(), kb=tall?DKC.kb:0;
    { const t=$("dk-ctabs"); if(t) t.remove(); }
    // (every panel out of the columns and the floating windows, then each put where the phone wants it)
    DK.zones.forEach(q=>{ const zone=$("dk-"+q), edge=root.querySelector('.dk-split[data-split="'+q+'"]');
      Array.from(zone.children).forEach(c=>{ if(c.classList.contains("dk-pane")) $("dk-hold").appendChild(c); else c.remove(); });
      zone.style.display="none"; zone.style.width=zone.style.height=zone.style.bottom=zone.style.alignSelf=""; if(edge) edge.style.display="none";
      root.style.setProperty(q==="bottom"?"--dk-bh":q==="left"?"--dk-lw":"--dk-rw", "-8px"); });
    Object.keys(DK.panes).forEach(id=>{ const el=DK.els[id]; if(el.parentNode&&el.parentNode.id!=="dk-hold"&&!el.closest("#ph-list")){ el.classList.remove("float"); $("dk-hold").appendChild(el); } el.style.transform=""; });
    const barH=Math.round(($("screen-trail").querySelector(".tv-bar")||{ offsetHeight:52 }).offsetHeight);
    root.style.setProperty("--kb", kb+"px"); root.style.setProperty("--tv-bar-h", barH+"px"); root.style.setProperty("--ph-ih", "0px");
    PH.laid=phListing(); TRAIL.codeOn=false; trailSwitch("trail-code-btn", false); trailSwitch("tb-side", false);
    if(PH.laid){ phList(true); dkKeep(); dkDrawn(); return; }
    phList(false);
    // the timeline, always, along the bottom: folded to its transport, at half, or (held upright) the whole screen
    const bz=$("dk-bottom"), tl=DK.els.timeline, H=R.height-kb; if(tall) phStripMake(); phRailSync();
    if(tl&&ids.indexOf("timeline")>=0){ dkMoveKeep(tl, ()=>bz.appendChild(tl)); tl.style.cssText="flex:1 1 0px;"; bz.style.display="";
      const row=tl.querySelector(".tv-time-pane>.tv-row"), strip=tall&&$("ph-strip")?110:0, foldH=Math.ceil((row?row.getBoundingClientRect().height:52)+14)+strip, kept=(s.csize||{}).bottom, want=kept>0?kept:Math.round(H*(tall?0.4:0.44)), det=tall?DKC.detent:!(kept>0)&&stageOpen()?"fold":"half";      // (a stage held sideways starts with the timeline folded: the stage wants the width)
      const insp=tall&&PH.insp&&!!DK.els.props, size=det==="fold"?foldH:insp?(strip?foldH:Math.min(foldH+Math.round(96*Math.max(1, (ZOOM.timeline.v||100)/100)), Math.round(H*0.3))):det==="full"?Math.max(160, H-barH-4):DK.drag&&DK.drag.detents?Math.max(56, Math.min(H-56, want)):Math.max(Math.min(160, Math.round(H*0.4)), Math.min(H-barH-90, want));
      bz.style.height=size+"px"; bz.dataset.detent=tall?det:""; bz.classList.toggle("dk-full", tall&&size>H*0.6);
      root.style.setProperty("--dk-bh", size+"px"); const ed=root.querySelector('.dk-split[data-split="bottom"]'); if(ed) ed.style.display=""; }
    // the inspector: what is picked, over the timeline (held upright) or beside it
    const rz=$("dk-right"), pr=DK.els.props;
    if(PH.insp&&pr&&ids.indexOf("props")>=0){ dkMoveKeep(pr, ()=>rz.appendChild(pr)); pr.style.cssText="flex:1 1 0px;"; rz.style.display="";
      if(tall){ const bh=parseFloat(root.style.getPropertyValue("--dk-bh"))||0, room=H-bh-barH-40, ih=Math.max(120, Math.min(room, Math.round(H*0.42)));
        root.style.setProperty("--ph-ih-h", ih+"px"); root.style.setProperty("--ph-ih", (ih+8)+"px"); }
      else { const kept=(s.csize||{}).right, w=Math.round(Math.max(220, Math.min(R.width*0.5, kept>0?kept:R.width*0.36))); rz.style.width=w+"px"; root.style.setProperty("--dk-rw", w+"px");
        const ed=root.querySelector('.dk-split[data-split="right"]'); if(ed) ed.style.display=""; } }
    dkKeep(); dkDrawn(); dkCuts();
  }
  // ── A FINGER, NOT A POINTER. on a touch screen a long press does what a right click does (the menu of what is under it),
  // the keyboard coming up lifts the sheet onto it, and the script gets a row of the keys code needs that a phone's
  // keyboard hides
  const TOUCH={ timer:0, x:0, y:0, t:null, fired:false };
  function touchDown(e){
    if(e.pointerType!=="touch"||!e.isPrimary) return; clearTimeout(TOUCH.timer); TOUCH.fired=false;
    const t=e.target; if(!t||!t.closest||t.closest("input,textarea,select,#trail-lanes,.dk-split,#hx-keys")) return;
    TOUCH.x=e.clientX; TOUCH.y=e.clientY; TOUCH.t=t;
    TOUCH.timer=setTimeout(()=>{ TOUCH.fired=true; if(navigator.vibrate) navigator.vibrate(8); touchMenu(TOUCH.t, TOUCH.x, TOUCH.y); }, 480);
  }
  function touchMenu(t, x, y){ t.dispatchEvent(new MouseEvent("contextmenu", { bubbles:true, cancelable:true, clientX:x, clientY:y, button:2 })); }
  function touchMove(e){ if(e.pointerType==="touch"&&TOUCH.timer&&Math.hypot(e.clientX-TOUCH.x, e.clientY-TOUCH.y)>8){ clearTimeout(TOUCH.timer); TOUCH.timer=0; } }
  function touchUp(e){ if(e.pointerType!=="touch") return; clearTimeout(TOUCH.timer); TOUCH.timer=0; if(TOUCH.fired) TOUCH.upAt=performance.now(); }
  // (the tap that ends a long press is not also a click)
  window.addEventListener("click", e=>{ if(TOUCH.fired){ TOUCH.fired=false; if(performance.now()-(TOUCH.upAt||0)<500){ e.preventDefault(); e.stopPropagation(); } } }, true);
  window.addEventListener("pointerdown", touchDown, true); window.addEventListener("pointermove", touchMove, true);
  window.addEventListener("pointerup", touchUp, true); window.addEventListener("pointercancel", touchUp, true);
  // the keyboard: how much of the screen it covers, from the part of the page still in view
  if(window.visualViewport){ const kbSync=()=>{ const vv=window.visualViewport, kb=Math.max(0, Math.round(window.innerHeight-vv.height-vv.offsetTop)); const k=kb>80?kb:0; if(k!==DKC.kb){ DKC.kb=k; document.documentElement.style.setProperty("--kb-page", k+"px"); document.documentElement.classList.toggle("kb-up", !!k); if(dkCompactMode()) dkLay(); } };
    window.visualViewport.addEventListener("resize", kbSync); window.visualViewport.addEventListener("scroll", kbSync); }

  // ── THE TIMELINE UNDER A FINGER. a tap does what a click does (goes to that frame, picks the keyframe); a drag scrolls the
  // frames and the layers; a press held still picks up what is under it (a keyframe to move, a layer to reorder, a sweep
  // over frames) and, let go without moving, opens its menu. the ruler along the top scrubs at once
  function laneTouch(box, down){
    return e=>{
      if(e.pointerType!=="touch") return down(e);
      if(e.target.closest(".tv-ruler")||(e.target.closest(".tv-lane")&&e.target.closest(".tv-lane").querySelector(".tv-ruler"))){ LT.hold=true; return down(e); }
      const x0=e.clientX, y0=e.clientY, id=e.pointerId, target=e.target; let state="wait", moved=false;
      const tm=setTimeout(()=>{ if(state!=="wait") return; state="held"; LT.hold=true; if(navigator.vibrate) navigator.vibrate(8); down(e); }, 420);
      const mv=ev=>{ if(ev.pointerId!==id) return; if(Math.hypot(ev.clientX-x0, ev.clientY-y0)>8){ moved=true; if(state==="wait"){ state="scroll"; clearTimeout(tm); } } };
      const up=ev=>{ if(ev.pointerId!==id) return; clearTimeout(tm); window.removeEventListener("pointermove", mv, true); window.removeEventListener("pointerup", up, true); window.removeEventListener("pointercancel", up, true); LT.hold=false;
        if(ev.type==="pointercancel") return;
        if(state==="wait"){ down(e); const live=$("trail-lanes"); if(live&&live.onpointerup) live.onpointerup(ev); }      // (a tap: pressed and let go at once)
        else if(state==="held"&&!moved){ const live=$("trail-lanes"); if(live&&live.onpointerup) live.onpointerup(ev); touchMenu(target, x0, y0); } };
      window.addEventListener("pointermove", mv, true); window.addEventListener("pointerup", up, true); window.addEventListener("pointercancel", up, true);
    };
  }
  const LT={ hold:false };
  // (a finger that has picked something up keeps it: the lanes do not scroll away under it)
  document.addEventListener("touchmove", e=>{ if(LT.hold&&e.cancelable) e.preventDefault(); }, { passive:false });

  // ── THE KEYS CODE NEEDS, over the keyboard (a phone's script): each puts its text in where the caret is, as typing would
  const HXK=[["⇥","\t"],["{","{"],["}","}"],["(","("],[")",")"],["[","["],["]","]"],[";",";"],[":",":"],["=","="],[".","."],[",",","],["\"","\""],["'","'"],["+","+"],["-","-"],["*","*"],["/","/"],["<","<"],[">",">"],["!","!"],["&","&"],["|","|"],["_","_"]];
  function hxKeysMake(){
    if($("hx-keys")) return; const ed=$("trail-code"); if(!ed) return; const bar=document.createElement("div"); bar.id="hx-keys"; bar.className="hx-keys";
    bar.innerHTML='<div class="hx-keys-run"><button type="button" data-k="type" class="kbd" title="Type"><svg viewBox="0 0 24 24" aria-hidden="true"><rect x="2.5" y="6" width="19" height="12" rx="2.5"/><path d="M6 10h.01M9.5 10h.01M13 10h.01M16.5 10h.01M8 14h8"/></svg></button><span class="spacer"></span><button type="button" data-k="undo" title="Undo"><svg viewBox="0 0 24 24" aria-hidden="true"><path d="'+MENU_IC.undo+'"/></svg></button><button type="button" data-k="run" class="go">Run</button><button type="button" data-k="done">Done</button></div><div id="hx-sugg" class="hx-sugg"></div><div class="hx-keys-row">'
      +HXK.map(k=>'<button type="button" data-t="'+k[1].replace(/"/g, "&quot;")+'">'+k[0].replace(/</g, "&lt;").replace(/>/g, "&gt;")+'</button>').join("")+'</div>';
    // (a key pressed keeps the caret in the script: the press itself never takes the focus)
    bar.addEventListener("pointerdown", e=>{ if(e.target.closest("button")) e.preventDefault(); });
    bar.addEventListener("click", e=>{ const b=e.target.closest("button"); if(!b) return; const ta=$("trail-code-text");
      if(b.dataset.k==="run"){ trailCodeRun(); return; } if(b.dataset.k==="done"){ hxTyping(false); ta.blur(); return; } if(b.dataset.k==="type"){ hxTyping(!HX.typing); return; } if(b.dataset.k==="undo"){ ta.focus(); document.execCommand("undo"); return; }
      ta.focus(); if(!document.execCommand("insertText", false, b.dataset.t)){ ta.setRangeText(b.dataset.t, ta.selectionStart, ta.selectionEnd, "end"); ta.dispatchEvent(new Event("input", { bubbles:true })); } });
    ed.appendChild(bar);
  }

  // ── THE RAIL: the stage's tools for a thumb, lit as the toolbar's own are
  function phRailSync(){ const r=$("ph-rail"); if(!r) return; const on=(k, v)=>{ const b=r.querySelector('[data-r="'+k+'"]'); if(b) b.classList.toggle("on", !!v); };
    on("onion", TRAIL.onion); on("grid", TRAIL.grid); const st=stageOpen(), ln=st&&edCan("stagePieces"); if(!ln&&PH.line) PH.line=false;
    on("line", PH.line); on("tilt", PH.tilt);
    r.querySelectorAll("[data-st]").forEach(b=>{ b.style.display=(b.dataset.r==="line"?ln:st)?"":"none"; }); const u=r.querySelector('[data-r="undo"]'), hu=$("hist-undo"); if(u&&hu) u.disabled=hu.disabled; }

  // ── THE STRIP: the timeline, held upright, is a strip of the move's own frames, the one shown in the middle under the
  // playhead. a drag scrubs through them (a flick carries on and slows), a tap goes to the frame tapped; under the
  // pictures, a bar for each kind of box shows the frames it is out on
  var PHS={ gen:0, b:{}, pics:{}, key:"", off:null, v:0, anim:0, soon:0, last:0 };
  var PHS_PITCH=58, PHS_W=50, PHS_H=62;
  function phStripMake(){
    if($("ph-strip")) return; const tl=DK.els.timeline, row=tl&&tl.querySelector(".tv-time-pane>.tv-row"); if(!row) return;
    const host=document.createElement("div"); host.id="ph-strip"; host.className="ph-strip"; host.innerHTML="<canvas></canvas>"; row.after(host);
    host.addEventListener("pointerdown", phStripDown);
  }
  function phStripSoon(){ if(PHS&&!PHS.soon) PHS.soon=requestAnimationFrame(()=>{ PHS.soon=0; phStripDraw(); phPipDraw(); if(document.documentElement.dataset.compact) phRailSync(); }); }
  // (the script on a phone has the move beside it: the stage round the fighter, small, in a corner of the code; drawn again
  // whenever the stage is, so a Run or a number dragged shows there at once. a tap on it goes back to the stage)
  function phPipDraw(){
    let pip=$("ph-pip"); const host=$("code-max"); if(!host||PANEMAX.id!=="script"||!dkCompactMode()){ if(pip) pip.remove(); return; }
    if(!pip){ pip=document.createElement("canvas"); pip.id="ph-pip"; pip.className="ph-pip glass-float"; pip.title="Back to the stage"; pip.onclick=()=>paneMax("script", false); host.appendChild(pip); }
    const cv=$("trail-stage"), g=TRAIL.geo; if(!cv||!g||!cv.width) return; const dpr=window.devicePixelRatio||1, W=140, H=160; if(pip.width!==W*dpr){ pip.width=W*dpr; pip.height=H*dpr; }
    const now=trailNow(), move=now&&now.move, B=move&&phStripBounds(move), b=B&&B.per[Math.min(TRAIL.frame, move.total)-1];      // (round the fighter as this frame draws it)
    const cx=b?(b.x0+b.x1)/2:0, cy=b?(b.y0+b.y1)/2:-40, wx=Math.max(90, b?(b.x1-b.x0)*1.6:150, b?(b.y1-b.y0)*1.6*W/H:0), wy=wx*H/W, k=cv.width/(cv.clientWidth||1), sx=(g.ox+(cx-wx/2)*g.Z)*k, sy=(g.oy+(cy-wy/2)*g.Z)*k, x=pip.getContext("2d"); x.imageSmoothingEnabled=true; x.clearRect(0, 0, pip.width, pip.height);
    x.drawImage(cv, sx, sy, wx*g.Z*k, wy*g.Z*k, 0, 0, pip.width, pip.height);
  }
  // (each frame's own pictures, centred, all at the one scale that fits the largest of them: the fighter fills the picture
  // and keeps its size from frame to frame)
  function phStripBounds(move){
    const k=move.name+"|"+PHS.gen; if(PHS.b.k===k) return PHS.b.v; const per=[], most={ w:1, h:1 };
    (move.frames||[]).forEach((list, f)=>{ const b={ x0:1e9, y0:1e9, x1:-1e9, y1:-1e9 };
      list.forEach(i=>{ const s=move.syms[i], im=TRAIL.imgs[s.img]; if(!im||!im.naturalWidth) return; const r=s.rot*Math.PI/180, o=phInk(im), u0=o[0]*s.sx, v0=o[1]*s.sy, u1=o[2]*s.sx, v1=o[3]*s.sy;
        [[u0,v0],[u1,v0],[u1,v1],[u0,v1]].forEach(p=>{ const x=s.x+p[0]*Math.cos(r)-p[1]*Math.sin(r), y=s.y+p[0]*Math.sin(r)+p[1]*Math.cos(r); b.x0=Math.min(b.x0, x); b.y0=Math.min(b.y0, y); b.x1=Math.max(b.x1, x); b.y1=Math.max(b.y1, y); }); });
      if(b.x0<=b.x1){ per[f]=b; most.w=Math.max(most.w, b.x1-b.x0); most.h=Math.max(most.h, b.y1-b.y0); } });
    const v={ per:per, Z:Math.min((PHS_W-8)/most.w, (PHS_H-8)/most.h) }; PHS.b={ k:k, v:v }; return v;
  }
  // (where a picture has anything drawn: its clear margin is left out)
  var PH_INK=new WeakMap();
  function phInk(im){
    let o=PH_INK.get(im); if(o) return o; const w=im.naturalWidth, h=im.naturalHeight; o=[0, 0, w, h];
    try{ const c=document.createElement("canvas"); c.width=w; c.height=h; const g=c.getContext("2d", { willReadFrequently:true }); g.drawImage(im, 0, 0); const px=g.getImageData(0, 0, w, h).data;
      let x0=w, y0=h, x1=-1, y1=-1; for(let y=0; y<h; y++) for(let x=0; x<w; x++) if(px[(y*w+x)*4+3]>8){ if(x<x0) x0=x; if(x>x1) x1=x; if(y<y0) y0=y; if(y>y1) y1=y; }
      if(x1>=0) o=[x0, y0, x1+1, y1+1]; }catch(x){}
    PH_INK.set(im, o); return o;
  }
  function phStripPic(move, f, dpr){
    const key=move.name+"|"+PHS.gen+"|"+dpr; if(PHS.key!==key){ PHS.key=key; PHS.pics={}; } if(PHS.pics[f]) return PHS.pics[f];
    const B=phStripBounds(move), b=B.per[f], Z=B.Z, c=document.createElement("canvas"); c.width=PHS_W*dpr; c.height=PHS_H*dpr; if(!b) return PHS.pics[f]=c;
    const g=c.getContext("2d"); g.imageSmoothingEnabled=true; g.imageSmoothingQuality="high";
    trailPose(g, move, f, Z, (PHS_W-(b.x1-b.x0)*Z)/2-b.x0*Z, (PHS_H-(b.y1-b.y0)*Z)/2-b.y0*Z, dpr, 1); return PHS.pics[f]=c;
  }
  // the kinds of box the move has, with the frames each is out on and the colour its layers are drawn in
  function phStripKinds(move){
    const by={}; (move.layers||[]).forEach(l=>{ if(l.type!=="COLLISION_BOX"||l.hidden) return; const k=l.kind||l.type; if(!by[k]) by[k]={ hue:"rgb("+edHue(l)+")", on:[] };
      for(let f=0; f<move.total; f++) if(!by[k].on[f]&&edSymAt(l, f)) by[k].on[f]=1; });
    return Object.keys(by).filter(k=>by[k].on.length).sort((a, b)=>(b==="HIT_BOX")-(a==="HIT_BOX")).slice(0, 3).map(k=>by[k]);
  }
  function phStripDraw(){
    const host=$("ph-strip"); if(!host||!host.offsetParent) return; const cv=host.firstChild, now=trailNow(), move=now&&now.move, dpr=window.devicePixelRatio||1, W=host.clientWidth, H=host.clientHeight;
    if(cv.width!==Math.round(W*dpr)||cv.height!==Math.round(H*dpr)){ cv.width=Math.round(W*dpr); cv.height=Math.round(H*dpr); }
    const ctx=cv.getContext("2d"); ctx.setTransform(dpr, 0, 0, dpr, 0, 0); ctx.clearRect(0, 0, W, H); if(!move||!move.total) return;
    const css=getComputedStyle(document.documentElement), clay=css.getPropertyValue("--clay").trim()||"#D97757", fill=css.getPropertyValue("--fill").trim()||"rgba(255,255,255,.08)";
    const c=PHS.off!=null?PHS.off:Math.min(TRAIL.frame, move.total)-1, cur=Math.round(c), mid=W/2, top=6;
    const from=Math.max(0, Math.floor(c-mid/PHS_PITCH)-1), to=Math.min(move.total-1, Math.ceil(c+mid/PHS_PITCH)+1);
    for(let f=from; f<=to; f++){ const x=mid+(f-c)*PHS_PITCH-PHS_W/2, d=Math.abs(f-c);
      ctx.globalAlpha=Math.max(.45, 1-d*.09); ctx.fillStyle=fill; ctx.beginPath(); ctx.roundRect(x, top, PHS_W, PHS_H, 10); ctx.fill();
      ctx.save(); ctx.beginPath(); ctx.roundRect(x, top, PHS_W, PHS_H, 10); ctx.clip(); ctx.drawImage(phStripPic(move, f, dpr), x, top, PHS_W, PHS_H); ctx.restore();
      if(f===cur){ ctx.globalAlpha=1; ctx.strokeStyle=clay; ctx.lineWidth=2.5; ctx.beginPath(); ctx.roundRect(x-1, top-1, PHS_W+2, PHS_H+2, 11); ctx.stroke(); } }
    ctx.globalAlpha=1; const kinds=phStripKinds(move), y0=top+PHS_H+8;
    kinds.forEach((k, i)=>{ const y=y0+i*8; ctx.fillStyle=fill; ctx.fillRect(0, y+2, W, 1);
      ctx.fillStyle=k.hue; for(let f=from; f<=to; f++){ if(!k.on[f]) continue; let g=f; while(g<to&&k.on[g+1]) g++;
        const x=mid+(f-c)*PHS_PITCH-PHS_PITCH/2, x1=mid+(g-c)*PHS_PITCH+PHS_PITCH/2; ctx.beginPath(); ctx.roundRect(x+2, y, x1-x-4, 5, 2.5); ctx.fill(); f=g; } });
    ctx.fillStyle=clay; ctx.fillRect(mid-1, top+PHS_H+3, 2, H-top-PHS_H-3);      // (the playhead, under the frame it is on)
  }
  // (each frame passed under a finger ticks, harder where a keyframe starts)
  function phStripGo(move, f){ const fr=Math.max(1, Math.min(move.total, f+1)); if(fr===TRAIL.frame) return phStripSoon();
    if(navigator.vibrate) navigator.vibrate((move.layers||[]).some(l=>(l.keyframes||[]).some(k=>k.start===fr-1))?12:3); trailSeek(fr); }
  function phStripDown(e){
    const now=trailNow(), move=now&&now.move; if(!move||e.button) return; e.preventDefault(); cancelAnimationFrame(PHS.anim); if(TRAIL.playing) trailPlay();
    const host=e.currentTarget, x0=e.clientX, c0=Math.min(TRAIL.frame, move.total)-1, id=e.pointerId; let moved=false, last=[[performance.now(), x0]];
    try{ host.setPointerCapture(id); }catch(x){}
    const mv=ev=>{ if(ev.pointerId!==id) return; const dx=ev.clientX-x0; if(!moved&&Math.abs(dx)<5) return; moved=true;
      last.push([performance.now(), ev.clientX]); if(last.length>6) last.shift();
      PHS.off=Math.max(0, Math.min(move.total-1, c0-dx/PHS_PITCH)); phStripGo(move, Math.round(PHS.off)); };
    const up=ev=>{ if(ev.pointerId!==id) return; host.removeEventListener("pointermove", mv); host.removeEventListener("pointerup", up); host.removeEventListener("pointercancel", up);
      if(!moved){ const r=host.getBoundingClientRect(); PHS.off=null; phStripGo(move, Math.round(c0+(ev.clientX-r.left-r.width/2)/PHS_PITCH)); return; }
      const a=last[0], b=last[last.length-1], dt=Math.max(1, b[0]-a[0]); let v=-(b[1]-a[1])/dt/PHS_PITCH, t=performance.now();     // (frames a millisecond)
      const fly=now2=>{ const step=now2-t; t=now2; PHS.off=Math.max(0, Math.min(move.total-1, PHS.off+v*step)); v*=Math.pow(0.94, step/16);
        if(Math.abs(v)<0.0015||PHS.off<=0||PHS.off>=move.total-1){ const f=Math.round(PHS.off); PHS.off=null; phStripGo(move, f); return phStripSoon(); }
        phStripGo(move, Math.round(PHS.off)); PHS.anim=requestAnimationFrame(fly); };
      if(Math.abs(v)>0.004) PHS.anim=requestAnimationFrame(fly); else { const f=Math.round(PHS.off); PHS.off=null; phStripGo(move, f); phStripSoon(); } };
    host.addEventListener("pointermove", mv); host.addEventListener("pointerup", up); host.addEventListener("pointercancel", up);
  }

  // ── PRECISION UNDER A THUMB. a finger covers more than the pixel it means, so on a phone: a magnifier rides beside the
  // finger while it drags on the stage; where a hit sends is a dial turned round; what is picked moves a pixel at a time
  // by arrows or at a quarter of the finger's speed on a pad; and a number is changed by dragging it sideways (two taps
  // to type it)
  function phDialSvg(a){
    const r=(+a||0)*Math.PI/180, ex=66+50*Math.cos(r), ey=66-50*Math.sin(r), big=((+a||0)%360+360)%360>180?1:0, wx=66+52*Math.cos(r), wy=66-52*Math.sin(r);
    return '<svg viewBox="0 0 132 132" aria-hidden="true"><circle class="bg" cx="66" cy="66" r="58"/><path class="tk" d="M66 10v8M66 114v8M10 66h8M114 66h8"/>'
      +'<path class="wedge" d="M66 66 L118 66 A52 52 0 '+big+' 0 '+wx.toFixed(1)+' '+wy.toFixed(1)+' Z"/><path class="needle" d="M66 66 L'+ex.toFixed(1)+' '+ey.toFixed(1)+'"/>'
      +'<circle class="knob" cx="'+ex.toFixed(1)+'" cy="'+ey.toFixed(1)+'" r="9"/><text x="66" y="84" text-anchor="middle">'+(Math.round(+a||0))+'°</text></svg>';
  }
  function phDialHtml(layer, a){ return "<div class='ph-dial' data-layer=\""+trailEsc(layer).replace(/"/g, "&quot;")+"\" title='Where the hit sends'>"+phDialSvg(a)+"</div>"; }
  document.addEventListener("pointerdown", e=>{
    const dial=e.target.closest&&e.target.closest(".ph-dial"); if(!dial||e.button) return; e.preventDefault();
    const now=trailNow(), l=now&&now.move&&edLayerOf(now, dial.dataset.layer), name=now&&String(now.name).split("::").pop(); if(!l) return;
    const r=dial.getBoundingClientRect(), cx=r.left+r.width/2, cy=r.top+r.height/2; let moved=false, last=null; try{ dial.setPointerCapture(e.pointerId); }catch(x){}
    const go=ev=>{ const at=edHitFind(now.move, name, l); if(!at||!at.hit) return; let a=Math.round(((Math.atan2(-(ev.clientY-cy), ev.clientX-cx)*180/Math.PI)%360+360)%360)%360;
      if(a===last) return; if(last!=null&&navigator.vibrate&&Math.floor(a/15)!==Math.floor(last/15)) navigator.vibrate(a%90===0?12:4); last=a; moved=true;
      edHitWrite(at, { angle:String(a) }, true); dial.innerHTML=phDialSvg(a); };
    go(e); dial.onpointermove=go;
    dial.onpointerup=dial.onpointercancel=()=>{ dial.onpointermove=null; if(moved){ trailSaveShow(); peerSoon(); trailVars(); if(TRAIL.codeOn) trailCodeFill(); } };
  });
  function phNudgeHtml(kid){ const id=trailEsc(kid).replace(/"/g, "&quot;"), arrow=(d, p, t)=>"<button type='button' class='tv-ic' data-d='"+d+"' title='"+t+"'><svg viewBox='0 0 24 24' aria-hidden='true'><path d='"+p+"'/></svg></button>";
    return "<div class='ph-nudge' data-key=\""+id+"\"><div class='ph-pad' title='Fine Nudge'></div><div class='ph-arrows'><i></i>"+arrow("0,-1", "M6 15l6-6 6 6", "Up a pixel")+"<i></i>"
      +arrow("-1,0", "M15 6l-6 6 6 6", "Left a pixel")+"<i class='px'>1px</i>"+arrow("1,0", "M9 6l6 6-6 6", "Right a pixel")+"<i></i>"+arrow("0,1", "M6 9l6 6 6-6", "Down a pixel")+"<i></i></div></div>"; }
  document.addEventListener("click", e=>{ const b=e.target.closest&&e.target.closest(".ph-nudge [data-d]"); if(!b) return; const s=edKeySym(b.closest(".ph-nudge").dataset.key); if(!s) return;
    const d=b.dataset.d.split(",").map(Number); edSet("symbols", s, { x:Math.round(((s.x||0)+d[0])*100)/100, y:Math.round(((s.y||0)+d[1])*100)/100 }); });
  document.addEventListener("pointerdown", e=>{
    const pad=e.target.closest&&e.target.closest(".ph-pad"); if(!pad||e.button) return; e.preventDefault(); const s=edKeySym(pad.closest(".ph-nudge").dataset.key), g=TRAIL.geo; if(!s||!g) return;
    const x0=e.clientX, y0=e.clientY, was=[s.x||0, s.y||0]; let moved=false, at=was.join(); try{ pad.setPointerCapture(e.pointerId); }catch(x){} pad.classList.add("on");
    pad.onpointermove=ev=>{ const x=Math.round(was[0]+(ev.clientX-x0)/4/g.Z), y=Math.round(was[1]+(ev.clientY-y0)/4/g.Z), k=x+","+y; if(k===at) return; at=k; moved=true;
      if(navigator.vibrate) navigator.vibrate(3); edSet("symbols", s, { x:x, y:y }, true); };
    pad.onpointerup=pad.onpointercancel=()=>{ pad.onpointermove=null; pad.classList.remove("on"); if(moved){ TRAIL.sims={}; trailDraw(); } };
  });
  // a number in the inspector dragged sideways: its step at a time, and the stage keeps up. a tap alone does nothing, two
  // bring up the keyboard
  const PHN={ tap:0, el:null };
  document.addEventListener("pointerdown", e=>{
    if(e.pointerType==="mouse"||!dkCompactMode()) return; const inp=e.target.closest&&e.target.closest("#trail-ins input[type=number]"); if(!inp||inp.disabled||document.activeElement===inp) return;
    e.preventDefault(); const handler=inp.getAttribute("onchange"), step=+inp.step>0?+inp.step:1, v0=+inp.value||0, x0=e.clientX, y0=e.clientY, id=e.pointerId; let mode="", last=v0;
    const find=()=>Array.from(document.querySelectorAll("#trail-ins input[type=number]")).find(x=>x.getAttribute("onchange")===handler);
    const mv=ev=>{ if(ev.pointerId!==id) return; const dx=ev.clientX-x0, dy=ev.clientY-y0;
      if(!mode){ if(Math.abs(dx)>6&&Math.abs(dx)>Math.abs(dy)) mode="scrub"; else if(Math.abs(dy)>6){ mode="scroll"; return; } else return; }
      if(mode!=="scrub") return; const n=Math.round(dx/10), v=Math.round((v0+n*step)*1000)/1000; if(v===last) return; last=v; const el=find(); if(!el) return;
      if(navigator.vibrate) navigator.vibrate(3); el.value=v; el.classList.add("scrub"); el.dispatchEvent(new Event("change", { bubbles:true })); const el2=find(); if(el2) el2.classList.add("scrub"); };
    const up=ev=>{ if(ev.pointerId!==id) return; window.removeEventListener("pointermove", mv, true); window.removeEventListener("pointerup", up, true); window.removeEventListener("pointercancel", up, true);
      const el=find(); if(el) el.classList.remove("scrub"); if(mode||ev.type==="pointercancel") return;
      const t=performance.now(); if(PHN.el===handler&&t-PHN.tap<400){ PHN.el=null; if(el){ el.focus(); el.select(); } } else { PHN.el=handler; PHN.tap=t; if(el){ el.classList.add("scrub"); setTimeout(()=>el.classList.remove("scrub"), 160); } } };
    window.addEventListener("pointermove", mv, true); window.addEventListener("pointerup", up, true); window.addEventListener("pointercancel", up, true);
  }, true);
  // the magnifier: the stage round the finger, three times over, with where it is in the animation's own units
  const LOUPE={ el:null, at:null, raf:0 };
  function phLoupe(e){
    const cv=$("trail-stage"), g=TRAIL.geo; if(!cv||!g) return; let el=LOUPE.el; if(!el){ el=LOUPE.el=document.createElement("div"); el.className="ph-loupe"; el.innerHTML="<canvas></canvas><b></b>"; document.body.appendChild(el); }
    LOUPE.at=[e.clientX, e.clientY]; if(LOUPE.raf) return;
    LOUPE.raf=requestAnimationFrame(()=>{ LOUPE.raf=0; const r=cv.getBoundingClientRect(), dpr=window.devicePixelRatio||1, S=128, K=3, px=LOUPE.at[0]-r.left, py=LOUPE.at[1]-r.top, c=el.firstChild;
      if(c.width!==S*dpr){ c.width=c.height=S*dpr; } const x=c.getContext("2d"); x.imageSmoothingEnabled=false; x.setTransform(1, 0, 0, 1, 0, 0); x.clearRect(0, 0, c.width, c.height);
      const sw=S/K; x.drawImage(cv, (px-sw/2)*dpr*(cv.width/(r.width*dpr)), (py-sw/2)*dpr*(cv.height/(r.height*dpr)), sw*dpr*(cv.width/(r.width*dpr)), sw*dpr*(cv.height/(r.height*dpr)), 0, 0, S*dpr, S*dpr);
      x.strokeStyle="rgba(255,255,255,.9)"; x.lineWidth=dpr; x.beginPath(); x.moveTo(S*dpr/2, 0); x.lineTo(S*dpr/2, S*dpr); x.moveTo(0, S*dpr/2); x.lineTo(S*dpr, S*dpr/2); x.stroke();
      el.lastChild.textContent="x "+Math.round((px-g.ox)/g.Z)+" · y "+Math.round((py-g.oy)/g.Z);
      const up=LOUPE.at[1]-S-70>8; el.style.left=Math.max(8, Math.min(window.innerWidth-S-8, LOUPE.at[0]-S/2))+"px"; el.style.top=(up?LOUPE.at[1]-S-70:LOUPE.at[1]+60)+"px"; el.classList.add("on"); });
  }
  function phLoupeOff(){ if(LOUPE.el) LOUPE.el.classList.remove("on"); }
  window.addEventListener("pointermove", e=>{ if(e.pointerType!=="touch"||!dkCompactMode()) return; const cv=$("trail-stage"); if(cv&&cv.onpointermove&&cv.hasPointerCapture&&cv.hasPointerCapture(e.pointerId)) phLoupe(e); }, true);
  window.addEventListener("pointerup", phLoupeOff, true); window.addEventListener("pointercancel", phLoupeOff, true);

  // ── CODE ON A PHONE. a name is found by its initials as well as by what it starts with (`gcn` is getContent); the
  // suggestions are a strip over the keyboard; the script's own functions are a row of chips to jump by; and the keyboard
  // stays down until it is asked for, so a tap does what a phone can do better than typing: a number tapped is dragged
  // sideways, true and false flip, the name of something in the project is picked from the project's own list, and any
  // other line is picked whole (twice: its block) for a bar that moves, copies, comments or deletes it
  function hxMatch(name, word){
    if(!word) return { rank:0, at:[] }; const n=name.toLowerCase(), w=word.toLowerCase(), i=n.indexOf(w), run=k=>Array.from({ length:w.length }, (_, j)=>k+j);
    if(i===0) return { rank:0, at:run(0) }; if(i>0) return { rank:2, at:run(i) };
    if(n[0]!==w[0]) return null; const up=c=>c>="A"&&c<="Z", hump=k=>k===0||name[k-1]==="_"||up(name[k])&&(!up(name[k-1])||k+1<name.length&&!up(name[k+1]))||/\d/.test(name[k])&&!/\d/.test(name[k-1]);
    const walk=only=>{ const at=[0]; let k=1; for(let j=1; j<w.length; j++){ while(k<n.length&&(n[k]!==w[j]||only&&!hump(k))) k++; if(k>=n.length) return null; at.push(k); k++; } return at; };
    const ini=walk(true); if(ini) return { rank:1, at:ini };      // (every letter the start of a part of the name: the initials)
    const any=walk(false); return any?{ rank:3, at:any }:null;
  }
  function hxSuggDraw(){
    const box=$("hx-sugg"), P=HX.pop; if(!box||!dkCompactMode()||!box.parentNode.offsetParent||!HX.typing) return false; const bold=(n, at)=>Array.from(n).map((c, i)=>(at||[]).indexOf(i)>=0?"<b>"+trailEsc(c)+"</b>":trailEsc(c)).join("");
    box.innerHTML=P.items.slice(0, 16).map((x, i)=>'<button type="button" class="'+(i===P.sel?"on":"")+'" data-i="'+i+'">'+bold(x.n, x.hit)+(x.fn?"()":"")+'</button>').join("");
    box.scrollLeft=0; return true;
  }
  document.addEventListener("pointerdown", e=>{ if(e.target.closest&&e.target.closest("#hx-sugg button")) e.preventDefault(); }, true);
  document.addEventListener("click", e=>{ const b=e.target.closest&&e.target.closest("#hx-sugg button"); if(b) hxPopPick(+b.dataset.i); });
  // the functions, as chips: the one the caret is in lit, a tap goes to it
  function hxFnsMake(){ if($("hx-fns")) return; const ed=$("hx-ed"); if(!ed) return; const r=document.createElement("div"); r.id="hx-fns"; r.className="hx-fns"; ed.before(r);
    r.addEventListener("click", e=>{ const b=e.target.closest("button"); if(!b) return; hxGoLine(+b.dataset.line); hxFnsSoon(); }); }
  function hxFnsSoon(){ if(!HX.fnsT) HX.fnsT=requestAnimationFrame(()=>{ HX.fnsT=0; hxFnsDraw(); }); }
  function hxFnsDraw(){
    const r=$("hx-fns"); if(!r||!r.offsetParent) return; const loc=hxLocals(), fns=Object.keys(loc).map(k=>loc[k]).filter(x=>x.k==="f").sort((a, b)=>a.line-b.line), ta=hxEls().ta, line=hxLineOf(HX.src||"", ta.selectionStart);
    let on=-1; fns.forEach((f, i)=>{ if(f.line<=line) on=i; });
    const key=fns.map(f=>f.n+":"+f.line).join(",")+"|"+on; if(r._key===key) return; r._key=key;
    r.innerHTML=fns.map((f, i)=>'<button type="button" class="'+(i===on?"on":"")+'" data-line="'+f.line+'">'+trailEsc(f.n)+'</button>').join("");
    const lit=r.querySelector(".on"); if(lit) lit.scrollIntoView({ block:"nearest", inline:"nearest" });
  }
  // typing or not: the keyboard comes up only for it
  function hxPhone(){ return dkCompactMode()&&!!window.matchMedia&&matchMedia("(pointer:coarse)").matches; }
  function hxTyping(on){
    const ta=hxEls().ta; if(!ta) return; HX.typing=!!on||!hxPhone(); ta.inputMode=HX.typing?"text":"none"; document.documentElement.classList.toggle("hx-typing", HX.typing);
    const k=$("hx-keys"); if(k) k.querySelector('[data-k="type"]').classList.toggle("on", HX.typing); hxActsShut();
    if(on&&!ta.readOnly){ ta.blur(); ta.focus(); }      // (focused again, the keyboard the field now asks for comes up)
  }
  // the project's own names: every file it gives an id, and what its manifest lists
  function hxIds(){
    const d=TRAIL.data||{}, out={}; (d.files||[]).forEach(f=>{ if(f.id&&!out[f.id]) out[f.id]=f.kind||""; });
    let m=null; try{ m=JSON.parse(d.manifestText||"null"); }catch(x){} ((m&&m.content)||[]).forEach(c=>{ if(c&&c.id&&!out[c.id]) out[c.id]=String(c.type||"").toLowerCase(); }); return out;
  }
  function hxTapAt(ta, at){
    const toks=HX.lex?HX.lex.toks:[], t=toks.find(q=>at>=q.s&&at<=q.e&&q.t!=="com"); if(!t) return hxPickLine(ta, at);
    if(t.t==="num"&&/^[0-9.]+$/.test(t.v)) return hxScrub(ta, t);
    if(t.t==="kw"&&(t.v==="true"||t.v==="false")){ hxPut(ta, t.s, t.e, t.v==="true"?"false":"true"); hxInput(); trailCodeNote(); ta.setSelectionRange(t.s, t.s); return; }
    if(t.t==="str"){ const v=t.v.slice(1, -1), ids=hxIds(); if(ids[v]!==undefined) return hxIdsPick(ta, t, ids); }
    hxPickLine(ta, at);
  }
  // a line picked whole; picked again, the block it opens or is in
  function hxPickLine(ta, at){
    const src=ta.value, ls=src.lastIndexOf("\n", at-1)+1, le=(src.indexOf("\n", at)+1||src.length+1)-1, a=ls+(/^\s*/.exec(src.slice(ls, le))[0].length);
    if(ta.selectionStart===a&&ta.selectionEnd===le&&le>a||HX.acts&&HX.acts.block&&at>=ta.selectionStart&&at<=ta.selectionEnd){ const b=hxBlockAt(src, a, le); if(b){ ta.setSelectionRange(b[0], b[1]); hxActs(ta, true); return; } }
    if(le<=a){ ta.setSelectionRange(at, at); hxActsShut(); return; } ta.setSelectionRange(a, le); hxActs(ta, false);
  }
  function hxBlockAt(src, a, le){      // (the braces the line opens, or else the ones round it: from its own line to the line its close is on)
    let open=src.lastIndexOf("{", le-1)>=a?src.lastIndexOf("{", le-1):-1;
    if(open<0){ let d=0; for(let k=a-1; k>=0; k--){ const c=src[k]; if(c==="}") d++; else if(c==="{"){ if(!d){ open=k; break; } d--; } } if(open<0) return null; }
    let d=0, close=-1; for(let k=open; k<src.length; k++){ const c=src[k]; if(c==="{") d++; else if(c==="}"){ d--; if(!d){ close=k; break; } } } if(close<0) return null;
    const ls=src.lastIndexOf("\n", open-1)+1; return [ls+(/^\s*/.exec(src.slice(ls))[0].length), close+1];
  }
  function hxActs(ta, block){
    HX.acts={ block:block }; let bar=$("hx-acts"); if(!bar){ bar=document.createElement("div"); bar.id="hx-acts"; bar.className="hx-acts glass-float";
      bar.innerHTML=[["up","M6 15l6-6 6 6","Up"],["down","M6 9l6 6 6-6","Down"],["dup","","Duplicate"],["com","","Comment"],["del","","Delete"]].map(x=>'<button type="button" data-a="'+x[0]+'" title="'+x[2]+'">'+(x[1]?'<svg viewBox="0 0 24 24" aria-hidden="true"><path d="'+x[1]+'"/></svg>':x[2])+'</button>').join("");
      bar.addEventListener("pointerdown", e=>e.preventDefault()); bar.addEventListener("click", e=>{ const b=e.target.closest("button"); if(b) hxLines(b.dataset.a); }); document.body.appendChild(bar); }
    requestAnimationFrame(()=>{ const r=ta.getBoundingClientRect(), y=r.top+hxLineOf(ta.value, ta.selectionStart)*HX.LH-ta.scrollTop-HX.LH; bar.style.left=Math.max(8, r.left+(r.width-bar.offsetWidth)/2)+"px"; bar.style.top=Math.max(r.top+4, y-bar.offsetHeight-12)+"px"; bar.classList.add("on"); });
  }
  function hxActsShut(){ HX.acts=null; const b=$("hx-acts"); if(b) b.classList.remove("on"); }
  // what the bar does, to the whole lines the selection is on (one step to undo)
  function hxLines(what){
    const ta=hxEls().ta, src=ta.value, s=src.lastIndexOf("\n", ta.selectionStart-1)+1, e0=src.indexOf("\n", Math.max(ta.selectionStart, ta.selectionEnd-1)), e=e0<0?src.length:e0, body=src.slice(s, e);
    if(what==="up"&&s>0){ const ps=src.lastIndexOf("\n", s-2)+1, prev=src.slice(ps, s-1); hxPut(ta, ps, e, body+"\n"+prev); ta.setSelectionRange(ps, ps+body.length); }
    else if(what==="down"&&e<src.length){ const ne0=src.indexOf("\n", e+1), ne=ne0<0?src.length:ne0, next=src.slice(e+1, ne); hxPut(ta, s, ne, next+"\n"+body); ta.setSelectionRange(s+next.length+1, ne); }
    else if(what==="dup"){ hxPut(ta, e, e, "\n"+body); ta.setSelectionRange(e+1, e+1+body.length); }
    else if(what==="com"){ const ls=body.split("\n"), off=ls.every(l=>!l.trim()||/^\s*\/\//.test(l)), out=ls.map(l=>!l.trim()?l:off?l.replace(/^(\s*)\/\/ ?/, "$1"):l.replace(/^(\s*)/, "$1// ")).join("\n"); hxPut(ta, s, e, out); ta.setSelectionRange(s, s+out.length); }
    else if(what==="del"){ hxPut(ta, s, Math.min(src.length, e+1), ""); ta.setSelectionRange(s, s); hxActsShut(); }
    hxInput(); trailCodeNote(); if(HX.acts) hxActs(ta, HX.acts.block);
  }
  // a number dragged: the drag goes in as one change, and the stage is drawn again with it as it goes
  function hxScrub(ta, t){
    hxActsShut(); const dec=(t.v.split(".")[1]||"").length, step=Math.pow(10, -dec), v0=+t.v; let pop=$("hx-scrub");
    if(!pop){ pop=document.createElement("div"); pop.id="hx-scrub"; pop.className="hx-scrub glass-float"; pop.innerHTML="<b></b><div class='track'><i></i></div>"; document.body.appendChild(pop); }
    const r=ta.getBoundingClientRect(), y=r.top+hxLineOf(ta.value, t.s)*HX.LH-ta.scrollTop; pop.style.left=Math.max(8, Math.min(window.innerWidth-pop.offsetWidth-8, r.left+16))+"px";
    pop.style.width=Math.min(320, r.width-32)+"px"; pop.style.top=(y+6)+"px"; pop.classList.add("on"); pop.firstChild.textContent=t.v; ta.setSelectionRange(t.s, t.e);
    HX.scrub={ s:t.s, e:t.e, text:t.v, v0:v0, step:step, dec:dec, src:ta.value };
  }
  document.addEventListener("pointerdown", e=>{
    const pop=e.target.closest&&e.target.closest("#hx-scrub"); if(!pop||!HX.scrub) return; e.preventDefault(); const S=HX.scrub, ta=hxEls().ta, x0=e.clientX; let last=S.text, runAt=0;
    const put=(txt)=>{ ta.value=S.src.slice(0, S.s)+txt+S.src.slice(S.e); ta.setSelectionRange(S.s, S.s+txt.length); pop.firstChild.textContent=txt; hxInput(); };
    const mv=ev=>{ const n=Math.round((ev.clientX-x0)/8), txt=(Math.round((S.v0+n*S.step)/S.step)*S.step).toFixed(S.dec); if(txt===last) return; last=txt; if(navigator.vibrate) navigator.vibrate(3); put(txt);
      pop.querySelector("i").style.transform="translateX("+Math.max(-140, Math.min(140, ev.clientX-x0))+"px)"; if(performance.now()-runAt>150){ runAt=performance.now(); trailCodeRun(); } };
    const up=()=>{ window.removeEventListener("pointermove", mv, true); window.removeEventListener("pointerup", up, true); window.removeEventListener("pointercancel", up, true); pop.querySelector("i").style.transform="";
      if(last===S.text) return; ta.value=S.src; hxPut(ta, S.s, S.e, last); S.src=ta.value; S.e=S.s+last.length; S.text=last; S.v0=+last; hxInput(); trailCodeNote(); trailCodeRun(); };
    window.addEventListener("pointermove", mv, true); window.addEventListener("pointerup", up, true); window.addEventListener("pointercancel", up, true);
  }, true);
  function hxScrubShut(){ HX.scrub=null; const p=$("hx-scrub"); if(p) p.classList.remove("on"); }
  // a name of the project's picked from its own list, the kind tapped first
  function hxIdsPick(ta, t, ids){
    hxActsShut(); const q=t.v[0], cur=t.v.slice(1, -1), kind=ids[cur], list=Object.keys(ids).sort((a, b)=>(ids[b]===kind)-(ids[a]===kind)||(a<b?-1:1));
    const r=ta.getBoundingClientRect(), y=r.top+hxLineOf(ta.value, t.s)*HX.LH-ta.scrollTop;
    ctxOpen({ clientX:r.left+24, clientY:y+4 }, [{ title:"Content" }].concat(list.slice(0, 60).map(id=>({ label:id, hint:ids[id], on:id===cur, act:()=>{ hxPut(ta, t.s, t.e, q+id+q); hxInput(); trailCodeNote(); trailCodeRun(); } }))));
  }
  document.addEventListener("click", e=>{
    const ta=e.target; if(ta.id!=="trail-code-text"||HX.typing||!hxPhone()||ta.readOnly) return; if(!e.target.closest("#code-max")) return;
    if(HX.scrub) hxScrubShut(); hxTapAt(ta, ta.selectionStart);
  });
  document.addEventListener("pointerdown", e=>{ if(!e.target.closest) return; if(HX.scrub&&!e.target.closest("#hx-scrub,#trail-code-text")) hxScrubShut(); if(HX.acts&&!e.target.closest("#hx-acts,#trail-code-text")) hxActsShut(); }, true);

  // ── A PANEL, FULL SCREEN: the script (its button, on any screen) and, on a phone, the palette and the console take the
  // whole window, over the stage, the toolbar and every panel, and give it back where it was (Done, the button again, or
  // Esc). the console asked for while the script has the screen comes in under it. on a phone it rides on the keyboard
  var PANEMAX={ id:null, con:false };      // (var: the layout can run before this line has)
  function codeMax(on){ paneMax("script", on===undefined?PANEMAX.id!=="script":on); }
  function paneMax(id, on){
    const host0=$("code-max");
    if(id==="console"&&PANEMAX.id&&PANEMAX.id!=="console"){      // (the console, under what has the screen)
      const c=DK.els.console; if(!c||!host0) return; if(on&&!PANEMAX.con){ PANEMAX.con=true; host0.appendChild(c); c.style.cssText="flex:0 0 34%;"; dkShown("console"); }
      else if(!on&&PANEMAX.con){ PANEMAX.con=false; $("dk-hold").appendChild(c); if(!dkCompactMode()) DK.laidOnce&&dkLayNow(); } return; }
    if(on){ if(PANEMAX.id===id) return; if(PANEMAX.id) paneMax(PANEMAX.id, false); const el=DK.els[id]; if(!el) return;
      const host=document.createElement("div"); host.id="code-max"; host.className="code-max";
      host.innerHTML='<div class="code-max-bar"><b></b><span class="spacer"></span><button type="button" class="inj-act quiet">Done</button></div>'; host.querySelector("b").textContent=DK.panes[id]||"";
      host.querySelector("button").onclick=()=>paneMax(id, false); document.body.appendChild(host);
      PANEMAX.id=id; dkMoveKeep(el, ()=>host.appendChild(el)); el.classList.remove("float"); el.style.cssText="flex:1 1 0px;"; document.documentElement.classList.add("code-max-on");
      if(id==="script"){ TRAIL.codeOn=true; trailCodeFill(); hxKeysMake(); hxFnsMake(); hxTyping(false); phStripSoon(); } dkShown(id); }
    else { if(PANEMAX.id!==id) return; if(PANEMAX.con) paneMax("console", false); PANEMAX.id=null; const el=DK.els[id]; if(el) $("dk-hold").appendChild(el);
      document.documentElement.classList.remove("code-max-on"); const h=$("code-max"); if(h) h.remove(); dkLay(); }
    const b=$("trail-code-max"), sc=PANEMAX.id==="script"; if(b){ b.title=sc?"Back (Esc)":"Full Screen (Esc)"; b.innerHTML='<svg viewBox="0 0 24 24" aria-hidden="true"><path d="'+(sc?"M9 4v5H4M15 4v5h5M9 20v-5H4M15 20v-5h5":"M4 9V4h5M20 9V4h-5M4 15v5h5M20 15v5h-5")+'"/></svg>'; }
    requestAnimationFrame(()=>{ if(TRAIL.codeOn) hxPaint(); const ta=$("trail-code-text"); if(sc&&on&&ta&&!ta.readOnly&&!matchMedia("(pointer:coarse)").matches) ta.focus(); });
  }
  function dkLayNow(){ dkLay(); }
  window.addEventListener("keydown", e=>{ if(e.key==="Escape"&&PANEMAX.id&&!e.defaultPrevented&&!document.querySelector(".ctx.show")&&!($("hx-find")&&$("hx-find").style.display!=="none")){ e.preventDefault(); paneMax(PANEMAX.id, false); } });
  function dkFloatFit(f){ f.w=Math.max(240, Math.min(window.innerWidth-12, f.w)); f.h=Math.max(150, Math.min(window.innerHeight-12, f.h));
    f.x=Math.max(6-f.w+80, Math.min(window.innerWidth-80, f.x)); f.y=Math.max(4, Math.min(window.innerHeight-34, f.y)); }
  // (a panel moved from one place in the page to another keeps where each of its lists was scrolled to)
  function dkMoveKeep(el, move){ const kept=Array.from(el.querySelectorAll("*")).filter(n=>n.scrollTop||n.scrollLeft).map(n=>[n, n.scrollTop, n.scrollLeft]); move(); kept.forEach(k=>{ k[0].scrollTop=k[1]; k[0].scrollLeft=k[2]; }); }
  // (what sizes itself to its panel; and Live's picture follows the stage on the same step, not on its half-second check)
  function dkDrawn(){ { const lc=document.querySelector(".stage-load-card.over"); if(lc) liveLoadPlace(); } if(DK.recenter&&TRAIL.data&&trailNow()){ DK.recenter=false; DK.reOrigin=performance.now(); TRAIL.originWant=true; TRAIL.panX=TRAIL.panY=0; zoomSet("stage", 100); }      // (once the panels are where the new layout puts them)
    if(TRAIL.data){ trailStage(); if(TRAIL.tiles) trailDraw(); } if(TRAIL.liveOn&&GAMEVIEW.can) gameViewSync(); }   // (what sizes itself to its panel)
  function dkOpen(id){ if(dkAway("dkOpen", arguments)) return; if(id==="console"&&PANEMAX.id&&PANEMAX.id!=="console"){ paneMax("console", true); return; } if(dkCompactMode()){ dkCompactOpen(id); return; } DK.morph=true; const s=dkState(); delete s.hidden[id];
    // (back where it was: behind the panel it was a tab with if that is out, in its column otherwise)
    const placed=x=>DK.zones.some(z=>s.zones[z].indexOf(x)>=0)||!!s.float[x];
    if(!placed(id)&&dkFrontOf(id)===id){ const w=(s.last[id]||{}).with, f=w&&dkFrontOf(w); if(f&&f!==id&&placed(f)&&!s.hidden[f]) dkStack(id, f); else { const z=(s.last[id]||{}).zone||DK.zones.find(k=>dkDefault().zones[k].indexOf(id)>=0)||"left"; s.zones[z].push(id); } }
    else if(dkFrontOf(id)!==id) dkSwapFront(dkFrontOf(id), id);
    setTimeout(dkTold, 0); if(s.float[id]) s.float[id].z=++DK.top; dkLay(); dkShown(id); }
  function dkShut(id, byItself){ if(dkAway("dkShut", arguments)) return; poolDrop(); if(id==="console"&&PANEMAX.con){ paneMax("console", false); return; } if(dkCompactMode()){ if(!byItself) dkCompactShut(id); return; } DK.morph=true; const s=dkState(); if(dkUnstack(id)) dkShown(dkFrontOf((s.last[id]||{}).with)); s.hidden[id]=true; if(id==="console") HX.conAuto=false; dkLay(); dkTold(); if(id==="palette") palRetint(); }
  // bring a panel to view: opened if shut, its tab shown if it is behind another
  function dkReveal(id){ if(dkCompactMode()){ dkCompactOpen(id); return; } if(dkState().hidden[id]) dkOpen(id); else dkTabShow(id); }
  function dkToggle(id){ if(dkCompactMode()){ dkCompactPick(id); return; } if(dkState().hidden[id]) dkOpen(id); else dkShut(id); }
  // the console takes the bottom of the script: under it in its zone, or over the foot of its window
  function dkUnder(id, anchor){
    if(dkAway("dkUnder", arguments)) return; const s=dkState(); anchor=dkFrontOf(anchor);      // (a script behind a tab: its place is its stack's)
    if(dkFrontOf(id)===anchor&&dkTabs(anchor).length>1){ delete s.hidden[id]; dkSwapFront(anchor, id); dkLay(); dkShown(id); dkTold(); return; }      // (a tab beside it already: that tab is shown)
    dkUnstack(id); const f=s.float[anchor]&&!s.float[anchor].os?s.float[anchor]:null; dkTake(id); delete s.float[id]; delete s.hidden[id];
    if(f){ const h=Math.min(190, Math.round(f.h*0.42)); s.float[id]={ x:f.x, y:f.y+f.h-h, w:f.w, h:h, z:++DK.top }; }
    else if(s.float[anchor]){ const last=s.last[id]||{}, z=last.zone||"right"; s.zones[z].push(id); }      // (the script is out in its own window: the console comes up in the main one)
    else { const z=dkZoneOf(anchor)||"right", list=s.zones[z], at=list.indexOf(anchor), wa=s.w[anchor]>0?s.w[anchor]:1; list.splice(at<0?list.length:at+1, 0, id); s.w[anchor]=wa*0.64; s.w[id]=wa*0.36; }
    dkLay(); dkTold();
  }
  function dkPanelItems(){ return [{ title:"Panels" }].concat(Object.keys(DK.panes).map(id=>({ label:DK.panes[id], on:!dkState().hidden[id], act:()=>dkToggle(id) })), [{ label:"Reset Panels", act:()=>dkReset() }]); }
  function dkTold(){ if(PEER.pane) return; const s=dkState(); ipcSend("@@trail:panels:"+JSON.stringify(Object.keys(DK.panes).map(id=>({ id:id, name:DK.panes[id], on:!s.hidden[id] })))); appMenuTell(); }   // (the app's own View menu shows the same ticks)
  window.dkMenu = function(id){ if(id==="undo"||id==="redo") histKey(id==="redo"); else if(id==="save"||id==="export"||id==="quick") appAct(id); else if(id==="open") openAsk(); else if(id==="new") homeNew(); else if(id==="publish"){ if(TRAIL.data) appGuard(()=>runPack(TRAIL.data.path)); } else if(id==="reload"){ if(TRAIL.data) appGuard(trailReload); } else if(id==="project") projOpen(); else if(id==="setup") openSetupModal(); else if(id==="injections") openInjectionsModal(); else if(id==="reset") dkReset(); else if(DK.panes[id]){ showScreen("trail"); dkToggle(id); } };
  function dkReset(){ if(dkAway("dkReset", arguments)) return; DK.morph=true; DK.st=dkDefault(); dkLay(); trailCodeFill(); dkTold(); if(TRAIL.data) trailDraw(); }
  function dkTake(id){ const s=dkState(); DK.zones.forEach(z=>{ const i=s.zones[z].indexOf(id); if(i>=0){ s.last[id]={ zone:z, at:i }; s.zones[z].splice(i, 1); } }); }
  function dkAwayAt(x, y){ return x<0||y<0||x>window.innerWidth||y>window.innerHeight; }
  function dkCanOwn(id){ return !!(window.ipc&&window.ipc.postMessage)&&!window.__NO_PANE_WINDOWS__&&dkTabs(id).length<2; }      // (a window of its own holds one panel)
  function dkFloatSize(id, r){ const s=dkState(), was=s.float[id]||(s.last[id]||{}).box, wide=id==="script"?640:id==="timeline"?720:320;
    return { w:Math.round(was?was.w:Math.max(wide, Math.min(r.width||wide, 760))), h:Math.round(was?was.h:Math.max(260, Math.min(r.height||420, window.innerHeight*0.7))) }; }
  // out of its column: afloat in this window at (x, y) or over the middle of the stage, or (`own`) in a window of its own
  function dkFloat(id, x, y, own, size){
    if(dkAway("dkFloat", arguments)) return; DK.morph=!DK.carry; const os=!!own&&dkCanOwn(id);
    const s=dkState(), el=DK.els[id], z=size||dkFloatSize(id, { width:el.offsetWidth, height:el.offsetHeight });
    dkTake(id); s.float[id]={ x:x===undefined?Math.round((window.innerWidth-z.w)/2):x, y:y===undefined?Math.round((window.innerHeight-z.h)/2):y, w:z.w, h:z.h, z:++DK.top, os:os }; dkLay(); if(id==="timeline") trailLanes();
  }
  // where a panel docks when no place is named: where it was last, else where it is to begin with
  function dkPlaceOf(id, zone){ const s=dkState(), last=s.last[id]||{}, first=dkDefault(), z=zone||last.zone||DK.zones.find(k=>first.zones[k].indexOf(id)>=0)||"left", n=s.zones[z].filter(p=>p!==id).length;
    return { zone:z, at:Math.min(last.at===undefined?n:last.at, n) }; }
  function dkDock(id, zone, at){    // back into the main window: where it was last, or the zone and place given
    if(dkAway("dkDock", arguments)) return; DK.morph=!DK.carry; const s=dkState(), f=s.float[id]; if(f&&f.os) DK.osFrom={ id:id, r:{ left:f.x, top:f.y, width:f.w, height:f.h } };
    if(f) s.last[id]=Object.assign({}, s.last[id]||{}, { box:{ w:f.w, h:f.h } });
    const box=(s.last[id]||{}).box, to=dkPlaceOf(id, zone); dkTake(id); if(box) s.last[id]=Object.assign(s.last[id]||{}, { box:box }); delete s.float[id];
    s.zones[to.zone].splice(at===undefined?to.at:Math.min(at, s.zones[to.zone].length), 0, id); dkLay(); if(PEER.win[id]&&!s.float[id]){ delete PEER.win[id]; paneShut(id); } if(id==="timeline") trailLanes();
  }
  // the same asked for with a button or a menu: the panel lifts out and flows there by itself
  function dkGo(id, zone, own){
    if(dkAway("dkGo", arguments)) return; poolDrop(); const s=dkState(), el=DK.els[id], f=s.float[id], dock=!own&&(zone||f)?dkPlaceOf(id, zone):null, seen=$("dk-root").getClientRects().length>0;
    if(f&&f.os&&seen&&MOTION_OK()&&!DK.drag&&!dkCompactMode()&&document.documentElement.dataset.layout==="detached"){ dkCome(id, dock); return; }
    if(!MOTION_OK()||DK.drag||dkCompactMode()||(f&&f.os)||dkFrontOf(id)!==id||!el.getClientRects().length||document.documentElement.dataset.layout!=="detached"){ if(dock) dkDock(id, dock.zone, dock.at); else dkFloat(id, undefined, undefined, own); return; }
    const r=el.getBoundingClientRect(), g={ kind:"pane", id:id, front:id, x:r.left+60, y:r.top+14, dx:60, dy:14, moved:true }; lensReady(4000);
    dkCarry(g, { clientX:g.x, clientY:g.y }); const z=g.slab.out; dkLet(g, null, dock||{ x:Math.round((window.innerWidth-z.w)/2), y:Math.round((window.innerHeight-z.h)/2), own:own });
  }
  // a panel in a window of its own comes home: the drop starts where that window is and flows to the place (`g`: one already
  // holding its place open)
  function dkCome(id, dock, g){
    const f=dkState().float[id]; f.os=false; if(g&&g.gap) g.gap.el.classList.remove("pool"); g=Object.assign(g||{}, { kind:"pane", id:id, front:id, x:f.x+60, y:f.y+14, dx:60, dy:14, moved:true, from:{ left:f.x, top:f.y, width:f.w, height:f.h } });
    dkCarry(g, { clientX:g.x, clientY:g.y }); dkShown(id); dkLet(g, null, g.gap?null:dock);
  }
  function dkBands(id){             // the lines a dragged panel can be dropped on: every place in every zone
    const s=dkState(), R=$("dk-root").getBoundingClientRect(), out=[], T=36;
    DK.zones.forEach(z=>{
      const shown=s.zones[z].filter(p=>!s.hidden[p]&&p!==id), across=z==="bottom", place=i=>{ const all=s.zones[z].filter(p=>p!==id); return i<shown.length?all.indexOf(shown[i]):all.length; };
      if(!shown.length){ out.push(z==="left"?{ zone:z, at:0, x:R.left, y:R.top, w:T, h:R.height, line:"l" }:z==="right"?{ zone:z, at:0, x:R.right-T, y:R.top, w:T, h:R.height, line:"r" }:{ zone:z, at:0, x:R.left+T, y:R.bottom-T, w:R.width-2*T, h:T, line:"b" }); return; }
      const rects=shown.map(p=>DK.els[p].getBoundingClientRect());
      for(let i=0;i<=shown.length;i++){ const a=rects[Math.min(i, shown.length-1)], end=i===shown.length;
        if(across){ const x=end?a.right:a.left; out.push({ zone:z, at:place(i), x:x-T/2, y:a.top, w:T, h:a.height, line:"v", lx:x }); }
        else { const y=end?a.bottom:a.top; out.push({ zone:z, at:place(i), x:a.left, y:y-T/2, w:a.width, h:T, line:"h", ly:y }); } }
    });
    return out;
  }
  function dkBandsDraw(bands){
    document.querySelectorAll(".dk-band").forEach(b=>b.remove());
    (bands||[]).forEach(b=>{ const el=document.createElement("div"); el.className="dk-band"; const t=4;
      const box=b.line==="h"?[b.x, b.ly-t/2, b.w, t]:b.line==="v"?[b.lx-t/2, b.y, t, b.h]:b.line==="l"?[b.x, b.y, t, b.h]:b.line==="r"?[b.x+b.w-t, b.y, t, b.h]:[b.x, b.y+b.h-t, b.w, t];
      el.style.cssText="left:"+box[0]+"px;top:"+box[1]+"px;width:"+box[2]+"px;height:"+box[3]+"px;"; document.body.appendChild(el); });
  }
  function dkDown(e){
    if(e.button!==0) return; const t=e.target; if(!t.closest) return; const pane=t.closest(".dk-pane"), id=pane&&pane.dataset.pane, s=dkState();
    if(pane&&s.float[id]&&(s.float[id].z||0)<DK.top){ s.float[id].z=++DK.top; pane.style.zIndex=s.float[id].z; dkKeep(); }      // (a window clicked comes to the front)
    const btn=t.closest(".dk-b"); if(btn&&pane){ e.preventDefault(); if(btn.dataset.act==="shut") dkShut(btn.dataset.tab||id); else if(btn.dataset.act==="max") paneMax(id, PANEMAX.id!==id); else dkGo(id); return; }
    const split=t.closest(".dk-split"), grip=t.closest(".dk-rs"), bar=t.closest(".dk-bar");
    if(split){ e.preventDefault(); const z=split.dataset.split;
      if(z&&dkCompactMode()){ const R=$("dk-root").getBoundingClientRect(), r=$("dk-"+z).getBoundingClientRect(), tall=z==="bottom"&&dkCompactMode()==="tall";
        if(tall){ DKC.detent="half"; }      // (dragged, the sheet is wherever the finger puts it until it is let go)
        DK.drag={ kind:"edge", zone:z, x:e.clientX, y:e.clientY, from:Math.round(z==="bottom"?r.height:r.width), max:z==="bottom"?(tall?R.height-DKC.kb-56:R.height-100):R.width-140, store:"csize", detents:tall, total:tall?R.height-DKC.kb:R.width, el:split }; }
      else if(z){ const R=$("dk-root").getBoundingClientRect(), drawn=q=>{ const r=$("dk-"+q).getBoundingClientRect(); return Math.floor(q==="bottom"?r.height:r.width); };
        // (a narrow window draws the columns narrower than set: what is drawn becomes what is set, so the edge moves from where
        // it is, and the drag stops where the stage would run out of room, so the other column never gives way for it)
        DK.zones.forEach(q=>{ const v=drawn(q); if(v>0) s.size[q]=v; });
        // (past that, the other column gives way down to its least, then the drag stops)
        const other=z==="left"?"right":z==="right"?"left":null, ow=other?drawn(other):0, max=z==="bottom"?R.height-200:R.width-DK_STAGE_KEEP-(ow>0?Math.min(ow, 140):0);
        DK.drag={ kind:"edge", zone:z, x:e.clientX, y:e.clientY, from:s.size[z], max:Math.max(s.size[z], max), el:split, other:ow>0?other:null, otherFrom:ow, room:R.width-DK_STAGE_KEEP }; }
      else { const zone=split.parentNode, across=zone.id==="dk-bottom", ids=Array.from(zone.children).filter(c=>c.classList.contains("dk-pane")).map(c=>c.dataset.pane);
        ids.forEach(p=>{ const r=DK.els[p].getBoundingClientRect(); s.w[p]=Math.max(1, across?r.width:r.height); });
        DK.drag={ kind:"between", a:split.dataset.a, b:split.dataset.b, across:across, x:e.clientX, y:e.clientY, wa:s.w[split.dataset.a], wb:s.w[split.dataset.b], el:split }; }
      split.classList.add("on"); document.body.classList.add("dk-sizing"); dkgHold(DK.drag); return; }
    if(grip&&pane&&s.float[id]){ e.preventDefault(); DK.drag={ kind:"size", id:id, how:grip.className.replace("dk-rs","").trim(), x:e.clientX, y:e.clientY, from:Object.assign({}, s.float[id]), el:grip }; document.body.classList.add("dk-sizing"); dkgHold(DK.drag); return; }
    // (a tab moves its own panel out of the stack; the bar around the tabs moves the whole stack)
    if(bar&&pane&&PEER.pane){ e.preventDefault(); if(window.ipc) window.ipc.postMessage("@@pane:drag:"); return; }      // (a panel in its own window: its name bar moves the window, as a title bar would)
    if(bar&&pane&&!PEER.pane){ const tab=t.closest(".dk-tab"), tid=tab?tab.dataset.tab:id, out=!!tab&&dkTabs(id).length>1;
      lensReady(4000); const r=pane.getBoundingClientRect();
      DK.drag={ kind:"pane", id:out?tid:id, front:id, tab:tid, tabOut:out, tabEl:tab, x:e.clientX, y:e.clientY, dx:e.clientX-r.left, dy:e.clientY-r.top, moved:false }; }
  }
  function dkMove(e){
    const g=DK.drag; if(!g) return; if(e.buttons===0&&e.pointerType==="mouse"){ dkUp({ type:"pointercancel" }); return; }      // (let go of where this page could not hear it)
    // (a resize is laid out once a frame, at the pointer's latest place: a pointer can move more than once a frame, and each
    // layout is a whole frame's work)
    if(g.kind!=="pane"){ g.ex=e.clientX; g.ey=e.clientY; if(!DK.sizeRaf) DK.sizeRaf=requestAnimationFrame(dkSized); return; }
    dkMoved(g, e);
  }
  function dkSized(){ DK.sizeRaf=0; const g=DK.drag; if(g&&g.ex!==undefined) dkMoved(g, { clientX:g.ex, clientY:g.ey }); }
  function dkMoved(g, e){
    const s=dkState(), dx=e.clientX-g.x, dy=e.clientY-g.y;
    if(g.kind==="edge"){ const v=Math.min(g.max, g.from+(g.zone==="left"?dx:g.zone==="right"?-dx:-dy)); (g.store?(s.csize=s.csize||{}):s.size)[g.zone]=v;
      if(g.other&&!g.store) s.size[g.other]=Math.max(Math.min(140, g.otherFrom), Math.min(g.otherFrom, g.room-v)); dkLay(); return; }
    if(g.kind==="between"){ const d=g.across?dx:dy, a=Math.max(70, g.wa+d), b=Math.max(70, g.wb-d); if(a+b<=g.wa+g.wb+1){ s.w[g.a]=a; s.w[g.b]=b; DK.els[g.a].style.flex=a+" 1 0px"; DK.els[g.b].style.flex=b+" 1 0px"; dkDrawn(); } return; }
    if(g.kind==="size"){ const f=s.float[g.id], o=g.from;
      if(g.how.indexOf("e")>=0) f.w=o.w+dx; if(g.how.indexOf("s")>=0) f.h=o.h+dy; if(g.how.indexOf("w")>=0){ const w=Math.max(240, o.w-dx); f.x=o.x+o.w-w; f.w=w; }
      dkLay(); return; }
    if(g.kind==="pane"){
      if(!g.moved){ if(Math.abs(dx)+Math.abs(dy)<6) return; g.moved=true; document.body.classList.add("dk-busy"); dkCarry(g, e); }
      else if(g.slab){ g.slab.px=e.clientX; g.slab.py=e.clientY; }
    }
  }
  // ── THE GLASS LENS. a piece of glass over the page bends what is under it: the app takes a picture of the page when
  // the glass appears (`@@lens:snap`, then `onLensSnap`), our own canvases that move under it are laid over that
  // picture each frame, and one shader bends the lot: thicker glass at the rim pulls in what lies just past its edge,
  // the middle magnifies a little, the colours part at the rim, and light catches the edge facing it. where there is no
  // picture yet (or no WebGL) the glass keeps its CSS look
  const LENS={ n:0, want:0, snap:null, game:null };
  // (taking the picture holds the page up for a frame, so it is taken as the pointer comes to a panel's bar, and a press on it finds it ready)
  function lensReady(ms){ if(performance.now()-LENS.want>ms) lensAsk(); }
  document.addEventListener("pointerover", e=>{ if(e.pointerType==="mouse"&&!DK.drag&&!DK.lq&&e.target.closest&&e.target.closest(".dk-bar")) lensReady(1500); }, { passive:true });
  function lensAsk(){ if(!window.ipc||!MOTION_OK()) return; LENS.want=performance.now(); ipcSend("@@lens:snap"); }
  function lensUrl(what, n){ return (/Windows/.test(navigator.userAgent)?"http://peptidelens."+what+"/":"peptidelens://"+what+"/")+n; }
  window.onLensSnap=function(n, w, h){
    LENS.n=n; fetch(lensUrl("snap", n)).then(r=>r.ok?r.arrayBuffer():null).then(b=>{ if(!b||LENS.n!==n) return;
      LENS.snap={ n:n, w:w, h:h, px:new Uint8Array(b), cw:window.innerWidth, ch:window.innerHeight, ms:Math.round(performance.now()-LENS.want) }; }).catch(()=>{});
  };
  // the game's picture lies under the page (macOS), so a picture of the page has a hole there: while glass is over it,
  // the app hands over the part of each frame the game shows under the glass, and the lens lays it in the hole
  window.onLensGame=function(n, w, h, x, y, pw, ph){
    if(LENS.gameBusy){ LENS.gamePend=[n, w, h, x, y, pw, ph]; return; } LENS.gameBusy=true;
    fetch(lensUrl("game", n)).then(r=>r.ok?r.arrayBuffer():null).then(b=>{ if(b&&LENS.gameAsk) LENS.game={ n:n, w:w, h:h, px:new Uint8Array(b), x:x, y:y, pw:pw, ph:ph }; }).catch(()=>{})
      .then(()=>{ LENS.gameBusy=false; const p=LENS.gamePend; LENS.gamePend=null; if(p) window.onLensGame(...p); });
  };
  // say which part of the page glass at `r` covers while that lies over the game's picture (a little past its edges, where
  // the rim reaches), and when it no longer does
  function lensGameFollow(r){
    let at=null; const gv=GAMEVIEW.sent&&GAMEVIEW.sent!=="off"&&(!GAMEVIEW.mac||document.body.classList.contains("holed"))?JSON.parse(GAMEVIEW.sent):null;
    if(r&&gv){ const m=32, q=16, x=Math.floor((r.left-m)/q)*q, y=Math.floor((r.top-m)/q)*q, x2=Math.ceil((r.right+m)/q)*q, y2=Math.ceil((r.bottom+m)/q)*q;
      if(x2>gv.x&&x<gv.x+gv.w&&y2>gv.y&&y<gv.y+gv.h) at={ x:x, y:y, w:x2-x, h:y2-y }; }
    const say=at?JSON.stringify(at):"off"; if(say===(LENS.gameAsk||"off")) return; LENS.gameAsk=at?say:null; if(!at) LENS.game=null; ipcSend("@@lens:game:"+say);
    if(!GAMEVIEW.mac&&GAMEVIEW.glass!==!!at){ GAMEVIEW.glass=!!at; gameViewSync(); }
  }
  // the game as captured, where its window was, while something lies over it (Windows: see gameViewSync)
  window.onGameCover=function(n, w, h, x, y, pw, ph){
    if(GAMEVIEW.coverBusy){ GAMEVIEW.coverPend=[n, w, h, x, y, pw, ph]; return; } GAMEVIEW.coverBusy=true;
    fetch(lensUrl("cover", n)).then(r=>r.ok?r.arrayBuffer():null).then(b=>{ if(b) gameCoverDraw({ w:w, h:h, px:new Uint8ClampedArray(b), x:x, y:y, pw:pw, ph:ph }); }).catch(()=>{})
      .then(()=>{ GAMEVIEW.coverBusy=false; const p=GAMEVIEW.coverPend; GAMEVIEW.coverPend=null; if(p) window.onGameCover(...p); });
  };
  function gameCoverDraw(f){
    let cv=$("game-cover"); if(!f){ if(cv) cv.remove(); return; }
    const host=$("trail-stage")&&$("trail-stage").parentNode; if(!host) return;
    if(!cv||cv.parentNode!==host){ if(cv) cv.remove(); cv=document.createElement("canvas"); cv.id="game-cover"; host.appendChild(cv); }
    const hr=host.getBoundingClientRect(); Object.assign(cv.style, { left:(f.x-hr.left)+"px", top:(f.y-hr.top)+"px", width:f.pw+"px", height:f.ph+"px" });
    if(cv.width!==f.w||cv.height!==f.h){ cv.width=f.w; cv.height=f.h; }
    cv.getContext("2d").putImageData(new ImageData(f.px, f.w, f.h), 0, 0);
  }
  // ── LIQUID GLASS. a panel carried is a drop of glass, and the places it leaves and joins are glass too, all drawn as
  // one body in one shader: each is a rounded box, and where two come near, their edges are joined with a smooth minimum
  // (the same sum metaballs use) so a bridge with curved, filleted sides grows between them, thickens as they close,
  // and thins to a thread and snaps as they part, the way two drops of water do. the drop bends what is under it (the
  // page as pictured when it was lifted, with the stage's own canvas and the game laid over it live); the empty places
  // are frosted. a shadow is cast by the whole body, so it moves with the joins
  const LQ_VS="attribute vec2 p;uniform vec4 box,view;varying vec2 pg;void main(){pg=box.xy+(p*.5+.5)*box.zw;vec2 c=(pg-view.xy)/view.zw*2.-1.;gl_Position=vec4(c.x,-c.y,0.,1.);}";
  const LQ_FS=`precision highp float;varying vec2 pg;
uniform sampler2D snap,live,game;uniform vec2 snapSize;uniform vec4 liveRect,gameRect;uniform float liveOn,gameOn,snapOn,dpr,solid,fade,merge,hollow,thk;uniform vec3 back,mat,tint;
uniform vec4 R[4],St[3];uniform float rad[4],K[4],on[4];
float bx(vec2 p,vec4 r,float rr){vec2 d=abs(p-r.xy-r.zw*.5)-r.zw*.5+rr;return length(max(d,0.))+min(max(d.x,d.y),0.)-rr;}
float smin(float a,float b,float k){if(k<=.01)return min(a,b);float h=max(k-abs(a-b),0.)/k;return min(a,b)-h*h*k*.25;}
float field(vec2 p){float d=on[0]>.5?bx(p,R[0],rad[0]):1e4;for(int i=1;i<4;i++){if(on[i]>.5)d=smin(d,bx(p,R[i],rad[i]),K[i]);}return d;}
vec3 page(vec2 q){vec4 c=vec4(0.);if(snapOn>.5)c=texture2D(snap,q/snapSize);vec2 lv=(q-liveRect.xy)/liveRect.zw;
 if(liveOn>.5&&lv.x>0.&&lv.y>0.&&lv.x<1.&&lv.y<1.){vec4 l=texture2D(live,lv);c=l+c*(1.-l.a);}
 vec2 gv=(q-gameRect.xy)/gameRect.zw;if(gameOn>.5&&gv.x>0.&&gv.y>0.&&gv.x<1.&&gv.y<1.)c+=texture2D(game,gv)*(1.-c.a);
 return c.rgb+back*(1.-c.a);}
void main(){
 float d=field(pg),e=.8;
 vec2 n=vec2(field(pg+vec2(e,0.))-field(pg-vec2(e,0.)),field(pg+vec2(0.,e))-field(pg-vec2(0.,e)));n/=length(n)+1e-5;
 float dS=on[0]>.5?bx(pg,R[0],rad[0]):1e4,dO=1e4;for(int i=1;i<4;i++){if(on[i]>.5)dO=min(dO,bx(pg,R[i],rad[i]));}
 // (clear where the drop is, the pool's glass wherever it lies in a place: what was under a place has moved since it was pictured)
 float fresh=1.;for(int i=0;i<3;i++){if(St[i].z>0.){vec2 a=pg-St[i].xy,b=St[i].xy+St[i].zw-pg;fresh*=1.-clamp(min(min(a.x,a.y),min(b.x,b.y))/10.+.5,0.,1.);}}
 float wb=max(2.,thk*.8),wS=clamp(.5-dS/wb,0.,1.)*clamp(.5+dO/wb,0.,1.)*merge*fresh;
 // (how thick the glass is goes with how big the drop is: a small one is a thin sliver, bending and lighting little)
 float thick=thk,g=clamp(thk/20.,0.,1.),h=clamp(-d/thick,0.,1.),bev=1.-sqrt(1.-(1.-h)*(1.-h));
 vec2 off=n*bev*thick*mix(.5,1.25,g),c0=R[0].xy+R[0].zw*.5,q=mix(pg,c0+(pg-c0)/1.05,wS*h);
 vec3 sharp=vec3(page(q+off*1.1).r,page(q+off).g,page(q+off*.9).b);
 sharp=mix(vec3(dot(sharp,vec3(.299,.587,.114))),sharp,1.2)*1.05+.018;
 vec3 col=mix(mix(back,vec3(1.),.16)+tint*.02,sharp,wS);
 float spec=(pow(max(dot(n,normalize(vec2(-.55,-.85))),0.),2.)*pow(1.-h,3.)*.85+pow(max(dot(n,normalize(vec2(.55,.85))),0.),2.)*pow(1.-h,4.)*.32)*mix(.35,1.,g);
 col+=spec+(1.-smoothstep(0.,2.5,abs(dS)))*.16*step(dO,0.)*merge;col*=1.-.1*smoothstep(0.,1.,1.-h)*step(0.,n.y);
 col=mix(col,mat,solid);
 float a=1.-smoothstep(-1.,.5,d*dpr),body=mix(.38+.62*(1.-h),1.,max(wS,solid));
 float sh=(1.-smoothstep(-thk*.4,thk*1.5,field(pg-vec2(0.,thk*.6))))*.32*sqrt(g)*(1.-a);
 float al=a*min(1.,body+spec*.5);
 // (holding the panel, the drop is a rim of glass round it: thick at the edge, gone a little way in, lit where it curves)
 float hS=clamp(-dS/wb,0.,1.),inD=clamp(.5-dS/1.5,0.,1.)*hollow,rim=pow(1.-hS,2.2);
 col=mix(col,mix(vec3(1.),col,.35)*.9,inD*.4);al=mix(al,a*min(1.,rim*.55+spec*.7),inD);sh*=1.-inD;
 gl_FragColor=vec4(col*al,al+sh*(1.-al))*fade;}`;
  const LQ={ L:null, failed:false };
  function lqMake(){
    if(LQ.L) return LQ.L; if(LQ.failed) return null;
    const cv=document.createElement("canvas"); cv.id="dk-liquid"; document.body.appendChild(cv);
    const gl=cv.getContext("webgl", { premultipliedAlpha:true, alpha:true, antialias:false });
    const fail=()=>{ cv.remove(); LQ.failed=true; return null; }; if(!gl) return fail();
    const sh=(t, src)=>{ const o=gl.createShader(t); gl.shaderSource(o, src); gl.compileShader(o); return o; }, pr=gl.createProgram();
    gl.attachShader(pr, sh(gl.VERTEX_SHADER, LQ_VS)); gl.attachShader(pr, sh(gl.FRAGMENT_SHADER, LQ_FS)); gl.linkProgram(pr);
    if(!gl.getProgramParameter(pr, gl.LINK_STATUS)) return fail();
    gl.useProgram(pr); const buf=gl.createBuffer(); gl.bindBuffer(gl.ARRAY_BUFFER, buf); gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1,-1, 1,-1, -1,1, 1,1]), gl.STATIC_DRAW);
    const loc=gl.getAttribLocation(pr, "p"); gl.enableVertexAttribArray(loc); gl.vertexAttribPointer(loc, 2, gl.FLOAT, false, 0, 0);
    const tex=i=>{ const t=gl.createTexture(); gl.activeTexture(gl.TEXTURE0+i); gl.bindTexture(gl.TEXTURE_2D, t);
      [gl.TEXTURE_WRAP_S, gl.TEXTURE_WRAP_T].forEach(k=>gl.texParameteri(gl.TEXTURE_2D, k, gl.CLAMP_TO_EDGE)); gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR); gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR); return t; };
    const L={ cv:cv, gl:gl, u:{}, snapTex:tex(0), liveTex:tex(1), gameTex:tex(2), had:0, hadGame:0, hadLive:-1, liveBox:null,
      R:new Float32Array(16), St:new Float32Array(12), rad:new Float32Array(4), K:new Float32Array(4), on:new Float32Array(4) };
    ["snap","live","game","snapSize","liveRect","gameRect","liveOn","gameOn","snapOn","dpr","solid","fade","merge","hollow","thk","back","mat","tint","box","view"].forEach(k=>L.u[k]=gl.getUniformLocation(pr, k));
    ["R","St","rad","K","on"].forEach(k=>L.u[k]=gl.getUniformLocation(pr, k+"[0]"));
    gl.uniform1i(L.u.snap, 0); gl.uniform1i(L.u.live, 1); gl.uniform1i(L.u.game, 2);
    return LQ.L=L;
  }
  function lqRgb(css, dflt){ const m=String(css||"").match(/[\d.]+/g); return m&&m.length>=3?[m[0]/255, m[1]/255, m[2]/255]:dflt; }
  // draw the bodies: `bodies[0]` the drop (or null), the rest the places, each { x, y, w, h, r, k } (k how far its join with
  // the drop reaches); `o` the material it is turning into ({ solid, mat }) and how much of it is left (fade). false where
  // there is no WebGL: the drop then keeps its CSS glass
  function lqDraw(bodies, o){
    const L=lqMake(); if(!L) return false; o=o||{};
    if(L.cv.style.display==="none"){ L.cv.style.display=""; L.hadLive=-1; L.liveBox=null; }
    if(L.W!==window.innerWidth||L.H!==window.innerHeight){ L.W=window.innerWidth; L.H=window.innerHeight; L.liveBox=null; }
    const gl=L.gl, dpr=window.devicePixelRatio||1, W=window.innerWidth, H=window.innerHeight;
    const live=bodies.filter(Boolean); if(!live.length){ gl.clearColor(0, 0, 0, 0); gl.clear(gl.COLOR_BUFFER_BIT); return true; }
    // (only the part of the window the bodies, their joins and their shadow cover is drawn, on a canvas of about that size:
    // one as big as the window has all the glass on the page blurred again under it each frame)
    const pad=Math.max(48, ...live.map(b=>b.k||0))+16, px=v=>Math.floor(v*dpr)/dpr, x0=px(Math.max(0, Math.min(...live.map(b=>b.x))-pad)), y0=px(Math.max(0, Math.min(...live.map(b=>b.y))-pad)),
      x1=Math.min(W, Math.max(...live.map(b=>b.x+b.w))+pad), y1=Math.min(H, Math.max(...live.map(b=>b.y+b.h))+pad+14);
    // (its size goes in steps, so it is not made anew each frame as the drop grows)
    const fit=(have, want)=>have>=want&&have<want*2?have:Math.ceil(want/128)*128, cw=L.cw=fit(L.cw||0, x1-x0), ch=L.ch=fit(L.ch||0, y1-y0);
    if(L.cv.width!==Math.round(cw*dpr)||L.cv.height!==Math.round(ch*dpr)){ L.cv.width=Math.round(cw*dpr); L.cv.height=Math.round(ch*dpr); L.cv.style.width=cw+"px"; L.cv.style.height=ch+"px"; }
    L.cv.style.transform="translate("+x0+"px,"+y0+"px)";
    gl.viewport(0, 0, L.cv.width, L.cv.height); gl.clearColor(0, 0, 0, 0); gl.clear(gl.COLOR_BUFFER_BIT);
    gl.uniform4f(L.u.box, x0, y0, Math.max(1, x1-x0), Math.max(1, y1-y0)); gl.uniform4f(L.u.view, x0, y0, cw, ch);
    const R=L.R, rad=L.rad, K=L.K, on=L.on, St=L.St; R.fill(0); rad.fill(0); K.fill(0); on.fill(0); St.fill(0);
    bodies.slice(0, 4).forEach((b, i)=>{ if(!b||b.w<.5||b.h<.5) return; R.set([b.x, b.y, b.w, b.h], i*4); rad[i]=Math.min(b.r||0, b.w/2, b.h/2); K[i]=b.k||0; on[i]=1; });
    (o.stale||[]).slice(0, 3).forEach((r, i)=>St.set([r.left, r.top, r.width, r.height], i*4)); gl.uniform4fv(L.u.St, St);
    gl.uniform4fv(L.u.R, R); gl.uniform1fv(L.u.rad, rad); gl.uniform1fv(L.u.K, K); gl.uniform1fv(L.u.on, on);
    const sn=LENS.snap; gl.uniform1f(L.u.snapOn, sn?1:0);
    if(sn&&L.had!==sn.n){ gl.activeTexture(gl.TEXTURE0); gl.bindTexture(gl.TEXTURE_2D, L.snapTex); gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, false);
      gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, sn.w, sn.h, 0, gl.RGBA, gl.UNSIGNED_BYTE, sn.px); L.had=sn.n; }
    if(sn) gl.uniform2f(L.u.snapSize, sn.cw, sn.ch);
    const lc=TRAIL.playing?$("trail-stage"):null; let lon=0;
    if(lc&&lc.width&&lc.isConnected){ const lr=L.liveBox||(L.liveBox=lc.getBoundingClientRect());
      if(L.hadLive!==TRAIL.frame){ gl.activeTexture(gl.TEXTURE1); gl.bindTexture(gl.TEXTURE_2D, L.liveTex);
        gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, true); gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, lc); L.hadLive=TRAIL.frame; }
      gl.uniform4f(L.u.liveRect, lr.left, lr.top, lr.width, lr.height); lon=1; }
    gl.uniform1f(L.u.liveOn, lon);
    lensGameFollow({ left:x0, top:y0, right:x1, bottom:y1 }); const gm=LENS.gameAsk&&LENS.game;
    if(gm&&L.hadGame!==gm.n){ gl.activeTexture(gl.TEXTURE2); gl.bindTexture(gl.TEXTURE_2D, L.gameTex); gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, false);
      gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gm.w, gm.h, 0, gl.RGBA, gl.UNSIGNED_BYTE, gm.px); L.hadGame=gm.n; }
    gl.uniform1f(L.u.gameOn, gm?1:0); if(gm) gl.uniform4f(L.u.gameRect, gm.x, gm.y, gm.pw, gm.ph);
    // (the page's colours are read once per look, not every frame: a computed read restyles the page mid-frame)
    if(!LQ.ink){ const cs=getComputedStyle(document.body); LQ.ink={ bk:lqRgb(cs.backgroundColor, [.15,.15,.14]), ac:lqRgb(cs.getPropertyValue("--accent"), [.85,.47,.34]) }; }
    const bk=LQ.ink.bk, ac=LQ.ink.ac, mt=o.mat||bk;
    gl.uniform3f(L.u.back, bk[0], bk[1], bk[2]); gl.uniform3f(L.u.tint, ac[0], ac[1], ac[2]); gl.uniform3f(L.u.mat, mt[0], mt[1], mt[2]);
    gl.uniform1f(L.u.solid, o.solid||0); gl.uniform1f(L.u.fade, o.fade===undefined?1:o.fade); gl.uniform1f(L.u.merge, o.merge===undefined?1:o.merge); gl.uniform1f(L.u.hollow, o.hollow||0); gl.uniform1f(L.u.dpr, dpr);
    // (the glass's thickness: the caller's, else a fifth of the drop's smaller side, up to the 20 a panel's drop has)
    const b0=live[0]; gl.uniform1f(L.u.thk, o.thick||Math.max(2.5, Math.min(20, b0?Math.min(b0.w, b0.h)*.22:20)));
    gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4); return true;
  }
  function lqClear(){ if(LQ.L){ LQ.L.cv.style.display="none"; LQ.L.liveBox=null; LQ.L.hadLive=-1; } lensGameFollow(null); }
  // (made and drawn once out of sight soon after a project opens, so the first thing picked up does not wait for it)
  function lqWarm(){ if(LQ.warm||!MOTION_OK()) return; LQ.warm=true; setTimeout(()=>{ if(!LQ.L&&!LQ.failed&&!DK.lq&&!LIFT.cur){ lqDraw([{ x:0, y:0, w:2, h:2, r:0, k:0 }], { fade:0 }); lqClear(); } }, 1200); }
  // ── LIFT: anything picked up and carried (a layer, a keyframe, a file of the library) rides in a drop of glass, the same
  // drop a panel rides in. it lifts out of where it was, the place it can go opens as a pool it leans into, and let go it
  // flows into that place and melts into what is there, or back home if there is nowhere. what is carried, where it may
  // go and what happens there are the caller's (`o`):
  //   o.ghost   the element to carry a picture of (src by default); o.r its corner
  //   o.aim(x, y, L)    where it would go from here: { rect:()=>DOMRect-like, k } or null
  //   o.clamp(tx, ty, L)  where the drop may be ([x, y]), as a keyframe keeps to its lane
  //   o.drop(target, L)   let go over a target: the change it makes (once the drop has arrived)
  //   o.find()  the element as it is now, where redraws replace it (it keeps its lifted look)
  //   o.stale() the parts of the page that have moved since it was lifted (seen clear through the glass)
  //   o.home    false where nothing is left behind (the thing moves live, as a keyframe does)
  function lqLift(src, e, o){
    o=o||{}; const now=performance.now(), g=o.ghost||src, gr=o.rect||g.getBoundingClientRect(), r=o.rect||src.getBoundingClientRect();
    const car=document.createElement("div"); car.className="lq-carrier"+(o.clear?" clear":""); const pic=o.rect?g:g.cloneNode(true); pic.removeAttribute("id"); pic.classList.add("lq-pic");
    pic.style.width=gr.width+"px"; pic.style.height=gr.height+"px"; car.appendChild(pic); document.body.appendChild(car);
    const L={ src:src, o:o, car:car, pic:pic, w:gr.width, h:gr.height, dx:e.clientX-gr.left, dy:e.clientY-gr.top, px:e.clientX, py:e.clientY, r:o.r||7,
      d:{ x:gr.left, y:gr.top, cw:gr.width, ch:gr.height, vx:0, vy:0, vw:0, vh:0, r:o.r||7, t:now }, home:o.home===false?null:{ left:r.left, top:r.top, width:r.width, height:r.height, t0:now },
      mode:"carry", target:null, born:now, u:Math.max(.2, Math.min(1, Math.min(gr.width, gr.height)/60)) };
    // (nothing is selected as text while it is carried: the press that lifted it would otherwise sweep the page)
    document.body.classList.add("lq-busy"); { const sel=window.getSelection&&window.getSelection(); if(sel) sel.removeAllRanges(); }
    lqLiftEls(L).forEach(el=>el.classList.add("lq-lifted")); if(LIFT.cur) lqLiftEnd(LIFT.cur); LIFT.cur=L; lensAsk(); lqLiftTick(L, now); return L;
  }
  const LIFT={ cur:null };
  function lqLiftEls(L){ const f=L.o.find?L.o.find():L.src; return (Array.isArray(f)?f:[f]).filter(Boolean); }
  function lqLiftMove(L, x, y){ if(!L||L.mode!=="carry") return; L.px=x; L.py=y; L.target=L.o.aim?L.o.aim(x, y, L):null; }
  // let go: into the place it is over, or home
  function lqLiftLet(L){
    if(!L||L.mode!=="carry") return; const t=L.target, now=performance.now(); L.mode="land"; L.landAt=now; document.body.classList.remove("lq-busy");
    if(t){ L.to=t.rect; L.commit=()=>{ if(L.o.drop) L.o.drop(t, L); }; }
    else { const el=lqLiftEls(L)[0], h=L.home; L.to=()=>{ const b=el&&el.isConnected?el.getBoundingClientRect():null; return b&&b.width>0?b:(h?{ left:h.left, top:h.top, width:h.width, height:h.height }:null); }; L.commit=()=>{ if(L.o.back) L.o.back(L); }; }
  }
  function lqLiftEnd(L){ if(!L||L.gone) return; L.gone=true; document.body.classList.remove("lq-busy"); L.car.remove(); lqLiftEls(L).forEach(el=>el.classList.remove("lq-lifted")); L.src.classList.remove("lq-lifted"); lqClear(); if(LIFT.cur===L) LIFT.cur=null; }
  function lqLiftTick(L, now){
    if(L.gone) return; const d=L.d, dt=Math.min(1/30, Math.max(1/240, (now-d.t)/1000)), still=!MOTION_OK(); d.t=now;
    const rectOf=t=>{ const b=t&&t.rect(); return b?{ left:b.left, top:b.top, width:b.width, height:b.height, right:b.left+b.width, bottom:b.top+b.height }:null; };
    let tx, ty, tw=L.w, th=L.h, tr=L.r;
    if(L.mode==="carry"){ tx=L.px-L.dx; ty=L.py-L.dy; tw*=1.04; th*=1.08; tx-=L.w*.02; ty-=L.h*.04;     // (lifted a little: it swells as it comes up)
      if(L.o.clamp){ const c=L.o.clamp(tx, ty, L); tx=c[0]; ty=c[1]; }
      const tb=rectOf(L.target); if(tb){ tx+=(tb.left+tb.width/2-(tx+tw/2))*.28; ty+=(tb.top+tb.height/2-(ty+th/2))*.28; } }
    else { const b=L.to(); if(b){ tx=b.left; ty=b.top; tw=b.width; th=b.height; } else { tx=d.x; ty=d.y; tw=d.cw; th=d.ch; } }
    if(L.o.find&&L.melt===undefined) lqLiftEls(L).forEach(el=>{ if(!el.classList.contains("lq-lifted")) el.classList.add("lq-lifted"); });
    const drop=lqDropStep(d, tx, ty, tw, th, tr, dt, still, L.mode==="land"?20:36, L.mode==="land"?20:26), bodies=[drop];
    // (the place it left lets go of it, shrinking where it was; the place it is going reaches for it)
    if(L.home&&L.mode==="carry"){ const q=1-flowEase(Math.min(1, (now-L.home.t0)/380)); if(q>.02){ const h=L.home, hw=h.width*q, hh=h.height; bodies.push({ x:h.left+(h.width-hw)/2, y:h.top, w:hw, h:hh, r:Math.min(L.r, hh/2), k:40*q*L.u }); } }
    const tb=rectOf(L.mode==="carry"?L.target:{ rect:L.to }); if(tb){ const k=L.target?(L.target.k===undefined?46:L.target.k)*L.u:0; const p=lqPlace(drop, tb, k, 0); if(p&&k) bodies.push(p); }
    let o={ stale:L.o.stale?L.o.stale():[], hollow:1, thick:L.o.thick };
    if(L.mode==="land"&&L.melt===undefined){ const dd=Math.abs(d.x-tx)+Math.abs(d.y-ty)+Math.abs(d.cw-tw)+Math.abs(d.ch-th);
      if(dd<1.5||still||now-L.landAt>900){ L.commit(); L.melt=now; histMark(); } }     // (what a drop changed is a step of undo)
    if(L.melt!==undefined){ const m=Math.min(1, (now-L.melt)/(still?1:240)); o.fade=1-flowEase(m); o.hollow=0; L.car.style.opacity=String(1-m);
      if(m>=1){ lqLiftEnd(L); return; } }
    const drew=lqDraw(bodies, o); L.car.classList.toggle("bare", !drew);
    // (the picture of it, at its own size, scaled as one to sit in the drop)
    const sc=Math.min(drop.w/Math.max(1, L.w), drop.h/Math.max(1, L.h));
    L.car.style.transform="translate("+drop.x.toFixed(2)+"px,"+drop.y.toFixed(2)+"px)"; L.car.style.width=drop.w.toFixed(2)+"px"; L.car.style.height=drop.h.toFixed(2)+"px"; L.car.style.borderRadius=drop.r.toFixed(1)+"px";
    L.pic.style.transform="translate("+((drop.w-L.w*sc)/2).toFixed(2)+"px,"+((drop.h-L.h*sc)/2).toFixed(2)+"px) scale("+sc.toFixed(4)+")";
    requestAnimationFrame(t=>lqLiftTick(L, t));
  }
  // ── MOVES SHOWN, NOT JUMPED: a change that redraws the timeline all at once (undo, redo) lets each layer and keyframe
  // still there slide from where it was to where it is now, and each one new grow in. flipTake before the change,
  // flipPlay after it
  function flipTake(root){
    const m={ lanes:{}, keys:{} }; if(!root||!MOTION_OK()) return null; const top=root.getBoundingClientRect().top-root.scrollTop;
    root.querySelectorAll(".tv-lane[data-layer]").forEach(r=>{ const b=r.getBoundingClientRect(); m.lanes[r.dataset.layer]=b.top-top; });
    root.querySelectorAll(".tv-lane[data-layer] .tv-key").forEach(k=>{ const t=k.parentElement.getBoundingClientRect(), b=k.getBoundingClientRect(); m.keys[k.dataset.key]={ x:b.left-t.left, w:b.width }; });
    return m;
  }
  function flipPlay(m, root){
    if(!m||!root) return; const top=root.getBoundingClientRect().top-root.scrollTop, go=[];
    root.querySelectorAll(".tv-lane[data-layer]").forEach(r=>{ const was=m.lanes[r.dataset.layer]; if(was===undefined) return; const dy=was-(r.getBoundingClientRect().top-top); if(Math.abs(dy)>.5) go.push([r, "translateY("+dy.toFixed(1)+"px)", "left"]); });
    root.querySelectorAll(".tv-lane[data-layer] .tv-key").forEach(k=>{ const was=m.keys[k.dataset.key], t=k.parentElement.getBoundingClientRect(), b=k.getBoundingClientRect();
      if(!was){ if(m.lanes[k.closest(".tv-lane").dataset.layer]!==undefined) go.push([k, "scaleX(0)", "left", 1]); return; }
      const dx=was.x-(b.left-t.left), sx=was.w/Math.max(1, b.width); if(Math.abs(dx)>.5||Math.abs(sx-1)>.01) go.push([k, "translateX("+dx.toFixed(1)+"px) scaleX("+sx.toFixed(4)+")", "left"]); });
    if(!go.length) return; go.forEach(([el, from, o, fade])=>{ el.style.transition="none"; el.style.transformOrigin=o; el.style.transform=from; if(fade) el.style.opacity="0"; });
    void root.offsetWidth;
    go.forEach(([el, , , fade])=>{ el.style.transition="transform .38s var(--spring)"+(fade?", opacity .22s var(--ease-out)":""); el.style.transform=""; if(fade) el.style.opacity="";
      const done=ev=>{ if(ev&&ev.target!==el) return; el.style.transition=""; el.style.transformOrigin=""; el.removeEventListener("transitionend", done); }; el.addEventListener("transitionend", done); });
  }
  // a press that becomes a lift once it has moved a few pixels; a click that was a drag is swallowed
  function lqPress(e, start){
    if(e.button!==0) return; const x0=e.clientX, y0=e.clientY; let L=null;
    const mv=ev=>{ if(!L){ if(Math.hypot(ev.clientX-x0, ev.clientY-y0)<5) return; L=start(e); if(!L){ off(); return; } }
      lqLiftMove(L, ev.clientX, ev.clientY); },
      up=ev=>{ off(); if(!L) return; if(ev.type==="pointerup") lqLiftMove(L, ev.clientX, ev.clientY); else L.target=null; lqLiftLet(L);
        const eat=c=>{ c.stopPropagation(); c.preventDefault(); }; window.addEventListener("click", eat, { capture:true, once:true }); setTimeout(()=>window.removeEventListener("click", eat, true), 0); },
      off=()=>{ window.removeEventListener("pointermove", mv); window.removeEventListener("pointerup", up); window.removeEventListener("pointercancel", up); };
    window.addEventListener("pointermove", mv); window.addEventListener("pointerup", up); window.addEventListener("pointercancel", up);
  }

  // ── THE LAYOUT FLOWS. while a panel is carried, the place it left and the place it is about to join are real gaps in
  // its column (`DK.gaps`): one closes as the panels beside it grow into the room, the other opens as they part for it. the
  // gap's share of the column is what moves, so the panels reflow for real at every step (nothing is stretched), and a
  // column that empties or fills folds shut or opens the same way (`DK.zf`). the easing is a critically damped spring
  // from rest: it gathers, flows and settles, with no overshoot
  DK.gaps=[]; DK.zf={}; DK.carry=null;
  const FLOW_MS=560;
  function flowEase(t){ if(t>=1) return 1; const w=7.5, f=x=>1-(1+w*x)*Math.exp(-w*x); return f(t)/f(1); }
  function flowAt(f, now){ const t=MOTION_OK()?Math.min(1, (now-f.t0)/FLOW_MS):1; f.cur=f.from+(f.to-f.from)*flowEase(t); return t; }
  function flowTo(f, to){ f.from=f.cur; f.to=to; f.t0=performance.now(); }
  function dkWeight(z, but){ const s=dkState(), sh=s.zones[z].filter(p=>!s.hidden[p]&&p!==but); return sh.length?sh.reduce((a, p)=>a+(s.w[p]>0?s.w[p]:1), 0)/sh.length:1; }
  function dkFlowApply(){
    DK.gaps.forEach(g=>{ const across=g.zone==="bottom", p=g.full>0?Math.min(1, g.cur/g.full):0, lone=g.el.parentNode&&g.el.parentNode.children.length<2;
      g.el.style.flex=(lone?1:Math.max(0, g.cur))+" 1 0px";
      // (the line between it and the next panel is taken in as it closes, so a gap of nothing takes no room at all)
      const m=lone?0:-(g.split||0)*(1-p), b=g.side==="before"; g.el.style.margin=across?(b?"0 0 0 "+m+"px":"0 "+m+"px 0 0"):(b?m+"px 0 0 0":"0 0 "+m+"px 0"); });
    const root=$("dk-root");
    Object.keys(DK.zf).forEach(z=>{ const f=DK.zf[z], zone=$("dk-"+z), across=z==="bottom", px=Math.round((f.size||0)*f.cur);
      zone.style[across?"height":"width"]=px+"px"; if(root) dkEdgeVar(z, across?"--dk-bh":z==="left"?"--dk-lw":"--dk-rw", (px-8*(1-f.cur))+"px", dkState()); });
  }
  // a column's size while it flows is written on the few things placed by it, not on the dock or the stage around them: a
  // variable changed on an element restyles everything inside it, every frame. dkLay writes the settled sizes on the
  // dock again and lifts these
  function dkFlowVarsDone(){ const fv=DK.flowVars; if(!fv) return; DK.flowVars=null;
    if(DK.edged){ DK.edged.forEach(([el, k])=>el.style.removeProperty(k)); DK.edged=null; } }
  // a side being resized, or flowing open or shut: its size goes to the small things placed by it, and the columns that end at it are moved
  // themselves. the same places as the stylesheet's --dk-lb, --dk-rb, --dk-tl and --dk-tr
  const DK_EDGE_VAR_ON="#dk-root .dk-split[data-split],.dk-tuck,.tv-stage .tv-corner,.tv-stage .tv-strip,.tv-stage .file-tray,.tv-stage .live-chip,.tv-stage .live-owed,.tv-tiles";
  function dkEdgeVar(z, k, v, s){
    DK.flowVars=DK.flowVars||{}; DK.flowVars[k]=v; DK.edged=DK.edged||[];
    const put=(el, prop, val)=>{ if(!el) return; el.style.setProperty(prop, val); if(!DK.edged.some(q=>q[0]===el&&q[1]===prop)) DK.edged.push([el, prop]); };
    document.querySelectorAll(DK_EDGE_VAR_ON).forEach(el=>put(el, k, v)); if(document.documentElement.dataset.layout!=="detached") return;
    const px=parseFloat(v)+8, split=q=>document.querySelector('#dk-root .dk-split[data-split="'+q+'"]');
    if(z==="bottom") ["left", "right"].forEach(q=>[$("dk-"+q), split(q)].forEach(el=>put(el, "bottom", 8+(s.tuck&&s.tuck[q]?0:px)+"px")));
    else if(s.tuck&&s.tuck[z]) { [$("dk-bottom"), split("bottom")].forEach(el=>put(el, z, 8+px+"px")); put(document.querySelector('.dk-tuck[data-side="'+z+'"]'), z, 3+px+"px"); }
  }
  function dkFlowTick(){
    DK.flowRaf=0; const now=performance.now(); let going=false, ended=false;
    DK.gaps.forEach(g=>{ if(flowAt(g, now)<1) going=true; else if(g.to===0&&!g.keep){ g.dead=true; ended=true; } });
    Object.keys(DK.zf).forEach(z=>{ const f=DK.zf[z]; if(flowAt(f, now)<1) going=true; else { f.done=true; ended=true; } });
    const sized=Object.keys(DK.zf).length>0;
    if(ended){ DK.gaps=DK.gaps.filter(g=>!g.dead); Object.keys(DK.zf).forEach(z=>{ if(DK.zf[z].done) delete DK.zf[z]; }); dkLay(); }
    else { dkFlowApply(); if(sized) dkDrawn(); }
    if(going) dkFlowGo();
  }
  // (while a panel is carried its drop's frame steps the flow, after the drop has measured the page: stepped first, every
  // rect the drop reads would lay the page out again in the middle of the frame)
  function dkFlowGo(){ if(DK.flowRaf) return; if(DK.lq){ DK.flowRaf=-1; return; } DK.flowRaf=requestAnimationFrame(dkFlowTick); }
  function dkFlowing(){ return DK.gaps.some(g=>g.cur!==g.to)||Object.keys(DK.zf).length>0; }
  // a column's size flows toward open (1) or shut (0)
  function dkZoneFlow(z, to){ const f=DK.zf[z]; if(f){ flowTo(f, to); return; } DK.zf[z]={ from:1-to, cur:1-to, to:to, t0:performance.now(), size:0 }; }
  // a gap where `id` is now, closing: the panels beside it flow into its room (the panel itself has gone from the column)
  function dkVacate(id){
    const s=dkState(), z=dkZoneOf(id); if(!z||s.hidden[id]||!MOTION_OK()) return null; const full=s.w[id]>0?s.w[id]:1;
    const g={ zone:z, at:s.zones[z].indexOf(id), el:document.createElement("div"), kind:"out", full:full, from:full, cur:full, to:0, t0:performance.now() }; g.el.className="dk-gap";
    DK.gaps.push(g); if(!s.zones[z].some(p=>p!==id&&!s.hidden[p])) dkZoneFlow(z, 0); return g;
  }

  // THE PANEL CARRIED. pressed and pulled, the panel becomes the drop: the glass starts as the panel itself, where it is
  // (showing it, as the page was pictured), and gathers into a drop under the pointer, while the room it took closes
  // behind it. the drop stays joined to that closing room by a neck of glass that stretches thinner as it is pulled away,
  // until it parts. it follows the pointer on a critically damped spring, stretching the way it moves and keeping its
  // volume. held over a place it can go, the panels there part and the gap they leave is a pool of glass that reaches for
  // the drop: the two join, and the drop leans into it. let go, the drop flows into the pool, the two are one body, and
  // that body turns into the panel. nothing bounces
  function dkCarry(g, e){
    if(PEER.pool&&PEER.pool!==g) poolDrop(); if(DK.lq&&DK.lq.slab) dkLiquidDone(DK.lq);      // (one still landing lands now)
    const s=dkState(), id=g.id, now=performance.now(), at=g.from||DK.els[g.front].getBoundingClientRect(), out=dkFloatSize(id, at);
    // (a tab pulled out starts as the tab and grows into the drop; a stack lifted starts as the whole panel)
    const r=g.tabOut?g.tabEl.getBoundingClientRect():at, pw=at.width, ph=at.height;
    const w=Math.round(Math.max(170, Math.min(280, pw*0.62))), h=Math.round(Math.max(96, Math.min(170, ph*0.36)));
    let car=$("dk-carrier"); if(!car){ car=document.createElement("div"); car.id="dk-carrier"; document.body.appendChild(car); }
    car.style.cssText="transform:translate("+r.left+"px,"+r.top+"px);width:"+r.width+"px;height:"+r.height+"px;";
    g.stale=g.stale||{}; if(dkZoneOf(g.front)) g.stale[dkZoneOf(g.front)]=1; DK.carry=id;
    // (where it is now, should the drag be called off)
    { const f=s.float[id], z=dkZoneOf(id); if(g.tabOut){ const l=dkTabs(g.front), i=l.indexOf(id); g.was={ tab:l[i?i-1:1], at:i }; } else g.was=f?{ x:f.x, y:f.y }:{ zone:z, at:z?s.zones[z].indexOf(id):0 }; }
    if(g.tabOut){ dkUnstack(id); g.home=null; g.homeTab={ x:r.left, y:r.top, w:r.width, h:r.height, t0:now }; } else g.home=dkVacate(id);
    dkLay(); dkFlowGo();
    const lab=document.createElement("div"); lab.className="dk-slab"; lab.innerHTML="<div class='own'>New Window</div>"; document.body.appendChild(lab);
    const ox=Math.max(18, Math.min(w-18, g.dx/pw*w)), oy=Math.max(14, Math.min(h-14, Math.min(g.dy, 24)/Math.max(24, ph)*h+14));
    g.slab={ held:true, el:lab, car:car, w:w, h:h, ox:ox, oy:oy, x:r.left, y:r.top, cw:r.width, ch:r.height, vx:0, vy:0, vw:0, vh:0, r:12, t:now, mode:"carry", px:e.clientX, py:e.clientY, sx0:e.clientX, sy0:e.clientY, born:now, big:g.tabOut?0:1, vbig:0, out:out, k:g.tabOut?Math.max(r.width/out.w, r.height/out.h):1, vk:0 };
    dkLiquid(g, now);
  }
  // spring one value toward `to` (critically damped: it never passes it)
  function lqSpring(o, k, v, to, w, dt){ const x=o[k], a=w*w*(to-x)-2*w*o[v]; o[v]+=a*dt; o[k]=x+o[v]*dt; }
  // one step of a drop toward where it wants to be ({ x, y, cw, ch, r } with their speeds): wp how stiff its place is, ws
  // its size; it comes back stretched along the way it moves and thinner across it, so a drop keeps its volume
  function lqDropStep(d, tx, ty, tw, th, tr, dt, still, wp, ws){
    if(still){ d.x=tx; d.y=ty; d.cw=tw; d.ch=th; d.r=tr; d.vx=d.vy=0; }
    else { lqSpring(d, "x", "vx", tx, wp, dt); lqSpring(d, "y", "vy", ty, wp, dt); lqSpring(d, "cw", "vw", tw, ws, dt); lqSpring(d, "ch", "vh", th, ws, dt); d.r+=(tr-d.r)*Math.min(1, dt*10); }
    // (a share of its size only while it is small: a panel's width stretched by a sixth threw what is in it off to the side)
    const q=1-(d.calm||0)*.75, ax=Math.min(.16, 24/Math.max(1, d.cw), Math.abs(d.vx)/2200)*q, ay=Math.min(.16, 24/Math.max(1, d.ch), Math.abs(d.vy)/2200)*q, sx=1+ax-ay*.6, sy=1+ay-ax*.6, dw=d.cw*sx, dh=d.ch*sy;
    return { x:d.x+(d.cw-dw)/2, y:d.y+(d.ch-dh)/2, w:dw, h:dh, r:d.r, k:0 };
  }
  // a place a drop can join: a rounded box, its join reaching k, less where the two still lie over each other (there is
  // nothing to bridge there, and a join reaching that far would only swell them)
  function lqPlace(drop, b, k, inset){ const i=inset||0; if(!b||b.width<.5||b.height<.5) return null; const t=Math.min(b.width, b.height);
    const ox=Math.min(drop.x+drop.w, b.right)-Math.max(drop.x, b.left), oy=Math.min(drop.y+drop.h, b.bottom)-Math.max(drop.y, b.top), ov=ox>0&&oy>0?Math.min(ox, oy):0;
    return { x:b.left+i, y:b.top+i, w:Math.max(0, b.width-2*i), h:Math.max(0, b.height-2*i), r:Math.min(12, t/2), k:k*Math.max(.12, 1-ov/(Math.max(1, k)*1.2)) }; }
  function dkLiquid(g, now){
    const sl=g.slab; if(!sl||sl.gone) return; DK.lq=g; const dt=Math.min(1/30, Math.max(1/240, (now-sl.t)/1000)); sl.t=now;
    const still=!MOTION_OK();
    // (what is under the pointer is read before this frame moves anything: read after, every rect asks for the page laid out again)
    if(sl.mode==="carry"&&!still) dkAim(g, now);
    const gp=sl.mode==="carry"?g.gap:sl.into, home=g.home&&DK.gaps.indexOf(g.home)>=0?g.home:null;
    // where the drop wants to be
    // (lifted, it is a small drop; pulled clear it grows back to the panel's own size, and over a place it can go it
    // draws in to the drop again, so the place shows round it)
    // (it draws in over a place only once the pointer has stayed there a moment: passing over places on the way does not pump it)
    if(sl.mode==="carry"){ if(g.over){ if(!sl.overAt) sl.overAt=now; } else sl.overAt=0;
      if(!sl.loose) sl.loose=!g.tabOut||(now-sl.born>120&&Math.hypot(sl.px-sl.sx0, sl.py-sl.sy0)>40);
      const want=sl.loose&&!(g.over&&now-sl.overAt>140)?1:0;
      if(still) sl.big=want; else lqSpring(sl, "big", "vbig", want, 11, dt); }
    const B=Math.max(0, Math.min(1, sl.big)), lp=(a, b)=>a+(b-a)*B; sl.calm=B;      // (panel-sized, it stretches less as it moves)
    const O=sl.out; let tw=lp(sl.w, O.w), th=lp(sl.h, O.h), tx=sl.px-lp(sl.ox, Math.max(18, Math.min(O.w-18, g.dx))), ty=sl.py-lp(sl.oy, Math.max(8, Math.min(28, g.dy))), tr=lp(Math.min(sl.w, sl.h)*0.36, 12);
    const gr=gp&&gp.el.isConnected?gp.el.getBoundingClientRect():null, open=gp&&gp.full>0?Math.min(1, gp.cur/gp.full):0;
    if(sl.mode==="carry"&&gr){ const across=gp.zone==="bottom";
      // (leaning into the pool: drawn toward it across the column, and flattened against it)
      const cx=gr.left+gr.width/2, cy=gr.top+gr.height/2;
      if(across){ tw*=1+.08*open; th*=1-.14*open; } else { th*=1-.1*open; tw*=1+.06*open; }
      tx+=(cx-(tx+tw/2))*(across?.3:.5)*open; ty+=(cy-(ty+th/2))*(across?.5:.3)*open; }
    const jn=g.join&&!g.join.closing?g.join:null;
    if(sl.mode==="carry"&&jn&&jn.el.isConnected){ const b=jn.el.getBoundingClientRect(), open=jn.f.cur;
      // (drawn up under the tab opening for it, and flattened a little against the bar)
      tx+=(b.left+b.width/2-(tx+tw/2))*.35*open; ty+=(b.bottom+10-ty)*.3*open; th*=1-.08*open;
      // (and kept under the bar, so the tabs it joins stay in sight)
      { const below=jn.bar.getBoundingClientRect().bottom+6; if(ty<below) ty+=(below-ty)*Math.min(1, open*1.5); } }
    // (held in the window, whole, however near its edge the pointer goes; with the pointer past the edge it is about to be a window of its own)
    if(sl.mode==="carry"){ tx=Math.max(6, Math.min(window.innerWidth-tw-6, tx)); ty=Math.max(6, Math.min(window.innerHeight-th-6, ty)); g.away=dkAwayAt(sl.px, sl.py); if(g.away&&dkCanOwn(g.id)) paneWarm(g.id, O); }
    if(sl.mode==="land"){ const b=sl.to(); if(b){ tx=b.left; ty=b.top; tw=b.width; th=b.height; tr=sl.toTab?7:12; } }
    const drop=lqDropStep(sl, tx, ty, tw, th, tr, dt, still, sl.mode==="land"?17:34, sl.mode==="land"?17:20), dw=drop.w, dh=drop.h;
    // the places: the room left (its join reaching far, so the neck stretches before it parts) and the places opening or closing
    const bodies=[drop]; const place=(x, k)=>{ if(!x.el.isConnected) return; const b=lqPlace(drop, x.el.getBoundingClientRect(), k, 2); if(b) bodies.push(b); };
    if(home&&home.cur>0) place(home, 70*Math.min(1, home.cur/home.full+.35));
    // (the tab it was pulled from lets go of it, shrinking away where it was; a tab opening for it reaches for it)
    if(g.homeTab){ const ht=g.homeTab, q=1-flowEase(Math.min(1, (now-ht.t0)/420)); if(q>.02){ const tw2=ht.w*q, th2=ht.h*(.4+.6*q); bodies.push({ x:ht.x+(ht.w-tw2)/2, y:ht.y+(ht.h-th2)/2, w:tw2, h:th2, r:Math.min(7, th2/2), k:60*q }); } else g.homeTab=null; }
    const later=[];
    [g.join].concat(g.joinsGone||[]).forEach(j=>{ if(!j) return; const r0=j.el.isConnected?j.el.getBoundingClientRect():null, t=flowAt(j.f, now), w=j.W*j.f.cur; later.push(()=>{ j.el.style.width=w.toFixed(1)+"px"; });
      if(j.closing&&t>=1){ later.push(()=>j.el.remove()); g.joinsGone=(g.joinsGone||[]).filter(x=>x!==j); return; }
      // (where it is now from where it was before it widened: it grows from its left)
      const b=r0?lqPlace(drop, { left:r0.left, top:r0.top, width:w, height:r0.height, right:r0.left+w, bottom:r0.bottom }, 72*j.f.cur, 0):null; if(b){ b.r=7; bodies.push(b); } });
    DK.gaps.filter(x=>x.kind==="in"&&x!==home).slice(0, 2).forEach(x=>place(x, 84*(x.full>0?Math.min(1, x.cur/x.full):0)));
    // turning into the panel: the glass takes on the panel's own material, then gives way to it
    // (the columns that have moved since the page was pictured: the drop shows them as they are now, through clear glass)
    let o={ stale:Object.keys(g.stale||{}).map(z=>$("dk-"+z)).filter(el=>el&&el.offsetParent).map(el=>el.getBoundingClientRect()) };
    // (arriving, the clear drop and the pool become one glass)
    if(sl.mode==="land"&&(sl.into||sl.toTab)) o.merge=Math.min(1, (Math.abs(sl.x-tx)+Math.abs(sl.y-ty)+Math.abs(sl.cw-tw)+Math.abs(sl.ch-th))/90);
    if(sl.mode==="land"&&sl.melt!==undefined){ const m=Math.min(1, (now-sl.melt)/(still?1:300)); o={ fade:1-flowEase(m), merge:o.merge, stale:o.stale }; if(m>=1){ dkLiquidEnd(g); return; } }
    // (hollow to the end: a drop that filled as it let go of the panel hid what is in it for a moment)
    o.hollow=1;
    // (everything is measured: now the page moves)
    later.forEach(f=>f()); if(DK.flowRaf===-1){ DK.flowRaf=0; dkFlowTick(); }
    const drew=lqDraw(bodies, o); sl.el.classList.toggle("lensed", drew);
    // the panel itself, in the drop: laid out at the drop's own size, so what is in it reflows as the drop grows or shrinks and is
    // never cropped or stretched; the glass stretches round it as it moves, and it hangs still in the middle. it is drawn at its own scale, but for the small drop it is over a place and the tab it
    // comes from or goes to: that scale is a spring of its own
    if(sl.held){ const el=DK.els[g.id], small=Math.max(sl.w/O.w, sl.h/O.h), kt=sl.mode==="land"?(sl.toTab?small*.6:1):lp(small, 1);
      if(still) sl.k=kt; else lqSpring(sl, "k", "vk", kt, sl.mode==="land"?17:20, dt); const sc=Math.abs(sl.k-1)<.004?1:Math.max(.05, Math.min(1, sl.k)), W=Math.round(sl.cw/sc), H=Math.round(sl.ch/sc);
      sl.car.style.transform="translate("+drop.x.toFixed(2)+"px,"+drop.y.toFixed(2)+"px)"; sl.car.style.width=dw.toFixed(2)+"px"; sl.car.style.height=dh.toFixed(2)+"px"; sl.car.style.borderRadius=drop.r.toFixed(1)+"px";
      sl.car.classList.toggle("bare", !drew);
      const op=sl.toTab?Math.max(0, Math.min(1, (dh-30)/90)):1;
      // (only what changed is written: the whole style rewritten restyles everything in the panel, every frame)
      const fix="position:absolute;left:0;top:0;margin:0;flex:none;width:"+W+"px;height:"+H+"px;transform-origin:0 0;";
      if(sl.fix!==fix||el.style.position!=="absolute"){ sl.fix=fix; el.style.cssText=fix; sl.sc=sl.op=null; }
      const scs="translate("+((dw-sl.cw)/2).toFixed(1)+"px,"+((dh-sl.ch)/2).toFixed(1)+"px) scale("+sc.toFixed(4)+")", ops=op<1?op.toFixed(3):""; if(scs!==sl.sc){ sl.sc=scs; el.style.transform=scs; } if(ops!==sl.op){ sl.op=ops; el.style.opacity=ops; } }
    sl.el.style.transform="translate("+drop.x.toFixed(1)+"px,"+drop.y.toFixed(1)+"px)"; sl.el.style.width=drop.w.toFixed(1)+"px"; sl.el.style.height=drop.h.toFixed(1)+"px"; sl.el.style.borderRadius=drop.r.toFixed(1)+"px";
    sl.el.classList.toggle("free", sl.mode==="carry"&&!!g.away&&dkCanOwn(g.id)); sl.el.style.opacity=sl.mode==="land"?"0":"";
    if(sl.mode==="land"&&sl.melt===undefined&&sl.ready()){ const d=Math.abs(sl.x-tx)+Math.abs(sl.y-ty)+Math.abs(sl.cw-tw)+Math.abs(sl.ch-th); if(d<(sl.toTab?4:.8)||still||now-sl.landAt>1400) sl.commit(now); }
    requestAnimationFrame(t=>dkLiquid(g, t));
  }
  // (where nothing could take the panel out of it, as with another screen showing by then, it is kept for the next layout)
  function dkCarrierOff(sl){ sl.car.querySelectorAll(":scope>.dk-pane").forEach(el=>{ el.style.cssText=""; $("dk-hold").appendChild(el); }); sl.car.remove(); }
  function dkLiquidDone(g){ const sl=g.slab; if(sl.melt===undefined&&sl.commit) sl.commit(performance.now()); if(g.slab) dkLiquidEnd(g); }
  function dkLiquidEnd(g){ const sl=g.slab; if(!sl) return; sl.gone=true; if(DK.lq===g){ DK.lq=null; if(DK.flowRaf===-1){ DK.flowRaf=0; dkFlowGo(); } } sl.el.remove(); dkCarrierOff(sl); lqClear(); g.slab=null; dkBandsDraw(null); }
  // what is under the pointer while carrying: a place held a moment opens; leaving it closes it again
  function dkAim(g, now){ dkAimAt(g, now); g.over=!!(g.gap||(g.join&&!g.join.closing)||g.candKey); }
  function dkAimAt(g, now){
    const sl=g.slab, x=sl.px, y=sl.py;
    if(g.gap){ const b=g.gap.el.getBoundingClientRect(), m=34; if(x>=b.left-m&&x<=b.right+m&&y>=b.top-m&&y<=b.bottom+m) return; dkGapShut(g); }
    if(g.join&&!g.join.closing){ const b=g.join.bar.getBoundingClientRect(), m=26; if(x>=b.left-m&&x<=b.right+m&&y>=b.top-m&&y<=b.bottom+m) return; dkJoinShut(g); }
    const jt=dkJoinAt(g, x, y);
    if(jt){ if(g.gap) dkGapShut(g); const key="join:"+jt; if(key!==g.candKey){ g.candKey=key; g.candAt=now; } if(now-g.candAt>110) dkJoinOpen(g, jt); return; }
    // (the places are measured once and kept a moment, like the bars above, and again as soon as one opens or shuts)
    const tn=performance.now(); if(!g.bands||g.bandsStale||tn-(g.bandsAt||0)>120){ g.bands=dkBands(g.id); g.bandsAt=tn; g.bandsStale=false; } let b=g.bands.find(b=>x>=b.x&&x<=b.x+b.w&&y>=b.y&&y<=b.y+b.h)||null;
    // (the room it left, while it is still closing, is a place it can go back to)
    const hm=g.home&&DK.gaps.indexOf(g.home)>=0&&g.home.el.isConnected?g.home.el.getBoundingClientRect():null;
    // (once the pointer has been out of it: it is picked up inside it)
    const inHome=hm&&hm.width>6&&hm.height>6&&x>=hm.left&&x<=hm.right&&y>=hm.top&&y<=hm.bottom; if(!inHome) g.leftHome=true;
    if(!b&&inHome&&g.leftHome) b={ zone:g.home.zone, at:g.home.at, home:true };
    const key=b?b.zone+":"+b.at:null; if(key!==g.candKey){ g.candKey=key; g.candAt=now; }
    if(b&&b.home){ dkGapOpen(g, b); return; }
    const lines=JSON.stringify(g.bands.map(b=>[b.x|0, b.y|0])); if(lines!==g.lines){ g.lines=lines; dkBandsDraw(g.bands); }
    // (held a moment, so passing over a place on the way somewhere else does not set the panels moving)
    if(b&&now-g.candAt>110) dkGapOpen(g, b);
  }
  // whose tabs are under the pointer: a shown panel's bar, in a column or a window of this one
  // (the bars are measured once and kept a moment, and again as soon as a place opens or shuts and moves them: measured every
  // move, each one lays the page out again in the middle of the frame)
  function dkJoinAt(g, x, y){
    const now=performance.now();
    if(!g.bars||g.barsStale||now-g.barsAt>120){ const s=dkState(); g.bars=[]; g.barsAt=now; g.barsStale=false;
      for(const id of Object.keys(DK.panes)){ if(id===g.id||s.hidden[id]||dkFrontOf(id)!==id) continue; const f=s.float[id]; if(f&&f.os) continue;
        const el=DK.els[id]; if(!el||!el.offsetParent||el.closest("#dk-hold")||el.closest("#dk-carrier")) continue;
        g.bars.push({ id:id, b:el.querySelector(".dk-bar").getBoundingClientRect() }); } }
    for(const { id, b } of g.bars) if(x>=b.left&&x<=b.right&&y>=b.top+8&&y<=b.bottom+6) return id;
    return null;
  }
  // a tab opens in that bar for the panel carried: a slot that widens on the same spring the gaps flow on
  function dkJoinOpen(g, f){ g.barsStale=g.bandsStale=true;
    if(g.join&&g.join.front===f) return; if(g.join) dkJoinShut(g);
    // (as wide as its tab will be, measured on a tab made the same way; its name shows as it lands in it)
    const bar=DK.els[f].querySelector(".dk-bar"), box=bar.querySelector(".dk-tabs"), slot=document.createElement("span"); slot.className="dk-tab slot";
    slot.innerHTML='<span class="t"></span><span class="dk-b dk-x"><svg viewBox="0 0 24 24" aria-hidden="true"><path d="M5 5l14 14M19 5L5 19"/></svg></span>'; slot.firstChild.textContent=DK.panes[g.id];
    const probe=slot.cloneNode(true); probe.className="dk-tab"; probe.style.cssText="position:absolute;visibility:hidden;"; box.appendChild(probe); const W=Math.ceil(probe.offsetWidth)||90; probe.remove();
    box.appendChild(slot); box.classList.add("many");
    g.join={ front:f, el:slot, bar:bar, at:dkTabs(f).length, W:W, f:{ from:0, cur:0, to:1, t0:performance.now() } };
    const z=dkZoneOf(f); if(z) g.stale[z]=1; dkBandsDraw(null); g.lines=null;
  }
  function dkJoinShut(g){ g.barsStale=g.bandsStale=true; const j=g.join; g.join=null; g.candKey=null; if(!j) return; j.closing=true; flowTo(j.f, 0); (g.joinsGone=g.joinsGone||[]).push(j); }
  function dkGapOpen(g, b){ g.barsStale=g.bandsStale=true;
    const s=dkState(), z=b.zone; let gp=DK.gaps.find(x=>x.zone===z&&x.at===b.at);
    const full=gp&&gp.kind==="out"?gp.full:dkWeight(z, g.id);
    if(gp){ gp.full=full; flowTo(gp, full); }
    else { gp={ zone:z, at:b.at, el:document.createElement("div"), kind:"in", full:full, from:0, cur:0, to:full, t0:performance.now() }; gp.el.className="dk-gap"; DK.gaps.push(gp); }
    if(!s.zones[z].some(p=>p!==g.id&&!s.hidden[p])) dkZoneFlow(z, 1);
    g.gap=gp; g.to=b; g.stale[z]=1; g.lines=null; dkBandsDraw(null); dkLay(); dkFlowGo();
  }
  function dkGapShut(g){ g.barsStale=g.bandsStale=true;
    const s=dkState(), gp=g.gap; g.gap=null; g.to=null; g.candKey=null; if(!gp) return;
    flowTo(gp, 0); if(!s.zones[gp.zone].some(p=>p!==g.id&&!s.hidden[p])) dkZoneFlow(gp.zone, 0); dkFlowGo();
  }
  // let go: into the pool held open, back into the room it left if that is still open under it, or out on its own. the
  // panel stays in the drop until the drop has reached its place, and is handed over there at the size it is drawn at
  function dkLet(g, e, to){          // (`to`: where, when no hand is carrying it: a place { zone, at } or a point { x, y })
    const sl=g.slab, s=dkState(), id=g.id, el=DK.els[id]; sl.mode="land"; sl.landAt=performance.now(); if(e){ sl.px=e.clientX; sl.py=e.clientY; }
    if(to&&to.zone) dkGapOpen(g, to); let gp=g.gap; if(e) g.away=dkAwayAt(e.clientX, e.clientY); if(!e) e={ clientX:-1e4, clientY:-1e4 }; if(!gp&&g.home&&DK.gaps.indexOf(g.home)>=0){ const b=g.home.el.getBoundingClientRect(); if(b.width>4&&b.height>4&&e.clientX>=b.left&&e.clientX<=b.right&&e.clientY>=b.top&&e.clientY<=b.bottom){ gp=g.home; flowTo(gp, gp.full); dkFlowGo(); } }
    // (let go over a place before it had opened, as a quick flick does: it opens now and the drop goes there)
    if(!gp&&!(g.join&&!g.join.closing)){ const x=e.clientX, y=e.clientY, jt=dkJoinAt(g, x, y);
      if(jt) dkJoinOpen(g, jt); else { const b=dkBands(g.id).find(b=>x>=b.x&&x<=b.x+b.w&&y>=b.y&&y<=b.y+b.h); if(b){ dkGapOpen(g, b); gp=g.gap; } } }
    dkBandsDraw(null); if(gp||(g.join&&!g.join.closing)) paneCool(id);
    const hand=(now, put)=>{ const fin=sl.to(); sl.to=()=>fin; sl.held=false; DK.carry=null; DK.from={ id:id }; dkMoveKeep(el, put); DK.from=null; dkCarrierOff(sl); sl.melt=now; };      // (the carrier's glass goes with it, or it would lie over the panel)
    const jn=g.join&&!g.join.closing?g.join:null;
    // into a stack's tabs: the drop flows into the tab opened for it, the panel drawing in to it as its name comes up there;
    // then it is that stack's shown tab, the lozenge sliding over to it
    if(jn){ const f=jn.front; sl.toTab=jn; jn.el.classList.add("named"); sl.to=()=>jn.el.isConnected?jn.el.getBoundingClientRect():null; sl.ready=()=>jn.f.cur===jn.f.to;
      sl.commit=now=>hand(now, ()=>{ const from=dkThumbAt(f, id); jn.el.remove(); g.join=null;
        // (a floating window of several tabs brings them all)
        const rest=dkTabs(id).filter(x=>x!==id); delete s.stacks[id]; dkTake(id); delete s.float[id]; let to=f; rest.concat([id]).forEach((x, i)=>{ dkStack(x, to, jn.at+i); to=x; }); DK.thumbFrom=from; dkLay(); dkShown(id); dkFrontIn(id); }); return; }
    if(gp){ gp.keep=true; sl.into=gp; sl.to=()=>gp.el.isConnected?gp.el.getBoundingClientRect():null; sl.ready=()=>gp.cur===gp.to&&!DK.zf[gp.zone];
      sl.commit=now=>{ s.w[id]=gp.full; DK.gaps=DK.gaps.filter(x=>x!==gp); hand(now, ()=>dkDock(id, gp.zone, gp.at)); };
      return; }
    // out on its own: afloat right where it is; past the window's edge, in a window of its own, the drop waiting at the edge
    // it left by until that window is up
    const own=to?!!to.own:g.away&&dkCanOwn(id), O=sl.out, px=to?to.x:sl.px-Math.max(18, Math.min(O.w-18, g.dx)), py=to?to.y:sl.py-Math.max(8, Math.min(28, g.dy)), inX=Math.max(6, Math.min(window.innerWidth-O.w-6, px)), inY=Math.max(6, Math.min(window.innerHeight-O.h-6, py));
    if(!own) paneCool(id); dkFloat(id, Math.round(own||to?px:inX), Math.round(own||to?py:inY), own, O); const f=s.float[id];
    sl.to=own?()=>({ left:inX, top:inY, width:O.w, height:O.h }):()=>({ left:f.x, top:f.y, width:f.w, height:f.h });
    sl.ready=own?()=>!!PEER.shown[id]||performance.now()-sl.landAt>4600:()=>true; sl.commit=now=>hand(now, ()=>dkLay());
  }
  // a drag called off: back to its tab, its place in the column, or where it floated
  function dkBack(g){
    if(g.gap) dkGapShut(g); if(g.join) dkJoinShut(g); paneCool(g.id); const w=g.was;
    if(w.tab&&dkFrontOf(w.tab)&&DK.els[dkFrontOf(w.tab)].getClientRects().length){ dkJoinOpen(g, dkFrontOf(w.tab)); g.join.at=w.at; dkLet(g, null); } else dkLet(g, null, w.zone||w.x!==undefined?w:dkPlaceOf(g.id));
  }
  function dkUp(e){
    if(DK.sizeRaf){ cancelAnimationFrame(DK.sizeRaf); dkSized(); }      // (the last place the pointer was moved to, not yet laid out)
    const g=DK.drag; if(!g) return; DK.drag=null; document.body.classList.remove("dk-busy", "dk-sizing"); dkBandsDraw(null); if(g.el) g.el.classList.remove("on");
    if(g.kind!=="pane") dkgLet();
    if(g.kind==="pane"){ if(!g.moved){ if(g.tab) dkTabShow(g.tab); } else if(g.slab){ if(e.type==="pointercancel") dkBack(g); else dkLet(g, e); } return; }      // (the glass carried lands, and becomes the panel where it now is)
    if(g.kind==="edge"&&g.detents){ const s=dkState(), v=s.csize.bottom||0, T=g.total;      // (the sheet let go: it settles folded, at half or full, whichever is nearest)
      if(v<T*0.22){ s.csize.bottom=Math.round(T*0.48); DKC.detent="fold"; } else if(v>T*0.78){ s.csize.bottom=Math.round(T*0.48); DKC.detent="full"; } else DKC.detent="half"; }
    dkLay(); if(g.kind!=="size"||g.id==="timeline") trailLanes();
  }
  // a panel's outline: a tab as wide as what its bar holds, the panel's body under it, and the bar beside the tab faint, the
  // place the panel is docked in (a panel too small for the step, or not one of the floating glass ones, keeps its whole shape)
  function dkCut(el){
    const bar=el.querySelector(":scope>.dk-bar"), on=!!bar&&document.documentElement.dataset.layout==="detached"&&!document.documentElement.dataset.compact&&!el.classList.contains("solo")&&!!el.offsetParent
      &&(el.classList.contains("float")||el.parentNode.classList.contains("dk-zone"));
    let svg=el.querySelector(":scope>.dk-cut");
    if(!on){ if(el.classList.contains("cut")){ el.classList.remove("cut", "stepped"); el._cut=null; } if(svg) svg.remove(); return; }
    el.classList.add("cut");      // (it puts the bar's buttons beside its tabs, which is what is measured)
    const w=el.offsetWidth, h=el.offsetHeight, b=bar.offsetHeight, R=parseFloat(getComputedStyle(el).borderTopLeftRadius)||12, f=7; let t=0;
    Array.from(bar.children).forEach(c=>{ if(!c.classList.contains("spacer")&&c.offsetWidth) t=Math.max(t, c.offsetLeft+c.offsetWidth); });
    t=Math.ceil(t+6);
    const whole="M0 "+R+"A"+R+" "+R+" 0 0 1 "+R+" 0H"+(w-R)+"A"+R+" "+R+" 0 0 1 "+w+" "+R+"V"+(h-R)+"A"+R+" "+R+" 0 0 1 "+(w-R)+" "+h+"H"+R+"A"+R+" "+R+" 0 0 1 0 "+(h-R)+"Z";
    const stepped=!(t+R+f+R>w||h<b+2*R||b<R+f);
    const d=!stepped?whole
      :"M0 "+R+"A"+R+" "+R+" 0 0 1 "+R+" 0H"+(t-R)+"A"+R+" "+R+" 0 0 1 "+t+" "+R+"V"+(b-f)+"A"+f+" "+f+" 0 0 0 "+(t+f)+" "+b+"H"+(w-R)+"A"+R+" "+R+" 0 0 1 "+w+" "+(b+R)
        +"V"+(h-R)+"A"+R+" "+R+" 0 0 1 "+(w-R)+" "+h+"H"+R+"A"+R+" "+R+" 0 0 1 0 "+(h-R)+"Z";
    if(el._cut===d) return; el._cut=d;
    el.style.setProperty("--cut-t", t+"px"); el.style.setProperty("--cut-b", b+"px"); el.classList.toggle("stepped", stepped);
    // (the slot's own edge, from the tab's top to where the body's corner begins: drawn faint, as the mask leaves it)
    const slot=stepped?"M"+(t-R)+" 0H"+(w-R)+"A"+R+" "+R+" 0 0 1 "+w+" "+R+"V"+(b+R):"";
    if(!svg){ const id="dkc-"+el.dataset.pane; el.insertAdjacentHTML("beforeend", "<svg class='dk-cut' aria-hidden='true'><defs><linearGradient id='"+id+"' x1='0' y1='0' x2='.55' y2='1'>"
        +"<stop offset='0' style='stop-color:var(--rim)'/><stop offset='.22' style='stop-color:var(--rim-lo)'/><stop offset='.48' style='stop-color:transparent'/>"
        +"<stop offset='.7' style='stop-color:transparent'/><stop offset='1' style='stop-color:var(--rim-lo)'/></linearGradient></defs><path fill='none' stroke='url(#"+id+")' stroke-width='2' vector-effect='non-scaling-stroke'/>"
        +"<path class='slot' fill='none' stroke='url(#"+id+")' stroke-width='2' vector-effect='non-scaling-stroke'/></svg>");
      svg=el.querySelector(":scope>.dk-cut"); }
    const ps=svg.querySelectorAll("path"); ps[0].setAttribute("d", d); ps[1].setAttribute("d", slot);
    svg.setAttribute("viewBox", "0 0 "+w+" "+h); svg.setAttribute("preserveAspectRatio", "none");
  }
  function dkCuts(){ Object.values(DK.els).forEach(dkCut); }
  // ── RESIZING, AS GLASS. a pill of glass sits in the gap under the pointer and runs along it with the pointer; held, it
  // swells and stretches with how fast it is pulled. the panels being resized give like a squeezed balloon: their moving edge
  // trails the pointer a little with how fast it moves, they draw in or bulge across to keep their volume, and they wobble
  // back to shape when let go. every motion is a spring stepped on the page's own frames.
  const DKG={ el:null, gap:null, held:false, px:0, py:0, lx:null, ly:null, vx:0, vy:0, raf:0, sq:[],
    at:{ p:0, v:0 }, len:{ p:34, v:0 }, thick:{ p:5, v:0 }, op:{ p:0, v:0 }, give:{ p:0, v:0 } };
  function dkgSpring(m, to, k, c){ m.v=(m.v+(to-m.p)*k)*c; m.p+=m.v; return Math.abs(m.v)>0.002||Math.abs(to-m.p)>0.002; }
  // (the gaps a handle runs in: between the panels and the stage, between two panels, and a floating panel's sides)
  function dkgGapAt(t){ const g=t&&t.closest?t.closest(".dk-split, .dk-pane.float>.dk-rs.e, .dk-pane.float>.dk-rs.w, .dk-pane.float>.dk-rs.s"):null; return g; }
  // which way into a panel the pill sits from the gap: -1 before it, 1 after it, 0 between two panels (a floating panel's
  // own handle is inside it already, so its side says the way in)
  function dkgSide(gap, r, up){
    if(gap.classList.contains("dk-rs")) return gap.classList.contains("w")?1:-1;
    const pane=(x, y)=>{ const el=document.elementFromPoint(x, y); return !!(el&&el.closest&&el.closest(".dk-pane")); };
    const a=up?pane(r.left-3, DKG.py):pane(DKG.px, r.top-3), b=up?pane(r.right+3, DKG.py):pane(DKG.px, r.bottom+3);
    return a===b?0:a?-1:1;
  }
  function dkgOver(e){
    DKG.px=e.clientX; DKG.py=e.clientY;
    if(DK.drag&&DK.drag.kind==="pane"){ DKG.gap=null; dkgRun(); return; }
    if(!DKG.held){ const g=document.documentElement.dataset.layout==="detached"?dkgGapAt(e.target):null; if(g!==DKG.gap){ if(g&&!DKG.gap) DKG.at.p=NaN; DKG.gap=g; } }
    dkgRun();
  }
  // a resize begins: the handle is held, and the panels it moves are the ones that give
  // (a script's box holds all of its text, which a new width lays out again whole: while a panel is resized the box keeps its
  // width, as what shows is the coloured text over it)
  function dkCodeStill(on){ const ta=$("trail-code-text"); if(!ta) return; if(!on) ta.style.removeProperty("width"); else if(ta.offsetParent&&!HX.wrap) ta.style.width=ta.offsetWidth+"px"; }
  function dkgHold(g){ dkCodeStill(true);
    DKG.held=true; DK.squeeze=true; DKG.gap=g.el||DKG.gap; DKG.lx=null; DKG.ly=null; const s=dkState(), sq=[];
    const add=(id, axis, sign, end)=>{ const el=DK.els[id]; if(el) sq.push({ el:el, axis:axis, sign:sign, end:end, w:el.offsetWidth, h:el.offsetHeight, e:{ p:0, v:0 } }); };
    const shown=z=>s.zones[z].filter(id=>!s.hidden[id]&&dkFrontOf(id)===id);
    if(g.kind==="edge"){ const z=g.zone; shown(z).forEach(id=>add(id, z==="bottom"?"y":"x", z==="left"?1:-1, z==="left"?"0%":"100%")); }
    else if(g.kind==="between"){ const ax=g.across?"x":"y"; add(g.a, ax, 1, "0%"); add(g.b, ax, -1, "100%"); }
    else if(g.kind==="size"){ if(g.how.indexOf("e")>=0) add(g.id, "x", 1, "0%"); if(g.how.indexOf("w")>=0) add(g.id, "x", -1, "100%"); if(g.how.indexOf("s")>=0) add(g.id, "y", 1, "0%"); }
    DKG.sq.forEach(q=>{ if(sq.every(n=>n.el!==q.el)) sq.push(Object.assign(q, { done:true })); }); DKG.sq=sq; dkgRun();
  }
  function dkgLet(){ dkCodeStill(false); DKG.held=false; DKG.gap=dkgGapAt(document.elementFromPoint(DKG.px, DKG.py)); dkgRun(); }
  function dkgRun(){ if(!DKG.raf) DKG.raf=requestAnimationFrame(dkgFrame); }
  function dkgFrame(){
    DKG.raf=0; const motion=MOTION_OK();
    if(!DKG.el){ DKG.el=document.createElement("div"); DKG.el.id="dk-grip"; document.body.appendChild(DKG.el); }
    // the pointer's speed, eased: what stretches the handle and squeezes the panels
    const vx=DKG.lx===null?0:DKG.px-DKG.lx, vy=DKG.ly===null?0:DKG.py-DKG.ly; DKG.lx=DKG.px; DKG.ly=DKG.py;
    DKG.vx+=(vx-DKG.vx)*0.35; DKG.vy+=(vy-DKG.vy)*0.35;
    let busy=Math.abs(DKG.vx)>0.05||Math.abs(DKG.vy)>0.05;
    const gap=DKG.gap&&DKG.gap.isConnected?DKG.gap:null, r=gap?gap.getBoundingClientRect():null, up=!!r&&r.height>=r.width;
    if(r){
      const along=up?DKG.py:DKG.px, lo=(up?r.top:r.left)+DKG.len.p/2+6, hi=(up?r.bottom:r.right)-DKG.len.p/2-6, to=hi>lo?Math.max(lo, Math.min(hi, along)):(lo+hi)/2;
      if(isNaN(DKG.at.p)){ DKG.at.p=to; DKG.at.v=0; }
      const speed=Math.abs(up?DKG.vy:DKG.vx);
      busy=dkgSpring(DKG.at, to, motion?0.3:1, motion?0.62:0)||busy;
      busy=dkgSpring(DKG.len, (DKG.held?46:34)+Math.min(44, speed*1.6), motion?0.22:1, motion?0.6:0)||busy;
      busy=dkgSpring(DKG.thick, DKG.held?7-Math.min(2, speed*0.08):5, motion?0.25:1, motion?0.6:0)||busy;
      if(DKG.sideOf!==gap){ DKG.sideOf=gap; DKG.side=dkgSide(gap, r, up); }
      const lo2=up?r.left:r.top, hi2=up?r.right:r.bottom, own=gap.classList.contains("dk-rs"), s=DKG.side;
      const across=!s?(lo2+hi2)/2:(own?(s<0?hi2:lo2):(s<0?lo2:hi2))+s*7;
      const cx=up?across:DKG.at.p, cy=up?DKG.at.p:across, w=up?DKG.thick.p:DKG.len.p, h=up?DKG.len.p:DKG.thick.p;
      DKG.el.style.width=w+"px"; DKG.el.style.height=h+"px"; DKG.el.style.transform="translate("+(cx-w/2)+"px,"+(cy-h/2)+"px)";
    }
    busy=dkgSpring(DKG.op, r?1:0, 0.3, 0.55)||busy; DKG.el.style.opacity=Math.max(0, Math.min(1, DKG.op.p)); DKG.el.classList.toggle("held", DKG.held);
    // the panels: the edge trails the pointer by its speed across the gap, and springs back past its place and settles
    const dpr=window.devicePixelRatio||1;
    DKG.sq=DKG.sq.filter(q=>{
      const v=q.axis==="x"?DKG.vx:DKG.vy, to=motion&&DKG.held&&!q.done?Math.max(-0.025, Math.min(0.025, -q.sign*v*0.002)):0;
      const moving=motion&&dkgSpring(q.e, to, 0.16, 0.8);
      const e=q.e.p, along=1+e, across=1-e*0.45;
      const sides=["--sq-t","--sq-r","--sq-b","--sq-l"];
      if(!moving&&!DKG.held&&Math.abs(e)<0.0005){ sides.forEach(k=>q.el.style.removeProperty(k)); return false; }
      // (the panel's own edges are moved, not the panel scaled: a scaled panel is its picture stretched, and comes out soft;
      // the end held still is the one the origin names, the other gives, and the sides come in by half the give across)
      const px=v=>Math.round(v*dpr)/dpr+"px", A=q.axis==="x"?q.w:q.h, C=q.axis==="x"?q.h:q.w, give=px(-(along-1)*A), side=px((1-across)*C/2);
      const [s0, s1, c0, c1]=q.axis==="x"?["--sq-l","--sq-r","--sq-t","--sq-b"]:["--sq-t","--sq-b","--sq-l","--sq-r"];
      q.el.style.setProperty(q.end==="0%"?s1:s0, give); q.el.style.setProperty(q.end==="0%"?s0:s1, "0px");
      q.el.style.setProperty(c0, side); q.el.style.setProperty(c1, side);
      busy=true; return true;
    });
    const was=DK.squeeze; DK.squeeze=DKG.held||DKG.sq.length>0; if(was&&!DK.squeeze) dkCuts();
    if(busy||DKG.held) dkgRun();
  }
  function dkStart(){               // (once: take hold of the panels, then lay them out)
    document.querySelectorAll(".dk-pane").forEach(el=>{ DK.els[el.dataset.pane]=el; });
    if(window.ResizeObserver){ const ro=new ResizeObserver(es=>es.forEach(e=>{ const p=e.target.closest(".dk-pane"); if(p) dkCut(p); }));
      Object.values(DK.els).forEach(el=>{ ro.observe(el); const tabs=el.querySelector(":scope>.dk-bar>.dk-tabs"); if(tabs) ro.observe(tabs); }); }
    window.addEventListener("pointermove", dkgOver, { passive:true });
    document.querySelectorAll(".dk-tuck").forEach(g=>g.addEventListener("pointerdown", dkTuckDown));
    const root=$("screen-trail"); root.addEventListener("pointerdown", dkDown); window.addEventListener("pointermove", dkMove); window.addEventListener("pointerup", dkUp); window.addEventListener("pointercancel", dkUp);
    root.addEventListener("dblclick", e=>{ const bar=e.target.closest&&e.target.closest(".dk-bar"); if(!bar||e.target.closest(".dk-b")) return; const id=bar.parentNode.dataset.pane; dkGo(id); });
    setTimeout(dkLay, 0); zoomStart();
    root.addEventListener("dblclick", e=>{ const key=e.target.closest&&e.target.closest(".tv-key"), lane=key&&key.closest(".tv-lane"); if(!key||!lane||!lane.dataset.layer) return; const now=trailNow(), l=now&&now.move&&(now.move.layers||[]).find(x=>x.id===lane.dataset.layer); if(l&&l.type==="FRAME_SCRIPT") edOpenFrame(l.id, key.dataset.key); });
    if(document.readyState==="complete") peerStart(); else window.addEventListener("load", peerStart);     // (once the whole page is here: a panel's window shows the editor at once)
  }
  // ── A PANEL IN A WINDOW OF ITS OWN is this same page again, in a second window, showing that one panel and nothing
  // else. every window holds the whole editor, so what is done in one has to reach the others: after anything is done
  // (a click, a key, a frame of Play) a window tells the rest what changed of what the editor is on (the animation, the
  // frame, what is picked, the unsaved edits), and they take it and redraw. only the main window talks to the app: a
  // panel's window hands it what it wants asked, and the main window hands on what comes back
  const PEER = { pane:window.__PANE__||null, win:{}, out:{}, warm:{}, drawn:{}, shown:{}, showing:{}, closing:{}, n:0, last:{}, soon:0 };
  // a panel's window is a page of its own, which takes a moment to load: it is opened out of sight as soon as it looks to be
  // wanted (the panel carried past this window's edge) and shown once it has drawn what the editor holds, so it comes up whole
  function paneWarm(id, size){ if(PEER.warm[id]) return; paneClose(id); PEER.warm[id]=++PEER.n; const z=size||dkState().float[id];
    ipcSend("@@pane:open:"+JSON.stringify({ id:id, title:DK.panes[id], x:z.x||80, y:z.y||80, w:z.w, h:z.h })); }
  function paneShow(id){ const n=PEER.warm[id], go=()=>{ const f=dkState().float[id]; if(!f||!f.os||PEER.shown[id]||PEER.warm[id]!==n) return; ipcSend("@@pane:show:"+JSON.stringify({ id:id, x:f.x, y:f.y })); setTimeout(()=>{ if(PEER.warm[id]===n) PEER.shown[id]=1; }, 50); };
    if(PEER.drawn[id]) go(); else { PEER.showing[id]=go; setTimeout(go, 4000); } }      // (one that never says it has drawn is shown all the same)
  function paneShut(id){ [PEER.warm, PEER.drawn, PEER.shown, PEER.showing, PEER.out].forEach(m=>{ delete m[id]; }); PEER.closing[id]=setTimeout(()=>paneClose(id), 60); }      // (a moment later: the panel is on this page first)
  function paneClose(id){ if(PEER.closing[id]){ clearTimeout(PEER.closing[id]); delete PEER.closing[id]; ipcSend("@@pane:close:"+id); } }
  function paneCool(id){ if(PEER.warm[id]&&!PEER.win[id]) paneShut(id); }
  function peerSend(to, msg){ if(window.ipc&&window.ipc.postMessage) window.ipc.postMessage("@@peer:"+JSON.stringify({ to:to, msg:msg })); }
  function peerCall(to, fn, args){ peerSend(to, { call:{ fn:fn, args:args||[] } }); }
  function peerAny(){ return !!PEER.pane||Object.keys(PEER.win).length>0; }
  function peerOwns(id){ return PEER.pane?PEER.pane===id:!PEER.win[id]; }     // (is that panel shown in THIS window)
  function peerState(){             // what the editor is on, as the other windows need it
    return { entry:TRAIL.entry, anim:TRAIL.anim||null, frame:TRAIL.frame, also:TRAIL.also||[], entityOpen:TRAIL.entityOpen||null, fileSel:TRAIL.fileSel||null, code:TRAIL.code, run:TRAIL.run, grid:TRAIL.grid,
      most:TRAIL.most||0, hidden:TRAIL.hidden||{}, sel:ED.sel||null, keys:ED.keys||{}, playing:!!(TRAIL.playing||TRAIL.peerPlaying), open:ED.open||{}, tabs:TRAIL.tabs||null, edits:TRAIL.edits||{}, ops:ED.ops||{}, shapes:edShapesNow(), tops:ED.tops||{}, typed:PEER.pane==="script"?codeTyped():undefined, clip:ED.clip||null, anims:ED.anims||null, rows:peerOwns("script")?(HX.rows||null):undefined, vx:TRAIL.vx||0, vy:TRAIL.vy||0 };
  }
  function peerSoon(){ if(!peerAny()||window.__peerQuiet) return; clearTimeout(PEER.soon); PEER.soon=setTimeout(peerTell, 0); }
  function peerTell(all){          // say what changed since the last telling (all: everything, to a window just opened)
    if(!TRAIL.data) return; const now=peerState(), diff={}; let any=false;
    Object.keys(now).forEach(k=>{ if(now[k]===undefined) return; const j=JSON.stringify(now[k]); if(all||PEER.last[k]!==j){ PEER.last[k]=j; diff[k]=now[k]; any=true; } });
    if(any) peerSend(all||"all", { state:diff });
  }
  function peerTake(st){            // what another window says the editor is on now
    const had={}; Object.keys(st).forEach(k=>{ PEER.last[k]=JSON.stringify(st[k]); had[k]=1; });
    if(had.typed&&!PEER.pane){ PEER.typed=st.typed; if(Object.keys(st).length===1) return; }      // (typed in the Script window and not run: unsaved work like the rest)
    if(had.ops) edTake(st.ops); if(had.shapes) edShapesTake(st.shapes); if(had.tops) ED.tops=st.tops; if(had.edits) editsTake(st.edits);
    ["entry","anim","frame","also","entityOpen","fileSel","code","run","grid","most","hidden","open","tabs","vx","vy"].forEach(k=>{ if(had[k]) TRAIL[k]=st[k]; });
    if(had.open) ED.open=st.open; if(had.sel) ED.sel=st.sel; if(had.keys) ED.keys=st.keys; if(had.playing) TRAIL.peerPlaying=st.playing&&!TRAIL.playing; if(had.clip) ED.clip=st.clip; if(had.anims){ ED.anims=st.anims; trailLibrary(); } if(had.rows){ HX.rowsPeer=st.rows; if(!peerOwns("script")){ hxRowsDraw(st.rows); if(!PEER.pane) hxConsoleAuto(st.rows?hxErrSig(st.rows.errs?[String(st.rows.errs)]:[], st.rows.game):""); } }
    if(!TRAIL.data) return;
    if(had.edits||had.ops||had.shapes||had.run||had.entry||had.anim){ TRAIL.sims={}; } if(had.edits||had.tops){ palRetint(); palDraw(); }
    if(had.entityOpen||had.fileSel||had.also||had.entry||had.anim){ trailTree(); trailLibrary(); }
    if(had.grid) trailSwitch("trail-grid", TRAIL.grid);
    const typing=document.activeElement===$("trail-code-text"); if((had.code||had.edits||had.entry)&&!typing) trailCodeFill();
    if(had.frame&&Object.keys(st).length===1){ trailStage(); return; }
    trailDraw();
  }
  function edTake(ops){             // another window's layer and box edits, made here too
    const d=TRAIL.data; if(!d){ ED.ops=ops; return; } const touched={};
    const put=(o, value)=>{ const move=d.moves[o.move]; if(!move) return; edFind(move, o.list, o.id).forEach(x=>{ x[o.field]=value; }); touched[o.move]=move; };
    Object.keys(ED.ops).forEach(k=>{ if(!ops[k]) put(ED.ops[k], ED.ops[k].was); });
    Object.keys(ops).forEach(k=>{ if(!ED.ops[k]||ED.ops[k].value!==ops[k].value) put(ops[k], ops[k].value); });
    ED.ops=ops; Object.keys(touched).forEach(n=>edRebuild(touched[n]));
  }
  window.onPeer = function(from, msg){
    if(!msg) return;
    if(msg.ipc&&!PEER.pane){ if(String(msg.ipc).indexOf("@@game:view:")!==0) ipcSend(msg.ipc); return; }                       // (a panel's window wants the app asked something)
    if((msg.hello||msg.drawn)&&!PEER.pane&&!PEER.warm[from]) return;
    if(msg.hello&&!PEER.pane){ PEER.out[from]=true; peerCall(from, "onGamesLooked", [CFG]); trailCodeFlush();                           // (a panel's window is up: everything the editor holds goes to it)
      if(TRAIL.data){ peerCall(from, "onTrailView", [TRAIL.data, null]); peerSend(from, { docs:TRAIL.docs||{}, home:1 }); peerTell(from); }
      if(HX.apiFm) peerCall(from, "onTrailApi", [HX.apiFm]); if(HX.apiAs3) peerCall(from, "onTrailAs3Api", [HX.apiAs3]); if(HX.game) peerCall(from, "onTrailErrors", [HX.game]); peerSend(from, { draw:1 }); return; }
    if(msg.draw){ setTimeout(()=>{ void document.body.offsetHeight; peerSend("main", { drawn:1 }); }, 0); return; }
    if(msg.drawn&&!PEER.pane){ PEER.drawn[from]=1; const go=PEER.showing[from]; delete PEER.showing[from]; if(go) go(); return; }
    if(msg.state&&msg.state.rows!==undefined) PEER.rowsFrom=from;
    window.__peerQuiet=(window.__peerQuiet||0)+1;
    try{
      if(msg.docs){ TRAIL.docs=msg.docs; }
      if(msg.state) peerTake(msg.state);
      if(msg.call&&typeof window[msg.call.fn]==="function") window[msg.call.fn].apply(window, msg.call.args||[]);
    } finally { window.__peerQuiet--; }
  };
  // the main window: what the app hands back goes on to the panels' windows as well
  function peerRelay(){
    Object.keys(window).filter(k=>/^on(Trail|Setup|GamesLooked)/.test(k)&&typeof window[k]==="function").forEach(k=>{ const own=window[k];
      window[k]=function(){ const r=own.apply(this, arguments); if(r!==false&&!PEER.pane&&Object.keys(PEER.out).length&&!window.__peerQuiet){ peerCall("all", k, Array.prototype.slice.call(arguments)); peerSoon(); } return r; }; });
  }
  window.onPaneSized = function(id, w, h){ const f=dkState().float[id]; if(f&&f.os){ f.w=Math.round(w); f.h=Math.round(h); dkKeep(); } };      // (its window resized: that is its size next time)
  window.onPaneClosed = function(id){ delete PEER.win[id]; paneShut(id); const s=dkState(); if(s.float[id]) dkGo(id); if(id==="script") trailCodeFill(); };     // (its window was closed: the panel is back in the main one)
  // a panel's window dragged over a place it can dock opens that place, and let rest there the panel flows into it. (the app is
  // told where the window is as it moves, not when it is let go of: a short stillness over the place is the letting go)
  function poolDrop(){ clearTimeout(PEER.snapT); const p=PEER.pool; PEER.pool=null; if(p&&p.gap){ p.gap.el.classList.remove("pool"); dkGapShut(p); } }
  window.onPaneMoved = function(id, x, y){
    const s=dkState(), f=s.float[id]; if(!f||!f.os) return; f.x=Math.round(x); f.y=Math.round(y); dkKeep();
    if(dkCompactMode()||DK.lq||DK.drag||s.hidden[id]||!$("dk-root").getClientRects().length){ poolDrop(); return; } if(PEER.pool&&PEER.pool.id!==id) poolDrop(); let p=PEER.pool;
    const over=p&&p.gap&&p.gap.el.isConnected?p.gap.el.getBoundingClientRect():null, px=x+70, py=y+14, m=34; clearTimeout(PEER.snapT);
    if(!over||px<over.left-m||px>over.right+m||py<over.top-m||py>over.bottom+m){
      const to=dkBands(id).find(b=>px>=b.x&&px<=b.x+b.w&&py>=b.y-24&&py<=b.y+b.h+10)||null;
      poolDrop(); if(!to) return; p=PEER.pool={ id:id, stale:{} }; dkGapOpen(p, to); p.gap.el.classList.add("pool"); }
    PEER.snapT=setTimeout(()=>{ const f=dkState().float[id]; if(!p.gap||!f||!f.os||dkState().hidden[id]||DK.drag||DK.lq){ poolDrop(); return; } PEER.pool=null; if(MOTION_OK()) dkCome(id, null, p); else { const b=p.gap; dkGapShut(p); dkDock(id, b.zone, b.at); } }, 420);
  };
  // test hooks: what this window holds, said to the main one; and something done here as if by hand
  window.peerProbe = function(tag){ peerCall("main", "onPeerProbe", [{ tag:tag, pane:PEER.pane, solo:document.body.classList.contains("solo"), data:!!TRAIL.data, entry:TRAIL.entry, frame:TRAIL.frame, lanes:$("trail-lanes").children.length,
    rows:HX.rowsPeer?HX.rowsPeer.head:(HX.rows?HX.rows.head:null), api:!!HX.api, w:window.innerWidth, h:window.innerHeight }]); };
  window.hxTestSet = function(text){ const ta=$("trail-code-text"); ta.value=text; hxInput(true); };
  window.peerDo = function(fn, args){ setTimeout(()=>{ window[fn].apply(window, args||[]); peerSoon(); }, 0); };
  function peerStart(){
    if(PEER.pane){                  // this window is one panel: it fills the window, and says it is here
      document.body.classList.add("solo"); document.documentElement.classList.add("solo"); showScreen("trail");
      const el=DK.els[PEER.pane]; if(el){ el.classList.add("solo"); $("dk-solo").appendChild(el); document.title=(DK.panes[PEER.pane]||"Panel")+" - Peptide"; }
      window.addEventListener("resize", ()=>{ if(DK.paneRaf) return; DK.paneRaf=requestAnimationFrame(()=>{ DK.paneRaf=0; dkDrawn(); if(PEER.pane==="timeline") trailLanes(); }); });
      peerSend("main", { hello:1 });
    }
    ["pointerup","keyup","input","change","click","wheel"].forEach(ev=>window.addEventListener(ev, peerSoon, true));
  }
