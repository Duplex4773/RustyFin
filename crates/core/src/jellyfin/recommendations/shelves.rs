use super::*;
use rustyfin_recommendations::{Catalog, Constraint, Neighbours, Options, QualityPolicy};

fn fetch_neighbours(
    seeds: &[&str],
    neighbours: impl Fn(&str) -> Result<Vec<Item>> + Sync,
    cancelled: &AtomicBool,
) -> Result<Vec<(String, Vec<Item>)>> {
    let mut results = Vec::new();
    // At most three simultaneous Similar requests per account/kind. Completion order
    // doesn't affect either the seed order or the order within a provider response.
    for batch in seeds.chunks(3) {
        active(cancelled)?;
        std::thread::scope(|scope| {
            let mut jobs = Vec::new();
            for &id in batch {
                let fetch = &neighbours;
                jobs.push((id, scope.spawn(move || fetch(id))));
            }
            for (id, job) in jobs {
                let items = job
                    .join()
                    .expect("Similar worker panicked")
                    .unwrap_or_default();
                results.push((id.to_owned(), items));
            }
        });
    }
    active(cancelled)?;
    Ok(results)
}

fn theme_heading(recipe: &rustyfin_recommendations::Theme) -> String {
    recipe
        .anchors
        .iter()
        .chain(&recipe.flavors)
        .map(|c| match c {
            Constraint::Genre(names) | Constraint::Keyword(names) => names.join(" or "),
            Constraint::Country(name) => name.clone(),
            Constraint::Years(a, b) => format!("{a}–{b}"),
            Constraint::Runtime(name) => format!("{name} runtime"),
        })
        .collect::<Vec<_>>()
        .join(" · ")
}

impl Snapshot {
    fn catalog<'a>(&'a self, history: &'a [Interaction], now: i64) -> Catalog<'a> {
        Catalog::new(
            self.kind,
            &self.titles,
            history,
            now,
            Options {
                quality: QualityPolicy::LibraryWithoutVotes,
                ..Default::default()
            },
        )
    }

