// Web smoke test: loads dist/web in headless Chromium (software WebGL2) offline and online, waits for the
// page to go into the game by itself (no click gate since Task 15, B-03), walks for two seconds and fails on any panic, page error, shader error or a game
// that never starts playing (the online run wears a non-default skin, `&skin=`). Needs Node 22+ (built-in WebSocket) and a Chromium; no npm packages.
//
//   cd ~/rusty1v1LOL && node tools/web-smoke.mjs [--chrome <path>] [--shots <dir>] [--web <dir>]
//        [--only boot|fallback|fallback-no-adapter|fallback-device-lost|site|offline|online|offline-wave2|online-wave2|online-zombies|flow|flow-tls|party|friendly|lowend|oauth] [--docker <image>] [--lobby <url>]
//        [--server <exe>] [--port-base <n>] [--gpu webgl2|webgpu]
//
// Since v0.25.0 the page picks one of two builds (docs/port/client.md "WebGPU and WebGL2"). `--gpu` says which the
// browser has: webgl2 (the default) is Chromium as it comes headless here, with no WebGPU adapter, so the page picks
// WebGL2; webgpu adds SwiftShader's WebGPU adapter on SwiftShader's Vulkan (WEBGPU below), so the page picks WebGPU.
// Every game run then checks the build it got by the backend wgpu logs. `fallback` (WebGL2 browser only) checks the
// two ways a WebGPU start fails: forced (`?gpu=webgpu`) with no adapter (the build panics) and a device lost before the
// first frame (a render error, which throws nothing; `--enable-unsafe-webgpu` alone does that in this Chromium). Each
// must reload once into WebGL2 and reach the menus.
//
// Since v0.21.0 `--web` may be a site (tools/build-site.sh: the landing page at /, the game at /play/app/): the runs
// then open the game at /play/app/, `online` opens an old `/?connect=` link (the server redirects it), and `site`
// checks the landing page and /privacy/: no page error, every link resolves (external ones only to our GitHub and
// Discord), no request leaves the host, no horizontal scroll, the redirects, the Open Graph image; with `--shots`, each
// page at desktop and phone width, dark and light (`<site|privacy>_<desktop|phone>_<dark|light>.png`), and the landing
// page's keyboard focus after seven Tabs (`site_focus.png`).
//
// Since v0.10.0 a third run, `flow`, opens two pages on the original's menus and plays the online 1v1 through
// the server's lobby twice (Play again), driven by the client's `&auto=` test steps.
//
// Since v0.13.0 every page comes from target/release/rusty1v1-server itself (`--web-root`, one port for the
// page and the game, docs/port/deploy.md), and the flow pages find their server from the page's address.
// `boot` measures the time and bytes from opening the page to the menus (`--web <dir>`: another build, e.g.
// an older one, to compare). `flow-tls` (only when named) is the tunnel's dress rehearsal: the flow through
// a local TLS endpoint with a self-signed certificate (openssl), so the pages are `https://` and play over
// `wss://`, as behind Cloudflare. Build first: tools/build-web.sh, cargo build --release -p rusty1v1-server.
//
// Since v0.14.0 (Coolify, docs/port/deploy.md): `--docker <image>` runs every server as a container of that image
// (deploy/Dockerfile; the web build and data/original mounted read-only, the port on 127.0.0.1 only), and `--lobby <url>` sends the
// boot and flow runs to a server that is already running, e.g. the compose test project on http://127.0.0.1:19800.
// `party` (Task 14, docs/port/backend.md §9.3): two pages sign in as LAN guests, become friends, form a party and the
// leader's Play queues both for FFA_Normal; both must play a match. It needs a server with guest accounts: the
// `--lobby` one, else its own (`--db --dev-accounts`).
//
// `friendly` (Task 20, docs/port/backend.md §9.3): two more guests on the party server form a party, the leader
// picks the custom game `1v1`, switches Friendly Match on and types champion level 7; his Play takes both into one
// 1v1 room where both champions play at level 7 (each page logs `champion: <id> at level 7`).
// `--server <exe>` is the server to run (default target/release/rusty1v1-server), `--port-base <n>` the first of
// the seven ports the runs use (default 9891). `online-zombies` (Task 20): a Zombies run online on its own server.
//
// `lowend` (Task 18, only when named; docs/port/client.md "Platforms"): a low-end machine's run on one server of its own
// (`--port`, default 9897; `--server <exe>`, `--db <file>`): software WebGL (SwiftShader), an 800x450 window and
// `--throttle <n>` (CDP CPU slowdown, default 1; 4 is a Chromebook-class guess). Boot to the menus, then an online
// Practice match (`?connect=`) with a walk; prints load time, wasm and total bytes, and the game's frame rate (its
// requestAnimationFrame callbacks per second) in the menus, idle in the match and walking.
//   node tools/web-smoke.mjs --only lowend --web target/web --server target/release/rusty1v1-server --port 18451 --shots <dir>
//
// `oauth` (Task 25, only when named; docs/port/backend.md §3b): sign in with providers through the local mock provider
// (`--mock <exe>`, default target/debug/examples/mock_oauth; never a real provider) on a server of its own (`--port`,
// default 9898, `--server <exe>`) configured for it, on a site (`--web`: the game at /play/app/, the one web return
// address). A named guest opens Profile → Account and signs in with Google (a link: the tab goes to the mock and back
// to /play/app/?login=, which the page redeems), links Discord, unlinks Google (the API then lists only Discord), and
// deletes the account (its token is then refused and the page is a fresh guest again). Real page loads, clicked by
// position (an `&auto=` page keeps its profile in memory, which a sign-in's round trip would lose).
//   node tools/web-smoke.mjs --only oauth --web target/site --server target/debug/rusty1v1-server --port 18452 --shots <dir>
import { spawn } from 'node:child_process';
import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { connect as tcpConnect } from 'node:net';
import { createServer as tlsServer } from 'node:tls';
import { homedir } from 'node:os';
import { join, resolve } from 'node:path';

