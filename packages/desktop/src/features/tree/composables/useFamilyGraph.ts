import { getLocale, t } from '../../../shared/i18n'
import type { Core, ElementDefinition, EventObject, EventObjectEdge, EventObjectNode, StylesheetStyle } from 'cytoscape'
import type {
  GraphAdapter,
  GraphAnnotations,
  GraphDensity,
  GraphNodeAnchor,
  GraphRuntime,
} from '../components/FamilyGraph.vue'
import type { CanvasLayoutMode, VisibleGraph, VisibleGraphEdge, VisibleGraphNode } from '../model/buildVisibleGraph'
import {
  buildFamilyAwarePositions,
  buildFamilyLayoutPlan,
  buildNetworkPositions,
  findBiologicalFamilies,
  type EdgeRoutePlan,
  type FamilyGraphPosition,
  type FamilyLayoutPlan,
  type GraphLayoutOptions,
} from '../model/graphLayout'
import { getPrimaryNameRecord, isPrimaryName, personNameTypeLabels } from '../../../shared/domain/personNames'
import {
  RELATION_COLOR_TOKENS,
  RELATION_LINE_STYLES,
  RELATION_LINE_STYLE_META,
} from '../../../shared/domain/relationTypes'
import {
  DEFAULT_PROJECT_DISPLAY_STYLE,
  GRAPH_THEMES,
  branchAccentColor,
  normalizeProjectDisplayStyle,
  personMonogram,
  resolveEdgeRouting,
  type GraphThemeDefinition,
} from '../../../shared/domain/displayStyle'
import type { GraphThemeId, ProjectDisplayStyle } from '../../../shared/domain/types'

export {
  buildFamilyAwarePositions,
  buildFamilyLayoutPlan,
  buildNetworkPositions,
  findBiologicalFamilies,
}
export type { EdgeRoutePlan, FamilyGraphPosition, FamilyLayoutPlan, GraphLayoutOptions }

export interface GraphCreateOptions {
  container: HTMLElement
  graph: VisibleGraph
  density: GraphDensity
  layoutMode?: CanvasLayoutMode
  displayStyle?: ProjectDisplayStyle
  hiddenRelationKeys?: ReadonlySet<string>
  highlightedRelationKey?: string
  selectedPersonId?: string
  onNodeClick(personId: string): void
  onNodeDoubleClick(personId: string): void
  onCanvasClick(): void
  onSelectedNodeAnchorChange(anchor: GraphNodeAnchor | undefined): void
  onZoomChange(zoomLevel: number): void
}

function truncateText(value: string, maxChars: number): string {
  const chars = Array.from(value.trim())
  if (chars.length <= maxChars) return chars.join('')
  return `${chars.slice(0, Math.max(1, maxChars - 1)).join('')}…`
}

function visualCharUnits(char: string): number {
  if (!char) return 0
  const code = char.codePointAt(0) ?? 0
  // Narrow ASCII letters, digits, spaces, and slashes take roughly 0.58 CJK em-widths.
  if (code >= 0x20 && code <= 0x7e) return 0.58
  return 1
}

function measureVisualUnits(text: string): number {
  let total = 0
  for (const char of Array.from(text)) {
    total += visualCharUnits(char)
  }
  return total
}

export function wrapCardText(text: string, maxUnits: number, maxLines = 2): string[] {
  const normalized = text.trim().replace(/\s+/g, ' ')
  if (!normalized) return []
  const chars = Array.from(normalized)
  const lines: string[] = []
  let start = 0

  while (start < chars.length && lines.length < maxLines) {
    while (start < chars.length && chars[start] === ' ') start += 1
    if (start >= chars.length) break

    let units = 0
    let end = start
    while (end < chars.length) {
      const nextUnits = visualCharUnits(chars[end]!)
      if (units + nextUnits > maxUnits && end > start) break
      units += nextUnits
      end += 1
    }

    if (end >= chars.length) {
      lines.push(chars.slice(start).join('').trimEnd())
      start = chars.length
      break
    }

    const isLastLine = lines.length === maxLines - 1
    if (isLastLine) {
      let cut = end
      while (cut > start + 1 && measureVisualUnits(chars.slice(start, cut).join('')) + 1 > maxUnits) {
        cut -= 1
      }
      lines.push(`${chars.slice(start, cut).join('').trimEnd()}…`)
      start = chars.length
      break
    }

    // Prefer natural break points (before opening brackets or after '/', '·', space) in the latter half of the line.
    let breakAt = end
    const minBreak = start + Math.max(2, Math.floor((end - start) * 0.45))
    for (let index = end; index >= minBreak; index -= 1) {
      const current = chars[index]
      const prev = chars[index - 1]
      if (current === '【' || current === '（' || current === '(' || current === '[') {
        breakAt = index
        break
      }
      if (prev === '/' || prev === '·' || prev === ' ') {
        breakAt = index
        break
      }
    }

    lines.push(chars.slice(start, breakAt).join('').trimEnd())
    start = breakAt
  }

  return lines
}

function compactDate(label: string | undefined): string {
  if (!label) return ''
  const year = label.match(/\d{4}/)?.[0]
  if (!year) return truncateText(label, 12)
  if (label.includes('以前')) return `<${year}`
  if (label.includes('以后')) return `${year}+`
  return `${label.includes('约') ? getLocale() === 'en' ? '~' : '约' : ''}${year}`
}

function nodeLabel(node: VisibleGraphNode, density: GraphDensity): string {
  const nameMaxUnits = density.avatars ? 10.5 : 15
  const metaMaxUnits = density.avatars ? 11 : 15.5
  const lines = wrapCardText(node.primaryName, nameMaxUnits, 2)
  if (!lines.length) lines.push(truncateText(node.primaryName, 16))
  if (density.names) {
    const priorities = ['courtesy', 'art', 'genealogy', 'former'] as const
    const secondaryNames = priorities.flatMap((type) => node.person.names
      .filter((name) => name.type === type && !isPrimaryName(node.person, name))
      .map((name) => `${personNameTypeLabels[name.type]} ${name.value}`))
      .slice(0, 2)
    if (secondaryNames.length) lines.push(...wrapCardText(secondaryNames.join(' · '), metaMaxUnits, 1))
  }
  const metaParts: string[] = []
  if (density.dates) {
    const lifespan = [compactDate(node.birthLabel), compactDate(node.deathLabel)].filter(Boolean).join('–')
    if (lifespan) metaParts.push(lifespan)
  }
  if (density.places && node.birthPlaceLabel) {
    metaParts.push(truncateText(node.birthPlaceLabel, 8))
  }
  if (metaParts.length) lines.push(...wrapCardText(metaParts.join(' · '), metaMaxUnits, 1))
  if (node.collapsed) lines.push(t('＋ 分支已收起'))
  return lines.join('\n')
}

