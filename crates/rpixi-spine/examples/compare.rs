//! Draws skeletons for `compare/run.mjs`, which compares them with PixiJS and the official runtime: on the desktop as a
//! command that reads a job and writes the pictures, and as the web build for `compare/rpixi.mjs`.

use std::error::Error;
use std::time::Duration;

use rpixi::assets::{AssetStores, Assets, LoadOptions};
use rpixi_core::interface::{
    BlendMode, CaptureOptions, FrameInput, NodeKind, Renderer, RendererInfo, TextureDescriptor,
    TextureId,
};
use rpixi_core::scene::{Scene, Sprite};
use rpixi_render::gpu::GpuOptions;
use rpixi_render::{RendererOptions, WgpuRenderer, wgpu};
use rpixi_spine::{SlotMesh, SlotObjectOptions, Spine, SpineData};
use serde::{Deserialize, Serialize};

/// A skeleton and what to draw of it. The paths are relative to the official examples.
#[derive(Deserialize)]
struct Job {
    skeleton: String,
    atlas: String,
    /// Width and height of the pictures.
    size: u32,
    /// Red, green and blue.
    background: [u8; 3],
    /// Time between two updates, in seconds.
    step: f32,
    runs: Vec<Run>,
}

#[derive(Deserialize)]
struct Run {
    animation: String,
    skins: Vec<String>,
    /// Scale and position.
    transform: [f32; 3],
    /// Numbers of the updates after which to draw.
    shots: Vec<u32>,
    objects: Vec<Square>,
}

/// Something in a slot.
#[derive(Deserialize)]
struct Square {
    slot: usize,
    size: f32,
    color: [u8; 3],
    /// Only there while the slot has an attachment.
    follow: bool,
    #[serde(default)]
    tint: bool,
}

/// See `compare/shots.mjs`.
#[derive(Serialize)]
struct Shot {
    width: u32,
    height: u32,
    bones: Vec<Option<[f32; 6]>>,
    order: Vec<usize>,
    attachments: Vec<Option<String>>,
    slots: Vec<Slot>,
}

#[derive(Serialize)]
struct Slot {
    slot: usize,
    page: usize,
    blend: &'static str,
    color: [f32; 4],
    dark: Option<[f32; 3]>,
    vertices: usize,
    indices: usize,
    triangles: Vec<u32>,
    area: f32,
}

struct Player {
    renderer: WgpuRenderer,
    scene: Scene,
    white: TextureId,
    assets: Assets,
    work: Option<(Job, SpineData)>,
}

impl Player {
    async fn open(backends: wgpu::Backends) -> Result<Self, Box<dyn Error>> {
        let options = RendererOptions {
            gpu: GpuOptions {
                backends,
                ..GpuOptions::default()
            },
            ..RendererOptions::default()
        };
        let mut renderer = WgpuRenderer::new(options).await?;
        rpixi_spine::register(renderer.extensions());
        let assets = Assets::new();
        rpixi_spine::add_parsers(&assets);
        let mut scene = Scene::new();
        let white = scene
            .textures
            .create(TextureDescriptor::new(1, 1), vec![255; 4])?;
        Ok(Self {
            renderer,
            scene,
            white,
            assets,
            work: None,
        })
    }

    fn info(&self) -> &RendererInfo {
        self.renderer.info()
    }

    /// Forgets the job before. `examples` is the address of the official examples, with a slash at the end.
    async fn load(&mut self, job: &str, examples: &str) -> Result<(), Box<dyn Error>> {
        let job: Job = serde_json::from_str(job)?;
        if let Some((old, _)) = self.work.take() {
            let names = [old.skeleton, old.atlas];
            let unloading = self.assets.unload_all(names);
            let stores = AssetStores::new(&mut self.scene.textures);
            self.assets.complete(stores, unloading).await?;
        }
        let files = [&job.skeleton, &job.atlas];
        let files = files.map(|path| (path.as_str(), format!("{examples}{path}")));
        let loading = self.assets.load_all(files, LoadOptions::default());
        let stores = AssetStores::new(&mut self.scene.textures);
        self.assets.complete(stores, loading).await?;
        let data = SpineData::from_assets(&self.assets, &job.skeleton, &job.atlas)?;
        self.work = Some((job, data));
        Ok(())
    }

