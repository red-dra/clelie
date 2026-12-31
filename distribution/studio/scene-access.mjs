import { parse } from './vendor/acorn.mjs'

// Bind the local side of a pattern. A property name, computed key or default
// expression is not itself a declaration. The visitor still checks all uses.
function bind(locals, pattern) {
  if (!pattern) return
  switch (pattern.type) {
    case 'Identifier':
      locals.set(pattern.name, { key: null })
      break
    case 'AssignmentPattern':
      bind(locals, pattern.left)
      break
    case 'RestElement':
      bind(locals, pattern.argument)
      break
    case 'ArrayPattern':
      for (const item of pattern.elements) bind(locals, item)
      break
    case 'ObjectPattern':
      for (const prop of pattern.properties)
        bind(locals, prop.type === 'RestElement' ? prop : prop.value)
  }
}

function scopeFor(node, outer) {
  if (node.params || node.type === 'CatchClause') {
    const locals = new Map(outer)
    for (const param of node.params || [node.param]) bind(locals, param)
    return locals
  }
  let statements
  switch (node.type) {
    case 'Program':
    case 'BlockStatement':
      statements = node.body
      break
    case 'ForStatement':
      statements = [node.init]
      break
    case 'ForInStatement':
    case 'ForOfStatement':
      statements = [node.left]
      break
    default:
      return outer
  }
  const locals = new Map(outer)
  for (const statement of statements)
    if (statement?.type === 'VariableDeclaration')
      for (const { id } of statement.declarations) bind(locals, id)
  return locals
}

// Track literal and constructed string keys separately. Only the result of
// the expression matters here. The visitor checks access inside tests and
// call arguments independently, even when the result is numeric.
const built = Symbol('constructed key')
const searches = new Set(['indexOf', 'lastIndexOf', 'findIndex', 'findLastIndex'])
function stringKey(node, locals) {
  if (!node) return null
  const hasString = (expr) => stringKey(expr, locals) !== null
  switch (node.type) {
    case 'Literal':
      return typeof node.value === 'string' ? node.value : null
    case 'Identifier':
      return locals.get(node.name)?.key ?? null
    case 'TemplateLiteral':
    case 'TaggedTemplateExpression':
      return built
    case 'ConditionalExpression':
      return hasString(node.consequent) || hasString(node.alternate) ? built : null
    case 'BinaryExpression':
      if (node.operator !== '+') return null
      return hasString(node.left) || hasString(node.right) ? built : null
    case 'LogicalExpression':
      return hasString(node.left) || hasString(node.right) ? built : null
    case 'SequenceExpression':
      return stringKey(node.expressions.at(-1), locals)
    case 'ChainExpression':
      return stringKey(node.expression, locals)
    case 'CallExpression': {
      const callee = node.callee
      if (
        callee.type === 'MemberExpression' &&
        !callee.computed &&
        searches.has(callee.property.name)
      )
        return null
      return hasString(callee.object) || node.arguments.some(hasString) ? built : null
    }
    case 'ArrayExpression':
      return node.elements.some(hasString) ? built : null
    default:
      return null
  }
}

// A conservative source check, never an evaluator or a sandbox.
export function checkSceneAccess(source, start, length) {
  const end = start + length
  const reject = () => {
    throw Error('Game interface or capability check failed.')
  }
  function visit(node, outer) {
    if (!node?.type || node.end <= start || node.start >= end) return
    const locals = scopeFor(node, outer)
    if (
      node.type === 'VariableDeclarator' ||
      node.type === 'AssignmentPattern' ||
      node.type === 'AssignmentExpression'
    ) {
      const target = node.id || node.left
      const binding = target.type === 'Identifier' && locals.get(target.name)
      if (binding) {
        const value = stringKey(node.init || node.right, locals)
        if (value !== null) binding.key = node.operator === '+=' ? built : value
      }
    }
    if (node.type === 'Property' || node.type === 'MethodDefinition') {
      if (node.computed) visit(node.key, locals)
      visit(node.value, locals)
      return
    }
    if (node.type === 'MemberExpression') {
      visit(node.object, locals)
      if (!node.computed) return
      const key = stringKey(node.property, locals)
      if (
        key !== null &&
        (key === built ||
          !/^[a-z_$][\w$]*$/i.test(key) ||
          node.object.type !== 'Identifier' ||
          !locals.has(node.object.name))
      )
        reject()
      visit(node.property, locals)
      return
    }
    if (
      node.type === 'Identifier' &&
      ['parent', 'top'].includes(node.name) &&
      !locals.has(node.name)
    )
      reject()
    for (const child of Object.values(node)) {
      if (Array.isArray(child)) {
        for (const entry of child) visit(entry, locals)
      } else if (child?.type) visit(child, locals)
    }
  }
  visit(parse(source, { ecmaVersion: 'latest', sourceType: 'module' }), new Map())
}
