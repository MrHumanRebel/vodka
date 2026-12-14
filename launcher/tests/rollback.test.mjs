import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { setImmediate as tick } from 'node:timers/promises'
import { Script } from 'node:vm'
import test from 'node:test'
import ts from 'typescript'

// Run the actual event handlers without booting Tauri, making network calls,
// opening native dialogs, or starting a process. Replace only their host APIs.
const src = ts.createSourceFile('main.ts', readFileSync(new URL('../src/main.ts', import.meta.url), 'utf8'), ts.ScriptTarget.Latest)
const names = ['showPreviousVersions', 'installUpdate', 'isBusyProcess', 'checkForUpdates', 'updateLocksClose',
  'setUpdateEditingLocked', 'pickPath', 'changePath', 'savePath', 'flushPendingWrites', 'saveConfig', 'reportSaveFailure']
const handlers = src.statements.filter(node => ts.isFunctionDeclaration(node) && names.includes(node.name?.text))
assert.equal(handlers.length, names.length)
const script = new Script(ts.transpileModule(handlers.map(node => node.getText(src)).join('\n'), {
  compilerOptions: { target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.None },
}).outputText, { filename: 'main.ts:updater' })
const releases = [{ latestVersion: '0.6.2', assetSize: 123 }, { latestVersion: '0.5.5' }]
const core = 'F:\\fixture\\vodka.exe'

function fixture() {
  const requests = [], notices = []
  const regions = Array.from({ length: 5 }, () => ({ inert: false }))
  const state = {
    modsBusy: false, setupBusy: null, updateRevision: 0, capturingBind: null, regions,
    pathFields: [], cacheEdit: undefined, el: () => null,
    starting: false, process: undefined, runtimeBusy: false, updateInstalling: false, updateChecking: false,
    config: { paths: { larpExe: core } }, notices, requests, icons: { chevron: '' },
    t: (text, arg) => text.replace('{0}', arg), tx: text => text, formatBytes: String,
    setNotice: error => notices.push(String(error)),
    updateChrome() {}, drawUpdateUi() {}, colorSaveTimer: undefined, bindingsSaveTimer: undefined,
    settingFlushTimer: undefined, configQueue: Promise.resolve(), settingsQueue: Promise.resolve(),
    bindingsQueue: Promise.resolve(), lastSaveFailure: null, flushSettingWrites() {},
    structuredClone, savingCount: 0, updateSyncPill() {},
    invoke(command, args) {
      const request = Promise.withResolvers()
      requests.push({ command, args, ...request })
      return request.promise
    },
    app: { append(dialog) { state.dialog = dialog } },
    Option: class { constructor(text, value) { this.text = text; this.value = value } },
    document: {
      querySelector: () => state.dialog,
      querySelectorAll: () => regions,
      createElement(tag) {
        assert.equal(tag, 'dialog')
        const button = () => ({
          click(detail = 1) { if (!this.disabled && !this.hidden) this.onclick({ detail }) },
          focus() { state.focus = this },
        })
        const fields = {
          h2: {}, p: {},
          select: {
            parentElement: { hidden: true }, options: [], value: '',
            add(option) { this.options.push(option) },
            choose(value) { this.value = value; this.onchange() },
            focus() { state.focus = this },
          },
        }
        const cancel = button(), next = { ...button(), hidden: true, disabled: true }
        return {
          cancel, next, picker: fields.select, title: fields.h2, status: fields.p,
          setAttribute() {}, querySelector: key => fields[key], querySelectorAll: () => [cancel, next],
          showModal() { this.open = true }, close() { this.open = false; this.onclose() },
          remove() { state.dialog = null },
        }
      },
    },
  }
  script.runInNewContext(state)
  return state
}

async function open(state, list = releases) {
  const ready = state.showPreviousVersions()
  const request = state.requests.at(-1)
  assert.equal(request.command, 'previous_releases')
  request.resolve(list)
  await ready
  return state.dialog
}

test('closing before a deferred reply leaves a fresh picker untouched', async () => {
  const s = fixture()
  const late = s.showPreviousVersions()
  const old = s.dialog
  await s.showPreviousVersions()
  assert.equal(s.requests.length, 1)
  old.cancel.click()
  const fresh = await open(s)
  s.requests[0].resolve([{ latestVersion: '0.4.15' }])
  await late
  assert.equal(old.picker.options.length, 0)
  assert.equal(s.dialog, fresh)
  assert.deepEqual(fresh.picker.options.map(o => o.value), ['', '0.6.2', '0.5.5'])
  assert.equal(fresh.next.disabled, true)
  fresh.picker.choose('0.5.5')
  fresh.next.click()
  fresh.cancel.click()
  fresh.next.click()
  await tick()
  assert.equal(s.requests.length, 2)
  const again = await open(s)
  assert.equal(again.picker.value, '')
  assert.equal(again.next.disabled, true)
})

