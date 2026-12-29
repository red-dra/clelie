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
const { areas, localHost } = await api('setup')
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
    if (event.data?.type === 'clelie-ready') {
      clearTimeout(notice)
      const selected = await api('select', { area: selectedArea })
      if (event.source !== game) return
      game.postMessage({ type: 'clelie-section', ...selected }, origin)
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
  status('Opening the draft on GitHub…')
  try {
    const { url } = await api('submit', { id: draft })
    draft = null
    const link = document.createElement('a')
    link.href = url
    link.textContent = 'Review draft on GitHub ↗'
    link.target = '_blank'
    link.rel = 'noreferrer'
    el('status').replaceChildren(link)
  } catch (e) {
    status(e.message)
  }
}
