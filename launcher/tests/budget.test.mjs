import assert from 'node:assert/strict'
import { readFileSync, readdirSync } from 'node:fs'
import { registerHooks } from 'node:module'
import test from 'node:test'
import { runInNewContext } from 'node:vm'
import ts from 'typescript'
import { fitBadges } from '../src/controls.ts'
import { launcherScript, modules, statements } from './launcher-source.mjs'

registerHooks({
  resolve(specifier, context, next) {
    return next(specifier === './controls' ? specifier + '.ts' : specifier, context)
  },
})
const { evaluateConfigFit, fitSignature, trimEdits, presetAdvice, minimumVramAdvice } = await import('../src/budget.ts')
const cases = JSON.parse(readFileSync(new URL('budget-cases.json', import.meta.url)))
const config = (launch = {}) => ({
  launch: { console: 'series-s', resolution: 'default', dlssPreset: 'default', dlssInt8: 'off', ...launch },
  paths: { dataDir: 'data' },
})
const ampere = { arch: 'ampere', vendorId: 0x10de, vramBytes: 8 * 2 ** 30 }
const stacked = {
  frame_rate: '60', ray_reconstruction: 'on', neural_rendering: 'on', frame_warp: 'on',
  frame_generation: '4x', upscaler_mode: 'native',
}

for (const c of cases) {
  test('Shared GPU case - ' + c.name, () => {
    const hw = { gpu: c.gpu, arch: c.arch, vramBytes: c.gb * 2 ** 30 }
    const cfg = config(c.launch)
    const fit = evaluateConfigFit(hw, cfg, c.settings)
    assert.deepEqual(fit, evaluateConfigFit(hw, cfg, c.settings))
    assert.equal(fit.verdict, c.verdict, c.gpu)
    assert.equal(fit.estimated_gb, c.estimate, c.gpu)
    assert.equal(fit.budget_gb, c.budget, c.gpu)
    assert.deepEqual(fit.flagged_controls, c.flagged, c.gpu)
    assert.deepEqual(fit.trim_actions.map(a => a.key), c.trim, c.gpu)
    assert.ok(fit.reasons.length <= 3)
    assert.equal(fit.reasons.length === 0, c.verdict === 'fits')
    assert.equal(Number(fit.segments.reduce((sum, s) => sum + s.gb, 0).toFixed(2)), c.estimate)
  })
}

test('trim and undo contain only affected controls and skip inactive features and pinned settings', () => {
  const cfg = config({ console: 'series-x', dlssPreset: 'M' })
  const values = Object.freeze({ ...stacked })
  const fit = evaluateConfigFit(ampere, cfg, values)
  assert.equal(fit.estimated_gb, 9.95)
  assert.deepEqual(fit.trim_actions.map(a => a.key), [
    'neural_rendering', 'ray_reconstruction', 'frame_warp', 'dlssPreset', 'frame_generation', 'upscaler_mode',
  ])
  const { apply, undo } = trimEdits(cfg, values, fit.trim_actions)
  assert.deepEqual(apply.launch, { dlssPreset: 'default' })
  assert.deepEqual(undo.launch, { dlssPreset: 'M' })
  const after = evaluateConfigFit(ampere, config({ ...cfg.launch, ...apply.launch }), { ...values, ...apply.settings })
  assert.equal(after.verdict, 'tight')
  assert.deepEqual(after.trim_actions, [])
  assert.deepEqual(after.reasons[0].params, ['0.55'])
  assert.deepEqual({ ...values, ...apply.settings, ...undo.settings }, values)
  for (const edit of [apply, undo]) assert.ok(!('frame_rate' in edit.settings))
  const linux = { ...cfg, linux: { pins: { frame_generation: '3x', upscaler_mode: 'quality' } } }
  const pinned = evaluateConfigFit(ampere, linux, values)
  assert.ok(!pinned.segments.some(s => s.id === 'neural_rendering'))
  assert.equal(pinned.segments.find(s => s.id === 'frame_generation').gb, 0.6)
  assert.ok(!pinned.trim_actions.some(a => a.key in linux.linux.pins))
  const off = evaluateConfigFit(ampere, cfg, { ...values, upscaler: 'off', frame_generation: 'off' })
  assert.deepEqual(off.trim_actions, [])
  const fallback = evaluateConfigFit(ampere, config({ resolution: '3840x2160' }), { upscaler_mode: 'native' })
  assert.equal(fallback.estimated_gb, 6.65)
  const disabled = evaluateConfigFit(ampere, cfg, { ...values, frame_generator: 'fsr' })
  assert.ok(!disabled.segments.some(s => s.id === 'frame_warp'))
})

