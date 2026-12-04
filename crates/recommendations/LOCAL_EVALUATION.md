# Testing whether Discover helps someone choose

This is a design for a future opt-in local experiment. This source change ships no recorder. Replay answers whether a later choice was predictable. Exposure is needed to learn whether a recommendation prompted a play. Selection and exposure both bias observational comparisons. [Schnabel et al.](https://proceedings.mlr.press/v48/schnabel16.html)

## Local controls and events

Each local profile has an independent default-off switch, pause/resume and a clear-history action. Disabling stops capture immediately and cancels pending writes. Clearing rotates the experiment key and deletes records, queued events and counters. Account deletion removes its records. In a federated shelf, record item-level events only for consenting owners in a consenting viewer session. A local retention cap of 30 days and 10,000 events per profile bounds storage. These values are proposed defaults.

| Event | Minimum fields and interpretation |
| --- | --- |
| Eligible visit | Random local visit ID, assigned arm and assignment probability, algorithm version, shelf and mode, time bucket. Capture every randomly assigned visit, including retrieval failures and visits ending without a selection. |
| Impression | Visit ID, owner-scoped keyed digest of canonical title, source and media kind, visible position after deduplication, first visible time bucket. Emit once per card after at least half its area is visible for one continuous second while foregrounded. Reflow, prefetch and an off-screen reserve do not qualify. |
| Detail open or direct play | Carry the impression/shelf token through the card action. Count an unlinked search or resume as a separate origin. A launch failure is a separate outcome. |
| Playback outcome | Record a confirmed first start and observed completion for the selected edition, joined locally to the originating card. Once per session. Aggregate a series by distinct title. Keep manual watched flags and automatic next episodes distinguishable. |
| Feedback and exit | Like, dislike, favourite, save, hide/dismiss and explicit undo have separate event kinds and timestamps. Record visit end and whether a selection occurred. Missing feedback remains unknown. |

Store bounded records on a worker using a local per-profile secret for item digests. Never capture titles, plot text, server addresses, credentials, stream URLs, exact watch position or raw Jellyfin IDs. Rotate keys when clearing. Only local summaries with a stated denominator appear in settings. Pausing, account switching, offline restarts, deleting the profile and replaying an interrupted write need explicit coverage before shipping any recorder.

## Controlled comparison

Freeze both algorithms, candidate rules, attribution window, outcome and stopping rule in advance. Start with a shadow comparison of eligible, hydrated lists to count visits on which the arms could differ. Then assign a participating profile's visits 1:1 within blocks of recommendation mode and broad time period. Use a stable assignment for the whole visit, including refresh and back navigation. Record its probability. Preserve actual shelf position, playable editions and available inventory in both arms. Each device keeps its own assignment and logs. A visitor switching device creates missing attribution.

The primary outcome is the fraction of assigned Discover visits with a directly attributed start of an unwatched title. Secondary outcomes are completions per assigned visit, explicit enjoyment, time to first selection, no-selection visits and unique back-catalogue discoveries. Include intent strata for already-saved/newly-added titles and older unsaved titles. A voluntarily answered “Would you have chosen this anyway?” is supplementary self-report. An attributed play alone does not establish discovery.

Report every assigned visit, per-arm exposure and denominators, the number of differing shelves, effect sizes and intervals clustered by profile or time block. Preserve no-click visits and document offline or missing outcomes. Monitor dismissals, repeated titles, playback failures and latency. For one household, label the findings as specific to those viewers. If there are too few differing visits, retain the incumbent and report the uncertainty. Repeated exposure across visits can carry over, so compare a blocked longer-period assignment as a sensitivity check. Neither historical replay nor selected-only click rates establish a causal effect.
