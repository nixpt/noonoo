//! # noonoo-shell
//!
//! The **document host**: several documents in one window, with input routed to
//! the right one and their paint output composited (see `docs/SHELL.md`).
//!
//! Where the engine it replaces had *one root document plus single-slot
//! overlays* — so pages became blitted bitmaps with no scroll/hover/focus — this
//! host treats every document as first-class: each has its own DOM, styles,
//! layout, and paint output, placed at a rectangle in the window. A pointer or
//! key event is routed to the owning document at the right coordinates, and the
//! composition seam returns one command stream per layer.
//!
//! Interactive state is host state: [`Host::hover`] tracks the hovered node,
//! [`Host::press`]/[`Host::release`] the pressed one, and [`Host::set_focus`]
//! keyboard focus. [`Host::layout`] feeds that state into the cascade, so
//! `:hover`/`:active`/`:focus` style the elements they name.
//!
//! The host model is dependency-free and testable headless. The actual window
//! and GPU surface (`window`/`gpu`) are a borrowed backend behind features. The
//! accessibility tree is **owned** (`a11y`, on by default): [`Host::a11y`]
//! composes each layer's tree under one window root, with bounds offset and ids
//! renumbered, so a platform bridge (see `integrations/noonoo-accesskit`) can
//! pass it straight to AT-SPI/UiKit/WinRT.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

use noonoo_dom::NodeId;
use noonoo_engine::Engine;
use noonoo_events::{Event, EventListener, dispatch};
use noonoo_geometry::{Point, Rect, Size};
use noonoo_layout::{LayoutTree, Shaper};
use noonoo_paint::{CommandList, Glyphs, TextRuns};
use noonoo_style::{Cursor, Interaction, Styles, Visibility};

/// A document's trust context.
///
/// Bound to a document when it is admitted to the host and never derived from
/// content. Internal schemes are reachable only from a trusted origin
/// ([`navigation_allowed`]).
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Origin {
    /// Trusted host UI (the chrome document).
    Chrome,
    /// Untrusted content (a page).
    Content,
    /// A host-defined trusted origin.
    Custom(String),
}

impl Origin {
    /// Whether this origin may reach internal command schemes.
    pub fn is_trusted(&self) -> bool {
        !matches!(self, Origin::Content)
    }
}

/// Whether `target_scheme` may be navigated to from `origin`.
pub fn navigation_allowed(origin: &Origin, target_scheme: &str) -> bool {
    match target_scheme {
        "shell" | "noonoo" | "exo" => origin.is_trusted(),
        _ => true,
    }
}

/// A layer's role.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LayerKind {
    /// The chrome document.
    Chrome,
    /// A content document.
    Content,
}

/// A sub-document's placement: anchored to a host node in a parent layer.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Anchor {
    /// The index of the parent layer.
    pub parent: usize,
    /// The host node in the parent document.
    pub host: NodeId,
}

/// One document placed in the window.
pub struct Layer {
    /// The document's trust context.
    pub origin: Origin,
    /// The layer's role.
    pub kind: LayerKind,
    /// Where the document sits in the window (computed from the parent for
    /// sub-documents, fixed otherwise).
    pub rect: Rect,
    anchor: Option<Anchor>,
    engine: Engine,
    styles: Styles,
    layout: LayoutTree,
    commands: CommandList,
    scroll: Point,
}

impl Layer {
    /// `node`'s place in sequential focus navigation: its `tabindex`, `0`
    /// for an element focusable by default, `None` if Tab skips it.
    fn tab_index(&self, node: NodeId) -> Option<i32> {
        let element = self.engine.dom().element(node)?;
        let control = matches!(
            element.name.as_str(),
            "button" | "input" | "select" | "textarea"
        );
        if control && element.attr("disabled").is_some() {
            return None;
        }
        let tabindex = match element.attr("tabindex").and_then(|v| v.trim().parse().ok()) {
            Some(value) => value,
            None => {
                let focusable = match element.name.as_str() {
                    "a" | "area" => element.attr("href").is_some(),
                    "input" => !element
                        .attr("type")
                        .is_some_and(|t| t.eq_ignore_ascii_case("hidden")),
                    _ => {
                        control
                            || element
                                .attr("contenteditable")
                                .is_some_and(|v| !v.eq_ignore_ascii_case("false"))
                    }
                };
                if !focusable {
                    return None;
                }
                0
            }
        };
        if tabindex < 0 || self.layout.get(node).is_none() {
            return None;
        }
        match self.styles.get(node) {
            Some(style) if style.visibility == Visibility::Visible => Some(tabindex),
            _ => None,
        }
    }

    /// The document.
    pub fn engine(&self) -> &Engine {
        &self.engine
    }

    /// The document, to change in place. The change shows after the next
    /// [`Host::layout`].
    pub fn engine_mut(&mut self) -> &mut Engine {
        &mut self.engine
    }

    /// The computed styles (populated by [`Host::layout`]).
    pub fn styles(&self) -> &Styles {
        &self.styles
    }

    /// The box tree (populated by [`Host::layout`]).
    pub fn layout(&self) -> &LayoutTree {
        &self.layout
    }

    /// The layer's paint commands (populated by [`Host::layout`]).
    pub fn commands(&self) -> &CommandList {
        &self.commands
    }

    /// The sub-document anchor, if this layer is a sub-document.
    pub fn anchor(&self) -> Option<Anchor> {
        self.anchor
    }

    /// The layer's current scroll offset.
    pub fn scroll(&self) -> Point {
        self.scroll
    }

    /// Set the layer's vertical scroll offset, clamped to `0.0..=max_scroll_y()`.
    pub fn set_scroll_y(&mut self, y: f32) {
        let max = self.max_scroll_y();
        self.scroll.y = y.clamp(0.0, max);
    }

