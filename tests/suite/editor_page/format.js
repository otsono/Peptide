// what the page offers in a project, by what the format it is kept in can carry (`edCan`)
// usage: node format.js <repo>
const fs=require('fs'), vm=require('vm'), assert=require('assert'), R=process.argv[2]+'/src/ui/', text={}; ['editor', 'project_palette'].forEach(f=>{ text[f]=fs.readFileSync(R+f+'.js', 'utf8'); });
const grab=(t, a)=>{ const i=t.indexOf(a); if(i<0) throw Error('the page has no '+a); const m=/\n  (?=function |\/\/ |const |let |window\.)/g; m.lastIndex=i; const e=m.exec(t); return t.slice(i, e?e.index:t.length); };
const POINTS='layers/[]/pluginMetadata/com.fraymakers.FraymakersMetadata/pointType';
const manifest={ resourceId:'thing', content:[{ id:'hero', type:'character', name:'Hero', scriptId:'heroScript' }] };
let menu=[], stage=true;
const ctx={ TRAIL:{ data:{ projectFile:'a.fraytools', formatKeys:{ entity:{ [POINTS]:['AUTOLINK_POINT', 'CUSTOM_BOX_A', 'ENTRANCE_POINT', 'PIVOT_POINT'] } } } }, PAL_ICONS:{}, trailEsc:String, trailKitWhyNot:()=>'no', stageOpen:()=>stage, ctxOpen:(at, list)=>{ menu=list.map(i=>i.label||i.title); }, projNow:f=>f.endsWith('manifest.json')?manifest:{ publishFolders:[] } };
vm.createContext(ctx);
vm.runInContext([...['const ED_BOXES=', 'const ED_STAGE_BOXES=', 'function edLayerMenu('].map(n=>grab(text.editor, n)),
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
const kinds=['Collision Body', 'Autolink Point', 'Pivot Point', 'Entrance Point', 'Camera Anchor Box', 'Absorb Box', 'Counter Box', 'Hurt Box'];
const has=(on, can)=>{ stage=on; ctx.TRAIL.data.can=can; ctx.edLayerMenu(); return kinds.filter(k=>menu.includes(k)); };
const fm={ points:true, autolinkPoints:true, stagePieces:true, collisionBody:true }, ssf2={ points:true };
assert.deepStrictEqual(has(false, fm), ['Collision Body', 'Autolink Point', 'Pivot Point', 'Absorb Box', 'Counter Box', 'Hurt Box']);
assert.strictEqual(menu.filter(l=>l==='Custom Box A').length, 2);
assert(menu.indexOf('Collision Box')<menu.indexOf('Point'));
assert.deepStrictEqual(has(true, fm), ['Entrance Point', 'Camera Anchor Box']);
assert.deepStrictEqual(has(false, ssf2), ['Pivot Point', 'Absorb Box', 'Counter Box', 'Hurt Box']);
assert.deepStrictEqual(has(true, ssf2), ['Pivot Point', 'Entrance Point']);
