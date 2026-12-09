import { afterEach, describe, expect, it } from 'vitest'
import { setGameTerms } from '../gameTerms'
import { gameRegion, setLangPref, t } from '../i18n'

afterEach(() => {
  setGameTerms({})
  gameRegion.value = null
  setLangPref('auto')
})

describe('the client’s own words for labels', () => {
  it('replace our translation where the UI is in the client’s language', () => {
    gameRegion.value = 'jp'
    setLangPref('ja')
    const ours = t('character.currencies')
    const other = t('quests.quests')
    setGameTerms({ inv_money: 'ゲームの言葉' })
    expect(t('character.currencies')).toBe('ゲームの言葉')
    expect(t('quests.quests')).toBe(other) // no word given for it: ours
    setGameTerms({})
    expect(t('character.currencies')).toBe(ours)
  })

  it('are not shown in another language than the client’s', () => {
    gameRegion.value = 'jp'
    setLangPref('en')
    const en = t('character.currencies')
    setGameTerms({ inv_money: 'zz' })
    expect(t('character.currencies')).toBe(en)
    setLangPref('ja')
    gameRegion.value = 'tw'
    expect(t('character.currencies')).not.toBe('zz') // a zh word is not for a ja UI
  })

  it('leave unknown ids and empty words out, and say a label as the client does in its own language', () => {
    gameRegion.value = 'tw'
    setLangPref('zh-TW')
    setGameTerms({ nope: 'x', inv_money: '' })
    expect(t('character.currencies')).toBe('貨幣')
    setGameTerms({ inv_money: '錢幣' })
    expect(t('character.currencies')).toBe('錢幣')
  })
})
