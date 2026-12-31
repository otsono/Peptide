// edits of an animation's layers through the page's own functions, and what Save would send of them
// usage: node shapes.js <repo>
const fs=require('fs'), vm=require('vm'), assert=require('assert'), R=process.argv[2]+'/src/ui/', text={}; ['editor', 'project_palette', 'script_editor'].forEach(f=>{ text[f]=fs.readFileSync(R+f+'.js', 'utf8'); });
// (what the page makes is of its own realm: compared as text)
const same=(a, b)=>assert.strictEqual(JSON.stringify(a), JSON.stringify(b));
const grab=(t, n)=>{ const i=t.indexOf('function '+n+'('); if(i<0) throw Error('the page has no '+n); const m=/\n  (?=function |\/\/ |const |let |window\.)/g; m.lastIndex=i; const e=m.exec(t); return t.slice(i, e?e.index:t.length); };
const line=(t, a, b)=>{ const i=t.indexOf(a); if(i<0) throw Error('the page has no '+a); return t.slice(i, t.indexOf(b, i)+b.length); };
const ctx={ TRAIL:{ edits:{}, docs:{}, sims:{}, data:null, frame:1, over:null }, ED:{ sel:null, ops:{}, shapes:{}, orig:{}, tops:{} }, filled:0, menu:null };
['trailDraw', 'trailVars', 'trailLanes', 'trailStage', 'trailSaveShow', 'histMark', 'peerSoon', 'trailCodeFlush', 'sndInfo'].forEach(n=>{ ctx[n]=()=>{}; });
Object.assign(ctx, { window:{ addEventListener(){} }, document:{ addEventListener(){}, querySelectorAll:()=>[] }, addEventListener(){}, $:()=>null, trailCodeFill:()=>{ ctx.filled++; }, trailNow:()=>({ name:'jab', move:ctx.TRAIL.data.moves.jab }), stageOpen:()=>false, trailKitWhyNot:()=>'none', edCan:()=>true, ctxOpen:(at, rows)=>{ ctx.menu=rows; },
  edRebuild:move=>move.layers.forEach(l=>{ let at=0; l.keyframes.forEach(k=>{ k.start=at; at+=k.length; }); }) });
ctx.peerAny=()=>false; vm.createContext(ctx);
vm.runInContext([text.script_editor, line(text.editor, 'const ED_AS3_HIT=', '};'), line(text.editor, 'const ED_OWN_BOXES=', '};'), line(text.editor, 'const ED_LINK_POINTS=', '];'), line(text.editor, 'const ED_KINDS=', '\n  ];'), line(text.editor, 'const ED_STAGE_KINDS=', '\n  ];'), line(text.project_palette, 'const SND=', '} };'),
  ...['edUid', 'edPristine', 'edTouch', 'edShaped', 'edLayerOf', 'edLayerAdd', 'edLayerDuplicate', 'edKeyInsert', 'edBlank', 'edStarts', 'edKeysOr', 'edPart', 'edTrailOn', 'edKeyCopy', 'edClip', 'edKeyPaste', 'edKindSay', 'edLayerMenu', 'edKeyAt', 'edFind', 'edBoxPrefix', 'edBoxName', 'edOwnSym', 'edPut', 'edSet', 'edHitFind', 'edHitStats', 'edHitWrite', 'edHitSet', 'frameDoc', 'codeKeep'].map(n=>grab(text.editor, n)),
  ...['sndLang', 'edScriptLang', 'sndLine', 'edKeyAtFrame', 'edSoundCode', 'edSoundTold', 'edSoundAdd', 'edSoundRemove', 'edSoundMove', 'edEntityBatch', 'trailBoxesTaken'].map(n=>grab(text.project_palette, n))].join('\n;'), ctx);
const T=ctx.TRAIL, STATS='library/HitboxStats.hx', plays=id=>'AudioClip.play(self.getResource().getContent("'+id+'"));\n', key=(id, length, more)=>Object.assign({ id:id, start:0, length:length, symbol:null, name:null, code:null, tweened:false, pluginMetadata:{} }, more);
const open=layers=>{ Object.assign(ctx.ED, { ops:{}, shapes:{}, orig:{}, sel:null }); T.edits={}; T.docs={ [STATS]:'{\n\tjab: {\n\t\thitbox0: { damage: 7, angle: 40, note: [1, 2] }\n\t}\n}\n' };
  T.data={ files:[], entities:[{ file:'Hero', id:'hero' }], hitboxStats:{ hero:STATS }, moves:{ jab:{ entity:'Hero', name:'jab', total:6, layers:layers } }, formatKeys:{ entity:{ 'layers/[]/pluginMetadata/com.fraymakers.FraymakersMetadata/pointType':['AUTOLINK_POINT', 'ENTRANCE_POINT', 'PIVOT_POINT'] } } }; ctx.edRebuild(T.data.moves.jab); };
