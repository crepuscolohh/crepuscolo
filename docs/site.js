// The page works without this file. It adds Italian, the theme switcher, the
// copy buttons, and links to the newest release.

const $ = (q, el = document) => el.querySelector(q);
const $$ = (q, el = document) => [...el.querySelectorAll(q)];

/* ---- Themes ---- */

const shots = $$('.shots img'), names = $$('.themes button');
names.forEach((b, i) => b.addEventListener('click', () => {
  names.forEach((n, j) => n.setAttribute('aria-pressed', i === j));
  shots.forEach((s, j) => s.classList.toggle('on', i === j));
  $('.shots').style.setProperty('--glow', b.dataset.glow);
}));

/* ---- Menu on a phone ---- */

$('#links').addEventListener('click', e => { if (e.target.closest('a')) $('#links').hidePopover?.(); });

/* ---- Copy ---- */

$$('.copy').forEach(b => b.addEventListener('click', async () => {
  let done = 'copied';
  try { await navigator.clipboard.writeText($('.cmd', b.parentElement).textContent); } catch { done = 'copyFailed'; }
  b.textContent = say(done);
  clearTimeout(b.timer);
  b.timer = setTimeout(() => { b.textContent = say('copy'); }, 1800);
}));

/* ---- This computer ---- */

const os = /Windows/.test(navigator.userAgent) ? 'windows' : /Linux|X11/.test(navigator.userAgent) && !/Android|CrOS/.test(navigator.userAgent) ? 'linux' : null;
const mine = os && $(`.files li[data-os=${os}]`);
if (mine) {
  mine.classList.add('yours');
  mine.parentElement.prepend(mine);
}

/* ---- English and Italian ---- */

