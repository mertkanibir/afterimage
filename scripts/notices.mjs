// Copy notices from the actual resolved packages. No asset CDN or remote
// metadata is involved, and the generated file ships in the static output.
import { execFileSync } from 'node:child_process'
import { readFileSync, writeFileSync, existsSync } from 'node:fs'
import { dirname, join } from 'node:path'

const read = (p) => readFileSync(p, 'utf8').trim().replaceAll('\r\n', '\n')
const sections = [
  'Afterimage · third-party notices\n\nThe following notices apply to the identified dependencies.',
]
const add = (name, body) =>
  sections.push('='.repeat(72) + '\n' + name + '\n' + '='.repeat(72) + '\n\n' + body)
const root = JSON.parse(read('package.json'))
for (const name of [...Object.keys(root.dependencies), 'scheduler'].sort()) {
  const dir = join('node_modules', name)
  const pkg = JSON.parse(read(join(dir, 'package.json')))
  add(name + ' ' + pkg.version, read(join(dir, 'LICENSE')))
}
const metadata = JSON.parse(
  execFileSync('cargo', ['metadata', '--locked', '--format-version=1', '--offline'], {
    encoding: 'utf8',
  }),
)
for (const pkg of metadata.packages
  .filter((p) => p.source)
  .sort((a, b) => (a.name < b.name ? -1 : 1))) {
  const dir = dirname(pkg.manifest_path)
  const body = ['LICENSE-MIT', 'LICENSE-UNICODE']
    .filter((n) => existsSync(join(dir, n)))
    .map((n) => read(join(dir, n)))
    .join('\n\n')
  if (!body) throw Error('License review required for ' + pkg.name)
  add(pkg.name + ' ' + pkg.version, body)
}
writeFileSync('web/public/THIRD-PARTY.txt', sections.join('\n\n') + '\n')
