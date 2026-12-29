import { request } from './board.js'
import { alpha, home as site } from './release.js'

const macLink =
  '<a href="' + site + '#mac" target="_blank" rel="noopener noreferrer">Get the Mac version ↗</a>'
const ownModels = `<div class="ownModels">
  <h3>Use your own models on Apple silicon Mac</h3>
  <p>Connect ChatGPT through Codex, use local Ollama models, or bring OpenAI and Anthropic API profiles. Claude requires API access. The Mac game has separate saves and runs without Puter.</p>
  ${macLink}
</div>`
const webLink =
  '<a class="primary" id="openLive" href="' +
  site +
  'live.html#models" target="_blank" rel="noopener noreferrer">Open live game &amp; sign in ↗</a>'

export function previewTasks() {
  show(
    'Task board',
    '<p>Open the live game to save one-time and permanent tasks in your browser. You can plan before signing in. Running a task with your models uses provider quota and may cost money.</p>' +
      webLink
        .replace('#models', '#tasks')
        .replace('Open live game &amp; sign in', 'Open live task board') +
      '<button class="ghost" id="previewDistricts">View districts</button>',
  )
  $('previewDistricts').onclick = districts
}

export function modelControls(controller) {
  const online = window.aetherOnline
  const preview = window.aetherCopy && !online
  const live = window.isles.characters?.live
  if (!live) $('to').options[0].text = 'Crew · Sim'
  document.querySelector('header .badge').textContent = 'Alpha ' + alpha
  $('mode').insertAdjacentHTML(
    'afterend',
    '<button id="models">' +
      icon('crew') +
      '<span>Models</span>' +
      (live ? ' · ' + crew.length : '<span class="signin"> / Sign in</span>') +
      '</button>',
  )
  $('models').onclick = () => {
    if (online?.tasks.running) return toast('Stop the worker in Tasks before changing models.')
    if (window.isles.characters?.busy) return toast('Finish the current request first.')
    if (preview) {
      show(
        'Models & sign-in',
        `
        <div class="modelSetup">
        <p>Alpha ${alpha} · Nova, Sage and Pip use scripted dialogue here.</p>
        <h3>Play with live models</h3>
        <p>Start a new world in a separate Clelie tab. Sign in with Puter and choose one or more models. Messages and map details go to your selected providers through Puter. Usage may cost money.</p>
        ${webLink}
        ${ownModels}</div>`,
      )
      return
    }
    new ModelPicker(online, controller).show()
  }
  if (online && location.hash === '#tasks') controller.board.show()
  if (online && location.hash === '#models') $('models').click()
  if (location.hash === '#meet' && live) {
    history.replaceState(null, '', location.pathname)
    $('characters').click()
  }
}

class ModelPicker {
  constructor(provider, controller) {
    this.provider = provider
    this.controller = controller
    this.picks = new Set()
  }

  show() {
    const web = this.provider
    show(
      'Models & sign-in',
      `
      <div class="modelSetup">
        ${
          web
            ? `
        ${ownModels}
        <h3>Play here with Puter</h3>
        <p>This tab uses Puter credits. ChatGPT and Claude subscriptions do not cover these calls.</p>
        <button class="primary" id="login" disabled>Connecting to Puter…</button>
        <button class="ghost" id="logout" hidden>Sign out of Puter</button>`
            : `
        <p>Use your ChatGPT account through the installed Codex CLI. Sign-in opens in your browser. Clelie never asks for your password.</p>
        <button class="primary" id="account">Load my ChatGPT models</button>
        <button class="ghost" id="login">Sign in with ChatGPT</button>`
        }
        <p id="modelNotice" role="status"></p>
        <div id="modelList" hidden>
          ${web ? '<button class="ghost" id="restoreCrew" hidden></button>' : ''}
          <input type="search" id="modelSearch" placeholder="Search models" aria-label="Search models">
          <div id="profiles"></div>
          <button class="primary" id="applyModels" disabled>Select models</button>
        </div>
        <p>Character creation, chat, Tasks and Evolve share your request and game context with ${web ? 'Puter and ' : ''}the selected providers. Each model may charge for usage.</p>
        ${web ? '' : '<small>Start Ollama before launch for local models. For OpenAI or Claude API access, configure a profile with F2 in Clelie and supply the API key in your shell. API usage has separate billing.</small>'}
      </div>`,
    )
    this.notice = $('modelNotice')
    $('modelSearch').oninput = () => this.filter()
    $('applyModels').onclick = () => this.apply()
    $('login').onclick = () => this.load(true)
    if (web) {
      $('logout').onclick = async () => {
        try {
          await web.signOut()
        } catch {
          this.notice.textContent = 'Sign-out did not finish. Try again.'
        }
      }
    } else {
      $('account').onclick = () => this.load(false)
    }
    this.load()
  }

