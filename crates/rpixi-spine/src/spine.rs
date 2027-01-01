use std::cell::RefCell;
use std::collections::VecDeque;
use std::sync::Arc;

use rpixi_core::bounds::Bounds;
use rpixi_core::interface::ElementDesc;
use rpixi_core::math::Matrix;
use rpixi_core::shapes::Rectangle;
use spine2d::{
    AnimationEventRecord, AnimationState, AnimationStateData, AnimationStateEvent, Bone, Error,
    Physics, Skeleton, SkeletonBounds, SkeletonRenderer, SkinData,
};

use crate::meshes::{Meshes, SlotMesh};
use crate::movement::{Host, Movement};
use crate::slot_objects::SlotObject;
use crate::view::Plan;
use crate::{SpineData, SpineError};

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

#[derive(Default)]
struct PendingEvents {
    // The runtime appends a whole batch to a Vec before returning.
    incoming: Vec<AnimationEventRecord>,
    queue: VecDeque<AnimationEventRecord>,
    dropped: u64,
}

impl PendingEvents {
    fn collect(&mut self) {
        for event in self.incoming.drain(..) {
            if self.queue.len() == Spine::MAX_PENDING_EVENTS {
                if self.dropped == 0 {
                    log::warn!(
                        "Spine event queue full, discarding oldest events. Call Spine::drain_events regularly."
                    );
                }
                self.dropped = self.dropped.saturating_add(1);
                self.queue.pop_front();
            }
            self.queue.push_back(event);
        }
        if self.incoming.capacity() > Spine::MAX_PENDING_EVENTS {
            self.incoming = Vec::new();
        }
    }
}

/// A posed instance of a skeleton together with its animation tracks.
///
/// It is a [`View`](rpixi_core::interface::View), so `scene.create_view(Spine::new(&data))` makes a node that shows it,
/// and `scene.view_mut::<Spine>(node)` gets it back. Time passes on [`Spine::update`] or [`Spine::update_in_scene`].
pub struct Spine {
    pub(crate) data: SpineData,
    pub(crate) skeleton: Skeleton,
    pub(crate) state: AnimationState,
    events: PendingEvents,
    pub(crate) movement: Movement,
    pub(crate) two_color: bool,
    /// Of the present pose unless `is_outdated`.
    pub(crate) meshes: Meshes,
    is_outdated: bool,
    /// Of the present pose, once someone asked for it.
    pub(crate) bounds: RefCell<Option<Bounds>>,
    pub(crate) fixed_bounds: Option<Rectangle>,
    pub(crate) objects: Vec<SlotObject>,
    pub(crate) plan: Plan,
}

impl Spine {
    /// Maximum number of unread animation events per skeleton. New events replace the oldest when full.
    pub const MAX_PENDING_EVENTS: usize = 1024;

    /// Starts in the setup pose with the default skin.
    pub fn new(data: &SpineData) -> Self {
        let mut skeleton = Skeleton::new(Arc::clone(&data.skeleton));
        skeleton.set_y_down(true);
        let mut spine = Self {
            data: data.clone(),
            skeleton,
            state: AnimationState::new(AnimationStateData::new(Arc::clone(&data.skeleton))),
            events: PendingEvents::default(),
            movement: Movement::default(),
            two_color: data.has_dark_tint(),
            meshes: Meshes::default(),
            is_outdated: true,
            bounds: RefCell::default(),
            fixed_bounds: None,
            objects: Vec::new(),
            plan: Plan::default(),
        };
        // Physics start with the first update, in the pose of the animations that are played by then.
        spine.skeleton.update_world_transform(Physics::None);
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
        // Newly active bones need world transforms even if the animation is paused.
        self.skeleton.update_world_transform(Physics::Pose);
        self.changed();
        Ok(())
    }

    /// Red, green, blue and alpha of the whole skeleton, not premultiplied. White and opaque at first.
    pub fn color(&self) -> [f32; 4] {
        self.skeleton.color()
    }

    /// The alpha also applies to nodes in slots. They follow the color if
    /// [`follow_slot_color`](crate::SlotObjectOptions::follow_slot_color) is set.
    pub fn set_color(&mut self, color: [f32; 4]) {
        self.skeleton.set_color(color);
        self.changed();
    }

    /// Whether all slots are drawn with the material for two colors, which needs [`register`](crate::register).
    pub const fn two_color(&self) -> bool {
        self.two_color
    }

