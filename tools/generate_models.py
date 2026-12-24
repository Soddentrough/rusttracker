#!/usr/bin/env python3
"""
3D Low/Mid-Poly Procedural Mesh Generator for RustTracker (.OBJ Exporter)
Generates lightweight, topologically clean, crease-split Wavefront .OBJ models:
- supercar_f40.obj: Watertight 1980s F40/Countach wedge supercar with real wheel-arch
  cutouts, dark wheel-well tubs, contoured tires, 3D deep-dish 5-spoke rims, recessed
  headlights, circular quad taillights, louvered engine deck, airfoil rear wing,
  multi-fin diffuser, dual round exhausts, side intakes, mirrors, and framed canopy.
- streetlamp.obj: Tapered octagonal pole, curved swan-neck arm, dark cobra-head cowl,
  and recessed underside emissive diffuser lens.
- palm_tree.obj: Smooth curved tapered hexagonal trunk with 10 3D V-folded arching fronds.
- skyscraper.obj: Art-Deco setback tower with corner fins, beveled crown, and spire.
- skyscraper_wedge.obj: Cyberpunk slanted-crown monolith with wing and offset beacon.
- skyscraper_twin.obj: Twin asymmetric towers linked by a skybridge with dual spires.
"""

import math
import os


def vec_add(a, b):
    return [a[0] + b[0], a[1] + b[1], a[2] + b[2]]


def vec_sub(a, b):
    return [a[0] - b[0], a[1] - b[1], a[2] - b[2]]


def vec_scale(a, s):
    return [a[0] * s, a[1] * s, a[2] * s]


def dot(a, b):
    return a[0] * b[0] + a[1] * b[1] + a[2] * b[2]


def cross(a, b):
    return [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]


def vec_len(v):
    return math.sqrt(v[0] * v[0] + v[1] * v[1] + v[2] * v[2])


def normalize(v):
    l = vec_len(v)
    if l < 1e-7:
        return [0.0, 1.0, 0.0]
    return [v[0] / l, v[1] / l, v[2] / l]


def mirror_x(v):
    return [-v[0], v[1], v[2]]


