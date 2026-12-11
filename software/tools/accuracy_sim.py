"""
Monte Carlo comparison of head-pose precision for:
  A. stereo face landmarks (this project), optimal stereo pose fit
  A'. stereo face landmarks, naive "triangulate then isotropic Kabsch"
  B. single camera face landmarks (like opentrack NeuralNet / PnP on a face)
  C. single camera + 3 IR LEDs (opentrack PointTracker, TrackIR-style clip or cap)

Every case uses the same OV9281 lens model.
Pose is solved by Gauss-Newton on reprojection error, which is the maximum-likelihood estimator, so
the spreads below are close to the best each method can achieve for the given 2D noise.
It also measures systematic cross-talk when the face/LED model used by the solver is slightly wrong.

Frames: camera x right, y down, z forward (OpenCV). Head frame at neutral pose is aligned with the
camera frame; origin = head rotation centre (~between the ears). Units: mm, px, degrees.

Usage: python tools/accuracy_sim.py  [--trials N]
"""
import argparse
import sys
sys.stdout.reconfigure(encoding="utf-8")
import numpy as np

rng = np.random.default_rng(1)

# ---------------- geometry ----------------
# Rigid face landmarks, head frame (mm). z negative = toward camera. Generic adult male-ish face.
FACE = np.array([
    [-45,   0,  -80],   # outer eye corner L
    [-16,   0,  -88],   # inner eye corner L
    [ 16,   0,  -88],   # inner eye corner R
    [ 45,   0,  -80],   # outer eye corner R
    [  0,  -5,  -95],   # nose bridge (sellion)
    [  0,  40, -115],   # nose tip
    [-17,  45,  -97],   # alar L
    [ 17,  45,  -97],   # alar R
    [-65, -10,  -55],   # temple L
    [ 65, -10,  -55],   # temple R
    [-52,  28,  -72],   # cheekbone L
    [ 52,  28,  -72],   # cheekbone R
], dtype=float)
IOD = 63.0  # interpupillary-ish distance used to express landmark noise

# 3-LED models (mm, head frame).
CLIP = np.array([   # TrackClip-style: two LEDs on the clip body at the left ear, one on a boom forward/outward
    [ -90, -60,  10],
    [ -90,  30,  10],
    [-130, -10, -80],
], dtype=float)
CAP = np.array([    # TrackIR-style cap: two side LEDs + one on the brim
    [-70, -110,  -20],
    [ 70, -110,  -20],
    [  0, -130, -110],
], dtype=float)

HEAD_DIST = 750.0   # camera -> head rotation centre (face is ~640 mm away)


def focal_px(width_px, hfov_deg):
    return (width_px / 2) / np.tan(np.radians(hfov_deg) / 2)


def rot(yaw, pitch, roll):
    """yaw about y, pitch about x, roll about z (degrees), R = Ry Rx Rz."""
    y, p, r = np.radians([yaw, pitch, roll])
    Ry = np.array([[np.cos(y), 0, np.sin(y)], [0, 1, 0], [-np.sin(y), 0, np.cos(y)]])
    Rx = np.array([[1, 0, 0], [0, np.cos(p), -np.sin(p)], [0, np.sin(p), np.cos(p)]])
    Rz = np.array([[np.cos(r), -np.sin(r), 0], [np.sin(r), np.cos(r), 0], [0, 0, 1]])
    return Ry @ Rx @ Rz


def rodrigues(w):
    th = np.linalg.norm(w)
    if th < 1e-12:
        return np.eye(3)
    k = w / th
    K = np.array([[0, -k[2], k[1]], [k[2], 0, -k[0]], [-k[1], k[0], 0]])
    return np.eye(3) + np.sin(th) * K + (1 - np.cos(th)) * K @ K


def ypr_of(R):
    """inverse of rot(): returns yaw, pitch, roll (deg)."""
    pitch = np.arcsin(-R[1, 2])
    yaw = np.arctan2(R[0, 2], R[2, 2])
    roll = np.arctan2(R[1, 0], R[1, 1])
    return np.degrees([yaw, pitch, roll])


