import { areas, ProposalRound, sectionLimit } from './proposal.js'

function deliver(owner, origin, changes) {
  if (owner.closed) return Promise.reject(Error('The review tab is closed.'))
  return new Promise((resolve, reject) => {
    const request = crypto.randomUUID()
    const finish = (error) => {
      clearTimeout(timer)
      removeEventListener('message', receipt)
      if (error) reject(Error(error))
      else resolve()
    }
    const receipt = ({ source, origin: sender, data }) => {
      if (
        source === owner &&
        sender === origin &&
        data?.type === 'clelie-receipt' &&
        data.request === request
      )
        finish(data.error)
    }
    const timer = setTimeout(
      () => finish('No receipt. Check the review tab before retrying.'),
      15000,
    )
    addEventListener('message', receipt)
    owner.postMessage({ type: 'clelie-proposal', request, changes }, origin)
  })
}

// Only a maintainer launch provides an opener. No token, file path, provider
// history, account details or GitHub action crosses this window boundary.
export function pairStudio() {
  const match = location.hash.match(/^#studio-(\d{4,5})$/)
  if (
    !match ||
    !window.opener ||
    window.isles.visiting ||
    !(window.aetherOnline || !window.aetherCopy)
  )
    return
  const origin = 'http://127.0.0.1:' + match[1]
  const owner = window.opener
  const ready = ({ origin: sender, source, data }) => {
    if (source !== owner || sender !== origin || data?.type !== 'clelie-section') return
    if (
      !Object.hasOwn(areas, data.area) ||
      typeof data.code !== 'string' ||
      data.code.length > sectionLimit
    )
      return
    if (window.isles.studio) return window.isles.studio.refresh(data)
    window.isles.studio = new Studio(
      data,
      (changes) => deliver(owner, origin, changes),
      data.automation
        ? () => {
            owner.postMessage({ type: 'clelie-focus' }, origin)
            owner.focus()
          }
        : null,
    )
    $('evolve').insertAdjacentHTML('afterend', '<button id="studio">Studio</button>')
    $('studio').onclick = () => window.isles.studio.show()
    if (!dlg.open) window.isles.studio.show()
  }
  addEventListener('message', ready)
  owner.postMessage({ type: 'clelie-ready' }, origin)
}

class Studio {
  constructor({ area, code, openSpec }, send, automation) {
    this.openSpec = openSpec
    this.automation = automation
    this.area = area
    this.original = code
    this.send = send
    this.goal = ''
    this.changes = []
    this.entries = []
  }

  refresh({ area, code, openSpec }) {
    if (area === this.area) this.openSpec = openSpec
    if (area !== this.area || code === this.original) return
    // The current round owns its source. Future drafts start from the new
    // section. Never discard a pending set of literal edits on a refresh.
    this.original = code
    if ($('studioSource')) $('studioSource').textContent = code
    this.status(
      this.running || this.changes.length
        ? 'Source updated. Check your pending edits against the refreshed diff.'
        : 'Source updated for the next draft.',
    )
  }

  fromTask(item) {
    if (this.running || this.sending) return toast('Finish the current draft first.')
    this.goal = item.text
    this.task = { id: item.id, pass: item.passes, notes: item.result }
    this.entries = []
    this.changes = []
    this.show()
  }

  show() {
    const joined = crew.filter((p) => p.characterId)
    const live = window.isles.characters?.live && joined.length
    const task = this.task
    show(
      'Crew Studio',
      `
      <div id="studioBody">
      ${this.automation ? '<button id="autoImprove" class="primary">Auto-improve in Crew Studio ↗</button><p>Choose a permanent task in the maintainer tab to have your crew test changes and open ready PRs.</p>' : ''}
      <h3>Manual review · ${areas[this.area][0]}</h3>
      <p>Draft source changes for a future release. Each joined model receives your goal, the selected game code and earlier edits. Calls may cost money. Proposed code never runs here.</p>
      ${
        task
          ? `<p>Task #${task.id} · Pass ${task.pass}. One joined model will challenge the proposed code and review any revision. A draft requires two joined models and a positive final review.</p>
      <details><summary>Task context shared with the crew</summary><textarea rows="4" maxlength="1800" id="taskContext"></textarea></details>
      <button class="ghost" id="clearTask">Start a separate proposal</button>`
          : ''
      }
      <p>Only the reviewed edits go to GitHub. You choose whether to submit the diff.</p>
      <details><summary>Source shared with the crew</summary><pre id="studioSource"></pre></details>
      <label for="goal">What should change?</label>
      <textarea maxlength="1000" rows="3" placeholder="Describe a change to this part of the game…" id="goal"></textarea>
      <button class="primary" id="writeCode"></button>
      <div id="draftProgress" role="status"></div>
      <button class="ghost" id="reviewCode" hidden>Send edits to my Mac for review</button>
      </div>`,
    )
    if (this.automation) $('autoImprove').onclick = this.automation
    $('studioSource').textContent = this.original
    $('goal').value = this.goal
    $('goal').disabled = this.running
    const invalidate = () => {
      this.changes = []
      this.entries = []
      this.status()
    }
    $('goal').oninput = (e) => {
      this.goal = e.target.value
      invalidate()
    }
    if (task) {
      const context = $('taskContext')
      if (task.notes.length > 1800)
        task.notes = task.notes.slice(0, 1150) + '\n… [excerpt] …\n' + task.notes.slice(-620)
      context.value = task.notes
      context.disabled = $('clearTask').disabled = this.running
      context.oninput = () => {
        task.notes = context.value
        invalidate()
      }
      $('clearTask').onclick = () => {
        this.task = null
        this.goal = ''
        invalidate()
        this.show()
      }
    }
    $('writeCode').textContent = this.running
      ? 'Stop proposal'
      : live
        ? task
          ? joined.length < 2
            ? 'Meet another model'
            : 'Draft and review · up to ' + (joined.length + 2) + ' calls'
          : 'Draft changes · ' + joined.length + ' model calls'
        : 'Meet models first'
    $('writeCode').onclick = () => {
      if (this.running) {
        this.stop = true
        this.controller.abort()
        this.status('Stopping. The current provider call may still use quota.')
        return
      }
      if (!live || (task && joined.length < 2))
        return $(window.isles.characters?.live ? 'characters' : 'models').click()
      this.run(joined)
    }
    $('reviewCode').onclick = async () => {
      if (this.running || this.sending || !this.changes.length) return
      this.sending = true
      this.status('Waiting for the review tab to confirm receipt…')
      try {
        await this.send(this.changes)
        this.changes = []
        this.status('Received on your Mac. Check the diff in the review tab.')
      } catch (error) {
        this.status(error.message + ' Your edits are still here.')
      } finally {
        this.sending = false
        this.status()
      }
    }
    this.status()
  }

  status(note) {
    if (note) this.entries.push(note)
    if (!$('draftProgress')) return
    $('draftProgress').textContent = this.entries.join('\n')
    $('writeCode').disabled = !!this.sending
    $('reviewCode').disabled = !!this.sending
    for (const id of ['goal', 'taskContext', 'clearTask'])
      if ($(id)) $(id).disabled = !!(this.running || this.sending)
    $('reviewCode').hidden = this.running || !this.changes.length
  }

  async run(joined) {
    if (!this.goal.trim()) return $('goal').focus()
    if (window.isles.characters.busy || this.running)
      return this.status('Wait for the current model request to finish.')
    this.running = true
    this.stop = false
    this.controller = new AbortController()
    this.entries = []
    this.changes = []
    this.show()
    try {
      const round = new ProposalRound({
        area: this.area,
        code: this.original,
        goal: this.goal,
        task: this.task,
        status: (note, person, action, edits) => {
          this.status(note)
          if (person) window.aetherOnline?.report(person, 'Studio', action, note, edits)
        },
        send: (data) => window.isles.characters.send(data, this.controller.signal),
        limit: joined.length + (this.task ? 2 : 0),
        cancelled: () => this.stop,
      })
      round.openSpec = this.openSpec
      const result = await round.draft(joined)
      this.changes = result?.changes || []
      if (!this.stop)
        this.status(this.changes.length ? 'Ready for your review.' : 'No change proposed.')
    } catch (e) {
      this.changes = []
      this.status(e instanceof SyntaxError ? 'Invalid review response. No edits sent.' : e.message)
    } finally {
      this.running = false
      if (this.stop) {
        this.changes = []
        this.status('Stopped. No edits sent.')
      }
      if (dlg.open && $('studioBody')) this.show()
      else toast('Open Studio to see the proposal.')
    }
  }
}
