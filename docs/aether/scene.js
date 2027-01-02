import * as T from './vendor/three.module.min.js'

const TAU = Math.PI * 2
const pearl = 0xeeeaff,
  ink = 0x223061,
  glass = 0x4561a7
const cyan = '#75fdff',
  pink = '#ff84ca',
  amber = '#ffe89f'
const zero = new T.Vector3()
const at = (x = 0, y = 0, z = 0) => new T.Vector3(x, y, z)
export const toWorld = ({ x, y }) => at((x - 768) / 14, 0, (y - 430) / 8)
export const toMap = (v) => ({ x: 768 + 14 * v.x, y: 430 + 8 * v.z })
import { atmosphere, seeded, avenue, facade, foliage, glow } from './materials.js'
const random = seeded(37)
// Shared mesh library. Static scenery is batched per geometry + material.
class Forms {
  constructor() {
    this.geometries = new Map()
    this.paint = new Map()
  }
  geometry(key, create) {
    if (!this.geometries.has(key)) this.geometries.set(key, create())
    return this.geometries.get(key)
  }
  material(color) {
    if (color.isMaterial) return color
    if (!this.paint.has(color)) {
      const material =
        typeof color === 'string'
          ? new T.MeshBasicMaterial({ color })
          : new T.MeshStandardMaterial({ color, metalness: 0.24, roughness: 0.48 })
      this.paint.set(color, material)
    }
    return this.paint.get(color)
  }
  group(parent, x = 0, y = 0, z = 0) {
    const group = new T.Group()
    group.position.set(x, y, z)
    parent.add(group)
    return group
  }
  mesh(g, geometry, color, x, y, z, w, h, d) {
    const obj = new T.Mesh(geometry, this.material(color))
    obj.position.set(x, y, z)
    obj.scale.set(w, h, d)
    g.add(obj)
    return obj
  }
  box(g, c, x, y, z, w, h, d) {
    return this.mesh(
      g,
      this.geometry('cube', () => new T.BoxGeometry()),
      c,
      x,
      y,
      z,
      w,
      h,
      d,
    )
  }
  ball(g, c, x, y, z, w, h = w, d = w) {
    return this.mesh(
      g,
      this.geometry('ball', () => new T.SphereGeometry(1, 24, 16)),
      c,
      x,
      y,
      z,
      w,
      h,
      d,
    )
  }
  rock(g, c, x, y, z, w, h, d) {
    return this.mesh(
      g,
      this.geometry('rock', () => new T.DodecahedronGeometry(1, 0)),
      c,
      x,
      y,
      z,
      w,
      h,
      d,
    )
  }
  // Sweep an elliptical section along a sculpted profile. Geometry is shared
  // by every instance of the same profile, including its normal and UV data.
  loft(g, key, color, rows, segments = 24) {
    const geo = this.geometry(key, () => {
      const positions = [],
        indices = [],
        uv = []
      for (let j = 0; j < rows.length; j++) {
        const [y, rx, rz, x = 0, z = 0, twist = 0] = rows[j]
        for (let i = 0; i <= segments; i++) {
          const a = (TAU * i) / segments
          const u = Math.sin(a) * rx,
            v = Math.cos(a) * rz
          positions.push(
            x + u * Math.cos(twist) + v * Math.sin(twist),
            y,
            z + v * Math.cos(twist) - u * Math.sin(twist),
          )
          uv.push(i / segments, (y - rows[0][0]) / (rows.at(-1)[0] - rows[0][0]))
          if (i && j) {
            const k = j * (segments + 1) + i
            indices.push(k - segments - 2, k - segments - 1, k, k - segments - 2, k, k - 1)
          }
        }
      }
      const mesh = new T.BufferGeometry()
      mesh.setAttribute('position', new T.Float32BufferAttribute(positions, 3))
      mesh.setAttribute('uv', new T.Float32BufferAttribute(uv, 2))
      mesh.setIndex(indices)
      mesh.computeVertexNormals()
      return mesh
    })
    return this.mesh(g, geo, color, 0, 0, 0, 1, 1, 1)
  }
  curve(g, key, color, radius, points) {
    const path = this.geometry(
      key,
      () =>
        new T.TubeGeometry(
          new T.CatmullRomCurve3(points.map((p) => at(...p))),
          24,
          radius,
          7,
          false,
        ),
    )
    return this.mesh(g, path, color, 0, 0, 0, 1, 1, 1)
  }
  flare(g, x, y, z, size, tint = amber) {
    this.glowMap ??= glow()
    this.halos ??= new Map()
    if (!this.halos.has(tint))
      this.halos.set(
        tint,
        new T.SpriteMaterial({
          map: this.glowMap,
          color: tint,
          depthWrite: false,
          transparent: true,
          blending: T.AdditiveBlending,
        }),
      )
    const sprite = new T.Sprite(this.halos.get(tint))
    sprite.position.set(x, y, z)
    sprite.scale.setScalar(size)
    g.add(sprite)
    return sprite
  }
  gem(g, c, x, y, z, r, h) {
    return this.mesh(
      g,
      this.geometry('crystal', () => new T.OctahedronGeometry()),
      c,
      x,
      y,
      z,
      r,
      h,
      r,
    )
  }

  batch(root) {
    root.updateWorldMatrix(true, true)
    const inverse = root.matrixWorld.clone().invert(),
      batches = new Map()
    root.traverse((obj) => {
      if (!obj.isMesh) return
      const key =
        obj.geometry.id + ':' + obj.material.id + ':' + (obj.matrixWorld.determinant() < 0)
      if (!batches.has(key)) batches.set(key, [])
      batches.get(key).push(obj)
    })
    root.clear()
    for (const group of batches.values()) {
      const first = group[0]
      const batch = new T.InstancedMesh(first.geometry, first.material, group.length)
      // Three.js instances require positive determinants. Mirror the batch
      // once, then cancel the reflection within each local instance matrix.
      if (first.matrixWorld.determinant() < 0) batch.scale.x = -1
      const parentInverse = new T.Matrix4().makeScale(batch.scale.x, 1, 1).multiply(inverse)
      group.forEach((obj, i) =>
        batch.setMatrixAt(i, new T.Matrix4().multiplyMatrices(parentInverse, obj.matrixWorld)),
      )
      batch.receiveShadow = true
      batch.castShadow =
        !first.material.isMeshBasicMaterial &&
        first.material !== this.floor &&
        first.geometry.type !== 'DodecahedronGeometry'
      batch.computeBoundingSphere()
      root.add(batch)
    }
  }
}

