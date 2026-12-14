import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import test from 'node:test'
import { PALETTE_PRESETS } from '../src/palette.ts'

const css = file => readFileSync(new URL('../src/' + file, import.meta.url), 'utf8')
const rgb = hex => hex.match(/[a-f0-9]{2}/gi).map(pair => parseInt(pair, 16) / 255)
const mix = (a, b, weight) => a.map((channel, i) => channel * weight + b[i] * (1 - weight))

function luminance(rgb) {
  const [r, g, b] = rgb.map(c => c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4)
  return 0.2126 * r + 0.7152 * g + 0.0722 * b
}

function readable(label, foreground, background) {
  const a = luminance(foreground)
  const b = luminance(background)
  const contrast = (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05)
  assert.ok(contrast >= 4.5, label + ' contrast ' + contrast.toFixed(2))
}

test('theme defaults keep descriptions and warnings readable on their actual surfaces', () => {
  const themes = css('theme.css')
  for (const { id, tokens } of PALETTE_PRESETS) {
    const rules = themes.split(`[data-theme="${id}"] {`)[1].split('}')[0]
    for (const [key, value] of Object.entries(tokens)) assert.ok(rules.includes(`--${key}: ${value};`), id + ' ' + key)
    const page = mix(rgb(tokens['bg-elevated']), rgb(tokens.surface), 0.82)
    const muted = rgb(tokens['fg-muted'])
    const warn = rgb(tokens.warn)
    readable(id + ' page', muted, page)
    readable(id + ' raised', muted, rgb(tokens.surface))
    readable(id + ' log', warn, rgb(tokens.bg))
    readable(id + ' experimental', warn, mix(warn, page, 0.09))
    // Hovered log rows sit on the surface token.
    readable(id + ' log hover warning', warn, rgb(tokens.surface))
    readable(id + ' log error', rgb(tokens.danger), rgb(tokens.bg))
    readable(id + ' log hover error', rgb(tokens.danger), rgb(tokens.surface))
  }
})

test('both support links use opaque official brand ink on readable resting and hover backgrounds', () => {
  const shell = css('shell.css')
  const link = shell.split('\n.rail-link {')[1].split('}')[0]
  assert.match(link, /color: var\(--link-fg\);/)
  for (const selector of ['.rail-link', '.rail-link.kofi']) {
    const rules = shell.split('\n' + selector + ' {')[1].split('}')[0]
    const fg = rules.split('--link-fg: ')[1].split(';')[0]
    for (const key of ['--link-bg', '--link-hi']) {
      const color = rules.split(key + ': ')[1].split(';')[0]
      readable(selector + ' ' + key, rgb(fg), rgb(color))
    }
  }
  for (const tag of ['strong', 'small']) {
    const rules = shell.split('\n.rail-link-text ' + tag + ' {')[1].split('}')[0]
    assert.doesNotMatch(rules, /opacity:|color:|text-overflow: ellipsis/)
  }
})