function escapeXml(value: string): string {
  return value
    .replaceAll('&', '&amp;')
    .replaceAll('<', '&lt;')
    .replaceAll('>', '&gt;')
    .replaceAll('"', '&quot;')
    .replaceAll("'", '&apos;')
}

function buildMonogramAvatarUri(node: VisibleGraphNode, themeId: GraphThemeId): string {
  const theme = GRAPH_THEMES[themeId] ?? GRAPH_THEMES.atelier
  const primaryRecord = getPrimaryNameRecord(node.person)
  const surname = primaryRecord?.familyName?.trim() || undefined
  const monogram = personMonogram(node.primaryName)
  const accent = branchAccentColor(node.id, surname, themeId)
  const size = theme.card.avatarSize
  const half = size / 2
  const radius = half - 2
  const fontSize = Array.from(monogram).length > 1 ? Math.round(size * 0.34) : Math.round(size * 0.42)
  const isDark = theme.isDark

  const bgFill = theme.card.style === 'chip'
    ? accent
    : isDark
      ? theme.card.monogramBg
      : accent
  const strokeColor = theme.card.style === 'chip'
    ? 'rgba(255,255,255,0.28)'
    : isDark
      ? accent
      : 'rgba(255,255,255,0.38)'
  const textFill = theme.card.style === 'chip' || !isDark ? '#FFFFFF' : accent

  const svg = [
    `<svg xmlns="http://www.w3.org/2000/svg" width="${size}" height="${size}" viewBox="0 0 ${size} ${size}">`,
    `<circle cx="${half}" cy="${half}" r="${radius}" fill="${bgFill}" stroke="${strokeColor}" stroke-width="1.75"/>`,
    `<text x="${half}" y="${half}" text-anchor="middle" dominant-baseline="central" font-family="ui-sans-serif, system-ui, -apple-system, sans-serif" font-size="${fontSize}" font-weight="700" fill="${textFill}">${escapeXml(monogram)}</text>`,
    '</svg>',
  ].join('')
  return `data:image/svg+xml;utf8,${encodeURIComponent(svg)}`
}

export function relationLegendKey(
  edge: Pick<VisibleGraphEdge, 'type' | 'category' | 'label' | 'relationTypeId'>,
): string {
  return edge.type === 'custom'
    ? `custom:${edge.relationTypeId ?? `${edge.category}:${edge.label}`}`
    : `builtin:${edge.type}`
}

function resolvePersonAvatar(node: VisibleGraphNode, density: GraphDensity, themeId: GraphThemeId): string {
  if (!density.avatars) return ''
  if (node.person.avatarUrl?.trim()) return node.person.avatarUrl
  return buildMonogramAvatarUri(node, themeId)
}

function elements(
  graph: VisibleGraph,
  density: GraphDensity,
  layoutMode: CanvasLayoutMode = 'tree',
  displayStyle: ProjectDisplayStyle = DEFAULT_PROJECT_DISPLAY_STYLE,
): ElementDefinition[] {
  const normalized = normalizeProjectDisplayStyle(displayStyle)
  const families = layoutMode === 'network' ? [] : findBiologicalFamilies(graph)
  const joinedRelationshipIds = new Set(families.flatMap(({ relationshipIds }) => relationshipIds))

  return [
    ...graph.nodes.map((node): ElementDefinition => {
      const label = nodeLabel(node, density)
      const primaryRecord = getPrimaryNameRecord(node.person)
      const branchColor = branchAccentColor(node.id, primaryRecord?.familyName, normalized.theme)
      return {
        group: 'nodes',
        data: {
          id: node.id,
          label,
          generation: node.generation,
          status: node.person.status,
          sex: node.person.sex,
          avatar: resolvePersonAvatar(node, density, normalized.theme),
          hasAvatar: density.avatars ? 'yes' : 'no',
          branchColor,
          isDense: label.split('\n').length >= 3 ? 'yes' : 'no',
          isPerson: 'yes',
        },
      }
    }),
    ...families.map((family): ElementDefinition => ({
      group: 'nodes',
      data: {
        id: family.id,
        label: '',
        avatar: '',
        hasAvatar: 'no',
        junction: 'yes',
        isPerson: 'no',
        parentIds: family.parentIds,
        childIds: family.childIds,
      },
    })),
    ...graph.edges.filter(({ id }) => !joinedRelationshipIds.has(id)).map((edge): ElementDefinition => {
      const isBiologicalParent = edge.category === 'parent' && edge.type === 'biological'
      const fullLabel = density.relationships ? edge.label : ''
      const defaultLabel = isBiologicalParent ? '' : fullLabel
      return {
        group: 'edges',
        data: {
          id: edge.id,
          source: edge.source,
          target: edge.target,
          label: defaultLabel,
          fullLabel,
          category: edge.category,
          type: edge.type,
          lineStyle: edge.lineStyle,
          relationLineStyle: edge.relationLineStyle ?? '',
          colorToken: edge.colorToken ?? '',
          showArrow: edge.showArrow ? 'yes' : 'no',
          isSelfLoop: (edge.isSelfLoop || edge.source === edge.target) ? 'yes' : 'no',
          relationTypeId: edge.relationTypeId ?? '',
          legendKey: relationLegendKey(edge),
          routeCurve: 'default',
        },
      }
    }),
    ...families.flatMap((family): ElementDefinition[] => [
      ...family.parentIds.map((parentId): ElementDefinition => ({
        group: 'edges',
        data: {
          id: `${family.id}:parent:${parentId}`,
          source: parentId,
          target: family.id,
          label: '',
          fullLabel: '',
          category: 'parent',
          type: 'biological',
          lineStyle: 'solid',
          relationLineStyle: 'solid',
          colorToken: '',
          showArrow: 'no',
          isSelfLoop: 'no',
          familyId: family.id,
          familyRole: 'parent',
          relationshipIds: family.relationshipIds,
          legendKey: 'builtin:biological',
          routeCurve: 'default',
        },
      })),
      ...family.childIds.map((childId): ElementDefinition => ({
        group: 'edges',
        data: {
          id: `${family.id}:child:${childId}`,
          source: family.id,
          target: childId,
          label: '',
          fullLabel: density.relationships ? t('亲生') : '',
          category: 'parent',
          type: 'biological',
          lineStyle: 'solid',
          relationLineStyle: 'solid',
          colorToken: '',
          showArrow: 'no',
          isSelfLoop: 'no',
          familyId: family.id,
          familyRole: 'child',
          relationshipIds: family.relationshipIds,
          legendKey: 'builtin:biological',
          routeCurve: 'default',
        },
      })),
    ]),
  ]
}

