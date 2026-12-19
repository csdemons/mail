/** Что можно открыть программой компьютера прямо из письма (тот же список, что в программе — dragout::openable). */
const OPENABLE_EXT = /\.(docx?|docm|dotx?|rtf|odt|ott|xlsx?|xlsm|xltx?|csv|ods|ots|pptx?|pptm|ppsx?|odp|otp|pdf|djvu|txt|log|md|xml|json|png|jpe?g|gif|bmp|tiff?|webp|heic|vsdx?|odg|mpp|eml|msg|ics|vcf|mp3|mp4|wav|avi|mkv|mov)$/i

/** Форматы, в которых возможны макросы: старые двоичные документы, шаблоны и показы Office,
 *  а также современные форматы с макросами (dragout::has_macros). Требуют подтверждения. */
const MACRO_EXT = /\.(doc|dot|xls|xlt|ppt|pot|pps|docm|dotm|xlsm|xltm|pptm|potm|ppsm|xla|xlam|ppam)$/i

export function hasMacros(name: string): boolean {
  return MACRO_EXT.test(name.trim().replace(/[. ]+$/, ''))
}

export function canOpenLocally(name: string): boolean {
  const n = name.trim().replace(/[. ]+$/, '')
  const dot = n.lastIndexOf('.')
  return dot > 0 && OPENABLE_EXT.test(n)
}
