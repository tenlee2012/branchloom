import { t } from '../i18n'
import type {
  RelationColorToken,
  RelationDirection,
  RelationLineStyle,
  RelationTopology,
  RelationType,
  RelationTypePresetKey,
  RelationshipCertainty,
} from './types'

export const RELATION_TOPOLOGIES = ['parent', 'partner', 'association'] as const satisfies readonly RelationTopology[]
export const RELATION_DIRECTIONS = ['directed', 'symmetric'] as const satisfies readonly RelationDirection[]
export const RELATION_LINE_STYLES = ['solid', 'long_dashed', 'short_dashed', 'dotted', 'dash_dot'] as const satisfies readonly RelationLineStyle[]
export const RELATION_COLOR_TOKENS = ['neutral', 'blue', 'green', 'amber', 'red', 'purple', 'teal'] as const satisfies readonly RelationColorToken[]
export const RELATIONSHIP_CERTAINTIES = ['confirmed', 'disputed', 'legendary'] as const satisfies readonly RelationshipCertainty[]

export const RELATION_TYPE_NAME_MAX_LENGTH = 64
export const RELATION_TYPE_ROLE_MAX_LENGTH = 32
export const RELATION_TYPE_DESCRIPTION_MAX_LENGTH = 500
export const RELATION_TYPE_SORT_ORDER_MIN = -10_000
export const RELATION_TYPE_SORT_ORDER_MAX = 10_000
export const RELATIONSHIP_TRADITION_MAX_LENGTH = 120

export interface RelationColorTokenMeta {
  token: RelationColorToken
  readonly label: string
  /** Screen stroke & accent color (WCAG readable on light surfaces). */
  screenStroke: string
  /** Subtle chip / legend surface tint on screen. */
  screenSurface: string
  /** High-contrast print-safe color (never light yellow / fluorescent on white paper). */
  printColor: string
  /** Grayscale print tone fallback for monochrome charts. */
  grayscaleTone: string
}

export const RELATION_COLOR_PALETTE: Readonly<Record<RelationColorToken, RelationColorTokenMeta>> = {
  neutral: {
    token: 'neutral',
    get label() { return t('中性灰') },
    screenStroke: '#4b5563',
    screenSurface: '#f3f4f6',
    printColor: '#374151',
    grayscaleTone: '#4b5563',
  },
  blue: {
    token: 'blue',
    get label() { return t('深蓝') },
    screenStroke: '#1d4ed8',
    screenSurface: '#eff6ff',
    printColor: '#1e3a8a',
    grayscaleTone: '#333333',
  },
  green: {
    token: 'green',
    get label() { return t('深绿') },
    screenStroke: '#15803d',
    screenSurface: '#f0fdf4',
    printColor: '#14532d',
    grayscaleTone: '#404040',
  },
  amber: {
    token: 'amber',
    get label() { return t('琥珀棕') },
    screenStroke: '#b45309',
    screenSurface: '#fffbeb',
    printColor: '#78350f',
    grayscaleTone: '#525252',
  },
  red: {
    token: 'red',
    get label() { return t('深红') },
    screenStroke: '#b91c1c',
    screenSurface: '#fef2f2',
    printColor: '#7f1d1d',
    grayscaleTone: '#262626',
  },
  purple: {
    token: 'purple',
    get label() { return t('深紫') },
    screenStroke: '#6d28d9',
    screenSurface: '#f5f3ff',
    printColor: '#4c1d95',
    grayscaleTone: '#4a4a4a',
  },
  teal: {
    token: 'teal',
    get label() { return t('青灰') },
    screenStroke: '#0f766e',
    screenSurface: '#f0fdfa',
    printColor: '#115e59',
    grayscaleTone: '#5c5c5c',
  },
}

