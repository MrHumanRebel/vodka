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

    #[cfg(all(target_arch = "x86_64", target_env = "msvc"))]
    #[test]
    fn runtime_arch_matches_host_features() {
        unsafe extern "C" {
            fn opus_select_arch() -> c_int;
        }
        // SAFETY: the reference CPU probe takes no arguments or decoder state.
        let arch = unsafe { opus_select_arch() };
        let sse41 = is_x86_feature_detected!("sse4.1");
        assert_eq!(arch >= 3, sse41);
        assert_eq!(
            arch == 4,
            sse41 && is_x86_feature_detected!("avx2") && is_x86_feature_detected!("fma")
        );
    }

    // Encode once outside the timer. Use the actual reference encoder so the
    // corpus exercises entropy decoding, prediction and the synthesis filters.
    fn packets(channels: usize) -> Vec<Vec<u8>> {
        unsafe extern "C" {
            fn opus_encoder_create(
                rate: c_int,
                channels: c_int,
                application: c_int,
                error: *mut c_int,
            ) -> *mut c_void;
            fn opus_encoder_ctl(st: *mut c_void, request: c_int, ...) -> c_int;
            fn opus_encode(
                st: *mut c_void,
                pcm: *const i16,
                frames: c_int,
                data: *mut u8,
                len: c_int,
            ) -> c_int;
            fn opus_encoder_destroy(st: *mut c_void);
        }
        let mut error = 0;
        // OPUS_APPLICATION_VOIP (SILK) or RESTRICTED_LOWDELAY (CELT).
        let (application, bitrate) = if channels == 1 {
            (2048, 12000)
        } else {
            (2051, 96000)
        };
        // SAFETY: supported arguments, writable status and a live encoder until destroy.
        let st = unsafe { opus_encoder_create(48000, channels as i32, application, &mut error) };
        assert!(!st.is_null() && error == 0);
        // SAFETY: OPUS_SET_BITRATE_REQUEST takes one int.
        assert_eq!(unsafe { opus_encoder_ctl(st, 4002, bitrate) }, 0);
        let mut corpus = Vec::new();
        let mut seed = 17_u32;
        for frame in 0..100 {
            let mut packet = vec![0; 1500];
            let mut samples = vec![0i16; channels * 960];
            for (i, v) in samples.iter_mut().enumerate() {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                let t = (frame * 960 + i / channels) as f64;
                let tone = (t * (0.023 + (i % channels) as f64 * 0.012)).sin();
                *v = (tone * 12000.0) as i16 + ((seed as i32 >> 16) / 16) as i16;
            }
            // SAFETY: 960 interleaved frames and the advertised packet capacity.
            let len = unsafe {
                opus_encode(
                    st,
                    samples.as_ptr(),
                    960,
                    packet.as_mut_ptr(),
                    packet.len() as i32,
                )
            };
            assert!(len > 0);
            packet.truncate(len as usize);
            let config = packet[0] >> 3;
            assert!(
                if channels == 1 {
                    config < 12
                } else {
                    config >= 16
                },
                "config {config}"
            );
            corpus.push(packet);
        }
        // SAFETY: the encoder is no longer used.
        unsafe { opus_encoder_destroy(st) };
        corpus
    }

    #[test]
    fn corrupt_and_truncated_packets_respect_output_bounds() {
        let mut decoder = Decoder::new(48000, 2).unwrap();
        let mut pcm = [0.0; 1922];
        for mut packet in packets(2)
            .into_iter()
            .take(8)
            .chain(packets(1).into_iter().take(8))
        {
            for i in 0..packet.len() {
                packet[i] ^= 0xff;
                pcm[1920..].fill(17.0);
                if let Ok(n) = decoder.decode(&packet[..=i], 960, &mut pcm) {
                    assert!(n <= 960 && pcm[..2 * n].iter().all(|x| x.is_finite()));
                }
                assert_eq!(pcm[1920..], [17.0; 2]);
                packet[i] ^= 0xff;
            }
        }
    }

    #[test]
    #[ignore = "offline release benchmark, run with --ignored --nocapture"]
    fn decode_benchmark() {
        for channels in [1, 2] {
            let corpus = packets(channels);
            let mut decoder = Decoder::new(48000, channels).unwrap();
            let mut pcm = vec![0.0; channels * 960];
            let mut digest = 0xcbf29ce484222325_u64;
            let mut reference = Vec::new();
            for packet in &corpus {
                assert_eq!(decoder.decode(packet, 960, &mut pcm), Ok(960));
                reference.extend_from_slice(&pcm);
                for sample in &pcm {
                    digest = (digest ^ u64::from(sample.to_bits())).wrapping_mul(0x100000001b3);
                }
            }
            assert!(reference.iter().any(|v| v.abs() > 0.01));
            decoder.reset_state().unwrap();
            for (packet, expected) in corpus.iter().zip(reference.chunks_exact(pcm.len())) {
                assert_eq!(decoder.decode(packet, 960, &mut pcm), Ok(960));
                assert_eq!(pcm, expected);
            }
            let start = std::time::Instant::now();
            for _ in 0..50 {
                decoder.reset_state().unwrap();
                for packet in &corpus {
                    assert_eq!(decoder.decode(packet, 960, &mut pcm), Ok(960));
                    std::hint::black_box(&pcm);
                }
            }
            eprintln!(
                "{channels}ch: 5000 packets in {:?}, PCM {digest:016x}",
                start.elapsed()
            );
        }
    }
}
