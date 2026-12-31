# The whole of `make test`, and it is three different kinds of check.
CARGO ?= cargo
WASM_TARGET := wasm32-unknown-unknown

.PHONY: test check clippy fmt fmt-check wasm doc clean

## Everything CI runs, and everything a contributor should run before pushing.
## Needs no setup: the OpenCASCADE backend is not a default workspace member.
test: check clippy fmt-check licences notice-check
	$(CARGO) test
	@# The same tests again with `parallel` on, which is the only way one
	@# fingerprint can hold two builds to the same mesh. A feature nothing
	@# runs is a feature that compiles.
	$(CARGO) test -p w3d-kernel-truck --features parallel

## The implementation compiles, and so does every crate on its own.
check:
	$(CARGO) check --all-targets
	@# Feature combinations are their own build: `parallel` swaps the body of
	@# `tessellate`, so a `cargo check` of the default features says nothing
	@# about it.
	$(CARGO) check -p w3d-kernel-truck --features parallel --all-targets

## The OpenCASCADE backend, and the conformance suite run against real
## geometry. Needs OCCT headers and libraries:
##   apt install libocct-foundation-dev libocct-modeling-data-dev \
##               libocct-modeling-algorithms-dev libocct-data-exchange-dev
## Override discovery with OCCT_INCLUDE_DIR / OCCT_LIB_DIR.
.PHONY: test-occt
test-occt:
	$(CARGO) test -p w3d-kernel-occt -- --test-threads=1
	@# `make clippy` cannot reach this crate: it is outside default-members,
	@# which is what keeps `make test` free of setup. So it is linted here, by
	@# the one command that already needs OCCT installed — a crate nothing
	@# lints is a crate whose lints are all still there, and the first run of
	@# this found one.
	$(CARGO) clippy -p w3d-kernel-occt --all-targets -- -D warnings

## Fetches the headers a distribution failed to ship, at the revision in
## kernel-occt/native/UPSTREAM. Needed on Ubuntu Noble, whose
## libocct-foundation-dev is missing NCollection_AliasedArray.hxx — see the
## note there. Nothing is committed: the files are OCCT's, LGPL-2.1.
##
## Separate from the build on purpose. A build script that fetches from the
## network on its own is not a build anybody can reproduce.
OCCT_TAG ?= V7_6_3
OCCT_RAW := https://raw.githubusercontent.com/Open-Cascade-SAS/OCCT/$(OCCT_TAG)/src
VENDOR := kernel-occt/native/vendor-include

.PHONY: occt-headers
occt-headers:
	mkdir -p $(VENDOR)
	curl -sSfL -o $(VENDOR)/NCollection_AliasedArray.hxx \
	    $(OCCT_RAW)/NCollection/NCollection_AliasedArray.hxx
	@echo "fetched into $(VENDOR) at $(OCCT_TAG); these files are OCCT's, LGPL-2.1"

## Every crate this project links is compatible with GPL-3.0-or-later, which
## AGENTS.md has required since the licence was settled and nothing checked
## until there was a check. Reads both targets, because the dependency sets
## differ. Carries its own negative controls and runs them first.
.PHONY: licences notice notice-check
licences:
	python3 tools/licences.py

notice:
	python3 tools/notice.py

notice-check:
	python3 tools/notice.py --check

clippy:
	$(CARGO) clippy --all-targets -- -D warnings
	$(CARGO) clippy -p w3d-kernel-truck --features parallel --all-targets -- -D warnings

fmt:
	$(CARGO) fmt --all

fmt-check:
	$(CARGO) fmt --all --check

## The seam survives the target it exists for: `w3d-core` and the kernel
## contract must build for wasm with no host assumption having crept in. It is
## still only a type-check — nothing is instantiated, because there is no
## `web/` yet.
##
## The second command is not one. The WebGL2 fallback is one feature name away
## from not being in the build at all, and asking for the wrong one still
## compiles: `gles` is the *native* GL backend and does nothing on wasm32.
## `glow` in the dependency tree is the evidence that the fallback is there.
wasm:
	rustup target add $(WASM_TARGET)
	@# `w3d-app` is the *desktop* shell — winit and a native window — and does
	@# not build for wasm by design; the browser's shell is `w3d-web`. It is
	@# excluded by name rather than dropped from default-members, so that
	@# `make test` still runs the editor's tests.
	$(CARGO) check --target $(WASM_TARGET) --workspace \
	    --exclude w3d-app --exclude w3d-kernel-occt
	@$(CARGO) tree -p w3d-render --target $(WASM_TARGET) -e normal \
	    | grep -q glow \
	    || (echo "the wasm build has no WebGL2 fallback: glow is not in the \
tree. Check render/Cargo.toml's wgpu features."; exit 1)

