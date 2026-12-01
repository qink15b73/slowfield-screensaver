//! A polar plot of the Riemann zeta function along its critical line.
//!
//! The scene maps `s(t) = 1/2 + it` to `ζ(s(t))` in the main output complex
//! plane. Its trajectory passes through the origin at known non-trivial zeros.

use std::f64::consts::PI;

use windows_sys::Win32::Graphics::OpenGL::*;

use crate::scene::{Frame, Scene, Viewport};

const CYCLE_SECONDS: f32 = 140.0;
const CRITICAL_REAL_PART: f64 = 0.5;
const MAXIMUM_IMAGINARY_PART: f64 = 70.0;
const PATH_SAMPLE_COUNT: usize = 1_920;
const MAIN_MARGIN: f32 = 26.0;
const OUTPUT_VISIBLE_RADIUS: f64 = 4.0;

const KNOWN_ZERO_ORDINATES: [f64; 17] = [
    14.134_725_141_735,
    21.022_039_638_772,
    25.010_857_580_146,
    30.424_876_125_860,
    32.935_061_587_739,
    37.586_178_158_826,
    40.918_719_012_147,
    43.327_073_280_915,
    48.005_150_881_167,
    49.773_832_477_672,
    52.970_321_477_714,
    56.446_247_697_063,
    59.347_044_002_602,
    60.831_778_524_610,
    65.112_544_048_082,
    67.079_810_529_494,
    69.546_401_711_174,
];

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Complex {
    real: f64,
    imaginary: f64,
}

impl Complex {
    const fn new(real: f64, imaginary: f64) -> Self {
        Self { real, imaginary }
    }

    fn magnitude_squared(self) -> f64 {
        self.real
            .mul_add(self.real, self.imaginary * self.imaginary)
    }

    fn magnitude(self) -> f64 {
        self.magnitude_squared().sqrt()
    }

    fn argument(self) -> f64 {
        self.imaginary.atan2(self.real)
    }

    fn reciprocal(self) -> Self {
        let denominator = self.magnitude_squared();
        Self::new(self.real / denominator, -self.imaginary / denominator)
    }

    fn exp(self) -> Self {
        let scale = self.real.exp();
        Self::new(scale * self.imaginary.cos(), scale * self.imaginary.sin())
    }

    fn log(self) -> Self {
        Self::new(self.magnitude().ln(), self.argument())
    }

    fn sin(self) -> Self {
        Self::new(
            self.real.sin() * self.imaginary.cosh(),
            self.real.cos() * self.imaginary.sinh(),
        )
    }

    fn pow_real(base: f64, exponent: Self) -> Self {
        (exponent * base.ln()).exp()
    }
}

impl std::ops::Add for Complex {
    type Output = Self;

    fn add(self, other: Self) -> Self {
        Self::new(self.real + other.real, self.imaginary + other.imaginary)
    }
}

impl std::ops::Sub for Complex {
    type Output = Self;

    fn sub(self, other: Self) -> Self {
        Self::new(self.real - other.real, self.imaginary - other.imaginary)
    }
}

impl std::ops::Mul for Complex {
    type Output = Self;

    fn mul(self, other: Self) -> Self {
        Self::new(
            self.real
                .mul_add(other.real, -self.imaginary * other.imaginary),
            self.real
                .mul_add(other.imaginary, self.imaginary * other.real),
        )
    }
}

impl std::ops::Mul<f64> for Complex {
    type Output = Self;

    fn mul(self, scalar: f64) -> Self {
        Self::new(self.real * scalar, self.imaginary * scalar)
    }
}

impl std::ops::Div for Complex {
    type Output = Self;

    fn div(self, other: Self) -> Self {
        let reciprocal = other.reciprocal();
        Self::new(
            self.real
                .mul_add(reciprocal.real, -self.imaginary * reciprocal.imaginary),
            self.real
                .mul_add(reciprocal.imaginary, self.imaginary * reciprocal.real),
        )
    }
}

