// Ported from PixiJS v8.24.0 src/scene/graphics/shared/GraphicsContext.ts (MIT, see THIRD_PARTY_NOTICES.md).

//! What graphics draw.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

use super::build::GraphicsGeometry;
use super::dash::DashLineShader;
use super::path::{GraphicsPath, PathInstruction, RoundedPoint};
use super::style::{FillInput, StrokeInput, default_fill_style, default_stroke_style, rounded};
use super::svg::{self, SvgError};
use crate::bounds::Bounds;
use crate::color::{Color, ColorSource};
use crate::interface::{
    Counters, FillStyle, LineJoin, MaterialId, Observers, StrokeStyle, Texture, TextureLibrary,
};
use crate::math::{Matrix, Point};
use crate::shapes::{Circle, Ellipse, Polygon, Rectangle, RoundedRectangle};

/// One thing that a [`GraphicsContext`] draws.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum GraphicsInstruction {
    Fill {
        path: Rc<GraphicsPath>,
        style: FillStyle,
        hole: Option<Rc<GraphicsPath>>,
    },
    Stroke {
        path: Rc<GraphicsPath>,
        style: StrokeStyle,
        hole: Option<Rc<GraphicsPath>>,
    },
    Texture(TextureInstruction),
}

/// A texture drawn as a rectangle.
#[derive(Clone, Debug)]
pub struct TextureInstruction {
    pub texture: Texture,
    /// Red, green and blue from 0 to 1.
    pub tint: [f32; 3],
    pub alpha: f32,
    pub position: Point,
    /// The size of the frame if `None` or 0.
    pub width: Option<f32>,
    pub height: Option<f32>,
    pub transform: Matrix,
    /// The size of the frame when it was last looked up.
    frame_size: Cell<Point>,
}

impl TextureInstruction {
    /// Looks up the size of the texture. Returns whether it changed.
    fn update_size(&self, library: &TextureLibrary) -> bool {
        let layout = library.layout(&self.texture);
        let size = layout.map_or(Point::ZERO, |layout| {
            Point::new(layout.frame.width, layout.frame.height)
        });
        self.frame_size.replace(size) != size
    }

    fn known_rect(&self) -> Rectangle {
        let size = self.frame_size.get();
        let or_else =
            |value: Option<f32>, size| value.filter(|value| *value != 0.0).unwrap_or(size);
        Rectangle::new(
            self.position.x,
            self.position.y,
            or_else(self.width, size.x),
            or_else(self.height, size.y),
        )
    }

    pub(super) fn rect(&self, library: &TextureLibrary) -> Rectangle {
        self.update_size(library);
        self.known_rect()
    }
}

/// Who copies the vertices of graphics when their node moves, turns or changes its color.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum BatchMode {
    /// Batches drawings with fewer than 200 vertices, or 400 if they are smooth.
    #[default]
    Auto,
    /// Always draws them together with what is before and after. Takes the fewest draw calls, but all vertices are
    /// uploaded again for every node that changes.
    Batch,
    /// Keeps the vertices on the GPU, which moves them. Takes at least one draw call for every node.
    NoBatch,
}

/// Something that is computed from the instructions when it is needed.
///
/// Views hold on to what they draw. The one from before the last change is free after all of them asked for the new
/// one, so its memory can be used for the next.
#[derive(Debug, Default)]
struct Cached {
    current: Option<Rc<GraphicsGeometry>>,
    is_outdated: bool,
    previous: Option<Rc<GraphicsGeometry>>,
}

impl Cached {
    fn get(
        &mut self,
        library: &mut TextureLibrary,
        rebuild: impl FnOnce(&mut GraphicsGeometry, &mut TextureLibrary),
        last_number: &mut u64,
    ) -> Rc<GraphicsGeometry> {
        if let Some(current) = &self.current
            && !self.is_outdated
            && current.is_current(library)
        {
            return Rc::clone(current);
        }
        let mut next = self.previous.take().unwrap_or_default();
        if Rc::get_mut(&mut next).is_none() {
            next = Rc::default();
        }
        if let Some(next) = Rc::get_mut(&mut next) {
            rebuild(next, library);
            *last_number += 1;
            next.revision = *last_number;
            next.structure = match &self.current {
                Some(current) if current.has_same_structure(next) => current.structure,
                _ => next.revision,
            };
        }
        self.is_outdated = false;
        self.previous = self.current.replace(Rc::clone(&next));
        next
    }
}

