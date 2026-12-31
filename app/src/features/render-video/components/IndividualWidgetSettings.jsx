import { useTranslation } from 'react-i18next'
import { Button } from '@/components/ui/button'
import { Label } from '@/components/ui/label'
import { Input } from '@/components/ui/input'
import { BatchFolderPicker } from './BatchRenderQueue'

/** @param {object} props Export draft and selection handlers. @returns {JSX.Element} Widget output controls. */
export default function IndividualWidgetSettings({
  settings,
  changeWidget,
  selectWidgets,
  pickWidgetFolder,
  onSettingsChange,
  widgetError,
  outputPathError,
  submissionPending,
}) {
  const { t } = useTranslation()
  return (
    <fieldset disabled={submissionPending} className="min-w-0 space-y-4">
      <BatchFolderPicker label={t('render-video.outputFolder', 'Output folder')} folder={settings.widgetFolder} onPick={pickWidgetFolder} />
      <div className="flex items-center justify-between gap-3">
        <Label htmlFor="widget-padding" className="text-xs">
          {t('render-video.widgetPadding', 'Transparent padding per side (px)')}
        </Label>
        <Input
          id="widget-padding"
          type="number"
          className="w-24 text-xs"
          min={0}
          max={8192}
          step={1}
          value={settings.padding}
          onChange={(e) => onSettingsChange({ padding: e.target.value === '' ? '' : e.target.valueAsNumber })}
        />
      </div>
      <div className="flex items-center justify-between gap-2">
        <Label className="text-xs">{t('render-video.widgetFiles', 'Widget files')}</Label>
        <div className="flex gap-1">
          <Button type="button" variant="ghost" size="sm" onClick={() => selectWidgets(true)}>
            {t('render-video.selectAll', 'Select all')}
          </Button>
          <Button type="button" variant="ghost" size="sm" onClick={() => selectWidgets(false)}>
            {t('render-video.deselectAll', 'Deselect all')}
          </Button>
        </div>
      </div>
      <div className="max-h-72 divide-y divide-border overflow-y-auto rounded-sm border border-border">
        {settings.widgets.map((item) => (
          <div key={item.id} className="grid grid-cols-2 items-center gap-2 p-2">
            <label className="flex min-w-0 items-center gap-2 text-xs">
              <input
                type="checkbox"
                className="accent-primary"
                checked={item.selected}
                onChange={(e) => changeWidget(item.id, { selected: e.target.checked })}
              />
              <span className="truncate" title={item.label}>
                {item.label}
              </span>
            </label>
            <div className="flex items-center gap-1 text-xs text-muted-foreground">
              <Input
                className="h-8 min-w-0 text-xs"
                disabled={!item.selected}
                aria-label={t('render-video.widgetFilename', 'Filename for {{name}}', { name: item.label })}
                value={item.filename}
                onChange={(e) => changeWidget(item.id, { filename: e.target.value })}
              />
              .mov
            </div>
          </div>
        ))}
      </div>
      {(widgetError || outputPathError) && (
        <p role="alert" className="text-xs text-destructive">
          {widgetError || outputPathError}
        </p>
      )}
    </fieldset>
  )
}