    pub(super) fn rows(
        &self,
        prefs: &HomePreferences,
        origin: &str,
        now: i64,
        neighbours: impl Fn(&str) -> Result<Vec<Item>> + Sync,
        fallback: impl Fn(&Item, Option<Vec<Item>>) -> Result<Vec<Item>>,
        cancelled: &AtomicBool,
    ) -> Result<Vec<Shelf>> {
        use ShelfKind::*;
        let history = self.history(prefs, origin);
        let catalog = self.catalog(&history, now);
        let enabled = |k| prefs.layout.visible(k);
        let picks = enabled(TopPicks) || enabled(per_kind(self.kind));
        let mut rng = rand::rng();
        let because = if enabled(BecauseYouWatched) {
            catalog.because_seeds(1, &mut rng)
        } else {
            vec![]
        };
        let mut seeds = because.clone();
        if picks {
            seeds.extend(catalog.top_seeds());
        }
        for (slot, signal) in [(LovedPicks, Signal::Loved), (LikedPicks, Signal::Liked)] {
            if enabled(slot) {
                seeds.extend(catalog.rated_seeds(signal));
            }
        }
        let mut seen = HashSet::new();
        let ids: Vec<_> = seeds
            .into_iter()
            .map(|seed| seed.id.as_str())
            .filter(|id| seen.insert(*id))
            .collect();
        let results = fetch_neighbours(&ids, neighbours, cancelled)?;
        let extended = self.with_new_neighbours(&results);
        let source = extended.as_ref().unwrap_or(self);
        let extended_history = extended.as_ref().map(|s| s.history(prefs, origin));
        let catalog = match &extended_history {
            Some(h) => source.catalog(h, now),
            None => catalog,
        };
        let mut related = Neighbours::new();
        for (seed, items) in results {
            let ids = items
                .iter()
                .filter(|i| accessible(i) && i.kind == jellyfin_type(self.kind))
                .filter_map(|i| source.index.get(&i.id))
                .map(|&i| source.titles[i].id.clone());
            related
                .entry(source.titles[source.index[&seed]].id.clone())
                .or_default()
                .extend(ids);
        }
        let history = extended_history.as_ref().unwrap_or(&history);
        let because = because.first().and_then(|seed| {
            let canonical = &source.titles[source.index[&seed.id]].id;
            history.iter().find(|h| &h.id == canonical)
        });
        let mut rows = Vec::new();
        if picks {
            let ranked = catalog.explained_top_picks(
                &related,
                24,
                prefs.recommendations == RecommendationMode::PersonalAdditions,
            );
            let mut heading = None;
            let mut items: Vec<_> = ranked
                .into_iter()
                .filter_map(|pick| {
                    let mut item = source.playable(pick.title)?;
                    item.recommendation_reason = pick.reason;
                    Some(item)
                })
                .collect();
            if items.is_empty() {
                let mut titles: Vec<_> = source
                    .titles
                    .iter()
                    .zip(&source.groups)
                    .filter(|(_, group)| {
                        std::iter::once(*group).chain(&group.copies).any(available)
                    })
                    .map(|(title, _)| title)
                    .collect();
                titles.sort_by_key(|t| std::cmp::Reverse(t.library_added_at));
                let fallback = catalog.fallback(
                    &titles.into_iter().map(|t| t.id.clone()).collect::<Vec<_>>(),
                    LIMIT * 3,
                );
                heading = Some("Unwatched in Your Library".to_owned());
                items = source.resolve(fallback);
                for item in &mut items {
                    item.recommendation_reason = Some(PickReason::UnwatchedLibraryFallback);
                }
            }
            // Per-kind and mixed views consume the same ranked reserve.
            if !items.is_empty() {
                let kind = per_kind(self.kind);
                if enabled(kind) {
                    if enabled(TopPicks) {
                        rows.push(Shelf {
                            kind: TopPicks,
                            custom_heading: heading.clone(),
                            items: items.clone(),
                        });
                    }
                    let media = if self.kind == MediaKind::Movie {
                        "Movies"
                    } else {
                        "Shows"
                    };
                    rows.push(Shelf {
                        kind,
                        custom_heading: heading.map(|_| format!("Unwatched {media}")),
                        items,
                    });
                } else {
                    rows.push(Shelf {
                        kind: TopPicks,
                        custom_heading: heading,
                        items,
                    });
                }
            }
        }
        let mut push = |kind, custom_heading, ranked| {
            let items = source.resolve(ranked);
            if !items.is_empty() {
                rows.push(Shelf {
                    kind,
                    custom_heading,
                    items,
                });
            }
        };
        if let Some(seed) = because {
            let item = &source.groups[source.index[&seed.id]];
            let verb = if seed.signal == Signal::Loved {
                "Loved"
            } else {
                "Watched"
            };
            push(
                BecauseYouWatched,
                Some(format!("Because You {verb} {}", item.name)),
                catalog.because(seed, &related, LIMIT),
            );
        }
        for (slot, signal) in [(LovedPicks, Signal::Loved), (LikedPicks, Signal::Liked)] {
            if enabled(slot) {
                push(slot, None, catalog.from_rated(signal, &related, LIMIT));
            }
        }
        if enabled(Creators) {
            push(Creators, None, catalog.from_creators(LIMIT));
        }
        if [CoreTheme, BlendTheme, DiscoveryTheme]
            .into_iter()
            .any(enabled)
        {
            for (i, recipe) in catalog.profile.themes(&mut rng).into_iter().enumerate() {
                let slot = if matches!(recipe.anchors.first(), Some(Constraint::Keyword(_))) {
                    DiscoveryTheme
                } else if i == 0 {
                    CoreTheme
                } else {
                    BlendTheme
                };
                if enabled(slot) {
                    push(
                        slot,
                        Some(theme_heading(&recipe)),
                        catalog.themed(&recipe, LIMIT),
                    );
                }
            }
        }
        if enabled(Rewatch) {
            push(Rewatch, None, catalog.rewatch(LIMIT, &mut rng));
        }
        if enabled(BecauseYouWatched)
            && !rows.iter().any(|r| r.kind == BecauseYouWatched)
            && let Some(seed) = history
                .iter()
                .filter(|h| h.played == Some(true) && h.signal != Signal::Disliked)
                .max_by_key(|h| h.last_watched)
        {
            active(cancelled)?;
            let item = &source.groups[source.index[&seed.id]];
            let cached = related.get(&seed.id).map(|ids| {
                ids.iter()
                    .map(|id| source.groups[source.index[id]].clone())
                    .collect()
            });
            if let Ok(items) = fallback(item, cached)
                && let Some(reason) = items.first().and_then(|i| i.shelf_context.clone())
            {
                let ids = items
                    .iter()
                    .filter_map(|i| source.index.get(&i.id))
                    .map(|&i| source.titles[i].id.clone())
                    .collect::<Vec<_>>();
                let items = source.resolve(catalog.fallback(&ids, LIMIT));
                if !items.is_empty() {
                    rows.push(Shelf {
                        kind: BecauseYouWatched,
                        custom_heading: Some(format!("Because You Watched {reason}")),
                        items,
                    });
                }
            }
        }
        Ok(rows)
    }
}
