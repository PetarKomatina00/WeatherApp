// Real Leaflet + planner browser checks; HTTP data is controlled, not live services.
const {chromium}=require('playwright');
const assert=require('node:assert/strict');
const http=require('node:http');
const fs=require('node:fs');
const path=require('node:path');
const built=Boolean(process.argv[2]);
const root=path.resolve(process.argv[2]||'frontend/public');
let searches=0, mode='ok', lastRequest;
const cities=JSON.parse(fs.readFileSync(path.resolve('backend/data/serbian-cities.json'),'utf8'));
const server=http.createServer((req,res)=>{
 const url=new URL(req.url,'http://localhost');
 const json=(status,body)=>{res.writeHead(status,{'Content-Type':'application/json'});res.end(JSON.stringify(body));};
 if(url.pathname==='/config.json')return json(200,{backend_url:'/backend'});
 if(url.pathname==='/backend/whoami'||url.pathname==='/backend/get/user/claim')return json(403,{});
 if(url.pathname==='/backend/camping/options')return json(200,{today:'2026-12-08',cities});
 if(url.pathname==='/backend/camping/search'){
  searches++;let body='';req.on('data',chunk=>body+=chunk);req.on('end',()=>{
   lastRequest=JSON.parse(body);
   if(mode==='error')return json(503,{error:'Kontrolisana greška pretrage'});
   json(200,{...lastRequest,city:cities.find(c=>c.id===lastRequest.city_id),campsites:mode==='empty'?[]:[{id:'fixture',name:null,latitude:44.82,longitude:20.46,distance_km:1.2,description:'Mirno mesto uz reku.',website:'https://camp.example.invalid/',city:'Test grad',region:'Test region',amenities:[{key:'has_toilet',label:'Toalet',available:true},{key:'has_shower',label:'Tuš',available:false},{key:'has_wifi',label:'Wi-Fi',available:null}],contacts:[{kind:'phone',value:'+381 11 123456'},{kind:'email',value:'reception@camp.example.invalid'}],restrictions:['Privatan pristup','<img src=x onerror=alert(1)>'],source_url:'https://www.openstreetmap.org/node/1',source_urls:['https://www.openstreetmap.org/node/1','https://www.openstreetmap.org/way/1']},{id:'no-site',name:'Kamp bez sajta',latitude:44.83,longitude:20.46,distance_km:2.2,website:null,restrictions:[]},{id:'unsafe-site',name:'Neispravan link',latitude:44.84,longitude:20.46,distance_km:3.2,website:'javascript:alert(1)',restrictions:[]}]});
  });return;
 }
 if(url.pathname==='/'){
  res.setHeader('Content-Type','text/html');
  if(built)return fs.createReadStream(path.join(root,'index.html')).pipe(res);
  return res.end('<!doctype html><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><link rel="stylesheet" href="/vendor/leaflet/leaflet.css"><link rel="stylesheet" href="/camping.css"><script src="/vendor/leaflet/leaflet.js"></script><script src="/camping-planner.js"></script><div id="planner" class="camping-planner"></div><script>mountCampingPlanner(document.getElementById("planner"),"/backend")</script>');
 }
 const file=url.pathname==='/camping.css'?path.resolve('frontend/styles/camping.css'):path.join(root,decodeURIComponent(url.pathname));
 if(!file.startsWith(root+path.sep)&&url.pathname!=='/camping.css'){res.writeHead(403);return res.end();}
 if(!fs.existsSync(file)){res.writeHead(404);return res.end();}
 res.setHeader('Content-Type',file.endsWith('.js')?'application/javascript':file.endsWith('.css')?'text/css':file.endsWith('.wasm')?'application/wasm':'application/octet-stream');fs.createReadStream(file).pipe(res);
});
(async()=>{
 await new Promise(resolve=>server.listen(0,'127.0.0.1',resolve));
 const browser=await chromium.launch({headless:true});
 try{
  const page=await browser.newPage({viewport:{width:1280,height:1000}});
  await page.clock.install({time:new Date('2026-12-08T12:00:00Z')});
  const errors=[];page.on('pageerror',e=>{errors.push(e.message);console.error('Browser error:',e.message);});
  // No automated tile traffic to community servers.
  await page.route('https://tile.openstreetmap.org/**',route=>route.abort());
  await page.goto(`http://127.0.0.1:${server.address().port}`);
  await page.waitForFunction(()=>!document.querySelector('[name=city]').disabled,{},{timeout:10000}).catch(async error=>{console.error(await page.locator('body').innerText());throw error;});
  assert.equal(searches,0);
  assert.equal(await page.locator('[name=city] option').count(),cities.length);
  if(built)assert.ok(await page.evaluate(()=>Boolean(document.querySelector('.background-image-section').compareDocumentPosition(document.querySelector('.camping-planner')) & Node.DOCUMENT_POSITION_FOLLOWING)));
  assert.equal(await page.locator('[name=arrival]').inputValue(),'2026-12-08');
  assert.equal(await page.locator('[name=arrival]').isDisabled(),true);
  assert.equal(await page.locator('[name=departure]').inputValue(),'2026-12-09');
  const diameter=()=>page.locator('path[fill-opacity="0.09"]').evaluate(node=>node.getBBox().width);
  const initialDiameter=await diameter();
  await page.locator('[name=radius]').fill('10');
  assert.ok(Math.abs((await diameter())/initialDiameter-.4)<.04,'Shrinking radius must not zoom in');
  await page.locator('[name=radius]').fill('200');
  const expandedDiameter=await diameter();
  assert.ok(expandedDiameter<initialDiameter*8*.8,'Oversize circle should zoom the map out');
  await page.locator('[name=radius]').fill('50');
  assert.ok(Math.abs((await diameter())/expandedDiameter-.25)<.04,'Smaller radius retains zoom level');
  await page.locator('[name=city]').selectOption('novi-sad');
  await page.locator('[name=departure]').fill('2026-12-12');
  assert.equal(searches,0);
  await page.getByRole('button',{name:'Pronađi kampove',exact:true}).click();
  await page.getByRole('heading',{name:'Kamp bez naziva'}).waitFor();
  const site=page.getByRole('link',{name:'Otvori sajt ↗',exact:true});
  assert.equal(await site.count(),1);
  assert.equal(await site.getAttribute('href'),'https://camp.example.invalid/');
  assert.equal(await site.getAttribute('target'),'_blank');
  assert.equal(await page.getByText('Ograničenja pristupa nisu navedena; pristup nije potvrđen.',{exact:true}).count(),0);
  assert.equal(await page.locator('.amenity-yes').textContent(),'✓ Toalet');
  assert.equal(await page.locator('.amenity-no').textContent(),'− Tuš: nema');
  assert.ok((await page.locator('.camping-card-unknown').textContent()).includes('Wi-Fi'));
  assert.equal(await page.getByText('+381 11 123456',{exact:true}).count(),1);
  assert.equal(await page.getByRole('link',{name:'+381 11 123456',exact:true}).getAttribute('href'),'tel:+38111123456');
  assert.equal(await page.getByRole('link',{name:'reception@camp.example.invalid',exact:true}).getAttribute('href'),'mailto:reception%40camp.example.invalid');
  assert.equal(await page.getByRole('link',{name:'camp.example.invalid',exact:true}).getAttribute('href'),'https://camp.example.invalid/');
  assert.equal(await page.locator('.camping-result').first().locator('.camping-card-source').count(),2);
  assert.equal(await page.locator('.camping-result').filter({hasText:'Kamp bez sajta'}).getByRole('link',{name:'Otvori sajt ↗'}).count(),0);
  assert.equal(searches,1);assert.equal(lastRequest.radius_km,50);assert.equal(lastRequest.city_id,'novi-sad');
  assert.equal(await page.locator('.camping-result img').count(),0);
  assert.ok((await page.locator('.camping-result').first().textContent()).includes('<img src=x onerror=alert(1)>'));
  await page.screenshot({path:'/tmp/weather-camping-cards-desktop.png',fullPage:true});
  await page.setViewportSize({width:390,height:844});
  assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=window.innerWidth));
  await page.screenshot({path:'/tmp/weather-camping-cards-mobile.png',fullPage:true});
  await page.setViewportSize({width:1280,height:1000});
  await page.getByRole('button',{name:'Prikaži na mapi'}).first().click();
  await page.locator('.leaflet-popup').waitFor();
  await page.locator('[name=radius]').fill('201');
  await page.getByRole('button',{name:'Pronađi kampove',exact:true}).click();
  assert.equal(searches,1);
  await page.locator('[name=radius]').fill('25');
  await page.waitForTimeout(350);
  const handle=page.locator('.camping-radius-handle');await handle.scrollIntoViewIfNeeded();
  const bounds=await handle.boundingBox();
  await page.mouse.move(bounds.x+15,bounds.y+15);await page.mouse.down();await page.mouse.move(bounds.x-35,bounds.y+15,{steps:10});await page.mouse.up();
  assert.notEqual(await page.locator('[name=radius]').inputValue(),'25');
  assert.equal(searches,1);
  mode='empty';await page.getByRole('button',{name:'Pronađi kampove',exact:true}).click();
  await page.getByText('Nema kampova u izabranom krugu.',{exact:false}).waitFor();
  mode='error';await page.getByRole('button',{name:'Pronađi kampove',exact:true}).click();
  await page.getByText('Kontrolisana greška pretrage',{exact:true}).waitFor();
  await page.setViewportSize({width:390,height:844});
  assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=window.innerWidth),JSON.stringify(await page.evaluate(()=>[...document.querySelectorAll('body *')].filter(e=>e.getBoundingClientRect().right>window.innerWidth+1).slice(0,8).map(e=>({tag:e.tagName,class:e.className,right:e.getBoundingClientRect().right})))));
  await page.screenshot({path:'/tmp/weather-camping-mobile.png',fullPage:true});
  await page.clock.setSystemTime(new Date('2026-12-09T12:00:00Z'));
  await page.evaluate(()=>window.dispatchEvent(new Event('focus')));
  assert.equal(await page.locator('[name=arrival]').inputValue(),'2026-12-09');
  assert.equal(await page.locator('[name=departure]').getAttribute('min'),'2026-12-10');
  if(built){
    await page.route('**/backend/camping/options',route=>route.fulfill({status:503,contentType:'application/json',body:'{}'}));
    await page.reload();
    await page.waitForFunction(()=>document.querySelector('[name=city]') && !document.querySelector('[name=city]').disabled);
    assert.equal(await page.locator('[name=city] option').count(),cities.length);
    const prokuplje=cities.find(city=>city.name==='Prokuplje');
    await page.locator('[name=city]').selectOption(prokuplje.id);
    assert.equal(await page.locator('[name=city]').inputValue(),prokuplje.id);
    assert.equal(await page.getByText('Gradovi i opštinska sedišta:',{exact:false}).count(),0);
  }
  await page.evaluate(()=>unmountCampingPlanner(document.querySelector('.camping-planner')));
  assert.equal(await page.locator('.leaflet-container').count(),0);
  assert.deepEqual(errors,[]);
  console.log('PASS: locked dates, synchronized radius drag/input, explicit requests only, markers, text safety, invalid radius, empty/error states, mobile width and cleanup');
 }finally{await browser.close();await new Promise(resolve=>server.close(resolve));}
})().catch(error=>{console.error(error);process.exitCode=1;server.close();});
