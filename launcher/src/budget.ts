import { allowsNative, defaultUpscalerMode, outputSize } from './controls'
import type { Config, Hardware, LaunchOptions, Values } from './types'

type Segment = { id: string; labelKey: string; gb: number; kind: 'base' | 'feature' | 'experimental' }
type Reason = { key: string; params: string[] }
export const presetAdvice = 'DLSS preset {0} is demanding on this GPU. Try preset K.'
export const minimumVramAdvice = 'Below 8 GB minimum VRAM. Settings are already trimmed as low as possible.'
const tightMargin = 55
const trims = [
  ['neural_rendering', 'off'], ['ray_reconstruction', 'off'], ['frame_warp', 'off'],
  ['dlssInt8', 'off'], ['dlssPreset', 'default'], ['frame_generation', 'off'], ['upscaler_mode', 'performance'], ['console', 'series-s'],
] as const
type TrimKey = typeof trims[number][0]
type TrimAction = { key: TrimKey; value: string }
type LaunchTrimKey = Extract<TrimKey, keyof LaunchOptions>

function isLaunchTrim(key: TrimKey): key is LaunchTrimKey {
  return key === 'console' || key === 'dlssPreset' || key === 'dlssInt8'
}

export interface ConfigFit {
  verdict: 'fits' | 'tight' | 'over'
  estimated_gb: number
  budget_gb: number
  total_vram_gb: number
  arch: Hardware['arch']
  segments: Segment[]
  flagged_controls: string[]
  reasons: Reason[]
  trim_actions: TrimAction[]
}

/** Unlike the overlay advisor's output steps, the launcher interpolates by pixel
 * count for ultrawides and adds 0.15/0.30/0.45 GB for DLSS Quality/Ultra Quality/Native.
 * Keep integer hundredths in sync with src-tauri/src/budget.rs. */
function outputCost(output: string): number {
  if (!/^\d+x\d+$/.test(output)) return 0
  const [w, h] = output.split('x').map(Number)
  if (w > 65535 || h > 65535) return 0
  const pixels = w * h
  return pixels <= 3_686_400
    ? Math.round(Math.max(0, pixels - 2_073_600) * 50 / 1_612_800)
    : 50 + Math.round((pixels - 3_686_400) * 60 / 4_608_000)
}

function measure(hw: Hardware | undefined, launch: LaunchOptions, values: Values, linux: boolean): ConfigFit {
  const arch = hw?.arch ?? 'unknown'
  const x = launch.console === 'series-x'
  const output = outputSize(launch.console, launch.resolution)
  const nvidia = hw?.vendorId === 0x10de || ['turing', 'ampere', 'ada', 'blackwell'].includes(arch)
  const up = values.upscaler ?? 'default'
  const dlss = nvidia && (up === 'dlss' || up === 'default')
  const rr = dlss && values.ray_reconstruction === 'on'
  const mode = values.upscaler_mode ?? 'default'
  const effective = mode === 'default' || mode === 'auto' ? defaultUpscalerMode(launch.console)
    : mode === 'native' && !allowsNative(launch.console, launch.resolution, up, nvidia) ? 'quality' : mode
  const fg = values.frame_generation === '2x' ? 45 : values.frame_generation === '3x' ? 60 : values.frame_generation === '4x' ? 75 : 0
  const segments: Segment[] = []
  let estimate = 0
  function add(id: string, labelKey: string, cost: number, kind: Segment['kind']) {
    if (!cost) return
    estimate += cost
    segments.push({ id, labelKey, gb: cost / 100, kind })
  }
  add('console', x ? 'Series X' : 'Series S', x ? 570 : 540, 'base')
  add('resolution', 'Resolution', outputCost(output), 'base')
  if (rr) add('ray_reconstruction', 'Ray Reconstruction', 90, 'experimental')
  if (nvidia && up !== 'off' && values.neural_rendering === 'on' && !linux) {
    add('neural_rendering', 'Neural Rendering (DLSS 5)', 80, 'experimental')
  }
  add('frame_generation', 'Frame generation', fg, 'feature')
  if (nvidia && up !== 'off' && values.frame_warp === 'on' && (!fg || ['default', 'dlss'].includes(values.frame_generator ?? 'default'))) {
    add('frame_warp', 'Reflex 2 Frame Warp', 25, 'experimental')
  }
  if (dlss) add('upscaler_mode', 'Upscaler mode',
    effective === 'quality' ? 15 : effective === 'ultra quality' ? 30 : effective === 'native' ? 45 : 0, 'feature')

  const total = Math.round((hw?.vramBytes ?? 0) * 100 / 2 ** 30)
  const budget = Math.round(total * 88 / 100)
  const over = budget > 0 && estimate >= budget
  const tight = budget > 0 && estimate + tightMargin >= budget
  const flagged_controls: string[] = []
  const reasons: Reason[] = []
  if (tight) {
    flagged_controls.push(...segments.map(s => s.id).filter(id => id !== 'console' || x))
    reasons.push({
      key: over ? 'Estimated VRAM use meets or exceeds the usable budget of {0} GB.' : 'At most {0} GB of VRAM headroom.',
      params: [String((over ? budget : tightMargin) / 100)],
    })
  }
  // RR uses its own model. A forced INT8 model takes precedence over the SR preset.
  const int8Preset = ['m-int8', 'm-perf'].includes(launch.dlssInt8) ? 'M'
    : ['l-int8', 'l-perf'].includes(launch.dlssInt8) ? 'L' : undefined
  const preset = int8Preset ?? launch.dlssPreset
  const compute = budget > 0 && dlss && !rr
    && (arch === 'turing' || arch === 'ampere') && ['M', 'L'].includes(preset)
  if (compute) {
    flagged_controls.push(int8Preset ? 'dlssInt8' : 'dlssPreset')
    reasons.push({ key: presetAdvice, params: [preset] })
  }
  return {
    verdict: over ? 'over' : tight || compute ? 'tight' : 'fits',
    estimated_gb: estimate / 100, budget_gb: budget / 100, total_vram_gb: total / 100,
    arch, segments, flagged_controls, reasons, trim_actions: [],
  }
}

