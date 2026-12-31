import {chromium} from 'playwright-core';
import assert from 'node:assert/strict';
import {createServer} from 'node:http';
import {resolve,extname,sep} from 'node:path';
import {readFileSync} from 'node:fs';
const live=process.argv.includes('--live');
const root=resolve('web')+sep;
const local=createServer((req,res)=>{
 const file=resolve(root,req.url==='/'?'index.html':req.url.slice(1));
 if(!file.startsWith(root))return res.writeHead(404).end();
 try{
  const body=readFileSync(file);
  const type={'.html':'text/html; charset=utf-8','.js':'text/javascript; charset=utf-8','.json':'application/json','.css':'text/css','.svg':'image/svg+xml','.woff2':'font/woff2'};
  res.writeHead(200,{'Content-Type':type[extname(file)]||'application/octet-stream'}).end(body);
 }catch{res.writeHead(404).end()}
});
if(!live)await new Promise(done=>local.listen(0,'127.0.0.1',done));
const url=live?'https://sqlwitness.korayoner.dev/':'http://127.0.0.1:'+local.address().port+'/';
const browser=await chromium.launch({channel:process.env.BROWSER_CHANNEL||'chrome',headless:true});
try{
 for(const width of [320,390,768,1360]){
  const page=await browser.newPage({viewport:{width,height:960},colorScheme:width===390?'dark':'light',locale:'en-US'});
  const errors=[];
  page.on('pageerror',e=>errors.push(e.message));
  if(!live)await page.route(/^https?:/,r=>{if(r.request().url().startsWith(url))return r.continue();errors.push(r.request().url());return r.abort()});
  page.setDefaultTimeout(12000);
  await page.goto(url,{waitUntil:'domcontentloaded',timeout:45000});
  await page.waitForSelector('#case-left path');
  await page.evaluate(()=>document.fonts.ready);
  await page.click('#investigate-jump');
  assert.match(await page.innerText('#case-title'),/What triggered/);
  assert.equal(await page.locator('#case-left path.loss').count(),1);
  assert.equal(await page.locator('#case-right path.gain').count(),1);
  assert.match(await page.innerText('#case-delta'),/public.wal_sales → overview/);
  await page.click('#lang');
  assert.match(await page.innerText('#case-title'),/Alarmı/);
  assert.match(await page.innerText('#case-signals'),/96.*WAL olayı.*17.*Değişen hücre/s);
  assert.equal(await page.locator('#case-rank meter').first().getAttribute('value'),'16');
  await page.locator('#investigate').screenshot({path:'target/case-'+(live?'live-':'')+width+'.png'});
  await page.selectOption('#case-b','2');
  assert.equal(await page.locator('#case-right path.gain').count(),2);
  assert.match(await page.innerText('#case-delta'),/teams → overview/);
  await page.selectOption('#case-a','1');
  assert.match(await page.innerText('#case-delta .loss'),/public.wal_sales → overview/);
  assert(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
  assert.match(await page.getAttribute('.download','href'),/0\.17\.0-Windows/);
  const download=page.waitForEvent('download');
  await page.click('#case-grafana');
  const file=await download;
  assert.deepEqual(JSON.parse(readFileSync(await file.path())),JSON.parse(readFileSync('web/sql-witness-grafana.json')));
  assert.deepEqual(errors,[]);
  await page.close();
  console.log(width,'OK');
 }
}finally{await browser.close();if(!live)local.close()}
