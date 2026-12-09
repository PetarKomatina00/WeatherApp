// Real Leaflet + planner browser checks; HTTP data is controlled, not live services.
const {chromium}=require('playwright');
const assert=require('node:assert/strict');
const http=require('node:http');
const fs=require('node:fs');
const path=require('node:path');
const built=Boolean(process.argv[2]);
const root=path.resolve(process.argv[2]||'frontend/public');
let searches=0, mode='ok', lastRequest, forecastMode='ok', forecastCalls=0, lastForecast;
const cities=JSON.parse(fs.readFileSync(path.resolve('backend/data/serbian-cities.json'),'utf8'));
// Controlled API responses exercise UI composition independently of ranking tests.
const websiteEnrichment=()=>({
 fetched_at:'2026-12-08T11:00:00Z',sources:['https://camp.example.invalid/services','javascript:alert(1)'],
 facts:[
  {key:'tent_rental',label:'Iznajmljivanje šatora',value:'Šatori za iznajmljivanje',confirmed:true,source_url:'https://camp.example.invalid/services',evidence:'Šatori za iznajmljivanje <img src=x onerror=alert(1)>',fetched_at:'2026-12-08T11:00:00Z'},
  {key:'season',label:'Sezona rada',value:'April–oktobar',confirmed:null,source_url:'https://camp.example.invalid/services',evidence:'Otvoreno od aprila do oktobra.',fetched_at:'2026-12-08T11:00:00Z'},
 ],
 prices:[{description:'Odrasla osoba <script>alert(1)</script>',amount:12.5,currency:'EUR',charging_unit:'po osobi / noć',source_url:'https://camp.example.invalid/prices',evidence:'Adult 12.50 EUR per night.',fetched_at:'2026-12-08T11:00:00Z'}]
});
const conditions=(approximate=false)=>[
 {key:'has_toilet',label:'Toalet',requirement:'required',status:approximate?'unknown':'confirmed'},
 {key:'has_wifi',label:'Wi-Fi',requirement:'required',status:approximate?'unmet':'confirmed'},
 {key:'has_shower',label:'Tuš',requirement:'required',status:approximate?'unknown':'confirmed'},
 {key:'tent_rental',label:'Iznajmljivanje šatora',requirement:'required',status:approximate?'unknown':'confirmed'},
];
const phase3Campsites=combined=>[
 {id:'recommended',name:'Preporučeni kamp',latitude:44.82,longitude:20.46,distance_km:1.5,website:'https://camp.example.invalid/',amenities:[{key:'has_toilet',label:'Toalet',available:true}],contacts:[],restrictions:[],source_urls:[],enrichment:combined?websiteEnrichment():null,recommendation:{status:'confirmed',is_recommended:true,score:4,max_score:4,conditions:conditions()}},
 {id:'enriched',name:'Kamp sa podacima sajta',latitude:44.83,longitude:20.46,distance_km:2.5,website:'https://camp.example.invalid/',amenities:[],contacts:[],restrictions:[],source_urls:[],enrichment:websiteEnrichment(),recommendation:{status:'confirmed',is_recommended:false,score:4,max_score:4,conditions:conditions()}},
 {id:'approximate',name:'Približni kamp',latitude:44.84,longitude:20.46,distance_km:.5,website:null,amenities:[],contacts:[],restrictions:[],source_urls:[],enrichment:null,recommendation:{status:'approximate',is_recommended:false,score:0,max_score:4,conditions:conditions(true)}}
];
const server=http.createServer((req,res)=>{
 const url=new URL(req.url,'http://localhost');
 const json=(status,body)=>{res.writeHead(status,{'Content-Type':'application/json'});res.end(JSON.stringify(body));};
 if(url.pathname==='/config.json')return json(200,{backend_url:'/backend'});
 if(url.pathname==='/backend/whoami'||url.pathname==='/backend/get/user/claim')return json(403,{});
 if(url.pathname==='/backend/camping/options')return json(200,{today:'2026-12-08',cities});
 if(url.pathname==='/backend/camping/forecast'){
  forecastCalls++;let body='';req.on('data',chunk=>body+=chunk);req.on('end',()=>{
   lastForecast=JSON.parse(body);
   assert.equal(req.headers['x-weather-request'],'1');
   if(forecastMode==='unauthorized')return json(401,{error:'Prijavite se.'});
   if(forecastMode==='error'){res.writeHead(502,{'Content-Type':'text/html'});return res.end('<html>provider secret</html>');}
   json(200,{campsite_id:lastForecast.campsite_id,fetched_at:'2026-12-08T12:00:00Z',source:'OpenWeather',days:Array.from({length:10},(_,i)=>({date:`2026-12-${String(8+i).padStart(2,'0')}`,status:i<5?(i===0?'partial':'available'):'unavailable',slots:i<5?[{timestamp:`2026-12-${String(8+i).padStart(2,'0')}T15:00:00Z`,temperature_c:12,weather_ids:[211],description:'Grmljavina sa kišom',rain_mm_3h:3,snow_mm_3h:0,precipitation_probability:.8,wind_m_s:4,thunderstorm:true}]:[]}))});
  });return;
 }
 if(url.pathname==='/backend/camping/search'){
  searches++;let body='';req.on('data',chunk=>body+=chunk);req.on('end',()=>{
   lastRequest=JSON.parse(body);
   if(mode==='unauthorized')return json(401,{error:'Prijavite se da biste pronašli kampove.'});
   if(mode==='error')return json(503,{error:'SQLSTATE secret internal error'});
   if(mode==='html-error'){res.writeHead(502,{'Content-Type':'text/html'});return res.end('<html>Internal Server Error</html>');}
   if(mode==='html-invalid'){res.writeHead(400,{'Content-Type':'text/html'});return res.end('<html>Invalid legacy request</html>');}
   if(mode==='invalid-json'){res.writeHead(200,{'Content-Type':'application/json'});return res.end('not json');}
   if(mode==='empty-response'){res.writeHead(200);return res.end();}
   if(mode==='invalid-shape')return json(200,{});
   if(mode==='network-error')return res.destroy();
   if(mode==='social')return json(200,{...lastRequest,city:cities.find(c=>c.id===lastRequest.city_id),campsites:[
    {id:'ig-only',name:'Instagram kamp',latitude:44.8,longitude:20.4,distance_km:1,website:null,social_links:[{platform:'instagram',url:'https://www.instagram.com/camp/'}]},
    {id:'fb-only',name:'Facebook kamp',latitude:44.8,longitude:20.4,distance_km:2,website:'https://www.facebook.com/camp'},
    {id:'all-links',name:'Svi linkovi',latitude:44.8,longitude:20.4,distance_km:3,website:'https://camp.example.invalid/',social_links:[{platform:'facebook',url:'https://www.facebook.com/camp/'},{platform:'instagram',url:'https://www.instagram.com/camp/'}]}
   ]});
   if(mode.startsWith('phase3'))return json(200,{...lastRequest,city:cities.find(c=>c.id===lastRequest.city_id),campsites:phase3Campsites(mode==='phase3-combined')});
   json(200,{...lastRequest,city:cities.find(c=>c.id===lastRequest.city_id),campsites:mode==='empty'?[]:[{id:'fixture',name:null,latitude:44.82,longitude:20.46,distance_km:1.2,description:'Mirno mesto uz reku.',website:'https://camp.example.invalid/',city:'Test grad',region:'Test region',amenities:[{key:'has_toilet',label:'Toalet',available:true},{key:'has_shower',label:'Tuš',available:false},{key:'has_wifi',label:'Wi-Fi',available:null}],contacts:[{kind:'phone',value:'+381 11 123456'},{kind:'email',value:'reception@camp.example.invalid'}],restrictions:['Privatan pristup','<img src=x onerror=alert(1)>'],source_url:'https://www.openstreetmap.org/node/1',source_urls:['https://www.openstreetmap.org/node/1','https://www.openstreetmap.org/way/1']},{id:'no-site',name:'Kamp bez sajta',latitude:44.83,longitude:20.46,distance_km:2.2,website:null,restrictions:[]},{id:'unsafe-site',name:'Neispravan link',latitude:44.84,longitude:20.46,distance_km:3.2,website:'javascript:alert(1)',restrictions:[]}]});
  });return;
 }
 if(url.pathname==='/'){
  res.setHeader('Content-Type','text/html');
  if(built)return fs.createReadStream(path.join(root,'index.html')).pipe(res);
  return res.end('<!doctype html><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><link rel="stylesheet" href="/vendor/leaflet/leaflet.css"><link rel="stylesheet" href="/camping.css"><script src="/vendor/leaflet/leaflet.js"></script><script src="/camping-weather.js"></script><script src="/camping-planner.js"></script><div id="planner" class="camping-planner"></div><script>mountCampingPlanner(document.getElementById("planner"),"/backend")</script>');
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
  assert.equal(await page.locator('[name=radius]').getAttribute('step'),'5');
  assert.equal(await page.locator('[name=radius]').getAttribute('min'),'5');
  await page.locator('[name=radius]').press('ArrowUp');
  assert.equal(await page.locator('[name=radius]').inputValue(),'30');
  await page.locator('[name=radius]').press('ArrowDown');
  assert.equal(await page.locator('[name=radius]').inputValue(),'25');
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
  await page.locator('[name=departure]').fill('2026-12-18');
  assert.equal(searches,0);
  await page.evaluate(()=>{window.searchLoginEvents=0;window.addEventListener('camping-login-required',()=>window.searchLoginEvents++);});
  mode='unauthorized';
  await page.getByRole('button',{name:'Pronađi kampove',exact:true}).click();
  await page.getByText('Prijavite se da biste pronašli kampove.',{exact:true}).waitFor();
  assert.equal(await page.evaluate(()=>window.searchLoginEvents),1);
  assert.equal(await page.locator('.camping-result').count(),0);
  assert.equal(await page.getByRole('button',{name:'Pronađi kampove',exact:true}).isEnabled(),true);
  if(built){
   await page.getByRole('heading',{name:'Log in with Auth0 to use the App'}).waitFor();
   await page.locator('.modal-window .close-button').click();
  }
  mode='ok';searches=0;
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
  await page.waitForFunction(()=>document.querySelector('.camping-weather-progress')?.dataset.completed==='3');
  assert.equal(await page.getByRole('button',{name:'Prognoza za boravak',exact:true}).count(),0);
  const beforeDisplay=forecastCalls;
  await page.getByRole('button',{name:'Vremenska prognoza',exact:true}).click();
  await page.getByRole('dialog').waitFor();
  await page.locator('.camping-weather-day[data-date="2026-12-17"]').click();
  await page.locator('.camping-weather-panel').getByText(/Prognoza još nije dostupna/).first().waitFor();
  assert.equal(forecastCalls,beforeDisplay,'Opening weather and choosing a day must not fetch');
  await page.keyboard.press('Escape');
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
  await page.getByText('Pretraga kampova trenutno nije dostupna. Pokušajte ponovo za nekoliko trenutaka.',{exact:true}).waitFor();
  for(const failureMode of ['html-error','html-invalid','invalid-json','empty-response','invalid-shape','network-error']){
   mode=failureMode;
   await page.getByRole('button',{name:'Pronađi kampove',exact:true}).click();
   const message=failureMode==='html-invalid'?'Izabrani podaci nisu prihvaćeni. Osvežite stranicu i pokušajte ponovo.':failureMode==='network-error'?'Nije moguće povezati se sa serverom. Proverite vezu i pokušajte ponovo.':'Pretraga kampova trenutno nije dostupna. Pokušajte ponovo za nekoliko trenutaka.';
   await page.getByText(message,{exact:true}).waitFor();
   assert.equal(await page.locator('.camping-result').count(),0);
   assert.equal(await page.getByRole('button',{name:'Pronađi kampove',exact:true}).isEnabled(),true);
   assert.ok(!/JSON|SQLSTATE|Internal Server Error|legacy request/.test(await page.locator('.camping-status').innerText()));
  }
  await page.setViewportSize({width:390,height:844});
  assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=window.innerWidth),JSON.stringify(await page.evaluate(()=>[...document.querySelectorAll('body *')].filter(e=>e.getBoundingClientRect().right>window.innerWidth+1).slice(0,8).map(e=>({tag:e.tagName,class:e.className,right:e.getBoundingClientRect().right})))));
  await page.screenshot({path:'/tmp/weather-camping-mobile.png',fullPage:true});
  // Phase 3: controls do not search implicitly; API decides ranking, UI separates
  // confirmed/approximate groups and composes recommendation with website facts.
  await page.setViewportSize({width:1280,height:1000});
  const beforePreferences=searches;
  assert.equal(await page.locator('[name^=preference_]').count(),8);
  for(const key of ['has_toilet','has_shower','has_parking','has_electricity','has_wifi','has_refrigerator','has_drinking_water','is_pet_friendly']){
   assert.equal(await page.locator(`[name=preference_${key}]`).isChecked(),false);
  }
  assert.equal(await page.locator('[name=tent_mode]').isChecked(),false);
  await page.locator('[name=preference_has_toilet]').check();
  await page.locator('[name=preference_has_wifi]').check();
  await page.locator('[name=preference_has_shower]').check();
  await page.locator('[name=tent_mode]').check();
  assert.equal(searches,beforePreferences);
  mode='phase3';
  await page.getByRole('button',{name:'Pronađi kampove',exact:true}).click();
  const recommended=page.locator('.camping-result').filter({has:page.getByRole('heading',{name:'Preporučeni kamp',exact:true})});
  const enriched=page.locator('.camping-result').filter({has:page.getByRole('heading',{name:'Kamp sa podacima sajta',exact:true})});
  const approximate=page.locator('.camping-result').filter({has:page.getByRole('heading',{name:'Približni kamp',exact:true})});
  await recommended.waitFor();
  assert.deepEqual(lastRequest.preferences,{has_toilet:true,has_shower:true,has_wifi:true});
  assert.equal(lastRequest.tent_mode,'rent');
  assert.equal(await page.locator('.camping-exact .camping-result').count(),2);
  assert.equal(await page.locator('.camping-status').textContent(),'Potvrđena poklapanja: 2 · Približni predlozi: 1.');
  assert.equal(await page.locator('.camping-exact h3').textContent(),'Potvrđena poklapanja: 2');
  assert.equal(await page.locator('.camping-approximate h3').textContent(),'Približni predlozi: 1');
  assert.equal(await page.locator('.camping-approximate .camping-result').count(),1);
  assert.equal(await recommended.evaluate(card=>card.classList.contains('is-recommended')),true);
  assert.equal(await recommended.evaluate(card=>card.classList.contains('has-enrichment')),false);
  assert.equal(await recommended.locator('.camping-recommendation-badge').textContent(),'Preporučen kamp');
  assert.equal(await enriched.evaluate(card=>card.classList.contains('is-recommended')),false);
  assert.equal(await enriched.evaluate(card=>card.classList.contains('has-enrichment')),true);
  assert.equal(await enriched.locator('.camping-enrichment-badge').textContent(),'Podaci sa zvaničnog sajta');
  assert.equal(await approximate.locator('.camping-condition-unknown').count(),3);
  assert.equal(await approximate.locator('.camping-condition-unmet').count(),1);
  assert.equal(await recommended.locator('.camping-condition-confirmed').count(),4);
  assert.equal(await recommended.locator('.camping-condition-unknown').count(),0);
  assert.ok((await approximate.textContent()).includes('Nepoznato'));
  assert.ok((await approximate.textContent()).includes('Nije ispunjeno'));
  assert.equal(await page.locator('.camping-result .camping-website-details').count(),0);
  const enrichedOpen=enriched.getByRole('button',{name:'Detalji i cene sa sajta',exact:true});
  const cardHeight=await enriched.evaluate(card=>card.getBoundingClientRect().height);
  await enrichedOpen.click();
  const dialog=page.getByRole('dialog');
  const details=dialog.locator('.camping-website-details');
  assert.equal(await dialog.isVisible(),true);
  assert.equal(await dialog.getByRole('heading',{name:'Kamp sa podacima sajta',exact:true}).isVisible(),true);
  assert.equal(await page.evaluate(()=>document.body.style.overflow),'hidden');
  assert.equal(await enriched.evaluate(card=>card.getBoundingClientRect().height),cardHeight);
  for(let index=0;index<6;index++){
   await page.keyboard.press('Tab');
   assert.equal(await page.evaluate(()=>Boolean(document.activeElement.closest('dialog'))),true);
  }
  assert.equal(await details.getByText('April–oktobar',{exact:false}).isVisible(),true);
  assert.ok((await details.textContent()).includes('EUR'));
  assert.ok((await details.textContent()).includes('2026'));
  assert.ok((await details.textContent()).includes('<script>alert(1)</script>'));
  assert.equal(await page.locator('.camping-result img,.camping-result script').count(),0);
  assert.equal(await page.locator('.camping-result a[href^="javascript:"]').count(),0);
  assert.equal(await details.getByRole('link').count()>0,true);
  for(const href of await details.locator('a').evaluateAll(links=>links.map(link=>link.href))){
   assert.ok(/^https?:\/\//.test(href),`Unsafe evidence link: ${href}`);
  }
  await page.screenshot({path:'/tmp/weather-phase3-separate-desktop.png',fullPage:true});
  await dialog.getByRole('button',{name:'Zatvori detalje',exact:true}).click();
  assert.equal(await dialog.isVisible(),false);
  assert.notEqual(await page.evaluate(()=>document.body.style.overflow),'hidden');
  assert.equal(await enrichedOpen.evaluate(node=>node===document.activeElement),true);
  mode='phase3-combined';
  await page.getByRole('button',{name:'Pronađi kampove',exact:true}).click();
  await page.locator('.camping-result.is-recommended.has-enrichment').waitFor();
  assert.equal(await recommended.locator('.camping-recommendation-badge').isVisible(),true);
  assert.equal(await recommended.locator('.camping-enrichment-badge').isVisible(),true);
  assert.equal(await page.locator('.camping-recommendation-badge').count(),1);
  assert.equal(await page.locator('.camping-enrichment-badge').count(),2);
  await recommended.getByRole('button',{name:'Detalji i cene sa sajta',exact:true}).click();
  assert.equal(await dialog.getByRole('heading',{name:'Preporučeni kamp',exact:true}).isVisible(),true);
  assert.equal(await dialog.getByRole('heading',{name:'Kamp sa podacima sajta',exact:true}).count(),0);
  await page.screenshot({path:'/tmp/weather-phase3-combined-desktop.png',fullPage:true});
  for(const width of [390,320]){
   await page.setViewportSize({width,height:844});
   assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=window.innerWidth),`Phase 3 overflow at ${width}px`);
   const bounds=await dialog.boundingBox();
   assert.ok(bounds.x>=0 && bounds.x+bounds.width<=width+1 && bounds.y>=0 && bounds.height<=844);
   assert.equal(await dialog.getByRole('button',{name:'Zatvori detalje',exact:true}).isVisible(),true);
   assert.equal(await recommended.locator('.camping-recommendation-badge').isVisible(),true);
   assert.equal(await recommended.locator('.camping-enrichment-badge').isVisible(),true);
   await page.screenshot({path:`/tmp/weather-phase3-combined-mobile-${width}.png`,fullPage:true});
  }
  await page.keyboard.press('Escape');
  assert.equal(await dialog.isVisible(),false);
  assert.notEqual(await page.evaluate(()=>document.body.style.overflow),'hidden');
  assert.equal(await recommended.getByRole('button',{name:'Detalji i cene sa sajta',exact:true}).evaluate(node=>node===document.activeElement),true);
  const allPreferences={};
  for(const key of ['has_toilet','has_shower','has_parking','has_electricity','has_wifi','has_refrigerator','has_drinking_water','is_pet_friendly']){
   await page.locator(`[name=preference_${key}]`).check();
   allPreferences[key]=true;
  }
  await page.locator('[name=tent_mode]').uncheck();
  await page.getByRole('button',{name:'Pronađi kampove',exact:true}).click();
  await page.locator('.camping-result.is-recommended.has-enrichment').waitFor();
  assert.deepEqual(lastRequest.preferences,allPreferences);
  assert.equal(lastRequest.tent_mode,'own');
  const beforeReset=searches;
  await page.locator('[name=preference_has_wifi]').uncheck();
  assert.equal(await page.locator('.camping-result').count(),0);
  assert.equal(searches,beforeReset);
  mode='social';
  await page.getByRole('button',{name:'Pronađi kampove',exact:true}).click();
  const igCard=page.locator('.camping-result').filter({has:page.getByRole('heading',{name:'Instagram kamp',exact:true})});
  const fbCard=page.locator('.camping-result').filter({has:page.getByRole('heading',{name:'Facebook kamp',exact:true})});
  const allCard=page.locator('.camping-result').filter({has:page.getByRole('heading',{name:'Svi linkovi',exact:true})});
  await igCard.waitFor();
  assert.equal(await igCard.getByRole('link',{name:'Otvori IG sajt ↗',exact:true}).getAttribute('href'),'https://www.instagram.com/camp/');
  assert.equal(await fbCard.getByRole('link',{name:'Otvori FB sajt ↗',exact:true}).getAttribute('href'),'https://www.facebook.com/camp');
  assert.ok((await igCard.textContent()).includes('Zvanični sajt nije naveden'));
  assert.equal(await allCard.getByRole('link',{name:'Otvori sajt ↗',exact:true}).getAttribute('href'),'https://camp.example.invalid/');
  assert.equal(await allCard.getByRole('link',{name:'Otvori IG sajt ↗',exact:true}).count(),0);
  await allCard.getByRole('button',{name:'Više detalja',exact:true}).click();
  assert.equal(await page.getByRole('dialog').getByRole('link',{name:'Instagram',exact:true}).getAttribute('href'),'https://www.instagram.com/camp/');
  assert.equal(await page.getByRole('dialog').getByRole('link',{name:'Facebook',exact:true}).getAttribute('href'),'https://www.facebook.com/camp/');
  await page.keyboard.press('Escape');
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
  console.log('PASS: dates, radius, explicit requests, markers, safe contacts, filter submission, confirmed/approximate groups, condition statuses, recommended/enriched/combined cards, safe website evidence, 320px/390px mobile, empty/error states and cleanup');
 }finally{await browser.close();await new Promise(resolve=>server.close(resolve));}
})().catch(error=>{console.error(error);process.exitCode=1;server.close();});
