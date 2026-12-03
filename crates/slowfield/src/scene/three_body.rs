//! A constrained-random three-body system.
//!
//! A screensaver cannot show an arbitrary draw from the three-body problem:
//! most random initial conditions eject a body or collide within a few crossing
//! times. This field therefore samples a mostly hierarchical family (a tight
//! binary with a distant third body), screens each candidate with a headless
//! trial integration, and only then hands it to the renderer. A small fraction
//! deliberately skips that screen so an ejection or collision can occasionally
//! play out. The simulation is planar and Newtonian; this is a pedagogical
//! visualisation, not a numerical proof about the three-body problem.

use std::collections::VecDeque;
use std::f64::consts::TAU;

use windows_sys::Win32::Graphics::OpenGL::*;

use crate::scene::text::{draw_vector_text, text_width};
use crate::scene::{Frame, Scene, Viewport};

const CYCLE_SECONDS: f32 = 150.0;
const SIM_SECONDS_PER_WALL_SECOND: f64 = 0.55;
const DISPLAY_SIM_SECONDS: f64 = CYCLE_SECONDS as f64 * SIM_SECONDS_PER_WALL_SECOND;
const SIM_DT: f64 = 1.0 / 480.0;
const MAXIMUM_STEPS_PER_RENDER: usize = 12;
const FULL_RENDER_INTERVAL_SECONDS: f32 = 1.0 / 60.0;
const PREVIEW_RENDER_INTERVAL_SECONDS: f32 = 1.0 / 30.0;
const FRAME_MARGIN: f64 = 1.10;
const MINIMUM_FRAME_RADIUS: f64 = 0.80;
const MAXIMUM_FRAME_RADIUS: f64 = EJECT_RADIUS * FRAME_MARGIN;

const TRAIL_SAMPLE_SECONDS: f64 = 0.05;
const FULL_TRAIL_CAPACITY: usize = 240;
const PREVIEW_TRAIL_CAPACITY: usize = 96;
const STAT_SAMPLE_SECONDS: f32 = 0.3;
const HISTORY_CAPACITY: usize = 240;

const HIERARCHICAL_TRIAL_LIMIT: usize = 64;
const WIDE_TRIAL_LIMIT: usize = 12;
const WIDE_CONFIGURATION_ONE_IN: u32 = 2;
const WILDCARD_ONE_IN: u32 = 8;
const HIERARCHICAL_SCREEN_SECONDS: f64 = 6.0;
// A democratic triple need only establish a readable opening phase. It may
// become chaotic later in the display cycle; that contrast is intentional.
const WIDE_SCREEN_SECONDS: f64 = 30.0;
const SAFE_SEPARATION: f64 = 0.075;
const SOFTENING: f64 = 0.008;
const EJECT_RADIUS: f64 = 6.0;
const COLLISION_RADIUS: f64 = 0.012;
const MINIMUM_MASS: f64 = 0.14;
const OUTER_ECCENTRICITY_MINIMUM: f64 = 0.35;
const OUTER_ECCENTRICITY_MAXIMUM: f64 = 0.48;
const EVENT_HOLD_SECONDS: f32 = 7.0;
const FADE_SECONDS: f32 = 1.6;
const MAIN_MARGIN: f32 = 20.0;

const BODY_COLOURS: [(f32, f32, f32); 3] =
    [(1.00, 0.62, 0.26), (0.30, 0.74, 1.00), (0.88, 0.42, 0.82)];

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Vec2 {
    x: f64,
    y: f64,
}

impl Vec2 {
    const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }

    fn length_squared(self) -> f64 {
        self.x.mul_add(self.x, self.y * self.y)
    }

    fn length(self) -> f64 {
        self.length_squared().sqrt()
    }
}

impl std::ops::Add for Vec2 {
    type Output = Self;

    fn add(self, other: Self) -> Self {
        Self::new(self.x + other.x, self.y + other.y)
    }
}

impl std::ops::AddAssign for Vec2 {
    fn add_assign(&mut self, other: Self) {
        *self = *self + other;
    }
}

impl std::ops::Sub for Vec2 {
    type Output = Self;

    fn sub(self, other: Self) -> Self {
        Self::new(self.x - other.x, self.y - other.y)
    }
}

impl std::ops::SubAssign for Vec2 {
    fn sub_assign(&mut self, other: Self) {
        *self = *self - other;
    }
}

impl std::ops::Mul<f64> for Vec2 {
    type Output = Self;

    fn mul(self, scalar: f64) -> Self {
        Self::new(self.x * scalar, self.y * scalar)
    }
}

impl std::ops::Neg for Vec2 {
    type Output = Self;

