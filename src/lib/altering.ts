// The altering (加工) facilities' queues at a moment: how far each work is and how long it has left, and how long each
// facility has left in all. Works are made one after another, each starting when the one before it ends; one done stays
// in the queue (to be taken) until the game is told otherwise.
import { N, t, type Key } from '@/lib/i18n'
import type { AlteringFacility, AlteringState, GameNames } from '@/types'

/** The facilities in the order the game lists them. */
export const FACILITIES: AlteringFacility[] = ['metal', 'wood', 'cloth', 'leather', 'medicine', 'food']

/** A facility's name when the game data has none. */
export const FACILITY_NAME: Record<AlteringFacility, Key> = {
  unknown: N('altering.processingFacility'),
  metal: N('altering.metalProcessing'),
  wood: N('altering.woodProcessing'),
  cloth: N('altering.clothProcessing'),
  leather: N('altering.leatherProcessing'),
  medicine: N('altering.medicineProcessing'),
  food: N('altering.ingredientProcessing'),
}

/** A facility's name as the game shows it, else ours. */
export const facilityName = (names: Pick<GameNames, 'alteringFacilities'>, f: AlteringFacility) =>
  names.alteringFacilities?.[f] || t(FACILITY_NAME[f])

/** The file name of a facility's icon where the game data names one ('': none). */
export const facilityIconName = (names: Pick<GameNames, 'alteringFacilityIcons'>, f: AlteringFacility) =>
  names.alteringFacilityIcons?.[f] ?? ''

export type WorkRow = {
  item: number
  /** As the game shows it ('': not known). */
  name: string
  icon: string
  start: number
  end: number
  /** How far it is, 0–1. */
  progress: number
  /** Seconds until it is done (0: done). */
  left: number
  /** How long it takes to make, on its own (not counting the works before it). */
  duration: number
  done: boolean
  /** Being made now: started and not done. One waiting its turn is neither this nor done. */
  making: boolean
}

export type FacilityRow = {
  facility: AlteringFacility
  works: WorkRow[]
  /** Works done (their results not taken yet). */
  done: number
  /** Seconds until the last work is done (0: all done). */
  left: number
}

/** Each facility's queue at `now` (Unix seconds), in the game's order; `idle`: those making nothing; `all`: the six
 * facilities, each with its queue (empty where it makes nothing or was not told). */
export function facilities(
  a: AlteringState,
  names: Pick<GameNames, 'alteringItems'>,
  now: number,
): { busy: FacilityRow[]; idle: AlteringFacility[]; all: FacilityRow[] } {
  const rows = a.queues
    .map((q): FacilityRow => {
      const works = q.works.map((w): WorkRow => {
        const item = names.alteringItems?.[w.item]
        const span = w.end - w.start
        const progress = span > 0 ? Math.min(1, Math.max(0, (now - w.start) / span)) : now >= w.end ? 1 : 0
        const left = Math.max(0, w.end - now)
        const done = left === 0
        return {
          ...w,
          name: item?.name ?? '',
          icon: item?.icon ?? '',
          progress,
          left,
          duration: Math.max(0, span),
          done,
          making: !done && now >= w.start,
        }
      })
      return {
        facility: q.facility,
        works,
        done: works.filter((w) => w.done).length,
        left: works.reduce((m, w) => Math.max(m, w.left), 0),
      }
    })
    .sort((x, y) => order(x.facility) - order(y.facility))
  const all = FACILITIES.map(
    (facility): FacilityRow => rows.find((r) => r.facility === facility) ?? { facility, works: [], done: 0, left: 0 },
  )
  return {
    busy: rows.filter((r) => r.works.length),
    idle: rows.filter((r) => !r.works.length).map((r) => r.facility),
    all,
  }
}

const order = (f: AlteringFacility) => {
  const i = FACILITIES.indexOf(f)
  return i < 0 ? FACILITIES.length : i
}

/** Whole percent, as the game shows it: 100 only once done. */
export const percent = (w: WorkRow) => (w.done ? 100 : Math.min(99, Math.floor(w.progress * 100)))

/** Seconds as `h:mm:ss` (hours past a day keep counting). */
export function clock(s: number): string {
  const t = Math.max(0, Math.ceil(s))
  const h = Math.floor(t / 3600)
  const m = Math.floor((t % 3600) / 60)
  const sec = t % 60
  return `${h}:${String(m).padStart(2, '0')}:${String(sec).padStart(2, '0')}`
}