class ObjMesh:
    def __init__(self, name):
        self.name = name
        self.vertices = []
        self.normals = []
        self.groups = {}  # group_name -> list of [v0, v1, v2]
        self.face_corners = {}  # group_name -> list of [(v0, n0), (v1, n1), (v2, n2)]
        self.current_group = "default"

    def set_group(self, name):
        self.current_group = name
        if name not in self.groups:
            self.groups[name] = []

    def add_vertex(self, x, y, z):
        self.vertices.append([float(x), float(y), float(z)])
        return len(self.vertices) - 1

    def add_tri(self, v0, v1, v2):
        if self.current_group not in self.groups:
            self.groups[self.current_group] = []
        if v0 == v1 or v1 == v2 or v2 == v0:
            return
        self.groups[self.current_group].append([v0, v1, v2])

    def add_quad(self, v0, v1, v2, v3):
        self.add_tri(v0, v1, v2)
        self.add_tri(v0, v2, v3)

    def add_oriented_quad(self, p0, p1, p2, p3, outward_dir):
        v0 = self.add_vertex(*p0)
        v1 = self.add_vertex(*p1)
        v2 = self.add_vertex(*p2)
        v3 = self.add_vertex(*p3)
        n = cross(vec_sub(p1, p0), vec_sub(p2, p0))
        if dot(n, outward_dir) >= 0.0:
            self.add_quad(v0, v1, v2, v3)
        else:
            self.add_quad(v0, v3, v2, v1)

    def add_oriented_tri(self, p0, p1, p2, outward_dir):
        v0 = self.add_vertex(*p0)
        v1 = self.add_vertex(*p1)
        v2 = self.add_vertex(*p2)
        n = cross(vec_sub(p1, p0), vec_sub(p2, p0))
        if dot(n, outward_dir) >= 0.0:
            self.add_tri(v0, v1, v2)
        else:
            self.add_tri(v0, v2, v1)

    def add_box(self, center, size):
        cx, cy, cz = center
        sx, sy, sz = size[0] * 0.5, size[1] * 0.5, size[2] * 0.5

        v0 = self.add_vertex(cx - sx, cy - sy, cz - sz)
        v1 = self.add_vertex(cx + sx, cy - sy, cz - sz)
        v2 = self.add_vertex(cx + sx, cy + sy, cz - sz)
        v3 = self.add_vertex(cx - sx, cy + sy, cz - sz)
        v4 = self.add_vertex(cx - sx, cy - sy, cz + sz)
        v5 = self.add_vertex(cx + sx, cy - sy, cz + sz)
        v6 = self.add_vertex(cx + sx, cy + sy, cz + sz)
        v7 = self.add_vertex(cx - sx, cy + sy, cz + sz)

        # Outward CCW faces
        self.add_quad(v4, v5, v6, v7)  # +Z
        self.add_quad(v1, v0, v3, v2)  # -Z
        self.add_quad(v0, v4, v7, v3)  # -X
        self.add_quad(v5, v1, v2, v6)  # +X
        self.add_quad(v7, v6, v2, v3)  # +Y
        self.add_quad(v0, v1, v5, v4)  # -Y

    def add_box_corners(self, pts):
        """
        Adds a hexahedron defined by 8 points:
        pts[0..4] = bottom/start face (-Z / rear) CCW looking from +Z
          0: (-x,-y), 1: (+x,-y), 2: (+x,+y), 3: (-x,+y)
        pts[4..8] = top/end face (+Z / front)
          4: (-x,-y), 5: (+x,-y), 6: (+x,+y), 7: (-x,+y)
        """
        vs = [self.add_vertex(*p) for p in pts]
        center = vec_scale(
            [sum(p[i] for p in pts) for i in range(3)], 1.0 / 8.0
        )
        faces = [
            (4, 5, 6, 7),
            (1, 0, 3, 2),
            (0, 4, 7, 3),
            (5, 1, 2, 6),
            (3, 7, 6, 2),
            (0, 1, 5, 4),
        ]
        for a, b, c, d in faces:
            pa, pb, pc, pd = pts[a], pts[b], pts[c], pts[d]
            fc = vec_scale([pa[i] + pb[i] + pc[i] + pd[i] for i in range(3)], 0.25)
            out_dir = vec_sub(fc, center)
            n = cross(vec_sub(pb, pa), vec_sub(pc, pa))
            if dot(n, out_dir) >= 0.0:
                self.add_quad(vs[a], vs[b], vs[c], vs[d])
            else:
                self.add_quad(vs[a], vs[d], vs[c], vs[b])

    def add_loft(self, rings, closed=True, cap_start=False, cap_end=False):
        """
        Lofts a surface through a list of rings (each ring is a list of [x,y,z] points
        with identical length >= 2). Ensures outward CCW winding using ring centroids.
        """
        if len(rings) < 2:
            return
        m = len(rings[0])
        ring_vids = []
        ring_centers = []
        for ring in rings:
            assert len(ring) == m
            ring_vids.append([self.add_vertex(*p) for p in ring])
            ring_centers.append(
                vec_scale([sum(p[k] for p in ring) for k in range(3)], 1.0 / m)
            )

        count = m if closed else m - 1
        for i in range(len(rings) - 1):
            r0 = ring_vids[i]
            r1 = ring_vids[i + 1]
            p_r0 = rings[i]
            p_r1 = rings[i + 1]
            c_mid = vec_scale(vec_add(ring_centers[i], ring_centers[i + 1]), 0.5)
            for j in range(count):
                jn = (j + 1) % m
                v0, v1, v2, v3 = r0[j], r0[jn], r1[jn], r1[j]
                p0, p1, p2, p3 = p_r0[j], p_r0[jn], p_r1[jn], p_r1[j]
                if closed:
                    fc = vec_scale(
                        [p0[k] + p1[k] + p2[k] + p3[k] for k in range(3)], 0.25
                    )
                    out_dir = vec_sub(fc, c_mid)
                    n = cross(vec_sub(p1, p0), vec_sub(p2, p0))
                    if dot(n, out_dir) >= 0.0:
                        self.add_quad(v0, v1, v2, v3)
                    else:
                        self.add_quad(v0, v3, v2, v1)
                else:
                    self.add_quad(v0, v1, v2, v3)

        if cap_start and closed and m >= 3:
            c_pos = ring_centers[0]
            vc = self.add_vertex(*c_pos)
            out_dir = vec_sub(ring_centers[0], ring_centers[1])
            for j in range(m):
                jn = (j + 1) % m
                p0, p1 = rings[0][j], rings[0][jn]
                n = cross(vec_sub(p0, c_pos), vec_sub(p1, c_pos))
                if dot(n, out_dir) >= 0.0:
                    self.add_tri(vc, ring_vids[0][j], ring_vids[0][jn])
                else:
                    self.add_tri(vc, ring_vids[0][jn], ring_vids[0][j])

        if cap_end and closed and m >= 3:
            c_pos = ring_centers[-1]
            vc = self.add_vertex(*c_pos)
            out_dir = vec_sub(ring_centers[-1], ring_centers[-2])
            for j in range(m):
                jn = (j + 1) % m
                p0, p1 = rings[-1][j], rings[-1][jn]
                n = cross(vec_sub(p0, c_pos), vec_sub(p1, c_pos))
                if dot(n, out_dir) >= 0.0:
                    self.add_tri(vc, ring_vids[-1][j], ring_vids[-1][jn])
                else:
                    self.add_tri(vc, ring_vids[-1][jn], ring_vids[-1][j])

    def add_cylinder(self, p0, p1, r0, r1, segs=12, cap0=True, cap1=True):
        axis = vec_sub(p1, p0)
        axis_len = vec_len(axis)
        if axis_len < 1e-6:
            return
        t = vec_scale(axis, 1.0 / axis_len)
        ref = [0.0, 1.0, 0.0] if abs(t[1]) < 0.9 else [1.0, 0.0, 0.0]
        u = normalize(cross(t, ref))
        v = cross(t, u)

        ring0 = []
        ring1 = []
        for i in range(segs):
            ang = i * (2.0 * math.pi / segs)
            ca, sa = math.cos(ang), math.sin(ang)
            d = vec_add(vec_scale(u, ca), vec_scale(v, sa))
            ring0.append(vec_add(p0, vec_scale(d, r0)))
            ring1.append(vec_add(p1, vec_scale(d, r1)))

        self.add_loft([ring0, ring1], closed=True, cap_start=cap0, cap_end=cap1)

    def add_tube_along_path(self, points, radii, segs=8, cap_start=False, cap_end=False):
        """Sweeps a circular ring along a 3D polyline using parallel-transport frames."""
        if len(points) < 2:
            return
        tangents = []
        for i in range(len(points)):
            if i == 0:
                t = normalize(vec_sub(points[1], points[0]))
            elif i == len(points) - 1:
                t = normalize(vec_sub(points[-1], points[-2]))
            else:
                t = normalize(vec_sub(points[i + 1], points[i - 1]))
            tangents.append(t)

        t0 = tangents[0]
        ref = [0.0, 0.0, 1.0] if abs(t0[2]) < 0.9 else [1.0, 0.0, 0.0]
        u = normalize(cross(t0, ref))
        v = normalize(cross(t0, u))

        rings = []
        for i, (pt, rad, t) in enumerate(zip(points, radii, tangents)):
            if i > 0:
                # Re-orthogonalize u against new tangent (parallel transport)
                u_proj = vec_sub(u, vec_scale(t, dot(u, t)))
                if vec_len(u_proj) > 1e-6:
                    u = normalize(u_proj)
                v = normalize(cross(t, u))
            ring = []
            for j in range(segs):
                ang = j * (2.0 * math.pi / segs)
                ca, sa = math.cos(ang), math.sin(ang)
                d = vec_add(vec_scale(u, ca), vec_scale(v, sa))
                ring.append(vec_add(pt, vec_scale(d, rad)))
            rings.append(ring)

        self.add_loft(rings, closed=True, cap_start=cap_start, cap_end=cap_end)

    def compute_normals(self, crease_deg=38.0):
        """
        Crease-angle split per-face-corner normal computation.
        Smooths normals across faces in the same group sharing a vertex position
        when the angle between face normals is <= crease_deg; splits hard creases.
        Deduplicates quantized unit normals into self.normals.
        """
        cos_thresh = math.cos(math.radians(crease_deg))
        self.normals = []
        self.face_corners = {}
        normal_dedup = {}

        def get_or_add_normal(n):
            nu = normalize(n)
            key = (round(nu[0], 5), round(nu[1], 5), round(nu[2], 5))
            if key in normal_dedup:
                return normal_dedup[key]
            idx = len(self.normals)
            self.normals.append(nu)
            normal_dedup[key] = idx
            return idx

        for g_name, faces in self.groups.items():
            # Map quantized vertex positions -> list of (area_fn, unit_fn) within this group
            pos_faces = {}
            face_data = []
            for face in faces:
                p0 = self.vertices[face[0]]
                p1 = self.vertices[face[1]]
                p2 = self.vertices[face[2]]
                area_fn = cross(vec_sub(p1, p0), vec_sub(p2, p0))
                flen = vec_len(area_fn)
                if flen < 1e-8:
                    unit_fn = [0.0, 1.0, 0.0]
                else:
                    unit_fn = [area_fn[0] / flen, area_fn[1] / flen, area_fn[2] / flen]
                face_data.append((face, area_fn, unit_fn))
                for v_idx in face:
                    pv = self.vertices[v_idx]
                    pkey = (round(pv[0], 5), round(pv[1], 5), round(pv[2], 5))
                    pos_faces.setdefault(pkey, []).append((area_fn, unit_fn))

            g_corners = []
            for face, area_fn, unit_fn in face_data:
                corners = []
                for v_idx in face:
                    pv = self.vertices[v_idx]
                    pkey = (round(pv[0], 5), round(pv[1], 5), round(pv[2], 5))
                    acc = [0.0, 0.0, 0.0]
                    for o_area, o_unit in pos_faces[pkey]:
                        if dot(unit_fn, o_unit) >= cos_thresh:
                            acc[0] += o_area[0]
                            acc[1] += o_area[1]
                            acc[2] += o_area[2]
                    if vec_len(acc) < 1e-8:
                        acc = unit_fn
                    vn_idx = get_or_add_normal(acc)
                    corners.append((v_idx, vn_idx))
                g_corners.append(corners)
            self.face_corners[g_name] = g_corners

    def export_obj(self, filepath, crease_deg=38.0):
        self.compute_normals(crease_deg=crease_deg)
        with open(filepath, "w") as f:
            f.write(f"# Wavefront OBJ: {self.name}\n")
            f.write("# Exported by RustTracker Toolchain\n\n")

            for v in self.vertices:
                f.write(f"v {v[0]:.6f} {v[1]:.6f} {v[2]:.6f}\n")
            f.write("\n")

            for n in self.normals:
                f.write(f"vn {n[0]:.6f} {n[1]:.6f} {n[2]:.6f}\n")
            f.write("\n")

            for g_name, corners_list in self.face_corners.items():
                if not corners_list:
                    continue
                f.write(f"g {g_name}\n")
                for corners in corners_list:
                    c0, c1, c2 = corners
                    f.write(
                        f"f {c0[0]+1}//{c0[1]+1} {c1[0]+1}//{c1[1]+1} {c2[0]+1}//{c2[1]+1}\n"
                    )
                f.write("\n")

        tri_count = sum(len(f) for f in self.groups.values())
        print(
            f"Generated {filepath}: {len(self.vertices)} vertices, "
            f"{len(self.normals)} normals, {tri_count} triangles across {len(self.groups)} groups."
        )


