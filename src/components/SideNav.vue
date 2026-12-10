<script setup lang="ts">
// The pages: a column beside the page, or a drawer over it on a phone (lib/sidenav.ts). The page shown is marked.
import { onClickOutside } from '@vueuse/core'
import { DialogContent, DialogDescription, DialogOverlay, DialogPortal, DialogRoot, DialogTitle } from 'reka-ui'
import { computed, useTemplateRef } from 'vue'
import Icon, { type GlyphName } from '@/components/Icon.vue'
import MenuLogo from '@/components/MenuLogo.vue'
import ZoomControl from '@/components/ZoomControl.vue'
import { inTauri, readOnly } from '@/lib/backend'
import { extensionPages, useExtensions } from '@/lib/extensions'
import Select from '@/components/ui/Select.vue'
import { t } from '@/lib/i18n'
import { useLanguage } from '@/lib/language'
import { useSideNav } from '@/lib/sidenav'
import { useAppStore } from '@/stores/app'
import { useUpdateStore } from '@/stores/update'

defineEmits<{ web: [] }>()

const nav = useSideNav()
const language = useLanguage()
const update = useUpdateStore()
const app = useAppStore()
/** The link and QR code for opening the meter on a phone: in the app, where the remote view is on. */
const web = computed(() => inTauri && !!app.config?.webEnabled)

type Item = { name: string; text: string; icon: GlyphName; dot?: boolean; params?: Record<string, string> }
const extensions = useExtensions()
const pages = computed<Item[]>(() => [
  { name: 'meter', text: t('nav.damageMeter'), icon: 'meter' },
  { name: 'analysis', text: t('nav.combatAnalysis'), icon: 'analysis' },
  { name: 'character', text: t('common.character'), icon: 'person' },
  { name: 'items', text: t('nav.bagStorage'), icon: 'bag' },
  { name: 'progress', text: t('nav.dailyWeekly'), icon: 'tasks' },
  { name: 'quests', text: t('nav.questsAndJobs'), icon: 'list' },
  { name: 'shops', text: t('common.shopStock'), icon: 'shop' },
  { name: 'altering', text: t('common.processing'), icon: 'hammer' },
  { name: 'guild-chat', text: t('nav.guildChat'), icon: 'chat' },
  // Each page of each extension in use (lib/extensions.ts).
  ...extensionPages(extensions.value).map((p): Item => ({
    name: 'extension',
    params: { id: p.id, page: p.page },
    text: p.title,
    icon: 'puzzle',
  })),
])
const key = (i: Item) => (i.params ? `${i.name}/${i.params.id}/${i.params.page}` : i.name)
// A viewer's settings page holds its own display preferences only: no update to show.
const foot = computed<Item[]>(() => [
  { name: 'settings', text: t('nav.settings'), icon: 'settings', dot: !readOnly() && !!update.latest },
])

/** Medium window: the names laid over the page for now. */
const over = computed(() => !nav.drawer.value && !nav.wide.value && nav.open.value)
const names = computed(() => nav.drawer.value || nav.expanded.value)

const panel = useTemplateRef('panel')
onClickOutside(panel, () => over.value && (nav.open.value = false), { ignore: ['[data-menu-button]'] })

const itemTitle = (i: Item) =>
  i.dot && update.latest ? t('nav.updateAvailable', { name: i.text, v: update.latest }) : i.text
</script>

