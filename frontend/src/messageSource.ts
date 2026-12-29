/** Ответ message_source: исходник письма для технического просмотра. */
export interface MessageSource {
  /** Исходник письма (заголовки и MIME-части); очень большие обрезаны до начала. */
  text: string
  /** Размер исходника в байтах до обрезки. */
  size: number
  truncated: boolean
}
