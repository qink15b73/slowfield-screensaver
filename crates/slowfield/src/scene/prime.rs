use std::f32::consts::TAU;

use windows_sys::Win32::Graphics::OpenGL::*;

use crate::scene::{Frame, Scene, Viewport};

const GROWTH_SECONDS: f32 = 240.0;
const HOLD_SECONDS: f32 = 7.0;
const NEW_POINT_GLOW_SECONDS: f32 = 0.85;
const MIN_ZOOM_RADIUS: f32 = 9.0;
const CANVAS_HALF_EXTENT: f32 = 0.42;
const CURVE_SAMPLE_COUNT: usize = 256;
const CURVE_PANEL_MARGIN: f32 = 24.0;
const FIELD_PANEL_GAP: f32 = 28.0;
const CURVE_INSET: f32 = 11.0;
/// The second panel needs enough vertical room to stay legible. Below this
/// height the original prime-count chart still renders on its own.
const ERROR_PANEL_MIN_HEIGHT: f32 = 480.0;
/// Start the error panel at 10. Büthe's bound has large correction terms near
/// 2; including them would pin the y-scale above its final value for the whole
/// reveal. The first ten natural numbers occupy only a few milliseconds.
const ERROR_CURVE_START: u32 = 10;
const ERROR_BAND_SAMPLES: usize = 48;
const LI_AT_TWO: f32 = 1.045_163_8;

#[derive(Clone, Copy)]
struct Color {
    red: f32,
    green: f32,
    blue: f32,
}

impl Color {
    const fn new(red: f32, green: f32, blue: f32) -> Self {
        Self { red, green, blue }
    }

    fn scaled(self, amount: f32) -> Self {
        Self::new(self.red * amount, self.green * amount, self.blue * amount)
    }

    fn mix(self, other: Self, amount: f32) -> Self {
        Self::new(
            self.red + (other.red - self.red) * amount,
            self.green + (other.green - self.green) * amount,
            self.blue + (other.blue - self.blue) * amount,
        )
    }
}

#[derive(Clone, Copy)]
struct Palette {
    shadow: Color,
    deep: Color,
    body: Color,
    accent: Color,
}