class City extends Forms {
  constructor(scene, sites) {
    super()
    this.scene = scene
    this.fixed = this.group(scene)
    this.floor = avenue()
    this.blockers = []
    this.pads = sites.map((s) => ({ site: s, center: toWorld(s), root: this.group(scene) }))
    this.sky()
    this.island(zero, 19)
    this.citadel()
    for (const p of this.pads) {
      this.bridge(p.center)
      this.island(p.center, 10.7)
      p.root.position.copy(p.center)
    }
    this.batch(this.fixed)
    this.guide = this.group(scene)
    for (let i = 0; i < 22; i++) this.flare(this.guide, 0, 0, 0, 1.55, i % 2 ? cyan : amber)
    this.aurora = this.ribbons()
    this.showers = [cyan, '#ffabd7', amber, pink].map((color, id) => {
      const cloud = this.dust(460, 5, 4, 0.29, color)
      cloud.visible = false
      return cloud
    })
  }
  sky() {
    const scene = this.scene
    scene.fog = new T.FogExp2(0xf0bdca, 0.0145)
    this.dome = new T.Mesh(new T.SphereGeometry(340, 32, 16), atmosphere())
    this.dome.renderOrder = -4
    scene.add(this.dome)
    this.hemi = new T.HemisphereLight(0xcceaff, 0xdcaac7, 1.38)
    this.sun = new T.DirectionalLight(0xffddb3, 2.5)
    this.sun.position.set(-36, 37, -27)
    this.sun.castShadow = true
    Object.assign(this.sun.shadow.camera, {
      left: -26,
      right: 26,
      bottom: -26,
      top: 26,
      near: 1,
      far: 112,
    })
    this.sun.shadow.mapSize.set(2048, 2048)
    this.sun.shadow.normalBias = 0.038
    this.sun.shadow.bias = -0.00017
    this.sun.shadow.radius = 3
    const rim = new T.DirectionalLight(0x8dcfff, 1.35)
    rim.position.set(16, 7, 9)
    scene.add(this.hemi, this.sun, rim)
    this.windows = facade()
    this.leaves = [foliage(false), foliage(true)]
    this.stars = this.dust(1650, 215, 150, 0.93, 0xfff5ef)
    this.sparks = this.dust(300, 25, 14, 0.18, 0xffed92)
    for (let i = 0; i < 104; i++) {
      const a = i * 2.399,
        r = 63 + random() * 62
      const h = 10 + random() ** 2 * 33
      const tower = this.group(this.fixed, r * Math.cos(a), -11, r * Math.sin(a))
      tower.rotation.y = a
      tower.scale.set(1 + random() * 3.5, h, 1 + random() * 2.8)
      this.loft(
        tower,
        'remote',
        this.windows,
        [
          [0, 1.5, 1],
          [0.35, 1, 0.85],
          [0.7, 0.72, 0.77, 0.2],
          [0.87, 0.53, 0.45, 0.31],
          [1, 0.02, 0.02, 0.77],
        ],
        10,
      )
      this.loft(
        tower,
        'spire',
        pearl,
        [
          [0, 0.45, 0.6, -1],
          [0.46, 0.28, 0.38, -0.82],
          [0.79, 0.12, 0.24, -0.5],
          [1, 0.01, 0.01, 0.77],
        ],
        8,
      )
      this.gem(tower, amber, 0.77, 1, 0, 0.055, 0.018)
    }
    for (let i = 0; i < 46; i++) {
      const a = i * 2.4,
        r = 40 + random() * 75,
        y = -11 + random() * 26
      const g = this.group(this.fixed, r * Math.sin(a), y, r * Math.cos(a))
      const s = 0.45 + random() ** 3 * 3
      g.scale.set(s, s, s)
      this.cliff(g, 1.5)
      this.gem(g, cyan, 0, 1, 0, 0.3, 1.6)
    }
  }
  dust(count, r, height, size, color) {
    const points = []
    for (let i = 0; i < count; i++) {
      const a = random() * TAU,
        d = r * (0.18 + 0.82 * random())
      points.push(d * Math.cos(a), random() * height, d * Math.sin(a))
    }
    const geo = new T.BufferGeometry()
    geo.setAttribute('position', new T.Float32BufferAttribute(points, 3))
    const cloud = new T.Points(
      geo,
      new T.PointsMaterial({
        color,
        map: (this.glowMap ??= glow()),
        transparent: true,
        depthWrite: false,
        blending: T.AdditiveBlending,
        size,
        fog: false,
      }),
    )
    this.scene.add(cloud)
    return cloud
  }
  cliff(g, r) {
    for (let j = 0; j < 13; j++) {
      const a = j * 2.4,
        d = r * (0.3 + 0.62 * random()),
        h = (1.2 - d / r) * r + random() * r * 0.4
      const rock = this.rock(
        g,
        j % 3 ? 0x2e426a : 0x636499,
        d * Math.sin(a),
        -h * 1.015 - 0.25,
        d * Math.cos(a),
        r * 0.26,
        h,
        r * 0.27,
      )
      rock.rotation.y = a
    }
  }
  island(center, r) {
    const g = this.group(this.fixed, center.x, 0, center.z)
    this.cliff(g, r)
    // Irregular stone shoreline. The inner radius encloses the full walkable area.
    const rim = new T.Shape()
    for (let i = 0; i < 96; i++) {
      const a = (TAU * i) / 96
      const d = r + 0.67 * Math.sin(a * 5) + 0.36 * Math.sin(a * 9 + 0.3) + random() * 0.39
      const x = d * Math.sin(a),
        z = d * Math.cos(a)
      if (i === 0) rim.moveTo(x, z)
      else rim.lineTo(x, z)
    }
    rim.closePath()
    const top = new T.ShapeGeometry(rim)
    const pos = top.attributes.position
    for (let i = 0; i < pos.count; i++)
      top.attributes.uv.setXY(i, 0.5 + pos.getX(i) / (2 * r + 3), 0.5 + pos.getY(i) / (2 * r + 3))
    const ground = this.mesh(g, top, this.floor, 0, 0, 0, 1, 1, 1)
    ground.rotation.x = -Math.PI / 2
    const side = new T.ExtrudeGeometry(rim, {
      depth: 1.34,
      bevelThickness: 0.12,
      bevelSize: 0.16,
      bevelSegments: 3,
    })
    this.mesh(g, side, 0x224065, 0, -1.51, 0, 1, 1, 1).rotation.x = -Math.PI / 2
    const border = new T.CatmullRomCurve3(
      rim
        .getPoints()
        .slice(0, -1)
        .map((p) => at(p.x, -0.33, -p.y)),
      true,
    )
    this.mesh(g, new T.TubeGeometry(border, 144, 0.055, 6, true), cyan, 0, 0, 0, 1.012, 1, 1.012)
    const n = r === 19 ? 26 : 14
    for (let i = 0; i < n; i++) {
      const a = (i * TAU) / n,
        dx = Math.sin(a) * (r - 1),
        dz = Math.cos(a) * (r - 1)
      const v = at(dx + center.x, 0, dz + center.z)
      if (this.onBridge(v, 4.25) || (r === 19 && Math.abs(dx) < 3)) continue
      const bed = this.group(g, dx, 0, dz)
      bed.rotation.y = a
      this.garden(bed, 2.5)
      if (i % 3 === 0) {
        this.tree(bed, i % 2 === 0)
        this.blockers.push({ x: v.x, z: v.z, r: 1.53 })
      } else if (i % 2) this.lantern(bed)
    }
  }
  garden(g, w) {
    const soil = this.ball(g, 0x1c5560, 0, -0.22, 0, w, 0.53, 1.28)
    soil.rotation.y = 0.11
    for (let i = 0; i < 85; i++) {
      const x = w * (random() * 2 - 1),
        z = (random() * 2 - 1) * Math.sqrt(1 - (x / w) ** 2)
      const h = 0.25 + random() * 0.66
      const leaf = this.loft(
        g,
        'grass',
        [0x126364, 0x208780, 0x51c699, 0x68b1ba][i % 4],
        [
          [0, 0.08, 0.03],
          [0.4, 0.11, 0.025, 0.08],
          [1, 0.004, 0.003, 0.46],
        ],
        4,
      )
      leaf.position.set(x, 0.05, z)
      leaf.rotation.y = i * 2.4
      leaf.scale.y = h
      if (i % 6 === 0) this.gem(g, i % 12 ? amber : '#ffb7cb', x, h * 0.81, z, 0.073, 0.116)
    }
  }
  tree(g, blush) {
    const trunk = 0x503954
    this.loft(
      g,
      'trunk',
      trunk,
      [
        [0, 0.7, 0.59],
        [0.45, 0.39, 0.34, -0.14],
        [1.8, 0.23, 0.26, 0.24],
        [2.8, 0.17, 0.17, 0.1],
        [4.35, 0.04, 0.06, -0.33],
      ],
      10,
    )
    const leafy = this.geometry('leaves', () => new T.PlaneGeometry())
    for (let i = 0; i < 8; i++) {
      const limb = this.group(g, 0, i * 0.29, 0)
      limb.rotation.y = i * 2.4
      const size = 1.32 - i * 0.115
      limb.scale.set(size, 1, size)
      this.loft(
        limb,
        'bough',
        trunk,
        [
          [1.2, 0.17, 0.17],
          [2.14, 0.13, 0.11, 0.67],
          [2.45, 0.097, 0.08, 1.42],
          [3.35, 0.03, 0.03, 1.94],
        ],
        7,
      )
      for (let j = 0; j < 16; j++) {
        const a = j * 2.4,
          r = Math.sqrt(random()) * 1.25
        const tuft = this.mesh(
          limb,
          leafy,
          this.leaves[+blush],
          1.76 + Math.sin(a) * r,
          3.02 + random() * 0.91 - 0.22 * r,
          Math.cos(a) * r,
          1.92,
          1.68,
          1,
        )
        tuft.rotation.set(-random() * 1.4, random() * TAU, random() - 0.5)
      }
      if (i % 3 === 1) {
        this.curve(limb, 'chain', 0xcda862, 0.012, [
          [1.68, 2.9, 0],
          [1.68, 1.8, 0],
        ])
        this.gem(limb, amber, 1.68, 1.72, 0, 0.078, 0.18)
      }
    }
  }
  lantern(g) {
    this.loft(
      g,
      'lamp',
      ink,
      [
        [0, 0.27, 0.24],
        [0.22, 0.19, 0.17],
        [1.31, 0.074, 0.063],
        [1.65, 0.18, 0.16],
      ],
      8,
    )
    this.gem(g, amber, 0, 1.87, 0, 0.16, 0.48)
  }
  bridge(center) {
    const angle = Math.atan2(center.x, center.z),
      d = center.length()
    const g = this.group(this.fixed)
    g.rotation.y = angle
    const mid = (19 + d - 10.7) / 2,
      len = d - 26.5
    const deck = this.group(g, 0, 0, mid)
    this.box(deck, ink, 0, -0.45, 0, 6.25, 0.85, len)
    this.box(deck, 0x587696, 0, -0.02, 0, 5.95, 0.11, len)
    for (const side of [-1, 1]) {
      const rail = this.group(deck, side * 2.93, 0, 0)
      rail.rotation.y = side === 1 ? 0 : Math.PI

      this.curve(rail, 'suspension' + len, pearl, 0.082, [
        [0.22, -0.4, -0.51 * len],
        [0.27, 2, -0.35 * len],
        [0.18, 1.23, 0],
        [0.27, 2, 0.35 * len],
        [0.22, -0.4, 0.51 * len],
      ])
      this.curve(rail, 'handrail' + len, amber, 0.032, [
        [0, 0.84, -0.5 * len],
        [0, 0.84, 0],
        [0, 0.84, 0.5 * len],
      ])
      this.box(deck, cyan, side * 2.49, 0.041, 0, 0.09, 0.012, len)
      for (let i = -4; i <= 4; i++) {
        const post = this.group(deck, side * 2.95, 0, (i * len) / 10)
        this.lantern(post)
        post.scale.setScalar(i % 3 === 0 ? 1 : 0.53)
      }
    }
    for (let i = 0; i < len; i += 1.8)
      this.box(deck, 0x8dbbd2, 0, 0.039, -len / 2 + i, 5.9, 0.009, 0.04)
  }

