# Research and scale evaluation

## What is worth testing on a personal library?

The strongest available signal for a viewer who deliberately adds what they intend to watch is the addition itself. The earlier account replay found three watched titles in positions 11–24 of the blended shelf in each timing mode. Reranking those 24 can improve top-ten placement while preserving the set of top-24 hits exactly. Three additional hits is an upper bound on that historical opportunity. The two timing modes overlap. Discounted gain at 24 can still fall when a relevant title moves down. [Account replay](ACCURACY.md)

| Direction | Evidence and applicability | Test or decision |
| --- | --- | --- |
| Local title-to-title evidence | Top Picks flattens seeded neighbour lists. An item supported by three distinct seeds can lose that information before the final sort. Reciprocal rank fusion combines evidence from a single item's rank in several lists. The original experiments evaluated document search. [Cormack, Clarke and Büttcher](https://cormack.uwaterloo.ca/cormack/cormacksigir09-rrf.pdf) | Build a list per watched seed using structured metadata available at the cutoff. Retain the three newest slots and the 24-title membership. Compare original order, newest-only order of those same titles and fused similarity. Log each gained and displaced hit. The simulation below exercises one implementation. |
| Distinct recurring interests | PinnerSage represents separate groups of past actions by real representative items and weights groups by recency and frequency. Its authors measured improved Pinterest engagement relative to a single decayed representation. [Pal et al.](https://cs.stanford.edu/people/jure/pubs/pinnersage-kdd20.pdf) | Compare a pooled profile, similarity to the latest title and similarity to several representative titles. Group past watches using rare shared tags, genre combinations and director credits. Require support from distinct completed titles before treating a group as recurrent. Test whether additional seeds even help among comparably recent additions. |
| Plot text and semantic similarity | Jellyfin has an optional overview. The standalone replay uses structured features and lacks overview text. A movie content study compared term, semantic and visual representations on MovieLens, while a hybrid session model incorporated pretrained plot embeddings with learned item representations. Their evaluations cannot establish next-watch accuracy for this account. [Bendouch et al.](https://doi.org/10.1016/j.is.2023.102243) · [GRU4RecBE](https://cdn.aaai.org/ojs/21651/21651-13-25664-1-2-20220628.pdf) | Measure usable overview coverage by media type and language before expanding the snapshot format. Compare local TF-IDF with structured tags on identical candidate sets. A fixed local encoder is a separate challenger. Keep absent text neutral, deduplicate editions and calculate document frequencies from the available catalogue at each cutoff. |
| Time since an addition and the last interaction | A two-hour-old and a two-month-old title can have adjacent ordinal ranks. Session-based research found nearest-neighbour heuristics competitive across multiple datasets. Netflix movie-rating research modelled both persistent and time-varying effects. Neither supplies a suitable decay constant for an individual Jellyfin account. [Ludewig et al.](https://arxiv.org/abs/1910.12781) · [Koren](https://doi.org/10.1145/1557019.1557072) | Compare a few preregistered broad add-to-watch delay bands against pure addition order. Estimate a choice rate with the still-eligible, unplayed titles of the same age as a denominator. Shrink sparse estimates toward the existing order and separate bulk imports. A timestamped first play or first episode is stronger evidence than a later replay of the same title. |
| Positive, uncertain and negative feedback | Implicit feedback research distinguishes confidence in an observation from preference. A watch supplies evidence without proving the viewer loved it. A title a viewer never encountered offers little evidence of dislike. Logged recommendations can also bias subsequent observations. [Hu, Koren and Volinsky](https://yifanhu.net/PUB/cf.pdf) · [Schnabel et al.](https://proceedings.mlr.press/v48/schnabel16.html) | Keep watched, explicitly liked, unplayed favourite, partially played, explicitly disliked and unknown states distinct. A user-confirmed personal addition can support immediate intent without training every title in a shared library as a favourite. If timestamped exposure becomes available, evaluate choices against items actually shown. |

### Provider ordering

The Jellyfin 10.11.1 similar-items controller applies genre and tag filters and requests a random sort. Assuming the first returned title carries the largest similarity score would assign evidence to a random position on that implementation. Construct deterministic local ranks, or verify the deployed provider's ordering before applying a positional model. An unordered list can still contribute membership once per distinct seed. Historical experiments need rankings captured at the prediction time or recomputed using metadata available then. [Version-pinned Jellyfin implementation](https://github.com/jellyfin/jellyfin/blob/v10.11.1/Jellyfin.Api/Controllers/LibraryController.cs#L731-L742)

The 10.11.1 query specifies random as its order key. Its source shows no primary similarity-score sort ahead of that key. Equal content matches therefore carry no documented provider tie order. The local seeded replay breaks equal similarities in the incoming shelf order. The production blend breaks equal addition dates by personalised rank, then by original catalogue position.

For a direct comparison, record the actual server version, endpoint, request time, seed, returned order and any enabled recommendation provider. Pick seeds strictly before a common cutoff and give both sources identical eligible canonical titles, permissions, duplicate handling and shelf size. Compare the raw server shelf with a local ranking on that candidate set; separately compare retrieval coverage against the full available catalogue. Report repeats of stochastic requests independently from later test cutoffs. A fresh server query after the observed play cannot reconstruct what that viewer would have received beforehand.

### Redundancy and novelty

Maximum marginal relevance balances a candidate's original relevance against its similarity to titles already selected. Its authors evaluated document retrieval and summarisation. On a Jellyfin shelf, first coalesce exact editions, then test a small redundancy penalty for similar stories, casts or franchises among the existing 24. A viewer deliberately queuing sequels could benefit from repetition, so record regressions in franchise-heavy sessions separately. [Carbonell and Goldstein](https://doi.org/10.1145/290941.291025)

Vargas and Castells distinguish several kinds of novelty and incorporate both rank and relevance into their evaluation. Report genre or topic coverage, similarity between recommended cards, and previously unseen creators alongside next-watch accuracy. A rarely represented genre can still be familiar to the viewer. A new library addition is an availability signal and can be a familiar title. Evaluate diversity as a secondary result, and retain target-level hits and discounted gain at 10 and 24 as the adoption criteria. [Vargas and Castells](https://castells.github.io/papers/recsys2011.pdf)

## Synthetic replay

The example generates 336 unique movie IDs, distributed across 12 latent topics, in batches of three per day. It shuffles catalogue order. Four deterministic seeds contribute 48 held-out choices each after 16 earlier choices. The cold-sparse scenario uses the first four choices per seed. Every query scores only the catalogue available before that choice. All methods receive the same known history and omit community vote totals. A reserved target cannot serve as a history seed.

For new additions, the generator chooses uniformly among its 12 newest eligible titles. For mixed intent, one of two topics is active for five choices at a time. On 80% of choices the generator samples from the eight newest eligible titles with that latent topic when available. Other choices follow the new-addition rule. The missing-metadata scenario masks about 70% of structured metadata records and half of the addition dates independently of the latent sequence. The duplicate-ID scenario inserts copies of half the rows under the same canonical IDs. Distinct provider aliases still require the host to resolve them.

The standalone `local-seeds` experiment ranks positions 4–24 within the blended shelf. Each of the eight most recent distinct positive seeds ranks candidates by the number of shared tags, directors and cast. A seed contributes reciprocal rank only where there is a match. The original order contributes a prior of the same scale. The example verifies top-24 set equality for each query and unique, previously unwatched IDs for every returned row. These are deliberately engineered stress cases. A latent topic even appears verbatim in the tags of unmasked titles.

| Scenario | Queries | Newest hits 10 / 24 | Personalised hits 10 / 24 | Blend hits 10 / 24 | Local-seed hits 10 / 24 |
| --- | ---: | ---: | ---: | ---: | ---: |
| New additions | 192 | 167 / 192 | 155 / 192 | 159 / 192 | 145 / 192 |
| Mixed intent | 192 | 74 / 111 | 81 / 122 | 80 / 121 | 94 / 121 |
| Mixed, missing metadata | 192 | 51 / 69 | 26 / 40 | 40 / 56 | 42 / 56 |
| Sparse, zero to three earlier plays | 16 | 12 / 12 | 0 / 0 | 8 / 8 | 8 / 8 |
| Mixed, duplicate canonical IDs | 192 | 74 / 111 | 81 / 122 | 80 / 121 | 94 / 121 |

Local seed fusion raised mixed-intent NDCG@10 from 0.2052 to 0.2323 and lowered new-addition NDCG@10 from 0.3980 to 0.3725. Recorded behaviour should decide when to use this signal. Retain the blend for self-curated recent additions until chronological evaluation demonstrates incremental value on fresh choices.

## Runtime and memory

The baseline fully sorted eligible dated titles to take three for a warm profile or up to 100 for a cold profile. The revised implementation retains the best eligible titles in a bounded heap. It preserves addition date, personalised tie-break and catalogue order. The extra selection storage grows with the number returned. Full-shelf scoring still examines the accessible catalogue. A stable-sort reference test exercises equal dates, absent and future dates, watched titles, hidden titles, duplicates, rank ties and selection sizes from 1 to 100.

Both builds use the same frozen crate source from commit `1d76ef9`, with only the bounded selection changed for the second build. Each generates a shuffled synthetic catalogue, up to 128 completed titles and a 24-card shelf with a 72-card reserve. Each measurement runs in a separate Windows x64 release process built with Rust 1.100.0. After one warm-up, each repetition builds a fresh catalogue and ranks it. Wall-clock latency ends with the ranked reserve, before checksum verification and drop. CPU covers the repeat loop including those small costs. Peak working set includes the executable, catalogue fixture, warm-up, allocators and the scoring state. It is a process measurement. The numbers exclude Jellyfin I/O, artwork, explanations and rendering, and small CPU readings have scheduler-tick granularity.

| Titles | Repetitions | Baseline blend refresh p50 / p95 ms | Bounded blend refresh p50 / p95 ms | CPU ms per refresh, before / after | Peak working set MiB, before / after |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 100 | 1,001 | 0.102 / 0.114 | 0.055 / 0.083 | 0.094 / 0.062 | 5.09 / 5.06 |
| 1,000 | 301 | 0.667 / 0.879 | 0.541 / 0.660 | 0.727 / 0.571 | 6.20 / 6.18 |
| 5,000 | 101 | 5.080 / 5.479 | 2.238 / 3.009 | 4.796 / 2.321 | 9.04 / 8.88 |
| 10,000 | 61 | 8.134 / 10.930 | 4.250 / 6.025 | 8.197 / 4.611 | 13.30 / 13.49 |
| 50,000 | 31 | 48.420 / 56.561 | 23.447 / 26.477 | 48.891 / 24.194 | 42.48 / 42.21 |

At 50,000 titles, constructing the catalogue took 6.04 ms at the median for the bounded blend, and ranking the row took 17.37 ms. Newest-first alone took 4.47 ms end to end. The personalised ranker took 23.94 ms and the cold-start blend took 5.23 ms. Local seed fusion took 35.29 ms, 35.28 ms CPU per refresh and 42.88 MiB of peak working set. The baseline and bounded versions produced equal full-reserve order digests in all 20 size-by-method comparisons of newest, personalised, warm and cold blends. Hit counts and NDCG matched across the synthetic sets, including the test-only local-seed model. Runtime and peak working set vary with the allocator and concurrent workloads.

### Combined candidate under concurrent build load

The combined candidate was measured separately while a Windows release build ran concurrently. Its results include the other ranking changes in this evaluation. They should be interpreted separately from the isolated selection speedup. The plain and explained blends returned the same complete order digest at every size. All 20 synthetic scenario × method summary rows matched the isolated run.

| Titles | Plain blend p50 / p95 ms | Explained blend p50 / p95 ms | Explained CPU ms / refresh | Explained process peak MiB |
| ---: | ---: | ---: | ---: | ---: |
| 100 | 0.085 / 0.111 | 0.103 / 0.131 | 0.125 | 5.05 |
| 1,000 | 0.699 / 1.472 | 0.705 / 1.250 | 0.831 | 6.11 |
| 5,000 | 3.016 / 3.436 | 3.048 / 4.768 | 3.404 | 8.98 |
| 10,000 | 5.854 / 8.737 | 5.884 / 7.517 | 6.148 | 13.14 |
| 50,000 | 32.030 / 34.410 | 31.881 / 32.981 | 31.754 | 42.37 |

At 50,000, the plain blend used 30.746 ms CPU per refresh versus 31.754 with reasons. The roughly 0.15 ms reversed difference in median wall time is smaller than the variation between runs. Reasons are computed for the ranked reserve of up to 72 entries; converting those reasons to display strings is outside this timing.

### Final-tree cross-check

With 50,000 titles, four successive fresh processes ran in baseline, final, final, baseline order on the same host. The two baseline median refreshes took 50.33 and 51.06 ms. The two final medians took 25.90 and 24.41 ms. All four produced the same full-reserve digest. In a separate five-size sweep, all 15 warm, cold and explained digests matched their reference orders. The 50,000-title explained median in that sweep was 55.77 ms and peak working set was 42.12 MiB, illustrating how absolute latency varies between runs. None of these timings include Jellyfin requests, image loading or frame presentation on a phone.

### Reproduction

In a regular checkout, use the example's release executable directly for resource measurement. The PowerShell 7 driver takes a compiled executable path. It waits for warm-up before reading CPU and measures peak memory before the worker exits. All input is generated locally.

```powershell
$manifest = 'crates/recommendations/Cargo.toml'
cargo build --release --locked --manifest-path $manifest --example synthetic_scale
$binary = 'crates/recommendations/target/release/examples/synthetic_scale.exe'
& $binary scenarios
& ./crates/recommendations/examples/measure_scale.ps1 -BenchmarkBinary $binary
```

The Rust example also runs directly on other platforms via `cargo run --release --locked --manifest-path crates/recommendations/Cargo.toml --example synthetic_scale -- scale blend 50000 31`. The command emits wall-time percentiles and a deterministic order digest. Set `CARGO_TARGET_DIR` to redirect compiled artifacts and adjust the executable path accordingly.
