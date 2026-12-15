use super::*;
use crate::jellyfin::{
    federation::SearchGroup,
    search::{ProgressiveSearch, SEARCH_BATCH, best_title, promoted_title, remember_search},
};
use std::ops::Range;

pub(in crate::ui) struct ResultGroup {
    pub kind: SearchGroup,
    pub page: Page,
    server: Server,
    id: usize,
    source_label: SharedString,
    start: usize,
    first: usize,
    handles: Vec<FocusHandle>,
}

impl ResultGroup {
    fn new(
        id: usize,
        kind: SearchGroup,
        server: Server,
        source_label: SharedString,
        page: Page,
        start: usize,
        cx: &App,
    ) -> Self {
        let handles = page.items.iter().map(|_| cx.focus_handle()).collect();
        Self {
            kind,
            server,
            page,
            id,
            source_label,
            start,
            first: 0,
            handles,
        }
    }

    pub(in crate::ui) fn visible(&self, columns: usize) -> Range<usize> {
        self.first..(self.first + columns).min(self.page.items.len())
    }

    fn source(&self) -> &str {
        self.server
            .identity()
            .map_or_else(|| self.server.host(), |account| account.server.as_str())
    }
}

fn source_label(server: &Server, has_host_collision: bool) -> SharedString {
    if has_host_collision && let Some(account) = server.identity() {
        return account
            .server
            .trim_start_matches("https://")
            .trim_start_matches("http://")
            .trim_end_matches('/')
            .to_owned()
            .into();
    }
    server.host().to_owned().into()
}

#[derive(Default)]
pub(in crate::ui) struct SearchState {
    pub groups: Vec<ResultGroup>,
    pub best: Option<Item>,
    pub target: Option<Item>,
    hover: Option<FocusHandle>,
    hero: Vec<FocusHandle>,
    pub needs_target: bool,
    return_focus: Option<FocusHandle>,
    pub restore_after_playback: bool,
    request: u64,
    federated: bool,
    progress: ProgressiveSearch,
    jobs: Vec<Task<()>>,
}

impl SearchState {
    fn highlighted(&self, w: &Window) -> Option<(&Item, &FocusHandle)> {
        let mut best = None;
        let mut first = None;
        for group in &self.groups {
            for i in group.visible(search_grid(group.kind, w).columns) {
                let row = (&group.page.items[i], &group.handles[i]);
                if self.hover.as_ref() == Some(row.1)
                    || (self.hover.is_none() && row.1.is_focused(w))
                {
                    return Some(row);
                }
                first.get_or_insert(row);
                if self
                    .best
                    .as_ref()
                    .is_some_and(|it| it.origin == row.0.origin && it.id == row.0.id)
                {
                    best = Some(row);
                }
            }
        }
        best.or(first)
    }

    pub(in crate::ui) fn visual_item(&self, w: &Window) -> Option<&Item> {
        if !visual_search(w) {
            return None;
        }
        self.highlighted(w).map(|(item, _)| item)
    }

    fn receive(
        &mut self,
        server: Server,
        kind: SearchGroup,
        source: (usize, SharedString),
        result: Result<Page>,
        term: &str,
        w: &Window,
        cx: &App,
    ) -> bool {
        let Some(page) = self.progress.receive(&server, kind, result) else {
            return false;
        };
        let candidate = best_title(term, page.items.iter()).cloned();
        // Insert each result immediately, keeping existing rows and their focus handles.
        let (id, label) = source;
        let index = self.groups.partition_point(|group| group.id < id);
        self.groups.insert(
            index,
            ResultGroup::new(id, kind, server, label, page, 0, cx),
        );
        if self
            .hero
            .iter()
            .any(|handle| handle.is_focused(w) || self.return_focus.as_ref() == Some(handle))
        {
            return false;
        }
        let Some(best) = promoted_title(term, self.best.as_ref(), candidate.as_ref()) else {
            return false;
        };
        self.best = Some(best.clone());
        self.target = self.best.as_ref().filter(|item| item.playable()).cloned();
        self.needs_target = self.best.as_ref().is_some_and(|item| item.kind == "Series");
        if self.best.is_some() && self.hero.is_empty() {
            self.hero = vec![cx.focus_handle(), cx.focus_handle()];
        }
        true
    }

    pub(in crate::ui) fn focused_group_row(&self, pending: bool, w: &Window) -> Option<usize> {
        if visual_search(w) {
            let mut row = usize::from(pending) + usize::from(!self.progress.failures().is_empty());
            for group in &self.groups {
                row += 1;
                for i in group.visible(search_grid(group.kind, w).columns) {
                    if group.handles[i].is_focused(w) {
                        return Some(row);
                    }
                    row += 1;
                }
            }
            return None;
        }
        let before_groups = usize::from(pending)
            + usize::from(!self.progress.failures().is_empty())
            + usize::from(self.best.is_some());
        self.groups
            .iter()
            .position(|group| group.handles.iter().any(|handle| handle.is_focused(w)))
            .map(|index| before_groups + 2 * index + 1)
    }

