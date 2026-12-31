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
function impact(r){
 $('recent').hidden=!selected;
 if(!r||rendered===r.generation)return;
 rendered=r.generation;
 put('at',clock(r.time_ms));
 put('summary',(r.kind==='baseline'?'Başlangıç ölçümü':selected?'Seçili bildirim':'Son hareket')+' · '+r.executed+' sorgu çalıştı · '+r.reused+' sonuç korundu');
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
  const source=node('span',(a.alarms?.length?a.alarms.join(', ')+' · ':'')+a.affected+' sorgu'+(a.changed_tables?.length?' · '+a.changed_tables.join(', '):''));
  source.className='source';
  item.setAttribute('aria-pressed',String(selected?.generation===a.generation));
  item.append(node('time',clock(a.time_ms)),node('strong',number(a.changed_cells)+' hücre değişti'),source);
  item.onclick=()=>{
   selected=a;rendered=null;impact(a);
   for(const row of list.children)row.setAttribute('aria-pressed',String(row===item));
   $('query-title').scrollIntoView({block:'nearest'});
  };
  list.append(item);
 }
}
$('recent').onclick=()=>{
 selected=null;rendered=null;impact(last.last_change);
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
window.addEventListener('resize',()=>{if(last&&!paused)plot(last.samples)});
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
 last=selected=rendered=null;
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
  const stamp=ms=>new Date(ms).toLocaleString('tr-TR',{fractionalSecondDigits:3,year:'numeric',month:'2-digit',day:'2-digit',hour:'2-digit',minute:'2-digit',second:'2-digit'});
  put('range-summary',number(v.samples)+' ölçüm · '+number(v.events)+' WAL olayı · '+number(v.transactions)+' işlem · '+number(v.cells)+' hücre · '+number(v.alerts)+' bildirim · ortalama '+number(v.avg_poll_ms)+' ms · en yüksek WAL mesafesi '+number(v.max_wal_bytes)+' B. Kayıtlar '+stamp(d.first_ms)+' – '+stamp(d.last_ms)+'. Yalnızca ölçüm içeren dilimler gösterilir.');
  for(const b of d.buckets){
   const row=document.createElement('tr');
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
 if(show){preset(1);analyze()}else rangeRequest?.abort();
};
$('range-form').onsubmit=e=>{e.preventDefault();analyze()};
$('range-hour').onclick=()=>{preset(1);analyze()};
$('range-day').onclick=()=>{preset(24);analyze()};
refresh();
