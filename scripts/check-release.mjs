// Offline release audit, also runnable inside an unpacked git archive.
import { readFileSync, readdirSync, statSync, existsSync } from 'node:fs'
import { homedir } from 'node:os'
import { join, resolve, dirname } from 'node:path'
import { execFileSync } from 'node:child_process'
import assert from 'node:assert/strict'
const ignored = new Set(['.git', 'target', 'node_modules', 'test-results', 'playwright-report'])
let count = 0,
  bytes = 0
const data = (name) => readFileSync(name)
const text = (name) => data(name).toString('utf8')
const readJson = (name) => JSON.parse(text(name))
const localPaths = [homedir(), process.cwd()].filter((s) => s.length > 3)
function audit(dir) {
  for (const child of readdirSync(dir, { withFileTypes: true })) {
    if (ignored.has(child.name)) continue
    const path = join(dir, child.name)
    assert(!child.isSymbolicLink(), 'Unexpected symlink ' + path)
    if (child.isDirectory()) {
      audit(path)
      continue
    }
    assert(!/^\.env(?:\.|$)|\.pem$|\.key$|^\.DS_Store$/i.test(child.name), 'Private file ' + path)
    const size = statSync(path).size
    assert(size < 2 * 1024 * 1024, 'Unexpected large file ' + path)
    const buf = data(path)
    for (const local of localPaths) assert(!buf.includes(local), 'Unexpected local path in ' + path)
    const content = buf.toString('utf8')
    assert(
      !/-----BEGIN (?:RSA |OPENSSH |EC )?PRIVATE KEY-----|gh[pousr]_[A-Za-z0-9]{32,}/.test(content),
      'Potential secret in ' + path,
    )
    if (path.endsWith('.md')) {
      const links = [
        ...content.matchAll(/\]\(([^\s)]+)\)/g),
        ...content.matchAll(/<(?:a|img)\b[^>]*?\b(?:href|src)=["']([^"']+)["']/gi),
      ]
      for (const [, url] of links) {
        if (/^(?:https?:|#)/.test(url)) continue
        const file = decodeURIComponent(url.split('#')[0])
        const linked = resolve(dirname(path), file)
        assert(
          linked.startsWith(resolve('.') + '/') && existsSync(linked),
          'Broken local link ' + path + ' → ' + url,
        )
      }
    }
    count++
    bytes += size
  }
}
audit('.')
const wasm = data('web/dist/engine.wasm')
assert(WebAssembly.validate(wasm))
assert.equal(WebAssembly.Module.imports(new WebAssembly.Module(wasm)).length, 0)
assert(wasm.equals(data('web/public/engine.wasm')))
assert(
  !/(?:src|href)="(?:\/|https?:)/.test(text('web/dist/index.html')),
  'Expected subpath-safe asset URLs',
)
assert(data('web/public/THIRD-PARTY.txt').equals(data('web/dist/THIRD-PARTY.txt')))
for (const guest of ['eclipse', 'orbit', 'signal']) {
  const replay = 'cases/' + guest + '.json'
  const stored = readJson(replay)
  const run = (...args) =>
    JSON.parse(execFileSync('target/release/afterimage', [...args, '--json'], { encoding: 'utf8' }))
  const current = run('compare', guest)
  const restored = run('replay', replay)
  assert.equal(current.hash, restored.hash)
  assert.equal(current.hash, stored.hashes[stored.active][0])
  assert.deepEqual(current.compare.divergence, restored.compare.divergence)
}
console.log(
  'Release audit passed for ' +
    count +
    ' files (' +
    bytes +
    ' bytes), a standalone Wasm module and three replay recipes.',
)
