// Replay the six measured impacts for each source without contacting the watcher.
const monitorDemo=(()=>{
 const el=id=>document.getElementById('monitor-'+id);
 const set=(id,label)=>{el(id).textContent=label};
 const choose=(en,tr)=>language==='tr'?tr:en;
 let language='en', source='sales', index=4, timer;
 const bars=[];
 for(let i=0;i<6;i++){
  const button=document.createElement('button');
  for(const tag of ['i','i','span'])button.append(document.createElement(tag));
  button.lastChild.textContent='0'+(i+1);
  button.onclick=()=>{index=i;stop()};
  el('bars').append(button);
  bars.push(button);
 }
 function render(locale=language){
  language=locale;
  const d=monitorData[source],row=d.changes[index];
  const events=choose('WAL events','WAL olayı'),cells=choose('Changed cells','Değişen hücre');
  for(const name of ['sales','catalog'])el(name).setAttribute('aria-pressed',String(name===source));
  set('jump',choose('Live dashboard preview ↓','Canlı panel önizlemesi ↓'));
  set('title',choose('Live lineage dashboard','Canlı veri kökeni paneli'));
  set('guide',choose('0.17.0 preview ↗','0.17.0 önizleme ↗'));
  set('intro',choose('Recorded on two local PostgreSQL databases with synthetic data. Select a write to inspect its impact.',
   'İki yerel PostgreSQL veritabanında örnek verilerle kaydedildi. Etkisini görmek için bir yazma işlemi seç.'));
  set('play',timer?choose('Pause','Duraklat'):choose('Replay','Oynat'));
  set('events',events);set('cells',cells);
  set('step',choose('Impact','Etki')+' 0'+(index+1)+' / 06');
  set('summary',row.events+' '+choose('WAL events','WAL olayı')+' → '+row.cells+' '+choose('changed cells','değişen hücre'));
  const top=Math.max(...d.changes.flatMap(r=>[r.events,r.cells]));
  bars.forEach((button,i)=>{
   const r=d.changes[i];
   button.setAttribute('aria-pressed',String(index===i));
   button.title=events+' · '+r.events+' / '+cells+' · '+r.cells;
   button.setAttribute('aria-label','0'+(i+1)+' · '+button.title);
   button.children[0].style.height=(r.events/top*80)+'%';
   button.children[1].style.height=(r.cells/top*80)+'%';
  });
  row.queries.forEach((n,i)=>{
   set('q'+i,n===0?choose('Unchanged','Aynı'):n+' '+choose(n===1?'cell':'cells','hücre'));
   el('q'+i).classList.toggle('hit',n>0);
  });
  set('history',d.stored+choose(' saved samples',' kayıtlı ölçüm'));
  set('outcome',d.delivered?choose('Webhook · 6 delivered, including one retry after restart','Webhook · 6 teslim, biri yeniden başlatma sonrası tekrar denendi'):choose('Webhook disabled','Webhook kapalı'));
 }
 function stop(){clearInterval(timer);timer=null;render()}
 for(const name of ['sales','catalog'])el(name).onclick=()=>{source=name;stop()};
 el('play').onclick=()=>{
  if(timer)return stop();
  index=0;
  timer=setInterval(()=>{index++;if(index===5)stop();else render()},1800);
  render();
 };
 document.addEventListener('visibilitychange',()=>{if(document.hidden&&timer)stop()});
 return {render};
})();