const root = resolve(import.meta.dirname, '..');
const args = process.argv.slice(2);
const arg = (name) => { const i = args.indexOf(name); return i >= 0 ? args[i + 1] : undefined; };
const shots = arg('--shots');
const GPU = arg('--gpu') ?? 'webgl2';
// Chromium 1255 headless: `--enable-unsafe-webgpu` alone gives an adapter whose device is lost at once ("A valid
// external Instance reference no longer exists"); on SwiftShader's Vulkan it works.
const WEBGPU = ['--enable-unsafe-webgpu', '--enable-features=Vulkan', '--use-vulkan=swiftshader', '--use-webgpu-adapter=swiftshader'];
if (!['webgl2', 'webgpu'].includes(GPU)) throw new Error(`--gpu ${GPU}: webgl2 or webgpu`);
// The backend wgpu logs (`AdapterInfo { ..., backend: ... }`) for each build.
const BACKEND = { webgl2: 'backend: Gl', webgpu: 'backend: BrowserWebGpu' };
const gpuChecked = (logs, want = GPU) => {
  if (!logs.some((l) => l.includes(BACKEND[want]))) throw new Error(`not the ${want} build: no "${BACKEND[want]}" in the console`);
};
const chrome = arg('--chrome') ?? findChrome();
const PORT_BASE = Number(arg('--port-base') ?? 9891);
const GAME_PORT = PORT_BASE, FLOW_PORT = PORT_BASE + 1, BOOT_PORT = PORT_BASE + 3, TLS_PORT = PORT_BASE + 4;
// Wave 2 (Task 12): a Battle Royale room of one player, filled with bots.
const WAVE2_PORT = PORT_BASE + 2;
const PARTY_PORT = PORT_BASE + 5;
const ZOMBIES_PORT = PORT_BASE + 6;
const children = [];
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

function findChrome() {
  const base = join(homedir(), '.cache/ms-playwright');
  for (const d of existsSync(base) ? readdirSync(base).sort().reverse() : []) {
    const p = join(base, d, 'chrome-linux64/chrome');
    if (d.startsWith('chromium-') && existsSync(p)) return p;
  }
  throw new Error('no Chromium found; pass --chrome <path>');
}

function run(cmd, argv, label, env = undefined) {
  const c = spawn(cmd, argv, { stdio: ['ignore', 'pipe', 'pipe'], env: env && { ...process.env, ...env } });
  c.on('exit', (code) => { if (!c.killedOnPurpose && code) console.error(`${label} exited with ${code}`); });
  // Always drain the child's output: an unread pipe fills up (~64 KB) and then blocks the child's next log
  // line. That froze tools/serve-web.sh (a log line per request) during the second page's load and was why
  // the two-page `flow` run failed 3/3 in Task 12 (Task 13, docs/port/client.md).
  c.stdout.on('data', () => {});
  c.stderr.on('data', () => {});
  children.push(c);
  return c;
}

// `--docker` containers, removed by name: a killed `docker run` does not always take its container along.
const containers = [];
function cleanup() {
  for (const c of children) { c.killedOnPurpose = true; c.kill('SIGTERM'); }
  if (containers.length) try { execFileSync('docker', ['rm', '-f', ...containers.splice(0)], { stdio: 'ignore' }); } catch {}
}
process.on('exit', cleanup);

async function waitHttp(url) {
  for (let i = 0; i < 100; i++) {
    try { if ((await fetch(url)).ok) return; } catch {}
    await sleep(100);
  }
  throw new Error(`${url} never answered`);
}

// One Chromium per run: a minimal CDP client over the browser's WebSocket.
async function open(url, label, extraFlags = [], throttle = 0, before = null) {
  const profile = join(root, 'target', `web-smoke-${label}`);
  const c = run(chrome, ['--headless=new', '--no-sandbox', `--user-data-dir=${profile}`,
    '--use-angle=swiftshader', '--enable-unsafe-swiftshader', '--window-size=1280,720',
    '--remote-debugging-port=0', '--autoplay-policy=no-user-gesture-required',
    ...(GPU === 'webgpu' ? WEBGPU : []), ...extraFlags, 'about:blank'], 'chromium');
  const wsUrl = await new Promise((ok, fail) => {
    let buf = '';
    c.stderr.on('data', (d) => {
      buf += d;
      const m = buf.match(/DevTools listening on (ws:\S+)/);
      if (m) ok(m[1]);
    });
    setTimeout(() => fail(new Error('Chromium did not start')), 20000);
  });
  const ws = new WebSocket(wsUrl);
  await new Promise((ok) => ws.addEventListener('open', ok));
  let id = 0;
  const pending = new Map(), logs = [], errors = [];
  // Bytes over the wire and unpacked, per URL (the `boot` measurement).
  const net = { requests: 0, wire: 0, unpacked: 0, byUrl: new Map(), sent: new Map(), wasm: null };
  ws.addEventListener('message', (e) => {
    const m = JSON.parse(e.data);
    if (m.id && pending.has(m.id)) {
      const [ok, fail] = pending.get(m.id);
      pending.delete(m.id);
      m.error ? fail(new Error(JSON.stringify(m.error))) : ok(m.result);
    } else if (m.method === 'Runtime.consoleAPICalled') {
      const text = m.params.args.map((a) => a.value ?? a.description ?? '').join(' ').replace(/%c/g, '');
      logs.push(text);
      // A shader or pipeline wgpu refuses is logged, not thrown: the skins' toon material is one.
      if (/panicked at|failed to create shader module|Validation Error/.test(text)) errors.push(text);
    } else if (m.method === 'Network.dataReceived') {
      net.unpacked += m.params.dataLength;
    } else if (m.method === 'Network.responseReceived') {
      net.byUrl.set(m.params.requestId, m.params.response.url);
    } else if (m.method === 'Network.requestWillBeSent') {
      net.sent.set(m.params.requestId, m.params.timestamp);
    } else if (m.method === 'Network.loadingFinished') {
      net.requests++;
      net.wire += m.params.encodedDataLength;
      if (net.byUrl.get(m.params.requestId)?.endsWith('.wasm')) {
        net.wasm = { bytes: m.params.encodedDataLength, s: m.params.timestamp - net.sent.get(m.params.requestId) };
      }
    } else if (m.method === 'Runtime.exceptionThrown') {
      const text = m.params.exceptionDetails.exception?.description ?? m.params.exceptionDetails.text;
      if (!text.includes('Using exceptions for control flow')) errors.push(text);
    }
  });
  const send = (method, params = {}, sessionId) => new Promise((ok, fail) => {
    pending.set(++id, [ok, fail]);
    ws.send(JSON.stringify({ id, method, params, sessionId }));
  });
  const { targetId } = await send('Target.createTarget', { url: 'about:blank' });
  const { sessionId } = await send('Target.attachToTarget', { targetId, flatten: true });
  const page = (method, params) => send(method, params, sessionId);
  await page('Runtime.enable');
  await page('Page.enable');
  await page('Network.enable');
  // A fresh profile per run already has an empty cache; this keeps it that way for the measurement.
  await page('Network.setCacheDisabled', { cacheDisabled: true });
  if (throttle) {
    await page('Emulation.setCPUThrottlingRate', { rate: throttle });
    // The page's own size (a headless window's size is not its viewport's).
    await page('Emulation.setDeviceMetricsOverride', { width: 800, height: 450, deviceScaleFactor: 1, mobile: false });
    // The game's frames: winit asks for one animation frame per frame.
    await page('Page.addScriptToEvaluateOnNewDocument', { source: `window.__frames = 0; { const raf = requestAnimationFrame;
      window.requestAnimationFrame = (cb) => raf((t) => { window.__frames++; cb(t); }); }` });
  }
  if (before) await before(page);
  await page('Page.navigate', { url });
  const evaluate = async (expr) => (await page('Runtime.evaluate', { expression: expr, returnByValue: true })).result.value;
  const screenshot = async (name, full = false) => {
    if (!shots) return;
    const { data } = await page('Page.captureScreenshot', { format: 'png', captureBeyondViewport: full });
    mkdirSync(shots, { recursive: true });
    writeFileSync(join(shots, name), Buffer.from(data, 'base64'));
  };
  const close = () => { ws.close(); c.killedOnPurpose = true; c.kill('SIGTERM'); };
  // Loading: the page's overlay shows the download and goes away by itself once the wasm has started; no button
  // (B-03). The game's own first click (pointer lock, audio) is the test's.
  const start = async () => {
    let ready = false;
    for (let t = 0; t < 600 && !ready && !errors.length; t++) {
      ready = await evaluate("document.getElementById('overlay').hidden && !document.getElementById('play')");
      if (!ready) await sleep(500);
    }
    if (errors.length) throw new Error(`page error while loading: ${errors[0]}`);
    if (!ready) throw new Error(`never went into the game: ${await evaluate("document.getElementById('status').textContent")}`);
  };
  return { page, evaluate, screenshot, logs, errors, close, start, net };
}

