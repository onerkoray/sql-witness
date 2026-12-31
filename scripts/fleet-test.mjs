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
   assert.match(await page.innerText('#delivery'),source==='sales'?/6 teslim/:/kapalı/);
   assert.equal(await page.locator('.alert').count(),count);
   await page.locator('.alert').last().click();
   assert.equal(await page.locator('details.affected').count(),source==='sales'?2:1);
   assert(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
  }
  if(offline){
   await page.selectOption('#source','load_test');
   assert.equal(await page.textContent('#events'),'6.406');
   assert.equal(await page.textContent('#connection'),'Kaydedilmiş oturum');
  }else await page.screenshot({path:'target/fleet-'+width+'.png',fullPage:true});
  assert.deepEqual(errors,[]);
  await page.close();
 }
}finally{await browser.close()}
