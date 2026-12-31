  // ── SIZES. the timeline, the stage and the script each have a size of their own: Ctrl (or a pinch) and the wheel over
  // one changes it, and so do the "- 100% +" beside it (the number puts it back). kept for next time
  const ZOOM = { timeline:{ v:100, steps:[50,75,100,125,150,200,300,400] }, stage:{ v:100, steps:[25,50,75,100,150,200,300,400,600,800] }, script:{ v:100, steps:[60,70,80,90,100,115,130,150,175,200] }, palette:{ v:100, steps:[50,75,100,150,200,300,400,600,800,1200,1600] } };
  try{ const kept=JSON.parse(prefGet("peptide.editor.zoom")||"{}"); Object.keys(ZOOM).forEach(n=>{ if(kept[n]>0) ZOOM[n].v=kept[n]; }); }catch(x){}
  function phoneTouch(){ return !!document.documentElement.dataset.compact&&!!window.matchMedia&&matchMedia("(pointer:coarse)").matches; }
  function zoomApply(name){
    const z=ZOOM[name]; document.querySelectorAll('.zm[data-zoom="'+name+'"] .pct').forEach(b=>{ b.textContent=Math.round(z.v)+"%"; });
    const ph=phoneTouch();      // (a finger: frames as wide as one, rows tall enough, code big enough that the phone does not zoom in on it)
    if(name==="timeline"){ const el=$("trail-lanes"); if(el){ el.classList.toggle("tight", z.v<75); const side=ph&&document.documentElement.dataset.compact==="wide"; el.style.setProperty("--tz", (z.v/200*(side?1.5:ph?1.9:1)).toFixed(3)); el.style.setProperty("--cw", (z.v*0.08*(side?2:ph?3:1)).toFixed(2)+"px"); const h=$("trail-head"); if(h) delete h._cw; } }
    if(name==="stage"){ if(TRAIL.data) trailStage(); }
    if(name==="palette") palPaint();
    if(name==="script"){ const k=z.v/100*(ph?1.3:1), ed=$("hx-ed"); HX.LH=Math.max(8, Math.round(18*k)); if(ed){ ed.style.setProperty("--hx-fs", (12.5*k).toFixed(2)+"px"); ed.style.setProperty("--hx-lh", HX.LH+"px"); } if(TRAIL.codeOn) hxPaint(); }
  }
  function zoomSet(name, v){ const z=ZOOM[name]; z.v=Math.max(z.steps[0], Math.min(z.steps[z.steps.length-1], v)); if(Math.abs(z.v-Math.round(z.v))<1e-6) z.v=Math.round(z.v); try{ const all={}; Object.keys(ZOOM).forEach(n=>{ all[n]=ZOOM[n].v; }); prefSet("peptide.editor.zoom", JSON.stringify(all)); }catch(x){} zoomApply(name); }
  function zoomStep(name, d){
    const z=ZOOM[name]; if(!d){ if(name==="stage"){ TRAIL.panX=0; TRAIL.panY=0; } if(name==="palette"){ PAL.panX=0; PAL.panY=0; } zoomSet(name, 100); return; }
    const next=d>0?z.steps.find(v=>v>z.v+0.5):z.steps.slice().reverse().find(v=>v<z.v-0.5); if(next) zoomSet(name, next);
  }
  function zoomWheel(e){
    const t=e.target; if(!t.closest) return; const over=t.closest("#hx-ed")?"script":t.closest(".tv-time-pane")?"timeline":t.closest(".tv-stage")?"stage":t.closest("#pal-view")?"palette":null; if(!over) return;
    if(over==="palette"){                    // (the point under the pointer stays under it)
      e.preventDefault(); const a=PAL.at, view=$("pal-view"); if(!a) return; if(!(e.ctrlKey||e.metaKey)){ PAL.panX-=e.deltaX; PAL.panY-=e.deltaY; palPaint(); return; }
      const r=view.getBoundingClientRect(), cx=e.clientX-r.left, cy=e.clientY-r.top, u=(cx-a.x)/a.Z, v=(cy-a.y)/a.Z, was=ZOOM.palette.v; zoomSet("palette", was*Math.exp(-e.deltaY*0.004));
      const Z=a.Z*ZOOM.palette.v/was; PAL.panX=cx-u*Z-(view.clientWidth-PAL.pre.w*Z)/2; PAL.panY=cy-v*Z-(view.clientHeight-PAL.pre.h*Z)/2; palPaint(); return; }
    if(e.ctrlKey||e.metaKey){ e.preventDefault(); if(GEST.on) return; const was=ZOOM[over].v; zoomSet(over, was*Math.exp(-e.deltaY*0.004)); if(over==="stage") stageZoomAt(e, ZOOM.stage.v/was); return; }
    if(over==="stage"){ e.preventDefault(); TRAIL.panX=(TRAIL.panX||0)-e.deltaX; TRAIL.panY=(TRAIL.panY||0)-e.deltaY; trailStage(); }     // (the wheel, or two fingers, move the picture at any zoom)
  }
  // the stage zoomed by k about the pointer: the point under it stays under it (the picture sits at the middle of the
  // clear part of the stage, moved by the pan, its points that far from the middle times the zoom)
  function stageZoomAt(e, k){
    const cv=$("trail-stage"); if(!cv||k===1) return;
    const r=cv.getBoundingClientRect(), c=stageClear(), mx=r.left+c.l+Math.max(80, r.width-c.l-c.r)/2, my=r.top+c.t+Math.max(60, r.height-c.t-c.b)/2;
    const px=TRAIL.panX||0, py=TRAIL.panY||0; TRAIL.panX=px+(e.clientX-mx-px)*(1-k); TRAIL.panY=py+(e.clientY-my-py)*(1-k); trailStage();
  }
  // a pinch on a trackpad, as WebKit hands it over: the zoom follows the fingers' spread and the picture follows their middle,
  // both in the one gesture (the wheel events a pinch also sends are left to it while it lasts)
  const GEST={ on:false, s:1, x:0, y:0, over:null };
  function gestStart(e){ const t=e.target&&e.target.closest?e.target:null, over=t&&(t.closest(".tv-stage")?"stage":t.closest("#pal-view")?"palette":t.closest("#hx-ed")?"script":t.closest(".tv-time-pane")?"timeline":null); if(!over) return; e.preventDefault(); Object.assign(GEST, { on:true, s:e.scale||1, x:e.clientX, y:e.clientY, over:over }); }
  function gestChange(e){ if(!GEST.on) return; e.preventDefault(); const k=(e.scale||1)/GEST.s, dx=e.clientX-GEST.x, dy=e.clientY-GEST.y; GEST.s=e.scale||1; GEST.x=e.clientX; GEST.y=e.clientY;
    if(GEST.over==="stage"){ TRAIL.panX=(TRAIL.panX||0)+dx; TRAIL.panY=(TRAIL.panY||0)+dy; const was=ZOOM.stage.v; zoomSet("stage", was*k); stageZoomAt(e, ZOOM.stage.v/was); trailStage(); return; }
    if(GEST.over==="palette"){ PAL.panX+=dx; PAL.panY+=dy; zoomWheel({ target:e.target, ctrlKey:true, deltaY:-Math.log(k)/0.004, deltaX:0, clientX:e.clientX, clientY:e.clientY, preventDefault(){} }); return; }
    zoomSet(GEST.over, ZOOM[GEST.over].v*k); }
  function gestEnd(e){ if(GEST.on) e.preventDefault(); GEST.on=false; }
  // a finger on the stage where nothing is moves the view, as the trackpad's two fingers do
  function edTouchPan(e){ const cv=e.currentTarget, id=e.pointerId; let x=e.clientX, y=e.clientY; try{ cv.setPointerCapture(id); }catch(x_){}
    cv.onpointermove=ev=>{ if(ev.pointerId!==id) return; if(ev.pointerType!=="touch") cv.style.cursor="grabbing"; TRAIL.panX=(TRAIL.panX||0)+ev.clientX-x; TRAIL.panY=(TRAIL.panY||0)+ev.clientY-y; x=ev.clientX; y=ev.clientY; trailStage(); };
    cv.onpointerup=cv.onpointercancel=ev=>{ if(ev.pointerId!==id) return; cv.style.cursor=""; cv.onpointermove=null; cv.onpointerup=cv.onpointercancel=null; }; }
  // the middle button held down moves the picture under it, whatever it was pressed on (the game's own picture has no view to move)
  function midPan(e){
    if(e.button!==1||e.pointerType==="touch"||!e.target.closest) return; const stage=e.target.closest(".tv-stage"), over=stage?$("trail-stage"):e.target.closest("#pal-view"); if(!over||(stage&&TRAIL.liveOn)) return;
    e.preventDefault(); e.stopPropagation(); const id=e.pointerId, was=over.style.cursor; let x=e.clientX, y=e.clientY; over.style.cursor="grabbing"; try{ over.setPointerCapture(id); }catch(x_){}
    const move=ev=>{ if(ev.pointerId!==id) return; if(!(ev.buttons&4)){ up(ev); return; } ev.stopPropagation(); const dx=ev.clientX-x, dy=ev.clientY-y; x=ev.clientX; y=ev.clientY;
      if(stage){ TRAIL.panX=(TRAIL.panX||0)+dx; TRAIL.panY=(TRAIL.panY||0)+dy; trailStage(); } else { PAL.panX+=dx; PAL.panY+=dy; palPaint(); } };
    const up=ev=>{ if(ev.pointerId!==id) return; over.style.cursor=was; window.removeEventListener("pointermove", move, true); ["pointerup","pointercancel"].forEach(n=>window.removeEventListener(n, up, true)); };
    window.addEventListener("pointermove", move, true); ["pointerup","pointercancel"].forEach(n=>window.addEventListener(n, up, true));
  }
  // (Windows scrolls the page by a middle press of its own)
  function midPress(e){ if(e.button===1&&e.target.closest&&e.target.closest(".tv-stage, #pal-view")) e.preventDefault(); }
  // two fingers on a touch screen pinch and move, through the same steps as a trackpad's pinch (a webkit that sends its own
  // gesture events does it with those): the first finger's own drag is called off as the second comes down
  const PINCH={ pts:{}, d0:0, first:null };
  function pinchPts(){ return Object.values(PINCH.pts); }
  function pinchAt(){ const p=pinchPts(), cx=(p[0].x+p[1].x)/2, cy=(p[0].y+p[1].y)/2; return { cx:cx, cy:cy, d:Math.hypot(p[0].x-p[1].x, p[0].y-p[1].y)||1 }; }
  function pinchDown(e){ if(e.pointerType!=="touch"||window.GestureEvent) return; PINCH.pts[e.pointerId]={ x:e.clientX, y:e.clientY, t:e.target };
    const p=pinchPts(); if(p.length===1){ PINCH.first=e; return; } if(p.length!==2) return;
    const f=PINCH.first; if(f&&f.target&&f.target.dispatchEvent) f.target.dispatchEvent(new PointerEvent("pointercancel", { pointerId:f.pointerId, pointerType:"touch", bubbles:true }));
    const a=pinchAt(); gestStart({ target:p[0].t, scale:1, clientX:a.cx, clientY:a.cy, preventDefault(){} }); PINCH.d0=a.d; if(GEST.on){ e.preventDefault(); e.stopPropagation(); } }
  function pinchMove(e){ if(!PINCH.pts[e.pointerId]) return; PINCH.pts[e.pointerId].x=e.clientX; PINCH.pts[e.pointerId].y=e.clientY;
    if(pinchPts().length!==2||!GEST.on) return; e.stopPropagation(); const a=pinchAt(); gestChange({ target:pinchPts()[0].t, scale:a.d/PINCH.d0, clientX:a.cx, clientY:a.cy, preventDefault(){} }); }
  // (a finger lifted; not the call-off sent to the first finger's drag)
  function pinchUp(e){ if(!e.isTrusted||!PINCH.pts[e.pointerId]) return; delete PINCH.pts[e.pointerId]; if(GEST.on){ e.stopPropagation(); if(pinchPts().length<2) GEST.on=false; } if(!pinchPts().length) PINCH.first=null; }
  function zoomStart(){ const sc=$("screen-trail"); sc.addEventListener("wheel", zoomWheel, { passive:false }); sc.addEventListener("gesturestart", gestStart, { passive:false }); sc.addEventListener("gesturechange", gestChange, { passive:false }); sc.addEventListener("gestureend", gestEnd, { passive:false });
    sc.addEventListener("pointerdown", midPan, true); sc.addEventListener("mousedown", midPress, true); sc.addEventListener("pointerdown", pinchDown, true); window.addEventListener("pointermove", pinchMove, true); window.addEventListener("pointerup", pinchUp, true); window.addEventListener("pointercancel", pinchUp, true); setTimeout(()=>Object.keys(ZOOM).forEach(zoomApply), 0); }
  function trailViewItems(){
    return [].concat(dkPanelItems(), [{ sep:1 }, { title:"Stage" }, { label:"Grid", ic:"grid", on:TRAIL.grid, act:()=>trailToggleGrid() }, { label:"Onion Skin", ic:"onion", on:!!TRAIL.onion, act:()=>trailToggleOnion() }].concat(stageOpen()?[{ label:"Rounded Camera Bounds", on:!!TRAIL.roundCam, act:()=>trailToggleRoundCam() }, { label:"Game Camera Limits", on:!!TRAIL.camLock, act:()=>trailToggleCamLock() }, { label:"Continue Backdrop", on:!!TRAIL.bgRun, act:()=>trailToggleBgRun() }]:[]));
  }
  function trailViewMenu(el){ const r=el.getBoundingClientRect(); setTimeout(()=>ctxOpen({ clientX:r.left, clientY:r.bottom+4 }, trailViewItems()), 0); }
  dkStart();
  // the library by kind: the main entity (with its scripts) first, then the project's other entities by the type each declares,
  // then its sprites, sounds and palettes, each with its own folders under it as they are on disk. an entity's scripts are the
  // ones the manifest gives its content; scripts no content names, and other files, come last
  const LIB_KIND_NAMES={ PROJECTILE:"Projectiles", CUSTOM_GAME_OBJECT:"Custom game objects", CHARACTER:"Characters", VFX:"Effects", ASSIST:"Assists", STAGE:"Stages" };
  const LIB_KIND_ORDER=["PROJECTILE", "CUSTOM_GAME_OBJECT"];
  function libViewItem(){ return { label:TRAIL.treeDisk?"Show by Kind":"Show Folders", act:()=>{ TRAIL.treeDisk=!TRAIL.treeDisk; prefSet("peptide.library.disk", TRAIL.treeDisk?"1":""); trailTree(); } }; }
  try{ if(prefGet("peptide.library.disk")) TRAIL.treeDisk=true; }catch(x){}
  function libKindName(k){ return LIB_KIND_NAMES[k]||(k?String(k).toLowerCase().replace(/_/g, " ").replace(/^./, c=>c.toUpperCase())+"s":"Other entities"); }
  function libOwned(d){                // which scripts each entity's content names in the manifest
    let m=null; try{ m=JSON.parse(d.manifestText||"null"); }catch(x){} const own={}, byId={}; (d.entities||[]).forEach(e=>{ if(e.id) byId[e.id]=e.file; });
    const content=(m&&m.content)||[], of=id=>content.find(c=>c.id===id), path=id=>id&&(d.scriptIds||{})[id];
    content.forEach(c=>{ const stem=byId[c.id]; if(!stem) return; const ids=[c.scriptId, c.objectStatsId, c.animationStatsId, c.hitboxStatsId]; const ai=c.aiId&&of(c.aiId); if(ai) ids.push(ai.scriptId);
      own[stem]=ids.map(path).filter(Boolean); });
    return own;
  }
  // a folder holding several pictures of its own is a run of frames, as a movie clip is: it shows the clip's icon
  function libPics(node){ return node?node.files.filter(f=>f.kind==="picture").length:0; }
  function libClipTip(n){ return n>1?" title='"+n+" pictures'":""; }
  function libByKind(d, file, esc){
    const files=d.files||[], own=libOwned(d), owned={}, home=TRAIL.home, ents=d.entities||[], entFile=stem=>{ const p=edEntPath(stem); return p&&files.find(f=>f.kind==="entity"&&f.path===p); };
    Object.keys(own).forEach(k=>own[k].forEach(p=>{ owned[p]=1; }));
    const isOpen=(key, n)=>TRAIL.tree[key]===undefined?n<=40:!!TRAIL.tree[key];
    const head=(key, label, n, path)=>"<button class='tv-node tv-folder tv-sec' data-sec='"+esc(key)+"' data-path=\""+esc(path||"library")+"\" onclick='trailFold(this.dataset.sec)'>"+TRAIL_ICONS[isOpen(key, n)?"down":"right"]+"<span class='nm'>"+trailEsc(label)+"</span><span class='n'>"+n+"</span></button>";
    // an entity, and under it (folded) the scripts its content runs on
    const entRow=(stem, depth, main)=>{ const f=entFile(stem); if(!f) return ""; const kids=(own[stem]||[]).map(p=>files.find(x=>x.path===p)).filter(Boolean), key="§e:"+stem, o=TRAIL.tree[key]===undefined?main:!!TRAIL.tree[key];
      const fold=kids.length?"<span class='tv-fold' onclick=\"event.stopPropagation();trailFold("+jsArg(key)+")\">"+TRAIL_ICONS[o?"down":"right"]+"</span>":"<span class='tv-fold'></span>";
      let h=file(f, depth, stem).replace("<button class='tv-node tv-file", "<button class='tv-node tv-file tv-ent"+(main?" main":"")).replace(TRAIL_ICONS.entity, ()=>fold+TRAIL_ICONS.entity);
      if(o) kids.forEach(k=>{ h+=file(k, depth+1); }); return h; };
    // files under the folder they share, with their own folders beneath it
    // (a movie clip of the package not brought in yet is a folder like the others, and opening it or dropping it brings it in)
    const tree=(list, key, clips)=>{ clips=clips||[]; const parts=list.map(f=>f.path.split("/").slice(0, -1)).concat(clips.map(c=>c.path.split("/").slice(0, -1))); let base=parts[0]||[]; parts.forEach(p=>{ let i=0; while(i<base.length&&i<p.length&&base[i]===p[i]) i++; base=base.slice(0, i); });
      const root={ dirs:{}, files:[] }; list.forEach(f=>{ let at=root; f.path.split("/").slice(base.length, -1).forEach(q=>{ at=at.dirs[q]||(at.dirs[q]={ dirs:{}, files:[] }); }); at.files.push(f); });
      clips.forEach(c=>{ let at=root; c.path.split("/").slice(base.length).forEach(q=>{ at=at.dirs[q]||(at.dirs[q]={ dirs:{}, files:[] }); }); at.clip=c; });
      const walk=(node, path, depth)=>{ let h="";
        Object.keys(node.dirs).sort((a, b)=>a.localeCompare(b, undefined, { numeric:true })).forEach(k=>{ const p=path+"/"+k, o=!!TRAIL.tree[p], c=node.dirs[k].clip;
          if(c){ h+="<button class='tv-node tv-folder tv-clip' style='padding-left:"+(6+depth*14)+"px;' data-path=\""+esc(p)+"\" data-clip=\""+esc(c.name)+"\" title='"+c.frames+" frame"+(c.frames===1?"":"s")+" in the package' onclick='libClipOpen(this)'>"+TRAIL_ICONS.right+TRAIL_ICONS.clip+"<span class='nm'>"+trailEsc(k)+"</span></button>"; return; }
          const cf=(d.clipFolders||{})[p], on=cf&&ED.sel&&ED.sel.kind==="clip"&&ED.sel.folder===p, pics=libPics(node.dirs[k]);
          h+="<button class='tv-node tv-folder"+(cf?" tv-clip":"")+(on?" on":"")+"' style='padding-left:"+(6+depth*14)+"px;' data-path=\""+esc(p)+"\" onclick='"+(cf?"clipFolderClick(this.dataset.path)":"trailFold(this.dataset.path)")+"'"+libClipTip(pics)+">"+TRAIL_ICONS[o?"down":"right"]+(cf||pics>1?TRAIL_ICONS.clip:"")+"<span class='nm'>"+trailEsc(k)+"</span></button>";
          if(o) h+=walk(node.dirs[k], p, depth+1); });
        h+=node.files.map(f=>file(f, depth)).join("");
        return h; };
      return { base:base.join("/")||"library", html:walk(root, base.join("/")||"library", 1) }; };
    let h="";
    if(home&&entFile(home)) h+=entRow(home, 0, true);
    // the other entities, by the type each declares
    const groups={}; ents.forEach(e=>{ if(e.file===home||!entFile(e.file)) return; const k=e.kind||""; (groups[k]=groups[k]||[]).push(e.file); });
    const order=LIB_KIND_ORDER.filter(k=>groups[k]).concat(Object.keys(groups).filter(k=>k&&LIB_KIND_ORDER.indexOf(k)<0).sort()).concat(groups[""]?[""]:[]);
    order.forEach(k=>{ const list=groups[k].sort(), key="§k:"+k; h+=head(key, libKindName(k), list.length, "library/entities"); if(isOpen(key, list.length)) list.forEach(stem=>{ h+=entRow(stem, 1, false); }); });
    // the project's art, sounds and palettes, then what is left
    [["picture", "Sprites"], ["sound", "Sounds"], ["palettes", "Palettes"]].forEach(([kind, label])=>{ const list=files.filter(f=>f.kind===kind), clips=kind==="picture"?(d.clips||[]):[]; if(!list.length&&!clips.length) return; const t=tree(list, null, clips), key="§f:"+kind;
      h+=head(key, label, list.length+clips.length, t.base); if(isOpen(key, list.length)) h+=t.html; });
    const loose=files.filter(f=>(f.kind==="script"&&!owned[f.path])||f.kind==="file");
    if(loose.length){ const t=tree(loose), key="§f:other"; h+=head(key, "Other scripts and files", loose.length, t.base); if(isOpen(key, loose.length)) h+=t.html; }
    return h;
  }
  function trailFold(path){ TRAIL.tree[path]=!TRAIL.tree[path]; trailTree(); }
  // a movie clip of the package, opened: brought into the library as its frames, then shown open like any folder
  function libClipOpen(el){ TRAIL.tree[el.dataset.path]=true; TRAIL.clipSel=el.dataset.path; libOp({ op:"clip", name:el.dataset.clip }); }
  // whether the open project may have this built: its own format carries it (`publish_features.jsonc`). what a format does
  // not carry is never offered in a project kept in it
  function edCan(feature){ const c=(TRAIL.data||{}).can||{}; return c[feature]===true; }
  // a clip brought in from the package: opening its folder also shows it in Properties, with which of its frames it draws. in a
  // project whose format has nested clips (a package) the clips nested in it are there too, opened a level at a time (the trail
  // of them on top, as Flash's edit bar has it) and each set to play as Flash lets a placed symbol play. a change draws the
  // clip's pictures again
  const CLIP={ info:null };
  function clipFolderClick(path){ const was=ED.sel&&ED.sel.kind==="clip"&&ED.sel.folder===path; if(!was||TRAIL.tree[path]) TRAIL.tree[path]=!TRAIL.tree[path]||!was; clipSelect(path); }
  function clipSelect(folder, sub){ ED.sel={ kind:"clip", folder:folder, sub:sub||[] }; CLIP.info=null; clipAsk(); if(dkState().hidden.props) dkOpen("props"); trailTree(); trailVars(); }
  function clipAsk(){ const d=TRAIL.data; if(!d||!ED.sel||ED.sel.kind!=="clip"||!edCan("nestedClips")) return; ipcSend("@@trail:fileop:"+JSON.stringify({ project:d.path, op:{ op:"clipnested", folder:ED.sel.folder, sub:ED.sel.sub } })); }
  window.onTrailClipNested=function(info){ if(!ED.sel||ED.sel.kind!=="clip"||info.folder!==ED.sel.folder||JSON.stringify(info.sub)!==JSON.stringify(ED.sel.sub)) return; CLIP.info=info; trailVars(); };
  function clipDown(i){ const n=CLIP.info&&CLIP.info.nested[i]; if(!n) return; ED.sel.sub=ED.sel.sub.concat([[n.depth, n.clip]]); CLIP.info=null; clipAsk(); trailVars(); }
  function clipUp(k){ ED.sel.sub=ED.sel.sub.slice(0, k); CLIP.info=null; clipAsk(); trailVars(); }
  function clipLabel(n){ return n.name||(n.class?n.class.split(".").pop():"depth "+n.depth); }
  function clipPlay(i, field, value){ const n=CLIP.info&&CLIP.info.nested[i]; if(!n) return; const p={ key:n.key, mode:n.play.mode, first:n.play.first, blend:n.play.blend||null };
    if(field==="mode") p.mode=value; else if(field==="blend") p.blend=value||null; else p.first=Math.max(0, Math.min(n.frames-1, (parseInt(value, 10)||1)-1));
    libOp({ op:"clip", folder:ED.sel.folder, play:p }); }
  function clipRange(field, value){ const v=String(value).trim(), n=v===""?null:Math.max(0, (parseInt(v, 10)||1)-1); libOp({ op:"clip", folder:ED.sel.folder, [field]:n }); }
  function clipBring(i){ const n=CLIP.info&&CLIP.info.nested[i]; if(!n) return; const label=clipLabel(n), into=ED.sel.folder+"/"+label.replace(/[^A-Za-z0-9_\-]/g, "_");
    TRAIL.tree[ED.sel.folder]=true; TRAIL.tree[into]=true; TRAIL.clipSel=into; libOp({ op:"clip", from:ED.sel.folder, sub:ED.sel.sub.concat([[n.depth, n.clip]]), label:label }); }
  function edClipProps(){
    const d=TRAIL.data, sel=ED.sel, def=(d.clipFolders||{})[sel.folder], info=CLIP.info, nests=edCan("nestedClips"), esc=t=>trailEsc(String(t==null?"":t)).replace(/"/g, "&quot;"), row=(k, v)=>"<tr class='own'><td class='k'>"+k+"</td><td class='v'>"+v+"</td></tr>";
    $("trail-info").style.display="none"; $("trail-ins-title").textContent="Movie clip";
    if(!def){ $("trail-vars").innerHTML=""; return; }
    // the trail of clips opened, as Flash's edit bar: each one goes back up to it
    const names=[def.root.split(".").pop()].concat((def.path||[]).map(()=>null)).filter(x=>x).concat(sel.sub.map((s, k)=>(CLIP.trail||{})[sel.folder+"|"+JSON.stringify(sel.sub.slice(0, k+1))]||("depth "+s[0])));
    if((def.path||[]).length) names[0]=sel.folder.split("/").pop();
    let h="<div class='tv-h clip-trail'>"+names.map((n, k)=>k===names.length-1?"<span>"+trailEsc(n)+"</span>":"<button class='tv-link' onclick='clipUp("+k+")'>"+trailEsc(n)+"</button>").join("<span class='sep'>›</span>")+"</div>";
    const all=info?info.frames:(!(def.path||[]).length&&(d.clipFrames||{})[def.root])||"";
    if(!sel.sub.length) h+="<table class='tv-vars'>"+(all?row("frames", all):"")
      +row("first frame", "<input type='number' min='1'"+(all?" max='"+all+"'":"")+" value='"+(def.first!=null?def.first+1:"")+"' placeholder='1' onchange=\"clipRange('first', this.value)\">")
      +row("last frame", "<input type='number' min='1'"+(all?" max='"+all+"'":"")+" value='"+(def.last!=null?def.last+1:"")+"' placeholder='"+(all||"")+"' onchange=\"clipRange('last', this.value)\">")+"</table>";
    if(nests&&info&&info.nested.length){
      const modes=[["scripted", "As scripted"], ["loop", "Loop"], ["once", "Play once"], ["single", "Single frame"]], blends=edCan("blendModes");
      // (Flash's blend modes, by the names it gives them; none keeps what the package has)
      const BLENDS=[["", "Blend as is"], ["normal", "Normal"], ["layer", "Layer"], ["multiply", "Multiply"], ["screen", "Screen"], ["lighten", "Lighten"], ["darken", "Darken"], ["difference", "Difference"], ["add", "Add"], ["subtract", "Subtract"], ["invert", "Invert"], ["alpha", "Alpha"], ["erase", "Erase"], ["overlay", "Overlay"], ["hardlight", "Hard light"]];
      h+="<div class='l-label'>Nested clips</div><table class='tv-vars clip-nest'>";
      info.nested.forEach((n, i)=>{ CLIP.trail=CLIP.trail||{}; CLIP.trail[sel.folder+"|"+JSON.stringify(sel.sub.concat([[n.depth, n.clip]]))]=clipLabel(n);
        h+="<tr class='own'><td class='k' title='"+esc((n.class||"")+" · depth "+n.depth+" · "+n.frames+" frame"+(n.frames===1?"":"s"))+"'>"+trailEsc(clipLabel(n))+"</td><td class='v'>"
          +"<select onchange=\"clipPlay("+i+", 'mode', this.value)\">"+modes.map(m=>"<option value='"+m[0]+"'"+(m[0]===n.play.mode?" selected":"")+">"+m[1]+"</option>").join("")+"</select>"
          +"<input type='number' class='clip-first' min='1' max='"+n.frames+"' value='"+(n.play.first+1)+"' title='First frame' onchange=\"clipPlay("+i+", 'first', this.value)\">"
          +(blends?"<select class='clip-blend' title='Blend' onchange=\"clipPlay("+i+", 'blend', this.value)\">"+BLENDS.map(b=>"<option value='"+b[0]+"'"+(b[0]===(n.play.blend||"")?" selected":"")+">"+b[1]+"</option>").join("")+"</select>":"")
          +"<button class='tv-ic' title='Import as Folder' onclick='clipBring("+i+")'>"+PAL_ICONS.add+"</button>"
          +(n.nests?"<button class='tv-ic' title='Open' onclick='clipDown("+i+")'>"+TRAIL_ICONS.right+"</button>":"")+"</td></tr>"; });
      h+="</table>"; }
    $("trail-vars").innerHTML=h;
  }


  // a row pressed once is only picked: a double click opens it
  function trailPickFile(row){ row.parentNode.querySelectorAll(".tv-node.pick").forEach(x=>x.classList.remove("pick")); row.classList.add("pick"); }
  function trailOpenRow(row){ trailOpenFile(row.dataset.path, row.dataset.kind); if(row.dataset.kind==="script") dkReveal("script"); }
  function trailOpenFile(path, kind){
    const d=TRAIL.data; if(!d) return;
    if(kind==="entity"){ fileClose(); TRAIL.entityOpen=edEntKey(path); TRAIL.fileSel=path; TRAIL.libShown=null; edOpenLast(TRAIL.entityOpen); ED.sel={ kind:"entity", file:TRAIL.entityOpen }; trailTree(); trailLibrary(); $("trail-lib").scrollTop=0; dkReveal("animations"); trailVars(); trailLanes(); return; }
    TRAIL.fileSel=path; trailTree(); trailStatus("reading "+path.split("/").pop()+"…"); ipcSend("@@trail:file:"+JSON.stringify({ project:d.path, path:path }));
  }
  // a file that was asked for: text goes to the code editor (a script can be changed and saved; anything else
  // is to read), a picture or a sound to the right-hand side
  window.onTrailFile = function(f){
    const d=TRAIL.data; if(!d) return; trailStatus("");
    if(f.url&&ED.snd&&ED.snd[f.path]==="asked"){ ED.snd[f.path]=new Audio(f.play||f.url); if(SH.playWant===f.path){ SH.playWant=null; ED.snd[f.path].play(); } (ED.sndInfo=ED.sndInfo||{})[f.path]=f.sound||{ seconds:0, peaks:[] }; if(!TRAIL.view) trailLanes(); return; }
    if(f.url){ fileOpen(f); return; }
    if(f.text==null) return;
    trailCodeFlush(); const mine=Object.keys((d.run||{}).paths||{}).find(id=>d.run.paths[id]===f.path);
    if(TRAIL.edits["file:"+f.path]===undefined||TRAIL.docs[f.path]===undefined) TRAIL.docs[f.path]=f.text; if(!editsHeld()[f.path]){ TRAIL.stamps[f.path]=f.stamp; if(mine) d.run.objects[mine]=f.text; }      // (an edit keeps the text and the stamp it was made over)
    if(ED.statAsked&&ED.statAsked[f.path]===true){ ED.statAsked[f.path]=1; trailStage(); if(!ED.sel||ED.sel.kind==="layer"||ED.sel.kind==="trail") trailVars(); if(TRAIL.codeOn&&TRAIL.code==="file:"+f.path) trailCodeFill();
      const w=ED.dupWait; if(w&&w.path===f.path){ ED.dupWait=null; const now=trailNow(); if(now&&now.name===w.name) edLayerDuplicate(w.id); } return; }
    if(/\.palettes$/i.test(f.path)){ const asked=PAL.asked===f.path; PAL.asked=null; if(PAL.pending){ const q=PAL.pending; PAL.pending=null; palPreview(q.guid, q.url); return; } if(asked){ palDraw(); return; } palOpen(f.path); return; }
    TRAIL.code=mine?"obj:"+mine:"file:"+f.path; if(!TRAIL.codeOn) trailToggleCode(); else trailCodeFill();
    ED.sel={ kind:"file", file:{ path:f.path } }; trailVars();
    if(TRAIL.goLine&&TRAIL.goLine.path===f.path){ const n=TRAIL.goLine.line; TRAIL.goLine=null; hxGoLine(n); }
  };
  // an entity's own properties, as its file has them: which palette collection it uses and which of that collection's
  // maps it wears. the collection is edited as the palette file it is
  function edEntityPalette(stem){ const d=TRAIL.data, e=(d.entities||[]).find(x=>x.file===stem)||{}, t=(ED.tops||{})[stem]; return t?{ collection:t.paletteCollection, map:t.paletteMap }:(e.palette||{}); }
  // an entity's key (the name the host gives it: its file's name, or its path in the library where two share a name) from
  // its file's path, and back
  function edEntOf(path){ return ((TRAIL.data||{}).entities||[]).find(e=>e.path===path)||null; }
  function edEntKey(path){ const e=edEntOf(path); return e?e.file:path.split("/").pop().replace(/\.entity$/, ""); }
  function edEntPath(key){ const e=((TRAIL.data||{}).entities||[]).find(x=>x.file===key); return e?e.path:null; }
  function edIsStage(stem){ const e=((TRAIL.data||{}).entities||[]).find(x=>x.file===stem); return !!e&&String(e.kind||"").toUpperCase()==="STAGE"; }
  // PROJECT SETTINGS, in Properties: the project file's pixel snap and publish folders, and the manifest (the package's id and
  // each thing it declares, with the scripts that are its code, stats and costumes). each is changed in its own file's text
  const PROJ_MANIFEST="library/manifest.json", PROJ_LINKS=["scriptId","objectStatsId","animationStatsId","hitboxStatsId","costumesId","aiId"];
  function projNow(path){ const k="file:"+path, text=TRAIL.edits[k]!==undefined?TRAIL.edits[k]:TRAIL.docs[path]; if(text==null) return null; try{ return JSON.parse(text); }catch(x){ return null; } }
  function projChange(path, fn){ const v=projNow(path); if(!v||fn(v)===false) return; const out=JSON.stringify(v, null, 2); let same=false; try{ same=JSON.stringify(JSON.parse(TRAIL.docs[path]))===JSON.stringify(v); }catch(x){}
    if(same) delete TRAIL.edits["file:"+path]; else TRAIL.edits["file:"+path]=out; trailVars(); trailSaveShow(); peerSoon();
    // (Project Settings too, where a row came or went: a value typed there leaves the caret where it goes next)
    const box=document.querySelector("#pset-overlay.show .pset-gen"); if(box){ const t=document.createElement("div"); t.innerHTML=projPropsHtml(); if(t.querySelectorAll("tr").length!==box.querySelectorAll("tr").length) box.innerHTML=t.innerHTML; } }
  function projOpen(){ if(!TRAIL.data) return; psetOpen(TRAIL.data.path); }
  function projSet(key, value){ projChange(TRAIL.data.projectFile, v=>{ v[key]=value; }); }
  function projFolder(i, path){
    // (publishing puts the game's own folder for the project on the list: taken off here, it stays off)
    const own=p=>{ const s=String(p||"").split(/[\\/]+/).filter(Boolean); return s.length>1&&s[s.length-2].toLowerCase()==="custom"&&s[s.length-1]===String(TRAIL.data.projectFile).replace(/\.fraytools$/, ""); }, was=((projNow(TRAIL.data.projectFile)||{}).publishFolders||[])[i];
    if(path) ipcSend("@@places:"+JSON.stringify({ project:TRAIL.data.path, folders:[path], yes:true }));      // (typed here, so allowed)
    if(own(path)||(was&&own(was.path))) projChange("peptide.json", v=>{ if(own(path)){ if(!v.publish) return false; delete v.publish; } else v.publish={ game:false }; });
    projChange(TRAIL.data.projectFile, v=>{ const a=v.publishFolders=v.publishFolders||[]; if(path===null) a.splice(i, 1); else if(i>=a.length){ let n=0; while(a.some(x=>x.id==="folder"+n)) n++; a.push({ id:"folder"+n, path:path }); if(edCan("publishForms")) projFolderId(a, a.length-1, "dat"); } else a[i].path=path; }); }
  // what a folder of an SSF2 project gets, said by its id (all FrayTools keeps of a folder is its id and its path)
  const PROJ_FORMS=["dat", "ssf", "swf"];
  function projFormOf(id){ const k=String(id||"").replace(/[0-9]+$/, "").toLowerCase(); return PROJ_FORMS.includes(k)?k:""; }
  function projFolderId(a, i, form){ let n=0; while(a.some((x, j)=>j!==i&&x.id===form+n)) n++; a[i].id=form+n; }
  function projFolderForm(i, form){ projChange(TRAIL.data.projectFile, v=>{ const a=v.publishFolders||[]; if(!a[i]||projFormOf(a[i].id)===form||(form&&!edCan("publishForms"))) return false; projFolderId(a, i, form||"build"); }); }
  function projManifest(fn){ projChange(PROJ_MANIFEST, fn); }
  // what the project is tested with in the game (peptide.json's test): a fighter for a project of none, and a stage
  function projTest(key, value){ projChange("peptide.json", v=>{ const t=v.test=v.test||{}; if(value) t[key]=value; else delete t[key]; if(!Object.keys(t).length) delete v.test; }); }
  // (which of the two Live uses: a fighter plays as itself, a stage on itself, and music on Live's own stage)
  function projTests(d, M){ const has=k=>((M&&M.content)||[]).some(c=>c&&c.type===k&&c.id), own=!!(d.run&&d.run.fighter)||has("character");
    return own?["stage"]:has("stage")||(has("music")&&!has("assist"))?["fighter"]:["fighter", "stage"]; }
  function projContent(i, key, value){ projManifest(v=>{ const c=(v.content||[])[i]; if(!c) return false; if(value===""&&key!=="id"&&key!=="type") delete c[key]; else c[key]=value; }); }
  function projContentAdd(){ appPrompt("New Content", "", "Add", id=>projManifest(v=>{ if((v.content=v.content||[]).some(c=>c.id===id)) return false; v.content.push({ id:id, type:"customApiObject" }); })); }
  function projContentDrop(i){ projManifest(v=>{ if(!(v.content||[])[i]) return false; v.content.splice(i, 1); }); }
  function edProjectProps(){ $("trail-info").style.display="none"; $("trail-ins-title").textContent="Project"; $("trail-vars").innerHTML=projPropsHtml(); }
  function projPropsHtml(){         // the project file's and the manifest's settings, as rows (Properties, and Project Settings for the open project)
    const d=TRAIL.data, P=projNow(d.projectFile), M=projNow(PROJ_MANIFEST), esc=t=>trailEsc(t==null?"":t).replace(/"/g, "&quot;"), row=(k, v)=>"<tr class='own'><td class='k'>"+k+"</td><td class='v'>"+v+"</td></tr>";
    let h="<div class='tv-h'>"+trailEsc(String(d.projectFile||"").replace(/\.fraytools$/, ""))+"</div>";
    if(P){ h+="<table class='tv-vars'>"+row("snap to pixel", "<select onchange=\"projSet('snapToPixel', this.value==='yes')\"><option"+(P.snapToPixel?" selected":"")+">yes</option><option"+(P.snapToPixel?"":" selected")+">no</option></select>")+"</table>";
      h+="<div class='l-label'>Publish folders</div><table class='tv-vars'>"+(P.publishFolders||[]).map((f, i)=>"<tr class='own'>"+(edCan("publishForms")||projFormOf(f.id)?"<td style='width:104px'><select aria-label='File Type' onchange='projFolderForm("+i+", this.value)'>"
          +(edCan("publishForms")?PROJ_FORMS.concat(projFormOf(f.id)?[]:[""]):[projFormOf(f.id), ""]).map(k=>"<option value='"+k+"'"+(projFormOf(f.id)===k?" selected":"")+">"+(k?k.toUpperCase():"Fraymakers")+"</option>").join("")+"</select></td>":"")+"<td class='v'><input value=\""+esc(f.path)+"\" onchange='projFolder("+i+", this.value)'></td><td style='width:26px'><button class='tv-ic' title='Remove' onclick='projFolder("+i+", null)'>"+PAL_ICONS.del+"</button></td></tr>").join("")
        +"</table><div class='tv-row' style='margin:4px 0 0;'><button class='tv-ic' title='Add a publish folder' onclick=\"appPrompt('Publish folder', './build', 'Add', p=>projFolder(1e9, p))\">"+PAL_ICONS.add+"</button></div>"; }
    const T=(projNow("peptide.json")||{}).test||{}, tests=projTests(d, M);
    if(tests.length) h+="<div class='l-label'>Testing</div><table class='tv-vars'>"+tests.map(k=>row(k, "<input value=\""+esc(T[k])+"\" placeholder='Default' spellcheck='false' onchange=\"projTest('"+k+"', this.value.trim())\">")).join("")+"</table>";
    if(M){ const ids=Object.keys(d.scriptIds||{}).sort(), pals=(d.palettes||[]).map(p=>p.id).filter(Boolean), types=["character","characterAi","projectile","assist","customApiObject","customGameObject","stage","music","matchRules"], links=edCan("manifestLinks");
      if(links) h+="<div class='l-label'>Package</div><table class='tv-vars'>"+row("resource id", "<input value=\""+esc(M.resourceId)+"\" onchange=\"projManifest(v=>{ v.resourceId=this.value.trim(); })\">")+"</table>";
      (M.content||[]).forEach((c, i)=>{ const ty=types.indexOf(c.type)<0&&c.type?types.concat([c.type]):types, pick=(key, list)=>"<select onchange=\"projContent("+i+",'"+key+"',this.value)\"><option value=''></option>"+(list.indexOf(c[key])<0&&c[key]?list.concat([c[key]]):list).map(x=>"<option"+(x===c[key]?" selected":"")+">"+trailEsc(x)+"</option>").join("")+"</select>";
        h+="<div class='l-label' style='display:flex;align-items:center;justify-content:space-between;'><span>"+trailEsc(c.id||"content")+"</span>"+(links?"<button class='tv-ic' title='Remove this content' onclick='projContentDrop("+i+")'>"+PAL_ICONS.del+"</button>":"")+"</div><table class='tv-vars'>"
          +(!links?"":row("id", "<input value=\""+esc(c.id)+"\" onchange=\"projContent("+i+",'id',this.value.trim())\">")+row("type", "<select onchange=\"projContent("+i+",'type',this.value)\">"+ty.map(x=>"<option"+(x===c.type?" selected":"")+">"+trailEsc(x)+"</option>").join("")+"</select>"))
          +row("name", "<input value=\""+esc(c.name)+"\" onchange=\"projContent("+i+",'name',this.value)\">")+row("description", "<input value=\""+esc(c.description)+"\" onchange=\"projContent("+i+",'description',this.value)\">")
          +(links?PROJ_LINKS:[]).map(k=>row(k.replace(/Id$/, "").replace(/([A-Z])/g, " $1").toLowerCase(), pick(k, k==="costumesId"?pals:k==="aiId"?(M.content||[]).map(x=>x.id).filter(x=>x&&x!==c.id):ids))).join("")+"</table>"; });
      if(links) h+="<div class='tv-row' style='margin:8px 0 0;'><button class='tv-ic' title='Add content' onclick='projContentAdd()'>"+PAL_ICONS.add+"</button></div>"; }
    return h;
  }
  // ── GITHUB, in Settings: the app's, not a project's. sign in with github, how new repositories are made
  // (private or public) and whether saves are sent as they are made, and each project Peptide knows with its
  // repository: backed up with a tap, made public only after asking, synced now (`github.rs`)
  var GH={ st:null, busy:"", code:null, sync:{}, inc:{}, asked:{} };
  function ghAsk(op, more, path){ ipcSend("@@github:"+JSON.stringify(Object.assign({ op:op, project:path||"", projects:PSET.path?[PSET.path]:[] }, more||{}))); }
  window.onGithub=function(v){
    if(v.op==="status"){ GH.st=v; GH.busy=""; GH.code=null; }
    else if(v.op==="code") GH.code=v;
    else if(v.op==="repos"){ GH.repos=v.repos||[]; GH.busy=""; }
    else if(v.op==="sync"){ GH.sync[v.project]=v; const c=v.state!=="syncing"&&v.commit;      // (one that stopped part way still says what it brought)
      if(c&&c.sha&&GH.st&&GH.st.projects){ const k=v.project.replace(/[\\/][^\\/]*$/, ""); if(GH.st.projects[k]) GH.st.projects[k].synced=c.sha; }
      if(v.state==="synced"){ GH.inc[v.project]=null; if(PSET.path) ghAsk("status"); }
      if(c&&c.got){ toast("Got "+c.got+(c.got===1?" change":" changes")+" from GitHub", "ok"); if(TRAIL.data&&TRAIL.data.path===v.project) trailReload(); }
      // (what both changed: the choices are shown once, then wait in Project Settings)
      if(c&&c.waiting&&PSET.path!==v.project&&GH.asked[v.project]!=="wait"){ GH.asked[v.project]="wait"; psetOpen(v.project); } else if(c&&!c.waiting&&GH.asked[v.project]==="wait") GH.asked[v.project]="";
      if(c&&c.big&&c.big.length) trailStatus("Too big for GitHub: "+c.big.map(p=>p.split("/").pop()).join(", "));
      if(v.state==="error") trailStatus("GitHub: "+v.message); }
    else if(v.op==="incoming"){ GH.inc[v.project]=v; ghIncoming(v); }
    else if(v.op==="fetching"){ GH.fetch=v; ghFetchDraw(); return; }
    else if(v.op==="fetched"){ GH.fetch=null; GH.fetchOn=false; ghFetchDraw(); if(v.project) homeRecent(v.project); else toast("There's no project in that repository", "err"); return; }
    else if(v.op==="error"){ GH.busy=""; GH.code=null; GH.err=v.message; GH.fetch=null; }
    else if(v.op==="history"||v.op==="version"||v.op==="restored"){ psetHistSaid(v); return; }
    ghDraw();
  };
  function ghOpen(){ openSetupModal(); if(setupFirst){ setupStep=SETUP_STEPS.indexOf("github"); renderStep(); } const b=document.querySelector('#setup-modal .wiz-step[data-step="github"]'); if(b) b.scrollIntoView({ block:"start" }); }
  function ghDo(op, more, path, busy){ GH.busy=busy||op; GH.err=""; ghAsk(op, more, path); ghDraw(); }
  const GH_MARK='<svg viewBox="0 0 16 16" aria-hidden="true" class="gh-mark"><path fill="currentColor" d="M8 0C3.58 0 0 3.58 0 8c0 3.54 2.29 6.53 5.47 7.59.4.07.55-.17.55-.38 0-.19-.01-.82-.01-1.49-2.01.37-2.53-.49-2.69-.94-.09-.23-.48-.94-.82-1.13-.28-.15-.68-.52-.01-.53.63-.01 1.08.58 1.23.82.72 1.21 1.87.87 2.33.66.07-.52.28-.87.51-1.07-1.78-.2-3.64-.89-3.64-3.95 0-.87.31-1.59.82-2.15-.08-.2-.36-1.02.08-2.12 0 0 .67-.21 2.2.82.64-.18 1.32-.27 2-.27.68 0 1.36.09 2 .27 1.53-1.04 2.2-.82 2.2-.82.44 1.1.16 1.92.08 2.12.51.56.82 1.27.82 2.15 0 3.07-1.87 3.75-3.65 3.95.29.25.54.73.54 1.48 0 1.07-.01 1.93-.01 2.2 0 .21.15.46.55.38A8.013 8.013 0 0 0 16 8c0-4.42-3.58-8-8-8z"/></svg>';
  const GH_SYNC='<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M20 12a8 8 0 0 1-14 5.3M4 12a8 8 0 0 1 14-5.3M18 3v4h-4M6 21v-4h4"/></svg>';
  const ghEsc=t=>trailEsc(t==null?"":String(t)).replace(/"/g, "&quot;");
  function ghScopes(on, a, b, actA, actB){ return "<div class='inj-scopes'><button class='inj-scope"+(on?" on":"")+"' onclick=\""+actA+"\">"+a+"</button><button class='inj-scope"+(on?"":" on")+"' onclick=\""+actB+"\">"+b+"</button></div>"; }
  // signed out: the button, then the code to paste on github's page
  function ghSignInHtml(st){
    let h=""; if(GH.code) h+="<div class='gh-code-card'><div class='gh-code'>"+trailEsc(GH.code.code)+"</div><div class='inrow gh-code-acts'><button class='btn-sm' onclick=\"ctxCopy("+jsArg(GH.code.code)+"); this.textContent='Copied'\">Copy Code</button><button class='btn-sm' onclick=\"ipcSend('@@github:'+JSON.stringify({ op:'page', page:"+jsArg(GH.code.page)+" }))\" title='"+ghEsc(GH.code.page)+"'>Open GitHub</button></div></div>";
    else h+="<button class='gh-signin'"+(GH.busy==="signin"?" disabled":"")+" onclick=\"ghDo('signin')\">"+GH_MARK+"<span>"+(GH.busy==="signin"?"Signing in…":"Sign in with GitHub")+"</span></button>";
    return h; }
  function ghDraw(){ ghDrawApp(); psetDraw(); ghFetchDraw(); }
  // ── SOMEONE ELSE'S CHANGES. asked for when the window is come back to; said once for each new lot, with the button
  // that gets them (work not saved yet is saved first, by whoever is here)
  function ghIncoming(v){
    const n=v.versions||0, mark=v.project+":"+n; if(!n||GH.asked[v.project]===mark||GH.asked[v.project]==="wait"||!TRAIL.data||TRAIL.data.path!==v.project) return;
    if($("ask")){ ghLooked=0; return; }      // (a question already up is answered first: this is asked for again when the window is next come back to)
    GH.asked[v.project]=mark;
    const who=(v.who||[]).join(", "), dirty=Object.keys(TRAIL.edits).length+Object.keys(ED.ops).length+Object.keys(ED.shapes).length+Object.keys(ED.tops||{}).length;
    const title=(who||"Someone")+" made "+n+(n===1?" change":" changes");
    if(dirty) appAsk(title, "Save your work, then sync to get them.", [{ label:"OK", primary:true }]);
    else appAsk(title, "Your own changes are kept.", [{ label:"Later", quiet:true }, { label:"Get Changes", primary:true, act:()=>ghAsk("sync", null, v.project) }]);
  }
  let ghLooked=0;
  window.addEventListener("focus", ()=>{ const now=Date.now(); if(!TRAIL.data||!GH.st||!GH.st.login||now-ghLooked<60000) return; ghLooked=now; ghAsk("incoming", null, TRAIL.data.path); });
  // ── OPEN FROM GITHUB: one of the account's repositories brought into the projects folder and opened
  function ghFetchOpen(){ GH.fetchOn=true; GH.err=""; ghAsk("status"); ghFetchDraw(); }
  function ghFetchDraw(){
    let box=$("gh-fetch"); if(!GH.fetchOn){ if(box) box.remove(); return; }
    if(!box){ box=document.createElement("div"); box.id="gh-fetch"; box.className="ask"; document.body.appendChild(box); }
    const st=GH.st, signed=st&&st.login; if(signed&&!GH.repos&&GH.busy!=="repos"){ GH.busy="repos"; ghAsk("repos"); }
    const body=!st?"<div class='gh-wait'>…</div>":!signed?ghSignInHtml(st)
      :GH.fetch?"<p>Getting "+(GH.fetch.at||0)+" of "+(GH.fetch.of||0)+" files…</p>"
      :GH.busy==="fetch"?"<p>Getting the project…</p>"
      :!GH.repos?"<div class='gh-wait'>…</div>"
      :"<p>The project is copied to this computer and kept in sync.</p><select id='gh-fetch-repo' class='l-input' style='width:100%;margin-bottom:16px;'>"+GH.repos.map(r=>"<option value=\""+ghEsc(r.name)+"\">"+trailEsc(r.name)+"</option>").join("")+"</select>";
    const can=signed&&GH.repos&&GH.repos.length&&GH.busy!=="fetch";
    box.innerHTML="<div class='card'><h3>Open from GitHub</h3>"+body+(GH.err?"<div class='gh-err' style='margin-bottom:12px;'>"+trailEsc(GH.err)+"</div>":"")
      +"<div class='row'><button class='inj-act quiet' onclick=\"GH.fetchOn=false;ghFetchDraw()\">Cancel</button><button class='inj-act primary'"+(can?"":" disabled")+" onclick=\"ghDo('fetch', { repo:$('gh-fetch-repo').value }, '', 'fetch')\">Open</button></div></div>";
  }
  // Settings: the account, and how new repositories are made and whether saves are sent
  function ghDrawApp(){
    const box=$("gh-set"); if(!box) return; const st=GH.st; if(!st){ box.innerHTML="<div class='gh-wait'>…</div>"; return; }
    let h=st.login?"<div class='gh-acct'>"+(st.avatar?"<img src=\""+ghEsc(st.avatar)+"&s=64\" alt=''>":GH_MARK)+"<div class='gh-who'><b>"+trailEsc(st.name||st.login)+"</b><span>"+trailEsc(st.login)+"</span></div><button class='btn-sm' onclick=\"ghDo('signout')\">Sign out</button></div>"
      +"<div class='look-grid'><span class='l-label'>New repositories</span>"+ghScopes(st.prefs.private!==false, "Private", "Public", "ghDo('prefs', { private:true }, '', ' ')", "ghDo('prefs', { private:false }, '', ' ')")
      +"<span class='l-label'>Sync as you work</span>"+ghScopes(st.prefs.sync!==false, "On", "Off", "ghDo('prefs', { sync:true }, '', ' ')", "ghDo('prefs', { sync:false }, '', ' ')")+"</div>":ghSignInHtml(st);
    if(GH.err) h+="<div class='gh-err'>"+trailEsc(GH.err)+"</div>"; box.innerHTML=h;
  }
  // ── PROJECT SETTINGS: one project's own settings, from its card's menu or the File menu. its GitHub repository (made,
  // private or public, synced as it is saved or not, synced now, let go of), and for the project open in the editor,
  // its project file's and manifest's settings
  var PSET={ path:"", name:"" };
  function psetOpen(path, name){ PSET.path=path; PSET.hist=null; PSET.old=false; PSET.repo=""; PSET.name=name||String(path).split(/[\\/]/).pop().replace(/\.fraytools$/i, ""); $("pset-title").textContent=PSET.name; psetShow(true); ghAsk("status"); psetDraw(); }
  // ABOUT: this build, and the open source it is built on (the app reads the list from the project's notice file)
  const ABOUT={ data:null };
  function aboutShow(on){ $("about-overlay").classList.toggle("show", !!on); if(on&&!ABOUT.data) ipcSend("@@about"); }
  window.onAbout=function(d){ ABOUT.data=d; $("about-ver").textContent="Version "+d.version+" · "+d.licence; const box=$("about-list"); box.textContent="";
    (d.credits||[]).forEach(c=>{ const b=document.createElement("button"); b.className="about-row"; b.innerHTML="<b>"+trailEsc(c.name)+"</b><span>"+trailEsc(c.version)+"</span><span class='lic'>"+trailEsc(c.licence)+"</span>"; b.onclick=()=>ipcSend("@@about:open:"+c.url); box.appendChild(b); }); };
  function psetShow(on){ $("pset-overlay").classList.toggle("show", !!on); if(!on) PSET.path=""; }
  function psetDraw(){
    const box=$("pset-body"); if(!box||!PSET.path) return; const st=GH.st, path=PSET.path, k=path.replace(/[\\/][^\\/]*$/, ""), p=st&&st.projects&&st.projects[k], g=p&&p.link, s=GH.sync[path];
    let h="<div class='pset-sec'><div class='pset-h'>"+GH_MARK+"<span>GitHub</span></div>";
    if(!st||!p) h+="<div class='gh-wait'>…</div>";
    else if(!st.login) h+=ghSignInHtml(st);
    else if(!g){ const priv=PSET.priv==null?st.prefs.private!==false:PSET.priv;
      // (a new repository, or one the account has already: those are asked for the first time they are wanted)
      h+="<div class='look-grid'><span class='l-label'>Repository</span>"+ghScopes(!PSET.old, "New", "Existing", "PSET.old=false;psetDraw()", "PSET.old=true;if(!GH.repos)ghAsk('repos');psetDraw()");
      if(PSET.old){ const want=(p.name||PSET.name).toLowerCase(), list=GH.repos||[], on=PSET.repo||((list.find(r=>r.name.split("/").pop().toLowerCase()===want)||list[0]||{}).name)||"";
        h+="<span class='l-label'>Name</span>"+(GH.repos?"<select id='pset-repo' class='l-input' onchange='PSET.repo=this.value'>"+list.map(r=>"<option value=\""+ghEsc(r.name)+"\""+(r.name===on?" selected":"")+">"+trailEsc(r.name)+(r.private?"":" (public)")+"</option>").join("")+"</select>":"<div class='gh-wait'>…</div>")+"</div>"
          +"<div class='pset-acts'><button class='btn-primary'"+(GH.busy==="adopt"||!list.length?" disabled":"")+" onclick=\"psetAdopt()\">"+(GH.busy==="adopt"?"Linking…":"Link Repository")+"</button></div>"; }
      else h+="<span class='l-label'>Name</span><input id='pset-name' class='l-input' value=\""+ghEsc(p.name||PSET.name)+"\" spellcheck='false'>"
        +"<span class='l-label'>Visibility</span>"+ghScopes(priv, "Private", "Public", "PSET.priv=true;psetDraw()", "PSET.priv=false;psetDraw()")+"</div>"
        +"<div class='pset-acts'><button class='btn-primary'"+(GH.busy==="create"?" disabled":"")+" onclick=\"ghDo('create', { name:$('pset-name').value, private:"+priv+" }, "+jsArg(path)+")\">"+(GH.busy==="create"?"Backing up…":"Back up to GitHub")+"</button></div>"; }
    else { const waits=p.waiting||[], inc=GH.inc[path], news=inc&&inc.versions||0;
      const state=s&&s.state==="syncing"?"Syncing…":s&&s.state==="error"?"Not Synced":waits.length?"Needs Your Choice":news?news+(news===1?" New Change":" New Changes"):!p.synced?"Not Synced Yet":p.unsent==null?"Not Synced":p.unsent?p.unsent+(p.unsent===1?" Change":" Changes")+" Not Sent":"Up to Date", own=g.sync==null?st.prefs.sync!==false:g.sync;
      h+="<div class='look-grid'><span class='l-label'>Repository</span><button class='gh-link' title='Open on GitHub' onclick=\"ghAsk('open', null, "+jsArg(path)+")\">"+trailEsc(g.owner+"/"+g.repo)+"</button>"
        +"<span class='l-label'>Visibility</span>"+ghScopes(g.private, "Private", "Public", "ghVis(true, "+jsArg(path)+", "+jsArg(g.repo)+")", "ghVis(false, "+jsArg(path)+", "+jsArg(g.repo)+")")
        +"<span class='l-label'>Sync as you work</span>"+ghScopes(own, "On", "Off", "ghDo('psync', { on:true }, "+jsArg(path)+", ' ')", "ghDo('psync', { on:false }, "+jsArg(path)+", ' ')")
        +"<span class='l-label'>State</span><div class='gh-row'><span class='gh-state"+(s&&s.state==="error"?" bad":"")+"' title=\""+ghEsc(s&&s.state==="error"?s.message:p.synced?String(p.synced).slice(0, 7):"")+"\">"+state+"</span>"
        +"<button class='btn-sm'"+(s&&s.state==="syncing"?" disabled":"")+" onclick=\"ghAsk('sync', null, "+jsArg(path)+")\">"+GH_SYNC+"Sync Now</button></div></div>"
        +(p.big&&p.big.length?"<div class='gh-wait'>Too big for GitHub: "+trailEsc(p.big.map(f=>f.split("/").pop()).join(", "))+"</div>":"")
        +psetWaitHtml(path, waits)+(p.git?"<div class='gh-wait'>This folder is also used with Git. Sync it here or with Git, not both.</div>":"")
        +psetHistHtml(path)
        +"<div class='pset-acts'><button class='btn-ghost' onclick=\"psetUnlink()\">Stop Backing Up</button></div>"; }
    if(GH.err) h+="<div class='gh-err'>"+trailEsc(GH.err)+"</div>";
    h+="</div>";
    if(TRAIL.data&&TRAIL.data.path===path) h+="<div class='pset-sec pset-gen'>"+projPropsHtml()+"</div>";
    box.innerHTML=h;
  }
  // ── ITS VERSIONS. each sync is a version on GitHub: the list, newest first; opened, what it changed (each file, and in
  // an entity which animations); and the project, or one file of it, put back as it was there (what there is now is
  // sent first, so it is a version too and nothing is lost)
  // what both people changed since the last sync: each animation, script or picture, to be kept as it is here or taken as theirs
  function psetWaitHtml(path, waits){
    if(!waits.length) return "";
    let h="<span class='l-label' style='display:block;margin-top:16px;'>Changed by Both of You</span><div class='pv-list'>";
    waits.forEach(w=>w.left.forEach(item=>{ const file=w.path.split("/").pop(), name=item===w.path?file:item===""?"Settings in "+file:item+" in "+file;
      const pick=theirs=>"ghDo('choose', { path:"+jsArg(w.path)+", item:"+jsArg(item)+", theirs:"+theirs+" }, "+jsArg(path)+", ' ')";
      h+="<div class='pv-row pw-row' title=\""+ghEsc(w.path)+"\"><span class='m'>"+trailEsc(name)+"</span><button class='btn-sm' onclick=\""+pick(false)+"\">Keep Mine</button><button class='btn-sm' onclick=\""+pick(true)+"\">Use Theirs</button></div>"; }));
    return h+"</div>";
  }
  function psetHistHtml(path){
    const H=PSET.hist; let h="<span class='l-label' style='display:block;margin-top:16px;'>Versions</span>";
    if(!H) return h+"<div class='pv-acts'><button class='btn-sm' onclick=\"psetHistLoad()\">Show Versions</button></div>";
    if(H.err) return h+"<div class='gh-err'>"+trailEsc(H.err)+"</div><div class='pv-acts'><button class='btn-sm' onclick=\"psetHistLoad()\">Try Again</button></div>";
    if(!H.list) return h+"<div class='gh-wait'>…</div>";
    if(H.busy) h+="<div class='gh-wait'>"+trailEsc(H.busy)+"</div>";
    h+="<div class='pv-list'>"+H.list.map((c, i)=>{ const on=H.open===c.sha;
      return "<button class='pv-row"+(on?" on":"")+"' onclick=\"psetVer("+jsArg(c.sha)+")\" title=\""+ghEsc(String(c.sha).slice(0, 7))+"\"><span class='m'>"+trailEsc(c.message||String(c.sha).slice(0, 7))+"</span><span class='t'>"+trailEsc((c.who?c.who+" · ":"")+psetWhen(c.date))+"</span></button>"
        +(on?psetVerHtml(c, i===0):""); }).join("")+"</div>";
    return h;
  }
  function psetWhen(iso){ const t=Date.parse(iso); if(!isFinite(t)) return ""; const s=Math.max(0, (Date.now()-t)/1000);
    return s<60?"now":s<3600?Math.floor(s/60)+" min ago":s<86400?Math.floor(s/3600)+" h ago":s<86400*7?Math.floor(s/86400)+" d ago":new Date(t).toLocaleDateString(); }
  function psetVerHtml(c, newest){
    const v=(PSET.hist.ver||{})[c.sha]; let h="<div class='pv-ver'>";
    if(!v) return h+"<div class='gh-wait'>…</div></div>";
    if(v.error) return h+"<div class='gh-err'>"+trailEsc(v.error)+"</div></div>";
    const st={ added:"added", removed:"removed", modified:"", renamed:"renamed" };
    (v.files||[]).forEach(f=>{ const a=f.animations, list=(k, say)=>a&&a[k]&&a[k].length?"<span>"+say+" <b>"+a[k].map(trailEsc).join("</b>, <b>")+"</b></span>":"";
      h+="<div class='pv-file'><span class='p' title=\""+ghEsc(f.path)+"\">"+trailEsc(String(f.path).split("/").pop())+"</span><span class='s'>"+(st[f.status]||"")+"</span>"
        +(newest||f.status==="removed"?"":"<button class='tv-ic' title='Restore File' onclick=\"psetRestore("+jsArg(c.sha)+", "+jsArg(f.path)+")\">"+GH_SYNC+"</button>")+"</div>";
      const said=[list("changed", "changed"), list("added", "added"), list("removed", "removed")].filter(Boolean).join(" · "); if(said) h+="<div class='pv-anims'>"+said+"</div>"; });
    if(!newest) h+="<div class='pv-acts'><button class='btn-sm' onclick=\"psetRestore("+jsArg(c.sha)+")\">Restore this version</button></div>";
    return h+"</div>";
  }
  function psetHistLoad(){ PSET.hist={ list:null, ver:{}, open:null }; ghAsk("history", null, PSET.path); psetDraw(); }
  function psetVer(sha){ const H=PSET.hist; if(!H) return; H.open=H.open===sha?null:sha; if(H.open&&!H.ver[sha]) ghAsk("version", { sha:sha }, PSET.path); psetDraw(); }
  function psetRestore(sha, file){ const H=PSET.hist, c=H&&H.list.find(x=>x.sha===sha), when=c?psetWhen(c.date):"", path=PSET.path;
    const what=file?String(file).split("/").pop():PSET.name;
    appAsk("Restore "+what+" as it was "+(/ago$|now/.test(when)?when:"on "+when)+"?", "The current version is backed up first.", [{ label:"Cancel", quiet:true }, { label:"Restore", primary:true, act:()=>{
      // (the open project's unsaved changes are asked about first: it is read again from what is restored)
      const go=()=>{ if(PSET.path!==path) return; PSET.hist.busy="Restoring…"; psetDraw(); ghAsk("restore", file?{ sha:sha, path:file }:{ sha:sha }, path); };
      if(TRAIL.data&&TRAIL.data.path===path) appGuard(go); else go(); } }]);
  }
  function psetHistSaid(v){
    const H=PSET.hist; if(!H||v.project!==PSET.path) return;
    if(v.op==="history"){ if(v.error) H.err=v.error; else { H.list=v.list||[]; H.err=""; } }
    else if(v.op==="version") H.ver[v.sha]=v;
    else if(v.op==="restored"){ H.busy=""; if(v.error){ GH.err=v.error; }
      else { trailStatus("restored "+v.files+" file"+(v.files===1?"":"s")+(v.trashed?", "+v.trashed+" moved to .peptide-trash":"")); if(TRAIL.data&&TRAIL.data.path===v.project) trailReload(); H.list=null; H.ver={}; H.open=null; ghAsk("history", null, v.project); } }
    psetDraw();
  }
  function psetUnlink(){ const path=PSET.path; appAsk("Stop backing up "+PSET.name+"?", "Saves stop syncing. The repository stays on GitHub.", [{ label:"Cancel", quiet:true }, { label:"Stop Backing Up", primary:true, act:()=>ghDo("unlink", null, path, " ") }]); }
  function psetAdopt(){ const repo=$("pset-repo").value, path=PSET.path;
    appAsk("Link to "+repo+"?", "Files that differ here replace the ones in the repository.", [{ label:"Cancel", quiet:true }, { label:"Link Repository", primary:true, act:()=>ghDo("adopt", { repo:repo }, path) }]);
  }
  function ghVis(priv, path, repo){      // made public: anyone can see it, so that is asked first
    if(priv){ ghDo("private", { private:true }, path, " "); return; }
    appAsk("Make "+repo+" public?", "Anyone can see the project and its history.", [{ label:"Cancel", quiet:true }, { label:"Make Public", primary:true, act:()=>ghDo("private", { private:false }, path, " ") }]);
  }
  function edEntityProps(){
    const d=TRAIL.data, stem=ED.sel.file, e=(d.entities||[]).find(x=>x.file===stem), esc=t=>trailEsc(t).replace(/"/g, "&quot;"); $("trail-info").style.display="none"; $("trail-ins-title").textContent="Entity";
    if(!e){ $("trail-vars").innerHTML=""; return; }
    // (one whose file does not read shows why, and nothing to set)
    if(e.broken){ $("trail-vars").innerHTML="<div class='tv-h'>"+trailEsc(stem)+"</div><div class='tv-sub ed-broken'>"+trailEsc(e.broken)+"</div>"; return; }
    const stage=edIsStage(stem), off=stage?" disabled":"";      // (a stage wears no costume: its palette is not a thing to choose)
    const now=edEntityPalette(stem), pals=d.palettes||[], pal=pals.find(p=>p.guid===now.collection), row=(k, v)=>"<tr class='own'><td class='k'>"+k+"</td><td class='v'>"+v+"</td></tr>";
    let h="<div class='tv-h'>"+trailEsc(stem)+"</div><table class='tv-vars'>"+row("id", "<input value=\""+esc(e.id||"")+"\" readonly>")
      +row("palette collection", "<select data-stem=\""+esc(stem)+"\" onchange='edEntityPick(this, true)'"+off+"><option value=''>None</option>"+pals.map(p=>"<option value=\""+esc(p.guid)+"\""+(p.guid===now.collection?" selected":"")+">"+trailEsc(p.id||p.path.split("/").pop())+"</option>").join("")+"</select>")
      +row("palette map", "<select data-stem=\""+esc(stem)+"\" onchange='edEntityPick(this, false)'"+(pal&&!stage?"":" disabled")+">"+(pal?palNow(pal).maps.map(m=>"<option value=\""+esc(m.id)+"\""+(m.id===now.map?" selected":"")+">"+trailEsc(m.name||"")+"</option>").join(""):"")+"</select>")+"</table>";
    if(pal&&!stage) h+="<div class='tv-row' style='margin:10px 0 0;'><button class='inj-act' data-path=\""+esc(pal.path)+"\" onclick=\"palOpenFor("+jsArg(stem)+")\">Edit palette</button></div>";
    $("trail-vars").innerHTML=h;
  }
  function edEntityPick(el, collection){
    const d=TRAIL.data, stem=el.dataset.stem, e=(d.entities||[]).find(x=>x.file===stem), now=edEntityPalette(stem); if(!e) return; if(!ED.tops) ED.tops={};
    let next; if(collection){ const pal=(d.palettes||[]).find(p=>p.guid===el.value); next=pal?{ paletteCollection:pal.guid, paletteMap:(palNow(pal).maps[0]||{}).id||null }:null; } else next={ paletteCollection:now.collection, paletteMap:el.value };
    const was=e.palette||{}, same=next?(next.paletteCollection===was.collection&&next.paletteMap===was.map):(!was.collection&&!was.map);
    if(same) delete ED.tops[stem]; else ED.tops[stem]=next||{}; trailVars(); palRetint(); trailDraw(); peerSoon();
  }
  // ── COSTUMES. the art is stored in a palette's own colours; the page colours each picture for the map its entity wears, so a
  // colour changed in the Palette panel shows on the stage as it is changed. the panel is a palette file's costumes, each
  // colour a swatch: the one costume that is open is the one the stage wears while the panel is up
  const PAL = { path:null, wear:null, cache:{}, sel:null, over:null, hot:null, panX:0, panY:0, edit:false };
  const PAL_ICONS={ back:"<svg viewBox='0 0 24 24' aria-hidden='true'><path d='M15 5l-7 7 7 7'/></svg>", edit:"<svg viewBox='0 0 24 24' aria-hidden='true'><path d='M4 20h4L19 9l-4-4L4 16v4zM13 7l4 4'/></svg>",
    copy:"<svg viewBox='0 0 24 24' aria-hidden='true'><rect x='9' y='9' width='11' height='11' rx='2'/><path d='M5 15V6a2 2 0 0 1 2-2h9'/></svg>", del:"<svg viewBox='0 0 24 24' aria-hidden='true'><path d='M5 7h14M10 7V4h4v3M7 7l1 13h8l1-13'/></svg>",
    add:"<svg viewBox='0 0 24 24' aria-hidden='true'><path d='M12 5v14M5 12h14'/></svg>", sort:"<svg viewBox='0 0 24 24' aria-hidden='true'><path d='M4 7h16M4 12h11M4 17h6'/></svg>" };
  // the colours in an order that keeps like with like: the greys from dark to light, then each hue in turn from dark to light
  function palSorted(now){
    const key=c=>{ const v=parseInt(String(c[1]).slice(-6), 16), r=(v>>16)/255, g=((v>>8)&255)/255, b=(v&255)/255, mx=Math.max(r, g, b), mn=Math.min(r, g, b), l=(mx+mn)/2, d=mx-mn, s=d?d/(1-Math.abs(2*l-1)):0;
      let h=0; if(d){ h=mx===r?((g-b)/d)%6:mx===g?(b-r)/d+2:(r-g)/d+4; h=(h*60+360)%360; } return s<0.12||l<0.06||l>0.96?[-1, l]:[Math.floor(((h+15)%360)/30), l]; };
    return now.colors.map((c, i)=>({ id:c[0], k:key(c), i:i })).sort((a, b)=>a.k[0]-b.k[0]||a.k[1]-b.k[1]||a.i-b.i).map(x=>x.id);
  }
  function palSortFile(){ const p=((TRAIL.data||{}).palettes||[]).find(x=>x.path===PAL.path); if(!p) return; const order=palSorted(palNow(p)), at={}; order.forEach((id, i)=>{ at[id]=i; });
    palChange(v=>{ const was=(v.colors||[]).map(c=>c.$id).join(); v.colors.sort((a, b)=>at[a.$id]-at[b.$id]); (v.maps||[]).forEach(m=>m.colors.sort((a, b)=>(at[a.paletteColorId]===undefined?1e9:at[a.paletteColorId])-(at[b.paletteColorId]===undefined?1e9:at[b.paletteColorId]))); if(was===v.colors.map(c=>c.$id).join()) return false; }); }
  function edPaletteText(path){ const k="file:"+path; return TRAIL.edits[k]!==undefined?TRAIL.edits[k]:(TRAIL.docs[path]||""); }
  function palNow(p){               // a palette file as it is now: with the colours changed here, if any
    const text=TRAIL.edits["file:"+p.path]; if(text===undefined) return p; const c=PAL.cache[p.path]; if(c&&c.text===text) return c.data;
    let v=null; try{ v=JSON.parse(text); }catch(x){ return p; }
    const data={ path:p.path, guid:p.guid, id:p.id, image:v.imageAsset||null, colors:(v.colors||[]).map(q=>[q.$id, q.color, q.name]), maps:(v.maps||[]).map(m=>({ id:m.$id, name:m.name, adjust:((m.pluginMetadata||{})[ED_META]||{}).adjust||null, colors:(m.colors||[]).map(q=>[q.paletteColorId, q.targetColor]) })) };
    PAL.cache[p.path]={ text:text, data:data }; return data;
  }
  function palSwap(stem){           // what each stored colour becomes for the costume that entity wears: rgb -> rgb, or null for none
    const d=TRAIL.data, e=edEntityPalette(stem), p=e.collection&&(d.palettes||[]).find(x=>x.guid===e.collection); if(!p) return null;
    const showing=PAL.wear&&PAL.path===p.path&&!dkState().hidden.palette, now=palNow(p), m=now.maps.find(x=>x.id===(showing?PAL.wear:e.map)); if(!m) return null; if(m.adjust&&edCan("costumeSettings")) return palAdjust(m.adjust);
    const base={}, hex=t=>parseInt(String(t).slice(-6), 16); now.colors.forEach(c=>{ base[c[0]]=hex(c[1]); }); const swap=new Map();
    m.colors.forEach(c=>{ const from=base[c[0]], to=hex(c[1]); if(from!==undefined&&from!==to) swap.set(from, to); }); return swap.size?swap:null;
  }
  // a costume stated as colour settings over the whole art (`palette_gen::adjusted`, the same sums): read like a swap, any colour asked of it
  const PAL_SET=[["hue", "Hue", -180, 180, 1, 0], ["saturation", "Saturation", -100, 100, 1, 0], ["brightness", "Brightness", -100, 100, 1, 0], ["contrast", "Contrast", -100, 100, 1, 0],
    ["redMultiplier", "Red Multiplier", 0, 3, 0.05, 1], ["greenMultiplier", "Green Multiplier", 0, 3, 0.05, 1], ["blueMultiplier", "Blue Multiplier", 0, 3, 0.05, 1],
    ["redOffset", "Red Offset", -255, 255, 1, 0], ["greenOffset", "Green Offset", -255, 255, 1, 0], ["blueOffset", "Blue Offset", -255, 255, 1, 0]];
  const PAL_STEEPER=[0,.01,.02,.04,.05,.06,.07,.08,.1,.11,.12,.14,.15,.16,.17,.18,.2,.21,.22,.24,.25,.27,.28,.3,.32,.34,.36,.38,.4,.42,.44,.46,.48,.5,.53,.56,.59,.62,.65,.68,.71,.74,.77,.8,.83,.86,.89,.92,.95,.98,1,1.06,1.12,1.18,1.24,1.3,1.36,1.42,1.48,1.54,1.6,1.66,1.72,1.78,1.84,1.9,1.96,2,2.12,2.25,2.37,2.5,2.62,2.75,2.87,3,3.2,3.4,3.6,3.8,4,4.3,4.7,4.9,5,5.5,6,6.5,6.8,7,7.3,7.5,7.8,8,8.4,8.7,9,9.4,9.6,9.8,10];
  function palSettings(now){ return edCan("costumeSettings")&&now.maps.some(m=>m.adjust); }
  function palAdjust(a){
    const g=(k, d)=>typeof a[k]==="number"?a[k]:d, bright=g("brightness", 0), con=Math.max(-100, Math.min(100, g("contrast", 0))), slope=con>0?1+PAL_STEEPER[Math.trunc(con)]:1+con/100, s=g("saturation", 0), sat=s>0?1+3*s/100:1+s/100,
      hue=g("hue", 0)*Math.PI/180, cos=Math.cos(hue), sin=Math.sin(hue), mul=["red", "green", "blue"].map(n=>g(n+"Multiplier", 1)), off=["red", "green", "blue"].map(n=>g(n+"Offset", 0)), kept=new Map(), cut=v=>Math.round(Math.max(0, Math.min(255, v)));
    return { size:1, get:rgb=>{ let out=kept.get(rgb); if(out!==undefined) return out;
      let c=[rgb>>16, (rgb>>8)&255, rgb&255].map(v=>(v+bright)*slope+63.5*(1-slope)); const grey=(1-sat)*(0.3086*c[0]+0.6094*c[1]+0.082*c[2]); c=c.map(v=>v*sat+grey);
      const l=0.213*c[0]+0.715*c[1]+0.072*c[2], t=[-0.213*c[0]-0.715*c[1]+0.928*c[2], 0.143*c[0]+0.14*c[1]-0.283*c[2], -0.787*c[0]+0.715*c[1]+0.072*c[2]];
      const v=c.map((x, i)=>cut(cut(l+(x-l)*cos+t[i]*sin)*mul[i]+off[i])); out=(v[0]<<16)|(v[1]<<8)|v[2]; kept.set(rgb, out); return out; } };
  }
  function palTint(guid){
    STAGE_PICS++;      // (a picture loaded or recoloured: a kept backdrop is drawn again)
    const raw=(TRAIL.raw||{})[guid]; if(!raw||!raw.naturalWidth||!TRAIL.data) return; const stem=(TRAIL.data.imageEntity||{})[guid], swap=stem?palSwap(stem):null;
    if(!swap){ TRAIL.imgs[guid]=raw; return; }
    TRAIL.imgs[guid]=palRecolor(raw, swap);
  }
  function palRecolor(raw, swap){   // a picture in a costume's colours (the picture itself when it can't be read)
    if(!swap||!raw||!raw.naturalWidth) return raw;
    const c=document.createElement("canvas"); c.width=raw.naturalWidth; c.height=raw.naturalHeight; const x=c.getContext("2d", { willReadFrequently:true }); x.drawImage(raw, 0, 0);
    let px; try{ px=x.getImageData(0, 0, c.width, c.height); }catch(err){ return raw; } const b=px.data;
    for(let i=0;i<b.length;i+=4){ if(!b[i+3]) continue; const to=swap.get((b[i]<<16)|(b[i+1]<<8)|b[i+2]); if(to!==undefined){ b[i]=to>>16; b[i+1]=(to>>8)&255; b[i+2]=to&255; } }
    x.putImageData(px, 0, 0); c.naturalWidth=c.width; c.naturalHeight=c.height; return c;      // (drawn as a picture is, sizes and all)
  }
  // frames a game drew in the colours the art is stored in wear the costume the move's pictures wear
  function palRetint(){ if(!TRAIL.data||!TRAIL.raw) return; Object.keys(TRAIL.raw).forEach(palTint); TRAIL.tints=null; trailStage(); if(TRAIL.tiles) trailDraw(); palPaint(); }
  function palOpen(path, mapId, edit){    // the Palette panel on that file, with one costume open (the one named, else the first)
    const d=TRAIL.data, p=d&&(d.palettes||[]).find(x=>x.path===path); if(!p) return; PAL.path=path; if(edit!==undefined) PAL.edit=!!edit; { const maps=palNow(p).maps; PAL.wear=mapId||(PAL.wear&&maps.some(m=>m.id===PAL.wear)?PAL.wear:(maps[0]||{}).id)||null; }
    if(dkState().hidden.palette) dkOpen("palette"); else { palDraw(); palRetint(); }
  }
  function palOpenFor(stem){ const e=edEntityPalette(stem), p=(TRAIL.data.palettes||[]).find(x=>x.guid===e.collection); if(p) palOpen(p.path, e.map, true); }
  function palDraw(){
    const d=TRAIL.data, box=$("pal-box"); if(!box) return; const pals=(d&&d.palettes)||[], p=pals.find(x=>x.path===PAL.path)||pals[0]; if(!p){ box.innerHTML=""; return; } PAL.path=p.path;
    if(TRAIL.docs[p.path]===undefined&&!PAL.asked){ PAL.asked=p.path; ipcSend("@@trail:file:"+JSON.stringify({ project:d.path, path:p.path })); }      // (its text, which every change here is written in)
    const now=palNow(p), esc=t=>trailEsc(t).replace(/"/g, "&quot;"), names={}; now.colors.forEach(c=>{ names[c[0]]=c[2]||""; }); if(!now.maps.some(m=>m.id===PAL.wear)) PAL.wear=(now.maps[0]||{}).id||null;
    const sw=t=>{ const h=String(t||"").slice(-6).toLowerCase(); return "#"+(/^[0-9a-f]{6}$/.test(h)?h:"000000"); }, base={}; now.colors.forEach(c=>{ base[c[0]]=c[1]; }); const m=now.maps.find(x=>x.id===PAL.wear);
    const files=pals.length>1?"<select class='tv-select' onchange='palOpen(this.value)'>"+pals.map(q=>"<option value=\""+esc(q.path)+"\""+(q.path===p.path?" selected":"")+">"+trailEsc(q.id||q.path.split("/").pop())+"</option>").join("")+"</select>":"";
    const plain=q=>palSettings(now)&&!q.adjust;      // (where costumes are settings, the one with none wears the art as it is: nothing in it to change)
    let h="";
    if(!PAL.edit||!m||plain(m)){               // the costumes to pick from: the one picked is the one the stage wears
      if(files) h+="<div class='pal-top'>"+files+"</div>";
      now.maps.forEach((q, i)=>{ const seen={}, strip=q.colors.map(c=>sw(c[1])).filter(c=>seen[c]?false:(seen[c]=true)).slice(0, 24).map(c=>"<i style='background:"+c+"'></i>").join("");
        h+="<div class='pal-row"+(q.id===PAL.wear?" on":"")+"' data-map=\""+esc(q.id)+"\" onclick='palWear(this.dataset.map)' ondblclick='palEdit(this.dataset.map)'><span class='nm'>"+trailEsc(q.name||"costume "+(i+1))+"</span><span class='sw'>"+strip+"</span>"
          +(plain(q)?"":"<button class='tv-ic' title='Edit' onclick='event.stopPropagation();palEdit(this.parentNode.dataset.map)'>"+PAL_ICONS.edit+"</button>")
          +"<button class='tv-ic' title='Duplicate' onclick='event.stopPropagation();palMapAdd(this.parentNode.dataset.map)'>"+PAL_ICONS.copy+"</button>"
          +(palMapKept(now, q.id)?"":"<button class='tv-ic' title='Delete' onclick='event.stopPropagation();palMapDelete(this.parentNode.dataset.map)'>"+PAL_ICONS.del+"</button>")+"</div>"; });
      h+="<div class='pal-top'><button class='tv-ic' title='New costume' onclick='palMapAdd(null)'>"+PAL_ICONS.add+"</button></div>";
    } else if(m.adjust&&edCan("costumeSettings")){      // one costume open that is settings over the whole art: its name and each setting
      h+="<div class='pal-top'><button class='tv-ic' title='Back to Costumes' onclick='palEdit(null)'>"+PAL_ICONS.back+"</button><input value=\""+esc(m.name||"")+"\" title='Costume Name' readonly></div><table class='pal-set'>"
        +PAL_SET.map(q=>{ const v=typeof m.adjust[q[0]]==="number"?m.adjust[q[0]]:q[5]; return "<tr><td>"+q[1]+"</td>"+["range", "number"].map(t=>"<td><input type='"+t+"' data-key='"+q[0]+"' title='"+q[1]+"' min='"+q[2]+"' max='"+q[3]+"' step='"+(t==="range"?q[4]:"any")+"' value='"+v+"' oninput='palSetting(this)'></td>").join("")+"</tr>"; }).join("")+"</table>";
    } else {                         // one costume open: its name, and every colour as the stored colour beside what it becomes
      h+="<div class='pal-top'><button class='tv-ic' title='Back to Costumes' onclick='palEdit(null)'>"+PAL_ICONS.back+"</button><input value=\""+esc(m.name||"")+"\" title='Costume Name' data-id=\""+esc(m.id)+"\" onchange='palName(this.dataset.id, this.value)'>"
        +"<button class='tv-ic"+(PAL.sorted!==false?" set":"")+"' title='"+(PAL.sorted!==false?"Sorted by Color":"File Order")+"' onclick='PAL.sorted=PAL.sorted===false;palDraw()'>"+PAL_ICONS.sort+"</button></div>";
      h+="<div class='pal-top pal' id='pal-crow' style='display:none'><input type='color' id='pal-cbase' title='Base Color' onchange='palBase(PAL.sel, this.value)'><input class='pal-name' id='pal-cname' title='Color Name' onchange='palName(this.dataset.id, this.value)'>"
        +"<button class='tv-ic' title='Delete Color' onclick='palColorDelete(PAL.sel)'>"+PAL_ICONS.del+"</button></div>";
      const shown=PAL.sorted!==false?palSorted(now).map(id=>m.colors.find(c=>c[0]===id)).filter(Boolean):m.colors;
      h+="<div class='pal'>"+shown.map(c=>"<span class='pal-pair"+(c[0]===PAL.sel?" on":"")+"' data-color=\""+esc(c[0])+"\" title=\""+esc(names[c[0]]||"")+"\" onclick='palPick(this.dataset.color)'><i style='background:"+sw(base[c[0]])+"'></i>"
        +"<input type='color' value='"+sw(c[1])+"' data-map=\""+esc(m.id)+"\" data-color=\""+esc(c[0])+"\" oninput='palSet(this)' onchange='palSet(this)'></span>").join("")+"<button class='tv-ic' title='Add Color' onclick='palColorAdd()'>"+PAL_ICONS.add+"</button></div>";
    }
    palStart(); setTimeout(palMark, 0);
    const top=box.scrollTop; box.innerHTML=h; box.scrollTop=top;
  }
  function palWear(mapId){ PAL.wear=mapId; palDraw(); palRetint(); }
  function palEdit(mapId){ PAL.edit=!!mapId; if(mapId) PAL.wear=mapId; PAL.sel=null; palDraw(); palRetint(); }
  function palName(id, value){      // a costume's name, or a colour's: written in the file's own text, where the thing with that id states it
    const path=PAL.path, text=edPaletteText(path), at=text.indexOf('"$id": "'+id+'"'); if(at<0) return; const next=text.indexOf('"$id": "', at+10), m=/"name":\s*"(?:[^"\\]|\\.)*"/.exec(text.slice(at, next<0?text.length:next)); if(!m) return;
    const out=text.slice(0, at+m.index)+'"name": '+JSON.stringify(String(value))+text.slice(at+m.index+m[0].length);
    if(out===(TRAIL.docs[path]||"")) delete TRAIL.edits["file:"+path]; else TRAIL.edits["file:"+path]=out; palDraw(); trailSaveShow(); peerSoon();
  }
  // the file's preview picture stands above the colours, wearing the open costume. every pixel is known by which of the
  // palette's colours it is, so a click on the picture picks that colour below, and a colour pointed at below stands out above
  function palPre(p, now){
    const im=now.image&&(TRAIL.raw||{})[now.image]; if(!im||!im.naturalWidth) return null; const key=now.image+"|"+now.colors.map(c=>c[1]).join(","); if(PAL.pre&&PAL.pre.key===key) return PAL.pre;
    const w=im.naturalWidth, h=im.naturalHeight, c=document.createElement("canvas"); c.width=w; c.height=h; const x=c.getContext("2d", { willReadFrequently:true }); x.drawImage(im, 0, 0);
    let px; try{ px=x.getImageData(0, 0, w, h); }catch(err){ return null; }
    const at=new Map(); now.colors.forEach((q, i)=>{ const v=parseInt(String(q[1]).slice(-6), 16); if(!at.has(v)) at.set(v, i); });
    const src=new Uint8ClampedArray(px.data), idx=new Int16Array(w*h);
    for(let i=0;i<idx.length;i++){ const o=i*4, k=src[o+3]?at.get((src[o]<<16)|(src[o+1]<<8)|src[o+2]):undefined; idx[i]=k===undefined?-1:k; }
    return PAL.pre={ key:key, w:w, h:h, src:src, idx:idx, cv:c, cx:x, px:px };
  }
  function palPaint(){
    const view=$("pal-view"), cv=$("pal-cv"); if(!view||!cv||dkState().hidden.palette) return; const d=TRAIL.data, p=d&&(d.palettes||[]).find(x=>x.path===PAL.path), now=p&&palNow(p), pre=now&&palPre(p, now);
    const show=pre&&PAL.edit; view.style.display=show?"":"none"; if(!show){ PAL.at=null; return; }
    const m=now.maps.find(x=>x.id===PAL.wear), to=new Int32Array(now.colors.length).fill(-1), ix={}; now.colors.forEach((c, i)=>{ ix[c[0]]=i; });
    if(m) m.colors.forEach(c=>{ const i=ix[c[0]]; if(i!==undefined) to[i]=parseInt(String(c[1]).slice(-6), 16); }); const all=m&&m.adjust&&edCan("costumeSettings")?palAdjust(m.adjust):null;
    const hot=PAL.hot!=null&&ix[PAL.hot]!==undefined?ix[PAL.hot]:-1, b=pre.px.data, s=pre.src, id=pre.idx;
    for(let i=0;i<id.length;i++){ const o=i*4, k=id[i], t=all?all.get((s[o]<<16)|(s[o+1]<<8)|s[o+2]):k>=0?to[k]:-1; if(t>=0){ b[o]=t>>16; b[o+1]=(t>>8)&255; b[o+2]=t&255; } else { b[o]=s[o]; b[o+1]=s[o+1]; b[o+2]=s[o+2]; } b[o+3]=hot>=0&&k!==hot?s[o+3]>>3:s[o+3]; }
    pre.cx.putImageData(pre.px, 0, 0);
    const r=window.devicePixelRatio||1, W=view.clientWidth, H=view.clientHeight; if(!W||!H) return; if(cv.width!==Math.round(W*r)||cv.height!==Math.round(H*r)){ cv.width=Math.round(W*r); cv.height=Math.round(H*r); }
    const g=cv.getContext("2d"); g.setTransform(r, 0, 0, r, 0, 0); g.clearRect(0, 0, W, H); g.imageSmoothingEnabled=false;
    const Z=Math.min((W-16)/pre.w, (H-16)/pre.h)*(ZOOM.palette.v/100), x=(W-pre.w*Z)/2+PAL.panX, y=(H-pre.h*Z)/2+PAL.panY; PAL.at={ x:x, y:y, Z:Z }; g.drawImage(pre.cv, x, y, pre.w*Z, pre.h*Z);
  }
  function palPreview(guid, url){   // that picture becomes the palette file's preview: the file names it, and the panel shows it
    const d=TRAIL.data, pals=(d&&d.palettes)||[], p=pals.find(x=>x.path===PAL.path)||pals[0]; if(!p||!guid) return; const text=edPaletteText(p.path);
    if(!text){ PAL.pending={ guid:guid, url:url }; palOpen(p.path); return; }
    const out=text.replace(/("imageAsset":\s*)(null|"[^"]*")/, (m, a)=>a+'"'+guid+'"'); if(out===(TRAIL.docs[p.path]||"")) delete TRAIL.edits["file:"+p.path]; else TRAIL.edits["file:"+p.path]=out;
    const im=new Image(); im.onload=()=>{ (TRAIL.raw=TRAIL.raw||{})[guid]=im; if(!TRAIL.imgs[guid]) TRAIL.imgs[guid]=im; (d.images=d.images||{})[guid]=url; PAL.panX=0; PAL.panY=0; palOpen(p.path); trailSaveShow(); peerSoon(); }; im.src=url;
  }
  function palAt(e){                // which of the palette's colours is under the pointer, if any
    const a=PAL.at, pre=PAL.pre; if(!a||!pre) return null; const r=$("pal-view").getBoundingClientRect(), u=Math.floor((e.clientX-r.left-a.x)/a.Z), v=Math.floor((e.clientY-r.top-a.y)/a.Z);
    if(u<0||v<0||u>=pre.w||v>=pre.h) return null; const k=pre.idx[v*pre.w+u], p=k>=0&&(TRAIL.data.palettes||[]).find(x=>x.path===PAL.path); return p?palNow(p).colors[k][0]:null;
  }
  function palUnder(e){             // the picture's own colour under the pointer, as 0xFFRRGGBB, where it is drawn at all
    const a=PAL.at, pre=PAL.pre; if(!a||!pre) return null; const r=$("pal-view").getBoundingClientRect(), u=Math.floor((e.clientX-r.left-a.x)/a.Z), v=Math.floor((e.clientY-r.top-a.y)/a.Z);
    if(u<0||v<0||u>=pre.w||v>=pre.h) return null; const o=(v*pre.w+u)*4, s=pre.src; return s[o+3]?"0xFF"+((1<<24)|(s[o]<<16)|(s[o+1]<<8)|s[o+2]).toString(16).slice(1).toUpperCase():null;
  }
  // a change to what the palette file holds (a costume or a colour added, copied or taken out): the file is read, changed and written back as the editor writes it
  function palChange(fn){
    const path=PAL.path, text=edPaletteText(path); if(!text) return; let v; try{ v=JSON.parse(text); }catch(x){ return; } if(fn(v)===false) return;
    const out=JSON.stringify(v, null, 2); if(out===(TRAIL.docs[path]||"")) delete TRAIL.edits["file:"+path]; else TRAIL.edits["file:"+path]=out; palDraw(); palRetint(); trailSaveShow(); peerSoon();
  }
  const PAL_FM="com.fraymakers.FraymakersMetadata";
  function palMapKept(now, id){     // a costume that cannot go: the last one, or one an entity wears
    return now.maps.length<2||((TRAIL.data||{}).entities||[]).some(e=>edEntityPalette(e.file).map===id);
  }
  function palMapAdd(from){         // a new costume: a copy of that one, or every colour as it is stored
    const id=edUid(); palChange(v=>{ const src=from&&(v.maps||[]).find(m=>m.$id===from), names=(v.maps||[]).map(m=>m.name); let name=src?(src.name||"costume")+" copy":"New costume", n=2; const stem=name; while(names.indexOf(name)>=0) name=stem+" "+(n++);
      const meta={}; meta[PAL_FM]={ isBase:false }; const set=src?((src.pluginMetadata||{})[ED_META]||{}).adjust:null; if(edCan("costumeSettings")&&(v.maps||[]).some(m=>((m.pluginMetadata||{})[ED_META]||{}).adjust)) meta[ED_META]={ adjust:Object.assign({}, set||{}) };
      const made={ $id:id, colors:src?src.colors.map(c=>({ paletteColorId:c.paletteColorId, targetColor:c.targetColor })):(v.colors||[]).map(c=>({ paletteColorId:c.$id, targetColor:c.color })), name:name, pluginMetadata:meta };
      (v.maps=v.maps||[]).splice(src?v.maps.indexOf(src)+1:v.maps.length, 0, made); PAL.wear=id; });
  }
  function palMapDelete(id){ palChange(v=>{ const i=(v.maps||[]).findIndex(m=>m.$id===id); if(i<0||v.maps.length<2) return false; v.maps.splice(i, 1); if(PAL.wear===id) PAL.wear=v.maps[Math.min(i, v.maps.length-1)].$id; }); }
  function palColorAdd(hex){        // a new stored colour, which every costume leaves as it is until it says otherwise
    const id=edUid(), color=hex||"0xFF000000"; palChange(v=>{ if((v.colors||[]).some(c=>c.color===color)&&hex) return false; const n=(v.colors||[]).length, pad=String(n).length<2?"0"+n:String(n);
      (v.colors=v.colors||[]).push({ $id:id, color:color, name:"color_"+pad, pluginMetadata:{} }); (v.maps||[]).forEach(m=>m.colors.push({ paletteColorId:id, targetColor:color })); PAL.sel=id; });
  }
  function palColorDelete(id){ if(!id) return; palChange(v=>{ const i=(v.colors||[]).findIndex(c=>c.$id===id); if(i<0) return false; v.colors.splice(i, 1); (v.maps||[]).forEach(m=>{ m.colors=m.colors.filter(c=>c.paletteColorId!==id); }); PAL.sel=null; }); }
  function palMove(what, id, dir){  // a costume or a colour changes places with the one beside it (a colour in every costume's list too)
    palChange(v=>{ const swap=(a, at)=>{ const i=a.findIndex(at), j=i+dir; if(i<0||j<0||j>=a.length) return false; const x=a[i]; a[i]=a[j]; a[j]=x; return true; };
      if(what==="map") return swap(v.maps||[], m=>m.$id===id); const other=(v.colors||[])[(v.colors||[]).findIndex(c=>c.$id===id)+dir]; if(!other||!swap(v.colors, c=>c.$id===id)) return false;
      (v.maps||[]).forEach(m=>{ const i=m.colors.findIndex(c=>c.paletteColorId===id), j=m.colors.findIndex(c=>c.paletteColorId===other.$id); if(i>=0&&j>=0){ const x=m.colors[i]; m.colors[i]=m.colors[j]; m.colors[j]=x; } }); });
  }
  function palBase(id, value){      // a stored colour changed: the costumes that left it as it was still leave it as it is
    const to="0xFF"+String(value).slice(1).toUpperCase(); palChange(v=>{ const c=(v.colors||[]).find(q=>q.$id===id); if(!c||c.color===to) return false; const was=c.color; c.color=to;
      (v.maps||[]).forEach(m=>m.colors.forEach(q=>{ if(q.paletteColorId===id&&q.targetColor===was) q.targetColor=to; })); });
  }
  function palMark(){              // which colour is picked and which is pointed at, and the picked one's name to change
    document.querySelectorAll("#pal-box .pal-pair").forEach(el=>{ el.classList.toggle("on", el.dataset.color===PAL.sel); el.classList.toggle("hot", el.dataset.color===PAL.over); });
    const name=$("pal-cname"), p=name&&((TRAIL.data||{}).palettes||[]).find(x=>x.path===PAL.path), c=p&&palNow(p).colors.find(q=>q[0]===PAL.sel);
    if(name){ $("pal-crow").style.display=c?"":"none"; if(c&&name.dataset.id!==c[0]){ name.dataset.id=c[0]; name.value=c[2]||""; } if(c) $("pal-cbase").value="#"+String(c[1]).slice(-6).toLowerCase(); }
  }
  function palPick(id, show){ PAL.sel=id; palMark(); const el=show&&document.querySelector("#pal-box .pal-pair.on"); if(el) el.scrollIntoView({ block:"nearest" }); }
  function palStart(){
    if(PAL.wired) return; const view=$("pal-view"), box=$("pal-box"); if(!view||!box) return; PAL.wired=true; let down=null;
    view.addEventListener("pointerdown", e=>{ if(e.button||e.target.closest(".zm")) return; down={ x:e.clientX, y:e.clientY, px:PAL.panX, py:PAL.panY, moved:false }; view.setPointerCapture(e.pointerId); });
    view.addEventListener("pointermove", e=>{
      if(down){ const dx=e.clientX-down.x, dy=e.clientY-down.y; if(down.moved||Math.abs(dx)+Math.abs(dy)>3){ down.moved=true; PAL.panX=down.px+dx; PAL.panY=down.py+dy; palPaint(); } return; }
      const id=palAt(e); if(id!==PAL.over){ PAL.over=id; palMark(); } view.style.cursor=id?"crosshair":"grab"; });
    view.addEventListener("pointerup", e=>{ const was=down; down=null; if(was&&!was.moved){ const id=palAt(e); if(id) palPick(id, true); else if(e.shiftKey){ const hex=palUnder(e), p=((TRAIL.data||{}).palettes||[]).find(x=>x.path===PAL.path); if(hex&&p&&!palSettings(palNow(p))) palColorAdd(hex); } } });
    view.addEventListener("pointerleave", ()=>{ if(PAL.over){ PAL.over=null; palMark(); } });
    box.addEventListener("mouseover", e=>{ const el=e.target.closest&&e.target.closest(".pal-pair"), id=el?el.dataset.color:null; if(id!==PAL.hot){ PAL.hot=id; palPaint(); } });
    box.addEventListener("mouseleave", ()=>{ if(PAL.hot){ PAL.hot=null; palPaint(); } });
    if(window.ResizeObserver) new ResizeObserver(()=>palPaint()).observe(view);
  }
  function palSetting(el){          // a setting changed: the costume's own, and what it makes of each colour with it
    const path=PAL.path, q=PAL_SET.find(x=>x[0]===el.dataset.key), n=parseFloat(el.value); if(!q||!isFinite(n)) return; let v; try{ v=JSON.parse(edPaletteText(path)); }catch(x){ return; }
    const m=(v.maps||[]).find(x=>x.$id===PAL.wear), mine=m&&(m.pluginMetadata||{})[ED_META]; if(!mine||!mine.adjust) return; if(n===q[5]) delete mine.adjust[q[0]]; else mine.adjust[q[0]]=n;
    const to=palAdjust(mine.adjust), base={}; (v.colors||[]).forEach(c=>{ base[c.$id]=c.color; }); m.colors.forEach(c=>{ if(base[c.paletteColorId]) c.targetColor="0xFF"+((1<<24)|to.get(parseInt(base[c.paletteColorId].slice(-6), 16))).toString(16).slice(1).toUpperCase(); });
    el.closest("tr").querySelectorAll("input").forEach(x=>{ if(x!==el) x.value=n; });
    const out=JSON.stringify(v, null, 2); if(out===(TRAIL.docs[path]||"")) delete TRAIL.edits["file:"+path]; else TRAIL.edits["file:"+path]=out; palRetint(); trailSaveShow(); peerSoon();
  }
  function palSet(el){              // a swatch changed: the color is changed in the file's own text, with JSON fallback
    const path=PAL.path, text=edPaletteText(path); if(!text) return; const at=text.indexOf('"$id": "'+el.dataset.map+'"');
    const c=at>=0?text.indexOf('"paletteColorId": "'+el.dataset.color+'"', at):-1, next=at>=0?text.indexOf('"$id": "', at+10):-1, t=c>=0&&(next<0||c<next)?text.indexOf('"targetColor": "', c):-1;
    let out="";
    if(t>=0){ const from=t+16, made=text.slice(from, from+4)+el.value.slice(1).toUpperCase(); out=text.slice(0, from)+made+text.slice(from+10); }
    else { let v; try{ v=JSON.parse(text); }catch(x){ return; } const m=(v.maps||[]).find(x=>x.$id===el.dataset.map), q=m&&(m.colors||[]).find(x=>x.paletteColorId===el.dataset.color); if(!q) return; const hd=String(q.targetColor||"0xFF").slice(0, 4); q.targetColor=(hd.length===4?hd:"0xFF")+el.value.slice(1).toUpperCase(); out=JSON.stringify(v, null, 2); }
    if(out===(TRAIL.docs[path]||"")) delete TRAIL.edits["file:"+path]; else TRAIL.edits["file:"+path]=out; palRetint(); trailSaveShow(); peerSoon();
  }
  function edFileProps(){
    if(!ED.sel.file.url) return edTextProps();
    const f=ED.sel.file, name=f.path.split("/").pop(), esc=t=>trailEsc(t).replace(/"/g,"&quot;"), sound=f.url.indexOf("data:audio")===0, v=TRAIL.view;
    const row=(k, val)=>"<tr><td class='k'>"+k+"</td><td class='v' style='font-variant-numeric:tabular-nums'>"+val+"</td></tr>";
    const size=f.size>=1048576?(f.size/1048576).toFixed(1)+" MB":Math.max(1, Math.round(f.size/1024))+" KB";
    let h="<div class='tv-h'>"+trailEsc(name)+"</div><div class='tv-sub'>"+trailEsc(f.path.split("/").slice(0, -1).join("/"))+"</div><table class='tv-vars'>";
    if(sound){ const snd=f.sound; if(snd) h+=row("Length", fileClock(snd.seconds))+row("Rate", snd.rate+" Hz")+row("Channels", snd.channels===1?"Mono":snd.channels===2?"Stereo":snd.channels); }
    else { const im=v&&v.img; if(im&&im.naturalWidth) h+=row("Size", im.naturalWidth+" × "+im.naturalHeight); }
    h+=row("File", size); if(f.id) h+=row("Id", "<code>"+trailEsc(f.id)+"</code>"); h+="</table>";
    { const now=trailNow(), l=!sound&&f.guid&&now&&now.move&&(edLayerOf(now, ED.picLayer)||now.move.layers.find(x=>x.type==="IMAGE"&&!x.locked)); ED.picFile=f;
      if(l) h+="<div class='tv-row' style='margin:10px 0;'><button class='inj-act primary' onclick=\"edPictureUse("+jsArg(l.id)+")\">Use on "+trailEsc(l.name||"the picture layer")+"</button></div>";
      if(!sound&&f.guid&&((TRAIL.data||{}).palettes||[]).length) h+="<div class='tv-row' style='margin:0 0 10px;'><button class='inj-act' onclick='palPreview(ED.picFile.guid, ED.picFile.url)'>Use as palette preview</button></div>"; }
    $("trail-vars").innerHTML=h; $("trail-info").style.display="none"; $("trail-ins-title").textContent=sound?"Sound":"Picture";
  }

  // a text file of the library: the manifest and the project file are the project's settings; any other shows what it is
  function edTextProps(){
    const d=TRAIL.data, path=ED.sel.file.path; if(path===PROJ_MANIFEST||path===d.projectFile) return edProjectProps();
    const name=path.split("/").pop(), k="file:"+path, text=TRAIL.edits[k]!==undefined?TRAIL.edits[k]:(TRAIL.docs[path]||""), ext=(name.match(/\.([^.]+)$/)||["", ""])[1];
    const bytes=new Blob([text]).size, size=bytes>=1048576?(bytes/1048576).toFixed(1)+" MB":bytes>=1024?Math.round(bytes/1024)+" KB":bytes+" B";
    const row=(k, val)=>"<tr><td class='k'>"+k+"</td><td class='v' style='font-variant-numeric:tabular-nums'>"+val+"</td></tr>";
    $("trail-vars").innerHTML="<div class='tv-h'>"+trailEsc(name)+"</div><div class='tv-sub'>"+trailEsc(path.split("/").slice(0, -1).join("/"))+"</div><table class='tv-vars'>"
      +(ext?row("Type", trailEsc(ext.toUpperCase())):"")+row("Lines", text?text.split("\n").length:0)+row("File", size)+(TRAIL.edits[k]!==undefined?row("Changes", "Unsaved"):"")+"</table>";
    $("trail-info").style.display="none"; $("trail-ins-title").textContent="File";
  }

  // ── LIBRARY FILES ONTO THE TIMELINE. pictures become a new picture layer, a keyframe each, every one shown for the same number
  // of frames or for the time its GIF or Aseprite file gave it; a sound becomes a line in the frame script on the frame it starts on, which is how
  // Fraymakers plays sounds, and shows on the Sounds lane as a clip as long as the sound
  function edPlaceAsk(paths, frame, at, layer){
    const d=TRAIL.data, now=trailNow(); if(!d||!now||!now.move||!paths.length) return; ED.placeAt=at||null; ED.placeLayer=layer||null;
    trailStatus("…"); ipcSend("@@trail:place:"+JSON.stringify({ project:d.path, paths:paths, at:frame }));
  }
  // how many frames each picture gets is asked only of several (a folder of them, a GIF's frames): one picture goes on
  // as it is, over the frames of the picture it lands on, else one frame (a GIF its own timing)
  window.onTrailPlace=function(list, frame){ trailStatus(""); if(!list||!list.length) return; const f=Math.max(0, frame|0);
    if(list.length===1) edPlacePictures(list, f, list[0].frames?"gif":"one", ED.placeLayer); else edPlacePop(list, f); };
  function edPlacePop(list, frame){
    document.querySelectorAll(".place-pop").forEach(x=>x.remove());
    const timed=list.some(p=>p.frames), was=prefGet("peptide.place.each")||(timed?"gif":"2"); let each=was==="gif"&&!timed?"2":was;
    const pop=document.createElement("div"); pop.className="ctx place-pop";
    const draw=()=>{ const opt=(v, t)=>"<button class='inj-scope"+(String(each)===v?" on":"")+"' data-v='"+v+"'>"+t+"</button>";
      pop.innerHTML="<div class='ttl'>"+list.length+" picture"+(list.length===1?"":"s")+"</div><div class='place-row'><span class='inj-scopes' data-place>"
        +(timed?opt("gif", "File Timing"):"")+["1","2","3","4"].map(v=>opt(v, v)).join("")+"</span><input class='l-input place-n' type='number' min='1' max='600' value='"+(each==="gif"?"":each)+"' placeholder='n' title='Frames each'></div>"
        +"<div class='place-row end'><button class='inj-act quiet' data-act='no'>Cancel</button><button class='inj-act primary' data-act='go'>Place</button></div>";
      pop.querySelectorAll("[data-place] button").forEach(b=>b.onclick=()=>{ each=b.dataset.v; draw(); });
      const n=pop.querySelector(".place-n"); n.oninput=()=>{ const v=parseInt(n.value, 10); if(v>0){ each=String(v); pop.querySelectorAll("[data-place] button").forEach(b=>b.classList.toggle("on", b.dataset.v===each)); } };
      n.onkeydown=e=>{ if(e.key==="Enter") go(); if(e.key==="Escape") pop.remove(); };
      pop.querySelector("[data-act=no]").onclick=()=>pop.remove(); pop.querySelector("[data-act=go]").onclick=go; segSoon(); };
    const go=()=>{ pop.remove(); prefSet("peptide.place.each", each); edPlacePictures(list, frame, each==="gif"?"gif":Math.max(1, parseInt(each, 10)||1), ED.placeLayer); };
    draw(); document.body.appendChild(pop);
    // (measured at its own size: it opens scaled, and a scaled box would let it run off the window)
    const at=ED.placeAt, r={ width:pop.offsetWidth, height:pop.offsetHeight }, x=at?at.x:innerWidth/2-r.width/2, y=at?at.y:innerHeight/2-r.height/2;
    pop.style.left=Math.max(8, Math.min(innerWidth-r.width-8, x))+"px"; pop.style.top=Math.max(8, Math.min(innerHeight-r.height-8, y))+"px";
    const off=e=>{ if(!pop.isConnected){ document.removeEventListener("pointerdown", off, true); return; } if(!pop.contains(e.target)){ pop.remove(); document.removeEventListener("pointerdown", off, true); } };
    setTimeout(()=>document.addEventListener("pointerdown", off, true), 0);
  }
  function edPlacePictures(list, start, each, layer){
    const now=trailNow(), d=TRAIL.data; if(!now||!now.move||!d) return; const move=now.move, onto=layer?edLayer(move, layer):null;
    // its name: the folder the pictures share (a GIF's frames are in one named after it), else the first picture's
    const dirs=list.map(p=>p.path.split("/").slice(-2, -1)[0]), shared=dirs.every(x=>x===dirs[0])&&list.length>1?dirs[0]:list[0].path.split("/").pop().replace(/\.[^.]+$/, "");
    // (onto a layer: placed as what it is showing there is, so new art drops in where the old was)
    const there=onto&&edKeyAt(onto, start), like=(there&&there.symbol&&JSON.parse(JSON.stringify(there.symbol)))||edBoxLike({ type:"IMAGE", kind:null, keyframes:[] })||{ alpha:1, pivotX:0, pivotY:0, pluginMetadata:{}, rotation:0, scaleX:1, scaleY:1, type:"IMAGE" };
    const keys=[]; if(start>0) keys.push({ id:edUid(), start:0, length:start, symbol:null, name:null, code:null, tweened:false });
    const one=there&&there.symbol?there.start+there.length-start:1, len=p=>each==="gif"?(p.frames||1):each==="one"?one:each;
    const syms=list.map(p=>{ const y=JSON.parse(JSON.stringify(like)); y.$id=edUid(); y.imageAsset=p.guid; y.x=0; y.y=0; keys.push({ id:edUid(), start:0, length:len(p), symbol:y, name:null, code:null, tweened:false }); return y; });
    let left=list.length;
    list.forEach((p, i)=>{ const im=new Image(); im.onload=im.onerror=()=>{
        if(im.naturalWidth){ (TRAIL.raw=TRAIL.raw||{})[p.guid]=im; TRAIL.imgs[p.guid]=im; (d.images=d.images||{})[p.guid]=p.url; (d.imageEntity=d.imageEntity||{})[p.guid]=move.entity; palTint(p.guid);
          const y=syms[i], sx=Math.abs(y.scaleX==null?1:y.scaleX), sy=Math.abs(y.scaleY==null?1:y.scaleY); if(!(there&&there.symbol)){ y.x=Math.round(-im.naturalWidth*sx/2*100)/100; y.y=Math.round(-im.naturalHeight*sy*100)/100; } }
        if(--left) return;
        if(onto){ edTouch(now); const ks=keys.filter(k=>k.symbol); edLayOver(onto, start, ks); ED.sel={ kind:"layer", id:onto.id }; ED.keys={}; ks.forEach(k=>{ ED.keys[k.id]=1; });
          edShaped(now); trailSeek(start+1); trailVars(); trailLanes(); histMark(); return; }
        edTouch(now); let name=shared, n=2; while(move.layers.some(l=>l.name===name)) name=shared+" "+(n++);
        const l={ id:edUid(), name:name, type:"IMAGE", kind:null, hidden:false, locked:false, keyframes:keys }; move.layers.push(l);
        ED.sel={ kind:"layer", id:l.id }; ED.keys={}; keys.forEach(k=>{ if(k.symbol) ED.keys[k.id]=1; });
        edShaped(now); trailSeek(start+1); trailVars(); trailLanes(); histMark(); };
      im.src=p.url; });
  }
  // the sounds an animation plays: each `AudioClip.play` of content named in quotes in a frame script, on the frame its keyframe starts.
  // one inside a condition plays only when the code says, so it shows but is not moved from here
  // a line that plays a sound, in each language a frame script can be in: Fraymakers' plain api, and an SSF2 package's
  const SND={ hscript:{ word:"AudioClip.play", re:/AudioClip\.play\([^;\n]*?getContent\(\s*["']([^"']+)["']/g, line:id=>"AudioClip.play(self.getResource().getContent(\""+id+"\"));" },
    as3:{ word:"playSound", re:/\bself\.playSound\(\s*["']([^"']+)["']/g, line:id=>"self.playSound(\""+id+"\");" } };
  function sndLang(l){ return SND[(l&&l.language)||"hscript"]||SND.hscript; }
  // the language a new frame script layer is written in: a project kept as an SSF2 package runs its clips' ActionScript
  function edScriptLang(){ return TRAIL.data&&TRAIL.data.native==="ssf2"?"as3":null; }
  function sndClips(move){
    const out=[]; (move.layers||[]).forEach(l=>{ if(l.type!=="FRAME_SCRIPT") return; const S=sndLang(l); l.keyframes.forEach(k=>{ const code=String(k.code||""), plain=sndOf(code, l); let m; const re=new RegExp(S.re.source, "g");
      const seen={}; while((m=re.exec(code.replace(/\/\/[^\n]*/g, "")))){ const id=m[1], n=(seen[id]=(seen[id]||0)+1); out.push({ id:id, layer:l, key:k, start:k.start, fixed:plain.filter(x=>x===id).length<n||l.locked||sndLocked(l.id), hidden:l.hidden||sndMuted(l.id) }); } }); });
    return out;
  }
  function sndInfo(id){ const p=sndPath(id); if(!p) return null; ED.sndInfo=ED.sndInfo||{}; if(ED.sndInfo[p]) return ED.sndInfo[p]; ED.snd=ED.snd||{};
    if(ED.snd[p]!=="asked"){ ED.snd[p]="asked"; ipcSend("@@trail:file:"+JSON.stringify({ project:TRAIL.data.path, path:p })); } return null; }
  // a line that plays it, in the plain Fraymakers api: the editor works on any project, so it assumes nothing the converter writes
  function sndLine(now, id, l){ return sndLang(l||{ language:edScriptLang() }).line(id); }
  function edKeyAtFrame(l, f){      // the keyframe on this lane that starts on frame f (0-based), cutting the one it falls in (and growing the lane to reach it)
    const end=l.keyframes.reduce((t, k)=>t+k.length, 0); if(f>=end){ l.keyframes[l.keyframes.length-1].length+=f-end+1; }
    let at=0; for(let i=0;i<l.keyframes.length;i++){ const k=l.keyframes[i]; k.start=at; if(f>=at&&f<at+k.length){ if(f===at) return k;
        const made={ id:edUid(), start:f, length:at+k.length-f, symbol:null, name:l.type==="LABEL"?"":null, code:l.type==="FRAME_SCRIPT"?"":null, tweened:l.type==="FRAME_SCRIPT"||l.type==="LABEL"?null:false };
        k.length=f-at; l.keyframes.splice(i+1, 0, made); return made; } at+=k.length; }
    return l.keyframes[l.keyframes.length-1];
  }
  // the keyframe's script is now this: an edit of its code, and shown where the script is open
  function edSoundCode(now, l, k, code){ const key="frame:"+now.name+"|"+l.id+"|"+k.id; codeKeep(key, code); if(TRAIL.boxKey===key) trailCodeFill(); }
  // (and in every other window, whose box may have that script open)
  function edSoundTold(){ if(peerAny()){ peerTell(); peerCall("all", "trailCodeDrop"); } }
  function edSoundAdd(id, f, quiet, layer){
    trailCodeFlush(); const now=trailNow(); if(!now||!now.move||!id) return; edTouch(now); let l=(layer&&now.move.layers.find(x=>x.id===layer&&x.type==="FRAME_SCRIPT"&&!x.locked))||now.move.layers.find(x=>x.type==="FRAME_SCRIPT"&&!x.locked);
    if(!l){ l={ id:edUid(), name:"Scripts", type:"FRAME_SCRIPT", kind:null, hidden:false, locked:false, language:edScriptLang(), keyframes:[{ id:edUid(), start:0, length:Math.max(1, now.move.total||1), symbol:null, name:null, code:"", tweened:null }] }; now.move.layers.push(l); }
    const k=edKeyAtFrame(l, Math.max(0, f)), code=String(k.code||""); edSoundCode(now, l, k, (code&&!/\n$/.test(code)?code+"\n":code)+sndLine(now, id, l)+"\n");
    edShaped(now); edSoundTold(); sndInfo(id); if(!quiet){ trailLanes(); histMark(); }
  }
  function edSoundRemove(layerId, kfId, id, quiet){
    trailCodeFlush(); const now=trailNow(), l=now&&now.move&&edLayerOf(now, layerId), k=l&&l.keyframes.find(q=>q.id===kfId); if(!k) return false; edTouch(now);
    const lines=String(k.code||"").split("\n"), i=lines.findIndex(t=>t.indexOf(sndLang(l).word)>=0&&(t.indexOf("\""+id+"\"")>=0||t.indexOf("'"+id+"'")>=0)); if(i<0) return false; lines.splice(i, 1);
    const code=lines.join("\n"), j=l.keyframes.indexOf(k); if(!code.trim()&&j>0){ l.keyframes[j-1].length+=k.length; l.keyframes.splice(j, 1); } else edSoundCode(now, l, k, code);
    edShaped(now); edSoundTold(); if(!quiet){ trailLanes(); histMark(); } return true;
  }
  function edSoundMove(c, f){ if(c.fixed||f===c.start) return; if(edSoundRemove(c.layer.id, c.key.id, c.id, true)) edSoundAdd(c.id, f, true, c.layer.id); trailLanes(); histMark(); }
  // a script layer's sounds: a row under it, muted and locked on this page only (the file has no such row: its sounds are its code's)
  function sndMuted(id){ return !!(ED.sndMute&&ED.sndMute[id]); }
  function sndLocked(id){ return !!(ED.sndLock&&ED.sndLock[id]); }
  function sndToggle(which, id){ const m=which==="mute"?(ED.sndMute=ED.sndMute||{}):(ED.sndLock=ED.sndLock||{}); if(m[id]) delete m[id]; else m[id]=true; trailLanes(); }
  function sndRowHtml(l, at, esc, ic){
    const sel=ED.sndSel, mine=(ED.clips||[]).map((c, i)=>[c, i]).filter(q=>q[0].layer===l); if(!mine.length) return "";
    const muted=sndMuted(l.id), locked=sndLocked(l.id);
    const blocks=mine.map(([c, i])=>{ const inf=sndInfo(c.id), len=inf?Math.max(1, Math.ceil(inf.seconds*TRAIL.fps)):4;
      return "<div class='tv-key snd-clip"+(c.fixed?" fixed":"")+(c.hidden?" off":"")+(sel&&sel.key===c.key.id&&sel.id===c.id?" sel":"")+"' data-clip='"+i+"' style='left:"+at(c.start)+";width:"+at(len)+";' title='"+esc(c.id)+(c.fixed?" (played by its code)":"")+"'><canvas></canvas><span>"+trailEsc(c.id)+"</span></div>"; }).join("");
    return "<div class='tv-lane child snd-lane' data-snd-of='"+esc(l.id)+"'><div class='hd'>"
      +ic(muted?"soundoff":"sound", "sndToggle('mute',"+jsArg(l.id)+")", muted?"Hear these sounds":"Mute these sounds", muted?"set":"dim")
      +ic("lock", "sndToggle('lock',"+jsArg(l.id)+")", locked?"Unlock these sounds":"Lock these sounds", locked?"set":"dim")
      +"<span class='dot' style='background:var(--accent);border-radius:50%;'></span><span class='nm' title='Sounds this script layer plays'>Sounds</span></div><div class='tv-track'>"+blocks+"</div></div>";
  }
  function sndLaneDraw(){ document.querySelectorAll("#trail-lanes .snd-clip").forEach(el=>{ const c=(ED.clips||[])[+el.dataset.clip], inf=c&&ED.sndInfo&&ED.sndInfo[sndPath(c.id)], cv=el.querySelector("canvas"); if(!inf||!cv) return;
    const W=Math.max(2, Math.min(2048, el.clientWidth)), H=el.clientHeight||14, dpr=window.devicePixelRatio||1; cv.width=W*dpr; cv.height=H*dpr; cv.style.width=W+"px"; cv.style.height=H+"px";
    const x=cv.getContext("2d"), p=inf.peaks, n=p.length/2; x.scale(dpr, dpr); x.fillStyle=tcA(.55);
    for(let i=0;i<W;i++){ const i0=Math.floor(i/W*n), i1=Math.max(i0+1, Math.floor((i+1)/W*n)); let lo=0, hi=0; for(let j=i0;j<i1&&j<n;j++){ lo=Math.min(lo, p[j*2]); hi=Math.max(hi, p[j*2+1]); } x.fillRect(i, H/2-hi*(H/2-1), 1, Math.max(.5, (hi-lo)*(H/2-1))); } }); }
  function sndClipDown(e, clipEl, box, N){       // a clip: pressed it is picked and the playhead goes to it; dragged it moves to another frame
    const c=(ED.clips||[])[+clipEl.dataset.clip]; if(!c) return; ED.sndSel={ key:c.key.id, layer:c.layer.id, id:c.id }; ED.keys={}; trailSeek(c.start+1);
    document.querySelectorAll("#trail-lanes .snd-clip").forEach(x=>x.classList.toggle("sel", x===clipEl)); if(c.fixed) return;
    const track=clipEl.parentNode, r=track.getBoundingClientRect(), cw=r.width/N, x0=e.clientX, from=c.start; let to=from;
    try{ box.setPointerCapture(e.pointerId); }catch(x){}
    box.onpointermove=ev=>{ to=Math.max(0, from+Math.round((ev.clientX-x0)/cw)); clipEl.style.left="calc(var(--cw) * "+to+")"; };
    box.onpointerup=box.onpointercancel=()=>{ box.onpointermove=box.onpointerup=box.onpointercancel=null; if(to!==from) edSoundMove(c, to); };
  }
  // dragging from the library: a picture, a folder of pictures (a GIF's frames), or a sound
  function libDragPaths(node){
    const d=TRAIL.data; if(!d||!node) return null; const path=node.dataset.path, kind=node.dataset.kind;
    if(kind==="picture") return { kind:"picture", paths:[path] };
    if(kind==="sound"){ const f=(d.files||[]).find(x=>x.path===path); return f&&f.id?{ kind:"sound", id:f.id }:null; }
    if(node.dataset.clip) return { kind:"clip", name:node.dataset.clip, path:path };
    if(node.classList.contains("tv-folder")){ const list=(d.files||[]).filter(f=>f.kind==="picture"&&f.path.indexOf(path+"/")===0&&f.path.indexOf("/", path.length+1)<0).map(f=>f.path).sort((a, b)=>a.localeCompare(b, undefined, { numeric:true }));
      return list.length?{ kind:"picture", paths:list }:null; }
    return null;
  }
  // where on the timeline a point falls (the frame, 0-based), or null when it is not over it
  function laneFrameAt(x, y){
    const box=$("trail-lanes"); if(!box) return null; const r=box.getBoundingClientRect(); if(x<r.left||x>r.right||y<r.top||y>r.bottom) return null;
    const track=box.querySelector(".tv-lane .tv-track"); if(!track) return 0; const t=track.getBoundingClientRect(), N=Math.max(1, TRAIL.lanesN||1);
    return Math.max(0, Math.floor((x-t.left)/(t.width/N)));
  }
  function dropOn(x, y){            // what a drop at this point lands on: the timeline at a frame, the stage (at the playhead), the library, or nothing
    const f=laneFrameAt(x, y); if(f!=null) return { where:"timeline", frame:f };
    const el=document.elementFromPoint(x, y); if(!el) return null;
    if(el.closest("#trail-stage, .tv-stage")) return { where:"timeline", frame:Math.max(0, TRAIL.frame-1), stage:true };
    const lib=el.closest("#trail-tree, .tv-lib"); if(lib){ const n=el.closest(".tv-folder, .tv-file"), p=n?(n.classList.contains("tv-file")?n.dataset.path.split("/").slice(0, -1).join("/"):n.dataset.path):"library"; return { where:"library", into:n&&!n.classList.contains("tv-sec")?p:"library" }; }
    return null;
  }
  function dropMark(at){            // the line on the timeline where a drop would go
    let m=$("drop-head"); const box=$("trail-lanes"); if(!at||at.where!=="timeline"||!box){ if(m) m.remove(); return; }
    if(!m){ m=document.createElement("div"); m.id="drop-head"; m.className="tv-head drop-head"; box.appendChild(m); } m.style.setProperty("--at", at.frame);
  }
  // (onto a layer that takes it: on that layer from that frame, in place of what is there; elsewhere on the timeline or the
  // stage, a picture gets a layer of its own; a sound elsewhere on the timeline goes in the first script layer)
  function libDrop(data, at, pt, layer){
    if(!at||at.where!=="timeline"||!data) return; const now=trailNow(); if(!now||!now.move||TRAIL.view) return;
    if(data.kind==="sound") edSoundAdd(data.id, at.frame, false, layer); else if(data.kind==="picture") edPlaceAsk(data.paths, at.frame, pt, layer);
    else if(data.kind==="clip"){ TRAIL.clipThen={ path:data.path, frame:at.frame, pt:pt, layer:layer }; libOp({ op:"clip", name:data.name }); }      // (placed once it is in)
  }
  // a file of the library dragged rides in a drop of glass: over the timeline the frame it would go on opens as a pool on
  // the lane under it, over the stage it goes on at the playhead where it is let go; anywhere else it flows back
  document.addEventListener("pointerdown", e=>{ const n=e.button===0&&e.target.closest&&e.target.closest("#trail-tree .tv-file, #trail-tree .tv-folder:not(.tv-sec)"), data=n&&libDragPaths(n); if(!data) return;
    lqPress(e, ev=>lqLift(n, ev, { r:6, stale:()=>[],
      aim:(x, y)=>{ const into=data.kind==="sound"?hxDropLine(x, y):null; if(into){ dropMark(null); return { rect:()=>into.rect, k:30, hx:into.line }; }
        const at=dropOn(x, y), lane=at&&at.where==="timeline"?laneAt(y):null, layer=lane&&libTakes(data, lane);
        // (a sound plays from a script: it goes in on a script layer or its sounds row, or into the script being edited)
        if(!at||at.where!=="timeline"||(lane&&!layer)||(data.kind==="sound"&&at.stage)){ dropMark(null); return null; } dropMark(at); const c=lane?laneCell(x, y, at.frame):null;
        return { rect:()=>c||{ left:x-22, top:y-12, width:44, height:24 }, k:c?30:0, at:at, pt:{ x:x, y:y }, layer:layer===true?null:layer }; },
      drop:t=>{ dropMark(null); if(t.hx!=null) hxSoundPut(data.id, t.hx); else libDrop(data, t.at, t.pt, t.layer); }, back:()=>dropMark(null) })); });
  // the line of the open script a drop at this point goes before, and where that is on the screen: only for a script a
  // line of code can go in (a frame script or a script file, not a trail's entry or one in another language)
  function hxDropLine(x, y){
    const ed=$("hx-ed"), ta=hxEls().ta, key=TRAIL.data?trailCodeKeyOf():""; if(!TRAIL.codeOn||!peerOwns("script")||!ed||!ta||ed.style.display==="none"||!HX.on) return null;
    if(!(key.indexOf("frame:")===0||key.indexOf("file:")===0)) return null; const r=ta.getBoundingClientRect(); if(x<r.left||x>r.right||y<r.top||y>r.bottom) return null;
    const lines=(HX.starts||[0]).length, n=Math.max(0, Math.min(lines, Math.round((y-r.top-10+ta.scrollTop)/HX.LH))), top=r.top+10+n*HX.LH-ta.scrollTop;
    return { line:n, rect:{ left:r.left+8, top:Math.max(r.top, Math.min(r.bottom-4, top-2)), width:Math.max(20, r.width-16), height:4 } };
  }
  function hxSoundPut(id, n){
    const ta=hxEls().ta; if(!ta) return; const src=ta.value, starts=HX.starts||[0], at=n<starts.length?starts[n]:src.length;
    const near=src.slice(starts[Math.min(n, starts.length-1)]||0).match(/^[ \t]*/)[0], before=at>0&&src[at-1]!=="\n"?"\n":"";
    hxPut(ta, at, at, before+near+sndLine(trailNow(), id, { language:HX.lang })+(at<src.length?"\n":"")); sndInfo(id);
  }
  // the lane of the timeline at a height, if any
  function laneAt(y){ const box=$("trail-lanes"); return box?Array.from(box.querySelectorAll(".tv-lane")).find(l=>{ const b=l.getBoundingClientRect(); return y>=b.top&&y<=b.bottom; })||null:null; }
  // does this lane take this thing from the library: a picture (or a clip's pictures) an image layer, a sound a script
  // layer or the sounds row under one (it plays from its frame's code). the layer's id when it does
  function libTakes(data, lane){
    const now=trailNow(); if(lane.dataset.sndOf){ const s=data.kind==="sound"&&now&&now.move&&edLayer(now.move, lane.dataset.sndOf); return s&&!s.locked&&!sndLocked(s.id)?s.id:null; } const l=lane.dataset.layer&&now&&now.move&&edLayer(now.move, lane.dataset.layer); if(!l||l.locked) return null;
    if(data.kind==="sound") return l.type==="FRAME_SCRIPT"?l.id:null; return l.type==="IMAGE"?l.id:null;
  }
  // the cell of the lane under a point, at a frame (where a thing dropped there would go)
  function laneCell(x, y, f){ const box=$("trail-lanes"); if(!box) return null; const lane=Array.from(box.querySelectorAll(".tv-lane")).find(l=>{ const b=l.getBoundingClientRect(); return y>=b.top&&y<=b.bottom; }), tr=lane&&lane.querySelector(".tv-track"); if(!tr) return null;
    const t=tr.getBoundingClientRect(), l=lane.getBoundingClientRect(), N=Math.max(1, TRAIL.lanesN||1), cw=t.width/N; return { left:t.left+f*cw, top:l.top+2, width:Math.max(cw, 8), height:Math.max(8, l.height-4) }; }
  // files from the desktop: into the library (the folder they fell on, else each to its kind's), and when they fell on the
  // timeline or the stage, onto it too once the library has them
  function dropPoint(x, y){ const k=APP_MAC?1:1/(window.devicePixelRatio||1); return { x:x*k, y:y*k }; }
  const convOn=()=>$("screen-convert").classList.contains("active");
  window.onFilesOver=function(x, y){ const cd=$("c-drop"); if(cd) cd.classList.toggle("over", x!=null&&convOn()); if(x==null){ dropMark(null); return; } const p=dropPoint(x, y); dropMark(TRAIL.data?dropOn(p.x, p.y):null); };
  window.onFilesDropped=function(paths, x, y){
    if(convOn()){ const cd=$("c-drop"); cd.classList.remove("over"); if(paths&&paths.length){ $("c-input").value=paths[0]; convDropShow(); } return; }
    if(paths&&paths.length===1&&/\.(ssf|swf|fraytools)$/i.test(paths[0])){ dropMark(null); ipcSend("@@app:open:"+paths[0]); return; }
    if($("screen-console").classList.contains("active")){ if(paths&&paths.length) batchRun(paths[0]); return; }
    dropMark(null); const d=TRAIL.data; if(!d||!paths||!paths.length||!$("screen-trail").classList.contains("active")) return; const p=dropPoint(x, y), at=dropOn(p.x, p.y)||{ where:"library", into:"library" };
    if(at.where==="timeline"&&trailNow()&&trailNow().move&&!TRAIL.view) ED.dropWant={ paths:paths, frame:at.frame, pt:p, stage:!!at.stage, before:new Set((d.files||[]).map(f=>f.path)) };
    libOp({ op:"import", into:at.where==="library"?at.into:"library", files:paths });
  };
  function dropWantNow(){           // after a drop on the timeline was brought in: the files it made go on at the frame it fell on
    const w=ED.dropWant, d=TRAIL.data; if(!w||!d) return; ED.dropWant=null; const fresh=(d.files||[]).filter(f=>!w.before.has(f.path)); if(!fresh.length) return;
    const pics=[], snds=[];
    w.paths.forEach(src=>{ const name=src.split(/[\\/]/).pop(), stem=name.replace(/\.[^.]+$/, ""), ext=(name.split(".").pop()||"").toLowerCase();
      if(/^(gif|ase|aseprite)$/.test(ext)) fresh.filter(f=>f.kind==="picture"&&f.path.split("/").slice(-2, -1)[0]===stem.replace(/[^\p{L}\p{N}_-]/gu, "")).map(f=>f.path).sort((a, b)=>a.localeCompare(b, undefined, { numeric:true })).forEach(q=>pics.push(q));
      else { const f=fresh.find(q=>q.path.split("/").pop().replace(/\.[^.]+$/, "")===stem&&(q.kind==="picture"||q.kind==="sound")); if(f&&f.kind==="picture") pics.push(f.path); if(f&&f.kind==="sound"&&f.id) snds.push(f.id); } });
    if(!w.stage) snds.forEach((id, i)=>edSoundAdd(id, w.frame, i<snds.length-1)); if(pics.length) edPlaceAsk(pics, w.frame, w.pt);
  }
  // the animations of the entity that is open in the library (the fighter's own, to begin with)
  function trailLibrary(){
    const d=TRAIL.data, box=$("trail-lib"); if(!d||!box) return; const want=($("trail-anim-find").value||"").trim().toLowerCase(), now=trailNow(), count={};
    const stem=TRAIL.entityOpen||TRAIL.home, home=stem===TRAIL.home, entity=(d.entities||[]).find(e=>e.file===stem), key=n=>home?n:stem+"::"+n;
    $("trail-lib-of").textContent=stem&&!home?stem:"";
    if(home) (d.entries||[]).forEach((e, i)=>{ if(!entryGone(i)) count[e.move]=(count[e.move]||0)+1; });
    const names=((entity&&entity.animations)||[]).slice(); Object.keys(count).forEach(n=>{ if(names.indexOf(n)<0) names.unshift(n); });
    const held=animHeld(), cut=held&&held.cut&&held.entity===stem?held:null;
    const seq=(TRAIL.seq||[]).length>1?TRAIL.seq:[], show=names.filter(n=>!want||n.toLowerCase().indexOf(want)>=0), item=n=>
      "<button class='tv-item"+(now&&now.name===key(n)?" on":"")+(seq.indexOf(key(n))>=0?" in-seq":"")+(cut&&cut.names.indexOf(n)>=0?" cut":"")+"' data-name=\""+trailEsc(n).replace(/"/g,"&quot;")+"\" onclick='edListPick(event, this.dataset.name)'><span class='nm'>"+trailEsc(n)+"</span>"+(seq.indexOf(key(n))>=0?"<span class='seq-n'>"+(seq.indexOf(key(n))+1)+"</span>":"")+"</button>";
    // the ones with trails first, then all of them in the entity's own order
    const was=box.scrollTop;
    box.innerHTML=show.map(item).join("")
      ||"<div class='tv-sub' style='margin:6px 8px;'>"+(names.length?"no animation by that name":"this entity has no animations")+"</div>";
    box.scrollTop=was; if(TRAIL.libRose!==(TRAIL.data&&TRAIL.data.path)+"|"+stem){ TRAIL.libRose=(TRAIL.data&&TRAIL.data.path)+"|"+stem; stagger(box, ".tv-item"); }
    // what is open stays in sight, but the list is not moved under a hand that is scrolling it
    const on=box.querySelector(".tv-item.on"); if(on&&TRAIL.libShown!==(now&&now.name)){ TRAIL.libShown=now&&now.name; const r=on.getBoundingClientRect(), o=box.getBoundingClientRect(); if(r.top<o.top||r.bottom>o.bottom) on.scrollIntoView({ block:"nearest" }); }
  }
  // an animation of an entity: the fighter's own go by their plain names (a trail is listed under one); another
  // entity's by `Entity::animation`. one not read yet is asked for, and opens when it comes
  // the animation of each entity last looked at, kept per project: an entity opens at it (else at its first), at the
  // stage's own zoom with its origin in the middle
  function edAnimsKept(){ try{ return JSON.parse(prefGet("peptide.editor.lastAnim")||"{}")||{}; }catch(x){ return {}; } }
  function edAnimKeep(stem, name){ const d=TRAIL.data; if(!d||!stem||!name) return; const k=d.path+"|"+stem; if(edAnimKeep.was===k+"|"+name) return; edAnimKeep.was=k+"|"+name; const m=edAnimsKept(); m[k]=name; prefSet("peptide.editor.lastAnim", JSON.stringify(m)); }
  function edOpenLast(stem){
    const d=TRAIL.data, e=d&&(d.entities||[]).find(x=>x.file===stem), list=(e&&e.animations)||[]; if(!list.length) return false;
    const last=edAnimsKept()[d.path+"|"+stem]; TRAIL.originWant=true; TRAIL.stageFresh=true; TRAIL.panX=TRAIL.panY=0; zoomSet("stage", 100); overEnter(stem, list.indexOf(last)>=0?last:list[0]); return true;
  }
  // a click in the animations list opens that one to edit; with cmd or shift held it joins the ones open together (or
  // leaves them)
  function edListPick(e, name){
    const stem=TRAIL.entityOpen||TRAIL.home;
    // (shift: every animation from the one last clicked, or the open one, to this one)
    if(e&&e.shiftKey){
      const o=overOf(stem), names=o?o.names:[], now=trailNow(), open=now&&now.name&&now.move?seqName(now.name):name;
      const from=names.indexOf(names.indexOf(TRAIL.seqFrom)>=0?TRAIL.seqFrom:open), to=names.indexOf(name); if(from<0||to<0) return;
      const run=names.slice(Math.min(from, to), Math.max(from, to)+1).map(n=>stem===TRAIL.home?n:stem+"::"+n);
      TRAIL.over=null; TRAIL.seq=run.length>1?run:[]; seqRead(); edOpenAnim(stem, name); trailLibrary(); trailLanes(); trailHead(); return;
    }
    TRAIL.seqFrom=name;
    if(e&&(e.metaKey||e.ctrlKey)){ TRAIL.over=null; seqToggle(stem, name); return; }
    // (the one already open alone stays as it is, at its frame)
    const now=trailNow(); if(!TRAIL.over&&!TRAIL.view&&!(TRAIL.seq||[]).length&&now&&now.move&&now.name===overKey(stem, name)) return;
    overOpen(name);
  }
  function edOpenAnim(stem, name){
    TRAIL.over=null;
    if(dkCompactMode()){ PH.view="edit"; if(DKC.detent==="full") DKC.detent="half"; requestAnimationFrame(()=>dkLay()); }      // (a phone: the animation picked from the list opens, the timeline down to half)
    fileClose();
    const d=TRAIL.data; if(!d) return; const home=stem===TRAIL.home, key=home?name:stem+"::"+name;
    if(!TRAIL.playing&&(trailNow()||{}).name!==key){ ED.keys={}; ED.part=null; ED.lays=null; }      // (what was picked is in the one left)
    if(home){ const i=(d.entries||[]).findIndex((e, j)=>e.move===name&&!entryGone(j)); if(i>=0){ trailPick(i); return; } }
    TRAIL.anim=key; TRAIL.frame=1; ED.sel=null;
    if(d.moves[key]){ trailDraw(); return; }
    if(animAsk(d, stem, name)) trailStatus("reading "+name+"…");
  }
  // that animation alone read, with only the pictures not held here already (false: it is being read now)
  function animAsk(d, stem, name){ const ask=d.path+"|"+stem+"::"+name; if(TRAIL.animAsked===ask) return false; TRAIL.animAsked=ask; ipcSend("@@trail:anim:"+JSON.stringify({ project:d.path, key:stem+"::"+name, have:picHave() })); return true; }
  // the next animation of the sequence not read yet, asked for (one is read at a time)
  function seqRead(){ const d=TRAIL.data; if(!d||TRAIL.animAsked) return; const k=(TRAIL.seq||[]).find(k=>!d.moves[k]); if(!k) return; const q=k.split("::"); animAsk(d, q.length>1?q[0]:TRAIL.home, q.length>1?q.slice(1).join("::"):k); }
  window.onTrailAnim=function(r){
    const d=TRAIL.data; if(!d||!r||!r.move) return; TRAIL.animAsked=null; const p=r.key.split("::"), stem=p[0], name=p.slice(1).join("::");
    if(TRAIL.also.indexOf(r.key)<0) TRAIL.also.push(r.key);
    d.moves[r.key]=r.move; if(stem===TRAIL.home&&!d.moves[name]) d.moves[name]=r.move;
    if(window.__peerQuiet) setTimeout(seqRead, 0); else seqRead();
    d.imageEntity=d.imageEntity||{}; Object.keys(r.imageEntity||{}).forEach(g=>{ if(!d.imageEntity[g]) d.imageEntity[g]=r.imageEntity[g]; });
    d.imageStamps=Object.assign(d.imageStamps||{}, r.imageStamps||{}); picTake(r); d.images=d.images||{};
    const ids=Object.keys(r.images||{}); let left=ids.length;
    const done=()=>{ edReapply({ moves:Object.assign({ [r.key]:r.move }, d.moves[name]===r.move?{ [name]:r.move }:{}) }); trailStatus(""); trailFillPickers(); trailDraw(); trailKitDone(); setTimeout(edFlipMore, 0); };      // (once what another window sent is done with: until then this one asks for nothing)
    if(!left){ done(); return; }
    ids.forEach(id=>{ d.images[id]=r.images[id]; picLoad(id, r.images[id], (r.imageStamps||{})[id], ()=>{ if(--left===0) done(); }); });
  };
  window.onTrailAnimError=function(key, msg){ TRAIL.animAsked=null; ED.flips=(ED.flips||[]).filter(w=>!w.names.some(n=>w.stem+"::"+n===key)); trailFail(msg); setTimeout(edFlipMore, 0); };
  // ── PICTURES HELD. a picture the host sent is kept here by its guid with the stamp it came with (when it last changed,
  // its size); a read of the project names the stamps it would send and leaves out the pictures held as they are
  const PIC={};
  function picHave(){ const out={}; Object.keys(PIC).forEach(g=>{ if(PIC[g].stamp) out[g]=PIC[g].stamp; }); return out; }
  // (what a read left out because it is held here goes back in, so everything after reads it as before)
  function picTake(data){ const st=data.imageStamps||{}; data.images=data.images||{};
    Object.keys(st).forEach(g=>{ if(!data.images[g]&&PIC[g]&&PIC[g].stamp===st[g]) data.images[g]=PIC[g].src; }); }
  // the picture for `src`, the one held if it is the same, else read; `then` once it can be drawn
  function picLoad(id, src, stamp, then){
    const c=PIC[id];
    if(c&&c.src===src&&c.im.complete){ (TRAIL.raw=TRAIL.raw||{})[id]=c.im; TRAIL.imgs[id]=c.im; if(stamp) c.stamp=stamp; palTint(id); then(); return; }
    const im=new Image(); im.onload=im.onerror=()=>{ palTint(id); then(); }; im.src=src; (TRAIL.raw=TRAIL.raw||{})[id]=im; TRAIL.imgs[id]=im; PIC[id]={ src:src, im:im, stamp:stamp||null };
  }
  // ── trails added here: an entry on the end of the list that is only on this page until it is saved. it is an
  // unsaved edit like any other, so it draws, takes settings and shows in the code panel like a listed one
  function trailPutAdded(text){
    const d=TRAIL.data, own=trailFields(text), get=k=>{ const p=own.find(x=>x[0]===k); return p?p[1].replace(/["']/g,""):null; }, i=d.entries.length;
    d.entries.push({ index:i, text:"", move:get("move")||"", mode:get("mode"), modeText:(d.modeTexts||{})[get("mode")]||null, front:null, back:null, frames:null, settings:[], notes:[], added:true });
    TRAIL.edits["entry:"+i]=text; return i;
  }
  // the edits to the trail list, over the list as it is read again: each goes to the entry with the text it was made over
  // (`saved`: the edits the file has now), and one whose entry is not there is a trail added here
  function entriesOver(was, saved, edits, entries){
    const out={}, add=[];
    was.forEach((e, i)=>{ const k="entry:"+i, own=e.added?"":e.text, base=(saved[k]!==undefined?saved[k]:own).trim(), now=edits[k]!==undefined?edits[k]:own; if(now.trim()===base) return;
      let at=base?entries.findIndex(x=>x.text===base):-1; if(at<0&&base) at=entries.findIndex(x=>x.move===e.move);
      if(at>=0&&out["entry:"+at]===undefined) out["entry:"+at]=now; else if(now.trim()) add.push(now); });
    return { edits:out, add:add };
  }
  // ── WHAT EACH FILE WAS READ AS. the text the page holds of a file, and an edit that is the whole of one (a script, an
  // animation's layers), go with the stamp the file had as it was read. a save says those stamps, and the app refuses to
  // write over a file that has another by then
  function editPath(k){ const d=TRAIL.data; return k.indexOf("file:")===0?k.slice(5):k.indexOf("entry:")===0||k==="looks"||k==="defaults"?d.script:((d.run||{}).paths||{})[k.slice(4)]; }
  function editsHeld(){ const out={}; Object.keys(TRAIL.edits).forEach(k=>{ out[editPath(k)]=1; }); Object.keys(ED.shapes).forEach(k=>{ out[edEntPath(k.split("|")[0])]=1; }); return out; }
  function docsOwn(d){ return { [d.projectFile]:d.projectText, [PROJ_MANIFEST]:d.manifestText, "peptide.json":d.peptideText!=null?d.peptideText:"{}" }; }      // (the texts that come with the project)
  // every file with no edit of its own is as the project was last read: one held here that has changed is asked for again
  function docsFresh(){
    const d=TRAIL.data, now=d.stamps||{}, own=docsOwn(d), held=editsHeld();
    Object.keys(Object.assign({}, TRAIL.docs, own, now)).forEach(p=>{ if(held[p]) return;
      if(own[p]!=null) TRAIL.docs[p]=own[p]; else if(TRAIL.docs[p]!==undefined&&TRAIL.stamps[p]!==now[p]){
        if(now[p]!==undefined){ ED.statAsked[p]=true; if(!PEER.pane) ipcSend("@@trail:file:"+JSON.stringify({ project:d.path, path:p })); return; }
        delete TRAIL.docs[p]; delete ED.statAsked[p]; }
      TRAIL.stamps[p]=now[p]; });
  }
  function trailAdd(front){
    const d=TRAIL.data, now=trailNow(); if(!d||!now||!now.name||!now.move) return; const mode=trkDefaults().some(q=>q.key==="mode")?null:(d.modes||[])[0];      // (the first mode; the list on the right changes it)
    // (every trail names the box it draws from: the kind it was asked for on, else one nothing else on the fighter uses)
    if(!(typeof front==="string"&&front)) front=CUSTOM_KINDS.map(trailBoxKey).find(trailBoxFree(now));
    if(!front){ trailStatus("This fighter already uses every custom box, so there isn't one left for a trail."); return; }
    const from=", frontBox: CollisionBoxType."+front;
    const i=trailPutAdded("{ move: "+JSON.stringify(now.name)+(mode?", mode: "+JSON.stringify(mode):"")+from+" }");
    TRAIL.anim=null; TRAIL.entry=i; TRAIL.frame=1; TRAIL.sims={}; trailFillPickers(); trailCodeFill(); trailDraw();
    trailStatus("");
  }
  // ── TRAIL LAYERS. a trail goes on an animation as a layer of its own: its entry in the project's trail list, shown as a
  // folder holding the custom box layers it draws from. custom boxes are for anything (a converted fighter keeps its item
  // boxes on them), so a new trail takes a kind nothing else on the entity uses, and only the kinds it reads go in it
  const CUSTOM_KINDS=["CUSTOM_BOX_A","CUSTOM_BOX_B","CUSTOM_BOX_C"];
  // (a package is given the trail as it is published: its project keeps only the list)
  function trailReady(){ const d=TRAIL.data; return !!d&&!!d.script&&(!!d.controller||edCan("trailInPackage")); }
  function trailKitWhyNot(){ const d=TRAIL.data; if(!d) return "no project"; if(!trailReady()){ if(!edCan("trailKit")&&!edCan("trailInPackage")) return "trails are not made in this kind of project"; if(d.controller) return "no script in this project has a trail list"; }
    const now=trailNow(); if(now&&now.name&&now.move&&now.move.entity!==TRAIL.home) return "trails go on the fighter's own animations"; return ""; }
  function entryGone(i){ return TRAIL.edits["entry:"+i]===""; }        // (a listed trail taken out: Save takes it out of the list)
  function trailBoxName(k){ const i=CUSTOM_KINDS.map(trailBoxKey).indexOf(k); return i<0?k:"Custom Box "+"ABC"[i]; }
  // the custom box kinds something other than a trail uses on an entity, each with how many animations use it so: a kind
  // a layer has on an animation where no trail reads it. an animation open here is taken as it is now, unsaved layers and all
  function trailBoxesTaken(entity){
    const d=TRAIL.data, ent=(d.entities||[]).find(e=>e.file===entity), use=Object.assign({}, (ent&&ent.customBoxes)||{}), taken={};
    Object.keys(d.moves||{}).forEach(key=>{ const m=d.moves[key]; if(m&&m.entity===entity){ const name=key.split("::").pop(); if(!use[name]) use[name]=[]; } });
    Object.keys(use).forEach(name=>{
      const key=entity===TRAIL.home?name:entity+"::"+name, move=d.moves[key], reads={};
      const kinds=move?(move.layers||[]).filter(l=>(l.type==="COLLISION_BOX"||l.type==="POINT")&&l.kind&&l.kind.indexOf("CUSTOM")===0).map(l=>l.kind):use[name];
      if(entity===TRAIL.home) trailsOn(name).forEach(t=>{ if(t.live.front) reads[t.live.front]=1; if(t.live.back) reads[t.live.back]=1; });
      kinds.map(trailBoxKey).filter((k, i, a)=>a.indexOf(k)===i).forEach(k=>{ if(!reads[k]) taken[k]=(taken[k]||0)+1; }); });
    return taken;
  }
  // a kind free for a trail on the open animation: nothing else on the entity uses it and no other trail here reads it
  function trailBoxFree(now, but){ const taken=trailBoxesTaken(now.move.entity), mine={}; edTrails(now).forEach(t=>{ if(t.i===but) return; if(t.live.front) mine[t.live.front]=1; if(t.live.back) mine[t.live.back]=1; });
    return k=>!!k&&!taken[k]&&!mine[k]; }
  function trailBoxLayer(kind){ const now=trailNow(), l0=now.move.layers.length; edLayerAdd("COLLISION_BOX", CUSTOM_KINDS[CUSTOM_KINDS.map(trailBoxKey).indexOf(kind)]); const l=now.move.layers[l0]; return l||null; }
  function trailLayerAdd(){
    const why=trailKitWhyNot(), d=TRAIL.data, now=trailNow(); if(why){ trailStatus(why); return; } if(!now||!now.move) return;
    // (the first trail of a project: its kit goes into the library first, and the layer is made once the project is read again)
    if(!trailReady()){ if(TRAIL.kitWait) return; TRAIL.kitWait=now.name; trailStatus("adding the trail kit…"); ipcSend("@@trail:kit:"+d.path); return; }
    // (it names the box it draws from, a kind nothing else on the fighter uses; a box behind is added on the trail when wanted)
    const free=trailBoxFree(now), mode=trkDefaults().some(q=>q.key==="mode")?null:(d.modes||[])[0], base="{ move: "+JSON.stringify(now.name)+(mode?", mode: "+JSON.stringify(mode):"");
    const front=CUSTOM_KINDS.map(trailBoxKey).find(free); if(!front){ trailStatus("This fighter already uses every custom box, so there isn't one left for a trail."); return; }
    trailBoxLayer(front);
    const i=trailPutAdded(base+", frontBox: CollisionBoxType."+front+" }"); ED.open[i]=true;
    TRAIL.anim=null; TRAIL.entry=i; ED.sel={ kind:"trail", entry:i }; TRAIL.sims={}; trailFillPickers(); trailCodeFill(); trailDraw(); trailLanes(); histMark(); trailStatus("");
  }
  // (the project is read again with its kit: the layer is made when the animation it was asked on is there again)
  function trailKitDone(){ const name=TRAIL.kitDone, now=trailNow(); if(!name||!now||!now.move) return; TRAIL.kitDone=null; if(now.name===name&&trailReady()) trailLayerAdd(); }
  window.onTrailKit=function(){ TRAIL.kitDone=TRAIL.kitWait; TRAIL.kitWait=null; trailKitDone(); };
  function trailBehindFree(i){ const now=trailNow(); if(!now||!now.move||!TRAIL.data.entries[i]) return null; const t=edTrails(now).find(x=>x.i===i); if(!t) return null;
    const has=k=>now.move.layers.some(l=>l.type==="COLLISION_BOX"&&l.kind&&trailBoxKey(l.kind)===k); if(t.live.back&&t.live.back!==t.live.front&&!has(t.live.back)) return t.live.back;
    if(t.live.back&&t.live.back!==t.live.front) return null; const free=trailBoxFree(now, i); return CUSTOM_KINDS.map(trailBoxKey).find(k=>k!==t.live.front&&free(k))||null; }
  function trailBehindAdd(i){ const k=trailBehindFree(i); if(!k) return; const now=trailNow(), t=edTrails(now).find(x=>x.i===i), layer=trailBoxLayer(k);
    if(t.live.back!==k){ if(TRAIL.entry!==i){ TRAIL.anim=null; TRAIL.entry=i; } trailSetVar("backBox", "CollisionBoxType."+k); } ED.open[i]=true; ED.sel={ kind:"trail", entry:i }; trailVars(); trailLanes(); histMark(); }
  // deleting the layer takes the trail out (a new one at once, a listed one from its list on Save) and the boxes in it with it
  function trailLayerRemove(i){
    const d=TRAIL.data, now=trailNow(), e=d&&d.entries[i]; if(!e||!now||!now.move) return; const t=edTrails(now).find(x=>x.i===i), taken=trailBoxesTaken(now.move.entity);
    const others={}; edTrails(now).forEach(x=>{ if(x.i!==i){ others[x.live.front]=1; others[x.live.back]=1; } });
    const mine=t?[t.live.front, t.live.back].filter(k=>k&&!taken[k]&&!others[k]):[]; const kids=now.move.layers.filter(l=>l.type==="COLLISION_BOX"&&l.kind&&mine.indexOf(trailBoxKey(l.kind))>=0);
    if(kids.length){ edTouch(now); now.move.layers=now.move.layers.filter(l=>kids.indexOf(l)<0); edShaped(now); }
    if(e.added){ TRAIL.entry=i; trailRemoveAdded(); } else { TRAIL.edits["entry:"+i]=""; TRAIL.sims={}; ED.sel=null; TRAIL.anim=e.move; trailFillPickers(); trailCodeFill(); trailDraw(); }
    trailLanes(); trailSaveShow(); histMark();
  }
  function trailRemoveAdded(){
    const d=TRAIL.data, e=d&&d.entries[TRAIL.entry]; if(!e||!e.added) return; const name=e.move;
    // (it is the last thing on the list or among the last: the ones after it move up one)
    for(let i=TRAIL.entry;i<d.entries.length-1;i++){ TRAIL.edits["entry:"+i]=TRAIL.edits["entry:"+(i+1)]; } delete TRAIL.edits["entry:"+(d.entries.length-1)];
    d.entries.splice(TRAIL.entry,1); TRAIL.sims={}; TRAIL.entry=0; trailFillPickers(); trailPickAnim(name);
  }
  // the box types a trail draws from, worked out from its text as it is now (so a changed or new entry shows its own)
  function trailBoxesOf(text){
    // (a trail's boxes are its entry's own: the kit reads them nowhere else, so a custom box no entry names is never a trail's)
    const own=trailFields(text), of=k=>{ const p=own.find(x=>x[0]===k); return p&&p[1]?trailBoxKey(p[1]):null; };
    return { front:of("frontBox"), back:of("backBox") };
  }
  // ── Save and Export: every change made here (settings typed, entries and scripts edited, trails added) goes into
  // the project's own files in one go; Export then builds the character's package, as Publish does
  // ── UNDO AND REDO. every change made here is one of two things: text that differs from a file's (a trail's entry, a
  // script), or a field of a layer, keyframe or box set to something else. a step back is both of those as they were
  // one change ago; the files are not touched until Save
  const HIST = { stack:[], at:-1 };
  function histNow(){ return JSON.stringify({ edits:TRAIL.edits||{}, ops:ED.ops||{}, shapes:edShapesNow(), tops:ED.tops||{} }); }
  // (a step is skipped at once when nothing it is made of was touched since the last one: the same edit texts, the same
  // ops and tops, and no animation rebuilt. the history is kept under a total size as well as a count)
  const HIST_BYTES=48<<20;
  function histSig(){ const e=TRAIL.edits||{}, k=Object.keys(e); return [ED.gen||0, k.length, JSON.stringify(ED.ops||{}), JSON.stringify(ED.tops||{})].join("|")+"|"+k.join("\u0001"); }
  function histSame(){ const e=TRAIL.edits||{}, sig=histSig(), was=HIST.sig, texts=HIST.texts||{}; if(sig!==was) return false; return Object.keys(e).every(k=>texts[k]===e[k]); }
  function histSeen(){ HIST.sig=histSig(); HIST.texts=Object.assign({}, TRAIL.edits||{}); }
  function histStart(){ HIST.stack=[histNow()]; HIST.at=0; histShow(); }
  // a save keeps the history. each step is held as edits over what the files hold, so once the files hold the saved
  // edits every step is written again over them: what the save wrote, a step without it puts back as it was. `before`
  // is what the save was sent with (`TRAIL.sent`: its edits, field changes, changed shapes and those shapes as the files had
  // them, and the scripts' text as read). a step this cannot say over the new files (a trail entry or a costume
  // choice) starts the history afresh, as before
  function histRebase(before){
    if(HIST.at<0||!HIST.stack.length) return false;
    if(Object.keys(before.edits).some(k=>k.indexOf("entry:")===0||before.disk[k]===undefined)) return false;
    const steps=[]; try{ HIST.stack.forEach(t=>steps.push(JSON.parse(t))); }catch(x){ return false; }
    if(steps.some(s=>JSON.stringify(s.tops||{})!==JSON.stringify(before.tops))) return false;
    if(steps.some(s=>Object.keys(s.edits||{}).some(k=>k.indexOf("entry:")===0))) return false;
    const out=steps.map(s=>JSON.stringify(stepOver(s, before)));
    out[HIST.at]=histNow(); HIST.stack=out; histShow(); return true;
  }
  // one step (or what is unsaved now) held over the files as they were, said over them as the save left them
  function stepOver(s, before){
      const json=v=>JSON.stringify(v===undefined?null:v);
      const ops=JSON.parse(JSON.stringify(s.ops||{})), shapes=JSON.parse(JSON.stringify(s.shapes||{})), edits=Object.assign({}, s.edits||{}), tops=Object.assign({}, s.tops||{});
      // (a shape the save wrote: a step without it held the file's shape, with that step's own field changes on it)
      Object.keys(before.shapes).forEach(k=>{ if(shapes[k]){ if(shapes[k].layers===before.shapes[k].layers) delete shapes[k]; return; } const name=before.shapes[k].move, was=before.orig[k]; if(was===undefined) return;
        const layers=JSON.parse(was);
        Object.keys(s.ops||{}).forEach(q=>{ const o=s.ops[q]; if(o.move!==name) return; layers.forEach(l=>{ if(o.list==="layers"&&l.id===o.id) l[o.field]=o.value;
          (l.keyframes||[]).forEach(f=>{ if(o.list==="keyframes"&&f.id===o.id) f[o.field]=o.value; if(o.list==="symbols"&&f.symbol&&f.symbol.$id===o.id) f.symbol[o.field]=o.value; }); }); });
        shapes[k]={ move:name, layers:JSON.stringify(layers) }; });
      // (a field the save wrote: the files now hold its saved value; a step that had it otherwise, or not at all, changes it back)
      Object.keys(before.ops).forEach(k=>{ const saved=before.ops[k];
        if(ops[k]){ ops[k].was=saved.value; if(json(ops[k].value)===json(saved.value)) delete ops[k]; }
        else ops[k]=Object.assign({}, saved, { value:saved.was, was:saved.value }); });
      // (a script the save wrote: a step without it held the text as read)
      Object.keys(before.edits).forEach(k=>{ if(k.indexOf("entry:")===0) return; if(edits[k]===undefined){ if(before.disk[k]!==undefined) edits[k]=before.disk[k]; } else if(edits[k]===before.edits[k]) delete edits[k]; });
      Object.keys(before.tops).forEach(k=>{ if(tops[k]===undefined) tops[k]=before.pals[k]; else if(json(tops[k])===json(before.tops[k])) delete tops[k]; });
      return { edits:edits, ops:ops, shapes:shapes, tops:tops };
  }
  // whether a step of the history was made over one of these files: undone, it would put back what they were
  function histOver(paths){
    if(!paths.length) return false; const on=p=>!p||paths.indexOf(p)>=0, ent=k=>on(edEntPath(k.split("|")[0]));
    return HIST.stack.some(t=>{ const s=JSON.parse(t); return Object.keys(s.edits).some(k=>on(editPath(k)))||Object.keys(s.ops).concat(Object.keys(s.shapes), Object.keys(s.tops)).some(ent); });
  }
  function histMark(){              // (after anything is done: if it changed something, that is a step)
    if(!TRAIL.data||PEER.pane||HIST.at<0) return; if(HIST.sig!=null&&histSame()) return; const now=histNow(); histSeen(); if(now===HIST.stack[HIST.at]) return;
    HIST.stack.length=HIST.at+1; HIST.stack.push(now);
    let bytes=HIST.stack.reduce((t, s)=>t+s.length, 0); while(HIST.stack.length>2&&(HIST.stack.length>300||bytes>HIST_BYTES)){ bytes-=HIST.stack.shift().length; }
    HIST.at=HIST.stack.length-1; histShow();
  }
  let HIST_SOON=0;      // (one look a tick, however many events end in it)
  function histSoon(){ if(HIST_SOON) return; HIST_SOON=setTimeout(()=>{ HIST_SOON=0; histMark(); }, 0); }
  function histShow(){ const u=$("hist-undo"), r=$("hist-redo"); if(!u) return; u.disabled=HIST.at<=0; r.disabled=HIST.at>=HIST.stack.length-1; const k=APP_MAC?"⌘":"Ctrl+";
    liveDraft();
    u.title="Undo"+(HIST.at>0?" "+histLabel(HIST.at):"")+" ("+k+"Z)"; r.title="Redo"+(HIST.at<HIST.stack.length-1?" "+histLabel(HIST.at+1):"")+" ("+(APP_MAC?"⇧⌘Z":"Ctrl+Y")+")"; }
  // what a step did, in a few words: read off what changed between it and the step before
  function histLabel(i){
    if(i<=0) return "Opened"; let a, b; try{ a=JSON.parse(HIST.stack[i-1]); b=JSON.parse(HIST.stack[i]); }catch(x){ return "Change"; }
    const d=TRAIL.data||{}, said=[], say=t=>{ if(said.indexOf(t)<0) said.push(t); }, diff=(x, y)=>Object.keys(Object.assign({}, x||{}, y||{})).filter(k=>JSON.stringify((x||{})[k])!==JSON.stringify((y||{})[k]));
    diff(a.ops, b.ops).forEach(k=>{ const o=(b.ops||{})[k]||(a.ops||{})[k]; say((o.move?o.move+" ":"")+String(o.field||"").replace(/([a-z])([A-Z])/g, "$1 $2").toLowerCase()); });
    diff(a.shapes, b.shapes).forEach(k=>say(String(k).split("|").pop()+" keyframes"));
    diff(a.edits, b.edits).forEach(k=>{ if(k.indexOf("file:")===0) say(k.slice(5).split("/").pop()); else if(k.indexOf("entry:")===0){ const e=(d.entries||[])[+k.slice(6)]; say("trail"+(e&&e.move?" for "+e.move:"")); } else say(k==="looks"?"saved styles":k==="defaults"?"all trails":k); });
    diff(a.tops, b.tops).forEach(k=>say(String(k).split("/").pop()));
    return said.length?said.slice(0, 2).join(", ")+(said.length>2?" and "+(said.length-2)+" more":""):"Change";
  }
  function histMenu(el){             // every step, newest first: one picked goes back (or forward) to it
    if(!el||HIST.stack.length<2) return; const r=el.getBoundingClientRect(), items=[{ title:"History" }];
    for(let i=HIST.stack.length-1;i>=Math.max(0, HIST.stack.length-40);i--){ const to=i; items.push({ label:histLabel(i), on:i===HIST.at, act:()=>histGo(to-HIST.at) }); }
    setTimeout(()=>ctxOpen({ clientX:r.left, clientY:r.bottom+4 }, items), 0);
  }
  function histGo(to){
    if(PEER.pane){ if(!window.__peerQuiet) peerCall("main", to<0?"histUndo":"histRedo", []); return; }
    if(codeTyped()){ trailCodeFlush(); histMark(); }      // (typing not run yet is a step too)
    const d=TRAIL.data, at=HIST.at+to; if(!d||at<0||at>=HIST.stack.length) return; HIST.at=at; histApply(JSON.parse(HIST.stack[at]));
  }
  // the project as one step of the history has it: the files' own values with that step's changes over them
  function histApply(snap){
    const d=TRAIL.data, fl=flipTake($("trail-lanes")); TRAIL.boxWas=$("trail-code-text").value; PEER.typed=null;
    edTake(snap.ops); edShapesTake(snap.shapes||{}); ED.tops=snap.tops||{}; editsTake(snap.edits); docsFresh();
    if(TRAIL.entry>=d.entries.length){ TRAIL.entry=Math.max(0, d.entries.length-1); }
    TRAIL.sims={}; trailFillPickers(); trailCodeFill(); palRetint(); palDraw(); trailDraw(); flipPlay(fl, $("trail-lanes")); histShow(); peerSoon();
    if(!PEER.pane&&peerAny()){ peerTell(); peerCall("all", "trailCodeDrop"); }
  }
  // the unsaved texts are these. trails added here and not yet saved are entries past the files' own: they come and go with their text
  function editsTake(edits){
    const d=TRAIL.data; if(!d){ TRAIL.edits=edits; return; } const own=d.entries.filter(e=>!e.added).length; d.entries.length=own; TRAIL.edits={};
    Object.keys(edits).forEach(k=>{ if(k.indexOf("entry:")!==0||+k.slice(6)<own) TRAIL.edits[k]=edits[k]; });
    for(let i=own;edits["entry:"+i]!==undefined;i++) trailPutAdded(edits["entry:"+i]);
  }
  function histUndo(){ if(HIST.held){ HIST.held=0; return; } histGo(-1); } function histRedo(){ if(HIST.held){ HIST.held=0; return; } histGo(1); }
  ["hist-undo","hist-redo"].forEach(id=>{ const b=$(id); if(!b) return; let timer=0;      // (a press held on either shows the history too, and is not also a click)
    b.addEventListener("pointerdown", ()=>{ HIST.held=0; clearTimeout(timer); timer=setTimeout(()=>{ HIST.held=1; histMenu(b); }, 450); });
    ["pointerup","pointerleave"].forEach(ev=>b.addEventListener(ev, ()=>clearTimeout(timer))); });
  function histKey(redo){           // (in a box being typed in, the keys are the typing's own undo)
    const a=document.activeElement, typing=a&&(a.tagName==="TEXTAREA"||(a.tagName==="INPUT"&&!/^(checkbox|radio|button|range)$/.test(a.type)));
    if(typing){ try{ document.execCommand(redo?"redo":"undo"); }catch(x){} return; } histGo(redo?1:-1);
  }
  ["pointerup","keyup","change"].forEach(ev=>window.addEventListener(ev, histSoon, true));
  window.addEventListener("keydown", e=>{
    if(!(APP_MAC?e.metaKey:e.ctrlKey)||e.altKey||!$("screen-trail").classList.contains("active")) return; const k=String(e.key||"").toLowerCase(), redo=(k==="z"&&e.shiftKey)||(k==="y"&&!APP_MAC); if(k!=="z"&&!redo) return;
    const a=document.activeElement; if(a&&(a.tagName==="TEXTAREA"||(a.tagName==="INPUT"&&!/^(checkbox|radio|button|range)$/.test(a.type)))) return;
    e.preventDefault(); histGo(redo?1:-1); }, true);
  // ── NOTHING IS LOST WITHOUT ASKING. opening another project, reading the files again or closing the app with changes
  // not yet saved asks first: save them, drop them, or stay
  function appDirty(){ return !!TRAIL.data&&((Object.keys(TRAIL.edits||{}).length+Object.keys(ED.ops||{}).length+Object.keys(ED.shapes||{}).length+Object.keys(ED.tops||{}).length)>0||!!codeTyped()||!!(TRAIL.saving&&TRAIL.sent)); }      // (a save on its way is not made yet)
  function appDiscardEdits(){      // (what is on screen goes back to what the files hold, so nothing dropped is still shown)
    if(!TRAIL.data) return; TRAIL.sent=null; histApply({ edits:{}, ops:{}, shapes:{}, tops:{} }); ED.orig={}; recClear(TRAIL.data.path); histStart(); }
  // (kept by the app on disk, a file for each project: the page has no storage of its own)
  function REC_KEY(path){ return "peptide.recovery:"+path; }
  const REC={ kept:{} };
  function recHas(path){ return !!REC.kept[path]; }
  // what is kept for a project is asked for as it opens; the question of whether to recover it comes with the answer
  function recAsk(path){ REC.ask=path; ipcSend("@@recovery:"+JSON.stringify({ do:"get", path:path })); }
  window.onRecovery=function(path, snap){ if(snap) REC.kept[path]=snap; else delete REC.kept[path];
    if(!snap||REC.ask!==path||!TRAIL.data||TRAIL.data.path!==path) return; REC.ask=null; REC.open=path;
    appAsk("Recover Unsaved Changes?", "Unsaved edits from an earlier session were found.", [{ label:"Discard", quiet:true, act:()=>{ REC.open=null; recClear(path); } }, { label:"Recover", primary:true, act:()=>recRestore(path) }], ()=>{ REC.open=null; }); };
  let REC_LAST="";
  function recSave(){
    if(PEER.pane||!TRAIL.data||!appDirty()||REC.open===TRAIL.data.path) return;      // (edits still to be recovered are not written over)
    try{
      const d=TRAIL.data, read={}, text0=codeTyped(); Object.keys(editsHeld()).forEach(p=>{ if(TRAIL.stamps[p]!==undefined) read[p]=TRAIL.stamps[p]; });
      const snap={ ts:Date.now(), edits:TRAIL.edits, ops:ED.ops, tops:ED.tops, shapes:edShapesNow(), unrun:text0, read:read, entries:d.entries.map(e=>({ text:e.text, move:e.move, added:e.added })) };
      const text=JSON.stringify(Object.assign({}, snap, { ts:0 })); if(text===REC_LAST) return; REC_LAST=text;
      ipcSend("@@recovery:"+JSON.stringify({ do:"save", path:d.path, snap:JSON.stringify(snap) })); REC.kept[d.path]=JSON.stringify(snap);
    }catch(x){}
  }
  function recClear(path){ if(!path) return; const had=recHas(path)||REC_LAST; REC_LAST=""; delete REC.kept[path]; if(window.__PREFS__) delete window.__PREFS__[REC_KEY(path)];
    try{ localStorage.removeItem(REC_KEY(path)); }catch(x){}
    if(had) ipcSend("@@recovery:"+JSON.stringify({ do:"clear", path:path })); }
  // the edits kept, put back: the animations they are of are read first, and what they were made over goes with them, so
  // a file changed since is asked about as they are saved
  function recRestore(path){
    const d=TRAIL.data, n=REC.want&&REC.want.path===path?REC.want.n:0; REC.want=null; if(!d||d.path!==path){ REC.open=null; return; }
    try{
      const snap=Object.assign({ edits:{}, ops:{}, tops:{}, shapes:{}, read:{}, entries:[] }, JSON.parse(REC.kept[path])), want=[], gone=[], typed=snap.unrun, frame=typed&&typed.key.indexOf("frame:")===0, drop=x=>{ if(gone.indexOf(x)<0) gone.push(x); };
      // (a script's text is held with plain line endings, however it was kept)
      snap.entries.forEach(e=>{ if(e.text) e.text=e.text.replace(/\r\n/g, "\n"); }); Object.keys(snap.edits).forEach(k=>{ snap.edits[k]=String(snap.edits[k]).replace(/\r\n/g, "\n"); });
      // (whether an animation is here: one the project has that is not read yet is asked for)
      const here=(stem, name)=>{ if(d.moves[overKey(stem, name)]) return true; const e=(d.entities||[]).find(x=>x.file===stem); if(n<3&&e&&(e.animations||[]).indexOf(name)>=0) want.push(stem+"::"+name); return false; };
      const bare=k=>k.indexOf("::")<0?k:k.split("::").slice(1).join("::");
      Object.keys(snap.ops).forEach(k=>{ const o=snap.ops[k], name=bare(o.move); o.move=overKey(o.entity, name); if(!here(o.entity, name)){ drop(name); delete snap.ops[k]; } });
      Object.keys(snap.shapes).forEach(k=>{ const s=snap.shapes[k], stem=k.split("|")[0], name=bare(s.move); s.move=overKey(stem, name); if(!here(stem, name)){ drop(name); delete snap.shapes[k]; } });
      snap.entries.forEach(e=>{ if(e.added&&e.move) here(TRAIL.home, e.move); });
      if(frame){ const p=typed.key.slice(6).split("|")[0].split("::"); here(p.length>1?p[0]:TRAIL.home, p.slice(p.length>1?1:0).join("::")); }
      if(want.length){ want.forEach(k=>{ if(TRAIL.also.indexOf(k)<0) TRAIL.also.push(k); }); REC.want={ path:path, n:n+1 }; trailReload(); return; }
      if(typed&&!frame) snap.edits[typed.key]=typed.text;
      const trails=entriesOver(snap.entries, {}, snap.edits, d.entries.filter(e=>!e.added));
      Object.keys(snap.edits).forEach(k=>{ const p=k.indexOf("entry:")===0?null:editPath(k); if(p&&((d.stamps||{})[p]!==undefined||(d.files||[]).some(f=>f.path===p))){ trails.edits[k]=snap.edits[k]; return; } if(k.indexOf("entry:")!==0) drop(p?p.split("/").pop():k.slice(4)); });
      Object.keys(snap.tops).forEach(k=>{ if(!edEntPath(k)){ drop(k); delete snap.tops[k]; } });
      ED.ops=snap.ops; ED.tops=snap.tops; edReapply(d, null, snap.shapes); Object.assign(TRAIL.stamps, snap.read); edShapesTake(snap.shapes);
      editsTake(trails.edits); trails.add.forEach(trailPutAdded); if(frame){ if(frameDoc(typed.key)) codeKeep(typed.key, typed.text); else drop("a frame script"); }
      REC.open=null; TRAIL.sims={}; trailFillPickers(); trailCodeFill(); palRetint(); palDraw(); trailDraw(); trailSaveShow(); histMark(); peerSoon();
      if(gone.length) trailFail("Recovered, except for these, which aren't in the project any more: "+gone.join(", ")); else toast("Recovered", "ok");
    }catch(x){ REC.open=null; trailFail("Couldn't recover your unsaved edits: "+x.message); }
  }
  setInterval(recSave, 15000);
  function appAsk(title, text, buttons, onCancel){
    const old=$("ask"); if(old){ old.remove(); if(old.dropped) old.dropped(); } const box=document.createElement("div"); box.id="ask"; box.className="ask"; box.dropped=onCancel;      // (a question another takes the place of was not answered: it is called off)
    box.innerHTML='<div class="card"><h3></h3><p></p><div class="row"></div></div>'; box.querySelector("h3").textContent=title; box.querySelector("p").textContent=text;
    buttons.forEach(b=>{ const el=document.createElement("button"); el.className="inj-act"+(b.primary?" primary":b.quiet?" quiet":""); el.textContent=b.label; el.onclick=()=>{ box.remove(); if(b.cancel&&onCancel) onCancel(); if(b.act) b.act(); }; box.querySelector(".row").appendChild(el); });
    box.addEventListener("keydown", e=>{ if(e.key==="Escape"){ e.preventDefault(); e.stopPropagation(); box.remove(); if(onCancel) onCancel(); } }); document.body.appendChild(box); const first=box.querySelector(".primary")||box.querySelector("button"); if(first) first.focus();
  }
  // the error dialog's symbol: line icons, the same weight as the toolbar's (red where something went wrong)
  const DLG_ICONS = {
    plug:'<path d="M9 2v5M15 2v5M6 7h12v4a6 6 0 0 1-12 0zM12 17v5"/>',
    box:'<path d="M21 8l-9-5-9 5 9 5 9-5zM3 8v8l9 5 9-5V8M12 13v8"/>',
    crash:'<path d="M8 3h8l5 5v8l-5 5H8l-5-5V8z"/><path d="M12 8v5M12 16.5v.01"/>',
    warn:'<path d="M12 3l10 18H2z"/><path d="M12 10v4M12 17.5v.01"/>' };
  function dlgIcon(k){ const el=$("m-icon"); if(!el) return; el.className="icon "+(k==="crash"||k==="warn"?"bad":"calm"); el.innerHTML='<svg viewBox="0 0 24 24">'+DLG_ICONS[k]+'</svg>'; }
  // ── DIALOGS. every sheet: Esc cancels (where it can be left), Return presses its default button, Tab stays inside it,
  // and focus goes back to where it was once it shuts. VoiceOver hears it as a dialog named by its heading
  const DLG_CANCEL = { "setup-overlay":()=>{ if(!setupFirst) closeSetupModal(); }, "overlay":()=>{ const c=$("modal-close"); if(c&&c.offsetParent) dismissModal(); },
    "live-overlay":()=>liveModal(false), "look-overlay":()=>lwShut(), "about-overlay":()=>aboutShow(false), "launch-overlay":()=>closeLaunchModal(), "injections-overlay":()=>closeInjectionsModal(),
    "convperm-overlay":()=>cancelConvertPermission(), "char-overlay":()=>closeCharModal() };
  const DLG_BACK = new Map();
  function dlgTop(){ const ask=$("ask"); if(ask) return ask; const open=document.querySelectorAll(".overlay.show"); return open[open.length-1]||null; }
  function dlgFocusable(box){ return Array.from(box.querySelectorAll('button,input,select,textarea,summary,a[href],[tabindex]:not([tabindex="-1"])')).filter(el=>!el.disabled&&el.type!=="hidden"&&el.offsetParent!==null); }
  const dlgWatch = new MutationObserver(ms=>ms.forEach(m=>{ const o=m.target, on=o.classList.contains("show"), box=o.querySelector(".modal")||o;
    if(on&&!DLG_BACK.has(o)){
      DLG_BACK.set(o, document.activeElement);
      box.setAttribute("role", o.id==="overlay"||o.id==="convperm-overlay"?"alertdialog":"dialog"); box.setAttribute("aria-modal", "true");
      const h=box.querySelector("h2:not([hidden])"); if(h){ if(!h.id) h.id=o.id+"-title"; box.setAttribute("aria-labelledby", h.id); }
      requestAnimationFrame(()=>{ if(o.contains(document.activeElement)) return; const f=dlgFocusable(box);
        const pick=f.find(el=>el.matches('input:not([type=checkbox]):not([type=radio]),textarea'))||f.find(el=>el.matches(".btn-primary"))||f[0]; if(pick) pick.focus({ preventScroll:true }); });
    } else if(!on&&DLG_BACK.has(o)){ const back=DLG_BACK.get(o); DLG_BACK.delete(o); if(back&&back.focus&&document.contains(back)&&!dlgTop()) back.focus({ preventScroll:true }); } }));
  document.querySelectorAll(".overlay").forEach(o=>dlgWatch.observe(o, { attributes:true, attributeFilter:["class"] }));
  window.addEventListener("keydown", e=>{
    if(e.defaultPrevented) return; const top=dlgTop(); if(!top) return; const box=top.querySelector(".modal, .card")||top;
    if(e.key==="Tab"){ const f=dlgFocusable(box); if(!f.length) return; const i=f.indexOf(document.activeElement);
      if(i<0||(e.shiftKey&&i===0)||(!e.shiftKey&&i===f.length-1)){ e.preventDefault(); f[e.shiftKey?f.length-1:0].focus(); } return; }
    if(top.id==="ask") return;                                         // (asks and prompts answer Esc and Return themselves)
    if(e.key==="Escape"){ const c=DLG_CANCEL[top.id]; if(c){ e.preventDefault(); c(); } return; }
    if(e.key==="Enter"&&!e.shiftKey&&!e.metaKey&&!e.ctrlKey&&!e.altKey&&top.id!=="char-overlay"){
      const a=document.activeElement; if(a&&box.contains(a)&&(a.matches("button,select,textarea,summary,a,[contenteditable]")||(a.tagName==="INPUT"&&/^(checkbox|radio)$/.test(a.type)))) return;
      const d=Array.from(box.querySelectorAll(".btn-primary,.inj-act.primary")).filter(b=>!b.disabled&&b.offsetParent!==null).pop(); if(d){ e.preventDefault(); d.click(); } }
  });
  // Ctrl+, opens Settings where there is no menu bar to (the Mac's app menu has Settings… on Cmd+,)
  window.addEventListener("keydown", e=>{ if(!APP_MAC&&e.ctrlKey&&!e.shiftKey&&!e.altKey&&e.key===","){ e.preventDefault(); openSetupModal(); } });
  // ── TOASTS. what just happened, said once at the foot of the window and gone by itself (a click sends it sooner)
  // (what used to be a toast is a line of the console's log; an error brings the console up, and away from the editor,
  // where there is no console, an error is said in a dialog)
  function toast(text, kind){
    text=String(text||"").trim(); if(!text) return; const bad=kind==="err"||kind==="error";
    const o=$("app-log"); if(o){ const d=document.createElement("div"); d.className="ln"+(bad?" err":kind==="ok"||kind==="warn"?" "+kind:""); d.innerHTML="<span class='at'></span><span class='tx'></span>";
      d.querySelector(".at").textContent=new Date().toTimeString().slice(0, 8); d.querySelector(".tx").textContent=text; o.appendChild(d); while(o.children.length>200) o.firstChild.remove(); o.scrollTop=o.scrollHeight; }
    if(!bad) return;
    if($("screen-trail")&&$("screen-trail").classList.contains("active")) dkReveal("console"); else appAsk("Error", text, [{ label:"OK", primary:true }]);
  }
  // ── THE COMMAND PALETTE (Cmd+K, Ctrl+K elsewhere): every place and action in one list, narrowed by what is typed
  const CMDK = { items:[], shown:[], sel:0 };
  function cmdkCmds(){ try{ return JSON.parse(prefGet("peptide.commands")||"[]").filter(x=>typeof x==="string"); }catch(x){ return []; } }
  function cmdkKeep(text){ try{ prefSet("peptide.commands", JSON.stringify([text].concat(cmdkCmds().filter(x=>x!==text)).slice(0, 20))); }catch(x){} }
  function cmdkAll(){
    const on=n=>$("screen-"+n).classList.contains("active"), d=TRAIL.data, k=APP_MAC?"⌘":"Ctrl+", out=[], add=(group, label, act, key, code)=>out.push({ group, label, act, key:key||"", code:!!code });
    add("Go To", "Home", ()=>screenGo("home"));
    if(d) add("Go To", "Editor", ()=>screenGo("trail"));
    add("Go To", "Convert SSF2 → FM", ()=>screenGo("convert"));
    add("Go To", "Stage Preview", ()=>{ screenGo("stage"); if(!STAGE.loaded) ipcSend("@@stage:open"); });
    add("Project", "Open Project…", ()=>homeOpen());
    NEW_KINDS.forEach(k=>add("Project", "New "+k[1]+"…", ()=>homeNewKind(k[0]))); SSF2_KINDS.forEach(k=>add("Project", "New SSF2 "+k[1]+"…", ()=>homeNewKind(k[0], "ssf2"))); add("Project", "New SSF2 Project from File…", ()=>appGuard(()=>ipcSend("@@trail:new-ssf2")));
    recentList().filter(x=>!d||x!==d.path).slice(0, 6).forEach(path=>add("Project", "Open "+String(path).split(/[\\/]/).pop().replace(/\.fraytools$/i, ""), ()=>homeRecent(path)));
    if(d){
      add("Project", "Save", ()=>appAct("save"), k+"S"); add("Project", "Export", ()=>appAct("export"), k+"E");
      add("Project", "Publish", ()=>appGuard(()=>runPack(d.path))); add("Project", "Validate Project", ()=>projectValidate()); add("Project", "Reload", ()=>appGuard(trailReload)); add("Project", "Project Settings…", ()=>projOpen()); add("Project", "Versions…", ()=>{ projOpen(); psetHistLoad(); });
      add("Edit", "Undo", ()=>histUndo(), k+"Z"); add("Edit", "Redo", ()=>histRedo(), APP_MAC?"⇧⌘Z":"Ctrl+Y");
      if(ED.sel&&ED.sel.kind==="layer"){ add("Edit", "Duplicate Layer", ()=>edLayerDuplicate(ED.sel.id)); }
      if(edTargets(trailNow()).length){ add("Edit", "Align to Stage", ()=>edAlign()); if(edGroup(trailNow()).length) add("Edit", "Align Each to Stage", ()=>edAlign(true)); add("Edit", "Center on Origin", ()=>edCenterOrigin()); add("Edit", "Flip Horizontally", ()=>edFlip()); }
      const open=animOpenName(); if(open) add("Edit", "Flip "+open+" Horizontally", ()=>edFlipAnims(TRAIL.entityOpen||TRAIL.home, [open])); if(open&&(animTargets().length||edCan("animationsAnywhere"))) add("Edit", "Copy "+open+" to Entity…", ()=>{ showScreen("trail"); animSend(open); });
      if(HIST.at>0) add("Edit", "Undo History", ()=>histMenu($("hist-undo")));
      Object.keys(DK.panes).forEach(id=>add("Panels", (dkState().hidden[id]?"Show ":"Hide ")+DK.panes[id], ()=>{ showScreen("trail"); dkToggle(id); }));
      add("Panels", "Reset Panels", ()=>{ showScreen("trail"); dkReset(); });
      (d.animations||[]).forEach(a=>add("Animations", a, ()=>{ showScreen("trail"); trailPickAnim(a); }));
      // (the stage's switches, as the View menu has them, each saying whether it is on)
      const view=trailViewItems(), at=view.findIndex(x=>x&&x.title==="Stage"); view.slice(at<0?view.length:at).forEach(it=>{ if(it&&it.label&&it.act&&!it.off) add("View", it.label+(it.on!==undefined?(it.on?": on":": off"):""), ()=>{ showScreen("trail"); it.act(); }); });
      // (every other entity's animations, named with the entity they belong to, and every file the project holds)
      (d.entities||[]).forEach(e=>{ if(!e.file||e.file===TRAIL.home) return; (e.animations||[]).forEach(a=>add("Animations", e.file+" / "+a, ()=>{ showScreen("trail"); TRAIL.entityOpen=e.file; edOpenAnim(e.file, a); })); });
      (d.files||[]).forEach(f=>add("Files", f.path, ()=>{ showScreen("trail"); trailOpenFile(f.path, f.kind); }));
    }
    if(TRAIL.liveOn) add("Game", "Log Hits", ()=>{ dkOpen("console"); liveHits(); });
    if(connected){
      add("Game", "Reset Fighters", ()=>send("reset")); add("Game", "Show Positions", ()=>send("info"));
      slotIds.forEach((id, i)=>{ if(!id||id==="?") return; const p="p"+i;
        add("Fighters", "Set Damage for "+id+" ("+p+")…", ()=>appPrompt("Damage for "+id, "", "Set", v=>{ if(isFinite(parseFloat(v))) send("dmg "+p+" "+parseFloat(v)); }));
        add("Fighters", "KO "+id+" ("+p+")", ()=>send("kill "+p)); });
    }
    add("App", "Settings…", ()=>openSetupModal()); add("App", "Injections…", ()=>openInjectionsModal()); add("App", "About Peptide", ()=>aboutShow(true));
    return out;
  }
  function cmdkScore(label, q){      // the letters typed, in order: earlier, together and at word starts scores higher
    if(!q) return { s:0, at:[] }; const L=label.toLowerCase(); let i=0, s=0, last=-2; const at=[];
    for(const ch of q){ const j=L.indexOf(ch, i); if(j<0) return null; s+=(j===last+1?3:0)+(j===0||/[\s_\-.\/]/.test(L[j-1])?4:0)-Math.min(3, j-i)*0.2; at.push(j); last=j; i=j+1; }
    // (what was typed found whole outranks the same letters strewn about, more so at a word's start)
    const run=L.indexOf(q); if(run>=0){ s+=20+(run===0||/[\s_\-.\/]/.test(L[run-1])?10:0); at.length=0; for(let j=0;j<q.length;j++) at.push(run+j); }
    return { s:s-L.length*0.01, at };
  }
  function cmdkDraw(){
    const q=$("cmdk-q").value.trim().toLowerCase(), list=$("cmdk-list"); let rows=CMDK.items.map(it=>({ it, m:cmdkScore(it.label, q) })).filter(r=>r.m);
    if(q) rows.sort((a,b)=>b.m.s-a.m.s); else rows=rows.filter(r=>r.it.group!=="Animations"&&r.it.group!=="Files");
    if(q&&$("screen-console").classList.contains("active")) rows.push({ it:{ group:"Run", label:$("cmdk-q").value.trim(), act:()=>{ send($("cmdk-q").value.trim()); }, code:true, run:true }, m:{ s:-1e9, at:[] } });
    CMDK.shown=rows.slice(0, 80); CMDK.sel=Math.min(CMDK.sel, Math.max(0, CMDK.shown.length-1));
    if(!CMDK.shown.length){ list.innerHTML="<div class='none'>Nothing matches</div>"; return; }
    let h="", grp=null; CMDK.shown.forEach((r,i)=>{ const it=r.it; if(!q&&it.group!==grp){ grp=it.group; h+="<div class='grp'>"+trailEsc(grp)+"</div>"; }
      let nm=""; const set={}; r.m.at.forEach(j=>{ set[j]=1; }); for(let j=0;j<it.label.length;j++) nm+=set[j]?"<b>"+trailEsc(it.label[j])+"</b>":trailEsc(it.label[j]);
      h+="<button class='it"+(i===CMDK.sel?" on":"")+"' data-i='"+i+"'><span class='nm"+(it.code?" code":"")+"'>"+nm+"</span>"+(it.key?"<kbd>"+trailEsc(it.key)+"</kbd>":it.run?"<kbd>↵</kbd>":q?"<kbd>"+trailEsc(it.group)+"</kbd>":"")+"</button>"; });
    list.innerHTML=h; const cur=list.querySelector(".it.on"); if(cur) cur.scrollIntoView({ block:"nearest" });
  }
  function cmdkRun(i){ const r=CMDK.shown[i]; cmdkShut(); if(r) setTimeout(()=>r.it.act(), 0); }
  function cmdkShut(){ const b=$("cmdk"); if(b) b.remove(); }
  function cmdkOpen(){
    if($("cmdk")){ cmdkShut(); return; } CMDK.items=cmdkAll(); CMDK.sel=0;
    const box=document.createElement("div"); box.id="cmdk"; box.className="cmdk"; box.innerHTML="<div class='card'><input id='cmdk-q' spellcheck='false' autocomplete='off' placeholder='Go to, do, or run…'><div class='list' id='cmdk-list'></div></div>";
    document.body.appendChild(box); const q=$("cmdk-q");
    box.addEventListener("mousedown", e=>{ if(e.target===box) cmdkShut(); });
    box.querySelector(".list").addEventListener("click", e=>{ const b=e.target.closest(".it"); if(b) cmdkRun(+b.dataset.i); });
    box.querySelector(".list").addEventListener("mousemove", e=>{ const b=e.target.closest(".it"); if(b&&+b.dataset.i!==CMDK.sel){ CMDK.sel=+b.dataset.i; box.querySelectorAll(".it").forEach(x=>x.classList.toggle("on", +x.dataset.i===CMDK.sel)); } });
    q.addEventListener("input", ()=>{ CMDK.sel=0; cmdkDraw(); });
    q.addEventListener("keydown", e=>{ const n=CMDK.shown.length;
      if(e.key==="Escape"){ e.preventDefault(); cmdkShut(); } else if(e.key==="Enter"){ e.preventDefault(); cmdkRun(CMDK.sel); }
      else if((e.key==="ArrowDown"||e.key==="ArrowUp")&&n){ e.preventDefault(); CMDK.sel=(CMDK.sel+(e.key==="ArrowDown"?1:n-1))%n; cmdkDraw(); } });
    cmdkDraw(); q.focus();
  }
  window.addEventListener("keydown", e=>{
    if(!(APP_MAC?e.metaKey:e.ctrlKey)||e.altKey||e.shiftKey||String(e.key||"").toLowerCase()!=="k") return;
    e.preventDefault(); e.stopPropagation(); cmdkOpen(); }, true);
  // ── POP-UP BUTTONS. every <select> opens the app's own glass menu instead of the system's list: the chosen item ticked and
  // laid over the button, arrows to move, Enter or Space to pick, letters to jump, Esc to leave. picking sets the select's
  // value and sends it the same input and change events a native pick does, so every handler works as written
  const SELM = { sel:null, el:null, opts:[], hi:-1, typed:"", typedAt:0 };
  function selShut(){ if(SELM.el) SELM.el.remove(); if(SELM.sel) SELM.sel.classList.remove("open"); SELM.el=null; SELM.sel=null; SELM.opts=[]; }
  function selHi(i, scroll){ SELM.hi=i; SELM.el.querySelectorAll("button").forEach((b,j)=>b.classList.toggle("hi", j===i)); const b=SELM.el.querySelectorAll("button")[i]; if(b&&scroll) b.scrollIntoView({ block:"nearest" }); }
  function selStep(d){ const n=SELM.opts.length; if(!n) return; let i=SELM.hi; for(let k=0;k<n;k++){ i=i<0?(d>0?0:n-1):(i+d+n)%n; if(!SELM.opts[i].disabled){ selHi(i, true); return; } } }
  function selPick(i){
    const sel=SELM.sel, o=SELM.opts[i]; selShut(); if(!sel||!o||o.disabled) return; sel.focus({ preventScroll:true });
    if(sel.selectedIndex===o.index) return; sel.selectedIndex=o.index;
    sel.dispatchEvent(new Event("input", { bubbles:true })); sel.dispatchEvent(new Event("change", { bubbles:true }));
  }
  function selOpen(sel){
    selShut(); ctxClose(); if(!sel.options.length) return; SELM.sel=sel; sel.classList.add("open");
    const m=document.createElement("div"); m.className="ctx sel-menu"+(/mono|SF Mono|Menlo|monospace/i.test(getComputedStyle(sel).fontFamily)?" mono":""); m.setAttribute("role", "listbox"); SELM.el=m;
    let at=-1; Array.from(sel.children).forEach(ch=>{
      const add=(o, grp)=>{ const b=document.createElement("button"); b.type="button"; b.setAttribute("role", "option"); b.disabled=o.disabled||(grp&&grp.disabled);
        const k=document.createElement("span"); k.className="tick"; k.textContent=o.selected?"✓":""; const t=document.createElement("span"); t.className="nm"; t.textContent=o.label||o.text; b.append(k, t);
        const i=SELM.opts.length; SELM.opts.push({ index:o.index, disabled:b.disabled, text:(o.label||o.text).toLowerCase() }); if(o.selected) at=i;
        b.addEventListener("mouseenter", ()=>{ if(!b.disabled) selHi(i); }); b.addEventListener("click", ()=>selPick(i)); m.appendChild(b); };
      if(ch.tagName==="OPTGROUP"){ const t=document.createElement("div"); t.className="ttl"; t.textContent=ch.label; m.appendChild(t); Array.from(ch.children).forEach(o=>add(o, ch)); } else if(ch.tagName==="OPTION") add(ch); });
    document.body.appendChild(m);
    // (laid over the button: as wide as it at least, the chosen item's text where the button's text is, kept on screen)
    const r=sel.getBoundingClientRect(), vh=window.innerHeight, vw=window.innerWidth; m.style.minWidth=Math.max(120, Math.round(r.width)+10)+"px";
    // (layout sizes, not the box on screen: the menu is still scaling in as it opens)
    m.style.maxHeight=(vh-12)+"px"; const mh=m.offsetHeight, mw=m.offsetWidth, btns=m.querySelectorAll("button"), cur=btns[Math.max(0, at)];
    let top=r.top; if(cur) top=r.top+r.height/2-cur.offsetTop-cur.offsetHeight/2;
    if(top<6){ m.scrollTop=Math.min(6-top, m.scrollHeight); top=6; } if(top+mh>vh-6) top=Math.max(6, vh-6-mh);
    const pad=cur?cur.querySelector(".nm").offsetLeft:24, left=Math.max(6, Math.min(r.left+parseFloat(getComputedStyle(sel).paddingLeft||10)-pad, vw-mw-6));
    m.style.left=Math.round(left)+"px"; m.style.top=Math.round(top)+"px"; m.style.setProperty("--so", Math.round(r.left-left+r.width/2)+"px "+Math.round(r.top-top+r.height/2)+"px");
    selHi(at, true);
  }
  // (a press on a select opens the menu in place of the system's; the keys a select opens with do the same)
  document.addEventListener("mousedown", e=>{ const sel=e.target.closest&&e.target.closest("select"); if(!sel||sel.multiple||sel.disabled||e.button!==0) return; e.preventDefault(); sel.focus({ preventScroll:true }); if(SELM.sel===sel) selShut(); else selOpen(sel); }, true);
  document.addEventListener("pointerdown", e=>{ if(SELM.el&&!SELM.el.contains(e.target)&&!(e.target.closest&&e.target.closest("select")===SELM.sel)) selShut(); }, true);
  document.addEventListener("keydown", e=>{
    if(SELM.el){
      const k=e.key; e.stopPropagation();
      if(k==="ArrowDown"||k==="ArrowUp"){ e.preventDefault(); selStep(k==="ArrowDown"?1:-1); }
      else if(k==="Home"||k==="End"){ e.preventDefault(); SELM.hi=k==="Home"?-1:0; selStep(k==="Home"?1:-1); }
      else if(k==="Enter"||k===" "){ e.preventDefault(); if(k===" "&&SELM.typed&&Date.now()-SELM.typedAt<700){ SELM.typed+=" "; return; } selPick(SELM.hi); }
      else if(k==="Escape"||k==="Tab"){ e.preventDefault(); const sel=SELM.sel; selShut(); if(sel) sel.focus({ preventScroll:true }); }
      else if(k.length===1&&!e.metaKey&&!e.ctrlKey){ e.preventDefault(); const now=Date.now(); SELM.typed=(now-SELM.typedAt<700?SELM.typed:"")+k.toLowerCase(); SELM.typedAt=now;
        const i=SELM.opts.findIndex(o=>!o.disabled&&o.text.indexOf(SELM.typed)===0); if(i>=0) selHi(i, true); }
      return;
    }
    const sel=document.activeElement; if(!sel||sel.tagName!=="SELECT"||sel.multiple||sel.disabled||e.metaKey||e.ctrlKey) return;
    if(e.key===" "||e.key==="Enter"||e.key==="ArrowDown"||e.key==="ArrowUp"){ e.preventDefault(); e.stopPropagation(); selOpen(sel); }
  }, true);
  ["resize","blur"].forEach(ev=>window.addEventListener(ev, selShut));
  document.addEventListener("scroll", e=>{ if(SELM.el&&!SELM.el.contains(e.target)) selShut(); }, true);
  function appPrompt(title, value, ok, then, note){   // a name asked for
    const old=$("ask"); if(old){ old.remove(); if(old.dropped) old.dropped(); } const box=document.createElement("div"); box.id="ask"; box.className="ask";
    box.innerHTML='<div class="card"><h3></h3><input class="l-input" spellcheck="false" style="width:100%;margin:6px 0 16px;"><div class="row"><button class="inj-act quiet">Cancel</button><button class="inj-act primary"></button></div></div>';
    box.querySelector("h3").textContent=title; const input=box.querySelector("input"), btn=box.querySelectorAll("button"); input.value=value||""; btn[1].textContent=ok;
    // (a note under the field follows what is typed, e.g. the id a name becomes)
    if(note){ const n=document.createElement("div"); n.className="note"; input.after(n); const show=()=>{ n.textContent=note(input.value); }; input.addEventListener("input", show); show(); }
    const go=()=>{ const v=input.value.trim(); if(!v) return; box.remove(); then(v); }; btn[0].onclick=()=>box.remove(); btn[1].onclick=go;
    input.addEventListener("keydown", e=>{ if(e.key==="Enter"){ e.preventDefault(); e.stopPropagation(); go(); } else if(e.key==="Escape"){ e.preventDefault(); e.stopPropagation(); box.remove(); } }); document.body.appendChild(box); input.focus(); const dot=input.value.lastIndexOf("."); input.setSelectionRange(0, dot>0?dot:input.value.length);
  }
  // ── the library's own files: made, renamed, brought in, deleted (changes not yet saved are asked about first, since the
  // project is read again after)
  function libOp(op){ const d=TRAIL.data; if(!d) return; appGuard(()=>{ trailStatus("…"); ipcSend("@@trail:fileop:"+JSON.stringify({ project:d.path, also:TRAIL.also, op:op, have:picHave() })); }); }
  // ── LIBRARY CHANGES AND THE TRASH. each change to the library's files is kept in the project's trash with what it
  // replaced: the latest can be undone, and a deleted file put back. the list is asked for when a menu wants it
  function trashOpen(e, deletes){ const d=TRAIL.data; if(!d) return; TRAIL.trashWant={ x:e.clientX, y:e.clientY, deletes:!!deletes }; ipcSend("@@trail:fileop:"+JSON.stringify({ project:d.path, op:{ op:"trash" } })); }
  window.onTrailTrash=function(list){
    const w=TRAIL.trashWant; TRAIL.trashWant=null; if(!w) return; const open=(list||[]).filter(t=>!t.undone&&(!w.deletes||(t.deleted||[]).length)).slice(0, 20);
    const when=t=>{ const s=Math.max(0, Date.now()/1000-t.time); return s<60?"now":s<3600?Math.round(s/60)+" min":s<86400?Math.round(s/3600)+" h":Math.round(s/86400)+" d"; };
    const items=[{ title:w.deletes?"Trash":"Library Changes" }].concat(open.length?open.map(t=>({ label:(w.deletes?"Restore ":"Undo ")+t.label, hint:when(t), act:()=>libOp({ op:"undo", stamp:t.stamp }) })):[{ label:w.deletes?"Trash Is Empty":"No Changes", off:true }]);
    ctxOpen({ clientX:w.x, clientY:w.y }, items);
  };
  function libNew(into, folder){ const ext=edScriptLang()==="as3"?".as":".hx";      // (a new script is in the language the project's format runs)
    appPrompt(folder?"New Folder":"New Script", folder?"":"Script"+ext, "Create", name=>{ if(!folder&&!/\.(hx|as)$/i.test(name)) name+=ext; TRAIL.tree[into]=true; libOp(folder?{ op:"new", path:into+"/"+name, folder:true }:{ op:"new", path:into+"/"+name }); }); }
  function libRename(path){ const parts=path.split("/"), name=parts.pop(); appPrompt("Rename", name, "Rename", to=>{ if(to!==name) libOp({ op:"rename", from:path, to:parts.concat([to]).join("/") }); }); }
  // an entity's animations, made, copied, renamed and deleted in its file (the one open in the Animations tab), and a new entity
  function animOp(what, name){
    const d=TRAIL.data; if(!d) return; const stem=TRAIL.entityOpen||TRAIL.home, key=n=>stem===TRAIL.home?n:stem+"::"+n;
    const go=op=>{ if(name){ TRAIL.also=TRAIL.also.filter(a=>a!==stem+"::"+name&&a!==name); if(what!=="duplicate"&&TRAIL.anim===key(name)) TRAIL.anim=what==="rename"?key(op.to):null; if(what==="rename"&&ED.anims&&ED.anims.entity===stem) ED.anims.names=ED.anims.names.map(n=>n===name?op.to:n); if(what==="rename"&&TRAIL.also.indexOf(stem+"::"+op.to)<0) TRAIL.also.push(stem+"::"+op.to); }
      TRAIL.libShown=null; libOp(Object.assign({ op:"animation", entity:stem, do:what }, op)); };
    if(what==="delete"){ const used=(d.entries||[]).some(e=>e.move===name)&&stem===TRAIL.home;
      appAsk("Delete "+name+"?", (used?"A trail uses it. ":"")+"It moves to the project's .peptide-trash folder.", [{ label:"Cancel", quiet:true }, { label:"Delete", primary:true, act:()=>go({ name:name }) }]); return; }
    appPrompt(what==="new"?"New animation":what==="duplicate"?"Duplicate "+name:"Rename "+name, what==="new"?"":what==="duplicate"?name+"_copy":name, what==="new"?"Create":what==="duplicate"?"Duplicate":"Rename",
      to=>{ if(what==="new") go({ name:to }); else if(to!==name) go({ name:name, to:to }); });
  }
  // whether an entity (by its path) takes an animation of another: an SSF2 package has a clip for its fighters, projectiles and
  // effects only (an older project does not say which until it is published)
  function animTakes(path){ const t=(TRAIL.data||{}).takesAnimations; return edCan("animationsAnywhere")||!t||t.indexOf(path)>=0; }
  // the entities an animation of the open one can go to
  function animTargets(){ const d=TRAIL.data, stem=TRAIL.entityOpen||TRAIL.home; return ((d&&d.entities)||[]).filter(e=>!e.broken&&e.file!==stem&&animTakes(e.path)); }
  // an animation of the open entity, or all the selected ones it is among, in the entity's order
  function animPicked(name){
    const d=TRAIL.data, stem=TRAIL.entityOpen||TRAIL.home, seq=TRAIL.seq||[]; if(seq.indexOf(overKey(stem, name))<0) return [name];
    return ((((d&&d.entities)||[]).find(e=>e.file===stem)||{}).animations||[]).filter(n=>seq.indexOf(overKey(stem, n))>=0);
  }
  function animCalled(names){ return names.length>1?names.length+" Animations":names[0]; }
  // animations of the entity `stem` put where `to` says (`into`: an entity, or `make`: a new one's file)
  function animsPut(stem, names, move, to, then){
    appGuard(()=>{
      TRAIL.putWas={ also:TRAIL.also, seq:TRAIL.seq, anim:TRAIL.anim, held:ED.anims };      // (put back if it is refused)
      if(move){ const gone=names.map(n=>overKey(stem, n)); TRAIL.also=TRAIL.also.filter(a=>names.every(n=>a!==stem+"::"+n&&a!==overKey(stem, n))); TRAIL.seq=[]; if(gone.indexOf(TRAIL.anim)>=0) TRAIL.anim=null; }
      TRAIL.libShown=null; if(then) then(); libOp(Object.assign({ op:"animations", entity:stem, names:names, move:!!move }, to));
    });
  }
  // CUT, COPY AND PASTE in the animations list. what is copied is which animations, so a paste has them as they are by then;
  // cut ones are dimmed, and stay where they are until they are pasted
  function animCopy(names, cut){ const d=TRAIL.data; if(!d||!names.length||(cut&&!edCan("animationsAnywhere"))) return 0; ED.anims={ project:d.path, entity:TRAIL.entityOpen||TRAIL.home, names:names, cut:!!cut }; ED.clip=null; trailLibrary(); peerSoon(); return names.length; }
  // (what an undo or a delete took is no longer held)
  function animHeld(){ const d=TRAIL.data, a=ED.anims, e=a&&d&&a.project===d.path&&(d.entities||[]).find(x=>x.file===a.entity); return e&&a.names.every(n=>(e.animations||[]).indexOf(n)>=0)?a:null; }
  function animCanPaste(stem){ const a=animHeld(), e=a&&TRAIL.data.entities.find(x=>x.file===stem); return !!e&&!e.broken&&(!a.cut||a.entity!==stem)&&animTakes(edEntPath(stem)); }
  function animPaste(stem){ stem=stem||TRAIL.entityOpen||TRAIL.home; const a=animHeld(); if(!animCanPaste(stem)) return 0; animsPut(a.entity, a.names, a.cut, { into:stem }, ()=>{ if(a.cut) ED.anims=null; peerSoon(); }); return a.names.length; }
  // (the list is what the keys act on from a press in it until one anywhere else)
  let ANIM_HAND=false; document.addEventListener("pointerdown", e=>{ if(e.target.closest&&!e.target.closest(".ctx")) ANIM_HAND=!!e.target.closest("#trail-lib"); }, true);
  function animOpenName(){ const now=trailNow(), stem=TRAIL.entityOpen||TRAIL.home; return now&&now.move&&now.name&&overKey(stem, seqName(now.name))===now.name?seqName(now.name):null; }
  function animKey(k){
    const name=animOpenName();
    if(k==="v"){ if(!ED.anims) return 0; animPaste(); return 1; }
    if(!ANIM_HAND||!name||TRAIL.view) return 0; animCopy(animPicked(name), k==="x"); return 1;
  }
  // the same, to an entity picked in a dialog or a new one
  function animSend(name){
    const d=TRAIL.data; if(!d) return; const stem=TRAIL.entityOpen||TRAIL.home, any=edCan("animationsAnywhere"), targets=animTargets(), esc=t=>trailEsc(t).replace(/"/g, "&quot;"), names=animPicked(name), what=animCalled(names);
    appAsk("Copy "+what, "", [{ label:"Cancel", quiet:true }].concat(any?[{ label:"Move", act:()=>go(true) }]:[], [{ label:"Copy", primary:true, act:()=>go(false) }]));
    const box=$("ask"), p=box.querySelector("p"), form=document.createElement("div"); form.className="send";
    form.innerHTML="<select class='l-input' aria-label='Entity'>"+(any?"<option value=''>New Entity</option>":"")+targets.map(e=>"<option value=\""+esc(e.file)+"\">"+trailEsc(e.file)+"</option>").join("")+"</select><input class='l-input' aria-label='Name' spellcheck='false'>";
    p.before(form); const sel=form.querySelector("select"), input=form.querySelector("input"), acts=[...box.querySelectorAll(".row button")].slice(1); input.value=names[0];
    if(targets.some(e=>e.file===TRAIL.sendTo)) sel.value=TRAIL.sendTo;
    const show=()=>{
      const to=targets.find(e=>e.file===sel.value), pal=s=>JSON.stringify(edEntityPalette(s)), said=[]; input.hidden=!!to;
      const both=to?names.filter(n=>(to.animations||[]).indexOf(n)>=0):[], trails=stem===TRAIL.home&&(d.entries||[]).some((e, i)=>names.indexOf(e.move)>=0&&!entryGone(i));
      if(both.length) said.push(to.file+" already has "+(both.length>1?both.length+" of these names":both[0])+", so the copy gets a new name.");
      if(to&&pal(to.file)!==pal(stem)) said.push(to.file+" uses another palette, so colors may change.");
      if(trails&&any) said.push("Trails stay with "+stem+".");
      p.textContent=said.join(" "); p.hidden=!said.length; acts.forEach(b=>b.disabled=!to&&!input.value.trim());
    };
    const go=move=>{
      const to=sel.value, op={};
      if(to) op.into=to; else { const n=input.value.trim().replace(/\.entity$/i, ""); if(!n) return; const at=(edEntPath(stem)||"library/entities/x").split("/").slice(0, -1).join("/"); op.make=at+"/"+n+".entity"; TRAIL.tree[at]=true; }
      TRAIL.sendTo=to; animsPut(stem, names, move, op);
    };
    sel.onchange=()=>{ show(); if(!sel.value){ input.focus(); input.select(); } }; input.oninput=show;
    input.addEventListener("keydown", e=>{ if(e.key==="Enter"&&!acts[acts.length-1].disabled){ e.preventDefault(); e.stopPropagation(); acts[acts.length-1].click(); } });
    show(); if(sel.value) sel.focus(); else { input.focus(); input.select(); }
  }
  function entityNew(into, like){ appPrompt("New Entity", "", "Create", name=>{ if(!/\.entity$/i.test(name)) name+=".entity"; const at=/^library\/entities(\/|$)/.test(into)?into:"library/entities"; TRAIL.tree[at]=true; libOp({ op:"entity", path:at+"/"+name, like:like||TRAIL.home }); }); }
  function stageOpenFor(project){ STAGE.back="trail"; $("stage-back").title="Editor"; showScreen("stage"); ipcSend("@@stage:load:"+project); }
  // HOME: the project open now, then the ones opened lately (kept on this machine)
  function recentList(){ try{ return JSON.parse(prefGet("peptide.recent")||"[]").filter(x=>typeof x==="string"); }catch(x){ return []; } }
  function recentAdd(path){ if(!path) return; try{ prefSet("peptide.recent", JSON.stringify([path].concat(recentList().filter(x=>x!==path)).slice(0, 8))); }catch(x){} setTimeout(appMenuTell, 0); }
  // where a project is opened from, asked before the file dialog: this computer, or one of the account's repositories
  function openAsk(home){ appAsk("Open Project", "Choose where the project is.", [{ label:"Cancel", quiet:true }, { label:"GitHub", act:()=>ghFetchOpen() },
    { label:"This Computer", primary:true, act:()=>appGuard(()=>{ if(home) screenGo("trail"); ipcSend("@@trail:open"); }) }]); }
  function homeOpen(){ openAsk(true); }
  // a new project is one of the official templates, named and put where the user picks (the window opens on it once it is read)
  const NEW_KINDS=[["character","Character","my_fighter"], ["stage","Stage","my_stage"], ["assist","Assist","my_assist"], ["music","Music","my_music"]];
  function homeNew(at){
    const r=at&&at.getBoundingClientRect?at.getBoundingClientRect():null, where=r?{ clientX:r.left, clientY:r.bottom+4 }:{ clientX:window.innerWidth/2-95, clientY:window.innerHeight/3 };
    // (which game it is for, first: either starts from the official template of its kind, an SSF2 one ported to SSF2's code, or from an SSF2 file)
    appAsk("New Project", "Choose the game the project is for.", [{ label:"Cancel", quiet:true }, { label:"SSF2", act:()=>setTimeout(()=>ctxOpen(where, [{ title:"New SSF2 Project" }].concat(SSF2_KINDS.map(k=>({ label:k[1]+"…", act:()=>homeNewKind(k[0], "ssf2") })), [{ sep:1 }, { label:"From SSF2 File…", act:()=>appGuard(()=>ipcSend("@@trail:new-ssf2")) }])), 0) },
      { label:"Fraymakers", primary:true, act:()=>setTimeout(()=>ctxOpen(where, [{ title:"New Fraymakers Project" }].concat(NEW_KINDS.map(k=>({ label:k[1]+"…", act:()=>homeNewKind(k[0]) })))), 0) }]);
  }
  // (SSF2 has no assists)
  const SSF2_KINDS=NEW_KINDS.filter(k=>k[0]!=="assist");
  function homeNewKind(kind, game){
    if(game==="ssf2"&&!gameNeeded("ssf2")) return;      // (an SSF2 project is built from the game's own files)
    const k=NEW_KINDS.find(x=>x[0]===kind)||NEW_KINDS[0];
    appGuard(()=>appPrompt(game==="ssf2"?"New SSF2 "+k[1]:"New "+k[1], k[2], "Create", name=>{ if(!name.trim()) return; TRAIL.newWait=true; ipcSend("@@trail:new:"+JSON.stringify({ kind:k[0], name:name.trim(), native:game||"fraymakers" })); },
      name=>"ID: "+resourceId(name)));
  }
  // the id a new project's name becomes, as new_project::resource_id makes it: lowercase letters, digits and underscores
  function resourceId(name){
    const id=Array.from(name.trim(), c=>/^[A-Za-z0-9]$/.test(c)?c.toLowerCase():"_").join("").replace(/^_+|_+$/g, "");
    return id||"project";
  }
  window.onTrailNewCancel = function(){ TRAIL.newWait=false; };
  // a project opened from home: the screen changes once the editor has it to show, so the card grows into the editor as it
  // will look, not into an empty one (a slow read goes there anyway, saying it is reading)
  function homeRecent(path){ const d=TRAIL.data; if(d&&d.path===path){ screenGo("trail"); return; } appGuard(()=>{
    const hero=SCREEN_HERO.el; if(hero) hero.classList.add("opening"); trailStatus("reading…"); TRAIL.goOnRead=path;
    clearTimeout(TRAIL.goLate); TRAIL.goLate=setTimeout(()=>trailGoRead(true), 1500); ipcSend("@@trail:reload:"+JSON.stringify({ project:path })); }); }
  function trailGoRead(late){
    if(!TRAIL.goOnRead) return; const path=TRAIL.goOnRead; TRAIL.goOnRead=null; clearTimeout(TRAIL.goLate);
    document.querySelectorAll(".home-card.opening,.opening").forEach(x=>x.classList.remove("opening")); if(late) SCREEN_HERO.el=null; if(late||(TRAIL.data&&TRAIL.data.path===path)) screenGo("trail");
  }
  const HOME={ data:null, find:"" }, HOME_ICONS={ open:"<svg viewBox='0 0 24 24' aria-hidden='true'><path d='M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v1H3zM3 10h18l-2 9H5z'/></svg>", bring:"<svg viewBox='0 0 24 24' aria-hidden='true'><path d='M12 3v11M7 10l5 5 5-5M4 17v2a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-2'/></svg>" };
  window.onHome=function(d){ const had=HOME.thumbs=HOME.thumbs||{}; (d.recent||[]).concat(d.found||[]).forEach(c=>{ if(!c.thumb&&had[c.path]) c.thumb=had[c.path]; else if(c.thumb) had[c.path]=c.thumb; }); HOME.data=d; homeDraw(); trailEmptyDraw(); };
  window.onHomeThumb=function(path, url, wears){   // a card's picture, found after the cards were drawn: recoloured as its base costume wears it, then put on the cards already there
    const put=u=>{ if((HOME.thumbs=HOME.thumbs||{})[path]===u) return; HOME.thumbs[path]=u; const d=HOME.data||{}; (d.recent||[]).concat(d.found||[]).forEach(c=>{ if(c.path===path) c.thumb=u; });
      homeWall(); document.querySelectorAll(".home-card").forEach(el=>{ if(el.dataset.path!==path) return; const art=el.querySelector(".art"); art.querySelectorAll(".mono").forEach(x=>x.remove()); art.style.backgroundImage="url("+u+")"; art.dataset.art=u; homeArt(el.parentNode); }); };
    if(!wears||!wears.length){ put(url); return; }
    if((HOME.raw=HOME.raw||{})[path]===url) return; HOME.raw[path]=url;
    const im=new Image(); im.onload=()=>{ try{ const c=document.createElement("canvas"); c.width=im.naturalWidth; c.height=im.naturalHeight; const x=c.getContext("2d"); x.drawImage(im, 0, 0); const px=x.getImageData(0, 0, c.width, c.height), b=px.data, swap=new Map(), hex=s=>parseInt(String(s).slice(-6), 16);
        wears.forEach(w=>swap.set(hex(w[0]), hex(w[1]))); for(let i=0;i<b.length;i+=4){ if(!b[i+3]) continue; const to=swap.get((b[i]<<16)|(b[i+1]<<8)|b[i+2]); if(to!==undefined){ b[i]=to>>16; b[i+1]=(to>>8)&255; b[i+2]=to&255; } }
        x.putImageData(px, 0, 0); put(c.toDataURL("image/png")); }catch(e){ put(url); } }; im.onerror=()=>put(url); im.src=url;
  };
  function homeAsk(){ const now=Date.now(); if(HOME.asked&&now-HOME.asked<4000) return; HOME.asked=now; ipcSend("@@home:list"); }      // (the app reads every library for the pictures: not again within a few seconds)
  function homeCard(c, here){ const esc=s=>trailEsc(s).replace(/"/g, "&quot;"), name=c.name||String(c.path).split(/[\\/]/).pop().replace(/\.fraytools$/i, "");
    return "<button class='home-card"+(c.path===here?" on":"")+"' data-path=\""+esc(c.path)+"\""+(c.kind?" data-kind=\""+esc(String(c.kind).toLowerCase())+"\"":"")+" title=\""+esc(c.path)+"\" onclick='screenHero(this);homeRecent(this.dataset.path)'><span class='art wait"+(String(c.kind||"").toLowerCase()==="character"&&c.thumb?" posed":"")+"'"+(c.thumb?" data-art=\""+c.thumb+"\" style=\"background-image:url("+c.thumb+")\"":"")+">"+(c.thumb?"":homeMono(name))+"</span>"
      +"<span class='meta'><span class='nm'>"+trailEsc(name)+"</span>"+(c.native?"<span class='kd "+(c.native==="ssf2"?"ssf2":"fm")+"'>"+(c.native==="ssf2"?"SSF2":"<span class='long'>Fraymakers</span><span class='short'>FM</span>")+"</span>":"")+"</span></button>"; }
  function homeMono(name){            // no picture: the name's initials on a tile of its own colour (the same tiles the injections wear)
    let h=0; for(const ch of String(name)) h=(h*31+ch.charCodeAt(0))>>>0; const hue=h%360;
    return "<span class='mono' style='background:linear-gradient(135deg,hsl("+hue+",52%,52%),hsl("+((hue+40)%360)+",48%,34%))'>"+trailEsc(injectionInitials(name))+"</span>"; }
  // A PROJECT'S FIGHTER, PLAYING BY ITSELF: one of its animations (`@@sprite:`, the one it stands in) drawn frame by frame at
  // the game's sixty a second, in its base costume. one request per project; any number of canvases play what came back
  const SPRITE={ got:{}, wait:{} };
  function spriteGet(path, cb){
    if(SPRITE.got[path]!==undefined){ cb(SPRITE.got[path]); return; }
    const w=SPRITE.wait[path]=SPRITE.wait[path]||[]; w.push(cb); if(w.length===1) ipcSend("@@sprite:"+path);
  }
  window.onSprite=function(path, d){
    const done=v=>{ SPRITE.got[path]=v; (SPRITE.wait[path]||[]).forEach(f=>{ try{ f(v); }catch(e){} }); delete SPRITE.wait[path]; };
    if(!d||!d.move||!d.move.total){ done(null); return; }
    const baseIdx=typeof d.baseCostume==="number"?d.baseCostume:0, costumes=Array.isArray(d.costumes)?d.costumes:[], swap=spriteSwap(d.wears, (costumes[baseIdx]||{}).adjust);
    const ids=Object.keys(d.images||{}), imgs={}, rawImgs={}; let left=ids.length; if(!left){ done(null); return; }
    const finish=()=>{
      const b={ x0:1e9, y0:1e9, x1:-1e9, y1:-1e9 }, grow=(x,y)=>{ b.x0=Math.min(b.x0,x); b.y0=Math.min(b.y0,y); b.x1=Math.max(b.x1,x); b.y1=Math.max(b.y1,y); };
      d.move.frames.forEach(fr=>(fr||[]).forEach(i=>{ const sy=d.move.syms[i], im=imgs[sy.img]; if(!im||!im.width) return; const r=sy.rot*Math.PI/180, w=im.width*sy.sx, h=im.height*sy.sy;
        [[0,0],[w,0],[w,h],[0,h]].forEach(q=>grow(sy.x+q[0]*Math.cos(r)-q[1]*Math.sin(r), sy.y+q[0]*Math.sin(r)+q[1]*Math.cos(r))); }));
      const tinted={}; tinted[baseIdx]=imgs;
      done(b.x0<b.x1?{ name:d.name, move:d.move, imgs:imgs, rawImgs:rawImgs, tinted:tinted, costumes:costumes, cur:baseIdx, base:baseIdx, spots:{}, b:b, bgs:d.bgs||null, stats:d.stats||"", fps:+d.fps||60 }:null);
    };
    ids.forEach(id=>{ const im=new Image(); im.onload=()=>{ rawImgs[id]=im; imgs[id]=spriteTint(im, swap); if(--left===0) finish(); }; im.onerror=()=>{ if(--left===0) finish(); }; im.src=d.images[id]; });
  };
  // what a costume turns each stored colour into, as numbers (`[[from, to], ...]` from the project's palette)
  function spriteSwap(wears, adjust){ if(adjust) return palAdjust(adjust); const hex=t=>parseInt(String(t).slice(-6), 16), m=new Map(); (wears||[]).forEach(w=>m.set(hex(w[0]), hex(w[1]))); return m; }
  function spriteTint(im, swap){
    const c=document.createElement("canvas"); c.width=im.naturalWidth; c.height=im.naturalHeight; const x=c.getContext("2d", { willReadFrequently:true }); x.drawImage(im, 0, 0);
    if(!swap.size) return c; try{ const px=x.getImageData(0, 0, c.width, c.height), b=px.data;
      for(let i=0;i<b.length;i+=4){ if(!b[i+3]) continue; const to=swap.get((b[i]<<16)|(b[i+1]<<8)|b[i+2]); if(to!==undefined){ b[i]=to>>16; b[i+1]=(to>>8)&255; b[i+2]=to&255; } }
      x.putImageData(px, 0, 0); }catch(e){} return c;
  }
  // plays on `cv` (sized by its box) until the canvas leaves the page or spriteStop; `still` (or motion turned down) draws its first frame only
  function spritePlay(cv, sp, still){
    spriteStop(cv); if(!cv||!sp) return; const dpr=window.devicePixelRatio||1, W=cv.clientWidth, H=cv.clientHeight; cv._still=!!still;
    // (it plays at the size its box has, and again whenever that changes: a window not laid out yet has none)
    if(!cv._fit&&window.ResizeObserver){ cv._fit=new ResizeObserver(()=>{ if(!cv.isConnected){ cv._fit.disconnect(); return; } if(cv.clientWidth!==cv._w||cv.clientHeight!==cv._h) spritePlay(cv, sp, cv._still); }); cv._fit.observe(cv); }
    cv._w=W; cv._h=H; if(!W||!H) return;
    cv.width=Math.round(W*dpr); cv.height=Math.round(H*dpr); const ctx=cv.getContext("2d");
    const pose=(move, f, Z, ox, oy)=>(move.frames[f%Math.max(1, move.total)]||[]).forEach(i=>{ const s=move.syms[i], im=sp.imgs[s.img]; if(!im) return; const r=s.rot*Math.PI/180, sx=s.sx*Z*dpr, sy=s.sy*Z*dpr;
      ctx.setTransform(sx*Math.cos(r), sx*Math.sin(r), -sy*Math.sin(r), sy*Math.cos(r), (ox+s.x*Z)*dpr, (oy+s.y*Z)*dpr); ctx.globalAlpha=s.alpha==null?1:s.alpha; ctx.drawImage(im, 0, 0); });
    let draw;
    if(sp.bgs){ const sc=spriteScene(sp, W, H); ctx.imageSmoothingEnabled=true; ctx.imageSmoothingQuality="high";
      // (cv._cam: how far the view has panned, in its own pixels; the stage's art moves the whole of it, a background its pan multiplier's share)
      const cam=()=>cv._cam||{ x:0, y:0 };
      draw=f=>{ ctx.setTransform(1,0,0,1,0,0); ctx.clearRect(0, 0, cv.width, cv.height); const c=cam();
        sc.back.forEach(b=>sceneBg(b, f)); pose(sp.move, f, sc.Z, sc.ox+c.x, sc.oy+c.y); sc.front.forEach(b=>sceneBg(b, f)); ctx.globalAlpha=1; };
      // a background holds to the view: its origin at the view's centre (where the camera starts) and its offset, at the view's
      // scale times its own, drawn again each loop across the view where it repeats
      const sceneBg=(b, f)=>{ const c=cam(), z=sc.k*(b.scale||1), bx=W/2+b.dx*sc.k+c.x*(b.mode==="PAN"?b.x:1), by=H/2+b.dy*sc.k+c.y*(b.mode==="PAN"?b.y:1), lx=(b.loopX||(b.mode==="BOUNDS"&&b.w>0?b.w:0))*z, ly=(b.loopY||(b.mode==="BOUNDS"&&b.h>0?b.h:0))*z;
        const span=(o, step, size)=>step>=4?[Math.floor((-o-step)/step), Math.ceil((size-o)/step)]:[0, 0], [i0, i1]=span(bx, lx, W), [j0, j1]=span(by, ly, H);
        for(let i=i0;i<=i1;i++) for(let j=j0;j<=j1;j++) pose(b.move, f, z, bx+i*lx, by+j*ly); };
    } else { const b=sp.b, bw=b.x1-b.x0, bh=b.y1-b.y0;
      let Z=Math.min(W*0.9/bw, H*0.86/bh); if(Z>=2) Z=Math.floor(Z); ctx.imageSmoothingEnabled=Z<1;
      const snap=n=>Math.round(n*dpr)/dpr, ox=snap((W-bw*Z)/2-b.x0*Z), oy=snap(H-H*0.07-b.y1*Z);
      draw=f=>{ ctx.setTransform(1,0,0,1,0,0); ctx.clearRect(0, 0, cv.width, cv.height); pose(sp.move, f, Z, ox, oy); ctx.globalAlpha=1; }; }
    let last=-1; const t0=performance.now(), loop=Math.max(sp.move.total, ...Object.values(sp.bgs||{}).map(m=>m.total||1));
    cv._redraw=()=>draw(Math.max(0, last));      // (a pan of the view draws the frame shown again)
    if(still||!MOTION_OK()){ draw(0); return; }
    // (whether it is on screen comes from an observer: asking the canvas each frame lays the page out again, every frame)
    if(!cv._io&&window.IntersectionObserver){ cv._vis=true; cv._io=new IntersectionObserver(es=>{ cv._vis=es[es.length-1].isIntersecting; }); cv._io.observe(cv); }
    const tick=now=>{ if(!cv.isConnected){ cv._sp=0; if(cv._io){ cv._io.disconnect(); cv._io=null; } return; } if(cv._io&&!cv._vis){ cv._sp=requestAnimationFrame(tick); return; } const f=Math.floor((now-t0)*sp.fps/1000)%loop; if(f!==last){ last=f; draw(f); } cv._sp=requestAnimationFrame(tick); };
    cv._sp=requestAnimationFrame(tick);
  }
  // a stage as the game opens on it, fitted to a W x H box: the game's view (640 x 360 at its closest) covering the box, centred where
  // the camera starts (its camera box's centre, else the stats' start), zoomed out to take in the stage's art as far as the box lets the
  // camera go; the backgrounds its stats list, behind and in front, each with its animation
  function spriteScene(sp, W, H){
    const text=sp.stats||"", num=(key, v)=>{ const m=new RegExp("\\b"+key+"\\s*:\\s*(-?[\\d.]+)").exec(text); return m?parseFloat(m[1]):v; };
    const list=stageBgParse(text).map(b=>Object.assign({}, b, { move:sp.bgs[b.anim] })).filter(b=>b.move&&b.move.total);
    const c=(sp.move.cam||[]).find(r=>r&&r.width&&r.height), vw=640, vh=360, s0=Math.max(0.01, num("minZoomHeight", vh)/vh);
    const cx=c?c.x+c.width/2:num("startX", 0), cy=c?c.y+c.height/2:num("startY", 0), s1=c?Math.max(s0, Math.min(c.width/vw, c.height/vh)):4;
    const b=sp.b, s=Math.min(s1, Math.max(s0, (b.x1-b.x0)*1.08/vw)), k=Math.max(W/vw, H/vh), Z=k/s;
    return { k:k, Z:Z, ox:W/2-cx*Z, oy:H/2-cy*Z, back:list.filter(x=>!x.front), front:list.filter(x=>x.front) };
  }
  // THE APP WEARS THE PROJECT'S COLOURS: the two strongest hues in the pictures of its fighter (or stage scene) light the
  // backdrops, and the glass takes a breath of the first. read from the pictures the card already plays, so any project has them
  const TINT={ path:null, cols:null };
  function tintFrom(path){ if(!path||TINT.path===path) return; TINT.path=path; spriteGet(path, sp=>{ if(TINT.path!==path) return; TINT.cols=sp?tintColours(sp):null; tintApply(); }); }
  function tintColours(sp){
    const bins=[]; for(let i=0;i<24;i++) bins.push({ w:0, r:0, g:0, b:0 });
    Object.values(sp.imgs).forEach(im=>{ const iw=im.width||im.naturalWidth, ih=im.height||im.naturalHeight; if(!iw||!ih) return;
      const w=Math.min(48, iw), h=Math.max(1, Math.round(ih*w/iw)), c=document.createElement("canvas"); c.width=w; c.height=h; const x=c.getContext("2d", { willReadFrequently:true }); x.drawImage(im, 0, 0, w, h);
      let px; try{ px=x.getImageData(0, 0, w, h).data; }catch(e){ return; }
      for(let i=0;i<px.length;i+=4){ if(px[i+3]<200) continue; const r=px[i]/255, g=px[i+1]/255, b=px[i+2]/255, mx=Math.max(r, g, b), mn=Math.min(r, g, b), l=(mx+mn)/2, d=mx-mn;
        if(d<.12||l<.14||l>.9) continue; const sat=d/(1-Math.abs(2*l-1)); let hue=mx===r?((g-b)/d)%6:mx===g?(b-r)/d+2:(r-g)/d+4; hue=(hue*60+360)%360;
        const bin=bins[Math.floor(hue/15)%24], wt=sat*sat; bin.w+=wt; bin.r+=px[i]*wt; bin.g+=px[i+1]*wt; bin.b+=px[i+2]*wt; } });
    const order=bins.map((b, i)=>({ b:b, i:i })).filter(o=>o.b.w>0).sort((p, q)=>q.b.w-p.b.w); if(!order.length) return null;
    const far=order.find(o=>Math.min(Math.abs(o.i-order[0].i), 24-Math.abs(o.i-order[0].i))>=4&&o.b.w>order[0].b.w*0.08)||order[1]||order[0];
    const rgb=o=>[o.b.r/o.b.w, o.b.g/o.b.w, o.b.b/o.b.w].map(v=>Math.round(v)); return [rgb(order[0]), rgb(far)];
  }
  // (on a theme change too: the glass's own tint is the theme's, a tenth of the way to the project's first colour)
  function tintApply(){
    const r=document.documentElement, c=TINT.cols; if(!c){ r.style.removeProperty("--tint-a"); r.style.removeProperty("--tint-b"); return; }
    r.style.setProperty("--tint-a", "rgb("+c[0].join(",")+")"); r.style.setProperty("--tint-b", "rgb("+c[1].join(",")+")");      // (the backdrop takes them; the glass keeps its own colour)
  }
  function spriteStop(cv){ if(cv&&cv._sp){ cancelAnimationFrame(cv._sp); cv._sp=0; } }
  // (a costume's colours, read off its pictures once)
  function spriteCols(sp){ sp.spots=sp.spots||{}; if(!(sp.cur in sp.spots)) sp.spots[sp.cur]=tintColours(sp); return sp.spots[sp.cur]; }
  function cardSpot(card, sp){
    const art=card&&card.querySelector(".art"); if(!art||!sp) return;
    const cols=spriteCols(sp);
    if(cols&&cols[0]) art.style.setProperty("--card-spot", "rgba("+cols[0].join(",")+",0.22)");
    else art.style.removeProperty("--card-spot");
  }
  function cardPickCostume(card, path, idx){
    spriteGet(path, sp=>{
      if(!sp||!sp.costumes||!sp.costumes[idx]) return;
      sp.cur=idx;
      if(!sp.tinted[idx]){ const swap=spriteSwap(sp.costumes[idx].wears, sp.costumes[idx].adjust), next={}; Object.keys(sp.rawImgs||{}).forEach(id=>{ next[id]=spriteTint(sp.rawImgs[id], swap); }); sp.tinted[idx]=next; }      // (each costume tinted once)
      sp.imgs=sp.tinted[idx];
      cardSpot(card, sp);
      TINT.path=path; TINT.cols=spriteCols(sp); tintApply();
      cardCostumes(card, sp);
      card.dataset.keep="1"; cardLive(card, true);      // (the card's still picture wears the base costume, so a picked one stays playing)
    });
  }
  function cardCostumes(card, sp){
    const art=card&&card.querySelector(".art"); if(!art||!sp||!sp.costumes||sp.costumes.length<2) return;
    let box=art.querySelector(".home-dots");
    if(box&&box.dataset.cur===String(sp.cur)) return;
    if(!box){ box=document.createElement("span"); box.className="home-dots"; art.appendChild(box); }
    box.dataset.cur=String(sp.cur);
    const esc=t=>trailEsc(t).replace(/"/g, "&quot;");
    box.innerHTML=sp.costumes.map((c, i)=>"<span class='home-dot"+(i===sp.cur?" on":"")+"' role='button' tabindex='0' title=\""+esc(c.name||"Alt "+(i+1))+"\" style='background:"+esc(c.swatch||"#888")+"' data-i='"+i+"'></span>").join("");
    box.querySelectorAll(".home-dot").forEach(dot=>{
      const pick=ev=>{ ev.stopPropagation(); ev.preventDefault(); cardPickCostume(card, card.dataset.path, +dot.dataset.i); };
      dot.onclick=pick;
      dot.onkeydown=ev=>{ if(ev.key==="Enter"||ev.key===" "){ pick(ev); } };
    });
  }
  // a card's fighter comes alive: the newest one by itself, any other while the pointer is on it. a stage's card shows its scene
  // standing still all along (`still`), and plays it while the pointer is on it
  function cardLive(card, keep, still){
    const art=card&&card.querySelector(".art"); if(!art) return; const had=art.querySelector("canvas.live");
    if(had){ spriteGet(card.dataset.path, sp=>{ if(!sp||!had.isConnected) return; cardSpot(card, sp); cardCostumes(card, sp); if((had._still&&!still&&card.matches(":hover"))||sp.cur!==had._cur){ had._cur=sp.cur; spritePlay(had, sp, still); } }); return; }
    spriteGet(card.dataset.path, sp=>{ if(!sp){ art.classList.remove("wait"); return; } if(!card.isConnected) return; cardSpot(card, sp); cardCostumes(card, sp); if(!keep&&!card.matches(":hover")) return; if(art.querySelector("canvas.live")) return;
      const cv=document.createElement("canvas"); cv.className="live"+(sp.bgs?" scene":""); cv._cur=sp.cur; art.appendChild(cv); art.classList.add("alive"); spritePlay(cv, sp, still); art.classList.remove("wait"); });
  }
  function cardRest(card){ const art=card&&card.querySelector(".art"), cv=art&&art.querySelector("canvas.live"); if(!cv||card.dataset.keep) return;
    if(card.dataset.kind==="stage"||card.dataset.still){ spriteGet(card.dataset.path, sp=>{ if(sp&&cv.isConnected) spritePlay(cv, sp, true); }); return; }
    spriteStop(cv); art.classList.remove("alive"); cv.remove(); }
  function homeScenes(root){ (root||document).querySelectorAll(".home-card[data-kind=stage]").forEach(c=>{ if(!c.dataset.keep) cardLive(c, true, true); }); }
  // a fighter's card: the first frame of the animation it stands in, with a shadow under it, on the colour opposite its own
  function homeCostumes(root){ (root||document).querySelectorAll(".home-cards .home-card:not([data-kind=stage])").forEach(c=>{ spriteGet(c.dataset.path, sp=>{ if(!sp){ const art=c.querySelector(".art"); if(art) art.classList.remove("posed", "wait"); return; } if(c.isConnected){ const small=!!c.closest(".home-cards.small"); cardSpot(c, sp); if(!small) cardCostumes(c, sp); cardBack(c, sp); c.dataset.still="1";
    if(sp.cur!==sp.base){ c.dataset.keep="1"; cardLive(c, true); } else cardLive(c, true, true); } }); }); }
  function cardBack(card, sp){
    const art=card&&card.querySelector(".art"), cols=spriteCols(sp); if(!art) return; art.classList.add("posed"); if(!cols||!cols[0]){ art.style.removeProperty("--card-back"); return; }
    const [r, g, b]=cols[0].map(v=>v/255), mx=Math.max(r, g, b), mn=Math.min(r, g, b), d=mx-mn; let h=0; if(d) h=mx===r?((g-b)/d)%6:mx===g?(b-r)/d+2:(r-g)/d+4;
    art.style.setProperty("--card-back", String(Math.round((h*60+540)%360))); }
  document.addEventListener("pointerover", e=>{ const c=e.target.closest&&e.target.closest(".home-card"); if(c&&!c.contains(e.relatedTarget)) cardLive(c, false); });
  document.addEventListener("pointerout", e=>{ const c=e.target.closest&&e.target.closest(".home-card"); if(c&&!c.contains(e.relatedTarget)) cardRest(c); });
  function homeArt(root){             // each card's picture at a size that suits it: one row of art fills the card's height, a taller sheet shows its first row larger
    root.querySelectorAll(".home-card .art[data-art]").forEach(el=>{ const im=new Image(); im.onload=()=>{ const H=el.clientHeight||100, w=im.naturalWidth, h=im.naturalHeight, k=h<=150?H*0.84/h:Math.max(1, H*0.84/110);
      el.style.backgroundSize=Math.round(w*k)+"px "+Math.round(h*k)+"px"; el.style.backgroundPosition=h<=150?"14px center":"12px 10px"; }; im.src=el.dataset.art; el.removeAttribute("data-art"); });
  }
  function homeCards(){               // the projects opened lately (as the app read them, or just their names until it has), and the other ones in the projects folder
    const d=HOME.data||{}, here=TRAIL.data&&TRAIL.data.path, known={}; (d.recent||[]).concat(d.found||[]).forEach(c=>{ known[c.path]=c; });
    const order=(here?[here]:[]).concat(recentList().filter(x=>x!==here)), recent=order.map(p=>known[p]||(HOME.data&&p!==here?null:{ path:p })).filter(Boolean);
    return { here:here, recent:recent, found:d.found||[], rest:(d.found||[]).filter(f=>!recent.some(r=>r.path===f.path)) };
  }
  // the cards under Projects: the ones not already under Recent, or every one that matches a search
  function homeListed(c){ const want=HOME.find.trim().toLowerCase(); return want?c.found.filter(x=>String(x.name||"").toLowerCase().indexOf(want)>=0):c.rest; }
  function homeDraw(){
    const box=$("home-main"); if(!box) return; const c=homeCards();
    $("home-hero").classList.toggle("alone", !c.recent.length&&!c.found.length);
    let h=""; if(c.recent.length) h+="<div class='home-head'><h2>Recent</h2></div><div class='home-cards'>"+c.recent.map(x=>homeCard(x, c.here)).join("")+"</div>";
    if(c.rest.length||HOME.find) h+="<div class='home-head'><h2>Projects</h2><input class='l-input home-find' id='home-find' placeholder='Search' spellcheck='false' value=\""+trailEsc(HOME.find).replace(/"/g, "&quot;")+"\" oninput='HOME.find=this.value;homeFound()'></div><div class='home-cards small' id='home-found'>"+homeListed(c).map(x=>homeCard(x, c.here)).join("")+"</div>";
    box.innerHTML=h; homeArt(box); homeWall(); homeScenes(box); homeCostumes(box); homeStage(c); tintFrom(c.here||(c.recent[0]||c.found[0]||{}).path); { const first=c.recent.length&&box.querySelector(".home-cards .home-card"); if(first){ first.dataset.keep="1"; cardLive(first, true); } } if(!HOME.risen&&(c.recent.length||c.found.length)){ HOME.risen=true; stagger(box, ".home-card", 16); }
  }
  // the top of home: the newest stage in the library playing behind the name, the newest fighter idling large in front
  // of it, and the project opened last a press away. a library with neither keeps the wall of pictures
  function homeStage(c){
    const hero=$("home-hero"); if(!hero) return; const all=c.recent.concat(c.found), kind=k=>x=>String(x.kind||"").toLowerCase()===k;
    const fighter=all.find(kind("character")), stage=all.find(kind("stage")), last=c.recent[0];
    let st=hero.querySelector(".hh-stage"), fi=hero.querySelector(".hh-fighter"), now=hero.querySelector(".hh-now");
    if(!st){ st=document.createElement("div"); st.className="hh-stage"; st.setAttribute("aria-hidden", "true"); st.innerHTML="<canvas></canvas>"; hero.insertBefore(st, hero.firstChild);
      fi=document.createElement("div"); fi.className="hh-fighter"; fi.setAttribute("aria-hidden", "true"); fi.innerHTML="<i class='sh'></i><canvas></canvas>"; hero.appendChild(fi);
      now=document.createElement("div"); now.className="hh-now"; hero.querySelector(".home-title").appendChild(now);
      // (scrolled, the stage is a camera panning: its art moves slower than the page, each background by its own pan
      // multiplier, and the fighter stands on the stage as it goes)
      const scr=$("screen-home"); if(scr) scr.addEventListener("scroll", ()=>{ if(HOME.camQ) return; HOME.camQ=requestAnimationFrame(()=>{ HOME.camQ=0; homeCam(); }); }, { passive:true });
      if(window.ResizeObserver) new ResizeObserver(()=>homeGrid()).observe(hero); }
    const show=(box, path, cls)=>{ if(box.dataset.path===(path||"")) return; box.dataset.path=path||""; hero.classList.remove(cls); if(!path){ homeGrid(); return; }
      spriteGet(path, sp=>{ if(!sp||box.dataset.path!==path) return; spritePlay(box.querySelector("canvas"), sp); hero.classList.add(cls); homeGrid(); homeCam(); }); };
    show(st, stage&&stage.path, "staged"); show(fi, fighter&&fighter.path, "fronted"); homeGrid();
    if(last&&last.path){ const nm=last.name||String(last.path).split(/[\\/]/).pop().replace(/\.fraytools$/i, "");
      now.innerHTML="<span>Last opened <b></b></span><button class='home-pill primary'>Continue</button>"; now.querySelector("b").textContent=nm;
      now.querySelector("button").onclick=()=>{ screenHero(fi.querySelector("canvas")); homeRecent(last.path); }; now.style.display=""; }
    else now.style.display="none";
  }
  // how far the hero's camera has panned for the page's scroll, in the hero's pixels (whole device pixels: the fighter is pixel art)
  function homeCamY(){ const scr=$("screen-home"), k=MOTION_OK()?0.35:0; return scr?Math.round(scr.scrollTop*k*devicePixelRatio)/devicePixelRatio:0; }
  function homeCam(){
    const hero=$("home-hero"); if(!hero) return; const y=homeCamY(), cv=hero.querySelector(".hh-stage canvas"), fi=hero.querySelector(".hh-fighter");
    if(cv&&hero.classList.contains("staged")){ cv._cam={ x:0, y:y }; if(cv._redraw) cv._redraw(); }
    if(fi) fi.style.translate=y?"0 "+y+"px":"";
    if(!hero.classList.contains("staged")) homeGrid();
  }
  // a hero with no stage stands its fighter on the draft grid, its origin under the fighter's feet
  function homeGrid(){
    const hero=$("home-hero"), st=hero&&hero.querySelector(".hh-stage"), cv=st&&st.querySelector("canvas"); if(!cv) return;
    const on=hero.classList.contains("fronted")&&!hero.classList.contains("staged"); hero.classList.toggle("gridded", on); if(!on){ cv._gridded=false; return; }
    if(hero.classList.contains("staged")) return; spriteStop(cv);
    const dpr=window.devicePixelRatio||1, W=cv.clientWidth, H=cv.clientHeight; if(!W||!H) return; cv.width=Math.round(W*dpr); cv.height=Math.round(H*dpr); cv._gridded=true;
    const ctx=cv.getContext("2d"); ctx.setTransform(dpr, 0, 0, dpr, 0, 0); ctx.clearRect(0, 0, W, H);
    // (the fighter's box as drawn, its scroll included, so the grid moves with it)
    const fi=hero.querySelector(".hh-fighter"), sr=cv.getBoundingClientRect(), fr=fi.getBoundingClientRect();
    const ox=fr.left+fr.width/2-sr.left, oy=fr.bottom-fr.height*0.07-sr.top;
    trailGrid(ctx, { x0:-ox, x1:W-ox, y0:-oy, y1:H-oy }, 1, 0, 0, W, H);
  }
  // the wall behind the name: the projects' own art in lanes that drift past each other. built once the pictures are in, and again only when there are more of them
  function homeWall(){               // (up as soon as ten pictures are in, then once more when the rest have stopped arriving)
    const n=Object.keys(HOME.thumbs||{}).length; if(!n) return; if(!HOME.walled&&n>=10) homeWallBuild(); clearTimeout(HOME.wallT); HOME.wallT=setTimeout(homeWallBuild, 700);
  }
  function homeWallBuild(){
    const box=$("home-wall"); if(!box) return; const urls=Object.keys(HOME.thumbs||{}).sort().map(k=>HOME.thumbs[k]); if(!urls.length||HOME.walled===urls.length) return; HOME.walled=urls.length;
    const lanes=6, rows=[]; for(let i=0;i<lanes;i++) rows.push([]); urls.forEach((u, i)=>rows[i%lanes].push(u));
    box.innerHTML=rows.map((r, i)=>{ let list=r.length?r:urls.slice(0, 3); while(list.length<8) list=list.concat(list); const off=list.slice(i%list.length).concat(list.slice(0, i%list.length)), imgs=off.map(u=>"<img src=\""+u+"\" alt=''>").join(""); return "<div class='lane'>"+imgs+imgs+"</div>"; }).join("");
    box.classList.add("on");
  }
  function homeFound(){ const box=$("home-found"); if(!box) return; const c=homeCards(); box.innerHTML=homeListed(c).map(x=>homeCard(x, c.here)).join(""); homeArt(box); homeScenes(box); homeCostumes(box); }
  function trailEmptyDraw(){          // the editor with no project open says how to get one in
    const box=$("trail-empty"); if(!box) return; const none=!TRAIL.data; box.classList.toggle("show", none); $("screen-trail").classList.toggle("no-proj", none); { const on=$("screen-trail").classList.contains("active"), acts=$("app-acts"), view=$("trail-view"); if(on&&acts) acts.style.display=none?"none":""; if(view) view.style.display=none?"none":""; } if(!none){ box.innerHTML=""; return; }
    const c=homeCards(), list=(c.recent.length?c.recent:c.found).slice(0, 8);
    box.innerHTML="<div class='inner'><div class='home-mark tv-empty-mark'>"+HOME_ICONS.open+"</div><div class='home-go'><button class='home-pill primary' onclick=\"openAsk()\">"+HOME_ICONS.open+"Open Project…</button>"
      +"<button class='home-pill' onclick=\"screenGo('convert')\">"+HOME_ICONS.bring+"Convert SSF2 → FM</button></div>"+(list.length?"<div class='home-head'><h2>Recent</h2></div><div class='home-cards small'>"+list.map(x=>homeCard(x, null)).join("")+"</div>":"")+"</div>"; homeArt(box); homeScenes(box); homeCostumes(box);
  }
  // the game's own picture on the editor's stage: on macOS the game shares its frames and the app lays them under the page; on
  // Windows the game's own window lies over the page, and is shown as captured while a menu, a dialog or glass lies over it
  const GAMEVIEW={ can:/Mac|Win|Linux/.test(navigator.platform||navigator.userAgent||""), mac:/Mac/.test(navigator.platform||navigator.userAgent||""), live:false };
  function gameViewSync(){
    if(PEER.pane) return;      // (a panel in its own window holds no stage: only the main window places the game)
    const cover=!GAMEVIEW.mac&&(GAMEVIEW.glass||!!document.querySelector(".overlay.show, #ask, #ctx"));
    let want=null; if(TRAIL.liveOn&&(TRAIL.liveState==="ready"||TRAIL.retuned)&&TRAIL.data&&$("screen-trail").classList.contains("active")) want=stageLiveRect();
    if(want&&cover) want=Object.assign({}, want, { cover:true }); if(!want||!cover) gameCoverDraw(null);
    document.body.classList.toggle("holed", GAMEVIEW.mac&&!!want); document.documentElement.classList.toggle("holed", GAMEVIEW.mac&&!!want);
    if(want&&GAMEVIEW.melt&&!GAMEVIEW.melt.on) want.melt=true;
    const at=want?JSON.stringify(want):"off"; if(GAMEVIEW.sent===at) return; GAMEVIEW.sent=at; ipcSend("@@game:view:"+at);
  }
  window.onGameView=function(live, grid){ GAMEVIEW.live=!!live; if(live&&grid!==undefined) meltRun(grid); };
  // DRAFT INTO LIVE. the drawing stays on the stage, blurred, while the game starts. once the game's picture is under the page, the
  // drawing moves onto where the game stands the fighter as it fades (`grid`: where the game's own grid shows, as the app
  // read it from the frame: its middle and floor on the page and how big one of its units is; null fades it where it is)
  function meltTake(){
    const cv=$("trail-stage"); meltDrop(); if(!GAMEVIEW.mac||!MOTION_OK()||!cv||!cv.width||!TRAIL.drawn) return;
    const m=document.createElement("canvas"); m.className="stage-melt"; m.width=cv.width; m.height=cv.height; m.getContext("2d").drawImage(cv, 0, 0); cv.after(m); GAMEVIEW.melt={ el:m, at:TRAIL.drawn };
  }
  function meltDrop(){ const m=GAMEVIEW.melt; GAMEVIEW.melt=null; if(m) m.el.remove(); }
  // the page's transform that puts something drawn round `at` (its origin and size on the stage) where the game's first fighter stands
  function meltTo(at, grid){
    const r=$("trail-stage").getBoundingClientRect(), x=grid.x-r.left+LIVE_STAND[TRAIL.liveGame==="ssf2"?"ssf2":"fm"]*grid.unit, y=grid.y-r.top;
    return { origin:at.x+"px "+at.y+"px", to:"translate("+(x-at.x).toFixed(2)+"px,"+(y-at.y).toFixed(2)+"px) scale("+(grid.unit/at.z).toFixed(4)+")" };
  }
  const LIVE_STAND={ fm:-30, ssf2:-23 };      // (where Live's first fighter stands, in the game's units from the middle)
  function meltRun(grid){
    const m=GAMEVIEW.melt; if(!m||m.on) return; m.on=true; GAMEVIEW.grid=grid; if(document.hidden){ meltDrop(); return; } let to="none"; if(grid){ const t=meltTo(m.at, grid); m.el.style.transformOrigin=t.origin; to=t.to; }
    const a=m.el.animate([{ transform:"none", opacity:1, filter:"blur(12px)" }, { opacity:1, filter:"blur(0)", offset:0.35 }, { transform:to, opacity:0, filter:"blur(0)" }], { duration:520, easing:"cubic-bezier(.3,.7,.2,1)", fill:"forwards" });
    a.onfinish=a.oncancel=()=>{ if(GAMEVIEW.melt===m) GAMEVIEW.melt=null; m.el.remove(); };
  }
  // and back: the drawing comes from where the game had the fighter
  function meltBack(){
    const g=GAMEVIEW.grid, cv=$("trail-stage"), at=TRAIL.drawn; GAMEVIEW.grid=null; meltDrop(); if(!g||!at||!cv||!MOTION_OK()||document.hidden) return; const t=meltTo(at, g); cv.style.transformOrigin=t.origin;
    cv.animate([{ transform:t.to, opacity:.25 }, { transform:"none", opacity:1 }], { duration:360, easing:"cubic-bezier(.3,.7,.2,1)" }).onfinish=()=>{ cv.style.transformOrigin=""; };
  }
  if(GAMEVIEW.can){ window.addEventListener("resize", ()=>{ if(GAMEVIEW.rsz) return; GAMEVIEW.rsz=requestAnimationFrame(()=>{ GAMEVIEW.rsz=0; gameViewSync(); }); }); setInterval(()=>{ if(TRAIL.liveOn&&TRAIL.liveState==="ready"){ const k=TRAIL.liveKind||"character"; if(k==="music"&&TRAIL.fileSel&&TRAIL.fileSel!==TRAIL.liveFile&&/\.(ogg|wav|mp3)$/i.test(TRAIL.fileSel)){ TRAIL.retuned=true; trailLiveGo(); } } if(!GAMEVIEW.mac&&!GAMEVIEW.live&&TRAIL.liveOn&&TRAIL.liveState==="ready") GAMEVIEW.sent=null; if(TRAIL.liveOn||GAMEVIEW.sent&&GAMEVIEW.sent!=="off") gameViewSync(); }, 500); }
  if(GAMEVIEW.can) setTimeout(()=>{ const b=$("trail-src-live"); if(b) b.style.display=""; }, 0);
  function libDelete(path){ const d=TRAIL.data; if(!d) return; TRAIL.refsFor=path; ipcSend("@@trail:fileop:"+JSON.stringify({ project:d.path, op:{ op:"refs", path:path } })); }
  window.onTrailRefs = function(path, n){ if(TRAIL.refsFor!==path) return; TRAIL.refsFor=null;
    appAsk("Delete "+path.split("/").pop()+"?", (n?"It is used in "+n+" place"+(n>1?"s":"")+" in this project. ":"")+"It moves to the project's .peptide-trash folder.", [{ label:"Cancel", quiet:true }, { label:"Delete", primary:true, act:()=>libOp({ op:"delete", path:path }) }]); };
  function appGuard(then, onCancel){
    if(!appDirty()){ then(); return; }
    appAsk("Save your changes?", "This project has changes that are not saved yet.", [{ label:"Cancel", quiet:true, cancel:true }, { label:"Don't Save", act:()=>{ appDiscardEdits(); then(); } }, { label:"Save", primary:true, act:()=>{ TRAIL.afterSave=then; TRAIL.afterSaveFail=onCancel||null; trailSaveAll(false); } }], onCancel);
  }
  // part of the app crashed: said once, with the log a step away (what it was doing will not finish)
  window.onAppCrash = function(said){ if(window.__crashSaid) return; window.__crashSaid=true;
    appAsk("Something Went Wrong", "Part of Peptide stopped working. Save your work and restart.", [{ label:"Show Log", quiet:true, act:()=>ipcSend("@@app:show-log") }, { label:"OK", primary:true }]); };
  window.onAppClose = function(){ appGuard(()=>ipcSend("@@app:quit"), ()=>ipcSend("@@app:cancel-close")); };
  // Save and Export have keys: Cmd+S and Cmd+E on a Mac, Ctrl+S and Ctrl+E elsewhere (on a Mac the app's File menu holds them too)
  const APP_MAC=/Mac|iPhone|iPad/.test(navigator.platform||navigator.userAgent||"");
  document.querySelectorAll(".app-key").forEach(k=>{ k.textContent=(APP_MAC?"⌘":"Ctrl+")+k.dataset.key; });
  $("trail-save").title="Save ("+(APP_MAC?"⌘S":"Ctrl+S")+")";
  $("trail-export").title="Export ("+(APP_MAC?"⌘E":"Ctrl+E")+")";
  window.addEventListener("keydown", e=>{
    // (quick export is Control and Enter on every system, a Mac too, with or without Shift, as it is in FrayTools)
    if(e.key==="Enter"&&e.ctrlKey&&!e.metaKey&&!e.altKey&&$("screen-trail").classList.contains("active")&&!$("ask")){ e.preventDefault(); e.stopPropagation(); if(!e.repeat) appAct("quick"); return; }
    if(!(APP_MAC?e.metaKey:e.ctrlKey)||e.altKey||e.shiftKey) return; const k=String(e.key||"").toLowerCase(); if(k!=="s"&&k!=="e"&&k!=="f") return;
    if(!$("screen-trail").classList.contains("active")) return;
    if(k==="f"){ if(!TRAIL.codeOn||!peerOwns("script")||$("hx-ed").style.display==="none") return; e.preventDefault(); hxFindOpen(); return; }
    e.preventDefault(); appAct(k==="s"?"save":"export"); }, true);
  // the editor's bar carries File and Edit menus where the system's menu bar does not
  if(APP_MAC) document.querySelectorAll(".app-menu").forEach(b=>{ b.style.display="none"; });
  // on Windows and Linux the system shows the same menus under the title bar: they are told to it as they change, and
  // its choices come back by id. the editor's own buttons stay until the app says its bar is up
  const APP_MENUS={ acts:{}, said:"", up:false };
  function appMenuTell(){
    if(APP_MAC||PEER.pane) return; const acts={}, s=dkState(), trail=$("screen-trail").classList.contains("active");
    const rows=(key, items)=>({ key:key, items:items.map((x, i)=>{ if(x.sep) return { sep:true }; if(!x.act) return { label:x.title||x.label }; const id=key+":"+i; acts[id]=x.act; return { id:id, label:x.label, hint:x.hint, off:!!x.off, on:x.on }; }) });
    const view=trail?Object.keys(DK.panes).map(id=>({ label:DK.panes[id], on:!s.hidden[id], act:()=>dkToggle(id) })).concat([{ sep:1 }, { label:"Reset Panel Layout", act:()=>dkReset() }]):[{ label:"No Panels" }];
    const said=JSON.stringify([rows("file", appMenuItems("file")), rows("edit", [{ label:"Undo", hint:"Ctrl+Z", act:()=>histKey(false) }, { label:"Redo", hint:"Ctrl+Y", act:()=>histKey(true) }]), rows("view", view)]);
    APP_MENUS.acts=acts; if(said===APP_MENUS.said) return; APP_MENUS.said=said; ipcSend("@@app:menus:"+said);
  }
  window.appMenuPick=function(id){ const act=APP_MENUS.acts[id]; if(act) act(); appMenuTell(); };
  window.appMenuNative=function(){ APP_MENUS.up=true; document.querySelectorAll(".app-menu").forEach(b=>{ b.style.display="none"; }); APP_MENUS.said=""; appMenuTell(); };
  setTimeout(appMenuTell, 0);
  function appMenu(el, which){ const r=el.getBoundingClientRect(), items=appMenuItems(which); setTimeout(()=>ctxOpen({ clientX:r.left, clientY:r.bottom+4 }, items), 0); }
  function tbMore(el){ const r=el.getBoundingClientRect(), view=trailViewItems(), stage=dkCompactMode()?view.slice(view.findIndex(x=>x&&x.title==="Stage")):view;
    const small=$("trail-save").offsetParent===null&&$("app-acts").offsetParent!==null&&!dkCompactMode(), edits=small?[{ label:"Redo", ic:"redo", off:$("hist-redo").disabled, act:()=>histRedo() }, { sep:1 }]:[];
    const ph=dkCompactMode()?[{ label:"Undo", ic:"undo", off:$("hist-undo").disabled, act:()=>histUndo() }, { label:"Redo", ic:"redo", off:$("hist-redo").disabled, act:()=>histRedo() }, { sep:1 }, { label:"Animations and Files", ic:"list", act:()=>dkCompactOpen("animations") }, { label:"Properties", ic:"props", act:()=>dkCompactOpen("props") }, { label:"Script", ic:"code", act:()=>paneMax("script", true) },
        { label:"Palette", ic:"palette", act:()=>paneMax("palette", true) }, { label:"Console", ic:"console", act:()=>paneMax("console", true) }, { sep:1 }]:[];
    setTimeout(()=>ctxOpen({ clientX:r.right, clientY:r.bottom+4 }, edits.concat(ph, [{ title:"View" }, { label:"Every Frame", ic:"tiles", on:!!TRAIL.tiles, act:()=>trailToggleTiles() }, { sep:1 }].concat(stage, [{ sep:1 }, { title:"File" }], appMenuItems("file")))), 0); }
  function appMenuItems(which){
    const was=document.activeElement, back=fn=>()=>{ if(was&&was.focus&&was!==document.body) was.focus(); fn(); }, has=!!TRAIL.data;
    const recents=recentList().filter(p=>!has||p!==TRAIL.data.path).slice(0, 5);
    const openRecent=recents.length?[{ sep:1 }, { title:"Recent Projects" }].concat(recents.map(p=>({ label:String(p).split(/[\\/]/).pop().replace(/\.fraytools$/i, ""), act:()=>appGuard(()=>homeRecent(p)) }))):[];
    return which==="file"?[{ label:"Open Project…", ic:"open", act:()=>openAsk() }, { label:"New Project…", ic:"plus", act:()=>homeNew() }].concat(openRecent, [{ sep:1 }, { label:"Save", ic:"save", hint:"Ctrl+S", off:!has, act:()=>appAct("save") }, { label:"Export", ic:"export", hint:"Ctrl+E", off:!has, act:()=>appAct("export") }, { label:"Quick Export", hint:"Ctrl+Enter", off:!has, act:()=>appAct("quick") },
        { label:"Publish", ic:"publish", off:!has, act:()=>appGuard(()=>runPack(TRAIL.data.path)) }, ].concat(has&&TRAIL.data.native==="ssf2"?[{ label:"Convert to Fraymakers", act:()=>appGuard(()=>{ const p=TRAIL.data.path, name=String(p).split(/[\\/]/).pop().replace(/\.fraytools$/i, "");
          CONV_OPEN={ path:p, name:name, output:String(p).replace(/[\\/][^\\/]+[\\/][^\\/]+$/, "") }; doConvert(false); }) }]:[], [{ sep:1 }, { label:"Project Settings…", ic:"project", off:!has, act:()=>projOpen() }, { label:"Validate Project", off:!has, act:()=>projectValidate() }, { label:"Reload", ic:"reload", off:!has, act:()=>appGuard(trailReload) }, { sep:1 }, { label:"Injections…", ic:"inject", act:()=>openInjectionsModal() }, { label:"Settings…", ic:"settings", act:()=>openSetupModal() }, { label:"Show Log", act:()=>ipcSend("@@app:show-log") }, { label:"About Peptide", act:()=>aboutShow(true) }]))
      :[{ label:"Undo", ic:"undo", hint:"Ctrl+Z", act:back(()=>histKey(false)) }, { label:"Redo", ic:"redo", hint:"Ctrl+Y", act:back(()=>histKey(true)) }];
  }
  function appAct(what){ if(!$("screen-trail").classList.contains("active")||!TRAIL.data||(what==="quick"&&$("ask"))) return; trailCodeFlush(); trailSaveAll(what==="quick"?"quick":what==="export"); }
  function trailLive(respawn, quiet){ const now=trailNow(); if(!now||!now.move) return; ipcSend("@@trail:live:"+JSON.stringify({ id:now.move.entityId, animation:now.move.name, respawn:!!respawn, quiet:!!quiet })); }
  // the entities' unsaved changes, as Save writes them: colours, layers made, moved or taken off, and fields set
  function edEntityBatch(){
    const d=TRAIL.data, batch=[]; if(!d) return batch;
    Object.keys(ED.tops||{}).forEach(stem=>{ batch.push({ entity:stem, top:{ paletteMap:ED.tops[stem] } }); });
    Object.keys(ED.shapes).forEach(k=>{ const m=d.moves[ED.shapes[k]]; if(m) batch.push({ entity:m.entity, shape:{ animation:m.name, layers:m.layers } }); });
    Object.keys(ED.ops).forEach(k=>{ const o=ED.ops[k], set={}, m=d.moves[o.move]; if(m&&!edFind(m, o.list, o.id).length) return; set[o.field]=o.value; batch.push({ entity:o.entity, list:o.list, id:o.id, set:set }); });
    return batch;
  }
  // does an unsaved change reach past the boxes (which go to the game as they are) into what the game draws?
  function edUnsavedDraws(){
    const d=TRAIL.data; if(!d) return false;
    if(Object.keys(ED.tops||{}).length) return true;
    const art=layers=>JSON.stringify((layers||[]).filter(l=>l.type!=="COLLISION_BOX"));
    if(Object.keys(ED.shapes).some(k=>{ const m=d.moves[ED.shapes[k]]; return m&&art(m.layers)!==art(JSON.parse(ED.orig[k]||"[]")); })) return true;
    return Object.keys(ED.ops).some(k=>{ const o=ED.ops[k], m=d.moves[o.move]; if(!m) return false;
      return !(m.layers||[]).some(l=>l.type==="COLLISION_BOX"&&(l.id===o.id||l.keyframes.some(q=>q.id===o.id||(q.symbol&&q.symbol.$id===o.id)))); });
  }
  // everything not saved yet, as Save writes it. `typed`: what is being typed in a script's box is in it too
  function trailBatch(typed){
    const d=TRAIL.data, batch=[]; if(!d) return batch; const edits=typed?Object.assign({}, TRAIL.edits, { [typed.key]:typed.text }):TRAIL.edits;
    Object.keys(edits).forEach(k=>{
      const text=edits[k];
      if(k.indexOf("entry:")===0){ const e=d.entries[+k.slice(6)]; if(!e||(e.added&&text==="")) return; batch.push(e.added?{ add:text }:text===""?{ remove:e.text }:{ old:e.text, new:text }); }
      else if(k==="looks") batch.push({ looks:text||"[]", was:d.looks||"[]" });
      else if(k==="defaults") batch.push({ defaults:text||"{}", was:d.defaultsText||"" });
      else batch.push({ file:k.indexOf("file:")===0?k.slice(5):(d.run.paths||{})[k.slice(4)], text:text });
    });
    return batch.concat(edEntityBatch());
  }
  // (`andExport`: "quick" for one that goes to every publish folder without a question)
  function trailSaveAll(andExport){
    const d=TRAIL.data; if(!d) return; trailCodeFlush();
    if(PEER.pane){ peerTell(); peerCall("main", "trailSaveAll", [andExport||false]); return; }      // (the main window saves: it holds what every window has unsaved)
    if(TRAIL.saving){ const was=TRAIL.saveAgain; TRAIL.saveAgain=andExport==="quick"||was==="quick"?"quick":andExport||was==="export"?"export":"save"; return; }      // (another, once the one running lands)
    const batch=trailBatch();
    if(!batch.length&&!andExport){ const then=TRAIL.afterSave; TRAIL.afterSave=TRAIL.afterSaveFail=null; trailStatus("Nothing to save"); if(then) then(); return; }      // (nothing to write: what waited on the save goes on)
    TRAIL.saving="all"; TRAIL.liveAfter=andExport||false; trailStatus(andExport?"exporting…":"saving…");
    // (each file these edits were made over, with the stamp it had: a field something else changed since is asked about whatever its file's)
    const read={}, held=editsHeld(); batch.forEach(b=>{ if(b.entity) held[edEntPath(b.entity)]=1; }); Object.keys(held).forEach(p=>{ if(TRAIL.stamps[p]!==undefined) read[p]=TRAIL.stamps[p]; });
    Object.keys(ED.ops).forEach(k=>{ const p=edEntPath(ED.ops[k].entity); if(ED.ops[k].clash&&read[p]!==undefined) read[p]="changed"; });
    const copy=v=>JSON.parse(JSON.stringify(v||{})), disk={}, pals={}; Object.keys(TRAIL.edits).forEach(k=>{ if(k.indexOf("entry:")!==0) disk[k]=k.indexOf("file:")===0?TRAIL.docs[k.slice(5)]:k==="looks"||k==="defaults"?trailCodeOnDisk(k):d.run.objects[k.slice(4)]; });
    Object.keys(ED.tops||{}).forEach(k=>{ const w=((d.entities||[]).find(e=>e.file===k)||{}).palette||{}; pals[k]=w.collection||w.map?{ paletteCollection:w.collection, paletteMap:w.map }:{}; });
    // what the save goes with, so its answer clears that and no more
    TRAIL.sent=!batch.length?null:{ edits:copy(TRAIL.edits), ops:copy(ED.ops), shapes:edShapesNow(), orig:Object.assign({}, ED.orig), tops:copy(ED.tops), disk:disk, pals:pals, entries:d.entries.map(e=>({ text:e.text, move:e.move, added:e.added })), paths:Object.keys(read), force:!!TRAIL.forceSave };
    const ask={ project:d.path, also:TRAIL.also, export:!!andExport, everywhere:andExport==="quick", read:read, force:!!TRAIL.forceSave, have:picHave() }; if(batch.length) ask.batch=batch; TRAIL.forceSave=false;
    ipcSend((batch.length?"@@trail:save:":"@@trail:export:")+JSON.stringify(ask));
  }
  // what is being looked at: a listed trail (its entry and move), or an animation with no trail listed
  function trailNow(){
    const d=TRAIL.data; if(!d) return null; const e0=TRAIL.anim?null:(d.entries||[])[TRAIL.entry], entry=e0&&!entryGone(TRAIL.entry)?e0:null, name=TRAIL.anim||(e0&&e0.move)||null;
    return { entry:entry, name:name, move:name?d.moves[name]:null };
  }
  function trailPick(i, boxes){ ED.sel={ kind:"trail", entry:i, boxes:!!boxes }; TRAIL.entry=i; TRAIL.anim=null; TRAIL.frame=1; trailCodeFill(); trailDraw(); }
  // any animation: one with a trail listed opens that trail; another is read from the project (once) and shown as it is
  function trailPickAnim(name){ edOpenAnim(TRAIL.home, name); }
  function trailSwitch(id, on){ const e=$(id); if(e) e.classList.toggle("on", !!on); }      // (a lit icon shows what is so, however it came to be)
  function trailToggleTiles(){
    TRAIL.tiles=!TRAIL.tiles; trailSwitch("trail-tiles", TRAIL.tiles); $("trail-scroll").style.display=TRAIL.tiles?"":"none";
    $("trail-zoom-in").style.display=$("trail-zoom-out").style.display=TRAIL.tiles?"":"none"; trailDraw();
  }
  // an eye on a lane: a kind of box, or the trail itself, shown or not
  function trailEye(what){ if(what==="trail"){ trailToggleRun(); return; } TRAIL.hidden[what]=!TRAIL.hidden[what]; trailLanes(); trailStage(); }
  // who shows the open animation: this page (Draft), or the game playing it for real over and over with its physics on, a
  // second fighter stood in front to be hit (Live: the game's own picture, laid over the stage)
  function liveLoadShow(on, title, sub){
    const card=$("trail-live-load"), st=document.querySelector(".tv-stage");
    if(card){ card.hidden=!on; if(title!==undefined) $("trail-live-load-title").textContent=title; if(sub!==undefined) $("trail-live-load-sub").textContent=sub; }
    if(st) st.classList.toggle("live-loading", !!on);
    // (the card itself rides over the panels. the game is told what size it is wanted at before it shows)
    if(on&&GAMEVIEW.mac&&TRAIL.liveGame==="ssf2"){ const at=stageLiveRect(); if(at) ipcSend("@@game:fit:"+JSON.stringify({ w:at.w, h:at.h, scale:devicePixelRatio })); }
    const c=document.querySelector(".stage-load-card"); if(!c) return;
    if(on){ if(c.parentNode!==document.body){ c._home=c.parentNode; document.body.appendChild(c); } c.classList.add("over"); liveLoadPlace(); }
    else if(c._home){ c.classList.remove("over"); c._home.appendChild(c); c._home=null; }
  }
  function liveLoadPlace(){      // (low in the part of the stage the panels leave, clear of where the fighter is drawn)
    const c=document.querySelector(".stage-load-card.over"), st=document.querySelector(".tv-stage"); if(!c||!st) return; const r=st.getBoundingClientRect();
    const k=stageClear(); c.style.left=Math.round((r.left+k.l+r.right-k.r)/2)+"px"; c.style.top=Math.round(r.bottom-k.b-52)+"px";
  }
  window.addEventListener("resize", liveLoadPlace);
  function trailSource(mode){
    if(mode==="live"){ if(!GAMEVIEW.can||TRAIL.liveOn||!gameNeeded(TRAIL.liveGame)) return; TRAIL.liveOn=true; TRAIL.liveState="loading"; trailSegs(); trailLiveGo(); trailStage(); return; }
    if(TRAIL.liveOn){ TRAIL.liveOn=false; TRAIL.liveState="off"; LIVE.owed=false; liveOwed(); TRAIL.liveMove=null; TRAIL.liveFile=null; TRAIL.liveKind=null; liveLoadShow(false); liveLetGo(); ipcSend("@@trail:live-stop"); TRAIL.liveRec=TRAIL.liveTest=0; trailStatus(""); gameViewSync(); trailStage(); meltBack(); }
    trailSegs(); trailStage();
  }
  function projectKindOf(d){
    if(!d||!d.manifestText) return "character";
    try{
      const c=(JSON.parse(d.manifestText).content||[]);
      for(const k of ["character","stage","assist","music"]) if(c.some(x=>x&&x.type===k)) return k;
    }catch(e){}
    return "character";
  }
  function trailSegs(){ const on=(id, v)=>{ const el=$(id); if(el) el.classList.toggle("on", !!v); }; on("trail-src-live", TRAIL.liveOn); on("trail-src-draft", !TRAIL.liveOn); liveStrip(); }
  function trailLiveGo(){ const d=TRAIL.data, now=trailNow(); if(!d) return; trailCodeFlush(); const batch=trailBatch(); LIVE.told=JSON.stringify(batch); LIVE.saved=LIVE.owed=false; liveOwed(); if(TRAIL.view&&TRAIL.view.audio&&!TRAIL.view.audio.paused){ TRAIL.view.audio.pause(); } TRAIL.liveKind=projectKindOf(d); TRAIL.liveMove=(now&&now.name)||""; TRAIL.liveFile=TRAIL.fileSel||""; TRAIL.liveState="loading"; TRAIL.liveRec=0; TRAIL.liveTest=0; TRAIL.liveRoll=null; liveStrip(); trailStatus("starting…"); TRAIL.liveInj=injectionsOn().join(","); liveLoadShow(true, TRAIL.reinject?"Restarting Live…":TRAIL.retuned?"Updating Live…":"Starting Live…", TRAIL.reinject?"Applying injections…":TRAIL.retuned?"Reloading changes…":"Preparing game session…"); const again=TRAIL.reinject||TRAIL.retuned; TRAIL.reinject=false; TRAIL.livePlay=again?!!TRAIL.livePlay:true; TRAIL.liveHandOnly=false; liveLetGo(); liveOptSend(); ipcSend("@@trail:live-play:"+(TRAIL.livePlay?1:0)); liveStrip(); ipcSend("@@trail:live-start:"+JSON.stringify({ project:d.path, move:TRAIL.liveMove, file:TRAIL.liveFile, batch:batch })); gameViewSync(); }
  window.onTrailLive=function(ok, msg){ if(!TRAIL.liveOn) return; if(ok){ if(TRAIL.liveState!=="ready"&&!TRAIL.retuned) meltTake(); TRAIL.liveState="ready"; if(!LIVE.on){ LIVE.on=true; requestAnimationFrame(liveListen); } liveLoadShow(false); trailStatus(""); trailStage(); liveStrip(); liveModalDraw(); liveDraft(LIVE.saved); if(!GAMEVIEW.mac){ GAMEVIEW.sent=null; }      // (the game's window is up now: it is put on the stage)
    gameViewSync(); if(TRAIL.retuned){ TRAIL.retuned=false; liveUpdated(); } return; } TRAIL.liveState="off"; LIVE.owed=false; liveOwed(); liveLoadShow(false); TRAIL.retuned=false; trailFail("error: "+msg); ipcSend("@@trail:live-stop"); TRAIL.liveOn=false; TRAIL.liveMove=null; TRAIL.liveFile=null; TRAIL.liveKind=null; TRAIL.liveRec=TRAIL.liveTest=0; trailSegs(); trailStage(); gameViewSync(); };
  // THE PROJECT AS IT IS BY NOW, FOR THE MATCH IN PLAY: every change made while Live is up is sent on, saved or not, and goes
  // into the match as it plays. what only a new match or a new game reads waits for Restart: nothing starts over by itself
  // (one asked for while the game starts is sent once it is up)
  function liveDraft(saved){
    if(!TRAIL.liveOn||!TRAIL.data||PEER.pane) return; if(saved) LIVE.saved=true; if(TRAIL.liveState!=="ready") return;
    const batch=trailBatch(codeTyped()), now=JSON.stringify(batch); if(now===LIVE.told&&!LIVE.saved) return; LIVE.told=now;
    const move=Object.values(TRAIL.data.moves||{}).find(m=>m.name===TRAIL.liveMove);
    ipcSend("@@trail:live-draft:"+JSON.stringify({ batch:batch, total:move?move.total:null })); LIVE.saved=false;
  }
  // (a script is taken a moment after the typing in it stops: half a word is no script)
  $("trail-code-text").addEventListener("input", ()=>{ if(!TRAIL.liveOn) return; clearTimeout(LIVE.typed); LIVE.typed=setTimeout(()=>liveDraft(), 350); });
  window.onTrailDraft=function(t){
    let r={}; try{ r=JSON.parse(t); }catch(x){} if(!TRAIL.liveOn||TRAIL.liveState!=="ready") return;
    if(r.error){ trailFail("error: "+r.error); return; } trailStatus("");
    LIVE.owed=!!r.need; LIVE.match=!!r.match; liveOwed(); if(!r.need) liveUpdated();
  };
  // what of the project the match plays without, and what is wrong with what it was given: only the lines not said yet come
  window.onTrailLeft=function(t){
    let r={}; try{ r=JSON.parse(t); }catch(x){} if(!TRAIL.liveOn) return; if(r.missing!=null) LIVE.missing=r.missing;
    warnSaid(r.left, "Live plays the project without these changes:"); warnSaid(r.warnings);
  };
  // a change the game has to start over for: said on the game, with the button that does it (a new match where that is enough, the
  // project as it is by now either way, saved or not)
  function liveOwed(){ $("live-owed").hidden=!(LIVE.owed&&TRAIL.liveOn&&TRAIL.liveState==="ready"); }
  function liveAgain(){ if(!LIVE.owed) return; LIVE.owed=false; liveOwed(); if(LIVE.match) ipcSend("@@trail:live-again"); else { TRAIL.retuned=true; trailLiveGo(); } }
  // the game has the new values: a ring runs out across the game and a capsule says so
  function liveUpdated(){
    const st=document.querySelector(".tv-stage"); if(!st) return; st.querySelectorAll(".live-pulse,.live-chip").forEach(x=>x.remove());
    const chip=document.createElement("div"); chip.className="live-chip"; chip.textContent=LIVE.missing?"Partly Updated":"Updated"; st.appendChild(chip);
    if(MOTION_OK()){ const ring=document.createElement("div"); ring.className="live-pulse"; st.appendChild(ring); ring.addEventListener("animationend", ()=>ring.remove()); }
    chip.addEventListener("animationend", e=>{ if(e.animationName==="chip-out") chip.remove(); });
  }
  // the strip under the Live game: the damage counters shown or hidden, and a clip: a stretch played by hand and kept, which
  // Loop then plays over and over from the moment it was begun, with every change made since in it
  // its options are kept between runs: the counters, the boxes, what the second fighter does and starts at, how a rollback test rolls back
  function liveOpts(){ return { tag:liveTagOf("keyboard"), pad:liveTagOf("pad"), hud:prefGet("peptide.live.hud")!=="0", boxes:prefGet("peptide.live.boxes")==="1", foe:prefGet("peptide.live.foe")||"stand", damage:+(prefGet("peptide.live.damage")||0)||0, online:prefGet("peptide.live.online")==="1", ripple:prefGet("peptide.live.ripple")!=="0", volume:Math.max(0, Math.min(100, +(prefGet("peptide.live.volume")||100))) }; }
  function liveMute(){ const v=liveOpts().volume; if(v) prefSet("peptide.live.loud", String(v)); liveOptSet("volume", v?0:+(prefGet("peptide.live.loud")||100)); }
  function liveHudOn(){ return liveOpts().hud; }
  // THE CONTROLS SAVED IN THE GAME: a tag picked is given to the game, for its keyboard or its controller. the controller's is
  // read here as well, what each button does as the game's own controls, until the game has heard it itself (never where only
  // the game can tell the buttons: `own`). none picked: both are the game's own choice, a controller's the tag the game
  // remembers for its kind (`on`), found by the name the browser gives it
  function liveTagKey(kind){ return "peptide.live.tag."+(TRAIL.liveGame==="ssf2"?"ssf2":"fm")+"."+kind; }
  function liveTagOf(kind){ return prefGet(liveTagKey(kind))||""; }
  function liveTagSet(kind, name){ prefSet(liveTagKey(kind), name); livePadRead(); liveOptSend(); liveModalDraw(); }
  function livePadRead(){ const t=(TRAIL.liveTags||[]).find(t=>t.kind==="pad"&&t.name===liveTagOf("pad")); LIVE.map=t&&t.pad?Object.entries(t.pad):null; LIVE.own=!!t&&!t.pad; LIVE.kept={}; }
  // (the game may put the maker's name before the one the browser gives, and every controller read as an Xbox one goes by one name in the game, whatever it calls itself)
  function livePadKept(id){
    if(id in LIVE.kept) return LIVE.kept[id]; const name=id.split("(")[0].trim().toLowerCase(), all=(TRAIL.liveTags||[]).filter(t=>t.pad).flatMap(t=>(t.on||[]).map(on=>[on.toLowerCase(), t]));
    const hit=all.find(([on])=>on===name)||all.find(([on])=>name.includes(on)||(name.includes(" ")&&on.includes(name)))||all.find(([on])=>/ .* /.test(on)&&name.includes(on.slice(on.indexOf(" ")+1)))||(/xinput|xbox|045e/i.test(id)?all.find(([on])=>on.startsWith("xinput")):null);
    return LIVE.kept[id]=hit?Object.entries(hit[1].pad):null;
  }
  window.onTrailTags=function(json){ try{ TRAIL.liveTags=JSON.parse(json); }catch(x){ TRAIL.liveTags=[]; } livePadRead(); liveModalDraw(); };
  function liveTagsDraw(){
    ["keyboard", "pad"].forEach(kind=>{ const tags=(TRAIL.liveTags||[]).filter(t=>t.kind===kind), row=$("live-tag-"+kind), pick=row.querySelector("select"), now=liveTagOf(kind); row.hidden=!tags.length; row.querySelector("span").textContent=(kind==="pad"?"Controller":"Keyboard")+(TRAIL.liveGame==="ssf2"?"":" tag");
      pick.innerHTML="<option value=''>Game Default</option>"+tags.map(t=>"<option value='"+trailEsc(t.name)+"'>"+trailEsc(t.name)+"</option>").join(""); pick.value=tags.some(t=>t.name===now)?now:""; });
  }
  function liveOptSend(){ ipcSend("@@trail:live-opt:"+JSON.stringify(liveOpts())); }
  function liveOptSet(key, value){ prefSet("peptide.live."+key, typeof value==="boolean"?(value?"1":"0"):String(value)); liveOptSend(); liveStrip(); liveModalDraw(); }
  function liveHud(){ liveOptSet("hud", !liveOpts().hud); }
  function liveModal(on){ $("live-overlay").classList.toggle("show", !!on); if(on){ liveLetGo(); liveModalDraw(); } gameViewSync(); }
  // which game plays it. SSF2 plays the fighter the project was converted from, the same move by its own name there
  function liveModalDraw(){
    const o=liveOpts(), box=$("live-foe"); if(!box||!$("live-overlay").classList.contains("show")) return; $("live-modal").classList.toggle("ssf2", TRAIL.liveGame==="ssf2");
    const card=(key, value, name, sub)=>"<button class='pick-card"+(o[key]===value?" active":"")+"' onclick=\"liveOptSet('"+key+"', "+JSON.stringify(value).replace(/"/g, "&quot;")+")\"><span class='pc-name'>"+name+"</span>"+(sub?"<span class='pc-sub'>"+sub+"</span>":"")+"</button>";
    box.innerHTML=card("foe", "stand", "Stands")+card("foe", "shield", "Shields")+card("foe", "jump", "Jumps")+card("foe", "crouch", "Crouches");
    const on=$("live-online"); on.classList.add("two"); on.innerHTML=card("online", false, "Whole Turn")+card("online", true, "Online Style");
    liveTestDraw();
    const rp=$("live-ripple"); rp.classList.add("two"); rp.innerHTML=card("ripple", true, "On")+card("ripple", false, "Off");
    if(document.activeElement!==$("live-damage")) $("live-damage").value=o.damage;
    liveTagsDraw();
    $("live-keys").innerHTML=(LIVE.map||LIVE.own||TRAIL.liveGame!=="ssf2"?LIVE_KEYS.slice(0, 1):LIVE_KEYS).map(k=>"<tr><td class='k'>"+k[0]+"</td><td>"+k[1].map(x=>"<kbd>"+x+"</kbd>").join("")+"</td><td class='k'>"+k[2]+"</td></tr>").join("");
  }
  // A HIT FELT IN THE GLASS: as one lands a soft swell of light runs out from the game across the panels round it, brighter
  // the harder it hit. each panel holds its own piece of the one wave, so it passes behind nothing and spills on nothing
  window.onTrailHit=function(m){
    if(TRAIL.liveState!=="ready"||!liveOpts().ripple||!MOTION_OK()||document.hidden) return; const took=+String(m).split("|")[1]||0, st=document.querySelector(".tv-stage"); if(!took||!st) return;
    const s=st.getBoundingClientRect(), x=s.left+s.width/2, y=s.top+s.height/2, far=Math.hypot(Math.max(x, innerWidth-x), Math.max(y, innerHeight-y)), panes=Array.from(document.querySelectorAll(".dk-pane")).filter(p=>p.offsetWidth&&!p.closest("#dk-hold"));
    // (a flurry of hits is a few waves at once, never a wall of them)
    if(document.querySelectorAll(".hit-wave").length>panes.length*3) return;
    panes.map(p=>[p, p.getBoundingClientRect()]).forEach(([p, r])=>{ const w=document.createElement("div"), ring=document.createElement("i"); w.className="hit-wave"; w.appendChild(ring);
      ring.style.cssText="left:"+(x-r.left-p.clientLeft-far)+"px;top:"+(y-r.top-p.clientTop-far)+"px;width:"+far*2+"px;height:"+far*2+"px"; p.appendChild(w);
      const top=Math.min(1, .45+took*.04); ring.animate([{ transform:"scale(.1)", opacity:0 }, { transform:"scale(.42)", opacity:top, offset:.2 }, { transform:"scale(1)", opacity:top*.65, offset:.6 }, { transform:"scale(1.5)", opacity:0 }], { duration:1000, easing:"cubic-bezier(.3,.55,.55,1)", fill:"both" }).onfinish=()=>w.remove(); });
  };
  // THE FIGHTER PLAYED BY HAND. while Live is up every key is the game's, but for one typed in a text field, one for a menu
  // or dialog that is open, and the app's own shortcuts (cmd, ctrl off a Mac); so is the controller. the move's loop stands
  // aside for the first of them, until its button is pressed again
  // (a key goes to the game's own keyboard as it is pressed and let go, so the game's controls and the player's bindings
  // in it decide what it does; a controller is read here, as the same controls)
  const LIVE={ keys:{}, map:null, kept:{}, own:false, pad:0, sent:0, on:false, away:false };
  const LIVE_KEYS=[["keyboard", ["Game Controls"], ""], ["move", [], "stick, d-pad"], ["attack", [], "A"], ["special", [], "B"], ["jump", [], "X, Y"], ["shield", [], "triggers"], ["grab", [], "RB"], ["strong", [], "LB, right stick"]];
  function liveUp(){ return !!TRAIL.liveOn&&TRAIL.liveState==="ready"&&!LIVE.away&&$("screen-trail").classList.contains("active")&&!document.querySelector(".overlay.show, #ctx, #ask, #cmdk"); }
  function liveTyping(){ const a=document.activeElement; return !!a&&(a.tagName==="TEXTAREA"||a.isContentEditable||(a.tagName==="INPUT"&&!/^(checkbox|radio|button|submit|range|color|file)$/.test(a.type))); }
  function liveKey(code, down){ const k=LIVE.keys[code]; if(!k) return; ipcSend("@@trail:live-key:"+(down?1:0)+":"+k.k+":"+k.l); }
  function liveKeysUp(){ Object.keys(LIVE.keys).forEach(c=>liveKey(c, false)); LIVE.keys={}; }
  function liveSend(){ if(LIVE.pad===LIVE.sent) return; LIVE.sent=LIVE.pad; ipcSend("@@trail:live-hold:"+LIVE.pad); }
  // (the game's numbers for a controller's buttons, as the browser's; its axes are 1 to 6 with the way they are pushed, up being +)
  const LIVE_BUTTONS={ 6:0, 7:1, 8:2, 9:3, 15:4, 16:5, 4:6, 5:7, 10:8, 12:9, 13:10, 14:11, 17:12, 18:13, 19:14, 20:15 };
  function livePadMapped(map, b, ax){
    return map.reduce((m, [at, does])=>{ const way=/^-([1-6])([+-])$/.exec(at); if(!way) return b(LIVE_BUTTONS[at])?m|does:m; const n=+way[1], up=way[2]==="+";
      const on=n>4?up&&b(n+1):(n%2?ax(n-1):-ax(n-1))*(up?1:-1)>0.5; return on?m|does:m; }, 0);
  }
  function livePad(){               // the first controller's sticks and buttons, as the same controls
    let m=0; const pads=navigator.getGamepads?navigator.getGamepads():[]; for(let i=0;i<pads.length;i++){ const p=pads[i]; if(!p||!p.connected) continue; const b=n=>!!(p.buttons[n]&&p.buttons[n].pressed), ax=n=>p.axes[n]||0; const map=LIVE.map||(LIVE.own?null:livePadKept(p.id||"")); if(map) return livePadMapped(map, b, ax);
      if(ax(1)<-0.5||b(12)) m|=1; if(ax(1)>0.5||b(13)) m|=2; if(ax(0)<-0.5||b(14)) m|=4; if(ax(0)>0.5||b(15)) m|=8;
      if(b(0)) m|=0x10; if(b(1)) m|=0x20; if(b(2)||b(3)) m|=0x80; if(b(6)||b(7)) m|=0x100; if(b(5)) m|=0x400; if(b(4)) m|=0x40;
      const x=ax(2), y=ax(3); if(Math.max(Math.abs(x), Math.abs(y))>0.5) m|=Math.abs(x)>Math.abs(y)?(x<0?0x8000:0x10000):(y<0?0x2000:0x4000); break; }
    return m;
  }
  function livePadUsed(){ return [...(navigator.getGamepads?navigator.getGamepads():[])].some(p=>p&&p.connected&&(p.buttons.some(b=>b.pressed)||p.axes.slice(0, 4).some(a=>Math.abs(a)>0.5))); }
  function liveHand(){ if(TRAIL.livePlay) return; TRAIL.livePlay=true; ipcSend("@@trail:live-play:1"); liveStrip(); }
  function liveLetGo(){ liveKeysUp(); LIVE.pad=0; liveSend(); }
  // each frame while Live is up: the controller read, the keys let go once they are no longer the game's, and the stage
  // outlined while they are
  function liveListen(){
    const up=liveUp(), keys=up&&!liveTyping(), on=!!TRAIL.liveOn&&TRAIL.liveState==="ready"; $("trail-live-strip").parentNode.classList.toggle("focus", keys);
    if(!keys) liveKeysUp(); LIVE.pad=up?livePad():0; if(LIVE.pad||(up&&LIVE.own&&livePadUsed())) liveHand(); liveSend();
    if(on) requestAnimationFrame(liveListen); else LIVE.on=false;
  }
  // GAME MODE'S CONSOLE: a line typed here is run in the game Live plays in, between the loop's own, and what the game
  // answered is shown under it. the hits watch is such a line, run as the next turn's move begins
  const LIVECON={ past:[], at:0 };
  function liveConSync(){ const b=$("live-con"); if(!b) return; const on=!!TRAIL.liveOn, was=!b.classList.contains("idle"); b.hidden=!on&&!$("hx-game").firstChild; if(on===was) return; b.classList.toggle("idle", !on); if(on) dkOpen("console"); else liveHitsDone(); }
  function liveConAdd(cls, text){ const o=$("live-out"), d=document.createElement("div"); d.className="ln "+cls; d.textContent=text; o.appendChild(d); while(o.children.length>400) o.removeChild(o.firstChild); o.scrollTop=o.scrollHeight; return d; }
  function liveConClear(){ $("live-out").innerHTML=""; ipcSend("@@trail:errors:clear"); }
  function liveAsk(line, withMove){ line=String(line||"").trim(); if(!line||!TRAIL.liveOn) return; liveConAdd("you", line); ipcSend("@@trail:live-ask:"+JSON.stringify({ line:line, move:!!withMove })); }
  function liveConKey(e){ const el=e.target; e.stopPropagation();
    if(e.key==="Enter"){ const v=el.value.trim(); if(!v) return; LIVECON.past=LIVECON.past.filter(x=>x!==v).concat([v]).slice(-50); LIVECON.at=LIVECON.past.length; el.value=""; liveAsk(v, false); }
    else if(e.key==="ArrowUp"||e.key==="ArrowDown"){ const n=LIVECON.at+(e.key==="ArrowUp"?-1:1); if(n<0||n>LIVECON.past.length) return; LIVECON.at=n; el.value=LIVECON.past[n]||""; e.preventDefault(); } }
  function liveHits(){ const go=$("live-hits-go"); if(!TRAIL.liveOn||go.disabled) return; go.disabled=true; go.textContent="Watching…"; liveAsk("hits p"+$("live-hits-who").value+" "+$("live-hits-len").value, !TRAIL.livePlay); }
  function liveHitsDone(){ const go=$("live-hits-go"); if(go){ go.disabled=false; go.textContent="Watch"; } }
  function liveHitsShow(r){
    const o=$("live-out"), run=document.createElement("div"); run.className="hits-run"; run.innerHTML="<span>"+trailEsc($("live-hits-who").options[r.p===0?1:0].textContent)+"</span><span>"+(r.total?r.hits.length+" hit"+(r.hits.length===1?"":"s")+" · "+r.total.dmg.toFixed(1)+"%":"")+"</span>"; o.appendChild(run);
    if(!r.hits.length){ const n=document.createElement("div"); n.className="hits-none"; n.textContent=/^none/.test(r.head)?"No hits taken":r.head.replace(/\s*\(.*$/, ""); o.appendChild(n); }
    r.hits.forEach((x, i)=>{ const b=document.createElement("button"); b.className="hits-row"; b.title="Frame "+x.at;
      const kb=x.kb!==undefined?x.kb.toFixed(2)+" at "+x.kbDeg+"°":x.launch.toFixed(2)+" at "+x.deg+"°";
      b.innerHTML="<b>+"+x.dmg.toFixed(1)+"%</b><span class='kb'>"+kb+"</span>"+hitDial(x.kbDeg!==undefined?x.kbDeg:x.deg)+"<span class='st'>"+trailEsc(x.state)+"</span>";
      b.onclick=()=>{ ctxCopy(x.text); toast("Copied"); }; if(MOTION_OK()){ b.style.setProperty("--i", i); b.classList.add("rise"); } o.appendChild(b); });
    o.scrollTop=o.scrollHeight;
  }
  window.onTrailLine=function(json){ let r=null; try{ r=JSON.parse(json); }catch(x){ return; }
    const ev=/^e(@|\s)/.test(r.ask), out=(r.out||[]).filter(l=>!/^(I:OK|U:OK)/.test(l)&&(ev||!/^E:/.test(l))&&l.trim()), text=out.join("\n"), at=text.indexOf("HITS:");
    if(/^hits\b/.test(r.ask)){ liveHitsDone(); const h=at>=0?hitsParse(text.slice(at)):null; if(h){ liveHitsShow(h); return; } }
    liveConAdd(/(^|\n)(E:ERR|ERR:|SCRIPTERR)/.test(text)?"err":"game", text.replace(/^E:/gm, "")||"No answer"); };
  // (a project of no fighter has no move to loop: its match is only played by hand)
  window.onTrailHand=function(){ TRAIL.liveHandOnly=true; TRAIL.livePlay=true; liveStrip(); };
  function liveLoop(){ if(TRAIL.liveHandOnly&&!TRAIL.liveClip&&!TRAIL.liveRec) return; TRAIL.livePlay=!TRAIL.livePlay; if(!TRAIL.livePlay) liveLetGo(); ipcSend("@@trail:live-play:"+(TRAIL.livePlay?1:0)); liveStrip(); }
  // (a click on the game leaves the text field that was typed in, and plays by hand)
  function liveClick(){ if(!TRAIL.liveOn||TRAIL.liveState!=="ready") return; if(document.activeElement&&document.activeElement.blur) document.activeElement.blur(); liveHand(); }
  document.addEventListener("pointerdown", e=>{ if(TRAIL.liveOn&&e.target===$("trail-stage")&&e.button===0){ e.stopPropagation(); e.preventDefault(); liveClick(); } }, true);
  window.addEventListener("keydown", e=>{ if(!liveUp()||liveTyping()||e.isComposing) return;
    // (a key let go while cmd is down is never heard of: what is held goes first)
    if(APP_MAC&&e.metaKey){ liveKeysUp(); return; } if(!APP_MAC&&e.ctrlKey&&e.key!=="Control") return;
    e.preventDefault(); e.stopImmediatePropagation(); if(e.repeat||LIVE.keys[e.code]||!e.keyCode) return; liveHand(); LIVE.keys[e.code]={ k:e.keyCode, l:e.location }; liveKey(e.code, true); }, true);
  window.addEventListener("keyup", e=>{ if(!LIVE.keys[e.code]) return; e.preventDefault(); e.stopImmediatePropagation(); liveKey(e.code, false); delete LIVE.keys[e.code]; }, true);
  document.addEventListener("focusin", ()=>{ if(liveTyping()) liveKeysUp(); });
  window.addEventListener("blur", ()=>{ LIVE.away=true; liveLetGo(); });
  window.addEventListener("focus", ()=>{ LIVE.away=false; });
  window.onGameClick=liveClick;       // (where the game's own window lies over the stage, the click comes from the app)
  function liveRec(){
    if(TRAIL.liveState!=="ready") return;
    if(TRAIL.liveRec){ ipcSend("@@trail:live-rec:0"); if(TRAIL.liveRec===1) TRAIL.liveRec=0; }
    else { liveHand(); TRAIL.liveRec=1; TRAIL.liveClip=null; ipcSend("@@trail:live-rec:1"); }
    liveStrip();
  }
  window.onTrailRec=function(m){ if(m==="on"&&TRAIL.liveOn){ TRAIL.liveRec=2; liveStrip(); } };
  window.onTrailClip=function(t){ let c={}; try{ c=JSON.parse(t); }catch(x){} TRAIL.liveRec=0; TRAIL.liveClip=c.seconds!=null?c:null; liveStrip(); };
  // (the clip let go of: the loop is the move's again, and a project with no move is played by hand)
  function liveClipClear(){ TRAIL.liveClip=null; if(TRAIL.liveHandOnly) liveHand(); ipcSend("@@trail:live-clip:clear"); liveStrip(); }
  // ONLINE'S ROLLBACK, TESTED: the clip, else the move that is open, is played once, put back to its start and played again in one
  // step (or every few frames), as an online match does; what it says is whether that came out as it did the first time
  function liveTest(){ if(TRAIL.liveState!=="ready"||TRAIL.liveTest||TRAIL.liveRec||TRAIL.liveGame==="ssf2") return; TRAIL.liveTest=1; TRAIL.liveRoll=null; ipcSend("@@trail:live-test"); liveTestDraw(); }
  window.onTrailRoll=function(t){ let r={}; try{ r=JSON.parse(t); }catch(x){} TRAIL.liveTest=0; TRAIL.liveRoll=r.error||r.frames!=null?r:null; liveTestDraw(); };
  function liveTestDraw(){
    const go=$("live-test"), out=$("live-roll"); if(!go||!out) return; go.disabled=TRAIL.liveState!=="ready"||!!TRAIL.liveTest||!!TRAIL.liveRec; go.textContent=TRAIL.liveTest?"Testing…":"Run Test";
    const r=TRAIL.liveRoll, bad=r&&(r.error||r.differs&&r.differs.length), n=r?(r.rolls>1?r.rolls+" rollbacks, ":"")+r.frames+" frames":""; out.classList.toggle("bad", !!bad); out.classList.toggle("ok", !!r&&!bad); out.textContent=""; if(!r) return;
    if(!bad){ out.textContent=n+" · same"; return; }
    const head=document.createElement("span"); head.className="ds"; head.textContent="DESYNC!"; out.appendChild(head); out.appendChild(document.createTextNode(" May not be rollback safe."));
    const dbg=document.createElement("div"); dbg.className="dbg"; dbg.textContent=r.error?r.error:n+" rolled back · "+r.differs.map(d=>(d.who?"P"+d.who+" ":"")+d.now+(d.was?", was "+d.was:"")).join(" · "); out.appendChild(dbg);
  }
  // (the animation the loop plays: the one that was open as Live started, whichever is open now)
  function liveLoops(){ return TRAIL.liveKind!=="character"||TRAIL.liveHandOnly||TRAIL.liveClip||TRAIL.liveRec?"":String(TRAIL.liveMove||"").split("::").pop(); }
  function liveStrip(){
    liveConSync();
    const s=$("trail-live-strip"); if(!s) return; s.parentNode.classList.toggle("live", !!TRAIL.liveOn); s.parentNode.classList.toggle("under", !!TRAIL.liveOn&&GAMEVIEW.mac); if(!TRAIL.liveOn){ trayNear(); return; }
    const o=liveOpts(); $("live-hud").classList.toggle("on", o.hud); $("live-boxes").classList.toggle("on", o.boxes); $("live-loop").classList.toggle("on", !TRAIL.livePlay); $("live-loop").disabled=!!TRAIL.liveHandOnly&&!TRAIL.liveClip&&!TRAIL.liveRec; s.classList.toggle("ssf2", TRAIL.liveGame==="ssf2");
    if(document.activeElement!==$("live-volume")||+$("live-volume").value!==o.volume) $("live-volume").value=o.volume; $("live-mute").innerHTML=TRAIL_ICONS[o.volume?"sound":"soundoff"]; $("live-mute").title=o.volume?"Mute":"Unmute"; $("live-mute").classList.toggle("on", !o.volume);
    const b=$("live-rec"), on=TRAIL.liveRec||0, clip=TRAIL.liveClip; b.classList.toggle("rec", on>0); b.classList.toggle("wait", on===1); b.title=on?"Stop Recording":"Record Clip";
    b.innerHTML=on?'<svg viewBox="0 0 24 24" aria-hidden="true"><rect x="7" y="7" width="10" height="10" rx="1.5" fill="currentColor" stroke="none"/></svg>':'<svg viewBox="0 0 24 24" aria-hidden="true"><circle cx="12" cy="12" r="5.5" fill="#c0392b" stroke="none"/></svg>';
    $("live-loop").title=clip||on?"Loop Clip":"Loop"; { const m=$("live-move"); m.textContent=liveLoops(); m.hidden=!m.textContent; } $("live-clip").hidden=!clip; if(clip) $("live-clip-len").textContent=clip.seconds.toFixed(1)+" s";
    liveTestDraw(); trayNear();
  }
  // the stage's trays (its corners of buttons, the strip in Live) grow solid as the mouse nears them; a strip
  // that is recording stays solid
  const TRAY={ x:-1, y:-1 };
  function trayFit(){               // a stage too narrow for both of its top trays side by side puts the right one under the left
    const st=document.querySelector(".tv-stage"); if(!st) return; const c=Array.from(st.querySelectorAll(".tv-corner:not(.zmc)")); if(c.length<2) return; const [a, b]=c;
    b.style.top=""; const ra=a.getBoundingClientRect(), rb=b.getBoundingClientRect(); if(ra.width&&rb.width&&ra.right+6>rb.left) b.style.top=Math.round(ra.bottom-st.getBoundingClientRect().top+6)+"px";
  }
  window.addEventListener("resize", ()=>trayFit());
  function trayNear(moving){
    if(!moving) trayFit();
    document.querySelectorAll(".tv-stage .tv-corner, .tv-stage .tv-strip").forEach(el=>{
      const r=el.getBoundingClientRect(); if(!r.width){ return; }
      const dx=Math.max(r.left-TRAY.x, 0, TRAY.x-r.right), dy=Math.max(r.top-TRAY.y, 0, TRAY.y-r.bottom), far=TRAY.x<0?1e9:Math.hypot(dx, dy);
      const held=el.classList.contains("tv-strip")&&!!TRAIL.liveRec;
      el.style.setProperty("--near", held?1:Math.max(.3, Math.min(1, 1-(far-20)/130)).toFixed(2));
    });
  }
  let _trayQ=0; window.addEventListener("pointermove", e=>{ TRAY.x=e.clientX; TRAY.y=e.clientY; if(DK.drag&&DK.drag.kind==="pane") return; if(!_trayQ) _trayQ=requestAnimationFrame(()=>{ _trayQ=0; trayNear(true); }); }, { passive:true });
  document.addEventListener("pointerleave", ()=>{ TRAY.x=TRAY.y=-1; trayNear(); });
  function stageLiveRect(){           // where the game's picture goes: the whole stage, between the stage's own row of controls and the strip under it
    const cv=$("trail-stage"); if(!cv) return null; const r=cv.getBoundingClientRect(), top=GAMEVIEW.mac?0:46, strip=GAMEVIEW.mac?0:40;      // (under the page, the picture takes the whole stage and the controls float over it) if(r.width<80||r.height-top-strip<60) return null;
    // (on macOS the picture is under the page, so it fills the stage and the glass panels float over it; elsewhere it sits on
    // top of the page, so it keeps to the part of the stage the panels leave clear)
    const c=stageClear(), w=Math.round(r.width-c.l-c.r), h=Math.round(r.height-top-strip-c.t-c.b);      // (a stage much narrower than the game's picture shows all of it; any other is filled)
    const at={ x:Math.round(r.left+c.l), y:Math.round(r.top+top+c.t), w:w, h:h, source:TRAIL.liveGame==="ssf2"?"ssf2":"editor", whole:true };
    // (all of the game's picture, never cut off at the panels. SSF2 draws at whatever size it is given, so once the panels are
    // still it is asked for this one and fills it; Fraymakers draws one shape only, and the blurred copy lies round it)
    if(GAMEVIEW.mac&&at.source==="ssf2"&&!DK.drag&&!DK.lq&&!dkFlowing()) at.fit=true;
    // (macOS draws the game under the page: the picture is sharp in the opening the panels leave, and a blurred, enlarged
    // copy of it fills the whole stage behind them, so the glass has the game to show through it, as Apple's sidebars do)
    if(GAMEVIEW.mac&&(c.l||c.r||c.b)) at.around={ x:Math.round(r.left), y:Math.round(r.top), w:Math.round(r.width), h:Math.round(r.height) };
    return at;
  }
