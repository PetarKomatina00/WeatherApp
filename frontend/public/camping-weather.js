/* Automatic campsite forecasts. Display controls only read this search's results. */
(() => {
  'use strict';
  const zone = 'Europe/Belgrade';
  const element = (tag, value = '', className = '') => {
    const node = document.createElement(tag);
    node.textContent = value;
    if (className) node.className = className;
    return node;
  };
  const finite = value => typeof value === 'number' && Number.isFinite(value);
  const number = value => finite(value) ? new Intl.NumberFormat('sr-Latn-RS', {maximumFractionDigits: 1}).format(value) : '—';
  const dateLabel = (date, options) => new Date(`${date}T12:00:00Z`).toLocaleDateString('sr-Latn-RS', {timeZone: zone, ...options});
  const timeLabel = value => {
    const date = new Date(value);
    return Number.isNaN(date.getTime()) ? '—' : date.toLocaleTimeString('sr-Latn-RS', {timeZone: zone, hour: '2-digit', minute: '2-digit'});
  };
  const stayDates = request => {
    const result = [], end = new Date(`${request.departure}T00:00:00Z`);
    for (const day = new Date(`${request.arrival}T00:00:00Z`); day < end && result.length < 366; day.setUTCDate(day.getUTCDate() + 1)) result.push(day.toISOString().slice(0, 10));
    return result;
  };
  const hazards = slots => {
    let rain = false, snow = false, thunder = false;
    for (const slot of slots) {
      const ids = Array.isArray(slot.weather_ids) ? slot.weather_ids : [];
      rain ||= slot.rain_mm_3h > 0 || ids.some(id => (id >= 300 && id < 400) || (id >= 500 && id < 600) || [200, 201, 202, 230, 231, 232].includes(id));
      snow ||= slot.snow_mm_3h > 0 || ids.some(id => id >= 600 && id < 700);
      thunder ||= slot.thunderstorm === true || ids.some(id => id >= 200 && id < 300);
    }
    return {rain, snow, thunder};
  };
  const symbol = slots => {
    if (!slots.length) return '◷';
    const found = hazards(slots);
    if (found.thunder) return '⛈';
    if (found.snow) return '❄';
    if (found.rain) return '🌧';
    const ids = slots.flatMap(slot => Array.isArray(slot.weather_ids) ? slot.weather_ids : []);
    if (ids.length && ids.every(id => id === 800)) return '☀';
    return ids.includes(801) ? '⛅' : '☁';
  };
  const temperatures = slots => slots.map(slot => slot.temperature_c).filter(finite);
  const temperatureRange = slots => {
    const values = temperatures(slots);
    return values.length ? `${number(Math.min(...values))}° do ${number(Math.max(...values))}°` : '—';
  };
  const sum = (slots, key) => {
    const values = slots.map(slot => slot[key]).filter(finite);
    return values.length ? values.reduce((total, value) => total + value, 0) : null;
  };
  const max = (slots, key) => {
    const values = slots.map(slot => slot[key]).filter(finite);
    return values.length ? Math.max(...values) : null;
  };

  // Thresholds belong to the backend; these labels only present its decisions.
  const warningLabels = {
    thunderstorm: ['⛈', 'Grmljavina', ''], strong_wind: ['💨', 'Jak vetar', 'm/s'],
    strong_gust: ['💨', 'Jaki udari vetra', 'm/s'], heavy_rain: ['🌧', 'Obilnije padavine', 'mm / 3 h'],
    low_temperature: ['❄', 'Niska temperatura', '°C'], high_temperature: ['🌡', 'Visoka temperatura', '°C'],
    snow: ['🌨', 'Sneg ili susnežica', 'mm / 3 h']
  };

  window.createCampingWeather = ({backend, request, campsites, openDialog, closeDialog, isCurrent}) => {
    const dates = stayDates(request);
    const records = new Map(campsites.map(camp => [String(camp.id), {camp, status: 'queued', forecast: null, cards: [], retryAt: 0, message: ''}]));
    let stopped = false, started = false, active = 0, loginRequested = false, blockedUntil = 0, timer = null;
    const controllers = new Set();
    const current = () => !stopped && isCurrent();
    const toolbar = element('section', '', 'camping-weather-toolbar');
    toolbar.setAttribute('aria-label', 'Vremenska prognoza pronađenih kampova');
    const toolbarHeading = element('div');
    toolbarHeading.append(element('strong', 'Vreme tokom vašeg boravka'), element('p', 'Prognoza se automatski pribavlja za lokaciju svakog kampa.', 'camping-weather-hint'));
    const progress = element('p', '', 'camping-weather-progress');
    progress.setAttribute('role', 'status');
    const show = element('button', '☁ Vremenska prognoza', 'camping-weather-open');
    show.type = 'button';show.setAttribute('aria-label', 'Vremenska prognoza');show.setAttribute('aria-haspopup', 'dialog');
    toolbar.append(toolbarHeading, show, progress);
    let modal = null;
    let selectedId = records.keys().next().value;
    let selectedDate = dates[0];

    const actualDay = (record, date) => record.forecast?.days.find(day => day.date === date);
    const daySlots = (record, date) => {
      const day = actualDay(record, date);
      if (day?.status === 'unavailable' || !Array.isArray(day?.slots)) return [];
      return day.slots.filter(slot => {
        const timestamp = new Date(slot.timestamp);
        if (Number.isNaN(timestamp.getTime())) return false;
        const parts = new Intl.DateTimeFormat('en', {timeZone: zone, year: 'numeric', month: '2-digit', day: '2-digit'}).formatToParts(timestamp);
        const part = type => parts.find(value => value.type === type)?.value;
        return `${part('year')}-${part('month')}-${part('day')}` === date;
      });
    };
    const allSlots = record => dates.flatMap(date => daySlots(record, date));
    const dayWarnings = (record, date) => {
      const slots = daySlots(record, date), timestamps = new Set(slots.map(slot => new Date(slot.timestamp).getTime()));
      const warnings = actualDay(record, date)?.warnings;
      return Array.isArray(warnings) ? warnings.filter(warning => warning && Object.hasOwn(warningLabels, warning.code) && timestamps.has(new Date(warning.timestamp).getTime())) : [];
    };
    const coverage = record => {
      const available = dates.filter(date => daySlots(record, date).length > 0);
      const partial = available.filter(date => actualDay(record, date)?.status === 'partial');
      return {available: available.length, partial: partial.length, unavailable: dates.length - available.length};
    };
    const waitSeconds = record => Math.max(0, Math.ceil((Math.max(record.retryAt, blockedUntil) - Date.now()) / 1000));
    const stateText = record => {
      if (record.status === 'queued') return blockedUntil > Date.now() ? 'Pribavljanje prognoze čeka zbog ograničenja broja zahteva.' : 'Prognoza čeka na pribavljanje…';
      if (record.status === 'loading') return 'Učitavanje prognoze…';
      if (record.status === 'auth') return 'Prijavite se da biste pogledali prognozu.';
      if (record.status === 'error') return record.retryAt > Date.now() ? `Ograničen broj zahteva. Pokušajte ponovo za ${waitSeconds(record)} s.` : record.message;
      const result = coverage(record);
      if (!result.available) return 'Prognoza još nije dostupna za izabrani boravak.';
      return `Prognoza: ${result.available} od ${dates.length} dana${result.partial ? ` (${result.partial} delimično)` : ''}.${result.unavailable ? ` Za ${result.unavailable} dana prognoza još nije dostupna.` : ''}`;
    };
    const updateCard = record => {
      const slots = allSlots(record), found = hazards(slots);
      const warnings = [...new Map(dates.flatMap(date => dayWarnings(record, date)).map(warning => [warning.code, warning])).values()];
      const warningCodes = new Set(warnings.map(warning => warning.code));
      for (const area of record.cards) {
        area.replaceChildren();
        area.append(element('p', stateText(record), 'camping-weather-card-state'));
        area.classList.toggle('is-error', record.status === 'error');
        if (record.status === 'ready' && slots.length) {
          const badges = element('ul', '', 'camping-weather-badges');badges.setAttribute('aria-label', 'Pojave u dostupnim terminima boravka');
          for (const [key, label, warning] of [['rain', '🌧 Kiša', 'heavy_rain'], ['thunder', '⛈ Grmljavina', 'thunderstorm'], ['snow', '❄ Sneg', 'snow']]) if (found[key] && !warningCodes.has(warning)) badges.append(element('li', label, `camping-weather-${key}`));
          if (badges.childElementCount) area.append(badges, element('p', 'U dostupnom delu prognoze.', 'camping-weather-hint'));
          if (warnings.length) {
            const list = element('ul', '', 'camping-weather-warning-badges');list.setAttribute('aria-label', 'Upozorenja aplikacije');
            for (const warning of warnings) {const [icon, label] = warningLabels[warning.code];list.append(element('li', `${icon} ${label}`));}
            area.append(list, element('p', 'Procena aplikacije · samo dostupni termini.', 'camping-weather-hint'));
          }
        }
      }
    };
    const updateProgress = () => {
      const values = [...records.values()];
      const ready = values.filter(record => record.status === 'ready').length;
      const failed = values.filter(record => record.status === 'error').length;
      const pending = values.filter(record => ['queued', 'loading'].includes(record.status)).length;
      const completed = ready + failed;
      progress.dataset.completed = String(completed);progress.dataset.total = String(values.length);
      progress.textContent = loginRequested ? 'Prijavite se da biste nastavili.' : pending ? `Obrađeno: ${completed}/${values.length} · Prognoze: ${ready} pribavljeno · ${pending} u obradi${failed ? ` · ${failed} nedostupno` : ''}.` : `Obrađeno: ${completed}/${values.length} · Prognoze: ${ready} pribavljeno${failed ? ` · ${failed} trenutno nedostupno` : ''}.`;
    };

    const renderDetail = record => {
      const panel = modal.panel;panel.replaceChildren();
      if (record.status !== 'ready') {
        panel.className = 'camping-weather-panel is-empty';
        panel.append(element('span', record.status === 'error' ? '☁' : '◷', 'camping-weather-empty-icon'), element('h4', stateText(record)), element('p', 'Pretraga kampova i izabrani uslovi ostaju sačuvani.', 'camping-weather-hint'));
        return;
      }
      const slots = daySlots(record, selectedDate), day = actualDay(record, selectedDate);
      panel.className = `camping-weather-panel${slots.length ? '' : ' is-empty'}`;
      if (!slots.length) {
        panel.append(element('span', '◷', 'camping-weather-empty-icon'), element('h4', `${dateLabel(selectedDate, {day: 'numeric', month: 'long'})} · Prognoza još nije dostupna`), element('p', 'Ovaj dan nije pokriven trenutno dostupnim terminima. Proverite ponovo bliže datumu boravka.', 'camping-weather-hint'));
        return;
      }
      const header = element('div', '', 'camping-weather-detail-head');
      const title = element('div');
      title.append(element('p', dateLabel(selectedDate, {weekday: 'long', day: 'numeric', month: 'long'}), 'camping-eyebrow'), element('h4', record.camp.name || 'Kamp'), element('p', day.status === 'partial' ? 'Delimična prognoza — sažetak samo za dostupne termine.' : 'Sažetak za dostupne termine.', 'camping-weather-hint'));
      const hero = element('div', '', 'camping-weather-hero');
      const icon = element('span', symbol(slots));icon.setAttribute('aria-hidden', 'true');
      hero.append(icon, element('strong', `${temperatureRange(slots)} C`));header.append(title, hero);panel.append(header);
      const warnings = dayWarnings(record, selectedDate);
      if (warnings.length) {
        const section = element('section', '', 'camping-weather-alerts');
        section.setAttribute('aria-label', 'Upozorenja za izabrani dan');
        section.append(element('h5', 'Procena aplikacije'), element('p', 'Upozorenja obuhvataju samo dostupne termine prognoze.', 'camping-weather-hint'));
        const list = element('ul');
        for (const warning of warnings) {
          const [icon, label, unit] = warningLabels[warning.code];
          list.append(element('li', `${icon} ${label} · ${dateLabel(selectedDate, {day: 'numeric', month: 'long'})}, ${timeLabel(warning.timestamp)}${finite(warning.value) ? ` · ${number(warning.value)} ${unit}` : ''}`));
        }
        section.append(list);panel.append(section);
      }
      const metrics = element('dl', '', 'camping-weather-metrics');
      const probability = max(slots, 'precipitation_probability');
      for (const [label, value] of [['🌧 Kiša', `${number(sum(slots, 'rain_mm_3h'))} mm`], ['❄ Sneg', `${number(sum(slots, 'snow_mm_3h'))} mm`], ['Najveća verovatnoća padavina', `${finite(probability) ? Math.round(probability * 100) : '—'}%`], ['Najveća brzina vetra', `${number(max(slots, 'wind_m_s'))} m/s`]]) {
        const metric = element('div');metric.append(element('dt', label), element('dd', value));metrics.append(metric);
      }
      panel.append(metrics, element('h5', 'Prognoza po terminima · vreme Srbije', 'camping-weather-slots-title'));
      const intervals = element('ul', '', 'camping-weather-intervals');
      for (const slot of slots) {
        const item = element('li');
        item.append(element('time', timeLabel(slot.timestamp)), element('span', symbol([slot]), 'camping-weather-slot-icon'), element('strong', `${number(slot.temperature_c)} °C`), element('p', slot.description || 'Opis nije dostupan', 'camping-weather-slot-description'), element('small', `Kiša ${number(slot.rain_mm_3h)} mm · Sneg ${number(slot.snow_mm_3h)} mm / 3 h`), element('small', `Vetar ${number(slot.wind_m_s)} m/s · Padavine ${finite(slot.precipitation_probability) ? Math.round(slot.precipitation_probability * 100) : '—'}%`));
        if (hazards([slot]).thunder) item.append(element('small', '⛈ Grmljavina', 'camping-weather-thunder'));
        intervals.append(item);
      }
      panel.append(intervals);
    };
    const renderModal = record => {
      if (!modal || !record) return;
      const result = coverage(record);
      modal.coverage.textContent = record.status === 'ready' ? `Dostupno: ${result.available} od ${dates.length} dana boravka${result.partial ? ` · Delimično: ${result.partial}` : ''}.${result.unavailable ? ` Za ${result.unavailable} dana prognoza još nije dostupna.` : ''} Prognoza obuhvata do pet dana od trenutka upita, uz moguće delove šest kalendarskih datuma.` : stateText(record);
      const fetched = new Date(record.forecast?.fetched_at);
      modal.meta.textContent = record.forecast ? `${record.forecast.source || 'OpenWeather'} · Pribavljeno: ${Number.isNaN(fetched.getTime()) ? '—' : fetched.toLocaleString('sr-Latn-RS', {timeZone: zone})}` : 'OpenWeather · Intervali od tri sata';
      modal.retry.hidden = record.status !== 'error';
      modal.retry.disabled = waitSeconds(record) > 0;
      modal.retry.textContent = waitSeconds(record) ? `Pokušaj ponovo za ${waitSeconds(record)} s` : 'Pokušaj ponovo';
      for (const [date, button] of modal.days) {
        const slots = daySlots(record, date), actual = actualDay(record, date);
        button.setAttribute('aria-pressed', String(date === selectedDate));
        button.classList.toggle('is-selected', date === selectedDate);
        button.classList.toggle('is-unavailable', record.status === 'ready' && !slots.length);
        const warnings = dayWarnings(record, date);
        const note = record.status !== 'ready' ? 'Čeka se prognoza' : !slots.length ? 'Bez podataka' : actual.status === 'partial' ? 'Delimično' : 'Dostupno';
        button.querySelector('.camping-weather-day-icon').textContent = symbol(slots);
        button.querySelector('.camping-weather-day-temperature').textContent = temperatureRange(slots);
        button.querySelector('.camping-weather-day-note').textContent = note;
        button.querySelector('.camping-weather-day-warning').textContent = warnings.length ? '⚠ Upozorenja' : '';
        button.setAttribute('aria-label', `${dateLabel(date, {weekday: 'long', day: 'numeric', month: 'long'})}: ${note}${slots.length ? `, ${temperatureRange(slots)}` : ''}${warnings.length ? ', postoje upozorenja aplikacije' : ''}`);
      }
      renderDetail(record);
    };
    const notify = record => {
      if (!current()) return;
      updateCard(record);updateProgress();
      if (String(record.camp.id) === selectedId) renderModal(record);
    };
    const open = () => {
      if (!current() || !records.size) return;
      const content = element('div', '', 'camping-weather-view');
      const controls = element('div', '', 'camping-weather-controls');
      const label = element('label', 'Prognoza za izabrani kamp');
      const selector = element('select', '', 'camping-weather-camp');
      for (const [id, record] of records) {
        const option = element('option', record.camp.name || 'Kamp');option.value = id;selector.append(option);
      }
      selector.value = selectedId;label.append(selector);
      const meta = element('p', '', 'camping-weather-meta');controls.append(label, meta);
      const coverageBox = element('p', '', 'camping-weather-coverage');
      const retry = element('button', 'Pokušaj ponovo', 'camping-weather-retry');retry.type = 'button';retry.hidden = true;
      const strip = element('div', '', 'camping-weather-days');strip.setAttribute('role', 'group');strip.setAttribute('aria-label', 'Izaberite dan boravka');
      const dayButtons = new Map();
      for (const date of dates) {
        const button = element('button', '', 'camping-weather-day');button.type = 'button';button.dataset.date = date;
        const icon = element('span', '◷', 'camping-weather-day-icon');icon.setAttribute('aria-hidden', 'true');
        button.append(element('strong', dateLabel(date, {weekday: 'short', day: '2-digit', month: '2-digit'})), icon, element('span', '—', 'camping-weather-day-temperature'), element('span', '', 'camping-weather-day-note'), element('span', '', 'camping-weather-day-warning'));
        button.addEventListener('click', () => {selectedDate = date;renderModal(records.get(selectedId));});
        strip.append(button);dayButtons.set(date, button);
      }
      const panel = element('section', '', 'camping-weather-panel');panel.setAttribute('aria-label', 'Detalji izabranog dana');
      content.append(element('p', `${request.arrival} — ${request.departure} · ${dates.length} dana boravka · odlazak nije uključen`, 'camping-weather-hint'), controls, coverageBox, retry, element('p', 'Izaberite dan za detalje. Sivo označeni dani još nemaju dostupnu prognozu.', 'camping-weather-hint'), strip, panel, element('p', 'Prikaz prognoze nije potvrda bezbednosti, slobodnih mesta ili dostupnosti opreme.', 'camping-weather-footnote'));
      modal = {coverage: coverageBox, meta, retry, days: dayButtons, panel};
      selector.addEventListener('change', () => {selectedId = selector.value;renderModal(records.get(selectedId));});
      retry.addEventListener('click', () => {
        const record = records.get(selectedId);
        if (!current() || !record || record.status !== 'error' || waitSeconds(record)) return;
        record.status = 'queued';record.retryAt = 0;notify(record);pump();
      });
      renderModal(records.get(selectedId));
      openDialog('Vreme tokom vašeg boravka', content, show, 'Prognoza za lokaciju kampa');
    };
    show.addEventListener('click', open);

    const unauthorized = () => {
      if (loginRequested) return;
      loginRequested = true;
      for (const controller of controllers) controller.abort();
      for (const record of records.values()) if (['queued', 'loading'].includes(record.status)) {record.status = 'auth';notify(record);}
      if (timer) {clearInterval(timer);timer = null;}
      closeDialog();window.dispatchEvent(new Event('camping-login-required'));
    };
    const retryAfter = value => {
      if (!value) return 60;
      const seconds = /^\d+$/.test(value.trim()) ? Number(value) : (Date.parse(value) - Date.now()) / 1000;
      return Number.isFinite(seconds) ? Math.min(86400, Math.max(1, Math.ceil(seconds))) : 60;
    };
    const fetchForecast = async record => {
      const controller = new AbortController();controllers.add(controller);
      const timeout = setTimeout(() => controller.abort(), 25000);
      try {
        const response = await fetch(`${backend.replace(/\/$/, '')}/camping/forecast`, {method: 'POST', credentials: 'include', headers: {'Content-Type': 'application/json', 'X-Weather-Request': '1'}, body: JSON.stringify({campsite_id: record.camp.id, arrival: request.arrival, departure: request.departure}), signal: controller.signal});
        if (!current() || loginRequested) return;
        if (response.status === 401) {unauthorized();return;}
        if (response.status === 429) {
          record.status = 'error';record.message = 'Prognoza nije pribavljena zbog ograničenja broja zahteva. Pokušajte ponovo.';
          record.retryAt = Date.now() + retryAfter(response.headers.get('Retry-After')) * 1000;
          blockedUntil = Math.max(blockedUntil, record.retryAt);return;
        }
        if (!response.ok) throw new Error('Forecast unavailable');
        const forecast = await response.json();
        if (!current() || loginRequested) return;
        if (!forecast || !Array.isArray(forecast.days) || !forecast.days.length || String(forecast.campsite_id) !== String(record.camp.id)) throw new Error('Invalid forecast');
        const seen = new Set();
        for (const day of forecast.days) {
          if (!day || !dates.includes(day.date) || seen.has(day.date) || !['available', 'partial', 'unavailable'].includes(day.status) || !Array.isArray(day.slots) || day.slots.some(slot => !slot || typeof slot !== 'object')) throw new Error('Invalid forecast');
          seen.add(day.date);
        }
        record.forecast = forecast;record.status = 'ready';
      } catch (_) {
        if (current() && !loginRequested) {record.status = 'error';record.message = 'Prognoza trenutno nije dostupna. Pokušajte ponovo.';}
      } finally {
        clearTimeout(timeout);controllers.delete(controller);active--;
        if (current()) {notify(record);pump();}
      }
    };
    const pump = () => {
      if (!current() || loginRequested || Date.now() < blockedUntil) return;
      for (const record of records.values()) {
        if (active >= 3) break;
        if (record.status !== 'queued') continue;
        record.status = 'loading';active++;notify(record);void fetchForecast(record);
      }
    };
    return {
      toolbar,
      attach(camp, card) {
        const record = records.get(String(camp.id));if (!record) return;
        const area = element('div', '', 'camping-weather-card');record.cards.push(area);card.append(area);updateCard(record);
      },
      start() {
        if (started || !current()) return;
        started = true;updateProgress();pump();
        timer = setInterval(() => {
          if (!current()) {clearInterval(timer);timer = null;return;}
          if (!loginRequested) {
            for (const record of records.values()) if (record.status === 'error' && record.retryAt) updateCard(record);
            const selected = records.get(selectedId);
            if (modal && selected?.status === 'error') {modal.retry.disabled = waitSeconds(selected) > 0;modal.retry.textContent = waitSeconds(selected) ? `Pokušaj ponovo za ${waitSeconds(selected)} s` : 'Pokušaj ponovo';modal.coverage.textContent = stateText(selected);}
            pump();
          }
        }, 1000);
      },
      cancel() {
        stopped = true;for (const controller of controllers) controller.abort();controllers.clear();
        if (timer) clearInterval(timer);timer = null;modal = null;
      }
    };
  };
})();
