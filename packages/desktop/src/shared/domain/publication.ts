import { t } from '../i18n'
import type { Attachment, PersonName, Project, RelationType } from './types'

export type PublicationFormat = 'modern' | 'traditional' | 'chart'
export type PublicationChapter = 'cover' | 'preface' | 'contents' | 'tree' | 'biographies' | 'events' | 'sources' | 'appendices' | 'index'
export type PublicationAssociationMode = 'none' | 'withinSelected' | 'oneHop'
export type PublicationChartLayout = 'generations' | 'network'
export type PublicationAssociationDisplay = 'cardsOnly' | 'linesAndCards' | 'biographiesOnly'
export type PublicationColorMode = 'grayscale' | 'color'

export const PUBLICATION_PARENT_TYPES = ['biological', 'adoptive', 'step', 'guardian', 'custom'] as const

export interface PublicationPlan {
  id: string
  name: string
  format: PublicationFormat
  title: string
  subtitle: string
  editor: string
  edition: string
  date: string
  preface: string
  scope: {
    mode: 'all' | 'branch' | 'ancestors' | 'descendants'
    roots: string[]
    generations: number | null
    startGeneration: number
    partners: boolean
    parentTypes: string[]
    associationMode?: PublicationAssociationMode
    customRelationTypeIds?: string[]
    exclude: string[]
  }
  chapters: PublicationChapter[]
  fields: string[]
  paper: { widthMm: number; heightMm: number; marginMm: number; gutterMm: number; fontSize: number; duplex: boolean }
  chart: {
    tiled: boolean
    fontSize: number
    overlapMm: number
    layout?: PublicationChartLayout
    associationDisplay?: PublicationAssociationDisplay
    associationLineTypeIds?: string[]
    colorMode?: PublicationColorMode
    showEdgeLabels?: boolean
  }
  coverAttachmentId: string | null
  images: Array<{ attachmentId: string; personId: string | null; caption: string }>
  appendices: Array<{ attachmentId: string; pages: string }>
}

export interface PublicationRequest {
  operation: 'context' | 'savePlan' | 'deletePlan' | 'start' | 'status' | 'report' | 'read' | 'cancel' | 'release' | 'pdfInfo'
  projectId: string
  jobId?: string
  plan?: PublicationPlan
  planId?: string
  expectedRevision?: number
  attachmentId?: string
  offset?: number
  length?: number
}
export interface PublicationPerson { id: string; names: PersonName[] }
export interface PublicationContext {
  revision: number
  project: Project
  people: PublicationPerson[]
  attachments: Attachment[]
  relationTypes?: RelationType[]
}
export interface PublicationStatus {
  state: 'running' | 'ready' | 'failed' | 'cancelled'
  stage: string
  completed: number
  total: number
  revision: number
  pages: number
  bytes: number
  error: string | null
  stale: boolean
}
export interface PublicationReport {
  people: number
  relationships: number
  branches: number
  pages: number
  bytes: number
  elapsedMs: number
  entries: Array<{ id: string; name: string; number: number; generation: number | null; branch: number; page: number | null }>
  excluded: Array<{ id: string; reason: string }>
  issues: Array<{ code: string; message: string; targetId: string }>
}

