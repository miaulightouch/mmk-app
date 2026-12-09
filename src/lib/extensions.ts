// Extensions (src-tauri/src/ext.rs): their pages, and what a page gets to talk to its backend.
import { ref } from 'vue'
import { api, extUrl, listen, readOnly } from '@/lib/backend'
import { t } from '@/lib/i18n'
import type { ExtEvent, ExtensionInfo, HookInfo } from '@/types'

export type { ExtensionInfo, HookInfo, HookOrder } from '@/types'
export type HookKind = HookInfo['kind']

/** What an extension's page gets. */
export interface ExtensionHost {
  extension: string
  page: string
  /** Opened from another device: `call` is refused there. */
  readOnly: boolean
  call(method: string, args?: unknown): Promise<unknown>
  /** `cb` for each thing the backend publishes under `topic`; returns a function to stop. */
  on(topic: string, cb: (data: unknown) => void): () => void
}

export interface ExtensionModule {
  mount(el: HTMLElement, host: ExtensionHost): void | (() => void) | Promise<void | (() => void)>
}

const list = ref<ExtensionInfo[]>([])
let asked: Promise<void> | null = null

/** The extensions, asked for once. */
export function useExtensions() {
  asked ||= api.extensions().then(
    (l) => void (list.value = l),
    () => void (list.value = []),
  )
  return list
}

/** The menu's entries: each page of each extension in use. */
export function extensionPages(l: ExtensionInfo[]) {
  return l
    .filter((e) => e.enabled && !e.error && e.ui)
    .flatMap((e) => e.ui!.pages.map((p) => ({ id: e.id, page: p.id, title: p.title })))
}

export function makeHost(extension: string, page: string): { host: ExtensionHost; dispose: () => void } {
  const subs = new Map<string, Set<(data: unknown) => void>>()
  const stop = listen<ExtEvent>('ext', (e) => {
    if (e.ext === extension) subs.get(e.topic)?.forEach((cb) => cb(e.data))
  })
  const host: ExtensionHost = {
    extension,
    page,
    readOnly: readOnly(),
    call: (method, args) =>
      readOnly() ? Promise.reject(t('唯讀：只有 MMK 本機視窗能呼叫擴充元件')) : api.extCall(extension, method, args),
    on(topic, cb) {
      let s = subs.get(topic)
      if (!s) subs.set(topic, (s = new Set()))
      s.add(cb)
      return () => void s.delete(cb)
    },
  }
  return { host, dispose: () => void stop.then((f) => f()) }
}

/** Import an extension's page module. */
export async function loadPage(info: ExtensionInfo): Promise<ExtensionModule> {
  const m = (await import(/* @vite-ignore */ extUrl(info.id, info.ui!.entry))) as Partial<ExtensionModule>
  if (typeof m.mount !== 'function') throw t('{entry} 沒有匯出 mount(element, host)', { entry: info.ui!.entry })
  return m as ExtensionModule
}
