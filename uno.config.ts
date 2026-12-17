import { defineConfig, presetWind4, transformerDirectives, transformerVariantGroup } from 'unocss'
import { presetAttributify } from '@unocss/preset-attributify'
import { presetScrollbar } from 'unocss-preset-scrollbar'

export default defineConfig({
  presets: [presetWind4(), presetAttributify(), presetScrollbar()],
  transformers: [transformerDirectives(), transformerVariantGroup()],
})
