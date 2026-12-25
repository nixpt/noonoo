//! A **pull-style host API** over one window, for a program that runs its own
//! loop: a script VM, a game, anything that cannot take callbacks.
//!
//! [`channel`] makes a connected pair. The [`HostHandle`] goes to the
//! program's thread: it [renders](HostHandle::render) markup and pulls
//! [`HostEvent`]s with [`HostHandle::next_event`] or
//! [`HostHandle::next_event_timeout`]. The [`HostWindow`] stays on the main
//! thread (winit requires it) and [runs](HostWindow::run) the window.
//!
//! ```no_run
//! use noonoo_geometry::Size;
//! use noonoo_winit::host::{HostEvent, channel};
//!
//! let (ui, window) = channel("Counter", Size::new(320.0, 200.0));
//! let program = std::thread::spawn(move || {
//!     let mut count = 0;
//!     loop {
//!         ui.render(&format!(r#"<button id="inc">{count}</button>"#));
//!         match ui.next_event() {
//!             HostEvent::Click { id } if id == "inc" => count += 1,
//!             HostEvent::Close => break,
//!             _ => {}
//!         }
//!     }
//! });
//! window.run().unwrap();
//! program.join().unwrap();
//! ```
//!
//! ## What is reported
//!
//! An element is addressable when it has an `id`; an event names the nearest
//! enclosing one. Keys are reported going down and coming up, once each per
//! physical press (auto-repeat is not reported), and every held key is
//! released when the window loses focus.
//!
//! A clicked `<input>` takes typing: characters and auto-repeat append to its
//! end, `Backspace` deletes from its end, `Enter` submits. There is no caret
//! movement, selection, paste or input method.
//!
//! The page is exactly the markup given: nothing external is loaded.
//!
//! ## Without a window
//!
//! [`HostWindow::pump`] and [`HostWindow::window_event`] are what `run`
//! itself calls, so a test can drive the whole path with no display.

use std::cell::RefCell;
use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use noonoo_dom::{Document, NodeId};
use noonoo_engine::Engine;
use noonoo_events::{ElementState, Event, EventPhase, Modifiers, MouseButton, Propagation};
use noonoo_geometry::{Rect, Size};
use noonoo_shell::Host;
use noonoo_ttf::FontSet;
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoop, EventLoopProxy};
use winit::keyboard::{ModifiersState, PhysicalKey};
use winit::window::WindowId;

use crate::input::{self, Action};
use crate::view::{Flow, View};

/// What happened in the window.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum HostEvent {
    /// A primary-button press and release on the element with this `id`, or
    /// inside it.
    Click {
        /// The element's `id`.
        id: String,
    },
    /// The text of an `<input>` changed.
    Input {
        /// The input's `id`.
        id: String,
        /// Its new text.
        value: String,
    },
    /// `Enter` in an `<input>`.
    Submit {
        /// The input's `id`.
        id: String,
        /// Its text.
        value: String,
    },
    /// A key went down.
    KeyDown {
        /// `"a"`, `"A"`, `" "`, `"Enter"`, `"ArrowUp"`, …
        key: String,
        /// The modifiers held.
        modifiers: Modifiers,
    },
    /// A key came up. `key` is the name its [`HostEvent::KeyDown`] had, even
    /// if a modifier changed in between.
    KeyUp {
        /// The key's name.
        key: String,
        /// The modifiers held.
        modifiers: Modifiers,
    },
    /// The window is gone. Every later call returns this again.
    Close,
}

enum Request {
    Render(String),
    Title(String),
    Close,
}

type Waker = Arc<Mutex<Option<EventLoopProxy>>>;

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The program's end of a [`channel`]. It is `Send + Sync`.
///
/// Dropping it leaves the last page on screen until the user closes the
/// window.
pub struct HostHandle {
    requests: Mutex<Sender<Request>>,
    /// The receiver, and whether `Close` has been delivered.
    events: Mutex<(Receiver<HostEvent>, bool)>,
    waker: Waker,
}

impl HostHandle {
    /// Replace the whole page with `markup`. Dropped if the window is gone.
    pub fn render(&self, markup: &str) {
        self.send(Request::Render(markup.to_owned()));
    }

