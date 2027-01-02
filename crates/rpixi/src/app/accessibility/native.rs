//! Maps one scene projection to a window tree and hands requests back to the UI thread.

use std::sync::{Arc, Mutex, PoisonError, Weak};

use accesskit::{
    Action, ActionHandler, ActionRequest, ActivationHandler, DeactivationHandler, Node,
    NodeId as Id, Rect, Role, TreeId, TreeInfo, TreeUpdate,
};
use accesskit_winit::Adapter;
use rpixi_core::interface::NodeId;
use slotmap::{Key, KeyData};
use winit::event::{ElementState, WindowEvent};
use winit::event_loop::ActiveEventLoop;
use winit::keyboard::{Key as KeyboardKey, NamedKey};
use winit::window::Window;

use super::{AccessRole, Accessibility, Request};

const ROOT: Id = Id(0);

fn key(id: NodeId) -> Id {
    Id(id.data().as_ffi())
}

impl Accessibility {
    /// A complete tree for a custom desktop runner. AccessKit uses physical
    /// pixels relative to the window. `run` supplies the window scale factor.
    pub fn accesskit_tree(&self, scale: f64) -> TreeUpdate {
        let root = Node::new(Role::Window);
        let mut nodes = Vec::with_capacity(self.shown.len() + 1);
        nodes.push((ROOT, root));
        for (&id, entry) in &self.shown {
            let target = &entry.target;
            let mut node = Node::new(match target.role {
                AccessRole::Button => Role::Button,
                AccessRole::Heading(_) => Role::Heading,
                AccessRole::Link => Role::Link,
                AccessRole::Image => Role::Image,
                AccessRole::Group => Role::Group,
            });
            if let AccessRole::Heading(level) = target.role {
                node.set_level(usize::from(level.clamp(1, 6)));
            }
            let label = target.name();
            if let Some(title) = &target.title
                && title != &label
            {
                node.set_description(title.clone());
            }
            node.set_label(label);
            node.add_action(Action::Focus);
            node.add_action(Action::Blur);
            if matches!(target.role, AccessRole::Button | AccessRole::Link) {
                node.add_action(Action::Click);
            }
            let rect = entry.bounds;
            let px = |x| f64::from(x) * scale;
            node.set_bounds(Rect::new(
                px(rect.left()),
                px(rect.top()),
                px(rect.right()),
                px(rect.bottom()),
            ));
            let parent = entry
                .parent
                .and_then(|id| self.shown.get_index_of(&id))
                .map_or(0, |index| index + 1);
            nodes[parent].1.push_child(key(id));
            nodes.push((key(id), node));
        }
        TreeUpdate {
            nodes,
            tree: Some(TreeInfo::new(ROOT)),
            tree_id: TreeId::ROOT,
            focus: self.focused.map_or(ROOT, key),
        }
    }
}

// The adapter can call these on a different thread, even before the first frame.
#[derive(Clone)]
struct Inbox {
    requests: Arc<Mutex<Vec<Request>>>,
    window: Weak<Window>,
}

impl Inbox {
    fn send(&self, request: Request) {
        self.requests
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(request);
        if let Some(window) = self.window.upgrade() {
            window.request_redraw();
        }
    }
}

impl ActivationHandler for Inbox {
    fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
        self.send(Request::Active(true));
        None
    }
}

impl DeactivationHandler for Inbox {
    fn deactivate_accessibility(&mut self) {
        self.send(Request::Active(false));
    }
}

impl ActionHandler for Inbox {
    fn do_action(&mut self, request: ActionRequest) {
        if request.target_tree != TreeId::ROOT {
            return;
        }
        let node = NodeId::from(KeyData::from_ffi(request.target_node.0));
        match request.action {
            Action::Focus => self.send(Request::Focus(Some(node))),
            Action::Blur => self.send(Request::Blur(node)),
            Action::Click => self.send(Request::Click(Some(node))),
            _ => {}
        }
    }
}

pub(in crate::app) struct Bridge {
    adapter: Adapter,
    inbox: Inbox,
    shift: bool,
}

