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
  remove(){ const p=this.parent; if(p){ p.kids.splice(p.kids.indexOf(this),1); this.parent=null; } } addFilter(){} addShader(){} isDisposed(){ return false; } kill(){ this.remove(); } }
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
  return new Function('self','match','stage',...names, js+'\n;return {initialize, update: typeof update!=="undefined"?update:null, trails: ()=>typeof trails!=="undefined"?trails:null, updateTrails: typeof updateTrails!=="undefined"?updateTrails:null};')(self, match, stage, ...names.map(n=>G[n]));
}
const match={ getCamera:()=>camera, addEventListener:(e,f)=>{listeners[e]=f;}, removeEventListener(){},
  createVfx:()=>({playFrame:()=>{}, getViewRootContainer:()=>new Node()}),
  createCustomApiObject:(content, owner)=>{ drawer=load(drawPath, {getOwner:()=>owner, getResource:()=>({getContent:id=>id})}); drawer.initialize(); } };
const modes=["COMET_TRAIL","ATTACK_TRAIL_SWOOSH","ATTACK_TRAIL_LUNGE","ATTACK_TRAIL_FLARE","ATTACK_TRAIL_ARC","SWORD_TRAIL","SWORD_TRAIL_BOLD","SWORD_TRAIL_TORNTAILS","SWORD_TRAIL_FLAMES","SWORD_TRAIL_SSF2","SWORD_TRAIL_TEXTURE","MINE","CARRIED","OWN","GREY","CUSTOM"];
const trailLooks=[{name:"MINE", mode:"SWORD_TRAIL_BOLD", color:0xFF2020, size:1.3, length:1.5, roundness:0.4}, {name:"CARRIED", mode:"COMET_TRAIL"}, {name:"OWN", mode:"COMET_TRAIL", recipe:{shape:"comet", baseLength:9, texture:"trail_fire", glowSize:0.4}}, {name:"GREY", mode:"SWORD_TRAIL", color:0xF0463C, recipe:{shape:"sword", baseLength:6, texture:"trail_fire", color:0xE8E8E8, drawnIn:0xE8E8E8}}];
const pose=()=>frame>4?frame-2:frame>1?frame-1:frame;      // (held for a frame, and at the start, before the trail has a point)
let out="";
for(const mode of modes){
  frame=0; logged=[]; listeners={};
  const owner={ exports:{ trailLooks, trails:[{move:"swing", mode, recipe:mode==="CUSTOM"?{shape:"sword", baseLength:7, color:0x9AF0FF, colors:[0x9AF0FF,0x48B4F0,0xFFFFFF,0xDDF8FF], streaks:3, rimWidth:5, glowSize:0.7, crescent:0.6, wisps:0.1}:null, frontBox:"CUSTOMB", backBox:"CUSTOMA"}] }, getGameObjectStat:()=>1, getAnimation:()=>"swing", getHitstop:()=>0,
    getCurrentFrame:()=>frame, getTotalFrames:()=>30, hasAnimation:a=>a==="swing",
    getCollisionBoxes:t=>mode==="CARRIED"?(t==="CUSTOMB"&&moving?[{x:-10,y:-10,width:20,height:20,rotation:0,pivotX:0,pivotY:0}]:[]):(t!==(frame>=8&&frame<=10?"CUSTOMA":"CUSTOMB")||!moving)?[]:[{x:10+pose()*1.7,y:-40-pose()*0.9,width:pose()===5?18:70,height:12,rotation:-60+pose()*17.3,pivotX:0,pivotY:6}],
    getEcbHeadY:()=>-80, isOnFloor:()=>frame>5, inState:()=>false, isFacingRight:()=>mode==="CARRIED"||frame<6, getX:()=>frame*3, getY:()=>0 };
  load(ctlPath, {getOwner:()=>owner, getResource:()=>({getContent:id=>id})}).initialize();
  out+="MODE "+mode+"\n";
  for(let i=1;i<=20;i++){
    frame=i; moving=i<=12; if(listeners.updated) listeners.updated(); listeners.tickEnd();
    const t=drawer.trails()[0]; const rec={pl:t.pointsLaid, tail:t.tailAt, pts:[], drawn:false};
    if(t.pictures){ const ps=t.pictures; for(let q=0;q<Math.min(t.pointsLaid,t.slots);q++) rec.pts.push([ps.x[q],ps.y[q],ps.acrossX[q],ps.acrossY[q],ps.size[q],ps.pathLength[q],ps.behind[q]?1:0]);
      rec.set=[ps.fade, t.heldFade, t.carried, t.anchorX, t.anchorY]; rec.drawn=!ps.hidden&&ps.layers.some(l=>l.showing.some(s=>s)); }
    // (the blade is seen end-on for a frame, its box too short to swing: every piece still has a place)
    if(t.pictures) for(const l of t.pictures.layers) for(const p of [...l.sprites, ...(l.strips||[])]) if(p&&![p.x,p.y,p.scaleX,p.scaleY,p.rotation].every(isFinite)) throw new Error(mode+" frame "+i+": a piece has no place");
    out+=JSON.stringify(rec)+"\n";
  }
  out+="LOG "+logged.join("|")+"\n";
}
process.stdout.write(out);
