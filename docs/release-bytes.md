# A rebuild is not the same file

Compiling the same source twice does not produce the same installer. The NSIS installer and the program embed a build timestamp and the version resource, so two runs give two files with different sha256 digests. A digest is therefore only true of the exact file that was published, and a re-run is never a way to refresh a release. Three builds of the same source produced 313eb6ba, 13cf140d and 3ccf2043, which is why only the published one has a digest worth quoting.

The publish step has three cases, and only the first can mean something went wrong:

- **No release for this version.** It publishes the installer and the portable exe. If that fails, the build fails, because a build that cannot publish did not finish its job.
- **The release exists and the rebuilt installer matches it byte for byte.** It applies the notes from `docs/release-notes/<tag>.md` and uploads nothing.
- **The release exists and the rebuilt installer differs.** It still applies the notes, because the notes come from a committed file and are the intended state of the page, then prints both digests and a line saying the release is already published and its bytes are frozen. Nothing is uploaded. The build stays green, because nothing went wrong: this is what an unchanged version looks like when it is rebuilt.

The state it prints after every case carries `isDraft` and `isPrerelease`, and names the latest release on the repository, so a release that slipped to draft, or stopped being the latest, is visible in the log.
