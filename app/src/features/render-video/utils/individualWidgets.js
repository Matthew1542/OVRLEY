import { buildConfigWidgets, getWidgetTypeName } from '@/lib/widget/widget-presentation'
import { WIDGET_COLLECTIONS, DISPLAY_TYPE_DEFINITIONS } from '@/lib/widget/widget-catalog'

/** @param {string} input User-entered stem or MOV filename. @returns {string} Portable MOV filename. */
export function widgetFilename(input) {
  const stem = input
    .trim()
    .replace(/\.mov$/i, '')
    .replace(/[<>:"/\\|?*]/g, '_')
    .replace(/\p{Cc}/gu, '_')
    .replace(/[. ]+$/, '')
    .trim()
  if (!stem) throw new Error('A widget filename is required')
  return (/^(con|prn|aux|nul|conin\$|conout\$|com[0-9¹²³]|lpt[0-9¹²³])(\.|$)/i.test(stem) ? '_' : '') + stem + '.mov'
}

/** @param {object} config Editor config. @param {Function} t Translator. @returns {object[]} One choice per configured instance. */
export function widgetChoices(config, t) {
  const items = buildConfigWidgets(config).map(({ id, type, data }) => {
    const mode = type === 'lap_timer' ? DISPLAY_TYPE_DEFINITIONS.lap_timer.modes.find((m) => m.value === data.lap_timer_mode) : null
    const label = mode ? t(mode.labelKey, mode.label) : getWidgetTypeName(type, t)
    const key = mode ? mode.value : type
    const stem = key
      .split('_')
      .map((word) => word.charAt(0).toUpperCase() + word.slice(1))
      .join('')
    return { id, label, stem }
  })
  const counts = new Map()
  for (const { stem } of items) counts.set(stem, (counts.get(stem) ?? 0) + 1)
  const indices = new Map()
  return items.map(({ id, label, stem }) => {
    const index = (indices.get(stem) ?? 0) + 1
    indices.set(stem, index)
    const suffix = counts.get(stem) > 1 ? '_' + String(index).padStart(2, '0') : ''
    return { id, label: label + suffix.replace('_', ' '), filename: stem + suffix, selected: true }
  })
}

/** @param {object[]} choices Editor choices. @returns {object} Selected filenames keyed by editor ID. */
export function selectedFilenames(choices) {
  const filenames = new Map()
  const used = new Set()
  for (const item of choices.filter((item) => item.selected)) {
    const name = widgetFilename(item.filename)
    if (used.has(name.toLowerCase())) throw new Error('Duplicate widget filename: ' + name)
    used.add(name.toLowerCase())
    filenames.set(item.id, name)
  }
  if (!filenames.size) throw new Error('Select at least one widget')
  return Object.fromEntries(filenames)
}

/** @param {object} config Effective render config. @param {object} settings Export draft. @param {number} offset Video start in activity seconds. @returns {object} Selected layers only. */
export function individualConfig(config, settings, offset) {
  const filenames = selectedFilenames(settings.widgets)
  const selected = { ...config }
  for (const key of Object.keys(WIDGET_COLLECTIONS)) selected[key] = config[key].filter((widget) => Object.hasOwn(filenames, widget.id))
  selected.individual = { filenames, padding: settings.padding, ntsc: settings.ntsc, sync_offset: offset }
  return selected
}
