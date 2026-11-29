import type { VisibleGraph, VisibleGraphEdge, VisibleGraphNode } from './buildVisibleGraph'

export interface FamilyGraphPosition {
  x: number
  y: number
}

export interface BiologicalFamilyGroup {
  id: string
  parentIds: [string, string]
  childIds: string[]
  relationshipIds: string[]
}

export interface GraphLayoutOptions {
  cardWidth?: number
  cardHeight?: number
  partnerGap?: number
  siblingGap?: number
  familyGap?: number
  generationGap?: number
  laneStep?: number
  crossingIterations?: number
}

export type EdgeRouteKind =
  | 'parent-to-junction'
  | 'junction-to-child'
  | 'single-parent-child'
  | 'adjacent-partner'
  | 'non-adjacent-partner'
  | 'cross-generation'
  | 'association'
  | 'self-loop'

export interface EdgeRoutePlan {
  edgeId: string
  kind: EdgeRouteKind
  laneIndex: number
  laneCount: number
  laneOffset: number
  busY?: number
  arcOffset?: number
  arcDirection?: 'above' | 'below' | 'left' | 'right'
  waypoints: FamilyGraphPosition[]
}

export interface FamilyLayoutPlan {
  positions: Map<string, FamilyGraphPosition>
  junctionPositions: Map<string, FamilyGraphPosition>
  families: BiologicalFamilyGroup[]
  edgeRoutes: Map<string, EdgeRoutePlan>
  rowYByGeneration: Map<number, number>
  cardWidth: number
  cardHeight: number
}

export const DEFAULT_CARD_WIDTH = 152
export const DEFAULT_CARD_HEIGHT = 56
const DEFAULT_PARTNER_GAP = 36
const DEFAULT_SIBLING_GAP = 40
const DEFAULT_FAMILY_GAP = 64
const DEFAULT_GENERATION_GAP = 188
const DEFAULT_LANE_STEP = 14
const DEFAULT_CROSSING_ITERATIONS = 6

const NETWORK_COL_GAP = 216
const NETWORK_ROW_GAP = 148
const NETWORK_COMPONENT_GAP = 260

interface ResolvedLayoutOptions {
  cardWidth: number
  cardHeight: number
  partnerStep: number
  siblingStep: number
  familyStep: number
  generationGap: number
  laneStep: number
  crossingIterations: number
}

function resolveOptions(options: GraphLayoutOptions = {}): ResolvedLayoutOptions {
  const cardWidth = options.cardWidth ?? DEFAULT_CARD_WIDTH
  const cardHeight = options.cardHeight ?? DEFAULT_CARD_HEIGHT
  const partnerGap = options.partnerGap ?? DEFAULT_PARTNER_GAP
  const siblingGap = options.siblingGap ?? DEFAULT_SIBLING_GAP
  const familyGap = options.familyGap ?? DEFAULT_FAMILY_GAP
  const generationGap = Math.max(cardHeight + 104, options.generationGap ?? DEFAULT_GENERATION_GAP)
  return {
    cardWidth,
    cardHeight,
    partnerStep: cardWidth + partnerGap,
    siblingStep: cardWidth + siblingGap,
    familyStep: cardWidth + familyGap,
    generationGap,
    laneStep: options.laneStep ?? DEFAULT_LANE_STEP,
    crossingIterations: Math.max(1, options.crossingIterations ?? DEFAULT_CROSSING_ITERATIONS),
  }
}

/**
 * Extracts biological two-parent family groups so both parents can join at a
 * shared couple knot before branching to their biological children.
 */
export function findBiologicalFamilies(
  graph: Pick<VisibleGraph, 'nodes' | 'edges'>,
): BiologicalFamilyGroup[] {
  const visibleIds = new Set(graph.nodes.map(({ id }) => id))
  const parentsByChild = new Map<string, VisibleGraphEdge[]>()

  for (const edge of graph.edges) {
    if (
      edge.category !== 'parent'
      || edge.type !== 'biological'
      || edge.source === edge.target
      || !visibleIds.has(edge.source)
      || !visibleIds.has(edge.target)
    ) {
      continue
    }
    const entries = parentsByChild.get(edge.target)
    if (entries) entries.push(edge)
    else parentsByChild.set(edge.target, [edge])
  }

  const families = new Map<string, BiologicalFamilyGroup>()
  for (const [childId, edges] of parentsByChild) {
    const edgeByParent = new Map(edges.map((edge) => [edge.source, edge]))
    const parentIds = [...edgeByParent.keys()].sort()
    if (parentIds.length !== 2) continue
    const pair = parentIds as [string, string]
    const key = pair.join('|')
    const family = families.get(key) ?? {
      id: `family:${key}`,
      parentIds: pair,
      childIds: [],
      relationshipIds: [],
    }
    family.childIds.push(childId)
    family.relationshipIds.push(...pair.map((parentId) => edgeByParent.get(parentId)!.id))
    families.set(key, family)
  }

  return [...families.values()]
    .map((family) => ({
      ...family,
      childIds: [...family.childIds].sort(),
      relationshipIds: [...new Set(family.relationshipIds)].sort(),
    }))
    .sort((left, right) => left.id.localeCompare(right.id))
}

interface RowCluster {
  id: string
  generation: number
  members: VisibleGraphNode[]
}

function pairKey(a: string, b: string): string {
  return a <= b ? `${a}\0${b}` : `${b}\0${a}`
}

function median(values: number[]): number {
  if (!values.length) return 0
  const sorted = [...values].sort((a, b) => a - b)
  const mid = Math.floor(sorted.length / 2)
  return sorted.length % 2 === 1
    ? sorted[mid]!
    : (sorted[mid - 1]! + sorted[mid]!) / 2
}

function average(values: number[]): number {
  return values.reduce((sum, value) => sum + value, 0) / values.length
}

/**
 * Pool Adjacent Violators Algorithm (isotonic regression) to enforce monotonic
 * spacing `x_{i+1} - x_i >= minDistances[i]` while minimizing squared deviation
 * from `targets`. Preserves symmetric parent-child centering without rightward drift.
 */
function projectMonotonicSpacing(
  targets: readonly number[],
  minDistances: readonly number[],
  weights?: readonly number[],
): number[] {
  const n = targets.length
  if (n === 0) return []
  if (n === 1) return [targets[0]!]

  const shifts = new Array<number>(n).fill(0)
  for (let i = 1; i < n; i += 1) {
    shifts[i] = shifts[i - 1]! + (minDistances[i - 1] ?? 0)
  }

  interface Block {
    start: number
    end: number
    weightSum: number
    weightedValueSum: number
  }

  const blocks: Block[] = []
  for (let i = 0; i < n; i += 1) {
    const w = weights?.[i] ?? 1
    const y = targets[i]! - shifts[i]!
    blocks.push({ start: i, end: i, weightSum: w, weightedValueSum: w * y })
    while (blocks.length >= 2) {
      const curr = blocks[blocks.length - 1]!
      const prev = blocks[blocks.length - 2]!
      if (prev.weightedValueSum / prev.weightSum <= curr.weightedValueSum / curr.weightSum) {
        break
      }
      prev.end = curr.end
      prev.weightSum += curr.weightSum
      prev.weightedValueSum += curr.weightedValueSum
      blocks.pop()
    }
  }

  const result = new Array<number>(n)
  for (const block of blocks) {
    const val = block.weightedValueSum / block.weightSum
    for (let i = block.start; i <= block.end; i += 1) {
      result[i] = val + shifts[i]!
    }
  }
  return result
}

