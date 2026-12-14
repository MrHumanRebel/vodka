import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { createContext, Script } from 'node:vm'
import test from 'node:test'
import ts from 'typescript'
import { segmentedTitleControls, titleSwitchOff } from '../src/controls.ts'
import { vendor } from '../src/runtimePlan.ts'

// Evaluate the real handlers from main.ts without booting Tauri (same pattern as rollback.test.mjs).
const src = ts.createSourceFile('main.ts', readFileSync(new URL('../src/main.ts', import.meta.url), 'utf8'), ts.ScriptTarget.Latest)
const names = [
  'saveTitleSetting', 'formatChoiceLabel', 'settingValue', 'frameGenerationOptions', 'isNvidiaGpu', 'isIntelGpu',
  'detectHardware', 'compactGpuName', 'getFieldDimState', 'renderQuickGraphicsInner', 'renderTitleSettingRow', 'refreshSettings',
]
const variables = ['TITLE_CASE', 'hardwarePending']
const parts = src.statements.filter(node =>
  (ts.isFunctionDeclaration(node) && names.includes(node.name?.text)) ||
  (ts.isVariableStatement(node) && variables.includes(node.declarationList.declarations[0].name.getText(src))))
assert.equal(parts.length, names.length + variables.length)
const script = new Script(ts.transpileModule(parts.map(node => node.getText(src)).join('\n'), {
  compilerOptions: { target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.None },
}).outputText, { filename: 'main.ts:settings' })

function launcher(hardware, saved) {
  const state = {
    values: { ...saved }, pendingSettingWrites: {}, settingsRequest: 0, settingFlushTimer: undefined,
    definitions: new Map([
      ['frame_generation', { label: 'Frame generation' }], ['frame_generator', { key: 'frame_generator', label: 'Frame generator' }],
      ['hdr', { label: 'HDR' }], ['display_mode', { label: 'Display mode' }], ['texture_detail', { label: 'Texture detail' }],
    ]),
    segmentedTitleControls, titleSwitchOff, t: text => text, flashes: [],
    vendor, hardware,
    flushSettingWrites(message) {
      state.flashes.push(message)
      state.batch = { ...state.pendingSettingWrites }
      state.pendingSettingWrites = {}
    },
    window: {
      clearTimeout() { state.timer = undefined },
      setTimeout(callback) { state.timer = callback },
    },
  }
  script.runInContext(createContext(state))
  return state
}

const intel = { vendorId: 0x8086 }, amd = { vendorId: 0x1002 }, nvidia = { vendorId: 0x10de }

function detecting(tab, saved) {
  const app = launcher(undefined, saved)
  const probe = Promise.withResolvers()
  Object.assign(app, {
    tab, probe, config: { paths: { dataDir: 'A' }, launch: {} }, savingCount: 0,
    invoke(command) { assert.equal(command, 'hardware_info'); return probe.promise },
    updateChrome() {}, updateFactsBar() {}, el() {},
    updateQuickGraphics() { app.html = app.renderQuickGraphicsInner() },
    drawSettingsTabContent() { app.html = app.renderTitleSettingRow(app.definitions.get('frame_generator')) },
    renderSegmentedHtml(_kind, key, _current, _options, disabled) {
      return key === 'frame_generator' ? (disabled ? 'generator-disabled' : 'generator-enabled') : ''
    },
    icons: {}, friendlyDescriptions: {}, esc: String, tx: String, isTitleModified: () => true,
    displayChoice: app.settingValue, renderResolutionSelectHtml: () => '', renderUpscalerModeSelectHtml: () => '',
    renderXessBannerOnPlay: () => '', renderMfgBannerOnPlay: () => '',
  })
  if (tab === 'Play') app.updateQuickGraphics()
  else app.drawSettingsTabContent()
  app.done = app.detectHardware()
  return app
}

test('Play and Settings wait for GPU detection before accepting Auto or reset, then save once', async () => {
  for (const [tab, gpu, amount] of [['Play', amd, '3x'], ['Settings', intel, '4x']]) {
    const app = detecting(tab, { frame_generator: 'xess', frame_generation: amount })
    assert.match(app.html, /generator-disabled/)
    if (tab === 'Settings') assert.match(app.html, /data-revert-key="frame_generator"[^>]* disabled>/)
    app.probe.resolve(gpu)
    await app.done
    assert.match(app.html, /generator-enabled/)
    assert.doesNotMatch(app.html, /data-revert-key="frame_generator"[^>]* disabled>/)
    assert.equal(app.settingValue('frame_generation'), amount)
    assert.equal(app.flashes.length, 0)
    app.saveTitleSetting('frame_generator', 'default')
    assert.deepEqual(app.batch, { frame_generator: 'default', frame_generation: '2x' })
    assert.equal(app.flashes.length, 1)
  }
})