#[derive(Clone, Copy)]
struct ZetaSample {
    imaginary_parameter: f64,
    output: Complex,
}

#[derive(Clone, Copy)]
struct Rect {
    left: f32,
    top: f32,
    width: f32,
    height: f32,
}

impl Rect {
    fn right(self) -> f32 {
        self.left + self.width
    }

    fn bottom(self) -> f32 {
        self.top + self.height
    }

    fn center(self) -> (f32, f32) {
        (self.left + self.width * 0.5, self.top + self.height * 0.5)
    }
}

/// A slow complex-curve scene. It deliberately renders an analytic continuation
/// of ζ(s), not a divergent Dirichlet series outside Re(s) > 1.
pub struct ZetaScene {
    viewport: Viewport,
    samples: Vec<ZetaSample>,
    last_elapsed_seconds: f32,
}

impl ZetaScene {
    pub fn new(_preview: bool) -> Self {
        Self {
            viewport: Viewport {
                width: 1,
                height: 1,
            },
            samples: build_path_samples(),
            last_elapsed_seconds: -1.0,
        }
    }

    fn output_rect(&self) -> Rect {
        let width = self.viewport.width.max(1) as f32;
        let height = self.viewport.height.max(1) as f32;
        let margin = MAIN_MARGIN.min(width.min(height) * 0.06);
        Rect {
            left: margin,
            top: margin,
            width: (width - margin * 2.0).max(1.0),
            height: (height - margin * 2.0).max(1.0),
        }
    }

    fn current_imaginary_parameter(&self, elapsed_seconds: f32) -> f64 {
        let phase = (elapsed_seconds.rem_euclid(CYCLE_SECONDS) / CYCLE_SECONDS) as f64;
        MAXIMUM_IMAGINARY_PART * phase
    }

    unsafe fn draw_background(&self, width: f32, height: f32, time: f32) {
        let pulse = 0.04 + 0.018 * (time * 0.17).sin();
        unsafe {
            glClearColor(0.002, 0.004, 0.014, 1.0);
            glClear(GL_COLOR_BUFFER_BIT);
            glBegin(GL_QUADS);
            glColor3f(0.002, 0.004, 0.014);
            glVertex2f(0.0, 0.0);
            glColor3f(0.008 + pulse * 0.22, 0.014, 0.045 + pulse);
            glVertex2f(width, 0.0);
            glColor3f(0.003, 0.010, 0.030 + pulse * 0.35);
            glVertex2f(width, height);
            glColor3f(0.001, 0.003, 0.010);
            glVertex2f(0.0, height);
            glEnd();
        }
    }

    unsafe fn draw_panel(rect: Rect) {
        unsafe {
            glBlendFunc(GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA);
            glColor4f(0.004, 0.012, 0.034, 0.78);
            glBegin(GL_QUADS);
            glVertex2f(rect.left, rect.top);
            glVertex2f(rect.right(), rect.top);
            glVertex2f(rect.right(), rect.bottom());
            glVertex2f(rect.left, rect.bottom());
            glEnd();
        }
    }

