import {chromium} from 'playwright-core';
import assert from 'node:assert/strict';
import {checkPreview} from './preview-test.mjs';
import {readFileSync} from 'node:fs';
import {createHash} from 'node:crypto';
const project=JSON.parse(readFileSync('scripts/project.json','utf8'));
const root=project.url;
const oss='https://oss.korayoner.dev/#'+project.id;
const repo='https://github.com/'+project.repo;
const version=project.binaryTag.slice(1);
const release=repo+'/releases/download/'+project.binaryTag+'/';
const browser=await chromium.launch({channel:process.env.BROWSER_CHANNEL || 'chrome',headless:true});
try {
 const checksums=readFileSync('SHA256SUMS.txt','utf8').trim().replaceAll('\r','');
 const published=await fetch(release+'SHA256SUMS.txt');
 assert.equal(published.status,200);
 assert.equal((await published.text()).trim().replaceAll('\r',''),checksums);
 const sums=checksums.split('\n');
 assert.deepEqual(sums.map(line=>line.split(/\s+/)[1]).sort(),
   ['Windows-x64','site','source'].map(kind=>'SQL-Witness-'+version+'-'+kind+'.zip').sort());
 for(const width of [1360,390]){
  const page=await browser.newPage({viewport:{width,height:940}});
  const errors=[];
  page.on('pageerror',err=>errors.push(err.message));
  page.on('response',r=>{if(r.status()>=400)errors.push(r.status()+' '+r.url().split('?')[0])});
  const res=await page.goto(root,{waitUntil:'load'});
  assert.equal(res.status(),200);
  assert.equal(await page.getAttribute('link[rel="canonical"]','href'),root);
  assert.equal(await page.getAttribute('.project-links a','href'),repo);
  await page.waitForFunction(()=>document.querySelector('#sum1')?.textContent==='1,250',null,{timeout:10000});
  await page.click('#probe');
  assert.equal(await page.textContent('#gap'),'+1');
  await page.click('#reset');
  await page.click('#lang');
  await checkPreview(page,width);
  await page.click('[data-sale="60"]');
  await page.click('[data-sale="40"]');
  assert.equal(await page.textContent('#sale-new'),'40');
  assert.equal(await page.textContent('#sale-old'),'40');
  assert.equal(await page.getAttribute('.kd-directory','href'),oss);
  assert.equal(await page.getAttribute('#source','href'),release+'SQL-Witness-'+version+'-source.zip');
  assert.equal(await page.getAttribute('.download','href'),release+'SQL-Witness-'+version+'-Windows-x64.zip');
  assert(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
  await page.goto(root+'causes-postgres.html#lineage');
  assert.equal(await page.locator('.causal-record').count(),4);
  console.log('PASS live demo, downloads, Turkish UI, PostgreSQL report',width);
  const hub=await page.goto(oss);
  assert.equal(hub.status(),200);
  await page.locator('#sqlwitness .item[aria-current="true"]').waitFor({timeout:7000});
  const card=page.locator('article:visible').filter({has:page.locator('a.primary[href="'+root+'"]')});
  await card.locator('a.primary').waitFor({state:'visible',timeout:7000});
  assert.equal(await card.locator('a.primary').getAttribute('href'),root);
  assert.equal(await card.locator('a.download').getAttribute('href'),repo+'/releases/tag/'+project.binaryTag);
  assert.equal(await card.locator('a[href="'+repo+'"]').count(),1);
  await card.locator('a.primary').click();
  await page.waitForURL(root);
  assert.deepEqual(errors,[]);
  console.log('PASS OSS > GitHub, release and live homepage',width);
  await page.close();
 }
 for (const line of sums){
  const [expected,name]=line.split(/\s+/);
  const res=await fetch(release+name,{signal:AbortSignal.timeout(90000)});
  assert.equal(res.status,200);
  assert.equal(createHash('sha256').update(new Uint8Array(await res.arrayBuffer())).digest('hex'),expected);
  console.log('PASS public SHA-256',name);
 }
}finally{await browser.close()}