  // Ribbed glass sails and winding buttresses use the same cross-sections
  // on the town hall, the four outposts and the distant skyline.
  sail(g, accent) {
    this.loft(g, 'sail', this.windows, [
      [0, 2.09, 1.8],
      [2, 1.85, 1.52, 0.32],
      [5, 1.53, 1.31, 0.21],
      [8, 1.36, 0.98, -0.58],
      [11, 0.81, 0.71, -0.92],
      [13, 0.5, 0.39, -0.64],
      [16, 0.01, 0.01, 0.6],
    ])
    this.loft(
      g,
      'fin',
      pearl,
      [
        [0, 0.87, 1.54, -1.62],
        [1.5, 0.4, 1.08, -1.55],
        [5, 0.23, 0.81, -1.32],
        [8, 0.28, 0.68, -1.83],
        [11, 0.18, 0.47, -1.79],
        [13, 0.095, 0.35, -1.12],
        [16, 0.01, 0.02, 0.6],
      ],
      12,
    )
    this.curve(g, 'finEdge', accent, 0.056, [
      [-2.47, 0, 0],
      [-1.9, 1.6, 0.14],
      [-1.55, 5, 0.16],
      [-2.11, 8, 0.11],
      [-1.97, 11, 0.14],
      [-1.21, 13, 0],
      [0.6, 16, 0],
    ])
    this.curve(g, 'spine', 0xebca86, 0.12, [
      [1, 0, 1.89],
      [1.56, 3, 1.17],
      [0.55, 7, 1.22],
      [-1, 10, 0.93],
      [-1.1, 13, 0.21],
      [0.6, 16, 0],
    ])
    this.curve(g, 'rib', pearl, 0.16, [
      [2.3, 0, 0.14],
      [1.92, 4, 0.66],
      [0.78, 8, 0.32],
      [-0.15, 11, 0.23],
      [0.6, 16, 0],
    ])
    this.gem(g, accent, 0.6, 16, 0, 0.073, 0.56)
  }
  citadel() {
    const g = this.group(this.fixed, 0, 0, -16)
    for (const i of [-1, 1]) {
      for (const [x, z, h] of [
        [2.65, -3, 1.03],
        [5.18, -1, 0.73],
        [7.4, 0.7, 0.51],
        [9.72, 1, 0.36],
      ]) {
        const sail = this.group(g, x * i, -0.25, z)
        sail.scale.set(i * Math.sqrt(h), h, 1)
        this.sail(sail, i < 0 ? amber : cyan)
        this.blockers.push({ x: i * x, z: -16 + z, r: 1 + 1.45 * h })
      }
      const side = this.group(g)
      side.scale.x = i
      for (let k = 0; k < 3; k++) {
        const arch = this.group(side, 0, 0, 4.4 - k * 1.1)
        arch.scale.set(1 + k * 0.28, 1 + k * 0.03, 1)
        this.loft(
          arch,
          'portal',
          pearl,
          [
            [0, 0.98, 1.11, 3.8],
            [0.6, 0.69, 0.95, 3.53],
            [2, 0.39, 0.76, 3.33],
            [4, 0.4, 0.81, 2.98],
            [6, 0.31, 0.8, 1.8],
            [8, 0.24, 0.54, 0.56],
            [10, 0.06, 0.11, 0],
          ],
          14,
        )
        this.curve(arch, 'sill', 0xf3bd71, 0.121, [
          [3.64, 0, 1.11],
          [3.38, 2, 0.8],
          [2.98, 4, 0.84],
          [1.8, 6, 0.81],
          [0.56, 8, 0.54],
          [0, 10, 0.11],
        ])
        this.curve(arch, 'trim', amber, 0.047, [
          [2.9, 0, 0.67],
          [2.92, 2, 0.24],
          [2.53, 4, 0.31],
          [1.44, 6, 0.22],
          [0.31, 8, 0.2],
          [0, 10, 0.11],
        ])
      }
      const flank = this.group(side, 7.66, 0, 7)
      this.garden(flank, 3)
      this.tree(flank, true)
      this.blockers.push({ x: i * 7.66, z: -9, r: 1.75 })
      for (const [x, z] of [
        [5.5, 7],
        [4, 8.45],
        [3.3, 9.75],
      ]) {
        this.lantern(this.group(side, x, 0, z))
      }
      for (const [x, z, w] of [
        [6, 14, 2.3],
        [14.7, 20, 3.3],
        [8.92, 28, 2.96],
      ]) {
        const garden = this.group(side, x, 0, z)
        garden.rotation.y = x * 0.66
        this.garden(garden, w)
        if (z !== 14) {
          const tree = this.group(garden, 0.75, 0, 0)
          tree.scale.setScalar(z === 28 ? 0.9 : 0.71)
          this.tree(tree, z === 28)
          this.blockers.push({ x: i * x, z: z - 16, r: 1.53 })
        }
      }
    }
    this.loft(g, 'nave', this.windows, [
      [0, 6.3, 4],
      [1, 5.3, 4],
      [4, 3.6, 3.4],
      [8, 1.5, 2.2],
      [13, 0.03, 0.01],
    ])
    this.blockers.push({ x: 0, z: -16, r: 6.3 })
    this.crystal = this.group(this.scene, 0, 4.8, -10.54)
    this.gem(this.crystal, cyan, 0, 0, 0, 0.58, 1.48)
    for (let i = 0; i < 4; i++) {
      const ray = this.group(this.crystal)
      ray.rotation.y = (i * TAU) / 4
      this.gem(ray, amber, 0.86, 0, 0, 0.078, 0.55)
    }
    this.flare(this.crystal, 0, 0, 0.2, 4, cyan)
    this.loft(
      g,
      'console',
      glass,
      [
        [0, 1.74, 0.82, 0, 6.4],
        [0.14, 1.77, 0.86, 0, 6.4],
        [0.52, 1.19, 0.5, 0, 6.4],
        [1.14, 1.66, 0.72, 0, 6.4],
        [1.2, 1.74, 0.71, 0, 6.4],
      ],
      8,
    )
    this.loft(
      g,
      'consoleRim',
      cyan,
      [
        [1.19, 1.75, 0.71, 0, 6.4],
        [1.25, 1.75, 0.71, 0, 6.4],
        [1.27, 0, 0, 0, 6.4],
      ],
      8,
    )
    this.blockers.push({ x: 0, z: -9.6, r: 1.62 })
    this.terminal = at(0, 0, -9.6)
  }