    /// Without it, slots ignore their dark color. At first, it is on if any slot of the skeleton has one.
    pub const fn set_two_color(&mut self, two_color: bool) {
        self.is_outdated |= self.two_color != two_color;
        self.two_color = two_color;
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
        self.change_track(|state| state.set_animation(track, animation, looping))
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
        self.change_track(|state| state.add_animation(track, animation, looping, delay))
    }

    /// Fades the track back to the setup pose over the given seconds. That is an animation of its own, called
    /// `<empty>` in the events it causes.
    pub fn stop(&mut self, track: usize, seconds: f32) -> Result<(), SpineError> {
        self.change_track(|state| state.set_empty_animation(track, seconds))
    }

    fn change_track<T>(
        &mut self,
        change: impl FnOnce(&mut AnimationState) -> Result<T, Error>,
    ) -> Result<(), SpineError> {
        let result = self.state.capture_events(&mut self.events.incoming, change);
        self.events.collect();
        result.map(drop).map_err(invalid)
    }

    /// Advances animations and physics and computes the pose. Time that is negative or not finite counts as none.
    /// This standalone update forgets the previous node transform. Use [`Self::update_in_scene`] to inherit movement.
    pub fn update(&mut self, seconds: f32) {
        self.advance(seconds, None);
    }

    pub(crate) fn advance(&mut self, seconds: f32, host: Option<Host>) {
        let seconds = if seconds.is_finite() {
            seconds.max(0.0)
        } else {
            0.0
        };
        self.state
            .update_with_events(seconds, &mut self.events.incoming);
        self.skeleton.update(seconds);
        if let Err(error) = self
            .state
            .try_apply_with_events(&mut self.skeleton, &mut self.events.incoming)
        {
            log::error!("cannot apply Spine animations: {error}");
        }
        self.events.collect();
        self.movement.apply(&mut self.skeleton, host);
        self.skeleton.update_world_transform(Physics::Update);
        self.changed();
    }

    /// The pose is another one, or what it shows.
    fn changed(&mut self) {
        self.is_outdated = true;
        *self.bounds.get_mut() = None;
    }

    /// Computes the meshes if the pose is another one.
    pub(crate) fn refresh(&mut self) {
        if std::mem::take(&mut self.is_outdated) {
            let atlas = &self.data.atlas.inner;
            self.meshes.compute(&self.skeleton, atlas, self.two_color);
        }
    }

