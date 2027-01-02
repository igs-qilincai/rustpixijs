// Based on PixiJS v8.24.0 src/accessibility/__tests__ (MIT, see THIRD_PARTY_NOTICES.md).
use rpixi::app::{AccessRole, Accessibility, AccessibilityOptions, AccessibleTarget, Context};
use rpixi_core::interface::{HitArea, NodeId, NodeKind};
use rpixi_core::shapes::Rectangle;

use super::support::Stand;

fn target(role: AccessRole, name: &str, tab_index: i32) -> AccessibleTarget {
    AccessibleTarget {
        accessible: true,
        role,
        text: Some(name.into()),
        tab_index,
        ..Default::default()
    }
}

fn add(cx: &mut Context<'_>, parent: NodeId, target: AccessibleTarget) -> NodeId {
    let id = cx.scene.create(NodeKind::Container);
    cx.scene.add_child(parent, id).unwrap();
    cx.app.accessibility.set(id, target);
    id
}

fn sample(cx: &mut Context<'_>) -> [NodeId; 5] {
    let group = add(cx, cx.app.stage(), target(AccessRole::Group, "Tools", -1));
    let title = add(cx, group, target(AccessRole::Heading(2), "Edit", 0));
    let plain = add(cx, group, target(AccessRole::Button, "Undo", 3));
    let mut metadata = target(AccessRole::Button, "Publish", 1);
    metadata.title = Some("Share".into());
    metadata.hint = Some("Make public".into());
    let button = add(cx, group, metadata);
    cx.scene.set_position(button, [4., 5.]).unwrap();
    cx.scene
        .set_hit_area(
            button,
            Some(HitArea::Rectangle(Rectangle::new(1., 2., 28., 20.))),
        )
        .unwrap();
    let link = add(cx, group, target(AccessRole::Link, "Details", 1));
    for (id, y) in [(link, 32.), (plain, 54.), (title, 76.)] {
        cx.scene
            .set_hit_area(
                id,
                Some(HitArea::Rectangle(Rectangle::new(5., y, 60., 18.))),
            )
            .unwrap();
    }
    [group, title, plain, button, link]
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn target_and_activation_defaults() {
    let value = AccessibleTarget::default();
    assert!(!value.accessible);
    assert_eq!(value.role, AccessRole::Button);
    assert!(value.children);
    assert_eq!(
        (value.title, value.hint, value.tab_index, value.text),
        (None, None, 0, None)
    );
    let opts = AccessibilityOptions::default();
    assert!(!opts.enabled_by_default && opts.activate_on_tab && opts.deactivate_on_mouse_move);
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
#[cfg_attr(not(target_arch = "wasm32"), test)]
fn forward_and_reverse_tab_skip_negative_indices_and_leave_the_tree() {
    let mut stand = Stand::new();
    let mut cx = stand.app.context();
    cx.app.accessibility = Accessibility::new(AccessibilityOptions::default());
    let [_, title, plain, button, link] = sample(&mut cx);
    stand.step(16.);
    assert!(!stand.app.context().app.accessibility.is_active());
    for (reverse, steps) in [
        (false, [button, link, plain, title]),
        (true, [title, plain, link, button]),
    ] {
        for next in steps.map(Some).into_iter().chain([None]) {
            stand.app.context().app.accessibility.tab(reverse);
            stand.step(16.);
            let tree = &stand.app.context().app.accessibility;
            assert!(tree.is_active());
            assert_eq!(tree.focus_order(), [button, link, plain, title]);
            assert_eq!(tree.focused(), next);
        }
    }
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
#[cfg_attr(not(target_arch = "wasm32"), test)]
fn hidden_subtrees_and_removed_targets_lose_focus() {
    let mut stand = Stand::new();
    let mut cx = stand.app.context();
    cx.app.accessibility = Accessibility::new(AccessibilityOptions {
        activate_on_tab: false,
        ..Default::default()
    });
    let [group, _, _, button, _] = sample(&mut cx);
    cx.app.accessibility.tab(false);
    stand.step(16.);
    assert!(!stand.app.context().app.accessibility.is_active());
    let cx = stand.app.context();
    cx.app.accessibility.set_active(true);
    cx.app.accessibility.tab(false);
    stand.step(16.);
    let cx = stand.app.context();
    assert_eq!(cx.app.accessibility.focused(), Some(button));
    cx.scene.set_visible(group, false).unwrap();
    stand.step(16.);
    let cx = stand.app.context();
    assert_eq!(cx.app.accessibility.focused(), None);
    assert!(cx.app.accessibility.focus_order().is_empty());
    cx.scene.set_visible(group, true).unwrap();
    let mut parent = cx.app.accessibility.target(group).unwrap().clone();
    parent.children = false;
    cx.app.accessibility.set(group, parent);
    stand.step(16.);
    let cx = stand.app.context();
    assert!(cx.app.accessibility.focus_order().is_empty());
    cx.app.accessibility.remove(group);
    cx.app.accessibility.tab(false);
    stand.step(16.);
    let cx = stand.app.context();
    assert_eq!(cx.app.accessibility.focused(), Some(button));
    cx.scene.destroy(button).unwrap();
    stand.step(16.);
    let tree = &mut stand.app.context().app.accessibility;
    assert_eq!(tree.focused(), None);
    assert!(tree.target(button).is_none());
    tree.set_active(false);
    assert!(!tree.is_active());
    assert!(tree.focus_order().is_empty());
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn accesskit_exposes_the_same_tree_labels_coordinates_and_focus() {
    use accesskit::{Action, Rect, Role};
    let mut stand = Stand::new();
    let mut cx = stand.app.context();
    cx.app.accessibility = Accessibility::new(AccessibilityOptions {
        enabled_by_default: true,
        ..Default::default()
    });
    let [_, _, _, button, _] = sample(&mut cx);
    cx.app.accessibility.tab(false);
    stand.step(16.);
    let tree = &mut stand.app.context().app.accessibility;
    let update = tree.accesskit_tree(2.);
    let nodes = &update.nodes;
    assert_eq!(nodes.len(), 6);
    assert_eq!(update.tree.unwrap().root, nodes[0].0);
    assert_eq!(nodes[0].1.role(), Role::Window);
    assert_eq!(nodes[0].1.children(), [nodes[1].0]);
    assert_eq!(nodes[1].1.role(), Role::Group);
    assert_eq!(
        nodes[1].1.children(),
        [nodes[2].0, nodes[3].0, nodes[4].0, nodes[5].0]
    );
    assert_eq!(nodes[2].1.role(), Role::Heading);
    assert_eq!(nodes[2].1.level(), Some(2));
    assert_eq!(nodes[3].1.label(), Some("Undo"));
    assert_eq!(nodes[4].1.role(), Role::Button);
    assert_eq!(nodes[4].1.label(), Some("Make public"));
    assert_eq!(nodes[4].1.description(), Some("Share"));
    assert_eq!(nodes[4].1.bounds(), Some(Rect::new(10., 14., 66., 54.)));
    assert!(nodes[4].1.supports_action(Action::Click));
    assert_eq!(nodes[5].1.role(), Role::Link);
    assert_eq!(update.focus, nodes[4].0);
    // Before a new screen draw, the snapshot is still the old one.
    tree.remove(button);
    assert_eq!(tree.accesskit_tree(2.).nodes.len(), 6);
    stand.step(16.);
    let update = stand.app.context().app.accessibility.accesskit_tree(2.);
    assert_eq!(update.nodes.len(), 5);
    assert_eq!(update.focus, update.nodes[0].0);
}

#[cfg(target_arch = "wasm32")]
mod web;

#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
#[cfg_attr(not(target_arch = "wasm32"), test)]
fn changing_activation_or_targets_does_not_require_a_running_ticker() {
    let mut stand = Stand::new();
    let mut cx = stand.app.context();
    cx.app.accessibility = Accessibility::new(AccessibilityOptions::default());
    let [_, title, plain, button, link] = sample(&mut cx);
    cx.app.ticker.stop();
    cx.render_stage().unwrap();
    cx.app.accessibility.set_active(true);
    stand.step(16.);
    let tree = &mut stand.app.context().app.accessibility;
    assert_eq!(tree.focus_order(), [button, link, plain, title]);
    assert_eq!(tree.focused(), None);
    tree.remove(plain);
    stand.step(16.);
    let tree = &mut stand.app.context().app.accessibility;
    assert_eq!(tree.focus_order(), [button, link, title]);
    tree.set_active(false);
    stand.step(16.);
    assert!(
        stand
            .app
            .context()
            .app
            .accessibility
            .focus_order()
            .is_empty()
    );
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn input_between_manual_draws_preserves_the_screen_transform() {
    use rpixi_core::math::Matrix;
    let mut stand = Stand::new();
    let mut cx = stand.app.context();
    cx.app.accessibility = Accessibility::new(AccessibilityOptions::default());
    let [_, _, _, button, link] = sample(&mut cx);
    cx.app.ticker.stop();
    let mut options = cx.app.screen_options();
    options.transform = Some(Matrix::new(1., 0., 0., 1., 70., 60.));
    cx.render(cx.app.stage(), &options).unwrap();
    cx.app.accessibility.tab(false);
    cx.app.accessibility.tab(false);
    stand.step(16.);
    let tree = &mut stand.app.context().app.accessibility;
    assert_eq!(tree.focused(), Some(link));
    tree.tab(true);
    stand.step(16.);
    let tree = &stand.app.context().app.accessibility;
    assert_eq!(tree.focused(), Some(button));
    assert_eq!(
        tree.accesskit_tree(1.).nodes[4].1.bounds(),
        Some(accesskit::Rect::new(75., 67., 103., 87.))
    );
}
