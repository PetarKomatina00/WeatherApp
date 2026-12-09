// UI-only browser test. API/SSE responses are controlled fixtures, not live Auth0.
// Usage: NODE_PATH=<directory containing playwright> node check.cjs <Trunk dist>
const { chromium } = require('playwright');
const assert = require('node:assert/strict');
const http = require('node:http');
const fs = require('node:fs');
const path = require('node:path');
const root = path.resolve(process.argv[2] || 'frontend/dist');
let authorized = false, administrator = false, broken = false, run, events = [], streams = [], requests = 0;
let chatPayload, chatFails = false;
let logoutCalls=0, logoutFails=true;
let creates = 0, warm = false, leaders = new Map(), sameLeader = false, failures = false;
function append(request_id, kind) {
  const event = {sequence:events.length+1,at_ms:events.length*5,request_id,instance:`backend-${sameLeader?2:(request_id-1)%3+1}`,kind};
  events.push(event);
  for (const stream of streams) stream.write(`data: ${JSON.stringify(event)}\n\n`);
}
function json(res,status,body) {res.writeHead(status,{'Content-Type':'application/json'});res.end(JSON.stringify(body));}
const server = http.createServer((req,res)=>{
  const url = new URL(req.url,'http://localhost');
  if(url.pathname==='/config.json') return json(res,200,{backend_url:'/backend'});
  if(url.pathname==='/backend/whoami') return json(res,200,{name:'Test user',sub:'test',email:'test@example.invalid',family_name:'User',given_name:'Test',email_verified:true});
  if(url.pathname==='/backend/get/user/claim') return json(res,200,{is_admin:administrator});
  if(url.pathname==='/backend/auth0/logout') {
    assert.equal(req.method,'POST','Logout must never mutate session through GET');
    assert.equal(req.headers['x-weather-request'],'1');
    assert.equal(req.headers.origin,`http://127.0.0.1:${server.address().port}`);
    logoutCalls++;
    setTimeout(()=>json(res,logoutFails?503:200,logoutFails?{}:{redirect_url:`http://127.0.0.1:${server.address().port}/`}),200);
    return;
  }
  if(url.pathname==='/backend/ask-claude') {
    let body='';req.on('data',chunk=>body+=chunk);req.on('end',()=>{
      chatPayload=JSON.parse(body);
      setTimeout(()=>chatFails?json(res,503,{error:'Unavailable'}):json(res,200,{answer:'**Clear skies** with a light breeze.'}),300);
    });return;
  }
  if(url.pathname==='/backend/lab/session') return json(res,authorized?(administrator?200:403):401,{});
  if(url.pathname.startsWith('/backend/lab/') && !authorized) return json(res,401,{});
  if(url.pathname==='/backend/lab/runs' && req.method==='POST') {
    assert.equal(req.headers['x-lab-request'],'1');
    let body='';req.on('data',chunk=>body+=chunk);req.on('end',()=>{
      creates++;const input=JSON.parse(body);
      run={id:'aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa',...input};events=[];requests=0;streams=[];leaders=new Map();
      json(res,201,run);
    });return;
  }
  if(url.pathname.endsWith('/events')) {
    res.writeHead(200,{'Content-Type':'text/event-stream','Cache-Control':'no-store'});res.flushHeaders();
    if(broken) {res.end();return;}
    for(const event of events) res.write(`data: ${JSON.stringify(event)}\n\n`);
    streams.push(res);req.on('close',()=>streams=streams.filter(item=>item!==res));return;
  }
  const match=url.pathname.match(/\/requests\/(\d+)$/);
  if(match && req.method==='POST') {
    assert.equal(req.headers['x-lab-request'],'1');
    const index=Number(match[1]);requests++;
    if(!broken && !(failures && index===3)) {
      append(index,'received');
      const cityIndex=(index-1)%run.cities.length;
      if(warm) append(index,'cache_hit');
      else if(!leaders.has(cityIndex)) {leaders.set(cityIndex,index);append(index,'leader');append(index,'provider_started');}
      else append(index,'waiting');
    }
    if(!broken && requests===run.requests) setTimeout(()=>{
        for(const leader of leaders.values()) {append(leader,'provider_finished');append(leader,'published');}
        for(let i=1;i<=run.requests;i++) {if(failures && i===3) continue;append(i,failures && i===1?'failed':'completed');}
        for(const stream of [...streams]) stream.end();
    },400);
    return json(res,failures && [2,3].includes(index)?503:200,{});
  }
  let file=path.join(root,url.pathname==='/'||url.pathname==='/lab'?'index.html':url.pathname);
  if(!file.startsWith(root+path.sep)) return json(res,404,{});
  fs.readFile(file,(error,data)=>{
    if(error) return json(res,404,{});
    const types={'.js':'text/javascript','.wasm':'application/wasm','.css':'text/css','.html':'text/html'};
    res.writeHead(200,{'Content-Type':types[path.extname(file)]||'application/octet-stream'});res.end(data);
  });
});
(async()=>{
  await new Promise(resolve=>server.listen(0,'127.0.0.1',resolve));
  let browser;
  try {
    browser=await chromium.launch({headless:true});
    const page=await browser.newPage({viewport:{width:1360,height:980}});
    await page.route('https://**/*',route=>route.abort());
    const errors=[];page.on('pageerror',error=>errors.push(error.message));
    const origin=`http://127.0.0.1:${server.address().port}`;
    await page.goto(origin+'/lab');
    await page.getByRole('heading',{name:'Sign in to use the lab'}).waitFor();
    assert.equal(creates,0);
    authorized=true;
    await page.goto(origin+'/');
    await page.getByRole('button',{name:'Open Claude chat',exact:true}).waitFor();
    assert.equal(await page.getByRole('link',{name:'Load Balancer Lab',exact:true}).count(),0);
    assert.equal(await page.getByRole('button',{name:'View API Logs',exact:true}).count(),0);
    await page.goto(origin+'/lab');
    await page.getByText('Administrator access is required to use the lab.',{exact:true}).waitFor();
    assert.equal(creates,0);
    administrator=true;
    await page.goto(origin+'/');
    await page.getByRole('link',{name:'Load Balancer Lab',exact:true}).waitFor();
    await page.getByRole('button',{name:'View API Logs',exact:true}).waitFor();
    assert.equal(await page.locator('a[href="/lab"]').count(),1,'Exactly one Lab navigation link');
    assert.equal(await page.getByRole('heading',{name:'Plan a car route',exact:true}).count(),0,'Retired route planner must not appear');
    assert.equal(await page.locator('[id^=route-coordinate-]').count(),0,'Origin/destination inputs must be removed');
    const launcher=page.getByRole('button',{name:'Open Claude chat',exact:true});
    await launcher.click();
    const panel=page.getByRole('region',{name:'Claude Chat',exact:true});
    const message=page.getByRole('textbox',{name:'Message Claude',exact:true});
    await message.fill('Weather in Belgrade?');
    await page.getByRole('checkbox',{name:/MCP tools/}).check();
    await page.getByRole('button',{name:'Close Claude chat',exact:true}).click();
    assert.equal(await panel.isVisible(),false);
    await launcher.click();
    assert.equal(await message.inputValue(),'Weather in Belgrade?');
    await message.press('Enter');
    await page.locator('.claude-thinking').waitFor();
    assert.equal(await page.getByRole('button',{name:'Send message',exact:true}).isDisabled(),true);
    await panel.locator('strong').filter({hasText:'Clear skies'}).waitFor();
    assert.equal(chatPayload.question,'Weather in Belgrade?');
    assert.equal(chatPayload.use_mcp_weather,true);
    assert.equal(chatPayload.weather_data,null);
    assert.equal(await message.inputValue(),'');
    await page.screenshot({path:'/tmp/claude-chat-desktop.png',fullPage:true});
    await page.setViewportSize({width:390,height:844});
    const chatBounds=await panel.boundingBox();
    assert.ok(chatBounds.x>=0 && chatBounds.x+chatBounds.width<=390 && chatBounds.y>=0 && chatBounds.y+chatBounds.height<=844);
    await page.screenshot({path:'/tmp/claude-chat-mobile.png',fullPage:true});
    await message.press('Escape');
    assert.equal(await panel.isVisible(),false);
    await launcher.click();
    assert.equal(await panel.locator('strong').textContent(),'Clear skies');
    chatFails=true;
    await message.fill('Try again');
    await message.press('Enter');
    await page.getByRole('button',{name:'Send message',exact:true}).waitFor({state:'visible'});
    await page.waitForFunction(()=>!document.querySelector('.claude-form button').disabled);
    assert.equal(await message.inputValue(),'Try again','Failed requests preserve the draft for retry');
    assert.equal(await panel.locator('.claude-answer').count(),0,'A previous answer must not answer a failed question');
    chatFails=false;
    await page.setViewportSize({width:1360,height:980});
    await page.getByRole('button',{name:'Log out',exact:true}).click();
    await page.getByRole('button',{name:'Logging out…',exact:true}).waitFor();
    await page.getByText('Could not complete sign-in or sign-out. Please try again.',{exact:true}).waitFor();
    assert.equal(logoutCalls,1);
    assert.equal(await page.getByRole('button',{name:'Log out',exact:true}).isEnabled(),true);
    logoutFails=false;
    await Promise.all([page.waitForNavigation(),page.getByRole('button',{name:'Log out',exact:true}).click()]);
    assert.equal(logoutCalls,2);
    await page.goto(origin+'/lab');
    const algorithm=page.getByRole('combobox',{name:'Algorithm',exact:true});
    const beforeControls=await page.locator('.lab-controls').boundingBox();
    const beforeRun=await page.getByRole('button',{name:'Run experiment',exact:true}).boundingBox();
    await algorithm.selectOption('power_of_two');
    await page.getByText('Not implemented',{exact:true}).waitFor();
    assert.equal(await page.getByRole('button',{name:'Run experiment',exact:true}).isDisabled(),true);
    assert.equal(await page.locator('.lab-nginx').textContent(),'NGINX · Power of two choices');
    assert.deepEqual(await page.locator('.lab-controls').boundingBox(),beforeControls,'Algorithm selection must not resize controls');
    assert.deepEqual(await page.getByRole('button',{name:'Run experiment',exact:true}).boundingBox(),beforeRun,'Run button must stay in place');
    const createsBefore=creates;
    // A synthetic click must not create an experiment for an unsupported algorithm.
    await page.getByRole('button',{name:'Run experiment',exact:true}).evaluate(button=>button.click());
    assert.equal(creates,createsBefore);
    await algorithm.selectOption('round_robin');
    assert.equal(await page.getByText('Not implemented',{exact:true}).count(),0);
    assert.equal(await page.locator('.lab-nginx').textContent(),'NGINX · Round robin');
    await page.getByRole('button',{name:'20',exact:true}).click();
    async function runAndCheck(cityCount,total,cold) {
      await page.getByRole('button',{name:'Run experiment',exact:true}).click();
      assert.equal(await algorithm.isDisabled(),true,'Algorithm cannot change during a run');
      if(cold) {
        await page.locator('.lab-server-fetching').first().waitFor();
        assert.ok(await page.locator('.lab-server-leader h2').evaluateAll(items=>items.every(item=>getComputedStyle(item).color==='rgb(180, 35, 57)')),'Leader headings are red');
      }
      await page.getByText('Experiment finished. All request terminal events were received.',{exact:true}).waitFor();
      assert.equal(await algorithm.isEnabled(),true);
      const expectedLeaders=[...new Set(events.filter(event=>event.kind==='provider_started').map(event=>event.instance))].sort();
      const displayedLeaders=await page.locator('.lab-server-leader h2').allTextContents();
      assert.deepEqual(displayedLeaders.sort(),expectedLeaders,'Only actual provider callers are highlighted');
      assert.equal(await page.locator('.lab-leader-badge').count(),expectedLeaders.length);
      for(const instance of expectedLeaders) {
        const cities=[...new Set(events.filter(event=>event.kind==='provider_started' && event.instance===instance).map(event=>run.cities[(event.request_id-1)%run.cities.length]))].sort();
        const card=page.locator('.lab-server').filter({has:page.getByRole('heading',{name:instance,exact:true})});
        assert.equal(await card.locator('.lab-leader-cities').textContent(),`Leader for: ${cities.join(', ')}`);
      }
      assert.equal(await page.locator('.lab-server-fetching').count(),0,'Finished provider requests stop glowing');
      assert.equal(requests,total);
      assert.equal(run.cities.length,cityCount);
      assert.equal(run.requests,total);
      assert.equal(await page.locator('tbody tr').count(),total);
      assert.equal(await page.getByRole('cell',{name:'Cold cache',exact:true}).count(),cold);
      assert.equal(await page.getByRole('cell',{name:'Cache hit',exact:true}).count(),total-cold);
      assert.equal(await page.getByRole('cell',{name:'Waiting for result',exact:true}).count(),0);
      assert.equal(await page.getByRole('cell',{name:'Completed',exact:true}).count(),0);
      for(const city of run.cities) assert.equal(await page.getByRole('cell',{name:city,exact:true}).count(),total/cityCount);
    }
    await runAndCheck(1,20,1);
    const citySelector=page.getByRole('group',{name:'Number of cities'});
    await citySelector.getByRole('button',{name:'2',exact:true}).click();
    sameLeader=true;
    await runAndCheck(2,60,2);
    sameLeader=false;
    await citySelector.getByRole('button',{name:'3',exact:true}).click();
    await runAndCheck(3,60,3);
    // Editing inputs must not relabel rows from the completed experiment.
    const originalCity=run.cities[0];
    await page.getByLabel('City 1',{exact:true}).fill('Paris');
    assert.equal(await page.getByRole('cell',{name:originalCity,exact:true}).count(),20);
    await page.screenshot({path:'/tmp/load-balancer-lab-desktop.png',fullPage:true});
    await page.setViewportSize({width:390,height:844});
    assert.equal(await page.evaluate(()=>document.documentElement.scrollWidth>innerWidth),false,'Mobile page must not overflow');
    await page.screenshot({path:'/tmp/load-balancer-lab-mobile.png',fullPage:true});
    const mobileControls=await page.locator('.lab-controls').boundingBox();
    const mobileRun=await page.getByRole('button',{name:'Run experiment',exact:true}).boundingBox();
    await algorithm.selectOption('power_of_two');
    assert.deepEqual(await page.locator('.lab-controls').boundingBox(),mobileControls);
    assert.deepEqual(await page.getByRole('button',{name:'Run experiment',exact:true}).boundingBox(),mobileRun);
    await algorithm.selectOption('round_robin');
    warm=true;
    await runAndCheck(3,60,0);
    assert.equal(await page.locator('.lab-server-leader').count(),0,'Warm runs remove previous leader styles');
    failures=true;
    await page.getByRole('button',{name:'Run experiment',exact:true}).click();
    await page.getByText(/Telemetry interrupted or timed out/).waitFor();
    await page.waitForFunction(()=>document.querySelectorAll('.lab-request-failed').length===3);
    assert.equal(await page.getByRole('cell',{name:'Failed',exact:true}).count(),3);
    assert.ok(await page.locator('.lab-request-failed td').evaluateAll(cells=>cells.every(cell=>getComputedStyle(cell).backgroundColor==='rgb(255, 228, 230)')));
    assert.equal(await page.getByRole('cell',{name:'Unknown',exact:true}).count(),1,'Missing server telemetry must not invent an instance');
    failures=false;
    broken=true;
    await page.getByRole('button',{name:'Run experiment',exact:true}).click();
    await page.getByText(/Telemetry interrupted or timed out/).waitFor();
    assert.equal(await page.getByRole('button',{name:'Run experiment',exact:true}).isEnabled(),true);
    assert.equal(errors.length,0,errors.join('\n'));
    console.log('PASS: protected POST logout with exact browser Origin, custom header, error/retry and redirect; floating Claude chat, draft/answer retention, MCP payload, Markdown, loading guard, Enter/Escape and mobile bounds; leader city lists including two cities on one server, stable desktop/mobile controls, red rows for server and HTTP failures including missing telemetry; algorithm selection and unimplemented guard, actual provider leader highlighting and reset, single navigation link, private page, one final row per request, 1/2/3 cities with 20/30/20 per city, cold and warm cache, stable city labels, mobile layout, interrupted stream recovery');
  } finally {
    if(browser) await browser.close();
    server.closeAllConnections();await new Promise(resolve=>server.close(resolve));
  }
})().catch(error=>{console.error(error);process.exitCode=1;});
