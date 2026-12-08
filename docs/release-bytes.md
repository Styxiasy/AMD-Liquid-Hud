# A rebuild is not the same file

Compiling the same source twice does not produce the same installer. The NSIS installer and the program embed a build timestamp and the version resource, so two runs on two machines give two files with different sha256 digests. That is why a digest is only ever true of the exact file that was published, and why re-running a build is never a way to refresh a release: the re-run produces different bytes, and the publish step will not replace bytes that are already published.

The publish step enforces that. When a release already carries its installer, it applies the notes from `docs/release-notes/<tag>.md` and then compares the rebuilt installer's sha256 with the published one. If they match it uploads nothing. If they differ it prints both digests, leaves the release untouched, and fails the build, so a person decides instead of a re-run quietly changing what someone already downloaded.
