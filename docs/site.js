// Three things: the evening at the top follows the scroll, the page speaks
// English or Italian, and the downloads point at the newest release.

const $ = (q, el = document) => el.querySelector(q);
const $$ = (q, el = document) => [...el.querySelectorAll(q)];
const clamp = (v, lo = 0, hi = 1) => Math.min(hi, Math.max(lo, v));

/* ---- The evening ---- */

const stage = $('.stage'), scene = $('.scene'), sky = $$('.sky'), shots = $$('.shots img'), names = $$('.themes button');
const still = matchMedia('(prefers-reduced-motion: reduce)');
// How much of the scroll lifts the window, and how much each theme takes (in screens).
const RISE = 0.6, STEP = 0.48;
let picked = 0;

// The window waits just below the text, however long that is.
function place() {
  const intro = $('.intro'), room = innerWidth > 680 ? 34 : 112;
  scene.style.setProperty('--peek', `${Math.max(innerHeight * 0.64, intro.offsetTop + intro.offsetHeight + room)}px`);
}

const stars = $('.stars');
{
  // The same sky on every visit.
  let n = 7;
  const rnd = () => (n = (n * 16807) % 2147483647) / 2147483647;
  const dots = Array.from({ length: 130 }, () => {
    const y = rnd() ** 1.5 * 82, size = rnd() < 0.12 ? 1.5 : 0.9;
    return `<circle cx="${(rnd() * 100).toFixed(2)}%" cy="${y.toFixed(2)}%" r="${size}" opacity="${(0.35 + rnd() * 0.6).toFixed(2)}"/>`;
  });
  stars.innerHTML = `<svg width="100%" height="100%" fill="#fff">${dots.join('')}</svg>`;
}

function light(rise, s) {
  scene.style.setProperty('--rise', rise);
  scene.style.setProperty('--s', s);
  scene.classList.toggle('gone', rise > 0.7);
  scene.classList.toggle('up', rise > 0.7);
  for (let i = 0; i < sky.length; i++) {
    for (const layer of [sky[i], shots[i]]) {
      layer.style.opacity = i ? clamp(s - i + 1) : 1;
      // (What the next one covers is hidden, or its colour shows at the edges.)
      layer.style.visibility = s >= i + 1 || s <= i - 1 ? 'hidden' : 'visible';
    }
  }
  stars.style.opacity = clamp((s - 1) / 2) * 0.9;
  // The moon comes up red behind the window, then climbs and pales.
  const up = clamp(s - 1), high = clamp((s - 2) / 2);
  const moon = $('.moonrise');
  moon.style.opacity = clamp((s - 1) * 4);
  // (On a narrow screen it stays low, clear of the header.)
  moon.style.transform = innerWidth > 860 ? `translate(${high * 60}%, ${20 - up * 72 - high * 22}%)` : `translate(${high * 60}%, ${20 - up * 72}%)`;
  moon.style.setProperty('--moon', `color-mix(in srgb, #f3e6d2 ${Math.round(high * 100)}%, #c3201a)`);
  const now = Math.round(s);
  names.forEach((b, i) => b.setAttribute('aria-pressed', i === now));
}

function follow() {
  $('.top').classList.toggle('scrolled', scrollY > (still.matches ? 40 : stage.offsetHeight - innerHeight - 40));
  if (still.matches) return light(1, picked);
  const y = clamp(scrollY - stage.offsetTop, 0, stage.offsetHeight) / innerHeight;
  const t = clamp((y - RISE) / STEP, 0, 4);
  // Each theme rests a moment before the next one comes in.
  const step = Math.floor(t), part = clamp((t - step - 0.3) / 0.55);
  light(clamp(y / RISE), Math.min(4, step + part * part * (3 - 2 * part)));
}

names.forEach((b, i) => b.addEventListener('click', () => {
  picked = i;
  if (still.matches) return follow();
  scrollTo({ top: stage.offsetTop + (RISE + STEP * (i + (i ? 0.02 : 0))) * innerHeight });
}));

let asked = false;
const ask = () => { if (!asked) { asked = true; requestAnimationFrame(() => { asked = false; follow(); }); } };
addEventListener('scroll', ask, { passive: true });
addEventListener('resize', () => { place(); ask(); });
document.fonts.ready.then(place);
still.addEventListener('change', ask);
follow();

/* ---- The channel list: unread until you've been there ---- */

const rooms = $$('.channels a').map(a => [a, $(a.getAttribute('href'))]);
rooms.forEach(([a]) => a.classList.add('unread'));
function read() {
  let here = null;
  for (const [a, room] of rooms) {
    const { top, bottom } = room.getBoundingClientRect();
    if (top < innerHeight * 0.55) a.classList.remove('unread');
    if (top < innerHeight * 0.55 && bottom > 120) here = a;
  }
  for (const [a] of rooms) {
    a.classList.toggle('here', a === here);
    a === here ? a.setAttribute('aria-current', 'true') : a.removeAttribute('aria-current');
  }
}
addEventListener('scroll', read, { passive: true });
read();

