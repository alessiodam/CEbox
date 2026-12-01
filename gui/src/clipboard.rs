use std::{
    env, fs,
    io::Write,
    path::Path,
    process::{Command, Stdio},
    thread,
};

const PNG_TYPE: &str = "image/png";
const GIF_TYPE: &str = "image/gif";
const FILE_LIST_TYPE: &str = "text/uri-list";
const UNRESERVED: &[u8] = b"-._~/";

fn file_uri(path: &Path) -> String {
    let mut uri = String::from("file://");
    for byte in path.to_string_lossy().bytes() {
        if byte.is_ascii_alphanumeric() || UNRESERVED.contains(&byte) {
            uri.push(char::from(byte));
        } else {
            uri.push_str(&format!("%{byte:02X}"));
        }
    }
    uri.push_str("\r\n");
    uri
}

fn content(path: &Path) -> Result<(&'static str, Vec<u8>), String> {
    let extension = path
        .extension()
        .map(|extension| extension.to_string_lossy().to_ascii_lowercase());
    let image = match extension.as_deref() {
        Some("png") => Some(PNG_TYPE),
        Some("gif") => Some(GIF_TYPE),
        _ => None,
    };
    match image {
        Some(kind) => fs::read(path)
            .map(|bytes| (kind, bytes))
            .map_err(|error| format!("could not read {}: {error}", path.display())),
        None => {
            let absolute = fs::canonicalize(path)
                .map_err(|error| format!("could not find {}: {error}", path.display()))?;
            Ok((FILE_LIST_TYPE, file_uri(&absolute).into_bytes()))
        }
    }
}

fn copier(kind: &str) -> Option<Command> {
    if env::var_os("WAYLAND_DISPLAY").is_some() {
        let mut command = Command::new("wl-copy");
        command.args(["--type", kind]);
        return Some(command);
    }
    if env::var_os("DISPLAY").is_some() {
        let mut command = Command::new("xclip");
        command.args(["-selection", "clipboard", "-t", kind, "-i"]);
        return Some(command);
    }
    None
}

pub fn copy_file(path: &Path) -> Result<(), String> {
    let (kind, bytes) = content(path)?;
    let mut command = copier(kind).ok_or_else(|| "no desktop clipboard to copy to".to_string())?;
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "copying needs wl-copy (Wayland) or xclip (X11)".to_string())?;
    let mut input = child
        .stdin
        .take()
        .ok_or_else(|| "could not reach the clipboard tool".to_string())?;
    input
        .write_all(&bytes)
        .map_err(|error| format!("could not copy: {error}"))?;
    drop(input);
    thread::spawn(move || child.wait());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_uris_escape_everything_but_plain_path_characters() {
        let uri = file_uri(Path::new("/home/me/My clips/cebox-1#2.mp4"));
        assert_eq!(uri, "file:///home/me/My%20clips/cebox-1%232.mp4\r\n");
    }

    #[test]
    fn images_copy_as_images_and_videos_as_files() {
        let folder = env::temp_dir();
        let png = folder.join("cebox-clipboard-test.PNG");
        fs::write(&png, b"png").unwrap();
        assert_eq!(content(&png).unwrap(), (PNG_TYPE, b"png".to_vec()));
        let video = folder.join("cebox-clipboard-test.mp4");
        fs::write(&video, b"video").unwrap();
        let (kind, bytes) = content(&video).unwrap();
        assert_eq!(kind, FILE_LIST_TYPE);
        assert!(String::from_utf8(bytes).unwrap().starts_with("file:///"));
        fs::remove_file(png).unwrap();
        fs::remove_file(video).unwrap();
    }
}
