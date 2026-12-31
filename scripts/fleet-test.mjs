import {chromium} from 'playwright-core';
import assert from 'node:assert/strict';
import {pathToFileURL} from 'node:url';
const offline=process.argv[2]==='--offline';
const url=offline?pathToFileURL(process.argv[3]):new URL(process.argv[2]);
if(!offline)assert.equal(url.hostname,'127.0.0.1');
const browser=await chromium.launch({channel:process.env.BROWSER_CHANNEL||'chrome',headless:true});
try{
 for(const width of [1360,390]){
  const page=await browser.newPage({viewport:{width,height:980},colorScheme:width===390?'dark':'light'});
  const errors=[];
  page.on('pageerror',e=>errors.push(e.message));
  page.setDefaultTimeout(6000);
  if(offline)await page.route(/^https?:/,r=>{errors.push(r.request().url());return r.abort()});
  await page.goto(url.href);
  for(const [source,events,count] of [['sales','183',6],['catalog','35',6],['sales','183',6]]){
   await page.selectOption('#source',source);
   await page.waitForFunction(value=>document.querySelector('#events').textContent===value,events);
   assert.match(await page.innerText('#history'),/100/);
   if(!offline){
    await page.click('#open-range');
    await page.waitForSelector('#range-table:not([hidden])');
    assert.match(await page.innerText('#range-summary'),source==='sales'?/191 WAL/:/36 WAL/);
    await page.locator('#range-rows button:enabled').first().click();
    await page.waitForFunction(()=>document.querySelector('#stamp').textContent.includes('Arşiv'));
    assert.equal(await page.locator('#map path').count(),3);
    await page.click('#recent');
    await page.click('#lookup button');
    await page.waitForFunction(()=>document.querySelector('#stamp').textContent.includes('Arşiv'));
    await page.click('#recent');
    if(source==='catalog')await page.locator('#archive').screenshot({path:'target/range-'+width+'.png'});
    await page.click('#range-day');
    await page.waitForSelector('#range-table:not([hidden])');
    assert(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
    await page.fill('#range-to','2001-01-01T00:00');
    await page.click('#range-form button[type=submit]');
    assert.match(await page.innerText('#range-summary'),/sonra olmalı/);
    await page.click('#open-range');
   }
   assert.match(await page.innerText('#delivery'),source==='sales'?/6 teslim/:/kapalı/);
   assert.equal(await page.locator('.alert').count(),count);
   await page.locator('.alert').last().click();
   assert.equal(await page.locator('#map [role=button]').count(),5);
   const totals=page.locator('#map [aria-label^="totals"]');
   await totals.press('Enter');
   assert.match(await page.textContent('#focus'),/wal_sales.+1 bağlı sorgu/);
   assert.equal(await page.locator('#map [role=button].dim').count(),2);
   assert(await page.evaluate(()=>document.querySelector('#map-scroll').scrollWidth<=document.querySelector('#map-scroll').clientWidth));
   if(source==='sales')await page.locator('#dependencies').screenshot({path:'target/lineage-map-'+width+'.png'});
   await totals.press('Enter');
   assert.equal(await page.locator('details.affected').count(),source==='sales'?2:1);
   assert(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
  }
  if(offline){
   if(await page.locator('option[value=anomaly_demo]').count()){
    await page.selectOption('#source','anomaly_demo');
    assert.match(await page.textContent('#spike'),/WAL olayı 96/);
    assert.match(await page.textContent('#spike'),/Değişen hücre 17/);
    assert.match(await page.textContent('#traces'),/OTLP/);
    await page.locator('#map [aria-label^="totals"]').click();
    await page.locator('#dependencies').screenshot({path:'target/anomaly-'+width+'.png'});
    await page.click('#compare-demo');
    assert.equal(await page.locator('#map .inserted path').count(),1);
    await page.click('#earlier');
    assert.equal(await page.locator('#map .deleted path').count(),1);
    assert.match(await page.innerText('#why'),/totals/);
    await page.click('#recent');
    assert(await page.locator('#diff').isHidden());
   }
   await page.selectOption('#source','load_test');
   assert.equal(await page.textContent('#events'),'6.406');
   assert.equal(await page.textContent('#connection'),'Kaydedilmiş oturum');
  }else await page.screenshot({path:'target/fleet-'+width+'.png',fullPage:true});
  assert.deepEqual(errors,[]);
  await page.close();
 }
}finally{await browser.close()}
