// Controlled HTTP fixtures exercise automatic weather and UI behavior, not live Auth0/provider.
const {chromium}=require('playwright');
const assert=require('node:assert/strict');
const http=require('node:http');
const fs=require('node:fs');
const path=require('node:path');
const built=Boolean(process.argv[2]),root=path.resolve(process.argv[2]||'frontend/public');
let mode='normal',active=0,maxActive=0,searches=0;
const calls=[];
const camps=Array.from({length:7},(_,i)=>({id:`camp-${i}`,name:`Test kamp ${i}`,latitude:44.8+i*.01,longitude:20.4,distance_km:i+1,amenities:[],contacts:[],restrictions:[],source_urls:[]}));
const cities=[{id:'beograd',name:'Beograd',latitude:44.8125,longitude:20.4612}];
function forecast(request){
 const index=Number(request.campsite_id.slice(5));
 const weather=index===0?{weather_ids:[211,501],description:'Grmljavina sa kišom',rain_mm_3h:3,snow_mm_3h:0,thunderstorm:true}:index===1?{weather_ids:[601],description:'Sneg',rain_mm_3h:0,snow_mm_3h:4,thunderstorm:false}:{weather_ids:[800],description:'Vedro <img src=x onerror=alert(1)>',rain_mm_3h:0,snow_mm_3h:0,thunderstorm:false};
 return {campsite_id:request.campsite_id,fetched_at:'2026-12-09T12:00:00Z',source:'OpenWeather',freshness:'fresh',age_seconds:0,refresh_error:null,days:Array.from({length:10},(_,i)=>{
  const date=`2026-12-${String(9+i).padStart(2,'0')}`,timestamp=`${date}T15:00:00Z`;
  const warnings=index===0?[
   {code:'thunderstorm',timestamp,value:null,threshold:null,unit:null},
   {code:'strong_wind',timestamp,value:10,threshold:10,unit:'m/s'},
   {code:'strong_gust',timestamp,value:15,threshold:15,unit:'m/s'},
   {code:'heavy_rain',timestamp,value:10,threshold:10,unit:'mm/3h'},
   {code:'low_temperature',timestamp,value:5,threshold:5,unit:'°C'},
   {code:'high_temperature',timestamp,value:32,threshold:32,unit:'°C'},
   {code:'private_provider_code',timestamp,value:99},
  ]:index===1?[{code:'snow',timestamp,value:4,threshold:null,unit:'mm/3h'}]:[];
  return {date,status:i<5?(i===0?'partial':'available'):'unavailable',warnings,slots:i<5?[{timestamp,temperature_c:5+index,precipitation_probability:.8,wind_m_s:index===2?99:4,...weather}]:[]};
 })};
}
const server=http.createServer((req,res)=>{
 const url=new URL(req.url,'http://localhost');
 const json=(status,value,headers={})=>{res.writeHead(status,{'Content-Type':'application/json',...headers});res.end(JSON.stringify(value));};
 if(url.pathname==='/config.json')return json(200,{backend_url:'/backend'});
 if(url.pathname==='/backend/whoami')return json(200,{name:'Regular user',sub:'test',email:'test@example.invalid',given_name:'Test',family_name:'User',email_verified:true});
 if(url.pathname==='/backend/get/user/claim')return json(200,{is_admin:false});
 if(url.pathname==='/backend/camping/options')return json(200,{today:'2026-12-09',cities});
 if(url.pathname==='/backend/camping/search'){
  let body='';req.on('data',chunk=>body+=chunk);req.on('end',()=>{
   searches++;const query=JSON.parse(body);
   if(mode==='guest')return json(401,{});
   const results=mode==='empty'?[]:['limited','unauthorized','stale','expiring','retry_failure','not_configured'].includes(mode)?camps.slice(0,1):camps;
   json(200,{...query,city:cities[0],campsites:results});
  });return;
 }
 if(url.pathname==='/backend/camping/forecast'){
  let body='';req.on('data',chunk=>body+=chunk);req.on('end',()=>{
   const input=JSON.parse(body),state=mode;
   assert.equal(req.headers['x-weather-request'],'1');
   calls.push({...input,mode:state});active++;maxActive=Math.max(maxActive,active);
   const delay=state==='slow'?1200:100;
   setTimeout(()=>{
    active--;
    if(state==='unauthorized')return json(401,{});
    if(state==='limited')return json(429,{retry_after_secs:1},{'Retry-After':'1'});
    if(state==='retry_failure')return json(503,{code:'forecast_provider_unavailable',error:'SECRET provider details'});
    if(state==='not_configured')return json(503,{code:'forecast_not_configured',error:'SECRET API key missing'});
    if(state==='normal'&&input.campsite_id==='camp-3'){
     res.writeHead(502,{'Content-Type':'text/html'});res.end('<html>Private provider detail</html>');return;
    }
    const result=forecast(input);
    if(state==='stale'||(state==='stale_queue'&&input.campsite_id==='camp-0')){
     result.freshness='stale';result.age_seconds=1800;result.fetched_at='2026-12-09T11:30:00Z';
     result.refresh_error={code:'forecast_rate_limited',message:'SECRET ignored provider message',retry_after_secs:2};
    }
    if(state==='expiring'){
     result.freshness='stale';result.age_seconds=3540;result.fetched_at='2026-12-09T11:01:00Z';
     result.refresh_error={code:'forecast_provider_unavailable',message:'SECRET ignored provider message',retry_after_secs:null};
     result.days[0].slots.push({...result.days[0].slots[0],timestamp:'2026-12-09T11:00:00Z',temperature_c:99});
     result.days[0].warnings.push({code:'high_temperature',timestamp:'2026-12-09T11:00:00Z',value:99,threshold:32,unit:'°C'});
    }
    json(200,result);
   },delay);
  });return;
 }
 if(url.pathname==='/'){
  res.setHeader('Content-Type','text/html');
  if(built)return fs.createReadStream(path.join(root,'index.html')).pipe(res);
  return res.end('<!doctype html><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><link rel="stylesheet" href="/vendor/leaflet/leaflet.css"><link rel="stylesheet" href="/camping.css"><script src="/vendor/leaflet/leaflet.js"></script><script src="/camping-weather.js"></script><script src="/camping-planner.js"></script><div id="planner" class="camping-planner"></div><script>mountCampingPlanner(document.getElementById("planner"),"/backend")</script>');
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
  const page=await browser.newPage({viewport:{width:1280,height:980}}),errors=[];
  page.on('pageerror',e=>errors.push(e.message));
  await page.clock.install({time:new Date('2026-12-09T12:00:00Z')});
  await page.route('https://**/*',route=>route.abort());
  await page.goto(`http://127.0.0.1:${server.address().port}`);
  await page.waitForFunction(()=>!document.querySelector('[name=city]').disabled);
  await page.locator('[name=city]').selectOption('beograd');
  await page.locator('[name=departure]').fill('2026-12-19');
  await page.evaluate(()=>{window.weatherLogins=0;window.addEventListener('camping-login-required',()=>window.weatherLogins++);});
  const search=()=>page.getByRole('button',{name:'Pronađi kampove',exact:true}).click();
  await search();
  await page.getByRole('heading',{name:'Test kamp 0',exact:true}).waitFor();
  assert.equal(await page.locator('.camping-result').count(),7);
  await page.waitForFunction(()=>document.querySelector('.camping-weather-progress')?.dataset.completed==='7');
  assert.equal(calls.length,7);assert.ok(maxActive<=3,'At most 3 parallel forecast requests');
  assert.equal(await page.getByRole('button',{name:'Prognoza za boravak',exact:true}).count(),0);
  const first=page.locator('.camping-result').filter({has:page.getByRole('heading',{name:'Test kamp 0',exact:true})});
  assert.match(await first.locator('.camping-weather-card').innerText(),/Obilnije padavine/);
  assert.match(await first.locator('.camping-weather-card').innerText(),/Grmljavina/);
  assert.equal(await first.locator('.camping-weather-warning-badges li').filter({hasText:'Grmljavina'}).count(),1,'Warning summary deduplicates all days');
  assert.equal(await first.locator('.camping-weather-badges .camping-weather-thunder,.camping-weather-badges .camping-weather-rain').count(),0,'Warnings replace duplicate ordinary phenomenon badges');
  assert.match(await first.locator('.camping-weather-warning-badges').innerText(),/Jak vetar/);
  const third=page.locator('.camping-result').filter({has:page.getByRole('heading',{name:'Test kamp 2',exact:true})});
  assert.equal(await third.locator('.camping-weather-warning-badges').count(),0,'Frontend cannot invent warning thresholds from raw weather');
  const second=page.locator('.camping-result').filter({has:page.getByRole('heading',{name:'Test kamp 1',exact:true})});
  assert.match(await second.locator('.camping-weather-card').innerText(),/Sneg/);
  assert.ok(!(await page.locator('.camping-results').innerText()).includes('Private provider detail'));
  const before=calls.length;
  await page.getByRole('button',{name:'Vremenska prognoza',exact:true}).click();
  await page.getByRole('dialog').waitFor();
  assert.match(await page.locator('.camping-weather-alerts').innerText(),/Procena aplikacije/);
  assert.match(await page.locator('.camping-weather-alerts').innerText(),/16:00.*10 m\/s/);
  assert.equal(await page.locator('.camping-weather-day[data-date="2026-12-09"] .camping-weather-day-warning').innerText(),'⚠ Upozorenja');
  await page.locator('.camping-weather-day[data-date="2026-12-17"]').click();
  assert.match(await page.locator('.camping-weather-panel').innerText(),/Prognoza još nije dostupna/);
  assert.equal(await page.locator('.camping-weather-alerts').count(),0,'Unavailable days never show warnings from supplied fixtures');
  assert.equal(await page.locator('.camping-weather-day[data-date="2026-12-17"] .camping-weather-day-warning').innerText(),'');
  await page.locator('.camping-weather-camp').selectOption('camp-1');
  await page.locator('.camping-weather-day[data-date="2026-12-09"]').click();
  assert.match(await page.locator('.camping-weather-panel').innerText(),/Sneg|sneg/);
  assert.equal(calls.length,before,'Display and selection never fetch');
  await page.locator('.camping-weather-camp').selectOption('camp-3');
  mode='healthy';
  await page.getByRole('button',{name:/Pokušaj ponovo|Ponovo pribavi|Ponovi/}).click();
  await page.waitForFunction(()=>[...document.querySelectorAll('.camping-result')].find(card=>card.querySelector('h4,h3')?.textContent==='Test kamp 3')?.querySelector('.camping-weather-card-state')?.textContent.startsWith('Prognoza:'));
  assert.equal(calls.length,before+1,'Retry scopes to one failed campsite');
  assert.equal(searches,1);
  await page.setViewportSize({width:320,height:720});
  assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
  await page.screenshot({path:'/tmp/weather-daily-cards-mobile.png'});
  await page.keyboard.press('Escape');
  await page.setViewportSize({width:1280,height:980});
  mode='slow';const stale=calls.length;
  await search();await page.waitForTimeout(50);
  assert.equal(await page.locator('.camping-result').count(),7,'Results do not wait for weather');
  mode='empty';await search();
  await page.getByText('Nema kampova u izabranom krugu.',{exact:false}).waitFor();
  await page.waitForTimeout(1350);
  assert.equal(await page.locator('.camping-result').count(),0);
  assert.equal(await page.locator('.camping-weather-open').count(),0);
  assert.ok(calls.length-stale<=3,'Cancelled queue must not start old campsites');
  mode='stale';await search();
  await page.waitForFunction(()=>document.querySelector('.camping-weather-card')?.classList.contains('is-stale'));
  assert.match(await page.locator('.camping-weather-card').innerText(),/ranije preuzetu prognozu/);
  assert.match(await page.locator('.camping-weather-age').innerText(),/Starost: 30 min/);
  assert.ok(!(await page.locator('.camping-weather-card').innerText()).includes('SECRET'));
  await page.getByRole('button',{name:'Vremenska prognoza',exact:true}).click();
  assert.ok(await page.locator('.camping-weather-retry').isDisabled(),'Stale fallback honors provider retry countdown');
  await page.waitForTimeout(2200);
  await page.waitForFunction(()=>!document.querySelector('.camping-weather-retry').disabled);
  mode='retry_failure';await page.locator('.camping-weather-retry').click();
  await page.waitForFunction(()=>document.querySelector('.camping-weather-stale[role=status]')?.textContent.includes('Servis vremenske prognoze trenutno ne odgovara'));
  assert.equal(await page.locator('.camping-weather-intervals li').count(),1,'Failed manual refresh retains prior available forecast');
  assert.match(await page.locator('.camping-weather-meta').innerText(),/11:30|12:30/,'Original fetched time is preserved');
  assert.ok(!(await page.getByRole('dialog').innerText()).includes('SECRET'));
  assert.match(await page.locator('.camping-weather-progress').innerText(),/1 pribavljeno/,'A failed refresh does not count an available stale forecast as unavailable');
  mode='healthy';await page.locator('.camping-weather-retry').click();
  await page.waitForFunction(()=>!document.querySelector('.camping-weather-card')?.classList.contains('is-stale'));
  assert.ok(await page.locator('.camping-weather-retry').isHidden(),'Successful refresh clears stale state and retry');
  await page.keyboard.press('Escape');
  mode='not_configured';await search();
  await page.waitForFunction(()=>document.querySelector('.camping-weather-card-state')?.textContent.includes('još nije podešena'));
  assert.ok(!(await page.locator('.camping-weather-card').innerText()).includes('SECRET'));
  mode='stale_queue';const queuedCalls=calls.length;await search();
  await page.waitForFunction(()=>document.querySelector('.camping-weather-card')?.classList.contains('is-stale'));
  await page.waitForTimeout(1100);
  assert.equal(calls.length-queuedCalls,3,'Stale rate limit pauses the remaining request queue');
  await page.waitForFunction(()=>document.querySelector('.camping-weather-progress')?.dataset.completed==='7');
  mode='expiring';await search();
  await page.waitForFunction(()=>document.querySelector('.camping-weather-card')?.classList.contains('is-stale'));
  await page.getByRole('button',{name:'Vremenska prognoza',exact:true}).click();
  assert.equal(await page.locator('.camping-weather-intervals li').count(),1,'Terms before aligned provider time are hidden');
  assert.ok(!(await page.locator('.camping-weather-alerts').innerText()).includes('99 °C'),'Warnings from expired terms are hidden');
  mode='retry_failure';await page.locator('.camping-weather-retry').click();
  await page.waitForFunction(()=>!document.querySelector('.camping-weather-retry').disabled);
  await page.clock.fastForward(61000);
  await page.waitForFunction(()=>document.querySelector('.camping-weather-card-state')?.textContent.includes('zastarela'));
  assert.equal(await page.locator('.camping-weather-warning-badges,.camping-weather-badges,.camping-weather-alerts,.camping-weather-intervals').count(),0,'After 60min no old slots, warnings or weather badges remain');
  assert.match(await page.locator('.camping-weather-panel').innerText(),/zastarela/);
  await page.keyboard.press('Escape');
  mode='limited';await search();
  await page.waitForFunction(()=>document.querySelector('.camping-weather-card-state')?.textContent.match(/ogranič|kasnije|poziva|saček/i));
  const limitedCalls=calls.length;
  await page.waitForTimeout(1100);
  assert.equal(calls.length,limitedCalls,'No automatic retry loop');
  mode='unauthorized';await search();
  await page.waitForFunction(()=>window.weatherLogins===1);
  if(built)await page.locator('.modal-window .close-button').click();
  const beforeGuest=calls.length;mode='guest';await search();
  await page.waitForFunction(()=>window.weatherLogins===2);
  assert.equal(calls.length,beforeGuest,'Guest search never schedules forecasts');
  assert.deepEqual(errors,[]);
  console.log('PASS: automatic forecasts, backend warnings, unavailable-date suppression, stale fallback, safe errors, retry retention, queue cooldown, bounded concurrency, cancellation, login and mobile');
 }finally{await browser.close();await new Promise(resolve=>server.close(resolve));}
})().catch(e=>{console.error(e);process.exit(1)});