const code=id=>ctx.edEntityBatch().filter(b=>b.list==='keyframes'&&b.id===id&&'code' in b.set).map(b=>b.set.code), script=ks=>[{ id:'l', name:'Scripts', type:'FRAME_SCRIPT', kind:null, keyframes:ks }];

// a sound put on, taken off or moved from a keyframe the file has is a change of its code, over a script edit not saved yet
open(script([key('k1', 3, { code:'a();\n' }), key('k2', 3, { code:'b();\n'+plays('hit') })]));
ctx.edSet('keyframes', 'k1', { code:'typed();\n' }); T.boxKey='frame:jab|l|k1'; ctx.edSoundAdd('hit', 0);
same([code('k1'), ctx.filled], [['typed();\n'+plays('hit')], 1]);
ctx.edSoundRemove('l', 'k2', 'hit'); same(code('k2'), ['b();\n']);
open(script([key('k1', 3, { code:plays('hit') }), key('k2', 3, { code:'b();\n' })]));
{ const l=T.data.moves.jab.layers[0]; ctx.edSoundMove({ id:'hit', layer:l, key:l.keyframes[0], start:0 }, 3); }
same([code('k1'), code('k2')], [[''], ['b();\n'+plays('hit')]]);

// (the windows that may have the script open are told to show it again)
{ const told=[]; ctx.peerAny=()=>true; ctx.peerTell=()=>told.push('tell'); ctx.peerCall=(to, fn)=>told.push(fn); open(script([key('k1', 3, { code:'' })])); ctx.edSoundAdd('hit', 0); same(told, ['tell', 'trailCodeDrop']); ctx.peerAny=()=>false; }

// a keyframe cut in two is eased and stepped the same in both halves
open([{ id:'p', name:'Image 0', type:'IMAGE', kind:null, keyframes:[key('k1', 6, { tweened:true, tweenType:'EASE_OUT_CUBIC', pluginMetadata:{ mine:{ tweenStep:2 } } })] }]);
ctx.edKeyInsert('p', 3); { const [a, b]=T.data.moves.jab.layers[0].keyframes; same([b.tweened, b.tweenType, JSON.stringify(b.pluginMetadata)], [true, 'EASE_OUT_CUBIC', JSON.stringify(a.pluginMetadata)]); assert.notStrictEqual(a.pluginMetadata, b.pluginMetadata); }

// stats left by a layer since deleted are not the duplicate's, and one asked for before the stats are read waits for them
{ const hit=()=>[{ id:'h', name:'hitbox0', type:'COLLISION_BOX', kind:'HIT_BOX', index:0, keyframes:[key('k1', 6)] }];
  open(hit()); T.docs[STATS]='{\n\tjab: {\n\t\thitbox0: { damage: 5 },\n\t\thitbox1: { damage: 12, hitstop: 20 }\n\t}\n}\n'; ctx.edLayerDuplicate('h');
  const m=T.data.moves.jab; same(ctx.edHitStats(m, 'jab', m.layers[1]), { damage:5 });
  open(hit()); const text=T.docs[STATS]; T.docs={}; ctx.ED.statAsked={}; ctx.ipcSend=()=>{}; ctx.edLayerDuplicate('h'); same([T.data.moves.jab.layers.length, ctx.ED.dupWait.id], [1, 'h']);
  T.docs={ [STATS]:text }; ctx.edLayerDuplicate('h'); same(ctx.edHitStats(T.data.moves.jab, 'jab', T.data.moves.jab.layers[1]).damage, 7); }

