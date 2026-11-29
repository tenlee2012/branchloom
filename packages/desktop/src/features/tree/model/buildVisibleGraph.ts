import { t } from '../../../shared/i18n'
import type {
  BuiltinParentRelation,
  BuiltinPartnerRelation,
  Person,
  PrototypeState,
  RelationColorToken,
  RelationDirection,
  RelationLineStyle,
  RelationType,
  Relationship,
} from '../../../shared/domain/types'
import { traverseFamilyGraph, type FamilyTreeMode } from '../../../shared/domain/familyGraph'
import { getPrimaryName } from '../../../shared/domain/personNames'
import {
  RELATION_COLOR_PALETTE,
  RELATION_LINE_STYLE_META,
  compareRelationTypes,
} from '../../../shared/domain/relationTypes'

export type TreeMode = FamilyTreeMode
export type CanvasLayoutMode = 'tree' | 'network'

export interface VisibleGraphOptions {
  centerPersonId: string
  mode: TreeMode
  generationsUp: number
  generationsDown: number
  collapsedPersonIds: ReadonlySet<string>
  warningThreshold?: number
  relationTypes?: readonly RelationType[]
  showAssociations?: boolean
  associationTypeFilter?: string
  canvasLayout?: CanvasLayoutMode
}

export interface VisibleGraph {
  status: 'ready' | 'missing-center'
  nodes: VisibleGraphNode[]
  edges: VisibleGraphEdge[]
  thresholdExceeded: boolean
  warningThreshold: number
  truncated?: boolean
  limits?: { maxNodes: number; maxEdges: number; returnedNodes: number; returnedEdges: number }
}

export interface VisibleGraphNode {
  id: string
  generation: number
  person: Person
  primaryName: string
  birthLabel: string
  deathLabel: string
  birthPlaceLabel: string
  collapsed: boolean
}

export interface VisibleGraphEdge {
  id: string
  source: string
  target: string
  label: string
  lineStyle: 'solid' | 'dashed' | 'dotted'
  relationLineStyle?: RelationLineStyle
  dashPattern?: readonly number[]
  colorToken?: RelationColorToken
  strokeColor?: string
  direction?: RelationDirection
  isDirected?: boolean
  showArrow?: boolean
  isSelfLoop?: boolean
  category: Relationship['category']
  type: Relationship['type']
  relationTypeId?: string
  certainty?: Relationship['certainty']
  tradition?: string
}

export interface VisibleLegendItem {
  key: string
  label: string
  category: Relationship['category']
  type: Relationship['type']
  relationTypeId?: string
  strokeColor: string
  lineStyle: RelationLineStyle
  svgDashArray: string
  showArrow: boolean
  count: number
}

type BuiltinRelationType = BuiltinParentRelation | BuiltinPartnerRelation

interface BuiltinPresentation {
  readonly label: string
  lineStyle: VisibleGraphEdge['lineStyle']
  relationLineStyle: RelationLineStyle
  strokeColor: string
}

const builtinRelationshipPresentation: Record<BuiltinRelationType, BuiltinPresentation> = {
  biological: { get label() { return t('亲生') }, lineStyle: 'solid', relationLineStyle: 'solid', strokeColor: '#506b57' },
  adoptive: { get label() { return t('收养') }, lineStyle: 'dashed', relationLineStyle: 'long_dashed', strokeColor: '#9b783d' },
  step: { get label() { return t('继亲') }, lineStyle: 'dotted', relationLineStyle: 'dotted', strokeColor: '#707870' },
  guardian: { get label() { return t('监护') }, lineStyle: 'dashed', relationLineStyle: 'short_dashed', strokeColor: '#526f86' },
  engaged: { get label() { return t('订婚') }, lineStyle: 'dotted', relationLineStyle: 'dotted', strokeColor: '#b47a50' },
  married: { get label() { return t('婚姻') }, lineStyle: 'solid', relationLineStyle: 'solid', strokeColor: '#a76548' },
  partner: { get label() { return t('事实伴侣') }, lineStyle: 'dashed', relationLineStyle: 'short_dashed', strokeColor: '#a76548' },
  separated: { get label() { return t('分居') }, lineStyle: 'dashed', relationLineStyle: 'long_dashed', strokeColor: '#9c625a' },
  divorced: { get label() { return t('离异') }, lineStyle: 'dotted', relationLineStyle: 'dotted', strokeColor: '#a04742' },
}

const BUILTIN_LEGEND_ORDER: readonly BuiltinRelationType[] = [
  'biological', 'adoptive', 'step', 'guardian',
  'married', 'partner', 'engaged', 'separated', 'divorced',
]