def generate_supercar():
    """
    Watertight 1980s F40 / Countach inspired wedge supercar.
    Placed at car_origin = [0.0, 0.375, 5.2], so y_local = -0.375 is ground (y_world = 0.0).
    +Z = front, -Z = rear.
    Front axle: z=+1.15, y=-0.06, r=0.315 (top=+0.255, bottom=-0.375), width=0.24, x=±0.92 (inner ±0.80, outer ±1.04)
    Rear axle:  z=-1.05, y=-0.04, r=0.335 (top=+0.295, bottom=-0.375), width=0.30, x=±0.94 (inner ±0.79, outer ±1.09)
    """
    mesh = ObjMesh("Supercar F40 / Countach")

    def add_sym_quad(p0, p1, p2, p3, out_dir):
        mesh.add_oriented_quad(p0, p1, p2, p3, out_dir)
        mesh.add_oriented_quad(
            mirror_x(p0), mirror_x(p1), mirror_x(p2), mirror_x(p3), mirror_x(out_dir)
        )

    def add_sym_tri(p0, p1, p2, out_dir):
        mesh.add_oriented_tri(p0, p1, p2, out_dir)
        mesh.add_oriented_tri(
            mirror_x(p0), mirror_x(p1), mirror_x(p2), mirror_x(out_dir)
        )

    def add_center_quad(x_half, p_a, p_b, out_dir):
        """Quad spanning from -x_half to +x_half between Y/Z pairs p_a=(y,z), p_b=(y,z)."""
        p0 = [-x_half, p_a[0], p_a[1]]
        p1 = [x_half, p_a[0], p_a[1]]
        p2 = [x_half, p_b[0], p_b[1]]
        p3 = [-x_half, p_b[0], p_b[1]]
        mesh.add_oriented_quad(p0, p1, p2, p3, out_dir)

    # Wheel-arch constants (strict clearance above tires!)
    f_cz, f_cy, f_arch_r = 1.15, -0.06, 0.365  # top=0.305 (+5.0cm above tire 0.255)
    r_cz, r_cy, r_arch_r = -1.05, -0.04, 0.390  # top=0.350 (+5.5cm above tire 0.295)
    n_arch = 10  # smooth circular wheel-arch cutouts in close-up views

    def arch_pts(cz, cy, rad, n):
        pts = []
        for i in range(n + 1):
            ang = math.pi * i / n  # 0 (+Z front of arch) -> pi (-Z rear of arch)
            z = cz + math.cos(ang) * rad
            y = cy + math.sin(ang) * rad
            pts.append((z, y))
        return pts

    f_arch = arch_pts(f_cz, f_cy, f_arch_r, n_arch)
    r_arch = arch_pts(r_cz, r_cy, r_arch_r, n_arch)

    # Longitudinal height curves for smooth wedge hood and raised fenders
    def hood_y(z):
        # z=0.78 -> 0.315, z=1.15 -> 0.295, z=1.52 -> 0.220, z=1.90 -> 0.110, z=2.13 -> 0.020
        t = (z - 0.78) / (2.13 - 0.78)
        t = max(0.0, min(1.0, t))
        return 0.315 - 0.295 * (t ** 1.45)

    def hood_width(z):
        return 0.74 - 0.22 * max(0.0, (z - 1.50) / 0.63)

    def front_fender_crest_y(z):
        # Stays well above front tire top (0.255) and arch top (0.305)
        if z >= 1.15:
            t = (z - 1.15) / (2.06 - 1.15)
            return 0.375 - 0.240 * (t ** 1.65)
        else:
            t = (1.15 - z) / (1.15 - 0.78)
            return 0.375 - 0.015 * t

    def front_fender_lip_x(z):
        # Clears outer tire face 1.04 cleanly
        return 1.075 - 0.03 * ((z - 1.15) / 0.90) ** 2

    def rear_haunch_crest_y(z):
        # Stays well above rear tire top (0.295) and arch top (0.350)
        if z >= -1.05:
            t = (z - (-1.05)) / (-0.64 - (-1.05))
            return 0.435 - 0.060 * (t ** 1.4)
        else:
            t = (-1.05 - z) / (-1.05 - (-1.86))
            return 0.435 - 0.095 * (t ** 1.3)

    def rear_haunch_lip_x(z):
        # Clears outer rear tire face 1.09 cleanly
        return 1.140 - 0.04 * ((z + 1.05) / 0.85) ** 2

    def side_top_x(z):
        # Slightly tucked shoulder relative to flared arch lip
        if z > 0.78:
            return front_fender_lip_x(z) - 0.06
        if z < -0.66:
            return rear_haunch_lip_x(z) - 0.06
        t = (0.78 - z) / (0.78 - (-0.66))
        return 1.015 + 0.065 * t

    # =========================================================================
    # 1. PAINTED BODY SHELL (g paint)
    # =========================================================================
    mesh.set_group("paint")

    # 1a. Sculpted Hood (continuous crown ridge matching exact shared seam vertices)
    hood_zs = [0.785, 1.05, 1.32, 1.56, 1.82, 2.02, 2.13]
    for i in range(len(hood_zs) - 1):
        z0, z1 = hood_zs[i], hood_zs[i + 1]
        y0, y1 = hood_y(z0), hood_y(z1)
        w0, w1 = hood_width(z0), hood_width(z1)
        yc0, yc1 = y0 + 0.012, y1 + 0.012
        add_sym_quad(
            [0.0, yc0, z0], [w0, y0, z0], [w1, y1, z1], [0.0, yc1, z1], [0.0, 1.0, 0.2]
        )

    # 1b. Front Fender Inner Tops (bridging hood edge up to raised fender crest)
    # Use matching Z stations over the front wheel arch for crisp flow
    ff_top_zs = [f_arch[i][0] for i in range(n_arch, -1, -1)] + [1.82, 2.02, 2.12]
    for i in range(len(ff_top_zs) - 1):
        z0, z1 = ff_top_zs[i], ff_top_zs[i + 1]
        w_in0 = hood_width(z0)
        w_in1 = hood_width(z1)
        x_cr0 = side_top_x(z0) - (0.08 if z0 > 1.82 else 0.0)
        x_cr1 = side_top_x(z1) - (0.08 if z1 > 1.82 else 0.0)
        x_lip0 = front_fender_lip_x(z0) - (0.14 if z0 > 1.82 else 0.0)
        x_lip1 = front_fender_lip_x(z1) - (0.14 if z1 > 1.82 else 0.0)
        y_in0, y_in1 = hood_y(z0), hood_y(z1)
        y_cr0, y_cr1 = front_fender_crest_y(z0), front_fender_crest_y(z1)
        # Slope from hood edge up to fender crest (classic F40 fender ridge)
        add_sym_quad(
            [w_in0, y_in0, z0],
            [x_cr0, y_cr0, z0],
            [x_cr1, y_cr1, z1],
            [w_in1, y_in1, z1],
            [0.2, 1.0, 0.2],
        )
        # Outer chamfered crown shoulder curving down to arch lip plane
        y_sh0 = y_cr0 - 0.045
        y_sh1 = y_cr1 - 0.045
        add_sym_quad(
            [x_cr0, y_cr0, z0],
            [x_lip0, y_sh0, z0],
            [x_lip1, y_sh1, z1],
            [x_cr1, y_cr1, z1],
            [0.75, 0.65, 0.1],
        )

    # 1c. Front Wheel Arch Outer Fender Wall & Rolled Lip (strictly clears tire!)
    f_well_in = 0.74
    for i in range(n_arch):
        z0, ya0 = f_arch[i]
        z1, ya1 = f_arch[i + 1]
        xl0 = front_fender_lip_x(z0)
        xl1 = front_fender_lip_x(z1)
        ysh0 = front_fender_crest_y(z0) - 0.045
        ysh1 = front_fender_crest_y(z1) - 0.045
        # Ensure shoulder always stays above arch lip
        ysh0 = max(ysh0, ya0 + 0.025)
        ysh1 = max(ysh1, ya1 + 0.025)
        add_sym_quad(
            [xl0, ya0, z0],
            [xl1, ya1, z1],
            [xl1, ysh1, z1],
            [xl0, ysh0, z0],
            [1.0, 0.0, 0.0],
        )
        # Rolled inner arch lip (2.5 cm thick painted flange into wheel well)
        add_sym_quad(
            [xl0, ya0, z0],
            [xl0 - 0.035, ya0, z0],
            [xl1 - 0.035, ya1, z1],
            [xl1, ya1, z1],
            [0.0, -1.0, 0.0],
        )

    # 1d. Front Bumper Fascia & Corners (closed down to splitter top y=-0.16)
    z_f_arch_lead = f_arch[0][0]  # 1.515
    y_f_arch_lead = f_arch[0][1]  # -0.06
    xl_lead = front_fender_lip_x(z_f_arch_lead)
    ysh_lead = front_fender_crest_y(z_f_arch_lead) - 0.045
    # Side skirt extension ahead of front arch (z=1.515 .. 2.02)
    add_sym_quad(
        [xl_lead, -0.17, z_f_arch_lead],
        [xl_lead - 0.06, -0.17, 1.82],
        [xl_lead - 0.06, front_fender_crest_y(1.82) - 0.045, 1.82],
        [xl_lead, ysh_lead, z_f_arch_lead],
        [1.0, 0.0, 0.2],
    )
    add_sym_quad(
        [xl_lead - 0.06, -0.17, 1.82],
        [front_fender_lip_x(2.02) - 0.14, -0.16, 2.02],
        [front_fender_lip_x(2.02) - 0.14, front_fender_crest_y(2.02) - 0.045, 2.02],
        [xl_lead - 0.06, front_fender_crest_y(1.82) - 0.045, 1.82],
        [0.9, 0.0, 0.45],
    )
    # Front corner cheek turning smoothly around rounded bevel station (z=2.02 -> 2.075 -> 2.11)
    x_fc = front_fender_lip_x(2.02) - 0.14
    y_fc_top = front_fender_crest_y(2.02) - 0.045
    x_fc_mid = 0.895
    z_fc_mid = 2.078
    y_fc_mid_top = 0.068
    add_sym_quad(
        [x_fc, -0.16, 2.02],
        [x_fc_mid, -0.16, z_fc_mid],
        [x_fc_mid, y_fc_mid_top, z_fc_mid],
        [x_fc, y_fc_top, 2.02],
        [0.72, 0.0, 0.70],
    )
    add_sym_quad(
        [x_fc_mid, -0.16, z_fc_mid],
        [0.82, -0.16, 2.11],
        [0.82, 0.05, 2.11],
        [x_fc_mid, y_fc_mid_top, z_fc_mid],
        [0.42, 0.0, 0.91],
    )
    # Upper nose bumper bar between hood tip and front intake grille (y = 0.01 .. hood_y(2.13))
    add_sym_quad(
        [0.0, -0.01, 2.155],
        [0.82, -0.01, 2.11],
        [0.82, 0.05, 2.11],
        [0.0, 0.05, 2.155],
        [0.0, 0.15, 1.0],
    )
    # Bridge nose top bar (z=2.155 -> 2.13)
    add_sym_quad(
        [0.0, 0.05, 2.155],
        [0.82, 0.05, 2.11],
        [0.52, hood_y(2.13), 2.13],
        [0.0, hood_y(2.13) + 0.01, 2.13],
        [0.0, 0.8, 0.6],
    )
    # Lower painted bumper pillars framing outer edges of front grille
    add_sym_quad(
        [0.82, -0.16, 2.11],
        [0.72, -0.16, 2.13],
        [0.72, -0.01, 2.13],
        [0.82, -0.01, 2.11],
        [0.2, 0.0, 1.0],
    )
    # Chin lip bridge across very front below grille
    add_sym_quad(
        [0.0, -0.16, 2.165],
        [0.82, -0.16, 2.11],
        [0.82, -0.115, 2.11],
        [0.0, -0.115, 2.165],
        [0.0, 0.0, 1.0],
    )

    # 1e. Doors & Mid-Body Flanks (z = 0.785 -> -0.660, terminating cleanly BEFORE arches!)
    z_f_trail = f_arch[-1][0]  # 0.785
    z_r_lead = r_arch[0][0]  # -0.660
    door_zs = [z_f_trail, 0.35, -0.15, z_r_lead]
    for i in range(len(door_zs) - 1):
        z0, z1 = door_zs[i], door_zs[i + 1]
        # Top shoulder meets window sill / beltline
        xt0 = side_top_x(z0)
        xt1 = side_top_x(z1)
        xb0 = 1.090 if z0 > 0.0 else 1.122
        xb1 = 1.090 if z1 > 0.0 else 1.122
        if i == 0:
            xb0 = front_fender_lip_x(z_f_trail)
        if i == len(door_zs) - 2:
            xb1 = rear_haunch_lip_x(z_r_lead)
        y_belt0 = 0.345 + 0.03 * ((0.785 - z0) / 1.445)
        y_belt1 = 0.345 + 0.03 * ((0.785 - z1) / 1.445)
        y_mid0 = 0.16
        y_mid1 = 0.16
        # Upper door flank (tumblehome catches sunset/sky reflections)
        add_sym_quad(
            [xb0, y_mid0, z0],
            [xb1, y_mid1, z1],
            [xt1, y_belt1, z1],
            [xt0, y_belt0, z0],
            [1.0, 0.32, 0.0],
        )
        # Lower sculpted door flank tucked inward by 0.06 toward rocker sill (catches dark road/underglow)
        x_low0 = xb0 - 0.06
        x_low1 = xb1 - 0.06
        if i == 2:
            # Deeper inward pinch behind intake opening
            x_low0 -= 0.02
        add_sym_quad(
            [x_low0, -0.18, z0],
            [x_low1, -0.18, z1],
            [xb1, y_mid1, z1],
            [xb0, y_mid0, z0],
            [1.0, -0.20, 0.0],
        )
        # Flat painted door belt ledge inward toward cabin glass sill
        x_sill0 = 0.78 - 0.04 * max(0.0, (z0 - 0.0) / 0.785)
        x_sill1 = 0.78 - 0.04 * max(0.0, (z1 - 0.0) / 0.785)
        add_sym_quad(
            [xt0, y_belt0, z0],
            [xt1, y_belt1, z1],
            [x_sill1, y_belt1 - 0.015, z1],
            [x_sill0, y_belt0 - 0.015, z0],
            [0.1, 1.0, 0.0],
        )

    # Close front arch rear lower tab & rear arch front lower tab cleanly to door/rocker
    add_sym_quad(
        [front_fender_lip_x(z_f_trail), -0.18, z_f_trail],
        [front_fender_lip_x(z_f_trail), -0.06, z_f_trail],
        [f_well_in, -0.06, z_f_trail],
        [f_well_in, -0.18, z_f_trail],
        [0.0, 0.0, 1.0],
    )
    add_sym_quad(
        [rear_haunch_lip_x(z_r_lead), -0.18, z_r_lead],
        [0.74, -0.18, z_r_lead],
        [0.74, -0.04, z_r_lead],
        [rear_haunch_lip_x(z_r_lead), -0.04, z_r_lead],
        [0.0, 0.0, -1.0],
    )
    # Close front arch lead lower tab
    add_sym_quad(
        [front_fender_lip_x(z_f_arch_lead), -0.17, z_f_arch_lead],
        [f_well_in, -0.17, z_f_arch_lead],
        [f_well_in, y_f_arch_lead, z_f_arch_lead],
        [front_fender_lip_x(z_f_arch_lead), y_f_arch_lead, z_f_arch_lead],
        [0.0, 0.0, -1.0],
    )

    # 1f. Rear Flared Haunches & Rear Wheel Arch Cutouts
    r_well_in = 0.74
    for i in range(n_arch):
        z0, ya0 = r_arch[i]
        z1, ya1 = r_arch[i + 1]
        xl0 = rear_haunch_lip_x(z0)
        xl1 = rear_haunch_lip_x(z1)
        xcr0 = side_top_x(z0)
        xcr1 = side_top_x(z1)
        ycr0 = rear_haunch_crest_y(z0)
        ycr1 = rear_haunch_crest_y(z1)
        ysh0 = max(ycr0 - 0.045, ya0 + 0.025)
        ysh1 = max(ycr1 - 0.045, ya1 + 0.025)
        # Outer wall above rear wheel arch
        add_sym_quad(
            [xl0, ya0, z0],
            [xl1, ya1, z1],
            [xl1, ysh1, z1],
            [xl0, ysh0, z0],
            [1.0, 0.0, 0.0],
        )
        # Rolled inner arch lip (3.5 cm)
        add_sym_quad(
            [xl0, ya0, z0],
            [xl0 - 0.035, ya0, z0],
            [xl1 - 0.035, ya1, z1],
            [xl1, ya1, z1],
            [0.0, -1.0, 0.0],
        )
        # Outer chamfer shoulder
        add_sym_quad(
            [xcr0, ycr0, z0],
            [xl0, ysh0, z0],
            [xl1, ysh1, z1],
            [xcr1, ycr1, z1],
            [0.7, 0.7, 0.0],
        )
        # Haunch top deck curving inward to rear engine deck / buttress edge
        add_sym_quad(
            [0.70, ycr0 - 0.02, z0],
            [xcr0, ycr0, z0],
            [xcr1, ycr1, z1],
            [0.70, ycr1 - 0.02, z1],
            [0.1, 1.0, 0.0],
        )

    # Rear quarter panel behind rear wheel arch (z = -1.440 .. -1.89)
    z_r_trail = r_arch[-1][0]  # -1.440
    xl_rt = rear_haunch_lip_x(z_r_trail)
    ysh_rt = rear_haunch_crest_y(z_r_trail) - 0.045
    add_sym_quad(
        [xl_rt, -0.18, z_r_trail],
        [1.04, -0.16, -1.89],
        [1.04, 0.29, -1.89],
        [xl_rt, ysh_rt, z_r_trail],
        [1.0, 0.0, -0.15],
    )
    add_sym_quad(
        [side_top_x(z_r_trail), rear_haunch_crest_y(z_r_trail), z_r_trail],
        [xl_rt, ysh_rt, z_r_trail],
        [1.04, 0.29, -1.89],
        [0.98, 0.34, -1.89],
        [0.7, 0.7, -0.15],
    )
    add_sym_quad(
        [0.70, rear_haunch_crest_y(z_r_trail) - 0.02, z_r_trail],
        [side_top_x(z_r_trail), rear_haunch_crest_y(z_r_trail), z_r_trail],
        [0.98, 0.34, -1.89],
        [0.64, 0.32, -1.89],
        [0.0, 1.0, -0.15],
    )
    # Close rear arch rear inner lip tab
    add_sym_quad(
        [xl_rt, -0.18, z_r_trail],
        [xl_rt, -0.04, z_r_trail],
        [r_well_in, -0.04, z_r_trail],
        [r_well_in, -0.18, z_r_trail],
        [0.0, 0.0, 1.0],
    )

    # Rear fascia painted perimeter frame (z = -1.89)
    add_sym_quad(
        [0.0, 0.28, -1.89],
        [0.98, 0.28, -1.89],
        [0.98, 0.34, -1.89],
        [0.0, 0.325, -1.89],
        [0.0, 0.2, -1.0],
    )
    add_sym_quad(
        [0.94, -0.16, -1.89],
        [1.04, -0.16, -1.89],
        [1.04, 0.29, -1.89],
        [0.94, 0.29, -1.89],
        [0.2, 0.0, -1.0],
    )
    add_sym_quad(
        [0.0, -0.05, -1.89],
        [0.96, -0.05, -1.89],
        [0.96, 0.01, -1.89],
        [0.0, 0.01, -1.89],
        [0.0, 0.0, -1.0],
    )

    # 1g. Cabin Roof, Framed A-Pillars, B-Pillars & F40 Fastback C-Pillar Buttresses
    # Roof crown (y <= 0.56 so Hood camera at y=0.685, z=0.22 has completely clear sightline!)
    roof_f_z, roof_r_z = 0.06, -0.52
    add_sym_quad(
        [0.0, 0.560, roof_f_z],
        [0.64, 0.542, roof_f_z],
        [0.66, 0.542, roof_r_z],
        [0.0, 0.560, roof_r_z],
        [0.0, 1.0, 0.0],
    )
    # Front roof header lip (thin painted frame bar above windshield)
    add_sym_quad(
        [0.0, 0.542, roof_f_z + 0.04],
        [0.64, 0.526, roof_f_z + 0.04],
        [0.64, 0.542, roof_f_z],
        [0.0, 0.560, roof_f_z],
        [0.0, 0.7, 0.7],
    )
    # Painted A-pillars (slim 5.5cm tapered pillars framing windshield + side glass)
    for sgn in (-1.0, 1.0):
        pts_a = [
            [sgn * 0.70, 0.29, 0.785],
            [sgn * 0.78, 0.29, 0.785],
            [sgn * 0.78, 0.345, 0.76],
            [sgn * 0.70, 0.345, 0.76],
            [sgn * 0.59, 0.515, 0.08],
            [sgn * 0.65, 0.515, 0.08],
            [sgn * 0.65, 0.545, 0.05],
            [sgn * 0.59, 0.545, 0.05],
        ]
        mesh.add_box_corners(pts_a)

        # Painted B-pillar strip separating side door glass from quarter vent
        pts_b = [
            [sgn * 0.76, 0.355, -0.34],
            [sgn * 0.80, 0.355, -0.34],
            [sgn * 0.80, 0.355, -0.27],
            [sgn * 0.76, 0.355, -0.27],
            [sgn * 0.64, 0.525, -0.36],
            [sgn * 0.68, 0.525, -0.36],
            [sgn * 0.68, 0.542, -0.29],
            [sgn * 0.64, 0.542, -0.29],
        ]
        mesh.add_box_corners(pts_b)

        # Swept F40 fastback C-pillar flying buttress connecting roof down to rear haunch/tail
        pts_c = [
            [sgn * 0.62, 0.33, -1.78],
            [sgn * 0.72, 0.33, -1.78],
            [sgn * 0.74, 0.42, -1.05],
            [sgn * 0.60, 0.44, -1.05],
            [sgn * 0.56, 0.52, -0.52],
            [sgn * 0.68, 0.52, -0.52],
            [sgn * 0.68, 0.548, -0.48],
            [sgn * 0.56, 0.548, -0.48],
        ]
        mesh.add_box_corners(pts_c)

    # 1h. Integrated F40 High-Mount Rear Wing (swept pylons rising from rear haunches + cambered airfoil)
    for sgn in (-1.0, 1.0):
        # Swept wide-base pylon firmly rooted in rear haunch (y=0.30..0.60)
        pylon = [
            [sgn * 0.90, 0.29, -1.84],
            [sgn * 1.02, 0.29, -1.84],
            [sgn * 1.02, 0.29, -1.52],
            [sgn * 0.90, 0.29, -1.52],
            [sgn * 0.97, 0.60, -1.90],
            [sgn * 1.04, 0.60, -1.90],
            [sgn * 1.04, 0.60, -1.62],
            [sgn * 0.97, 0.60, -1.62],
        ]
        mesh.add_box_corners(pylon)

        # Tapered vertical wing endplate
        endplate = [
            [sgn * 1.06, 0.50, -1.96],
            [sgn * 1.10, 0.50, -1.96],
            [sgn * 1.10, 0.50, -1.59],
            [sgn * 1.06, 0.50, -1.59],
            [sgn * 1.06, 0.67, -1.98],
            [sgn * 1.10, 0.67, -1.98],
            [sgn * 1.10, 0.64, -1.62],
            [sgn * 1.06, 0.64, -1.62],
        ]
        mesh.add_box_corners(endplate)

    # Cambered 6-point airfoil blade spanning between endplates
    airfoil_yz = [
        (0.575, -1.60),  # leading edge
        (0.612, -1.70),  # upper cambered front
        (0.628, -1.85),  # upper mid
        (0.635, -1.97),  # trailing edge upper
        (0.598, -1.95),  # trailing edge lower
        (0.572, -1.76),  # lower concave mid
    ]
    ring_l = [[-1.08, y, z] for (y, z) in airfoil_yz]
    ring_r = [[1.08, y, z] for (y, z) in airfoil_yz]
    mesh.add_loft([ring_l, ring_r], closed=True, cap_start=False, cap_end=False)

    # 1i. Twin Aerodynamic Side Mirrors (stalk + teardrop housing)
    for sgn in (-1.0, 1.0):
        # Stalk attached to door sill at z=0.40
        stalk = [
            [sgn * 0.88, 0.32, 0.42],
            [sgn * 0.99, 0.35, 0.40],
            [sgn * 0.99, 0.35, 0.47],
            [sgn * 0.88, 0.32, 0.49],
            [sgn * 0.88, 0.35, 0.42],
            [sgn * 0.99, 0.38, 0.40],
            [sgn * 0.99, 0.38, 0.47],
            [sgn * 0.88, 0.35, 0.49],
        ]
        mesh.add_box_corners(stalk)
        # Tapered mirror pod
        mesh.add_box([sgn * 1.06, 0.385, 0.435], [0.15, 0.085, 0.11])

    # =========================================================================
    # 2. GLASS CANOPY (g glass)
    # =========================================================================
    mesh.set_group("glass")

    # Raked front windshield framed cleanly by painted A-pillars & roof header
    add_center_quad(0.69, (0.298, 0.780), (0.530, 0.095), [0.0, 0.9, 0.45])
    # Side door window & quarter glass (slightly recessed inside pillar frame)
    add_sym_quad(
        [0.77, 0.335, 0.74],
        [0.79, 0.36, -0.30],
        [0.66, 0.53, -0.32],
        [0.62, 0.52, 0.08],
        [1.0, 0.35, 0.0],
    )
    add_sym_quad(
        [0.79, 0.36, -0.30],
        [0.77, 0.37, -0.66],
        [0.65, 0.515, -0.52],
        [0.66, 0.53, -0.32],
        [1.0, 0.35, -0.1],
    )
    # Rear cabin bulkhead glass window beneath louvered engine deck
    add_center_quad(0.56, (0.525, -0.51), (0.37, -0.58), [0.0, 0.25, -0.95])

    # =========================================================================
    # 3. CARBON FIBER: UNDERBODY, WHEEL WELLS, SPLITTER, DIFFUSER, LOUVERS, INTAKES
    # =========================================================================
    mesh.set_group("carbon")

    # 3a. Solid flat underbody floor pan sealing the entire chassis (y = -0.22)
    add_center_quad(0.75, (-0.22, 1.98), (-0.22, -1.88), [0.0, -1.0, 0.0])

    # 3b. Integrated front air dam / splitter (flush under bumper, zero floating gap!)
    sp_l = [-0.96, -0.22, 2.04]
    sp_ml = [-0.78, -0.22, 2.20]
    sp_mr = [0.78, -0.22, 2.20]
    sp_r = [0.96, -0.22, 2.04]
    sp_bl = [-0.98, -0.22, 1.72]
    sp_br = [0.98, -0.22, 1.72]
    h_sp = 0.06
    for a, b, out_d in [
        (sp_l, sp_ml, [-0.6, 0.0, 0.8]),
        (sp_ml, sp_mr, [0.0, 0.0, 1.0]),
        (sp_mr, sp_r, [0.6, 0.0, 0.8]),
        (sp_r, sp_br, [1.0, 0.0, 0.0]),
        (sp_bl, sp_l, [-1.0, 0.0, 0.0]),
    ]:
        mesh.add_oriented_quad(
            a, b, [b[0], b[1] + h_sp, b[2]], [a[0], a[1] + h_sp, a[2]], out_d
        )
    # Splitter top & bottom caps
    mesh.add_oriented_quad(
        [sp_bl[0], -0.16, sp_bl[2]],
        [sp_br[0], -0.16, sp_br[2]],
        [sp_mr[0], -0.16, sp_mr[2]],
        [sp_ml[0], -0.16, sp_ml[2]],
        [0.0, 1.0, 0.0],
    )
    mesh.add_oriented_tri(
        [sp_bl[0], -0.16, sp_bl[2]],
        [sp_ml[0], -0.16, sp_ml[2]],
        [sp_l[0], -0.16, sp_l[2]],
        [0.0, 1.0, 0.0],
    )
    mesh.add_oriented_tri(
        [sp_br[0], -0.16, sp_br[2]],
        [sp_r[0], -0.16, sp_r[2]],
        [sp_mr[0], -0.16, sp_mr[2]],
        [0.0, 1.0, 0.0],
    )
    mesh.add_oriented_quad(sp_bl, sp_ml, sp_mr, sp_br, [0.0, -1.0, 0.0])
    mesh.add_oriented_tri(sp_bl, sp_l, sp_ml, [0.0, -1.0, 0.0])
    mesh.add_oriented_tri(sp_br, sp_mr, sp_r, [0.0, -1.0, 0.0])

    # 3c. Recessed dark front lower intake grille backing
    add_center_quad(0.76, (-0.125, 2.09), (0.00, 2.09), [0.0, 0.0, 1.0])
    # Horizontal intake aero slat inside grille
    mesh.add_box([0.0, -0.065, 2.11], [1.46, 0.018, 0.04])

    # 3d. Clean carbon rocker sills strictly BETWEEN front and rear wheel arches (z=0.785 .. -0.660)
    for sgn in (-1.0, 1.0):
        mesh.add_box([sgn * 1.00, -0.20, 0.062], [0.16, 0.05, 1.44])
    # Recessed triangular F40/Testarossa side air intake scoop on rear door
    add_sym_tri(
        [1.126, -0.05, -0.65],
        [1.126, 0.24, -0.65],
        [1.112, 0.08, 0.02],
        [1.0, 0.0, 0.0],
    )

    # 3e. Recessed dark wheel-well arch tubs (inner vertical wall + curved arch roof strictly below paint)
    for (is_front_arch, cz, cy, rad, x_in, x_out, arch_list) in [
        (True, f_cz, f_cy, f_arch_r, f_well_in, 1.03, f_arch),
        (False, r_cz, r_cy, r_arch_r, r_well_in, 1.09, r_arch),
    ]:
        for i in range(n_arch):
            z0, ya0 = arch_list[i]
            z1, ya1 = arch_list[i + 1]
            if is_front_arch:
                ya_in0 = min(ya0, hood_y(z0) - 0.018)
                ya_in1 = min(ya1, hood_y(z1) - 0.018)
                ya_out0 = min(ya0, front_fender_crest_y(z0) - 0.048)
                ya_out1 = min(ya1, front_fender_crest_y(z1) - 0.048)
            else:
                ya_in0 = ya0 - 0.010
                ya_in1 = ya1 - 0.010
                ya_out0 = ya0 - 0.010
                ya_out1 = ya1 - 0.010
            # Curved wheel-well roof liner facing down toward tire
            add_sym_quad(
                [x_in, ya_in0, z0],
                [x_out, ya_out0, z0],
                [x_out, ya_out1, z1],
                [x_in, ya_in1, z1],
                [0.0, -1.0, 0.0],
            )
            # Inner vertical bulkhead wall at x_in sealing chassis interior
            add_sym_tri(
                [x_in, cy - 0.16, cz],
                [x_in, ya_in0, z0],
                [x_in, ya_in1, z1],
                [1.0, 0.0, 0.0],
            )

    # 3f. Dark interior cabin tub (prevents seeing through windshield/side glass)
    mesh.add_box([0.0, 0.22, 0.12], [1.26, 0.24, 1.24])
    # Twin seat headrest silhouettes
    mesh.add_box([-0.32, 0.40, -0.22], [0.24, 0.18, 0.12])
    mesh.add_box([0.32, 0.40, -0.22], [0.24, 0.18, 0.12])

    # 3g. Sloped Louvered Rear Engine Deck (between swept C-pillar buttresses)
    deck_zs = [-0.52, -0.88, -1.28, -1.66, -1.89]
    deck_ys = [0.535, 0.470, 0.405, 0.345, 0.325]
    deck_ws = [0.56, 0.60, 0.62, 0.62, 0.62]
    for i in range(len(deck_zs) - 1):
        add_sym_quad(
            [0.0, deck_ys[i], deck_zs[i]],
            [deck_ws[i], deck_ys[i], deck_zs[i]],
            [deck_ws[i + 1], deck_ys[i + 1], deck_zs[i + 1]],
            [0.0, deck_ys[i + 1], deck_zs[i + 1]],
            [0.0, 0.98, -0.20],
        )

    # 3h. Recessed Rear Taillight Grille Panel (matte black F40 mesh panel)
    add_center_quad(0.94, (0.00, -1.875), (0.285, -1.875), [0.0, 0.0, -1.0])
    # Center rear license plate recess box between inner circular taillights
    mesh.add_box([0.0, 0.135, -1.89], [0.38, 0.15, 0.02])

    # 3i. Multi-Fin Lower Rear Diffuser & Under-bumper Valance
    add_center_quad(0.96, (-0.21, -1.78), (-0.05, -1.91), [0.0, -0.35, -0.94])
    add_center_quad(0.96, (-0.21, -1.78), (-0.21, -1.92), [0.0, -1.0, 0.0])
    # 4 crisp vertical diffuser strakes
    for sx in (-0.72, -0.40, 0.40, 0.72):
        mesh.add_box([sx, -0.145, -1.86], [0.035, 0.14, 0.22])

    # 3j. Headlight pod recessed dark housings (flush on front nose fascia, clear of hood slope)
    for sgn in (-1.0, 1.0):
        mesh.add_box([sgn * 0.62, 0.018, 2.122], [0.28, 0.044, 0.022])

    # 3k. Dual Round Exhaust Outer Pipe Barrels (12-sided, carbon steel)
    for ex_x in (-0.19, 0.19):
        mesh.add_cylinder(
            [ex_x, -0.085, -1.82],
            [ex_x, -0.085, -1.97],
            0.072,
            0.072,
            segs=12,
            cap0=False,
            cap1=False,
        )

    # =========================================================================
    # 4. TWIN FRONT HEADLIGHTS (g headlight = 5.0, >= 24 verts) & AMBER FOGS (g foglight = 5.5)
    # =========================================================================
    mesh.set_group("headlight")
    for sgn in (-1.0, 1.0):
        # Slightly proud streamlined twin xenon lenses seated flush on front nose fascia
        mesh.add_box([sgn * 0.62, 0.018, 2.138], [0.24, 0.034, 0.022])

    mesh.set_group("foglight")
    for sgn in (-1.0, 1.0):
        # Lower classic 80s amber fog/turn markers inside bumper corners
        mesh.add_box([sgn * 0.56, -0.065, 2.13], [0.16, 0.032, 0.03])

    # =========================================================================
    # 5. QUAD CIRCULAR GLOWING RED TAILLIGHTS (g taillight = 6.0)
    # =========================================================================
    mesh.set_group("taillight")
    for tl_x in (-0.74, -0.48, 0.48, 0.74):
        mesh.add_cylinder(
            [tl_x, 0.145, -1.875],
            [tl_x, 0.145, -1.918],
            0.082,
            0.078,
            segs=12,
            cap0=False,
            cap1=True,
        )

    # =========================================================================
    # 6. DUAL NITROUS EXHAUST INNER FLAME CONES (g exhaust = 9.0)
    # =========================================================================
    mesh.set_group("exhaust")
    for ex_x in (-0.19, 0.19):
        mesh.add_cylinder(
            [ex_x, -0.085, -1.88],
            [ex_x, -0.085, -1.965],
            0.056,
            0.050,
            segs=12,
            cap0=False,
            cap1=True,
        )

    # =========================================================================
    # 7. WHEELS: CONTOURED TIRES, 3D DEEP-DISH 5-SPOKE RIMS & BRAKE ROTORS
    # =========================================================================
    def add_wheel(cx, cy, cz, radius, width):
        segs = 24
        hw = width * 0.5
        sgn = 1.0 if cx > 0.0 else -1.0
        r_rim = radius * 0.71
        r_shoulder = radius * 0.96
        x_in = cx - sgn * hw
        x_out = cx + sgn * hw
        x_lip_in = cx + sgn * (hw - 0.015)
        x_dish = cx + sgn * (hw - 0.062)
        x_inner_lip = cx - sgn * (hw - 0.015)

        # 7a. Closed Contoured Tire Profile (inner sidewall -> bevel -> flat tread -> bevel -> outer sidewall)
        mesh.set_group("tire")
        profile = [
            (x_inner_lip, r_rim),
            (x_in, radius * 0.85),
            (x_in + sgn * 0.022, r_shoulder),
            (x_in + sgn * 0.042, radius),
            (x_out - sgn * 0.042, radius),
            (x_out - sgn * 0.022, r_shoulder),
            (x_out, radius * 0.85),
            (x_lip_in, r_rim),
        ]
        rings = []
        for (px, pr) in profile:
            ring = []
            for i in range(segs):
                a = i * (2.0 * math.pi / segs)
                ring.append([px, cy + math.sin(a) * pr, cz + math.cos(a) * pr])
            rings.append(ring)
        # Loft tire rings with proper outward normal (away from axle line)
        for p_idx in range(len(rings) - 1):
            r0 = rings[p_idx]
            r1 = rings[p_idx + 1]
            for i in range(segs):
                inext = (i + 1) % segs
                p0, p1, p2, p3 = r0[i], r0[inext], r1[inext], r1[i]
                mid_y = (p0[1] + p2[1]) * 0.5
                mid_z = (p0[2] + p2[2]) * 0.5
                mid_x = (p0[0] + p2[0]) * 0.5
                if p_idx == 0:
                    out_d = [-sgn, 0.0, 0.0]
                elif p_idx == len(rings) - 2:
                    out_d = [sgn, 0.0, 0.0]
                else:
                    out_d = [0.0, mid_y - cy, mid_z - cz]
                mesh.add_oriented_quad(p0, p1, p2, p3, out_d)

        # 7b. Dark carbon brake rotor disc behind the 3D spokes + inner wheel barrel seal
        mesh.set_group("carbon")
        mesh.add_cylinder(
            [x_dish - sgn * 0.015, cy, cz],
            [x_inner_lip, cy, cz],
            r_rim * 0.96,
            r_rim * 0.96,
            segs=16,
            cap0=True,
            cap1=True,
        )

        # 7c. Deep-dish outer rim barrel, machined lip, hub cap & 5 extruded 3D spokes
        mesh.set_group("rim")
        # Deep-dish barrel wall from outer lip back to recessed dish plane
        barrel_profile = [
            (x_lip_in, r_rim),
            (x_lip_in, r_rim * 0.90),
            (x_dish, r_rim * 0.87),
        ]
        b_rings = []
        for (px, pr) in barrel_profile:
            ring = []
            for i in range(segs):
                a = i * (2.0 * math.pi / segs)
                ring.append([px, cy + math.sin(a) * pr, cz + math.cos(a) * pr])
            b_rings.append(ring)
        for p_idx in range(len(b_rings) - 1):
            r0 = b_rings[p_idx]
            r1 = b_rings[p_idx + 1]
            for i in range(segs):
                inext = (i + 1) % segs
                p0, p1, p2, p3 = r0[i], r0[inext], r1[inext], r1[i]
                mid_y = (p0[1] + p2[1]) * 0.5
                mid_z = (p0[2] + p2[2]) * 0.5
                # Lip face points outward along axle; inner dish barrel points inward toward hub
                out_d = [sgn, 0.0, 0.0] if p_idx == 0 else [0.0, -(mid_y - cy), -(mid_z - cz)]
                mesh.add_oriented_quad(p0, p1, p2, p3, out_d)

        # Central protruding hub cap
        r_hub = r_rim * 0.25
        mesh.add_cylinder(
            [x_dish, cy, cz],
            [x_dish + sgn * 0.042, cy, cz],
            r_hub,
            r_hub * 0.78,
            segs=10,
            cap0=False,
            cap1=True,
        )

        # 5 actual 3D extruded star spokes radiating from hub to barrel
        for sp in range(5):
            ang = sp * (2.0 * math.pi / 5.0)
            ca, sa = math.cos(ang), math.sin(ang)
            ty, tz = -sa, ca  # tangent in YZ wheel plane
            w_in = r_rim * 0.145
            w_out = r_rim * 0.105
            r_s0 = r_hub * 0.70
            r_s1 = r_rim * 0.91
            x_back = x_dish - sgn * 0.005
            x_front0 = x_dish + sgn * 0.036  # tapers slightly toward rim
            x_front1 = x_dish + sgn * 0.024

            # Build 8-corner tapered spoke prism
            pts = [
                [x_back, cy + sa * r_s0 - ty * w_in, cz + ca * r_s0 - tz * w_in],
                [x_back, cy + sa * r_s0 + ty * w_in, cz + ca * r_s0 + tz * w_in],
                [x_front0, cy + sa * r_s0 + ty * w_in * 0.85, cz + ca * r_s0 + tz * w_in * 0.85],
                [x_front0, cy + sa * r_s0 - ty * w_in * 0.85, cz + ca * r_s0 - tz * w_in * 0.85],
                [x_back, cy + sa * r_s1 - ty * w_out, cz + ca * r_s1 - tz * w_out],
                [x_back, cy + sa * r_s1 + ty * w_out, cz + ca * r_s1 + tz * w_out],
                [x_front1, cy + sa * r_s1 + ty * w_out * 0.85, cz + ca * r_s1 + tz * w_out * 0.85],
                [x_front1, cy + sa * r_s1 - ty * w_out * 0.85, cz + ca * r_s1 - tz * w_out * 0.85],
            ]
            mesh.add_box_corners(pts)

    add_wheel(-0.92, -0.06, 1.15, 0.315, 0.24)
    add_wheel(0.92, -0.06, 1.15, 0.315, 0.24)
    add_wheel(-0.94, -0.04, -1.05, 0.335, 0.30)
    add_wheel(0.94, -0.04, -1.05, 0.335, 0.30)

    return mesh


