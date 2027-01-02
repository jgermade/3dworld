// The modeller's page, in a browser, with a mouse and a keyboard.
//
// What the interface does is tested in `app/`, where it is written. What is
// asked here is whether the page is that interface: that a press lands where it
// is drawn, that keys, the wheel, the clipboard and files arrive, and that
// nothing of the browser's own gets in the way.
//
// It finds things to press by their names in the interface's own accessibility
// tree, as `tools/ui_drive.py` does on the desktop.
//
// Needs `npm install` in this directory, and `make web-modeller` to have run.

import { spawn } from 'node:child_process';
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';
import fs from 'node:fs';
import path from 'node:path';

const here = path.dirname(fileURLToPath(import.meta.url));
const root = path.resolve(here, '..', '..');
const { chromium } = createRequire(import.meta.url)('playwright');
const OPT_CHROME = '/opt/pw-browsers/chromium-1194/chrome-linux/chrome';
const executablePath =
  process.env.W3D_CHROME ?? (fs.existsSync(OPT_CHROME) ? OPT_CHROME : undefined);

const failures = [];
function check(name, ok, detail = '') {
  console.log(`${ok ? 'ok  ' : 'FAIL'}  ${name}${detail === '' ? '' : ` — ${detail}`}`);
  if (!ok) failures.push(name);
}

const server = spawn('python3', [path.join(root, 'web', 'serve.py'), '--port', '0', '--no-isolation'],
  { stdio: ['ignore', 'pipe', 'inherit'] });
