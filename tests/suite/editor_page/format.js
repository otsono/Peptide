// what the page offers in a project, by what the format it is kept in can carry (`edCan`)
// usage: node format.js <repo>
const fs=require('fs'), vm=require('vm'), assert=require('assert'), R=process.argv[2]+'/src/ui/', text={}; ['editor', 'project_palette'].forEach(f=>{ text[f]=fs.readFileSync(R+f+'.js', 'utf8'); });
const grab=(t, a)=>{ const i=t.indexOf(a); if(i<0) throw Error('the page has no '+a); const m=/\n  (?=function |\/\/ |const |let |window\.)/g; m.lastIndex=i; const e=m.exec(t); return t.slice(i, e?e.index:t.length); };
const POINTS='layers/[]/pluginMetadata/com.fraymakers.FraymakersMetadata/pointType';
const manifest={ resourceId:'thing', content:[{ id:'hero', type:'character', name:'Hero', scriptId:'heroScript' }] };
let menu=[], cats=[], stage=true;
const ctx={ TRAIL:{ data:{ projectFile:'a.fraytools', formatKeys:{ entity:{ [POINTS]:['AUTOLINK_POINT', 'CUSTOM_BOX_A', 'ENTRANCE_POINT', 'PIVOT_POINT'] } } } }, PAL_ICONS:{}, trailEsc:String, trailKitWhyNot:()=>'no', stageOpen:()=>stage, ctxOpen:(at, list)=>{ cats=list.filter(i=>i.sub).map(i=>[i.label, i.sub.map(k=>k.label)]); menu=list.flatMap(i=>i.sub?i.sub.map(k=>k.label):[i.label||i.title]); }, projNow:f=>f.endsWith('manifest.json')?manifest:{ publishFolders:[] } };
vm.createContext(ctx);
vm.runInContext([...['const ED_OWN_BOXES=', 'const ED_LINK_POINTS=', 'const ED_KINDS=', 'const ED_STAGE_KINDS=', 'function edKindSay(', 'function edLayerMenu('].map(n=>grab(text.editor, n)),
  ...['function edCan(', 'const PROJ_MANIFEST=', 'const PROJ_FORMS=', 'function projFormOf(', 'function projTests(', 'function projPropsHtml('].map(n=>grab(text.project_palette, n))].join('\n;'), ctx);
const offered=can=>{ ctx.TRAIL.data.can={ points:can, stagePieces:can, manifestLinks:can }; ctx.edLayerMenu(); return [menu, ctx.projPropsHtml()]; };

// (a package's stage takes a point, and no other new piece)
ctx.TRAIL.data.can={ points:true, stagePieces:false }; ctx.edLayerMenu();
['Entrance Point', 'Line Segment', 'Camera Box', 'Death Box'].forEach((l, i)=>assert.strictEqual(menu.includes(l), !i, l));

const [all, settings]=offered(true), [some, few]=offered(false);
['Entrance Point', 'Line Segment', 'Camera Box', 'Death Box'].forEach(l=>assert.deepStrictEqual([all.includes(l), some.includes(l)], [true, false], l));
['Picture', 'Label'].forEach(l=>assert(all.includes(l)&&some.includes(l), l));
['resource id', "'scriptId'", "'type'", 'projContentAdd', 'projContentDrop'].forEach(t=>assert.deepStrictEqual([settings.includes(t), few.includes(t)], [true, false], t));
["'name'", "'description'", 'Publish folders'].forEach(t=>assert(settings.includes(t)&&few.includes(t), t));

// (each kind of layer on what it is for: a stage's own on a stage, the rest on everything else, and in a package only what it can keep)
const same=(a, b)=>assert.strictEqual(JSON.stringify(a), JSON.stringify(b));      // (what the page makes is of its own realm)
const kinds=['Collision Body', 'Autolink Point', 'Pivot Point', 'Named Point', 'Entrance Point', 'Shadow Light Point', 'Camera Anchor Box', 'Absorb Box', 'Counter Box', 'Hurt Box', 'None', 'Item Box', 'Homing Box', 'Shield Box'];
const has=(on, can)=>{ stage=on; ctx.TRAIL.data.can=can; ctx.edLayerMenu(); return kinds.filter(k=>menu.includes(k)); };
const fm={ points:true, autolinkPoints:true, stagePieces:true, collisionBody:true, plainKinds:true }, ssf2={ points:true, ownBoxes:true };
const own=['Shield Box', 'Projectile Shield Box', 'Homing Box', 'Projectile Lock Box', 'Item Box', 'Catch Box', 'Hat Box', 'Camera Box'];
const shared=['Hit Box', 'Hurt Box', 'Grab Box', 'Ledge Grab Box', 'Reflect Box', 'Absorb Box', 'Counter Box'], custom=['Custom Box A', 'Custom Box B', 'Custom Box C'];
same(has(false, fm), ['Collision Body', 'Autolink Point', 'Pivot Point', 'Absorb Box', 'Counter Box', 'Hurt Box', 'None']);
same(cats, [['Boxes', shared.concat(custom, 'None')], ['Points', ['Autolink Point', 'Grab Hold Point', 'Ledge Hold Point', 'Custom Point A', 'Custom Point B', 'Custom Point C', 'Pivot Point']]]);
has(true, fm); same(cats, [['Boxes', ['Camera Box', 'Camera Anchor Box', 'Death Box', 'None']], ['Points', ['Entrance Point', 'Respawn Point', 'Shadow Light Point']]]);
same(has(false, ssf2), ['Absorb Box', 'Counter Box', 'Hurt Box', 'Item Box', 'Homing Box', 'Shield Box']);
same(cats, [['Boxes', shared.concat(own, custom)], ['Points', ['Grab Hold Point']]]);
has(true, ssf2); same(cats, [['Points', ['Entrance Point', 'Respawn Point', 'Named Point']]]);
