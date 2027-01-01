//! Times of passes, which only the desktop can note.

use rpixi_render::WgpuRenderer;
use rpixi_render::gpu::Gpu;
use rpixi_render::wgpu::{Backends, Features};

use crate::harness::*;
use crate::world::World;

async fn world(features: Features) -> World {
    let mut options = options(Backends::all());
    options.gpu.optional_features = features;
    let mut world = World::with(options).await;
    world.with_effects([None, None, None]);
    world
}

fn gpu(renderer: &WgpuRenderer) -> Gpu {
    renderer.gpu().clone()
}

#[test]
#[cfg_attr(not(target_os = "macos"), ignore = "needs a GPU")]
fn every_pass_has_its_times() {
    block_on(async {
        let mut world = world(Features::TIMESTAMP_QUERY).await;
        let id = world.target(16, 16);
        let gpu = gpu(&world.renderer);
        world.render_to(id).unwrap();
        assert!(gpu.pass_times().is_none());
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

/// With more sets of queries than this, the device would be lost.
#[test]
#[cfg_attr(not(target_os = "macos"), ignore = "needs a GPU")]
fn passes_after_the_limit_are_not_timed() {
    block_on(async {
        let mut world = world(Features::TIMESTAMP_QUERY).await;
        let id = world.target(16, 16);
        let gpu = gpu(&world.renderer);
        assert!(gpu.time_passes());
        while gpu.timed_passes() < Gpu::MOST_TIMED_PASSES - 1 {
            assert!(gpu.pass_times().is_some());
        }
        world.render_to(id).unwrap();
        assert_eq!(gpu.timed_passes(), Gpu::MOST_TIMED_PASSES);
        assert!(gpu.pass_times().is_none());
        let times = gpu.take_pass_times().unwrap();
        assert_eq!(times.len(), Gpu::MOST_TIMED_PASSES);
        assert_eq!(gpu.take_errors(), [""; 0]);
    });
}

#[test]
#[cfg_attr(not(target_os = "macos"), ignore = "needs a GPU")]
fn nothing_is_timed_without_the_feature() {
    block_on(async {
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
    block_on(async {
        let mut world = world(Features::TIMESTAMP_QUERY).await;
        let id = world.target(16, 16);
        let gpu = gpu(&world.renderer);
        assert!(gpu.time_passes());
        world.render_to(id).unwrap();
        gpu.device().destroy();
        assert!(gpu.take_pass_times().is_err());
    });
}
