//! Changes scenes at random, and expects them to behave like a new scene with the same content.
//!
//! The contract tests of the interface do the same for views and what they read. This is about everything that only
//! the scene has. More seeds: `RPIXI_SEEDS=0..20000 cargo test --release -p rpixi-core --test scene random`.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::rc::Rc;

use rpixi_core::graphics::GraphicsDrawing;
use rpixi_core::interface::testing::{RecordingRenderer, Step};
use rpixi_core::interface::{
    BlendMode, CacheOptions, Effects, ElementDesc, EventMode, Filter, FilterProgram, FrameReport,
    HitArea, Mask, MaskMethod, NodeId, NodeKind, Payload, PipeId, TextureId,
};
use rpixi_core::math::Point;
use rpixi_core::scene::{NodeEvent, NodeEventKind, RenderLayer};
use rpixi_core::shapes::{Circle, Rectangle};

use crate::support::{Block, Random, World};

const FRAMES: usize = 30;

/// Who has which children, according to the events.
type Heard = Rc<RefCell<HashMap<NodeId, HashSet<NodeId>>>>;

struct Run {
    random: Random,
    world: World,
    nodes: Vec<NodeId>,
    heard: Heard,
    renderer: RecordingRenderer,
    trace: Vec<String>,
}

fn area(random: &mut Random) -> Rectangle {
    let [x, y, width, height] = [(); 4].map(|()| random.below(6) as f32 * 8.0);
    Rectangle::new(x - 16.0, y - 16.0, width, height)
}

/// Gives a new scene the same content, and returns its nodes in the same order. Only uses what the public interface
/// tells. `view` creates the same view again.
pub fn copy(
    old: &World,
    nodes: &[NodeId],
    new: &mut World,
    mut view: impl FnMut(&mut World, NodeId) -> NodeId,
) -> Vec<NodeId> {
    let copies: Vec<_> = nodes
        .iter()
        .map(|&node| match old.kind(node).unwrap() {
            NodeKind::RenderLayer(layer) if layer.is_sortable() => {
                new.create(RenderLayer::new().sortable())
            }
            NodeKind::RenderLayer(_) => new.create(RenderLayer::new()),
            NodeKind::Container => new.container(),
            _ => view(new, node),
        })
        .collect();
    let find = |node: &NodeId| copies[nodes.iter().position(|other| other == node).unwrap()];
    for (&node, &copy) in nodes.iter().zip(&copies) {
        new.set_transform(copy, old.transform(node)).unwrap();
        new.set_alpha(copy, old.alpha(node)).unwrap();
        new.set_tint(copy, old.tint(node)).unwrap();
        new.set_blend(copy, old.blend(node)).unwrap();
        new.set_visible(copy, old.visible(node)).unwrap();
        new.set_renderable(copy, old.renderable(node)).unwrap();
        new.set_culled(copy, old.culled(node)).unwrap();
        new.set_z_index(copy, old.z_index(node)).unwrap();
        new.set_bounds_area(copy, old.bounds_area(node)).unwrap();
        new.set_event_mode(copy, old.event_mode(node)).unwrap();
        new.set_hit_area(copy, old.hit_area(node).cloned()).unwrap();
        if let Some(effects) = old.effects(node) {
            let effects = Effects {
                filters: effects.filters.clone(),
                ..Effects::default()
            };
            new.set_effects(copy, effects).unwrap();
        }
        let interactive = old.interactive_children(node);
        new.set_interactive_children(copy, interactive).unwrap();
        for child in old.children(node) {
            new.add_child(copy, find(child)).unwrap();
        }
        let is_group = old.render_group(node).is_some();
        new.set_render_group(copy, is_group).unwrap();
        // Without options, this would end the render group.
        if let Some(cache) = old.cache(node) {
            new.set_cache(copy, Some(cache)).unwrap();
        }
    }
    for (&node, &copy) in nodes.iter().zip(&copies) {
        for child in old.layer_children(node) {
            new.attach_to_layer(copy, find(child)).unwrap();
        }
        // As in PixiJS, nodes in a deleted layer are still not drawn at their own place.
        if let Some(layer) = old.layer_of(node).filter(|layer| !old.contains(*layer)) {
            assert!(!nodes.contains(&layer));
            let layer = new.create(RenderLayer::new());
            new.attach_to_layer(layer, copy).unwrap();
            new.destroy(layer).unwrap();
        }
        // A deleted mask does nothing.
        let mask = old.mask(node).filter(|mask| old.contains(mask.node));
        let mask = mask.map(|mask| Mask {
            node: find(&mask.node),
            ..mask
        });
        new.set_mask(copy, mask).unwrap();
        // Children that were put somewhere after sorting stay there.
        let sortable = old.sortable_children(node);
        new.set_sortable_children(copy, sortable).unwrap();
        if sortable && !old.sort_dirty(node) {
            new.sort_children(copy).unwrap();
            let order: Vec<_> = old.children(node).iter().map(find).collect();
            new.set_child_order(copy, &order).unwrap();
        }
    }
    copies
}

