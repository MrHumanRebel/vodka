import assert from 'node:assert/strict'
import test from 'node:test'
import { runInNewContext } from 'node:vm'
import ts from 'typescript'
import { launcherScript, statements } from './launcher-source.mjs'

const handlers = statements.filter(node => ts.isFunctionDeclaration(node) && [
  'profileLabel', 'profileEditBlocked', 'profileError', 'isBusyProcess', 'editProfile', 'runProfileAction',
  'flushPendingWrites', 'forkDefaultProfile', 'saveConfig', 'isLaunchModified', 'flushSettingWrites',
  'reportSaveFailure',
].includes(node.name.text))
const script = launcherScript(handlers.map(node => node.getText()).join('\n'))

function fixture() {
  const calls = []
  const launch = { vsync: false, mfgUnlocker: '' }
  const select = { value: 'Next' }
  const app = {
    calls, select, boot: { defaultLaunch: { ...launch }, platform: {} },
    config: { activeProfile: 'Default', profiles: { 'profile 1': {} }, launch, paths: { dataDir: 'data' } },
    pendingSettingWrites: {}, values: {}, settingsRequest: 0, savingCount: 0,
    settingsQueue: Promise.resolve(), configQueue: Promise.resolve(), bindingsQueue: Promise.resolve(),
    window: { clearTimeout() {} }, document: { querySelectorAll: () => [select] },
    t: text => text, tx: text => text, el() {}, structuredClone,
    updateSyncPill() {}, updateChrome() {}, refreshSettings() {}, refreshProfileControls() {},
    renderPane() { calls.push('render') }, clearTrimUndo() { calls.push('clear') },
    setNotice(message) { app.notice = message },
    async invoke(command, args) {
      calls.push(command)
      if (command === 'save_settings') return args.changes
      if (command === 'edit_profile') return [{ ...args.config, activeProfile: args.action.name }, {}]
    },
  }
  runInNewContext(script, app)
  return app
}

test('changing Default forks on launch or INI edits, leaving global settings and the DLL alone', async () => {
  const launch = fixture()
  launch.config.launch.mfgUnlocker = 'local.dll'
  await launch.saveConfig()
  assert.equal(launch.config.activeProfile, 'Default')
  launch.config.launch.vsync = true
  await launch.saveConfig()
  assert.equal(launch.config.activeProfile, 'Profile 2')
  const app = fixture()
  app.pendingSettingWrites = { frame_rate: '60' }
  const invoke = app.invoke
  app.invoke = async (command, args) => {
    if (command === 'edit_profile') assert.equal(args.config.activeProfile, 'Profile 2')
    return invoke(command, args)
  }
  await app.editProfile({ kind: 'select', name: 'Next' })
  assert.deepEqual(app.calls, ['save_config', 'save_settings', 'edit_profile', 'clear', 'render'])
  assert.equal(app.config.activeProfile, 'Next')
})

test('a queued save failure aborts the switch and leaves the original selection and Undo intact', async () => {
  const app = fixture()
  app.config.activeProfile = 'Original'
  app.pendingSettingWrites = { frame_rate: '60' }
  app.invoke = async command => { app.calls.push(command); throw new Error('write failed') }
  await app.editProfile({ kind: 'select', name: 'Next' })
  assert.deepEqual(app.calls, ['save_settings'])
  assert.equal(app.select.value, 'Original')
  assert.equal(app.editingProfile, false)
  assert.equal(app.notice, 'Could not save the profile.')
})

test('game, shader preparation, startup, update and concurrent edits block profile actions', async () => {
  for (const busy of [{ process: { kind: 'play', active: true } }, { process: { kind: 'shaders', active: true } },
    { starting: true }, { updateInstalling: true }, { editingProfile: true }, { setupBusy: 'install' }]) {
    const app = Object.assign(fixture(), busy)
    assert.ok(app.profileEditBlocked())
    await app.editProfile({ kind: 'delete' })
    await app.runProfileAction('profile-import')
    assert.deepEqual(app.calls, [])
    assert.equal(app.notice, undefined)
  }
})

test('delete requires confirmation, import errors reset the selector, export waits for pending writes', async () => {
  const app = fixture()
  app.config.activeProfile = 'Original'
  app.confirmAction = async () => false
  await app.runProfileAction('profile-delete')
  assert.deepEqual(app.calls, [])
  app.open = async () => 'bad.json'
  const invoke = app.invoke
  app.invoke = async () => { throw 'invalid-profile' }
  await app.runProfileAction('profile-import')
  assert.match(app.notice, /256 KiB/)
  assert.equal(app.select.value, 'Original')
  app.invoke = invoke
  app.save = async options => options.defaultPath
  app.pendingSettingWrites = { frame_rate: '60' }
  await app.runProfileAction('profile-export')
  assert.deepEqual(app.calls, ['save_settings', 'export_profile'])
  assert.equal(app.notice, 'Profile exported.')
})

test('a profile swap waits for a machine-local DLL path still being validated on blur', async () => {
  const app = fixture()
  const validation = Promise.withResolvers()
  app.pendingPaths = new Set([validation.promise])
  const invoke = app.invoke
  let path
  app.invoke = async (command, args) => {
    path = args.config.launch.mfgUnlocker
    return invoke(command, args)
  }
  const swap = app.editProfile({ kind: 'select', name: 'Next' })
  await new Promise(resolve => setImmediate(resolve))
  assert.deepEqual(app.calls, [])
  app.config.launch.mfgUnlocker = 'new-local.dll'
  validation.resolve(true)
  await swap
  assert.equal(path, 'new-local.dll')
  assert.equal(app.config.activeProfile, 'Next')
})
