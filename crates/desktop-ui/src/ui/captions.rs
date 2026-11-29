use rustyfin_core::text_cues::{TextCues, plain_text};

#[derive(Default)]
pub(super) enum Captions {
    #[default]
    Off,
    Embedded {
        index: i32,
        seek_index_requested: bool,
    },
    File(TextCues),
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

    pub(super) fn parse(input: &str) -> Self {
        let cues = TextCues::parse(input);
        if cues.cues().is_empty() {
            Self::Off
        } else {
            Self::File(cues)
        }
    }

    pub(super) fn active(&self, at: f64, read: impl FnOnce(i32, f64) -> String) -> String {
        match self {
            Self::Off => String::new(),
            Self::Embedded { index, .. } => plain_text(&read(*index, at)),
            Self::File(cues) => cues.active_text(at),
        }
    }

    pub(super) fn is_empty(&self) -> bool {
        matches!(self, Self::Off)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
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
