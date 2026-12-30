import './impact-data.mjs';
// Vercel serves the committed site without native build dependencies.
// Keep the ZIP bundle's local download links intact for offline users.
import {cpSync, readFileSync, writeFileSync} from 'node:fs';
import {join} from 'node:path';
import assert from 'node:assert/strict';

const config=file=>JSON.parse(readFileSync(file,'utf8'));
const {version}=config('package.json');
const {repo,url,binaryTag}=config('scripts/project.json');
assert.equal(binaryTag,'v'+version);
assert.equal(config('web/causal-validation.json').engine,'sql-witness '+version);
assert.equal(config('web/parallel-validation.json').sqlite.engine,'sql-witness '+version);
for(const file of ['graph','graph-joint','parallel']){
 assert(readFileSync('web/'+file+'.html','utf8').includes('SQL Witness '+version+' ·'));
}
const dest='target/production';
cpSync('web',dest,{recursive:true,filter:path=>path!==join('web','downloads')});
const index=join(dest,'index.html');
const release='https://github.com/'+repo+'/releases/download/'+binaryTag+'/';
let html=readFileSync(index,'utf8');
assert(html.includes('rel="canonical" href="'+url+'"'));
for (const kind of ['Windows-x64','source']){
 const name='SQL-Witness-'+version+'-'+kind+'.zip';
 assert(html.includes('href="downloads/'+name+'"'));
 html=html.replaceAll('href="downloads/'+name+'"','href="'+release+name+'"');
}
assert(!html.includes('href="downloads/'));
const preload='<link rel="preload" href="fonts/inter-latin-wght-normal.woff2" as="font" type="font/woff2" crossorigin>';
writeFileSync(index,html.replace('</head>',preload+'\n</head>'));
