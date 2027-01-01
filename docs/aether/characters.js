import { renderMarkdown } from './markdown.js'
import { request } from './board.js'

const looks = { comet: 1, fox: 2, crystal: 3 }

export class Characters {
  constructor(send = (command, signal) => request(command, 'board', signal)) {
    this.send = send
  }

  static async load(guest) {
    const roster = await request({ op: 'crew' }, guest ? 'room' : 'board')
    const characters = new Characters()
    if (!roster.members.length) return guest ? null : characters
    characters.live = !guest
    crew.length = 0
    people.length = 1
    characters.apply(roster)
    return characters
  }

  apply(roster) {
    this.roster = roster
    const names = new Set()
    roster.members.forEach((m, i) => {
      const id = i + 1
      const style = looks[m.look] || 1 + (i % 3)
      const base = m.name || 'Pilot ' + id
      let name = base,
        suffix = 2
      while (names.has(name.toLowerCase())) name = base + ' ' + suffix++
      names.add(name.toLowerCase())
      const color = m.color || crewData[style][2]
      const model = this.live ? (m.id ? 'Live' : 'Connect') : 'Sim'
      let person = crew[i]
      if (!person) {
        const theta = i * 2.39996,
          radius = 0.35 + 0.6 * Math.sqrt((i + 1) / roster.members.length)
        const [x, y] = crewData[id]?.slice(3) || [
          768 + 205 * radius * Math.cos(theta),
          430 + 113 * radius * Math.sin(theta),
        ]
        person = makePerson([name, model, color, x, y], id, style)
        people.push(person)
        crew.push(person)
      } else if (
        person.name !== name ||
        person.color !== color ||
        person.style !== style ||
        person.model !== model
      ) {
        Object.assign(person, { name, model, color, style, until: 0 })
        renderPerson(person)
        this.controller.view?.refreshPilot(person)
        if (target === id) select(id, false)
      }
      person.characterId = m.id
    })
    if (this.controller) {
      layout()
      this.label()
      this.controller.board.activity.usage.crew.render()
      window.isles.remember()
    }
  }

  attach(controller) {
    $('crew').parentElement.querySelector('.count').textContent = crew.length
    if (this.roster && !this.live) return
    $('crew').insertAdjacentHTML('beforebegin', '<button id="characters"></button>')
    if (!this.live) {
      $('characters').textContent = 'Connect your models'
      $('characters').onclick = () => $('models').click()
      return
    }
    this.controller = controller
    controller.board.activity.usage.startCrew(() => controller.board.sync())
    $('characters').onclick = () => this.show()
    $('msg').maxLength = 500
    $('dock').insertAdjacentHTML(
      'beforeend',
      `
      <div id="crewReply" class="glass" hidden>
        <div role="status" aria-live="polite"><strong></strong><small></small><div></div></div>
        <button id="stopReply" type="button" hidden>Stop reply</button>
        <button type="button" aria-label="Dismiss crew reply">${icon('x')}</button>
      </div>`,
    )
    $('stopReply').onclick = () => this.replyController?.abort()
    $('crewReply').querySelector('[aria-label="Dismiss crew reply"]').onclick = () => {
      $('crewReply').hidden = true
    }
    this.label()
  }

  actor(model) {
    const index = this.roster?.members.findIndex((m) => m.model === model && m.id)
    return crew[index]
  }

  feedback(who, message, detail = '') {
    const reply = $('crewReply')
    reply.querySelector('strong').textContent = who
    reply.querySelector('small').textContent = detail
    const body = reply.querySelector('[role=status] div')
    renderMarkdown(body, message)
    reply.hidden = false
    reply.querySelector('[role=status]').scrollTop = 0
  }

  get busy() {
    return this.casting || this.turnBusy
  }

  get turnBusy() {
    // The Mac host can chat with joined characters while another is casting.
    return (
      this.talking ||
      this.controller?.board?.data?.studio ||
      window.isles.studio?.running ||
      window.isles.evolution?.running ||
      !!window.aetherOnline?.tasks.active
    )
  }

  label() {
    const missing = this.roster.members.filter((m) => !m.id).length
    const joined = crew.length - missing
    $('to').options[0].text = joined ? 'Crew · ' + joined : 'Crew · Set up'
    $('to').options[0].title = joined
      ? 'Every joined character participates. Uses each provider’s quota.'
      : 'Choose a character first.'
    $('characters').textContent = missing
      ? 'Meet your models · ' + missing + ' to join'
      : 'Characters · Manage crew'
  }

