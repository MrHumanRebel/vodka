import { evaluateConfigFit, fitSignature, trimEdits, type ConfigFit } from './budget'
import { icons } from './controls'
import { applyPreset } from './graphics-presets'
import { getLanguage } from './i18n'
import { tx } from './render'
import { state } from './state'
import { views } from './views'
import './vram-fit.css'

const storageKey = 'vodka.dismissedVramFit'
let dismissed: string | null = null
try { dismissed = localStorage.getItem(storageKey) } catch { /* session only */ }
let lastTrim: { signature: string; dataDir: string; undo: ReturnType<typeof trimEdits>['undo'] } | undefined

// Identical fit signatures can belong to different profiles.
export function clearTrimUndo(): void {
  lastTrim = undefined
}

function rememberDismissal(signature: string | null) {
  dismissed = signature
  try {
    if (signature) localStorage.setItem(storageKey, signature)
    else localStorage.removeItem(storageKey)
  } catch { /* session only */ }
}

function fitValues() {
  return { ...state.values, ...state.pendingSettingWrites }
}

function signature() {
  return fitSignature(state.hardware, state.config, fitValues())
}

export function currentFit(): ConfigFit {
  // Hardware detection and the first settings read race at startup. Don't
  // discard a dismissal or offer to trim based on temporary defaults.
  const hardware = state.settingsLoaded && !state.hardwarePending ? state.hardware : undefined
  if (hardware) {
    const key = signature()
    if (dismissed && dismissed !== key) rememberDismissal(null)
    if (lastTrim && (lastTrim.signature !== key || lastTrim.dataDir !== state.config.paths.dataDir)) lastTrim = undefined
  }
  return evaluateConfigFit(hardware, state.config, fitValues())
}

function number(value: number) {
  return value.toLocaleString(getLanguage(), { maximumFractionDigits: 2 })
}

function reasonText({ key, params }: ConfigFit['reasons'][number]) {
  return tx(key, ...params.map(value => Number.isFinite(Number(value)) ? number(Number(value)) : value))
}

export function renderFitBar(fit: ConfigFit): string {
  if (!fit.budget_gb) return ''
  const scale = Math.max(fit.estimated_gb, fit.total_vram_gb)
  const percent = (gb: number) => 100 * gb / scale
  // Keep all contributors visible even if the estimate exceeds physical memory.
  const shade = (index: number) => '--shade:' + [78, 48, 100, 59, 90, 52, 100][index] + '%'
  const parts = fit.segments.map((part, index) =>
    `<i style="width:${percent(part.gb)}%;${shade(index)}"></i>`).join('')
  const legend = fit.segments.map((part, index) =>
    `<span style="${shade(index)}">${tx(part.labelKey)} <bdi>${number(part.gb)}</bdi></span>`).join('')
  return `<div class="fit-meter ${fit.verdict}">
    <div class="fit-summary"><strong>${tx('Approx. VRAM fit')}</strong>
      <span>${tx('{0} / {1} GB usable', number(fit.estimated_gb), number(fit.budget_gb))}</span>
    </div>
    <div class="fit-track" aria-hidden="true" style="--limit:${percent(fit.budget_gb)}%">${parts}</div>
    <div class="fit-legend">${legend}</div>
    ${fit.reasons.map(reason => `<div class="fit-reason">${reasonText(reason)}</div>`).join('')}
  </div>`
}

export function renderFitHint(): string {
  const fit = currentFit()
  if (!fit.budget_gb || dismissed || (!lastTrim && fit.verdict !== 'over')) return ''
  const over = fit.verdict === 'over'
  return `<div class="fit-hint${over ? ' over' : ''}">
    <span>${over ? reasonText(fit.reasons[0]) : tx('Graphics settings trimmed.')}</span>
    ${lastTrim ? `<button type="button" class="link-btn" data-action="undo-fit">${tx('Undo')}</button>`
      : fit.trim_actions.length ? `<button type="button" class="link-btn" data-action="trim-fit">${tx('Trim to fit')}</button>` : ''}
    <button type="button" class="btn sm ghost icon-only" data-action="dismiss-fit" aria-label="${tx('Dismiss')}">${icons.close}</button>
  </div>`
}

export function handleFitAction(action: 'trim-fit' | 'undo-fit' | 'dismiss-fit') {
  if (!state.settingsLoaded || state.hardwarePending || !state.hardware) return
  const fit = currentFit()
  if (action === 'dismiss-fit') {
    if (fit.verdict === 'over') rememberDismissal(signature())
    lastTrim = undefined
  } else if (action === 'undo-fit' && lastTrim) {
    applyPreset(lastTrim.undo)
    lastTrim = undefined
  } else if (action === 'trim-fit' && fit.verdict === 'over' && fit.trim_actions.length && !lastTrim) {
    const { apply, undo } = trimEdits(state.config, fitValues(), fit.trim_actions)
    applyPreset(apply)
    lastTrim = { signature: signature(), dataDir: state.config.paths.dataDir, undo }
  }
  views.updateQuickGraphics()
}
