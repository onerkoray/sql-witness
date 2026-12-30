import {chromium} from 'playwright-core';
import {pathToFileURL} from 'node:url';
import {mkdirSync} from 'node:fs';
import assert from 'node:assert/strict';
mkdirSync('target',{recursive:true});
const browser=await chromium.launch({channel:process.env.BROWSER_CHANNEL || 'chrome',headless:true});
try{
 for(const width of [390,1360]){
 const p=await browser.newPage({viewport:{width,height:900}});
 const errors=[];
 p.on('pageerror',e=>errors.push(e.message));
 await p.goto(pathToFileURL('SQL-Witness-Joint.html').href+'#lineage');
 assert.match(await p.textContent('#causal-title'),/2 hücre/);
 assert.equal(await p.locator('#causal-replay strong').count(),4);
 assert.equal(await p.locator('#causal-solution option').count(),2);
 assert.deepEqual(await p.locator('#causal-replay strong').allTextContents(),['140 → 55','110 → 55','1 → 0','0 → 0']);
 await p.selectOption('#causal-solution',{index:1});
 await p.selectOption('#lin-cell',{index:1});
 assert.equal(await p.locator('#causal-solution').inputValue(),'1');
 assert.deepEqual(await p.locator('#causal-replay strong').allTextContents(),['140 → 75','110 → 75','1 → 0','0 → 0']);
 assert.match(await p.textContent('#causal-note'),/flagged sütununa/);
 assert.equal(await p.evaluate(()=>document.documentElement.scrollWidth<=innerWidth),true);
 assert.deepEqual(errors,[]);
 await p.locator('#causes').screenshot({path:'target/joint-'+width+'.png'});
 await p.goto(pathToFileURL('SQL-Witness-Screen.html').href+'#lineage');
 assert.match(await p.textContent('#causal-pool'),/8\.192 aday → 10 kayıt/);
 assert.match(await p.textContent('#causal-sampling'),/%95 Hoeffding/);
 assert.equal(await p.locator('.uncertainty .track').count(),10);
 await p.selectOption('#lin-source',{index:1});
 assert.equal(await p.locator('.uncertainty').count(),1);
 await p.locator('.causal-record summary').click();
 assert.match(await p.textContent('.causal-record details'),/Yeni sorgu/);
 assert.equal(await p.evaluate(()=>document.documentElement.scrollWidth<=innerWidth),true);
 assert.deepEqual(errors,[]);
 await p.locator('#causes').screenshot({path:'target/screen-'+width+'.png'});
 console.log('PASS',width);
 await p.close();
 }
}finally{await browser.close()}