const IT = {
  title: 'Crepuscolo, un client Discord nativo per Linux e Windows',
  skip: 'Vai al contenuto',
  'nav.main': 'Principale', 'nav.features': 'Funzioni', 'nav.privacy': 'Privacy', 'nav.news': 'Novità', 'nav.download': 'Scarica',
  'hero.title': 'Discord,<br>dopo il tramonto.',
  'hero.lead': 'Un client Discord nativo per Linux e Windows, scritto in Rust. Niente Electron e niente da imparare da capo.',
  get: 'Scarica', 'get.linux': 'Scarica per Linux', 'get.windows': 'Scarica per Windows',
  'hero.source': 'Leggi il codice sorgente',
  'hero.note': 'Non è ufficiale. Discord può sospendere gli account che lo usano: <a href="#risk">leggi prima qui</a>.',
  'light.title': 'Un programma, non un browser.',
  'light.sub': 'L’app di Discord gira su Electron, che si porta dietro un’intera copia di Chromium. Crepuscolo è un solo programma nativo che disegna da sé la propria finestra.',
  'light.1t': 'Download', 'light.1': 'per il pacchetto .deb',
  'light.2t': 'Processi', 'light.2': 'oltre ai piccoli programmi che servono per i video e per l’accesso',
  'light.3t': 'Plugin', 'light.3': 'già inclusi, ognuno con le sue impostazioni',
  'light.4t': 'Temi colorati', 'light.4': 'le sfumature di Discord, su tutta la finestra',
  'calls.title': 'Una soundboard che sentono tutti.',
  'calls.sub': 'Attiva «Play Sounds in My Voice» e i tuoi suoni escono insieme al microfono, così li sente anche chi ha abbassato la soundboard.',
  'calls.1': 'Soppressione del rumore e cancellazione dell’eco',
  'calls.2': 'Un volume separato per ogni persona',
  'calls.3': 'Videocamera, canali stage e condivisione dello schermo fino a 60 fps',
  'calls.4': 'La crittografia end-to-end di Discord',
  'themes.title': 'Rosso, finché non cambi idea.',
  'themes.sub': 'Puoi scegliere tra 24 temi colorati di Discord. Questi sono cinque, sulla stessa chat.',
  'themes.label': 'Temi',
  'features.title': 'Tutto è dove l’hai lasciato.',
  'features.sub': 'La disposizione, le icone e i menu di Discord, con animazioni brevi che puoi disattivare.',
  'chat.title': 'Chat', 'chat.text': 'Risposte, reazioni, sondaggi, thread e forum. Messaggi vocali, comandi slash e una bozza conservata per ogni canale.',
  'servers.title': 'Server', 'servers.text': 'Scoprine di nuovi, scegli canali e ruoli e crea eventi, anche quelli che si ripetono ogni settimana.',
  'friends.title': 'Amici', 'friends.text': 'Messaggi diretti e gruppi, profili, stati, Rich Presence e Spotify, e una posta in arrivo per ciò che ti sei perso.',
  'plugins.text': 'Versioni native di plugin famosi di Vencord. Tieni leggibili i messaggi eliminati, togli i tracker dai link, salva le risposte che scrivi spesso.',
  'privacy.title': 'Il tuo accesso resta tra te e Discord.',
  'privacy.check': 'Ogni file ha un checksum, così puoi controllare ciò che hai scaricato. Mettilo nella stessa cartella:',
  'privacy.1': '<b>La pagina di accesso è di Discord.</b> Si apre in un browser incorporato che si chiude appena sei dentro.',
  'privacy.2': '<b>Nel tuo portachiavi.</b> La sessione è salvata nel portachiavi del desktop o in Gestione credenziali di Windows, e viene mandata solo a Discord.',
  'privacy.3': '<b>Nessuna telemetria.</b> Crepuscolo non ha un server suo e non chiama gli indirizzi di tracciamento di Discord. <a href="https://github.com/crepuscolohh/crepuscolo#privacy-and-security">Guarda a cosa si collega</a>.',
  'privacy.4': '<b>Compilato in pubblico.</b> GitHub compila e prova ogni file a partire dal codice pubblico.',
  'risk.title': 'Discord può sospenderti l’account per questo.',
  'risk.1': 'È già successo. A dicembre 2026 un account usato con Crepuscolo è stato sospeso per attività sospetta. Poi è stato ripristinato, ma Discord rifiuta ancora i suoi accessi da Crepuscolo. Poi un secondo account ha avuto lo stesso problema dopo l’accesso. Non sappiamo di preciso che cosa l’abbia causato.',
  'risk.2': 'Crepuscolo non è ufficiale e i client di terze parti violano i Termini di servizio di Discord. Non usarlo con un account che non puoi permetterti di perdere.',
  'risk.3': 'Per dare un’occhiata senza account, avvia la demo. Server e persone sono inventati, e non accede mai a Discord.',
  'news.title': 'Le novità.', 'news.all': 'Tutte le versioni', 'news.notes': 'Note di rilascio',
  'news.061t': 'Più educato con Discord', 'news.061': 'Discord riconosce il tuo PC da un accesso all’altro, le attese lunghe sono rispettate e ci sono meno richieste ripetute. Non sappiamo se questo renda le sospensioni meno probabili.',
  'news.060t': 'Un nuovo aspetto', 'news.060': 'Una cornice, una pagina e il rosso solo dove significa qualcosa. Un solo pulsante, Tools, al posto di una fila di 17 icone.',
  'news.051t': 'Un avviso prima dell’accesso', 'news.051': 'Crepuscolo spiega il rischio prima di aprire la pagina di accesso di Discord, e gli manda meno richieste.',
  'download.title': 'Scarica Crepuscolo.', 'download.version': 'Versione', 'download.sub': 'Gratuito per usi non commerciali, su PC Intel e AMD a 64 bit.',
  'download.tar': 'Altre distribuzioni Linux', 'download.setup': 'Linux, con installer', 'download.exe': 'Windows 10 e 11',
  'download.linux': '<b>Linux.</b> Serve una distribuzione del 2022 o più recente. Installa il .deb dalla cartella in cui l’hai scaricato:',
  'download.windows': '<b>Windows.</b> L’installer non è firmato, quindi SmartScreen può avvisarti: scegli «Ulteriori informazioni», poi «Esegui comunque». Questa versione è meno usata ogni giorno di quella per Linux.',
  'download.update': '<b>Aggiornamenti.</b> Crepuscolo non si aggiorna da solo. Installa la nuova versione sopra la vecchia: impostazioni e accesso restano.',
  'footer.links': 'Collegamenti', 'footer.risk': 'Prima di usarlo', 'footer.changelog': 'Registro delle modifiche', 'footer.issues': 'Segnala un problema', 'footer.license': 'Licenza',
  'footer.rustcord': 'Una versione modificata di <a href="https://github.com/VRonGitHub/RustCord">RustCord</a> di VRonGitHub, che non c’entra con questo progetto. Gratuito per usi non commerciali, con licenza PolyForm Noncommercial.',
  'footer.discord': 'Non è realizzato né approvato da Discord. Il nome e la grafica di Discord appartengono a Discord Inc.',
  'footer.design': 'La grafica di questa pagina segue quella di <a href="https://rustcord.app/">rustcord.app</a>.',
  'alt.window': 'Crepuscolo nel suo tema rosso: i canali di un server, una chat con messaggi formattati, codice e reazioni, e l’elenco dei membri',
  'alt.calls': 'Una chiamata con la soundboard aperta e «Play Sounds in My Voice» attivo',
  'alt.themes': 'Una chat in cui il granchio Ferris mostra la sua nuova immagine del profilo, nel tema scelto',
  'alt.chat': 'Il selettore delle emoji, aperto sulle più usate',
  'alt.servers': 'Gli eventi di un server: uno in corso e uno ogni venerdì',
  'alt.friends': 'Un messaggio diretto con Ferris, accanto all’elenco delle conversazioni',
  'alt.plugins': 'La pagina dei plugin nelle impostazioni, con MessageLogger e ClearURLs attivi',
  copy: 'Copia', copied: 'Copiato', copyFailed: 'Copia non riuscita',
};
const EN = { title: document.title, 'get.linux': 'Download for Linux', 'get.windows': 'Download for Windows', copied: 'Copied', copyFailed: 'Couldn’t copy' };
// Where a translation goes: the element's text, its aria-label or its alt.
const SPOTS = [
  ['data-i18n', el => el.innerHTML, (el, t) => { el.innerHTML = t; }],
  ['data-i18n-label', el => el.getAttribute('aria-label'), (el, t) => el.setAttribute('aria-label', t)],
  ['data-i18n-alt', el => el.alt, (el, t) => { el.alt = t; }],
];
const spots = visit => SPOTS.forEach(([name, read, write]) =>
  $$(`[${name}]`).forEach(el => visit(el.getAttribute(name), () => read(el), t => write(el, t))));
