# Conventions

## Architecture

Check [STACK.md](STACK.md).

## The record

Work is recorded in [`RECORD/`](./RECORD/), one file per **body of work** — not one per session.
A file is opened when a piece of work starts, named `YYYY-MM-DD_HHhMM.<kebab-case-summary>.md` for
the moment it was opened, and written in English. Several sessions may extend one file; one session
may open more than one.

Two rules, and they pull in different directions on purpose:

- **No prior approval is needed.** Work proceeds — nothing waits on a plan being signed off.
- **But it must end up written down.** A record file is not a changelog of commits; it is the
  account of what was decided, what was learned, and what is *not* true yet — the parts a commit
  message cannot hold:

| Section | What it is for |
| --- | --- |
| `Where this repo actually was` | The state before, so a later reader can tell what changed from what was already broken. |
| `Walkthrough · as built` | What landed, not what was planned. |
| `Bugs found by building, not by reading` | Defects the *process* surfaced, with their cause. These are the ones that get re-introduced otherwise. |
| `Verified, and not` | Two explicit lists. The second matters more: name the caveat and the risk taken. |
| `Loose ends, deliberately left` | What was not done, and what it would cost. |
| `Next` | What remains. Without it a record file is a diary; with it, the folder is a plan. |

A geometry kernel makes one section carry more than its share. **`Verified, and not` is where a
numerical claim goes to be qualified**: "the boolean is correct" is not a finding; "the boolean is
correct on the twelve fixtures in `tests/fixtures/bool/`, all of them non-degenerate, and untested
against coincident faces" is. Robustness bugs in this domain are found years later by a user, not
minutes later by CI, and the only defence is that nobody was ever told the case was covered.

### Closing a file

Append a final `## Walkthrough · as completed` — what landed across the whole body of work, not a
summary of what was planned — and rename the file from `.md` to `.completed.md`. The folder then
answers at a glance the two questions that matter: `*.md` is open, `*.completed.md` is finished and
why. Nothing is deleted, and nothing moves out of the folder.

A file closes when nothing is pending *in it*, which is not the same as everything being done: its
own work has landed and whatever it left owed has moved into the live register, which the
walkthrough must name. Work being abandoned rather than finished is said so out loud — an abandoned
item closed quietly is indistinguishable from a forgotten one.

### The plan is the last register, not the last `Next`

A `Next` block records what was pending *when that session ended*, and a file with four of them is
a plan a reader has to reconstruct. When they accumulate, close them with a single
`## The pending register` naming which registers and `Next` blocks it supersedes, and gather into
it what they never held — the work owed in `Loose ends, deliberately left` and in the second half
of `Verified, and not`.

**There is exactly one live register at any time**, in the open file — `*.md`, of which there
should normally be one. When a new file takes it over, the old file says so and points at the new
one; everything above stays standing, because the order in which things became pending is part of
the record. **The register may also be a file of its own**, and once a body of work is finished
that is the tidier place for it: the closed file stops carrying a plan that has outgrown it, and
the next session opens against a document that is nothing but what is left.
[`2026-08-25_21h59.what-is-not-built-yet.md`](./RECORD/2026-08-25_21h59.what-is-not-built-yet.md)
is that file today; it has no `Walkthrough · as built` and will never grow one — work that acts on
it opens its own file and says which items it took.

**It is also the one file that is maintained rather than appended.** A record is where the wrong
turns are most of the value, so it is only ever added to; a register is a *plan*, and a plan that
only grows stops being one. Items leave it as they are done, and a `## Taken` table says which file
took each so the reasoning stays one link away.

### Always append, never rewrite

Everything except the register. Extensions are `## Extension · <date> · <summary>`, corrections
`### Correction · …`. When a decision supersedes an earlier one, say so out loud in the new text
and leave the old text standing — a record file edited to look right is worth nothing. The wasm64
reversal in the 2026-08-25 file is the worked example: the first claim, that 64-bit memory "is not
viable yet", was wrong on the facts and right on the conclusion, and both halves of that are worth
more than the tidy version.

**This covers what looks like housekeeping.** A closed file is right about its own moment, so a
path, a name or a count inside one is never hand-corrected to match the present. Tidying is how a
record stops being one; if the drift matters, it earns a `### Correction · …` that leaves the
original standing.

