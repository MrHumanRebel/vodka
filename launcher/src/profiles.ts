// Named and shareable settings profiles, adapted from @kenmadev's PR #521.
import { invoke } from '@tauri-apps/api/core'
import { open, save } from '@tauri-apps/plugin-dialog'
import { confirmAction } from './confirm'
import { icons } from './controls'
import { setNotice } from './feedback'
import { t } from './i18n'
import { flushPendingWrites } from './pages/settings'
import { el, isBusyProcess, tx } from './render'
import { state } from './state'
import type { Config, Values } from './types'
import { esc } from './ui'
import { views } from './views'
import { clearTrimUndo } from './vram-fit'

function profileEditBlocked(): boolean {
  return state.editingProfile || isBusyProcess() || state.stopping || state.runtimeBusy || state.modsBusy ||
    !!state.setupBusy || state.updateInstalling || !!state.boot.platform?.importPath
}

function profileLabel(name: string): string {
  if (name === 'Default') return t('Default')
  const automatic = /^Profile ([1-9]\d*)$/.exec(name)
  return automatic ? t('Profile {0}', automatic[1]) : name
}

function renderProfileSelect(id: string): string {
  const names = new Set([state.config.activeProfile, ...Object.keys(state.config.profiles)])
  names.delete('Default')
  const ordered = ['Default', ...[...names].sort((a, b) => a.localeCompare(b))]
  return `<div class="select-wrap">
    <select id="${id}" class="select-native" data-profile-select aria-label="${tx('Settings profile')}">
      ${ordered.map(name => `<option value="${esc(name)}"${name === state.config.activeProfile ? ' selected' : ''}>${esc(profileLabel(name))}</option>`).join('')}
      <option value="">${tx('New profile')}</option>
    </select>
    <span class="select-chevron" aria-hidden="true">${icons.chevron}</span>
  </div>`
}

// Preserve the focused slider or text field on the first automatic save.
function refreshProfileControls(): void {
  const play = el('play-profile')
  if (play) play.parentElement!.outerHTML = renderProfileSelect('play-profile')
  const bar = el('settings-profile-bar')
  if (bar && !bar.hidden) bar.innerHTML = renderProfileControls()
  views.updateChrome()
}

function showProfileEditor(kind: 'create' | 'rename'): void {
  const form = el<HTMLFormElement>('new-profile')
  const input = el<HTMLInputElement>('profile-name')
  if (!form || !input || profileEditBlocked()) return
  form.dataset.kind = kind
  input.setAttribute('aria-label', kind === 'rename' ? t('Rename profile') : t('New profile'))
  form.hidden = false
  input.value = kind === 'rename' ? profileLabel(state.config.activeProfile) : ''
  input.focus()
  input.select()
}

type ProfileAction = { kind: 'create' | 'import' | 'rename' | 'select'; name: string } | { kind: 'delete' }

function profileError(error: unknown): string {
  switch (error) {
    case 'profile-name': return t('Use a profile name of 1 to 40 characters.')
    case 'profile-duplicate': return t('A profile with that name already exists.')
    case 'invalid-profile': return t('Choose a valid profile JSON file up to 256 KiB.')
    case 'profile-data': return t('Set the data folder in Settings → Folders to save settings.ini.')
    case 'profile-busy': return t('Wait for the current task to finish before changing profiles.')
    case 'profile-rollback': return t('Could not restore settings.ini. Check your settings before playing.')
    default: return t('Could not save the profile.')
  }
}

type ProfileOperation = ProfileAction | { kind: 'export'; path: string }

