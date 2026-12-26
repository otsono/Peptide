// random projects and random edits of them in the Properties panel, through the page's own functions, judged by a trail settings
// script: a move that was not meant to change is drawn as it was, and one that was has just that change
// usage: node edits.js <repo> <TrailController.hx> <projects> <seed>
const fs=require('fs'), vm=require('vm'), R=process.argv[2]+'/', KIT=process.argv[3], N=+process.argv[4], SEED=+process.argv[5]||1;
let s=SEED; const rnd=()=>{ s=s+0x6D2B79F5|0; let t=Math.imul(s^s>>>15,1|s); t=t+Math.imul(t^t>>>7,61|t)^t; return ((t^t>>>14)>>>0)/4294967296; }, pick=a=>a[Math.floor(rnd()*a.length)];
const app=fs.readFileSync(R+'src/ui/app.js','utf8'), grab=(t,n)=>{ const i=t.indexOf('function '+n+'('), m=/\n[ \t]*(function |\/\/ |const |window\.)/g; m.lastIndex=t.indexOf('{',i); let e; const base=t.slice(t.lastIndexOf('\n',i)+1,i).length; while((e=m.exec(t))){ const ln=t.slice(e.index+1).match(/^[ \t]*/)[0].length; if(ln<=base) return t.slice(i,e.index); } return t.slice(i); };
const se=fs.readFileSync(R+'src/ui/script_editor.js','utf8'), lw=fs.readFileSync(R+'src/ui/look_wizard.js','utf8'), ed=fs.readFileSync(R+'src/ui/editor.js','utf8');
const between=(t,a,b)=>t.slice(t.indexOf(a),t.indexOf(b,t.indexOf(a)));
const ctx={ console, TRAIL:{edits:{},entry:0,data:null,sims:{}}, $:()=>({dataset:{doc:'entry:'+ctx.TRAIL.entry}}), toast(){}, trailVars(){}, trailLanes(){}, histSoon(){}, peerSoon(){}, requestAnimationFrame:()=>1, trailEsc:x=>x, document:{addEventListener(){},querySelectorAll:()=>[]}, window:{addEventListener(){}}, addEventListener(){}, entryGone:()=>false,
  appAsk:(a,b,bs)=>bs[1].act(), appPrompt:(a,b,c,f)=>f(ctx.NAME) }; vm.createContext(ctx);