#[derive(Clone, Debug)]
struct Styles {
    transform: Matrix,
    fill: FillStyle,
    stroke: StrokeStyle,
}

impl Default for Styles {
    fn default() -> Self {
        Self {
            transform: Matrix::IDENTITY,
            fill: default_fill_style(),
            stroke: default_stroke_style(),
        }
    }
}

#[derive(Debug, Default)]
struct State {
    instructions: Vec<GraphicsInstruction>,
    path: GraphicsPath,
    /// Whether the path was changed since the last fill or stroke.
    is_drawing: bool,
    styles: Styles,
    saved: Vec<Styles>,
    material: Option<MaterialId>,
    dash_line: Option<DashLineShader>,
    batch_mode: BatchMode,
    bounds: Option<Bounds>,
    geometry: Cached,
    smooth: Cached,
    /// Of structures and revisions.
    last_number: u64,
    /// Paths of instructions that were removed, whose memory is used again.
    unused: Vec<Rc<GraphicsPath>>,
}

impl State {
    fn changed(&mut self) {
        self.bounds = None;
        self.geometry.is_outdated = true;
        self.smooth.is_outdated = true;
    }

    /// Turns the current path into one for an instruction. The next path starts where this one ended.
    fn take_path(&mut self) -> Rc<GraphicsPath> {
        let mut taken = self.unused.pop().unwrap_or_default();
        std::mem::swap(Rc::make_mut(&mut taken), &mut self.path);
        self.start_next_path(taken.last_point());
        taken
    }

    fn start_next_path(&mut self, Point { x, y }: Point) {
        self.path.clear();
        self.path.move_to(x, y);
        self.is_drawing = false;
    }

    /// The path of the last instruction, if nothing was drawn since.
    fn last_path(&self, is_stroke: bool) -> Option<Rc<GraphicsPath>> {
        if self.is_drawing {
            return None;
        }
        match self.instructions.last()? {
            GraphicsInstruction::Fill { path, .. } if !is_stroke => Some(Rc::clone(path)),
            GraphicsInstruction::Stroke { path, .. } if is_stroke => Some(Rc::clone(path)),
            _ => None,
        }
    }

    fn compute_bounds(&self) -> Bounds {
        let mut bounds = Bounds::default();
        for instruction in &self.instructions {
            match instruction {
                GraphicsInstruction::Fill { path, .. } => bounds.add_bounds(&path.bounds(), None),
                GraphicsInstruction::Stroke { path, style, .. } => {
                    let mut padding = style.width * (1.0 - style.alignment);
                    if style.join == LineJoin::Miter {
                        padding *= path.miter_ratio(style.miter_limit);
                    }
                    let mut outline = path.bounds();
                    outline.pad(padding, padding);
                    bounds.add_bounds(&outline, None);
                }
                GraphicsInstruction::Texture(quad) => {
                    bounds.add_rect(&quad.known_rect(), Some(&quad.transform));
                }
            }
        }
        if !bounds.is_valid() {
            bounds.set(0.0, 0.0, 0.0, 0.0);
        }
        bounds
    }

    fn contains(&self, point: Point) -> bool {
        self.instructions.iter().any(|instruction| {
            let (path, stroke, hole) = match instruction {
                GraphicsInstruction::Fill { path, hole, .. } => (path, None, hole),
                GraphicsInstruction::Stroke { path, style, hole } => (path, Some(style), hole),
                GraphicsInstruction::Texture(_) => return false,
            };
            let shapes = path.shapes();
            shapes.shapes().iter().any(|shape| {
                let point = match &shape.transform {
                    Some(transform) => transform.apply_inverse(point),
                    None => point,
                };
                let is_hit = match stroke {
                    None => shapes.contains(&shape.shape, point),
                    Some(StrokeStyle {
                        width, alignment, ..
                    }) => shapes.stroke_contains(&shape.shape, point, *width, *alignment),
                };
                is_hit
                    && !hole.as_deref().is_some_and(|hole| {
                        let holes = hole.shapes();
                        let mut shapes = holes.shapes().iter();
                        shapes.any(|hole| holes.contains(&hole.shape, point))
                    })
            })
        })
    }
}

#[derive(Debug, Default)]
struct Inner {
    state: RefCell<State>,
    observers: Observers,
}

