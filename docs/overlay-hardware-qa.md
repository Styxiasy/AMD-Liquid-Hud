# Overlay placement: real-hardware checklist

The placement code handles mixed DPI and multi-monitor setups, but it has not been checked on real Windows hardware in this repository's Linux workspace. Run this list on a Windows PC before trusting a release with a new placement change. Record the date, Windows build, GPU driver and results next to the version.

## Setup

- [ ] Two monitors with different scaling: primary at 100%, secondary at 125% or 150%.
- [ ] The secondary monitor placed to the left, right, above and below the primary in Windows display settings.
- [ ] One borderless fullscreen game, and one windowed game.
- [ ] Both an installed copy (Program Files) and a portable copy.

## Checks

- [ ] **Fit at 100%:** `F9` shows the strip in the chosen corner of the monitor with the game. No clipping, no empty transparent band.
- [ ] **Fit at 125% and 150%:** the strip is fully visible, keeps its margin from the screen edge, and does not grow or shrink unexpectedly.
- [ ] **Cross-monitor:** move the game to the other monitor with a different scale and press `F9` twice. The strip follows the monitor the game is on and lands in the chosen corner.
- [ ] **Corner cycle:** `F11` moves the strip through all four corners without leaving the screen or losing its size.
- [ ] **Size and opacity:** the Scale slider changes the strip size and the overlay window in one step; no stale band remains at the old size.
- [ ] **Click-through:** with Click-through on, clicks reach the game. `Ctrl + Alt + H` returns the cursor and the System switch updates.
- [ ] **Auto show/hide:** with "Show over running games" on, the strip appears when the game takes focus and hides when it loses focus.
- [ ] **Exclusive fullscreen:** the app warns that the strip is not visible and does not steal focus or flicker.
- [ ] **No focus steal:** toggling the strip with `F9` inside the game does not minimize the game or move the keyboard focus.
- [ ] **Negative coordinates:** with a monitor above or left of the primary, the strip still appears on the correct monitor.

## What to fix before shipping

Any check that fails on mixed DPI or negative coordinates blocks release. Attach the monitor layout and scale values to the report so the failure can be reproduced.
