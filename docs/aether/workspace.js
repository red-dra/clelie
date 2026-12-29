import { renderMarkdown } from './markdown.js'

const stages = {
  '01-brief': 'Brief',
  '02-research': 'Research',
  '03-edit': 'Edits',
  '04-review': 'Review',
  '05-delivery': 'Delivery',
}
const node = (tag, text) => {
  const element = document.createElement(tag)
  element.textContent = text
  return element
}

// The download always contains the original artifact. Render snippets as
// literal text, even if they include HTML or Markdown.
function displayFile(content, file) {
  if (file.name.endsWith('.md')) return renderMarkdown(content, file.text)
  try {
    const data = JSON.parse(file.text)
    if (file.stage === '02-research') {
      content.append(
        node(
          'h3',
          data.focus || (data.action === 'research' ? 'Source lookup' : 'Answer the task'),
        ),
      )
      if (data.planner) content.append(node('p', 'Planned by ' + data.planner))
      if (data.sources.length) {
        const sources = node('div', '')
        renderMarkdown(sources, data.sources.map((s) => '- ' + s).join('\n'))
        content.append(sources)
      }
      if (data.base) content.append(node('small', 'Base commit · ' + data.base))
      for (const excerpt of data.excerpts || []) {
        const detail = node('details', '')
        const label = excerpt.path ? excerpt.path + ' · line ' + excerpt.line : excerpt.key
        detail.append(
          node('summary', label),
          node('pre', excerpt.text || (excerpt.missing ? 'No match' : 'Unavailable')),
        )
        content.append(detail)
      }
      content.append(node('h3', 'Library requests'))
      for (const call of data.calls) {
        const entry = node('div', '')
        entry.className = 'callRecord'
        entry.append(
          node('strong', stages[call.stage] + ' · ' + call.model),
          node('small', call.bytes.toLocaleString() + ' bytes'),
          node('p', [...call.inputs, ...call.references].join(' · ')),
        )
        content.append(entry)
      }
    } else
      for (const change of data) {
        const entry = node('div', '')
        entry.className = 'revision'
        entry.append(node('small', 'Revision ' + change.revision + ' · ' + change.model))
        if (file.stage === '04-review') {
          const verdict = node('strong', change.approved ? 'Approved' : 'Changes requested')
          verdict.className = change.approved ? 'accepted' : 'objection'
          entry.append(verdict, node('p', change.finding))
        } else
          for (const edit of change.edits) {
            const before = node('pre', edit.find),
              after = node('pre', edit.replace || '(removed)')
            before.className = 'removedLine'
            after.className = 'addedLine'
            entry.append(before, after)
          }
        content.append(entry)
      }
    const source = node('details', '')
    source.append(node('summary', 'View raw JSON'), node('pre', file.text))
    content.append(source)
  } catch {
    content.replaceChildren(node('pre', file.text))
  }
}

// The board owns all worker commands. Reading work files never starts a run.
export class TaskWorkspace {
  constructor(board) {
    this.board = board
    this.unsaved = new Map()
  }

  controls(row, item) {
    const add = (label, action, fn) => {
      const button = node('button', label)
      button.dataset.workspace = action
      button.onclick = fn
      row.append(button)
    }
    if (item.guided) {
      const label =
        item.status === 'review'
          ? 'Waiting for your review'
          : item.brief?.approved
            ? item.brief.reuse
              ? 'Standing brief'
              : 'Approved brief'
            : 'Brief first'
      row.append(node('div', label))
      row.lastChild.className = 'briefState'
      if (item.status === 'review') add('Review brief', 'review', () => this.brief(item))
      else if (item.brief?.approved && !['done', 'paused'].includes(item.status))
        add('Edit brief', 'brief', () => this.brief(item))
    }
    if (item.passes && (!this.board.local || item.history?.length))
      add('Work files', 'files', () => this.files(item))
  }

  show(item, title, body) {
    this.board.ui.show(
      title + ' · #' + item.id,
      '<section id="taskWork"><button class="ghost" id="toTasks">← Tasks</button><h3 id="workGoal"></h3>' +
        body +
        '<p role="status" id="workNote"></p></section>',
    )
    $('toTasks').onclick = () => this.board.show()
    $('workGoal').textContent = item.text
    return $('taskWork')
  }

