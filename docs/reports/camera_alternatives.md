# Stereo camera alternatives with real datasheets (Mouser / DigiKey)

## Budget cap: $100 (decided 2026-12-07)

Nothing on Mouser or DigiKey under $100 is a synchronized, mono, IR-sensitive stereo camera.
The cheap documented parts all fail on at least one requirement:

| Part | Price | Why it fails |
|---|---|---|
| Arducam ezBOX GS B0632 / B0634 (DigiKey) | $41.47 / $33.86 each, or $19.99 direct from Arducam | Mono OV7251-class VGA, 640×480 @ 200 fps MJPG. But it has an **integral 650 nm IR-cut filter**, and external trigger is custom-order only, so a pair can't be synchronized. |
| Camemake CM_USB2_08, OV9281 UVC (DigiKey Marketplace) | $52.58 each, **10-unit minimum** ($525.80) | Minimum order is far over budget. Single camera, no sync. |
| Waveshare AR0144 Stereo USB Camera (A) | about $63 | Colour sensor with auto white balance and a **650 nm IR-cut filter**. Only 60 fps at 2560×720, and USB 2.0. |
| DFRobot SEN0634 OV9281 | $25.90 | MIPI (Raspberry Pi), not USB. |

The SVPRO dual OV9281 stays the camera of choice. Its sensor is documented by OmniVision's OV9281 brief,
and the near-identical IEights board lists the same modes (MJPG 2560×800 @ 120 fps).
What no datasheet covers (exact UVC modes, IR-cut filter, exposure range, frame sync) gets measured with `camprobe`.
If the lens turns out to have an IR-cut filter, the fix is an M12 no-IR-cut or 850 nm band-pass lens, a few dollars.

Everything below is over budget and kept for reference only.

---

Researched 2026-12-07. Prices and stock are distributor snapshots and exclude US tariffs, so check them before ordering.
Where a number comes from a datasheet, the datasheet is named.

## Shortlist

| | RealSense D435 / D435f | Leopard LI-OV580-OV9281ST | Luxonis OAK-D Pro (FF) | SVPRO OV9281 (current) |
|---|---|---|---|---|
| Where | DigiKey + Mouser, 100+ in stock | DigiKey, 1 in stock, 16-wk lead | Mouser (FF-97: 9 in stock) | Amazon |
| Price | ~$322–334 | $575.75 | ~$479–523 | ~cheap |
| Stereo sensors | 2× OV9282, global shutter, mono | 2× OV9281, global shutter, mono | 2× OV9282, global shutter, mono | 2× OV9281 (listing) |
| Filter on stereo pair | D435: none. **D435f: NIR-75N IR-pass** (blocks visible light) | **No IR-cut** | 940 nm notch (production units) | unknown (assumed none) |
| Stereo output | Y8 L/R: 848×480 @ **90**, 1280×720 @ 30 (datasheet table 4-2) | 1280×800 @ **100**, 640×400 @ **200**, uncompressed 8-bit RAW, UVC | sensor 1280×800 @ **120** | MJPG 2560×800 @ 120 (similar listing) |
| Host transport | librealsense SDK (UVC underneath) | **Plain UVC**, works with the existing MF capture code | DepthAI / XLink only (not UVC) | Plain UVC |
| Baseline | 50 mm | **You set it**: sensors are separate 37×8 mm modules on cables | 75 mm | fixed (not listed) |
| HFOV | 90° (OV9282 imager), depth 87° | 103° (2.0 mm lens) | ~80° (89.5° diagonal) | not listed |
| Factory calibration | **Yes**, in on-module flash, read via SDK | No: needs the calibration wizard | **Yes**, in EEPROM, read via DepthAI | No |
| Onboard IR light | 850 nm dot projector (pattern hurts landmarks, so turn it off) | none | 940 nm dot projector + **940 nm flood LED**, both off by default | none |
| Docs | 100+ page D400 datasheet (Mar 2026) | 4-page datasheet, C# camera tool | Datasheet + open docs | Listing text only |

## Notes per camera

