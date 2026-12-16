// @vitest-environment node
import { create, fromBinary, toBinary } from '@bufbuild/protobuf'
import { invoke } from '@tauri-apps/api/core'
import { expect, it, vi } from 'vitest'
import {
  ContentQuerySchema, ContentStatus, ErrorCode, NameKind, PageKind, Region, RequestSchema, ResponseSchema,
} from '../../proto/gen/mmk_pb'
import { queryContent } from '../content'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn<typeof invoke>() }))

const sourceGeneration = 9007199254740993n
const current = () => [1n, sourceGeneration] as const
function icon(region = Region.TW) {
  return create(ContentQuerySchema, {
    region, sourceGeneration, body: { case: 'icon', value: { kind: NameKind.SKILL, key: '42' } },
  })
}
function reply(revision = 1n, region = Region.TW, source = sourceGeneration, status = ContentStatus.OK) {
  const value = {
    region, sourceGeneration: source, revision, status,
    body: status === ContentStatus.OK ? { case: 'png' as const, value: Uint8Array.of(0, 255) } : undefined,
  }
  return [...toBinary(ResponseSchema, create(ResponseSchema, { body: { case: 'content', value } }))]
}

it('stale_process_drops_reply', async () => {
  for (const after of [[2n, sourceGeneration], [1n, sourceGeneration + 1n]] as const) {
    let generation: readonly [bigint, bigint] = current()
    vi.mocked(invoke).mockResolvedValueOnce(reply())
    const pending = queryContent(icon(), () => generation)
    generation = after
    await expect(pending).rejects.toThrow('stale')
  }
})

it('checks both reply tags and refuses a query for a previous source', async () => {
  for (const bytes of [reply(10n, Region.JP), reply(10n, Region.TW, sourceGeneration - 1n)]) {
    vi.mocked(invoke).mockResolvedValueOnce(bytes)
    await expect(queryContent(icon(), current)).rejects.toThrow('stale')
  }
  await expect(queryContent(icon(), () => [1n, sourceGeneration + 1n])).rejects.toThrow('stale')
})

it('keeps the highest successful revision per region and active generation', async () => {
  const bridge = vi.mocked(invoke)
  bridge.mockResolvedValueOnce(reply(3n))
  const result = await queryContent(icon(), current)
  expect(result.body).toMatchObject({ case: 'png', value: Uint8Array.of(0, 255) })
  const args = bridge.mock.lastCall![1] as { request: number[] }
  expect(fromBinary(RequestSchema, Uint8Array.from(args.request)).body).toEqual({ case: 'content', value: icon() })
  bridge.mockResolvedValueOnce(reply(8n, Region.TW, sourceGeneration, ContentStatus.BUSY))
  expect((await queryContent(icon(), current)).status).toBe(ContentStatus.BUSY)
  bridge.mockResolvedValueOnce(reply(3n))
  await expect(queryContent(icon(), current)).resolves.toMatchObject({ revision: 3n })
  bridge.mockResolvedValueOnce(reply(1n, Region.JP))
  await queryContent(icon(Region.JP), current)
  bridge.mockResolvedValueOnce(reply(2n))
  await expect(queryContent(icon(), current)).rejects.toThrow('stale')
  bridge.mockResolvedValueOnce(reply(1n))
  await expect(queryContent(icon(), () => [2n, sourceGeneration])).resolves.toMatchObject({ revision: 1n })
})

it.each([ErrorCode.UNSUPPORTED, ErrorCode.INVALID])('identifies legacy error %s', async (code) => {
  const response = create(ResponseSchema, { body: { case: 'error', value: { code } } })
  vi.mocked(invoke).mockResolvedValueOnce([...toBinary(ResponseSchema, response)])
  await expect(queryContent(icon(), current)).rejects.toMatchObject({ code })
})

it('rejects unknown page kinds without interpreting them as a supported category', async () => {
  const query = create(ContentQuerySchema, {
    region: Region.TW, sourceGeneration, body: { case: 'page', value: { kind: 999 as PageKind, limit: 1 } },
  })
  await expect(queryContent(query, current)).rejects.toMatchObject({ code: ErrorCode.INVALID })
})

it('rejects unknown and placeholder page entries instead of showing empty content', async () => {
  const query = create(ContentQuerySchema, {
    region: Region.TW, sourceGeneration,
    body: { case: 'page', value: { kind: PageKind.DAILY_MISSION, limit: 1 } },
  })
  for (const entry of [{}, { body: { case: 'dailyMission' as const, value: {} } }]) {
    const value = {
      region: Region.TW, sourceGeneration, status: ContentStatus.OK, revision: 5n,
      body: { case: 'page' as const, value: { items: [entry] } },
    }
    const response = create(ResponseSchema, { body: { case: 'content', value } })
    vi.mocked(invoke).mockResolvedValueOnce([...toBinary(ResponseSchema, response)])
    await expect(queryContent(query, current)).rejects.toMatchObject({ code: ErrorCode.UNSUPPORTED })
  }
})
