import { pairStudio } from './studio.js'
import { Evolution } from './evolution.js'
import { modelControls, previewTasks } from './models.js'
import { TaskBoard, IslandSession, UsagePanel } from './board.js'
import { SocialRoom, GuestSession, visiting } from './room.js'
import { View, toWorld, toMap } from './scene.js'
import { renderMarkdown } from './markdown.js'

// The map owns the crew, tasks, chat, and buildings. Walking is a second camera
// on the same simulation. Only movement input is different in this view.
const preview = window.aetherCopy && !window.aetherOnline
const panel = visiting ? 'Players' : 'Tasks'

class WalkController {
  constructor(board, room) {
    this.room = room
    this.board = board
    this.keys = new Set()
    this.active = false
    this.anchor = null
    this.action = null
    $('world').insertAdjacentHTML(
      'afterbegin',
      '<div id="walk"><canvas id="view" aria-label="Walkable Aether Isles"></canvas>' +
        '<button id="guide" class="glass"></button><div id="controls"></div></div>',
    )
    $('cam').insertAdjacentHTML(
      'afterbegin',
      '<button id="perspective" title="Switch camera">First person</button>',
    )
    this.createLabels()
    const view = $('view')
    view.onpointerdown = (e) => {
      view.setPointerCapture(e.pointerId)
      this.anchor = [e.clientX, e.clientY]
    }
    view.onpointermove = (e) => {
      if (this.anchor) {
        this.view.turn(e.clientX - this.anchor[0], e.clientY - this.anchor[1])
        this.anchor = [e.clientX, e.clientY]
      }
    }
    view.onpointerup = view.onpointercancel = () => (this.anchor = null)
    $('mode').onclick = () => this.toggle()
    $('perspective').onclick = () => this.camera()
    $('guide').onclick = () => (this.action ? this.action() : $('help').click())
    $('walk').insertAdjacentHTML(
      'beforeend',
      '<button class="landmark glass" id="hall" hidden>Task hall</button>',
    )
    $('hall').onclick = () => this.board.show()
    $('walk').insertAdjacentHTML(
      'beforeend',
      '<button id="messenger" class="landmark glass" hidden></button>',
    )
    $('messenger').onclick = () => {
      if (this.board.data?.active || !modelOutputs.length) this.board.show()
      else this.board.activity.open(modelOutputs[0].id)
    }
    const mapHelp = $('help').onclick
    $('help').onclick = () =>
      this.active
        ? show(
            'Walk the islands',
            '<p>Use WASD or arrow keys to walk. Hold Shift to run. Drag to turn. Press V for first person and M for the world map.</p>' +
              '<p>Open Evolve to link island actions and give your crew a goal. Follow a glowing bridge. Approach a plot or crew member and press E to interact. Press T for ' +
              panel +
              '.</p>' +
              (preview
                ? '<p>Open Models for live chat. Choose Build to start a simulated project. Open Outputs when it’s ready to try it. Reloading resets the islands.</p>'
                : window.aetherOnline
                  ? '<p>Tasks and island progress save in this browser. Start a worker in Tasks or use Evolve to design the islands. Model calls use your Puter account.</p>'
                  : window.isles.characters?.live
                    ? '<p>Crew chat uses your selected providers. Choose a character for a private conversation or Crew for a group discussion. Building animations are simulated.</p>'
                    : '<p>Room messages go to people here. Crew dialogue is simulated. The host controls model work and construction.</p>'),
          )
        : mapHelp()
    for (const [code, label] of [
      ['KeyW', '↑'],
      ['KeyA', '←'],
      ['KeyS', '↓'],
      ['KeyD', '→'],
    ]) {
      const b = document.createElement('button')
      b.className = 'glass'
      b.textContent = label
      if (code === 'KeyW') b.style.gridColumn = '2 / 3'
      if (code === 'KeyA') b.style.gridColumn = '1 / 2'
      b.onpointerdown = (e) => {
        b.setPointerCapture(e.pointerId)
        this.keys.add(code)
      }
      b.onpointerup = b.onpointercancel = () => this.keys.delete(code)
      $('controls').append(b)
    }
    window.addEventListener('keydown', (e) => this.key(e), true)
    window.addEventListener('keyup', (e) => this.keys.delete(e.code))
    window.addEventListener('blur', () => this.keys.clear())
    new ResizeObserver(() => this.resize()).observe(world)
  }
  createLabels() {
    for (const label of this.labels || []) label.button.remove()
    this.labels = [...crew, ...sites].map((obj) => {
      const button = document.createElement('button')
      button.className = 'landmark glass'
      const agent = crew.includes(obj)
      const action = () => (agent ? select(obj.id) : obj.job ? inspect(obj.job) : picker(obj.id))
      button.onclick = action
      button.hidden = true
      $('walk').append(button)
      return { obj, button, agent, action }
    })
  }
  camera() {
    this.view.first = !this.view.first
    this.view.pitch = this.view.first ? 0.045 : 0.025
    $('perspective').textContent = this.view.first ? 'Third person' : 'First person'
  }
  resize() {
    if (this.active) this.view.resize(world.clientWidth, world.clientHeight)
  }
  toggle() {
    if (!this.view) {
      try {
        this.view = new View($('view'), sites, people)
      } catch (err) {
        console.error(err)
        toast('3D needs WebGL 2. The map is still available.')
        return
      }
    }
    this.active = !this.active
    this.keys.clear()
    document.body.classList.toggle('walking', this.active)
    $('mode').innerHTML = this.active ? icon('globe') + 'Map' : icon('cube') + 'Walk 3D'
    document.querySelector('h1').innerHTML =
      icon('globe') + (this.active ? 'Aether Isles' : 'World map')
    if (this.active) {
      this.view.pos.copy(this.view.city.routePoint(you))
      you.route = []
      this.resize()
      this.last = performance.now()
      this.frame(this.last)
    } else {
      cancelAnimationFrame(this.animation)
      layout()
    }
  }
  key(e) {
    if (
      dlg.open ||
      e.metaKey ||
      e.ctrlKey ||
      e.altKey ||
      ['TEXTAREA', 'INPUT', 'SELECT'].includes(e.target.tagName)
    )
      return
    if (!e.repeat && e.code === 'KeyM') {
      this.toggle()
      return
    }
    if (!e.repeat && e.code === 'KeyT') {
      this.board.show()
      return
    }
    if (!this.active) return
    if (!e.repeat && e.code === 'KeyV') this.camera()
    if (!e.repeat && e.code === 'KeyE') this.action?.()
    if (
      [
        'KeyW',
        'KeyA',
        'KeyS',
        'KeyD',
        'ArrowLeft',
        'ArrowRight',
        'ArrowUp',
        'ArrowDown',
        'ShiftLeft',
        'ShiftRight',
      ].includes(e.code)
    ) {
      this.keys.add(e.code)
      e.preventDefault()
      e.stopPropagation()
    }
  }
  frame(ms) {
    this.animation = requestAnimationFrame((t) => this.frame(t))
    const dt = Math.min(0.06, (ms - this.last) / 1000)
    this.last = ms
    if (dlg.open || paused) this.keys.clear()
    if (dlg.open && !this.room.connected) return
    const down = (...keys) => Number(keys.some((k) => this.keys.has(k)))
    const input = {
      x: down('KeyD', 'ArrowRight') - down('KeyA', 'ArrowLeft'),
      z: down('KeyS', 'ArrowDown') - down('KeyW', 'ArrowUp'),
      fast: down('ShiftLeft', 'ShiftRight'),
      trail: window.isles.evolution?.active('trail'),
    }
    if (you.route.length && !input.x && !input.z) this.view.pos.copy(this.view.city.routePoint(you))
    else {
      you.route = []
      goal = null
    }
    this.view.messenger.root.visible = Boolean(this.board.data?.active || modelOutputs.length)
    this.room.draw(this.view, dt, sim)
    this.view.step(dt, input, quiet ? 0 : sim, light, effects)
    Object.assign(you, toMap(this.view.pos))
    const pad = this.view.city.pads.find((p) => p.center.distanceTo(this.view.pos) < 11)
    you.zone = pad?.site.id ?? -1
    this.labelsFrame()
    this.room.labels(this.view)
  }
  labelsFrame() {
    let closest = Infinity
    this.action = null
    let hint =
      innerWidth <= 660
        ? 'Drag to turn · Tap a character'
        : 'WASD  Walk    ·    Drag  Look    ·    Shift  Run    ·    T  ' + panel
    for (const { obj, button, agent, action } of this.labels) {
      const point = agent ? this.view.city.routePoint(obj) : toWorld(obj)
      const distance = this.view.pos.distanceTo(point)
      const talking = agent && obj.until > sim
      const label = agent
        ? obj.name
        : obj.job
          ? obj.job.title || obj.job.plan.name
          : '+ ' + obj.name
      if (distance < (agent ? 4.1 : 10) && distance < closest) {
        closest = distance
        this.action = action
        hint =
          'E  ·  ' +
          (agent ? 'Talk to ' + obj.name : obj.job ? 'View ' + label : 'Build on ' + obj.name)
      }
      point.y = agent ? 2.86 : obj.job ? Math.max(3, 10 * obj.job.progress) : 2.1
      const screen = this.view.project(point)
      button.hidden = !screen || distance > (agent ? 25 : 57) || distance < 1.3
      if (button.hidden) continue
      const margin = talking ? 97 : 55
      button.style.left =
        'clamp(' + margin + 'px,' + screen[0] * 100 + '%,calc(100% - ' + margin + 'px))'
      button.style.top = screen[1] * 100 + '%'
      button.classList.toggle('talking', talking)
      const text = talking ? obj.bubble.textContent : label
      if (button.textContent !== text) button.textContent = text
    }
    const messenger = this.view.messenger.root
    const label = $('messenger')
    const head = messenger.position.clone()
    const distance = this.view.pos.distanceTo(head)
    head.y = 2.8
    const screen = this.view.project(head)
    label.hidden = !messenger.visible || !screen || distance > 22
    if (!label.hidden) {
      label.style.left = screen[0] * 100 + '%'
      label.style.top = screen[1] * 100 + '%'
      const b = this.board.data
      const text = b?.active ? b.progress || 'Working' : 'Output · ' + modelOutputs[0].author
      if (text !== label.textContent) label.textContent = text
    }
    if (messenger.visible && distance < 3.5 && distance < closest) {
      this.action = () => label.click()
      hint = this.board.data?.active ? 'E  ·  View model progress' : 'E  ·  Read model output'
    }
    $('guide').classList.toggle('near', !!this.action)
    const hall = $('hall')
    const anchor = this.view.city.terminal.clone()
    const near = this.view.pos.distanceTo(anchor)
    anchor.y = 6.9
    const projected = this.view.project(anchor)
    hall.hidden = !projected || near > 32
    if (!hall.hidden) {
      hall.style.left = projected[0] * 100 + '%'
      hall.style.top = projected[1] * 100 + '%'
      const b = this.board.data
      const text = b?.active
        ? '#' + b.active + ' · ' + (b.progress || 'Working')
        : visiting
          ? 'Players'
          : 'Task hall'
      if (hall.textContent !== text) hall.textContent = text
    }
    if (near < 4.9) {
      this.action = () => this.board.show()
      hint = visiting ? 'E  ·  Players' : 'E  ·  Open task board'
      $('guide').classList.add('near')
    }
    if ($('guide').textContent !== hint) $('guide').textContent = hint
  }
}

