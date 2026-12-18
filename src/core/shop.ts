import type { PersonalProgress, PersonalProgress_Entry as Purchase } from '../proto/gen/mmk_pb'

export function validClock(ms: bigint) {
  return ms >= 946684800000n && ms < 4102444800000n
}

function validPurchase(row: Purchase) {
  return row.key >= -2147483648n && row.key <= 4294967295n && row.key !== 0n &&
    row.count !== undefined && row.count > 0n && row.count <= 2147483647n &&
    row.timeRaw !== undefined && validClock(row.timeRaw)
}

function validTab(tab: number) {
  return Number.isInteger(tab) && tab > 0 && tab <= 0xffff_ffff
}

// Check once when a snapshot arrives. Duplicates must stay invalid even
// after replacing a row that would otherwise hide the original conflict.
export function verifyShop(p: PersonalProgress, timed: boolean) {
  const purchasesComplete = p.purchasesComplete && timed && p.shops.every(validPurchase) &&
    new Set(p.shops.map(row => Number(row.key) >>> 0)).size === p.shops.length
  const manualTabsComplete = p.manualTabsComplete && timed && p.manualTabs.every(validTab) &&
    new Set(p.manualTabs).size === p.manualTabs.length
  if (purchasesComplete === p.purchasesComplete && manualTabsComplete === p.manualTabsComplete) return p
  return { ...p, purchasesComplete, manualTabsComplete }
}

export function replaceShop(p: PersonalProgress, d: PersonalProgress | undefined, timed: boolean, stale: boolean): PersonalProgress {
  const row = d?.shops[0], tab = d?.manualTabs[0]
  const products = d?.purchasesComplete !== undefined || !!d?.shops.length
  const manual = d?.manualTabsComplete !== undefined || !!d?.manualTabs.length
  if (products === manual) return { ...p, purchasesComplete: false, manualTabsComplete: false }
  if (manual) {
    if (stale || !timed || !d?.manualTabsComplete || d.manualTabs.length !== 1 || tab === undefined || !validTab(tab)) {
      return { ...p, manualTabsComplete: false }
    }
    return p.manualTabs.includes(tab) ? p : { ...p, manualTabs: [...p.manualTabs, tab] }
  }
  if (stale || !d || !row || d.shops.length !== 1 || d.purchasesComplete === false ||
      (d.purchasesComplete && (!timed || !validPurchase(row)))) {
    return { ...p, purchasesComplete: false }
  }
  // Legacy history can still be displayed. It cannot authorize an estimate.
  const shops = [row, ...p.shops.filter(old => (Number(old.key) >>> 0) !== (Number(row.key) >>> 0))]
  return { ...p, shops, purchasesComplete: d.purchasesComplete ? p.purchasesComplete : false }
}

// A full inventory can be newer than just one side of an interleaved
// inventory/shop stream. Move only the four shop fields across that boundary.
export function withShop(base: PersonalProgress, shop: PersonalProgress): PersonalProgress {
  const { shops, purchasesComplete, manualTabs, manualTabsComplete } = shop
  return { ...base, shops, purchasesComplete, manualTabs, manualTabsComplete }
}
