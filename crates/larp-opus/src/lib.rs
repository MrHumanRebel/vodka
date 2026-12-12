//! The reference Opus decoder (libopus 1.5.2, Xiph.Org, BSD-3-Clause), built from its source folder by `build.rs`,
//! behind a small safe type with the calls `larp_hle`'s audio decoder makes: made for a rate and a channel count,
//! a packet decoded into interleaved 32-bit floats, its state reset.

use std::ffi::{c_int, c_uchar, c_void};

#[allow(non_camel_case_types)]
type opus_int32 = i32;

unsafe extern "C" {
    fn opus_decoder_create(fs: opus_int32, channels: c_int, error: *mut c_int) -> *mut c_void;
    fn opus_decode_float(
        st: *mut c_void,
        data: *const c_uchar,
        len: opus_int32,
        pcm: *mut f32,
        frame_size: c_int,
        decode_fec: c_int,
    ) -> c_int;
    fn opus_decoder_ctl(st: *mut c_void, request: c_int, ...) -> c_int;
    fn opus_decoder_destroy(st: *mut c_void);
}

/// `OPUS_RESET_STATE`.
const RESET_STATE: c_int = 4028;

/// A libopus error code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Error(pub i32);

/// One stream's decoder.
pub struct Decoder {
    st: *mut c_void,
    channels: usize,
}

// SAFETY: a libopus decoder has no thread affinity; it is used by one thread at a time (`&mut self`).
unsafe impl Send for Decoder {}

impl Decoder {
    /// A decoder of `channels` (1 or 2) at `rate` (8, 12, 16, 24 or 48 kHz).
    pub fn new(rate: u32, channels: usize) -> Result<Decoder, Error> {
        let mut error = 0;
        // SAFETY: plain arguments and a place for the error.
        let st = unsafe { opus_decoder_create(rate as opus_int32, channels as c_int, &mut error) };
        if st.is_null() || error != 0 {
            if !st.is_null() {
                // SAFETY: the decoder just made.
                unsafe { opus_decoder_destroy(st) };
            }
            return Err(Error(error));
        }
        Ok(Decoder { st, channels })
    }

    pub fn channels(&self) -> usize {
        self.channels
    }

    /// Decodes `packet` into `pcm` (interleaved, room for `max_frames` frames of every channel): the frames
    /// decoded per channel.
    pub fn decode(&mut self, packet: &[u8], max_frames: usize, pcm: &mut [f32]) -> Result<usize, Error> {
        let frames = max_frames.min(pcm.len() / self.channels.max(1));
        // SAFETY: a live decoder; the packet and the output hold what is passed.
        let n = unsafe {
            opus_decode_float(self.st, packet.as_ptr(), packet.len() as opus_int32, pcm.as_mut_ptr(), frames as c_int, 0)
        };
        if n < 0 { Err(Error(n)) } else { Ok(n as usize) }
    }

    /// Back to the state of a decoder just made.
    pub fn reset_state(&mut self) -> Result<(), Error> {
        // SAFETY: a live decoder and a request without arguments.
        let r = unsafe { opus_decoder_ctl(self.st, RESET_STATE) };
        if r < 0 { Err(Error(r)) } else { Ok(()) }
    }
}

impl Drop for Decoder {
    fn drop(&mut self) {
        // SAFETY: the decoder this owns.
        unsafe { opus_decoder_destroy(self.st) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `OPUS_BAD_ARG`, `OPUS_BUFFER_TOO_SMALL`, `OPUS_INVALID_PACKET`.
    const BAD_ARG: Error = Error(-1);
    const BUFFER_TOO_SMALL: Error = Error(-2);
    const INVALID_PACKET: Error = Error(-4);

    #[test]
    fn decoders_are_made_for_opus_rates_and_one_or_two_channels() {
        for rate in [8_000, 12_000, 16_000, 24_000, 48_000] {
            for channels in [1, 2] {
                assert_eq!(
                    Decoder::new(rate, channels).map(|d| d.channels()),
                    Ok(channels)
                );
            }
        }
        for (rate, channels) in [(44_100, 2), (0, 1), (48_000, 0), (48_000, 3)] {
            assert_eq!(
                Decoder::new(rate, channels).err(),
                Some(BAD_ARG),
                "{rate} Hz, {channels}"
            );
        }
    }

    #[test]
    fn packets_decode_to_their_frames_or_an_error() {
        // A table-of-contents byte alone: one empty 20 ms CELT fullband stereo frame, which is silence.
        let silence = [0xfc];
        for (rate, frames) in [(48_000, 960), (16_000, 320)] {
            let mut d = Decoder::new(rate, 2).unwrap();
            let mut pcm = vec![1.0f32; 2 * 960 + 2];
            assert_eq!(d.decode(&silence, 960, &mut pcm), Ok(frames));
            assert!(pcm[..2 * frames].iter().all(|&s| s == 0.0));
            // No more than the frames decoded is written.
            assert!(pcm[2 * frames..].iter().all(|&s| s == 1.0));
            // Room for fewer frames than the packet holds, by the count or by the output's length.
            assert_eq!(
                d.decode(&silence, frames - 1, &mut pcm),
                Err(BUFFER_TOO_SMALL)
            );
            assert_eq!(
                d.decode(&silence, 960, &mut pcm[..2 * frames - 1]),
                Err(BUFFER_TOO_SMALL)
            );
            assert_eq!(d.decode(&silence, 960, &mut []), Err(BAD_ARG));
            // Code 3 (a frame count follows) without its count, then with a count of zero.
            assert_eq!(d.decode(&[0xff], 960, &mut pcm), Err(INVALID_PACKET));
            assert_eq!(d.decode(&[0xff, 0x00], 960, &mut pcm), Err(INVALID_PACKET));
            assert_eq!(d.reset_state(), Ok(()));
            pcm.fill(1.0);
            assert_eq!(d.decode(&silence, 960, &mut pcm), Ok(frames));
            assert!(pcm[..2 * frames].iter().all(|&s| s == 0.0));
        }
    }
}