/// Records what to draw. [`Graphics`](super::Graphics) shows it.
///
/// Clones share their content: any number of nodes can show the same context, and the triangles are computed only
/// once. Changes show in all of them. [`deep_clone`](Self::deep_clone) makes an independent copy.
///
/// Drawing works like on a 2D canvas, except that styles are given to [`fill`](Self::fill) and
/// [`stroke`](Self::stroke), which end the path.
///
/// ```
/// use rpixi_core::graphics::GraphicsContext;
/// use rpixi_core::interface::StrokeStyle;
///
/// let context = GraphicsContext::new();
/// context.rect(50.0, 50.0, 100.0, 100.0).fill(0xde3249).stroke(StrokeStyle::new(2.0, "white"));
/// context.move_to(200.0, 50.0).line_to(300.0, 150.0).stroke(StrokeStyle::new(4.0, 0xffd900));
/// ```
#[derive(Clone, Debug, Default)]
pub struct GraphicsContext(Rc<Inner>);

/// Tells whether a [`GraphicsContext`] still exists, without keeping it.
#[derive(Clone, Debug)]
pub struct WeakGraphicsContext(Weak<Inner>);

impl WeakGraphicsContext {
    /// Borrows ownership again if the drawing still exists.
    pub fn upgrade(&self) -> Option<GraphicsContext> {
        self.0.upgrade().map(GraphicsContext)
    }

    pub fn is_alive(&self) -> bool {
        self.0.strong_count() > 0
    }

    /// Differs from that of all other contexts for as long as someone has this.
    pub fn id(&self) -> usize {
        self.0.as_ptr().addr()
    }
}

impl GraphicsContext {
    pub fn new() -> Self {
        Self::default()
    }

    /// A copy that does not share its content with this one.
    pub fn deep_clone(&self) -> Self {
        let state = self.0.state.borrow();
        let copy = State {
            instructions: state.instructions.clone(),
            path: state.path.clone(),
            is_drawing: state.is_drawing,
            styles: state.styles.clone(),
            saved: state.saved.clone(),
            material: state.material,
            dash_line: state.dash_line.clone(),
            batch_mode: state.batch_mode,
            ..State::default()
        };
        Self(Rc::new(Inner {
            state: RefCell::new(copy),
            observers: Observers::default(),
        }))
    }

    /// Whether both are the same context.
    pub fn same_as(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }

    /// A handle that can wait in an upload queue without keeping this drawing alive.
    pub fn downgrade(&self) -> WeakGraphicsContext {
        WeakGraphicsContext(Rc::downgrade(&self.0))
    }

    pub(super) fn observers(&self) -> &Observers {
        &self.0.observers
    }

    /// Everything that is drawn, in order.
    pub fn instructions(&self) -> Vec<GraphicsInstruction> {
        self.0.state.borrow().instructions.clone()
    }

    pub(super) fn last_instruction(&self) -> Option<GraphicsInstruction> {
        self.0.state.borrow().instructions.last().cloned()
    }

    pub fn is_empty(&self) -> bool {
        self.0.state.borrow().instructions.is_empty()
    }

    /// Changes something that is drawn already.
    fn update(&self, change: impl FnOnce(&mut State)) -> &Self {
        {
            let state = &mut *self.0.state.borrow_mut();
            change(state);
            state.changed();
        }
        self.0.observers.notify();
        self
    }

    /// Adds to the path.
    fn draw(&self, change: impl FnOnce(&mut GraphicsPath, &Matrix)) -> &Self {
        let state = &mut *self.0.state.borrow_mut();
        state.is_drawing = true;
        change(&mut state.path, &state.styles.transform);
        self
    }

    fn push(&self, instruction: impl FnOnce(Matrix) -> PathInstruction) -> &Self {
        self.draw(|path, transform| {
            path.push(instruction(*transform));
        })
    }

    /// Fills the current path. Directly after [`stroke`](Self::stroke), this is the path of the stroke.
    ///
    /// What `style` does not say is taken from [`default_fill_style`](super::default_fill_style). An invalid color is
    /// logged, and that style takes its place.
    pub fn fill(&self, style: impl Into<FillInput>) -> &Self {
        let style = style.into().into_style_or_default(&default_fill_style());
        self.0.state.borrow_mut().styles.fill = style;
        self.fill_with_current()
    }

    /// Fills the current path with the last fill style.
    pub fn fill_with_current(&self) -> &Self {
        self.update(|state| {
            let last = state.last_path(true);
            let current = state.take_path();
            state.instructions.push(GraphicsInstruction::Fill {
                path: last.unwrap_or(current),
                style: state.styles.fill.clone(),
                hole: None,
            });
        })
    }

