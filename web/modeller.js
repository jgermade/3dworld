// The modeller's page: what happens in the browser goes to the module, and what
// the module needs of the browser is done.
//
// Everything a click or a key *means* is in Rust and is the desktop's; see
// `web/src/modeller.rs`. What is here is what only a browser has: pointer events,
// a keyboard that has to be asked for, the clipboard, files that are chosen and
// downloads.

/** How often a WebGL2 context is asked for before the refusal is believed; one
 *  that is refused may be granted to the next canvas. See `loader.js`. */
const ATTEMPTS = 3;

/** Shortcuts that the browser has too, and that are the modeller's here. The
 *  others with Ctrl stay the browser's: closing a tab, reloading, looking closer. */
const OURS = new Set(['z', 'y', 'o', 's', 'i', 'e', 'd', 'g', 'a']);

export async function open(stage, { webgpu = false, broke = () => {} } = {}) {
  const wasm = await import('./dist/modeller/w3d_modeller.js');
  await wasm.default();
  const [canvas, modeller] = await start(stage, wasm, webgpu);
  canvas.tabIndex = 0;

  let stopped = false;
  /** A call into the module. It stops all of them once one has panicked. */
  const tell = (work) => {
    if (stopped) return undefined;
    try {
      return work();
    } catch (e) {
      stopped = true;
      broke(e);
      return undefined;
    }
  };

  const fit = () => {
    const scale = globalThis.devicePixelRatio || 1;
    const { clientWidth: w, clientHeight: h } = stage;
    if (!w || !h) return;
    canvas.width = Math.round(w * scale);
    canvas.height = Math.round(h * scale);
    tell(() => modeller.resize(w, h, scale));
    // At once, because a canvas that is given a size is emptied.
    draw();
  };

  // ---- Keys -------------------------------------------------------------

  let held = '';
  const hold = (e) => {
    const now = `${e.shiftKey}${e.ctrlKey}${e.metaKey}${e.altKey}`;
    if (now === held) return;
    held = now;
    tell(() => modeller.hold(e.shiftKey, e.ctrlKey, e.metaKey, e.altKey));
  };

  // What a keyboard on a screen writes into. A real one is listened to directly.
  const writing = document.createElement('input');
  writing.id = 'writing';
  writing.autocomplete = 'off';
  writing.autocapitalize = 'off';
  writing.spellcheck = false;
  writing.tabIndex = -1;
  writing.setAttribute('aria-hidden', 'true');
  stage.appendChild(writing);
  // It is never empty, or there would be nothing for its keyboard to delete.
  const refill = () => {
    writing.value = '  ';
    writing.setSelectionRange(2, 2);
  };
  refill();
  let composed = false;
  writing.addEventListener('compositionstart', () => { composed = true; });
  writing.addEventListener('compositionend', (e) => {
    composed = false;
    if (e.data) tell(() => modeller.typed(e.data));
    refill();
  });
  writing.addEventListener('input', (e) => {
    if (composed || e.isComposing) return;
    if (e.inputType.startsWith('delete')) {
      tell(() => {
        modeller.key('Backspace', true, false);
        modeller.key('Backspace', false, false);
      });
    } else if (e.data) {
      tell(() => modeller.typed(e.data));
    }
    refill();
  });

  const mine = (e) => e.target === canvas || e.target === writing || e.target === document.body;
  addEventListener('keydown', (e) => {
    hold(e);
    // `Unidentified` and `Process` are a key that says nothing, and what it wrote
    // arrives as `input`.
    if (!mine(e) || e.isComposing || e.key === 'Unidentified' || e.key === 'Process') return;
    const command = e.ctrlKey || e.metaKey;
    const single = [...e.key].length === 1;
    if (command ? OURS.has(e.key.toLowerCase()) : !/^F\d+$/.test(e.key)) e.preventDefault();
    if (command && single && !OURS.has(e.key.toLowerCase()) && !/^[cx]$/i.test(e.key)) return;
    tell(() => modeller.key(e.key, true, e.repeat));
  });
  addEventListener('keyup', (e) => {
    hold(e);
    if (mine(e)) tell(() => modeller.key(e.key, false, false));
  });
  addEventListener('paste', (e) => {
    const text = e.clipboardData?.getData('text');
    if (text) tell(() => modeller.pasted(text));
  });
  addEventListener('blur', () => {
    held = '';
    tell(() => modeller.focused(false));
  });
  addEventListener('focus', () => tell(() => modeller.focused(true)));

  // ---- Pointers ---------------------------------------------------------

  const at = (e) => {
    const r = canvas.getBoundingClientRect();
    return [e.clientX - r.left, e.clientY - r.top];
  };
  const touch = (phase) => (e) => {
    tell(() => modeller.touched(phase, e.pointerId, ...at(e)));
  };
  const on = (name, work) => canvas.addEventListener(name, (e) => {
    hold(e);
    work(e);
  });
  on('pointerdown', (e) => {
    e.preventDefault();
    if (document.activeElement !== writing) canvas.focus({ preventScroll: true });
    canvas.setPointerCapture(e.pointerId);
    if (e.pointerType === 'touch') return touch(0)(e);
    return tell(() => {
      modeller.pointerMoved(...at(e));
      modeller.pointerButton(e.button, true);
    });
  });
  on('pointermove', (e) => {
    if (e.pointerType === 'touch') return touch(1)(e);
    return tell(() => modeller.pointerMoved(...at(e)));
  });
  on('pointerup', (e) => {
    if (e.pointerType === 'touch') {
      touch(2)(e);
      // Drawn now and not in the next frame: a phone shows its keyboard only to a
      // field that gets the focus while the finger is being dealt with. Twice,
      // because a field that is pressed in one is being written in in the next.
      draw();
      draw();
      write(true);
      return;
    }
    tell(() => {
      modeller.pointerMoved(...at(e));
      modeller.pointerButton(e.button, false);
    });
  });
  on('pointercancel', (e) => {
    if (e.pointerType === 'touch') touch(3)(e);
    else tell(() => modeller.pointerButton(e.button < 0 ? 0 : e.button, false));
  });
  on('pointerleave', (e) => {
    if (e.pointerType !== 'touch') tell(() => modeller.pointerLeft());
  });
  canvas.addEventListener('contextmenu', (e) => e.preventDefault());
  canvas.addEventListener('wheel', (e) => {
    e.preventDefault();
    // Pages turn a pinch on a trackpad into a wheel with Ctrl, in steps that are
    // much smaller, and Shift turns the wheel sideways.
    const pinch = e.ctrlKey && !held.startsWith('truetrue') && !held.startsWith('falsetrue');
    const per = [pinch ? 10 : 100, 3, 1][e.deltaMode] ?? 100;
    const down = e.deltaY || (e.shiftKey ? e.deltaX : 0);
    tell(() => modeller.scrolled(e.shiftKey ? 0 : -e.deltaX / per, -down / per));
  }, { passive: false });

  /** Shows the screen's keyboard while there is something to write in, and puts it
   *  away. `finger` is whether one was just lifted. */
  const write = (finger) => {
    const where = tell(() => modeller.writing());
    if (!where) {
      if (document.activeElement === writing) canvas.focus({ preventScroll: true });
      return;
    }
    const [x, y, w, h] = where;
    Object.assign(writing.style, {
      left: `${x}px`, top: `${y}px`, width: `${w}px`, height: `${h}px`,
    });
    if (finger) writing.focus({ preventScroll: true });
  };

  // ---- Files ------------------------------------------------------------

  const chosen = async (what, file) => {
    const bytes = new Uint8Array(await file.arrayBuffer());
    tell(() => modeller.opened(what, file.name, bytes));
  };
  const grant = (wish) => {
    if (wish.open) {
      const input = document.createElement('input');
      input.type = 'file';
      input.accept = wish.endings;
      input.addEventListener('change', () => {
        if (input.files[0]) chosen(wish.open, input.files[0]);
      });
      input.click();
    } else if (wish.name) {
      const name = prompt('Save as', wish.name);
      if (name) tell(() => modeller.named(name));
    } else if (wish.save) {
      const a = document.createElement('a');
      a.href = URL.createObjectURL(new Blob([wish.bytes], { type: 'application/octet-stream' }));
      a.download = wish.save;
      a.click();
      setTimeout(() => URL.revokeObjectURL(a.href), 60_000);
    }
  };
  addEventListener('dragover', (e) => e.preventDefault());
  addEventListener('drop', (e) => {
    e.preventDefault();
    const file = e.dataTransfer?.files[0];
    if (!file) return;
    const what = /\.3mf$/i.test(file.name) ? '3mf'
      : /\.ste?p$/i.test(file.name) ? 'step' : 'document';
    chosen(what, file);
  });
  addEventListener('beforeunload', (e) => {
    if (tell(() => modeller.unsaved())) e.preventDefault();
  });

  // ---- Frames -----------------------------------------------------------

  function draw() {
    if (!tell(() => modeller.frame(performance.now() / 1000))) return;
    canvas.style.cursor = tell(() => modeller.cursor()) ?? '';
    write(false);
    const text = tell(() => modeller.copied());
    if (text) navigator.clipboard?.writeText(text).catch(() => {});
    for (const wish of tell(() => modeller.wishes()) ?? []) grant(wish);
  }
  const loop = () => {
    draw();
    if (!stopped) requestAnimationFrame(loop);
  };
  new ResizeObserver(fit).observe(stage);
  fit();
  requestAnimationFrame(loop);
  return modeller;
}

async function start(stage, wasm, webgpu) {
  for (let attempt = 1; ; attempt += 1) {
    const canvas = document.createElement('canvas');
    canvas.width = stage.clientWidth || 960;
    canvas.height = stage.clientHeight || 600;
    canvas.setAttribute('aria-label', 'The modeller');
    stage.prepend(canvas);
    try {
      return [canvas, await wasm.startModeller(canvas, webgpu)];
    } catch (e) {
      canvas.remove();
      if (attempt >= ATTEMPTS) throw e;
      await new Promise((resolve) => setTimeout(resolve, 50));
    }
  }
}
