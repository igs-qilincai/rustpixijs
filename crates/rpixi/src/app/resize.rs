use super::{Context, Services};

/// Identifies a listener for new sizes. Never used twice in an application.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ResizeListenerId(u64);

type Callback = Box<dyn FnMut(&mut Context<'_>)>;

#[derive(Default)]
pub(super) struct ResizeListeners {
    /// The callback is missing while it runs.
    list: Vec<(ResizeListenerId, Option<Callback>)>,
    last_id: u64,
}

impl ResizeListeners {
    fn find(&mut self, id: ResizeListenerId) -> Option<&mut Option<Callback>> {
        let mut list = self.list.iter_mut();
        list.find(|(other, _)| *other == id)
            .map(|(_, callback)| callback)
    }
}

impl Services {
    /// Calls `callback` whenever [`Context::resize`] is called, by the application, its window or the page. This is the
    /// event `resize` of the renderer in PixiJS.
    pub fn on_resize(
        &mut self,
        callback: impl FnMut(&mut Context<'_>) + 'static,
    ) -> ResizeListenerId {
        let listeners = &mut self.resize_listeners;
        listeners.last_id += 1;
        let id = ResizeListenerId(listeners.last_id);
        listeners.list.push((id, Some(Box::new(callback))));
        id
    }

    /// Returns whether there was such a listener.
    pub fn off_resize(&mut self, id: ResizeListenerId) -> bool {
        let list = &mut self.resize_listeners.list;
        let count = list.len();
        list.retain(|(other, _)| *other != id);
        list.len() < count
    }
}

impl Context<'_> {
    /// Changes the size of the screen, given in logical units, and its resolution. The stage has to be drawn again
    /// after that, which the next frame does if the ticker runs.
    pub fn resize(&mut self, width: f32, height: f32, resolution: f32) {
        self.app.renderer.resize(width, height, resolution);
        #[cfg(target_arch = "wasm32")]
        {
            let screen = self.app.screen();
            self.app.page.set_size(screen.width, screen.height);
        }
        self.update_pool();
        let until = self.app.resize_listeners.last_id;
        let mut last = 0;
        loop {
            let list = &mut self.app.resize_listeners.list;
            let next = list.iter_mut().find_map(|(id, callback)| {
                let is_next = id.0 > last && id.0 <= until;
                Some((*id, callback.take_if(|_| is_next)?))
            });
            let Some((id, mut callback)) = next else {
                break;
            };
            last = id.0;
            callback(self);
            if let Some(place) = self.app.resize_listeners.find(id) {
                *place = Some(callback);
            }
        }
    }
}