    unsafe fn draw_output_plane(&self, rect: Rect, current_imaginary: f64) {
        let (center_x, center_y) = rect.center();
        let radius = rect.width.min(rect.height) * 0.455;
        let visible_count = self
            .samples
            .partition_point(|sample| sample.imaginary_parameter <= current_imaginary);
        let current = critical_line_input(current_imaginary);
        let current_value = value_on_critical_line(current_imaginary, current);
        unsafe {
            Self::draw_panel(rect);
            glBlendFunc(GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA);
            draw_output_axes(center_x, center_y, radius);
            glBlendFunc(GL_SRC_ALPHA, GL_ONE);
            glLineWidth(7.0);
            glBegin(GL_LINE_STRIP);
            for (index, sample) in self.samples[..visible_count].iter().enumerate() {
                let (x, y) = map_zeta_output(sample.output, center_x, center_y, radius);
                let amount = index as f32 / visible_count.max(1) as f32;
                glColor4f(
                    0.18 + amount * 0.38,
                    0.18 + amount * 0.64,
                    0.62 + amount * 0.35,
                    0.06,
                );
                glVertex2f(x, y);
            }
            glEnd();

            glLineWidth(2.25);
            glBegin(GL_LINE_STRIP);
            for (index, sample) in self.samples[..visible_count].iter().enumerate() {
                let (x, y) = map_zeta_output(sample.output, center_x, center_y, radius);
                let amount = index as f32 / visible_count.max(1) as f32;
                let (red, green, blue) = output_colour(sample.output.argument() as f32, amount);
                glColor4f(red, green, blue, 0.86);
                glVertex2f(x, y);
            }
            let (current_x, current_y) = map_zeta_output(current_value, center_x, center_y, radius);
            let (red, green, blue) = output_colour(current_value.argument() as f32, 1.0);
            glColor4f(red, green, blue, 1.0);
            glVertex2f(current_x, current_y);
            glEnd();

            let nearest_zero_distance = nontrivial_zero_distance(current_imaginary);
            let flare = (-(nearest_zero_distance * nearest_zero_distance) / 0.06).exp() as f32;
            emit_radial_glow(
                center_x,
                center_y,
                (10.0 + flare * 68.0).min(radius * 0.8),
                1.0,
                0.70,
                0.25,
                0.10 + flare * 0.34,
            );
            glPointSize((3.5 + flare * 12.0).min(radius * 0.22));
            glBegin(GL_POINTS);
            glColor4f(1.0, 0.90, 0.48, 0.88);
            glVertex2f(center_x, center_y);
            glEnd();

            glPointSize(8.0 + flare * 7.0);
            glBegin(GL_POINTS);
            glColor4f(red, green, blue, 1.0);
            glVertex2f(current_x, current_y);
            glEnd();
        }
    }
}

unsafe fn emit_radial_glow(
    center_x: f32,
    center_y: f32,
    radius: f32,
    red: f32,
    green: f32,
    blue: f32,
    alpha: f32,
) {
    const SEGMENTS: usize = 40;
    unsafe {
        glBegin(GL_TRIANGLE_FAN);
        glColor4f(red, green, blue, alpha);
        glVertex2f(center_x, center_y);
        for index in 0..=SEGMENTS {
            let angle = std::f32::consts::TAU * index as f32 / SEGMENTS as f32;
            glColor4f(red, green, blue, 0.0);
            glVertex2f(
                center_x + angle.cos() * radius,
                center_y + angle.sin() * radius,
            );
        }
        glEnd();
    }
}

unsafe fn draw_output_axes(center_x: f32, center_y: f32, radius: f32) {
    let scale = radius / OUTPUT_VISIBLE_RADIUS as f32;
    unsafe {
        glLineWidth(1.35);
        glColor4f(0.36, 0.78, 1.0, 0.32);
        glBegin(GL_LINES);
        glVertex2f(center_x - radius, center_y);
        glVertex2f(center_x + radius, center_y);
        glVertex2f(center_x, center_y - radius);
        glVertex2f(center_x, center_y + radius);
        glEnd();

        glLineWidth(1.0);
        glColor4f(0.36, 0.78, 1.0, 0.28);
        glBegin(GL_LINES);
        for value in -4..=4 {
            if value == 0 {
                continue;
            }
            let offset = value as f32 * scale;
            glVertex2f(center_x + offset, center_y - 4.0);
            glVertex2f(center_x + offset, center_y + 4.0);
            glVertex2f(center_x - 4.0, center_y - offset);
            glVertex2f(center_x + 4.0, center_y - offset);
        }
        glEnd();

        glColor4f(0.56, 0.83, 1.0, 0.70);
        for value in -4..=4 {
            if value == 0 {
                continue;
            }
            let offset = value as f32 * scale;
            draw_vector_text(
                &value.to_string(),
                center_x + offset - 4.0,
                center_y + 9.0,
                1.6,
            );
            draw_vector_text(
                &value.to_string(),
                center_x - 20.0,
                center_y - offset - 4.0,
                1.6,
            );
        }
        draw_vector_text("RE(ZETA(S))", center_x + radius + 10.0, center_y + 8.0, 1.6);
        draw_vector_text("IM(ZETA(S))", center_x + 8.0, center_y - radius - 16.0, 1.6);
    }
}

