// Типы Nextcloud Deck. Реэкспортируются из types.ts для существующих импортов.
export interface DeckBoard {
  id: number
  title: string
  color: string
  archived: boolean
  canEdit: boolean
  canManage: boolean
  canShare: boolean
  owner: string
}

export interface DeckLabel {
  id: number
  title: string
  color: string
}

export interface DeckAcl {
  id: number
  kind: number
  participantUid: string
  participantName: string
  permissionEdit: boolean
  permissionShare: boolean
  permissionManage: boolean
  owner: boolean
}

export interface DeckCard {
  id: number
  stackId: number
  title: string
  description: string
  /** Цвет карточки из Deck (`RRGGBB`); null — обычный фон. */
  color: string | null
  order: number
  duedate: string | null
  startdate: string | null
  done: boolean
  archived: boolean
  labels: DeckLabel[]
  assigned: DeckUser[]
  dependentCards: number[] | null
  owner: string
  commentsUnread: number
  attachmentCount: number
  createdAt: number
  lastModified: number
}

export interface DeckStack {
  id: number
  title: string
  order: number
  cards: DeckCard[]
}

export interface DeckUser {
  uid: string
  name: string
}

export interface DeckBoardDetails {
  labels: DeckLabel[]
  users: DeckUser[]
  acl: DeckAcl[]
}

export interface DeckComment {
  id: number
  author: string
  authorId: string
  own: boolean
  message: string
  created: string
}

export interface DeckAttachment {
  id: number
  name: string
  size: number
  mimetype: string
  fileId: number | null
  kind: string
  deletedAt: number
}

export interface DeckActivity { id: number; author: string; authorId: string; subject: string; date: string }

/** Найденная карточка Deck — с доской и колонкой. */
export interface DeckHit {
  boardId: number
  board: string
  stackId: number
  stack: string
  card: DeckCard
}