## The browser build. `wasm-bindgen` is a separate tool, not a crate: install
## it with `cargo install wasm-bindgen-cli --version <the wasm-bindgen dep's
## version>`, and keep the two in step — a mismatch is a runtime error about
## an unknown import, not a build failure.
##
## Output goes to web/dist/, which is gitignored. Nothing built is committed.
WASM_OUT := web/dist

## `wasm-opt`, from a pinned binaryen release rather than the distribution's:
## Ubuntu Noble ships binaryen 108, which cannot parse what current rustc
## emits — `table.fill`, from the reference-types feature rustc turned on by
## default for wasm32 — and fails with "invalid code after misc prefix: 17".
## A version that must be new enough is a version that is pinned, and a
## download that is pinned is checked against its hash.
##
## Fetched by `make binaryen`, not by the build, for the reason `occt-headers`
## gives: a build that reaches the network on its own is not reproducible.
## `WASM_OPT=none` builds unoptimised and says so; any other value names the
## binary to use.
BINARYEN_VERSION := version_124
BINARYEN_SHA256 := 0290c3779fedf592b8da0ded3032ff55c41a2b7bfa2d6bf7b7bac6f0e6e28963
BINARYEN_DIR := tools/.binaryen
WASM_OPT ?= $(BINARYEN_DIR)/bin/wasm-opt

.PHONY: binaryen
binaryen:
	mkdir -p $(BINARYEN_DIR)
	curl -sSfL -o $(BINARYEN_DIR)/binaryen.tar.gz \
	    https://github.com/WebAssembly/binaryen/releases/download/$(BINARYEN_VERSION)/binaryen-$(BINARYEN_VERSION)-x86_64-linux.tar.gz
	echo "$(BINARYEN_SHA256)  $(BINARYEN_DIR)/binaryen.tar.gz" | sha256sum -c -
	tar -xzf $(BINARYEN_DIR)/binaryen.tar.gz -C $(BINARYEN_DIR) --strip-components=1
	rm $(BINARYEN_DIR)/binaryen.tar.gz
	$(BINARYEN_DIR)/bin/wasm-opt --version

## `-O3` and not `-Oz`, and the difference was measured (rustc 1.98.1, binaryen
## 124): `-Oz` is 114 KiB smaller raw, **7 KiB** smaller gzipped (1.315 against
## 1.322 MB) and 1 KiB *larger* under brotli, and it buys that by trading speed
## in a program whose whole browser workload is a boolean and a tessellation.
## A large part of what `wasm-opt` removes at any level is the `name` section —
## 1.02 MiB of function names, which is also what a panic's stack trace in the
## console would have used.
##
## In place: the unoptimised module is not served, so it is not kept.
define optimise
	@if [ "$(WASM_OPT)" = none ]; then \
	    echo "WASM_OPT=none: $(1) is NOT optimised"; \
	elif command -v "$(WASM_OPT)" >/dev/null 2>&1; then \
	    echo "$(WASM_OPT) -O3 $(1)"; $(WASM_OPT) -O3 $(1) -o $(1); \
	else \
	    echo "no wasm-opt at $(WASM_OPT): run \`make binaryen\`, or build with WASM_OPT=none"; exit 1; \
	fi
	@python3 tools/wasm_payload.py $(if $(filter none,$(WASM_OPT)),--unoptimised) $(1)
endef

## What the threaded variant needs, in one place because it is long and because
## every flag in it is explained above `web-threaded` rather than in a comment
## nobody reads at the end of a line.
THREAD_RUSTFLAGS := -C target-feature=+atomics,+bulk-memory,+mutable-globals \
  -C link-arg=--shared-memory \
  -C link-arg=--import-memory \
  -C link-arg=--max-memory=4294967296 \
  -C link-arg=--export=__wasm_init_tls \
  -C link-arg=--export=__tls_base \
  -C link-arg=--export=__tls_size \
  -C link-arg=--export=__tls_align

