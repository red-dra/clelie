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

// Model-supplied snippets are literal source, including HTML and Markdown.
export function renderEdits(container, edits) {
  for (const [index, { find, replace }] of edits.entries()) {
    const pair = node('div', '')
    pair.className = 'editPair'
    pair.append(node('strong', 'Edit ' + (index + 1) + ' of ' + edits.length))
    for (const [label, text, style] of [
      ['Before', find, 'removedLine'],
      ['After', replace, 'addedLine'],
    ]) {
      const block = node('div', '')
      block.className = style
      block.append(node('b', label), node('pre', text || (find ? '(removed)' : '(new)')))
      pair.append(block)
    }
    container.append(pair)
  }
}

// Keep source snippets literal, even if they contain HTML or Markdown.
function displayFile(content, file) {
  if (file.name.endsWith('.md')) return renderMarkdown(content, file.text)
  try {
    const data = JSON.parse(file.text)
    if (file.stage === '02-research') {
      content.append(
        node(
          'h3',
          data.focus ||
            (data.action === 'report'
              ? 'Prepare a report PR'
              : data.action === 'research'
                ? 'Source lookup'
                : 'Answer the task'),
        ),
      )
      if (data.planner) content.append(node('p', 'Planned by ' + data.planner))
      if (data.openspec?.files) {
        const spec = data.openspec
        content.append(node('h3', 'OpenSpec · ' + spec.id), node('p', spec.context.invariant))
        for (const [file, text] of Object.entries(spec.files)) {
          if (!file.endsWith('.md')) continue
          const artifact = node('details', '')
          artifact.append(node('summary', file), node('pre', text))
          content.append(artifact)
        }
        const evidence = data.verification
        if (evidence) {
          content.append(node('h3', 'Verification'), node('p', evidence.review),
            node('p', 'Lean ' + evidence.lean + ' · ' + evidence.test))
          const receipt = node('details', '')
          receipt.append(node('summary', 'Revision and checksums'), node('pre',
            'Revision · ' + evidence.revision + '\nFile · ' + evidence.file +
            '\nOpenSpec · ' + evidence.spec + '\nLean · ' + evidence.proof))
          content.append(receipt)
        } else content.append(node('p', 'No final verification recorded for this pass.'))
      }
      if (data.sources.length) {
        const sources = node('div', '')
        renderMarkdown(sources, data.sources.map((s) => '- ' + s).join('\n'))
        content.append(sources)
      }
      if (data.base) content.append(node('small', 'Base commit · ' + data.base))
      for (const excerpt of data.excerpts || []) {
        if (excerpt.results) {
          for (const result of excerpt.results) {
            const detail = node('details', '')
            detail.append(node('summary', result.title), node('pre', result.excerpt))
            content.append(detail)
          }
          continue
        }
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
        } else renderEdits(entry, change.edits)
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
        '<div class="briefHeader"><strong id="briefTitle">Direction and acceptance check</strong>' +
        '<button class="ghost" id="editBrief" aria-controls="briefPreview briefText" disabled>Edit Markdown</button></div>' +
        '<div id="briefPreview" aria-labelledby="briefTitle"></div>' +
        '<textarea aria-labelledby="briefTitle" id="briefText" rows="12" hidden></textarea>' +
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
      const preview = $('briefPreview'),
        edit = $('editBrief')
      const display = (editing) => {
        field.hidden = !editing
        preview.hidden = editing
        edit.textContent = editing ? 'Preview' : 'Edit Markdown'
        if (editing) field.focus()
        else renderMarkdown(preview, field.value)
      }
      edit.disabled = false
      edit.onclick = () => display(field.hidden)
      display(false)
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
      '<select aria-label="Completed pass" id="workPass"></select>' +
        '<p id="workPath"></p><nav id="fileSteps" aria-label="Stage"></nav><div id="fileBody"></div><div id="workDelivery"></div>',
    )
    const menu = $('workPass'),
      steps = $('fileSteps'),
      body = $('fileBody'),
      note = $('workNote'),
      delivery = $('workDelivery')
    const passes = this.board.local
      ? item.history.map((h) => h.pass)
      : Array.from({ length: item.passes }, (_, i) => i + 1)
    for (const pass of passes.reverse()) menu.add(new Option('Pass ' + pass, pass))
    let generation = 0
    const load = async () => {
      const current = ++generation
      steps.replaceChildren()
      body.replaceChildren()
      delivery.replaceChildren()
      delete delivery.dataset.reply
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
            delivery.replaceChildren()
            delete delivery.dataset.reply
            if (file.stage === '05-delivery' && result.delivery)
              this.delivery(delivery, result.delivery)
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

  delivery(container, result) {
    const repo = 'https://github.com/red-dra/clelie'
    container.replaceChildren()
    container.dataset.reply = result.reply
    if (result.pull) {
      const link = (text, path) => {
        const a = node('a', text)
        a.href = repo + path
        a.target = '_blank'
        a.rel = 'noopener noreferrer'
        container.append(a)
      }
      const pr = '/pull/' + result.pull
      link('View PR #' + result.pull + ' ↗', pr)
      if (result.commit)
        link('Commit ' + result.commit.slice(0, 7) + ' ↗', '/commit/' + result.commit)
      else link('View commits ↗', pr + '/commits')
    }
  }
}
