//! Random changes of a scene. After every frame it has to show the same as a new scene with the same content.
//!
//! This finds what the other tests do not think of, so it decides whether another `Scene` can replace the
//! present one. For a long run set `RPIXI_SEEDS`, for example to `0..10000`, and use `--release`.

mod collage;
mod model;

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;

use crate::interface::testing::{Recording, RecordingRenderer, Step};
use crate::interface::{
    ContractError, FrameErrorKind, FrameInput, FrameReport, NodeId, RenderFrame, RenderGroupId,
    RenderOptions, Renderer, SectionKind, TextureId,
};
use crate::scene::Scene;
use collage::Ids;
use model::{Changer, Model, Rng};

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const FRAMES: usize = 60;

/// The steps of a frame without anything that differs between two scenes with the same content.
fn describe(
    recording: &Recording,
    frame: &RenderFrame<'_>,
    groups: &HashMap<RenderGroupId, usize>,
    ids: &Ids,
) -> Vec<String> {
    let node = |id: NodeId| ids.nodes.iter().position(|other| *other == id);
    let texture = |id: TextureId| ids.textures.iter().position(|other| *other == id);
    let steps = recording.steps.iter().map(|step| match step {
        Step::Element(element) => {
            let mut element = element.clone();
            let place = (node(element.node), element.texture.map(texture));
            (element.node, element.texture) = Default::default();
            format!("{place:?} {element:?}")
        }
        Step::Custom {
            node: id,
            key,
            pipe,
            blend,
            payload,
        } => {
            let payload = payload.get::<u32>();
            format!(
                "custom {:?} {key:?} {pipe:?} {blend:?} {payload:?}",
                node(*id)
            )
        }
        Step::BeginSection {
            node: id,
            kind,
            bounds,
            mask_bounds,
            followed,
        } => {
            let kind = match kind {
                SectionKind::Filter { filters } => {
                    let filters = filters.iter();
                    let filters = filters.map(|filter| (filter.padding, filter.enabled));
                    format!("{:?} {followed:?}", filters.collect::<Vec<_>>())
                }
                kind => format!("{kind:?}"),
            };
            format!("section {:?} {kind} {bounds:?} {mask_bounds:?}", node(*id))
        }
        Step::BeginGroup(id) => {
            let group = frame.groups.get(*id).unwrap();
            let own = (group.transform, group.tint, group.alpha);
            let cached = group.cache.map(|_| (group.blend, &group.bounds));
            format!("group {} {own:?} {cached:?}", groups[id])
        }
        Step::Cache {
            group,
            transform,
            bounds,
        } => format!("cache {} {transform:?} {bounds:?}", groups[group]),
        step => format!("{step:?}"),
    });
    steps.collect()
}

fn draw(
    renderer: &mut RecordingRenderer,
    scene: &mut Scene,
    ids: &Ids,
) -> Result<Vec<String>, String> {
    let groups = ids.nodes.iter().enumerate();
    let groups = groups.filter_map(|(index, id)| Some((scene.render_group(*id)?, index)));
    let groups = groups.collect();
    let Some(mut frame) = scene.render_frame() else {
        return Ok(vec!["nothing".into()]);
    };
    renderer
        .render(&mut frame, &RenderOptions::default())
        .map_err(|error| error.to_string())?;
    Ok(describe(renderer.recording(), &frame, &groups, ids))
}

/// Views may insert nodes that are no children. Everything else would be a mistake of the scene.
fn check_errors(report: &FrameReport) -> Result<(), String> {
    let is_expected = |kind: &_| match kind {
        FrameErrorKind::Contract(error) => matches!(error, ContractError::NotAChild(_)),
        _ => false,
    };
    let mut errors = report.errors.iter();
    match errors.find(|error| !is_expected(&error.kind)) {
        Some(error) => Err(error.to_string()),
        None => Ok(()),
    }
}

/// Without a change, there is nothing to do for views and renderers.
fn check_idle(scene: &mut Scene, input: &FrameInput) -> Result<(), String> {
    let revisions = |scene: &Scene| {
        let groups = scene.render_groups().iter();
        let revisions = groups.map(|(_, group)| group.instructions.revision());
        revisions.collect::<Vec<_>>()
    };
    let before = revisions(scene);
    let report = scene.update(input);
    let is_idle = report.rebuilt_groups.is_empty() && report.updated_views.is_empty();
    if !is_idle || revisions(scene) != before {
        return Err("a frame without changes was not idle".into());
    }
    Ok(())
}

fn check_same(name: &str, actual: &[String], expected: &[String]) -> Result<(), String> {
    if actual == expected {
        return Ok(());
    }
    let same = actual.iter().zip(expected).take_while(|(a, b)| a == b);
    let at = same.count();
    let (actual, expected) = (actual.get(at), expected.get(at));
    Err(format!(
        "{name}, step {at}\n     is {actual:?}\n not as {expected:?}"
    ))
}

/// One scene with its renderers.
struct Run {
    rng: Rng,
    scene: Scene,
    changer: Rc<RefCell<Changer>>,
    /// How much `onRender` changes in the next frame.
    changes_in_frame: Rc<Cell<usize>>,
    root: usize,
    resolution: f32,
    /// One that draws every frame, one that skips some, and one that is replaced now and then.
    renderers: [RecordingRenderer; 3],
}

