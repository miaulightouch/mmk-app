import { defineConfig, presetWind4, transformerDirectives, transformerVariantGroup } from 'unocss'
import { presetAttributify } from '@unocss/preset-attributify'
import { presetScrollbar } from 'unocss-preset-scrollbar'

import presetRemToPx from '@unocss/preset-rem-to-px'
export default defineConfig({
  presets: [presetWind4(), presetAttributify(), presetScrollbar(), presetRemToPx()],
  transformers: [transformerDirectives(), transformerVariantGroup()],
})
