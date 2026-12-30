import {chromium} from 'playwright-core';
import {pathToFileURL} from 'node:url';
import {mkdirSync} from 'node:fs';
import assert from 'node:assert/strict';
const browser=await chromium.launch({channel:process.env.BROWSER_CHANNEL||'chrome',headless:true});
const dir=process.argv[2]||'target/graph15';
mkdirSync('target',{recursive:true});
try {
 for(const width of [320,390,768,1360]){
  const page=await browser.newPage({viewport:{width,height:940},colorScheme:width===390?'light':'dark'});
  page.setDefaultTimeout(5000);
  const errors=[];
  page.on('pageerror',e=>errors.push(e.message));
  page.on('console',e=>{if(e.type()==='error')errors.push(e.text().slice(0,140))});
  await page.route(/^https?:/,r=>{errors.push(r.request().url());return r.abort()});
  const open=async name=>{
   await page.goto(pathToFileURL(dir+'/'+name+'.html').href+'#lin-map');
   await page.waitForSelector('#map-rows button');
   await page.evaluate(()=>document.fonts.ready);
   assert(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
  };
  await open('window');
  assert.equal(await page.locator('#map-links path').count(),5);
  await page.locator('#lin-map').screenshot({path:'target/map-'+width+'.png'});
  await page.click('[data-view=both]');
  assert.equal(await page.locator('#map-rows button').count(),1);
  assert.match(await page.textContent('#map-rows'),/102/);
  await page.click('[data-view=one]');
  assert.equal(await page.locator('#map-rows button').count(),3);
  await page.locator('#map-rows button').filter({hasText:'104'}).press('Enter');
  assert.match(await page.textContent('#map-after'),/1000 → 1250/);
  assert.match(await page.textContent('#map-before'),/Etki gözlenmedi/);
  assert.equal(await page.locator('.lin-branch li').count(),1);
  await page.click('#map-clear');
  assert.equal(await page.locator('#map-rows button').count(),4);
  await open('joint');
  await page.click('[data-view=solution]');
  assert.equal(await page.locator('#map-rows button').count(),2);
  assert.match(await page.textContent('#map-before'),/140 → 55/);
  await page.selectOption('#causal-solution','1');
  assert.match(await page.textContent('#map-before'),/140 → 75/);
  await page.selectOption('#lin-cell','1');
  assert.equal(await page.locator('#map-links path').count(),1);
  await page.click('[data-view=solution]');
  assert.match(await page.textContent('#map-before'),/1 → 0/);
  await open('group');
  assert.equal(await page.locator('#map-links .grouped').count(),4);
  assert.doesNotMatch(await page.textContent('#lin-map'),/\[1[1-4]\]/);
  await page.click('[data-view=both]');
  assert.equal(await page.locator('#map-rows button').count(),1);
  await page.click('#map-rows button');
  assert.match(await page.textContent('#map-after'),/Grup etkisi/);
  assert.match(await page.textContent('#map-before'),/Değer gizli/);
  assert.deepEqual(errors,[]);
  await page.close();
  console.log('PASS graph',width);
 }
} finally {await browser.close()}
