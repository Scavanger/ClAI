//! The preview window, in which the user can watch the model.
//!
//! Some systems only allow windows on the main thread of a program. [`run`] therefore keeps
//! this thread for the window and does everything else on another one. Without a request to
//! open the window it does not touch the display, so programs also work without one.

mod icon;
mod objects;
mod orbit;
mod screen;
mod viewer;
mod window;

use clai_scene::Scene;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use window::Window;
use winit::application::ApplicationHandler;
use winit::event::{StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::window::WindowId;

/// How long opening the window may take.
const PATIENCE: Duration = Duration::from_secs(15);

#[derive(Clone, Debug)]
pub struct Options {
    pub title: String,
    /// Whether the window gets the keyboard when it opens.
    pub takes_focus: bool,
}

type Answer = Sender<Result<(), String>>;

enum Request {
    Open(Scene, Answer),
    Show(Scene),
    Report(String),
    Close,
    /// The rest of the program has ended.
    Quit,
}

#[derive(Default)]
struct Shared {
    /// Wakes the main thread while it waits for events of the window.
    proxy: Mutex<Option<EventLoopProxy<()>>>,
    is_open: AtomicBool,
    /// Why the window was closed if the user did not do it.
    failure: Mutex<Option<String>>,
}

/// Controls the window from other threads.
#[derive(Clone)]
pub struct Preview {
    requests: Sender<Request>,
    shared: Arc<Shared>,
}

impl Preview {
    /// Opens the window with a scene, or shows the scene in the open window. Returns when the
    /// window exists. Without a display or graphics adapter this is an error.
    pub fn open(&self, scene: &Scene) -> Result<(), String> {
        let (answer, result) = channel();
        self.send(Request::Open(scene.clone(), answer));
        let result = result.recv_timeout(PATIENCE);
        result.unwrap_or_else(|_| Err("the window did not open".to_owned()))
    }

    /// Shows another state of the scene if the window is open.
    pub fn show(&self, scene: &Scene) {
        if self.is_open() {
            self.send(Request::Show(scene.clone()));
        }
    }

    /// Tells the user about a problem, until the next scene is shown.
    pub fn report(&self, problem: &str) {
        if self.is_open() {
            self.send(Request::Report(problem.to_owned()));
        }
    }

    pub fn close(&self) {
        self.send(Request::Close);
    }

    /// Whether there is a window. The user may close it at any time.
    pub fn is_open(&self) -> bool {
        self.shared.is_open.load(Ordering::Acquire)
    }

    /// Why the window has closed itself. `None` while it is open or if somebody closed it.
    pub fn failure(&self) -> Option<String> {
        self.shared.failure().clone()
    }

    fn send(&self, request: Request) {
        // Nobody listens any more after a crash of the window, and nothing depends on it
        let _ = self.requests.send(request);
        if let Some(proxy) = &*self.shared.proxy() {
            let _ = proxy.send_event(());
        }
    }
}

impl Shared {
    fn proxy(&self) -> std::sync::MutexGuard<'_, Option<EventLoopProxy<()>>> {
        self.proxy.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn failure(&self) -> std::sync::MutexGuard<'_, Option<String>> {
        self.failure.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Does the work on another thread and shows the window on this one, which has to be the main
/// thread. Returns when the work is done.
pub fn run<T: Send>(options: &Options, work: impl FnOnce(Preview) -> T + Send) -> T {
    /// Also ends the window if the work panics.
    struct Ending(Preview);
    impl Drop for Ending {
        fn drop(&mut self) {
            self.0.send(Request::Quit);
        }
    }

    let (requests, receiver) = channel();
    let preview = Preview {
        requests,
        shared: Arc::default(),
    };
    let host = Host {
        options,
        requests: receiver,
        shared: preview.shared.clone(),
    };
    std::thread::scope(|scope| {
        let worker = scope.spawn(move || {
            let ending = Ending(preview.clone());
            let result = work(preview);
            drop(ending);
            result
        });
        host.run();
        match worker.join() {
            Ok(result) => result,
            Err(panic) => std::panic::resume_unwind(panic),
        }
    })
}

/// The side of the main thread.
struct Host<'a> {
    options: &'a Options,
    requests: Receiver<Request>,
    shared: Arc<Shared>,
}

impl Host<'_> {
    fn run(self) {
        let mut problem: Option<String> = None;
        while let Ok(request) = self.requests.recv() {
            let (scene, answer) = match request {
                Request::Open(scene, answer) => (scene, answer),
                Request::Show(_) | Request::Report(_) | Request::Close => continue,
                Request::Quit => return,
            };
            if let Some(problem) = &problem {
                let _ = answer.send(Err(problem.clone()));
                continue;
            }
            // Can only be created once in a program
            let event_loop = match EventLoop::builder().build() {
                Ok(event_loop) => event_loop,
                Err(error) => {
                    let message = format!("there is no display for a window: {error}");
                    let _ = answer.send(Err(message.clone()));
                    problem = Some(message);
                    continue;
                }
            };
            *self.shared.proxy() = Some(event_loop.create_proxy());
            let mut app = App {
                host: &self,
                window: None,
                first: Some(Request::Open(scene, answer)),
                is_done: false,
            };
            let result = event_loop.run_app(&mut app);
            let is_done = app.is_done;
            drop(app);
            *self.shared.proxy() = None;
            if is_done {
                return;
            }
            let reason = result.err().map_or(String::new(), |e| format!(": {e}"));
            problem = Some(format!("the connection to the display has ended{reason}"));
        }
    }
}