test('badges follow the selected profile, default output size and experimental preset', () => {
  const { launch } = config()
  assert.deepEqual(fitBadges('resolution', launch), [])
  assert.deepEqual(fitBadges('console', launch), [])
  assert.deepEqual(fitBadges('dlssPreset', launch), [])
  assert.deepEqual(fitBadges('frame_warp', launch), ['Experimental'])
  assert.deepEqual(fitBadges('frame_generation', launch), ['Heavy VRAM'])
  for (const key of ['ray_reconstruction', 'neural_rendering']) {
    assert.deepEqual(fitBadges(key, launch), ['Experimental', 'Heavy VRAM'])
  }
  launch.console = 'series-x'
  for (const key of ['resolution', 'console']) assert.deepEqual(fitBadges(key, launch), ['Heavy VRAM'])
  for (const dlssPreset of ['L', 'M']) assert.deepEqual(fitBadges('dlssPreset', { ...launch, dlssPreset }), ['Experimental'])
})

// Run the real hint, meter and preset writer with the same host boundaries as Play.
const view = modules.find(file => file.fileName === 'vram-fit.ts')
const preset = statements.find(node => ts.isFunctionDeclaration(node) && node.name?.text === 'applyPreset')
const profileHandlers = statements.filter(node => ts.isFunctionDeclaration(node) &&
  ['profileEditBlocked', 'editProfile', 'profileError', 'isBusyProcess'].includes(node.name?.text))
const script = launcherScript([...view.statements.filter(node => !ts.isImportDeclaration(node)), preset, ...profileHandlers]
  .map(node => node.getText().replace(/^export /, '')).join('\n'))

function fixture(storage = new Map()) {
  const app = {
    config: config({ console: 'series-x', dlssPreset: 'M' }), hardware: ampere, hardwarePending: false,
    settingsLoaded: true, values: { ...stacked }, pendingSettingWrites: {}, writes: [], evaluateConfigFit, trimEdits, fitSignature,
    tx: (key, ...params) => key.replace(/\{(\d+)\}/g, (_, index) => params[index]), icons: { close: 'X' },
    getLanguage: () => 'en', updateQuickGraphics() {}, saveConfig: async () => {},
    localStorage: { getItem: k => storage.get(k), setItem: (k, v) => storage.set(k, v), removeItem: k => storage.delete(k) },
    flushSettingWrites() { app.writes.push(app.pendingSettingWrites); app.pendingSettingWrites = {} },
  }
  runInNewContext(script, app)
  return app
}

test('only over shows a hint, dismissal survives restart and unrelated changes, then expires', () => {
  const storage = new Map()
  let app = fixture(storage)
  assert.match(app.renderFitHint(), /trim-fit/)
  app.handleFitAction('dismiss-fit')
  app = fixture(storage)
  app.hardwarePending = true
  assert.equal(app.renderFitHint(), '')
  app.hardwarePending = false
  app.settingsLoaded = false
  app.values = {}
  assert.equal(app.renderFitHint(), '')
  app.handleFitAction('trim-fit')
  assert.equal(app.writes.length, 0)
  app.values = { ...stacked }
  app.settingsLoaded = true
  app.values.frame_rate = '40'
  assert.equal(app.renderFitHint(), '')
  app.values.frame_generation = '3x'
  assert.match(app.renderFitHint(), /trim-fit/)
  app.values.frame_generation = '4x'
  assert.match(app.renderFitHint(), /trim-fit/)
  app.config = config({ dlssPreset: 'M' })
  app.values = {}
  assert.equal(app.renderFitHint(), '')
  assert.match(app.renderFitBar(app.currentFit()), /Try preset K/)
  for (const vramBytes of [0, null, undefined]) {
    app.hardware = { ...ampere, vramBytes }
    const fit = app.currentFit()
    assert.equal(fit.verdict, 'fits')
    assert.deepEqual(fit.reasons, [])
    assert.equal(app.renderFitBar(fit), '')
    assert.equal(app.renderFitHint(), '')
  }
  app.hardware = { arch: 'blackwell', vramBytes: 16 * 2 ** 30 }
  app.values = { ...stacked }
  assert.equal(app.renderFitHint(), '')
  const bar = app.renderFitBar(app.currentFit())
  assert.match(bar, /fit-meter fits/)
  assert.match(bar, /Approx. VRAM fit/)
  assert.match(bar, /Ray Reconstruction/)
  assert.doesNotMatch(bar, /fit-reason/)
})

