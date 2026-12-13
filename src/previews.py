# Run by CedarHub in a Blender without a window (src/previews.rs): for every model of the job
# list it renders one picture and, when asked, exports a GLB for the viewer. Model files are
# only read, scripts inside them are not run, and nothing is written but the paths of the list.
import json
import math
import os
import sys
import bpy
import numpy as np
from mathutils import Vector

SOLID = {"MESH", "CURVE", "SURFACE", "FONT", "META", "CURVES", "POINTCLOUD"}


def load(src):
    ext = src.lower().rsplit(".", 1)[-1]
    if ext == "blend":
        bpy.ops.wm.open_mainfile(filepath=src, load_ui=False, use_scripts=False)
        return
    bpy.ops.wm.read_factory_settings(use_empty=True)
    if ext == "fbx":
        bpy.ops.import_scene.fbx(filepath=src)
    elif ext == "obj":
        bpy.ops.wm.obj_import(filepath=src)
    elif ext == "stl":
        bpy.ops.wm.stl_import(filepath=src)
    elif ext in ("glb", "gltf"):
        bpy.ops.import_scene.gltf(filepath=src)
    else:
        bpy.ops.wm.usd_import(filepath=src)


def tidy():
    # In memory only: the file is never saved. Large textures are made smaller, and a texture
    # that is not there leaves the material its plain colour (Blender would paint it pink).
    for image in bpy.data.images:
        try:
            if image.source in {"FILE", "GENERATED"} and max(image.size) > 1024:
                k = 1024 / max(image.size)
                image.scale(max(1, round(image.size[0] * k)), max(1, round(image.size[1] * k)))
        except Exception:
            pass
    for material in bpy.data.materials:
        tree = material.node_tree
        for node in list(tree.nodes) if tree else []:
            if node.type == "TEX_IMAGE" and (node.image is None or max(node.image.size) == 0):
                tree.nodes.remove(node)


def bones():
    # A file with nothing but a skeleton (an animation): its bones are drawn as wedges, in the
    # pose of the middle of the animation.
    if any(ob.type in SOLID and ob.visible_get() and (ob.type != "MESH" or len(ob.data.polygons)) for ob in bpy.context.scene.objects):
        return
    for rig in [ob for ob in bpy.context.scene.objects if ob.type == "ARMATURE"]:
        action = rig.animation_data.action if rig.animation_data else None
        if action:
            bpy.context.scene.frame_set(round(sum(action.frame_range) / 2))
        verts, faces = [], []
        for bone in rig.pose.bones:
            a, b = rig.matrix_world @ bone.head, rig.matrix_world @ bone.tail
            along = b - a
            if along.length < 1e-6:
                continue
            x = along.orthogonal().normalized() * along.length * 0.14
            y = along.cross(x).normalized() * along.length * 0.14
            n, m = len(verts), a + along * 0.15
            verts += [a, m + x, m + y, m - x, m - y, b]
            faces += [(n + i, n + j, n + k) for i, j, k in ((0, 2, 1), (0, 3, 2), (0, 4, 3), (0, 1, 4), (5, 1, 2), (5, 2, 3), (5, 3, 4), (5, 4, 1))]
        if faces:
            mesh = bpy.data.meshes.new("CedarHub bones")
            mesh.from_pydata([tuple(v) for v in verts], [], faces)
            paint = bpy.data.materials.new("CedarHub bones")
            paint.use_nodes = True
            for node in paint.node_tree.nodes:
                if node.type == "BSDF_PRINCIPLED":
                    node.inputs["Base Color"].default_value = (0.75, 0.2, 0.05, 1)
            mesh.materials.append(paint)
            bpy.context.scene.collection.objects.link(bpy.data.objects.new("CedarHub bones", mesh))


# A turntable: the frames of one turn, in rows of one picture (src/previews.rs knows the same).
COLS, ROWS, FRAME = 6, 6, (528, 396)


