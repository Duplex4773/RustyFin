# Integrating Discover recommendations

Windows and Linux consume the local recommendations crate through the shared desktop UI and core. Android uses its own pinned core revision. Its adoption requires a separate pin and lockfile update. The engine has no separate native library, model file or network service.

## From Jellyfin to the mixed shelf

1. Load one accessible movie or series snapshot per authenticated account on a worker. Keep the profile clock and local IDs together. Core pages items, merges provider aliases, rolls episodes into their series and requests Similar results once per distinct seed. A failed Similar request contributes an empty list. A superseded request cannot overwrite its replacement.
2. Use library creation time for addition recency. Set community rating when available and choose `QualityPolicy::LibraryWithoutVotes`. A server addition is catalogue metadata. The profile's Watch Later record, an unwatched favourite or an explicit like is personal evidence. Set `Interaction::played` on positive reactions when completion status is known. Resume offsets, completed plays and explicit dislikes keep a title outside new discovery. Core leaves Jellyfin's watch and favourite state untouched.
3. Use `Catalog::explained_top_picks(related, limit, personal_additions)` for the Top Picks reserve. Each `ExplainedPick` carries its title and optional `PickReason`. The legacy list-returning APIs remain available. The optional personal-additions setting pins up to three dated titles and combines the two ranks for the remaining dated positions. Default personalisation, personal additions and native Jellyfin settings retain their saved meanings.
4. Resolve each ranked canonical title to the first playable edition and its alternatives, retaining its origin and reason. An empty playable reserve can use the eligible, date-ordered fallback with an explicit library heading. Pass both per-kind reserves to `federation::ranked_shelves`. Core merges accounts, deduplicates per media kind, alternates movies and series and applies a single 24-card limit. Each contextual shelf keeps its own seed or recipe.
5. Desktop reads `Item::recommendation_reason` for a card tooltip. The structured enum and its English `caption()` are available through `rustyfin_core::jellyfin::recommendations`. Hosts can localise enum variants. Positive score explanations identify contributors to the per-kind score. A recent-addition explanation is reserved for the actual newest selection stage. Missing positive evidence yields `None`. An account fallback, a Watch Later admission and a community score have distinct explanations. These transient fields are skipped during Jellyfin DTO serialization.

| Shelf | Engine entry points |
| --- | --- |
| Top Picks, Movie Picks, Series Picks | `top_seeds`, `explained_top_picks`, `fallback` |
| Because You Watched or Loved | `because_seeds`, `because` |
| Based on What You Loved or Liked | `rated_seeds`, `from_rated` |
| Favourite Creators | `from_creators` |
| Theme shelves | `profile.themes`, `themed` |
| Watch It Again | `rewatch` |

Android adoption can map the structured reason's caption into the existing `HomeCard.reason` when no Featured caption applies. Use the ranks delivered by core unchanged. The bridge at the audited revision pins core to `6ed1199066f6312b0459c452767b1c9fb9647dc7`. This change leaves that pin with the platform owner.

The production adapter lives in `crates/core/src/jellyfin/recommendations` and its parent module. Regression fixtures exercise the normal rows and federation paths, including playable-edition backfill, failed neighbours, current versus superseded requests, old settings, feedback ownership and zero-play favourites. Run the locked commands in [the shared source handoff guide](../../CONTRIBUTING.md#preparing-a-shared-source-handoff). Replay methods and known limits are in [the accuracy report](ACCURACY.md).
