STEREO HEAD TRACKER
===================

Marker-less head tracking for flight sims with the SVPRO / MMlove dual OV9281 stereo camera.
It talks to games directly through the TrackIR and freetrack interfaces, as opentrack does,
so DCS, MSFS, X-Plane, IL-2, iRacing, Elite Dangerous, Euro Truck Simulator, Arma and other
games with TrackIR or freetrack support work without any other program.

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
4. Sit normally, look at the centre of the screen and press Recenter. Set a recenter key or
   mouse button under Settings > Recenter key. It works while the game has focus, and the
   game still sees the key.
5. Leave Stereo Head Tracker running and start the game. Turn on TrackIR / head tracking in
   the game's options if it has a switch for it. TrackIR games appear by name under
   Settings > Game output once connected; freetrack games don't report a name.
6. Curves tab: set how far the view turns for a given head movement. The default yaw curve
   turns the view 180 degrees for a 45 degree head turn, so you can check your six while
   your eyes stay on the screen. Drag points to change it; double-click adds a point,
   right-click removes one.

GAME OUTPUT
- Only one head tracker can feed games at a time. Close opentrack and the TrackIR software
  before starting Stereo Head Tracker (and the other way round). Each of them points games
  at its own DLLs when it starts.
- Settings > Game output > Protocol: "Both" suits nearly every game. Choose TrackIR or
  freetrack only if a game offers both and misbehaves.
- Some TrackIR games only enable head tracking while a program called TrackIR.exe is
  running. Stereo Head Tracker starts a small stand-in of that name, which does nothing
  and closes when Stereo Head Tracker closes.
- 64-bit games only. 32-bit games (very old sims) are not supported.
- TrackIR game list: newer TrackIR games only accept data encrypted with their own key, so
  the program needs to know the game. It ships with a short list (34 games). Once a day at
  start it checks opentrack's much longer list on GitHub; if that has games it doesn't know,
  a bar at the top offers to update. Nothing about you or your games is sent. Turn the
  check off, or check by hand, under Settings > Game output. After updating, restart a game
  that was already running. A game shown as "Unknown game (TrackIR ID ...)" isn't in either
  list; it may still work if it reads plain data.

GAMES WITHOUT HEAD TRACKING (GAME KEYS TAB)
- Head movements can press keys and move the mouse: lean with a head tilt (Q / E), crouch by
  lowering your head (C), look around by turning. Each game gets its own settings, used
  automatically whenever that game is the window in front. Nothing is sent to other programs.
- Off until you tick "Send keys and mouse to games".
- USB key device (recommended): an RP2040 board (Raspberry Pi Pico or Waveshare RP2040-Zero)
  in any USB port. Windows sees it as an ordinary keyboard and mouse, so games get its key
  presses exactly as a keyboard's. To set one up: hold its BOOT button while plugging it in,
  then click Install on the Game keys tab. Without it, key presses go through Windows, which
  marks them as coming from a program.
- Anti-cheat: if the app finds anti-cheat for a game, it sends nothing to that game unless you
  allow it for that game. Some games forbid any input other than your own in their rules;
  check them before using this online.

READING THE TRACKING TAB
- Green dots: the points used for the pose (eye corners, nose, cheekbones, lower forehead).
  Red dots: points rejected in this frame. Mouth, jaw, eyebrows and eyelids are never used,
  so talking and blinking don't move the view.
- "LOST": the face isn't visible in one of the lenses. The last pose is held until it returns.
- Jitter test: hold still and press "Measure for 5 seconds" to see the noise on each axis.

AXES
X+ right, Y+ up, Z+ back (away from the screen), in cm.
Yaw+ turn right, pitch+ look up, roll+ tilt right, in degrees (opentrack's convention).
If an axis moves the wrong way in a game, tick Invert for it in Settings > Game output or
in the Curves tab.

UPDATES
At start the program asks GitHub whether a newer version has been released. If one has,
a bar at the top offers to update. "Update..." says what it will do and waits for you to
confirm. It opens the new installer (or portable zip) download in your web browser. Close
Stereo Head Tracker, then run the installer: settings and calibration are kept. Nothing
is installed by itself, and nothing about you is sent. Turn the check off, or check by
hand, under Settings > Program updates.

UDP OUTPUT (OPTIONAL)
Settings > UDP output can also send the pose, without curves, in opentrack's
"UDP over network" format (default port 4242), for anyone who prefers to use opentrack.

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
- Game doesn't react: make sure opentrack and the TrackIR software are closed, then restart
  Stereo Head Tracker before the game. Check head tracking is turned on in the game.
  Settings > Game output shows "Problem: ..." if the game output couldn't start.
- Logs: %APPDATA%\StereoHeadTracker\log.txt

Licences for the bundled components: see the "licenses" folder.