function resolveEdgePresentation(
  relationship: Relationship,
  relationTypeMap: ReadonlyMap<string, RelationType>,
): Omit<VisibleGraphEdge, 'id' | 'source' | 'target' | 'category' | 'type' | 'relationTypeId' | 'certainty' | 'tradition'> {
  const isSelfLoop = relationship.fromPersonId === relationship.toPersonId
  if (relationship.type === 'custom') {
    const relationType = relationship.relationTypeId
      ? relationTypeMap.get(relationship.relationTypeId)
      : undefined
    const lineMeta = relationType
      ? RELATION_LINE_STYLE_META[relationType.lineStyle]
      : RELATION_LINE_STYLE_META.short_dashed
    const colorMeta = relationType
      ? RELATION_COLOR_PALETTE[relationType.colorToken]
      : RELATION_COLOR_PALETTE.neutral
    const direction: RelationDirection = relationType?.direction
      ?? (relationship.category === 'partner' ? 'symmetric' : 'directed')
    const isDirected = direction === 'directed'
    return {
      label: relationType?.name ?? t('自定义关系'),
      lineStyle: lineMeta.cytoscapeStyle,
      relationLineStyle: lineMeta.style,
      dashPattern: lineMeta.cytoscapeDashPattern,
      colorToken: colorMeta.token,
      strokeColor: colorMeta.screenStroke,
      direction,
      isDirected,
      showArrow: (relationship.category === 'association' && isDirected) || (isSelfLoop && isDirected),
      isSelfLoop,
    }
  }
  const builtin = builtinRelationshipPresentation[relationship.type]
  const lineMeta = RELATION_LINE_STYLE_META[builtin.relationLineStyle]
  const isDirected = relationship.category === 'parent'
  return {
    label: builtin.label,
    lineStyle: builtin.lineStyle,
    relationLineStyle: builtin.relationLineStyle,
    dashPattern: lineMeta.cytoscapeDashPattern,
    strokeColor: builtin.strokeColor,
    direction: isDirected ? 'directed' : 'symmetric',
    isDirected,
    showArrow: isSelfLoop && isDirected,
    isSelfLoop,
  }
}

function matchesRelationFilter(
  relationship: Relationship,
  showAssociations: boolean,
  filterId: string,
  filterType: RelationType | undefined,
): boolean {
  if (relationship.category === 'association') {
    if (!showAssociations) return false
    if (!filterId) return true
    return relationship.relationTypeId === filterId
  }
  if (!filterId) return true
  if (filterType && filterType.topology === relationship.category && relationship.type === 'custom') {
    return relationship.relationTypeId === filterId
  }
  return true
}

export function buildVisibleGraph(state: PrototypeState, options: VisibleGraphOptions): VisibleGraph {
  const warningThreshold = Math.max(1, Math.floor(options.warningThreshold ?? 80))
  const center = state.people.find(({ id, deletedAt }) => id === options.centerPersonId && !deletedAt)
  if (!center) {
    return {
      status: 'missing-center',
      nodes: [],
      edges: [],
      thresholdExceeded: false,
      warningThreshold,
    }
  }
  const showAssociations = options.showAssociations !== false
  const filterId = options.associationTypeFilter?.trim() ?? ''
  const relationTypes = options.relationTypes ?? state.relationTypes ?? []
  const relationTypeMap = new Map(relationTypes.map((item) => [item.id, item]))
  const filterType = filterId ? relationTypeMap.get(filterId) : undefined

  const traversal = traverseFamilyGraph(state.people, state.relationships, {
    projectId: center.projectId,
    centerPersonId: options.centerPersonId,
    mode: options.mode,
    generationsUp: options.generationsUp,
    generationsDown: options.generationsDown,
    collapsedPersonIds: options.collapsedPersonIds,
    includeAssociations: showAssociations,
  })
  const placeNames = new Map(state.places.map(({ id, name }) => [id, name]))
  const nodeMap = new Map(traversal.nodes.map((entry) => [entry.personId, entry]))
  const relationshipMap = new Map(traversal.relationships.map((entry) => [entry.id, entry]))

  if (options.canvasLayout === 'network' && showAssociations) {
    const activePeople = new Map(
      state.people
        .filter((person) => person.projectId === center.projectId && !person.deletedAt)
        .map((person) => [person.id, person]),
    )
    const baseVisibleIds = new Set(nodeMap.keys())
    const maxNodes = traversal.limits.maxNodes
    for (const relationship of state.relationships) {
      if (relationship.projectId !== center.projectId || relationship.category !== 'association') continue
      if (filterId && relationship.relationTypeId !== filterId) continue
      const fromVisible = baseVisibleIds.has(relationship.fromPersonId)
      const toVisible = baseVisibleIds.has(relationship.toPersonId)
      if (!fromVisible && !toVisible) continue
      const neighborId = fromVisible ? relationship.toPersonId : relationship.fromPersonId
      if (!nodeMap.has(neighborId)) {
        const neighbor = activePeople.get(neighborId)
        if (!neighbor || nodeMap.size >= maxNodes) continue
        nodeMap.set(neighborId, { personId: neighborId, generation: 0, person: neighbor })
      }
    }
    for (const relationship of state.relationships) {
      if (relationship.projectId !== center.projectId) continue
      if (!nodeMap.has(relationship.fromPersonId) || !nodeMap.has(relationship.toPersonId)) continue
      if (relationship.category === 'association' && !matchesRelationFilter(relationship, showAssociations, filterId, filterType)) continue
      if (!relationshipMap.has(relationship.id) && relationshipMap.size < traversal.limits.maxEdges) {
        relationshipMap.set(relationship.id, relationship)
      }
    }
  }

  const nodes = [...nodeMap.values()]
    .map(({ personId: id, generation, person }): VisibleGraphNode => {
      return {
        id,
        generation,
        person,
        primaryName: getPrimaryName(person),
        birthLabel: person.birth?.display ?? '',
        deathLabel: person.death?.display ?? '',
        birthPlaceLabel: person.birthPlaceId ? placeNames.get(person.birthPlaceId) ?? '' : '',
        collapsed: options.collapsedPersonIds.has(id),
      }
    })
    .sort((left, right) => left.generation - right.generation
      || left.primaryName.localeCompare(right.primaryName, 'zh-CN')
      || left.id.localeCompare(right.id))

  const edges = [...relationshipMap.values()]
    .filter((relationship) => matchesRelationFilter(relationship, showAssociations, filterId, filterType))
    .map((relationship): VisibleGraphEdge => ({
      id: relationship.id,
      source: relationship.fromPersonId,
      target: relationship.toPersonId,
      category: relationship.category,
      type: relationship.type,
      ...(relationship.relationTypeId ? { relationTypeId: relationship.relationTypeId } : {}),
      ...(relationship.certainty ? { certainty: relationship.certainty } : {}),
      ...(relationship.tradition ? { tradition: relationship.tradition } : {}),
      ...resolveEdgePresentation(relationship, relationTypeMap),
    }))
    .sort((left, right) => left.id.localeCompare(right.id))

  return {
    status: 'ready',
    nodes,
    edges,
    thresholdExceeded: nodes.length > warningThreshold || traversal.truncated,
    warningThreshold,
    truncated: traversal.truncated,
    limits: {
      ...traversal.limits,
      returnedNodes: nodes.length,
      returnedEdges: edges.length,
    },
  }
}