**RealSense D435f (or D435).**
- **What it removes:** stereo calibration is done at the factory and stored on the camera, so build step 3 becomes optional.
- **Fit with the IR plan:** global shutter OV9282 sensors with no IR-cut filter. The D435f adds an IR-pass cover filter, which suits the planned 850 nm floodlight: monitor and cockpit glow get blocked.
- **Limits:**
  - IR stereo tops out at **90 fps**, at 848×480. That is short of the 100+ fps target.
  - The built-in 850 nm projector must stay off, because its dots land on the face. librealsense exposes an emitter on/off setting for this.
  - The 50 mm baseline is short, so depth (Z) noise will be the weakest axis.
- **Software:** needs the librealsense DLL bundled next to the .exe.
- Avoid the D455 for this project. Its imagers are OV9782 (the colour version of the sensor), so IR images go through a colour filter mosaic.

**Leopard LI-OV580-OV9281ST.**
- **What it is:** the documented version of the SVPRO idea. Same sensors, a no-IR-cut filter confirmed in the datasheet, UVC, and uncompressed 8-bit output, so there's no MJPG decode cost. It runs 100 fps at full resolution or 200 fps at 640×400.
- **Baseline:** you choose it, since the two sensor modules are separate. 80–120 mm on a rigid bar would beat every fixed camera here on depth precision.
- **Downsides:**
  - It's the most expensive option, with 1 unit in stock and a 16-week lead time.
  - The 103° lens gives fewer pixels on the face.
  - The exact frame packing behind "1280×800 @ 100 fps" isn't spelled out. Its "640×800 single camera" mode suggests the two 8-bit sensors are packed side by side in a 16-bit UVC frame. This needs a question to Leopard or one capture to confirm.

**Luxonis OAK-D Pro.**
- **Strengths:** the best fit for a dark pit with no extra hardware. Its 940 nm flood LED is strobed with the exposure, it's factory calibrated, it runs 120 fps, and the baseline is 75 mm.
- **Main cost:** frames only come through the DepthAI library, not UVC, so Rust integration means wrapping a C++ library.
- **Other downsides:** it can draw up to 15 W with the IR lights on. The 940 nm notch filter also means an external 850 nm floodlight would be mostly wasted.

## Not suitable (checked)

- **Leopard LI-USB30-V024STEREO** (Mouser datasheet): 2× MT9V024, 640×480 @ 60 fps, 170° lens. Too slow, too wide and too low-resolution.
- **StereoLabs ZED Mini** (Mouser): colour, rolling shutter, needs the ZED SDK.
- **e-con Tara**: MT9V024 WVGA @ 60 fps. Not stocked at either distributor.
- **Arducam OV9281 stereo**: MIPI only, for Raspberry Pi and Jetson, not USB.

## Sources

- RealSense D400 Series Datasheet, Mar 2026: https://www.realsenseai.com/wp-content/uploads/2026/03/RealSense-D400-Series-Datasheet-Mar-2026.pdf
  - Tables 3-13 and 3-14 (imagers), 3-17 (projector, 850 nm), 4-2 and 4-3 (stream formats)
  - Baseline and filter table, p. 41
- DigiKey RealSense listings: https://www.digikey.com/en/products/detail/intel-realsense/82635AWGDVKPRQ/9926002 and https://www.digikey.com/en/products/detail/realsense/82635D435FDKMP/16580513
- Leopard LI-OV580-OV9281ST datasheet, Rev 1.3: https://resources.ampheo.com/static/datasheets/leopard-imaging-inc/li-ov580-ov9281st.pdf
- DigiKey Leopard listing: https://www.digikey.co.uk/en/products/detail/leopard-imaging-inc/LI-OV580-OV9281ST/21324179
- Luxonis OAK-D Pro datasheet, Dec 2021 (DigiKey-hosted): https://mm.digikey.com/Volume0/opasdata/d220001/medias/docus/6222/OAK%20D%20Pro.pdf
- Luxonis OAK-D Pro docs: https://docs.luxonis.com/hardware/products/OAK-D%20Pro
- Mouser OAK-D Pro FF listing: https://www.mouser.com/en/ProductDetail/Luxonis/OAK-D-PRO-FF?qs=Znm5pLBrcAK58KqDdxCLeQ%3D%3D
- Mouser Leopard V024 stereo datasheet: https://www.mouser.com/datasheet/2/233/LI-USB30-V024STEREO_datasheet-707075.pdf