window.isles = visiting ? new GuestSession() : new IslandSession()
window.isles.renderMarkdown = renderMarkdown
window.prepareCrew = async () => {
  if (window.aetherCopy) return
  const { Characters } = await import('./characters.js')
  window.isles.characters = await Characters.load(visiting)
}
window.startWalk = () => {
  document.title = 'Clelie · Aether Isles'
  document.querySelector('header .badge').textContent = 'Town Square'
  $('clock').insertAdjacentHTML(
    'beforebegin',
    '<button id="mode">Walk 3D</button><button id="boardButton">' +
      icon('list') +
      '<span>Tasks</span></button>',
  )
  const room = new SocialRoom(window.isles)
  const board = preview
    ? { show: previewTasks }
    : visiting
      ? room
      : new TaskBoard({
          board: $('boardButton'),
          dialog: dlg,
          show,
          footer: document.querySelector('footer'),
        })
  const controller = new WalkController(board, room)
  room.attach(controller)
  window.isles.characters?.attach(controller)
  if (preview) {
    $('boardButton').onclick = previewTasks
    new UsagePanel().idle()
  }
  window.aetherOnline?.attach(board)
  if (!visiting) {
    modelControls(controller)
    window.isles.evolution = new Evolution(controller)
    pairStudio()
  }
  window.isles.visit = (j, done) => {
    if (!controller.active) return false
    if (done) trigger(j)
    const view = controller.view
    const center = view.city.pads[j.site.id].center
    view.pos.copy(center).addScaledVector(center, -9 / center.length())
    view.yaw = Math.atan2(-center.x, -center.z)
    view.pitch = -0.18
    return true
  }
  controller.toggle()
}
