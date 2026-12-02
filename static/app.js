'use strict';
const $app = document.getElementById('app');
let TOKEN_OK = false;
let SETTINGS = {};
let CHARTS = {};

// ---------- helpers ----------
function h(tag, attrs, ...children) {
  const e = document.createElement(tag);
  if (attrs) for (const [k, v] of Object.entries(attrs)) {
    if (v == null) continue;
    if (k === 'class') e.className = v;
    else if (k.startsWith('on') && typeof v === 'function') e.addEventListener(k.slice(2), v);
    else if (k === 'value') e.value = v;
    else if (k === 'html') e.innerHTML = v;
    else e.setAttribute(k, v);
  }
  for (let c of children.flat(3)) {
    if (c == null || c === false) continue;
    e.appendChild(typeof c === 'object' ? c : document.createTextNode(String(c)));
  }
  return e;
}
async function api(path, opts = {}) {
  const r = await fetch('/api' + path, {
    method: opts.method || (opts.body ? 'POST' : 'GET'),
    headers: opts.body && !(opts.body instanceof FormData) ? { 'Content-Type': 'application/json' } : {},
    body: opts.body && !(opts.body instanceof FormData) ? JSON.stringify(opts.body) : opts.body,
    credentials: 'same-origin',
  });
  if (r.status === 401) { TOKEN_OK = false; route(); throw new Error('Не авторизован'); }
  let data = null;
  try { data = await r.json(); } catch (e) { }
  if (!r.ok) throw new Error((data && (data.error || data.message || (typeof data === 'string' ? data : ''))) || 'Ошибка сервера (' + r.status + ')');
  if (data && data.error) throw new Error(data.error);
  return data;
}
function toast(msg, isErr) {
  const t = h('div', { class: 'toast' + (isErr ? ' err' : '') }, msg);
  document.body.appendChild(t);
  setTimeout(() => t.remove(), isErr ? 6000 : 3000);
}
function modal(content, onClose) {
  const bg = h('div', { class: 'modal-bg', onclick: ev => { if (ev.target === bg) { bg.remove(); onClose && onClose(); } } });
  const m = h('div', { class: 'modal' + (content._wide ? ' wide' : '') }, content);
  bg.appendChild(m);
  document.body.appendChild(bg);
  return { close: () => { bg.remove(); onClose && onClose(); } };
}
const fmt = (n, d) => n == null ? '—' : Number(n).toLocaleString('ru-RU', { maximumFractionDigits: d == null ? 0 : d });
const money = n => n == null ? '—' : fmt(Math.round(n * 100) / 100);
const pctCls = p => {
  if (p == null) return 'muted';
  const g = parseFloat(SETTINGS.plan_green || 100), y = parseFloat(SETTINGS.plan_yellow || 70);
  return p >= g ? 'pos' : p >= y ? 'warn' : 'neg';
};
const statBadge = s => {
  const cls = { Potential: 'b-potential', Bronze: 'b-bronze', Silver: 'b-silver', Gold: 'b-gold' }[s] || 'b-gray';
  return h('span', { class: 'badge ' + cls }, s || '—');
};
const MONTHS = ['Январь','Февраль','Март','Апрель','Май','Июнь','Июль','Август','Сентябрь','Октябрь','Ноябрь','Декабрь'];
const TASK_STATUSES = [['new','Новая'],['work','В работе'],['awaiting','Ожидаю ответа партнёра'],['check','Требует проверки'],['done','Выполнена'],['canceled','Отменена']];
const taskStatusBadge = s => {
  const t = TASK_STATUSES.find(x => x[0] === s) || [s, s];
  const cls = { done: 'b-silver', canceled: 'b-gray', check: 'b-gold', awaiting: 'b-potential', work: 'b-bronze' }[s] || 'b-gray';
  return h('span', { class: 'badge ' + cls }, t[1]);
};
function years() {
  const y = new Date().getFullYear();
  const out = [];
  for (let i = y + 1; i >= y - 4; i--) out.push(i);
  return out;
}
function savedFilters() { try { return JSON.parse(localStorage.getItem('rh_filters') || '{}'); } catch (e) { return {}; } }
function saveFilter(k, v) { const f = savedFilters(); f[k] = v; localStorage.setItem('rh_filters', JSON.stringify(f)); }
function getFilter(k, d) { const f = savedFilters(); return f[k] !== undefined ? f[k] : d; }
function sel(options, value, onchange) {
  const s = h('select', { onchange: e => onchange(e.target.value) });
  for (const [v, label] of options) s.appendChild(h('option', { value: v, ...(String(v) === String(value) ? { selected: 'selected' } : {}) }, label));
  return s;
}
function yearSel(value, onchange) { return sel(years().map(y => [y, y]), value, onchange); }
function chart(id, cfg) {
  if (!window.Chart) return;
  if (CHARTS[id]) { CHARTS[id].destroy(); delete CHARTS[id]; }
  const cv = document.getElementById(id);
  if (!cv) return;
  CHARTS[id] = new Chart(cv, cfg);
}
const RED = '#b71c1c', RED2 = '#e57373', GRAY = '#9e9e9e', GREEN = '#1a7f37', YELLOW = '#e6a817';
function dl(name, url) { const a = document.createElement('a'); a.href = url; a.download = ''; document.body.appendChild(a); a.click(); a.remove(); }
function exportUrl(kind, year) { return `/api/export/${kind}?year=${year}`; }

// ---------- shell ----------
const NAV = [
  ['', 'Главная'], ['partners', 'Партнёрская сеть'], ['funnel', 'Воронка партнёров'],
  ['plans', 'Показатели и планы'], ['finance', 'Финансы'], ['analytics', 'Аналитика отдела'],
  ['tasks', 'Задачи и напоминания'], ['reports', 'Отчёты'], ['import', 'Импорт Excel'], ['settings', 'Настройки'],
];
function shell(contentFn) {
  $app.innerHTML = '';
  const side = h('div', { class: 'sidebar' },
    h('div', { class: 'logo' }, 'Resto', h('span', {}, 'Hub'), ' Partner'),
    ...NAV.map(([routePath, label]) => {
      const active = '#' + routePath === (location.hash || '#') || (routePath === '' && (location.hash === '' || location.hash === '#'));
      return h('a', { href: '#' + routePath, class: active ? 'active' : '' }, label);
    }),
    h('a', { href: '#', onclick: async () => { await api('/logout', { method: 'POST' }); TOKEN_OK = false; route(); } }, 'Выход'),
  );
  const main = h('div', { class: 'main' });
  $app.appendChild(side); $app.appendChild(main);
  contentFn(main);
}
async function loadSettings() { SETTINGS = await api('/settings'); }

// ---------- login ----------
function showLogin(main) {
  $app.innerHTML = '';
  const u = h('input', { placeholder: 'Логин', value: 'admin' });
  const p = h('input', { placeholder: 'Пароль', type: 'password' });
  const err = h('div');
  const submit = async () => {
    try {
      await api('/login', { body: { username: u.value, password: p.value } });
      TOKEN_OK = true; location.hash = ''; route();
    } catch (e) { err.replaceChildren(h('div', { class: 'err-box' }, e.message)); }
  };
  p.addEventListener('keydown', e => e.key === 'Enter' && submit());
  $app.appendChild(h('div', { class: 'login-wrap' },
    h('div', { class: 'login' },
      h('h1', {}, 'Resto', h('span', { style: 'color:var(--accent)' }, 'Hub')),
      h('div', { class: 'muted small', style: 'text-align:center;margin-bottom:14px' }, 'Partner Dashboard'),
      err, u, p,
      h('button', { class: 'btn primary', style: 'width:100%', onclick: submit }, 'Войти'))));
}