This rule governs `RECORD/` only. Documents that describe how things *are* — this file,
`README.md`, `STACK.md` — are kept correct by editing them.

## What this repository is

A B-rep modeller in the mould of Plasticity: NURBS surfaces and exact solids, driven for direct
modelling rather than parametric history, running in the browser on WebAssembly and on the desktop
from the same core.

What exists is the top half. The rest is the decided shape, and code that lands either matches it
or amends this file in the same commit.

```
kernel/        w3d-kernel       the seam: the trait, the value types, the       ✅ built
                                conformance suite every backend must pass
kernel-fake/   w3d-kernel-fake  a backend that satisfies the contract without   ✅ built
                                doing geometry
core/          w3d-core         document · history/undo · selection ·           ✅ built
                                tessellation cache — generic over the kernel
format/        w3d-format       the .w3d file: a zip, a manifest, and one       ✅ built
                                geometry blob per body — see FORMAT.md
kernel-occt/   w3d-kernel-occt  the OpenCASCADE backend: a C ABI, and the       ✅ native
                                Rust side of it                                 ⬜ wasm
wire/          w3d-wire         what crosses a worker boundary: the packed     ✅ built
                                vertex, and the message a tessellation          ✅ in a worker
                                becomes — see WIRE.md                           ✅ on the boot path
render/        w3d-render       wgpu: capability detection, mesh upload,        ✅ built
                                camera, and ID-buffer picking                   ✅ WebGL2
                                                                                ⬜ WebGPU
web/           w3d-web          the modeller on a canvas (`index.html`), and    ✅ built
                                the viewer with its loader: probe, dispatch,
                                COOP/COEP (`viewer.html`)                       ✅ threaded
app/           w3d-app          the modeller: editor, scene and cards in one    ✅ desktop
                                pass (`stage`), under a winit shell or a page   ✅ web
kernel-truck/  w3d-kernel-truck pure Rust, and what the browser models on:      ✅ native
                                exact surfaces, and a boolean that is narrow    ✅ wasm
                                rather than absent — it declines what it        ◐ boolean
                                cannot do, and no longer answers wrongly
xarch/         w3d-xarch        one measurement, built twice: x86-64 and        ✅ built
                                wasm32 must cut the same solid, bit for bit —
                                `make xarch`
vendor/                         patched copies of crates.io dependencies,       —
                                each with a PATCHED.md; not workspace members
kernel-native/                  a kernel of our own                             ⬜
```

Crates are prefixed `w3d-` because `3dworld` is not a valid Rust identifier and the name is not
settled anyway. Directory names are the ones above; do not rename either half unilaterally.

The seam is `kernel::GeometryKernel`. It is not a convenience trait: it is what lets the whole of
`core/`, `render/` and `app/` be written, reviewed and tested before the kernel decision is final,
and what makes that decision reversible afterwards. **When the modeller needs a new geometric
capability, it is declared there first**, then implemented behind whichever backend, then used.

## Rules that are not style

- **Nothing below `GeometryKernel` leaks above it.** No `TopoDS_Shape`, no OCCT handle, no
  `Standard_Real` in `core/`. The moment a caller pattern-matches on a backend type, the seam has
  stopped being a seam and the kernel decision has stopped being reversible. Every escape is a
  method on the trait or it does not happen.
- **A control that offers an operation asks whether the build has it.** `GeometryKernel::supports`
  takes a `Capability`, the conformance suite holds every backend to its answers in both
  directions, and a button, menu item or handle that a backend cannot serve is disabled with
  `Capability::absence` as its reason — not offered and then apologised to. Two things this is
  *not*. It is not a substitute for handling the refusal: a capability is a property of the build,
  answerable with no arguments, so `true` never promises the next call succeeds and the status bar
  still reports what a solid was refused for. And it is not a place to name an operation loosely —
  a capability is named for **the case that is actually declined**, so a backend that sweeps
  straight but not bent gives `BentSweep`, and a control doing the part that works stays enabled.
  Greying out a control that works is the same failure as offering one that does not, arriving by
  way of the fix.

- **Arenas and `u32` indices, never pointers, for anything crossing a thread or a heap.** Not a
  preference: heavy work runs in workers with *their own* linear memory (see STACK.md), so a
  pointer is meaningless one line later and an index is valid in any heap. It also halves the size
  of every B-rep node against 64-bit pointers, and is what undo and serialisation want anyway.
