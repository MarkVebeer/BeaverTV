"use strict";
// The phone remote. The TV gives out this page itself; a copy on GitHub Pages is
// there for Android, which installs only pages with a certificate. Whatever the
// page does, it asks the TV for, in the same network
// (crates/tv-app/src/remote/server.rs has the list).

const $ = (id) => document.getElementById(id);
const sleep = (ms) => new Promise((done) => setTimeout(done, ms));

/** Not the TV's own page, but the one that Android installs. */
const COPY = location.protocol === "https:";
const COPY_AT = "https://markvebeer.github.io/BeaverTV/remote/";
const COLORS = { YouTube: "#ef4444", Jellyfin: "#7c5cff", Moonlight: "#0ea5e9" };
const VIDEO_LINK = /(?:youtu\.be\/|youtube\.com\/(?:watch|shorts|live|embed))/i;

const kept = {
  get(name) { try { return localStorage.getItem(name) || ""; } catch { return ""; } },
  set(name, value) { try { localStorage.setItem(name, value); } catch { /* private mode */ } },
};

const query = new URLSearchParams(location.search);
const hash = new URLSearchParams(location.hash.slice(1));

let key = hash.get("k") || query.get("k") || kept.get("key");
/** Where the TV is, the best address first. "" is where this page came from. */
let ways = [];

// ------------------------------------------------------------- asking the TV

class Trouble extends Error {
  constructor(status, text) { super(text); this.status = status; }
}

async function fetchFrom(way, path, body, patience) {
  const stop = new AbortController();
  const timer = setTimeout(() => stop.abort(), patience);
  const cancel = () => stop.abort();
  gone.signal.addEventListener("abort", cancel);
  try {
    const answer = await fetch(way + path, body && {
      method: "POST",
      // Plain text needs no question before the question.
      headers: { "Content-Type": "text/plain" },
      body: JSON.stringify(body),
      signal: stop.signal,
    } || { signal: stop.signal });
    const text = await answer.text();
    let all = {};
    try { all = JSON.parse(text); } catch { throw new TypeError("not the TV"); }
    if (!answer.ok) throw new Trouble(answer.status, all.error || "Something went wrong");
    return all;
  } finally {
    clearTimeout(timer);
    gone.signal.removeEventListener("abort", cancel);
  }
}

/** Aborted when the page goes to the background: nothing waits then. */
let gone = new AbortController();

const ask = (path, body, patience = 5000) => fetchFrom(ways[0], path, { key, ...body }, patience);

/** Look for the TV at all of its addresses and put the one that answers first. */
async function findTv() {
  const [found, all] = await Promise.any(ways.map(async (way) => {
    const all = await fetchFrom(way, "/hello", null, 4000);
    if (!all.tv) throw new TypeError("not the TV");
    return [way, all];
  }));
  remember(all);
  ways = [found, ...ways.filter((way) => way !== found)];
  return all;
}

/** The name comes first: the router can give the PC another number. */
function remember({ name, port, addresses }) {
  const hosts = [name, ...(addresses || [])].filter(Boolean);
  const all = hosts.map((host) => `http://${host}:${port}`);
  kept.set("ways", all.join(","));
  ways = [...new Set([...ways, ...all])];
}

function setUp() {
  // Addresses from a link only count with a key from the same link: nobody can
  // have our key sent to another place.
  const given = hash.get("k") && hash.get("a");
  if (COPY && given) kept.set("ways", given);
  const known = (given || kept.get("ways")).split(",").filter((way) => way.startsWith("http://"));
  ways = COPY ? known : ["", ...known.filter((way) => way !== location.origin)];
}

// ---------------------------------------------------------------- the screens

const SCREENS = ["start", "remote", "pair", "lost"];

function show(name) {
  for (const screen of SCREENS) $(screen).hidden = screen !== name;
}

let toastTimer;
function toast(text) {
  $("toast").textContent = text;
  $("toast").classList.add("show");
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => $("toast").classList.remove("show"), 3200);
}

const fill = (slider) => {
  const part = (slider.value - slider.min) / (slider.max - slider.min || 1);
  // The middle of the round thumb never reaches the ends of the line.
  slider.style.setProperty("--part", `calc(${part * 100}% + ${11 - 22 * part}px)`);
};

const clock = (seconds) => {
  const all = Math.max(0, Math.floor(seconds));
  const two = (n) => String(n).padStart(2, "0");
  const [h, m, s] = [Math.floor(all / 3600), Math.floor(all / 60) % 60, all % 60];
  return h ? `${h}:${two(m)}:${two(s)}` : `${m}:${two(s)}`;
};

