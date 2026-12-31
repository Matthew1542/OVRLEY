import { expect, test } from 'vite-plus/test'
import { individualConfig, widgetChoices, widgetFilename, selectedFilenames } from '@/features/render-video/utils/individualWidgets'

test('filters by ID and keeps lap mode, precision and sync', () => {
  const config = {
    backdrops: [],
    rasters: [],
    plots: [],
    labels: [],
    values: [
      { id: 'a', value: 'lap_timer', lap_timer_mode: 'lap_log', decimals: 3 },
      { id: 'b', value: 'lap_timer', lap_timer_mode: 'best_lap' },
    ],
  }
  const widgets = widgetChoices(config, (key) => key)
  expect(widgets.map((item) => item.filename)).toEqual(['LapLog', 'BestLap'])
  widgets[1].selected = false
  const result = individualConfig(config, { widgets, padding: 0, ntsc: true }, -2)
  expect(result.values).toEqual([config.values[0]])
  expect(result.individual).toEqual({ filenames: { a: 'LapLog.mov' }, sync_offset: -2, padding: 0, ntsc: true })
  expect(config.values).toHaveLength(2)
})
test('sanitizes Windows paths and rejects sanitized collisions', () => {
  expect(widgetFilename('CON.mov')).toBe('_CON.mov')
  expect(widgetFilename('a:b*? ')).toBe('a_b__.mov')
  expect(() => selectedFilenames(['A:B', 'a/b'].map((filename) => ({ id: filename, filename, selected: true })))).toThrow('Duplicate')
})
