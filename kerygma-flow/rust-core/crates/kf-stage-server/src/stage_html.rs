//! Self-contained offline `/stage` browser view replicating all 4 KerygmaFlow templates over WebSocket.
//! Responsive for both mobile portrait/landscape screens and 16:9 auditorium projectors.

pub const STAGE_HTML: &str = r##"<!DOCTYPE html>
<html lang="es">
<head>
<meta charset="UTF-8" />
<meta name="viewport" content="width=device-width, initial-scale=1.0, maximum-scale=1.0, user-scalable=no" />
<title>KerygmaFlow Stage</title>
<style>
  * { box-sizing: border-box; margin: 0; padding: 0; }
  html, body {
    width: 100%; height: 100%; overflow: hidden;
    background: #0B0E14;
    -webkit-font-smoothing: antialiased;
    text-rendering: optimizeLegibility;
  }
  #stage {
    width: 100vw; height: 100dvh;
    display: flex; flex-direction: column; justify-content: center;
    transition: background 0.35s ease, color 0.35s ease;
    cursor: pointer;
  }
  #content {
    width: 100%;
    max-width: 1400px;
    margin: 0 auto;
    transition: opacity 0.22s ease;
    word-wrap: break-word;
    overflow-wrap: break-word;
  }
  .verse-num {
    font-size: 0.50em;
    font-weight: 700;
    vertical-align: super;
    margin-right: 0.24em;
    opacity: 0.85;
  }
  .word {
    display: inline;
    transition: color 0.12s ease, background-color 0.12s ease, opacity 0.12s ease;
    border-radius: 5px;
    padding: 0.04em 0.10em;
    box-decoration-break: clone;
    -webkit-box-decoration-break: clone;
  }
  .ref-row {
    display: inline-flex;
    align-items: center;
    gap: 12px;
    margin-top: clamp(16px, 3vh, 32px);
    letter-spacing: 0.08em;
    text-transform: uppercase;
    font-weight: 600;
  }
  .accent-bar { width: clamp(28px, 4vw, 48px); height: 2px; border-radius: 2px; }
  #status {
    position: fixed; bottom: 10px; right: 14px;
    font-family: -apple-system, BlinkMacSystemFont, sans-serif;
    font-size: 11px; opacity: 0.32; color: #fff;
    pointer-events: none;
  }
</style>
</head>
<body>
  <div id="stage" title="Doble toque para pantalla completa"><div id="content"></div></div>
  <div id="status">Conectando…</div>
<script>
const PALETTES = {
  CinematicStory: {
    bg: 'radial-gradient(circle at 50% 42%, #1C2333 0%, #0B0E14 62%, #05070B 100%)',
    text: '#F5F1E8', dim: 'rgba(245,241,232,0.34)', ref: '#E2B659', num: 'rgba(226,182,89,0.72)',
    hl: '#FFE08A', hlBg: 'rgba(245,185,66,0.26)', accent: 'rgba(226,182,89,0.65)', shadow: '0 3px 14px rgba(0,0,0,0.70)'
  },
  ExpositoryEditorial: {
    bg: 'linear-gradient(180deg, #F9F5EE 0%, #EFE8DC 100%)',
    text: '#1D2128', dim: 'rgba(29,33,40,0.32)', ref: '#7B4B2A', num: '#9A6B4A',
    hl: '#8C3B16', hlBg: 'rgba(212,135,59,0.24)', accent: 'rgba(123,75,42,0.42)', shadow: 'none'
  },
  PureMinimal: {
    bg: '#000000',
    text: '#FFFFFF', dim: 'rgba(255,255,255,0.28)', ref: 'rgba(255,255,255,0.72)', num: 'rgba(255,255,255,0.52)',
    hl: '#FFFFFF', hlBg: 'rgba(255,255,255,0.26)', accent: 'rgba(255,255,255,0.36)', shadow: 'none'
  },
  HighContrastStage: {
    bg: 'linear-gradient(180deg, #05070A 0%, #0D111A 100%)',
    text: '#FFFFFF', dim: 'rgba(255,255,255,0.32)', ref: '#FFE047', num: 'rgba(255,224,71,0.85)',
    hl: '#FFE047', hlBg: 'rgba(255,224,71,0.28)', accent: 'rgba(255,224,71,0.85)', shadow: '0 4px 12px rgba(0,0,0,0.92)'
  }
};

function fontCss(f) {
  return (f === 'EditorialSerif' || f === 'DisplaySerif')
    ? 'Georgia, "Iowan Old Style", "Palatino Linotype", serif'
    : '-apple-system, BlinkMacSystemFont, "SF Pro Display", "Segoe UI", Roboto, sans-serif';
}

function responsiveFontPx(wordCount, scale) {
  const minDim = Math.min(window.innerWidth, window.innerHeight);
  const ratio = wordCount <= 18 ? 0.068 : wordCount <= 35 ? 0.054 : wordCount <= 60 ? 0.044 : wordCount <= 95 ? 0.036 : 0.030;
  return Math.max(18, Math.min(78, Math.round(minDim * ratio * scale)));
}

let lastData = null;