// ---------- dashboard ----------
async function pageDashboard(main) {
  const year = getFilter('year', new Date().getFullYear());
  const fMonth = getFilter('dmonth', ''), fRegion = getFilter('dregion', ''), fStatus = getFilter('dstatus', '');
  const partnersAll = await api('/partners?year=' + year);
  const regions = [...new Set(partnersAll.map(p => p.region).filter(Boolean))].sort();
  const sts = await api('/statuses');
  const d = await api('/dashboard?year=' + year + '&month=' + fMonth + '&region=' + encodeURIComponent(fRegion) + '&status=' + encodeURIComponent(fStatus));
  main.appendChild(h('h1', {}, 'Главная — Dashboard'));
  main.appendChild(h('div', { class: 'filters' },
    h('b', {}, 'Год:'), yearSel(year, v => { saveFilter('year', +v); route(); }),
    sel([['', 'Все месяцы'], ...MONTHS.map((m, i) => [i + 1, m])], fMonth, v => { saveFilter('dmonth', v); route(); }),
    sel([['', 'Все регионы'], ...regions.map(r => [r, r])], fRegion, v => { saveFilter('dregion', v); route(); }),
    sel([['', 'Все статусы'], ...sts.map(s => [s.name, s.name])], fStatus, v => { saveFilter('dstatus', v); route(); })));

  const net = d.network, cli = d.clients, fin = d.finance, pl = d.plans, ct = d.control;
  main.appendChild(h('h2', {}, 'Партнёрская сеть'));
  main.appendChild(h('div', { class: 'grid g4' },
    kpi('Всего субдилеров', fmt(net.total)),
    kpi('Действующих (с продажами в году)', fmt(net.active)),
    kpi('Потенциальных (Potential)', fmt(net.potential)),
    kpi('Распределение по статусам', net.statuses.map(s => `${s.name}: ${fmt(s.cnt)}`).join(' · '))));

  main.appendChild(h('h2', {}, 'Клиенты'));
  main.appendChild(h('div', { class: 'grid g4' },
    kpi('Новых клиентов за год', fmt(cli.new_year)),
    kpi('За квартал', fmt(cli.new_quarter)),
    kpi('За текущий месяц', fmt(cli.new_month)),
    kpi('Активных клиентов (сумма)', fmt(cli.active))));

  main.appendChild(h('h2', {}, 'Финансы партнёрского отдела за год'));
  main.appendChild(h('div', { class: 'grid g4' },
    kpi('Оборот сети', money(fin.turnover) + ' ₽'),
    kpi('Доход $МД', money(fin.income) + ' ₽'),
    kpi('НДС', money(fin.vat) + ' ₽'),
    kpi('УСН', money(fin.usn) + ' ₽'),
    kpi('ФОТ', money(fin.fot) + ' ₽'),
    kpi('Доп. расходы', money(fin.extra) + ' ₽'),
    kpi('Прибыль', money(fin.profit) + ' ₽'),
    kpi('Рентабельность', fin.roi == null ? '—' : fmt(fin.roi, 1) + ' %')));

  main.appendChild(h('h2', {}, 'Выполнение планов'));
  main.appendChild(h('div', { class: 'grid g3' },
    planKpi('Новые клиенты', pl.clients_fact, pl.clients_plan),
    planKpi('Оборот', pl.turnover_fact, pl.turnover_plan),
    planKpi('Доход $МД', pl.income_fact, pl.income_plan)));

  main.appendChild(h('h2', {}, 'Контроль'));
  main.appendChild(h('div', { class: 'alertrow' },
    chip('Просроченные задачи', ct.overdue_tasks.length, '#tasks'),
    chip('Партнёры без продаж (>60 дней)', ct.no_sales.length, '#partners'),
    chip('Низкое выполнение плана', ct.low_plan.length, '#plans'),
    chip('Сертификаты истекают', ct.certs, '#partners')));
  if (ct.overdue_tasks.length || ct.cert_warning.length || ct.low_plan.length) {
    const rows = [
      ...ct.overdue_tasks.slice(0, 8).map(t => ['Задача', h('span', {}, t.title + ' — ' + (t.company || '') + ' (срок ' + t.due_partner + ')')]),
      ...ct.cert_warning.slice(0, 8).map(c => ['Сертификат', h('span', { class: 'link', onclick: () => location.hash = 'partner/' + c.id }, c.company + ' — до ' + c.cert_expiry)]),
      ...ct.low_plan.slice(0, 8).map(l => ['Низкий план', h('span', { class: 'link', onclick: () => location.hash = 'partner/' + l.id }, `${l.company} — ${fmt(l.pct, 1)}%`)]),
    ];
    main.appendChild(h('div', { class: 'card' }, ...rows.map(([a, b]) => h('div', {}, h('span', { class: 'muted small' }, a + ': '), b))));
  }

  main.appendChild(h('h2', {}, 'Графики'));
  const fs = d.finance_series;
  main.appendChild(h('div', { class: 'grid g2' },
    h('div', { class: 'chartbox' }, h('canvas', { id: 'ch_income' })),
    h('div', { class: 'chartbox' }, h('canvas', { id: 'ch_turnover' })),
    h('div', { class: 'chartbox' }, h('canvas', { id: 'ch_clients' })),
    h('div', { class: 'chartbox' }, h('canvas', { id: 'ch_statuses' })),
    h('div', { class: 'chartbox' }, h('canvas', { id: 'ch_profit' })),
    h('div', { class: 'chartbox' }, h('canvas', { id: 'ch_yoy' }))));
  const line = (id, label, data, color) => chart(id, { type: 'line', data: { labels: MONTHS, datasets: [{ label, data, borderColor: color, backgroundColor: color + '22', fill: true, tension: .3 }] }, options: { plugins: { legend: { display: false } }, maintainAspectRatio: false } });
  line('ch_income', 'Доход $МД', fs.income, RED);
  line('ch_turnover', 'Оборот', fs.turnover, RED2);
  line('ch_clients', 'Новые клиенты', d.clients.monthly, GREEN);
  chart('ch_statuses', { type: 'doughnut', data: { labels: net.statuses.map(s => s.name), datasets: [{ data: net.statuses.map(s => s.cnt), backgroundColor: [GRAY, '#a1780a', '#78909c', '#e6a817', '#b71c1c'] }] }, options: { maintainAspectRatio: false } });
  chart('ch_profit', { type: 'bar', data: { labels: MONTHS, datasets: [{ label: 'Прибыль', data: fs.profit, backgroundColor: GREEN }, { label: 'Расходы', data: fs.expenses, backgroundColor: GRAY }] }, options: { maintainAspectRatio: false } });
  chart('ch_yoy', { type: 'line', data: { labels: MONTHS, datasets: [{ label: year + ' доход', data: fs.income, borderColor: RED }, { label: 'Прошлый год', data: fs.income_prev_year, borderColor: GRAY, borderDash: [6, 4] }] }, options: { maintainAspectRatio: false } });
}
function kpi(t, v, s) { return h('div', { class: 'kpi' }, h('div', { class: 't' }, t), h('div', { class: 'v' }, v), s && h('div', { class: 's' }, s)); }
function planKpi(t, fact, plan) {
  const p = plan > 0 ? Math.round(fact / plan * 1000) / 10 : null;
  return h('div', { class: 'kpi' },
    h('div', { class: 't' }, t),
    h('div', { class: 'v ' + (p == null ? '' : pctCls(p)) }, p == null ? '—' : fmt(p, 1) + ' %'),
    h('div', { class: 's' }, `Факт ${money(fact)} / План ${money(plan)}`),
    h('div', { class: 'bar', style: 'margin-top:6px' }, h('i', { style: `width:${Math.min(100, p || 0)}%;background:${p == null ? '#ddd' : p >= 100 ? 'var(--green)' : p >= 70 ? 'var(--yellow)' : 'var(--red)'}` })));
}
function chip(t, n, href) { return h('div', { class: 'alertchip', onclick: () => location.hash = href.slice(1) }, t, ' ', h('b', {}, n)); }

// ---------- partners registry ----------
async function pagePartners(main) {
  const year = getFilter('year', new Date().getFullYear());
  main.appendChild(h('h1', {}, 'Партнёрская сеть'));
  const sts = await api('/statuses');
  const COLS = [
    ['id', 'ID', r => fmt(r.id), true],
    ['company', 'Компания', r => h('span', { class: 'link', onclick: () => location.hash = 'partner/' + r.id }, r.company), false],
    ['city', 'Город', r => r.city || '', false],
    ['region', 'Регион', r => r.region || '', false],
    ['status_name', 'Статус', r => statBadge(r.status_name), false],
    ['cert_expiry', 'Сертификат до', r => h('span', { class: certCls(r.cert_expiry) }, r.cert_expiry || '—'), false],
    ['plan_new_clients', 'План', r => fmt(r.plan_new_clients), true],
    ['fact_new_clients', 'Факт', r => fmt(r.fact_new_clients), true],
    ['plan_pct', 'Выполн.', r => (r.plan_new_clients > 0 ? h('span', { class: pctCls(r.plan_pct) }, fmt(r.plan_pct, 1) + '%') : '—'), true],
    ['md_income_year', 'Доход $МД', r => money(r.md_income_year), true],
    ['overdue_tasks', 'Просроч. задач', r => h('span', { class: r.overdue_tasks > 0 ? 'neg' : '' }, fmt(r.overdue_tasks)), true],
  ];
  let sortKey = getFilter('psort', 'company'), sortDir = getFilter('psortdir', 1);
  let hidden = savedFilters().phidden || [];
  let rows = [], regionOpts = [''];
  const host = h('div');
  const flt = h('div', { class: 'filters' },
    h('input', { placeholder: 'Поиск по названию…', value: getFilter('pq', ''), oninput: debounce(e => { saveFilter('pq', e.target.value); reload(); }) }),
    sel([['', 'Все статусы'], ...sts.map(x => [x.name, x.name])], getFilter('pst', ''), v => { saveFilter('pst', v); reload(); }),
    h('select', { onchange: e => { saveFilter('prg', e.target.value); reload(); } }, h('option', { value: '' }, 'Все регионы')),
    yearSel(year, v => { saveFilter('year', +v); reload(); }),
    h('span', { style: 'flex:1' }),
    h('button', { class: 'btn small', onclick: ev => toggleCols(ev.currentTarget) }, 'Колонки ▾'),
    h('button', { class: 'btn primary', onclick: () => partnerForm(null, reload) }, '+ Новый субдилер'),
    h('button', { class: 'btn', onclick: () => dl('', exportUrl('partners', year)) }, 'Экспорт в Excel'));
  main.appendChild(flt);
  main.appendChild(host);
  const regionSel = flt.children[2];
  function certCls(exp) {
    if (!exp) return 'muted';
    const days = (new Date(exp) - new Date()) / 86400000;
    return days < 0 ? 'neg' : days < 30 ? 'warn' : 'pos';
  }
  function toggleCols(btn) {
    const old = document.getElementById('colmenu');
    if (old) { old.remove(); return; }
    const menu = h('div', { id: 'colmenu', class: 'card', style: 'position:absolute;z-index:40;min-width:180px' });
    for (const [k, label] of COLS) {
      const cb = h('input', { type: 'checkbox' });
      cb.checked = !hidden.includes(k);
      cb.addEventListener('change', () => {
        hidden = COLS.filter(c => (c[0] === k ? !cb.checked : hidden.includes(c[0]))).map(c => c[0]);
        const f = savedFilters(); f.phidden = hidden; localStorage.setItem('rh_filters', JSON.stringify(f));
        renderTable();
      });
      menu.appendChild(h('label', { style: 'display:block;font-weight:400' }, cb, ' ', label));
    }
    menu.appendChild(h('label', { style: 'display:block;font-weight:400' }, (() => {
      const cb = h('input', { type: 'checkbox' }); cb.checked = true;
      cb.addEventListener('change', () => { if (cb.checked) { hidden = []; const f2 = savedFilters(); f2.phidden = hidden; localStorage.setItem('rh_filters', JSON.stringify(f2)); renderTable(); } });
      return cb;
    })(), ' Показать все'));
    const r = btn.getBoundingClientRect();
    menu.style.left = r.left + 'px'; menu.style.top = (r.bottom + window.scrollY + 4) + 'px';
    document.body.appendChild(menu);
    setTimeout(() => document.addEventListener('click', function close(ev) {
      if (!menu.contains(ev.target) && ev.target !== btn) { menu.remove(); document.removeEventListener('click', close); }
    }), 0);
  }
  function renderTable() {
    const cols = COLS.filter(c => !hidden.includes(c[0]));
    const sorted = [...rows].sort((a, b) => {
      const va = a[sortKey], vb = b[sortKey];
      const na = parseFloat(va), nb = parseFloat(vb);
      const cmp = (!isNaN(na) && !isNaN(nb)) ? (na - nb) : String(va ?? '').localeCompare(String(vb ?? ''), 'ru');
      return cmp * sortDir;
    });
    host.innerHTML = '';
    host.appendChild(h('div', { class: 'tbl-scroll' }, h('table', {},
      h('tr', {}, ...cols.map(([k, label]) => h('th', { style: 'cursor:pointer', title: 'Сортировка', onclick: () => { if (sortKey === k) sortDir = -sortDir; else { sortKey = k; sortDir = 1; } saveFilter('psort', k); saveFilter('psortdir', sortDir); renderTable(); } },
        label, sortKey === k ? (sortDir === 1 ? ' ▲' : ' ▼') : '')), h('th', {}, 'Действия')),
      ...sorted.map(r => h('tr', {},
        ...cols.map(([k, label, render, num]) => h('td', { class: num ? 'num' : '' }, render(r))),
        h('td', {},
          h('button', { class: 'btn small', onclick: () => partnerForm(r, renderTable) }, 'Ред.'), ' ',
          h('button', { class: 'btn small danger', onclick: async () => { if (confirm('Архивировать партнёра? История показателей сохранится.')) { await api(`/partners/${r.id}/archive`, { body: { archived: 1 } }); reload(); } } }, 'Архив')))),
    )));
    host.appendChild(h('div', { class: 'muted small', style: 'margin-top:8px' }, `Найдено: ${rows.length}`));
  }
  async function reload() {
    const q = new URLSearchParams({ year, q: savedFilters().pq || '', status: savedFilters().pst || '', region: savedFilters().prg || '' });
    rows = await api('/partners?' + q);
    if (!regionSel._filled) {
      for (const reg of [...new Set(rows.map(r => r.region).filter(Boolean))].sort()) {
        const o = h('option', { value: reg }, reg); if (reg === savedFilters().prg) o.selected = true; regionSel.appendChild(o);
      }
      regionSel._filled = true;
    }
    renderTable();
  }
  await reload();
}
function debounce(fn, ms = 350) { let t; return (...a) => { clearTimeout(t); t = setTimeout(() => fn(...a), ms); }; }

