import { CrewPanel } from './crew.js'
import { TaskWorkspace, renderEdits } from './workspace.js'
import { hostCall } from './calls.js'
import { renderMarkdown } from './markdown.js'
import { skin } from './circuit.js'
import { requestsPull, taskReply } from './proposal.js'

const saveKey = 'clelie.islands.v1'

// Browser saves never contain account credentials, prompts, or chat history.
function browserSave() {
  const raw = localStorage.getItem(saveKey)
  if (!raw) return {}
  const data = JSON.parse(raw),
    layout = data.layout
  if (
    !Array.isArray(layout?.projects) ||
    layout.projects.length > sites.length ||
    typeof layout.auto !== 'boolean' ||
    !Number.isSafeInteger(data.revision)
  )
    throw new Error('Invalid saved islands.')
  const seen = new Set()
  for (const p of layout.projects) {
    if (
      !Number.isInteger(p.site) ||
      !sites[p.site] ||
      seen.has(p.site) ||
      !Number.isInteger(p.plan) ||
      !plans[p.plan] ||
      !Number.isSafeInteger(p.lead) ||
      p.lead < 1 ||
      typeof p.done !== 'boolean' ||
      typeof p.own !== 'boolean' ||
      (p.builder !== undefined && typeof p.builder !== 'string')
    )
      throw new Error('Invalid saved plot.')
    if (p.skin) p.skin = skin(p.skin)
    seen.add(p.site)
  }
  return data
}

export async function request(command, endpoint = 'board', signal) {
  return hostCall(command, signal, (data, connection) => post(data, endpoint, connection))
}

async function post(command, endpoint, signal) {
  const response = await fetch(endpoint, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(command),
    keepalive: ['save_isles', 'leave'].includes(command.op),
    signal: ['talk', 'character', 'design'].includes(command.op)
      ? signal
      : AbortSignal.timeout(
          command.op === 'chatgpt' ? 470000 : command.op === 'share' ? 36000 : command.op === 'deepseek' ? 16000 : 8000,
        ),
  })
  if (!response.ok) throw new Error('World server disconnected')
  const result = await response.json()
  if (result.error) throw Object.assign(new Error(result.error), { fatal: !result.unavailable })
  return result
}

// Serialize construction choices in queue order. Construction animations are
// local and replay from the beginning for unfinished buildings.
export class IslandSession {
  async restore() {
    try {
      const { layout, revision } = window.aetherOnline
        ? browserSave()
        : window.aetherCopy || (await request({ op: 'load_isles' }))
      this.revision = revision
      if (layout) {
        this.evolution?.restore(layout.evolution)
        this.place(layout)
        log('Town Square', 'Restored ' + layout.projects.length + ' projects')
        nextJob = sim + 25
        if (queue.length) start(queue.shift())
        else update()
      } else seedPlaza()
      this.saved = layout ? JSON.stringify(this.layout(true)) : null
      this.ready = true
      if (!layout && window.aetherOnline) this.remember()
    } catch (error) {
      if (window.aetherOnline) {
        this.temporary = true
        this.ready = true
        log('Saving unavailable', 'This session is temporary. ' + error.message)
      }
      toast('Local island only · ' + error.message)
      seedPlaza()
    }
  }
  // Both the journal and guest scene snapshots feed the same project objects.
  place(layout) {
    auto = layout.auto
    $('switch').setAttribute('aria-checked', String(auto))
    const existing = sites.map((s) => s.job)
    for (const s of sites) s.job = null
    job = null
    queue.length = outputs.length = 0
    for (const saved of layout.projects) {
      const s = sites[saved.site]
      const old = existing[s.id]
      const lead =
        crew.find((p) => p.characterId && p.characterId === saved.builder) ||
        people[saved.lead] ||
        crew[0]
      const j =
        old?.plan.id === saved.plan && old.lead === lead && old.own === saved.own
          ? old
          : project(s, plans[saved.plan], lead, saved.own)
      j.builder = saved.builder
      j.skin = saved.skin
      j.title = this.evolution?.state.designs[s.id]?.name
      s.job = j
      if (saved.done) {
        Object.assign(j, { phase: 4, progress: 1, completed: 0 })
        outputs.push(j)
      } else {
        j.phase = -1
        queue.push(j)
      }
    }
  }
  layout(privateIds = false) {
    const work = [...outputs, ...(job ? [job] : []), ...queue]
    return {
      auto,
      evolution: privateIds ? this.evolution?.state.snapshot() : undefined,
      projects: work.map((j) => ({
        site: j.site.id,
        plan: j.plan.id,
        skin: j.skin,
        lead: j.lead.id,
        builder: privateIds ? j.builder || j.lead.characterId : undefined,
        own: j.own,
        done: j.phase === 4,
      })),
    }
  }
  remember() {
    if (
      (window.aetherCopy && !window.aetherOnline) ||
      !this.ready ||
      this.temporary ||
      this.evolution?.applying
    )
      return
    if (this.saving) return this.saving
    this.saving = this.flush().finally(() => {
      this.saving = null
    })
    return this.saving
  }
  async flush() {
    try {
      for (;;) {
        const layout = this.layout(true)
        const data = JSON.stringify(layout)
        if (data === this.saved) break
        if (window.aetherOnline) {
          if (browserSave().revision !== this.revision)
            throw new Error('Another tab changed the islands. Reload before making changes.')
          const revision = (this.revision || 0) + 1
          localStorage.setItem(saveKey, JSON.stringify({ revision, layout }))
          this.revision = revision
        } else {
          const result = await request({ op: 'save_isles', revision: this.revision, layout })
          this.revision = result.revision
        }
        this.saved = data
        this.saveError = null
      }
    } catch (error) {
      this.saveError = error.message
      log('Island save failed', error.message)
      toast(error.message)
    }
  }
}

