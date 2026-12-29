// what the page offers in a project, by what the format it is kept in can carry (`edCan`)
// usage: node format.js <repo>
const fs=require('fs'), vm=require('vm'), assert=require('assert'), R=process.argv[2]+'/src/ui/', text={}; ['editor', 'project_palette'].forEach(f=>{ text[f]=fs.readFileSync(R+f+'.js', 'utf8'); });
const grab=(t, a)=>{ const i=t.indexOf(a); if(i<0) throw Error('the page has no '+a); const m=/\n  (?=function |\/\/ |const |let |window\.)/g; m.lastIndex=i; const e=m.exec(t); return t.slice(i, e?e.index:t.length); };
const POINTS='layers/[]/pluginMetadata/com.fraymakers.FraymakersMetadata/pointType';
const manifest={ resourceId:'thing', content:[{ id:'hero', type:'character', name:'Hero', scriptId:'heroScript' }] };
let menu=[];
const ctx={ TRAIL:{ data:{ projectFile:'a.fraytools', formatKeys:{ entity:{ [POINTS]:['ENTRANCE_POINT'] } } } }, PAL_ICONS:{}, trailEsc:String, trailKitWhyNot:()=>'no', stageOpen:()=>true, ctxOpen:(at, list)=>{ menu=list.map(i=>i.label); }, projNow:f=>f.endsWith('manifest.json')?manifest:{ publishFolders:[] } };
vm.createContext(ctx);
vm.runInContext([...['const ED_BOXES=', 'function edLayerMenu('].map(n=>grab(text.editor, n)),
  ...['function edCan(', 'const PROJ_MANIFEST=', 'const PROJ_FORMS=', 'function projFormOf(', 'function projTests(', 'function projPropsHtml('].map(n=>grab(text.project_palette, n))].join('\n;'), ctx);
const offered=can=>{ ctx.TRAIL.data.can={ points:can, stagePieces:can, manifestLinks:can }; ctx.edLayerMenu(); return [menu, ctx.projPropsHtml()]; };

// (a package's stage takes a point, and no other new piece)
ctx.TRAIL.data.can={ points:true, stagePieces:false }; ctx.edLayerMenu();
['Entrance Point', 'Line Segment', 'Camera Box', 'Death Box'].forEach((l, i)=>assert.strictEqual(menu.includes(l), !i, l));

const [all, settings]=offered(true), [some, few]=offered(false);
['Entrance Point', 'Line Segment', 'Camera Box', 'Death Box'].forEach(l=>assert.deepStrictEqual([all.includes(l), some.includes(l)], [true, false], l));
['Picture', 'Label', 'Hurt Box'].forEach(l=>assert(all.includes(l)&&some.includes(l), l));
['resource id', "'scriptId'", "'type'", 'projContentAdd', 'projContentDrop'].forEach(t=>assert.deepStrictEqual([settings.includes(t), few.includes(t)], [true, false], t));
["'name'", "'description'", 'Publish folders'].forEach(t=>assert(settings.includes(t)&&few.includes(t), t));
