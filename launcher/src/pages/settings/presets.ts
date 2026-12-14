import { icons } from '../../controls'
import { presetOverrides, upscalingPresetLabel } from '../../graphics-presets'
import { t } from '../../i18n'
import { getFieldDimState, isBusyProcess, isNvidiaGpu, settingValue, tx } from '../../render'
import { state } from '../../state'
import { esc } from '../../ui'

function renderUpscalingPreset(): string {
  if (state.hardwarePending) return ''
  const nvidia = isNvidiaGpu()
  const excluded = presetOverrides().length > 0
  return `<div class="upscaling-preset">
    <span class="setting-desc">${esc(upscalingPresetLabel(nvidia))}
      ${excluded ? `<button type="button" class="link-btn" data-jump-settings="game" data-show-overrides>${tx('Launch overrides')}</button>` : ''}</span>
    <button type="button" class="btn sm" data-action="apply-best-preset">
      ${nvidia ? tx('Apply RTX preset') : excluded ? tx('Apply FSR preset') : tx('Apply FSR 2× Setup')}
    </button>
  </div>`
}

function renderDlssRuntimeCallouts(): string {
  if (!state.runtimesChecked) return ''
  const dlssAvailable = !getFieldDimState('dlssInt8').disabled
  const fg = settingValue('frame_generation')
  const fgActive = fg !== 'default' && fg !== 'off'
  const wantsXess = settingValue('upscaler') === 'xess' || (fgActive && settingValue('frame_generator') === 'xess')
  const features = [
    { enabled: wantsXess, id: 'xess', label: 'Intel XeSS 3.0.2' },
    { enabled: dlssAvailable && settingValue('ray_reconstruction') === 'on', id: 'dlss-rr', label: t('DLSS Ray Reconstruction') },
    { enabled: dlssAvailable && state.config.launch.dlssInt8 !== 'off', id: 'dlss-int8', label: t('DLSS INT8 Accelerator') },
  ]
  const unavailable = !state.config.paths.larpExe
  const disabled = unavailable || state.runtimeBusy || isBusyProcess() || state.updateInstalling
  return features
    .filter(({ enabled, id }) => enabled && state.packages.some(pkg => pkg.id === id && pkg.status === 'Missing'))
    .map(({ id, label }) => `
      <div class="callout" role="note">
        <div class="callout-body">
          <span class="callout-icon">${icons.info}</span>
          <p class="callout-text">${tx('Install {0} to use this option.', label)}</p>
        </div>
        <div class="callout-actions">
          <button type="button" class="btn sm primary" data-runtime="${esc(id)}" data-unavailable="${unavailable}"${disabled ? ' disabled' : ''}>
            ${icons.download}<span>${tx('Install {0}', label)}</span>
          </button>
        </div>
      </div>`)
    .join('')
}

// One preset implementation serves Play and Settings.
export { applyBestPreset } from '../../graphics-presets'
export { renderDlssRuntimeCallouts, renderUpscalingPreset }