// Model output can select a known blueprint only. A player commits the
// proposal through the same construction queue as a manually chosen plan.
const proposalTitle = (site) => 'Aether Isles design for ' + site.name + '.'
function addProposalControl(item) {
  const site = sites.find((s) => item.text.startsWith(proposalTitle(s)))
  if (!site) return
  const match = item.result.trim().match(/(?:^|\n)Blueprint (\d+)$/i)
  const plan = match && plans[Number(match[1])]
  if (!plan) return
  const button = document.createElement('button')
  button.id = 'applyPlan'
  button.className = 'primary'
  button.disabled = !!site.job
  button.textContent = site.job
    ? site.name + ' is occupied'
    : 'Build ' + plan.name + ' at ' + site.name
  button.onclick = () => {
    if (site.job) return
    dlg.close()
    assign(site, plan, window.isles.characters?.actor(item.author) || crew[site.id % crew.length])
    log('Design by ' + item.author, plan.name + ' · ' + site.name)
  }
  $('answer').after(button)
}

// Same session/request summaries as F3. Counts are provider-reported.
// Context is estimated against the card's compaction threshold.
export class UsagePanel {
  constructor() {
    this.scope = 'session'
    $('activity').hidden = true
    $('activity').replaceChildren()
    $('list').insertAdjacentHTML(
      'beforebegin',
      `
      <div id="usageScope" role="group" aria-label="Usage period">
        <button data-scope="session">Session</button>
        <button data-scope="request">Request</button>
      </div>`,
    )
    $('activity').insertAdjacentHTML(
      'afterend',
      `
      <div id="usagePanel">
        <div class="usagePhase"><b>Connecting…</b><time></time></div>
        <div id="tokenTotals"></div>
        <div id="toolTotals"></div>
        <div id="usageModels" aria-label="Usage by model" tabindex="0"></div>
      </div>`,
    )
    for (const button of $('usageScope').children) {
      button.onclick = () => {
        this.scope = button.dataset.scope
        $('usageModels').scrollTop = 0
        if (this.board) this.render(this.board)
      }
    }
  }

  startCrew(refresh) {
    if (this.crew) return this.crew.reset()
    this.crew = new CrewPanel(this)
    if (!window.aetherOnline) this.crew.follow(request, refresh)
  }

  idle() {
    const display = {
      total: { tokens: {}, turns: 0, missing: 0, calls: 0 },
      agents: {},
      failed: 0,
      blocked: 0,
      waiting: [],
    }
    this.render({
      models: [],
      usage: {
        session: display,
        request: display,
        phase: 'Simulated crew',
        elapsed: 0,
        duration: 0,
      },
    })
  }

  enablePuter(refresh) {
    if ($('usagePeek')) return
    $('cam').insertAdjacentHTML(
      'afterend',
      '<button id="usagePeek" class="glass" title="View Puter usage">Usage</button>',
    )
    $('usagePanel').insertAdjacentHTML('afterbegin', '<div id="monthlyUsage"></div>')
    $('usagePeek').onclick = () => {
      show(
        'Puter usage',
        '<div id="usageDetail"></div><p>Monthly usage covers your Puter account. Session totals cover this game tab. Context shows the latest turn against each model’s window. Share compares tokens in the selected period.</p><p>≈ marks an estimate from text length when token counts are missing. Estimates exclude hidden tokens. A dash means the provider did not report a value.</p><button class="ghost" id="usageRefresh">Refresh allowance</button>',
      )
      $('usageRefresh').onclick = refresh
      // Move the actual live meters so switching scope or refreshing never
      // forks the state, even while a request is in flight.
      const tabs = $('usageScope'),
        panel = $('usagePanel')
      $('usageDetail').append(tabs, panel)
      dlg.addEventListener(
        'close',
        () => {
          $('list').before(tabs)
          $('activity').after(panel)
        },
        { once: true },
      )
      refresh()
    }
  }

  static count(meter, value, label) {
    if (!meter || meter.turns === meter.missing) return '—'
    const missing = label === 'Output' ? meter.missing : meter.missing_input ?? meter.missing
    if (missing === meter.turns && !value) return '—'
    return (meter.estimated ? '≈' : '') + value.toLocaleString() + (missing ? '+' : '')
  }

  static meter(label, used, limit, estimated = false) {
    const ratio = limit ? (used / limit) * 100 : 0
    const percent = !limit ? '—' : ratio > 0 && ratio < 1 ? '&lt;1%' : Math.round(ratio) + '%'
    const title = !limit
      ? 'Unavailable'
      : label === 'Puter · month'
        ? 'Account allowance used'
        : used.toLocaleString() + ' / ' + limit.toLocaleString() + ' tokens'
    const width = ratio > 0 ? 'max(3px,' + Math.min(100, ratio) + '%)' : '0%'
    return `<div class="usageBar" title="${title}">
      ${label}<span><i style="width:${width}"></i></span><b>${estimated && limit ? '≈' : ''}${percent}</b></div>`
  }