spots((key, read) => { EN[key] ??= read(); });
if (os) $('[data-i18n=get]').dataset.i18n = `get.${os}`;

let lang = 'en';
const say = key => (lang === 'it' ? IT : EN)[key] ?? EN[key];
const day = d => new Date(d).toLocaleDateString(lang === 'it' ? 'it' : 'en-GB', { day: 'numeric', month: 'long', year: 'numeric', timeZone: 'UTC' });
function speak(to) {
  lang = to;
  document.documentElement.lang = to;
  document.title = say('title');
  spots((key, read, write) => write(say(key)));
  $$('time').forEach(t => { t.textContent = day(t.dateTime); });
  const b = $('.lang'), other = to === 'it' ? ['en', 'English'] : ['it', 'Italiano'];
  b.hidden = false;
  [b.lang, $('span', b).textContent] = other;
}
const saved = (() => { try { return localStorage.getItem('lang'); } catch { return null; } })();
speak(['it', 'en'].includes(saved) ? saved : navigator.language?.toLowerCase().startsWith('it') ? 'it' : 'en');
$('.lang').addEventListener('click', () => {
  speak(lang === 'it' ? 'en' : 'it');
  try { localStorage.setItem('lang', lang); } catch { /* private window: only for this visit */ }
});

/* ---- The newest release ---- */

// The links in the page are 0.6.1's. If there's something newer, use that.
const KINDS = { deb: /_amd64\.deb$/, tar: /-linux-x86_64\.tar\.gz$/, setup: /^CrepuscoloSetup-.*-linux-x86_64$/, exe: /^CrepuscoloSetup-[\d.]+\.exe$/ };
fetch('https://api.github.com/repos/crepuscolohh/crepuscolo/releases/latest')
  .then(r => r.ok ? r.json() : Promise.reject(r.status))
  .then(({ tag_name, html_url, published_at, assets }) => {
    const version = tag_name.replace(/^v/, '');
    $('[data-latest]').textContent = version;
    for (const [kind, name] of Object.entries(KINDS)) {
      const file = assets.find(a => name.test(a.name)), link = $(`[data-asset=${kind}]`);
      if (!file) continue;
      const size = Math.round(file.size / 1e6);
      link.href = file.browser_download_url;
      $('.file', link).textContent = file.name;
      $('.size', link).textContent = `${size} MB`;
      $$(`[data-sha=${kind}]`).forEach(a => { a.href = `${file.browser_download_url}.sha256`; });
      $$(`[data-file=${kind}]`).forEach(el => { el.textContent = file.name; });
      $$(`[data-size=${kind}]`).forEach(el => { el.textContent = size; });
    }
    // A version this page doesn't know yet goes on top of the list.
    if ($(`.timeline [data-version="${CSS.escape(version)}"]`)) return;
    const first = $('.timeline li'), item = first.cloneNode(true);
    item.dataset.version = version;
    const time = $('time', item);
    time.dateTime = published_at.slice(0, 10);
    time.textContent = day(time.dateTime);
    $('.when span', item).textContent = version;
    $('h3', item).replaceWith(Object.assign(document.createElement('h3'), { textContent: `Crepuscolo ${version}` }));
    $('div p', item).remove();
    $('a', item).href = html_url;
    first.before(item);
  })
  .catch(() => { /* offline or rate limited: the links in the page still work */ });
