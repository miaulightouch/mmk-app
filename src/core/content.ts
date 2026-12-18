import {
  type ContentKey, type ContentQuery, type ContentReply,
  ContentStatus, ErrorCode, NameKind, PageKind, ParameterKind, Region,
} from '../proto/gen/mmk_pb'
import { request } from './client'

export class ContentQueryError extends Error {
  constructor(readonly code: ErrorCode) {
    super(ErrorCode[code] ?? 'unknown content error')
  }
}

function knownKey(key: ContentKey | undefined) {
  if (!key || key.kind === NameKind.UNSPECIFIED || NameKind[key.kind] === undefined) return false
  if (key.kind !== NameKind.JEWEL_OR_RUNE) return true
  const match = /^(?:jewel|rune):(0|[1-9][0-9]{0,9})$/.exec(key.key)
  return match !== null && Number(match[1]) <= 0xffff_ffff
}

function knownQuery(body: ContentQuery['body']) {
  switch (body.case) {
    case 'names':
      return body.value.keys.every(knownKey)
    case 'page':
      return body.value.kind !== PageKind.UNSPECIFIED && PageKind[body.value.kind] !== undefined
    case 'parameter':
      return body.value.kind !== ParameterKind.UNSPECIFIED &&
        ParameterKind[body.value.kind] !== undefined && knownKey(body.value.subject)
    case 'icon':
      return knownKey(body.value)
    default:
      return false
  }
}

// Only the active source can produce applicable replies. Keep one high-water
// mark per region, shared by all callers and all four types of query.
let activeProcess: bigint | undefined
let activeSource: bigint | undefined
const revisions = new Map<Region, bigint>()

export async function queryContent(
  query: ContentQuery,
  current: () => readonly [bigint, bigint],
): Promise<ContentReply> {
  const [process, source] = current()
  const { region, sourceGeneration, body } = query
  if (sourceGeneration !== source) throw new Error('stale content query')
  if ((region !== Region.TW && region !== Region.JP) || !knownQuery(body)) {
    throw new ContentQueryError(ErrorCode.INVALID)
  }
  const expected = body.case === 'icon' ? 'png' : body.case
  const response = await request({ case: 'content', value: query })
  const [nowProcess, nowSource] = current()
  if (process !== nowProcess || source !== nowSource) throw new Error('stale content reply')
  if (response.case === 'error') throw new ContentQueryError(response.value.code)
  if (response.case !== 'content') throw new Error('unexpected content response')
  const reply = response.value
  if (reply.region !== region || reply.sourceGeneration !== source) throw new Error('stale content reply')

  if (reply.body.case === 'page' && reply.body.value.items.some(({ body }) => {
    if (body.case === 'dailyMission') {
      return !body.value.key || !body.value.title || !body.value.objective || !body.value.goal
    }
    if (body.case === 'partTimeJob') {
      const { key, category, difficulty, objective } = body.value
      return !/^[a-zA-Z0-9_]+$/.test(key) || !objective.trim() ||
        !['Basic', 'DayOfWeek', 'Special'].includes(category) ||
        !['Easy', 'Normal', 'Hard'].includes(difficulty)
    }
    return !['abyssSchedule','raidSchedule','craftingRecipe','processingRecipe','shopProduct'].includes(body.case ?? '')
  })) throw new ContentQueryError(ErrorCode.UNSUPPORTED)
  if (reply.status === ContentStatus.UNSPECIFIED || ContentStatus[reply.status] === undefined) {
    throw new Error('unknown content status')
  }
  if (reply.status !== ContentStatus.OK) return reply
  if (reply.body.case !== expected) throw new Error('unexpected content payload')
  if (activeProcess !== process || activeSource !== source) {
    activeProcess = process
    activeSource = source
    revisions.clear()
  }
  if (reply.revision < (revisions.get(region) ?? 0n)) throw new Error('stale content revision')
  revisions.set(region, reply.revision)
  return reply
}