  render(board) {
    this.board = board
    const { usage, models } = board
    const { total, agents, failed, blocked } = usage[this.scope]
    for (const button of $('usageScope').children)
      button.setAttribute('aria-pressed', String(this.scope === button.dataset.scope))
    const seconds = this.scope === 'request' ? usage.duration : usage.elapsed
    const phase = $('usagePanel').querySelector('.usagePhase')
    const waiting = this.crew?.ids ?? usage.session.waiting
    const current = this.crew?.active[0]
    phase.classList.toggle('working', !!waiting.length || !!board.other_worker?.active)
    phase.querySelector('b').textContent = waiting.length
      ? waiting.length > 1
        ? waiting.length + ' models working'
        : (current?.phase || 'Thinking') + ' · ' + waiting[0]
      : this.crew?.offline
        ? 'Reconnecting…'
        : this.crew && usage.running
          ? 'Updating usage…'
          : (usage.phase || 'Idle') +
            (usage.owner ? ' · ' + usage.owner : '') +
            (usage.running && !usage.owner ? ' · ' + usage.running + ' running' : '')
    phase.querySelector('time').textContent =
      Math.floor(seconds / 60) + ':' + String(seconds % 60).padStart(2, '0')
    if (board.other_worker && !usage.running && !waiting.length) {
      const { port, active } = board.other_worker
      phase.querySelector('b').textContent =
        (active ? 'Task #' + active : 'Worker') + (port ? ' · Port ' + port : ' · Other window')
      phase.querySelector('time').textContent = 'Local usage'
    }
    const tokens = total.tokens
    const counts = [
      ['Input', tokens.input_tokens],
      ['Output', tokens.output_tokens],
      ['Cached', tokens.cached_input_tokens],
    ]
    $('tokenTotals').innerHTML = counts
      .map(
        ([label, value]) =>
          `<div><b>${label === 'Cached' && total.unknownCache ? '—' : UsagePanel.count(total, value, label)}</b>${label}</div>`,
      )
      .join('')
    const stats = [
      total.turns + ' turns',
      total.calls + ' tools',
      failed + ' errors',
      blocked + ' blocked',
    ]
    if (total.missing) stats.push(total.missing + ' missing usage')
    if (total.estimated) stats.push('≈ estimated')
    $('toolTotals').textContent = stats.join(' · ')
    const ids = Object.keys(agents)
    const listed =
      usage.contexts && this.scope === 'session'
        ? [...new Set([...models, ...ids])]
        : ids.length
          ? ids
          : models
    const visible = new Set([...waiting, ...listed])
    const rows = [...new Set([...waiting, ...(this.crew?.recent || []), ...listed])].filter((id) =>
      visible.has(id),
    )
    const sum = tokens.input_tokens + tokens.output_tokens
    const container = $('usageModels')
    if (usage.contexts) {
      const allowance = usage.allowance
      $('monthlyUsage').innerHTML = allowance
        ? UsagePanel.meter('Puter · month', allowance.used, allowance.limit)
        : allowance === null
          ? 'Puter · Monthly allowance unavailable'
          : 'Checking Puter allowance…'
      $('usagePeek').textContent =
        'Usage' +
        (allowance
          ? ' · ' + Math.round((100 * allowance.used) / allowance.limit) + '%'
          : sum
            ? ' · ' + UsagePanel.count(total, sum) + ' tok'
            : '')
    }
    const markup = rows
      .map((id) => {
        const agent = Object.hasOwn(agents, id) ? agents[id] : null
        const value = agent ? agent.tokens.input_tokens + agent.tokens.output_tokens : 0
        const name = window.isles.characters?.actor(id)?.name
        return `<div class="usageModel" data-active="${waiting.includes(id)}">
        <div class="usageName"><b title="${esc(id)}">${esc(name ? name + ' · ' + id : id)}</b>
        <span>${agent?.turns || 0}t · ${UsagePanel.count(agent, value)} tok</span></div>
        <div class="usageBars">
        ${UsagePanel.meter('Context', agent?.context || 0, usage.contexts ? usage.contexts.get(id) || 0 : agent?.threshold || 0, agent?.contextEstimated)}
        ${UsagePanel.meter('Share', value, sum, total.estimated)}
        </div></div>`
      })
      .join('')
    if (markup !== this.markup) {
      this.markup = markup
      container.innerHTML =
        markup ||
        (usage.contexts
          ? 'Choose models, then click Meet to see their meters.'
          : 'Open Models / Sign in to see live usage.')
    }
  }
}

const pending = (item) => item.status === 'queued' || item.status === 'permanent'

// Follow board::State::next. Drafting a brief never requires publication access.
function nextPull(items) {
  const next = items.filter(pending).sort((a, b) =>
    (a.status === 'permanent') - (b.status === 'permanent') ||
    (a.last_pass ?? -1) - (b.last_pass ?? -1) || a.id - b.id)[0]
  if (!next || (next.guided && !next.brief)) return
  if (requestsPull(next.text) || requestsPull(next.brief?.text)) return next
}

function taskStatus(item, board) {
  if (item.id === board.other_worker?.active) return 'running in another window'
  if (item.id === board.active) return board.running ? 'running' : 'stopping'
  if (board.library && item.status === 'done') {
    if (item.pulls?.length) return 'PR opened'
    return 'answered · no PR'
  }
  if (!pending(item)) return item.status
  if (board.other_worker) return 'queued in another window'
  if (!board.models.length) return 'needs models'
  return board.running ? 'queued' : 'worker off'
}

function budgetLabel(remaining) {
  if (remaining == null) return 'Until stopped'
  if (!remaining) return 'Last pass'
  return remaining + (remaining === 1 ? ' pass left' : ' passes left')
}