    /// The maximum vertical scroll for this layer (content height minus the
    /// viewport height, floored at zero).
    pub fn max_scroll_y(&self) -> f32 {
        (self.layout.content_height() - self.rect.height).max(0.0)
    }

    /// This layer's accessibility tree, with bounds in the layer's own
    /// coordinates and `focus` marked on the source node.
    #[cfg(feature = "a11y")]
    pub fn a11y(&self, focus: Option<NodeId>) -> noonoo_a11y::A11yTree {
        noonoo_a11y::build_in(self.engine.dom(), self.styles(), Some(self.layout()), focus)
    }
}

/// A window hosting several documents.
pub struct Host {
    /// The window size.
    pub viewport: Size,
    layers: Vec<Layer>,
    focus: Option<(usize, NodeId)>,
    focus_trap: Option<usize>,
    hovered: Option<(usize, NodeId)>,
    active: Option<(usize, NodeId)>,
    /// How text runs are painted: plain `DrawText` by default, glyph
    /// outlines once a font-backed renderer is set.
    glyphs: Box<dyn Glyphs + Send + Sync>,
}

impl Host {
    /// An empty host for a window of `viewport`.
    pub fn new(viewport: Size) -> Self {
        Self {
            viewport,
            layers: Vec::new(),
            focus: None,
            focus_trap: None,
            hovered: None,
            active: None,
            glyphs: Box::new(TextRuns),
        }
    }

    /// Paint text with `glyphs` from the next layout on: e.g. `noonoo-ttf`'s
    /// `OutlineGlyphs`, so a GPU window receives glyph outlines. The default,
    /// `TextRuns`, emits `DrawText` commands.
    pub fn set_glyphs(&mut self, glyphs: Box<dyn Glyphs + Send + Sync>) {
        self.glyphs = glyphs;
    }

    /// Admit the chrome document, placed at `rect`.
    pub fn add_chrome(&mut self, engine: Engine, rect: Rect) -> usize {
        self.push(LayerKind::Chrome, Origin::Chrome, engine, rect)
    }

    /// Admit a content document, placed at `rect`.
    pub fn add_content(&mut self, engine: Engine, rect: Rect) -> usize {
        self.push(LayerKind::Content, Origin::Content, engine, rect)
    }

    fn push(&mut self, kind: LayerKind, origin: Origin, engine: Engine, rect: Rect) -> usize {
        let index = self.layers.len();
        self.layers.push(Layer {
            origin,
            kind,
            rect,
            anchor: None,
            engine,
            styles: Styles::default(),
            layout: LayoutTree::default(),
            commands: CommandList::default(),
            scroll: Point::ZERO,
        });
        index
    }

    /// Attach `engine` as a sub-document of the host node `host` in `parent`.
    ///
    /// The parent sizes the sub-document: its rectangle is the host node's
    /// content box, computed on the next [`Host::layout`]. Sub-documents are
    /// first-class layers, so routing, hit-testing, and composition apply to
    /// them unchanged.
    pub fn add_sub_document(&mut self, parent: usize, host: NodeId, engine: Engine) -> usize {
        let index = self.layers.len();
        self.layers.push(Layer {
            origin: Origin::Content,
            kind: LayerKind::Content,
            rect: Rect::default(),
            anchor: Some(Anchor { parent, host }),
            engine,
            styles: Styles::default(),
            layout: LayoutTree::default(),
            commands: CommandList::default(),
            scroll: Point::ZERO,
        });
        index
    }

    /// Every layer, in admission order (later layers paint on top).
    pub fn layers(&self) -> &[Layer] {
        &self.layers
    }

    /// Every layer, mutably — for a host adjusting rectangles on resize.
    pub fn layers_mut(&mut self) -> &mut [Layer] {
        &mut self.layers
    }

    /// The layer at `index`.
    pub fn layer(&self, index: usize) -> Option<&Layer> {
        self.layers.get(index)
    }

    /// Remove the layer at `index` (a closed dialog, a closed tab), and
    /// every sub-document anchored in it, directly or through another
    /// sub-document.
    ///
    /// Layers after it move down to fill the gap, keeping their order, and
    /// sub-document anchors follow. Focus, hover and press on a removed layer
    /// are cleared; on a kept layer they follow it to its new index.
    ///
    /// Returns the removed layer, or `None` (and nothing changes) if there is
    /// no layer at `index`.
    pub fn remove_layer(&mut self, index: usize) -> Option<Layer> {
        if index >= self.layers.len() {
            return None;
        }
        // A sub-document's parent always comes before it, so one pass in
        // order finds every layer anchored, at any depth, in a removed one.
        let mut removed = vec![false; self.layers.len()];
        removed[index] = true;
        for i in index + 1..self.layers.len() {
            if let Some(anchor) = self.layers[i].anchor {
                removed[i] = removed.get(anchor.parent).copied().unwrap_or(false);
            }
        }
        let mut remap = Vec::with_capacity(removed.len());
        let mut next = 0;
        for &gone in &removed {
            remap.push((!gone).then_some(next));
            next += usize::from(!gone);
        }

        let mut target = None;
        let mut kept = Vec::with_capacity(next);
        for (i, mut layer) in std::mem::take(&mut self.layers).into_iter().enumerate() {
            if i == index {
                target = Some(layer);
            } else if !removed[i] {
                if let Some(anchor) = layer.anchor.as_mut() {
                    // A kept sub-document's parent was kept too.
                    if let Some(Some(parent)) = remap.get(anchor.parent) {
                        anchor.parent = *parent;
                    }
                }
                kept.push(layer);
            }
        }
        self.layers = kept;

        let follow = |state: Option<(usize, NodeId)>| {
            state.and_then(|(layer, node)| remap[layer].map(|layer| (layer, node)))
        };
        self.focus = follow(self.focus);
        self.focus_trap = self.focus_trap.and_then(|layer| remap[layer]);
        self.hovered = follow(self.hovered);
        self.active = follow(self.active);
        target
    }