async function partnerForm(p, done) {
  const sts = await api('/statuses');
  const fields = {
    company: h('input', { value: p?.company || '', placeholder: 'Название компании *' }),
    city: h('input', { value: p?.city || '' }), region: h('input', { value: p?.region || '' }),
    contact_person: h('input', { value: p?.contact_person || '' }), phone: h('input', { value: p?.phone || '' }),
    email: h('input', { value: p?.email || '' }), manager: h('input', { value: p?.manager || '' }),
    contract_date: h('input', { type: 'date', value: p?.contract_date || '' }),
    start_date: h('input', { type: 'date', value: p?.start_date || '' }),
    status_id: sel([['0', '—'], ...sts.map(s => [s.id, s.name])], p?.status_id || 0),
    target_status_id: sel([['0', '—'], ...sts.map(s => [s.id, s.name])], p?.target_status_id || 0),
    cert_expiry: h('input', { type: 'date', value: p?.cert_expiry || '' }),
    plan_new_clients: h('input', { type: 'number', class: 'num', value: p?.plan_new_clients || '' }),
    comment: h('textarea', { rows: 2 }, p?.comment || ''),
  };
  if (p) {
    fields.status_comment = h('input', { placeholder: 'Комментарий к смене статуса' });
    fields.status_reason = h('input', { placeholder: 'Причина перехода' });
  }
  const form = h('div', { class: 'form' }, ...Object.entries({
    company: 'Компания *', city: 'Город', region: 'Регион', contact_person: 'Контактное лицо',
    phone: 'Телефон', email: 'Email', manager: 'Ответственный', contract_date: 'Дата договора',
    start_date: 'Дата начала работы', status_id: 'Статус', target_status_id: 'Целевой статус',
    cert_expiry: 'Сертификат действует до', plan_new_clients: 'План новых клиентов (год)',
    status_comment: 'Комментарий статуса', status_reason: 'Причина перехода', comment: 'Комментарий',
  }).map(([k, label]) => h('div', { class: k === 'comment' ? 'f full' : 'f' }, h('label', {}, label), fields[k])));
  const m = modal(h('div', {},
    h('h2', { style: 'margin:0 0 12px' }, p ? 'Редактирование: ' + p.company : 'Новый субдилер'), form,
    h('div', { style: 'margin-top:14px;text-align:right' },
      h('button', { class: 'btn', onclick: () => m.close() }, 'Отмена'), ' ',
      h('button', { class: 'btn primary', onclick: async () => {
        const body = {};
        for (const [k, el] of Object.entries(fields)) body[k] = el.value;
        body.plan_new_clients = parseFloat(body.plan_new_clients) || 0;
        try {
          if (p) await api('/partners/' + p.id, { method: 'PUT', body });
          else await api('/partners', { body });
          m.close(); toast('Сохранено'); done && done();
        } catch (e) { toast(e.message, true); }
      } }, 'Сохранить'))));
}

// ---------- partner card ----------
async function pagePartner(main, id) {
  const year = getFilter('year', new Date().getFullYear());
  const d = await api('/partners/' + id + '?year=' + year);
  const p = d.partner;
  main.appendChild(h('div', { style: 'display:flex;align-items:center;gap:12px;margin-bottom:12px' },
    h('button', { class: 'btn small', onclick: () => location.hash = 'partners' }, '← Назад'),
    h('h1', { style: 'margin:0' }, p.company, ' ', statBadge(p.status_name), p.archived ? h('span', { class: 'badge b-gray' }, 'архив') : null)));
  const tabs = h('div', { class: 'tabs' });
  const host = h('div');
  main.appendChild(tabs); main.appendChild(host);
  const TABS = [['general', 'Общая информация'], ['metrics', 'Показатели'], ['plans', 'Планы'], ['finance', 'Финансы'], ['cert', 'Обучение и сертификация'], ['tasks', 'Задачи'], ['history', 'История']];
  let cur = 'general';
  function renderTabs() {
    tabs.innerHTML = '';
    for (const [k, label] of TABS) tabs.appendChild(h('div', { class: cur === k ? 'active' : '', onclick: () => { cur = k; renderTabs(); draw(); } }, label));
  }
  async function draw() {
    host.innerHTML = '<div class="muted">Загрузка…</div>';
    try { await ({ general, metrics, plans, finance, cert, tasks, history })[cur](); } catch (e) { host.innerHTML = ''; host.appendChild(h('div', { class: 'err-box' }, e.message)); }
  }
  function kvTable(pairs) { return h('div', { class: 'card kv' }, ...pairs.flatMap(([a, b]) => [h('b', { class: 'muted small' }, a), b])); }
  async function general() {
    host.innerHTML = '';
    host.appendChild(kvTable([
      ['Город', p.city || '—'], ['Регион', p.region || '—'], ['Контактное лицо', p.contact_person || '—'],
      ['Телефон', p.phone || '—'], ['Email', p.email || '—'], ['Ответственный', p.manager || '—'],
      ['Дата договора', p.contract_date || '—'], ['Дата начала работы', p.start_date || '—'],
      ['Текущий статус', (p.status_name || '—') + ' (с ' + (p.status_date || '—') + ')'],
      ['Целевой статус', p.target_status_name || '—'],
      ['Последнее взаимодействие', (await api('/tasks?partner_id=' + id))[0]?.created_at || p.updated_at || '—'],
      ['Сертификат', p.cert_expiry ? 'до ' + p.cert_expiry : '—'],
      ['Комментарий', p.comment || '—'],
    ]));
    const openTasks = d.tasks.filter(t => !['done', 'canceled'].includes(t.status));
    host.appendChild(h('h2', {}, 'Открытые задачи'));
    host.appendChild(h('div', { class: 'card' }, openTasks.length ? h('table', {},
      ...openTasks.map(t => h('tr', {}, h('td', {}, t.title), h('td', {}, taskStatusBadge(t.status)), h('td', {}, 'срок: ' + (t.due_partner || '—'))))) : h('span', { class: 'muted' }, 'Нет открытых задач')));
    host.appendChild(h('div', { style: 'margin-top:10px' }, h('button', { class: 'btn', onclick: () => partnerForm(p, () => draw()) }, 'Редактировать карточку')));
  }
  async function metrics() {
    host.innerHTML = '';
    const ms = await api(`/partners/${id}/metrics?year=${year}`);
    const byYm = Object.fromEntries(ms.map(m => [m.ym, m]));
    const inputs = {};
    const tbl = h('table', {},
      h('tr', {}, h('th', {}, 'Месяц'), ...['Новые клиенты','Активные клиенты','Лицензии','Оборот','Доход $МД','Причина корректировки'].map(x => h('th', {}, x))));
    const totRow = [0, 0, 0, 0, 0];
    for (let mth = 1; mth <= 12; mth++) {
      const ym = `${year}-${String(mth).padStart(2, '0')}`;
      const row = byYm[ym] || {};
      const tds = [];
      ['new_clients', 'active_clients', 'licenses', 'turnover', 'md_income'].forEach((k, i) => {
        const inp = h('input', { type: 'number', class: 'num', step: 'any', value: row[k] != null && row[k] !== 0 || byYm[ym] ? row[k] || 0 : '' });
        inputs[ym + ':' + k] = inp;
        totRow[i] += parseFloat(inp.value) || 0;
        tds.push(h('td', {}, inp));
      });
      const reason = h('input', { value: row.correction_reason || '', placeholder: '' });
      inputs[ym + ':reason'] = reason;
      tbl.appendChild(h('tr', {}, h('td', {}, MONTHS[mth - 1]), ...tds, h('td', {}, reason)));
    }
    tbl.appendChild(h('tr', { style: 'font-weight:600;background:#fafafa' }, h('td', {}, 'Итого за год'),
      ...totRow.map(v => h('td', { class: 'num' }, fmt(v, 2))), h('td', {})));
    host.appendChild(h('div', { class: 'tbl-scroll' }, tbl));
    const fact = totRow[0];
    const monthsWithData = Object.values(byYm).filter(r => parseFloat(r.new_clients) > 0 || parseFloat(r.md_income) > 0).length || 0;
    const monthsElapsed = year === new Date().getFullYear() ? new Date().getMonth() + 1 : 12;
    const forecast = monthsElapsed > 0 ? fact / monthsElapsed * 12 : 0;
    const plan = await api('/partners/' + id).then(x => (x.plans || []).find(pl => pl.period == year && pl.metric === 'new_clients'));
    host.appendChild(h('div', { class: 'card', style: 'margin-top:10px' },
      kpi('Факт новых клиентов', fmt(fact)), ' ',
      kpi('Среднемесячно', monthsElapsed ? fmt(fact / monthsElapsed, 1) : '—'), ' ',
      kpi('Прогноз на конец года (run-rate)', fmt(forecast, 1)), ' ',
      plan && kpi('Годовой план', fmt(plan.value) + '  →  прогноз ' + fmt(forecast / plan.value * 100, 1) + '% плана')));
    host.appendChild(h('div', { style: 'margin-top:10px' },
      h('button', { class: 'btn primary', onclick: async () => {
        const rows = [];
        for (let mth = 1; mth <= 12; mth++) {
          const ym = `${year}-${String(mth).padStart(2, '0')}`;
          const g = k => (parseFloat(inputs[ym + ':' + k]?.value) || 0);
          const any = ['new_clients', 'active_clients', 'licenses', 'turnover', 'md_income'].some(k => inputs[ym + ':' + k]?.value !== '') || inputs[ym + ':reason']?.value;
          if (!any) continue;
          rows.push({ ym, new_clients: g('new_clients'), active_clients: g('active_clients'), licenses: g('licenses'), turnover: g('turnover'), md_income: g('md_income'), correction_reason: inputs[ym + ':reason'].value });
        }
        try { await api(`/partners/${id}/metrics`, { body: { rows } }); toast('Показатели сохранены'); draw(); } catch (e) { toast(e.message, true); }
      } }, 'Сохранить показатели')));
  }
  async function plans() {
    host.innerHTML = '';
    const d2 = await api('/partners/' + id);
    const plans = (d2.plans || []);
    const get = (period, metric) => plans.find(x => x.period === period && x.metric === metric)?.value ?? '';
    const METRICS = [['new_clients', 'Новые клиенты'], ['licenses', 'Лицензии'], ['turnover', 'Оборот'], ['md_income', 'Доход $МД']];
    const items = {};
    const form = h('div', { class: 'form' },
      h('div', { class: 'f' }, h('label', {}, 'Год'), yearSel(year, v => { saveFilter('year', +v); route(); })),
      ...METRICS.map(([k, label]) => {
        const inp = h('input', { type: 'number', class: 'num', value: get(String(year), k) });
        items['y:' + k] = inp;
        return h('div', { class: 'f' }, h('label', {}, 'План на год: ' + label), inp);
      }));
    host.appendChild(h('div', { class: 'card' }, h('h3', { style: 'margin:0 0 8px' }, 'Годовые планы'), form));
    const qForm = h('div', { class: 'form' });
    for (let q = 1; q <= 4; q++) {
      const inp = h('input', { type: 'number', class: 'num', value: get(year + '-Q' + q, 'new_clients') });
      items['q' + q] = inp;
      qForm.appendChild(h('div', { class: 'f' }, h('label', {}, 'Квартал ' + q + ' (новые клиенты)'), inp));
    }
    host.appendChild(h('div', { class: 'card' }, h('h3', { style: 'margin:0 0 8px' }, 'Квартальные планы — новые клиенты'), qForm,
      h('div', { style: 'margin-top:12px' }, h('button', { class: 'btn primary', onclick: async () => {
        const its = [];
        for (const [k, el] of Object.entries(items)) {
          const v = parseFloat(el.value);
          if (isNaN(v)) continue;
          if (k.startsWith('y:')) its.push({ period: String(year), metric: k.slice(2), value: v });
          else its.push({ period: year + '-Q' + k.slice(1), metric: 'new_clients', value: v });
        }
        try { await api(`/partners/${id}/plans`, { method: 'PUT', body: { items: its } }); toast('Планы сохранены'); draw(); } catch (e) { toast(e.message, true); }
      } }, 'Сохранить планы'))));
    const factY = d2.metrics.reduce((s, m) => s + (parseFloat(m.new_clients) || 0), 0);
    const planY = parseFloat(get(String(year), 'new_clients')) || 0;
    if (planY > 0) host.appendChild(h('div', { class: 'card' }, planKpi('Выполнение годового плана (новые клиенты)', factY, planY)));
  }
  async function finance() {
    host.innerHTML = '';
    const fs = await api('/finance/summary?year=' + year);
    const mine = (fs.by_partner || []).find(x => x.id == id);
    const total = (fs.by_partner || []).reduce((s, x) => s + parseFloat(x.md_income || 0), 0);
    const rows = await api(`/partners/${id}/metrics?year=${year}`);
    const byYm = Object.fromEntries(rows.map(r => [r.ym, r]));
    const tbl = h('table', {}, h('tr', {}, h('th', {}, 'Месяц'), h('th', { class: 'num' }, 'Оборот'), h('th', { class: 'num' }, 'Доход $МД'), h('th', { class: 'num' }, 'Δ к пред. месяцу')));
    let prev = null;
    for (let mth = 1; mth <= 12; mth++) {
      const r = byYm[`${year}-${String(mth).padStart(2, '0')}`] || {};
      const inc = parseFloat(r.md_income) || 0;
      const delta = prev == null || prev === 0 ? null : (inc - prev) / prev * 100;
      tbl.appendChild(h('tr', {}, h('td', {}, MONTHS[mth - 1]), h('td', { class: 'num' }, money(r.turnover || 0)), h('td', { class: 'num' }, money(inc)),
        h('td', { class: 'num ' + (delta == null ? '' : delta >= 0 ? 'pos' : 'neg') }, delta == null ? '—' : fmt(delta, 1) + '%')));
      prev = inc;
    }
    host.appendChild(h('div', { class: 'tbl-scroll' }, tbl));
    const share = mine && total > 0 ? mine.md_income / total * 100 : null;
    host.appendChild(h('div', { class: 'card', style: 'margin-top:10px' },
      kpi('Доход $МД за год', money(mine?.md_income || 0)), ' ', kpi('Оборот за год', money(mine?.turnover || 0)), ' ',
      kpi('Доля в доходе сети', share == null ? '—' : fmt(share, 1) + ' %')));
  }
  async function cert() {
    host.innerHTML = '';
    const d2 = await api('/partners/' + id);
    const list = d2.certifications || [];
    const warnDays = (SETTINGS.cert_warn_days || '90,30,7').split(',').map(x => parseInt(x)).sort((a, b) => b - a);
    const tbl = h('table', {}, h('tr', {}, ...['Начало обучения','Окончание','Результат','Дата сертификата','Действует до','Статус',''].map(x => h('th', {}, x))),
      ...list.map(c => {
        const days = c.valid_until ? Math.ceil((new Date(c.valid_until) - new Date()) / 86400000) : null;
        let st = '—', cls = 'muted';
        if (days != null) {
          if (days < 0) { st = 'Просрочен'; cls = 'neg'; }
          else {
            st = 'Осталось ' + days + ' дн.';
            cls = warnDays.some(w => days <= w) ? (days <= 7 ? 'neg' : 'warn') : 'pos';
          }
        }
        return h('tr', {}, h('td', {}, c.study_start || '—'), h('td', {}, c.study_end || '—'), h('td', {}, c.result || '—'),
          h('td', {}, c.issued_at || '—'), h('td', {}, c.valid_until || '—'), h('td', { class: cls }, st),
          h('td', {}, h('button', { class: 'btn small danger', onclick: async () => { await api('/certifications/' + c.id, { method: 'DELETE' }); draw(); } }, '✕')));
      }));
    host.appendChild(h('div', { class: 'tbl-scroll' }, tbl));
    const fs = {};
    ['study_start','study_end','result','issued_at','valid_until'].forEach(k => fs[k] = h('input', { type: k === 'result' ? 'text' : 'date', placeholder: k === 'result' ? 'Результат' : '' }));
    host.appendChild(h('div', { class: 'card', style: 'margin-top:10px' }, h('h3', { style: 'margin:0 0 8px' }, 'Добавить сертификацию'),
      h('div', { class: 'form' }, ...Object.entries({ study_start: 'Начало обучения', study_end: 'Окончание обучения', result: 'Результат', issued_at: 'Дата получения сертификата', valid_until: 'Срок действия до' }).map(([k, l]) => h('div', { class: 'f' }, h('label', {}, l), fs[k]))),
      h('div', { style: 'margin-top:10px' }, h('button', { class: 'btn primary', onclick: async () => {
        const body = { partner_id: +id };
        for (const [k, el] of Object.entries(fs)) body[k] = el.value;
        try { await api('/certifications', { body }); toast('Сохранено'); draw(); } catch (e) { toast(e.message, true); }
      } }, 'Сохранить'))));
  }
  async function tasks() {
    host.innerHTML = '';
    const list = await api('/tasks?partner_id=' + id);
    renderTaskList(host, list, () => draw());
  }
  function history() {
    host.innerHTML = '';
    host.appendChild(h('h2', {}, 'История статусов'));
    host.appendChild(h('div', { class: 'tbl-scroll' }, h('table', {},
      h('tr', {}, ...['Дата','Из','В','Причина','Комментарий'].map(x => h('th', {}, x))),
      ...d.history.map(x => h('tr', {}, h('td', {}, x.changed_at), h('td', {}, x.from_status || '—'), h('td', {}, statBadge(x.to_status)), h('td', {}, x.reason || '—'), h('td', {}, x.comment || '—'))))));
    host.appendChild(h('h2', {}, 'Журнал изменений карточки'));
    host.appendChild(h('div', { class: 'tbl-scroll' }, h('table', {},
      h('tr', {}, ...['Дата','Действие','Детали'].map(x => h('th', {}, x))),
      ...d.audit.slice(0, 60).map(x => h('tr', {}, h('td', {}, x.created_at), h('td', {}, x.action), h('td', { class: 'small muted' }, (x.details || '').slice(0, 200)))))));
  }
  renderTabs(); draw();
}