// -------------------------------------------------------- what the TV tells us

/** The last news, and when it came. */
let tv = null;
let tvAt = 0;
let misses = 0;

function draw() {
  show("remote");
  document.documentElement.style.setProperty("--accent", COLORS[tv.place] || COLORS.Jellyfin);
  $("place").textContent = tv.place === "Home" ? "BeaverTV" : tv.place;
  $("status").textContent = tv.front ? "Connected" : "In the background";
  $("status").classList.toggle("away", !tv.front);
  $("behind").hidden = tv.front;
  const typing = tv.front && typeof tv.typing === "string";
  $("secret").hidden = !tv.front || tv.typing !== false;
  $("typing").hidden = !typing;
  if (typing && !textBusy()) $("text").value = tv.typing;
  $("playing").hidden = !tv.playing || typing;
  if (tv.playing) {
    $("title").textContent = tv.playing.title || tv.place;
    $("pause-icon").setAttribute("href", tv.playing.paused ? "#i-play" : "#i-pause");
    drawTime();
  }
  $("volume").hidden = !tv.volume;
  if (tv.volume && !levelBusy()) {
    $("level").value = tv.volume.level;
    drawLevel(tv.volume);
  }
}

function drawLevel({ level, muted }) {
  $("level-text").textContent = muted ? "Muted" : `${level}%`;
  $("mute-icon").setAttribute("href", muted ? "#i-mute" : "#i-loud");
  $("mute").classList.toggle("on", muted);
  fill($("level"));
}

let seeking = false;
function drawTime() {
  const playing = tv && tv.playing;
  if (!playing || seeking) return;
  const gone = playing.paused ? 0 : (performance.now() - tvAt) / 1000;
  const at = Math.min(playing.at + gone, playing.length || Infinity);
  const slider = $("seek");
  slider.disabled = !playing.length;
  slider.max = Math.max(1, Math.round(playing.length));
  slider.value = at;
  fill(slider);
  $("at").textContent = clock(at);
  $("length").textContent = playing.length ? clock(playing.length) : "Live";
}
setInterval(drawTime, 500);

let running = false;
/** Wait for news from the TV, again and again. */
async function listen() {
  if (running) return;
  running = true;
  let seen = "";
  while (!document.hidden) {
    try {
      tv = await ask("/state", { seen }, seen ? 30000 : 5000);
      tvAt = performance.now();
      seen = tv.v;
      misses = 0;
      draw();
    } catch (trouble) {
      if (document.hidden) break;
      if (trouble.status === 401) {
        running = false;
        return askForCode(key && kept.get("key") === key ? "The TV does not know this phone any more" : "");
      }
      seen = "";
      misses += 1;
      if (misses > 1) {
        $("lost-allow").hidden = !COPY;
        show("lost");
      }
      await sleep(Math.min(400 * misses, 3000));
      try { await findTv(); } catch { /* the next time */ }
    }
  }
  running = false;
}

document.addEventListener("visibilitychange", () => {
  if (document.hidden) {
    letGo();
    gone.abort();
  } else {
    gone = new AbortController();
    if (key) listen();
  }
});

// ---------------------------------------------------------------- the buttons

const events = [];
const held = new Set();
let sending = false;
let wake = () => {};

function button(name, down) {
  if (down === held.has(name)) return;
  if (down) {
    held.add(name);
    if (navigator.vibrate) navigator.vibrate(9);
  } else {
    held.delete(name);
  }
  document.querySelector(`[data-key="${name}"]`).classList.toggle("down", down);
  events.push([name, down ? 1 : 0]);
  wake();
  send();
}

const letGo = () => { for (const name of [...held]) button(name, false); };

/** One request at a time keeps the order. While a button is held, the TV hears
 *  from us all the time: it lets go of the button when the phone is gone. */
async function send() {
  if (sending) return;
  sending = true;
  try {
    while (events.length || held.size) {
      if (!events.length) {
        await Promise.race([sleep(250), new Promise((done) => { wake = done; })]);
      }
      await ask("/keys", { e: events.splice(0) }, 2500);
    }
  } catch {
    events.length = 0;
    letGo();
    events.length = 0;
  } finally {
    sending = false;
  }
}

for (const element of document.querySelectorAll("[data-key]")) {
  const name = element.dataset.key;
  element.addEventListener("pointerdown", (event) => {
    if (event.button) return;
    event.preventDefault();
    element.setPointerCapture(event.pointerId);
    button(name, true);
  });
  for (const end of ["pointerup", "pointercancel", "lostpointercapture"]) {
    element.addEventListener(end, () => button(name, false));
  }
  // From a screen reader or a keyboard, which have no pointer.
  element.addEventListener("click", (event) => {
    if (event.detail === 0) {
      button(name, true);
      button(name, false);
    }
  });
}
document.addEventListener("contextmenu", (event) => {
  if (!event.target.closest("input")) event.preventDefault();
});

