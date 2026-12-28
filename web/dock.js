const d = document.querySelector('.dock'), items = [...d.children];
const quieto = matchMedia('(prefers-reduced-motion: reduce)');
// los centros se miden en reposo: medirlos agrandados haría temblar el dock
let c = [], z = 54;
const medir = () => { items.forEach(a => a.style.removeProperty('--w')); const r = items.map(a => a.getBoundingClientRect()); z = r[0].width; c = r.map(x => x.left + x.width / 2); };
d.addEventListener('pointerenter', e => { if (e.pointerType === 'mouse' && !quieto.matches && !c.length) medir(); });
d.addEventListener('pointermove', e => {
  if (!c.length) return;
  items.forEach((a, i) => { const t = Math.min(1, Math.abs(e.clientX - c[i]) / (z * 2.4)); a.style.setProperty('--w', z * (1 + .62 * Math.cos(t * Math.PI / 2) ** 2) + 'px'); });
});
d.addEventListener('pointerleave', () => { items.forEach(a => a.style.removeProperty('--w')); });
addEventListener('resize', () => { c = []; });
const h = document.getElementById('h'), f = document.getElementById('f'), l = document.documentElement.lang;
const hora = () => { const n = new Date(); h.textContent = n.toLocaleTimeString(l, { hour: '2-digit', minute: '2-digit', hour12: false }); const t = n.toLocaleDateString(l, { weekday: 'long', day: 'numeric', month: 'long' }); f.textContent = t[0].toUpperCase() + t.slice(1); };
hora(); setInterval(hora, 5000);