export const buildCytoscapeElements = elements

function projectWaypointsToChord(
  p1: FamilyGraphPosition,
  p2: FamilyGraphPosition,
  waypoints: readonly FamilyGraphPosition[],
): { weights: number[]; distances: number[] } {
  const dx = p2.x - p1.x
  const dy = p2.y - p1.y
  const lenSq = dx * dx + dy * dy
  if (lenSq < 1e-4) {
    return {
      weights: waypoints.map((_, idx) => (idx + 1) / (waypoints.length + 1)),
      distances: waypoints.map(() => 0),
    }
  }
  const len = Math.sqrt(lenSq)
  // Matches Cytoscape's vectorNormInverse = { x: -dy / len, y: dx / len }
  const nx = -dy / len
  const ny = dx / len
  const weights: number[] = []
  const distances: number[] = []
  for (const pt of waypoints) {
    const vx = pt.x - p1.x
    const vy = pt.y - p1.y
    weights.push((vx * dx + vy * dy) / lenSq)
    distances.push(vx * nx + vy * ny)
  }
  return { weights, distances }
}

function clamp(value: number, min: number, max: number): number {
  return Math.max(min, Math.min(max, value))
}

function getEndpointPosition(
  nodePos: FamilyGraphPosition,
  isJunction: boolean,
  cardWidth: number,
  cardHeight: number,
  endpoint: string,
): FamilyGraphPosition {
  if (isJunction || endpoint === '0 0' || endpoint === 'outside-to-node') return nodePos
  if (endpoint === '0 50%') return { x: nodePos.x, y: nodePos.y + cardHeight / 2 }
  if (endpoint === '0 -50%') return { x: nodePos.x, y: nodePos.y - cardHeight / 2 }
  if (endpoint === '50% 0') return { x: nodePos.x + cardWidth / 2, y: nodePos.y }
  if (endpoint === '-50% 0') return { x: nodePos.x - cardWidth / 2, y: nodePos.y }
  return nodePos
}