    /// Draws a line along the current path. Directly after [`fill`](Self::fill), this is the path of the fill.
    ///
    /// What `style` does not say is taken from [`default_stroke_style`](super::default_stroke_style). An invalid
    /// color is logged, and that style takes its place.
    pub fn stroke(&self, style: impl Into<StrokeInput>) -> &Self {
        let style = style.into().into_style_or_default(&default_stroke_style());
        self.0.state.borrow_mut().styles.stroke = style;
        self.stroke_with_current()
    }

    /// Draws a line along the current path with the last stroke style.
    pub fn stroke_with_current(&self) -> &Self {
        self.update(|state| {
            let last = state.last_path(false);
            let current = state.take_path();
            state.instructions.push(GraphicsInstruction::Stroke {
                path: last.unwrap_or(current),
                style: state.styles.stroke.clone(),
                hole: None,
            });
        })
    }

    /// Cuts the current path out of the last fill or stroke. If that has a hole already, this is added to it, and also
    /// cut out of the fill or stroke before.
    ///
    /// So only one of a fill and its stroke gets the first hole. Only the last shape of a filled path gets holes. As
    /// upstream, this does not redraw what is on the screen already, and holes ignore the transform.
    pub fn cut(&self) -> &Self {
        let state = &mut *self.0.state.borrow_mut();
        let path = std::mem::take(&mut state.path);
        for instruction in state.instructions.iter_mut().rev().take(2) {
            let (GraphicsInstruction::Fill { hole, .. } | GraphicsInstruction::Stroke { hole, .. }) =
                instruction
            else {
                continue;
            };
            match hole {
                Some(hole) => {
                    Rc::make_mut(hole).add_path(&path, None);
                }
                None => {
                    *hole = Some(Rc::new(path.clone()));
                    break;
                }
            }
        }
        let is_drawing = state.is_drawing;
        state.start_next_path(path.last_point());
        state.is_drawing = is_drawing;
        self
    }

    /// Draws a texture as a rectangle, with the alpha of the current fill style.
    ///
    /// Without a size, this is the size of the texture. An invalid tint is logged, and white takes its place.
    pub fn texture(
        &self,
        texture: &Texture,
        tint: impl Into<ColorSource>,
        dx: f32,
        dy: f32,
        width: Option<f32>,
        height: Option<f32>,
    ) -> &Self {
        let tint = Color::new(tint).unwrap_or_else(|error| {
            log::error!("{error}");
            Color::default()
        });
        let frame = texture.frame().frame.unwrap_or_default();
        self.update(|state| {
            let quad = TextureInstruction {
                texture: texture.clone(),
                tint: rounded(&tint),
                alpha: state.styles.fill.alpha,
                position: Point::new(dx, dy),
                width,
                height,
                transform: state.styles.transform,
                frame_size: Cell::new(Point::new(frame.width, frame.height)),
            };
            state.instructions.push(GraphicsInstruction::Texture(quad));
        })
    }

    /// Forgets the current path.
    pub fn begin_path(&self) -> &Self {
        self.0.state.borrow_mut().path.clear();
        self
    }

    /// Starts a new line in the current path.
    pub fn move_to(&self, x: f32, y: f32) -> &Self {
        self.draw(|path, transform| {
            let Point { x, y } = transform.apply(Point::new(x, y));
            if !path.set_start(x, y) {
                path.move_to(x, y);
            }
        })
    }

    pub fn line_to(&self, x: f32, y: f32) -> &Self {
        self.push(|transform| PathInstruction::LineTo(transform.apply(Point::new(x, y))))
    }

    pub fn quadratic_curve_to(
        &self,
        cpx: f32,
        cpy: f32,
        x: f32,
        y: f32,
        smoothness: Option<f32>,
    ) -> &Self {
        self.push(|transform| PathInstruction::QuadraticCurveTo {
            control: transform.apply(Point::new(cpx, cpy)),
            end: transform.apply(Point::new(x, y)),
            smoothness,
        })
    }