- **Arena slots are never reused.** Undo restores a node into the slot it came from, so a free list
  lets a later insert take a slot an undo still needs, and the undo then silently does nothing.
  This was written, shipped and reverted within one session; the cost is that an arena grows with
  the nodes a session ever created. Do not reintroduce a free list to reclaim it — compaction with
  history cleared is the honest fix, and it is not written.
- **Bodies are immutable; every operation returns a new one.** Undo is then keeping the old handle
  rather than inverting an operation, which is the only undo a B-rep kernel can implement
  honestly — nothing can invert a boolean. `conformance` enforces it, because a backend that
  consumes its operands makes history impossible and would be found out much later otherwise.
- **A tolerance is an argument, never a constant.** Every predicate that compares takes its
  tolerance from the document, and no file outside `kernel/` invents an epsilon. Scattered
  hard-coded epsilons are the standard way a CAD kernel becomes unfixable.
- **Relaxed SIMD is forbidden in kernel predicates.** It is welcome in tessellation, transforms and
  anything feeding the GPU. In an orientation test or an intersection it is poison: results are
  *permitted* to differ between machines, so one document would produce different topology on
  different hardware and the regression fixtures would stop meaning anything. The rule is
  per-crate, not per-call — `kernel/` is built without it.
- **A tessellation may be parallel; its output may not depend on that.** `face_of_triangle` is
  face identity — what a selection and a per-face fillet are stored against — so faces are meshed
  in whatever order the threads manage and merged in the order they were *sorted*, never the order
  they finished. The same argument as relaxed SIMD below, one level up: a result a machine is
  allowed to disagree about is not a result. `w3d-kernel-truck`'s `parallel` feature is held to it
  by a fingerprint pinned as a literal and asserted under both settings, which is the only way one
  test can hold two builds to the same bytes.
- **What crosses a worker boundary is bytes, and the crate that describes them
  links no GPU.** A worker tessellates and packs; it has no device and no
  business carrying a graphics backend to pack with, which is why `w3d-wire`
  holds the packed vertex and `w3d-render` depends on *it* rather than the other
  way round. The layout is one fact declared once: `VERTEX_SIZE` is `w3d-wire`'s
  and the vertex buffer layout is written against it. See
  [WIRE.md](WIRE.md) — and note what it is not: a message format inside one run
  of one program, free to change whenever both ends are rebuilt together, which
  `.w3d` is not.
- **The kernel does not move to the GPU.** WGSL has no `f64` and no exact predicates. Booleans,
  intersections and anything whose correctness is numerical stay on the CPU, permanently, and no
  benchmark is an argument against this.
- **wasm32 only.** wasm64 costs between 10% and over 100% on bounds checks, is Tier 3 in Rust, and
  buys an address space this architecture does not need. Revisit only when *both* the hardware
  bounds-check support lands and a real document is measured against the 4 GB ceiling — and record
  the measurement, not the intuition.
- **`unsafe` lives in exactly one crate, and that crate is the FFI boundary.** The workspace
  *forbids* it, and `forbid` cannot be relaxed by an `#[allow]` in a file — so `w3d-kernel-occt`
  opts out of the shared lint in its own `Cargo.toml`, a visible act in a reviewed file rather than
  an attribute buried in a module. A second crate wanting `unsafe` is a design conversation. It has
  not happened: `w3d-xarch` needed to export three functions to a wasm host, which is what
  `#[unsafe(no_mangle)]` is for, and took `wasm-bindgen`'s macro instead — the same route
  `w3d-web` already takes under the same `forbid`. No JS glue is generated and
  `wasm-bindgen-cli` is not needed, because the exports take and return numbers; the cost is
  that a host finds them by prefix, since the macro appends a hash to a name until that CLI
  strips one.
- **The C ABI header is the specification, not a convenience.** Every symbol
  `kernel-occt/native/w3d_occt.h` declares is one an Emscripten build must keep alive through
  `EMSCRIPTEN_KEEPALIVE`: an entry point for each trait method that crosses, plus the context and
  the buffer frees that C requires and Rust does not. Declare there first, then implement in C++,
  then use from Rust — and never widen it to "expose a bit more of OCCT".
