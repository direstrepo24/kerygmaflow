//! Self-contained mobile-first remote control web UI served at `/control`.

pub const CONTROL_HTML: &str = r#"<!doctype html>
<html lang="es">
<head>
<meta charset="utf-8" />
<meta name="viewport" content="width=device-width,initial-scale=1,maximum-scale=1,user-scalable=no,viewport-fit=cover" />
<meta name="apple-mobile-web-app-capable" content="yes" />
<meta name="apple-mobile-web-app-status-bar-style" content="black-translucent" />
<title>KerygmaFlow Control</title>
<style>
  :root {
    --bg: #0B0E14;
    --card: #161B22;
    --card2: #1E293B;
    --border: #263244;
    --fg: #F8FAFC;
    --muted: #94A3B8;
    --gold: #F59E0B;
    --blue: #1D4ED8;
    --teal: #0F766E;
    --red: #B91C1C;
  }
  * { box-sizing: border-box; -webkit-tap-highlight-color: transparent; }
  html, body {
    margin: 0; padding: 0; height: 100%; width: 100%;
    background: var(--bg); color: var(--fg);
    font-family: -apple-system, BlinkMacSystemFont, "SF Pro Text", "Segoe UI", Roboto, sans-serif;
    overflow: hidden;
  }
  .app {
    display: flex; flex-direction: column; height: 100dvh;
    padding-top: env(safe-area-inset-top);
    padding-bottom: env(safe-area-inset-bottom);
  }
  header {
    display: flex; align-items: center; justify-content: space-between;
    padding: 10px 14px; background: #10151E; border-bottom: 1px solid var(--border);
  }
  .brand { font-weight: 700; font-size: 16px; letter-spacing: -0.01em; }
  .dot {
    display: inline-flex; align-items: center; gap: 6px;
    font-size: 12px; color: var(--muted);
  }
  .dot::before {
    content: ""; width: 8px; height: 8px; border-radius: 50%; background: #EF4444;
  }
  .dot.ok::before { background: #10B981; }
  .live-card {
    margin: 10px 12px 6px; padding: 12px 14px; border-radius: 12px;
    background: linear-gradient(145deg, #161B22, #111827);
    border: 1px solid var(--border); min-height: 76px;
  }
  .live-tag {
    font-size: 10px; font-weight: 700; letter-spacing: 0.08em;
    color: var(--gold); text-transform: uppercase; margin-bottom: 4px;
  }
  .live-text {
    font-size: 15px; line-height: 1.35; color: var(--fg);
    display: -webkit-box; -webkit-line-clamp: 3; -webkit-box-orient: vertical; overflow: hidden;
  }
  .controls {
    display: grid; grid-template-columns: 1fr 1fr; gap: 8px;
    padding: 6px 12px;
  }
  .controls-3 {
    display: grid; grid-template-columns: 1.2fr 1fr 1fr; gap: 8px;
    padding: 0 12px 8px;
  }
  button {
    border: 0; border-radius: 10px; padding: 13px 10px;
    font-size: 14px; font-weight: 600; color: #fff;
    background: var(--card2); cursor: pointer; touch-action: manipulation;
  }
  button:active { transform: scale(0.97); opacity: 0.9; }
  .btn-primary { background: var(--blue); }
  .btn-gold { background: var(--gold); color: #0B0E14; }
  .btn-teal { background: var(--teal); }
  .btn-red { background: var(--red); }
  .tabs {
    display: grid; grid-template-columns: 1fr 1fr; gap: 6px;
    padding: 4px 12px 8px;
  }
  .tab {
    padding: 9px; border-radius: 8px; font-size: 13px;
    background: var(--card); color: var(--muted); border: 1px solid var(--border);
  }
  .tab.active { background: var(--blue); color: #fff; border-color: var(--blue); }
  .panel {
    flex: 1; overflow-y: auto; padding: 0 12px 14px;
    -webkit-overflow-scrolling: touch;
  }
  .hidden { display: none; }
  .search-box {
    width: 100%; padding: 12px 14px; border-radius: 10px;
    border: 1px solid var(--border); background: var(--card);
    color: var(--fg); font-size: 16px; outline: none; margin-bottom: 10px;
  }
  .search-box:focus { border-color: var(--gold); }
  .item {
    padding: 11px 12px; margin-bottom: 8px; border-radius: 10px;
    background: var(--card); border: 1px solid var(--border);
  }
  .item.active { border-color: var(--gold); background: #1B2433; }
  .item-top { display: flex; justify-content: space-between; align-items: center; gap: 8px; }
  .item-title { font-weight: 600; font-size: 14px; color: var(--fg); }
  .badge {
    font-size: 10px; font-weight: 700; padding: 2px 7px; border-radius: 99px;
    background: #3B2F0B; color: var(--gold);
  }
  .item-sub { font-size: 12px; color: var(--muted); margin-top: 3px; line-height: 1.3; }
</style>
</head>
<body>
<div class="app">
  <header>
    <div class="brand">KerygmaFlow Remote</div>
    <div id="status" class="dot">Conectando…</div>
  </header>

  <div class="live-card">
    <div id="liveTag" class="live-tag">EN VIVO</div>
    <div id="liveText" class="live-text">Esperando estado del Stage…</div>
  </div>

  <div class="controls">
    <button class="btn-primary" onclick="cmd('/api/prev')">◀ Anterior</button>
    <button class="btn-primary" onclick="cmd('/api/next')">Siguiente ▶</button>
  </div>
  <div class="controls-3">
    <button onclick="cmd('/api/clear')">↩ Volver a Slide</button>
    <button class="btn-teal" onclick="cmd('/api/freeze')">❄ Freeze</button>
    <button class="btn-red" onclick="cmd('/api/blackout')">⬛ Blackout</button>
  </div>

  <div class="tabs">
    <button id="tabBible" class="tab active" onclick="showTab('bible')">📖 Biblia</button>
    <button id="tabSlides" class="tab" onclick="showTab('slides')">🎞 Guion</button>
  </div>

  <div id="panelBible" class="panel">
    <input id="q" class="search-box" type="search" placeholder="Buscar cita o frase (ej. Hebreos 11:1, certeza)..." oninput="debouncedSearch()" />
    <div id="results"></div>
  </div>

  <div id="panelSlides" class="panel hidden">
    <div id="slides"></div>
  </div>
</div>

<script>
let timer = null;
function showTab(which) {
  document.getElementById('panelBible').classList.toggle('hidden', which !== 'bible');
  document.getElementById('panelSlides').classList.toggle('hidden', which !== 'slides');
  document.getElementById('tabBible').classList.toggle('active', which === 'bible');
  document.getElementById('tabSlides').classList.toggle('active', which === 'slides');
  if (which === 'slides') loadScenes();
}
async function cmd(url, body) {
  try {
    await fetch(url, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: body ? JSON.stringify(body) : '{}'
    });
  } catch (e) {}
}
function debouncedSearch() {
  clearTimeout(timer);
  timer = setTimeout(runSearch, 180);
}
async function runSearch() {
  const q = document.getElementById('q').value.trim();
  const box = document.getElementById('results');
  if (!q) { box.innerHTML = ''; return; }
  try {
    const r = await fetch('/api/search?q=' + encodeURIComponent(q));
    const list = await r.json();
    box.innerHTML = list.map(s => `
      <div class="item" onclick="cmd('/api/project', {start_id:${s.start_id}, end_id:${s.end_id}})">
        <div class="item-top">
          <div class="item-title">${esc(s.reference_label)}</div>
          ${s.in_sermon ? '<span class="badge">★ Sermón</span>' : ''}
        </div>
        <div class="item-sub">${esc(s.preview_text)}</div>
      </div>
    `).join('') || '<div class="item-sub">Sin coincidencias</div>';
  } catch (e) {}
}
async function loadScenes() {
  const box = document.getElementById('slides');
  try {
    const r = await fetch('/api/scenes');
    const list = await r.json();
    box.innerHTML = list.map(s => `
      <div class="item" onclick="cmd('/api/jump', {index:${s.index}})">
        <div class="item-top">
          <div class="item-title">${s.index + 1}. ${esc(s.title)}</div>
          <span class="badge">${esc(s.media_kind)}</span>
        </div>
        <div class="item-sub">${esc(s.subtitle)}</div>
      </div>
    `).join('');
  } catch (e) {}
}
function esc(s) {
  return String(s || '').replace(/[&<>"']/g, c => ({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[c]));
}
function connectWs() {
  const proto = location.protocol === 'https:' ? 'wss:' : 'ws:';
  const ws = new WebSocket(`${proto}//${location.host}/ws`);
  const st = document.getElementById('status');
  ws.onopen = () => { st.textContent = 'Conectado'; st.classList.add('ok'); loadScenes(); };
  ws.onclose = () => { st.textContent = 'Reconectando…'; st.classList.remove('ok'); setTimeout(connectWs, 1500); };
  ws.onmessage = ev => {
    try {
      const p = JSON.parse(ev.data);
      const tag = document.getElementById('liveTag');
      const txt = document.getElementById('liveText');
      if (p.passage_ref && p.verses && p.verses.length) {
        tag.textContent = `EN VIVO · ${p.passage_ref} (${p.translation || 'RVR1960'})`;
        txt.textContent = p.verses.map(v => v.text).join(' ');
      } else {
        tag.textContent = 'EN VIVO · DIAPOSITIVA';
        txt.textContent = p.scene_title || p.scene_subtitle || 'Listo';
      }
    } catch (e) {}
  };
}
connectWs();
</script>
</body>
</html>
"#;
