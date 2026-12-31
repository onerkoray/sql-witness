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