- **A capability probe cannot certify a driver.** What the machine can do is read from the adapter,
  never inferred from `cfg!` — but that is the first of three ways this goes wrong, and the other
  two cost more. A backend that is not compiled in cannot be reported at all: wgpu's `gles` feature
  is the *native* GL backend and does nothing on wasm32, so asking for it instead of `webgl`
  compiles, type-checks and ships with no fallback — which is why `make wasm` greps the tree for
  `glow`. And a driver can answer every question correctly and still draw nothing: headless
  Chromium reports WebGPU, hands back an adapter with compute shaders and a gigabyte of buffer, and
  rasterises a black canvas with no error anywhere. **The last word therefore belongs to whoever
  can look at the result** — `web/`'s loader renders a frame, counts the colours on the canvas, and
  falls back to WebGL2 from evidence rather than from a feature flag. A degradation nobody can name
  is a bug report about performance six months later.
- **Dependencies are declared per target, `default-features = false`, backend list spelled out.**
  The enabled backend list *is* the platform decision in STACK.md, and a default-features build
  hides it in a lockfile. The licence rule below is not the only reason to read a feature table.

## Testing

`make test` is the whole of it, and it is three different kinds of check.

| Command | What it proves |
| --- | --- |
| `make check` | Every crate compiles, tests and all. |
| `make clippy` | `-D warnings`, no allow-list. A lint that has to be silenced gets an argument in a record file. |
| `make licences` | Every crate on **both** targets is compatible with GPL-3.0-or-later, against the allowlist in `tools/licences.py`; an unlisted licence fails the build. It runs its own negative controls first, because a checker that cannot fail is a checker that says yes. |
| `cargo test --workspace` | Document, history, selection and the arena's identity rules — against `w3d-kernel-fake`, with no OCCT, no browser and no `.wasm` anywhere. |
| `w3d_kernel::conformance` | One suite in two halves, against *every* backend, `FakeKernel` included. The **contract** half — handles, bounds, well-formed meshes, promised errors, and the rule that a face id names one *connected* region of the surface — is run against all of them. The **geometry** half — the volume a mesh encloses, and what a boolean does to it — is run only where `does_geometry()` says the backend does any, because a bounding box satisfies every bounds assertion a boolean can be held to and one backend passed this suite for nine days doing exactly that. A backend may *decline* an operation and still conform; it may not answer wrongly, and three box fixtures are mandatory so that declining everything cannot pass. `kernel-fake`'s negative control holds the fake to the half it is excused from and requires it to fail. The geometry half both **weighs** a result and **compares its boundary**: a golden census sums each face into the plane it lies in — never per face, because whether a kernel splits a coplanar region into one face or two is its own business and both are correct — and asserts the area there, its centre of area, and the total area lying in no named plane. The centroid is the half a volume cannot reach: a hole drilled in the wrong place weighs exactly what a hole in the right place weighs. The census carries its own negative controls, run against a mesh built by hand with no kernel in it, one of which moves a hole and must be caught with every area unchanged. Since 2026-09-18 it also **probes every `Capability`** and requires the backend's answer and its behaviour to agree in both directions: a `true` that answers `Unsupported` is a lie, and so is a `false` the operation then performs — without the second half a backend passes by denying everything. Only `Unsupported` counts as the contradiction, because a probe that comes back `Degenerate` or `Failed` was *attempted*, which is what `true` claimed. `kernel-fake` carries the negative control, a backend with exactly one answer inverted, and requires the capability check to be the **only** failure. |
| `w3d_format` round-trip | A saved document keeps its nodes, names, visibility, tolerance, quality, shared bodies, **its assembly tree, the identity of every node in it and the unit it is in** — and refuses a file written by another kernel, both directions. Since version 2 the refusals are most of the file: a parent that is not earlier in the list, an identity that is not unique or not there, a counter behind an identity in the file, a unit nobody knows. Each is asserted to fail *as itself*, against a fixture asserted to load unaltered, because a negative control that fails for the wrong reason is the way this suite would rot. A **version-1** file — written out by hand, since the writer that produced it no longer exists — must still open, flat and unitless, and two saves of one document must be the same bytes. The container is asserted to be a zip a standard tool can open. |
| `make wasm` | The default members build for `wasm32-unknown-unknown`, **and the WebGL2 backend is really in the tree** — the second half because asking wgpu for `gles` instead of `webgl` compiles cleanly and ships no fallback at all. |
| `make test-occt` | The conformance suite against **real geometry**, the document driven by OpenCASCADE, real geometry through the real viewport with a click that names a face, and STEP: bytes asserted to be a part-21 file *by inspection*, read back by a kernel that never saw the geometry. It also runs clippy over this crate, which `make clippy` cannot reach — being outside `default-members` is what keeps `make test` free of setup, and it is also what kept the FFI crate unlinted until somebody looked. Outside `make test` because it needs OCCT installed. |
| `python3 tools/ui_figure.py robot BINARY OUT` | An articulated figure built and posed by pressing the modeller's own controls, with a pointer and a keyboard on a virtual display. Needs a binary built with `--features occt`, Xvfb, openbox, xdotool and ImageMagick. A control that is covered, dead or missing stops it, and `where-it-stopped.png` shows where. `mannequin` is the other one, and `head` is a head pulled out of a ball with the brush. It ends with what `tools/ui_hand.py` estimates the same presses would ask of a person |
| `python3 tools/ui_body.py BINARY OUT` | A whole jointed body shaped with the brush, hollow armour over a frame, ball joints and hinged elbows and knees, lines cut into it, hands put together by their snap points, and a pose, without typing a measure. It looks at the window and drags an outline to where a drawing says. Needs what the row above needs |
| `tools/ui_articulated_hand.py` | The same for a hand as large as a real one: 15 pieces, nine hinges, five folding balls, and a sign and a fist made with it. |
| `python3 tools/ui_replica.py BINARY MODEL.3mf OUT` | Every piece of a 3MF copied in the real window, and how far each copy is from it in millimetres: `copy.tsv`. The model stays outside this repository. Needs what the rows above need |
| `python3 tools/ui_assemble.py BINARY DOC.w3d OUT PLAN` | The parts of a document put together in the real window by dragging each from where it fits, as a plan says, and the limb closed. Needs what the rows above need |
| `python3 tools/check_3mf.py FILE` | Reads an exported 3MF with nothing of ours: every part closed, facing outwards, on the plate and clear of the others |
| `make app-test` | The modeller **in a real window**: `xvfb-run`, thirty frames, and a screenshot in which chrome and viewport are checked *separately* — a run where egui drew and the scene did not looks identical in a colour count. Carries its own negative controls. Needs `xvfb`, a rasteriser, `libxkbcommon-x11-0`. |
| `make step-check` | STEP against something that is not us, in both directions: a file this program wrote, read by a pure-Python part-21 parser that shares no code with OCCT — every reference resolved, faces counted by surface type, so *the hole in the plate is asserted to be in the file* — and files from Pro/ENGINEER, Siemens NX and STEP Tools imported through the real reader, one of which must be refused because it is a surface model. It also weighs the one sample whose *arrangement* is known — the AS1 assembly's five parts placed eighteen times, ten assemblies, three levels deep, no two placements of a part sharing a centre — because a count cannot see a walk that flattens a tree or one that drops a placement's location. Since 2026-09-14 it also takes that assembly **through a `.w3d` and back** — eighteen bodies in ten assemblies, three levels deep, with real OpenCASCADE geometry under every leaf — and asserts the tree, the identities, the manifest's byte-for-byte reproducibility and each solid's bounds to a tolerance, which is the shape a four-node fixture in `format/tests/` cannot have. Needs `make step-samples` first, which fetches them pinned by SHA-256 and commits nothing. **What it does not do is prove another program can open ours**; nothing that could is installable, and the register says so. |
| `make freecad-check` | Another *program* opens a file this one wrote and weighs each solid against **arithmetic** — 16000 − π·6²·10 mm³ for the plate, because that is what a cylinder is. It is what separates "it imported" from "it imported the right thing, at the right size, in the right unit". It is **not** a second geometry kernel: FreeCAD's is OpenCASCADE, so what this covers is another application's import path — XDE, units, its document model. Needs FreeCAD, which is in Ubuntu 22.04 and absent from 24.04. |
| `make app-test-step` | A STEP file written by one process and drawn by another, both of them the modeller. The kernel tests prove a kernel can read what a kernel wrote; this is the only place the claim is about the *program*. Needs OCCT **and** a display, so it is neither `make test` nor `make app-test`. |
| `make web-scene` | Not a check, and it carries one. Writes `web/scene.w3d` — the document the page boots on, a `.w3d` the browser fetches and hands to its worker without ever opening it — and then **reads it back with a kernel that never saw the geometry and meshes it**, which is what `make step-check` does at the other end of this repository for the same reason: a writer that cannot demonstrate a reader is a writer nobody has checked. It refuses to write a file whose boolean declined, because a scene file quietly holding an uncut plate is how the browser spent nine days drawing one. Gitignored — a generated artifact in the tree can be older than its generator and still look authoritative — and `make web` depends on it. |
| `make web-test` | The modeller's page with a mouse and a keyboard (`web/test/modeller.mjs`), and the viewport **in a real browser**: WebGPU offered, WebGL2 forced, a run with no COOP/COEP that must degrade visibly, and one where a service worker supplies the headers the host will not. It also decides the variant, and *both* answers assert: with the threaded bundle built, the page must come up threaded with a pool larger than one; without it, the page must say the build is missing. The only check here that is not native. Needs `npm install` in `web/test/`, so it is outside `make test`. |
| `make web` | Not a check, but it carries one. Builds `web/dist/` — needs `wasm-bindgen-cli` at the `wasm-bindgen` dependency's version; a mismatch is a runtime error about an unknown import, not a build failure — and runs `wasm-opt -O3` from the binaryen release `make binaryen` fetches and hash-checks, because the distribution's is too old to parse the module. `tools/wasm_payload.py` then weighs the artifact raw, gzipped and brotli'd, and **fails if it still carries a `name` section**, which is what a module that skipped `wasm-opt` looks like. `WASM_OPT=none` builds unoptimised on purpose and says so. |
| `make web-threaded` | Not a check, but it carries one. Builds the threaded variant into `web/dist/threaded/` — a nightly pinned in the Makefile and installed by `make nightly-toolchain`, `-Z build-std`, atomics, and a shared memory the linker only produces when asked separately — and then **reads the artifact back**: `tools/wasm_threads.py` fails unless the module's memory is really shared. Every flag in that command can go missing and still produce a build that boots, says "threaded" and runs on one core. `make web-both` is the pair. |
| `make occt-bridge-check` | The conformance suite against `OcctKernel` **compiled to wasm32**, reaching the browser's OpenCASCADE module through `kernel-occt/src/remote.rs` — the route the page will take — run from Node by `tools/occt_bridge_check.mjs`. Every check in the contract is then a check on the copying between two linear memories. Needs `make occt-wasm` and Node. |
| `make occt-wasm-check` | OpenCASCADE built for the browser, held to the desktop's: `kernel-occt/examples/occt_wasm_reference.rs` natively and `tools/occt_wasm_check.mjs` against `web/dist/occt/`, the same scenes through the same C seam. Topology, bounds, body counts and which operations fail must agree exactly; meshes are reported; and one OCCT exception must be thrown and **caught inside wasm**, the row a build without working exceptions fails. Needs `make occt-wasm` (an 18-minute build from a pinned OCCT with a pinned Emscripten — `make occt-wasm-src` and `occt-wasm-emsdk` fetch them), a native OCCT and Node, so it is in neither `make test` nor CI. |
| `make occt-headers` | Not a check. Fetches headers a distribution failed to ship, at the revision in `kernel-occt/native/UPSTREAM` — needed on Ubuntu Noble. Deliberately not run from `build.rs`: a build that reaches the network on its own is not reproducible. |
| `make measure` | Not a check, and the only place a number about *this* program's performance comes from this program. What an assembly costs on the thread that asked, phase by phase: STEP import, a mesh per body, the 28-byte packing a worker would post, a `.w3d` written — **twice**, because a document that has been drawn does not weigh what one that has not weighs — and opened again. It asserts nothing: there is no golden number for a duration, and a busy machine would fail one. Release only; the example refuses to print a debug timing, because a debug timing is a number somebody quotes six months later. Needs OCCT and `make step-samples`. |