function render(data) {
  lastData = data;
  const stage = document.getElementById('stage');
  const content = document.getElementById('content');
  const t = data.theme;
  const p = PALETTES[t.template_id] || PALETTES.CinematicStory;
  const align = t.alignment === 'Left' ? 'left' : t.alignment === 'Right' ? 'right' : 'center';
  const pad = Math.max(4, Math.round((t.safe_margin || 0.07) * 100));

  stage.style.background = p.bg;
  stage.style.padding = `${pad}vh ${pad}vw`;
  stage.style.fontFamily = fontCss(t.font_family);
  stage.style.textAlign = align;
  stage.style.color = p.text;

  if (data.verses && data.verses.length > 0) {
    const hlSet = new Set(data.highlighted_words || []);
    const hasHl = hlSet.size > 0;
    let totalWords = 0;
    data.verses.forEach(v => totalWords += v.text.trim().split(/\s+/).length);
    const fontPx = responsiveFontPx(totalWords, t.font_scale || 1.0);

    let html = `<div style="font-size:${fontPx}px; line-height:${t.line_height || 1.45}; text-shadow:${p.shadow};">`;
    let gIdx = 0;
    data.verses.forEach((v, vi) => {
      if (data.verses.length > 1 || t.template_id === 'ExpositoryEditorial') {
        html += `<span class="verse-num" style="color:${p.num}">${v.verse}</span>`;
      }
      const words = v.text.trim().split(/\s+/);
      words.forEach((w, wi) => {
        const isHl = hlSet.has(gIdx);
        let style = `color:${p.text};`;
        if (isHl && t.highlight_style === 'WarmGlow') {
          style = `color:${p.hl}; background:${p.hlBg}; font-weight:700;`;
        } else if (isHl && t.highlight_style === 'UnderlineAnimated') {
          style = `color:${p.hl}; font-weight:600; text-decoration:underline; text-decoration-thickness:3px; text-underline-offset:6px;`;
        } else if (isHl && t.highlight_style === 'FocusDim') {
          style = `color:${p.text}; font-weight:700;`;
        } else if (hasHl && t.highlight_style === 'FocusDim') {
          style = `color:${p.dim};`;
        }
        html += `<span class="word" style="${style}">${w}</span>`;
        if (wi < words.length - 1) html += ' ';
        gIdx++;
      });
      if (vi < data.verses.length - 1) html += ' &nbsp; ';
    });
    html += `</div>`;
    const refPx = Math.max(13, Math.min(26, Math.round(fontPx * 0.44)));
    html += `<div class="ref-row" style="color:${p.ref}; font-size:${refPx}px;">
      <span class="accent-bar" style="background:${p.accent}"></span>
      <span>${data.passage_ref || ''} · ${data.translation || 'RVR1960'}</span>
    </div>`;
    if (data.original_study && data.original_study.original) {
      const os = data.original_study;
      const osTitlePx = Math.max(15, Math.min(28, Math.round(fontPx * 0.48)));
      const osSubPx = Math.max(12, Math.min(20, Math.round(fontPx * 0.34)));
      const head = os.spanish && os.spanish !== os.original
        ? `«${os.spanish}» &nbsp;→&nbsp; ${os.original} (${os.transliteration}) [${os.strong}]`
        : `${os.language} · ${os.original} (${os.transliteration}) [${os.strong}]`;
      html += `<div style="margin:clamp(14px,2.6vh,28px) auto 0; max-width:980px; background:#1E293B; border-radius:12px; padding:clamp(10px,1.8vh,18px) clamp(16px,2.4vw,28px); text-align:center; box-shadow:0 8px 24px rgba(0,0,0,0.35);">
        <div style="font-size:${osTitlePx}px; font-weight:700; color:#F59E0B;">${head}</div>
        <div style="margin-top:6px; font-size:${osSubPx}px; line-height:1.4; color:#E2E8F0;">${os.meaning || ''}</div>
      </div>`;
    }
    content.innerHTML = html;
  } else if (data.image_url) {
    stage.style.padding = '0';
    stage.style.background = '#000000';
    content.style.maxWidth = '100vw';
    content.innerHTML = `<img src="${data.image_url}" alt="Slide" style="width:100vw;height:100dvh;object-fit:contain;display:block;" />`;
  } else {
    content.style.maxWidth = '1400px';
    const minDim = Math.min(window.innerWidth, window.innerHeight);
    const titlePx = Math.max(24, Math.min(72, Math.round(minDim * 0.072 * (t.font_scale || 1))));
    const subPx = Math.max(14, Math.min(30, Math.round(titlePx * 0.44)));
    content.innerHTML = `
      <div style="font-size:${titlePx}px; font-weight:600; line-height:1.18; text-shadow:${p.shadow};">${data.scene_title || 'KerygmaFlow'}</div>
      <div style="width:84px; height:2px; background:${p.accent}; margin:18px ${align === 'center' ? 'auto' : align === 'right' ? '0 0 auto' : '0'};"></div>
      <div style="font-size:${subPx}px; color:${p.ref};">${data.scene_subtitle || ''}</div>
    `;
  }
}

document.getElementById('stage').addEventListener('dblclick', () => {
  if (!document.fullscreenElement) {
    document.documentElement.requestFullscreen?.().catch(() => {});
  } else {
    document.exitFullscreen?.().catch(() => {});
  }
});

window.addEventListener('resize', () => { if (lastData) render(lastData); });

function connect() {
  const status = document.getElementById('status');
  const proto = location.protocol === 'https:' ? 'wss:' : 'ws:';
  const ws = new WebSocket(`${proto}//${location.host}/ws`);
  ws.onopen = () => { status.textContent = 'En vivo'; };
  ws.onmessage = (ev) => { try { render(JSON.parse(ev.data)); } catch (_) {} };
  ws.onclose = () => { status.textContent = 'Reconectando…'; setTimeout(connect, 1000); };
}
connect();
</script>
</body>
</html>
"##;
