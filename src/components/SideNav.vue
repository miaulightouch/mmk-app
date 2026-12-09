<script setup lang="ts">
// The pages: a column beside the page, or a drawer over it on a phone (lib/sidenav.ts). The page shown is marked.
import { onClickOutside } from '@vueuse/core'
import { DialogContent, DialogDescription, DialogOverlay, DialogPortal, DialogRoot, DialogTitle } from 'reka-ui'
import { computed, useTemplateRef } from 'vue'
import Icon, { type IconName } from '@/components/Icon.vue'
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

type Item = { name: string; text: string; icon: IconName; dot?: boolean; params?: Record<string, string> }
const extensions = useExtensions()
const pages = computed<Item[]>(() => [
  { name: 'meter', text: t('傷害統計'), icon: 'meter' },
  { name: 'analysis', text: t('戰鬥分析'), icon: 'analysis' },
  { name: 'character', text: t('角色'), icon: 'person' },
  { name: 'items', text: t('背包 / 倉庫'), icon: 'bag' },
  { name: 'progress', text: t('每日／每週'), icon: 'tasks' },
  { name: 'quests', text: t('任務／兼職'), icon: 'list' },
  { name: 'shops', text: t('商店庫存追蹤'), icon: 'shop' },
  { name: 'altering', text: t('加工追蹤'), icon: 'hammer' },
  { name: 'guild-chat', text: t('公會聊天'), icon: 'chat' },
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
  { name: 'settings', text: t('設定'), icon: 'settings', dot: !readOnly() && !!update.latest },
])

/** Medium window: the names laid over the page for now. */
const over = computed(() => !nav.drawer.value && !nav.wide.value && nav.open.value)
const names = computed(() => nav.drawer.value || nav.expanded.value)

const panel = useTemplateRef('panel')
onClickOutside(panel, () => over.value && (nav.open.value = false), { ignore: ['[data-menu-button]'] })

const itemTitle = (i: Item) =>
  i.dot && update.latest ? t('{name}（有新版本 v{v}）', { name: i.text, v: update.latest }) : i.text
</script>

<template>
  <!-- Beside the page. Its width is the mode's; the names laid over the page reach past it. -->
  <nav
    v-if="nav.mode.value !== 'hidden'"
    :aria-label="t('頁面')"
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
              :label="t('語言')"
              :title="t('語言')"
              w-full
              mb-1
            />
            <Select
              v-else
              v-model="language.model.value"
              :options="language.options.value"
              :label="t('語言')"
              :title="t('語言')"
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
              <span v-if="i.dot" absolute -top-1 -right-1 size-2 rounded-full bg-accent aria-hidden="true"></span>
            </span>
            <span v-if="names" truncate>{{ i.text }}</span>
          </RouterLink>
          <button
            v-if="k && web"
            type="button"
            class="nav-item"
            h-10
            :class="names ? 'px-3' : 'justify-center'"
            :title="t('用手機開啟')"
            :aria-label="t('用手機開啟')"
            @click="$emit('web')"
          >
            <Icon name="qr" :size="20" />
            <span v-if="names" truncate>{{ t('用手機開啟') }}</span>
          </button>
          <button
            v-if="k && nav.wide.value"
            type="button"
            class="nav-item"
            h-10
            :class="names ? 'px-3' : 'justify-center'"
            :title="t('隱藏側欄（點左上角按鈕叫回）')"
            :aria-label="t('隱藏側欄')"
            @click="nav.hide()"
          >
            <Icon name="hide" :size="20" />
            <span v-if="names" truncate>{{ t('隱藏側欄') }}</span>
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
        <DialogTitle sr-only>{{ t('選單') }}</DialogTitle>
        <DialogDescription sr-only>{{ t('切換頁面') }}</DialogDescription>
        <div class="drawer-head" flex items-center gap-2 px-2 h-14 shrink-0 border-b border-line>
          <MenuLogo head />
          <span flex-1></span>
          <button
            type="button"
            class="btn-ghost"
            size-10
            :title="t('關閉')"
            :aria-label="t('關閉')"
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
            :label="t('語言')"
            :title="t('語言')"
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
              <span v-if="i.dot" absolute -top-1 -right-1 size-2 rounded-full bg-accent aria-hidden="true"></span>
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
            <Icon name="qr" :size="20" /><span truncate>{{ t('用手機開啟') }}</span>
          </button>
        </div>
      </DialogContent>
    </DialogPortal>
  </DialogRoot>
</template>
