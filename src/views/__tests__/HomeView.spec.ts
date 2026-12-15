import { mount } from '@vue/test-utils'
import { describe, expect, it } from 'vitest'
import HomeView from '../HomeView.vue'

describe('HomeView', () => {
  it('shows the app name', () => {
    expect(mount(HomeView, { global: { stubs: { RouterLink: true } } }).text()).toContain('MMK')
  })
})
