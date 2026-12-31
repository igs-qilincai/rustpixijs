use std::sync::Arc;

use spine_runtime::animation::{AnimationState, AnimationStateData, Event, EventType, StateEvent};
use spine_runtime::atlas::Atlas;
use spine_runtime::data::{SkeletonData, Skin};
use spine_runtime::load::{AtlasAttachmentLoader, SkeletonBinary, SkeletonJson};
use spine_runtime::render::{RenderOptions, SkeletonRenderer};
use spine_runtime::skeleton::{Physics, Skeleton, SkeletonBounds};

use crate::reference::{Frame, LoggedEvent, Op, Part, Scenario, SlotState};
use crate::{Candidate, YDown, mirror, pairs, unpack};

pub struct SpineRuntime {
    pub skeleton: Skeleton,
    pub state: AnimationState,
    renderer: SkeletonRenderer,
    boxes: SkeletonBounds,
    keyed: Vec<Event>,
    events: Vec<StateEvent>,
    mirrored: bool,
}

impl Candidate for SpineRuntime {
    const NAME: &'static str = "spine_runtime 0.2.4";
    type Data = Arc<SkeletonData>;

    fn load(atlas: &str, bytes: &[u8], binary: bool) -> Result<Self::Data, String> {
        let atlas = Atlas::parse(atlas).map_err(|e| e.to_string())?;
        let mut loader = AtlasAttachmentLoader::new(&atlas);
        let data = if binary {
            SkeletonBinary::with_loader(&mut loader)
                .read(bytes)
                .map_err(|e| e.to_string())?
        } else {
            SkeletonJson::with_loader(&mut loader)
                .read_slice(bytes)
                .map_err(|e| e.to_string())?
        };
        Ok(Arc::new(data))
    }

    fn start(data: &Self::Data, s: &Scenario, y_down: YDown) -> Result<Self, String> {
        let mut skeleton = Skeleton::new(Arc::clone(data));
        let mirrored = s.y_down && y_down == YDown::Mirror;
        if s.y_down && !mirrored {
            skeleton.scale_y = -1.0;
        }
        match s.skins.as_slice() {
            [] => {}
            [skin] => skeleton.set_skin_by_name(skin).map_err(|e| e.to_string())?,
            skins => {
                let mut combined = Skin::new("combined");
                for name in skins {
                    combined.add_skin(data.find_skin(name).ok_or("unknown skin")?);
                }
                skeleton.set_skin(Some(Arc::new(combined)));
            }
        }
        skeleton.setup_pose_slots();
        if let Some([x, y]) = s.gravity {
            (skeleton.gravity_x, skeleton.gravity_y) = (x, y);
        }
        if let Some([x, y]) = s.wind {
            (skeleton.wind_x, skeleton.wind_y) = (x, y);
        }
        let mut mixes = AnimationStateData::new(Arc::clone(data));
        mixes.set_default_mix(s.default_mix);
        Ok(Self {
            skeleton,
            state: AnimationState::new(Arc::new(mixes)),
            renderer: SkeletonRenderer::with_options(RenderOptions {
                vertex_ids: true,
                merge_colors: false,
            }),
            boxes: SkeletonBounds::new(),
            keyed: Vec::new(),
            events: Vec::new(),
            mirrored,
        })
    }

    fn command(&mut self, op: &Op) -> Result<(), String> {
        let id = match op.op.as_str() {
            "set" => self
                .state
                .set_animation_by_name(op.track, &op.name, op.looping)
                .map_err(|e| e.to_string())?,
            "add" => self
                .state
                .add_animation_by_name(op.track, &op.name, op.looping, op.delay)
                .map_err(|e| e.to_string())?,
            _ => self.state.set_empty_animation(op.track, op.mix),
        };
        let entry = self.state.entry_mut(id).ok_or("stale entry")?;
        entry.alpha = op.alpha.unwrap_or(1.0);
        entry.additive = op.additive;
        entry.event_threshold = op.event_threshold.unwrap_or(0.0);
        Ok(())
    }

