// Invariant shared by the game and the maintainer's independent recheck.
// Every edit must match exactly one literal substring of the chosen section.
export const areas = {
  sky: ['Sky and lighting', 'scene.js', '  sky() {', '  cliff(g, r) {'],
  islands: ['Terrain, trees and gardens', 'scene.js', '  cliff(g, r) {', '  bridge(center) {'],
  architecture: [
    'Bridges and city architecture',
    'scene.js',
    '  bridge(center) {',
    '  onBridge(v, width',
  ],
  landmarks: [
    'Auroras, signals and buildings',
    'scene.js',
    '  ribbons() {',
    '  update(lighting, t, effects) {',
  ],
  movement: ['Movement and camera', 'scene.js', '  canMove(x, z) {', '  project(pt) {'],
  materials: ['Textures and shaders', 'materials.js', 'export function seeded('],
  rules: ['Gameplay, energy and abilities', 'circuit.js', 'export const route'],
}

export function section(source, area) {
  if (!Object.hasOwn(areas, area)) throw Error('Unknown part of the game.')
  const [, , begin, end] = areas[area]
  const start = source.indexOf(begin)
  const stop = end ? source.indexOf(end, start) : source.length
  if (start < 0 || stop <= start) throw Error('Source changed. Update your copy of Clelie.')
  return source.slice(start, stop)
}

export function revise(source, edits) {
  if (!Array.isArray(edits) || !edits.length || edits.length > 8) throw Error('Expected 1–8 edits.')
  for (const edit of edits) {
    if (
      !edit ||
      typeof edit.find !== 'string' ||
      !edit.find.trim() ||
      typeof edit.replace !== 'string' ||
      edit.find === edit.replace ||
      edit.find.length + edit.replace.length > 9000 ||
      /[\x00-\x08\x0b-\x1f\x7f\u202a-\u202e\u2066-\u2069]/u.test(edit.replace)
    )
      throw Error('Malformed source edit.')
    const start = source.indexOf(edit.find)
    if (start < 0 || source.lastIndexOf(edit.find) !== start)
      throw Error('Edit has no unique match.')
    source = source.slice(0, start) + edit.replace + source.slice(start + edit.find.length)
    if (source.length > 14500) throw Error('Split this change into smaller proposals.')
  }
  return source
}