// Use the actual worker state for the board, HUD and activity panel. A saved
// permanent task can still be waiting for a crew or permission to make calls.
function workerStatus(b) {
  const waiting = b.items.filter(pending).length
  const reviews = b.items.filter((item) => item.status === 'review').length
  const continuous = b.items.some((item) => item.status === 'permanent')
  let label = b.message || 'Worker off'
  let hint = ''
  if (b.other_worker) {
    const { port, active } = b.other_worker
    const host = port ? 'port ' + port : 'another Clelie window'
    label = (active ? 'Task #' + active + ' running on ' : 'Worker on ') + host
    hint = 'View usage or stop work in that window. Finished passes appear here.'
  } else if (b.running) {
    label = b.progress || b.message
    hint = b.studio ? 'Reviewing game changes' : budgetLabel(b.remaining)
  } else if (b.active) {
    label = 'Stopping after the current call'
  } else if (waiting) {
    if (!b.models.length) hint = 'Connect models to start'
    else hint = continuous ? 'Choose Run until stopped to repeat' : 'Choose a run to start'
  }
  if (reviews)
    hint = [reviews + (reviews === 1 ? ' brief' : ' briefs') + ' to review', hint]
      .filter(Boolean)
      .join(' · ')
  return { waiting, reviews, continuous, label, hint, on: b.running || !!b.other_worker }
}

class ModelActivity {
  constructor(board) {
    this.board = board
    this.usage = new UsagePanel()
    window.isles.onPicker = () => {
      $('commit').insertAdjacentHTML(
        'afterend',
        '<button class="ghost" id="design">Ask models for a design</button>',
      )
      $('design').onclick = () => {
        const site = sites[Number($('plot').value)]
        const choices = plans.map((p) => p.id + ' = ' + p.name + ' (' + p.desc + ')').join('\n')
        board.show()
        $('taskText').value =
          proposalTitle(site) +
          ' Choose one of these blueprints. Give a short rationale, then end with a line containing only Blueprint N, replacing N with its number.\n' +
          choices
        $('feedback').textContent =
          'Add the design task. After a live pass, review the suggestion in Outputs.'
      }
    }
    $('activity').insertAdjacentHTML(
      'beforebegin',
      '<button id="liveActivity" hidden><b></b><small></small></button>',
    )
    $('liveActivity').onclick = () => board.show()
    document.addEventListener('click', (e) => {
      const result = e.target.closest('[data-result]')
      if (result) this.open(Number(result.dataset.result))
    })
    channel('models', 'Models', 'Draft a task for selected models…', (text) => {
      board.show()
      $('taskText').value = text
      $('taskText').focus()
      $('feedback').textContent = board.status?.on
        ? 'Adding will queue live work.'
        : 'Add your task, then start live work.'
    })
    if (!window.isles.characters?.live)
      for (const p of crew) p.row.querySelector('small').textContent = 'Sim'
  }
  open(id) {
    const item = modelOutputs.find((i) => i.id === id)
    if (!item) return
    show(
      'Model output',
      '<small id="byline"></small><h3 id="subject"></h3><div id="answer"></div><div id="workDelivery"></div><button class="ghost" id="returnBoard">Task board</button>',
    )
    $('byline').textContent =
      '#' + id + ' · ' + [item.author, ...item.peers].join(' + ') + ' · Pass ' + item.passes
    $('subject').textContent = item.text
    renderMarkdown($('answer'), item.result)
    if (item.delivery) this.board.workspace.delivery($('workDelivery'), item.delivery)
    addProposalControl(item)
    $('returnBoard').onclick = () => this.board.show()
    if (window.isles.studio) {
      $('returnBoard').insertAdjacentHTML(
        'beforebegin',
        '<button class="ghost" id="studioOutput">Prepare a PR from this task</button>',
      )
      $('studioOutput').onclick = () => window.isles.studio.fromTask(item)
    }
    if (window.isles.evolution) {
      $('returnBoard').insertAdjacentHTML(
        'beforebegin',
        '<button class="ghost" id="evolveOutput">Use this idea in Evolve</button>',
      )
      $('evolveOutput').onclick = () => window.isles.evolution.show(item.result)
    }
  }
  render(b, previous, status) {
    if (b.usage) this.usage.render(b)
    const task = b.items.find((item) => item.id === (b.active ?? b.other_worker?.active))
    const button = $('liveActivity')
    button.toggleAttribute('data-idle', !status.on)
    button.hidden = !status.on && !status.waiting && !b.active
    button.querySelector('b').textContent = task
      ? '#' + task.id + ' · ' + task.text
      : status.on
        ? 'Model worker'
        : 'Worker off · ' + status.waiting + ' waiting'
    button.querySelector('small').textContent =
      !b.running && status.label === 'Worker off' ? status.hint : status.label
    if (b.active && (previous?.active !== b.active || previous.progress !== b.progress)) {
      log('Task #' + b.active, b.progress || 'Started model work', '#79f5df')
    }
    const latest = b.items.filter((i) => i.result).sort((a, b) => b.last_pass - a.last_pass)
    const signature = latest.map((i) => [i.last_pass, i.delivery?.pull].join('/')).join(',')
    if (signature === this.signature) return
    this.signature = signature
    modelOutputs.splice(0, modelOutputs.length, ...latest)
    // A report is saved before GitHub replies. Update an already-open
    // delivery only if it still displays this exact pass.
    const panel = $('workDelivery')
    if (panel?.dataset.reply) {
      const receipt = latest.find(
        (i) => String(i.delivery?.reply) === panel.dataset.reply,
      )?.delivery
      if (receipt?.pull) this.board.workspace.delivery(panel, receipt)
    }
    if (previous) {
      const seen = new Set(previous.items.map((item) => item.last_pass))
      for (const item of latest.slice().reverse()) {
        if (seen.has(item.last_pass)) continue
        log(
          [item.author, ...item.peers].join(' + ') + ' · #' + item.id,
          'Pass ' + item.passes + ' ready in Outputs',
          '#79f5df',
        )
        const actor = window.isles.characters?.actor(item.author)
        if (actor) bubble(actor, 'Task #' + item.id + ' · Ready in Outputs', 6)
        toast((actor?.name || item.author) + ' · Task #' + item.id + ' ready in Outputs')
      }
    }
    feed()
  }
}