    fn step(&mut self, dt: f32, [dx, dy]: [f32; 2]) {
        self.state.update(dt);
        self.skeleton.update(dt);
        self.keyed.clear();
        self.state.apply(&mut self.skeleton, &mut self.keyed);
        self.state.drain_events_into(&mut self.events);
        self.skeleton.x += dx;
        self.skeleton.y += if self.mirrored { -dy } else { dy };
        self.skeleton.update_world_transform(Physics::Update);
    }

    fn events(&mut self, step: u32, out: &mut Vec<LoggedEvent>) {
        let data = self.skeleton.data();
        out.extend(self.events.drain(..).map(|e| {
            let mut logged = LoggedEvent {
                step,
                kind: format!("{:?}", e.kind).to_lowercase(),
                track: e.track_index,
                animation: data
                    .animations
                    .get(e.animation.index())
                    .map_or("<empty>".to_owned(), |a| a.name.clone()),
                ..LoggedEvent::default()
            };
            if let (EventType::Event, Some(event)) = (e.kind, e.event) {
                logged.name = Some(data.events[event.data.index()].name.clone());
                logged.time = event.time;
                logged.int = event.int_value;
                logged.float = event.float_value;
                logged.string = event.string_value.as_deref().unwrap_or_default().to_owned();
                logged.volume = event.volume;
                logged.balance = event.balance;
            }
            logged
        }));
    }

    fn frame(&mut self) -> Frame {
        let skeleton = &self.skeleton;
        let parts = self
            .renderer
            .render_unbatched(skeleton)
            .iter()
            .map(|c| {
                let slot = c.slots.first().copied().unwrap_or(u16::MAX);
                Part {
                    slot: Some(slot.into()),
                    page: c.texture.0,
                    blend: c.blend_mode as u32,
                    color: unpack(c.colors.first().copied().unwrap_or(0)),
                    dark: skeleton
                        .slots
                        .get(usize::from(slot))
                        .is_some_and(|s| s.applied().has_dark_color)
                        .then(|| unpack(c.dark_colors[0]))
                        .map(|[r, g, b, _]| [r, g, b]),
                    positions: pairs(&c.positions),
                    uvs: pairs(&c.uvs),
                    indices: c.indices.iter().map(|&i| i.into()).collect(),
                }
            })
            .collect();
        self.boxes.update(skeleton, true);
        let mut frame = Frame {
            step: 0,
            poses_only: false,
            bones: skeleton
                .bones
                .iter()
                .map(|b| {
                    let p = b.applied();
                    b.active
                        .then_some([p.a, p.b, p.c, p.d, p.world_x, p.world_y])
                })
                .collect(),
            draw_order: skeleton
                .draw_order
                .applied()
                .iter()
                .map(|s| s.index() as u32)
                .collect(),
            slots: skeleton
                .slots
                .iter()
                .map(|s| {
                    let p = s.applied();
                    let (c, d) = (p.color, p.dark_color);
                    SlotState {
                        attachment: p
                            .attachment
                            .map(|a| skeleton.attachment(a).name().to_owned()),
                        sequence: p.sequence_index,
                        color: [c.r, c.g, c.b, c.a],
                        dark: p.has_dark_color.then_some([d.r, d.g, d.b]),
                    }
                })
                .collect(),
            parts,
            bounds: None,
            boxes: Some(
                self.boxes
                    .polygons()
                    .iter()
                    .take(self.boxes.bounding_boxes().len())
                    .map(|p| p.iter_vertices().map(|(x, y)| [x, y]).collect())
                    .collect(),
            ),
        };
        if self.mirrored {
            mirror(&mut frame);
        }
        frame
    }

    fn draw(&mut self) -> usize {
        self.renderer
            .render_unbatched(&self.skeleton)
            .iter()
            .map(|c| c.positions.len() / 2)
            .sum()
    }
}