test('approval pins the selected tag across a concurrent latest check and waits for save completion', async () => {
  const s = fixture(), save = Promise.withResolvers()
  s.flushPendingWrites = () => save.promise
  const latest = s.checkForUpdates(false)
  const dialog = await open(s)
  dialog.picker.choose('0.4.0')
  dialog.next.click()
  assert.equal(dialog.picker.parentElement.hidden, false)
  dialog.picker.choose('0.5.5')
  dialog.next.click()
  assert.match(dialog.title.textContent, /v0\.5\.5/)
  assert.equal(s.focus, dialog.cancel)
  dialog.next.click(2) // second half of double click is not confirmation
  assert.equal(dialog.open, true)
  s.requests[0].resolve({ updateAvailable: true, latestVersion: '0.7.0' })
  await latest
  dialog.picker.value = '0.6.2'
  for (const [key, repeat, suppressed] of [['Enter', true, true], [' ', true, true], ['Enter', false, false], ['Escape', true, false]]) {
    let prevented = false
    dialog.onkeydown({ key, repeat, preventDefault() { prevented = true } })
    assert.equal(prevented, suppressed)
  }
  dialog.next.click(0) // keyboard approval
  assert.equal(s.updateInstalling, true)
  await s.installUpdate()
  await s.showPreviousVersions()
  assert.equal(s.requests.length, 2)
  save.resolve()
  await tick()
  assert.equal(s.requests.length, 3)
  const request = s.requests[2]
  assert.equal(request.command, 'install_update')
  assert.equal(request.args.version, 'v0.5.5')
  assert.equal(request.args.larpExe, core)
  assert.equal(s.updateInfo.latestVersion, '0.7.0')
  request.reject('fixture install failed')
  await tick()
  assert.equal(s.updateInstalling, false)
  assert.equal(s.updateProgress, undefined)
  assert.deepEqual(s.notices, ['fixture install failed'])
  const forward = s.installUpdate()
  await tick()
  assert.equal(s.requests[3].args.version, null)
  s.requests[3].resolve({})
  await forward
})

test('busy or unsaved state stops a previously opened rollback', async () => {
  for (const block of [{ starting: true }, { process: { active: true } }, { runtimeBusy: true },
    { async flushPendingWrites() { throw new Error('fixture save failure') } }]) {
    const s = fixture(), dialog = await open(s)
    dialog.picker.choose('0.6.2')
    dialog.next.click()
    Object.assign(s, block)
    dialog.next.click()
    await tick()
    assert.equal(s.requests.length, 1)
    assert.equal(s.notices.length, 1)
    assert.equal(s.updateInstalling, false)
  }
})

test('failed and empty histories never expose an install action and can be retried', async () => {
  const s = fixture()
  const failed = s.showPreviousVersions()
  s.requests[0].reject('offline')
  await failed
  assert.match(s.dialog.status.textContent, /Could not load/)
  assert.equal(s.dialog.next.hidden, true)
  s.dialog.cancel.click()
  const empty = await open(s, [])
  assert.match(empty.status.textContent, /No older versions/)
  assert.equal(empty.next.hidden, true)
  empty.cancel.click()
  assert.equal((await open(s)).next.hidden, false)
})

test('user close stays available until files are being installed and returns on failure', () => {
  const s = fixture()
  s.updateInstalling = true
  for (const stage of ['checking', 'downloading', 'verifying', 'installing', 'restarting']) {
    s.updateProgress = { stage }
    assert.equal(s.updateLocksClose(), stage === 'installing' || stage === 'restarting')
  }
  s.updateInstalling = false
  assert.equal(s.updateLocksClose(), false)
})

test('a failed runner save cannot redirect a later update or unrelated write', async () => {
  const s = fixture()
  const other = 'F:/other/vodka.exe'
  const editing = s.changePath('larpExe', other)
  s.requests[0].resolve()
  await tick()
  assert.equal(s.requests[1].command, 'save_config')
  assert.equal(s.requests[1].args.config.paths.larpExe, other)
  assert.equal(s.config.paths.larpExe, core)
  const unrelated = s.saveConfig()
  s.requests[1].reject('fixture write failure')
  assert.equal(await editing, false)
  await tick()
  assert.equal(s.requests[2].args.config.paths.larpExe, core)
  s.requests[2].resolve()
  await unrelated
  const update = s.installUpdate()
  await tick()
  assert.equal(s.requests[3].command, 'install_update')
  assert.equal(s.requests[3].args.larpExe, core)
  s.requests[3].resolve({})
  await update
})

test('rollback drains nested writes and ignores late path validation and stale picker replies', async () => {
  const s = fixture(), picker = Promise.withResolvers(), pendingConfig = Promise.withResolvers()
  s.open = () => picker.promise
  const choosing = s.pickPath('larpExe')
  const validating = s.changePath('larpExe', 'F:/other/vodka.exe')
  assert.equal(s.requests[0].command, 'check_path')
  const bindings = Promise.withResolvers()
  s.bindingsQueue = bindings.promise.then(() => { s.configQueue = pendingConfig.promise })
  const install = s.installUpdate('v0.5.5')
  assert.ok(s.regions.every(region => region.inert))
  bindings.resolve()
  await tick()
  assert.equal(s.requests.length, 1)
  pendingConfig.resolve()
  await tick()
  assert.equal(s.requests[1].command, 'install_update')
  assert.equal(s.requests[1].args.larpExe, core)
  await s.changePath('larpExe', 'F:/changed/vodka.exe')
  s.requests[0].resolve()
  await validating
  assert.equal(s.config.paths.larpExe, core)
  s.requests[1].reject('download failed')
  await install
  assert.ok(s.regions.every(region => !region.inert))
  picker.resolve('F:/stale/vodka.exe')
  await choosing
  assert.equal(s.requests.length, 2)
  assert.equal(s.config.paths.larpExe, core)
})
