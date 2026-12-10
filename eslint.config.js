// ESLint for the UI, the e2e tests and the tools (`npx eslint .`). Strict: what it finds fails CI (audit #19; it ran
// in warning mode until the warnings found then were cleared). Not type-aware (no type information): the type checker
// is `npm run type-check`.
import js from '@eslint/js'
import pluginVue from 'eslint-plugin-vue'
import globals from 'globals'
import tseslint from 'typescript-eslint'

export default tseslint.config(
  {
    // Made, not written: the build, Rust's output, the types made from Rust (npm run types).
    ignores: ['dist/**', 'target/**', 'node_modules/**', 'src-tauri/**', 'src/types.ts', 'playwright-report/**', 'test-results/**'],
  },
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
  {
    rules: {
      // `const { a: _, ...rest } = x` leaves `a` out of a copy, and a mock's `_` stands for an argument it ignores.
      '@typescript-eslint/no-unused-vars': ['error', { ignoreRestSiblings: true, argsIgnorePattern: '^_' }],
      // The rule keeps a component from being taken for an HTML element of the same name in an in-DOM template or a
      // global registration. Neither is used here: every component is imported by the file that uses it, and the
      // compiler resolves an imported name before any element (Icon, Modal, Select, Tag, Toggle, Rotation).
      'vue/multi-word-component-names': 'off',
    },
  },
  {
    // A module augmentation adds members by extending: an interface with none of its own is how it is written.
    files: ['**/*.d.ts'],
    rules: { '@typescript-eslint/no-empty-object-type': ['error', { allowInterfaces: 'with-single-extends' }] },
  },
)
