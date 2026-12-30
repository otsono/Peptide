// what a flip, an align and a drag of a corner do to the keyframes of an animation, what Save is given of them, and what
// a trail picked with other layers brings
// usage: node placed.js <repo>
const fs=require('fs'), vm=require('vm'), assert=require('assert'), text=fs.readFileSync(process.argv[2]+'/src/ui/editor.js', 'utf8');
const grab=n=>{ const i=text.indexOf('function '+n+'('); if(i<0) throw Error('the page has no '+n); const m=/\n  (?=function |\/\/ |const |let |window\.)/g; m.lastIndex=i; const e=m.exec(text); return text.slice(i, e?e.index:text.length); };
const ctx={ TRAIL:{ sims:{}, imgs:{}, frame:1, data:{ path:'p', moves:{} } }, ED:{ ops:{}, keys:{}, sel:null }, said:null };
['trailDraw', 'trailVars', 'trailLanes', 'trailStage', 'histMark', 'trailSaveShow', 'peerSoon', 'trailStatus'].forEach(n=>{ ctx[n]=()=>{}; });
Object.assign(ctx, { trailNow:()=>({ name:'jab', move:ctx.TRAIL.data.moves.jab }), edRebuild(){}, toast:t=>{ ctx.said=t; }, edCan:()=>true, edMaskOf:l=>l.mask||null, overKey:(stem, n)=>n, animCalled:String,
  // (a picture of 10 by 20: its art is 4 wide at the left, down to 2 short of the bottom)
  edSolid:s=>[[0, 0], [4, 0], [0, 18], [4, 18]].map(q=>[s.x+q[0]*s.scaleX, s.y+q[1]*s.scaleY]) });
