# WinKnife demo (Remotion)

Renders the README film: `assets/demo/demo.gif` (the one people see) and `assets/demo/demo.mp4` (the same cut in 1080p60, which the GIF links to). Dev-only: nothing here ships in the app or the Tauri bundle.

```bash
cd demo
npm ci
npm run studio         # live preview
npm run render:mp4     # out/demo.mp4, 1920x1080, 60 fps
npm run render:frames  # out/frames, every third frame at the README's width
npm run render:gif     # out/demo.gif, 832x468, 20 fps, from those frames
```

`out/` is gitignored; copy the approved files to `assets/demo/`. Empty `out/frames` first when the film got shorter. Keep the GIF under 8 MB and the MP4 under 15 MB.

The GIF has one palette for the whole film. `render:gif` therefore counts a crop of the note's colour buttons (frames 272–280) extra, or those small bright colours turn grey. When the note shot moves, move that `trim` and `crop` too.

## Scenes

`src/Demo.tsx` holds the shots and when each one starts. The shot list and the rules for the words on screen are in `docs/DEMO-SCRIPT.md`.

- `src/Sky.tsx` is the app's own engraved sky (`src/lib/skyEngraving.ts`). It stands still: a moving sky repaints the whole GIF on every frame.
- `src/Take.tsx` plays a recorded piece of the UI and draws the pointer over it from the recorded track, so the pointer stays sharp at any zoom.
- The last frame is the first one again, so the loop has no seam.

Judge the GIF at the size it has on GitHub (about 830 px wide), not the Remotion preview.

## Film the UI again (after a UI change)

The takes in `public/clips/` are the real frontend, built from this repository and run in headless Chrome on a fake backend (`capture/mock.js`). The app itself never starts, so no monitor, taskbar, wallpaper, file or note of the machine is read or changed. Every name, path and size in frame is invented in `mock.js`.

```bash
npm run build                          # in the repository root, writes build/
cd demo
node capture/scenes.mjs                # all takes, or name some: clean note map
```

`WINKNIFE_BUILD` points at another build folder and `CHROME` at another Chrome. A take is stepped by hand at 60 frames per second, so it is smooth on any machine. `capture/lib.mjs` has the camera and the pointer, `capture/scenes.mjs` what happens in each take. A take writes its clip to `public/clips/` and its pointer track to `src/clips/`.

## Licence

Remotion is free for individuals, teams of up to 3 and non-profits (`remotion.config.ts` sets `free-license`). The headline font is Archivo (OFL-1.1). See `docs/LISANSLAR.md`.