// From opening the page to the menus (the client logs `menu`), with what came over the wire.
async function boot(url) {
  const t0 = Date.now();
  const { logs, errors, close, start, net } = await open(url, 'boot');
  try {
    await start();
    const ready = Date.now() - t0;
    const inMenus = () => logs.some((l) => /menu\.rs:\d+ menu\b/.test(l));
    for (let t = 0; t < 1200 && !inMenus() && !errors.length; t++) await sleep(100);
    if (errors.length) throw new Error(`page error: ${errors[0]}`);
    if (!inMenus()) throw new Error(`the menus never came up; last lines:\n  ${logs.slice(-8).join('\n  ')}`);
    const menus = Date.now() - t0;
    gpuChecked(logs);
    await sleep(500);
    const skins = [...net.byUrl.values()].filter((u) => u.includes('/player/skins/')).length;
    const mb = (b) => (b / 1e6).toFixed(1);
    console.log(`ok   boot (${GPU}): wasm started ${(ready / 1000).toFixed(1)} s, menus ${(menus / 1000).toFixed(1)} s; ` +
      `${net.requests} requests, ${mb(net.wire)} MB over the wire (${mb(net.unpacked)} MB unpacked), ${skins} skin files`);
  } finally {
    close();
  }
}

// A WebGPU build that fails to start: the page reloads once into WebGL2 (`gpu=webgl2` in its address), which reaches
// the menus.
async function fallback(url, label, flags) {
  const { logs, errors, close, evaluate } = await open(url, label, flags);
  const seen = (re) => logs.filter((l) => re.test(l)).length;
  try {
    for (let t = 0; t < 600 && !seen(/reloading with WebGL2/); t++) await sleep(100);
    if (!seen(/reloading with WebGL2/)) throw new Error(`no reload into WebGL2; last lines:\n  ${logs.slice(-8).join('\n  ')}`);
    // The WebGPU build's own failure is the expected part.
    const failure = errors.splice(0);
    for (let t = 0; t < 1200 && !seen(/menu\.rs:\d+ menu\b/) && !errors.length; t++) await sleep(100);
    if (errors.length) throw new Error(`page error after the reload: ${errors[0]}`);
    if (!seen(/menu\.rs:\d+ menu\b/)) throw new Error(`the menus never came up; last lines:\n  ${logs.slice(-8).join('\n  ')}`);
    gpuChecked(logs, 'webgl2');
    const search = await evaluate('location.search');
    if (!search.includes('gpu=webgl2') || search.includes('gpu=webgpu')) throw new Error(`after the reload: ${search}`);
    if (seen(/reloading with WebGL2/) !== 1) throw new Error('reloaded more than once');
    const why = logs.find((l) => /reloading with WebGL2/.test(l)).match(/failed to start \((.*)\); reloading/s)?.[1] ?? '';
    console.log(`ok   ${label}: reloaded once into WebGL2, menus (the WebGPU build: ${why.split('\n')[0].slice(0, 120)}; ${failure.length} page errors before)`);
  } finally {
    close();
  }
}

