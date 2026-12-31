// Export only the counts and well-known query names from the disposable fleet fixture.
import assert from 'node:assert/strict';
import {readFileSync,writeFileSync} from 'node:fs';
const fleet=JSON.parse(readFileSync('target/fleet-recording.json','utf8'));
const count=n=>{assert(Number.isSafeInteger(n)&&n>=0);return n};
const output={};
for(const name of ['sales','catalog']){
 const d=fleet[name],h=d.latest.history;
 assert.equal(d.alerts.length,6);
 assert.equal(h.delivered,name==='sales'?6:0);
 assert.equal(h.pending,0);
 const changes=d.alerts.slice().reverse().map(r=>{
  assert.equal(r.source,name);
  assert.deepEqual(r.queries.map(q=>q.name),['totals','overview','tags']);
  const queries=r.queries.map(q=>count(q.delta.changed_cells));
  assert.equal(queries.reduce((a,b)=>a+b),r.changed_cells);
  return {events:count(r.events),cells:count(r.changed_cells),queries};
 });
 output[name]={stored:count(h.stored),delivered:count(h.delivered),changes};
}
writeFileSync('web/monitor-data.js','// PostgreSQL · local two-database fixture · impact samples in capture order\nconst monitorData='+JSON.stringify(output,null,1)+';\n');

// Only publish the measured counts, timestamps and approved dependency labels.
const observations=JSON.parse(readFileSync('target/comparison-recording.json','utf8'));
const allowed=new Set(['public.wal_sales','public.wal_tags','totals','teams','overview','tags']);
assert.equal(observations.length,3);
const snapshots=observations.map(r=>{
 const edges=[];
 for(const q of r.queries){
  assert(allowed.has(q.name));
  for(const input of q.inputs){assert(allowed.has(input));edges.push([input,q.name])}
 }
 return {time:count(r.time_ms),edges};
});
const first=observations[0],cause=first.explanation;
assert.deepEqual(cause.candidate_tables,['public.wal_sales']);
assert.equal(cause.evidence,'single_source');
const hits=['events','changed_cells'].map(key=>{
 const v=first.anomaly.hits.find(h=>h.metric===key);
 return {observed:count(v.observed),median:count(v.median),threshold:count(v.threshold)};
});
const rank=cause.ranked_queries.map(q=>{assert(allowed.has(q.query));return [q.query,count(q.cells)]});
assert.deepEqual(rank,[['totals',16],['overview',1]]);
assert.deepEqual(hits.map(h=>h.observed),[96,17]);
assert(snapshots[0].time<snapshots[1].time&&snapshots[1].time<snapshots[2].time);
writeFileSync('web/investigation-data.js','// Disposable PostgreSQL snapshots. No live connections.\nconst investigationData='+JSON.stringify({hits,rank,snapshots})+';\n');