  show(notice) {
    show(
      'Your characters',
      `
      <p id="draftNotice" hidden></p>
      <button class="ghost" id="addModels">+ Add models</button>
      <p>${window.aetherOnline ? 'Crew chat sends your message to all joined models through Puter. They answer in turn and see earlier contributions in this round. Chat includes your island and up to four recent exchanges in that conversation. Reselect these models in this tab to resume their characters.' : 'Crew chat asks all joined models. They take turns presenting the answer and can consult each other or hand off. Read individual contributions in Trace. Chat includes your current map and up to four recent exchanges in that conversation.'}</p>
      ${this.roster?.crew_shell ? '<p>Chat can run commands, download packages over public HTTPS and save files shared across crew chats. Check background jobs in Tasks. Keep secrets out of chat and files.</p>' : ''}
      ${this.roster?.crew_tools ? '<p>Chat can inspect a temporary copy of project files. Public search terms and page URLs go to Exa. Keep private details out of lookups.</p>' : ''}
      <p>Each model chooses its name, appearance, personality and interests.${this.roster?.character_updates ? ' Models can revise their own profiles during chat.' : ''} Choosing and chatting use your configured providers and may incur charges. Auto-build is simulated.</p>
      <button class="primary" id="chooseAll"></button>
      <button class="ghost" id="skipChoice" hidden>Skip this model</button>
      <button class="ghost" id="stopChoosing" hidden>Stop after current model</button>
      <p id="choiceStatus"  role="status"></p>
      <div id="cast"></div>`,
    )
    $('addModels').onclick = () => $('models').click()
    if (notice) {
      $('draftNotice').textContent = notice
      $('draftNotice').hidden = false
    }
    this.render()
  }

  render() {
    if (!$('cast')) return
    const { members, resting } = this.roster
    const pending = members.flatMap((m, i) => (m.id ? [] : [i]))
    const button = $('chooseAll')
    button.hidden = !pending.length
    button.textContent =
      pending.length === 1 ? 'Let model choose' : 'Let ' + pending.length + ' models choose'
    button.onclick = () => this.choose(pending)
    $('cast').replaceChildren()
    members.forEach((m, i) => {
      const card = document.createElement('article')
      card.style.setProperty('--c', crew[i].color)
      card.innerHTML = '<small></small><h3></h3><p></p><button class="ghost choose"></button>'
      card.querySelector('small').textContent = m.model
      card.querySelector('h3').textContent = m.id
        ? crew[i].name + ' · ' + m.look
        : 'Awaiting a character'
      card.querySelector('p').textContent = m.bio || 'Ask this model to introduce itself.'
      const choose = card.querySelector('.choose')
      choose.textContent = m.id ? 'Let model revise' : 'Let model choose'
      choose.onclick = () => this.choose([i])
      if (m.id) {
        const talk = document.createElement('button')
        talk.className = 'ghost'
        talk.textContent = 'Talk to ' + crew[i].name
        talk.onclick = () => {
          dlg.close()
          select(i + 1)
        }
        card.append(talk)
      } else if (resting.length) {
        card.insertAdjacentHTML(
          'beforeend',
          '<details><summary>Continue a saved character</summary><p>The next direct chat sends up to four recent private exchanges to this provider. This moves the character from the old model.</p><select aria-label="Saved character"></select><button class="ghost">Transfer character</button></details>',
        )
        const saved = card.querySelector('select')
        for (const c of resting) saved.add(new Option(c.name, c.id))
        card.querySelector('details button').onclick = () => this.choose([i], saved.value)
      }
      $('cast').append(card)
    })
    for (const b of document.querySelectorAll('#cast button,#chooseAll')) b.disabled = !!this.busy
    $('skipChoice').hidden = !this.casting || !!window.aetherOnline
    $('skipChoice').onclick = () => this.choiceController?.abort()
    $('stopChoosing').hidden = !this.choosing
    $('stopChoosing').onclick = () => {
      this.stopping = true
      $('stopChoosing').hidden = true
    }
    $('choiceStatus').textContent = this.controller?.board?.data?.studio
      ? 'Auto-improve has reserved the crew. Wait for this run to finish.'
      : this.message || ''
  }

  async choose(slots, resume) {
    if (this.busy) return
    this.casting = true
    this.choosing = slots.length > 1
    this.stopping = false
    const errors = []
    let skipped = 0
    for (const slot of slots) {
      if (this.stopping) break
      const m = this.roster.members[slot]
      this.choiceController = new AbortController()
      this.message = (resume ? 'Transferring to ' : 'Choosing · ') + m.model + '…'
      this.render()
      try {
        this.apply(
          await this.send(
            { op: 'character', slot, expected: m.id || null, resume },
            this.choiceController.signal,
          ),
        )
      } catch (e) {
        if (e.name === 'AbortError') skipped++
        else {
          errors.push(m.model + ' · ' + e.message)
          if (e.cancellationLost) break
        }
      }
    }
    this.casting = false
    this.choosing = false
    this.message =
      errors.join('\n') ||
      (skipped
        ? 'Skipped ' + skipped + '. Completed choices are saved.'
        : this.stopping
          ? 'Stopped. Completed choices are saved.'
          : window.aetherOnline
            ? 'Characters ready in this tab.'
            : 'Character choices saved.')
    this.render()
    this.controller.board.sync()
    if (!dlg.open) toast(this.message)
  }