/// What a new renderer draws after a frame, with nodes and textures as their positions in the lists.
pub fn describe(world: &mut World, nodes: &[NodeId], textures: &[TextureId]) -> Vec<String> {
    let steps = world.record().steps;
    let index = |node: NodeId| nodes.iter().position(|other| *other == node).unwrap();
    // Nothing for those of gradients.
    let texture = |id: TextureId| textures.iter().position(|other| *other == id);
    let owner = |group| {
        let mut owners = nodes.iter();
        owners.position(|node| world.render_group(*node) == Some(group))
    };
    let custom = |group, node, blend, payload: &Payload| {
        let group = world.render_groups().get(group).unwrap();
        let mut states = group.instructions.nodes().iter();
        let state = states.find(|state| state.node == node).unwrap();
        let look = (state.transform, state.tint, state.alpha);
        let drawing = payload.get::<GraphicsDrawing>().unwrap();
        let dash = drawing.dash_line().map(|line| (line.dash(), line.gap()));
        let mut text = format!("custom {} {look:?} {blend:?} {dash:?}", index(node));
        drawing.elements(|element| {
            let image = element.texture.map(texture);
            let element = ElementDesc {
                texture: None,
                ..*element
            };
            text += &format!(" {image:?} {element:?}");
        });
        text
    };
    let mut groups = Vec::new();
    let steps = steps.into_iter().map(|step| match step {
        Step::Custom {
            node,
            blend,
            payload,
            ..
        } => custom(*groups.last().unwrap(), node, blend, &payload),
        Step::Element(element) => {
            let (node, blend) = (index(element.node), element.blend);
            let (positions, colors) = (element.positions, element.colors);
            let texture = element.texture.map(texture);
            // Nobody sees the texture coordinates of an empty quad.
            let is_empty = positions.iter().all(|position| *position == positions[0]);
            let uvs = (!is_empty).then_some(element.uvs);
            format!("element {node} {positions:?} {colors:?} {blend:?} {texture:?} {uvs:?}")
        }
        Step::BeginSection {
            node,
            kind,
            bounds,
            mask_bounds,
            ..
        } => {
            let node = index(node);
            format!("section {node} {kind:?} {bounds:?} {mask_bounds:?}")
        }
        Step::EndGroup => {
            groups.pop();
            "end of group".into()
        }
        Step::BeginGroup(id) => {
            groups.push(id);
            let group = world.render_groups().get(id).unwrap();
            let own = (group.transform, group.tint, group.alpha);
            format!("group {:?} {own:?}", owner(id))
        }
        Step::Cache {
            group,
            transform,
            bounds,
        } => format!("cache {:?} {transform:?} {bounds:?}", owner(group)),
        step => format!("{step:?}"),
    });
    steps.collect()
}

#[track_caller]
pub fn assert_same(actual: &[String], expected: &[String]) {
    if actual != expected {
        let differs = actual.iter().zip(expected).position(|(a, b)| a != b);
        let at = differs.unwrap_or(actual.len().min(expected.len()));
        let (actual, expected) = (actual.get(at), expected.get(at));
        panic!("step {at}\n     is {actual:?}\n not as {expected:?}");
    }
}

impl Run {
    fn new(seed: u64) -> Self {
        let mut run = Self {
            random: Random::new(seed),
            world: World::new(),
            nodes: Vec::new(),
            heard: Heard::default(),
            renderer: RecordingRenderer::new(),
            trace: Vec::new(),
        };
        for _ in 0..12 {
            run.create();
        }
        run
    }