vm.createContext(ctx);
vm.runInContext(['edFind', 'edOwnSym', 'edPut', 'edLayerOf', 'edKeyAt', 'edStarts', 'edKeysOr', 'edPlaced', 'edPicks', 'edHold', 'edGroup', 'edTrailOn', 'edGroupFree', 'edSized', 'edGroupCorners', 'edGroupGrip', 'edGroupSize', 'edLayerPick', 'edPickLays', 'edLaysPicked', 'edTrailLays', 'edTrailKeys', 'edTrailPick', 'edTargets', 'edPairs', 'edOutline', 'edBounds', 'edChange', 'edChanged', 'edMoved', 'edFloor', 'edAlign', 'edTurns', 'edMirror', 'edMirrorAll', 'edFlip', 'edFlipAnims', 'edFlipMore', 'edTween', 'edTweenCorner', 'edCorners']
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

// a corner of a group dragged: the other end stays, and every part is moved and sized alike
const cv={ setPointerCapture(){} }; Object.assign(ctx, { ED_GROUP_PAD:4, $:()=>cv, edSnapOn:()=>false, edPicCorners:s=>ctx.edCorners(Object.assign({}, s, { scaleX:s.scaleX*10, scaleY:s.scaleY*20 })), edLineWorld:e=>[e.x, e.y] }); ctx.TRAIL.geo={ Z:1 };
const pull=(from, to, shift, touch)=>{ const on=ctx.edGroupSize({ x:from[0], y:from[1], clientX:from[0], clientY:from[1], pointerType:touch }); if(on){ cv.onpointermove({ clientX:to[0], clientY:to[1], shiftKey:shift }); cv.onpointerup(); } return on; }, bounds=()=>{ const b=ctx.edBounds(ctx.edGroupFree(ctx.trailNow())); return [b.x0, b.y0, b.x1, b.y1]; };
const kinds=rotation=>open([layer('p', 'IMAGE', [pic(0, 0)]), layer('b', 'COLLISION_BOX', [box(20, 20, rotation, 10)]), layer('t', 'POINT', [{ x:10, y:0 }]), layer('n', 'LINE_SEGMENT', [{ points:[0, 0, 40, 10] }])]);
{ const [p, b, o, n]=kinds(0); pick(p, b, o, n); same(bounds(), [0, -20, 40, 20]); assert(!pull([20, 0], [30, 0]), 'the middle is no corner'); assert(pull([44, 24], [84, 44])); same(bounds(), [0, -20, 80, 40]);
  const s=p.keyframes[0].symbol, q=b.keyframes[0].symbol; same([s.x, s.y, s.scaleX, s.scaleY], [0, 10, 2, 1.5]); same([q.x, q.y, q.scaleX, q.scaleY, q.pivotX, q.pivotY], [40, -20, 40, 15, 20, 7.5]); same([o.keyframes[0].symbol.x, o.keyframes[0].symbol.y], [20, 10]); same(n.keyframes[0].symbol.points, [0, 10, 80, 25]); }
{ const ls=kinds(0); pick(...ls); pull([-4, -24], [-4, 16]); same(bounds(), [0, 18, 40, 20]); }
{ const ls=kinds(0); pick(...ls); pull([44, 24], [84, 24], true); same(bounds(), [0, -20, 60, 40]); }
{ const ls=kinds(30), was=(pick(...ls), bounds()), w=was[2]-was[0], h=was[3]-was[1]; pull([was[2]+4, was[3]+4], [was[2]+4+w, was[3]+4+h]); const is=bounds(); was.slice(0, 2).forEach((v, i)=>near(is[i], v, 'the corner across')); near((is[2]-is[0])/w, 2, 'twice as wide'); near((is[3]-is[1])/h, 2, 'twice as tall'); same(ls[1].keyframes[0].symbol.rotation, 30); }
// under a finger the middle of a small group still moves it, and the corner nearest is the one that sizes it
{ const ls=open([layer('b', 'COLLISION_BOX', [box(0, 20, 0, 0), box(0, 20, 0, 0)])]); pick(...ls); assert(!pull([10, -15], [20, 0], false, 'touch')); assert(pull([19, -11], [39, -1], false, 'touch')); same(bounds(), [0, -20, 40, 0]); ctx.TRAIL.frame=9; assert(!pull([44, 4], [50, 4]), 'past the end nothing is drawn to pull'); ctx.TRAIL.frame=1; }
// a locked layer stays as it is
{ const [p, b]=open([layer('p', 'IMAGE', [pic(0, 0)]), layer('b', 'COLLISION_BOX', [box(20, 20, 0, 0)], false, { locked:true })]); pick(p, b); pull([14, 24], [24, 44]); same([p.keyframes[0].symbol.scaleX, b.keyframes[0].symbol.scaleX], [2, 20]); }

// a trail picked by its name is both its boxes on every frame; one frame of it is the box there, even when that is only one
Object.assign(ctx, { trailBoxKey:k=>k, edTrails:()=>[{ i:0, live:{ front:'F', back:'B' } }], edSelect:sel=>{ ctx.ED.sel=sel; if(ctx.ED.laysFor!==(sel&&sel.id)) ctx.ED.lays=null; ctx.ED.laysFor=null; }, trailSeek:n=>{ ctx.TRAIL.frame=n; } });
{ const [p]=open([layer('p', 'IMAGE', [pic(0, 0), pic(1, 0)]), layer('f', 'COLLISION_BOX', [box(0, 9, 0, 0), null], false, { kind:'F' }), layer('b', 'COLLISION_BOX', [null, box(5, 9, 0, 0)], false, { kind:'B' }), layer('h', 'COLLISION_BOX', [box(9, 9, 0, 0)], false, { kind:'HIT_BOX' })]);
  const ids=()=>[...ctx.edGroup(ctx.trailNow())].map(x=>x.key.id); ctx.TRAIL.frame=6; ctx.ED.sel={ kind:'trail', entry:0 }; same(ids(), []); ctx.ED.sel.boxes=true; same(ids(), ['b1']); ctx.TRAIL.frame=1; same(ids(), ['f0']); ctx.TRAIL.frame=9; same(ids(), []); ctx.TRAIL.frame=1;
  ctx.edTrailPick(0, false); same([ids(), ctx.ED.sel.kind], [['f0', 'b1'], 'trail']); ctx.edLayerPick('p', true); same(ids(), ['p0', 'p1', 'f0', 'b1']); ctx.edTrailPick(0, true); same(ids(), ['p0', 'p1']); ctx.edTrailPick(0, true); same(ids(), ['p0', 'p1', 'f0', 'b1']);
  ctx.edTrailPick(0, false); ctx.edLayerPick('h', false, true); same(ids(), ['f0', 'b1', 'h0']); ctx.edTrailPick(0, false); ctx.edLayerPick('p', false, true); same(ids(), ['p0', 'p1', 'f0', 'b1']);
  ctx.edFlip(); assert(p.keyframes.every(k=>k.symbol.scaleX===-1)); }
