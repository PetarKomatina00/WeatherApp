/* Leaflet bridge. Source strings are rendered as text, never HTML. */
(() => {
  const widgets = new WeakMap();
  const text = (tag, value, className) => {
    const node = document.createElement(tag);
    node.textContent = value;
    if (className) node.className = className;
    return node;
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
        <label>Radijus (km)<input name="radius" type="number" min="1" max="200" step="0.1" value="25" required></label>
        <label>Dolazak<input name="arrival" type="date" disabled></label>
        <label>Odlazak<input name="departure" type="date" required></label>
        <button type="submit" disabled>Pronađi kampove</button>
      </form>
      <p class="camping-help">Dolazak je danas, prema vremenu u Srbiji. Radijus je vazdušna udaljenost od centra grada (1–200 km). Povucite kružnu ručicu na ivici mape.</p>
      <p class="camping-status" role="status" aria-live="polite"></p>
      <div class="camping-map" aria-label="Mapa kampova i radijusa pretrage"></div>
      <p class="camping-map-warning" role="status"></p>
      <p class="camping-help">Katalog sadrži i neproverena mesta. Prikaz ne potvrđuje uređenost, pristup ni slobodna mesta; kontaktirajte kamp pre polaska.</p>
      <div class="camping-results"></div>`;
    const form = host.querySelector('form');
    const cityInput = form.elements.city, radiusInput = form.elements.radius;
    const arrival = form.elements.arrival, departure = form.elements.departure;
    const submit = form.querySelector('button');
    const status = host.querySelector('.camping-status');
    const results = host.querySelector('.camping-results');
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

    const setStatus = (message, error=false) => {status.textContent=message;status.classList.toggle('camping-error',error);};
    const invalidate = () => {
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
      line.setLatLngs([center,edge]);label.setLatLng(east(center,radius/2)).setContent(`${radius.toFixed(1)} km`);
      if(fit==='city') map.fitBounds(circle.getBounds(),{padding:[25,25],animate:false});
      else if(fit==='expand' && !map.getBounds().contains(circle.getBounds())) {
        map.fitBounds(circle.getBounds(),{padding:[25,25],maxZoom:map.getZoom(),animate:false});
      }
    };
    draw();
    handle.on('drag',()=>{
      radius=Math.round(Math.min(200,Math.max(1,circle.getLatLng().distanceTo(handle.getLatLng())/1000))*10)/10;
      radiusInput.value=String(radius);invalidate();draw();
    });
    handle.on('dragend',()=>draw('expand'));
    radiusInput.addEventListener('input',()=>{
      invalidate();
      if(radiusInput.validity.valid){radius=Number(radiusInput.value);draw('expand');}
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
      alive=false;startup.abort();controller?.abort();clearInterval(dateTimer);window.removeEventListener('focus',syncToday);
    }});
    departure.addEventListener('input',invalidate);
    form.addEventListener('submit',async event=>{
      event.preventDefault();syncToday();if(!current || !form.reportValidity())return;
      controller?.abort();controller=new AbortController();const version=++sequence;
      submit.disabled=true;markers.clearLayers();results.replaceChildren();setStatus('Tražimo kampove…');
      const request={city_id:current.id,radius_km:Number(radiusInput.value),arrival:arrival.value,departure:departure.value};
      try {
        const response=await fetch(`${backend.replace(/\/$/,'')}/camping/search`,{
          method:'POST',headers:{'Content-Type':'application/json'},credentials:'include',
          body:JSON.stringify(request),signal:controller.signal
        });
        const payload=await response.json();
        if(!response.ok)throw new Error(payload.error||'Pretraga nije uspela. Pokušajte ponovo.');
        if(!alive || version!==sequence)return;
        setStatus(payload.campsites.length?`Pronađeno mesta: ${payload.campsites.length}.`:'Nema kampova u izabranom krugu. Povećajte radijus ili izaberite drugi grad.');
        results.append(text('h3',`Rezultati: ${payload.city.name} · ${payload.radius_km} km`));
        for(const camp of payload.campsites){
          const name=camp.name||'Kamp bez naziva';
          const card=text('article','', 'camping-result');
          const heading=text('div','','camping-card-heading');
          heading.append(text('span','KAMP MESTO','camping-card-kind'));
          heading.append(text('span',`${camp.distance_km.toFixed(1)} km`,'camping-card-distance'));
          card.append(heading,text('h4',name));
          const location=[camp.city,camp.region].filter(Boolean).join(' · ');
          card.append(text('p',location||'Udaljenost od izabranog centra grada','camping-card-location'));
          if(camp.description)card.append(text('p',camp.description,'camping-card-description'));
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
          let website=null;
          try{const url=new URL(camp.website);if(['http:','https:'].includes(url.protocol) && !url.username && !url.password)website=url.href;}catch{}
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
          const actions=text('div','','camping-card-actions');
          if(website){
            const link=text('a','Otvori sajt ↗','camping-card-website');link.href=website;link.target='_blank';link.rel='noopener noreferrer';actions.append(link);
          }else card.append(text('p','Sajt nije naveden.','camping-card-muted'));
          const marker=L.circleMarker([camp.latitude,camp.longitude],{radius:7,color:'#174e79',fillOpacity:0.85}).addTo(markers);
          marker.bindPopup(text('span',name));
          const focus=text('button','Prikaži na mapi');focus.type='button';focus.addEventListener('click',()=>{map.panTo(marker.getLatLng());marker.openPopup();});actions.append(focus);card.append(actions);
          const sources=[...new Set(camp.source_urls||[camp.source_url])].filter(source=>typeof source==='string' && /^https:\/\/www\.openstreetmap\.org\/(node|way|relation)\/\d+$/.test(source));
          for(const [index,source] of sources.entries()){
            const link=text('a',sources.length>1?`OSM izvor ${index+1} ↗`:'Podaci: OpenStreetMap ↗','camping-card-source');
            link.href=source;link.target='_blank';link.rel='noopener noreferrer';card.append(link);
          }
          results.append(card);
        }
      } catch(error){if(alive && version===sequence && error.name!=='AbortError')setStatus(error.message||'Pretraga trenutno nije dostupna.',true);}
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