    fn create(&mut self) {
        let world = &mut self.world;
        let node = match self.random.below(8) {
            0..3 => world.container(),
            3 => world.create(RenderLayer::new()),
            4 => world.create(RenderLayer::new().sortable()),
            _ => {
                let Rectangle {
                    x,
                    y,
                    width,
                    height,
                } = area(&mut self.random);
                world.block(x, y, width, height)
            }
        };
        self.nodes.push(node);
        for kind in [NodeEventKind::ChildAdded, NodeEventKind::ChildRemoved] {
            let heard = self.heard.clone();
            let handler = Box::new(move |_: &mut _, node, event: &NodeEvent| {
                let mut heard = heard.borrow_mut();
                let children = heard.entry(node).or_default();
                match event {
                    NodeEvent::ChildAdded { child, .. } => assert!(children.insert(*child)),
                    NodeEvent::ChildRemoved { child, .. } => assert!(children.remove(child)),
                    _ => {}
                }
            });
            world.listen(node, kind, handler).unwrap();
        }
        let parent = self.random.pick(&self.nodes);
        // What is not possible is refused, here and below. Then nothing may have changed.
        let result = self.world.add_child(parent, node);
        self.trace
            .push(format!("create {node:?} in {parent:?}: {result:?}"));
    }

    fn change(&mut self) {
        let Self {
            random,
            world,
            nodes,
            ..
        } = self;
        let node = random.pick(nodes);
        let other = random.pick(nodes);
        let count = world.children(node).len();
        let place = random.below(count + 1);
        let action = random.below(37);
        let result = match action {
            0..3 => return self.create(),
            3 => {
                let index = random.below(world.children(other).len() + 1);
                format!("{:?}", world.add_child_at(other, node, index))
            }
            4 => format!("{:?}", world.add_child(other, node)),
            5 | 6 => format!("{:?}", world.reparent_child(other, node)),
            7 => format!("{:?}", world.detach(node)),
            8 if random.one_in(2) => {
                let mut gone = vec![node];
                let mut next = 0;
                while let Some(&node) = gone.get(next) {
                    gone.extend(world.children(node));
                    next += 1;
                }
                nodes.retain(|node| !gone.contains(node));
                world.destroy(node).unwrap();
                "destroy".into()
            }
            8 => {
                nodes.retain(|other| *other != node);
                format!("{:?}", world.destroy_keeping_children(node))
            }
            9 => {
                let end = (place + random.below(3)).min(count);
                format!("{:?}", world.remove_children(node, place..end))
            }
            10 if count > 0 => {
                let child = world.children(node)[random.below(count)];
                let index = random.below(count);
                format!("{:?}", world.set_child_index(node, child, index))
            }
            11 if count > 0 => {
                let [a, b] = [(); 2].map(|()| world.children(node)[random.below(count)]);
                format!("{:?}", world.swap_children(node, a, b))
            }
            12 => format!("{:?}", world.replace_child(node, other)),
            13..16 => {
                let [x, y] = [(); 2].map(|()| random.below(9) as f32 * 8.0 - 32.0);
                world.move_to(node, x, y);
                format!("{x} {y}")
            }
            16 => {
                let scale = random.pick(&[0.5, 1.0, 2.0]);
                world.set_scale(node, (scale, 1.0)).unwrap();
                format!("{scale}")
            }
            17 => {
                let alpha = random.pick(&[0.0, 0.5, 1.0, 1.0, 4.0]);
                world.set_alpha(node, alpha).unwrap();
                format!("{alpha}")
            }
            18 => {
                let tint = random.pick(&[[255; 3], [255, 0, 0], [0, 255, 255]]);
                world.set_tint(node, tint).unwrap();
                format!("{tint:?}")
            }
            19 => {
                let blend = random.pick(&[BlendMode::Inherit, BlendMode::Add, BlendMode::Normal]);
                world.set_blend(node, blend).unwrap();
                format!("{blend:?}")
            }
            20 | 21 => {
                let shown = random.below(3) > 0;
                match random.below(3) {
                    0 => world.set_visible(node, shown).unwrap(),
                    1 => world.set_renderable(node, shown).unwrap(),
                    _ => world.set_culled(node, !shown).unwrap(),
                }
                format!("{shown}")
            }
            22 => {
                let z_index = random.below(4) as f32;
                world.set_z_index(node, z_index).unwrap();
                format!("{z_index}")
            }
            23 => {
                let sortable = random.one_in(2);
                world.set_sortable_children(node, sortable).unwrap();
                format!("{sortable}")
            }
            24 => {
                world
                    .sort_children_by_key(node, |world, child| world.position(child).x)
                    .unwrap();
                String::new()
            }
            25 | 26 => format!("{:?}", world.attach_to_layer(other, node)),
            27 => format!("{:?}", world.detach_from_layer(node)),
            28 if random.one_in(2) => format!("{:?}", world.set_mask(node, None)),
            28 | 29 => {
                let mask = Mask {
                    inverse: random.one_in(4),
                    method: random.pick(&[None, None, Some(MaskMethod::Alpha)]),
                    ..Mask::new(other)
                };
                format!("{:?}", world.set_mask(node, Some(mask)))
            }
            30 => {
                let enabled = random.one_in(2);
                format!("{enabled} {:?}", world.set_render_group(node, enabled))
            }
            31 => {
                let cache = random.one_in(2).then(CacheOptions::default);
                world.set_cache(node, cache).unwrap();
                format!("{}", cache.is_some())
            }
            32 => {
                let area = area(random);
                if let Some(block) = world.view_mut::<Block>(node) {
                    block.area = area;
                }
                format!("{area:?}")
            }
            33 => {
                let area = random.one_in(2).then(|| area(random));
                world.set_bounds_area(node, area).unwrap();
                format!("{area:?}")
            }
            34 => {
                let modes = [EventMode::Passive, EventMode::Static, EventMode::None];
                world.set_event_mode(node, random.pick(&modes)).unwrap();
                let area = random.one_in(3).then(|| Circle::new(0.0, 0.0, 30.0));
                let area = area.map(HitArea::Circle);
                world.set_hit_area(node, area).unwrap();
                world
                    .set_interactive_children(node, !random.one_in(4))
                    .unwrap();
                String::new()
            }
            35 => {
                // Something around a mask or a node in a layer gets another place, and what it draws changes at once.
                let masks = nodes
                    .iter()
                    .filter_map(|node| Some(world.mask(*node)?.node));
                let layered = nodes.iter().filter(|node| world.layer_of(**node).is_some());
                let portals: Vec<_> = masks.chain(layered.copied()).collect();
                let Some(portal) = (!portals.is_empty()).then(|| random.pick(&portals)) else {
                    return;
                };
                let Some(moved) = world.parent(portal) else {
                    return;
                };
                let Some(parent) = world.parent(moved) else {
                    return;
                };
                world.detach(moved).unwrap();
                let parent = random.pick(&[parent, parent, other]);
                let result = world.add_child(parent, moved);
                let mut below = vec![portal];
                let mut next = 0;
                while let Some(&node) = below.get(next) {
                    below.extend(world.children(node));
                    next += 1;
                }
                let at = random.pick(&below);
                let (is_visible, is_group) = (world.visible(at), world.render_group(at).is_some());
                match random.below(4) {
                    0 if at != portal => world.detach(at).unwrap(),
                    1 => world.set_visible(at, !is_visible).unwrap(),
                    2 => _ = world.set_render_group(at, !is_group),
                    _ => _ = world.add_child(at, node),
                }
                format!("{moved:?} in {parent:?}: {result:?}, then {at:?}")
            }
            36 => {
                let pipe = FilterProgram::Pipe {
                    pipe: PipeId("test"),
                    parameters: Payload::new(()),
                };
                let filters = (!random.one_in(3)).then(|| [Filter::new(pipe)].into());
                let result = format!("{}", filters.is_some());
                let effects = Effects {
                    filters,
                    ..Effects::default()
                };
                world.set_effects(node, effects).unwrap();
                result
            }
            _ => return,
        };
        self.trace
            .push(format!("{action}: {node:?} {other:?} {result}"));
        if self.nodes.is_empty() {
            self.create();
        }
    }