/* ---- Copy ---- */

$$('.copy').forEach(b => b.addEventListener('click', async () => {
  const code = $('code', b.parentElement).cloneNode(true);
  $$('samp', code).forEach(s => s.remove());
  try {
    await navigator.clipboard.writeText(code.textContent.trim());
    b.textContent = say('copied');
  } catch {
    b.textContent = say('copyFailed');
  }
  setTimeout(() => { b.textContent = say('copy'); }, 1800);
}));

/* ---- English and Italian ---- */

const IT = {
  skip: 'Vai alle funzioni',
  'nav.features': 'Funzioni', 'nav.privacy': 'Privacy', 'nav.download': 'Scarica',
  'hero.title': 'Discord, dopo il tramonto.',
  'hero.lead': 'Crepuscolo è un client Discord nativo per Linux e Windows. È scritto in Rust, senza Electron, e si usa come il Discord che conosci.',
  'hero.download': 'Scarica', 'hero.source': 'Leggi il codice sorgente',
  'hero.note': 'Non è ufficiale. Discord può sospendere gli account che lo usano: <a href="#risk">leggi prima qui</a>.',
  'themes.label': 'Temi', 'themes.caption': 'Cinque temi colorati di Discord, come li mostra Crepuscolo.',
  'features.title': 'Tutto è dove l’hai lasciato.',
  'features.lead': 'La disposizione, le icone e i menu di Discord, disegnati in modo nativo. Un solo colore d’accento, preso dal tuo tema, e animazioni brevi che puoi disattivare.',
  'ch.chat': 'chat', 'ch.servers': 'server', 'ch.calls': 'chiamate',
  'chat.title': 'Chat',
  'chat.1': 'Risposte, modifiche, reazioni, sondaggi, thread e forum. Messaggi vocali, da registrare e da ascoltare. Comandi slash e selettori per emoji, GIF e sticker.',
  'chat.2': 'Ogni canale conserva la sua bozza, e la posta in arrivo raccoglie i messaggi non letti, le menzioni e ciò che hai salvato per dopo.',
  'servers.title': 'Server',
  'servers.1': 'Scoprine di nuovi, rispondi alle domande quando entri, poi scegli canali e ruoli.',
  'servers.2': 'Crea, modifica, avvia e termina gli eventi, anche quelli che si ripetono ogni settimana.',
  'calls.title': 'Chiamate',
  'calls.1': 'Soppressione del rumore, cancellazione dell’eco, un volume per ogni persona e la crittografia end-to-end di Discord. Videocamera, canali stage e condivisione dello schermo fino a 60 fps.',
  'calls.2': '«Play Sounds in My Voice» manda la soundboard insieme al microfono, così la sente anche chi l’ha abbassata.',
  'plugins.1': 'Ce ne sono 60 già inclusi, molti dei quali sono versioni native di plugin famosi di Vencord. Tieni leggibili i messaggi eliminati, togli i tracker dai link che mandi o salva le risposte che scrivi spesso.',
  'plugins.2': 'Funzionano anche i temi di Vencord e BetterDiscord: ne riprende i colori, non la disposizione.',
  'linux.1': 'Crepuscolo nasce e si usa su Linux. Parte all’accesso, conserva la sessione nel portachiavi del desktop e, su Wayland, condivide lo schermo con la finestra del tuo desktop.',
  'linux.2': 'La versione Windows viene dallo stesso codice e supera gli stessi test, ma è meno usata ogni giorno.',
  'privacy.title': 'Il tuo accesso resta tra te e Discord.',
  'privacy.1t': 'La pagina di accesso è di Discord', 'privacy.1': 'Accedi sulla pagina di Discord, in un browser incorporato che si chiude appena sei dentro.',
  'privacy.2t': 'Nel tuo portachiavi', 'privacy.2': 'La sessione è salvata nel portachiavi del desktop o in Gestione credenziali di Windows, e viene mandata solo a Discord.',
  'privacy.3t': 'Nessuna telemetria', 'privacy.3': 'Crepuscolo non ha un server suo e non chiama gli indirizzi di tracciamento di Discord. <a href="https://github.com/crepuscolohh/crepuscolo#privacy-and-security">Guarda a cosa si collega</a>.',
  'privacy.4t': 'Compilato in pubblico', 'privacy.4': 'GitHub compila e prova ogni file a partire dal codice pubblico. Ognuno ha un checksum, così puoi controllare ciò che hai scaricato:',
  'risk.title': 'Discord può sospenderti l’account per questo.',
  'risk.1': 'È già successo. A dicembre 2026 un account usato con Crepuscolo è stato sospeso per attività sospetta. Poi è stato ripristinato, ma Discord rifiuta ancora i suoi accessi da Crepuscolo, e non sappiamo di preciso che cosa l’abbia causato.',
  'risk.2': 'Crepuscolo non è ufficiale e i client di terze parti violano i Termini di servizio di Discord. Non usarlo con un account che non puoi permetterti di perdere.',
  'risk.3': 'Per dare un’occhiata senza account, avvia la demo. Server e persone sono inventati, e non accede mai a Discord.',
  'download.title': 'Scarica Crepuscolo', 'download.tar': 'Altre distribuzioni Linux', 'download.setup': 'Linux, con installer', 'download.exe': 'Windows 10 e 11',
  'download.note': 'Per PC Intel e AMD a 64 bit. Crepuscolo non si aggiorna da solo: per aggiornarlo, installa la nuova versione sopra la vecchia. L’installer per Windows non è firmato, quindi SmartScreen può avvisarti: scegli «Ulteriori informazioni», poi «Esegui comunque».',
  'download.all': 'Tutte le versioni, i checksum e le note di rilascio',
  'footer.links': 'Collegamenti', 'footer.changelog': 'Novità', 'footer.issues': 'Segnala un problema', 'footer.license': 'Licenza',
  'footer.rustcord': 'Crepuscolo è una versione modificata di <a href="https://github.com/VRonGitHub/RustCord">RustCord</a> di VRonGitHub, che non c’entra con questo progetto. È gratuito per usi non commerciali, con licenza PolyForm Noncommercial.',
  'footer.discord': 'Non è realizzato né approvato da Discord. Il nome e la grafica di Discord appartengono a Discord Inc.',
  copy: 'Copia', copied: 'Copiato', copyFailed: 'Copia non riuscita',
};
const EN = { copy: 'Copy', copied: 'Copied', copyFailed: 'Couldn’t copy', title: document.title };
$$('[data-i18n]').forEach(el => { EN[el.dataset.i18n] ??= el.innerHTML; });
$$('[data-i18n-label]').forEach(el => { EN[el.dataset.i18nLabel] ??= el.getAttribute('aria-label'); });
IT.title = 'Crepuscolo, un client Discord nativo per Linux e Windows';