function applyEdgeRoutingAttributes(
  cy: Core,
  plan: FamilyLayoutPlan | undefined,
  layoutMode: CanvasLayoutMode,
  displayStyle: ProjectDisplayStyle,
  themeDef: GraphThemeDefinition,
) {
  const normalized = normalizeProjectDisplayStyle(displayStyle)
  const resolvedRouting = resolveEdgeRouting(normalized.theme, normalized.edgeRouting)
  const cardWidth = themeDef.card.width
  const cardHeight = themeDef.card.height

  cy.edges().forEach((edge) => {
    if (edge.data('isSelfLoop') === 'yes' || edge.source().id() === edge.target().id()) {
      edge.data('routeCurve', 'loop')
      return
    }

    if (layoutMode === 'network' || !plan) {
      edge.data('sourceEndpoint', 'outside-to-node')
      edge.data('targetEndpoint', 'outside-to-node')
      if (resolvedRouting === 'orthogonal') {
        edge.data('routeCurve', 'round-taxi-auto')
      } else {
        edge.data('routeCurve', 'network-bezier')
      }
      return
    }

    const route = plan.edgeRoutes.get(edge.id())
    const srcNode = edge.source()
    const tgtNode = edge.target()
    const srcPos = srcNode.position()
    const tgtPos = tgtNode.position()
    const srcIsJunction = srcNode.data('junction') === 'yes'
    const tgtIsJunction = tgtNode.data('junction') === 'yes'

    if (!route) {
      edge.data('routeCurve', 'default')
      return
    }

    if (route.kind === 'adjacent-partner') {
      const leftToRight = srcPos.x <= tgtPos.x
      const sourceEndpoint = leftToRight ? '50% 0' : '-50% 0'
      const targetEndpoint = leftToRight ? '-50% 0' : '50% 0'
      edge.data('sourceEndpoint', sourceEndpoint)
      edge.data('targetEndpoint', targetEndpoint)
      const offset = route.arcOffset ?? 0
      if (Math.abs(offset) < 1e-2) {
        edge.data('routeCurve', 'straight')
      } else {
        edge.data('controlWeights', [0.5])
        edge.data('controlDistances', [offset])
        edge.data('routeCurve', 'unbundled-bezier')
      }
      return
    }

    if (route.kind === 'parent-to-junction') {
      const sourceEndpoint = '0 50%'
      const targetEndpoint = '0 0'
      edge.data('sourceEndpoint', sourceEndpoint)
      edge.data('targetEndpoint', targetEndpoint)
      const p1 = getEndpointPosition(srcPos, srcIsJunction, cardWidth, cardHeight, sourceEndpoint)
      const p2 = getEndpointPosition(tgtPos, tgtIsJunction, cardWidth, cardHeight, targetEndpoint)

      if (Math.abs(p1.x - p2.x) < 2) {
        edge.data('routeCurve', 'straight')
        return
      }

      if (resolvedRouting === 'orthogonal') {
        const corner: FamilyGraphPosition = { x: p1.x, y: p2.y }
        const { weights, distances } = projectWaypointsToChord(srcPos, tgtPos, [corner])
        edge.data('segmentWeights', weights)
        edge.data('segmentDistances', distances)
        edge.data('routeCurve', 'round-segments')
      } else {
        // Gentle downward bow into couple knot
        const q: FamilyGraphPosition = { x: (p1.x + p2.x) / 2, y: p2.y }
        const { weights, distances } = projectWaypointsToChord(srcPos, tgtPos, [q])
        edge.data('controlWeights', weights)
        edge.data('controlDistances', distances)
        edge.data('routeCurve', 'unbundled-bezier')
      }
      return
    }

    if (route.kind === 'junction-to-child' || route.kind === 'single-parent-child') {
      const sourceEndpoint = srcIsJunction ? '0 0' : '0 50%'
      const targetEndpoint = '0 -50%'
      edge.data('sourceEndpoint', sourceEndpoint)
      edge.data('targetEndpoint', targetEndpoint)
      const p1 = getEndpointPosition(srcPos, srcIsJunction, cardWidth, cardHeight, sourceEndpoint)
      const p2 = getEndpointPosition(tgtPos, tgtIsJunction, cardWidth, cardHeight, targetEndpoint)

      if (Math.abs(p1.x - p2.x) < 2) {
        edge.data('routeCurve', 'straight')
        return
      }

      if (resolvedRouting === 'orthogonal') {
        const busY = route.busY ?? (p1.y + p2.y) / 2
        const waypoints: FamilyGraphPosition[] = [
          { x: p1.x, y: busY },
          { x: p2.x, y: busY },
        ]
        const { weights, distances } = projectWaypointsToChord(srcPos, tgtPos, waypoints)
        edge.data('segmentWeights', weights)
        edge.data('segmentDistances', distances)
        edge.data('routeCurve', 'round-segments')
      } else {
        // Vertical-port cubic S-curve
        const dy = p2.y - p1.y
        const tCurve = clamp(0.5 + route.laneOffset * 0.0025, 0.36, 0.64)
        const q1: FamilyGraphPosition = { x: p1.x, y: p1.y + tCurve * dy }
        const q2: FamilyGraphPosition = { x: p2.x, y: p2.y - tCurve * dy }
        const { weights, distances } = projectWaypointsToChord(srcPos, tgtPos, [q1, q2])
        edge.data('controlWeights', weights)
        edge.data('controlDistances', distances)
        edge.data('routeCurve', 'unbundled-bezier')
      }
      return
    }

    if (route.kind === 'non-adjacent-partner') {
      const sourceEndpoint = '0 -50%'
      const targetEndpoint = '0 -50%'
      edge.data('sourceEndpoint', sourceEndpoint)
      edge.data('targetEndpoint', targetEndpoint)
      const p1 = getEndpointPosition(srcPos, srcIsJunction, cardWidth, cardHeight, sourceEndpoint)
      const p2 = getEndpointPosition(tgtPos, tgtIsJunction, cardWidth, cardHeight, targetEndpoint)

      if (resolvedRouting === 'orthogonal' && route.waypoints.length >= 4) {
        const inner = route.waypoints.slice(1, -1)
        const { weights, distances } = projectWaypointsToChord(srcPos, tgtPos, inner)
        edge.data('segmentWeights', weights)
        edge.data('segmentDistances', distances)
        edge.data('routeCurve', 'round-segments')
      } else {
        const arcY = Math.min(p1.y, p2.y) + (route.arcOffset ?? -46)
        const q1: FamilyGraphPosition = { x: p1.x + (p2.x - p1.x) * 0.22, y: arcY }
        const q2: FamilyGraphPosition = { x: p1.x + (p2.x - p1.x) * 0.78, y: arcY }
        const { weights, distances } = projectWaypointsToChord(srcPos, tgtPos, [q1, q2])
        edge.data('controlWeights', weights)
        edge.data('controlDistances', distances)
        edge.data('routeCurve', 'unbundled-bezier')
      }
      return
    }

    if (route.kind === 'cross-generation') {
      const goingDown = tgtPos.y >= srcPos.y
      const sourceEndpoint = srcIsJunction ? '0 0' : (goingDown ? '0 50%' : '0 -50%')
      const targetEndpoint = goingDown ? '0 -50%' : '0 50%'
      edge.data('sourceEndpoint', sourceEndpoint)
      edge.data('targetEndpoint', targetEndpoint)
      const p1 = getEndpointPosition(srcPos, srcIsJunction, cardWidth, cardHeight, sourceEndpoint)
      const p2 = getEndpointPosition(tgtPos, tgtIsJunction, cardWidth, cardHeight, targetEndpoint)

      if (resolvedRouting === 'orthogonal' && route.waypoints.length >= 4) {
        const inner = route.waypoints.slice(1, -1)
        const { weights, distances } = projectWaypointsToChord(srcPos, tgtPos, inner)
        edge.data('segmentWeights', weights)
        edge.data('segmentDistances', distances)
        edge.data('routeCurve', 'round-segments')
      } else {
        const midX = (p1.x + p2.x) / 2 + (route.arcOffset ?? 80)
        const q1: FamilyGraphPosition = { x: midX, y: p1.y + (p2.y - p1.y) * 0.25 }
        const q2: FamilyGraphPosition = { x: midX, y: p1.y + (p2.y - p1.y) * 0.75 }
        const { weights, distances } = projectWaypointsToChord(srcPos, tgtPos, [q1, q2])
        edge.data('controlWeights', weights)
        edge.data('controlDistances', distances)
        edge.data('routeCurve', 'unbundled-bezier')
      }
      return
    }

    // Association edges
    edge.data('sourceEndpoint', 'outside-to-node')
    edge.data('targetEndpoint', 'outside-to-node')
    const offset = route.arcOffset ?? 0
    if (Math.abs(offset) >= 1) {
      edge.data('controlWeights', [0.32, 0.68])
      edge.data('controlDistances', [offset, offset])
      edge.data('routeCurve', 'unbundled-bezier')
    } else if (resolvedRouting === 'orthogonal') {
      edge.data('routeCurve', 'round-taxi-auto')
    } else {
      edge.data('controlWeights', [0.5])
      edge.data('controlDistances', [16])
      edge.data('routeCurve', 'unbundled-bezier')
    }
  })
}

