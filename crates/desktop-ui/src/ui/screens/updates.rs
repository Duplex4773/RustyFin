use super::settings::group;
use super::*;
use rustyfin_core::updater::ReleaseUpdate;

const RELEASES: &str = "https://github.com/Duplex4773/RustyFin/releases";

#[derive(Default)]
pub(in crate::ui) enum UpdateState {
    #[default]
    Idle,
    Checking,
    Current,
    Available(ReleaseUpdate),
    Installing,
    Finished,
    Failed(String),
}

impl Library {
    fn check_for_updates(&mut self, cx: &mut Context<Self>) {
        if matches!(self.update, UpdateState::Checking | UpdateState::Installing) {
            return;
        }
        self.update = UpdateState::Checking;
        let work = cx
            .background_executor()
            .spawn(async { crate::updater::check() });
        cx.spawn(async move |view, cx| {
            let result = work.await;
            let _ = view.update(cx, |this, cx| {
                this.update = match result {
                    Ok(Some(update)) => UpdateState::Available(update),
                    Ok(None) => UpdateState::Current,
                    Err(error) => UpdateState::Failed(error.to_string()),
                };
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn install_update(&mut self, cx: &mut Context<Self>) {
        let UpdateState::Available(update) = &self.update else {
            return;
        };
        let update = update.clone();
        self.update = UpdateState::Installing;
        let work = cx
            .background_executor()
            .spawn(async move { crate::updater::install(&update) });
        cx.spawn(async move |view, cx| {
            let result = work.await;
            let _ = view.update(cx, |this, cx| {
                this.update = match result {
                    Ok(()) => UpdateState::Finished,
                    Err(error) => UpdateState::Failed(error.to_string()),
                };
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn app_updates(&self, cx: &mut Context<Self>) -> Div {
        let (status, release) = match &self.update {
            UpdateState::Idle => (format!("Installed version {}", crate::app_version()), None),
            UpdateState::Checking => ("Checking GitHub Releases…".into(), None),
            UpdateState::Current => ("No newer Windows release is available.".into(), None),
            UpdateState::Available(update) => (
                format!("Version {} is available.", update.version()),
                Some(update.release_page()),
            ),
            UpdateState::Installing => (
                "Downloading and verifying the update. RustyFin Setup will open when it is ready."
                    .into(),
                None,
            ),
            UpdateState::Finished => (
                "Setup finished. Restart RustyFin to use the update.".into(),
                None,
            ),
            UpdateState::Failed(error) => (error.clone(), None),
        };
        let actions = div()
            .flex()
            .flex_wrap()
            .gap_2()
            .when(matches!(self.update, UpdateState::Available(_)), |row| {
                row.child(
                    pill(
                        "install-app-update",
                        "Download and open installer",
                        None,
                        true,
                    )
                    .on_click(cx.listener(|s, _, _, cx| s.install_update(cx))),
                )
            })
            .when(
                !matches!(self.update, UpdateState::Checking | UpdateState::Installing),
                |row| {
                    row.child(
                        pill("check-app-update", "Check for updates", None, false)
                            .on_click(cx.listener(|s, _, _, cx| s.check_for_updates(cx))),
                    )
                },
            )
            .child(
                pill("app-update-release-page", "GitHub Releases", None, false)
                    .on_click(move |_, _, cx| cx.open_url(release.as_deref().unwrap_or(RELEASES))),
            );
        self.settings_section(
            "Windows release",
            group().child(
                div()
                    .px(px(13.))
                    .py_3()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        label(status.clone(), 14., BODY).children(accessibility::status(&status)),
                    )
                    .child(actions),
            ),
            cx,
        )
    }
}