// The landing page of a site (tools/build-site.sh) and the server's redirects into the game.
const OURS = ['https://github.com/thesupersupersigma/rusty1v1LOL', 'https://discord.gg/trvtVNWzaf'];
async function site(base) {
  for (const [from, to] of [['/play', '/play/app/'], ['/play/', '/play/app/'], ['/play/app', '/play/app/'],
    ['/?connect=ws://127.0.0.1:1/ws&without=bots', '/play/app/?connect=ws://127.0.0.1:1/ws&without=bots'],
    ['/?without=bots', '/play/app/?without=bots'], ['/?gpu=webgl2', '/play/app/?gpu=webgl2'], ['/privacy', '/privacy/']]) {
    const r = await fetch(base + from, { redirect: 'manual' });
    if (r.status !== 302 || r.headers.get('location') !== to) throw new Error(`${from}: ${r.status} to ${r.headers.get('location')}, expected 302 to ${to}`);
  }
  if ((await fetch(`${base}/nope`)).status !== 404) throw new Error('/nope is not a 404');
  // The page's background per scheme (site/site.css: --paper).
  const paper = { dark: 'rgb(21, 28, 24)', light: 'rgb(237, 241, 234)' };
  for (const [path, name] of [['/', 'site'], ['/privacy/', 'privacy']]) {
    for (const [w, h, mobile] of [[1280, 800, false], [390, 844, true]]) {
      for (const scheme of ['dark', 'light']) {
        const tag = `${mobile ? 'phone' : 'desktop'}_${scheme}`;
        const p = await open(`${base}${path}`, `${name}-${tag}`, [], 0, async (page) => {
          await page('Emulation.setDeviceMetricsOverride', { width: w, height: h, deviceScaleFactor: mobile ? 2 : 1, mobile });
          await page('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-color-scheme', value: scheme }] });
        });
        try {
          for (let t = 0; t < 100 && await p.evaluate('document.readyState') !== 'complete'; t++) await sleep(100);
          await sleep(300);
          if (p.errors.length || p.logs.length) throw new Error(`console: ${[...p.errors, ...p.logs][0]}`);
          const wide = await p.evaluate('document.documentElement.scrollWidth - innerWidth');
          if (wide > 0) throw new Error(`${name} ${tag}: ${wide} px of horizontal scroll`);
          const bg = await p.evaluate('getComputedStyle(document.body).backgroundColor');
          if (bg !== paper[scheme]) throw new Error(`${name} ${tag}: background ${bg}`);
          const loaded = await p.evaluate("performance.getEntriesByType('resource').map((e) => e.name)");
          const away = loaded.filter((u) => !u.startsWith(`${base}/`));
          if (away.length) throw new Error(`requests off the host: ${away.join(', ')}`);
          // The canonical link names the public host, so it is checked by name, not fetched.
          const canonical = await p.evaluate(`document.querySelector('link[rel=canonical]')?.href`);
          if (canonical !== `https://1v1.thesupersupersigma.com${path}`) throw new Error(`${name}: canonical ${canonical}`);
          const links = await p.evaluate("[...document.querySelectorAll('a[href], link[href]:not([rel=canonical])')].map((a) => a.href)");
          for (const u of new Set(links)) {
            if (u.startsWith(`${base}/`)) {
              const hash = new URL(u).hash.slice(1);
              if (hash && !await p.evaluate(`!!document.getElementById(${JSON.stringify(hash)})`)) throw new Error(`no #${hash}`);
              const r = await fetch(u);
              if (!r.ok) throw new Error(`${u}: ${r.status}`);
            } else if (!OURS.some((o) => u === o || u.startsWith(`${o}/`))) {
              throw new Error(`a link off our GitHub and Discord: ${u}`);
            }
          }
          // The Open Graph image names the public host; the same path must be served here.
          const og = await p.evaluate(`document.querySelector('meta[property="og:image"]')?.content ?? ''`);
          if (og) {
            const r = await fetch(base + new URL(og).pathname);
            if (!r.ok || r.headers.get('content-type') !== 'image/png') throw new Error(`${og}: ${r.status} ${r.headers.get('content-type')}`);
          }
          await p.screenshot(`${name}_${tag}.png`, true);
          if (name === 'site' && tag === 'desktop_light') {
            // Keyboard focus: skip link, brand, four nav links, then the first button.
            for (let i = 0; i < 7; i++) {
              for (const type of ['keyDown', 'keyUp']) await p.page('Input.dispatchKeyEvent', { type, key: 'Tab', code: 'Tab', windowsVirtualKeyCode: 9 });
            }
            const focused = await p.evaluate('document.activeElement.textContent.trim()');
            if (focused !== 'Play in your browser') throw new Error(`seven Tabs focus ${JSON.stringify(focused)}`);
            await p.screenshot('site_focus.png');
          }
          if (!mobile && scheme === 'dark') console.log(`ok   ${name}: ${links.length} links, ${loaded.length} requests, all on ${base}`);
        } finally {
          p.close();
        }
      }
    }
  }
  console.log('ok   site: / and /privacy/, desktop and phone, dark and light: no errors, no horizontal scroll; the redirects; og.png');
}

// The tunnel's TLS end (cloudflared's job): https/wss on TLS_PORT into the server's plain port.
function tlsProxy(target) {
  const dir = join(root, 'target', 'web-smoke-tls');
  mkdirSync(dir, { recursive: true });
  const [key, cert] = [join(dir, 'key.pem'), join(dir, 'cert.pem')];
  if (!existsSync(cert)) {
    execFileSync('openssl', ['req', '-x509', '-newkey', 'rsa:2048', '-nodes', '-keyout', key, '-out', cert,
      '-days', '30', '-subj', '/CN=127.0.0.1', '-addext', 'subjectAltName=IP:127.0.0.1'], { stdio: 'ignore' });
  }
  const server = tlsServer({ key: readFileSync(key), cert: readFileSync(cert) }, (c) => {
    const up = tcpConnect(target, '127.0.0.1');
    c.pipe(up).pipe(c);
    const end = () => { c.destroy(); up.destroy(); };
    c.on('error', end);
    up.on('error', end);
  });
  server.listen(TLS_PORT, '127.0.0.1');
  return server;
}

async function browse(url, label) {
  const { page, evaluate, screenshot, logs, errors, close, start } = await open(url, label);
  try {
    await start();
    // Playing: the client logs this when the match clock starts.
    for (let t = 0; t < 600 && !logs.some((l) => l.includes('playing')) && !errors.length; t++) await sleep(500);
    if (errors.length) throw new Error(`page error while starting: ${errors[0]}`);
    if (!logs.some((l) => l.includes('playing'))) {
      await screenshot(`web_${label}_stuck.png`);
      throw new Error(`the match never started playing; last console lines:\n  ${logs.slice(-8).join('\n  ')}`);
    }
    await screenshot(`web_${label}_start.png`);
    // The match wants a click for the mouse (the pause menu's "click to resume" in the menus' case).
    for (const type of ['mousePressed', 'mouseReleased']) {
      await page('Input.dispatchMouseEvent', { type, x: 640, y: 360, button: 'left', clickCount: 1 });
    }
    const key = (type) => page('Input.dispatchKeyEvent', { type, key: 'w', code: 'KeyW', windowsVirtualKeyCode: 87 });
    await key('keyDown');
    await sleep(2000);
    await key('keyUp');
    await sleep(500);
    await screenshot(`web_${label}_walked.png`);
    if (errors.length) throw new Error(`page error while playing: ${errors[0]}`);
    const overlayHidden = await evaluate("document.getElementById('overlay').hidden");
    if (!overlayHidden) throw new Error(`overlay still up: ${await evaluate("document.getElementById('status').textContent")}`);
    gpuChecked(logs);
    console.log(`ok   ${label} (${GPU}): ${url}`);
  } finally {
    close();
  }
}

// The original's menus (`docs/port/ui.md`): a page driven by `&auto=` steps (the client's test driver,
// crates/client/src/autopilot.rs) until it logs `--auto: done`; `shot:` steps log `--auto: mark <file>`
// and this takes the picture. Fails on page errors or a step that never happens.
async function flow(url, label, extraFlags) {
  const { screenshot, logs, errors, close, start } = await open(url, label, extraFlags);
  try {
    await start();
    let seen = 0;
    for (let t = 0; t < 1800; t++) {
      for (; seen < logs.length; seen++) {
        const m = logs[seen].match(/--auto: mark (\S+)/);
        if (m) await screenshot(m[1]);
      }
      if (errors.length) throw new Error(`page error: ${errors[0]}`);
      if (logs.some((l) => /--auto: done/.test(l))) break;
      if (logs.some((l) => /--auto: step/.test(l))) throw new Error(logs.find((l) => /--auto: step/.test(l)));
      await sleep(500);
    }
    if (!logs.some((l) => /--auto: done/.test(l))) throw new Error(`never done; last console lines:\n  ${logs.slice(-8).join('\n  ')}`);
    gpuChecked(logs);
    return logs;
  } finally {
    close();
  }
}

