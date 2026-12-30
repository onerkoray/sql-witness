"use strict";
const lineageDemo=(()=>{
 const el=id=>document.getElementById(id);
 const canvas=el('trace-canvas'),svg=el('trace-lines'),list=el('trace-sources');
 const cards=[el('trace-before'),el('trace-after')];
 const column=el('graph-column'),pair=el('graph-pair');
 let lang='en',scene='graph',scope='all',selected=null,run='pg';
 const t=(en,tr)=>lang==='tr'?tr:en;
 const number=n=>n.toLocaleString(lang);
 const value=v=>v===null?t('No row','Satır yok'):number(Number(v));
 const decimal=n=>n.toLocaleString(lang,{minimumFractionDigits:2,maximumFractionDigits:2});
 function connect(){
  svg.replaceChildren();
  const bounds=canvas.getBoundingClientRect();
  for(const row of list.querySelectorAll('button')){
   const box=row.getBoundingClientRect();
   cards.forEach((card,i)=>{
    if(row.dataset.links[i]!=='1')return;
    const end=card.getBoundingClientRect();
    const x=(i?box.right:box.left)-bounds.left,y=box.top+box.height/2-bounds.top;
    const ex=(i?end.left:end.right)-bounds.left,ey=end.top+end.height/2-bounds.top;
    const middle=(x+ex)/2;
    const line=document.createElementNS(svg.namespaceURI,'path');
    line.setAttribute('d','M'+x+' '+y+' C'+middle+' '+y+' '+middle+' '+ey+' '+ex+' '+ey);
    line.setAttribute('class',(i?'revised':'original')+(row.ariaPressed==='true'?' picked':''));
    svg.append(line);
   });
  }
 }
 new ResizeObserver(connect).observe(canvas);
 function draw(){
  const {records,cells}=graphExamples.cases[scene];
  const index=Number(column.value)||0,solutionIndex=Number(pair.value)||0;
  const {baseline,trials,solutions,column:field}=cells[index];
  const label=k=>records[k][0]+' · '+records[k][1];
  column.replaceChildren(...cells.map((c,i)=>new Option(c.column,i)));
  column.value=index;
  column.hidden=cells.length===1;
  column.ariaLabel=t('Result column','Sonuç sütunu');
  pair.replaceChildren(...solutions.map((s,i)=>new Option(s.ids.map(k=>'#'+records[k][1]).join(' + '),i)));
  pair.value=solutionIndex;
  pair.hidden=scope!=='solution'||solutions.length<2;
  pair.ariaLabel=t('Minimum set','En küçük küme');
  const solution=solutions[solutionIndex];
  for(const b of document.querySelectorAll('[data-graph]'))b.ariaPressed=String(b.dataset.graph===scene);
  for(const b of document.querySelectorAll('[data-scope]')){
   b.ariaPressed=String(b.dataset.scope===scope);
   b.hidden=b.dataset.scope==='solution'&&!solution;
  }
  const visible=records.map((_,k)=>k).filter(k=>{
   if(scope==='both')return trials[k].every(Boolean);
   if(scope==='one')return trials[k].filter(Boolean).length===1;
   if(scope==='solution')return solution.ids.includes(k);
   return true;
  });
  el('graph-meta').textContent=visible.length+' / '+records.length+t(' records',' kayıt');
  list.replaceChildren();
  if(!visible.length)list.textContent=t('No matching records','Bu grupta kayıt yok');
  for(const k of visible){
   const button=document.createElement('button');
   button.type='button';button.dataset.record=k;
   button.dataset.links=trials[k].map(x=>Number(!!x)).join('');
   button.ariaPressed=String(selected===k);
   const name=document.createElement('span'),id=document.createElement('b');
   name.textContent=records[k][0];id.textContent='#'+records[k][1];
   button.append(name,id);
   const effects=trials[k].map((effect,i)=>effect?(i?t('revised','yeni'):t('original','ilk')):'').filter(Boolean);
   button.ariaLabel=label(k)+' · '+(effects.join(', ')||t('No individual effect','Tekil etki yok'));
   button.onclick=()=>{
    selected=selected===k?null:k;
    draw();
    list.querySelector('[data-record="'+k+'"]').focus({preventScroll:true});
   };
   list.append(button);
  }
  const group=scope==='solution'&&selected===null;
  const after=group?solution.values:baseline.map((v,i)=>selected!==null&&trials[selected][i]?trials[selected][i].result:v);
  cards.forEach((card,i)=>{
   card.querySelector('code').textContent=field;
   card.querySelector('strong').textContent=value(after[i]);
   card.querySelector('small').textContent=selected===null&&!group?t('Baseline','Başlangıç'):
      after[i]===baseline[i]?t('Unchanged','Değişmedi'):t('Was ','Önce ')+value(baseline[i]);
  });
  let note=scene==='graph'?t('Both queries return 1,000. Select refund #104 to see which balance changes.','İki sorgu da 1.000 döndürüyor. Hangi bakiyenin değiştiğini görmek için 104 numaralı iadeyi seç.'):
   scene==='graph-joint'?t('Compare total and flagged. Two pairs of sales reconcile both columns.','total ve flagged sütunlarını karşılaştır. İki farklı satış çifti her iki sütunu da eşitliyor.'):
   t('Ten records were selected from 100,000. Three together close the gap.','100.000 adaydan 10 kayıt seçildi. Üç kayıt birlikte çıkarıldığında fark kapanıyor.');
  if(group)note=t('Excluding ','Birlikte çıkarılanlar · ')+solution.ids.map(label).join(' + ')+t(' · Minimum among selected records.',' · Seçilen kayıtlar içindeki en küçük küme.');
  if(selected!==null)note=t('Without ','Çıkarılan kayıt · ')+label(selected)+'  ·  '+value(baseline[0])+' → '+value(after[0])+' / '+value(baseline[1])+' → '+value(after[1]);
  if(!visible.length)note=t('No record in this filter has the requested effect. Try another filter.','Bu filtreyle eşleşen bir etki yok. Diğer filtreleri deneyebilirsin.');
  el('trace-outcome').textContent=note;
  el('trace-report').href=scene+'.html#lin-map';
  canvas.classList.toggle('has-pick',selected!==null);
  connect();
 }
 function measure(){
  const latest={pg:impactData.pg,wide:impactData.sqlite[0],limit:impactData.sqlite[1]};
  const current=latest[run]||graphExamples.runs[run];
  const {pool,minimum,retained,repeats=1}=current;
  const times=current.median_ms||current.elapsed_ms;
  const engine=run==='pg'?'PostgreSQL 19':'SQLite';
  el('scan-command').textContent=run==='pg'
   ?'python -B scripts/postgres_test.py ./target/release/sql-witness --pg-bin "$(pg_config --bindir)" --wide '+pool
   :'python -B scripts/parallel_test.py '+(latest[run]?'./target/release/sql-witness':'.\\sql-witness.exe')+' --size '+pool+' --repeats '+repeats;
  el('scan-steps').textContent=latest[run]
   ?t('Build the preview branch with cargo build --release --locked. Run in Bash with Python 3.10+.', 'Önizleme dalını cargo build --release --locked ile derle. Bash ve Python 3.10+ kullan.')+(run==='pg'?t(' Requires local PostgreSQL tools and OpenSSL. A temporary cluster is created.', ' Yerel PostgreSQL araçları ve OpenSSL gerekli. Geçici bir veritabanı kurulur.'):'')
   :t('Extract the 0.15.0 source archive and place its Windows executable in the root. Run with PowerShell and Python 3.10+.',translations.scanSteps);
  el('timings').href=latest[run]?'impact-validation.json':'parallel-validation.json';
  const ratio=times[1]/times[4];
  document.querySelectorAll('[data-pool]').forEach(b=>{
   b.ariaPressed=String(b.dataset.pool===run);
   const key=b.dataset.pool;
   b.textContent=latest[key]?(key==='pg'?'PG':'SQLite')+' · '+number(latest[key].pool):number(graphExamples.runs[key].pool);
  });
  el('speedup').textContent=decimal(ratio)+'×';
  document.querySelectorAll('.scan-row').forEach((row,i)=>{
   const ms=times[i?4:1];
   row.querySelector('i').style.width=(ms/Math.max(times[1],times[4])*100)+'%';
   row.querySelector('b').textContent=decimal(ms/1000)+t(' s',' sn');
  });
  el('scan-summary').textContent=t(
   'From '+number(pool)+' candidates, SQL Witness selected '+retained+' records. One and four workers found the same '+minimum+'-record minimum within that selection.',
   number(pool)+' adaydan '+retained+' kayıt seçildi. Tek ve dört işçi, bu seçim içinde aynı '+minimum+' kayıtlık en küçük kümeyi buldu.');
  el('scan-context').textContent=(latest[run]?t('0.16 preview','0.16 önizleme'):'0.15.0')+' · '+engine+t(' · local synthetic data · ',' · yerel sentetik veri · ')+(repeats===1?t('one run each','kip başına tek koşu'):t('median of three runs each','kip başına üç koşunun medyanı'));
 }
 function start(){
  column.replaceChildren();pair.replaceChildren();
  selected=null;scope=scene==='parallel'?'solution':'all';
  draw();
 }
 for(const b of document.querySelectorAll('[data-graph]'))b.onclick=()=>{scene=b.dataset.graph;start()};
 for(const b of document.querySelectorAll('[data-scope]'))b.onclick=()=>{scope=b.dataset.scope;selected=null;draw()};
 for(const b of document.querySelectorAll('[data-pool]'))b.onclick=()=>{run=b.dataset.pool;measure()};
 column.onchange=pair.onchange=()=>{selected=null;draw()};
 el('trace-reset').onclick=start;
 return {render(language){lang=language;draw();measure()}};
})();