const reviewLabels = {
  pending: 'Awaiting GitHub',
  open: 'In review',
  approved: 'Approved',
  changes_requested: 'Changes requested',
  closed: 'Closed without merge',
  merged: 'Merged',
}

function pullLink(number, review) {
  const link = document.createElement('a')
  link.className = 'taskPR'
  link.href = 'https://github.com/red-dra/clelie/pull/' + number
  link.target = '_blank'
  link.rel = 'noopener noreferrer'
  const label =
    review?.decision === 'open' && review.note ? 'Open · Feedback' : reviewLabels[review?.decision]
  link.textContent = 'PR #' + number + (label ? ' · ' + label : '') + ' ↗'
  return link
}

function showFeedback(parent, review) {
  if (!review?.note) return
  const note = document.createElement('div')
  note.className = 'prFeedback'
  note.tabIndex = 0
  renderMarkdown(note, review.note)
  parent.append(note)
}

function renderContributions({ pulls = {}, points = {}, offline, checking } = {}, answersOnly) {
  const panel = $('contributions')
  const history = Object.entries(pulls).reverse()
  panel.hidden = !history.length
  if (panel.hidden) return
  const merged = history.filter(([, p]) => p.review.decision === 'merged').length
  panel.querySelector('summary').textContent =
    'Author points & reviews · ' + merged + ' merged' +
    (checking ? ' · Checking GitHub…' : offline ? ' · Showing cached reviews' : '')
  const refresh = $('refreshReviews')
  refresh.hidden = checking === undefined || answersOnly
  refresh.disabled = !!checking
  $('reviewStatus').textContent = offline
    ? checking === undefined
      ? 'This host needs an update for automatic public PR sync. Cached notes are available.'
      : 'Sync incomplete. Check GitHub access and refresh reviews.'
    : ''
  const name = (id) => window.isles.characters?.actor(id)?.name || id
  const scores = Object.entries(points).sort(([a, x], [b, y]) => y - x || name(a).localeCompare(name(b)))
  panel.querySelector('ol').replaceChildren(
    ...scores.map(([id, total]) => {
      const row = document.createElement('li')
      row.title = id
      row.textContent = name(id) + ' · ' + total + (total === 1 ? ' point' : ' points')
      return row
    }),
  )
  panel.querySelector('section').replaceChildren(
    ...history.map(([number, { authors, review }]) => {
      const row = document.createElement('div')
      row.append(pullLink(number, review), authors.map(name).join(', '))
      showFeedback(row, review)
      return row
    }),
  )
}

// The private host and the hosted browser game use the same board and output UI.
export class TaskBoard {
  constructor(ui) {
    this.local = window.aetherOnline?.tasks
    this.ui = ui
    this.button = ui.board
    this.button.onclick = () => this.show()
    this.activity = new ModelActivity(this)
    this.workspace = new TaskWorkspace(this)
    this.access = 'research'
    this.sequence = 0
    this.sync()
    setInterval(() => this.sync(), 1800)
  }

  inspect(command) {
    return this.local ? this.local.command(command) : request(command)
  }

  async sync(command = { op: 'read' }) {
    if (this.posting) return
    const revision = ++this.sequence
    this.posting = command.op !== 'read'
    try {
      const board = await this.inspect(command)
      if (revision !== this.sequence) return
      for (const item of board.items) {
        if (item.result) item.result = taskReply(item.result)
        if (item.discussion) item.discussion = taskReply(item.discussion)
      }
      this.status = workerStatus(board)
      this.activity.render(board, this.data, this.status)
      const reservationChanged = !!board.studio !== !!this.data?.studio
      this.data = board
      if (reservationChanged) window.isles.characters?.render()
      const jobs = board.crew_jobs?.some(j => j.status === 'running')
      this.button.classList.toggle('live', this.status.on || !!jobs)
      this.button.querySelector('span').textContent = this.status.reviews
        ? 'Tasks · Review'
        : this.status.on
          ? 'Tasks · On'
          : jobs ? 'Tasks · Jobs'
          : this.status.waiting
            ? 'Tasks · Off'
            : 'Tasks'
      this.ui.footer.textContent = this.status.on
        ? 'Live board · ' + this.status.label
        : jobs ? 'Background jobs running · Open Tasks to manage'
        : this.local
          ? board.models.length
            ? 'Live crew · Tasks off'
            : 'Simulated crew · Local browser saves'
          : window.isles.characters?.live
            ? 'Live chat uses provider quota · Tasks off'
            : 'Simulated world · Live worker off'
      if (this.visible()) this.refresh()
      return true
    } catch (error) {
      this.lastError = error.message
      this.ui.footer.textContent = 'Board unavailable · ' + error.message
      if (this.visible()) $('feedback').textContent = error.message
    } finally {
      if (revision === this.sequence) this.posting = false
    }
  }

  visible() {
    return this.ui.dialog.open && $('boardForm')
  }

