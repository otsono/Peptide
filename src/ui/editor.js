  // (the speeds Play steps through: the project's own rate first, then slower)
  function trailRate(){ const b=TRAIL.fps, all=[b, b/2, b/5, b/15]; TRAIL.rate=all[(all.indexOf(TRAIL.rate)+1)%all.length]; $("trail-rate").textContent=TRAIL.rate+" fps"; }
  // ── the timeline: one frame at a time on the large picture, by the slider, the step buttons or Play
  function trailSeek(n){ if(TRAIL.over&&!TRAIL.view){ overSeek((TRAIL.seqOff||0)+n); return; } TRAIL.frame=Math.max(1, Math.min(TRAIL.most||1, n)); const v=TRAIL.view; if(v&&v.audio&&!fileSeeking) v.audio.currentTime=(TRAIL.frame-1)/FILE_FPS; if(v){ trailHead(); fileTrayTime(); } trailStage(); edFrameFollow(); peerSoon(); }
  function trailPlay(){
    if(TRAIL.view){ filePlay(); return; }
    TRAIL.playing=!TRAIL.playing; $("trail-play").innerHTML=TRAIL_ICONS[TRAIL.playing?"pause":"play"]; $("trail-play").title=TRAIL.playing?"Pause":"Play";
    // (several keyframes picked are shown let go while it plays, and picked again when it stops)
    TRAIL.peerPlaying=false; if(Object.keys(ED.keys||{}).length>1){ trailVars(); trailLanes(); } if(!TRAIL.playing) trailStage(); peerSoon();
    if(TRAIL.playing){ TRAIL.clock=0; sndReady(); requestAnimationFrame(trailTick); }
  }
  // SOUNDS. a frame script that plays a sound outright (an `AudioClip.play` of content named in quotes, not inside a
  // condition) is heard when the playhead reaches its keyframe while the animation plays. the files are read when play starts
  function sndOf(code, l){ const S=sndLang(l); let c=String(code||""); if(c.indexOf(S.word)<0) return []; c=c.replace(/\/\/[^\n]*/g, ""); if(!TRAIL.sndAll) while(/\{[^{}]*\}/.test(c)) c=c.replace(/\{[^{}]*\}/g, "");
    const out=[], re=new RegExp(S.re.source, "g"); let m; while((m=re.exec(c))) out.push(m[1]); return out; }
  function sndPath(id){ const f=((TRAIL.data||{}).files||[]).find(x=>x.kind==="sound"&&x.id===id); return f?f.path:null; }
  function sndReady(){              // ask for the sounds the open animation plays that are not here yet
    const now=trailNow(), d=TRAIL.data; if(!now||!now.move||TRAIL.mute) return; ED.snd=ED.snd||{};
    (now.move.layers||[]).forEach(l=>{ if(l.type!=="FRAME_SCRIPT") return; l.keyframes.forEach(k=>sndOf(k.code, l).forEach(id=>{ const p=sndPath(id); if(p&&!ED.snd[p]){ ED.snd[p]="asked"; ipcSend("@@trail:file:"+JSON.stringify({ project:d.path, path:p })); } })); });
  }
  function sndAt(frame){            // the sounds of the keyframes that start on this frame
    const now=trailNow(); if(!now||!now.move||TRAIL.mute||!ED.snd) return 0; let n=0;
    (now.move.layers||[]).forEach(l=>{ if(l.type!=="FRAME_SCRIPT"||l.hidden||sndMuted(l.id)) return; const k=l.keyframes.find(q=>q.start===frame-1); if(k) sndOf(k.code, l).forEach(id=>{ const a=ED.snd[sndPath(id)]; if(a&&a!=="asked"){ n++; try{ const one=a.cloneNode(); const p=one.play(); if(p&&p.catch) p.catch(()=>{}); }catch(x){} } }); });
    return n;
  }
  function trailToggleLoop(){ TRAIL.loop=!TRAIL.loop; trailSwitch("trail-loop", TRAIL.loop); }
  function trailTick(t){
    if(!TRAIL.playing) return;
    const step=1000/TRAIL.rate; if(!TRAIL.clock||t-TRAIL.clock>step*4) TRAIL.clock=t-step;      // (a frame is due a fixed step after the last: one a hair early is not skipped)
    if(t-TRAIL.clock>=step-1){
      TRAIL.clock+=step;
      // (the entity's timeline: on through every animation, and back to the first after the last)
      const o=TRAIL.over&&overOf(TRAIL.over.stem);
      if(o){ if(TRAIL.over.at<o.total) overSeek(TRAIL.over.at+1, o); else if(TRAIL.loop) overSeek(1, o); else { trailPlay(); return; } }
      else if(TRAIL.frame>=TRAIL.most){
        // (animations played together: on to the next, and after the last back to the first)
        const nx=seqNext();
        if(nx) seqOpen(nx, 1);
        else if(!TRAIL.loop){ trailPlay(); return; }
        else if(nx===false) seqOpen(seqList()[0], 1);
        else trailSeek(1);
      } else trailSeek(TRAIL.frame+1);
      sndAt(TRAIL.frame);
    }
    requestAnimationFrame(trailTick);
  }
  // ── THE EDITOR: an animation as its project file has it. the timeline's lanes are its real layers, in the
  // file's order, each keyframe a block (hollow when it shows nothing); the stage draws every layer; whatever is
  // selected shows its properties, and a change is to a field the file already holds (a layer's name, hidden,
  // locked; a keyframe's length; a symbol's place, size, turn). a trail is not a layer in the file: where an
  // animation has one, it is shown as a folder over the custom boxes it reads.
  const ED = { sel:null, ops:{}, open:{}, drag:null, shapes:{}, orig:{} };
  // ── AN ANIMATION'S SHAPE: its layers, their keyframes, and the box or point each keyframe shows. putting one in or taking
  // one out changes the animation's layers as the page holds them, at once; the animation is marked, and Save writes its
  // whole shape into the entity (what is new put in, what is gone taken out)
  function edUid(){ return window.crypto&&crypto.randomUUID?crypto.randomUUID():"xxxxxxxx-xxxx-4xxx-yxxx-xxxxxxxxxxxx".replace(/[xy]/g, c=>{ const r=Math.random()*16|0; return (c==="x"?r:(r&3|8)).toString(16); }); }
  function edPristine(name){        // the animation's layers as the file has them (what field edits changed, put back)
    const copy=JSON.parse(JSON.stringify(TRAIL.data.moves[name].layers));
    Object.keys(ED.ops).forEach(k=>{ const o=ED.ops[k]; if(o.move!==name) return; copy.forEach(l=>{ if(o.list==="layers"&&l.id===o.id) l[o.field]=o.was;
      l.keyframes.forEach(q=>{ if(o.list==="keyframes"&&q.id===o.id) q[o.field]=o.was; if(o.list==="symbols"&&q.symbol&&q.symbol.$id===o.id) q.symbol[o.field]=o.was; }); }); });
    return JSON.stringify(copy);
  }
  function edTouch(now){ const key=now.move.entity+"|"+now.name; if(!ED.orig[key]) ED.orig[key]=edPristine(now.name); ED.shapes[key]=now.name; }
  function edShapesNow(){ const out={}; Object.keys(ED.shapes).forEach(k=>{ const m=TRAIL.data&&TRAIL.data.moves[ED.shapes[k]]; if(m) out[k]={ move:ED.shapes[k], layers:JSON.stringify(m.layers) }; }); return out; }
  function edShapesTake(shapes){    // the shapes as they are to be (from a step back, or another window): the rest go back to the files'
    const d=TRAIL.data; if(!d) return; const keys={}; Object.keys(ED.shapes).forEach(k=>{ keys[k]=ED.shapes[k]; }); Object.keys(shapes||{}).forEach(k=>{ keys[k]=shapes[k].move; });
    Object.keys(keys).forEach(k=>{ const move=d.moves[keys[k]]; if(!move) return; if(!ED.orig[k]) ED.orig[k]=edPristine(keys[k]);
      if(shapes&&shapes[k]){ move.layers=JSON.parse(shapes[k].layers); ED.shapes[k]=keys[k]; }
      else { move.layers=JSON.parse(ED.orig[k]); delete ED.shapes[k]; Object.keys(ED.ops).forEach(q=>{ const o=ED.ops[q]; if(o.move===keys[k]) edFind(move, o.list, o.id).forEach(x=>{ x[o.field]=o.value; }); }); }
      edRebuild(move); });
  }
  function edShaped(now){ edRebuild(now.move); TRAIL.sims={}; trailDraw(); peerSoon(); }
  function edLayerOf(now, id){ return (now.move.layers||[]).find(l=>l.id===id); }
  function edLayerAdd(type, kind){ if(TRAIL.over) return;
    const now=trailNow(); if(!now||!now.move) return; edTouch(now); const same=now.move.layers.filter(l=>l.type===type&&(l.kind||null)===(kind||null)), flat=t=>String(t).toLowerCase().replace(/_/g, "");
    // (a box or a point has the first number free among those of its kind, in its name and as its index: the count is off once one is deleted)
    const numbered=type==="COLLISION_BOX"||type==="POINT", called=i=>kind==="CAMERA_ANCHOR_BOX"?"Camera Anchor Box "+i:flat(kind||(type==="POINT"?"point":"box"))+i; let n=same.length;
    if(numbered){ n=0; while(same.some(l=>l.index===n||l.name===called(n))) n++; }
    const name=numbered?called(n):type==="IMAGE"?"Image "+n:type==="LABEL"?"Labels":type==="FRAME_SCRIPT"?"Scripts":type==="LINE_SEGMENT"?"Line "+n:"Body", plain=type==="LABEL"||type==="FRAME_SCRIPT";
    const l={ id:edUid(), name:name, type:type, kind:kind||null, index:numbered?n:undefined, hidden:false, locked:false, language:type==="FRAME_SCRIPT"?edScriptLang():undefined, keyframes:[{ id:edUid(), start:0, length:Math.max(1, now.move.total||1), symbol:null, name:type==="LABEL"?"":null, code:type==="FRAME_SCRIPT"?"":null, tweened:plain?null:false }] };
    now.move.layers.push(l); ED.sel={ kind:"layer", id:l.id }; edShaped(now);
  }
  // a layer deleted from its menu or with Delete: asked first, as the layer goes with every keyframe on it
  function edLayerDeleteAsk(id){ const now=trailNow(), l=now&&now.move&&edLayerOf(now, id); if(!l) return;
    appAsk("Delete "+(l.name||"Layer")+"?", "The layer and its keyframes are removed.", [{ label:"Cancel", quiet:true }, { label:"Delete", primary:true, act:()=>{ edLayerRemove(id); trailVars(); trailLanes(); histMark(); } }]); }
  function edLayerRemove(id){ const now=trailNow(); if(!now||!now.move||!edLayerOf(now, id)) return; edTouch(now); now.move.layers=now.move.layers.filter(l=>l.id!==id); if(ED.sel&&ED.sel.id===id) ED.sel=null; edShaped(now); }
  function edLayerDuplicate(id){
    const now=trailNow(), src=now&&now.move&&edLayerOf(now, id); if(!src) return; const hits=src.kind==="HIT_BOX"&&src.index!=null, name=String(now.name).split("::").pop(), from=hits?edHitFind(now.move, name, src):null;
    // (its stats script not read yet: the copy is made once it is)
    if(hits&&!from){ const e=(TRAIL.data.entities||[]).find(x=>x.file===now.move.entity), path=e&&(TRAIL.data.hitboxStats||{})[e.id]; if(path&&TRAIL.docs[path]===undefined&&ED.statAsked[path]===true){ ED.dupWait={ path:path, name:now.name, id:id }; return; } }
    edTouch(now); const copy=JSON.parse(JSON.stringify(src)); copy.id=edUid(); copy.name=(src.name||src.type)+" copy";
    (copy.keyframes||[]).forEach(k=>{ k.id=edUid(); if(k.symbol) k.symbol.$id=edUid(); });
    // (a box or point has a number among those of its kind, and a hit box's stats go by it: the copy gets one of its own, with the same stats)
    if(src.index!=null){ copy.index=0; while(now.move.layers.some(l=>l.type===src.type&&l.kind===src.kind&&l.index===copy.index)) copy.index++; }
    const i=now.move.layers.indexOf(src); now.move.layers.splice(i+1, 0, copy);
    // (stats left under that number by a layer since deleted are not the copy's)
    if(from){ let at=edHitFind(now.move, name, copy); const sets={}; if(at.hit){ TRAIL.edits["file:"+at.path]=fxRemoveText(at.text, [name, at.key]); at=edHitFind(now.move, name, copy); }
      if(from.hit) from.hit.obj.fields.forEach(q=>{ sets[q.key]=from.text.slice(q.vs, q.ve).trim(); }); if(Object.keys(sets).length) edHitWrite(at, sets); }
    ED.sel={ kind:"layer", id:copy.id }; edShaped(now); trailVars(); trailLanes(); histMark();
  }
  // PLACED ON THE STAGE, one keyframe or several. with more than one keyframe picked, the stage shows what each of them
  // holds, over the frame it is on, and moves, aligns, centers and flips them as one. picks are not shown while it plays
  function edPlaced(l){ return /^(IMAGE|COLLISION_BOX|POINT|LINE_SEGMENT|COLLISION_BODY)$/.test(l.type); }
  function edPicks(){ const K=ED.keys||{}; return (TRAIL.playing||TRAIL.peerPlaying)&&Object.keys(K).length>1?{}:K; }
  function edHold(){ if(TRAIL.playing&&Object.keys(ED.keys||{}).length>1) trailPlay(); }      // (a command for the picked keyframes stops it first, so what it changes is seen)
  function edGroup(now){ if(TRAIL.playing||TRAIL.peerPlaying||TRAIL.over||TRAIL.view||!now||!now.move) return []; const one=edTrailOn()!==null; if(!one&&Object.keys(ED.keys||{}).length<2) return [];      // (a trail's boxes are a group even when there is one)
    const g=edKeysOr(now).filter(x=>x.key.symbol&&!x.layer.hidden&&edPlaced(x.layer)); return g.length>(one?0:1)?g:[]; }
  function edTrailOn(){ const s=ED.sel; return s&&s.kind==="trail"&&s.boxes?s.entry:null; }      // the trail picked for its boxes (one only selected, as opening its animation does, is shown and not acted on)
  function edGroupFree(now){ return edGroup(now).filter(x=>!x.layer.locked&&x.layer.type!=="COLLISION_BODY"); }      // the ones of it a drag moves
  function edTargets(now){          // what a command on the stage is for: the group, else what the selected layer shows here
    if(!now||!now.move||TRAIL.over||TRAIL.view) return []; let p=edGroup(now);
    if(!p.length&&Object.keys(ED.keys||{}).length>1) p=edKeysOr(now).filter(x=>x.key.symbol&&!x.layer.hidden&&edPlaced(x.layer));
    else if(!p.length){ const l=ED.sel&&ED.sel.kind==="layer"&&edLayerOf(now, ED.sel.id), k=l&&edKeyAt(l, Math.min(TRAIL.frame, now.move.total)-1); p=l?(k&&k.symbol&&edPlaced(l)?[{ layer:l, key:k }]:[]):edKeysOr(now).filter(x=>x.key.symbol&&edPlaced(x.layer)); }
    return p.filter(x=>!x.layer.locked);
  }
  function edPairs(pts){ const out=[]; for(let i=0;i+1<(pts||[]).length;i+=2) out.push([pts[i], pts[i+1]]); return out; }
  function edOutline(l, s){         // the corners of what a symbol draws
    if(l.type==="IMAGE") return edPicCorners(s)||[]; if(l.type==="COLLISION_BOX") return edCorners(s); if(l.type==="LINE_SEGMENT") return edPairs(s.points);
    if(l.type==="COLLISION_BODY"){ const b=edBodyPts(s); return [b.head, b.r, b.foot, b.l]; } return [[s.x||0, s.y||0]];
  }
  function edBounds(p){ const c=[].concat.apply([], p.map(x=>edOutline(x.layer, x.key.symbol))); if(!c.length) return null; const xs=c.map(q=>q[0]), ys=c.map(q=>q[1]);
    return { x0:Math.min.apply(null, xs), y0:Math.min.apply(null, ys), x1:Math.max.apply(null, xs), y1:Math.max.apply(null, ys) }; }
  function edChange(now, p, fn){ p.forEach(x=>{ const to=fn(x.layer, x.key.symbol, x); if(to) edPut(now, "symbols", x.key.symbol, to); }); edRebuild(now.move); }
  function edChanged(){ TRAIL.sims={}; trailDraw(); trailVars(); histMark(); }
  function edMoved(l, s, dx, dy){   // (a collision body stands on the origin: it has no place of its own to move)
    const r=v=>Math.round(v*100)/100; if(l.type==="COLLISION_BODY") return null;
    return l.type==="LINE_SEGMENT"?{ points:s.points.map((v, i)=>r(v+(i%2?dy:dx))) }:{ x:r((s.x||0)+dx), y:r((s.y||0)+dy) };
  }
  function edCenterOrigin(){
    edHold();
    const now=trailNow(), p=edTargets(now).filter(x=>x.layer.type!=="COLLISION_BODY"), b=edBounds(p); if(!b) return;
    edChange(now, p, (l, s)=>edMoved(l, s, -(b.x0+b.x1)/2, -(b.y0+b.y1)/2)); edChanged();
  }
  // the drawn part of a picture: the corners of the first and last solid pixel of each of its rows, where the stage draws them
  const ED_SOLID=new WeakMap();
  function edSolid(s){
    const im=TRAIL.imgs[s.imageAsset]; if(!im||!im.naturalWidth) return []; let rows=ED_SOLID.get(im);
    if(!rows){ rows=[]; const W=im.naturalWidth, H=im.naturalHeight, cv=document.createElement("canvas"); cv.width=W; cv.height=H; const c=cv.getContext("2d"); c.drawImage(im, 0, 0); const px=c.getImageData(0, 0, W, H).data;
      for(let y=0;y<H;y++){ let a=-1, b=-1; for(let x=0;x<W;x++) if(px[(y*W+x)*4+3]>40){ if(a<0) a=x; b=x; } if(a>=0) rows.push([a, y], [b+1, y], [a, y+1], [b+1, y+1]); } ED_SOLID.set(im, rows); }
    const sx=s.scaleX==null?1:s.scaleX, sy=s.scaleY==null?1:s.scaleY, r=(s.rotation||0)*Math.PI/180, c=Math.cos(r), n=Math.sin(r); return rows.map(q=>[(s.x||0)+q[0]*sx*c-q[1]*sy*n, (s.y||0)+q[0]*sx*n+q[1]*sy*c]);
  }
  // how far under the origin the entity's other pictures stand: many fighters' soles are drawn a pixel or two into the
  // floor. the depth most of them share, else none
  function edFloor(now, p){
    const mine=new Set(p.map(x=>x.layer)), lots={}, d=TRAIL.data; new Set(Object.values(d.moves).filter(m=>m&&m.entity===now.move.entity)).forEach(m=>(m.layers||[]).forEach(l=>{ if(l.type!=="IMAGE"||l.hidden||mine.has(l)||edMaskOf(l)==="mask") return;
      l.keyframes.forEach(k=>{ if(!k.symbol) return; let b=-1e9; edSolid(k.symbol).forEach(q=>{ if(q[1]>b) b=q[1]; }); if(b>-0.25&&b<=4){ const n=Math.round(b*2); (lots[n]=lots[n]||[]).push(b); } }); }));
    const most=Object.values(lots).sort((a, b)=>b.length-a.length)[0]; return most&&most.length>2?most.reduce((t, v)=>t+v, 0)/most.length:0;
  }
  // stood on the stage as fighters are: the lowest of the art on the floor, and the middle of its feet (what is drawn just
  // over that) under the origin. several go together by their first frame, which keeps the motion between them, or each by itself
  function edAlign(each){
    edHold();
    const now=trailNow(), all=edTargets(now).filter(x=>x.layer.type!=="COLLISION_BODY"); if(!all.length){ toast("Select a picture or keyframes first"); return; }
    const lots={}, floor=edFloor(now, all), art=x=>x.layer.type==="IMAGE"&&edMaskOf(x.layer)!=="mask", drawn=all.filter(art);
    // (each by itself: a box, a point or a mask goes with the picture it starts over)
    all.forEach(x=>{ const f=x.key.start, over=!art(x)&&drawn.find(q=>f>=q.key.start&&f<q.key.start+q.key.length), k=each?(over?over.key.start:f):0; (lots[k]=lots[k]||[]).push(x); });
    Object.values(lots).forEach(p=>{
      const pics=p.filter(art), from=pics.length?pics:p, first=Math.min.apply(null, from.map(x=>x.key.start)), at=from.filter(x=>x.key.start===first);
      let c=[].concat.apply([], at.map(x=>edSolid(x.key.symbol))); if(!c.length) c=[].concat.apply([], at.map(x=>edOutline(x.layer, x.key.symbol))); if(!c.length) return;
      let top=1e9, low=-1e9; c.forEach(q=>{ top=Math.min(top, q[1]); low=Math.max(low, q[1]); }); let x0=1e9, x1=-1e9; c.forEach(q=>{ if(q[1]<low-Math.max(2, (low-top)*0.08)) return; x0=Math.min(x0, q[0]); x1=Math.max(x1, q[0]); });
      edChange(now, p, (l, s)=>edMoved(l, s, -(x0+x1)/2, (pics.length?floor:0)-low));
    }); edChanged();
  }
  // a symbol mirrored across the upright line at m. it turns the other way, and a box keeps its width: it is drawn from its other side
  function edMirror(l, s, m, to){
    const r2=v=>Math.round(v*100)/100, rot=s.rotation||0, turn=typeof s.rotation==="number"?{ rotation:Math.round(to*1000)/1000 }:{}, x=2*m-(s.x||0);
    if(l.type==="IMAGE") return Object.assign(turn, { x:r2(x), scaleX:-(s.scaleX==null?1:s.scaleX) });
    if(l.type==="POINT") return Object.assign(turn, { x:r2(x) });
    if(l.type==="COLLISION_BOX"){ const w=s.scaleX||0, a=rot*Math.PI/180, one=l.keyframes.some(k=>k.tweened)&&l.keyframes.find(k=>k.symbol);      // (between keyframes a box goes by its pivot, whatever its width: one width turns all of them over)
      return Object.assign(turn, { x:r2(x-w*Math.cos(a)), y:r2((s.y||0)+w*Math.sin(a)), pivotX:r2((one?ED.flipWidth.get(l):w)-(s.pivotX||0)) }); }
    if(l.type==="COLLISION_BODY") return s.hipXOffset&&edCan("collisionBody")?{ hipXOffset:-s.hipXOffset }:null;
    const meta=JSON.parse(JSON.stringify(s.pluginMetadata||{})), f=meta["com.fraymakers.FraymakersMetadata"], t=f&&f.structureType;
    if(f){ const a=f.leftLedge; f.leftLedge=f.rightLedge; f.rightLedge=a; if(t==="LEFT_WALL") f.structureType="RIGHT_WALL"; if(t==="RIGHT_WALL") f.structureType="LEFT_WALL"; }
    return { points:[].concat.apply([], edPairs(s.points).reverse().map(q=>[r2(2*m-q[0]), q[1]])), pluginMetadata:meta };
  }
  // the turn each keyframe takes mirrored. between tweened keyframes a turn goes by the numbers, so there it keeps to the
  // one before it, turning as far the other way, or by the short way to one that is not mirrored
  function edTurns(p){
    const out=new Map(), mine=new Set(p.map(x=>x.key));
    new Set(p.map(x=>x.layer)).forEach(l=>{ const K=l.keyframes.filter(k=>k.symbol), r=k=>k.symbol.rotation||0, spun=l.keyframes.some(k=>k.tweened)&&K.some(r);
      K.forEach((k, i)=>{ if(!mine.has(k)) return; const a=K[i-1], b=K[i+1], by=a||(b&&!mine.has(b)?b:null);
        out.set(k, !spun?(360-r(k))%360:a&&mine.has(a)?out.get(a)-(r(k)-r(a)):by?360*Math.round((r(by)+r(k))/360)-r(k):360-r(k)); }); });
    return out;
  }
  function edMirrorAll(now, p, m){
    const turns=edTurns(p); ED.flipWidth=new Map(p.map(x=>{ const k=x.layer.keyframes.find(q=>q.symbol); return [x.layer, k&&k.symbol.scaleX||0]; }));
    const to=new Map(p.map(x=>[x, edMirror(x.layer, x.key.symbol, m, turns.get(x.key))])); edChange(now, p, (l, s, x)=>to.get(x)); }
  function edFlip(){                // turned round where it is
    edHold();
    const now=trailNow(), p=edTargets(now), b=edBounds(p.filter(x=>x.layer.type!=="COLLISION_BODY"))||(p.length?{ x0:0, x1:0 }:null); if(!b) return;
    edMirrorAll(now, p, (b.x0+b.x1)/2); edChanged();
  }
  // whole animations turned to face the other way, about the origin. ones not read yet are read first, and then all of them
  // turn in one step
  function edFlipAnims(stem, names){ (ED.flips=ED.flips||[]).push({ path:TRAIL.data.path, stem:stem, names:names }); edFlipMore(); }
  function edFlipMore(){
    const w=(ED.flips||[])[0], d=TRAIL.data; if(!w){ ED.flips=null; return; } if(!d||d.path!==w.path){ ED.flips=null; return; }
    const lack=w.names.find(n=>!d.moves[overKey(w.stem, n)]); if(lack){ if(!TRAIL.animAsked) animAsk(d, w.stem, lack); trailStatus("Reading "+lack+"…"); return; } ED.flips.shift();
    w.names.forEach(n=>{ const at={ name:overKey(w.stem, n), move:d.moves[overKey(w.stem, n)] }, p=[]; at.move.layers.forEach(l=>{ if(edPlaced(l)) l.keyframes.forEach(k=>{ if(k.symbol) p.push({ layer:l, key:k }); }); });
      if(!p.length) return; edMirrorAll(at, p, 0); });
    edChanged(); trailLanes(); peerSoon(); trailStatus("Flipped "+animCalled(w.names)); edFlipMore();
  }
  function edInside(c, x, y){ let on=false; for(let i=0,j=c.length-1;i<c.length;j=i++){ if((c[i][1]>y)!==(c[j][1]>y)&&x<(c[j][0]-c[i][0])*(y-c[i][1])/(c[j][1]-c[i][1])+c[i][0]) on=!on; } return on; }
  function edGroupHit(e){           // the one of the group under the pointer: the smallest there, a box over a picture
    const now=trailNow(), g=TRAIL.geo, p=edGroup(now); if(!g||!p.length) return null; const w=edLineWorld(e), reach=(e.pointerType==="touch"?20:7)/g.Z; let best=null, least=1e18;
    p.forEach(x=>{ if(x.layer.locked||x.layer.type==="COLLISION_BODY") return; const own=x.key.symbol, f=Math.min(TRAIL.frame, now.move.total)-1, here=f>=x.key.start&&f<x.key.start+x.key.length&&edSymAt(x.layer, f), s=here&&here!==own&&edInside(edOutline(x.layer, here), w[0], w[1])?here:own, c=edOutline(x.layer, s), line=x.layer.type==="LINE_SEGMENT", b=edBounds([x]); if(!b||!c.length) return;      // (part of the way through a tween, where it is drawn too)
      const on=line?edLineNear(s.points, w[0], w[1])<reach:x.layer.type==="POINT"?Math.hypot(c[0][0]-w[0], c[0][1]-w[1])<reach:edInside(c, w[0], w[1]), size=line||x.layer.type==="POINT"?0:(b.x1-b.x0)*(b.y1-b.y0)+(x.layer.type==="IMAGE"?1e9:0);
      if(on&&size<=least){ least=size; best=x; } });
    return best;
  }
  // the group dragged moves together, its sides and middle drawn to the origin's lines (Option drags freely). pressed and let
  // go, the one under the pointer is picked alone; pressed anywhere else, the group is let go. its corners size it
  function edGroupDown(e){
    const now=trailNow(), all=edGroup(now); if(!all.length) return false; if(edGroupSize(e)) return true; const hit=edGroupHit(e);
    if(!hit){ ED.keys={}; if(ED.sel&&ED.sel.kind==="trail") ED.sel=null; trailVars(); trailLanes(); trailStage(); return "gone"; }
    const p=edGroupFree(now), was=new Map(p.map(x=>[x, JSON.parse(JSON.stringify(x.key.symbol))])), b=edBounds(p), Z=TRAIL.geo.Z, reach=6/Z, cv=$("trail-stage"); let moved=false; cv.setPointerCapture(e.pointerId);
    const whole=edSnapOn()?Math.round:v=>v, snap=(v, at)=>{ let to=whole(v), d=reach, on=false; at.forEach(q=>{ if(Math.abs(v+q)<d){ d=Math.abs(v+q); to=-q; on=true; } }); return [to, on]; };
    cv.onpointermove=ev=>{ let dx=[(ev.clientX-e.clientX)/Z, false], dy=[(ev.clientY-e.clientY)/Z, false]; if(!moved&&Math.abs(dx[0])+Math.abs(dy[0])<0.5) return; moved=true;
      if(!ev.altKey){ dx=snap(dx[0], [b.x0, (b.x0+b.x1)/2, b.x1]); dy=snap(dy[0], [b.y0, (b.y0+b.y1)/2, b.y1]); }
      ED.snapGuide=dx[1]||dy[1]?{ x:dx[1], y:dy[1] }:null; edChange(now, p, (l, s, x)=>edMoved(l, was.get(x), dx[0], dy[0])); trailStage(); };
    cv.onpointerup=cv.onpointercancel=ev=>{ cv.onpointermove=cv.onpointerup=cv.onpointercancel=null; ED.snapGuide=null; if(moved){ edChanged(); return; }
      if(ev.type==="pointercancel"||TOUCH.fired||$("ctx")) return;      // (a pinch, or a press held for the menu)
      const k=hit.key, f=TRAIL.frame-1; ED.keys={}; ED.keys[k.id]=1; ED.part=null; ED.lays=null; ED.sel={ kind:"layer", id:hit.layer.id, sym:true }; if(f<k.start||f>=k.start+k.length) trailSeek(k.start+1); trailVars(); trailLanes(); trailStage(); };
    return true;
  }
  // the group sized: every part of it nearer to or further from (ax, ay), and as much smaller or larger itself
  function edSized(l, s, ax, ay, kx, ky){
    if(l.type==="COLLISION_BODY") return null; const r=edSnapOn()?Math.round:v=>Math.round(v*100)/100, px=v=>r(ax+(v-ax)*kx), py=v=>r(ay+(v-ay)*ky), fine=v=>Math.round(v*1000)/1000, side=v=>Math.sign(v)*Math.max(edSnapOn()?1:0.01, Math.abs(r(v)));
    if(l.type==="LINE_SEGMENT") return { points:s.points.map((v, i)=>i%2?py(v):px(v)) }; const to={ x:px(s.x||0), y:py(s.y||0) };
    if(l.type==="IMAGE") return Object.assign(to, { scaleX:fine((s.scaleX==null?1:s.scaleX)*kx), scaleY:fine((s.scaleY==null?1:s.scaleY)*ky) });
    return l.type==="COLLISION_BOX"?Object.assign(to, { scaleX:side((s.scaleX||0)*kx), scaleY:side((s.scaleY||0)*ky), pivotX:r((s.pivotX||0)*kx), pivotY:r((s.pivotY||0)*ky) }):to;
  }
  function edGroupCorners(b){ return [[b.x0, b.y0], [b.x1, b.y0], [b.x1, b.y1], [b.x0, b.y1]]; }
  const ED_GROUP_PAD=4;            // how far outside the group its box and corners are drawn, on the screen
  function edGroupGrip(e){         // the corner of the group's box under the pointer
    const now=trailNow(), g=TRAIL.geo, p=g?edGroupFree(now):[], b=edBounds(p); if(!b||(b.x0===b.x1&&b.y0===b.y1)) return null;
    if(TRAIL.frame>now.move.total) return null; const w=edLineWorld(e), reach=(e.pointerType==="touch"?20:7)/g.Z, pad=ED_GROUP_PAD/g.Z, c=edGroupCorners(b); let i=-1, best=1e18;
    // (the nearest in reach, and no further into the group than a quarter of it, so that the middle of a small one still moves it)
    c.forEach((q, n)=>{ const x=(w[0]-q[0])*(n===1||n===2?1:-1), y=(w[1]-q[1])*(n>1?1:-1), d=Math.hypot(x-pad, y-pad); if(d<best&&x<=pad+reach&&y<=pad+reach&&x>=-Math.min(reach-pad, (b.x1-b.x0)/4)&&y>=-Math.min(reach-pad, (b.y1-b.y0)/4)){ best=d; i=n; } });
    return i<0?null:{ i:i, corner:c[i], far:c[(i+2)%4], p:p };
  }
  // a corner of the group dragged sizes all of it, the corner across from it staying where it is. shift keeps its shape, and
  // so does a group with something turned in it, which can't be stretched one way and stay a box
  function edGroupSize(e){
    const h=edGroupGrip(e); if(!h) return false; const now=trailNow(), was=new Map(h.p.map(x=>[x, JSON.parse(JSON.stringify(x.key.symbol))])), a=h.far, Z=TRAIL.geo.Z, dx=h.corner[0]-a[0], dy=h.corner[1]-a[1], cv=$("trail-stage"); let moved=false; cv.setPointerCapture(e.pointerId);
    const turned=h.p.some(x=>/^(IMAGE|COLLISION_BOX)$/.test(x.layer.type)&&(x.key.symbol.rotation||0)%180!==0), least=k=>Math.max(0.05, k);
    cv.onpointermove=ev=>{ let x=(ev.clientX-e.clientX)/Z, y=(ev.clientY-e.clientY)/Z; if(!moved&&Math.abs(x)+Math.abs(y)<0.5) return; moved=true; x+=dx; y+=dy; if(edSnapOn()){ x=Math.round(x+a[0])-a[0]; y=Math.round(y+a[1])-a[1]; }
      const even=turned||ev.shiftKey?least((x*dx+y*dy)/(dx*dx+dy*dy)):0, kx=even||(dx?least(x/dx):1), ky=even||(dy?least(y/dy):1);
      edChange(now, h.p, (l, s, q)=>edSized(l, was.get(q), a[0], a[1], kx, ky)); trailStage(); };
    cv.onpointerup=cv.onpointercancel=()=>{ cv.onpointermove=cv.onpointerup=cv.onpointercancel=null; if(moved) edChanged(); };
    return true;
  }
  function edGroupPics(ctx, now, f, Z, ox, oy, dpr){      // the group's pictures from other frames, under this one's
    const p=edGroup(now).filter(x=>x.layer.type==="IMAGE"&&edMaskOf(x.layer)!=="mask"&&(f<x.key.start||f>=x.key.start+x.key.length||edSymAt(x.layer, f)!==x.key.symbol)); if(!p.length) return; ctx.save(); ctx.globalAlpha=Math.max(0.2, Math.min(0.6, 2.4/p.length));
    p.forEach(x=>{ const s=x.key.symbol, im=TRAIL.imgs[s.imageAsset], r=(s.rotation||0)*Math.PI/180, sx=(s.scaleX==null?1:s.scaleX)*Z*dpr, sy=(s.scaleY==null?1:s.scaleY)*Z*dpr; if(!im||!im.naturalWidth) return;
      ctx.setTransform(sx*Math.cos(r), sx*Math.sin(r), -sy*Math.sin(r), sy*Math.cos(r), (ox+(s.x||0)*Z)*dpr, (oy+(s.y||0)*Z)*dpr); ctx.drawImage(im, 0, 0); }); ctx.restore();
  }
  function edGroupLines(ctx, p, Z, ox, oy){               // each of the group outlined, and the box round what a drag moves
    const at=q=>[ox+q[0]*Z, oy+q[1]*Z]; ctx.save();
    p.forEach(x=>{ const l=x.layer, c=edOutline(l, x.key.symbol).map(at), hue=edHue(l); if(!c.length) return; ctx.globalAlpha=l.locked?0.4:1; ctx.beginPath(); ctx.lineWidth=1.5;
      if(l.type==="POINT"){ const q=c[0]; ctx.moveTo(q[0]-6, q[1]); ctx.lineTo(q[0]+6, q[1]); ctx.moveTo(q[0], q[1]-6); ctx.lineTo(q[0], q[1]+6); }
      else { c.forEach((q, i)=>{ if(i) ctx.lineTo(q[0], q[1]); else ctx.moveTo(q[0], q[1]); }); if(l.type!=="LINE_SEGMENT") ctx.closePath(); if(l.type!=="IMAGE"&&l.type!=="LINE_SEGMENT"){ ctx.fillStyle="rgba("+hue+","+Math.min(.14, .5/p.length)+")"; ctx.fill(); } }      // (many over each other still let the art through)
      ctx.strokeStyle=l.type==="IMAGE"?tcA(.35):"rgba("+hue+",.9)"; ctx.stroke(); });
    const b=edBounds(p.filter(x=>!x.layer.locked&&x.layer.type!=="COLLISION_BODY")); if(b){ const a=at([b.x0, b.y0]), z=at([b.x1, b.y1]); ctx.globalAlpha=1; ctx.setLineDash([5, 4]); ctx.strokeStyle=tcA(1); ctx.strokeRect(a[0]-ED_GROUP_PAD, a[1]-ED_GROUP_PAD, z[0]-a[0]+2*ED_GROUP_PAD, z[1]-a[1]+2*ED_GROUP_PAD);
      if(b.x0!==b.x1||b.y0!==b.y1) edGroupCorners(b).forEach((q, i)=>{ const c=at(q); ctx.fillStyle=tcA(1); ctx.fillRect(c[0]+(i===1||i===2?1:-1)*ED_GROUP_PAD-3, c[1]+(i>1?1:-1)*ED_GROUP_PAD-3, 6, 6); }); }
    ctx.restore();
  }
  // what is wrong with the project as its files stand (the host's check of its manifest, ids, .meta and entities), with
  // what this page found reading it. a row with a file opens it, at its line where it has one. asked for by name, it reads
  // every script as well (the host sends them, `onTrailScripts`), and so does each check after it while the project is open
  function projectValidate(quiet, scripts){
    const d=TRAIL.data; if(!d) return; const issues=[];
    if(!scripts&&(!quiet||TRAIL.scriptsFor===d.path)){ TRAIL.scriptsFor=d.path; TRAIL.scriptsLoud=TRAIL.scriptsLoud||!quiet; ipcSend("@@trail:fileop:"+JSON.stringify({ project:d.path, op:{ op:"scripts" } })); return; }
    (d.check||[]).forEach(p=>issues.push({ msg:p.file+(p.line?":"+p.line:"")+": "+p.message, level:p.level, file:p.file, line:p.line||0, fix:p.fix||null }));
    (d.problems||[]).forEach(p=>issues.push({ msg:String(p), level:"warning" }));
    (d.entries||[]).forEach(e=>(e.notes||[]).forEach(n=>issues.push({ msg:(e.move?e.move+": ":"")+n, level:"warning", anim:d.moves&&d.moves[e.move]?e.move:null })));
    (scripts||[]).forEach(s=>{ const x=hxErrorIn(s.code); if(x) issues.push({ msg:s.file+(s.at?": "+s.at+", line "+x.line:":"+x.line)+": "+x.msg, level:"warning", file:s.file, line:s.at?0:x.line }); });
    TRAIL.issues=issues; hxRowsDraw(HX.on||HX.json||(HX.rows||{}).bare?HX.rows:null);
    if(!issues.length){ if(!quiet) toast("No issues found"); return; }
    if(!quiet||issues.some(it=>it.level==="error")) dkOpen("console");
  }
  window.onTrailScripts=function(all){ const d=TRAIL.data; if(!d||all.project!==d.path) return; const loud=TRAIL.scriptsLoud; TRAIL.scriptsLoud=false; projectValidate(!loud, all.scripts); };
  window.projectIssueOpen=function(i){
    const it=(TRAIL.issues||[])[i]; if(!it) return;
    if(it.anim){ trailPickAnim(it.anim); return; }
    if(/\.entity$/i.test(it.file)){ trailOpenFile(it.file, "entity"); return; }
    TRAIL.goLine=it.line?{ path:it.file, line:it.line }:null; trailOpenFile(it.file);
  };
  // a keyframe starts on frame f (0-based): the one it falls in is cut in two there, the new half showing a copy of what the
  // first shows, or nothing when blank. past the lane's end, the lane grows to reach it
  function edKeyInsert(layerId, f, blank){
    const now=trailNow(), l=now&&now.move&&edLayerOf(now, layerId); if(!l||l.locked||f<0) return; const end=edStarts(l), was=edKeyAt(l, f); if(was&&was.start===f) return;
    edTouch(now); if(f>=end) l.keyframes[l.keyframes.length-1].length+=f-end+1; const k=edKeyAt(l, f); if(!k||k.start===f) return;
    const made=blank?edBlank(l, k.start+k.length-f):{ id:edUid(), start:f, length:k.start+k.length-f, symbol:k.symbol?Object.assign(JSON.parse(JSON.stringify(k.symbol)), { $id:edUid() }):null, name:l.type==="LABEL"?(k.name||""):null, code:l.type==="FRAME_SCRIPT"?"":null, tweened:k.tweened, tweenType:k.tweenType, pluginMetadata:JSON.parse(JSON.stringify(k.pluginMetadata||{})) };
    k.length=f-k.start; l.keyframes.splice(l.keyframes.indexOf(k)+1, 0, made); edStarts(l); ED.keys={}; ED.keys[made.id]=1; ED.sel={ kind:"layer", id:l.id }; edShaped(now);
  }
  // KEYFRAMES PICKED. a press on a keyframe picks it, and with shift or cmd held it joins or leaves the ones picked. those
  // (or, with none picked, the one under the playhead on the selected layer, or on each of the selected trail's boxes) are copied, pasted in at the playhead, moved a
  // place along their lane, or deleted together
  function edKeysOr(now){
    const out=[]; (now.move.layers||[]).forEach(l=>l.keyframes.forEach(k=>{ if(ED.keys&&ED.keys[k.id]) out.push({ layer:l, key:k }); })); if(out.length) return out;
    const tr=edTrailOn(); if(tr!==null) return TRAIL.frame>now.move.total?[]:edTrailKeys(now, tr, TRAIL.frame-1); const l=ED.sel&&ED.sel.kind==="layer"&&edLayerOf(now, ED.sel.id), k=l&&edKeyAt(l, Math.min(TRAIL.frame, now.move.total)-1); return k?[{ layer:l, key:k }]:[];
  }
  // one frame picked out of the keyframe it is in (`ED.part`, on top of that keyframe being the only one picked): null when
  // the whole keyframe is
  function edPart(now){
    const p=ED.part, K=Object.keys(ED.keys||{}); if(!p||K.length!==1||K[0]!==p.key||!now||!now.move) return null;
    for(const l of now.move.layers||[]){ const k=l.keyframes.find(q=>q.id===p.key); if(k) return k.length>1&&p.f<k.length?{ layer:l, key:k, f:p.f }:null; } return null;
  }
  function edKeyCopy(){ const now=trailNow(); if(!now||!now.move) return 0; const p=edKeysOr(now), one=edPart(now);
    if(p.length){ ED.clip=p.map(x=>({ layer:x.layer.id, type:x.layer.type, kind:x.layer.kind||null, name:x.layer.name, at:x.key.start, key:JSON.stringify(x.key) })); ED.anims=null; trailLibrary(); peerSoon(); }
    if(one){ ED.clip[0].at+=one.f; ED.clip[0].key=JSON.stringify(Object.assign({}, one.key, { length:1 }, one.f&&one.key.code?{ code:"" }:{})); } return p.length; }
  function edKeyCut(){ const n=edKeyCopy(); if(n) edKeysRemove(); return n; }
  // the copied keyframes go in at the playhead, pushing what follows later (or, pasted over, taking the place of as many
  // frames). keyframes from one layer go into the selected layer when it is their kind, and into a new layer made under it
  // when it is not; from several layers, each lot goes into the layer it came from, else one like it, else a new one, and
  // keeps how far after the first lot it started
  function edClip(){ return (ED.clip||[]).filter(c=>edCan("ownBoxes")||!ED_OWN_BOXES[c.kind]); }      // what is copied that this project can have (another's format has boxes this one doesn't)
  function edKeyPaste(over){
    const now=trailNow(), clip=edClip(); if(!now||!now.move||!clip.length) return 0; const f=Math.max(0, Math.min(TRAIL.frame, now.move.total)-1), sel=ED.sel&&ED.sel.kind==="layer"?edLayerOf(now, ED.sel.id):null;
    const fits=(l, c)=>!!l&&l.type===c.type&&(l.kind||null)===(c.kind||null)&&!l.locked, L=now.move.layers, total=Math.max(1, now.move.total||1);
    const lots=[]; clip.forEach(c=>{ let g=lots.find(x=>x.src===c.layer); if(!g){ g={ src:c.layer, c:c, list:[], at:c.at||0 }; lots.push(g); } g.list.push(c); g.at=Math.min(g.at, c.at||0); });
    const first=Math.min.apply(null, lots.map(g=>g.at)), used=new Set(), made=new Set(); let under=sel;
    const blank=c=>({ id:edUid(), start:0, length:total, symbol:null, name:c.type==="LABEL"?"":null, code:c.type==="FRAME_SCRIPT"?"":null, tweened:c.type==="LABEL"||c.type==="FRAME_SCRIPT"?null:false });
    const fresh=c=>{ const name=L.some(l=>l.name===c.name)?(c.name||c.type)+" copy":(c.name||c.type), l={ id:edUid(), name:name, type:c.type, kind:c.kind||null, hidden:false, locked:false, keyframes:[blank(c)] };
      const i=under?L.indexOf(under)+1:L.length; L.splice(i, 0, l); under=l; made.add(l); return l; };
    edTouch(now);
    lots.forEach(g=>{ const c=g.c, free=l=>fits(l, c)&&!used.has(l);
      g.to=lots.length===1?(fits(sel, c)?sel:sel?fresh(c):(L.find(l=>l.id===c.layer&&free(l))||L.find(l=>free(l)&&l.name===c.name)||L.find(free)||fresh(c)))
        :(L.find(l=>l.id===c.layer&&free(l))||L.find(l=>free(l)&&l.name===c.name)||fresh(c));
      used.add(g.to); });
    ED.keys={}; let n=0;
    lots.forEach(g=>{ const l=g.to, at=f+(g.at-first), cover=over||made.has(l);
      let i=l.keyframes.findIndex(q=>at>=q.start&&at<q.start+q.length);
      if(i<0){ const end=l.keyframes.reduce((t, q)=>t+q.length, 0); if(at>end&&l.keyframes.length) l.keyframes[l.keyframes.length-1].length+=at-end; i=l.keyframes.length; }
      else { const k=l.keyframes[i]; if(k.start<at){ const tail=JSON.parse(JSON.stringify(k)); tail.id=edUid(); if(tail.symbol) tail.symbol.$id=edUid(); tail.length=k.start+k.length-at; k.length=at-k.start; l.keyframes.splice(i+1, 0, tail); i++; } }
      let room=0; g.list.forEach((c, j)=>{ const k=JSON.parse(c.key); k.id=edUid(); if(k.symbol) k.symbol.$id=edUid(); l.keyframes.splice(i+j, 0, k); ED.keys[k.id]=1; room+=k.length; n++; });
      if(cover) for(let j=i+g.list.length;room>0&&j<l.keyframes.length;){ const k=l.keyframes[j]; if(k.length<=room){ room-=k.length; l.keyframes.splice(j, 1); } else { k.length-=room; room=0; } } });
    if(made.size) ED.sel={ kind:"layer", id:lots[0].to.id };
    edShaped(now); trailVars(); return n;
  }
  // a layer picked by its name: it is selected, and every keyframe on it is picked. with cmd held it joins the layers
  // already picked (or leaves them); with shift held every layer from the last picked to this one is picked
  function edLayerPick(id, add, range){
    const now=trailNow(), L=now&&now.move&&now.move.layers, l=L&&edLayerOf(now, id); if(!l) return; const was=edLaysPicked(now, true);
    let ids=[id]; if(range&&was.length){ const from=ED.sel.kind==="layer"?ED.sel.id:was[was.length-1], a=Math.max(0, L.findIndex(q=>q.id===from)), b=L.indexOf(l); ids=L.slice(Math.min(a, b), Math.max(a, b)+1).map(q=>q.id); if(ED.sel.kind==="trail") ids=ids.concat(was); }
    else if(add){ ids=was.includes(id)?was.filter(q=>q!==id):was.concat([id]); if(!ids.length) ids=[id]; }
    edPickLays(now, ids, { kind:"layer", id:ids.includes(id)?id:ids[ids.length-1] });
  }
  function edPickLays(now, ids, sel){  // these layers picked, with every keyframe on them, and one of them (or the trail they are of) selected
    const lays={}, keys={}, f=TRAIL.frame; now.move.layers.forEach(q=>{ if(ids.includes(q.id)){ lays[q.id]=1; q.keyframes.forEach(k=>{ keys[k.id]=1; }); } }); ED.part=null;
    if(sel.kind==="layer"){ ED.lays=lays; ED.keys=keys; ED.keyAnchor={ layer:sel.id, id:edLayerOf(now, sel.id).keyframes[0].id }; ED.laysFor=sel.id; edSelect(sel); return; }
    edSelect(sel); ED.lays=lays; ED.keys=keys; if(TRAIL.frame!==f) trailSeek(f); trailVars(); trailLanes(); trailStage();
  }
  // a trail's boxes: the layers it is drawn from, and what they show on a frame
  function edTrailLays(now, i){ const t=edTrails(now).find(x=>x.i===i); return t?(now.move.layers||[]).filter(l=>{ const k=l.type==="COLLISION_BOX"&&l.kind&&trailBoxKey(l.kind); return k&&(k===t.live.front||k===t.live.back); }):[]; }
  function edTrailKeys(now, i, f){ return edTrailLays(now, i).map(l=>({ layer:l, key:edKeyAt(l, f) })).filter(x=>x.key); }
  // a trail picked by its name: its boxes are, on every frame. with cmd or shift held they join what is picked, or leave it
  function edTrailPick(i, add){
    const now=trailNow(); if(!now||!now.move) return; const own=edTrailLays(now, i).map(l=>l.id), was=add?edLaysPicked(now, true):[], rest=was.filter(q=>!own.includes(q));
    if(rest.length&&own.length&&own.every(q=>was.includes(q))) edPickLays(now, rest, { kind:"layer", id:rest[rest.length-1] }); else edPickLays(now, rest.concat(own), { kind:"trail", entry:i, boxes:true });
  }
  // the layers picked together, in the file's order: the selected layer and the others picked with it
  function edLaysPicked(now, joins){      // (`joins`: another is to join them, so a trail selected by a frame of it counts by its boxes)
    const sel=ED.sel&&ED.sel.kind==="layer"?ED.sel.id:null, L=now&&now.move&&now.move.layers; if(L&&ED.sel&&ED.sel.kind==="trail"&&(ED.lays||(joins&&ED.sel.boxes))) return (ED.lays?L.filter(q=>ED.lays[q.id]):edTrailLays(now, ED.sel.entry)).map(q=>q.id); if(!sel||!L) return [];
    return ED.lays&&ED.lays[sel]?L.filter(q=>ED.lays[q.id]).map(q=>q.id):[sel];
  }
  // layers go together, in their own order, to just before (or after) another, in the file's order
  function edLayersPlace(ids, by, after){
    const now=trailNow(), L=now&&now.move&&now.move.layers; if(!L||ids.includes(by)) return false; const t=edLayerOf(now, by); if(!t) return false;
    const go=L.filter(q=>ids.includes(q.id)); if(!go.length) return false; const rest=L.filter(q=>!ids.includes(q.id)), to=rest.indexOf(t)+(after?1:0);
    const roles=JSON.stringify(L.map(q=>edMaskOf(q))); edTouch(now); edMaskDrop(now.move, ids, by, after);
    const next=rest.slice(0, to).concat(go, rest.slice(to)), moved=!next.every((q, i)=>q===L[i]); L.splice(0, L.length, ...next); edMaskTidy(now.move);
    if(!moved&&roles===JSON.stringify(L.map(q=>edMaskOf(q)))) return false; edShaped(now); return true;
  }
  function edKeyMove(dir){          // each picked keyframe changes places with the one beside it on its lane
    const now=trailNow(); if(!now||!now.move) return; const p=edKeysOr(now).filter(x=>!x.layer.locked); if(!p.length) return; const ids={}; p.forEach(x=>{ ids[x.key.id]=1; }); let moved=false; if(edTrailOn()!==null) ED.keys=Object.assign({}, ids);      // (a trail's boxes on a frame: the same ones again on the next press)
    edTouch(now); now.move.layers.forEach(l=>{ const K=l.keyframes, n=K.length; for(let s=0;s<n;s++){ const i=dir<0?s:n-1-s, j=i+dir; if(!ids[K[i].id]||j<0||j>=n||ids[K[j].id]) continue; const x=K[i]; K[i]=K[j]; K[j]=x; moved=true; } });
    if(!moved) return; edShaped(now); if(p.length===1){ ED.sel={ kind:"layer", id:p[0].layer.id }; trailSeek(p[0].key.start+1); } trailVars(); trailLanes();
  }
  // an empty keyframe of n frames, as this kind of layer writes one
  function edBlank(l, n){ const plain=l.type==="LABEL"||l.type==="FRAME_SCRIPT"; return { id:edUid(), start:0, length:n, symbol:null, name:l.type==="LABEL"?"":null, code:l.type==="FRAME_SCRIPT"?"":null, tweened:plain?null:false }; }
  function edEmpty(k){ return !k.symbol&&!String(k.code||"").trim()&&!k.name; }
  function edStarts(l){ let at=0; l.keyframes.forEach(k=>{ k.start=at; at+=k.length; }); return at; }
  // keyframes laid over a lane from frame `at`: whatever was on those frames goes, one that starts or ends partway is cut
  // there (what is left of it showing what it showed), and the lane grows with empty frames to reach `at`
  function edLayOver(l, at, ks){
    const len=ks.reduce((t, k)=>t+k.length, 0), end=at+len, tot=edStarts(l); if(at>tot) l.keyframes.push(edBlank(l, at-tot)); edStarts(l);
    const out=[]; let put=false; const lay=()=>{ if(!put){ ks.forEach(k=>out.push(k)); put=true; } };
    l.keyframes.forEach(k=>{ const a=k.start, b=k.start+k.length;
      if(b<=at){ out.push(k); return; } if(a>=end){ lay(); out.push(k); return; }
      if(a<at){ const was=JSON.parse(JSON.stringify(k)); k.length=at-a; out.push(k); lay();
        if(b>end){ was.id=edUid(); if(was.symbol) was.symbol.$id=edUid(); if(was.code) was.code=""; was.length=b-end; out.push(was); } return; }
      lay(); if(b>end){ k.length=b-end; out.push(k); } });
    lay(); l.keyframes=out; edStarts(l);
  }
  // empty keyframes side by side, one of them made here, are one
  function edTidy(l, made){ const K=l.keyframes; for(let i=0;i+1<K.length;){ const a=K[i], b=K[i+1]; if(edEmpty(a)&&edEmpty(b)&&(made.has(a.id)||made.has(b.id))){ a.length+=b.length; K.splice(i+1, 1); made.add(a.id); } else i++; } edStarts(l); }
  // frames a up to b of a lane left empty, everything else staying where it is
  function edClear(l, a, b){ const e=edBlank(l, b-a); edLayOver(l, a, [e]); edTidy(l, new Set([e.id])); }
  function edFrameClear(layerId, f){ const now=trailNow(), l=now&&now.move&&edLayerOf(now, layerId), k=l&&edKeyAt(l, f); if(!k||l.locked||edEmpty(k)) return; edTouch(now); edClear(l, f, f+1); ED.keys={}; edShaped(now); }
  function edKeysClear(p){          // these keyframes ([{ layer, key }]) left empty, each frame staying where it is
    const now=trailNow(), go=p.filter(x=>!x.layer.locked&&!edEmpty(x.key)); if(!now||!now.move||!go.length) return; edTouch(now); const at=go.map(x=>[x.layer, x.key.start, x.key.start+x.key.length]);
    at.forEach(a=>edClear(a[0], a[1], a[2])); ED.keys={}; edShaped(now);
  }
  // an edge ("l" or "r") of what is picked, on every lane it is on, moved `by` frames. inward, the frames it leaves are
  // empty (an empty keyframe's, picked alone, go to the one beside it); outward, it takes the place of what was there. a lane keeps a frame
  function edEdgeMove(now, side, by){
    const lots=new Map(), right=side==="r", n0=right?by:-by; edKeysOr(now).forEach(x=>{ if(!x.layer.locked) lots.set(x.layer, (lots.get(x.layer)||[]).concat([x.key])); });
    lots.forEach((ks, l)=>{ const K=l.keyframes; edStarts(l); let i=K.indexOf(ks[right?ks.length-1:0]); const k=K[i], end=k.start+k.length;
      if(n0>0){ const n=right?n0:Math.min(n0, k.start), at=right?k.start:k.start-n; if(!n) return; K.splice(i, 1, edBlank(l, k.length)); k.length+=n; edLayOver(l, at, [k]); return; }
      if(edEmpty(k)){ if(lots.size>1) return; const next=K[right?i+1:i-1], n=Math.min(-n0, k.length-1); if(!next&&!right) return; k.length-=n; if(next) next.length+=n; edStarts(l); return; }
      let room=k.length; for(i+=right?-1:1;K[i]&&ks.includes(K[i]);i+=right?-1:1) room+=K[i].length;
      const n=Math.min(-n0, room-1); if(n>0) edClear(l, right?end-n:k.start, right?end:k.start+n); });
  }
  // which edge of a keyframe a point is on, near enough to take hold of
  function edEdgeAt(el, x, touch){
    const lane=el&&el.closest(".tv-lane"), now=lane&&lane.dataset.layer&&trailNow(), l=now&&now.move&&edLayer(now.move, lane.dataset.layer); if(!l||l.locked||el.classList.contains("snd-clip")) return null;
    const r=el.getBoundingClientRect(), z=Math.min(touch?16:6, r.width/3); return x<r.left+z?"l":x>r.right-z?"r":null;
  }
  // that edge dragged: the lanes show it frame by frame, and it is one change when let go
  function edEdgeDrag(live, e, id, side, N){
    const now=trailNow(), mine=now.move.layers.find(l=>l.keyframes.some(k=>k.id===id)), ks=mine.keyframes.filter(k=>ED.keys[k.id]);
    ED.part=null; if(!ks.length||ks[side==="r"?ks.length-1:0].id!==id){ ED.keys={}; ED.keys[id]=1; }
    const was=now.move.layers.map(l=>JSON.stringify(l.keyframes)), total=now.move.total, cw=live.querySelector(".tv-track").getBoundingClientRect().width/Math.max(1, N), x0=e.clientX+live.scrollLeft; let by=0;
    const back=()=>{ now.move.layers.forEach((l, i)=>{ l.keyframes=JSON.parse(was[i]); }); now.move.total=total; };
    live.classList.add("tv-sizing"); trailLanes();
    return { move:ev=>{ const b=live.getBoundingClientRect(); if(ev.clientX>b.right-12) live.scrollLeft+=cw; else if(ev.clientX<b.left+212) live.scrollLeft-=cw;
        const n=Math.round((ev.clientX+live.scrollLeft-x0)/cw); if(n===by) return; by=n; back(); edEdgeMove(now, side, by); now.move.total=Math.max(total, ...now.move.layers.map(edStarts)); trailLanes(); },
      done:ok=>{ live.classList.remove("tv-sizing"); back(); if(!ok||!by){ trailLanes(); return; }
        edTouch(now); edEdgeMove(now, side, by); if(now.move.layers.every((l, i)=>JSON.stringify(l.keyframes)===was[i])){ trailLanes(); return; }
        const left={}; now.move.layers.forEach(l=>l.keyframes.forEach(k=>{ if(ED.keys[k.id]) left[k.id]=1; })); ED.keys=left; edShaped(now); trailVars(); trailLanes(); histMark(); } };
  }
  // the picked keyframes, on every layer they are on, go `by` frames along: where they were is left empty, and where they go
  // they take the place of what was there
  function edKeysShift(by){
    const now=trailNow(); if(!now||!now.move||!by) return false; const p=edKeysOr(now).filter(x=>!x.layer.locked); if(!p.length) return false;
    by=Math.max(by, -Math.min.apply(null, p.map(x=>x.key.start))); if(!by) return false; edTouch(now);
    const lots=new Map(); p.forEach(x=>{ if(!lots.has(x.layer)) lots.set(x.layer, []); lots.get(x.layer).push({ key:x.key, at:x.key.start+by }); });
    lots.forEach((list, l)=>{ const made=new Set();
      list.forEach(x=>{ const i=l.keyframes.indexOf(x.key), b=edBlank(l, x.key.length); made.add(b.id); l.keyframes.splice(i, 1, b); });
      list.forEach(x=>edLayOver(l, x.at, [x.key])); edTidy(l, made); });
    edShaped(now); if(p.length===1){ ED.sel={ kind:"layer", id:p[0].layer.id }; } trailVars(); trailLanes(); histMark(); return true;
  }
  function edKeysRemove(){          // the picked keyframes go; their frames go to the keyframe before each (a lane keeps one). one frame picked out of a keyframe is left empty
    const now=trailNow(); if(!now||!now.move) return 0; const one=edPart(now); if(one&&!edEmpty(one.key)){ if(one.layer.locked) return 0; edFrameClear(one.layer.id, one.key.start+one.f); trailVars(); return 1; }
    const p=edKeysOr(now).filter(x=>!x.layer.locked); let n=0; if(!p.length) return 0; edTouch(now);
    p.forEach(x=>{ const K=x.layer.keyframes, i=K.indexOf(x.key); if(i<0||K.length<2) return; K[i>0?i-1:1].length+=x.key.length; K.splice(i, 1); n++; }); ED.keys={}; edShaped(now); trailVars(); return n;
  }
  window.addEventListener("keydown", e=>{
    if(!$("screen-trail").classList.contains("active")||!TRAIL.data||e.defaultPrevented) return; const a=document.activeElement, typing=a&&(a.tagName==="TEXTAREA"||a.tagName==="SELECT"||a.isContentEditable||(a.tagName==="INPUT"&&!/^(checkbox|radio|button|range)$/.test(a.type)));
    if(typing||document.querySelector(".overlay.show, #ctx")||String(window.getSelection&&window.getSelection()||"")) return; const cmd=(/Mac|iPhone|iPad/.test(navigator.platform||"")?e.metaKey:e.ctrlKey), k=String(e.key||"").toLowerCase();
    if(k===" "&&!cmd&&!e.altKey&&!e.shiftKey){ e.preventDefault(); if(TRAIL.view&&TRAIL.view.audio) filePlay(); else trailPlay(); return; }
    if(!cmd&&!e.altKey&&(k==="f5"||k==="f6"||k==="f7")){
      e.preventDefault(); const now=trailNow(), l=now&&now.move&&ED.sel&&ED.sel.kind==="layer"&&edLayerOf(now, ED.sel.id);
      if(!l||l.locked) return;
      if((k==="f6"||k==="f7")&&!e.shiftKey){ edKeyInsert(l.id, Math.max(0, (TRAIL.frame||1)-1), k==="f7"); trailVars(); trailLanes(); histMark(); return; }
      if(k==="f5"){ const kf=edKeyAt(l, Math.min(Math.max(0, (TRAIL.frame||1)-1), Math.max(0, edStarts(l)-1)));
        if(kf&&(!e.shiftKey||kf.length>1)){ edSet("keyframes", kf.id, { length:kf.length+(e.shiftKey?-1:1) }); trailVars(); trailLanes(); histMark(); } }
      return;
    }
    if(cmd&&!e.altKey&&(k==="="||k==="+"||k==="-"||k==="0")){ e.preventDefault(); zoomStep("stage", k==="-"?-1:k==="0"?0:1); return; }
    if(!cmd&&!e.altKey&&(k===","||k===".")){ e.preventDefault(); trailSeek(TRAIL.frame+(k===","?-1:1)); return; }
    if(cmd?/^[cxv]$/.test(k):/^(arrow|delete|backspace)/.test(k)) edHold();
    if(cmd&&!e.shiftKey&&!e.altKey&&k==="c"){ if(animKey(k)||edKeyCopy()) e.preventDefault(); }
    else if(cmd&&!e.shiftKey&&!e.altKey&&k==="x"){ if(animKey(k)||edKeyCut()) e.preventDefault(); }
    else if(cmd&&!e.altKey&&k==="v"){ if((!e.shiftKey&&animKey(k))||edKeyPaste(e.shiftKey)) e.preventDefault(); }
    else if(e.altKey&&!cmd&&(k==="arrowleft"||k==="arrowright")){ e.preventDefault(); edKeyMove(k==="arrowleft"?-1:1); }
    else if(!cmd&&!e.altKey&&(k==="arrowleft"||k==="arrowright"||k==="arrowup"||k==="arrowdown")){
      const now=trailNow(), step=e.shiftKey?10:1, dx=k==="arrowleft"?-step:k==="arrowright"?step:0, dy=k==="arrowup"?-step:k==="arrowdown"?step:0;
      const picked=now&&now.move&&(Object.keys(ED.keys||{}).length>1||edTrailOn()!==null)?edKeysOr(now).filter(x=>!x.layer.locked&&x.key.symbol&&edPlaced(x.layer)&&x.layer.type!=="COLLISION_BODY"):[];
      if(picked.length){
        e.preventDefault(); edChange(now, picked, (l, s)=>edMoved(l, s, dx, dy)); edChanged();
      } else {
        const l=now&&now.move&&ED.sel&&ED.sel.kind==="layer"&&edLayerOf(now, ED.sel.id), f=now&&now.move?Math.min(TRAIL.frame, now.move.total)-1:0, kf=l&&!l.locked&&!l.hidden?edKeyAt(l, f):null, s=kf&&kf.symbol;
        if(s&&typeof s.x==="number"&&typeof s.y==="number"&&edSymAt(l, f)===s){
          e.preventDefault(); edSet("symbols", s, { x:Math.round((s.x+dx)*100)/100, y:Math.round((s.y+dy)*100)/100 }); TRAIL.sims={}; trailDraw(); trailVars(); histMark();
        } else if(!e.shiftKey&&(k==="arrowleft"||k==="arrowright")){ e.preventDefault(); trailSeek(TRAIL.frame+(k==="arrowleft"?-1:1)); }
      }
    }
    else if(!cmd&&!e.altKey&&(k==="delete"||k==="backspace")&&ED.sndSel){ e.preventDefault(); const q=ED.sndSel, c=(ED.clips||[]).find(x=>x.key.id===q.key&&x.id===q.id); ED.sndSel=null; if(!c||!c.fixed) edSoundRemove(q.layer, q.key, q.id); }
    else if(!cmd&&!e.altKey&&(k==="delete"||k==="backspace")&&ED.keys&&Object.keys(ED.keys).length){ e.preventDefault(); edKeysRemove(); }
    else if(!cmd&&!e.altKey&&(k==="delete"||k==="backspace")&&ED.sel&&ED.sel.kind==="layer"){
      // a symbol picked on the stage is cleared from its keyframe; a layer picked in the timeline is deleted, asked first
      const now=trailNow(), l=now&&now.move&&edLayerOf(now, ED.sel.id); if(!l||l.locked) return; e.preventDefault();
      if(ED.sel.sym){ const f=Math.min(TRAIL.frame, now.move.total)-1, kf=edKeyAt(l, f); if(kf&&kf.symbol){ edTouch(now); kf.symbol=null; edShaped(now); trailVars(); trailLanes(); histMark(); } return; }
      edLayerDeleteAsk(l.id);
    }
  });
  function edBoxLike(l){            // a box or point to model a new one on: this layer's nearest, else one of the same kind anywhere read, else a plain one
    const d=TRAIL.data; let found=null; l.keyframes.forEach(q=>{ if(q.symbol&&!found) found=q.symbol; });
    if(!found) Object.keys(d.moves).forEach(n=>(d.moves[n].layers||[]).forEach(x=>{ if(found||x.type!==l.type||(x.kind||null)!==(l.kind||null)) return; x.keyframes.forEach(q=>{ if(q.symbol&&!found) found=q.symbol; }); }));
    if(found){ const s=JSON.parse(JSON.stringify(found)); return l.type==="IMAGE"?Object.assign(s, { scaleX:Math.abs(s.scaleX==null?1:s.scaleX), scaleY:Math.abs(s.scaleY==null?1:s.scaleY), rotation:0 }):s; }      // (a picture its size, not turned or flipped as that one is)
    if(l.kind==="ITEM_BOX") return { alpha:0.5, color:"0xffff00", pivotX:2, pivotY:22, pluginMetadata:{}, rotation:0, scaleX:4, scaleY:22, type:"COLLISION_BOX", x:-2, y:-42 };      // (turned about its foot, where the item is held)
    if(l.type==="COLLISION_BOX") return { alpha:0.5, color:"0xff0000", pivotX:10, pivotY:10, pluginMetadata:{}, rotation:0, scaleX:20, scaleY:20, type:"COLLISION_BOX", x:-10, y:-40 };
    if(l.type==="COLLISION_BODY") return { alpha:0.5, color:"0xffa53c", foot:0, head:86, hipWidth:40, hipXOffset:0, hipYOffset:0, pluginMetadata:{}, type:"COLLISION_BODY" };
    if(l.type==="POINT") return { alpha:1, color:"0x9999ff", pluginMetadata:{}, rotation:0, type:"POINT", x:0, y:-20 };
    if(l.type==="LINE_SEGMENT") return { alpha:0.5, color:"0xeeeeee", points:[-50,0,50,0], pluginMetadata:{ "com.fraymakers.FraymakersMetadata":{ dropThrough:true, leftLedge:false, rightLedge:false, structureType:"FLOOR" } }, type:"LINE_SEGMENT" };
    return null;
  }
  function edBoxAdd(layerId, kfId){ const now=trailNow(), l=now&&now.move&&edLayerOf(now, layerId), k=l&&l.keyframes.find(q=>q.id===kfId); if(!k||k.symbol) return; const like=edBoxLike(l); if(!like) return;
    edTouch(now); like.$id=edUid(); k.symbol=like; ED.sel={ kind:"layer", id:l.id }; edShaped(now); }
  function edBoxRemove(layerId, kfId){ const now=trailNow(), l=now&&now.move&&edLayerOf(now, layerId), k=l&&l.keyframes.find(q=>q.id===kfId); if(!k||!k.symbol) return; edTouch(now); k.symbol=null; edShaped(now); }
  function edPictureUse(layerId){   // the picture open in Properties becomes what that layer shows at the playhead
    const now=trailNow(), l=now&&now.move&&edLayerOf(now, layerId), f=ED.picFile, d=TRAIL.data; if(!l||!f||!f.guid) return; const at=Math.min(TRAIL.frame, now.move.total)-1, k=l.keyframes.find(q=>at>=q.start&&at<q.start+q.length); if(!k) return;
    const im=new Image(); im.onload=()=>{ (TRAIL.raw=TRAIL.raw||{})[f.guid]=im; TRAIL.imgs[f.guid]=im; (d.images=d.images||{})[f.guid]=f.url; (d.imageEntity=d.imageEntity||{})[f.guid]=now.move.entity; palTint(f.guid);
      if(k.symbol) edSet("symbols", k.symbol, { imageAsset:f.guid });
      else { const like=edBoxLike(l)||{ alpha:1, pivotX:0, pivotY:0, pluginMetadata:{}, rotation:0, scaleX:1, scaleY:1, type:"IMAGE" }; edTouch(now); like.$id=edUid(); like.imageAsset=f.guid;
        const sx=Math.abs(like.scaleX==null?1:like.scaleX), sy=Math.abs(like.scaleY==null?1:like.scaleY); like.x=Math.round(-im.naturalWidth*sx/2*100)/100; like.y=Math.round(-im.naturalHeight*sy*100)/100; k.symbol=like; edShaped(now); }
      ED.sel={ kind:"layer", id:l.id }; trailVars(); trailLanes(); trailStage(); histMark(); };
    im.src=f.url;
  }
  // the boxes only SSF2 has, and what a package calls each (`OWN_BOXES`)
  const ED_OWN_BOXES={ ITEM_BOX:"itemBox", CAM_BOX:"camBox", CATCH_BOX:"catchBox", HOMING_BOX:"homing", PLOCK_BOX:"pLockBox", SHIELD_BOX:"shieldBox", SHIELD_PROJECTILE_BOX:"shieldProjectileBox", SHIELD_ATTACK_BOX:"shieldAttackBox", HAT_BOX:"hatBox", RANGE_BOX:"range" };
  const ED_LINK_POINTS=["AUTOLINK_POINT","CUSTOM_BOX_A","CUSTOM_BOX_B","CUSTOM_BOX_C"];
  // the boxes and points New Layer offers: [box or point, kind, what the project's format needs for it (`edCan`)]. a stage has
  // its own, and everything else the rest
  const ED_KINDS=[
    ["box", "HIT_BOX"], ["box", "HURT_BOX"], ["box", "GRAB_BOX"], ["box", "LEDGE_GRAB_BOX"], ["box", "REFLECT_BOX"], ["box", "ABSORB_BOX"], ["box", "COUNTER_BOX"],
    ["box", "SHIELD_BOX", "ownBoxes"], ["box", "SHIELD_PROJECTILE_BOX", "ownBoxes"], ["box", "HOMING_BOX", "ownBoxes"], ["box", "PLOCK_BOX", "ownBoxes"],
    ["box", "ITEM_BOX", "ownBoxes"], ["box", "CATCH_BOX", "ownBoxes"], ["box", "HAT_BOX", "ownBoxes"], ["box", "CAM_BOX", "ownBoxes"],
    ["box", "CUSTOM_BOX_A"], ["box", "CUSTOM_BOX_B"], ["box", "CUSTOM_BOX_C"], ["box", "NONE", "plainKinds"],
    ["point", "AUTOLINK_POINT", "autolinkPoints"], ["point", "GRAB_HOLD_POINT", "points"], ["point", "LEDGE_HOLD_POINT", "plainKinds"],
    ["point", "CUSTOM_BOX_A", "autolinkPoints"], ["point", "CUSTOM_BOX_B", "autolinkPoints"], ["point", "CUSTOM_BOX_C", "autolinkPoints"], ["point", "PIVOT_POINT", "plainKinds"],
  ];
  const ED_STAGE_KINDS=[
    ["box", "CAMERA_BOX", "stagePieces"], ["box", "CAMERA_ANCHOR_BOX", "stagePieces"], ["box", "DEATH_BOX", "stagePieces"], ["box", "NONE", "stagePieces"],
    ["point", "ENTRANCE_POINT", "points"], ["point", "RESPAWN_POINT", "points"], ["point", "SHADOW_LIGHT_POINT", "stagePieces"], ["point", "PIVOT_POINT", "ownBoxes"],
  ];
  function edKindSay(kind, type){   // a kind as it is shown. (a package's stage keeps a point as a clip its code finds by the layer's name)
    const own={ CAM_BOX:"Camera Box", PLOCK_BOX:"Projectile Lock Box", SHIELD_PROJECTILE_BOX:"Projectile Shield Box", SHIELD_ATTACK_BOX:"Attack Shield Box" }[kind]; if(own) return own;
    if(kind==="PIVOT_POINT"&&edCan("ownBoxes")&&stageOpen()) return "Named Point";
    return String(type==="POINT"?kind.replace("_BOX_", "_POINT_"):kind).toLowerCase().replace(/_/g, " ").replace(/\b./g, c=>c.toUpperCase());
  }
  function edLayerMenu(at){         // the kinds of layer the open animation can have, its boxes in one menu and its points in another
    const d=TRAIL.data, why=trailKitWhyNot(), stage=stageOpen(), one=(label, type, kind, hint)=>({ label:label, hint:hint, act:()=>edLayerAdd(type, kind) });
    const top=[{ title:"New Layer" }, one("Picture", "IMAGE"), one("Frame Script", "FRAME_SCRIPT"), one("Label", "LABEL"), !stage&&edCan("collisionBody")?one("Collision Body", "COLLISION_BODY"):null,
      stage&&edCan("stagePieces")?{ label:"Line Segment", act:()=>edLineAdd() }:null, d&&!why?{ label:"Trail", act:()=>trailLayerAdd() }:null].filter(Boolean);
    const of=(what, type)=>(stage?ED_STAGE_KINDS:ED_KINDS).filter(k=>k[0]===what&&(!k[2]||edCan(k[2]))).map(k=>one(edKindSay(k[1], type), type, k[1], ED_OWN_BOXES[k[1]]));
    const more=[{ label:"Boxes", sub:of("box", "COLLISION_BOX") }, { label:"Points", sub:of("point", "POINT") }].filter(m=>m.sub.length);
    ctxOpen(at, top.concat(more.length?[{ sep:1 }]:[], more));
  }
  const ED_HUE = { HURT_BOX:"240,214,110", HIT_BOX:"235,96,96", GRAB_BOX:"190,120,235", LEDGE_GRAB_BOX:"120,210,160", REFLECT_BOX:"110,200,230", ABSORB_BOX:"230,140,190", COUNTER_BOX:"110,140,240",
    ITEM_BOX:"160,210,90", CAM_BOX:"200,200,220", CATCH_BOX:"90,200,190", HOMING_BOX:"240,150,80", PLOCK_BOX:"245,120,150", SHIELD_BOX:"100,180,250", SHIELD_PROJECTILE_BOX:"130,160,215", SHIELD_ATTACK_BOX:"80,150,225", HAT_BOX:"210,170,240", RANGE_BOX:"185,180,120", NONE:"156,151,139",
    IMAGE:"110,110,104", LABEL:"156,151,139", FRAME_SCRIPT:"95,176,122", COLLISION_BODY:"255,165,60", POINT:"242,240,232" };      // (POINT is the theme's ink: tcRead keeps it so)
  function edHue(layer){
    if(layer.type==="COLLISION_BOX"&&layer.kind&&layer.kind.indexOf("CUSTOM")===0){ const k=trailBoxKey(layer.kind), i=(TRAIL.kinds||[]).indexOf(k), own=CUSTOM_KINDS.map(trailBoxKey).indexOf(k); return TRAIL_COLORS[(i<0?Math.max(0, own):i)%TRAIL_COLORS.length]; }
    return ED_HUE[layer.kind]||ED_HUE[layer.type]||"156,151,139";
  }
  function edLayer(move, id){ return ((move&&move.layers)||[]).find(l=>l.id===id)||null; }
  function edKeyAt(layer, f){ return (layer.keyframes||[]).find(k=>f>=k.start&&f<k.start+k.length)||null; }
  function edCorners(s){
    const x=s.x||0, y=s.y||0, w=s.scaleX||0, h=s.scaleY||0, r=(s.rotation||0)*Math.PI/180, c=Math.cos(r), n=Math.sin(r);
    const at=(cx,cy)=>[Math.round((x+cx*c-cy*n)*100)/100, Math.round((y+cx*n+cy*c)*100)/100];      // (turned about (x, y), where it is drawn from; the pivot is a point of it and turns with it)
    return [at(0,0), at(w,0), at(w,h), at(0,h)];
  }
  // TWEENS. a tweened keyframe moves its symbol toward the one the next keyframe shows, a frame at a time, by the kind of
  // tween it names. a picture turns and scales about its pivot while the pivot moves in a straight line; a box or a point
  // steps each of its numbers evenly. the reader works the same out for the file (`tween_symbol`)
  const ED_TWEENS=["LINEAR","EASE_IN_QUAD","EASE_OUT_QUAD","EASE_IN_OUT_QUAD","EASE_IN_CUBIC","EASE_OUT_CUBIC","EASE_IN_OUT_CUBIC","EASE_IN_QUART","EASE_OUT_QUART","EASE_IN_OUT_QUART","EASE_IN_QUINT","EASE_OUT_QUINT","EASE_IN_OUT_QUINT"];
  function edEase(kind, t){
    const k=String(kind||""), p=/QUAD$/.test(k)?2:/CUBIC$/.test(k)?3:/QUART$/.test(k)?4:/QUINT$/.test(k)?5:0; if(!p) return t;
    if(k.indexOf("EASE_IN_OUT")===0) return t<0.5?Math.pow(2, p-1)*Math.pow(t, p):1-Math.pow(2-2*t, p)/2; return k.indexOf("EASE_OUT")===0?1-Math.pow(1-t, p):Math.pow(t, p);
  }
  function edTweenCorner(a, b, t, plain){  // where a tween puts a symbol's corner; poses are [x, y, scale x, scale y, turn, opacity, pivot x, pivot y]. a box's pivot is its size, not scaled with it (`plain`)
    const lerp=(p, q)=>p+(q-p)*t, turn=(o, p, deg)=>{ if(deg%360===0) return [o[0]+p[0], o[1]+p[1]]; const len=Math.hypot(p[0], p[1]), ang=Math.atan2(p[1], p[0])+deg*Math.PI/180; return [o[0]+len*Math.cos(ang), o[1]+len*Math.sin(ang)]; };
    const sx=lerp(a[2], b[2]), sy=lerp(a[3], b[3]), rot=lerp(a[4], b[4]), pivot=plain?[lerp(a[6], b[6]), -lerp(a[7], b[7])]:[lerp(a[6]*sx, b[6]*sx), -lerp(a[7]*sy, b[7]*sy)], origin=[a[0], -a[1]]; let moved=origin;
    if(a[4]!==rot){ const abs=turn(origin, pivot, -a[4]), len=Math.hypot(pivot[0], pivot[1]), back=Math.atan2(pivot[1], pivot[0])-Math.PI-rot*Math.PI/180; moved=[abs[0]+len*Math.cos(back), abs[1]+len*Math.sin(back)]; }
    const own=p=>{ const q=turn([p[0], -p[1]], plain?[p[6], -p[7]]:[p[6]*p[2], -p[7]*p[3]], -p[4]); return [q[0], -q[1]]; }, p1=own(a), p2=own(b);
    return [moved[0]+lerp(p1[0], p2[0])-p1[0], -moved[1]+lerp(p1[1], p2[1])-p1[1]];
  }
  function edTween(a, b, t, type){   // the symbol part of the way from one keyframe's to the next's, as the packer works it out for that kind of layer
    const out=Object.assign({}, a), d={ x:0, y:0, scaleX:1, scaleY:1, rotation:0, alpha:1, pivotX:0, pivotY:0 }, n=(s, k)=>typeof s[k]==="number"?s[k]:(d[k]||0), set=ks=>ks.forEach(k=>{ out[k]=n(a, k)+(n(b, k)-n(a, k))*t; });
    if(type==="IMAGE"||type==="COLLISION_BOX"){ const pose=s=>[n(s,"x"), n(s,"y"), n(s,"scaleX"), n(s,"scaleY"), n(s,"rotation"), n(s,"alpha"), n(s,"pivotX"), n(s,"pivotY")], c=edTweenCorner(pose(a), pose(b), t, type==="COLLISION_BOX");
      set(["alpha","pivotX","pivotY","rotation","scaleX","scaleY"]); out.x=c[0]; out.y=c[1]; }
    else if(type==="POINT") set(["x","y","alpha","rotation"]); else if(type==="LINE_SEGMENT") set(["alpha"]); else if(type==="COLLISION_BODY") set(["head","hipWidth","hipXOffset","hipYOffset","foot"]);
    return out;
  }
  const ED_META="com.peptide.PeptideMetadata";      // where a library object keeps what only Peptide reads: it is carried through a save, and none of it reaches the package
  // what an image layer is to its animation's masks: "mask", the id of the mask layer it is drawn through, or null. only a project
  // kept in SSF2 has masks (Fraymakers has none: its conversions draw them into the art)
  function edMaskOf(l){ const m=l&&l.type==="IMAGE"&&l.pluginMetadata&&l.pluginMetadata[ED_META]; return !m||!edCan("masks")?null:m.mask?"mask":(m.maskedBy||null); }
  function edMaskKids(move, m){ return (move.layers||[]).filter(l=>l!==m&&edMaskOf(l)===m.id); }      // the layers in a mask's group
  function edMaskIn(move, l){ const mk=edMaskOf(l); return !!mk&&mk!=="mask"&&(move.layers||[]).some(x=>x.id===mk&&edMaskOf(x)==="mask"); }      // drawn in a mask's group
  // each mask's group sits right over it, in the order its layers were in: a layer put among them joins the group, one put elsewhere leaves it
  function edMaskTidy(move){ const L=move.layers||[]; if(!edCan("masks")) return false; const out=[];
    L.forEach(l=>{ if(edMaskIn(move, l)) return; out.push(l); if(edMaskOf(l)==="mask") out.push(...edMaskKids(move, l)); });
    if(out.every((q, i)=>q===L[i])) return false; L.splice(0, L.length, ...out); return true; }
  // layers dropped by a layer: in a mask's group when put just over the mask or among its group, out of any group elsewhere
  function edMaskDrop(move, ids, by, after){ if(!edCan("masks")) return; const t=(move.layers||[]).find(l=>l.id===by); if(!t) return;
    const into=edMaskOf(t)==="mask"&&after?t.id:edMaskIn(move, t)?edMaskOf(t):null;
    ids.forEach(id=>{ const l=(move.layers||[]).find(x=>x.id===id); if(!l||l.type!=="IMAGE"||edMaskOf(l)==="mask"||ids.includes(edMaskOf(l))) return;
      const was=edMaskIn(move, l)?edMaskOf(l):null; if(was===into) return; edMaskMeta(move, l, m=>{ delete m.maskedBy; if(into) m.maskedBy=into; }); }); }
  function edMaskUnder(move, l){ const ls=move.layers||[]; for(let i=ls.indexOf(l)-1;i>=0;i--){ if(edMaskOf(ls[i])==="mask") return ls[i]; } return null; }      // the nearest mask layer it can be drawn through
  function edMaskMeta(move, l, fn){ const all=JSON.parse(JSON.stringify(l.pluginMetadata||{})), mine=Object.assign({}, all[ED_META]||{}); fn(mine);
    if(Object.keys(mine).length) all[ED_META]=mine; else delete all[ED_META]; edSet("layers", l.id, { pluginMetadata:all }, true); }
  // a layer made a mask masks the image layer over it; one no longer a mask masks nothing; a masked one is drawn through the
  // nearest mask under it
  function edMaskRole(id, want){ const now=trailNow(), move=now&&now.move, l=move&&edLayerOf(now, id); if(!l||l.type!=="IMAGE"||!edCan("masks")) return;
    const r=edMaskOf(l), is=r==="mask"?"mask":r?"masked":"", under=edMaskUnder(move, l); if(want===is||(want==="masked"&&!under)) return; edTouch(now);
    if(is==="mask") move.layers.forEach(o=>{ if(edMaskOf(o)===l.id) edMaskMeta(move, o, m=>{ delete m.maskedBy; }); });
    edMaskMeta(move, l, m=>{ delete m.mask; delete m.maskedBy; if(want==="mask") m.mask=true; if(want==="masked") m.maskedBy=under.id; });
    if(want==="mask"){ const up=move.layers[move.layers.indexOf(l)+1]; if(up&&up.type==="IMAGE"&&!edMaskOf(up)) edMaskMeta(move, up, m=>{ m.maskedBy=l.id; }); }
    edMaskTidy(move); edRebuild(move); TRAIL.sims={}; trailDraw(); trailVars(); trailLanes(); histMark(); }
  function edTweenStep(k){ const m=k&&k.pluginMetadata&&k.pluginMetadata[ED_META], n=m&&m.tweenStep; return n>=1?Math.floor(n):1; }      // how many frames each step of a tween holds
  function edTweenTo(l, i){ const n=l.keyframes[i+1]||l.keyframes[0]; return n&&n.symbol||null; }       // what a keyframe tweens toward: the next keyframe's symbol, the layer's first after its last
  function edTweens(l, i){ const k=l.keyframes[i]; return !!(k&&k.tweened&&k.symbol&&k.length>1&&/^(IMAGE|COLLISION_BOX|COLLISION_BODY|POINT|LINE_SEGMENT)$/.test(l.type)&&edTweenTo(l, i)); }
  function edSymAt(l, f){           // the symbol a layer shows on a frame: its keyframe's own, or part of the way to the next one's
    const ks=l.keyframes||[], i=ks.findIndex(k=>f>=k.start&&f<k.start+k.length); if(i<0) return null; const k=ks[i]; if(!edTweens(l, i)) return k.symbol;
    const g=f-k.start, at=g-g%edTweenStep(k); return at>0?edTween(k.symbol, edTweenTo(l, i), edEase(k.tweenType, at/k.length), l.type):k.symbol;
  }
  function edTweenStepSet(id, n){   // a tween's step, kept under Peptide's own key on the keyframe
    const now=trailNow(), k=now&&now.move&&edFind(now.move, "keyframes", id)[0]; if(!k) return; const all=JSON.parse(JSON.stringify(k.pluginMetadata||{})), mine=all[ED_META]||{}; n=Math.max(1, Math.round(+n||1));
    if(n>1) mine.tweenStep=n; else delete mine.tweenStep; if(Object.keys(mine).length) all[ED_META]=mine; else delete all[ED_META];
    edSet("keyframes", id, { pluginMetadata:all }); trailVars(); trailLanes();
  }
  function edTweenSet(id, kind){ edSet("keyframes", id, kind?{ tweened:true, tweenType:kind }:{ tweened:false }); trailVars(); trailLanes(); }
  // after a change: what the rest of the page reads of an animation (its pictures per frame, its boxes by kind)
  // is worked out again from its layers, the way the reader works it out from the file
  function edRebuild(move){ ED.gen=(ED.gen||0)+1;      // (anything that changes an animation rebuilds it: the history looks for a change only after one)
    if(PHS) PHS.gen++;      // (the strip's pictures of the frames are drawn again)
    let total=0; move.layers.forEach(l=>{ let at=0; l.keyframes.forEach(k=>{ k.start=at; at+=k.length; }); total=Math.max(total, at); });
    const syms=[], frames=[], lays=[], boxes={}, raw={}, top=[]; for(let f=0;f<total;f++){ frames.push([]); lays.push([]); top.push(null); }
    move.layers.forEach(l=>l.keyframes.forEach((k, i)=>{
      if(!k.symbol) return; const tween=edTweens(l, i); let held=-1;
      for(let f=k.start;f<k.start+k.length;f++){
        const y=tween?edSymAt(l, f):k.symbol;
        if(l.type==="IMAGE"){ if(l.hidden||!y.imageAsset) return;
          if(held<0||(y!==k.symbol&&(f-k.start)%edTweenStep(k)===0)){ syms.push({ img:y.imageAsset, x:y.x||0, y:y.y||0, sx:y.scaleX==null?1:y.scaleX, sy:y.scaleY==null?1:y.scaleY, rot:y.rotation||0, alpha:y.alpha==null?1:y.alpha }); held=syms.length-1; }
          frames[f].push(held); lays[f].push(l.id); }
        else if(l.type==="COLLISION_BOX"&&l.kind){
          const key=trailBoxKey(l.kind), c=edCorners(y), r={ x:y.x||0, y:y.y||0, width:y.scaleX||0, height:y.scaleY||0, pivotX:y.pivotX||0, pivotY:y.pivotY||0, rotation:y.rotation||0 };
          if(!boxes[key]){ boxes[key]=[]; raw[key]=[]; for(let g=0;g<total;g++){ boxes[key].push(null); raw[key].push(null); } }
          boxes[key][f]=c; raw[key][f]=r; if(l.kind==="HURT_BOX"){ const t=Math.min.apply(null, c.map(p=>p[1])); top[f]=top[f]==null?t:Math.min(top[f], t); } }
        else return;
      }
    }));
    move.total=total; move.syms=syms; move.frames=frames; move.lays=lays; move.boxes=boxes; move.raw=raw; move.hurtTop=top; move.changed=true;
  }
  // every place in an animation's layers that is the thing with this id (a symbol can be shown by several keyframes)
  function edFind(move, list, id){
    const out=[]; (move.layers||[]).forEach(l=>{ if(list==="layers"&&l.id===id) out.push(l);
      l.keyframes.forEach(k=>{ if(list==="keyframes"&&k.id===id) out.push(k); if(list==="symbols"&&k.symbol&&k.symbol.$id===id) out.push(k.symbol); }); });
    return out;
  }
  // a change: made on the page at once, kept as an unsaved edit, and written into the entity on Save
  // the game reads a box layer by its name as well as its kind (a custom box B layer is one named customboxb...), so a box layer keeps that start, and so do an autolink point and a custom box's
  function edBoxPrefix(l){ return l&&l.kind&&!ED_OWN_BOXES[l.kind]&&(l.type==="COLLISION_BOX"||(l.type==="POINT"&&ED_LINK_POINTS.includes(l.kind)))?l.kind==="CAMERA_ANCHOR_BOX"?"Camera Anchor Box":String(l.kind).toLowerCase().replace(/_/g, ""):""; }
  function edBoxName(l, name){ const p=edBoxPrefix(l); return !p||name.indexOf(p)===0?name:p+" "+name; }
  // a keyframe's symbol, made its own: one other keyframes show too is copied first, under an id of its own
  function edOwnSym(now, s){
    const uses=now.move.symbolUses||(now.move.symbolUses={}), n=Math.max(uses[s.$id]||1, edFind(now.move, "symbols", s.$id).length);
    if(n<=1) return s.$id;
    edTouch(now); uses[s.$id]=n-1; s.$id=edUid(); uses[s.$id]=1; return s.$id;
  }
  function edKeySym(kid){ const now=trailNow(); let out=null; ((now&&now.move&&now.move.layers)||[]).forEach(l=>l.keyframes.forEach(k=>{ if(k.id===kid&&k.symbol) out=k.symbol; })); return out; }
  function edSet(list, id, fields, quiet, at){ if(TRAIL.over) return;
    const now=at||trailNow(); if(!now||!now.move||!edPut(now, list, id, fields)) return;
    edRebuild(now.move); if(quiet){ trailStage(); return; }
    TRAIL.sims={}; trailDraw();
  }
  function edPut(now, list, id, fields){      // the change itself, with nothing worked out again after it
    if(list==="symbols"&&id&&typeof id==="object") id=edOwnSym(now, id);
    const move=now.move, hit=edFind(move, list, id); if(!hit.length) return false;
    if(list==="layers"&&typeof fields.name==="string") fields=Object.assign({}, fields, { name:edBoxName(hit[0], fields.name) });
    Object.keys(fields).forEach(field=>{
      const key=move.entity+"|"+list+"|"+id+"|"+field, was=ED.ops[key]?ED.ops[key].was:hit[0][field], value=fields[field];
      hit.forEach(o=>{ o[field]=value; });
      if(value===was) delete ED.ops[key]; else ED.ops[key]={ entity:move.entity, list:list, id:id, field:field, value:value, was:was, move:now.name, clash:(ED.ops[key]||{}).clash };
    });
    return true;
  }
  // unsaved changes go back onto what was just read (a reload, or an animation opened for the first time)
  // (`saved`: the ones a save just wrote. a field that is neither what it was nor what it is changed to was changed by
  // something else, and the save asks before going over it. an animation in `shapes` is saved whole, and asked about as one)
  function edReapply(data, saved, shapes){
    const whole=Object.keys(shapes||{}).map(k=>shapes[k].move), json=v=>JSON.stringify(v===undefined?null:v);
    Object.keys(ED.ops).forEach(k=>{ const o=ED.ops[k], move=data.moves[o.move]; if(!move) return; const hit=edFind(move, o.list, o.id); if(!hit.length) return;
      const at=hit[0][o.field]; if(!(saved&&saved[k])&&json(at)!==json(o.was)&&json(at)!==json(o.value)){ if(whole.indexOf(o.move)<0) o.clash=true; o.was=at; }
      hit.forEach(x=>{ x[o.field]=o.value; }); move.stale=true; });
    Object.keys(data.moves).forEach(n=>{ if(data.moves[n].stale){ delete data.moves[n].stale; edRebuild(data.moves[n]); } });
  }
  function edSelect(sel){ ED.sel=sel; if(sel&&sel.kind==="trail"){ ED.keys={}; ED.part=null; } if(ED.laysFor!==(sel&&sel.id)) ED.lays=null; ED.laysFor=null; { const now=trailNow(), l=sel&&sel.kind==="layer"&&now&&now.move&&edLayerOf(now, sel.id); if(l&&l.type==="IMAGE") ED.picLayer=l.id; } if(sel&&sel.kind==="trail"&&sel.entry!==TRAIL.entry){ trailPick(sel.entry, sel.boxes); return; } trailVars(); trailLanes(); trailStage(); }
  // the trails of the open animation, each with the box kinds it reads as its text now says
  function edTrails(now){ return trailsOn(now.name); }
  // the box layers in a trail's group, by layer id to the trail's entry: of a kind a trail here reads that nothing else on the
  // entity uses. only these are drawn as a trail's (with the path the box went); every other box is drawn as a box
  function trailUnder(now){ const move=now&&now.move, under={}; if(!move) return under; const taken=trailBoxesTaken(move.entity), layers=move.layers||[];
    edTrails(now).forEach(t=>layers.forEach(l=>{ if(l.type==="COLLISION_BOX"&&l.kind&&under[l.id]===undefined){ const key=trailBoxKey(l.kind); if(!taken[key]&&(key===t.live.front||key===t.live.back)) under[l.id]=t.i; } }));
    return under; }
  function trailGroupKinds(now){ const move=now&&now.move, under=trailUnder(now), kinds=[]; if(!move) return kinds;
    (move.layers||[]).forEach(l=>{ if(under[l.id]===undefined) return; const k=trailBoxKey(l.kind); if(kinds.indexOf(k)<0&&move.boxes&&move.boxes[k]) kinds.push(k); }); return kinds; }
  function trailsOn(name){ const d=TRAIL.data; return (d.entries||[]).map((e,i)=>({ i:i, e:e })).filter(t=>t.e.move===name&&!entryGone(t.i)).map(t=>{
    const text=TRAIL.edits["entry:"+t.i]!==undefined?TRAIL.edits["entry:"+t.i]:t.e.text; return { i:t.i, e:t.e, text:text, live:trailBoxesOf(text) }; }); }
  function trailLanes(){
    const d=TRAIL.data, box=$("trail-lanes"), now=trailNow(); if(!box) return; document.querySelectorAll("[data-edit]").forEach(b=>{ b.disabled=!!TRAIL.over; }); if(TRAIL.view){ TRAIL.seqOff=0; fileLanes(box); return; } if(d&&TRAIL.over){ overLanes(box); return; } if(!d||!now||!now.move){ box.innerHTML=""; TRAIL.lanesN=-1; return; }
    const move=now.move, layers=move.layers||[], N=Math.max(TRAIL.most, move.total, 1), at=f=>"calc(var(--cw) * "+f+")", f0=Math.min(TRAIL.frame, move.total)-1; box.style.setProperty("--n", N);
    const esc=t=>trailEsc(t).replace(/"/g,"&quot;").replace(/'/g,"&#39;");
    const runs=on=>{ const out=[]; let from=-1; for(let f=0;f<=N;f++){ const is=f<N&&on(f); if(is&&from<0) from=f; if(!is&&from>=0){ out.push([from, f-from]); from=-1; } } return out; };
    const blocks=(list, color, alpha)=>list.map(r=>"<div class='tv-blk' style='left:"+at(r[0])+";width:"+at(r[1])+";background:"+color+";opacity:"+alpha+";'></div>").join("");
    const ic=(name, act, title, cls)=>"<button class='tv-ic "+(cls||"")+"' onclick=\""+act+"\" title=\""+title+"\">"+TRAIL_ICONS[name]+"</button>";
    let ticks=""; for(let f=1;f<=N;f++){ if(f===1||f%5===0) ticks+="<span"+(f>1&&f%10?" class='x'":"")+" style='left:"+at(f-0.5)+";'>"+f+"</span>"; }
    // (animations picked together sit side by side, each under its tab: the one the playhead is in shows its layers, at its place)
    const seq=seqList(), si=seq.indexOf(now.name), inSeq=seq.length>1&&si>=0, lens=seq.map(k=>k===now.name?N:seqLen(k)), off=inSeq?lens.slice(0, si).reduce((a, b)=>a+b, 0):0;
    TRAIL.seqOff=off; if(inSeq) box.style.setProperty("--n", lens.reduce((a, b)=>a+b, 0));
    let h=inSeq?seqTabsHtml(seq, lens, now.name, at, esc):"";
    h+="<div class='tv-lane tv-rule' style='height:16px;'><div class='hd'></div><div class='tv-ruler'>"+ticks+"</div></div>";
    ED.clips=sndClips(move);
    // which layers a trail reads: they go under its folder
    const trails=edTrails(now), under=trailUnder(now);
    const part=edPart(now), picks=edPicks(), picked=edLaysPicked(now), layerRow=(l, child, fold)=>{
      const hue=edHue(l), sel=ED.sel&&ED.sel.kind==="layer"&&ED.sel.id===l.id, also=picked.includes(l.id);
      const keys=l.keyframes.map((k, i)=>{ const blank=!k.symbol&&!k.name&&!k.code, on=sel&&f0>=k.start&&f0<k.start+k.length, tween=edTweens(l, i), one=part&&part.key===k;
        return "<div class='tv-key"+(blank?" blank":"")+(tween?" tween":"")+(k.length<2?" one":"")+(on&&!one?" sel":"")+(picks[k.id]&&!one?" picked":"")+(l.type==="FRAME_SCRIPT"&&sndOf(k.code, l).length?" snd":"")+"' data-ctx='key' data-key='"+esc(k.id)+"' style='left:"+at(k.start)+";width:"+at(k.length)+";"+(blank?"":"background:rgba("+hue+","+(l.hidden?0.25:0.75)+");")+"'>"+(tween?"<i></i>":"")+(one?"<u style='left:"+at(part.f)+";'></u>":"")+(l.type==="LABEL"&&k.name?"<span class='tv-lbl'>"+trailEsc(k.name)+"</span>":"")+"</div>"; }).join("");
      const kids=fold?edMaskKids(move, l).length:0;
      return "<div class='tv-lane"+(child===true?" child":"")+(also?" sel":"")+(fold?" mask":child==="mask"?" masked":"")+"' data-ctx='layer' data-layer='"+esc(l.id)+"'><div class='hd'>"
        +ic(l.hidden?"eyeoff":"eye", "edSet('layers',"+jsArg(l.id)+",{hidden:"+(!l.hidden)+"})", l.hidden?"Show this layer":"Hide this layer", l.hidden?"set":"dim")
        +ic("lock", "edSet('layers',"+jsArg(l.id)+",{locked:"+(!l.locked)+"})", l.locked?"Unlock this layer":"Lock this layer", l.locked?"set":"dim")
        +(fold?"<button class='tv-ic fold"+(kids?"":" dim")+"' style='color:rgb("+hue+");' onclick=\"ED.open['mask:'+"+jsArg(l.id)+"]="+(fold==="open"?"false":"true")+";trailLanes()\" title=\""+(fold==="open"?"Hide Layers":"Show Layers")+"\">"+TRAIL_ICONS[fold==="open"?"down":"right"]+"</button>":"<span class='dot' style='background:rgb("+hue+");'></span>")+"<span class='nm' title='"+esc(l.type+(l.kind?" · "+l.kind:""))+"'>"+trailEsc(l.name||l.type)+"</span></div><div class='tv-track'>"+keys+"</div></div>"
        +(l.type==="FRAME_SCRIPT"?sndRowHtml(l, at, esc, ic):"");
    };
    trails.forEach(t=>{
      const kids=layers.filter(l=>under[l.id]===t.i), open=!!ED.open[t.i], says=trailFields(t.text), get=k=>{ const p=says.find(x=>x[0]===k); return p?p[1]:null; };
      const span=(get("frames")||"").replace(/[\[\]\s]/g,"").split(",").map(Number), from=span.length===2&&span[0]>0?span[0]:1, to=span.length===2&&span[1]>0?span[1]:move.total;
      const draws=runs(f=>f+1>=from&&f+1<=to&&[t.live.front, t.live.back].some(k=>k&&move.boxes[k]&&move.boxes[k][f])), last=draws.length?draws[draws.length-1]:null;
      const fade=last?[[last[0]+last[1], Math.min(6, N-last[0]-last[1])]]:[], own=edTrailLays(now, t.i), sel=(ED.sel&&ED.sel.kind==="trail"&&now.entry&&t.i===TRAIL.entry)||(own.length&&own.every(l=>picked.includes(l.id)));
      h+="<div class='tv-lane pick"+(sel?" sel":"")+"' data-ctx='trail' data-trail='"+t.i+"'><div class='hd'>"
        +ic(open?"down":"right", "ED.open["+t.i+"]=!ED.open["+t.i+"];trailLanes()", open?"Hide Boxes":"Show Boxes", kids.length?"":"dim")
        +ic(TRAIL.run?"eye":"eyeoff", "trailEye('trail')", "Toggle Trail", TRAIL.run?"dim":"set")
        +"<span class='dot' style='background:var(--clay);border-radius:50%;'></span><span class='nm' onclick=\"edTrailPick("+t.i+",event.metaKey||event.ctrlKey||event.shiftKey)\" title='Trail Layer'>"
        +"Trail · "+trailEsc(String(trkModeOf(t.text)||"trail").replace(/_/g," ").toLowerCase())+"</span>"+(trailWhy(t.i)?ic("warn", "edSelect({kind:'trail',entry:"+t.i+"})", "Trail Problem", "wrong"):"")+"</div><div class='tv-track'>"+blocks(draws, "var(--clay)", 1)+blocks(fade, "var(--clay)", 0.35)+"</div></div>";
      if(open) kids.forEach(l=>{ h+=layerRow(l, true); });
    });
    // (a mask heads its group: the layers it masks go under it, shown or folded away)
    layers.forEach(l=>{ if(under[l.id]!==undefined||edMaskIn(move, l)) return; const mask=edMaskOf(l)==="mask", open=mask&&ED.open["mask:"+l.id]!==false;
      h+=layerRow(l, false, mask?(open?"open":"shut"):null); if(open) edMaskKids(move, l).forEach(k=>{ if(under[k.id]===undefined) h+=layerRow(k, "mask"); }); });
    if(inSeq) h=h.replace(/class='tv-(track|ruler)'/g, "class='tv-$1' style='margin-left:"+at(off)+";width:"+at(N)+";'");
    // (the rebuild keeps where the lanes were scrolled: emptied for a moment, the box would go back to its top)
    // (another animation, or the entity's timeline before, starts at its first frame)
    const same=box._view===TRAIL.anim, sy=same?box.scrollTop:0, sx=same?box.scrollLeft:0; box._view=TRAIL.anim; box.innerHTML=h+"<div id='trail-head' class='tv-head'></div>"; box.scrollTop=sy; box.scrollLeft=sx; box._sl=sx; sndLaneDraw(); if(inSeq) seqTabsWire(box);
    // (the edge of a keyframe under the pointer shows it can be dragged)
    if(!box._edgeOn){ box._edgeOn=true; box.addEventListener("pointermove", e=>{ if(e.pointerType==="touch"||e.buttons) return; const el=e.target.closest(".tv-key"), side=el&&edEdgeAt(el, e.clientX);
      box.querySelectorAll(".edge-l,.edge-r").forEach(q=>{ if(q!==el||!side||!q.classList.contains("edge-"+side)) q.classList.remove("edge-l", "edge-r"); }); if(side) el.classList.add("edge-"+side); }, { passive:true });
      box.addEventListener("pointerleave", ()=>box.querySelectorAll(".edge-l,.edge-r").forEach(q=>q.classList.remove("edge-l", "edge-r"))); }
    // a press on a lane's frames goes to that frame and picks what is there; dragging on scrubs
    box.onpointerdown=laneTouch(box, e=>{
      if(e.button!==0||(APP_MAC&&e.ctrlKey)) return; const clip=e.target.closest(".snd-clip"); if(clip){ sndClipDown(e, clip, box, N); return; } ED.sndSel=null;
      const lane=e.target.closest(".tv-lane"), track=lane&&lane.querySelector(".tv-track, .tv-ruler"); if(!track) return;
      const live=$("trail-lanes"), rows=()=>Array.from(live.querySelectorAll(".tv-lane[data-layer]")), att=r=>{ const n=r&&r.nextElementSibling; return n&&n.dataset.sndOf===r.dataset.layer?n:null; }, rowAt=y=>{ const R=rows(); let best=R[0]||null; R.forEach(r=>{ if(y>=r.getBoundingClientRect().top) best=r; }); return best; };
      if(e.target.closest(".hd")){      // a layer's name: a press picks the layer and its keyframes; dragged up or down, the layer goes there
        if(!lane.dataset.layer||e.target.closest(".tv-ic")) return; const id=lane.dataset.layer, add=e.metaKey||e.ctrlKey, range=e.shiftKey; let lifted=false;
        // (dragged, the layer rides in a drop of glass and the others part to make room where it would go. a layer picked
        // with others takes them along, in their order, as one block)
        const R0=rows(), me=R0.find(r=>r.dataset.layer===id), at0=R0.map(r=>{ const b=r.getBoundingClientRect(), a=att(r); return { id:r.dataset.layer, top:b.top, h:b.height+(a?a.getBoundingClientRect().height:0) }; }), sc0=live.scrollTop;
        const was=edLaysPicked(trailNow()), pick0=!add&&!range&&was.includes(id)?was:[id], mv=trailNow().move, pick=pick0.concat(...pick0.map(q=>{ const m=edLayer(mv, q); return m&&edMaskOf(m)==="mask"?edMaskKids(mv, m).map(k=>k.id).filter(k=>!pick0.includes(k)):[]; })), grp=at0.filter(t=>pick.includes(t.id)), H=grp.reduce((s, t)=>s+t.h, 0);
        const part=pl=>{ R0.forEach(r=>{ const t=at0.find(q=>q.id===r.dataset.layer), a=att(r); r.style.transform=pl&&!pick.includes(t.id)?"translateY("+(pl[t.id]-t.top)+"px)":""; if(a) a.style.transform=r.style.transform; }); };
        window.addEventListener("pointerup", ev=>{ if(!lifted) edLayerPick(id, add||ev.metaKey||ev.ctrlKey, range||ev.shiftKey); }, { once:true });
        lqPress(e, ev=>{ if(!me||!grp.length) return null; lifted=true; live.classList.add("lq-parting");
          // (the whole layer goes, its name and its frames: a picture of each row as much of it as shows, its name kept at the
          // left where it sticks, stacked and carried up and down the lanes)
          const vb=live.getBoundingClientRect(), rr=me.getBoundingClientRect(), view={ left:Math.max(vb.left, rr.left), top:grp[0].top, width:Math.min(vb.right, rr.right)-Math.max(vb.left, rr.left), height:H };
          // (outside the timeline the copy keeps its sizes: the lanes' class and their --tz and --cw, and the name's own background)
          const pic=document.createElement("div"), lc=getComputedStyle(live); pic.className=live.className.replace("lq-parting", "");
          pic.style.cssText="position:absolute;overflow:hidden;padding:0;margin:0;width:"+view.width+"px;height:"+view.height+"px;--tz:"+lc.getPropertyValue("--tz")+";--cw:"+lc.getPropertyValue("--cw")+";";
          let y0=0; grp.forEach(t=>{ const src=R0.find(r=>r.dataset.layer===t.id), row=src.cloneNode(true);
            row.classList.remove("lq-lifted"); row.style.cssText="position:absolute;top:"+y0+"px;margin:0;transform:none;left:"+(rr.left-view.left)+"px;width:"+rr.width+"px;";
            const hd=row.querySelector(".hd"), hd0=src.querySelector(".hd"); if(hd) hd.style.cssText+="position:relative;left:"+(view.left-rr.left)+"px;background:"+getComputedStyle(hd0).backgroundColor+";"; pic.appendChild(row);
            const a=att(src); if(a){ const ar=a.cloneNode(true), ahd=ar.querySelector(".hd"); ar.style.cssText="position:absolute;top:"+(y0+src.getBoundingClientRect().height)+"px;margin:0;transform:none;left:"+(rr.left-view.left)+"px;width:"+rr.width+"px;";
              if(ahd) ahd.style.cssText+="position:relative;left:"+(view.left-rr.left)+"px;background:"+getComputedStyle(a.querySelector(".hd")).backgroundColor+";"; pic.appendChild(ar); }
            y0+=t.h; });
          return lqLift(me, ev, { ghost:pic, rect:view, r:6,
            find:()=>{ const out=[]; rows().filter(r=>pick.includes(r.dataset.layer)).forEach(r=>{ out.push(r); const a=att(r); if(a) out.push(a); }); return out; },
            stale:()=>[live.getBoundingClientRect()],
            aim:(x, y, L)=>{ const b=live.getBoundingClientRect(), dy=live.scrollTop-sc0; if(x<b.left-60||x>b.right+60||y<b.top-40||y>b.bottom+40){ part(null); return null; }
              const others=at0.filter(t=>!pick.includes(t.id)); let i=others.findIndex(t=>y+dy<t.top+t.h/2); if(i<0) i=others.length;
              const pl={}; let top=at0[0].top; others.slice(0, i).forEach(t=>{ pl[t.id]=top; top+=t.h; }); const at=top; grp.forEach(t=>{ pl[t.id]=top; top+=t.h; }); others.slice(i).forEach(t=>{ pl[t.id]=top; top+=t.h; }); part(pl);
              L.place=others.length?(i<others.length?{ by:others[i].id, after:false }:{ by:others[others.length-1].id, after:true }):null;
              return { rect:()=>({ left:view.left, top:at-(live.scrollTop-sc0), width:view.width, height:H }), k:38 }; },
            clamp:(tx, ty)=>[view.left, ty],
            drop:(t, L)=>{ live.classList.remove("lq-parting"); part(null); const p=L.place; ED.laysFor=id; ED.sel={ kind:"layer", id:id }; if(!p||!edLayersPlace(pick, p.by, p.after)) trailLanes(); else { trailVars(); trailLanes(); histMark(); } },
            back:()=>{ live.classList.remove("lq-parting"); part(null); } }); });
        return;
      }
      const to=ev=>{ const r=(box.querySelector(".tv-track")||track).getBoundingClientRect(); return 1+Math.floor(Math.max(0, Math.min(0.9999, (ev.clientX-r.left)/r.width))*N); };
      const joins=e.metaKey||e.ctrlKey||e.shiftKey; if(joins&&edTrailOn()!==null&&!Object.keys(ED.keys||{}).length) edKeysOr(trailNow()).forEach(x=>{ ED.keys=ED.keys||{}; ED.keys[x.key.id]=1; });      // (the selected trail's boxes stay with what is added)
      TRAIL.frame=Math.max(1, Math.min(TRAIL.most||1, to(e)));
      let dragKey=null, settle=null, edge=null, sizing=null; const n0=to(e), lid0=lane.dataset.layer||null, adding=joins;
      { const key=e.target.closest(".tv-key"), id=key&&lane.dataset.layer?key.dataset.key:null, lid=lane.dataset.layer, was=!!(id&&ED.keys&&ED.keys[id]), anchor=ED.keyAnchor; ED.keys=ED.keys||{};
        // a press picks the one frame, a second one straight after it the whole keyframe
        const kf=id&&edKeyAt(edLayer(trailNow().move, lid), n0-1), tap=ED.tap, twice=!!(id&&!adding&&tap&&tap.key===id&&e.timeStamp-tap.at<450&&Math.abs(e.clientX-tap.x)<6), frame=()=>{ ED.keys={}; ED.keys[id]=1; ED.part=kf?{ key:id, f:n0-1-kf.start }:null; };
        ED.tap=id&&!adding&&!twice?{ key:id, at:e.timeStamp, x:e.clientX }:null; if(id&&!adding) edge=edEdgeAt(key, e.clientX, e.pointerType==="touch");
        // which keyframes are picked: this one; with cmd held this one too (or no longer); with shift held every one from the last picked on this lane to this one. a press on one already picked keeps them, to drag, and picks its frame if let go there
        if(id&&e.shiftKey&&anchor&&anchor.layer===lid){ const K=(edLayer(trailNow().move, lid)||{ keyframes:[] }).keyframes, a=K.findIndex(q=>q.id===anchor.id), b=K.findIndex(q=>q.id===id); if(a>=0&&b>=0){ ED.keys={}; for(let i=Math.min(a, b);i<=Math.max(a, b);i++) ED.keys[K[i].id]=1; } }
        else if(id&&(e.metaKey||e.ctrlKey||e.shiftKey)){ if(was) delete ED.keys[id]; else ED.keys[id]=1; ED.keyAnchor={ layer:lid, id:id }; }
        else if(id){ dragKey=id; if(twice){ ED.keys={}; ED.keys[id]=1; ED.part=null; } else if(!was||edPart(trailNow())) frame(); else settle=frame; ED.keyAnchor={ layer:lid, id:id }; }
        else if(adding&&lane.dataset.trail!==undefined){ const ks=edTrailKeys(trailNow(), +lane.dataset.trail, n0-1), all=ks.every(x=>ED.keys[x.key.id]); ks.forEach(x=>{ if(all) delete ED.keys[x.key.id]; else ED.keys[x.key.id]=1; }); }
        else ED.keys={}; }
      const base=Object.assign({}, ED.keys);
      if(lane.dataset.layer||lane.dataset.trail!==undefined) ED.lays=null;
      if(lane.dataset.layer) ED.sel={ kind:"layer", id:lane.dataset.layer }; else if(lane.dataset.trail!==undefined) ED.sel={ kind:"trail", entry:+lane.dataset.trail, boxes:true };
      if(ED.sel&&ED.sel.kind==="trail"&&ED.sel.entry!==TRAIL.entry){ const keep=TRAIL.frame; trailPick(ED.sel.entry, true); trailSeek(keep); } else { trailVars(); trailLanes(); trailStage(); }
      // (a press on a layer's frames goes to that frame; on a frame script layer, the script shown is that layer's there)
      if(lid0&&!adding){ const now=trailNow(), l=edLayer(now.move, lid0), n=to(e), k=l&&l.type==="FRAME_SCRIPT"&&l.keyframes.find(q=>n-1>=q.start&&n-1<q.start+q.length);
        if(k){ TRAIL.code="frame:"+now.name+"|"+l.id+"|"+k.id; TRAIL.codeAuto=null; trailCodeFill(); } if(n!==TRAIL.frame) trailSeek(Math.min(n, TRAIL.most||n)); }
      let swept=false, keyLift=null;
      // (scrubbing puts the playhead on the frame under the pointer; the lanes only scroll once it reaches their edge)
      const scrub=!lid0&&!dragKey;
      if(scrub) TRAIL.scrubbing=true;
      try{ live.setPointerCapture(e.pointerId); }catch(x){} live.onpointermove=ev=>{ const n=scrub?Math.max(1, Math.min(TRAIL.most||N, to(ev))):to(ev);
        if(sizing){ sizing.move(ev); return; }
        if(dragKey&&!keyLift&&Math.abs(ev.clientX-e.clientX)>4){ settle=null; ED.tap=null; if(edge){ sizing=edEdgeDrag(live, e, dragKey, edge, N); sizing.move(ev); return; }
          if(edPart(trailNow())){ ED.part=null; trailLanes(); } keyLift=keysLift(live, e, N); }
        if(keyLift){ lqLiftMove(keyLift, ev.clientX, ev.clientY); return; }
        if(dragKey) return;
        if(lid0){         // dragged across a layer's frames: every keyframe the sweep touches is picked, on every lane from the one pressed to the one the pointer is over
          const R=Array.from(live.querySelectorAll(".tv-lane[data-layer], .tv-lane[data-trail]")), a=R.findIndex(r=>r.dataset.layer===lid0); let b=0; R.forEach((r, i)=>{ if(ev.clientY>=r.getBoundingClientRect().top) b=i; }); if(a<0) return; if(!swept&&n===n0&&b===a) return; swept=true;
          const f1=Math.min(n0, n)-1, f2=Math.max(n0, n)-1, move=trailNow().move; ED.keys=adding?Object.assign({}, base):{};
          for(let i=Math.min(a, b);i<=Math.max(a, b);i++){ const ls=R[i].dataset.trail!==undefined?edTrailLays(trailNow(), +R[i].dataset.trail):[edLayer(move, R[i].dataset.layer)].filter(Boolean); ls.forEach(l=>l.keyframes.forEach(k=>{ if(k.start<=f2&&k.start+k.length-1>=f1) ED.keys[k.id]=1; })); }
          live.querySelectorAll(".tv-key").forEach(el=>el.classList.toggle("picked", !!ED.keys[el.dataset.key])); return; }
        if(n!==TRAIL.frame){ trailSeek(n); if(ED.sel&&ED.sel.kind==="layer") trailVars(); } };
      live.onpointerup=live.onpointercancel=ev=>{ live.onpointermove=null; TRAIL.scrubbing=false; if(sizing){ sizing.done(ev.type==="pointerup"); return; } if(settle&&ev.type==="pointerup"){ settle(); trailVars(); trailStage(); } if(keyLift){ if(ev.type!=="pointerup") keyLift.target=null; lqLiftLet(keyLift); } else { trailLanes(); if(swept){ trailVars(); trailStage(); } } };
    });
    TRAIL.lanesN=N; trailHead();
  }
  // the picked keyframes, on every lane, lifted as one and carried along the frames: they keep to their lanes and to whole
  // frames, the empty places they leave showing; let go, they land where they are and take the place of what is there
  function keysLift(live, e, N){
    const els=Array.from(live.querySelectorAll(".tv-key")).filter(el=>ED.keys&&ED.keys[el.dataset.key]&&!el.classList.contains("snd-clip")); if(!els.length) return null;
    const now=trailNow(), lock=els.some(el=>{ const ln=el.closest(".tv-lane"), l=ln&&edLayer(now.move, ln.dataset.layer); return !l||l.locked; }); if(lock) return null;
    const rs=els.map(el=>el.getBoundingClientRect()), box={ left:Math.min(...rs.map(r=>r.left)), top:Math.min(...rs.map(r=>r.top)), right:Math.max(...rs.map(r=>r.right)), bottom:Math.max(...rs.map(r=>r.bottom)) };
    box.width=box.right-box.left; box.height=box.bottom-box.top;
    const tr=live.querySelector(".tv-track").getBoundingClientRect(), cw=tr.width/Math.max(1, N), first=Math.min(...els.map(el=>{ const l=edLayer(now.move, el.closest(".tv-lane").dataset.layer), k=l&&l.keyframes.find(q=>q.id===el.dataset.key); return k?k.start:0; }));
    // (a picture of them as they lie, each where it is in the group)
    const pic=document.createElement("div"); pic.style.cssText="position:absolute;"; els.forEach((el, i)=>{ const c=el.cloneNode(true), r=rs[i]; c.classList.remove("lq-lifted"); c.style.position="absolute"; c.style.left=(r.left-box.left)+"px"; c.style.top=(r.top-box.top)+"px"; c.style.width=r.width+"px"; c.style.height=r.height+"px"; c.style.margin="0"; pic.appendChild(c); });
    const keyH=Math.min(...rs.map(r=>r.height)), at=L=>({ left:box.left+(L.by||0)*cw, top:box.top, width:box.width, height:box.height });
    return lqLift(els[0], e, { ghost:pic, rect:box, r:3, home:false, clear:true, thick:Math.max(2, Math.min(6, keyH*.2)), find:()=>els, stale:()=>[live.getBoundingClientRect()],
      clamp:(tx, ty, L)=>{ L.by=Math.max(-first, Math.round((tx+L.w*.02-box.left)/cw)); return [box.left+L.by*cw, box.top]; },
      aim:(x, y, L)=>({ rect:()=>at(L), k:0 }),
      drop:(t, L)=>{ if(!edKeysShift(L.by||0)) trailLanes(); } });
  }
  function trailHead(){             // the playhead on its frame, and the lanes scrolled so it shows
    const head=$("trail-head"), box=$("trail-lanes"); if(!head||!box) return; const at0=(TRAIL.seqOff||0)+TRAIL.frame-0.5;
    // (lanes not on screen yet have no width to measure or scroll by)
    if(!box.clientWidth){ head.style.setProperty("--at", at0); return; }
    // (nothing here reads the page back after the playhead moves, which would have it laid out again every frame of Play:
    // a frame's width, the lanes' width and their scroll are read once and kept, the scroll from its own event)
    if(head._cw===undefined){ head._cw=parseFloat(getComputedStyle(box).getPropertyValue("--cw"))||0; head._w=box.clientWidth; box._sl=box.scrollLeft;
      head._max=Math.max(0, box.scrollWidth-box.clientWidth);
      if(!box._slOn){ box._slOn=true; box.addEventListener("scroll", ()=>{ box._sl=box.scrollLeft; }, { passive:true }); } }
    const x=head._cw?200+head._cw*at0:head.offsetLeft, sl=box._sl||0, left=sl+200, right=sl+head._w;
    if(TRAIL.playing||TRAIL.scrubbing){
      // playing: once the playhead is most of the way across, the lanes slide under it at its own pace, and going
      // back to the start (a loop) eases there, so the view never jumps. scrubbing: the lanes ease along to keep it in sight
      const at=box._goal!=null?box._goal:sl, hold=TRAIL.playing?200+(head._w-200)*0.6:head._w-24;
      const to=x>at+hold?x-hold:x<at+(TRAIL.playing?202:204)?Math.max(0, x-(TRAIL.playing?220:204)):null;
      if(to!==null){ box._goal=Math.min(head._max, Math.max(0, to)); trailGlide(box); }
    } else {
      if(box._raf){ cancelAnimationFrame(box._raf); box._raf=0; box._goal=null; }
      const to=x<left+2?Math.max(0, x-220):x>right-2?x-head._w+40:null; if(to!==null){ box.scrollLeft=to; box._sl=to; }
    }
    head.style.setProperty("--at", at0);
  }
  // the lanes' scroll eased toward where it is going, a little of the way each frame
  function trailGlide(box){
    if(box._raf) return;
    const step=()=>{
      const g=box._goal, s=box._sl||0;
      if(g==null||Math.abs(g-s)<0.5||box._was===s){ if(g!=null){ box.scrollLeft=g; box._sl=g; } box._goal=null; box._raf=0; box._was=undefined; return; }
      box._was=s; const n=s+(g-s)*0.22; box.scrollLeft=n; box._sl=n; box._raf=requestAnimationFrame(step);
    };
    box._raf=requestAnimationFrame(step);
  }
  window.addEventListener("resize", ()=>{ const h=$("trail-head"); if(h) delete h._cw; });
  // ── ANIMATIONS TOGETHER. cmd- or shift-clicked in the list, animations join a sequence: side by side on the timeline, each
  // under a tab (dragged to reorder, x to take it out), played one after another. each stays its own animation: the one the
  // playhead is in is the one open, so every edit is made to it alone, exactly as when it is open by itself
  function seqList(){ const d=TRAIL.data; if(!d) return []; TRAIL.seq=(TRAIL.seq||[]).filter(k=>d.moves[k]||TRAIL.animAsked); return TRAIL.seq; }
  function seqLen(k){ const m=TRAIL.data&&TRAIL.data.moves[k]; return Math.max(1, m?m.total:1); }
  function seqName(k){ return String(k).split("::").pop(); }
  // a list item cmd-clicked: added to the sequence (the open animation first, when one starts), or taken out
  function seqToggle(stem, name){
    const d=TRAIL.data, now=trailNow(); if(!d) return; const key=stem===TRAIL.home?name:stem+"::"+name; let seq=(TRAIL.seq||[]).slice();
    if(!seq.length&&now&&now.name&&now.move) seq=[now.name];
    const i=seq.indexOf(key);
    if(i>=0){ seq.splice(i, 1); TRAIL.seq=seq.length>1?seq:[]; if(now&&now.name===key&&seq.length){ seqOpen(seq[Math.min(i, seq.length-1)], 1); return; } trailLibrary(); trailLanes(); trailHead(); return; }
    seq.push(key); TRAIL.seq=seq; edOpenAnim(stem, name); trailLibrary();
  }
  // the animation of the sequence to show, at its frame
  function seqOpen(key, frame){
    const p=String(key).split("::"), stem=p.length>1?p[0]:TRAIL.home, name=p.length>1?p.slice(1).join("::"):key;
    if(trailNow().name!==key) edOpenAnim(stem, name); TRAIL.frame=Math.max(1, frame||1); trailDraw(); trailLibrary(); trailLanes(); trailSeek(TRAIL.frame);
  }
  // the next one when the playhead runs off the end of one: false past the last
  function seqNext(){ const seq=seqList(), i=seq.indexOf(trailNow().name); if(seq.length<2||i<0) return null; return i+1<seq.length?seq[i+1]:false; }
  function seqTabsHtml(seq, lens, on, at, esc){
    let x=0; const tabs=seq.map((k, i)=>{ const left=x; x+=lens[i]; return "<div class='tv-seqtab"+(k===on?" on":"")+"' data-seq='"+esc(k)+"' style='left:"+at(left)+";width:"+at(lens[i])+";' title='"+esc(seqName(k))+"'><span class='nm'>"+trailEsc(seqName(k))+"</span>"
      +"<button class='dk-b dk-x' data-seqx='"+esc(k)+"' title='Remove'><svg viewBox='0 0 24 24' aria-hidden='true'><path d='M5 5l14 14M19 5L5 19'/></svg></button></div>"; }).join("");
    return "<div class='tv-lane tv-seqrow'><div class='hd'><span class='nm'>"+seq.length+" Animations</span></div><div class='tv-seqbar' style='width:"+at(x)+";'>"+tabs+"</div></div>";
  }
  // a tab pressed: its animation opens; dragged along, the tabs make room and it goes where it is let go; its x takes it out
  function seqTabsWire(box){
    const bar=box.querySelector(".tv-seqbar"); if(!bar) return;
    bar.onpointerdown=e=>{
      if(e.button!==0) return; e.stopPropagation(); const x=e.target.closest("[data-seqx]"); if(x){ e.preventDefault(); const k=x.dataset.seqx, p=k.split("::"); seqToggle(p.length>1?p[0]:TRAIL.home, p.length>1?p.slice(1).join("::"):k); return; }
      const tab=e.target.closest(".tv-seqtab"); if(!tab) return; e.preventDefault(); const key=tab.dataset.seq, tabs=Array.from(bar.querySelectorAll(".tv-seqtab")), rs=tabs.map(t=>t.getBoundingClientRect()), me=tabs.indexOf(tab);
      let moved=false, to=me; try{ bar.setPointerCapture(e.pointerId); }catch(q){}
      bar.onpointermove=ev=>{ const dx=ev.clientX-e.clientX; if(!moved&&Math.abs(dx)<5) return; moved=true; tab.classList.add("lift"); tab.style.transform="translateX("+dx+"px)";
        const mid=rs[me].left+rs[me].width/2+dx; to=0; rs.forEach((r, i)=>{ if(i!==me&&mid>r.left+r.width/2) to++; });
        tabs.forEach((t, i)=>{ if(i===me) return; const shift=me<to&&i>me&&i<=to?-rs[me].width:me>to&&i<me&&i>=to?rs[me].width:0; t.style.transform=shift?"translateX("+shift+"px)":""; }); };
      bar.onpointerup=bar.onpointercancel=ev=>{ bar.onpointermove=bar.onpointerup=bar.onpointercancel=null;
        if(!moved){ const r=rs[me], f=1+Math.floor(Math.max(0, Math.min(0.9999, (ev.clientX-r.left)/r.width))*seqLen(key)); seqOpen(key, f); return; }
        const seq=TRAIL.seq.slice(); seq.splice(me, 1); seq.splice(to, 0, key); TRAIL.seq=seq; trailLibrary(); trailLanes(); trailHead(); };
    };
  }
  // ── THE ENTITY'S TIMELINE. an entity opens on every animation it has, a frame each on one lane in the entity's own order,
  // each under its name. the playhead runs through them all: the stage shows the animation it is in, at that
  // frame, and the animations list lights that one. a name or a block clicked opens that animation to edit
  function overOf(stem){ const d=TRAIL.data, e=d&&(d.entities||[]).find(x=>x.file===stem); if(!e) return null; const names=e.animations||[], lens=names.map(()=>1);
    let at=0; const starts=lens.map(n=>{ const s=at; at+=n; return s; }); return { names:names, lens:lens, starts:starts, total:at }; }
  function overKey(stem, name){ return stem===TRAIL.home?name:stem+"::"+name; }
  // the entity's timeline, the playhead at the start of `name` (else where it was, else at the start)
  function overEnter(stem, name){
    const o=overOf(stem); if(!o||!o.names.length) return false; fileClose(); TRAIL.seq=[]; ED.sel=null; ED.keys={}; ED.lays=null; ED.sndSel=null; if(TRAIL.playing) trailPlay();
    const i=name!=null?o.names.indexOf(name):-1, was=TRAIL.over&&TRAIL.over.stem===stem?TRAIL.over.at:1;
    TRAIL.over={ stem:stem, at:i>=0?o.starts[i]+1:Math.min(was, o.total) }; TRAIL.lanesN=null; overShow(true); return true;
  }
  function overSeek(n, o){ o=o||TRAIL.over&&overOf(TRAIL.over.stem); if(!o) return; if(!o.names.length){ TRAIL.over=null; TRAIL.anim=null; return; } TRAIL.over.at=Math.max(1, Math.min(o.total, n)); overShow(false, o); }
  // the animation the playhead is in, on the stage at its frame (read from the project the first time)
  function overShow(fresh, o){
    o=o||overOf(TRAIL.over.stem); const d=TRAIL.data; let i=0; while(i+1<o.names.length&&o.starts[i+1]<TRAIL.over.at) i++;
    const key=overKey(TRAIL.over.stem, o.names[i]), was=TRAIL.anim; TRAIL.anim=key; TRAIL.frame=TRAIL.over.at-o.starts[i]; TRAIL.seqOff=o.starts[i];
    if(!d.moves[key]) animAsk(d, TRAIL.over.stem, o.names[i]);
    if(fresh||was!==key){ trailDraw(); trailLanes(); } else trailStage();
    trailHead(); peerSoon();
  }
  // a block or a name clicked: that animation, open to edit
  function overOpen(name){ const stem=TRAIL.over?TRAIL.over.stem:(TRAIL.entityOpen||TRAIL.home); TRAIL.over=null; TRAIL.seq=[]; edOpenAnim(stem, name); trailLibrary(); trailLanes(); }
  function overLanes(box){
    const o=overOf(TRAIL.over.stem); if(!o){ box.innerHTML=""; return; } const stem=TRAIL.over.stem, at=f=>"calc(var(--cw) * "+f+")", esc=t=>trailEsc(t).replace(/"/g,"&quot;").replace(/'/g,"&#39;");
    box.style.setProperty("--n", o.total); TRAIL.lanesN=TRAIL.most;
    const every=o.total>2000?50:o.total>400?10:5; let ticks=""; for(let f=1;f<=o.total;f++){ if(f===1||f%every===0) ticks+="<span"+(f>1&&f%(every*2)?" class='x'":"")+" style='left:"+at(f-0.5)+";'>"+f+"</span>"; }
    const blocks=o.names.map((n, i)=>"<div class='tv-key tv-anim"+(overKey(stem, n)===TRAIL.anim?" sel":"")+(o.lens[i]<2?" one":"")+"' data-over='"+i+"' title='"+esc(n)+"' style='left:"+at(o.starts[i])+";width:"+at(o.lens[i])+";'><span class='tv-lbl'>"+trailEsc(n)+"</span></div>").join("");
    const same=box._view==="over:"+stem, sy=same?box.scrollTop:0, sx=same?box.scrollLeft:0; box._view="over:"+stem;
    box.innerHTML="<div class='tv-lane tv-rule' style='height:16px;'><div class='hd'></div><div class='tv-ruler'>"+ticks+"</div></div>"
      +"<div class='tv-lane tv-over'><div class='hd'><span class='nm'>"+o.names.length+" Animations</span></div><div class='tv-track'>"+blocks+"</div></div><div id='trail-head' class='tv-head'></div>";
    box.scrollTop=sy; box.scrollLeft=sx; box._sl=sx;
    // (a press on the frames goes to that frame, dragging scrubs through the animations, and let go without moving the one pressed opens)
    box.onpointerdown=laneTouch(box, e=>{
      if(e.button!==0) return; const track=box.querySelector(".tv-over .tv-track")||box.querySelector(".tv-ruler"); if(!track||e.target.closest(".hd")) return; e.preventDefault();
      const r=track.getBoundingClientRect(), f=ev=>1+Math.floor(Math.max(0, ev.clientX-r.left)/(r.width/o.total)); TRAIL.scrubbing=true; overSeek(f(e)); const b=e.target.closest("[data-over]"); let moved=false;
      const mv=ev=>{ if(!moved&&Math.abs(ev.clientX-e.clientX)<4) return; moved=true; overSeek(f(ev)); }, up=()=>{ TRAIL.scrubbing=false; window.removeEventListener("pointermove", mv); window.removeEventListener("pointerup", up); if(b&&!moved) overOpen(o.names[+b.dataset.over]); };
      window.addEventListener("pointermove", mv); window.addEventListener("pointerup", up);
    });
    trailHead();
  }
  // batch edit across all unlocked selected keyframes; accepts exact numbers or += / -= offsets
  function edBatchSet(list, field, raw){
    const s=String(raw==null?"":raw).trim(); if(!s) return;
    const now=trailNow(), picked=edKeysOr(now).filter(x=>!x.layer.locked); if(!now||!now.move||!picked.length) return;
    const rel=/^([+-])=\s*(-?[\d.]+)$/.exec(s), num=rel?null:+s; if(!rel&&!Number.isFinite(num)) return;
    const delta=rel?(rel[1]==="-"?-1:1)*(+rel[2]):0; if(rel&&!Number.isFinite(delta)) return;
    let changed=false;
    picked.forEach(x=>{
      if(list==="keyframes"){
        if(field!=="length") return;
        const base=x.key.length||1, next=Math.max(1, Math.round(rel?base+delta:num));
        if(next!==x.key.length){ edSet("keyframes", x.key.id, { length:next }, true); changed=true; }
      } else if(list==="symbols"&&x.key.symbol&&typeof x.key.symbol[field]==="number"){
        const base=x.key.symbol[field], next=Math.round((rel?base+delta:num)*1000)/1000;
        if(next!==base){ edSet("symbols", x.key.symbol, { [field]:next }, true); changed=true; }
      }
    });
    if(!changed) return;
    edRebuild(now.move); TRAIL.sims={}; trailDraw(); trailVars(); trailLanes(); histMark();
  }
  // the properties of what is selected, as the file states them, each a field that can be changed
  function edProps(){
    const box=$("trail-vars"), now=trailNow(), move=now.move, l=edLayer(move, ED.sel.id); if(!l){ ED.sel=null; return trailVars(); }
    const f=Math.min(TRAIL.frame, move.total)-1, k=edKeyAt(l, f), y=k&&k.symbol, esc=t=>trailEsc(t).replace(/"/g,"&quot;");
    const row=(name, field, tip)=>"<tr class='own' title=\""+esc(tip||"")+"\"><td class='k'>"+name+"</td><td class='v'>"+field+"</td></tr>";
    const ph=dkCompactMode(), picked=edKeysOr(now).filter(x=>!x.layer.locked);
    if(Object.keys(edPicks()).length>1&&picked.length>1){
      const same=vals=>{ if(!vals.length) return null; const a=Math.round(vals[0]*1000)/1000; return vals.every(v=>Math.round(v*1000)/1000===a)?a:null; };
      const fields=["x","y","scaleX","scaleY","rotation","pivotX","pivotY","head","foot","hipWidth","hipXOffset","hipYOffset","alpha"];
      const len=same(picked.map(x=>x.key.length||1));
      let bh="<div class='tv-h'>Selected Keyframes ("+picked.length+")</div>";
      bh+="<div class='l-label'>Keyframes</div><table class='tv-vars'>"+row("length", "<input type='text' inputmode='numeric' value='"+(len===null?"":len)+"' placeholder='"+(len===null?"mixed":"")+"' onchange=\"edBatchSet('keyframes','length',this.value)\">")+"</table>";
      const syms=picked.map(x=>x.key.symbol).filter(Boolean);
      if(syms.length){
        let sr="";
        fields.forEach(n=>{
          const vals=syms.map(s=>s[n]).filter(v=>typeof v==="number"); if(!vals.length) return;
          const v=same(vals);
          sr+=row(n, "<input type='text' inputmode='decimal' value='"+(v===null?"":v)+"' placeholder='"+(v===null?"mixed":"")+"' onchange=\"edBatchSet('symbols','"+n+"',this.value)\">");
        });
        if(sr) bh+="<div class='l-label'>Symbols ("+syms.length+")</div><table class='tv-vars'>"+sr+"</table>";
      }
      box.innerHTML=bh; $("trail-info").style.display="none"; $("trail-ins-title").textContent="Batch Properties"; return;
    }
    let h="<div class='tv-h'>"+trailEsc(l.name||l.type)+"</div><div class='tv-sub'>"+trailEsc(String(l.type).replace(/_/g," ").toLowerCase())+(l.kind?" · "+trailEsc(edKindSay(l.kind, l.type).toLowerCase()):"")+"</div>";
    let lay="<div class='l-label'>Layer</div><table class='tv-vars'>"+row("name", "<input value=\""+esc(l.name||"")+"\" onchange=\"edSet('layers',"+jsArg(l.id)+",{name:this.value})\">")
      +row("hidden", "<select onchange=\"edSet('layers',"+jsArg(l.id)+",{hidden:this.value==='yes'})\"><option"+(l.hidden?" selected":"")+">yes</option><option"+(l.hidden?"":" selected")+">no</option></select>")
      +row("locked", "<select onchange=\"edSet('layers',"+jsArg(l.id)+",{locked:this.value==='yes'})\"><option"+(l.locked?" selected":"")+">yes</option><option"+(l.locked?"":" selected")+">no</option></select>")
      +(l.type==="IMAGE"&&edCan("masks")?row("mask", "<select onchange=\"edMaskRole("+jsArg(l.id)+",this.value)\"><option value=''"+(edMaskOf(l)?"":" selected")+">none</option><option value='mask'"+(edMaskOf(l)==="mask"?" selected":"")+">mask</option>"
        +(edMaskOf(l)&&edMaskOf(l)!=="mask"||edMaskUnder(move, l)?"<option value='masked'"+(edMaskOf(l)&&edMaskOf(l)!=="mask"?" selected":"")+">masked</option>":"")+"</select>"):"")+"</table>";
    if(!ph) h+=lay;      // (on a phone what the keyframe holds comes first, and the layer's own settings last)
    if(!k){ h+="<div class='l-label'>Keyframe</div><div class='tv-sub'>None on this frame</div>"; }
    else {
      const at0=h.length; h+="<div class='l-label'>Keyframe</div><table class='tv-vars'>"+row("frames", "<input value='"+(k.start+1)+" to "+(k.start+k.length)+"' disabled>")
        +row("length", "<input type='number' min='1' step='1' value='"+k.length+"' onchange=\"edSet('keyframes',"+jsArg(k.id)+",{length:Math.max(1,Math.round(+this.value||1))})\">")
        +(y?row("tween", "<select onchange=\"edTweenSet("+jsArg(k.id)+",this.value)\"><option value=''>none</option>"+ED_TWEENS.map(t=>"<option value='"+t+"'"+(k.tweened&&(k.tweenType||"LINEAR")===t?" selected":"")+">"+t.replace(/^EASE_/, "").replace(/_/g, " ").toLowerCase()+"</option>").join("")+"</select>")
          +(k.tweened?row("every", "<input type='number' min='1' step='1' value='"+edTweenStep(k)+"' onchange=\"edTweenStepSet("+jsArg(k.id)+",this.value)\">"):""):"")+"</table>";
      const at1=h.length; if(y&&l.type==="COLLISION_BODY"){
        const own=!l.locked&&edCan("collisionBody"), names={ hipWidth:"hip width", hipXOffset:"hip x", hipYOffset:"hip y" };
        h+="<div class='l-label'>Body</div><table class='tv-vars'>";
        ["head","foot","hipWidth","hipXOffset","hipYOffset"].forEach(n=>{ h+=row(names[n]||n, "<input type='number' step='0.5' value='"+(Math.round((typeof y[n]==="number"?y[n]:0)*1000)/1000)+"' "+(own?"":"disabled ")+"onchange=\"edSet('symbols',edKeySym("+jsArg(k.id)+"),{"+n+":+this.value||0})\">"); });
        h+="</table>";
      }
      else if(y){
        const names=l.type==="COLLISION_BOX"?{ scaleX:"width", scaleY:"height" }:{};
        h+="<div class='l-label'>"+(l.type==="IMAGE"?"Picture":l.type==="POINT"?"Point":l.type==="LINE_SEGMENT"?"Line":"Shape")+"</div><table class='tv-vars'>";
        if(l.type==="LINE_SEGMENT"){ const m=(y.pluginMetadata||{})["com.fraymakers.FraymakersMetadata"]||{}, off=l.locked?" disabled":"", pts=y.points||[], yn=(key)=>"<select"+off+" onchange=\"edLineMeta("+jsArg(k.id)+",'"+key+"',this.value==='yes')\"><option"+(m[key]?" selected":"")+">yes</option><option"+(m[key]?"":" selected")+">no</option></select>";
          h+=row("kind", "<select"+off+" onchange=\"edLineMeta("+jsArg(k.id)+",'structureType',this.value)\">"+["FLOOR","LEFT_WALL","RIGHT_WALL","CEILING"].map(t=>"<option value='"+t+"'"+(m.structureType===t?" selected":"")+">"+t.replace(/_/g, " ").toLowerCase()+"</option>").join("")+"</select>")
            +row("drop through", yn("dropThrough"))+row("left ledge", yn("leftLedge"))+row("right ledge", yn("rightLedge"))
            +row("points", "<input"+off+" value=\""+esc(pts.reduce((o, v, i)=>o+(i?(i%2?",":" "):"")+(Math.round(v*100)/100), ""))+"\" onchange=\"edLinePoints("+jsArg(k.id)+",this.value)\">"); }
        ["x","y","scaleX","scaleY","rotation","pivotX","pivotY","alpha"].forEach(n=>{ if(typeof y[n]==="number") h+=row(names[n]||n, "<input type='number' step='"+(n==="alpha"?0.05:n.indexOf("scale")===0&&l.type!=="COLLISION_BOX"?0.05:0.5)+"' value='"+(Math.round(y[n]*1000)/1000)+"' "+(l.locked?"disabled ":"")+"onchange=\"edSet('symbols',edKeySym("+jsArg(k.id)+"),{"+n+":+this.value||0})\">"); });
        h+="</table>";
      }
      if(y&&!l.locked&&dkCompactMode()&&typeof y.x==="number") h+=phNudgeHtml(k.id);
      const at2=h.length;
      if(l.kind==="HIT_BOX"&&l.index!=null){ const at=edHitFind(move, String(now.name).split("::").pop(), l);
        if(at&&at.root){ h+="<div class='l-label'>Hit</div>"; if(at.hit&&dkCompactMode()) h+=phDialHtml(l.id, (edHitStats(move, String(now.name).split("::").pop(), l)||{}).angle);
          if(!at.hit) h+="<div class='tv-row' style='margin:0 0 8px;'><button class='inj-act' onclick=\"edHitAdd("+jsArg(l.id)+")\">Add its stats</button></div>";
          else { const seen={}; h+="<table class='tv-vars'>"; at.hit.obj.fields.forEach(q=>{ seen[q.key]=1; const v=at.text.slice(q.vs, q.ve).trim(), num=/^-?[\d.]+$/.test(v);
              h+=row(trailEsc(q.key), "<input "+(num?"type='number' step='any' ":"")+"value=\""+esc(v)+"\" onchange=\"edHitSet("+jsArg(l.id)+","+jsArg(q.key)+",this.value)\">"); });
            ["damage","angle","baseKnockback","knockbackGrowth"].map(n=>at.names[n]||n).forEach(n=>{ if(!seen[n]) h+=row(n, "<input type='number' step='any' value='' onchange=\"edHitSet("+jsArg(l.id)+","+jsArg(n)+",this.value)\">"); }); h+="</table>"; } } }
      if(ph){ const at3=h.length; h=h.slice(0, at0)+h.slice(at2, at3)+h.slice(at1, at2)+h.slice(at0, at1); }      // (on a phone: the hit, then the shape, then the keyframe)
      if(l.type==="LABEL") h+="<div class='l-label'>Label</div><table class='tv-vars'>"+row("name", "<input value=\""+esc(k.name||"")+"\" "+(l.locked?"disabled ":"")+"onchange=\"edSet('keyframes',"+jsArg(k.id)+",{name:this.value})\">")+"</table>";
      else if(k.name) h+="<div class='l-label'>Label</div><div class='tv-pre'>"+trailEsc(k.name)+"</div>";
      if(l.type==="FRAME_SCRIPT") h+="<div class='tv-row' style='margin:8px 0 0;'><button class='inj-act' onclick=\"edOpenFrame("+jsArg(l.id)+","+jsArg(k.id)+")\">Edit script</button></div>";

    }
    if(ph) h+=lay; box.innerHTML=h; $("trail-info").style.display="none"; $("trail-ins-title").textContent="Properties";
  }
  // ── the stage, by hand: a press picks the box, point or picture under it; dragging one moves it
  // a collision body (the ECB): head and foot are heights above the origin on the line through it, the hips either side of it,
  // halfway between head and foot and moved down by hipYOffset (as the game places them)
  function edBodyPts(s){ const n=k=>typeof s[k]==="number"?Math.abs(s[k]):0, head=-n("head"), foot=-n("foot"), w=n("hipWidth"), hx=typeof s.hipXOffset==="number"?s.hipXOffset:0, hy=(head+foot)/2+(typeof s.hipYOffset==="number"?s.hipYOffset:0);
    return { head:[0, head], foot:[0, foot], l:[hx-w/2, hy], r:[hx+w/2, hy] }; }
  function edBodyOwn(l, k, f){ return l&&l.type==="COLLISION_BODY"&&!l.hidden&&!l.locked&&edCan("collisionBody")&&k&&k.symbol&&edSymAt(l, f)===k.symbol; }
  // the handle of the selected body under the pointer: its head, foot, or a hip
  function edBodyHandleAt(e){
    const g=TRAIL.geo, now=trailNow(), sel=ED.sel; if(!g||!now||!now.move||!sel||sel.kind!=="layer"||edGroup(now).length) return null; const l=edLayer(now.move, sel.id), f=Math.min(TRAIL.frame, now.move.total)-1, k=l&&edKeyAt(l, f);
    if(!edBodyOwn(l, k, f)) return null; const r=$("trail-stage").getBoundingClientRect(), P=edBodyPts(k.symbol);
    for(const which of ["head", "foot", "l", "r"]){ const q=P[which], x=r.left+g.ox+q[0]*g.Z, y=r.top+g.oy+q[1]*g.Z; if(Math.abs(e.clientX-x)<=7&&Math.abs(e.clientY-y)<=7) return { which:which, layer:l, key:k }; }
    return null;
  }
  // a handle dragged: the head and foot go up and down, a hip goes anywhere between them with the other hip held, and the hips
  // always keep either side of the line through the origin (a body with both on one side is not one FrayTools takes)
  function edBodyDown(e){
    const hit=edBodyHandleAt(e); if(!hit) return false; const s=hit.key.symbol, cv=$("trail-stage"), r=cv.getBoundingClientRect(), g=TRAIL.geo, rnd=v=>Math.round(v*100)/100; let moved=false; cv.setPointerCapture(e.pointerId);
    cv.onpointermove=ev=>{ const x=(ev.clientX-r.left-g.ox)/g.Z, y=(ev.clientY-r.top-g.oy)/g.Z, P=edBodyPts(s), up=-y; moved=true;
      if(hit.which==="head") edSet("symbols", s, { head:rnd(Math.max(up, -P.foot[1]+1)) }, true);
      else if(hit.which==="foot") edSet("symbols", s, { foot:rnd(Math.max(0, Math.min(up, -P.head[1]-1))) }, true);
      else { const left=hit.which==="l"?Math.min(x, -1):P.l[0], right=hit.which==="r"?Math.max(x, 1):P.r[0], hy=Math.max(P.head[1]+1, Math.min(P.foot[1]-1, y));
        edSet("symbols", s, { hipWidth:rnd(right-left), hipXOffset:rnd((left+right)/2), hipYOffset:rnd(hy-(P.head[1]+P.foot[1])/2) }, true); } };
    cv.onpointerup=cv.onpointercancel=()=>{ cv.onpointermove=null; if(moved){ TRAIL.sims={}; trailDraw(); trailVars(); } };
    return true;
  }
  function edStageHit(e){
    const g=TRAIL.geo, now=trailNow(); if(!g||!now||!now.move) return null; const r=$("trail-stage").getBoundingClientRect();
    const x=(e.clientX-r.left-g.ox)/g.Z, y=(e.clientY-r.top-g.oy)/g.Z, move=now.move, f=Math.min(TRAIL.frame, move.total)-1, layers=move.layers||[];
    const inside=(c)=>{ let on=false; for(let i=0,j=c.length-1;i<c.length;j=i++){ if((c[i][1]>y)!==(c[j][1]>y)&&x<(c[j][0]-c[i][0])*(y-c[i][1])/(c[j][1]-c[i][1])+c[i][0]) on=!on; } return on; };
    let best=null, area=1e18;
    layers.forEach(l=>{ if(l.hidden) return; const k=edKeyAt(l, f), s=k&&k.symbol&&edSymAt(l, f); if(!s) return;
      if(l.type==="LINE_SEGMENT"){ if(edLineNear(s.points, x, y)<(e.pointerType==="touch"?20:6)/g.Z){ best={ layer:l, key:k, at:[x,y] }; area=-1; } return; }      // (a line is thin: near it wins over any box it lies in)
      if(l.type==="COLLISION_BOX"){ const c=edCorners(s), a=Math.abs((s.scaleX||0)*(s.scaleY||0)); if(inside(c)&&a<area){ best={ layer:l, key:k, at:[x,y] }; area=a; } }
      else if(l.type==="COLLISION_BODY"){ const P=edBodyPts(s), c=[P.head, P.r, P.foot, P.l], a=(P.r[0]-P.l[0])*(P.foot[1]-P.head[1])/2; if(inside(c)&&a<area){ best={ layer:l, key:k, at:[x,y] }; area=a; } }
      else if(l.type==="POINT"&&Math.abs((s.x||0)-x)<6/g.Z+2&&Math.abs((s.y||0)-y)<6/g.Z+2){ best={ layer:l, key:k, at:[x,y] }; area=0; }
      else if(l.type==="IMAGE"&&!best){ const pc=edPicCorners(s);   // (a picture is picked only where no box is, and where it is drawn: turned and flipped as it is)
        if(pc&&inside(pc)) best={ layer:l, key:k, at:[x,y], picture:true }; } });
    return best||{ layer:null, key:null, at:[x,y] };
  }
  function edPicCorners(s){         // a picture's corners where the stage draws it: scaled, then turned about where it is placed
    const im=TRAIL.imgs[s.imageAsset]; if(!im||!im.naturalWidth) return null; const sx=s.scaleX==null?1:s.scaleX, sy=s.scaleY==null?1:s.scaleY, r=(s.rotation||0)*Math.PI/180, c=Math.cos(r), n=Math.sin(r), W=im.naturalWidth, H=im.naturalHeight;
    const at=(u, v)=>[(s.x||0)+u*sx*c-v*sy*n, (s.y||0)+u*sx*n+v*sy*c]; return [at(0, 0), at(W, 0), at(W, H), at(0, H)];
  }
  function edGrips(){               // the selected box's or picture's corners on this frame, where they are the file's own to drag
    const now=trailNow(), move=now&&now.move, l=move&&ED.sel&&ED.sel.kind==="layer"&&edLayer(move, ED.sel.id); if(!l||l.locked||l.hidden||edGroup(now).length) return null;
    const f=Math.min(TRAIL.frame, move.total)-1, k=edKeyAt(l, f), s=k&&k.symbol; if(!s||edSymAt(l, f)!==s) return null;
    const c=l.type==="COLLISION_BOX"?edCorners(s):l.type==="IMAGE"?edPicCorners(s):null; return c?{ layer:l, sym:s, corners:c }:null;
  }
  // a corner dragged sizes the thing while the corner across from it stays where it is. a box keeps its turn and its pivot's
  // place within it; a picture's scale follows the pointer (shift keeps its shape), and past the far corner it flips
  // the handles of what is selected: its four corners, a turn handle out past the middle of its top edge, and its pivot
  function edHandles(grips, Z){
    const c=grips.corners, s=grips.sym, box=grips.layer.type==="COLLISION_BOX", mid=[(c[0][0]+c[1][0])/2, (c[0][1]+c[1][1])/2], ctr=[(c[0][0]+c[2][0])/2, (c[0][1]+c[2][1])/2];
    const dx=mid[0]-ctr[0], dy=mid[1]-ctr[1], len=Math.hypot(dx, dy)||1, out=c.map((p, i)=>({ kind:"corner", i:i, p:p })); out.push({ kind:"turn", p:[mid[0]+dx/len*20/Z, mid[1]+dy/len*20/Z], from:mid });
    const r=(s.rotation||0)*Math.PI/180, co=Math.cos(r), si=Math.sin(r), sx=s.scaleX==null?1:s.scaleX, sy=s.scaleY==null?1:s.scaleY, px=(s.pivotX||0)*(box?1:sx), py=(s.pivotY||0)*(box?1:sy);
    out.push({ kind:"pivot", p:[(s.x||0)+px*co-py*si, (s.y||0)+px*si+py*co] }); return out;
  }
  function edHandleAt(e){
    const g=TRAIL.geo, grips=edGrips(); if(!g||!grips) return null; const r=$("trail-stage").getBoundingClientRect(), px=e.clientX-r.left, py=e.clientY-r.top;
    const reach=e.pointerType==="touch"?20:6; let h=null, best=1e9;      // (a fingertip is wider than a pointer: the nearest handle in its reach)
    edHandles(grips, g.Z).forEach(q=>{ const dx=Math.abs(g.ox+q.p[0]*g.Z-px), dy=Math.abs(g.oy+q.p[1]*g.Z-py); if(dx<=reach&&dy<=reach&&dx+dy<best){ best=dx+dy; h=q; } }); return h?{ h:h, grips:grips, r:r }:null;
  }
  // a corner dragged sizes the thing while the corner across from it stays where it is (a box keeps its turn and its
  // pivot's place within it; a picture's scale follows the pointer, shift keeps its shape, and past the far corner it flips).
  // the turn handle turns it (a box about its pivot, which stays where it is, a picture about its middle; shift goes by 15 degrees). the pivot dragged
  // moves the pivot alone: the thing stays where it is drawn
  function edSnapOn(){ const d=TRAIL.data, p=d&&d.projectFile&&projNow(d.projectFile); return !!(p&&p.snapToPixel); }
  function edGripDown(e){
    const hit=edHandleAt(e); if(!hit) return false; const g=TRAIL.geo, grips=hit.grips, r=hit.r, i=hit.h.i, kind=hit.h.kind;
    const s=grips.sym, box=grips.layer.type==="COLLISION_BOX", one=v=>v==null?1:v, was={ x:s.x||0, y:s.y||0, sx:box?(s.scaleX||0):one(s.scaleX), sy:box?(s.scaleY||0):one(s.scaleY), px:s.pivotX||0, py:s.pivotY||0, rot:s.rotation||0 };
    const rot=was.rot*Math.PI/180, c=Math.cos(rot), n=Math.sin(rot), im=!box&&TRAIL.imgs[s.imageAsset], W=im?im.naturalWidth:0, H=im?im.naturalHeight:0, rnd=(v, d)=>edSnapOn()&&(!d||d===100)?Math.round(v):Math.round(v*(d||100))/(d||100);
    const world=ev=>[(ev.clientX-r.left-g.ox)/g.Z, (ev.clientY-r.top-g.oy)/g.Z], hw=W*was.sx/2, hh=H*was.sy/2, mid=box?[was.x+was.px*c-was.py*n, was.y+was.px*n+was.py*c]:[was.x+hw*c-hh*n, was.y+hw*n+hh*c], w0=world(e), a0=Math.atan2(w0[1]-mid[1], w0[0]-mid[0]);
    const cv=$("trail-stage"); let moved=false; cv.setPointerCapture(e.pointerId);
    cv.onpointermove=ev=>{ const w=world(ev), wx=w[0], wy=w[1]; moved=true;
      if(kind==="turn"){
        let to=was.rot+(Math.atan2(wy-mid[1], wx-mid[0])-a0)*180/Math.PI; if(ev.shiftKey) to=Math.round(to/15)*15; to=rnd(((to%360)+360)%360);
        const q=to*Math.PI/180, c2=Math.cos(q), n2=Math.sin(q);
        if(box){ edSet("symbols", s, { rotation:to, x:rnd(mid[0]-(was.px*c2-was.py*n2)), y:rnd(mid[1]-(was.px*n2+was.py*c2)) }, true); return; }
        edSet("symbols", s, { rotation:to, x:rnd(mid[0]-(hw*c2-hh*n2)), y:rnd(mid[1]-(hw*n2+hh*c2)) }, true);
      } else if(kind==="pivot"){
        if(box){ const dx=wx-was.x, dy=wy-was.y; edSet("symbols", s, { pivotX:rnd(dx*c+dy*n), pivotY:rnd(-dx*n+dy*c) }, true); }
        else if(was.sx&&was.sy){ const dx=wx-was.x, dy=wy-was.y; edSet("symbols", s, { pivotX:rnd((dx*c+dy*n)/was.sx), pivotY:rnd((-dx*n+dy*c)/was.sy) }, true); }
      } else if(box){
        const lx=(wx-was.x)*c+(wy-was.y)*n, ly=-(wx-was.x)*n+(wy-was.y)*c; let l0=0, t0=0, l1=was.sx, t1=was.sy;
        if(i===0||i===3) l0=Math.min(lx, l1-1); else l1=Math.max(lx, l0+1); if(i<2) t0=Math.min(ly, t1-1); else t1=Math.max(ly, t0+1);
        const w=l1-l0, h=t1-t0, qx=was.sx?was.px/was.sx*w:was.px, qy=was.sy?was.py/was.sy*h:was.py;
        edSet("symbols", s, { x:rnd(was.x+l0*c-t0*n), y:rnd(was.y+l0*n+t0*c), scaleX:rnd(w), scaleY:rnd(h), pivotX:rnd(qx), pivotY:rnd(qy) }, true);
      } else {
        const ud=i===1||i===2?W:0, vd=i>=2?H:0, uo=W-ud, vo=H-vd, a=uo*was.sx, b=vo*was.sy, dx=wx-was.x, dy=wy-was.y; let sx=(dx*c+dy*n-a)/(ud-uo), sy=(-dx*n+dy*c-b)/(vd-vo);
        if(ev.shiftKey&&was.sx&&was.sy){ const kx=Math.abs(sx/was.sx), ky=Math.abs(sy/was.sy), k=Math.abs(kx-1)>Math.abs(ky-1)?kx:ky; sx=(sx<0?-1:1)*k*Math.abs(was.sx); sy=(sy<0?-1:1)*k*Math.abs(was.sy); }
        if(Math.abs(sx)<0.01||Math.abs(sy)<0.01) return; const ox=a-uo*sx, oy=b-vo*sy;
        edSet("symbols", s, { x:rnd(was.x+ox*c-oy*n), y:rnd(was.y+ox*n+oy*c), scaleX:rnd(sx, 1000), scaleY:rnd(sy, 1000) }, true);
      } };
    cv.onpointerup=cv.onpointercancel=()=>{ cv.onpointermove=null; if(moved){ TRAIL.sims={}; trailDraw(); trailVars(); } };
    return true;
  }
  function edStageHover(e){         // the pointer says what a press there would do
    if(e.buttons) return; const cv=$("trail-stage"), hit=edHandleAt(e), k=hit&&hit.h.kind; let cur=""; { const tip=TRAIL.hitTip, r=cv.getBoundingClientRect(); if(tip&&Math.abs(e.clientX-r.left-tip.tip[0])<=7&&Math.abs(e.clientY-r.top-tip.tip[1])<=7) cur="crosshair"; }
    const size=!cur&&edGroupGrip(e); if(size) cur=size.i%2?"nesw-resize":"nwse-resize"; const body=!cur&&edBodyHandleAt(e); if(body) cur=body.which==="head"||body.which==="foot"?"ns-resize":"move";
    if(cur){} else if(k==="turn") cur="grab"; else if(k==="pivot") cur="move"; else if(k==="corner"){ const c=hit.grips.corners, m=[(c[0][0]+c[2][0])/2, (c[0][1]+c[2][1])/2], p=hit.h.p; cur=(p[0]-m[0])*(p[1]-m[1])>0?"nwse-resize":"nesw-resize"; }
    if(cv.style.cursor!==cur) cv.style.cursor=cur;
  }
  // a hit box's own numbers for this animation, as its entity's hitbox stats script states them (read when first wanted),
  // and changed there: a value is rewritten where the script states it, a field it lacks goes on the end of the hit box's own
  function edHitFind(move, name, l){
    const d=TRAIL.data, e=(d.entities||[]).find(x=>x.file===move.entity), path=e&&(d.hitboxStats||{})[e.id]; if(!path||l.index==null) return null;
    let text=TRAIL.edits["file:"+path]; if(text===undefined) text=TRAIL.docs[path];
    if(text===undefined){ ED.statAsked=ED.statAsked||{}; if(ED.statAsked[path]!==true){ ED.statAsked[path]=true; ipcSend("@@trail:file:"+JSON.stringify({ project:d.path, path:path })); } return null; }
    let c=ED.statCache; if(!c||c.text!==text) c=ED.statCache={ text:text, root:fxParse(text) };
    const anim=c.root&&c.root.fields.find(q=>q.key===name), hit=anim&&anim.obj&&anim.obj.fields.find(q=>q.key==="hitbox"+l.index);
    const as3=((d.files||[]).find(x=>x.path===path)||{}).language==="as3";
    return { path:path, text:text, root:c.root, anim:anim&&anim.obj?anim:null, hit:hit&&hit.obj?hit:null, key:"hitbox"+l.index, name:name, names:as3?ED_AS3_HIT:{} };
  }
  const ED_AS3_HIT={ angle:"direction", baseKnockback:"power", knockbackGrowth:"kbConstant" };   // what the arrow reads, by the names a stats script in ActionScript has them under
  function edHitStats(move, name, l){
    const at=edHitFind(move, name, l); if(!at||!at.hit) return null; const out={};
    at.hit.obj.fields.forEach(q=>{ const v=at.text.slice(q.vs, q.ve).trim(); if(/^-?[\d.]+$/.test(v)) out[q.key]=+v; }); Object.keys(at.names).forEach(k=>{ if(out[at.names[k]]!==undefined) out[k]=out[at.names[k]]; }); return out;
  }
  function edHitWrite(at, sets, quiet){     // sets: { field: text }
    { const named={}; Object.keys(sets).forEach(k=>{ named[at.names[k]||k]=sets[k]; }); sets=named; }
    let text=at.text; const more=(obj, piece)=>{ const last=obj.fields[obj.fields.length-1]; if(!last) return text.slice(0, obj.open+1)+" "+piece+" "+text.slice(obj.close); const i=last.comma||last.ve; return text.slice(0, i)+(last.comma?"":",")+" "+piece+text.slice(i); };
    if(!at.root) return; const list=Object.keys(sets).map(k=>k+": "+sets[k]).join(", ");
    if(!at.anim) text=more(at.root, "\n\t"+at.name+": {\n\t\t"+at.key+": { "+list+" }\n\t}\n");
    else if(!at.hit) text=more(at.anim.obj, "\n\t\t"+at.key+": { "+list+" }\n\t");
    else { const have=[], lack=[]; Object.keys(sets).forEach(k=>{ const q=at.hit.obj.fields.find(x=>x.key===k); if(q) have.push([q, sets[k]]); else lack.push(k+": "+sets[k]); });
      if(lack.length) text=more(at.hit.obj, lack.join(", ")); have.sort((x, y)=>y[0].vs-x[0].vs).forEach(h=>{ text=text.slice(0, h[0].vs)+h[1]+text.slice(h[0].ve); }); }
    if(text===(TRAIL.docs[at.path]||"")) delete TRAIL.edits["file:"+at.path]; else TRAIL.edits["file:"+at.path]=text;
    trailStage(); if(!quiet){ trailSaveShow(); peerSoon(); if(TRAIL.codeOn&&TRAIL.code==="file:"+at.path) trailCodeFill(); }
  }
  function edHitSet(layerId, field, value){ const now=trailNow(), l=now&&now.move&&edLayerOf(now, layerId), at=l&&edHitFind(now.move, String(now.name).split("::").pop(), l); value=String(value).trim(); if(!at||!value) return; const sets={}; sets[field]=value; edHitWrite(at, sets); trailVars(); }
  function edHitAdd(layerId){ const now=trailNow(), l=now&&now.move&&edLayerOf(now, layerId), at=l&&edHitFind(now.move, String(now.name).split("::").pop(), l); if(!at||at.hit) return; edHitWrite(at, { damage:"1", angle:"45", baseKnockback:"20", knockbackGrowth:"20" }); trailVars(); }
  function edHitDown(e){            // the arrow's tip dragged turns where the hit sends; with shift held its length sets the base knockback too
    const tip=TRAIL.hitTip, now=trailNow(), l=tip&&now&&now.move&&edLayerOf(now, tip.layer); if(!l||l.locked) return false; const cv=$("trail-stage"), r=cv.getBoundingClientRect();
    const reach=e.pointerType==="touch"?20:7; if(Math.abs(e.clientX-r.left-tip.tip[0])>reach||Math.abs(e.clientY-r.top-tip.tip[1])>reach) return false; const name=String(now.name).split("::").pop(); let moved=false; cv.setPointerCapture(e.pointerId);
    cv.onpointermove=ev=>{ const at=edHitFind(now.move, name, l); if(!at||!at.hit) return; const dx=ev.clientX-r.left-tip.from[0], dy=ev.clientY-r.top-tip.from[1]; if(Math.hypot(dx, dy)<4) return; moved=true;
      let ang=Math.atan2(-dy, dx)*180/Math.PI; ang=Math.round(((ang%360)+360)%360/(ev.altKey?15:1))*(ev.altKey?15:1)%360; const sets={ angle:String(ang) };
      if(ev.shiftKey) sets.baseKnockback=String(Math.max(0, Math.round((Math.hypot(dx, dy)-14)/0.5))); edHitWrite(at, sets, true); };
    cv.onpointerup=cv.onpointercancel=()=>{ cv.onpointermove=null; if(moved){ trailSaveShow(); peerSoon(); trailVars(); if(TRAIL.codeOn) trailCodeFill(); } };
    return true;
  }
  function edStageDown(e){
    if(e.button!==0||(APP_MAC&&e.ctrlKey)) return; if(TRAIL.view){ fileDown(e); return; } if(TRAIL.over){ if(stageOpen()) stagePan(e); else edTouchPan(e); return; } if(shStageDown(e)||edLineDraw(e)) return; const group=edGroupDown(e); if(group===true||(!group&&(edLineDown(e)||edHitDown(e)||edBodyDown(e)||edGripDown(e)))) return;      // (the group let go: its handles were not drawn)
    const hit=edStageHit(e); if(!hit){ if(stageOpen()) stagePan(e); else edTouchPan(e); return; }
    if(!hit.layer) edTouchPan(e);
    if(!hit.layer){ if(ED.sel&&ED.sel.kind==="layer"){ ED.sel=null; trailVars(); trailLanes(); trailStage(); } return; }
    if(TRAIL.playing) ED.keys={}; ED.lays=null; ED.sel={ kind:"layer", id:hit.layer.id, sym:true }; if(hit.layer.type==="IMAGE") ED.picLayer=hit.layer.id; trailVars(); trailLanes(); trailStage();
    const s=hit.key.symbol; if(hit.layer.type==="LINE_SEGMENT"){ edLineDown(e); return; } if(hit.layer.locked||typeof s.x!=="number"||edSymAt(hit.layer, Math.min(TRAIL.frame, trailNow().move.total)-1)!==s) return;      // (part of the way through a tween there is nothing of the file's to drag)
    const cv=$("trail-stage"), from=[e.clientX, e.clientY], was=[s.x, s.y], Z=TRAIL.geo.Z, rnd=v=>edSnapOn()?Math.round(v):Math.round(v*100)/100; let moved=false; cv.setPointerCapture(e.pointerId);
    // (its sides and middle are drawn to the origin's lines when dragged close to them; Option drags freely)
    const snapAxes=()=>{
      const o=Object.assign({}, s, { x:0, y:0 }), c=hit.layer.type==="COLLISION_BOX"?edCorners(o):hit.layer.type==="IMAGE"?edPicCorners(o):null;
      if(!c) return { x:[0], y:[0] };
      const xs=c.map(p=>p[0]), ys=c.map(p=>p[1]), x0=Math.min(...xs), x1=Math.max(...xs), y0=Math.min(...ys), y1=Math.max(...ys);
      return { x:[x0, (x0+x1)/2, x1], y:[y0, (y0+y1)/2, y1] };
    };
    const axes=snapAxes(), reach=6/Z;
    cv.onpointermove=ev=>{ const dx=(ev.clientX-from[0])/Z, dy=(ev.clientY-from[1])/Z; if(!moved&&Math.abs(dx)+Math.abs(dy)<0.5) return; moved=true;
      let nx=was[0]+dx, ny=was[1]+dy, sx=false, sy=false;
      if(!ev.altKey){
        let bx=reach, by=reach;
        axes.x.forEach(off=>{ const d=Math.abs(nx+off); if(d<bx){ bx=d; nx=-off; sx=true; } });
        axes.y.forEach(off=>{ const d=Math.abs(ny+off); if(d<by){ by=d; ny=-off; sy=true; } });
      }
      ED.snapGuide=(sx||sy)?{ x:sx, y:sy }:null;
      edSet("symbols", s, { x:rnd(nx), y:rnd(ny) }, true); };
    cv.onpointerup=cv.onpointercancel=()=>{ cv.onpointermove=null; ED.snapGuide=null; if(moved){ TRAIL.sims={}; trailDraw(); } };
  }
  // ── LINE SEGMENTS: a stage's floors, walls and ceilings. a press near one picks it; on the picked one a corner dragged
  // moves that corner (it snaps to another line's end in reach) and the line dragged moves it all. on a phone the rail's
  // platform tool draws a new one with a drag, its length shown as it goes
  function edLineNear(pts, x, y){ let d=1e9; for(let i=0;i+3<(pts||[]).length;i+=2){ const ax=pts[i], ay=pts[i+1], bx=pts[i+2], by=pts[i+3], vx=bx-ax, vy=by-ay, t=Math.max(0, Math.min(1, ((x-ax)*vx+(y-ay)*vy)/((vx*vx+vy*vy)||1))); d=Math.min(d, Math.hypot(ax+vx*t-x, ay+vy*t-y)); } return d; }
  function edLineWorld(e){ const g=TRAIL.geo, r=$("trail-stage").getBoundingClientRect(); return [(e.clientX-r.left-g.ox)/g.Z, (e.clientY-r.top-g.oy)/g.Z]; }
  function edLineSnap(p, skip, touch){      // a corner near another line's end lands on it; else on a whole unit
    const now=trailNow(), g=TRAIL.geo, move=now&&now.move, f=move?Math.min(TRAIL.frame, move.total)-1:0, reach=(touch?16:8)/g.Z; let best=null, d=reach;
    ((move&&move.layers)||[]).forEach(l=>{ if(l.type!=="LINE_SEGMENT"||l.hidden) return; const s=edSymAt(l, f); if(!s||s.$id===skip) return; const pts=s.points||[];
      [0, pts.length-2].forEach(i=>{ const q=Math.hypot(pts[i]-p[0], pts[i+1]-p[1]); if(q<d){ d=q; best=[pts[i], pts[i+1]]; } }); });
    return best||[Math.round(p[0]), Math.round(p[1])];
  }
  function edLineDown(e){
    const now=trailNow(), move=now&&now.move, l=move&&ED.sel&&ED.sel.kind==="layer"&&edLayer(move, ED.sel.id); if(!l||l.type!=="LINE_SEGMENT"||l.locked||l.hidden) return false;
    const f=Math.min(TRAIL.frame, move.total)-1, k=edKeyAt(l, f), s=k&&k.symbol; if(!s||edSymAt(l, f)!==s||!Array.isArray(s.points)) return false;
    const g=TRAIL.geo, touch=e.pointerType==="touch", p=edLineWorld(e), was=s.points.slice(), reach=(touch?20:7)/g.Z; let corner=-1, d=reach;
    for(let i=0;i+1<was.length;i+=2){ const q=Math.hypot(was[i]-p[0], was[i+1]-p[1]); if(q<d){ d=q; corner=i; } }
    if(corner<0&&edLineNear(was, p[0], p[1])>=reach) return false;
    const cv=$("trail-stage"); let moved=false; try{ cv.setPointerCapture(e.pointerId); }catch(x_){}
    cv.onpointermove=ev=>{ const q=edLineWorld(ev), dx=q[0]-p[0], dy=q[1]-p[1]; if(!moved&&Math.hypot(dx, dy)*g.Z<3) return; moved=true; let pts=was.slice();
      if(corner>=0){ const at=edLineSnap([was[corner]+dx, was[corner+1]+dy], s.$id, touch); pts[corner]=at[0]; pts[corner+1]=at[1]; const o=corner?corner-2:2;
        ED.lineSay={ at:at, text:Math.round(Math.hypot(at[0]-pts[o], at[1]-pts[o+1]))+"" }; }
      else pts=was.map((v, i)=>Math.round((v+(i%2?dy:dx))*100)/100);
      edSet("symbols", s, { points:pts }, true); };
    cv.onpointerup=cv.onpointercancel=()=>{ cv.onpointermove=null; ED.lineSay=null; if(moved){ if(navigator.vibrate) navigator.vibrate(8); trailSaveShow(); peerSoon(); trailVars(); histMark(); } trailStage(); };
    return true;
  }
  function edLineDraw(e){                   // the phone's platform tool: a drag lays down a new line from where it starts to where it ends
    if(!PH.line||!stageOpen()||!edCan("stagePieces")) return false; const touch=e.pointerType==="touch", a=edLineSnap(edLineWorld(e), null, touch), cv=$("trail-stage"); try{ cv.setPointerCapture(e.pointerId); }catch(x_){}
    ED.lineNew={ a:a, b:a }; trailStage();
    cv.onpointermove=ev=>{ ED.lineNew.b=edLineSnap(edLineWorld(ev), null, touch); trailStage(); };
    cv.onpointerup=cv.onpointercancel=()=>{ cv.onpointermove=null; const nw=ED.lineNew; ED.lineNew=null; if(nw&&Math.hypot(nw.b[0]-nw.a[0], nw.b[1]-nw.a[1])>=8) edLineAdd([nw.a[0], nw.a[1], nw.b[0], nw.b[1]]); else trailStage(); };
    return true;
  }
  function edLineAdd(points){               // a new line layer, shown on every frame, modelled on a line the project has
    const now=trailNow(); if(!now||!now.move) return; edLayerAdd("LINE_SEGMENT"); const l=now.move.layers[now.move.layers.length-1], k=l&&l.keyframes[0]; if(!k) return;
    const like=edBoxLike(l); like.$id=edUid(); if(points) like.points=points.map(v=>Math.round(v*100)/100); k.symbol=like; edShaped(now);
    if(navigator.vibrate) navigator.vibrate(12); trailVars(); trailLanes(); trailStage(); histMark();
  }
  function edLineMeta(kid, key, value){ const s=edKeySym(kid); if(!s) return; const M="com.fraymakers.FraymakersMetadata", pm=JSON.parse(JSON.stringify(s.pluginMetadata||{}));
    pm[M]=Object.assign({}, pm[M]||{}); pm[M][key]=value; edSet("symbols", s, { pluginMetadata:pm }); trailStage(); }
  function edLinePoints(kid, text){ const v=String(text).split(/[\s,]+/).filter(Boolean).map(Number), s=edKeySym(kid); if(!s||v.length<4||v.length%2||v.some(n=>!isFinite(n))){ trailVars(); return; } edSet("symbols", s, { points:v }); trailStage(); }
  // ── TILT: on a phone, the stage leans the way the phone does, so a big stage is looked around by turning it
  function phTilt(){
    if(PH.tilt){ PH.tilt=false; window.removeEventListener("deviceorientation", phTiltOn); phRailSync(); return; }
    const go=()=>{ PH.tilt=true; PH.tilt0=null; window.addEventListener("deviceorientation", phTiltOn); phRailSync(); };
    if(window.DeviceOrientationEvent&&typeof DeviceOrientationEvent.requestPermission==="function") DeviceOrientationEvent.requestPermission().then(r=>{ if(r==="granted") go(); }).catch(()=>{}); else go();
  }
  function phTiltOn(ev){
    if(!PH.tilt||!stageOpen()||ev.beta==null) return; const wide=Math.abs(window.orientation||0)===90||innerWidth>innerHeight, gx=wide?ev.beta:ev.gamma, gy=wide?-ev.gamma:ev.beta;
    if(!PH.tilt0) PH.tilt0={ x:gx, y:gy, px:TRAIL.panX||0, py:TRAIL.panY||0 }; const t=PH.tilt0, k=12;
    TRAIL.panX=t.px-Math.max(-30, Math.min(30, gx-t.x))*k; TRAIL.panY=t.py-Math.max(-30, Math.min(30, gy-t.y))*k; trailStage();
  }
  // every layer's box and point on the stage's frame (the ones a trail reads keep their path, drawn before this)
  function edStageLayers(ctx, move, f, Z, ox, oy){
    TRAIL.hitTip=null; const group=edGroup(trailNow()), at=p=>[ox+p[0]*Z, oy+p[1]*Z], trail=TRAIL.kinds||[], name=String((trailNow()||{}).name||"").split("::").pop();
    const more=(l, k, corners)=>{    // the turn handle and the pivot of the selected one, where they are the file's own to drag
      if(l.locked||edSymAt(l, f)!==k.symbol) return; const hs=edHandles({ layer:l, sym:k.symbol, corners:corners }, Z), turn=hs[4], piv=hs[5], a=at(turn.from), b=at(turn.p), q=at(piv.p);
      ctx.strokeStyle=tcA(.7); ctx.lineWidth=1; ctx.beginPath(); ctx.moveTo(a[0], a[1]); ctx.lineTo(b[0], b[1]); ctx.stroke();
      ctx.fillStyle=tcA(1); ctx.beginPath(); ctx.arc(b[0], b[1], 4, 0, Math.PI*2); ctx.fill();
      ctx.strokeStyle=tcA(1); ctx.lineWidth=1.5; ctx.beginPath(); ctx.arc(q[0], q[1], 4, 0, Math.PI*2); ctx.moveTo(q[0]-7, q[1]); ctx.lineTo(q[0]+7, q[1]); ctx.moveTo(q[0], q[1]-7); ctx.lineTo(q[0], q[1]+7); ctx.stroke(); };
    (move.layers||[]).forEach(l=>{
      if(l.hidden) return; const k=edKeyAt(l, f), s=k&&k.symbol&&edSymAt(l, f); if(!s) return; const hue=edHue(l), sel=!group.length&&ED.sel&&ED.sel.kind==="layer"&&ED.sel.id===l.id;
      if(l.type==="COLLISION_BOX"){
        if(!sel&&l.kind&&trail.indexOf(trailBoxKey(l.kind))>=0) return;
        const c=edCorners(s).map(at); ctx.beginPath();
        if(l.kind==="CAMERA_BOX"&&TRAIL.roundCam&&stageOpen()){ const xs=c.map(p=>p[0]), ys=c.map(p=>p[1]), x0=Math.min.apply(null, xs), y0=Math.min.apply(null, ys), w=Math.max.apply(null, xs)-x0, h=Math.max.apply(null, ys)-y0;
          ctx.roundRect(x0, y0, w, h, stageRound(w, h)); }      // (the camera box, the backdrop's bounds, with rounded corners)
        else { c.forEach((p,i)=>{ if(i) ctx.lineTo(p[0],p[1]); else ctx.moveTo(p[0],p[1]); }); ctx.closePath(); }
        ctx.fillStyle="rgba("+hue+","+(sel?0.28:0.10)+")"; ctx.fill(); ctx.strokeStyle=sel?tcA(1):"rgba("+hue+",.75)"; ctx.lineWidth=sel?2:1; ctx.stroke();
        if(sel){ c.forEach(p=>{ ctx.fillStyle=tcA(1); ctx.fillRect(p[0]-3, p[1]-3, 6, 6); }); more(l, k, edCorners(s)); }
        const st=l.kind==="HIT_BOX"?edHitStats(move, name, l):null;      // where it sends what it hits: the arrow is its angle, as long as its knockback (the dashes are the growth)
        if(st&&st.angle!=null&&st.angle>=0&&st.angle<=360){ const m=[(c[0][0]+c[2][0])/2, (c[0][1]+c[2][1])/2], a=st.angle*Math.PI/180, ux=Math.cos(a), uy=-Math.sin(a), base=Math.min(90, 14+(st.baseKnockback||0)*0.5), more=Math.min(60, (st.knockbackGrowth||0)*0.25);
          const tip=[m[0]+ux*base, m[1]+uy*base]; if(sel) TRAIL.hitTip={ layer:l.id, from:m, tip:[tip[0]+ux*3, tip[1]+uy*3] }; ctx.strokeStyle=ctx.fillStyle=sel?tcA(1):"rgba("+hue+",.95)"; ctx.lineWidth=sel?2:1.5;
          ctx.beginPath(); ctx.moveTo(m[0], m[1]); ctx.lineTo(tip[0], tip[1]); ctx.stroke(); ctx.beginPath(); ctx.moveTo(tip[0]+ux*7, tip[1]+uy*7); ctx.lineTo(tip[0]-uy*4, tip[1]+ux*4); ctx.lineTo(tip[0]+uy*4, tip[1]-ux*4); ctx.closePath(); ctx.fill();
          if(more>1){ ctx.setLineDash([3, 3]); ctx.beginPath(); ctx.moveTo(tip[0]+ux*7, tip[1]+uy*7); ctx.lineTo(tip[0]+ux*(7+more), tip[1]+uy*(7+more)); ctx.stroke(); ctx.setLineDash([]); } }
      } else if(l.type==="IMAGE"){
        const pc=sel&&edSymAt(l, f)===k.symbol&&edPicCorners(s); if(pc){ const c=pc.map(at); ctx.beginPath(); c.forEach((p,i)=>{ if(i) ctx.lineTo(p[0],p[1]); else ctx.moveTo(p[0],p[1]); }); ctx.closePath(); ctx.strokeStyle=tcA(.7); ctx.lineWidth=1; ctx.stroke();
          if(!l.locked){ c.forEach(p=>{ ctx.fillStyle=tcA(1); ctx.fillRect(p[0]-3, p[1]-3, 6, 6); }); more(l, k, pc); } }
      } else if(l.type==="COLLISION_BODY"){
        const P=edBodyPts(s), c=[P.head, P.r, P.foot, P.l].map(at); ctx.beginPath(); c.forEach((p,i)=>{ if(i) ctx.lineTo(p[0],p[1]); else ctx.moveTo(p[0],p[1]); }); ctx.closePath();
        ctx.fillStyle="rgba("+hue+","+(sel?0.24:0.08)+")"; ctx.fill(); ctx.strokeStyle=sel?tcA(1):"rgba("+hue+",.8)"; ctx.lineWidth=sel?2:1; ctx.stroke();
        if(sel&&edBodyOwn(l, k, f)) c.forEach(p=>{ ctx.fillStyle=tcA(1); ctx.fillRect(p[0]-3, p[1]-3, 6, 6); });
      } else if(l.type==="LINE_SEGMENT"){
        const pts=s.points||[], m=(s.pluginMetadata||{})["com.fraymakers.FraymakersMetadata"]||{}, c=/^0x[0-9a-f]{6}$/i.test(s.color||"")?"#"+s.color.slice(2):"#eeeeee", ps=[]; for(let i=0;i+1<pts.length;i+=2) ps.push(at([pts[i], pts[i+1]])); if(ps.length<2) return;
        ctx.strokeStyle=c; ctx.globalAlpha=sel?1:Math.max(0.45, s.alpha==null?1:s.alpha); ctx.lineWidth=sel?3:2; if(m.dropThrough) ctx.setLineDash([8, 5]);
        ctx.beginPath(); ps.forEach((p, i)=>{ if(i) ctx.lineTo(p[0], p[1]); else ctx.moveTo(p[0], p[1]); }); ctx.stroke(); ctx.setLineDash([]); ctx.globalAlpha=1;
        [[m.leftLedge, ps[0]], [m.rightLedge, ps[ps.length-1]]].forEach(q=>{ if(!q[0]) return; ctx.fillStyle=c; ctx.beginPath(); ctx.arc(q[1][0], q[1][1], 4, 0, Math.PI*2); ctx.fill(); });
        if(sel&&!l.locked&&edSymAt(l, f)===k.symbol) ps.forEach(p=>{ ctx.fillStyle=tcA(1); ctx.fillRect(p[0]-4, p[1]-4, 8, 8); });
        if(sel&&ED.lineSay){ const t=ED.lineSay, p=at(t.at); ctx.font="600 12px -apple-system, system-ui, sans-serif"; const w=ctx.measureText(t.text).width+12; ctx.fillStyle="rgba(0,0,0,.7)"; ctx.beginPath(); ctx.roundRect(p[0]-w/2, p[1]-34, w, 20, 10); ctx.fill(); ctx.fillStyle="#fff"; ctx.textAlign="center"; ctx.fillText(t.text, p[0], p[1]-20); ctx.textAlign="left"; }
      } else if(l.type==="POINT"){
        const p=at([s.x||0, s.y||0]); ctx.strokeStyle=sel?tcA(1):"rgba("+hue+",.85)"; ctx.lineWidth=sel?2:1.5; ctx.beginPath(); ctx.moveTo(p[0]-6,p[1]); ctx.lineTo(p[0]+6,p[1]); ctx.moveTo(p[0],p[1]-6); ctx.lineTo(p[0],p[1]+6); ctx.stroke();
      }
    });
    if(group.length) edGroupLines(ctx, group, Z, ox, oy);
    const nw=ED.lineNew; if(nw){ const a=at(nw.a), b=at(nw.b); ctx.strokeStyle=tcA(1); ctx.lineWidth=3; ctx.setLineDash([6, 4]); ctx.beginPath(); ctx.moveTo(a[0], a[1]); ctx.lineTo(b[0], b[1]); ctx.stroke(); ctx.setLineDash([]);
      [a, b].forEach(p=>{ ctx.fillStyle=tcA(1); ctx.fillRect(p[0]-4, p[1]-4, 8, 8); }); const t=Math.round(Math.hypot(nw.b[0]-nw.a[0], nw.b[1]-nw.a[1]))+"";
      ctx.font="600 12px -apple-system, system-ui, sans-serif"; const w=ctx.measureText(t).width+12; ctx.fillStyle="rgba(0,0,0,.7)"; const m=[(a[0]+b[0])/2, (a[1]+b[1])/2]; ctx.beginPath(); ctx.roundRect(m[0]-w/2, m[1]-34, w, 20, 10); ctx.fill(); ctx.fillStyle="#fff"; ctx.textAlign="center"; ctx.fillText(t, m[0], m[1]-20); ctx.textAlign="left"; }      // (its length, over its middle: the end is under the finger)
  }
  // ── the settings of the open trail, each with the value it has and where that comes from (the entry, the
  // character's defaults, the mode, the settings script's fallback), as the project's own files state them. a
  // value typed here goes into the entry (an unsaved edit, drawn at once); emptied, the entry stops setting it
  function trailFields(text){
    text=String(text||""); if(/\/[\/*]/.test(text)) hxLex(text).toks.filter(t=>t.t==="com").reverse().forEach(t=>{ text=text.slice(0, t.s)+" "+text.slice(t.e); });
    const t=text.trim().replace(/^\{/,"").replace(/\}$/,""), out=[]; let depth=0, quote=null, cur="";
    for(const ch of t){
      if(quote){ cur+=ch; if(ch===quote) quote=null; continue; }
      if(ch==='"'||ch==="'"){ quote=ch; cur+=ch; continue; }
      if("([{".indexOf(ch)>=0) depth++; else if(")]}".indexOf(ch)>=0) depth--;
      if(ch===","&&depth===0){ out.push(cur); cur=""; } else cur+=ch;
    }
    if(cur.trim()) out.push(cur);
    return out.map(p=>{ const i=p.indexOf(":"); return i<0?null:[p.slice(0,i).trim(), p.slice(i+1).trim()]; }).filter(p=>p&&p[0]);
  }
  function trailEntryText(){ const k="entry:"+TRAIL.entry; return TRAIL.edits[k]!==undefined?TRAIL.edits[k]:((TRAIL.data.entries[TRAIL.entry]||{}).text||"{}"); }
  function trailVars(){
    phSel(); trailStrip();
    const d=TRAIL.data, box=$("trail-vars"), now=trailNow(); if(!box||!d) return;
    // (the draft's preview moves the fighter for a trail, so it shows with the trail's settings and nowhere else)
    { const pv=$("trail-prev"), mine=!!(now&&now.entry)&&!(ED.sel&&/^(file|entity|project|clip|layer)$/.test(ED.sel.kind)); if(pv) pv.style.display=mine?"":"none"; }
    if(ED.sel&&ED.sel.kind==="file") return edFileProps();
    if(ED.sel&&ED.sel.kind==="entity") return edEntityProps();
    if(ED.sel&&ED.sel.kind==="project") return edProjectProps();
    if(ED.sel&&ED.sel.kind==="clip") return edClipProps();
    if(ED.sel&&ED.sel.kind==="layer"&&now&&now.move) return edProps();
    $("trail-info").style.display=""; $("trail-ins-title").textContent=now&&now.entry?"Trail":"Animation";
    if(!now||!now.entry){ box.innerHTML=now&&now.name?"<div class='tv-h'>"+trailEsc(String(now.name).split("::").pop())+"</div>"+edAnimStatsHtml(now):""; edAnimStatsFill(); return; }
    const key="entry:"+TRAIL.entry;
    const live=trailBoxesOf(trailEntryText()), taken=now.move?trailBoxesTaken(now.move.entity):{}, shared=[live.front, live.back].filter((k, i, a)=>k&&taken[k]&&a.indexOf(k)===i);
    const html="<div class='tv-h'>"+trailEsc(now.name)+"</div>"+shared.map(k=>"<div class='tv-warn' title='"+taken[k]+" other animation"+(taken[k]===1?"":"s")+" use it with no trail'>"+trailEsc(trailBoxName(k))+" is used for something else too</div>").join("")
      +"<div id='trail-look' class='lk' data-doc=\""+key+"\"></div><div id='trail-fx' class='fx-in' data-doc=\""+key+"\"></div>"+edAnimStatsHtml(now);
    if(!$("trail-look")||$("trail-look").of!==html){ box.innerHTML=html; $("trail-look").of=html; }      // (the same trail's controls stay where they are: one may be held)
    trkDraw(); trkPics(); fxDraw($("trail-fx"), key); edAnimStatsFill();
  }
  // an animation's own stats: its entry in the animation stats script its entity's content names in the manifest, edited
  // in place there. an animation the script has no entry for gets one when asked for
  function edAnimStatsAt(now){
    const d=TRAIL.data, move=now&&now.move, e=move&&(d.entities||[]).find(x=>x.file===move.entity), path=e&&(d.animationStats||{})[e.id]; if(!path) return null;
    const text=TRAIL.edits["file:"+path]!==undefined?TRAIL.edits["file:"+path]:TRAIL.docs[path];
    if(text===undefined){ ED.statAsked=ED.statAsked||{}; if(ED.statAsked[path]!==true&&ED.statAsked[path]!==1){ ED.statAsked[path]=true; ipcSend("@@trail:file:"+JSON.stringify({ project:d.path, path:path })); } }
    return { path:path, key:"file:"+path, name:String(now.name).split("::").pop(), text:text };
  }
  function edAnimStatsHtml(now){ return edAnimStatsAt(now)?"<div class='l-label'>Animation stats</div><div id='trail-anim-fx' class='fx-in'></div>":""; }
  function edAnimStatsFill(){
    const box=$("trail-anim-fx"), at=edAnimStatsAt(trailNow()); if(!box||!at) return; if(at.text===undefined){ box.innerHTML=""; return; }
    const root=fxParse(at.text); if(!root){ box.innerHTML=""; return; }
    if(fxDraw(box, at.key, [at.name])) return;
    box.innerHTML="<div class='tv-row' style='margin:0 0 8px;'><button class='inj-act' onclick='edAnimStatsAdd()'>Add its stats</button></div>";
  }
  function edAnimStatsAdd(){ const at=edAnimStatsAt(trailNow()); if(!at||at.text===undefined) return; const root=fxParse(at.text); if(!root||fxAt(root, [at.name])) return; fxCommit(at.key, fxAddText(at.text, [], at.name, "{}")); trailSaveShow(); }
  function trailVarsFind(text){
    TRAIL.find=text; const want=text.trim().toLowerCase(), table=$("trail-vars-table"); if(!table) return;
    Array.prototype.forEach.call(table.rows, r=>{ r.style.display=!want||r.dataset.name.indexOf(want)>=0?"":"none"; });
  }
  function trailSetVar(key, value){
    const d=TRAIL.data, own=trailFields(trailEntryText()), i=own.findIndex(p=>p[0]===key); value=String(value).trim();
    if(value===""){ if(i>=0) own.splice(i,1); } else if(i>=0) own[i][1]=value; else own.push([key, value]);
    const text="{ "+own.map(p=>p[0]+": "+p[1]).join(", ")+" }", k="entry:"+TRAIL.entry;
    if(text===d.entries[TRAIL.entry].text) delete TRAIL.edits[k]; else TRAIL.edits[k]=text;
    if(d.entries[TRAIL.entry].added&&key==="mode"){ d.entries[TRAIL.entry].mode=value.replace(/["']/g,""); trailFillPickers(); }
    TRAIL.sims={}; trailCodeFill(); trailDraw();
  }
  // ── the code panel: the open trail's entry or one of the project's trail scripts, edited here.
  // Run redraws the preview from the edited text and writes nothing; Save writes it into the
  // project's file and reads the project again; Reload reads files changed elsewhere.
  function trailCodeKeyOf(){ return TRAIL.code==="entry"?"entry:"+TRAIL.entry:TRAIL.code; }
  // a frame script is a document too, named frame:<animation>|<layer>|<keyframe>. its text is the keyframe's code, and a
  // change to it is an edit of that keyframe (saved into the entity with the rest)
  function frameDoc(key){
    const d=TRAIL.data; if(!d||String(key).indexOf("frame:")!==0) return null; const p=key.slice(6).split("|"), move=d.moves[p[0]]; if(!move) return null;
    const layer=(move.layers||[]).find(l=>l.id===p[1]), kf=layer&&layer.keyframes.find(k=>k.id===p[2]); return kf?{ name:p[0], move:move, layer:layer, kf:kf }:null;
  }
  function edOpenFrame(layerId, kfId){ const now=trailNow(); if(!now||!now.move) return; TRAIL.code="frame:"+now.name+"|"+layerId+"|"+kfId; if(dkState().hidden.script) dkOpen("script"); else trailCodeFill(); }
  // a frame script on show follows the frame the timeline is on: the keyframe of its layer (or the animation's first
  // script layer) that holds that frame, or nothing where there is none (a key naming no keyframe)
  function edFrameFollow(){
    if(TRAIL.codeAuto&&TRAIL.code===TRAIL.codeAuto){ trailCodeFill(); return; }
    // (a stats script on show follows the animation: to its block, or, for another entity's animation, to the frame script)
    if(String(TRAIL.code).indexOf("file:")===0&&TRAIL.codeOn){ const now=trailNow(), st=codeStats(now); if(now&&now.move&&TRAIL.codeAt&&TRAIL.codeAt.split("|")[0]===TRAIL.code){
      if(st.some(s=>s[0]===TRAIL.code)) codeStatsAt(now, st); else { TRAIL.code=codeFrameKey(now); trailCodeFill(); } } return; }
    if(String(TRAIL.code).indexOf("frame:")!==0) return; const now=trailNow(); if(!now||!now.move) return;
    const was=TRAIL.code.slice(6).split("|"), layers=now.move.layers||[], f=TRAIL.frame-1;
    const l=layers.find(x=>x.id===was[1]&&x.type==="FRAME_SCRIPT")||layers.find(x=>x.type==="FRAME_SCRIPT");
    const k=l&&l.keyframes.find(q=>f>=q.start&&f<q.start+q.length);
    const key="frame:"+now.name+"|"+(l?l.id:"")+"|"+(k?k.id:"@");
    if(key!==TRAIL.code){ TRAIL.code=key; trailCodeFill(); }
  }
  function trailCodeOnDisk(key){ const d=TRAIL.data; if(!d) return ""; if(key.indexOf("file:")===0) return TRAIL.docs[key.slice(5)]||"";
    if(key.indexOf("frame:")===0){ const f=frameDoc(key); return f?(f.kf.code||""):""; }
    if(key==="looks") return d.looks||""; if(key==="defaults") return d.defaultsText||"";
    return key.indexOf("entry:")===0?((d.entries[+key.slice(6)]||{}).text||""):(((d.run||{}).objects||{})[key.slice(4)]||""); }
  function trailCodeFill(){
    const d=TRAIL.data, pick=$("trail-code-pick"); if(!d||!pick) return; trailCodeFlush();
    const ids=Object.keys((d.run||{}).objects||{}), docs=Object.keys(TRAIL.docs).filter(p=>!ids.some(id=>d.run.paths[id]===p));
    // (the picks: the animation's frame script at the frame on, and its entity's AnimationStats and HitboxStats where it has them;
    // a script opened from the library, or a trail's entry, is one more)
    const now=trailNow(), frameNow=codeFrameKey(now), stats=codeStats(now), known=k=>k.indexOf("file:")===0?TRAIL.docs[k.slice(5)]!==undefined||stats.some(s=>s[0]===k):k.indexOf("obj:")===0?ids.indexOf(k.slice(4))>=0:k==="entry"||k.indexOf("frame:")===0;
    // (nothing picked, or what was is gone: the frame script, else the first script there is)
    // (a fallback taken before an animation was open gives way to its frame script once there is one)
    if(!TRAIL.code||!known(TRAIL.code)||(TRAIL.code===TRAIL.codeAuto&&frameNow)){ TRAIL.code=frameNow||(ids.length?"obj:"+ids[0]:docs.length?"file:"+docs[0]:""); TRAIL.codeAuto=frameNow?null:TRAIL.code; }
    const frame=frameDoc(TRAIL.code), none=!frame&&/^frame:.*\|@$/.test(TRAIL.code);      // (a frame with no script: the panel is empty)
    if(TRAIL.code.indexOf("file:")===0&&TRAIL.docs[TRAIL.code.slice(5)]===undefined){ const p=TRAIL.code.slice(5); ED.statAsked=ED.statAsked||{}; if(ED.statAsked[p]!==true){ ED.statAsked[p]=true; ipcSend("@@trail:file:"+JSON.stringify({ project:d.path, path:p })); } }
    pick.innerHTML=""; const add=(v,t)=>{ if(Array.prototype.some.call(pick.options, o=>o.value===v)) return; const o=document.createElement("option"); o.value=v; o.textContent=t; pick.appendChild(o); };
    const fv=TRAIL.code.indexOf("frame:")===0?TRAIL.code:frameNow;
    if(fv){ const fd=frameDoc(fv); add(fv, fd?"Frame Script, Frame "+(fd.kf.start+1):"Frame Script, None at Frame "+TRAIL.frame); }
    stats.forEach(s=>add(s[0], s[1]));
    if(TRAIL.code==="entry") add("entry", "Entry "+(TRAIL.entry+1)); else if(TRAIL.code.indexOf("obj:")===0) add(TRAIL.code, ((d.run.paths||{})[TRAIL.code.slice(4)]||TRAIL.code.slice(4)).split("/").pop()); else if(TRAIL.code.indexOf("file:")===0) add(TRAIL.code, TRAIL.code.slice(5).split("/").pop());
    pick.value=TRAIL.code;
    // (an entry is one long line; a file that is not a script is there to read)
    const key=trailCodeKeyOf(); $("trail-code-text").wrap=TRAIL.code==="entry"?"soft":"off"; const still=none||!TRAIL.code||TRAIL.code.indexOf("file:")===0&&(!/\.(hx|as|json|fraytools)$/i.test(TRAIL.code)||TRAIL.docs[TRAIL.code.slice(5)]===undefined&&TRAIL.edits[key]===undefined); $("trail-code-text").readOnly=still; hxKeysMake(); { const k=$("hx-keys"); if(k) k.style.display=still?"none":""; } $("trail-code-run").style.display=still?"none":"";      // (a file that is not a script is there to read: nothing to run)
    $("trail-code-text").value=TRAIL.edits[key]!==undefined?TRAIL.edits[key]:trailCodeOnDisk(key); TRAIL.boxKey=key; TRAIL.boxWas=$("trail-code-text").value; trailCodeNote(); hxOpen();
    codeStatsAt(now, stats);
  }
  // the frame script of the animation on, at the frame on: the keyframe of its first frame script layer holding that frame
  function codeFrameKey(now){
    if(!now||!now.move) return null; const layers=now.move.layers||[], f=TRAIL.frame-1, l=layers.find(x=>x.type==="FRAME_SCRIPT"), k=l&&l.keyframes.find(q=>f>=q.start&&f<q.start+q.length);
    return "frame:"+now.name+"|"+(l?l.id:"")+"|"+(k?k.id:"@");
  }
  // the stats scripts of the entity the animation on belongs to, as the manifest names them: [[key, name]]
  function codeStats(now){
    const d=TRAIL.data, e=now&&now.move&&d&&(d.entities||[]).find(x=>x.file===now.move.entity); if(!e) return [];
    const out=[], a=(d.animationStats||{})[e.id], h=(d.hitboxStats||{})[e.id]; if(a) out.push(["file:"+a, a.split("/").pop().replace(/\.\w+$/, "")]); if(h) out.push(["file:"+h, "HitboxStats"]); return out;
  }
  // a stats script on show is put at the animation on's own block, once for each animation it is shown for
  function codeStatsAt(now, stats){
    const ta=$("trail-code-text"); if(!ta||!now||!stats.some(s=>s[0]===TRAIL.code)) return; const name=String(now.name).split("::").pop(), at=TRAIL.code+"|"+name;
    if(TRAIL.codeAt===at||!ta.value) return; TRAIL.codeAt=at;
    const m=new RegExp("(^|[\\s{,])[\"']?"+name.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")+"[\"']?\\s*:").exec(ta.value); if(!m) return;
    const i=m.index+m[1].length, line=ta.value.slice(0, i).split("\n").length-1; ta.setSelectionRange(i, i);
    ta.scrollTop=Math.max(0, line*(HX.LH||17)-ta.clientHeight/3); hxPaint();
  }
  // what is typed in the box and not run yet, and the script the box was showing (in the main window, the Script window's typing too)
  function codeTyped(){ const el=$("trail-code-text"); if(TRAIL.data&&TRAIL.boxKey&&!el.readOnly&&el.value!==TRAIL.boxWas) return { key:TRAIL.boxKey, text:el.value }; return !PEER.pane&&PEER.typed||null; }
  // that, made the unsaved edit it is: before the box shows anything else, as it is left, and as the project is saved
  function trailCodeFlush(){
    const t=codeTyped(); if(!t) return; if(t===PEER.typed) PEER.typed=null; else TRAIL.boxWas=t.text;
    codeKeep(t.key, t.text); if(TRAIL.boxKey===trailCodeKeyOf()) trailCodeNote(); if(window.__peerQuiet) setTimeout(peerSoon, 0);
  }
  $("trail-code-text").addEventListener("change", trailCodeFlush);
  function trailCodeDrop(){ TRAIL.boxWas=$("trail-code-text").value; trailCodeFill(); }      // (the typing is given up: the box shows what the script holds)
  // a script's text is now this: an unsaved edit (of its keyframe, for a frame script)
  function codeKeep(key, text){
    const frame=frameDoc(key); if(frame){ const over=TRAIL.over; TRAIL.over=null; edSet("keyframes", frame.kf.id, { code:text }, true, frame); TRAIL.over=over; trailSaveShow(); return; }
    if(key.indexOf("frame:")===0) return;
    const added=key.indexOf("entry:")===0&&(TRAIL.data.entries[+key.slice(6)]||{}).added; if(added&&!text.trim()) return;
    if(text===trailCodeOnDisk(key)&&!added) delete TRAIL.edits[key]; else TRAIL.edits[key]=text; trailSaveShow();
  }
  function trailCodeNote(){
    const d=TRAIL.data; if(!d) return; const key=trailCodeKeyOf(), text=$("trail-code-text").value, disk=trailCodeOnDisk(key);
    const frame=frameDoc(key), held=frame?!!ED.ops[frame.move.entity+"|keyframes|"+frame.kf.id+"|code"]:TRAIL.edits[key]!==undefined;
    $("trail-code-note").textContent=text!==(TRAIL.edits[key]!==undefined?TRAIL.edits[key]:disk)?"not run yet":(held?"unsaved":"");
  }
  function trailCodePick(v){ trailCodeFlush(); TRAIL.code=v; trailCodeFill(); }
  function trailCodeRun(){
    if($("trail-code-text").readOnly) return; const key=trailCodeKeyOf(), text=$("trail-code-text").value;
    const added=key.indexOf("entry:")===0&&(TRAIL.data.entries[+key.slice(6)]||{}).added;
    if(added&&!text.trim()){ trailStatus("A trail can't be empty. Remove it instead."); return; }
    TRAIL.boxWas=text; codeKeep(key, text);
    TRAIL.sims={}; trailCodeNote(); trailDraw();
  }
  function trailCodeRevert(){ TRAIL.boxWas=$("trail-code-text").value; const frame=frameDoc(trailCodeKeyOf()); if(frame){ const op=ED.ops[frame.move.entity+"|keyframes|"+frame.kf.id+"|code"]; if(op) edSet("keyframes", frame.kf.id, { code:op.was }, false, frame); trailCodeFill(); return; }
    delete TRAIL.edits[trailCodeKeyOf()]; docsFresh(); TRAIL.sims={}; trailCodeFill(); trailDraw(); }
  function trailCodeSave(){ trailCodeRun(); trailSaveAll(false); }
  function trailCodeKey(e){
    if(hxKey(e)) return;
    if(e.key==="Tab"){ e.preventDefault(); const t=e.target, a=t.selectionStart; t.value=t.value.slice(0,a)+"\t"+t.value.slice(t.selectionEnd); t.selectionStart=t.selectionEnd=a+1; trailCodeNote(); hxInput(); }
  }
  function trailToggleCode(){
    if(dkState().hidden.script) dkOpen("script"); else dkShut("script");
  }
