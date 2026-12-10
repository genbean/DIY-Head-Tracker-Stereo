STEREO HEAD TRACKER
===================

Marker-less head tracking for flight sims with the SVPRO / MMlove dual OV9281 stereo camera.
It sends your head position to opentrack, which drives DCS, MSFS, X-Plane, Condor and others.

FIRST-TIME SETUP
1. Plug in the stereo camera (one USB cable) and mount it on top of the monitor, facing you.
   For a dark pit, light your face with the 850 nm IR LEDs in the camera case.
2. Start "Stereo Head Tracker" from the Start menu.
3. Calibrate (once, and again only if the lenses are knocked or refocused):
   a. Calibration tab > "Open A4 PDF" or "Open Letter PDF". Print at 100% / Actual size.
      Glue the print flat to stiff card or foam board.
   b. Measure 10 squares with a ruler, divide by 10, and enter the square size.
   c. Hold the board 40-90 cm away so it is fully visible in both lenses. Move it around the
      whole image and tilt it about 30 degrees up, down, left and right. Each time you hold it
      still for half a second, a pose is captured. Aim for 20 poses.
   d. "Run calibration". A good result is below 0.3 px. Then "Save calibration".
4. In opentrack:
   - Input:  "UDP over network", port 4242.
   - Output: "freetrack 2.0 Enhanced" (or as your sim needs).
   - Start it.
5. Back in Stereo Head Tracker: sit normally, look at the centre of the screen and press
   Recenter. Set a recenter key or mouse button under Settings > Recenter key. It works while
   the game has focus, and the game still sees the key.
6. Set opentrack's Mapping curves for how far the view turns.

READING THE TRACKING TAB
- Green dots: the points used for the pose (eye corners, nose, cheekbones, lower forehead).
  Red dots: points rejected in this frame. Mouth, jaw, eyebrows and eyelids are never used,
  so talking and blinking don't move the view.
- "LOST": the face isn't visible in one of the lenses. The last pose is held until it returns.
- Jitter test: hold still and press "Measure for 5 seconds" to see the noise on each axis.

AXES SENT TO OPENTRACK
X+ right, Y+ up, Z+ back (away from the screen), in cm.
Yaw+ turn left, pitch+ look up, roll+ tilt left, in degrees.
If an axis moves the wrong way, tick Invert for it in Settings, or invert it in opentrack.

FILES
Settings, calibration and log: %APPDATA%\StereoHeadTracker
(settings.json, calibration.json, log.txt). The uninstaller asks before deleting them.

TROUBLESHOOTING
- "No camera found": check the USB cable. Close other programs using the camera
  (opentrack's own video trackers, browsers, Zoom...).
- Lenses the wrong way round: calibration warns about this. Tick Settings > "Swap left/right"
  and calibrate again.
- High "Pose points ... px RMS" (several px): recalibrate. Check the square size you entered.
- Slow or no GPU: Settings > "Run the face models on: CPU" also works (about 5 ms per frame).
- Logs: %APPDATA%\StereoHeadTracker\log.txt

Licences for the bundled components: see the "licenses" folder.