// ------------------------------------------------------- one value at a time

/** Send the newest value only, and never two at once. */
function latest(work) {
  let next = null;
  let busy = false;
  let last = -Infinity;
  const push = async (value) => {
    next = { value };
    last = performance.now();
    if (busy) return;
    busy = true;
    while (next) {
      const { value: now } = next;
      next = null;
      try { await work(now); } catch (trouble) { if (trouble.status) toast(trouble.message); }
    }
    busy = false;
    last = performance.now();
  };
  /** The TV may not know the last value yet. */
  push.busy = (ms) => busy || performance.now() - last < ms;
  return push;
}

const setLevel = latest((level) => ask("/volume", { level }));
let sliding = false;
const levelBusy = () => sliding || setLevel.busy(700);
$("level").addEventListener("input", () => {
  sliding = true;
  const level = Number($("level").value);
  drawLevel({ level, muted: false });
  setLevel(level);
});
$("level").addEventListener("change", () => { sliding = false; });
$("mute").addEventListener("click", () => {
  const muted = !(tv && tv.volume && tv.volume.muted);
  ask("/volume", { muted }).catch(() => {});
});

for (const element of document.querySelectorAll("[data-do]")) {
  element.addEventListener("click", () => {
    if (navigator.vibrate) navigator.vibrate(9);
    ask("/player", { do: element.dataset.do }).catch(() => {});
  });
}
$("seek").addEventListener("input", () => {
  seeking = true;
  fill($("seek"));
  $("at").textContent = clock($("seek").value);
});
$("seek").addEventListener("change", () => {
  const to = Number($("seek").value);
  seeking = false;
  if (tv && tv.playing) {
    tv.playing.at = to;
    tvAt = performance.now();
  }
  ask("/player", { to }).catch(() => {});
});

// --------------------------------------------------------------------- typing

const sendText = latest(({ text, done }) => ask("/text", { text, done }));
const textBusy = () => sendText.busy(1200);

$("text").addEventListener("input", () => {
  const text = $("text").value;
  $("text-done").textContent = VIDEO_LINK.test(text) ? "Play this video" : "Done";
  if (!VIDEO_LINK.test(text)) sendText({ text, done: false });
});
$("clear").addEventListener("click", () => {
  $("text").value = "";
  $("text").dispatchEvent(new Event("input"));
  $("text").focus();
});
$("typing").addEventListener("submit", async (event) => {
  event.preventDefault();
  const text = $("text").value;
  $("text").blur();
  if (VIDEO_LINK.test(text)) {
    try {
      await ask("/open", { link: text });
      $("text").value = "";
      $("text-done").textContent = "Done";
    } catch (trouble) { toast(trouble.status ? trouble.message : "The TV does not answer"); }
    return;
  }
  sendText({ text, done: true });
});

// ----------------------------------------------------------------- the sheets

for (const sheet of document.querySelectorAll("dialog")) {
  sheet.addEventListener("click", (event) => {
    if (event.target === sheet || event.target.closest("[data-close]")) sheet.close();
  });
}
$("open-link").addEventListener("click", () => {
  $("link").value = "";
  $("link-trouble").textContent = "";
  $("link-sheet").showModal();
  $("link").focus();
});
$("link-form").addEventListener("submit", async (event) => {
  event.preventDefault();
  try {
    await ask("/open", { link: $("link").value });
    $("link-sheet").close();
    toast("The video starts on the TV");
  } catch (trouble) {
    $("link-trouble").textContent = trouble.status ? trouble.message : "The TV does not answer";
  }
});

const agent = navigator.userAgent;
const isPad = /iPad/.test(agent) || (/Macintosh/.test(agent) && navigator.maxTouchPoints > 1);
const isApple = isPad || /iPhone|iPod/.test(agent);
const chrome = /Android/.test(agent) && !/Firefox/.test(agent) && Number((agent.match(/Chrome\/(\d+)/) || [])[1]);
const isApp = matchMedia("(display-mode: standalone)").matches || navigator.standalone === true;

if (isApp && isApple) {
  const look = document.documentElement.classList;
  look.add("on-iphone");
  const measure = () => {
    // iOS does not turn the size of the screen with the phone.
    const sides = [screen.width, screen.height].sort((a, b) => a - b);
    look.toggle("short", sides[innerHeight > innerWidth ? 1 : 0] - innerHeight >= 20);
  };
  addEventListener("resize", measure);
  measure();
}

