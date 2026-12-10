// ESLint for the UI, the e2e tests and the tools (`npx eslint .`). Warning mode for now (audit #19): every rule
// that would fail reports as a warning, so CI lists what is found and passes; it turns strict (errors) once the
// warnings are cleared. Not type-aware (no type information): the type checker is `npm run type-check`.
import js from '@eslint/js'
import pluginVue from 'eslint-plugin-vue'
import globals from 'globals'
import tseslint from 'typescript-eslint'

/** Every rule an error in `configs` reports as a warning (warning mode). */
const warnOnly = (configs) =>
  configs.map((c) =>
    c.rules
      ? {
          ...c,
          rules: Object.fromEntries(
            Object.entries(c.rules).map(([k, v]) => {
              const level = Array.isArray(v) ? v[0] : v
              const warn = level === 'error' || level === 2 ? 'warn' : level
              return [k, Array.isArray(v) ? [warn, ...v.slice(1)] : warn]
            }),
          ),
        }
      : c,
  )

export default tseslint.config(
  {
    // Made, not written: the build, Rust's output, the types made from Rust (npm run types).
    ignores: ['dist/**', 'target/**', 'node_modules/**', 'src-tauri/**', 'src/types.ts', 'playwright-report/**', 'test-results/**'],
  },
  ...warnOnly([
    js.configs.recommended,
    ...tseslint.configs.recommended,
    // Vue: the rules that catch mistakes (`essential`); layout is prettier's.
    ...pluginVue.configs['flat/essential'],
    {
      files: ['**/*.vue'],
      languageOptions: { parserOptions: { parser: tseslint.parser } },
    },
    {
      languageOptions: { globals: { ...globals.browser, ...globals.node } },
    },
  ]),
)