  async load(login) {
    const web = this.provider
    const button = $('login')
    button.disabled = true
    if (!web) $('account').disabled = true
    this.notice.textContent = login ? 'Finish signing in in your browser…' : 'Looking for models…'
    $('applyModels').disabled = true
    try {
      const result = web
        ? await web.catalog(login)
        : await request(login === undefined ? { op: 'profiles' } : { op: 'chatgpt', login })
      if (!this.notice.isConnected) return
      if (web) {
        button.textContent = result.needs_login ? 'Sign in with Puter' : 'Refresh models'
        $('logout').hidden = !!result.needs_login
        button.onclick = () => this.load(result.needs_login === true)
        if (result.needs_login) $('modelList').hidden = true
      }
      if (result.needs_login) {
        this.notice.textContent = web
          ? 'Your account stays with Puter.'
          : 'Sign in with ChatGPT to load your models.'
        return
      }
      if (!this.profiles) this.picks = new Set(result.selected)
      if (web && !web.members) {
        const ids = web.savedCrew().map((m) => m.model)
        const restore = $('restoreCrew')
        restore.hidden = !ids.length
        restore.textContent =
          'Restore ' + ids.length + (ids.length === 1 ? ' joined model' : ' joined models')
        restore.onclick = () => this.apply(ids)
      }
      this.profiles = result.profiles
      const ready = this.profiles.filter((p) => p.ready)
      for (const id of this.picks) if (!ready.some((p) => p.id === id)) this.picks.delete(id)
      this.notice.textContent = ready.length
        ? ready.length + ' available · Select one or more'
        : 'No models available yet. Connect an account or start a local model before launch.'
      $('modelList').hidden = !this.profiles.length
      $('modelSearch').value = ''
      this.filter()
    } catch (error) {
      this.notice.textContent = error.message
      if (web) button.textContent = 'Retry Puter connection'
    } finally {
      button.disabled = false
      if (this.notice.isConnected) {
        if (!web) $('account').disabled = false
        else $('logout').hidden = !web.sdk?.auth?.isSignedIn()
        this.count()
      }
    }
  }

  filter() {
    const query = $('modelSearch').value.toLowerCase().trim()
    const box = $('profiles')
    box.replaceChildren()
    for (const p of this.profiles) {
      if (![p.id, p.name, p.provider].join(' ').toLowerCase().includes(query)) continue
      const label = document.createElement('label')
      label.innerHTML = '<input type="checkbox"><span></span><small></small>'
      const check = label.firstChild
      check.value = p.id
      check.checked = this.picks.has(p.id)
      check.disabled = !p.ready
      check.onchange = () => {
        if (check.checked) this.picks.add(p.id)
        else this.picks.delete(p.id)
        this.count()
      }
      label.querySelector('span').textContent = p.name
      label.lastChild.textContent = p.ready ? (p.id === p.name ? p.provider : p.id) : 'Unavailable'
      box.append(label)
    }
    if (!box.childElementCount) box.textContent = 'No matching models.'
  }

  count() {
    const n = this.picks.size
    $('applyModels').textContent = n
      ? 'Meet ' + n + (n === 1 ? ' model' : ' models')
      : 'Select models'
    $('applyModels').disabled = !n || $('login').disabled
  }

  async apply(restored) {
    const ids = restored || [...this.picks]
    $('applyModels').disabled = true
    try {
      if (this.provider) {
        this.provider.select(ids, this.controller)
        return restored ? this.controller.board.show() : window.isles.characters.show()
      }
      if (window.isles.saving) throw new Error('Saving your island. Try again in a moment.')
      await request({ op: 'select_models', ids })
      if (!window.isles.studio) location.hash = 'meet'
      location.reload()
    } catch (error) {
      this.notice.textContent = error.message
      if (this.notice.isConnected) this.count()
    }
  }
}