function countAdjacentRowCrossings(
  upperOrder: readonly string[],
  lowerOrder: readonly string[],
  edges: ReadonlyArray<{ upper: string; lower: string }>,
): number {
  const upperPos = new Map(upperOrder.map((id, idx) => [id, idx]))
  const lowerPos = new Map(lowerOrder.map((id, idx) => [id, idx]))
  const pairs: Array<[number, number]> = []

  for (const edge of edges) {
    const u = upperPos.get(edge.upper)
    const l = lowerPos.get(edge.lower)
    if (u !== undefined && l !== undefined) pairs.push([u, l])
  }

  let crossings = 0
  for (let i = 0; i < pairs.length; i += 1) {
    const [u1, l1] = pairs[i]!
    for (let j = i + 1; j < pairs.length; j += 1) {
      const [u2, l2] = pairs[j]!
      if ((u1 < u2 && l1 > l2) || (u1 > u2 && l1 < l2)) crossings += 1
    }
  }
  return crossings
}

function permute<T>(items: readonly T[]): T[][] {
  if (items.length <= 1) return [[...items]]
  const result: T[][] = []
  for (let i = 0; i < items.length; i += 1) {
    const head = items[i]!
    const rest = [...items.slice(0, i), ...items.slice(i + 1)]
    for (const tail of permute(rest)) result.push([head, ...tail])
  }
  return result
}

function orderClusterMembers(
  members: readonly VisibleGraphNode[],
  partnerPairs: ReadonlySet<string>,
  barycenterOf: (id: string) => number | undefined,
  lineageNodes: ReadonlySet<string>,
  clusterAnchorHint: number | undefined,
): VisibleGraphNode[] {
  if (members.length <= 1) return [...members]

  const baseOrder = [...members].sort(
    (left, right) => Number(!lineageNodes.has(left.id)) - Number(!lineageNodes.has(right.id))
      || left.primaryName.localeCompare(right.primaryName, 'zh-CN')
      || left.id.localeCompare(right.id),
  )

  if (members.length <= 5) {
    const perms = permute(baseOrder)
    let bestPerm = baseOrder
    let bestScore: [number, number, number] = [Infinity, Infinity, Infinity]

    const anchorRef = clusterAnchorHint ?? average(
      baseOrder.map((m) => barycenterOf(m.id)).filter((v): v is number => v !== undefined).concat([0]),
    )

    for (const perm of perms) {
      // 1. Minimize non-adjacent partner pairs inside the cluster
      let splitPenalty = 0
      const posById = new Map(perm.map((node, idx) => [node.id, idx]))
      for (let i = 0; i < perm.length; i += 1) {
        for (let j = i + 1; j < perm.length; j += 1) {
          if (partnerPairs.has(pairKey(perm[i]!.id, perm[j]!.id)) && j - i > 1) {
            splitPenalty += j - i
          }
        }
      }

      // 2. Minimize crossing / inversion against external neighbor barycenters
      let inversionCost = 0
      for (let i = 0; i < perm.length; i += 1) {
        const bI = barycenterOf(perm[i]!.id)
        for (let j = i + 1; j < perm.length; j += 1) {
          const bJ = barycenterOf(perm[j]!.id)
          if (bI !== undefined && bJ !== undefined) {
            if (bI > bJ + 1e-4) inversionCost += bI - bJ
          } else if (bI !== undefined && bJ === undefined) {
            // If only left has an anchor and it pulls right of cluster center, penalize putting left first
            if (bI > anchorRef + 1e-4) inversionCost += (bI - anchorRef) * 0.25
          } else if (bI === undefined && bJ !== undefined) {
            if (bJ < anchorRef - 1e-4) inversionCost += (anchorRef - bJ) * 0.25
          }
        }
        // Subtle directional preference towards external anchor side
        if (bI !== undefined) {
          const relOffset = i - (perm.length - 1) / 2
          if ((bI - anchorRef) * relOffset < 0) {
            inversionCost += Math.abs(bI - anchorRef) * 0.05
          }
        }
      }

      // 3. Deterministic tie-breaker: preserve baseOrder index sum
      let tieBreak = 0
      for (let i = 0; i < baseOrder.length; i += 1) {
        tieBreak = tieBreak * 8 + (posById.get(baseOrder[i]!.id) ?? 0)
      }

      const score: [number, number, number] = [splitPenalty, inversionCost, tieBreak]
      if (
        score[0] < bestScore[0]
        || (score[0] === bestScore[0] && score[1] < bestScore[1] - 1e-6)
        || (score[0] === bestScore[0] && Math.abs(score[1] - bestScore[1]) <= 1e-6 && score[2] < bestScore[2])
      ) {
        bestScore = score
        bestPerm = perm
      }
    }
    return bestPerm
  }

  // Fallback for >5 spouses in one cluster: BFS spine + barycenter sort
  const partnerAdj = new Map<string, string[]>(members.map((m) => [m.id, []]))
  for (let i = 0; i < baseOrder.length; i += 1) {
    for (let j = i + 1; j < baseOrder.length; j += 1) {
      const a = baseOrder[i]!.id
      const b = baseOrder[j]!.id
      if (partnerPairs.has(pairKey(a, b))) {
        partnerAdj.get(a)!.push(b)
        partnerAdj.get(b)!.push(a)
      }
    }
  }

  return [...baseOrder].sort((left, right) => {
    const bL = barycenterOf(left.id)
    const bR = barycenterOf(right.id)
    if (bL !== undefined && bR !== undefined && Math.abs(bL - bR) > 1e-4) return bL - bR
    if (bL !== undefined && bR === undefined) return -1
    if (bR !== undefined && bL === undefined) return 1
    return 0
  })
}

function assignBusLanes(
  spans: ReadonlyArray<{ id: string; minX: number; maxX: number }>,
  laneStep: number,
): Map<string, { laneIndex: number; laneCount: number; laneOffset: number }> {
  const result = new Map<string, { laneIndex: number; laneCount: number; laneOffset: number }>()
  if (!spans.length) return result

  const sorted = [...spans].sort(
    (left, right) => left.minX - right.minX || left.maxX - right.maxX || left.id.localeCompare(right.id),
  )

  const laneOfSpan = new Map<string, number>()
  let laneCount = 0

  if (sorted.length <= 6) {
    // Dedicated parallel track per family/branch in small-to-medium rows so two families
    // in the same generation corridor never share the same horizontal rail Y coordinate.
    sorted.forEach((span, index) => {
      laneOfSpan.set(span.id, index)
    })
    laneCount = sorted.length
  } else {
    // Interval graph coloring for large rows so overlapping X-intervals remain strictly separated
    // without exploding corridor height.
    const laneEnds: number[] = []
    const horizontalBuffer = 28
    for (const span of sorted) {
      let placed = -1
      for (let i = 0; i < laneEnds.length; i += 1) {
        if (laneEnds[i]! + horizontalBuffer <= span.minX) {
          placed = i
          laneEnds[i] = span.maxX
          break
        }
      }
      if (placed === -1) {
        placed = laneEnds.length
        laneEnds.push(span.maxX)
      }
      laneOfSpan.set(span.id, placed)
    }
    laneCount = laneEnds.length
  }

  for (const span of sorted) {
    const laneIndex = laneOfSpan.get(span.id) ?? 0
    const laneOffset = (laneIndex - (laneCount - 1) / 2) * laneStep
    result.set(span.id, { laneIndex, laneCount, laneOffset })
  }
  return result
}

