import { execFileSync, spawnSync } from 'node:child_process'
import { fileURLToPath } from 'node:url'
import { existsSync, mkdirSync, renameSync } from 'node:fs'
import { dirname } from 'node:path'
import { isDeepStrictEqual } from 'node:util'
import { parse } from './vendor/acorn.mjs'
import { section } from '../../docs/aether/proposal.js'

const binary = fileURLToPath(new URL('../../target/debug/clelie-studio-check', import.meta.url))

// The smoke tests run in a standalone JSContext with no host bindings.
// Never load a proposed module in Node or in the player's browser.
function check(source) {
  const run = spawnSync(binary, [], {
    input: source,
    encoding: 'utf8',
    timeout: 9000,
    killSignal: 'SIGKILL',
    env: { JSC_useJIT: 'false' },
    cwd: '/',
  })
  if (run.error?.code === 'ENOENT')
    throw Error('Build the local game checker in the Clelie checkout.')
  if (run.status !== 0) throw Error('Game smoke test failed or timed out.')
}

export function checkRuntime() {
  if (!existsSync(binary) && process.platform === 'darwin') {
    mkdirSync(dirname(binary), { recursive: true })
    const output = binary + '.' + process.pid
    const source = fileURLToPath(new URL('./check.c', import.meta.url))
    const build = spawnSync('cc', [
      '-Wall',
      '-Werror',
      '-framework',
      'JavaScriptCore',
      source,
      '-o',
      output,
    ])
    if (build.status !== 0)
      throw Error('Install Xcode command line tools to build the game checker.')
    renameSync(output, binary)
  }
  check(
    'typeof process === "undefined" && typeof fetch === "undefined" && typeof readFile === "undefined"',
  )
}

function moduleBody(source) {
  return source.replace(/^import .*$/gm, '').replace(/^export /gm, '')
}

// Three's bundled core is pinned to the same base as the scene. Supply a
// minimal renderer and drawing surface so geometry and movement run offscreen.
function sceneTest(read) {
  const core = read('vendor/three.core.min.js').replace(
    /export\{([^}]+)\};?\s*$/,
    (_, names) =>
      'return {' +
      names
        .split(',')
        .map((pair) => pair.split(' as ').reverse().join(':'))
        .join(',') +
      '}',
  )
  return `
    const window = {isles:{}}, devicePixelRatio = 1, Path2D = class {}, AbortController = class {}
    const brush = new Proxy({}, { get: () => () => ({addColorStop(){}}) })
    const document = {createElement: () => ({getContext: () => brush})}
    const T = (() => { ${core} })()
    T.WebGLRenderer = class {
      constructor(){this.shadowMap={}}
      setPixelRatio(){}
      render(scene, camera){scene.updateMatrixWorld(); camera.updateMatrixWorld()}
    }
    const {seeded, avenue, facade, foliage, glow, atmosphere} = (() => {
      ${moduleBody(read('materials.js'))}
      return {seeded, avenue, facade, foliage, glow, atmosphere}
    })()
    ${moduleBody(read('scene.js'))}
    const sites = [[240,430],[768,120],[1250,430],[768,745]].map(([x,y],id) =>
      ({x,y,id,job:{plan:{id},phase:1,progress:1}}))
    const view = new View(null, sites, [{id:0, color:'#ffffff'}])
    const start = view.pos.clone()
    for (const light of ['dawn', 'night']) {
      view.step(1/60, {x:1,z:0}, 1, light, [])
      view.first = true
    }
    let objects = 0
    view.scene.traverse(obj => {
      if (!obj.matrixWorld.elements.every(Number.isFinite)) throw Error('Invalid transform')
      if (obj.isMesh) objects++
    })
    return objects > 0 && view.city.pads.length === 4 &&
      view.pos.distanceTo(start) > 0 && view.camera.matrixWorld.elements.every(Number.isFinite)
  `
}

function rulesTest(read) {
  return `
    ${moduleBody(read('circuit.js'))}
    const game = new Circuit()
    for (const site of route) game.activate(site)
    const saved = JSON.stringify(game.snapshot())
    const restored = new Circuit(JSON.parse(saved))
    return restored.cycles === 1 && saved === JSON.stringify(restored.snapshot())
  `
}

function guidanceTest(read) {
  return `
    ${moduleBody(read('circuit.js'))}
    ${moduleBody(read('evolution.js'))}
    const sites = ['Zenith', 'Verdant', 'Port Helix', 'Prism'].map((name, id) =>
      ({id, name, job: {phase:4, plan:{name:'Station', action:'Light the beacon'}}}))
    const esc = String
    let output = ''
    const $ = id => {
      if (id !== 'visit') throw Error('Unexpected control')
      return {insertAdjacentHTML: (position, text) => { output += text }}
    }
    const state = new Circuit()
    const start = JSON.stringify(state.snapshot())
    for (const site of sites) {
      output = ''
      Evolution.prototype.details.call({state}, {...site.job, site})
      if (!output.includes(site.name) || output.includes('undefined')) return false
    }
    return start === JSON.stringify(state.snapshot())
  `
}