    /// Set the window title.
    pub fn set_title(&self, title: &str) {
        self.send(Request::Title(title.to_owned()));
    }

    /// Close the window.
    pub fn close(&self) {
        self.send(Request::Close);
    }

    /// Block until the next event.
    pub fn next_event(&self) -> HostEvent {
        let mut events = lock(&self.events);
        if events.1 {
            return HostEvent::Close;
        }
        let event = events.0.recv().unwrap_or(HostEvent::Close);
        events.1 = event == HostEvent::Close;
        event
    }

    /// Wait at most `timeout` for the next event; `None` when none came. A
    /// zero timeout polls.
    pub fn next_event_timeout(&self, timeout: Duration) -> Option<HostEvent> {
        let mut events = lock(&self.events);
        if events.1 {
            return Some(HostEvent::Close);
        }
        let event = match events.0.recv_timeout(timeout) {
            Ok(event) => event,
            Err(RecvTimeoutError::Timeout) => return None,
            Err(RecvTimeoutError::Disconnected) => HostEvent::Close,
        };
        events.1 = event == HostEvent::Close;
        Some(event)
    }

    fn send(&self, request: Request) {
        if lock(&self.requests).send(request).is_ok()
            && let Some(proxy) = lock(&self.waker).as_ref()
        {
            proxy.wake_up();
        }
    }
}

/// A connected [`HostHandle`] and [`HostWindow`], the window `size` logical
/// pixels large. Nothing opens until [`HostWindow::run`].
pub fn channel(title: impl Into<String>, size: Size) -> (HostHandle, HostWindow) {
    let (request_tx, request_rx) = mpsc::channel();
    let (event_tx, event_rx) = mpsc::channel();
    let waker = Waker::default();

    let mut host = Host::new(size);
    host.add_content(Engine::new(), Rect::new(0.0, 0.0, size.width, size.height));
    let seen = Seen::default();
    let record = seen.clone();
    let view = View::new(title, host, move |node, event, phase| {
        if phase == EventPhase::Target {
            record.borrow_mut().push((node, event.clone()));
        }
        Propagation::Continue
    })
    .with_resize_hook(|host, size| {
        for layer in host.layers_mut() {
            layer.rect = Rect::new(0.0, 0.0, size.width, size.height);
        }
    });

    (
        HostHandle {
            requests: Mutex::new(request_tx),
            events: Mutex::new((event_rx, false)),
            waker: waker.clone(),
        },
        HostWindow {
            view,
            seen,
            requests: request_rx,
            events: event_tx,
            waker,
            pressed: None,
            held: HashMap::new(),
            modifiers: ModifiersState::empty(),
        },
    )
}

/// The DOM events the view dispatched, waiting to be turned into
/// [`HostEvent`]s.
type Seen = Rc<RefCell<Vec<(NodeId, Event)>>>;

/// The window's end of a [`channel`]. Dropping it sends the program
/// [`HostEvent::Close`].
pub struct HostWindow {
    view: View,
    seen: Seen,
    requests: Receiver<Request>,
    events: Sender<HostEvent>,
    waker: Waker,
    /// The `id` under the last primary-button press. An `id` rather than a
    /// node, so a render between press and release does not lose the click.
    pressed: Option<String>,
    /// Keys down, with the name each was reported by.
    held: HashMap<PhysicalKey, String>,
    modifiers: ModifiersState,
}

impl HostWindow {
    /// Measure and draw text with the faces in `set` (see
    /// [`View::with_fonts`]).
    pub fn with_fonts(mut self, set: &'static FontSet<'static>) -> Self {
        self.view = self.view.with_fonts(set);
        self
    }

    /// Open the window on the first render and run it until it is closed by
    /// the user or by [`HostHandle::close`]. Call on the main thread.
    ///
    /// Returns without opening anything if the handle is dropped or closed
    /// before rendering.
    pub fn run(mut self) -> Result<(), winit::error::EventLoopError> {
        loop {
            match self.requests.recv() {
                Ok(Request::Render(markup)) => {
                    self.replace(&markup);
                    break;
                }
                Ok(Request::Title(title)) => self.view.set_title(&title),
                Ok(Request::Close) | Err(_) => return Ok(()),
            }
        }
        let event_loop = EventLoop::new()?;
        *lock(&self.waker) = Some(event_loop.create_proxy());
        event_loop.run_app(self)
    }