  onBridge(v, width = 2.57) {
    return this.pads.some(({ center: c }) => {
      const d = c.length(),
        along = v.dot(c) / d
      return along > 0 && along < d && Math.abs(v.x * c.z - v.z * c.x) / d < width
    })
  }
  // Project the illustrated map's curved travel routes onto the straight
  // skybridges, stopping just outside the destination construction pad.
  routePoint(person) {
    const v = toWorld(person)
    if (this.allowed(v)) return v
    if (v.length() < 17.55) return zero.clone()
    let best = zero,
      distance = Infinity
    for (const { center } of this.pads) {
      const span = center.length()
      const t = T.MathUtils.clamp(v.dot(center) / (span * span), 0, 1 - 7 / span)
      const candidate = center.clone().multiplyScalar(t)
      const d = candidate.distanceToSquared(v)
      if (d < distance) {
        best = candidate
        distance = d
      }
    }
    return best
  }
  // Sweep the camera arm against the same obstacles used for walking.
  cameraReach(origin, dir, length) {
    const limit = (x, z, r) => {
      const dx = x - origin.x,
        dz = z - origin.z
      const along = dx * dir.x + dz * dir.z
      if (along <= 0) return
      const hit = r * r - (dx * dir.z - dz * dir.x) ** 2
      if (hit > 0) length = Math.min(length, Math.max(0.1, along - Math.sqrt(hit)))
    }
    for (const b of this.blockers) limit(b.x, b.z, b.r + 0.54)
    for (const p of this.pads) if (p.site.job) limit(p.center.x, p.center.z, 5.7)
    return length
  }
  allowed(v) {
    if (this.blockers.some((b) => Math.hypot(v.x - b.x, v.z - b.z) < b.r)) return false
    for (const p of this.pads) {
      const d = p.center.distanceTo(v)
      if (d < 5.7 && p.site.job) return false
      if (d < 9.7) return true
    }
    return v.length() < 17.55 || this.onBridge(v)
  }

