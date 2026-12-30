const system=matchMedia('(prefers-color-scheme: dark)');
let choice,locale='en';
try{choice=localStorage.getItem('theme');locale=localStorage.getItem('language')==='tr'?'tr':'en'}catch{}
function paint(){document.documentElement.dataset.theme=choice||(system.matches?'dark':'light')}
paint();system.onchange=paint;
