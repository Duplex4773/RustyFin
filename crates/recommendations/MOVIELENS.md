# MovieLens chronological evaluation

Keep the current Top Picks default. Giving extra weight to the latest positive watch improved placement on MovieLens 100K, then produced little change on the larger MovieLens 1M transfer test. Reordering the first 24 preserved every original hit at that depth. Neither dataset records actual Jellyfin additions, shelf impressions or a viewer's reason for starting a title.

## Results

Each cell shows the incumbent followed by the frozen challenger. Recall and NDCG are averaged over viewers. Each viewer contributes one ranking per method and vote condition.

| Test | Vote counts | NDCG@5 | NDCG@10 | NDCG@24 | Recall@5 | Recall@10 | Recall@24 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 100K | Missing | .0424 → .0493 | .0438 → .0518 | .0550 → .0582 | .0139 → .0145 | .0241 → .0279 | .0567 → .0567 |
| 100K | Available | .0947 → .1127 | .0996 → .1117 | .1134 → .1230 | .0361 → .0526 | .0710 → .0748 | .1321 → .1321 |
| 1M | Missing | .0568 → .0583 | .0600 → .0590 | .0630 → .0632 | .0081 → .0083 | .0164 → .0161 | .0367 → .0367 |
| 1M | Available | .1507 → .1481 | .1416 → .1422 | .1356 → .1356 | .0205 → .0203 | .0349 → .0364 | .0745 → .0745 |

| Test | Counts | Mean change in NDCG@10 | Paired 95% interval | Users improved / tied / worse |
| --- | --- | ---: | --- | --- |
| 100K | Missing | +.00806 | +.00299 to +.01441 | 14 / 75 / 5 |
| 100K | Available | +.01201 | +.00029 to +.02520 | 24 / 57 / 13 |
| 1M | Missing | −.00097 | −.00293 to +.00096 | 130 / 828 / 156 |
| 1M | Available | +.00065 | −.00218 to +.00350 | 229 / 640 / 245 |

MovieLens 100K contributed 94 test viewers and 1,554 later-liked titles across their individual histories. The rows retained all 90 baseline hits without vote counts and all 164 with counts. MovieLens 1M contributed 1,114 viewers and 55,836 later likes. The corresponding retained totals were 1,551 and 3,044. In the missing-count condition, 100K catalogue coverage was 19.9% and mean intra-list diversity was 0.763. On 1M they were 32.1% and 0.673. Head reordering keeps those measures fixed. The 1M result includes 91 viewers with 5–19 earlier ratings, 340 with 20–99 and 683 with at least 100. The 100K test includes just four viewers with 5–19 earlier ratings.

The tables of all benchmark methods include hit rate at 5, 10 and 24, reciprocal rank, target retention, retrieval recall, novelty, within-shelf repetition and catalogue coverage. [Aggregate results](MOVIELENS_RESULTS.csv) · [Paired differences](MOVIELENS_PAIRED.csv)

## Protocol

Archive `1d76ef9c17dcbf8bd4b563d5e8ce9b2e148dfcfc` reproduced the existing `accuracy_replay` on 632 evaluation viewers with 6,990 eligible later positives. Without counts, favourites and watches yielded NDCG@24 of .05485 and Recall@24 of .07390. With counts they yielded .10313 and .12287. Explicit feedback yielded .05482/.07491 and .10110/.12040, respectively. Extracting the shared 100K parser produced byte-identical per-viewer CSV output. These numbers use the original per-viewer cutoff and hash split described in ACCURACY.md.

The new experiment uses common chronological windows. On 100K the 60th-percentile event timestamp marks the start of validation and the 80th percentile marks the start of the final test. Validation outcomes stop strictly before that second boundary. The 1M transfer test starts at its own 80th percentile. Within each window, rank once per viewer at the opening cutoff. Include viewers with at least five earlier ratings and at least one subsequent four- or five-star rating of an eligible unseen movie. Some viewers may participate at both 100K cutoffs. The final window contains only later events. Hold all events sharing the cutoff timestamp on the outcome side. The validation set had 111 eligible viewers, 1,511 titles and 1,656 later positives. The test catalogues contained 1,616 and 3,662 movies.

A movie is available after its first public rating. Build candidate availability, community means and optional counts from the prefix ending strictly before the cutoff. Remove the viewer's own contribution from community metadata on their historical titles. No later rating, frequency or inferred availability is used in a ranking. All earlier ratings are watch proxies and a five-star rating also acts as a favourite. Unrated items have unknown outcomes. Edition mappings, actual exposures, series, plot, cast and requested dates are unavailable. MovieLens users often supply several ratings together, so a latest rating can be an imperfect approximation of a latest watch. Tied event times for the recent seed resolve by lexical item ID.

The missing-vote condition omits counts on every title. Community mean rating remains available. In the separate vote-backed condition, community quality uses the incumbent's 20-vote shrinkage for comparable quality-only and metadata methods. The catalogue-popularity control can use earlier rating counts only in that condition. Evaluation-side novelty always uses earlier frequencies because it describes the returned shelf.

## Selection and ablations

On 100K validation the strongest fixed-membership challenger on NDCG@10 in both vote conditions used the last positive seed. It improved the missing-count result from .0446 to .0509 and the vote-backed result from .1087 to .1235. We froze it at that point, before scoring the 100K final or the 1M transfer test. All candidate settings remain in the evaluator for replication. Test results from other settings are descriptive.