**Where these run.** [`.github/workflows/ci.yml`](.github/workflows/ci.yml) runs every row above
except the browser on each push — the whole point of CI here is the checks that need something
installed, since `make test` is the one anybody can run anyway. The browser is
[nightly](.github/workflows/nightly.yml) and on demand. Only `actions/*` are used: a third-party
action is a dependency with a licence and a supply chain, and widening that list is a decision that
gets an argument in a record file rather than an edit.

**What is not covered is not listed here.** A green run is not evidence the viewport works, and the
gaps — no GPU and no browser in CI, WebGPU never having rendered a pixel, no degenerate fixtures,
no Emscripten build of OCCT — are named in the live register with what each would cost. This table
says what passing means; the register says what it does not, and only one of the two should have to
be kept in step with reality.

Three habits behind the table:

- **Keep the window out of what can be tested without one.** `w3d-app` is split into an editor with
  no window and no GPU in it — commands, selection, the rule that a drag is not a click — and a
  shell that is winit, egui and a surface. A winit event loop cannot be driven from `cargo test`
  and a state machine can, so everything that could be wrong and could be caught belongs on the
  first side. The shell is thin by construction, and `make app-test` covers what is left.
  The other side of it is a page: what both need is in `stage.rs`, and `web/test/modeller.mjs` covers that.
