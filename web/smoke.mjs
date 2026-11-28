// Opens the built website in headless Chrome. It checks that the front page's
// own links and pictures are there and that the demo draws a frame.
//
//   CHROME=/path/to/chrome node web/smoke.mjs dist/web shot.png [steps.json]
//
// The screenshot is of the demo; one of the front page is saved beside it, with
// `-site` added to its name.
//
// It talks to Chrome over its debugging pipe, so it needs nothing but Node.
// `steps.json` is a list of things to do once the game is up, each one of
// {"click": [x, y]}, {"drag": [x, y, toX, toY]} (right button),
// {"wheel": [x, y, deltaY]}, {"key": ["KeyV", "v"]}, {"size": [w, h]},
// {"wait": ms} or {"shot": path}.

import { spawn } from 'node:child_process';
import { existsSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { tmpdir } from 'node:os';
import { extname, join } from 'node:path';

const [folder, shot, stepsFile] = process.argv.slice(2);
const chrome = process.env.CHROME ?? 'google-chrome';
if (!folder || !shot) {
  throw new Error('usage: node web/smoke.mjs <folder> <screenshot.png> [steps.json]');
}

const types = {
  '.html': 'text/html; charset=utf-8',
  '.js': 'text/javascript',
  '.wasm': 'application/wasm',
  '.css': 'text/css',
  '.png': 'image/png',
  '.svg': 'image/svg+xml',
};
// Served under a path, as GitHub Pages serves a project.
const server = createServer((request, response) => {
  const path = new URL(request.url, 'http://localhost').pathname;
  const asked = path.replace(/^\/OpenDC\//, '');
  const name = asked === '' || asked.endsWith('/') ? `${asked}index.html` : asked;
  try {
    if (!path.startsWith('/OpenDC/') || name.includes('..')) {
      throw new Error('outside');
    }
    const body = readFileSync(join(folder, name));
    response.writeHead(200, { 'content-type': types[extname(name)] ?? 'text/plain' });
    response.end(body);
  } catch {
    response.writeHead(404).end();
  }
});
await new Promise((done) => server.listen(0, '127.0.0.1', done));
const address = `http://127.0.0.1:${server.address().port}/OpenDC/`;

const browser = spawn(
  chrome,
  [
    '--headless=new',
    '--remote-debugging-pipe',
    `--user-data-dir=${mkdtempSync(join(tmpdir(), 'opendc-chrome-'))}`,
    '--no-first-run',
    '--window-size=1280,824',
    // Machines that test have no graphics card, so WebGL is drawn in software.
    '--use-angle=swiftshader',
    '--enable-unsafe-swiftshader',
    ...(process.env.CHROME_FLAGS?.split(' ') ?? []),
    'about:blank',
  ],
  { stdio: ['ignore', 'ignore', 'ignore', 'pipe', 'pipe'] },
);

const waiting = new Map();
const problems = [];
let last = 0;
let received = '';
browser.stdio[4].setEncoding('utf8');
browser.stdio[4].on('data', (chunk) => {
  received += chunk;
  const messages = received.split('\0');
  received = messages.pop();
  for (const text of messages) {
    const message = JSON.parse(text);
    if (message.id) {
      const { resolve, reject } = waiting.get(message.id);
      waiting.delete(message.id);
      if (message.error) {
        reject(new Error(message.error.message));
      } else {
        resolve(message.result);
      }
    } else if (message.method === 'Runtime.exceptionThrown') {
      const details = message.params.exceptionDetails;
      problems.push(details.exception?.description ?? details.text);
    } else if (message.method === 'Runtime.consoleAPICalled') {
      const words = message.params.args.map((a) => a.value ?? a.description).join(' ');
      console.log(`  ${message.params.type}: ${words.slice(0, 300)}`);
      if (message.params.type === 'error') {
        problems.push(words);
      }
    }
  }
});

function send(method, params = {}, sessionId = undefined) {
  last += 1;
  const id = last;
  browser.stdio[3].write(`${JSON.stringify({ id, method, params, sessionId })}\0`);
  return new Promise((resolve, reject) => waiting.set(id, { resolve, reject }));
}

const sleep = (ms) => new Promise((done) => setTimeout(done, ms));

// Every file the pages name on this site has to be in the folder.
function checkLinks() {
  for (const pageName of ['index.html', 'demo/index.html']) {
    const text = readFileSync(join(folder, pageName), 'utf8');
    for (const [, target] of text.matchAll(/(?:href|src)="([^"]+)"/g)) {
      if (/^(https?:|#|data:)/.test(target)) {
        continue;
      }
      let path = join(folder, pageName, '..', target.split(/[?#]/)[0]);
      if (target.endsWith('/')) {
        path = join(path, 'index.html');
      }
      if (!existsSync(path)) {
        throw new Error(`${pageName} links to ${target}, which is not there`);
      }
    }
  }
}

async function run() {
  const { targetId } = await send('Target.createTarget', { url: 'about:blank' });
  const { sessionId } = await send('Target.attachToTarget', { targetId, flatten: true });
  const page = (method, params) => send(method, params, sessionId);
  await page('Runtime.enable');
  await page('Page.enable');
  await page('Emulation.setDeviceMetricsOverride', {
    width: 1280,
    height: 824,
    deviceScaleFactor: 1,
    mobile: false,
  });
  const evaluate = async (expression) =>
    (await page('Runtime.evaluate', { expression, returnByValue: true })).result.value;
  const capture = async (path, whole = false) => {
    const { data } = await page('Page.captureScreenshot', {
      format: 'png',
      captureBeyondViewport: whole,
    });
    writeFileSync(path, Buffer.from(data, 'base64'));
  };

  await page('Page.navigate', { url: address });
  let loaded = false;
  for (let tries = 0; tries < 100 && !loaded; tries += 1) {
    await sleep(100);
    loaded = await evaluate(
      "location.pathname === '/OpenDC/' && document.readyState === 'complete'",
    );
  }
  // Pictures further down wait to be scrolled to, so ask for them now.
  await evaluate("document.querySelectorAll('img').forEach((i) => { i.loading = 'eager'; })");
  await sleep(1500);
  const broken = await evaluate(
    "[...document.images].filter((i) => !i.naturalWidth).map((i) => i.src).join(' ')",
  );
  if (!loaded || broken) {
    throw new Error(`the front page did not load: ${broken}`);
  }
  await capture(shot.replace(/(\.png)?$/, '-site.png'), true);
  checkLinks();

  await page('Page.navigate', { url: `${address}demo/` });
  let state;
  for (let tries = 0; tries < 600 && !['running', 'failed'].includes(state); tries += 1) {
    await sleep(100);
    state = await evaluate('document.body?.dataset.opendc');
  }
  await sleep(2000);
  await capture(shot);
  if (state !== 'running') {
    const why = await evaluate("document.getElementById('failure-why')?.textContent");
    throw new Error(`the demo is not running (${state ?? 'still loading'}): ${why}`);
  }

  const steps = stepsFile ? JSON.parse(readFileSync(stepsFile, 'utf8')) : [];
  for (const step of steps) {
    if (step.click) {
      const [x, y] = step.click;
      const mouse = (type) =>
        page('Input.dispatchMouseEvent', { type, x, y, button: 'left', clickCount: 1 });
      await page('Input.dispatchMouseEvent', { type: 'mouseMoved', x, y });
      await mouse('mousePressed');
      await mouse('mouseReleased');
      await sleep(400);
    } else if (step.key) {
      const [code, key] = step.key;
      const text = key.length === 1 ? key : undefined;
      await page('Input.dispatchKeyEvent', { type: 'keyDown', code, key, text });
      await page('Input.dispatchKeyEvent', { type: 'keyUp', code, key });
      await sleep(400);
    } else if (step.wheel) {
      const [x, y, deltaY] = step.wheel;
      await page('Input.dispatchMouseEvent', { type: 'mouseWheel', x, y, deltaX: 0, deltaY });
      await sleep(400);
    } else if (step.drag) {
      const [x, y, toX, toY] = step.drag;
      const mouse = (type, atX, atY, buttons) =>
        page('Input.dispatchMouseEvent', { type, x: atX, y: atY, button: 'right', buttons });
      await mouse('mousePressed', x, y, 2);
      await mouse('mouseMoved', toX, toY, 2);
      await mouse('mouseReleased', toX, toY, 0);
      await sleep(400);
    } else if (step.size) {
      const [width, height] = step.size;
      await page('Emulation.setDeviceMetricsOverride', {
        width,
        height,
        deviceScaleFactor: 1,
        mobile: false,
      });
      await sleep(800);
    } else if (step.wait) {
      await sleep(step.wait);
    } else if (step.shot) {
      await capture(step.shot);
    }
  }
  if (problems.length > 0) {
    throw new Error(`the page reported errors:\n${problems.join('\n')}`);
  }
  console.log('the demo is running');
}

const timeout = setTimeout(() => {
  console.error('timed out');
  browser.kill('SIGKILL');
  process.exit(1);
}, 150_000);
try {
  await run();
} catch (error) {
  console.error(error.message);
  process.exitCode = 1;
} finally {
  clearTimeout(timeout);
  browser.kill();
  server.close();
}