    /// Asks for something that the scene may remember.
    fn query(&mut self) {
        let node = self.random.pick(&self.nodes);
        self.trace.push(format!("query {node:?}"));
        self.world.global_bounds(node).unwrap();
        self.world.local_bounds(node).unwrap();
        self.world.hit_test_all(node, Point::default()).unwrap();
    }

    fn frame(&mut self) {
        for _ in 0..self.random.below(6) {
            self.change();
            if self.random.one_in(4) {
                self.query();
            }
        }
        // Parts of the scene are drawn in between, without a new scene to compare with.
        for _ in 0..self.random.below(3) {
            let root = self.random.pick(&self.nodes);
            self.trace.push(format!("frame of {root:?}"));
            self.world.frame(root);
        }
        let root = if self.random.one_in(4) {
            self.random.pick(&self.nodes)
        } else {
            self.nodes[0]
        };
        self.trace.push(format!("compare {root:?}"));
        let mut new = World::new();
        let copies = copy(&self.world, &self.nodes, &mut new, |new, node| {
            let area = self.world.view::<Block>(node).unwrap().area;
            new.block(area.x, area.y, area.width, area.height)
        });
        let index = self.nodes.iter().position(|node| *node == root);
        let new_root = copies[index.unwrap()];
        if self.random.one_in(2) {
            self.compare_queries(&mut new, &copies);
        }
        self.world.frame(root);
        new.frame(new_root);
        let actual = describe(&mut self.world, &self.nodes, &[]);
        assert_same(&actual, &describe(&mut new, &copies, &[]));
        // This one finds out itself whether all changes were listed.
        self.world.draw(&mut self.renderer);
        let groups = |world: &World| world.render_groups().len();
        assert_eq!(groups(&self.world), groups(&new), "render groups");
        self.compare_queries(&mut new, &copies);

        self.check_places(root);

        let FrameReport {
            rebuilt_groups,
            updated_views,
            ..
        } = self.world.frame(root);
        assert!(
            rebuilt_groups.is_empty() && updated_views.is_empty(),
            "idle"
        );
        let heard = self.heard.borrow();
        for node in &self.nodes {
            let children: HashSet<_> = self.world.children(*node).iter().copied().collect();
            let heard = heard.get(node).cloned().unwrap_or_default();
            assert_eq!(heard, children, "events of {node:?}");
        }
    }

