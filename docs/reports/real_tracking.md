# Tracking a real face: blinks, jitter, and losing the face

The calibrated SVPRO camera (0.19 px RMS, 59.9 mm baseline) tracked well when facing the screen, with three problems in use:
- blinking jolted the view, mostly in y, z, pitch and roll;
- there was visible jitter;
- the face was lost past about 38° of turn or 19° down, and when leaning in.

Four clips of a real face were recorded with `record_clip`, at 115 fps, keeping every second frame (57.8 fps). The room had bright ceiling lights and no IR, and the face was fairly dark under a hood.

| clip | what the head does |
|---|---|
| blink | still, facing the screen, blinking about once a second (10 s) |
| yaw | turns left as far as possible and back, then right (12 s) |
| pitch | looks down as far as possible and back, then up (12 s) |
| lean | leans in as close as possible and back, then back a little (12 s) |

`track_lab` replays them through the app's own tracker (`track::HeadTracker`), before and after the changes. The head model is built from the start of the blink clip. The output goes through the app's default One-Euro filter.
- **Spikes** are the largest departure from a ±0.25 s running median.
- **Jitter** is the RMS second difference over √6.

## What was wrong

**Blinks.** When the lids close, the landmark model moves the whole upper face mesh by about 1 px: the eye corners, and also the forehead points. That gave a 1.4 mm y and 1.6 mm z jump and 0.4° of pitch, which the response curves multiply. Leaving out only the eye points barely helped (a synthetic test showed this too), because the forehead moves as well.

**Lost face.** The pose solver was never the cause. Most lost frames were "no face in either lens". The landmark model's face score fell below MediaPipe's 0.5 cut-off:
- in one lens at about −58° / +42° of turn, while the other lens still scored 0.9–1.0;
- in both lenses at 19° down;
- while leaning in.

Once the crop was dropped, the face detector couldn't find a turned or tilted face again, so tracking stayed lost until the head came back.

**Jitter.**
- Blinks were the largest part of it (see the blink clip below).
- The face was dark: auto exposure is set by the ceiling lights.
- Each frame's crop is cut from the previous frame's landmarks, so landmark noise moves the crop a little. Holding the crop still cost more accuracy than it saved (see "Tried and dropped").

## What changed

| change | where |
|---|---|
| A blink (eyes shutting quickly from open) holds the pose until they reopen. Eyes narrowed for longer (looking down) only leave the eye corners out. The opening is measured on the eye facing the camera, so a turned head isn't taken for a blink. The crops stay put during a blink. Recenter skips blinking frames. | `blink.rs`, `track.rs` |
| A face being followed is kept down to a face score of 0.1; the pose fit decides. After half a second of landmarks that don't fit, the face is searched for afresh. | `face/tracker.rs`, `track.rs` |
| Each crop's contrast is stretched before the landmark model. | `imgproc.rs`, `face/landmarker.rs` |
| If one lens loses the face, the pose comes from the other, at the last two-lens distance. | `track.rs` |
| The fit check allows larger pixel errors when the face is near. | `track.rs` |
| The Tracking tab and the log say why tracking is lost: which lens and its face score, or the fit. | `pipeline.rs`, `app/tracking_ui.rs` |

## Results

| clip | | tracked frames | lost | turn range | pitch range | spikes y, z (mm) | spikes pitch, roll (°) | jitter x, y, z (mm) | jitter yaw, pitch, roll (°) |
|---|---|---|---|---|---|---|---|---|---|
| blink | before | 578 / 578 | 0 | | | 1.4, 1.5 | 0.39, 0.16 | 0.01, 0.04, 0.06 | 0.009, 0.015, 0.005 |
| | after | 414 + 164 held | 0 | | | **0.3, 1.1** | **0.12**, 0.18 | 0.01, **0.02, 0.04** | **0.007, 0.010, 0.003** |
| yaw | before | 375 | 319 | −61…+46° | | | | | |
| | after | **473** (75 from one lens) | 221 | **−65…+66°** | | | | | |
| pitch | before | 382 | 312 | | −22…+56° | | | | |
| | after | **503** + 23 held | 168 | | −23…+55° | | | | |
| lean | before | 367 | 327 | | | | | | |
| | after | 385 + 25 held | 284 | | | | | | |

Turn and pitch ranges are the app's own readings. They are smaller than the head's real angles, because the landmark model under-reads strong turns. Spikes and jitter are only compared on the still blink clip: in the moving clips they mostly measure the head's own motion, and the "after" runs include more frames at the extremes.

The changes were also checked against known poses on the synthetic clip (`e2e_test`): yaw error 0.73° RMS, pitch 1.01°, signs right in 195 of 195 frames, as before.

## Tried and dropped

Two more changes were built and measured, then turned off, because the numbers didn't support them. Both stay in the code, off by default.

- **Picking up more points while tracking.** The head model added forehead, temple, eye-socket, cheekbone and nose-side points once each had been measured consistently for 60 frames (29 → 91–119 points). It tracked no more frames on any clip: the frames still lost are lost because the landmark model finds no face at all, so there are no points of any kind to add. It also raised z jitter in turns and, on the synthetic clip, the pitch error to 1.74°.
- **A dead zone on the crop** (the crop moves only once the face has moved a set share of its size). It made the still clip a little smoother but cost accuracy on the synthetic clip: pitch error 1.01° with no dead zone, 1.14° at 1.5 %, 1.29° at 3 %.

Without the contrast stretch, the yaw clip tracked 448 frames instead of 484 in the same comparison, so that stays on. Without the blink guard, the blink spikes come back in full.

## What is left, and why

The remaining lost frames are beyond what the face model can see. The face is still held at the last pose and picked up again as soon as it comes back.

- **Turning:** past about ±65° the head is close to full profile, and neither lens's landmark model finds a face. It is found again at about 60° on the way back.
- **Looking down:** at the point it is lost, the camera, above the screen, sees mostly the top of the head.
- **Leaning in:** at the closest point, the face is below the bottom of the picture: only the forehead and eyes are in view. Aiming the camera a little lower gives more room to lean in.

During large turns, z jitter (about 0.6 mm) is higher than facing the screen: the frames at the extremes and those from one lens are noisier. Facing the screen it is lower than before. Once the IR LEDs light the face evenly, the dark-face problem should mostly go away.

## Reproducing

```
cargo run --release --bin record_clip -- blink --seconds 10
cargo run --release --bin track_lab -- testdata/real/calibration.json testdata/real/blink testdata/real/blink testdata/real/yaw testdata/real/pitch testdata/real/lean --csv testdata/real/lab
```

`testdata/` is gitignored, so the clips (images of a face) stay on the machine they were recorded on. `--losses` prints the face scores around each loss. The CSVs have a `why` column for every frame.
