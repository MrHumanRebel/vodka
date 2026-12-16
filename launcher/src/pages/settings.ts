import { pinKeys } from '../runner-settings'
import { presetAdvice } from '../budget'
import { fitBadges, icons, launchFields, settingsTabs } from '../controls'
import { currentFit, renderFitBar } from '../vram-fit'
import { setNotice, updateSyncPill } from '../feedback'
import { t } from '../i18n'
import { flushSettingWrites, saveConfig } from '../persistence'
import {
  el, focusPath, formatChoiceLabel, formatSliderReadout, launchChoiceLabel, replaceContent, settingValue, tx,
} from '../render'
import { state } from '../state'
import type { LaunchOptions, SettingsTab } from '../types'
import { esc } from '../ui'
import { type Page, views } from '../views'
import { persistBindings } from './keybinds'
import { renderSection } from './settings/rows'
import { settingsSections } from './settings/sections'
import { filterRow, highlighted, searchTerms } from './settings/search'
import { changedSettings } from './settings/defaults'
import './settings/settings.css'

export { applyBestPreset } from './settings/presets'
export { resetActiveSettingsTab, resetSetting } from './settings/defaults'

// A binding save can enqueue a config save when it creates bindings.ini.
// Include edits made while waiting, and stop launch/update if a write fails.
async function flushPendingWrites(): Promise<void> {
  const previousFailure = state.lastSaveFailure
  while (true) {
    if (state.colorSaveTimer !== undefined) {
      window.clearTimeout(state.colorSaveTimer)
      state.colorSaveTimer = undefined
      void saveConfig().catch(() => undefined)
    }
    if (state.bindingsSaveTimer !== undefined) void persistBindings()
    void flushSettingWrites()
    const pending = [state.configQueue, state.settingsQueue, state.bindingsQueue]
    await Promise.all(pending)
    if (pending[0] === state.configQueue && pending[1] === state.settingsQueue && pending[2] === state.bindingsQueue &&
        state.colorSaveTimer === undefined && state.bindingsSaveTimer === undefined && state.settingFlushTimer === undefined) break
  }
  if (state.lastSaveFailure && state.lastSaveFailure !== previousFailure) throw state.lastSaveFailure.error
}

function syncSliderInPlace(key: string): void {
  const current = settingValue(key)
  const slider = document.querySelector<HTMLInputElement>(`input[data-slider="${CSS.escape(key)}"]`)
  if (!slider) return
  const sl = formatSliderReadout(key, current)
  slider.value = String(sl.index)
  slider.setAttribute('aria-valuetext', sl.text)
  slider.style.setProperty('--fill', `${sl.pct}%`)
  slider.classList.toggle('is-default', sl.isDefault)
  const readout = el('slider-readout-' + key)
  if (readout) {
    readout.textContent = sl.text
    readout.classList.toggle('is-default', sl.isDefault)
  }
  syncSettingsCounts()
}

function refreshSettingsViewPreservingFocus(): void {
  if (state.tab === 'Play') {
    views.updateQuickGraphics()
    return
  }
  if (state.tab !== 'Settings') return
  drawSettingsTabContent()
}

function setLaunchOptionValue(key: keyof LaunchOptions, value: string | boolean | number | null): void {
  Object.assign(state.config.launch, { [key]: value })
  const field = launchFields.find(f => f.key === key)
  const label = key === 'resolution' ? t('Resolution') : t(field?.label ?? key)
  const choice = field?.choices?.find(([id]) => id === String(value))
  const valStr = choice ? launchChoiceLabel(choice[1])
    : typeof value === 'boolean' ? (value ? t('On') : t('Off'))
    : value == null ? t('Default') : formatChoiceLabel(String(value))
  void saveConfig(`${label}: ${valStr}`).catch(() => undefined)
  refreshSettingsViewPreservingFocus()
}

function handleLaunchInput(target: HTMLInputElement | HTMLSelectElement, key: keyof LaunchOptions): void {
  if (!target.reportValidity()) return
  const field = launchFields.find(f => f.key === key)
  let value: string | boolean | number | null = target.value
  if (target instanceof HTMLInputElement) {
    if (target.type === 'checkbox') value = target.checked
    else if (target.type === 'number') value = target.value === '' ? null : target.valueAsNumber
  } else if (key === 'subrenderWorkers') {
    value = Number(target.value)
  }
  if (
    typeof value === 'number' &&
    (!Number.isFinite(value) || (field?.control === 'integer' && !Number.isSafeInteger(value)))
  ) {
    setNotice(t('Enter a valid number for {0}.', t(field?.label ?? key)), true)
    return
  }
  setLaunchOptionValue(key, value)
}