// ---------- tasks ----------
function renderTaskList(host, list, reload, showPartner) {
  const tbl = h('table', {}, h('tr', {}, ...['Задача','Партнёр','Создана','Срок партнёром','Проверка','Статус','Ссылка',''].map(x => h('th', {}, x))),
    ...list.map(t => {
      const overdue = t.due_partner && t.due_partner < new Date().toISOString().slice(0, 10) && !['done', 'canceled'].includes(t.status);
      return h('tr', {},
        h('td', {}, t.title, h('div', { class: 'small muted' }, t.description || '')),
        h('td', {}, t.company ? (showPartner === false ? t.company : h('span', { class: 'link', onclick: () => location.hash = 'partner/' + t.partner_id }, t.company)) : '—'),
        h('td', {}, t.created_at),
        h('td', { class: overdue ? 'neg' : '' }, t.due_partner || '—'),
        h('td', {}, t.due_check || '—'),
        h('td', {}, taskStatusBadge(t.status)),
        h('td', {}, t.tg_link ? h('a', { href: t.tg_link, target: '_blank' }, 'TG') : ''),
        h('td', {}, h('button', { class: 'btn small', onclick: () => taskForm(t, reload) }, 'Ред.'), ' ',
          h('button', { class: 'btn small danger', onclick: async () => { if (confirm('Удалить задачу?')) { await api('/tasks/' + t.id, { method: 'DELETE' }); reload(); } } }, '✕')));
    }));
  host.appendChild(h('div', { class: 'tbl-scroll' }, list.length ? tbl : h('div', { class: 'card muted' }, 'Задач нет')));
}
async function taskForm(t, done, fixedPartner) {
  const partners = await api('/partners');
  const f = {
    partner_id: sel([['0', '— без партнёра —'], ...partners.map(p => [p.id, p.company])], t?.partner_id || fixedPartner || 0),
    title: h('input', { value: t?.title || '' }),
    description: h('textarea', { rows: 2 }, t?.description || ''),
    due_partner: h('input', { type: 'date', value: t?.due_partner || '' }),
    due_check: h('input', { type: 'date', value: t?.due_check || '' }),
    status: sel(TASK_STATUSES, t?.status || 'new'),
    tg_link: h('input', { value: t?.tg_link || '', placeholder: 'https://t.me/…' }),
    comment: h('textarea', { rows: 2 }, t?.comment || ''),
  };
  const m = modal(h('div', {}, h('h2', { style: 'margin:0 0 12px' }, t ? 'Задача' : 'Новая задача'),
    h('div', { class: 'form' }, ...Object.entries({ partner_id: 'Субдилер', title: 'Название *', due_partner: 'Срок выполнения партнёром', due_check: 'Дата личной проверки', status: 'Статус', tg_link: 'Ссылка на переписку' }).map(([k, l]) => h('div', { class: 'f' }, h('label', {}, l), f[k])),
      h('div', { class: 'f full' }, h('label', {}, 'Описание'), f.description),
      h('div', { class: 'f full' }, h('label', {}, 'Комментарий'), f.comment)),
    h('div', { style: 'margin-top:14px;text-align:right' },
      h('button', { class: 'btn', onclick: () => m.close() }, 'Отмена'), ' ',
      h('button', { class: 'btn primary', onclick: async () => {
        const body = { partner_id: +f.partner_id.value, title: f.title.value };
        if (!body.title) return toast('Укажите название', true);
        for (const k of ['description', 'due_partner', 'due_check', 'status', 'tg_link', 'comment']) body[k] = f[k].value;
        try {
          if (t) await api('/tasks/' + t.id, { method: 'PUT', body }); else await api('/tasks', { body });
          m.close(); toast('Сохранено'); done && done();
        } catch (e) { toast(e.message, true); }
      } }, 'Сохранить'))));
}
async function pageTasks(main) {
  main.appendChild(h('h1', {}, 'Задачи и напоминания'));
  const host = h('div');
  const fltStatus = h('select', { onchange: render }, h('option', { value: '' }, 'Все статусы'), ...TASK_STATUSES.map(([v, l]) => h('option', { value: v }, l)));
  main.appendChild(h('div', { class: 'toolbar' },
    h('button', { class: 'btn primary', onclick: () => taskForm(null, render) }, '+ Новая задача'), fltStatus));
  main.appendChild(host);
  async function render() {
    host.innerHTML = '<div class="muted">Загрузка…</div>';
    const [today, week, overdue, awaiting, check, all] = await Promise.all([
      api('/tasks?view=today'), api('/tasks?view=week'), api('/tasks?view=overdue'), api('/tasks?view=awaiting'), api('/tasks?view=check'),
      api('/tasks' + (fltStatus.value ? '?status=' + fltStatus.value : '')),
    ]);
    host.innerHTML = '';
    host.appendChild(h('div', { class: 'alertrow' },
      chip('На сегодня', today.length, ''), chip('На 7 дней', week.length, ''), chip('Просроченные', overdue.length, ''),
      chip('Ожидаю ответа', awaiting.length, ''), chip('Требуют проверки', check.length, '')));
    for (const [title, list] of [['Просроченные', overdue], ['На сегодня', today], ['На ближайшие 7 дней', week], ['Ожидают ответа партнёра', awaiting], ['Требуют проверки', check]]) {
      if (!list.length) continue;
      host.appendChild(h('h2', {}, title));
      renderTaskList(host, list, render);
    }
    host.appendChild(h('h2', {}, 'Все задачи'));
    renderTaskList(host, all, render);
  }
  await render();
}

