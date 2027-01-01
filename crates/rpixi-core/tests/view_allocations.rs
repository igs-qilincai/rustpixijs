//! Views that change in every frame must not allocate.
//!
//! In a file of its own because it replaces the allocator.

#![cfg(not(target_arch = "wasm32"))]

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use rpixi_core::bounds::Bounds;
use rpixi_core::interface::{
    EmitContext, FrameInput, NodeKind, PrepareContext, SharedResource, Structure,
    TextureDescriptor, TextureId, UpdateContext, ValidateContext, View,
};
use rpixi_core::scene::Scene;

struct Counting;

thread_local! {
    static ALLOCATIONS: Cell<usize> = const { Cell::new(0) };
}

// SAFETY: forwards to the system allocator.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCATIONS.set(ALLOCATIONS.get() + 1);
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        unsafe { System.dealloc(pointer, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

struct Numbered<const N: usize>;

impl<const N: usize> SharedResource for Numbered<N> {}

/// Uses as many resources as a text with everything: fonts, bitmap fonts and two atlases.
struct Reader {
    texture: TextureId,
    runs: usize,
}

impl View for Reader {
    fn prepare(&mut self, ctx: &mut PrepareContext<'_>) {
        self.runs += 1;
        assert!(ctx.resources().get::<Numbered<1>>().is_ok());
        assert!(ctx.resources().get_mut::<Numbered<2>>().is_ok());
        assert!(ctx.textures().size(self.texture).is_some());
    }

    fn bounds(&self) -> Bounds {
        Bounds::default()
    }

    fn validate(&mut self, ctx: &mut ValidateContext<'_>) -> Structure {
        assert!(ctx.resources().get::<Numbered<1>>().is_ok());
        assert!(ctx.resources().get_mut::<Numbered<2>>().is_ok());
        assert!(ctx.resources().get_mut::<Numbered<3>>().is_ok());
        assert!(ctx.resources().get_mut::<Numbered<4>>().is_ok());
        assert!(ctx.textures().size(self.texture).is_some());
        Structure::Unchanged
    }

    fn emit(&self, _ctx: &mut EmitContext<'_>) {}

    fn update(&self, _ctx: &mut UpdateContext<'_>) {}
}

#[test]
fn changed_views_do_not_allocate() {
    const VIEWS: usize = 100;
    const FRAMES: usize = 10;

    let mut scene = Scene::new();
    scene.resources.insert(Numbered::<1>);
    scene.resources.insert(Numbered::<2>);
    scene.resources.insert(Numbered::<3>);
    scene.resources.insert(Numbered::<4>);
    let descriptor = TextureDescriptor::new(1, 1);
    let texture = scene.textures.create(descriptor, vec![255; 4]).unwrap();
    let root = scene.create(NodeKind::Container);
    let nodes: Vec<_> = (0..VIEWS)
        .map(|_| {
            let node = scene.create_view(Reader { texture, runs: 0 });
            scene.add_child(root, node).unwrap();
            node
        })
        .collect();
    let input = FrameInput {
        root,
        resolution: 1.0,
        delta_ms: 16.0,
    };

    let mut frame = |changed: usize| {
        for node in &nodes[..changed] {
            scene.view_mut::<Reader>(*node).unwrap();
        }
        let before = ALLOCATIONS.get();
        scene.update(&input);
        ALLOCATIONS.get() - before
    };
    // The lists of the scene grow in the first frames.
    frame(VIEWS);
    frame(VIEWS);
    for _ in 0..FRAMES {
        // What the frame itself needs does not matter here.
        assert_eq!(frame(VIEWS), frame(1));
    }
    let runs = |node| scene.view::<Reader>(node).unwrap().runs;
    assert_eq!(runs(nodes[0]), 2 + 2 * FRAMES);
    assert_eq!(runs(nodes[1]), 2 + FRAMES);
}
