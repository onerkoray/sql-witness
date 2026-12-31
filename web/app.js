"use strict";
const $=s=>document.querySelector(s);
const translations={
 scanRun:"Paralel karşılaştırmayı bilgisayarında çalıştır",
 scanSteps:"Kaynak arşivini çıkar ve Windows uygulamasını ana klasörüne koy. Bu komutu Python 3.10 veya üzeri ile PowerShell’de çalıştır. Test geçici bir SQLite veritabanı oluşturur. Tek ve dört işçiyle yapılan analizlerin tüm sonuçlarını karşılaştırır.",
 scanFlags:"Kendi audit veya postgres sorgunda --explain ile birlikte --scan-workers 4 kullan. Her işçi SQLite’ta özel bir kopyayla, PostgreSQL’de aynı anlık görüntüyü kullanan ayrı bir salt okunur bağlantıyla çalışır. Varsayılan tek işçidir.",
 trackHow:"PostgreSQL WAL, tetikleyiciler ve SQLite ile takip nasıl çalışır?",
 pgTrackNote:"Son ölçümden beri kaydedilen işlemleri oku. Tetikleyici her yazma ifadesi için bir olay ekler. Yalnızca değişen tabloya bağlı sorguların yeniden çalışması gerekir.",
 walNote:"Ayrı bir pgoutput yuvasından tamamlanan değişiklikleri oku. --ack-wal kullanıldığında yuva, yerel durum kaydedildikten sonra ilerler.",
 walGuide:"WAL kurulumu ve saklama süresi ↗",journalHeading:"PostgreSQL · Tetikleyiciler",
 journalSetup:"Örnek günlük kurulumu ↗",
 liteTrackNote:"Tablo içeriği taranarak değişiklikler saptanır. Girdileri ve tanımları aynı kalan sorguların sonuçları yeniden kullanılır. Her iki yöntem de sonuç özetlerini yerel olarak saklar.",
 impactTitle:"Sorgular arası etki",releaseLink:"v0.17.0 ↗",pgJournal:"PostgreSQL değişiklik günlüğü",
 updateAmount:"Tutarı değiştir",addLabel:"Etiket ekle",sameValue:"Aynı değeri yaz",noEvent:"Değişiklik yok",
 reruns:"Yenilenen",reuse:"Tekrar kullanılan",cellDelta:"Değişen hücre",runData:"Ölçümler ↗",devGuide:"Takip rehberi ↗",
 graphHero:"Bir değişiklik hangi sonuçlara ulaşır?",
 graphLede:"İki milyon siparişle kaydedilen PostgreSQL deneyini incele. Bir değişiklik seç ve etkilediği sorguları takip et.",
 graphTitle:"Kayıt kökeni",balances:"Hareketli bakiye",discount:"Satış indirimi",large:"100.000 kayıt",
 allSources:"Tümü",bothSources:"Ortak",oneSource:"Tek sorgu",minSet:"En küçük küme",openTrace:"Raporu aç ↗",
 parallelTitle:"Paralel kaynak taraması",largeReport:"100.000 kayıtlık rapor ↗",timings:"Ham ölçümler ↗",
 oneWorker:"1 işçi",fourWorkers:"4 işçi",
 previewLink:"8.192 kayıt arasından üç kaydı bul ↓",
 previewCode:"0.17.0 · Kaynak kodu ↗",
 screenTitle:"30 birimlik farkı hangi üç kayıt açıklıyor?",
 shortlist:"Analiz için seçilecek kayıt sayısı",
 poolLabel:"Aday",keptLabel:"Seçilen",minLabel:"En küçük küme",
 experiment:"Yeni sorgu, işaretli en az bir kayıt kaldığında toplama 30 ekliyor. İşaretli kayıtları SQLite’ta tek tek çıkar.",
 estimates:"Başlangıçtaki farka Shapley katkısı",
 point:"Tahmin",range:"%95 güven aralığı",
 sqliteReport:"SQLite raporu ↗",pgReport:"PostgreSQL raporu ↗",
 localRun:"Yerel testler · sentetik veri",screenTests:"Arama sonuçları ↗",sampleTests:"Aralık kapsama oranı ↗",
 jointMode:"13 numaralı satışın işaret sayısını da eşitle",
 causeTitle:"Hangi iki satış 30 birimlik farkı açıklıyor?",
 causeText:"Yeni sorgu, satış toplamı 80 veya üzerindeyse 30 birim indirim uyguluyor. Bir satışı seçerek iki sorgudan da çıkar. Geri almak için tekrar seç.",
 saleReset:"Tümünü geri al",causeTests:"Katkı payı testleri ↗",
 effectsTitle:"Bir tutarı değiştirip etkilenen tüm hücreleri izle",
 effectsText:"2 numaralı kaydın bakiyesi iki sorguda da 150. İlk kaydın tutarını 100’den 125’e çıkarın. İlişkili alt sorguyla hesaplanan birikimli toplamda altı, iki satırlık pencerede üç hücre değişiyor.",
 setsTitle:"Hangi kayıt sonucu eliyor?",
 setsText:"81 numaralı engeli seçin. 2 numaralı kayıt INTERSECT sonucundan çıkar ve EXCEPT sonucuna girer. 82 numaralı engel aynı kayda bağlı olsa da tutarı farklıdır.",
 effectsTests:"Kayıt etkisi testleri ↗",
 scale:"İki milyon satırda bir hücreyi izle",
 scaleInfo:"İki pencere 500.000 grubu ters yönlerde sıralıyor. Her çalıştırmada 12 kaydın etkisi sınanıyor. Yerel testlerde istek başına medyan süreleri karşılaştırmak için bir veritabanı seçin.",
 primary:"Yalnız birincil anahtar",indexed:"İndeksli · 1 istemci",four:"İndeksli · 4 istemci",eight:"İndeksli · 8 istemci",
 scaleNote:"Ek indeks zone, bucket ve amount alanlarını kapsar. Sürelere programın açılışı ve 12 deneme dahildir. Testler Windows x64 üzerinde sentetik veriyle yapıldı.",
 treeTitle:"300’e ulaşan iki farklı hesap",
 treeText:"Özyinelemeli CTE ağaçtaki kayıtları bulur. İki sorgu kayıtları derinliğe göre gruplar ve ikişer seviyeyi farklı sırayla toplar. 40 numaralı kaydı seçerek yalnızca ikinci toplamın neden 230’a düştüğünü görün.",
 load:"100.000 sentetik kayıtta yerel veri kökeni testi. Tek istemci ve iki eşzamanlı istemci için istek başına medyan süreye programın açılışı ve kayıt etkisi deneyleri dahildir.",
 task:"Sorgu",oneClient:"1 istemci",twoClients:"2 istemci",recursive:"Özyinelemeli CTE",grouped_window:"Gruplu pencere",
 focusTitle:"Bir toplamın arkasındaki üç kayıt",
 focusText:"İki sorgu da 1.000 döndürüyor. 100.003 ödeme arasından 100001 numaralı kaydı çıkarınca yalnızca ilk sonuç değişiyor. İki veritabanında altışar denemeyi inceleyin.",
 stageLink:"PostgreSQL’de aynı pencereyi izle ↗",stageTests:"Pencere sınırı testleri ↗",
 windowLink:"Aynı bakiye, farklı siparişler · UNION ALL ve SUM OVER ↗",
 cteLink:"Ara sorguyu izle ↗",
 linTitle:"Sonucun kaynağını izle",linText:"Örnek raporda total alanını seçip SUM işlemini, JOIN koşulunu ve 102 numaralı siparişin etkisini inceleyin.",linOpen:"Veri kökenini aç ↗",linTests:"Köken doğrulaması ↗",
 pgTitle:"PostgreSQL 16–19 bağlantısı",pgIntro:"İki örneği tek bir salt okunur işlemde çalıştırın. TLS sertifikası doğrulanan bir sunucu kullanın. Bağlantı ayarlarını değiştirip parolayı SQL_WITNESS_PGPASSWORD ile verin.",
 pgKey:"Kendi sorgularınızda hücre farkları için --key region,id gibi bir benzersiz anahtar ekleyin. PostgreSQL’de --lineage ve --trace-rows ile salt okunur sorgularda kayıtları dışlayarak etkilerini ölçebilirsiniz.",pgRuns:"Bağlantı testleri ↗",
 inspect:"JOIN’i incele",scope:"Sipariş sayısı / toplam",removed:"Çıkarılan kayıt",effect:"Tek bir kaydı çıkardığımızda",invalid:"* Etikete bağlı sipariş silindiği için yabancı anahtar geçersiz. Bu örnekler geçerli karşı örnek sayılmaz.",
 allCases:"Tüm alt kümeler",auditReport:"Ayrıntılı CLI raporu ↗",auditIntro:"Raporları karşılaştır, kaynak etkisini ölç ve en küçük örneği bul",
 perf:"Karşılaştırma ölçümleri",raw:"Ham ölçümler ↗",mode:"Kip",time:"Süre",memory:"Tepe bellek",buffer:"Standart",ordered:"Sıralı",
 setup:"Her sorgu bir milyon satır döndürdü. Tamsayı anahtarlar sıralıydı. İki kip de son kayıttaki değişikliği buldu ve aynı raporu verdi. Değerler Windows x64 üzerinde dört çalıştırmanın medyanıdır.",
 cases:"24 sentetik filtre sınırının 2’sinde ±1 arama fark buldu. ±12 arama 24’ünde de farkı doğruladı. Üç eşleşme kontrolünde fark bulunmadı.",
 cli:"CLI",evidence:"Doğrulama",title:"Sorgu hangi siparişleri saydı?",
 lede:"İki sorgu aynı toplama farklı kayıtlarla ulaşabilir. Bir siparişin tutarını değiştirip sonucu inceleyin.",
 download:"Windows x64",join:"Çoğaltan JOIN",edge:"Filtre sınırı",same:"Aynı kayıtlar",
 old:"İlk sorgu",new:"Yeni sorgu",gap:"Fark",amount:"101 no.lu sipariş",probe:"Karşı örnek bul",reset:"Sıfırla",
 sql:"SQL karşılaştırması",copy:"SQL’i kopyala",run:"Komut satırında dene",report:"Örnek rapor ↗",
 runtext:"Windows paketini açıp PowerShell’de JOIN örneğini çalıştırın. Araç değişikliği SQLite verisinin bellek kopyasında tekrarlar.",
 copyCmd:"Kopyala",own:"Kendi sorgularınızı karşılaştırın",spec:"Toplamadan önce group_key, row_id ve tamsayı value alanlarını döndürün. Sabit birincil anahtar ve kuruş gibi tam birimler kullanın.",
 releases:"Sürümler ↗",issues:"Hata bildir ↗",source:"Kaynak kodunu indir ↓",export:"PostgreSQL örneği ↓",record:"Test sonuçları ↗",
 context:"Civil Day Atlas’taki 1.957 eksiksiz karşılaştırmanın 404’ünde özet aynı kalırken ölçümler değişti. Örneklem seçili saat dilimi düzeltmelerini kapsıyor.",
 summ:"Özet farklı",rows:"Yalnızca kayıtlar farklı",method:"Yöntem ve sınırlar",limits:"Tarayıcı, hazır örnekleri sql.js ile SQLite üzerinde çalıştırır. Arama 500’den başlar ve tek bir hücrede ±12 birime kadar ilerler. CLI için varsayılan sınır ±1. Fark bulunamaması eşdeğerliği kanıtlamaz."
};
document.querySelectorAll('.kd-foot a').forEach(a=>{
 if(a.hostname==='sqlwitness.korayoner.dev')a.href=a.pathname==='/report.html'?'report.html':'index.html'
});
const text=(en,tr)=>locale==='tr'?tr:en;
const fmt=n=>n.toLocaleString(text('en-US','tr-TR'));
const all='SELECT o.id, o.amount\nFROM orders AS o';
const scenarios={
 join:[all,all+'\nJOIN labels AS l ON l.order_id = o.id'],
 edge:[all+'\nWHERE o.amount <= 507',all+'\nWHERE o.amount < 507'],
 same:[all,all+'\nORDER BY o.id DESC']
};
let scene='join',db,attempted=false,amount=500,trials=0;
const select=sql=>db.exec(sql)[0]?.values||[];
const sum=a=>a.reduce((acc,row)=>acc+row[1],0);
function evaluate(n){
 db.run('UPDATE orders SET amount = ? WHERE id = 101',[n]);
 return scenarios[scene].map(sql=>select(sql).sort((a,b)=>a[0]-b[0]));
}
function showSQL(){
 const [a,b]=scenarios[scene].map(s=>s.split('\n'));
 const block=$('#diff');block.replaceChildren();
 function line(s,c){const el=document.createElement('span');el.className=c;el.textContent=(c==='plus'?'+ ':c==='minus'?'− ':'  ')+s;block.append(el)}
 a.forEach(s=>line(s,b.includes(s)?'':'minus'));
 b.filter(s=>!a.includes(s)).forEach(s=>line(s,'plus'));
}
function draw(a,b){
 const x=a.map(row=>row[0]),y=b.map(row=>row[0]);
 const col=(selector,rows,other)=>{const side=$(selector);side.replaceChildren();
 rows.forEach(([key,value],i)=>{
 const r=document.createElement('div'),k=document.createElement('span'),v=document.createElement('em');
 r.className='row '+(!other.includes(key)?'missing':i>0&&rows[i-1][0]===key?'extra':key===101?'marked':'');
 k.textContent='#'+key;v.textContent=fmt(value);r.append(k,v);side.append(r)
 })};
 col('#left',a,y);col('#right',b,x);
 const svg=$('#links');svg.replaceChildren();
 const point=i=>20+55*i;
 const path=(d,c)=>{const p=document.createElementNS('http://www.w3.org/2000/svg','path');p.setAttribute('d',d);p.setAttribute('class',c);svg.append(p)};
 x.forEach((id,i)=>{
 const p=point(i);
 if(!y.includes(id)){path('M0 '+p+'H42','lost');path('M47 '+(p-5)+'l10 10m0 -10l-10 10','fork')}
 y.forEach((key,j)=>{if(id===key){const t=point(j);path('M0 '+p+' C75 '+p+' 65 '+t+' 140 '+t,y.indexOf(id)!==j?'fork':id===101?'':'quiet')}})
 })
}
function render(){
 if(!db)return;
 const [a,b]=evaluate(amount),delta=sum(b)-sum(a),equal=JSON.stringify(a)===JSON.stringify(b);
 $('#amount').value=amount;
 $('#sum1').textContent=fmt(sum(a));$('#sum2').textContent=fmt(sum(b));
 $('#n1').textContent=a.length+text(' rows',' kayıt');$('#n2').textContent=b.length+text(' rows',' kayıt');
 $('#gap').textContent=(delta>0?'+':'')+fmt(delta);$('#gap').className=delta?'changed':'';
 draw(a,b);showSQL();
 $('#auditPanel').hidden=scene!=='join';
 if($('#auditPanel').open)inspectJoin();
 $('#status').textContent=equal?text('The same rows contribute','Aynı kayıtlar sayıldı'):delta?text('The totals diverge','Toplamlar ayrıştı'):text('One duplicate, one omission','Bir tekrar, bir eksik');
 $('#status').className=equal?'ok':'';
 $('#why').textContent=scene==='join'?text('Order 101 has two labels. The join counts it twice and drops order 102, which has no label.','101’in iki etiketi var. JOIN bu siparişi iki kez sayıyor ve etiketi olmayan 102’yi atlıyor.'):scene==='edge'?text('The first filter includes 507. The second excludes it. Both accept every lower amount.','İlk filtre 507’yi dahil ediyor, ikincisi dışarıda bırakıyor. İkisi de daha düşük tutarları kabul ediyor.'):text('Only the sort order changed. This comparison matches by order ID and preserves repetitions.','Yalnızca sıralama değişti. Kayıtlar sipariş kimliğine göre eşleşiyor ve tekrarlar korunuyor.');
 const target=scene==='edge'?507:501;
 $('#note').textContent=attempted
   ?equal?text('All 24 changes matched.','24 denemenin hepsinde sonuçlar aynı kaldı.')
     :text(`Trial ${trials} found a difference at ${amount}. SQLite confirmed it on replay.`,`${trials}. denemede ${amount} değerinde fark bulundu. SQLite ikinci çalıştırmada farkı doğruladı.`)
   :scene==='same'?text('Test 24 changes around 500.','500 çevresindeki 24 değişikliği deneyin.')
   :delta?text('The difference is revised minus original.','Fark, yeni toplamdan ilk toplam çıkarılarak hesaplanır.')
   :text(`Set order 101 to ${target} to reveal the difference.`,`Farkı görmek için 101’in tutarını ${target} yapın.`);
 $('#up').disabled=amount===9999;$('#down').disabled=amount===1;
 document.querySelectorAll('[data-case]').forEach(btn=>btn.setAttribute('aria-pressed',String(btn.dataset.case===scene)));
}
// Exhaust the 64 subsets of the six demo records. Each trial is rolled back.
function inspectJoin(){
 if(!db || scene!=='join')return;
 const sources=['orders #101','orders #102','orders #103','labels 101/a','labels 101/b','labels 103/c'];
 const read=()=>scenarios.join.map(sql=>{const rows=select(sql);return [rows.length,sum(rows)]});
 const baseline=read();
 function without(mask){
  db.run('SAVEPOINT review');
  try{
   for(let i=0;i<6;i++){
    if(mask&(1<<i))continue;
    if(i<3)db.run('DELETE FROM orders WHERE id=?',[101+i]);
    else db.run('DELETE FROM labels WHERE rowid=?',[i-2]);
   }
   return {valid:!select('PRAGMA foreign_key_check').length,pair:read()};
  }finally{db.run('ROLLBACK TO review; RELEASE review')}
 }
 const fmtPair=([n,total])=>n+' / '+fmt(total);
 const body=$('#effects');body.replaceChildren();
 for(const [i,name] of sources.entries()){
  const {valid,pair}=without(63^(1<<i));
  const row=document.createElement('tr');
  for(const value of [name+(valid?'':' *'),...pair.map(fmtPair)]){
   const cell=document.createElement('td');cell.textContent=value;row.append(cell)
  }
  body.append(row)
 }
 let valid=0,different=0,witness;
 const count=mask=>mask.toString(2).split('1').length-1;
 for(let mask=0;mask<64;mask++){
  const state=without(mask);
  if(!state.valid)continue;
  valid++;
  const [a,b]=state.pair;
  if(a[0]===b[0]&&a[1]===b[1])continue;
  different++;
  if(!witness || count(mask)<count(witness.mask))witness={mask,pair:state.pair}
 }
 if(JSON.stringify(read())!==JSON.stringify(baseline) ||
    JSON.stringify(without(witness.mask).pair)!==JSON.stringify(witness.pair))throw Error('Audit replay failed');
 $('#auditSummary').textContent=text(
  'Of 64 subsets, '+valid+' passed foreign key checks. The queries differed on '+different+' of those.',
  '64 alt kümeden '+valid+' tanesi yabancı anahtar denetimini geçti. Bunların '+different+' tanesinde sorguların sonuçları ayrıştı.');
 const keep=sources.filter((_,i)=>witness.mask&(1<<i)).join(', ');
 $('#auditWitness').textContent=text('Smallest example · Keep only '+keep+'.','En küçük örnek · Yalnız '+keep+' kaydını tutun.');
 $('#auditResult').textContent=witness.pair.map(fmtPair).join(' → ');
 $('#auditBase').textContent=baseline.map(fmtPair).join(' → ');
}
$('#auditPanel').ontoggle=()=>{if($('#auditPanel').open)inspectJoin()};