- **Prefer extending `w3d-kernel-fake` over mocking `core`.** A test that stubs the document proves
  nothing; one that stubs the kernel proves the whole modeller.
- **A check that belongs to *the contract* goes in `kernel/src/conformance.rs`**, not in a test
  file. Everything there has to be true of any correct kernel — which rules out most interesting
  assertions, and is the discipline that makes the ones left over mean something.

## The file format

`FORMAT.md` is the specification, and it is what makes the format open — not the container.
`format/` is one implementation of it, and a reader written from that page alone must be able to
read what this one writes.

One rule matters more than the rest, and it is the seam wearing a different hat: **the geometry
blobs are the writing kernel's own bytes, and the manifest records which kernel wrote them.** A
build whose kernel does not match must refuse the file by name. It must not convert, and it must
not open the document with the geometry missing.

> A native file that silently half-converts is the worst outcome a format can have. A file that
> will not open is a problem you can see.

Moving geometry *between* kernels is what STEP is for: a different operation, with a different name
in the interface, lossy in ways a user should be asked to accept. It is
`GeometryKernel::export_step` and `import_step` — **named for STEP, not for "an exchange format"**,
because what a caller has to know is what *this* format costs, and an abstraction over a single
case hides the paragraph that says so. Three rules came with them and are held by the conformance
suite:

- **Both directions, or neither.** A backend may honestly not do STEP and answers `Unsupported`
  from both. One direction only is a door that opens outwards, or a user's work going in and not
  coming out.
- **`Unsupported` means the build cannot do STEP.** Bytes that are not a STEP file are `Failed`.
  Two different sentences, and they send a user to two different places.
- **The file states its unit, because the document has none.** A number in a document is just a
  number; exporting is where somebody decides what it meant. Millimetres, both ways.
- **An import answers with the file's tree, or with no tree, and never with a broken one.**
  `Import { bodies, assemblies }` — a body per solid *placement*, and the assembly nodes they sat
  in, which carry no geometry and so are a list of their own. A backend whose reader sees no
  structure says so with no assemblies and no parents, which is what a flat file deserves.
  `Import::validate` is the whole of the rule: every index in range, and every assembly's parent
  *earlier in the list* than itself, so a cycle is unrepresentable rather than detectable and one
  pass can build the tree. Two placements of one part are two independent bodies; the seam has no
  instance of a `Body` and does not pretend to.

The checks for all three are conditional and **none of them skips** — every branch asserts
something, because a skipped check reads as a passed one on the backend it was written for.

- **A node in a file has an identity, and it is the only thing that survives being written
  down.** `uid` is what a `parent` refers to; a name is a label two nodes may share and a position
  in a list moves. The rule the reader enforces is the same one, for the same reason, that
  `Import::validate` carries at the seam: **a parent appears earlier in the list than its
  children**, which makes a cycle unrepresentable rather than detectable and lets a file be built
  in one pass with no visited set and no recursion. The counter that hands identities out is saved
  with the document, because a reader resuming from the largest identity *present* would give a
  deleted node's identity to the next node created.
- **`GeometryKernel::geometry_format` is a promise about bytes on somebody's disk.** Changing what
  `save_body` produces means changing that string, and a backend that does not is breaking every
  file anyone has saved.