.PHONY: web web-threaded web-both web-serve web-test app up.app up.web app-test
## The document the page boots on, written by the kernel that will read it
## back. Not a check, and not committed: a generated file in the tree is a file
## that can be older than its generator and still look authoritative.
##
## It is what makes the browser's worker a *modeller's* boot path rather than a
## demonstration — the page fetches these bytes and posts them, and the thread
## that draws never builds a document. Without it the page still works, on the
## scene compiled into the wasm; `report().source` says which, and both
## branches are asserted.
web-scene:
	$(CARGO) run -q -p w3d-format --example scene_w3d --release -- $(WASM_OUT)/../scene.w3d

web: web-scene
	rustup target add $(WASM_TARGET)
	$(CARGO) build -p w3d-web --release --target $(WASM_TARGET)
	wasm-bindgen --target web --no-typescript --out-dir $(WASM_OUT) \
	    target/$(WASM_TARGET)/release/w3d_web.wasm
	$(call optimise,$(WASM_OUT)/w3d_web_bg.wasm)
	@$(MAKE) --no-print-directory web-modeller

## The modeller, which is what `web/index.html` opens: the same crate with the
## desktop's interface in it, as a module of its own so that the viewer and its
## worker do not download one. See `web/src/modeller.rs`. A target directory of
## its own, or each build would undo the other's dependencies.
.PHONY: web-modeller
web-modeller:
	rustup target add $(WASM_TARGET)
	$(CARGO) build -p w3d-web --release --features modeller --target $(WASM_TARGET) \
	    --target-dir target/modeller
	wasm-bindgen --target web --no-typescript --out-dir $(WASM_OUT)/modeller \
	    --out-name w3d_modeller target/modeller/$(WASM_TARGET)/release/w3d_web.wasm
	$(call optimise,$(WASM_OUT)/modeller/w3d_modeller_bg.wasm)
	@$(MAKE) --no-print-directory web-notice

## The second entry in the build matrix: the same crate, compiled to a module
## with a shared memory and atomic instructions, meshing a solid's faces across
## a rayon pool. Into web/dist/threaded/, which is where `loader.js` looks.
##
## Four things about this command are load-bearing and none of them is obvious:
##
##   - **Nightly, and not by preference.** `-C target-feature=+atomics` is an
##     unstable target feature and `-Z build-std` is unstable outright. The
##     standard library has to be rebuilt because a prebuilt `std` was compiled
##     without atomics, and mixing the two links but does not run.
##   - **`--shared-memory` and `--import-memory` are linker flags, not target
##     features.** Enabling atomics does not make the memory shared: without
##     the first, the build succeeds and produces a module with a private
##     memory, which is the failure `tools/wasm_threads.py` exists to catch —
##     it caught it here, on the first build that got this far. Without the
##     second, wasm-bindgen refuses, which is the kinder of the two.
##   - **The TLS symbols are exported by name.** `wasm-bindgen` needs
##     `__wasm_init_tls` to give each worker its own thread locals, and the
##     linker garbage-collects it: it is synthetic, nothing in the module calls
##     it, and only an explicit `--export` keeps it alive. Removing any of
##     these four gets "failed to find `__wasm_init_tls`" from a tool that has
##     already spent a minute linking.
##   - **`--split-linked-modules`** puts wasm-bindgen-rayon's worker bootstrap
##     in `snippets/` as a real file. Inlined, a worker would be started from a
##     blob: URL, which is a different origin and so not cross-origin isolated,
##     and the shared memory would be refused at the last possible moment.
##     That file then needs one line rewritten before a web server can serve
##     what it asks for; `tools/rayon_worker_entry.py` says why.
##
## Not part of `make web`, and not in `make test`: it needs a nightly
## toolchain and rebuilds `std`, which is a minute of work and a setup
## requirement. `make web-both` is the pair.
##
## The nightly is pinned, because both unstable features and the crates that
## probe for them move under it: from the nightly of 2026-10-11 at the latest,
## `branches` 0.3.0 no longer compiles, and an unpinned job failed every night
## for it. Moving the pin is a change to make on purpose and watch build.
NIGHTLY ?= nightly-2026-10-01
.PHONY: nightly-toolchain
nightly-toolchain:
	rustup toolchain install $(NIGHTLY) --profile minimal --component rust-src