    fn neg(self) -> Self {
        Self::new(-self.x, -self.y)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Body {
    position: Vec2,
    velocity: Vec2,
    mass: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Triple {
    bodies: [Body; 3],
}

impl Triple {
    fn total_mass(&self) -> f64 {
        self.bodies.iter().map(|body| body.mass).sum()
    }

    fn centre_of_mass(&self) -> Vec2 {
        self.bodies
            .iter()
            .fold(Vec2::default(), |sum, body| sum + body.position * body.mass)
            * (1.0 / self.total_mass())
    }

    fn momentum(&self) -> Vec2 {
        self.bodies
            .iter()
            .fold(Vec2::default(), |sum, body| sum + body.velocity * body.mass)
    }

    fn kinetic_energy(&self) -> f64 {
        self.bodies
            .iter()
            .map(|body| 0.5 * body.mass * body.velocity.length_squared())
            .sum()
    }

    fn potential_energy(&self) -> f64 {
        let mut energy = 0.0;
        for first in 0..3 {
            for second in (first + 1)..3 {
                let offset = self.bodies[first].position - self.bodies[second].position;
                energy -= self.bodies[first].mass * self.bodies[second].mass
                    / (offset.length_squared() + SOFTENING * SOFTENING).sqrt();
            }
        }
        energy
    }

    fn energy(&self) -> f64 {
        self.kinetic_energy() + self.potential_energy()
    }

    fn accelerations(&self) -> [Vec2; 3] {
        let mut accelerations = [Vec2::default(); 3];
        for (first, acceleration) in accelerations.iter_mut().enumerate() {
            for second in 0..3 {
                if first == second {
                    continue;
                }
                let offset = self.bodies[second].position - self.bodies[first].position;
                let softened = offset.length_squared() + SOFTENING * SOFTENING;
                *acceleration += offset * (self.bodies[second].mass / (softened * softened.sqrt()));
            }
        }
        accelerations
    }

    fn step(&mut self, dt: f64) {
        let start = *self;
        let k1_velocity = start.accelerations();
        let k1_position = start.bodies.map(|body| body.velocity);

        let mut second = start;
        for index in 0..3 {
            second.bodies[index].position += k1_position[index] * (dt * 0.5);
            second.bodies[index].velocity += k1_velocity[index] * (dt * 0.5);
        }
        let k2_velocity = second.accelerations();
        let k2_position = second.bodies.map(|body| body.velocity);

        let mut third = start;
        for index in 0..3 {
            third.bodies[index].position += k2_position[index] * (dt * 0.5);
            third.bodies[index].velocity += k2_velocity[index] * (dt * 0.5);
        }
        let k3_velocity = third.accelerations();
        let k3_position = third.bodies.map(|body| body.velocity);

        let mut fourth = start;
        for index in 0..3 {
            fourth.bodies[index].position += k3_position[index] * dt;
            fourth.bodies[index].velocity += k3_velocity[index] * dt;
        }
        let k4_velocity = fourth.accelerations();
        let k4_position = fourth.bodies.map(|body| body.velocity);

        for index in 0..3 {
            self.bodies[index].position += (k1_position[index]
                + k2_position[index] * 2.0
                + k3_position[index] * 2.0
                + k4_position[index])
                * (dt / 6.0);
            self.bodies[index].velocity += (k1_velocity[index]
                + k2_velocity[index] * 2.0
                + k3_velocity[index] * 2.0
                + k4_velocity[index])
                * (dt / 6.0);
        }
    }

    fn minimised(mut self) -> Self {
        let centre = self.centre_of_mass();
        let momentum = self.momentum();
        for body in &mut self.bodies {
            body.position -= centre;
            body.velocity -= momentum;
        }
        self
    }

    fn rotated(mut self, angle: f64) -> Self {
        let (sine, cosine) = angle.sin_cos();
        for body in &mut self.bodies {
            let position = body.position;
            let velocity = body.velocity;
            body.position = Vec2::new(
                cosine * position.x - sine * position.y,
                sine * position.x + cosine * position.y,
            );
            body.velocity = Vec2::new(
                cosine * velocity.x - sine * velocity.y,
                sine * velocity.x + cosine * velocity.y,
            );
        }
        self
    }

    fn minimum_separation(&self) -> f64 {
        let mut minimum = f64::INFINITY;
        for first in 0..3 {
            for second in (first + 1)..3 {
                minimum = minimum
                    .min((self.bodies[first].position - self.bodies[second].position).length());
            }
        }
        minimum
    }

    fn maximum_radius(&self) -> f64 {
        let centre = self.centre_of_mass();
        self.bodies
            .iter()
            .map(|body| (body.position - centre).length())
            .fold(0.0, f64::max)
    }

    fn is_finite(&self) -> bool {
        self.bodies.iter().all(|body| {
            body.position.x.is_finite()
                && body.position.y.is_finite()
                && body.velocity.x.is_finite()
                && body.velocity.y.is_finite()
                && body.mass.is_finite()
        })
    }
}

#[derive(Clone, Copy, Debug)]
struct Random {
    state: u32,
}

impl Random {
    fn new(seed: u32) -> Self {
        Self {
            state: (seed ^ 0x9E37_79B9) | 1,
        }
    }

    fn next_u32(&mut self) -> u32 {
        let mut value = self.state;
        value ^= value << 13;
        value ^= value >> 17;
        value ^= value << 5;
        self.state = value;
        value
    }

    fn unit(&mut self) -> f64 {
        f64::from(self.next_u32() >> 8) / f64::from(1u32 << 24)
    }

    fn range(&mut self, low: f64, high: f64) -> f64 {
        low + (high - low) * self.unit()
    }

    fn angle(&mut self) -> f64 {
        self.range(0.0, TAU)
    }

    fn gaussian(&mut self) -> f64 {
        let first = self.unit().max(1.0e-12);
        let second = self.unit();
        (-2.0 * first.ln()).sqrt() * (TAU * second).cos()
    }

    fn one_in(&mut self, divisor: u32) -> bool {
        self.next_u32().is_multiple_of(divisor)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Family {
    Hierarchical,
    Wide,
    Wildcard,
    Choreography,
}

impl Family {
    const fn label(self) -> &'static str {
        match self {
            Self::Hierarchical => "HIERARCHICAL",
            Self::Wide => "WIDE",
            Self::Wildcard => "WILD",
            Self::Choreography => "CHOREO",
        }
    }
}

/// Returns a relative position and velocity for an eccentric Kepler orbit.
fn orbital_state(
    random: &mut Random,
    total_mass: f64,
    semi_major: f64,
    eccentricity: f64,
) -> (Vec2, Vec2) {
    let true_anomaly = random.angle();
    let periapsis = random.angle();
    let angle = true_anomaly + periapsis;
    let parameter = semi_major * (1.0 - eccentricity * eccentricity);
    let radius = parameter / (1.0 + eccentricity * true_anomaly.cos());
    let position = Vec2::new(radius * angle.cos(), radius * angle.sin());
    let speed_scale = (total_mass / parameter).sqrt();
    let radial = speed_scale * eccentricity * true_anomaly.sin();
    let tangential = speed_scale * (1.0 + eccentricity * true_anomaly.cos());
    let velocity = Vec2::new(
        radial * angle.cos() - tangential * angle.sin(),
        radial * angle.sin() + tangential * angle.cos(),
    );
    (position, velocity)
}

fn sample_hierarchical(random: &mut Random) -> Triple {
    let mut first_mass = 0.0;
    let mut second_mass = 0.0;
    let mut third_mass = 0.0;
    while third_mass < MINIMUM_MASS {
        first_mass = random.range(0.18, 0.42);
        second_mass = random.range(0.18, 0.42);
        third_mass = 1.0 - first_mass - second_mass;
    }
    let inner_mass = first_mass + second_mass;

    let inner_semi_major = random.range(0.16, 0.30);
    // Use an unmistakably elliptical outer orbit. Sampling its periapsis,
    // rather than its semi-major axis, retains the inner/outer clearance as
    // eccentricity varies and avoids trading visual variety for instability.
    let outer_periapsis = inner_semi_major * random.range(5.5, 6.8);
    let inner_eccentricity = random.range(0.0, 0.25);
    let (inner_position, inner_velocity) =
        orbital_state(random, inner_mass, inner_semi_major, inner_eccentricity);
    let outer_eccentricity = random.range(OUTER_ECCENTRICITY_MINIMUM, OUTER_ECCENTRICITY_MAXIMUM);
    let outer_semi_major = outer_periapsis / (1.0 - outer_eccentricity);
    let (outer_position, mut outer_velocity) =
        orbital_state(random, 1.0, outer_semi_major, outer_eccentricity);
    if random.one_in(6) {
        outer_velocity = -outer_velocity;
    }

    let first_fraction = second_mass / inner_mass;
    let second_fraction = first_mass / inner_mass;
    Triple {
        bodies: [
            Body {
                position: inner_position * -first_fraction,
                velocity: inner_velocity * -first_fraction,
                mass: first_mass,
            },
            Body {
                position: inner_position * second_fraction,
                velocity: inner_velocity * second_fraction,
                mass: second_mass,
            },
            Body {
                position: outer_position,
                velocity: outer_velocity,
                mass: third_mass,
            },
        ],
    }
    .minimised()
    .rotated(random.angle())
}

fn sample_wide(random: &mut Random, virial_minimum: f64, virial_maximum: f64) -> Triple {
    let mut masses = [
        random.range(0.70, 1.40),
        random.range(0.70, 1.40),
        random.range(0.70, 1.40),
    ];
    let total = masses[0] + masses[1] + masses[2];
    for mass in &mut masses {
        *mass /= total;
    }

    let mut positions = [Vec2::default(); 3];
    let mut attempts = 0;
    loop {
        for position in &mut positions {
            let radius = random.unit().sqrt();
            let angle = random.angle();
            *position = Vec2::new(radius * angle.cos(), radius * angle.sin());
        }
        let mut minimum = f64::INFINITY;
        for first in 0..3 {
            for second in (first + 1)..3 {
                minimum = minimum.min((positions[first] - positions[second]).length());
            }
        }
        if minimum >= 0.35 || attempts > 64 {
            break;
        }
        attempts += 1;
    }

    let mut system = Triple {
        bodies: [
            Body {
                position: positions[0],
                velocity: Vec2::new(random.gaussian(), random.gaussian()),
                mass: masses[0],
            },
            Body {
                position: positions[1],
                velocity: Vec2::new(random.gaussian(), random.gaussian()),
                mass: masses[1],
            },
            Body {
                position: positions[2],
                velocity: Vec2::new(random.gaussian(), random.gaussian()),
                mass: masses[2],
            },
        ],
    }
    .minimised();
    let kinetic = system.kinetic_energy();
    let potential = -system.potential_energy();
    let target_virial = random.range(virial_minimum, virial_maximum);
    if kinetic > 0.0 && potential > 0.0 {
        let scale = (target_virial * potential / kinetic).sqrt();
        for body in &mut system.bodies {
            body.velocity = body.velocity * scale;
        }
    }
    system.minimised().rotated(random.angle())
}

fn sample_wildcard(random: &mut Random) -> Triple {
    let mut system = sample_wide(random, 0.95, 1.35);
    if random.one_in(2) {
        for body in &mut system.bodies {
            body.velocity = Vec2::default();
        }
        system = system.minimised();
    }
    system
}

/// The equal-mass figure-eight choreography, used only as a guaranteed-stable
/// fallback if every screened candidate is rejected.
fn figure_eight(random: &mut Random) -> Triple {
    let scale = random.range(0.85, 1.15);
    let mass = 1.0 / 3.0;
    let velocity_scale = (mass / scale).sqrt();
    let base_positions = [
        Vec2::new(-0.970_004_36, 0.243_087_53),
        Vec2::new(0.970_004_36, -0.243_087_53),
        Vec2::default(),
    ];
    let base_velocity = Vec2::new(-0.932_407_37, -0.864_731_46);
    let bodies = [
        Body {
            position: base_positions[0] * scale,
            velocity: base_velocity * (-0.5 * velocity_scale),
            mass,
        },
        Body {
            position: base_positions[1] * scale,
            velocity: base_velocity * (-0.5 * velocity_scale),
            mass,
        },
        Body {
            position: base_positions[2] * scale,
            velocity: base_velocity * velocity_scale,
            mass,
        },
    ];
    Triple { bodies }.minimised().rotated(random.angle())
}

/// Runs a headless trial and returns its advanced state when the candidate
/// stays bound, clear of close encounters, and numerically stable. Callers use
/// this as a predicate and display the original candidate so that the screened
/// interval matches the interval that will be rendered.
fn screen(mut system: Triple, seconds: f64) -> Option<Triple> {
    if !system.is_finite() {
        return None;
    }
    let initial_energy = system.energy();
    if !initial_energy.is_finite() {
        return None;
    }
    let steps = (seconds / SIM_DT).round() as usize;
    for _ in 0..steps {
        system.step(SIM_DT);
        if !system.is_finite()
            || system.maximum_radius() > EJECT_RADIUS
            || system.minimum_separation() < SAFE_SEPARATION
        {
            return None;
        }
    }
    let drift = ((system.energy() - initial_energy) / initial_energy.abs().max(1.0e-12)).abs();
    (drift < 1.0e-5).then_some(system)
}

/// Picks one world-space radius that contains the whole deterministic display
/// interval. The probe is not a second physics model: it integrates the same
/// state with the same fixed step so the camera can stay put while the bodies
/// move through the framed volume.
fn framing_radius(system: &Triple) -> f64 {
    let steps = ((DISPLAY_SIM_SECONDS + 0.25) / SIM_DT).round() as usize;
    let mut probe = *system;
    let mut radius = probe.maximum_radius();
    for _ in 0..steps {
        probe.step(SIM_DT);
        if !probe.is_finite() {
            break;
        }
        let current = probe.maximum_radius();
        radius = radius.max(current);
        if current > EJECT_RADIUS || probe.minimum_separation() < COLLISION_RADIUS {
            break;
        }
    }
    (radius * FRAME_MARGIN).clamp(MINIMUM_FRAME_RADIUS, MAXIMUM_FRAME_RADIUS)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EventKind {
    Ejection,
    Collision,
}

impl EventKind {
    const fn label(self) -> &'static str {
        match self {
            Self::Ejection => "EJECTION",
            Self::Collision => "COLLISION",
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Camera {
    origin_x: f32,
    origin_y: f32,
    scale: f32,
}

impl Camera {
    fn map(self, position: Vec2) -> (f32, f32) {
        (
            self.origin_x + position.x as f32 * self.scale,
            self.origin_y - position.y as f32 * self.scale,
        )
    }

    fn map_trail(self, point: TrailPoint) -> (f32, f32) {
        (
            self.origin_x + point.x * self.scale,
            self.origin_y - point.y * self.scale,
        )
    }
}

#[derive(Clone, Copy, Debug)]
struct TrailPoint {
    x: f32,
    y: f32,
}

pub struct ThreeBodyScene {
    viewport: Viewport,
    preview: bool,
    seed: u32,
    random: Random,
    system: Triple,
    family: Family,
    trails: [VecDeque<TrailPoint>; 3],
    trail_accumulator: f64,
    simulation_accumulator: f64,
    last_elapsed_seconds: f32,
    last_rendered_seconds: f32,
    configuration_started_seconds: f32,
    event: Option<(EventKind, f32)>,
    initial_energy: f64,
    energy_history: VecDeque<f32>,
    separation_history: VecDeque<f32>,
    stat_accumulator: f32,
    frame_radius: f64,
    trail_capacity: usize,
}

impl ThreeBodyScene {
    pub fn new(preview: bool, launch_seed: u32) -> Self {
        let seed = launch_seed ^ 0x7F4A_7C15;
        let mut random = Random::new(seed);
        let (system, family) = next_system(&mut random);
        let frame_radius = framing_radius(&system);
        let trail_capacity = if preview {
            PREVIEW_TRAIL_CAPACITY
        } else {
            FULL_TRAIL_CAPACITY
        };
        Self {
            viewport: Viewport {
                width: 1,
                height: 1,
            },
            preview,
            seed,
            random,
            system,
            family,
            trails: [
                VecDeque::with_capacity(trail_capacity),
                VecDeque::with_capacity(trail_capacity),
                VecDeque::with_capacity(trail_capacity),
            ],
            trail_accumulator: 0.0,
            simulation_accumulator: 0.0,
            last_elapsed_seconds: -1.0,
            last_rendered_seconds: -1.0,
            configuration_started_seconds: 0.0,
            event: None,
            initial_energy: system.energy(),
            energy_history: VecDeque::with_capacity(HISTORY_CAPACITY),
            separation_history: VecDeque::with_capacity(HISTORY_CAPACITY),
            stat_accumulator: 0.0,
            frame_radius,
            trail_capacity,
        }
    }

    fn regenerate(&mut self, elapsed_seconds: f32) {
        let (system, family) = next_system(&mut self.random);
        self.system = system;
        self.family = family;
        self.frame_radius = framing_radius(&system);
        self.initial_energy = system.energy();
        self.configuration_started_seconds = elapsed_seconds;
        self.event = None;
        self.trail_accumulator = 0.0;
        self.simulation_accumulator = 0.0;
        self.stat_accumulator = 0.0;
        self.energy_history.clear();
        self.separation_history.clear();
        for trail in &mut self.trails {
            trail.clear();
        }
    }

    fn advance(&mut self, elapsed_seconds: f32) {
        let elapsed = (elapsed_seconds - self.last_elapsed_seconds).clamp(0.0, 0.25);
        self.last_elapsed_seconds = elapsed_seconds;
        self.simulation_accumulator += f64::from(elapsed) * SIM_SECONDS_PER_WALL_SECOND;
        let mut steps = 0;
        while self.simulation_accumulator >= SIM_DT && steps < MAXIMUM_STEPS_PER_RENDER {
            self.system.step(SIM_DT);
            self.simulation_accumulator -= SIM_DT;
            self.trail_accumulator += SIM_DT;
            if self.trail_accumulator >= TRAIL_SAMPLE_SECONDS {
                self.trail_accumulator -= TRAIL_SAMPLE_SECONDS;
                for (index, body) in self.system.bodies.iter().enumerate() {
                    let trail = &mut self.trails[index];
                    if trail.len() == self.trail_capacity {
                        trail.pop_front();
                    }
                    trail.push_back(TrailPoint {
                        x: body.position.x as f32,
                        y: body.position.y as f32,
                    });
                }
            }
            steps += 1;
        }
        if steps == MAXIMUM_STEPS_PER_RENDER {
            self.simulation_accumulator = 0.0;
        }

        if self.event.is_none() {
            let kind = if self.system.maximum_radius() > EJECT_RADIUS {
                Some(EventKind::Ejection)
            } else if self.system.minimum_separation() < COLLISION_RADIUS {
                Some(EventKind::Collision)
            } else {
                None
            };
            if let Some(kind) = kind {
                self.event = Some((kind, elapsed_seconds));
            }
        }

        let event_hold_elapsed = self
            .event
            .is_some_and(|(_, started)| elapsed_seconds - started > EVENT_HOLD_SECONDS);
        let cycle_elapsed = elapsed_seconds - self.configuration_started_seconds >= CYCLE_SECONDS;
        if event_hold_elapsed || cycle_elapsed {
            self.regenerate(elapsed_seconds);
        }

        self.stat_accumulator += elapsed;
        if self.stat_accumulator >= STAT_SAMPLE_SECONDS {
            self.stat_accumulator = 0.0;
            let drift = ((self.system.energy() - self.initial_energy)
                / self.initial_energy.abs().max(1.0e-12))
            .abs() as f32;
            push_history(&mut self.energy_history, drift);
            push_history(
                &mut self.separation_history,
                self.system.minimum_separation() as f32,
            );
        }
    }

    fn camera(&self, width: f32, height: f32) -> Camera {
        let centre = self.system.centre_of_mass();
        let scale = (0.42 * width.min(height) / self.frame_radius as f32).max(0.001);
        Camera {
            origin_x: width * 0.5 - centre.x as f32 * scale,
            origin_y: height * 0.47 + centre.y as f32 * scale,
            scale,
        }
    }

    unsafe fn draw_background(&self, width: f32, height: f32, elapsed: f32) {
        let pulse = 0.035 + 0.012 * (elapsed * 0.11).sin();
        unsafe {
            glClearColor(0.002, 0.006, 0.016, 1.0);
            glClear(GL_COLOR_BUFFER_BIT);
            glBegin(GL_QUADS);
            glColor3f(0.002, 0.006, 0.016);
            glVertex2f(0.0, 0.0);
            glColor3f(0.008 + pulse * 0.18, 0.018, 0.040 + pulse * 0.6);
            glVertex2f(width, 0.0);
            glColor3f(0.003, 0.012, 0.034 + pulse * 0.5);
            glVertex2f(width, height);
            glColor3f(0.001, 0.003, 0.010);
            glVertex2f(0.0, height);
            glEnd();
        }
    }

    unsafe fn draw_trails(&self, camera: Camera, fade: f32) {
        unsafe {
            glBlendFunc(GL_SRC_ALPHA, GL_ONE);
            glLineWidth(5.0);
            for (index, trail) in self.trails.iter().enumerate() {
                if trail.len() < 2 {
                    continue;
                }
                let (red, green, blue) = BODY_COLOURS[index];
                glBegin(GL_LINE_STRIP);
                for (point_index, point) in trail.iter().enumerate() {
                    let amount = point_index as f32 / (trail.len() - 1) as f32;
                    let (x, y) = camera.map_trail(*point);
                    glColor4f(red, green, blue, 0.10 * amount.powf(3.0) * fade);
                    glVertex2f(x, y);
                }
                glEnd();
            }
            glLineWidth(1.6);
            for (index, trail) in self.trails.iter().enumerate() {
                if trail.len() < 2 {
                    continue;
                }
                let (red, green, blue) = BODY_COLOURS[index];
                glBegin(GL_LINE_STRIP);
                for (point_index, point) in trail.iter().enumerate() {
                    let amount = point_index as f32 / (trail.len() - 1) as f32;
                    let (x, y) = camera.map_trail(*point);
                    glColor4f(red, green, blue, 0.58 * amount.powf(2.0) * fade);
                    glVertex2f(x, y);
                }
                glEnd();
            }
        }
    }

    unsafe fn draw_bodies(&self, camera: Camera, fade: f32) {
        unsafe {
            for (index, body) in self.system.bodies.iter().enumerate() {
                let (x, y) = camera.map(body.position);
                let (red, green, blue) = BODY_COLOURS[index];
                emit_radial_glow(
                    x,
                    y,
                    (6.0 + body.mass as f32 * 20.0).clamp(8.0, 20.0),
                    red,
                    green,
                    blue,
                    0.20 * fade,
                );
                emit_solid_disc(
                    x,
                    y,
                    (2.6 + body.mass as f32 * 6.0).clamp(2.6, 6.0),
                    red,
                    green,
                    blue,
                    0.95 * fade,
                );
                emit_solid_disc(x, y, 1.15, 1.0, 0.96, 0.86, 0.92 * fade);
            }
        }
    }

    unsafe fn draw_sidebar(&self, width: f32, height: f32) {
        let panel_width = 292.0_f32.min(width * 0.34);
        let panel_height = 212.0_f32.min(height * 0.38);
        if panel_width < 220.0 || panel_height < 180.0 {
            return;
        }
        let rect = Rect {
            x: width - panel_width - MAIN_MARGIN,
            y: height - panel_height - MAIN_MARGIN,
            width: panel_width,
            height: panel_height,
        };
        unsafe {
            glBlendFunc(GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA);
            glColor4f(0.004, 0.014, 0.034, 0.82);
            glBegin(GL_QUADS);
            glVertex2f(rect.x, rect.y);
            glVertex2f(rect.right(), rect.y);
            glVertex2f(rect.right(), rect.bottom());
            glVertex2f(rect.x, rect.bottom());
            glEnd();
            glColor4f(0.30, 0.62, 0.92, 0.28);
            glLineWidth(1.0);
            glBegin(GL_LINE_LOOP);
            glVertex2f(rect.x, rect.y);
            glVertex2f(rect.right(), rect.y);
            glVertex2f(rect.right(), rect.bottom());
            glVertex2f(rect.x, rect.bottom());
            glEnd();

            let left = rect.x + 14.0;
            glColor4f(0.72, 0.86, 1.0, 0.92);
            draw_vector_text("THREE BODY FIELD", left, rect.y + 13.0, 1.9);
            glColor4f(0.40, 0.68, 0.94, 0.78);
            draw_vector_text(self.family.label(), left, rect.y + 31.0, 1.45);

            let phase = (self.last_elapsed_seconds - self.configuration_started_seconds)
                .rem_euclid(CYCLE_SECONDS);
            draw_vector_text(&format!("T+{phase:05.1}S"), left, rect.y + 50.0, 1.5);

            glColor4f(0.74, 0.84, 0.96, 0.82);
            let masses = self.system.bodies;
            draw_vector_text(
                &format!(
                    "M {:.2} {:.2} {:.2}",
                    masses[0].mass, masses[1].mass, masses[2].mass
                ),
                left,
                rect.y + 67.0,
                1.28,
            );
            let drift = self.energy_history.back().copied().unwrap_or(0.0);
            draw_vector_text(&format!("DRIFT {drift:.1E}"), left, rect.y + 84.0, 1.28);
            draw_vector_text(
                &format!("MIN SEP {:.3}", self.system.minimum_separation()),
                left,
                rect.y + 101.0,
                1.28,
            );
            glColor4f(0.44, 0.64, 0.86, 0.62);
            draw_vector_text(
                &format!("SEED {:08X}", self.seed),
                left,
                rect.y + 118.0,
                1.15,
            );

            let energy_graph = Rect {
                x: left,
                y: rect.y + 138.0,
                width: rect.width - 28.0,
                height: 26.0,
            };
            glBlendFunc(GL_SRC_ALPHA, GL_ONE);
            glColor4f(1.0, 0.64, 0.30, 0.82);
            draw_vector_text("LOG ENERGY DRIFT", left, rect.y + 128.0, 1.0);
            self.draw_history(energy_graph, &self.energy_history, (1.0, 0.64, 0.30), true);

            let separation_graph = Rect {
                x: left,
                y: rect.y + 176.0,
                width: rect.width - 28.0,
                height: 24.0,
            };
            glBlendFunc(GL_SRC_ALPHA, GL_ONE);
            glColor4f(0.30, 0.74, 1.00, 0.82);
            draw_vector_text("MIN SEPARATION", left, rect.y + 166.0, 1.0);
            self.draw_history(
                separation_graph,
                &self.separation_history,
                (0.30, 0.74, 1.00),
                false,
            );
        }
    }

    unsafe fn draw_history(
        &self,
        rect: Rect,
        values: &VecDeque<f32>,
        colour: (f32, f32, f32),
        logarithmic: bool,
    ) {
        unsafe {
            glBlendFunc(GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA);
            glColor4f(0.20, 0.42, 0.68, 0.22);
            glLineWidth(1.0);
            glBegin(GL_LINES);
            glVertex2f(rect.x, rect.y);
            glVertex2f(rect.right(), rect.y);
            glVertex2f(rect.x, rect.bottom());
            glVertex2f(rect.right(), rect.bottom());
            glEnd();

            if values.len() < 2 {
                return;
            }
            let (minimum, maximum) = values.iter().fold(
                (f32::INFINITY, f32::NEG_INFINITY),
                |(minimum, maximum), value| (minimum.min(*value), maximum.max(*value)),
            );
            let low = if logarithmic {
                (minimum.max(1.0e-14)).log10()
            } else {
                minimum
            };
            let high = if logarithmic {
                (maximum.max(1.0e-13)).log10()
            } else {
                maximum
            };
            let span = (high - low).max(1.0e-6);
            glBlendFunc(GL_SRC_ALPHA, GL_ONE);
            glLineWidth(1.5);
            glColor4f(colour.0, colour.1, colour.2, 0.78);
            glBegin(GL_LINE_STRIP);
            for (index, value) in values.iter().enumerate() {
                let x = rect.x + rect.width * index as f32 / (values.len() - 1).max(1) as f32;
                let raw = if logarithmic {
                    (*value).max(1.0e-14).log10()
                } else {
                    *value
                };
                let y = rect.bottom() - rect.height * ((raw - low) / span).clamp(0.0, 1.0);
                glVertex2f(x, y);
            }
            glEnd();
        }
    }

    unsafe fn draw_event(&self, width: f32, height: f32, elapsed: f32) {
        if let Some((kind, started)) = self.event {
            let age = elapsed - started;
            let pulse = 0.62 + 0.30 * (age * 7.0).sin().abs();
            let label = kind.label();
            let scale = 3.0;
            let text_width = text_width(label, scale);
            unsafe {
                glBlendFunc(GL_SRC_ALPHA, GL_ONE);
                if kind == EventKind::Ejection {
                    glColor4f(1.0, 0.62, 0.26, pulse);
                } else {
                    glColor4f(1.0, 0.38, 0.42, pulse);
                }
                draw_vector_text(label, (width - text_width) * 0.5, height * 0.12, scale);
            }
        }
    }
}

fn push_history(history: &mut VecDeque<f32>, value: f32) {
    if history.len() == HISTORY_CAPACITY {
        history.pop_front();
    }
    history.push_back(value);
}

fn next_system(random: &mut Random) -> (Triple, Family) {
    if random.one_in(WILDCARD_ONE_IN) {
        return (sample_wildcard(random), Family::Wildcard);
    }
    if random.one_in(WIDE_CONFIGURATION_ONE_IN) {
        for _ in 0..WIDE_TRIAL_LIMIT {
            let candidate = sample_wide(random, 0.45, 0.75);
            // `screen` returns the advanced trial state; display the original so
            // the screened interval starts at the first rendered frame.
            if screen(candidate, WIDE_SCREEN_SECONDS).is_some() {
                return (candidate, Family::Wide);
            }
        }
    }
    for _ in 0..HIERARCHICAL_TRIAL_LIMIT {
        let candidate = sample_hierarchical(random);
        if screen(candidate, HIERARCHICAL_SCREEN_SECONDS).is_some() {
            return (candidate, Family::Hierarchical);
        }
    }
    (figure_eight(random), Family::Choreography)
}

#[derive(Clone, Copy, Debug)]
struct Rect {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
}

impl Rect {
    fn right(self) -> f32 {
        self.x + self.width
    }

    fn bottom(self) -> f32 {
        self.y + self.height
    }
}

unsafe fn emit_radial_glow(
    centre_x: f32,
    centre_y: f32,
    radius: f32,
    red: f32,
    green: f32,
    blue: f32,
    alpha: f32,
) {
    const SEGMENTS: usize = 24;
    unsafe {
        glBegin(GL_TRIANGLE_FAN);
        glColor4f(red, green, blue, alpha);
        glVertex2f(centre_x, centre_y);
        for segment in 0..=SEGMENTS {
            let angle = TAU as f32 * segment as f32 / SEGMENTS as f32;
            glColor4f(red, green, blue, 0.0);
            glVertex2f(
                centre_x + angle.cos() * radius,
                centre_y + angle.sin() * radius,
            );
        }
        glEnd();
    }
}

unsafe fn emit_solid_disc(
    centre_x: f32,
    centre_y: f32,
    radius: f32,
    red: f32,
    green: f32,
    blue: f32,
    alpha: f32,
) {
    const SEGMENTS: usize = 24;
    unsafe {
        glBegin(GL_TRIANGLE_FAN);
        glColor4f(red, green, blue, alpha);
        glVertex2f(centre_x, centre_y);
        for segment in 0..=SEGMENTS {
            let angle = TAU as f32 * segment as f32 / SEGMENTS as f32;
            glVertex2f(
                centre_x + angle.cos() * radius,
                centre_y + angle.sin() * radius,
            );
        }
        glEnd();
    }
}

impl Scene for ThreeBodyScene {
    unsafe fn activate(&mut self) -> Result<(), String> {
        Ok(())
    }

    fn resize(&mut self, viewport: Viewport) {
        self.viewport = viewport;
    }

    unsafe fn render(&mut self, frame: Frame) -> bool {
        self.advance(frame.elapsed_seconds);

        let render_interval = if self.preview {
            PREVIEW_RENDER_INTERVAL_SECONDS
        } else {
            FULL_RENDER_INTERVAL_SECONDS
        };
        if frame.elapsed_seconds - self.last_rendered_seconds < render_interval {
            return false;
        }
        self.last_rendered_seconds = frame.elapsed_seconds;

        let width = self.viewport.width.max(1) as f32;
        let height = self.viewport.height.max(1) as f32;
        let camera = self.camera(width, height);
        let fade = ((frame.elapsed_seconds - self.configuration_started_seconds) / FADE_SECONDS)
            .clamp(0.0, 1.0);

        unsafe {
            glViewport(
                0,
                0,
                self.viewport.width.max(1),
                self.viewport.height.max(1),
            );
            glMatrixMode(GL_PROJECTION);
            glLoadIdentity();
            glOrtho(0.0, f64::from(width), f64::from(height), 0.0, -1.0, 1.0);
            glMatrixMode(GL_MODELVIEW);
            glLoadIdentity();
            glDisable(GL_DEPTH_TEST);
            glEnable(GL_BLEND);
            self.draw_background(width, height, frame.elapsed_seconds);
            self.draw_trails(camera, fade);
            self.draw_bodies(camera, fade);
            self.draw_event(width, height, frame.elapsed_seconds);
            if !self.preview {
                self.draw_sidebar(width, height);
            }
            glDisable(GL_BLEND);
        }
        true
    }

    fn ready_to_handoff(&self, frame: Frame) -> bool {
        frame.elapsed_seconds >= CYCLE_SECONDS
    }

    unsafe fn prepare_present(&mut self, _frame: Frame) {}

    unsafe fn presented(&mut self, _frame: Frame, _succeeded: bool) {}

    unsafe fn deactivate(&mut self) {}
}

#[cfg(test)]
mod tests {
    use super::{
        Body, Random, Triple, Vec2, figure_eight, sample_hierarchical, sample_wide, screen,
    };

    fn approx_zero(value: f64, tolerance: f64) -> bool {
        value.abs() <= tolerance
    }

    fn outer_eccentricity(system: &Triple) -> f64 {
        let first = system.bodies[0];
        let second = system.bodies[1];
        let outer = system.bodies[2];
        let inner_mass = first.mass + second.mass;
        let inner_position = Vec2::new(
            (first.position.x * first.mass + second.position.x * second.mass) / inner_mass,
            (first.position.y * first.mass + second.position.y * second.mass) / inner_mass,
        );
        let inner_velocity = Vec2::new(
            (first.velocity.x * first.mass + second.velocity.x * second.mass) / inner_mass,
            (first.velocity.y * first.mass + second.velocity.y * second.mass) / inner_mass,
        );
        let position = outer.position - inner_position;
        let velocity = outer.velocity - inner_velocity;
        let specific_energy = 0.5 * velocity.length_squared() - 1.0 / position.length();
        let angular_momentum = position.x * velocity.y - position.y * velocity.x;
        (1.0 + 2.0 * specific_energy * angular_momentum * angular_momentum)
            .max(0.0)
            .sqrt()
    }

    #[test]
    fn rng_is_deterministic_and_bounded() {
        let mut first = Random::new(0x1234_5678);
        let mut second = Random::new(0x1234_5678);
        for _ in 0..64 {
            let value = first.unit();
            assert!((0.0..=1.0).contains(&value));
            assert_eq!(value, second.unit());
        }
        assert_ne!(first.next_u32(), Random::new(0x1234_5678).next_u32());
    }

    #[test]
    fn hierarchical_samples_are_centred_and_normalised() {
        let mut random = Random::new(0xA5A5_5A5A);
        for _ in 0..32 {
            let system = sample_hierarchical(&mut random);
            assert!(approx_zero(system.centre_of_mass().length(), 1.0e-9));
            assert!(approx_zero(system.momentum().length(), 1.0e-9));
            assert!(approx_zero(system.total_mass() - 1.0, 1.0e-12));
            for body in system.bodies {
                assert!(body.mass >= 0.13);
            }
            assert!(system.minimum_separation() > 0.1);
            let eccentricity = outer_eccentricity(&system);
            assert!(
                (0.34..=0.49).contains(&eccentricity),
                "outer orbit should avoid an uninteresting near-circle: {eccentricity}"
            );
        }
    }

    #[test]
    fn wide_samples_respect_the_same_invariants() {
        let mut random = Random::new(0x0BAD_F00D);
        for _ in 0..32 {
            let system = sample_wide(&mut random, 0.45, 0.75);
            assert!(approx_zero(system.centre_of_mass().length(), 1.0e-9));
            assert!(approx_zero(system.momentum().length(), 1.0e-9));
            assert!(approx_zero(system.total_mass() - 1.0, 1.0e-12));
        }
    }

    #[test]
    fn screened_hierarchical_samples_stay_bound() {
        let mut random = Random::new(0xCAFE_F00D);
        for _ in 0..4 {
            let system = sample_hierarchical(&mut random);
            let before = system.energy();
            let screened = screen(system, 8.0).expect("hierarchical trial should survive");
            let drift = ((screened.energy() - before) / before.abs().max(1.0e-12)).abs();
            assert!(drift < 1.0e-6);
            assert!(screened.maximum_radius() < super::EJECT_RADIUS);
        }
    }

    #[test]
    fn figure_eight_fallback_is_stable() {
        let mut random = Random::new(0x1357_9BDF);
        let system = figure_eight(&mut random);
        let before = system.energy();
        let screened = screen(system, 12.0).expect("figure-eight should survive");
        let drift = ((screened.energy() - before) / before.abs().max(1.0e-12)).abs();
        assert!(drift < 1.0e-6);
        assert!(screened.maximum_radius() < 1.5);
    }

    #[test]
    #[ignore = "long soak test; run explicitly with --ignored"]
    fn hierarchical_samples_survive_a_full_cycle() {
        let mut random = Random::new(0xDEAD_BEEF);
        for _ in 0..48 {
            let system = sample_hierarchical(&mut random);
            assert!(
                screen(system, 90.0).is_some(),
                "a hierarchical sample should survive one display cycle"
            );
        }
    }

    #[test]
    #[ignore = "long soak test; run explicitly with --ignored"]
    fn seeded_scenes_initialise_without_panicking() {
        for seed in 0..64 {
            let scene = super::ThreeBodyScene::new(false, seed);
            assert!(scene.system.is_finite());
            assert!(scene.system.minimum_separation() > 0.0);
        }
    }

    #[test]
    fn escaping_configurations_are_rejected() {
        let system = Triple {
            bodies: [
                Body {
                    position: Vec2::default(),
                    velocity: Vec2::default(),
                    mass: 0.5,
                },
                Body {
                    position: Vec2::new(0.2, 0.0),
                    velocity: Vec2::new(0.0, 8.0),
                    mass: 0.5,
                },
                Body {
                    position: Vec2::new(3.0, 0.0),
                    velocity: Vec2::default(),
                    mass: 0.000_1,
                },
            ],
        };
        assert!(screen(system, 5.0).is_none());
    }
}