def generate_streetlamp():
    """
    Cobra-head highway streetlamp.
    Arm extends toward -X so placing at x=+11.4 with rot_y=0.0 overhangs the road at x≈+8.4.
    """
    mesh = ObjMesh("Cobra-Head Highway Streetlamp")
    mesh.set_group("mast")

    # Flanged 6-sided base plinth (y=0.0..0.48)
    mesh.add_cylinder([0.0, 0.0, 0.0], [0.0, 0.14, 0.0], 0.32, 0.28, segs=6, cap0=True, cap1=False)
    mesh.add_cylinder([0.0, 0.14, 0.0], [0.0, 0.48, 0.0], 0.26, 0.18, segs=6, cap0=False, cap1=False)

    # Tapered 6-sided vertical pole (y=0.48..6.85)
    mesh.add_cylinder([0.0, 0.48, 0.0], [0.0, 6.85, 0.0], 0.16, 0.105, segs=6, cap0=False, cap1=False)

    # Smooth 5-segment curved swan-neck arm arching from (0, 6.80) toward (-2.55, 8.20)
    arm_pts = [
        [0.0, 6.80, 0.0],
        [-0.20, 7.38, 0.0],
        [-0.72, 7.86, 0.0],
        [-1.42, 8.15, 0.0],
        [-2.05, 8.22, 0.0],
        [-2.58, 8.18, 0.0],
    ]
    arm_rads = [0.102, 0.095, 0.088, 0.082, 0.076, 0.072]
    mesh.add_tube_along_path(arm_pts, arm_rads, segs=6, cap_start=False, cap_end=False)

    # Sculpted tapered aerodynamic cobra-head cowl (x = -2.45..-3.58)
    # Rear socket ring -> wide mid housing -> tapered nose
    cowl_rings = [
        # rear (attached to arm)
        [
            [-2.42, 8.10, -0.14],
            [-2.42, 8.10, 0.14],
            [-2.42, 8.26, 0.11],
            [-2.42, 8.26, -0.11],
        ],
        # mid body
        [
            [-2.95, 8.05, -0.32],
            [-2.95, 8.05, 0.32],
            [-2.95, 8.25, 0.23],
            [-2.95, 8.25, -0.23],
        ],
        # nose tip
        [
            [-3.56, 8.04, -0.20],
            [-3.56, 8.04, 0.20],
            [-3.56, 8.17, 0.14],
            [-3.56, 8.17, -0.14],
        ],
    ]
    mesh.add_loft(cowl_rings, closed=True, cap_start=True, cap_end=True)

    # Recessed underside emissive diffuser lens ONLY (g lamp)
    mesh.set_group("lamp")
    mesh.add_oriented_quad(
        [-2.62, 8.032, -0.16],
        [-3.40, 8.028, -0.15],
        [-3.40, 8.028, 0.15],
        [-2.62, 8.032, 0.16],
        [0.0, -1.0, 0.0],
    )
    # Tiny side bevel glow rim so lens reads from low grazing angles
    mesh.add_box([-3.01, 8.038, 0.0], [0.76, 0.025, 0.30])

    return mesh


