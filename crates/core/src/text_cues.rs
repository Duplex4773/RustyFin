//! Plain-text WebVTT and SRT cues.
#[derive(Default)]
pub struct TextCues(Vec<Cue>);

pub struct Cue {
    pub start: f64,
    pub end: f64,
    pub text: String,
    latest_end: f64,
}
pub fn plain_text(raw: &str) -> String {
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
impl TextCues {
    /// Parse text cues, preserving their display order at equal timestamps.
    pub fn parse(input: &str) -> Self {
        let mut cues = Vec::new();
        let normalized = input.trim_start_matches('\u{feff}').replace("\r\n", "\n");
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
        Self(cues)
    }

    pub fn cues(&self) -> &[Cue] {
        &self.0
    }

    pub fn active_text(&self, at: f64) -> String {
        let cues = &self.0;
        let start = cues.partition_point(|c| c.latest_end <= at);
        cues[start..]
            .iter()
            .take_while(|c| c.start <= at)
            .filter(|c| at < c.end)
            .map(|c| c.text.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn caption_seek_handles_overlaps_and_gaps() {
        let c = TextCues::parse(
            "WEBVTT\r\n\r\n1\r\n00:01.000 --> 00:08.100\r\n<i>A</i>\r\n\r\n00:02.000 --> 00:03.000 align:start\r\nB &amp; C",
        );
        let active = |at| c.active_text(at);
        assert_eq!(active(2.5), "A\nB & C");
        assert_eq!(active(7.), "A");
        assert_eq!(active(8.1), "");
        assert_eq!(active(0.), "");
    }

    #[test]
    fn srt_cues_keep_millisecond_boundaries_and_ignore_invalid_intervals() {
        let cues = TextCues::parse(
            "\u{feff}1\r\n00:00:01,250 --> 00:00:02,500\r\nFirst line\r\nSecond line\r\n\r\n2\r\n00:00:04,000 --> 00:00:03,000\r\nInvalid",
        );
        assert_eq!(cues.cues().len(), 1);
        assert_eq!(cues.active_text(1.25), "First line\nSecond line");
        assert!(cues.active_text(2.5).is_empty());
    }
}
