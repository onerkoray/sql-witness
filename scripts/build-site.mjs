import './impact-data.mjs';
// Extend a build copy of the profile kit. The source checkout is read only.
import {mkdirSync as mkdir,copyFileSync as cp,readFileSync as read,writeFileSync as write,existsSync,cpSync} from 'node:fs';
import {resolve,join} from 'node:path';
import {execFileSync as exec} from 'node:child_process';
import wawoff from 'wawoff2';
import assert from 'node:assert/strict';
const p=JSON.parse(read('scripts/project.json'));
const temp='target/site-build';
const kit=join(temp,'site-kit');
for(const d of [kit,'web/vendor','web/downloads'])mkdir(d,{recursive:true});
const base=read('scripts/kit/kit.mjs','utf8');
const {FAMILY}=await import('./kit/kit.mjs');
assert.deepEqual(FAMILY.find(item=>item.id===p.id),p,'Update the vendored catalogue and scripts/project.json together');
write(join(kit,'kit.mjs'),base);
cp('scripts/kit/kit.css',join(kit,'kit.css'));
cp('scripts/kit/LICENSE','web/kit-LICENSE.txt');
cp('node_modules/sql.js/dist/sql-asm.js','web/vendor/sql-asm.js');
cp('node_modules/sql.js/LICENSE','web/vendor/LICENSE.txt');
for(const file of ['postgres.sql','pg-before.sql','pg-after.sql'])cp('examples/'+file,'web/'+file);
cp('postgres-validation.json','web/postgres-validation.json');
cp('lineage-validation.json','web/lineage-validation.json');
cp('SQL-Witness-Audit.html','web/audit.html');
cp('SQL-Witness-Tree.html','web/tree.html');
for(const name of ['Effects','Effects-Postgres','Sets','Sets-Postgres','Causes','Causes-Postgres','Joint','Joint-Postgres','Screen','Screen-Postgres','Screen-Wide','Screen-Wide-Postgres','Graph','Graph-Joint','Parallel']){
 cp('SQL-Witness-'+name+'.html','web/'+name.toLowerCase()+'.html');
}
// Ship only the public fixture values needed for the interactive graph.
const parallel=JSON.parse(read('parallel-validation.json'));
const stable='sql-witness '+JSON.parse(read('package.json')).version;
const cases={};
for(const file of ['graph','graph-joint','parallel']){
 const page=read('web/'+file+'.html','utf8');
 assert(page.includes('SQL Witness '+stable.split(' ')[1]+' ·'));
 const match=page.match(/<script id="lin-data" type="application\/json">([\s\S]*?)<\/script>/);
 assert(match,file);
 const {sources,cells,explanation,screening}=JSON.parse(match[1]);
 const reports=explanation?[explanation,...(explanation.additional||[])]:[];
 const value=v=>v.present?v.display:null;
 cases[file]={
  records:sources.map(s=>[s.table,s.id[0]]),
  cells:cells.map(({column,baseline,effects},i)=>{
   const trials=sources.map((_,k)=>effects.map(side=>{
    const effect=side.find(e=>e.sources.length===1 && e.sources[0]===k);
    return effect?{result:value(effect.result)}:null;
   }));
   const solutions=(reports[i]?.solutions||[]).map(s=>({ids:s.sources,values:s.result.map(value)}));
   return {column,baseline:baseline.map(value),trials,solutions};
  })
 };
 if(file==='parallel'){
  assert.equal(screening.pool,parallel.sqlite.pool);
  assert.equal(screening.retained,sources.length);
  const solution=explanation.solutions[0];
  assert.deepEqual(solution.sources.map(i=>sources[i].id[0]).sort((a,b)=>a-b),parallel.sqlite.known_sources);
 }
}
const runs={};
for(const [key,size] of [['sqlite',100000],['sqlite_limit',262144]]){
 const {engine,pool,minimum,retained,elapsed_ms,median_ms,serial_parallel_equal,source_unchanged}=parallel[key];
 assert.equal(engine,stable);
 assert.equal(pool,size);
 assert(serial_parallel_equal && source_unchanged);
 for(const count of [1,4]){
  const times=[...elapsed_ms[count]].sort((a,b)=>a-b);
  assert.equal(times.length,size===100000?3:1);
  assert(times.every(n=>n>0&&Number.isFinite(n)));
  assert.equal(median_ms[count],times[Math.floor(times.length/2)]);
 }
 runs[key]={pool,minimum,retained,median_ms,repeats:elapsed_ms[1].length};
}
cp('parallel-validation.json','web/parallel-validation.json');
write('web/graph-data.js','const graphExamples = '+JSON.stringify({cases,runs},null,2)+';\n');
cp('causal-validation.json','web/causal-validation.json');
for(const file of ['screen-validation.json','shapley-validation.json'])cp(file,'web/'+file);
// Bundle the two measured runs and their original SQLite fixture for file:// use.
const {sqlite,wide}=JSON.parse(read('screen-validation.json'));
const fixture=read('examples/screen.sql','utf8').replaceAll('\r','');
for(const run of [sqlite,wide]){
 assert.equal(run.pool,8192);
 assert.deepEqual(Object.keys(run.estimates),['1777','5321','8189']);
 assert.equal(run.sampling.confidence,0.95);
 assert.equal(run.sampling.interval_method,'hoeffding');
 // Changing the shortlist must open the same analysis that the chart shows.
 for(const suffix of ['','-postgres']){
  const file='web/screen'+(run.retained===16?'-wide':'')+suffix+'.html';
  const data=read(file,'utf8').match(/<script id="lin-data" type="application\/json">([\s\S]*?)<\/script>/);
  assert(data,file);
  const {sources,explanation}=JSON.parse(data[1]);
  assert.equal(sources.length,run.retained,file);
  assert.equal(explanation.minimum_size,run.minimum,file);
  assert.equal(explanation.examined,run.ordered_masks,file);
  const estimates={};
  for(const record of explanation.records){
   const [key]=sources[record.source].id;
   if(Object.hasOwn(run.estimates,key))estimates[key]=record.estimate.gap_share;
  }
  assert.deepEqual(estimates,run.estimates,file);
 }
}
assert.deepEqual([sqlite.retained,wide.retained],[10,16]);
write('web/preview-data.js','const previewData = '+JSON.stringify({fixture,runs:[sqlite,wide]},null,2)+';\n');
cp('effects-validation.json','web/effects-validation.json');
cp('SQL-Witness-Tree-Postgres.html','web/tree-postgres.html');
cp('load-sqlite.json','web/load-sqlite.json');
cp('load-postgres.json','web/load-postgres.json');
cp('SQL-Witness-Lineage.html','web/lineage.html');
cp('SQL-Witness-Window.html','web/window.html');
cp('SQL-Witness-Stages-Postgres.html','web/postgres-stages.html');
cp('stages-validation.json','web/stages-validation.json');
cp('SQL-Witness-Focus.html','web/focus.html');
cp('SQL-Witness-Postgres.html','web/postgres-focus.html');
cp('focus-validation.json','web/focus-validation.json');
cp('SQL-Witness-Demo.html','web/report.html');
cp('validation.json','web/validation.json');
const {version}=JSON.parse(read('package.json'));
const metrics=JSON.parse(read('benchmark.json'));
assert.equal(metrics.engine,'sql-witness '+version);
const million=metrics.workloads.find(x=>x.rows_per_side===1000000 && x.key==='id');
assert(million);
let html=read('web/index.html','utf8');
html=html.replaceAll(/SQL-Witness-[\d.]+-/g,'SQL-Witness-'+version+'-').replace(/<small>v[\d.]+<\/small>/,'<small>v'+version+'</small>');
for(const db of ['sqlite','postgres']){
 const file='scale-'+db+'.json';
 const s=JSON.parse(read(file));
 assert.equal(s.engine,'sql-witness '+version);
 assert.equal(s.rows,2000000);
 assert.deepEqual(s.parallel.map(x=>x.workers),[4,8]);
 const values=[s.primary_only.median_ms,s.indexed.median_ms,...s.parallel.map(x=>x.median_ms),s.parallel[1].requests_per_second];
 assert(values.every(x=>Number.isFinite(x)&&x>0));
 const key='data-engine="'+db+'"';
 html=html.replace(new RegExp(key+'( data-metrics="[^"]*")?'),key+' data-metrics="'+JSON.stringify(values)+'"');
 cp(file,'web/'+file);
}
for(const key of ['ordered','buffered']){
 for(const [unit,value] of [['ms',Math.round(million[key].median_ms)],['MiB',Number(million[key].median_peak_mib.toFixed(2))]]){
  const tag='<td id="'+key+'-'+unit.toLowerCase()+'">';
  assert(html.includes(tag));
  html=html.replace(new RegExp(tag+'[^<]*'),tag+value+' '+unit);
 }
}
const rows=[];
for(const db of ['sqlite','postgres']){
 const load=JSON.parse(read('load-'+db+'.json'));
 assert.equal(load.engine,'sql-witness '+version);
 assert.equal(load.rows,100000);
 const engine=db==='sqlite'?'SQLite':load.database.match(/^PostgreSQL \d+/)?.[0];
 assert(engine);
 for(const w of load.workloads){
  const label={recursive:'Recursive CTE',grouped_window:'Grouped window'}[w.name];
  assert(label);
  rows.push(`<tr><th>${engine}<br><span data-t="${w.name}">${label}</span></th><td>${Math.round(w.serial_median_ms)} ms</td><td>${Math.round(w.parallel_median_ms)} ms</td></tr>`);
 }
}
html=html.replace(/<tbody id="load-body">[\s\S]*?<\/tbody>/,'<tbody id="load-body">'+rows.join('\n')+'</tbody>');
write('web/index.html',html);
cp('benchmark.json','web/benchmark.json');
for(const font of ['inter','jetbrains-mono']){
 const data=await wawoff.decompress(read('web/fonts/'+font+'-latin-wght-normal.woff2'));
 write(join(temp,font+'.ttf'),data);
}
const env={...process.env,KIT_FONTS:temp+'/inter.ttf:'+temp+'/jetbrains-mono.ttf'};
for(const mode of ['stamp','icons','check']){
 exec(process.execPath,[join(kit,'kit.mjs'),mode,'web'],{env,stdio:'inherit'});
}
const profile=process.argv[2];
if(profile){
 const origin=resolve(profile);
 const out='oss-preview';
 mkdir(out,{recursive:true});
 mkdir(temp+'/oss/research',{recursive:true});
 const copy=(name)=>cpSync(join(origin,name),join(temp,name),{recursive:true});
 for(const name of ['site-kit/packages.mjs','site-kit/fonts','oss/assets','oss/kit.json','oss/research/works.json','oss/directory.js','oss/directory.css'])copy(name);
 // Run only the catalogue section of the profile build in the staging directory.
 const builder=read(join(origin,'oss/build.mjs'),'utf8').split("writeFileSync('dist/404.html'")[0];
 assert(builder.includes("writeFileSync('dist/directory.html',html)"));
 write(temp+'/oss/build.mjs',builder.replace("rmSync('dist/index.html', {force:true});",""));
 exec(process.execPath,['oss/build.mjs'],{cwd:temp,stdio:'inherit'});
 cpSync(temp+'/dist',out,{recursive:true});
 const dir=read(out+'/directory.html','utf8').replace(/<link rel="preload"[^>]+>/g,'').replace('class="brand kd-brand" href="./"','class="brand kd-brand" href="directory.html"').replaceAll(p.url+'report.html','../web/report.html').replaceAll(p.url,'../web/index.html').replace('<head>','<head>\n<meta name="robots" content="noindex"><script src="preview.js"></script>');
 assert(dir.includes('id="sqlwitness"'));
 write(out+'/directory.html',dir);
 write(out+'/preview.js',"if (!location.hash) history.replaceState(null,'','#sqlwitness');\n");
}
for(const kind of ['source','Windows-x64']){
 const zip='SQL-Witness-'+version+'-'+kind+'.zip';
 if(existsSync(zip))cp(zip,'web/downloads/'+zip);
}
