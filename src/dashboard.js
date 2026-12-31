"use strict";
const $=id=>document.getElementById(id);
const put=(id,s)=>{$(id).textContent=s};
const node=(tag,s)=>{const e=document.createElement(tag);e.textContent=s;return e};
const number=n=>n.toLocaleString('tr-TR');
const clock=ms=>new Date(ms).toLocaleTimeString('tr-TR');
let liveMode=false, rangeRequest;
let last, paused=false, notifications=false, rendered, selected;
const status=(s,live=false)=>{put('connection',s);$('connection').classList.toggle('live',live)};
const names={baseline:'Başlangıç',affected:'Etkilendi',reused:'Korundu',unchanged:'Sonuç aynı',redefined:'Yeniden tanımlandı'};
function plot(samples){
 if(!samples.length)return;
 const area=$('plot'), w=area.clientWidth, h=area.clientHeight;
 const lane=(h-12)/2;
 const x=i=>45+i*(w-52)/Math.max(1,samples.length-1);
 area.replaceChildren();
 function draw(tag,attrs,text){
  const e=document.createElementNS('http://www.w3.org/2000/svg',tag);
  for(const [k,v] of Object.entries(attrs))e.setAttribute(k,v);
  if(text)e.textContent=text;
  area.append(e);
  return e;
 }
 for(const [key,color,offset] of [['events','var(--blue)',0],['cells','var(--amber)',lane+12]]){
  const top=Math.max(1,...samples.map(s=>s[key]));
  const y=n=>offset+lane-8-(lane-20)*n/top;
  for(const n of [0,top]){
   draw('line',{x1:45,x2:w-4,y1:y(n),y2:y(n),stroke:'var(--line)','stroke-dasharray':'4 4'});
   draw('text',{x:0,y:y(n)+4},Intl.NumberFormat('tr',{notation:'compact'}).format(n));
  }
  const points=samples.map((s,i)=>x(i)+','+y(s[key])).join(' ');
  draw('polygon',{points:x(0)+','+y(0)+' '+points+' '+x(samples.length-1)+','+y(0),fill:color,opacity:.09});
  draw('polyline',{points,fill:'none',stroke:color,'stroke-width':2.3,'stroke-linejoin':'round'});
  samples.forEach((s,i)=>{
   if(i!==samples.length-1 && !s[key])return;
   const dot=draw('circle',{cx:x(i),cy:y(s[key]),r:3.5,fill:color});
   const title=document.createElementNS('http://www.w3.org/2000/svg','title');
   title.textContent=clock(s.time_ms)+' · '+number(s.events)+' olay · '+number(s.cells)+' hücre';
   dot.append(title);
  });
 }
 put('start',clock(samples[0].time_ms));put('end',clock(samples.at(-1).time_ms));
}
const stamp=ms=>new Date(ms).toLocaleString('tr-TR',{fractionalSecondDigits:3,year:'numeric',month:'2-digit',day:'2-digit',hour:'2-digit',minute:'2-digit',second:'2-digit'});
const metrics={events:'WAL olayı',changed_cells:'Değişen hücre',poll_ms:'Ölçüm (ms)',wal_distance_bytes:'WAL mesafesi (B)'};
let lookupRequest,chosen,displayed,comparison;
function showChanges(r){
 const box=$('diff'),lines=$('edge-changes');
 box.hidden=!comparison;
 if(!comparison)return;
 const {before,after,changes}=comparison,old=r===before;
 for(const [id,active,t] of [['earlier',old,before],['later',!old,after]]){
  const b=$(id);
  b.textContent=(id==='earlier'?'Önce · ':'Sonra · ')+stamp(t.time_ms);
  b.setAttribute('aria-pressed',String(active));
  b.onclick=()=>{selected=t;chosen=rendered=null;impact(t)};
 }
 const {added,removed,retained_edges}=changes;
 put('diff-summary',before.time_ms===after.time_ms?'İki tarih de aynı ölçüme denk geliyor.':
  'Bağlantılar · '+added.edges.length+' eklendi · '+removed.edges.length+' kaldırıldı · '+retained_edges+' korundu');
 lines.replaceChildren();
 for(const [diff,sign,css] of [[added,'+','inserted'],[removed,'−','deleted']]){
  for(const text of [...diff.nodes.map(n=>'Düğüm · '+n),...diff.edges.map(e=>e.join(' → '))]){
   const line=node('span',sign+' '+text);
   line.className=css;lines.append(line);
  }
 }
}
function explain(r){
 const x=r.explanation,why=$('why');
 why.hidden=!x;why.replaceChildren();
 if(!x)return;
 why.append(node('strong',x.summary));
 if(x.candidate_tables.length>1)why.append(node('p','Olası kaynaklar · '+x.candidate_tables.join(', ')));
 why.append(node('p',number(x.transactions)+' işlem · '+number(x.events)+' WAL olayı · '+number(x.changed_cells)+' değişen hücre'));
 for(const q of x.ranked_queries){
  const b=node('button',q.query+' · '+number(q.cells)+' hücre');
  b.onclick=()=>{chosen=q.query;dependencies(r);$('map').querySelector('[aria-pressed=true]')?.focus()};
  why.append(b);
 }
}
function dependencies(r){
 displayed=r;
 showChanges(r);explain(r);
 const earlier=comparison?.before===r;
 const diff=comparison?.changes[earlier?'removed':'added'];
 const mark=earlier?'deleted':'inserted';
 const edgesChanged=new Set(diff?.edges.map(e=>JSON.stringify(e)));
 $('dependencies').hidden=false;
 put('stamp',(r.at_ms!==undefined?'Arşiv · ':'')+stamp(r.time_ms));
 const spikes=r.anomaly?.hits||[];
 $('spike').hidden=!spikes.length;
 put('spike',spikes.map(h=>metrics[h.metric]+' '+number(h.observed)+' (medyan '+number(h.median)+', eşik '+number(h.threshold)+')').join(' · '));
 const svg=$('map'), nodes=new Map(), edges=[], rows=[];
 svg.replaceChildren();
 $('map-scroll').hidden=!r.queries?.length;
 if(!r.queries?.length)return put('focus','Bu ölçümde sorgu adları saklanmadı.');
 const draw=(parent,tag,attrs,text)=>{
  const el=document.createElementNS('http://www.w3.org/2000/svg',tag);
  for(const [k,v] of Object.entries(attrs))el.setAttribute(k,v);
  if(text)el.textContent=text;
  parent.append(el);
  return el;
 };
 const available=$('map-scroll').clientWidth;
 const vertical=available<762, width=vertical?Math.max(116,Math.min(198,Math.floor((available-32)/2))):198;
 function add(name,level,q){
  const row=rows[level]||0;
  rows[level]=row+1;
  const x=vertical?10+row*(width+12):18+level*264;
  const y=vertical?14+level*100:20+row*92;
  nodes.set(name,{name,q,level,x,y,parents:[],children:[]});
 }
 // Queries in a measurement follow execution order.
 for(const q of r.queries){
  let level=1;
  for(const input of q.inputs){
   if(!nodes.has(input))add(input,0);
   level=Math.max(level,nodes.get(input).level+1);
   edges.push({a:input,b:q.name});
  }
  add(q.name,level,q);
 }
 const lanes=Math.max(...rows.filter(Boolean));
 svg.setAttribute('width',vertical?lanes*(width+12)+8:rows.length*264-30);
 svg.setAttribute('height',vertical?rows.length*100-12:lanes*92+10);
 for(const e of edges){
  const a=nodes.get(e.a),b=nodes.get(e.b);
  a.children.push(e.b);b.parents.push(e.a);
  e.el=draw(svg,'g',{'aria-hidden':true});
  if(edgesChanged.has(JSON.stringify([e.a,e.b])))e.el.classList.add(mark);
  if(vertical){
   const x=a.x+width/2,y=a.y+60,u=b.x+width/2,v=b.y-8;
   const line=b.level-a.level===1?'C'+x+' '+(y+16)+' '+u+' '+(v-16)+' '+u+' '+v:
    'V'+(y+16)+' H'+(a.x+width+6)+' V'+(v-12)+' H'+u+' V'+v;
   draw(e.el,'path',{d:'M'+x+' '+y+line});
   draw(e.el,'polygon',{points:(u-4)+','+v+' '+u+','+(v+8)+' '+(u+4)+','+v});
   continue;
  }
  const x=a.x+width,y=a.y+30,u=b.x-8,v=b.y+30;
  const line=b.level-a.level===1?'C'+(x+32)+' '+y+' '+(u-32)+' '+v+' '+u+' '+v:
   'H'+(x+20)+' V'+(y+46)+' H'+(u-22)+' V'+v+' H'+u;
  draw(e.el,'path',{d:'M'+x+' '+y+line});
  draw(e.el,'polygon',{points:u+','+(v-4)+' '+(u+8)+','+v+' '+u+','+(v+4)});
 }
 function highlight(){
  if(!nodes.has(chosen))chosen=null;
  const paths=[true,false].map(up=>{
   const seen=new Set([chosen]),todo=[chosen];
   while(todo.length){
    const next=todo.pop();
    if(next)for(const to of nodes.get(next)[up?'parents':'children']){
     if(!seen.has(to)){seen.add(to);todo.push(to)}
    }
   }
   return seen;
  });
  for(const {el,name} of nodes.values()){
   el.setAttribute('aria-pressed',String(name===chosen));
   el.classList.toggle('dim',!!chosen&&!paths.some(path=>path.has(name)));
  }
  for(const {a,b,el} of edges)el.classList.toggle('dim',!!chosen&&!paths.some(path=>path.has(a)&&path.has(b)));
  if(!chosen)return put('focus',nodes.size+' düğüm · '+edges.length+' bağlantı · Bir düğüm seçerek girdilerini ve beslediği sorguları vurgula.');
  const q=nodes.get(chosen).q;
  const columns=Object.entries(q?.delta.columns||{}).map(([k,v])=>k+' ('+number(v)+')');
  put('focus',chosen+' · '+(q?'Kaynaklar '+(q.sources.join(', ')||'yok'):'Kaynak tablo')+' · '+(paths[1].size-1)+' bağlı sorgu'+(columns.length?' · Değişen sütunlar '+columns.join(', '):''));
 }
 for(const n of nodes.values()){
  const {x,y,name,q}=n;
  const changed=q?q.delta.changed_cells>0:r.changed_tables?.includes(name);
  const caption=q?(names[q.status]||q.status)+' · '+number(q.delta.changed_cells)+' hücre':changed?'Kaynak · Değişti':'Kaynak tablo';
  n.el=draw(svg,'g',{role:'button',tabindex:0,'aria-label':name+' · '+caption,class:changed?'changed':''});
  if(diff?.nodes.includes(name))n.el.classList.add(mark);
  draw(n.el,'title',{},name);
  draw(n.el,'rect',{x,y,width,height:60,rx:9});
  const limit=Math.floor((width-16)/8);
  draw(n.el,'text',{x:x+8,y:y+24},name.length>limit?name.slice(0,limit-1)+'…':name);
  const label=width<145&&q?number(q.delta.changed_cells)+' hücre':caption;
  draw(n.el,'text',{x:x+8,y:y+44,class:'caption'},label.length>limit+3?label.slice(0,limit+2)+'…':label);
  const pick=()=>{chosen=chosen===name?null:name;highlight()};
  n.el.onclick=pick;
  n.el.onkeydown=e=>{if(['Enter',' '].includes(e.key)){e.preventDefault();pick()}};
 }
 highlight();
}
function impact(r){
 $('recent').hidden=!selected;
 if(!r||rendered===r.time_ms)return;
 rendered=r.time_ms;
 dependencies(r);
 put('at',clock(r.time_ms));
 put('summary',(r.kind==='baseline'?'Başlangıç ölçümü':r.at_ms!==undefined?'Arşiv ölçümü':selected?'Seçili bildirim':'Son hareket')+' · '+r.executed+' sorgu çalıştı · '+r.reused+' sonuç korundu');
 const queries=$('queries');
 const open=new Set([...queries.querySelectorAll('details[open] code')].map(e=>e.textContent));
 queries.replaceChildren();
 if(!r.queries){queries.append(node('p','Ayrıntılar gizli.'));return;}
 for(const q of r.queries){
  const details=document.createElement('details'), summary=document.createElement('summary');
  const delta=q.delta;
  details.open=open.has(q.name);
  details.className=q.status;
  summary.append(node('code',q.name),node('span',names[q.status]+' · '+delta.changed_cells+' hücre'));
  details.append(summary,node('p','Girdiler · '+q.inputs.join(', ')),
      node('p','Kaynaklar · '+q.sources.join(', ')),
      node('p',delta.added+' eklenen · '+delta.modified+' güncellenen · '+delta.removed+' silinen satır'));
  if(delta.changed_cells)details.append(node('p','Sütunlar · '+Object.entries(delta.columns).map(([k,v])=>k+' ('+v+')').join(', ')));
  queries.append(details);
 }
}
function render(d){
 const r=d.latest;
 if(!r||r.kind==='retry')return;
 const h=r.history;
 if(h){
  $('storage').hidden=false;
  $('archive').hidden=!liveMode;
  const m=r.anomaly,t=h.otlp;
  put('model',m?'Anomali takibi · '+(m.samples<m.minimum?m.samples+'/'+m.minimum+' öğrenme ölçümü':m.hits.length?m.hits.length+' sıçrama':'Normal'):'');
  put('traces',t?'OTLP · '+t.sent+' iletildi · '+t.pending+' bekliyor · '+t.dropped+' kayıp':'');
  put('rules',r.active_rules?.length?'Etkin kurallar · '+r.active_rules.join(', '):'');
  put('history',number(h.stored)+' / '+number(h.keep)+' kayıtlı ölçüm');
  put('delivery',h.webhook?'Webhook · '+number(h.delivered)+' teslim · '+number(h.pending)+' bekleyen · '+number(h.retrying)+' tekrar denenecek':'Webhook kapalı');
 }
 put('events',number(d.totals.events));put('count',number(d.totals.alerts));put('transactions',number(d.totals.transactions));
 put('duration',number(r.poll_ms)+' ms');put('updated',clock(r.time_ms));
 put('lag',number(r.wal_distance_bytes)+' B');put('lsn',r.cursor);
 plot(d.samples);impact(selected||d.last_change);
 const list=$('alerts');
 if(list.dataset.count===String(d.totals.alerts))return;
 list.dataset.count=d.totals.alerts;list.replaceChildren();
 if(!d.alerts.length)list.append(node('p','Henüz bildirim yok.'));
 for(const a of d.alerts){
  const item=document.createElement('button');item.className='alert';
  const source=node('span',(a.anomaly?.hits.length?'Anomali · ':'')+(a.alarms?.length?a.alarms.join(', ')+' · ':'')+a.affected+' sorgu'+(a.changed_tables?.length?' · '+a.changed_tables.join(', '):''));
  source.className='source';
  item.setAttribute('aria-pressed',String(selected?.generation===a.generation));
  item.append(node('time',clock(a.time_ms)),node('strong',number(a.changed_cells)+' hücre değişti'),source);
  item.onclick=()=>{
   lookupRequest?.abort();put('lookup-status','');comparison=chosen=null;selected=a;rendered=null;impact(a);
   for(const row of list.children)row.setAttribute('aria-pressed',String(row===item));
   $('map-title').focus();
  };
  list.append(item);
 }
}
$('recent').onclick=()=>{
 lookupRequest?.abort();put('lookup-status','');comparison=chosen=null;selected=null;rendered=null;impact(last.last_change);
 for(const row of $('alerts').children)row.setAttribute('aria-pressed','false');
};
const generations=new Map();
function notify(d,key=''){
 const seen=generations.get(key);
 if(seen!==undefined && notifications){
  const alerts=d.alerts.filter(a=>a.generation>seen);
  if(alerts.length){
   try{new Notification('SQL Witness · '+(key?key+' · ':'')+alerts.length+' yeni etki',{body:alerts[0].changed_cells+' hücre değişti · '+alerts[0].affected+' sorgu',tag:'sql-witness-'+location.port+'-'+key})}
   catch{notifications=false;put('notify','Bildirim kullanılamıyor')}
  }
 }
 generations.set(key,d.alerts[0]?.generation??0);
}
$('pause').onclick=()=>{
 paused=!paused;$('pause').setAttribute('aria-pressed',String(paused));
 put('pause',paused?'Görünümü sürdür':'Görünümü duraklat');
 if(!paused&&last)render(last);
};
$('notify').onclick=async()=>{
 try{
  if(!notifications&&await Notification.requestPermission()!=='granted')throw Error();
  notifications=!notifications;$('notify').setAttribute('aria-pressed',String(notifications));
  put('notify',notifications?'Bildirimleri kapat':'Bildirimleri aç');
 }catch{put('notify','Bildirim izni yok');$('notify').disabled=true}
};
document.documentElement.classList.toggle('dark',matchMedia('(prefers-color-scheme: dark)').matches);
$('theme').onclick=()=>document.documentElement.classList.toggle('dark');
window.addEventListener('resize',()=>{if(last&&!paused)plot(last.samples);if(displayed)dependencies(displayed)});
let fleet;
function display(d){
 if(!d||d.kind==='starting'){status('Bağlanıyor');return;}
 if(d.kind==='error'){status('Kaynak durdu');return;}
 if(d.kind==='retry'){status('Yeniden bağlanıyor');return;}
 const stale=Date.now()-d.latest.time_ms>Math.max(5000,3*d.interval_ms+d.latest.poll_ms);
 status(stale?'Ölçüm gecikti':d.latest.wal_deferred?'WAL bekleniyor':'Canlı',!stale);
 last=d;if(!paused)render(d);
}
$('source').onchange=()=>{
 last=selected=rendered=chosen=displayed=comparison=null;
 lookupRequest?.abort();
 $('dependencies').hidden=true;
 $('map').replaceChildren();
 $('asof').value=$('compare-at').value='';
 for(const id of ['lookup-status','model','traces','stamp','focus','spike'])put(id,'');
 rangeRequest?.abort();
 $('archive').hidden=$('range-view').hidden=$('range-table').hidden=true;
 $('range-rows').replaceChildren();
 put('range-summary','');put('rules','');
 $('open-range').setAttribute('aria-expanded','false');
 for(const id of ['plot','alerts','queries'])$(id).replaceChildren();
 for(const id of ['events','transactions','count','duration','lag','lsn','start','end','at','updated','history','delivery','summary'])put(id,'');
 delete $('alerts').dataset.count;
 $('recent').hidden=true;
 if(paused)$('pause').click();
 display(fleet[$('source').value]);
};
function updatePanel(d){
 if(d.kind!=='fleet'){if(d.alerts)notify(d);display(d);return;}
 const picker=$('source');
 $('storage').hidden=$('picker').hidden=false;
 fleet=d.sources;
 for(const [name,r] of Object.entries(fleet)){
  let option=Array.from(picker.options).find(o=>o.value===name);
  if(!option){option=new Option(name,name);picker.add(option);}
  option.textContent=name+({error:' · durdu',retry:' · bekliyor',starting:' · başlıyor'}[r.kind]||'');
  if(r.alerts)notify(r,name);
 }
 display(fleet[picker.value]);
}
async function refresh(){
 let delay=600;
 try{
  const res=await fetch('status',{cache:'no-store',signal:AbortSignal.timeout(4000)});
  if(!res.ok)throw Error();
  const d=await res.json();
  delay=Math.min(1500,Math.max(250,d.interval_ms||600));
  updatePanel(d);
 }catch{status('Bağlantı kesildi');delay=2000}
 finally{setTimeout(refresh,delay)}
}
liveMode=true;
$('prometheus').hidden=false;
function dateInput(t){
 const d=new Date(t);
 return new Date(t-d.getTimezoneOffset()*60000).toISOString().slice(0,19);
}
function preset(hours){
 const end=Math.floor(Date.now()/1000)*1000+1000;
 $('range-from').value=dateInput(end-hours*3600000);
 $('range-to').value=dateInput(end);
}
async function lookup(at,exact=false,prior=null){
 lookupRequest?.abort();
 const request=lookupRequest=new AbortController();
 const source=fleet?$('source').value:'default';
 if(prior!==null&&!(prior>=0&&prior<at))return put('lookup-status','Önceki zaman ölçümden daha erken olmalı.');
 put('lookup-status','Ölçüm aranıyor…');
 try{
  const path=prior===null?'lineage/'+source+'/'+at:'compare/'+source+'/'+prior+'/'+at;
  const res=await fetch(path,{cache:'no-store',signal:request.signal});
  if(!res.ok)throw Error();
  const data=await res.json();
  if(request.signal.aborted)return;
  if(exact&&data.time_ms!==at)throw Error();
  comparison=prior===null?null:data;
  selected=comparison?data.after:data;rendered=null;chosen=null;impact(selected);
  for(const row of $('alerts').children)row.setAttribute('aria-pressed','false');
  put('lookup-status',comparison?'Karşılaştırma hazır':'Gösterilen ölçüm · '+stamp(data.time_ms));
  $('map-title').focus();
 }catch{if(!request.signal.aborted)put('lookup-status','Tam ölçüme ulaşılamadı. Saklama aralığını kontrol et.')}
}
$('compare-run').onclick=()=>lookup(new Date($('asof').value).getTime(),false,new Date($('compare-at').value).getTime());
$('lookup').onsubmit=e=>{e.preventDefault();lookup(new Date($('asof').value).getTime())};
async function analyze(){
 rangeRequest?.abort();
 const request=new AbortController();
 rangeRequest=request;
 const from=new Date($('range-from').value).getTime(),to=new Date($('range-to').value).getTime();
 $('range-table').hidden=true;
 $('range-rows').replaceChildren();
 if(!(from>=0&&to>from))return put('range-summary','Bitiş başlangıçtan sonra olmalı.');
 put('range-summary','Geçmiş okunuyor…');
 const source=fleet?$('source').value:'default';
 try{
  const res=await fetch('range/'+source+'/'+from+'/'+to,{cache:'no-store',signal:request.signal});
  if(!res.ok)throw Error();
  const d=await res.json();
  if(request.signal.aborted)return;
  const v=d.totals;
  if(!v.samples)return put('range-summary','Seçilen aralıkta kayıtlı ölçüm yok.');
  put('range-summary',number(v.samples)+' ölçüm · '+number(v.events)+' WAL olayı · '+number(v.transactions)+' işlem · '+number(v.cells)+' hücre · '+number(v.alerts)+' bildirim · ortalama '+number(v.avg_poll_ms)+' ms · en yüksek WAL mesafesi '+number(v.max_wal_bytes)+' B. Kayıtlar '+stamp(d.first_ms)+' – '+stamp(d.last_ms)+'. Yalnızca ölçüm içeren dilimler gösterilir.');
  const localTime=ms=>dateInput(ms)+'.'+String(ms%1000).padStart(3,'0');
  $('compare-at').value=localTime(d.first_ms);
  $('asof').value=localTime(d.last_ms);
  for(const b of d.buckets){
   const row=document.createElement('tr');
   const cell=document.createElement('td'),button=node('button','Harita');
   button.title=button.ariaLabel='Ölçüm · '+stamp(b.inspect_ms);
   if(b.inspect_ms===null){button.disabled=true;button.title=button.ariaLabel='WAL okuması ertelendi'}
   button.onclick=()=>lookup(b.inspect_ms,true);
   cell.append(button);row.append(cell);
   for(const value of [stamp(b.time_ms),b.samples,b.events,b.transactions,b.cells,b.alerts,b.max_poll_ms+' ms'])row.append(node('td',typeof value==='number'?number(value):value));
   $('range-rows').append(row);
  }
  $('range-table').hidden=false;
 }catch{if(!request.signal.aborted)put('range-summary','Geçmiş okunamadı. Bağlantıyı ve aralığı kontrol et.')}
}
$('open-range').onclick=()=>{
 const show=$('range-view').hidden;
 $('range-view').hidden=!show;
 $('open-range').setAttribute('aria-expanded',String(show));
 if(show){preset(1);$('asof').value=dateInput(Date.now()+1000);analyze()}else{rangeRequest?.abort();lookupRequest?.abort();put('lookup-status','')}
};
$('range-form').onsubmit=e=>{e.preventDefault();analyze()};
$('range-hour').onclick=()=>{preset(1);analyze()};
$('range-day').onclick=()=>{preset(24);analyze()};
refresh();