function drawScale(button){
 const [single,indexed,four,eight,rate]=JSON.parse(button.dataset.metrics);
 const values=[single,indexed,four,eight];
 for(const item of document.querySelectorAll('.scale-tabs button'))item.setAttribute('aria-pressed',String(item===button));
 const fmt=new Intl.NumberFormat(locale,{maximumFractionDigits:2});
 document.querySelectorAll('#scale-chart div').forEach((row,i)=>{
  row.querySelector('b').textContent=fmt.format(Math.round(values[i]))+' ms';
  const meter=row.querySelector('meter');
  meter.max=Math.max(...values);
  meter.value=values[i];
  meter.setAttribute('aria-label',row.textContent);
 });
 $('#rate').textContent=fmt.format(rate)+text(' requests/s with 8 clients',' istek/sn · 8 istemci');
}
for(const button of document.querySelectorAll('.scale-tabs button'))button.onclick=()=>drawScale(button);
const records=[...document.querySelectorAll('#exclusions [data-id]')];
const options=[...document.querySelectorAll('.screen-options button')];
const numberFmt=n=>n.toLocaleString(locale);
function replayScreen(){
 if(!db)return;
 const excluded=records.filter(el=>el.getAttribute('aria-pressed')==='true').map(el=>Number(el.dataset.id));
 const where=excluded.length?' WHERE seq NOT IN ('+excluded.join(',')+')':'';
 const [[before,after]]=select('SELECT COUNT(*), COUNT(*) + CASE WHEN MAX(marked)=1 THEN 30 ELSE 0 END FROM ledger'+where);
 $('#screen-old').textContent=numberFmt(before);
 $('#screen-new').textContent=numberFmt(after);
 $('#screen-gap').textContent=text('Gap ','Fark ')+(after>before?'+':'')+(after-before);
}
function drawScreen(){
 const size=Number(options.find(b=>b.getAttribute('aria-pressed')==='true').dataset.keep);
 const run=previewData.runs.find(r=>r.retained===size);
 const {pool,retained,minimum,group_probes,ordered_masks,space,estimates,sampling}=run;
 $('#pool-size').textContent=numberFmt(pool);
 $('#kept-size').textContent=retained;
 $('#min-size').textContent=minimum;
 const report=size===16?'screen-wide':'screen';
 $('[data-t="sqliteReport"]').href=report+'.html#lineage';
 $('[data-t="pgReport"]').href=report+'-postgres.html#lineage';
 const cost=numberFmt(ordered_masks)+' / '+numberFmt(space);
 $('#screen-work').textContent=text(
  'After '+group_probes+' group tests, the search checked '+cost+' subsets. The minimum applies only to the selected records.',
  group_probes+' grup deneyi sonrası '+cost+' alt küme incelendi. En küçük küme yalnızca seçilen kayıtlar için geçerli.');
 const fmt=new Intl.NumberFormat(locale,{minimumFractionDigits:2,maximumFractionDigits:2}).format;
 const chart=$('#intervals');
 chart.replaceChildren();
 const values=Object.values(estimates);
 const lo=Math.floor(Math.min(...values.map(e=>e.interval[0]))/5)*5;
 const hi=Math.ceil(Math.max(...values.map(e=>e.interval[1]))/5)*5;
 const x=v=>100*(v-lo)/(hi-lo)+'%';
 for(const [id,{mean,interval:[low,high]}] of Object.entries(estimates)){
  const row=document.createElement('div');
  row.className='estimate';
  row.innerHTML='<div><b></b><strong></strong><span></span></div><div class="whisker" aria-hidden="true"><i></i><em></em></div>';
  row.querySelector('b').textContent='#'+id;
  row.querySelector('strong').textContent=fmt(mean);
  row.querySelector('span').textContent=fmt(low)+' – '+fmt(high);
  const range=row.querySelector('i');
  range.style.left=x(low);
  range.style.width=100*(high-low)/(hi-lo)+'%';
  row.querySelector('em').style.left=x(mean);
  chart.append(row);
 }
 const axis=document.createElement('div');
 axis.className='estimate-axis';
 for(const value of [lo,(lo+hi)/2,hi]){
  const tick=document.createElement('span');
  tick.textContent=numberFmt(value);
  axis.append(tick);
 }
 chart.append(axis);
 const samples=numberFmt(sampling.permutations);
 $('#sampling-note').textContent=text(
  'SQLite baseline · '+samples+' random orderings. Each Hoeffding interval assumes an absolute contribution bound of '+sampling.absolute_bound+' and excludes selection uncertainty.',
  'İlk SQLite ölçümü · '+samples+' rastgele sıralama. Her kayıt için Hoeffding aralığı, mutlak katkının '+sampling.absolute_bound+' ile sınırlı olduğunu varsayar. Aday seçimindeki belirsizliği kapsamaz.');
 replayScreen();
}
for(const b of records)b.onclick=()=>{
 b.setAttribute('aria-pressed',String(b.getAttribute('aria-pressed')!=='true'));
 replayScreen();
};
$('#screen-reset').onclick=()=>{
 for(const b of records)b.setAttribute('aria-pressed','false');
 replayScreen();
};
for(const b of options)b.onclick=()=>{
 for(const option of options)option.setAttribute('aria-pressed',String(b===option));
 drawScreen();
};
const sales=[...document.querySelectorAll('#cause-demo [data-sale]')];
$('#joint-toggle').onchange=drawCauses;
function drawCauses(){
 const included=sales.filter(b=>b.getAttribute('aria-pressed')==='false');
 const total=included.reduce((sum,b)=>sum+Number(b.dataset.sale),0);
 const gap=total>=80?-30:0;
 $('#sale-old').textContent=total;
 $('#sale-new').textContent=total+gap;
 const joint=$('#joint-toggle').checked;
 const flagged=Number(included.includes($('[data-sale="25"]')));
 $('#joint-result').hidden=!joint;
 $('#joint-result').textContent=text('Flagged ','İşaretli ')+flagged+' → 0';
 for(const [i,a] of [...document.querySelectorAll('#sale-reports a')].entries()){
  a.href=(joint?'joint':'causes')+(i?'-postgres':'')+'.html#lineage';
 }
 $('#sale-status').textContent=gap?text('Gap −30','Fark −30'):
   joint&&flagged?text('Totals match · Counts differ','Toplamlar eşit · Sayılar farklı'):
   joint&&included.length===2?text('Both match · One of two minimum pairs','İki hücre de eşit · İki en küçük çiftten biri'):
   included.length===2?
   text('Gap 0 · One of four minimum pairs','Fark 0 · Dört en küçük çiftten biri'):
   text('Gap 0 · Two exclusions suffice','Fark 0 · İki kaydı çıkarmak yeterli');
}
for(const b of sales)b.onclick=()=>{
 b.setAttribute('aria-pressed',String(b.getAttribute('aria-pressed')!=='true'));
 drawCauses();
};
$('#sale-reset').onclick=()=>{
 for(const b of sales)b.setAttribute('aria-pressed','false');
 drawCauses();
};
function translate(){
 monitorDemo.render(locale);
 investigationDemo.render(locale);
 impactDemo.render(locale);
 lineageDemo.render(locale);
 drawScreen();
 drawCauses();
 document.documentElement.lang=locale;
 document.querySelectorAll('[data-t]').forEach(el=>{el.dataset.en??=el.textContent;el.textContent=text(el.dataset.en,translations[el.dataset.t])});
 drawScale($('.scale-tabs [aria-pressed=true]'));
 $('#lang').textContent=text('TR','EN');$('#lang').lang=text('tr','en');$('#lang').title=text('Türkçe','English');
 $('.kd-brand small').textContent=text('compare the rows behind a total','toplamı oluşturan kayıtları karşılaştır');
 $('.kd-grow').textContent=text('The example runs on your device.','Örnek cihazınızda çalışır.');
 $('#source').title=text('Download source','Kaynak kodunu indir');
 $('#source').setAttribute('aria-label',$('#source').title);
 $('#theme').setAttribute('aria-label',text('Switch theme','Temayı değiştir'));
 $('.kd-family summary').textContent=text('More projects','Diğer projeler');
 $('.kd-directory').textContent=text('Open source','Açık kaynak');
 $('.kd-by span').textContent=text('Built by','Geliştiren');
 $('.kd-foot a[href="https://github.com/onerkoray/sql-witness"]').textContent=text('GitHub source','GitHub kaynak kodu');
 $('.kd-directory').href='https://oss.korayoner.dev/#sqlwitness';
 $('.kd-family nav').setAttribute('aria-label',text('More projects','Diğer projeler'));
 $('.lab').setAttribute('aria-label',text('SQLite demo','SQLite örneği'));
 $('.tabs').setAttribute('aria-label',text('Example','Örnek'));
 $('#flow').setAttribute('aria-label',text('Order matching','Sipariş eşleştirme'));
 render()
}
$('#theme').onclick=()=>{choice=document.documentElement.dataset.theme==='dark'?'light':'dark';try{localStorage.setItem('theme',choice)}catch{}paint()};
$('#lang').onclick=()=>{locale=text('tr','en');try{localStorage.setItem('language',locale)}catch{}translate()};
function update(n){amount=Math.max(1,Math.min(9999,Math.round(n)||1));attempted=false;render()}
$('#down').onclick=()=>update(amount-1);$('#up').onclick=()=>update(amount+1);$('#amount').onchange=e=>update(+e.target.value);
$('#reset').onclick=()=>update(500);
document.querySelectorAll('[data-case]').forEach(b=>b.onclick=()=>{scene=b.dataset.case;update(500)});
$('#probe').onclick=()=>{
 if(!db)return;
 const baseline=JSON.stringify(evaluate(500));
 amount=500;
 trials=0;
 for(let step=0;step<24;step++){
 const distance=1+Math.floor(step/2);
 const n=500+(step%2?-distance:distance);
 trials++;
 const [a,b]=evaluate(n);
 if(sum(a)===sum(b)&&a.length===b.length)continue;
 if(JSON.stringify(evaluate(500))!==baseline||JSON.stringify(evaluate(n))!==JSON.stringify([a,b]))throw Error('Replay failed');
 amount=n;break
 }
 attempted=true;render()
};
function copy(btn,source){
 btn.onclick=async()=>{
 const value=source();
 try{await navigator.clipboard.writeText(value)}catch{
 const el=document.createElement('textarea');el.value=value;document.body.append(el);el.select();
 const ok=document.execCommand('copy');el.remove();if(!ok){window.prompt(text('Copy','Kopyala'),value);return}
 }
 btn.textContent=text('Copied','Kopyalandı');setTimeout(()=>btn.textContent=text(btn.dataset.en,translations[btn.dataset.t]),1300)
 }
}
copy($('#copy'),()=>scenarios[scene].join(';\n\n')+';');
copy($('#scan-copy'),()=>$('#scan-command').textContent);
copy($('#copyCmd'),()=>$('#command').textContent);
copy($('#copyPg'),()=>$('#pgCommand').textContent);
addEventListener('keydown',e=>{if(e.key==='/'&&!e.ctrlKey&&!e.metaKey&&!e.altKey){e.preventDefault();$('#amount').focus();$('#amount').select()}});
translate();
initSqlJs().then(SQL=>{
 db=new SQL.Database();
 db.run(previewData.fixture);
 replayScreen();
 db.run("CREATE TABLE orders(id INTEGER PRIMARY KEY, amount INTEGER); CREATE TABLE labels(order_id INTEGER REFERENCES orders(id),label TEXT); INSERT INTO orders VALUES(101,500),(102,500),(103,250); INSERT INTO labels VALUES(101,'a'),(101,'b'),(103,'c')");
 $('#runtime').textContent='SQLite '+select('SELECT sqlite_version()')[0][0];render()
}).catch(e=>{$('#status').textContent=text('SQLite could not start','SQLite başlatılamadı');console.error(e)});
