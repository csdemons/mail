// Счётчик на значке раздела в рейле. Почта — непрочитанные «Входящие» всех учётных
// записей (то же число, что в трее), чат — сумма непрочитанных бесед. У остальных
// разделов счётчика нет.
export function railBadge(module: string, counts: { mail: number; chat: number }): number {
  const clean = (n: number) => (Number.isFinite(n) ? Math.max(0, Math.trunc(n)) : 0)
  if (module === 'mail') return clean(counts.mail)
  if (module === 'chat') return clean(counts.chat)
  return 0
}
