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

## Second round: crops from the pose, and blinks mid-turn

In use the face was still lost at about 55° of turn and looking down at the desk, often in one lens first, and a blink during a turn made the view stop and jump.

**Why the face was lost.** `track_lab --dump` saves the crop the face model saw in each lens. A lens whose face score falls below 0.1 drops its crop, and only the face detector could find the face again. The detector only finds a face looking roughly at the camera, so that lens stayed lost while the other one still saw the face.

**Crops from the pose.** While tracking well, the tracker learns where the face model's crop sits on the head: its centre in head coordinates and its size in mm. A lens that has lost the face then gets a crop placed by the head pose (position, distance, eye-line angle) instead of waiting for the detector. The detector still gets every other frame while the pose crops keep failing. A face found this way counts as being followed (score 0.1 is enough) only while the last close two-lens fit is under 30 frames old. After a longer loss it must be clearly a face, as a newly detected one.

**Tried and dropped: moving or tightening the crop.** When the score fell, tighter crops (0.75×) moved 10–15 % sideways or up often scored 0.95–1.00 where the tracker's own crop scored 0. But the dumps showed why. For a face turned nearly side-on, the model is confident with its points on the cheek and ear. Picking the best-scoring crop sent the pose off by up to 40 cm. Checking the landmarks against the head pose didn't save it: the pose being checked against was drifting too. Checking only against close two-lens fits made the retries never fire on the turning clip, and they cost frames on the others. So they were taken out.

**Blinks mid-turn.** The pose is still not measured while the eyes are shut. But the view no longer stops: it carries on at the speed the filtered output was moving, slowing with a 0.8 s time constant (`OneEuro::coast`; a blink is held 0.47 s at most). In a simulated 60°/s turn with a 0.2 s blink, the largest frame-to-frame step after the blink is under twice the turning step. Holding the pose gave 8 times.

| clip | | tracked frames | lost | turn range | spikes y, z (mm) | spikes pitch, roll (°) |
|---|---|---|---|---|---|---|
| blink | first round | 414 + 164 held | 0 | | 0.3, 1.1 | 0.12, 0.18 |
| | now | 414 + 164 held | 0 | | **0.2**, 1.1 | **0.10**, 0.18 |
| yaw | first round | 473 | 221 | −65…+66° | | |
| | now | **510** + 28 held | 156 | **−68…+70°** | | |
| pitch | first round | 503 + 23 held | 168 | | 16.7, 11.8 | 2.43, 0.90 |
| | now | **508** + 23 held | 163 | | **6.6**, 11.5 | **1.41**, 1.03 |
| lean | first round | 385 + 25 held | 284 | | | |
| | now | **402** + 25 held | 248 | | | |

With more frames at the extremes of the turn, z jitter in the yaw clip is 1.3 mm (0.6 before). The synthetic clip is unchanged: yaw error 0.73° RMS, pitch 1.02°, signs right on 196 of 196 frames.

The frames still lost are a face in near profile (past about ±68°) or the top of the head when looking down: no crop gets the face model to place its points right there.

## Reproducing

```
cargo run --release --bin record_clip -- blink --seconds 10
cargo run --release --bin track_lab -- testdata/real/calibration.json testdata/real/blink testdata/real/blink testdata/real/yaw testdata/real/pitch testdata/real/lean --csv testdata/real/lab
```

`testdata/` is gitignored, so the clips (images of a face) stay on the machine they were recorded on. `--losses` prints the face scores around each loss. The CSVs have a `why` column for every frame.