export function buildFamilyGraphStylesheet(
  displayStyle: ProjectDisplayStyle = DEFAULT_PROJECT_DISPLAY_STYLE,
): StylesheetStyle[] {
  const normalized = normalizeProjectDisplayStyle(displayStyle)
  const theme = GRAPH_THEMES[normalized.theme] ?? GRAPH_THEMES.atelier
  const resolvedRouting = resolveEdgeRouting(normalized.theme, normalized.edgeRouting)
  const { card, edge: edgePalette, customColorMap } = theme
  const avatarLeft = 14
  const avatarGap = 12
  const rightPad = 14
  const textMaxWidthWithAvatar = Math.max(100, card.width - avatarLeft - card.avatarSize - avatarGap - rightPad)
  const textMaxWidthNoAvatar = Math.max(120, card.width - 28)
  const textMarginWithAvatar = Math.round((avatarLeft + card.avatarSize + avatarGap - rightPad) / 2)

  const customLineStyleRules: StylesheetStyle[] = RELATION_LINE_STYLES.map((styleKey) => {
    const meta = RELATION_LINE_STYLE_META[styleKey]
    const style: Record<string, unknown> = {
      'line-style': meta.cytoscapeStyle,
    }
    if (meta.cytoscapeStyle === 'dashed' && meta.cytoscapeDashPattern.length > 0) {
      style['line-dash-pattern'] = [...meta.cytoscapeDashPattern]
    }
    return {
      selector: `edge[type = "custom"][relationLineStyle = "${styleKey}"]`,
      style,
    } as StylesheetStyle
  })

  const customColorTokenRules: StylesheetStyle[] = RELATION_COLOR_TOKENS.map((token) => {
    const palette = customColorMap[token]
    return {
      selector: `edge[type = "custom"][colorToken = "${token}"]`,
      style: {
        'line-color': palette.stroke,
        'target-arrow-color': palette.stroke,
        color: palette.text,
      },
    } as StylesheetStyle
  })

  const defaultEdgeCurve = resolvedRouting === 'orthogonal' ? 'round-taxi' : 'bezier'
  const junctionWidth = card.style === 'archival' ? 14 : 10
  const junctionHeight = card.style === 'archival' ? 10 : 10
  const junctionShape = card.style === 'archival' ? 'round-rectangle' : 'ellipse'
  const junctionBg = card.style === 'archival' ? card.coupleCapsuleBg : edgePalette.junctionFill
  const junctionBorder = card.style === 'archival' ? card.coupleCapsuleBorder : edgePalette.junctionBorder

  return [
    {
      selector: 'node',
      style: {
        width: card.width,
        height: card.height,
        shape: 'round-rectangle',
        'background-color': card.background,
        'border-width': card.borderWidth,
        'border-color': card.border,
        color: card.text,
        label: 'data(label)',
        'font-family': 'ui-sans-serif, system-ui, -apple-system, sans-serif',
        'font-size': 11,
        'font-weight': 600,
        'line-height': 1.32,
        'text-wrap': 'wrap',
        'text-max-width': `${textMaxWidthNoAvatar}px`,
        'text-valign': 'center',
        'text-halign': 'center',
        'text-justification': 'center',
        'overlay-opacity': 0,
        'transition-property': 'border-color, border-width, background-color, opacity',
        'transition-duration': 150,
      },
    },
    {
      selector: 'node[isPerson = "yes"]',
      style: {
        'background-image': 'data(avatar)',
        'background-fit': 'none',
        'background-width': `${card.avatarSize}px`,
        'background-height': `${card.avatarSize}px`,
        'background-position-x': `${avatarLeft}px`,
        'background-position-y': '50%',
        'background-repeat': 'no-repeat',
      },
    },
    {
      selector: 'node[isPerson = "yes"][hasAvatar = "yes"]',
      style: {
        'text-justification': 'left',
        'text-max-width': `${textMaxWidthWithAvatar}px`,
        'text-margin-x': textMarginWithAvatar,
      },
    },
    {
      selector: 'node[isPerson = "yes"][hasAvatar = "no"]',
      style: {
        'background-image': 'none',
        'text-justification': 'center',
        'text-max-width': `${textMaxWidthNoAvatar}px`,
        'text-margin-x': 0,
      },
    },
    ...(card.style === 'chip'
      ? [{
          selector: 'node[isPerson = "yes"][status != "deceased"]',
          style: {
            'border-color': 'data(branchColor)',
            'border-width': 1.5,
          },
        } as StylesheetStyle]
      : []),
    {
      selector: 'node[isPerson = "yes"][status = "deceased"]',
      style: {
        'background-color': card.deceasedBackground,
        'border-color': card.deceasedBorder,
      },
    },
    {
      selector: 'node[isDense = "yes"]',
      style: {
        height: card.height + 12,
      },
    },
    {
      selector: 'node.has-kinship',
      style: {
        height: card.height + 12,
        opacity: 1,
      },
    },
    {
      selector: 'node:selected',
      style: {
        'border-color': card.selectedBorder,
        'border-width': 2.5,
        'background-color': card.selectedBackground,
      },
    },
    {
      selector: 'edge',
      style: {
        width: 2,
        'line-color': edgePalette.biological,
        'target-arrow-color': edgePalette.biological,
        'target-arrow-shape': 'none',
        'arrow-scale': 0.9,
        'curve-style': defaultEdgeCurve,
        'control-point-step-size': 44,
        'taxi-direction': 'downward',
        'taxi-radius': 10,
        'line-style': 'solid',
        label: 'data(label)',
        color: edgePalette.labelText,
        'font-family': 'ui-sans-serif, system-ui, -apple-system, sans-serif',
        'font-size': 9.5,
        'font-weight': 500,
        'text-background-color': edgePalette.labelBg,
        'text-background-opacity': 0.96,
        'text-background-shape': 'roundrectangle',
        'text-background-padding': '3px',
        'text-border-width': 1,
        'text-border-color': edgePalette.labelBorder,
        'text-border-opacity': 0.9,
        'text-rotation': 'none',
        'overlay-opacity': 0,
        'transition-property': 'line-color, opacity, width',
        'transition-duration': 140,
      },
    },
    {
      selector: 'edge[routeCurve = "straight"]',
      style: {
        'curve-style': 'straight',
        'source-endpoint': 'data(sourceEndpoint)',
        'target-endpoint': 'data(targetEndpoint)',
      },
    },
    {
      selector: 'edge[routeCurve = "round-segments"]',
      style: {
        'curve-style': 'round-segments',
        'segment-weights': 'data(segmentWeights)',
        'segment-distances': 'data(segmentDistances)',
        'segment-radii': [10],
        'edge-distances': 'node-position',
        'source-endpoint': 'data(sourceEndpoint)',
        'target-endpoint': 'data(targetEndpoint)',
      } as StylesheetStyle['style'],
    },
    {
      selector: 'edge[routeCurve = "round-taxi-auto"]',
      style: {
        'curve-style': 'round-taxi',
        'taxi-direction': 'auto',
        'taxi-turn': '50%',
        'taxi-radius': 10,
        'edge-distances': 'node-position',
      },
    },
    {
      selector: 'edge[routeCurve = "unbundled-bezier"]',
      style: {
        'curve-style': 'unbundled-bezier',
        'control-point-weights': 'data(controlWeights)',
        'control-point-distances': 'data(controlDistances)',
        'edge-distances': 'node-position',
        'source-endpoint': 'data(sourceEndpoint)',
        'target-endpoint': 'data(targetEndpoint)',
      } as StylesheetStyle['style'],
    },
    {
      selector: 'edge[routeCurve = "network-bezier"]',
      style: {
        'curve-style': 'bezier',
        'control-point-step-size': 40,
      },
    },
    {
      selector: 'edge[category = "partner"]',
      style: {
        'line-color': edgePalette.married,
        'target-arrow-color': edgePalette.married,
      },
    },
    {
      selector: 'edge[category = "association"]',
      style: {
        width: 2,
        'z-index': 4,
      },
    },
    { selector: 'edge[type = "biological"]', style: { 'line-color': edgePalette.biological, 'target-arrow-color': edgePalette.biological, 'line-style': 'solid', width: 2 } },
    { selector: 'edge[type = "adoptive"]', style: { 'line-color': edgePalette.adoptive, 'target-arrow-color': edgePalette.adoptive, 'line-style': 'dashed', 'line-dash-pattern': [7, 3], width: 2 } },
    { selector: 'edge[type = "step"]', style: { 'line-color': edgePalette.step, 'target-arrow-color': edgePalette.step, 'line-style': 'dotted', width: 2 } },
    { selector: 'edge[type = "guardian"]', style: { 'line-color': edgePalette.guardian, 'target-arrow-color': edgePalette.guardian, 'line-style': 'dashed', 'line-dash-pattern': [3, 3], width: 2.5 } },
    { selector: 'edge[type = "engaged"]', style: { 'line-color': edgePalette.engaged, 'target-arrow-color': edgePalette.engaged, 'line-style': 'dotted', width: 2 } },
    { selector: 'edge[type = "married"]', style: { 'line-color': edgePalette.married, 'target-arrow-color': edgePalette.married, 'line-style': 'solid', width: 2.5 } },
    { selector: 'edge[type = "partner"]', style: { 'line-color': edgePalette.partner, 'target-arrow-color': edgePalette.partner, 'line-style': 'dashed', 'line-dash-pattern': [4, 3], width: 2 } },
    { selector: 'edge[type = "separated"]', style: { 'line-color': edgePalette.separated, 'target-arrow-color': edgePalette.separated, 'line-style': 'dashed', 'line-dash-pattern': [7, 3], width: 2.5 } },
    { selector: 'edge[type = "divorced"]', style: { 'line-color': edgePalette.divorced, 'target-arrow-color': edgePalette.divorced, 'line-style': 'dotted', width: 2.5 } },
    ...customLineStyleRules,
    ...customColorTokenRules,
    {
      selector: 'edge[showArrow = "yes"]',
      style: {
        'target-arrow-shape': 'triangle',
        'arrow-scale': 1,
      },
    },
    {
      selector: 'edge:loop',
      style: {
        'curve-style': 'bezier',
        'loop-direction': '-45deg',
        'loop-sweep': '55deg',
        'control-point-step-size': 42,
        'source-endpoint': 'outside-to-node',
        'target-endpoint': 'outside-to-node',
      },
    },
    { selector: 'edge.is-muted', style: { opacity: edgePalette.dimmedOpacity } },
    { selector: 'edge.is-legend-dimmed', style: { opacity: edgePalette.dimmedOpacity * 0.7 } },
    { selector: 'edge.is-legend-hidden', style: { display: 'none' } },
    {
      selector: 'edge.is-legend-highlighted',
      style: {
        opacity: 1,
        width: 3.2,
        label: 'data(fullLabel)',
        'z-index': 11,
      },
    },
    {
      selector: 'edge.is-hovered',
      style: {
        opacity: 1,
        width: 3.2,
        label: 'data(fullLabel)',
        'z-index': 12,
      },
    },
    {
      selector: 'edge.is-focused',
      style: {
        opacity: 1,
        width: 3.5,
        label: 'data(fullLabel)',
        'z-index': 12,
      },
    },
    { selector: 'node.is-muted', style: { opacity: 0.44 } },
    {
      selector: 'node.is-related',
      style: {
        'border-color': card.accent,
        'border-width': 2,
      },
    },
    {
      selector: 'node.is-hover-neighbor',
      style: {
        'border-color': card.hoverBorder,
        'border-width': 2,
      },
    },
    {
      selector: 'node.is-hovered',
      style: {
        'border-color': card.hoverBorder,
        'border-width': 2.5,
        opacity: 1,
        'z-index': 11,
      },
    },
    {
      selector: 'node.is-focused',
      style: {
        'border-color': card.selectedBorder,
        'border-width': 3,
        'background-color': card.selectedBackground,
        opacity: 1,
        'z-index': 13,
      },
    },
    {
      selector: 'node.is-search-match',
      style: {
        'border-color': card.searchBorder,
        'border-width': 3,
        'background-color': card.searchBackground,
        opacity: 1,
        'z-index': 14,
      },
    },
    {
      selector: 'node[junction = "yes"]',
      style: {
        width: junctionWidth,
        height: junctionHeight,
        shape: junctionShape,
        'background-color': junctionBg,
        'background-image': 'none',
        'border-width': 1.75,
        'border-color': junctionBorder,
        label: '',
        'z-index': 8,
      },
    },
    { selector: 'node[junction = "yes"].is-legend-hidden', style: { display: 'none' } },
  ]
}