// a hit box layer duplicated has its own number and stats: a change to them leaves the first one's
open([{ id:'h', name:'hitbox0', type:'COLLISION_BOX', kind:'HIT_BOX', index:0, keyframes:[key('k1', 6)] }, { id:'u', name:'hurtbox1', type:'COLLISION_BOX', kind:'HURT_BOX', index:1, keyframes:[key('k2', 6)] }]);
ctx.edLayerDuplicate('h'); { const m=T.data.moves.jab, copy=m.layers[1], stats=l=>{ const s=ctx.edHitStats(m, 'jab', l); return [s.damage, s.angle]; }; assert.strictEqual(copy.index, 1);
  same(stats(copy), [7, 40]); ctx.edHitSet(copy.id, 'damage', '12'); same([stats(m.layers[0]), stats(copy)], [[7, 40], [12, 40]]);
  assert.ok(T.edits['file:'+STATS].includes('note: [1, 2]')); ctx.edLayerDuplicate('h'); same(m.layers.map(l=>l.index), [0, 2, 1, 1]); }

// the kind picked in one of New Layer's menus is what is made
const pick=label=>ctx.menu.flatMap(r=>r.sub||[]).find(r=>r.label===label).act(); ctx.edLayerMenu(null);
pick('Pivot Point'); assert.strictEqual(T.data.moves.jab.layers.pop().kind, 'PIVOT_POINT');
// (named as the format names them)
['AUTOLINK_POINT', 'CAMERA_ANCHOR_BOX', 'CAMERA_ANCHOR_BOX', 'COUNTER_BOX'].forEach(k=>ctx.edLayerAdd(k==='AUTOLINK_POINT'?'POINT':'COLLISION_BOX', k));
same(T.data.moves.jab.layers.slice(-4).map(l=>l.name), ['autolinkpoint0', 'Camera Anchor Box 0', 'Camera Anchor Box 1', 'counterbox0']);
same(['Camera Anchor Box 2', 'left'].map(n=>ctx.edBoxName({ type:'COLLISION_BOX', kind:'CAMERA_ANCHOR_BOX' }, n)), ['Camera Anchor Box 2', 'Camera Anchor Box left']);
same(['AUTOLINK_POINT', 'CUSTOM_BOX_B', 'PIVOT_POINT'].map(k=>ctx.edBoxName({ type:'POINT', kind:k }, 'muzzle')), ['autolinkpoint muzzle', 'customboxb muzzle', 'muzzle']);
// (a box only SSF2 has is numbered among its own kind, and its name is free: the game never reads it)
ctx.edLayerMenu(null); ['Item Box', 'Item Box', 'Homing Box'].forEach(pick); same(T.data.moves.jab.layers.splice(-3).map(l=>[l.kind, l.type, l.name, l.index]), [['ITEM_BOX', 'COLLISION_BOX', 'itembox0', 0], ['ITEM_BOX', 'COLLISION_BOX', 'itembox1', 1], ['HOMING_BOX', 'COLLISION_BOX', 'homingbox0', 0]]);
same(ctx.edBoxName({ type:'COLLISION_BOX', kind:'ITEM_BOX' }, 'sword'), 'sword');
// (copied, it goes in no project whose format has none)
{ const was=T.data; open([{ id:'i', name:'itembox0', type:'COLLISION_BOX', kind:'ITEM_BOX', index:0, keyframes:[key('k1', 6)] }]); ctx.ED.sel={ kind:'layer', id:'i' }; ctx.ED.keys={ k1:1 }; ctx.trailLibrary=()=>{}; same(ctx.edKeyCopy(), 1);
  open([{ id:'h', name:'hurtbox0', type:'COLLISION_BOX', kind:'HURT_BOX', index:0, keyframes:[key('k2', 6)] }]); ctx.edCan=f=>f!=='ownBoxes'; same([ctx.edClip().length, ctx.edKeyPaste(), T.data.moves.jab.layers.length], [0, 0, 1]);
  ctx.edCan=()=>true; same([ctx.edKeyPaste(), T.data.moves.jab.layers.map(l=>l.kind)], [1, ['HURT_BOX', 'ITEM_BOX']]); T.data=was; }
// (one added after another is deleted takes the number that left free)
{ const L=T.data.moves.jab.layers; L.splice(L.findIndex(l=>l.name==='Camera Anchor Box 0'), 1); ctx.edLayerAdd('COLLISION_BOX', 'CAMERA_ANCHOR_BOX'); const l=L[L.length-1]; same([l.name, l.index], ['Camera Anchor Box 0', 0]); }
// (a custom point takes its kind from a new trail, as a box does)
T.data.moves.jab.layers=[{ id:'c', name:'customboxa0', type:'POINT', kind:'CUSTOM_BOX_A', keyframes:[] }]; T.home='Hero'; ctx.trailsOn=()=>[]; ctx.trailBoxKey=String; same(Object.values(ctx.trailBoxesTaken('Hero')), [1]);