    pub(in crate::ui) fn restore_focus(&mut self, window: &mut Window, cx: &mut App) -> bool {
        let Some(mut focus) = self.return_focus.clone() else {
            return false;
        };
        if self.hero.contains(&focus) {
            if self.target.is_none() {
                focus = self.hero[0].clone();
            }
            focus.focus(window, cx);
            return true;
        }
        for group in &mut self.groups {
            if let Some(index) = group.handles.iter().position(|h| h == &focus) {
                let columns = search_grid(group.kind, window).columns;
                if !group.visible(columns).contains(&index) {
                    group.first = index.saturating_sub(columns - 1);
                }
                focus.focus(window, cx);
                return true;
            }
        }
        false
    }
}

pub(in crate::ui) fn visual_search(w: &Window) -> bool {
    w.viewport_size().width >= px(930.) && w.viewport_size().height >= px(590.)
}

pub(in crate::ui) fn search_grid(kind: SearchGroup, w: &Window) -> CatalogGrid {
    if visual_search(w) {
        return CatalogGrid {
            columns: (f32::from(w.viewport_size().height) / 80.).clamp(5., 10.) as usize,
            card_width: 98.,
            poster: ArtKind::Poster,
        };
    }
    let width = (f32::from(w.viewport_size().width) - 10.).min(1340.) - 2. - 2. * CONTENT_GUTTER;
    match kind {
        SearchGroup::Episodes | SearchGroup::Videos => {
            CatalogGrid::fit(width, w.scale_factor(), 235., 12)
        }
        SearchGroup::People => CatalogGrid::fit(width, w.scale_factor(), 132., 20),
        _ => CatalogGrid::fit(width, w.scale_factor(), 192., 15),
    }
}

impl Library {
    fn save_recent_searches(&mut self) {
        if let Some(server) = &self.server
            && let Err(e) = server.profile_path().and_then(|p| {
                preferences::save(&p.join("recent-searches.json"), &self.recent_searches)
            })
        {
            self.message = format!("Could not save recent searches. {e}");
        }
    }

    pub(in crate::ui) fn remember_search(&mut self) {
        if let Screen::Search(term) = &self.state.screen
            && remember_search(&mut self.recent_searches, term)
        {
            self.save_recent_searches();
        }
    }

    pub(in crate::ui) fn load_search(&mut self, term: String, w: &Window, cx: &mut Context<Self>) {
        let mut servers = self.browse_servers();
        // The active server stays first. Sort the others independently of vault or response order.
        if let Some((_, others)) = servers.split_first_mut() {
            others.sort_by(|a, b| {
                a.identity()
                    .map(|account| account.server.as_str())
                    .cmp(&b.identity().map(|account| account.server.as_str()))
            });
        }
        let server_count = servers.len();
        self.next_search_request += 1;
        let request = self.next_search_request;
        self.search_target_job = None;
        self.state.search = SearchState {
            request,
            federated: servers.len() > 1,
            progress: ProgressiveSearch::new(servers.len()),
            ..Default::default()
        };
        self.message.clear();
        for (server_index, server) in servers.iter().enumerate() {
            let collision = servers
                .iter()
                .enumerate()
                .any(|(index, other)| index != server_index && other.host() == server.host());
            let label = source_label(server, collision);
            for (kind_index, kind) in SearchGroup::ALL.into_iter().enumerate() {
                let group = (kind_index * server_count + server_index, label.clone());
                let server = server.clone();
                let query = term.clone();
                let worker = cx.background_executor().spawn(async move {
                    let result = kind.on_server(&server, &query, 0, SEARCH_BATCH);
                    (server, query, result)
                });
                self.state
                    .search
                    .jobs
                    .push(cx.spawn_in(w, async move |view, cx| {
                        let (server, query, result) = worker.await;
                        let _ = view.update_in(cx, |s, w, cx| {
                            if s.state.search.request == request {
                                let old_row =
                                    s.state.search.focused_group_row(s.search_pending(), w);
                                if s.state
                                    .search
                                    .receive(server, kind, group, result, &query, w, cx)
                                {
                                    s.search_target_job = None;
                                }
                                if let Some(row) =
                                    s.state.search.focused_group_row(s.search_pending(), w)
                                    && old_row != Some(row)
                                {
                                    s.state.scroll.scroll_to_item(row);
                                }
                                cx.notify();
                            } else if let Some(state) = s
                                .history
                                .iter_mut()
                                .find(|state| state.search.request == request)
                            {
                                state
                                    .search
                                    .receive(server, kind, group, result, &query, w, cx);
                            }
                        });
                    }));
            }
        }
        cx.notify();
    }

