import { IslandSession, request } from './board.js'
import { toWorld } from './scene.js'

export const visiting = location.pathname.startsWith('/visit/')
const position = ({ x, y }) => ({ x, y })
const tint = [
  '#ffc66b',
  '#7cf7ed',
  '#cdabff',
  '#feaebe',
  '#99ee81',
  '#90bfff',
  '#f9cf91',
  '#ff91dd',
]
const guestRequest = (command) => request(command, 'room')
const description = {
  device: 'Only browsers on this computer can join. Useful for trying the guest experience.',
  lan: 'For a trusted local network. Wi-Fi links use HTTP without encryption. Keep the address private.',
  internet:
    'Creates a temporary HTTPS link using Cloudflare Quick Tunnel. Cloudflare handles guest traffic. Anyone with this link can join while sharing is on.',
}

// Export a new document from static game assets, never the live DOM. Only
// typed plot choices cross into the file. Data modules also work over file://.
async function downloadCopy(layout) {
  const asset = async (path) => {
    const res = await fetch(path)
    if (!res.ok) throw new Error('Could not read game assets')
    return res.text()
  }
  const { playableCopy } = await import('./copy.js')
  const offline = await playableCopy(asset, layout)
  const link = document.createElement('a')
  link.href = URL.createObjectURL(new Blob([offline], { type: 'text/html;charset=utf-8' }))
  link.download = 'Aether-Isles.html'
  link.click()
  setTimeout(() => URL.revokeObjectURL(link.href), 30000)
}

export class GuestSession extends IslandSession {
  visiting = true
  restore() {
    update()
    for (const p of crew) {
      p.row.querySelector('small').textContent = 'Sim'
      status(p, 'In the plaza')
    }
  }
  remember() {}
  receive(scene) {
    sim = scene.clock
    const change = JSON.stringify(scene.layout)
    const changed = this.saved !== change
    if (changed) {
      this.place(scene.layout)
      this.saved = change
      job = queue.shift() || null
    }
    if (job) {
      job.phase = scene.phase
      job.progress = scene.progress
    }
    if (changed) update()
    crew.forEach((p, i) => {
      const next = scene.crew[i]
      const moving = length(next, p) > 0.2
      Object.assign(p, next)
      p.zone = sites.find((s) => length(p, s) < 165)?.id ?? -1
      p.travel = moving
      const state = moving
        ? 'Traveling'
        : job?.lead === p
          ? phases[job.phase] + ' · ' + job.plan.name
          : 'In the world'
      if (p.status !== state) status(p, state)
    })
  }
}