web-threaded:
	rustup target add --toolchain $(NIGHTLY) $(WASM_TARGET)
	RUSTFLAGS="$(THREAD_RUSTFLAGS)" $(CARGO) +$(NIGHTLY) build -p w3d-web --release \
	    --features threads --target $(WASM_TARGET) -Z build-std=std,panic_abort
	wasm-bindgen --target web --no-typescript --split-linked-modules \
	    --out-dir $(WASM_OUT)/threaded target/$(WASM_TARGET)/release/w3d_web.wasm
	@# rayon's workers resolve the main module as a *directory*, which only a
	@# bundler can serve. Left alone it is a page that hangs rather than one
	@# that fails — see the file.
	python3 tools/rayon_worker_entry.py $(WASM_OUT)/threaded w3d_web.js
	$(call optimise,$(WASM_OUT)/threaded/w3d_web_bg.wasm)
	@# The build said yes; this asks the artifact — after `wasm-opt`, because
	@# an optimiser that rewrote the memory would be the last step to break it.
	@# See the file for why the two are different questions.
	python3 tools/wasm_threads.py $(WASM_OUT)/threaded/w3d_web_bg.wasm
	@$(MAKE) --no-print-directory web-notice

## Serving the wasm is distribution, and the licences want their texts beside
## what is distributed — GPL-3.0's own, and the notices of every crate and font
## compiled in. So they go into dist/, which is what the page links and what
## the Pages job uploads. `--check` first: a stale NOTICE is refused here rather
## than shipped, because a notice that omits a crate is the same absence as no
## notice for that crate. `.txt`, because a host serves an extensionless file as
## a download, or as nothing.
.PHONY: web-notice
web-notice:
	python3 tools/notice.py --check
	mkdir -p $(WASM_OUT)
	cp NOTICE $(WASM_OUT)/NOTICE.txt
	cp LICENSE $(WASM_OUT)/LICENSE.txt

## Both entries of the matrix, which is what the loader's dispatch needs before
## it has two things to dispatch to.
web-both: web web-threaded

## The page's second document: the drilled plate with its edges filleted,
## written by OpenCASCADE, so that `?doc=occt` opens something only the exact
## kernel can make and the worker has to fetch the module for it. Needs a
## native OCCT, like `make test-occt`; not a dependency of `make web`.
.PHONY: web-scene-occt
web-scene-occt:
	$(CARGO) run -q -p w3d-kernel-occt --example scene_w3d_occt --release -- web/scene-occt.w3d

## OpenCASCADE for the browser: a second wasm module built by Emscripten from a
## pinned OCCT, exporting `kernel-occt/native/w3d_occt.h` and nothing else. See
## `tools/occt_wasm.py` for why it is a module of its own and what is pinned.
## Into web/dist/occt/. Slow — the toolkits are most of OCCT — and so none of
## it is part of `make web`: the page does not load it yet.
##
## `occt-wasm-src` and `occt-wasm-emsdk` reach the network and are run on
## purpose; `occt-wasm` does not.
.PHONY: occt-wasm-src occt-wasm-emsdk occt-wasm occt-wasm-check
occt-wasm-src:
	python3 tools/occt_wasm.py src

occt-wasm-emsdk:
	python3 tools/occt_wasm.py emsdk

occt-wasm:
	python3 tools/occt_wasm.py build link

## `OcctKernel` compiled to wasm32, reaching the module through
## `kernel-occt/src/remote.rs`, and the conformance suite run through it from
## Node — the whole contract, checked on the route the page will take.
.PHONY: occt-bridge occt-bridge-check
occt-bridge:
	$(CARGO) build -p w3d-occt-bridge-check --release --target $(WASM_TARGET)
	wasm-bindgen --target web --no-typescript --out-dir build/occt-bridge \
	    target/$(WASM_TARGET)/release/w3d_occt_bridge_check.wasm

occt-bridge-check: occt-bridge
	node tools/occt_bridge_check.mjs conformance