    /// Whatever draws them, and in whatever render group: everything in the tree of the root is at its own place.
    fn check_places(&mut self, root: NodeId) {
        let world = &mut self.world;
        let has_cache = self.nodes.iter().any(|node| world.cache(*node).is_some());
        if has_cache || world.parent(root).is_some() {
            return;
        }
        for element in world.record().elements() {
            let node = element.node;
            if !world.is_inside(node, root) {
                continue;
            }
            let area = world.view::<Block>(node).unwrap().area;
            let place = world.global_transform(node).unwrap();
            let expected = place.apply(Point::new(area.x, area.y));
            let actual = Point::from(element.positions[0]);
            assert_eq!(actual, expected, "place of {node:?}");
        }
    }

    fn compare_queries(&mut self, new: &mut World, copies: &[NodeId]) {
        let old = &mut self.world;
        for _ in 0..4 {
            let index = self.random.below(copies.len());
            let (node, copy) = (self.nodes[index], copies[index]);
            assert_eq!(
                old.global_bounds(node).unwrap().rectangle(),
                new.global_bounds(copy).unwrap().rectangle(),
                "global bounds of {node:?}"
            );
            assert_eq!(
                old.local_bounds(node).unwrap().rectangle(),
                new.local_bounds(copy).unwrap().rectangle(),
                "local bounds of {node:?}"
            );
            assert_eq!(
                old.global_transform(node).unwrap(),
                new.global_transform(copy).unwrap(),
                "global transform of {node:?}"
            );
            assert_eq!(old.global_alpha(node), new.global_alpha(copy));
            assert_eq!(old.global_tint(node), new.global_tint(copy));
            let [x, y] = [(); 2].map(|()| self.random.below(12) as f32 * 8.0 - 47.0);
            let point = Point::new(x, y);
            let actual = old.hit_test_all(node, point).unwrap();
            let expected = new.hit_test_all(copy, point).unwrap();
            let find = |node: &NodeId| {
                let index = self.nodes.iter().position(|other| other == node);
                copies[index.unwrap()]
            };
            let interactive: Vec<_> = actual.interactive.iter().map(find).collect();
            assert_eq!(interactive, expected.interactive, "hit test at {node:?}");
            let target = actual.target.as_ref().map(find);
            assert_eq!(target, expected.target, "hit test at {node:?}");
        }
    }
}

