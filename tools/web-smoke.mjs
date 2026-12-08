// Web smoke test: loads dist/web in headless Chromium (software WebGL2) offline and online, presses
// "Click to play", walks for two seconds and fails on any panic, page error, shader error or a game
// that never starts playing (the online run wears a non-default skin, `&skin=`). Needs Node 22+ (built-in WebSocket) and a Chromium; no npm packages.
//
//   cd ~/rusty1v1LOL && node tools/web-smoke.mjs [--chrome <path>] [--shots <dir>] [--only offline|online|offline-wave2|online-wave2|flow]
//
// Since v0.10.0 a third run, `flow`, opens two pages on the original's menus and plays the online 1v1 through
// the server's lobby twice (Play again), driven by the client's `&auto=` test steps.
//
// It serves dist/web on 127.0.0.1 and starts target/release/rusty1v1-server on 127.0.0.1 for the
// online run (build both first: tools/build-web.sh, cargo build --release -p rusty1v1-server).
import { spawn } from 'node:child_process';
import { existsSync, mkdirSync, readdirSync, writeFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { join, resolve } from 'node:path';

const root = resolve(import.meta.dirname, '..');
const args = process.argv.slice(2);
const arg = (name) => { const i = args.indexOf(name); return i >= 0 ? args[i + 1] : undefined; };
const shots = arg('--shots');
const chrome = arg('--chrome') ?? findChrome();
const WEB_PORT = 8791, GAME_PORT = 9891, FLOW_PORT = 9892;
// Wave 2 (Task 12): a Battle Royale room of one player, filled with bots.
const WAVE2_PORT = 9893;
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

function run(cmd, argv, label) {
  const c = spawn(cmd, argv, { stdio: ['ignore', 'pipe', 'pipe'] });
  c.on('exit', (code) => { if (!c.killedOnPurpose && code) console.error(`${label} exited with ${code}`); });
  children.push(c);
  return c;
}

function cleanup() { for (const c of children) { c.killedOnPurpose = true; c.kill('SIGTERM'); } }
process.on('exit', cleanup);

async function waitHttp(url) {
  for (let i = 0; i < 100; i++) {
    try { if ((await fetch(url)).ok) return; } catch {}
    await sleep(100);
  }
  throw new Error(`${url} never answered`);
}

// One Chromium per run: a minimal CDP client over the browser's WebSocket.
async function open(url, label) {
  const profile = join(root, 'target', `web-smoke-${label}`);
  const c = run(chrome, ['--headless=new', '--no-sandbox', `--user-data-dir=${profile}`,
    '--use-angle=swiftshader', '--enable-unsafe-swiftshader', '--window-size=1280,720',
    '--remote-debugging-port=0', '--autoplay-policy=no-user-gesture-required', 'about:blank'], 'chromium');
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
  await page('Page.navigate', { url });
  const evaluate = async (expr) => (await page('Runtime.evaluate', { expression: expr, returnByValue: true })).result.value;
  const screenshot = async (name) => {
    if (!shots) return;
    const { data } = await page('Page.captureScreenshot', { format: 'png' });
    mkdirSync(shots, { recursive: true });
    writeFileSync(join(shots, name), Buffer.from(data, 'base64'));
  };
  const close = () => { ws.close(); c.killedOnPurpose = true; c.kill('SIGTERM'); };
  // Loading: the button is enabled once the wasm has started; then it is pressed.
  const start = async () => {
    let ready = false;
    for (let t = 0; t < 600 && !ready && !errors.length; t++) {
      ready = await evaluate("!document.getElementById('play').disabled");
      if (!ready) await sleep(500);
    }
    if (errors.length) throw new Error(`page error while loading: ${errors[0]}`);
    if (!ready) throw new Error(`never ready: ${await evaluate("document.getElementById('status').textContent")}`);
    await evaluate("document.getElementById('play').click()");
  };
  return { page, evaluate, screenshot, logs, errors, close, start };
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
    console.log(`ok   ${label}: ${url}`);
  } finally {
    close();
  }
}

// The original's menus (`docs/port/ui.md`): a page driven by `&auto=` steps (the client's test driver,
// crates/client/src/autopilot.rs) until it logs `--auto: done`; `shot:` steps log `--auto: mark <file>`
// and this takes the picture. Fails on page errors or a step that never happens.
async function flow(url, label) {
  const { screenshot, logs, errors, close, start } = await open(url, label);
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
    return logs;
  } finally {
    close();
  }
}

const web = join(root, 'dist/web');
if (!existsSync(join(web, 'index.html'))) throw new Error('no dist/web; run tools/build-web.sh');
const server = join(root, 'target/release/rusty1v1-server');
if (!existsSync(server)) throw new Error('no target/release/rusty1v1-server; cargo build --release -p rusty1v1-server');

