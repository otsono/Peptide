// the Fraymakers half of the trail, run the way the editor runs it (its own hscript-to-JS), on the
// scripted fighter Probe.as drives the SSF2 half with: one line of numbers per frame per mode
// usage: node fm.js <src/ui/app.js> <TrailController.hx> <Trail.hx>
const fs=require('fs');
const [,, html, ctlPath, drawPath]=process.argv;
const page=fs.readFileSync(html,'utf8');
eval(page.slice(page.indexOf('function trailTokens('), page.indexOf('function trailRealm(')));
const show=v=>{ if(v===null||v===undefined) return "null"; if(typeof v==="function") return "#fun";
  if(Array.isArray(v)) return "["+v.map(show).join(",")+"]"; if(typeof v==="object") return "{"+Object.keys(v).map(k=>k+" : "+show(v[k])).join(", ")+"}"; return String(v); };
Object.prototype.toString=function(){ return show(this); }; Array.prototype.toString=function(){ return show(this); };
class Node { constructor(){ this.x=0; this.y=0; this.scaleX=1; this.scaleY=1; this.rotation=0; this.alpha=1; this.visible=true; this.kids=[]; this.parent=null; }
  addChild(c){ if(c.parent) c.remove(); c.parent=this; this.kids.push(c); return c; } addChildAt(c,i){ if(c.parent) c.remove(); c.parent=this; this.kids.splice(i,0,c); return c; }
  remove(){ const p=this.parent; if(p){ p.kids.splice(p.kids.indexOf(this),1); this.parent=null; } } addFilter(){} addShader(s){ this.shader=s; } isDisposed(){ return false; } kill(){ this.remove(); } }
// (a list read before its start is nothing here, but it crashes the game)
for(let i=1;i<=64;i++) Object.defineProperty(Array.prototype, -i, { get(){ throw new Error("a list is read at -"+i); }, set(){ throw new Error("a list is written at -"+i); } });
Math.calculateSpeed=(x,y)=>Math.sqrt(x*x+y*y);
const G={ Math, Container:{create:()=>new Node()}, Sprite:{create:()=>{ const n=new Node(); n.currentAnimation=null; n.currentFrame=1; return n; }},
  SolidColorShader:function(){ this.color=0; }, HsbcColorFilter:function(){}, Random:{getFloat:(a,b)=>a+Math.random()*(b-a)},
  CollisionBoxType:{CUSTOMA:"CUSTOMA",CUSTOMB:"CUSTOMB"}, CState:{STAND:"STAND"}, MatchEvent:{TICK_END:"tickEnd"}, CameraEvent:{UPDATED:"updated"},
  VfxStats:function(o){ Object.assign(this,o); }, VfxLayer:{}, Engine:{log:l=>logged.push(l)} };
let logged=[], listeners={}, frame=0, moving=true, drawer=null;
const camera={ getZoomScaleX:()=>1, getX:()=>0, getY:()=>0, getForegroundContainer:()=>new Node(), addEventListener:(e,f)=>{listeners[e]=f;}, removeEventListener(){} };
const stage={ getForegroundEffectsContainer:()=>new Node(), getCharactersBackContainer:()=>new Node() };
function load(path, self){
  const js=trailToJs(fs.readFileSync(path,'utf8'));
  const names=Object.keys(G);
  return new Function('self','match','stage',...names, js+(path===drawPath?'\nconst make=makeLayer; makeLayer=(set,look)=>{ const l=make(set,look); if(l) l.look=look; return l; };':'')+'\n;return {initialize, update: typeof update!=="undefined"?update:null, trails: ()=>typeof trails!=="undefined"?trails:null, updateTrails: typeof updateTrails!=="undefined"?updateTrails:null};')(self, match, stage, ...names.map(n=>G[n]));
}
const match={ getCamera:()=>camera, addEventListener:(e,f)=>{listeners[e]=f;}, removeEventListener(){},
  createVfx:()=>({playFrame:()=>{}, getViewRootContainer:()=>new Node()}),
  createCustomApiObject:(content, owner)=>{ drawer=load(drawPath, {getOwner:()=>owner, getResource:()=>({getContent:id=>id})}); drawer.initialize(); } };