    pub(in crate::ui) fn load_search_target(&mut self, w: &Window, cx: &mut Context<Self>) {
        if !self.state.search.needs_target || self.search_target_job.is_some() {
            return;
        }
        let Some(show) = self.state.search.best.as_ref() else {
            return;
        };
        if !self.home_dirty
            && self.home.continue_ready(show.origin.as_deref())
            && let Some(ep) = self
                .shelves
                .iter()
                .filter(|s| s.kind == ShelfKind::Continue)
                .flat_map(|s| &s.items)
                .flat_map(|i| std::iter::once(i).chain(&i.copies))
                .find(|ep| ep.origin == show.origin && ep.series_id.as_ref() == Some(&show.id))
        {
            self.state.search.target = Some(ep.clone());
            self.state.search.needs_target = false;
            return;
        }
        let Some(server) = self.source_server(show.origin.as_deref()) else {
            return;
        };
        let show = show.clone();
        let worker = cx.background_executor().spawn(async move {
            let episode = match server.series_target(&show.id)? {
                Some(ep) => Some(ep),
                None => {
                    let seasons = server.seasons(&show.id)?;
                    match first_season(&seasons) {
                        Some(season) => server
                            .children(&show, Some(&season.id), 0)?
                            .items
                            .into_iter()
                            .find(Item::playable),
                        None => None,
                    }
                }
            };
            anyhow::Ok(episode.map(|mut ep| {
                ep.origin = show.origin;
                ep
            }))
        });
        self.search_target_job = Some(cx.spawn_in(w, async move |view, cx| {
            let result = worker.await;
            let _ = view.update(cx, |s, cx| {
                s.search_target_job = None;
                s.state.search.needs_target = false;
                match result {
                    Ok(ep) => s.state.search.target = ep,
                    Err(e) => s.message = format!("Could not load the episode to play. {e}"),
                }
                cx.notify();
            });
        }));
    }
    fn search_page(&mut self, id: usize, start: usize, w: &mut Window, cx: &mut Context<Self>) {
        self.state.search.hover = None;
        let Screen::Search(term) = self.state.screen.clone() else {
            return;
        };
        let Some(group) = self
            .state
            .search
            .groups
            .iter_mut()
            .find(|group| group.id == id)
        else {
            return;
        };
        let kind = group.kind;
        let needed = (start + search_grid(kind, w).columns).min(group.page.total_record_count);
        let loaded = group.start + group.page.items.len();
        if start >= group.start && start < loaded && needed <= loaded {
            group.first = start - group.start;
            group.handles[group.first].focus(w, cx);
            cx.notify();
            return;
        }
        let server = group.server.clone();
        let request = self.state.search.request;
        self.retryable_work(
            w,
            cx,
            move || kind.search_page(&server, &term, start),
            move |s, (start, page), w, cx| {
                if s.state.search.request != request {
                    return Ok(());
                }
                let Some(index) = s
                    .state
                    .search
                    .groups
                    .iter()
                    .position(|group| group.id == id)
                else {
                    return Ok(());
                };
                if page.items.is_empty() {
                    s.state.search.groups.remove(index);
                    s.search.read(cx).focus_handle(cx).focus(w, cx);
                    return Ok(());
                }
                let previous = &s.state.search.groups[index];
                let group = ResultGroup::new(
                    id,
                    kind,
                    previous.server.clone(),
                    previous.source_label.clone(),
                    page,
                    start,
                    cx,
                );
                if let Some(first) = group.handles.first() {
                    first.focus(w, cx);
                }
                s.state.search.groups[index] = group;
                Ok(())
            },
        );
    }

    fn search_action(
        &mut self,
        item: Item,
        play: bool,
        handle: &FocusHandle,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.state.search.return_focus = Some(handle.clone());
        self.remember_search();
        if play {
            self.play_item(item, w, cx);
        } else {
            self.open_item(item, w, cx);
        }
    }

