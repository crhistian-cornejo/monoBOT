//! The Android emulator's shared screen (`emulator -share-vid`).
//!
//! The region is named `videmulator` plus the console port (`emulator-5554`
//! is `videmulator5554`). Its first 24 bytes are the header the emulator's
//! `VideoFrameSharer` writes, and the rest is one RGBA8888 frame.

/// Width, height and the frame counter at the front of a shared screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SharedVideo {
    pub width: u32,
    pub height: u32,
    /// Increments each time the emulator posts a frame.
    pub frame: u32,
}

/// `emulator-5554` shares its screen as `videmulator5554`.
pub fn shared_video_name(serial: &str) -> Option<String> {
    let port = serial.strip_prefix("emulator-")?;
    if port.is_empty() || !port.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    Some(format!("videmulator{port}"))
}

/// Reads a shared-screen region. `None` when the header is not a frame yet
/// or the pixel bytes are missing. The returned slice is RGBA8888.
pub fn shared_video(region: &[u8]) -> Option<(SharedVideo, &[u8])> {
    if region.len() < HEADER {
        return None;
    }
    let width = u32::from_le_bytes(region[0..4].try_into().ok()?);
    let height = u32::from_le_bytes(region[4..8].try_into().ok()?);
    if width == 0 || height == 0 || width > MAX_EDGE || height > MAX_EDGE {
        return None;
    }
    let pixels = (width as usize)
        .checked_mul(height as usize)?
        .checked_mul(4)?;
    let rgba = region.get(HEADER..HEADER + pixels)?;
    let frame = u32::from_le_bytes(region[12..16].try_into().ok()?);
    Some((
        SharedVideo {
            width,
            height,
            frame,
        },
        rgba,
    ))
}

/// RGBA8888 from the emulator, as BGRA, which the desktop image cache stores.
pub fn rgba_to_bgra(rgba: &[u8]) -> Vec<u8> {
    let mut bgra = Vec::with_capacity(rgba.len());
    for pixel in rgba.chunks_exact(4) {
        bgra.extend_from_slice(&[pixel[2], pixel[1], pixel[0], pixel[3]]);
    }
    bgra
}

const HEADER: usize = 24;
const MAX_EDGE: u32 = 8192;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shared_screen_is_named_from_the_console_port() {
        assert_eq!(
            shared_video_name("emulator-5554").as_deref(),
            Some("videmulator5554")
        );
        assert_eq!(shared_video_name("device-5554"), None);
        assert_eq!(shared_video_name("emulator-"), None);
    }

    #[test]
    fn a_shared_frame_is_width_height_and_rgba() {
        let mut region = vec![0; 24 + 8];
        region[0..4].copy_from_slice(&2u32.to_le_bytes());
        region[4..8].copy_from_slice(&1u32.to_le_bytes());
        region[12..16].copy_from_slice(&7u32.to_le_bytes());
        region[24..32].copy_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8]);
        let (video, rgba) = shared_video(&region).unwrap();
        assert_eq!(
            video,
            SharedVideo {
                width: 2,
                height: 1,
                frame: 7
            }
        );
        assert_eq!(rgba, &[1, 2, 3, 4, 5, 6, 7, 8]);
        assert_eq!(rgba_to_bgra(rgba), vec![3, 2, 1, 4, 7, 6, 5, 8]);
        assert!(shared_video(&[0; 24]).is_none());
        assert!(shared_video(&region[..30]).is_none());
    }
}