    #[expect(clippy::too_many_arguments, reason = "the same as in PixiJS")]
    pub fn bezier_curve_to(
        &self,
        cp1x: f32,
        cp1y: f32,
        cp2x: f32,
        cp2y: f32,
        x: f32,
        y: f32,
        smoothness: Option<f32>,
    ) -> &Self {
        self.push(|transform| PathInstruction::BezierCurveTo {
            control1: transform.apply(Point::new(cp1x, cp1y)),
            control2: transform.apply(Point::new(cp2x, cp2y)),
            end: transform.apply(Point::new(x, y)),
            smoothness,
        })
    }

    /// Adds a part of a circle. Angles are in radians and start on the right. Only the center is transformed.
    ///
    /// As upstream, a line cannot start from the end of an arc that was filled or stroked already. Without
    /// [`move_to`](Self::move_to), its first part is missing.
    pub fn arc(
        &self,
        x: f32,
        y: f32,
        radius: f32,
        start_angle: f32,
        end_angle: f32,
        counterclockwise: bool,
    ) -> &Self {
        self.push(|transform| PathInstruction::Arc {
            center: transform.apply(Point::new(x, y)),
            radius,
            start_angle,
            end_angle,
            counterclockwise,
        })
    }

    /// Rounds the corner at `(x1, y1)` on the way to `(x2, y2)`. The radius is not transformed.
    pub fn arc_to(&self, x1: f32, y1: f32, x2: f32, y2: f32, radius: f32) -> &Self {
        self.push(|transform| PathInstruction::ArcTo {
            control: transform.apply(Point::new(x1, y1)),
            end: transform.apply(Point::new(x2, y2)),
            radius,
        })
    }

    /// Adds an elliptical arc like the command `A` of SVG paths, with the rotation in degrees. Only the end is
    /// transformed. Without a line before it, the arc starts at the position of the last shape or at the origin.
    #[expect(clippy::too_many_arguments, reason = "the same as in SVG")]
    pub fn arc_to_svg(
        &self,
        rx: f32,
        ry: f32,
        rotation: f32,
        large_arc: bool,
        sweep: bool,
        x: f32,
        y: f32,
    ) -> &Self {
        self.push(|transform| PathInstruction::ArcToSvg {
            radii: Point::new(rx, ry),
            rotation,
            large_arc,
            sweep,
            end: transform.apply(Point::new(x, y)),
        })
    }

    /// Connects the end of the current line with its start.
    pub fn close_path(&self) -> &Self {
        self.push(|_| PathInstruction::ClosePath)
    }

    pub fn rect(&self, x: f32, y: f32, width: f32, height: f32) -> &Self {
        self.push(|transform| PathInstruction::Rect {
            rect: Rectangle::new(x, y, width, height),
            transform: Some(transform),
        })
    }

    pub fn round_rect(&self, x: f32, y: f32, width: f32, height: f32, radius: f32) -> &Self {
        self.push(|transform| PathInstruction::RoundRect {
            rect: RoundedRectangle::new(x, y, width, height, radius),
            transform: Some(transform),
        })
    }

    pub fn circle(&self, x: f32, y: f32, radius: f32) -> &Self {
        self.push(|transform| PathInstruction::Circle {
            circle: Circle::new(x, y, radius),
            transform: Some(transform),
        })
    }

    pub fn ellipse(&self, x: f32, y: f32, radius_x: f32, radius_y: f32) -> &Self {
        self.push(|transform| PathInstruction::Ellipse {
            ellipse: Ellipse::new(x, y, radius_x, radius_y),
            transform: Some(transform),
        })
    }

    /// Adds a polygon with the coordinates `[x, y, x, y, ...]`.
    pub fn poly(&self, points: impl Into<Vec<f32>>, close: bool) -> &Self {
        let polygon = Polygon {
            points: points.into(),
            close_path: close,
        };
        self.push(|transform| PathInstruction::Poly {
            polygon,
            transform: Some(transform),
        })
    }

    /// Adds a polygon with sides of equal length. The transform of the context does not apply.
    pub fn regular_poly(
        &self,
        x: f32,
        y: f32,
        radius: f32,
        sides: u32,
        rotation: f32,
        transform: Option<Matrix>,
    ) -> &Self {
        self.draw(|path, _| {
            path.regular_poly(x, y, radius, sides, rotation, transform);
        })
    }

    /// Adds a regular polygon with rounded corners. The transform does not apply.
    pub fn round_poly(
        &self,
        x: f32,
        y: f32,
        radius: f32,
        sides: u32,
        corner: f32,
        rotation: f32,
    ) -> &Self {
        self.draw(|path, _| {
            path.round_poly(x, y, radius, sides, corner, rotation);
        })
    }