    /// Compute styles, layout, and paint commands for every layer.
    ///
    /// A sub-document's rectangle is taken from its host node's content box in
    /// the (already laid-out) parent, so the parent sizes it; the sub-document
    /// is then laid out and painted with its own styles.
    pub fn layout(&mut self, shaper: &dyn Shaper) {
        for index in 0..self.layers.len() {
            if let Some(anchor) = self.layers[index].anchor {
                let rect = {
                    let parent = &self.layers[anchor.parent];
                    let content = parent
                        .layout
                        .get(anchor.host)
                        .map(|box_| box_.content_box())
                        .unwrap_or_default();
                    Rect::new(
                        parent.rect.x + content.x,
                        parent.rect.y + content.y,
                        content.width,
                        content.height,
                    )
                };
                self.layers[index].rect = rect;
            }

            let interaction = self.interaction_for(index);
            let layer = &mut self.layers[index];
            let styles = layer
                .engine
                .compute_styles_in(layer.rect.size(), interaction);
            let mut layout = noonoo_layout::layout_with_images(
                layer.engine.dom(),
                &styles,
                layer.rect.size(),
                shaper,
                layer.engine.images(),
            );
            // Preserve what the user scrolled across a re-layout.
            layout.inherit_scroll(&layer.layout);
            let commands = noonoo_paint::paint_canvas(
                &styles,
                &layout,
                self.glyphs.as_ref(),
                layer.engine.canvas(&styles),
            );
            layer.styles = styles;
            layer.layout = layout;
            layer.commands = commands;
            let max_y = layer.max_scroll_y();
            layer.scroll.y = layer.scroll.y.clamp(0.0, max_y);
        }
    }

    /// Take in each layer's finished loads (see
    /// [`Engine::poll_resources`]); true when an image arrived, so the next
    /// [`Host::layout`] changes what's drawn.
    pub fn poll_resources(&mut self) -> bool {
        let mut changed = false;
        for layer in &mut self.layers {
            changed |= layer.engine.poll_resources();
        }
        changed
    }

    /// The topmost layer whose rectangle contains `point`.
    pub fn route(&self, point: Point) -> Option<usize> {
        self.layers
            .iter()
            .rposition(|layer| layer.rect.contains(point))
    }

    /// The topmost layer and node under `point`.
    pub fn hit(&self, point: Point) -> Option<(usize, NodeId)> {
        let index = self.route(point)?;
        let layer = &self.layers[index];
        let local = local_point(layer.rect, layer.scroll, point);
        let node = layer.layout.hit_test(local)?;
        Some((index, node))
    }

    /// The topmost layer and *element* under `point`: a hit on text resolves
    /// to the element containing it, which is what `:hover`, `:active`,
    /// focus and `cursor` apply to.
    pub fn element_hit(&self, point: Point) -> Option<(usize, NodeId)> {
        let (index, mut node) = self.hit(point)?;
        let dom = self.layers[index].engine().dom();
        while dom.element(node).is_none() {
            node = dom.tree().parent(node)?;
        }
        Some((index, node))
    }

    /// The layer that last received a pointer event.
    pub fn focus(&self) -> Option<(usize, NodeId)> {
        self.focus
    }

    /// Set focus to a specific layer and node.
    pub fn set_focus(&mut self, layer: usize, node: NodeId) {
        self.focus = Some((layer, node));
    }

    /// Keep [`Host::focus_next`] and [`Host::focus_previous`] inside one
    /// layer and the sub-documents anchored in it (a modal dialog), or let
    /// them cross every layer again with `None`. Removing the layer lifts
    /// the trap.
    pub fn trap_focus(&mut self, layer: Option<usize>) {
        self.focus_trap = layer;
    }

    /// The layer focus traversal is kept inside, if any.
    pub fn focus_trap(&self) -> Option<usize> {
        self.focus_trap
    }

    /// Move focus to the next element in sequential navigation order (Tab),
    /// wrapping at the end, and return it. `None`, with focus unchanged, if
    /// nothing can take focus.
    ///
    /// The order is every layer in admission order (only the trapped layer
    /// and its sub-documents while [`Host::trap_focus`] is set), and within
    /// a layer the elements with a positive `tabindex`, lowest first, then
    /// the rest in tree order. An element takes part if it has a
    /// non-negative `tabindex`, or is a link with `href`, a `button`,
    /// `select`, `textarea`, non-hidden `input` or `contenteditable`; and is
    /// not `disabled`, has a box, and is `visibility: visible`. Uses the
    /// last [`Host::layout`]. When focus is on no element in the order, Tab
    /// goes to the first one.
    pub fn focus_next(&mut self) -> Option<(usize, NodeId)> {
        self.step_focus(true)
    }

    /// Move focus to the previous element in sequential navigation order
    /// (Shift+Tab), wrapping at the start; see [`Host::focus_next`]. When
    /// focus is on no element in the order, it goes to the last one.
    pub fn focus_previous(&mut self) -> Option<(usize, NodeId)> {
        self.step_focus(false)
    }

    fn step_focus(&mut self, forward: bool) -> Option<(usize, NodeId)> {
        let order = self.tab_order();
        if order.is_empty() {
            return None;
        }
        let at = self.focus.and_then(|f| order.iter().position(|&o| o == f));
        let next = match (at, forward) {
            (Some(i), true) => (i + 1) % order.len(),
            (Some(i), false) => (i + order.len() - 1) % order.len(),
            (None, true) => 0,
            (None, false) => order.len() - 1,
        };
        self.focus = Some(order[next]);
        self.focus
    }