  // A circuit lights two translucent curtains over the skyline. Both strips
  // share their own fixed geometry and move as one slow wave.
  ribbons() {
    // Give each curtain a continuous angle and height. Both layers share
    // a single draw call, with no geometry updates during animation.
    const positions = [], coordinates = [], indices = []
    const segments = 192
    for (const side of [1, -1]) {
      for (let i = 0; i <= segments; i++) {
        const a = (i / segments) * TAU
        const radius = 70 + 7 * Math.sin(5 * a + side)
        const x = Math.cos(a) * radius, z = Math.sin(a) * radius
        const base = positions.length / 3
        const y = 15 + 3.5 * Math.sin(4 * a + side) + side * 2.5
        positions.push(x, y, z, x * 1.1, y + 18 + 4 * Math.cos(8 * a), z * 1.1)
        coordinates.push(a, 0, side, a, 1, side)
        if (i) indices.push(base - 2, base - 1, base, base - 1, base + 1, base)
      }
    }
    const geometry = new T.BufferGeometry()
    geometry.setAttribute('position', new T.Float32BufferAttribute(positions, 3))
    geometry.setAttribute('ribbon', new T.Float32BufferAttribute(coordinates, 3))
    geometry.setIndex(indices)
    const curtain = new T.Mesh(geometry, new T.ShaderMaterial({
      uniforms: { time: { value: 0 }, charge: { value: 0 } },
      transparent: true,
      depthWrite: false,
      blending: T.AdditiveBlending,
      side: T.DoubleSide,
      vertexShader: `
        attribute vec3 ribbon;
        uniform float time;
        varying vec3 coord;
        void main() {
          coord = ribbon;
          vec3 point = position;
          float phase = ribbon.x * 7.0 + ribbon.z * time * 0.12;
          point.y += sin(phase) + 0.6 * sin(phase * 3.0 - time * 0.4);
          gl_Position = projectionMatrix * modelViewMatrix * vec4(point, 1.0);
        }`,
      fragmentShader: `
        varying vec3 coord;
        uniform float time, charge;
        void main() {
          float h = coord.y;
          float a = coord.x + coord.z * 0.012 * time + 0.025 * h;
          float fold = sin(a * 11.0 + time * 0.17) + 0.48 * sin(a * 29.0);
          float veil = 0.5 + 0.5 * sin(a * 105.0 + 4.0 * fold);
          float ray = pow(0.5 + 0.5 * sin(a * 319.0 + 6.0 * fold), 4.0);
          float edge = 0.18 + 0.07 * fold;
          float fade = smoothstep(edge - 0.08, edge, h) * (1.0 - smoothstep(edge, 1.0, h));
          float glow = exp(-abs(h - edge) * 13.0);
          vec3 green = vec3(0.05, 0.99, 0.78);
          vec3 blue = vec3(0.19, 0.46, 1.0);
          vec3 tint = mix(green, blue, 0.5 + 0.5 * sin(a * 5.0 + coord.z));
          tint = mix(tint, vec3(0.85, 0.28, 0.96), smoothstep(0.22, 0.78, h));
          float intensity = fade * (0.15 + 0.28 * veil + 0.24 * ray + 0.5 * glow);
          gl_FragColor = vec4(tint, intensity * (0.54 + 0.25 * charge));
        }`,
    }))
    curtain.visible = false
    this.scene.add(curtain)
    return curtain
  }
  signal(t) {
    const state = window.isles.evolution?.state
    this.guide.visible = !!state && (!!state.chain || window.isles.evolution.active('trail'))
    if (this.guide.visible) {
      const target = this.pads[state.next].center
      this.guide.children.forEach((light, i) => {
        const k = (i / this.guide.children.length + t * 0.105) % 1
        light.position.copy(target).multiplyScalar(0.12 + 0.73 * k)
        light.position.y = 0.35 + 0.22 * Math.sin(4 * t + i)
        light.scale.setScalar(0.75 + 1.2 * Math.sin(k * Math.PI))
      })
    }
    this.aurora.visible = !!state?.cycles
    if (this.aurora.visible) {
      this.aurora.material.uniforms.time.value = t
      this.aurora.material.uniforms.charge.value = state.chain / 4
    }
  }
  feature(root, { form, color }) {
    if (form === 'halo') {
      const arc = this.group(root, 0, 9.3, 0)
      arc.rotation.x = 0.36
      const torus = this.geometry('relay', () => new T.TorusGeometry(3.55, 0.065, 8, 64))
      this.mesh(arc, torus, color, 0, 0, 0, 1, 1, 1).rotation.x = Math.PI / 2
      for (let i = 0; i < 8; i++)
        this.gem(
          arc,
          color,
          3.55 * Math.cos((i * TAU) / 8),
          0,
          3.55 * Math.sin((i * TAU) / 8),
          0.17,
          0.56,
        )
    } else
      for (const sign of [-1, 1]) {
        const edge = this.group(root)
        edge.scale.x = sign
        if (form === 'wings') {
          for (let i = 0; i < 4; i++) {
            const blade = this.group(edge, 3, 0.3, -1 + i * 0.64)
            blade.scale.set(1 - 0.12 * i, 1 - 0.09 * i, 1)
            this.curve(blade, 'plume', color, 0.105, [
              [0, 0, 0],
              [1.35, 3.5, 0],
              [1, 6, 0],
              [2.8, 8, 0],
            ])
            this.gem(blade, pearl, 2.8, 8, 0, 0.17, 0.55)
          }
        } else {
          const tower = this.group(edge, 3.65, 0, -1.7)
          this.loft(tower, 'prismBeacon', pearl, [
            [0, 0.65, 0.6],
            [2, 0.36, 0.38],
            [6, 0.25, 0.23, 0.4],
            [9.5, 0.06, 0.08, -0.15],
          ])
          this.curve(tower, 'beaconLight', color, 0.075, [
            [0, 0, 0.62],
            [0, 2, 0.39],
            [0.4, 6, 0.25],
            [-0.15, 9.5, 0.08],
          ])
          this.gem(tower, color, -0.15, 10.3, 0, 0.38, 1.1)
          this.flare(tower, 0, 10.3, 0, 3, color)
        }
      }
  }