    /// Adds a polygon with rounded corners, made with arcs or with quadratic curves. The transform does not apply.
    pub fn round_shape(
        &self,
        points: impl Into<Vec<RoundedPoint>>,
        radius: f32,
        use_quadratic: bool,
        smoothness: Option<f32>,
    ) -> &Self {
        self.draw(|path, _| {
            path.round_shape(points, radius, use_quadratic, smoothness);
        })
    }

    /// Adds a rectangle with rounded corners, or corners that are cut out if `fillet` is negative. The transform
    /// does not apply.
    pub fn fillet_rect(&self, x: f32, y: f32, width: f32, height: f32, fillet: f32) -> &Self {
        self.draw(|path, _| {
            path.fillet_rect(x, y, width, height, fillet);
        })
    }

    /// Adds a rectangle with corners that are cut off. The transform of the context does not apply, and as upstream,
    /// `transform` has no effect if `chamfer` is not positive.
    pub fn chamfer_rect(
        &self,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        chamfer: f32,
        transform: Option<Matrix>,
    ) -> &Self {
        self.draw(|path, _| {
            path.chamfer_rect(x, y, width, height, chamfer, transform);
        })
    }

    /// Adds a star. An inner radius of 0 stands for half of `radius`.
    pub fn star(
        &self,
        x: f32,
        y: f32,
        points: u32,
        radius: f32,
        inner_radius: f32,
        rotation: f32,
    ) -> &Self {
        self.push(|transform| {
            PathInstruction::star(
                x,
                y,
                points,
                radius,
                inner_radius,
                rotation,
                Some(transform),
            )
        })
    }

    /// Adds a copy of a path. See [`GraphicsPath::transform`] for what the transform applies to.
    pub fn path(&self, path: &GraphicsPath) -> &Self {
        self.draw(|current, transform| {
            current.add_path(path, Some(*transform));
        })
    }

    /// Draws an SVG document like PixiJS does, see [`SvgDocument::draw`](super::SvgDocument::draw).
    pub fn svg(&self, text: &str) -> Result<&Self, SvgError> {
        self.0.state.borrow_mut().is_drawing = true;
        svg::SvgDocument::parse(text)?.draw(self)?;
        Ok(self)
    }

    /// Sets the style for [`fill_with_current`](Self::fill_with_current).
    pub fn set_fill_style(&self, style: impl Into<FillInput>) -> &Self {
        let style = style.into().into_style_or_default(&default_fill_style());
        self.0.state.borrow_mut().styles.fill = style;
        self
    }

    pub fn fill_style(&self) -> FillStyle {
        self.0.state.borrow().styles.fill.clone()
    }

    /// Sets the style for [`stroke_with_current`](Self::stroke_with_current).
    pub fn set_stroke_style(&self, style: impl Into<StrokeInput>) -> &Self {
        let style = style.into().into_style_or_default(&default_stroke_style());
        self.0.state.borrow_mut().styles.stroke = style;
        self
    }

    pub fn stroke_style(&self) -> StrokeStyle {
        self.0.state.borrow().styles.stroke.clone()
    }

    /// Remembers transform and styles for [`restore`](Self::restore).
    pub fn save(&self) -> &Self {
        let state = &mut *self.0.state.borrow_mut();
        state.saved.push(state.styles.clone());
        self
    }

    pub fn restore(&self) -> &Self {
        let state = &mut *self.0.state.borrow_mut();
        if let Some(styles) = state.saved.pop() {
            state.styles = styles;
        }
        self
    }

    fn change_transform(&self, change: impl FnOnce(&mut Matrix)) -> &Self {
        change(&mut self.0.state.borrow_mut().styles.transform);
        self
    }

    /// The transform for what will be added to the path.
    pub fn current_transform(&self) -> Matrix {
        self.0.state.borrow().styles.transform
    }

    pub fn set_transform(&self, transform: Matrix) -> &Self {
        self.change_transform(|current| *current = transform)
    }

    pub fn reset_transform(&self) -> &Self {
        self.set_transform(Matrix::IDENTITY)
    }

    /// Applies `transform` before the current one.
    pub fn transform(&self, transform: &Matrix) -> &Self {
        self.change_transform(|current| {
            current.append(transform);
        })
    }

    /// Moves what will be added, after the current transform.
    pub fn translate(&self, x: f32, y: f32) -> &Self {
        self.change_transform(|current| {
            current.translate(x, y);
        })
    }