export const familyGraphStylesheet: StylesheetStyle[] = buildFamilyGraphStylesheet(DEFAULT_PROJECT_DISPLAY_STYLE)

export function applyGraphAnnotations(cy: Core, graph: VisibleGraph, density: GraphDensity, annotations: GraphAnnotations) {
  cy.batch(() => {
    for (const node of graph.nodes) {
      const element = cy.getElementById(node.id)
      const kinship = annotations.kinships.get(node.id)?.label ?? (annotations.kinships.size ? t('未找到关系路径') : '')
      const shortLabel = kinship.length > 10 ? `${kinship.slice(0, 9)}…` : kinship
      const combinedLabel = [nodeLabel(node, density), shortLabel].filter(Boolean).join('\n')
      element.data('label', combinedLabel)
      element.data('isDense', combinedLabel.split('\n').length >= 3 ? 'yes' : 'no')
      element.data('kinship', kinship)
      element.toggleClass('is-search-match', annotations.searchPersonIds.has(node.id))
      element.toggleClass('has-kinship', Boolean(kinship))
    }
  })
}

export function createNodeTapController(callbacks: {
  onClick(personId: string): void
  onDoubleClick(personId: string): void
}) {
  const timers = new Map<string, ReturnType<typeof setTimeout>>()
  let destroyed = false
  return {
    tap(personId: string) {
      if (destroyed) return
      const pending = timers.get(personId)
      if (pending) {
        clearTimeout(pending)
        timers.delete(personId)
        callbacks.onDoubleClick(personId)
        return
      }
      const timer = setTimeout(() => {
        timers.delete(personId)
        if (!destroyed) callbacks.onClick(personId)
      }, 220)
      timers.set(personId, timer)
    },
    destroy() {
      destroyed = true
      for (const timer of timers.values()) clearTimeout(timer)
      timers.clear()
    },
  }
}

