//! Microphone capture through winmm. Windows converts whatever the device records to 16 kHz mono for us, so no
//! resampler is needed.

use std::{
    ptr,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{channel, Receiver, Sender},
        Arc,
    },
    thread,
    time::{Duration, Instant},
};

use windows_sys::Win32::{
    Foundation::CloseHandle,
    Media::Audio::*,
    System::Threading::{CreateEventW, WaitForSingleObject},
};

use crate::engine::Audio;

const RATE: u32 = 16_000;
/// 40 ms, the recognizer's frame.
const BUF_SAMPLES: usize = 640;
/// 640 ms in flight; the capture thread only copies, so it never falls this far behind.
const BUFS: usize = 16;
/// No audio for this long: the device is gone.
const STALL: Duration = Duration::from_secs(2);

/// One recording; audio arrives on the receiver until [`Recording::stop`], or until the microphone goes away.
pub struct Recording(Arc<AtomicBool>);

impl Recording {
    pub fn start() -> std::io::Result<(Recording, Receiver<Audio>)> {
        let stop = Arc::new(AtomicBool::new(false));
        let (tx, rx) = channel();
        let flag = stop.clone();
        thread::Builder::new().name("capture".into()).spawn(move || {
            #[cfg(feature = "test-audio")]
            if let Ok(path) = std::env::var("WISP_TEST_WAV") {
                return play(&path, &flag, &tx);
            }
            if let Err(e) = capture(&flag, &tx) {
                let _ = tx.send(Err(e));
            }
        })?;
        Ok((Recording(stop), rx))
    }

    pub fn stop(&self) {
        self.0.store(true, Ordering::Release);
    }
}

fn capture(stop: &AtomicBool, tx: &Sender<Audio>) -> Result<(), String> {
    let format = WAVEFORMATEX { wFormatTag: WAVE_FORMAT_PCM as u16, nChannels: 1, nSamplesPerSec: RATE, nAvgBytesPerSec: RATE * 2, nBlockAlign: 2, wBitsPerSample: 16, cbSize: 0 };
    const HDR: u32 = size_of::<WAVEHDR>() as u32;
    // SAFETY: the headers and sample buffers are heap blocks that are neither moved nor resized while the device has
    // them: it gives them all back in waveInReset, before they are unprepared and dropped. Samples are read only from
    // headers the driver has marked done.
    unsafe {
        let event = CreateEventW(ptr::null(), 0, 0, ptr::null());
        if event.is_null() {
            return Err("Cannot start recording (no event).".into());
        }
        let mut dev: HWAVEIN = ptr::null_mut();
        let r = waveInOpen(&mut dev, WAVE_MAPPER, &format, event as usize, 0, CALLBACK_EVENT);
        if r != 0 {
            CloseHandle(event);
            return Err(if waveInGetNumDevs() == 0 { "No microphone found.".into() } else { format!("Cannot open the microphone (error {r}).") });
        }
        let mut data = vec![0i16; BUFS * BUF_SAMPLES];
        let base = data.as_mut_ptr();
        let mut hdrs: Vec<WAVEHDR> = (0..BUFS)
            .map(|i| WAVEHDR { lpData: base.add(i * BUF_SAMPLES).cast(), dwBufferLength: (BUF_SAMPLES * 2) as u32, ..std::mem::zeroed() })
            .collect();
        let hdr = hdrs.as_mut_ptr();
        let mut r = 0;
        for i in 0..BUFS {
            r |= waveInPrepareHeader(dev, hdr.add(i), HDR);
            r |= waveInAddBuffer(dev, hdr.add(i), HDR);
        }
        r |= waveInStart(dev);

        let is_done = |i: usize| ptr::read_volatile(ptr::addr_of!((*hdr.add(i)).dwFlags)) & WHDR_DONE != 0;
        let send = |i: usize| {
            let n = (*hdr.add(i)).dwBytesRecorded as usize / 2;
            let s = std::slice::from_raw_parts(base.add(i * BUF_SAMPLES), n.min(BUF_SAMPLES));
            n == 0 || tx.send(Ok((Instant::now(), s.iter().map(|x| f32::from(*x) / 32768.0).collect()))).is_ok()
        };
        let mut next = 0; // buffers come back in the order they were added
        let mut last = Instant::now();
        while r == 0 && !stop.load(Ordering::Acquire) && last.elapsed() < STALL {
            WaitForSingleObject(event, 20);
            while r == 0 && is_done(next) {
                if !send(next) {
                    stop.store(true, Ordering::Release); // the recognizer gave up
                    break;
                }
                r = waveInAddBuffer(dev, hdr.add(next), HDR);
                next = (next + 1) % BUFS;
                last = Instant::now();
            }
        }
        // gives every buffer back; those holding the last audio are sent, oldest first
        waveInReset(dev);
        for i in 0..BUFS {
            let i = (next + i) % BUFS;
            if r == 0 && is_done(i) {
                send(i);
            }
            waveInUnprepareHeader(dev, hdr.add(i), HDR);
        }
        waveInClose(dev);
        CloseHandle(event);
        if r != 0 {
            return Err(format!("The microphone stopped working (error {r})."));
        }
    }
    Ok(())
}

/// The file at the pace of a microphone, then silence until stopped.
#[cfg(feature = "test-audio")]
fn play(path: &str, stop: &AtomicBool, tx: &Sender<Audio>) {
    let audio = match crate::wav::read(path) {
        Ok(a) => a,
        Err(e) => {
            let _ = tx.send(Err(e));
            return;
        }
    };
    let t0 = Instant::now();
    for i in 0.. {
        thread::sleep(Duration::from_millis(40 * (i as u64 + 1)).saturating_sub(t0.elapsed()));
        if stop.load(Ordering::Acquire) {
            return;
        }
        let at = (i * BUF_SAMPLES).min(audio.len());
        let mut c = audio[at..(at + BUF_SAMPLES).min(audio.len())].to_vec();
        c.resize(BUF_SAMPLES, 0.0);
        if tx.send(Ok((Instant::now(), c))).is_err() {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Opens the real microphone for half a second and only counts samples: `cargo test -- --ignored`.
    #[test]
    #[ignore = "uses the microphone"]
    fn microphone() {
        let (rec, rx) = Recording::start().unwrap();
        thread::sleep(Duration::from_millis(1000));
        rec.stop();
        let n: usize = rx.iter().map(|c| c.unwrap().1.len()).sum();
        println!("{n} samples");
        assert!((8_000..=17_000).contains(&n));
    }
}