test('one click trim and Undo preserve intervening FPS edits and discard stale Undo', () => {
  const app = fixture()
  const original = structuredClone(app.config)
  app.handleFitAction('trim-fit')
  assert.match(app.renderFitHint(), /undo-fit/)
  app.hardware = undefined
  assert.equal(app.renderFitHint(), '')
  app.hardware = ampere
  assert.equal(app.currentFit().verdict, 'tight')
  assert.equal(app.config.launch.console, 'series-x')
  app.values.frame_rate = '40'
  app.handleFitAction('undo-fit')
  assert.deepEqual(app.config, original)
  assert.deepEqual(app.values, { ...stacked, frame_rate: '40' })
  assert.equal(app.writes.length, 2)
  assert.ok(app.writes.every(batch => !('frame_rate' in batch)))
  app.handleFitAction('trim-fit')
  app.values.frame_generation = '2x'
  assert.doesNotMatch(app.renderFitHint(), /undo-fit/)
  app.handleFitAction('undo-fit')
  assert.equal(app.values.frame_generation, '2x')
})

test('trim clears INT8 on the launch config, undo restores it and mode changes invalidate dismissal', () => {
  const app = fixture()
  app.config = config({ console: 'series-x', dlssInt8: 'm-perf' })
  app.values = { ray_reconstruction: 'on' }
  app.handleFitAction('dismiss-fit')
  assert.equal(app.renderFitHint(), '')
  app.config.launch.dlssInt8 = 'm-int8'
  assert.match(app.renderFitHint(), /trim-fit/)
  app.handleFitAction('trim-fit')
  assert.equal(app.config.launch.dlssInt8, 'off')
  assert.deepEqual({ ...app.writes.at(-1) }, { ray_reconstruction: 'off' })
  assert.equal(app.currentFit().verdict, 'tight')
  app.handleFitAction('undo-fit')
  assert.equal(app.config.launch.dlssInt8, 'm-int8')
  assert.equal(app.values.ray_reconstruction, 'on')
})

test('trim restores inherited choices and never offers a no-op on a small GPU', () => {
  const app = fixture()
  app.hardware = { ...ampere, vramBytes: 6.25 * 2 ** 30 }
  app.config = config()
  app.values = { frame_rate: '120' }
  assert.equal(app.currentFit().verdict, 'over')
  app.handleFitAction('trim-fit')
  assert.equal(app.values.upscaler_mode, 'performance')
  app.handleFitAction('undo-fit')
  assert.deepEqual(app.values, { frame_rate: '120' })
  assert.equal(app.writes.at(-1).upscaler_mode, 'default')
  app.hardware = { ...ampere, vramBytes: 4 * 2 ** 30 }
  app.values.upscaler_mode = 'performance'
  assert.equal(app.currentFit().verdict, 'over')
  assert.doesNotMatch(app.renderFitHint(), /trim-fit/)
  assert.match(app.renderFitHint(), /dismiss-fit/)
})

