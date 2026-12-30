// what a flip and an align do to the keyframes of an animation, and what Save is given of them
// usage: node placed.js <repo>
const fs=require('fs'), vm=require('vm'), assert=require('assert'), text=fs.readFileSync(process.argv[2]+'/src/ui/editor.js', 'utf8');
const grab=n=>{ const i=text.indexOf('function '+n+'('); if(i<0) throw Error('the page has no '+n); const m=/\n  (?=function |\/\/ |const |let |window\.)/g; m.lastIndex=i; const e=m.exec(text); return text.slice(i, e?e.index:text.length); };
const ctx={ TRAIL:{ sims:{}, imgs:{}, frame:1, data:{ path:'p', moves:{} } }, ED:{ ops:{}, keys:{}, sel:null }, said:null };
['trailDraw', 'trailVars', 'trailLanes', 'trailStage', 'histMark', 'trailSaveShow', 'peerSoon', 'trailStatus'].forEach(n=>{ ctx[n]=()=>{}; });
Object.assign(ctx, { trailNow:()=>({ name:'jab', move:ctx.TRAIL.data.moves.jab }), edRebuild(){}, toast:t=>{ ctx.said=t; }, edCan:()=>true, edMaskOf:l=>l.mask||null, overKey:(stem, n)=>n, animCalled:String,
  // (a picture of 10 by 20: its art is 4 wide at the left, down to 2 short of the bottom)
  edSolid:s=>[[0, 0], [4, 0], [0, 18], [4, 18]].map(q=>[s.x+q[0]*s.scaleX, s.y+q[1]*s.scaleY]) });
vm.createContext(ctx);
vm.runInContext(['edFind', 'edOwnSym', 'edPut', 'edLayerOf', 'edKeyAt', 'edStarts', 'edKeysOr', 'edPlaced', 'edPicks', 'edHold', 'edGroup', 'edTargets', 'edPairs', 'edOutline', 'edBounds', 'edChange', 'edChanged', 'edMoved', 'edFloor', 'edAlign', 'edTurns', 'edMirror', 'edMirrorAll', 'edFlip', 'edFlipAnims', 'edFlipMore', 'edTween', 'edTweenCorner', 'edCorners']
  .map(grab).join('\n;'), ctx);
const same=(a, b)=>assert.strictEqual(JSON.stringify(a), JSON.stringify(b)), near=(a, b, why)=>assert(Math.abs(a-b)<0.02, why+': '+a+' is not '+b);
const layer=(id, type, syms, tweened, more)=>Object.assign({ id:id, name:id, type:type, kind:null, keyframes:syms.map((s, i)=>({ id:id+i, start:i*4, length:4, symbol:s&&Object.assign({ $id:'s'+id+i, rotation:0 }, s), tweened:!!tweened, tweenType:'LINEAR' })) }, more);
const pic=(x, y)=>({ x:x, y:y, scaleX:1, scaleY:1, imageAsset:'a' }), box=(x, w, rotation, pivotX)=>({ x:x, y:-20, scaleX:w, scaleY:10, rotation:rotation, pivotX:pivotX, pivotY:5 });
const open=layers=>{ Object.assign(ctx.ED, { ops:{}, keys:{}, sel:null }); ctx.TRAIL.playing=false; ctx.TRAIL.data.moves={ jab:{ entity:'Hero', name:'jab', total:8, layers:layers } }; return layers; };
const pick=(...ls)=>{ ctx.ED.keys={}; ls.forEach(l=>l.keyframes.forEach(k=>{ ctx.ED.keys[k.id]=1; })); };

// a whole animation flipped is mirrored on every frame, between tweened keyframes as well, and all of it is given to Save
const at=(l, f)=>{ const [a, b]=l.keyframes, s=f<4?ctx.edTween(a.symbol, b.symbol, f/4, l.type):b.symbol; return ctx.edCorners(s).map(q=>[q[0], q[1]]); };
Object.entries({ 'a wider box':[box(0, 20, 0, 10), box(0, 40, 0, 20)], 'a turned box':[box(5, 20, 30, 10), box(9, 40, 30, 20)], 'a turning box':[box(5, 20, 0, 10), box(9, 20, 80, 10)], 'a box turning past 360':[box(5, 20, 350, 10), box(9, 20, 10, 10)] }).forEach(([name, syms])=>{
  const [l]=open([layer('b', 'COLLISION_BOX', syms, true)]), was=[0, 1, 2, 3, 4].map(f=>at(l, f)); ctx.edFlipAnims('Hero', ['jab']);
  was.forEach((c, f)=>{ const is=at(l, f); c.forEach(q=>assert(is.some(r=>Math.hypot(r[0]+q[0], r[1]-q[1])<0.02), name+', frame '+f)); });
  assert(l.keyframes.every(k=>Object.values(ctx.ED.ops).some(o=>o.id===k.symbol.$id&&o.field==='x')), name+' is saved');
});
// one keyframe of a turning lane flipped turns the short way to the one that is not
{ const [l]=open([layer('b', 'COLLISION_BOX', [box(5, 20, 0, 10), box(9, 20, 10, 10)], true)]); ctx.ED.sel={ kind:'layer', id:'b' }; ctx.edFlip(); same(l.keyframes.map(k=>k.symbol.rotation), [0, 10]); }

// several go to the stage by the first of them: feet under the origin, soles on the floor, the motion between them kept
{ const [p, h]=open([layer('p', 'IMAGE', [pic(50, 30), pic(53, 25)]), layer('h', 'COLLISION_BOX', [null, box(60, 5, 0, 0)])]); pick(p, h); ctx.edAlign();
  same(p.keyframes.map(k=>[k.symbol.x, k.symbol.y]), [[-2, -18], [1, -23]]); same([h.keyframes[1].symbol.x, h.keyframes[1].symbol.y], [8, -68]); }
// each by itself: a box starting partway through a held picture goes with the picture
{ const [p, h]=open([layer('p', 'IMAGE', [pic(50, 30), pic(53, 25)]), layer('h', 'COLLISION_BOX', [box(60, 5, 0, 0)])]); h.keyframes[0].start=2; pick(p, h); ctx.edStarts=()=>8; ctx.edAlign(true);
  same(p.keyframes.map(k=>[k.symbol.x, k.symbol.y]), [[-2, -18], [-2, -18]]); same(h.keyframes[0].symbol.x, 8); }
// a mask is not art: it moves with the picture and does not set the floor
{ const [p, m]=open([layer('p', 'IMAGE', [pic(50, 30)]), layer('m', 'IMAGE', [pic(50, 60)], false, { mask:'mask' })]); pick(p, m); ctx.edAlign(); same([p.keyframes[0].symbol.y, m.keyframes[0].symbol.y], [-18, 12]); }

// picked keyframes are a group on the stage until it plays, and again once it stops
{ const [p]=open([layer('p', 'IMAGE', [pic(0, 0), pic(1, 0)])]); pick(p); const n=()=>[ctx.edGroup(ctx.trailNow()).length, Object.keys(ctx.edPicks()).length]; same(n(), [2, 2]); ctx.TRAIL.playing=true; same(n(), [0, 0]); ctx.TRAIL.playing=false; same(n(), [2, 2]); }