def project(P_head, R, t, cams, f):
    """cams: list of camera x-offsets (mm) in the rig frame. Returns (ncam*npts*2,) pixel vector."""
    Pc = P_head @ R.T + t
    out = []
    for cx in cams:
        Q = Pc - np.array([cx, 0, 0])
        out.append(f * Q[:, :2] / Q[:, 2:3])
    return np.concatenate(out).ravel()


def solve_pose(model, obs, cams, f, R0, t0, iters=8):
    """Gauss-Newton on reprojection error, left-multiplicative rotation update."""
    R, t = R0.copy(), t0.copy()
    eps = 1e-6
    for _ in range(iters):
        r0 = project(model, R, t, cams, f) - obs
        J = np.empty((r0.size, 6))
        for k in range(3):
            w = np.zeros(3); w[k] = eps
            J[:, k] = (project(model, rodrigues(w) @ R, t, cams, f) - obs - r0) / eps
        for k in range(3):
            d = np.zeros(3); d[k] = eps * 1e3
            J[:, 3 + k] = (project(model, R, t + d, cams, f) - obs - r0) / (eps * 1e3)
        dx = np.linalg.lstsq(J, -r0, rcond=None)[0]
        R = rodrigues(dx[:3]) @ R
        t = t + dx[3:]
        if np.linalg.norm(dx) < 1e-9:
            break
    return R, t


def triangulate(uvL, uvR, cams, f):
    """Rectified pinhole pair: depth from disparity."""
    B = cams[1] - cams[0]
    disp = uvL[:, 0] - uvR[:, 0]
    Z = f * B / disp
    X = uvL[:, 0] * Z / f + cams[0]
    Y = 0.5 * (uvL[:, 1] + uvR[:, 1]) * Z / f
    return np.stack([X, Y, Z], 1)


def kabsch(A, B):
    """R,t minimising |R A + t - B| (isotropic)."""
    ca, cb = A.mean(0), B.mean(0)
    H = (A - ca).T @ (B - cb)
    U, _, Vt = np.linalg.svd(H)
    D = np.diag([1, 1, np.sign(np.linalg.det(Vt.T @ U.T))])
    R = Vt.T @ D @ U.T
    return R, cb - R @ ca


def errors(R_est, t_est, R_true, t_true):
    dR = R_est @ R_true.T
    ypr = ypr_of(dR)
    dt = t_est - t_true
    return np.array([dt[0], -dt[1], dt[2], ypr[0], ypr[1], ypr[2]])  # report Y up


def run_case(name, model_true, model_solver, cams, f, sigma_px, pose, trials, naive=False):
    R_true = rot(*pose)
    t_true = np.array([0.0, 0.0, HEAD_DIST])
    clean = project(model_true, R_true, t_true, cams, f)
    errs = []
    for _ in range(trials):
        obs = clean + rng.normal(0, sigma_px, clean.size)
        if naive:
            n = len(model_true)
            uv = obs.reshape(2, n, 2)
            P = triangulate(uv[0], uv[1], cams, f)
            R, t = kabsch(model_solver, P)
        else:
            R, t = solve_pose(model_solver, obs, cams, f, R_true, t_true)
        errs.append(errors(R, t, R_true, t_true))
    e = np.array(errs)
    return name, e.mean(0), e.std(0)


