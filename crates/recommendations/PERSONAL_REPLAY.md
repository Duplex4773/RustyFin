# Replaying mixed Discover shelves

Run `personal_replay` on local, pseudonymised data. The `mixed` option gives movies and series a shared budget of ten or 24 cards. The default benchmark evaluates a separate shelf for each media kind. Both use the crate's actual Top Picks ranking API. The mixed baseline uses the same movie-first interleave as the shared Discover adapter.

```powershell
cargo run --release --locked --manifest-path crates/recommendations/Cargo.toml --example personal_replay -- target/recommendation-evaluation/personal validation at-play mixed
cargo run --release --locked --manifest-path crates/recommendations/Cargo.toml --example personal_replay -- target/recommendation-evaluation/personal test at-play mixed
```

Use `midnight` for a snapshot made at the start of each UTC day. Use `at-play` to include additions made that day strictly before the first observed watch. Events sharing the prediction timestamp stay together. Every cutoff uses the then-available titles and prior interactions. The first 60% of eligible mixed cutoffs form the validation set. A minimum of four distinct previous played titles across movies and series is required. Each candidate set competes for the same positions regardless of the next watch's media kind.

### Local input

The two required files are headerless UTF-8 with tab-separated columns. IDs may be pseudonyms. Times are UTC Unix seconds.

- `titles.tsv` contains media kind (`Movie` or `Series`), canonical title ID, library addition time, release year, community rating on a ten-point scale, runtime in minutes, genres, tags, billed cast, directors and countries. Feature lists are comma-separated keys. An empty field denotes missing metadata. The default replay ignores snapshot ratings because they lack observation times. Append `--snapshot-ratings` to run a separate sensitivity comparison using them. No vote-count field is read.
- `events.tsv` contains media kind, canonical title ID, interaction time and an optional action, defaulting to `watched`. Other actions are `favourite`, `unwatched-favourite` when unplayed status was known then, and `saved` for an explicit personal save. Only record an action if its occurrence time is known.

First observed watches are the targets. A server import date goes in `titles.tsv`. The example namespaces IDs by media kind for mixed rows.

Three optional headerless UTF-8 files refine availability and enable additional comparisons.

- `availability.tsv` contains media kind, canonical title ID and earliest known playable time. For a series, supply the first locally playable episode's arrival. Both this time and the title's addition must precede a query. Ranking still uses the title's actual library addition date. When the playable time is unavailable the title's addition is the availability proxy.
- `seasons.tsv` contains a canonical series ID, season number, and the UTC Unix timestamp when the first episode was locally playable, separated by tabs. Each qualifying season greater than one can renew the addition date used by one freshness control after that season becomes available. The series must already be eligible.
- `terms.tsv` contains media kind, canonical title ID, and a comma-separated list of synopsis tokens, separated by tabs. Pseudonymous tokens are sufficient. Use the same token key across documents and preserve repeated terms. Validation compares TF-IDF cosine similarity to the last observed watch using either synopsis words or tags. It uses sublinear term frequency and document frequencies fitted to the library at each cutoff. Missing seed terms preserve the baseline order. These two exploratory variants run on validation only.

### Interpret the comparisons

The primary control alternates the two per-kind personalised-additions rankings. Other controls include full-library newest-first and alternation of the standard personalised ranker. Full-pool reciprocal-rank fusion gives each ranked source a contribution of `1 / (10 + one_based_rank)`. The historical kind mix allocates positions according to distinct past watches with four pseudo-starts per media kind.

The fixed-shelf ablations change only the order of the existing 24. They test chronological order, equal positional weights, a two-to-one age weight after a recent addition versus a two-to-one taste weight after a quiet week, and conditional choice frequencies in coarse addition-age bands. The repeat-penalty variant adds three rank positions to a card that appeared in the preceding simulated top ten. It uses its own earlier output, including preceding validation cutoffs. Repetition measures ranking stability. Measuring fatigue requires real impressions and feedback. The recent-match ablations test one latest watched seed, either on the mixed top 24 or separately before interleaving.

Results include pooled target hits and cut-off-level NDCG at 5, 10 and 24, reciprocal rank at 24, retained baseline hits at 10 and 24, successive top-ten overlap and the number of distinct primary genres at 24. For a hit rate, average the indicator that a cutoff has at least one hit. Keep chronology when estimating uncertainty. An optional paired bootstrap can resample UTC dates while keeping the competing models' results together. Query timestamps and detailed outputs belong with the private inputs.

The benchmark evaluates the titles surviving in the available snapshot. Current metadata can differ from historical metadata. Jellyfin's last-played fields can reflect repeated plays. Across trials, the same timestamped watch can appear in both timing schedules. Server-neighbour lists, impressions and playback sources require their own as-of records.