    /// Whether `index` is `ancestor` or a sub-document anchored in it.
    fn within(&self, mut index: usize, ancestor: usize) -> bool {
        loop {
            if index == ancestor {
                return true;
            }
            match self.layers.get(index).and_then(|layer| layer.anchor) {
                Some(anchor) if anchor.parent < index => index = anchor.parent,
                _ => return false,
            }
        }
    }

    /// Every `(layer, node)` Tab visits, in order.
    fn tab_order(&self) -> Vec<(usize, NodeId)> {
        let mut order = Vec::new();
        for (index, layer) in self.layers.iter().enumerate() {
            if self
                .focus_trap
                .is_some_and(|trap| !self.within(index, trap))
            {
                continue;
            }
            let dom = layer.engine.dom();
            let mut positive = Vec::new();
            let mut rest = Vec::new();
            for node in dom.tree().descendants(dom.root()) {
                let Some(tabindex) = layer.tab_index(node) else {
                    continue;
                };
                if tabindex > 0 {
                    positive.push((tabindex, node));
                } else {
                    rest.push(node);
                }
            }
            // A stable sort keeps tree order among equal values.
            positive.sort_by_key(|&(tabindex, _)| tabindex);
            order.extend(positive.into_iter().map(|(_, node)| (index, node)));
            order.extend(rest.into_iter().map(|node| (index, node)));
        }
        order
    }

    /// Update the hovered node from a hit test at `point`.
    ///
    /// Returns whether it changed — a caller re-layouts to restyle, which is
    /// when `:hover` takes effect.
    pub fn hover(&mut self, point: Point) -> bool {
        let hit = self.element_hit(point);
        if hit != self.hovered {
            self.hovered = hit;
            true
        } else {
            false
        }
    }

    /// The hovered `(layer, node)`, if any.
    pub fn hovered(&self) -> Option<(usize, NodeId)> {
        self.hovered
    }

    /// Mark the node under `point` as pressed (`:active`).
    pub fn press(&mut self, point: Point) {
        self.active = self.element_hit(point);
    }

    /// Release the press (`:active` ends).
    pub fn release(&mut self) {
        self.active = None;
    }

    /// The pressed `(layer, node)`, if any.
    pub fn active(&self) -> Option<(usize, NodeId)> {
        self.active
    }

    /// The computed `cursor` of the node under `point` (`Auto` when nothing
    /// is there). Call after a layout, so the styles are fresh.
    pub fn cursor_at(&self, point: Point) -> Cursor {
        match self.element_hit(point) {
            Some((index, node)) => self.layers[index]
                .styles
                .get(node)
                .map(|style| style.cursor.clone())
                .unwrap_or(Cursor::Auto),
            None => Cursor::Auto,
        }
    }

    /// The interactive state of one layer: only nodes *in* it count.
    fn interaction_for(&self, index: usize) -> Interaction {
        let on_layer = |state: Option<(usize, NodeId)>| {
            state
                .filter(|(layer, _)| *layer == index)
                .map(|(_, node)| node)
        };
        Interaction {
            hovered: on_layer(self.hovered),
            focused: on_layer(self.focus),
            active: on_layer(self.active),
        }
    }

    /// Route a pointer event to the layer under `point`, updating focus.
    ///
    /// Returns the `(layer, node)` the event was delivered to, if any.
    pub fn dispatch_pointer(
        &mut self,
        point: Point,
        event: &Event,
        listener: &impl EventListener,
    ) -> Option<(usize, NodeId)> {
        let (index, node) = self.element_hit(point)?;
        self.focus = Some((index, node));
        dispatch(
            self.layers[index].engine().dom().tree(),
            node,
            event,
            listener,
        );
        Some((index, node))
    }

    /// Route a key event to the focused node (or the focused layer's root).
    pub fn dispatch_key(&mut self, event: &Event, listener: &impl EventListener) -> bool {
        let Some((index, node)) = self.focus else {
            return false;
        };
        let layer = &self.layers[index];
        dispatch(layer.engine().dom().tree(), node, event, listener);
        true
    }

    /// Re-run paint for one layer against its current layout, after a scroll.
    fn repaint(&mut self, index: usize) {
        let layer = &mut self.layers[index];
        layer.commands = noonoo_paint::paint_canvas(
            &layer.styles,
            &layer.layout,
            self.glyphs.as_ref(),
            layer.engine.canvas(&layer.styles),
        );
    }

    /// Apply a wheel (scroll) delta at `point`, chaining outward.
    ///
    /// Inside a layer, the innermost scroll container under `point` scrolls
    /// first; what it cannot consume goes to the next container outward, then to
    /// the layer's own viewport, then — for a sub-document — to its parent.
    ///
    /// Returns `(layer, consumed)` pairs along the layer-level chain, innermost
    /// first. Per-container consumption is visible through
    /// [`Layer::layout`]/[`LayoutTree::scroll_offset`].
    pub fn wheel(&mut self, point: Point, delta_y: f32) -> Vec<(usize, f32)> {
        let mut chain = Vec::new();
        let Some(mut index) = self.route(point) else {
            return chain;
        };
        let mut leftover = delta_y;
        loop {
            // Scroll containers inside this layer first.
            let local = local_point(self.layers[index].rect, self.layers[index].scroll, point);
            let (boxes, remaining) = self.layers[index].layout.scroll_at(local, leftover);
            if !boxes.is_empty() {
                self.repaint(index);
                leftover = remaining;
            }

            // Then the layer's own viewport scroll.
            let layer = &mut self.layers[index];
            let max = layer.max_scroll_y();
            let before = layer.scroll.y;
            let after = (before + leftover).clamp(0.0, max);
            let consumed = after - before;
            layer.scroll.y = after;
            if consumed != 0.0 {
                chain.push((index, consumed));
            }
            leftover -= consumed;
            if leftover.abs() < 1e-4 {
                break;
            }
            match layer.anchor {
                Some(anchor) => index = anchor.parent,
                None => break,
            }
        }
        chain
    }