unsafe fn draw_vector_text(text: &str, left: f32, top: f32, scale: f32) {
    const GLYPH_WIDTH: usize = 3;
    let advance = scale * (GLYPH_WIDTH as f32 + 1.0);
    unsafe {
        glBegin(GL_QUADS);
        for (character_index, character) in text.chars().enumerate() {
            let rows = vector_glyph(character);
            let glyph_left = left + character_index as f32 * advance;
            for (row_index, row) in rows.into_iter().enumerate() {
                for column_index in 0..GLYPH_WIDTH {
                    if row & (1 << (GLYPH_WIDTH - column_index - 1)) == 0 {
                        continue;
                    }
                    let x = glyph_left + column_index as f32 * scale;
                    let y = top + row_index as f32 * scale;
                    glVertex2f(x, y);
                    glVertex2f(x + scale, y);
                    glVertex2f(x + scale, y + scale);
                    glVertex2f(x, y + scale);
                }
            }
        }
        glEnd();
    }
}

fn vector_glyph(character: char) -> [u8; 5] {
    match character.to_ascii_uppercase() {
        '0' => [0b111, 0b101, 0b101, 0b101, 0b111],
        '1' => [0b010, 0b110, 0b010, 0b010, 0b111],
        '2' => [0b110, 0b001, 0b111, 0b100, 0b111],
        '3' => [0b110, 0b001, 0b111, 0b001, 0b110],
        '4' => [0b101, 0b101, 0b111, 0b001, 0b001],
        '-' => [0b000, 0b000, 0b111, 0b000, 0b000],
        '(' => [0b001, 0b010, 0b010, 0b010, 0b001],
        ')' => [0b100, 0b010, 0b010, 0b010, 0b100],
        'A' => [0b010, 0b101, 0b111, 0b101, 0b101],
        'E' => [0b111, 0b100, 0b110, 0b100, 0b111],
        'I' => [0b111, 0b010, 0b010, 0b010, 0b111],
        'M' => [0b101, 0b111, 0b111, 0b101, 0b101],
        'R' => [0b110, 0b101, 0b110, 0b101, 0b101],
        'S' => [0b011, 0b100, 0b010, 0b001, 0b110],
        'T' => [0b111, 0b010, 0b010, 0b010, 0b010],
        'Z' => [0b111, 0b001, 0b010, 0b100, 0b111],
        _ => [0; 5],
    }
}

impl Scene for ZetaScene {
    unsafe fn activate(&mut self) -> Result<(), String> {
        Ok(())
    }

    fn resize(&mut self, viewport: Viewport) {
        self.viewport = viewport;
    }