def generate_palm_tree():
    """
    Lightweight roadside palm tree:
    - Continuous curved tapered 6-sided trunk (7 rings) with flared root base & crownshaft.
    - 10 3D V-folded arching fronds in two staggered tiers (6 lower wider, 4 upper steeper).
    """
    mesh = ObjMesh("Roadside Palm Tree")

    # Curved tapered trunk
    mesh.set_group("trunk")
    trunk_pts = []
    trunk_rads = []
    heights = [0.0, 0.85, 2.0, 3.2, 4.4, 5.6, 6.6]
    radii = [0.27, 0.22, 0.195, 0.175, 0.158, 0.142, 0.125]
    for h, r in zip(heights, radii):
        t = h / 6.6
        x = math.sin(t * 1.15) * 0.58
        trunk_pts.append([x, h, 0.0])
        trunk_rads.append(r)

    mesh.add_tube_along_path(trunk_pts, trunk_rads, segs=6, cap_start=True, cap_end=True)

    crown_x, crown_y, crown_z = trunk_pts[-1]

    # 10 3D V-folded arching palm fronds (2 staggered tiers)
    mesh.set_group("frond")

    def add_frond(az, length, max_w, base_elev, tip_droop, v_drop):
        ca, sa = math.cos(az), math.sin(az)
        # radial unit & horizontal perpendicular unit
        rx, rz = ca, sa
        px, pz = -sa, ca

        # 4 longitudinal spine stations (s = 0..1)
        stations = [0.0, 0.28, 0.62, 1.0]
        spine = []
        lefts = []
        rights = []
        for s in stations:
            r_dist = s * length
            # Smooth upward arch then graceful droop
            y_spine = crown_y + base_elev * s - (base_elev + tip_droop) * (s ** 2.15)
            cx = crown_x + rx * r_dist
            cz = crown_z + rz * r_dist
            # Natural blade width envelope (wide at s≈0.35, tapered at base & tip)
            w = max_w * math.sin(s * math.pi) ** 0.72
            drop = v_drop * (0.25 + 0.75 * s) * (w / max(max_w, 1e-4))
            spine.append([cx, y_spine, cz])
            lefts.append([cx + px * w, y_spine - drop, cz + pz * w])
            rights.append([cx - px * w, y_spine - drop, cz - pz * w])

        # Left and right wing strips forming a true 3D V-trough (visible from EVERY angle!)
        for i in range(len(stations) - 1):
            if i == len(stations) - 2:
                # Taper cleanly to a pointed tip
                tip = spine[-1]
                mesh.add_oriented_tri(spine[i], lefts[i], tip, [0.0, 1.0, 0.0])
                mesh.add_oriented_tri(spine[i], tip, rights[i], [0.0, 1.0, 0.0])
            else:
                mesh.add_oriented_quad(
                    spine[i], lefts[i], lefts[i + 1], spine[i + 1], [0.0, 1.0, 0.0]
                )
                mesh.add_oriented_quad(
                    spine[i], spine[i + 1], rights[i + 1], rights[i], [0.0, 1.0, 0.0]
                )

    # Lower wider tier (6 fronds)
    for i in range(6):
        az = i * (2.0 * math.pi / 6.0) + 0.12
        add_frond(az, length=3.85, max_w=0.68, base_elev=1.65, tip_droop=1.35, v_drop=0.34)

    # Upper steeper tier (4 fronds offset in azimuth)
    for i in range(4):
        az = i * (2.0 * math.pi / 4.0) + 0.55
        add_frond(az, length=2.95, max_w=0.56, base_elev=2.35, tip_droop=0.45, v_drop=0.28)

    return mesh


