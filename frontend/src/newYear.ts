/** Новогодний орнамент показывается в сезон праздников и сам исчезает после него.
 *  Даты — по местному времени: декабрь целиком и первая половина января. */
export function isNewYearSeason(date: Date = new Date()): boolean {
  const month = date.getMonth()
  return month === 11 || (month === 0 && date.getDate() <= 15)
}
