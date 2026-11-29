#[derive(Default)]
pub(super) enum Captions {
    #[default]
    Off,
    Embedded {
        index: i32,
        seek_index_requested: bool,
    },
    File(Vec<Cue>),
}
pub(super) struct Cue {
    start: f64,
    end: f64,
    text: String,
    latest_end: f64,
}
fn plain_text(raw: &str) -> String {
    let mut tag = false;
    raw.chars()
        .filter(|&c| match c {
            '<' => {
                tag = true;
                false
            }
            '>' if tag => {
                tag = false;
                false
            }
            _ => !tag && c != '\r',
        })
        .collect::<String>()
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
}

fn time(value: &str) -> Option<f64> {
    let mut parts = value.trim().split(':').rev();
    let seconds = parts.next()?.replace(',', ".").parse::<f64>().ok()?;
    let minutes = parts.next()?.parse::<u32>().ok()?;
    let hours = parts
        .next()
        .map(str::parse::<u32>)
        .transpose()
        .ok()?
        .unwrap_or(0);
    (parts.next().is_none() && seconds.is_finite() && (0.0..60.).contains(&seconds))
        .then_some(hours as f64 * 3600. + minutes as f64 * 60. + seconds)
}
impl Captions {
    pub(super) fn embedded(index: i32) -> Self {
        Self::Embedded {
            index,
            seek_index_requested: false,
        }
    }

    pub(super) fn recover_seek(&mut self, missing: impl FnOnce(i32) -> bool) -> Option<i32> {
        if let Self::Embedded {
            index,
            seek_index_requested,
        } = self
            && !*seek_index_requested
            && missing(*index)
        {
            *seek_index_requested = true;
            return Some(*index);
        }
        None
    }

    pub(super) fn parse(vtt: &str) -> Self {
        let mut cues = Vec::new();
        let normalized = vtt.trim_start_matches('\u{feff}').replace("\r\n", "\n");
        for block in normalized.split("\n\n") {
            let mut lines = block.lines();
            let Some((a, b)) = lines.find_map(|line| line.split_once("-->")) else {
                continue;
            };
            let (Some(start), Some(end)) = (time(a), b.split_whitespace().next().and_then(time))
            else {
                continue;
            };
            if end <= start {
                continue;
            }
            let text = plain_text(&lines.collect::<Vec<_>>().join("\n"));
            cues.push(Cue {
                start,
                end,
                text,
                latest_end: end,
            });
        }
        cues.sort_by(|a, b| a.start.total_cmp(&b.start));
        let mut last_end: f64 = 0.;
        for cue in &mut cues {
            last_end = last_end.max(cue.end);
            cue.latest_end = last_end;
        }
        if cues.is_empty() {
            Self::Off
        } else {
            Self::File(cues)
        }
    }
    pub(super) fn active(&self, at: f64, read: impl FnOnce(i32, f64) -> String) -> String {
        let cues = match self {
            Self::Off => return String::new(),
            Self::Embedded { index, .. } => return plain_text(&read(*index, at)),
            Self::File(cues) => cues,
        };
        let start = cues.partition_point(|c| c.latest_end <= at);
        cues[start..]
            .iter()
            .take_while(|c| c.start <= at)
            .filter(|c| at < c.end)
            .map(|c| c.text.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    }
    pub(super) fn is_empty(&self) -> bool {
        matches!(self, Self::Off)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn caption_seek_handles_overlaps_and_gaps() {
        let c = Captions::parse(
            "WEBVTT\r\n\r\n1\r\n00:01.000 --> 00:08.100\r\n<i>A</i>\r\n\r\n00:02.000 --> 00:03.000 align:start\r\nB &amp; C",
        );
        let active = |at| c.active(at, |_, _| unreachable!());
        assert_eq!(active(2.5), "A\nB & C");
        assert_eq!(active(7.), "A");
        assert_eq!(active(8.1), "");
        assert_eq!(active(0.), "");
    }

    #[test]
    fn embedded_text_uses_the_selected_stream_and_subtitle_clock() {
        let text = Captions::embedded(4).active(12.5, |index, at| {
            assert_eq!((index, at), (4, 12.5));
            "<i>Line one</i>\r\nA &amp; B".into()
        });
        assert_eq!(text, "Line one\nA & B");
    }

    #[test]
    fn an_unseen_seek_requests_one_index_and_keeps_live_cues_available() {
        let mut captions = Captions::embedded(3);
        assert_eq!(captions.recover_seek(|_| false), None);
        assert_eq!(captions.recover_seek(|i| i == 3), Some(3));
        assert_eq!(captions.recover_seek(|_| unreachable!()), None);
        assert_eq!(captions.active(42., |_, _| "Dialogue".into()), "Dialogue");
        assert_eq!(Captions::embedded(5).recover_seek(|_| true), Some(5));
        assert_eq!(Captions::Off.recover_seek(|_| unreachable!()), None);
    }
}