impl Bridge {
    pub(in crate::app) fn new(events: &ActiveEventLoop, window: &Arc<Window>) -> Self {
        let inbox = Inbox {
            requests: Arc::default(),
            window: Arc::downgrade(window),
        };
        let adapter = Adapter::with_direct_handlers(
            events,
            window,
            inbox.clone(),
            inbox.clone(),
            inbox.clone(),
        );
        Self {
            adapter,
            inbox,
            shift: false,
        }
    }

    pub(in crate::app) fn event(&mut self, window: &Window, event: &WindowEvent, active: bool) {
        self.adapter.process_event(window, event);
        match event {
            WindowEvent::ModifiersChanged(modifiers) => self.shift = modifiers.state().shift_key(),
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                match event.logical_key.as_ref() {
                    KeyboardKey::Named(NamedKey::Tab) => self.inbox.send(Request::Tab(self.shift)),
                    KeyboardKey::Named(NamedKey::Enter | NamedKey::Space)
                        if active && !event.repeat =>
                    {
                        self.inbox.send(Request::Click(None))
                    }
                    _ => {}
                }
            }
            WindowEvent::Focused(false) => self.inbox.send(Request::Focus(None)),
            WindowEvent::CursorMoved { .. } if active => self.inbox.send(Request::MouseMove),
            _ => {}
        }
    }

    pub(in crate::app) fn receive(&self, tree: &mut Accessibility) {
        let mut requests = self
            .inbox
            .requests
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        tree.pending.append(&mut requests);
    }
    pub(in crate::app) fn update(&mut self, tree: &Accessibility, scale: f64) {
        self.adapter.update_if_active(|| tree.accesskit_tree(scale));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{AccessibilityOptions, AccessibleTarget};
    use crate::events::EventType;
    use rpixi_core::interface::NodeKind;
    use rpixi_core::scene::Scene;

    #[test]
    fn adapter_requests_are_queued_and_stale_actions_do_not_change_focus() {
        let mut scene = Scene::new();
        let parent = scene.create(NodeKind::Container);
        let child = scene.create(NodeKind::Container);
        scene.add_child(parent, child).unwrap();
        let mut tree = Accessibility::new(AccessibilityOptions::default());
        for id in [parent, child] {
            tree.set(
                id,
                AccessibleTarget {
                    accessible: true,
                    ..Default::default()
                },
            );
        }
        let mut inbox = Inbox {
            requests: Arc::default(),
            window: Weak::new(),
        };
        let read = inbox.requests.clone();
        let update = |tree: &mut Accessibility| {
            tree.pending.append(&mut read.lock().unwrap());
            tree.sync(&scene, parent, None);
        };
        let request = |action, id| ActionRequest {
            action,
            target_tree: TreeId::ROOT,
            target_node: key(id),
            data: None,
        };
        assert!(inbox.request_initial_tree().is_none());
        inbox.do_action(request(Action::Focus, child));
        inbox.do_action(request(Action::Click, child));
        update(&mut tree);
        assert!(tree.is_active());
        assert_eq!(tree.focused(), Some(child));
        assert_eq!(
            tree.events,
            [
                (child, EventType::MouseOver),
                (child, EventType::Click),
                (child, EventType::PointerTap),
                (child, EventType::Tap)
            ]
        );
        tree.events.clear();
        tree.remove(child);
        inbox.do_action(request(Action::Focus, parent));
        inbox.do_action(request(Action::Focus, child));
        inbox.do_action(request(Action::Blur, child));
        inbox.do_action(request(Action::Click, child));
        update(&mut tree);
        assert_eq!(tree.focused(), Some(parent));
        assert_eq!(
            tree.events,
            [(child, EventType::MouseOut), (parent, EventType::MouseOver)]
        );
        inbox.send(Request::MouseMove);
        update(&mut tree);
        assert!(!tree.is_active());
        assert_eq!(tree.focused(), None);
        tree.set_active(true);
        inbox.deactivate_accessibility();
        update(&mut tree);
        assert!(!tree.is_active());
    }
}
