// what the page shows of a finished conversion, through the page's own functions
// usage: node convert.js <repo>
const fs=require('fs'), vm=require('vm'), assert=require('assert'), text=fs.readFileSync(process.argv[2]+'/src/ui/app.js', 'utf8');
const same=(a, b)=>assert.strictEqual(JSON.stringify(a), JSON.stringify(b));
const grab=a=>{ const i=text.indexOf(a); if(i<0) throw Error('the page has no '+a); const m=/\n  (?=function |\/\/ |const |let |window\.)/g; m.lastIndex=i; const e=m.exec(text); return text.slice(i, e?e.index:text.length); };
const node=tag=>({ tag, kids:[], textContent:'', appendChild(k){ this.kids.push(k); }, style:{} });
const result=node('div'); let ask=null;
const ctx={ window:{}, document:{ createElement:node }, CFG:{}, convHero:()=>{}, showScreen:()=>{}, ipcSend:()=>{}, escapeHtml:s=>s, toast:()=>{}, ctxCopy:t=>{ ask.copied=t; },
  // (what is put in after the text goes right under it, over what was there)
  appAsk:(title, body, buttons)=>{ ask={ title, body, buttons, under:[] }; }, $:id=>id==='ask'?{ querySelector:()=>({ after:n=>ask.under.unshift(n) }) }:result };
vm.createContext(ctx);
vm.runInContext(['function askList(', 'const LEFT_REST=', 'function convTold(', 'function convFinish('].map(grab).join('\n;'), ctx);
const opened=res=>{ ask=null; ctx.convFinish(Object.assign({ files:['a.fraytools'] }, res), { name:'a.ssf' }); return ask&&[ask.title, ...ask.under.map(n=>n.tag==='ul'?n.kids.map(k=>k.textContent):n.textContent)]; };
const many=Array.from({ length:12 }, (_, i)=>'l'+i), rest="2 more, in port_report.json in the project's folder";

assert.strictEqual(opened({ warnings:[], leftOut:[] }), null);
same(opened({ warnings:['w'], leftOut:[] }), ['Converted With Warnings', ['w']]);
same(opened({ warnings:[], leftOut:many }), ['Parts Left Out', many.slice(0, 10).concat(rest)]);
same(opened({ warnings:['w'], leftOut:['l'] }), ['Converted With Warnings', ['w'], 'These parts of its source are left out.', ['l']]);
ask.buttons[0].act(); assert.strictEqual(ask.copied, 'w\nleft out: l');

// the Convert screen lists them under its warnings
const shown=res=>{ ctx.convFinish(Object.assign({ files:['a.fraytools'] }, res), null); return result.innerHTML; };
assert(!shown({ warnings:[], leftOut:[] }).includes('left out'));
assert(shown({ warnings:[], leftOut:many }).includes('l9')&&!result.innerHTML.includes('l10')&&result.innerHTML.includes(rest));
