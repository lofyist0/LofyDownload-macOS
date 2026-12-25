//! Live animated elemental screen effects for the 9 Hashira themes (`0..=8`).
//!
//! Classic (`9`) and ColorHunt (`10..=16`) themes remain completely idle (`is_active() == false`)
//! so they incur zero extra CPU or GPU cost.

use std::f32::consts::{PI, TAU};

use eframe::egui::{self, Color32, Mesh, Pos2, Rect, Shape, Stroke, Vec2};

use crate::themes::ANIME_THEME_COUNT;

/// Minimal deterministic PRNG (xorshift64) so we need no extra crate dependency.
#[derive(Debug, Clone)]
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(if seed == 0 {
            0x9E37_79B9_7F4A_7C15
        } else {
            seed
        })
    }

    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn f32(&mut self) -> f32 {
        ((self.next_u64() >> 40) as f32) / ((1u32 << 24) as f32)
    }

    fn range(&mut self, min: f32, max: f32) -> f32 {
        min + (max - min) * self.f32()
    }
}

#[derive(Debug, Clone)]
struct Particle {
    pos: Pos2,
    vel: Vec2,
    size: f32,
    alpha: f32,
    phase: f32,
    spin: f32,
    spin_speed: f32,
    life: f32,
    max_life: f32,
    variant: u8,
    foreground: bool,
}

#[derive(Debug, Clone)]
struct Ring {
    center: Pos2,
    radius: f32,
    max_radius: f32,
    life: f32,
    max_life: f32,
    squash_y: f32,
    stroke_w: f32,
    variant: u8,
}

#[derive(Debug, Clone)]
struct Ribbon {
    pos: Pos2,
    vel: Vec2,
    length: f32,
    amp: f32,
    freq: f32,
    phase: f32,
    thickness: f32,
    alpha: f32,
    angle: f32,
    life: f32,
    max_life: f32,
    variant: u8,
}

/// Manages per-theme animated ambient and foreground elemental particles.
pub struct HashiraEffects {
    theme: usize,
    time: f32,
    last_rect: Rect,
    particles: Vec<Particle>,
    rings: Vec<Ring>,
    ribbons: Vec<Ribbon>,
    rng: Rng,
}

impl HashiraEffects {
    /// Creates an effect controller for the given initial theme index.
    pub fn new(theme: usize) -> Self {
        Self {
            theme,
            time: 0.0,
            last_rect: Rect::NOTHING,
            particles: Vec::new(),
            rings: Vec::new(),
            ribbons: Vec::new(),
            rng: Rng::new(0x10F7_D0A1_7E33_9B5D ^ ((theme as u64 + 1) * 0x517C_C1B7)),
        }
    }

    /// Returns `true` when the active theme is one of the 9 Hashira anime themes (`0..9`).
    pub fn is_active(&self) -> bool {
        self.theme < ANIME_THEME_COUNT
    }

    /// Switches the active theme and resets particle pools when the theme changes.
    pub fn set_theme(&mut self, theme: usize) {
        if self.theme == theme {
            return;
        }
        self.theme = theme;
        self.particles.clear();
        self.rings.clear();
        self.ribbons.clear();
        self.rng = Rng::new(0xA5A5_5A5A_10F7_0001 ^ ((theme as u64 + 1) * 0x9E37_79B9));
        if self.is_active() && is_valid_rect(self.last_rect) {
            self.seed(self.last_rect);
        }
    }

    /// Advances physics for all active elements inside `rect`.
    pub fn step(&mut self, dt: f32, rect: Rect) {
        if !self.is_active() || !is_valid_rect(rect) {
            return;
        }
        let dt = dt.clamp(0.0, 0.05);
        self.time += dt;
        self.last_rect = rect;

        if self.particles.is_empty() && self.rings.is_empty() && self.ribbons.is_empty() {
            self.seed(rect);
        }

        match self.theme {
            0 => self.step_water(dt, rect),
            1 => self.step_flame(dt, rect),
            2 => self.step_insect(dt, rect),
            3 => self.step_sound(dt, rect),
            4 => self.step_love(dt, rect),
            5 => self.step_mist(dt, rect),
            6 => self.step_stone(dt, rect),
            7 => self.step_wind(dt, rect),
            8 => self.step_serpent(dt, rect),
            _ => {}
        }
    }

    /// Paints the atmospheric background layer behind cards and headers.
    pub fn paint_background(&self, painter: &egui::Painter, rect: Rect) {
        if !self.is_active() || !is_valid_rect(rect) {
            return;
        }
        match self.theme {
            0 => self.paint_water_bg(painter),
            1 => self.paint_flame_bg(painter, rect),
            2 => self.paint_insect_bg(painter),
            3 => self.paint_sound_bg(painter),
            4 => self.paint_love_bg(painter),
            5 => self.paint_mist_bg(painter),
            6 => self.paint_stone_bg(painter),
            7 => self.paint_wind_bg(painter),
            8 => self.paint_serpent_bg(painter),
            _ => {}
        }
    }

    /// Paints subtle translucent foreground particles over cards/headers for depth.
    pub fn paint_foreground(&self, painter: &egui::Painter, rect: Rect) {
        if !self.is_active() || !is_valid_rect(rect) {
            return;
        }
        match self.theme {
            0 => self.paint_water_fg(painter),
            1 => self.paint_flame_fg(painter),
            2 => self.paint_insect_fg(painter),
            3 => self.paint_sound_fg(painter),
            4 => self.paint_love_fg(painter),
            5 => self.paint_mist_fg(painter),
            6 => self.paint_stone_fg(painter),
            7 => self.paint_wind_fg(painter),
            8 => self.paint_serpent_fg(painter),
            _ => {}
        }
    }

    // ─────────────────────────────────────────────────────────────────────────
    // Seeding
    // ─────────────────────────────────────────────────────────────────────────

    fn seed(&mut self, rect: Rect) {
        self.particles.clear();
        self.rings.clear();
        self.ribbons.clear();

        match self.theme {
            0 => {
                // Rain streaks (background)
                for _ in 0..42 {
                    let p = self.spawn_water_streak(rect, true);
                    self.particles.push(p);
                }
                // Falling teardrops (foreground)
                for _ in 0..24 {
                    let p = self.spawn_water_drop(rect, true);
                    self.particles.push(p);
                }
                // Bottom ripples
                for _ in 0..5 {
                    let r = self.spawn_water_ripple(rect, true);
                    self.rings.push(r);
                }
            }
            1 => {
                // Rising flame tongues (background)
                for _ in 0..24 {
                    let p = self.spawn_flame_tongue(rect, true);
                    self.particles.push(p);
                }
                // Glowing embers & sparks (foreground)
                for _ in 0..40 {
                    let p = self.spawn_flame_ember(rect, true);
                    self.particles.push(p);
                }
            }
            2 => {
                // Wisteria/violet/teal pollen motes (background)
                for _ in 0..34 {
                    let p = self.spawn_insect_pollen(rect, true);
                    self.particles.push(p);
                }
                // Fluttering butterflies (foreground)
                for _ in 0..10 {
                    let p = self.spawn_butterfly(rect, true);
                    self.particles.push(p);
                }
            }
            3 => {
                // Expanding concentric soundwave rings (background)
                for _ in 0..6 {
                    let r = self.spawn_sound_ring(rect, true);
                    self.rings.push(r);
                }
                // Twinkling 4-point starburst glints (foreground)
                for _ in 0..30 {
                    let p = self.spawn_sound_sparkle(rect, true);
                    self.particles.push(p);
                }
            }
            4 => {
                // Soft ambient bokeh orbs (background)
                for _ in 0..20 {
                    let p = self.spawn_love_bokeh(rect, true);
                    self.particles.push(p);
                }
                // Swirling sakura petals + occasional hearts (foreground)
                for i in 0..28 {
                    let mut p = self.spawn_love_petal(rect, true);
                    p.variant = if i % 6 == 0 { 1 } else { 0 };
                    self.particles.push(p);
                }
            }
            5 => {
                // Large layered drifting mist banks (background)
                for _ in 0..16 {
                    let p = self.spawn_mist_bank(rect, true);
                    self.particles.push(p);
                }
                // Wispy foreground mist puffs & condensation motes
                for _ in 0..26 {
                    let p = self.spawn_mist_wisp(rect, true);
                    self.particles.push(p);
                }
            }
            6 => {
                // Slowly rotating mineral silhouettes (background)
                for _ in 0..14 {
                    let p = self.spawn_stone_bg(rect, true);
                    self.particles.push(p);
                }
                // Levitating rock shards + warm golden prayer dust (foreground)
                for i in 0..32 {
                    let mut p = self.spawn_stone_fg(rect, true);
                    p.variant = if i < 12 { 0 } else { 1 };
                    self.particles.push(p);
                }
            }
            7 => {
                // Sweeping curved wind gale ribbons (background)
                for _ in 0..10 {
                    let r = self.spawn_wind_ribbon(rect, true);
                    self.ribbons.push(r);
                }
                // Fast tumbling emerald leaves + wind streaks (foreground)
                for i in 0..30 {
                    let mut p = self.spawn_wind_particle(rect, true);
                    p.variant = if i < 14 { 0 } else { 1 };
                    self.particles.push(p);
                }
            }
            8 => {
                // Sinuous slithering serpent energy ribbons (background)
                for i in 0..5 {
                    let mut r = self.spawn_serpent_ribbon(rect, true);
                    r.variant = i % 2;
                    self.ribbons.push(r);
                }
                // Silver-indigo scale glints & lavender wisps (foreground)
                for _ in 0..26 {
                    let p = self.spawn_serpent_glint(rect);
                    self.particles.push(p);
                }
            }
            _ => {}
        }
    }