function renderSettings(): string {
  return `<div class="settings-shell">
    <div class="settings-tools">
      <div class="search-wrap">
        <span class="search-icon">${icons.search}</span>
        <input type="text" class="input" id="setting-search" value="${esc(state.search)}"
          placeholder="${tx('Search settings…')}" autocomplete="off" spellcheck="false"
          aria-label="${tx('Search settings')}" aria-keyshortcuts="/ Control+k">
        <kbd aria-hidden="true">/</kbd>
        <button type="button" class="search-clear" id="search-clear" data-action="clear-search" aria-label="${tx('Clear search')}">${icons.close}</button>
      </div>
      <button type="button" class="btn sm" id="changed-filter" data-action="changed-filter" aria-pressed="${state.changedOnly}">
        ${tx('Changed')} <b id="changed-count"></b>
      </button>
      <button type="button" class="btn sm ghost" id="reset-tab-btn" data-action="reset-tab"
        title="${tx('Reset section')}" aria-label="${tx('Reset section')}">
        ${icons.revert}<span>${tx('Reset section')}</span>
      </button>
      <span class="sync-pill" id="settings-sync-pill" role="status"></span>
    </div>
    <div class="settings-layout">
      <div class="settings-sections" role="tablist" aria-orientation="vertical" aria-label="${tx('Settings categories')}">
        ${settingsTabs.map(({ id, label }) => `<button type="button" role="tab" id="category-${id}"
          aria-controls="settings-content" data-settings-tab="${id}">
          <span>${tx(label)}${id === 'experimental' ? ' <small id="experimental-count"></small>' : ''}</span>
          <b id="changed-${id}"></b>
        </button>`).join('')}
      </div>
      <div class="settings-content" id="settings-content"></div>
    </div>
  </div>`
}

export function syncSettingsCounts(): void {
  if (!el('settings-content')) return
  const sections = settingsSections(state.definitions.values(), state.config?.linux ? pinKeys : [])
  const changed = changedSettings(sections)
  const filtering = !!state.search.trim() || state.changedOnly
  el('changed-count')!.textContent = String(changed.size)
  el('changed-filter')!.setAttribute('aria-pressed', String(state.changedOnly))
  el('search-clear')!.hidden = !state.search
  const reset = el<HTMLButtonElement>('reset-tab-btn')!
  reset.hidden = filtering
  for (const { id, keys } of sections) {
    const btn = el('category-' + id)!
    const count = keys.filter(key => changed.has(key)).length
    const active = id === state.settingsTab
    btn.tabIndex = active ? 0 : -1
    btn.setAttribute('aria-selected', String(active && !filtering))
    const badge = el('changed-' + id)!
    badge.textContent = String(count)
    badge.hidden = count === 0
    badge.setAttribute('aria-label', t('{0} changed', count))
    if (id === 'experimental') el('experimental-count')!.textContent = String(keys.length)
    if (active) reset.disabled = id === 'keybinds'
      ? !state.bindingsSource || state.bindingsLoading || (!count && !state.bindingsError)
      : !count
  }
  for (const row of document.querySelectorAll<HTMLElement>('#settings-content [data-row-key]')) {
    row.classList.toggle('is-modified', changed.has(row.dataset.rowKey!))
  }
}

function decorateRow(row: HTMLElement, key: string): void {
  const label = row.querySelector<HTMLElement>('.setting-label')!
  const cell = row.querySelector<HTMLElement>('.setting-control-cell')
  if (!cell || ['palette', 'version', 'desktopShortcut', 'importSaves', 'driverProfile'].includes(key)) return
  const existing = cell.querySelector<HTMLButtonElement>('.revert-btn')
  if (existing) {
    // A disabled dependency can still have an explicit preference to clear.
    if (key !== 'frame_generator' || !state.hardwarePending) existing.disabled = false
    return
  }
  const title = tx('Reset {0}', label.textContent ?? key)
  cell.insertAdjacentHTML('afterbegin', `<button type="button" class="btn sm icon-only ghost revert-btn"
    data-action="reset-setting" data-revert-key="${esc(key)}" title="${title}" aria-label="${title}">${icons.revert}</button>`)
}

