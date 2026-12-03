# Slowfield

*A quiet collection of slow generative fields for Windows.*

Slowfield will become one self-contained Windows screen saver, `slowfield.scr`.
It begins with six independent visual systems that are being consolidated into
one Rust application:

- **Prime Field** — an Ulam-prime spiral whose spacing follows the continuous
  natural-number frontier, with the exact prime-counting function \(\pi(n)\)
  compared with the logarithmic integral \(\operatorname{Li}(n)\), and a
  signed-error panel for \(\pi(n)-\operatorname{Li}(n)\) inside an explicit
  prime-counting error envelope.
- **Gravity Field** — a procedural Schwarzschild-style black-hole scene.
- **Flock Field** — a fixed-step predator/prey flocking simulation.
- **Boltzmann Field** — a bounded hard-disk gas visualisation with velocity
  statistics and coarse-grained entropy history.
- **Zeta Field** — a slowly extending polar curve
  \(w(t)=\zeta(\tfrac12+it)\), crossing known non-trivial zeros on the
  critical line.
- **Three Body Field** — a seeded hierarchical three-body simulation. Candidate
  systems are screened with a bounded trial integration before display; a small
  fraction deliberately skips that screen so an ejection or collision can
  occasionally play out. Each configuration uses one fixed camera distance, so
  the field does not zoom in and out as the bodies move.

## Gallery

Each screenshot is an actual 5-second frame from the Windows live-preview mode.

| Prime Field | Gravity Field |
| --- | --- |
| ![Prime Field: five seconds into the Ulam-prime reveal](docs/screenshots/prime-field.png) | ![Gravity Field: five seconds into the procedural black-hole scene](docs/screenshots/gravity-field.png) |
| Flock Field | Boltzmann Field |
| ![Flock Field: five seconds into the flock simulation](docs/screenshots/flock-field.png) | ![Boltzmann Field: five seconds into the hard-disk gas simulation](docs/screenshots/boltzmann-field.png) |
| Zeta Field | Three Body Field |
| ![Zeta Field: five seconds into the complex zeta curve](docs/screenshots/zeta-field.png) | ![Three Body Field: five seconds into a screened three-body simulation](docs/screenshots/three-body-field.png) |

The working default chooses one available field randomly at launch. The native
`/c` settings window permits choosing one fixed field and adjusting the
migrated Gravity/Flock controls. Boltzmann Field and Three Body Field have no
user-exposed controls: both bound their workloads internally. The first
consolidation release does not change fields during an active saver session.

In full-screen saver mode, Slowfield renders on the Windows primary display.
Every other display is covered by a black, topmost background window; no second
OpenGL context or renderer is created for those displays. The saver is
per-monitor DPI aware so these windows align with mixed-scaling displays.

## Status

The repository is in a controlled migration. The active product source is the
Rust workspace. The original Prime Field, Gravity Field, and Flock Field
implementations now live under `legacy/` only as behavior references; they are
not built or shipped by Slowfield. Boltzmann Field, Zeta Field, and Three Body
Field are native Slowfield scenes.

The detailed migration sequence is tracked in
[issue #1](https://github.com/qink15b73/slowfield-screensaver/issues/1).

## Planned product contract

- one Windows process, one Win32 host, one OpenGL 3.3 compatibility context;
- standard `/s`, `/p <HWND>`, `/c`, `/w`, and `/d` modes;
- one per-user configuration schema with safe import from valid legacy values;
- no runtime shader, texture, model, DLL, network, or helper-executable
  dependency;
- bounded scene workloads and scene-specific frame policies; and
- one release artifact: `slowfield.scr`.

## Development build

The current Rust workspace validates product rules that do not need a Win32
window or GPU:

```bat
cargo fmt --check
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
```

The shared Windows host renders Prime Field, Gravity Field, Flock Field,
Boltzmann Field, Zeta Field, and Three Body Field. Boltzmann Field is a
pedagogical hard-disk gas simulation, not a numerical proof of the
Boltzmann--Grad limit: its colour encodes current velocity rather than particle
species, and it caps its 60 Hz particle workload. Its lower chart uses amber for
the coarse-grained velocity entropy, and a cyan baseline/marker for the
logarithmically scaled relative kinetic-energy error. Zeta Field evaluates the
eta-series analytic continuation along \(\operatorname{Re}(s)=\tfrac12\),
rather than applying the divergent Dirichlet series there. Three Body Field
samples a mostly hierarchical triple, screens candidates with a bounded trial
integration, and treats its energy-drift chart as a self-check rather than a
proof of long-term predictability. Its wildcard configurations may eject or
collide on screen. It also samples screened democratic triples more often than
the hierarchical fallback; those are screened only for a readable opening phase
and may become chaotic later in the cycle. Gravity embeds its canonical GLSL
source at build time, uses the migrated 864-scene catalogue, and permits one GPU
frame in flight. `legacy/` contains historical builds but is not a Slowfield
entry point.

Prime Field reserves a left-hand column for both charts; the Ulam spiral is
centred in the remaining right-hand area and shrinks on narrow windows so the
two never overlap. The panels are a comparison, not a proof of the Riemann
hypothesis:

- **π(n) / Li(n)** plots the exact prime-counting staircase against the
  numerically integrated logarithmic integral through the current frontier.
- **π(n) − Li(n)** plots the signed error. The shaded one-sided envelope is
  Büthe's explicit bound (2018)
  \(0<\operatorname{li}(n)-\pi(n)\le B(n)\) for \(2\le n\le10^{19}\), where
  \(B(n)=\frac{\sqrt n}{\log n}\left(1.95+\frac{3.9}{\log n}+\frac{19.5}{\log^2 n}\right)\),
  converted to the offset integral
  \(\operatorname{Li}(n)=\operatorname{li}(n)-\operatorname{li}(2)\) used by
  the chart. The observed error stays well inside the proven bound; the band
  is not a fit to the curve.

The Three Body Field's lower charts are integration diagnostics, not additional
physics:

- **ENERGY DRIFT** plots \(|E(t)-E(0)|/|E(0)|\) on a logarithmic scale. A flat
  line near \(10^{-9}\) means the fixed-step integrator is tracking the
  trajectory well; a jump usually marks a close encounter.
- **MIN SEPARATION** plots the smallest pairwise distance over time. Dips show
  near encounters; screened stable systems stay above the trial threshold, while
  a wildcard may fall toward a collision.

The HUD also reports the three masses, the time within the current 150-second
cycle, and the launch seed.

Slowfield reads `HKCU\Software\Qink\Slowfield` schema v2 when it is
complete and valid. Otherwise it uses safe defaults and may read individually
valid controls from the former Gravity and Flock registry keys; it never edits
or removes those legacy keys.

## Repository layout

```text
legacy/                 Imported source retained for behavior comparison
  gravity-field/         Original Black Hole source and its historic tools
  boids-screensaver/    Archived Flock Field source
  ulam-screensaver/     Prime Field source without prior Git history
crates/                 Active Rust workspace source
docs/                   Architecture and provenance
```

## License and notices

Slowfield is MIT-licensed. Existing attribution for the initial Gravity Field
shader and the Flock Field reference is retained; see `LICENSE`, `NOTICE.md`,
and `docs/provenance.md`.