async function editProfile(action: ProfileOperation): Promise<void> {
  if (profileEditBlocked()) {
    for (const select of document.querySelectorAll<HTMLSelectElement>('[data-profile-select]')) {
      select.value = state.config.activeProfile
    }
    return
  }
  state.editingProfile = true
  views.updateChrome()
  try {
    // Include pending config, bindings and debounced settings.ini writes.
    // A retry from the previous profile must never run against the next one.
    if (state.pendingPaths?.size && (await Promise.all(state.pendingPaths)).includes(false)) return
    await flushPendingWrites()
    if (state.saveError) {
      setNotice(t('Save failed'), true)
      return
    }
    if (action.kind === 'export') {
      await invoke('export_profile', { path: action.path, config: state.config })
      setNotice(t('Profile exported.'))
      return
    }
    // Serialize profile mutations on configQueue so a concurrent theme click
    // cannot snapshot and overwrite the outgoing profile map.
    let result: [Config, Values] | undefined
    const run = (state.configQueue ?? Promise.resolve()).then(async () => {
      result = await invoke<[Config, Values]>('edit_profile', { config: state.config, action })
      state.config = result[0]
    })
    state.configQueue = run.then(() => undefined, () => undefined)
    await run
    const [next, titleSettings] = result!
    state.settingsRequest++
    state.config = next
    state.values = titleSettings
    state.settingsLoaded = true
    state.saveFlashText = ''
    clearTrimUndo()
    setNotice()
    views.renderPane()
  } catch (error) {
    setNotice(action.kind === 'export' ? t('Could not export the profile.') : profileError(error), true)
    el('notice')?.scrollIntoView({ block: 'nearest' })
  } finally {
    for (const select of document.querySelectorAll<HTMLSelectElement>('[data-profile-select]')) {
      select.value = state.config.activeProfile
    }
    state.editingProfile = false
    views.updateChrome()
    const form = el('new-profile')
    if (form && !form.hidden) el('profile-name')?.focus({ preventScroll: true })
    else el(state.tab === 'Play' ? 'play-profile' : 'settings-profile')?.focus({ preventScroll: true })
  }
}

function renderProfileControls(): string {
  const isDefault = state.config.activeProfile === 'Default' ? ' disabled' : ''
  return `<fieldset class="profile-controls" id="profile-controls" aria-label="${tx('Settings profile')}">
        <p class="profile-note">
          <label for="settings-profile">${tx('Settings profile')}</label><br>
          ${tx('Changes save automatically to the selected profile.')}
        </p>
        <form class="profile-editor" id="new-profile" hidden>
          <input class="input" id="profile-name" maxlength="40" required autocomplete="off" dir="auto"
            aria-label="${tx('Profile name')}" placeholder="${tx('Profile name')}">
          <button type="submit" class="btn sm icon-only primary" aria-label="${tx('Save profile')}" title="${tx('Save profile')}">${icons.check}</button>
        </form>
        ${renderProfileSelect('settings-profile')}
        <button type="button" class="btn sm icon-only" data-action="profile-import"
          aria-label="${tx('Import profile')}" title="${tx('Import profile')}">${icons.download}</button>
        <button type="button" class="btn sm icon-only" data-action="profile-export"
          aria-label="${tx('Export profile')}" title="${tx('Export profile')}">${icons.upload}</button>
        <button type="button" class="btn sm icon-only" data-action="profile-rename"
          aria-label="${tx('Rename profile')}" title="${tx('Rename profile')}"${isDefault}>${icons.edit}</button>
        <button type="button" class="btn sm icon-only" data-action="profile-delete"
          aria-label="${tx('Delete profile')}" title="${tx('Delete profile')}"${isDefault}>${icons.trash}</button>
      </fieldset>`
}

async function runProfileAction(name: string): Promise<void> {
  if (profileEditBlocked()) return
  const selected = state.config.activeProfile
  const filters = [{ name: t('Settings profile'), extensions: ['json'] }]
  try {
    switch (name) {
      case 'profile-import': {
        const path = await open({ title: t('Import profile'), filters })
        if (typeof path === 'string') await editProfile({ kind: 'import', name: path })
        break
      }
      case 'profile-export': {
        const filename = profileLabel(selected).replace(/[<>:"/\\|?*\x00-\x1f]/g, '-').replace(/[. ]+$/, '') || 'vodka'
        const reserved = /^(?:con|prn|aux|nul|com[1-9¹²³]|lpt[1-9¹²³])(?:\.|$)|^launcher-config$/i.test(filename)
        const path = await save({
          title: t('Export profile'),
          defaultPath: `${reserved ? 'vodka-' : ''}${filename}.json`,
          filters,
        })
        if (path && selected === state.config.activeProfile) await editProfile({ kind: 'export', path })
        break
      }
      case 'profile-rename':
        showProfileEditor('rename')
        break
      case 'profile-delete':
        if (await confirmAction(t('Delete profile'), tx('Delete “{0}” and return to the default settings?', profileLabel(selected)),
          t('Delete profile')) && selected === state.config.activeProfile) {
          await editProfile({ kind: 'delete' })
        }
        break
    }
  } catch {
    setNotice(name === 'profile-export' ? t('Could not export the profile.') : t('Could not open the profile.'), true)
  }
}

export { editProfile, profileEditBlocked, refreshProfileControls, renderProfileControls, renderProfileSelect, runProfileAction, showProfileEditor }
