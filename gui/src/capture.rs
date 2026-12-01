use std::{
    fs::File,
    io::{BufWriter, Read, Write},
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::mpsc::{self, Receiver, SyncSender},
    thread::{self, JoinHandle},
};

use image::{
    Delay, Frame, RgbaImage,
    codecs::gif::{GifEncoder, Repeat},
};

const QUEUE_FRAMES: usize = 120;
const FRAMES_PER_SECOND: u32 = 60;
const MILLISECONDS_PER_SECOND: u32 = 1000;
const GIF_FRAME_STEP: u64 = 2;
const GIF_SPEED: i32 = 10;
const MP4_SCALE: usize = 2;
const MP4_QUALITY: &str = "18";
const OPAQUE: u8 = 0xFF;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VideoFormat {
    Gif,
    Mp4,
}

pub const VIDEO_FORMATS: [VideoFormat; 2] = [VideoFormat::Gif, VideoFormat::Mp4];

impl VideoFormat {
    pub fn name(self) -> &'static str {
        match self {
            VideoFormat::Gif => "GIF",
            VideoFormat::Mp4 => "MP4",
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            VideoFormat::Gif => "gif",
            VideoFormat::Mp4 => "mp4",
        }
    }

    pub fn from_name(name: &str) -> Option<VideoFormat> {
        VIDEO_FORMATS
            .into_iter()
            .find(|format| format.extension().eq_ignore_ascii_case(name))
    }

    fn frame_step(self) -> u64 {
        match self {
            VideoFormat::Gif => GIF_FRAME_STEP,
            VideoFormat::Mp4 => 1,
        }
    }
}

pub struct Capture {
    format: VideoFormat,
    sender: Option<SyncSender<Vec<u32>>>,
    worker: JoinHandle<Result<PathBuf, String>>,
    frames: u64,
}

fn rgba(pixels: &[u32], width: usize, height: usize) -> Option<RgbaImage> {
    let bytes = pixels
        .iter()
        .flat_map(|pixel| {
            [
                (pixel >> 16) as u8,
                (pixel >> 8) as u8,
                *pixel as u8,
                OPAQUE,
            ]
        })
        .collect();
    RgbaImage::from_raw(width as u32, height as u32, bytes)
}

fn encode_gif(
    frames: Receiver<Vec<u32>>,
    file: File,
    width: usize,
    height: usize,
) -> Result<(), String> {
    let mut encoder = GifEncoder::new_with_speed(BufWriter::new(file), GIF_SPEED);
    encoder
        .set_repeat(Repeat::Infinite)
        .map_err(|error| format!("could not write the GIF: {error}"))?;
    let delay = Delay::from_numer_denom_ms(
        GIF_FRAME_STEP as u32 * MILLISECONDS_PER_SECOND,
        FRAMES_PER_SECOND,
    );
    for pixels in frames {
        let image = rgba(&pixels, width, height)
            .ok_or_else(|| "a recorded frame had the wrong size".to_string())?;
        encoder
            .encode_frame(Frame::from_parts(image, 0, 0, delay))
            .map_err(|error| format!("could not write the GIF: {error}"))?;
    }
    Ok(())
}

fn spawn_ffmpeg(path: &PathBuf, width: usize, height: usize) -> Result<Child, String> {
    Command::new("ffmpeg")
        .args([
            "-loglevel",
            "error",
            "-y",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "bgr0",
        ])
        .args(["-s", &format!("{width}x{height}")])
        .args(["-r", &FRAMES_PER_SECOND.to_string(), "-i", "-"])
        .args([
            "-vf",
            &format!(
                "scale={}:{}:flags=neighbor",
                width * MP4_SCALE,
                height * MP4_SCALE
            ),
        ])
        .args([
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-crf",
            MP4_QUALITY,
        ])
        .args(["-movflags", "+faststart"])
        .arg(path)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| {
            format!("MP4 recording needs ffmpeg ({error}); install it or record a GIF")
        })
}

