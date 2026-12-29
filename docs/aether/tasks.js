// Hosted game only. The Mac host uses the Town Square journal. Neither the
// worker nor its budget is ever restored from storage.
const key = 'clelie.tasks.v1'
const ready = (item) => (item.mode === 'once' ? 'queued' : 'permanent')

export function nextTask(items, now) {
  return (
    items.find((t) => t.status === 'queued') ||
    items
      .filter((t) => t.status === 'permanent' && t.available <= now)
      .sort((a, b) => a.last_pass - b.last_pass)[0]
  )
}

export class BrowserTasks {
  constructor(provider) {
    this.provider = provider
    this.message = 'Worker off'
    this.running = false
    this.state = { items: [], serial: 0 }
    try {
      this.saved = localStorage.getItem(key)
      if (this.saved) {
        const state = JSON.parse(this.saved)
        if (
          !Number.isSafeInteger(state.serial) ||
          !Array.isArray(state.items) ||
          !state.items.every(
            (t) =>
              Number.isSafeInteger(t?.id) &&
              typeof t.text === 'string' &&
              ['once', 'permanent'].includes(t.mode) &&
              [ready(t), 'done', 'paused'].includes(t.status) &&
              Number.isSafeInteger(t.passes) &&
              Number.isSafeInteger(t.last_pass) &&
              Number.isSafeInteger(t.available) &&
              (!t.result ||
                (typeof t.result === 'string' &&
                  typeof t.author === 'string' &&
                  Array.isArray(t.peers) &&
                  t.peers.every((s) => typeof s === 'string'))),
          )
        )
          throw new Error('Invalid tasks')
        this.state = state
      }
    } catch {
      this.temporary = true
    }
  }

  get models() {
    return (this.provider.members || []).filter((m) => m.id).map((m) => m.model)
  }

  // A stale tab must never pick up someone else's tasks and start paid turns.
  checkRevision() {
    if (!this.temporary && localStorage.getItem(key) !== this.saved)
      throw new Error('Tasks changed in another tab. Reload to see them.')
  }

  save(state) {
    this.checkRevision()
    if (!this.temporary) {
      const data = JSON.stringify(state)
      localStorage.setItem(key, data)
      this.saved = data
    }
    this.state = state
  }

  stop(reason) {
    this.running = false
    this.message = reason
    this.release?.()
    this.release = null
  }

  async start(limit) {
    if (this.running || this.active) throw new Error('Wait for the current worker to stop.')
    if (!this.models.length) throw new Error('Meet your models first.')
    if (![1, 5, null].includes(limit)) throw new Error('Choose a worker budget.')
    this.checkRevision()
    if (!navigator.locks)
      throw new Error('This browser cannot prevent duplicate workers. Try another browser.')
    await new Promise((resolve, reject) => {
      navigator.locks
        .request(key, { ifAvailable: true }, (lock) => {
          if (!lock) throw new Error('Stop the worker in the other tab first.')
          this.checkRevision()
          this.running = true
          this.remaining = limit
          this.message = 'Starting'
          resolve()
          return new Promise((release) => (this.release = release))
        })
        .catch(reject)
    })
  }

  async command(cmd) {
    if (cmd.op === 'start') await this.start(cmd.limit)
    if (cmd.op === 'stop') this.stop('Stopped')
    if (cmd.op === 'add' || cmd.op === 'control') {
      const next = structuredClone(this.state)
      if (cmd.op === 'add') {
        if (!cmd.text.trim() || cmd.text.length > 1000 || !['once', 'permanent'].includes(cmd.mode))
          throw new Error('Enter a task up to 1000 characters.')
        const item = {
          id: ++next.serial,
          text: cmd.text,
          mode: cmd.mode,
          passes: 0,
          last_pass: 0,
          available: 0,
        }
        item.status = ready(item)
        next.items.push(item)
      } else {
        const task = next.items.find((i) => i.id === cmd.task)
        if (!task) throw new Error('Task unavailable.')
        if (cmd.action === 'archive') next.items = next.items.filter((i) => i !== task)
        else task.status = cmd.action === 'pause' ? 'paused' : ready(task)
        if (this.active === task.id) this.cancelled = true
      }
      this.save(next)
      if (!this.running && (cmd.op === 'add' || cmd.action === 'resume'))
        this.message = 'Worker off'
    }
    if (this.running && !this.active) {
      try {
        this.tick()
      } catch (e) {
        this.stop(e.message)
      }
    }
    const { running, remaining, active, message, progress, models } = this
    return { items: this.state.items, running, remaining, active, message, progress, models }
  }

  tick() {
    this.checkRevision()
    if (!this.models.length) return this.stop('Meet your models first.')
    if (window.isles.characters.busy) {
      this.message = 'Waiting for the crew'
      return
    }
    const now = Date.now()
    const task = nextTask(this.state.items, now)
    if (!task) {
      const next = this.state.items.reduce(
        (time, t) => (t.status === 'permanent' ? Math.min(time, t.available) : time),
        Infinity,
      )
      if (next === Infinity) this.stop('Queue complete')
      else this.message = 'Next permanent pass in ' + Math.ceil((next - now) / 1000) + 's'
      return
    }
    this.active = task.id
    this.message = 'Working on #' + task.id
    this.cancelled = false
    if (this.remaining != null) this.remaining--
    this.progress = 'Asking your crew'
    this.pass(task)
  }

  async pass(task) {
    try {
      const reply = await this.provider.task(task, () => this.running && !this.cancelled)
      if (!this.running || this.cancelled) return
      const next = structuredClone(this.state)
      const item = next.items.find((i) => i.id === task.id)
      Object.assign(item, {
        result: reply.text,
        author: this.provider.members[reply.slot].model,
        peers: reply.peers,
        last_pass: ++next.serial,
        passes: item.passes + 1,
        available: Date.now() + 60000,
        status: item.mode === 'once' ? 'done' : 'permanent',
      })
      this.save(next)
      for (const e of reply.exchanges) log(e.from + ' · ' + e.action, e.message)
      this.message = 'Pass complete'
    } catch (e) {
      if (this.running && !this.cancelled) this.stop('Worker stopped · ' + e.message)
    } finally {
      if (this.running && this.remaining === 0) this.stop('Pass budget reached')
      this.progress = null
      this.active = null
      this.provider.board.sync()
    }
  }
}
