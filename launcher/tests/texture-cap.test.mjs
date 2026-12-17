import assert from 'node:assert/strict'
import { registerHooks } from 'node:module'
import test from 'node:test'
import { segmentedTitleControls } from '../src/controls.ts'

registerHooks({
  resolve(specifier, context, next) {
    return next(specifier.startsWith('./locales/') || specifier === './i18n' ? specifier + '.ts' : specifier, context)
  },
})
const { renderChoices } = await import('../src/ui.ts')
globalThis.document = { documentElement: {} }

test('texture detail keeps Full as the stored default and selects each saved choice', () => {
  const options = segmentedTitleControls.texture_detail
  const render = saved => renderChoices('setting', 'texture_detail', 'Texture detail', saved, options)
  const selected = html => [...html.matchAll(/data-seg-value="([^"]+)"\s+aria-checked="true"/g)].map(m => m[1])
  // A stored default, as left by the earlier "Full" button, stays Full.
  assert.deepEqual(selected(render('default')), ['default'])
  assert.deepEqual(selected(render('full')), ['default'])
  for (const value of ['auto', 'max 4096 px', 'max 2048 px', 'max 1024 px', '1 level down', '2 levels down']) {
    assert.deepEqual(selected(render(value)), [value], value)
  }
})