test('6 GB stays over after Trim, explains the minimum in both views and keeps Undo', () => {
  const app = fixture()
  app.hardware = { ...ampere, vramBytes: 6 * 2 ** 30 }
  app.config = config()
  app.values = { texture_detail: '2 levels down' }
  assert.match(app.renderFitHint(), /trim-fit/)
  assert.ok(!app.renderFitHint().includes(minimumVramAdvice))
  app.handleFitAction('trim-fit')
  const fit = app.currentFit()
  assert.equal(fit.verdict, 'over')
  assert.equal(fit.estimated_gb, 5.4)
  assert.equal(fit.budget_gb, 5.28)
  assert.deepEqual(fit.trim_actions, [])
  assert.ok(app.renderFitBar(fit).includes(minimumVramAdvice))
  assert.match(app.renderFitBar(fit), /5\.4 \/ 5\.28 GB usable/)
  assert.ok(app.renderFitHint().includes(minimumVramAdvice))
  assert.doesNotMatch(app.renderFitHint(), /trim-fit/)
  assert.match(app.renderFitHint(), /undo-fit/)
  app.handleFitAction('undo-fit')
  assert.deepEqual(app.values, { texture_detail: '2 levels down' })
  assert.match(app.renderFitHint(), /trim-fit/)

  app.values.upscaler_mode = 'performance'
  assert.ok(app.renderFitHint().includes(minimumVramAdvice))
  assert.doesNotMatch(app.renderFitHint(), /trim-fit|undo-fit/)
  app.handleFitAction('trim-fit')
  assert.equal(app.writes.length, 2)
  app.handleFitAction('dismiss-fit')
  assert.equal(app.renderFitHint(), '')
  assert.ok(app.renderFitBar(app.currentFit()).includes(minimumVramAdvice))
})

test('minimum warning uses physical memory before rounding and only applies when over', () => {
  const cfg = config({ resolution: '7680x4320' })
  const values = { upscaler_mode: 'performance' }
  for (const vramBytes of [7.5 * 2 ** 30 - 1, 7.5 * 2 ** 30, 8 * 2 ** 30]) {
    const fit = evaluateConfigFit({ ...ampere, vramBytes }, cfg, values)
    assert.equal(fit.verdict, 'over')
    assert.deepEqual(fit.trim_actions, [])
    assert.equal(fit.reasons[0].key === minimumVramAdvice, vramBytes < 7.5 * 2 ** 30)
  }
  const tight = evaluateConfigFit({ ...ampere, vramBytes: 6.25 * 2 ** 30 }, config(), values)
  assert.equal(tight.verdict, 'tight')
  assert.notEqual(tight.reasons[0].key, minimumVramAdvice)
})

test('VRAM labels and all structured reasons are translated across the 13 catalogs', async () => {
  const locales = new URL('../src/locales/', import.meta.url)
  const files = readdirSync(locales).filter(file => file.endsWith('.ts'))
  assert.equal(files.length, 13)
  const keys = ['Approx. VRAM fit', '{0} / {1} GB usable', 'Heavy VRAM', 'Experimental', 'Trim to fit', 'Undo',
    'Graphics settings trimmed.', 'Dismiss', presetAdvice, minimumVramAdvice,
    'Estimated VRAM use meets or exceeds the usable budget of {0} GB.', 'At most {0} GB of VRAM headroom.',
    ...fixture().currentFit().segments.slice(1).map(s => s.labelKey)]
  for (const file of files) {
    const { default: catalog } = await import(new URL(file, locales))
    for (const key of keys) {
      assert.ok(catalog[key]?.trim(), file + ' ' + key)
      assert.deepEqual(catalog[key].match(/\{\d+\}/g)?.sort(), key.match(/\{\d+\}/g)?.sort())
    }
  }
})

test('profile operations refresh fit and drop Trim Undo even for identical settings', async () => {
  for (const kind of ['select', 'create', 'import', 'delete']) {
    const app = fixture()
    app.handleFitAction('trim-fit')
    assert.match(app.renderFitHint(), /undo-fit/)
    const next = { ...structuredClone(app.config), activeProfile: kind === 'delete' ? 'Default' : 'New' }
    const values = { ...app.values }
    const calls = []
    Object.assign(app, {
      boot: {}, settingsRequest: 7, settingsLoaded: false,
      updateChrome() {}, el() {}, document: { querySelectorAll: () => [] },
      flushPendingWrites: async () => { calls.push('flush') },
      invoke: async command => { calls.push(command); return [next, values] },
      setNotice(message) { assert.equal(message, undefined) },
      renderPane() {
        calls.push('render')
        app.bar = app.renderFitBar(app.currentFit())
        app.hint = app.renderFitHint()
      },
    })
    await app.editProfile({ kind, name: 'New' })
    assert.deepEqual(calls, ['flush', 'edit_profile', 'render'])
    assert.equal(app.settingsRequest, 8)
    assert.equal(app.config, next)
    assert.equal(app.values, values)
    assert.match(app.bar, /Approx. VRAM fit/)
    assert.doesNotMatch(app.hint, /undo-fit/)
    app.handleFitAction('undo-fit')
    assert.equal(app.writes.length, 1)
  }
})
