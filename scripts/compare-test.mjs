import {chromium} from 'playwright-core';
import assert from 'node:assert/strict';
import {writeFileSync} from 'node:fs';

const [url,start,middle,end]=process.argv.slice(2);
assert.equal(new URL(url).hostname,'127.0.0.1');
const browser=await chromium.launch({channel:process.env.BROWSER_CHANNEL||'chrome',headless:true});
try{
 for(const width of [1360,390]){
  const page=await browser.newPage({viewport:{width,height:960},timezoneId:'UTC'});
  const errors=[];
  page.on('pageerror',e=>errors.push(e.message));
  page.setDefaultTimeout(7000);
  await page.goto(url);
  await page.waitForSelector('#connection.live');
  await page.click('#open-range');
  await page.waitForSelector('#range-table:not([hidden])');
  const fill=(key,t)=>page.fill(key,new Date(Number(t)).toISOString().slice(0,23));
  await fill('#compare-at',start);
  await fill('#asof',middle);
  await page.click('#compare-run');
  await page.waitForSelector('#map .inserted path');
  assert.match(await page.innerText('#edge-changes'),/public.wal_sales → overview/);
  await page.click('#earlier');
  assert.equal(await page.locator('#map .deleted path').count(),1);
  assert.match(await page.innerText('#why'),/totals/);
  await page.locator('#why button').first().click();
  assert.match(await page.innerText('#focus'),/total \(16\)/);
  await fill('#asof',end);
  await page.click('#compare-run');
  await page.waitForSelector('#map .inserted rect');
  assert.match(await page.innerText('#edge-changes'),/teams/);
  await page.locator('#dependencies').screenshot({path:'target/diff-'+width+'.png'});
  await page.click('#recent');
  assert(await page.locator('#diff').isHidden());
  assert(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
  await page.waitForFunction(()=>Number(document.querySelector('#events').textContent)>=96);
  const metrics=await (await page.request.get(url+'metrics')).text();
  assert.match(metrics,/sql_witness_anomalies_total\{source="default"\} [1-9]/);
  assert.match(metrics,/sql_witness_otlp_sent_total\{source="default"\} [1-9]/);
  assert(!metrics.includes('wal_sales'));
  writeFileSync('target/observability.prom',metrics);
  assert.deepEqual(errors,[]);
  await page.close();
 }
}finally{await browser.close()}
