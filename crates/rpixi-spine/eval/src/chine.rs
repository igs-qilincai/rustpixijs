use std::sync::Arc;

use chine::anim::AnimationState;
use chine::atlas::Atlas;
use chine::data::SkeletonData;
use chine::render::{RenderScratch, bind_atlas, render_with};
use chine::skel::Skeleton;

use crate::reference::{Frame, LoggedEvent, Op, Part, Scenario, SlotState};
use crate::{Candidate, YDown, mirror, pairs};

pub struct Chine {
    pub skeleton: Skeleton,
    pub state: AnimationState,
    scratch: RenderScratch,
    mirrored: bool,
}

impl Candidate for Chine {
    const NAME: &'static str = "chine 0.2.0";
    type Data = Arc<SkeletonData>;

    fn load(atlas: &str, bytes: &[u8], binary: bool) -> Result<Self::Data, String> {
        let mut data = if binary {
            chine::binary::from_binary(bytes).map_err(|e| e.to_string())?
        } else {
            chine::load::from_json(std::str::from_utf8(bytes).map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())?
        };
        bind_atlas(&mut data, &Atlas::parse(atlas));
        Ok(Arc::new(data))
    }

    fn start(data: &Self::Data, s: &Scenario, y_down: YDown) -> Result<Self, String> {
        if s.skins.len() > 1 {
            return Err("skins cannot be combined".into());
        }
        if s.gravity.is_some() || s.wind.is_some() {
            return Err("skeleton wind and gravity are fixed".into());
        }
        let mut skeleton = Skeleton::new(Arc::clone(data));
        let mirrored = s.y_down && y_down == YDown::Mirror;
        if s.y_down && !mirrored {
            skeleton.scale_y = -1.0;
        }
        if let Some(skin) = s.skins.first() {
            skeleton.set_skin(skin);
        }
        skeleton.set_slots_to_setup_pose();
        let mut state = AnimationState::new();
        state.default_mix = s.default_mix;
        Ok(Self {
            skeleton,
            state,
            scratch: RenderScratch::new(),
            mirrored,
        })
    }

    fn command(&mut self, op: &Op) -> Result<(), String> {
        if op.additive {
            return Err("no additive tracks".into());
        }
        if op.op != "set" {
            return Err("no queue delay and no empty animation".into());
        }
        let animation = Arc::clone(
            self.skeleton
                .data()
                .find_animation(&op.name)
                .ok_or("unknown animation")?,
        );
        let entry = self.state.set_animation_on(op.track, animation, op.looping);
        entry.alpha = op.alpha.unwrap_or(1.0);
        Ok(())
    }

    fn step(&mut self, dt: f32, [dx, dy]: [f32; 2]) {
        self.state.update(dt);
        self.skeleton.update(dt);
        self.skeleton.set_bones_to_setup_pose();
        self.state.apply(&mut self.skeleton);
        self.skeleton.x += dx;
        self.skeleton.y += if self.mirrored { -dy } else { dy };
        self.skeleton.update_world_transform();
    }

    fn events(&mut self, step: u32, out: &mut Vec<LoggedEvent>) {
        out.extend(self.skeleton.events().iter().map(|e| LoggedEvent {
            step,
            kind: "event".into(),
            name: Some(e.name.clone()),
            time: e.time,
            int: e.int_value,
            float: e.float_value,
            string: e.string_value.clone(),
            volume: e.volume,
            balance: e.balance,
            ..LoggedEvent::default()
        }));
        self.skeleton.clear_events();
    }

    fn frame(&mut self) -> Frame {
        let skeleton = &self.skeleton;
        // It also emits fully transparent slots, which the official renderer leaves out.
        let parts = render_with(skeleton, &mut self.scratch)
            .iter()
            .filter(|c| c.color.a > 0.0)
            .map(|c| Part {
                slot: None,
                page: c.page as u32,
                blend: c.blend as u32,
                color: [c.color.r, c.color.g, c.color.b, c.color.a],
                dark: c.dark_color.map(|d| [d.r, d.g, d.b]),
                positions: c.positions.iter().map(|p| [p.x, p.y]).collect(),
                uvs: pairs(&c.uvs),
                indices: c.triangles.iter().map(|&i| i.into()).collect(),
            })
            .collect();
        let mut frame = Frame {
            step: 0,
            poses_only: false,
            bones: skeleton
                .bones()
                .iter()
                .map(|b| {
                    b.active()
                        .then(|| [b.a(), b.b(), b.c(), b.d(), b.world_x(), b.world_y()])
                })
                .collect(),
            draw_order: skeleton.draw_order().iter().map(|&i| i as u32).collect(),
            slots: skeleton
                .slots()
                .iter()
                .map(|s| SlotState {
                    attachment: s.attachment.clone(),
                    sequence: s.sequence_index,
                    color: [s.color.r, s.color.g, s.color.b, s.color.a],
                    dark: s.dark_color.map(|d| [d.r, d.g, d.b]),
                })
                .collect(),
            parts,
            bounds: None,
            boxes: None,
        };
        if self.mirrored {
            mirror(&mut frame);
        }
        frame
    }

    fn draw(&mut self) -> usize {
        render_with(&self.skeleton, &mut self.scratch)
            .iter()
            .map(|c| c.positions.len())
            .sum()
    }
}