## The module held to the desktop's OCCT, scene by scene: topology exactly,
## meshes reported, and one OCCT exception thrown and caught inside wasm —
## the only row a build without working exceptions fails. Needs the native
## OCCT `make test-occt` needs, and Node.
occt-wasm-check: occt-bridge
	python3 tools/occt_wasm_check.py

## Serves web/ with COOP/COEP. `--no-isolation` omits them, which is the case
## worth seeing: the loader must degrade visibly rather than fail obscurely.
web-serve: web
	python3 web/serve.py

## Development mode: build the wasm and serve it in one step.
## Pass VARIANT=threaded to build and serve the threaded variant too.
## Pass NO_ISOLATION=1 to omit COOP/COEP (the loader must degrade visibly).
up.web: web
	python3 web/serve.py $(if $(NO_ISOLATION),--no-isolation)

## The modeller, in a real window. Needs `xvfb-run` and a rasteriser:
##   apt install xvfb mesa-vulkan-drivers libxkbcommon-x11-0
## `--features occt` swaps the fake kernel for OpenCASCADE.
app:
	$(CARGO) build -p w3d-app

## Development mode: build and run the desktop modeller in one step.
## Pass KERNEL=occt or KERNEL=truck to select a real geometry backend.
## Pass FEATURES=... to add arbitrary cargo features.
KERNEL ?= fake
up.app:
	$(CARGO) run -p w3d-app $(if $(filter occt,$(KERNEL)),--features occt) \
	    $(if $(filter truck,$(KERNEL)),--features truck) \
	    $(if $(FEATURES),--features $(FEATURES))

app-test: app
	python3 tools/app_smoke.py

## The STEP path end to end, through the program rather than through a test
## harness: one process exports, a second imports, and the second one's frame
## is asserted to contain a scene. Needs OCCT *and* a display, which is why it
## is neither `make test` nor `make app-test`.
.PHONY: app-test-step
app-test-step:
	$(CARGO) build -p w3d-app --features occt
	python3 tools/app_smoke.py --step

## STEP, against something that is not us. Everything else about STEP in this
## repository is OpenCASCADE agreeing with OpenCASCADE.
##
## Two directions, and neither of them is a round trip:
##   - a file we wrote, read by a parser that shares no code with OCCT
##     (`pip install steputils`), which resolves every reference and counts the
##     faces by surface type — so the hole in the plate is asserted to be in
##     the *file*;
##   - files we did not write, from Pro/ENGINEER, Siemens NX and STEP Tools,
##     imported through the real reader. One of them must be refused: it is a
##     surface model, which is a legitimate STEP file and not a thing a
##     modeller for solids can hold.
##
## Needs OCCT, steputils, and `make step-samples` having been run.
STEP_OUT := .tmp/ours.step

.PHONY: step-check step-samples step-samples-big measure measure-big
step-check:
	@mkdir -p $(dir $(STEP_OUT))
	$(CARGO) run -q -p w3d-kernel-occt --example export_step -- $(STEP_OUT)
	python3 tools/step_check.py $(STEP_OUT) --solids 2 \
	    --surfaces PLANE=6,CYLINDRICAL_SURFACE=1,SPHERICAL_SURFACE=1
	python3 tools/step_check.py --describe `python3 tools/step_samples.py --list import` \
	    `python3 tools/step_samples.py --list refuse`
	$(CARGO) run -q -p w3d-kernel-occt --example import_step -- \
	    `python3 tools/step_samples.py --list import`
	$(CARGO) run -q -p w3d-kernel-occt --example import_step -- --must-refuse \
	    `python3 tools/step_samples.py --list refuse`
	@# The one sample whose *arrangement* is known, weighed against it: five
	@# parts placed eighteen times, three levels deep. `import_step` above
	@# reports whatever came out; this one knows what should.
	$(CARGO) run -q -p w3d-kernel-occt --example assembly_tree -- \
	    samples/step/as1_pe_203.stp
	@# And the next claim along: that the tree survives being written down.
	@# Eighteen bodies in ten assemblies through a `.w3d` and back, with real
	@# geometry under every leaf — the shape a four-node fixture cannot have.
	$(CARGO) run -q -p w3d-kernel-occt --example assembly_file -- \
	    samples/step/as1_pe_203.stp