def generate_skyscraper_artdeco():
    """Refined Art-Deco setback tower with vertical corner buttresses, beveled crown & spire."""
    mesh = ObjMesh("Art-Deco Cyberpunk Skyscraper")
    mesh.set_group("tower")

    # 3 stepped main tiers
    mesh.add_box([0.0, 22.0, 0.0], [18.0, 44.0, 18.0])
    mesh.add_box([0.0, 52.0, 0.0], [13.6, 16.0, 13.6])
    mesh.add_box([0.0, 65.5, 0.0], [9.2, 11.0, 9.2])

    # Vertical Art-Deco corner fins on lower tier for rich silhouette
    for sx in (-8.4, 8.4):
        for sz in (-8.4, 8.4):
            mesh.add_box([sx, 24.5, sz], [2.4, 49.0, 2.4])

    # Tapered beveled crown cap (71..78)
    crown_bot = [
        [-4.6, 71.0, -4.6],
        [4.6, 71.0, -4.6],
        [4.6, 71.0, 4.6],
        [-4.6, 71.0, 4.6],
    ]
    crown_top = [
        [-2.0, 78.0, -2.0],
        [2.0, 78.0, -2.0],
        [2.0, 78.0, 2.0],
        [-2.0, 78.0, 2.0],
    ]
    mesh.add_loft([crown_bot, crown_top], closed=True, cap_start=False, cap_end=True)

    # Rooftop aviation beacon spire
    mesh.set_group("spire")
    mesh.add_cylinder([0.0, 78.0, 0.0], [0.0, 92.0, 0.0], 0.45, 0.16, segs=4, cap0=False, cap1=True)

    return mesh


