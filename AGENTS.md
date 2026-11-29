# RustyFin publishing rules

The GitHub publishing chat owns remote pushes, tags, releases and uploads. Follow the [publishing workflow](CONTRIBUTING.md#github-publishing) and [release privacy checks](CONTRIBUTING.md#release-builds-and-privacy).

Before pushing source, check every newly reachable commit with the release tool and review the actual diff, filenames, media metadata and public Git identities. Publish only the requested refs.

Build public packages from the exact commit with the release tool. Recheck the exact final package after signing and before upload. Treat failed or unavailable checks as a release blocker. Keep private scan markers, credentials, logs, debug sidecars and signing keys local.
