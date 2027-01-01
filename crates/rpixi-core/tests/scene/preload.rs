use rpixi_core::bounds::Bounds;
use rpixi_core::graphics::GraphicsContext;
use rpixi_core::interface::{
    EmitContext, FrameInput, NodeId, PrepareContext, SceneError, Structure, TextureDescriptor,
    UpdateContext, ValidateContext, View,
};
use rpixi_core::scene::{Scene, Sprite};

#[derive(Default)]
struct Reader {
    scales: Vec<f32>,
    insert: Option<NodeId>,
}

impl View for Reader {
    fn accepts_children(&self) -> bool {
        true
    }

    fn bounds(&self) -> Bounds {
        Bounds::default()
    }

    fn prepare(&mut self, ctx: &mut PrepareContext<'_>) {
        self.scales.push(ctx.resolution());
    }

    fn validate(&mut self, ctx: &mut ValidateContext<'_>) -> Structure {
        if ctx.resolution() == 3. {
            ctx.report("deliberate error");
        }
        Structure::Unchanged
    }

    fn emit(&self, ctx: &mut EmitContext<'_>) {
        if let Some(child) = self.insert {
            ctx.child(child);
        }
    }

    fn update(&self, _: &mut UpdateContext<'_>) {}
}

#[test]
fn preloading_a_single_view_omits_even_explicitly_inserted_children() {
    let mut scene = Scene::new();
    let texture = scene
        .textures
        .create(TextureDescriptor::new(1, 1), vec![255; 4])
        .unwrap();
    let inserted = scene.create(Sprite::new(texture));
    let sibling = scene.create(Sprite::new(texture));
    let root = scene.create_view(Reader {
        insert: Some(inserted),
        ..Default::default()
    });
    scene.add_child(root, inserted).unwrap();
    scene.add_child(root, sibling).unwrap();
    scene.set_visible(root, false).unwrap();
    // Prepare the children once, so their views actually have content to emit.
    let all = scene.preload(root).unwrap();
    let frame = all.frame(&mut scene.textures);
    assert_eq!(
        frame
            .groups
            .get(frame.root)
            .unwrap()
            .instructions
            .element_count(),
        2
    );
    let one = scene.preload_view(root, 2.).unwrap();
    assert!(one.report.errors.is_empty());
    let frame = one.frame(&mut scene.textures);
    assert_eq!(frame.resolution, 2.);
    assert_eq!(
        frame
            .groups
            .get(frame.root)
            .unwrap()
            .instructions
            .element_count(),
        0
    );
}

#[test]
fn preloading_at_another_resolution_preserves_the_frame_even_on_error() {
    let mut scene = Scene::new();
    let root = scene.create_view(Reader::default());
    let input = FrameInput {
        root,
        resolution: 1.,
        delta_ms: 0.,
    };
    assert!(scene.update(&input).errors.is_empty());
    let deleted = scene.create_view(Reader::default());
    scene.destroy(deleted).unwrap();
    assert!(matches!(
        scene.preload_view(deleted, 4.),
        Err(SceneError::UnknownNode(_))
    ));
    for resolution in [2., 3.] {
        let one = scene.preload_view(root, resolution).unwrap();
        assert_eq!(one.report.errors.len(), usize::from(resolution == 3.));
        assert_eq!(scene.render_frame().unwrap().resolution, 1.);
        assert_eq!(
            scene
                .preload(root)
                .unwrap()
                .frame(&mut scene.textures)
                .resolution,
            1.
        );
        assert!(scene.update(&input).errors.is_empty());
        let unchanged = scene.update(&input);
        assert!(unchanged.updated_views.is_empty());
        assert!(unchanged.rebuilt_groups.is_empty());
        assert!(!unchanged.needs_frame);
    }
    assert_eq!(
        scene.view::<Reader>(root).unwrap().scales,
        [1., 2., 1., 3., 1.]
    );
}

#[test]
fn drawings_can_be_observed_without_keeping_them_alive() {
    let context = GraphicsContext::new();
    let weak = context.downgrade();
    assert!(weak.upgrade().unwrap().same_as(&context));
    assert_eq!(weak.id(), context.clone().downgrade().id());
    drop(context);
    assert!(weak.upgrade().is_none());
}