export interface RelationLineStyleMeta {
  style: RelationLineStyle
  readonly label: string
  /** SVG stroke-dasharray value (empty string for solid). */
  svgDashArray: string
  /** Cytoscape line-style value. */
  cytoscapeStyle: 'solid' | 'dashed' | 'dotted'
  /** Cytoscape line-dash-pattern for dashed styles. */
  cytoscapeDashPattern: readonly number[]
  /** PDF dash pattern matching Krilla renderer (§4.4). */
  pdfDashPattern: readonly number[]
}

export const RELATION_LINE_STYLE_META: Readonly<Record<RelationLineStyle, RelationLineStyleMeta>> = {
  solid: {
    style: 'solid',
    get label() { return t('实线') },
    svgDashArray: '',
    cytoscapeStyle: 'solid',
    cytoscapeDashPattern: [],
    pdfDashPattern: [],
  },
  long_dashed: {
    style: 'long_dashed',
    get label() { return t('长虚线') },
    svgDashArray: '8 4',
    cytoscapeStyle: 'dashed',
    cytoscapeDashPattern: [7, 3],
    pdfDashPattern: [7, 3],
  },
  short_dashed: {
    style: 'short_dashed',
    get label() { return t('短虚线') },
    svgDashArray: '4 4',
    cytoscapeStyle: 'dashed',
    cytoscapeDashPattern: [3, 3],
    pdfDashPattern: [3, 3],
  },
  dotted: {
    style: 'dotted',
    get label() { return t('点线') },
    svgDashArray: '1.5 3.5',
    cytoscapeStyle: 'dotted',
    cytoscapeDashPattern: [1, 3],
    pdfDashPattern: [1, 3],
  },
  dash_dot: {
    style: 'dash_dot',
    get label() { return t('点划线') },
    svgDashArray: '7 3 1.5 3',
    cytoscapeStyle: 'dashed',
    cytoscapeDashPattern: [6, 2, 1, 2],
    pdfDashPattern: [6, 2, 1, 2],
  },
}

export const relationTopologyLabels: Readonly<Record<RelationTopology, string>> = {
  get parent() { return t('亲属扩展') },
  get partner() { return t('伴侣扩展') },
  get association() { return t('关联关系') },
}

export const relationDirectionLabels: Readonly<Record<RelationDirection, string>> = {
  get directed() { return t('有向（区分双方角色）') },
  get symmetric() { return t('对称（双方对等）') },
}

export const relationshipCertaintyLabels: Readonly<Record<RelationshipCertainty, string>> = {
  get confirmed() { return t('确凿') },
  get disputed() { return t('存疑') },
  get legendary() { return t('传说／异说') },
}

export interface RelationTypePresetEntry {
  topology: RelationTopology
  name: string
  direction: RelationDirection
  fromRole: string
  toRole: string
  lineStyle: RelationLineStyle
  colorToken: RelationColorToken
  description: string
  sortOrder: number
}

export interface RelationTypePresetDefinition {
  key: RelationTypePresetKey
  readonly name: string
  readonly description: string
  readonly entries: readonly RelationTypePresetEntry[]
}