run(join(root, 'tools/serve-web.sh'), ['--bind', '127.0.0.1', '--port', String(WEB_PORT)], 'serve-web');
// One player per room: the developer URL plays Practice online alone.
run(server, ['--bind', `127.0.0.1:${GAME_PORT}`, '--mode', 'Practice', '--max-players', '1'], 'rusty1v1-server');
run(server, ['--bind', `127.0.0.1:${WAVE2_PORT}`, '--mode', 'GrandBattleRoyale', '--max-players', '1'], 'rusty1v1-server (BR)');
// The menus' online flow plays the default `1v1` through the lobby.
const lobby = run(server, ['--bind', `127.0.0.1:${FLOW_PORT}`], 'rusty1v1-server (lobby)');
const lobbyLog = [];
lobby.stderr.on('data', (d) => lobbyLog.push(...String(d).split('\n').filter(Boolean)));
await waitHttp(`http://127.0.0.1:${WEB_PORT}/index.html`);
let failed = 0;
for (const [label, url] of [
  // Through the menus: name, the mode select's Free Build (Practice), Play.
  ['offline', `http://127.0.0.1:${WEB_PORT}/?auto=${encodeURIComponent(['type:Smoke', 'click:enter_name/Ok (Button)',
    'click:lobby/BottomPanel/ChangeModeButtonChapter2', 'click:choose_mode/Content/Items/Content/Practice/MediumButtons/ChangeModeButton',
    'click:lobby/BottomPanel/PlayButtonParent/PlayButton'].join(';'))}`],
  ['online', `http://127.0.0.1:${WEB_PORT}/?connect=ws://127.0.0.1:${GAME_PORT}&name=Smoke&skin=quick.cyber`],
  // Wave 2 (Task 12): AimTrainer offline through the menus, a Battle Royale room online (15 bots).
  ['offline-wave2', `http://127.0.0.1:${WEB_PORT}/?auto=${encodeURIComponent(['type:Smoke', 'click:enter_name/Ok (Button)',
    'mode:AimTrainer', 'click:lobby/BottomPanel/PlayButtonParent/PlayButton'].join(';'))}`],
  ['online-wave2', `http://127.0.0.1:${WEB_PORT}/?connect=ws://127.0.0.1:${WAVE2_PORT}&name=Smoke`],
]) {
  if (arg('--only') && arg('--only') !== label) continue;
  try {
    await browse(url, label);
  } catch (e) {
    failed++;
    console.error(`FAIL ${label}: ${e.message}`);
  }
}
// Two pages from the main menu: matchmaking, the match (scripted players), the result screen, Play
// again, matched again.
if (!arg('--only') || arg('--only') === 'flow') {
  const R = 'results/Container/ResultScreensContainer/1v1LeaderboardResults/BottomPanel/BarContainer';
  const steps = (name, bot) => [`type:${name}`, 'click:enter_name/Ok (Button)',
    'click:lobby/BottomPanel/PlayButtonParent/PlayButton', `shot:web_flow_queue_${name}.png`, 'until:match',
    `bot:${bot}`, `shot:web_flow_match_${name}.png`, `until:${R}/Continue`, `shot:web_flow_result_${name}.png`,
    `click:${R}/PlayAgain`, 'until:match', 'wait:3', `shot:web_flow_again_${name}.png`, 'wait:15',
    `shot:web_flow_again_later_${name}.png`, 'quit'].join(';');
  const page = (name, bot) => `http://127.0.0.1:${WEB_PORT}/?server=127.0.0.1:${FLOW_PORT}&auto=${encodeURIComponent(steps(name, bot))}`;
  try {
    const a = flow(page('WebA', 'shooter'), 'flowA');
    await sleep(20000);
    const b = flow(page('WebB', 'builder'), 'flowB');
    const [la, lb] = await Promise.all([a, b]);
    for (const [n, l] of [['WebA', la], ['WebB', lb]]) {
      const matches = l.filter((x) => /match: 1v1/.test(x)).length;
      if (matches < 2) throw new Error(`${n} played ${matches} matches, expected 2 (Play again)`);
    }
    const rooms = lobbyLog.filter((l) => /event=room_opened/.test(l));
    if (rooms.length < 2) throw new Error(`the server opened ${rooms.length} rooms, expected 2:\n  ${lobbyLog.slice(-10).join('\n  ')}`);
    console.log(`ok   flow: two pages, matched, result, Play again, matched again (${rooms.length} rooms)`);
  } catch (e) {
    failed++;
    console.error(`FAIL flow: ${e.message}`);
  }
}
cleanup();
process.exit(failed ? 1 : 0);
