import { computed, shallowReactive, watch } from 'vue'
import { create } from '@bufbuild/protobuf'
import { queryContent } from '../core/content'
import { ContentQuerySchema, ContentStatus, NameKind, Region } from '../proto/gen/mmk_pb'
import { useCoreStore } from '../stores/core'
import { useCombatStore } from '../stores/combat'
import type { SourceSummary } from './client'
import { strings } from './i18n'

// Only the current session has a matching client. A saved fight can be from another build.
export function useEffectName(source: () => SourceSummary, ids: () => (string | null)[]) {
  const { combatFacts: facts } = useCoreStore()
  const store = useCombatStore()
  const names = shallowReactive(new Map<string, string>())
  const current = () => [facts.processGeneration, facts.sourceGeneration] as const
  const scope = computed(() => {
    const { target, region } = source()
    if (!('session' in target) || (region !== Region.TW && region !== Region.JP)) return
    const [process, generation] = current()
    if (generation && facts.acceptsProcess(process) && target.session.process === String(process) &&
        target.session.source === String(generation)) return [process, generation, region].join('/')
  })
  watch(scope, (session, _, cleanup) => {
    names.clear()
    if (!session) return
    const { region } = source()
    const sourceGeneration = facts.sourceGeneration
    let revision: bigint | undefined
    let cancelled = false
    let loading = false
    let retry: ReturnType<typeof setTimeout> | undefined
    let visible = new Set<string>()

    async function load(delay = 250) {
      if (loading || cancelled) return
      loading = true
      while (!cancelled) {
        const batch = [...visible].filter(id => !names.has(id)).slice(0, 128)
        if (!batch.length) break
        const keys = batch.map(key => ({ kind: NameKind.EFFECT, key }))
        const reply = await queryContent(create(ContentQuerySchema, {
          region, sourceGeneration, body: { case: 'names', value: { keys } },
        }), current).catch(() => null)
        if (cancelled) return
        // Reload cancels outstanding requests with STALE and the old revision.
        // New revisions can also arrive before any successful batch.
        if (reply) {
          if (reply.status === ContentStatus.STALE || revision !== reply.revision) names.clear()
          revision = reply.revision
        }
        if (reply?.status === ContentStatus.STALE || reply?.status === ContentStatus.NOT_READY ||
            reply?.status === ContentStatus.BUSY) {
          retry = setTimeout(() => {
            loading = false
            void load(Math.min(4000, delay * 2))
          }, delay)
          return
        }
        const items = reply?.status === ContentStatus.OK && reply.body.case === 'names' &&
          reply.body.value.items.length === batch.length ? reply.body.value.items : undefined
        batch.forEach((id, index) => {
          const item = items?.[index]
          names.set(id, item?.status === ContentStatus.OK ? item.text?.trim() ?? '' : '')
        })
      }
      loading = false
    }
    // Live updates can replace the rows faster than a lookup completes. Keep one
    // request in flight and look up only newly visible keys after each reply.
    const stop = watch(ids, values => {
      visible = new Set(values.filter(id => id !== null))
      void load()
    }, { immediate: true })
    cleanup(() => {
      cancelled = true
      clearTimeout(retry)
      stop()
    })
  }, { immediate: true })

  return (id: string) => {
    const name = names.get(id)
    if (name === undefined) return '#' + id
    return (name || strings[store.locale].missingEffectName) + ' #' + id
  }
}
