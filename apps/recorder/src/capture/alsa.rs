// SPDX-License-Identifier: MIT
//! The system's default capture PCM, routed through PipeWire on AzulejoOS.

use std::{
    ffi::{c_char, c_int, c_long, c_uint, c_ulong, c_void},
    io,
    ptr::{self, NonNull},
};

use libloading::Library;

use super::{CHANNELS, FRAME_BYTES, SAMPLE_RATE};

// Stable values from ALSA's pcm.h.
const STREAM_CAPTURE: c_int = 1;
const NONBLOCK: c_int = 1;
const FORMAT_S16_LE: c_int = 2;
const ACCESS_RW_INTERLEAVED: c_int = 3;

type Open = unsafe extern "C" fn(*mut *mut c_void, *const c_char, c_int, c_int) -> c_int;
type Params =
    unsafe extern "C" fn(*mut c_void, c_int, c_int, c_uint, c_uint, c_int, c_uint) -> c_int;
type Read = unsafe extern "C" fn(*mut c_void, *mut c_void, c_ulong) -> c_long;
type PcmOp = unsafe extern "C" fn(*mut c_void) -> c_int;

pub(super) struct Input {
    pcm: NonNull<c_void>,
    read: Read,
    prepare: PcmOp,
    start: PcmOp,
    close: PcmOp,
    _library: Library,
}

impl Input {
    pub fn open() -> io::Result<Self> {
        // The installed ALSA library supplies the typed PCM ABI. Keep it loaded
        // until the handle and all of its function pointers are finished.
        unsafe {
            let library = Library::new("libasound.so.2").map_err(io::Error::other)?;
            let open = *library
                .get::<Open>(b"snd_pcm_open")
                .map_err(io::Error::other)?;
            let params = *library
                .get::<Params>(b"snd_pcm_set_params")
                .map_err(io::Error::other)?;
            let read = *library
                .get::<Read>(b"snd_pcm_readi")
                .map_err(io::Error::other)?;
            let prepare = *library
                .get::<PcmOp>(b"snd_pcm_prepare")
                .map_err(io::Error::other)?;
            let start = *library
                .get::<PcmOp>(b"snd_pcm_start")
                .map_err(io::Error::other)?;
            let close = *library
                .get::<PcmOp>(b"snd_pcm_close")
                .map_err(io::Error::other)?;
            let mut pcm = ptr::null_mut();
            check(open(
                &mut pcm,
                c"default".as_ptr(),
                STREAM_CAPTURE,
                NONBLOCK,
            ))?;
            let pcm = NonNull::new(pcm)
                .ok_or_else(|| io::Error::other("ALSA returned no capture handle"))?;
            let input = Self {
                pcm,
                read,
                prepare,
                start,
                close,
                _library: library,
            };
            check(params(
                pcm.as_ptr(),
                FORMAT_S16_LE,
                ACCESS_RW_INTERLEAVED,
                CHANNELS.into(),
                SAMPLE_RATE,
                1,
                100_000,
            ))?;
            check(start(pcm.as_ptr()))?;
            Ok(input)
        }
    }
}

impl super::Input for Input {
    fn read(&mut self, pcm: &mut [u8]) -> io::Result<usize> {
        let capacity = pcm.len() / FRAME_BYTES;
        // The handle is owned by this worker. The buffer holds the requested
        // number of interleaved frames in the configured format.
        let frames = unsafe {
            (self.read)(
                self.pcm.as_ptr(),
                pcm.as_mut_ptr().cast(),
                capacity as c_ulong,
            )
        };
        if frames >= 0 {
            return Ok(frames as usize * FRAME_BYTES);
        }
        let error = io::Error::from_raw_os_error(-frames as c_int);
        match error.kind() {
            io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted => Ok(0),
            io::ErrorKind::BrokenPipe => {
                // ALSA reports capture overruns as EPIPE.
                check(unsafe { (self.prepare)(self.pcm.as_ptr()) })?;
                check(unsafe { (self.start)(self.pcm.as_ptr()) })?;
                Ok(0)
            }
            _ => Err(error),
        }
    }
}

impl Drop for Input {
    fn drop(&mut self) {
        // Closing the capture handle stops the stream and discards queued audio.
        unsafe { (self.close)(self.pcm.as_ptr()) };
    }
}

fn check(result: c_int) -> io::Result<()> {
    if result < 0 {
        return Err(io::Error::from_raw_os_error(-result));
    }
    Ok(())
}