const modes=["COMET_TRAIL","ATTACK_TRAIL_SWOOSH","ATTACK_TRAIL_LUNGE","ATTACK_TRAIL_FLARE","ATTACK_TRAIL_ARC","SWORD_TRAIL","SWORD_TRAIL_BOLD","SWORD_TRAIL_TORNTAILS","SWORD_TRAIL_FLAMES","SWORD_TRAIL_SSF2","SWORD_TRAIL_TEXTURE","SWORD_DIRECT","SWORD_DIRECT_BOLD","SWORD_DIRECT_TORNTAILS","SWORD_DIRECT_FLAMES","SWORD_DIRECT_TEXTURE","SWORD_DIRECT_SSF2","STABBED","AGAIN","MINE","CARRIED","OWN","THRUST","GREY","CUSTOM","ALLCUSTOM","ALLMINE"];
const trailLooks=[{name:"MINE", mode:"SWORD_TRAIL_BOLD", color:0xFF2020, size:1.3, length:1.5, roundness:0.4}, {name:"CARRIED", mode:"COMET_TRAIL", color:0x000020}, {name:"STABBED", mode:"SWORD_DIRECT"}, {name:"AGAIN", mode:"SWORD_DIRECT"}, {name:"OWN", mode:"COMET_TRAIL", recipe:{shape:"comet", baseLength:9, texture:"trail_fire", glowSize:0.4}}, {name:"THRUST", mode:"ATTACK_TRAIL_LUNGE", recipe:{shape:"comet", thrust:true, baseLength:5, textureAhead:0.7, texture:"trail_fire"}}, {name:"GREY", mode:"SWORD_TRAIL", color:0xF0463C, recipe:{shape:"sword", baseLength:6, texture:"trail_fire", color:0xE8E8E8, drawnIn:0xE8E8E8}}];
const pose=()=>frame>4?frame-2:frame>1?frame-1:frame;      // (held for a frame, and at the start, before the trail has a point)
// what a trail is drawn with: the settings as worked out, and each layer: its place, and along its run (8 places) its width,
// colour and strength. a point's list here is one of the trail's points, there one of 64: between two of them it is taken as a line
const rgb=c=>[c>>16&255,c>>8&255,c&255];
function looks(t){
  const set=t.pictures, all=[];
  for(const l of set.layers){
    const on=s=>{ const p=(l.inCell?set.cellSides:l.sides)[s].parent; return [set.anchors.indexOf(p), set.bodies.indexOf(p)]; };
    if(l.image){ const over=l.strips[0].kids[1]; const k=over?over.alpha:0, c=over?rgb(over.shader.color):[0,0,0];
      all.push({kind:"image", on:[on(0),on(1)], colors:c.map(v=>255*(1-k)+v*k)}); continue; }
    if(l.frames>0){ all.push({kind:"sliced", on:[on(0),on(1)], stage:l.stage, offset:l.offset, wide:l.widths[0], alpha:l.alphas[0]}); continue; }
    const places=[0,1,2,3,4,5,6,7].map(i=>l.round?Math.round(i*53/7)/53:i/7), at=(list,p,of, run=Math.min(l.length,1)*(set.slots-1))=>{ const x=p*run, n=Math.min(Math.floor(x),list.length-2); return of(list[n])*(1-x+n)+of(list[n+1])*(x-n); };
    const solid=l.solid==null?1:l.solid, layer={kind:"line", on:[on(0),on(1)], length:l.length, offset:l.offset, pad:l.pad, from:l.from, prong:l.prong, glint:l.glint, glintTurn:l.glintTurn,
      is:[l.blade,l.round,l.crisp,l.pixels,l.hung,l.fades], stage:l.inCell?3:l.stage, widths:places.map(p=>at(l.widths,p,v=>v, l.look.widthAt?undefined:l.slotsLong-1))};     // (a width from its two ends runs over the layer's whole points)
    const strength=places.map(p=>at(l.alphas,p,v=>v)*solid);
    const strip=l.hung?(set.moon?l.sprites[0]:l.strips[0]):null;
    if(strip) for(const k of strip.kids) all.push({...layer, strength, part:{color:rgb(k.shader?k.shader.color:0xFFFFFF), solid:k.alpha, top:k.y, tall:k.scaleY*({feather:64,wide:16,ramp:64})[k.currentAnimation]}});
    // (dots lie five deep, and thin out over the last fifth there)
    else all.push({...layer, strength:strength.map((v,i)=>!l.round?v:places[i]>0.8?0:1-Math.pow(1-v,5)), colors:places.map(p=>[0,1,2].map(c=>l.colors?at(l.colors,p,v=>rgb(v)[c]):rgb(l.tints[0]?l.tints[0].color:0xFFFFFF)[c]))});
  }
  return {settings:t.settings, layers:all};
}
let out="";
for(const mode of modes){
  frame=0; logged=[]; listeners={};
  const all=/^ALL/.test(mode), recipe=/CUSTOM/.test(mode)?{shape:"sword", baseLength:7, color:0x9AF0FF, colors:[0x9AF0FF,0x48B4F0,0xFFFFFF,0xDDF8FF], streaks:3, rimWidth:5, glowSize:0.7, crescent:0.6, wisps:0.1}:null;
  const owner={ exports:{ trailLooks, trailDefaults:!all?null:recipe?{mode:"CUSTOM", recipe}:{mode:"MINE", length:0.7, roundness:1}, trails:[{move:"swing", mode:all?null:mode, recipe:all?null:recipe, frontBox:"CUSTOMB", backBox:"CUSTOMA"}] }, getGameObjectStat:()=>1, getAnimation:()=>"swing", getHitstop:()=>0,
    getCurrentFrame:()=>frame, getTotalFrames:()=>30, hasAnimation:a=>a==="swing",
    getCollisionBoxes:t=>mode==="AGAIN"?(t==="CUSTOMB"&&moving?[{x:[20, 45, 45, 30, 20, 50, 50, 20, 50, 50, 50, 50][frame-1]-20,y:-30,width:40,height:8,rotation:0,pivotX:0,pivotY:0}]:[]):mode==="STABBED"?(t==="CUSTOMB"&&moving?[{x:[20, 18, 14, 45, 62, 62, 50, 50, 50, 44, 44, 44][frame-1]-20,y:-30,width:40,height:8,rotation:0,pivotX:0,pivotY:0}]:[]):mode==="CARRIED"?(t==="CUSTOMB"&&moving?[{x:-10,y:-10,width:20,height:20,rotation:0,pivotX:0,pivotY:0}]:[]):(t!==(frame>=8&&frame<=10?"CUSTOMA":"CUSTOMB")||!moving)?[]:[{x:10+pose()*1.7,y:-40-pose()*0.9,width:pose()===5?18:70,height:12,rotation:-60+pose()*17.3,pivotX:0,pivotY:6}],
    getEcbHeadY:()=>-80, isOnFloor:()=>frame>5, inState:()=>false, isFacingRight:()=>mode==="CARRIED"||mode==="AGAIN"||frame<(mode==="STABBED"?8:6), getX:()=>mode==="STABBED"?frame*-6:frame*3, getY:()=>0 };
  load(ctlPath, {getOwner:()=>owner, getResource:()=>({getContent:id=>id})}).initialize();
  out+="MODE "+mode+"\n";
  for(let i=1;i<=20;i++){
    frame=i; moving=i<=12; if(listeners.updated) listeners.updated(); listeners.tickEnd();
    const t=drawer.trails()[0]; const rec={pl:t.pointsLaid, tail:t.tailAt, pts:[], drawn:false};
    if(t.pictures){ const ps=t.pictures; for(let q=0;q<Math.min(t.pointsLaid,t.slots);q++) rec.pts.push([ps.x[q],ps.y[q],ps.acrossX[q],ps.acrossY[q],ps.size[q],ps.pathLength[q],ps.behind[q]?1:0]);
      rec.set=[ps.fade, t.heldFade, t.carried, t.anchorX, t.anchorY, t.pointX, t.pointY, t.lit]; rec.drawn=!ps.hidden&&ps.layers.some(l=>l.fade>0&&l.showing.some(s=>s)); }
    if((/DIRECT|STABBED|AGAIN/.test(mode)&&!/TEXTURE/.test(mode))&&t.pictures&&!t.pictures.hidden){ const l=t.pictures.layers.filter(l=>l.blade&&!l.glint).pop(), xs=[], ys=[];
      l.sprites.forEach((p,n)=>{ if(!l.showing[n]) return; const a=p.rotation*Math.PI/180;
        for(const [u,v] of [[-32,-2],[32,-2],[-32,2],[32,2]]){ xs.push(p.x+u*p.scaleX*Math.cos(a)-v*p.scaleY*Math.sin(a)); ys.push(p.y+u*p.scaleX*Math.sin(a)+v*p.scaleY*Math.cos(a)); } });
      if(xs.length) rec.spans=[Math.min(...xs),Math.min(...ys),Math.max(...xs),Math.max(...ys)]; }
    if(mode==="THRUST"&&t.pictures&&!t.pictures.hidden){ const l=t.pictures.layers.find(l=>l.image), xs=[], ys=[];
      l.sprites.forEach((p,n)=>{ if(!l.showing[n]) return; const a=p.rotation*Math.PI/180, b=l.strips[n].rotation*Math.PI/180;
        for(const [u,v] of [[0,0],[64,0],[0,64],[64,64]]){ const x=(u*Math.cos(b)-v*Math.sin(b))*p.scaleX, y=(u*Math.sin(b)+v*Math.cos(b))*p.scaleY; xs.push(p.x+x*Math.cos(a)-y*Math.sin(a)); ys.push(p.y+x*Math.sin(a)+y*Math.cos(a)); } });
      if(xs.length) rec.spans=[Math.min(...xs),Math.min(...ys),Math.max(...xs),Math.max(...ys)]; }
    // (the blade is seen end-on for a frame, its box too short to swing: every piece still has a place)
    if(t.pictures) for(const l of t.pictures.layers) for(const p of [...l.sprites, ...(l.strips||[])]) if(p&&![p.x,p.y,p.scaleX,p.scaleY,p.rotation].every(isFinite)) throw new Error(mode+" frame "+i+": a piece has no place");
    out+=JSON.stringify(rec)+"\n";
  }
  out+="LOOK "+JSON.stringify(looks(drawer.trails()[0]))+"\n";
  out+="LOG "+logged.join("|")+"\n";
}
process.stdout.write(out);
