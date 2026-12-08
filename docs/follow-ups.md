# Follow-ups

- **Remove the "Keep the 2.8.0 release on its own build" step** from `.github/workflows/build-windows.yml` (3.1.3). The 2.x releases were deleted on 2026-12-08, so the step has nothing to act on. It is `continue-on-error`, so it does no harm until it is removed.
