use super::{Action, Callback, Ease, Position, Repeat};

/// A custom tween can use the same schedule as a property. An absent
/// position means the timeline has rewound past this tween's start.
#[derive(Clone, Copy, Debug)]
pub struct Sample {
    pub position: Option<Position>,
    pub ease: Ease,
}

impl Sample {
    pub fn value(self, from: f64, to: f64) -> f64 {
        self.position
            .map_or(from, |p| self.ease.value(from, to, p.progress))
    }
}

/// By default a tween inherits its timeline's duration and easing.
pub struct Tween<T> {
    pub(super) action: Action<T>,
    pub(super) duration: Option<f64>,
    pub(super) ease: Option<Ease>,
    pub(super) delay: f64,
    pub(super) repeat: Repeat,
    pub(super) yoyo: bool,
    pub(super) repeat_delay: f64,
    pub(super) complete: Option<Callback<T>>,
}

impl<T> Tween<T> {
    pub(super) fn action(action: Action<T>) -> Self {
        Self {
            action,
            duration: None,
            ease: None,
            delay: 0.0,
            repeat: Repeat::Times(0),
            yoyo: false,
            repeat_delay: 0.0,
            complete: None,
        }
    }

    pub fn new(render: impl FnMut(&mut T, Sample) + 'static) -> Self {
        Self::action(Action::Render(Box::new(render)))
    }

    pub fn duration(mut self, seconds: f64) -> Self {
        self.duration = Some(seconds);
        self
    }

    pub fn ease(mut self, ease: Ease) -> Self {
        self.ease = Some(ease);
        self
    }

    pub fn delay(mut self, seconds: f64) -> Self {
        self.delay = seconds;
        self
    }

    pub fn repeat(mut self, repeat: Repeat, yoyo: bool, delay: f64) -> Self {
        self.repeat = repeat;
        self.yoyo = yoyo;
        self.repeat_delay = delay;
        self
    }

    pub fn on_complete(mut self, complete: impl FnMut(&mut T) + 'static) -> Self {
        self.complete = Some(Box::new(complete));
        self
    }

    pub fn set(field: impl Fn(&mut T) -> &mut f64 + 'static, value: f64) -> Self {
        Self::to(field, value).duration(0.0)
    }

    pub fn to(field: impl Fn(&mut T) -> &mut f64 + 'static, value: f64) -> Self {
        Self::to_with(field, move |_| value)
    }

    /// Both values are read once, when the playhead reaches this tween.
    pub fn to_with(
        field: impl Fn(&mut T) -> &mut f64 + 'static,
        mut target: impl FnMut(&T) -> f64 + 'static,
    ) -> Self {
        let mut ends = None;
        Self::new(move |state, sample| {
            let (from, to) = *ends.get_or_insert_with(|| (*field(state), target(state)));
            *field(state) = sample.value(from, to);
        })
    }

    /// Apply the starting value now, as in the staggered from-tweens.
    pub fn from(state: &mut T, field: impl Fn(&mut T) -> &mut f64 + 'static, start: f64) -> Self {
        let end = *field(state);
        Self::from_to(Some(state), field, start, end)
    }

    /// Pass the target to apply `from` immediately. Pass None for
    /// immediateRender=false, which preserves its old value until the start.
    pub fn from_to(
        now: Option<&mut T>,
        field: impl Fn(&mut T) -> &mut f64 + 'static,
        from: f64,
        to: f64,
    ) -> Self {
        if let Some(state) = now {
            *field(state) = from;
        }
        let mut previous = None;
        Self::new(move |state, sample| {
            let value = field(state);
            let original = *previous.get_or_insert(*value);
            *value = if sample.position.is_none() {
                original
            } else {
                sample.value(from, to)
            };
        })
    }
}