// ---------- funnel ----------
async function pageFunnel(main) {
  const year = getFilter('year', new Date().getFullYear());
  main.appendChild(h('h1', {}, 'Воронка новых партнёров'));
  main.appendChild(h('div', { class: 'filters' }, h('b', {}, 'Год:'), yearSel(year, v => { saveFilter('year', +v); route(); }),
    h('span', { style: 'flex:1' }), h('button', { class: 'btn primary', onclick: () => leadForm(null, () => route()) }, '+ Новый лид')));
  const [sm, leads] = await Promise.all([api('/funnel/summary?year=' + year), api('/leads')]);
  main.appendChild(h('div', { class: 'grid g2' },
    h('div', {}, h('div', { class: 'tbl-scroll' }, h('table', {},
      h('tr', {}, ...['Этап','Кол-во за год','Конверсия от пред.',''].map(x => h('th', {}, x))),
      ...sm.stages.map(s => h('tr', {}, h('td', {}, s.name, s.is_loss ? ' ' + h('span', { class: 'badge b-gray' }, 'потеря') : ''),
        h('td', { class: 'num' }, fmt(s.count)),
        h('td', { class: 'num' }, s.conv_from_prev == null ? '—' : fmt(s.conv_from_prev, 1) + '%'),
        h('td', {})))))),
    h('div', { class: 'chartbox' }, h('canvas', { id: 'ch_funnel' }))));
  chart('ch_funnel', { type: 'bar', data: { labels: sm.stages.map(s => s.name), datasets: [{ label: year, data: sm.stages.map(s => s.count), backgroundColor: sm.stages.map(s => s.is_loss ? GRAY : RED) }] }, options: { indexAxis: 'y', plugins: { legend: { display: false } }, maintainAspectRatio: false } });
  if (sm.durations.length) {
    main.appendChild(h('div', { class: 'card small' }, 'Среднее время прохождения: ' + sm.durations.map(x => `${x.from}→${x.to}: ${x.avg_days == null ? '—' : fmt(x.avg_days, 0) + ' дн.'}`).join(' · ')));
  }
  main.appendChild(h('h2', {}, 'Лиды'));
  const host = h('div');
  main.appendChild(host);
  host.appendChild(h('div', { class: 'tbl-scroll' }, h('table', {},
    h('tr', {}, ...['Компания','Регион','Контакт','Источник','1-й контакт','Этап','Дата этапа','След. шаг',''].map(x => h('th', {}, x))),
    ...leads.map(l => h('tr', {},
      h('td', {}, h('span', { class: 'link', onclick: () => leadEvents(l) }, l.company)),
      h('td', {}, l.region || ''), h('td', {}, l.contact || ''), h('td', {}, l.source || ''), h('td', {}, l.first_contact || ''),
      h('td', {}, h('span', { class: 'badge ' + (l.is_loss ? 'b-gray' : 'b-potential') }, l.stage_name || '—')),
      h('td', {}, l.stage_date || ''), h('td', { class: 'small' }, l.next_step || ''),
      h('td', {}, h('button', { class: 'btn small', onclick: () => leadForm(l, () => route()) }, 'Ред.')))))));
  main.appendChild(h('h2', {}, 'Когортная аналитика (по месяцу первого контакта)'));
  main.appendChild(h('div', { class: 'tbl-scroll' }, h('table', {},
    h('tr', {}, ...['Когорта','Лидов','Начали обучение','Договор','Bronze','Gold'].map(x => h('th', {}, x))),
    ...sm.cohorts.map(c => h('tr', {}, h('td', {}, c.cohort || '—'), h('td', { class: 'num' }, fmt(c.leads)), h('td', { class: 'num' }, fmt(c.started_training)), h('td', { class: 'num' }, fmt(c.signed)), h('td', { class: 'num' }, fmt(c.bronze)), h('td', { class: 'num' }, fmt(c.gold)))))));
  main.appendChild(h('h2', {}, 'Сценарии прогнозирования'));
  const scHost = h('div'); main.appendChild(scHost);
  renderScenarios(scHost);
  async function leadEvents(l) {
    const evs = await api('/leads/' + l.id + '/events');
    const m = modal(h('div', {}, h('h2', { style: 'margin:0 0 10px' }, 'История этапов: ' + l.company),
      h('table', {}, h('tr', {}, ...['Дата','Этап','Комментарий'].map(x => h('th', {}, x))),
        ...evs.map(e => h('tr', {}, h('td', {}, e.event_date), h('td', {}, e.stage_name), h('td', {}, e.comment || '')))),
      h('div', { style: 'margin-top:10px;text-align:right' }, h('button', { class: 'btn', onclick: () => m.close() }, 'Закрыть'))));
  }
}
async function leadForm(l, done) {
  const stages = await api('/stages');
  const f = {
    company: h('input', { value: l?.company || '' }), region: h('input', { value: l?.region || '' }),
    contact: h('input', { value: l?.contact || '' }), source: h('input', { value: l?.source || '', placeholder: 'Источник обращения' }),
    first_contact: h('input', { type: 'date', value: l?.first_contact || '' }),
    current_stage_id: sel([['0', '—'], ...stages.map(s => [s.id, s.name])], l?.current_stage_id || stages[0]?.id || 0),
    reject_reason: h('input', { value: l?.reject_reason || '' }), next_step: h('input', { value: l?.next_step || '' }),
    manager: h('input', { value: l?.manager || '' }),
    comment: h('textarea', { rows: 2 }, l?.comment || ''),
  };
  const m = modal(h('div', {}, h('h2', { style: 'margin:0 0 12px' }, l ? 'Лид: ' + l.company : 'Новый лид'),
    h('div', { class: 'form' }, ...Object.entries({
      company: 'Компания *', region: 'Регион', contact: 'Контактное лицо', source: 'Источник обращения',
      first_contact: 'Дата первого контакта', current_stage_id: 'Текущий этап', next_step: 'Следующий шаг',
      manager: 'Ответственный', reject_reason: 'Причина отказа',
    }).map(([k, label]) => h('div', { class: 'f' }, h('label', {}, label), f[k])),
      h('div', { class: 'f full' }, h('label', {}, 'Комментарий'), f.comment)),
    h('div', { style: 'margin-top:14px;text-align:right' },
      h('button', { class: 'btn', onclick: () => m.close() }, 'Отмена'), ' ',
      h('button', { class: 'btn primary', onclick: async () => {
        const body = {};
        for (const [k, el] of Object.entries(f)) body[k] = el.value;
        body.current_stage_id = +body.current_stage_id;
        if (!body.company) return toast('Укажите компанию', true);
        try {
          if (l) await api('/leads/' + l.id, { method: 'PUT', body }); else await api('/leads', { body });
          m.close(); toast('Сохранено'); done && done();
        } catch (e) { toast(e.message, true); }
      } }, 'Сохранить'))));
}
const SCENARIO_DEFAULTS = [
  ['Пессимистичный', { applications: 30, training: 10, bronze: 4, silver: 1, gold: 1 }],
  ['Оптимистичный', { applications: 60, training: 20, bronze: 8, silver: 2, gold: 2 }],
];
async function renderScenarios(host) {
  let scs = await api('/scenarios');
  if (!scs.length) {
    for (const [name, data] of SCENARIO_DEFAULTS) await api('/scenarios', { body: { name, data } });
    scs = await api('/scenarios');
  }
  host.innerHTML = '';
  host.appendChild(h('div', { class: 'grid g2' }, ...scs.map(s => {
    const data = s.data_json || JSON.parse(s.data || '{}');
    const ins = {};
    ['applications','training','bronze','silver','gold'].forEach(k => ins[k] = h('input', { type: 'number', class: 'num', value: data[k] || 0 }));
    return h('div', { class: 'card' }, h('b', {}, s.name),
      h('div', { class: 'grid g2', style: 'margin-top:8px' },
        ...Object.entries({ applications: 'Обращения', training: 'Начали обучение', bronze: 'Bronze', silver: 'Silver', gold: 'Gold' }).map(([k, l]) =>
          h('div', {}, h('label', { class: 'small muted' }, l), ins[k]))),
      h('div', { style: 'margin-top:8px' },
        h('button', { class: 'btn small primary', onclick: async () => {
          const nd = {}; for (const [k, el] of Object.entries(ins)) nd[k] = +el.value || 0;
          await api('/scenarios/' + s.id, { method: 'PUT', body: { name: s.name, data: nd } });
          toast('Сценарий сохранён');
        } }, 'Сохранить'), ' ',
        h('button', { class: 'btn small danger', onclick: async () => { await api('/scenarios/' + s.id, { method: 'DELETE' }); renderScenarios(host); } }, 'Удалить')));
  }),
    h('div', {}, h('button', { class: 'btn', onclick: async () => {
      const name = prompt('Название сценария');
      if (!name) return;
      await api('/scenarios', { body: { name, data: { applications: 0, training: 0, bronze: 0, silver: 0, gold: 0 } } });
      renderScenarios(host);
    } }, '+ Новый сценарий'))));
}