    /// What is drawn, if there are textures.
    pub(crate) fn elements(&self) -> impl Iterator<Item = ElementDesc<'_>> {
        let elements = self.meshes.elements(self.data.atlas.textures());
        elements.filter(|element| element.texture.is_some())
    }

    /// Number of unread events discarded due to overflow since this skeleton was created. Saturates at `u64::MAX`.
    pub const fn dropped_events(&self) -> u64 {
        self.events.dropped
    }

    /// Takes the most recent [`Self::MAX_PENDING_EVENTS`] unread events, oldest first. This skeleton logs a warning
    /// the first time it runs out of space. Draining leaves [`Self::dropped_events`] unchanged.
    pub fn drain_events(&mut self) -> impl Iterator<Item = SpineEvent> {
        self.events.queue.drain(..).map(|record| SpineEvent {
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
    pub fn for_each_slot(&mut self, visit: impl FnMut(SlotMesh<'_>)) {
        self.refresh();
        self.meshes.slots().for_each(visit);
    }

    /// All slot indices back to front, including those that show nothing.
    pub fn draw_order(&self) -> &[usize] {
        self.skeleton.draw_order()
    }

    /// Name of the attachment in the current pose, including attachments which do not draw an image.
    pub fn attachment_name(&self, slot: usize) -> Option<&str> {
        Some(
            self.skeleton
                .slots()
                .get(slot)?
                .applied_attachment()?
                .name(),
        )
    }

    /// Maps y-down content attached to a bone into skeleton space. The translation is the bone's position. `None` for an
    /// unknown bone or one the current skins leave out.
    pub fn bone_transform(&self, bone: usize) -> Option<Matrix> {
        let bone = self
            .skeleton
            .bones()
            .get(bone)
            .filter(|bone| bone.is_active())?;
        Some(bone_matrix(bone))
    }

    /// Smallest box around the visible geometry in skeleton space, without what is clipped away. `None` when nothing is
    /// visible.
    pub fn visible_bounds(&self) -> Option<Rectangle> {
        // The runtime checks the alpha of the slot and attachment only.
        if self.color()[3] <= 0.0 {
            return None;
        }
        let mut renderer = SkeletonRenderer::new();
        let (x, y, width, height) =
            renderer.render_bounds(&self.skeleton, Some(&self.data.atlas.inner))?;
        Some(Rectangle::new(x, y, width, height))
    }

    /// The slot of the first bounding box attachment that contains the point, given in skeleton space.
    pub fn hit_test(&self, x: f32, y: f32) -> Option<usize> {
        let mut boxes = SkeletonBounds::new();
        boxes.update(&self.skeleton, true);
        boxes.contains_point_slot(x, y)
    }

    /// Lets physics react to the display object having moved by this much in skeleton space.
    pub fn physics_translate(&mut self, x: f32, y: f32) {
        self.skeleton.physics_translate(x, y);
    }
}

/// From y-down content attached to a bone to skeleton space.
pub(crate) fn bone_matrix(bone: &Bone) -> Matrix {
    // A bone's own y axis points up, so it is flipped for the content.
    Matrix::new(
        bone.a(),
        bone.c(),
        -bone.b(),
        -bone.d(),
        bone.world_x(),
        bone.world_y(),
    )
}

pub(crate) fn invalid(error: Error) -> SpineError {
    match error {
        Error::UnknownAnimation { name } => SpineError::UnknownAnimation(name),
        Error::UnknownSkin { name } => SpineError::UnknownSkin(name),
        error => SpineError::InvalidArgument(error.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    #[test]
    fn the_last_node_releases_its_shared_skeleton_and_atlas() {
        use rpixi_core::scene::Scene;

        let mut scene = Scene::new();
        let atlas = crate::SpineAtlas::parse("page.png\n\tsize: 8, 8\n").unwrap();
        let source = r#"{"skeleton":{"spine":"4.3.00"},"bones":[{"name":"root"}]}"#;
        let data = SpineData::from_json(source, &atlas).unwrap();
        let skeleton = Arc::downgrade(&data.skeleton);
        let pages = Arc::downgrade(&atlas.inner);
        let [first, second] = [(); 2].map(|()| scene.create_view(Spine::new(&data)));
        drop(data);
        drop(atlas);
        scene.destroy(first).unwrap();
        assert!(skeleton.upgrade().is_some());
        assert!(pages.upgrade().is_some());
        scene.destroy(second).unwrap();
        assert!(skeleton.upgrade().is_none());
        assert!(pages.upgrade().is_none());
    }

    struct Warnings(AtomicUsize);

    impl log::Log for Warnings {
        fn enabled(&self, metadata: &log::Metadata<'_>) -> bool {
            metadata.level() == log::Level::Warn && metadata.target() == "rpixi_spine::spine"
        }

        fn log(&self, record: &log::Record<'_>) {
            if self.enabled(record.metadata()) {
                self.0.fetch_add(1, Ordering::Relaxed);
            }
        }

        fn flush(&self) {}
    }

    #[test]
    fn a_burst_warns_once_releases_temporary_storage_and_saturates_the_count() {
        static WARNINGS: Warnings = Warnings(AtomicUsize::new(0));
        log::set_logger(&WARNINGS).expect("test logger");
        log::set_max_level(log::LevelFilter::Warn);
        let mut events = PendingEvents::default();
        let mut state = AnimationState::new(AnimationStateData::new(Default::default()));
        state
            .capture_events(&mut events.incoming, |state| {
                state.set_animation(0, spine2d::Animation::new("idle"), true)
            })
            .expect("animation");
        let start = events.incoming.pop().expect("start");
        events.incoming = vec![start.clone(); Spine::MAX_PENDING_EVENTS];
        events.collect();
        assert_eq!(WARNINGS.0.load(Ordering::Relaxed), 0);
        events.incoming = vec![start.clone(); Spine::MAX_PENDING_EVENTS + 2];
        events.collect();
        assert_eq!(events.queue.len(), Spine::MAX_PENDING_EVENTS);
        assert_eq!(events.dropped, Spine::MAX_PENDING_EVENTS as u64 + 2);
        assert!(events.incoming.capacity() <= Spine::MAX_PENDING_EVENTS);
        assert_eq!(WARNINGS.0.load(Ordering::Relaxed), 1);
        events.dropped = u64::MAX - 1;
        events.incoming.extend([start.clone(), start]);
        events.collect();
        assert_eq!(events.dropped, u64::MAX);
        assert_eq!(WARNINGS.0.load(Ordering::Relaxed), 1);
    }
}
