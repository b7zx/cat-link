//! The sound of one program and those it started, or of everything but Cat Link.

use std::{
    ffi::c_void,
    ptr, slice,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::Relaxed},
        mpsc::{self, Sender},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{CloseHandle, HANDLE},
        Media::Audio::*,
        System::{
            Com::{COINIT_MULTITHREADED, CoInitializeEx, StructuredStorage::PROPVARIANT},
            Threading::{CreateEventW, WaitForSingleObject},
        },
    },
    core::{HRESULT, IUnknown, Interface, Ref, Result, implement},
};

const RATE: u32 = 48_000;
/// 10 ms in stereo with 16 bits.
const PACKET: usize = RATE as usize / 100 * 4;

pub struct Sound {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Sound {
    /// `send` gets packets of 10 ms, or an empty one for silence.
    pub fn start(process: u32, all_but: bool, send: impl FnMut(&[u8]) + Send + 'static, log: impl Fn(String) + Send + 'static) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let over = stop.clone();
        let thread = thread::Builder::new().name("sound".into()).spawn(move || run(process, all_but, &over, send, log)).ok();
        Self { stop, thread }
    }
}

impl Drop for Sound {
    fn drop(&mut self) {
        self.stop.store(true, Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn run(process: u32, all_but: bool, stop: &AtomicBool, mut send: impl FnMut(&[u8]), log: impl Fn(String)) {
    // SAFETY: stays for this thread, which ends with this function.
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let (mut tries, mut told) = (0, String::new());
    while !stop.load(Relaxed) {
        let began = Instant::now();
        let why = match capture(process, all_but, stop, &mut send, &log) {
            Ok(()) => return,
            Err(e) => format!("sound: stopped, {e}. Starting it again"),
        };
        if why != told {
            log(why.clone());
            told = why;
        }
        tries = if began.elapsed() > Duration::from_secs(30) { 0 } else { tries + 1 };
        let pause = Instant::now();
        while pause.elapsed() < Duration::from_millis(if tries < 5 { 200 } else { 2000 }) && !stop.load(Relaxed) {
            thread::sleep(Duration::from_millis(50));
        }
    }
}

#[implement(IActivateAudioInterfaceCompletionHandler)]
struct Done(Sender<()>);

impl IActivateAudioInterfaceCompletionHandler_Impl for Done_Impl {
    fn ActivateCompleted(&self, _: Ref<IActivateAudioInterfaceAsyncOperation>) -> Result<()> {
        let _ = self.0.send(());
        Ok(())
    }
}

/// A PROPVARIANT with a block of memory in it.
#[repr(C)]
struct Blob {
    kind: u16,
    reserved: [u16; 3],
    size: u32,
    data: *mut c_void,
}
const VT_BLOB: u16 = 65;
const _: () = assert!(size_of::<Blob>() == size_of::<PROPVARIANT>());

fn activate(process: u32, all_but: bool) -> Result<IAudioClient> {
    let mut how = AUDIOCLIENT_ACTIVATION_PARAMS {
        ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
        Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
            ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
                TargetProcessId: process,
                ProcessLoopbackMode: if all_but {
                    PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE
                } else {
                    PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE
                },
            },
        },
    };
    let blob = Blob { kind: VT_BLOB, reserved: [0; 3], size: size_of_val(&how) as u32, data: (&raw mut how).cast() };
    let (done, finished) = mpsc::channel();
    let handler: IActivateAudioInterfaceCompletionHandler = Done(done).into();
    // SAFETY: `blob` has the layout of a PROPVARIANT, and both live until Windows is done or gave up.
    unsafe {
        let operation = ActivateAudioInterfaceAsync(
            VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
            &IAudioClient::IID,
            Some((&raw const blob).cast::<PROPVARIANT>()),
            &handler,
        )?;
        let _ = finished.recv_timeout(Duration::from_secs(3));
        let (mut result, mut made): (HRESULT, Option<IUnknown>) = (HRESULT(0), None);
        operation.GetActivateResult(&mut result, &mut made)?;
        result.ok()?;
        made.ok_or_else(windows::core::Error::empty)?.cast()
    }
}

struct Bell(HANDLE);

impl Drop for Bell {
    fn drop(&mut self) {
        // SAFETY: made by us and closed once.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

fn capture(process: u32, all_but: bool, stop: &AtomicBool, send: &mut impl FnMut(&[u8]), log: &impl Fn(String)) -> Result<()> {
    let client = activate(process, all_but)?;
    let format = WAVEFORMATEX {
        wFormatTag: WAVE_FORMAT_PCM as u16,
        nChannels: 2,
        nSamplesPerSec: RATE,
        nAvgBytesPerSec: RATE * 4,
        nBlockAlign: 4,
        wBitsPerSample: 16,
        cbSize: 0,
    };
    // SAFETY: the bell outlives the client's use of it, and buffers are only read between getting and giving them back.
    unsafe {
        let bell = Bell(CreateEventW(None, false, false, None)?);
        let flags = AUDCLNT_STREAMFLAGS_LOOPBACK | AUDCLNT_STREAMFLAGS_EVENTCALLBACK;
        let convert = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
        client
            .Initialize(AUDCLNT_SHAREMODE_SHARED, flags | convert, 200_000, 0, &format, None)
            .or_else(|_| client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 200_000, 0, &format, None))?;
        client.SetEventHandle(bell.0)?;
        let source: IAudioCaptureClient = client.GetService()?;
        client.Start()?;
        log("sound: started".into());
        let pumped = pump(&source, &bell, stop, send, log);
        let _ = client.Stop();
        pumped
    }
}

unsafe fn pump(
    source: &IAudioCaptureClient,
    bell: &Bell,
    stop: &AtomicBool,
    send: &mut impl FnMut(&[u8]),
    log: &impl Fn(String),
) -> Result<()> {
    let (mut packet, mut silent, mut heard) = (Vec::with_capacity(PACKET), true, false);
    while !stop.load(Relaxed) {
        unsafe {
            WaitForSingleObject(bell.0, 50);
            while source.GetNextPacketSize()? > 0 && !stop.load(Relaxed) {
                let (mut data, mut frames, mut flags) = (ptr::null_mut(), 0, 0);
                source.GetBuffer(&mut data, &mut frames, &mut flags, None, None)?;
                let quiet = flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null();
                let mut left = frames as usize * 4;
                let mut at = 0;
                while left > 0 {
                    let n = left.min(PACKET - packet.len());
                    if quiet {
                        packet.resize(packet.len() + n, 0);
                    } else {
                        packet.extend_from_slice(slice::from_raw_parts(data.add(at), n));
                        silent = false;
                    }
                    (at, left) = (at + n, left - n);
                    if packet.len() == PACKET {
                        if !heard && packet.iter().any(|b| *b != 0) {
                            heard = true;
                            log("sound: playing".into());
                        }
                        send(if silent { &[] } else { &packet });
                        packet.clear();
                        silent = true;
                    }
                }
                source.ReleaseBuffer(frames)?;
            }
        }
    }
    Ok(())
}
