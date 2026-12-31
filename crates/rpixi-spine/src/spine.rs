use std::sync::Arc;

use rpixi_core::math::Matrix;
use rpixi_core::shapes::Rectangle;
use spine2d::{
    AnimationEventRecord, AnimationState, AnimationStateData, AnimationStateEvent, AttachmentData,
    Error, Physics, Skeleton, SkeletonBounds, SkeletonRenderer, SkinData,
};

use crate::{SpineData, SpineError};

/// How a slot is composited.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BlendMode {
    Normal,
    Additive,
    Multiply,
    Screen,
}

/// The visible geometry of one slot, already clipped.
#[derive(Clone, Copy, Debug)]
pub struct SlotMesh<'a> {
    /// Index into [`SpineData::slots`].
    pub slot: usize,
    /// Index into [`SpineAtlas::pages`](crate::SpineAtlas::pages).
    pub page: usize,
    pub blend: BlendMode,
    /// Product of the skeleton, slot and attachment colors, not premultiplied.
    pub color: [f32; 4],
    /// Color that dark texels are tinted to, for slots with two-color tinting.
    pub dark_color: Option<[f32; 3]>,
    /// In skeleton space, y down.
    pub positions: &'a [[f32; 2]],
    pub uvs: &'a [[f32; 2]],
    /// Triangle list. Clipping can change its length and content from frame to frame.
    pub indices: &'a [u32],
}

/// Something that happened on an animation track.
#[derive(Clone, Debug, PartialEq)]
pub struct SpineEvent {
    pub track: usize,
    pub animation: String,
    pub kind: SpineEventKind,
}

#[derive(Clone, Debug, PartialEq)]
pub enum SpineEventKind {
    /// The animation became the current one of its track.
    Start,
    /// Another animation replaced it. It may keep playing while it is mixed out.
    Interrupt,
    /// It will not be applied again.
    End,
    /// Its entry was discarded, whether or not it ever started.
    Dispose,
    /// It reached its end. Looping animations repeat this.
    Complete,
    /// It passed an event placed in the Spine Editor.
    Keyed(KeyedEvent),
}

#[derive(Clone, Debug, PartialEq)]
pub struct KeyedEvent {
    pub name: String,
    /// Position in the animation, in seconds.
    pub time: f32,
    pub int: i32,
    pub float: f32,
    pub string: String,
    /// Path of the sound to play, empty for events without audio.
    pub audio_path: String,
    pub volume: f32,
    pub balance: f32,
}

/// A posed instance of a skeleton together with its animation tracks.
pub struct Spine {
    data: SpineData,
    skeleton: Skeleton,
    state: AnimationState,
    renderer: SkeletonRenderer,
    hit_boxes: SkeletonBounds,
    records: Vec<AnimationEventRecord>,
}

impl Spine {
    /// Starts in the setup pose with the default skin.
    pub fn new(data: &SpineData) -> Self {
        let mut skeleton = Skeleton::new(Arc::clone(&data.skeleton));
        skeleton.set_y_down(true);
        let mut spine = Self {
            data: data.clone(),
            skeleton,
            state: AnimationState::new(AnimationStateData::new(Arc::clone(&data.skeleton))),
            renderer: SkeletonRenderer::new(),
            hit_boxes: SkeletonBounds::new(),
            records: Vec::new(),
        };
        spine.update(0.0);
        spine
    }

    pub fn data(&self) -> &SpineData {
        &self.data
    }

    /// Wears the given skins together, later ones winning where they overlap. An empty list leaves the default skin.
    pub fn set_skins(&mut self, names: &[&str]) -> Result<(), SpineError> {
        let mut combined = SkinData::for_skeleton("rpixi", self.data.skeleton.id());
        for &name in names {
            let skin = self
                .data
                .skeleton
                .find_skin(name)
                .ok_or_else(|| SpineError::UnknownSkin(name.to_owned()))?;
            combined.add_skin(skin).map_err(invalid)?;
        }
        if names.is_empty() {
            self.skeleton.clear_skin();
        } else {
            self.skeleton
                .set_custom_skin(Arc::new(combined))
                .map_err(invalid)?;
        }
        self.skeleton.setup_pose_slots();
        Ok(())
    }

    /// Sets how long changes between animations are blended, in seconds.
    pub fn set_default_mix(&mut self, seconds: f32) -> Result<(), SpineError> {
        self.state
            .data_mut()
            .set_default_mix(seconds)
            .map_err(invalid)
    }

    /// Plays an animation now, replacing whatever the track plays or has queued.
    pub fn play(&mut self, track: usize, animation: &str, looping: bool) -> Result<(), SpineError> {
        self.state
            .capture_events(&mut self.records, |state| {
                state.set_animation(track, animation, looping)
            })
            .map(drop)
            .map_err(invalid)
    }

    /// Plays an animation after the last one of the track. A positive delay counts from the start of that one. Zero or
    /// less counts from its end minus the time the two are mixed, so that with zero the mix finishes as it ends.
    pub fn queue(
        &mut self,
        track: usize,
        animation: &str,
        looping: bool,
        delay: f32,
    ) -> Result<(), SpineError> {
        self.state
            .capture_events(&mut self.records, |state| {
                state.add_animation(track, animation, looping, delay)
            })
            .map(drop)
            .map_err(invalid)
    }