    /// Scales what will be added, after the current transform.
    pub fn scale(&self, x: f32, y: f32) -> &Self {
        self.change_transform(|current| {
            current.scale(x, y);
        })
    }

    /// Rotates what will be added, after the current transform.
    pub fn rotate(&self, angle: f32) -> &Self {
        self.change_transform(|current| {
            current.rotate(angle);
        })
    }

    /// Removes everything that was drawn, the current path and the transform. The styles stay.
    pub fn clear(&self) -> &Self {
        self.update(|state| {
            state.unused.clear();
            for instruction in state.instructions.drain(..) {
                if let GraphicsInstruction::Fill { path, .. }
                | GraphicsInstruction::Stroke { path, .. } = instruction
                    && Rc::strong_count(&path) == 1
                {
                    state.unused.push(path);
                }
            }
            state.path.clear();
            state.styles.transform = Matrix::IDENTITY;
        })
    }

    /// Draws with another material than the default one of the view. This replaces `customShader`, except for
    /// [`DashLineShader`], see [`set_dash_line`](Self::set_dash_line). Drawings with a material are always batched.
    pub fn set_material(&self, material: Option<MaterialId>) -> &Self {
        self.0.state.borrow_mut().material = material;
        self.0.observers.notify();
        self
    }

    pub fn material(&self) -> Option<MaterialId> {
        self.0.state.borrow().material
    }

    /// Draws the strokes of [`SmoothGraphics`](super::SmoothGraphics) as dashed lines. Like in PixiJS, they are never
    /// batched then. [`Graphics`](super::Graphics) ignores it.
    pub fn set_dash_line(&self, shader: Option<&DashLineShader>) -> &Self {
        self.0.state.borrow_mut().dash_line = shader.cloned();
        self.0.observers.notify();
        self
    }

    pub fn dash_line(&self) -> Option<DashLineShader> {
        self.0.state.borrow().dash_line.clone()
    }

    /// Unlike in PixiJS, this takes effect at once and not with the next change of the drawing.
    pub fn set_batch_mode(&self, mode: BatchMode) -> &Self {
        self.0.state.borrow_mut().batch_mode = mode;
        self.0.observers.notify();
        self
    }

    pub fn batch_mode(&self) -> BatchMode {
        self.0.state.borrow().batch_mode
    }

    /// The bounds of everything that is drawn, all zero if that is nothing.
    ///
    /// The size of a texture that has no frame is only known after a scene has shown it.
    pub fn bounds(&self) -> Bounds {
        let state = &mut *self.0.state.borrow_mut();
        if state.bounds.is_none() {
            state.bounds = Some(state.compute_bounds());
        }
        state.bounds.clone().unwrap_or_default()
    }

    /// Whether the point is on a fill or stroke and not in a hole. As upstream, textures are ignored.
    pub fn contains_point(&self, point: Point) -> bool {
        self.bounds().contains_point(point.x, point.y) && self.0.state.borrow().contains(point)
    }

    /// Looks up the sizes of the textures that are drawn as rectangles.
    pub(super) fn update_sizes(&self, library: &TextureLibrary) {
        let state = &mut *self.0.state.borrow_mut();
        let mut changed = false;
        for instruction in &state.instructions {
            if let GraphicsInstruction::Texture(quad) = instruction {
                changed |= quad.update_size(library);
            }
        }
        if changed {
            state.changed();
        }
    }

    /// Has everything computed again, although nothing changed.
    #[cfg(all(test, not(target_arch = "wasm32")))]
    pub(super) fn outdate(&self) {
        self.0.state.borrow_mut().changed();
    }

    /// The triangles. They are only computed again after a change.
    pub(super) fn geometry(
        &self,
        is_smooth: bool,
        library: &mut TextureLibrary,
        counters: &mut Counters,
    ) -> Rc<GraphicsGeometry> {
        let state = &mut *self.0.state.borrow_mut();
        let instructions = &state.instructions;
        let cached = if is_smooth {
            &mut state.smooth
        } else {
            &mut state.geometry
        };
        let rebuild = |geometry: &mut GraphicsGeometry, library: &mut TextureLibrary| {
            if is_smooth {
                geometry.rebuild_smooth(instructions, library);
            } else {
                geometry.rebuild(instructions, library);
            }
            counters.triangulations += geometry.batches().len() as u32;
        };
        cached.get(library, rebuild, &mut state.last_number)
    }
}