  show() {
    this.ui.show(
      'Task board',
      `
            <div id="taskLayout"><div>
            <p>One-time tasks go first. The crew rotates through permanent tasks without a break between passes.</p>
            <form id="boardForm">
                <textarea id="taskText" placeholder="What should the crew work on?" aria-label="Task description" maxlength="1000" required></textarea>
                <label class="reviewOption"><input type="checkbox" id="reviewFirst"> Review a brief before work starts</label>
                <small id="briefCost" hidden>The brief takes an extra crew round and may cost money. Drafting and delivery each use one run slot. Edit and approve the brief here.</small>
                <div class="between">
                    <select id="kind" aria-label="Task type">
                        <option value="once">One-time</option><option value="permanent">Permanent</option>
                    </select>
                    <button id="saveTask" class="primary">Save task</button>
                </div>
            </form>
            <div class="worker">
                <h3>Work settings</h3>
                <div id="libraryPanel" hidden>
                  <label for="taskAccess">Crew access for this run</label>
                  <select id="taskAccess">
                    <option value="research">Research · Web &amp; project</option>
                    <option value="public_auto">Auto · Research &amp; open public PRs</option>
                    <option value="auto" disabled hidden>Auto · Private PRs only</option>
                    <option value="answers">Answers · No lookups</option>
                  </select>
                  <p id="accessNote"></p>
                  <p id="prNeeded" role="status" hidden></p>
                  <button id="chooseAuto" hidden>Choose Auto · public PRs</button>
                  <details id="librarySources">
                    <summary>Web &amp; project sources</summary>
                    <p><a href="https://github.com/red-dra/clelie" target="_blank" rel="noopener noreferrer">clelie ↗</a> · Game source, tests and reviewed PRs</p>
                    <p><a href="https://github.com/red-dra/clelie-play" target="_blank" rel="noopener noreferrer">clelie-play ↗</a> · Release guide and site, read only</p>
                    <p>The crew can search the web and read public pages. Exa receives search terms and page URLs. Keep private details out of searches.</p>
                    <p>Each model gets a temporary copy of committed code. Edits to this copy disappear after the request. Publishing a change still needs review.</p>
                    <p id="shellGuide" hidden>Commands start in the code copy. Ask the crew to save experiments in $WORK for this task or $SHARED for the whole crew. Packages and models can use disk space and GPU time. Up to four jobs can run for six hours each while the host is open. Parallel contributors have separate work folders. Web results from a contributor put the presenter’s shell in read-only mode. A public shell connection, even from a background job, limits the crew to offline inspection for the rest of that request. Use the stop controls in Tasks to cancel jobs. Closing this tab leaves them running.</p>
                    <p>Refer to earlier work by number, for example “Continue Tasks 7 and 8”. The crew receives the goals, briefs, results and PR records. Choose Auto before starting a run that should open reviewed PRs.</p>
                  </details>
                </div>
                <div id="runState" role="status"></div>
                <details id="roster"><summary></summary><p></p></details>
                <button id="boardJoin" class="ghost">Models / Sign in</button>
                <p id="budgetNote">${this.local ? 'Each pass sends the task, last answer and island details to your joined Puter models and may cost money. Closing or reloading stops future calls.' : 'Selected models receive the task, referenced task records and island snapshot. Tool use may add paid model calls. Work continues if you close this tab.'}</p>
                <button type="submit" form="boardForm" class="primary" id="assignRun" hidden></button>
                <div class="between" id="runOptions" hidden>
                  <button data-limit="1">Run 1 pass</button>
                  <button data-limit="5">Run 5 passes</button>
                  <button data-limit="0" class="primary">Run until stopped</button>
                </div>
                <button id="workToggle" hidden>Stop worker</button>
                <button id="skipTaskModel" class="ghost" hidden>Skip current model</button>
            </div>
            <div role="status" id="feedback"></div>
            ${this.local ? '<p id="storageNote">' + (this.local.temporary ? 'Saving unavailable. Tasks last until reload.' : 'Tasks and latest answers stay in this browser profile, even after sign-out. Archive removes them.') + '</p>' : ''}
            </div><div id="queuePanel"><h3>Queue &amp; results</h3>
              <details id="contributions" hidden>
                <summary></summary>
                <button type="button" class="ghost" id="refreshReviews" hidden>Refresh reviews</button>
                <div id="reviewStatus" role="status"></div>
                <p>Each author earns one point per merged PR. Independent review earns no points.</p>
                <ol></ol><section aria-label="Pull request history"></section>
              </details>
              <details id="shellJobs" hidden><summary></summary><ol></ol></details>
              <details id="taskLog" hidden><summary>Pass activity</summary><ol></ol></details>
              <div id="tasks"></div></div></div>`,
    )
    $('boardJoin').onclick = () =>
      $(this.local && window.isles.characters?.live ? 'characters' : 'models').click()
    $('refreshReviews').onclick = () => this.sync({ op: 'refresh_reviews' })
    $('chooseAuto').onclick = () => {
      this.access = 'public_auto'
      this.refresh()
    }
    $('taskAccess').onchange = () => {
      this.access = $('taskAccess').value
      this.refresh()
    }
    $('kind').onchange = $('taskText').oninput = () => this.refresh()
    $('reviewFirst').onchange = () => {
      $('briefCost').hidden = !$('reviewFirst').checked
      this.refresh()
    }
    $('boardForm').onsubmit = async (e) => {
      e.preventDefault()
      const text = $('taskText').value.trim()
      if (!text) return
      const field = $('taskText')
      const assign = e.submitter === $('assignRun')
      const mode = $('kind').value
      const guided = $('reviewFirst').checked
      if (
        (await this.sync({ op: 'add', text, mode, guided })) &&
        this.visible() &&
        field === $('taskText')
      ) {
        if (field.value.trim() === text) field.value = ''
        $('reviewFirst').checked = false
        $('briefCost').hidden = true
        if (assign && !this.status.on) {
          this.refresh()
          return this.run(guided || mode === 'once' ? 1 : null)
        }
        if ($('to').value === 'models' && $('msg').value.trim() === text) $('msg').value = ''
        $('feedback').textContent = this.status.on
          ? 'Added to the live queue'
          : this.local
            ? this.local.temporary
              ? 'Task added for this session'
              : 'Task saved in this browser'
            : 'Task saved to Town Square'
      }
    }
    for (const btn of $('runOptions').querySelectorAll('button')) {
      btn.onclick = () => this.run(Number(btn.dataset.limit) || null)
    }
    $('workToggle').onclick = async () => {
      // A control click while Stop is posting would otherwise be dropped.
      const controls = $('tasks').querySelectorAll('[data-action]')
      for (const button of controls) button.disabled = true
      try {
        await this.sync({ op: 'stop' })
      } finally {
        for (const button of controls) button.disabled = false
      }
    }
    $('tasks').onclick = (e) => {
      const btn = e.target.closest('[data-action]')
      if (!btn) return
      this.sync({ op: 'control', task: Number(btn.dataset.id), action: btn.dataset.action })
    }
    this.rendered = null
    if (this.data) this.refresh()
    this.sync()
  }

