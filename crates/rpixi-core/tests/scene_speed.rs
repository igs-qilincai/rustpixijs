//! How long the scene needs for many sprites. There is no verdict, so this only runs on request:
//!
//! `cargo test --release -p rpixi-core --test scene_speed -- --ignored --nocapture`
//!
//! In Chrome:
//!
//! `node tests/visual/run.mjs test --release -p rpixi-core --test scene_speed -- --include-ignored`

use rpixi_core::interface::{
    FrameInput, FrameReport, NodeId, NodeKind, Texture, TextureDescriptor, TextureFrame,
};
use rpixi_core::math::Point;
use rpixi_core::scene::{Scene, Sprite};
use rpixi_core::shapes::Rectangle;

const SPRITES: usize = 100_000;
const FRAMES: usize = 60;

#[cfg(target_arch = "wasm32")]
mod platform {
    use wasm_bindgen::prelude::wasm_bindgen;

    wasm_bindgen_test::wasm_bindgen_test_configure!(run_in_browser);

    #[wasm_bindgen]
    extern "C" {
        /// In milliseconds.
        #[wasm_bindgen(js_namespace = performance)]
        pub fn now() -> f64;

        #[wasm_bindgen(js_name = eval)]
        fn run_script(code: &str);
    }

    /// Writes to where the test runner reads the results.
    pub fn print(line: &str) {
        let line = format!("{line}\n");
        run_script(&format!(
            "document.getElementById('output').append({line:?})"
        ));
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod platform {
    use std::sync::LazyLock;
    use std::time::Instant;

    static START: LazyLock<Instant> = LazyLock::new(Instant::now);

    /// In milliseconds.
    pub fn now() -> f64 {
        START.elapsed().as_secs_f64() * 1000.0
    }

    pub fn print(line: &str) {
        println!("{line}");
    }
}

use platform::now;

macro_rules! print {
    ($($argument:tt)*) => { platform::print(&format!($($argument)*)) };
}

struct Stage {
    scene: Scene,
    root: NodeId,
    sprites: Vec<NodeId>,
    texture: Texture,
    random: u64,
}

impl Stage {
    fn new(sprites: usize) -> Self {
        let mut scene = Scene::new();
        let pixels = vec![255; 4 * 16 * 16];
        let id = scene
            .textures
            .create(TextureDescriptor::new(16, 16), pixels)
            .unwrap();
        let root = scene.create(NodeKind::Container);
        let mut stage = Self {
            scene,
            root,
            sprites: Vec::new(),
            texture: Texture::from(id),
            random: 1,
        };
        for _ in 0..sprites {
            let sprite = stage.add_sprite();
            stage.sprites.push(sprite);
        }
        stage
    }

    fn texture(&mut self, width: u32, height: u32) -> Texture {
        let pixels = vec![255; 4 * (width * height) as usize];
        let descriptor = TextureDescriptor::new(width, height);
        Texture::from(self.scene.textures.create(descriptor, pixels).unwrap())
    }

    /// Gives all sprites the next texture in every frame.
    fn measure_textures(&mut self, name: &str, textures: &[Texture]) {
        let mut frame = 0;
        self.measure(name, |stage| {
            frame += 1;
            for &sprite in &stage.sprites {
                let texture = textures[frame % textures.len()].clone();
                let sprite = stage.scene.view_mut::<Sprite>(sprite);
                sprite.unwrap().set_texture(texture);
            }
        });
    }

    /// Below 1.
    fn random(&mut self) -> f32 {
        self.random = self.random.wrapping_mul(6_364_136_223_846_793_005) + 1;
        (self.random >> 40) as f32 / (1 << 24) as f32
    }

    fn position(&mut self) -> Point {
        Point::new(self.random() * 5000.0, self.random() * 5000.0)
    }

    fn add_sprite(&mut self) -> NodeId {
        let sprite = self.scene.create(Sprite::new(self.texture.clone()));
        let position = self.position();
        self.scene.set_position(sprite, position).unwrap();
        self.scene.add_child(self.root, sprite).unwrap();
        sprite
    }

    fn update(&mut self, root: NodeId) -> FrameReport {
        let report = self.scene.update(&FrameInput {
            root,
            resolution: 1.0,
            delta_ms: 16.0,
        });
        assert!(report.errors.is_empty());
        report
    }

    /// Measures frames with a change before each of them.
    fn measure(&mut self, name: &str, mut change: impl FnMut(&mut Self)) {
        let (mut changes, mut updates) = (Vec::new(), Vec::new());
        self.update(self.root);
        for _ in 0..FRAMES {
            let start = now();
            change(self);
            let changed = now();
            self.update(self.root);
            updates.push(now() - changed);
            changes.push(changed - start);
        }
        let total: Vec<_> = changes.iter().zip(&updates).map(|(a, b)| a + b).collect();
        let (changes, updates, total) = (median(changes), median(updates), median(total));
        print!("{name:<44} {changes:>9.3} {updates:>9.3} {total:>9.3}");
    }
}

fn median(mut times: Vec<f64>) -> f64 {
    times.sort_unstable_by(f64::total_cmp);
    times[times.len() / 2]
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
#[ignore = "takes long and has no verdict"]
fn speed_of_large_scenes() {
    let start = now();
    let mut stage = Stage::new(SPRITES);
    let created = now();
    stage.update(stage.root);
    let updated = now();
    print!(
        "{:<44} {:>9} {:>9} {:>9}",
        "median, in ms", "change", "update", "both"
    );
    let times = [created - start, updated - created, updated - start];
    print!(
        "{:<44} {:>9.3} {:>9.3} {:>9.3}",
        "create, first frame", times[0], times[1], times[2]
    );

    stage.measure("nothing changes", |_| {});
    let mut offset = 0;
    stage.measure("move 1 %", |stage| {
        offset = (offset + 1) % 100;
        for index in (offset..SPRITES).step_by(100) {
            let position = stage.position();
            stage
                .scene
                .set_position(stage.sprites[index], position)
                .unwrap();
        }
    });
    stage.measure("move all", |stage| {
        for index in 0..SPRITES {
            let position = stage.position();
            stage
                .scene
                .set_position(stage.sprites[index], position)
                .unwrap();
        }
    });
    stage.measure("rotate all", |stage| {
        for index in 0..SPRITES {
            let rotation = stage.random();
            stage
                .scene
                .set_rotation(stage.sprites[index], rotation)
                .unwrap();
        }
    });
    stage.measure("move and rotate all", |stage| {
        for index in 0..SPRITES {
            let (sprite, position) = (stage.sprites[index], stage.position());
            let rotation = stage.random();
            stage.scene.set_position(sprite, position).unwrap();
            stage.scene.set_rotation(sprite, rotation).unwrap();
        }
    });
    for sprite in stage.sprites.clone() {
        stage.scene.set_rotation(sprite, 0.0).unwrap();
    }
    stage.measure("tint and fade 1 %", |stage| {
        for index in (0..SPRITES).step_by(100) {
            let (sprite, alpha) = (stage.sprites[index], stage.random());
            stage.scene.set_alpha(sprite, alpha).unwrap();
            stage
                .scene
                .set_tint(sprite, [(alpha * 255.0) as u8, 0, 0])
                .unwrap();
        }
    });
    stage.measure("move the root", |stage| {
        let position = stage.position();
        stage.scene.set_position(stage.root, position).unwrap();
    });
    stage.measure("delete 1 % and add as many", |stage| {
        for _ in 0..SPRITES / 100 {
            let index = (stage.random() * SPRITES as f32) as usize;
            stage.scene.destroy(stage.sprites[index]).unwrap();
            stage.sprites[index] = stage.add_sprite();
        }
    });
    stage.measure("detach 1 % and add them again", |stage| {
        for _ in 0..SPRITES / 100 {
            let index = (stage.random() * SPRITES as f32) as usize;
            stage.scene.detach(stage.sprites[index]).unwrap();
            stage
                .scene
                .add_child(stage.root, stage.sprites[index])
                .unwrap();
        }
    });
    stage.measure("hide 1 %, show as many", |stage| {
        for index in (0..SPRITES).step_by(100) {
            let visible = stage.scene.visible(stage.sprites[index]);
            stage
                .scene
                .set_visible(stage.sprites[index], !visible)
                .unwrap();
        }
    });
    for sprite in stage.sprites.clone() {
        stage.scene.set_visible(sprite, true).unwrap();
    }

    let scatter = |stage: &mut Stage| {
        for index in 0..SPRITES {
            let position = stage.position();
            stage
                .scene
                .set_position(stage.sprites[index], position)
                .unwrap();
        }
        stage.update(stage.root);
    };
    let (mut by, mut by_key, mut frame) = (Vec::new(), Vec::new(), Vec::new());
    for _ in 0..10 {
        scatter(&mut stage);
        let start = now();
        stage
            .scene
            .sort_children_by(stage.root, |scene, a, b| {
                scene.position(a).y.total_cmp(&scene.position(b).y)
            })
            .unwrap();
        by.push(now() - start);
        scatter(&mut stage);
        let start = now();
        let key = |scene: &Scene, child| scene.position(child).y;
        stage.scene.sort_children_by_key(stage.root, key).unwrap();
        let sorted = now();
        stage.update(stage.root);
        by_key.push(sorted - start);
        frame.push(now() - sorted);
    }
    let (by, by_key, frame) = (median(by), median(by_key), median(frame));
    print!(
        "{:<44} {by:>9.3} {frame:>9.3} {:>9.3}",
        "sort_children_by y",
        by + frame
    );
    print!(
        "{:<44} {by_key:>9.3} {frame:>9.3} {:>9.3}",
        "sort_children_by_key y",
        by_key + frame
    );

    // Handlers of events can draw other roots between the frames.
    for is_inside in [true, false] {
        let small = stage.scene.create(NodeKind::Container);
        for _ in 0..10 {
            let sprite = stage.scene.create(Sprite::new(stage.texture.clone()));
            stage.scene.add_child(small, sprite).unwrap();
        }
        if is_inside {
            stage.scene.add_child(stage.root, small).unwrap();
        }
        let (mut large_times, mut small_times) = (Vec::new(), Vec::new());
        for _ in 0..FRAMES {
            let start = now();
            stage.update(small);
            let between = now();
            stage.update(stage.root);
            large_times.push(now() - between);
            small_times.push(between - start);
        }
        let (large, small) = (median(large_times), median(small_times));
        let place = if is_inside { "inside" } else { "outside" };
        print!("small root {place:<33} {:>9} {small:>9.3}", "");
        print!("large root after that {:<22} {:>9} {large:>9.3}", "", "");
    }

    let mut times = [Vec::new(), Vec::new()];
    for (all, times) in times.iter_mut().enumerate() {
        for _ in 0..FRAMES {
            let point = stage.position();
            let start = now();
            if all == 1 {
                stage.scene.hit_test_all(stage.root, point).unwrap();
            } else {
                stage.scene.hit_test(stage.root, point).unwrap();
            }
            times.push(now() - start);
        }
    }
    let [one, all] = times.map(median);
    print!("{:<44} {one:>9.3}", "hit_test, nothing interactive");
    print!("{:<44} {all:>9.3}", "hit_test_all, nothing interactive");

    let start = now();
    stage.scene.destroy(stage.root).unwrap();
    print!("{:<44} {:>9.3}", "delete everything", now() - start);
}

/// Containers in chains of 50, each with a sprite.
#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
#[ignore = "takes long and has no verdict"]
fn speed_of_deep_trees() {
    print!(
        "{:<44} {:>9} {:>9} {:>9}",
        "median, in ms", "change", "update", "both"
    );
    let mut stage = Stage::new(0);
    let mut containers = Vec::new();
    let mut parent = stage.root;
    for index in 0..10_000 {
        if index % 50 == 0 {
            parent = stage.root;
        }
        let container = stage.scene.create(NodeKind::Container);
        stage.scene.add_child(parent, container).unwrap();
        let sprite = stage.scene.create(Sprite::new(stage.texture.clone()));
        stage.scene.add_child(container, sprite).unwrap();
        containers.push(container);
        parent = container;
    }
    for percent in [0, 1, 100] {
        let name = format!("10,000 in chains, rotate {percent} %");
        let mut offset = 0;
        stage.measure(&name, |stage| {
            offset += 1;
            for (index, container) in containers.iter().enumerate() {
                if (index + offset) % 100 < percent {
                    let rotation = stage.random() * 0.1;
                    stage.scene.set_rotation(*container, rotation).unwrap();
                }
            }
        });
    }
}

/// Animations do this.
#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
#[ignore = "takes long and has no verdict"]
fn speed_of_other_textures() {
    print!(
        "{:<44} {:>9} {:>9} {:>9}",
        "median, in ms", "change", "update", "both"
    );
    let mut stage = Stage::new(10_000);
    let sources = [stage.texture(32, 24), stage.texture.clone()];
    let parts = [0.0, 16.0].map(|x| {
        let frame = TextureFrame {
            frame: Some(Rectangle::new(x, 0.0, 16.0, 16.0)),
            ..TextureFrame::default()
        };
        Texture::new(sources[0].source(), frame)
    });
    stage.measure_textures("10,000 sprites, other source", &sources);
    stage.measure_textures("10,000 sprites, other part", &parts);
    for &sprite in &stage.sprites {
        stage.scene.set_width(sprite, 30.0).unwrap();
        stage.scene.set_height(sprite, 40.0).unwrap();
    }
    stage.measure_textures("10,000 sprites that keep their size", &sources);
    for _ in 0..1000 {
        let group = stage.scene.create(NodeKind::Container);
        stage.scene.set_render_group(group, true).unwrap();
        stage.scene.add_child(stage.root, group).unwrap();
        let sprite = stage.scene.create(Sprite::new(stage.texture.clone()));
        stage.scene.add_child(group, sprite).unwrap();
    }
    stage.measure_textures("the same beside 1,000 render groups", &sources);

    let mut stage = Stage::new(1000);
    let many: Vec<_> = (0..500).map(|_| stage.texture(16, 16)).collect();
    stage.measure_textures("1,000 sprites, 500 sources in turn", &many);
    let mut stage = Stage::new(1000);
    let source = stage.texture.source();
    stage.measure("1,000 sprites, always new textures", |stage| {
        for &sprite in &stage.sprites {
            let sprite = stage.scene.view_mut::<Sprite>(sprite);
            sprite.unwrap().set_texture(Texture::from(source));
        }
    });
}
