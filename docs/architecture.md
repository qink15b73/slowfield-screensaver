# Slowfield architecture

## Product boundary

Slowfield ships one `.scr` executable. A common Rust host owns Windows
screen-saver modes, the native window, one OpenGL 3.3 compatibility context,
timing, configuration, input exit, preview containment, and teardown. Scenes
never create a second window, context, message loop, settings store, or
executable.

## Scene contract

A scene is selected before rendering and has a bounded lifecycle:

1. the host selects an available scene from configuration;
2. the scene initializes only after the host makes its GL context current;
3. the host supplies resize and monotonic elapsed-time updates;
4. the scene renders under its declared cadence and capability policy; and
5. the host deactivates the scene and releases its resources before context
   teardown or a later scene change.

The host temporarily removes its app state from thread-local storage before
calling Win32 or OpenGL entry points. This permits drivers to synchronously
dispatch nested window messages during presentation without re-borrowing the
same Rust state.

Initial scenes are Prime Field, Gravity Field, Flock Field, Boltzmann Field,
Zeta Field, and Three Body Field. New fields must fit the same contract and keep
all resource ownership inside the one process.

Prime Field, Gravity Field, Flock Field, Boltzmann Field, Zeta Field, and Three
Body Field have entered the shared host. Gravity's canonical GLSL fragment
program is embedded at compile time; its finite 864-scene catalogue advances
every 45 seconds and its renderer owns a one-frame-in-flight GPU back-pressure
policy.

The former standalone implementations are isolated under `legacy/`. They are
read-only behavior references, never child applications or fallback builds.

## Rendering compatibility

The initial common target is an OpenGL 3.3 **compatibility** profile. It is the
minimum common denominator that supports Gravity Field's GLSL 330 program and
allows Prime Field and Flock Field to migrate without combining that migration
with a VBO/core-profile rewrite. Moving all fields to core OpenGL is a separate
future change.

## Frame policies

The host supplies a high-resolution wake-up signal but does not force every
scene to render identically:

- Prime Field derives reveal and zoom directly from time; it performs no
  backlog catch-up, and renders its precomputed exact \(\pi(n)\) staircase
  alongside a numerical \(\operatorname{Li}(n)\) comparison curve and a
  signed-error panel with an explicit one-sided error envelope when space
  permits. The charts occupy a left-hand column; the spiral is centred in the
  remaining right-hand area and shrinks on narrow windows so the two never
  overlap.
- Zeta Field evaluates the eta-series analytic continuation of
  \(\zeta(\tfrac12+it)\) along a bounded precomputed critical-line path; it
  renders at most 45 frames per second.
- Flock Field advances a bounded fixed 60 Hz simulation accumulator.
- Boltzmann Field advances a capped fixed 60 Hz hard-disk simulation and bounds
  its spatial-grid workload to 900 full-screen particles (180 in preview).
- Gravity Field preserves one-frame-in-flight GPU fencing and skips work while
  the GPU is busy.
- Three Body Field advances a bounded 480 Hz planar three-body integration at a
  0.55 simulation-time scale. Stable candidates are screened before display; a
  small wildcard fraction skips that screen. A more frequent democratic-wide
  family is screened only through its opening phase, permitting a later
  on-screen instability; the hierarchical family is the stable fallback. Its
  camera follows the mass-weighted barycentre and fixes one world-space framing
  for the whole configuration instead of tracking the bodies' current extent.
  It renders at most 60 frames per second. Trail history is capped at 240 points
  per body (96 in preview), with older samples fading toward the background.

In full-screen Random mode, a scene hands off to a different field only at its
own cycle boundary: Prime after reveal plus hold, Gravity on its catalogue
advance, Boltzmann after its 105-second reset, Zeta after its 140-second path,
Three Body after its 150-second cycle, and Flock after 240 seconds. A fixed
selection retains that field and its normal internal refresh behavior
indefinitely.

## Full-screen display policy

The host enumerates Windows displays for `/s` and `/d`. It renders the selected
field in one compatibility-profile OpenGL window on the primary display, then
places a black, topmost non-rendering window over each other display. Input on
any of those windows closes the shared saver session. Preview and diagnostic
window modes remain single-window modes. The process requests per-monitor DPI
awareness before it enumerates displays so monitor rectangles are not
virtualized on mixed-scaling desktop layouts.

## Configuration

Slowfield owns a fresh per-user configuration schema. It stores the launch
selection policy plus settings for every installed field. On its first valid
load it may import individually valid values from the former Gravity Field and
Flock Field registry keys. It never modifies or deletes legacy keys.

Schema v2 stores selection plus the migrated Gravity and Flock controls.
Schema v1 is recognized as its earlier selection-only form; its selection is
retained while field defaults may receive the same read-only legacy import.
Unknown, partial, and future schemas are rejected as a whole and fall back to
defaults plus the read-only legacy import. A settings UI will be responsible
for persisting v2 atomically. The native `/c` UI publishes its settings by
writing schema `0`, every v2 value, then schema `2`; an interrupted save is
therefore never accepted as complete on the next launch.

## Non-goals for the initial consolidation

The first release does not dynamically load plugins, run multiple scenes at
once, rotate scenes during one saver session, download assets, use desktop
capture, or require helper processes.
