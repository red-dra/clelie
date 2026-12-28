import * as T from './vendor/three.module.min.js'

export function seeded(n) {
  return () => (n = (Math.imul(1664525, n) + 1013904223) >>> 0) / 4294967296
}
const rnd = seeded(81)

function texture(size, paint) {
  const canvas = document.createElement('canvas')
  canvas.width = canvas.height = size
  paint(canvas.getContext('2d'), size)
  const map = new T.CanvasTexture(canvas)
  map.colorSpace = T.SRGBColorSpace
  map.anisotropy = 4
  return map
}

export function avenue() {
  const map = texture(2048, (g, n) => {
    g.fillStyle = '#263a61'
    g.fillRect(0, 0, n, n)
    // Offset joints and fine metallic veining in polished slate.
    for (let y = 0; y < n; y += 64) {
      for (let x = -128 + Math.floor(rnd() * 128); x < n; x += 128) {
        const c = 138 + Math.floor(rnd() * 25)
        const grad = g.createLinearGradient(x, y, x + 90, y + 72)
        grad.addColorStop(0, 'rgb(' + c + ',' + (c + 25) + ',' + (c + 47) + ')')
        grad.addColorStop(1, 'rgb(' + (c - 19) + ',' + (c + 8) + ',' + (c + 29) + ')')
        g.fillStyle = grad
        g.fillRect(x + 1, y + 1, 127, 63)
        g.fillStyle = '#e2f4ff91'
        g.fillRect(x + 1, y + 1, 126, 1)
        if (rnd() < 0.35) {
          g.strokeStyle = '#ffffff28'
          g.beginPath()
          g.moveTo(x + 2, y + 44)
          for (let j = 0; j < 6; j++) g.lineTo(x + 14 + j * 20, y + 13 + rnd() * 34)
          g.stroke()
        }
      }
    }
    g.translate(n / 2, n / 2)
    function line(d, width, color) {
      const path = new Path2D(d)
      g.lineWidth = width
      g.strokeStyle = color
      g.stroke(path)
    }
    for (let i = 0; i < 2; i++) {
      g.save()
      if (i) g.scale(-1, 1)
      // Interlaced ribbons run out towards each bridge.
      for (const flip of [-1, 1]) {
        g.save()
        g.scale(1, flip)
        for (let j = 0; j < 2; j++) {
          const path = j
            ? 'M 0 320 C 345 260 220 720 214 1070'
            : 'M 80 1060 Q 96 386 310 276 Q 593 118 1000 50'
          line(path, j ? 36 : 17, '#385479')
          line(path, j ? 31 : 12, '#ecca89')
          line(path, j ? 25 : 8, '#48748c')
          line(path, 3, '#c0ffff')
        }
        for (let k = 0; k < 8; k++) {
          g.save()
          g.translate(154 + k * k * 1.5, 980 - k * 68)
          g.rotate(0.785)
          g.fillStyle = '#ffe4a4'
          g.fillRect(-8, -8, 16, 16)
          g.restore()
        }
        for (let k = 0; k < 4; k++) {
          const path = new Path2D('M 0 438 Q 36 87 132 132 Q 87 36 438 0 Q 61 28 0 0 Z')
          g.fillStyle = k % 2 ? '#2d4a6d' : '#577491'
          g.fill(path)
          g.lineWidth = 4
          g.strokeStyle = '#f4d697'
          g.stroke(path)
          g.scale(0.79, 0.79)
        }
        g.restore()
      }
      g.restore()
    }
    for (let i = 0; i < 200000; i++) {
      g.fillStyle = i % 2 ? '#e9f4ff20' : '#1d234e19'
      g.fillRect(rnd() * n - 1024, rnd() * n - 1024, 1 + rnd() * 2, 1 + rnd() * 2)
    }
  })
  return new T.MeshStandardMaterial({
    map,
    roughness: 0.43,
    metalness: 0.19,
    bumpMap: map,
    bumpScale: 0.028,
  })
}

export function facade() {
  const map = texture(512, (g, n) => {
    const grad = g.createLinearGradient(0, 0, n, 0)
    for (const [u, c] of [
      [0, '#316180'],
      [0.19, '#1d2e58'],
      [0.31, '#6abcce'],
      [0.44, '#273760'],
      [0.65, '#122948'],
      [0.74, '#5487a8'],
      [1, '#316180'],
    ])
      grad.addColorStop(u, c)
    g.fillStyle = grad
    g.fillRect(0, 0, n, n)
    for (let y = 0; y < n; y += 8) {
      g.fillStyle = '#0a2448aa'
      g.fillRect(0, y, n, 2)
      for (let x = 0; x < n; x += 8) {
        if (rnd() < 0.39) {
          g.fillStyle = rnd() < 0.2 ? '#ffe5ad' : '#8ae2fc6e'
          g.fillRect(x, y + 2, 6, 3)
        }
      }
    }
  })
  return new T.MeshStandardMaterial({
    map,
    emissiveMap: map,
    emissive: 0x8592ac,
    roughness: 0.22,
    metalness: 0.31,
  })
}

