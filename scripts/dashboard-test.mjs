import {chromium} from 'playwright-core';
import assert from 'node:assert/strict';
import {mkdirSync} from 'node:fs';
const root=new URL(process.argv[2]);
assert.equal(root.hostname,'127.0.0.1');
const browser=await chromium.launch({channel:process.env.BROWSER_CHANNEL||'chrome',headless:true});
mkdirSync('target',{recursive:true});
try{
 for(const width of [1360,390,320,768]){
  const page=await browser.newPage({viewport:{width,height:980},colorScheme:width===390?'dark':'light'});
  page.setDefaultTimeout(6000);
  const errors=[];
  page.on('pageerror',e=>errors.push(e.message));
  page.on('console',e=>{if(e.type()==='error')errors.push(e.text().slice(0,90))});
  await page.route('**/*',route=>{
   if(route.request().url().startsWith(root.href))return route.continue();
   errors.push('Non-local request');return route.abort();
  });
  await page.goto(root.href);
  await page.waitForSelector('#connection.live');
  assert.equal(await page.textContent('#events'),'6.406');
  assert.equal(await page.textContent('#transactions'),'53');
  assert.equal(await page.locator('details').count(),3);
  assert.equal(await page.locator('#plot polyline').count(),2);
  assert(await page.locator('.alert').count()>=3);
  await page.locator('summary').first().click();
  assert.match(await page.locator('details[open]').textContent(),/wal_sales/);
  await page.waitForTimeout(450);
  assert.equal(await page.locator('details[open]').count(),1);
  await page.locator('.alert').last().click();
  assert.match(await page.textContent('#summary'),/Seçili bildirim/);
  assert.match(await page.textContent('#queries'),/4 hücre/);
  await page.click('#recent');
  assert.match(await page.textContent('#summary'),/Son hareket/);
  await page.click('#pause');
  const stamp=await page.textContent('#updated');
  await page.waitForTimeout(1050);
  assert.equal(await page.textContent('#updated'),stamp);
  await page.click('#pause');
  try{
   await page.waitForFunction(old=>document.querySelector('#updated').textContent!==old,stamp);
  }catch(error){
   console.error({width,errors,stamp,status:await page.textContent('#connection'),paused:await page.getAttribute('#pause','aria-pressed')});
   throw error;
  }
  assert(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
  await page.screenshot({path:'target/watch-'+width+'.png',fullPage:true});
  await page.click('#theme');
  assert.equal(await page.locator('html').evaluate(el=>el.classList.contains('dark')),width!==390);
  await page.context().grantPermissions(['notifications'],{origin:root.origin});
  await page.click('#notify');
  await page.waitForSelector('#notify[aria-pressed="true"]');
  await page.click('#notify');
  assert.equal(await page.getAttribute('#notify','aria-pressed'),'false');
  assert.deepEqual(errors,[]);
  await page.close();
 }
}finally{await browser.close()}
