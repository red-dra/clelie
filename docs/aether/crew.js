import { renderMarkdown } from './markdown.js'
import { renderEdits } from './workspace.js'

const labels = {
  contribution: 'Contribution',
  reply: 'Reply',
  ask: 'Question',
  handoff: 'Handoff',
  unavailable: 'Unavailable',
  retry: 'Retrying',
  answer: 'Answer',
  plan: 'Plan',
  approved: 'Approved',
  changes: 'Changes requested',
  proposal: 'Proposal',
  design: 'Design',
  pass: 'Passed',
}

function name(model) {
  return window.isles.characters?.actor(model)?.name || model
}

function describe(note) {
  return name(note.from) + (note.to ? ' → ' + name(note.to) : '') + ' · ' + labels[note.action]
}

function previewEdit({ find, replace }) {
  const before = find.split('\n')
  const after = replace.split('\n')
  let i = 0
  while (i < before.length && before[i] === after[i]) i++
  const line = (lines) => lines[i]?.trim().slice(0, 80)
  return (line(before) || '(new)') + ' → ' + (line(after) || '(removed)')
}

function workLabel(work, model) {
  return work.replace(' · ' + model + ' · ', ' · ')
}

// Reuse the original portraits, chat controls and roster indices. Only change
// visibility and display order, never the seating order used by the router.
export class CrewPanel {
  constructor(usage) {
    this.usage = usage
    this.active = []
    this.ids = []
    this.notes = []
    this.recent = []
    this.count = $('crew').parentElement.querySelector('.count')
    $('crew').insertAdjacentHTML(
      'beforebegin',
      `
      <div id="crewTools">
        <span id="crewState" role="status"></span>
        <button id="crewMode" aria-controls="crew"></button>
        <button id="crewLog">Live log ↗</button>
      </div>`,
    )
    $('crew').insertAdjacentHTML(
      'afterend',
      `
      <button id="crewLatest" hidden><b></b><span></span></button>`,
    )
    $('crewMode').onclick = () => {
      this.all = !this.all
      this.render()
    }
    $('crewLog').onclick = $('crewLatest').onclick = () => {
      show('Crew · Live log', '<div id="crewCurrent"></div><div id="crewNotes"></div>')
      this.log()
    }
    this.render()
  }

  reset() {
    this.notes = []
    this.recent = []
    this.update([])
  }

  begin(model, work) {
    const call = { model, work, phase: 'Thinking' }
    this.update([call, ...this.active])
    return () => this.update(this.active.filter((a) => a !== call))
  }

  publish(note) {
    this.update(this.active, [note])
  }

  async follow(request, refresh) {
    let after, timer
    for (;;) {
      try {
        const data = await request({ op: 'crew_activity', after })
        if (this.offline || after !== data.revision) {
          this.offline = false
          const changed = this.update(data.active, data.notes)
          if (after != null && !timer && (changed || data.notes.length)) {
            timer = setTimeout(() => {
              timer = null
              refresh()
            }, 100)
          }
          after = data.revision
          if (data.active.some((a) => a.draft)) {
            await new Promise((resolve) => setTimeout(resolve, 100))
          }
        }
      } catch {
        this.offline = true
        this.update([])
        await new Promise((resolve) => setTimeout(resolve, 2000))
      }
    }
  }

  update(active, notes = []) {
    const draftsOnly =
      !notes.length &&
      active.length &&
      active.length === this.active.length &&
      active.every(({ model, phase, work }, i) => {
        const old = this.active[i]
        return old.model === model && old.phase === phase && old.work === work
      })
    this.active = active
    if (draftsOnly) {
      this.renderDrafts()
      return false
    }
    for (const note of notes) {
      const message = note.message.length > 8193 ? note.message.slice(0, 8192) + '…' : note.message
      let snippet
      if (note.edits?.length) snippet = previewEdit(note.edits[0])
      else {
        const preview = document.createElement('div')
        renderMarkdown(preview, message.slice(0, 400))
        snippet = Array.from(preview.childNodes, (node) => node.textContent).join(' ')
      }
      this.notes.unshift({ at: Date.now(), ...note, message, title: describe(note), snippet })
    }
    this.notes.length = Math.min(40, this.notes.length)
    const ids = [...new Set(active.map((a) => a.model))]
    this.recent = [
      ...new Set([...ids, ...notes.map((n) => n.from).reverse(), ...this.recent]),
    ].slice(0, 100)
    const changed = ids.length !== this.ids.length || ids.some((id, i) => id !== this.ids[i])
    this.ids = ids
    if (changed && ids.length) {
      $('crew').scrollTop = 0
      $('usageModels').scrollTop = 0
    }
    this.render()
    if (this.usage.board) this.usage.render(this.usage.board)
    return changed
  }