- **The round-trip is a conformance check**, not a backend test. "Saving and loading a body keeps
  its topology and its bounds" is true of any correct kernel, so it lives in
  `kernel/src/conformance.rs` with everything else that is.

### An operation a backend cannot perform says so

`Unsupported` is not only STEP's escape hatch. It is the conforming answer from every operation a
backend does not have — `fillet`, `chamfer`, `shell`, a bent `sweep`, a loft of more than two
sections — and **substituting is not**. Returning the body unchanged, or a primitive of roughly the
right size, is the one failure mode a suite cannot see by asking whether an answer arrived, and on
2026-09-14 every profile operation on *both* real backends was doing exactly that: a `Profile`
reduced to two numbers, a sketched polygon replaced by a hard-coded 20 x 20 slab, `fillet` and
`chamfer` returning a copy of the body, `shell` returning a smaller box. Every check passed, because
a copy has bounds and a slab has a mesh.

So the geometry half now **weighs each operation against arithmetic**: the area of an L is not the
area of its bounding box, a cone is not a cylinder, a rounded cube weighs less than a cube and a
chamfered one less again. Arithmetic is what a placeholder cannot fake. A new operation on this seam
arrives with a number attached, or it arrives untested.

## Licensing

**This repository is GPL-3.0-or-later**, and the reasoning is in the 2026-08-25 record file under
`Extension · the licence and the first backend`. The short version:

- **OpenCASCADE is LGPL-2.1-*only*.** Its §3 carries the permission to apply "the ordinary GNU
  General Public License" to a copy, of any version — the clause anticipates versions later than 2
  explicitly. That is the route by which an LGPL-2.1-only kernel lives inside a GPL-3 work, and the
  whole of why this licence was available to choose.
- **The `OCCT-exception-1.0` is not what it is usually said to be**, and this repository does not
  rely on it. It covers exactly one thing: header material — inlines and templates — incorporated
  into object code, so LGPL does not leak into proprietary callers through C++ headers. It does
  **not** waive LGPL-2.1 §6, the right to relink against a modified library. A wasm build is static
  linking, so a closed distribution would have owed §6 a real answer. GPL-3 owes it nothing,
  because the source ships.
- **Modifications to OCCT are OCCT's**, whatever this repository is licensed as. Emscripten port
  patches live in their own series and are published under LGPL-2.1.
- **The same holds for a vendored crate.** `vendor/<crate>/` keeps its upstream licence, carries
  the licence text, marks every changed file, and has a `PATCHED.md` saying what differs, why,
  and what would let the patch be dropped. A patch there is a fork with a cost; the default is
  still to fix upstream.
- **Parasolid**, which is what actually makes Plasticity good, is a commercial Siemens licence with
  no WebAssembly distribution. It is not an option here; the gap it leaves is the whole difficulty
  of this project, and should be named as such rather than wished away.

What this forecloses, deliberately: a closed binary sold under a perpetual licence, which is
Plasticity's own model. Relicensing later would mean removing OCCT.

Serving the `.wasm` to a browser is **distribution** — GPL-3, not AGPL, and the SaaS distinction
neither saves us nor is needed. Ship a link to the corresponding source alongside the build.

Do not add a dependency whose licence is incompatible with GPL-3.0-or-later. **`make licences`
enforces this** — it is part of `make test`, it reads both targets because the dependency sets
differ, and it fails on any licence not on the allowlist. Widening that list is a decision that
gets an argument in a record file, not an edit.

Two consequences of the tree as it stands, worth knowing before they surprise someone:

- **Two crates are Apache-2.0-only** (`codespan-reporting`, `spirv`, both reached through `naga`).
  Apache-2.0 is compatible with GPL-**3** and not with GPL-2, so the licence chosen for the
  kernel's sake is also the one the renderer's dependencies require. There is no version of this
  project that is GPL-2.
- **`cargo metadata` cannot see everything**, and the omissions are the interesting ones: OCCT
  itself, the header `make occt-headers` fetches, Playwright, and the browsers and drivers a test
  run needs. `tools/licences.py` lists them in its report rather than leaving them out.

## Temporary files and scripts

Use `.tmp/` in the project root; scripts in `.tmp/scripts/`. Both are gitignored.