let lang = 'en';
const say = key => (lang === 'it' ? IT : EN)[key] ?? EN[key];
function speak(to) {
  lang = to;
  document.documentElement.lang = to;
  document.title = say('title');
  $$('[data-i18n]').forEach(el => { el.innerHTML = say(el.dataset.i18n); });
  $$('[data-i18n-label]').forEach(el => { el.setAttribute('aria-label', say(el.dataset.i18nLabel)); });
  const b = $('.lang');
  b.hidden = false;
  b.textContent = to === 'it' ? 'English' : 'Italiano';
  b.lang = to === 'it' ? 'en' : 'it';
  place();
}
const saved = (() => { try { return localStorage.getItem('lang'); } catch { return null; } })();
speak(saved ?? (navigator.language?.toLowerCase().startsWith('it') ? 'it' : 'en'));
$('.lang').addEventListener('click', () => {
  speak(lang === 'it' ? 'en' : 'it');
  try { localStorage.setItem('lang', lang); } catch { /* private window: only for this visit */ }
});

/* ---- Downloads ---- */

// The one for this computer comes first.
const os = /Windows/.test(navigator.userAgent) ? 'windows' : /Linux/.test(navigator.userAgent) && !/Android/.test(navigator.userAgent) ? 'linux' : null;
const mine = os && $(`.download li[data-os=${os}]`);
if (mine) {
  mine.classList.add('yours');
  mine.parentElement.prepend(mine);
}

// The links in the page are 0.6.0's. If there's something newer, use that.
const KINDS = { deb: /_amd64\.deb$/, tar: /-linux-x86_64\.tar\.gz$/, setup: /^CrepuscoloSetup-.*-linux-x86_64$/, exe: /^CrepuscoloSetup-[\d.]+\.exe$/ };
fetch('https://api.github.com/repos/crepuscolohh/crepuscolo/releases/latest')
  .then(r => r.ok ? r.json() : Promise.reject(r.status))
  .then(({ tag_name, assets }) => {
    $('[data-version]').textContent = tag_name.replace(/^v/, '');
    for (const [kind, name] of Object.entries(KINDS)) {
      const file = assets.find(a => name.test(a.name)), link = $(`[data-asset=${kind}]`);
      if (!file) continue;
      link.href = file.browser_download_url;
      $('.file', link).textContent = file.name;
      $('.size', link).textContent = `${Math.round(file.size / 1e6)} MB`;
      if (kind === 'deb') {
        $$('[data-file=deb]').forEach(el => { el.textContent = file.name; });
        $('[data-file=debsum]').textContent = `${file.name}.sha256`;
      }
    }
  })
  .catch(() => { /* offline or rate limited: the links in the page still work */ });