function hasIntermediateBlocker(
  x1: number,
  y1: number,
  x2: number,
  y2: number,
  nodeIdsToSkip: ReadonlySet<string>,
  positions: ReadonlyMap<string, FamilyGraphPosition>,
  cardWidth: number,
  cardHeight: number,
): boolean {
  const minX = Math.min(x1, x2)
  const maxX = Math.max(x1, x2)
  const minY = Math.min(y1, y2)
  const maxY = Math.max(y1, y2)
  const dx = x2 - x1
  const dy = y2 - y1
  const lenSq = dx * dx + dy * dy
  if (lenSq < 1e-6) return false

  const halfW = cardWidth / 2 + 8
  const halfH = cardHeight / 2 + 8

  for (const [id, pos] of positions) {
    if (nodeIdsToSkip.has(id)) continue
    if (pos.x + halfW < minX || pos.x - halfW > maxX || pos.y + halfH < minY || pos.y - halfH > maxY) {
      continue
    }
    const t = Math.max(0, Math.min(1, ((pos.x - x1) * dx + (pos.y - y1) * dy) / lenSq))
    const closestX = x1 + t * dx
    const closestY = y1 + t * dy
    if (Math.abs(closestX - pos.x) <= halfW && Math.abs(closestY - pos.y) <= halfH) {
      return true
    }
  }
  return false
}

/**
 * Computes full family-aware Sugiyama layout positions, couple junction positions,
 * Y-lane horizontal bus rails, and outer-lane bypass arcs.
 */