// The game's frames per second over `ms` (needs `open(..., throttle)`).
async function fps(evaluate, ms) {
  const [f0, t0] = await evaluate('[window.__frames, performance.now()]');
  await sleep(ms);
  const [f1, t1] = await evaluate('[window.__frames, performance.now()]');
  return ((f1 - f0) * 1000) / (t1 - t0);
}

async function lowend(base, throttle) {
  const flags = [];
  const tag = `x${throttle}`;
  const t0 = Date.now();
  const a = await open(`${base}/`, `lowend-boot-${tag}`, flags, throttle);
  let menuFps, ready, menus;
  try {
    await a.start();
    ready = Date.now() - t0;
    for (let t = 0; t < 1200 && !a.logs.some((l) => /menu\.rs:\d+ menu\b/.test(l)) && !a.errors.length; t++) await sleep(100);
    if (!a.logs.some((l) => /menu\.rs:\d+ menu\b/.test(l))) throw new Error(`no menus; ${a.errors[0] ?? a.logs.slice(-4).join(' | ')}`);
    menus = Date.now() - t0;
    await sleep(2000);
    menuFps = await fps(a.evaluate, 5000);
    await a.screenshot(`web-lowend-${tag}-menu.png`);
    if (a.errors.length) throw new Error(`page error: ${a.errors[0]}`);
  } finally {
    a.close();
  }
  const mb = (b) => (b / 1e6).toFixed(1);
  const w = a.net.wasm;
  console.log(`ok   lowend ${tag} boot: wasm started ${(ready / 1000).toFixed(1)} s, menus ${(menus / 1000).toFixed(1)} s; ` +
    `${a.net.requests} requests, ${mb(a.net.wire)} MB over the wire (${mb(a.net.unpacked)} MB unpacked); ` +
    `wasm ${w ? `${mb(w.bytes)} MB in ${w.s.toFixed(1)} s` : '?'}; menus ${menuFps.toFixed(1)} fps`);
  const port = new URL(base).port;
  const b = await open(`${base}/?connect=ws://127.0.0.1:${port}/ws&name=Smoke`, `lowend-match-${tag}`, flags, throttle);
  try {
    const t1 = Date.now();
    await b.start();
    for (let t = 0; t < 600 && !b.logs.some((l) => l.includes('playing')) && !b.errors.length; t++) await sleep(500);
    if (!b.logs.some((l) => l.includes('playing'))) throw new Error(`never playing; ${b.errors[0] ?? b.logs.slice(-4).join(' | ')}`);
    const playing = Date.now() - t1;
    // The click captures the mouse; a slow page may lose the first one's gesture, so up to three.
    for (let i = 0; i < 3 && !(await b.evaluate('!!document.pointerLockElement')); i++) {
      for (const type of ['mousePressed', 'mouseReleased']) {
        await b.page('Input.dispatchMouseEvent', { type, x: 400, y: 225, button: 'left', clickCount: 1 });
      }
      await sleep(2000);
    }
    const idle = await fps(b.evaluate, 5000);
    await b.screenshot(`web-lowend-${tag}-match.png`);
    const key = (type) => b.page('Input.dispatchKeyEvent', { type, key: 'w', code: 'KeyW', windowsVirtualKeyCode: 87 });
    await key('keyDown');
    const walking = await fps(b.evaluate, 3000);
    await key('keyUp');
    await b.screenshot(`web-lowend-${tag}-walked.png`);
    // Headless Chromium may refuse the pointer lock to a synthetic click: not the game's fault.
    const errs = b.errors.filter((e) => !/Pointer Lock/.test(e));
    if (errs.length) throw new Error(`page error: ${errs[0]}`);
    console.log(`ok   lowend ${tag} match: playing after ${(playing / 1000).toFixed(1)} s; ${idle.toFixed(1)} fps idle, ` +
      `${walking.toFixed(1)} fps walking`);
  } finally {
    b.close();
  }
}

if (arg('--only') === 'lowend') {
  const web = resolve(arg('--web') ?? join(root, 'dist/web'));
  const port = Number(arg('--port') ?? 9897);
  const exe = resolve(arg('--server') ?? join(root, 'target/release/rusty1v1-server'));
  const db = arg('--db') ? ['--db', resolve(arg('--db'))] : [];
  run(exe, ['--bind', `127.0.0.1:${port}`, '--web-root', web, '--mode', 'Practice', '--max-players', '1', ...db], 'rusty1v1-server (lowend)');
  await waitHttp(`http://127.0.0.1:${port}/index.html`);
  let failed = 0;
  for (const t of (arg('--throttle') ?? '1').split(',').map(Number)) {
    try {
      await lowend(`http://127.0.0.1:${port}`, t);
    } catch (e) {
      failed++;
      console.error(`FAIL lowend x${t}: ${e.message}`);
    }
  }
  cleanup();
  process.exit(failed ? 1 : 0);
}