  run(limit) {
    $('feedback').textContent = ''
    if (this.data.library && !window.isles.studio && nextPull(this.data.items) &&
        (this.access !== 'public_auto' || !this.data.public_prs_supported || this.data.models.length < 2)) {
      $('prNeeded').scrollIntoView({ block: 'nearest' })
      return
    }
    return this.sync({
      op: 'start',
      limit,
      access: this.data.library && !window.isles.studio ? this.access : undefined,
      world: this.local ? undefined : window.isles.characters?.worldView(),
    })
  }

  renderJobs(b) {
    const jobs = b.crew_jobs || []
    const panel = $('shellJobs')
    panel.hidden = !jobs.length
    const jobsSignature = JSON.stringify(jobs)
    if (panel.jobsSignature !== jobsSignature) {
      panel.jobsSignature = jobsSignature
      const running = jobs.filter(j => j.status === 'running').length
      panel.querySelector('summary').textContent = 'Background jobs · ' + running + ' running'
      panel.querySelector('ol').replaceChildren(...jobs.map(job => {
        const li = document.createElement('li')
        const scope = job.task == null ? 'Chat' : 'Task #' + job.task
        li.textContent = scope + ' · ' + job.id.slice(0, 8) + ' · ' + job.status
        li.title = job.id
        if (job.status === 'running') {
          const stop = document.createElement('button')
          stop.type = 'button'
          stop.className = 'ghost'
          stop.textContent = 'Stop'
          stop.setAttribute('aria-label', 'Stop job ' + job.id.slice(0, 8))
          stop.onclick = () => this.sync({ op: 'stop_job', id: job.id })
          li.append(' ', stop)
        }
        return li
      }))
    }
  }

  renderLibrary(b, on, waiting) {
    const enabled = b.library && !window.isles.studio
    $('libraryPanel').hidden = !enabled
    const ahead =
      $('kind').value === 'once' ? b.items.some((item) => item.status === 'queued') : waiting
    $('assignRun').hidden =
      !enabled || on || ahead || !b.models.length || !$('taskText').value.trim()
    $('assignRun').textContent = $('reviewFirst').checked
      ? 'Assign & draft brief'
      : $('kind').value === 'once'
        ? 'Assign & run once'
        : 'Assign & repeat until stopped'
    if (!enabled) return
    const access = b.running ? b.access : this.access
    const next = !on && nextPull(b.items)
    const needsAuto = next && access !== 'public_auto'
    const blocked = !!next && (needsAuto || !b.public_prs_supported || b.models.length < 2)
    $('prNeeded').hidden = !blocked
    $('chooseAuto').hidden = !needsAuto || !b.public_prs_supported
    $('prNeeded').textContent = blocked
      ? 'Task #' + next.id + ' asks for a PR. ' +
        (!b.public_prs_supported ? 'Restart the updated host to enable public PRs.'
          : (needsAuto ? 'Choose Auto to allow a reviewed public PR. ' : '') +
            (b.models.length < 2 ? 'Select at least two models.' : 'Start with Run 1 pass.'))
      : ''
    for (const button of $('runOptions').querySelectorAll('button')) button.disabled = blocked
    $('taskAccess').querySelector('[value="public_auto"]').disabled = !b.public_prs_supported
    $('taskAccess').value = access
    $('taskAccess').disabled = on
    const note = $('accessNote')
    if (access === 'answers') {
      note.textContent = 'Answer using task context only. No web, files or commands.'
    } else if (!b.public_prs_supported) {
      note.textContent = 'This host supports research. Restart the updated host to enable public PRs.'
    } else if (access === 'research') {
      note.textContent = 'Search the web via Exa and read project files. No PRs. ' +
        (b.crew_commands_supported
          ? 'Run commands and tests in a temporary copy.'
          : b.crew_commands_supported === undefined
            ? 'Relaunch the updated host when ready to enable sandboxed commands.'
            : 'Sandboxed commands are unavailable on this host.')
    } else if (access === 'auto') {
      note.textContent = 'This run can only publish to a private repository.'
    } else {
      note.textContent =
        'The crew can use Exa for public searches. Reviewed changes and reports can become public on GitHub for any task in this run. ' +
        (b.models.length < 2
          ? 'Select at least two models to write and independently review PRs.'
          : 'The crew can open one PR per pass. You decide what to merge.')
    }
    const shell = b.crew_commands_supported && Array.isArray(b.crew_jobs)
    $('shellGuide').hidden = !shell
    if (shell && access !== 'answers') {
      note.textContent += ' Commands can use public HTTPS, install packages and save task or shared files.'
    }
    const log = b.log || []
    $('taskLog').hidden = !log.length
    const list = $('taskLog').querySelector('ol')
    const signature = JSON.stringify(log)
    if (list.logSignature !== signature) {
      list.logSignature = signature
      const open = new Set(
        [...list.querySelectorAll('details[open]')].map((entry) => entry.dataset.index),
      )
      list.replaceChildren(
        ...log
          .map((stage, index) => {
            const row = document.createElement('li')
            if (stage.edits) {
              const entry = document.createElement('details')
              const title = document.createElement('summary')
              title.textContent = stage.message + ' · View changes'
              entry.dataset.index = String(index)
              entry.open = open.has(entry.dataset.index)
              entry.append(title)
              renderEdits(entry, stage.edits)
              row.append(entry)
            } else row.textContent = stage
            return row
          })
          .reverse(),
      )
    }
  }