export const RELATION_TYPE_PRESETS: readonly RelationTypePresetDefinition[] = [
  {
    key: 'general-clan',
    get name() { return t('常规宗族与社会') },
    get description() { return t('适用于传统宗族史与社会关系网，包含兼祧、过继、师徒、结拜、东家／门客等常见词表。') },
    entries: [
      {
        topology: 'parent',
        name: '兼祧',
        direction: 'directed',
        fromRole: '兼祧父母',
        toRole: '兼祧子女',
        lineStyle: 'long_dashed',
        colorToken: 'green',
        description: '一子承祧两房的传统宗族继嗣关系',
        sortOrder: 10,
      },
      {
        topology: 'parent',
        name: '过继',
        direction: 'directed',
        fromRole: '嗣父母',
        toRole: '嗣子女',
        lineStyle: 'short_dashed',
        colorToken: 'teal',
        description: '同宗过继立嗣关系',
        sortOrder: 20,
      },
      {
        topology: 'association',
        name: '师徒',
        direction: 'directed',
        fromRole: '师父',
        toRole: '徒弟',
        lineStyle: 'dash_dot',
        colorToken: 'amber',
        description: '传道授业、师承或学艺引导关系',
        sortOrder: 10,
      },
      {
        topology: 'association',
        name: '结拜',
        direction: 'symmetric',
        fromRole: '结拜兄弟姐妹',
        toRole: '结拜兄弟姐妹',
        lineStyle: 'short_dashed',
        colorToken: 'blue',
        description: '异姓金兰或盟誓结拜关系',
        sortOrder: 20,
      },
      {
        topology: 'association',
        name: '东家／门客',
        direction: 'directed',
        fromRole: '东家',
        toRole: '门客',
        lineStyle: 'long_dashed',
        colorToken: 'neutral',
        description: '庇护、幕僚或主客依附关系',
        sortOrder: 30,
      },
    ],
  },
  {
    key: 'myth-literature',
    get name() { return t('神话与文学人物网') },
    get description() { return t('适用于神话、戏剧与文学人物关系网，包含师徒、崇拜／信徒、随从、宿敌、化身与二次孕育。') },
    entries: [
      {
        topology: 'parent',
        name: '二次孕育',
        direction: 'directed',
        fromRole: '孕育者',
        toRole: '所孕育者',
        lineStyle: 'long_dashed',
        colorToken: 'amber',
        description: '神话或传说中的再孕、重生或神性孕育关系',
        sortOrder: 10,
      },
      {
        topology: 'association',
        name: '师徒',
        direction: 'directed',
        fromRole: '师父',
        toRole: '徒弟',
        lineStyle: 'dash_dot',
        colorToken: 'amber',
        description: '传授技艺、教导或引路关系',
        sortOrder: 10,
      },
      {
        topology: 'association',
        name: '崇拜／信徒',
        direction: 'directed',
        fromRole: '神祇',
        toRole: '信徒',
        lineStyle: 'long_dashed',
        colorToken: 'purple',
        description: '神祇与信徒、祭司或教团之间的崇拜关系',
        sortOrder: 20,
      },
      {
        topology: 'association',
        name: '随从',
        direction: 'directed',
        fromRole: '主神',
        toRole: '随从',
        lineStyle: 'short_dashed',
        colorToken: 'teal',
        description: '神祇或核心人物与其随行伴随者',
        sortOrder: 30,
      },
      {
        topology: 'association',
        name: '宿敌',
        direction: 'symmetric',
        fromRole: '',
        toRole: '',
        lineStyle: 'dotted',
        colorToken: 'red',
        description: '持续对抗、冲突或敌对关系',
        sortOrder: 40,
      },
      {
        topology: 'association',
        name: '化身',
        direction: 'directed',
        fromRole: '本体',
        toRole: '化身',
        lineStyle: 'dash_dot',
        colorToken: 'blue',
        description: '化身、转世或不同神格显现关系',
        sortOrder: 50,
      },
    ],
  },
]

export function getRelationTypePreset(presetKey: string): RelationTypePresetDefinition | undefined {
  return RELATION_TYPE_PRESETS.find((preset) => preset.key === presetKey)
}

export function normalizeRelationTypeName(name: string): string {
  return name.normalize('NFC').trim().replace(/\s+/gu, ' ').toLocaleLowerCase()
}

export function defaultDirectionForTopology(topology: RelationTopology): RelationDirection {
  return topology === 'partner' ? 'symmetric' : 'directed'
}

export function isDirectionAllowedForTopology(
  topology: RelationTopology,
  direction: RelationDirection,
): boolean {
  if (topology === 'parent') return direction === 'directed'
  if (topology === 'partner') return direction === 'symmetric'
  return direction === 'directed' || direction === 'symmetric'
}