    // ─────────────────────────────────────────────────────────────────────────
    // 0: Giyu Tomioka — Water (rain streaks, ripples, falling teardrops)
    // ─────────────────────────────────────────────────────────────────────────

    fn spawn_water_streak(&mut self, rect: Rect, prewarm: bool) -> Particle {
        let speed = self.rng.range(240.0, 420.0);
        Particle {
            pos: Pos2::new(
                self.rng.range(rect.left() - 60.0, rect.right() + 60.0),
                if prewarm {
                    self.rng.range(rect.top(), rect.bottom())
                } else {
                    rect.top() - self.rng.range(16.0, 80.0)
                },
            ),
            vel: Vec2::new(speed * 0.14, speed),
            size: self.rng.range(14.0, 32.0),
            alpha: self.rng.range(0.14, 0.34),
            phase: self.rng.range(0.0, TAU),
            spin: 0.0,
            spin_speed: 0.0,
            life: 0.0,
            max_life: 1.0,
            variant: u8::from(self.rng.f32() > 0.45),
            foreground: false,
        }
    }

    fn spawn_water_drop(&mut self, rect: Rect, prewarm: bool) -> Particle {
        let speed = self.rng.range(85.0, 175.0);
        Particle {
            pos: Pos2::new(
                self.rng.range(rect.left(), rect.right()),
                if prewarm {
                    self.rng.range(rect.top(), rect.bottom())
                } else {
                    rect.top() - self.rng.range(12.0, 50.0)
                },
            ),
            vel: Vec2::new(self.rng.range(8.0, 22.0), speed),
            size: self.rng.range(3.2, 6.4),
            alpha: self.rng.range(0.32, 0.62),
            phase: self.rng.range(0.0, TAU),
            spin: 0.0,
            spin_speed: 0.0,
            life: 0.0,
            max_life: 1.0,
            variant: 0,
            foreground: true,
        }
    }

    fn spawn_water_ripple(&mut self, rect: Rect, prewarm: bool) -> Ring {
        let max_life = self.rng.range(1.6, 2.8);
        let life = if prewarm {
            self.rng.range(0.0, max_life)
        } else {
            0.0
        };
        let max_radius = self.rng.range(26.0, 62.0);
        Ring {
            center: Pos2::new(
                self.rng.range(rect.left() + 30.0, rect.right() - 30.0),
                rect.bottom() - self.rng.range(8.0, 48.0),
            ),
            radius: max_radius * (life / max_life),
            max_radius,
            life,
            max_life,
            squash_y: 0.30,
            stroke_w: 1.3,
            variant: 0,
        }
    }

    fn step_water(&mut self, dt: f32, rect: Rect) {
        let t = self.time;
        for i in 0..self.particles.len() {
            let fg = self.particles[i].foreground;
            if fg {
                let sway = (t * 1.9 + self.particles[i].phase).sin() * 14.0;
                self.particles[i].pos.x += (self.particles[i].vel.x + sway) * dt;
                self.particles[i].pos.y += self.particles[i].vel.y * dt;
                if self.particles[i].pos.y > rect.bottom() + 24.0
                    || self.particles[i].pos.x > rect.right() + 32.0
                {
                    self.particles[i] = self.spawn_water_drop(rect, false);
                }
            } else {
                let vel = self.particles[i].vel;
                self.particles[i].pos += vel * dt;
                if self.particles[i].pos.y > rect.bottom() + 40.0
                    || self.particles[i].pos.x > rect.right() + 80.0
                {
                    self.particles[i] = self.spawn_water_streak(rect, false);
                }
            }
        }
        for i in 0..self.rings.len() {
            self.rings[i].life += dt;
            let p = (self.rings[i].life / self.rings[i].max_life).clamp(0.0, 1.0);
            self.rings[i].radius = self.rings[i].max_radius * p;
            if self.rings[i].life >= self.rings[i].max_life {
                self.rings[i] = self.spawn_water_ripple(rect, false);
            }
        }
    }

    fn paint_water_bg(&self, painter: &egui::Painter) {
        for p in &self.particles {
            if p.foreground {
                continue;
            }
            let a = alpha_u8(p.alpha);
            let color = if p.variant == 0 {
                Color32::from_rgba_unmultiplied(0x72, 0xD9, 0xFF, a)
            } else {
                Color32::from_rgba_unmultiplied(0x38, 0xB6, 0xFF, a)
            };
            let dir = Vec2::new(0.14, 1.0).normalized() * p.size;
            painter.line_segment([p.pos - dir, p.pos], Stroke::new(1.2_f32, color));
        }

        for r in &self.rings {
            let p = (r.life / r.max_life).clamp(0.0, 1.0);
            let fade = (1.0 - p) * (1.0 - p) * 0.42;
            let color = Color32::from_rgba_unmultiplied(0x72, 0xD9, 0xFF, alpha_u8(fade));
            draw_ellipse_stroke(
                painter,
                r.center,
                r.radius,
                r.radius * r.squash_y,
                Stroke::new(r.stroke_w, color),
                28,
            );
        }
    }

