//! One round. Time is in seconds and positions are in the 800 × 500 playfield.

pub const WIDTH: f32 = 800.0;
pub const HEIGHT: f32 = 500.0;
pub const GOAL: u8 = 12;
pub const LIVES: u8 = 3;
pub const DECK: f32 = 390.0;
const LANDING: f32 = DECK - 24.0;
const HALF_BOAT: f32 = 56.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    #[default]
    Title,
    Sailing,
    Won,
    Lost,
}

pub struct Game {
    pub phase: Phase,
    pub caught: u8,
    pub lives: u8,
    pub boat: f32,
    pub lantern: [f32; 2],
    pub flash: Option<(f32, bool, f32)>,
    pub clock: f32,
    aim: f32,
    start: f32,
    drift: f32,
    flight: f32,
    seed: u32,
}

impl Game {
    pub fn new() -> Self {
        Self {
            phase: Phase::Title,
            caught: 0,
            lives: LIVES,
            boat: WIDTH / 2.0,
            lantern: [120.0, 164.0],
            flash: None,
            clock: 0.0,
            aim: WIDTH / 2.0,
            start: 0.0,
            drift: 0.0,
            flight: 0.0,
            seed: 72,
        }
    }

    pub fn steer(&mut self, x: f32, pressed: bool) {
        if self.phase != Phase::Sailing {
            if !pressed {
                return;
            }
            self.phase = Phase::Sailing;
            self.caught = 0;
            self.lives = LIVES;
            self.flash = None;
            self.boat = WIDTH / 2.0;
            self.release();
        }
        self.aim = x.clamp(HALF_BOAT, WIDTH - HALF_BOAT);
    }

    fn release(&mut self) {
        self.seed = self
            .seed
            .wrapping_mul(1_664_525)
            .wrapping_add(1_013_904_223);
        // Alternate sides of the bay. Leave room for a gust in either direction.
        let x = 112.0 + ((self.seed >> 16) % 238) as f32;
        self.start = if self.seed & 1 == 0 { WIDTH - x } else { x };
        self.drift = if self.seed & 2 == 0 { -42.0 } else { 42.0 };
        self.lantern = [self.start, 74.0];
        self.flight = 0.0;
    }

    pub fn advance(&mut self, dt: f32) {
        self.clock = (self.clock + dt) % (std::f32::consts::TAU * 10.0);
        if let Some((_, _, age)) = &mut self.flash {
            *age += dt;
            if *age > 0.45 {
                self.flash = None;
            }
        }
        if self.phase != Phase::Sailing {
            self.lantern = [120.0, 164.0 + 8.0 * (self.clock * 2.0).sin()];
            return;
        }
        let mut left = dt;
        while self.phase == Phase::Sailing && left > 0.0 {
            left = self.advance_flight(left);
        }
    }

    // A single tick can include the end of this flight and the start of the next.
    fn advance_flight(&mut self, dt: f32) -> f32 {
        let speed = 104.0 + f32::from(self.caught) * 11.0;
        let gravity = 100.0;
        // Solve the crossing time so a slow frame cannot move a catch past the boat.
        let duration = 2.0 * (LANDING - 74.0)
            / (speed + (speed * speed + 2.0 * gravity * (LANDING - 74.0)).sqrt());
        let step = dt.min(duration - self.flight);
        self.boat += (self.aim - self.boat).clamp(-820.0 * step, 820.0 * step);
        self.flight = (self.flight + dt).min(duration);
        let t = self.flight;
        self.lantern = [
            self.start + self.drift * (t * 3.0).sin(),
            74.0 + speed * t + gravity * t * t / 2.0,
        ];
        if t < duration {
            return 0.0;
        }
        let x = self.lantern[0];
        let caught = (self.boat - x).abs() <= HALF_BOAT;
        let left = dt - step;
        self.flash = (left <= 0.45).then_some((x, caught, left));
        if caught {
            self.caught += 1;
        } else {
            self.lives -= 1;
        }
        if self.caught == GOAL {
            self.phase = Phase::Won;
        } else if self.lives == 0 {
            self.phase = Phase::Lost;
        } else {
            self.release();
        }
        if self.phase != Phase::Sailing {
            self.lantern = [120.0, 164.0];
        }
        left
    }
}
