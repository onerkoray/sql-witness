import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
export async function checkGraph(page,width,offline=false){
 const fits=async()=>assert(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth),'Overflow at '+width);
 const {repo,binaryTag}=JSON.parse(readFileSync('scripts/project.json'));
 assert.equal(await page.getAttribute('#release-link','href'),'https://github.com/'+repo+'/releases/tag/'+binaryTag);
 assert.equal(await page.textContent('#release-link'),binaryTag+' ↗');
 const times=JSON.parse(readFileSync('parallel-validation.json'));
 const fmt=n=>n.toLocaleString('tr',{minimumFractionDigits:2,maximumFractionDigits:2});
 await page.waitForSelector('#trace-sources button');
 await page.evaluate(()=>document.fonts.ready);
 await fits();
 assert.equal(await page.locator('#trace-lines path').count(),5);
 if(offline)await page.screenshot({path:'target/front-'+width+'.png'});
 await page.click('#track-how summary');
 assert.match(await page.textContent('#wal-timing'),/64[,.]000/);
 assert.match(await page.textContent('#local-timing'),/SQLite/);
 await fits();
 await page.click('#track-how summary');
 const preview=JSON.parse(readFileSync('web/impact-validation.json','utf8'));
 assert.equal(await page.textContent('#impact-runs'),'3');
 assert.equal(await page.textContent('#impact-reuse'),'1');
 assert.equal(await page.textContent('#impact-cells'),'3');
 assert.match(await page.textContent('#impact-result'),/regional.sales/);
 await page.locator('[data-node=overview]').press('Enter');
 assert.match(await page.textContent('#impact-result'),/overview.total/);
 for(const key of ['label','noop','unchanged','update']){
  await page.click('[data-event='+key+']');
  const data=preview.journal.scenarios[key];
  assert.equal(await page.textContent('#impact-runs'),String(data.executed));
  assert.equal(await page.textContent('#impact-reuse'),String(data.reused));
  assert.equal(await page.textContent('#impact-cells'),String(data.changed_cells));
  for (const q of data.queries)assert.equal(await page.getAttribute('[data-node='+q.name+']','class'),q.status);
  await fits();
 }
 for(const [key,data] of [['wide',preview.sqlite[0]],['limit',preview.sqlite[1]],['pg',preview.pg]]){
  await page.click('[data-pool='+key+']');
  const ms=data.median_ms||data.elapsed_ms;
  assert.equal(await page.textContent('#speedup'),fmt(ms[1]/ms[4])+'×');
  assert.deepEqual(await page.locator('.scan-row b').allTextContents(),[1,4].map(k=>fmt(ms[k]/1000)+' sn'));
  assert.equal(await page.getAttribute('#timings','href'),'impact-validation.json');
  await fits();
 }
 await page.click('[data-scope=both]');
 assert.equal(await page.locator('#trace-sources button').count(),1);
 assert.match(await page.textContent('#trace-sources'),/#102/);
 await page.click('[data-scope=one]');
 assert.equal(await page.locator('#trace-sources button').count(),3);
 await page.locator('#trace-sources button').filter({hasText:'#104'}).press('Enter');
 assert.equal(await page.textContent('#trace-before strong'),'1.000');
 assert.equal(await page.textContent('#trace-after strong'),'1.250');
 await fits();
 await page.click('[data-graph=graph-joint]');
 await page.click('[data-scope=solution]');
 assert.equal(await page.textContent('#trace-before strong'),'55');
 await page.selectOption('#graph-pair','1');
 assert.equal(await page.textContent('#trace-before strong'),'75');
 await page.selectOption('#graph-column','1');
 assert.equal(await page.textContent('#trace-before strong'),'0');
 assert.equal(await page.locator('#trace-lines path').count(),1);
 await fits();
 await page.click('[data-graph=parallel]');
 assert.equal(await page.locator('#trace-sources button').count(),3);
 assert.equal(await page.textContent('#trace-before strong'),'99.997');
 assert.equal(await page.textContent('#trace-after strong'),'99.997');
 assert.equal(await page.getAttribute('#trace-report','href'),'parallel.html#lin-map');
 await page.click('[data-scope=all]');
 assert.equal(await page.locator('#trace-sources button').count(),10);
 await page.click('[data-scope=one]');
 assert.equal(await page.locator('#trace-sources button').count(),0);
 await page.click('#trace-reset');
 await page.click('[data-graph=graph]');
 for(const key of ['sqlite_limit','sqlite']){
  await page.click('[data-pool='+key+']');
  const {median_ms:m}=times[key];
  assert.equal(await page.textContent('#speedup'),fmt(m[1]/m[4])+'×');
  assert.deepEqual(await page.locator('.scan-row b').allTextContents(),[1,4].map(k=>fmt(m[k]/1000)+' sn'));
  await fits();
 }
}