vm.runInContext(se.replace(/^\s*\(function.*$/m,x=>x)+'\n;'+lw+'\n;'+grab(ed,'trailFields')+'\n;fxShow=()=>{}; trkSync=()=>{}; trkDraw=()=>{}; trailCodeOnDisk=k=>k==="looks"?TRAIL.data.looks:k==="defaults"?TRAIL.data.defaultsText:(TRAIL.data.entries[+k.slice(6)]||{}).text||""; fxCommit=(k,t)=>{ TRK.held=false; if(t===trailCodeOnDisk(k)) delete TRAIL.edits[k]; else TRAIL.edits[k]=t; }; lwSet=()=>({}); this.X={TRK,LW,trkSet,trkDrag,trkWear,trkReset,trkToo,trkShare,trkSave,trkLookDrop,trkScopeSet,trkText,trkFlat,trkMap,trkDefaults,trkAllText,trkMode,lwNumber,lwKeep,lwOut,lwDone,trkFalls,trkPut,fxText,fxParse,trailFields};', ctx);
const X=ctx.X, T=ctx.TRAIL;
const conv=(()=>{ const c={}; vm.createContext(c); vm.runInContext(app.slice(app.indexOf('function trailTokens('),app.indexOf('function trailRealm('))+';this.f=trailToJs;',c); return c.f; })();
const hx=fs.readFileSync(KIT,'utf8'), js=conv(hx), code=hx.replace(/\/\/.*$/gm,''), reads=w=>[...new Set([...code.matchAll(new RegExp(w.replace('.','\\.')+'([A-Za-z0-9]+)','g'))].map(m=>m[1]))];
const G={ CollisionBoxType:{CUSTOMB:'CUSTOMB',CUSTOMC:'CUSTOMC'} };
function game(defs, looks, entries){ const ev=t=>t&&t.trim()?new Function('CollisionBoxType','return ('+t+')')(G.CollisionBoxType):null; const owner={ exports:{ trailDefaults:ev(defs), trailLooks:ev(looks), trails:entries.map(ev) }, hasAnimation:()=>true }, log=[];
  const self={ getOwner:()=>owner, getResource:()=>({getContent:x=>x}) }; const eng=new Proxy({},{has:(t,k)=>typeof k==='string'&&!(k in globalThis)&&k!=='self',get:(t,k)=>k===Symbol.unscopables?undefined:k==='CollisionBoxType'?G.CollisionBoxType:k==='Engine'?{log:m=>log.push(m)}:k==='match'?{createCustomApiObject(){},addEventListener(){}}:undefined});
  new Function('self','match','Engine','CollisionBoxType', js+'\n;initialize();')(self,{createCustomApiObject(){},addEventListener(){}},{log:m=>log.push(m)},G.CollisionBoxType); return owner.exports.trailSettings.map(x=>{ const o=JSON.parse(JSON.stringify(x)); delete o.starTurn; delete o.spriteFilled; return o; }); }
const modes=(()=>{ const out={}; let m; const body=grab(hx,'modeChanges'), re=/case "([A-Z0-9_]+)":\s*return\s*/g; while((m=re.exec(body))){ let d=0,k=re.lastIndex; for(let q=k;;q++){ if(body[q]==='{')d++; if(q>body.length) throw Error('mode'); if(body[q]==='}'&&!--d){ out[m[1]]=body.slice(k,q+1).replace(/\/\/.*$/gm,'').replace(/\s+/g,' '); break; } } } if(!Object.keys(out).length) throw Error('no modes'); if(!out.CUSTOM) out.CUSTOM='{}'; return out; })();
const settings={}; for(const [k,least,most,start] of [['color'],['accent'],['size',0.7,1.35,1],['length',0.6,1.6,1],['opacity',0.65,1.15,1],['sparkles',0,1,0],['roundness',0,1,1]]) settings[k]={color:least===undefined,least:least??null,most,start:start??null,at:1};
const hex=()=>pick(['0xFF0000','0x00FF00','0x0000FF','0x123456']), val=k=>/olor|accent/.test(k)?hex():k==='sparkles'||k==='roundness'?pick(['0.2','0.5','0.8']):pick(['0.8','0.9','1.1','1.2']);
const REC=['{ shape: "sword", baseLength: 7, color: 0x9AF0FF, glowSize: 0.7, streaks: 3 }','{ shape: "comet", baseLength: 9, color: 0xF2D36B, strands: 3 }'], real=Object.keys(modes).filter(m=>m!=='CUSTOM'), KEYS=['color','size','length','opacity','sparkles','accent','roundness'];
const some=(p,ks=KEYS)=>ks.filter(()=>rnd()<p).map(k=>k+': '+val(k)), sprite=m=>/sprite: ""/.test(modes[m]||'')?['sprite: "pic'+Math.floor(rnd()*3)+'"']:[];
function mode(looks, D){ const r=rnd(); if(r<.3&&looks.length) return ['mode: "'+pick(looks)+'"']; if(r<.45) return ['mode: "CUSTOM"','recipe: '+pick(REC)]; const m=pick(real); return ['mode: "'+m+'"'].concat(D?[]:sprite(m)); }
const same=(a,b,skip=[])=>{ const ks=Object.keys(Object.assign({},a,b)).filter(k=>!skip.includes(k)&&JSON.stringify(a[k])!==JSON.stringify(b[k])); return ks; };
const v4=reads('all.').includes('recipe'); let bad=0, ran={};
for(let n=0;n<N&&bad<8;n++){
  const looks=['RED','NAVY'].filter(()=>rnd()<.7), lt=looks.length?'['+looks.map(l=>'{ name: "'+l+'", '+(rnd()<.3?['mode: "CUSTOM"','recipe: '+pick(REC)]:['mode: "'+pick(real.filter(m=>!sprite(m).length))+'"']).concat(some(.4)).join(', ')+' }').join(', ')+']':'';
  const dt=rnd()<.25?'':'{ '+(rnd()<.6?mode(looks, true).filter(x=>v4||!/^recipe/.test(x)):[]).concat(some(.3)).join(', ')+' }', D0=/CUSTOM/.test(dt)&&!v4?'{ size: 1.1 }':/STOMP/.test(dt)?'':dt;
  const entries=[0,1,2,3].map(i=>'{ '+['move: "m'+i+'"'].concat(rnd()<.55?mode(looks):[], some(.25), rnd()<.1?['glowSize: 1.3']:[], ['frontBox: CollisionBoxType.CUSTOMB']).join(', ')+' }');
  const disk={ entries:entries.map((t,i)=>({text:t,move:'m'+i})), defaultsText:D0, defaultsCan:true, looks:lt, looksRead:true, modes:Object.keys(modes), modeTexts:modes, settings, defaultReads:reads('all.'), lookReads:reads('look.'), recipeReads:reads('mode.'), fallbacks:Object.fromEntries(reads('mode.').map(k=>[k,'0'])), textures:{}, moves:{} };
  disk.defaults=X.trailFields(D0).map(f=>({key:f[0],value:f[1]})); T.data=disk; T.edits={}; T.entry=Math.floor(rnd()*4); X.TRK.held=false; X.TRK.looks=null; X.LW.on=false;
  const all=()=>X.fxText('defaults'), E=()=>[0,1,2,3].map(i=>X.fxText('entry:'+i)); let hist=[];
  for(let step=0;step<3;step++){
    const bD=all(), bL=X.fxText('looks'), bE=E(), at=T.entry, scope=rnd()<.7?'all':'this'; X.TRK.scope=scope; let g0; g0=game(bD,bL,bE);
    const op=pick(['set','drag','clear','wear','custom','save','drop','share','too','reset']), k=pick(KEYS), v=val(k); let want=null, too=null, desc=op+' '+scope+' '+k+' '+v; ctx.NAME='NEW'+step;
    const raw=X.trkMap(bE[at]), dm=X.trkMap(bD||'{}'), lk=nm=>{ let m=null; (bL.match(/\{ name: [^]*?\}(?=\s*(,\s*\{ name|\]))/g)||[]).forEach(x=>{ if(x.startsWith('{ name: "'+nm+'"')) m=x; }); return m?X.trkMap(m):{}; };
    const before=X.trkFlat(bE[at]), withK=(t,k,v)=>X.trkPut(t,k,v), shared=raw[k]??X.trkFalls(bE[at],k);
    try{
      if(op==='set') X.trkSet(k,v); if(op==='drag'){ X.trkDrag(k,val(k)); X.trkDrag(k,val(k)); X.trkDrag(k,v); X.trkSet(k,v); } if(op==='clear') X.trkSet(k,null);
      if(op==='wear'){ want=pick(real.concat(looks.filter(l=>bL.includes('"'+l+'"')))); desc+=' '+want; X.trkWear(want); }
      if(op==='custom'){ if(X.trkMap(X.trkFlat(bE[at])).sprite||/STOMP/.test(X.trkMode(X.trkFlat(bE[at])))) continue; X.lwNumber('streaks','2'); X.lwDone(); }
      if(op==='save') X.trkSave(); if(op==='drop'){ const l=looks.filter(l=>bL.includes('"'+l+'"')); if(!l.length) continue; want=pick(l); desc+=' '+want; X.trkLookDrop(want); }
      if(op==='share') X.trkShare(k); if(op==='too') { if(rnd()<.6){ X.trkSet(k,v); too='k'; } else { too=pick(real); desc+=' '+too; X.trkWear(too); } if(X.TRK.note) X.trkToo(); }; if(op==='reset') X.trkReset();
    }catch(e){ console.log('THREW',desc,e.stack.split('\n').slice(0,4).join(' ')); bad++; break; }
    hist.push('at m'+at+': '+desc); ran[op]=(ran[op]||0)+1;
    const aD=all(), aL=X.fxText('looks'), aE=E(); let g1; try{ g1=game(aD,aL,aE); }catch(e){ console.log('GAME',desc,e.message,aD,aL,aE); bad++; break; }
    const errs=[], CK={color:['color','colors','innerColor','rimColor','glowColor','tailColor','streakColor','spriteFilled'],accent:['accent','colors','innerColor','rimColor','glowColor','tailColor','sparkleColor','streakColor']}, dep=CK[k]||(k==='length'?['length','baseLength','fadeFrames','points','tail']:k==='size'?['size','baseSize','width']:[k]);
    for(let i=0;i<4;i++){ const o=X.trkMap(bE[i]), d=same(g0[i],g1[i]);
      if(op==='save'||op==='drop'){ const dd=d.filter(x=>x!=='mode'&&x!=='recipe'&&x!=='spriteFilled'); if(dd.length) errs.push('m'+i+' changed '+dd+' '+dd.map(x=>JSON.stringify(g0[i][x])+'>'+JSON.stringify(g1[i][x]))); }
      else if(scope==='this'&&!['share','too'].includes(op)){ if(i!==at&&d.length) errs.push('m'+i+' changed '+d); }
      else if(op==='wear'||op==='custom'){ const mo=o.mode, mine=raw.mode??dm.mode, r=x=>x.recipe??''; if(i!==at&&mo!==undefined&&(mo!==mine||(o.recipe)!==(raw.recipe??(raw.mode===undefined&&v4?dm.recipe:undefined)))&&d.length) errs.push('m'+i+' has its own look, changed '+d+' '+d.map(x=>JSON.stringify(g0[i][x])+'>'+JSON.stringify(g1[i][x])).join()); }
      else if(op==='set'||op==='drag'){ const l=o.mode?lk(o.mode.replace(/"/g,'')):{}, says=o[k]??l[k], mineK=X.trkMap(before)[k]??lk(X.trkMode(before))[k];
        const takes=mineK===v?false:i===at||says===undefined||says===mineK, x=takes?game(bD,bL,[withK(bE[i],k,v)])[0]:g0[i], dd=same(x,g1[i]).filter(q=>q!=='mode'&&q!=='recipe'); if(dd.length) errs.push('m'+i+(takes?' takes':' keeps')+' '+k+', but '+dd.map(q=>q+' '+JSON.stringify(g1[i][q])+' not '+JSON.stringify(x[q]))); }
      else if(op==='too'){ if(scope==='this'){ if(i!==at&&d.length) errs.push('m'+i+' changed '+d); } else if((X.trkMap(before)[k]??lk(X.trkMode(before))[k])===v&&too==='k') { if(d.length) errs.push('m'+i+' changed for nothing '+d); }
        else if(too==='k'){ const x=game(bD,bL,[withK(bE[i],k,v)])[0], dd=same(x,g1[i]).filter(q=>q!=='mode'&&q!=='recipe'); if(dd.length) errs.push('m'+i+' too, but '+dd.map(q=>q+' '+JSON.stringify(g1[i][q])+' not '+JSON.stringify(x[q]))); }
        else if(X.trkMode(before)!==too&&X.trkMode(X.trkFlat(aE[i]))!==too) errs.push('m'+i+' wears '+X.trkMode(X.trkFlat(aE[i]))+' not '+too); }
      else if(op==='share'){ const x=game(bD,bL,[withK(bE[i],k,shared)])[0], dd=same(x,g1[i]).filter(q=>q!=='mode'&&q!=='recipe'); if(shared!=null&&dd.length) errs.push('m'+i+' shared, but '+dd.map(q=>q+' '+JSON.stringify(g1[i][q])+' not '+JSON.stringify(x[q]))); } }
    if(op==='wear'&&X.trkMode(X.trkFlat(aE[at]))!==want) errs.push('wears '+X.trkMode(X.trkFlat(aE[at])));
    if(op==='reset'&&scope==='this'&&dm.mode!==undefined){ const g=game(aD,aL,aE.concat(['{ move: "m9", frontBox: CollisionBoxType.CUSTOMB }'])); const dd=same(g[at],g[4],['move']); if(dd.length) errs.push('not as all moves '+dd); }
    if(errs.length){ bad++; console.log('\n#'+n+' '+hist.join(' ; ')+'\n  '+errs.join('\n  ')+'\n before D '+bD+'\n  L '+bL+'\n  '+bE.map((t,i)=>(i===at?'*':' ')+t).join('\n  ')+'\n after D '+aD+'\n  L '+aL+'\n  '+aE.join('\n  ')); break; }
    if(rnd()<.4) T.entry=Math.floor(rnd()*4);
  } }
console.log(bad?'BAD '+bad:'all right', JSON.stringify(ran)); process.exit(bad?1:0);
