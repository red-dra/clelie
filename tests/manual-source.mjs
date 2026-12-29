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
      const mark = (text) => text.replace('  sky() {', '  sky() {\n    // ' + base)
      return { ...snapshot, base, source: mark(snapshot.source), code: mark(snapshot.code) }
    },
  }
}