    pub(in crate::ui) fn search_key(
        &mut self,
        key: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let preview_play = self.preview_play_focus.is_focused(w);
        let preview_details = self.preview_details_focus.is_focused(w);
        if visual_search(w) && (preview_play || preview_details) {
            let Some((item, handle)) = self.state.search.highlighted(w) else {
                return false;
            };
            match key {
                "right" if preview_play => self.preview_details_focus.focus(w, cx),
                "left"
                    if preview_details
                        && (item.playable() || item.kind == "Series")
                        && self.can_play_title(item) =>
                {
                    self.preview_play_focus.focus(w, cx)
                }
                "left" | "up" | "down" => handle.focus(w, cx),
                _ => return false,
            }
            return true;
        }
        if key == "tab" {
            self.state.search.hover = None;
        }
        if !matches!(key, "left" | "right" | "up" | "down" | "enter") {
            return false;
        }
        self.state.search.hover = None;
        let typing = self.search.read(cx).focus_handle(cx).is_focused(w);
        if typing && key != "down" {
            return false;
        }
        if matches!(key, "left" | "right") {
            for group in &self.state.search.groups {
                let columns = search_grid(group.kind, w).columns;
                let range = group.visible(columns);
                let Some(cards) = group.handles.get(range.clone()) else {
                    continue;
                };
                let start = group.start + range.start;
                let end = group.start + range.end;
                let page = match key {
                    "right"
                        if end < group.page.total_record_count
                            && cards.last().is_some_and(|f| f.is_focused(w)) =>
                    {
                        end
                    }
                    "left" if start > 0 && cards.first().is_some_and(|f| f.is_focused(w)) => {
                        start.saturating_sub(columns)
                    }
                    _ => continue,
                };
                self.search_page(group.id, page, w, cx);
                return true;
            }
        }
        if key == "right"
            && visual_search(w)
            && self.search_keyboard.is_none()
            && let Some((item, handle)) = self.state.search.highlighted(w)
            && handle.is_focused(w)
        {
            let can_play = (item.playable() || item.kind == "Series") && self.can_play_title(item);
            self.state.search.hover = Some(handle.clone());
            if can_play {
                self.preview_play_focus.focus(w, cx);
            } else {
                self.preview_details_focus.focus(w, cx);
            }
            return true;
        }
        let state = &self.state.search;
        // Row numbers correspond to the direct children of the scroll container (including headers).
        let mut rows = Vec::new();
        let mut y =
            usize::from(self.search_pending()) + usize::from(!state.progress.failures().is_empty());
        if !state.hero.is_empty() && !visual_search(w) {
            rows.push((y, &state.hero[..1 + usize::from(state.target.is_some())]));
            y += 1;
        }
        for group in &state.groups {
            y += 1;
            let range = group.visible(search_grid(group.kind, w).columns);
            if visual_search(w) {
                for i in range {
                    rows.push((y, &group.handles[i..i + 1]));
                    y += 1;
                }
            } else if !range.is_empty() {
                rows.push((y, &group.handles[range]));
                y += 1;
            }
        }
        let Some((_, first)) = rows.first() else {
            return false;
        };
        let place = rows
            .iter()
            .enumerate()
            .find_map(|(r, (_, h))| h.iter().position(|f| f.is_focused(w)).map(|c| (r, c)));
        let (r, c) = match place {
            None if typing || self.focus.is_focused(w) => {
                if key == "enter"
                    && self.focus.is_focused(w)
                    && let Some(item) = state.best.clone()
                {
                    let handle = first[0].clone();
                    self.search_action(item, false, &handle, w, cx);
                    return true;
                }
                (0, 0)
            }
            None => return false,
            Some(_) if key == "enter" => return false,
            Some((0, _)) if key == "up" => {
                self.search.read(cx).focus_handle(cx).focus(w, cx);
                return true;
            }
            Some((r, c)) => match key {
                "left" => (r, c.saturating_sub(1)),
                "right" => (r, c + 1),
                "up" => (r - 1, c),
                _ => ((r + 1).min(rows.len() - 1), c),
            },
        };
        let (row, handles) = rows[r];
        handles[c.min(handles.len() - 1)].focus(w, cx);
        self.state.scroll.scroll_to_item(row);
        true
    }
}

impl Library {
    pub(in crate::ui) fn search_pending(&self) -> bool {
        self.state.search.progress.pending()
            || self.search_delay.is_some()
            || self.state.search.request == 0
    }

