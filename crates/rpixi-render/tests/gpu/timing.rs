//! Times of passes, which only the desktop can note.

use std::sync::{Mutex, PoisonError};

use rpixi_core::interface::TextureDescriptor;
use rpixi_core::scene::Sprite;
use rpixi_render::filter::AlphaFilter;
use rpixi_render::gpu::Gpu;
use rpixi_render::wgpu::{Backends, Features};
use rpixi_render::{RendererOptions, WgpuRenderer};

use crate::harness::*;
use crate::world::World;

fn options_with(features: Features) -> RendererOptions<'static> {
    let mut options = options(Backends::all());
    options.gpu.optional_features = features;
    options
}

async fn world(features: Features) -> World {
    let mut world = World::with(options_with(features)).await;
    world.with_effects([None, None, None]);
    world
}

/// One after the other, because they would need too many sets of queries together.
fn alone(test: impl Future<Output = ()>) {
    static TURN: Mutex<()> = Mutex::new(());
    let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    block_on(test);
}

fn gpu(renderer: &WgpuRenderer) -> Gpu {
    renderer.gpu().clone()
}

#[test]
#[cfg_attr(not(target_os = "macos"), ignore = "needs a GPU")]
fn every_pass_has_its_times() {
    alone(async {
        let mut world = world(Features::TIMESTAMP_QUERY).await;
        let id = world.target(16, 16);
        let gpu = gpu(&world.renderer);
        world.render_to(id).unwrap();
        assert!(gpu.time_next_pass().is_none());
        assert_eq!(gpu.take_pass_times().unwrap(), [[0.0; 2]; 0]);

        // More than fit into one set of queries.
        assert!(gpu.time_passes());
        let mut firsts = Vec::new();
        while gpu.timed_passes() < 5000 {
            let before = gpu.timed_passes();
            firsts.push(before);
            world.render_to(id).unwrap();
            let passes = world.renderer.stats().passes as usize;
            assert!(passes > 5);
            assert_eq!(gpu.timed_passes() - before, passes);
        }
        let count = gpu.timed_passes();
        let times = gpu.take_pass_times().unwrap();
        assert_eq!(times.len(), count);
        assert!(times.iter().all(|[began, ended]| began <= ended));
        let begun: Vec<f64> = firsts.iter().map(|&first| times[first][0]).collect();
        assert_eq!(begun[0], 0.0);
        assert!(begun.is_sorted_by(|a, b| a < b), "{begun:?}");

        // That was all.
        world.render_to(id).unwrap();
        assert_eq!(gpu.timed_passes(), 0);
        assert!(gpu.take_pass_times().unwrap().is_empty());
        assert_eq!(gpu.take_errors(), [""; 0]);
    });
}

/// The statistics do not count them.
#[test]
#[cfg_attr(not(target_os = "macos"), ignore = "needs a GPU")]
fn passes_for_mipmaps_are_timed() {
    alone(async {
        let mut world = World::with(options_with(Features::TIMESTAMP_QUERY)).await;
        let descriptor = TextureDescriptor {
            mip_level_count: 3,
            generate_mipmaps: true,
            ..TextureDescriptor::new(4, 4)
        };
        let image = world.scene.textures.create(descriptor, vec![255; 64]);
        world.add(world.root, Sprite::new(image.unwrap()));
        let id = world.target(16, 16);
        let gpu = gpu(&world.renderer);
        for generated in [2, 0] {
            assert!(gpu.time_passes());
            world.render_to(id).unwrap();
            let passes = world.renderer.stats().passes as usize;
            assert_eq!(gpu.timed_passes(), passes + generated);
            assert_eq!(gpu.take_pass_times().unwrap().len(), passes + generated);
        }
    });
}

