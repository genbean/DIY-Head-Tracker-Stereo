"""Render the camera mount with Blender (Cycles), from the pieces export.py writes.

  blender -b -P hardware/render/render.py -- [view ...]

Views (all by default): assembled_front, assembled_back, exploded, pod_exploded, inside, led_board_front,
led_board_back. Writes transparent PNGs into hardware/render/build/images/, and for the exploded views a
<view>.json with each labelled part's position in the image; annotate.py finishes them into docs/images/.

Coordinates are the mount's (camera.scad): x left to right, y toward the user, z up, in mm (1 Blender unit
= 1 mm). The camera looks along +y.
"""
import json
import math
import pathlib
import sys

import bpy
from bpy_extras.object_utils import world_to_camera_view
from mathutils import Matrix, Vector

HERE = pathlib.Path(__file__).resolve().parent
BUILD = HERE / "build"
OUT = BUILD / "images"
INFO = json.loads((BUILD / "info.json").read_text())

# ---------------------------------------------------------------- materials
def principled(name, color, rough=0.5, metal=0.0, transmission=0.0, ior=1.45, coat=0.0, layers=None):
    m = bpy.data.materials.new(name)
    m.use_nodes = True
    nt = m.node_tree
    b = nt.nodes["Principled BSDF"]
    b.inputs["Base Color"].default_value = (*srgb(color), 1)
    b.inputs["Roughness"].default_value = rough
    b.inputs["Metallic"].default_value = metal
    b.inputs["Transmission Weight"].default_value = transmission
    b.inputs["IOR"].default_value = ior
    b.inputs["Coat Weight"].default_value = coat
    if layers:   # FDM layer lines: fine bands across the print's build direction
        coord = nt.nodes.new("ShaderNodeTexCoord")
        sep = nt.nodes.new("ShaderNodeSeparateXYZ")
        nt.links.new(coord.outputs["Object"], sep.inputs[0])
        wave = nt.nodes.new("ShaderNodeMath")
        wave.operation = "SINE"
        mul = nt.nodes.new("ShaderNodeMath")
        mul.operation = "MULTIPLY"
        mul.inputs[1].default_value = 2 * math.pi / 0.2       # 0.2 mm layers
        nt.links.new(sep.outputs["XYZ".index(layers)], mul.inputs[0])
        nt.links.new(mul.outputs[0], wave.inputs[0])
        bump = nt.nodes.new("ShaderNodeBump")
        bump.inputs["Strength"].default_value = 0.12
        bump.inputs["Distance"].default_value = 0.02
        nt.links.new(wave.outputs[0], bump.inputs["Height"])
        nt.links.new(bump.outputs["Normal"], b.inputs["Normal"])
    return m


def srgb(hexcolor):
    h = hexcolor.lstrip("#")
    c = [int(h[i:i + 2], 16) / 255 for i in (0, 2, 4)]
    return [x / 12.92 if x <= 0.04045 else ((x + 0.055) / 1.055) ** 2.4 for x in c]


def materials():
    return {
        "print_z": principled("PLA grey", "#3d434c", 0.55, layers="Z"),
        "print_y": principled("PLA grey y", "#3d434c", 0.55, layers="Y"),
        "pod_y": principled("PLA blue", "#2f6690", 0.5, layers="Y"),
        "pod_z": principled("PLA blue z", "#2f6690", 0.5, layers="Z"),
        "orange": principled("PLA orange", "#f08c28", 0.5, layers="X"),
        "orange_z": principled("PLA orange z", "#f08c28", 0.5, layers="Z"),
        "steel": principled("steel", "#c8ccd0", 0.3, metal=1.0),
        "pcb": principled("camera PCB", "#123b2a", 0.35, coat=0.3),
        "black": principled("black plastic", "#141518", 0.6),
        "lens": principled("lens barrel", "#0c0d0f", 0.35, metal=0.6),
        "glass": principled("lens glass", "#1d2a3a", 0.02, transmission=1.0, ior=1.52, coat=1.0),
        "ir_led": principled("IR LED epoxy", "#d8dde6", 0.05, transmission=0.95, ior=1.5),
        "green": principled("green LED", "#35c24a", 0.1, transmission=0.6, ior=1.5),
        "solder": principled("solder", "#d9d9d9", 0.25, metal=1.0),
        "cable": principled("cable", "#16171a", 0.65),
        "monitor": principled("monitor", "#4a4f57", 0.4),
        "floor": principled("floor", "#eceef1", 0.8),
    }