test('NVIDIA, unknown and failed probes unlock Auto without rewriting high multipliers', async () => {
  for (const gpu of [nvidia, { gpu: null }, undefined]) {
    const app = detecting('Play', { frame_generator: 'xess', frame_generation: '4x' })
    if (gpu) {
      app.probe.resolve(gpu)
      await app.done
    } else {
      app.probe.reject(new Error('GPU unavailable'))
      await assert.rejects(app.done, /GPU unavailable/)
      assert.equal(app.compactGpuName(undefined), 'No GPU reported')
    }
    assert.match(app.html, /generator-enabled/)
    assert.equal(app.flashes.length, 0)
    app.saveTitleSetting('frame_generator', 'default')
    assert.deepEqual(app.batch, { frame_generator: 'default' })
    assert.equal(app.settingValue('frame_generation'), '4x')
  }
})

test('probe completion cannot edit an Auto profile loaded during startup or undo a later Off choice', async () => {
  const app = detecting('Settings', { frame_generator: 'xess', frame_generation: '3x' })
  app.config.paths.dataDir = 'B'
  app.values = { frame_generation: '4x' }
  app.probe.resolve(amd)
  await app.done
  assert.deepEqual(app.values, { frame_generation: '4x' })
  assert.equal(app.flashes.length, 0)

  const off = detecting('Play', { frame_generation: '4x' })
  off.saveTitleSetting('frame_generation', 'default')
  off.probe.resolve(intel)
  await off.done
  assert.match(off.html, /generator-disabled/)
  assert.deepEqual(off.batch, { frame_generation: 'default' })
  assert.equal(off.flashes.length, 1)
})

test('a debounced edit invalidates an older read and keeps its timer when detection settles', async () => {
  const app = detecting('Play', { frame_generation: '3x' })
  const read = Promise.withResolvers()
  app.invoke = command => { assert.equal(command, 'load_settings'); return read.promise }
  const loading = app.refreshSettings()
  app.saveTitleSetting('gamma', '15', undefined, 180)
  read.resolve({ gamma: '1', frame_generation: '4x' })
  app.probe.resolve(amd)
  await Promise.all([loading, app.done])
  assert.deepEqual(app.values, { gamma: '15', frame_generation: '3x' })
  assert.equal(app.flashes.length, 0)
  app.timer()
  assert.deepEqual(app.batch, { gamma: '15' })
})

test('switching from XeSS 4x to Auto on Intel saves the FSR limit with the generator change', () => {
  const app = launcher(intel, { frame_generator: 'xess', frame_generation: '4x' })
  assert.ok(!app.frameGenerationOptions().find(opt => opt.value === '4x').disabled, '4x is offered with XeSS on Arc')
  app.saveTitleSetting('frame_generator', 'default')
  const four = app.frameGenerationOptions().find(opt => opt.value === '4x')
  assert.equal(four.disabled, true, 'the launcher itself says Auto is FSR, 2x only')
  assert.equal(app.settingValue('frame_generation'), '2x', 'a multiplier the launcher disables must not stay saved and selected')
  assert.deepEqual(app.batch, { frame_generator: 'default', frame_generation: '2x' })
})

test('Auto on AMD, explicit FSR and XeSS off Intel clamp high multipliers', () => {
  for (const [gpu, generator] of [[amd, 'default'], [intel, 'fsr'], [nvidia, 'xess']]) {
    const app = launcher(gpu, { frame_generator: 'dlss', frame_generation: '3x' })
    app.saveTitleSetting('frame_generator', generator)
    assert.deepEqual(app.batch, { frame_generator: generator, frame_generation: '2x' })
    assert.equal(app.settingValue('frame_generation'), '2x')
  }
})

test('Auto preserves the multiplier on NVIDIA and unknown GPUs, and valid choices stay untouched', () => {
  for (const [gpu, generator, amount] of [
    [nvidia, 'default', '4x'], [undefined, 'default', '4x'], [{ gpu: 'Unknown' }, 'default', '4x'],
    [intel, 'xess', '4x'], [amd, 'default', '2x'], [amd, 'default', 'off'],
  ]) {
    const app = launcher(gpu, { frame_generator: 'dlss', frame_generation: amount })
    app.saveTitleSetting('frame_generator', generator)
    assert.equal(app.settingValue('frame_generation'), amount)
    assert.deepEqual(app.batch, { frame_generator: generator })
  }
})

test('the save confirmation names the selected default option', () => {
  for (const [key, label] of [['frame_generation', 'Frame generation'], ['display_mode', 'Display mode'], ['texture_detail', 'Texture detail']]) {
    const app = launcher(nvidia, {})
    const clicked = segmentedTitleControls[key].find(opt => opt.value === 'default')
    assert.notEqual(clicked.label, 'Auto')
    app.saveTitleSetting(key, clicked.value)
    assert.deepEqual(app.flashes, [label + ': ' + clicked.label])
  }
})

test('switching HDR off confirms Off, the label of the switch position', () => {
  const app = launcher(nvidia, { hdr: 'on' })
  app.saveTitleSetting('hdr', titleSwitchOff.hdr)
  assert.deepEqual(app.flashes, ['HDR: Off'])
})

test('save feedback follows non-default option labels and retains ordinary Auto labels', () => {
  for (const [key, value, label] of [
    ['upscaler', 'off', 'Game Default (TAAU)'], ['taa', '0', 'Off (0)'], ['motion_blur', 'default', 'Auto'],
  ]) {
    const app = launcher(nvidia, {})
    app.saveTitleSetting(key, value)
    assert.deepEqual(app.flashes, [key + ': ' + label])
  }
})
