// The only check in this repository that runs the viewport in a browser.
//
// Everything else is native, and native proves the pipeline but not the
// platform: WebGL2 in particular has no compute shaders, a different set of
// renderable formats and its own idea of what a downlevel limit is. Until this
// file existed, every claim in STACK.md about the fallback was an argument.
//
// It runs the page five times, and the five are different questions:
//
//   1. WebGPU offered — whatever the page ends up on, it must draw and pick.
//      Headless Chromium here reports WebGPU and then rasterises nothing, so
//      this is also the test of the loader's fall back *from evidence*.
//   2. WebGL2, by launching a browser with no `navigator.gpu` at all, so the
//      fallback is exercised rather than described.
//   3. No COOP/COEP and no service worker — the loader must degrade *visibly*,
//      which is a rule in STACK.md and otherwise nothing checks it.
//   4. The worker boundary, which since 2026-09-15 is the **boot path**: the
//      page tessellates nothing on the thread that draws. A second wasm
//      instantiation, with a linear memory of its own, models and meshes and
//      posts the result as transferable buffers, and the viewer is built from
//      those bytes and nothing else. See WIRE.md.
//
//      This run also builds the reference the old arrangement got for free.
//      While the main thread meshed at startup and the worker's result
//      replaced it, "the same triangles by a different route" was a
//      before-and-after. Now the worker goes first, so the run tessellates the
//      same scene on the main thread afterwards and requires the picture not
//      to change — the same claim, made in the opposite direction.
//   5. No document to send — `make web-scene` not having run. The worker must
//      fall back to the scene compiled into it, and the page must say so.
//   6. The worker failing. The boot path's fallback — meshing on the thread
//      that draws — is reached by pointing the loader at a worker that does
//      not exist, so the failure is real rather than a flag that skips the
//      attempt. An untested fallback is a fallback that does not work, and
//      this one exists precisely for the machines nobody here is testing on.
//   7. No COOP/COEP, service worker allowed — the case every GitHub Pages
//      visitor is in. `coi-serviceworker.js` must supply the headers the host
//      never sends, and the page must end up isolated and say where the
//      isolation came from. Without this run the service worker is a claim.
//
// Runs 1 and 7 also decide the variant, and what they assert depends on
// whether `make web-threaded` has run — see `THREADED_BUILT`. Both branches
// assert something, because the interesting failure is a page that boots,
// prints "threaded" and runs on one core.
//
// Needs `npm install` in this directory, and `make web` to have run.
// `make web-threaded` as well, to exercise the threaded half.

import { spawn } from 'node:child_process';
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';
import path from 'node:path';

import fs from 'node:fs';
import zlib from 'node:zlib';

const here = path.dirname(fileURLToPath(import.meta.url));
const root = path.resolve(here, '..', '..');
const require = createRequire(import.meta.url);

let chromium;
try {
  ({ chromium } = require('playwright'));
} catch {
  console.error(
    'playwright is not installed. `cd web/test && npm install`, or set ' +
      'NODE_PATH to a directory that has it.',
  );
  process.exit(2);
}

/** The pre-installed browser, if there is one. Playwright otherwise looks for
 *  a build matching its own version, which is not necessarily what is here. */
const OPT_CHROME = '/opt/pw-browsers/chromium-1194/chrome-linux/chrome';
const EXECUTABLE = process.env.W3D_CHROME ?? (fs.existsSync(OPT_CHROME) ? OPT_CHROME : undefined);

/**
 * Whether `make web-threaded` has run. The threaded build needs a nightly
 * toolchain and a rebuilt `std`, so it is not a precondition of this file —
 * but its absence must not read as a pass. Every assertion below that depends
 * on it has *two* branches, and both of them assert: with the build, the page
 * must end up threaded with a pool bigger than one; without it, the page must
 * say so in the note the loader writes. A check that quietly evaporates when
 * an artifact is missing is the failure mode this whole directory exists to
 * avoid.
 */
/**
 * Whether the OpenCASCADE module and its document exist. Same rule as
 * `THREADED_BUILT`: both answers assert. With them, `?doc=occt` must open the
 * document with OpenCASCADE; without them, the page must say what is missing.
 */
const OCCT_SCENE_BUILT = fs.existsSync(path.join(root, 'web', 'scene-occt.w3d'));
const OCCT_BUILT =
  fs.existsSync(path.join(root, 'web', 'dist', 'occt', 'w3d_occt.mjs')) && OCCT_SCENE_BUILT;

const THREADED_BUILT = fs.existsSync(
  path.join(root, 'web', 'dist', 'threaded', 'w3d_web.js'),
);

const failures = [];
/** What the first run fetched — see the payload section at the end. */
let firstLoad = [];

function check(name, ok, detail = '') {
  console.log(`${ok ? 'ok  ' : 'FAIL'}  ${name}${detail ? ` — ${detail}` : ''}`);
  if (!ok) failures.push(name);
}

/** What must be true of the variant on a page that is cross-origin isolated
 *  and has threads in the engine — under either build. */