# piece: (material, group). Groups move together in the exploded views.
PIECES = {
    "frame": ("print_z", "frame"), "dowels": ("print_z", "dowels"), "yoke": ("print_z", "yoke"),
    "kickstand": ("print_y", "kickstand"), "knob_kick": ("orange", "knob_kick"), "nut_kick": ("orange", "nut_kick"),
    "knob_tilt": ("orange", "knob_tilt"), "monitor": ("monitor", "monitor"),
    "case": ("pod_y", "case"), "cover": ("pod_y", "cover"), "screws": ("steel", "screws"),
    "pin": ("pod_z", "pin"), "nut_tilt": ("orange", "nut_tilt"), "plunger": ("orange_z", "plunger"),
    "ir_leds": ("ir_led", "led_board"), "green_led": ("green", "led_board"), "switch": ("steel", "led_board"),
    "sot89": ("black", "led_board"),
    "cable": ("cable", "cable"),
    "cam_pcb": ("pcb", "camera"), "cam_holders": ("black", "camera"), "usb_socket": ("steel", "camera"),
    "cam_joints": ("solder", "camera"), "lenses": ("lens", "lenses"), "lens_glass": ("glass", "lenses"),
}
POD = {"case", "cover", "screws", "pin", "nut_tilt", "plunger", "led_board", "camera", "lenses", "knob_tilt"}
MOUNT = {"frame", "dowels", "yoke", "kickstand", "knob_kick", "nut_kick"}


# ---------------------------------------------------------------- scene
def reset():
    bpy.ops.wm.read_factory_settings(use_empty=True)
    s = bpy.context.scene
    s.unit_settings.scale_length = 0.001
    s.render.engine = "CYCLES"
    s.cycles.samples = 160
    s.cycles.use_denoising = True
    s.view_settings.view_transform = "AgX"
    s.view_settings.look = "AgX - Medium High Contrast"
    s.view_settings.exposure = 0.4
    # transparent film over a shadow-catcher floor; annotate.py puts it on a plain background
    s.render.film_transparent = True
    s.render.image_settings.color_mode = "RGBA"
    prefs = bpy.context.preferences.addons["cycles"].preferences
    for kind in ("OPTIX", "CUDA", "HIP", "NONE"):
        try:
            prefs.compute_device_type = kind
            prefs.get_devices()
            if kind == "NONE" or any(d.type == kind for d in prefs.devices):
                break
        except TypeError:
            continue
    for d in prefs.devices:
        d.use = d.type != "CPU" or prefs.compute_device_type == "NONE"
    s.cycles.device = "GPU" if prefs.compute_device_type != "NONE" else "CPU"
    w = bpy.data.worlds.new("world")
    s.world = w
    w.use_nodes = True
    w.node_tree.nodes["Background"].inputs["Color"].default_value = (*srgb("#f3f4f6"), 1)
    w.node_tree.nodes["Background"].inputs["Strength"].default_value = 0.55


def import_pieces(mats):
    objs = {}
    for name, (mat, group) in PIECES.items():
        bpy.ops.wm.stl_import(filepath=str(BUILD / f"{name}.stl"))
        o = bpy.context.selected_objects[0]
        o.name = name
        o.data.materials.append(mats[mat])
        bpy.ops.object.shade_auto_smooth(angle=math.radians(35))
        o["group"] = group
        objs[name] = o
    # the LED and power board from KiCad: x along the board, y off its front face, z down the board (KiCad's
    # Y). Blender's glTF import turns that into (x, -z, y), in mm here; place it on its pegs in the pod.
    before = set(bpy.data.objects)
    bpy.ops.import_scene.gltf(filepath=str(BUILD / "led_board.glb"))
    new = [o for o in bpy.data.objects if o not in before]
    place = (Matrix.Translation((0, INFO["ledb_front"] - 1.6, INFO["axis_z"]))   # its front face is at +1.6
             @ Matrix(((-1, 0, 0, 0), (0, 0, 1, 0), (0, 1, 0, 0), (0, 0, 0, 1))))
    for o in new:
        if o.parent is None:
            o.matrix_world = place @ o.matrix_world
    meshes = [o for o in new if o.type == "MESH"]
    empties = [o.name for o in new if o.type != "MESH"]
    bpy.ops.object.select_all(action="DESELECT")
    for o in meshes:
        o.select_set(True)
    bpy.context.view_layer.objects.active = meshes[0]
    bpy.ops.object.parent_clear(type="CLEAR_KEEP_TRANSFORM")
    bpy.ops.object.join()
    board = bpy.context.view_layer.objects.active
    board.name = "led_board"
    board["group"] = "led_board"
    for name in empties:
        bpy.data.objects.remove(bpy.data.objects[name])
    objs["led_board"] = board
    for o in objs.values():
        o["home"] = list(o.location)
    return objs