// Conservative screen, not a security boundary. Keep the existing browser
// integration lines intact, disallow new global access and escaped names.
function sensitiveLines(code) {
  const sensitive =
    /\b(?:window|self|global|document|frames|opener|Reflect|constructor|__proto__|prototype|setTimeout|setInterval)\b|\\[ux]/u
  return code.split('\n').filter((line) => sensitive.test(line))
}

// Inspect syntax without evaluating the proposal. Three.js uses mesh.parent
// and local geometry named top. Bare browser globals remain off limits.
function checkSceneAccess(source, start, length) {
  const end = start + length
  const reject = () => {
    throw Error('Game interface or capability check failed.')
  }
  function visit(node, locals) {
    if (!node?.type || node.end <= start || node.start >= end) return
    if (node.type === 'BlockStatement' || node.type === 'Program') {
      locals = new Set(locals)
      for (const statement of node.body) {
        if (statement.type === 'VariableDeclaration')
          for (const { id } of statement.declarations)
            if (id.type === 'Identifier') locals.add(id.name)
      }
    } else if (node.params) {
      locals = new Set(locals)
      for (const param of node.params) if (param.type === 'Identifier') locals.add(param.name)
    }
    if (node.type === 'Property' || node.type === 'MethodDefinition') {
      if (node.computed) visit(node.key, locals)
      visit(node.value, locals)
      return
    }
    if (node.type === 'MemberExpression') {
      visit(node.object, locals)
      if (!node.computed) return
      const key = node.property
      // Only a plain literal key on a local object gets the same treatment
      // as dot access. Do not permit constructed strings or template lookups.
      if (/['"\x60]/.test(source.slice(key.start, key.end))) {
        if (
          key.type !== 'Literal' ||
          typeof key.value !== 'string' ||
          !/^[a-z_$][\w$]*$/i.test(key.value) ||
          node.object.type !== 'Identifier' ||
          !locals.has(node.object.name)
        )
          reject()
      }
      visit(key, locals)
      return
    }
    if (
      node.type === 'Identifier' &&
      ['parent', 'top'].includes(node.name) &&
      !locals.has(node.name)
    )
      reject()
    for (const child of Object.values(node)) {
      if (Array.isArray(child)) {
        for (const entry of child) visit(entry, locals)
      } else if (child?.type) visit(child, locals)
    }
  }
  visit(parse(source, { ecmaVersion: 'latest', sourceType: 'module' }), new Set())
}

export function checkScope({ snapshot, content }, approved) {
  const candidate = section(content, snapshot.area)
  if (
    snapshot.area === 'movement' &&
    /\binput\.jump\b/.test(candidate) &&
    !/\binput\.jump\b/.test(snapshot.code)
  )
    throw Error('The movement controller supplies no jump input. Use an existing control.')
  if (candidate !== approved || content !== snapshot.source.replace(snapshot.code, () => approved))
    throw Error('The change differs from the reviewed section.')
  const signatures = (code) =>
    code.match(/^(?:import .+|export (?:class|const|function) \w+|  \w+\([^\n]*\) \{)/gm) || []
  const next = signatures(content)
  if (
    !signatures(snapshot.source).every((line) => next.includes(line)) ||
    !isDeepStrictEqual(sensitiveLines(snapshot.code), sensitiveLines(candidate)) ||
    /\b(import|fetch|XMLHttpRequest|WebSocket|EventSource|navigator|location|localStorage|sessionStorage|indexedDB|eval|Function|Worker|globalThis|postMessage|require|process)\b|https?:\/\/|\x00/.test(
      candidate,
    )
  )
    throw Error('Game interface or capability check failed.')
  checkSceneAccess(content, snapshot.source.indexOf(snapshot.code), candidate.length)
}

export function validate({ snapshot, content }, approved) {
  checkScope({ snapshot, content }, approved)
  const read = (file) =>
    snapshot.path === 'docs/aether/' + file
      ? content
      : execFileSync('git', ['show', snapshot.base + ':docs/aether/' + file], { encoding: 'utf8' })
  const [test, label] = {
    rules: [rulesTest, 'Circuit completion and save round trip'],
    guidance: [guidanceTest, 'Island prompts and unchanged circuit state'],
  }[snapshot.area] || [
    sceneTest,
    'Scene construction, day/night updates, movement and camera transforms (mock renderer)',
  ]
  check('"use strict"; (() => {\n' + test(read) + '\n})()')
  return label
}
