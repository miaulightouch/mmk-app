// The fake backend's `progress_now` is made by the app's rules from src/dev/rules-input.json; that file has to be the
// samples as they are now (src-tauri's rules::fixture test checks the other half).
import { describe, expect, it } from 'vitest'
import { rulesInput } from '@/dev/progress'
import kept from '@/dev/rules-input.json'

describe('rules input', () => {
  it('is the samples as they are now (npm run fixture:rules)', () => {
    expect(kept).toEqual(JSON.parse(JSON.stringify(rulesInput())))
  })
})