function runLayout(
  cy: Core,
  graph: VisibleGraph,
  layoutMode: CanvasLayoutMode = 'tree',
  displayStyle: ProjectDisplayStyle = DEFAULT_PROJECT_DISPLAY_STYLE,
  fitViewport = true,
) {
  const normalized = normalizeProjectDisplayStyle(displayStyle)
  const themeDef = GRAPH_THEMES[normalized.theme] ?? GRAPH_THEMES.atelier
  const plan = layoutMode === 'network'
    ? undefined
    : buildFamilyLayoutPlan(graph, {
      cardWidth: themeDef.card.width,
      cardHeight: themeDef.card.height,
    })
  const positions = plan ? plan.positions : buildNetworkPositions(graph)

  cy.batch(() => {
    cy.nodes().forEach((node) => {
      if (node.data('junction') !== 'yes') {
        node.position(positions.get(node.id()) ?? { x: 0, y: 0 })
      }
    })
    cy.nodes('[junction = "yes"]').forEach((junction) => {
      const planned = plan?.junctionPositions.get(junction.id())
      if (planned) {
        junction.position(planned)
        return
      }
      const parentIds = junction.data('parentIds') as string[]
      const childIds = junction.data('childIds') as string[]
      const parentPositions = parentIds.map((id) => cy.getElementById(id).position())
      const childPositions = childIds.map((id) => cy.getElementById(id).position())
      const average = (values: number[]) => values.reduce((total, value) => total + value, 0) / values.length
      junction.position({
        x: average(parentPositions.map(({ x }) => x)),
        y: (average(parentPositions.map(({ y }) => y)) + Math.min(...childPositions.map(({ y }) => y))) / 2,
      })
    })
    applyEdgeRoutingAttributes(cy, plan, layoutMode, normalized, themeDef)
  })

  if (fitViewport) {
    cy.layout({
      name: 'preset',
      fit: true,
      padding: 58,
      animate: false,
    } as never).run()
  }
}

function collectConnectedContext(personNode: ReturnType<Core['nodes']>[number]) {
  const personId = personNode.id()
  const edgeIds = new Set<string>()
  const relatedIds = new Set<string>()

  const includeEdge = (edge: ReturnType<Core['edges']>[number]) => {
    edgeIds.add(edge.id())
    for (const node of [edge.source(), edge.target()]) {
      if (node.data('isPerson') === 'yes') relatedIds.add(node.id())
    }
  }

  personNode.connectedEdges().forEach((edge) => {
    includeEdge(edge)
    const junction = edge.source().data('junction') === 'yes'
      ? edge.source()
      : edge.target().data('junction') === 'yes'
        ? edge.target()
        : undefined
    if (!junction) return
    const selectedRole = edge.data('familyRole') as 'parent' | 'child'
    junction.connectedEdges().forEach((familyEdge) => {
      if (selectedRole === 'child' && familyEdge.data('familyRole') === 'child') return
      includeEdge(familyEdge)
    })
  })
  relatedIds.delete(personId)
  return { edgeIds, relatedIds }
}

function applyRelationshipFocus(cy: Core, personId: string) {
  cy.elements().removeClass('is-focused is-related is-muted')
  const selected = cy.getElementById(personId)
  if (!personId || selected.empty()) return
  const { edgeIds: focusedEdgeIds, relatedIds } = collectConnectedContext(selected)
  cy.edges().forEach((edge) => {
    edge.addClass(focusedEdgeIds.has(edge.id()) ? 'is-focused' : 'is-muted')
  })
  cy.nodes().forEach((node) => {
    if (node.id() === personId) node.addClass('is-focused')
    else if (relatedIds.has(node.id())) node.addClass('is-related')
    else node.addClass('is-muted')
  })
}

function clearHoverHighlight(cy: Core) {
  cy.elements().removeClass('is-hovered is-hover-neighbor')
}

function applyLegendFilterToCy(
  cy: Core,
  hiddenKeys: ReadonlySet<string>,
  highlightedKey: string,
) {
  cy.batch(() => {
    cy.edges().forEach((edge) => {
      const key = String(edge.data('legendKey') ?? '')
      const isHidden = key !== '' && hiddenKeys.has(key)
      edge.toggleClass('is-legend-hidden', isHidden)
      if (!isHidden && highlightedKey) {
        edge.toggleClass('is-legend-highlighted', key === highlightedKey)
        edge.toggleClass('is-legend-dimmed', key !== highlightedKey)
      } else {
        edge.removeClass('is-legend-highlighted is-legend-dimmed')
      }
    })
    cy.nodes('[junction = "yes"]').forEach((junction) => {
      const edges = junction.connectedEdges()
      const allHidden = edges.length > 0 && edges.filter('.is-legend-hidden').length === edges.length
      junction.toggleClass('is-legend-hidden', allHidden)
    })
  })
}