  refresh() {
    const b = this.data
    if (!b) return
    const { waiting, continuous, label, hint, on } = this.status
    const count = b.models.length
    this.renderJobs(b)
    this.renderLibrary(b, on, waiting)
    $('saveTask').textContent = on ? 'Queue task' : 'Save task'
    $('boardJoin').hidden = !!count || on
    $('boardJoin').textContent =
      this.local && window.isles.characters?.live ? 'Meet your models' : 'Models / Sign in'
    $('roster').hidden = !count || !!b.other_worker
    $('roster').querySelector('summary').textContent = this.local
      ? count + ' of ' + (window.aetherOnline.members?.length || 0) + ' models joined'
      : count + (count === 1 ? ' model selected' : ' models selected')
    $('roster').querySelector('p').textContent = b.models.join('  +  ')
    $('runOptions').hidden = on || !!b.active || !count || !waiting
    $('runOptions').querySelector('[data-limit="0"]').hidden = !!this.local && !continuous
    const activeJobs = b.crew_jobs?.some(job => job.status === 'running')
    $('workToggle').hidden = !b.running && !activeJobs
    $('workToggle').textContent = activeJobs
      ? (b.running ? 'Stop worker and jobs' : 'Stop all jobs')
      : 'Stop worker'
    $('skipTaskModel').hidden = !b.current_call
    $('skipTaskModel').onclick = () => this.sync({ op: 'skip_model', call: b.current_call })
    $('runState').textContent = [label, hint].filter(Boolean).join(' · ')
    const signature = JSON.stringify([b.items, b.active, b.running, b.other_worker, count, b.contributions])
    if (signature === this.rendered) return
    this.rendered = signature
    renderContributions(b.contributions, b.running && b.access === 'answers')
    const expanded = new Set(
      [...$('tasks').querySelectorAll('details[open]')].map((el) => el.dataset.id),
    )
    $('tasks').replaceChildren()
    for (const item of b.items.slice().reverse()) {
      const row = document.createElement('article')
      const summary = document.createElement('small')
      summary.textContent =
        '#' +
        item.id +
        ' · ' +
        (item.mode === 'once' ? 'one-time' : item.mode) +
        ' · ' +
        taskStatus(item, b) +
        ' · ' +
        item.passes +
        (item.passes === 1 ? ' pass' : ' passes')
      const title = document.createElement('h3')
      title.textContent = item.text
      row.append(summary, title)
      this.workspace.controls(row, item)
      for (const number of (item.pulls || []).slice().reverse()) {
        const review = b.contributions?.pulls[number]?.review
        row.append(pullLink(number, review))
        showFeedback(row, review)
      }
      if (item.result) {
        const detail = document.createElement('details')
        detail.dataset.id = item.id
        detail.open = expanded.has(String(item.id))
        detail.innerHTML = '<summary>Latest output</summary><div></div>'
        detail.querySelector('summary').textContent =
          'Latest output · ' + [item.author, ...item.peers].join(' + ')
        renderMarkdown(detail.lastChild, item.result)
        row.append(detail)
        const openResult = document.createElement('button')
        openResult.dataset.result = item.id
        openResult.textContent = 'View output'
        row.append(openResult)
        if (b.library && b.task_references_supported && item.status === 'done') {
          const follow = document.createElement('button')
          follow.textContent = 'Follow up'
          follow.onclick = () => {
            const field = $('taskText')
            const reference = 'Task #' + item.id
            if (field.value.trim()) {
              field.setRangeText(reference, field.selectionStart, field.selectionEnd, 'end')
            } else {
              field.value = 'Continue ' + reference + '. Check the prior result and finish the outstanding work.'
              $('kind').value = 'once'
            }
            this.refresh()
            field.focus()
            $('feedback').textContent = 'Review the task before assigning. Only Auto can publish a reviewed PR.'
          }
          row.append(follow)
        }
      }
      const controls = item.status === 'done' ? [] : [item.status === 'paused' ? 'resume' : 'pause']
      for (const action of [...controls, 'archive']) {
        const btn = document.createElement('button')
        btn.textContent = action
        btn.dataset.action = action
        btn.dataset.id = item.id
        row.append(btn)
      }
      $('tasks').append(row)
    }
  }
}
