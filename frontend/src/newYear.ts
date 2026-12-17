/** Даты по местному времени, с 1 декабря по 15 января включительно. */
export function isNewYearSeason(date: Date = new Date()): boolean {
  const month = date.getMonth()
  return month === 11 || (month === 0 && date.getDate() <= 15)
}

export type WinterFrame = 'auto' | 'always' | 'off'

export function showWinterFrame(mode: WinterFrame, date: Date = new Date()): boolean {
  return mode === 'always' || (mode === 'auto' && isNewYearSeason(date))
}