export function glow() {
  return texture(128, (g) => {
    const grad = g.createRadialGradient(64, 64, 0, 64, 64, 64)
    grad.addColorStop(0, '#fff')
    grad.addColorStop(0.14, '#ffffff9a')
    grad.addColorStop(0.41, '#ffffff31')
    grad.addColorStop(1, '#ffffff00')
    g.fillStyle = grad
    g.fillRect(0, 0, 128, 128)
  })
}

export function foliage(blossom) {
  const map = texture(256, (g, n) => {
    const colors = blossom
      ? ['#91275c', '#ed5c95', '#ff9cb3', '#ffe0c6']
      : ['#123452', '#0a7477', '#3ab5a7', '#bcf4b8']
    for (let i = 0; i < 680; i++) {
      const a = rnd() * 6.283,
        r = Math.sqrt(rnd()) * 110,
        x = n / 2 + r * Math.cos(a),
        y = n / 2 + r * Math.sin(a)
      g.fillStyle = colors[Math.min(3, Math.floor(i / 380 + (1 - y / n) * 1.65 + rnd() * 0.65))]
      g.beginPath()
      g.ellipse(x, y, rnd() * 10 + 4, rnd() * 4 + 3, rnd() * 3.14, 0, Math.PI * 2)
      g.fill()
    }
  })
  return new T.MeshLambertMaterial({
    map,
    side: T.DoubleSide,
    alphaTest: 0.45,
    emissive: blossom ? 0x651629 : 0x03252c,
  })
}

// A continuous sky in view direction, including the underside of the cloud sea.
export function atmosphere() {
  const data = Uint8Array.from({ length: 256 * 256 }, () => rnd() * 256)
  const noise = new T.DataTexture(data, 256, 256, T.RedFormat)
  noise.magFilter = noise.minFilter = T.LinearFilter
  noise.wrapS = noise.wrapT = T.RepeatWrapping
  noise.needsUpdate = true
  return new T.ShaderMaterial({
    side: T.BackSide,
    depthWrite: false,
    uniforms: { night: { value: 0 }, dawn: { value: 0 }, time: { value: 0 }, clouds: { value: noise } },
    vertexShader: `varying vec3 v; void main(){v=position;gl_Position=projectionMatrix*modelViewMatrix*vec4(position,1.);}`,
    fragmentShader: `
 varying vec3 v;
 uniform float night,dawn,time;
 uniform sampler2D clouds;
 float fbm(vec2 p){
  float f=0.,a=.5;
  for(int i=0;i<6;i++){
   f+=a*texture2D(clouds,p/256.).r;
   p=mat2(1.71,1.08,-1.08,1.71)*p+19.;a*=.5;
  }
  return f;
 }
 void main(){
  vec3 n=normalize(v);
  float h=n.y;
  float height=max(.01,abs(h+.026));
  vec2 uv=n.xz/(height+.042)*2.7+time*vec2(.011,.005);
  float f=fbm(uv);
  float cloud=smoothstep(.4,.74,f)*smoothstep(.0,.07,height)*(1.-smoothstep(.23,.85,h));
  vec3 horizon=mix(vec3(1.,.68,.51),vec3(1.,.83,.53),dawn);
  vec3 color=mix(horizon,vec3(.50,.48,.81),smoothstep(-.06,.17,h));
  color=mix(color,vec3(.043,.16,.39),smoothstep(.065,.49,h));
  vec3 tint=mix(vec3(.46,.38,.7),vec3(1.,.82,.74),smoothstep(.4,.7,f));
  color=mix(color,tint,cloud*.94);
  color=mix(color,mix(vec3(.35,.37,.73),vec3(1.,.84,.87),smoothstep(.22,.76,f)),smoothstep(.03,.24,-h));
  vec3 sun=normalize(vec3(-.51,.19,-1.));
  float d=distance(n,sun);
  color+=vec3(.95,.48,.19)*(.46*exp(-5.*d)+.65*exp(-28.*d));
  color*=1.-.71*night;
  float moon=distance(n,normalize(vec3(-.52,.31,-1.)));
  color+=vec3(.92,.85,.67)*(1.-smoothstep(.089,.091,moon))*smoothstep(.084,.087,distance(n,normalize(vec3(-.475,.349,-1.))));
  float veil=.43+.09*sin(n.x*4.+n.z+time*.04)+f*.073;
  color+=vec3(.045,.66,.65)*exp(-abs(h-veil)*14.)*(.35+.65*f);
  gl_FragColor=vec4(color,1.);
 }`,
  })
}
