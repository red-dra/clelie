// Contract names and the maximum available inputs belong to the host.
// Markdown can narrow a stage or change its guidance, never grant access.
import { readFileSync, lstatSync } from 'node:fs'

const root = new URL('../../docs/aether/workflow/', import.meta.url)
const allowed = {
  '02-research': ['world', 'taskNotes'],
  '03-edit': ['research', 'world-rules', 'taskNotes'],
  '04-review': ['world-rules', 'research'],
}

function load(path) {
  const url = new URL(path, root)
  const file = lstatSync(url)
  if (!file.isFile() || file.size > 4096) throw Error('Invalid workflow reference.')
  return readFileSync(url, 'utf8').trim().replaceAll('\r\n', '\n')
}

export function contract(stage, text) {
  if (!Object.hasOwn(allowed, stage)) throw Error('Unknown workflow stage')
  text ??= load(stage + '/CONTEXT.md')
  const parts = text.split(/^## (?:Inputs|Process|Outputs)\n/m)
  const names =
    parts[1]
      ?.trim()
      .split('\n')
      .map((line) => line.replace(/^- /, '')) || []
  if (
    parts.length !== 4 ||
    !text.match(/^## Inputs\n[^]*^## Process\n[^]*^## Outputs\n/m) ||
    !parts[2].trim() ||
    !parts[3].trim() ||
    new Set(names).size !== names.length ||
    !names.every((name) => allowed[stage].includes(name))
  )
    throw Error('Invalid workflow contract for ' + stage)
  return {
    names,
    guidance: {
      process: parts[2].trim(),
      output: parts[3].trim(),
      rules: names.includes('world-rules') ? load('references/world-rules.md') : undefined,
    },
  }
}

export class TaskWorkspace {
  constructor(job) {
    this.job = job
    this.files = { research: { calls: [], sources: [] } }
    this.contracts = new Map()
  }

  inputs(stage, research, notes) {
    try {
      if (!this.contracts.has(stage)) this.contracts.set(stage, contract(stage))
      const { names, guidance } = this.contracts.get(stage)
      const checkpoint = this.job.checkpoint
      return {
        guidance,
        // Keep journal identifiers separate from optional untrusted text.
        taskState: names.includes('taskNotes') && checkpoint ? {
          task: checkpoint.task,
          revision: checkpoint.revision,
          completed_passes: checkpoint.completed_passes,
          last_pass: checkpoint.last_pass,
          delivery: checkpoint.delivery,
        } : undefined,
        approvedBrief: this.job.brief || undefined,
        world: names.includes('world') ? this.job.world : undefined,
        taskNotes: names.includes('taskNotes') ? notes : undefined,
        research: names.includes('research') ? research : undefined,
      }
    } catch {
      throw Object.assign(Error('Check the ' + stage + ' workflow contract.'), { fatal: true })
    }
  }

  sent(stage, model, payload, bytes) {
    this.files.research.calls.push({
      stage,
      model,
      bytes,
      inputs: Object.keys(payload).filter((key) => payload[key] !== undefined),
      references: payload.guidance?.rules ? ['world-rules.md'] : [],
    })
  }

  edit(model, edits) {
    const revisions = (this.files.edits ||= [])
    revisions.push({ revision: revisions.length + 1, model, edits })
  }

  review(model, approved, finding) {
    const reviews = (this.files.reviews ||= [])
    reviews.push({ revision: this.files.edits?.length || 0, model, approved, finding })
  }
}
