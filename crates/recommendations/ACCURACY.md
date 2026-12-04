# Predicting which movies a viewer will like

## December 2026 decision

Keep the current personal-additions order for a viewer who intentionally adds titles to watch. On this single account the incumbent was the strongest of the personalised, global newest-first and validation-selected age-weighted methods below. Predictions used a shared shelf size, withheld the future movie/series label, and omitted both vote counts and present-day community ratings. The snapshot cannot establish what the community rating was at a past cutoff. Hits count the held-out targets present in the shelf. NDCG rewards earlier positions.

| Mixed shelf, immediately before the recorded play | Hits@10 of 16 | Hits@24 of 16 | NDCG@10 | NDCG@24 |
| --- | ---: | ---: | ---: | ---: |
| Personalised, alternating kinds | 6 | 7 | .226 | .241 |
| Global newest eligible additions | 5 | 7 | .218 | .246 |
| Current personal-additions blend, alternating kinds | **7** | **8** | **.263** | **.278** |
| Validation-selected age-weighted blend | 6 | 8 | .239 | .268 |

At midnight UTC, 11 held-out targets were already available. The current blend recovered 6 at ten and 6 at 24, versus 3 and 5 for newest-first. The age-weighted method recovered 4 and 6, and lowered NDCG@10 from .289 to .184. The age rule was frozen on the original validation snapshot and also led the fixed-membership variants when validation was repeated without undated ratings. The paired daily-bootstrap 95% intervals for the change in NDCG@10 were [−.094, +.054] at play and [−.197, −.029] at midnight. These timing modes overlap. Only one eligible discovery in the refreshed history occurred after the previous evaluation period. A gain on these windows cannot establish future lift.

| Frozen recent-title similarity challenger | Evaluated users | Incumbent NDCG@10, no votes | Challenger | Paired difference, 95% interval |
| --- | ---: | ---: | ---: | --- |
| MovieLens 100K | 94 | .0438 | .0518 | +.00806 [+.00299, +.01441] |
| MovieLens 1M transfer | 1,114 | .0600 | .0590 | −.00097 [−.00293, +.00096] |

The same rule improved 100K with votes and gave an inconclusive result on 1M with votes. It preserved top-24 membership by construction. Applying it within each kind on the personal at-play replay retained seven top-ten hits in aggregate, gained one and lost one, and lowered mixed NDCG@10 from .263 to .208. In the strict at-play validation, the incumbent reached .352 NDCG@10, plot TF-IDF .319, and tag TF-IDF .348. Almost every current title had a synopsis. Text coverage alone did not improve this last-watch reranker. None became the default. These experiments used local data and added no inference dependencies.

Two production changes have different evidence. An unstarted positive title with no matching metadata was previously unretrievable. A regression fixture now verifies that its eligible playable copy appears with the right reason and disappears after playback starts. The refreshed account had no unplayed favourite with a timestamped later outcome for estimating accuracy lift from this fix. Separately, bounded selection cut isolated median refresh time at 50,000 titles from 48.42 ms to 23.45 ms with identical order for all tested warm and cold reserves. Interleaved runs on the final tree confirmed 24.41–25.90 ms against 50.33–51.06 ms at baseline.

- [MovieLens baselines, retrieval, signal ablations and transfer](MOVIELENS.md)
- [Personal mixed-shelf replay](PERSONAL_REPLAY.md)
- [Synthetic stress tests, CPU and peak working set](RESEARCH.md)
- [Engine audit and research priorities](AUDIT.md)
- [Proposed opt-in exposure experiment](LOCAL_EVALUATION.md)

## Earlier evaluation protocol

The figures below reproduce the earlier protocol. Its 632-user evaluation and the stricter global chronological benchmark above use different populations and evaluation windows.


The standalone crate ranks Top Picks and recommendations from loved or liked seeds using the viewer's history relative to the accessible library. If drama describes most of the library, watching dramas provides little evidence of a preference. A viewer who repeatedly chooses mysteries from a library with few mysteries provides a stronger signal. Release years contribute similarly, with nearby years sharing evidence across decade boundaries.

