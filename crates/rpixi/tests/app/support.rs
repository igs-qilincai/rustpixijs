use std::cell::{Cell, RefCell};
use std::fmt::Debug;
use std::rc::Rc;

use rpixi::app::testing::{TestDevices, TestRenderer};
use rpixi::app::{App, Context, Frame, Tick};
use rpixi_core::interface::{NodeId, SamplerStyle, ScaleMode, TextureDescriptor, WrapMode};
use rpixi_core::scene::{Scene, Sprite};
use rpixi_render::registry::ManualClock;

/// An application without a GPU whose time only goes on with [`Stand::step`].
pub struct Stand {
    pub app: App,
    pub clock: ManualClock,
    /// How often the screen has shown something new.
    pub frames: Rc<Cell<u32>>,
    pub devices: Rc<TestDevices>,
}

impl Stand {
    /// The ticker runs already.
    pub fn new() -> Self {
        let renderer = TestRenderer::new();
        let (frames, devices) = (renderer.frames(), renderer.devices());
        let clock = ManualClock::default();
        let mut app = App::with_renderer(renderer, Rc::new(clock.clone()));
        app.with(|cx| cx.app.ticker.start());
        Self {
            app,
            clock,
            frames,
            devices,
        }
    }

    pub fn step(&mut self, ms: f64) -> Frame {
        self.clock.advance(ms);
        let frame = self.app.frame().unwrap();
        assert_eq!(texts(&frame.report.errors), [""; 0]);
        frame
    }
}

/// What happened, in order.
#[derive(Debug)]
pub struct Log<T>(Rc<RefCell<Vec<T>>>);

impl<T> Clone for Log<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<T> Default for Log<T> {
    fn default() -> Self {
        Self(Rc::default())
    }
}

impl<T: Clone + 'static> Log<T> {
    pub fn add(&self, entry: T) {
        self.0.borrow_mut().push(entry);
    }

    pub fn take(&self) -> Vec<T> {
        self.0.take()
    }

    /// A callback of the ticker that only leaves an entry.
    pub fn entry(&self, entry: T) -> impl FnMut(&mut Context<'_>, &Tick) + 'static {
        let log = self.clone();
        move |_, _| log.add(entry.clone())
    }
}

pub fn texts(errors: &[impl ToString]) -> Vec<String> {
    errors.iter().map(ToString::to_string).collect()
}

/// A sprite with a texture of one color.
pub fn square(scene: &mut Scene, parent: NodeId, size: u32, color: [u8; 4]) -> NodeId {
    let descriptor = TextureDescriptor {
        style: SamplerStyle::new(WrapMode::ClampToEdge, ScaleMode::Nearest),
        ..TextureDescriptor::new(size, size)
    };
    let pixels = color.repeat((size * size) as usize);
    let texture = scene.textures.create(descriptor, pixels).unwrap();
    let sprite = scene.create(Sprite::new(texture));
    scene.add_child(parent, sprite).unwrap();
    sprite
}