// Sign in with providers through the local mock (Task 25). The pages are real ones, not `&auto=` (an auto page keeps
// its profile in memory, and the sign-in leaves the page and comes back to plain /play/app/): the account is made
// over the API and put in the page's localStorage, and the test clicks the canvas where the buttons are.
async function oauth(base, mockExe, port) {
  const mockOut = run(mockExe, [`127.0.0.1:${port + 1}`], 'mock_oauth');
  const mock = `http://127.0.0.1:${port + 1}`;
  await new Promise((ok) => mockOut.stdout.once('data', ok));
  const env = { RUSTY1V1_PUBLIC_URL: base };
  for (const p of ['GOOGLE', 'DISCORD', 'GITHUB']) {
    Object.assign(env, {
      [`RUSTY1V1_OAUTH_${p}_CLIENT_ID`]: 'mock-id', [`RUSTY1V1_OAUTH_${p}_CLIENT_SECRET`]: 'mock-secret',
      [`RUSTY1V1_OAUTH_${p}_AUTH_URL`]: `${mock}/authorize`, [`RUSTY1V1_OAUTH_${p}_TOKEN_URL`]: `${mock}/token`,
      [`RUSTY1V1_OAUTH_${p}_USER_URL`]: `${mock}/user`,
    });
  }
  env.RUSTY1V1_OAUTH_GOOGLE_ISSUER = mock;
  const db = join(root, 'target', `web-smoke-oauth-${Date.now()}.sqlite`);
  const web = resolve(arg('--web') ?? join(root, 'dist/web'));
  const exe = resolve(arg('--server') ?? join(root, 'target/release/rusty1v1-server'));
  const srv = run(exe, ['--bind', `127.0.0.1:${port}`, '--web-root', web, '--db', db], 'rusty1v1-server (oauth)', env);
  const serverLog = [];
  srv.stderr.on('data', (d) => serverLog.push(...String(d).split('\n').filter(Boolean)));
  await waitHttp(`${base}/healthz`);
  const api = async (method, path, token, body) => {
    const r = await fetch(`${base}/api/v1${path}`, {
      method, body, headers: token ? { Authorization: `Bearer ${token}` } : {},
    });
    return [r.status, await r.json().catch(() => null)];
  };
  const [, providers] = await api('GET', '/oauth');
  if (providers.providers.join() !== 'google,discord,github') throw new Error(`providers on: ${JSON.stringify(providers)}`);
  // A guest with a name (its progress), as the page would have made it.
  const [, guest] = await api('POST', '/guest');
  const t = guest.token;
  await api('PUT', '/me/name', t, JSON.stringify({ name: 'WebOA' }));
  const [, before] = await api('GET', '/me', t);
  const { page, evaluate, screenshot, logs, errors, close, start } = await open(`${base}/healthz`, 'oauth');
  let seen = 0;
  const until = async (re, what) => {
    for (let n = 0; n < 240; n++) {
      if (errors.length) throw new Error(`page error: ${errors[0]}`);
      for (; seen < logs.length; seen++) if (re.test(logs[seen])) return;
      await sleep(500);
    }
    throw new Error(`${what} never happened; last console lines:\n  ${logs.slice(-8).join('\n  ')}`);
  };
  // A click on the canvas at (x, y) of the 1280-wide page: the pointer moves there first, as a mouse does.
  const click = async (x, y) => {
    await page('Input.dispatchMouseEvent', { type: 'mouseMoved', x, y });
    await sleep(400);
    await page('Input.dispatchMouseEvent', { type: 'mousePressed', x, y, button: 'left', clickCount: 1 });
    await sleep(150);
    await page('Input.dispatchMouseEvent', { type: 'mouseReleased', x, y, button: 'left', clickCount: 1 });
    await sleep(1500);
  };
  // Where the buttons are (calibrated from this run's own screenshots, at Chromium's 1280 x 577 headless page).
  const AT = {
    profile: [55, 55], account: [1066, 48], row: (i) => [640, 245 + 53.5 * i], deny: [496, 451], confirm: [782, 451],
  };
  try {
    await evaluate(`localStorage.setItem('rusty1v1LOL.profile', '(name: Some("WebOA"), guest_tokens: {"${base}/api/v1": "${t}"})')`);
    await page('Page.navigate', { url: `${base}/play/app/` });
    await start();
    await until(/account: signed in as Some\("WebOA"\)/, 'signing in with the stored token');
    await sleep(3000);
    await screenshot('web_oauth_0_lobby.png');
    await click(...AT.profile);
    await screenshot('web_oauth_0_profile.png');
    await click(...AT.account);
    await screenshot('web_oauth_1_account.png');
    // Google: the tab goes to the mock and comes back to /play/app/?login=, which the page redeems.
    await click(...AT.row(0));
    await until(/account: linked google/, 'the Google link');
    await sleep(3000);
    if (!(await evaluate('location.search === ""'))) throw new Error(`the login code stayed in the address bar: ${await evaluate('location.href')}`);
    await screenshot('web_oauth_2_linked_google.png');
    await click(...AT.row(1));
    await until(/account: linked discord/, 'the Discord link');
    await sleep(3000);
    await screenshot('web_oauth_3_linked_discord.png');
    let [, m] = await api('GET', '/me', t);
    if (m.links.join() !== 'google,discord' || m.id !== before.id || m.name !== 'WebOA') throw new Error(`after two links: ${JSON.stringify(m)}`);
    await click(...AT.row(0));
    await until(/account: unlinked/, 'the unlink');
    await sleep(2000);
    await screenshot('web_oauth_4_unlinked.png');
    [, m] = await api('GET', '/me', t);
    if (m.links.join() !== 'discord') throw new Error(`after the unlink: ${JSON.stringify(m)}`);
    await click(...AT.deny);
    await screenshot('web_oauth_5_delete_ask.png');
    await click(...AT.deny);
    await screenshot('web_oauth_6_delete_again.png');
    await click(...AT.deny);
    await until(/account: deleted/, 'the deletion');
    await sleep(4000);
    await screenshot('web_oauth_7_deleted.png');
    if ((await api('GET', '/me', t))[0] !== 401) throw new Error('the deleted account\'s token still signs in');
    const text = (await evaluate("localStorage.getItem('rusty1v1LOL.profile')")) ?? '';
    const fresh = text.match(/"http:\/\/127\.0\.0\.1:\d+\/api\/v1":\s*"([a-z0-9]+)"/)?.[1];
    if (!fresh || fresh === t) throw new Error(`no fresh guest after the deletion: ${text.slice(0, 300)}`);
    [, m] = await api('GET', '/me', fresh);
    if (m.name !== null || m.links.length) throw new Error(`the fresh guest: ${JSON.stringify(m)}`);
    const leak = serverLog.find((l) => /login=|code=|token=/.test(l));
    if (leak) throw new Error(`a code in the server's log: ${leak}`);
    console.log('ok   oauth: a named guest linked Google then Discord through the mock, unlinked Google, deleted the account');
  } catch (e) {
    await screenshot('web_oauth_fail.png');
    throw e;
  } finally {
    close();
  }
}

if (arg('--only') === 'oauth') {
  const port = Number(arg('--port') ?? 9898);
  let failed = 0;
  try {
    await oauth(`http://127.0.0.1:${port}`, resolve(arg('--mock') ?? join(root, 'target/debug/examples/mock_oauth')), port);
  } catch (e) {
    failed++;
    console.error(`FAIL oauth: ${e.message}`);
  }
  cleanup();
  process.exit(failed ? 1 : 0);
}

const web = resolve(arg('--web') ?? join(root, 'dist/web'));
if (!existsSync(join(web, 'index.html'))) throw new Error(`no ${web}/index.html; run tools/build-web.sh`);
// Where the game is: a site has it under /play/app/.
const APP = existsSync(join(web, 'play/app/index.html')) ? '/play/app/' : '/';
const docker = arg('--docker');
const external = arg('--lobby')?.replace(/\/$/, '');
const server = resolve(arg('--server') ?? join(root, 'target/release/rusty1v1-server'));
if (!docker && !existsSync(server)) throw new Error(`no ${server}; cargo build --release -p rusty1v1-server`);
const only = arg('--only');
const wanted = (label) => (only ? only === label : label !== 'flow-tls') && (label !== 'site' || APP !== '/') &&
  (!label.startsWith('fallback') || GPU === 'webgl2');

