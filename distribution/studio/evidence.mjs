import { section } from '../../docs/aether/proposal.js'
import { digest, permit, proofs } from './formal.mjs'
import { completePlan } from './specification.mjs'
import { validate } from './validate.mjs'

// Only objects minted here in this owner process can authorize publication.
// Neither a model payload nor a serialized Work file is a credential.
const checked = new WeakMap()
const released = new WeakMap()

function revision({ snapshot, content }, plan, proof) {
  const { base, blob, area, path } = snapshot
  return digest(JSON.stringify([base, blob, area, path, content, plan.hash, proof.hash]))
}

export function inspect(proposal, plan, code = section(proposal.content, proposal.snapshot.area)) {
  const test = validate(proposal, code)
  const proof = proofs()
  const id = revision(proposal, plan, proof)
  const candidate = Object.freeze({ ...proposal, test, revision: id })
  checked.set(candidate, { plan, code, id, proof })
  return candidate
}

function approve(candidate, code, manual, independent) {
  const check = checked.get(candidate)
  if (!check || !permit({
    spec: !!check.plan, checks: !!candidate.test,
    same: check.id === revision(candidate, check.plan, proofs()),
    manual, approved: code === check.code, independent,
  })) throw Error('Missing checks, independent approval or matching revision.')
  const plan = completePlan(check.plan, candidate.snapshot)
  const { proof } = check
  const evidence = Object.freeze({
    base: candidate.snapshot.base, file: digest(candidate.content), revision: check.id,
    change: plan.id, spec: plan.hash, lean: proof.version, proof: proof.hash,
    review: manual ? 'Maintainer confirmed the diff' : 'Independent crew review',
    test: candidate.test,
  })
  const test = 'OpenSpec strict · Lean ' + proof.version + ' · ' + candidate.test +
    ' · revision ' + check.id.slice(0, 12)
  const proposal = Object.freeze({ ...candidate, evidence, test })
  released.set(proposal, { plan, check })
  return proposal
}

// The owner-only submit route is the approval event for a manual diff.
export function confirmManual(candidate) {
  return approve(candidate, section(candidate.content, candidate.snapshot.area), true, false)
}

export function confirmCrew(candidate, result, authors) {
  const identity = (p) => p.model || p.name
  const independent = !!result.reviewer && authors.size > 0 &&
    [...authors].every((p) => identity(p) !== identity(result.reviewer))
  return approve(candidate, result.code, false, independent)
}

export function requireEvidence(proposal) {
  const saved = released.get(proposal)
  if (!saved || saved.check.id !== revision(proposal, saved.check.plan, proofs()))
    throw Error('Missing or stale verification evidence. Review the current revision.')
  return saved.plan
}

export function publicChecks({ evidence: e }) {
  return [
    '### Verification',
    '- ' + e.review + '. OpenSpec strict validation and all three implementation tasks passed.',
    '- Lean ' + e.lean + ' checked the publication policy and reference models.',
    '- JavaScriptCore compared the candidate with bounded cases. ' + e.test + '.',
    '- Rendering quality, the requested outcome and behavior outside these cases still need human review.',
    '- Base `' + e.base + '`',
    '- File SHA-256 `' + e.file + '`',
    '- OpenSpec SHA-256 `' + e.spec + '`',
    '- Lean source SHA-256 `' + e.proof + '`',
  ].join('\n')
}