def floor(mats, z):
    bpy.ops.mesh.primitive_plane_add(size=4000, location=(0, 0, z))
    p = bpy.context.object
    p.name = "floor"
    p.data.materials.append(mats["floor"])
    p.is_shadow_catcher = True
    return p


def lights(target, size):
    def area(name, direction, power, scale):
        d = Vector(direction).normalized()
        bpy.ops.object.light_add(type="AREA", location=target + d * size * 3)
        l = bpy.context.object
        l.name = name
        l.data.energy = power * (size / 100) ** 2 * 1e3
        l.data.size = size * scale
        l.rotation_euler = (-d).to_track_quat("-Z", "Y").to_euler()
    area("key", (-1.0, 1.2, 1.6), 9.0, 1.6)
    area("fill", (1.4, 0.6, 0.6), 3.0, 2.5)
    area("rim", (0.4, -1.5, 1.2), 6.0, 1.2)


def camera(direction, objs, lens=70, margin=1.12, w=1800, h=1125):
    """A camera looking along -direction, framing objs (their bounding boxes) with margin to spare."""
    s = bpy.context.scene
    s.render.resolution_x, s.render.resolution_y = w, h
    if s.camera:
        bpy.data.objects.remove(s.camera)
    cam_data = bpy.data.cameras.new("cam")
    cam_data.lens = lens
    cam_data.sensor_fit = "HORIZONTAL"
    cam_data.clip_start, cam_data.clip_end = 1, 100000   # 1 unit = 1 mm
    cam = bpy.data.objects.new("cam", cam_data)
    s.collection.objects.link(cam)
    s.camera = cam
    bpy.context.view_layer.update()   # pieces just moved: refresh their matrices
    pts = [o.matrix_world @ Vector(c) for o in objs for c in o.bound_box]
    centre = sum(pts, Vector()) / len(pts)
    d = Vector(direction).normalized()
    dist = max((p - centre).length for p in pts) * 4

    def extent():
        bpy.context.view_layer.update()
        uv = [world_to_camera_view(s, cam, p) for p in pts]   # 0..1 across the frame's width and height
        xs, ys = [u.x for u in uv], [u.y for u in uv]
        return min(xs), max(xs), min(ys), max(ys)

    for _ in range(8):   # fit the projected extent (perspective: iterate), then centre it with the lens shift
        cam.location = centre + d * dist
        cam.rotation_euler = (-d).to_track_quat("-Z", "Y").to_euler()
        cam_data.shift_x = cam_data.shift_y = 0
        x0, x1, y0, y1 = extent()
        dist *= max(x1 - x0, y1 - y0) * margin
    x0, x1, y0, y1 = extent()
    cam_data.shift_x = (x0 + x1) / 2 - 0.5
    cam_data.shift_y = ((y0 + y1) / 2 - 0.5) * h / w
    return cam


def render(name):
    s = bpy.context.scene
    s.render.filepath = str(OUT / f"{name}.png")
    bpy.ops.render.render(write_still=True)
    print(f"rendered {name}")


def labels(name, parts):
    """Each labelled part's anchor (its visible centre) in image pixels, for annotate.py."""
    s = bpy.context.scene
    bpy.context.view_layer.update()
    w, h = s.render.resolution_x, s.render.resolution_y
    out = []
    for label, objs, at in parts:
        if at is None:   # the part's vertex nearest its middle: a point on the part, not in a gap
            pts = [o.matrix_world @ Vector(c) for o in objs for c in o.bound_box]
            mid = sum(pts, Vector()) / len(pts)
            p = min((o.matrix_world @ v.co for o in objs for v in o.data.vertices), key=lambda q: (q - mid).length)
        else:
            p = Vector(at)
        uv = world_to_camera_view(s, s.camera, p)
        out.append({"label": label, "x": round(uv.x * w), "y": round((1 - uv.y) * h)})
    (OUT / f"{name}.json").write_text(json.dumps(out, indent=1))


def show(objs, names):
    for n, o in objs.items():
        o.hide_render = n not in names