function drawSettingsTabContent(): void {
  const host = el('settings-content')
  if (!host) return
  const input = el<HTMLInputElement>('setting-search')
  if (input && input.value !== state.search) input.value = state.search
  const terms = searchTerms(state.search)
  const filtering = terms.length > 0 || state.changedOnly
  const sections = settingsSections(state.definitions.values(), state.config?.linux ? pinKeys : [])
  const changed = state.changedOnly ? changedSettings(sections) : undefined
  const fragment = document.createDocumentFragment()
  const fit = currentFit()
  for (const section of sections) {
    if (!filtering && section.id !== state.settingsTab) continue
    if (changed && !section.keys.some(key => changed.has(key))) continue
    const block = document.createElement('section')
    block.className = 'settings-group'
    const meter = !filtering && section.id === 'graphics' ? renderFitBar(fit) : ''
    block.innerHTML = meter + renderSection(section, filtering)
    for (const row of block.querySelectorAll<HTMLElement>('.setting-row')) {
      const key = row.dataset.rowKey ?? row.dataset.pathRow!
      // A capture replaces its key pill with the prompt. Keep the row
      // mounted even if the player found it by searching for that pill.
      const capturing = state.capturingBind?.action === key
      if (!capturing && ((changed && !changed.has(key)) ||
          (terms.length && !filterRow(row, key, state.definitions.get(key), terms, section.label)))) {
        row.remove()
        continue
      }
      row.dataset.rowKey = key
      const flagged = fit.flagged_controls.includes(key)
      for (const badge of fitBadges(key, state.config.launch)) {
        row.querySelector('.setting-label-row')?.insertAdjacentHTML('beforeend',
          `<span class="fit-badge${flagged ? ' flagged' : ''}">${tx(badge)}</span>`)
      }
      if ((key === 'dlssPreset' || key === 'dlssInt8') && flagged) {
        const advice = fit.reasons.find(reason => reason.key === presetAdvice)
        if (advice) row.querySelector('.setting-info')?.insertAdjacentHTML('beforeend',
          `<p class="setting-desc">${tx(advice.key, ...advice.params)}</p>`)
      }
      decorateRow(row, key)
    }
    if (filtering) {
      if (!block.querySelector('.setting-row')) continue
      block.querySelector('.kb-toolbar')?.remove()
      for (const group of block.querySelectorAll('.adv-section, details, .flat-rows')) {
        if (!group.querySelector('.setting-row')) group.remove()
      }
      for (const details of block.querySelectorAll('details')) details.open = true
      block.insertAdjacentHTML('afterbegin', `<h2>${highlighted(t(section.label), terms)}</h2>`)
    }
    fragment.append(block)
  }
  if (!fragment.childElementCount) {
    const empty = document.createElement('div')
    empty.className = 'empty-state'
    empty.setAttribute('role', 'status')
    empty.textContent = terms.length ? t('No settings match “{0}”.', state.search.trim()) : t('All settings are at default.')
    fragment.append(empty)
  }
  host.setAttribute('role', filtering ? 'region' : 'tabpanel')
  host.setAttribute('aria-labelledby', filtering ? 'setting-search' : 'category-' + state.settingsTab)
  // Reopen disclosures before replaceContent restores the focused select.
  if (host.querySelector('.runner-pins[open]')) {
    const pins = fragment.querySelector<HTMLDetailsElement>('.runner-pins')
    if (pins) pins.open = true
  }
  const wasEditing = host.contains(document.activeElement)
  replaceContent(host, fragment)
  if (wasEditing && document.activeElement === document.body) {
    const fallback = terms.length ? 'setting-search' : filtering ? 'changed-filter' : 'category-' + state.settingsTab
    el(fallback)?.focus({ preventScroll: true })
  }
  syncSettingsCounts()
  updateSyncPill()
  if (host.querySelector('[data-process], [data-runtime], [data-action="install-dlss-fg"]')) views.updateChrome()
}

export function selectSettingsSection(section: SettingsTab, selectTab: (tab: 'Settings') => void, path?: string): void {
  state.capturingBind = null
  state.search = ''
  state.changedOnly = false
  state.settingsTab = path ? 'folders' : section
  if (state.tab === 'Settings') drawSettingsTabContent()
  else selectTab('Settings')
  const canvas = el('canvas')
  if (canvas) canvas.scrollTop = 0
  if (path) focusPath(path)
  else el('category-' + section)?.focus()
}

export function handleSettingsShortcut(event: KeyboardEvent): boolean {
  if (state.tab !== 'Settings' || event.isComposing || event.ctrlKey || event.metaKey || event.altKey) return false
  if (event.key === 'Escape' && state.search) {
    state.search = ''
    const input = el<HTMLInputElement>('setting-search')!
    input.value = ''
    input.focus()
    el('canvas')?.scrollTo(0, 0)
    drawSettingsTabContent()
  } else if (event.key === '/' && !(event.target instanceof Element && event.target.closest('input, textarea, select, [contenteditable]'))) {
    el<HTMLInputElement>('setting-search')?.focus()
  } else return false
  event.preventDefault()
  return true
}

const settingsPage: Page = {
  render: renderSettings, mounted: drawSettingsTabContent,
}

export {
  drawSettingsTabContent,
  flushPendingWrites,
  handleLaunchInput,
  refreshSettingsViewPreservingFocus,
  setLaunchOptionValue,
  settingsPage,
  syncSliderInPlace,
}
