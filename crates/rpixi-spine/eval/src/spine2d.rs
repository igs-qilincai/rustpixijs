use std::sync::Arc;

use spine2d::{
    AnimationEventRecord, AnimationState, AnimationStateData, AnimationStateEvent, Atlas, Physics,
    Skeleton, SkeletonBounds, SkeletonData, SkeletonRenderer, SkinData,
};

use crate::reference::{Frame, LoggedEvent, Op, Part, Scenario, SlotState};
use crate::{Candidate, YDown, mirror, pairs};

pub struct Spine2d {
    atlas: Arc<Atlas>,
    pub skeleton: Skeleton,
    pub state: AnimationState,
    renderer: SkeletonRenderer,
    boxes: SkeletonBounds,
    records: Vec<AnimationEventRecord>,
    mirrored: bool,
}

fn text(error: spine2d::Error) -> String {
    error.to_string()
}

impl Candidate for Spine2d {
    const NAME: &'static str = "spine2d 0.7.1";
    type Data = (Arc<Atlas>, Arc<SkeletonData>);

    fn load(atlas: &str, bytes: &[u8], binary: bool) -> Result<Self::Data, String> {
        let atlas = Arc::new(Atlas::parse(atlas).map_err(text)?);
        let data = if binary {
            SkeletonData::from_skel_bytes(bytes).map_err(text)?
        } else {
            SkeletonData::from_json_str(std::str::from_utf8(bytes).map_err(|e| e.to_string())?)
                .map_err(text)?
        };
        Ok((atlas, data))
    }

    fn start((atlas, data): &Self::Data, s: &Scenario, y_down: YDown) -> Result<Self, String> {
        let mut skeleton = Skeleton::new(Arc::clone(data));
        let mirrored = s.y_down && y_down == YDown::Mirror;
        skeleton.set_y_down(s.y_down && !mirrored);
        match s.skins.as_slice() {
            [] => {}
            [skin] => skeleton.set_skin(skin).map_err(text)?,
            skins => {
                let mut combined = SkinData::new("combined");
                for name in skins {
                    combined
                        .add_skin(data.find_skin(name).ok_or("unknown skin")?)
                        .map_err(text)?;
                }
                skeleton.set_custom_skin(Arc::new(combined)).map_err(text)?;
            }
        }
        skeleton.setup_pose_slots();
        if let Some([x, y]) = s.gravity {
            skeleton.set_gravity_x(x);
            skeleton.set_gravity_y(y);
        }
        if let Some([x, y]) = s.wind {
            skeleton.set_wind_x(x);
            skeleton.set_wind_y(y);
        }
        let mut mixes = AnimationStateData::new(Arc::clone(data));
        mixes.set_default_mix(s.default_mix).map_err(text)?;
        Ok(Self {
            atlas: Arc::clone(atlas),
            skeleton,
            state: AnimationState::new(mixes),
            renderer: SkeletonRenderer::new(),
            boxes: SkeletonBounds::new(),
            records: Vec::new(),
            mirrored,
        })
    }

    fn command(&mut self, op: &Op) -> Result<(), String> {
        self.state
            .capture_events(&mut self.records, |state| {
                let entry = match op.op.as_str() {
                    "set" => state.set_animation(op.track, op.name.as_str(), op.looping)?,
                    "add" => {
                        state.add_animation(op.track, op.name.as_str(), op.looping, op.delay)?
                    }
                    _ => state.set_empty_animation(op.track, op.mix)?,
                };
                if let Some(alpha) = op.alpha {
                    entry.set_alpha(state, alpha);
                }
                if op.additive {
                    entry.set_additive(state, true);
                }
                if let Some(threshold) = op.event_threshold {
                    entry.set_event_threshold(state, threshold);
                }
                Ok(())
            })
            .map_err(text)
    }

    fn step(&mut self, dt: f32, [dx, dy]: [f32; 2]) {
        self.state.update_with_events(dt, &mut self.records);
        self.skeleton.update(dt);
        self.state
            .try_apply_with_events(&mut self.skeleton, &mut self.records)
            .expect("same skeleton data");
        let (x, y) = self.skeleton.position();
        self.skeleton
            .set_position(x + dx, if self.mirrored { y - dy } else { y + dy });
        self.skeleton.update_world_transform(Physics::Update);
    }

    fn events(&mut self, step: u32, out: &mut Vec<LoggedEvent>) {
        out.extend(self.records.drain(..).map(|record| {
            let mut logged = LoggedEvent {
                step,
                track: record.track_index,
                animation: record.animation_name().to_owned(),
                ..LoggedEvent::default()
            };
            logged.kind = match &record.event {
                AnimationStateEvent::Start => "start",
                AnimationStateEvent::Interrupt => "interrupt",
                AnimationStateEvent::End => "end",
                AnimationStateEvent::Dispose => "dispose",
                AnimationStateEvent::Complete => "complete",
                AnimationStateEvent::Event(event) => {
                    logged.name = Some(event.data().name().to_owned());
                    logged.time = event.time();
                    logged.int = event.int_value();
                    logged.float = event.float_value();
                    logged.string = event.string().to_owned();
                    logged.volume = event.volume();
                    logged.balance = event.balance();
                    "event"
                }
            }
            .to_owned();
            logged
        }));
    }

    fn frame(&mut self) -> Frame {
        let skeleton = &self.skeleton;
        let mut parts = Vec::new();
        self.renderer.emit(skeleton, Some(&self.atlas), |part| {
            let Some(page) = part.page_index else { return };
            parts.push(Part {
                slot: Some(part.slot_index as u32),
                page: page as u32,
                blend: part.blend as u32,
                color: part.color,
                dark: skeleton.slots()[part.slot_index]
                    .applied_has_dark_color()
                    .then(|| [part.dark_color[0], part.dark_color[1], part.dark_color[2]]),
                positions: part.positions.to_vec(),
                uvs: part.uvs.to_vec(),
                indices: part.indices.to_vec(),
            });
        });
        self.boxes.update(skeleton, true);
        let mut frame = Frame {
            step: 0,
            poses_only: false,
            bones: skeleton
                .bones()
                .iter()
                .map(|b| {
                    b.is_active()
                        .then(|| [b.a(), b.b(), b.c(), b.d(), b.world_x(), b.world_y()])
                })
                .collect(),
            draw_order: skeleton.draw_order().iter().map(|&i| i as u32).collect(),
            slots: skeleton
                .slots()
                .iter()
                .map(|s| SlotState {
                    attachment: s.applied_attachment().map(|a| a.name().to_owned()),
                    sequence: s.applied_sequence_index(),
                    color: s.applied_color(),
                    dark: s.applied_has_dark_color().then(|| s.applied_dark_color()),
                })
                .collect(),
            parts,
            bounds: self
                .renderer
                .render_bounds(skeleton, Some(&self.atlas))
                .map(|(x, y, w, h)| [x, y, w, h]),
            boxes: Some(self.boxes.polygons().iter().map(|p| pairs(p)).collect()),
        };
        if self.mirrored {
            mirror(&mut frame);
        }
        frame
    }

    fn draw(&mut self) -> usize {
        let mut vertices = 0;
        self.renderer
            .emit(&self.skeleton, Some(&self.atlas), |part| {
                vertices += part.positions.len()
            });
        vertices
    }
}
