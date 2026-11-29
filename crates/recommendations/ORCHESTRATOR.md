# Integrate personalized recommendations into RustyFin Discover

Implement the feature end to end in the current RustyFin checkout. The tested Rust library is in `crates/recommendations`. Add `rustyfin-recommendations` as a path dependency, update the root Cargo lockfile, and use the crate for scoring and row selection. Keep the crate's MIT notice with the implementation. Use RustyFin naming throughout. Inspect the working tree first and build on the in-progress Discover and Home settings changes.

## Connect Jellyfin

Use the crate's ranked outputs directly. Include the full accessible library for the selected media kind so the newest eligible additions can reach the shelf. Leave `Title::votes` unset and select `QualityPolicy::LibraryWithoutVotes`. When a source offers explicit personal ratings, convert to the ten-point scale and call `Signal::from_history` to preserve dislikes.

Populate `Title::library_added_at` from Jellyfin's `DateCreated` as UTC Unix seconds. Keep it optional. Supply the user's actual `LastPlayedDate` for watched titles. The ranker uses those two dates to learn whether the viewer tends to pick recent additions or back-catalog titles. A favourite with no recorded play still contributes to the taste profile.

For this viewer, adding a title expresses an intention to watch it. Use `Catalog::top_picks_for_personal_additions(&related, 24)` for their Top Picks. The method gives the first three places to the newest eligible additions and then blends addition order with personalised rank. Keep this choice scoped to viewers who curate their additions. For other users of a shared server, use `Catalog::top_picks` unless they choose the same behaviour.

Keep a newly added, unwatched title eligible by recording its library arrival on `Title::library_added_at`. The crate excludes every ID supplied in interaction history from discovery, so synthesising an `Added` interaction for each library arrival would empty the shelf. Use actual favourite status as profile evidence and preserve the account's existing playback and favourite state during verification.

Build one shared recommendation snapshot per Jellyfin server, signed-in user and media kind. Start from `Server::shelf_query` in `src/jellyfin/discover_shelves.rs`, the `Item`, `UserData` and `Person` models in `src/jellyfin.rs`, and the existing history, favourite and similar-title queries in `src/jellyfin/featured.rs`. Supply both history metadata and eligible candidate metadata to `Catalog::new`. Only titles the current user can open on that server belong in the candidate pool.

- Use a canonical account-local title ID for each movie or series. Resolve provider aliases and alternate editions to that ID before scoring, and retain a mapping back to playable Jellyfin items. Roll episodes up to their series, keeping the latest interaction time. Distinct episodes watched within a series count as one title for creator recurrence. Count a series rewatch only when title-level evidence supports it.
- Map actual favourites to `Signal::Loved`, explicit positive feedback such as “more like this” to `Liked` within its intended scope, completed plays to `Watched` and resume progress to `InProgress`. `Added` requires a user save. Catalog membership alone supplies no training evidence. Supply one current interaction per canonical title. An account with no interactions has an empty history.
- Read play count and last-played time when available. Convert Jellyfin ticks to seconds by dividing by 10,000,000. A resume offset represents partial progress. A finished title may have a zero resume offset. Preserve a genuine played flag/count in that case. Set `Interaction::played` from authoritative completion information so a saved, unplayed favourite can train the profile and stay out of “Watch it again”. Keep community ratings in `Title::rating`.
- Map ordered genres, tags where available, billed actors, directors, year, country and runtime to `Features`. Use consistent keys, deduplicate people within a credit role and resolve keys to display names for headings. Use per-episode runtime for series when available. Keep missing features empty. Use the existing Jellyfin connection alone.

## Deliver the Discover shelves

| Shelf | Crate API | App behavior |
| --- | --- | --- |
| Top Picks | `top_seeds`, `top_picks_for_personal_additions`, `top_picks` | Choose the viewer's ranking mode as described above. Both methods return up to three times the requested display count, capped at 100. Resolve playable items and apply the existing 24-card shelf limit. |
| Because you watched / loved | `because_seeds`, `because` | Use the chosen seed's actual title and signal in the heading. Reuse the existing Because You Watched shelf and its Jellyfin fallback. |
| Based on what you loved | `rated_seeds(Loved)`, `from_rated` | Resolve neighbours for up to ten loved titles. |
| Based on what you liked | `rated_seeds(Liked)`, `from_rated` | Resolve neighbours for the liked bucket independently. Hide the row when that signal is unavailable. |
| From your favourite creators | `from_creators` | Use recurring directors and billed cast. The crate handles its small-history director fallback. |
| Genre and theme rows | `profile.themes`, `themed` | Resolve each recipe into a readable heading and stable shelf slot. A sparse profile may yield fewer than three rows. |
| Watch it again | `rewatch` | Use the crate's 180-day cooldown, all-recent fallback and ranked sampling. These cards open the user's existing watched titles. |

Fetch each distinct seed's neighbours once using `Server::similar_titles`, preserving the provider's order. Translate the response into `Neighbours` and include those items in the snapshot used to render the rows. A viewer who curates their additions can receive the method's newest-first row before their first play. If Top Picks returns empty, pass an eligible local feed to `fallback` and use its corresponding heading. Suppress empty personalised rows. Rank movies and series independently, then use `interleave` for mixed shelves. Choose seeds and theme recipes once per refresh so repainting or navigating back preserves the row title and contents.

## Fit the existing home pipeline

Wire the rows through `ShelfKind` and `Server::home_items` in `src/jellyfin/catalog.rs`, `HomeFeed` and `home_shelves` in `src/jellyfin/federation.rs`, and the background request lifecycle in `src/ui/home.rs`. Use the existing shelf renderer, item actions and origin routing. Extend `src/preferences.rs` and `src/ui/screens/home_settings.rs` for the new optional rows with backward-compatible defaults and ordering. Preserve existing preferences, resume behaviour, and Featured feedback scope. Keep each dynamic heading paired with its own seed or recipe when combining accounts.

Page the candidate/history reads, request lightweight fields in batches, share the loaded snapshot across enabled rows and bound neighbour fetches. Use the existing request generation and cancellation checks. A slow server or a failed neighbour query must allow successful shelves to render. Refresh the snapshot after relevant play-state or feedback changes, and discard it when the account changes. Keep cross-server copy grouping and playback origin intact.

## Verify the implementation

For a fixed Jellyfin fixture, compare the actual displayed per-kind Top Picks IDs and order with the standalone crate, including removal of unplayable entries and backfill from its reserve. The published replay used an empty `Neighbours` map. Exercise that case and a separate case with similar-title results. For a mixed shelf, verify one 24-card limit across both media kinds. The accuracy figures in `ACCURACY.md` apply to per-kind shelves. Keep the later research proposals as future experiments.

Run the crate tests and the application's normal locked test/build commands. Add focused adapter and home-feed tests for a favourite with zero plays, a completed movie with zero resume ticks, multiple episodes of one series, absent votes, hidden items, two accounts with colliding local IDs, old saved layouts and superseded requests. Exercise a card from each available row through its normal detail/play action. Report the files changed, checks run, and any live-server or UI checks still outstanding.

```powershell
cargo test --locked --manifest-path crates/recommendations/Cargo.toml
cargo test --locked
cargo build --locked
```