    /// The window's accessibility tree: every layer under one `window` root.
    ///
    /// Bounds are translated by each layer's position (minus its scroll), and
    /// nodes are renumbered so ids are unique across the window. The focused
    /// node, if any, is marked and reported as [`noonoo_a11y::A11yTree::focus`].
    #[cfg(feature = "a11y")]
    pub fn a11y(&self) -> noonoo_a11y::A11yTree {
        let mut trees = Vec::with_capacity(self.layers.len());
        for (index, layer) in self.layers.iter().enumerate() {
            let focused = match self.focus {
                Some((layer_index, node)) if layer_index == index => Some(node),
                _ => None,
            };
            let tree = layer.a11y(focused);
            let offset = Point::new(layer.rect.x - layer.scroll.x, layer.rect.y - layer.scroll.y);
            trees.push((tree, offset));
        }
        let layers: Vec<(&noonoo_a11y::A11yTree, Point)> =
            trees.iter().map(|(tree, offset)| (tree, *offset)).collect();
        noonoo_a11y::compose("", &layers)
    }
}

fn local_point(rect: Rect, scroll: Point, point: Point) -> Point {
    Point::new(point.x - rect.x + scroll.x, point.y - rect.y + scroll.y)
}

/// The version of this crate, taken from the workspace.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(test)]
mod tests {
    use super::*;
    use noonoo_layout::MetricShaper;
    use noonoo_paint::Color;
    use std::cell::RefCell;
    use std::rc::Rc;

    fn engine(html: &str, css: &str) -> Engine {
        // Without the UA's `body` margin, a snippet starts at the origin.
        Engine::from_html(&format!("<style>body {{ margin: 0 }} {css}</style>{html}"))
    }

    fn host() -> Host {
        let mut host = Host::new(Size::new(400.0, 300.0));
        host.add_chrome(
            engine(
                r#"<div id="bar">chrome</div>"#,
                "#bar { height: 24px; background-color: #222222 }",
            ),
            Rect::new(0.0, 0.0, 400.0, 24.0),
        );
        host.add_content(
            engine(
                r#"<div id="page">content</div>"#,
                "#page { height: 100px; background-color: #ffffff }",
            ),
            Rect::new(0.0, 24.0, 400.0, 276.0),
        );
        host.layout(&MetricShaper);
        host
    }