async function createRuntime(options: GraphCreateOptions): Promise<GraphRuntime> {
  const [{ default: cytoscape }, { default: registerElk }] = await Promise.all([
    import('cytoscape'),
    // The adapter lazily imports its pinned elkjs/lib/elk.bundled.js peer.
    import('cytoscape-elk'),
  ])
  cytoscape.use(registerElk)
  let currentLayoutMode: CanvasLayoutMode = options.layoutMode ?? 'tree'
  let currentDisplayStyle: Required<ProjectDisplayStyle> = normalizeProjectDisplayStyle(options.displayStyle)
  let currentHiddenKeys: ReadonlySet<string> = new Set(options.hiddenRelationKeys ?? [])
  let currentHighlightedKey = options.highlightedRelationKey ?? ''

  const cy = cytoscape({
    container: options.container,
    elements: elements(options.graph, options.density, currentLayoutMode, currentDisplayStyle),
    style: buildFamilyGraphStylesheet(currentDisplayStyle),
    minZoom: 0.2,
    maxZoom: 2.5,
    userZoomingEnabled: true,
    userPanningEnabled: true,
    boxSelectionEnabled: false,
  })
  let currentGraph = options.graph
  let currentDensity = options.density
  let annotations: GraphAnnotations = { searchPersonIds: new Set(), kinships: new Map() }
  let selectedPersonId = options.selectedPersonId ?? ''

  const notifySelectedNodeAnchor = () => {
    if (!selectedPersonId) {
      options.onSelectedNodeAnchorChange(undefined)
      return
    }
    const selected = cy.getElementById(selectedPersonId)
    if (selected.empty()) {
      options.onSelectedNodeAnchorChange(undefined)
      return
    }
    const bounds = selected.renderedBoundingBox()
    options.onSelectedNodeAnchorChange({
      personId: selectedPersonId,
      x1: bounds.x1,
      x2: bounds.x2,
      y1: bounds.y1,
      y2: bounds.y2,
      canvasWidth: cy.width(),
      canvasHeight: cy.height(),
    })
  }
  const focusPerson = (personId: string) => {
    selectedPersonId = personId
    applyRelationshipFocus(cy, selectedPersonId)
    notifySelectedNodeAnchor()
  }
  const rebuild = () => {
    cy.elements().remove()
    cy.add(elements(currentGraph, currentDensity, currentLayoutMode, currentDisplayStyle))
    runLayout(cy, currentGraph, currentLayoutMode, currentDisplayStyle, true)
    applyRelationshipFocus(cy, selectedPersonId)
    applyGraphAnnotations(cy, currentGraph, currentDensity, annotations)
    applyLegendFilterToCy(cy, currentHiddenKeys, currentHighlightedKey)
    notifySelectedNodeAnchor()
  }
  const taps = createNodeTapController({
    onClick(personId) {
      focusPerson(personId)
      options.onNodeClick(personId)
    },
    onDoubleClick: options.onNodeDoubleClick,
  })
  const onTap = (event: EventObjectNode) => {
    taps.tap(event.target.id())
  }
  const onCanvasTap = (event: EventObject) => {
    if (event.target === cy) options.onCanvasClick()
  }
  const onZoom = () => {
    options.onZoomChange(cy.zoom())
    notifySelectedNodeAnchor()
  }
  const onViewportChange = () => notifySelectedNodeAnchor()
  const onNodeMouseOver = (event: EventObjectNode) => {
    clearHoverHighlight(cy)
    const target = event.target
    const { edgeIds, relatedIds } = collectConnectedContext(target)
    cy.batch(() => {
      target.addClass('is-hovered')
      cy.edges().forEach((edge) => {
        if (edgeIds.has(edge.id())) edge.addClass('is-hovered')
      })
      cy.nodes().forEach((node) => {
        if (relatedIds.has(node.id())) node.addClass('is-hover-neighbor')
      })
    })
  }
  const onNodeMouseOut = () => clearHoverHighlight(cy)
  const onEdgeMouseOver = (event: EventObjectEdge) => {
    clearHoverHighlight(cy)
    const edge = event.target
    cy.batch(() => {
      edge.addClass('is-hovered')
      if (edge.source().data('isPerson') === 'yes') edge.source().addClass('is-hover-neighbor')
      if (edge.target().data('isPerson') === 'yes') edge.target().addClass('is-hover-neighbor')
    })
  }
  const onEdgeMouseOut = () => clearHoverHighlight(cy)

  cy.on('tap', 'node[isPerson = "yes"]', onTap)
  cy.on('tap', onCanvasTap)
  cy.on('zoom', onZoom)
  cy.on('pan resize', onViewportChange)
  cy.on('mouseover', 'node[isPerson = "yes"]', onNodeMouseOver)
  cy.on('mouseout', 'node[isPerson = "yes"]', onNodeMouseOut)
  cy.on('mouseover', 'edge', onEdgeMouseOver)
  cy.on('mouseout', 'edge', onEdgeMouseOut)

  runLayout(cy, currentGraph, currentLayoutMode, currentDisplayStyle, true)
  applyRelationshipFocus(cy, selectedPersonId)
  applyLegendFilterToCy(cy, currentHiddenKeys, currentHighlightedKey)
  onZoom()

  return {
    update(graph, density) {
      currentGraph = graph
      currentDensity = density
      rebuild()
    },
    setLayout(layoutMode) {
      if (layoutMode === currentLayoutMode) return
      currentLayoutMode = layoutMode
      rebuild()
    },
    setDisplayStyle(displayStyle) {
      const next = normalizeProjectDisplayStyle(displayStyle)
      if (next.theme === currentDisplayStyle.theme && next.edgeRouting === currentDisplayStyle.edgeRouting) {
        return
      }
      const prevZoom = cy.zoom()
      const prevPan = { ...cy.pan() }
      const themeChanged = next.theme !== currentDisplayStyle.theme
      currentDisplayStyle = next
      cy.batch(() => {
        if (themeChanged) {
          for (const node of currentGraph.nodes) {
            const element = cy.getElementById(node.id)
            if (!element.empty()) {
              element.data('avatar', resolvePersonAvatar(node, currentDensity, currentDisplayStyle.theme))
              const primaryRecord = getPrimaryNameRecord(node.person)
              element.data('branchColor', branchAccentColor(node.id, primaryRecord?.familyName, currentDisplayStyle.theme))
            }
          }
        }
        cy.style(buildFamilyGraphStylesheet(currentDisplayStyle) as never)
        runLayout(cy, currentGraph, currentLayoutMode, currentDisplayStyle, false)
        applyRelationshipFocus(cy, selectedPersonId)
        applyGraphAnnotations(cy, currentGraph, currentDensity, annotations)
        applyLegendFilterToCy(cy, currentHiddenKeys, currentHighlightedKey)
      })
      cy.viewport({ zoom: prevZoom, pan: prevPan })
      notifySelectedNodeAnchor()
    },
    setLegendFilter(filter) {
      currentHiddenKeys = new Set(filter.hiddenKeys ?? [])
      currentHighlightedKey = filter.highlightedKey ?? ''
      applyLegendFilterToCy(cy, currentHiddenKeys, currentHighlightedKey)
    },
    annotate(nextAnnotations) {
      annotations = nextAnnotations
      applyGraphAnnotations(cy, currentGraph, currentDensity, annotations)
      notifySelectedNodeAnchor()
    },
    locate(personId) {
      const node = cy.getElementById(personId)
      if (node.empty()) return
      cy.zoom(Math.max(1, cy.zoom()))
      cy.center(node)
      notifySelectedNodeAnchor()
    },
    focus(personId) {
      focusPerson(personId)
    },
    fit() {
      cy.fit(undefined, 42)
      notifySelectedNodeAnchor()
    },
    relayout() {
      runLayout(cy, currentGraph, currentLayoutMode, currentDisplayStyle, true)
      notifySelectedNodeAnchor()
    },
    zoomIn() {
      cy.zoom({ level: Math.min(cy.maxZoom(), cy.zoom() * 1.2), renderedPosition: { x: cy.width() / 2, y: cy.height() / 2 } })
    },
    zoomOut() {
      cy.zoom({ level: Math.max(cy.minZoom(), cy.zoom() / 1.2), renderedPosition: { x: cy.width() / 2, y: cy.height() / 2 } })
    },
    zoomTo(zoomLevel) {
      cy.zoom({
        level: Math.min(cy.maxZoom(), Math.max(cy.minZoom(), zoomLevel)),
        renderedPosition: { x: cy.width() / 2, y: cy.height() / 2 },
      })
    },
    destroy() {
      taps.destroy()
      cy.off('tap', 'node[isPerson = "yes"]', onTap)
      cy.off('tap', onCanvasTap)
      cy.off('zoom', onZoom)
      cy.off('pan resize', onViewportChange)
      cy.off('mouseover', 'node[isPerson = "yes"]', onNodeMouseOver)
      cy.off('mouseout', 'node[isPerson = "yes"]', onNodeMouseOut)
      cy.off('mouseover', 'edge', onEdgeMouseOver)
      cy.off('mouseout', 'edge', onEdgeMouseOut)
      cy.destroy()
    },
  }
}

export const cytoscapeGraphAdapter: GraphAdapter = { create: createRuntime }