const PALETTES: [Palette; 4] = [
    Palette {
        shadow: Color::new(0.003, 0.006, 0.018),
        deep: Color::new(0.012, 0.036, 0.086),
        body: Color::new(0.08, 0.66, 0.94),
        accent: Color::new(0.96, 0.34, 0.68),
    },
    Palette {
        shadow: Color::new(0.012, 0.004, 0.020),
        deep: Color::new(0.074, 0.016, 0.106),
        body: Color::new(0.68, 0.24, 0.96),
        accent: Color::new(1.00, 0.68, 0.22),
    },
    Palette {
        shadow: Color::new(0.002, 0.014, 0.016),
        deep: Color::new(0.008, 0.080, 0.074),
        body: Color::new(0.12, 0.91, 0.66),
        accent: Color::new(0.84, 0.98, 0.49),
    },
    Palette {
        shadow: Color::new(0.018, 0.007, 0.004),
        deep: Color::new(0.100, 0.026, 0.010),
        body: Color::new(1.00, 0.37, 0.13),
        accent: Color::new(1.00, 0.88, 0.58),
    },
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FieldShape {
    Square,
    Circle,
}

impl FieldShape {
    const fn from_seed(seed: u32) -> Self {
        if seed & 1 == 0 {
            Self::Square
        } else {
            Self::Circle
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct UlamPoint {
    number: u32,
    x: f32,
    y: f32,
    phase: f32,
    energy: f32,
}

/// A prime-count sample is kept separate from the Ulam coordinates so the
/// graph can show the exact step function π(n), not a visual fit to it.
#[derive(Clone, Copy, Debug)]
struct PrimeCountPoint {
    number: u32,
    count: u32,
    /// π(n) - Li(n) immediately after the jump at this prime.
    difference: f32,
}

#[derive(Clone, Copy)]
struct PanelRect {
    left: f32,
    top: f32,
    width: f32,
    height: f32,
}

impl PanelRect {
    fn right(self) -> f32 {
        self.left + self.width
    }

    fn bottom(self) -> f32 {
        self.top + self.height
    }

    fn inset(self, amount: f32) -> Self {
        Self {
            left: self.left + amount,
            top: self.top + amount,
            width: self.width - amount * 2.0,
            height: self.height - amount * 2.0,
        }
    }
}

struct PrimeCountCurve {
    maximum_number: u32,
    exact: Vec<PrimeCountPoint>,
    /// Li(n) for every integer from 2 through maximum_number. Keeping the
    /// running integral indexed by n avoids the large interpolation error a
    /// sparse sample table would have near x = 2.
    integral_at: Vec<f32>,
}

struct PrimeFrame {
    palette: Palette,
    center: (f32, f32),
    scale: f32,
    time: f32,
    lit_number: u32,
    field_radius: f32,
}

/// Prime Field keeps its natural-number reveal rule inside the field. The
/// shared host only supplies monotonic elapsed time and a GL context.
pub struct PrimeScene {
    viewport: Viewport,
    preview: bool,
    scene_started_at: f32,
    scene_index: usize,
    scene_seed: u32,
    shape: FieldShape,
    maximum_side: u32,
    points: Vec<UlamPoint>,
    count_curve: PrimeCountCurve,
}

impl PrimeScene {
    pub fn new(preview: bool) -> Self {
        let mut scene = Self {
            viewport: Viewport {
                width: 1,
                height: 1,
            },
            preview,
            scene_started_at: 0.0,
            scene_index: 0,
            scene_seed: 0x8b34_75c1,
            shape: FieldShape::Square,
            maximum_side: 0,
            points: Vec::new(),
            count_curve: PrimeCountCurve::default(),
        };
        scene.rebuild();
        scene
    }

    fn rebuild(&mut self) {
        const FULL_FIELD_SIDES: [u32; 4] = [251, 301, 351, 401];
        self.maximum_side = if self.preview {
            151
        } else {
            FULL_FIELD_SIDES[self.scene_index % FULL_FIELD_SIDES.len()]
        };
        self.shape =
            FieldShape::from_seed(self.scene_seed ^ (self.scene_index as u32).rotate_left(7));
        self.points = generate_points(self.maximum_side, self.scene_seed);
        self.count_curve =
            generate_prime_count_curve(&self.points, self.maximum_side * self.maximum_side);
    }

    fn advance_scene_if_needed(&mut self, elapsed_seconds: f32) {
        if self.preview || elapsed_seconds - self.scene_started_at < GROWTH_SECONDS + HOLD_SECONDS {
            return;
        }
        self.scene_started_at = elapsed_seconds;
        self.scene_index = (self.scene_index + 1) % PALETTES.len();
        self.scene_seed = self
            .scene_seed
            .wrapping_mul(1_664_525)
            .wrapping_add(1_013_904_223);
        self.rebuild();
    }

    fn revealed_number(&self, scene_seconds: f32) -> f32 {
        let maximum = (self.maximum_side * self.maximum_side) as f32;
        (scene_seconds / GROWTH_SECONDS).clamp(0.0, 1.0) * maximum
    }

    unsafe fn draw_background(&self, palette: Palette, width: f32, height: f32, time: f32) {
        let drift = 0.11 + 0.06 * (time * 0.043).sin();
        unsafe {
            glClearColor(
                palette.shadow.red,
                palette.shadow.green,
                palette.shadow.blue,
                1.0,
            );
            glClear(GL_COLOR_BUFFER_BIT);
            glBegin(GL_QUADS);
            glColor3f(
                palette.shadow.red,
                palette.shadow.green,
                palette.shadow.blue,
            );
            glVertex2f(0.0, 0.0);
            let upper = palette.deep.scaled(0.48 + drift);
            glColor3f(upper.red, upper.green, upper.blue);
            glVertex2f(width, 0.0);
            let lower = palette.deep.scaled(0.23 + drift * 0.45);
            glColor3f(lower.red, lower.green, lower.blue);
            glVertex2f(width, height);
            glColor3f(
                palette.shadow.red,
                palette.shadow.green,
                palette.shadow.blue,
            );
            glVertex2f(0.0, height);
            glEnd();
        }
    }

    unsafe fn draw_bloom(
        &self,
        palette: Palette,
        center: (f32, f32),
        width: f32,
        height: f32,
        time: f32,
    ) {
        let radius = width.max(height) * (0.55 + 0.05 * (time * 0.071).sin());
        let offset = (time * 0.11).sin() * width * 0.06;
        unsafe {
            glBlendFunc(GL_SRC_ALPHA, GL_ONE);
            glBegin(GL_TRIANGLE_FAN);
            let core = palette.body.scaled(0.045);
            glColor4f(core.red, core.green, core.blue, 0.38);
            glVertex2f(center.0 + offset, center.1 - offset * 0.25);
            for index in 0..=48 {
                let angle = TAU * index as f32 / 48.0;
                let edge = palette.deep.scaled(0.12);
                glColor4f(edge.red, edge.green, edge.blue, 0.0);
                glVertex2f(
                    center.0 + offset + angle.cos() * radius,
                    center.1 - offset * 0.25 + angle.sin() * radius,
                );
            }
            glEnd();
        }
    }

    unsafe fn draw_grid(&self, palette: Palette, center: (f32, f32), scale: f32, scene_time: f32) {
        let shade = palette.body.scaled(0.17 + 0.04 * (scene_time * 0.16).sin());
        unsafe {
            glBlendFunc(GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA);
            glLineWidth(1.0);
            glColor4f(shade.red, shade.green, shade.blue, 0.17);
            glBegin(GL_LINES);
            for index in -8..=8 {
                let position = index as f32 / 8.0;
                glVertex2f(center.0 + position * scale, center.1 - scale);
                glVertex2f(center.0 + position * scale, center.1 + scale);
                glVertex2f(center.0 - scale, center.1 + position * scale);
                glVertex2f(center.0 + scale, center.1 + position * scale);
            }
            glEnd();
        }
    }

    unsafe fn draw_orbits(&self, palette: Palette, center: (f32, f32), scale: f32, time: f32) {
        let color = palette.accent.scaled(0.22);
        unsafe {
            glBlendFunc(GL_SRC_ALPHA, GL_ONE);
            glLineWidth(1.0);
            for ring in 1..=3 {
                let radius =
                    scale * (0.17 + ring as f32 * 0.18 + 0.012 * (time * 0.4 + ring as f32).sin());
                glColor4f(color.red, color.green, color.blue, 0.095 / ring as f32);
                glBegin(GL_LINE_STRIP);
                for index in 0..=96 {
                    let theta = TAU * index as f32 / 96.0 - time * 0.045 * ring as f32;
                    glVertex2f(
                        center.0 + theta.cos() * radius,
                        center.1 + theta.sin() * radius,
                    );
                }
                glEnd();
            }
        }
    }

    unsafe fn draw_origin(&self, palette: Palette, center: (f32, f32), scale: f32, time: f32) {
        let glow = palette.accent.scaled(0.55 + 0.25 * (time * 1.7).sin());
        unsafe {
            glBlendFunc(GL_SRC_ALPHA, GL_ONE);
            glPointSize((scale * 2.8).clamp(4.0, 15.0));
            glBegin(GL_POINTS);
            glColor4f(glow.red, glow.green, glow.blue, 0.11);
            glVertex2f(center.0, center.1);
            glEnd();
            glPointSize((scale * 0.75).clamp(1.5, 5.0));
            glBegin(GL_POINTS);
            glColor4f(glow.red, glow.green, glow.blue, 0.85);
            glVertex2f(center.0, center.1);
            glEnd();
        }
    }

    unsafe fn draw_primes(&self, frame: PrimeFrame) {
        let visible_count = self
            .points
            .partition_point(|point| point.number <= frame.lit_number);
        let core_size = (frame.scale * 0.55).clamp(1.0, 5.6);
        let bloom_size = (core_size * 3.3).clamp(3.3, 11.0);
        let numbers_per_second = self.maximum_side * self.maximum_side;
        let numbers_per_second = numbers_per_second as f32 / GROWTH_SECONDS;
        unsafe {
            if bloom_size - core_size > 0.35 {
                glBlendFunc(GL_SRC_ALPHA, GL_ONE);
                glPointSize(bloom_size);
                glBegin(GL_POINTS);
                for point in &self.points[..visible_count] {
                    if self.shape == FieldShape::Circle
                        && point.x * point.x + point.y * point.y
                            > frame.field_radius * frame.field_radius
                    {
                        continue;
                    }
                    let freshness = point_freshness(*point, frame.lit_number, numbers_per_second);
                    let (color, pulse) = point_color(*point, frame.palette, frame.time, freshness);
                    let (x, y) = project((point.x, point.y), frame.center, frame.scale);
                    glColor4f(
                        color.red,
                        color.green,
                        color.blue,
                        0.035 + pulse * 0.075 + freshness * 0.30,
                    );
                    glVertex2f(x, y);
                }
                glEnd();
            }

            glPointSize(core_size);
            glBegin(GL_POINTS);
            for point in &self.points[..visible_count] {
                if self.shape == FieldShape::Circle
                    && point.x * point.x + point.y * point.y
                        > frame.field_radius * frame.field_radius
                {
                    continue;
                }
                let freshness = point_freshness(*point, frame.lit_number, numbers_per_second);
                let (color, pulse) = point_color(*point, frame.palette, frame.time, freshness);
                let (x, y) = project((point.x, point.y), frame.center, frame.scale);
                glColor4f(
                    color.red,
                    color.green,
                    color.blue,
                    0.30 + pulse * 0.55 + freshness * 0.15,
                );
                glVertex2f(x, y);
            }
            glEnd();
        }
    }

    unsafe fn draw_prime_count_curve(&self, width: f32, height: f32, lit_number: u32) {
        let Some((panel, _)) = curve_panels(width, height) else {
            return;
        };
        let graph = panel.inset(CURVE_INSET);
        let graph_left = graph.left;
        let graph_top = graph.top;
        let graph_width = graph.width;
        let graph_height = graph.height;
        let curve = &self.count_curve;
        let cursor = lit_number.min(curve.maximum_number);
        let current_count = curve.exact.partition_point(|point| point.number <= cursor) as f32;
        // Scale to the revealed range. A final-range scale makes the genuine
        // π(n)-Li(n) separation sub-pixel through most of the animation.
        let visible_scale = current_count
            .max(curve.logarithmic_integral_at(cursor))
            .max(2.0)
            * 1.08;
        let project = |number: u32, count: f32| {
            (
                graph_left
                    + (number.saturating_sub(2) as f32 / cursor.saturating_sub(2).max(1) as f32)
                        * graph_width,
                graph_top + graph_height - count / visible_scale * graph_height,
            )
        };
        unsafe {
            draw_curve_panel(panel, (0.30, 0.70, 0.92, 0.28));
            glBlendFunc(GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA);
            glLineWidth(1.0);
            glColor4f(0.30, 0.70, 0.92, 0.28);
            glBegin(GL_LINES);
            for division in 1..4 {
                let y = graph_top + graph_height * division as f32 / 4.0;
                glVertex2f(graph_left, y);
                glVertex2f(graph_left + graph_width, y);
            }
            glEnd();

            // The amber line is the classical logarithmic-integral estimate
            // Li(n), not an adjustable numerical fit. Both curves are
            // evaluated only through the current natural-number frontier. The
            // horizontal axis expands with that frontier, keeping the visible
            // π(n)-Li(n) separation readable during the reveal.
            glBlendFunc(GL_SRC_ALPHA, GL_ONE);
            glLineWidth(2.1);
            glColor4f(1.0, 0.66, 0.28, 0.92);
            glBegin(GL_LINE_STRIP);
            let sample_count = CURVE_SAMPLE_COUNT
                .min(cursor.saturating_sub(1) as usize)
                .max(2);
            for index in 0..sample_count {
                let fraction = index as f32 / (sample_count - 1) as f32;
                let number = 2 + ((cursor - 2) as f32 * fraction) as u32;
                let (x, y) = project(number, curve.logarithmic_integral_at(number));
                glVertex2f(x, y);
            }
            glEnd();

            // π(n) is exactly constant between primes and increases by one at
            // every prime, so it is deliberately drawn as a staircase.
            glLineWidth(1.35);
            glColor4f(0.28, 0.84, 0.98, 0.95);
            glBegin(GL_LINE_STRIP);
            let mut previous_count = 0.0;
            let (x, y) = project(2, previous_count);
            glVertex2f(x, y);
            for point in &curve.exact {
                if point.number > cursor {
                    break;
                }
                let (before_x, before_y) = project(point.number, previous_count);
                glVertex2f(before_x, before_y);
                let (_, after_y) = project(point.number, point.count as f32);
                glVertex2f(before_x, after_y);
                previous_count = point.count as f32;
            }
            let (end_x, end_y) = project(cursor, previous_count);
            glVertex2f(end_x, end_y);
            glEnd();
        }
    }

    unsafe fn draw_prime_error_curve(&self, width: f32, height: f32, lit_number: u32) {
        if height < ERROR_PANEL_MIN_HEIGHT {
            return;
        }
        let Some((_, panel)) = curve_panels(width, height) else {
            return;
        };
        let curve = &self.count_curve;
        let cursor = lit_number.min(curve.maximum_number);
        if cursor <= ERROR_CURVE_START {
            return;
        }
        let graph = panel.inset(CURVE_INSET);
        let start = ERROR_CURVE_START;
        let span = (cursor - start) as f32;

        // The displayed y-range must cover every sampled envelope value, not
        // only the current frontier, or the early part of the band clips.
        let mut maximum_bound = 0.0_f32;
        for index in 0..=ERROR_BAND_SAMPLES {
            let fraction = index as f32 / ERROR_BAND_SAMPLES as f32;
            let number = start as f32 + span * fraction;
            maximum_bound = maximum_bound.max(prime_error_bound(number));
        }
        let upper_value = LI_AT_TWO * 1.02;
        let lower_value = LI_AT_TWO - maximum_bound * 1.06;
        let value_span = (upper_value - lower_value).max(1.0);
        let project = |number: f32, value: f32| {
            (
                graph.left + (number - start as f32) / span * graph.width,
                graph.top + (upper_value - value) / value_span * graph.height,
            )
        };

        unsafe {
            draw_curve_panel(panel, (0.96, 0.38, 0.68, 0.24));

            // Büthe's explicit bound for the un-offset logarithmic integral is
            // 0 < li(n) - π(n) <= B(n) on 2 <= n <= 10^19, with
            // B(n) = (sqrt(n)/log n)(1.95 + 3.9/log n + 19.5/log² n).
            // This chart uses Li(n) = li(n) - li(2), so the same statement is
            // li(2) - B(n) <= π(n) - Li(n) < li(2). The shaded strip is that
            // one-sided envelope: a proven upper bound, not a fitted error.
            glBlendFunc(GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA);
            glColor4f(0.96, 0.38, 0.68, 0.13);
            glBegin(GL_TRIANGLE_STRIP);
            for index in 0..=ERROR_BAND_SAMPLES {
                let fraction = index as f32 / ERROR_BAND_SAMPLES as f32;
                let number = start as f32 + span * fraction;
                let lower = LI_AT_TWO - prime_error_bound(number);
                let (x, y_upper) = project(number, LI_AT_TWO);
                glVertex2f(x, y_upper);
                let (_, y_lower) = project(number, lower);
                glVertex2f(x, y_lower);
            }
            glEnd();

            glBlendFunc(GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA);
            glLineWidth(1.0);
            glColor4f(0.96, 0.38, 0.68, 0.30);
            glBegin(GL_LINE_STRIP);
            for index in 0..=ERROR_BAND_SAMPLES {
                let fraction = index as f32 / ERROR_BAND_SAMPLES as f32;
                let number = start as f32 + span * fraction;
                let lower = LI_AT_TWO - prime_error_bound(number);
                let (x, y) = project(number, lower);
                glVertex2f(x, y);
            }
            glEnd();

            glBlendFunc(GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA);
            glLineWidth(1.0);
            glColor4f(0.30, 0.70, 0.92, 0.22);
            glBegin(GL_LINES);
            let (zero_left, zero_y) = project(start as f32, 0.0);
            let (zero_right, _) = project(cursor as f32, 0.0);
            glVertex2f(zero_left, zero_y);
            glVertex2f(zero_right, zero_y);
            glEnd();

            // π(n) is constant between primes, so the signed error falls
            // smoothly as Li(n) grows and jumps up by one at each prime. The
            // staircase is drawn from the exact prime list rather than sampled.
            glBlendFunc(GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA);
            glLineWidth(1.6);
            glColor4f(0.98, 0.46, 0.72, 0.94);
            glBegin(GL_LINE_STRIP);
            let mut started = false;
            for point in &curve.exact {
                if point.number < start {
                    continue;
                }
                if point.number > cursor {
                    break;
                }
                let (before_x, before_y) = project(point.number as f32, point.difference - 1.0);
                glVertex2f(before_x, before_y);
                let (after_x, after_y) = project(point.number as f32, point.difference);
                glVertex2f(after_x, after_y);
                started = true;
            }
            if started {
                let visible = curve.exact.partition_point(|point| point.number <= cursor);
                let last = curve.exact[visible - 1];
                let end_value = last.count as f32 - curve.logarithmic_integral_at(cursor);
                let (x, y) = project(cursor as f32, end_value);
                glVertex2f(x, y);
            }
            glEnd();
        }
    }
}

impl Default for PrimeCountCurve {
    fn default() -> Self {
        Self {
            maximum_number: 2,
            exact: Vec::new(),
            integral_at: Vec::new(),
        }
    }
}

impl PrimeCountCurve {
    fn logarithmic_integral_at(&self, number: u32) -> f32 {
        self.integral_at
            .get(number as usize)
            .copied()
            .or_else(|| self.integral_at.last().copied())
            .unwrap_or(0.0)
    }
}

impl Scene for PrimeScene {
    unsafe fn activate(&mut self) -> Result<(), String> {
        Ok(())
    }

    fn resize(&mut self, viewport: Viewport) {
        self.viewport = viewport;
    }

    unsafe fn render(&mut self, frame: Frame) -> bool {
        self.advance_scene_if_needed(frame.elapsed_seconds);
        let scene_time = frame.elapsed_seconds - self.scene_started_at;
        let palette = PALETTES[self.scene_index % PALETTES.len()];
        let width = self.viewport.width as f32;
        let height = self.viewport.height as f32;
        let layout = prime_layout(width, height);
        let center = layout.center;
        let revealed_number = self.revealed_number(scene_time);
        let lit_number = (revealed_number.floor() as u32).max(2);
        // A side of sqrt(n) contains n natural numbers. The half-extent is
        // sqrt(n)/2, so scale is exactly proportional to 1/sqrt(n). The
        // rendering does not depend on the count of primes and never clamps to
        // an integer ring, avoiding visible per-ring zoom steps.
        let canvas_radius = layout.canvas_radius;
        let field_radius = (revealed_number.sqrt() * 0.5).max(1.0);
        let scale = canvas_radius / field_radius.max(MIN_ZOOM_RADIUS);
        unsafe {
            glViewport(0, 0, self.viewport.width, self.viewport.height);
            glMatrixMode(GL_PROJECTION);
            glLoadIdentity();
            glOrtho(0.0, width as f64, height as f64, 0.0, -1.0, 1.0);
            glMatrixMode(GL_MODELVIEW);
            glLoadIdentity();
            glDisable(GL_BLEND);
            self.draw_background(palette, width, height, frame.elapsed_seconds);
            glEnable(GL_BLEND);
            self.draw_bloom(palette, center, width, height, frame.elapsed_seconds);
            self.draw_grid(palette, center, canvas_radius, scene_time);
            self.draw_orbits(palette, center, canvas_radius, frame.elapsed_seconds);
            self.draw_origin(palette, center, scale, frame.elapsed_seconds);
            self.draw_primes(PrimeFrame {
                palette,
                center,
                scale,
                time: frame.elapsed_seconds,
                lit_number,
                field_radius,
            });
            self.draw_prime_count_curve(width, height, lit_number);
            self.draw_prime_error_curve(width, height, lit_number);
            glDisable(GL_BLEND);
        }
        true
    }

    fn ready_to_handoff(&self, frame: Frame) -> bool {
        !self.preview
            && frame.elapsed_seconds - self.scene_started_at >= GROWTH_SECONDS + HOLD_SECONDS
    }

    unsafe fn prepare_present(&mut self, _frame: Frame) {}

    unsafe fn presented(&mut self, _frame: Frame, _succeeded: bool) {}

    unsafe fn deactivate(&mut self) {}
}

fn generate_prime_count_curve(points: &[UlamPoint], maximum_number: u32) -> PrimeCountCurve {
    let mut integral_at = vec![0.0_f32; maximum_number as usize + 1];
    let mut integral = LI_AT_TWO;
    for number in 2..=maximum_number {
        integral_at[number as usize] = integral;
        if number < maximum_number {
            let left = number as f32;
            let right = (number + 1) as f32;
            // Trapezoidal integration of 1/log x from 2 to n approximates the
            // offset logarithmic integral Li(n) without its singularity at 1.
            integral += 0.5 * (1.0 / left.ln() + 1.0 / right.ln());
        }
    }

    let mut exact = Vec::with_capacity(points.len());
    for (index, point) in points.iter().enumerate() {
        let count = (index + 1) as u32;
        let estimate = integral_at
            .get(point.number as usize)
            .copied()
            .unwrap_or(0.0);
        exact.push(PrimeCountPoint {
            number: point.number,
            count,
            difference: count as f32 - estimate,
        });
    }

    PrimeCountCurve {
        maximum_number,
        exact,
        integral_at,
    }
}

/// Büthe's explicit bound for the un-offset logarithmic integral:
/// 0 < li(n) - π(n) <= (sqrt(n)/log n)(1.95 + 3.9/log n + 19.5/log² n)
/// for 2 <= n <= 10^19. The scene stays far below that upper limit.
fn prime_error_bound(number: f32) -> f32 {
    let log = number.ln();
    (number.sqrt() / log) * (1.95 + 3.9 / log + 19.5 / (log * log))
}

#[derive(Clone, Copy)]
struct PrimeLayout {
    center: (f32, f32),
    canvas_radius: f32,
}

/// Prime Field uses two columns: the charts stay on the left and the spiral is
/// centred in the remaining right area. The canvas radius shrinks on narrow
/// windows so the grid and the full spiral never reach the panels.
fn prime_layout(width: f32, height: f32) -> PrimeLayout {
    let panel_right = curve_panels(width, height)
        .map(|(count, _)| count.right())
        .unwrap_or(0.0);
    let right_edge = width - CURVE_PANEL_MARGIN;
    let (center_x, available_half_width) = if panel_right > 0.0 {
        let left_edge = panel_right + FIELD_PANEL_GAP;
        (
            (left_edge + right_edge) * 0.5,
            ((right_edge - left_edge) * 0.5).max(1.0),
        )
    } else {
        (width * 0.5, (width * 0.5).max(1.0))
    };
    PrimeLayout {
        center: (center_x, height * 0.5),
        canvas_radius: (width.min(height) * CANVAS_HALF_EXTENT).min(available_half_width),
    }
}

fn curve_panels(width: f32, height: f32) -> Option<(PanelRect, PanelRect)> {
    if width < 640.0 || height < 400.0 {
        return None;
    }
    let panel_width = (width * 0.285).clamp(250.0, 380.0);
    let panel_height = (height * 0.205).clamp(116.0, 172.0);
    let gap = (height * 0.014).clamp(7.0, 14.0);
    let count_top = height - panel_height - CURVE_PANEL_MARGIN;
    let error_top = count_top - panel_height - gap;
    Some((
        PanelRect {
            left: CURVE_PANEL_MARGIN,
            top: count_top,
            width: panel_width,
            height: panel_height,
        },
        PanelRect {
            left: CURVE_PANEL_MARGIN,
            top: error_top,
            width: panel_width,
            height: panel_height,
        },
    ))
}

unsafe fn draw_curve_panel(panel: PanelRect, border: (f32, f32, f32, f32)) {
    unsafe {
        glBlendFunc(GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA);
        glColor4f(0.004, 0.016, 0.038, 0.86);
        glBegin(GL_QUADS);
        glVertex2f(panel.left, panel.top);
        glVertex2f(panel.right(), panel.top);
        glVertex2f(panel.right(), panel.bottom());
        glVertex2f(panel.left, panel.bottom());
        glEnd();

        glLineWidth(1.0);
        glColor4f(border.0, border.1, border.2, border.3);
        glBegin(GL_LINE_LOOP);
        glVertex2f(panel.left, panel.top);
        glVertex2f(panel.right(), panel.top);
        glVertex2f(panel.right(), panel.bottom());
        glVertex2f(panel.left, panel.bottom());
        glEnd();
    }
}

fn project(point: (f32, f32), center: (f32, f32), scale: f32) -> (f32, f32) {
    (center.0 + point.0 * scale, center.1 + point.1 * scale)
}

fn point_freshness(point: UlamPoint, lit_number: u32, numbers_per_second: f32) -> f32 {
    let age_in_numbers = lit_number.saturating_sub(point.number) as f32;
    (1.0 - age_in_numbers / (numbers_per_second * NEW_POINT_GLOW_SECONDS)).clamp(0.0, 1.0)
}

fn point_color(point: UlamPoint, palette: Palette, time: f32, freshness: f32) -> (Color, f32) {
    let wave = 0.5 + 0.5 * (point.phase * TAU * 2.0 - time * 0.72).sin();
    let ripple = 0.5 + 0.5 * (point.phase * TAU * 9.0 + time * 1.17).sin();
    let color = palette
        .body
        .mix(palette.accent, wave * 0.76)
        .scaled(point.energy * (0.62 + ripple * 0.48) * (1.0 + freshness * 1.15));
    (color, ripple)
}

fn generate_points(side: u32, seed: u32) -> Vec<UlamPoint> {
    let side = side.clamp(3, 801) | 1;
    let largest = side * side;
    let mut prime = vec![true; (largest + 1) as usize];
    prime[0] = false;
    prime[1] = false;
    let mut divisor = 2_u32;
    while divisor * divisor <= largest {
        if prime[divisor as usize] {
            let mut multiple = divisor * divisor;
            while multiple <= largest {
                prime[multiple as usize] = false;
                multiple += divisor;
            }
        }
        divisor += 1;
    }
    let mut points = Vec::with_capacity((largest as f32 / (largest as f32).ln()) as usize);
    for number in 2..=largest {
        if !prime[number as usize] {
            continue;
        }
        let (x, y) = spiral_coordinate(number);
        let hash = mix_bits(number ^ seed.rotate_left(11));
        let phase = hash as f32 * (1.0 / u32::MAX as f32);
        let normalized_age = number as f32 / largest as f32;
        points.push(UlamPoint {
            number,
            x: x as f32,
            y: y as f32,
            phase,
            energy: 0.42 + 0.58 * (1.0 - normalized_age).powf(0.22),
        });
    }
    points
}

fn spiral_coordinate(number: u32) -> (i32, i32) {
    if number <= 1 {
        return (0, 0);
    }
    let layer = (((number as f64).sqrt() - 1.0) * 0.5).ceil() as i32;
    let odd_side = layer * 2 + 1;
    let corner = odd_side * odd_side;
    let distance = corner - number as i32;
    let side = layer * 2;
    if distance < side {
        (layer - distance, -layer)
    } else if distance < side * 2 {
        (-layer, -layer + (distance - side))
    } else if distance < side * 3 {
        (-layer + (distance - side * 2), layer)
    } else {
        (layer, layer - (distance - side * 3))
    }
}

fn mix_bits(mut value: u32) -> u32 {
    value ^= value >> 16;
    value = value.wrapping_mul(0x7feb_352d);
    value ^= value >> 15;
    value = value.wrapping_mul(0x846c_a68b);
    value ^ (value >> 16)
}

#[cfg(test)]
mod tests {
    use super::{
        CURVE_PANEL_MARGIN, FIELD_PANEL_GAP, FieldShape, GROWTH_SECONDS, LI_AT_TWO, PrimeScene,
        curve_panels, generate_points, generate_prime_count_curve, prime_error_bound, prime_layout,
        spiral_coordinate,
    };

    #[test]
    fn first_spiral_turn_has_the_expected_coordinates() {
        let expected = [
            (0, 0),
            (1, 0),
            (1, 1),
            (0, 1),
            (-1, 1),
            (-1, 0),
            (-1, -1),
            (0, -1),
            (1, -1),
        ];
        for (number, coordinate) in (1..=9).zip(expected) {
            assert_eq!(spiral_coordinate(number), coordinate);
        }
    }

    #[test]
    fn sieve_keeps_the_nine_primes_through_twenty_five() {
        assert_eq!(generate_points(5, 7).len(), 9);
    }

    #[test]
    fn even_requested_side_becomes_an_odd_square() {
        assert_eq!(generate_points(4, 7).len(), 9);
    }

    #[test]
    fn reveal_cursor_advances_with_natural_numbers_not_prime_count() {
        let scene = PrimeScene::new(false);
        assert_eq!(
            scene.revealed_number(GROWTH_SECONDS * 0.25),
            251.0_f32.powi(2) * 0.25
        );
    }

    #[test]
    fn seeded_scene_shape_is_repeatable() {
        assert_eq!(FieldShape::from_seed(10), FieldShape::Square);
        assert_eq!(FieldShape::from_seed(11), FieldShape::Circle);
    }

    #[test]
    fn prime_count_curve_uses_the_exact_prime_counting_staircase() {
        let points = generate_points(5, 7);
        let curve = generate_prime_count_curve(&points, 25);
        assert_eq!(curve.exact.len(), 9);
        assert_eq!(curve.exact[0].number, 2);
        assert_eq!(curve.exact[0].count, 1);
        assert_eq!(curve.exact.last().map(|point| point.count), Some(9));
        assert_eq!(curve.integral_at.len(), 26);
        assert!(curve.logarithmic_integral_at(25) > 9.0);
    }

    #[test]
    fn field_layout_keeps_the_spiral_clear_of_the_charts() {
        for (width, height) in [(640.0, 400.0), (960.0, 580.0), (1920.0, 1080.0)] {
            let layout = prime_layout(width, height);
            let (count_panel, _) = curve_panels(width, height).unwrap();
            assert!(
                layout.center.0 - layout.canvas_radius
                    >= count_panel.right() + FIELD_PANEL_GAP - 0.01
            );
            assert!(layout.center.0 + layout.canvas_radius <= width - CURVE_PANEL_MARGIN + 0.01);
        }
    }

    #[test]
    fn signed_error_starts_at_one_minus_li_at_two() {
        let points = generate_points(5, 7);
        let curve = generate_prime_count_curve(&points, 25);
        let first = curve.exact[0];
        assert_eq!(first.number, 2);
        assert!((first.difference - (1.0 - LI_AT_TWO)).abs() < 1.0e-5);
    }

    #[test]
    fn signed_error_is_negative_and_stays_inside_buthe_envelope() {
        let points = generate_points(401, 7);
        let curve = generate_prime_count_curve(&points, 401 * 401);
        assert!(curve.exact.len() > 100);
        for point in &curve.exact {
            let bound = prime_error_bound(point.number as f32);
            assert!(
                point.difference <= LI_AT_TWO + 1.0e-4,
                "unexpected positive error at {}: {}",
                point.number,
                point.difference
            );
            assert!(
                point.difference >= LI_AT_TWO - bound - 1.0e-4,
                "Büthe envelope exceeded at {}: {} < {}",
                point.number,
                point.difference,
                LI_AT_TWO - bound
            );
        }
        assert!(curve.exact.last().unwrap().difference < 0.0);
    }
}