    unsafe fn render(&mut self, frame: Frame) -> bool {
        if frame.elapsed_seconds - self.last_elapsed_seconds < 1.0 / 45.0 {
            return false;
        }
        self.last_elapsed_seconds = frame.elapsed_seconds;
        let width = self.viewport.width.max(1) as f32;
        let height = self.viewport.height.max(1) as f32;
        let output = self.output_rect();
        let current_imaginary = self.current_imaginary_parameter(frame.elapsed_seconds);
        unsafe {
            glViewport(
                0,
                0,
                self.viewport.width.max(1),
                self.viewport.height.max(1),
            );
            glMatrixMode(GL_PROJECTION);
            glLoadIdentity();
            glOrtho(0.0, width as f64, height as f64, 0.0, -1.0, 1.0);
            glMatrixMode(GL_MODELVIEW);
            glLoadIdentity();
            glDisable(GL_DEPTH_TEST);
            glEnable(GL_BLEND);
            self.draw_background(width, height, frame.elapsed_seconds);
            self.draw_output_plane(output, current_imaginary);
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

fn build_path_samples() -> Vec<ZetaSample> {
    let mut parameters = (0..=PATH_SAMPLE_COUNT)
        .map(|index| MAXIMUM_IMAGINARY_PART * index as f64 / PATH_SAMPLE_COUNT as f64)
        .collect::<Vec<_>>();
    parameters.extend(KNOWN_ZERO_ORDINATES);
    parameters.sort_by(|left, right| left.total_cmp(right));
    parameters.dedup_by(|left, right| (*left - *right).abs() < 1.0e-10);
    parameters
        .into_iter()
        .map(|imaginary_parameter| {
            let input = critical_line_input(imaginary_parameter);
            ZetaSample {
                imaginary_parameter,
                output: value_on_critical_line(imaginary_parameter, input),
            }
        })
        .collect()
}

fn critical_line_input(imaginary_parameter: f64) -> Complex {
    Complex::new(CRITICAL_REAL_PART, imaginary_parameter)
}

fn map_zeta_output(value: Complex, center_x: f32, center_y: f32, radius: f32) -> (f32, f32) {
    let scale = radius / OUTPUT_VISIBLE_RADIUS as f32;
    (
        center_x + value.real as f32 * scale,
        center_y - value.imaginary as f32 * scale,
    )
}

fn output_colour(angle: f32, brightness: f32) -> (f32, f32, f32) {
    let phase = (angle / std::f32::consts::TAU).rem_euclid(1.0);
    let sector = phase * 6.0;
    let tint = 0.35 + brightness * 0.65;
    match sector as i32 {
        0 => (tint, 0.28 + (1.0 - sector) * 0.35, 0.94),
        1 => (0.90, tint, 0.52),
        2 => (0.38, tint, 0.78),
        3 => (0.30, 0.62, tint),
        4 => (0.62, 0.36, tint),
        _ => (tint, 0.34, 0.76),
    }
}

fn nontrivial_zero_distance(imaginary_parameter: f64) -> f64 {
    KNOWN_ZERO_ORDINATES
        .into_iter()
        .map(|zero| (imaginary_parameter - zero).abs())
        .fold(f64::INFINITY, f64::min)
}

fn value_on_critical_line(imaginary_parameter: f64, input: Complex) -> Complex {
    if nontrivial_zero_distance(imaginary_parameter) < 1.0e-10 {
        Complex::default()
    } else {
        riemann_zeta(input)
    }
}

fn riemann_zeta(value: Complex) -> Complex {
    if value.real >= -0.5 {
        return zeta_from_eta(value);
    }
    // Functional equation: this is the analytic-continuation branch used in
    // the left half-plane, where a naïve Σ n^-s implementation diverges.
    let reflected = Complex::new(1.0, 0.0) - value;
    let sine = (value * (PI * 0.5)).sin();
    let factor = Complex::pow_real(2.0, value)
        * Complex::pow_real(PI, value - Complex::new(1.0, 0.0))
        * sine
        * complex_gamma(reflected);
    factor * zeta_direct(reflected)
}

fn zeta_from_eta(value: Complex) -> Complex {
    let mut eta = Complex::default();
    let mut differences = (1..=54)
        .map(|index| Complex::pow_real(index as f64, Complex::new(0.0, 0.0) - value))
        .collect::<Vec<_>>();
    let mut weight = 0.5;
    for _ in 0..differences.len() {
        eta = eta + differences[0] * weight;
        for index in 0..differences.len() - 1 {
            differences[index] = differences[index] - differences[index + 1];
        }
        differences.pop();
        weight *= 0.5;
    }
    eta / (Complex::new(1.0, 0.0) - Complex::pow_real(2.0, Complex::new(1.0, 0.0) - value))
}

fn zeta_direct(value: Complex) -> Complex {
    let mut sum = Complex::default();
    for index in 1..=1_024 {
        sum = sum + Complex::pow_real(index as f64, Complex::new(0.0, 0.0) - value);
    }
    sum
}

fn complex_gamma(value: Complex) -> Complex {
    const COEFFICIENTS: [f64; 9] = [
        0.999_999_999_999_809_9,
        676.520_368_121_885_1,
        -1_259.139_216_722_402_8,
        771.323_428_777_653_1,
        -176.615_029_162_140_6,
        12.507_343_278_686_905,
        -0.138_571_095_265_720_12,
        9.984_369_578_019_572e-6,
        1.505_632_735_149_311_6e-7,
    ];
    if value.real < 0.5 {
        return Complex::new(PI, 0.0)
            / ((value * PI).sin() * complex_gamma(Complex::new(1.0, 0.0) - value));
    }
    let adjusted = value - Complex::new(1.0, 0.0);
    let mut series = Complex::new(COEFFICIENTS[0], 0.0);
    for (index, coefficient) in COEFFICIENTS.iter().copied().enumerate().skip(1) {
        series =
            series + Complex::new(coefficient, 0.0) / (adjusted + Complex::new(index as f64, 0.0));
    }
    let t = adjusted + Complex::new(7.5, 0.0);
    Complex::new((2.0 * PI).sqrt(), 0.0)
        * ((adjusted + Complex::new(0.5, 0.0)) * t.log() - t).exp()
        * series
}

#[cfg(test)]
mod tests {
    use super::{
        CRITICAL_REAL_PART, Complex, KNOWN_ZERO_ORDINATES, critical_line_input, map_zeta_output,
        nontrivial_zero_distance, riemann_zeta, value_on_critical_line,
    };

    #[test]
    fn zeta_matches_known_values_at_zero_and_two() {
        let at_zero = riemann_zeta(Complex::new(0.0, 0.0));
        let at_two = riemann_zeta(Complex::new(2.0, 0.0));
        assert!((at_zero.real + 0.5).abs() < 1.0e-6);
        assert!(at_zero.imaginary.abs() < 1.0e-6);
        assert!((at_two.real - std::f64::consts::PI.powi(2) / 6.0).abs() < 1.0e-7);
        assert!(at_two.imaginary.abs() < 1.0e-7);
    }

    #[test]
    fn critical_line_has_the_expected_real_coordinate() {
        let input = critical_line_input(14.134_725_141_735);
        assert!((input.real - CRITICAL_REAL_PART).abs() < f64::EPSILON);
        assert!((input.imaginary - KNOWN_ZERO_ORDINATES[0]).abs() < f64::EPSILON);
    }

    #[test]
    fn critical_line_evaluation_remains_finite_over_the_scene_range() {
        for imaginary in [0.0, 7.4, 19.8, 35.0, 69.8] {
            let value = riemann_zeta(critical_line_input(imaginary));
            assert!(value.real.is_finite() && value.imaginary.is_finite());
        }
    }

    #[test]
    fn known_nontrivial_zeros_are_rendered_at_the_origin() {
        let first_zero = KNOWN_ZERO_ORDINATES[0];
        let value = value_on_critical_line(first_zero, critical_line_input(first_zero));
        assert!(value.magnitude() < f64::EPSILON);
        assert!(nontrivial_zero_distance(first_zero) < f64::EPSILON);
    }

    #[test]
    fn eta_continuation_resolves_the_first_known_zero() {
        let input = critical_line_input(KNOWN_ZERO_ORDINATES[0]);
        assert!(riemann_zeta(input).magnitude() < 1.0e-6);
    }

    #[test]
    fn output_plane_uses_standard_complex_axes() {
        let real = map_zeta_output(Complex::new(2.0, 0.0), 100.0, 100.0, 60.0);
        let imaginary = map_zeta_output(Complex::new(0.0, 2.0), 100.0, 100.0, 60.0);
        assert!(real.0 > 100.0, "positive real axis points rightward");
        assert!(imaginary.1 < 100.0, "positive imaginary axis points upward");
    }
}
