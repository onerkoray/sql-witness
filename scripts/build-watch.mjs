// Make a standalone inspection copy from disposable local PostgreSQL fixtures.
import {readFileSync,writeFileSync} from 'node:fs';
import assert from 'node:assert/strict';
const read=file=>readFileSync(file,'utf8').replaceAll('\r\n','\n');
const sample=JSON.parse(read('target/watch-recording.json'));
assert.equal(sample.latest.mode,'postgres_wal');
assert.equal(sample.totals.events,6406);
assert.equal(sample.totals.transactions,53);
assert(sample.alerts.length>=3);
for (const alert of sample.alerts) {
 assert(alert.changed_tables.every(table=>['public.wal_sales','public.wal_tags'].includes(table)));
 assert.deepEqual(alert.queries.map(q=>q.name),['totals','overview','tags']);
}
const sources={};
if(process.argv.includes('--observe')){
 const d=JSON.parse(read('target/anomaly-recording.json'));
 assert.equal(d.latest.events,96);
 assert.equal(d.latest.changed_cells,17);
 assert(d.latest.anomaly.hits.some(h=>h.metric==='events'&&h.new));
 assert.deepEqual(d.latest.queries.map(q=>q.name),['totals','overview','tags']);
 sources.anomaly_demo=d;
}
if(process.argv.includes('--fleet')){
 const data=JSON.parse(read('target/fleet-recording.json'));
 for(const key of ['sales','catalog']){
  const d=data[key];
  assert.equal(d.latest.source,key);
  assert.equal(d.alerts.length,6);
  assert.equal(d.latest.history.delivered,key==='sales'?6:0);
  assert.equal(d.totals.events,key==='sales'?183:35);
  sources[key]=d;
 }
}
sources.load_test=sample;
const embed=JSON.stringify({kind:'fleet',sources}).replaceAll('<','\\u003c');
const js=read('src/dashboard.js').split('async function refresh(){');
assert.equal(js.length,2);
const setup=`
$('notify').hidden=true;
$('pause').hidden=true;
put('note','Yerel PostgreSQL deneyi · Bir bildirim seçerek o ölçümün sorgularını ve sütunlarını incele.');
updatePanel(${embed});
const recorded=()=>status('Kaydedilmiş oturum');
$('source').addEventListener('change',recorded);
recorded();
document.querySelector('details').open=true;
`;
const html=read('src/dashboard.html')
 .replace('Canlı veri kökeni · SQL Witness','Kaydedilmiş ölçüm · SQL Witness')
 .replace('<h1>Canlı veri kökeni</h1>','<h1>Veri kökeni örneği</h1>')
 .replace('<link rel="stylesheet" href="style.css">','<style>'+read('src/dashboard.css')+'</style>')
 .replace('<script defer src="app.js"></script>','')
 .replace('</body>',()=>'<script>'+js[0]+setup+'</script></body>');
assert(!html.includes('fetch(') && !html.includes('src="app.js"'));
writeFileSync(process.argv[2]||'target/watch-preview.html',html);