/// Which changes neither what is counted nor what is timed.
#[test]
#[cfg_attr(not(target_os = "macos"), ignore = "needs a GPU")]
fn passes_of_several_submissions_are_timed() {
    alone(async {
        let mut world = World::with(options_with(Features::TIMESTAMP_QUERY)).await;
        let count = 3000;
        for index in 0..count {
            let area = [(index % 16) as f32, (index / 16 % 16) as f32, 1.0, 1.0];
            let node = world.rect(world.root, area, 0xffffff);
            world.filter(node, [AlphaFilter::new(0.5).filter()]);
        }
        let id = world.target(16, 16);
        let gpu = gpu(&world.renderer);
        assert!(gpu.time_passes());
        world.render_to(id).unwrap();
        let stats = world.renderer.stats();
        // Initial clear, one pass per input, then one composite per batch of up to 16.
        let passes = 1 + count + u32::div_ceil(count, 16);
        assert_eq!((stats.passes, stats.draw_calls), (passes, 2 * count));
        assert_eq!(gpu.timed_passes() as u32, stats.passes);
        let times = gpu.take_pass_times().unwrap();
        assert_eq!(times.len() as u32, stats.passes);
        assert!(times.iter().all(|[began, ended]| began <= ended));
        assert_eq!(gpu.take_errors(), [""; 0]);
    });
}

/// Metal copies what the last ones write before they are done, unless something waits for them.
#[test]
#[cfg_attr(not(target_os = "macos"), ignore = "needs a GPU")]
fn times_can_be_taken_at_once() {
    alone(async {
        let mut world = world(Features::TIMESTAMP_QUERY).await;
        let id = world.target(16, 16);
        let gpu = gpu(&world.renderer);
        for _ in 0..20 {
            assert!(gpu.time_passes());
            world.render_to(id).unwrap();
            let times = gpu.take_pass_times().unwrap();
            assert!(times.iter().all(|[began, ended]| began < ended));
            assert!(times.iter().any(|[began, _]| *began == 0.0));
        }
    });
}

/// Without this, all others would be as far away as the GPU has been running.
#[test]
#[cfg_attr(not(target_os = "macos"), ignore = "needs a GPU")]
fn passes_that_were_not_submitted_have_no_times() {
    alone(async {
        let mut world = world(Features::TIMESTAMP_QUERY).await;
        let id = world.target(16, 16);
        let gpu = gpu(&world.renderer);
        assert!(gpu.time_passes());
        world.render_to(id).unwrap();
        assert!(gpu.time_next_pass().is_some());
        let error = gpu.take_pass_times().unwrap_err();
        assert!(error.to_string().contains("not submitted"), "{error}");
        assert_eq!(gpu.take_errors(), [""; 0]);

        // The next ones are not affected.
        assert!(gpu.time_passes());
        world.render_to(id).unwrap();
        assert!(!gpu.take_pass_times().unwrap().is_empty());
    });
}

/// With more sets of queries than this, the device would be lost.
#[test]
#[cfg_attr(not(target_os = "macos"), ignore = "needs a GPU")]
fn passes_after_the_limit_are_not_timed() {
    alone(async {
        let mut world = world(Features::TIMESTAMP_QUERY).await;
        let id = world.target(16, 16);
        let gpu = gpu(&world.renderer);
        assert!(gpu.time_passes());
        while gpu.timed_passes() < Gpu::MOST_TIMED_PASSES - 1 {
            assert!(gpu.time_next_pass().is_some());
        }
        world.render_to(id).unwrap();
        assert_eq!(gpu.timed_passes(), Gpu::MOST_TIMED_PASSES);
        assert!(gpu.time_next_pass().is_none());
        // All sets can be read, although most of them are empty.
        let error = gpu.take_pass_times().unwrap_err();
        assert!(error.to_string().contains("not submitted"), "{error}");
        assert_eq!(gpu.take_errors(), [""; 0]);
    });
}

#[test]
#[cfg_attr(not(target_os = "macos"), ignore = "needs a GPU")]
fn nothing_is_timed_without_the_feature() {
    alone(async {
        let mut world = world(Features::empty()).await;
        let id = world.target(16, 16);
        let gpu = gpu(&world.renderer);
        assert!(!gpu.time_passes());
        world.render_to(id).unwrap();
        assert_eq!(gpu.timed_passes(), 0);
        assert!(gpu.take_pass_times().unwrap().is_empty());
    });
}

#[test]
#[cfg_attr(not(target_os = "macos"), ignore = "needs a GPU")]
fn a_lost_device_has_no_times() {
    alone(async {
        let mut world = world(Features::TIMESTAMP_QUERY).await;
        let id = world.target(16, 16);
        let gpu = gpu(&world.renderer);
        assert!(gpu.time_passes());
        world.render_to(id).unwrap();
        gpu.device().destroy();
        assert!(gpu.take_pass_times().is_err());
    });
}