    fn best_match(&self, item: &Item, w: &Window, cx: &Context<Self>) -> Div {
        let height = (f32::from(w.viewport_size().height) * 0.22).clamp(122., 178.);
        let width = (height * 16. / 9.).round();
        let state = &self.state.search;
        let details = state.hero[0].clone();
        let artwork_target = item.clone();
        let artwork_return = details.clone();
        let mut art = div()
            .id("best-art")
            .w(px(width))
            .h(px(height))
            .flex_none()
            .overflow_hidden()
            .relative()
            .rounded_lg()
            .cursor_pointer()
            .bg(rgb(SURFACE))
            .flex()
            .items_center()
            .justify_center();
        let image = self.artwork.get(item.landscape());
        art = if let Some(image) = image {
            art.child(
                img(image)
                    .size_full()
                    .rounded_lg()
                    .object_fit(ObjectFit::Cover),
            )
        } else if item.kind != "Episode"
            && item
                .landscape()
                .as_ref()
                .is_none_or(|k| self.artwork.failed(k))
        {
            art.child(catalog_poster::title_cover(item, width, height))
        } else {
            art.child(icon(VIDEO, 30.).text_color(rgb(MUTED)))
        };
        let art = art
            .child(div().absolute().inset_0().rounded_lg().bg(poster_scrim()))
            .border_1()
            .border_color(rgba(REST_EDGE))
            .hover(|s| s.border_color(rgba(HOVER_EDGE)))
            .tooltip(|w, cx| Tooltip::new("Open details").build(w, cx))
            .on_click(cx.listener(move |s, _, w, cx| {
                s.search_action(artwork_target.clone(), false, &artwork_return, w, cx)
            }));
        let kind = match item.kind.as_str() {
            "Series" => "TV show",
            "MusicVideo" => "Music video",
            other => other,
        };
        let mut info = vec![kind.to_owned()];
        if let Some(year) = item.production_year {
            info.push(year.to_string());
        }
        if let Some(genre) = item.genres.iter().flatten().next() {
            info.push(genre.clone());
        }
        let mut copy = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .items_start()
            .gap_1()
            .child(
                metadata_label(info.join("  ·  "), 12., MUTED)
                    .w_full()
                    .truncate(),
            )
            .child(
                title(item.name.clone(), if height < 140. { 23. } else { 29. })
                    .max_w(px(((f32::from(w.viewport_size().width) - 10.).min(1340.)
                        - 2. * CONTENT_GUTTER
                        - width
                        - 22.)
                        .max(40.)))
                    .line_clamp(2)
                    .text_ellipsis(),
            );
        let result = item.clone();
        let details_button = named_pill(
            "best-details",
            "Details",
            None,
            false,
            format!("Open details for {}", item.name),
        );
        let mut actions = div()
            .mt_1()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .child(
                accessibility::focus(details_button, &details)
                    .border_2()
                    .border_color(rgba(0))
                    .on_click(cx.listener(move |s, _, w, cx| {
                        s.search_action(result.clone(), false, &details, w, cx)
                    })),
            );
        if let Some(target) = &state.target {
            let mut context = Vec::new();
            if target.kind == "Episode" && item.kind == "Series" {
                context.push(target.name.clone());
            }
            if let Some(timing) = detail::episode_timing(target).0 {
                context.push(timing);
            }
            if !context.is_empty() {
                copy = copy.child(label(context.join("  ·  "), 14., TEXT).w_full().truncate());
            }
            let label = if target.kind == "Episode" {
                episode_play_label(target)
            } else if target.position() > 0 {
                "Resume".into()
            } else {
                "Play".into()
            };
            let name = if item.kind == "Series" {
                format!("{label} of {}", item.name)
            } else if target.kind == "Episode"
                && (target.parent_index_number.is_none() || target.index_number.is_none())
            {
                label.clone()
            } else {
                format!("{label} {}", item.name)
            };
            let target = target.clone();
            let handle = state.hero[1].clone();
            actions = actions.child(
                accessibility::focus(
                    named_pill("best-play", label, Some(PLAY), PillStyle::Primary, name),
                    &handle,
                )
                .border_2()
                .border_color(rgba(0))
                .on_click(cx.listener(move |s, _, w, cx| {
                    s.search_action(target.clone(), true, &handle, w, cx)
                })),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap_2()
            .pb_4()
            .w_full()
            .min_w_0()
            .child(section_heading("Best match", 18.))
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .overflow_hidden()
                    .flex()
                    .items_center()
                    .gap_4()
                    .child(art)
                    .child(copy.child(actions)),
            )
    }

    fn search_card(
        &self,
        group: &ResultGroup,
        index: usize,
        layout: CatalogGrid,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let g = group.id;
        let item = &group.page.items[index];
        let handle = group.handles[index].clone();
        let id: ElementId =
            SharedString::from(format!("search-result-{g}-{}", group.start + index)).into();
        let selected = handle.is_focused(w);
        let width = layout.card_width;
        let person = group.kind == SearchGroup::People;
        let return_handle = handle.clone();
        let play_item = item.clone();
        let play = cx.listener(move |s, _: &ClickEvent, w, cx| {
            cx.stop_propagation();
            s.search_action(play_item.clone(), true, &return_handle, w, cx);
        });
        let face = if person || matches!(group.kind, SearchGroup::Episodes | SearchGroup::Videos) {
            let key = if person {
                item.art(ArtKind::Poster)
            } else {
                item.landscape()
            };
            let mut pic = div()
                .relative()
                .w_full()
                .h(px(if person { width } else { width * 9. / 16. }))
                .overflow_hidden()
                .map(|d| {
                    if person {
                        d.rounded_full()
                    } else {
                        d.rounded_lg()
                    }
                })
                .bg(rgb(SURFACE))
                .flex()
                .items_center()
                .justify_center();
            if let Some(image) = self.artwork.get(key) {
                pic = pic.child(
                    img(image)
                        .size_full()
                        .object_fit(ObjectFit::Cover)
                        .map(|d| {
                            if person {
                                d.rounded_full()
                            } else {
                                d.rounded_lg()
                            }
                        }),
                );
            } else {
                pic = pic
                    .child(icon(if person { ACCOUNT } else { VIDEO }, 22.).text_color(rgb(MUTED)));
            }
            pic = pic.child(
                div()
                    .absolute()
                    .inset_0()
                    .when(!person, |d| d.bg(poster_scrim()))
                    .map(|d| poster_edge(d, selected, px(if person { width / 2. } else { 8. }))),
            );
            if !person {
                pic = pic.children(self.card_format_strip(item, &id, width, cx));
            }
            div()
                .relative()
                .child(face_motion::art_actions(
                    pic,
                    width,
                    if person { width } else { width * 9. / 16. },
                    selected,
                    item.playable().then(|| {
                        quick_play_button(&item.name, item.position() > 0, play).into_any_element()
                    }),
                ))
                .child(
                    title(item.name.clone(), 14.)
                        .mt_1()
                        .w_full()
                        .truncate()
                        .when(person, |d| d.text_center()),
                )
                .when(item.kind == "Episode", |d| {
                    d.child(
                        metadata_label(item.caption(), 12., MUTED)
                            .w_full()
                            .truncate(),
                    )
                })
        } else {
            let face = self.catalog_face(item, width, layout.poster, selected, play);
            face.children(self.card_format_strip(item, &id, width, cx))
        };
        let item = item.clone();
        accessibility::title_button(
            card_frame(face, width, id),
            &item,
            Some(handle.clone()),
            selected,
        )
        .track_focus(&handle)
        .tab_stop(true)
        .on_click(
            cx.listener(move |s, _, w, cx| s.search_action(item.clone(), false, &handle, w, cx)),
        )
    }

    // Use the previous view's cached art without mounting a second interactive
    // page or letting the search query reset the previous scroll handles.
    fn prior_artwork(&self, w: &Window) -> Option<std::sync::Arc<RenderImage>> {
        let previous = self.history.back.last()?;
        let item = match &previous.screen {
            Screen::Detail(item, _) | Screen::DownloadedTitle(item) => Some(item.as_ref()),
            Screen::Library(..) | Screen::Downloads => previous.wall.item(previous.selection),
            Screen::Discover => self.featured.get(self.hero),
            _ => None,
        }?;
        self.marquee_image(item, w)
            .or_else(|| self.artwork.get(item.landscape()))
            .or_else(|| self.artwork.get(item.art(ArtKind::LargePoster)))
            .or_else(|| self.artwork.get(item.art(ArtKind::Poster)))
    }

    fn search_result_row(
        &self,
        group: &ResultGroup,
        i: usize,
        selected: bool,
        w: &Window,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let item = &group.page.items[i];
        let handle = group.handles[i].clone();
        let art = self
            .artwork
            .get(item.landscape())
            .or_else(|| self.artwork.get(item.art(ArtKind::Poster)));
        let picture = div()
            .w(px(88.))
            .h(px(51.))
            .flex_none()
            .rounded_md()
            .bg(rgb(SURFACE))
            .flex()
            .items_center()
            .justify_center()
            .when(art.is_none(), |pic| {
                pic.child(
                    icon(
                        if item.kind == "Person" {
                            ACCOUNT
                        } else {
                            VIDEO
                        },
                        17.,
                    )
                    .text_color(rgb(MUTED)),
                )
            })
            .when_some(art, |pic, image| {
                let size = image.size(0);
                pic.child(
                    img(image)
                        .size_full()
                        .object_fit(if size.width < size.height {
                            ObjectFit::Contain
                        } else {
                            ObjectFit::Cover
                        })
                        .rounded_md(),
                )
            });
        let info = div()
            .min_w_0()
            .flex_1()
            .flex()
            .flex_col()
            .gap_1()
            .child(title(item.name.clone(), 15.).truncate())
            .child(metadata_label(catalog_preview::metadata(item), 12., BODY).truncate());
        let row = div()
            .id((SharedString::from(format!("search-result-{}", group.id)), i))
            .h(px(68.))
            .w_full()
            .my(px(2.))
            .rounded_lg()
            .flex()
            .items_center()
            .gap_2()
            .pr_2()
            .cursor_pointer()
            .when(selected, |d| d.bg(rgba(0xffffff13)))
            .hover(|d| d.bg(rgba(0xffffff19)))
            .child(div().w(px(3.)).h(px(32.)).rounded_full().bg(if selected {
                self.cinema_accent()
            } else {
                rgba(0)
            }))
            .child(picture)
            .child(info);
        let hover = handle.clone();
        let result = item.clone();
        accessibility::title_button(row, item, Some(handle.clone()), handle.is_focused(w))
            .track_focus(&handle)
            .tab_stop(true)
            .on_mouse_move(cx.listener(move |s, _, _, cx| {
                if s.state.search.hover.as_ref() != Some(&hover) {
                    s.state.search.hover = Some(hover.clone());
                    cx.notify();
                }
            }))
            .on_click(cx.listener(move |s, _, w, cx| {
                s.search_action(result.clone(), false, &handle, w, cx)
            }))
    }

    fn search_preview_actions(&self, item: &Item, handle: &FocusHandle, cx: &Context<Self>) -> Div {
        let state = &self.state.search;
        let best = state
            .best
            .as_ref()
            .is_some_and(|i| i.origin == item.origin && i.id == item.id);
        let target = if best { state.target.as_ref() } else { None }.unwrap_or(item);
        let mut actions = div().flex().items_center().flex_wrap().gap_2();
        if (target.playable() || target.kind == "Series") && self.can_play_title(target) {
            let text = if target.kind == "Episode" {
                episode_play_label(target)
            } else if target.position() > 0 {
                resume_at(target)
            } else {
                "Play".to_owned()
            };
            let play = named_pill(
                "visual-search-play",
                text.clone(),
                Some(PLAY),
                PillStyle::Primary,
                format!("{text} {}", item.name),
            );
            let target = target.clone();
            let origin = handle.clone();
            actions = actions.child(
                accessibility::focus(play, &self.preview_play_focus).on_click(cx.listener(
                    move |s, _, w, cx| s.search_action(target.clone(), true, &origin, w, cx),
                )),
            );
        }
        let details = named_pill(
            "visual-search-details",
            "Details",
            None,
            PillStyle::Glass,
            format!("Open details for {}", item.name),
        );
        let target = item.clone();
        let origin = handle.clone();
        actions.child(
            accessibility::focus(details, &self.preview_details_focus).on_click(cx.listener(
                move |s, _, w, cx| s.search_action(target.clone(), false, &origin, w, cx),
            )),
        )
    }

    pub(super) fn search_view(&self, term: &str, w: &Window, cx: &mut Context<Self>) -> Div {
        let split = visual_search(w);
        let highlighted = split.then(|| self.state.search.highlighted(w)).flatten();
        let input = accessibility::field(
            Input::new(&self.search).prefix(icon(SEARCH, 16.)),
            &self.search,
            "Search titles and people",
            false,
            cx,
        )
        .max_w(px(520.));
        let header = div()
            .px(px(CONTENT_GUTTER))
            .py_3()
            .flex()
            .items_center()
            .gap_4()
            .child(page_heading("Search", 24.).flex_none())
            .child(input)
            .child(div().flex_1())
            .child(
                glyph_button("On-screen keyboard", "\u{e765}").on_click(cx.listener(
                    |s, _, w, cx| {
                        if s.search_keyboard.is_some() {
                            s.back(w, cx);
                        } else {
                            s.open_search_keyboard(w, cx);
                        }
                    },
                )),
            );
        let header = header
            .child(
                glyph_button("Close Search", "\u{e711}")
                    .on_click(cx.listener(|s, _, w, cx| s.back(w, cx))),
            )
            .border_b_1()
            .border_color(rgba(0xffffff20));
        let mut body = div()
            .id("search-results")
            .track_scroll(&self.state.scroll)
            .overflow_y_scroll()
            .min_h_0()
            .flex_1()
            .px(px(if split { 12. } else { CONTENT_GUTTER }))
            .pb_4();
        if term.is_empty() {
            if !self.recent_searches.is_empty() {
                body = body.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .py_2()
                        .child(section_heading("Recent searches", 18.))
                        .child(
                            pill("clear-searches", "Clear history", None, false)
                                .h(px(26.))
                                .on_click(cx.listener(|s, _, w, cx| {
                                    s.recent_searches.clear();
                                    s.save_recent_searches();
                                    s.search.read(cx).focus_handle(cx).focus(w, cx);
                                    cx.notify();
                                })),
                        ),
                );
                let mut chips = div().flex().flex_wrap().gap_2();
                for (i, term) in self.recent_searches.iter().enumerate() {
                    let term = term.clone();
                    chips = chips.child(
                        pill(("recent-search", i), term.clone(), Some(SEARCH), false).on_click(
                            cx.listener(move |s, _, w, cx| {
                                s.search.update(cx, |input, cx| {
                                    input.set_value(term.clone(), w, cx);
                                    cx.emit(gpui_component::input::InputEvent::Change);
                                });
                                s.search.read(cx).focus_handle(cx).focus(w, cx);
                            }),
                        ),
                    );
                }
                body = body.child(chips);
            } else {
                body = body.child(empty_scene(
                    "Search your libraries",
                    "Start typing a title, series or person’s name.",
                    div(),
                ));
            }
        } else {
            let state = &self.state.search;
            if self.search_pending() {
                let status = if state.groups.is_empty() {
                    "Searching Jellyfin…"
                } else {
                    "Looking for more results…"
                };
                body = body.child(
                    label(status, 14., MUTED)
                        .relative()
                        .py_2()
                        .children(accessibility::status(status)),
                );
            } else if state.groups.is_empty() && state.progress.failures().is_empty() {
                body = body.child(empty_scene(
                    "No matching titles or people",
                    "Try a shorter title, another spelling or an actor’s name.",
                    div().child(
                        pill("clear-no-results", "Clear search", Some(SEARCH), true).on_click(
                            cx.listener(|s, _, w, cx| {
                                s.search.update(cx, |input, cx| {
                                    input.set_value("", w, cx);
                                    cx.emit(gpui_component::input::InputEvent::Change);
                                });
                                s.search.read(cx).focus_handle(cx).focus(w, cx);
                            }),
                        ),
                    ),
                ));
            }
            if !state.progress.failures().is_empty() {
                let message = state
                    .progress
                    .failures()
                    .iter()
                    .map(|(host, kinds)| format!("Couldn’t search {} on {host}.", kinds.join(", ")))
                    .collect::<Vec<_>>()
                    .join(" ");
                body = body.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .py_2()
                        .child(label(message, 14., MUTED).flex_1())
                        .child(
                            pill("retry-search", "Retry search", Some(REFRESH), false)
                                .on_click(cx.listener(|s, _, w, cx| s.refresh(w, cx))),
                        ),
                );
            }
            if !visual_search(w)
                && let Some(best) = &self.state.search.best
            {
                body = body.child(self.best_match(best, w, cx));
            }
            for group in &state.groups {
                let g = group.id;
                let layout = search_grid(group.kind, w);
                let mut heading = div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .pt_2()
                    .pb_1()
                    .child(section_heading(group.kind.label(), 19.).flex_none())
                    .child(metadata_label(
                        group.page.total_record_count.to_string(),
                        12.,
                        MUTED,
                    ))
                    .when(state.federated, |heading| {
                        heading.child(tip(
                            metadata_label(group.source_label.clone(), 12., MUTED)
                                .id(("search-source", g))
                                .min_w_0()
                                .max_w(px(240.))
                                .truncate(),
                            group.source().to_owned(),
                        ))
                    })
                    .child(div().flex_1());
                let visible = group.visible(layout.columns);
                let start = group.start + visible.start;
                let end = group.start + visible.end;
                for (show, start, glyph, tip_text) in [
                    (
                        start > 0,
                        start.saturating_sub(layout.columns),
                        PREV,
                        "Previous results",
                    ),
                    (
                        end < group.page.total_record_count,
                        end,
                        NEXT,
                        "Next results",
                    ),
                ] {
                    if show {
                        heading = heading.child(
                            tip(
                                div()
                                    .id((tip_text, g))
                                    .size(px(28.))
                                    .rounded_full()
                                    .bg(rgb(SURFACE))
                                    .flex()
                                    .justify_center()
                                    .items_center()
                                    .cursor_pointer()
                                    .child(icon(glyph, 13.)),
                                tip_text,
                            )
                            .on_click(
                                cx.listener(move |s, _, w, cx| s.search_page(g, start, w, cx)),
                            ),
                        );
                    }
                }
                body = body.child(heading);
                if visual_search(w) {
                    for i in visible {
                        let selected =
                            highlighted.is_some_and(|(_, handle)| *handle == group.handles[i]);
                        body = body.child(self.search_result_row(group, i, selected, w, cx));
                    }
                    continue;
                }
                let mut line = div().flex().gap(px(CATALOG_GAP)).pb_2();
                for i in visible {
                    line = line.child(self.search_card(group, i, layout, w, cx));
                }
                body = body.child(line);
            }
        }
        let mut results = div().w_full().min_w_0().min_h_0().flex_1().flex();
        if split
            && self.search_keyboard.is_none()
            && let Some((item, handle)) = highlighted
        {
            let actions = self.search_preview_actions(item, handle, cx);
            results = results
                .child(
                    div()
                        .h_full()
                        .flex_none()
                        .w(relative(0.44))
                        .flex()
                        .flex_col()
                        .child(body),
                )
                .child(self.visual_preview(item, actions, true, w, cx));
        } else {
            results = results.child(body);
        }
        let surface = div()
            .size_full()
            .max_w(px(1340.))
            .max_h(px(860.))
            .min_h_0()
            .min_w_0()
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded_xl()
            .bg(rgba(0x10151df5))
            .border_1()
            .border_color(rgba(0xffffff23))
            .capture_key_down(cx.listener(|s, event: &KeyDownEvent, w, cx| {
                if s.keypad_navigation(&event.keystroke.key, w, cx) {
                    w.prevent_default();
                    cx.stop_propagation();
                }
            }))
            .child(header)
            .children(
                self.search_keyboard
                    .map(|keys| self.search_keypad(keys, cx)),
            )
            .child(results);
        let mut overlay = div()
            .relative()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .flex()
            .items_center()
            .justify_center()
            .p(px(if split { 26. } else { 5. }))
            .overflow_hidden();
        if let Some(art) = self.prior_artwork(w) {
            overlay = overlay.child(
                img(art)
                    .absolute()
                    .inset_0()
                    .size_full()
                    .object_fit(ObjectFit::Cover),
            );
        }
        overlay
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .id("dismiss-search")
                    .bg(rgba(0x02040998))
                    .backdrop_blur(px(8.))
                    .on_click(cx.listener(|s, _, w, cx| s.back(w, cx))),
            )
            .child(reveal_panel(
                surface,
                "visual-search-reveal",
                point(px(0.), px(6.)),
                cx,
            ))
    }
}