The ranker smooths each feature with eight library-equivalent observations. Release-year weights fall linearly to zero at a distance of eight years. When vote counts are available, community scores are averaged with a 20-vote prior. The taste weight interpolates from 0.24 to 0.05 as vote-count coverage increases. Credits, tags and countries still contribute when the server supplies them. Explicit ratings of 1–4 on a ten-point scale map to `Disliked`, carry negative profile evidence, and are ineligible as positive seeds.

## Top Picks replay

Both crate versions ran the same end-to-end replay over MovieLens 100K. A hit is a recommended movie the viewer subsequently rated four or five stars out of five. Recall@24 is the fraction of eligible later-liked movies recovered in the first 24 cards, averaged per viewer. NDCG@24 gives more credit for hits nearer the top. Larger values are better. [GroupLens data description](https://files.grouplens.org/datasets/movielens/ml-100k-README.txt) · [Harper and Konstan, dataset citation](https://doi.org/10.1145/2827872)

| Available feedback | Community vote counts | Previous NDCG@24 | Revised NDCG@24 | Previous Recall@24 | Revised Recall@24 |
| --- | --- | ---: | ---: | ---: | ---: |
| Favourites and watches | Missing | 0.0122 | 0.0549 | 1.99% | 7.39% |
| Favourites and watches | Available | 0.0406 | 0.1031 | 4.24% | 12.29% |
| Explicit ratings | Missing | 0.0130 | 0.0548 | 2.17% | 7.49% |
| Explicit ratings | Available | 0.0443 | 0.1011 | 4.68% | 12.04% |

The comparison covers 632 evaluation viewers and 6,990 eligible later-liked movies across their histories. For favourites and watches without vote counts, the gain in mean Recall@24 was 5.40 percentage points. A paired bootstrap over viewers gave a 95% interval of 4.41–6.37 points (5,000 resamples, seed 8765). Of recommended cards that subsequently received any rating, 553 of 750 received four or five stars with the revised ranker, compared with 136 of 198 previously. The latter fraction measures only cards with a known outcome.

## What explained the gain

Testing on the previous retriever's candidate pool isolated the effect of changing the ranking. With favourites, watches and vote counts, community rating alone with a 20-vote prior achieved 0.0815 NDCG@24. Adding personal genre preference yielded 0.0916, personal release-year preference yielded 0.0958, and both together yielded 0.1034. Full-crate figures above also reflect sampling and candidate selection.

A control substituted the other viewers' collective genre and release-year preferences for the individual's preferences, using only events preceding that person's cutoff. Without vote counts, this population control achieved higher NDCG@24 than the individual ranker on the same candidate pool (0.0613 versus 0.0553), while recovering fewer later-liked titles (6.16% versus 7.44% recall). With vote counts, individual preferences led on both measures. The shipped ranker uses only the accessible catalog, community metadata and the current user's signals.

The research comparison included content-based nearest neighbours using genre and decade vectors, and a regularized per-user rating model. In the favourites-plus-votes validation condition, their NDCG@24 values were 0.0732 and 0.0843 respectively. Personal genre and release-year frequencies reached 0.1001 on the same validation users and candidates. The next distinct signal to test is agreement among several seed recommendations, weighted by their rank within each provider list. Testing that idea requires provider-ranked neighbours at the prediction cutoff. [Content-based nearest-neighbour method, Ferrari Dacrema et al.](https://doi.org/10.1145/3298689.3347058) · [Reciprocal rank fusion, Cormack et al.](https://cormack.uwaterloo.ca/cormack/cormacksigir09-rrf.pdf)

## Reproduce

1. Obtain MovieLens 100K and unpack `u.item` and `u.data` into the same directory. The archive used here had SHA-256 `50d2a982c66986937beb9ffb3aa76efe955bf3d5c6b761f4e3a7cd717c6a3229`. [MovieLens 100K archive](https://files.grouplens.org/datasets/movielens/ml-100k.zip)
2. Run the example from the RustyFin checkout, supplying the extracted directory. It writes one CSV row per viewer and signal configuration.

```powershell
cargo run --release --locked --manifest-path crates/recommendations/Cargo.toml --example accuracy_replay -- target/recommendation-evaluation/movielens/ml-100k > scores.csv
```

3. To reproduce the table, average each metric per configuration over evaluation viewers. Hash the decimal user ID as UTF-8 with SHA-256 and interpret its first four bytes as a little-endian unsigned integer. A remainder of zero modulo three assigns a viewer to model selection (279 viewers). The other two remainders assign evaluation viewers (632). The example also runs against the earlier crate API for a paired comparison.

For each viewer, the cutoff is the timestamp at the 80% position of their sorted rating history. All events sharing that timestamp are held out. Only earlier events supply history, community ratings, vote counts and movie availability. Each evaluated viewer has at least five prior ratings and one eligible later positive. Favourites are simulated from five-star ratings. The explicit-rating run supplies the original ratings on a ten-point scale. The replay calls `Catalog::top_picks` through its public API, using genres and release years and an empty provider-neighbour map.

MovieLens records rating times and lacks playback outcomes, actual Jellyfin library membership, series, cast and complete exposure histories. These results measure later-rated movies in this dataset. Establishing the effect on a live Jellyfin shelf requires a separate replay or user experiment with its available metadata and candidates.

## Personal Jellyfin replay without vote counts

Top Picks and rated-seed rows can also learn how recently titles entered this viewer's library when they chose them. At each usable past play, the ranker compares the chosen title's addition date with the dates of the titles already available then. A viewer who consistently watches new additions gets a positive adjustment for newer titles. A viewer who seeks out older additions can learn the opposite preference. Release year and library addition date are independent signals.

The adjustment needs four distinct dated, positive, played-history entries with usable addition dates. It shrinks short histories toward neutral, treats tied addition dates equally, and ignores plays before a reimport date or after the snapshot clock. The original ranking remains available naturally when addition dates are missing.

The `personal_replay` example accepts local, headerless, UTF-8 TSV files. Opaque identifiers suffice.

- `titles.tsv` has eleven columns in this order: media kind (`Movie` or `Series`), canonical title ID, library addition time, release year, community rating on the ten-point scale, runtime in minutes, genres, tags, cast, directors, and countries. Times are UTC Unix seconds. Each feature list uses comma-separated keys. An empty field denotes missing metadata. The example always leaves vote counts unset.
- `events.tsv` has media kind, canonical title ID, UTC Unix seconds, and an optional `watched` or `favourite` event type. `watched` is the default. Collapse episodes to the series ID and coalesce alternate editions by provider identity. Include a favourite event only when the time of that action is known. A snapshot's favourite flag alone cannot establish that it preceded a historical cutoff.

```powershell
cargo run --locked --release --manifest-path crates/recommendations/Cargo.toml --example personal_replay -- target/recommendation-evaluation/personal validation --snapshot-ratings
cargo run --locked --release --manifest-path crates/recommendations/Cargo.toml --example personal_replay -- target/recommendation-evaluation/personal test --snapshot-ratings
```

By default each query ranks titles present before midnight UTC, excluding the viewer's earlier known interactions. Its targets are newly observed titles that day. Passing `at-play` after `test` or `validation` instead takes the snapshot immediately before the recorded event, so the library can include same-day additions. Events with identical timestamps share a cutoff. Availability and training both require timestamps strictly earlier than the cutoff. Four earlier catalog titles with interactions are required. In each timing mode the earliest 60% of eligible cutoffs, rounded down separately for movies and series, form the selection set. The remaining cutoffs form the evaluation set. The program reports hits and NDCG at 10 and 24 for all three methods, plus the number of original personalised top-24 hits each method retained. All methods share the same snapshot, cutoff, watch exclusions and empty provider-neighbour map.

Jellyfin's last-played field can place a repeat play later than the original viewing. An episode's last-played field has the same limitation when deriving the earliest observed series play. Catalog metadata is a present-day snapshot of titles still available. Treat a small replay as evidence about that account's observed choices.

### Blending newest additions with personalised Top Picks

For a viewer who adds titles they intend to watch, `Catalog::top_picks_for_personal_additions` takes the newest three eligible titles across the library. Within the original personalised shelf it gives equal weight to a title's ordinal position by taste and by addition date. It fills the remaining places in that order, removing duplicates and keeping the original reserve for backfill. The personalised order breaks addition-date ties. Cards with missing or future dates keep their positions during rank fusion and cannot receive a newest-first slot. Both candidate selection and scoring ignore vote totals.

On the earlier midnight cutoffs, promoting three newly added titles recovered six of 16 targets in the top ten and kept all eight of the original top-24 hits. Restricting the blend to reshuffling the original shelf recovered five in the top ten. Promoting five also recovered six, with lower mean NDCG@10 than promoting three (0.273 versus 0.280). The three-slot rule was fixed before the later-cutoff comparison below.

| Evaluation cutoff | Ranking | Hits in first 10 | Hits in first 24 | Mean NDCG@10 | Mean NDCG@24 |
| --- | --- | ---: | ---: | ---: | ---: |
| Midnight, 10 targets | Personalised | 4 | 8 | 0.199 | 0.290 |
| Midnight, 10 targets | Newest first | 6 | 7 | 0.353 | 0.377 |
| Midnight, 10 targets | Blend | 6 | 9 | 0.354 | 0.426 |
| At play, 16 targets | Personalised | 8 | 12 | 0.351 | 0.409 |
| At play, 16 targets | Newest first | 10 | 12 | 0.447 | 0.476 |
| At play, 16 targets | Blend | 10 | 13 | 0.448 | 0.490 |

The blend retained every original top-24 hit in both evaluations. Three new admissions can displace a personalised title on a future shelf. The two timing modes overlap and should be interpreted separately. This replay used one account with no marked favourites and previously studied history. The at-play cutoff approximates the moment of choice using recorded playback timestamps. NDCG is averaged across cutoffs, while hits are pooled over observed target titles.

## Research priorities for predicting the next watch

The viewer personally adds titles they intend to watch. The question for this library is which of those titles they will start next. All proposed experiments use one account and exclude community vote counts.

### Where better ordering could help

Comparing the saved results one cutoff at a time shows that newest-first and the blend recovered **the same ten** of 16 at-play targets in the top ten. Both missed the same six. Three of those appeared at positions **19, 23 and 24** in the blend. The other three fell outside all three methods’ top 24. Each cutoff had a single target and 53–167 eligible titles of its media kind. These findings come from the existing replay.

| Next-watch outcome | Count | Experiment it informs |
| --- | ---: | --- |
| Already in the blend’s top ten | 10 | Track which existing hits each challenger keeps or loses. |
| At positions 11–24 | 3 | Reorder the same shelf. Three additional top-ten hits are the retrospective ceiling. |
| Outside the shelf | 3 | Record the target’s position in the reserve and whether it passed candidate selection. Compare against scoring every eligible title. |

### Experiments in priority order

1. **Test which title wins among equally recent additions.** Hold the three newest slots and all 24 title IDs fixed. For positions 4–24, measure how closely each candidate matches the last distinct title watched. Weight shared directors and tags by how rare they were in the library at that cutoff. Compare this with a separate signal for similarity to *other* recently added titles. Exclude the candidate itself and cap the influence of a bulk import or a single series. If either signal helps, a pairwise ranking model can learn one weight from earlier choices among titles of similar addition age. Give each watch equal training weight across its comparisons. Choosing one title first leaves the others available as future positives. Fossil combined sequential patterns with long-term tastes across many users. Bayesian Personalized Ranking supplies the pairwise objective. The single-user metadata adaptation is a hypothesis. [Fossil](https://cseweb.ucsd.edu/~jmcauley/pdfs/icdm16a.pdf) · [Bayesian Personalized Ranking](https://proceedings.mlr.press/r7/rendle09a.html)

2. **Measure how long an addition stays urgent.** The current recency model learns the fraction of the library that was newer when a title was watched. A film can rank newest the night it arrives and six weeks later. Group eligible choices into broad age bands and compare the frequency of first plays with how many unwatched choices were available in each band at the same cutoffs. Pool sparse bands. Test whether the balance between freshness and taste should change after a quiet week or a burst of additions. A monotonically decreasing age score alone produces the same order as newest-first. Research on item age in MovieLens and delayed feedback in advertising motivates this experiment. Neither study measured watch-after-add behaviour here. [Huang et al. on item age](https://arxiv.org/abs/2111.12481) · [Yoshikawa and Imai on delayed outcomes](https://arxiv.org/abs/1802.00255)

3. **Keep evidence from distinct interests.** Top Picks currently merges similar-title lists and discards the number of seeds that nominated a candidate. Build deterministic local lists for a few representative watched titles from distinct interests. Give a candidate credit for a strong match to one interest and test whether support from a second independent seed adds value. Compare against the existing pooled profile and against the single recent-watch signal above. PinnerSage represents interests with representative items. Reciprocal rank fusion combines positions from independently ranked lists. Their original evaluations were at Pinterest and in document retrieval. For the three off-shelf misses, score the full eligible library with the same features to isolate the cost of the current retrieval filters. [PinnerSage](https://cs.stanford.edu/people/jure/pubs/pinnersage-kdd20.pdf) · [Reciprocal rank fusion](https://cormack.uwaterloo.ca/cormack/cormacksigir09-rrf.pdf) · [YouTube’s candidate-generation and ranking stages](https://research.google/pubs/deep-neural-networks-for-youtube-recommendations/)

   The replay supplies an empty similar-title map. Reconstruct local lists using metadata available at the cutoff. The server endpoint’s order depends on its implementation. Jellyfin 10.11.1 requested random order after filtering on genres and tags. Version 12.4 delegates to a manager using the library’s provider configuration. Verify the provider before assigning a score to a server list position. [Jellyfin 10.11.1 implementation](https://github.com/jellyfin/jellyfin/blob/v10.11.1/Jellyfin.Api/Controllers/LibraryController.cs#L731-L749) · [Jellyfin 12.4 implementation](https://github.com/jellyfin/jellyfin/blob/v12.4/Jellyfin.Api/Controllers/LibraryController.cs#L786-L799)

4. **Keep an unwatched intention eligible and recognise when it changes.** In the crate, every ID in the interaction history is excluded from discovery. Passing an unwatched personal addition as an `Added` interaction would remove the very title the viewer wants to watch. Keep the timestamp of a request or save on the candidate, track completion separately, and allow a positively marked unwatched title to compete on an intent-based shelf. Use library arrival as a proxy when it reflects this viewer’s additions. Netflix also promotes a saved show when a new season becomes available. Test this separately for a previously unstarted series, using its first playable episode of the new season as of the cutoff. The existing replay has only the series creation date and the account snapshot had no favourites. Those two effects need additional observations. [Netflix My List](https://help.netflix.com/en/node/10523)

Plot descriptions are a later content experiment if director and tag coverage proves sparse. RustyFin already exposes the Jellyfin overview, while the standalone replay omits it. Measure coverage first, then compare a simple word-based similarity against structured metadata. A movie study using plot embeddings evaluated multi-user MovieLens data. A local encoder would earn its extra cost only by beating the simpler control here. [Movie plot embedding study](https://cdn.aaai.org/ojs/21651/21651-13-25664-1-2-20220628.pdf)

### How to decide

- Use the initial fixed-shelf experiment to test placement. Compare the current blend, newest-first across the eligible library, and newest-first ordering of the same 24 with the same three pinned slots. Freeze one challenger before collecting fresh chronological outcomes. Report gained and lost top-ten hits by cutoff, mean NDCG@10 and NDCG@24, and retention of the current blend’s top-24 hits. Fixed membership protects top-24 hit count. NDCG@24 can still fall when a hit moves down. Use the full eligible pool for evaluation. Sampled alternatives can change which method appears to win. [Krichene and Rendle](https://research.google/pubs/on-sampled-metrics-for-item-recommendation/)
- Benchmark the proposed mixed movie-and-series shelf at common cutoffs. The current replay knows whether the ensuing watch is a movie or a series. Compare alternating the two separately ranked lists with global newest-first and a challenger, giving each ten total places. Keep the per-kind results for media-specific shelves.
- Playback history measures whether a ranker anticipated a choice. If the eventual question is whether the shelf helped the viewer choose, record the visible cards, positions and originating shelf on future visits, including visits with no play. Timestamped first starts would also improve on Jellyfin’s last-played approximation. With one viewer, report the actual number of decisions on which competing rankings disagreed. [Schnabel et al. on selection bias](https://proceedings.mlr.press/v48/schnabel16.html)