    /// Apply what the program has asked for since the last call. Only the
    /// newest page is laid out. [`Flow::Close`] after [`HostHandle::close`].
    pub fn pump(&mut self) -> Flow {
        let mut page = None;
        let flow = loop {
            match self.requests.try_recv() {
                Ok(Request::Render(markup)) => page = Some(markup),
                Ok(Request::Title(title)) => self.view.set_title(&title),
                Ok(Request::Close) => break Flow::Close,
                Err(TryRecvError::Empty | TryRecvError::Disconnected) => break Flow::Continue,
            }
        };
        if let Some(markup) = page {
            self.replace(&markup);
        }
        flow
    }

    /// Where the element with this `id` is, in logical window coordinates.
    pub fn element_rect(&self, id: &str) -> Option<Rect> {
        let layer = self.view.host().layer(0)?;
        let node = layer.engine().dom().get_element_by_id(id)?;
        let rect = layer.layout().get(node)?.rect;
        Some(Rect::new(
            rect.x - layer.scroll().x,
            rect.y - layer.scroll().y,
            rect.width,
            rect.height,
        ))
    }

    /// The frame the window would draw for the current page, at `scale`
    /// physical pixels per logical pixel, on a surface of `size` physical
    /// pixels. For rendering off screen.
    pub fn scene(&self, scale: f64, size: (u32, u32)) -> vello::Scene {
        let hooks = self.view.frame_hooks();
        crate::frame::compose(self.view.host(), scale, size, &hooks, None)
    }

    /// Handle one window event, sending the program what it means.
    pub fn window_event(&mut self, event: WindowEvent) -> Flow {
        match &event {
            WindowEvent::KeyboardInput { .. } => {
                self.keyboard(&event);
                return Flow::Continue;
            }
            WindowEvent::ModifiersChanged(modifiers) => self.modifiers = modifiers.state(),
            WindowEvent::Focused(false) => self.release_keys(),
            WindowEvent::PointerButton { state, .. } if state.is_pressed() => self.pressed = None,
            _ => {}
        }
        let flow = self.view.window_event(event);
        self.report_pointer();
        if flow == Flow::Close {
            self.emit(HostEvent::Close);
        }
        flow
    }

    fn emit(&self, event: HostEvent) {
        // The program may have finished; its window stays.
        let _ = self.events.send(event);
    }

    fn replace(&mut self, markup: &str) {
        let engine = Engine::from_html(markup);
        let focused = self.focused().and_then(|node| {
            let dom = self.dom();
            let id = dom.element(node)?.id()?;
            engine.dom().get_element_by_id(id)
        });
        *self.view.host_mut().layers_mut()[0].engine_mut() = engine;
        self.view.document_replaced(focused);
    }

    fn dom(&self) -> &Document {
        self.view.host().layers()[0].engine().dom()
    }

    fn focused(&self) -> Option<NodeId> {
        self.view.host().focus().map(|(_, node)| node)
    }

    /// The nearest `id` at or above `node`.
    fn id_of(&self, mut node: NodeId) -> Option<String> {
        let dom = self.dom();
        loop {
            match dom.element(node).and_then(|element| element.id()) {
                Some(id) if !id.is_empty() => return Some(id.to_owned()),
                _ => node = dom.tree().parent(node)?,
            }
        }
    }

    fn report_pointer(&mut self) {
        let seen = std::mem::take(&mut *self.seen.borrow_mut());
        let mut released = false;
        for (node, event) in seen {
            match event {
                Event::PointerDown(pointer) if pointer.button == MouseButton::Primary => {
                    self.pressed = self.id_of(node);
                }
                Event::PointerUp(pointer) if pointer.button == MouseButton::Primary => {
                    released = true;
                    if let Some(id) = self.pressed.take()
                        && self.id_of(node).as_ref() == Some(&id)
                    {
                        self.emit(HostEvent::Click { id });
                    }
                }
                // A click with no release is assistive technology's; the
                // view's own follows the release handled above.
                Event::Click(_) if !released => {
                    if let Some(id) = self.id_of(node) {
                        self.emit(HostEvent::Click { id });
                    }
                }
                _ => {}
            }
        }
    }