  building(pad, id) {
    const g = pad.root
    const skin = pad.site.job.skin
    const color = skin?.color || [cyan, '#9affcc', amber, pink][id]
    if (skin) this.feature(g, skin)
    g.rotation.y = Math.atan2(-pad.center.x, -pad.center.z)
    for (const i of [-1, 1]) {
      const sail = this.group(g, 3 * i, 0, -0.75)
      sail.scale.set(0.57 * i, id === 0 ? 0.68 : 0.41, 0.74)
      this.sail(sail, color)
      this.garden(this.group(g, 2.36 * i, 0, 2.56), 1.49)
    }
    if (id === 1) {
      this.tree(this.group(g, 0, 0.4, 0.2), true)
      this.tree(this.group(g, -1, 0, -2.06), false)
      for (let n = 0; n < 5; n++) {
        const arch = this.group(g)
        arch.rotation.y = (n * Math.PI) / 5
        this.curve(arch, 'canopy', color, 0.046, [
          [-4.5, 0, 0],
          [-3.6, 5, 0],
          [0, 8, 0],
          [3.6, 5, 0],
          [4.5, 0, 0],
        ])
      }
    } else if (id === 2) {
      const shuttle = this.group(g)
      this.loft(shuttle, 'shuttle', pearl, [
        [0, 0.53, 0.5],
        [1, 0.96, 0.91],
        [4, 1.15, 1],
        [6, 0.76, 0.78],
        [8.3, 0.02, 0.01],
      ])
      for (let i = 0; i < 4; i++) {
        const fin = this.group(shuttle)
        fin.rotation.y = (i * TAU) / 4
        this.loft(
          fin,
          'wing',
          0xe57135,
          [
            [0, 0.45, 0.1, 1.9],
            [1, 0.64, 0.19, 1.55],
            [3.7, 0.18, 0.1, 0.97],
          ],
          8,
        )
        this.gem(fin, glass, 0, 5, 0.87, 0.38, 1.3)
      }
      pad.shuttle = shuttle
    } else {
      const count = id === 0 ? 4 : 9
      for (let i = 0; i < count; i++) {
        const spire = this.group(g)
        spire.rotation.y = (i * TAU) / count
        spire.scale.y = id === 0 ? 1 : 0.75 + 0.34 * Math.sin(i * 1.42)
        this.curve(spire, 'sweep', pearl, 0.15, [
          [1, 0, 0],
          [1.9, 2, 1],
          [2, 4, 1.7],
          [1, 6, 2],
          [0, 8, 1.5],
        ])
        this.gem(spire, color, 0, 8.5, 1.5, 0.14, 0.8)
      }
      this.gem(g, color, 0, 6.3, 0, 1.14, 2.7)
    }
    g.traverse((o) => {
      if (o.isMesh) o.castShadow = o.receiveShadow = true
    })
  }

  update(lighting, t, effects) {
    this.dome.material.uniforms.time.value = t
    this.signal(t)
    this.stars.rotation.y = t * 0.002
    this.sparks.rotation.y = t * 0.024
    this.sparks.position.y = 0.61 * Math.sin(0.8 * t)
    this.crystal.position.y = 4.8 + 0.22 * Math.sin(t * 1.77)
    this.crystal.rotation.y = t * 0.53
    for (const cloud of this.showers) cloud.visible = false
    for (const fx of effects) {
      const cloud = this.showers[fx.id],
        u = (t - fx.start) / 7
      if (u < 0 || u >= 1) continue
      cloud.visible = true
      cloud.position.copy(this.pads[fx.site.id].center)
      cloud.position.y = 4 + Math.sin(u * Math.PI) * 3
      cloud.scale.set(1 + u, u * 2 + 1, 1 + u)
      cloud.rotation.y = t * (fx.id === 3 ? 1.2 : 0.37)
      cloud.material.opacity = 1 - u * u
    }
    const night = lighting === 'night'
    this.dome.material.uniforms.night.value = night ? 1 : 0
    this.dome.material.uniforms.dawn.value = lighting === 'dawn' ? 1 : 0
    this.hemi.intensity = night ? 0.49 : 1.31
    this.sun.intensity = night ? 0.4 : 2.61
    this.scene.fog.color.set(night ? 0x302c66 : 0xefbdce)
    for (const p of this.pads) {
      const j = p.site.job
      const feature = j?.skin && j.skin.form + j.skin.color
      if (p.job !== j || p.feature !== feature) {
        p.feature = feature
        p.shuttle = null
        p.root.clear()
        p.job = j
        if (j) this.building(p, j.plan.id)
      }
      p.root.visible = !!j && j.phase >= 0
      if (p.shuttle) {
        const fx = effects.find((e) => e.site === p.site)
        const u = fx ? Math.max(0, t - fx.start) : 0
        p.shuttle.position.y = u > 5 ? 0 : u * u * 2.5
        p.shuttle.scale.setScalar(u > 5 ? Math.min(1, u - 5) : 1)
      }
      if (j) p.root.scale.y = 0.07 + 0.93 * j.progress
    }
  }
}

// Hand-keyed degrees at tenths of a stride, starting at heel strike. Boot
// pitch is relative to the ground so the sole can roll independently.
const walkCycle = {
  hip: [27, 21, 11, 0, -10, -12, 2, 18, 28, 31],
  knee: [6, 16, 11, 6, 6, 15, 47, 64, 40, 10],
  boot: [13, 0, 0, 0, -3, -14, -37, -33, -8, 14],
}
const runCycle = {
  hip: [37, 27, 9, -10, -15, 2, 29, 51, 55, 47],
  knee: [24, 39, 36, 23, 37, 77, 104, 95, 62, 29],
  boot: [8, 0, -6, -25, -54, -68, -61, -34, -3, 15],
}

// Wrap the Catmull-Rom neighbors across the seam, including during gait changes.
function strideAngle(track, phase) {
  const n = track.length
  const index = phase * n
  const k = Math.floor(index)
  const u = index - k
  const a = track[k]
  const b = track[(k + 1) % n]
  const slopeA = (b - track[(k + n - 1) % n]) / 2
  const slopeB = (track[(k + 2) % n] - a) / 2
  return (
    T.MathUtils.lerp(a, b, u * u * (3 - 2 * u)) +
    u * (1 - u) * ((1 - u) * slopeA - u * slopeB)
  )
}

const hipHeight = 0.835

