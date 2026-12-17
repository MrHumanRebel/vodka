import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { registerHooks } from 'node:module'
import test from 'node:test'
import { runInNewContext } from 'node:vm'
import ts from 'typescript'
import { launcherScript, statements } from './launcher-source.mjs'
import {
  dualsenseFields, friendlyDescriptions, launchFields, pathFields, percentageKeys, percentageSlider, segmentedTitleControls,
} from '../src/controls.ts'
import { LAUNCHER_LANGUAGES, setLanguage, t } from '../src/i18n.ts'
import {
  actionContexts, bindingChanged, bindingConflicts, bindingDefaults, defaultKeys, resetBinding,
} from '../src/pages/settings/bindings.ts'

registerHooks({
  resolve(specifier, context, next) {
    return next(specifier.startsWith('.') && !specifier.endsWith('.ts') ? specifier + '.ts' : specifier, context)
  },
})
const { settingsSections, startOnly } = await import('../src/pages/settings/sections.ts')
const { renderChoices } = await import('../src/ui.ts')
const { highlighted, matchesTerms, searchAliases, searchTerms } = await import('../src/pages/settings/search.ts')
const rust = path => readFileSync(new URL(path, import.meta.url), 'utf8')
const bindings = rust('../src-tauri/src/bindings.rs')
const title = rust('../../crates/larp-game/src/settings.rs')
const singles = JSON.parse(bindings.match(/const SINGLE_KEY_ACTIONS:[^=]+= &(\[[^;]+\]);/)[1].replace(/,\s*\]/, ']'))
const regular = [...title.matchAll(/key: "([^"]+)"[\s\S]*?target: ([^,\n]+)[\s\S]*?when: When::(\w+)/g)]
const raw = [...title.matchAll(/untested\("([^"]+)".*When::(\w+)/g)]
const definitions = [
  ...regular.map(([, key]) => ({ key, advanced: false })),
  ...raw.map(([, key]) => ({ key, advanced: true })),
]

test('each editable launcher, title, path and binding setting has exactly one section', () => {
  const sections = settingsSections(definitions)
  assert.equal(sections.length, 10)
  assert.equal(raw.length, 81)
  assert.deepEqual(sections.find(s => s.id === 'experimental').keys, raw.map(m => m[1]))
  const actions = [...bindings.match(/const ACTION_KEYS:[^=]+= &(\[[^;]+\]);/)[1].matchAll(/"(\w+)"/g)].map(m => m[1])
  const expected = [
    ...[...launchFields, ...pathFields, ...definitions].map(f => f.key),
    ...actions, ...Object.keys(bindingDefaults),
    'theme', 'palette', 'language', 'uiScale', 'version', 'importSaves', 'driverProfile',
    'rememberWindowState', 'desktopShortcut',
  ]
  const keys = sections.flatMap(s => s.keys)
  assert.equal(keys.length, new Set(keys).size)
  assert.deepEqual(keys.sort(), expected.sort())
  assert.deepEqual(Object.keys(actionContexts).sort(), actions.sort())
  assert.deepEqual([...startOnly].sort(), [
    ...regular.filter(m => m[3] === 'Start').map(m => m[1]),
    ...raw.filter(m => m[2] === 'Start').map(m => m[1]), 'prompts',
  ].sort())
})

test('Game pairs the experimental rain toggle with its live F10 override', () => {
  const game = settingsSections(definitions).find(s => s.id === 'game')
  const toggle = launchFields.find(f => f.key === 'rainFix')
  assert.equal(toggle.label, 'Rain Fix (Experimental)')
  assert.equal(toggle.control, 'toggle')
  assert.ok(game.keys.includes('rainFix'))
  assert.ok(game.keys.includes('rain_fix'))
  assert.equal(regular.find(m => m[1] === 'rain_fix')[3], 'Now')
})

const stickKeys = ['left_stick_sensitivity', 'left_stick_curve', 'right_stick_sensitivity', 'right_stick_curve']

test('Controller lists each live stick setting exactly once after DualSense', () => {
  const sections = settingsSections(definitions)
  assert.deepEqual(sections.find(s => s.id === 'controller').keys, [...dualsenseFields, ...stickKeys])
  for (const key of stickKeys) {
    assert.equal(sections.flatMap(s => s.keys).filter(k => k === key).length, 1, key)
    assert.equal(regular.find(m => m[1] === key)[3], 'Now', key)
  }
})

test('both curve controls select Linear for missing and explicit linear values', () => {
  for (const key of ['left_stick_curve', 'right_stick_curve']) {
    const options = segmentedTitleControls[key]
    assert.deepEqual(options.map(o => [o.value, o.label]), [['default', 'Linear'], ['quadratic', 'Quadratic']])
    for (const value of ['default', 'linear', 'quadratic']) {
      const html = renderChoices('setting', key, key, value, options)
      const selected = [...html.matchAll(/aria-checked="true"[^>]*>([^<]+)<\/button>/g)]
      assert.deepEqual(selected.map(m => m[1]), [value === 'quadratic' ? 'Quadratic' : 'Linear'], key + ' ' + value)
    }
  }
})

test('percentage sliders round-trip all runtime choices, including irregular steps and 100% defaults', () => {
  assert.deepEqual([...percentageKeys].sort(), [
    'crowd_density', 'draw_scale', 'left_stick_sensitivity', 'panel_scale', 'right_stick_sensitivity', 'traffic_density',
  ])
  for (const key of percentageKeys) {
    const name = title.split('key: "' + key + '"')[1].match(/choices: (\w+)/)[1]
    const choices = [...title.split('const ' + name + ':')[1].split('];')[0].matchAll(/c\("(\d+%)"/g)].map(m => m[1])
    if (key.endsWith('_stick_sensitivity')) {
      assert.deepEqual(choices, [
        '25%', '50%', '60%', '70%', '80%', '90%', '100%', '110%', '120%', '130%', '140%', '150%', '175%', '200%',
      ], key)
    }
    assert.ok(choices.length >= 5)
    for (const [index, value] of choices.entries()) {
      const slider = percentageSlider(choices, value)
      assert.equal(slider.index, index)
      assert.equal(slider.text, value)
      assert.equal(slider.isDefault, false)
      assert.equal(slider.max, choices.length - 1)
    }
    const auto = percentageSlider(choices, 'default')
    assert.equal(auto.text, '100%')
    assert.equal(auto.isDefault, true)
    assert.equal(auto.index, choices.indexOf('100%'))
  }
})

test('all 13 catalogs and English fallback cover the eight stick messages', async () => {
  globalThis.document = { documentElement: {} }
  const messages = new Set(stickKeys.flatMap(key => [
    regular.find(m => m[1] === key)[0].match(/label: "([^"]+)"/)[1],
    friendlyDescriptions[key],
    ...(segmentedTitleControls[key] ?? []).map(o => o.label),
  ]))
  assert.equal(messages.size, 8)
  const locales = LAUNCHER_LANGUAGES.map(([code]) => code).filter(code => code !== 'auto' && code !== 'en')
  assert.equal(new Set(locales).size, 13)
  try {
    for (const code of locales) {
      const catalog = (await import('../src/locales/' + code + '.ts')).default
      await setLanguage(code, null)
      for (const message of messages) {
        assert.ok(catalog[message]?.trim(), code + ' missing ' + message)
        assert.equal(t(message), catalog[message], code + ' ' + message)
      }
    }
  } finally {
    await setLanguage('en', null)
  }
  for (const message of messages) assert.equal(t(message), message)
})

test('search combines translated and source hints, keys, raw settings, and safely highlighted punctuation', async () => {
  globalThis.document = { documentElement: {} }
  await setLanguage('de', null)
  const translated = t('Console Profile')
  assert.notEqual(translated, 'Console Profile')
  assert.ok(matchesTerms(searchAliases('console'), searchTerms(translated + ' Series S')))
  const rawSetting = { key: 'bvh_quality', label: 'Ray-tracing structure quality', description: 'Ray detail', choices: ['high'] }
  assert.ok(matchesTerms(searchAliases(rawSetting.key, rawSetting), searchTerms('BVH_ detail high')))
  assert.ok(!matchesTerms(searchAliases('Horn'), searchTerms('headlights')))
  assert.equal(highlighted('A+B <b> a+b', searchTerms('a+b')), '<mark>A+B</mark> &lt;b&gt; <mark>a+b</mark>')
  assert.equal(highlighted('<script>', searchTerms('<')), '<mark>&lt;</mark>script&gt;')
  await setLanguage('en', null)
})

test('both DLSS 5 spellings find neural rendering and its resolution in every language', async () => {
  globalThis.document = { documentElement: {} }
  const scale = { label: 'Neural Rendering resolution' }
  try {
    for (const [language] of LAUNCHER_LANGUAGES) {
      if (language === 'auto') continue
      await setLanguage(language, null)
      for (const query of ['DLSS5', 'dlss5', 'DLSS 5']) {
        for (const key of ['neural_rendering', 'neural_rendering_scale']) {
          assert.ok(matchesTerms(searchAliases(key), searchTerms(query)), [language, key, query].join(' '))
        }
      }
      const aliases = searchAliases('neural_rendering_scale', scale)
      assert.ok(matchesTerms(aliases, searchTerms('DLSS5 resolution')))
      assert.ok(matchesTerms(aliases, searchTerms('DLSS 5 ' + t(scale.label))))
      assert.ok(!matchesTerms(searchAliases('frame_generation'), searchTerms('DLSS5')))
    }
  } finally {
    await setLanguage('en', null)
  }
})

test('binding row defaults exactly match Rust, with the non-editable enabled flag left untouched', () => {
  const defaults = bindings.split('impl Default for Bindings')[1].split('fn default_path')[0]
  const expected = Object.fromEntries([...defaults.matchAll(/\("(\w+)", &(\[[^\]]*\])\[\.\.\]\)/g)].map(m => [m[1], JSON.parse(m[2])]))
  assert.deepEqual(defaultKeys, expected)
  const props = Object.fromEntries([...defaults.matchAll(/^\s+(\w+): ("[^"]+"|true|false|[\d.]+)(?:\.to_owned\(\))?,/gm)]
    .map(m => [m[1].replace(/_(.)/g, (_, c) => c.toUpperCase()), JSON.parse(m[2])]))
  assert.deepEqual({ enabled: true, ...bindingDefaults }, props)
  const b = { enabled: false, ...bindingDefaults, keys: structuredClone(defaultKeys) }
  b.keys.A.reverse()
  b.invertY = true
  for (const key of ['A', 'invertY']) {
    assert.equal(bindingChanged(b, key), true)
    resetBinding(b, key)
    assert.equal(bindingChanged(b, key), false)
  }
  assert.equal(b.enabled, false)
  assert.notEqual(b.keys.A, defaultKeys.A)
})

test('#1564 Space and Shift stay available for on-foot prompts, with clashes on the same action context only', () => {
  assert.equal(bindingConflicts(defaultKeys, singles).size, 0)
  const conflicts = bindingConflicts({ ...defaultKeys, B: ['R', '0x20'], Sprint: ['RShift'] }, singles)
  assert.deepEqual(conflicts.get('X'), [{ index: 0, others: ['B'] }])
  // B also cancels in the vehicle context. It collides with both actions,
  // while Jump and Handbrake never collide with each other.
  assert.deepEqual(conflicts.get('B'), [{ index: 1, others: ['X', 'Handbrake'] }])
  assert.deepEqual(conflicts.get('Handbrake'), [{ index: 0, others: ['B'] }])
  assert.deepEqual(conflicts.get('A'), [{ index: 0, others: ['Sprint'] }])
  assert.ok(!conflicts.has('AircraftPitchForward'))
  assert.equal(bindingConflicts({ A: ['LShift'], Sprint: ['0xA1'] }, singles).size, 0)
})

test('#278 Horn, driving, aircraft, crouch and dive respect seat-specific overrides and single-key slots', () => {
  const keys = { Horn: ['LCtrl'], LS: ['Ctrl'], Dive: ['Ctrl'], AircraftPitchBack: ['Ctrl'], Handbrake: ['Space'] }
  assert.equal(bindingConflicts(keys, singles).size, 0)
  const conflicts = bindingConflicts({ ...keys, Horn: ['Space', 'H'], Headlights: ['H'], AircraftGear: ['0xA2'] }, singles)
  assert.deepEqual(conflicts.get('Horn'), [{ index: 0, others: ['Handbrake'] }])
  assert.ok(!conflicts.has('Headlights'))
  assert.deepEqual(conflicts.get('AircraftGear'), [{ index: 0, others: ['AircraftPitchBack'] }])
  assert.deepEqual(bindingConflicts({ Horn: ['0x48'], Headlights: ['H'] }, singles).get('Horn'), [{ index: 0, others: ['Headlights'] }])
})

test('Clear removes one colliding slot and saves once, preserving unrelated keys and actions', () => {
  const handlers = statements.filter(n => ts.isFunctionDeclaration(n) && ['handleBindingClick', 'commitCapturedKey'].includes(n.name?.text))
  const saves = []
  const state = {
    boot: { singleKeyActions: singles }, bindingsState: { keys: { B: ['R', 'Space', 'Backspace'], X: ['Space'], Horn: ['H'] } },
    drawSettingsTabContent() {}, el() {}, t: String, persistBindings(label) { saves.push(label) },
  }
  runInNewContext(launcherScript(handlers.map(h => h.getText()).join('\n')), state)
  assert.equal(state.handleBindingClick({ dataset: { kbRemove: 'B', kbIndex: '1' } }), true)
  assert.deepEqual(structuredClone(state.bindingsState.keys), { B: ['R', 'Backspace'], X: ['Space'], Horn: ['H'] })
  state.capturingBind = { action: 'Horn', index: null }
  state.commitCapturedKey('N')
  assert.deepEqual(state.bindingsState.keys.Horn, ['H'])
  assert.deepEqual(saves, ['Keybind removed'])
})

function resetFixture() {
  const names = ['changedSettings', 'resetActiveSettingsTab', 'isFieldModified', 'isTitleModified', 'isLaunchModified', 'settingValue']
  const handlers = statements.filter(node => ts.isFunctionDeclaration(node) && names.includes(node.name?.text))
  const calls = []
  const state = {
    tab: 'Settings', settingsTab: 'graphics', search: '', changedOnly: false, t, settingsSections,
    definitions: new Map(definitions.map(d => [d.key, { ...d, launchOnly: d.key === 'resolution' }])),
    config: { launch: { console: 'series-x', resolution: 'default' }, language: 'auto', paths: { gameDir: 'game', bindings: 'custom.ini' } },
    boot: { defaultLaunch: { console: 'series-s', resolution: 'default' } },
    values: { frame_rate: '30', draw_scale: '85%', bvh_quality: 'high' }, pendingSettingWrites: { frame_rate: '60' },
    bindingChanged, bindingsState: { ...bindingDefaults, invertY: true, keys: defaultKeys },
    hasCustomTokenOverrides: () => false, detectActivePreset: () => 'ember', readUiScale: () => 'auto',
    confirmSection: async () => false, saveConfig: () => calls.push('config'),
    flushSettingWrites: () => calls.push({ ...state.pendingSettingWrites }), drawSettingsTabContent() {},
  }
  runInNewContext(launcherScript(handlers.map(node => node.getText().replace(/^export /, '')).join('\n')), state)
  return { state, calls, changed: () => [...state.changedSettings(settingsSections(definitions))].sort() }
}

test('Changed combines live edits, optional paths, bindings and raw settings without counting install paths', () => {
  const { state, changed } = resetFixture()
  assert.deepEqual(changed(), ['bindings', 'bvh_quality', 'console', 'draw_scale', 'frame_rate', 'invertY'])
  state.pendingSettingWrites.frame_rate = 'default'
  state.config.paths.bindings = ''
  state.bindingsState.invertY = false
  state.config.language = 'de'
  state.readUiScale = () => '1.3'
  state.hasCustomTokenOverrides = () => true
  assert.deepEqual(changed(), ['bvh_quality', 'console', 'draw_scale', 'language', 'theme', 'uiScale'])
  state.config.rememberWindowState = false
  assert.deepEqual(changed(), ['bvh_quality', 'console', 'draw_scale', 'language', 'rememberWindowState', 'theme', 'uiScale'])
})

test('section reset requires confirmation, cannot run through filters and only resets that section', async () => {
  const { state, calls, changed } = resetFixture()
  await state.resetActiveSettingsTab({})
  state.confirmSection = async () => true
  state.changedOnly = true
  await state.resetActiveSettingsTab({})
  state.changedOnly = false
  state.search = 'frame'
  await state.resetActiveSettingsTab({})
  assert.deepEqual(calls, [])
  state.search = ''
  await state.resetActiveSettingsTab({})
  assert.deepEqual(calls, [{ frame_rate: 'default' }, 'config'])
  assert.deepEqual(changed(), ['bindings', 'bvh_quality', 'draw_scale', 'invertY'])
  assert.equal(state.config.launch.console, 'series-s')
})