    fn keyboard(&mut self, event: &WindowEvent) {
        let WindowEvent::KeyboardInput {
            event: raw,
            is_synthetic,
            ..
        } = event
        else {
            return;
        };
        let physical = raw.physical_key;
        let Some(Action::Key(key)) = input::translate(event, 1.0, self.modifiers) else {
            return;
        };
        let modifiers = key.modifiers;
        match key.state {
            // A synthetic press is a key already held when focus arrived.
            ElementState::Pressed if !is_synthetic => {
                if let Entry::Vacant(held) = self.held.entry(physical) {
                    held.insert(key.key.clone());
                    self.emit(HostEvent::KeyDown {
                        key: key.key.clone(),
                        modifiers,
                    });
                }
                self.edit(&key.key, modifiers);
            }
            ElementState::Pressed => {}
            ElementState::Released => {
                if let Some(key) = self.held.remove(&physical) {
                    self.emit(HostEvent::KeyUp { key, modifiers });
                }
            }
        }
    }

    fn release_keys(&mut self) {
        for (_, key) in std::mem::take(&mut self.held) {
            self.emit(HostEvent::KeyUp {
                key,
                modifiers: Modifiers::default(),
            });
        }
    }

    /// Apply a key press to the focused `<input>`, if there is one.
    fn edit(&mut self, key: &str, modifiers: Modifiers) {
        let Some(node) = self.focused() else {
            return;
        };
        let Some(element) = self.dom().element(node) else {
            return;
        };
        let kind = element.attr("type").unwrap_or("text").to_ascii_lowercase();
        let textual = matches!(
            kind.as_str(),
            "text" | "search" | "email" | "url" | "tel" | "password" | "number"
        );
        if element.name != "input"
            || !textual
            || element.attr("disabled").is_some()
            || element.attr("readonly").is_some()
        {
            return;
        }
        let id = element.id().unwrap_or_default().to_owned();
        let mut value = element.attr("value").unwrap_or_default().to_owned();
        let mut chars = key.chars();
        match (key, chars.next(), chars.next()) {
            ("Enter", ..) => {
                if !id.is_empty() {
                    self.emit(HostEvent::Submit { id, value });
                }
                return;
            }
            ("Backspace", ..) => {
                if value.pop().is_none() {
                    return;
                }
            }
            // One character is typed text; a key's name is longer.
            (_, Some(typed), None) if !(modifiers.ctrl || modifiers.alt || modifiers.meta) => {
                value.push(typed);
            }
            _ => return,
        }
        let engine = self.view.host_mut().layers_mut()[0].engine_mut();
        if engine
            .dom_mut()
            .mutate()
            .set_attribute(node, "value", value.as_str())
            .is_ok()
        {
            self.view.invalidate();
            if !id.is_empty() {
                self.emit(HostEvent::Input { id, value });
            }
        }
    }
}

impl ApplicationHandler for HostWindow {
    fn can_create_surfaces(&mut self, event_loop: &dyn ActiveEventLoop) {
        self.view.can_create_surfaces(event_loop);
        // Whatever arrived before the loop could be woken.
        if self.pump() == Flow::Close {
            event_loop.exit();
        }
    }

    fn window_event(
        &mut self,
        event_loop: &dyn ActiveEventLoop,
        _id: WindowId,
        event: WindowEvent,
    ) {
        if HostWindow::window_event(self, event) == Flow::Close {
            event_loop.exit();
        }
    }

    fn about_to_wait(&mut self, _event_loop: &dyn ActiveEventLoop) {
        self.view.about_to_wait();
        // Assistive-technology actions are dispatched outside window events.
        self.report_pointer();
    }

    fn proxy_wake_up(&mut self, event_loop: &dyn ActiveEventLoop) {
        if self.pump() == Flow::Close {
            event_loop.exit();
        }
        self.view.proxy_wake_up();
        self.report_pointer();
    }

    fn suspended(&mut self, _event_loop: &dyn ActiveEventLoop) {
        self.view.suspended();
    }
}
