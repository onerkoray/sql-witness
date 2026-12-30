"use strict";
const impactDemo=(()=>{
 const el=id=>document.getElementById(id);
 const {journal}=impactData;
 const runs=journal.scenarios;
 let lang='en',scenario='update',selected='regional';
 const t=(en,tr)=>lang==='tr'?tr:en;
 const ms=value=>Math.round(value).toLocaleString(lang)+' ms';
 const statements={
  update:'UPDATE orders\nSET amount = 711\nWHERE id = 102;',
  noop:'UPDATE orders\nSET amount = amount\nWHERE id = 102;',
  label:"INSERT INTO labels\nVALUES (102, 'a');",
  unchanged:'BEGIN;\nUPDATE orders SET amount = 0\nWHERE id = 102; ROLLBACK;'
 };
 function describe(){
  const row=runs[scenario].queries.find(q=>q.name===selected);
  const columns=Object.keys(row.delta.columns);
  const output=el('impact-result');
  const field=document.createElement('code');
  field.textContent=[selected,...columns].join('.');
  const detail={
   affected:t('One cell changed.','Bir hücre değişti.'),
   unchanged:t('The query ran again and returned the same result.','Sorgu yeniden çalıştı ve aynı sonucu verdi.'),
   reused:t('No new event on its inputs. The previous result was reused.','Girdilerinde yeni olay yok. Önceki sonuç kullanıldı.')
  };
  output.replaceChildren(field,' · '+detail[row.status]);
  for(const b of document.querySelectorAll('[data-node]'))b.ariaPressed=String(b.dataset.node===selected);
 }
 function draw(){
  const run=runs[scenario];
  const note={
   update:t('Order #102 went from 500 to 711. The change reached the final total.','102 numaralı siparişin tutarı 500’den 711’e çıktı. Genel toplam da değişti.'),
   label:t('A new label changes the usage count. Sales totals stay cached.','Yeni etiket kullanım sayısını değiştirdi. Satış toplamları yeniden hesaplanmadı.'),
   noop:t('The log records an update even when the amount stays the same.','Tutar aynı kalsa da günlüğe bir güncelleme kaydedildi.'),
   unchanged:t('The transaction was rolled back. No new event reached the reader.','İşlem geri alındı. Okuyucuya yeni bir olay ulaşmadı.')
  };
  for(const b of document.querySelectorAll('[data-event]'))b.ariaPressed=String(b.dataset.event===scenario);
  el('event-sql').textContent=statements[scenario];
  el('event-note').textContent=note[scenario];
  el('impact-runs').textContent=run.executed;
  el('impact-reuse').textContent=run.reused;
  el('impact-cells').textContent=run.changed_cells;
  const paths=el('impact-paths');
  paths.replaceChildren();
  for(const source of ['public.orders','public.labels']){
   const path=document.createElement('div');
   path.className='impact-path';
   const origin=document.createElement('code');
   origin.textContent=source.split('.')[1];
   if(run.changed_tables.includes(source))origin.className='dirty';
   path.append(origin);
   for(const q of run.queries.filter(q=>q.sources.includes(source))){
    const node=document.createElement('button');
    node.dataset.node=q.name;
    node.className=q.status;
    const name=document.createElement('code'),status=document.createElement('small');
    name.textContent=q.name;
    status.textContent={affected:t('Changed','Değişti'),unchanged:t('Unchanged','Aynı kaldı'),reused:t('Reused','Korundu')}[q.status];
    node.append(name,status);
    node.onclick=()=>{selected=q.name;describe()};
    path.append(node);
   }
   paths.append(path);
  }
  describe();
  const wal=impactData.wal;
  el('wal-timing').textContent=t('Local test · ','Yerel test · ')+wal.writers+t(' writers · ',' yazıcı · ')+wal.events.toLocaleString(lang)+t(' changes · ',' değişiklik · ')+ms(wal.elapsed_ms)+t(' · matched full refresh',' · tam hesaplamayla eşleşti');
  const local=impactData.sqliteTrack;
  el('local-timing').textContent=t('SQLite · two million sales · first run ','SQLite · iki milyon satış · ilk ölçüm ')+ms(local.baseline.elapsed_ms)+t(' · unchanged ',' · veri değişmediğinde ')+ms(local.unchanged.elapsed_ms);
  el('impact-context').textContent=journal.server+t(' · local synthetic run · first run ',' · yerel sentetik deney · ilk ölçüm ')+ms(runs.baseline.elapsed_ms)+t(' · selected run ',' · seçili ölçüm ')+ms(run.elapsed_ms);
 }
 for(const b of document.querySelectorAll('[data-event]'))b.onclick=()=>{
  scenario=b.dataset.event;selected=scenario==='label'?'tags':'regional';draw();
 };
 return {render(locale){lang=locale;draw()}};
})();
