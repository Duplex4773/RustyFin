use super::*;
use crate::jellyfin::playlists::PlaylistAction;

pub(in crate::ui) struct Organizer {
    item: Item,
    later: bool,
    playlists: Vec<Item>,
    name: Entity<InputState>,
}

impl Library {
    pub(super) fn organize_button(&self, item: &Item, cx: &Context<Self>) -> Stateful<Div> {
        let target = item.clone();
        pill("save-title", "Save to…", None, false)
            .on_click(cx.listener(move |s, _, w, cx| s.open_organizer(target.clone(), w, cx)))
    }

    pub(super) fn open_organizer(&mut self, item: Item, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(server) = self.source_server(item.origin.as_deref()) else {
            return;
        };
        let target = item.clone();
        self.work(
            w,
            cx,
            move || server.title_organization(&target),
            move |s, organization, w, cx| {
                let playlists = organization.playlists.unwrap_or_else(|e| {
                    s.message = format!("Could not load playlists. {e}");
                    vec![]
                });
                s.state.organizer = Some(Organizer {
                    item,
                    later: organization.watch_later,
                    playlists,
                    name: cx.new(|cx| InputState::new(w, cx).placeholder("New playlist name")),
                });
                s.focus.focus(w, cx);
                Ok(())
            },
        );
    }

    pub(super) fn organizer_page(&self, p: &Organizer, cx: &Context<Self>) -> Div {
        let back = pill("close-organize", "Back", Some(BACK), false).on_click(cx.listener(
            |s, _, w, cx| {
                s.state.organizer = None;
                s.focus.focus(w, cx);
                cx.notify();
            },
        ));
        let label = if p.later {
            "Remove from Watch Later"
        } else {
            "Add to Watch Later"
        };
        let watch_later = pill("watch-later", label, None, false)
            .on_click(cx.listener(|s, _, w, cx| s.toggle_watch_later(w, cx)));
        let create = pill("create-playlist", "Create playlist and add", None, false)
            .on_click(cx.listener(|s, _, w, cx| s.save_playlist_item(None, w, cx)));
        let mut body = div()
            .flex()
            .flex_col()
            .gap_3()
            .w_full()
            .max_w(px(620.))
            .p_5()
            .child(back)
            .child(section_heading(format!("Save {}", p.item.name), 22.))
            .child(watch_later)
            .child(section_heading("Playlists", 18.))
            .child(Input::new(&p.name))
            .child(create);
        for (i, list) in p.playlists.iter().enumerate() {
            let id = list.id.clone();
            body = body.child(
                pill(("add-playlist", i), list.name.clone(), None, false).on_click(
                    cx.listener(move |s, _, w, cx| s.save_playlist_item(Some(id.clone()), w, cx)),
                ),
            );
        }
        div().size_full().child(
            div()
                .id("organize-title")
                .size_full()
                .overflow_y_scroll()
                .child(body),
        )
    }

    fn toggle_watch_later(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(panel) = &self.state.organizer else {
            return;
        };
        let Some(server) = self.source_server(panel.item.origin.as_deref()) else {
            return;
        };
        let item = panel.item.clone();
        let add = !panel.later;
        let changed = item.clone();
        self.retryable_work(
            w,
            cx,
            move || server.set_title_watch_later(&item, add),
            move |s, _, w, cx| {
                s.state.organizer = None;
                if s.prefs.home.use_rustyfin() {
                    s.refresh_rated_title(&changed, w, cx);
                }
                for state in std::iter::once(&mut s.state).chain(s.history.iter_mut()) {
                    if matches!(&state.screen,Screen::Library(_,q) if q.filters.watch_later) {
                        state.wall.invalidate();
                    }
                }
                w.push_notification(
                    gpui_component::notification::Notification::success(if add {
                        "Added to Watch Later"
                    } else {
                        "Removed from Watch Later"
                    }),
                    cx,
                );
                Ok(())
            },
        );
    }
    fn save_playlist_item(&mut self, list: Option<String>, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(panel) = &self.state.organizer else {
            return;
        };
        let item = panel.item.clone();
        let name = panel.name.read(cx).value().to_string();
        let Some(server) = self.source_server(item.origin.as_deref()) else {
            return;
        };
        self.work(
            w,
            cx,
            move || server.add_to_playlist(list.as_deref(), &name, &item),
            |s, _, w, cx| {
                s.state.organizer = None;
                w.push_notification(
                    gpui_component::notification::Notification::success("Added to playlist."),
                    cx,
                );
                Ok(())
            },
        );
    }

    pub(super) fn playlist_entry_actions(
        &self,
        list: &Item,
        child: &Item,
        i: usize,
        total: usize,
        cx: &Context<Self>,
    ) -> Option<Div> {
        let entry = child.playlist_item_id.as_ref()?;
        let index = self.state.offset + i;
        let mut buttons = div().flex().gap_1();
        let server = self.source_server(list.origin.as_deref())?;
        for action in PlaylistAction::for_entry(index, total) {
            let name = match action {
                PlaylistAction::MoveUp(_) => "Move up",
                PlaylistAction::MoveDown(_) => "Move down",
                PlaylistAction::Remove => "Remove",
            };
            let dest = action.destination();
            let id = list.id.clone();
            let key = entry.clone();
            let server = server.clone();
            buttons = buttons.child(pill((name, i), name, None, false).on_click(cx.listener(
                move |s, _, w, cx| {
                    cx.stop_propagation();
                    if s.busy {
                        return;
                    }
                    let (id, key, server) = (id.clone(), key.clone(), server.clone());
                    s.work(
                        w,
                        cx,
                        move || server.edit_playlist_entry(&id, &key, dest),
                        move |s, _, w, cx| {
                            if dest.is_none() && i == 0 && index + 1 == total && index > 0 {
                                s.state.offset = s.state.offset.saturating_sub(PAGE_SIZE);
                            }
                            s.refresh(w, cx);
                            Ok(())
                        },
                    );
                },
            )));
        }
        Some(buttons)
    }
}