const url = await new Promise((resolve, reject) => {
  server.stdout.on('data', (d) => {
    const at = String(d).match(/http:\/\/[\d.]+:\d+\//);
    if (at) resolve(at[0]);
  });
  setTimeout(() => reject(new Error('serve.py did not report a port')), 10000).unref();
});
const browser = await chromium.launch({
  executablePath, args: ['--no-sandbox', '--enable-unsafe-swiftshader'],
});

/** A modeller, and hands to use it with. */
async function modeller(options = {}) {
  const context = await browser.newContext({
    viewport: { width: 1280, height: 800 }, acceptDownloads: true, ...options,
  });
  const page = await context.newPage();
  const complaints = [];
  page.on('console', (m) => m.type() === 'error' && complaints.push(m.text()));
  page.on('pageerror', (e) => complaints.push(String(e)));
  await page.goto(url);
  await page.waitForFunction(() => globalThis.__w3d?.ready || globalThis.__w3d?.error, null,
    { timeout: 30000 });
  const it = {
    page,
    complaints,
    error: await page.evaluate(() => globalThis.__w3d.error),
    status: () => page.evaluate(() => globalThis.__w3d.modeller.status()),
    /** Until everything that was asked for has been drawn. */
    settle: () => page.evaluate(async () => {
      for (let i = 0; i < 6; i += 1) await new Promise((r) => requestAnimationFrame(r));
    }),
    async map() {
      await page.evaluate(() => globalThis.__w3d.modeller.map());
      await it.settle();
      const [text, scale] = await page.evaluate(
        () => [globalThis.__w3d.modeller.map() ?? '', devicePixelRatio]);
      return text.trim().split('\n').map((line) => {
        const [role, name, value, at] = line.split('\t');
        const [x0, y0, x1, y1] = at.split(' ').map((v) => Number(v) / scale);
        return { role, name, value, x: (x0 + x1) / 2, y: (y0 + y1) / 2 };
      });
    },
    async find(name) {
      const found = (await it.map()).find((w) => w.role !== 'TextRun'
        // A menu has the shortcut after the name.
        && (w.name === name || w.name.startsWith(`${name} Ctrl`)));
      if (!found) throw new Error(`nothing is called ${name}`);
      return found;
    },
    async press(name) {
      const at = await it.find(name);
      await page.mouse.click(at.x, at.y);
      await it.settle();
    },
    value: async (name) => Number((await it.find(name)).value),
    async drag([x0, y0], [x1, y1], button = 'left') {
      await page.mouse.move(x0, y0);
      await it.settle();
      await page.mouse.down({ button });
      for (let i = 1; i <= 8; i += 1) {
        await page.mouse.move(x0 + ((x1 - x0) * i) / 8, y0 + ((y1 - y0) * i) / 8);
        await it.settle();
      }
      await page.mouse.up({ button });
      await it.settle();
    },
    picture: async () => (await page.locator('canvas').screenshot()).toString('base64'),
    /** The middle of the canvas, where what was added stands. */
    middle: await page.evaluate(() => {
      const c = document.querySelector('canvas');
      return [c.clientWidth / 2, c.clientHeight / 2];
    }),
  };
  return it;
}

try {
  console.log('\n-- with a mouse and a keyboard');
  const m = await modeller();
  const [cx, cy] = m.middle;
  check('it opens', !m.error, m.error ?? '');
  await m.press('Box');
  check('a press lands on what is drawn', (await m.status()) === 'added Box 1', await m.status());
  await m.settle();
  check('and only there: what was added is still selected', (await m.value('Position Z')) === 0);

  await m.drag([cx, cy - 109], [cx, cy - 169]);
  const up = await m.value('Position Z');
  check('an arrow takes it up', up > 0, `Z ${up}`);
  await m.page.keyboard.press('Control+z');
  await m.settle();
  check('Ctrl Z puts it back', (await m.value('Position Z')) === 0, await m.status());
  await m.page.keyboard.press('Control+Shift+z');
  await m.settle();
  check('Ctrl Shift Z does it again', (await m.value('Position Z')) === up);

  await m.press('Size X');
  await m.page.keyboard.press('Control+a');
  await m.page.keyboard.type('35');
  await m.page.keyboard.press('Enter');
  await m.settle();
  check('a number can be written', (await m.value('Size X')) === 35, await m.value('Size X'));
  const field = await m.find('Size X');
  await m.drag([field.x, field.y], [field.x + 40, field.y]);
  check('and dragged', (await m.value('Size X')) > 35, await m.value('Size X'));

  let before = await m.picture();
  await m.page.mouse.move(cx, cy);
  await m.page.mouse.wheel(0, -300);
  await m.settle();
  check('the wheel looks closer', before !== (await m.picture()));
  before = await m.picture();
  await m.drag([300, 500], [380, 520]);
  check('a drag beside it turns the view', before !== (await m.picture()));
  before = await m.picture();
  await m.drag([300, 500], [380, 520], 'middle');
  check('the middle button moves it', before !== (await m.picture()));
  const menu = await m.page.evaluate(() => new Promise((r) => {
    addEventListener('contextmenu', (e) => r(e.defaultPrevented), { once: true });
    document.querySelector('canvas').dispatchEvent(
      new MouseEvent('contextmenu', { bubbles: true, cancelable: true }));
  }));
  check("the right button does not open the browser's menu", menu);

  await m.page.keyboard.press('Control+d');
  await m.settle();
  check('Ctrl D is a copy and not a bookmark', /cop|dupl/i.test(await m.status()), await m.status());
  await m.page.keyboard.press('Delete');
  await m.settle();
  check('Delete deletes', /delet/i.test(await m.status()), await m.status());

  console.log('\n-- keys on the screen');
  await m.press('Lock Shift');
  const shift = (await m.map()).some((w) => w.name.startsWith('Shift ·') || /^Shift/.test(w.value));
  check('Shift stays down', shift);
  await m.press('Lock Shift');

  console.log('\n-- files');
  check('it knows that this is not saved',
    await m.page.evaluate(() => globalThis.__w3d.modeller.unsaved()));
  m.page.once('dialog', (d) => d.accept('mine'));
  const coming = m.page.waitForEvent('download', { timeout: 10000 });
  await m.page.mouse.click(cx, 5);
  await m.page.keyboard.press('Control+s');
  const saved = await coming;
  check('it is saved by the name that was given', saved.suggestedFilename() === 'mine.w3d',
    saved.suggestedFilename());
  await m.settle();
  check('and is not unsaved any more',
    !(await m.page.evaluate(() => globalThis.__w3d.modeller.unsaved())));
  const file = await saved.path();
  const other = await modeller();
  await other.press('File');
  const chooser = other.page.waitForEvent('filechooser', { timeout: 10000 });
  await other.press('Open…');
  const choose = await chooser;
  await choose.setFiles({
    name: 'mine.w3d', mimeType: 'application/octet-stream', buffer: fs.readFileSync(file),
  });
  await other.page.waitForFunction(() => /open/i.test(globalThis.__w3d.modeller.status()));
  await other.settle();
  await other.press('Box 1');
  check('another page opens it, and it is the same',
    (await other.value('Position Z')) === up && (await other.value('Size X')) > 35,
    `Z ${await other.value('Position Z')}, X ${await other.value('Size X')}`);
  await other.press('File');
  const plate = other.page.waitForEvent('download', { timeout: 10000 });
  other.page.on('dialog', (d) => d.accept());
  await other.press('Export 3MF as it stands…');
  const print = fs.readFileSync(await (await plate).path());
  check('a 3MF to print comes out', print.subarray(0, 2).toString() === 'PK', `${print.length} bytes`);

  console.log('\n-- the window');
  await other.page.setViewportSize({ width: 1500, height: 900 });
  await other.settle();
  const size = await other.page.evaluate(() => {
    const c = document.querySelector('canvas');
    return [c.width, c.clientWidth];
  });
  check('the canvas grows with it', size[0] === 1500 && size[1] === 1500, size.join(' of '));
  await other.press('Sphere');
  check('and a press still lands', (await other.status()).startsWith('added Sphere'));
  await other.page.waitForTimeout(1500);
  const drawn = await other.page.evaluate(async () => {
    let n = 0;
    const { modeller } = globalThis.__w3d;
    for (let i = 0; i < 30; i += 1) {
      await new Promise((r) => requestAnimationFrame(r));
      n += modeller.frame(performance.now() / 1000) ? 1 : 0;
    }
    return n;
  });
  check('nothing is drawn while nothing happens', drawn <= 2, `${drawn} of 30 frames`);

  const sharp = await modeller({ deviceScaleFactor: 2 });
  await sharp.press('Cylinder');
  check('on a screen with twice the pixels a press lands too',
    (await sharp.status()).startsWith('added Cylinder'), await sharp.status());

  console.log('\n-- from a sketch');
  const d = await modeller();
  const [mx, my] = d.middle;
  await d.press('New sketch');
  await d.press('Floor');
  await d.drag([mx - 100, my - 60], [mx + 100, my + 60]);
  const one = await d.picture();
  check('a rectangle let go is a rectangle', (await d.status()).split('×').length === 2,
    await d.status());
  await d.press('Circle');
  await d.drag([mx, my], [mx + 30, my]);
  check('and there is room for another in it', (await d.status()).startsWith('Ø'),
    await d.status());
  check('which is drawn where the first was', (await d.picture()) !== one);
  await d.page.keyboard.press('Enter');
  await d.settle();
  check('it is a sketch when it is finished', (await d.status()).startsWith('added Sketch 1'),
    await d.status());
  await d.page.mouse.click(mx + 60, my);
  await d.settle();
  check('a press inside an outline takes hold of it', (await d.status()).includes('the arrow'),
    await d.status());
  await d.drag([mx, my - 60], [mx, my - 160]);
  check('and its arrow gives it volume', (await d.status()).startsWith('solid'), await d.status());
  await d.page.keyboard.press('Enter');
  await d.settle();
  check('which is a part', (await d.status()) === 'added Solid 2', await d.status());
  const wide = await d.value('Size X');
  check('and the sketch is still there', (await d.map()).some((w) => w.name === 'Sketch 1'));
  await d.page.keyboard.press('Control+z');
  await d.settle();
  check('Ctrl Z takes the part away', (await d.status()).startsWith('undid'), `${wide}`);

  // What is held in the middle of a drag counts at once.
  const k = await modeller();
  await k.press('New sketch');
  await k.press('Floor');
  await k.drag([mx - 120, my - 40], [mx - 40, my + 40]);
  await k.page.mouse.move(mx + 20, my - 120);
  await k.settle();
  await k.page.mouse.down();
  for (const [x, y] of [[60, -60], [100, 20], [103, 43]]) {
    await k.page.mouse.move(mx + x, my + y);
    await k.settle();
  }
  const level = await k.status();
  await k.page.keyboard.down('Shift');
  await k.settle();
  const [wide2, high2] = (await k.status()).split(' × ');
  check('Shift in the middle of a drag makes it square', wide2 === high2 && !!high2,
    await k.status());
  await k.page.keyboard.up('Shift');
  await k.page.keyboard.down('Control');
  await k.settle();
  const free = await k.status();
  check('Ctrl lets go of what it was level with', free !== level, `${level}, then ${free}`);
  await k.page.keyboard.up('Control');
  await k.settle();
  check('and it is level again after', (await k.status()) === level, await k.status());
  await k.page.mouse.up();

  const h = await modeller();
  await h.press('Box');
  await h.page.mouse.click(mx - 80, my + 20);
  await h.settle();
  check('a second press on a part is for one of its faces', (await h.status()).includes('Face #'),
    await h.status());
  await h.press('Draw here');
  await h.press('Circle');
  await h.drag([mx, my], [mx + 60, my]);
  await h.press('Finish sketch');
  // By its arrow, through the face and into the part.
  await h.page.mouse.click(504, 457);
  await h.settle();
  check('on a part there is the part to add to or to cut', (await h.status()).includes('cuts it'),
    await h.status());
  await h.drag([416, 501], [556, 431]);
  check('pushed in, it cuts', (await h.status()).startsWith('cuts'), await h.status());
  await h.press('Done');
  check('and there is a hole', (await h.status()) === 'cut Box 1', await h.status());

  // Its sides are in the planes of the part's own, which is what its kernel gives
  // up on, and in the page that would be the end of it.
  const f = await modeller();
  await f.press('Box');
  await f.page.mouse.click(mx - 80, my + 20);
  await f.settle();
  await f.press('Draw here');
  await f.drag([mx - 158, my - 45], [mx + 158, my + 45]);
  check('what goes from side to side does', (await f.status()).startsWith('20 ×'),
    await f.status());
  await f.press('Finish sketch');
  await f.page.mouse.click(504, 457);
  await f.settle();
  await f.drag([416, 501], [360, 529]);
  check('pulled out, it adds', (await f.status()).startsWith('adds'), await f.status());
  await f.press('Done');
  check('and is added to the part', (await f.status()) === 'added to Box 1', await f.status());

  for (const [name, it] of [['first', m], ['second', other], ['sharp', sharp], ['drawn', d],
    ['held', k], ['drilled', h], ['flush', f]]) {
    check(`the ${name} page has nothing to complain of`, it.complaints.length === 0,
      it.complaints.join('\n').slice(0, 500));
  }
  check('the licence and the notices are there', await m.page.evaluate(async () => {
    const all = [...document.querySelectorAll('a[data-notice]')];
    const got = await Promise.all(all.map((a) => fetch(a.href).then((r) => r.ok)));
    return got.length === 2 && got.every(Boolean);
  }));
} catch (e) {
  check('it got to the end', false, String(e?.stack ?? e).slice(0, 800));
} finally {
  await browser.close();
  server.kill();
}
console.log(failures.length ? `\n${failures.length} failed` : '\nall passed');
process.exit(failures.length ? 1 : 0);
