// Keep the offline preview tied to checked, synthetic CLI output.
import assert from 'node:assert/strict';
import {readFileSync,writeFileSync} from 'node:fs';
const {pg,journal,sqlite,sqliteTrack,wal}=JSON.parse(readFileSync('web/impact-validation.json','utf8'));
assert.deepEqual(wal,JSON.parse(readFileSync('wal-validation.json','utf8')));
assert.equal(wal.engine,pg.engine);
assert.equal(wal.replay_events,0);
assert(wal.full_refresh_equal && wal.writers===8 && wal.events===64000);
assert.equal(pg.pool,2_000_000);
assert.equal(journal.orders,pg.pool);
assert.equal(pg.engine,journal.engine);
assert.equal(pg.server,journal.server);
assert.deepEqual(sqlite.map(s=>s.pool),[2_000_000,4_194_304]);
for (const run of [pg,...sqlite]){
 assert(run.serial_parallel_equal && (run.source_unchanged || run.source_aggregates_unchanged));
 assert.equal(run.minimum,3);
 assert.equal(run.known_sources.length,run.minimum);
 for(const id of [1,4])assert((run.median_ms||run.elapsed_ms)[id]>0);
}
for(const key of ['gap_rejected','rollback_excluded','disabled_trigger_rejected','failed_read_preserved_cursor','stream_reset_rejected'])assert(journal[key]);
const scenarios=journal.scenarios;
for(const [name,cells,executed] of [['update',3,3],['label',1,1],['noop',0,3],['unchanged',0,0]]){
 const run=scenarios[name];
 assert.equal(run.mode,'postgres_journal');
 assert.equal(run.changed_cells,cells);
 assert.equal(run.executed,executed);
 assert.equal(run.reused,4-executed);
 assert.deepEqual(run.queries.map(q=>q.name),['amounts','regional','overview','tags']);
 assert.equal(run.queries.reduce((n,q)=>n+q.delta.changed_cells,0),cells);
}
const js='const impactData = '+JSON.stringify({pg,journal,sqlite,sqliteTrack,wal}).replaceAll('<','\\u003c')+';\n';
if(process.argv.includes('--write'))writeFileSync('web/impact-data.js',js);
else assert.equal(readFileSync('web/impact-data.js','utf8').trim(),js.trim(),'Regenerate with node scripts/impact-data.mjs --write');