    /// Fades the track back to the setup pose over the given seconds. That is an animation of its own, called
    /// `<empty>` in the events it causes.
    pub fn stop(&mut self, track: usize, seconds: f32) -> Result<(), SpineError> {
        self.state
            .capture_events(&mut self.records, |state| {
                state.set_empty_animation(track, seconds)
            })
            .map(drop)
            .map_err(invalid)
    }

    /// Advances animations and physics and computes the pose. Time that is negative or not finite counts as none.
    pub fn update(&mut self, seconds: f32) {
        let seconds = if seconds.is_finite() {
            seconds.max(0.0)
        } else {
            0.0
        };
        self.state.update_with_events(seconds, &mut self.records);
        self.skeleton.update(seconds);
        if let Err(error) = self
            .state
            .try_apply_with_events(&mut self.skeleton, &mut self.records)
        {
            log::error!("cannot apply Spine animations: {error}");
        }
        self.skeleton.update_world_transform(Physics::Update);
    }

    /// Takes the events since the last call, in order. They are kept until then, so call this regularly.
    pub fn drain_events(&mut self) -> impl Iterator<Item = SpineEvent> {
        self.records.drain(..).map(|record| SpineEvent {
            track: record.track_index,
            animation: record.animation_name().to_owned(),
            kind: match &record.event {
                AnimationStateEvent::Start => SpineEventKind::Start,
                AnimationStateEvent::Interrupt => SpineEventKind::Interrupt,
                AnimationStateEvent::End => SpineEventKind::End,
                AnimationStateEvent::Dispose => SpineEventKind::Dispose,
                AnimationStateEvent::Complete => SpineEventKind::Complete,
                AnimationStateEvent::Event(event) => SpineEventKind::Keyed(KeyedEvent {
                    name: event.data().name().to_owned(),
                    time: event.time(),
                    int: event.int_value(),
                    float: event.float_value(),
                    string: event.string().to_owned(),
                    audio_path: event.data().audio_path().to_owned(),
                    volume: event.volume(),
                    balance: event.balance(),
                }),
            },
        })
    }

    /// Visits what each slot draws, back to front. Slots that show nothing are left out.
    pub fn for_each_slot(&mut self, mut visit: impl FnMut(SlotMesh<'_>)) {
        let Self {
            data,
            skeleton,
            renderer,
            ..
        } = self;
        renderer.emit(skeleton, Some(&data.atlas.inner), |part| {
            // The part's own colors follow the page's premultiplication, so they are put together again here.
            let (Some(page), Some(slot)) = (part.page_index, skeleton.slots().get(part.slot_index))
            else {
                return;
            };
            let attachment = match part.attachment {
                AttachmentData::Region(region) => region.color(),
                AttachmentData::Mesh(mesh) => mesh.color(),
                _ => return,
            };
            let (whole, own) = (skeleton.color(), slot.applied_color());
            visit(SlotMesh {
                slot: part.slot_index,
                page,
                blend: match part.blend {
                    spine2d::BlendMode::Normal => BlendMode::Normal,
                    spine2d::BlendMode::Additive => BlendMode::Additive,
                    spine2d::BlendMode::Multiply => BlendMode::Multiply,
                    spine2d::BlendMode::Screen => BlendMode::Screen,
                },
                color: std::array::from_fn(|i| whole[i] * own[i] * attachment[i]),
                dark_color: slot
                    .applied_has_dark_color()
                    .then(|| slot.applied_dark_color()),
                positions: part.positions,
                uvs: part.uvs,
                indices: part.indices,
            });
        });
    }

    /// All slot indices back to front, including those that show nothing.
    pub fn draw_order(&self) -> &[usize] {
        self.skeleton.draw_order()
    }

    /// Maps y-down content attached to a bone into skeleton space. The translation is the bone's position. `None` for an
    /// unknown bone or one the current skins leave out.
    pub fn bone_transform(&self, bone: usize) -> Option<Matrix> {
        let bone = self
            .skeleton
            .bones()
            .get(bone)
            .filter(|bone| bone.is_active())?;
        // A bone's own y axis points up, so it is flipped for the content.
        Some(Matrix::new(
            bone.a(),
            bone.c(),
            -bone.b(),
            -bone.d(),
            bone.world_x(),
            bone.world_y(),
        ))
    }

    /// Smallest box around the visible geometry in skeleton space. `None` when nothing is visible.
    pub fn bounds(&mut self) -> Option<Rectangle> {
        let (x, y, width, height) = self
            .renderer
            .render_bounds(&self.skeleton, Some(&self.data.atlas.inner))?;
        Some(Rectangle::new(x, y, width, height))
    }

    /// The slot of the first bounding box attachment that contains the point, given in skeleton space.
    pub fn hit_test(&mut self, x: f32, y: f32) -> Option<usize> {
        self.hit_boxes.update(&self.skeleton, true);
        self.hit_boxes.contains_point_slot(x, y)
    }

    /// Lets physics react to the display object having moved by this much in skeleton space.
    pub fn physics_translate(&mut self, x: f32, y: f32) {
        self.skeleton.physics_translate(x, y);
    }
}

fn invalid(error: Error) -> SpineError {
    match error {
        Error::UnknownAnimation { name } => SpineError::UnknownAnimation(name),
        Error::UnknownSkin { name } => SpineError::UnknownSkin(name),
        error => SpineError::InvalidArgument(error.to_string()),
    }
}