export function buildFamilyLayoutPlan(
  graph: Pick<VisibleGraph, 'nodes' | 'edges'>,
  options: GraphLayoutOptions = {},
): FamilyLayoutPlan {
  const opts = resolveOptions(options)
  const positions = new Map<string, FamilyGraphPosition>()
  const junctionPositions = new Map<string, FamilyGraphPosition>()
  const edgeRoutes = new Map<string, EdgeRoutePlan>()
  const rowYByGeneration = new Map<number, number>()
  const families = findBiologicalFamilies(graph)

  if (!graph.nodes.length) {
    return {
      positions,
      junctionPositions,
      families,
      edgeRoutes,
      rowYByGeneration,
      cardWidth: opts.cardWidth,
      cardHeight: opts.cardHeight,
    }
  }

  const nodeById = new Map(graph.nodes.map((node) => [node.id, node]))
  const partnerPairs = new Set<string>()
  const parentById = new Map(graph.nodes.map((node) => [node.id, node.id]))
  const find = (id: string): string => {
    const parent = parentById.get(id) ?? id
    if (parent === id) return id
    const root = find(parent)
    parentById.set(id, root)
    return root
  }
  const union = (leftId: string, rightId: string) => {
    const left = find(leftId)
    const right = find(rightId)
    if (left === right) return
    if (left.localeCompare(right) <= 0) parentById.set(right, left)
    else parentById.set(left, right)
  }

  for (const edge of graph.edges) {
    const source = nodeById.get(edge.source)
    const target = nodeById.get(edge.target)
    if (!source || !target || edge.source === edge.target) continue
    if (edge.category === 'partner') {
      partnerPairs.add(pairKey(source.id, target.id))
      if (source.generation === target.generation) union(source.id, target.id)
    }
  }
  for (const family of families) {
    partnerPairs.add(pairKey(family.parentIds[0], family.parentIds[1]))
    const p0 = nodeById.get(family.parentIds[0])
    const p1 = nodeById.get(family.parentIds[1])
    if (p0 && p1 && p0.generation === p1.generation) {
      union(p0.id, p1.id)
    }
  }

  const lineageNodes = new Set<string>()
  const parentsOf = new Map<string, string[]>()
  const childrenOf = new Map<string, string[]>()
  const allNeighborsOf = new Map<string, string[]>()

  for (const edge of graph.edges) {
    if (!nodeById.has(edge.source) || !nodeById.has(edge.target) || edge.source === edge.target) continue
    const sN = allNeighborsOf.get(edge.source) ?? []
    sN.push(edge.target)
    allNeighborsOf.set(edge.source, sN)
    const tN = allNeighborsOf.get(edge.target) ?? []
    tN.push(edge.source)
    allNeighborsOf.set(edge.target, tN)

    if (edge.category === 'parent') {
      lineageNodes.add(edge.source)
      lineageNodes.add(edge.target)
      const pList = parentsOf.get(edge.target) ?? []
      if (!pList.includes(edge.source)) pList.push(edge.source)
      parentsOf.set(edge.target, pList)
      const cList = childrenOf.get(edge.source) ?? []
      if (!cList.includes(edge.target)) cList.push(edge.target)
      childrenOf.set(edge.source, cList)
    }
  }

  const generations = [...new Set(graph.nodes.map(({ generation }) => generation))].sort((a, b) => a - b)
  const genToRow = new Map(generations.map((gen, idx) => [gen, idx]))

  // Build clusters per generation row
  const rowClusters: RowCluster[][] = generations.map((generation) => {
    const components = new Map<string, VisibleGraphNode[]>()
    for (const node of graph.nodes) {
      if (node.generation !== generation) continue
      const root = find(node.id)
      const bucket = components.get(root)
      if (bucket) bucket.push(node)
      else components.set(root, [node])
    }
    return [...components.values()]
      .map((members): RowCluster => {
        const sortedMembers = [...members].sort(
          (a, b) => Number(!lineageNodes.has(a.id)) - Number(!lineageNodes.has(b.id))
            || a.primaryName.localeCompare(b.primaryName, 'zh-CN')
            || a.id.localeCompare(b.id),
        )
        return {
          id: sortedMembers.map((m) => m.id).sort().join('|'),
          generation,
          members: sortedMembers,
        }
      })
      .sort((a, b) => a.id.localeCompare(b.id))
  })

  // Edges between adjacent rows for crossing counting & transposition
  const adjacentLayerEdges: Array<Array<{ upper: string; lower: string }>> = Array.from(
    { length: Math.max(0, generations.length - 1) },
    () => [],
  )
  for (const edge of graph.edges) {
    const src = nodeById.get(edge.source)
    const tgt = nodeById.get(edge.target)
    if (!src || !tgt || src.id === tgt.id) continue
    const rSrc = genToRow.get(src.generation)!
    const rTgt = genToRow.get(tgt.generation)!
    if (Math.abs(rSrc - rTgt) === 1) {
      const upperRow = Math.min(rSrc, rTgt)
      adjacentLayerEdges[upperRow]!.push(
        rSrc < rTgt ? { upper: src.id, lower: tgt.id } : { upper: tgt.id, lower: src.id },
      )
    }
  }

  const getRowNodeOrder = (clusters: readonly RowCluster[]): string[] =>
    clusters.flatMap((cluster) => cluster.members.map((m) => m.id))

  const getClusterSpan = (cluster: RowCluster): number =>
    Math.max(0, cluster.members.length - 1) * opts.partnerStep

  // Assign initial fractional positions for barycenter passes
  const approxX = new Map<string, number>()
  const refreshApproxX = (rows: readonly RowCluster[][]) => {
    for (const row of rows) {
      let cursor = 0
      const entries: Array<[string, number]> = []
      for (const cluster of row) {
        cluster.members.forEach((member, idx) => {
          entries.push([member.id, cursor + idx * opts.partnerStep])
        })
        cursor += getClusterSpan(cluster) + opts.familyStep
      }
      if (!entries.length) continue
      const mid = (entries[0]![1] + entries[entries.length - 1]![1]) / 2
      for (const [id, x] of entries) approxX.set(id, x - mid)
    }
  }

  const totalCrossings = (rows: readonly RowCluster[][]): number => {
    let total = 0
    for (let r = 0; r < rows.length - 1; r += 1) {
      total += countAdjacentRowCrossings(
        getRowNodeOrder(rows[r]!),
        getRowNodeOrder(rows[r + 1]!),
        adjacentLayerEdges[r]!,
      )
    }
    return total
  }

  const cloneRows = (rows: readonly RowCluster[][]): RowCluster[][] =>
    rows.map((row) => row.map((cluster) => ({ ...cluster, members: [...cluster.members] })))

  // Seed initial ordering top-down using BFS-aligned parent hints
  refreshApproxX(rowClusters)
  let bestRows = cloneRows(rowClusters)
  let bestCrossings = totalCrossings(bestRows)

  const reorderRowAgainst = (
    rowIdx: number,
    direction: 'down' | 'up',
    rows: RowCluster[][],
  ) => {
    const targetRow = rows[rowIdx]!
    const targetGen = generations[rowIdx]!

    const nodeBarycenter = (nodeId: string): number | undefined => {
      const candidates: number[] = []
      const preferredNeighbors = direction === 'down'
        ? (parentsOf.get(nodeId) ?? [])
        : (childrenOf.get(nodeId) ?? [])
      const allNeighbors = preferredNeighbors.length ? preferredNeighbors : (allNeighborsOf.get(nodeId) ?? [])

      for (const neighborId of allNeighbors) {
        const neighbor = nodeById.get(neighborId)
        if (!neighbor) continue
        if (direction === 'down' && neighbor.generation >= targetGen) continue
        if (direction === 'up' && neighbor.generation <= targetGen) continue
        const x = approxX.get(neighborId)
        if (x === undefined) continue
        const weight = Math.abs(neighbor.generation - targetGen) === 1 ? 2 : 1
        for (let w = 0; w < weight; w += 1) candidates.push(x)
      }
      if (!candidates.length) return undefined
      return (average(candidates) * 0.7 + median(candidates) * 0.3)
    }

    const currentClusterPos = new Map(targetRow.map((c, idx) => [c.id, idx]))
    for (let i = 0; i < targetRow.length; i += 1) {
      const cluster = targetRow[i]!
      const memberBarycenters = cluster.members
        .map((m) => nodeBarycenter(m.id))
        .filter((v): v is number => v !== undefined)
      const hint = memberBarycenters.length ? average(memberBarycenters) : approxX.get(cluster.members[0]!.id)
      cluster.members = orderClusterMembers(
        cluster.members,
        partnerPairs,
        nodeBarycenter,
        lineageNodes,
        hint,
      )
    }

    targetRow.sort((left, right) => {
      const leftVals = left.members.map((m) => nodeBarycenter(m.id)).filter((v): v is number => v !== undefined)
      const rightVals = right.members.map((m) => nodeBarycenter(m.id)).filter((v): v is number => v !== undefined)
      const leftAnchor = leftVals.length ? average(leftVals) : undefined
      const rightAnchor = rightVals.length ? average(rightVals) : undefined
      if (leftAnchor !== undefined && rightAnchor !== undefined) {
        if (Math.abs(leftAnchor - rightAnchor) > 1e-4) return leftAnchor - rightAnchor
        return (currentClusterPos.get(left.id) ?? 0) - (currentClusterPos.get(right.id) ?? 0)
      }
      if (leftAnchor !== undefined && rightAnchor === undefined) {
        return (currentClusterPos.get(left.id) ?? 0) - (currentClusterPos.get(right.id) ?? 0)
      }
      if (rightAnchor !== undefined && leftAnchor === undefined) {
        return (currentClusterPos.get(left.id) ?? 0) - (currentClusterPos.get(right.id) ?? 0)
      }
      return (currentClusterPos.get(left.id) ?? 0) - (currentClusterPos.get(right.id) ?? 0)
    })

    // Adjacent transposition pass to eliminate remaining local crossings
    let improved = true
    let guard = 0
    while (improved && guard < targetRow.length * 2) {
      improved = false
      guard += 1
      for (let i = 0; i < targetRow.length - 1; i += 1) {
        const before =
          (rowIdx > 0
            ? countAdjacentRowCrossings(
              getRowNodeOrder(rows[rowIdx - 1]!),
              getRowNodeOrder(targetRow),
              adjacentLayerEdges[rowIdx - 1]!,
            )
            : 0)
          + (rowIdx < rows.length - 1
            ? countAdjacentRowCrossings(
              getRowNodeOrder(targetRow),
              getRowNodeOrder(rows[rowIdx + 1]!),
              adjacentLayerEdges[rowIdx]!,
            )
            : 0)

        const swapped = [...targetRow]
        ;[swapped[i], swapped[i + 1]] = [swapped[i + 1]!, swapped[i]!]
        const after =
          (rowIdx > 0
            ? countAdjacentRowCrossings(
              getRowNodeOrder(rows[rowIdx - 1]!),
              getRowNodeOrder(swapped),
              adjacentLayerEdges[rowIdx - 1]!,
            )
            : 0)
          + (rowIdx < rows.length - 1
            ? countAdjacentRowCrossings(
              getRowNodeOrder(swapped),
              getRowNodeOrder(rows[rowIdx + 1]!),
              adjacentLayerEdges[rowIdx]!,
            )
            : 0)

        if (after < before) {
          targetRow[i] = swapped[i]!
          targetRow[i + 1] = swapped[i + 1]!
          improved = true
        }
      }
    }

    refreshApproxX(rows)
  }

  for (let iter = 0; iter < opts.crossingIterations; iter += 1) {
    for (let r = 1; r < rowClusters.length; r += 1) {
      reorderRowAgainst(r, 'down', rowClusters)
    }
    const downCrossings = totalCrossings(rowClusters)
    if (downCrossings < bestCrossings) {
      bestCrossings = downCrossings
      bestRows = cloneRows(rowClusters)
    }

    for (let r = rowClusters.length - 2; r >= 0; r -= 1) {
      reorderRowAgainst(r, 'up', rowClusters)
    }
    const upCrossings = totalCrossings(rowClusters)
    if (upCrossings < bestCrossings) {
      bestCrossings = upCrossings
      bestRows = cloneRows(rowClusters)
    }
  }

  // Final intra-couple orientation polish on bestRows using final neighbor order
  refreshApproxX(bestRows)
  for (let r = 0; r < bestRows.length; r += 1) {
    const gen = generations[r]!
    for (const cluster of bestRows[r]!) {
      if (cluster.members.length <= 1) continue
      const bary = (nodeId: string): number | undefined => {
        const pts: number[] = []
        for (const pId of parentsOf.get(nodeId) ?? []) {
          const p = nodeById.get(pId)
          if (p && p.generation < gen && approxX.has(pId)) pts.push(approxX.get(pId)!)
        }
        for (const cId of childrenOf.get(nodeId) ?? []) {
          const c = nodeById.get(cId)
          if (c && c.generation > gen && approxX.has(cId)) pts.push(approxX.get(cId)!)
        }
        return pts.length ? average(pts) : undefined
      }
      const hint = average(
        cluster.members.map((m) => bary(m.id)).filter((v): v is number => v !== undefined).concat([approxX.get(cluster.members[0]!.id) ?? 0]),
      )
      cluster.members = orderClusterMembers(cluster.members, partnerPairs, bary, lineageNodes, hint)
    }
  }

  // Subtree-width-aware initial X + bidirectional PAVA coordinate assignment
  const clusterByNodeId = new Map<string, RowCluster>()
  for (const row of bestRows) {
    for (const cluster of row) {
      for (const member of cluster.members) clusterByNodeId.set(member.id, cluster)
    }
  }

  // Determine whether two adjacent clusters in a row share a biological parent/family in the upper row
  const sharesParentCluster = (left: RowCluster, right: RowCluster): boolean => {
    const leftParentClusters = new Set<string>()
    for (const member of left.members) {
      for (const pId of parentsOf.get(member.id) ?? []) {
        const pc = clusterByNodeId.get(pId)
        if (pc && pc.generation === left.generation - 1) leftParentClusters.add(pc.id)
      }
    }
    if (!leftParentClusters.size) return false
    for (const member of right.members) {
      for (const pId of parentsOf.get(member.id) ?? []) {
        const pc = clusterByNodeId.get(pId)
        if (pc && pc.generation === right.generation - 1 && leftParentClusters.has(pc.id)) {
          return true
        }
      }
    }
    return false
  }

  // Compute bottom-up subtree width for initial spacing
  const subtreeWidth = new Map<string, number>()
  const primaryParentClusterOf = new Map<string, string>()
  for (let r = bestRows.length - 1; r >= 0; r -= 1) {
    for (const cluster of bestRows[r]!) {
      const ownWidth = opts.cardWidth + getClusterSpan(cluster)
      const childClusters: RowCluster[] = []
      const seenChildCluster = new Set<string>()
      for (const member of cluster.members) {
        for (const cId of childrenOf.get(member.id) ?? []) {
          const cc = clusterByNodeId.get(cId)
          if (cc && cc.generation === cluster.generation + 1 && !seenChildCluster.has(cc.id)) {
            if (!primaryParentClusterOf.has(cc.id)) {
              primaryParentClusterOf.set(cc.id, cluster.id)
              seenChildCluster.add(cc.id)
              childClusters.push(cc)
            } else if (primaryParentClusterOf.get(cc.id) === cluster.id) {
              seenChildCluster.add(cc.id)
              childClusters.push(cc)
            }
          }
        }
      }
      if (!childClusters.length) {
        subtreeWidth.set(cluster.id, ownWidth)
      } else {
        const childrenSpan = childClusters.reduce(
          (acc, cc) => acc + (subtreeWidth.get(cc.id) ?? opts.cardWidth),
          Math.max(0, childClusters.length - 1) * (opts.siblingStep - opts.cardWidth),
        )
        subtreeWidth.set(cluster.id, Math.max(ownWidth, childrenSpan))
      }
    }
  }

  const nodeX = new Map<string, number>()
  const clusterCenterX = new Map<string, number>()

  const setClusterCenter = (cluster: RowCluster, centerX: number) => {
    clusterCenterX.set(cluster.id, centerX)
    const span = getClusterSpan(cluster)
    cluster.members.forEach((member, idx) => {
      nodeX.set(member.id, centerX - span / 2 + idx * opts.partnerStep)
    })
  }

  // Initial spread per row using subtree widths so wide branches get room immediately
  for (const row of bestRows) {
    let cursor = 0
    for (let i = 0; i < row.length; i += 1) {
      const cluster = row[i]!
      const w = subtreeWidth.get(cluster.id) ?? opts.cardWidth
      const center = cursor + w / 2
      setClusterCenter(cluster, center)
      const gap = i + 1 < row.length && sharesParentCluster(cluster, row[i + 1]!)
        ? opts.siblingStep - opts.cardWidth
        : opts.familyStep - opts.cardWidth
      cursor += w + gap
    }
  }

  const packRow = (row: readonly RowCluster[], targets: readonly number[], weights: readonly number[]) => {
    if (!row.length) return
    const minDistances: number[] = []
    for (let i = 0; i < row.length - 1; i += 1) {
      const left = row[i]!
      const right = row[i + 1]!
      const halfSpanLeft = getClusterSpan(left) / 2
      const halfSpanRight = getClusterSpan(right) / 2
      const interStep = sharesParentCluster(left, right) ? opts.siblingStep : opts.familyStep
      minDistances.push(halfSpanLeft + interStep + halfSpanRight)
    }
    const solved = projectMonotonicSpacing(targets, minDistances, weights)
    row.forEach((cluster, idx) => setClusterCenter(cluster, solved[idx]!))
  }

  const computeClusterTarget = (cluster: RowCluster, mode: 'up' | 'down' | 'both'): { target: number; weight: number } => {
    const gen = cluster.generation
    const anchorXs: number[] = []

    if (mode === 'up' || mode === 'both') {
      // Bottom-up: center parents over their biological families / direct children in lower rows
      for (const family of families) {
        const p0In = cluster.members.some((m) => m.id === family.parentIds[0])
        const p1In = cluster.members.some((m) => m.id === family.parentIds[1])
        if (p0In && p1In) {
          const childXs = family.childIds.map((cId) => nodeX.get(cId)).filter((v): v is number => v !== undefined)
          if (childXs.length) {
            const desiredJunctionX = (Math.min(...childXs) + Math.max(...childXs)) / 2
            const i0 = cluster.members.findIndex((m) => m.id === family.parentIds[0])
            const i1 = cluster.members.findIndex((m) => m.id === family.parentIds[1])
            const midOffset = ((i0 + i1) / 2 - (cluster.members.length - 1) / 2) * opts.partnerStep
            anchorXs.push(desiredJunctionX - midOffset)
          }
        }
      }
      if (!anchorXs.length) {
        for (let idx = 0; idx < cluster.members.length; idx += 1) {
          const member = cluster.members[idx]!
          const childXs = (childrenOf.get(member.id) ?? [])
            .filter((cId) => (nodeById.get(cId)?.generation ?? gen) > gen)
            .map((cId) => nodeX.get(cId))
            .filter((v): v is number => v !== undefined)
          if (childXs.length) {
            const desiredMemberX = (Math.min(...childXs) + Math.max(...childXs)) / 2
            const memberOffset = (idx - (cluster.members.length - 1) / 2) * opts.partnerStep
            anchorXs.push(desiredMemberX - memberOffset)
          }
        }
      }
    }

    if (mode === 'down' || mode === 'both') {
      // Top-down: center each child cluster under its parents' midpoint (shifting for partner offset)
      for (let idx = 0; idx < cluster.members.length; idx += 1) {
        const member = cluster.members[idx]!
        const pXs = (parentsOf.get(member.id) ?? [])
          .filter((pId) => (nodeById.get(pId)?.generation ?? gen) < gen)
          .map((pId) => nodeX.get(pId))
          .filter((v): v is number => v !== undefined)
        if (pXs.length) {
          const parentMidX = pXs.length === 2 ? (pXs[0]! + pXs[1]!) / 2 : average(pXs)
          const memberOffset = (idx - (cluster.members.length - 1) / 2) * opts.partnerStep
          anchorXs.push(parentMidX - memberOffset)
        }
      }
    }

    if (!anchorXs.length) {
      return { target: clusterCenterX.get(cluster.id) ?? 0, weight: 0.25 }
    }
    return { target: average(anchorXs), weight: 1 + anchorXs.length * 0.5 }
  }

  // Bidirectional isotonic refinement passes
  for (let pass = 0; pass < 6; pass += 1) {
    // Bottom-up: align parents over children
    for (let r = bestRows.length - 2; r >= 0; r -= 1) {
      const row = bestRows[r]!
      const solved = row.map((cluster) => computeClusterTarget(cluster, 'up'))
      packRow(row, solved.map((s) => s.target), solved.map((s) => s.weight))
    }
    // Top-down: align children under parents
    for (let r = 1; r < bestRows.length; r += 1) {
      const row = bestRows[r]!
      const solved = row.map((cluster) => computeClusterTarget(cluster, 'down'))
      packRow(row, solved.map((s) => s.target), solved.map((s) => s.weight))
    }
  }
  // Final bottom-up parent-centering pass so parents sit cleanly centered over their settled children
  for (let r = bestRows.length - 2; r >= 0; r -= 1) {
    const row = bestRows[r]!
    const solved = row.map((cluster) => computeClusterTarget(cluster, 'both'))
    packRow(row, solved.map((s) => s.target), solved.map((s) => s.weight))
  }

  // Center the entire graph horizontally around x = 0
  const allXs = [...nodeX.values()]
  if (allXs.length) {
    const centerShift = (Math.min(...allXs) + Math.max(...allXs)) / 2
    for (const [id, x] of nodeX) nodeX.set(id, x - centerShift)
  }

  // Compute Y-lanes per adjacent generation corridor and expand tall corridors if needed
  const corridorSpans = new Map<number, Array<{ id: string; minX: number; maxX: number }>>()
  const familyById = new Map(families.map((f) => [f.id, f]))
  const joinedRelIds = new Set(families.flatMap((f) => f.relationshipIds))

  for (const family of families) {
    const p0 = nodeById.get(family.parentIds[0])
    const p1 = nodeById.get(family.parentIds[1])
    if (!p0 || !p1) continue
    const maxParentRow = Math.max(genToRow.get(p0.generation)!, genToRow.get(p1.generation)!)
    const childrenInNextRow = family.childIds.filter(
      (cId) => genToRow.get(nodeById.get(cId)!.generation) === maxParentRow + 1,
    )
    if (!childrenInNextRow.length) continue
    const jx = ((nodeX.get(p0.id) ?? 0) + (nodeX.get(p1.id) ?? 0)) / 2
    const xs = [jx, ...childrenInNextRow.map((cId) => nodeX.get(cId) ?? 0)]
    const list = corridorSpans.get(maxParentRow) ?? []
    list.push({ id: family.id, minX: Math.min(...xs), maxX: Math.max(...xs) })
    corridorSpans.set(maxParentRow, list)
  }

  for (const edge of graph.edges) {
    if (joinedRelIds.has(edge.id) || edge.category !== 'parent' || edge.source === edge.target) continue
    const src = nodeById.get(edge.source)
    const tgt = nodeById.get(edge.target)
    if (!src || !tgt) continue
    const rSrc = genToRow.get(src.generation)!
    const rTgt = genToRow.get(tgt.generation)!
    if (rTgt !== rSrc + 1) continue
    const sx = nodeX.get(src.id) ?? 0
    const tx = nodeX.get(tgt.id) ?? 0
    const list = corridorSpans.get(rSrc) ?? []
    list.push({ id: edge.id, minX: Math.min(sx, tx), maxX: Math.max(sx, tx) })
    corridorSpans.set(rSrc, list)
  }

  const corridorLaneAssignments = new Map<number, Map<string, { laneIndex: number; laneCount: number; laneOffset: number }>>()
  const rowYs: number[] = [0]
  for (let r = 0; r < generations.length - 1; r += 1) {
    const spans = corridorSpans.get(r) ?? []
    const assigned = assignBusLanes(spans, opts.laneStep)
    corridorLaneAssignments.set(r, assigned)
    const laneCount = spans.length ? (assigned.get(spans[0]!.id)?.laneCount ?? 1) : 1
    const extraCorridor = Math.max(0, laneCount - 4) * opts.laneStep
    rowYs.push(rowYs[r]! + opts.generationGap + extraCorridor)
  }

  generations.forEach((gen, r) => rowYByGeneration.set(gen, rowYs[r]!))

  for (const node of graph.nodes) {
    const r = genToRow.get(node.generation)!
    positions.set(node.id, {
      x: nodeX.get(node.id) ?? 0,
      y: rowYs[r]!,
    })
  }

  // Place couple midpoint junctions slightly below parent cards (clears horizontal partner lines!)
  const junctionOffsetBelowParent = opts.cardHeight / 2 + 20
  for (const family of families) {
    const p0Pos = positions.get(family.parentIds[0])!
    const p1Pos = positions.get(family.parentIds[1])!
    const maxParentY = Math.max(p0Pos.y, p1Pos.y)
    const jx = (p0Pos.x + p1Pos.x) / 2
    const jy = maxParentY + junctionOffsetBelowParent
    junctionPositions.set(family.id, { x: jx, y: jy })

    for (const parentId of family.parentIds) {
      const pPos = positions.get(parentId)!
      const edgeId = `${family.id}:parent:${parentId}`
      const parentBottomY = pPos.y + opts.cardHeight / 2
      edgeRoutes.set(edgeId, {
        edgeId,
        kind: 'parent-to-junction',
        laneIndex: 0,
        laneCount: 1,
        laneOffset: 0,
        waypoints: [
          { x: pPos.x, y: parentBottomY },
          { x: pPos.x, y: jy },
          { x: jx, y: jy },
        ],
      })
    }

    const maxParentRow = Math.max(
      genToRow.get(nodeById.get(family.parentIds[0])!.generation)!,
      genToRow.get(nodeById.get(family.parentIds[1])!.generation)!,
    )
    const nextRowY = rowYs[maxParentRow + 1]
    const laneInfo = corridorLaneAssignments.get(maxParentRow)?.get(family.id)
      ?? { laneIndex: 0, laneCount: 1, laneOffset: 0 }
    const defaultMidBusY = nextRowY !== undefined
      ? (jy + (nextRowY - opts.cardHeight / 2)) / 2
      : jy + 46
    const busY = defaultMidBusY + laneInfo.laneOffset

    for (const childId of family.childIds) {
      const edgeId = `${family.id}:child:${childId}`
      const cPos = positions.get(childId)!
      const cRow = genToRow.get(nodeById.get(childId)!.generation)!
      const childTopY = cPos.y - opts.cardHeight / 2

      if (cRow === maxParentRow + 1) {
        edgeRoutes.set(edgeId, {
          edgeId,
          kind: 'junction-to-child',
          laneIndex: laneInfo.laneIndex,
          laneCount: laneInfo.laneCount,
          laneOffset: laneInfo.laneOffset,
          busY,
          waypoints: [
            { x: jx, y: jy },
            { x: jx, y: busY },
            { x: cPos.x, y: busY },
            { x: cPos.x, y: childTopY },
          ],
        })
      } else {
        const gutterX = computeOuterGutterX(jx, cPos.x, positions, opts.cardWidth)
        edgeRoutes.set(edgeId, {
          edgeId,
          kind: 'cross-generation',
          laneIndex: laneInfo.laneIndex,
          laneCount: laneInfo.laneCount,
          laneOffset: laneInfo.laneOffset,
          arcOffset: gutterX - (jx + cPos.x) / 2,
          arcDirection: gutterX < (jx + cPos.x) / 2 ? 'left' : 'right',
          waypoints: [
            { x: jx, y: jy },
            { x: jx, y: jy + 20 },
            { x: gutterX, y: jy + 20 },
            { x: gutterX, y: childTopY - 22 },
            { x: cPos.x, y: childTopY - 22 },
            { x: cPos.x, y: childTopY },
          ],
        })
      }
    }
  }

  // Track parallel edge offsets and outer-lane stacking for non-joined edges
  const parallelCountByPair = new Map<string, number>()
  const nextPairStackIndex = (a: string, b: string): number => {
    const key = pairKey(a, b)
    const current = parallelCountByPair.get(key) ?? 0
    parallelCountByPair.set(key, current + 1)
    return current
  }

  let nonAdjacentPartnerCounter = 0
  let crossGenCounter = 0
  let associationArcCounter = 0

  const minGraphX = Math.min(...[...positions.values()].map((p) => p.x)) - opts.cardWidth / 2
  const maxGraphX = Math.max(...[...positions.values()].map((p) => p.x)) + opts.cardWidth / 2

  for (const edge of graph.edges) {
    if (joinedRelIds.has(edge.id)) continue
    const srcPos = positions.get(edge.source)
    const tgtPos = positions.get(edge.target)
    if (!srcPos || !tgtPos) continue

    if (edge.isSelfLoop || edge.source === edge.target) {
      edgeRoutes.set(edge.id, {
        edgeId: edge.id,
        kind: 'self-loop',
        laneIndex: 0,
        laneCount: 1,
        laneOffset: 0,
        waypoints: [],
      })
      continue
    }

    const srcNode = nodeById.get(edge.source)!
    const tgtNode = nodeById.get(edge.target)!
    const rSrc = genToRow.get(srcNode.generation)!
    const rTgt = genToRow.get(tgtNode.generation)!
    const pairStack = nextPairStackIndex(edge.source, edge.target)

    if (edge.category === 'partner') {
      const sameRow = rSrc === rTgt
      const isAdjacent = sameRow && Math.abs(tgtPos.x - srcPos.x) <= opts.partnerStep + 12

      if (isAdjacent) {
        const arcOffset = pairStack === 0
          ? 0
          : (pairStack % 2 === 1 ? 1 : -1) * Math.ceil(pairStack / 2) * 14
        edgeRoutes.set(edge.id, {
          edgeId: edge.id,
          kind: 'adjacent-partner',
          laneIndex: pairStack,
          laneCount: pairStack + 1,
          laneOffset: arcOffset,
          arcOffset,
          waypoints: [],
        })
      } else {
        const stack = nonAdjacentPartnerCounter
        nonAdjacentPartnerCounter += 1
        const arcMagnitude = opts.cardHeight / 2 + 26 + stack * 18 + pairStack * 12
        const arcOffset = -arcMagnitude
        const minY = Math.min(srcPos.y, tgtPos.y)
        const arcY = minY + arcOffset
        edgeRoutes.set(edge.id, {
          edgeId: edge.id,
          kind: 'non-adjacent-partner',
          laneIndex: stack,
          laneCount: stack + 1,
          laneOffset: arcOffset,
          arcOffset,
          arcDirection: 'above',
          waypoints: [
            { x: srcPos.x, y: srcPos.y - opts.cardHeight / 2 },
            { x: srcPos.x, y: arcY },
            { x: tgtPos.x, y: arcY },
            { x: tgtPos.x, y: tgtPos.y - opts.cardHeight / 2 },
          ],
        })
      }
      continue
    }

    if (edge.category === 'parent') {
      if (rTgt === rSrc + 1) {
        const laneInfo = corridorLaneAssignments.get(rSrc)?.get(edge.id)
          ?? { laneIndex: 0, laneCount: 1, laneOffset: 0 }
        const srcBottomY = srcPos.y + opts.cardHeight / 2
        const tgtTopY = tgtPos.y - opts.cardHeight / 2
        const baseBusY = (srcBottomY + tgtTopY) / 2 + 10
        const busY = baseBusY + laneInfo.laneOffset + pairStack * 8
        edgeRoutes.set(edge.id, {
          edgeId: edge.id,
          kind: 'single-parent-child',
          laneIndex: laneInfo.laneIndex,
          laneCount: laneInfo.laneCount,
          laneOffset: laneInfo.laneOffset,
          busY,
          waypoints: [
            { x: srcPos.x, y: srcBottomY },
            { x: srcPos.x, y: busY },
            { x: tgtPos.x, y: busY },
            { x: tgtPos.x, y: tgtTopY },
          ],
        })
      } else {
        const stack = crossGenCounter
        crossGenCounter += 1
        const midX = (srcPos.x + tgtPos.x) / 2
        const useLeft = midX <= (minGraphX + maxGraphX) / 2
        const gutterX = useLeft
          ? minGraphX - 38 - stack * 18
          : maxGraphX + 38 + stack * 18
        const arcOffset = gutterX - midX
        const exitY = rTgt > rSrc ? srcPos.y + opts.cardHeight / 2 : srcPos.y - opts.cardHeight / 2
        const enterY = rTgt > rSrc ? tgtPos.y - opts.cardHeight / 2 : tgtPos.y + opts.cardHeight / 2
        const turnOutY = rTgt > rSrc ? exitY + 22 : exitY - 22
        const turnInY = rTgt > rSrc ? enterY - 22 : enterY + 22

        edgeRoutes.set(edge.id, {
          edgeId: edge.id,
          kind: 'cross-generation',
          laneIndex: stack,
          laneCount: stack + 1,
          laneOffset: arcOffset,
          arcOffset,
          arcDirection: useLeft ? 'left' : 'right',
          waypoints: [
            { x: srcPos.x, y: exitY },
            { x: srcPos.x, y: turnOutY },
            { x: gutterX, y: turnOutY },
            { x: gutterX, y: turnInY },
            { x: tgtPos.x, y: turnInY },
            { x: tgtPos.x, y: enterY },
          ],
        })
      }
      continue
    }

    // Association edges
    const skipSet = new Set([edge.source, edge.target])
    const blocked = hasIntermediateBlocker(
      srcPos.x,
      srcPos.y,
      tgtPos.x,
      tgtPos.y,
      skipSet,
      positions,
      opts.cardWidth,
      opts.cardHeight,
    )
    const needsOuterArc = blocked || rSrc === rTgt || Math.abs(rSrc - rTgt) > 1 || pairStack > 0
    if (needsOuterArc) {
      const stack = associationArcCounter
      associationArcCounter += 1
      const sign = (stack + pairStack) % 2 === 0 ? 1 : -1
      const magnitude = 36 + Math.floor((stack + pairStack) / 2) * 20
      const arcOffset = sign * magnitude
      const arcDirection: EdgeRoutePlan['arcDirection'] = rSrc === rTgt
        ? (arcOffset < 0 ? 'above' : 'below')
        : (arcOffset < 0 ? 'left' : 'right')

      edgeRoutes.set(edge.id, {
        edgeId: edge.id,
        kind: 'association',
        laneIndex: stack,
        laneCount: stack + 1,
        laneOffset: arcOffset,
        arcOffset,
        arcDirection,
        waypoints: [],
      })
    } else {
      edgeRoutes.set(edge.id, {
        edgeId: edge.id,
        kind: 'association',
        laneIndex: 0,
        laneCount: 1,
        laneOffset: 0,
        arcOffset: 0,
        waypoints: [],
      })
    }
  }

  void familyById
  return {
    positions,
    junctionPositions,
    families,
    edgeRoutes,
    rowYByGeneration,
    cardWidth: opts.cardWidth,
    cardHeight: opts.cardHeight,
  }
}