The challenger uses squared inverse-document-frequency weights for genre cosine, with a smooth release-year agreement factor from 0.5 to 1.0 when both years are available. Sort the incumbent head by similarity to the latest dated positive title. Then sort by twice the incumbent ordinal position plus the similarity position, breaking ties in incumbent order. The helper returns the actual seed, similarity and old/new ranks for each positive-score promotion. A title outside the shelf cannot enter through this method.

| 100K validation variant | NDCG@10 without counts | NDCG@10 with counts |
| --- | ---: | ---: |
| Incumbent candidate filtering and scoring | .0446 | .1087 |
| Full catalogue with incumbent scoring | .0383 | .1025 |
| Latest positive within incumbent shelf, 2:1 rank weights | .0509 | .1235 |
| Closest of six distinct positive seeds within shelf, 2:1 | .0431 | .1195 |
| Closest of six distinct positive seeds within shelf, 1:1 | .0440 | .1185 |
| Personal community-rating calibration within shelf, 2:1 | .0475 | .1078 |
| Full catalogue with six-seed similarity alone | .0245 | .0245 |
| Full catalogue with community quality and nearest seed | .0000 | .0958 |
| Full catalogue with quality, nearest seed and calibration | .0014 | .0980 |

The full-retrieval control passes every eligible title through the incumbent retrieval interface. The downstream score, genre cap and exclusions still apply. The original retriever already admitted 98.79% of eligible held-out positives on average on 100K and 93.36% on 1M. Admitting the remainder lowered missing-count test NDCG@10 from .0438 to .0415 on 100K and from .0600 to .0541 on 1M. The calibration ablation smooths the viewer's chosen community-rating histogram against the catalogue distribution. The multi-seed variant selects up to six non-redundant recent positive examples and takes the strongest match. The primary-genre ordering and the use of stable public movie IDs can affect ties.

The deterministic random control, community quality control and conventional content similarity use the same full eligible pool. A proxy recently-added control ranks by first observed public rating. A separate proxy blend supplies that date to the existing additions API. First observation on a ratings website has no implication that a person acquired the title on that date. We also evaluate the existing blend with missing dates, which reproduces the vote-free incumbent ordering on these datasets. A historical Jellyfin provider-neighbour control requires contemporaneous provider results and is unavailable here.

With count metadata, popularity alone reached NDCG@10 of .1357 on 100K test and .2136 on 1M. It covered only 9.1% and 6.4% of the available catalogues. Future-rating recovery rewards movies that people got around to rating. It cannot establish that a shelf helped people discover something. In the missing-count condition, quality alone reached .0020 and .0005 on the same tests. Counts are unnecessary for the experimental recent-match signal.

## Measurement and reproduction

The public per-user CSV contains ordered cards, targets and candidate-stage counts for each method. The report computes exact metrics on the full eligible catalogue. MRR@24 uses the reciprocal position of the first relevant card and zero for a miss. Catalogue coverage divides distinct recommended movies by all titles observed before the cutoff. Diversity is the mean Jaccard distance across pairs with known genre sets, averaged over shelves. Repetition is the fraction of those pairs with identical genre sets. Novelty averages negative base-two log frequency under earlier ratings. Top-24 retention counts only the actual incumbent targets that a challenger also recovered. Paired 95% percentile intervals resample viewers with replacement 2,000 times using seed 8765. They describe uncertainty for each cohort without adjusting for multiple metrics or selection on validation.

Single-process release runs of all benchmark arms, reading the data and writing per-user predictions, took 0.91 seconds for the 100K test and 22.64 seconds for 1M on the evaluation Windows host. Observed peak working sets were 15.2 and 77.7 MiB. CPU time sampled every 40 ms was 0.80 and 21.36 seconds, or approximately 87% and 94% of one core over each process lifetime. On 100K the median missing-vote incumbent took 486 µs including profile construction. Adding the recent-seed rerank brought it to 583 µs. On 1M the figures were 981 and 1,203 µs. These durations are descriptive host measurements and exclude fetching metadata or rendering a shelf.

Download and extract the original releases from GroupLens. The 100K ZIP SHA-256 is `50d2a982c66986937beb9ffb3aa76efe955bf3d5c6b761f4e3a7cd717c6a3229`. The 1M ZIP SHA-256 is `a6898adb50b9ca05aa231689da44c217cb524e7ebd39d264c56e2832f2c54e20`. [MovieLens 100K](https://grouplens.org/datasets/movielens/100k/) · [MovieLens 1M](https://grouplens.org/datasets/movielens/1m/)

Run from a normal checkout with the standalone crate manifest, or from an independent copy of that crate. Use paths to the extracted directories containing the rating and title files. The first pair of commands reproduces 100K selection. The remaining pairs reproduce the independent evaluations. The reporting script needs only Python's standard library.

```powershell
$manifest = "crates/recommendations/Cargo.toml"
$report = "crates/recommendations/examples/support/movielens_report.py"
cargo run --release --locked --manifest-path $manifest --example movielens_evaluation -- target/recommendation-evaluation/movielens/ml-100k validation | Set-Content -Encoding ascii 100k-validation.csv
python $report target/recommendation-evaluation/movielens/ml-100k 100k-validation.csv 100k-validation
cargo run --release --locked --manifest-path $manifest --example movielens_evaluation -- target/recommendation-evaluation/movielens/ml-100k test | Set-Content -Encoding ascii 100k-test.csv
python $report target/recommendation-evaluation/movielens/ml-100k 100k-test.csv 100k-test
cargo run --release --locked --manifest-path $manifest --example movielens_evaluation -- target/recommendation-evaluation/movielens/ml-1m test | Set-Content -Encoding ascii 1m-test.csv
python $report target/recommendation-evaluation/movielens/ml-1m 1m-test.csv 1m-test
```