export class SocialRoom {
  constructor(session) {
    this.session = session
    this.others = new Map()
    this.pool = []
    this.announcements = []
    this.connected = false
    this.id = 0
    this.after = 0
    this.failures = 0
    this.sendAfter = 0
  }
  attach(controller) {
    this.controller = controller
    if (window.aetherCopy) {
      document.querySelector('header .badge').textContent = 'Offline'
      document.querySelector('footer').textContent = window.aetherOnline
        ? 'Simulated crew · Local browser saves'
        : 'Simulated crew · Changes reset on reload'
      for (const p of crew) p.row.querySelector('small').textContent = 'Sim'
      return
    }
    if (visiting) {
      document.body.classList.add('visitor')
      this.button = $('boardButton')
      this.session.suggest = (site, plan, lead) => this.send({ kind: 'build', site, plan, lead })
      $('switch').hidden = true
      $('build').lastChild.textContent = 'Suggest'
      document.querySelector('header .badge').textContent = 'Guest'
      document.querySelector('footer').textContent = 'Guest · Shared islands'
      this.joinScreen()
    } else {
      $('boardButton').insertAdjacentHTML(
        'afterend',
        '<button id="share">' + icon('crew') + '<span>Share</span></button>',
      )
      this.button = $('share')
      if (sessionStorage.getItem('sharing') === location.pathname) {
        request({ op: 'sharing' })
          .then(({ url }) => {
            if (url) this.activate(url)
          })
          .catch(() => {})
      }
    }
    this.button.onclick = () => this.show()
    window.addEventListener('pagehide', () => {
      if (visiting && this.key) guestRequest({ op: 'leave', key: this.key }).catch(() => {})
    })
  }
  joinScreen() {
    show(
      'Visit Aether Isles',
      `
     <form id="joinForm" class="room-panel">
       <p>Walk with the host, chat in the room and suggest buildings. Your name, movements and room messages are visible to everyone here.</p>
       <label for="visitorName">Display name</label>
       <input id="visitorName" placeholder="Choose a nickname" autocomplete="off" required maxlength="20">
       <button class="primary">Join world</button>
       <small id="joinError" role="alert"></small>
     </form>`,
    )
    $('close').hidden = true
    dlg.oncancel = (e) => e.preventDefault()
    $('visitorName').focus()
    $('joinForm').onsubmit = async (e) => {
      e.preventDefault()
      const button = $('joinForm').querySelector('button')
      button.disabled = true
      try {
        const entry = await guestRequest({ op: 'join', name: $('visitorName').value })
        this.id = entry.id
        this.key = entry.key
        this.after = entry.after
        Object.assign(you, entry.pos)
        if (this.controller.view) this.controller.view.pos.copy(toWorld(you))
        this.session.receive(entry.scene)
        $('close').hidden = false
        dlg.oncancel = null
        dlg.close()
        this.activate()
      } catch (err) {
        button.disabled = false
        if ($('joinError')) $('joinError').textContent = err.message
      }
    }
  }
  scene() {
    return {
      layout: this.session.layout(),
      crew: crew.map(position),
      phase: job?.phase ?? 0,
      progress: job?.progress ?? 0,
      clock: sim,
    }
  }
  show() {
    if (visiting && !this.connected) {
      this.joinScreen()
      return
    }
    if (this.connected) {
      this.members()
      return
    }
    show(
      'Share Aether Isles',
      `
    <div class="room-panel">
      <p>Invite up to seven guests to walk, chat and suggest builds. Crew names and appearances are visible. Tasks, model answers and workspace access stay with you.</p>
      <label for="reach">Who can join?</label>
      <select id="reach"><option value="lan">Same Wi-Fi</option><option value="internet">Internet · Temporary link</option><option value="device">This device</option></select>
      <p id="reachInfo"></p>
      <button id="createInvite" class="primary">Create invitation</button>
      <small id="inviteError" role="alert"></small>
      <button id="offlineCopy" class="ghost">Download playable copy</button>
      <small>One offline HTML file with this layout and build queue. No live connection, messages, task history or model access.</small>
    </div>`,
    )
    const reach = $('reach'),
      start = $('createInvite'),
      err = $('inviteError')
    $('offlineCopy').onclick = async (e) => {
      const button = e.currentTarget
      button.disabled = true
      try {
        const layout = this.session.layout()
        for (const p of layout.projects) p.lead = 1 + ((p.lead - 1) % (crewData.length - 1))
        await downloadCopy(layout)
        button.textContent = 'Copy downloaded'
      } catch (error) {
        err.textContent = error.message
      } finally {
        button.disabled = false
      }
    }
    reach.onchange = () => ($('reachInfo').textContent = description[reach.value])
    reach.onchange()
    start.onclick = async () => {
      if (!this.session.ready) {
        err.textContent = 'Wait for the islands to load.'
        return
      }
      start.disabled = reach.disabled = true
      start.textContent = 'Creating link…'
      try {
        const state = await request({ op: 'sharing' })
        const { url } = state.url
          ? state
          : await request({ op: 'share', reach: reach.value, scene: this.scene() })
        this.activate(url)
        if (dlg.open && start.isConnected) this.members()
        else toast('Sharing is on · Open Share to see the link')
      } catch (e) {
        err.textContent = e.message
        start.disabled = reach.disabled = false
        start.textContent = 'Create invitation'
      }
    }
  }
  members() {
    show(
      visiting ? 'People here' : 'Sharing Aether Isles',
      `
    <div class="room-panel">
      ${visiting ? '' : '<label for="inviteUrl">Guest invitation</label><div class="between"><input id="inviteUrl" readonly><button class="primary" id="copyLink">Copy link</button></div><small>Only send this guest link. Keep the host tab and Clelie open. Anyone with the link can join.</small>'}
      <h3>People here</h3>
      <div id="participants"></div>
      <div id="suggestions"></div>
      <button class="ghost" id="endInvite">${visiting ? 'Leave room' : 'Stop sharing'}</button>
      <small id="roomError" role="alert"></small>
    </div>`,
    )
    if (!visiting) {
      $('inviteUrl').value = this.url
      if (this.url.startsWith('https:')) {
        const info = $('roomError')
        const check = async () => {
          if (!this.connected || !info.isConnected) return
          try {
            const status = await request({ op: 'sharing' })
            if (!status.url) {
              this.disconnect('Internet link ended')
              return
            }
            info.textContent = status.status
            if (status.checking) setTimeout(check, 2200)
          } catch {
            info.textContent = 'Could not verify this link.'
          }
        }
        check()
      }
      $('copyLink').onclick = async (e) => {
        const button = e.currentTarget,
          field = $('inviteUrl')
        field.select()
        try {
          await navigator.clipboard.writeText(this.url)
          button.textContent = 'Copied'
        } catch {
          button.textContent = 'Copy selected text'
        }
      }
    }
    this.roster()
    $('endInvite').onclick = async () => {
      try {
        if (visiting) await guestRequest({ op: 'leave', key: this.key })
        else await request({ op: 'unshare' })
        this.disconnect(visiting ? 'You left the room' : 'Sharing stopped')
      } catch (e) {
        if ($('roomError')) $('roomError').textContent = e.message
      }
    }
  }
  roster() {
    if (!$('participants')) return
    $('participants').replaceChildren()
    for (const player of this.players || []) {
      const tag = document.createElement('span')
      tag.className = 'badge'
      tag.textContent = player.name + (player.id === this.id ? ' · you' : '')
      $('participants').append(tag)
    }
    const suggestions = $('suggestions')
    suggestions.replaceChildren()
    if (visiting) return
    for (const entry of this.announcements) {
      const { site, plan, lead } = entry.note
      const btn = document.createElement('button')
      btn.textContent = entry.name + ' · Build ' + plans[plan].name + ' at ' + sites[site].name
      btn.disabled = !!sites[site].job
      btn.onclick = () => {
        if (sites[site].job) {
          toast('Plot is occupied')
          return
        }
        assign(sites[site], plans[plan], people[lead])
        this.announcements = this.announcements.filter((e) => e !== entry)
        dlg.close()
      }
      suggestions.append(btn)
    }
  }
  activate(url) {
    if (this.connected) return
    this.connected = true
    this.url = url
    if (!visiting) sessionStorage.setItem('sharing', location.pathname)
    this.button.classList.add('sharing')
    this.option = channel('room', 'Room', 'Message everyone here…', (text) => {
      if (this.send({ kind: 'chat', text })) $('msg').value = ''
    })
    if (!$('msg').value) {
      $('to').value = 'room'
      $('to').onchange({ target: $('to') })
      $('msg').blur()
    }
    this.tick()
  }
  disconnect(message) {
    this.connected = false
    clearTimeout(this.timer)
    if ($('to').value === 'room') {
      $('msg').value = ''
      select(0, false)
    }
    this.option?.remove()
    channels.delete('room')
    this.button.classList.remove('sharing')
    this.button.querySelector('span').textContent = visiting ? 'Rejoin' : 'Share'
    this.updatePlayers([])
    this.after = 0
    this.note = null
    this.key = null
    this.announcements = []
    if (!visiting) {
      sessionStorage.removeItem('sharing')
      if ($('endInvite')) dlg.close()
      toast(message)
    } else {
      show(message, '<p>The shared session has ended. Open a current invitation to join again.</p>')
      $('close').hidden = true
      dlg.oncancel = (e) => e.preventDefault()
    }
  }
  send(note) {
    if (!this.connected || this.note) {
      toast('Wait for the connection')
      return false
    }
    this.note = note
    return true
  }
  async tick() {
    if (!this.connected) return
    // Keep syncing positions while a follow-up message waits for the room cooldown.
    const note = performance.now() >= this.sendAfter ? this.note : null
    const packet = { pos: position(you), after: this.after, note }
    try {
      const state = visiting
        ? await guestRequest({ op: 'sync', key: this.key, ...packet })
        : await request({ op: 'publish', scene: this.scene(), ...packet })
      if (!this.connected) return
      if (state.ended) {
        this.disconnect('Sharing ended')
        return
      }
      if (note) this.sendAfter = performance.now() + state.noteIntervalMs
      if (state.scene) this.session.receive(state.scene)
      this.updatePlayers(state.players)
      for (const entry of state.messages) this.message(entry)
      this.failures = 0
    } catch (e) {
      if (!this.connected) return
      if (note) toast('Message not delivered · ' + e.message)
      if (++this.failures >= 5) {
        if (visiting) {
          this.disconnect('Connection lost')
          return
        }
        this.button.querySelector('span').textContent = 'Retrying…'
      }
    } finally {
      if (note) this.note = null
    }
    if (this.connected) this.timer = setTimeout(() => this.tick(), this.failures ? 850 : 145)
  }
  message(entry) {
    if (entry.seq <= this.after) return
    this.after = entry.seq
    const { name, note, from } = entry
    const label = from === this.id ? 'You' : name
    if (note.kind === 'chat') {
      log('Room · ' + label, note.text, tint[from % tint.length])
      const player = this.others.get(from)
      if (player) {
        player.speech = note.text
        player.until = performance.now() + 4800
      }
      if (from !== this.id) toast(label + ' · ' + note.text)
    } else {
      const text = label + ' suggested ' + plans[note.plan].name + ' at ' + sites[note.site].name
      log('Room', text)
      if (!visiting) {
        this.announcements.unshift(entry)
        this.announcements.length = Math.min(this.announcements.length, 8)
        this.roster()
        toast(text + ' · Review in Share')
      } else toast(text)
    }
  }
  updatePlayers(players) {
    const changed = this.players?.map((p) => p.id).join(',') !== players.map((p) => p.id).join(',')
    this.players = players
    if (this.connected)
      this.button.querySelector('span').textContent =
        (visiting ? 'Room' : 'Share') + ' · ' + players.length
    if (changed) this.roster()
    for (const [id, remote] of this.others) {
      if (players.some((p) => p.id === id)) continue
      remote.label.remove()
      remote.pin.remove()
      if (remote.actor) {
        remote.actor.root.visible = false
        this.pool.push(remote.actor)
      }
      this.others.delete(id)
      if (this.connected) log('Room', remote.name + ' left')
    }
    for (const { id, name, pos } of players) {
      if (id === this.id) continue
      if (!this.others.has(id)) {
        const label = document.createElement('button')
        label.className = 'landmark glass visitorTag'
        label.onclick = () => this.members()
        label.hidden = true
        $('walk').append(label)
        const pin = document.createElement('span')
        pin.className = 'guestPin'
        pin.textContent = name
        stage.append(pin)
        this.others.set(id, { name, label, pin })
        log('Room', name + ' joined')
      }
      const remote = this.others.get(id)
      remote.next = toWorld(pos)
      remote.pin.style.left = pos.x / 15.36 + '%'
      remote.pin.style.top = pos.y / 10.24 + '%'
    }
  }
  draw(view, dt, time) {
    for (const [id, p] of this.others) {
      if (!p.actor) {
        p.actor = this.pool.pop() || view.visitor(id, tint[id % tint.length])
        p.actor.root.visible = true
        p.actor.root.position.copy(p.next)
      }
      const v = p.actor.root.position,
        delta = p.next.clone().sub(v)
      const moving = delta.lengthSq() > 0.008
      if (moving) p.actor.body.rotation.y = Math.atan2(delta.x, delta.z)
      v.lerp(p.next, 1 - Math.exp(-12 * dt))
      p.actor.animate(dt, moving, time)
    }
  }
  labels(view) {
    for (const p of this.others.values()) {
      if (!p.actor) continue
      const head = p.actor.root.position.clone()
      head.y = 2.86
      const xy = view.project(head)
      p.label.hidden = !xy
      if (!xy) continue
      const talking = p.until > performance.now()
      p.label.classList.toggle('talking', talking)
      p.label.style.left = xy[0] * 100 + '%'
      p.label.style.top = xy[1] * 100 + '%'
      p.label.textContent = talking ? p.name + ' · ' + p.speech : p.name
    }
  }
}