<template>
  <!-- Beside the page. Its width is the mode's; the names laid over the page reach past it. -->
  <nav
    v-if="nav.mode.value !== 'hidden'"
    :aria-label="t('nav.pages')"
    class="relative z-30 transition-[width] duration-200 motion-reduce:transition-none"
    shrink-0
    :class="nav.mode.value === 'full' ? 'w-52' : 'w-14'"
  >
    <div
      ref="panel"
      absolute
      inset-y-0
      left-0
      flex
      flex-col
      bg-panel
      border-r
      border-line
      overflow-hidden
      :class="[over ? 'w-52 shadow-2xl shadow-black/60' : 'w-full']"
    >
      <template v-for="(list, k) in [pages, foot]" :key="k">
        <!-- The pages scroll when the column is short (a high zoom); the foot stays in reach. -->
        <div
          v-if="list.length"
          flex
          flex-col
          gap-0.5
          p-2
          :class="k ? 'shrink-0 border-t border-line' : 'flex-1 min-h-0 overflow-y-auto'"
        >
          <!-- The language, as on the settings page: only its icon while the column shows icons only. -->
          <template v-if="k">
            <ZoomControl :compact="!names" />
            <Select
              v-if="names"
              v-model="language.model.value"
              :options="language.options.value"
              :label="t('settings.general.language')"
              :title="t('settings.general.language')"
              w-full
              mb-1
            />
            <Select
              v-else
              v-model="language.model.value"
              :options="language.options.value"
              :label="t('settings.general.language')"
              :title="t('settings.general.language')"
              icon="globe"
              class="nav-item justify-center"
              h-10
            />
          </template>
          <RouterLink
            v-for="i in list"
            :key="key(i)"
            :to="{ name: i.name, params: i.params }"
            class="nav-item"
            h-10
            :class="names ? 'px-3' : 'justify-center'"
            :title="names ? undefined : itemTitle(i)"
            :aria-label="names ? undefined : itemTitle(i)"
          >
            <span relative grid place-items-center>
              <Icon :name="i.icon" :size="20" />
              <span v-if="i.dot" class="-top-1 -right-1" absolute size-2 rounded-full bg-accent aria-hidden="true"></span>
            </span>
            <span v-if="names" truncate>{{ i.text }}</span>
          </RouterLink>
          <button
            v-if="k && web"
            type="button"
            class="nav-item"
            h-10
            :class="names ? 'px-3' : 'justify-center'"
            :title="t('common.openPhone')"
            :aria-label="t('common.openPhone')"
            @click="$emit('web')"
          >
            <Icon name="qr" :size="20" />
            <span v-if="names" truncate>{{ t('common.openPhone') }}</span>
          </button>
          <button
            v-if="k && nav.wide.value"
            type="button"
            class="nav-item"
            h-10
            :class="names ? 'px-3' : 'justify-center'"
            :title="t('nav.hideSidebarHint')"
            :aria-label="t('nav.hideSidebar')"
            @click="nav.hide()"
          >
            <Icon name="hide" :size="20" />
            <span v-if="names" truncate>{{ t('nav.hideSidebar') }}</span>
          </button>
        </div>
      </template>
    </div>
  </nav>

  <!-- A phone: a drawer from the left, clear of the notch and the home bar. -->
  <DialogRoot v-if="nav.drawer.value" v-model:open="nav.open.value">
    <DialogPortal>
      <DialogOverlay class="drawer-scrim bg-black/55" fixed inset-0 z-40 />
      <DialogContent
        class="drawer max-w-[85vw]"
        fixed
        inset-y-0
        left-0
        z-50
        flex
        flex-col
        bg-panel
        border-r
        border-line-strong
        shadow-2xl
        shadow-black
        outline-none
        @open-auto-focus.prevent
      >
        <DialogTitle sr-only>{{ t('nav.menu') }}</DialogTitle>
        <DialogDescription sr-only>{{ t('nav.switchPages') }}</DialogDescription>
        <div class="drawer-head" flex items-center gap-2 px-2 h-14 shrink-0 border-b border-line>
          <MenuLogo head />
          <span flex-1></span>
          <button
            type="button"
            class="btn-ghost"
            size-10
            :title="t('common.close')"
            :aria-label="t('common.close')"
            @click="nav.open.value = false"
          >
            <Icon name="close" :size="18" />
          </button>
        </div>
        <div flex flex-col gap-0.5 p-2 overflow-y-auto>
          <RouterLink
            v-for="i in pages"
            :key="key(i)"
            :to="{ name: i.name, params: i.params }"
            class="nav-item"
            h-11
            px-3
            @click="nav.open.value = false"
          >
            <Icon :name="i.icon" :size="20" /><span truncate>{{ i.text }}</span>
          </RouterLink>
        </div>
        <div v-if="foot.length" class="drawer-foot" mt-auto flex flex-col gap-0.5 p-2 border-t border-line>
          <ZoomControl tall mb-1 />
          <Select
            v-model="language.model.value"
            :options="language.options.value"
            :label="t('settings.general.language')"
            :title="t('settings.general.language')"
            w-full
            mb-1
          />
          <RouterLink
            v-for="i in foot"
            :key="key(i)"
            :to="{ name: i.name, params: i.params }"
            class="nav-item"
            h-11
            px-3
            @click="nav.open.value = false"
          >
            <span relative grid place-items-center>
              <Icon :name="i.icon" :size="20" />
              <span v-if="i.dot" class="-top-1 -right-1" absolute size-2 rounded-full bg-accent aria-hidden="true"></span>
            </span>
            <span truncate>{{ itemTitle(i) }}</span>
          </RouterLink>
          <button
            v-if="web"
            type="button"
            class="nav-item"
            h-11
            px-3
            @click=";((nav.open.value = false), $emit('web'))"
          >
            <Icon name="qr" :size="20" /><span truncate>{{ t('common.openPhone') }}</span>
          </button>
        </div>
      </DialogContent>
    </DialogPortal>
  </DialogRoot>
</template>
