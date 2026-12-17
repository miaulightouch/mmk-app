import { create } from '@bufbuild/protobuf'
import { queryContent } from '../core/content'
import {
  ContentQuerySchema, ContentStatus, NameKind, RecipeItemKind,
  type ContentEntry, type RecipeItem, type Region,
} from '../proto/gen/mmk_pb'

export type RecipeNames = Map<string, { status?: ContentStatus, text?: string }>

export const recipeKey = (item: RecipeItem) => item.kind + '/' + item.key

export async function lookupRecipes(
  rows: ContentEntry[], region: Region, sourceGeneration: bigint, revision: bigint,
  current: () => readonly [bigint, bigint], cancelled: () => boolean,
): Promise<RecipeNames> {
  const unique = new Map<string, { kind: NameKind, key: string }>()
  function add(item?: RecipeItem) {
    if (!item) return
    // QuestFakeItem and Tool use separate sheets. Their IDs can collide with item IDs.
    if (item.kind === RecipeItemKind.ITEM || item.kind === RecipeItemKind.EQUIPMENT) {
      const kind = item.kind === RecipeItemKind.ITEM ? NameKind.ITEM : NameKind.EQUIPMENT
      unique.set(recipeKey(item), { kind, key: item.key })
    }
  }
  for (const { body } of rows) {
    if (body.case === 'craftingRecipe') {
      body.value.materials.forEach(add)
      body.value.products.forEach(add)
      add(body.value.additionalReward)
    } else if (body.case === 'processingRecipe') {
      body.value.materials.forEach(add)
      add(body.value.product)
    }
  }

  const names: RecipeNames = new Map()
  const entries = [...unique]
  for (let i = 0; i < entries.length && !cancelled(); i += 512) {
    const part = entries.slice(i, i + 512)
    const reply = await queryContent(create(ContentQuerySchema, {
      region, sourceGeneration,
      body: { case: 'names', value: { keys: part.map(([, key]) => key) } },
    }), current).catch(() => null)
    // A failed lookup must not hide the page or replace its cursor.
    if (!reply) continue
    if (reply.status !== ContentStatus.OK || reply.revision !== revision) {
      const status = reply.status === ContentStatus.OK ? ContentStatus.STALE : reply.status
      part.forEach(([key]) => names.set(key, { status }))
    } else if (reply.body.case === 'names') {
      const items = reply.body.value.items
      part.forEach(([key], n) => names.set(key, items[n] ?? {}))
    }
  }
  return names
}