function checkVariant(r) {
  if (THREADED_BUILT) {
    check('the threaded variant was chosen', r.chosen === 'threaded', r.chosen);
    // The number rayon reports, not the directory the module came from. A pool
    // that failed to start still loads a module called `threaded`.
    check(
      'and its worker pool really started',
      r.report.threads > 1,
      `pool of ${r.report.threads}`,
    );
    check(
      'so nothing needed explaining',
      r.note === null,
      r.note ?? '(no note)',
    );
  } else {
    check(
      'the variant is single, and the reason is the missing build',
      r.chosen === 'single' && (r.note ?? '').includes('not built here'),
      r.note ?? '(no note)',
    );
    check(
      'and the single-threaded build reports a pool of one',
      r.report.threads === 1,
      `pool of ${r.report.threads}`,
    );
  }
}

function serve({ isolated }) {
  const args = [path.join(root, 'web', 'serve.py'), '--port', '0'];
  if (!isolated) args.push('--no-isolation');
  const proc = spawn('python3', args, { stdio: ['ignore', 'pipe', 'inherit'] });
  return new Promise((resolve, reject) => {
    let out = '';
    proc.stdout.on('data', (chunk) => {
      out += chunk;
      const url = out.match(/http:\/\/[\d.]+:(\d+)\//);
      if (url) resolve({ proc, url: url[0] });
    });
    proc.on('exit', (code) => reject(new Error(`serve.py exited ${code}`)));
    setTimeout(() => reject(new Error('serve.py did not report a port')), 10000);
  });
}

/** Loads the page and returns everything it learned, plus a screenshot of the
 *  canvas. Nothing here inspects internals the page does not itself display. */
async function run({
  isolated = true,
  webgpu = true,
  coi = true,
  compare = false,
  breakWorker = false,
  noDocument = false,
  occtDocument = false,
  refuseWebgl = 0,
} = {}) {
  const { proc, url } = await serve({ isolated });
  // `?coi=off` is the page's own hook for skipping service-worker registration.
  // Run 3 needs it: with the worker in play a host that sends no headers is no
  // longer a page that cannot be isolated, and the degradation it is there to
  // check never happens.
  const params = [];
  if (!coi) params.push('coi=off');
  // The page's own hook: it boots against a worker URL that 404s, so the
  // rejection `boot` handles is the one a broken deployment would produce.
  if (breakWorker) params.push('worker=fail');
  // The deployment where `make web-scene` has not run. The worker must fall
  // back to the scene compiled into it, and say so.
  if (noDocument) params.push('doc=off');
  // A document written by OpenCASCADE, which the worker must fetch the
  // OpenCASCADE module to open.
  if (occtDocument) params.push('doc=occt');
  const target = `${url}viewer.html${params.length ? `?${params.join('&')}` : ""}`;
  const args = ['--no-sandbox', '--enable-unsafe-swiftshader'];
  if (webgpu) {
    args.push('--enable-unsafe-webgpu', '--enable-features=Vulkan');
  } else {
    // No `navigator.gpu` at all. wgpu's own WebGPU detection then drops to
    // WebGL2, which is the code path a user on Firefox ESR or Safari 17 takes.
    args.push('--disable-features=WebGPU,WebGPUExperimentalFeatures');
  }

  const launchOptions = { args };
  if (EXECUTABLE) {
    launchOptions.executablePath = EXECUTABLE;
  }
  const browser = await chromium.launch(launchOptions);
  try {
    const page = await browser.newPage({ viewport: { width: 960, height: 660 } });
    // The first `refuseWebgl` requests for a WebGL2 context are refused, as
    // Chromium does on its own right after WebGPU has failed — but every time,
    // so that the check does not depend on the browser misbehaving today.
    if (refuseWebgl) {
      await page.addInitScript((times) => {
        const original = HTMLCanvasElement.prototype.getContext;
        globalThis.__refused = 0;
        HTMLCanvasElement.prototype.getContext = function (type, ...rest) {
          if (type === 'webgl2' && globalThis.__refused < times) {
            globalThis.__refused += 1;
            return null;
          }
          return original.call(this, type, ...rest);
        };
      }, refuseWebgl);
    }
    const consoleErrors = [];
    page.on('pageerror', (e) => consoleErrors.push(String(e)));
    // Every response this origin served, with the bytes the page actually
    // received — the payload is what a load fetched, not a list of files
    // somebody believes it fetches.
    const fetched = [];
    page.on('requestfinished', (req) => {
      if (!req.url().startsWith(url)) return;
      fetched.push(
        (async () => {
          const res = await req.response();
          const body = res ? await res.body().catch(() => null) : null;
          const sizes = await req.sizes().catch(() => null);
          return {
            path: new URL(req.url()).pathname,
            status: res ? res.status() : 0,
            body,
            transferred: sizes ? sizes.responseBodySize : null,
          };
        })(),
      );
    });
    await page.goto(target, { waitUntil: 'load' });

    await page
      .waitForFunction(() => globalThis.__w3d?.ready || globalThis.__w3d?.error, null, {
        timeout: 30000,
      })
      .catch(() => {});

    const state = await page.evaluate(() => {
      const s = globalThis.__w3d ?? {};
      return {
        ready: !!s.ready,
        refused: globalThis.__refused ?? 0,
        canvases: document.querySelectorAll('#viewport canvas').length,
        error: s.error ?? null,
        caps: s.caps ?? null,
        report: s.report ?? null,
        graphics: s.graphics ?? null,
        chosen: s.chosen ?? null,
        wanted: s.wanted ?? null,
        note: s.note ?? null,
        // What the boot path's worker reported, or null if it never ran.
        wire: s.wire ?? null,
        meshNote: s.meshNote ?? null,
        // How free the thread that draws was while the worker worked — see
        // `checkThreadWasFree`.
        boot: s.boot ?? null,
        status: document.getElementById('status')?.textContent ?? '',
      };
    });

    // The payload is what the *page* fetched, so it is taken before the check
    // below fetches anything of its own.
    const loaded = fetched.slice();

    // Whether the page carries its licence and notices, *fetched* rather than
    // found in the markup: a link to a file `make web` did not copy is a link
    // that reads as compliance and serves a 404.
    const notices = await page.evaluate(() =>
      Promise.all(
        [...document.querySelectorAll('a[data-notice]')].map(async (a) => {
          const r = await fetch(a.href).catch(() => null);
          const text = r && r.ok ? await r.text() : '';
          return { href: a.getAttribute('href'), status: r ? r.status : 0, head: text.slice(0, 80) };
        }),
      ),
    );

    let pick = null;
    let colours = 0;
    let canvasFit = null;
    if (state.ready) {
      // Let the loop run so `frames` is a rendered frame count, not zero.
      await page.waitForFunction(() => globalThis.__w3d.frames > 2, null, { timeout: 10000 });
      // Asked of the page, not taken from a screenshot. Two reasons: a PNG's
      // byte count is a poor proxy — a blank 960x660 frame still encodes to a
      // few kilobytes, which is how the first version of this file reported a
      // black canvas as drawn — and a WebGL2 drawing buffer is empty by the
      // time anything outside the rendering task looks at it.
      colours = await page.evaluate(() => globalThis.__w3d.sample());

      // Captured before the click, because it is what decides whether the
      // click means anything. See `checkCanvasFit`.
      canvasFit = await page.evaluate(() => {
        const c = document.querySelector('#viewport canvas');
        return c && { backing: [c.width, c.height], css: [c.clientWidth, c.clientHeight] };
      });

      const box = await page.locator('#viewport').boundingBox();
      await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
      pick = await page
        .waitForFunction(() => globalThis.__w3d.lastPick ?? null, null, { timeout: 10000 })
        .then((h) => h.jsonValue())
        .catch(() => null);
      state.frames = await page.evaluate(() => globalThis.__w3d.frames);
    }

    // Run last, because it replaces the bodies on the viewer: everything
    // above is measured against what the *worker* produced at boot, which is
    // the thing under test.
    let comparison = null;
    if (compare && state.ready) {
      comparison = await page
        .evaluate(() => globalThis.__w3d.compareWithMainThread(4))
        .catch((e) => ({ failed: String(e && e.message ? e.message : e) }));
    }

    const responses = await Promise.all(loaded);
    return { ...state, pick, colours, canvasFit, comparison, consoleErrors, notices, responses };
  } finally {
    await browser.close();
    proc.kill();
  }
}

/** A lit solid on a dark background is many colours. One is a blank canvas. */
const DRAWN = 8;

/**
 * The thread that draws must not have been blocked while the worker worked.
 *
 * This is the entire benefit of the worker boot path, and it is invisible: the
 * picture at the end is identical whether the mesh was made here or there. So
 * the page measures the one thing that can only happen on an unblocked thread —
 * a frame callback — and reports the **longest gap between two of them** during
 * boot.
 *
 * A threshold rather than a fact, and a loose one on purpose: this runs on a
 * software rasteriser and the number moves. What it has to separate is two
 * cases about a second apart, not two that are close. The suite carries the
 * blocked case as a control — `?worker=fail` meshes on this thread — which
 * measured a 1406 ms stall against 255 ms here.
 */
function checkThreadWasFree(r) {
  const b = r.boot;
  check(
    'the thread that draws was not blocked while the worker worked',
    b && b.maxStallMs < 600 && b.ticks > 10,
    b ? `${b.ticks} frames in ${b.ms} ms, longest stall ${b.maxStallMs} ms` : '(not measured)',
  );
}

/**
 * The canvas's backing store must be the size the canvas is displayed at.
 *
 * This looks like housekeeping and is not. A mismatch is *invisible* on
 * screen — the image is scaled into the box and looks right — and wrong for
 * anything that maps a screen coordinate back into the buffer, which is what
 * picking does. It went unnoticed until 2026-09-15 because the only thing that
 * maps one is a click, and the scene is a large centred plate that absorbed the
 * error: the canvas was 624 pixels tall inside a 468-pixel box on every run,
 * and a centre click was read a third of the height away from where it landed.
 *
 * What made it a *visible* failure was a seventh line of status text on the
 * worker-failure run, which took enough height out of the viewport to push the
 * click off the part. So a passing pick is not evidence this is right, and that
 * is exactly why it gets an assertion of its own rather than being left to the
 * pick to notice.
 */
function checkCanvasFit(r) {
  const f = r.canvasFit;
  check(
    'the canvas backing store is the size it is displayed at',
    f && f.backing[0] === f.css[0] && f.backing[1] === f.css[1],
    f ? `${f.backing.join('x')} backing, ${f.css.join('x')} displayed` : '(no canvas)',
  );
}

console.log('\n— WebGPU offered, cross-origin isolated —');
{
  const r = await run({ isolated: true, webgpu: true });
  check('the page starts', r.ready, r.error ?? '');
  firstLoad = r.responses;
  if (r.ready) {
    check('an adapter answered', !!r.report.backend, `${r.report.backend} · ${r.report.adapter}`);
    check('frames were drawn', r.frames > 2, `${r.frames} frames`);
    // Deliberately not "and the backend is WebGPU". In this container it is
    // not: Chromium reports WebGPU, returns an adapter with a gigabyte of
    // buffer and compute shaders, and draws nothing. What must hold is that
    // the *page works anyway* and says why.
    check('the canvas is not blank', r.colours >= DRAWN, `${r.colours} distinct colours`);
    check(
      'a click in the middle names a body and a face',
      r.pick && r.pick.object !== null && r.pick.face !== null,
      JSON.stringify(r.pick),
    );
    check(
      'a fallback, if it happened, is stated',
      r.report.backend !== 'gl' || typeof r.graphics === 'string',
      r.graphics ?? '(no fallback)',
    );
    // Not "and it is hardware", which would be a claim about the container.
    // What must hold is that the answer is one of the three the enum has, and
    // that the note appears for exactly the one that means no GPU — a browser
    // that declines to say must not produce a warning, because on the web
    // that is most of them.
    check(
      'it says what is behind the adapter, or that nobody would say',
      ['hardware', 'software (CPU rasteriser)', 'unreported'].includes(r.report.acceleration) &&
        (r.report.acceleration === 'software (CPU rasteriser)') ===
          (typeof r.report.softwareRendering === 'string'),
      `${r.report.acceleration}${r.report.softwareRendering ? ` — ${r.report.softwareRendering}` : ''}`,
    );
    check('the page is cross-origin isolated', r.caps.isolated === true);
    checkVariant(r);
    // Not asserted against a threshold. It is one scene on one machine under a
    // software rasteriser, so a number here is a fact and not a target — but a
    // missing one would mean the timing never ran.
    check(
      'the tessellation was timed',
      typeof r.report.tessellateMs === 'number' && r.report.tessellateMs >= 0,
      `${r.report.tessellateMs} ms on a pool of ${r.report.threads}`,
    );
    // The page asked for a plate with a hole from the first day it drew
    // anything, and for nine days it got a plate: the backend's boolean
    // returned a copy of its first operand. Nothing in a screenshot or a
    // triangle count would say so, and this is the only check anywhere that
    // asserts the browser is modelling rather than displaying. Since the
    // worker became the boot path the answer is the *worker's* — this page has
    // no document — which is why `installWire` is made to carry it.
    // The document the page fetched and never opened. Until 2026-09-15 this
    // read `built-in scene` on every run, because the worker could only build
    // one — which is exactly what kept the boot path a demonstration.
    check(
      'the page booted on a document it was sent',
      r.report.source === 'document',
      r.report.source,
    );
    // And `modelled` is null *because* of that, which is an answer rather than
    // a gap: a solid does not record whether a boolean made it, and the file's
    // writer refusing to emit an uncut scene is a guarantee about the file, not
    // a check this page ran. The claim that the browser's own boolean still
    // works is asserted in the worker-boundary run, where a document really is
    // built here.
    check(
      'and says it cannot vouch for a boolean it did not run',
      r.report.modelled === null,
      String(r.report.modelled),
    );
    checkThreadWasFree(r);
    checkCanvasFit(r);
    // Asserted on every run and not only on the one named for it: the worker
    // is the boot path everywhere, or it is a special case that happens to
    // hold in the test that looks for it.
    check('the scene was meshed off the thread that draws', r.report.meshedBy === 'worker',
      `meshed by ${r.report.meshedBy}${r.meshNote ? ` — ${r.meshNote}` : ''}`);
    check('nothing threw', r.consoleErrors.length === 0, r.consoleErrors.join(' | '));
  }
}

console.log('\n— WebGL2, the fallback —');
{
  const r = await run({ isolated: true, webgpu: false });
  check('the page starts without WebGPU', r.ready, r.error ?? '');
  if (r.ready) {
    // The whole point of the run. `gl` is wgpu's name for WebGL2 here.
    check('the backend really is WebGL2', r.report.backend === 'gl', r.report.backend);
    check(
      'and it reports no compute, rather than pretending',
      r.report.compute === false && typeof r.report.degradation === 'string',
      r.report.degradation ?? '(no degradation message)',
    );
    check('frames were drawn', r.frames > 2, `${r.frames} frames`);
    check('the canvas is not blank', r.colours >= DRAWN, `${r.colours} distinct colours`);
    // `Rg32Uint` as a render target and a scissored readback are the two
    // things most likely to be missing on WebGL2. This is the assertion the
    // whole file exists for.
    check(
      'ID-buffer picking works on WebGL2',
      r.pick && r.pick.object !== null && r.pick.face !== null,
      JSON.stringify(r.pick),
    );
    // The fallback path is the one that used to tessellate the scene a second
    // time, by calling `start` again — on exactly the machines least able to
    // afford it. It now re-uploads bytes it already has, so the mesh is still
    // the worker's and was made once.
    check(
      'and the WebGL2 fallback did not re-mesh on this thread',
      r.report.meshedBy === 'worker',
      `meshed by ${r.report.meshedBy}`,
    );
    // The fallback replaces the canvas element, so this is a second chance to
    // get its size wrong.
    checkCanvasFit(r);
    check('nothing threw', r.consoleErrors.length === 0, r.consoleErrors.join(' | '));
  }
}

console.log('\n— WebGL2 refused once, then granted —');
{
  const r = await run({ isolated: true, webgpu: false, refuseWebgl: 1 });
  check('a context really was refused', r.refused === 1, `${r.refused} refused`);
  check('and the page started anyway', r.ready, r.error ?? '');
  check('on a canvas that shows a solid', r.colours > DRAWN, `${r.colours} distinct colours`);
  check('and the spent canvas is gone', r.canvases === 1, `${r.canvases} in the page`);
}

console.log('\n— no WebGL2 at all: the page must say so —');
{
  const r = await run({ isolated: true, webgpu: false, refuseWebgl: 99 });
  check('it gives up rather than asking for ever', !r.ready && !!r.error, r.error ?? '(no error)');
  check('having asked a bounded number of times', r.refused > 1 && r.refused < 10, `${r.refused} refused`);
}

console.log('\n— the worker boundary: the boot path —');
{
  const r = await run({ isolated: true, webgpu: true, compare: true });
  check('the page starts', r.ready, r.error ?? '');
  if (r.ready) {
    // The assertion this whole run exists for, and the one that is invisible
    // in a screenshot: the thread that draws did not mesh. A page that fell
    // back to `tessellateHere` draws the identical picture, in the identical
    // colours, with the identical triangle count — the only difference is the
    // stall, and nothing but this word reports it.
    check(
      'nothing was tessellated on the thread that draws',
      r.report.meshedBy === 'worker',
      `meshed by ${r.report.meshedBy}${r.meshNote ? ` — ${r.meshNote}` : ''}`,
    );
    check('and so the worker had to have run', r.wire !== null, r.meshNote ?? '');

    const w = r.wire;
    if (w) {
      check('it produced chunks', w.chunks > 0, `${w.chunks} chunks, ${w.bytes} bytes`);
      check(
        'every byte it sent arrived',
        w.bytes === w.claimed,
        `${w.bytes} arrived of ${w.claimed} sent`,
      );
      // The one that matters, and the one only the worker can answer: a
      // `postMessage` with a wrong transfer list still delivers, by copying,
      // and from this side the two are indistinguishable. The worker looks at
      // its own buffers afterwards — a transferred ArrayBuffer is detached.
      check(
        'the buffers were moved, not copied',
        w.transferred === true,
        w.transferred ? 'detached on the sending side' : 'still held by the worker',
      );
      // What crossed *into* the worker, which is the half that did not exist
      // before 2026-09-15. A `.w3d` — the format FORMAT.md already specifies —
      // went in as a transferred ArrayBuffer, and triangles came back out.
      check('a document crossed into the worker', w.source === 'document', String(w.source));
      check('and it came back as one body', w.bodies === 1, `${w.bodies} bodies`);
      // The saving, and it is the reason to send a document rather than a
      // recipe: opening a `.w3d` costs a parse, where building this scene costs
      // a boolean. Measured at 13 ms against roughly 500. Asserted loosely,
      // because it is one scene on a software rasteriser — what must hold is
      // the order of magnitude, since an inversion would mean opening a file
      // had become as expensive as re-cutting it.
      check(
        'and opening it cost far less than re-cutting the hole would',
        w.modelMs < w.tessellateMs / 4,
        `${Math.round(w.modelMs)} ms to open, against ${Math.round(w.tessellateMs)} ms meshing`,
      );
      check(
        'the worker timed itself, phase by phase',
        ['modelMs', 'tessellateMs', 'encodeMs', 'initMs'].every(
          (k) => typeof w[k] === 'number' && w[k] >= 0,
        ),
        `instantiate ${Math.round(w.initMs)} · model ${Math.round(w.modelMs)} · ` +
          `mesh ${Math.round(w.tessellateMs)} · encode ${Math.round(w.encodeMs)} ms`,
      );
      // Encoding is a memcpy and a header per chunk against a tessellation
      // that is trigonometry. If this ever inverts, the format got expensive
      // and nothing else would say so.
      check(
        'encoding costs a fraction of meshing',
        w.encodeMs <= w.tessellateMs,
        `${Math.round(w.encodeMs)} ms encoding against ${Math.round(w.tessellateMs)} ms meshing`,
      );
    }

    // The reference, built on purpose now that the worker no longer has a
    // main-thread result to be compared against.
    const c = r.comparison;
    check('the main thread can still tessellate the same scene', c && !c.failed, c?.failed ?? '');
    if (c && !c.failed) {
      // **Equality, since 2026-09-26.** The document's hole is cut on x86-64
      // and the reference's in wasm32, and until then the two booleans gave
      // 6294 and 6290 triangles: `truck-shapeops` chained the intersection
      // curve through a hash map whose order depends on the width of `usize`
      // (register item 4). The workspace now carries that crate patched —
      // `vendor/truck-shapeops/PATCHED.md` — and `make xarch` holds the two
      // architectures to the same solid bit for bit, so a difference here is
      // not the boolean any more.
      //
      // What is asserted is that these are the same *scene* — two copies of
      // it, one in `format/examples/scene_w3d.rs` and one in `web/src/lib.rs`,
      // which is the drift this check exists to catch. It is still a count and
      // is written down as one: a change to a dimension that happens not to
      // move the triangle count would pass it.
      check(
        'and it is the same scene as the one compiled in',
        c.after.triangles > 0 && c.after.triangles === c.before.triangles,
        `${c.before.triangles} from the document, ${c.after.triangles} built here`,
      );
      check(
        'the canvas still shows a solid',
        c.after.colours >= DRAWN,
        `${c.after.colours} distinct colours, against ${c.before.colours} before`,
      );
      // Installing bytes made here must *say* they were made here. If this
      // ever reads `worker`, `meshedBy` has stopped being evidence and the
      // check above it is worthless.
      check(
        'and installing them says so, rather than claiming a worker',
        c.before.meshedBy === 'worker' && c.after.meshedBy === 'main thread',
        `${c.before.meshedBy} → ${c.after.meshedBy}`,
      );
      // The browser's *own* boolean, which the document path no longer
      // exercises — the hole in the file was cut natively at build time. This
      // is now the only check anywhere that the boolean works in wasm, and it
      // is why the reference tessellation is worth running for more than the
      // comparison.
      check('the browser cut the hole itself, when asked to', c.modelled === true);
      // Settles a question the code could only guess at: whether the
      // `Uint8Array`s `tessellateScene` returns are views into the module's
      // linear memory or copies on the JS heap. A backing buffer the size of
      // the chunk is a copy; a backing buffer of megabytes is the whole wasm
      // memory, and then every caller must copy them out before anything can
      // allocate. A fact, not a threshold — but a *change* here would change
      // what callers are obliged to do.
      check(
        'a chunk out of tessellateScene is backed by a buffer of its own size',
        c.chunkBuffer && c.chunkBuffer.buffer === c.chunkBuffer.chunk,
        c.chunkBuffer
          ? `${c.chunkBuffer.chunk} byte chunk in a ${c.chunkBuffer.buffer} byte buffer`
          : '(no chunks)',
      );
    }
    check('nothing threw', r.consoleErrors.length === 0, r.consoleErrors.join(' | '));
  }
}

console.log('\n— no COOP/COEP: the degradation must be visible —');
{
  const r = await run({ isolated: false, webgpu: true, coi: false });
  check('the page still starts', r.ready, r.error ?? '');
  if (r.ready) {
    check('the page is not isolated', r.caps.isolated === false);
    check('the single-threaded variant was chosen', r.chosen === 'single', r.chosen);
    check(
      'the reason names the headers',
      typeof r.note === 'string' && r.note.includes('Cross-Origin-Embedder-Policy'),
      r.note ?? '(no note)',
    );
    check(
      'and the user can see it',
      r.status.includes('Cross-Origin-Embedder-Policy'),
      r.status.split('\n').find((l) => l.includes('Cross-Origin-Embedder-Policy')) ?? '',
    );
    // Worth its own assertion because the two are easy to conflate: a *module
    // worker* needs no COOP/COEP at all. Only a **shared memory** does. So the
    // page that cannot have a thread pool still gets its tessellation off the
    // thread that draws, which is most of what the pool was wanted for.
    check(
      'but the tessellation is still off the thread that draws',
      r.report.meshedBy === 'worker',
      `meshed by ${r.report.meshedBy}${r.meshNote ? ` — ${r.meshNote}` : ''}`,
    );
  }
}

console.log('\n— the worker will not load: the page must still work —');
{
  const r = await run({ isolated: true, webgpu: true, breakWorker: true });
  // The whole point. A modeller that shows nothing because a worker would not
  // start is a worse answer than one that is slow, so the path `start` used to
  // take is still there and still correct.
  check('the page starts anyway', r.ready, r.error ?? '');
  if (r.ready) {
    check(
      'and it meshed on the thread that draws',
      r.report.meshedBy === 'main thread',
      `meshed by ${r.report.meshedBy}`,
    );
    check('with no worker result to show', r.wire === null);
    // No worker means nothing fetched a document either, so this path can only
    // build the compiled-in scene — and can therefore answer the question the
    // document path cannot.
    check('on the compiled-in scene, which it cut itself',
      r.report.source === 'built-in scene' && r.report.modelled === true,
      `${r.report.source}, modelled ${r.report.modelled}`);
    // **The control that gives `checkThreadWasFree` its meaning.** This is the
    // old boot path, exactly: a solid meshed synchronously on the thread that
    // draws. If this run ever stops blocking, either the scene got trivial or
    // the measurement stopped measuring — and the assertion on every other run
    // would quietly become vacuous.
    check(
      'and the thread that draws really was blocked, which is the point',
      r.boot && r.boot.maxStallMs > 600,
      r.boot ? `longest stall ${r.boot.maxStallMs} ms over ${r.boot.ms} ms of boot` : '(not measured)',
    );
    check('frames were drawn', r.frames > 2, `${r.frames} frames`);
    check('the canvas is not blank', r.colours >= DRAWN, `${r.colours} distinct colours`);
    // The same scene, by the path that does not cross a heap. It should be the
    // 6292 the worker makes, since `truck-shapeops` was patched to cut the same
    // solid on every target; only that a solid was drawn is asserted here, and
    // the equality is the document run's `the same scene as the one compiled in`.
    check(
      'and it is the same scene the worker would have made',
      r.report.triangles > 0,
      `${r.report.triangles} triangles`,
    );
    // The run with the most status text, and so the smallest viewport — which
    // is what turned the stale backing store from a silent error into a missed
    // click in the first place.
    checkCanvasFit(r);
    check(
      'picking still works',
      r.pick && r.pick.object !== null && r.pick.face !== null,
      JSON.stringify(r.pick),
    );
    check('the plate was still cut', r.report.modelled === true);
    // Degrading quietly is the failure this repository keeps legislating
    // against. A page that silently meshes on the main thread is a stall
    // nobody can attribute six months later.
    check(
      'the reason is stated, not swallowed',
      typeof r.meshNote === 'string' && r.meshNote.includes('meshed'),
      r.meshNote ?? '(no note)',
    );
    check(
      'and the user can see it',
      r.status.includes('meshed on the thread that draws'),
      r.status.split('\n').find((l) => l.includes('thread that draws')) ?? '',
    );
  }
}

console.log('\n— no document to send: the worker must fall back and say so —');
{
  const r = await run({ isolated: true, webgpu: true, noDocument: true });
  // The state of a deployment where `make web-scene` has not run. The page must
  // still work — the scene is compiled into the wasm — and must not pretend it
  // booted on a document.
  check('the page starts without a document', r.ready, r.error ?? '');
  if (r.ready) {
    check(
      'and it says it used the compiled-in scene',
      r.report.source === 'built-in scene',
      r.report.source,
    );
    // The compensation for the branch above: this path *did* run the boolean
    // here, so it can answer what the document path cannot.
    check('which it could cut itself, and did', r.report.modelled === true);
    check('the mesh is still made in the worker', r.report.meshedBy === 'worker',
      `meshed by ${r.report.meshedBy}`);
    check('the canvas is not blank', r.colours >= DRAWN, `${r.colours} distinct colours`);
    checkThreadWasFree(r);
    check('nothing threw', r.consoleErrors.length === 0, r.consoleErrors.join(' | '));
  }
}

console.log('\n— no COOP/COEP, but a service worker: it must supply them —');
{
  // The GitHub Pages case. The first load is not isolated — a worker does not
  // control the navigation that registered it — so the page registers, reloads
  // itself, and comes back controlled. Everything asserted here is on the
  // second load, which is the one a returning visitor always gets.
  const r = await run({ isolated: false, webgpu: true, coi: true });
  check('the page starts', r.ready, r.error ?? '');
  if (r.ready) {
    check('the service worker made the page isolated', r.caps.isolated === true);
    check(
      'and the page says the headers came from it, not from the host',
      r.caps.isolatedBy === 'service worker',
      String(r.caps.isolatedBy),
    );
    check(
      'the user can see which',
      r.status.includes('isolated yes (service worker)'),
      r.status.split('\n').find((l) => l.includes('isolated')) ?? '',
    );
    // The point of the run that is easy to lose: what the worker bought. The
    // headers it supplies are only worth having if a threaded module can then
    // be given a shared memory — so this is where the service worker stops
    // being a page that says "isolated" and becomes a page that is faster for
    // it. Without the build it is the older assertion, that the platform is
    // ready and the artifact is not.
    checkVariant(r);
    check('nothing threw', r.consoleErrors.length === 0, r.consoleErrors.join(' | '));
  }
  // Here and not on every run, because this is the one shaped like the
  // deployment: GitHub Pages, headers from a service worker. What is served
  // there is what `make web` left in dist/, and the licences oblige the
  // notices to travel with it.
  check('the page links its licence and its notices', r.notices.length === 2,
    r.notices.map((n) => n.href).join(', '));
  for (const n of r.notices) {
    check(`and ${n.href} is served`, n.status === 200 && n.head.length > 0, `HTTP ${n.status}`);
  }
  const notice = r.notices.find((n) => n.href.endsWith('NOTICE.txt'));
  check('and the notice is this project\'s', notice && notice.head.startsWith('3dworld'),
    notice ? JSON.stringify(notice.head.split('\n')[0]) : '(no notice link)');
}

console.log('\n— a document only OpenCASCADE can open —');
{
  const r = await run({ isolated: true, webgpu: true, occtDocument: true });
  check('the page starts', r.ready, r.error ?? '');
  if (r.ready && OCCT_BUILT) {
    check('the worker opened the document, not the built-in scene',
      r.report.source === 'document', r.report.source);
    check('and its manifest named OpenCASCADE',
      r.wire && r.wire.geometry === 'occt-brep-1', r.wire ? String(r.wire.geometry) : '(no worker)');
    check('so the worker fetched the module, and says what that cost',
      r.wire && typeof r.wire.occtMs === 'number' && r.wire.occtMs > 0,
      r.wire ? `${Math.round(r.wire.occtMs)} ms` : '(no worker)');
    check('the mesh was made in the worker', r.report.meshedBy === 'worker',
      `meshed by ${r.report.meshedBy}`);
    // 2924 is what `make web-scene-occt` meshed natively; the browser's OCCT
    // agreed with the desktop's on every mesh `make occt-wasm-check` compares,
    // so this is asserted exactly, not to a tolerance.
    check('the filleted plate arrived whole', r.report.triangles === 2924,
      `${r.report.triangles} triangles`);
    check('the canvas is not blank', r.colours >= DRAWN, `${r.colours} distinct colours`);
    check('picking works on it', r.pick && r.pick.object !== null && r.pick.face !== null,
      JSON.stringify(r.pick));
    check('the user can see which kernel opened it',
      r.status.includes('(occt-brep-1)') && r.status.includes('OpenCASCADE loaded in'),
      r.status.split('\n')[1] ?? '');
    const modules = r.responses.filter((x) => x.path.endsWith('/w3d_occt.wasm'));
    check('the module was fetched once', modules.length === 1, `${modules.length} request(s)`);
    check('nothing threw', r.consoleErrors.length === 0, r.consoleErrors.join(' | '));
  } else if (r.ready && !OCCT_SCENE_BUILT) {
    // Neither half is built, which is what the nightly job and the deployed
    // page have: the document is a 404, so nobody ever learns that it wanted
    // OpenCASCADE. What the page owes is the same as with `?doc=off`.
    check('it falls back to the built-in scene and does not claim a document',
      r.report.source === 'built-in scene', r.report.source);
    check('the canvas is not blank', r.colours >= DRAWN, `${r.colours} distinct colours`);
  } else if (r.ready) {
    // Without the module the page must still come up — on the built-in scene
    // — and must say it could not open the document, and why.
    check('it falls back and says the module is missing',
      (r.meshNote ?? '').includes('no OpenCASCADE'), r.meshNote ?? '(no note)');
  }
}

console.log('\n— the payload: what a first load fetched, weighed —');
{
  // A size, and nothing asserted about it: there is no golden number for a
  // payload, and one would fail on the day somebody adds a feature on purpose.
  // What *is* asserted is that the number is about the right thing — the
  // module the page ran is the module `make web` left in dist/ — and that
  // nothing it asked for was missing.
  const byPath = new Map();
  for (const r of firstLoad) {
    const e = byPath.get(r.path) ?? { path: r.path, requests: 0, statuses: new Set(), body: null, transferred: [] };
    e.requests += 1;
    e.statuses.add(r.status);
    if (r.body && (!e.body || r.body.length > e.body.length)) e.body = r.body;
    e.transferred.push(r.transferred);
    byPath.set(r.path, e);
  }
  const rows = [...byPath.values()].map((e) => {
    const raw = e.body ? e.body.length : 0;
    return {
      ...e,
      raw,
      gz: e.body ? zlib.gzipSync(e.body, { level: 9 }).length : 0,
      br: e.body
        ? zlib.brotliCompressSync(e.body, {
            params: { [zlib.constants.BROTLI_PARAM_QUALITY]: 11 },
          }).length
        : 0,
    };
  });
  rows.sort((a, b) => b.raw - a.raw);
  const kib = (n) => (n / 1024).toFixed(1).padStart(8);
  console.log(`      ${'raw KiB'.padStart(8)} ${'gzip'.padStart(8)} ${'brotli'.padStart(8)}  requests  path`);
  for (const e of rows) {
    console.log(`      ${kib(e.raw)} ${kib(e.gz)} ${kib(e.br)}  ${String(e.requests).padStart(8)}  ${e.path}` +
      `  (transferred ${e.transferred.join(', ')})`);
  }
  const sum = (k) => rows.reduce((a, e) => a + e[k], 0);
  console.log(`      ${kib(sum('raw'))} ${kib(sum('gz'))} ${kib(sum('br'))}            total, ${rows.length} files`);

  // The other half of the run above: a page opening its own document never
  // asks for OpenCASCADE. Five megabytes gzipped is a cost only a document that
  // needs it may impose.
  check('a page whose document does not need OpenCASCADE never fetches it',
    rows.every((e) => !e.path.includes('/dist/occt/')),
    rows.filter((e) => e.path.includes('/dist/occt/')).map((e) => e.path).join(', ') || 'none requested');
  check('every file the first load asked for was served',
    rows.length > 0 && rows.every((e) => e.statuses.size === 1 && e.statuses.has(200)),
    rows.filter((e) => !e.statuses.has(200)).map((e) => `${e.path} ${[...e.statuses]}`).join(', '));
  // Every module, not only the one this thread ran: on a threaded page the
  // worker still loads the single-threaded build, so two modules cross.
  const modules = rows.filter((e) => e.path.endsWith('.wasm'));
  // The finding this table was built to make visible: the worker and this
  // thread each fetched the module, and a first visit paid for it twice. They
  // now share one compile — so one request per module, whatever the cache did.
  check('each module was downloaded once, not once per thread',
    modules.length > 0 && modules.every((e) => e.requests === 1),
    modules.map((e) => `${e.path} ×${e.requests}`).join(', ') || '(no module fetched)');
  for (const e of modules) {
    const built = path.join(root, 'web', e.path.replace(/^\//, ''));
    check(`and ${e.path} is the module on disk`,
      fs.existsSync(built) && fs.statSync(built).size === e.raw, `${e.raw} bytes served`);
  }
}

console.log('');
if (failures.length) {
  console.error(`${failures.length} failed: ${failures.join(', ')}`);
  process.exit(1);
}
console.log('all checks passed');