// ---------- plans page ----------
async function pagePlans(main) {
  const year = getFilter('year', new Date().getFullYear());
  main.appendChild(h('h1', {}, 'Показатели и планы'));
  const fltHost = h('div', { class: 'filters' });
  main.appendChild(fltHost);
  const host = h('div'); main.appendChild(host);
  const f = { q: getFilter('ppq', ''), status: getFilter('ppst', '') };
  const sts = await api('/statuses');
  fltHost.appendChild(h('input', { placeholder: 'Поиск…', value: f.q, oninput: debounce(e => { saveFilter('ppq', e.target.value); reload(); }) }));
  fltHost.appendChild(sel([['', 'Все статусы'], ...sts.map(s => [s.name, s.name])], f.status, v => { saveFilter('ppst', v); reload(); }));
  fltHost.appendChild(yearSel(year, v => { saveFilter('year', +v); reload(); }));
  async function reload() {
    const rows = await api('/partners?year=' + year + '&q=' + encodeURIComponent(savedFilters().ppq || '') + '&status=' + encodeURIComponent(savedFilters().ppst || ''));
    const plansAll = {};
    host.innerHTML = '<div class="muted">Загрузка…</div>';
    for (const r of rows) {
      const d = await api('/partners/' + r.id + '?year=' + year);
      const ms = d.metrics || [];
      const planY = (d.plans || []).find(x => x.period == year && x.metric === 'new_clients');
      plansAll[r.id] = {
        fact_new: ms.reduce((s, m) => s + (parseFloat(m.new_clients) || 0), 0),
        fact_turn: ms.reduce((s, m) => s + (parseFloat(m.turnover) || 0), 0),
        fact_inc: ms.reduce((s, m) => s + (parseFloat(m.md_income) || 0), 0),
        plan_new: planY ? planY.value : 0,
        plan_turn: (d.plans || []).find(x => x.period == year && x.metric === 'turnover')?.value || 0,
        plan_inc: (d.plans || []).find(x => x.period == year && x.metric === 'md_income')?.value || 0,
      };
    }
    const monthsElapsed = year === new Date().getFullYear() ? new Date().getMonth() + 1 : 12;
    const pct = (fact, plan) => plan > 0 ? Math.round(fact / plan * 1000) / 10 : null;
    host.innerHTML = '';
    host.appendChild(h('div', { class: 'tbl-scroll' }, h('table', {},
      h('tr', {}, ...['Субдилер','Статус','Клиенты: план','факт','выполн.','прогноз','Оборот: план','факт','выполн.','Доход $МД: план','факт','выполн.'].map(x => h('th', {}, x))),
      ...rows.map(r => {
        const p = plansAll[r.id];
        const pn = pct(p.fact_new, p.plan_new);
        const fc = monthsElapsed ? p.fact_new / monthsElapsed * 12 : 0;
        return h('tr', {},
          h('td', {}, h('span', { class: 'link', onclick: () => location.hash = 'partner/' + r.id }, r.company)),
          h('td', {}, statBadge(r.status_name)),
          h('td', { class: 'num' }, fmt(p.plan_new)), h('td', { class: 'num' }, fmt(p.fact_new)),
          h('td', { class: 'num ' + pctCls(pn) }, pn == null ? '—' : fmt(pn, 1) + '%'),
          h('td', { class: 'num muted' }, fmt(fc, 0)),
          h('td', { class: 'num' }, fmt(p.plan_turn)), h('td', { class: 'num' }, money(p.fact_turn)),
          h('td', { class: 'num ' + pctCls(pct(p.fact_turn, p.plan_turn)) }, (() => { const x = pct(p.fact_turn, p.plan_turn); return x == null ? '—' : fmt(x, 1) + '%'; })()),
          h('td', { class: 'num' }, fmt(p.plan_inc)), h('td', { class: 'num' }, money(p.fact_inc)),
          h('td', { class: 'num ' + pctCls(pct(p.fact_inc, p.plan_inc)) }, (() => { const x = pct(p.fact_inc, p.plan_inc); return x == null ? '—' : fmt(x, 1) + '%'; })()));
      }))));
    host.appendChild(h('div', { class: 'muted small', style: 'margin-top:8px' }, 'Прогноз = среднемесячный факт × 12 (run-rate). Пороги цветов настраиваются в Настройках.'));
  }
  await reload();
}

// ---------- finance ----------
async function pageFinance(main) {
  const year = getFilter('year', new Date().getFullYear());
  main.appendChild(h('h1', {}, 'Финансы'));
  main.appendChild(h('div', { class: 'filters' }, h('b', {}, 'Год:'), yearSel(year, v => { saveFilter('year', +v); route(); }),
    h('span', { style: 'flex:1' }),
    h('button', { class: 'btn', onclick: () => dl('', exportUrl('finance', year)) }, 'Экспорт в Excel')));
  const fs = await api('/finance/summary?year=' + year);
  const t = fs.total;
  main.appendChild(h('div', { class: 'grid g4' },
    kpi('Доход $МД за год', money(t.income) + ' ₽'),
    kpi('Прибыль', money(t.profit) + ' ₽'),
    kpi('Рентабельность', t.roi == null ? '—' : fmt(t.roi, 1) + ' %'),
    kpi('Точка безубыточности (мес. доход $МД)', money(fs.breakeven_month) + ' ₽')));
  const tbl = h('table', {}, h('tr', {}, ...['Месяц','Доход $МД','НДС','УСН','ФОТ','Доп. расходы','Прибыль','Рентаб.'].map(x => h('th', {}, x))));
  for (const m of fs.months) {
    tbl.appendChild(h('tr', {}, h('td', {}, MONTHS[+m.ym.slice(5) - 1] + ' ' + m.ym.slice(0, 4)),
      ...['income','vat','usn','fot','extra','profit'].map(k => h('td', { class: 'num' }, money(m[k]))),
      h('td', { class: 'num ' + (m.roi == null ? '' : m.roi >= 0 ? 'pos' : 'neg') }, m.roi == null ? '—' : fmt(m.roi, 1) + '%')));
  }
  tbl.appendChild(h('tr', { style: 'font-weight:700;background:#fafafa' }, h('td', {}, 'Итого'),
    ...['income','vat','usn','fot','extra','profit'].map(k => h('td', { class: 'num' }, money(t[k]))),
    h('td', { class: 'num' }, t.roi == null ? '—' : fmt(t.roi, 1) + '%')));
  main.appendChild(h('div', { class: 'tbl-scroll' }, tbl));
  main.appendChild(h('div', { class: 'chartbox', style: 'margin-top:14px' }, h('canvas', { id: 'ch_fin' })));
  chart('ch_fin', { type: 'bar', data: { labels: MONTHS, datasets: [
    { label: 'Доход $МД', data: fs.months.map(m => m.income), backgroundColor: RED },
    { label: 'Прибыль', data: fs.months.map(m => m.profit), backgroundColor: GREEN }] }, options: { maintainAspectRatio: false } });

  main.appendChild(h('h2', {}, 'Доля субдилеров в доходе отдела'));
  const total = fs.by_partner.reduce((s, x) => s + parseFloat(x.md_income || 0), 0);
  main.appendChild(h('div', { class: 'tbl-scroll' }, h('table', {},
    h('tr', {}, ...['Субдилер','Статус','Оборот','Доход $МД','Доля'].map(x => h('th', {}, x))),
    ...fs.by_partner.map(x => h('tr', {},
      h('td', {}, h('span', { class: 'link', onclick: () => location.hash = 'partner/' + x.id }, x.company)),
      h('td', {}, statBadge(x.status_name)), h('td', { class: 'num' }, money(x.turnover)), h('td', { class: 'num' }, money(x.md_income)),
      h('td', { class: 'num' }, total > 0 ? fmt(x.md_income / total * 100, 1) + '%' : '—'))))));

  // сравнение периодов
  main.appendChild(h('h2', {}, 'Сравнение периодов'));
  const cmpHost = h('div');
  main.appendChild(cmpHost);
  try {
    const cmp = await api('/finance/compare?year=' + year);
    const KEYS = [['income', 'Доход $МД'], ['vat', 'НДС'], ['usn', 'УСН'], ['fot', 'ФОТ'], ['extra', 'Доп. расходы'], ['profit', 'Прибыль'], ['roi', 'Рентаб., %']];
    const delta = (a, b) => {
      if (a == null || b == null || b === 0) return h('span', { class: 'muted' }, '—');
      const p = (a - b) / Math.abs(b) * 100;
      return h('span', { class: p >= 0 ? 'pos' : 'neg' }, (p >= 0 ? '+' : '') + fmt(p, 1) + '%');
    };
    const cmpTable = (rowsCur, rowsPrev, labelOf) => {
      const t = h('table', {}, h('tr', {}, h('th', {}, labelOf[0]), ...labelOf.slice(1).map(x => h('th', {}, x))));
      rowsCur.forEach((rc, i) => {
        const rp = rowsPrev[i] || {};
        t.appendChild(h('tr', {}, h('td', {}, rc._label),
          ...KEYS.map(([k]) => h('td', { class: 'num' }, rc[k] == null ? '—' : money(rc[k]), ' ', h('span', { class: 'small' }, delta(rc[k], rp[k]))))));
      });
      return t;
    };
    const curM = cmp.months_cur.map((m, i) => ({ ...m, _label: MONTHS[i] + ' ' + cmp.year }));
    const prevM = cmp.months_prev;
    const curQ = cmp.quarters_cur.map(q => ({ ...q, _label: 'Q' + q.q + ' ' + cmp.year }));
    const prevQ = cmp.quarters_prev;
    cmpHost.appendChild(h('div', { class: 'grid g2' },
      h('div', {}, h('div', { class: 'small muted', style: 'margin-bottom:4px' }, `Месяцы: ${cmp.year} vs ${cmp.prev} (Δ — к прошлому году)`),
        h('div', { class: 'tbl-scroll' }, cmpTable(curM.slice(0, Math.min(12, curM.length)), prevM, ['Месяц', ...KEYS.map(k => k[1])]))),
      h('div', {}, h('div', { class: 'small muted', style: 'margin-bottom:4px' }, `Кварталы: ${cmp.year} vs ${cmp.prev}`),
        h('div', { class: 'tbl-scroll' }, cmpTable(curQ, prevQ, ['Квартал', ...KEYS.map(k => k[1])])))));
  } catch (e) { cmpHost.appendChild(h('div', { class: 'err-box' }, e.message)); }

  // expenses
  main.appendChild(h('h2', {}, 'Расходы'));
  const exHost = h('div'); main.appendChild(exHost);
  async function renderExpenses() {
    const ex = await api('/expenses?year=' + year);
    exHost.innerHTML = '';
    exHost.appendChild(h('button', { class: 'btn primary small', onclick: () => expForm(null, renderExpenses) }, '+ Расход'));
    exHost.appendChild(h('div', { class: 'tbl-scroll', style: 'margin-top:8px' }, h('table', {},
      h('tr', {}, ...['Дата','Статья','Сумма','Тип','Комментарий',''].map(x => h('th', {}, x))),
      ...ex.map(x => h('tr', {},
        h('td', {}, x.date), h('td', {}, x.category), h('td', { class: 'num' }, money(x.amount)),
        h('td', {}, x.kind === 'fixed' ? 'постоянный' : 'переменный'), h('td', { class: 'small' }, x.comment || ''),
        h('td', {}, h('button', { class: 'btn small', onclick: () => expForm(x, renderExpenses) }, 'Ред.'), ' ',
          h('button', { class: 'btn small danger', onclick: async () => { await api('/expenses/' + x.id, { method: 'DELETE' }); renderExpenses(); } }, '✕')))))));
  }
  await renderExpenses();
  function expForm(x, done) {
    const f = {
      date: h('input', { type: 'date', value: x?.date || `${year}-${String(new Date().getMonth() + 1).padStart(2, '0')}-01` }),
      category: sel([['Премии и бонусы'],['Маркетинг'],['Обучение'],['Мероприятия'],['Программное обеспечение'],['Командировки'],['Связь'],['Прочие расходы']].map(a => [a[0], a[0]]).concat(x && !['Премии и бонусы','Маркетинг','Обучение','Мероприятия','Программное обеспечение','Командировки','Связь','Прочие расходы'].includes(x.category) ? [[x.category, x.category]] : []), x?.category || 'Маркетинг'),
      amount: h('input', { type: 'number', class: 'num', step: 'any', value: x?.amount || '' }),
      kind: sel([['variable', 'Переменный'], ['fixed', 'Постоянный (добавляется к ФОТ)']], x?.kind || 'variable'),
      comment: h('input', { value: x?.comment || '' }),
    };
    const m = modal(h('div', {}, h('h2', { style: 'margin:0 0 12px' }, x ? 'Расход' : 'Новый расход'),
      h('div', { class: 'form' }, ...Object.entries({ date: 'Дата', category: 'Статья', amount: 'Сумма', kind: 'Тип', comment: 'Комментарий' }).map(([k, l]) => h('div', { class: 'f' }, h('label', {}, l), f[k]))),
      h('div', { style: 'margin-top:12px;text-align:right' }, h('button', { class: 'btn primary', onclick: async () => {
        const body = { date: f.date.value, category: f.category.value, amount: parseFloat(f.amount.value) || 0, kind: f.kind.value, comment: f.comment.value };
        try {
          if (x) await api('/expenses/' + x.id, { method: 'PUT', body }); else await api('/expenses', { body });
          m.close(); renderExpenses();
        } catch (e) { toast(e.message, true); }
      } }, 'Сохранить'))));
  }

  // fin settings + calc
  main.appendChild(h('h2', {}, 'Налоговая модель и ФОТ (история ставок)'));
  const fss = await api('/fin-settings');
  main.appendChild(h('div', { class: 'tbl-scroll' }, h('table', {},
    h('tr', {}, ...['Действует с','НДС, %','УСН, %','ФОТ в мес., ₽','Комментарий'].map(x => h('th', {}, x))),
    ...fss.map(x => h('tr', {}, h('td', {}, x.valid_from), h('td', { class: 'num' }, fmt(x.vat_rate * 100, 2)), h('td', { class: 'num' }, fmt(x.usn_rate * 100, 2)), h('td', { class: 'num' }, money(x.salary_month)), h('td', {}, x.comment || ''))))));
  const nfs = {
    valid_from: h('input', { type: 'date', value: new Date().toISOString().slice(0, 10) }),
    vat: h('input', { type: 'number', class: 'num', step: 'any', value: 5 }),
    usn: h('input', { type: 'number', class: 'num', step: 'any', value: 15 }),
    salary: h('input', { type: 'number', class: 'num', step: 'any', value: 104758.92 }),
    comment: h('input', { value: '' }),
  };
  main.appendChild(h('div', { class: 'card' }, h('div', { class: 'form' },
    ...Object.entries({ valid_from: 'Действует с', vat: 'НДС, %', usn: 'УСН, %', salary: 'ФОТ в месяц, ₽', comment: 'Комментарий' }).map(([k, l]) => h('div', { class: 'f' }, h('label', {}, l), nfs[k]))),
    h('div', { class: 'small muted', style: 'margin:6px 0' }, 'НДС = доход × ставка; УСН = (доход − НДС) × ставка. История сохраняется, старые периоды не пересчитываются.'),
    h('button', { class: 'btn primary', onclick: async () => {
      try {
        await api('/fin-settings', { body: { valid_from: nfs.valid_from.value, vat_rate: parseFloat(nfs.vat.value) / 100, usn_rate: parseFloat(nfs.usn.value) / 100, salary_month: parseFloat(nfs.salary.value) || 0, comment: nfs.comment.value } });
        toast('Сохранено'); route();
      } catch (e) { toast(e.message, true); }
    } }, 'Сохранить новые ставки')));
  // calc target profit
  const tp = h('input', { type: 'number', class: 'num', value: 0 });
  const calcHost = h('div');
  main.appendChild(h('div', { class: 'card' }, h('b', {}, 'Финансовое планирование: необходимый доход для целевой прибыли'),
    h('div', { style: 'display:flex;gap:8px;align-items:center;margin-top:8px' },
      h('label', { class: 'small' }, 'Целевая прибыль за год, ₽'), tp,
      h('button', { class: 'btn', onclick: async () => {
        const r = await api('/finance/plan-calc?year=' + year + '&target_profit=' + (parseFloat(tp.value) || 0));
        calcHost.innerHTML = '';
        calcHost.appendChild(h('div', { class: 'ok-box' }, `Расходы за год: ${money(r.costs_year)} ₽ → Необходимый доход $МД за год: `, h('b', {}, money(r.required_income_year) + ' ₽'), ` (НДС ${fmt(r.vat_rate * 100, 1)}%, УСН ${fmt(r.usn_rate * 100, 1)}%)`));
      } }, 'Рассчитать')), calcHost));
}