fn encode_mp4(frames: Receiver<Vec<u32>>, mut child: Child) -> Result<(), String> {
    let mut input = child
        .stdin
        .take()
        .ok_or_else(|| "ffmpeg did not open its input".to_string())?;
    let mut bytes = Vec::new();
    let mut failed = None;
    for pixels in frames {
        bytes.clear();
        bytes.extend(pixels.iter().flat_map(|pixel| pixel.to_le_bytes()));
        if let Err(error) = input.write_all(&bytes) {
            failed = Some(format!("ffmpeg stopped taking frames: {error}"));
            break;
        }
    }
    drop(input);
    let mut errors = String::new();
    if let Some(mut stderr) = child.stderr.take() {
        let _ = stderr.read_to_string(&mut errors);
    }
    let status = child
        .wait()
        .map_err(|error| format!("ffmpeg did not finish: {error}"))?;
    match failed {
        Some(message) => Err(message),
        None if status.success() => Ok(()),
        None => Err(format!("ffmpeg failed: {}", errors.trim())),
    }
}

impl Capture {
    pub fn start(
        format: VideoFormat,
        path: PathBuf,
        width: usize,
        height: usize,
    ) -> Result<Capture, String> {
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder)
                .map_err(|error| format!("could not create {}: {error}", folder.display()))?;
        }
        let (sender, receiver) = mpsc::sync_channel(QUEUE_FRAMES);
        let worker = match format {
            VideoFormat::Gif => {
                let file = File::create(&path)
                    .map_err(|error| format!("could not create {}: {error}", path.display()))?;
                thread::spawn(move || encode_gif(receiver, file, width, height).map(|()| path))
            }
            VideoFormat::Mp4 => {
                let child = spawn_ffmpeg(&path, width, height)?;
                thread::spawn(move || encode_mp4(receiver, child).map(|()| path))
            }
        };
        Ok(Capture {
            format,
            sender: Some(sender),
            worker,
            frames: 0,
        })
    }

    pub fn push(&mut self, pixels: &[u32]) {
        if self.frames.is_multiple_of(self.format.frame_step())
            && let Some(sender) = &self.sender
            && sender.send(pixels.to_vec()).is_err()
        {
            self.sender = None;
        }
        self.frames += 1;
    }

    pub fn ticks(&self) -> u64 {
        self.frames
    }

    pub fn finish(mut self) -> JoinHandle<Result<PathBuf, String>> {
        self.sender = None;
        self.worker
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gif_recordings_hold_every_second_frame() {
        let path = std::env::temp_dir().join(format!("cebox-capture-{}.gif", std::process::id()));
        let mut capture = Capture::start(VideoFormat::Gif, path.clone(), 4, 2).unwrap();
        for shade in 0..6u32 {
            capture.push(&[shade * 0x10_1010; 8]);
        }
        assert_eq!(capture.ticks(), 6);
        let saved = capture.finish().join().unwrap().unwrap();
        let bytes = std::fs::read(&saved).unwrap();
        std::fs::remove_file(&saved).unwrap();
        assert!(bytes.starts_with(b"GIF89a"));
        let frames = bytes
            .windows(2)
            .filter(|pair| pair == &[0x21, 0xF9])
            .count();
        assert_eq!(frames, 3);
    }

    #[test]
    fn mp4_recordings_go_through_ffmpeg() {
        let path = std::env::temp_dir().join(format!("cebox-capture-{}.mp4", std::process::id()));
        let Ok(mut capture) = Capture::start(VideoFormat::Mp4, path.clone(), 16, 16) else {
            return;
        };
        for shade in 0..30u32 {
            capture.push(&[shade * 0x08_0808; 256]);
        }
        let saved = capture.finish().join().unwrap().unwrap();
        let bytes = std::fs::read(&saved).unwrap();
        std::fs::remove_file(&saved).unwrap();
        assert_eq!(bytes.get(4..8), Some(&b"ftyp"[..]));
    }

    #[test]
    fn formats_round_trip_through_their_names() {
        for format in VIDEO_FORMATS {
            assert_eq!(VideoFormat::from_name(format.extension()), Some(format));
        }
        assert_eq!(VideoFormat::from_name("png"), None);
    }
}