pub fn seeds() -> Range<u64> {
    let seeds = std::env::var("RPIXI_SEEDS").unwrap_or_default();
    let bounds = seeds.split_once("..");
    let bounds = bounds.and_then(|(from, to)| Some(from.parse().ok()?..to.parse().ok()?));
    bounds.unwrap_or(0..300)
}

/// Prints what happened before a test failed.
struct Report<'a>(&'a mut Run, u64);

impl Drop for Report<'_> {
    fn drop(&mut self) {
        if std::thread::panicking() {
            let trace = &self.0.trace;
            let trace = &trace[trace.len().saturating_sub(60)..];
            println!("{}\nseed {}", trace.join("\n"), self.1);
        }
    }
}

#[test]
fn a_changed_scene_behaves_like_a_new_one() {
    for seed in seeds() {
        let mut run = Run::new(seed);
        let report = Report(&mut run, seed);
        for _ in 0..FRAMES {
            report.0.frame();
        }
    }
}

/// A scene that is the same for the same seed, apart from render groups. Returns its root and all nodes.
fn portals(world: &mut World, seed: u64, has_groups: bool) -> (NodeId, Vec<NodeId>) {
    const COUNT: usize = 14;
    let mut random = Random::new(seed);
    let root = world.container();
    let mut nodes = vec![root];
    let is_layer = |world: &World, node| matches!(world.kind(node), Some(NodeKind::RenderLayer(_)));
    while nodes.len() < COUNT {
        let node = match random.below(6) {
            0..3 => world.container(),
            3..5 => world.square(),
            _ => world.create(RenderLayer::new()),
        };
        world.move_to(node, random.below(9) as f32 * 8.0, 0.0);
        let mut parent = random.pick(&nodes);
        while is_layer(world, parent) {
            parent = random.pick(&nodes);
        }
        world.add(parent, [node]);
        nodes.push(node);
    }
    // Some of this is refused.
    for _ in 0..3 {
        let [user, mask] = [(); 2].map(|()| random.pick(&nodes[1..]));
        if !is_layer(world, user) {
            _ = world.set_mask(user, Some(Mask::new(mask)));
        }
    }
    for _ in 0..6 {
        let [layer, node] = [(); 2].map(|()| random.pick(&nodes[1..]));
        _ = world.attach_to_layer(layer, node);
    }
    for _ in 0..2 {
        let options = CacheOptions::default();
        world
            .set_cache(random.pick(&nodes[1..]), Some(options))
            .unwrap();
    }
    for _ in 0..3 {
        let node = random.pick(&nodes[1..]);
        if has_groups && world.cache(node).is_none() {
            world.set_render_group(node, true).unwrap();
        }
    }
    (root, nodes)
}

/// Whatever masks and layers they are in, and wherever those are used.
#[test]
fn render_groups_change_nothing_about_where_random_nodes_are_drawn() {
    for seed in seeds() {
        let [plain, grouped] = [false, true].map(|has_groups| {
            let mut world = World::new();
            let (root, nodes) = portals(&mut world, seed, has_groups);
            let mut random = Random::new(seed);
            [(); 3].map(|()| {
                world.frame(root);
                let recording = world.record();
                let steps = recording.steps.iter().filter_map(|step| match step {
                    Step::Element(element) => {
                        let index = nodes.iter().position(|node| *node == element.node);
                        Some((index, Point::from(element.positions[0])))
                    }
                    Step::Cache { transform, .. } => Some((None, transform.apply(Point::ZERO))),
                    _ => None,
                });
                let steps: Vec<_> = steps.collect();
                let x = random.below(9) as f32 * 8.0;
                world.move_to(random.pick(&nodes), x, 0.0);
                steps
            })
        });
        assert_eq!(plain, grouped, "seed {seed}");
    }
}