    fn paint_water_fg(&self, painter: &egui::Painter) {
        for p in &self.particles {
            if !p.foreground {
                continue;
            }
            let s = p.size;
            // Soft cyan halo
            painter.circle_filled(
                Pos2::new(p.pos.x, p.pos.y + s * 0.2),
                s * 1.45,
                Color32::from_rgba_unmultiplied(0x38, 0xB6, 0xFF, alpha_u8(p.alpha * 0.22)),
            );
            // Teardrop silhouette (pointed top + rounded bulb)
            let pts = teardrop_points(p.pos, s);
            painter.add(Shape::convex_polygon(
                pts,
                Color32::from_rgba_unmultiplied(0x72, 0xD9, 0xFF, alpha_u8(p.alpha)),
                Stroke::new(
                    0.8_f32,
                    Color32::from_rgba_unmultiplied(0xC8, 0xF2, 0xFF, alpha_u8(p.alpha * 0.85)),
                ),
            ));
            // Tiny white specular glint
            painter.circle_filled(
                Pos2::new(p.pos.x - s * 0.22, p.pos.y + s * 0.14),
                (s * 0.22).max(0.9),
                Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, alpha_u8(p.alpha * 0.9)),
            );
        }
    }

    // ─────────────────────────────────────────────────────────────────────────
    // 1: Kyojuro Rengoku — Flame (glow, flickering tongues, rising embers)
    // ─────────────────────────────────────────────────────────────────────────

    fn spawn_flame_tongue(&mut self, rect: Rect, prewarm: bool) -> Particle {
        let max_life = self.rng.range(1.4, 2.8);
        let life = if prewarm {
            self.rng.range(0.0, max_life)
        } else {
            0.0
        };
        let speed = self.rng.range(52.0, 108.0);
        Particle {
            pos: Pos2::new(
                self.rng.range(rect.left() - 10.0, rect.right() + 10.0),
                if prewarm {
                    rect.bottom() - speed * life * 0.9
                } else {
                    rect.bottom() + self.rng.range(8.0, 32.0)
                },
            ),
            vel: Vec2::new(self.rng.range(-12.0, 12.0), -speed),
            size: self.rng.range(14.0, 30.0),
            alpha: self.rng.range(0.24, 0.44),
            phase: self.rng.range(0.0, TAU),
            spin: 0.0,
            spin_speed: 0.0,
            life,
            max_life,
            variant: u8::from(self.rng.f32() > 0.5),
            foreground: false,
        }
    }

    fn spawn_flame_ember(&mut self, rect: Rect, prewarm: bool) -> Particle {
        let max_life = self.rng.range(2.2, 4.8);
        let life = if prewarm {
            self.rng.range(0.0, max_life)
        } else {
            0.0
        };
        let speed = self.rng.range(60.0, 145.0);
        Particle {
            pos: Pos2::new(
                self.rng.range(rect.left(), rect.right()),
                if prewarm {
                    self.rng.range(rect.top(), rect.bottom())
                } else {
                    rect.bottom() + self.rng.range(4.0, 26.0)
                },
            ),
            vel: Vec2::new(self.rng.range(-18.0, 18.0), -speed),
            size: self.rng.range(1.9, 4.4),
            alpha: self.rng.range(0.45, 0.85),
            phase: self.rng.range(0.0, TAU),
            spin: 0.0,
            spin_speed: 0.0,
            life,
            max_life,
            variant: u8::from(self.rng.f32() > 0.35),
            foreground: true,
        }
    }

    fn step_flame(&mut self, dt: f32, rect: Rect) {
        let t = self.time;
        for i in 0..self.particles.len() {
            let fg = self.particles[i].foreground;
            self.particles[i].life += dt;
            if fg {
                let turb = (t * 3.1 + self.particles[i].phase).sin() * 28.0;
                self.particles[i].pos.x += (self.particles[i].vel.x + turb) * dt;
                self.particles[i].pos.y += self.particles[i].vel.y * dt;
                if self.particles[i].life >= self.particles[i].max_life
                    || self.particles[i].pos.y < rect.top() - 24.0
                {
                    self.particles[i] = self.spawn_flame_ember(rect, false);
                }
            } else {
                let sway = (t * 4.2 + self.particles[i].phase).sin() * 18.0;
                self.particles[i].pos.x += (self.particles[i].vel.x + sway) * dt;
                self.particles[i].pos.y += self.particles[i].vel.y * dt;
                if self.particles[i].life >= self.particles[i].max_life
                    || self.particles[i].pos.y < rect.bottom() - rect.height() * 0.55
                {
                    self.particles[i] = self.spawn_flame_tongue(rect, false);
                }
            }
        }
    }

    fn paint_flame_bg(&self, painter: &egui::Painter, rect: Rect) {
        // Pulsing bottom firelight glow mesh (~32% of screen height).
        let pulse = 0.88 + 0.12 * (self.time * 3.4).sin();
        let glow_h = rect.height() * 0.34;
        let top_y = rect.bottom() - glow_h;
        let mid_y = rect.bottom() - glow_h * 0.38;

        let bottom_c = Color32::from_rgba_unmultiplied(0xC8, 0x22, 0x20, alpha_u8(0.32 * pulse));
        let mid_c = Color32::from_rgba_unmultiplied(0xFF, 0x6A, 0x1A, alpha_u8(0.14 * pulse));
        let clear_c = Color32::from_rgba_unmultiplied(0xFF, 0x6A, 0x1A, 0);

        let mut mesh = Mesh::default();
        mesh.colored_vertex(Pos2::new(rect.left(), rect.bottom()), bottom_c);
        mesh.colored_vertex(Pos2::new(rect.right(), rect.bottom()), bottom_c);
        mesh.colored_vertex(Pos2::new(rect.left(), mid_y), mid_c);
        mesh.colored_vertex(Pos2::new(rect.right(), mid_y), mid_c);
        mesh.colored_vertex(Pos2::new(rect.left(), top_y), clear_c);
        mesh.colored_vertex(Pos2::new(rect.right(), top_y), clear_c);
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(1, 3, 2);
        mesh.add_triangle(2, 3, 4);
        mesh.add_triangle(3, 5, 4);
        painter.add(Shape::mesh(mesh));

        // Rising flickering flame tongues shifting gold -> orange -> crimson.
        for p in &self.particles {
            if p.foreground {
                continue;
            }
            let frac = (p.life / p.max_life).clamp(0.0, 1.0);
            let fade = ((frac * 4.5).min(1.0)) * (1.0 - frac);
            let w = p.size * (1.0 - frac * 0.65);
            let h = w * 2.15;
            let wobble = (self.time * 7.5 + p.phase).sin() * (w * 0.25);

            let base_color = if frac < 0.35 {
                lerp_rgba(
                    Color32::from_rgb(0xFF, 0xE0, 0x66),
                    Color32::from_rgb(0xFF, 0x7A, 0x1A),
                    frac / 0.35,
                    p.alpha * fade,
                )
            } else {
                lerp_rgba(
                    Color32::from_rgb(0xFF, 0x7A, 0x1A),
                    Color32::from_rgb(0xB8, 0x22, 0x28),
                    (frac - 0.35) / 0.65,
                    p.alpha * fade,
                )
            };

            let pts = flame_tongue_points(p.pos, w, h, wobble);
            painter.add(Shape::convex_polygon(pts, base_color, Stroke::NONE));

            // Inner bright core near base
            let core_pts = flame_tongue_points(
                Pos2::new(p.pos.x, p.pos.y + h * 0.14),
                w * 0.48,
                h * 0.56,
                wobble * 0.45,
            );
            painter.add(Shape::convex_polygon(
                core_pts,
                Color32::from_rgba_unmultiplied(0xFF, 0xE8, 0x8A, alpha_u8(p.alpha * fade * 0.65)),
                Stroke::NONE,
            ));
        }
    }

    fn paint_flame_fg(&self, painter: &egui::Painter) {
        for p in &self.particles {
            if !p.foreground {
                continue;
            }
            let frac = (p.life / p.max_life).clamp(0.0, 1.0);
            let fade = ((frac * 6.0).min(1.0)) * (1.0 - frac * 0.9);
            let flicker = 0.78 + 0.22 * (self.time * 13.0 + p.phase).sin();
            let a = p.alpha * fade * flicker;

            // Short ember motion trail
            let tail = Pos2::new(
                p.pos.x - (self.time * 3.1 + p.phase).sin() * 6.0,
                p.pos.y + p.size * 3.2,
            );
            painter.line_segment(
                [tail, p.pos],
                Stroke::new(
                    (p.size * 0.6).max(1.0),
                    Color32::from_rgba_unmultiplied(0xFF, 0x6A, 0x1A, alpha_u8(a * 0.35)),
                ),
            );
            // Soft orange halo
            painter.circle_filled(
                p.pos,
                p.size * 2.1,
                Color32::from_rgba_unmultiplied(0xFF, 0x7A, 0x1A, alpha_u8(a * 0.25)),
            );
            // Bright yellow-white core
            let core_color = if p.variant == 0 {
                Color32::from_rgba_unmultiplied(0xFF, 0xF3, 0xB8, alpha_u8(a))
            } else {
                Color32::from_rgba_unmultiplied(0xFF, 0xC8, 0x57, alpha_u8(a))
            };
            painter.circle_filled(p.pos, p.size * 0.85, core_color);
        }
    }

    // ─────────────────────────────────────────────────────────────────────────
    // 2: Shinobu Kocho — Insect (wisteria pollen, fluttering butterflies)
    // ─────────────────────────────────────────────────────────────────────────

    fn spawn_insect_pollen(&mut self, rect: Rect, prewarm: bool) -> Particle {
        Particle {
            pos: Pos2::new(
                self.rng.range(rect.left(), rect.right()),
                if prewarm {
                    self.rng.range(rect.top(), rect.bottom())
                } else {
                    rect.bottom() + self.rng.range(6.0, 24.0)
                },
            ),
            vel: Vec2::new(self.rng.range(-10.0, 12.0), self.rng.range(-26.0, -10.0)),
            size: self.rng.range(1.6, 3.8),
            alpha: self.rng.range(0.18, 0.42),
            phase: self.rng.range(0.0, TAU),
            spin: 0.0,
            spin_speed: 0.0,
            life: 0.0,
            max_life: 1.0,
            variant: (self.rng.next_u64() % 3) as u8,
            foreground: false,
        }
    }

    fn spawn_butterfly(&mut self, rect: Rect, prewarm: bool) -> Particle {
        let from_left = self.rng.f32() > 0.3;
        let speed_x = self.rng.range(26.0, 56.0) * if from_left { 1.0 } else { -1.0 };
        Particle {
            pos: Pos2::new(
                if prewarm {
                    self.rng.range(rect.left(), rect.right())
                } else if from_left {
                    rect.left() - self.rng.range(18.0, 50.0)
                } else {
                    rect.right() + self.rng.range(18.0, 50.0)
                },
                self.rng.range(rect.top() + 30.0, rect.bottom() - 30.0),
            ),
            vel: Vec2::new(speed_x, self.rng.range(-18.0, 10.0)),
            size: self.rng.range(7.0, 11.5),
            alpha: self.rng.range(0.45, 0.72),
            phase: self.rng.range(0.0, TAU),
            spin: if from_left { 0.25 } else { -0.25 },
            spin_speed: self.rng.range(9.0, 14.5), // wing flap speed
            life: 0.0,
            max_life: 1.0,
            variant: u8::from(self.rng.f32() > 0.5),
            foreground: true,
        }
    }

    fn step_insect(&mut self, dt: f32, rect: Rect) {
        let t = self.time;
        for i in 0..self.particles.len() {
            let fg = self.particles[i].foreground;
            if fg {
                let wave_y = (t * 2.1 + self.particles[i].phase).sin() * 28.0;
                self.particles[i].pos.x += self.particles[i].vel.x * dt;
                self.particles[i].pos.y += (self.particles[i].vel.y + wave_y) * dt;
                if self.particles[i].pos.x < rect.left() - 60.0
                    || self.particles[i].pos.x > rect.right() + 60.0
                    || self.particles[i].pos.y < rect.top() - 50.0
                    || self.particles[i].pos.y > rect.bottom() + 50.0
                {
                    self.particles[i] = self.spawn_butterfly(rect, false);
                }
            } else {
                let sway = (t * 1.1 + self.particles[i].phase).sin() * 14.0;
                self.particles[i].pos.x += (self.particles[i].vel.x + sway) * dt;
                self.particles[i].pos.y += self.particles[i].vel.y * dt;
                if self.particles[i].pos.y < rect.top() - 20.0 {
                    self.particles[i] = self.spawn_insect_pollen(rect, false);
                }
            }
        }
    }

    fn paint_insect_bg(&self, painter: &egui::Painter) {
        for p in &self.particles {
            if p.foreground {
                continue;
            }
            let pulse = 0.65 + 0.35 * (self.time * 2.4 + p.phase).sin();
            let a = alpha_u8(p.alpha * pulse);
            let rgb = match p.variant {
                0 => (0xD9, 0xAE, 0xFF),
                1 => (0x99, 0x51, 0xB7),
                _ => (0x64, 0xDF, 0xDF),
            };
            painter.circle_filled(
                p.pos,
                p.size * 2.2,
                Color32::from_rgba_unmultiplied(rgb.0, rgb.1, rgb.2, a / 4),
            );
            painter.circle_filled(
                p.pos,
                p.size,
                Color32::from_rgba_unmultiplied(rgb.0, rgb.1, rgb.2, a),
            );
        }
    }

    fn paint_insect_fg(&self, painter: &egui::Painter) {
        for p in &self.particles {
            if !p.foreground {
                continue;
            }
            let flap = (self.time * p.spin_speed + p.phase).cos().abs().max(0.18);
            let s = p.size;
            let a = p.alpha;

            // Delicate trailing stardust dots
            let dir_x = if p.vel.x >= 0.0 { -1.0 } else { 1.0 };
            for k in 1..=3 {
                let kf = k as f32;
                let dot_pos = Pos2::new(
                    p.pos.x + dir_x * kf * (s * 0.9),
                    p.pos.y + (self.time * 3.0 + p.phase + kf).sin() * 3.5,
                );
                let dot_a = a * (0.42 - kf * 0.11);
                painter.circle_filled(
                    dot_pos,
                    (1.6 - kf * 0.3).max(0.7),
                    Color32::from_rgba_unmultiplied(0xD9, 0xAE, 0xFF, alpha_u8(dot_a)),
                );
            }

            let tip_rgb = if p.variant == 0 {
                (0x99, 0x51, 0xB7)
            } else {
                (0x64, 0xDF, 0xDF)
            };
            let wing_fill = Color32::from_rgba_unmultiplied(0xEC, 0xDC, 0xFF, alpha_u8(a * 0.85));
            let wing_stroke =
                Color32::from_rgba_unmultiplied(tip_rgb.0, tip_rgb.1, tip_rgb.2, alpha_u8(a));

            let tilt = p.spin + (self.time * 2.1 + p.phase).cos() * 0.16;
            let rot = |v: Vec2| rotate_vec(v, tilt);

            // 4 flapping wing polygons (left/right upper + lower)
            for side in [-1.0_f32, 1.0_f32] {
                let upper = vec![
                    p.pos,
                    p.pos + rot(Vec2::new(side * s * 0.95 * flap, -s * 0.68)),
                    p.pos + rot(Vec2::new(side * s * 1.15 * flap, -s * 0.12)),
                    p.pos + rot(Vec2::new(side * s * 0.35 * flap, s * 0.08)),
                ];
                painter.add(Shape::convex_polygon(
                    upper,
                    wing_fill,
                    Stroke::new(1.0_f32, wing_stroke),
                ));

                let lower = vec![
                    p.pos + rot(Vec2::new(0.0, s * 0.06)),
                    p.pos + rot(Vec2::new(side * s * 0.78 * flap, s * 0.14)),
                    p.pos + rot(Vec2::new(side * s * 0.62 * flap, s * 0.66)),
                    p.pos + rot(Vec2::new(side * s * 0.14 * flap, s * 0.42)),
                ];
                painter.add(Shape::convex_polygon(
                    lower,
                    Color32::from_rgba_unmultiplied(
                        tip_rgb.0,
                        tip_rgb.1,
                        tip_rgb.2,
                        alpha_u8(a * 0.7),
                    ),
                    Stroke::new(0.8_f32, wing_stroke),
                ));
            }
            // Tiny body center
            painter.line_segment(
                [
                    p.pos + rot(Vec2::new(0.0, -s * 0.32)),
                    p.pos + rot(Vec2::new(0.0, s * 0.36)),
                ],
                Stroke::new(
                    1.4_f32,
                    Color32::from_rgba_unmultiplied(0x23, 0x12, 0x35, alpha_u8(a)),
                ),
            );
        }
    }

    // ─────────────────────────────────────────────────────────────────────────
    // 3: Tengen Uzui — Sound (concentric soundwave rings, 4-point starbursts)
    // ─────────────────────────────────────────────────────────────────────────

    fn spawn_sound_ring(&mut self, rect: Rect, prewarm: bool) -> Ring {
        let max_life = self.rng.range(2.2, 3.6);
        let life = if prewarm {
            self.rng.range(0.0, max_life)
        } else {
            0.0
        };
        let max_radius = self.rng.range(90.0, 210.0);
        Ring {
            center: Pos2::new(
                self.rng.range(rect.left() + 60.0, rect.right() - 60.0),
                self.rng.range(rect.top() + 50.0, rect.bottom() - 50.0),
            ),
            radius: max_radius * (life / max_life),
            max_radius,
            life,
            max_life,
            squash_y: 1.0,
            stroke_w: self.rng.range(1.2, 2.0),
            variant: u8::from(self.rng.f32() > 0.45),
        }
    }

    fn spawn_sound_sparkle(&mut self, rect: Rect, prewarm: bool) -> Particle {
        let max_life = self.rng.range(1.2, 2.6);
        Particle {
            pos: Pos2::new(
                self.rng.range(rect.left() + 12.0, rect.right() - 12.0),
                self.rng.range(rect.top() + 12.0, rect.bottom() - 12.0),
            ),
            vel: Vec2::new(self.rng.range(-6.0, 6.0), self.rng.range(-10.0, -2.0)),
            size: self.rng.range(5.0, 12.5),
            alpha: self.rng.range(0.42, 0.78),
            phase: self.rng.range(0.0, TAU),
            spin: self.rng.range(0.0, PI),
            spin_speed: self.rng.range(-0.9, 0.9),
            life: if prewarm {
                self.rng.range(0.0, max_life)
            } else {
                0.0
            },
            max_life,
            variant: u8::from(self.rng.f32() > 0.42),
            foreground: true,
        }
    }

    fn step_sound(&mut self, dt: f32, rect: Rect) {
        for i in 0..self.rings.len() {
            self.rings[i].life += dt;
            let p = (self.rings[i].life / self.rings[i].max_life).clamp(0.0, 1.0);
            let eased = 1.0 - (1.0 - p) * (1.0 - p);
            self.rings[i].radius = self.rings[i].max_radius * eased;
            if self.rings[i].life >= self.rings[i].max_life {
                self.rings[i] = self.spawn_sound_ring(rect, false);
            }
        }
        for i in 0..self.particles.len() {
            self.particles[i].life += dt;
            let vel = self.particles[i].vel;
            self.particles[i].pos += vel * dt;
            self.particles[i].spin += self.particles[i].spin_speed * dt;
            if self.particles[i].life >= self.particles[i].max_life {
                self.particles[i] = self.spawn_sound_sparkle(rect, false);
            }
        }
    }

    fn paint_sound_bg(&self, painter: &egui::Painter) {
        for r in &self.rings {
            let p = (r.life / r.max_life).clamp(0.0, 1.0);
            let fade = ((p * 5.0).min(1.0)) * (1.0 - p) * 0.30;
            let rgb = if r.variant == 0 {
                (0xFF, 0xD1, 0x77)
            } else {
                (0xE0, 0x3E, 0x8C)
            };
            painter.circle_stroke(
                r.center,
                r.radius,
                Stroke::new(
                    r.stroke_w,
                    Color32::from_rgba_unmultiplied(rgb.0, rgb.1, rgb.2, alpha_u8(fade)),
                ),
            );
            if r.radius > 16.0 {
                painter.circle_stroke(
                    r.center,
                    r.radius * 0.72,
                    Stroke::new(
                        r.stroke_w * 0.7,
                        Color32::from_rgba_unmultiplied(rgb.0, rgb.1, rgb.2, alpha_u8(fade * 0.55)),
                    ),
                );
            }
        }
    }

    fn paint_sound_fg(&self, painter: &egui::Painter) {
        for p in &self.particles {
            let frac = (p.life / p.max_life).clamp(0.0, 1.0);
            let twinkle = (frac * PI).sin().max(0.0);
            let s = p.size * (0.35 + 0.65 * twinkle);
            let a = p.alpha * twinkle;
            let rgb = if p.variant == 0 {
                (0xFF, 0xD1, 0x77)
            } else {
                (0xE0, 0x3E, 0x8C)
            };
            let ray_color = Color32::from_rgba_unmultiplied(rgb.0, rgb.1, rgb.2, alpha_u8(a));
            let core_color = Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, alpha_u8(a * 0.95));
            draw_starburst(painter, p.pos, s, p.spin, ray_color, core_color);
        }
    }

    // ─────────────────────────────────────────────────────────────────────────
    // 4: Mitsuri Kanroji — Love (bokeh orbs, sakura petals, floating hearts)
    // ─────────────────────────────────────────────────────────────────────────

    fn spawn_love_bokeh(&mut self, rect: Rect, prewarm: bool) -> Particle {
        Particle {
            pos: Pos2::new(
                self.rng.range(rect.left(), rect.right()),
                if prewarm {
                    self.rng.range(rect.top(), rect.bottom())
                } else {
                    rect.bottom() + self.rng.range(10.0, 45.0)
                },
            ),
            vel: Vec2::new(self.rng.range(-8.0, 8.0), self.rng.range(-18.0, -7.0)),
            size: self.rng.range(16.0, 38.0),
            alpha: self.rng.range(0.05, 0.13),
            phase: self.rng.range(0.0, TAU),
            spin: 0.0,
            spin_speed: 0.0,
            life: 0.0,
            max_life: 1.0,
            variant: (self.rng.next_u64() % 3) as u8,
            foreground: false,
        }
    }

    fn spawn_love_petal(&mut self, rect: Rect, prewarm: bool) -> Particle {
        Particle {
            pos: Pos2::new(
                self.rng.range(rect.left() - 20.0, rect.right() + 20.0),
                if prewarm {
                    self.rng.range(rect.top(), rect.bottom())
                } else {
                    rect.top() - self.rng.range(12.0, 36.0)
                },
            ),
            vel: Vec2::new(self.rng.range(-14.0, 20.0), self.rng.range(24.0, 54.0)),
            size: self.rng.range(4.8, 8.5),
            alpha: self.rng.range(0.38, 0.68),
            phase: self.rng.range(0.0, TAU),
            spin: self.rng.range(0.0, TAU),
            spin_speed: self.rng.range(-2.2, 2.2),
            life: 0.0,
            max_life: 1.0,
            variant: 0,
            foreground: true,
        }
    }

    fn step_love(&mut self, dt: f32, rect: Rect) {
        let t = self.time;
        for i in 0..self.particles.len() {
            let fg = self.particles[i].foreground;
            if fg {
                let is_heart = self.particles[i].variant == 1;
                let sway = (t * 1.4 + self.particles[i].phase).sin() * 24.0;
                if is_heart {
                    // Hearts float gently upward
                    self.particles[i].pos.x += sway * 0.6 * dt;
                    self.particles[i].pos.y -= self.particles[i].vel.y * 0.55 * dt;
                    if self.particles[i].pos.y < rect.top() - 24.0 {
                        self.particles[i].pos = Pos2::new(
                            self.rng.range(rect.left(), rect.right()),
                            rect.bottom() + self.rng.range(12.0, 36.0),
                        );
                    }
                } else {
                    // Sakura petals tumble gracefully downward
                    self.particles[i].pos.x += (self.particles[i].vel.x + sway) * dt;
                    self.particles[i].pos.y += self.particles[i].vel.y * dt;
                    self.particles[i].spin += self.particles[i].spin_speed * dt;
                    if self.particles[i].pos.y > rect.bottom() + 24.0
                        || self.particles[i].pos.x > rect.right() + 40.0
                        || self.particles[i].pos.x < rect.left() - 40.0
                    {
                        let mut p = self.spawn_love_petal(rect, false);
                        p.variant = 0;
                        self.particles[i] = p;
                    }
                }
            } else {
                let sway = (t * 0.6 + self.particles[i].phase).sin() * 9.0;
                self.particles[i].pos.x += (self.particles[i].vel.x + sway) * dt;
                self.particles[i].pos.y += self.particles[i].vel.y * dt;
                if self.particles[i].pos.y < rect.top() - 48.0 {
                    self.particles[i] = self.spawn_love_bokeh(rect, false);
                }
            }
        }
    }

    fn paint_love_bg(&self, painter: &egui::Painter) {
        for p in &self.particles {
            if p.foreground {
                continue;
            }
            let pulse = 0.78 + 0.22 * (self.time * 1.3 + p.phase).sin();
            let rgb = match p.variant {
                0 => (0xFF, 0xA7, 0xCB),
                1 => (0xBB, 0x32, 0x69),
                _ => (0x9C, 0xF0, 0xB8),
            };
            painter.circle_filled(
                p.pos,
                p.size,
                Color32::from_rgba_unmultiplied(rgb.0, rgb.1, rgb.2, alpha_u8(p.alpha * pulse)),
            );
        }
    }

    fn paint_love_fg(&self, painter: &egui::Painter) {
        for p in &self.particles {
            if !p.foreground {
                continue;
            }
            if p.variant == 1 {
                let pulse = 0.9 + 0.1 * (self.time * 3.0 + p.phase).sin();
                draw_heart(
                    painter,
                    p.pos,
                    p.size * 1.05 * pulse,
                    Color32::from_rgba_unmultiplied(0xFF, 0x8F, 0xBE, alpha_u8(p.alpha * 0.85)),
                );
            } else {
                // 3D tumbling sakura petal via foreshortened cosine width
                let tumble = (self.time * 2.3 + p.phase).cos().abs().max(0.25);
                let s = p.size;
                let pts = sakura_petal_points(p.pos, s, tumble, p.spin);
                painter.add(Shape::convex_polygon(
                    pts,
                    Color32::from_rgba_unmultiplied(0xFF, 0xC1, 0xDC, alpha_u8(p.alpha)),
                    Stroke::new(
                        0.6_f32,
                        Color32::from_rgba_unmultiplied(0xFF, 0xE6, 0xF2, alpha_u8(p.alpha * 0.7)),
                    ),
                ));
            }
        }
    }

    // ─────────────────────────────────────────────────────────────────────────
    // 5: Muichiro Tokito — Mist (layered fog banks, wispy mist puffs & motes)
    // ─────────────────────────────────────────────────────────────────────────

    fn spawn_mist_bank(&mut self, rect: Rect, prewarm: bool) -> Particle {
        let dir = if self.rng.f32() > 0.35 { 1.0 } else { -1.0 };
        let radius = self.rng.range(68.0, 138.0);
        Particle {
            pos: Pos2::new(
                if prewarm {
                    self.rng.range(rect.left() - 80.0, rect.right() + 80.0)
                } else if dir > 0.0 {
                    rect.left() - radius * 2.0
                } else {
                    rect.right() + radius * 2.0
                },
                self.rng.range(rect.top() + 20.0, rect.bottom() - 20.0),
            ),
            vel: Vec2::new(dir * self.rng.range(10.0, 26.0), self.rng.range(-3.0, 3.0)),
            size: radius,
            alpha: self.rng.range(0.032, 0.072),
            phase: self.rng.range(0.0, TAU),
            spin: 0.0,
            spin_speed: 0.0,
            life: 0.0,
            max_life: 1.0,
            variant: (self.rng.next_u64() % 3) as u8,
            foreground: false,
        }
    }

    fn spawn_mist_wisp(&mut self, rect: Rect, prewarm: bool) -> Particle {
        let is_puff = self.rng.f32() > 0.58;
        Particle {
            pos: Pos2::new(
                if prewarm {
                    self.rng.range(rect.left(), rect.right())
                } else {
                    rect.left() - self.rng.range(10.0, 48.0)
                },
                self.rng.range(rect.top(), rect.bottom()),
            ),
            vel: Vec2::new(
                if is_puff {
                    self.rng.range(18.0, 36.0)
                } else {
                    self.rng.range(24.0, 48.0)
                },
                self.rng.range(-6.0, 6.0),
            ),
            size: if is_puff {
                self.rng.range(26.0, 52.0)
            } else {
                self.rng.range(1.6, 3.4)
            },
            alpha: if is_puff {
                self.rng.range(0.035, 0.075)
            } else {
                self.rng.range(0.24, 0.48)
            },
            phase: self.rng.range(0.0, TAU),
            spin: 0.0,
            spin_speed: 0.0,
            life: 0.0,
            max_life: 1.0,
            variant: u8::from(is_puff),
            foreground: true,
        }
    }

    fn step_mist(&mut self, dt: f32, rect: Rect) {
        let t = self.time;
        for i in 0..self.particles.len() {
            let fg = self.particles[i].foreground;
            let bob = (t * 0.65 + self.particles[i].phase).sin() * 8.0;
            self.particles[i].pos.x += self.particles[i].vel.x * dt;
            self.particles[i].pos.y += (self.particles[i].vel.y + bob) * dt;
            if fg {
                if self.particles[i].pos.x > rect.right() + self.particles[i].size + 30.0 {
                    self.particles[i] = self.spawn_mist_wisp(rect, false);
                }
            } else {
                let r = self.particles[i].size * 2.1;
                if (self.particles[i].vel.x > 0.0 && self.particles[i].pos.x > rect.right() + r)
                    || (self.particles[i].vel.x < 0.0 && self.particles[i].pos.x < rect.left() - r)
                {
                    self.particles[i] = self.spawn_mist_bank(rect, false);
                }
            }
        }
    }

    fn paint_mist_bg(&self, painter: &egui::Painter) {
        for p in &self.particles {
            if p.foreground {
                continue;
            }
            let rgb = match p.variant {
                0 => (0x8A, 0xED, 0xE7),
                1 => (0xC8, 0xF7, 0xF4),
                _ => (0x1D, 0x66, 0x6E),
            };
            let a = alpha_u8(p.alpha);
            // Overlapping soft circles form an organic fog bank.
            let c = Color32::from_rgba_unmultiplied(rgb.0, rgb.1, rgb.2, a);
            painter.circle_filled(p.pos, p.size, c);
            painter.circle_filled(
                Pos2::new(p.pos.x + p.size * 0.58, p.pos.y + p.size * 0.12),
                p.size * 0.78,
                c,
            );
            painter.circle_filled(
                Pos2::new(p.pos.x - p.size * 0.54, p.pos.y + p.size * 0.18),
                p.size * 0.72,
                c,
            );
        }
    }

    fn paint_mist_fg(&self, painter: &egui::Painter) {
        for p in &self.particles {
            if !p.foreground {
                continue;
            }
            if p.variant == 1 {
                painter.circle_filled(
                    p.pos,
                    p.size,
                    Color32::from_rgba_unmultiplied(0xC8, 0xF7, 0xF4, alpha_u8(p.alpha)),
                );
            } else {
                let pulse = 0.7 + 0.3 * (self.time * 1.8 + p.phase).sin();
                painter.circle_filled(
                    p.pos,
                    p.size,
                    Color32::from_rgba_unmultiplied(0x8A, 0xED, 0xE7, alpha_u8(p.alpha * pulse)),
                );
            }
        }
    }

    // ─────────────────────────────────────────────────────────────────────────
    // 6: Gyomei Himejima — Stone (mineral silhouettes, shards, prayer dust)
    // ─────────────────────────────────────────────────────────────────────────

    fn spawn_stone_bg(&mut self, rect: Rect, prewarm: bool) -> Particle {
        Particle {
            pos: Pos2::new(
                self.rng.range(rect.left(), rect.right()),
                if prewarm {
                    self.rng.range(rect.top(), rect.bottom())
                } else {
                    rect.bottom() + self.rng.range(18.0, 44.0)
                },
            ),
            vel: Vec2::new(self.rng.range(-5.0, 5.0), self.rng.range(-18.0, -8.0)),
            size: self.rng.range(10.0, 22.0),
            alpha: self.rng.range(0.18, 0.34),
            phase: self.rng.range(0.0, TAU),
            spin: self.rng.range(0.0, TAU),
            spin_speed: self.rng.range(-0.55, 0.55),
            life: 0.0,
            max_life: 1.0,
            variant: (self.rng.next_u64() % 3) as u8,
            foreground: false,
        }
    }

    fn spawn_stone_fg(&mut self, rect: Rect, prewarm: bool) -> Particle {
        Particle {
            pos: Pos2::new(
                self.rng.range(rect.left(), rect.right()),
                if prewarm {
                    self.rng.range(rect.top(), rect.bottom())
                } else {
                    rect.bottom() + self.rng.range(10.0, 28.0)
                },
            ),
            vel: Vec2::new(self.rng.range(-9.0, 9.0), self.rng.range(-30.0, -13.0)),
            size: self.rng.range(3.2, 6.2),
            alpha: self.rng.range(0.28, 0.56),
            phase: self.rng.range(0.0, TAU),
            spin: self.rng.range(0.0, TAU),
            spin_speed: self.rng.range(-1.4, 1.4),
            life: 0.0,
            max_life: 1.0,
            variant: 0,
            foreground: true,
        }
    }

    fn step_stone(&mut self, dt: f32, rect: Rect) {
        let t = self.time;
        for i in 0..self.particles.len() {
            let fg = self.particles[i].foreground;
            let sway = (t * 0.8 + self.particles[i].phase).sin() * 6.0;
            self.particles[i].pos.x += (self.particles[i].vel.x + sway) * dt;
            self.particles[i].pos.y += self.particles[i].vel.y * dt;
            self.particles[i].spin += self.particles[i].spin_speed * dt;
            if self.particles[i].pos.y < rect.top() - 36.0 {
                let variant = self.particles[i].variant;
                if fg {
                    let mut p = self.spawn_stone_fg(rect, false);
                    p.variant = variant;
                    self.particles[i] = p;
                } else {
                    self.particles[i] = self.spawn_stone_bg(rect, false);
                }
            }
        }
    }

    fn paint_stone_bg(&self, painter: &egui::Painter) {
        for p in &self.particles {
            if p.foreground {
                continue;
            }
            let pts = polygon_shard_points(p.pos, p.size, p.spin, 6, p.variant);
            painter.add(Shape::convex_polygon(
                pts,
                Color32::from_rgba_unmultiplied(0x3B, 0x31, 0x24, alpha_u8(p.alpha)),
                Stroke::new(
                    1.0_f32,
                    Color32::from_rgba_unmultiplied(0xFA, 0xD1, 0x89, alpha_u8(p.alpha * 0.72)),
                ),
            ));
        }
    }

    fn paint_stone_fg(&self, painter: &egui::Painter) {
        for p in &self.particles {
            if !p.foreground {
                continue;
            }
            if p.variant == 0 {
                let pts = polygon_shard_points(p.pos, p.size, p.spin, 5, 1);
                painter.add(Shape::convex_polygon(
                    pts,
                    Color32::from_rgba_unmultiplied(0x61, 0x4E, 0x36, alpha_u8(p.alpha)),
                    Stroke::new(
                        0.8_f32,
                        Color32::from_rgba_unmultiplied(0xFA, 0xD1, 0x89, alpha_u8(p.alpha * 0.9)),
                    ),
                ));
            } else {
                let twinkle = 0.65 + 0.35 * (self.time * 2.5 + p.phase).sin();
                let r = p.size * 0.42;
                painter.circle_filled(
                    p.pos,
                    r * 2.2,
                    Color32::from_rgba_unmultiplied(
                        0xFA,
                        0xD1,
                        0x89,
                        alpha_u8(p.alpha * twinkle * 0.28),
                    ),
                );
                painter.circle_filled(
                    p.pos,
                    r,
                    Color32::from_rgba_unmultiplied(0xFF, 0xE6, 0xB0, alpha_u8(p.alpha * twinkle)),
                );
            }
        }
    }

    // ─────────────────────────────────────────────────────────────────────────
    // 7: Sanemi Shinazugawa — Wind (curved gale ribbons, tumbling leaves)
    // ─────────────────────────────────────────────────────────────────────────

    fn spawn_wind_ribbon(&mut self, rect: Rect, prewarm: bool) -> Ribbon {
        let max_life = self.rng.range(1.6, 3.0);
        let speed = self.rng.range(240.0, 420.0);
        let angle = self.rng.range(-0.22, -0.06);
        Ribbon {
            pos: Pos2::new(
                if prewarm {
                    self.rng.range(rect.left() - 120.0, rect.right())
                } else {
                    rect.left() - self.rng.range(140.0, 260.0)
                },
                self.rng.range(rect.top() + 10.0, rect.bottom() - 10.0),
            ),
            vel: Vec2::new(speed * angle.cos(), speed * angle.sin()),
            length: self.rng.range(110.0, 220.0),
            amp: self.rng.range(10.0, 24.0),
            freq: self.rng.range(0.028, 0.048),
            phase: self.rng.range(0.0, TAU),
            thickness: self.rng.range(1.4, 2.6),
            alpha: self.rng.range(0.18, 0.38),
            angle,
            life: if prewarm {
                self.rng.range(0.0, max_life)
            } else {
                0.0
            },
            max_life,
            variant: u8::from(self.rng.f32() > 0.48),
        }
    }

    fn spawn_wind_particle(&mut self, rect: Rect, prewarm: bool) -> Particle {
        let speed = self.rng.range(140.0, 290.0);
        Particle {
            pos: Pos2::new(
                if prewarm {
                    self.rng.range(rect.left(), rect.right())
                } else {
                    rect.left() - self.rng.range(16.0, 60.0)
                },
                self.rng.range(rect.top(), rect.bottom() + 40.0),
            ),
            vel: Vec2::new(speed, self.rng.range(-55.0, -10.0)),
            size: self.rng.range(4.5, 8.2),
            alpha: self.rng.range(0.32, 0.62),
            phase: self.rng.range(0.0, TAU),
            spin: self.rng.range(0.0, TAU),
            spin_speed: self.rng.range(4.5, 9.5),
            life: 0.0,
            max_life: 1.0,
            variant: 0,
            foreground: true,
        }
    }

    fn step_wind(&mut self, dt: f32, rect: Rect) {
        let t = self.time;
        for i in 0..self.ribbons.len() {
            self.ribbons[i].life += dt;
            let vel = self.ribbons[i].vel;
            self.ribbons[i].pos += vel * dt;
            if self.ribbons[i].life >= self.ribbons[i].max_life
                || self.ribbons[i].pos.x > rect.right() + self.ribbons[i].length
            {
                self.ribbons[i] = self.spawn_wind_ribbon(rect, false);
            }
        }
        for i in 0..self.particles.len() {
            let sway_y = (t * 4.0 + self.particles[i].phase).sin() * 34.0;
            self.particles[i].pos.x += self.particles[i].vel.x * dt;
            self.particles[i].pos.y += (self.particles[i].vel.y + sway_y) * dt;
            self.particles[i].spin += self.particles[i].spin_speed * dt;
            if self.particles[i].pos.x > rect.right() + 40.0
                || self.particles[i].pos.y < rect.top() - 40.0
            {
                let variant = self.particles[i].variant;
                let mut p = self.spawn_wind_particle(rect, false);
                p.variant = variant;
                self.particles[i] = p;
            }
        }
    }

    fn paint_wind_bg(&self, painter: &egui::Painter) {
        for r in &self.ribbons {
            let frac = (r.life / r.max_life).clamp(0.0, 1.0);
            let fade = (frac * PI).sin().max(0.0);
            let segs = 16usize;
            let rgb = if r.variant == 0 {
                (0x93, 0xF6, 0xAE)
            } else {
                (0x38, 0xB8, 0x6B)
            };
            let forward = Vec2::angled(r.angle);
            let perp = Vec2::new(-forward.y, forward.x);

            for s in 0..segs {
                let t0 = s as f32 / segs as f32;
                let t1 = (s + 1) as f32 / segs as f32;
                let d0 = t0 * r.length;
                let d1 = t1 * r.length;
                let off0 = (d0 * r.freq + self.time * 5.0 + r.phase).sin() * r.amp;
                let off1 = (d1 * r.freq + self.time * 5.0 + r.phase).sin() * r.amp;
                let p0 = r.pos + forward * d0 + perp * off0;
                let p1 = r.pos + forward * d1 + perp * off1;
                let taper = (t0 * PI).sin().max(0.0);
                let a = r.alpha * fade * taper;
                painter.line_segment(
                    [p0, p1],
                    Stroke::new(
                        (r.thickness * (0.4 + taper)).max(0.7),
                        Color32::from_rgba_unmultiplied(rgb.0, rgb.1, rgb.2, alpha_u8(a)),
                    ),
                );
            }
        }
    }

    fn paint_wind_fg(&self, painter: &egui::Painter) {
        for p in &self.particles {
            if p.variant == 0 {
                // Fast-tumbling emerald wind-blown leaf silhouette
                let pts = leaf_points(p.pos, p.size, p.spin);
                painter.add(Shape::convex_polygon(
                    pts,
                    Color32::from_rgba_unmultiplied(0x52, 0xC9, 0x7A, alpha_u8(p.alpha)),
                    Stroke::new(
                        0.6_f32,
                        Color32::from_rgba_unmultiplied(0xB8, 0xFA, 0xCA, alpha_u8(p.alpha * 0.8)),
                    ),
                ));
            } else {
                // Razor-thin pale-green wind streak
                let tail = p.pos - Vec2::new(p.size * 4.2, -p.size * 0.5);
                painter.line_segment(
                    [tail, p.pos],
                    Stroke::new(
                        1.0_f32,
                        Color32::from_rgba_unmultiplied(0x93, 0xF6, 0xAE, alpha_u8(p.alpha * 0.55)),
                    ),
                );
            }
        }
    }

    // ─────────────────────────────────────────────────────────────────────────
    // 8: Obanai Iguro — Serpent (slithering S-curve ribbons, diamond scale glints)
    // ─────────────────────────────────────────────────────────────────────────

    fn spawn_serpent_ribbon(&mut self, rect: Rect, prewarm: bool) -> Ribbon {
        let dir_right = self.rng.f32() > 0.45;
        let speed = self.rng.range(64.0, 128.0) * if dir_right { 1.0 } else { -1.0 };
        let length = self.rng.range(160.0, 260.0);
        Ribbon {
            pos: Pos2::new(
                if prewarm {
                    self.rng.range(rect.left(), rect.right())
                } else if dir_right {
                    rect.left() - length * 0.4
                } else {
                    rect.right() + length * 0.4
                },
                self.rng.range(rect.top() + 50.0, rect.bottom() - 50.0),
            ),
            vel: Vec2::new(speed, self.rng.range(-12.0, 12.0)),
            length,
            amp: self.rng.range(18.0, 34.0),
            freq: self.rng.range(0.028, 0.044),
            phase: self.rng.range(0.0, TAU),
            thickness: self.rng.range(5.5, 9.0),
            alpha: self.rng.range(0.22, 0.38),
            angle: if dir_right { 0.0 } else { PI },
            life: 0.0,
            max_life: 1.0,
            variant: 0,
        }
    }

    fn spawn_serpent_glint(&mut self, rect: Rect) -> Particle {
        Particle {
            pos: Pos2::new(
                self.rng.range(rect.left(), rect.right()),
                self.rng.range(rect.top(), rect.bottom()),
            ),
            vel: Vec2::new(self.rng.range(16.0, 42.0), self.rng.range(-14.0, 14.0)),
            size: self.rng.range(3.2, 6.2),
            alpha: self.rng.range(0.28, 0.56),
            phase: self.rng.range(0.0, TAU),
            spin: self.rng.range(0.0, TAU),
            spin_speed: self.rng.range(-1.2, 1.2),
            life: 0.0,
            max_life: self.rng.range(2.2, 4.0),
            variant: u8::from(self.rng.f32() > 0.5),
            foreground: true,
        }
    }

    fn step_serpent(&mut self, dt: f32, rect: Rect) {
        let t = self.time;
        for i in 0..self.ribbons.len() {
            let vel = self.ribbons[i].vel;
            self.ribbons[i].pos += vel * dt;
            let margin = self.ribbons[i].length + 60.0;
            if (self.ribbons[i].vel.x > 0.0 && self.ribbons[i].pos.x > rect.right() + margin)
                || (self.ribbons[i].vel.x < 0.0 && self.ribbons[i].pos.x < rect.left() - margin)
            {
                let v = self.ribbons[i].variant;
                let mut r = self.spawn_serpent_ribbon(rect, false);
                r.variant = v;
                self.ribbons[i] = r;
            }
        }
        for i in 0..self.particles.len() {
            self.particles[i].life += dt;
            let wave = (t * 2.4 + self.particles[i].phase).sin() * 20.0;
            self.particles[i].pos.x += self.particles[i].vel.x * dt;
            self.particles[i].pos.y += (self.particles[i].vel.y + wave) * dt;
            self.particles[i].spin += self.particles[i].spin_speed * dt;
            if self.particles[i].life >= self.particles[i].max_life
                || self.particles[i].pos.x > rect.right() + 24.0
            {
                self.particles[i] = self.spawn_serpent_glint(rect);
            }
        }
    }

    fn paint_serpent_bg(&self, painter: &egui::Painter) {
        for r in &self.ribbons {
            let dir = if r.vel.x >= 0.0 { 1.0_f32 } else { -1.0_f32 };
            let segs = 28usize;
            let mut spine = Vec::with_capacity(segs + 1);
            for s in 0..=segs {
                let u = s as f32 / segs as f32; // 0 = tail, 1 = head
                let dist = (1.0 - u) * r.length;
                let x = r.pos.x - dir * dist;
                let y = r.pos.y + (dist * r.freq - self.time * 4.2 + r.phase).sin() * r.amp;
                spine.push(Pos2::new(x, y));
            }

            let (body_rgb, edge_rgb) = if r.variant == 0 {
                ((0x67, 0x62, 0xC0), (0xB4, 0xC4, 0xFF))
            } else {
                ((0x4D, 0x52, 0xA8), (0xD2, 0xDA, 0xFF))
            };

            for s in 0..segs {
                let u = s as f32 / segs as f32;
                let taper = (u.powf(0.65) * (1.0 - (u - 0.86).max(0.0) * 4.0)).clamp(0.15, 1.0);
                let w = r.thickness * taper;
                let a = r.alpha * (0.2 + 0.8 * u);
                painter.line_segment(
                    [spine[s], spine[s + 1]],
                    Stroke::new(
                        w,
                        Color32::from_rgba_unmultiplied(
                            body_rgb.0,
                            body_rgb.1,
                            body_rgb.2,
                            alpha_u8(a),
                        ),
                    ),
                );
                // Crisp silver-indigo dorsal shimmer every segment
                if s % 2 == 0 {
                    painter.line_segment(
                        [spine[s], spine[s + 1]],
                        Stroke::new(
                            (w * 0.34).max(0.8),
                            Color32::from_rgba_unmultiplied(
                                edge_rgb.0,
                                edge_rgb.1,
                                edge_rgb.2,
                                alpha_u8(a * 0.85),
                            ),
                        ),
                    );
                }
            }

            // Glowing serpent head
            if let Some(&head) = spine.last() {
                painter.circle_filled(
                    head,
                    r.thickness * 0.95,
                    Color32::from_rgba_unmultiplied(
                        edge_rgb.0,
                        edge_rgb.1,
                        edge_rgb.2,
                        alpha_u8(r.alpha * 0.45),
                    ),
                );
                painter.circle_filled(
                    head,
                    r.thickness * 0.45,
                    Color32::from_rgba_unmultiplied(0xE8, 0xEE, 0xFF, alpha_u8(r.alpha * 1.4)),
                );
            }
        }
    }

    fn paint_serpent_fg(&self, painter: &egui::Painter) {
        for p in &self.particles {
            let frac = (p.life / p.max_life).clamp(0.0, 1.0);
            let fade = (frac * PI).sin().max(0.0);
            let a = p.alpha * fade;
            let rgb = if p.variant == 0 {
                (0xB4, 0xC4, 0xFF)
            } else {
                (0x88, 0x84, 0xE6)
            };
            let pts = diamond_points(p.pos, p.size, p.spin);
            painter.add(Shape::convex_polygon(
                pts,
                Color32::from_rgba_unmultiplied(rgb.0, rgb.1, rgb.2, alpha_u8(a * 0.68)),
                Stroke::new(
                    0.8_f32,
                    Color32::from_rgba_unmultiplied(0xE8, 0xEE, 0xFF, alpha_u8(a * 0.9)),
                ),
            ));
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Geometry & color helpers
// ─────────────────────────────────────────────────────────────────────────────

fn is_valid_rect(rect: Rect) -> bool {
    rect.is_finite() && rect.width() >= 10.0 && rect.height() >= 10.0
}

fn alpha_u8(alpha: f32) -> u8 {
    (alpha.clamp(0.0, 1.0) * 255.0).round() as u8
}

fn lerp_rgba(a: Color32, b: Color32, t: f32, alpha: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let mix = |x: u8, y: u8| -> u8 {
        ((x as f32) * (1.0 - t) + (y as f32) * t)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    Color32::from_rgba_unmultiplied(
        mix(a.r(), b.r()),
        mix(a.g(), b.g()),
        mix(a.b(), b.b()),
        alpha_u8(alpha),
    )
}

fn rotate_vec(v: Vec2, angle: f32) -> Vec2 {
    let (s, c) = angle.sin_cos();
    Vec2::new(v.x * c - v.y * s, v.x * s + v.y * c)
}

fn draw_ellipse_stroke(
    painter: &egui::Painter,
    center: Pos2,
    rx: f32,
    ry: f32,
    stroke: Stroke,
    segments: usize,
) {
    if rx <= 0.5 || ry <= 0.5 {
        return;
    }
    let pts: Vec<Pos2> = (0..segments)
        .map(|i| {
            let a = (i as f32 / segments as f32) * TAU;
            Pos2::new(center.x + a.cos() * rx, center.y + a.sin() * ry)
        })
        .collect();
    painter.add(Shape::closed_line(pts, stroke));
}

fn teardrop_points(pos: Pos2, s: f32) -> Vec<Pos2> {
    vec![
        Pos2::new(pos.x, pos.y - s * 1.45),
        Pos2::new(pos.x + s * 0.62, pos.y - s * 0.25),
        Pos2::new(pos.x + s * 0.78, pos.y + s * 0.35),
        Pos2::new(pos.x + s * 0.45, pos.y + s * 0.85),
        Pos2::new(pos.x, pos.y + s * 0.98),
        Pos2::new(pos.x - s * 0.45, pos.y + s * 0.85),
        Pos2::new(pos.x - s * 0.78, pos.y + s * 0.35),
        Pos2::new(pos.x - s * 0.62, pos.y - s * 0.25),
    ]
}

fn flame_tongue_points(pos: Pos2, w: f32, h: f32, wobble: f32) -> Vec<Pos2> {
    vec![
        Pos2::new(pos.x + wobble, pos.y - h * 0.58),
        Pos2::new(pos.x + w * 0.52 + wobble * 0.4, pos.y - h * 0.08),
        Pos2::new(pos.x + w * 0.56, pos.y + h * 0.30),
        Pos2::new(pos.x, pos.y + h * 0.50),
        Pos2::new(pos.x - w * 0.56, pos.y + h * 0.30),
        Pos2::new(pos.x - w * 0.52 + wobble * 0.4, pos.y - h * 0.08),
    ]
}

fn draw_starburst(
    painter: &egui::Painter,
    center: Pos2,
    s: f32,
    angle: f32,
    ray_color: Color32,
    core_color: Color32,
) {
    let inner = s * 0.22;
    let mut pts = Vec::with_capacity(8);
    for i in 0..8 {
        let a = angle + (i as f32) * (PI / 4.0);
        let r = if i % 2 == 0 { s } else { inner };
        pts.push(center + Vec2::angled(a) * r);
    }
    // Two overlapping rotated diamonds produce crisp 4-point rays.
    let d1 = vec![pts[0], pts[1], pts[4], pts[7]];
    let d2 = vec![pts[2], pts[3], pts[6], pts[5]];
    painter.add(Shape::convex_polygon(d1, ray_color, Stroke::NONE));
    painter.add(Shape::convex_polygon(d2, ray_color, Stroke::NONE));
    painter.circle_filled(center, (s * 0.22).max(1.1), core_color);
}

fn sakura_petal_points(pos: Pos2, s: f32, tumble_x: f32, spin: f32) -> Vec<Pos2> {
    let base = [
        Vec2::new(0.0, s * 0.95),
        Vec2::new(s * 0.58 * tumble_x, s * 0.25),
        Vec2::new(s * 0.52 * tumble_x, -s * 0.58),
        Vec2::new(s * 0.16 * tumble_x, -s * 0.90),
        Vec2::new(0.0, -s * 0.55), // classic sakura notch
        Vec2::new(-s * 0.16 * tumble_x, -s * 0.90),
        Vec2::new(-s * 0.52 * tumble_x, -s * 0.58),
        Vec2::new(-s * 0.58 * tumble_x, s * 0.25),
    ];
    base.into_iter()
        .map(|v| pos + rotate_vec(v, spin))
        .collect()
}

fn draw_heart(painter: &egui::Painter, center: Pos2, s: f32, color: Color32) {
    let r = s * 0.42;
    painter.circle_filled(
        Pos2::new(center.x - r * 0.72, center.y - r * 0.35),
        r,
        color,
    );
    painter.circle_filled(
        Pos2::new(center.x + r * 0.72, center.y - r * 0.35),
        r,
        color,
    );
    let tri = vec![
        Pos2::new(center.x - r * 1.56, center.y - r * 0.05),
        Pos2::new(center.x + r * 1.56, center.y - r * 0.05),
        Pos2::new(center.x, center.y + s * 0.85),
    ];
    painter.add(Shape::convex_polygon(tri, color, Stroke::NONE));
}

fn polygon_shard_points(pos: Pos2, s: f32, spin: f32, sides: usize, variant: u8) -> Vec<Pos2> {
    (0..sides)
        .map(|i| {
            let frac = i as f32 / sides as f32;
            let a = spin + frac * TAU;
            let jitter = match (i + variant as usize) % 3 {
                0 => 1.0,
                1 => 0.76,
                _ => 0.9,
            };
            pos + Vec2::angled(a) * (s * jitter)
        })
        .collect()
}

fn leaf_points(pos: Pos2, s: f32, spin: f32) -> Vec<Pos2> {
    let local = [
        Vec2::new(-s * 1.05, 0.0),
        Vec2::new(-s * 0.25, -s * 0.42),
        Vec2::new(s * 0.45, -s * 0.34),
        Vec2::new(s * 1.05, 0.0),
        Vec2::new(s * 0.45, s * 0.34),
        Vec2::new(-s * 0.25, s * 0.42),
    ];
    local
        .into_iter()
        .map(|v| pos + rotate_vec(v, spin))
        .collect()
}

fn diamond_points(pos: Pos2, s: f32, spin: f32) -> Vec<Pos2> {
    let local = [
        Vec2::new(0.0, -s),
        Vec2::new(s * 0.62, 0.0),
        Vec2::new(0.0, s),
        Vec2::new(-s * 0.62, 0.0),
    ];
    local
        .into_iter()
        .map(|v| pos + rotate_vec(v, spin))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_active_only_for_hashira_themes() {
        for idx in 0..9 {
            assert!(
                HashiraEffects::new(idx).is_active(),
                "theme {idx} should be active"
            );
        }
        for idx in 9..17 {
            assert!(
                !HashiraEffects::new(idx).is_active(),
                "theme {idx} should be idle"
            );
        }
    }

    #[test]
    fn steps_all_hashira_themes_cleanly_for_120_frames() {
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(760.0, 656.0));
        for idx in 0..9 {
            let mut fx = HashiraEffects::new(idx);
            for _ in 0..120 {
                fx.step(0.016, rect);
            }
            let total = fx.particles.len() + fx.rings.len() + fx.ribbons.len();
            assert!(total > 0, "theme {idx} should have active elements");
            for p in &fx.particles {
                assert!(p.pos.is_finite(), "theme {idx} particle pos not finite");
                assert!(
                    p.pos.x > -400.0 && p.pos.x < 1200.0 && p.pos.y > -400.0 && p.pos.y < 1200.0,
                    "theme {idx} particle drifted out of bounds: {:?}",
                    p.pos
                );
            }
            for r in &fx.rings {
                assert!(r.center.is_finite() && r.radius.is_finite());
            }
            for rb in &fx.ribbons {
                assert!(rb.pos.is_finite());
            }
        }
    }

    #[test]
    fn set_theme_switches_and_clears_idle_pools() {
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(760.0, 656.0));
        let mut fx = HashiraEffects::new(0);
        fx.step(0.016, rect);
        assert!(!fx.particles.is_empty());

        fx.set_theme(1);
        assert!(fx.is_active());
        assert!(!fx.particles.is_empty());

        fx.set_theme(9);
        assert!(!fx.is_active());
        assert!(fx.particles.is_empty());
        assert!(fx.rings.is_empty());
        assert!(fx.ribbons.is_empty());

        fx.set_theme(10);
        assert!(!fx.is_active());
        fx.step(0.016, rect);
        assert!(fx.particles.is_empty());
    }
}