    /// All shots of a run, packed.
    async fn draw(&mut self, run: usize) -> Result<Vec<u8>, Box<dyn Error>> {
        let (job, data) = self.work.as_ref().ok_or("nothing is loaded")?;
        let run = job.runs.get(run).ok_or("there is no such run")?;
        let scene = &mut self.scene;
        let root = scene.create(NodeKind::Container);
        let mut spine = Spine::new(data);
        if !run.skins.is_empty() {
            let skins: Vec<_> = run.skins.iter().map(String::as_str).collect();
            spine.set_skins(&skins)?;
        }
        spine.play(0, &run.animation, true)?;
        let node = scene.create_view(spine);
        scene.add_child(root, node)?;
        let [scale, x, y] = run.transform;
        scene.set_scale(node, (scale, scale))?;
        scene.set_position(node, (x, y))?;

        for square in &run.objects {
            let mut sprite = Sprite::new(self.white);
            sprite.set_anchor((0.5, 0.5).into());
            let sprite = scene.create(sprite);
            scene.set_size(sprite, (square.size, square.size))?;
            scene.set_tint(sprite, square.color)?;
            let holder = scene.create(NodeKind::Container);
            scene.add_child(holder, sprite)?;
            let options = SlotObjectOptions {
                follow_attachment: square.follow,
                follow_slot_color: square.tint,
            };
            Spine::add_slot_object(scene, node, square.slot, holder, options)?;
        }

        let [red, green, blue] = job.background.map(|channel| f32::from(channel) / 255.0);
        let options = CaptureOptions {
            width: job.size,
            height: job.size,
            clear: [red, green, blue, 1.0],
            transform: None,
            antialias: false,
            timeout: Duration::from_secs(60),
        };
        let mut packed = Vec::new();
        for number in 0..=run.shots.last().copied().unwrap_or_default() {
            let spine = scene.view_mut::<Spine>(node).ok_or("the node is gone")?;
            spine.update(if number == 0 { 0.0 } else { job.step });
            if !run.shots.contains(&number) {
                continue;
            }
            let (slots, points) = geometry_of(spine);
            let bones = spine
                .data()
                .bones()
                .enumerate()
                .map(|(i, _)| {
                    spine
                        .bone_transform(i)
                        .map(|m| [m.a, m.b, m.c, m.d, m.tx, m.ty])
                })
                .collect();
            let order = spine.draw_order().to_vec();
            let attachments = spine
                .data()
                .slots()
                .enumerate()
                .map(|(i, _)| spine.attachment_name(i).map(str::to_owned))
                .collect();
            let report = scene.update(&FrameInput {
                root,
                resolution: 1.0,
                delta_ms: job.step * 1000.0,
            });
            if let Some(error) = report.errors.first() {
                return Err(error.to_string().into());
            }
            let mut frame = scene.render_frame().ok_or("there is no frame")?;
            let image = self.renderer.capture(&mut frame, &options).await?;
            let description = serde_json::to_vec(&Shot {
                width: image.width,
                height: image.height,
                bones,
                order,
                attachments,
                slots,
            })?;
            packed.extend(u32::try_from(description.len())?.to_le_bytes());
            packed.extend(description);
            packed.extend(image.pixels);
            packed.extend(points.iter().flat_map(|value| value.to_le_bytes()));
        }
        scene.destroy(root)?;
        Ok(packed)
    }
}

fn geometry_of(spine: &mut Spine) -> (Vec<Slot>, Vec<f32>) {
    let (mut slots, mut points) = (Vec::new(), Vec::new());
    spine.for_each_slot(|mesh| {
        slots.push(Slot {
            slot: mesh.slot,
            page: mesh.page,
            blend: match mesh.blend {
                BlendMode::Add => "add",
                BlendMode::Multiply => "multiply",
                BlendMode::Screen => "screen",
                _ => "normal",
            },
            color: mesh.color,
            dark: mesh.dark_color,
            vertices: mesh.positions.len(),
            indices: mesh.indices.len(),
            triangles: mesh.indices.to_vec(),
            area: area_of(&mesh),
        });
        for ([x, y], [u, v]) in mesh.positions.iter().zip(mesh.uvs) {
            points.extend([x, y, u, v]);
        }
    });
    (slots, points)
}

fn area_of(mesh: &SlotMesh<'_>) -> f32 {
    let (triangles, _) = mesh.indices.as_chunks::<3>();
    let areas = triangles.iter().map(|corners| {
        let [[ax, ay], [bx, by], [cx, cy]] = corners.map(|index| mesh.positions[index as usize]);
        ((bx - ax) * (cy - ay) - (cx - ax) * (by - ay)).abs() / 2.0
    });
    areas.sum()
}

/// Reads a job for each line, with the directory of the official examples as the only argument. Writes each run after its
/// length.
#[cfg(not(target_arch = "wasm32"))]
fn main() -> Result<(), Box<dyn Error>> {
    use std::io::Write;

    let examples = std::env::args().nth(1);
    let examples = examples.ok_or("usage: compare <directory of the official examples>")?;
    let mut player = pollster::block_on(Player::open(wgpu::Backends::PRIMARY))?;
    eprintln!("rpixi draws with {:?}", player.info().backend);
    let mut output = std::io::stdout().lock();
    for job in std::io::stdin().lines() {
        pollster::block_on(player.load(&job?, &format!("{examples}/")))?;
        let runs = player.work.as_ref().map_or(0, |(job, _)| job.runs.len());
        for run in 0..runs {
            let packed = pollster::block_on(player.draw(run))?;
            output.write_all(&u32::try_from(packed.len())?.to_le_bytes())?;
            output.write_all(&packed)?;
        }
        output.flush()?;
    }
    Ok(())
}

#[cfg(target_arch = "wasm32")]
fn main() {
    console_error_panic_hook::set_once();
}

#[cfg(target_arch = "wasm32")]
mod web {
    use rpixi_core::interface::Backend;
    use rpixi_render::wgpu::Backends;
    use wasm_bindgen::prelude::*;

    use super::Player;

    #[wasm_bindgen]
    pub struct Drawer(Player);

    fn failed(error: impl ToString) -> JsError {
        JsError::new(&error.to_string())
    }

    #[wasm_bindgen]
    impl Drawer {
        /// `webgl` or `webgpu`.
        pub async fn open(backend: &str) -> Result<Drawer, JsError> {
            let (backends, expected) = match backend {
                "webgl" => (Backends::GL, Backend::WebGl2),
                _ => (Backends::BROWSER_WEBGPU, Backend::WebGpu),
            };
            let player = Player::open(backends).await.map_err(failed)?;
            let found = &player.info().backend;
            if *found != expected {
                return Err(failed(format!("it draws with {found:?}")));
            }
            Ok(Self(player))
        }

        pub async fn load(&mut self, job: String, examples: String) -> Result<(), JsError> {
            self.0.load(&job, &examples).await.map_err(failed)
        }

        pub async fn draw(&mut self, run: usize) -> Result<Vec<u8>, JsError> {
            self.0.draw(run).await.map_err(failed)
        }
    }
}
