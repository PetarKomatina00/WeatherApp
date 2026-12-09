/* Leaflet bridge. Source strings are rendered as text, never HTML. */
(() => {
  const widgets = new WeakMap();
  let dialogSequence = 0;
  const text = (tag, value, className) => {
    const node = document.createElement(tag);
    node.textContent = value;
    if (className) node.className = className;
    return node;
  };
  const amenityOptions = [
    ['has_toilet', 'Toalet'], ['has_shower', 'Tuš'], ['has_parking', 'Parking'],
    ['has_electricity', 'Struja'], ['has_wifi', 'Wi-Fi'], ['has_refrigerator', 'Frižider'],
    ['has_drinking_water', 'Pijaća voda'], ['is_pet_friendly', 'Ljubimci']
  ];
  const safeWebsite = value => {
    try {
      const url = new URL(value);
      return ['http:', 'https:'].includes(url.protocol) && !url.username && !url.password ? url.href : null;
    } catch { return null; }
  };
  const socialPlatform = value => {
    try{
      const host=new URL(value).hostname.toLowerCase();
      for(const [platform,domains] of [['instagram',['instagram.com','instagr.am']],['facebook',['facebook.com','fb.com','fb.me']],['youtube',['youtube.com','youtu.be']],['tiktok',['tiktok.com']],['x',['x.com','twitter.com']],['linkedin',['linkedin.com']]]){
        if(domains.some(domain=>host===domain || host.endsWith(`.${domain}`)))return platform;
      }
    }catch{}
    return null;
  };
  const socialNames={instagram:'Instagram',facebook:'Facebook',youtube:'YouTube',tiktok:'TikTok',x:'X',linkedin:'LinkedIn'};
  const externalLink = (label, href, className) => {
    const link = text('a', label, className);
    link.href = href; link.target = '_blank'; link.rel = 'noopener noreferrer';
    return link;
  };
  const checkedDate = value => {
    const date = new Date(value);
    return Number.isNaN(date.getTime()) ? 'Datum nije naveden' : date.toLocaleDateString('sr-Latn-RS', { timeZone: 'Europe/Belgrade' });
  };
  window.unmountCampingPlanner = host => {
    const widget = widgets.get(host);
    if (widget) { widget.abort(); widget.map.remove(); widgets.delete(host); }
    host.replaceChildren();
  };
  window.mountCampingPlanner = (host, backend, cityCatalog) => {
    window.unmountCampingPlanner(host);
    if (!window.L) { host.append(text('p', 'Mapa trenutno nije dostupna.', 'camping-error')); return; }
    host.innerHTML = `
      <header><p class="camping-eyebrow">Kampovanje u Srbiji</p><h2>Pronađite svoje mesto u prirodi</h2>
      <p>Izaberite grad i proširite krug. Pretraga počinje tek kada pritisnete dugme.</p></header>
      <form class="camping-form">
        <label>Grad<select name="city" required disabled><option value="">Učitavanje gradova…</option></select></label>
        <label>Radijus (km)<input name="radius" type="number" min="5" max="200" step="5" value="25" required></label>
        <label>Dolazak<input name="arrival" type="date" disabled></label>
        <label>Odlazak<input name="departure" type="date" required></label>
        <fieldset class="camping-preferences"><legend>Šta vam je važno?</legend>
          <p class="camping-preferences-help">Označite pogodnosti koje želite. Za potpuno poklapanje sve označene pogodnosti moraju biti potvrđene.</p>
          <div class="camping-preference-fields"></div>
          <label class="camping-preference-check camping-tent-choice"><input name="tent_mode" type="checkbox"><span>Iznajmljivanje šatora</span></label>
          <p class="camping-preferences-help">Mesto za šator ne potvrđuje iznajmljivanje opreme.</p>
        </fieldset>
        <button type="submit" disabled>Pronađi kampove</button>
      </form>
      <p class="camping-help">Dolazak je danas, prema vremenu u Srbiji. Radijus je vazdušna udaljenost od centra grada (5–200 km). Povucite kružnu ručicu na ivici mape.</p>
      <p class="camping-status" role="status" aria-live="polite"></p>
      <div class="camping-map" aria-label="Mapa kampova i radijusa pretrage"></div>
      <p class="camping-map-warning" role="status"></p>
      <p class="camping-help">Mesta sa navedenom zabranom ili privatnim pristupom i izričito neformalna mesta izostavljena su iz preporuka. Slobodna mesta i dostupnost opreme proverite direktno sa kampom.</p>
      <div class="camping-results"></div>`;
    const form = host.querySelector('form');
    const cityInput = form.elements.city, radiusInput = form.elements.radius;
    const arrival = form.elements.arrival, departure = form.elements.departure;
    const submit = form.querySelector('button');
    const preferenceFields = form.querySelector('.camping-preference-fields');
    for (const [key, label] of amenityOptions) {
      const control = text('label', '', 'camping-preference-check');
      const checkbox = document.createElement('input');
      checkbox.type = 'checkbox'; checkbox.name = `preference_${key}`;
      control.append(checkbox, text('span', label)); preferenceFields.append(control);
    }
    const status = host.querySelector('.camping-status');
    const results = host.querySelector('.camping-results');
    const dialog=text('dialog','','camping-details-dialog');
    dialog.id=`camping-details-${++dialogSequence}`;
    const dialogHeader=text('header','','camping-dialog-header');
    const dialogHeading=text('div','','camping-dialog-heading');
    const dialogTitle=text('h3','');dialogTitle.id=`${dialog.id}-title`;
    dialog.setAttribute('aria-labelledby',dialogTitle.id);
    const dialogCaption=text('p','Detalji i cene sa zvaničnog sajta','camping-eyebrow');
    dialogHeading.append(dialogCaption,dialogTitle);
    const closeButton=text('button','×','camping-dialog-close');
    closeButton.type='button';closeButton.setAttribute('aria-label','Zatvori detalje');closeButton.autofocus=true;
    const dialogBody=text('div','','camping-dialog-body');
    dialogHeader.append(dialogHeading,closeButton);dialog.append(dialogHeader,dialogBody);host.append(dialog);
    let previousOverflow=null,dialogOpener=null;
    const restoreDialog=()=>{
      if(dialog.open)return;
      if(previousOverflow!==null){document.body.style.overflow=previousOverflow;previousOverflow=null;}
      const opener=dialogOpener;dialogOpener=null;dialogBody.replaceChildren();
      if(opener?.isConnected)opener.focus({preventScroll:true});
    };
    const closeDialog=()=>{if(dialog.open)dialog.close();restoreDialog();};
    closeButton.addEventListener('click',closeDialog);
    dialog.addEventListener('cancel',event=>{event.preventDefault();closeDialog();});
    dialog.addEventListener('close',restoreDialog);
    dialog.addEventListener('keydown',event=>{
      if(event.key!=='Tab')return;
      const controls=[...dialog.querySelectorAll('button,a[href],summary,input,select,textarea,[tabindex]:not([tabindex="-1"])')].filter(node=>!node.disabled && node.getClientRects().length);
      const first=controls[0],last=controls[controls.length-1];
      if(event.shiftKey && document.activeElement===first){event.preventDefault();last.focus();}
      else if(!event.shiftKey && document.activeElement===last){event.preventDefault();first.focus();}
    });
    dialog.addEventListener('click',event=>{
      if(event.target!==dialog)return;
      const bounds=dialog.getBoundingClientRect();
      if(event.clientX<bounds.left || event.clientX>bounds.right || event.clientY<bounds.top || event.clientY>bounds.bottom)closeDialog();
    });
    const openDialog=(name,content,opener,caption='Detalji i cene sa zvaničnog sajta')=>{
      dialog.classList.toggle('is-weather',content.classList.contains('camping-weather-view'));
      dialogCaption.textContent=caption;dialogTitle.textContent=name;dialogBody.replaceChildren(content);dialogOpener=opener;
      previousOverflow=document.body.style.overflow;document.body.style.overflow='hidden';dialog.showModal();
    };

    const map = L.map(host.querySelector('.camping-map')).setView([44.1,20.8],7);
    L.tileLayer('https://tile.openstreetmap.org/{z}/{x}/{y}.png', {
      maxZoom: 19, attribution: '&copy; <a href="https://www.openstreetmap.org/copyright">OpenStreetMap</a> contributors · <a href="https://www.geonames.org/">GeoNames</a> (<a href="https://creativecommons.org/licenses/by/4.0/">CC BY 4.0</a>)'
    }).on('tileerror', () => { host.querySelector('.camping-map-warning').textContent = 'Podloga mape nije učitana. Forma i pretraga su i dalje dostupne.'; }).addTo(map);
    const circle = L.circle([44.8125,20.4612], {radius:25000,color:'#246b55',fillOpacity:0.09}).addTo(map);
    const markers = L.layerGroup().addTo(map);
    const centerMarker = L.circleMarker(circle.getLatLng(),{radius:5,color:'#246b55'}).addTo(map);
    const handle = L.marker(circle.getLatLng(), {draggable:true,icon:L.divIcon({className:'camping-radius-handle',html:'<span aria-hidden="true">↔</span>',iconSize:[30,30],iconAnchor:[15,15]})}).addTo(map);
    const line = L.polyline([], {color:'#246b55',dashArray:'5 5',weight:2}).addTo(map);
    const label = L.tooltip({permanent:true,direction:'center',className:'camping-distance-label'}).setLatLng(circle.getLatLng()).addTo(map);
    let cities = [], current = null, radius = 25, controller = null, sequence = 0, alive = true;
    const startup = new AbortController();
    let weather = null;
    const cancelForecasts = () => { weather?.cancel(); weather=null; };

    const setStatus = (message, error=false) => {status.textContent=message;status.classList.toggle('camping-error',error);};
    const invalidate = () => {
      cancelForecasts();
      closeDialog();
      sequence++; controller?.abort(); controller=null;
      markers.clearLayers();results.replaceChildren();submit.disabled=!current;
      setStatus(current?'Pritisnite „Pronađi kampove” za izabranu oblast.':'Izaberite grad.');
    };
    const east = (center, km) => {
      const lat=center.lat*Math.PI/180, lon=center.lng*Math.PI/180, arc=km/6371;
      return L.latLng(Math.asin(Math.sin(lat)*Math.cos(arc))*180/Math.PI,
        (lon+Math.atan2(Math.sin(arc)*Math.cos(lat),Math.cos(arc)-Math.sin(lat)**2))*180/Math.PI);
    };
    const draw = (fit=false) => {
      const center=circle.getLatLng(), edge=east(center,radius);
      circle.setRadius(radius*1000);handle.setLatLng(edge);centerMarker.setLatLng(center);
      line.setLatLngs([center,edge]);label.setLatLng(east(center,radius/2)).setContent(`${radius} km`);
      if(fit==='city') map.fitBounds(circle.getBounds(),{padding:[25,25],animate:false});
      else if(fit==='expand' && !map.getBounds().contains(circle.getBounds())) {
        map.fitBounds(circle.getBounds(),{padding:[25,25],maxZoom:map.getZoom(),animate:false});
      }
    };
    draw();
    handle.on('drag',()=>{
      radius=Math.min(200,Math.max(5,Math.round(circle.getLatLng().distanceTo(handle.getLatLng())/1000/5)*5));
      radiusInput.value=String(radius);invalidate();draw();
    });
    handle.on('dragend',()=>draw('expand'));
    radiusInput.addEventListener('input',()=>{
      invalidate();
      if(radiusInput.validity.valid){radius=Number(radiusInput.value);draw('expand');}
    });
    radiusInput.addEventListener('change',()=>{
      const value=Number(radiusInput.value);
      if(radiusInput.value && Number.isFinite(value) && value>=5 && value<=200){
        radius=Math.round(value/5)*5;radiusInput.value=String(radius);invalidate();draw('expand');
      }
    });
    cityInput.addEventListener('change',()=>{
      current=cities.find(city=>city.id===cityInput.value)||null;
      invalidate();if(current){circle.setLatLng([current.latitude,current.longitude]);draw('city');}
    });
    const updateDates = today => {
      if(arrival.value===today)return;
      arrival.value=today;
      const next=new Date(`${today}T12:00:00Z`);next.setUTCDate(next.getUTCDate()+1);
      departure.min=next.toISOString().slice(0,10);
      const latest=new Date(`${today}T12:00:00Z`);latest.setUTCDate(latest.getUTCDate()+366);
      departure.max=latest.toISOString().slice(0,10);
      if(!departure.value || departure.value<departure.min)departure.value=departure.min;
      invalidate();
    };
    const syncToday = () => {
      const parts=new Intl.DateTimeFormat('en-CA',{timeZone:'Europe/Belgrade',year:'numeric',month:'2-digit',day:'2-digit'}).formatToParts(new Date());
      const part=type=>parts.find(p=>p.type===type).value;
      updateDates(`${part('year')}-${part('month')}-${part('day')}`);
    };
    syncToday();
    const dateTimer=setInterval(syncToday,30000);
    window.addEventListener('focus',syncToday);
    widgets.set(host,{map,abort:()=>{
      closeDialog();
      alive=false;startup.abort();controller?.abort();clearInterval(dateTimer);window.removeEventListener('focus',syncToday);
      cancelForecasts();
    }});
    departure.addEventListener('input',invalidate);
    preferenceFields.addEventListener('change', invalidate);
    form.elements.tent_mode.addEventListener('change', invalidate);
    form.addEventListener('submit',async event=>{
      event.preventDefault();syncToday();if(!current || !form.reportValidity())return;
      controller?.abort();controller=new AbortController();const version=++sequence;
      cancelForecasts();
      submit.disabled=true;markers.clearLayers();results.replaceChildren();setStatus('Tražimo kampove…');
      const preferences=Object.fromEntries(amenityOptions.filter(([key])=>form.elements[`preference_${key}`].checked).map(([key])=>[key,true]));
      const request={city_id:current.id,radius_km:Number(radiusInput.value),arrival:arrival.value,departure:departure.value,preferences,tent_mode:form.elements.tent_mode.checked?'rent':'own'};
      try {
        const response=await fetch(`${backend.replace(/\/$/,'')}/camping/search`,{
          method:'POST',headers:{'Content-Type':'application/json'},credentials:'include',
          body:JSON.stringify(request),signal:controller.signal
        });
        if(!alive || version!==sequence)return;
        if(response.status===401){
          closeDialog();setStatus('Prijavite se da biste pronašli kampove.');
          window.dispatchEvent(new Event('camping-login-required'));return;
        }
        const unavailable='Pretraga kampova trenutno nije dostupna. Pokušajte ponovo za nekoliko trenutaka.';
        const invalid='Izabrani podaci nisu prihvaćeni. Osvežite stranicu i pokušajte ponovo.';
        const safeMessages=new Set([
          'Izaberite podržani grad.', 'Radijus mora biti od 1 do 200 km.',
          'Izabrana pogodnost nije podržana.', 'Dolazak mora biti današnji datum. Osvežite stranicu.',
          'Neispravan datum dolaska.', 'Neispravan datum odlaska.', 'Odlazak mora biti posle dolaska.'
        ]);
        const userError=message=>Object.assign(new Error(message),{userFacing:true});
        let payload;
        try{payload=await response.json();}
        catch{throw userError([400,422].includes(response.status)?invalid:unavailable);}
        if(!response.ok)throw userError(safeMessages.has(payload?.error)?payload.error:([400,422].includes(response.status)?invalid:unavailable));
        if(!payload || !Array.isArray(payload.campsites) || typeof payload.city?.name!=='string' || !Number.isFinite(payload.radius_km))throw userError(unavailable);
        if(!alive || version!==sequence)return;
        const hasCriteria=Object.keys(preferences).length>0 || request.tent_mode==='rent';
        const counts={confirmed:0,approximate:0};
        for(const camp of payload.campsites)counts[camp.recommendation?.status||'confirmed']++;
        const summary=hasCriteria?`Potvrđena poklapanja: ${counts.confirmed} · Približni predlozi: ${counts.approximate}.`:`Pronađeno mesta: ${payload.campsites.length}.`;
        setStatus(payload.campsites.length?summary:(hasCriteria?`${summary} `:'')+'Nema kampova u izabranom krugu. Povećajte radijus ili izaberite drugi grad.');
        results.append(text('h3',`Rezultati: ${payload.city.name} · ${payload.radius_km} km`));
        if(payload.campsites.length){
          weather=window.createCampingWeather({backend,request,campsites:payload.campsites,openDialog,closeDialog,isCurrent:()=>alive && version===sequence});
          results.append(weather.toolbar);
        }
        const sections=new Map();
        for(const [kind,title,description] of [
          ['confirmed',hasCriteria?'Potvrđena poklapanja':'Kampovi u izabranom krugu',hasCriteria?'Sve izabrane pogodnosti su potvrđene. Prednost ima bliži kamp.':'Izaberite pogodnosti za rangiranje prema vašim potrebama.'],
          ['approximate','Približni predlozi','Bar jedna izabrana pogodnost nije potvrđena ili nije dostupna. Proverite označene uslove direktno sa kampom.']
        ]){
          if(!payload.campsites.some(camp=>(camp.recommendation?.status||'confirmed')===kind))continue;
          const section=text('section','',kind==='confirmed'?'camping-exact':'camping-approximate');
          section.append(text('h3',`${title}: ${counts[kind]}`),text('p',description,'camping-section-description'));
          const grid=text('div','','camping-card-grid');section.append(grid);results.append(section);sections.set(kind,grid);
        }
        for(const camp of payload.campsites){
          const name=camp.name||'Kamp bez naziva';
          const card=text('article','', 'camping-result');
          const recommendation=camp.recommendation;
          const enrichment=camp.enrichment;
          const isEnriched=Boolean(enrichment && (enrichment.facts?.length || enrichment.prices?.length));
          const isRecommended=Boolean(recommendation?.is_recommended);
          card.classList.toggle('is-recommended',isRecommended);
          card.classList.toggle('has-enrichment',isEnriched);
          const heading=text('div','','camping-card-heading');
          heading.append(text('span','KAMP MESTO','camping-card-kind'));
          heading.append(text('span',`${camp.distance_km.toFixed(1)} km`,'camping-card-distance'));
          card.append(heading,text('h4',name));
          if(isRecommended || isEnriched){
            const badges=text('div','','camping-card-badges');
            if(isRecommended)badges.append(text('span','Preporučen kamp','camping-recommendation-badge'));
            if(isEnriched)badges.append(text('span','Podaci sa zvaničnog sajta','camping-enrichment-badge'));
            card.append(badges);
          }
          const location=[camp.city,camp.region].filter(Boolean).join(' · ');
          card.append(text('p',location||'Udaljenost od izabranog centra grada','camping-card-location'));
          if(camp.description)card.append(text('p',camp.description,'camping-card-description'));
          if(recommendation?.conditions?.length){
            const conditions=text('ul','','camping-conditions');
            for(const condition of recommendation.conditions){
              const state=['confirmed','unknown','unmet'].includes(condition.status)?condition.status:'unknown';
              const caption={confirmed:'Potvrđeno',unknown:'Nepoznato',unmet:'Nije ispunjeno'}[state];
              const item=text('li','',`camping-condition-${state}`);
              item.append(text('strong',condition.label),text('span',caption));
              conditions.append(item);
            }
            card.append(conditions);
            if(recommendation.max_score>0)card.append(text('p',`Potvrđene želje: ${recommendation.score}/${recommendation.max_score}`,'camping-card-score'));
          }
          const amenities=camp.amenities||[];
          const known=amenities.filter(item=>typeof item.available==='boolean');
          if(known.length){
            const badges=text('ul','','camping-amenities');
            for(const item of known)badges.append(text('li',`${item.available?'✓':'−'} ${item.label}${item.available?'':': nema'}`,item.available?'amenity-yes':'amenity-no'));
            card.append(badges);
          }
          const unknown=amenities.filter(item=>item.available==null);
          if(known.length && unknown.length){
            const detail=text('details','','camping-card-unknown');
            detail.append(text('summary',`Bez podataka za još ${unknown.length} pogodnosti`));
            detail.append(text('p',unknown.map(item=>item.label).join(', ')));card.append(detail);
          }else if(!known.length)card.append(text('p','Podaci o pogodnostima još nisu navedeni.','camping-card-muted'));
          for(const restriction of camp.restrictions||[])card.append(text('p',restriction,'camping-restriction'));
          const recordedWebsite=safeWebsite(camp.website);
          const website=recordedWebsite && !socialPlatform(recordedWebsite)?recordedWebsite:null;
          const socials=[];
          for(const item of [...(camp.social_links||[]),...(recordedWebsite && socialPlatform(recordedWebsite)?[{url:recordedWebsite}]:[])]){
            const url=safeWebsite(item.url),platform=url && socialPlatform(url);
            if(platform && !socials.some(link=>link.url===url))socials.push({url,platform});
          }
          const social=(socials.find(link=>link.platform==='instagram')||socials.find(link=>link.platform==='facebook')||socials[0]);
          const primary=website?{url:website,label:'Otvori sajt ↗'}:social?{url:social.url,label:social.platform==='instagram'?'Otvori IG sajt ↗':social.platform==='facebook'?'Otvori FB sajt ↗':`Otvori ${socialNames[social.platform]} profil ↗`}:null;
          if(camp.contacts?.length || website){
            const contacts=text('dl','','camping-card-contacts');
            for(const contact of camp.contacts||[]){
              const value=text('dd','');
              let href=null;
              if(contact.kind==='email' && /^[^\s<>@]+@[^\s<>@]+\.[^\s<>@]+$/.test(contact.value))href=`mailto:${encodeURIComponent(contact.value)}`;
              if(contact.kind==='phone' && /^[+\d\s()./-]+$/.test(contact.value))href=`tel:${contact.value.replace(/[^+\d]/g,'')}`;
              if(href){const link=text('a',contact.value);link.href=href;value.append(link);}else value.textContent=contact.value;
              contacts.append(text('dt',contact.kind==='email'?'Email':'Telefon'),value);
            }
            if(website){
              const value=text('dd',''),link=text('a',new URL(website).hostname);
              link.href=website;link.target='_blank';link.rel='noopener noreferrer';value.append(link);
              contacts.append(text('dt','Sajt'),value);
            }
            card.append(contacts);
          }
          if(isEnriched || socials.length){
            const detail=text('div','','camping-website-details');
            if(isEnriched)detail.append(text('p',`Provereno: ${checkedDate(enrichment.fetched_at)}`,'camping-website-checked'));
            if(socials.length){
              detail.append(text('h5','Društvene mreže'));
              const links=text('ul','','camping-social-links');
              for(const link of socials){const item=text('li','');item.append(externalLink(socialNames[link.platform],link.url));links.append(item);}
              detail.append(links);
            }
            const evidenceFor=(item,parent)=>{
              if(item.evidence && item.evidence!==item.value){
                const proof=text('details','','camping-website-proof');
                proof.append(text('summary','Originalni navod sa sajta'),text('p',item.evidence,'camping-website-evidence'));parent.append(proof);
              }
              const source=safeWebsite(item.source_url);
              const attribution=text('p',`Provereno: ${checkedDate(item.fetched_at)}`,'camping-website-attribution');
              if(source)attribution.append(document.createTextNode(' · '),externalLink('Izvor ↗',source));
              parent.append(attribution);
            };
            if(enrichment?.facts?.length){
              detail.append(text('h5','Informacije i usluge'));
              const facts=text('ul','','camping-website-facts');
              for(const fact of enrichment.facts){
                const item=text('li','');item.append(text('strong',fact.label),text('p',fact.value));evidenceFor(fact,item);facts.append(item);
              }
              detail.append(facts);
            }
            if(enrichment?.prices?.length){
              detail.append(text('h5','Objavljeni cenovnik'));
              detail.append(text('p','Cene su prenete sa sajta i mogu se promeniti. Proverite iznos i uslove direktno sa kampom.','camping-card-muted'));
              const prices=text('ul','','camping-website-prices');
              for(const price of enrichment.prices){
                const item=text('li','');item.append(text('strong',price.description));
                const amount=typeof price.amount==='number' && Number.isFinite(price.amount)?price.amount.toLocaleString('sr-Latn-RS'):null;
                const terms=[amount,price.currency,price.charging_unit].filter(value=>value!=null && value!=='').join(' · ');
                if(terms)item.append(text('p',terms,'camping-price-amount'));evidenceFor(price,item);prices.append(item);
              }
              detail.append(prices);
            }
            const sourceLinks=[...new Set(enrichment?.sources||[])].map(safeWebsite).filter(Boolean);
            if(sourceLinks.length){
              const sources=text('div','','camping-website-sources');
              for(const [index,source] of sourceLinks.entries())sources.append(externalLink(`Zvanični izvor ${index+1} ↗`,source));
              detail.append(sources);
            }
            const open=text('button',isEnriched?'Detalji i cene sa sajta':'Više detalja','camping-website-open');
            open.type='button';open.setAttribute('aria-haspopup','dialog');open.setAttribute('aria-controls',dialog.id);
            open.addEventListener('click',()=>openDialog(name,detail,open,isEnriched?'Detalji i cene sa zvaničnog sajta':'Linkovi ka kampu'));card.append(open);
          }
          const actions=text('div','','camping-card-actions');
          weather?.attach(camp,card);
          if(primary){
            actions.append(externalLink(primary.label,primary.url,'camping-card-website'));
          }
          if(!website){
            const message=social?(socials.length===1?`Zvanični sajt nije naveden. Dostupna je ${socialNames[social.platform]} stranica.`:'Zvanični sajt nije naveden. Dostupne su društvene mreže.'):'Sajt nije naveden.';
            card.append(text('p',message,'camping-card-muted'));
          }
          const marker=L.circleMarker([camp.latitude,camp.longitude],{radius:isRecommended?9:7,color:isRecommended?'#246b55':isEnriched?'#a37722':'#174e79',fillOpacity:0.85}).addTo(markers);
          marker.bindPopup(text('span',name));
          const focus=text('button','Prikaži na mapi');focus.type='button';focus.addEventListener('click',()=>{map.panTo(marker.getLatLng());marker.openPopup();});actions.append(focus);card.append(actions);
          const sources=[...new Set(camp.source_urls||[camp.source_url])].filter(source=>typeof source==='string' && /^https:\/\/www\.openstreetmap\.org\/(node|way|relation)\/\d+$/.test(source));
          for(const [index,source] of sources.entries()){
            const link=text('a',sources.length>1?`OSM izvor ${index+1} ↗`:'Podaci: OpenStreetMap ↗','camping-card-source');
            link.href=source;link.target='_blank';link.rel='noopener noreferrer';card.append(link);
          }
          sections.get(recommendation?.status||'confirmed')?.append(card);
        }
        weather?.start();
      } catch(error){
        if(alive && version===sequence && error.name!=='AbortError'){
          results.replaceChildren();markers.clearLayers();
          setStatus(error.userFacing?error.message:(error instanceof TypeError?'Nije moguće povezati se sa serverom. Proverite vezu i pokušajte ponovo.':'Pretraga kampova trenutno nije dostupna. Pokušajte ponovo za nekoliko trenutaka.'),true);
        }
      }
      finally {if(alive && version===sequence){submit.disabled=false;controller=null;}}
    });
    const populateCities = list => {
      const selected=cityInput.value;
      cities=list;cityInput.replaceChildren();
      for(const city of cities){const option=text('option',city.name);option.value=city.id;cityInput.append(option);}
      if(cities.some(city=>city.id===selected))cityInput.value=selected;
      else if(cities.some(city=>city.id==='beograd'))cityInput.value='beograd';
      cityInput.disabled=false;cityInput.dispatchEvent(new Event('change'));
    };
    // The bundled catalog keeps selection independent of API/DB availability.
    if(cityCatalog)populateCities(JSON.parse(cityCatalog));
    fetch(`${backend.replace(/\/$/,'')}/camping/options`,{signal:startup.signal,credentials:'include'})
      .then(async response=>{if(!response.ok)throw new Error('Gradovi trenutno nisu dostupni. Osvežite stranicu.');return response.json();})
      .then(options=>{
        if(!alive)return;
        if(!cities.length)populateCities(options.cities);
        updateDates(options.today);
      }).catch(error=>{
        if(alive && error.name!=='AbortError'){
          if(!cities.length)cityInput.replaceChildren(text('option','Gradovi nisu dostupni — osvežite stranicu'));
          setStatus(cities.length?'Grad možete izabrati. Veza sa serverom trenutno nije dostupna.':'Lista gradova nije učitana. Proverite da backend radi i osvežite stranicu.',true);
        }
      });
  };
})();