function computeOuterGutterX(
  x1: number,
  x2: number,
  positions: ReadonlyMap<string, FamilyGraphPosition>,
  cardWidth: number,
): number {
  const allXs = [...positions.values()].map((p) => p.x)
  const minX = Math.min(...allXs) - cardWidth / 2
  const maxX = Math.max(...allXs) + cardWidth / 2
  const avg = (x1 + x2) / 2
  return avg <= (minX + maxX) / 2 ? minX - 42 : maxX + 42
}

/**
 * Computes person node positions with multi-round Sugiyama crossing minimization,
 * directional partner ordering, and subtree-width-aware parent centering.
 */
export function buildFamilyAwarePositions(
  graph: Pick<VisibleGraph, 'nodes' | 'edges'>,
  options: GraphLayoutOptions = {},
): Map<string, FamilyGraphPosition> {
  return buildFamilyLayoutPlan(graph, options).positions
}

/**
 * Deterministic clustered network layout for mixed kinship & association graphs.
 * Groups nodes by connected component, orders strongly connected nodes together
 * via BFS + 4 rounds of barycenter refinement, and places them on a spacious grid
 * sized for compact horizontal person cards.
 */
export function buildNetworkPositions(
  graph: Pick<VisibleGraph, 'nodes' | 'edges'>,
): Map<string, FamilyGraphPosition> {
  const positions = new Map<string, FamilyGraphPosition>()
  if (!graph.nodes.length) return positions

  const nodeById = new Map(graph.nodes.map((node) => [node.id, node]))
  const adjacency = new Map<string, Set<string>>(graph.nodes.map((node) => [node.id, new Set()]))
  const degree = new Map<string, number>(graph.nodes.map((node) => [node.id, 0]))

  for (const edge of graph.edges) {
    if (!nodeById.has(edge.source) || !nodeById.has(edge.target)) continue
    if (edge.source === edge.target) {
      degree.set(edge.source, (degree.get(edge.source) ?? 0) + 1)
      continue
    }
    adjacency.get(edge.source)!.add(edge.target)
    adjacency.get(edge.target)!.add(edge.source)
    degree.set(edge.source, (degree.get(edge.source) ?? 0) + 1)
    degree.set(edge.target, (degree.get(edge.target) ?? 0) + 1)
  }

  const visited = new Set<string>()
  const components: string[][] = []
  const sortedIds = graph.nodes.map(({ id }) => id).sort((a, b) => a.localeCompare(b))
  for (const startId of sortedIds) {
    if (visited.has(startId)) continue
    const component: string[] = []
    const queue = [startId]
    visited.add(startId)
    while (queue.length > 0) {
      const current = queue.shift()!
      component.push(current)
      const neighbors = [...(adjacency.get(current) ?? [])].sort((a, b) => a.localeCompare(b))
      for (const next of neighbors) {
        if (!visited.has(next)) {
          visited.add(next)
          queue.push(next)
        }
      }
    }
    components.push(component)
  }

  components.sort((left, right) => right.length - left.length || left[0]!.localeCompare(right[0]!))

  let offsetX = 0
  for (const component of components) {
    const hub = [...component].sort((a, b) => {
      const degDiff = (degree.get(b) ?? 0) - (degree.get(a) ?? 0)
      if (degDiff !== 0) return degDiff
      const genDiff = Math.abs(nodeById.get(a)!.generation) - Math.abs(nodeById.get(b)!.generation)
      if (genDiff !== 0) return genDiff
      return a.localeCompare(b)
    })[0]!

    const order: string[] = []
    const seen = new Set<string>([hub])
    const queue = [hub]
    while (queue.length > 0) {
      const current = queue.shift()!
      order.push(current)
      const neighbors = [...(adjacency.get(current) ?? [])]
        .filter((id) => !seen.has(id))
        .sort((a, b) => (degree.get(b) ?? 0) - (degree.get(a) ?? 0) || a.localeCompare(b))
      for (const next of neighbors) {
        seen.add(next)
        queue.push(next)
      }
    }

    let ordered = order
    for (let round = 0; round < 4; round += 1) {
      const indexOf = new Map(ordered.map((id, index) => [id, index]))
      ordered = [...ordered].sort((left, right) => {
        const barycenter = (id: string) => {
          const neighbors = [...(adjacency.get(id) ?? [])]
          if (!neighbors.length) return indexOf.get(id) ?? 0
          const sum = neighbors.reduce((acc, neighbor) => acc + (indexOf.get(neighbor) ?? 0), indexOf.get(id) ?? 0)
          return sum / (neighbors.length + 1)
        }
        const diff = barycenter(left) - barycenter(right)
        if (Math.abs(diff) > 1e-6) return diff
        return left.localeCompare(right)
      })
    }

    const cols = Math.max(1, Math.ceil(Math.sqrt(ordered.length * 1.35)))
    const rows = Math.ceil(ordered.length / cols)
    const width = Math.max(0, (cols - 1) * NETWORK_COL_GAP)
    const height = Math.max(0, (rows - 1) * NETWORK_ROW_GAP)

    ordered.forEach((id, index) => {
      const col = index % cols
      const row = Math.floor(index / cols)
      positions.set(id, {
        x: offsetX + col * NETWORK_COL_GAP,
        y: row * NETWORK_ROW_GAP - height / 2,
      })
    })
    offsetX += width + NETWORK_COMPONENT_GAP
  }

  const allXs = [...positions.values()].map(({ x }) => x)
  if (allXs.length) {
    const centerShift = (Math.min(...allXs) + Math.max(...allXs)) / 2
    for (const [id, pos] of positions) {
      positions.set(id, { x: pos.x - centerShift, y: pos.y })
    }
  }
  return positions
}