def generate_skyscraper_wedge():
    """Cyberpunk slanted-crown monolith with attached side wing and offset beacon mast."""
    mesh = ObjMesh("Cyberpunk Wedge Skyscraper")
    mesh.set_group("tower")

    # Main monolith with dramatic diagonal sliced roof
    pts = [
        [-8.5, 0.0, -7.5],
        [8.5, 0.0, -7.5],
        [8.5, 0.0, 7.5],
        [-8.5, 0.0, 7.5],
        [-8.0, 62.0, -7.0],
        [8.0, 82.0, -7.0],
        [8.0, 82.0, 7.0],
        [-8.0, 62.0, 7.0],
    ]
    # Use loft for cleanly oriented quad rings (bottom -> slanted top)
    mesh.add_loft([pts[:4], pts[4:]], closed=True, cap_start=True, cap_end=True)

    # Attached lower stepped side wing
    mesh.add_box([-10.5, 22.0, 0.0], [6.5, 44.0, 12.0])
    # Rooftop HVAC/mechanical penthouse box on lower terrace
    mesh.add_box([-10.5, 46.5, 0.0], [4.0, 5.0, 7.0])

    # Tall offset communication mast
    mesh.set_group("spire")
    mesh.add_cylinder([5.2, 78.0, -3.5], [5.2, 96.0, -3.5], 0.42, 0.14, segs=4, cap0=False, cap1=True)

    return mesh