// ---------- analytics ----------
async function pageAnalytics(main) {
  const year = getFilter('year', new Date().getFullYear());
  main.appendChild(h('h1', {}, 'Аналитика партнёрского отдела'));
  main.appendChild(h('div', { class: 'filters' }, h('b', {}, 'Год:'), yearSel(year, v => { saveFilter('year', +v); route(); }),
    h('span', { style: 'flex:1' }), h('button', { class: 'btn', onclick: () => dl('', exportUrl('report', year)) }, 'Полный отчёт Excel')));
  const [a, fs] = await Promise.all([api('/analytics?year=' + year), api('/finance/summary?year=' + year)]);
  main.appendChild(h('div', { class: 'grid g4' },
    kpi('Действующих субдилеров', fmt(a.partners.active)),
    kpi('Новых за год (создано карточек)', fmt(a.partners.new_this_year)),
    kpi('Средних клиентов на партнёра', a.partners.avg_clients_per_partner == null ? '—' : fmt(a.partners.avg_clients_per_partner, 1)),
    kpi('Средний доход $МД на партнёра', a.partners.avg_income_per_partner == null ? '—' : money(a.partners.avg_income_per_partner) + ' ₽')));
  const c = a.conversions, rt = a.retention, pc = a.plan_compliance;
  main.appendChild(h('h2', {}, 'Конверсии и удержание'));
  main.appendChild(h('div', { class: 'grid g4' },
    kpi('Potential → Bronze', c.potential_to_bronze == null ? '—' : fmt(c.potential_to_bronze, 1) + '%', 'ср. срок: ' + (c.avg_days_potential_bronze == null ? '—' : fmt(c.avg_days_potential_bronze, 0) + ' дн.')),
    kpi('Bronze → Silver', c.bronze_to_silver == null ? '—' : fmt(c.bronze_to_silver, 1) + '%', 'ср. срок: ' + (c.avg_days_bronze_silver == null ? '—' : fmt(c.avg_days_bronze_silver, 0) + ' дн.')),
    kpi('Silver → Gold', c.silver_to_gold == null ? '—' : fmt(c.silver_to_gold, 1) + '%', 'ср. срок: ' + (c.avg_days_silver_gold == null ? '—' : fmt(c.avg_days_silver_gold, 0) + ' дн.')),
    kpi('Удержание партнёров', rt.retention_pct == null ? '—' : fmt(rt.retention_pct, 1) + '%', 'отток: ' + (rt.churn_pct == null ? '—' : fmt(rt.churn_pct, 1) + '%'))));
  main.appendChild(h('div', { class: 'grid g2' },
    kpi('Партнёры, выполняющие планы', pc.pct == null ? '—' : fmt(pc.pct, 1) + '%', `${pc.on_plan} из ${pc.with_plan} с планом`),
    kpi('Переходы между статусами за год', a.transitions.reduce((s, t) => s + t.cnt, 0))));
  main.appendChild(h('h2', {}, 'Топ субдилеров по доходу $МД'));
  main.appendChild(h('div', { class: 'tbl-scroll' }, h('table', {},
    h('tr', {}, ...['#','Субдилер','Доход $МД','Выполнение плана'].map(x => h('th', {}, x))),
    ...a.top_partners.map((x, i) => h('tr', {}, h('td', {}, i + 1),
      h('td', {}, h('span', { class: 'link', onclick: () => location.hash = 'partner/' + x.id }, x.company)),
      h('td', { class: 'num' }, money(x.md_income)),
      h('td', { class: 'num ' + pctCls(x.plan_new_clients > 0 ? x.plan_pct : null) }, x.plan_pct == null ? '—' : fmt(x.plan_pct, 1) + '%'))))));
  main.appendChild(h('h2', {}, 'Health Score (оценка состояния партнёра)'));
  main.appendChild(h('div', { class: 'small muted', style: 'margin-bottom:6px' }, 'Веса показателей настраиваются в Настройках. Партнёры без данных не приравниваются к нулю — оценка рассчитывается по доступным критериям.'));
  const hs = [...a.health].sort((x, y) => (y.score ?? -1) - (x.score ?? -1));
  main.appendChild(h('div', { class: 'tbl-scroll' }, h('table', {},
    h('tr', {}, ...['Субдилер','Оценка'].map(x => h('th', {}, x))),
    ...hs.map(x => h('tr', {},
      h('td', {}, h('span', { class: 'link', onclick: () => location.hash = 'partner/' + x.id }, x.company)),
      h('td', {}, x.score == null ? h('span', { class: 'muted' }, 'нет данных') :
        h('span', { class: pctCls(x.score) }, h('span', { class: 'bar', style: 'width:120px;display:inline-block;vertical-align:middle;margin-right:6px' }, h('i', { style: `width:${x.score}%;background:${x.score >= 80 ? 'var(--green)' : x.score >= 50 ? 'var(--yellow)' : 'var(--red)'}` })), fmt(x.score, 0))
      ))))));
}

// ---------- reports ----------
async function pageReports(main) {
  const year = getFilter('year', new Date().getFullYear());
  main.appendChild(h('h1', {}, 'Отчёты'));
  main.appendChild(h('div', { class: 'filters' }, h('b', {}, 'Год:'), yearSel(year, v => { saveFilter('year', +v); route(); })));
  const items = [
    ['Реестр субдилеров', 'partners'],
    ['Месячные показатели всех субдилеров', 'metrics'],
    ['Финансовый результат отдела', 'finance'],
    ['Полный отчёт (реестр, финансы, сертификаты, задачи)', 'report'],
    ['Планы и факты по субдилерам', 'plans'],
    ['Воронка новых партнёров', 'funnel'],
  ];
  main.appendChild(h('div', { class: 'grid g2' }, ...items.map(([t, kind]) => h('div', { class: 'card' },
    h('b', {}, t), h('div', { style: 'margin-top:8px' }, h('button', { class: 'btn primary', onclick: () => dl('', exportUrl(kind, year)) }, 'Скачать XLSX'))))));
  main.appendChild(h('div', { class: 'card' }, h('b', {}, 'Резервное копирование'),
    h('div', { class: 'small muted', style: 'margin:4px 0 8px' }, 'Скачайте копию базы — восстановление на любой машине через Настройки → Восстановление.'),
    h('button', { class: 'btn', onclick: () => dl('', '/api/backup') }, 'Скачать резервную копию БД')));
  main.appendChild(h('div', { class: 'card small muted' }, 'Готовые отчёты по воронке, планам и аналитике доступны в соответствующих разделах; экспорт реестра включает планы и выполнение.'));
}

