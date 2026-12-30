// what Live and an export tell the page, and what a project read again sends to the match, through the page's own functions
// usage: node live.js <repo>
const fs=require('fs'), vm=require('vm'), assert=require('assert'), R=process.argv[2]+'/src/ui/', text={}; ['dock_glass', 'project_palette'].forEach(f=>{ text[f]=fs.readFileSync(R+f+'.js', 'utf8'); });
const same=(a, b)=>assert.strictEqual(JSON.stringify(a), JSON.stringify(b));
const grab=(t, a)=>{ const i=t.indexOf(a); if(i<0) throw Error('the page has no '+a); const m=/\n  (?=function |\/\/ |const |let |window\.)/g; m.lastIndex=i; const e=m.exec(t); return t.slice(i, e?e.index:t.length); };
const said=[], at={}, el=id=>at[id]=at[id]||{ classList:{ contains:()=>true } };
const ctx={ window:{}, TRAIL:{ liveOn:true, liveKind:'character' }, LIVE:{}, $:el, toast:(t, k)=>said.push([k, t]), dkReveal:id=>said.push(['shown', id]), trailFail:t=>said.push(['err', t]) };
vm.createContext(ctx);
vm.runInContext([...['function trailSaid(', 'function warnSaid(', 'function liveStale('].map(n=>grab(text.dock_glass, n)),
  ...['function projTests(', 'window.onTrailLeft=', 'const LIVE_KEYS=', 'function liveLoops('].map(n=>grab(text.project_palette, n)), 'window.keys=LIVE_KEYS'].join('\n;'), ctx);
const T=ctx.TRAIL, told=f=>{ said.length=0; f(); return said.slice(); };

// an export with nothing left out is one line; what it left out is a warning each, with the console brought up
same(told(()=>ctx.trailSaid({ exported:'exported hero', exportWarnings:[] })), [['ok', 'exported hero']]);
same(told(()=>ctx.trailSaid({ exported:'exported hero', exportWarnings:['a', 'b'] })), [['ok', 'exported hero'], ['warn', 'a'], ['warn', 'b'], ['shown', 'console']]);

// Live says the changes the match is without, and nothing when no line is new
same(told(()=>ctx.window.onTrailLeft('{"left":["x"],"warnings":[],"missing":2}')), [['warn', 'Live plays the project without these changes:'], ['warn', 'x'], ['shown', 'console']]);
same([told(()=>ctx.window.onTrailLeft('{"left":[],"warnings":[],"missing":2}')), ctx.LIVE.missing], [[], 2]);
same([told(()=>ctx.window.onTrailLeft('{"warnings":["w"]}')), ctx.LIVE.missing], [[['warn', 'w'], ['shown', 'console']], 2]);

// files changed on disk are the match's to take: a text, a file come or gone, a picture. a read of the same files is not
const was={ files:[{ path:'a.png', size:1 }], imageStamps:{ g:'1' } }, now=more=>Object.assign({ files:[{ path:'a.png', size:1 }], imageStamps:{ g:'1', h:'1' } }, more);
same([ctx.liveStale(was, now(), []), ctx.liveStale(was, now(), ['s.hx']), ctx.liveStale(was, now({ files:[] }), []), ctx.liveStale(was, now({ imageStamps:{ g:'2' } }), [])], [false, true, true, true]);

// the Testing rows are the ones Live uses for the project
const tests=(types, fighter)=>ctx.projTests({ run:{ fighter:fighter } }, { content:types.map(t=>({ id:t, type:t })) });
same([tests(['character', 'stage']), tests([], 'hero'), tests(['music', 'stage']), tests(['music']), tests(['music', 'assist']), tests([])], [['stage'], ['stage'], ['fighter'], ['fighter'], ['fighter', 'stage'], ['fighter', 'stage']]);

// the loop names the animation it plays, and nothing where it plays none
T.liveMove='effects/Main::idle'; assert.strictEqual(ctx.liveLoops(), 'idle'); T.liveHandOnly=true; assert.strictEqual(ctx.liveLoops(), ''); T.liveHandOnly=false; T.liveKind='assist'; assert.strictEqual(ctx.liveLoops(), '');

// a controller's shoulder buttons are apart: one grabs, the other is strong, as the right stick is
same(ctx.window.keys.filter(k=>/[LR]B/.test(k[2])), [['grab', [], 'RB'], ['strong', [], 'LB, right stick']]);