## Fetches those files into a gitignored samples/, pinned by SHA-256. Not run
## from any build: a build that reaches the network is not one anybody can
## reproduce. Same rule as `make occt-headers`.
step-samples:
	python3 tools/step_samples.py --fetch

## The one sample that is not a check: the biggest assembly that upstream has,
## 15 MB, fetched separately because no check needs it and `make step-check`
## runs on every push.
step-samples-big:
	python3 tools/step_samples.py --fetch --measure

## What an assembly costs, phase by phase, on the thread that asked: STEP
## import, a mesh per body, the 28-byte packing a worker would post, and a
## `.w3d` written — twice, because a document that has been drawn does not
## weigh what one that has not weighs — and opened again.
##
## **Not a check.** There is no golden number for a duration, a busy machine
## would fail one, and nothing here asserts. It is the only place in this
## repository where a performance number is this program's own rather than
## somebody else's, and the register has wanted it since the first session.
##
## Release always: a debug timing is a number somebody quotes six months later,
## so the example refuses to print one without `--debug-anyway`.
##
## Needs OCCT and `make step-samples`. `MEASURE_STEP=path` measures something
## else; `make measure-big` is the 15 MB one, after `make step-samples-big`.
MEASURE_STEP ?= samples/step/as1_pe_203.stp
MEASURE_BIG := samples/step/RC_Buggy_2_front_suspension.stp

measure:
	$(CARGO) run -q --release -p w3d-kernel-occt --example assembly_cost -- $(MEASURE_STEP)

measure-big:
	$(CARGO) run -q --release -p w3d-kernel-occt --example assembly_cost -- $(MEASURE_BIG)

## Another *program* opens a file this one wrote, and weighs what comes out
## against arithmetic — a plate of 40x40x10 with a 12 mm hole is
## 16000 - pi*6^2*10 mm3 because that is what a cylinder is, and no CAD kernel
## has a vote on it. That is the check that turns "it imported" into "it
## imported the right thing, at the right size, in the right unit".
##
## FreeCAD's kernel is OpenCASCADE, so this is another application's *import
## path* — its XDE layer, its units, its document — and not a second opinion on
## the geometry. The difference matters and is written down in the script.
##
## Needs FreeCAD (Ubuntu 22.04: apt install freecad; it is absent from 24.04).
## `FREECAD_STEP=path` weighs a file that already exists instead of writing one,
## which is how CI does it, on a machine with no OCCT and no Rust.
FREECAD_STEP ?= $(STEP_OUT)

.PHONY: freecad-check
freecad-check:
	@if [ ! -f "$(FREECAD_STEP)" ]; then 	    mkdir -p $(dir $(STEP_OUT)); 	    $(CARGO) run -q -p w3d-kernel-occt --example export_step -- $(STEP_OUT); 	fi
	python3 tools/freecad_volume.py $(FREECAD_STEP)

## Drives the built page in headless Chromium and asserts it drew and picked.
## This is the only check in the repository that runs the viewport in a real
## browser; everything else is native.
## The browser. `web-both` rather than `web`, so the threaded variant is there
## to be dispatched to: without it `browser.mjs` still runs and still asserts,
## but what it asserts is that the build is missing.
web-test: web-both
	node web/test/modeller.mjs
	node web/test/browser.mjs

.PHONY: xarch
## One measurement, built twice: x86-64 and wasm32 must cut the same solid.
##
## Register item 4 — the desktop and the browser cutting the same plate into
## different solids — was traced on 2026-09-21 to an iteration order inside
## `truck-shapeops`, which `rustc-hash` makes a property of the target's
## pointer width. Since 2026-09-26 the workspace patches that crate
## (`vendor/truck-shapeops/PATCHED.md`), and this asserts every row bit for
## bit: the operands, the cut's topology and mesh, every number in the saved
## cut, and each build deterministic in itself. Without the patch, the six
## rows about the cut fail — which is what it is for the day somebody drops
## the patch before upstream carries the fix.
##
## Not part of `make test`: it needs a wasm32 target and a node, and `make
## test` is a no-setup command.
xarch:
	python3 tools/xarch.py

doc:
	$(CARGO) doc --workspace --no-deps

clean:
	$(CARGO) clean