// The same articulated rig serves both human and robotic crew members.
class Pilot {
  constructor(city, p) {
    this.p = p
    this.root = city.group(city.scene)
    this.body = city.group(this.root)
    this.torso = city.group(this.body, 0, hipHeight, 0)
    const g = city.group(this.torso, 0, -hipHeight, 0),
      id = p.style ?? p.id,
      tone = parseInt(p.color.slice(1), 16)
    const ball = (...a) => city.ball(g, ...a)
    const trim = id ? tone : 0xd2a34b
    const accent = id ? p.color : '#64faff'
    city.loft(g, 'torso', ink, [
      [0.74, 0.21, 0.17],
      [0.87, 0.245, 0.211],
      [1.12, 0.185, 0.16],
      [1.42, 0.316, 0.185],
      [1.55, 0.275, 0.17],
      [1.62, 0.139, 0.13],
    ])
    city.loft(g, 'helm', id ? tone : pearl, [
      [1.58, 0.14, 0.145],
      [1.67, 0.284, 0.24],
      [1.87, 0.35, 0.31],
      [2.07, 0.346, 0.318],
      [2.2, 0.255, 0.248],
      [2.265, 0.12, 0.16],
      [2.28, 0.01, 0.02],
    ])
    ball(0x0b1e36, 0, 1.93, 0.118, 0.351, 0.258, 0.263)
    city.loft(g, 'scarf', id ? ink : 0x07818d, [
      [1.4, 0.32, 0.254],
      [1.52, 0.392, 0.298],
      [1.68, 0.325, 0.261],
      [1.72, 0.213, 0.19],
    ])
    city.loft(g, 'collar', trim, [
      [1.625, 0.358, 0.288],
      [1.653, 0.353, 0.284],
    ])
    const cloak = city.group(g, 0, 1.5, -0.207)
    this.cloak = cloak
    cloak.scale.y = 0.86
    const cloth = [
      [0, 0.31, 0.047, 0, -0.54],
      [0.12, 0.471, 0.069, -0.058, -0.48],
      [0.46, 0.381, 0.093, 0.047, -0.27],
      [0.94, 0.29, 0.072, 0, -0.061],
      [1.11, 0.34, 0.095],
    ]
    const mantle = city.loft(cloak, 'mantle', id ? glass : 0x047786, cloth)
    mantle.position.y = -1.11
    city.curve(cloak, 'hem', trim, 0.019, [
      [-0.5, -0.995, -0.493],
      [-0.26, -1.04, -0.55],
      [0, -1.068, -0.595],
      [0.26, -1.049, -0.565],
      [0.39, -0.995, -0.474],
    ])
    for (let n = 0; n < 4; n++) {
      const line = city.group(cloak, 0, -0.43, -0.29)
      line.rotation.x = -0.55
      const mark = city.group(line)
      mark.rotation.z = n * Math.PI * 0.5
      city.curve(mark, 'sigil', accent, 0.012, [
        [0, 0.18, 0],
        [0.041, 0.05, 0],
        [0.18, 0, 0],
      ])
    }
    this.limbs = []
    for (const i of [-1, 1]) {
      ball(accent, 0.123 * i, 1.937, 0.366, 0.034, 0.073, 0.019)
      const ear = city.group(g, 0.32 * i, 1.88, -0.014)
      ear.rotation.z = (id === 2 ? -0.38 : -0.18) * i
      if (id === 2) ear.scale.set(1.4, 1.24, 1.15)
      if (id === 3) ear.scale.y = 0.56
      city.loft(
        ear,
        'ear',
        trim,
        [
          [0, 0.067, 0.099],
          [0.17, 0.081, 0.131],
          [0.34, 0.051, 0.095, 0, -0.089],
          [0.53, 0.004, 0.013, 0, -0.216],
        ],
        12,
      )
      ball(ink, 0.338 * i, 1.89, 0, 0.061, 0.136, 0.119)
      ball(accent, 0.386 * i, 1.89, 0, 0.024, 0.087, 0.078)
      if (id === 1) city.gem(g, accent, 0.43 * i, 2.46, -0.22, 0.05, 0.17)
      if (id === 3) city.gem(g, trim, 0.3 * i, 2.21, 0, 0.116, 0.202)
      const seam = city.group(cloak)
      seam.scale.x = i
      city.curve(seam, 'braid', trim, 0.014, [
        [0.205, -0.05, -0.081],
        [0.191, -0.34, -0.172],
        [0.33, -0.68, -0.337],
        [0.37, -1, -0.511],
      ])
      const arm = city.group(g, 0.34 * i, 1.426, 0),
        elbow = city.group(arm, 0, -0.32, 0)
      ball(pearl, 0.345 * i, 1.423, 0, 0.144, 0.164, 0.181)
      city.ball(arm, ink, 0, -0.205, 0, 0.085, 0.208, 0.096)
      city.ball(arm, trim, 0, -0.092, 0, 0.132, 0.066, 0.15)
      city.ball(elbow, pearl, 0, -0.13, 0.01, 0.101, 0.184, 0.12)
      city.ball(elbow, trim, 0, -0.24, 0.013, 0.097, 0.053, 0.112)
      city.ball(elbow, ink, 0, -0.345, 0.023, 0.087, 0.115, 0.097)
      const leg = city.group(this.body, 0.143 * i, hipHeight, 0),
        knee = city.group(leg, 0, -0.366, 0),
        boot = city.group(knee, 0, -0.359, 0)
      city.ball(leg, ink, 0, -0.163, 0, 0.127, 0.267, 0.144)
      city.ball(leg, trim, 0, -0.353, 0.05, 0.112, 0.112, 0.106)
      city.ball(knee, pearl, 0, -0.181, 0, 0.115, 0.214, 0.119)
      city.ball(boot, ink, 0, 0, 0.054, 0.133, 0.11, 0.19)
      city.ball(boot, trim, 0, -0.053, 0.067, 0.134, 0.041, 0.187)
      this.limbs.push({ arm, elbow, leg, knee, boot, i })
    }
    this.body.traverse((o) => {
      if (o.isMesh) o.receiveShadow = true
    })
    city.contact ??= new T.MeshBasicMaterial({
      map: city.glowMap,
      color: 0x0e1637,
      transparent: true,
      depthWrite: false,
    })
    const shadow = city.mesh(
      this.root,
      city.geometry('contact', () => new T.PlaneGeometry()),
      city.contact,
      0,
      0.062,
      0,
      2.2,
      1.58,
      1,
    )
    shadow.rotation.x = -Math.PI / 2
    this.stride = 0
    this.weight = 0
    this.run = 0
  }
  animate(dt, moving, t, fast = false) {
    this.weight = T.MathUtils.damp(this.weight, moving ? 1 : 0, 14, dt)
    this.run = T.MathUtils.damp(this.run, moving && fast ? 1 : 0, 12, dt)
    const { weight, run } = this
    // Two steps per stride, 120 steps/min walking and 160 running.
    this.stride = (this.stride + dt * weight * (1 + run / 3)) % 1
    const cycle = TAU * this.stride
    const breath = Math.sin(2 * t + this.p.id)
    this.torso.position.y = hipHeight + (1 - weight) * 0.012 * breath
    this.torso.rotation.x = weight * (0.04 + 0.1 * run)
    this.torso.rotation.y = weight * (0.09 + 0.06 * run) * Math.cos(cycle)
    this.cloak.rotation.x = weight * (0.28 + 0.3 * run + 0.06 * Math.cos(2 * cycle)) + 0.047 * breath
    let floor = Infinity
    for (const { arm, elbow, leg, knee, boot, i } of this.limbs) {
      const phase = (this.stride + (i > 0 ? 0.5 : 0)) % 1
      const angle = (walk, sprint) =>
        weight *
        T.MathUtils.DEG2RAD *
        T.MathUtils.lerp(strideAngle(walk, phase), strideAngle(sprint, phase), run)
      leg.rotation.x = -angle(walkCycle.hip, runCycle.hip)
      knee.rotation.x = angle(walkCycle.knee, runCycle.knee)
      const shin = leg.rotation.x + knee.rotation.x
      const pitch = -angle(walkCycle.boot, runCycle.boot)
      boot.rotation.x = pitch - shin
      const swing = -i * Math.cos(cycle + 0.35 * run)
      arm.rotation.x = weight * (0.08 + (0.36 + 0.22 * run) * swing)
      arm.rotation.z = i * (0.11 + weight * 0.09)
      elbow.rotation.x = -0.17 - weight * (0.25 + run - 0.18 * swing)

      // Find the lowest point of the two rotated ellipsoids forming each boot.
      const ankle =
        leg.position.y + knee.position.y * Math.cos(leg.rotation.x) + boot.position.y * Math.cos(shin)
      const c = Math.cos(pitch)
      const s = Math.sin(pitch)
      for (const { position, scale } of boot.children) {
        const bottom = ankle + c * position.y - s * position.z - Math.hypot(c * scale.y, s * scale.z)
        floor = Math.min(floor, bottom)
      }
    }
    const flight = Math.max(0, Math.cos(2 * cycle + 0.9))
    this.body.position.y = 0.01 - floor + 0.1 * weight * run * flight ** 2
  }
}

