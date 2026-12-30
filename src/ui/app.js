  function trailReload(){ if(TRAIL.data) ipcSend("@@trail:reload:"+JSON.stringify({ project:TRAIL.data.path, also:TRAIL.also, have:picHave() })); }
  function trailToggleOnion(){ TRAIL.onion=!TRAIL.onion; trailSwitch("trail-onion", TRAIL.onion); try{ prefSet("peptide.editor.onion", TRAIL.onion?"1":""); }catch(x){} trailStage(); }
  // a stage's camera box (the backdrop's bounds) with rounded corners (off: square)
  function trailToggleRoundCam(){ TRAIL.roundCam=!TRAIL.roundCam; try{ prefSet("peptide.editor.roundCam", TRAIL.roundCam?"":"off"); }catch(x){} trailStage(); }
  try{ TRAIL.roundCam=prefGet("peptide.editor.roundCam")!=="off"; }catch(x){ TRAIL.roundCam=true; }
  // a stage's view held to what the game's camera does (off: panned and zoomed freely)
  function trailToggleCamLock(){ TRAIL.camLock=!TRAIL.camLock; try{ prefSet("peptide.editor.camLock", TRAIL.camLock?"":"off"); }catch(x){} trailStage(); }
  try{ TRAIL.camLock=prefGet("peptide.editor.camLock")!=="off"; }catch(x){ TRAIL.camLock=true; }
  // past a stage's camera box: the backdrop's colours running on (off: darkened)
  function trailToggleBgRun(){ TRAIL.bgRun=!TRAIL.bgRun; try{ prefSet("peptide.editor.bgRun", TRAIL.bgRun?"":"off"); }catch(x){} trailStage(); }
  try{ TRAIL.bgRun=prefGet("peptide.editor.bgRun")!=="off"; }catch(x){ TRAIL.bgRun=true; }
  try{ if(prefGet("peptide.editor.onion")){ TRAIL.onion=true; setTimeout(()=>trailSwitch("trail-onion", true), 0); } }catch(x){}
  try{ const r=+prefGet("peptide.editor.onionRange"); if(r>=1&&r<=3) TRAIL.onionRange=r; }catch(x){}
  function onionMenu(el){ const r=el.getBoundingClientRect(); ctxOpen({ clientX:r.left, clientY:r.bottom+4 }, [{ title:"Onion Skin" }].concat([1,2,3].map(n=>({ label:n+(n===1?" Frame":" Frames"), on:(TRAIL.onionRange||2)===n, act:()=>{ TRAIL.onionRange=n; if(!TRAIL.onion) trailToggleOnion(); else trailStage(); try{ prefSet("peptide.editor.onionRange", String(n)); }catch(x){} } })))); }
  function trailOnion(ctx, move, f, Z, ox, oy, dpr){
    if(!TRAIL.onion) return; const rng=Math.max(1, Math.min(3, TRAIL.onionRange||2));
    for(let d=rng; d>=1; d--){
      if(f-d>=0) trailPose(ctx, move, f-d, Z, ox, oy, dpr, 0.32/d, "sepia(1) hue-rotate(175deg) saturate(2.4)");
      if(f+d<move.total) trailPose(ctx, move, f+d, Z, ox, oy, dpr, 0.22/d, "sepia(1) hue-rotate(-35deg) saturate(2.4)");
    }
  }
  function trailToggleGrid(){ TRAIL.grid=!TRAIL.grid; trailSwitch("trail-grid", TRAIL.grid); trailDraw(); }
  // (a window resizing, or zooming to fill the screen, sends many sizes a frame: the panels are laid out once per frame drawn)
  window.addEventListener("resize", ()=>{ if(DK.layRaf) return; DK.layRaf=requestAnimationFrame(()=>{ DK.layRaf=0; dkLay(); }); });
  function trailZoom(d){ TRAIL.zoom=Math.max(-3, Math.min(6, TRAIL.zoom+d)); trailDraw(); }
  function trailToggleRun(){ TRAIL.run=!TRAIL.run; trailDraw(); }
  function trailMove(){ TRAIL.vx=+$("trail-vx").value||0; TRAIL.vy=+$("trail-vy").value||0; TRAIL.sims={}; trailDraw(); }
  window.trailShowRun = function(){ $("trail-scroll").scrollTop=TRAIL.runTop||0; };   // test hook: scrolls to the scripts' tiles
  window.trailSetGrid = function(on){ if(TRAIL.grid!==!!on) trailToggleGrid(); };   // test hook
  // the box types an entry draws from: the ones its settings name, or (unread) every custom box on the move
  function trailInfo(entry, move, kinds, sim){
    const d=TRAIL.data, now=trailNow(); let h="";
    const why=now&&now.entry&&now.move?trailWhy(TRAIL.entry):null, plain=l=>l.replace(/^Trail: /, "").replace(/ \(on [^)]*\)/, "");      // (that is said in the strip over the settings)
    (entry.notes||[]).slice(why?1:0).concat(d.problems||[]).forEach(n=>{ h+="<div class='tv-warn'>"+trailEsc(n)+"</div>"; });
    if(sim&&sim.error&&!why){ const i=d.entries.findIndex((e, n)=>n!==TRAIL.entry&&!entryGone(n)&&!fxParse(fxText("entry:"+n))); if(i>=0) sim=Object.assign({}, sim, { error:"the trail on "+d.entries[i].move+" does not read, which stops every trail: "+sim.error }); }
    if(sim&&sim.error&&!why) h+="<div class='tv-warn'>"+trailEsc(sim.error)+"</div>";
    const logs=sim?sim.logs.filter(l=>plain(l)!==why):[]; if(logs.length){ h+="<div class='l-label'>Log</div>"; logs.forEach(l=>{ h+="<div class='tv-edit'>"+trailEsc(l)+"</div>"; }); }
    $("trail-info").innerHTML=h;
  }
  function trailMid(c){ return [(c[0][0]+c[1][0]+c[2][0]+c[3][0])/4, (c[0][1]+c[1][1]+c[2][1]+c[3][1])/4]; }
  // one pose: every picture the frame shows, placed by its own scale, turn and position
  function trailPose(ctx, move, f, Z, ox, oy, dpr, alpha, tint){
    const put=(c, s, im)=>{ const r=s.rot*Math.PI/180, sx=s.sx*Z*dpr, sy=s.sy*Z*dpr; c.setTransform(sx*Math.cos(r), sx*Math.sin(r), -sy*Math.sin(r), sy*Math.cos(r), (ox+s.x*Z)*dpr, (oy+s.y*Z)*dpr); c.drawImage(im, 0, 0); };
    // (each picture's layer, for the masks: a mask layer's picture cuts the pictures of the layers it masks to its shape)
    const ids=(move.lays&&move.lays[f])||[], of={}, masks={}; if(ids.length) (move.layers||[]).forEach(l=>{ of[l.id]=edMaskOf(l); });
    (move.frames[f]||[]).forEach((i, k)=>{ if(of[ids[k]]==="mask") masks[ids[k]]=i; });
    (move.frames[f]||[]).forEach((i, k)=>{
      const s=move.syms[i], im=TRAIL.imgs[s.img]; if(!im || !im.naturalWidth) return; const role=of[ids[k]];
      if(role==="mask"){ if(ED.sel&&ED.sel.kind==="layer"&&ED.sel.id===ids[k]&&alpha===1){ ctx.globalAlpha=0.35; put(ctx, s, trailTinted(im, s.img, 0x5aa9ff)); } return; }
      const m=role&&masks[role]!==undefined?move.syms[masks[role]]:null, mi=m&&TRAIL.imgs[m.img];
      if(!mi||!mi.naturalWidth){ ctx.globalAlpha=(s.alpha==null?1:s.alpha)*alpha; if(tint) ctx.filter=tint; put(ctx, s, im); return; }
      const off=TRAIL.maskCv||(TRAIL.maskCv=document.createElement("canvas")); if(off.width!==ctx.canvas.width||off.height!==ctx.canvas.height){ off.width=ctx.canvas.width; off.height=ctx.canvas.height; }
      const o=off.getContext("2d"); o.setTransform(1,0,0,1,0,0); o.globalCompositeOperation="source-over"; o.globalAlpha=1; o.clearRect(0, 0, off.width, off.height); o.imageSmoothingEnabled=ctx.imageSmoothingEnabled;
      put(o, s, im); o.globalCompositeOperation="destination-in"; put(o, m, mi); o.globalCompositeOperation="source-over";
      ctx.setTransform(1,0,0,1,0,0); ctx.globalAlpha=(s.alpha==null?1:s.alpha)*alpha; if(tint) ctx.filter=tint; ctx.drawImage(off, 0, 0);
    });
    ctx.filter="none"; ctx.setTransform(dpr,0,0,dpr,0,0); ctx.globalAlpha=1;
  }
  function trailGridKept(ctx, b, Z, x, y, W, H){      // (the main stage's: the frames side by side each draw their own)
    const cv=ctx.canvas, m=ctx.getTransform(), key=[b.x0, b.y0, b.x1, b.y1, Z, x, y, W, H, m.a, m.b, m.c, m.d, m.e, m.f, cv.width, cv.height, document.documentElement.dataset.theme].join(",");
    const c=cv._grid||(cv._grid={ key:"" });
    if(c.key!==key){ c.cv=c.cv||document.createElement("canvas"); c.cv.width=cv.width; c.cv.height=cv.height; const g=c.cv.getContext("2d"); g.setTransform(m); trailGrid(g, b, Z, x, y, W, H); c.key=key; }
    ctx.save(); ctx.setTransform(1, 0, 0, 1, 0, 0); ctx.drawImage(c.cv, 0, 0); ctx.restore();
  }
  function trailGrid(ctx, b, Z, x, y, W, H){
    // (its spacing follows the zoom: lines no closer than 8 pixels, labels no closer than 56, both at round numbers)
    const nice=min=>{ for(const m of [1, 2, 5]) for(let p=1; p<=1e6; p*=10){ if(m*p>=min) return m*p; } return 1e6; };
    const step=nice(8/Z), major=nice(Math.max(step*2, 56/Z)), line=u=>u===0?"rgba(209,124,94,.95)":(u%major===0?tcA(.16):tcA(.06));
    ctx.font="10px "+TRAIL_FONT; ctx.lineWidth=1;
    for(let u=Math.ceil(b.x0/step)*step; u<b.x1; u+=step){
      const px=Math.round(x+(u-b.x0)*Z)+0.5; ctx.strokeStyle=line(u);
      ctx.beginPath(); ctx.moveTo(px,y); ctx.lineTo(px,y+H); ctx.stroke();
      if(u%major===0 && px-x>26){ ctx.fillStyle=TRAIL_MUTED; ctx.fillText(u, px+2, y+10); }
    }
    for(let v=Math.ceil(b.y0/step)*step; v<b.y1; v+=step){
      const py=Math.round(y+(v-b.y0)*Z)+0.5; ctx.strokeStyle=line(v);
      ctx.beginPath(); ctx.moveTo(x,py); ctx.lineTo(x+W,py); ctx.stroke();
      if(v%major===0 && y+H-py>30){ ctx.fillStyle=TRAIL_MUTED; ctx.fillText(v, x+2, py+10); }
    }
  }

  function trailSaveShow(){      // what Save and Export say: how much is not saved yet
    const dirty=Object.keys(TRAIL.edits).length+Object.keys(ED.ops).length+Object.keys(ED.shapes).length+Object.keys(ED.tops||{}).length; $("trail-save-t").textContent=dirty?"Save "+dirty:"Save"; $("trail-save").classList.toggle("primary", dirty>0); $("trail-export").classList.toggle("primary", !dirty);
  }
  function trailDraw(){
    const d=TRAIL.data, cv=$("trail-canvas"); if(!d || !cv) return;
    const now=trailNow(); if(!now||!now.name){ $("trail-info").textContent=""; return; }
    if(now.move) edAnimKeep(now.move.entity, now.name.split("::").pop());
    edFrameFollow();      // (another animation opened: its own script, or none)
    // (a custom box is a trail's only where it sits in a trail's group (`trailUnder`). every other custom box is the
    // project's own, an item box say, and stays a box)
    let entry=now.entry||{ move:now.name, settings:[], notes:[], text:"", mode:null, front:null, back:null };
    if(now.entry){ const text=trailEntryText(), live=trailBoxesOf(text); entry=Object.assign({}, entry, { front:live.front, back:live.back, text:entry.text||text }); }
    const move=now.move; const kinds=trailGroupKinds(now);
    const sim=TRAIL.run&&move&&now.entry?trailSimNow():null;
    pageTry(trailVars); pageTry(trailLibrary);
    trailSaveShow();
    trailInfo(entry, move||{boxes:{},total:0,entity:""}, kinds, sim);
    const ctx=cv.getContext("2d"), dpr=window.devicePixelRatio||1;
    if(!move){ cv.width=cv.height=0; trailStage(); return; }
    // the frames worth a tile: from just before the first box to a little after the last
    let first=move.total, last=-1;
    kinds.forEach(k=>move.boxes[k].forEach((b,f)=>{ if(b){ first=Math.min(first,f); last=Math.max(last,f); } }));
    if(last<0){ first=0; last=move.total-1; }
    const shown=[]; for(let f=Math.max(first-1,0); f<=Math.min(last+3, move.total-1); f++) shown.push(f);
    // the tile's bounds, in animation units: every shown box and picture, with a margin
    const b={x0:1e9,y0:1e9,x1:-1e9,y1:-1e9}; const grow=(x,y)=>{ b.x0=Math.min(b.x0,x); b.y0=Math.min(b.y0,y); b.x1=Math.max(b.x1,x); b.y1=Math.max(b.y1,y); };
    kinds.forEach(k=>move.boxes[k].forEach(c=>{ if(c) c.forEach(p=>grow(p[0],p[1])); }));
    shown.forEach(f=>(move.frames[f]||[]).forEach(i=>{
      const s=move.syms[i], im=TRAIL.imgs[s.img]; if(!im || !im.naturalWidth) return;
      const r=s.rot*Math.PI/180, w=im.naturalWidth*s.sx, h=im.naturalHeight*s.sy;
      [[0,0],[w,0],[w,h],[0,h]].forEach(p=>grow(s.x+p[0]*Math.cos(r)-p[1]*Math.sin(r), s.y+p[0]*Math.sin(r)+p[1]*Math.cos(r)));
    }));
    if(b.x0>b.x1){ b.x0=-50; b.y0=-80; b.x1=50; b.y1=20; }
    b.x0=Math.floor((b.x0-8)/10)*10; b.y0=Math.floor((b.y0-8)/10)*10; b.x1=Math.ceil((b.x1+8)/10)*10; b.y1=Math.ceil((b.y1+8)/10)*10;
    const Z=Math.max(1, Math.min(6, 300/(b.x1-b.x0)))*Math.pow(1.25, TRAIL.zoom);
    const W=Math.round((b.x1-b.x0)*Z), H=Math.round((b.y1-b.y0)*Z), gap=6;
    const avail=Math.max($("trail-scroll").clientWidth-34, W+gap), cols=Math.max(1, Math.floor(avail/(W+gap)));
    const tiles=shown.length+1, rows=Math.ceil(tiles/cols);
    // the scripts' tiles: the same frames, then on until nothing is left; as wide as what they drew (within reason)
    let run=[], bt=b, top=rows*(H+gap)+gap+22;
    if(sim&&sim.frames.length){
      let end=-1; sim.frames.forEach((fr,i)=>{ if(fr.any||(!fr.after&&fr.f<=shown[shown.length-1])) end=i; });
      run=sim.frames.slice(shown[0], end+1);
      bt={ x0:b.x0, y0:b.y0, x1:b.x1, y1:b.y1 }; const k=1/(sim.scale||1), far=80;
      trailReach(run, (x,y)=>{ bt.x0=Math.max(Math.min(bt.x0,x*k), b.x0-far); bt.y0=Math.max(Math.min(bt.y0,y*k), b.y0-far); bt.x1=Math.min(Math.max(bt.x1,x*k), b.x1+far); bt.y1=Math.min(Math.max(bt.y1,y*k), b.y1+far); });
      bt.x0=Math.floor(bt.x0/10)*10; bt.y0=Math.floor(bt.y0/10)*10; bt.x1=Math.ceil(bt.x1/10)*10; bt.y1=Math.ceil(bt.y1/10)*10;
    }
    const Wt=Math.round((bt.x1-bt.x0)*Z), Ht=Math.round((bt.y1-bt.y0)*Z), colsT=Math.max(1, Math.floor(avail/(Wt+gap))), rowsT=Math.ceil(run.length/colsT);
    TRAIL.bounds=b; TRAIL.wide=run.length?bt:null; TRAIL.kinds=kinds;
    const cw=Math.max(cols*(W+gap), run.length?Math.min(colsT, run.length)*(Wt+gap):0, 420)+gap,
      ch=rows*(H+gap)+gap+(run.length?22+rowsT*(Ht+gap):0);
    cv.width=cw*dpr; cv.height=ch*dpr; cv.style.width=cw+"px"; cv.style.height=ch+"px";
    ctx.setTransform(dpr,0,0,dpr,0,0); ctx.imageSmoothingEnabled=false; ctx.clearRect(0,0,cw,ch);
    const at=(p,x,y)=>[x+(p[0]-b.x0)*Z, y+(p[1]-b.y0)*Z];
    const poly=(c,x,y)=>{ ctx.beginPath(); c.forEach((p,i)=>{ const q=at(p,x,y); if(i) ctx.lineTo(q[0],q[1]); else ctx.moveTo(q[0],q[1]); }); ctx.closePath(); };
    const tile=(n, f, dim, body)=>{
      const x=gap+(n%cols)*(W+gap), y=gap+Math.floor(n/cols)*(H+gap);
      ctx.save(); ctx.beginPath(); ctx.rect(x,y,W,H); ctx.clip();
      ctx.fillStyle=TRAIL_PAPER; ctx.fillRect(x,y,W,H);
      trailPose(ctx, move, f, Z, x-b.x0*Z, y-b.y0*Z, dpr, dim);
      if(TRAIL.grid) trailGrid(ctx, b, Z, x, y, W, H);
      body(x,y); ctx.restore();
    };
    const label=(t,x,y,color)=>{ ctx.font="12px "+TRAIL_FONT; ctx.fillStyle=color; ctx.fillText(t,x,y); };
    shown.forEach((f,n)=>tile(n, f, 1, (x,y)=>{
      let any=false;
      kinds.forEach((k,ki)=>{
        const col=TRAIL_COLORS[ki%TRAIL_COLORS.length], list=move.boxes[k]; let path=[];
        for(let g=f-TRAIL.back; g<=f; g++){
          const c=g>=0?list[g]:null; if(!c){ path=[]; continue; }
          path.push(at(trailMid(c),x,y)); poly(c,x,y);
          if(g<f){ ctx.strokeStyle="rgba("+col+","+(0.15+0.6*(1-(f-g)/(TRAIL.back+1))).toFixed(2)+")"; ctx.lineWidth=1; ctx.stroke(); }
          else { any=true; ctx.fillStyle="rgba("+col+",.45)"; ctx.fill(); ctx.strokeStyle=tcA(1); ctx.lineWidth=2; ctx.stroke(); }
        }
        if(path.length>1 && list[f]){ ctx.beginPath(); path.forEach((p,i)=>{ if(i) ctx.lineTo(p[0],p[1]); else ctx.moveTo(p[0],p[1]); }); ctx.strokeStyle="rgba(255,235,120,.9)"; ctx.lineWidth=2; ctx.stroke(); }
      });
      label("frame "+(f+1), x+8, y+H-8, TRAIL_INK); if(!any) label("no box", x+W-52, y+H-8, TC.red);
    }));
    // every frame's box on one pose, numbered
    tile(shown.length, shown[shown.length>>1], 0.35, (x,y)=>{
      kinds.forEach((k,ki)=>{
        const col=TRAIL_COLORS[ki%TRAIL_COLORS.length], list=move.boxes[k]; let lastAt=null; const mids=[];
        list.forEach(c=>{ if(c){ poly(c,x,y); ctx.strokeStyle="rgba("+col+",.9)"; ctx.lineWidth=1; ctx.stroke(); mids.push(at(trailMid(c),x,y)); } });
        if(mids.length>1){ ctx.beginPath(); mids.forEach((p,i)=>{ if(i) ctx.lineTo(p[0],p[1]); else ctx.moveTo(p[0],p[1]); }); ctx.strokeStyle="rgba(255,235,120,.6)"; ctx.lineWidth=1; ctx.stroke(); }
        list.forEach((c,g)=>{ if(!c) return; const m=at(trailMid(c),x,y);
          if(lastAt && Math.abs(m[0]-lastAt[0])+Math.abs(m[1]-lastAt[1])<10) return;     // (a box that has not moved is numbered once)
          ctx.font="590 11px "+TRAIL_FONT; ctx.fillStyle=tcA(1); ctx.fillText(g+1, m[0]-4, m[1]+4); lastAt=m; });
      });
      label("Boxes", x+8, y+H-8, TRAIL_MUTED);
    });
    TRAIL.runTop=run.length?top-22:0; trailStage(); trailLanes(); trkPics();
    if(!run.length) return;
    label("Trail Scripts", gap+2, top-7, TRAIL_MUTED);
    const off=TRAIL.tile||(TRAIL.tile=document.createElement("canvas")); off.width=Wt*dpr; off.height=Ht*dpr;
    const o=off.getContext("2d"), per=Z*dpr/(sim.scale||1);
    run.forEach((fr,n)=>{
      const B=[per, -bt.x0*Z*dpr-fr.x*per, -bt.y0*Z*dpr-fr.y*per];      // (the tile follows the fighter)
      const x=gap+(n%colsT)*(Wt+gap), y=top+Math.floor(n/colsT)*(Ht+gap);
      o.setTransform(1,0,0,1,0,0); o.globalAlpha=1; o.clearRect(0,0,off.width,off.height); o.imageSmoothingEnabled=false;
      trailPaint(o, fr.layers.back, B, 1, 0);
      trailPose(o, move, fr.f, Z, -bt.x0*Z, -bt.y0*Z, dpr, fr.after?0.4:1);
      trailPaint(o, fr.layers.front, B, 1, 0); trailPaint(o, fr.layers.screen, B, 1, 0); o.setTransform(1,0,0,1,0,0); o.globalAlpha=1;
      ctx.save(); ctx.beginPath(); ctx.rect(x,y,Wt,Ht); ctx.clip();
      ctx.fillStyle=TRAIL_PAPER; ctx.fillRect(x,y,Wt,Ht); ctx.drawImage(off, x, y, Wt, Ht);
      if(TRAIL.grid) trailGrid(ctx, bt, Z, x, y, Wt, Ht);
      label(fr.after?"+"+fr.after+" after":"frame "+(fr.f+1), x+8, y+Ht-8, fr.after?TRAIL_MUTED:TRAIL_INK); ctx.restore();
    });
  }

  // ── the large picture: the frame the timeline is on. the game's own drawing of it when the Game switch has
  // one, else what this page's run of the scripts draws, else the pose alone; with the grid and the boxes over it

  // ── a library file that is not an entity, opened: a picture or a sound takes the stage, in the opening the panels leave.
  // a picture is drawn pixel for pixel on a checkerboard; a sound is its shape, played from a glass tray, a click to seek
  // the timeline counts a sound in the game's frames
  var FILE_FPS=60, fileSeeking=false;      // (var: the playhead code above reads them, whenever it runs)
  function fileFrames(){ const v=TRAIL.view; if(!v) return 1; const snd=v.file.sound, len=snd?snd.seconds:(v.audio&&isFinite(v.audio.duration)?v.audio.duration:0); return v.kind==="sound"?Math.max(1, Math.ceil(len*FILE_FPS)):1; }
  // the timeline while a file is open: one lane, as long as the file (a sound's frames with its shape in it; a picture, one frame)
  function fileLanes(box){
    const v=TRAIL.view, N=fileFrames(), cw=parseFloat(getComputedStyle(box).getPropertyValue("--cw"))||8, at=f=>"calc(var(--cw) * "+f+")", name=v.file.path.split("/").pop();
    TRAIL.most=N; if(TRAIL.frame>N) TRAIL.frame=N; box.style.setProperty("--n", N);
    const step=[1,5,10,30,60,120,300,600,1200].find(st=>st*cw>=44)||3600;
    let ticks=""; for(let f=1;f<=N;f++){ if(f===1||f%step===0) ticks+="<span style='left:"+at(f-0.5)+";'>"+f+"</span>"; }
    let h="<div class='tv-lane' style='height:16px;'><div class='hd'></div><div class='tv-ruler'>"+ticks+"</div></div>";
    const sound=v.kind==="sound";
    h+="<div class='tv-lane sel file-lane' data-file='1'><div class='hd'><span class='dot' style='background:var(--accent);'></span><span class='nm' title='"+trailEsc(v.file.path)+"'>"+trailEsc(name)+"</span></div>"
      +"<div class='tv-track'><div class='tv-key file-key' style='left:0;width:"+at(N)+";'>"+(sound?"<canvas id='file-wave'></canvas>":(v.img&&v.img.src?"<img src='"+v.img.src+"' alt=''>":""))+"</div></div></div>";
    box.innerHTML=h+"<div id='trail-head' class='tv-head'></div>";
    if(sound&&!box.dataset.fileScroll){ box.dataset.fileScroll="1"; box.addEventListener("scroll", ()=>{ if(TRAIL.view) fileWave(); }, { passive:true }); }
    if(sound) fileWave();
    // a press on the frames goes to that frame (and the sound with it); dragging scrubs
    box.onpointerdown=e=>{
      if(e.button!==0) return; const track=box.querySelector(".file-lane .tv-track"); if(!track) return;
      const to=ev=>{ const r=track.getBoundingClientRect(); return 1+Math.floor(Math.max(0, Math.min(0.9999, (ev.clientX-r.left)/r.width))*N); };
      trailSeek(to(e)); try{ box.setPointerCapture(e.pointerId); }catch(x){}
      box.onpointermove=ev=>{ const n=to(ev); if(n!==TRAIL.frame) trailSeek(n); }; box.onpointerup=box.onpointercancel=()=>{ box.onpointermove=box.onpointerup=box.onpointercancel=null; };
    };
    TRAIL.lanesN=N; trailHead(); fileTimeLabel();
  }
  // the sound's shape in its lane: only the part in view is drawn (the lane is a cell a frame, so a long sound is far wider than any canvas)
  function fileWave(){
    const v=TRAIL.view, cv=$("file-wave"), box=$("trail-lanes"); if(!v||!cv||!box||!v.file.sound) return; const key=cv.parentNode, N=fileFrames(), p=v.file.sound.peaks, n=p.length/2;
    const cw=key.getBoundingClientRect().width/N||8, dpr=window.devicePixelRatio||1, left=Math.max(0, box.scrollLeft), W=Math.max(2, Math.min(N*cw-left, box.clientWidth-200)), H=key.clientHeight||15;
    cv.style.left=left+"px"; cv.style.width=W+"px"; cv.width=Math.round(W*dpr); cv.height=Math.round(H*dpr);
    const c=cv.getContext("2d"); c.setTransform(dpr, 0, 0, dpr, 0, 0); c.fillStyle=tcA(.8);
    for(let x=0;x<W;x++){ const a=(left+x)/(N*cw), b=(left+x+1)/(N*cw), i0=Math.floor(a*n), i1=Math.max(i0+1, Math.floor(b*n)); let lo=0, hi=0;
      for(let i=i0;i<i1&&i<n;i++){ lo=Math.min(lo, p[i*2]); hi=Math.max(hi, p[i*2+1]); } const y0=H/2-hi*(H/2-1), y1=H/2-lo*(H/2-1); c.fillRect(x, y0, 1, Math.max(.5, y1-y0)); }
  }
  function fileTimeLabel(){ const el=$("trail-time-label"), v=TRAIL.view; if(el&&v) el.textContent=v.kind==="sound"?TRAIL.frame+" / "+fileFrames():"1 / 1"; }
  function fileOpen(f){
    fileClose(true); const sound=f.url.indexOf("data:audio")===0;
    TRAIL.view={ kind:sound?"sound":"picture", file:f }; TRAIL.panX=TRAIL.panY=0;
    if(sound){ const a=new Audio(f.play||f.url); a.loop=!!TRAIL.viewLoop; a.addEventListener("ended", ()=>fileTick()); a.addEventListener("pause", ()=>{ fileTrayPlayIcon(false); fileTray(); }); a.addEventListener("play", ()=>fileTrayPlayIcon(true)); a.addEventListener("timeupdate", ()=>{ if(TRAIL.view&&TRAIL.view.audio===a) fileTick(); }); TRAIL.view.audio=a; }
    else { const im=new Image(); im.onload=()=>{ if(TRAIL.view&&TRAIL.view.img===im){ trailStage(); trailVars(); } }; im.src=f.url; TRAIL.view.img=im; }
    TRAIL.frame=1; ED.sel={ kind:"file", file:f }; trailVars(); fileTray(); trailLanes(); trailStage();
  }
  function fileClose(quiet){ const v=TRAIL.view; if(!v) return; if(v.audio){ v.audio.pause(); v.audio.removeAttribute("src"); } TRAIL.view=null; cancelAnimationFrame(TRAIL.viewRaf); fileTrayPlayIcon(false); if(!quiet){ fileTray(); TRAIL.frame=1; TRAIL.lanesN=-1; trailStage(); trailLanes(); } }
  function filePlay(){ const v=TRAIL.view; if(!v||!v.audio) return; if(v.audio.paused){ if(v.audio.ended) v.audio.currentTime=0; v.audio.play().catch(()=>fileTrayPlayIcon(false)); fileTrayPlayIcon(true); fileTick(); } else { v.audio.pause(); fileTrayPlayIcon(false); } fileTray(); }
  function fileLoop(){ TRAIL.viewLoop=!TRAIL.viewLoop; const v=TRAIL.view; if(v&&v.audio) v.audio.loop=TRAIL.viewLoop; fileTray(); }
  function fileTick(){ cancelAnimationFrame(TRAIL.viewRaf); const v=TRAIL.view; if(!v||!v.audio) return;
    const f=Math.min(fileFrames(), 1+Math.floor(v.audio.currentTime*FILE_FPS)); if(f!==TRAIL.frame){ fileSeeking=true; trailSeek(f); fileSeeking=false; } else trailStage();
    fileTrayTime(); fileTimeLabel(); fileTrayPlayIcon(!v.audio.paused); if(!v.audio.paused) TRAIL.viewRaf=requestAnimationFrame(fileTick); else fileTray(); }
  function fileTrayPlayIcon(on){ const b=$("trail-play"); if(b){ b.innerHTML=TRAIL_ICONS[on?"pause":"play"]; b.title=on?"Pause":"Play"; } }
  function fileClock(t){ t=Math.max(0, t||0); const m=Math.floor(t/60), s=t-m*60; return m+":"+(s<10?"0":"")+s.toFixed(t<10?2:1); }
  function fileTray(){
    const st=document.querySelector(".tv-stage"); if(!st) return; let tray=$("file-tray"); const v=TRAIL.view, sound=v&&v.kind==="sound";
    st.classList.toggle("fileview", !!v); document.body.classList.toggle("fileview", !!v);
    if(!sound){ if(tray) tray.style.display="none"; return; }
    if(!tray){ tray=document.createElement("div"); tray.id="file-tray"; tray.className="tb-group file-tray"; st.appendChild(tray); }
    const playing=!v.audio.paused;
    tray.innerHTML="<button class='tv-ic' onclick='filePlay()' title='"+(playing?"Pause":"Play")+" (Space)'>"+(playing?"<svg viewBox='0 0 24 24' aria-hidden='true'><path d='M8 5v14M16 5v14' stroke-width='3'/></svg>":"<svg viewBox='0 0 24 24' aria-hidden='true'><path d='M8 5l11 7-11 7V5z' fill='currentColor'/></svg>")+"</button>"
      +"<span id='file-time' class='file-time'></span>"
      +"<button class='tv-ic"+(TRAIL.viewLoop?" on":"")+"' onclick='fileLoop()' title='Loop'><svg viewBox='0 0 24 24' aria-hidden='true'><path d='M17 2l3 3-3 3M4 11V9a4 4 0 0 1 4-4h12M7 22l-3-3 3-3M20 13v2a4 4 0 0 1-4 4H4'/></svg></button>";
    tray.style.display=""; fileTrayTime();
  }
  function fileTrayTime(){ const el=$("file-time"), v=TRAIL.view; if(!el||!v||!v.audio) return; const snd=v.file.sound; el.textContent=fileClock(v.audio.currentTime)+" / "+fileClock(snd?snd.seconds:v.audio.duration); }
  function fileDown(e){
    const v=TRAIL.view; if(!v||!v.audio||!v.geo) return; const cv=$("trail-stage"), r=cv.getBoundingClientRect(), snd=v.file.sound, len=snd?snd.seconds:v.audio.duration;
    const seek=ev=>{ const t=Math.max(0, Math.min(1, (ev.clientX-r.left-v.geo.x0)/v.geo.w)); if(isFinite(len)){ v.audio.currentTime=t*len; fileSeeking=true; trailSeek(Math.min(fileFrames(), 1+Math.floor(t*len*FILE_FPS))); fileSeeking=false; fileTrayTime(); fileTimeLabel(); } };
    seek(e); const move=ev=>seek(ev), up=()=>{ window.removeEventListener("pointermove", move); window.removeEventListener("pointerup", up); };
    window.addEventListener("pointermove", move); window.addEventListener("pointerup", up);
  }
  function fileStage(ctx, W, H){
    const v=TRAIL.view, c=stageClear(), CW=Math.max(80, W-c.l-c.r), CH=Math.max(60, H-c.t-c.b), cx=c.l+CW/2+(TRAIL.panX||0), cy=c.t+CH/2+(TRAIL.panY||0);
    const css=getComputedStyle(document.documentElement), accent=css.getPropertyValue("--accent").trim()||"#D9805F", name=v.file.path.split("/").pop();
    const t=$("ed-title"), u=$("ed-sub"); if(t&&t.textContent!==name) t.textContent=name; if(u) u.textContent=v.kind==="sound"?"Sound":"Picture"; fileTimeLabel();
    ctx.font="11px "+TRAIL_FONT; ctx.textAlign="center";
    if(v.kind==="picture"){
      const im=v.img; if(!im||!im.naturalWidth){ ctx.textAlign="left"; return; }
      const fit=Math.min(CW*0.86/im.naturalWidth, CH*0.86/im.naturalHeight), z=(fit>=1?Math.max(1, Math.floor(fit)):fit)*(ZOOM.stage.v/100);
      const w=Math.round(im.naturalWidth*z), h=Math.round(im.naturalHeight*z), x=Math.round(cx-w/2), y=Math.round(cy-h/2), sq=8;
      ctx.save(); ctx.beginPath(); ctx.rect(x, y, w, h); ctx.clip();
      for(let yy=0; yy<h; yy+=sq) for(let xx=0; xx<w; xx+=sq){ ctx.fillStyle=((xx/sq+yy/sq)&1)?tcA(.08):tcA(.03); ctx.fillRect(x+xx, y+yy, sq, sq); }
      ctx.restore(); ctx.imageSmoothingEnabled=false; ctx.drawImage(im, x, y, w, h);
      ctx.strokeStyle=tcA(.16); ctx.lineWidth=1; ctx.strokeRect(x-.5, y-.5, w+1, h+1);
      ctx.fillStyle=TRAIL_MUTED; ctx.fillText(im.naturalWidth+" × "+im.naturalHeight+(Math.abs(z-1)>.001?"  ·  "+Math.round(z*100)+"%":""), cx, y+h+18); ctx.textAlign="left"; return;
    }
    const snd=v.file.sound, a=v.audio;
    if(!snd){ ctx.font="13px "+TRAIL_FONT; ctx.fillStyle=TRAIL_MUTED; ctx.fillText("This sound does not decode", cx, cy); ctx.textAlign="left"; return; }
    const p=snd.peaks, n=p.length/2, x0=Math.round(c.l+32+(TRAIL.panX||0)), ww=Math.max(40, Math.round(CW-64)), hh=Math.min(CH*0.56, 280)*(ZOOM.stage.v/100), mid=Math.round(cy);
    const at=a&&snd.seconds?Math.min(1, a.currentTime/snd.seconds):0, played=x0+ww*at; v.geo={ x0:x0, w:ww };
    ctx.fillStyle=tcA(.08); ctx.fillRect(x0, mid, ww, 1);
    for(let px=0; px<ww; px+=2){
      const i0=Math.floor(px/ww*n), i1=Math.max(i0+1, Math.floor((px+2)/ww*n)); let lo=0, hi=0;
      for(let i=i0; i<i1&&i<n; i++){ lo=Math.min(lo, p[i*2]); hi=Math.max(hi, p[i*2+1]); }
      const y0=mid-hi*hh/2, y1=mid-lo*hh/2; ctx.fillStyle=(x0+px)<played?accent:tcA(.42); ctx.fillRect(x0+px, Math.floor(y0), 1.5, Math.max(1, y1-y0));
    }
    // a ruler of seconds under it, at a step that keeps its marks apart
    const steps=[0.05,0.1,0.25,0.5,1,2,5,10,15,30,60,120], step=steps.find(st=>ww/snd.seconds*st>=72)||300, base=mid+hh/2+18;
    ctx.fillStyle=TRAIL_MUTED; for(let s2=0; s2<=snd.seconds+1e-6; s2+=step){ const xx=Math.round(x0+ww*s2/snd.seconds); ctx.fillRect(xx, base-12, 1, 5); ctx.fillText(fileClock(s2).replace(/\.0+$/, ""), xx, base+2); }
    ctx.fillStyle=accent; ctx.fillRect(Math.round(played)-1, mid-hh/2-10, 2, hh+20); ctx.textAlign="left";
  }

  // ── A STAGE. Fraymakers puts a stage's backgrounds in its StageStats: a `backgrounds` list, each naming an animation
  // (`animationId`) of the content it gives (`spriteContent`), how much it pans with the camera (`xPanMultiplier`,
  // `yPanMultiplier`) and whether it is in front (`foreground`). the editor reads that list from the stats script the
  // manifest gives the stage, draws each background's animation behind the stage's own art (in front, for a foreground
  // one), and pans each by its own multiplier as the stage is dragged, so they slide against each other as in the game
  function stageOpen(){ const now=trailNow(); return !!(now&&now.move&&edIsStage(now.move.entity)); }
  function stageMove(stem, name){ const d=TRAIL.data; return d.moves[stem+"::"+name]||(stem===TRAIL.home?d.moves[name]:null); }
  function stageBgParse(text){
    const t=String(text||"").replace(/\/\/[^\n]*/g, ""), i=t.search(/\bbackgrounds\s*:\s*\[/); if(i<0) return [];
    const j=t.indexOf("[", i); let depth=0, k=j; for(; k<t.length; k++){ if(t[k]==="[") depth++; else if(t[k]==="]"&&!--depth) break; }
    const body=t.slice(j+1, k), objs=[]; let d2=0, from=-1;
    for(let q=0; q<body.length; q++){ const ch=body[q]; if(ch==="{"){ if(!d2) from=q; d2++; } else if(ch==="}"){ d2--; if(!d2&&from>=0){ objs.push(body.slice(from+1, q)); from=-1; } } }
    return objs.map(o=>{ const get=key=>{ const m=new RegExp("\\b"+key+"\\s*:\\s*([^,\\n]+)").exec(o); return m?m[1].trim():null; }, num=(key, v)=>{ const x=parseFloat(get(key)); return isFinite(x)?x:v; };
      const cid=/getContent\(\s*["']([^"']+)/.exec(o);
      const yes=key=>/^true/.test(get(key)||""), mode=/ParallaxMode\.(\w+)/.exec(get("mode")||"");
      return { anim:String(get("animationId")||"").replace(/["']/g, ""), content:cid?cid[1]:null, mode:mode?mode[1]:"PAN", x:num("xPanMultiplier", 1), y:num("yPanMultiplier", 1),
        scale:num("scaleMultiplier", 1), front:yes("foreground"), depth:num("depth", 0), dx:num("offsetX", 0), dy:num("offsetY", 0),
        w:num("originalBGWidth", -1), h:num("originalBGHeight", -1), loopX:yes("horizontalScroll")?num("loopWidth", 0):0, loopY:yes("verticalScroll")?num("loopHeight", 0):0 }; })
      .filter(b=>b.anim).sort((a, b)=>b.depth-a.depth);      // (deepest first, so the nearer ones are drawn over them)
  }
  function stageBgs(){
    const d=TRAIL.data, now=trailNow(); if(!d||!now||!now.move||!edIsStage(now.move.entity)) return null; const stem=now.move.entity, ent=(d.entities||[]).find(e=>e.file===stem); if(!ent) return null;
    let m=null; try{ m=JSON.parse(d.manifestText||"null"); }catch(x){} const content=(m&&m.content)||[], c=content.find(x=>x.id===ent.id&&x.objectStatsId), path=c&&(d.scriptIds||{})[c.objectStatsId]; if(!path) return null;
    const text=TRAIL.edits["file:"+path]!==undefined?TRAIL.edits["file:"+path]:TRAIL.docs[path];
    if(text===undefined){ ED.statAsked=ED.statAsked||{}; if(!ED.statAsked[path]){ ED.statAsked[path]=true; ipcSend("@@trail:file:"+JSON.stringify({ project:d.path, path:path })); } return null; }
    // each background is an animation of the entity its content names (the stage's own, as a rule)
    const list=stageBgParse(text).map(b=>{ const e=b.content&&(d.entities||[]).find(x=>x.id===b.content); return Object.assign(b, { stem:e?e.file:stem }); });
    const want=list.filter(b=>!stageMove(b.stem, b.anim)).map(b=>b.stem+"::"+b.anim).filter(k=>TRAIL.also.indexOf(k)<0);
    if(want.length&&ED.bgAsked!==d.path+"|"+want.join()){ ED.bgAsked=d.path+"|"+want.join(); want.forEach(k=>TRAIL.also.push(k)); ipcSend("@@trail:reload:"+JSON.stringify({ project:d.path, also:TRAIL.also })); }
    return list.map(b=>Object.assign(b, { move:stageMove(b.stem, b.anim) })).filter(b=>b.move&&b.move!==now.move);
  }
  // a background moves by its share of the camera's movement (the pan), at its own scale; one that repeats (a loop size on
  // an axis with scrolling on, or BOUNDS, which repeats at the background's own size) is drawn again each loop across the view
  // where the game's camera works: the stage's camera box (the box of that type in its animation) and its centre, else the
  // camera's start as its stats give it
  function stageCamera(move, f){
    // (the camera box is whichever layer has that type, whatever it is named: read from the box's corners)
    if(!stageOpen()) return null; const r=move.boxes&&move.boxes[trailBoxKey("CAMERA_BOX")], k=r&&(r[f]||r.find(Boolean)), xs=k?k.map(p=>p[0]):[], ys=k?k.map(p=>p[1]):[];
    const c=k&&k.length?{ x:Math.min.apply(null, xs), y:Math.min.apply(null, ys), width:Math.max.apply(null, xs)-Math.min.apply(null, xs), height:Math.max.apply(null, ys)-Math.min.apply(null, ys) }:null;
    const text=Object.keys(TRAIL.docs||{}).filter(p=>/stats/i.test(p)).map(p=>TRAIL.docs[p]).find(t=>/\bbackgrounds\s*:/.test(t||"")), num=(k, v)=>{ const m=new RegExp("\\b"+k+"\\s*:\\s*(-?[\\d.]+)").exec(text||""); return m?parseFloat(m[1]):v; };
    const vw=640, vh=360;      // (the game's view at zoom 1: the closest the camera gets)
    if(c&&c.width&&c.height){ const x0=c.x, y0=c.y, x1=x0+c.width, y1=y0+c.height;      // (a box's x and y are its corner; its pivot is only what it turns about)
      // how far it zooms: in to the stats' least height, out until the view fills the box on one side
      const s0=Math.max(0.01, num("minZoomHeight", vh)/vh), s1=Math.max(s0, Math.min((x1-x0)/vw, (y1-y0)/vh));
      return { x:(x0+x1)/2, y:(y0+y1)/2, box:{ x0:x0, y0:y0, x1:x1, y1:y1 }, vw:vw, vh:vh, s0:s0, s1:s1, s:1 }; }
    return TRAIL.data?{ x:num("startX", 0), y:num("startY", 0), box:null, vw:vw, vh:vh }:null;
  }
  // what the game can show: outside the camera box dimmed, the game's view (at its zoom) framed where its camera would be for this one,
  // and a side of the box red while the view is past where the camera stops on that side (the backgrounds are held there)
  function stageReach(ctx, cam, view, Z, ox, oy, W, H){
    const b=cam.box, x0=ox+b.x0*Z, y0=oy+b.y0*Z, x1=ox+b.x1*Z, y1=oy+b.y1*Z, hit=(view&&view.hit)||{}, s=cam.s||1, r=stageRound(x1-x0, y1-y0);
    const boxPath=()=>{ if(r) ctx.roundRect(x0, y0, x1-x0, y1-y0, r); else ctx.rect(x0, y0, x1-x0, y1-y0); };
    ctx.save();
    // outside the camera box: darkened (lightly over the backdrop running on)
    ctx.fillStyle=cam.filled?"rgba(10,10,9,.3)":"rgba(10,10,9,.45)"; ctx.beginPath(); ctx.rect(0, 0, W, H); boxPath(); ctx.fill("evenodd");
    // held to the game's camera: outside its view darkened too
    if(cam.held&&view){ ctx.fillStyle="rgba(10,10,9,.35)"; ctx.beginPath(); ctx.rect(0, 0, W, H); ctx.rect(ox+(view.cx-cam.vw*s/2)*Z, oy+(view.cy-cam.vh*s/2)*Z, cam.vw*s*Z, cam.vh*s*Z); ctx.fill("evenodd"); }
    const red=getComputedStyle(document.documentElement).getPropertyValue("--red").trim()||"#FF6961";
    [["l", x0, y0+r, x0, y1-r], ["r", x1, y0+r, x1, y1-r], ["t", x0+r, y0, x1-r, y0], ["b", x0+r, y1, x1-r, y1]].forEach(([k, a, c, d, e])=>{ if(!hit[k]) return;
      ctx.beginPath(); ctx.moveTo(a, c); ctx.lineTo(d, e); ctx.strokeStyle=red; ctx.lineWidth=3; ctx.stroke(); });
    if(view){ const fx=ox+(view.cx-cam.vw*s/2)*Z, fy=oy+(view.cy-cam.vh*s/2)*Z; ctx.setLineDash([6, 5]); ctx.strokeStyle=tcA(.6); ctx.lineWidth=1;
      ctx.strokeRect(Math.round(fx)+.5, Math.round(fy)+.5, Math.round(cam.vw*s*Z), Math.round(cam.vh*s*Z)); }
    ctx.restore();
  }
  // a camera box's corner radius, on screen (0: square corners)
  function stageRound(w, h){ return TRAIL.roundCam?Math.max(0, Math.min(w, h)*0.08):0; }
  // the backdrop runs on: past where the back backgrounds (drawn on a layer of their own) end, their edge colours carry
  // straight on, then fade into their overall colour, over a distance set by the backdrop's own size (the same at any zoom)
  function stageBackdropRun(lay, W, H, dpr){
    const mk=(w, h)=>{ const c=document.createElement("canvas"); c.width=w; c.height=h; const x=c.getContext("2d"); x.imageSmoothingEnabled=true; x.imageSmoothingQuality="high"; return c; };
    const src=lay.canvas, k=8, a=mk(Math.max(1, Math.ceil(src.width/k)), Math.max(1, Math.ceil(src.height/k))), ac=a.getContext("2d"); ac.drawImage(src, 0, 0, a.width, a.height);
    const px=ac.getImageData(0, 0, a.width, a.height).data; let x0=a.width, y0=a.height, x1=-1, y1=-1, r=0, g=0, b=0, n=0;
    for(let y=0;y<a.height;y++) for(let x=0;x<a.width;x++){ const q=(y*a.width+x)*4, al=px[q+3]; if(!al) continue; r+=px[q]*al; g+=px[q+1]*al; b+=px[q+2]*al; n+=al;
      if(al>200){ if(x<x0) x0=x; if(x>x1) x1=x; if(y<y0) y0=y; if(y>y1) y1=y; } }
    if(x1<0||!n) return null; if(x1-x0>2){ x0++; x1--; } if(y1-y0>2){ y0++; y1--; }      // (one cell in from where they end: the edge's own colour, not its fade)
    const avg=[r/n, g/n, b/n], u=k/dpr, R={ x:x0*u, y:y0*u, w:(x1-x0+1)*u, h:(y1-y0+1)*u };
    // the backdrop averaged to a few cells, its edge cells carried out across the view, each cell fading to the overall
    // colour by how far it is from the backdrop
    const cells=12, sw=Math.max(2, Math.round(cells*Math.min(1, R.w/R.h))), sh=Math.max(2, Math.round(cells*Math.min(1, R.h/R.w))), cw=R.w/sw, ch=R.h/sh;
    const sm=mk(sw, sh); sm.getContext("2d").drawImage(src, R.x*dpr, R.y*dpr, R.w*dpr, R.h*dpr, 0, 0, sw, sh); const sp=sm.getContext("2d").getImageData(0, 0, sw, sh).data;
    const pl=Math.ceil(R.x/cw)+1, pr=Math.ceil((W-R.x-R.w)/cw)+1, pt=Math.ceil(R.y/ch)+1, pb=Math.ceil((H-R.y-R.h)/ch)+1, ew=sw+pl+pr, eh=sh+pt+pb;
    const ex=mk(ew, eh), ec=ex.getContext("2d"), out=ec.createImageData(ew, eh), o=out.data, reach=Math.max(sw, sh)*0.6;      // (how far the edge colour carries, in cells)
    for(let y=0;y<eh;y++) for(let x=0;x<ew;x++){
      const cx=Math.min(sw-1, Math.max(0, x-pl)), cy=Math.min(sh-1, Math.max(0, y-pt)), dx=Math.max(0, pl-x, x-(pl+sw-1)), dy=Math.max(0, pt-y, y-(pt+sh-1));
      const t=Math.min(1, Math.hypot(dx, dy)/reach), f=t*t*(3-2*t), q=(cy*sw+cx)*4, w=(y*ew+x)*4;
      for(let c=0;c<3;c++) o[w+c]=sp[q+c]*(1-f)+avg[c]*f; o[w+3]=255; }
    ec.putImageData(out, 0, 0);
    return { img:ex, x:R.x-pl*cw, y:R.y-pt*ch, w:ew*cw, h:eh*ch };
  }
  // the backdrop's layer and its run, kept while the view and each background's frame stay the same
  var STAGE_RUN=null, STAGE_PICS=0;
  // a background is the camera's: its own origin sits where the camera started (the camera box's centre) and moves by its share
  // (the pan multipliers) of how far the view is from there, at its own scale; one that repeats (a loop size on an axis with
  // scrolling on, or BOUNDS, which repeats at the background's own size) is drawn again each loop across the view
  function stageBgDraw(ctx, b, n, Z, ox, oy, dpr, view){
    const total=Math.max(1, b.move.total||1), z=Z*(b.scale||1), f=(n-1)%total, cv=ctx.canvas, W=cv.width/dpr, H=cv.height/dpr;
    let bx, by;
    if(view){ bx=view.sx-(view.cx-view.c0x)*b.x*Z+b.dx*Z; by=view.sy-(view.cy-view.c0y)*b.y*Z+b.dy*Z; }
    else { const px=TRAIL.panX||0, py=TRAIL.panY||0; bx=ox-px*(1-b.x)+b.dx*Z; by=oy-py*(1-b.y)+b.dy*Z; }
    const lx=(b.loopX||(b.mode==="BOUNDS"&&b.w>0?b.w:0))*z, ly=(b.loopY||(b.mode==="BOUNDS"&&b.h>0?b.h:0))*z;
    const span=(o, step, size)=>step>=4?[Math.floor((-o-step)/step), Math.ceil((size-o)/step)]:[0, 0];
    const [i0, i1]=span(bx, lx, W), [j0, j1]=span(by, ly, H);
    for(let i=i0;i<=i1;i++) for(let j=j0;j<=j1;j++) trailPose(ctx, b.move, f, z, bx+i*lx, by+j*ly, dpr, 1);
  }
  function stagePan(e){
    const x0=e.clientX, y0=e.clientY, px=TRAIL.panX||0, py=TRAIL.panY||0, cv=$("trail-stage"); cv.style.cursor="grabbing";
    const move=ev=>{ TRAIL.panX=px+ev.clientX-x0; TRAIL.panY=py+ev.clientY-y0; trailStage(); }, up=()=>{ cv.style.cursor=""; window.removeEventListener("pointermove", move); window.removeEventListener("pointerup", up); };
    window.addEventListener("pointermove", move); window.addEventListener("pointerup", up);
  }
  // how much of the stage's left and right the floating panels cover (only when detached: attached, they sit beside it)
  function stageClear(){
    // (a small screen: the stage runs on under the toolbar, which floats over it, so the part under the toolbar is kept clear too)
    const top=document.documentElement.dataset.compact?Math.round(($("screen-trail").querySelector(".tv-bar")||{ offsetHeight:52 }).offsetHeight)+8:60;
    // (the columns' sizes are read from the inline style dkLay sets them in: asking the computed style instead restyles the
    // page in the middle of a frame, every frame a panel moves)
    if(document.documentElement.dataset.layout!=="detached") return { l:0, r:0, t:document.documentElement.dataset.compact?top:0, b:0 }; const st=$("dk-root").style, fv=DK.flowVars||{}, v=k=>parseFloat(fv[k]||st.getPropertyValue(k));
    return { l:16+(v("--dk-lw")||-8), r:16+(v("--dk-rw")||-8), t:top, b:16+(v("--dk-bh")||-8)+(v("--ph-ih")||0) };
  }
  // the toolbar's title: the animation open, and the entity it belongs to
  function edTitle(now){ const t=$("ed-title"), u=$("ed-sub"); if(!t) return; const name=now&&now.name?String(now.name).split("::").pop():"", ent=now&&now.move&&now.move.entity?String(now.move.entity).replace(/\.entity$/i, ""):"";
    if(t.textContent!==name) t.textContent=name; if(u.textContent!==ent) u.textContent=ent; }
  function trailStage(){
    const d=TRAIL.data, cv=$("trail-stage"), now=trailNow(); if(!cv) return; const ctx=cv.getContext("2d"), dpr=window.devicePixelRatio||1; phStripSoon();
    // (its size is read after layout, so a draw made while panels or the window were resizing used the size before; when the
    // box has changed it is drawn again here, after layout and before the frame is shown, so no frame shows it stretched. one
    // just after the layout changed shape puts the view round the origin again, since that was worked out on the size before)
    if(!cv._ro&&window.ResizeObserver){ cv._ro=new ResizeObserver(es=>{ const r=es[es.length-1].contentRect, w=Math.round(r.width), h=Math.round(r.height);
      if(w===cv._W&&h===cv._H) return; cv._W=w; cv._H=h;
      if(DK.reOrigin&&performance.now()-DK.reOrigin<600&&trailNow()){ TRAIL.originWant=true; TRAIL.panX=TRAIL.panY=0; zoomSet("stage", 100); }
      trailStage(); }); cv._ro.observe(cv); }
    if(cv._W===undefined){ cv._W=cv.clientWidth; cv._H=cv.clientHeight; }
    const W=cv._W||600, H=cv._H||400; if(cv.width!==Math.round(W*dpr)||cv.height!==Math.round(H*dpr)){ cv.width=Math.round(W*dpr); cv.height=Math.round(H*dpr); }
    ctx.setTransform(dpr,0,0,dpr,0,0); ctx.globalAlpha=1; ctx.globalCompositeOperation="source-over"; ctx.imageSmoothingEnabled=false;
    if(!TRAIL.view) edTitle(now);
    if(TRAIL.liveOn&&(TRAIL.liveState==="ready"||TRAIL.retuned)){ if(GAMEVIEW.mac) ctx.clearRect(0,0,W,H); return; }        // (the game's own picture is the stage while it plays the move: nothing of the page's is drawn over it)
    ctx.fillStyle=TRAIL_PAPER; ctx.fillRect(0,0,W,H); if(TRAIL.view){ fileStage(ctx, W, H); return; } if(!d||!now||!now.move){ $("trail-time-label").textContent=""; return; }
    const move=now.move, sim=now.entry&&TRAIL.run?trailSimNow():null;
    // how long the timeline is: the animation, and the frames after it that the trails draw
    const most=Math.max(move.total, sim?sim.frames.length:0);
    TRAIL.most=most; if(TRAIL.frame>most) TRAIL.frame=most; if(TRAIL.lanesN!==most) trailLanes();
    const n=TRAIL.frame, after=Math.max(0, n-move.total), f=Math.min(n, move.total)-1;
    const ran=sim&&sim.frames[n-1];
    const cam=stageCamera(move, f), b=cam&&cam.box?cam.box:(TRAIL.wide||TRAIL.bounds||{ x0:-80, y0:-120, x1:80, y1:40 });
    const clear=stageClear(), CW=Math.max(80, W-clear.l-clear.r);      // (detached: the panels float over the stage's sides)
    const CH=Math.max(60, H-clear.t-clear.b), fitB=Math.min(CW/(b.x1-b.x0), CH/(b.y1-b.y0)); let Z=fitB*(ZOOM.stage.v/100);
    // held to the game's camera: zoomed only as far in and out as it goes, its view (fitted to the stage) only where it can be
    // free, the backgrounds are drawn as the game would at the nearest zoom it can have (the canvas taken as its screen)
    // (a stage just opened: held to the game's camera, at its widest, round the middle of its camera box)
    const fresh=!!(TRAIL.stageFresh&&cam&&cam.box); TRAIL.stageFresh=false; if(fresh){ TRAIL.camLock=true; TRAIL.originWant=false; TRAIL.panX=TRAIL.panY=0; }
    const held=!!(TRAIL.camLock&&cam&&cam.box), fit1=cam&&cam.box?Math.min(CW/cam.vw, CH/cam.vh):1;
    if(cam&&cam.box) cam.s=fresh?cam.s1:Math.max(cam.s0, Math.min(cam.s1, fit1/Z));
    if(held){ cam.held=true; Z=fit1/cam.s; ZOOM.stage.v=Z/fitB*100;
      document.querySelectorAll('.zm[data-zoom="stage"] .pct').forEach(e=>{ e.textContent=Math.round(ZOOM.stage.v)+"%"; }); }
    if(TRAIL.originWant&&!held){ TRAIL.originWant=false;      // (an entity just opened: its origin at the middle, zoomed out as far as it takes for all of it to show round that)
      const Zo=Math.min(CW/2/Math.max(1, -b.x0, b.x1), CH/2/Math.max(1, -b.y0, b.y1)); if(Zo<Z){ Z=Zo; ZOOM.stage.v=Z/fitB*100; document.querySelectorAll('.zm[data-zoom="stage"] .pct').forEach(e=>{ e.textContent=Math.round(ZOOM.stage.v)+"%"; }); }
      TRAIL.panX=(b.x0+b.x1)/2*Z; TRAIL.panY=(b.y0+b.y1)/2*Z; }
    const w=(b.x1-b.x0)*Z, h=(b.y1-b.y0)*Z; let x=clear.l+(CW-w)/2+(TRAIL.panX||0), y=clear.t+(CH-h)/2+(TRAIL.panY||0), ox=x-b.x0*Z, oy=y-b.y0*Z, edge=null;
    if(held){ const hx=cam.vw*cam.s/2, hy=cam.vh*cam.s/2, bx=cam.box, cl=(v, a, c)=>a<=c?Math.max(a, Math.min(c, v)):(a+c)/2, near=(v, a)=>Math.abs(v-a)<0.5/Z;
      const cx=(clear.l+CW/2-ox)/Z, cy=(clear.t+CH/2-oy)/Z, nx=cl(cx, bx.x0+hx, bx.x1-hx), ny=cl(cy, bx.y0+hy, bx.y1-hy);
      TRAIL.panX=(TRAIL.panX||0)+(cx-nx)*Z; TRAIL.panY=(TRAIL.panY||0)+(cy-ny)*Z; x+=(cx-nx)*Z; y+=(cy-ny)*Z; ox=x-b.x0*Z; oy=y-b.y0*Z;
      edge={ l:near(nx, bx.x0+hx), r:near(nx, bx.x1-hx), t:near(ny, bx.y0+hy), b:near(ny, bx.y1-hy) }; }      // (a side it has stopped against)
    TRAIL.drawn={ x:ox, y:oy, z:Z };
    if(TRAIL.grid) trailGridKept(ctx, { x0:-ox/Z, y0:-oy/Z, x1:(W-ox)/Z, y1:(H-oy)/Z }, Z, 0, 0, W, H);      // (the grid runs the whole stage, under the floating panels too)
    if(ED.snapGuide){      // (the origin's line a dragged piece has snapped to)
      ctx.save(); ctx.strokeStyle="rgba(224,122,95,0.95)"; ctx.lineWidth=2;
      if(ED.snapGuide.x){ const gx=Math.round(ox)+0.5; ctx.beginPath(); ctx.moveTo(gx, 0); ctx.lineTo(gx, H); ctx.stroke(); }
      if(ED.snapGuide.y){ const gy=Math.round(oy)+0.5; ctx.beginPath(); ctx.moveTo(0, gy); ctx.lineTo(W, gy); ctx.stroke(); }
      ctx.restore();
    }
    const bgs=stageBgs(), view=cam&&(bgs||cam.box)?{ sx:clear.l+CW/2, sy:clear.t+CH/2, c0x:cam.x, c0y:cam.y }:null;
    if(view){ const s=cam.s||1, r=cam.box?{ x0:cam.box.x0+cam.vw*s/2, x1:cam.box.x1-cam.vw*s/2, y0:cam.box.y0+cam.vh*s/2, y1:cam.box.y1-cam.vh*s/2 }:null;
      if(r){ if(r.x0>r.x1) r.x0=r.x1=(cam.box.x0+cam.box.x1)/2; if(r.y0>r.y1) r.y0=r.y1=(cam.box.y0+cam.box.y1)/2; }
      view.cx=(view.sx-ox)/Z; view.cy=(view.sy-oy)/Z;      // (the backgrounds go where the game's camera would be: held inside its reach at that zoom)
      if(edge) view.hit=edge;
      else if(r){ view.hit={ l:view.cx<r.x0, r:view.cx>r.x1, t:view.cy<r.y0, b:view.cy>r.y1 };      // (a side the view is past: the game's camera, and its backgrounds, stop there)
        view.cx=Math.max(r.x0, Math.min(r.x1, view.cx)); view.cy=Math.max(r.y0, Math.min(r.y1, view.cy)); view.sx=ox+view.cx*Z; view.sy=oy+view.cy*Z; } }
    const Zb=cam&&cam.box?Z*cam.s:Z;      // (the game keeps its backgrounds at their screen size however far it zooms out)
    const back=bgs?bgs.filter(b=>!b.front):[], run=!!(TRAIL.bgRun&&cam&&cam.box&&back.length);
    if(run){
      const key=[W, H, dpr, Zb, ox, oy, view?view.cx:0, view?view.cy:0].map(v=>Math.round(v*100)).join()+"|"+back.map(b=>b.stem+"::"+b.anim+":"+((n-1)%Math.max(1, b.move.total||1))).join();
      const same=STAGE_RUN&&STAGE_RUN.key===key&&STAGE_RUN.pics===STAGE_PICS&&STAGE_RUN.edits===TRAIL.edits&&STAGE_RUN.moves.length===back.length&&STAGE_RUN.moves.every((m, i)=>m===back[i].move);
      if(!same){ const lc=document.createElement("canvas"); lc.width=cv.width; lc.height=cv.height; const lay=lc.getContext("2d"); lay.setTransform(dpr,0,0,dpr,0,0); lay.imageSmoothingEnabled=false;
        back.forEach(b=>stageBgDraw(lay, b, n, Zb, ox, oy, dpr, view)); STAGE_RUN={ key:key, pics:STAGE_PICS, edits:TRAIL.edits, moves:back.map(b=>b.move), lay:lc, fill:stageBackdropRun(lay, W, H, dpr) }; }
      const c=STAGE_RUN; cam.filled=!!c.fill; ctx.save();
      if(c.fill){ ctx.imageSmoothingEnabled=true; ctx.imageSmoothingQuality="high"; ctx.drawImage(c.fill.img, c.fill.x, c.fill.y, c.fill.w, c.fill.h); }
      ctx.setTransform(1,0,0,1,0,0); ctx.imageSmoothingEnabled=false; ctx.drawImage(c.lay, 0, 0); ctx.restore(); }
    else back.forEach(b=>stageBgDraw(ctx, b, n, Zb, ox, oy, dpr, view));
    ctx.save(); if(!bgs){ ctx.beginPath(); ctx.rect(x,y,w,h); ctx.clip(); }
    if(!bgs&&!stageOpen()&&((TRAIL.data.entities||[]).find(e=>e.file===move.entity)||{}).kind==="CHARACTER"){      // (a fighter's shadow on the ground under it, smaller and fainter the higher it is)
      let minX=1e9, maxX=-1e9, maxY=-1e9;
      (move.frames[f]||[]).forEach(i=>{
        const sy=move.syms[i], im=sy&&TRAIL.imgs[sy.img]; if(!im||!im.width) return;
        const r=(sy.rot||0)*Math.PI/180, c=Math.cos(r), sn=Math.sin(r), sw=im.width*(sy.sx==null?1:sy.sx), sh=im.height*(sy.sy==null?1:sy.sy);
        [[0,0],[sw,0],[sw,sh],[0,sh]].forEach(q=>{ const wx=sy.x+q[0]*c-q[1]*sn, wy=sy.y+q[0]*sn+q[1]*c; minX=Math.min(minX, wx); maxX=Math.max(maxX, wx); maxY=Math.max(maxY, wy); });
      });
      if(minX<maxX){
        const cx=(minX+maxX)/2, span=Math.max(12, (maxX-minX)*0.42), elev=Math.max(0, -maxY), s=Math.max(0.35, 1-elev/180), a=Math.max(0.08, 0.28*s);
        ctx.save(); ctx.fillStyle="rgba(0,0,0,"+a.toFixed(2)+")";
        ctx.beginPath(); ctx.ellipse(ox+cx*Z, oy+2, span*Z*s, Math.max(2.5, span*0.16*Z*s), 0, 0, Math.PI*2); ctx.fill(); ctx.restore();
      }
    }
    if(ran){
      const per=Z*dpr/(sim.scale||1), B=[per, ox*dpr-ran.x*per, oy*dpr-ran.y*per];
      trailPaint(ctx, ran.layers.back, B, 1, 0); if(!after){ trailOnion(ctx, move, f, Z, ox, oy, dpr); edGroupPics(ctx, now, f, Z, ox, oy, dpr); } trailPose(ctx, move, f, Z, ox, oy, dpr, after?0.4:1);
      trailPaint(ctx, ran.layers.front, B, 1, 0); trailPaint(ctx, ran.layers.screen, B, 1, 0); ctx.setTransform(dpr,0,0,dpr,0,0); ctx.globalAlpha=1;
    } else { trailOnion(ctx, move, f, Z, ox, oy, dpr); edGroupPics(ctx, now, f, Z, ox, oy, dpr); trailPose(ctx, move, f, Z, ox, oy, dpr, 1); }
    TRAIL.geo={ Z:Z, ox:ox, oy:oy }; if(!cv.onpointerdown){ cv.onpointerdown=edStageDown; cv.addEventListener("pointermove", edStageHover); }
    if(!after) (TRAIL.kinds=trailGroupKinds(now)).forEach((k,ki)=>{
      if((move.layers||[]).some(l=>l.type==="COLLISION_BOX"&&l.kind&&trailBoxKey(l.kind)===k&&l.hidden)) return;
      const col=TRAIL_COLORS[ki%TRAIL_COLORS.length], list=move.boxes[k]||[], at=p=>[ox+p[0]*Z, oy+p[1]*Z]; let path=[];
      const poly=c=>{ ctx.beginPath(); c.forEach((p,i)=>{ const q=at(p); if(i) ctx.lineTo(q[0],q[1]); else ctx.moveTo(q[0],q[1]); }); ctx.closePath(); };
      for(let g=f-TRAIL.back; g<=f; g++){
        const c=g>=0?list[g]:null; if(!c){ path=[]; continue; }
        path.push(at(trailMid(c))); poly(c);
        if(g<f){ ctx.strokeStyle="rgba("+col+","+(0.15+0.6*(1-(f-g)/(TRAIL.back+1))).toFixed(2)+")"; ctx.lineWidth=1; ctx.stroke(); }
        else { ctx.fillStyle="rgba("+col+",.3)"; ctx.fill(); ctx.strokeStyle=tcA(1); ctx.lineWidth=2; ctx.stroke(); }
      }
      if(path.length>1&&list[f]){ ctx.beginPath(); path.forEach((p,i)=>{ if(i) ctx.lineTo(p[0],p[1]); else ctx.moveTo(p[0],p[1]); }); ctx.strokeStyle="rgba(255,235,120,.9)"; ctx.lineWidth=2; ctx.stroke(); }
    });
    if(!after) edStageLayers(ctx, move, f, Z, ox, oy);
    ctx.restore(); if(bgs) bgs.filter(b=>b.front).forEach(b=>stageBgDraw(ctx, b, n, Zb, ox, oy, dpr, view));
    shStageDraw(ctx, move, f, Z, ox, oy);      // (a script helper's handle and what it makes, wherever on the stage it is put)
    if(cam&&cam.box) stageReach(ctx, cam, view, Z, ox, oy, W, H);
    $("trail-time-label").textContent=(after?"+"+after+" after":n+" / "+move.total);
    trailHead();
  }

  // ── TRAIL RUNNER ─────────────────────────────────────────────────────────
  // the project's own trail scripts, run in a worker of their own that has nothing but the language (`trailWorker`): a
  // project is anyone's, and its scripts are not to reach this page. their text is turned into JavaScript as written
  // (only the spellings that differ are changed: loops over a range or a list, declarations,
  // switch, optional arguments) and given stand-ins for the engine calls they make: a fighter
  // playing the listed move frame by frame, pictures, containers, the camera. a call with no
  // stand-in stops the run and is shown as the reason, never guessed at.
  function trailTokens(code){
    const out=[], n=code.length; let i=0;
    const ops=["...",">>>=",">>>","<<=",">>=","==","!=","<=",">=","&&","||","++","--","+=","-=","*=","/=","%=","&=","|=","^=","<<",">>","=>"];
    while(i<n){
      const c=code[i];
      if(c===" "||c==="\t"||c==="\n"||c==="\r"){ i++; continue; }
      if(c==="/"&&code[i+1]==="/"){ while(i<n&&code[i]!=="\n") i++; continue; }
      if(c==="/"&&code[i+1]==="*"){ i=code.indexOf("*/",i+2); i=i<0?n:i+2; continue; }
      if(c==='"'||c==="'"){ let j=i+1; while(j<n&&code[j]!==c){ if(code[j]==="\\") j++; j++; } out.push({t:"s",v:code.slice(i,j+1)}); i=j+1; continue; }
      let m=/^(0[xX][0-9a-fA-F]+|\d+(\.\d+)?([eE][+-]?\d+)?)/.exec(code.slice(i,i+40));
      if(m){ out.push({t:"n",v:m[0]}); i+=m[0].length; continue; }
      m=/^[A-Za-z_$][A-Za-z0-9_$]*/.exec(code.slice(i,i+120));
      if(m){ out.push({t:"i",v:m[0]}); i+=m[0].length; continue; }
      const op=ops.find(o=>code.startsWith(o,i)); if(op){ out.push({t:"p",v:op}); i+=op.length; continue; }
      out.push({t:"p",v:c}); i++;
    }
    return out;
  }
  function trailToJs(code){
    const T=trailTokens(code), out=[], swap={}, scopes=[new Set()]; let params=null, loops=0;
    const opens=v=>v==="("||v==="["||v==="{", closes=v=>v===")"||v==="]"||v==="}";
    const close=i=>{ let d=0; for(let j=i;j<T.length;j++){ if(T[j].t!=="p") continue; if(opens(T[j].v)) d++; else if(closes(T[j].v)){ d--; if(d===0) return j; } } return T.length-1; };
    for(let i=0;i<T.length;i++){
      const k=T[i], v=k.v, id=k.t==="i", p=k.t==="p", next=T[i+1];
      if(swap[i]!==undefined){ out.push(swap[i]); continue; }
      if(id&&v==="for"&&next&&next.v==="("&&T[i+2]&&T[i+2].t==="i"&&T[i+3]&&T[i+3].v==="in"){
        const end=close(i+1), name=T[i+2].v; let dots=-1, d=0;
        for(let j=i+4;j<end;j++){ const w=T[j]; if(w.t!=="p") continue; if(opens(w.v)) d++; else if(closes(w.v)) d--; else if(w.v==="..."&&d===0){ dots=j; break; } }
        if(dots>=0){ const e="__end"+(loops++); out.push("for (let "+name+" = ("); swap[dots]="), "+e+" = ("; swap[end]="); "+name+" < "+e+"; "+name+"++)"; }
        else { out.push("for (let "+name+" of ("); swap[end]="))"; }
        i+=3; continue;
      }
      if(id&&v==="function"){
        let j=i+1; if(T[j]&&T[j].t==="i") j++;
        if(T[j]&&T[j].v==="("){ const end=close(j); params=[]; for(let q=j+1;q<end;q++){ if(T[q].t==="i") params.push(T[q].v); if(T[q].v==="?") swap[q]=""; } }
        out.push(v); continue;
      }
      if(p&&v==="{"){ scopes.push(new Set(params||[])); params=null; out.push(v); continue; }
      if(p&&v==="}"){ if(scopes.length>1) scopes.pop(); out.push(v); continue; }
      // a name declared twice in one block is, the second time, just set
      if(id&&v==="var"&&next&&next.t==="i"){ const top=scopes[scopes.length-1]; if(top.has(next.v)) continue; top.add(next.v); out.push("let"); continue; }
      // a case ends where the next begins
      if(id&&(v==="case"||(v==="default"&&next&&next.v===":"))){ out.push(T[i-1]&&T[i-1].v==="{"?v:"break; "+v); continue; }
      out.push(v);
    }
    return out.join(" ");
  }
  // text made from a value reads as it does in the game ("{a : 1, b : 2}"), which the scripts rely on. (only ever in the
  // worker: it changes what every object there says)
  function trailRealm(){
    const show=v=>{
      if(v===null||v===undefined) return "null"; if(typeof v==="function") return "#fun";
      if(Array.isArray(v)) return "["+Array.prototype.map.call(v, show).join(",")+"]";
      if(typeof v==="object") return "{"+Object.keys(v).map(k=>k+" : "+show(v[k])).join(", ")+"}";
      return String(v);
    };
    const add=(name, fn)=>Object.defineProperty(Array.prototype, name, { value:fn, enumerable:false, writable:true });
    Object.prototype.toString=function(){ return show(this); }; Array.prototype.toString=function(){ return show(this); };
    add("remove", function(x){ const i=this.indexOf(x); if(i<0) return false; this.splice(i,1); return true; });
    add("copy", function(){ return this.slice(); }); add("contains", function(x){ return this.indexOf(x)>=0; });
    add("insert", function(i,x){ this.splice(i,0,x); });
  }
  // a thing on the display list, as the scripts use one
  class TrailNode {
    constructor(){ this.x=0; this.y=0; this.scaleX=1; this.scaleY=1; this.rotation=0; this.alpha=1; this.visible=true; this.kids=[]; this.parent=null; this.filters=[]; this.shaders=[]; this.dead=false; }
    addChild(c){ if(c.parent) c.remove(); c.parent=this; this.kids.push(c); return c; }
    addChildAt(c,i){ if(c.parent) c.remove(); c.parent=this; this.kids.splice(i,0,c); return c; }
    removeChild(c){ if(c.parent===this) c.remove(); }
    remove(){ const p=this.parent; if(p){ const i=p.kids.indexOf(this); if(i>=0) p.kids.splice(i,1); this.parent=null; } }
    addFilter(f){ this.filters.push(f); } addShader(s){ this.shaders.push(s); }
    isDisposed(){ return this.dead; } kill(){ this.dead=true; this.remove(); } dispose(){ this.kill(); }
  }
  class TrailSprite extends TrailNode { constructor(entity){ super(); this.entity=entity; this.currentAnimation=null; this.currentFrame=1; } }
  function trailBoxKey(t){ return String(t).split(".").pop().toUpperCase().replace("BOX","").replace(/_/g,""); }
  function trailWorld(d){
    const run=d.run||{}, stats=run.stats||{};
    const names=()=>new Proxy({}, { get:(_,k)=>typeof k==="string"?k:undefined });
    const W={ logs:[], front:new TrailNode(), back:new TrailNode(), screen:new TrailNode(), tickEnd:[], camMoved:[], objects:[], vfx:[], seed:20261203, scale:stats.baseScaleX||1, x:0, y:0 };
    const rand=()=>{ W.seed=(W.seed*1103515245+12345)&0x7fffffff; return W.seed/0x7fffffff; };
    const owner=W.owner={ exports:{}, anim:"", frame:1, move:null,
      getAnimation:()=>owner.anim, getCurrentFrame:()=>owner.frame, getTotalFrames:()=>owner.move?owner.move.total:1, getHitstop:()=>0,
      // (between moves it stands. the game's own names say which of its animations play in the air)
      inState:s=>s==="STAND"&&!owner.move, isOnFloor:()=>!/^aerial_|^special_\w+_air/.test(owner.anim),
      isFacingRight:()=>true, getX:()=>W.x, getY:()=>W.y, hasAnimation:n=>d.names.includes(n),
      getGameObjectStat:n=>stats[n]===undefined?null:stats[n],
      // the head is at the top of the frame's hurt boxes, at the fighter's size (measured in the game, standing and in the air)
      getEcbHeadY:()=>{ const top=owner.move&&owner.move.hurtTop?owner.move.hurtTop[owner.frame-1]:null; return (top==null?-(stats.floorHeadPosition||0):top)*W.scale; },
      getCollisionBoxes:type=>{ const list=owner.move&&owner.move.raw&&owner.move.raw[trailBoxKey(type)]; const b=list&&list[owner.frame-1]; return b?[b]:[]; } };
    const camera={ getX:()=>W.x, getY:()=>W.y, getZoomScaleX:()=>1, getZoomScaleY:()=>1, getForegroundContainer:()=>W.screen,
      addEventListener:(e,f)=>{ W.camMoved.push(f); }, removeEventListener:(e,f)=>{ W.camMoved=W.camMoved.filter(x=>x!==f); } };
    const sprite=content=>{ const id=content&&content.id; if(!(run.sprites||{})[id]) W.logs.push("viewer: no entity \""+id+"\" was read, so its pictures are missing"); return new TrailSprite(id); };
    const match={ getCamera:()=>camera,
      addEventListener:(e,f)=>{ if(e==="TICK_END") W.tickEnd.push(f); else W.logs.push("viewer: the scripts listen for "+e+", which is never sent here"); },
      removeEventListener:(e,f)=>{ W.tickEnd=W.tickEnd.filter(x=>x!==f); },
      createCustomApiObject:(content,who)=>W.make(content,who),
      createVfx:st=>{ const s=sprite(st.spriteContent), root=new TrailNode(); s.currentAnimation=st.animation;
        s.x=st.x||0; s.y=st.y||0; s.scaleX=st.scaleX==null?1:st.scaleX; s.scaleY=st.scaleY==null?1:st.scaleY; s.rotation=st.rotation||0; root.addChild(s);
        (st.layer==="CHARACTERS_BACK"?W.back:W.front).addChild(root);
        const anim=((run.sprites||{})[s.entity]||{})[st.animation]; W.vfx.push({ root, sprite:s, total:anim?anim.total:1 });
        return { getViewRootContainer:()=>root, getSprite:()=>s, playFrame:n=>{ s.currentFrame=n; } }; } };
    const stage={ getForegroundEffectsContainer:()=>W.front, getCharactersBackContainer:()=>W.back };
    const given={ match, stage, Sprite:{ create:sprite }, Container:{ create:()=>new TrailNode() }, Random:{ getFloat:(a,b)=>a+(b-a)*rand(), getInt:(a,b)=>Math.floor(a+(b-a+1)*rand()) },
      Engine:{ log:m=>W.logs.push(String(m)) }, CollisionBoxType:names(), CState:names(), MatchEvent:names(), CameraEvent:names(), VfxLayer:names(),
      VfxStats:function(o){ Object.assign(this,o); }, HsbcColorFilter:function(){ this.hue=0; this.saturation=0; }, SolidColorShader:function(){ this.color=0xFFFFFF; },
      Math:Object.assign(Object.create(Math), { calculateSpeed:(x,y)=>Math.sqrt(x*x+y*y) }), trace:()=>{} };
    const keys=Object.keys(given);
    W.script=(text, more)=>new Function(keys.concat(more||[]).join(","), text);
    W.make=(content,who)=>{
      const id=content&&content.id, code=d.edited[id]!==undefined?d.edited[id]:(run.objects||{})[id]; if(code==null) throw new Error("the manifest has no scripted object \""+id+"\"");
      const js=d.js.get(code)||trailToJs(code); d.js.set(code, js);
      const self={ exports:{}, getOwner:()=>who, getResource:()=>({ getContent:name=>({ id:name }) }) };
      const api=W.script(js+"\nreturn { initialize: typeof initialize===\"function\"?initialize:null, update: typeof update===\"function\"?update:null, trails: ()=>typeof trails===\"undefined\"||!trails?[]:trails };", ["self"])
        .apply(null, keys.map(k=>given[k]).concat([self]));
      W.objects.push(api); if(api.initialize) api.initialize(); return self;
    };
    W.value=text=>W.script("return ("+trailToJs(text)+");").apply(null, keys.map(k=>given[k]));
    W.tick=()=>{
      W.objects.slice().forEach(o=>{ if(o.update) o.update(); }); W.tickEnd.slice().forEach(f=>f({})); W.camMoved.slice().forEach(f=>f({}));
      W.vfx=W.vfx.filter(v=>{ if(++v.sprite.currentFrame>v.total){ v.root.remove(); return false; } return true; });
    };
    return W;
  }
  // the display list as flat drawing steps, in world units: a picture ({img, m, a, color}) or a
  // group the engine flattens into one picture before fading it ({group, a})
  function trailFlatten(d, node, M, alpha, out){
    if(!node.visible||!(node.alpha>0)) return;
    const r=node.rotation*Math.PI/180, cs=Math.cos(r), sn=Math.sin(r), a=alpha*node.alpha;
    const mul=(A,L)=>[A[0]*L[0]+A[2]*L[1], A[1]*L[0]+A[3]*L[1], A[0]*L[2]+A[2]*L[3], A[1]*L[2]+A[3]*L[3], A[0]*L[4]+A[2]*L[5]+A[4], A[1]*L[4]+A[3]*L[5]+A[5]];
    const N=mul(M, [cs*node.scaleX, sn*node.scaleX, -sn*node.scaleY, cs*node.scaleY, node.x, node.y]);
    if(node.filters.length&&node.kids.length){ const group=[]; node.kids.forEach(k=>trailFlatten(d,k,N,1,group)); const f=node.filters.find(x=>x.hue||x.saturation); if(group.length) out.push({ group, a, look:f?[f.hue||0, f.saturation||0]:null }); return; }
    if(node.entity!==undefined){
      const anim=((d.run.sprites||{})[node.entity]||{})[node.currentAnimation];
      if(anim&&anim.total){
        if(!N.every(isFinite)) throw new Error("the scripts draw at a place that is not a number: a setting is missing or misspelt");
        const f=Math.max(0, Math.min(anim.total-1, Math.round(node.currentFrame)-1)), tint=node.shaders.length?node.shaders[0].color:null;
        (anim.frames[f]||[]).forEach(i=>{ const s=anim.syms[i], q=s.rot*Math.PI/180;
          out.push({ img:s.img, color:tint, a:a*(s.alpha==null?1:s.alpha), m:mul(N, [s.sx*Math.cos(q), s.sx*Math.sin(q), -s.sy*Math.sin(q), s.sy*Math.cos(q), s.x, s.y]) }); });
      }
    }
    node.kids.forEach(k=>trailFlatten(d,k,N,a,out));
  }
  // plays one listed move through the project's scripts: every frame's drawing steps, what the
  // scripts logged, and why it stopped if it did (`d`: a job, as `trailJob` makes it)
  function trailSim(d){
    const index=d.index, name=d.entries[index].move, move=d.move, res={ frames:[], logs:[], error:null };
    let W=null;
    try {
      W=trailWorld(d);
      W.owner.exports.trails=W.value("["+d.entries.map(e=>e.text).join(", ")+"]");
      const asked=W.owner.exports.trails[index];
      if(!asked||asked.move!==name) throw new Error("the edited entry names another move: save it, so that move's poses and boxes are read");
      if(d.defaults.length) W.owner.exports.trailDefaults=W.value("{"+d.defaults.map(x=>x.key+": "+x.value).join(", ")+"}");
      if(d.looks) W.owner.exports.trailLooks=W.value(d.looks);
      W.make({ id:d.run.start }, W.owner); // (a move may have several entries, each with settings of its own)
      const nth=W.owner.exports.trails.slice(0, index).filter(t=>t.move===name&&t.frontBox!=null).length; res.settings=(W.owner.exports.trailSettings||[]).filter(s=>s.move===name)[nth]||null;
      for(let i=0;i<600;i++) W.tick();            // (the match runs a while before the move, as in play)
      const snap=(f, after)=>{ const L={ back:[], front:[], screen:[] };
        trailFlatten(d, W.back, [1,0,0,1,0,0], 1, L.back); trailFlatten(d, W.front, [1,0,0,1,0,0], 1, L.front); trailFlatten(d, W.screen, [1,0,0,1,W.x-320,W.y-180], 1, L.screen);   // (the screen layer, with the camera on the fighter)
        res.frames.push({ f, after, x:W.x, y:W.y, layers:L, any:L.back.length+L.front.length+L.screen.length>0 }); };
      // (the scripts run 60 times a second: twice on each frame of a project kept at 30, where the second reading the same
      // box is no sign that it was held)
      const twice=+d.fps===30, tick=()=>{ W.tick(); if(!twice) return; W.tick(); W.objects.forEach(o=>o.trails().forEach(t=>{ if(t.framesHeld===1) t.framesHeld=0; })); };
      W.owner.move=move; W.owner.anim=name;
      const path=move.path, by=path&&path[path.length-1].map((v, i)=>v-path[path.length-2][i]);      // (an example goes the way it says, then on)
      // (a projectile flies: a quarter of its trail's box a frame, where no movement is typed)
      const boxes=d.shot&&!d.vx&&!d.vy?[].concat(...[asked.frontBox, asked.backBox].filter(Boolean).map(b=>(move.raw||{})[trailBoxKey(b)]||[])).filter(Boolean):[];
      const vx=boxes.length?Math.max(boxes[0].width, boxes[0].height)*W.scale/4:d.vx, vy=d.vy;
      for(let f=1;f<=move.total;f++){ W.owner.frame=f; if(path){ W.x=path[f-1][0]; W.y=path[f-1][1]; } else { W.x+=vx; W.y+=vy; } tick(); snap(f-1, 0); }
      W.owner.anim=""; W.owner.frame=1; W.owner.move=null;       // the move is over: what is left fades
      for(let k=1;k<=40;k++){ W.x+=by?by[0]:vx; W.y+=by?by[1]:vy; tick(); snap(move.total-1, k); if(!res.frames[res.frames.length-1].any) break; }
    } catch(e){ res.error=String(e&&e.message||e); }
    if(W) res.logs=W.logs.filter((l,i,a)=>a.indexOf(l)===i); res.scale=W?W.scale:1;
    return res;
  }

  // the worker: everything it has but the language is taken away before a project's text gets near it. what stops a script
  // that asks the language itself for a file (`import`) is its frame's policy (`trailRun`)
  function trailWorker(port){
    const keep=new Set("Object Function Array Number parseFloat parseInt Infinity NaN undefined Boolean String Symbol Math JSON Map Set WeakMap WeakSet Error EvalError RangeError ReferenceError SyntaxError TypeError URIError Date RegExp Proxy Reflect isNaN isFinite Promise BigInt ArrayBuffer DataView Float32Array Float64Array Int8Array Int16Array Int32Array Uint8Array Uint8ClampedArray Uint16Array Uint32Array globalThis".split(" "));
    for(let o=globalThis; o&&o!==Object.prototype; o=Object.getPrototypeOf(o)) Reflect.ownKeys(o).forEach(k=>{ if(keep.has(k)) return; if(!Reflect.deleteProperty(o, k)) try{ Object.defineProperty(o, k, { value:undefined }); }catch(e){} });
    const say=port.postMessage.bind(port), text=JSON.stringify, runs=new Map(), js=new Map(), left=Object.keys(globalThis).concat(...["fetch", "WebSocket", "XMLHttpRequest", "importScripts", "postMessage", "Worker", "indexedDB", "navigator", "location", "self"].filter(k=>globalThis[k]!==undefined));
    trailRealm();
    // (a setting may hold anything the scripts put there: only what is plain is sent back)
    const plain=(v, n)=>v===null||["number", "string", "boolean"].includes(typeof v)?v:n>3||typeof v!=="object"?undefined:Array.isArray(v)?v.slice(0, 200).map(x=>plain(x, n+1)):Object.fromEntries(Object.keys(v).slice(0, 200).map(k=>[k, plain(v[k], n+1)]));
    port.onmessage=e=>{
      const d=e.data; if(d.ping){ say({ pong:true }); return; } if(d.put){ runs.set(d.key, d.put); if(runs.size>4) runs.delete(runs.keys().next().value); return; }
      if(js.size>40) js.clear(); d.js=js; d.run=runs.get(d.key); const res=trailSim(d); res.settings=plain(res.settings, 0); say({ id:d.id, res:text(res) }); };
    if(left.length) throw new Error("still there: "+left.join(" ")); say({ ready:true });
  }

  // ── asking it. one job at a time; of several asked for in the same place while one runs, the last
  const RUN={ frame:null, port:null, ready:false, now:null, wait:new Map(), n:0, keys:new WeakMap(), key:0, sent:new Set(), clock:0 }, RUN_MOST=3000;
  const RUN_LONG="the scripts ran too long and were stopped";
  function trailRun(){
    if(RUN.frame) return; const code="("+trailWorkerText()+")", f=RUN.frame=document.createElement("iframe"), ch=new MessageChannel();
    f.setAttribute("sandbox", "allow-scripts"); f.style.display="none";
    f.srcdoc="<meta http-equiv='Content-Security-Policy' content=\"default-src 'none'; script-src 'unsafe-inline' 'unsafe-eval'; worker-src blob:\">"
      +inFrame("onmessage=function(e){ onmessage=null; var w=new Worker(URL.createObjectURL(new Blob(["+JSON.stringify(code+"()")+"], { type:'text/javascript' }))); w.onerror=function(x){ parent.postMessage({ trailRun:String(x.message||'no worker') }, '*'); }; w.postMessage(0, [e.ports[0]]); };");
    f.onload=()=>{ if(RUN.frame===f) f.contentWindow.postMessage(0, "*", [ch.port2]); };
    RUN.port=ch.port1; RUN.ready=false; RUN.sent.clear(); document.body.appendChild(f); trailWatch(15000, "the preview could not start");
    ch.port1.onmessage=e=>{ if(RUN.frame!==f) return; const m=e.data||{}; if(m.ready===true){ RUN.ready=true; clearTimeout(RUN.clock); trailNext(); } else if(m.pong===true){ if(!RUN.now) clearTimeout(RUN.clock); } else if(RUN.now&&m.id===RUN.now.job.id) trailEnd(trailTaken(m.res)); };
  }
  function trailWorkerText(){ return "function(){ \"use strict\"; "+"onmessage=function(e){ onmessage=null; trailWorker(e.ports[0]); }; "+[trailTokens, trailToJs, trailRealm, TrailNode, TrailSprite, trailBoxKey, trailWorld, trailFlatten, trailSim, trailWorker].map(String).join("\n")+"\n}"; }
  window.addEventListener("message", e=>{ if(RUN.frame&&e.source===RUN.frame.contentWindow&&e.data&&e.data.trailRun) trailStop("the preview could not start: "+String(e.data.trailRun).slice(0, 200)); });
  function trailWatch(ms, why){ clearTimeout(RUN.clock); RUN.clock=setTimeout(()=>trailStop(why), ms); }      // (a script that never ends says nothing to wait for)
  // the worker let go of, whatever it is doing, and what it was asked answered with why
  function trailStop(why){ const f=RUN.frame, was=RUN.ready; clearTimeout(RUN.clock); RUN.frame=RUN.port=null; RUN.ready=false; if(f) f.remove(); const no=()=>({ frames:[], logs:[], error:why, settings:null, scale:1, stopped:true });
    if(!was){ const all=[RUN.now, ...RUN.wait.values()].filter(Boolean); RUN.now=null; RUN.wait.clear(); all.forEach(q=>q.then(no())); return; } trailEnd(no()); }
  function trailEnd(res){ const q=RUN.now; clearTimeout(RUN.clock); RUN.now=null; try{ if(q) q.then(res); } finally{ trailNext();
    // (with nothing more to ask it is asked for a sign: a script can answer and still go on with something that never ends)
    if(RUN.ready&&!RUN.now){ trailWatch(RUN_MOST, RUN_LONG); RUN.port.postMessage({ ping:true }); } } }
  function trailNext(){
    if(RUN.now||!RUN.wait.size) return; if(!RUN.frame) return trailRun(); if(!RUN.ready) return;
    const slot=["main", "look"].find(k=>RUN.wait.has(k))||[...RUN.wait.keys()].sort((a, b)=>(a==="tile")-(b==="tile"))[0], q=RUN.now=RUN.wait.get(slot); RUN.wait.delete(slot);
    if(!RUN.sent.has(q.job.key)){ RUN.sent.add(q.job.key); while(RUN.sent.size>4) RUN.sent.delete(RUN.sent.values().next().value); RUN.port.postMessage({ key:q.job.key, put:q.run }); }
    trailWatch(RUN_MOST, RUN_LONG); RUN.port.postMessage(q.job);
  }
  function trailAsk(slot, asked, then){ if(asked.error){ then({ frames:[], logs:[], error:asked.error, settings:null, scale:1 }); return; } asked.job.id=++RUN.n; asked.then=then; RUN.wait.set(slot, asked); trailNext(); }
  // what comes back is a project's word: it is taken as numbers and text and nothing else. (it comes as one text of a length
  // that can be read: as an object it could be made to hold itself over and over, and never be read to its end)
  function trailTaken(r){
    const num=v=>Number.isFinite(v)?v:0, list=(v, n)=>Array.isArray(v)?v.slice(0, n):[]; try{ r=typeof r==="string"&&r.length<4e7?JSON.parse(r):{ error:"the scripts draw more than can be shown" }; }catch(e){ r=null; } r=r&&typeof r==="object"?r:{};
    const steps=(v, deep)=>list(v, 5000).filter(s=>s&&typeof s==="object").map(s=>Array.isArray(s.group)?{ group:deep<8?steps(s.group, deep+1):[], a:num(s.a), look:Array.isArray(s.look)?[num(s.look[0]), num(s.look[1])]:null }
      :{ img:String(s.img), color:s.color==null?null:num(Number(s.color)), a:num(s.a), m:[0,1,2,3,4,5].map(i=>num((s.m||[])[i])) });
    const plain=(v, n)=>typeof v==="number"||typeof v==="string"||typeof v==="boolean"?v:Array.isArray(v)&&n<4?v.slice(0, 200).map(x=>plain(x, n+1)):null;
    return { frames:list(r.frames, 5000).map(f=>{ const L=f.layers||{}; return { f:num(f.f), after:num(f.after), x:num(f.x), y:num(f.y), any:f.any===true, layers:{ back:steps(L.back, 0), front:steps(L.front, 0), screen:steps(L.screen, 0) } }; }),
      logs:list(r.logs, 200).map(l=>String(l).slice(0, 500)), error:r.error?String(r.error).slice(0, 500):null, scale:num(r.scale)||1,
      settings:r.settings&&typeof r.settings==="object"?Object.fromEntries(Object.keys(r.settings).slice(0, 200).map(k=>[k, plain(r.settings[k], 0)])):null };
  }
  // a job: the entry `index` of `d` played (`over`: with another text, another list of looks, or by itself)
  function trailJob(d, index, over){
    over=over||{}; const entry=d.entries[index], move=over.move||d.moves[entry.move], run=d.run&&d.run.kit?trailKitRun(d.run):d.run;      // (an SSF2 project runs the built-in kit)
    if(!run||!run.start) return { error:"the scripts were not read, so nothing is run" }; if(!move) return { error:"the animation was not read" };
    const text=i=>i===index&&over.text!==undefined?over.text:TRAIL.edits["entry:"+i]!==undefined?TRAIL.edits["entry:"+i]:d.entries[i].text, list=over.alone?[index]:d.entries.map((e, i)=>i).filter(i=>i===index||!entryGone(i)&&(!over.near||d.entries[i].move===entry.move)), edited={};
    Object.keys(run.objects||{}).forEach(id=>{ const t=TRAIL.edits["obj:"+id]; if(t!==undefined) edited[id]=t; }); Object.assign(edited, over.scripts);
    let key=RUN.keys.get(run); if(!key) RUN.keys.set(run, key=++RUN.key);
    return { run:run, job:{ key:key, index:list.indexOf(index), entries:list.map(i=>({ move:d.entries[i].move, text:text(i) })), names:Object.keys(d.moves), move:{ total:move.total, raw:move.raw, hurtTop:move.hurtTop, path:move.path }, edited:edited,
      defaults:(d===TRAIL.data?trkDefaults():d.defaults||[]).map(x=>({ key:x.key, value:x.value })), looks:d.looksRead?(over.looks!==undefined?over.looks:fxText("looks")||"[]"):null, fps:d.fps, vx:+TRAIL.vx||0, vy:+TRAIL.vy||0, shot:((d.entities||[]).find(e=>e.file===move.entity)||{}).kind==="PROJECTILE" } };
  }
  function trailKitRun(run){ if(RUN.kitOf!==run){ RUN.kitOf=run; RUN.kit=Object.assign({}, run, run.kit); } return RUN.kit; }
  // the open trail as it is drawn now: what the scripts last drew of it, until what was asked for since is there
  // (while a slider is held only the open move's trails are played and only the picture is drawn: the rest waits for it to be let go)
  function trailSimNow(){
    const d=TRAIL.data, e=TRAIL.entry, of=TRAIL.sims, was=TRAIL.shown; if(of[e]) return of[e];
    if(RUN.of!==of||RUN.entry!==e){ RUN.of=of; RUN.entry=e; trailAsk("main", trailJob(d, e, { near:TRK.held }), res=>{ if(TRAIL.data!==d) return; TRAIL.shown={ d:d, e:e, move:(d.entries[e]||{}).move, sim:res }; if(TRAIL.sims===of) of[e]=res; if(TRAIL.entry!==e) return; if(TRK.held) trailStage(); else trailDraw(); }); if(of[e]) return of[e]; }
    return was&&was.d===d&&was.e===e&&was.move===(d.entries[e]||{}).move?was.sim:null;
  }
  // the worker let go of with all it was asked: another project's scripts are never run where these were
  function trailFresh(){ const f=RUN.frame; clearTimeout(RUN.clock); RUN.frame=RUN.port=RUN.now=null; RUN.ready=false; RUN.wait.clear(); if(f) f.remove(); WELL.asked={}; }

  // ── A TRAIL THAT DOES NOT WORK: each trail on the open animation is played by itself, and what stops it or what its scripts
  // say is wrong with it is said on its layer and over its settings, with a way back to one that works
  const WELL={ seen:new Map(), asked:{}, last:{}, boxes:new WeakMap(), n:0, soon:0 };
  // what is wrong with an entry's text (null: nothing), or what it last was while that is found out. `over`: as `trailJob`'s
  function trailWrong(i, over){
    // (the boxes are a new object each time they are changed)
    const boxes=o=>{ if(!WELL.boxes.has(o)) WELL.boxes.set(o, ++WELL.n); return WELL.boxes.get(o); };
    const slot="check:"+i+":"+Object.keys(over||{}).join(); if(TRK.held) return WELL.last[slot]; const asked=trailJob(TRAIL.data, i, Object.assign({ alone:true }, over)), j=asked.job, key=j?JSON.stringify([j.key, boxes(j.move.raw||j), j.move.total, j.entries, j.looks, j.defaults, j.edited]):asked.error;
    if(!WELL.seen.has(key)){ if(WELL.asked[slot]===key) return WELL.last[slot]; WELL.asked[slot]=key; if(WELL.seen.size>400) WELL.seen.clear();
      // (a number out of its range is kept to it, and draws: that is no fault. what is said of the defaults or a look is not this trail's)
      trailAsk(slot, asked, res=>{ if(WELL.asked[slot]===key) delete WELL.asked[slot]; const said=res.logs.filter(l=>/^Trail: /.test(l)&&!/ is not from \S+ to \S+$| \(in trail\w+\)/.test(l))[0]; WELL.seen.set(key, res.error||(said?said.slice(7).replace(/ \(on [^)]*\)/, ""):null));
        if(!WELL.soon) WELL.soon=requestAnimationFrame(()=>{ WELL.soon=0; if(!TRAIL.data) return; trailLanes(); trailDraw(); }); }); }
    return WELL.seen.has(key)?WELL.last[slot]=WELL.seen.get(key):WELL.last[slot];
  }
  // (a script may well use a part of the game there is none of here. where the plain trail stops on one too it is not the trail's fault)
  function trailWhy(i){ const e=TRAIL.data.entries[i]; if(!e) return null; const why=trailWrong(i), beyond=why&&/ is not a function|variable: [A-Z]|^[A-Z]\w* is not defined/.test(why)&&trailWrong(i, { text:trkPlain(i) });
    return beyond?null:why||(TRAIL.edits["entry:"+i]===undefined&&(e.notes||[])[0])||null; }
  // the entry with nothing but what makes it a trail: its move, look, boxes and frames, and what its look leaves each move to give
  function trkPlain(i){
    const d=TRAIL.data, text=fxText("entry:"+i), move=d.entries[i].move, own=trailFields(text), get=(k, ok)=>{ const f=own.find(q=>q[0]===k); return f&&ok.test(f[1])?f[1]:null; }, box=/^(CollisionBoxType\.)?\w+$/;
    let front=get("frontBox", box), back=get("backBox", box); const now=trailNow(), out=[["move", JSON.stringify(move)]];
    // (it names no box to draw from: the one it was saved with, else one on the animation that no other trail there reads)
    if(!front){ const was=trailFields(d.entries[i].text||"").find(f=>f[0]==="frontBox"); if(was&&box.test(was[1])) front=was[1]; }
    if(!front&&now&&now.move&&now.name===move){ const read={}; edTrails(now).forEach(t=>{ if(t.i!==i){ read[t.live.front]=1; read[t.live.back]=1; } });
      const kinds=(now.move.layers||[]).filter(x=>x.type==="COLLISION_BOX"&&x.kind&&x.kind.indexOf("CUSTOM")===0).map(x=>trailBoxKey(x.kind)).filter(k=>!read[k]), mine=kinds.find(k=>k!==trailBoxKey(back||""))||kinds[0]; if(mine) front="CollisionBoxType."+mine; }
    if(back===front) back=null;
    let mode=get("mode", /^(["']).*\1$/); if(trkOn()){ const as=fxParse(text)?text:"{ "+(mode?"mode: "+mode:"")+" }"; let m=trkMode(as);
      // (a mode there is none of: the one it was saved with, else the one whose name has the most of the same words)
      const said=trkUnquote(mode), all=trkAll(); if(mode&&!all.includes(said)){ const words=said.split("_"), same=x=>x.split("_").filter(w=>words.includes(w)).length, near=all.filter(x=>x!=="CUSTOM"&&!trkLook(x)).sort((a, b)=>same(b)-same(a))[0], saved=d.entries[i].mode; if(all.includes(saved)) m=saved; else if(near&&same(near)>1) m=near; }
      const l=trkLook(m); if(l&&!(d.modeTexts||{})[l.mode]) m=trkMode("{}"); if(m==="CUSTOM") m=trkNear(trkRowOf(as)); mode=JSON.stringify(m); trailFields(trkRow(m)).forEach(f=>{ if(f[1]==='""') own.forEach(q=>{ if(q[0].indexOf(f[0])===0) out.push(q); }); }); }
    [["mode", mode], ["frontBox", front], ["backBox", back], ["frames", get("frames", /^\[\s*\d+\s*,\s*\d+\s*\]$/)]].forEach(f=>{ if(f[1]) out.push(f); }); return "{ "+out.map(f=>f[0]+": "+f[1]).join(", ")+" }";
  }
  // the strip over a trail's settings: what is wrong, and the button for whichever puts it right, tried first
  function trailStrip(){
    const box=$("trail-broken"), now=trailNow(), i=TRAIL.entry, on=!!(box&&now&&now.entry&&now.move&&!(ED.sel&&/^(file|entity|project|clip|layer)$/.test(ED.sel.kind))), why=on?trailWhy(i):null; if(!box) return; box.hidden=!why; if(!why) return;
    const plain=trkPlain(i), run=TRAIL.data.run||{}; let label="", act=null;
    if(trailWrong(i)){ const left=trailWrong(i, { text:plain }); if(left===null){ label="Reset to Defaults"; act=trailMend; } else if(left&&run.stock&&trailWrong(i, { text:plain, scripts:run.stock })===null){ label="Restore Trail Scripts"; act=trailRestore; } }
    box.innerHTML=TRAIL_ICONS.warn+"<span></span>"+(act?"<button class='inj-act'></button>":""); const t=box.querySelector("span"), b=box.querySelector("button"); t.textContent=t.title=why.charAt(0).toUpperCase()+why.slice(1); if(b){ b.textContent=label; b.onclick=act; }
  }
  function trailMend(){ const key="entry:"+TRAIL.entry; TRK.held=false; fxCommit(key, trkPlain(TRAIL.entry)); trailVars(); trailLanes(); histSoon(); }
  // the trail's own scripts as they come, as an edit like any other: undone or saved
  function trailRestore(){ Object.entries(TRAIL.data.run.stock).forEach(([id, text])=>{ if(text===TRAIL.data.run.objects[id]) delete TRAIL.edits["obj:"+id]; else TRAIL.edits["obj:"+id]=text; }); TRAIL.sims={}; trailCodeFill(); trailVars(); trailLanes(); trailDraw(); trailSaveShow(); histSoon(); }
  // a picture filled with one colour, keeping its shape (what the scripts' colour shader does)
  function trailTinted(im, guid, color){
    if(color==null||!im.naturalWidth) return im;
    const cache=TRAIL.tints||(TRAIL.tints=new Map()), key=guid+"#"+color; let c=cache.get(key);
    if(!c){ if(cache.size>3000) cache.clear(); c=document.createElement("canvas"); c.width=im.naturalWidth; c.height=im.naturalHeight; const x=c.getContext("2d");
      x.drawImage(im,0,0); x.globalCompositeOperation="source-in"; x.fillStyle="#"+("000000"+(color&0xFFFFFF).toString(16)).slice(-6); x.fillRect(0,0,c.width,c.height); cache.set(key,c); }
    return c;
  }
  // a picture turned round the colour wheel and made stronger or weaker, by the game's own sums. (a canvas filter would not
  // do: the mac's page has none)
  function trailTurned(im, key, turn){
    const cache=TRAIL.tints||(TRAIL.tints=new Map()), id=key+"~"+turn; let c=cache.get(id); if(c) return c; if(!(im.naturalWidth||im.width)) return im;
    if(cache.size>3000) cache.clear(); c=document.createElement("canvas"); c.width=im.naturalWidth||im.width; c.height=im.naturalHeight||im.height; const x=c.getContext("2d"); x.drawImage(im, 0, 0);
    const px=x.getImageData(0, 0, c.width, c.height), p=px.data, co=Math.cos(turn[0]), q=Math.sin(turn[0])/Math.sqrt(3), k=1+turn[1];
    for(let i=0;i<p.length;i+=4){ if(!p[i+3]) continue; const r=p[i], g=p[i+1], b=p[i+2], m=(r+g+b)/3*(1-co), R=r*co+m+q*(b-g), G=g*co+m+q*(r-b), U=b*co+m+q*(g-r), l=(.2126*R+.7152*G+.0722*U)*(1-k); p[i]=R*k+l; p[i+1]=G*k+l; p[i+2]=U*k+l; }
    x.putImageData(px, 0, 0); cache.set(id, c); return c;
  }
  function trailPaint(ctx, steps, B, alpha, depth, turn){
    steps.forEach(s=>{
      if(s.group){
        const pool=TRAIL.scratch||(TRAIL.scratch=[]), off=pool[depth]||(pool[depth]=document.createElement("canvas"));
        if(off.width!==ctx.canvas.width||off.height!==ctx.canvas.height){ off.width=ctx.canvas.width; off.height=ctx.canvas.height; }
        const o=off.getContext("2d"); o.setTransform(1,0,0,1,0,0); o.globalAlpha=1; o.clearRect(0,0,off.width,off.height); o.imageSmoothingEnabled=false;
        trailPaint(o, s.group, B, 1, depth+1, s.look||turn); ctx.setTransform(1,0,0,1,0,0); ctx.globalAlpha=alpha*s.a; ctx.drawImage(off,0,0); return;
      }
      const im=TRAIL.imgs[s.img]; if(!im||!im.naturalWidth) return; const m=s.m;
      ctx.setTransform(B[0]*m[0], B[0]*m[1], B[0]*m[2], B[0]*m[3], B[0]*m[4]+B[1], B[0]*m[5]+B[2]); ctx.globalAlpha=alpha*s.a; const own=trailTinted(im, s.img, s.color); ctx.drawImage(turn?trailTurned(own, s.img+"#"+s.color, turn):own, 0, 0);
    });
  }
  // how far the drawing steps of the given frames reach, in world units
  function trailReach(frames, grow){
    const walk=steps=>steps.forEach(s=>{ if(s.group){ walk(s.group); return; } const im=TRAIL.imgs[s.img]; if(!im||!im.naturalWidth) return; const m=s.m, w=im.naturalWidth, h=im.naturalHeight;
      [[0,0],[w,0],[w,h],[0,h]].forEach(p=>grow(m[0]*p[0]+m[2]*p[1]+m[4]-at.x, m[1]*p[0]+m[3]*p[1]+m[5]-at.y)); });
    let at=null; frames.forEach(fr=>{ at=fr; walk(fr.layers.back); walk(fr.layers.front); walk(fr.layers.screen); });
  }

  // ── STAGE PARALLAX PREVIEW ───────────────────────────────────────────────
  // Recreate a converted stage from its Fraymakers project (Rust sends the layer
  // list via onStagePreview). The mouse pans a virtual camera and each layer
  // shifts by `camera * rate` (rate 1 = fixed stage art, rate < 1 = parallax
  // background). Camera targets are draggable circles the camera frames.
  const STAGE = { layers:[], targets:[], mouse:{x:0.5,y:0.5}, drag:-1, loaded:false,
                  center:{x:0,y:0}, span:{x:600,y:400}, raf:0, engine:"ssf2", params:null };
  // Switch which engine drives the parallax. The per-layer rate is pulled from that engine's
  // executable at runtime (onEngineParams), not from the converter's ported output.
  function stageSetEngine(e){
    STAGE.engine=e;
    $("stage-eng-ssf2").classList.toggle("on", e==="ssf2");
    $("stage-eng-fm").classList.toggle("on", e==="fraymakers");
    STAGE.params=null; ipcSend("@@stage:engine:"+e);
  }
  window.onEngineParams = function(p){
    STAGE.params = p;
    if(p && p.error){ stageParamsPanel(p.error); stageStatus(p.error); return; }
    stageStatus("");
    stageParamsPanel(stageParamsText(p));
  };
  function clamp01h(v){ return Math.max(0, Math.min(0.5, v)); }
  // Per-layer pan rate, computed LIVE from the active engine's view size (no ported constants).
  function layerRate(l){
    if(!l.parallax) return {x:1,y:1};
    const p=STAGE.params;
    if(!p || !p.view_w) return {x:(l.rate==null?0.5:l.rate), y:(l.rate==null?0.5:l.rate)};
    // SSF2's camera auto-derives this from the layer size vs the engine view; Fraymakers has no
    // auto-pan but inherits the same value (the converter wrote it via this formula), so both
    // engines yield the same rate — the switch confirms the conversion is 1:1.
    const d=p.divisor||2, w=l.w||1, h=l.h||1;
    return { x:clamp01h((w-p.view_w)/(d*w)), y:clamp01h((h-p.view_h)/(d*h)) };
  }
  function stageParamsText(p){
    if(!p) return "";
    let s = "engine: "+(p.label||p.engine)+"\nsource: "+(p.source||"")+"\nview: "+p.view_w+"x"+p.view_h;
    if(p.fps) s += " @ "+p.fps+"fps";
    s += "   rate = "+(p.formula||"");
    if(p.modes && p.modes.length) s += "\nmodes: "+p.modes.join(", ");
    if(p.config_fields && p.config_fields.length){
      s += "\nconfig ("+p.config_fields.length+" fields pulled live): "+p.config_fields.join(", ");
    }
    if(STAGE.loaded){
      const rows = STAGE.layers.filter(l=>l.parallax && l.w).map(l=>"  "+l.name.padEnd(14)+" "+layerRate(l).x.toFixed(3));
      if(rows.length) s += "\nper-layer rate:\n"+rows.join("\n");
    }
    return s;
  }
  function stageParamsPanel(t){ const e=$("stage-params"); if(e) e.textContent=t||""; }
  function stageInfoToggle(){ const e=$("stage-params"), on=!e.classList.contains("show"); e.classList.toggle("show", on); $("stage-info-btn").classList.toggle("on", on); }
  function stageStatus(t){ const e=$("stage-status"); if(e) e.textContent=t; }
  window.onStagePreviewError = function(msg){ stageStatus(msg); toast(msg, "error"); };
  window.onStagePreview = function(data){
    STAGE.layers = []; STAGE.targets = []; STAGE.loaded=false;
    let pending = (data.layers||[]).length;
    $("stage-title").textContent=data.id||""; $("stage-empty").classList.add("gone");
    if(!pending){ stageStatus("No art layers"); return; }
    stageStatus("Loading…");
    (data.layers||[]).forEach(L=>{
      const img = new Image();
      const layer = { name:L.name, img, x:+L.x||0, y:+L.y||0, scale:+L.scale||1, rate:(L.rate==null?1:+L.rate), parallax:!!L.parallax, w:0, h:0 };
      img.onload = ()=>{ layer.w=img.naturalWidth; layer.h=img.naturalHeight; if(--pending<=0) stageReady(data); };
      img.onerror = ()=>{ if(--pending<=0) stageReady(data); };
      img.src = L.url; STAGE.layers.push(layer);
    });
  };
  function stageReady(data){
    // fit view to the fixed (non-parallax) layers' bounding box, else all layers.
    const fixed = STAGE.layers.filter(l=>!l.parallax && l.w);
    const set = (fixed.length?fixed:STAGE.layers).filter(l=>l.w);
    let minx=1e9,miny=1e9,maxx=-1e9,maxy=-1e9;
    set.forEach(l=>{ minx=Math.min(minx,l.x); miny=Math.min(miny,l.y); maxx=Math.max(maxx,l.x+l.w*l.scale); maxy=Math.max(maxy,l.y+l.h*l.scale); });
    if(minx>maxx){ minx=miny=0; maxx=maxy=600; }
    STAGE.center = { x:(minx+maxx)/2, y:(miny+maxy)/2 };
    STAGE.span = { x:Math.max(200,(maxx-minx)/2), y:Math.max(150,(maxy-miny)/2) };
    STAGE.loaded = true;
    stageStatus("");
    stageSetEngine(gameHere(STAGE.engine)||!CFG.fraymakersFound?STAGE.engine:"fraymakers"); // pull the active engine's parallax params from its executable
    stageStartLoop();
  }
  function stageCanvas(){ return $("stage-canvas"); }
  function stageFitZoom(cv){
    // base zoom: show ~2.4x the fixed-art half-height so there's room to pan/parallax.
    return Math.min(cv.width/(STAGE.span.x*2.6), cv.height/(STAGE.span.y*2.6)) || 1;
  }
  function stageCameraCenter(){
    // the mouse is a moving camera target near the stage center; the camera frames
    // the mouse + every placed target (centroid), so placed circles stay in view.
    const mx = STAGE.center.x + (STAGE.mouse.x-0.5)*2*STAGE.span.x;
    const my = STAGE.center.y + (STAGE.mouse.y-0.5)*2*STAGE.span.y;
    let sx=mx, sy=my, n=1;
    STAGE.targets.forEach(t=>{ sx+=t.x; sy+=t.y; n++; });
    return { x:sx/n, y:sy/n };
  }
  function stageRender(){
    const cv = stageCanvas(); if(!cv){ return; }
    const r = cv.getBoundingClientRect();
    if(cv.width!==Math.round(r.width)||cv.height!==Math.round(r.height)){ cv.width=Math.round(r.width); cv.height=Math.round(r.height); }
    const g = cv.getContext("2d");
    g.clearRect(0,0,cv.width,cv.height);
    if(!STAGE.loaded){ return; }
    const z = stageFitZoom(cv), cam = stageCameraCenter();
    const cx = cv.width/2, cy = cv.height/2;
    // layers are pre-ordered back-to-front (parallax first, then the stage art).
    STAGE.layers.forEach(l=>{
      if(!l.w) return;
      const r = layerRate(l);               // live from the active engine's params
      const sx = (l.x - cam.x*r.x)*z + cx;
      const sy = (l.y - cam.y*r.y)*z + cy;
      g.drawImage(l.img, sx, sy, l.w*l.scale*z, l.h*l.scale*z);
    });
    // camera-frame guide (the 640x360 FM view at this zoom) + the targets.
    const css=getComputedStyle(document.documentElement), acc=css.getPropertyValue("--accent").trim()||"#D9805F";
    g.strokeStyle=css.getPropertyValue("--label-3").trim()||"rgba(255,255,255,.3)"; g.lineWidth=1;
    g.strokeRect(cx-320*z, cy-180*z, 640*z, 360*z);
    STAGE.targets.forEach((t,i)=>{
      const sx=(t.x-cam.x)*z+cx, sy=(t.y-cam.y)*z+cy;
      g.beginPath(); g.arc(sx,sy,11,0,7); g.globalAlpha=(i===STAGE.drag)?1:.6; g.fillStyle=acc; g.fill(); g.globalAlpha=1;
      g.lineWidth=2; g.strokeStyle=css.getPropertyValue("--well").trim()||"#181817"; g.stroke();
    });
  }
  function stageStartLoop(){ if(STAGE.raf) return; const tick=()=>{ STAGE.raf=requestAnimationFrame(tick); stageRender(); }; STAGE.raf=requestAnimationFrame(tick); }
  function stageStopLoop(){ if(STAGE.raf){ cancelAnimationFrame(STAGE.raf); STAGE.raf=0; } }
  function stageMouseWorld(ev){
    const cv=stageCanvas(), r=cv.getBoundingClientRect();
    const z=stageFitZoom(cv), cam=stageCameraCenter();
    return { x:(ev.clientX-r.left-cv.width/2)/z+cam.x, y:(ev.clientY-r.top-cv.height/2)/z+cam.y };
  }
  function stageAddTarget(){ if(!STAGE.loaded) return; const c=stageCameraCenter(); STAGE.targets.push({x:c.x,y:c.y}); }
  window.stageSetMouse = function(x,y){ STAGE.mouse={x:+x,y:+y}; }; // test hook (the real preview tracks the cursor)
  window.stageDemoTargets = function(){ const c=STAGE.center, s=STAGE.span; STAGE.targets=[{x:c.x-s.x*0.5,y:c.y},{x:c.x+s.x*0.5,y:c.y-s.y*0.3}]; }; // test hook
  function stageClearTargets(){ STAGE.targets=[]; STAGE.drag=-1; }
  (function stageWire(){
    const cv=stageCanvas(); if(!cv) return;
    cv.addEventListener("mousemove", ev=>{
      const r=cv.getBoundingClientRect();
      STAGE.mouse = { x:(ev.clientX-r.left)/Math.max(1,r.width), y:(ev.clientY-r.top)/Math.max(1,r.height) };
      if(STAGE.drag>=0){ const w=stageMouseWorld(ev); STAGE.targets[STAGE.drag]={x:w.x,y:w.y}; }
    });
    cv.addEventListener("mousedown", ev=>{
      const z=stageFitZoom(cv), cam=stageCameraCenter(), r=cv.getBoundingClientRect();
      const px=ev.clientX-r.left, py=ev.clientY-r.top;
      STAGE.drag=-1;
      STAGE.targets.forEach((t,i)=>{ const sx=(t.x-cam.x)*z+cv.width/2, sy=(t.y-cam.y)*z+cv.height/2; if(Math.hypot(px-sx,py-sy)<=14) STAGE.drag=i; });
    });
    window.addEventListener("mouseup", ()=>{ STAGE.drag=-1; });
  })();

  // Rust calls this once at startup (and after a reset) with the config snapshot.
  // Home is always the backdrop; on first run (config never saved) the setup wizard
  // modal opens over it so the user can confirm the autodetected paths. once saved it
  // never opens by itself again, even with no Fraymakers found: converting doesn't need
  // the game, and Live / Publish say so when they do.
  window.bootRoute = function(cfg){
    CFG = cfg || {};
    showScreen("home");
    if(CFG.configured) closeSetupModal(); else openSetupModal();
  };
  $("gear").onclick = ()=>openSetupModal();
  // ── the games. either can be missing: what needs one says so and offers Settings
  function gameHere(g){ return !!(g==="ssf2"?CFG.ssf2Ready:CFG.fraymakersFound); }
  function gameNeeded(g){ g=g==="ssf2"?g:"fraymakers";      // (an open project says "fm")
    if(gameHere(g)) return true;
    appAsk(gameName(g)+" Not Found", "Set where it is in Settings.", [{ label:"Cancel", quiet:true }, { label:"Open Settings", primary:true, act:()=>openSetupModal() }]);
    return false;
  }
  window.addEventListener("focus", ()=>{ if(CFG.configured&&!(CFG.ssf2Ready&&CFG.fraymakersFound)) ipcSend("@@setup:look"); });
  window.onGamesLooked=function(cfg){ CFG=cfg; if($("launch-overlay").classList.contains("show")) drawLaunch(); };

  // [Launch Peptide] → go STRAIGHT into the debugger console, disconnected. The
  // user connects an engine from there (the disconnected bar or the status button),
  // so the debugger is usable/visible without committing to an engine first.
  function goConsole(){
    screenGo("console");
    flowState = "idle";
    if(!connected){ openLaunchModal(); return; }
    setTimeout(()=>{ const i=$("input"); if(i) i.focus(); }, 50);
  }
  // Character id from a picked `.fraytools` path: the file stem (the conversion
  // writes `<char>/<char>.fraytools`), e.g. "…/mario/mario.fraytools" → "mario".
  function projectChar(path){
    return (path.split(/[\\/]/).pop()||"").replace(/\.fraytools$/i,"");
  }
  // ── launch wizard modal ─────────────────────────────────
  const launchOverlay=$("launch-overlay");
  function openLaunchModal(){
    setLaunchEngine(gameHere(launchEngine) ? launchEngine : gameHere("ssf2") ? "ssf2" : "fraymakers");      // (the game that is here, where only one is)
    launchOverlay.classList.add("show");
    ipcSend("@@projects:list");          // Rust → onProjects([...])
    ipcSend("@@launch:content");         // Rust → onLaunchContent({...})
  }
  // ── path hints per OS ──────────────────────────────────
  // the markup's placeholders are macOS paths; Windows and Linux get their own install
  // locations and separators (the same ones platform.rs looks in)
  const HOST_OS = /Windows/i.test(navigator.userAgent) ? "windows"
                : /Mac OS X|Macintosh/i.test(navigator.userAgent) ? "macos" : "linux";
  const PATH_HINTS = {
    windows: {
      "s-fraymakers": "C:\\Program Files (x86)\\Steam\\steamapps\\common\\Fraymakers",
      "s-ssf2": "C:\\Program Files (x86)\\Super Smash Flash 2 Beta (or SSF2.exe)",
      "s-output": "Documents\\Peptide", "c-output": "Documents\\Peptide",
      "c-input": "…\\mario.ssf", "c-misc": "auto-detect (…\\misc.ssf)",
      "c-game": "the SSF2 path in Settings (C:\\Program Files (x86)\\Super Smash Flash 2 Beta)",
    },
    linux: {
      "s-fraymakers": "~/.local/share/Steam/steamapps/common/Fraymakers",
      "s-ssf2": "~/SSF2 (the folder holding SSF2.swf, or the SSF2 executable)",
      "c-game": "the SSF2 path in Settings (~/SSF2)",
    },
    macos: {
      "s-fraymakers": "~/Library/Application Support/Steam/steamapps/common/Fraymakers",
      "c-game": "the SSF2 path in Settings (/Applications/SSF2.app)",
    },
  };
  for(const [id, hint] of Object.entries(PATH_HINTS[HOST_OS])){ const el=$(id); if(el) el.placeholder=hint; }

  // where each game's launch starts: in a match, or at the game's own menus
  const launchMode = { fraymakers: "match", ssf2: "match" };
  function setLaunchMode(mode){ launchMode[launchEngine] = mode; drawLaunch(); }
  // show what the choices so far need: the match's picks, and a button that says what it does
  function drawLaunch(){
    const mode = launchMode[launchEngine], inMatch = mode === "match";
    document.querySelectorAll("#start-cards .pick-card").forEach(b=>b.classList.toggle("active", b.dataset.mode===mode));
    $("fray-match").style.display = inMatch ? "" : "none";
    $("ssf2-match").style.display = inMatch ? "" : "none";
    const game = gameName(launchEngine), here = gameHere(launchEngine);
    $("launch-picks").hidden = !here; $("launch-missing").hidden = here; $("launch-missing").textContent = game + " wasn’t found.";
    $("launch-go").textContent = !here ? "Open Settings" : inMatch ? "Start a match in " + game : "Launch " + game;
    drawLaunchInjections();
  }
  // the dialog's one button
  function launchChosen(){
    if(!gameHere(launchEngine)){ closeLaunchModal(); openSetupModal(); return; }
    const inMatch = launchMode[launchEngine] === "match";
    if(launchEngine === "ssf2"){
      if(!inMatch){ $("ssf2-char").value = ""; launchSsf2(); }
      else if(($("ssf2-char").value||"").trim()) launchSsf2();
      else launchSsf2Default();
    } else if(inMatch){
      startMatch();
    } else {
      launchFrayNoChar();
    }
  }
  function showLaunchStart(){ drawLaunch(); }
  function showQuickSummary(){}

  // ── the match picks ────────────────────────────────────
  // fighters: the default, the converted projects, a project
  // browsed for, or an id typed by hand. assists and the stage: the default, every custom one
  // installed in the game's custom folder, or a typed id (the game's own can't be listed)
  const OTHER="\u0000other", BROWSE="\u0000browse";
  let launchContent=null, launchProjects=[], browsedProjects=[], lastMatch=null;
  // (the kind of project each pick takes: a project of another kind is not offered there)
  const PICK_KIND={ p1:"character", p2:"character", a1:"assist", a2:"assist", stage:"stage", music:"music" };
  function fillSelect(sel, first, groups, chosen, browse){
    if(!sel) return;
    sel.innerHTML="";
    const opt=(parent,value,label)=>{ const o=document.createElement("option"); o.value=value; o.textContent=label; parent.appendChild(o); };
    opt(sel, "", first);
    for(const [label, items] of groups){
      if(!items.length) continue;
      const g=document.createElement("optgroup"); g.label=label;
      for(const [value, text] of items) opt(g, value, text);
      sel.appendChild(g);
    }
    const other=$(sel.id+"-other");
    if(browse) opt(sel, BROWSE, "Browse for a project…");
    if(other) opt(sel, OTHER, "Other (type an id)…");
    const known=[...sel.options].some(o=>o.value===chosen);
    if(other){
      if(chosen && !known){ sel.value=OTHER; other.value=chosen; } else { sel.value=chosen||""; }
      other.style.display = sel.value===OTHER ? "" : "none";
    } else sel.value = known ? chosen : "";
  }
  // the projects of a kind (and what else of that kind there is to pick)
  function projectGroups(kind, more){
    const proj=launchProjects.concat(browsedProjects.filter(b=>!launchProjects.some(p=>p.project===b.project)));
    const groups=[["Your projects", proj.filter(p=>(p.kind||"character")===kind).map(p=>[p.project, p.char])]];
    if(more) groups.push(more);
    return groups;
  }
  function fillPicks(keep){
    const c=launchContent||{}, cur=keep||{};
    const def=c.defaultFighter||"default";
    fillSelect($("pick-p1"), "Default ("+def+")", projectGroups("character"), cur.p1??c.p1??"", true);
    fillSelect($("pick-p2"), "Default ("+def+")", projectGroups("character"), cur.p2??c.p2??"", true);
    const assists=["Installed assists", (c.assists||[]).map(a=>[a,a])];
    fillSelect($("pick-a1"), "Default ("+(c.defaultAssist||"")+")", projectGroups("assist", assists), cur.a1??c.a1??"", true);
    fillSelect($("pick-a2"), "Default ("+(c.defaultAssist||"")+")", projectGroups("assist", assists), cur.a2??c.a2??"", true);
    fillSelect($("pick-stage"), "Default ("+(c.defaultStage||"")+")", projectGroups("stage", ["Installed stages", (c.stages||[]).map(st=>[st,st])]), cur.stage??c.stage??"", true);
    fillSelect($("pick-music"), "Stage Default", projectGroups("music"), cur.music??"", true);
  }
  function currentPicks(){
    const v=(k)=>{ const sel=$("pick-"+k), other=$("pick-"+k+"-other"); if(!sel) return ""; return sel.value===OTHER&&other ? (other.value||"").trim() : (sel.value===BROWSE ? "" : sel.value); };
    return {p1:v("p1"), p2:v("p2"), a1:v("a1"), a2:v("a2"), stage:v("stage"), music:v("music")};
  }
  function pickChanged(k){
    const sel=$("pick-"+k), other=$("pick-"+k+"-other");
    if(sel.value===BROWSE){
      const keep=currentPicks();
      pickFileCb("fraytools",(path)=>{
        if(path){ browsedProjects.push({char:projectChar(path), kind:PICK_KIND[k]||"character", project:path}); keep[k]=path; }
        fillPicks(keep);
      });
      return;
    }
    if(!other) return;
    other.style.display = sel.value===OTHER ? "" : "none";
    if(other.style.display===""){ other.focus(); }
  }
  window.onLaunchContent=function(c){
    launchContent=c;
    // a remembered project is a project even when the list doesn't hold it (one browsed for)
    for(const p of [c.p1, c.p2]) if(p && /\.fraytools$/i.test(p) && !browsedProjects.some(b=>b.project===p))
      browsedProjects.push({char:projectChar(p), kind:"character", project:p});
    $("opt-remember-picks").checked=!!c.remember;
    fillPicks();
    showQuickSummary();
  };
  window.onProjects=function(list){ launchProjects=(list||[]).map(p=>({char:p.char, kind:p.kind||"character", project:p.project||p.path})); fillPicks(currentPicks()); showQuickSummary(); };

  // start the picked match: the console takes over while Fraymakers boots into it
  function startMatch(){
    const m=Object.assign(currentPicks(), {remember:$("opt-remember-picks").checked});
    lastMatch=m;
    const name=(id)=>{ const p=launchProjects.concat(browsedProjects).find(x=>x.project===id); return p?p.char:(id||""); };
    closeLaunchModal(); engineName="Fraymakers";
    charName=name(m.p1)||(launchContent&&launchContent.defaultFighter)||"";
    showScreen("console");
    consoleBooted=true;
    flowState="booting";
    modalWorking("Connecting to Fraymakers…","Booting "+(charName||"a match")+"…");
    syncEngineLogging();
    ipcSend("@@boot:match:"+JSON.stringify(m));
    setStatus(false);
    setTimeout(()=>{ const i=$("input"); if(i) i.focus(); }, 50);
  }
  // Toggle the Launch modal between the Fraymakers project picker and the SSF2
  // character spawner. Same console drives whichever engine is launched.
  function setLaunchEngine(e){
    launchEngine = e;
    document.querySelectorAll("#engine-tabs .etab").forEach(b=>b.classList.toggle("active", b.dataset.eng===e));
    $("launch-fray").style.display = e==="fraymakers" ? "" : "none";
    $("launch-ssf2").style.display = e==="ssf2" ? "" : "none";
    const hint = $("ssf2-hint"); if(hint) hint.textContent = CFG.ssf2App ? ("SSF2: "+CFG.ssf2App) : "";
    drawLaunch();
  }
  // Launch SSF2: boot the patched app. With a character → fast-boot (auto-spawn);
  // blank → a normal boot to the SSF2 menu. Either way the console routes commands
  // through the SSF2 backend (identical syntax).
  function launchSsf2(){
    const ch = ($("ssf2-char").value||"").trim();
    closeLaunchModal(); engineName = "SSF2";
    charName = ch;
    showScreen("console");
    consoleBooted = true;
    flowState = "booting";
    modalWorking("Connecting to SSF2…", ch ? ("Booting "+ch+"…") : "Booting SSF2…");
    syncEngineLogging();
    ipcSend(ch ? ("@@boot:ssf2:"+ch) : "@@boot:ssf2");
    setStatus(false);
    setTimeout(()=>{ const i=$("input"); if(i) i.focus(); }, 50);
  }
  // ── Injections ──────────────────────────────────────────────────────────────────────
  // The menu is cards of three kinds: the injections built into Peptide, the ones
  // installed in the injections folder, and the ones the registry lists that are not installed
  // yet. A ticked row runs in every launch from the app; the host keeps that choice between
  // runs and reads it when it patches the game.
  var injInstalled = window.__INJECTIONS__ || [];      // built in + installed, from the host
  var injListed = [];                                   // what the registry lists
  var injOn = (window.__INJECTIONS_ON__ || []).slice(); // ids that are ticked
  var injFolder = window.__INJECTIONS_DIR__ || "";
  var injCategory = "All";                              // the filter chip that is pressed
  var injScope = "all";                                 // all, installed, or the ones with an update
  var injBusy = "";                                     // id being installed or removed, if any
  var injOpen = "";                                     // id of the card that is opened out, if any

  function gameName(engine){
    if(engine==="fraymakers") return "Fraymakers";
    if(engine==="ssf2") return "SSF2";
    return engine;
  }
  function installedInjection(id){
    return injInstalled.filter(function(s){ return s.id===id; })[0] || null;
  }
  // an id only counts as on while it is installed
  function injectionsOn(){
    return injOn.filter(function(id){ return installedInjection(id) !== null; });
  }
  function setInjectionsOn(ids){
    injOn = ids.slice();
    ipcSend("@@opt:injections:" + ids.join(","));
    showInjectionsSummary();
  }
  function toggleInjection(id, on){
    var ids = injectionsOn().filter(function(x){ return x!==id; });
    if(on) ids.push(id);
    setInjectionsOn(ids);
  }

  // every card the menu can show: installed ones first, then the registry's that are not installed
  function injectionRows(){
    var rows = injInstalled.map(function(s){
      var listed = injListed.filter(function(l){ return l.id===s.id; })[0];
      var newer = (listed && isNewerVersion(listed.version, s.version)) ? listed.version : "";
      return { info:s, installed:true, update:newer!=="", newer:newer };
    });
    injListed.forEach(function(l){
      if(!installedInjection(l.id)) rows.push({ info:l, installed:false, update:false });
    });
    return rows;
  }
  // "1.2.0" is newer than "1.1.9": compared number by number
  function isNewerVersion(theirs, ours){
    var a=String(theirs||"").split("."), b=String(ours||"").split(".");
    for(var i=0;i<Math.max(a.length,b.length);i++){
      var x=parseInt(a[i]||"0",10)||0, y=parseInt(b[i]||"0",10)||0;
      if(x!==y) return x>y;
    }
    return false;
  }
  function setInjectionScope(scope){
    injScope = scope;
    document.querySelectorAll("#inj-scopes .inj-scope").forEach(function(b){ b.classList.toggle("on", b.dataset.scope===scope); });
    drawInjections();
  }
  // whether a row is one the search box, the scope and the category chip all let through
  function injectionShown(row){
    var s=row.info;
    var words=($("inj-search").value||"").trim().toLowerCase();
    var text=[s.name, s.id, s.author, s.category, s.description].join(" ").toLowerCase();
    if(words && text.indexOf(words)<0) return false;
    if(injScope==="installed" && !row.installed) return false;
    if(injScope==="updates" && !row.update) return false;
    return injCategory==="All" || (s.category||"Other")===injCategory;
  }
  function updateAllInjections(){
    var waiting=injectionRows().filter(function(r){ return r.update; }).map(function(r){ return r.info.id; });
    injUpdateQueue = waiting.slice(1);
    if(waiting.length) changeInjection("install", waiting[0]);
  }
  var injUpdateQueue = [];   // the rest of an "Update all", one at a time
  function injectionCategories(rows){
    var seen = ["All"];
    rows.forEach(function(r){ var c=r.info.category||"Other"; if(seen.indexOf(c)<0) seen.push(c); });
    return seen;
  }

  function drawInjectionFilters(rows){
    var box=$("inj-filters"); box.textContent="";
    injectionCategories(rows).forEach(function(category){
      var chip=document.createElement("button");
      chip.className="inj-filter" + (category===injCategory ? " on" : "");
      chip.textContent=category;
      var count=document.createElement("i");
      count.textContent=String(rows.filter(function(r){ return category==="All" || (r.info.category||"Other")===category; }).length);
      chip.appendChild(count);
      chip.onclick=function(){ injCategory=category; drawInjections(); };
      box.appendChild(chip);
    });
  }
  // ---- a description's markdown ----
  // **bold**, *italic*, `code`, a new line for each line, a line that starts "* " or "- " as a
  // bullet, and a line that starts "> [!WARNING]" in red on a line of its own. it is built as nodes and never as html, so a description
  // cannot put markup of its own on the page.
  var MD_WARNING = /^>\s*\[!WARNING\]\s*/i;
  var MD_INLINE = /\*\*([^*]+)\*\*|\*([^*]+)\*|`([^`]+)`/g;
  var MD_BULLET = /^[*-]\s+/;
  function mdInline(parent, text){
    var last=0, found;
    MD_INLINE.lastIndex=0;
    while((found=MD_INLINE.exec(text))){
      parent.appendChild(document.createTextNode(text.slice(last, found.index)));
      var kind = found[1]!==undefined ? "strong" : (found[2]!==undefined ? "em" : "code");
      var node=document.createElement(kind);
      node.textContent = found[1] || found[2] || found[3];
      parent.appendChild(node);
      last = found.index + found[0].length;
    }
    parent.appendChild(document.createTextNode(text.slice(last)));
  }
  function mdLines(text){
    return String(text||"").split("\n").map(function(line){ return line.trim().replace(MD_BULLET, "\u2022 "); }).filter(function(line){ return line!==""; });
  }
  function mdWarning(line){
    var node=document.createElement("div"); node.className="md md-warn";
    mdInline(node, "\u26a0 " + line.replace(MD_WARNING, ""));
    return node;
  }
  // every line, each on its own
  function mdBlock(text){
    var box=document.createElement("div"); box.className="md";
    mdLines(text).forEach(function(line){
      if(MD_WARNING.test(line)){ box.appendChild(mdWarning(line)); return; }
      var node=document.createElement("p"); node.className="md-line";
      mdInline(node, line);
      box.appendChild(node);
    });
    return box;
  }
  // a card that is not opened out: its plain lines run together and cut short, its warnings whole
  function mdShort(text){
    var box=document.createElement("div"); box.className="md";
    var plain=document.createElement("p"); plain.className="inj-about";
    mdInline(plain, mdLines(text).filter(function(line){ return !MD_WARNING.test(line); }).join(" "));
    box.appendChild(plain);
    mdLines(text).filter(function(line){ return MD_WARNING.test(line); }).forEach(function(line){
      var warning=mdWarning(line); warning.style.marginTop="6px";
      box.appendChild(warning);
    });
    return box;
  }

  // a card's tile: the injection's initials on a colour worked out from its category's name,
  // so a category nobody has used yet gets a colour of its own with nothing to add here
  var TILE_HUES = 360;
  function categoryHue(category){
    var hue=0;
    for(var i=0;i<category.length;i++){ hue=(hue*31 + category.charCodeAt(i)) % TILE_HUES; }
    return hue;
  }
  function injectionInitials(name){
    var words=String(name||"?").split(/[^A-Za-z0-9]+/).filter(function(w){ return w!==""; });
    if(words.length===0) return "?";
    if(words.length===1) return words[0].slice(0,2).toUpperCase();
    return (words[0][0] + words[1][0]).toUpperCase();
  }
  function injectionTile(s){
    var tile=document.createElement("div"); tile.className="inj-tile";
    var hue=categoryHue(s.category||"Other");
    tile.style.background="linear-gradient(135deg,hsl(" + hue + ",52%,52%),hsl(" + ((hue+40)%TILE_HUES) + ",48%,34%))";
    tile.textContent=injectionInitials(s.name);
    return tile;
  }
  function injectionBadge(text, className){
    var badge=document.createElement("span");
    badge.className="inj-badge" + (className ? " " + className : "");
    badge.textContent=text;
    return badge;
  }
  // what can be done with this card: install it, update it, remove it, or why none of those
  function injectionAction(row){
    var s=row.info;
    if(s.built_in) return injectionBadge("Built in", "own");
    var listedRow = injListed.filter(function(l){ return l.id===s.id; })[0];
    var needs = (!row.installed || row.update) ? ((listedRow && listedRow.needs_newer) || s.needs_newer) : s.needs_newer;
    if(needs){
      var note=document.createElement("span"); note.className="inj-note";
      note.textContent = needs.split(":")[0];   // "needs Peptide 1.2.0 or newer (this is 1.1.0)"
      note.title = needs;
      return note;
    }
    var button=document.createElement("button"); button.className="inj-act";
    button.disabled = injBusy!=="";
    if(!row.installed){
      button.textContent = injBusy===s.id ? "Installing\u2026" : "Install";
      button.className += " primary";
      button.onclick=function(){ changeInjection("install", s.id); };
    } else if(row.update){
      button.textContent = injBusy===s.id ? "Updating\u2026" : "Update to " + row.newer;
      button.className += " primary";
      button.onclick=function(){ changeInjection("install", s.id); };
    } else {
      button.textContent = injBusy===s.id ? "Removing\u2026" : "Remove";
      button.className += " quiet";
      button.onclick=function(){ changeInjection("remove", s.id); };
    }
    return button;
  }
  function injectionSwitch(s){
    var label=document.createElement("label"); label.className="inj-switch";
    var box=document.createElement("input"); box.type="checkbox";
    box.checked = injectionsOn().indexOf(s.id) >= 0;
    box.title = box.checked ? "Turn Off" : "Turn On";
    box.onchange=function(){ toggleInjection(s.id, box.checked); drawInjections(); };
    label.appendChild(box);
    label.appendChild(document.createElement("span"));
    return label;
  }
  // an installed injection that is one of Peptide's own parts and nothing else: what another
  // injection includes when it names that part
  function injectionOfPart(part, notId){
    return injInstalled.filter(function(o){
      return o.id!==notId && (o.native||[]).length===1 && o.native[0]===part && (o.files||[]).length===0;
    })[0] || null;
  }
  function injectionFlag(text, className){
    var flag=document.createElement("span");
    flag.className="inj-flag" + (className ? " " + className : "");
    flag.textContent=text;
    return flag;
  }
  function detailRow(list, title, flags){
    if(flags.length===0) return;
    var dt=document.createElement("dt"); dt.textContent=title;
    var dd=document.createElement("dd");
    flags.forEach(function(flag){ dd.appendChild(flag); });
    list.appendChild(dt); list.appendChild(dd);
  }
  // an opened card's lower half: what it depends on, its flags, what it adds, its files
  function injectionDetail(row){
    var s=row.info;
    var list=document.createElement("dl"); list.className="inj-detail";

    var needs=[];
    if(s.needs_peptide) needs.push(injectionFlag("Peptide " + s.needs_peptide + " or newer", s.needs_newer ? "bad" : ""));
    var listedRow = injListed.filter(function(l){ return l.id===s.id; })[0];
    if(listedRow && listedRow.newest) needs.push(injectionFlag(listedRow.newest + " needs Peptide " + listedRow.newest_needs, "bad"));
    (s.native||[]).forEach(function(part){
      var other=injectionOfPart(part, s.id);
      needs.push(other ? injectionFlag("includes " + other.name) : injectionFlag(part + " (part of Peptide)", "mono"));
    });
    if(needs.length===0) needs.push(injectionFlag("nothing else"));
    detailRow(list, "Depends on", needs);

    var flags=[];
    flags.push(s.online_safe===true ? injectionFlag("\u2713 safe online", "good")
      : s.online_safe==="fallback" ? injectionFlag("\u2713 safe online, works when every player has it", "good")
      : injectionFlag("Disables Matchmaking", "bad"));
    if(s.built_in) flags.push(injectionFlag("built into Peptide"));
    if(s.on_by_default) flags.push(injectionFlag("on by default"));
    if(row.update) flags.push(injectionFlag("update to " + row.newer + " waiting"));
    detailRow(list, "Flags", flags);

    detailRow(list, "Runs on", (s.engines||[]).map(function(engine){ return injectionFlag(gameName(engine)); }));
    detailRow(list, "Adds", (s.adds||[]).map(function(text){ return injectionFlag(text); }));
    detailRow(list, "Files", (s.files||[]).map(function(name){ return injectionFlag(name, "mono"); }));
    detailRow(list, "Id", [injectionFlag(s.id, "mono")]);
    return list;
  }
  function injectionCard(row){
    var s=row.info;
    var isOn = row.installed && injectionsOn().indexOf(s.id) >= 0;
    var isOpen = injOpen===s.id;
    var card=document.createElement("div");
    card.className="inj-card" + (isOn ? " on" : (row.installed ? " off" : "")) + (isOpen ? " open" : "");
    card.title = isOpen ? "" : "Details";
    card.dataset.inj = s.id; card.dataset.installed = row.installed ? "1" : "";
    // a click anywhere but a control opens the card out. opened, its head closes it again
    card.onclick=function(e){
      if(e.target.closest("button, input, label")) return;
      if(isOpen && !e.target.closest(".inj-head")) return;
      injOpen = isOpen ? "" : s.id;
      drawInjections();
      var opened=document.querySelector(".inj-card.open");
      if(opened) opened.scrollIntoView({ block:"nearest" });
    };

    var head=document.createElement("div"); head.className="inj-head";
    head.appendChild(injectionTile(s));
    var titles=document.createElement("div"); titles.className="inj-titles";
    var name=document.createElement("div"); name.className="inj-name";
    name.textContent = s.name;
    if(s.version){
      var version=document.createElement("span"); version.className="inj-ver" + (row.update ? " new" : "");
      version.textContent = s.version;
      name.appendChild(version);
    }
    var meta=document.createElement("div"); meta.className="inj-meta";
    meta.textContent = (s.category||"Other") + (s.author ? " \u00b7 by " + s.author : "");
    titles.appendChild(name); titles.appendChild(meta);
    head.appendChild(titles);
    if(row.installed) head.appendChild(injectionSwitch(s));
    var chevron=document.createElement("span"); chevron.className="inj-chevron"; chevron.textContent="\u25b6";
    head.appendChild(chevron);
    card.appendChild(head);

    card.appendChild(isOpen ? mdBlock(s.description) : mdShort(s.description));
    if(s.online_safe===false && !isOpen){
      var warn=document.createElement("div"); warn.className="inj-warn";
      warn.textContent="Turns off online matchmaking.";
      card.appendChild(warn);
    }
    if(isOpen) card.appendChild(injectionDetail(row));

    var foot=document.createElement("div"); foot.className="inj-card-foot";
    if(!isOpen) (s.engines||[]).forEach(function(engine){ foot.appendChild(injectionBadge(gameName(engine))); });
    var spacer=document.createElement("span"); spacer.className="inj-spacer";
    foot.appendChild(spacer);
    foot.appendChild(injectionAction(row));
    card.appendChild(foot);
    return card;
  }
  // one titled grid of cards
  function injectionGroup(title, rows){
    var parts=document.createDocumentFragment();
    if(rows.length===0) return parts;
    var heading=document.createElement("div"); heading.className="inj-group";
    heading.textContent = title;
    var grid=document.createElement("div"); grid.className="inj-grid";
    rows.forEach(function(r){ grid.appendChild(injectionCard(r)); });
    parts.appendChild(heading); parts.appendChild(grid);
    return parts;
  }
  function drawInjections(){
    var body=$("inj-cards"); if(!body) return;
    var rows=injectionRows();
    if(injectionCategories(rows).indexOf(injCategory) < 0) injCategory="All";
    drawInjectionFilters(rows);
    var shown=rows.filter(injectionShown);
    body.textContent="";
    body.appendChild(injectionGroup("On this machine", shown.filter(function(r){ return r.installed; })));
    body.appendChild(injectionGroup("From the marketplace", shown.filter(function(r){ return !r.installed; })));
    $("inj-empty").style.display = shown.length ? "none" : "";
    var updates=rows.filter(function(r){ return r.update; }).length;
    $("inj-updates-count").textContent = updates ? String(updates) : "";
    $("inj-update-all").style.display = updates > 1 ? "" : "none";
    var on=injectionsOn().length;


  }

  // the header's count, and the launch dialog's chips
  function showInjectionsSummary(){
    var count=$("injections-count"), on=injectionsOn().length;
    if(count){ count.textContent=String(on); count.style.display = on ? "inline-block" : "none"; }
    var live=$("live-inj-count"); if(live) live.textContent = on ? String(on) : "";
    drawLaunchInjections();
  }
  // every installed injection that runs on the game about to be launched, as a chip to switch
  function drawLaunchInjections(){
    var box=$("launch-injections"); if(!box) return;
    box.textContent="";
    var on=injectionsOn();
    var forGame=injInstalled.filter(function(s){ return (s.engines||[]).indexOf(launchEngine) >= 0; });
    forGame.forEach(function(s){
      var chip=document.createElement("button");
      var isOn = on.indexOf(s.id) >= 0;
      chip.className="inj-chip" + (isOn ? " on" : "");
      chip.textContent=s.name;
      chip.title=(isOn ? "On: " : "Off: ") + (s.description||"");
      chip.onclick=function(){ toggleInjection(s.id, !isOn); };
      box.appendChild(chip);
    });
    if(!forGame.length){
      var none=document.createElement("span"); none.className="none";
      none.textContent="None installed for this game yet.";
      box.appendChild(none);
    }
  }

  function changeInjection(what, id){
    injBusy=id; $("inj-status").textContent=""; drawInjections();
    ipcSend("@@injections:" + what + ":" + id);
  }
  function refreshInjections(){
    $("inj-status").textContent="Reading the registry…";
    ipcSend("@@injections:list");
  }

  // ---- a link from the marketplace (peptide://install/<id>) ----
  // the Injections menu opens and asks. nothing is installed until the person presses Install.
  var injLinkAsked = "";   // the id a link asked for, while the question is up
  function drawInstallLink(){
    var box=$("inj-asked"); if(!box) return;
    if(!injLinkAsked){ box.style.display="none"; return; }
    var listed=injListed.filter(function(l){ return l.id===injLinkAsked; })[0];
    var have=installedInjection(injLinkAsked);
    var text=$("inj-asked-text"), yes=$("inj-asked-yes");
    box.style.display="";
    yes.style.display="";
    if(!listed){
      text.textContent = "Looking for \u201c" + injLinkAsked + "\u201d in the marketplace\u2026";
      yes.style.display="none";
    } else if(listed.needs_newer){
      text.textContent = listed.name + " " + listed.needs_newer + ".";
      yes.style.display="none";
    } else if(have && !isNewerVersion(listed.version, have.version)){
      text.textContent = listed.name + " is already installed.";
      yes.style.display="none";
    } else {
      text.textContent = "Install " + listed.name + " " + listed.version + " by " + (listed.author||"nobody named") + "?";
      yes.textContent = have ? "Update" : "Install";
    }
  }
  function answerInstallLink(yes){
    var id=injLinkAsked; injLinkAsked="";
    drawInstallLink();
    if(yes && id) changeInjection("install", id);
  }
  window.onInstallLink = function(id){
    injLinkAsked = id;
    $("inj-search").value = "";
    setInjectionScope("all");
    openInjectionsModal();
    drawInstallLink();
  };

  // ---- what the host tells the page ----
  window.onInjections = function(all, folder){
    injInstalled = all || []; if(folder) injFolder = folder;
    drawInjections(); setInjectionsOn(injectionsOn());
  };
  window.onInjectionsListed = function(listed, error){
    injListed = listed || [];
    $("inj-status").textContent = error ? "The registry could not be read: " + error : "";
    drawInjections();
    drawInstallLink();
  };
  window.onInjectionChanged = function(id, error){
    injBusy="";
    $("inj-status").textContent = error ? id + ": " + error : "";
    drawInjections();
    // an "Update all" carries on with the next one
    if(injUpdateQueue.length) changeInjection("install", injUpdateQueue.shift());
  };

  // ---- panels: what this launch's injections add to the debugger screen ----
  // each shows the latest thing its injection's script told Peptide on the panel's channel
  // (tell("channel", text) in the game, from a hook or anywhere else)
  var injPanels = [];      // { title, listen } from the host, for the chosen injections
  var injTold = {};        // channel -> the latest text told on it
  function drawInjectionPanels(){
    var host=$("inj-panels"); if(!host) return;
    host.textContent="";
    injPanels.forEach(function(panel){
      var box=document.createElement("div"); box.className="inj-panel";
      var title=document.createElement("div"); title.className="inj-panel-title"; title.textContent=panel.title||panel.listen;
      var text=document.createElement("div"); text.className="inj-panel-text";
      text.textContent = injTold[panel.listen] === undefined ? "–" : injTold[panel.listen];
      box.appendChild(title); box.appendChild(text); host.appendChild(box);
    });
  }
  window.onInjectionPanels = function(panels){ injPanels = panels || []; drawInjectionPanels(); };
  window.onTold = function(channel, text){
    injTold[channel] = text; drawInjectionPanels();
    // and to every injection's own code, which listens by channel
    Object.keys(injFrames).forEach(function(id){
      injFrames[id].contentWindow.postMessage({ kind: "told", channel: channel, text: text }, "*");
    });
  };

  // ---- Peptide-side code: what an injection runs in the app itself ----
  // Each injection's script runs in a frame of its own, sandboxed: it cannot touch this page.
  // What it gets is `Peptide` (src/peptide_side/frame.js), shaped like the game side's: it hears
  // what the game's scripts sent, runs script in the game, and connects to other programs.
  var injFrames = {};      // injection id -> its frame
  var injAsked = {};       // request number -> the frame that asked the game something
  var injNextRequest = 1;

  // text as a script of a frame's page
  function inFrame(code){ return "<script>" + code.replace(/<\/script/gi, "<\\/script") + "<\/script>"; }
  function startInjectionScripts(scripts){
    Object.keys(injSockets).forEach(closeInjectionSocket);
    Object.keys(injFrames).forEach(function(id){ injFrames[id].remove(); });
    injFrames = {};
    (scripts || []).forEach(function(s){
      var frame=document.createElement("iframe");
      frame.setAttribute("sandbox", "allow-scripts");
      frame.style.display="none";
      frame.srcdoc = inFrame(window.__SIDE_FRAME__ || "") + inFrame(window.__SIDE_INTERPRETER__ || "")
        + inFrame("var wrong = PeptideSide.run(" + JSON.stringify(s.code) + "); if (wrong) Peptide.log('error: ' + wrong);");
      document.body.appendChild(frame);
      injFrames[s.id] = frame;
    });
  }
  function injectionOfFrame(source){
    return Object.keys(injFrames).filter(function(id){ return injFrames[id].contentWindow === source; })[0];
  }
  // what a frame asks of this page
  window.addEventListener("message", function(e){
    var id = injectionOfFrame(e.source); if(!id) return;
    var m = e.data || {};
    if(m.kind === "run"){
      var n = injNextRequest++;
      injAsked[n] = { frame: e.source, request: m.request };
      ipcSend("@@injections:run:" + n + ":" + m.script);
    } else if(m.kind === "show"){
      injTold["@" + id] = m.text;
      if(!injPanels.some(function(p){ return p.listen === "@" + id; })) injPanels.push({ title: id, listen: "@" + id });
      drawInjectionPanels();
    } else if(m.kind === "connect"){
      openInjectionSocket(id, e.source, m.connection, m.address);
    } else if(m.kind === "send"){
      var held = injSockets[id + ":" + m.connection];
      if(held && held.socket && held.socket.readyState === 1) held.socket.send(m.text);
    } else if(m.kind === "disconnect"){
      closeInjectionSocket(id + ":" + m.connection);
    }
  });

  // ---- an injection's connections out (Peptide.connect) ----
  // The page holds each socket for the frame that asked, keeps trying until the other end is
  // there, and tries again whenever it goes away. The frame is told OPEN, MESSAGE and CLOSE.
  var INJECTION_RECONNECT_MS = 3000;
  var injSockets = {};     // "injection id:connection number" -> { socket, closed, timer }
  function openInjectionSocket(id, frame, number, address){
    if(!/^wss?:\/\//.test(address)) return;
    var held = injSockets[id + ":" + number] = { socket: null, closed: false, timer: 0 };
    var saidClosed = false;  // CLOSE is told once per drop, not once per failed try
    function tell(event, text){ frame.postMessage({ kind: "connection", connection: number, event: event, text: text }, "*"); }
    function attempt(){
      if(held.closed) return;
      var socket = held.socket = new WebSocket(address);
      socket.onopen = function(){ saidClosed = false; tell("OPEN"); };
      socket.onmessage = function(e){ tell("MESSAGE", String(e.data)); };
      socket.onclose = function(){
        if(!saidClosed && !held.closed){ saidClosed = true; tell("CLOSE"); }
        held.timer = setTimeout(attempt, INJECTION_RECONNECT_MS);
      };
    }
    attempt();
  }
  function closeInjectionSocket(key){
    var held = injSockets[key]; if(!held) return;
    held.closed = true;
    clearTimeout(held.timer);
    if(held.socket) held.socket.close();
    delete injSockets[key];
  }
  window.onInjectionScripts = startInjectionScripts;
  window.onInjectionRan = function(n, answer){
    var asked = injAsked[n]; if(!asked) return;
    delete injAsked[n];
    asked.frame.postMessage({ kind: "ran", request: asked.request, answer: answer }, "*");
  };

  var injectionsOverlay=$("injections-overlay");
  function openInjectionsModal(){ drawInjections(); injectionsOverlay.classList.add("show"); refreshInjections(); gameViewSync(); }
  function closeInjectionsModal(){
    injectionsOverlay.classList.remove("show"); gameViewSync();
    if(TRAIL.liveOn&&TRAIL.liveInj!==injectionsOn().join(",")){ TRAIL.reinject=true; trailLiveGo(); }
  }
  injectionsOverlay.addEventListener("click",function(e){ if(e.target===injectionsOverlay) closeInjectionsModal(); });
  showInjectionsSummary();

  // sent before every launch as well as on a change, so the patcher the launch spawns next
  // finds the choice in place (the name is from when this sent a single option)
  function syncEngineLogging(){
    setInjectionsOn(injectionsOn());
  }

  // Boot Fraymakers with NO character selected → a normal (non-headless) boot, not
  // a fast-boot. No auto-spawn; the user drives it from the console.
  function launchFrayNoChar(){
    closeLaunchModal(); engineName = "Fraymakers";
    charName = "";
    showScreen("console");
    consoleBooted = true;
    flowState = "booting";
    modalWorking("Launching Fraymakers…","Booting Fraymakers (no character)…");
    syncEngineLogging();
    ipcSend("@@boot:regular");
    setStatus(false);
    setTimeout(()=>{ const i=$("input"); if(i) i.focus(); }, 50);
  }
  function launchSsf2Default(){
    closeLaunchModal(); engineName = "SSF2";
    charName = "";
    showScreen("console");
    consoleBooted = true;
    flowState = "booting";
    modalWorking("Connecting to SSF2…","Booting a default match…");
    syncEngineLogging();
    ipcSend("@@boot:ssf2quick");
    setStatus(false);
    setTimeout(()=>{ const i=$("input"); if(i) i.focus(); }, 50);
  }
  function closeLaunchModal(){ launchOverlay.classList.remove("show"); }
  launchOverlay.addEventListener("click",(e)=>{ if(e.target===launchOverlay) closeLaunchModal(); });


  // ── native pickers (rfd, via Rust) ──────────────────────
  // Rust calls back a generated reply fn with the chosen path.
  let _pickSeq = 0;
  function pickInto(targetId, isDir, ext){
    const fn = "__pick"+(_pickSeq++);
    window[fn] = (p)=>{ if(p){ const t=$(targetId); if(t){ t.value=p; t.dispatchEvent(new Event("input", { bubbles:true })); } revalidateSetup(); } delete window[fn]; };
    // the dialog opens where the field points (Rust walks up to a folder that exists)
    const t=$(targetId), start=t ? (t.value||"").trim() : "";
    if(isDir) ipcSend("@@pick:dir:"+fn+(start?(":"+start):""));
    else ipcSend("@@pick:file:"+fn+":"+(ext||"")+(start?(":"+start):""));
  }
  function pickDir(id){ pickInto(id, true, ""); }
  function pickFile(id, ext){ pickInto(id, false, ext||""); }
  // Callback variant: open a file picker and hand the chosen path (or "" if
  // cancelled) to `cb`, instead of writing it into an input field.
  function pickFileCb(ext, cb){
    const fn = "__pick"+(_pickSeq++);
    window[fn] = (p)=>{ try{ cb(p||""); } finally { delete window[fn]; } };
    ipcSend("@@pick:file:"+fn+(ext?(":"+ext):""));
  }

  // Explicit-target hscript (the slimmed command model — no auto-player-0 sugar).
  // ── matchStatus indicators (replace the old quick-command chips) ──────────
  // One rounded button per active character, fed by the matchStatus TCP channel
  // (Rust routes "MATCHSTATUS:<id|dmg|anim;…>" here; it never hits the chat). Robust
  // to no live match — an empty payload just clears the row.
  let lastStatus = null;
  // Stock icons are ripped from the engine (PNG -> base64 data URL) and cached BY CHARACTER ID
  // for the duration of ONE engine session (they're cleared on disconnect — a different
  // Fraymakers session can have a different roster, or a character re-converted with a new
  // icon). iconReq tracks which ids we've already asked for, so the 200ms status tick doesn't
  // re-ask every frame. Both are reset in refreshUi() when the connection drops.
  let iconById = {}, slotIds = [], iconReq = {};
  let stageName = "";   // the stage of the live match, from the LAUNCHED line
  window.onMatchStatus = function(payload){
    if(payload === lastStatus) return;       // skip needless re-renders
    lastStatus = payload;
    renderMatchStatus(payload);
  };
  // Engine -> here: a ripped icon for the character currently in match slot `slot`.
  window.onIcon = function(slot, url){
    const id = slotIds[parseInt(slot,10)];
    if(!id || !url) return;
    iconById[id] = url;
    renderMatchStatus(lastStatus);           // re-render so the new icon appears
  };
  function renderMatchStatus(payload){
    const host = $("match-status"); if(!host) return;
    const recs = (payload||"").split(";").map(s=>s.trim()).filter(s=>s.length);
    // the same fighters as last time: their numbers change where they are, so a hit can be seen landing
    const key=recs.map(r=>{ const id=r.split("|")[0]||"?"; return id+(iconById[id]?"*":""); }).join(",")+"|"+(stageName||"");
    if(host.dataset.key===key&&host.children.length>=recs.length){
      recs.forEach((r, i)=>{ const p=r.split("|"), dmg=Math.round(parseFloat(p[1]))||0, b=host.children[i]; if(!b) return;
        const num=b.querySelector(".mstat-meta b"), an=b.querySelector(".mstat-meta .an"), was=b._dmg||0; b._dmg=dmg;
        if(an) an.textContent=" · "+(p[2]||"?");
        if(dmg>was){ mstatHit(b, dmg-was); rollNum(num, was, dmg); } else if(dmg!==was){ rollNum(num, dmg, dmg); } });
      hitsSync(); return;
    }
    host.dataset.key=key; host.innerHTML = "";
    slotIds = [];
    for(let i=0;i<recs.length;i++){
      const p = recs[i].split("|");
      const id = p[0]||"?", dmg = (Math.round(parseFloat(p[1]))||0), anim = p[2]||"?";
      // Only fetch/cache icons for a known id — "?" is a transient/unknown character (a null
      // id from the engine) and would otherwise collide in the by-id cache.
      const known = !!id && id !== "?";
      slotIds[i] = id;
      const b = document.createElement("button");
      b.className = "mstat"; b.title = "Run Script";
      const icon = known ? iconById[id] : null;
      const pic = icon
        ? '<img class="mstat-pic" src="'+icon+'" alt="">'
        : '<span class="mstat-pic">'+MSTAT_ICO.fighter+'</span>';
      b.innerHTML = pic
        + '<span class="mstat-body"><span class="mstat-id">'+escapeHtml(id)+'</span>'
        + '<span class="mstat-meta"><b>'+dmg+'%</b><span class="an"> · '+escapeHtml(anim)+'</span></span></span>';
      const slot=i, cid=id; b._dmg=dmg;
      b.onclick=()=>openCharModal(slot, cid);
      b.oncontextmenu=e=>{ e.preventDefault(); e.stopPropagation(); fighterMenu(e, slot, cid); };
      host.appendChild(b);
      // Kick an immediate request the first time we see this id (fast first paint).
      if(known && !icon && !iconReq[id]){ iconReq[id]=true; ipcSend("@@icon:"+i); }
    }
    // the stage, beside the fighters: its script has an interpreter of its own too
    if(recs.length && stageName){
      const b = document.createElement("button");
      b.className = "mstat"; b.title = "Run Stage Script";
      b.innerHTML = '<span class="mstat-pic">'+MSTAT_ICO.stage+'</span>'
        + '<span class="mstat-body"><span class="mstat-id">'+escapeHtml(stageName)+'</span>'
        + '<span class="mstat-meta">stage</span></span>';
      b.onclick=()=>openCharModal("stage", stageName);
      host.appendChild(b);
    }
    hitsSync();
  }
  const MSTAT_ICO={
    fighter:'<svg viewBox="0 0 16 16" width="15" height="15" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"><circle cx="8" cy="5.5" r="2.6"/><path d="M3 14c.6-2.8 2.6-4.3 5-4.3s4.4 1.5 5 4.3"/></svg>',
    stage:'<svg viewBox="0 0 16 16" width="15" height="15" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"><path d="M2 11.5h12M4 11.5v2.5M12 11.5v2.5M5 7.5h6"/></svg>',
  };
  // the quick actions a fighter button carries: the same commands the console takes, sent as typed
  function fighterCmds(slot, id){
    const p="p"+slot, out=[];
    out.push({ label:"Run hscript…", act:()=>openCharModal(slot, id) }, { sep:1 });
    [0, 50, 100, 150].forEach(v=>out.push({ label:"Damage "+v+"%", act:()=>send("dmg "+p+" "+v) }));
    out.push({ label:"Set Damage…", act:()=>appPrompt("Damage for "+id, "", "Set", v=>{ if(isFinite(parseFloat(v))) send("dmg "+p+" "+parseFloat(v)); else toast("Damage has to be a number", "err"); }) }, { sep:1 });
    out.push({ label:"Log Hits on "+id, act:()=>hitsWatch(slot) }, { label:"Show Positions", act:()=>send("info") }, { label:"Reset Fighters", act:()=>send("reset") }, { sep:1 });
    out.push({ label:"KO "+id, danger:true, act:()=>{ mstatKo(slot); send("kill "+p); } });
    return out;
  }
  // the hits panel: a bounded `hits` watch, its reply read back into rows (the console still shows it whole)
  var HITS={ busy:null };
  function hitsSync(){
    const box=$("hits"); if(!box) return; box.hidden=!connected||!slotIds.length;
    const sel=$("hits-who"), want=sel.value; let html="";
    const nm=id=>id&&id!=="?"?id:"Fighter";      // (the slot only where two share a name)
    slotIds.forEach((id, i)=>{ const twin=slotIds.filter(x=>nm(x)===nm(id)).length>1; html+="<option value='"+i+"'>"+escapeHtml(nm(id))+(twin?" (p"+i+")":"")+"</option>"; });
    if(sel.dataset.html!==html){ sel.innerHTML=html; sel.dataset.html=html; sel.value=want||(slotIds.length>1?"1":"0"); }
    const go=$("hits-go"); go.disabled=HITS.busy!==null; go.textContent=HITS.busy!==null?"Watching…":"Watch";
  }
  function hitsWatch(slot){
    if(!connected) return; if(!$("screen-console").classList.contains("active")) goConsole();
    if(slot!==undefined){ hitsSync(); $("hits-who").value=String(slot); }
    const p=$("hits-who").value||"0", n=$("hits-len").value||"240"; HITS.busy=+p; hitsSync(); send("hits p"+p+" "+n);
  }
  function hitsParse(text){
    const lines=text.split("\n"), h=lines[0].match(/^HITS:p(\d+)\s+(.*)$/); if(!h) return null;
    const out={ p:+h[1], head:h[2], hits:[], total:null }; let cur=null;
    lines.slice(1).forEach(l=>{
      let m=l.match(/\+([\d.]+) damage at sample (\d+) -> launch ([\d.]+)\/sample at (-?\d+) deg \(sample \d+\), state (.*)$/);
      if(m){ cur={ dmg:+m[1], at:+m[2], launch:+m[3], deg:+m[4], state:m[5].trim(), text:l.trim() }; out.hits.push(cur); return; }
      m=l.match(/engine knockback ([\d.]+)\/frame at (-?\d+) deg/); if(m&&cur){ cur.kb=+m[1]; cur.kbDeg=+m[2]; cur.text+="\n"+l.trim(); return; }
      m=l.match(/total ([\d.]+) damage, ending at ([\d.]+)/); if(m) out.total={ dmg:+m[1], end:+m[2] };
    });
    return out;
  }
  function hitsGot(text){
    const r=hitsParse(text); if(!r) return; if(HITS.busy===r.p) HITS.busy=null; hitsSync();
    const list=$("hits-list"); if(!list) return; const run=document.createElement("div"), who=slotIds[r.p]&&slotIds[r.p]!=="?"?slotIds[r.p]:"p"+r.p;
    run.className="hits-run"; run.innerHTML="<span>"+escapeHtml(who)+"</span><span>"+(r.total?r.hits.length+" hit"+(r.hits.length===1?"":"s")+" · "+r.total.dmg.toFixed(1)+"%":"")+"</span>";
    const frag=document.createDocumentFragment(); frag.appendChild(run);
    if(!r.hits.length){ const n=document.createElement("div"); n.className="hits-none"; n.textContent=/^none/.test(r.head)?"No hits taken":r.head.replace(/\s*\(.*$/, ""); frag.appendChild(n); }
    r.hits.forEach(x=>{
      const b=document.createElement("button"); b.className="hits-row"; b.title="Frame "+x.at+". Click to copy";
      const kb=x.kb!==undefined?x.kb.toFixed(2)+" at "+x.kbDeg+"°":x.launch.toFixed(2)+" at "+x.deg+"°";
      b.innerHTML="<b>+"+x.dmg.toFixed(1)+"%</b><span class='kb' title='"+(x.kb!==undefined?"Knockback per frame, as the engine set it":"Distance moved per frame after the hit")+"'>"+kb+"</span>"+hitDial(x.kbDeg!==undefined?x.kbDeg:x.deg)+"<span class='st'>"+escapeHtml(x.state)+"</span>";
      b.onclick=()=>{ ctxCopy(x.text); toast("Copied"); }; frag.appendChild(b);
    });
    const fresh=Array.prototype.slice.call(frag.children); list.insertBefore(frag, list.firstChild);
    if(MOTION_OK()) fresh.forEach((el, i)=>{ el.style.setProperty("--i", i); el.classList.add("rise"); });
  }
  // a script: a file of commands, one a line, run in order through the same path a typed line takes
  const BATCH={ name:"" };
  function batchPick(){ pickFileCb("", p=>{ if(p) batchRun(p); }); }
  function batchRun(path){
    if(!connected){ toast("Connect to a game first", "err"); return; }
    if(!$("batch-bar").hidden){ toast("A script is already running", "err"); return; }
    BATCH.name=String(path).split(/[\\/]/).pop(); $("batch-name").textContent=BATCH.name; $("batch-at").textContent=""; $("batch-prog").style.width="0";
    $("batch-bar").hidden=false; add("system", "Running "+BATCH.name); ipcSend("@@batch:run:"+path);
  }
  function batchStop(){ ipcSend("@@batch:stop"); }
  window.onBatchLine=function(i, n, text){
    $("batch-at").textContent=(i+1)+" of "+n; $("batch-prog").style.width=Math.round((i+1)/Math.max(1, n)*100)+"%";
    add("you", text); cmdkKeep(text);
  };
  window.onBatchDone=function(ran, total, stopped, err){
    $("batch-bar").hidden=true;
    if(err){ add("engine", "Couldn't run the script: "+err, { error:true }); return; }
    if(!total){ toast(BATCH.name+" has no commands"); return; }
    add("system", stopped?"Stopped "+BATCH.name+" after "+ran+" of "+total:"Ran "+BATCH.name+" ("+total+" command"+(total===1?"":"s")+")");
  };
  function hitsClear(){ $("hits-list").innerHTML=""; }
  // a hit landing on a fighter: its number counts up to the new damage, and its button shakes as hard as the hit was
  function rollNum(el, from, to){
    if(!el) return; if(el._roll) cancelAnimationFrame(el._roll); if(!MOTION_OK()||from===to){ el.textContent=to+"%"; return; }
    const t0=performance.now(), dur=Math.min(700, 320+Math.abs(to-from)*12);
    const tick=now=>{ const k=Math.min(1, (now-t0)/dur), e=1-Math.pow(1-k, 3); el.textContent=Math.round(from+(to-from)*e)+"%"; el._roll=k<1?requestAnimationFrame(tick):0; };
    el._roll=requestAnimationFrame(tick);
  }
  // a hit lands: sparks burst from the fighter's chip, as many and as far as the damage was big, and the damage rises off it
  function fxHit(b, d){
    if(!MOTION_OK()||!b||!b.isConnected) return; const r=b.getBoundingClientRect(), cx=r.left+r.width/2, cy=r.top+r.height/2, layer=document.createElement("div");
    layer.className="fx-layer"; document.body.appendChild(layer); const n=Math.round(9+Math.min(14, d/2.5)), reach=30+Math.min(60, d*2), cols=["var(--accent)", "var(--yellow)", "#fff", "var(--orange)"];
    // (a ripple the chip's own shape, spreading out from its edge; the sparks leave from the edge too)
    const ring=document.createElement("i"), grow=6+Math.min(22, d*.8); ring.className="fx-ring"; Object.assign(ring.style, { left:r.left+"px", top:r.top+"px", width:r.width+"px", height:r.height+"px" }); layer.appendChild(ring);
    ring.animate([{ transform:"scale(1)", opacity:.95 }, { transform:"scale("+((r.width+grow*2)/r.width).toFixed(3)+","+((r.height+grow*2)/r.height).toFixed(3)+")", opacity:0 }], { duration:520, easing:"cubic-bezier(.1,.75,.3,1)" });
    for(let i=0;i<n;i++){ const p=document.createElement("i"), a=(i/n)*Math.PI*2+Math.random()*0.6, dist=reach*(0.55+Math.random()*0.6), sz=2+Math.random()*3+Math.min(3, d/15);
      // a streak pointing the way it flies, that shrinks to a dot as it slows
      const rot="rotate("+(a*180/Math.PI).toFixed(1)+"deg)", dx=(Math.cos(a)*dist).toFixed(1), dy=(Math.sin(a)*dist+8).toFixed(1), ex=cx+Math.cos(a)*r.width/2, ey=cy+Math.sin(a)*r.height/2;
      p.className="fx-spark"; p.style.left=ex+"px"; p.style.top=ey+"px"; p.style.width=(sz*3.2)+"px"; p.style.height=sz+"px"; p.style.color=p.style.background=cols[i%cols.length]; layer.appendChild(p);
      p.animate([{ transform:"translate(-50%,-50%) "+rot+" scaleX(1.4)", opacity:1 }, { transform:"translate(calc(-50% + "+(dx*.7)+"px), calc(-50% + "+(dy*.7)+"px)) "+rot+" scaleX(.9)", opacity:1, offset:.45 },
        { transform:"translate(calc(-50% + "+dx+"px), calc(-50% + "+dy+"px)) "+rot+" scale(.3)", opacity:0 }], { duration:560+Math.random()*320, easing:"cubic-bezier(.1,.75,.3,1)" }); }
    const pop=document.createElement("b"); pop.className="fx-pop"; pop.textContent="+"+d+"%"; pop.style.left=(r.left+r.width/2)+"px"; pop.style.top=r.top+"px"; pop.style.fontSize=Math.round(13+Math.min(9, d/5))+"px"; layer.appendChild(pop);
    pop.animate([{ transform:"translate(-50%,0) scale(.5)", opacity:0 }, { transform:"translate(-50%,-22px) scale(1.08)", opacity:1, offset:.28 }, { transform:"translate(-50%,-30px) scale(1)", opacity:1, offset:.6 }, { transform:"translate(-50%,-42px) scale(.96)", opacity:0 }],
      { duration:900, easing:"ease-out" });
    Promise.all(layer.getAnimations({ subtree:true }).map(a=>a.finished)).then(()=>layer.remove(), ()=>layer.remove());
  }
  function mstatHit(b, d){
    fxHit(b, d);
    const amp=Math.min(7, 1.6+d/5);
    moveBy(b, [{ transform:"none" }, { transform:"translateX("+(-amp)+"px) rotate(-1.2deg)" }, { transform:"translateX("+(amp*.8)+"px) rotate(.9deg)" },
      { transform:"translateX("+(-amp*.45)+"px)" }, { transform:"translateX("+(amp*.2)+"px)" }, { transform:"none" }], { duration:Math.min(560, 360+d*8), easing:"ease-out" });
    b.classList.remove("hit"); void b.offsetWidth; b.classList.add("hit");
  }
  function mstatKo(slot){
    const b=($("match-status")||{ children:[] }).children[slot]; if(!b) return;
    // the whole console takes the blow
    moveBy(document.querySelector("#screen-console .test-wrap"), [{ transform:"none" }, { transform:"translate(-7px,3px) rotate(-.25deg)" }, { transform:"translate(6px,-3px) rotate(.2deg)" },
      { transform:"translate(-4px,2px)" }, { transform:"translate(3px,-1px)" }, { transform:"translate(-1px,0)" }, { transform:"none" }], { duration:460, easing:"ease-out" });
    moveBy(b, [{ transform:"none", opacity:1 }, { transform:"translateY(-8px) rotate(-6deg) scale(1.06)", offset:.28 }, { transform:"translateY(4px) rotate(2deg) scale(.94)", opacity:.55, offset:.62 }, { transform:"none", opacity:1 }],
      { duration:620, easing:ease("spring-bouncy") });
  }
  function hitDial(deg){
    const r=deg*Math.PI/180, x=13+9*Math.cos(r), y=13-9*Math.sin(r);
    return "<svg class='dial' viewBox='0 0 26 26' aria-hidden='true'><circle cx='13' cy='13' r='11'/><path d='M13 13L"+x.toFixed(1)+" "+y.toFixed(1)+"'/><circle class='tip' cx='"+x.toFixed(1)+"' cy='"+y.toFixed(1)+"' r='2'/></svg>";
  }
  function fighterMenu(e, slot, id){ ctxOpen(e, [{ title:id }].concat(fighterCmds(slot, id))); }

  // Retry sweep: the very first request can land before the HUD texture is uploaded
  // (iconRaw -> ERR:notex -> empty), so re-ask every few seconds for any visible character
  // still missing an icon. Stops requesting an id as soon as it's cached.
  setInterval(function(){
    if(!connected) return;
    for(let i=0;i<slotIds.length;i++){
      const id=slotIds[i];
      if(id && id!=="?" && !iconById[id]) ipcSend("@@icon:"+i);
    }
  }, 2500);

  // ── per-character chat modal — run hscript on match.getCharacters()[slot] ──
  let charSlot = null;
  function openCharModal(slot, id){
    charSlot = slot;
    $("char-modal-title").textContent = (slot==="stage") ? (id + "  ·  stage") : (id + "  ·  slot " + slot);
    $("char-modal-prefix").textContent = (slot==="stage") ? "e@stage" : ("e@p"+slot);
    $("char-input").value = "";
    $("char-overlay").classList.add("show");
    setTimeout(()=>{ const i=$("char-input"); if(i) i.focus(); }, 30);
  }
  function closeCharModal(){ charSlot=null; $("char-overlay").classList.remove("show"); }
  function charSend(){
    if(charSlot===null) return;
    let v = $("char-input").value.trim(); if(!v) return;
    $("char-input").value="";
    // the script runs in the entity's OWN interpreter (`e@<target>`): the old dotted form
    // (`.getX()`) is still taken, read as a call on self
    const expr = (v.charAt(0)==="." || v.charAt(0)==="[") ? ("self"+v) : v;
    send("e@"+(charSlot==="stage" ? "stage" : ("p"+charSlot))+" "+expr);  // echoes to chat + mirrors into the modal
  }
  function charAdd(role, text){
    const m=$("char-msgs"); if(!m) return;
    const el=document.createElement("div"); el.className="char-msg "+role; el.textContent=text;
    m.appendChild(el); m.scrollTop=m.scrollHeight;
  }

  function atBottom(){ return scroll.scrollHeight - scroll.scrollTop - scroll.clientHeight < 60; }
  function bump(){ scroll.scrollTop = scroll.scrollHeight; }

  let lastSender = null;
  function add(role, text, opts={}){
    const stick = atBottom();
    const sender = role==="you" ? "you" : (role==="system" ? "system" : "engine");
    if(sender==="engine"){
      if(lastSender!=="engine"){
        const who=document.createElement("div"); who.className="who"; who.textContent="engine";
        messages.appendChild(who);
      }
      const el=document.createElement("div");
      el.className="msg engine"+(opts.error?" err":"");
      if(opts.code){ const c=document.createElement("div"); c.className="code"; c.textContent=text; el.appendChild(c); }
      else { el.textContent=text; }
      messages.appendChild(el);
    } else if(sender==="you"){
      const el=document.createElement("div");
      el.className="msg you"+(text.indexOf("\n")>=0?" multiline":""); // pre-wrap + mono for code
      el.textContent=text; messages.appendChild(el);
    } else {
      const el=document.createElement("div"); el.className="msg system"; el.textContent=text; messages.appendChild(el);
    }
    lastSender=sender;
    if(stick) bump();
    // While the per-character modal is open, mirror the conversation into it.
    if(charSlot!==null && (sender==="engine"||sender==="you")) charAdd(sender, text);
  }

  // connection state: `connected` = the engine socket is live; `modalUp` = an error/launch
  // modal is covering the console. The chat is usable ONLY when connected with no modal.
  let connected=false, modalUp=false;
  function refreshUi(){
    const dis = modalUp || !connected;
    $("input").disabled=dis; $("send").disabled=dis;
    document.querySelectorAll("#match-status button").forEach(b=>b.disabled=dis);
    // No live engine -> no live match: clear the status indicators (+ the char modal).
    if(!connected){ const ms=$("match-status"); if(ms&&ms.children.length){ ms.innerHTML=""; lastStatus=null; } iconById={}; iconReq={}; slotIds=[]; closeCharModal(); HITS.busy=null; }
    hitsSync();
    document.body.classList.toggle("blocked", modalUp);
    // Show the "not connected — launch the game" bar when disconnected and no modal is up.
    $("disco-bar").classList.toggle("show", !connected && !modalUp);
    { const pill=$("pill"), was=pill.classList.contains("live"); pill.classList.toggle("live", connected); pill.classList.toggle("busy", !connected&&modalUp);
      if(connected&&!was){ pill.classList.remove("clicked"); void pill.offsetWidth; pill.classList.add("clicked"); } }
    $("pilltext").textContent = connected ? ("Connected ("+engineName+")") : (modalUp ? "Connecting…" : "Disconnected");
    $("filename").textContent = charName || "–";
  }
  function setStatus(live){ connected=live; refreshUi(); }

  // ── connection menu (status-pill button): switch engine or disconnect ──────
  function toggleConnMenu(e){              // (the app's menu, under the pill; a second press on the pill shuts it)
    if(e) e.stopPropagation(); if(ctxClose.from==="pill"&&Date.now()-(ctxClose.at||0)<400) return;
    const r=$("pill").getBoundingClientRect();
    ctxOpen({ clientX:r.left, clientY:r.bottom+6 }, [
      { label:"Switch Game…", act:()=>openLaunchModal() },
      { label:"Publish…", act:()=>publishPick() },
      connected?{ label:"Show Overlay", act:()=>ipcSend("@@overlay:show") }:null,
      connected?{ sep:true }:null,
      connected?{ label:"Disconnect", danger:true, act:()=>connMenuDisconnect() }:null ]);
    const m=document.getElementById("ctx"); if(m) m.dataset.from="pill";
  }
  function connMenuDisconnect(){
    if(!connected) return;
    manualDisconnect = true;        // suppress the auto-reconnect flow on the socket drop
    setStatus(false);
    add("system","Disconnecting…");
    ipcSend("@@disconnect");
  }
  // Rust → manual disconnect finished tearing the engine down.
  window.onManualDisconnect=function(){
    flowState="idle"; hideModal(); setStatus(false);
    add("system","Disconnected.");
  };
  // Rust → SSF2 stopped answering (window closed / crashed). Unlike Fraymakers there's
  // no reconnect path, so just drop to disconnected and say so.
  window.onSsf2Closed=function(){
    if(!connected && engineName!=="SSF2") return; // already handled / not on SSF2
    flowState="idle"; hideModal(); setStatus(false);
    add("system","SSF2 closed");
    if(manualDisconnect){ manualDisconnect=false; return; }
    // (the engine stays SSF2: the prompt that follows offers to boot SSF2 again, never Fraymakers)
    if($("screen-console").classList.contains("active")){ flowState="prompt"; modalPrompt(); }
  };

  // engine → here (called by Rust via evaluate_script). RESDIAG diagnostics never reach the
  // page — Rust captures them for the Enhanced log and keeps them out of the engine chat.
  window.onLine = function(line){
    if(line.startsWith("PORT:")){ port = line.slice(5).trim(); return; }
    if(line.startsWith("HITS:")) hitsGot(line);
    if(line.startsWith("SYS:ERR:")){ if(HITS.busy!==null&&/hits/i.test(line)){ HITS.busy=null; hitsSync(); } add("engine", line.slice(8), {code:true,error:true}); return; }
    if(line.startsWith("SYS:OUT:")){ if(HITS.busy!==null&&/^SYS:OUT:hits/.test(line)){ HITS.busy=null; hitsSync(); } add("engine", line.slice(8), {code:true}); return; }
    if(line.startsWith("SYS:")){ add("system", line.slice(4)); return; }
    if(line.indexOf("HELLO_FROM_FRAYMAKERS")>=0) return;
    if(line.indexOf("READY")>=0){
      setStatus(true);
      // NOTE: the quick-boot match launch is fired HOST-SIDE now (Rust `fastboot::command`,
      // shared by the CLI and the GUI), so the page no longer launches a match here — it
      // just reflects the connection status. The "launching…" + LAUNCHED lines arrive over
      // the normal engine stream.
      return;
    }
    // a launch naming a fighter, stage or assist nothing installed provides: no match was started
    if(line.startsWith("LAUNCHFAIL")){
      const toks=line.slice(10).trim().split(/\s+/);
      const kind=toks[0]||"content", tok=toks[1]||"";
      const id=(tok.split("::").pop()||tok).split(".")[0];
      add("engine","Couldn't start the match: no installed "+kind+" is called "+id+". Publish it, or pick another.", {error:true});
      if(window.onBootFailed) onBootFailed("No installed "+kind+" is called “"+id+"”. Publish it or pick another.");
      return;
    }
    if(line.startsWith("LAUNCHED")){
      const toks=line.slice(8).trim().split(/\s+/);
      const tok=(toks[0]||"");
      const id=(tok.split("::").pop()||tok).split(".")[0];
      if(id){ charName=id; setStatus(true); }
      // the second token is the stage (`private::castlesiegessf2.castlesiegessf2`)
      const st=(toks[1]||""); stageName=(st.split("::").pop()||st).split(".")[0]||"";
      add("engine","Match launched · "+charName);
      return;
    }
    const error = line.indexOf("ERR")>=0;
    let body = line;
    if(body.startsWith("E:")) body=body.slice(2);
    if(body.startsWith("ERR: ")) body=body.slice(5);
    const code = error || /^(P:|T:|A:|M:|E:)/.test(line) || line.startsWith("E:");
    add("engine", body, {code, error});
  };

  function send(text){
    text=(text||"").trim(); if(!text) return;
    add("you", text); cmdkKeep(text);
    if(window.ipc && window.ipc.postMessage) window.ipc.postMessage(text);
  }

  // Composer: a growing textarea. Enter sends; Shift+Enter inserts a newline, so
  // multi-line hscript can be typed or pasted and sent as one message. (The wire is
  // newline-delimited; Rust folds the snippet onto one line — see collapse_multiline.)
  // This composer also subsumes the earlier Enter-key fix (a duplicate handler that
  // cleared the field before reading it, so Enter sent an empty string).
  const inputEl = $("input");
  function autogrow(){
    inputEl.style.height = "auto";
    inputEl.style.height = Math.min(inputEl.scrollHeight, 200) + "px";
    inputEl.classList.toggle("multiline", inputEl.value.indexOf("\n") >= 0);
  }
  function submit(){
    const v = inputEl.value; inputEl.value = ""; autogrow(); send(v); inputEl.focus();
  }
  $("send").onclick = submit;
  inputEl.addEventListener("input", autogrow);
  inputEl.addEventListener("keydown",(e)=>{
    if(e.key === "Enter" && !e.shiftKey){ e.preventDefault(); submit(); }
    // Shift+Enter falls through to the textarea's native newline insertion.
  });
  // per-character modal (matchStatus widget): Enter runs, backdrop click closes
  $("char-input").onkeydown=(e)=>{ if(e.key==="Enter") charSend(); };
  $("char-overlay").addEventListener("click",(e)=>{ if(e.target===$("char-overlay")) closeCharModal(); });

  // ── setup wizard (multi-step modal) ─────────────────────
  // One step per field, preceded by a welcome step. Back/Next walk the steps;
  // Next on the last step saves. First run can't be dismissed; a reopen (gear) can.
  const SETUP_STEPS = ["welcome","engines","output","appearance","github"];

  // ── appearance: theme, how the editor's panels sit, and glass; a pref like the dock's, applied at once
  const LOOK_DEFAULT = { theme:"dark", layout:"detached", glass:"on" };
  function lookGet(){ try{ return Object.assign({}, LOOK_DEFAULT, JSON.parse(prefGet("peptide.look")||"{}")); }catch(_){ return Object.assign({}, LOOK_DEFAULT); } }
  function lookApply(){
    const l=lookGet(), r=document.documentElement; LQ.ink=null;
    const dark=window.matchMedia&&window.matchMedia("(prefers-color-scheme: dark)").matches;
    r.dataset.theme = l.theme==="system" ? (dark?"dark":"light") : l.theme;
    if(r.dataset.compact&&typeof DKC!=="undefined") DKC.layoutWas=l.layout; else r.dataset.layout = l.layout; r.dataset.glass = l.glass; if(typeof dkCuts==="function"&&DK.els) dkCuts();
    tcRead(); try{ tintApply(); }catch(_){} try{ if(typeof TRAIL!=="undefined"){ trailDraw(); if(typeof sndLaneDraw==="function") sndLaneDraw(); } }catch(_){}
    document.querySelectorAll("[data-look]").forEach(g=>g.querySelectorAll("button").forEach(b=>b.classList.toggle("on", b.dataset.v===l[g.dataset.look])));
    try{ requestAnimationFrame(dkDrawn); }catch(_){}
  }
  function lookSet(k,v){ const l=lookGet(); l[k]=v; prefSet("peptide.look", JSON.stringify(l)); const first=k==="layout"&&MOTION_OK()&&typeof DK!=="undefined"?dkRects():null; lookApply(); if(first) dkFlip(first); }   // (the panels morph between detached and attached)
  document.querySelectorAll("[data-look]").forEach(g=>g.querySelectorAll("button").forEach(b=>b.addEventListener("click",()=>lookSet(g.dataset.look,b.dataset.v))));
  if(window.matchMedia) window.matchMedia("(prefers-color-scheme: dark)").addEventListener("change", lookApply);
  lookApply();
  let setupStep = 0, setupFirst = true, setupBoot = "";      // (setupBoot: the build of Fraymakers picked, by its file; empty is the SDL one)
  const setupOverlay = $("setup-overlay");

  function openSetupModal(){
    setupFirst = !CFG.configured;
    setupStep = 0;
    $("s-fraymakers").value = CFG.fraymakersRoot || "";
    $("s-ssf2").value       = CFG.ssf2App || "";
    $("s-graphics").hidden  = true;                                   // (shown once the folder is seen to have both builds)
    graphicsPick(CFG.bootName || "");
    $("s-output").value     = CFG.outputDir || "";
    $("setup-modal").classList.toggle("settings", !setupFirst);      // (a reopen is Settings: every section at once, not the walk-through)
    $("set-title").hidden = setupFirst;
    buildDots();
    renderStep();
    setupOverlay.classList.add("show");
    ghAsk("status");
  }
  function graphicsPick(boot){ setupBoot=boot; $("s-graphics").querySelectorAll("button").forEach(b=>b.classList.toggle("on", (b.dataset.boot==="hlboot.dat")===(boot==="hlboot.dat"))); }
  $("s-graphics").querySelectorAll("button").forEach(b=>b.addEventListener("click",()=>graphicsPick(b.dataset.boot)));
  function closeSetupModal(){ setupOverlay.classList.remove("show"); }
  // backdrop click dismisses only on a reopen (never on the mandatory first run)
  setupOverlay.addEventListener("click",(e)=>{ if(e.target===setupOverlay && !setupFirst) closeSetupModal(); });

  function buildDots(){
    const d=$("wiz-dots"); d.innerHTML="";
    SETUP_STEPS.forEach((_,i)=>{ const s=document.createElement("div"); s.className="wiz-dot"; if(!setupFirst){ s.style.cursor="pointer"; s.onclick=()=>{ setupStep=i; renderStep(); }; } d.appendChild(s); });
  }
  function renderStep(){
    const name = SETUP_STEPS[setupStep], last = setupStep===SETUP_STEPS.length-1;
    if(!setupFirst){
      document.querySelectorAll("#setup-modal .wiz-step").forEach(s=>s.classList.toggle("active", s.dataset.step!=="welcome"));
      $("wiz-back").textContent="Cancel"; $("wiz-back").style.display=""; $("wiz-next").textContent="Save"; $("wiz-reset").style.display="";
      revalidateSetup(); return;
    }
    document.querySelectorAll("#setup-modal .wiz-step").forEach(s=>s.classList.toggle("active", s.dataset.step===name));
    [...$("wiz-dots").children].forEach((dot,i)=>dot.classList.toggle("on", i===setupStep));
    // Back ↔ Cancel on the first step; Next → Get started/Save on the last.
    const back=$("wiz-back");
    if(setupStep===0){ back.textContent="Cancel"; back.style.display = setupFirst ? "none" : ""; }
    else { back.textContent="Back"; back.style.display=""; }
    $("wiz-next").textContent = last ? (setupFirst ? "Get Started" : "Save") : "Next";
    // Reset only makes sense on a reopen, on the welcome step.
    $("wiz-reset").style.display = (!setupFirst && setupStep===0) ? "" : "none";
    revalidateSetup();
    const inp = document.querySelector("#setup-modal .wiz-step.active input");
    if(inp) setTimeout(()=>inp.focus(), 30);
  }
  function wizBack(){
    if(!setupFirst){ closeSetupModal(); return; }
    if(setupStep===0){ if(!setupFirst) closeSetupModal(); return; }
    setupStep--; renderStep();
  }
  function wizNext(){
    if(!setupFirst){ saveSetup(); return; }
    if(setupStep < SETUP_STEPS.length-1){ setupStep++; renderStep(); }
    else saveSetup();
  }

  // reset asks first, in the app's own dialog
  function resetSetup(){
    appAsk("Reset Settings?", "Folders and appearance reset, and setup starts over.",
      [{ label:"Cancel", quiet:true }, { label:"Reset", primary:true, act:()=>{ prefSet("peptide.look", "{}"); lookApply(); ipcSend("@@setup:reset"); } }]);   // (Rust clears the config and opens setup again)
  }
  function badge(id, ok){ const b=$(id); b.hidden=false; b.className="badge "+(ok?"ok":"no"); b.textContent=ok?"✓ Found":"Not Found"; }
  // each badge says whether the game is really there (Rust looks: onSetupChecked). neither game is
  // needed, so an empty box has none, and with both empty the step says Skip
  const SETUP_GAMES=[["fraymakers","s-fraymakers","b-fray"],["ssf2","s-ssf2","b-ssf2"]];
  function revalidateSetup(){
    SETUP_GAMES.forEach(([game, input, id])=>{ const at=$(input).value.trim(); if(at) ipcSend("@@setup:check:"+game+":"+at); else { $(id).hidden=true; if(game==="fraymakers") $("s-graphics").hidden=true; } });
    if(setupFirst&&SETUP_STEPS[setupStep]==="engines") $("wiz-next").textContent=SETUP_GAMES.some(([,input])=>$(input).value.trim()) ? "Next" : "Skip";
  }
  window.onSetupChecked = function(game, path, found, picks){
    const [,input,id]=SETUP_GAMES.find(g=>g[0]===game); if(path!==$(input).value.trim()) return;
    badge(id, found); if(game==="fraymakers") $("s-graphics").hidden=!picks;
  };
  ["s-fraymakers","s-ssf2"].forEach(id=>{
    const el=$(id); if(el) el.addEventListener("input", revalidateSetup);
  });
  function saveSetup(){
    const payload = JSON.stringify({
      fraymakersRoot: $("s-fraymakers").value.trim(),
      bootName:       setupBoot,
      ssf2App:        $("s-ssf2").value.trim(),
      outputDir:      $("s-output").value.trim(),
    });
    ipcSend("@@setup:save:"+payload);
  }
  window.onSetupSaved = function(cfg){
    CFG = cfg || CFG;
    const wasFirst=setupFirst; closeSetupModal();
    if(wasFirst) showScreen("home"); else toast("Settings saved");      // (Settings keeps you where you were)
  };

  // ── converter screen ────────────────────────────────────
  function runConvert(){
    const input = $("c-input").value.trim();
    if(!input){ showResult("c-result", "Pick an SSF2 file first.", "warn"); return; }
    // Gate on the permission confirmation before doing any work.
    $("convperm-overlay").classList.add("show");
  }
  function cancelConvertPermission(){ $("convperm-overlay").classList.remove("show"); CONV_OPEN=null; }
  function confirmConvertPermission(){
    $("convperm-overlay").classList.remove("show");
    doConvert();
  }
  // the file to convert: chosen, or dropped on the screen
  function convDropShow(){ const v=$("c-input").value.trim(), parts=v.split(/[\\/]/), name=parts.pop(); $("c-drop").classList.toggle("set", !!v);
    $("c-drop-name").textContent=v?name:"Choose or drop an SSF2 file or project"; $("c-drop-sub").textContent=v?(parts.length>3?"…/"+parts.slice(-3).join("/"):parts.join("/")):""; $("c-drop").title=v||"SSF2 File or Project"; }
  document.addEventListener("input", e=>{ if(e.target&&e.target.id==="c-input") convDropShow(); });
  // ── OPENING AN SSF2 FILE. it is edited as a FrayTools project that keeps its own code: asked first, made in the
  // background, then opened in the editor. the converter screen is only for making Fraymakers code
  let CONV_OPEN=null;
  // the last conversion asked for, and the files picked for what it found missing (sent with it once picked)
  let CONV_LAST=null, CONV_PICKS=[], CONV_PICK=null;
  window.onOpenRefused=function(path, why){
    const name=String(path).split(/[\\/]/).pop(), say=String(why||"");
    appAsk("Can't Open "+name, say.charAt(0).toUpperCase()+say.slice(1)+".", [{ label:"OK", primary:true }]);
  };
  window.onOpenFile=function(path){
    const name=String(path).split(/[\\/]/).pop();
    // (one at a time: what the page knows of a conversion is of the one that is running)
    if($("load-overlay").classList.contains("show")){ toast("A conversion is still running", "warn"); return; }
    if(/\.fraytools$/i.test(name)){ appGuard(()=>{ showScreen("trail"); ipcSend("@@trail:reload:"+JSON.stringify({ project:path })); }); return; }
    appAsk("Open "+name+"?", "It is converted to a FrayTools project.", [{ label:"Cancel", quiet:true }, { label:"Open", primary:true, act:()=>appGuard(()=>{
      CONV_OPEN={ path:path, name:name }; $("convperm-overlay").classList.add("show"); }) }]);
  };
  function doConvert(replace){
    // (an SSF2 file being opened: made in the settings' folder, kept in its own code, off the converter screen)
    // (a project kept in SSF2's code made a Fraymakers project beside it: the same, with its own folder named)
    if(CONV_OPEN){ loadShow((CONV_OPEN.output?"Converting ":"Opening ")+CONV_OPEN.name); CONV_LAST={ input:CONV_OPEN.path, output:CONV_OPEN.output||"", native:"ssf2", replace:replace===true, packages:CONV_PICKS }; ipcSend("@@convert:start:"+JSON.stringify(CONV_LAST)); return; }
    const input = $("c-input").value.trim();
    if(!input){ showResult("c-result", "Pick an SSF2 file first.", "warn"); return; }
    $("c-run").disabled = true;
    loadShow("Converting "+input.split(/[\\/]/).pop());
    $("c-result").innerHTML = ""; { const ch=$("conv-hero"); if(ch) ch.remove(); }
    const payload = JSON.stringify({
      input, output: $("c-output").value.trim(), name: $("c-name").value.trim(),
      id: $("c-id").value.trim(), displayName: $("c-display").value.trim(),
      miscSsf: $("c-misc").value.trim(),
      game: $("c-game").value.trim(),
      native: "fraymakers",
      replace: replace===true,
      packages: CONV_PICKS,
    });
    CONV_LAST = JSON.parse(payload);
    ipcSend("@@convert:start:"+payload);
  }
  // ── THE LOADER. a conversion's progress as the converter tells it: how far it has got, and what it is on
  function loadShow(title){ $("load-title").textContent=title; $("load-what").textContent="Starting…"; loadAt(0); $("load-overlay").classList.add("show"); }
  function loadAt(at){ const p=Math.max(0, Math.min(1, at))*100; $("load-fill").style.width=p.toFixed(1)+"%"; $("load-pct").textContent=Math.floor(p)+"%";
    document.querySelector("#load-overlay .load-bar").setAttribute("aria-valuenow", String(Math.floor(p))); }
  window.onConvertProgress = function(msg, at){ if(msg) $("load-what").textContent=msg; if(typeof at==="number") loadAt(at); };
  // the error's first line plainly, the whole chain of causes behind Details
  window.onConvertError = function(msg, detail){
    $("c-run").disabled = false; $("load-overlay").classList.remove("show"); CONV_PICKS=[];
    // a project of that name is already in the folder: replaced only when asked
    const EXISTS="already in this folder: ";
    if(String(msg||"").indexOf(EXISTS)===0){
      const names=String(msg).slice(EXISTS.length).split("\n")[0], one=names.indexOf(", ")<0;
      showResult("c-result", "");
      appAsk("Replace "+(one?names:"Projects")+"?", "Replacing deletes "+(one?"the "+names+" project":names)+" already in this folder.",
        [{ label:"Cancel", quiet:true, act:()=>{ CONV_OPEN=null; } }, { label:"Replace", primary:true, act:()=>doConvert(true) }]);
      return;
    }
    const first = String(msg||"").split("\n")[0];
    if(CONV_OPEN){ const name=CONV_OPEN.name; CONV_OPEN=null; appAsk("Can't Open "+name, first, [{ label:"OK", primary:true }]); return; }
    showResult("c-result", "Conversion failed: "+first, "warn");
    const more = String(detail||msg||"").trim();
    if(more && more!==first){
      const d=document.createElement("details"); d.className="conv-err";
      const s=document.createElement("summary"); s.textContent="Details";
      const pre=document.createElement("pre"); pre.textContent=more;
      d.appendChild(s); d.appendChild(pre); $("c-result").appendChild(d);
    }
  };
  window.onConvertDone = function(res){
    $("c-run").disabled = false; $("load-overlay").classList.remove("show");
    res = res || {};
    const opening=CONV_OPEN; CONV_OPEN=null;
    // what it uses from other SSF2 files it wasn't given: named, and the files asked for (once: a run with files picked
    // goes on; and not when the linked game was searched too, since what it lacks is rarely in a file at hand)
    const miss=res.missing||{}, borrowed=miss.borrowed||[], picked=CONV_PICKS.length>0; CONV_PICKS=[];
    if((miss.costumes||borrowed.length) && CONV_LAST){
      const who=(res.characters||[])[0]||(opening&&opening.name)||"This file", items=(miss.costumes?["misc.ssf (costumes)"]:[]).concat(borrowed);
      if(picked||miss.searched_game){ toast((picked?"Still missing: ":"Not found: ")+items.join(", "), "warn"); convFinish(res, opening); return; }
      const last=CONV_LAST;
      appAsk("Files Missing", "SSF2 wasn’t found, and "+who+" uses these from its files:",
        [{ label:"Continue", quiet:true, act:()=>convFinish(res, opening) },
         { label:"Open Settings", act:()=>{ convFinish(res, opening); openSetupModal(); } },
         { label:"Choose Files…", primary:true, act:()=>{ CONV_PICK={ last, opening, res }; ipcSend("@@pick:files:onMissingPicked:ssf,swf"); } }],
        ()=>convFinish(res, opening));
      askList(items);
      return;
    }
    convFinish(res, opening);
  };
  // the first ten of a list, under the text of the question being asked. `rest`: where the others are
  function askList(items, rest){
    const ul=document.createElement("ul"); ul.className="ask-list";
    items.slice(0, 10).forEach(n=>{ const li=document.createElement("li"); li.textContent=n; ul.appendChild(li); });
    if(items.length>10){ const li=document.createElement("li"); li.textContent=(items.length-10)+" more"+(rest||""); ul.appendChild(li); }
    $("ask").querySelector("p").after(ul);
  }
  // what a conversion warns of and what it left out, in one dialog
  const LEFT_REST=", in port_report.json in the project's folder";
  function convTold(warned, left){
    if(!warned.length&&!left.length) return;
    const all=warned.concat(left.map(l=>"left out: "+l));
    appAsk(warned.length?"Converted With Warnings":"Parts Left Out", warned.length?"The project is made, with these warnings.":"The project is made, without these parts of its source.",
      [{ label:"Copy", quiet:true, act:()=>ctxCopy(all.join("\n")) }, { label:"OK", primary:true }]);
    if(left.length) askList(left, LEFT_REST);
    if(!warned.length) return;
    // (each list goes in right under the text: the last one put in is the first one read)
    if(left.length){ const p=document.createElement("p"); p.textContent="These parts of its source are left out."; $("ask").querySelector("p").after(p); }
    askList(warned);
  }
  // the files picked for what a conversion found missing: the same conversion again, searching them
  window.onMissingPicked = function(paths){
    const p=CONV_PICK; CONV_PICK=null; if(!p) return;
    if(!(paths||[]).length){ convFinish(p.res, p.opening); return; }
    CONV_PICKS=paths; CONV_OPEN=p.opening;
    loadShow((p.opening&&!p.opening.output?"Opening ":"Converting ")+String(p.last.input).split(/[\\/]/).pop());
    CONV_LAST=Object.assign({}, p.last, { packages:paths, replace:true });
    ipcSend("@@convert:start:"+JSON.stringify(CONV_LAST));
  };
  function convFinish(res, opening){
    // (an SSF2 file opened: its new project opens in the editor)
    const made=(res.files||[])[0];
    if(opening){ if(made){ showScreen("trail"); ipcSend("@@trail:reload:"+JSON.stringify({ project:made }));
      convTold(res.warnings||[], res.leftOut||[]); } else toast("Couldn't open "+opening.name+": there's no project in it", "err"); return; }
    convHero(res);
    let html = "<span class='rok'>Converted "+escapeHtml((res.characters||[]).join(", "))+"</span>\n";
    html += "into "+escapeHtml(res.projectDir||"")+"\n";
    (res.files||[]).forEach(f=>{ html += "<span class='rfile'>"+escapeHtml(f)+"</span>\n"; });
    if((res.warnings||[]).length){
      html += "\n<span class='rwarn'>"+res.warnings.length+" warning(s):</span>\n";
      res.warnings.forEach(w=>{ html += "<span class='rwarn'>  • "+escapeHtml(w)+"</span>\n"; });
    }
    const left=res.leftOut||[];
    if(left.length){
      html += "\n<span class='rwarn'>left out:</span>\n";
      left.slice(0, 10).forEach(l=>{ html += "<span class='rwarn'>  • "+escapeHtml(l)+"</span>\n"; });
      if(left.length>10) html += "<span class='rwarn'>  • "+(left.length-10)+" more"+LEFT_REST+"</span>\n";
    }
    // Offer to add the Fraymakers publish folder (so publishing goes into the game).
    const c=(res.characters||[])[0];
    if(c && CFG.fraymakersFound){
      html += "\n";
      $("c-result").innerHTML = html;
      const btn=document.createElement("button"); btn.className="btn-sm"; btn.style.marginTop="6px";
      btn.textContent="Add Publish Folder";
      btn.onclick=()=>{ btn.disabled=true; ipcSend("@@publish:add:"+JSON.stringify({char:c, output:$("c-output").value.trim()})); };
      $("c-result").appendChild(btn);
      return;
    }
    $("c-result").innerHTML = html;
  };
  // the fighter just made, standing there: its own animation playing, and a way straight into it
  function convHero(res){
    const old=$("conv-hero"); if(old) old.remove(); const proj=(res.files||[])[0]; if(!proj) return;
    const box=document.createElement("div"); box.className="conv-hero"; box.id="conv-hero"; box.dataset.path=proj;
    box.innerHTML="<canvas></canvas><div class='who'><span class='nm'></span><button class='btn-primary'>Open in Editor</button></div>";
    box.querySelector(".nm").textContent=(res.characters||[])[0]||proj.split(/[\\/]/).pop().replace(/\.fraytools$/i, "");
    box.querySelector("button").onclick=()=>{ screenHero(box); homeRecent(proj); };
    $("c-result").parentNode.insertBefore(box, $("c-result")); box.querySelector("canvas").style.visibility="hidden"; delete SPRITE.got[proj];
    spriteGet(proj, sp=>{ const cv=box.querySelector("canvas"); if(!sp||!box.isConnected){ cv.remove(); return; } convReveal(cv, sp, ()=>{ cv.style.visibility=""; spritePlay(cv, sp); }); });
  }
  // the fighter assembles itself: its pictures fly in from all over and settle into a sheet where it will stand, the sheet
  // folds into the middle, and the fighter steps out of it
  function convReveal(cv, sp, show){
    const R=cv.getBoundingClientRect(), seen=new Set(), pics=[];
    (sp.move.frames||[]).forEach(fr=>(fr||[]).forEach(i=>{ const sy=sp.move.syms[i], im=sy&&sp.imgs[sy.img]; if(im&&im.width&&!seen.has(sy.img)){ seen.add(sy.img); pics.push(im); } }));
    if(!MOTION_OK()||!pics.length||!R.width){ show(); return; }
    const list=pics.slice(0, 16), cols=Math.ceil(Math.sqrt(list.length)), rows=Math.ceil(list.length/cols), cell=Math.floor((R.width-12)/cols), ch=Math.floor((R.height-12)/rows);
    const layer=document.createElement("div"); layer.className="fx-layer"; document.body.appendChild(layer);
    const tiles=list.map((im, i)=>{
      const t=document.createElement("canvas"), k=Math.min((cell-6)/im.width, (ch-6)/im.height, 2), dpr=window.devicePixelRatio||1; t.className="fx-tile"; t.width=Math.max(1, Math.round(im.width*k*dpr)); t.height=Math.max(1, Math.round(im.height*k*dpr));
      t.style.width=(im.width*k)+"px"; t.style.height=(im.height*k)+"px"; const x=t.getContext("2d"); x.imageSmoothingEnabled=false; x.drawImage(im, 0, 0, t.width, t.height); layer.appendChild(t);
      const gx=R.left+6+(i%cols)*cell+cell/2, gy=R.top+6+Math.floor(i/cols)*ch+ch/2, a=Math.random()*Math.PI*2, far=Math.max(innerWidth, innerHeight)*(0.45+Math.random()*0.3);
      const sx=Math.max(20, Math.min(innerWidth-20, gx+Math.cos(a)*far)), sy0=Math.max(20, Math.min(innerHeight-20, gy+Math.sin(a)*far)), spin=(Math.random()-.5)*160;
      t.style.left=gx+"px"; t.style.top=gy+"px";
      t.animate([{ transform:"translate(calc(-50% + "+(sx-gx).toFixed(0)+"px), calc(-50% + "+(sy0-gy).toFixed(0)+"px)) rotate("+spin.toFixed(0)+"deg) scale(.6)", opacity:0, filter:"blur(4px)" },
        { opacity:1, filter:"blur(0px)", offset:.35 }, { transform:"translate(-50%,-50%)", opacity:1, filter:"blur(0px)" }], { duration:720, delay:i*55, easing:ease("spring-soft"), fill:"both" });
      return { t:t, gx:gx, gy:gy };
    });
    const sheet=document.createElement("div"); sheet.className="fx-sheet"; Object.assign(sheet.style, { left:R.left+"px", top:R.top+"px", width:R.width+"px", height:R.height+"px" }); layer.insertBefore(sheet, layer.firstChild);
    const gather=720+list.length*55;
    sheet.animate([{ opacity:0, transform:"scale(.9)" }, { opacity:1, transform:"none" }], { duration:420, delay:Math.max(0, gather-520), easing:ease("spring"), fill:"both" });
    setTimeout(()=>{
      // (the sheet folds into the middle, and the fighter steps out)
      const cx=R.left+R.width/2, cy=R.top+R.height/2;
      tiles.forEach((o, i)=>o.t.animate([{ transform:"translate(-50%,-50%)", opacity:1 }, { transform:"translate(calc(-50% + "+(cx-o.gx).toFixed(0)+"px), calc(-50% + "+(cy-o.gy).toFixed(0)+"px)) scale(.2)", opacity:0 }],
        { duration:340, delay:i*12, easing:"cubic-bezier(.5,0,.75,0)", fill:"both" }));
      sheet.animate([{ opacity:1 }, { opacity:0, transform:"scale(.96)" }], { duration:380, delay:200, fill:"both", easing:"ease-in" });
      setTimeout(()=>{ show(); cv.animate([{ transform:"scale(.35) translateY(18px)", filter:"brightness(2.4) blur(3px)", opacity:0 }, { opacity:1, offset:.25 }, { transform:"none", filter:"none", opacity:1 }],
        { duration:700, easing:ease("spring-bouncy") }); }, 300);
      setTimeout(()=>layer.remove(), 900);
    }, gather+380);
  }
  window.onPublishResult = function(ok, msg){
    const d=document.createElement("div"); d.className = ok?"rok":"rwarn"; d.textContent = msg;
    $("c-result").appendChild(d);
  };

  // ── jobs on a project (the packer's publish): run from the editor's
  // menus for the open project, or for one picked; what a job says while it runs shows where the user is, its result in a dialog
  function jobSay(msg){ if($("screen-trail").classList.contains("active")) trailStatus(msg||"working…"); else if($("screen-console").classList.contains("active")&&msg) add("system", msg); }
  function jobDone(ok, msg){ trailStatus(""); if(ok&&!/\nWarning: /.test(msg||"")&&String(msg||"").split("\n").length<=2&&String(msg||"").length<=160){ toast(msg||"Done", "ok"); return; } appAsk(ok?"Done":"Failed", String(msg||""), [{ label:"Copy", quiet:true, act:()=>{ ctxCopy(msg||""); jobThen(); } }, { label:"Close", primary:true, act:jobThen }], jobThen); $("ask").job=true; }
  // (what is asked after a result waits until it has been read)
  let jobNext=null; function jobThen(){ const f=jobNext; jobNext=null; if(f) f(); }
  function runPack(project){ if(!project) return; jobSay("publishing…"); ipcSend("@@pack:"+JSON.stringify({ project:project })); }
  function publishPick(){ pickFileCb("fraytools", path=>{ if(path) runPack(path); }); }
  // the not-built prompt's publish finished: on success the boot picks back up (READY spawns
  // into the chat); on failure the prompt comes back so they can retry or cancel
  function buildBootDone(ok, msg){
    pendingBuildBoot=false;
    if(ok){
      add("system","Published “"+_buildChar+"”. Launching…");
      charName=_buildChar;
      startBoot(true);
    } else {
      modalNotBuilt(_buildChar, _buildProject, "Publish failed: "+(msg||"unknown error"));
    }
  }
  // the built-in packer's progress and result: on the Publish screen, or, when the not-built
  // prompt asked for it, straight on into the boot
  // publish folders outside the project and the game, which a publish skipped: asked once, the answer kept on this computer
  window.onPublishAsk = function(project, folders){
    if($("ask")&&$("ask").job){ jobNext=()=>onPublishAsk(project, folders); return; }
    const say=yes=>{ ipcSend("@@places:"+JSON.stringify({ project, folders, yes })); if(yes) runPack(project); };
    appAsk("Export to "+(folders.length>1?"These Folders":"This Folder")+"?", "This project publishes outside its own folder.",
      [{ label:"Don't Export", quiet:true, act:()=>say(false) }, { label:"Export", primary:true, act:()=>say(true) }]);
    askList(folders);
  };
  window.onPackProgress = function(msg){
    if(pendingBuildBoot){ if(msg) mMsg.textContent=msg; return; }
    jobSay(msg||"publishing…");
  };
  window.onPackResult = function(ok, msg){
    if(pendingBuildBoot){ buildBootDone(ok, msg); return; }
    jobDone(ok, msg);
  };

  function showResult(id, text, kind){
    const el=$(id); if(!el) return;
    el.innerHTML = "<span class='"+(kind==="warn"?"rwarn":(kind==="ok"?"rok":""))+"'>"+escapeHtml(text).replace(/\n/g, "<br>")+"</span>";
  }
  function escapeHtml(s){ return trailEsc(s||""); }

  // ── connection flow: on a drop, a blocking modal greys the whole UI and walks through
  //    reconnect → one more try → "open it?" (Quick / Regular Boot) → connecting.
  const overlay=$("overlay"), modal=$("modal"), mTitle=$("m-title"), mMsg=$("m-msg"),
        mErr=$("m-err"), actions=$("m-actions"), mIcon=$("m-icon"), mCrash=$("m-crashlog"),
        patchbar=$("patchbar"), patchFill=$("patchbar-fill"), patchLabel=$("patchbar-label");
  let flowState="idle"; // idle | re1 | re2 | prompt | booting | crashed

  function resetPatchbar(){
    patchbar.classList.remove("show"); patchFill.style.width="0"; patchLabel.textContent="";
    mCrash.classList.remove("show"); mCrash.textContent=""; dlgIcon("plug");
    $("crashlog-tabs").classList.remove("show");
  }

  function blockUi(on){ modalUp=on; refreshUi(); }
  // Dismiss an error/launch modal but STAY in the debugger. Leaves the game disconnected,
  // so the chat greys out and the "Launch game" bar appears.
  function dismissModal(){ flowState="idle"; pendingBuildBoot=false; hideModal(); }
  // The disconnected-bar "Launch game" button — offer Quick / Regular boot.
  function launchGame(){ flowState="prompt"; modalPrompt(); }
  function modalWorking(title, msg){
    modal.classList.add("working"); modal.classList.remove("prompt");
    mTitle.textContent=title; mMsg.textContent=msg||""; mErr.textContent=""; actions.innerHTML="";
    resetPatchbar();
    overlay.classList.add("show"); blockUi(true);
  }
  function modalPrompt(err){
    modal.classList.remove("working"); modal.classList.add("prompt");
    resetPatchbar();
    // a launch that failed before the engine ran (no install, a missing file, a failed patch)
    // is a setup problem, not a closed game: say so and offer Setup alongside a retry
    const game=engineName==="SSF2"?"SSF2":"Fraymakers"; if(!err&&!gameHere(game==="SSF2"?"ssf2":"fraymakers")) err=game+" wasn’t found. Set where it is in Settings.";
    const setupIssue=!!err && !/didn.t connect/i.test(err);
    mTitle.textContent=setupIssue ? game+" Couldn’t Start" : game+" Isn’t Open";
    mMsg.textContent=setupIssue ? "" : "Do you want to open it?"; mErr.textContent=err||""; actions.innerHTML="";
    if(setupIssue){
      const st=document.createElement("button");
      st.className="btn-primary"; st.textContent="Open Settings";
      st.onclick=()=>{ dismissModal(); setStatus(false); openSetupModal(); };
      actions.appendChild(st);
    }
    // Quick (fast) boot only applies WITH a character to bake; otherwise just a normal boot.
    if(charName){
      const quick=document.createElement("button");
      quick.className=setupIssue?"btn-ghost":"btn-primary"; quick.textContent="Quick Boot"; quick.onclick=()=>startBoot(true);
      actions.appendChild(quick);
    }
    const reg=document.createElement("button");
    reg.className=(charName||setupIssue)?"btn-ghost":"btn-primary"; reg.textContent=charName?"Regular Boot":(setupIssue?"Try Again":"Boot "+game);
    reg.onclick=()=>startBoot(false);
    actions.appendChild(reg);
    overlay.classList.add("show"); blockUi(true);
  }
  // The picked character has never been published to a `.fra`. Instead of the
  // misleading "Fraymakers isn't open" prompt, offer to publish it right here:
  // [Publish Now] builds the package in-process, then continues the boot into the chat
  // once the `.fra` exists. [Cancel] backs out to the disconnected bar.
  let _buildChar="", _buildProject="", pendingBuildBoot=false;
  function modalNotBuilt(ch, project, err){
    flowState="notbuilt";
    _buildChar=ch||charName; _buildProject=project||"";
    modal.classList.remove("working"); modal.classList.add("prompt");
    resetPatchbar();
    dlgIcon("box");
    mTitle.textContent="“"+_buildChar+"” Isn’t Published";
    mMsg.textContent="Publish it to launch it.";
    mErr.textContent=err||"";
    actions.innerHTML="";
    const exportBtn=document.createElement("button");
    exportBtn.className="btn-primary"; exportBtn.textContent="Publish Now";
    exportBtn.onclick=()=>exportThenBoot();
    const cancel=document.createElement("button");
    cancel.className="btn-ghost"; cancel.textContent="Cancel"; cancel.onclick=()=>dismissModal();
    actions.appendChild(exportBtn); actions.appendChild(cancel);
    overlay.classList.add("show"); blockUi(true);
  }
  // Publish _buildProject with the built-in packer (the same @@pack the Publish screen uses),
  // showing the working spinner; onPackResult routes back here while pendingBuildBoot is set.
  function exportThenBoot(){
    if(!_buildProject){ modalNotBuilt(_buildChar, "", "No project to publish."); return; }
    const startPack=()=>{
      flowState="building"; pendingBuildBoot=true;
      modalWorking("Publishing “"+_buildChar+"”…","Building its package.");
      ipcSend("@@pack:"+JSON.stringify({project:_buildProject, boot:true}));
    };
    if(TRAIL.data&&TRAIL.data.path===_buildProject&&appDirty()){
      TRAIL.afterSave=startPack;
      trailSaveAll(false);
      return;
    }
    startPack();
  }
  function hideModal(){ overlay.classList.remove("show"); blockUi(false); resetPatchbar(); }
  // boot hit a never-published character → the dedicated "isn't built yet" modal.
  window.onNotBuilt=function(ch, project){
    if(!$("screen-console").classList.contains("active")) return;
    setStatus(false);
    _buildChar=ch||charName; _buildProject=project||"";
    modalNotBuilt(ch, project, "");
  };
  // The engine crashed — show its log (Enhanced = the patched-engine RESDIAG diagnostics,
  // default; Raw = the engine's error.log from Rust) with a toggle, and offer to relaunch.
  let _crashRaw="", _crashEnhanced="";
  function setCrashView(mode){
    $("cl-tab-enhanced").classList.toggle("active", mode==="enhanced");
    $("cl-tab-raw").classList.toggle("active", mode==="raw");
    mCrash.textContent = (mode==="raw") ? _crashRaw : _crashEnhanced;
  }
  function modalCrash(raw, interp){
    flowState="crashed";
    modal.classList.remove("working"); modal.classList.add("prompt");
    resetPatchbar();
    dlgIcon("crash");
    mTitle.textContent="Fraymakers crashed";
    mMsg.textContent="The engine stopped unexpectedly.";
    mErr.textContent="";
    // Engine log = the intact error.log. Enhanced = Peptide's host-side diagnosis
    // (interpreter::interpret_crash): plain-English translation + abridged exception.
    _crashRaw = raw || "No crash log.";
    _crashEnhanced = interp || "No diagnosis.";
    $("crashlog-tabs").classList.add("show");
    mCrash.classList.add("show");
    setCrashView("enhanced");   // default to the enhanced log
    actions.innerHTML="";
    const quick=document.createElement("button");
    quick.className="btn-primary"; quick.textContent="Quick Boot"; quick.onclick=()=>startBoot(true);
    const reg=document.createElement("button");
    reg.className="btn-ghost"; reg.textContent="Regular Boot"; reg.onclick=()=>startBoot(false);
    actions.appendChild(quick); actions.appendChild(reg);
    overlay.classList.add("show"); blockUi(true);
  }
  window.onCrash=function(raw, interp){
    if(!$("screen-console").classList.contains("active")) return;
    setStatus(false);
    spawned=false;             // re-arm the auto-spawn for the next Quick Boot
    modalCrash(raw||"", interp||"");
  };
  function ipcSend(m){
    if(window.__PANE__&&String(m).indexOf("@@peer:")!==0){ if(!window.__peerQuiet) ipcSend("@@peer:"+JSON.stringify({ to:"main", msg:{ ipc:String(m) } })); return; }
    if(window.ipc && window.ipc.postMessage) window.ipc.postMessage(m);
  }

  // The patcher streams its bytecode-symbol preflight here (done/total + the symbol
  // it's resolving). Shown as a real progress bar inside the boot modal so a patch
  // (incl. a slow one on a new Fraymakers build) is visible, not a frozen spinner.
  window.onPatchProgress=function(done, total, label){
    if(flowState!=="booting") return;
    patchbar.classList.add("show");
    const pct = total>0 ? Math.round(done*100/total) : 0;
    patchFill.style.width = pct+"%";
    patchLabel.textContent = "Verifying engine "+done+"/"+total+(label?("  ·  "+label):"");
    if(done>=total && total>0){ mMsg.textContent="Engine verified. Launching…"; }
  };

  // reconnecting doesn't block the app: the not-connected capsule says so while it tries, with Stop
  function reconnShow(text){ const b=$("disco-bar"); b.classList.add("busy"); $("disco-text").textContent=text; $("disco-go").textContent="Stop"; hideModal(); }
  function reconnDone(){ const b=$("disco-bar"); b.classList.remove("busy"); $("disco-text").textContent="Not connected"; $("disco-go").textContent="Connect…"; }
  function discoGo(){ if($("disco-bar").classList.contains("busy")){ flowState="idle"; reconnDone(); } else openLaunchModal(); }
  function startReconnect(){
    if(engineName==="SSF2"){ flowState="prompt"; modalPrompt(); return; }      // (SSF2 has no session to find again: offer to boot it)
    flowState="re1";
    reconnShow("Reconnecting to Fraymakers…");
    ipcSend("@@reconnect");
  }
  function startBoot(quick){
    if(engineName==="SSF2"){                                   // SSF2's boots: with the fighter (quick), or to its menus
      if(quick&&charName){ $("ssf2-char").value=charName; launchSsf2(); } else { $("ssf2-char").value=""; launchSsf2(); } return; }
    flowState="booting";
    // Quick (fast) boot only makes sense WITH a character to bake; with none, fall
    // back to a normal boot regardless of which button was pressed.
    const useQuick = quick && (!!charName || !!lastMatch);
    modalWorking("Connecting to Fraymakers…", useQuick?("Booting "+(charName||"a match")+"…"):"Launching Fraymakers…");
    syncEngineLogging();
    // a quick boot after the launch screen's match restarts that match, both players and all
    if(useQuick && lastMatch) ipcSend("@@boot:match:"+JSON.stringify(lastMatch));
    else ipcSend(useQuick ? ("@@boot:quick:"+charName) : "@@boot:regular");
  }

  window.onDisconnected=function(){
    setStatus(false);
    // A user-initiated disconnect (status menu) must NOT trigger the auto-reconnect
    // flow — the socket EOF that follows the kill is expected. onManualDisconnect
    // already set the disconnected state; just consume the drop and stop.
    if(manualDisconnect){ manualDisconnect=false; flowState="idle"; hideModal(); reconnDone(); return; }
    // Only chase a dropped engine while the user is on the console screen — a drop
    // is irrelevant on Home / Convert / the editor, and we never auto-booted there.
    if(!$("screen-console").classList.contains("active")) return;
    if(flowState!=="idle") return; // already walking the flow
    startReconnect();
  };
  // a reconnect attempt found no session: first failure -> try once more; second -> the prompt
  window.onReconnectFailed=function(reason){
    if(flowState==="re1"){
      flowState="re2";
      reconnShow("Trying once more…");
      ipcSend("@@reconnect");
    } else if(flowState==="re2"){
      reconnDone(); flowState="prompt"; modalPrompt();
    }                                                  // (stopped meanwhile: nothing more to say)
  };
  // boot launch failed / Fraymakers not found -> straight to "doesn't seem to be open"
  window.onBootFailed=function(msg){ flowState="prompt"; modalPrompt(msg||""); };
  // SSF2 boot failed — a dedicated, correctly-branded modal (NOT the Fraymakers
  // "doesn't seem to be open" / crash prompt). Just an explanation + Close.
  window.onSsf2BootFailed=function(msg){
    flowState="idle";
    modal.classList.remove("working"); modal.classList.add("prompt");
    resetPatchbar();
    $("crashlog-tabs").classList.remove("show"); mCrash.classList.remove("show");
    dlgIcon("warn");
    mTitle.textContent="SSF2 couldn’t start";
    mMsg.textContent=msg||"The SSF2 app could not be patched or launched.";
    mErr.textContent="";
    actions.innerHTML="";
    const ok=document.createElement("button");
    ok.className="btn-ghost"; ok.textContent="Close";
    ok.onclick=()=>{ dismissModal(); setStatus(false); };
    const again=document.createElement("button");
    again.className="btn-primary"; again.textContent="Try Again";
    again.onclick=()=>{ engineName="SSF2"; startBoot(!!charName); };
    actions.append(ok, again);
    if(/in Settings/.test(msg||"")){ again.className="btn-ghost"; const st=document.createElement("button"); st.className="btn-primary"; st.textContent="Open Settings"; st.onclick=()=>{ dismissModal(); setStatus(false); openSetupModal(); }; actions.append(st); }
    overlay.classList.add("show"); blockUi(true);
  };
  window.onReconnected=function(p, ch, autospawn, eng){
    if(p) port=p; if(ch) charName=ch;
    engineName = eng || "Fraymakers";
    manualDisconnect = false;   // a fresh connection clears any pending manual-disconnect guard
    flowState="idle"; hideModal(); reconnDone(); setStatus(true);
    spawned = !autospawn; // quick boot re-arms auto-spawn; reconnect/regular leaves the match as-is
    add("system","Connected to "+engineName+(charName?(" · "+charName):"")+".");
    if(!$("screen-console").classList.contains("active")) toast("Connected to "+engineName, "ok");
  };

  // the page is ready: was Peptide started by a link from the marketplace?
  ipcSend("@@injections:link");

  // Default screen before Rust calls bootRoute (e.g. the static :8777 preview,
  // where window.ipc is absent). Real runs get routed by bootRoute immediately.
  if(!document.querySelector(".screen.active")){ showScreen("home"); }
  peerRelay();