export function compareRelationTypes(left: RelationType, right: RelationType): number {
  return left.sortOrder - right.sortOrder
    || left.name.localeCompare(right.name, 'zh-CN')
    || left.id.localeCompare(right.id)
}

export function sortRelationTypes(items: readonly RelationType[]): RelationType[] {
  return [...items].sort(compareRelationTypes)
}

export function isRelationType(value: unknown): value is RelationType {
  if (typeof value !== 'object' || value === null || Array.isArray(value)) return false
  const record = value as Record<string, unknown>
  return typeof record.id === 'string'
    && typeof record.projectId === 'string'
    && (record.revision === undefined || (typeof record.revision === 'number' && Number.isInteger(record.revision) && record.revision > 0))
    && typeof record.topology === 'string'
    && (RELATION_TOPOLOGIES as readonly string[]).includes(record.topology)
    && typeof record.name === 'string'
    && typeof record.direction === 'string'
    && (RELATION_DIRECTIONS as readonly string[]).includes(record.direction)
    && typeof record.fromRole === 'string'
    && typeof record.toRole === 'string'
    && typeof record.lineStyle === 'string'
    && (RELATION_LINE_STYLES as readonly string[]).includes(record.lineStyle)
    && typeof record.colorToken === 'string'
    && (RELATION_COLOR_TOKENS as readonly string[]).includes(record.colorToken)
    && typeof record.description === 'string'
    && typeof record.sortOrder === 'number'
    && Number.isInteger(record.sortOrder)
    && typeof record.createdAt === 'string'
    && typeof record.updatedAt === 'string'
}

export function validateRelationType(
  candidate: RelationType,
  existing: readonly RelationType[],
  options: { existingRecord?: RelationType; isReferenced?: boolean } = {},
): string | undefined {
  if (!(RELATION_TOPOLOGIES as readonly string[]).includes(candidate.topology)) {
    return t('关系拓扑原语无效。')
  }
  const trimmedName = candidate.name.trim()
  const nameLength = Array.from(trimmedName).length
  if (nameLength < 1 || nameLength > RELATION_TYPE_NAME_MAX_LENGTH) {
    return t('关系类型名称长度需在 1 到 {0} 个字符之间。', [RELATION_TYPE_NAME_MAX_LENGTH])
  }
  if (!(RELATION_DIRECTIONS as readonly string[]).includes(candidate.direction)
    || !isDirectionAllowedForTopology(candidate.topology, candidate.direction)) {
    return t('当前拓扑分类不支持所选方向性。')
  }
  const fromRole = candidate.fromRole.trim()
  const toRole = candidate.toRole.trim()
  if (candidate.direction === 'directed') {
    const fromLength = Array.from(fromRole).length
    const toLength = Array.from(toRole).length
    if (fromLength < 1 || fromLength > RELATION_TYPE_ROLE_MAX_LENGTH || toLength < 1 || toLength > RELATION_TYPE_ROLE_MAX_LENGTH) {
      return t('有向关系的双方角色名称均需填写，且不超过 {0} 个字符。', [RELATION_TYPE_ROLE_MAX_LENGTH])
    }
  } else {
    if (Array.from(fromRole).length > RELATION_TYPE_ROLE_MAX_LENGTH || Array.from(toRole).length > RELATION_TYPE_ROLE_MAX_LENGTH) {
      return t('角色名称不能超过 {0} 个字符。', [RELATION_TYPE_ROLE_MAX_LENGTH])
    }
  }
  if (!(RELATION_LINE_STYLES as readonly string[]).includes(candidate.lineStyle)) {
    return t('请选择有效的线型。')
  }
  if (!(RELATION_COLOR_TOKENS as readonly string[]).includes(candidate.colorToken)) {
    return t('请选择有效的语义色板。')
  }
  if (Array.from(candidate.description).length > RELATION_TYPE_DESCRIPTION_MAX_LENGTH) {
    return t('关系类型说明不能超过 {0} 个字符。', [RELATION_TYPE_DESCRIPTION_MAX_LENGTH])
  }
  if (!Number.isInteger(candidate.sortOrder)
    || candidate.sortOrder < RELATION_TYPE_SORT_ORDER_MIN
    || candidate.sortOrder > RELATION_TYPE_SORT_ORDER_MAX) {
    return t('排序权重必须是 {0} 到 {1} 之间的整数。', [RELATION_TYPE_SORT_ORDER_MIN, RELATION_TYPE_SORT_ORDER_MAX])
  }
  if (options.existingRecord && options.isReferenced) {
    if (options.existingRecord.topology !== candidate.topology) {
      return t('该关系类型已被人物关系引用，不能修改拓扑分类。')
    }
    if (options.existingRecord.direction !== candidate.direction) {
      return t('该关系类型已被人物关系引用，不能切换方向性。')
    }
  }
  const normalizedName = normalizeRelationTypeName(trimmedName)
  const duplicate = existing.some((item) =>
    item.id !== candidate.id
    && item.projectId === candidate.projectId
    && item.topology === candidate.topology
    && normalizeRelationTypeName(item.name) === normalizedName)
  if (duplicate) {
    return t('同一分类下已存在同名关系类型。')
  }
  return undefined
}

