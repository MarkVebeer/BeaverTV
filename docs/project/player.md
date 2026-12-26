# Player

How `tv-player` is used, and what the license of mpv asks for, is in [its README](../../crates/tv-player/README.md). This is about the decisions around it.

## Decisions

- **Videos play inside the app's window**, not in one of mpv's own. mpv draws into a child window (`--wid`), the app keeps the keyboard and passes the buttons on, those of a controller too.
- **YouTube and Jellyfin each have their own mpv that waits.** The first plan was one for both, but mpv cannot unload a script, and the two control bars would disturb each other.
- **mpv is not part of the code.** The installer brings the unchanged build of the mpv project, version 0.42.0. The app needs 0.39 or newer.
- **The graphics card decodes** what it can, everywhere. The processor takes over what it cannot. The log says for every video which one it was.
- **Quality in Jellyfin works like in Jellyfin's own web client.** A more clever way without a wait was planned and dropped, because it was too much for what it gave.
- **Upscaling, Match frame rate and Audio passthrough are off at first.**

## Learned

- mpv 0.42 loads from the net with libcurl, which ignores `stream-lavf-o`, and so also our "try again after 403". That is why the app sets `curl-enabled` to no. `ytdl_hook-all_formats` is off too (2026-12-23).
- Subtitle files beside a film go through `PlayOptions::subtitles`, not through mpv's `sub-files`. With `sub-files` mpv waits for the time limit of every dead address before the video starts (2026-12-22).
- When `display-fps-override` is not the real rate of the screen, mpv plays at a wrong speed. With 50 instead of 160 Hz it was 3.1 times too fast (2026-12-23).
- mpv also draws into a window that nobody sees, so pictures and times can be measured without using the screen (2026-12-23).

### The picture of the app

- Only Vulkan is loaded at the start. DirectX 12 beside it cost 1.9 s instead of 0.6 to 1.1 s, and 390 MB instead of 208 MB. Without Vulkan the app starts itself again with the others. A test that watches the process has to expect that: a PC without a graphics card, such as GitHub's, always takes this way (2026-12-24).
- After **Match frame rate** sets the screen back, the graphics driver sometimes gives no new picture for more than a second. wgpu takes that for a lost card, and the app started again. `vendor/wgpu-hal` has a few lines marked `BeaverTV` that set up the picture again instead. An update of wgpu needs them too (2026-12-24).
- **Left as it is:** with **Match frame rate** on, the picture can still stand for 2 to 3 s after leaving a long video. The log shows no error of the app. The owner takes it for a weakness of the driver and closed it. If it comes up again: first measure what takes more than 2 s before our half second of waiting (2026-12-24).
- It only came after longer videos, never in tests with videos of 1 to 15 s, over 100 changes of the rate in all (2026-12-24).

### Upscaling

**Fast** is RAVU-lite, **Best** is ArtCNN, **Sharp** is ArtCNN and then AMD RCAS on the finished picture. AMD FSR 1 was in it first and was replaced, because RAVU-lite was better in every measurement.

| Enlarging 7 photos 2 times, PSNR in dB | Clean | Compressed |
|---|---|---|
| mpv's Lanczos | 30.38 | 27.59 |
| AMD FSR 1 | 30.08 | 27.44 |
| RAVU-lite AR r3 (Fast) | 30.98 | 27.64 |
| ArtCNN C4F16 | 31.57 | 27.68 |
| ArtCNN C4F16 DS (for compressed videos) | 31.25 | 27.80 |
| ArtCNN C4F32 (five times the work, not used) | 31.76 | 27.69 |

- For 1.33 times, RAVU-lite and FSR are worse than mpv itself. Only ArtCNN helps there. That is where the limits in `upscaling.rs` come from (2026-12-25).
- On a real stream from 480p to 1440p, Best is hard to see. In 6 pictures of one film it was 0.6 dB better, the brightness differed by 0.3 of 255 on average. Of two other films one got a little better and one worse. It shows at edges and in lettering (2026-12-25).
- Sharpening after Best (AMD RCAS) is easy to see. It lifts noise too, and at its strongest it is 1.2 dB further from the original (2026-12-25).
- The strength of **Sharp** is `STOPS 0.5` in `RCAS.glsl`: 0 is the strongest, every 1 more halves it. Chosen by measuring 8 pictures of *Tears of Steel*, made 2 times larger by mpv 0.42 (2026-12-26). Detail is the average step between neighbouring pixels, 1 is the original:

  | | Clean, PSNR in dB | Clean, detail | Compressed, PSNR in dB | Compressed, detail |
  |---|---|---|---|---|
  | Off | 39.72 | 0.73 | 31.07 | 0.55 |
  | Best | 40.73 | 0.79 | 30.99 | 0.55 |
  | Sharp, 1.0 | 40.26 | 0.87 | 30.87 | 0.58 |
  | **Sharp, 0.5** | 39.68 | 0.93 | 30.78 | 0.60 |
  | Sharp, 0.0 | 37.73 | 1.10 | 30.48 | 0.68 |

- A shader after ArtCNN cannot ask how large the video is. With `vo=gpu-next`, `NATIVE_CROPPED` is then the picture that ArtCNN made, so a `WHEN` with it is false at 2 times and the shader does nothing. `vo-passes` lists it all the same. Only comparing pictures showed it. So `RCAS.glsl` has no `WHEN`, and the app loads it when it knows the size (2026-12-26).
- With Direct3D 11, ArtCNN stands for 19 to 21 s until the first picture, with Vulkan 2.5 s (Radeon RX 6700). `gpu-api` can be changed while mpv runs, and the picture is gone for about a second. The app does it before the first video, so there is no flash between Off and Best later. A missing flash is not an error (2026-12-25).
- With `--no-config`, mpv keeps its shaders only when `--gpu-shader-cache-dir` is set (2026-12-25).
- To see whether a shader really runs, ask mpv for `vo-passes`. The line on the picture and the log do that (2026-12-25).

### What runs in the background

From reading the code and the libraries on 2026-12-26, not measured. While a video or a game runs, the app itself hardly works.

- Both mpv processes start with the app and wait, also during games. Starting them when YouTube or Jellyfin opens would save about 50 to 100 MB and help the start, but a video that is picked at once would wait, and a linked phone needs YouTube's player ready.
- egui-wgpu asks for memory in large blocks: 128 MB on the graphics card and 64 MB of RAM. With `MemoryHints::MemoryUsage` in the `device_descriptor` it starts at 8 and 4 MB.
- When another program covers the home screen, it is still drawn 30 times a second and does not go dark.
- The moving lights of the background are about 7,000 points, worked out anew for every picture. Long titles are cut letter by letter for every picture.
- gilrs asks for controllers every 8 ms, also when there is none.
- Five scripts of mpv run without a button that uses them: stats, console, commands, select, positioning. Older versions of mpv don't know all of the options that turn them off, and mpv does not start with an option it does not know.
- The cache of pictures and the buffer of videos should not get smaller: that would make the app slower.
