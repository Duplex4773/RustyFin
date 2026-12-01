use std::fmt;

#[derive(Debug)]
pub(super) struct TranscodeOpenFailure(pub(super) Option<u16>);

impl fmt::Display for TranscodeOpenFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Could not open the Jellyfin transcode")?;
        match self.0 {
            Some(status @ (401 | 403)) => write!(
                f,
                " (HTTP {status}). Check access to the stream on Jellyfin and its reverse proxy."
            ),
            Some(status) => write!(
                f,
                " (HTTP {status}). Check the Jellyfin server and FFmpeg logs for this attempt."
            ),
            None => f.write_str(
                " (mpv error -13). Check the Jellyfin server and FFmpeg logs for this attempt.",
            ),
        }
    }
}

impl std::error::Error for TranscodeOpenFailure {}

// libcurl-backed mpv and libavformat both emit this diagnostic. Store only the
// status code: reason phrases and other log data can contain authenticated URLs.
pub(super) fn http_status(prefix: &[u8], message: &str) -> Option<u16> {
    let component = prefix.rsplit(|byte| *byte == b'/').next()?;
    if !matches!(component, b"curl" | b"ffmpeg" | b"lavf") && !prefix.starts_with(b"ffmpeg/") {
        return None;
    }
    let message = message.trim_start();
    let message = message
        .strip_prefix("http: ")
        .or_else(|| message.strip_prefix("https: "))
        .unwrap_or(message);
    let payload = message.strip_prefix("HTTP error ").or_else(|| {
        let (_, inner) = message.strip_prefix('[')?.split_once("] ")?;
        inner.strip_prefix("HTTP error ")
    })?;
    let code = payload.split_ascii_whitespace().next()?;
    if code.len() != 3 {
        return None;
    }
    let code = code.parse().ok()?;
    (400..600).contains(&code).then_some(code)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_http_status_survives_a_failed_open() {
        let msg = "[https] HTTP error 502 https://media.example/hls?api_key=secret";
        let status = http_status(b"ffmpeg", msg);
        assert_eq!(status, Some(502));
        let text = TranscodeOpenFailure(status).to_string();
        assert!(text.contains("HTTP 502"));
        assert!(!text.contains("secret"));
        assert_eq!(http_status(b"stream/curl", "HTTP error 403\n"), Some(403));
        assert_eq!(http_status(b"ffmpeg", "HTTP error 200"), None);
        assert_eq!(http_status(b"cplayer", msg), None);
    }
}