    /// A layer's images load through its engine's loader; polling reports
    /// the arrival, and the next layout draws them.
    #[test]
    fn layers_draw_the_images_their_engines_loaded() {
        let dir = std::env::temp_dir().join("noonoo-shell-images");
        std::fs::create_dir_all(&dir).unwrap();
        let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
        png.extend(13u32.to_be_bytes());
        png.extend(b"IHDR");
        png.extend(40u32.to_be_bytes());
        png.extend(30u32.to_be_bytes());
        png.extend([8, 6, 0, 0, 0]);
        std::fs::write(dir.join("a.png"), png).unwrap();
        let mut host = host();
        assert!(!host.poll_resources());
        let mut page = engine(r#"<img src="a.png">"#, "");
        page.set_base_url(format!("{}/index.html", dir.display()));
        page.set_loader(noonoo_net::FileLoader);
        page.load_resources();
        let layer = host.add_content(page, Rect::new(0.0, 24.0, 400.0, 276.0));
        assert!(host.poll_resources());
        assert!(!host.poll_resources());
        host.layout(&MetricShaper);
        let drawn = host.layers()[layer]
            .commands()
            .commands()
            .iter()
            .filter(|c| matches!(c, noonoo_paint::Command::DrawImage { .. }))
            .count();
        assert_eq!(drawn, 1);
    }

    /// An embedder patches a layer's document (super-surfer's address bar,
    /// tabs, progress) and the next layout paints the change.
    #[test]
    fn a_layers_document_can_be_changed_in_place() {
        let mut host = host();
        let engine = host.layers_mut()[0].engine_mut();
        let bar = engine.dom().get_element_by_id("bar").unwrap();
        let text = engine.dom().tree().children(bar)[0];
        engine.dom_mut().mutate().set_text(text, "patched").unwrap();
        host.layout(&MetricShaper);
        let painted = host.layers()[0].commands().commands().iter().any(|command| {
            matches!(command, noonoo_paint::Command::DrawText { text, .. } if text == "patched")
        });
        assert!(painted);
    }

    #[test]
    fn routes_by_region() {
        let host = host();
        assert_eq!(host.route(Point::new(10.0, 10.0)), Some(0));
        assert_eq!(host.route(Point::new(10.0, 50.0)), Some(1));
        assert_eq!(host.route(Point::new(10.0, 999.0)), None);
    }

    #[test]
    fn hit_tests_to_the_right_document_and_node() {
        let host = host();
        let (layer, node) = host.hit(Point::new(10.0, 50.0)).unwrap();
        assert_eq!(layer, 1);
        assert_eq!(
            host.layer(1)
                .unwrap()
                .engine()
                .dom()
                .element(node)
                .unwrap()
                .name,
            "div"
        );
    }

    #[test]
    fn pointer_sets_focus_and_dispatches() {
        let mut host = host();
        let seen: Rc<RefCell<Vec<NodeId>>> = Rc::new(RefCell::new(Vec::new()));
        let listener = {
            let seen = seen.clone();
            noonoo_events::FnListener(
                move |node: NodeId, _e: &Event, _p: noonoo_events::EventPhase| {
                    seen.borrow_mut().push(node);
                    noonoo_events::Propagation::Continue
                },
            )
        };
        let routed = host.dispatch_pointer(
            Point::new(10.0, 50.0),
            &Event::Click(noonoo_events::PointerEvent {
                x: 10.0,
                y: 50.0,
                button: noonoo_events::MouseButton::Primary,
                state: noonoo_events::ElementState::Released,
                modifiers: noonoo_events::Modifiers::default(),
            }),
            &listener,
        );
        let (layer, _node) = routed.unwrap();
        assert_eq!(layer, 1);
        assert_eq!(host.focus().unwrap().0, 1);
        assert!(!seen.borrow().is_empty());

        // A key event goes to the focused layer.
        assert!(host.dispatch_key(&Event::Input { value: "a".into() }, &listener));
    }

    #[test]
    fn composes_one_command_stream_per_layer() {
        let host = host();
        assert_eq!(host.layers().len(), 2);
        assert!(!host.layer(0).unwrap().commands().is_empty());
        assert!(!host.layer(1).unwrap().commands().is_empty());
    }

    #[test]
    fn sub_document_is_sized_by_its_host_node() {
        let mut host = Host::new(Size::new(400.0, 300.0));
        let parent = host.add_chrome(
            engine(
                r#"<div id="slot"></div>"#,
                "#slot { width: 200px; height: 100px }",
            ),
            Rect::new(0.0, 0.0, 400.0, 300.0),
        );
        let slot = host
            .layer(parent)
            .unwrap()
            .engine()
            .dom()
            .get_element_by_id("slot")
            .unwrap();
        let sub = engine(
            r#"<p id="emb">embedded</p>"#,
            "p { margin: 0; height: 40px; background-color: #eeeeee }",
        );
        let sub_index = host.add_sub_document(parent, slot, sub);
        host.layout(&MetricShaper);

        // The parent's host node (200×100) sized the sub-document.
        assert_eq!(
            host.layer(sub_index).unwrap().rect,
            Rect::new(0.0, 0.0, 200.0, 100.0)
        );
        // Inside the sub-document, routing and hit-testing select it.
        assert_eq!(host.route(Point::new(10.0, 10.0)), Some(sub_index));
        let (layer, node) = host.hit(Point::new(10.0, 10.0)).unwrap();
        assert_eq!(layer, sub_index);
        // The deepest node is the text run inside the sub-document's <p>.
        assert_eq!(
            host.layer(sub_index)
                .unwrap()
                .engine()
                .dom()
                .node(node)
                .and_then(|data| data.as_text()),
            Some("embedded")
        );
        // It composed its own command stream.
        assert!(!host.layer(sub_index).unwrap().commands().is_empty());
    }

    #[test]
    fn pointing_at_text_hovers_and_presses_its_element() {
        let mut host = Host::new(Size::new(400.0, 300.0));
        host.add_content(
            engine(
                "<p>hello</p>",
                "body { margin: 0 } p { margin: 0; cursor: pointer }
                 p:hover { background: red }",
            ),
            Rect::new(0.0, 0.0, 400.0, 300.0),
        );
        host.layout(&MetricShaper);
        // The point is on the text "hello", not just its paragraph.
        let point = Point::new(2.0, 2.0);
        let (_, deepest) = host.hit(point).unwrap();
        let dom = host.layer(0).unwrap().engine().dom();
        assert!(dom.element(deepest).is_none(), "the hit is the text node");

        assert_eq!(host.cursor_at(point), Cursor::Pointer);
        host.hover(point);
        host.press(point);
        let p = host.hovered().unwrap().1;
        let dom = host.layer(0).unwrap().engine().dom();
        assert_eq!(dom.element(p).unwrap().name, "p");
        assert_eq!(host.active().unwrap().1, p);
        host.layout(&MetricShaper);
        assert_eq!(
            host.layer(0)
                .unwrap()
                .styles()
                .get(p)
                .unwrap()
                .background_color,
            Color::rgb(255, 0, 0)
        );
    }

    #[test]
    fn hover_and_active_restyle_on_the_next_layout() {
        let mut host = Host::new(Size::new(400.0, 300.0));
        host.add_content(
            engine(
                r#"<button id="b">hi</button>"#,
                "button { cursor: pointer; background: white }
                 button:hover { background: red }
                 button:active { background: green }
                 button:focus { outline: 1px }",
            ),
            Rect::new(0.0, 0.0, 400.0, 300.0),
        );
        host.layout(&MetricShaper);
        let point = Point::new(10.0, 10.0);

        // Nothing hovered: white, but `cursor: pointer` is unconditional.
        assert!(host.hovered().is_none());
        assert_eq!(host.cursor_at(point), Cursor::Pointer);

        // Hover restyles on the next layout and lights up the cursor.
        assert!(host.hover(point), "the first hover is a change");
        host.layout(&MetricShaper);
        let b = host.hovered().unwrap().1;
        assert_eq!(
            host.layer(0)
                .unwrap()
                .styles()
                .get(b)
                .unwrap()
                .background_color,
            Color::rgb(255, 0, 0)
        );
        assert_eq!(host.cursor_at(point), Cursor::Pointer);
        // Hovering the same point again is not a change.
        assert!(!host.hover(point));

        // Pressing goes active; releasing returns to the hover colour.
        host.press(point);
        host.layout(&MetricShaper);
        assert_eq!(
            host.layer(0)
                .unwrap()
                .styles()
                .get(b)
                .unwrap()
                .background_color,
            Color::rgb(0, 128, 0)
        );
        host.release();
        host.layout(&MetricShaper);
        assert_eq!(
            host.layer(0)
                .unwrap()
                .styles()
                .get(b)
                .unwrap()
                .background_color,
            Color::rgb(255, 0, 0)
        );
    }

    #[test]
    fn hover_does_not_leak_across_layers() {
        let mut host = Host::new(Size::new(400.0, 300.0));
        host.add_chrome(
            engine("<div id=\"c\">x</div>", "div:hover { color: red }"),
            Rect::new(0.0, 0.0, 400.0, 50.0),
        );
        host.add_content(
            engine("<div id=\"d\">y</div>", "div { color: black }"),
            Rect::new(0.0, 50.0, 400.0, 250.0),
        );
        host.layout(&MetricShaper);

        // Hovering the content layer must not style the chrome's div.
        assert!(host.hover(Point::new(10.0, 60.0)));
        host.layout(&MetricShaper);
        let c = host
            .layer(0)
            .unwrap()
            .engine()
            .dom()
            .get_element_by_id("c")
            .unwrap();
        assert_eq!(
            host.layer(0).unwrap().styles().get(c).unwrap().color,
            Color::BLACK
        );
    }

    #[test]
    fn wheel_chains_from_a_sub_document_to_its_parent() {
        let mut host = Host::new(Size::new(400.0, 200.0));
        let parent = host.add_chrome(
            engine(
                r#"<div id="slot"></div><div id="tail"></div>"#,
                "#slot { width: 200px; height: 100px } #tail { height: 400px }",
            ),
            Rect::new(0.0, 0.0, 400.0, 200.0),
        );
        let slot = host
            .layer(parent)
            .unwrap()
            .engine()
            .dom()
            .get_element_by_id("slot")
            .unwrap();
        let sub = engine(r#"<div id="long"></div>"#, "#long { height: 300px }");
        let sub_index = host.add_sub_document(parent, slot, sub);
        host.layout(&MetricShaper);

        // Sub viewport 100 over 300 content → 200; parent 200 over 500 → 300.
        assert_eq!(host.layer(sub_index).unwrap().max_scroll_y(), 200.0);
        assert_eq!(host.layer(parent).unwrap().max_scroll_y(), 300.0);

        // 250 down: the sub-document takes 200, the parent takes the rest.
        let chain = host.wheel(Point::new(10.0, 10.0), 250.0);
        assert_eq!(chain, vec![(sub_index, 200.0), (parent, 50.0)]);
        assert_eq!(host.layer(sub_index).unwrap().scroll().y, 200.0);
        assert_eq!(host.layer(parent).unwrap().scroll().y, 50.0);
    }

    /// An embedder sets a layer's scroll directly (bro-desktop's scroll
    /// restore); the offset is clamped to the scrollable range.
    #[test]
    fn set_scroll_y_clamps_to_the_scrollable_range() {
        let mut host = Host::new(Size::new(400.0, 200.0));
        let page = host.add_content(
            engine(r#"<div id="long"></div>"#, "#long { height: 500px }"),
            Rect::new(0.0, 0.0, 400.0, 200.0),
        );
        host.layout(&MetricShaper);
        let layer = &mut host.layers_mut()[page];
        assert_eq!(layer.max_scroll_y(), 300.0);
        layer.set_scroll_y(120.0);
        assert_eq!(layer.scroll().y, 120.0);
        layer.set_scroll_y(1_000.0);
        assert_eq!(layer.scroll().y, 300.0);
        layer.set_scroll_y(-5.0);
        assert_eq!(layer.scroll().y, 0.0);
    }

    /// Hit testing on a scrolled layer finds what is drawn under the point,
    /// not what was there before the scroll.
    #[test]
    fn hit_accounts_for_the_layers_scroll() {
        let mut host = Host::new(Size::new(400.0, 200.0));
        let page = host.add_content(
            engine(
                r#"<div id="top"></div><div id="bottom"></div>"#,
                "#top { height: 300px } #bottom { height: 300px }",
            ),
            Rect::new(0.0, 0.0, 400.0, 200.0),
        );
        host.layout(&MetricShaper);
        let dom = host.layer(page).unwrap().engine().dom();
        let top = dom.get_element_by_id("top").unwrap();
        let bottom = dom.get_element_by_id("bottom").unwrap();
        let point = Point::new(10.0, 50.0);
        assert_eq!(host.hit(point), Some((page, top)));
        host.layers_mut()[page].set_scroll_y(300.0);
        assert_eq!(host.hit(point), Some((page, bottom)));
    }

    #[test]
    fn wheel_does_not_chain_while_the_sub_document_can_scroll() {
        let mut host = Host::new(Size::new(400.0, 200.0));
        let parent = host.add_chrome(
            engine(
                r#"<div id="slot"></div>"#,
                "#slot { width: 200px; height: 100px }",
            ),
            Rect::new(0.0, 0.0, 400.0, 200.0),
        );
        let slot = host
            .layer(parent)
            .unwrap()
            .engine()
            .dom()
            .get_element_by_id("slot")
            .unwrap();
        let sub = engine(r#"<div id="long"></div>"#, "#long { height: 300px }");
        let sub_index = host.add_sub_document(parent, slot, sub);
        host.layout(&MetricShaper);

        let chain = host.wheel(Point::new(10.0, 10.0), 50.0);
        assert_eq!(chain, vec![(sub_index, 50.0)]);
        assert_eq!(host.layer(parent).unwrap().scroll().y, 0.0);
    }

    /// A `Glyphs` that marks each run with a green square, standing in for
    /// a font-backed renderer.
    struct MarkGlyphs;

    impl noonoo_paint::Glyphs for MarkGlyphs {
        fn draw(
            &self,
            _text: &str,
            (x, y): (f32, f32),
            _font_size: f32,
            _color: Color,
            _request: noonoo_paint::FontRequest,
            out: &mut noonoo_paint::CommandList,
        ) {
            out.0.push(noonoo_paint::Command::FillRect {
                rect: Rect::new(x, y, 1.0, 1.0),
                color: Color::rgb(0, 255, 0),
                radius: (0.0, 0.0, 0.0, 0.0),
            });
        }
    }

    fn marks(host: &Host, index: usize) -> (usize, usize) {
        let commands = host.layer(index).unwrap().commands().commands();
        let marks = commands
            .iter()
            .filter(|c| {
                matches!(c, noonoo_paint::Command::FillRect { color, .. } if *color == Color::rgb(0, 255, 0))
            })
            .count();
        let runs = commands
            .iter()
            .filter(|c| matches!(c, noonoo_paint::Command::DrawText { .. }))
            .count();
        (marks, runs)
    }

    /// Text paints through the host's `Glyphs`, on layout and on the repaint
    /// after a scroll, so a window gets glyph outlines instead of text runs
    /// a GPU backend can't draw.
    #[test]
    fn text_paints_through_the_hosts_glyphs() {
        let mut host = Host::new(Size::new(400.0, 300.0));
        host.set_glyphs(Box::new(MarkGlyphs));
        let index = host.add_content(
            engine(
                r#"<div id="list"><p>one</p><div id="tall"></div></div>"#,
                "#list { height: 50px; overflow-y: auto } #tall { height: 200px }",
            ),
            Rect::new(0.0, 0.0, 400.0, 300.0),
        );
        host.layout(&MetricShaper);
        assert_eq!(marks(&host, index), (1, 0));

        host.wheel(Point::new(10.0, 10.0), 100.0);
        assert_eq!(
            marks(&host, index),
            (1, 0),
            "the scroll repaint keeps the glyphs"
        );
    }

    #[test]
    fn wheel_scrolls_an_inner_container_before_the_layer() {
        let mut host = Host::new(Size::new(400.0, 300.0));
        let index = host.add_content(
            engine(
                r#"<div id="list"><div id="tall"></div></div><div id="tail"></div>"#,
                "#list { width: 200px; height: 50px; overflow-y: auto } \
                 #tall { height: 200px } #tail { height: 600px }",
            ),
            Rect::new(0.0, 0.0, 400.0, 300.0),
        );
        host.layout(&MetricShaper);
        let list = host
            .layer(index)
            .unwrap()
            .engine()
            .dom()
            .get_element_by_id("list")
            .unwrap();
        assert_eq!(host.layer(index).unwrap().layout().scroll_max(list), 150.0);

        // A wheel over the list scrolls the list, not the layer.
        host.wheel(Point::new(10.0, 10.0), 100.0);
        assert_eq!(
            host.layer(index).unwrap().layout().scroll_offset(list),
            100.0
        );
        assert_eq!(host.layer(index).unwrap().scroll().y, 0.0);
    }

    #[test]
    fn wheel_chains_from_a_container_to_the_layer() {
        let mut host = Host::new(Size::new(400.0, 300.0));
        let index = host.add_content(
            engine(
                r#"<div id="list"><div id="tall"></div></div><div id="tail"></div>"#,
                "#list { width: 200px; height: 50px; overflow-y: auto } \
                 #tall { height: 200px } #tail { height: 600px }",
            ),
            Rect::new(0.0, 0.0, 400.0, 300.0),
        );
        host.layout(&MetricShaper);
        let list = host
            .layer(index)
            .unwrap()
            .engine()
            .dom()
            .get_element_by_id("list")
            .unwrap();

        // 200 down: the list takes 150 (its whole range), the layer the rest.
        let chain = host.wheel(Point::new(10.0, 10.0), 200.0);
        assert_eq!(
            host.layer(index).unwrap().layout().scroll_offset(list),
            150.0
        );
        assert_eq!(host.layer(index).unwrap().scroll().y, 50.0);
        assert_eq!(chain, vec![(index, 50.0)]);
    }

    #[cfg(feature = "a11y")]
    #[test]
    fn a11y_composes_layers_with_bounds_and_focus() {
        let mut host = host();
        let node = host
            .layer(1)
            .unwrap()
            .engine()
            .dom()
            .get_element_by_id("page")
            .unwrap();
        host.set_focus(1, node);

        let tree = host.a11y();
        assert_eq!(tree.root.role, noonoo_a11y::Role::Window);
        assert_eq!(tree.root.children.len(), 2);

        let focused = tree.focus.unwrap();
        let node = tree.find_by_id(focused).unwrap();
        assert_eq!(
            node.node,
            Some(
                host.layer(1)
                    .unwrap()
                    .engine()
                    .dom()
                    .get_element_by_id("page")
                    .unwrap()
            )
        );
        assert_eq!(node.layer, Some(1));
        assert_eq!(node.role, noonoo_a11y::Role::Generic);
        assert!(node.bounds.unwrap().y >= 24.0);
    }

    #[test]
    fn origin_gates_internal_schemes() {
        assert!(navigation_allowed(&Origin::Chrome, "shell"));
        assert!(!navigation_allowed(&Origin::Content, "shell"));
        assert!(navigation_allowed(&Origin::Content, "https"));
        assert!(navigation_allowed(&Origin::Custom("app".into()), "exo"));
    }
}

#[cfg(doctest)]
#[doc = include_str!("../README.md")]
pub struct ReadmeDoctests;
