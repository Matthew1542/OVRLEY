import { useTranslation } from 'react-i18next'
import { WIDGET_TYPE_DEFINITIONS } from '@/lib/widget/widget-catalog'
import { SliderField } from '../widgetFormControls'

/**
 * @param {object} props - Metric widget and live draft callbacks.
 * @returns {JSX.Element} Editable decimal precision slider.
 */
export default function DecimalPlacesField({ widget, updateWidgetDraft, commitWidgetDraft }) {
  const { t } = useTranslation()
  const definition = WIDGET_TYPE_DEFINITIONS[widget.type]
  return (
    <div className="grid grid-cols-2 gap-4">
      <SliderField
        editable
        label={t('widget-editor.decimals', 'Decimals')}
        value={widget.data.decimals}
        min={0}
        max={definition.maxDecimals}
        step={1}
        valueDisplay={String(widget.data.decimals)}
        onSliderChange={(value) => updateWidgetDraft(widget.id, { decimals: value })}
        onSliderCommit={() => commitWidgetDraft(widget.id)}
      />
    </div>
  )
}
