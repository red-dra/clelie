const el = (id) => document.getElementById(id)
const status = (text) => (el('status').textContent = text)
let game, origin, draft, notice, selectedArea
async function api(path, data) {
  const response = await fetch(
    path,
    data
      ? {
          method: 'POST',
          headers: { 'content-type': 'application/json' },
          body: JSON.stringify(data),
        }
      : {},
  )
  const result = await response.json()
  if (!response.ok) throw Error(result.error)
  return result
}
const { areas, localHost, automation, failover } = await api('setup')
if (!failover) {
  status(
    'This session uses the old model timeout. Open Crew Studio.command again to use model failover.',
  )
  throw Error('Old Studio session.')
}
for (const [area, name] of areas) el('area').add(new Option(name, area))
function openGame(url) {
  if (!url) return
  url.hash = 'studio-' + location.port
  selectedArea = el('area').value
  game = window.open(url, '_blank')
  clearTimeout(notice)
  if (game)
    notice = setTimeout(
      () =>
        status('No connection yet. Use a game build with Crew Studio support and allow popups.'),
      16000,
    )
  origin = url.origin
  el('review').hidden = true
  draft = null
  status(game ? 'Waiting for your game…' : 'Allow the game to open in a new tab.')
}
el('launch').disabled = el('mac').disabled = false
function openMac(host) {
  const url = URL.parse(host)
  if (
    url?.protocol !== 'http:' ||
    url.hostname !== '127.0.0.1' ||
    !url.port ||
    url.username ||
    url.password ||
    !/^\/[0-9a-f-]{36}\/$/.test(url.pathname)
  )
    return status('Enter the private loopback URL from Clelie on this Mac.')
  openGame(url)
}
el('mac').onclick = () => openMac(el('host').value)
if (localHost) {
  el('launch').textContent = 'Open local game ↗'
  el('launch').onclick = () => openMac(localHost)
  el('mac').closest('details').hidden = true
} else {
  el('launch').onclick = () =>
    openGame(new URL('https://ismail-mokoena.github.io/clelie-play/live.html'))
}
window.addEventListener('message', async (event) => {
  if (!game || event.source !== game || event.origin !== origin) return
  try {
    if (automation && event.data?.type === 'clelie-focus') {
      el('autoTitle').focus()
      el('refresh').click()
    }
    if (event.data?.type === 'clelie-ready') {
      clearTimeout(notice)
      const selected = await api('select', { area: selectedArea })
      if (event.source !== game) return
      game.postMessage({ type: 'clelie-section', automation, ...selected }, origin)
      status('Connected. Choose Studio in your game.')
    }
    if (event.data?.type === 'clelie-proposal' && !draft) {
      const result = await api('review', { changes: event.data.changes })
      if (event.source !== game) return
      draft = result.id
      el('diff').replaceChildren()
      for (const line of result.diff.split('\n')) {
        const row = document.createElement('div')
        row.className = line.startsWith('+') ? 'add' : line.startsWith('-') ? 'remove' : ''
        row.textContent = line
        el('diff').append(row)
      }
      el('file').textContent = result.file
      el('review').hidden = false
      el('submit').disabled = false
      status('Review the exact change below. Nothing has been sent to GitHub.')
      game = null
    }
  } catch (e) {
    status(e.message)
  }
})
el('submit').onclick = async () => {
  if (!draft) return
  el('submit').disabled = true
  status('Opening a ready PR on GitHub…')
  try {
    const { url } = await api('submit', { id: draft })
    draft = null
    el('status').replaceChildren(prLink(url, 'Review PR on GitHub ↗'))
  } catch (e) {
    status(e.message)
  }
}

function prLink(url, text) {
  const link = document.createElement('a')
  link.href = url
  link.textContent = text
  link.target = '_blank'
  link.rel = 'noreferrer'
  return link
}

if (automation) {
  el('auto').hidden = false
  el('sources').textContent = areas.map(([, label]) => label).join(', ')
  for (let n = 1; n <= areas.length; n++)
    el('limit').add(new Option(n + (n === 1 ? ' pass' : ' passes'), n))
  let options, timer
  function budget() {
    const limit = Number(el('limit').value)
    el('budget').textContent =
      'Up to ' +
      limit * options.callsPerPass +
      ' model calls · ' +
      limit +
      (limit === 1 ? ' PR' : ' PRs')
  }
  function busy(running) {
    for (const id of ['task', 'limit', 'start', 'refresh']) el(id).disabled = running
    el('start').hidden = el('refresh').hidden = running
    el('stop').hidden = !running
  }
  async function refresh() {
    el('refresh').disabled = el('start').disabled = true
    try {
      options = await api('options', {})
      const previous = el('task').value
      el('task').replaceChildren(
        ...options.tasks.map((t) => new Option('#' + t.id + ' · ' + t.text, t.id)),
      )
      if (options.tasks.some((t) => String(t.id) === previous)) el('task').value = previous
      if (!options.tasks.length) el('task').add(new Option('No active permanent tasks', ''))
      el('crewCount').textContent = options.joined.length + ' joined models · Source access'
      el('roster').textContent = options.joined
        .map((p) => p.name + ' (' + p.model + ')')
        .join(' · ')
      budget()
      el('reason').textContent = options.blocked
      el('start').disabled = !!options.blocked
      el('task').disabled = !options.tasks.length
    } catch (e) {
      el('reason').textContent = e.message
    } finally {
      el('refresh').disabled = false
    }
  }
  async function sync(path = 'progress', data = {}) {
    clearTimeout(timer)
    try {
      const state = await api(path, data)
      busy(state.running)
      el('failure').textContent = state.error || ''
      el('working').textContent =
        state.currentCall && !state.stopping
          ? [state.log.at(-1), state.working].filter(Boolean).join(' · ')
          : ''
      el('skip').hidden = !state.currentCall || state.stopping
      el('skip').onclick = () => sync('skip', { call: state.currentCall })
      el('stop').disabled = state.stopping
      el('stop').textContent = state.stopping ? 'Stopping…' : 'Stop run'
      if (state.task) {
        el('count').textContent =
          'Task #' +
          state.task +
          ' · Pass ' +
          state.pass +
          '/' +
          state.limit +
          ' · ' +
          state.calls +
          ' calls · ' +
          state.links.length +
          (state.links.length === 1 ? ' PR' : ' PRs')
        el('links').replaceChildren(
          ...state.links.map((l) =>
            prLink(l.url, l.label + ' · PR #' + l.url.split('/').pop() + ' ↗'),
          ),
        )
        const log = el('activity')
        log.hidden = false
        if (log.textContent !== state.log.join('\n')) {
          const follow = log.scrollHeight - log.scrollTop - log.clientHeight < 12
          log.textContent = state.log.join('\n')
          if (follow) log.scrollTop = log.scrollHeight
        }
      }
      if (state.running) timer = setTimeout(sync, 1000)
      else await refresh()
    } catch (e) {
      el('working').textContent = ''
      el('failure').textContent = e.message + ' Checking the run again…'
      timer = setTimeout(sync, 2500)
    }
  }
  el('limit').onchange = budget
  el('refresh').onclick = () => sync()
  el('start').onclick = () => {
    busy(true)
    sync('start', {
      task: Number(el('task').value),
      limit: Number(el('limit').value),
      roster: options.joined.map((m) => m.characterId),
    })
  }
  el('stop').onclick = () => sync('stop')
  await sync()
}