impl Run {
    fn new(seed: u64) -> Self {
        let model = Model::new();
        let (mut scene, ids) = model.build();
        let root = ids.borrow().nodes[0];
        let changer = Changer::new(Rng::new(seed ^ 0xABCD_EF01), model, ids);
        let changer = Rc::new(RefCell::new(changer));
        let changes_in_frame = Rc::new(Cell::new(0));
        let (inner, changes) = (Rc::clone(&changer), Rc::clone(&changes_in_frame));
        let callback = move |scene: &mut Scene, _: &_| {
            for _ in 0..changes.take() {
                inner.borrow_mut().change(scene);
            }
        };
        scene.set_on_render(root, Some(Box::new(callback))).unwrap();
        Self {
            rng: Rng::new(seed),
            scene,
            changer,
            changes_in_frame,
            root: 0,
            resolution: 1.0,
            renderers: Default::default(),
        }
    }

    fn change(&mut self, is_first: bool) {
        let rng = &mut self.rng;
        let mut changer = self.changer.borrow_mut();
        changer.queried = false;
        changer.trace.push("--- frame".into());
        let limit = if is_first { 40 } else { 5 };
        for _ in 0..rng.below(limit) {
            changer.change(&mut self.scene);
        }
        if rng.chance(30) {
            self.changes_in_frame.set(1 + rng.below(3));
        }
        if rng.chance(10) {
            self.resolution = 1.0 + rng.below(3) as f32;
        }
        // Any node can be the root.
        if rng.chance(20) || changer.model.nodes[self.root].is_none() {
            let nodes = changer.model.existing();
            self.root = if rng.chance(60) {
                0
            } else {
                nodes[rng.below(nodes.len())]
            };
        }
        let settings = (self.root, self.resolution, self.changes_in_frame.get());
        changer.trace.push(format!("root and more: {settings:?}"));
    }

    fn frame(&mut self, is_first: bool) -> Result<(), String> {
        self.change(is_first);
        self.changer.borrow().model.begin_frame();
        // Cached textures only follow their content when asked to.
        let is_refreshed = self.rng.chance(50);
        if is_refreshed {
            let changer = self.changer.borrow();
            for index in changer.model.existing() {
                self.scene.update_cache(changer.id(index)).unwrap();
            }
        }
        let input = |root| FrameInput {
            root,
            resolution: self.resolution,
            delta_ms: 16.0,
        };
        let root = self.changer.borrow().id(self.root);
        let report = self.scene.update(&input(root));
        if self.rng.chance(20) && !report.needs_frame {
            check_idle(&mut self.scene, &input(root))?;
        }

        let mut changer = self.changer.borrow_mut();
        let queried = changer.queried;
        let model = &mut changer.model;
        if model.nodes[self.root].is_none() {
            // Deleted by `onRender`.
            return Ok(());
        }
        check_errors(&report)?;
        model.check_calls(queried)?;
        // Every root gets a render group and keeps it.
        model.nodes[self.root].as_mut().unwrap().group = true;

        let model = &changer.model;
        let (mut expected, expected_ids) = model.build();
        let expected_ids = expected_ids.borrow();
        let report = expected.update(&input(expected_ids.nodes[self.root]));
        check_errors(&report)?;
        let steps = draw(&mut RecordingRenderer::new(), &mut expected, &expected_ids)?;
        let groups = |scene: &Scene| scene.render_groups().len();
        if groups(&self.scene) != groups(&expected) {
            return Err("a render group is left over".into());
        }

        let ids = changer.ids.borrow();
        for (index, renderer) in self.renderers.iter_mut().enumerate() {
            match index {
                1 if self.rng.chance(50) => continue,
                2 if self.rng.chance(30) => *renderer = RecordingRenderer::new(),
                _ => {}
            }
            let mut actual = draw(renderer, &mut self.scene, &ids)?;
            if !is_refreshed {
                actual = draw(&mut RecordingRenderer::new(), &mut self.scene, &ids)?;
            }
            check_same(&format!("renderer {index}"), &actual, &steps)?;
        }

        let nodes = model.existing();
        let index = nodes[self.rng.below(nodes.len())];
        let actual = self.scene.local_bounds(ids.nodes[index]).unwrap();
        let expected = expected.local_bounds(expected_ids.nodes[index]).unwrap();
        if actual.rectangle() != expected.rectangle() {
            return Err(format!("bounds of {index}: {actual:?}, not {expected:?}"));
        }
        Ok(())
    }
}

/// Tests run without environment in the browser.
fn seeds() -> Range<u64> {
    let seeds = std::env::var("RPIXI_SEEDS").unwrap_or_default();
    let bounds = seeds.split_once("..");
    let bounds = bounds.and_then(|(from, to)| Some(from.parse().ok()?..to.parse().ok()?));
    bounds.unwrap_or(0..300)
}

#[test]
fn a_changed_scene_shows_the_same_as_a_new_one() {
    for seed in seeds() {
        let mut run = Run::new(seed);
        for frame in 0..FRAMES {
            if let Err(error) = run.frame(frame == 0) {
                let trace = &run.changer.borrow().trace;
                let trace = trace[trace.len().saturating_sub(30)..].join("\n");
                panic!("{trace}\nseed {seed}, frame {frame}: {error}");
            }
        }
    }
}
