  function trailReload(){ if(TRAIL.data) ipcSend("@@trail:reload:"+JSON.stringify({ project:TRAIL.data.path, also:TRAIL.also })); }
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
    const d=TRAIL.data; let h="";
    (entry.notes||[]).concat(d.problems||[]).forEach(n=>{ h+="<div class='tv-warn'>"+trailEsc(n)+"</div>"; });
    if(sim&&sim.error) h+="<div class='tv-warn'>"+trailEsc(sim.error)+"</div>";
    if(sim&&sim.logs.length){ h+="<div class='l-label'>Log</div>"; sim.logs.forEach(l=>{ h+="<div class='tv-edit'>"+trailEsc(l)+"</div>"; }); }
    $("trail-info").innerHTML=h;
  }
  function trailMid(c){ return [(c[0][0]+c[1][0]+c[2][0]+c[3][0])/4, (c[0][1]+c[1][1]+c[2][1]+c[3][1])/4]; }
  // one pose: every picture the frame shows, placed by its own scale, turn and position
  function trailPose(ctx, move, f, Z, ox, oy, dpr, alpha, tint){
    (move.frames[f]||[]).forEach(i=>{
      const s=move.syms[i], im=TRAIL.imgs[s.img]; if(!im || !im.naturalWidth) return;
      const r=s.rot*Math.PI/180, sx=s.sx*Z*dpr, sy=s.sy*Z*dpr;
      ctx.setTransform(sx*Math.cos(r), sx*Math.sin(r), -sy*Math.sin(r), sy*Math.cos(r), (ox+s.x*Z)*dpr, (oy+s.y*Z)*dpr);
      ctx.globalAlpha=(s.alpha==null?1:s.alpha)*alpha; if(tint) ctx.filter=tint; ctx.drawImage(im, 0, 0);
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
    const step=Math.max(10, nice(8/Z)), major=nice(Math.max(step*2, 56/Z)), line=u=>u===0?"rgba(209,124,94,.95)":(u%major===0?tcA(.16):tcA(.06));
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
    const sim=TRAIL.run&&move&&now.entry?(TRAIL.sims[TRAIL.entry]||(TRAIL.sims[TRAIL.entry]=trailSim(d, TRAIL.entry))):null;
    trailVars(); trailLibrary();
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
      label("every frame's box, numbered", x+8, y+H-8, TRAIL_MUTED);
    });
    TRAIL.runTop=run.length?top-22:0; trailStage(); trailLanes();
    if(!run.length) return;
    label("what the project's trail scripts draw", gap+2, top-7, TRAIL_MUTED);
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
    if(!stageOpen()) return null; const r=move.raw&&move.raw[trailBoxKey("CAMERA_BOX")], c=r&&(r[f]||r.find(Boolean));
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
    ctx.fillStyle=TRAIL_PAPER; ctx.fillRect(0,0,W,H); if(TRAIL.view){ fileStage(ctx, W, H); return; } edTitle(now); if(!d||!now||!now.move){ $("trail-time-label").textContent=""; return; }
    if(TRAIL.liveOn){ if(GAMEVIEW.mac) ctx.clearRect(0,0,W,H); return; }        // (the game's own picture is the stage while it plays the move: nothing of the page's is drawn over it)
    const move=now.move, sim=now.entry&&TRAIL.run?TRAIL.sims[TRAIL.entry]:null;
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
    const held=!!(TRAIL.camLock&&cam&&cam.box), fit1=cam&&cam.box?Math.min(CW/cam.vw, CH/cam.vh):1;
    if(cam&&cam.box) cam.s=Math.max(cam.s0, Math.min(cam.s1, fit1/Z));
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
    if(TRAIL.grid) trailGridKept(ctx, { x0:-ox/Z, y0:-oy/Z, x1:(W-ox)/Z, y1:(H-oy)/Z }, Z, 0, 0, W, H);      // (the grid runs the whole stage, under the floating panels too)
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
    if(ran){
      const per=Z*dpr/(sim.scale||1), B=[per, ox*dpr-ran.x*per, oy*dpr-ran.y*per];
      trailPaint(ctx, ran.layers.back, B, 1, 0); if(!after) trailOnion(ctx, move, f, Z, ox, oy, dpr); trailPose(ctx, move, f, Z, ox, oy, dpr, after?0.4:1);
      trailPaint(ctx, ran.layers.front, B, 1, 0); trailPaint(ctx, ran.layers.screen, B, 1, 0); ctx.setTransform(dpr,0,0,dpr,0,0); ctx.globalAlpha=1;
    } else { trailOnion(ctx, move, f, Z, ox, oy, dpr); trailPose(ctx, move, f, Z, ox, oy, dpr, 1); }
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
  // the project's own trail scripts, run here. their text is turned into JavaScript as written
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
  // where the scripts run: a frame of its own, so text made from a value reads as it does in the
  // game ("{a : 1, b : 2}"), which the scripts rely on, without changing this page
  function trailRealm(){
    if(TRAIL.realm) return TRAIL.realm;
    const f=document.createElement("iframe"); f.style.display="none"; document.body.appendChild(f); const R=f.contentWindow;
    const show=v=>{
      if(v===null||v===undefined) return "null"; if(typeof v==="function") return "#fun";
      if(Array.isArray(v)||R.Array.isArray(v)) return "["+Array.prototype.map.call(v, show).join(",")+"]";
      if(typeof v==="object") return "{"+Object.keys(v).map(k=>k+" : "+show(v[k])).join(", ")+"}";
      return String(v);
    };
    const add=(name, fn)=>Object.defineProperty(R.Array.prototype, name, { value:fn, enumerable:false, writable:true });
    R.Object.prototype.toString=function(){ return show(this); }; R.Array.prototype.toString=function(){ return show(this); };
    add("remove", function(x){ const i=this.indexOf(x); if(i<0) return false; this.splice(i,1); return true; });
    add("copy", function(){ return this.slice(); }); add("contains", function(x){ return this.indexOf(x)>=0; });
    add("insert", function(i,x){ this.splice(i,0,x); });
    return TRAIL.realm=R;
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
    const R=trailRealm(), run=d.run||{}, stats=run.stats||{};
    const names=()=>new Proxy({}, { get:(_,k)=>typeof k==="string"?k:undefined });
    const W={ logs:[], front:new TrailNode(), back:new TrailNode(), screen:new TrailNode(), tickEnd:[], camMoved:[], objects:[], vfx:[], seed:20261203, scale:stats.baseScaleX||1, x:0, y:0 };
    const rand=()=>{ W.seed=(W.seed*1103515245+12345)&0x7fffffff; return W.seed/0x7fffffff; };
    const owner=W.owner={ exports:{}, anim:"", frame:1, move:null,
      getAnimation:()=>owner.anim, getCurrentFrame:()=>owner.frame, getTotalFrames:()=>owner.move?owner.move.total:1, getHitstop:()=>0,
      isFacingRight:()=>true, getX:()=>W.x, getY:()=>W.y, hasAnimation:n=>!!d.moves[n],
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
        return { getViewRootContainer:()=>root, getSprite:()=>s }; } };
    const stage={ getForegroundEffectsContainer:()=>W.front, getCharactersBackContainer:()=>W.back };
    const given={ match, stage, Sprite:{ create:sprite }, Container:{ create:()=>new TrailNode() }, Random:{ getFloat:(a,b)=>a+(b-a)*rand(), getInt:(a,b)=>Math.floor(a+(b-a+1)*rand()) },
      Engine:{ log:m=>W.logs.push(String(m)) }, CollisionBoxType:names(), MatchEvent:names(), CameraEvent:names(), VfxLayer:names(),
      VfxStats:function(o){ Object.assign(this,o); }, HsbcColorFilter:function(){}, SolidColorShader:function(){ this.color=0xFFFFFF; },
      Math:Object.assign(Object.create(Math), { calculateSpeed:(x,y)=>Math.sqrt(x*x+y*y) }), trace:()=>{} };
    const keys=Object.keys(given);
    W.script=(text, more)=>new R.Function(keys.concat(more||[]).join(","), text);
    W.make=(content,who)=>{
      const id=content&&content.id, edited=TRAIL.edits["obj:"+id], code=edited!==undefined?edited:(run.objects||{})[id]; if(code==null) throw new Error("the manifest has no scripted object \""+id+"\"");
      TRAIL.js=TRAIL.js||{}; const js=TRAIL.js[id]||(TRAIL.js[id]=trailToJs(code));
      const self={ exports:{}, getOwner:()=>who, getResource:()=>({ getContent:name=>({ id:name }) }) };
      const api=W.script(js+"\nreturn { initialize: typeof initialize===\"function\"?initialize:null, update: typeof update===\"function\"?update:null };", ["self"])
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
    if(node.filters.length&&node.kids.length){ const group=[]; node.kids.forEach(k=>trailFlatten(d,k,N,1,group)); if(group.length) out.push({ group, a }); return; }
    if(node.entity!==undefined){
      const anim=((d.run.sprites||{})[node.entity]||{})[node.currentAnimation];
      if(anim&&anim.total){
        const f=Math.max(0, Math.min(anim.total-1, Math.round(node.currentFrame)-1)), tint=node.shaders.length?node.shaders[0].color:null;
        (anim.frames[f]||[]).forEach(i=>{ const s=anim.syms[i], q=s.rot*Math.PI/180;
          out.push({ img:s.img, color:tint, a:a*(s.alpha==null?1:s.alpha), m:mul(N, [s.sx*Math.cos(q), s.sx*Math.sin(q), -s.sy*Math.sin(q), s.sy*Math.cos(q), s.x, s.y]) }); });
      }
    }
    node.kids.forEach(k=>trailFlatten(d,k,N,a,out));
  }
  // plays one listed move through the project's scripts: every frame's drawing steps, what the
  // scripts logged, and why it stopped if it did
  function trailSim(d, index){
    const entry=d.entries[index], move=d.moves[entry.move], res={ frames:[], logs:[], error:null };
    if(!d.run||!d.run.start){ res.error="the scripts were not read, so nothing is run"; return res; }
    let W=null;
    try {
      W=trailWorld(d);
      const written=i=>TRAIL.edits["entry:"+i]!==undefined?TRAIL.edits["entry:"+i]:d.entries[i].text;
      W.owner.exports.trails=W.value("["+d.entries.map((e,i)=>written(i)).join(", ")+"]");
      const asked=W.owner.exports.trails[index];
      if(!asked||asked.move!==entry.move) throw new Error("the edited entry names another move: save it, so that move's poses and boxes are read");
      if((d.defaults||[]).length) W.owner.exports.trailDefaults=W.value("{"+d.defaults.map(x=>x.key+": "+x.value).join(", ")+"}");
      W.make({ id:d.run.start }, W.owner);
      for(let i=0;i<600;i++) W.tick();            // (the match runs a while before the move, as in play)
      const snap=(f, after)=>{ const L={ back:[], front:[], screen:[] };
        trailFlatten(d, W.back, [1,0,0,1,0,0], 1, L.back); trailFlatten(d, W.front, [1,0,0,1,0,0], 1, L.front); trailFlatten(d, W.screen, [1,0,0,1,W.x-320,W.y-180], 1, L.screen);   // (the screen layer, with the camera on the fighter)
        res.frames.push({ f, after, x:W.x, y:W.y, layers:L, any:L.back.length+L.front.length+L.screen.length>0 }); };
      W.owner.move=move; W.owner.anim=entry.move;
      for(let f=1;f<=move.total;f++){ W.owner.frame=f; W.x+=TRAIL.vx; W.y+=TRAIL.vy; W.tick(); snap(f-1, 0); }
      W.owner.anim=""; W.owner.frame=1; W.owner.move=null;       // the move is over: what is left fades
      for(let k=1;k<=40;k++){ W.x+=TRAIL.vx; W.y+=TRAIL.vy; W.tick(); snap(move.total-1, k); if(!res.frames[res.frames.length-1].any) break; }
    } catch(e){ res.error=String(e&&e.message||e); }
    if(W) res.logs=W.logs.filter((l,i,a)=>a.indexOf(l)===i); res.scale=W?W.scale:1;
    return res;
  }
  // a picture filled with one colour, keeping its shape (what the scripts' colour shader does)
  function trailTinted(im, guid, color){
    if(color==null||!im.naturalWidth) return im;
    const cache=TRAIL.tints||(TRAIL.tints=new Map()), key=guid+"#"+color; let c=cache.get(key);
    if(!c){ if(cache.size>3000) cache.clear(); c=document.createElement("canvas"); c.width=im.naturalWidth; c.height=im.naturalHeight; const x=c.getContext("2d");
      x.drawImage(im,0,0); x.globalCompositeOperation="source-in"; x.fillStyle="#"+("000000"+(color&0xFFFFFF).toString(16)).slice(-6); x.fillRect(0,0,c.width,c.height); cache.set(key,c); }
    return c;
  }
  function trailPaint(ctx, steps, B, alpha, depth){
    steps.forEach(s=>{
      if(s.group){
        const pool=TRAIL.scratch||(TRAIL.scratch=[]), off=pool[depth]||(pool[depth]=document.createElement("canvas"));
        if(off.width!==ctx.canvas.width||off.height!==ctx.canvas.height){ off.width=ctx.canvas.width; off.height=ctx.canvas.height; }
        const o=off.getContext("2d"); o.setTransform(1,0,0,1,0,0); o.globalAlpha=1; o.clearRect(0,0,off.width,off.height); o.imageSmoothingEnabled=false;
        trailPaint(o, s.group, B, 1, depth+1); ctx.setTransform(1,0,0,1,0,0); ctx.globalAlpha=alpha*s.a; ctx.drawImage(off,0,0); return;
      }
      const im=TRAIL.imgs[s.img]; if(!im||!im.naturalWidth) return; const m=s.m;
      ctx.setTransform(B[0]*m[0], B[0]*m[1], B[0]*m[2], B[0]*m[3], B[0]*m[4]+B[1], B[0]*m[5]+B[2]); ctx.globalAlpha=alpha*s.a; ctx.drawImage(trailTinted(im, s.img, s.color), 0, 0);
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
    if(p && p.error){ stageParamsPanel("engine "+(p.engine||"")+": "+p.error+"\n(set the path in Setup)"); return; }
    stageParamsPanel(stageParamsText(p));
  };
  function clamp01h(v){ return Math.max(0, Math.min(0.5, v)); }
  // Per-layer pan rate, computed LIVE from the active engine's view size (no ported constants).
  function layerRate(l){
    if(!l.parallax) return {x:1,y:1};
    const p=STAGE.params;
    if(!p || !p.view_w) return {x:(l.rate==null?0.5:l.rate), y:(l.rate==null?0.5:l.rate)};
    // SSF2's [engine] auto-derives this from the layer size vs the engine view; Fraymakers has no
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
    stageSetEngine(STAGE.engine); // pull the active engine's parallax params from its executable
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
  // modal opens over it so the user can confirm the autodetected paths.
  window.bootRoute = function(cfg){
    CFG = cfg || {};
    showScreen("home");
    const ready = CFG.configured && CFG.setupComplete;
    if(ready) closeSetupModal(); else openSetupModal();
  };
  $("gear").onclick = ()=>openSetupModal();

  // ── path hints per OS ──────────────────────────────────
  // the markup's placeholders are macOS paths; Windows and Linux get their own install
  // locations and separators (the same ones platform.rs looks in)
  const HOST_OS = /Windows/i.test(navigator.userAgent) ? "windows"
                : /Mac OS X|Macintosh/i.test(navigator.userAgent) ? "macos" : "linux";
  const PATH_HINTS = {
    windows: {
      "s-fraymakers": "C:\\Program Files (x86)\\Steam\\steamapps\\common\\Fraymakers",
      "s-ssf2": "C:\\Program Files (x86)\\Super Smash Flash 2 Beta (or SSF2.exe)",
      "s-output": ".\\characters", "c-output": ".\\characters",
      "c-input": "…\\mario.ssf", "c-misc": "auto-detect (…\\misc.ssf)",
      "c-game": "the SSF2 path in Setup (C:\\Program Files (x86)\\Super Smash Flash 2 Beta)",
    },
    linux: {
      "s-fraymakers": "~/.local/share/Steam/steamapps/common/Fraymakers",
      "s-ssf2": "~/SSF2 (the folder holding SSF2.swf, or the SSF2 executable)",
      "c-game": "the SSF2 path in Setup (~/SSF2)",
    },
    macos: {
      "s-fraymakers": "~/Library/Application Support/Steam/steamapps/common/Fraymakers",
      "c-game": "the SSF2 path in Setup (/Applications/SSF2.app)",
    },
  };
  for(const [id, hint] of Object.entries(PATH_HINTS[HOST_OS])){ const el=$(id); if(el) el.placeholder=hint; }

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
    box.title = box.checked ? "Runs on next launch" : "Off";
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
    (s.native||[]).forEach(function(part){
      var other=injectionOfPart(part, s.id);
      needs.push(other ? injectionFlag("includes " + other.name) : injectionFlag(part + " (part of Peptide)", "mono"));
    });
    if(needs.length===0) needs.push(injectionFlag("nothing else"));
    detailRow(list, "Depends on", needs);

    var flags=[];
    flags.push(s.online_safe===true ? injectionFlag("\u2713 safe online", "good")
      : s.online_safe==="fallback" ? injectionFlag("\u2713 safe online, works when every player has it", "good")
      : injectionFlag("not safe online: matchmaking is off while it is on", "bad"));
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
    card.title = isOpen ? "" : "Click for everything about it";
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
      warn.textContent="Not safe online: while it is on, online matchmaking is switched off.";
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
      text.textContent = listed.name + " is already installed. Tick it below to use it.";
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

  var injectionsOverlay=$("injections-overlay");
  function openInjectionsModal(){ drawInjections(); injectionsOverlay.classList.add("show"); refreshInjections(); }
  function closeInjectionsModal(){ injectionsOverlay.classList.remove("show"); }
  injectionsOverlay.addEventListener("click",function(e){ if(e.target===injectionsOverlay) closeInjectionsModal(); });
  showInjectionsSummary();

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
  // text as a script of a frame's page
  function inFrame(code){ return "<script>" + code.replace(/<\/script/gi, "<\\/script") + "<\/script>"; }
  // a `hits` watch's reply read back into rows, and the dial a row draws its angle on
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
  function hitDial(deg){
    const r=deg*Math.PI/180, x=13+9*Math.cos(r), y=13-9*Math.sin(r);
    return "<svg class='dial' viewBox='0 0 26 26' aria-hidden='true'><circle cx='13' cy='13' r='11'/><path d='M13 13L"+x.toFixed(1)+" "+y.toFixed(1)+"'/><circle class='tip' cx='"+x.toFixed(1)+"' cy='"+y.toFixed(1)+"' r='2'/></svg>";
  }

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
  let setupStep = 0, setupFirst = true;
  const setupOverlay = $("setup-overlay");

  function openSetupModal(){
    setupFirst = !CFG.configured;
    setupStep = 0;
    $("s-fraymakers").value = CFG.fraymakersRoot || "";
    $("s-ssf2").value       = CFG.ssf2App || "";         // optional second engine
    $("s-output").value     = CFG.outputDir || "";
    $("setup-modal").classList.toggle("settings", !setupFirst);      // (a reopen is Settings: every section at once, not the walk-through)
    $("set-title").hidden = setupFirst;
    buildDots();
    renderStep();
    setupOverlay.classList.add("show");
    ghAsk("status");
  }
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
    $("wiz-next").textContent = last ? (setupFirst ? "Get started" : "Save") : "Next";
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
    appAsk("Reset settings?", "Folders and appearance reset, and setup starts over.",
      [{ label:"Cancel", quiet:true }, { label:"Reset", primary:true, act:()=>{ prefSet("peptide.look", "{}"); lookApply(); ipcSend("@@setup:reset"); } }]);   // (Rust clears the config and opens setup again)
  }
  function badge(id, ok, txt){
    const b=$(id); if(!b) return;
    b.className="badge "+(ok?"ok":"no"); b.textContent = ok ? (txt||"✓ found") : "not found";
  }
  // Local heuristic validation; the authoritative check is Rust's setup_complete.
  // "detected" when autodetect filled the field; "✓ set" once the user edits.
  function revalidateSetup(){
    const fr = $("s-fraymakers").value.trim();
    const sf = $("s-ssf2").value.trim();
    badge("b-fray", !!fr, CFG.fraymakersDetected ? "✓ detected" : "✓ set");
    badge("b-ssf2", !!sf, CFG.ssf2Detected ? "✓ detected" : "✓ set");
  }
  ["s-fraymakers","s-ssf2"].forEach(id=>{
    const el=$(id); if(el) el.addEventListener("input", revalidateSetup);
  });
  function saveSetup(){
    const payload = JSON.stringify({
      fraymakersRoot: $("s-fraymakers").value.trim(),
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
  function cancelConvertPermission(){ $("convperm-overlay").classList.remove("show"); }
  function confirmConvertPermission(){
    $("convperm-overlay").classList.remove("show");
    doConvert();
  }
  // the file to convert: chosen, or dropped on the screen
  function convDropShow(){ const v=$("c-input").value.trim(), parts=v.split(/[\\/]/), name=parts.pop(); $("c-drop").classList.toggle("set", !!v);
    $("c-drop-name").textContent=v?name:"Choose or drop an SSF2 file"; $("c-drop-sub").textContent=v?(parts.length>3?"…/"+parts.slice(-3).join("/"):parts.join("/")):""; $("c-drop").title=v||"SSF2 File"; }
  document.addEventListener("input", e=>{ if(e.target&&e.target.id==="c-input") convDropShow(); });
  function convNative(n){ document.querySelectorAll("#c-native .pick-card").forEach(b=>b.classList.toggle("active", b.dataset.native===n)); }
  function doConvert(){
    const input = $("c-input").value.trim();
    if(!input){ showResult("c-result", "Pick an SSF2 file first.", "warn"); return; }
    $("c-run").disabled = true;
    $("c-bar").classList.add("show");
    $("c-result").innerHTML = ""; { const ch=$("conv-hero"); if(ch) ch.remove(); }
    const payload = JSON.stringify({
      input, output: $("c-output").value.trim(), name: $("c-name").value.trim(),
      id: $("c-id").value.trim(), displayName: $("c-display").value.trim(),
      miscSsf: $("c-misc").value.trim(),
      game: $("c-game").value.trim(),
      native: (document.querySelector("#c-native .pick-card.active")||{ dataset:{} }).dataset.native||"ssf2",
    });
    ipcSend("@@convert:start:"+payload);
  }
  window.onConvertProgress = function(msg){ showResult("c-result", msg||"Converting…"); };
  window.onConvertError = function(msg){
    $("c-run").disabled = false; $("c-bar").classList.remove("show");
    showResult("c-result", "Conversion failed: "+msg, "warn");
  };
  window.onConvertDone = function(res){
    $("c-run").disabled = false; $("c-bar").classList.remove("show");
    res = res || {};
    convHero(res);
    let html = "<span class='rok'>Converted "+(res.characters||[]).join(", ")+"</span>\n";
    html += "into "+escapeHtml(res.projectDir||"")+"\n";
    (res.files||[]).forEach(f=>{ html += "<span class='rfile'>"+escapeHtml(f)+"</span>\n"; });
    if((res.warnings||[]).length){
      html += "\n<span class='rwarn'>"+res.warnings.length+" warning(s):</span>\n";
      res.warnings.forEach(w=>{ html += "<span class='rwarn'>  • "+escapeHtml(w)+"</span>\n"; });
    }
    // Offer to add the Fraymakers publish folder (so publishing goes into the game).
    const c=(res.characters||[])[0];
    if(c){
      html += "\n";
      $("c-result").innerHTML = html;
      const btn=document.createElement("button"); btn.className="btn-sm"; btn.style.marginTop="6px";
      btn.textContent="Add Fraymakers publish folder";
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
    box.innerHTML="<canvas></canvas><div class='who'><span class='nm'></span><button class='btn-primary'>Open in the editor</button></div>";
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
  function jobSay(msg){ if($("screen-trail").classList.contains("active")) trailStatus(msg||"working…"); }
  function jobDone(ok, msg){ trailStatus(""); if(ok&&String(msg||"").split("\n").length<=2&&String(msg||"").length<=160){ toast(msg||"Done", "ok"); return; } appAsk(ok?"Done":"Failed", String(msg||""), [{ label:"Copy", quiet:true, act:()=>ctxCopy(msg||"") }, { label:"Close", primary:true }]); }
  function runPack(project){ if(!project) return; jobSay("publishing…"); ipcSend("@@pack:"+JSON.stringify({ project:project })); }
  // the built-in packer's progress and result
  window.onPackProgress = function(msg){ jobSay(msg||"publishing…"); };
  window.onPackResult = function(ok, msg){ jobDone(ok, msg); };

  function showResult(id, text, kind){
    const el=$(id); if(!el) return;
    el.innerHTML = "<span class='"+(kind==="warn"?"rwarn":(kind==="ok"?"rok":""))+"'>"+escapeHtml(text).replace(/\n/g, "<br>")+"</span>";
  }
  function escapeHtml(s){ return (s||"").replace(/[&<>]/g, c=>({"&":"&amp;","<":"&lt;",">":"&gt;"}[c])); }

  function ipcSend(m){
    if(window.__PANE__&&String(m).indexOf("@@peer:")!==0){ if(!window.__peerQuiet) ipcSend("@@peer:"+JSON.stringify({ to:"main", msg:{ ipc:String(m) } })); return; }
    if(window.ipc && window.ipc.postMessage) window.ipc.postMessage(m);
  }

  // the page is ready: was Peptide started by a link from the marketplace?
  ipcSend("@@injections:link");

  // Default screen before Rust calls bootRoute (e.g. the static :8777 preview,
  // where window.ipc is absent). Real runs get routed by bootRoute immediately.
  if(!CFG.setupComplete && !document.querySelector(".screen.active")){ showScreen("home"); }
  peerRelay();