export function buildVisibleGraphLegend(
  edges: readonly VisibleGraphEdge[],
  relationTypes: readonly RelationType[] = [],
): VisibleLegendItem[] {
  const relationTypeMap = new Map(relationTypes.map((item) => [item.id, item]))
  const items = new Map<string, VisibleLegendItem>()

  for (const edge of edges) {
    const key = edge.type === 'custom'
      ? `custom:${edge.relationTypeId ?? `${edge.category}:${edge.label}`}`
      : `builtin:${edge.type}`
    const existing = items.get(key)
    if (existing) {
      existing.count += 1
      if (edge.showArrow) existing.showArrow = true
      continue
    }
    if (edge.type === 'custom') {
      const relationType = edge.relationTypeId ? relationTypeMap.get(edge.relationTypeId) : undefined
      const styleKey = edge.relationLineStyle ?? relationType?.lineStyle ?? 'short_dashed'
      const lineMeta = RELATION_LINE_STYLE_META[styleKey]
      const strokeColor = edge.strokeColor
        ?? (relationType ? RELATION_COLOR_PALETTE[relationType.colorToken].screenStroke : RELATION_COLOR_PALETTE.neutral.screenStroke)
      const isDirected = edge.isDirected
        ?? (relationType ? relationType.direction === 'directed' : edge.category !== 'partner')
      items.set(key, {
        key,
        label: relationType?.name ?? edge.label,
        category: edge.category,
        type: 'custom',
        relationTypeId: edge.relationTypeId,
        strokeColor,
        lineStyle: styleKey,
        svgDashArray: lineMeta.svgDashArray,
        showArrow: Boolean(edge.showArrow ?? (edge.category === 'association' && isDirected)),
        count: 1,
      })
    } else {
      const builtin = builtinRelationshipPresentation[edge.type]
      const lineMeta = RELATION_LINE_STYLE_META[builtin.relationLineStyle]
      items.set(key, {
        key,
        label: builtin.label,
        category: edge.category,
        type: edge.type,
        strokeColor: edge.strokeColor ?? builtin.strokeColor,
        lineStyle: builtin.relationLineStyle,
        svgDashArray: lineMeta.svgDashArray,
        showArrow: Boolean(edge.showArrow),
        count: 1,
      })
    }
  }

  const categoryRank: Record<Relationship['category'], number> = {
    parent: 0,
    partner: 1,
    association: 2,
  }

  return [...items.values()].sort((left, right) => {
    const catDiff = categoryRank[left.category] - categoryRank[right.category]
    if (catDiff !== 0) return catDiff
    const leftCustom = left.type === 'custom'
    const rightCustom = right.type === 'custom'
    if (leftCustom !== rightCustom) return leftCustom ? 1 : -1
    if (!leftCustom && !rightCustom) {
      return BUILTIN_LEGEND_ORDER.indexOf(left.type as BuiltinRelationType)
        - BUILTIN_LEGEND_ORDER.indexOf(right.type as BuiltinRelationType)
    }
    const leftRt = left.relationTypeId ? relationTypeMap.get(left.relationTypeId) : undefined
    const rightRt = right.relationTypeId ? relationTypeMap.get(right.relationTypeId) : undefined
    if (leftRt && rightRt) return compareRelationTypes(leftRt, rightRt)
    return left.label.localeCompare(right.label, 'zh-CN') || left.key.localeCompare(right.key)
  })
}