def fmt_row(name, mean, sd, show_bias=False):
    v = mean if show_bias else sd
    return f"| {name} | " + " | ".join(f"{x:.2f}" for x in v) + " |"


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--trials", type=int, default=1500)
    ap.add_argument("--hfov", type=float, default=70.0)
    ap.add_argument("--baseline", type=float, default=60.0)
    a = ap.parse_args()

    hdr = "| case | X mm | Y mm | Z mm | yaw ° | pitch ° | roll ° |\n|---|---|---|---|---|---|---|"
    B = a.baseline
    stereo = [-B / 2, B / 2]
    mono = [-B / 2]  # one lens of the same camera

    for width in (1280, 640):
        f = focal_px(width, a.hfov)
        iod_px = f * IOD / (HEAD_DIST - 85)
        print(f"\n## {width} px per lens, HFOV {a.hfov}°, f = {f:.0f} px, baseline {B} mm, "
              f"head centre {HEAD_DIST:.0f} mm (face ≈ {HEAD_DIST-90:.0f} mm), IOD ≈ {iod_px:.0f} px\n")
        for pose in ((0, 0, 0), (30, 10, 0)):
            print(f"### Per-frame noise (1σ, unfiltered), pose yaw/pitch/roll = {pose}\n")
            print(hdr)
            rows = []
            for pct in (0.5, 1.0):
                s = pct / 100 * iod_px
                rows.append(run_case(f"Stereo face, landmark σ {pct}% IOD ({s:.2f} px), optimal fit",
                                     FACE, FACE, stereo, f, s, pose, a.trials))
                rows.append(run_case(f"Stereo face, {pct}% IOD, naive triangulate+Kabsch",
                                     FACE, FACE, stereo, f, s, pose, a.trials, naive=True))
                rows.append(run_case(f"Mono face, {pct}% IOD, exact 3D face model",
                                     FACE, FACE, mono, f, s, pose, a.trials))
            for s in (0.05, 0.15):
                rows.append(run_case(f"Mono + LED clip, blob σ {s} px", CLIP, CLIP, mono, f, s, pose, a.trials))
                rows.append(run_case(f"Mono + LED cap, blob σ {s} px", CAP, CAP, mono, f, s, pose, a.trials))
            for name, m, sd in rows:
                print(fmt_row(name, m, sd))
            print()

    # ---- systematic cross-talk from a wrong model (no noise, 1280 px) ----
    f = focal_px(1280, a.hfov)
    draws = 200
    print("\n## Systematic error from model mismatch (no pixel noise, 1280 px)\n")
    print("Error at the given pose minus error at neutral, i.e. what is left after Recenter. "
          f"RMS over {draws} random model errors.\n")
    print(hdr)
    c = FACE.mean(0)
    iod_px = f * IOD / (HEAD_DIST - 85)

    def generic_face_error():
        # The user's real face differs from a generic template: depth relief ±12 %, size ±5 %, 2 mm per point.
        d = rng.normal(1.0, 0.12)
        s = rng.normal(1.0, 0.05)
        return c + (FACE - c) * np.array([s, s, s * d]) + rng.normal(0, 2.0, FACE.shape)

    def stereo_reference(frames=120, pct=1.0):
        # Recenter: triangulate every landmark over `frames` noisy stereo frames at neutral and average.
        # The real face is FACE; the stored reference is noisy.
        t0 = np.array([0.0, 0.0, HEAD_DIST])
        clean = project(FACE, np.eye(3), t0, stereo, f)
        s = pct / 100 * iod_px
        acc = np.zeros_like(FACE)
        for _ in range(frames):
            uv = (clean + rng.normal(0, s, clean.size)).reshape(2, len(FACE), 2)
            acc += triangulate(uv[0], uv[1], stereo, f) - t0
        return acc / frames

    cases = [
        ("Mono face, generic face model", FACE, generic_face_error, mono),
        ("Stereo face, reference = 1 s average at Recenter (1% IOD)", FACE, stereo_reference, stereo),
        ("Mono LED clip, dimensions measured ±2 mm", CLIP, lambda: CLIP + rng.normal(0, 2.0, CLIP.shape), mono),
        ("Mono LED cap, dimensions measured ±2 mm", CAP, lambda: CAP + rng.normal(0, 2.0, CAP.shape), mono),
    ]
    for pose in ((30, 0, 0), (0, 20, 0), (30, 15, 10)):
        for name, true_m, make_model, cams in cases:
            diffs = []
            for _ in range(draws):
                m = make_model()
                e0 = run_case(name, true_m, m, cams, f, 1e-9, (0, 0, 0), 1)[1]
                e1 = run_case(name, true_m, m, cams, f, 1e-9, pose, 1)[1]
                diffs.append(e1 - e0)
            diffs = np.array(diffs)
            ok = np.all(np.abs(diffs[:, :3]) < 200, 1) & np.all(np.isfinite(diffs), 1)
            rms = np.sqrt(np.mean(np.square(diffs[ok]), 0))
            fail = "" if ok.all() else f" ({100 * (1 - ok.mean()):.0f}% of draws: solver lost track)"
            print(fmt_row(f"{name} @ yaw/pitch/roll {pose}{fail}", rms, None, show_bias=True))
    print()


if __name__ == "__main__":
    main()
