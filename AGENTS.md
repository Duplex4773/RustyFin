# RustyFin publishing rules

Main / Windows, Linux and Android can build and test binaries and packages privately using their platform development workflows. Local test builds may be unsigned where the platform allows it. Use Android debug signing for installable local APKs.

Git Control owns remote pushes, tags, releases and uploads. It runs the [release privacy checks](CONTRIBUTING.md#release-builds-and-privacy) on source and packages headed to GitHub, including public previews. Follow the [publishing workflow](CONTRIBUTING.md#github-publishing).

Main / Windows always uses the shared three-part `VERSION`. Increment its patch for every Main / Windows fix, including Windows-only fixes. Linux and Android adopt that base and reserve a fourth component for their own hotfixes on an unchanged base. Report both exact commits and the resulting version in each hotfix handoff.

Before pushing source, check every newly reachable commit with the release tool and review the actual diff, filenames, media metadata and public Git identities. Publish only the requested refs.

Build public packages from the exact commit with the release tool. Recheck the exact final package after signing and before upload. Treat failed or unavailable checks as a release blocker. Keep private scan markers, credentials, logs, debug sidecars and signing keys local.
