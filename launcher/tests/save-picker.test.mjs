import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import test from 'node:test'
import { setImmediate as tick } from 'node:timers/promises'
import { Script } from 'node:vm'
import ts from 'typescript'

// Exercise the launcher handlers with deferred IPC and no native dialogs or file access.
const main = ts.createSourceFile('main.ts', readFileSync(new URL('../src/main.ts', import.meta.url), 'utf8'), ts.ScriptTarget.Latest)
const names = ['refreshSetup', 'refreshPcChecks', 'refreshSaveSources', 'renderSaves', 'setNotice', 'runAction', 'changePath', 'savePath']
const handlers = main.statements.filter(node => ts.isFunctionDeclaration(node) && names.includes(node.name?.text))
assert.equal(handlers.length, names.length)
const script = new Script(ts.transpileModule(handlers.map(node => node.getText(main)).join('\n'), {
  compilerOptions: { target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.None },
}).outputText, { filename: 'main.ts:save-picker' })

const automatic = { dataDir: 'source', label: 'Automatic', slots: 1, chosen: false }
const chosen = { ...automatic, label: 'Chosen folder', chosen: true }

function fixture() {
  const requests = []
  const state = {
    config: { paths: { dataDir: 'A' }, launch: {} }, tab: 'Setup', requests,
    setupLoading: false, setupBusy: null, setupResults: {}, saveSources: [automatic],
    savesExtra: null, saveSourcesRequest: 0, saveSourcesNotice: undefined, notice: undefined,
    updateInstalling: false, updateRevision: 0, cacheEdit: undefined, pathStates: { cacheDir: { state: 'ok' } },
    settingsRequest: 0, pathFields: [], icons: {},
    bindingsRevision: 0, bindingsState: { keys: {} }, bindingsSource: { path: 'A/bindings.ini' },
    bindingsLoading: false, capturingBind: null, bindingsReloads: 0,
    settingValue: () => '', t: key => 'translated ' + key, tx: key => key, esc: String, backendText: String,
    el() {}, renderNotice() {}, updateSetupBadge() {}, flushPendingWrites() {}, saveConfig() {},
    refreshSettings() {}, refreshReady() {}, renderPane() { state.html = state.renderSaves() },
    refreshBindings() { state.bindingsReloads++ },
    open: async () => state.pick,
    invoke(command, args) {
      const request = Promise.withResolvers()
      requests.push({ command, args, ...request })
      return request.promise
    },
  }
  script.runInNewContext(state)
  state.renderPane()
  return state
}

async function browse(s, path) {
  s.pick = path
  const done = s.runAction('saves-browse')
  await tick()
  const scan = s.requests.at(-1)
  assert.equal(scan.command, 'find_saves')
  assert.equal(scan.args.extra, path)
  assert.doesNotMatch(s.html, /data-action="saves-import"/)
  return { scan, done }
}

test('a pick during startup reports a miss despite automatic saves, then clears only its own warning', async () => {
  const s = fixture()
  const startup = s.refreshSetup()
  const [checks, old] = s.requests
  const bad = await browse(s, 'invalid')
  bad.scan.resolve([automatic])
  await bad.done
  assert.match(s.notice.text, /^translated No saves found in that folder/)
  assert.match(s.html, /Automatic/)
  const good = await browse(s, 'source')
  good.scan.resolve([chosen])
  await good.done
  assert.equal(s.notice, undefined)
  old.resolve([])
  checks.resolve([])
  await startup
  assert.match(s.html, /Chosen folder/)
  assert.equal(s.notice, undefined)

  const stale = await browse(s, 'older')
  const latest = await browse(s, 'newer')
  s.setNotice('unrelated', true)
  latest.scan.resolve([chosen])
  await latest.done
  stale.scan.reject('stale error')
  await stale.done
  assert.equal(s.notice.text, 'unrelated')
  assert.match(s.html, /Chosen folder/)
})

test('validation finishing on Setup replaces the destination immediately and rejects old buttons', async () => {
  const s = fixture()
  s.tab = 'Settings'
  const change = s.changePath('dataDir', 'B')
  s.tab = 'Setup'
  assert.match(s.html, /data-destination="A"/)
  const stale = s.refreshSaveSources()
  const [validation, oldScan] = s.requests
  const save = Promise.withResolvers()
  s.saveConfig = () => save.promise
  validation.resolve()
  await tick()
  assert.match(s.html, />B<\/bdi>/)
  assert.doesNotMatch(s.html, /data-action="saves-import"/)
  const fresh = s.requests.at(-1)
  assert.equal(fresh.command, 'find_saves')
  assert.equal(fresh.args.dataDir, 'B')
  fresh.resolve([automatic])
  await tick()
  oldScan.resolve([])
  await stale
  assert.match(s.html, /data-destination="B"/)
  await s.runAction('saves-import', { dataset: { source: 'source', destination: 'A' } })
  assert.equal(s.requests.length, 3)
  save.resolve()
  await change
})

test('a data folder change refreshes only bindings that follow the default location', async () => {
  for (const file of ['', 'custom.ini', 'missing.ini']) {
    const s = fixture()
    s.config.paths.bindings = file
    const pinned = file === 'custom.ini'
    if (pinned) s.bindingsSource.path = file
    const initial = s.bindingsState
    const change = s.changePath('dataDir', 'B')
    s.requests.at(-1).resolve()
    assert.ok(await change)
    assert.equal(s.bindingsState, pinned ? initial : undefined)
    assert.equal(s.bindingsReloads, pinned ? 0 : 1)
    s.requests.at(-1).resolve([automatic])
    await tick()
  }
})

test('import success and late errors belong only to the original source and destination', async () => {
  const s = fixture()
  const button = { dataset: { source: 'source', destination: 'A' } }
  const imported = s.runAction('saves-import', button)
  const first = s.requests.at(-1)
  assert.equal(first.command, 'import_saves')
  assert.equal(first.args.dataDir, 'A')
  first.resolve('imported into A')
  await imported
  assert.match(s.html, /imported into A/)
  const late = s.runAction('saves-import', button)
  const second = s.requests.at(-1)
  const change = s.changePath('dataDir', 'B')
  s.requests.at(-1).resolve()
  await change
  s.requests.at(-1).resolve([automatic])
  await tick()
  assert.doesNotMatch(s.html, /imported into A/)
  second.reject('late failure for A')
  await late
  assert.doesNotMatch(s.html, /late failure for A/)
  s.config.paths.dataDir = 'A'
  assert.match(s.renderSaves(), /late failure for A/)
  s.saveSources = [{ ...automatic, dataDir: 'different source' }]
  assert.doesNotMatch(s.renderSaves(), /late failure for A/)
})