export class View {
  constructor(canvas, sites, people) {
    this.renderer = new T.WebGLRenderer({ canvas, antialias: true, alpha: false })
    this.renderer.shadowMap.enabled = true
    this.renderer.shadowMap.autoUpdate = false
    this.renderer.shadowMap.needsUpdate = true
    this.renderer.shadowMap.type = T.PCFSoftShadowMap
    this.renderer.setPixelRatio(Math.min(1.5, devicePixelRatio))
    this.camera = new T.PerspectiveCamera(68, 1, 0.065, 475)
    this.scene = new T.Scene()
    this.city = new City(this.scene, sites)
    this.pilots = people.map((p) => new Pilot(this.city, p))
    this.messenger = new Pilot(this.city, { id: 4, color: '#6cfff4' })
    this.messenger.root.position.set(3.4, 0, -3.4)
    this.messenger.body.rotation.y = -0.29
    this.messenger.root.visible = false
    this.city.flare(this.messenger.root, 0, 1.33, -0.21, 3.75, cyan)
    this.player = this.pilots[0]
    this.pos = this.player.root.position
    this.yaw = 0
    this.pitch = 0.025
    this.first = false
    this.player.body.rotation.y = Math.PI
  }
  footsteps(actor, enabled, moving, t) {
    if (!enabled && !actor.trail) return
    if (!actor.trail) {
      actor.trail = this.city.group(this.scene)
      for (let i = 0; i < 12; i++) {
        const spark = this.city.flare(actor.trail, 0, 0, 0, 0.85, actor.p.color)
        spark.visible = false
      }
      actor.stepIndex = 0
    }
    if (enabled && moving && t > (actor.stepTime || 0)) {
      const spark = actor.trail.children[actor.stepIndex++ % 12]
      spark.position.copy(actor.root.position)
      spark.position.x += actor.stepIndex % 2 ? 0.15 : -0.15
      spark.userData.start = t
      spark.visible = true
      actor.stepTime = t + 0.09
    }
    for (const spark of actor.trail.children)
      if (spark.visible) {
        const age = t - spark.userData.start
        spark.visible = age >= 0 && age < 1.2 && !!enabled
        spark.position.y = 0.19 + age * 0.5
        spark.scale.setScalar(1.4 - age)
      }
  }
  resetCrew(crew) {
    for (const old of this.pilots.splice(1)) {
      old.root.removeFromParent()
      old.trail?.removeFromParent()
    }
    for (const person of crew) this.pilots.push(new Pilot(this.city, person))
  }
  refreshPilot(person) {
    this.pilots[person.id].root.removeFromParent()
    this.pilots[person.id].trail?.removeFromParent()
    this.pilots[person.id] = new Pilot(this.city, person)
  }
  visitor(slot, color) {
    return new Pilot(this.city, { id: 5 + slot, color })
  }
  resize(w, h) {
    this.renderer.setSize(w, h, false)
    this.camera.aspect = w / h
    this.camera.updateProjectionMatrix()
  }
  turn(x, y) {
    this.yaw -= x * 0.006
    this.pitch = T.MathUtils.clamp(this.pitch + y * 0.004, -0.43, 0.91)
  }
  canMove(x, z) {
    const distance = Math.hypot(x, z)
    if (!Number.isFinite(distance)) return false
    const steps = Math.max(1, Math.ceil(distance / 0.2))
    const next = this.pos.clone()
    // Check intermediate positions without partially committing a rejected move.
    for (let i = 1; i <= steps; i++) {
      next.set(this.pos.x + x * (i / steps), this.pos.y, this.pos.z + z * (i / steps))
      if (!this.city.allowed(next)) return false
    }
    this.pos.copy(next)
    return true
  }
  step(dt, input, t, light, effects) {
    this.city.update(light, t, effects)
    for (const { center, site } of this.city.pads) {
      if (site.job && center.distanceTo(this.pos) < 5.7) {
        this.pos.copy(center).addScaledVector(center, -5.8 / center.length())
      }
    }
    const v = at(input.x, 0, input.z).applyAxisAngle(at(0, 1, 0), this.yaw)
    const startX = this.pos.x
    const startZ = this.pos.z
    if (v.lengthSq() > 0.001) {
      v.normalize().multiplyScalar((input.fast ? 11 : 6.2) * dt * (input.trail ? 2 : 1))
      if (!this.canMove(v.x, v.z)) {
        this.canMove(v.x, 0)
        this.canMove(0, v.z)
      }
      this.player.body.rotation.y = Math.atan2(v.x, v.z)
    }
    this.player.root.visible = !this.first
    const moving = this.pos.x !== startX || this.pos.z !== startZ
    this.player.animate(dt, moving, t, input.fast)
    this.footsteps(this.player, input.trail, moving, t)
    if (this.messenger.root.visible) this.messenger.animate(dt, false, t)
    for (const actor of this.pilots.slice(1)) {
      const next = this.city.routePoint(actor.p),
        delta = next.clone().sub(actor.root.position)
      const traveling = actor.p.travel || actor.p.route.length
      if (traveling && delta.lengthSq() > 0.00001)
        actor.body.rotation.y = Math.atan2(delta.x, delta.z)
      if (!traveling) actor.body.rotation.y = 0
      actor.root.position.copy(next)
      actor.animate(dt, !!traveling, t)
      this.footsteps(actor, actor.p.trail, traveling, t)
    }
    const pivot = this.pos.clone().add(at(0, this.first ? 1.76 : 2.45, 0))
    const offset = at(0, Math.sin(this.pitch), Math.cos(this.pitch)).applyAxisAngle(
      at(0, 1, 0),
      this.yaw,
    )
    if (this.first) {
      this.camera.position.copy(pivot)
      this.camera.lookAt(pivot.sub(offset))
    } else {
      const arm = offset.clone().multiplyScalar(6.25)
      arm.y = Math.max(-1.55, arm.y + 1.05)
      const horizontal = at(arm.x, 0, arm.z)
      const length = horizontal.length()
      const reach = this.city.cameraReach(this.pos, horizontal.normalize(), length)
      this.player.root.visible = reach > 1.35
      this.camera.position.copy(pivot).addScaledVector(arm, reach / length)
      this.camera.lookAt(pivot)
    }
    this.city.dome.position.copy(this.camera.position)
    this.renderer.render(this.scene, this.camera)
  }
  project(pt) {
    const v = pt.clone().project(this.camera)
    return Math.abs(v.x) < 0.95 && Math.abs(v.y) < 0.92 && v.z < 1 && v.z > 0
      ? [(1 + v.x) * 0.5, (1 - v.y) * 0.5]
      : null
  }
}