export function evaluateConfigFit(hw: Hardware | undefined, config: Config, settings: Values): ConfigFit {
  const launch = { ...config.launch }
  const values: Values = { ...settings, ...config.linux?.pins }
  const fit = measure(hw, launch, values, !!config.linux)
  let current = fit
  for (const [key, value] of trims) {
    if (current.verdict === 'fits') break
    // Below budget, only clear a remaining compute advisory, including one exposed by disabling RR.
    if (current.verdict !== 'over' && key !== 'dlssInt8' && key !== 'dlssPreset') continue
    if (!current.flagged_controls.includes(key) || Object.hasOwn(config.linux?.pins ?? {}, key)) continue
    if (isLaunchTrim(key)) launch[key] = value
    else values[key] = value
    fit.trim_actions.push({ key, value })
    current = measure(hw, launch, values, !!config.linux)
  }
  // Play shows the first reason. Keep the numeric warning in the Settings meter.
  // Allow for nominal 8 GB cards reporting slightly less dedicated memory.
  if (fit.verdict === 'over' && !fit.trim_actions.length && hw?.vramBytes && hw.vramBytes < 7.5 * 2 ** 30) {
    fit.reasons.unshift({ key: minimumVramAdvice, params: [] })
  }
  return fit
}

// Capture only changed fields. A missing override is restored by a default write.
export function trimEdits(config: Config, settings: Values, actions: TrimAction[]) {
  const edit = () => ({ launch: {} as Partial<Pick<LaunchOptions, LaunchTrimKey>>, settings: {} as Values })
  const apply = edit(), undo = edit()
  for (const { key, value } of actions) {
    if (isLaunchTrim(key)) {
      apply.launch[key] = value
      undo.launch[key] = config.launch[key]
    } else {
      apply.settings[key] = value
      undo.settings[key] = settings[key] ?? 'default'
    }
  }
  return { apply, undo }
}

export function fitSignature(hw: Hardware | undefined, config: Config, values: Values): string {
  const { console, resolution, dlssPreset, dlssInt8 } = config.launch
  const keys = ['upscaler', 'upscaler_mode', 'frame_generator', 'frame_generation', 'ray_reconstruction', 'neural_rendering', 'frame_warp']
  const effective: Values = { ...values, ...config.linux?.pins }
  return JSON.stringify([hw?.arch, hw?.vendorId, hw?.vramBytes, console, resolution, dlssPreset, dlssInt8,
    ...keys.map(key => effective[key] ?? 'default')])
}
