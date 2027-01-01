import { request } from './board.js'
import { alpha, home as site } from './release.js'

const macLink =
  '<a href="' + site + '#mac" target="_blank" rel="noopener noreferrer">Get the Mac version ↗</a>'
const ownModels = `<div class="ownModels">
  <h3>Use your own models on Apple silicon Mac</h3>
  <p>Connect ChatGPT through Codex, use local Ollama models, or bring DeepSeek, OpenAI and Anthropic API profiles. Claude requires API access. The Mac game has separate saves and runs without Puter.</p>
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
        <button class="ghost" id="login">Sign in with ChatGPT</button>
        <details id="antigravity">
          <summary>Antigravity</summary>
          <div id="agyControls" hidden>
            <p>Load models to check your existing connection. Google sign-in opens in your browser through the Antigravity CLI.</p>
            <button class="ghost" id="agyCheck">Load Antigravity models</button>
            <button class="ghost" id="agyLogin">Sign in with Google</button>
          </div>
          <p id="agyTerminal" hidden>Check your session in Terminal with <code>agy login --status</code>. If signed out, run <code>agy login</code> and retry here.</p>
        </details>
        <button class="ghost" id="deepseek" disabled aria-expanded="false" aria-controls="deepseekPanel">Connect DeepSeek</button>
        <div id="deepseekPanel" hidden>
          <form id="deepseekForm" autocomplete="off">
            <a href="https://platform.deepseek.com/api_keys" target="_blank" rel="noopener noreferrer">Sign in at DeepSeek and create an API key ↗</a>
            <p>Paste the key here. Clelie checks your model list and keeps the key in memory until you disconnect or stop this host. API usage is billed separately.</p>
            <label for="deepseekKey">DeepSeek API key</label>
            <input id="deepseekKey" type="password" autocomplete="off" spellcheck="false" maxlength="512" required>
            <button class="primary" type="submit">Verify and connect</button>
          </form>
          <button class="ghost" id="disconnectDeepseek" hidden>Disconnect DeepSeek</button>
        </div>`
        }
        <p id="modelNotice" role="status"></p>
        <div id="modelList" hidden>
          ${web ? '<button class="ghost" id="restoreCrew" hidden></button>' : ''}
          <input type="search" id="modelSearch" placeholder="Search models" aria-label="Search models">
          ${web ? '' : '<small id="deepseekSetup" hidden>Use Connect DeepSeek above or start Clelie with DEEPSEEK_API_KEY.</small>'}
          <div id="profiles"></div>
          <p id="joinNote" hidden></p>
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
      $('agyCheck').onclick = () => this.load(false, { op: 'antigravity', login: false })
      $('agyLogin').onclick = () => this.load(true, { op: 'antigravity', login: true })
      const key = $('deepseekKey')
      dlg.addEventListener('close', () => { key.value = '' }, { once: true })
      $('deepseekForm').onsubmit = async (event) => {
        event.preventDefault()
        const command = { op: 'deepseek', key: key.value.trim() }
        key.value = ''
        await this.load(undefined, command)
      }
      $('disconnectDeepseek').onclick = () => this.load(undefined, { op: 'disconnect_deepseek' })
      $('deepseek').onclick = () => {
        const panel = $('deepseekPanel')
        panel.hidden = !panel.hidden
        $('deepseek').setAttribute('aria-expanded', String(!panel.hidden))
        key.value = ''
        $('modelSearch').value = panel.hidden ? '' : 'deepseek'
        this.filter()
        if (!panel.hidden && !$('deepseekForm').hidden) key.focus()
      }
    }
    this.load()
  }

  async load(login, connection) {
    const web = this.provider
    const agy = connection?.op === 'antigravity'
    const deepseek = connection && !agy
    const button = $('login')
    button.disabled = true
    if (!web) {
      $('account').disabled = true
      $('agyCheck').disabled = true
      $('agyLogin').disabled = true
      $('deepseekForm').querySelector('button').disabled = true
      $('disconnectDeepseek').disabled = true
    }
    this.notice.textContent = deepseek ? 'Updating DeepSeek connection…' :
      login ? 'Finish signing in in your browser…' :
      agy ? 'Checking Antigravity…' : 'Looking for models…'
    $('applyModels').disabled = true
    try {
      const result = web
        ? await web.catalog(login)
        : await request(connection || (login === undefined ? { op: 'profiles' } : { op: 'chatgpt', login }))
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
          : agy ? 'Use Sign in with Google to connect Antigravity.'
          : 'Sign in with ChatGPT to load your models.'
        return
      }
      if (!this.profiles) {
        this.previous = result.selected
        this.picks = new Set(result.selected)
      }
      if (web && !web.members) {
        const ids = web.savedCrew().map((m) => m.model)
        const restore = $('restoreCrew')
        restore.hidden = !ids.length
        restore.textContent =
          'Restore ' + ids.length + (ids.length === 1 ? ' joined model' : ' joined models')
        restore.onclick = () => this.apply(ids)
      }
      this.profiles = result.profiles
      if (!web) {
        $('agyControls').hidden = !result.antigravity_supported
        $('agyTerminal').hidden = !!result.antigravity_supported
        const available = typeof result.deepseek_session === 'boolean'
        this.liveOnboarding = available
        $('deepseek').disabled = !available
        $('deepseek').textContent = !available ? 'Restart Clelie to load DeepSeek' :
          result.deepseek_session ? 'DeepSeek connected' : 'Connect DeepSeek'
        $('deepseekForm').hidden = !!result.deepseek_session
        $('disconnectDeepseek').hidden = !result.deepseek_session
        if (!deepseek) {
          $('deepseekPanel').hidden = true
          $('deepseek').setAttribute('aria-expanded', 'false')
          $('deepseekKey').value = ''
        }
      }
      const ready = this.profiles.filter((p) => p.ready)
      for (const id of this.picks) if (!ready.some((p) => p.id === id)) this.picks.delete(id)
      this.notice.textContent = ready.length
        ? ready.length + ' available · Select one or more'
        : 'No models available yet. Connect an account or start a local model before launch.'
      $('modelList').hidden = !this.profiles.length
      if (agy) this.notice.textContent = 'Antigravity connected. Retry stopped work in Tasks.'
      $('modelSearch').value = agy ? 'antigravity' : deepseek ? 'deepseek' : ''
      this.filter()
    } catch (error) {
      this.notice.textContent = error.message
      if (web) button.textContent = 'Retry Puter connection'
    } finally {
      button.disabled = false
      if (this.notice.isConnected) {
        if (!web) {
          $('account').disabled = false
          $('agyCheck').disabled = false
          $('agyLogin').disabled = false
          $('deepseekForm').querySelector('button').disabled = false
          $('disconnectDeepseek').disabled = false
        } else $('logout').hidden = !web.sdk?.auth?.isSignedIn()
        this.count()
      }
    }
  }

  filter() {
    const query = $('modelSearch').value.toLowerCase().trim()
    const box = $('profiles')
    box.replaceChildren()
    if (!this.provider) $('deepseekSetup').hidden = true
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
      if (!this.provider && p.provider === 'DeepSeek') {
        label.lastChild.textContent = p.ready ? 'DeepSeek API' : 'API key needed'
        if (!p.ready && !$('deepseekForm').hidden) $('deepseekSetup').hidden = false
      } else {
        label.lastChild.textContent = p.ready ? (p.id === p.name ? p.provider : p.id) : 'Unavailable'
      }
      box.append(label)
    }
    if (!box.childElementCount) box.textContent = 'No matching models.'
  }

  count() {
    const n = this.picks.size
    const running = !this.provider && this.liveOnboarding && this.controller.board.data?.running
    $('joinNote').hidden = !running
    $('joinNote').textContent = running
      ? 'New models join the next task pass and receive task context. Provider charges and the current run’s permissions apply. Stop the worker to remove models.'
      : ''
    const clear = this.liveOnboarding && !running && this.previous?.length && !n
    const added = this.previous?.length && [...this.picks].filter((id) => !this.previous.includes(id)).length
    $('applyModels').textContent = added && this.previous.every((id) => this.picks.has(id))
      ? 'Add ' + added + (added === 1 ? ' model' : ' models') + ' to crew'
      : n
      ? 'Meet ' + n + (n === 1 ? ' model' : ' models')
      : clear ? 'Return to simulated crew' : 'Select models'
    $('applyModels').disabled = (!n && !clear) || $('login').disabled
  }

  async apply(restored) {
    const ids = restored || [...this.picks]
    $('applyModels').disabled = true
    try {
      if (window.isles.characters?.busy || this.provider?.tasks.running)
        throw new Error('Finish the current interaction before applying your selection. Your choices are still here.')
      if (this.provider) {
        this.provider.select(ids, this.controller)
        return restored ? this.controller.board.show() : window.isles.characters.show()
      }
      if (window.isles.saving) throw new Error('Saving your island. Try again in a moment.')
      await request({ op: 'select_models', ids, previous: this.liveOnboarding ? this.previous : undefined })
      if (!window.isles.studio && ids.length) location.hash = 'meet'
      location.reload()
    } catch (error) {
      this.notice.textContent = error.message
      if (this.notice.isConnected) this.count()
    }
  }
}