def move(objs, offsets):
    for n, o in objs.items():
        o.location = Vector(o["home"]) + Vector(offsets.get(o["group"], (0, 0, 0)))


# ---------------------------------------------------------------- views
def main(views):
    OUT.mkdir(parents=True, exist_ok=True)
    reset()
    mats = materials()
    objs = import_pieces(mats)
    mount = [o for n, o in objs.items() if n not in ("monitor", "cable")]
    lights(Vector((0, -20, 20)), 160)
    fl = floor(mats, -95)
    board = [n for n, o in objs.items() if o["group"] == "led_board"]

    # assembled on a monitor: framed on the mount, the monitor running out of the picture
    if "assembled_front" in views:
        show(objs, set(objs))
        move(objs, {})
        camera((-0.55, 1.0, 0.5), mount, lens=85, margin=1.18)
        render("assembled_front")
    if "assembled_back" in views:
        show(objs, set(objs))
        move(objs, {})
        camera((0.8, -1.0, 0.55), mount + [objs["cable"]], lens=85, margin=1.18)
        render("assembled_back")

    if "exploded" in views:
        names = set(objs) - {"monitor", "cable"}
        show(objs, names)
        up = 70
        off = {"dowels": (0, 0, 14), "yoke": (0, 0, 32), "kickstand": (0, 0, -30), "knob_kick": (-45, 0, -30),
               "nut_kick": (35, 0, -30), "knob_tilt": (-55, 0, up), "pin": (45, 0, up)}
        for g in POD - {"knob_tilt", "pin"}:
            off[g] = (0, 0, up)
        move(objs, off)
        fl.location.z = -70
        camera((-0.9, 1.0, 0.75), [o for n, o in objs.items() if n in names], lens=70)
        render("exploded")
        labels("exploded", [
            ("Frame", [objs["frame"]], None), ("Dowel pins (4)", [objs["dowels"]], None),
            ("Yoke", [objs["yoke"]], None), ("Kickstand", [objs["kickstand"]], None),
            ("Kickstand knob", [objs["knob_kick"]], None), ("Nut", [objs["nut_kick"]], None),
            ("Tilt knob", [objs["knob_tilt"]], None), ("Pivot pin", [objs["pin"]], None),
            ("Camera pod", [objs["case"]], None)])

    if "pod_exploded" in views:
        names = {n for n, o in objs.items() if o["group"] in POD} - {"knob_tilt"}
        show(objs, names)
        off = {"lenses": (0, 34, 0), "case": (0, 0, 0), "plunger": (0, -10, 34), "led_board": (0, -26, 0),
               "camera": (0, -52, 0), "cover": (0, -80, 0), "screws": (0, -100, 0),
               "nut_tilt": (-34, 0, 0), "pin": (34, 0, 0)}
        move(objs, off)
        fl.location.z = INFO["axis_z"] - 45
        camera((-0.75, -1.0, 0.85), [objs[n] for n in names], lens=70)
        render("pod_exploded")
        labels("pod_exploded", [
            ("Lenses (unscrewed)", [objs["lenses"]], None), ("Pod case", [objs["case"]], None),
            ("Power button plunger", [objs["plunger"]], None), ("LED / power board", [objs["led_board"]], None),
            ("IR LEDs", [objs["ir_leds"]], None), ("Camera board", [objs["cam_pcb"]], None),
            ("Cover", [objs["cover"]], None), ("M2 x 8 screws", [objs["screws"]], None),
            ("Tilt nut", [objs["nut_tilt"]], None), ("Pivot pin", [objs["pin"]], None)])

    if "inside" in views:
        names = set(objs) - {"cover", "screws", "monitor"}
        show(objs, names)
        move(objs, {})
        fl.location.z = -95
        camera((0.35, -1.0, 0.55), [objs[n] for n in names if objs[n]["group"] in POD], lens=85, margin=1.25)
        render("inside")

    for side, d in (("front", (-0.35, 1.0, 0.5)), ("back", (0.35, -1.0, 0.6))):
        if f"led_board_{side}" in views:
            names = set(board)
            show(objs, names)
            move(objs, {})
            fl.location.z = INFO["axis_z"] - 12
            camera(d, [objs[n] for n in names], lens=100, margin=1.15, w=1600, h=900)
            render(f"led_board_{side}")


if __name__ == "__main__":
    args = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
    main(set(args) or {"assembled_front", "assembled_back", "exploded", "pod_exploded", "inside",
                       "led_board_front", "led_board_back"})
