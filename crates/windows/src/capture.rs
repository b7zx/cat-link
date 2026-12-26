//! Takes pictures of one window or a whole screen and hands them on at a steady pace.

use crate::{
    graphics::{Graphics, describe},
    native::Window,
};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::Relaxed},
        mpsc::{self, Receiver, RecvTimeoutError, SyncSender},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use windows::{
    Foundation::{TimeSpan, TypedEventHandler},
    Graphics::{
        Capture::{
            Direct3D11CaptureFrame, Direct3D11CaptureFramePool, GraphicsCaptureAccess, GraphicsCaptureAccessKind, GraphicsCaptureItem,
            GraphicsCaptureSession,
        },
        DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat},
        SizeInt32,
    },
    Win32::{
        Graphics::{
            Direct3D11::ID3D11Texture2D,
            Dxgi::{DXGI_ERROR_DEVICE_HUNG, DXGI_ERROR_DEVICE_REMOVED, DXGI_ERROR_DEVICE_RESET, IDXGIDevice},
        },
        Media::{timeBeginPeriod, timeEndPeriod},
        System::WinRT::{
            Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess},
            Graphics::Capture::IGraphicsCaptureItemInterop,
            RO_INIT_MULTITHREADED, RoInitialize,
        },
    },
    core::{Error, Interface, Result, factory},
};

/// Darker than this counts as black.
const FAINT: u8 = 32;
/// A still picture is sent again this often, so the friend's copy gets sharp.
const REPEAT: Duration = Duration::from_millis(200);
const FORMAT: DirectXPixelFormat = DirectXPixelFormat::B8G8R8A8UIntNormalized;
const BUFFERS: i32 = 3;

#[derive(Debug, PartialEq)]
pub enum Report {
    /// The size of what's captured, before shrinking.
    Size(u32, u32),
    /// Only black comes out, or no longer.
    Dark(bool),
    /// Pictures a second that came from Windows and that were sent on, and how bright they are on average.
    Rate {
        new: u32,
        sent: u32,
        busy: u32,
        average: u8,
    },
    Failed(String),
    Log(String),
}

#[derive(Clone, Copy)]
pub struct What {
    pub window: Window,
    pub whole: bool,
    pub lines: u32,
    pub fps: u32,
}

/// The size that gets sent for a window of this size.
pub fn fit((width, height): (u32, u32), lines: u32) -> (u32, u32) {
    crate::graphics::fit(width, height, lines)
}