export const chapterLabels: Record<PublicationChapter, string> = {
  get cover() { return t('封面') }, get preface() { return t('谱序') }, get contents() { return t('目录') }, get tree() { return t('世系图') }, get biographies() { return t('人物传记') },
  get events() { return t('家族大事记') }, get sources() { return t('史料来源') }, get appendices() { return t('史料附录') }, get index() { return t('姓名索引') },
}
export const fieldLabels: Record<string, string> = {
  get names() { return t('其他姓名') }, get status() { return t('在世状态') }, get dates() { return t('生卒时间') }, get places() { return t('生卒地点') }, get biography() { return t('生平') },
  get notes() { return t('备注') }, get relationships() { return t('亲属关系') }, get careers() { return t('职业履历') }, get titles() { return t('称谓') }, get photos() { return t('人物照片') }, get citations() { return t('引用与摘录') },
}
export const publicationParentTypeLabels: Record<(typeof PUBLICATION_PARENT_TYPES)[number], string> = {
  get biological() { return t('生育') },
  get adoptive() { return t('收养') },
  get step() { return t('继亲') },
  get guardian() { return t('监护') },
  get custom() { return t('自定义亲子') },
}
export const associationModeLabels: Record<PublicationAssociationMode, string> = {
  get none() { return t('不收录关联关系') },
  get withinSelected() { return t('仅收录已选人物间的关联') },
  get oneHop() { return t('向外扩展一跳关联人物') },
}
export const chartLayoutLabels: Record<PublicationChartLayout, string> = {
  get generations() { return t('分代世系挂图') },
  get network() { return t('关系网络挂图') },
}
export const associationDisplayLabels: Record<PublicationAssociationDisplay, string> = {
  get cardsOnly() { return t('仅卡片列出关联') },
  get linesAndCards() { return t('连线与卡片同步展示') },
  get biographiesOnly() { return t('仅在人物传记详列') },
}
export const colorModeLabels: Record<PublicationColorMode, string> = {
  get grayscale() { return t('黑白打印优化') },
  get color() { return t('彩色模式') },
}

/**
 * Standalone Chart format (`format === 'chart'`) has no biography chapter;
 * `biographiesOnly` falls back to `cardsOnly` per spec §4.1.
 */
export function effectiveAssociationDisplay(
  format: PublicationFormat,
  display?: PublicationAssociationDisplay,
): PublicationAssociationDisplay {
  const resolved = display ?? 'linesAndCards'
  if (format === 'chart' && resolved === 'biographiesOnly') return 'cardsOnly'
  return resolved
}

export function normalizePublicationPlan(plan: PublicationPlan): PublicationPlan {
  const associationMode: PublicationAssociationMode = plan.scope.associationMode ?? 'none'
  const layout: PublicationChartLayout = plan.chart.layout ?? 'generations'
  const colorMode: PublicationColorMode = plan.chart.colorMode ?? 'grayscale'
  const associationDisplay = effectiveAssociationDisplay(plan.format, plan.chart.associationDisplay)
  return {
    ...plan,
    scope: {
      ...plan.scope,
      associationMode,
      customRelationTypeIds: [...(plan.scope.customRelationTypeIds ?? [])],
    },
    chart: {
      ...plan.chart,
      layout,
      associationDisplay,
      associationLineTypeIds: [...(plan.chart.associationLineTypeIds ?? [])],
      colorMode,
      showEdgeLabels: plan.chart.showEdgeLabels ?? true,
    },
  }
}

export function newPublicationPlan(title: string, format: PublicationFormat = 'modern'): PublicationPlan {
  return {
    id: crypto.randomUUID(),
    name: format === 'modern' ? t('现代谱册') : format === 'traditional' ? t('传统谱册') : t('世系挂图'),
    format,
    title,
    subtitle: '',
    editor: '',
    edition: '',
    date: new Date().toLocaleDateString('sv-SE'),
    preface: '',
    scope: {
      mode: 'all',
      roots: [],
      generations: null,
      startGeneration: 1,
      partners: true,
      parentTypes: [...PUBLICATION_PARENT_TYPES],
      associationMode: 'none',
      customRelationTypeIds: [],
      exclude: [],
    },
    chapters: Object.keys(chapterLabels) as PublicationChapter[],
    fields: Object.keys(fieldLabels).filter((key) => key !== 'notes'),
    paper: { widthMm: 210, heightMm: 297, marginMm: 18, gutterMm: 8, fontSize: format === 'traditional' ? 14 : 12, duplex: true },
    chart: {
      tiled: true,
      fontSize: 10,
      overlapMm: 5,
      layout: 'generations',
      associationDisplay: 'linesAndCards',
      associationLineTypeIds: [],
      colorMode: 'grayscale',
      showEdgeLabels: true,
    },
    coverAttachmentId: null,
    images: [],
    appendices: [],
  }
}