  async brief(item) {
    const board = this.board,
      pending = !item.brief.approved
    const panel = this.show(
      item,
      pending ? 'Review brief' : 'Approved brief',
      '<small id="briefBy"></small><p id="briefPath"></p>' +
        '<label for="briefText">Direction and acceptance check</label>' +
        '<textarea id="briefText" rows="9" disabled></textarea>' +
        '<label class="reviewOption" hidden id="reuseRow"><input type="checkbox" id="reuseBrief"> Reuse this brief for future passes</label>' +
        '<p id="reviewHint"></p><button class="primary" id="approveBrief" hidden>Approve &amp; queue</button>' +
        '<button id="replan" class="ghost">Queue a new brief</button>',
    )
    const field = $('briefText'),
      note = $('workNote')
    const key = item.id + '-' + item.revision
    const params = { task: item.id, revision: item.revision }
    const decide = async (data) => {
      if (this.board.posting) return
      const ok = await board.sync({ op: 'decide', ...params, ...data })
      if (!ok) {
        note.textContent = board.lastError || 'Check the task and try again.'
        return
      }
      this.unsaved.delete(key)
      if (!panel.isConnected) return
      board.show()
      $('feedback').textContent = board.status.on
        ? 'Queued for the running crew.'
        : 'Queued. Choose a run to continue.'
    }
    $('briefBy').textContent = 'Brief by ' + [item.brief.author, ...item.brief.peers].join(' + ')
    $('replan').onclick = () => decide({})
    $('reviewHint').textContent = board.status.on
      ? 'Queued work can use the running crew’s access and paid quota immediately.'
      : 'Choose Run on the board when you are ready.' +
        (board.data.library ? ' GitHub access follows your run settings.' : '')
    try {
      const { text, path } = pending ? await board.inspect({ op: 'draft', ...params }) : item.brief
      if (!panel.isConnected) return
      $('briefPath').textContent =
        path || (board.local ? 'Saved in this browser' : 'Approved in this world')
      const saved = this.unsaved.get(key)
      field.value = saved?.original === text ? saved.value : text
      field.disabled = false
      const approve = $('approveBrief')
      if (!pending) approve.textContent = 'Save revised brief'
      $('reuseBrief').checked = item.brief.reuse
      $('reuseRow').hidden = item.mode !== 'permanent'
      approve.hidden = false
      const update = () => {
        const bytes = new TextEncoder().encode(field.value.trim()).length
        approve.disabled = !bytes || bytes > 6000
        note.textContent = bytes + ' / 6,000 bytes'
      }
      field.oninput = () => {
        this.unsaved.set(key, { original: text, value: field.value })
        update()
      }
      update()
      approve.onclick = () =>
        decide({ original: text, text: field.value.trim(), reuse: $('reuseBrief').checked })
    } catch (error) {
      note.textContent = error.message
    }
  }

  files(item) {
    const panel = this.show(
      item,
      'Work files',
      '<div class="between"><select aria-label="Completed pass" id="workPass"></select><button id="saveFile" class="ghost" disabled>Download file ↓</button></div>' +
        '<p id="workPath"></p><nav id="fileSteps" aria-label="Stage"></nav><div id="fileBody"></div>',
    )
    const menu = $('workPass'),
      steps = $('fileSteps'),
      body = $('fileBody'),
      note = $('workNote'),
      save = $('saveFile')
    const passes = this.board.local
      ? item.history.map((h) => h.pass)
      : Array.from({ length: item.passes }, (_, i) => i + 1)
    for (const pass of passes.reverse()) menu.add(new Option('Pass ' + pass, pass))
    let generation = 0
    const load = async () => {
      const current = ++generation
      steps.replaceChildren()
      body.replaceChildren()
      save.disabled = true
      note.textContent = 'Loading…'
      try {
        const pass = Number(menu.value)
        const result = await this.board.inspect({ op: 'files', task: item.id, pass })
        if (!panel.isConnected || current !== generation) return
        $('workPath').textContent = result.path || 'Last five passes in this browser'
        note.textContent = result.files.length
          ? this.board.local
            ? 'Private to this browser profile.'
            : 'Private copies can include source code. Check GitHub for current PR status.'
          : 'No files saved for this pass. See the task’s latest output.'
        for (const file of result.files) {
          const tab = node('button', stages[file.stage] || file.stage)
          tab.onclick = () => {
            for (const t of steps.children) t.setAttribute('aria-pressed', String(t === tab))
            body.replaceChildren(node('small', file.stage + '/output/' + file.name))
            const content = node('div', '')
            body.append(content)
            displayFile(content, file)
            save.disabled = false
            save.onclick = () => {
              const link = document.createElement('a')
              link.href = URL.createObjectURL(new Blob([file.text], { type: 'text/plain' }))
              link.download = 'task-' + item.id + '-pass-' + pass + '-' + file.name
              link.click()
              setTimeout(() => URL.revokeObjectURL(link.href), 1000)
            }
          }
          steps.append(tab)
        }
        steps.lastElementChild?.click()
      } catch (error) {
        if (current === generation) note.textContent = error.message
      }
    }
    menu.onchange = load
    load()
  }
}