// Every server serves the page too (`--web-root`): one port for the page and the game.
const serve = (port, extra, label) => docker
  ? (containers.push(`rusty1v1-smoke-${port}`),
    run('docker', ['run', '--rm', '--name', `rusty1v1-smoke-${port}`, '-p', `127.0.0.1:${port}:9800`, '-v', `${web}:/srv/web:ro`,
      '-v', `${join(root, 'data/original')}:/app/data:ro`, docker, ...extra], label))
  : run(server, ['--bind', `127.0.0.1:${port}`, '--web-root', web, ...extra], label);
// One player per room: the developer URL plays Practice online alone.
serve(GAME_PORT, ['--mode', 'Practice', '--max-players', '1'], 'rusty1v1-server');
serve(WAVE2_PORT, ['--mode', 'GrandBattleRoyale', '--max-players', '1'], 'rusty1v1-server (BR)');
if (wanted('online-zombies')) serve(ZOMBIES_PORT, ['--mode', 'Zombies', '--max-players', '1'], 'rusty1v1-server (Zombies)');
serve(BOOT_PORT, [], 'rusty1v1-server (boot)');
// The menus' online flow plays the default `1v1` through the lobby.
const lobby = serve(FLOW_PORT, [], 'rusty1v1-server (lobby)');
const partyDb = docker ? '/tmp/party.sqlite' : join(root, 'target', `web-smoke-party-${Date.now()}.sqlite`);
if (!external && (wanted('party') || wanted('friendly'))) serve(PARTY_PORT, ['--db', partyDb, '--dev-accounts'], 'rusty1v1-server (party)');
const lobbyLog = [];
lobby.stderr.on('data', (d) => lobbyLog.push(...String(d).split('\n').filter(Boolean)));
for (const p of [GAME_PORT, WAVE2_PORT, BOOT_PORT, FLOW_PORT, ...(wanted('online-zombies') ? [ZOMBIES_PORT] : [])]) await waitHttp(`http://127.0.0.1:${p}/index.html`);
if (external) await waitHttp(`${external}/healthz`);
let failed = 0;
if (wanted('boot')) {
  try {
    await boot(`${external ?? `http://127.0.0.1:${BOOT_PORT}`}${APP}`);
  } catch (e) {
    failed++;
    console.error(`FAIL boot: ${e.message}`);
  }
}
{
  const base = `${external ?? `http://127.0.0.1:${BOOT_PORT}`}${APP}`;
  for (const [label, url, flags] of [['fallback-no-adapter', `${base}?gpu=webgpu`, []],
    ['fallback-device-lost', base, ['--enable-unsafe-webgpu']]]) {
    // `--only fallback` runs both.
    if (!wanted(label) && !(only === 'fallback' && GPU === 'webgl2')) continue;
    try {
      await fallback(url, label, flags);
    } catch (e) {
      failed++;
      console.error(`FAIL ${label}: ${e.message}`);
    }
  }
}
if (wanted('site')) {
  try {
    await site(external ?? `http://127.0.0.1:${BOOT_PORT}`);
  } catch (e) {
    failed++;
    console.error(`FAIL site: ${e.message}`);
  }
}
const at = `http://127.0.0.1:${GAME_PORT}`;
for (const [label, url] of [
  // Through the menus: name, the mode select's Free Build (Practice), Play.
  ['offline', `${at}${APP}?auto=${encodeURIComponent(['type:Smoke', 'click:enter_name/Ok (Button)',
    'click:lobby/BottomPanel/ChangeModeButtonChapter2', 'click:choose_mode/Content/Items/Content/Practice/MediumButtons/ChangeModeButton',
    'click:lobby/BottomPanel/PlayButtonParent/PlayButton'].join(';'))}`],
  // `?connect=` still overrides the page's own server. With a site this is an old link to `/`, redirected to the game.
  ['online', `${at}/?connect=ws://127.0.0.1:${GAME_PORT}/ws&name=Smoke&skin=quick.cyber`],
  // Wave 2 (Task 12): AimTrainer offline through the menus, a Battle Royale room online (15 bots).
  ['offline-wave2', `${at}${APP}?auto=${encodeURIComponent(['type:Smoke', 'click:enter_name/Ok (Button)',
    'mode:AimTrainer', 'click:lobby/BottomPanel/PlayButtonParent/PlayButton'].join(';'))}`],
  ['online-wave2', `http://127.0.0.1:${WAVE2_PORT}${APP}?connect=ws://127.0.0.1:${WAVE2_PORT}/ws&name=Smoke`],
  // Task 20: a Zombies run online (waves of the server's zombies).
  ['online-zombies', `http://127.0.0.1:${ZOMBIES_PORT}${APP}?connect=ws://127.0.0.1:${ZOMBIES_PORT}/ws&name=Smoke`],
]) {
  if (!wanted(label)) continue;
  try {
    await browse(url, label);
  } catch (e) {
    failed++;
    console.error(`FAIL ${label}: ${e.message}`);
  }
}
// Two pages from the main menu: matchmaking, the match (scripted players), the result screen, Play
// again, matched again. The pages name no server: they play on the one that served them.
for (const label of ['flow', 'flow-tls']) {
  if (!wanted(label)) continue;
  const tls = label === 'flow-tls';
  const proxy = tls ? tlsProxy(Number(new URL(external ?? `http://127.0.0.1:${FLOW_PORT}`).port)) : null;
  const plain = external ?? `http://127.0.0.1:${FLOW_PORT}`;
  const base = tls ? `https://127.0.0.1:${TLS_PORT}` : plain;
  const flags = tls ? ['--ignore-certificate-errors'] : [];
  const tag = tls ? 'tls_' : '';
  const R = 'results/Container/ResultScreensContainer/1v1LeaderboardResults/BottomPanel/BarContainer';
  const steps = (name, bot) => [`type:${name}`, 'click:enter_name/Ok (Button)',
    'click:lobby/BottomPanel/PlayButtonParent/PlayButton', `shot:web_${tag}flow_queue_${name}.png`, 'until:match',
    `bot:${bot}`, `shot:web_${tag}flow_match_${name}.png`, `until:${R}/Continue`, `shot:web_${tag}flow_result_${name}.png`,
    `click:${R}/PlayAgain`, 'until:match', 'wait:3', `shot:web_${tag}flow_again_${name}.png`, 'wait:15',
    `shot:web_${tag}flow_again_later_${name}.png`, 'quit'].join(';');
  const page = (name, bot) => `${base}${APP}?auto=${encodeURIComponent(steps(name, bot))}`;
  const before = lobbyLog.filter((l) => /event=room_opened/.test(l)).length;
  try {
    const a = flow(page('WebA', 'shooter'), `${label}A`, flags);
    await sleep(20000);
    const b = flow(page('WebB', 'builder'), `${label}B`, flags);
    const [la, lb] = await Promise.all([a, b]);
    for (const [n, l] of [['WebA', la], ['WebB', lb]]) {
      const matches = l.filter((x) => /match: 1v1/.test(x)).length;
      if (matches < 2) throw new Error(`${n} played ${matches} matches, expected 2 (Play again)`);
      const want = tls ? `wss://127.0.0.1:${TLS_PORT}/ws` : `${plain.replace(/^http/, 'ws')}/ws`;
      if (!l.some((x) => x.includes(`at ${want}`))) throw new Error(`${n} did not queue at ${want}`);
    }
    // An external server's log is not ours to read: the two matches each page played are the check then.
    const rooms = external ? 2 : lobbyLog.filter((l) => /event=room_opened/.test(l)).length - before;
    if (rooms < 2) throw new Error(`the server opened ${rooms} rooms, expected 2:\n  ${lobbyLog.slice(-10).join('\n  ')}`);
    console.log(`ok   ${label}: two pages${tls ? ' over https/wss' : ''}, matched, result, Play again, matched again (${rooms} rooms)`);
  } catch (e) {
    failed++;
    console.error(`FAIL ${label}: ${e.message}`);
  } finally {
    proxy?.close();
  }
}
if (wanted('party')) {
  const base = external ?? `http://127.0.0.1:${PARTY_PORT}`;
  await waitHttp(`${base}/healthz`);
  const PLAY = 'click:lobby/BottomPanel/PlayButtonParent/PlayButton';
  const member = ['type:WebPB', 'click:enter_name/Ok (Button)', 'until:top_panel/FriendsButton/Notification',
    'click:top_panel/FriendsButton', 'click:friends/Content/Tabs/InvitesButton/InActive',
    'click:friend_row:WebPA/LayoutGroup/AcceptButton', 'wait:1', 'click:top_panel/HomeButton',
    'until:confirmation/Popup/ButtonsHolder/ConfirmButton', 'shot:web_party_invite_B.png',
    'click:confirmation/Popup/ButtonsHolder/ConfirmButton', 'wait:5', 'shot:web_party_member_B.png', 'until:match', 'wait:5',
    'shot:web_party_match_B.png', 'quit'];
  const leader = ['type:WebPA', 'click:enter_name/Ok (Button)', 'wait:2', 'click:top_panel/FriendsButton', 'wait:1',
    'type:WebPB', 'click:friends/Sidebar/AddButton', 'until:friend_row:WebPB/LayoutGroup/InviteButton',
    'click:friend_row:WebPB/LayoutGroup/InviteButton', 'click:top_panel/HomeButton', 'until:party_names/NameContainer2',
    'mode:FFA_Normal', 'wait:4', 'shot:web_party_leader_A.png', PLAY, 'until:match', 'wait:5', 'shot:web_party_match_A.png',
    'quit'];
  const page = (steps) => `${base}${APP}?auto=${encodeURIComponent(steps.join(';'))}`;
  try {
    // The member first: the leader looks them up by name.
    const b = flow(page(member), 'partyB', []);
    await sleep(30000);
    const a = flow(page(leader), 'partyA', []);
    const [la, lb] = await Promise.all([a, b]);
    for (const [n, l] of [['WebPA', la], ['WebPB', lb]]) {
      if (!l.some((x) => /match: FFA_Normal/.test(x))) throw new Error(`${n} never played FFA_Normal with the party`);
      if (!l.some((x) => /account: signed in/.test(x))) throw new Error(`${n} never signed in`);
    }
    console.log('ok   party: two guests, friends, one party, the leader\'s Play took both into FFA_Normal');
  } catch (e) {
    failed++;
    console.error(`FAIL party: ${e.message}`);
  }
}
if (wanted('friendly')) {
  const base = external ?? `http://127.0.0.1:${PARTY_PORT}`;
  await waitHttp(`${base}/healthz`);
  const F = 'lobby/RightSidePanel/FriendlyBattleLayout';
  const member = ['type:WebFB', 'click:enter_name/Ok (Button)', 'until:top_panel/FriendsButton/Notification',
    'click:top_panel/FriendsButton', 'click:friends/Content/Tabs/InvitesButton/InActive',
    'click:friend_row:WebFA/LayoutGroup/AcceptButton', 'wait:1', 'click:top_panel/HomeButton',
    'until:confirmation/Popup/ButtonsHolder/ConfirmButton', 'click:confirmation/Popup/ButtonsHolder/ConfirmButton',
    `until:${F}/FriendlyBattleOptions/Champ Level`, 'wait:3', 'shot:web_friendly_member_B.png', 'until:match', 'wait:5',
    'shot:web_friendly_match_B.png', 'quit'];
  const leader = ['type:WebFA', 'click:enter_name/Ok (Button)', 'wait:2', 'click:top_panel/FriendsButton', 'wait:1',
    'type:WebFB', 'click:friends/Sidebar/AddButton', 'until:friend_row:WebFB/LayoutGroup/InviteButton',
    'click:friend_row:WebFB/LayoutGroup/InviteButton', 'click:top_panel/HomeButton', 'until:party_names/NameContainer2',
    'mode:1v1', `click:${F}/FriendlyBattle`, `field:${F}/FriendlyBattleOptions/Champ Level=7`, 'wait:8',
    'shot:web_friendly_leader_A.png', 'click:lobby/BottomPanel/PlayButtonParent/PlayButton', 'until:match', 'wait:5',
    'shot:web_friendly_match_A.png', 'quit'];
  const page = (steps) => `${base}${APP}?auto=${encodeURIComponent(steps.join(';'))}`;
  try {
    const b = flow(page(member), 'friendlyB', []);
    await sleep(30000);
    const a = flow(page(leader), 'friendlyA', []);
    const [la, lb] = await Promise.all([a, b]);
    for (const [n, l] of [['WebFA', la], ['WebFB', lb]]) {
      if (!l.some((x) => /match: 1v1/.test(x))) throw new Error(`${n} never played 1v1 with the party`);
      if (!l.some((x) => /champion: \S+ at level 7/.test(x))) throw new Error(`${n} did not play at champion level 7`);
    }
    console.log('ok   friendly: a party of two, Friendly Match on at champion level 7, both played 1v1 at level 7');
  } catch (e) {
    failed++;
    console.error(`FAIL friendly: ${e.message}`);
  }
}
cleanup();
process.exit(failed ? 1 : 0);
