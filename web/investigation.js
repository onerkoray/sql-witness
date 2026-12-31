// Replay only the allowlisted sales graph from the three recorded snapshots.
const investigationDemo=(()=>{
 const {snapshots,rank,hits}=investigationData;
 const el=id=>document.getElementById('case-'+id);
 const put=(id,t)=>el(id).textContent=t;
 const a=el('a'),b=el('b');
 let tr=false;
 const t=(en,local)=>tr?local:en;
 const make=(tag,txt)=>{const n=document.createElement(tag);n.textContent=txt;return n};
 const edgeKey=pair=>pair.join(' → ');
 function map(id,sample,other,added){
  const svg=el(id);
  svg.replaceChildren();
  const edges=sample.edges.filter(pair=>pair[1]!=='tags');
  const changed=edges.filter(pair=>!other.edges.some(p=>edgeKey(p)===edgeKey(pair)));
  const group=edges.find(pair=>pair[1]!=='overview')[1];
  const tone=added?'gain':'loss';
  const draw=(name,attrs,txt)=>{
   const n=document.createElementNS('http://www.w3.org/2000/svg',name);
   for(const [key,v] of Object.entries(attrs))n.setAttribute(key,v);
   if(txt)n.textContent=txt;
   svg.append(n);
  };
  svg.setAttribute('aria-label',edges.map(edgeKey).join(', '));
  for(const pair of edges){
   const side=pair[1]!== 'overview'?'left':pair[0]===group?'across':'right';
   const [d,points]={
    left:['M180 49 V62 Q180 71 170 71 H85 Q76 71 76 80 V93','71,92 81,92 76,100'],
    right:['M180 49 V62 Q180 71 190 71 H275 Q284 71 284 80 V93','279,92 289,92 284,100'],
    across:['M139 120 H214','213,115 213,125 221,120']
   }[side];
   const cls=changed.includes(pair)?tone:'same';
   draw('path',{d,class:cls});
   draw('polygon',{points,class:cls});
   if(cls!=='same')draw('text',{x:side==='left'?57:side==='right'?303:180,y:side==='across'?110:85,class:cls},added?'+':'−');
  }
  for(const [x,y,w,name] of [[180,9,198,'public.wal_sales'],[76,100,126,group],[284,100,126,'overview']]){
   const fresh=!other.edges.some(pair=>pair.includes(name));
   draw('rect',{x:x-w/2,y,width:w,height:40,rx:7,class:fresh?tone:'same'});
   draw('text',{x,y:y+25},name);
  }
  return changed;
 }
 function compare(){
  for(const opt of a.options)opt.disabled=Number(opt.value)>=Number(b.value);
  for(const opt of b.options)opt.disabled=Number(opt.value)<=Number(a.value);
  const left=snapshots[a.value],right=snapshots[b.value];
  const removed=map('left',left,right,false),added=map('right',right,left,true);
  const d=el('delta');
  d.replaceChildren();
  for(const [sign,cls,changes] of [['−','loss',removed],['+','gain',added]]){
   const row=make('div','');
   row.className=cls;
   row.append(make('strong',sign+' '+t(cls==='gain'?'Added':'Removed',cls==='gain'?'Eklenen':'Kaldırılan')));
   for(const edge of changes)row.append(make('code',edgeKey(edge)));
   d.append(row);
  }
  d.append(make('p',t('After the spike, changing the query path left the sales total intact. The tags input stayed the same.','Sıçramadan sonra sorgu yolu değişti. Satış toplamı ve tags sorgusunun girdisi aynı kaldı.')));
 }
 function render(lang){
  tr=lang==='tr';
  document.getElementById('investigate-jump').textContent=t('Investigate an anomaly ↓','Anomaliyi incele ↓');
  put('title',t('What triggered the alert?','Alarmı ne tetikledi?'));
  put('version',t('0.18.0 · Preview','0.18.0 · Önizleme'));
  const signals=el('signals');
  signals.replaceChildren();
  hits.forEach((v,i)=>{
   const line=make('div','');
   line.append(make('b',v.observed),make('strong',i?t('Changed cells','Değişen hücre'):t('WAL events','WAL olayı')),
    make('small',t('Median ','Medyan ')+v.median+t(' · threshold ',' · eşik ')+v.threshold));
   signals.append(line);
  });
  put('note',t('One transaction exceeded both adaptive thresholds after a quiet period. Recorded on a local PostgreSQL test database.','Sakin bir dönemden sonra tek işlem iki uyarlanabilir eşiği de aştı. Kayıt yerel bir PostgreSQL testinden alındı.'));
  put('source',t('Likely source · public.wal_sales','Olası kaynak · public.wal_sales'));
  el('rank').replaceChildren();
  for(const [name,count] of rank){
   const row=make('div',''),meter=make('meter','');
   meter.max=hits[1].observed;meter.value=count;meter.setAttribute('aria-label',name);
   row.append(make('code',name),meter,make('b',count));
   el('rank').append(row);
  }
  put('explain',t('Only the sales table changed. The write affected 16 team totals and one overall total.','Yalnızca satış tablosu değişti. Yazma işlemi 16 takım toplamını ve bir genel toplamı etkiledi.'));
  put('compare',t('Compare dependencies','Bağımlılıkları karşılaştır'));
  put('date',new Date(snapshots[0].time).toLocaleDateString(tr?'tr-TR':'en-GB',{dateStyle:'medium',timeZone:'UTC'})+' · UTC');
  put('first',t('Before','Önce'));put('next',t('After','Sonra'));
  if(!a.options.length){
   for(const [i,s] of snapshots.entries())for(const picker of [a,b])picker.add(new Option(new Date(s.time).toISOString().slice(11,23),i));
   a.value='0';b.value='1';
  }
  compare();
  put('export',t('Import 10 panels for WAL, anomalies and delivery. Export traces over OTLP/HTTP.','WAL, anomaliler ve teslimat için 10 paneli içe aktar. İzleri OTLP/HTTP ile gönder.'));
  put('guide',t('Setup guide ↗','Kurulum kılavuzu ↗'));
 }
 a.onchange=b.onchange=compare;
 return {render};
})();