// ---------- import ----------
async function pageImport(main) {
  main.appendChild(h('h1', {}, 'Импорт Excel'));
  main.appendChild(h('div', { class: 'card small' },
    h('p', {}, 'Поддерживаются два типа данных: '), h('b', {}, 'реестр субдилеров'), ' и ', h('b', {}, 'ежемесячные показатели'), '. Заголовки столбцов первого листа должны содержать русские названия (Компания, Регион, Статус, Период (ГГГГ-ММ), Субдилер, Новые клиенты, Оборот, Доход $МД и т.п.',
    h('p', {}, 'Повторный импорт того же файла блокируется (защита от двойного учёта). Показатели обновляются по паре «субдилер + период».')));
  const kindSel = sel([['partners', 'Реестр субдилеров'], ['metrics', 'Ежемесячные показатели']], 'partners', () => {});
  const fileInp = h('input', { type: 'file', accept: '.xlsx' });
  const previewHost = h('div');
  let preview = null;
  main.appendChild(h('div', { class: 'card' }, h('div', { class: 'filters' }, kindSel, fileInp,
    h('button', { class: 'btn primary', onclick: async () => {
      if (!fileInp.files[0]) return toast('Выберите файл .xlsx', true);
      const fd = new FormData();
      fd.append('kind', kindSel.value);
      fd.append('file', fileInp.files[0]);
      try { preview = await api('/import/preview', { body: fd }); showPreview(); } catch (e) { toast(e.message, true); }
    } }, 'Загрузить и проверить'))));
  main.appendChild(previewHost);
  const histHost = h('div'); main.appendChild(h('h2', {}, 'История импорта')); main.appendChild(histHost);
  (async () => {
    const hist = await api('/import/history');
    histHost.appendChild(h('div', { class: 'tbl-scroll' }, h('table', {},
      h('tr', {}, ...['Дата','Файл','Тип','Строк'].map(x => h('th', {}, x))),
      ...hist.map(x => h('tr', {}, h('td', {}, x.imported_at), h('td', {}, x.file_name), h('td', {}, x.kind === 'partners' ? 'реестр' : 'показатели'), h('td', { class: 'num' }, x.rows_count))))));
  })();
  function showPreview() {
    previewHost.innerHTML = '';
    if (preview.already_imported) previewHost.appendChild(h('div', { class: 'err-box' }, '⚠ Такой файл уже импортировался ранее. Импорт будет выполнен только после подтверждения принудительной перезаписи.'));
    previewHost.appendChild(h('div', { class: 'ok-box' }, `Распознано: ${preview.kind === 'partners' ? 'реестр' : 'показатели'}. Столбцы: ` + Object.entries(preview.mapped).map(([f, c]) => `${f} → «${preview.headers[c]}»`).join(', ')));
    if (preview.errors.length) previewHost.appendChild(h('div', { class: 'err-box' }, h('b', {}, 'Ошибки: '), preview.errors.map(e => `строка ${e.row}: ${e.error}`).join('; ')));
    const rows = preview.rows;
    previewHost.appendChild(h('div', { class: 'tbl-scroll' }, h('table', {},
      h('tr', {}, ...Object.keys(rows[0] || { row: '' }).map(x => h('th', {}, x))),
      ...rows.slice(0, 200).map(r => h('tr', {}, ...Object.values(r).map(v => h('td', { class: 'small' }, typeof v === 'object' ? '' : String(v ?? ''))))))));
    const force = h('input', { type: 'checkbox' });
    previewHost.appendChild(h('div', { style: 'margin-top:10px;display:flex;gap:10px;align-items:center' },
      preview.already_imported && h('label', {}, force, ' Принудительная перезапись'),
      h('button', { class: 'btn primary', onclick: async () => {
        try {
          const r = await api('/import/commit', { body: { kind: preview.kind, rows: preview.rows, file_hash: preview.file_hash, file_name: preview.file_name, force: force.checked ? 1 : 0 } });
          toast(`Импортировано строк: ${r.rows}, создано новых партнёров: ${r.created}`);
          route();
        } catch (e) { toast(e.message, true); }
      } }, `Подтвердить импорт (${rows.length} строк)`)));
  }
}

// ---------- settings ----------
async function pageSettings(main) {
  main.appendChild(h('h1', {}, 'Настройки'));
  await loadSettings();
  // thresholds
  const th = {
    green: h('input', { type: 'number', class: 'num', value: SETTINGS.plan_green || 100 }),
    yellow: h('input', { type: 'number', class: 'num', value: SETTINGS.plan_yellow || 70 }),
    cert: h('input', { value: SETTINGS.cert_warn_days || '90,30,7' }),
    health: h('textarea', { rows: 3 }, SETTINGS.health_weights || '{}'),
    active: h('input', { value: SETTINGS.active_clients_rule || '', style: 'width:100%' }),
  };
  main.appendChild(h('div', { class: 'card' }, h('h3', { style: 'margin:0 0 8px' }, 'Пороги выполнения плана и уведомления'),
    h('div', { class: 'form' },
      h('div', { class: 'f' }, h('label', {}, 'Зелёный — от %,'), th.green),
      h('div', { class: 'f' }, h('label', {}, 'Жёлтый — от %,'), th.yellow),
      h('div', { class: 'f' }, h('label', {}, 'Дней до конца сертификата (через запятую)'), th.cert),
      h('div', { class: 'f full' }, h('label', {}, 'Веса Health Score (JSON)'), th.health),
      h('div', { class: 'f full' }, h('label', {}, 'Определение «активного клиента» (методика)'), th.active)),
    h('div', { style: 'margin-top:10px' }, h('button', { class: 'btn primary', onclick: async () => {
      try {
        JSON.parse(th.health.value);
      } catch (e) { return toast('Веса Health Score — некорректный JSON', true); }
      await api('/settings', { method: 'PUT', body: { plan_green: th.green.value, plan_yellow: th.yellow.value, cert_warn_days: th.cert.value, health_weights: th.health.value, active_clients_rule: th.active.value } });
      toast('Сохранено'); loadSettings();
    } }, 'Сохранить'))));
  // statuses
  main.appendChild(h('h2', {}, 'Справочник статусов партнёров'));
  const stsHost = h('div'); main.appendChild(stsHost);
  async function renderStatuses() {
    const sts = await api('/statuses');
    stsHost.innerHTML = '';
    const ns = h('input', { placeholder: 'Новый статус' });
    stsHost.appendChild(h('div', { class: 'filters' }, ns, h('button', { class: 'btn small primary', onclick: async () => {
      if (!ns.value) return;
      await api('/statuses', { body: { name: ns.value, sort_order: sts.length } });
      renderStatuses();
    } }, 'Добавить')));
    stsHost.appendChild(h('div', { class: 'tbl-scroll' }, h('table', {},
      h('tr', {}, ...['Порядок','Название',''].map(x => h('th', {}, x))),
      ...sts.map(s => h('tr', {}, h('td', {}, s.sort_order), h('td', {}, statBadge(s.name)),
        h('td', {}, h('button', { class: 'btn small danger', onclick: async () => {
          try { await api('/statuses/' + s.id, { method: 'DELETE' }); renderStatuses(); } catch (e) { toast(e.message, true); }
        } }, 'Удалить')))))));
  }
  await renderStatuses();
  // password
  const pw = { old: h('input', { type: 'password' }), n1: h('input', { type: 'password' }), n2: h('input', { type: 'password' }) };
  main.appendChild(h('h2', {}, 'Смена пароля'));
  main.appendChild(h('div', { class: 'card' }, h('div', { class: 'form' },
    h('div', { class: 'f' }, h('label', {}, 'Текущий пароль'), pw.old),
    h('div', { class: 'f' }, h('label', {}, 'Новый пароль'), pw.n1),
    h('div', { class: 'f' }, h('label', {}, 'Повторите новый'), pw.n2)),
    h('div', { style: 'margin-top:10px' }, h('button', { class: 'btn primary', onclick: async () => {
      if (pw.n1.value !== pw.n2.value) return toast('Пароли не совпадают', true);
      try { await api('/password', { body: { old: pw.old.value, new: pw.n1.value } }); toast('Пароль изменён'); pw.old.value = pw.n1.value = pw.n2.value = ''; } catch (e) { toast(e.message, true); }
    } }, 'Сменить пароль'))));
  // backup/restore
  const restFile = h('input', { type: 'file', accept: '.db' });
  main.appendChild(h('h2', {}, 'Резервное копирование'));
  main.appendChild(h('div', { class: 'card' },
    h('button', { class: 'btn', onclick: () => dl('', '/api/backup') }, 'Скачать копию БД'), ' ',
    restFile, ' ',
    h('button', { class: 'btn danger', onclick: async () => {
      if (!restFile.files[0] || !confirm('ВНИМАНИЕ: текущие данные будут заменены резервной копией. Продолжить?')) return;
      const fd = new FormData(); fd.append('file', restFile.files[0]);
      try { const r = await api('/restore', { body: fd }); toast(r.note || 'Восстановлено. Перезапустите приложение.'); } catch (e) { toast(e.message, true); }
    } }, 'Восстановить из копии')));
  // audit
  main.appendChild(h('h2', {}, 'Журнал изменений'));
  const audit = await api('/audit?limit=150');
  main.appendChild(h('div', { class: 'tbl-scroll' }, h('table', {},
    h('tr', {}, ...['Дата','Пользователь','Объект','ID','Действие','Детали'].map(x => h('th', {}, x))),
    ...audit.map(x => h('tr', {}, h('td', {}, x.created_at), h('td', {}, x.username || ''), h('td', {}, x.entity), h('td', {}, x.entity_id), h('td', {}, x.action), h('td', { class: 'small muted' }, (x.details || '').slice(0, 160)))))));
}

// ---------- router ----------
async function route() {
  Object.values(CHARTS).forEach(c => c.destroy());
  CHARTS = {};
  const hash = location.hash.slice(1);
  const [page, param] = hash.split('/');
  if (!TOKEN_OK) {
    try { const w = await api('/whoami'); TOKEN_OK = w.authed; } catch (e) { TOKEN_OK = false; }
  }
  if (!TOKEN_OK) return showLogin();
  try { await loadSettings(); } catch (e) { }
  const pages = {
    '': pageDashboard, partners: pagePartners, funnel: pageFunnel, plans: pagePlans,
    finance: pageFinance, analytics: pageAnalytics, tasks: pageTasks, reports: pageReports,
    import: pageImport, settings: pageSettings,
  };
  if (page === 'partner' && param) return shell(main => pagePartner(main, param).catch(e => toast(e.message, true)));
  const fn = pages[page] ?? pageDashboard;
  shell(async main => {
    main.innerHTML = '<div class="muted">Загрузка…</div>';
    try { await fn(main); } catch (e) { main.innerHTML = ''; main.appendChild(h('div', { class: 'err-box' }, e.message)); }
  });
}
window.addEventListener('hashchange', route);
route();