  render() {
    const roster = window.isles.characters.roster.members
    const count = this.ids.length
    this.count.textContent = this.all ? roster.length : count
    $('crewMode').textContent = this.all ? 'Working only' : 'All ' + roster.length
    $('crewMode').setAttribute('aria-pressed', String(!!this.all))
    $('crewState').textContent = this.offline
      ? 'Reconnecting…'
      : count
        ? count + ' working'
        : 'No models working'
    $('crew').dataset.view = this.all ? 'all' : 'working'
    roster.forEach(({ model }, i) => {
      const row = crew[i].row
      const current = this.active.filter((a) => a.model === model)
      row.classList.toggle('working', !!current.length)
      row.style.order = current.length ? this.ids.indexOf(model) : roster.length
      const title = row.querySelector('small')
      title.textContent = model
      title.title = model
      let detail = row.querySelector('.crewPhase')
      if (!detail) {
        detail = document.createElement('div')
        detail.className = 'crewPhase'
        title.after(detail)
        detail.insertAdjacentHTML('afterend', '<div class="crewDraft"></div>')
      }
      detail.textContent =
        current.map((a) => a.phase + ' · ' + workLabel(a.work, model)).join(' / ') ||
        (this.offline ? 'Unknown' : 'Idle')
      detail.title = detail.textContent
      row.querySelector('.crewDraft').textContent = ''
    })
    const last = this.notes[0]
    $('crewLatest').hidden = !last
    if (last) {
      $('crewLatest').querySelector('b').textContent = last.title
      $('crewLatest').querySelector('span').textContent = last.snippet
    }
    this.renderDrafts()
  }

  renderDrafts() {
    for (const { model, draft } of this.active) {
      if (!draft) continue
      const row = window.isles.characters.actor(model)?.row
      if (row) row.querySelector('.crewDraft').textContent = draft.slice(-100)
    }
    this.log()
  }

  log() {
    const list = $('crewNotes')
    if (!list || !dlg.open) return
    $('crewCurrent').textContent =
      this.active
        .map(
          (a) =>
            name(a.model) +
            ' · ' +
            a.phase +
            ' · ' +
            workLabel(a.work, a.model) +
            (a.draft ? '\n' + a.draft : ''),
        )
        .join('\n') || $('crewState').textContent
    // Preserve open messages, scroll position and text selection as work arrives.
    const entries = this.notes.map((note) => {
      if (note.el) return note.el
      const entry = document.createElement('details')
      entry.innerHTML = '<summary><b></b><small></small><span></span></summary><div></div>'
      entry.querySelector('b').textContent = note.title
      const preview = entry.querySelector('span')
      preview.textContent = note.snippet
      if (note.edits?.length) {
        entry.className = 'editProposal'
        preview.textContent =
          note.edits.length +
          (note.edits.length === 1 ? ' edit' : ' edits') +
          ' · View changes · ' +
          note.snippet
      }
      const time = new Date(note.at).toLocaleTimeString()
      entry.querySelector('small').textContent = [
        time,
        workLabel(note.work, note.from),
        ...(name(note.from) === note.from ? [] : [note.from]),
      ].join(' · ')
      entry.ontoggle = () => {
        if (!entry.open) return
        const body = entry.querySelector('div')
        if (note.edits?.length) renderEdits(body, note.edits)
        else renderMarkdown(body, note.message)
        entry.ontoggle = null
      }
      note.el = entry
      return entry
    })
    const first = list.firstElementChild
    const offset = first ? entries.indexOf(first) : -1
    if (offset < 0) {
      list.replaceChildren(...entries)
      if (entries.length) entries[0].open = true
      const latest = list.querySelector('.editProposal')
      if (latest) latest.open = true
    } else if (offset) {
      list.prepend(...entries.slice(0, offset))
      while (list.childElementCount > entries.length) list.lastElementChild.remove()
      if (entries[0].classList.contains('editProposal') && list.scrollTop === 0)
        entries[0].open = true
    }
  }
}