let offer = null;
addEventListener("beforeinstallprompt", (event) => {
  event.preventDefault();
  offer = event;
  if (COPY && key) openHelp();
});

async function openHelp() {
  const step = isApp ? "" : isApple ? "help-iphone" : chrome >= 142 ? "help-chrome" : "help-other";
  // The copy has to be there, or the button leads nowhere.
  const works = step !== "help-chrome" || COPY || await fetch(COPY_AT, { method: "HEAD" }).then((a) => a.ok, () => false);
  for (const name of ["help-iphone", "help-chrome", "help-other"]) {
    $(name).hidden = name !== (works ? step : "help-other");
  }
  $("help-title").textContent = isApp ? "BeaverTV remote" : "Put it on your Home Screen";
  if (!$("help-sheet").open) $("help-sheet").showModal();
}
$("open-help").addEventListener("click", openHelp);
$("install").addEventListener("click", async () => {
  if (offer) {
    offer.prompt();
    offer = null;
    $("help-sheet").close();
  } else if (COPY) {
    toast("Open the menu of Chrome and tap Install app");
  } else {
    // The part after # stays on the phone.
    location.href = `${COPY_AT}#k=${key}&a=${encodeURIComponent(kept.get("ways"))}`;
  }
});
$("forget").addEventListener("click", async () => {
  try { await ask("/forget", {}); } catch { /* it is forgotten here at least */ }
  $("help-sheet").close();
  askForCode("");
});

// ----------------------------------------------------------------- connecting

function phoneName() {
  if (isPad) return "iPad";
  if (isApple) return "iPhone";
  if (/Android/.test(agent)) return /Mobile/.test(agent) ? "Android phone" : "Android tablet";
  return "Computer";
}

function askForCode(trouble) {
  $("pair-trouble").textContent = trouble;
  for (const sheet of document.querySelectorAll("dialog[open]")) sheet.close();
  show("pair");
}

async function pair(code) {
  const all = await fetchFrom(ways[0], "/pair", { code, name: phoneName(), old: kept.get("key") }, 6000);
  key = all.key;
  kept.set("key", key);
  remember(all);
  await moveIn(all);
}

/** The address of the page gets the key, for the Home Screen of an iPhone. And
 *  it gets the name of the PC, if this phone can find it by name. */
async function moveIn({ name, port }) {
  if (COPY) return listen();
  const named = name ? `http://${name}:${port}` : "";
  let to = "";
  if (named && named !== location.origin) {
    try {
      if ((await fetchFrom(named, "/hello", null, 4000)).tv) to = named;
    } catch { /* then by its number */ }
  }
  if (to || query.get("k") !== key || location.hash) {
    location.replace(`${to || location.origin}/?k=${key}`);
    return;
  }
  listen();
}

$("code").addEventListener("input", () => {
  const digits = $("code").value.replace(/\D/g, "").slice(0, 6);
  $("code").value = digits.length > 3 ? `${digits.slice(0, 3)} ${digits.slice(3)}` : digits;
  if (digits.length === 6) $("code-form").requestSubmit();
});
$("code-form").addEventListener("submit", async (event) => {
  event.preventDefault();
  const code = $("code").value.replace(/\D/g, "");
  if (code.length !== 6) return;
  $("pair-trouble").textContent = "";
  try {
    await pair(code);
  } catch (trouble) {
    $("code").value = "";
    $("pair-trouble").textContent = trouble.status ? trouble.message
      : "The TV does not answer. Is this phone on the same network?";
  }
});
$("lost-pair").addEventListener("click", () => askForCode(""));

async function start() {
  setUp();
  if (COPY && "serviceWorker" in navigator) navigator.serviceWorker.register("sw.js");
  if (hash.get("k")) {
    kept.set("key", key);
    // It is not for the history of the browser.
    history.replaceState(null, "", location.pathname);
  }
  const code = hash.get("pair");
  if (key) {
    try {
      const all = await findTv();
      // A code from the TV is only for a phone that it does not know.
      await ask("/keys", { e: [] });
      kept.set("key", key);
      return await moveIn(all);
    } catch (trouble) {
      if (trouble.status !== 401) return listen();
      key = "";
    }
  }
  if (COPY && !ways.length) {
    $("code-form").hidden = true;
    $("pair-trouble").textContent = "First scan the picture on the TV with the camera. Its page brings you here.";
    return show("pair");
  }
  if (!code) return askForCode("");
  try {
    await pair(code);
  } catch (trouble) {
    askForCode(trouble.status ? trouble.message : "The TV does not answer");
  }
}
start();