  worldView() {
    return {
      camera: this.controller.active
        ? this.controller.view.first
          ? 'First person'
          : 'Third person'
        : 'Map',
      auto_build: auto,
      circuit: window.isles.evolution?.summary(),
      plots: sites.map(({ name, job }) => ({
        site: name,
        building: job?.title || job?.plan.name,
        description: job?.plan.desc,
        state: job ? phases[job.phase] || 'Queued' : 'Open',
        available_action:
          job?.phase === 4
            ? window.isles.evolution?.state.designs[job.site.id]?.action || job.plan.action
            : undefined,
      })),
    }
  }

  async chat(id, text) {
    if (this.controller?.board?.data?.studio)
      return toast('Auto-improve has reserved the crew. Your message is still here.')
    if (this.turnBusy || (this.casting && window.aetherOnline))
      return toast('Wait for the current turn.')
    const { members } = this.roster
    const member = members[id - 1]
    const joined = members.filter((m) => m.id)
    if (id ? !member?.id : !joined.length) {
      const message = id
        ? 'This model needs a character. Choose a live character or finish setup.'
        : 'Let one model choose a character, then send your message.'
      this.feedback('Draft kept · Message not sent', message)
      if (!this.casting) this.show('Draft kept. ' + message)
      return
    }
    this.talking = true
    this.replyController = new AbortController()
    $('stopReply').hidden = !!window.aetherOnline
    $('send').disabled = true
    $('msg').value = ''
    speak(you, text, id ? people[id] : null, 4)
    const who = id ? people[id].name : 'Crew'
    const waiting =
      id || joined.length === 1
        ? 'Waiting for a reply…'
        : 'Asking all ' + joined.length + ' joined models…'
    this.feedback(who, waiting)
    log(who, waiting)
    try {
      const result = await this.send(
        {
          op: 'talk',
          slot: id ? id - 1 : null,
          expected: member?.id || null,
          world: this.worldView(),
          text,
        },
        this.replyController.signal,
      )
      if (result.roster) this.apply(result.roster)
      for (const { from, to, action, message } of result.exchanges) {
        const source = this.actor(from)
        const dest = this.actor(to)
        if (action === 'contribution' || action === 'unavailable') {
          log(
            (source?.name || from) + (action === 'contribution' ? ' contributed' : ' unavailable'),
            message,
            source?.color,
          )
          if (source && action === 'contribution') bubble(source, message, 8)
          continue
        }
        const verb = { ask: 'asked', reply: 'replied to', handoff: 'handed off to' }[action]
        log((source?.name || from) + ' ' + verb + ' ' + (dest?.name || to), message, source?.color)
        if (source && action === 'reply') bubble(source, message, 8)
      }
      const speaker = crew[result.slot]
      const detail = result.peers.length
        ? 'With ' +
          result.peers.map((model) => this.actor(model)?.name || model).join(', ') +
          ' · See Trace'
        : id || joined.length === 1
          ? ''
          : 'No other complete replies · See Trace'
      this.feedback(speaker.name, result.text, detail)
      for (const { from, action, message } of result.exchanges) {
        if (action !== 'contribution') continue
        const note = document.createElement('details')
        const label = document.createElement('summary')
        label.textContent = this.actor(from)?.name || from
        const result = document.createElement('div')
        renderMarkdown(result, message)
        note.append(label, result)
        $('crewReply').querySelector('[role=status] div').append(note)
      }
      if (!id && window.isles.evolution) {
        const action = document.createElement('button')
        action.className = 'ghost'
        action.id = 'evolveReply'
        action.textContent = 'Use this idea in Evolve'
        action.onclick = () => window.isles.evolution.show(result.text)
        $('crewReply').querySelector('[role=status] div').append(action)
      }
      speak(speaker, result.text, you, 8, true)
      $('trace').click()
    } catch (e) {
      if (!$('msg').value && $('to').value === String(id)) $('msg').value = text
      const reason = this.replyController.signal.aborted
        ? 'Stopped. Your message is back in the input box.'
        : e instanceof TypeError
          ? 'Lost contact with Clelie. Open Walk 3D again from Town Square.'
          : e.message
      this.feedback(who + ' · No reply', reason)
      log(who, reason)
    } finally {
      this.talking = false
      this.replyController = null
      $('stopReply').hidden = true
      this.controller.board.sync()
      $('send').disabled = false
      this.render()
    }
  }
}