struct App<'a> {
    host: &'a Host<'a>,
    window: Option<Window>,
    /// The request that started the event loop.
    first: Option<Request>,
    is_done: bool,
}

impl App<'_> {
    fn handle_requests(&mut self, event_loop: &ActiveEventLoop) {
        while let Some(request) = self
            .first
            .take()
            .or_else(|| self.host.requests.try_recv().ok())
        {
            match request {
                Request::Open(scene, answer) => {
                    let result = self.open(event_loop, scene);
                    let _ = answer.send(result);
                }
                Request::Show(scene) => {
                    if let Some(window) = &mut self.window {
                        window.show(scene);
                    }
                }
                Request::Report(problem) => {
                    if let Some(window) = &mut self.window {
                        window.report(problem);
                    }
                }
                Request::Close => self.close(),
                Request::Quit => {
                    self.close();
                    self.is_done = true;
                    event_loop.exit();
                    return;
                }
            }
        }
    }

    fn open(&mut self, event_loop: &ActiveEventLoop, scene: Scene) -> Result<(), String> {
        if let Some(window) = &mut self.window {
            window.show(scene);
            window.raise();
            return Ok(());
        }
        let Options { title, takes_focus } = self.host.options;
        self.window = Some(Window::open(event_loop, title, *takes_focus, scene)?);
        *self.host.shared.failure() = None;
        self.host.shared.is_open.store(true, Ordering::Release);
        Ok(())
    }

    fn close(&mut self) {
        self.host.shared.is_open.store(false, Ordering::Release);
        self.window = None;
    }
}

impl Drop for App<'_> {
    fn drop(&mut self) {
        self.close();
    }
}

impl ApplicationHandler for App<'_> {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        self.handle_requests(event_loop);
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, (): ()) {
        self.handle_requests(event_loop);
    }

    fn new_events(&mut self, _: &ActiveEventLoop, cause: StartCause) {
        if let (StartCause::ResumeTimeReached { .. }, Some(window)) = (cause, &self.window) {
            window.request_redraw();
        }
    }

    fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        if event == WindowEvent::CloseRequested {
            self.close();
        } else if let Some(window) = &mut self.window
            && let Err(message) = window.handle(&event)
        {
            // The rest of the program does not need the window
            eprintln!("the preview window was closed: {message}");
            *self.host.shared.failure() = Some(message);
            self.close();
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let next = self.window.as_ref().and_then(|window| window.next_frame);
        event_loop.set_control_flow(next.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
    }
}
