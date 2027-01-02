// Hosted game only. The Mac host uses the Town Square journal. Neither the
// worker nor its budget is ever restored from storage.
const key = 'clelie.tasks.v1'
const ready = (item) =>
  item.brief && !item.brief.approved ? 'review' : item.mode === 'once' ? 'queued' : 'permanent'
const validBrief = (text) =>
  typeof text === 'string' && text.trim() && new TextEncoder().encode(text).length <= 6000

// Browser-only tasks have no journal or publication receipts. Carry a
// bounded view of the latest answer and leave the stored original intact.
export function taskExcerpt(text) {
  const chars = Array.from(text)
  if (chars.length <= 1200) return text
  const middle = chars.slice(300, -480).join('').split('\n')
  const evidence = middle
    .filter((line) => /\b(next|blocked|verified|pending|failed|remaining|tests?)\b/i.test(line))
    .slice(-2)
    .map((line) => Array.from(line).slice(0, 190).join(''))
  return [chars.slice(0, 300).join(''), ...evidence, chars.slice(-480).join('')].join('\n[…]\n')
}

export function nextTask(items) {
  return items
    .filter((t) => t.status === 'queued' || t.status === 'permanent')
    .sort((a, b) => (a.status === 'permanent') - (b.status === 'permanent') ||
      a.last_pass - b.last_pass || a.id - b.id)[0]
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
              (!t.history ||
                (Array.isArray(t.history) &&
                  t.history.length <= 5 &&
                  t.history.every(
                    (h) =>
                      Number.isSafeInteger(h?.pass) &&
                      h.pass >= 1 &&
                      h.pass <= t.passes &&
                      (typeof h.text === 'string' || h.pass === t.passes) &&
                      (!h.brief || validBrief(h.brief)),
                  ))) &&
              (!t.brief ||
                (t.guided &&
                  validBrief(t.brief.text) &&
                  typeof t.brief.author === 'string' &&
                  Array.isArray(t.brief.peers) &&
                  typeof t.brief.approved === 'boolean')) &&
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
    if (['draft', 'files'].includes(cmd.op)) {
      this.checkRevision()
      const item = this.state.items.find((t) => t.id === cmd.task)
      if (!item) throw Error('Task unavailable.')
      if (cmd.op === 'draft') {
        if (item.status !== 'review' || item.revision !== cmd.revision)
          throw Error('Brief changed. Reopen it.')
        return { text: item.brief.text }
      }
      const saved = item.history?.find((h) => h.pass === cmd.pass)
      if (!saved) throw Error('This pass predates saved work files.')
      return {
        files: [
          ...(saved.brief ? [{ stage: '01-brief', name: 'approved.md', text: saved.brief }] : []),
          { stage: '05-delivery', name: 'result.md', text: saved.text ?? item.result },
        ],
      }
    }
    if (cmd.op === 'start') await this.start(cmd.limit)
    if (cmd.op === 'stop') this.stop('Stopped')
    if (['add', 'control', 'decide'].includes(cmd.op)) {
      const next = structuredClone(this.state)
      if (cmd.op === 'add') {
        if (!cmd.text.trim() || cmd.text.length > 1000 || !['once', 'permanent'].includes(cmd.mode))
          throw new Error('Enter a task up to 1000 characters.')
        const item = {
          id: ++next.serial,
          text: cmd.text,
          mode: cmd.mode,
          guided: cmd.guided === true,
          passes: 0,
          last_pass: 0,
          available: 0,
        }
        item.status = ready(item)
        next.items.push(item)
      } else {
        const task = next.items.find((i) => i.id === cmd.task)
        if (!task) throw new Error('Task unavailable.')
        if (cmd.op === 'decide') {
          if (this.active === task.id)
            throw Error('Wait for this task to stop before revising its brief.')
          if (
            !task.guided ||
            task.revision !== cmd.revision ||
            !task.brief ||
            ['paused', 'done'].includes(task.status)
          )
            throw Error('Task changed. Reopen the brief.')
          if (cmd.text == null) task.brief = null
          else {
            if (cmd.original !== task.brief.text || !validBrief(cmd.text))
              throw Error('Check the brief and try again.')
            task.brief = {
              ...task.brief,
              text: cmd.text.trim(),
              approved: true,
              reuse: task.mode === 'permanent' && cmd.reuse === true,
            }
          }
          task.status = ready(task)
          task.available = 0
        } else if (cmd.action === 'archive') next.items = next.items.filter((i) => i !== task)
        else task.status = cmd.action === 'pause' ? 'paused' : ready(task)
        task.revision = ++next.serial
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
    const task = nextTask(this.state.items)
    if (!task) {
      if (this.remaining == null && this.state.items.some((t) => t.mode === 'permanent'))
        this.message = 'Waiting for work'
      else this.stop('Queue complete')
      return
    }
    this.active = task.id
    this.message = 'Working on #' + task.id
    this.cancelled = false
    if (this.remaining != null) this.remaining--
    this.progress = task.guided && !task.brief ? 'Drafting a brief' : 'Asking your crew'
    this.pass(task)
  }

  async pass(task) {
    try {
      const reply = await this.provider.task(task, () => this.running && !this.cancelled)
      if (!this.running || this.cancelled) return
      const next = structuredClone(this.state)
      const item = next.items.find((i) => i.id === task.id)
      const author = this.provider.members[reply.slot].model
      item.revision = ++next.serial
      if (item.guided && !item.brief) {
        if (!validBrief(reply.text)) throw Error('Expected a brief up to 6,000 bytes.')
        item.brief = { text: reply.text, author, peers: reply.peers, approved: false, reuse: false }
        item.status = 'review'
        this.save(next)
        this.message = 'Brief ready · Review task #' + item.id
        if (!nextTask(next.items) &&
            (this.remaining != null || !next.items.some((t) => t.mode === 'permanent')))
          this.stop(this.message)
        return
      }
      // The newest output already lives in result. Only copy it when it
      // becomes history, keeping the browser save small for one-time tasks.
      if (item.history?.length) item.history.at(-1).text = item.result
      item.history = [
        ...(item.history || []),
        { pass: item.passes + 1, brief: item.brief?.text },
      ].slice(-5)
      if (item.mode === 'permanent' && !item.brief?.reuse) item.brief = null
      Object.assign(item, {
        result: reply.text,
        author,
        peers: reply.peers,
        last_pass: item.revision,
        passes: item.passes + 1,
        available: 0, // Keep old saves readable. Scheduling no longer uses wall time.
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
      // Yield to Stop and other controls, even if a provider resolves
      // synchronously. The next sync checks the lock, budget and queue.
      setTimeout(() => this.provider.board.sync(), 0)
    }
  }
}