export function getRelationEndpointRole(
  relationType: RelationType,
  endpoint: 'from' | 'to',
): string {
  if (relationType.direction === 'symmetric') {
    const preferred = endpoint === 'from' ? relationType.fromRole.trim() : relationType.toRole.trim()
    return preferred || relationType.fromRole.trim() || relationType.toRole.trim() || relationType.name
  }
  return endpoint === 'from'
    ? (relationType.fromRole.trim() || relationType.name)
    : (relationType.toRole.trim() || relationType.name)
}

/**
 * Format a human-readable directional or symmetric relationship preview sentence.
 * Example (directed): "西勒诺斯（师父） → 狄俄尼索斯（徒弟）"
 * Example (symmetric): "狄俄尼索斯 ↔ 彭透斯（宿敌）"
 */
export function formatRelationTypeSentence(
  relationType: RelationType,
  fromName: string,
  toName: string,
): string {
  if (relationType.direction === 'symmetric') {
    return t('{0} ↔ {1}（{2}）', [fromName, toName, relationType.name])
  }
  const fromRole = getRelationEndpointRole(relationType, 'from')
  const toRole = getRelationEndpointRole(relationType, 'to')
  return t('{0}（{1}） → {2}（{3}）', [fromName, fromRole, toName, toRole])
}

/**
 * Format how `otherPerson` is described from `perspectivePersonId`'s point of view for a custom RelationType.
 */
export function formatCustomRelationPerspectiveLabel(
  relationType: RelationType,
  isCurrentPersonFrom: boolean,
): string {
  if (relationType.direction === 'symmetric') {
    return relationType.name
  }
  const otherRole = getRelationEndpointRole(relationType, isCurrentPersonFrom ? 'to' : 'from')
  return otherRole === relationType.name ? relationType.name : t('{0}（{1}）', [otherRole, relationType.name])
}

export function formatCertaintyAndTraditionBadge(
  certainty?: RelationshipCertainty,
  tradition?: string,
): string {
  const trimmedTradition = tradition?.trim() ?? ''
  const isNonConfirmed = certainty && certainty !== 'confirmed'
  if (!isNonConfirmed && !trimmedTradition) return ''
  const certaintyText = isNonConfirmed ? relationshipCertaintyLabels[certainty] : ''
  if (certaintyText && trimmedTradition) {
    return t('〔{0}：{1}〕', [certaintyText, trimmedTradition])
  }
  if (certaintyText) {
    return t('〔{0}〕', [certaintyText])
  }
  return t('〔{0}〕', [trimmedTradition])
}