def generate_skyscraper_twin():
    """Twin asymmetric towers joined by an elevated skybridge with dual spires."""
    mesh = ObjMesh("Twin Skybridge Skyscraper")
    mesh.set_group("tower")

    # Left taller tower
    mesh.add_box([-6.8, 34.0, 0.0], [9.2, 68.0, 13.0])
    mesh.add_box([-6.8, 71.0, 0.0], [6.8, 6.0, 9.6])

    # Right slightly shorter tower
    mesh.add_box([6.8, 28.0, 0.0], [9.2, 56.0, 13.0])
    mesh.add_box([6.8, 59.0, 0.0], [6.8, 6.0, 9.6])

    # Elevated skybridge connecting towers (y=42..47)
    mesh.add_box([0.0, 44.5, 0.0], [5.2, 5.0, 6.8])

    # Dual rooftop beacon spires
    mesh.set_group("spire")
    mesh.add_cylinder([-6.8, 74.0, 0.0], [-6.8, 88.0, 0.0], 0.36, 0.14, segs=4, cap0=False, cap1=True)
    mesh.add_cylinder([6.8, 62.0, 0.0], [6.8, 74.0, 0.0], 0.36, 0.14, segs=4, cap0=False, cap1=True)

    return mesh


if __name__ == "__main__":
    out_dir = os.path.join(os.path.dirname(__file__), "..", "src", "assets", "models")
    os.makedirs(out_dir, exist_ok=True)

    generate_supercar().export_obj(os.path.join(out_dir, "supercar_f40.obj"), crease_deg=38.0)
    generate_streetlamp().export_obj(os.path.join(out_dir, "streetlamp.obj"), crease_deg=42.0)
    generate_palm_tree().export_obj(os.path.join(out_dir, "palm_tree.obj"), crease_deg=45.0)
    generate_skyscraper_artdeco().export_obj(os.path.join(out_dir, "skyscraper.obj"), crease_deg=25.0)
    generate_skyscraper_wedge().export_obj(os.path.join(out_dir, "skyscraper_wedge.obj"), crease_deg=25.0)
    generate_skyscraper_twin().export_obj(os.path.join(out_dir, "skyscraper_twin.obj"), crease_deg=25.0)
    print("All 3D .OBJ models successfully generated!")