def picture(png, turn):
    scene = bpy.context.scene
    for ob in scene.objects:
        shown = ob.type in SOLID and ob.visible_get() and ob.display_type not in {"WIRE", "BOUNDS"}
        ob.hide_render = not (shown or ob.type == "EMPTY")
    bpy.context.view_layer.update()
    deps = bpy.context.evaluated_depsgraph_get()
    points = []
    for inst in deps.object_instances:
        ob = inst.object
        if ob.type not in SOLID or ob.original.hide_render or not inst.show_self:
            continue
        m = np.array(inst.matrix_world)
        data = ob.data if ob.type == "MESH" else None
        if data is not None and len(data.vertices):
            co = np.empty(len(data.vertices) * 3, dtype=np.float32)
            data.vertices.foreach_get("co", co)
            co = co.reshape(-1, 3)[:: max(1, len(data.vertices) // 20000)]
        else:
            co = np.array([tuple(c) for c in ob.bound_box], dtype=np.float32)
        points.append(co @ m[:3, :3].T + m[:3, 3])
    if not points:
        raise RuntimeError("nothing to show")
    points = np.concatenate(points)
    points = points[np.isfinite(points).all(axis=1)]
    lo, hi = points.min(axis=0), points.max(axis=0)
    radius = max(float(np.linalg.norm(hi - lo)) / 2, 1e-6)

    # The same side the viewer starts from.
    middle = Vector(((lo + hi) / 2).tolist())
    yaw, pitch = 0.6, 0.35
    back = Vector((-math.sin(yaw) * math.cos(pitch), -math.cos(yaw) * math.cos(pitch), math.sin(pitch)))
    cam = bpy.data.objects.new("CedarHub camera", bpy.data.cameras.new("CedarHub camera"))
    scene.collection.objects.link(cam)
    cam.data.lens = 60
    cam.rotation_euler = back.to_track_quat("Z", "Y").to_euler()
    scene.camera = cam
    r = scene.render
    r.resolution_x, r.resolution_y, r.resolution_percentage = (*(FRAME if turn else (792, 594)), 100)
    r.pixel_aspect_x = r.pixel_aspect_y = 1
    r.use_border = False
    if turn:
        # The frame holds the model at every angle: what it sweeps as it turns round its middle.
        flat = points - np.array(middle)
        flat = flat[:: max(1, len(flat) // 4000)]
        swept = []
        for n in range(COLS * ROWS):
            c, d = math.cos(2 * math.pi * n / (COLS * ROWS)), math.sin(2 * math.pi * n / (COLS * ROWS))
            swept.append(np.stack([flat[:, 0] * c - flat[:, 1] * d, flat[:, 0] * d + flat[:, 1] * c, flat[:, 2]], axis=1))
        points = np.concatenate(swept) + np.array(middle)
    bpy.context.view_layer.update()
    at, _ = cam.camera_fit_coords(bpy.context.evaluated_depsgraph_get(), points.ravel().tolist())
    cam.location = Vector(at) + back * radius * 0.12
    far = (Vector(at) - middle).length
    cam.data.clip_start, cam.data.clip_end = max(far - radius * 3, radius * 0.001), far + radius * 4
    # What looks at the model hangs on one arm, which a turntable swings round the model.
    arm = bpy.data.objects.new("CedarHub arm", None)
    scene.collection.objects.link(arm)
    arm.location = middle
    bpy.context.view_layer.update()
    cam.parent, cam.matrix_parent_inverse = arm, arm.matrix_world.inverted()

    def sun(energy, yaw, pitch):
        light = bpy.data.lights.new("CedarHub sun", "SUN")
        light.energy, light.angle = energy, 0.3
        ob = bpy.data.objects.new("CedarHub sun", light)
        ob.rotation_euler = Vector((math.sin(yaw) * math.cos(pitch), -math.cos(yaw) * math.cos(pitch), math.sin(pitch))).to_track_quat("Z", "Y").to_euler()
        scene.collection.objects.link(ob)
        ob.parent = arm

    sun(2.1, 0.0, 0.8)
    sun(0.8, -1.9, 0.3)
    sun(1.6, 2.6, 0.5)
    world = bpy.data.worlds.new("CedarHub world")
    world.use_nodes = True
    for node in world.node_tree.nodes:
        if node.type == "BACKGROUND":
            node.inputs[0].default_value = (0.75, 0.8, 0.9, 1)
            node.inputs[1].default_value = 0.5
    scene.world = world
    for engine in ("BLENDER_EEVEE", "BLENDER_EEVEE_NEXT"):
        try:
            r.engine = engine
            break
        except TypeError:
            pass
    scene.eevee.taa_render_samples = 8 if turn else 16
    scene.use_nodes = False
    r.use_compositing = r.use_sequencer = r.use_freestyle = r.use_stamp = False
    r.use_simplify = True
    r.simplify_subdivision_render = 2
    r.film_transparent = True
    scene.view_settings.view_transform = "Standard"
    scene.view_settings.look = "None"
    scene.view_settings.exposure, scene.view_settings.gamma = 0, 1
    r.image_settings.file_format = "PNG"
    r.image_settings.color_mode = "RGBA"
    r.image_settings.color_depth = "8"
    r.use_file_extension = False
    r.filepath = png
    for layer in scene.view_layers:
        layer.use = layer == bpy.context.view_layer
        layer.material_override = None
    if not turn:
        bpy.ops.render.render(write_still=True)
        return
    w, h = FRAME
    sheet = np.zeros((ROWS * h, COLS * w, 4), dtype=np.float32)
    for n in range(COLS * ROWS):
        # The arm goes one way, so the model is seen to turn the other.
        arm.rotation_euler = (0, 0, -2 * math.pi * n / (COLS * ROWS))
        r.filepath = png + ".frame"
        bpy.ops.render.render(write_still=True)
        shot = bpy.data.images.load(r.filepath, check_existing=False)
        px = np.empty(w * h * 4, dtype=np.float32)
        shot.pixels.foreach_get(px)
        bpy.data.images.remove(shot)
        os.remove(r.filepath)
        # Pictures stand with their feet first in Blender; the first frame is at the top left.
        row, col = ROWS - 1 - n // COLS, n % COLS
        sheet[row * h:(row + 1) * h, col * w:(col + 1) * w] = px.reshape(h, w, 4)
    out = bpy.data.images.new("CedarHub turn", COLS * w, ROWS * h, alpha=True)
    out.alpha_mode = "STRAIGHT"
    out.pixels.foreach_set(sheet.ravel())
    out.filepath_raw, out.file_format = png, "PNG"
    out.save()


def said(*words):
    print("\nCEDARHUB", *words, flush=True)


jobs = json.load(open(sys.argv[sys.argv.index("--") + 1], encoding="utf-8"))
for n, job in enumerate(jobs):
    said("start", n)
    why = ""
    part = ".%d.part" % os.getpid()
    try:
        load(job["src"])
        tidy()
        bones()
    except Exception as e:
        said("done", n, str(e).replace("\n", " ")[:300])
        continue
    if job.get("glb"):
        try:
            bpy.ops.export_scene.gltf(filepath=job["glb"] + part + ".glb", export_format="GLB", export_apply=True, export_animations=False, export_rest_position_armature=False, export_image_format="AUTO", use_visible=True)
            os.replace(job["glb"] + part + ".glb", job["glb"])
        except Exception as e:
            why = str(e)
    for name in ("png", "turn"):
        if not job.get(name):
            continue
        try:
            picture(job[name] + part, name == "turn")
            os.replace(job[name] + part, job[name])
        except Exception as e:
            why = why or str(e)
    said("done", n, why.replace("\n", " ")[:300])
