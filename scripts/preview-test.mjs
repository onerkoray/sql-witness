import assert from 'node:assert/strict';
import {checkGraph} from './graph-home-test.mjs';

// Run in the Turkish UI against both the offline bundle and the published site.
export async function checkPreview(page,width,offline=false){
 const home=page.url().split('#')[0];
 await checkGraph(page,width,offline);
 const fits=async()=>assert(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth),'overflow at '+width);
 await page.click('.preview-link');
 assert.equal(await page.textContent('#pool-size'),'8.192');
 assert.equal(await page.textContent('#screen-new'),'8.222');
 assert.equal(await page.locator('.estimate').count(),3);
 assert.equal(await page.textContent('.estimate strong'),'9,99');
 assert.match(await page.textContent('#screen-work'),/175 \/ 1\.023/);
 await fits();
 if(offline)await page.locator('#causal-lab').screenshot({path:'target/preview-'+width+'.png'});
 await page.click('[data-keep="16"]');
 assert.equal(await page.textContent('#kept-size'),'16');
 assert.equal(await page.textContent('.estimate strong'),'10,31');
 assert.match(await page.textContent('#screen-work'),/696 \/ 65\.535/);
 for(const id of [1777,5321,8189]){
  await page.click('[data-id="'+id+'"]');
  assert.equal(await page.textContent('#screen-gap'),id===8189?'Fark 0':'Fark +30');
 }
 assert.equal(await page.textContent('#screen-old'),'8.189');
 assert.equal(await page.textContent('#screen-new'),'8.189');
 await page.click('#screen-reset');
 assert.equal(await page.textContent('#screen-gap'),'Fark +30');
 await page.click('#joint-toggle');
 for(const amount of [60,40])await page.click('[data-sale="'+amount+'"]');
 assert.match(await page.textContent('#sale-status'),/Sayılar farklı/);
 for(const amount of [40,25])await page.click('[data-sale="'+amount+'"]');
 assert.match(await page.textContent('#sale-status'),/İki hücre de eşit/);
 await fits();
 for(const name of ['joint','joint-postgres','screen','screen-postgres','screen-wide','screen-wide-postgres']){
  if(name==='joint-postgres')await page.check('#joint-toggle');
  if(name.includes('wide'))await page.click('[data-keep="16"]');
  await page.click('a[href="'+name+'.html#lineage"]');
  await page.waitForSelector('#causal-title');
  if(name.startsWith('joint'))assert.equal(await page.locator('#causal-solution option').count(),2);
  else {
   assert.equal(await page.locator('.uncertainty .track').count(),name.includes('wide')?16:10);
   assert.match(await page.textContent('#causal-sampling'),/%95 Hoeffding/);
  }
  const theme=()=>page.getAttribute('html','data-theme');
  const old=await theme();
  await page.click('#report-theme');
  assert.notEqual(await theme(),old);
  await page.click('#report-theme');
  assert.equal(await theme(),old);
  assert.equal(await page.getAttribute('.kd-directory','href'),'https://oss.korayoner.dev/#sqlwitness');
  await page.evaluate(()=>document.fonts.ready);
  await fits();
  if(offline&&name==='screen'){
   await page.evaluate(()=>window.scrollTo(0,0));
   await page.screenshot({path:'target/report-'+width+'.png'});
   const closed=()=>page.locator('main details:not([open]):not([hidden])').count();
   const n=await closed();
   await page.evaluate(()=>window.dispatchEvent(new Event('beforeprint')));
   assert.equal(await closed(),0);
   await page.evaluate(()=>window.dispatchEvent(new Event('afterprint')));
   assert.equal(await closed(),n);
  }
  await page.goto(home);
  await page.waitForSelector('#pool-size:not(:empty)');
 }
}
