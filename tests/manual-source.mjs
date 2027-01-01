import { selectArea } from '../distribution/studio/review.mjs'

// Move the local tracking ref and the remote snapshot independently without
// changing the developer's checkout or contacting GitHub.
export function manualSource() {
  return {
    revision: 'initial',
    local() {
      return this.revision
    },
    latest: () => 'rebased',
    select(area, base) {
      const snapshot = selectArea(area)
      if (base === snapshot.base) base = this.current
      this.current = base
      const mark = (text) => {
        const tagged = text.replace('  sky() {', '  sky() {\n    // ' + base)
        return base === 'conflict' ? tagged.replace('0xf0bdca', '0x776655') : tagged
      }
      // Keep a real git base for the pinned JavaScriptCore dependencies.
      return { ...snapshot, testRevision: base, source: mark(snapshot.source), code: mark(snapshot.code) }
    },
  }
}