pub struct Capture {
    stop: Arc<AtomicBool>,
    sending: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Capture {
    /// `take` gets width, height, a time in microseconds and the picture in NV12. It says false if it has no use for it now.
    pub fn start(
        what: What,
        take: impl FnMut(u32, u32, f64, &[u8]) -> bool + Send + 'static,
        report: impl Fn(Report) + Send + 'static,
    ) -> Self {
        let (stop, sending) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
        let worker = Worker { what, take, report, stop: stop.clone(), sending: sending.clone(), began: Instant::now() };
        let thread = thread::Builder::new().name("capture".into()).spawn(move || worker.run()).ok();
        Self { stop, sending, thread }
    }

    /// Nothing leaves before a friend is let in.
    pub fn send(&self, on: bool) {
        self.sending.store(on, Relaxed);
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        self.stop.store(true, Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Windows' own capture of a window or a screen.
struct Source {
    device: IDirect3DDevice,
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    border: String,
}

impl Source {
    fn open(what: What, graphics: &Graphics, bell: SyncSender<()>) -> Result<Self> {
        // SAFETY: plain calls with valid objects.
        let (device, item) = unsafe {
            let device: IDirect3DDevice = CreateDirect3D11DeviceFromDXGIDevice(&graphics.device.cast::<IDXGIDevice>()?)?.cast()?;
            let maker = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
            let item: GraphicsCaptureItem =
                if what.whole { maker.CreateForMonitor(what.window.monitor())? } else { maker.CreateForWindow(what.window.raw())? };
            (device, item)
        };
        let size = item.Size()?;
        let size = SizeInt32 { Width: size.Width.max(1), Height: size.Height.max(1) };
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&device, FORMAT, BUFFERS, size)?;
        pool.FrameArrived(&TypedEventHandler::new(move |_, _| {
            // Full means it already rings.
            let _ = bell.try_send(());
            Ok(())
        }))?;
        let session = pool.CreateCaptureSession(&item)?;
        // These depend on the Windows version, and capturing works without them. The friend has a pointer of their own.
        let _ = session.SetIsCursorCaptureEnabled(false);
        let _ = session.SetMinUpdateInterval(TimeSpan { duration: 40_000 });
        let border = match GraphicsCaptureAccess::RequestAccessAsync(GraphicsCaptureAccessKind::Borderless).and_then(|r| r.join()) {
            Ok(answer) => {
                session.SetIsBorderRequired(false).map_or_else(|e| format!("stays, {e}"), |()| format!("asked to go, answer {}", answer.0))
            }
            Err(e) => format!("stays, {e}"),
        };
        session.StartCapture()?;
        Ok(Self { device, pool, session, border })
    }

    /// The newest picture, if there's one.
    fn next(&self) -> Option<Direct3D11CaptureFrame> {
        let mut newest: Option<Direct3D11CaptureFrame> = None;
        while let Ok(frame) = self.pool.TryGetNextFrame() {
            if let Some(old) = newest.replace(frame) {
                let _ = old.Close();
            }
        }
        newest
    }
}

impl Drop for Source {
    fn drop(&mut self) {
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}

struct Worker<T, R> {
    what: What,
    take: T,
    report: R,
    stop: Arc<AtomicBool>,
    sending: Arc<AtomicBool>,
    began: Instant,
}

impl<T: FnMut(u32, u32, f64, &[u8]) -> bool, R: Fn(Report)> Worker<T, R> {
    fn run(mut self) {
        // SAFETY: undone at the end. WinRT stays for this thread, which ends here.
        unsafe {
            let _ = RoInitialize(RO_INIT_MULTITHREADED);
            timeBeginPeriod(1);
        }
        let mut tries = 0;
        while !self.stop.load(Relaxed) {
            let Err(e) = self.work() else { break };
            let lost = [DXGI_ERROR_DEVICE_REMOVED, DXGI_ERROR_DEVICE_RESET, DXGI_ERROR_DEVICE_HUNG].contains(&e.code());
            tries += 1;
            if !lost || tries > 5 {
                (self.report)(Report::Failed(e.to_string()));
                break;
            }
            self.log(format!("capture: the graphics card started over ({e})"));
            thread::sleep(Duration::from_millis(300));
        }
        // SAFETY: as above.
        unsafe { timeEndPeriod(1) };
    }

    fn log(&self, text: String) {
        (self.report)(Report::Log(text));
    }

    /// Runs until it's told to stop, or until the window moved to another screen and everything has to start over.
    fn work(&mut self) -> Result<()> {
        let mut graphics = Graphics::new()?;
        let (bell, arrived): (_, Receiver<()>) = mpsc::sync_channel(1);
        let source = Source::open(self.what, &graphics, bell)?;
        self.log(format!("capture: started, Windows' yellow frame {}", source.border));
        let beat = Duration::from_secs(1) / self.what.fps.max(1);
        let (mut have, mut fresh, mut planes) = (false, false, Vec::new());
        let (mut due, mut shown, mut second) = (Instant::now(), None::<Instant>, Instant::now());
        let (mut new, mut sent, mut busy, mut average, mut most) = (0, 0, 0, 0, 0);
        let (mut dark_since, mut said_dark) = (None::<Instant>, false);
        let opened = Instant::now();
        while !self.stop.load(Relaxed) {
            let sending = self.sending.load(Relaxed);
            let wait = if have && sending && fresh { due.saturating_duration_since(Instant::now()) } else { REPEAT / 4 };
            if !wait.is_zero()
                && let Err(RecvTimeoutError::Disconnected) = arrived.recv_timeout(wait)
            {
                return Ok(());
            }
            if let Some(frame) = source.next() {
                let size = frame.ContentSize()?;
                // SAFETY: the surface of a frame always has a texture behind it.
                let texture: ID3D11Texture2D = unsafe { frame.Surface()?.cast::<IDirect3DDxgiInterfaceAccess>()?.GetInterface()? };
                let shape = describe(&texture);
                let real = (size.Width.max(1) as u32, size.Height.max(1) as u32);
                if real != (shape.Width, shape.Height) {
                    // The window changed its size, so the next picture gets a room that fits.
                    let _ = frame.Close();
                    source.pool.Recreate(&source.device, FORMAT, BUFFERS, size_of(real))?;
                    continue;
                }
                if graphics.source() != real {
                    graphics.shape(real, self.what.lines)?;
                    let (w, h) = graphics.size();
                    self.log(format!("capture: {}x{}, sending {w}x{h}, {}", real.0, real.1, graphics.about()));
                    (self.report)(Report::Size(real.0, real.1));
                }
                graphics.take(&texture);
                let _ = frame.Close();
                new += 1;
                (have, fresh) = (true, true);
            }
            let now = Instant::now();
            if have && sending {
                let again = shown.is_none_or(|t| now - t >= REPEAT);
                if if fresh { now + Duration::from_millis(2) >= due } else { again } {
                    if fresh || shown.is_none() {
                        graphics.write(&mut planes)?;
                    }
                    let (w, h) = graphics.size();
                    if (self.take)(w, h, self.began.elapsed().as_micros() as f64, &planes) {
                        sent += 1;
                    } else {
                        busy += 1;
                    }
                    fresh = false;
                    shown = Some(now);
                    // Keeps the beat, but doesn't rush to catch up after a pause.
                    due = (due + beat).max(now + beat / 4);
                }
            } else if !sending {
                shown = None;
            }
            if now - second >= Duration::from_secs(1) {
                second = now;
                if sending && have {
                    (average, most) = brightness(&planes, graphics.size());
                    (self.report)(Report::Rate { new, sent, busy, average });
                    if most > FAINT {
                        dark_since = None;
                    }
                    let since = if most > FAINT { now } else { *dark_since.get_or_insert(now) };
                    let dark = now - since > Duration::from_millis(3500);
                    if dark != said_dark {
                        said_dark = dark;
                        (self.report)(Report::Dark(dark));
                    }
                }
                (new, sent, busy) = (0, 0, 0);
                if !have && !self.what.window.minimized() && opened.elapsed() > Duration::from_secs(4) {
                    return Err(Error::new(windows::Win32::Foundation::E_FAIL, "Windows gave no picture for this window"));
                }
            }
        }
        let _ = (average, most);
        Ok(())
    }
}

fn size_of((width, height): (u32, u32)) -> SizeInt32 {
    SizeInt32 { Width: width as i32, Height: height as i32 }
}

/// Average and highest brightness of a few points.
fn brightness(planes: &[u8], (w, h): (u32, u32)) -> (u8, u8) {
    let points = (0..18u32).flat_map(|y| (0..32u32).map(move |x| (((2 * y + 1) * h / 36) * w + (2 * x + 1) * w / 64) as usize));
    let lights: Vec<u8> = points.filter_map(|at| planes.get(at).copied()).collect();
    let sum: u32 = lights.iter().map(|l| u32::from(*l)).sum();
    ((sum / lights.len().max(1) as u32) as u8, lights.into_iter().max().unwrap_or(0))
}
