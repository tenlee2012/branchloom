import { describe, expect, it } from 'vitest'
import type { Person } from '../../../shared/domain/types'
import type { VisibleGraph, VisibleGraphEdge, VisibleGraphNode } from './buildVisibleGraph'
import {
  buildFamilyAwarePositions,
  buildFamilyLayoutPlan,
  buildNetworkPositions,
} from './graphLayout'
import {
  buildCytoscapeElements,
  buildFamilyGraphStylesheet,
  relationLegendKey,
  wrapCardText,
} from '../composables/useFamilyGraph'

function makeNode(id: string, generation: number, name = id): VisibleGraphNode {
  const person: Person = {
    id,
    projectId: 'project-test',
    names: [{ value: name, type: 'personal', primary: true }],
    sex: 'unknown',
    status: 'unknown',
    biography: '',
    notes: '',
    sourceIds: [],
    updatedAt: '2026-11-28T00:00:00.000Z',
  }
  return {
    id,
    generation,
    person,
    primaryName: name,
    birthLabel: '',
    deathLabel: '',
    birthPlaceLabel: '',
    collapsed: false,
  }
}

function bioEdge(id: string, source: string, target: string): VisibleGraphEdge {
  return {
    id,
    source,
    target,
    label: '亲生',
    lineStyle: 'solid',
    category: 'parent',
    type: 'biological',
  }
}

function partnerEdge(id: string, source: string, target: string): VisibleGraphEdge {
  return {
    id,
    source,
    target,
    label: '婚姻',
    lineStyle: 'solid',
    category: 'partner',
    type: 'married',
  }
}

function makeGraph(nodes: VisibleGraphNode[], edges: VisibleGraphEdge[]): VisibleGraph {
  return {
    status: 'ready',
    nodes,
    edges,
    thresholdExceeded: false,
    warningThreshold: 80,
  }
}

describe('graphLayout', () => {
  it('reduces crossings across generations and orders couple members by connected lineage', () => {
    // Two families in gen 0 whose children marry across:
    // Left ancestors (z-left-a, z-left-b) -> left-child
    // Right ancestors (a-right-a, a-right-b) -> right-child
    // In gen 1, left-child and right-child are married, with IDs deliberately inverted
    // relative to alphabetical order so blind id.localeCompare would create a crossing.
    const graph = makeGraph(
      [
        makeNode('z-left-a', 0, '左祖父'),
        makeNode('z-left-b', 0, '左祖母'),
        makeNode('a-right-a', 0, '右祖父'),
        makeNode('a-right-b', 0, '右祖母'),
        makeNode('z-left-child', 1, '左子'),
        makeNode('a-right-child', 1, '右女'),
      ],
      [
        bioEdge('e1', 'z-left-a', 'z-left-child'),
        bioEdge('e2', 'z-left-b', 'z-left-child'),
        bioEdge('e3', 'a-right-a', 'a-right-child'),
        bioEdge('e4', 'a-right-b', 'a-right-child'),
        partnerEdge('p1', 'z-left-child', 'a-right-child'),
      ],
    )

    const positions = buildFamilyAwarePositions(graph)
    const leftBranchParentX = (positions.get('z-left-a')!.x + positions.get('z-left-b')!.x) / 2
    const rightBranchParentX = (positions.get('a-right-a')!.x + positions.get('a-right-b')!.x) / 2
    const leftChildX = positions.get('z-left-child')!.x
    const rightChildX = positions.get('a-right-child')!.x

    // Parents and children stay on matching left/right sides (zero crossing)
    expect(Math.sign(leftBranchParentX - rightBranchParentX)).toBe(
      Math.sign(leftChildX - rightChildX),
    )
  })

  it('centers parents above their children with >=100px clear vertical gap', () => {
    const graph = makeGraph(
      [
        makeNode('p1', 0, '父'),
        makeNode('p2', 0, '母'),
        makeNode('c1', 1, '子一'),
        makeNode('c2', 1, '子二'),
        makeNode('c3', 1, '子三'),
      ],
      [
        bioEdge('e1', 'p1', 'c1'),
        bioEdge('e2', 'p2', 'c1'),
        bioEdge('e3', 'p1', 'c2'),
        bioEdge('e4', 'p2', 'c2'),
        bioEdge('e5', 'p1', 'c3'),
        bioEdge('e6', 'p2', 'c3'),
      ],
    )

    const plan = buildFamilyLayoutPlan(graph)
    const parentMidX = (plan.positions.get('p1')!.x + plan.positions.get('p2')!.x) / 2
    const childXs = ['c1', 'c2', 'c3'].map((id) => plan.positions.get(id)!.x)
    const childrenMidX = (Math.min(...childXs) + Math.max(...childXs)) / 2

    expect(Math.abs(parentMidX - childrenMidX)).toBeLessThan(1e-3)
    const clearVerticalGap = plan.positions.get('c1')!.y - plan.positions.get('p1')!.y - plan.cardHeight
    expect(clearVerticalGap).toBeGreaterThanOrEqual(100)
  })

  it('assigns distinct Y-lanes to parallel families in the same generation corridor', () => {
    const graph = makeGraph(
      [
        makeNode('f1-a', 0),
        makeNode('f1-b', 0),
        makeNode('f2-a', 0),
        makeNode('f2-b', 0),
        makeNode('c1', 1),
        makeNode('c2', 1),
        makeNode('c3', 1),
        makeNode('c4', 1),
      ],
      [
        bioEdge('e1', 'f1-a', 'c1'),
        bioEdge('e2', 'f1-b', 'c1'),
        bioEdge('e3', 'f1-a', 'c2'),
        bioEdge('e4', 'f1-b', 'c2'),
        bioEdge('e5', 'f2-a', 'c3'),
        bioEdge('e6', 'f2-b', 'c3'),
        bioEdge('e7', 'f2-a', 'c4'),
        bioEdge('e8', 'f2-b', 'c4'),
      ],
    )

    const plan = buildFamilyLayoutPlan(graph)
    const f1Route = plan.edgeRoutes.get('family:f1-a|f1-b:child:c1')
    const f2Route = plan.edgeRoutes.get('family:f2-a|f2-b:child:c3')

    expect(f1Route).toBeDefined()
    expect(f2Route).toBeDefined()
    expect(f1Route!.busY).toBeDefined()
    expect(f2Route!.busY).toBeDefined()
    expect(f1Route!.busY).not.toBe(f2Route!.busY)
    expect(Math.abs(f1Route!.busY! - f2Route!.busY!)).toBeGreaterThanOrEqual(10)
  })

  it('computes outer arc offsets for non-adjacent partner edges instead of slicing through cards', () => {
    // Person A has two partners B and C, plus an unrelated person X, or non-adjacent partner edge A--C
    const graph = makeGraph(
      [
        makeNode('a', 0, '甲'),
        makeNode('b', 0, '乙'),
        makeNode('c', 0, '丙'),
        makeNode('d', 0, '丁'),
      ],
      [
        partnerEdge('p-ab', 'a', 'b'),
        partnerEdge('p-bc', 'b', 'c'),
        partnerEdge('p-cd', 'c', 'd'),
        partnerEdge('p-ad', 'a', 'd'),
      ],
    )

    const plan = buildFamilyLayoutPlan(graph)
    const outerRoutes = ['p-ab', 'p-bc', 'p-cd', 'p-ad']
      .map((id) => plan.edgeRoutes.get(id)!)
      .filter((route) => route.kind === 'non-adjacent-partner')

    expect(outerRoutes.length).toBeGreaterThanOrEqual(1)
    for (const route of outerRoutes) {
      expect(route.arcDirection).toBe('above')
      expect(route.arcOffset).toBeLessThan(-20)
      expect(route.waypoints.length).toBeGreaterThanOrEqual(4)
    }
  })

  it('handles self-loops, parent cycles, multi-spouse, and cross-generation edges without throwing', () => {
    const graph = makeGraph(
      [
        makeNode('g0', 0, '始祖'),
        makeNode('g1', 1, '子代'),
        makeNode('g2', 2, '孙代'),
      ],
      [
        bioEdge('e-01', 'g0', 'g1'),
        bioEdge('e-12', 'g1', 'g2'),
        // Upward cycle + cross-generation edge + self-loop
        {
          id: 'e-cycle',
          source: 'g2',
          target: 'g0',
          label: '逆向环',
          lineStyle: 'dashed',
          category: 'parent',
          type: 'adoptive',
        },
        {
          id: 'e-self',
          source: 'g1',
          target: 'g1',
          label: '自指',
          lineStyle: 'dotted',
          category: 'association',
          type: 'custom',
          isSelfLoop: true,
        },
      ],
    )

    const plan = buildFamilyLayoutPlan(graph)
    expect(plan.positions.size).toBe(3)
    expect(plan.edgeRoutes.get('e-self')?.kind).toBe('self-loop')
    expect(plan.edgeRoutes.get('e-cycle')?.kind).toBe('cross-generation')
    expect(plan.edgeRoutes.get('e-cycle')?.waypoints.length).toBeGreaterThanOrEqual(4)
  })

  it('produces deterministic, non-overlapping network positions regardless of input order', () => {
    const graph = makeGraph(
      [makeNode('n1', 0), makeNode('n2', 0), makeNode('n3', 1), makeNode('n4', 1), makeNode('n5', 2)],
      [
        bioEdge('e1', 'n1', 'n3'),
        partnerEdge('p1', 'n1', 'n2'),
        {
          id: 'a1',
          source: 'n3',
          target: 'n5',
          label: '师徒',
          lineStyle: 'dashed',
          category: 'association',
          type: 'custom',
        },
      ],
    )

    const posA = buildNetworkPositions(graph)
    const posB = buildNetworkPositions({
      ...graph,
      nodes: [...graph.nodes].reverse(),
      edges: [...graph.edges].reverse(),
    })

    expect([...posA.entries()].sort()).toEqual([...posB.entries()].sort())
    const uniqueCoords = new Set([...posA.values()].map(({ x, y }) => `${x},${y}`))
    expect(uniqueCoords.size).toBe(graph.nodes.length)
  })

  it('orders multi-spouse hub between partners and separates wide vs narrow subtrees without overlap', () => {
    const graph = makeGraph(
      [
        makeNode('s1', 0, '配偶一'),
        makeNode('hub', 0, '中心'),
        makeNode('s2', 0, '配偶二'),
        makeNode('c1', 1, '长子'),
        makeNode('c2', 1, '次子'),
        makeNode('c3', 1, '三子'),
        makeNode('c4', 1, '四子'),
      ],
      [
        partnerEdge('p1', 's1', 'hub'),
        partnerEdge('p2', 'hub', 's2'),
        bioEdge('b1', 's1', 'c1'),
        bioEdge('b2', 'hub', 'c1'),
        bioEdge('b3', 's1', 'c2'),
        bioEdge('b4', 'hub', 'c2'),
        bioEdge('b5', 's1', 'c3'),
        bioEdge('b6', 'hub', 'c3'),
        bioEdge('b7', 'hub', 'c4'),
        bioEdge('b8', 's2', 'c4'),
      ],
    )

    const plan = buildFamilyLayoutPlan(graph)
    const gen0Order = ['s1', 'hub', 's2']
      .sort((a, b) => plan.positions.get(a)!.x - plan.positions.get(b)!.x)
    expect(gen0Order[1]).toBe('hub')

    const gen1Sorted = ['c1', 'c2', 'c3', 'c4']
      .map((id) => plan.positions.get(id)!.x)
      .sort((a, b) => a - b)
    for (let i = 1; i < gen1Sorted.length; i += 1) {
      expect(gen1Sorted[i]! - gen1Sorted[i - 1]!).toBeGreaterThanOrEqual(plan.cardWidth + 32)
    }
  })
})

describe('useFamilyGraph themed rendering & routing', () => {
  it('suppresses default biological labels while keeping custom pill labels and generates Unicode monogram URIs', () => {
    const longNode = makeNode('friedrich', 0, '弗里德里希【先帝】(白龙)')
    const childNode = makeNode('child', 1, '小龙')
    const mentorNode = makeNode('mentor', 1, '导师')
    const graph = makeGraph(
      [longNode, childNode, mentorNode],
      [
        bioEdge('bio-1', 'friedrich', 'child'),
        {
          id: 'custom-1',
          source: 'friedrich',
          target: 'mentor',
          label: '师徒',
          lineStyle: 'dashed',
          relationLineStyle: 'dash_dot',
          colorToken: 'amber',
          category: 'association',
          type: 'custom',
          relationTypeId: 'rt-mentor',
          showArrow: true,
        },
      ],
    )

    const els = buildCytoscapeElements(
      graph,
      { avatars: true, dates: false, places: false, relationships: true },
      'tree',
      { theme: 'studio', edgeRouting: 'auto' },
    )
    const friedrichData = els.find((el) => el.group === 'nodes' && el.data?.id === 'friedrich')?.data
    expect(friedrichData?.avatar).toContain('data:image/svg+xml;utf8,')
    expect(friedrichData?.hasAvatar).toBe('yes')

    const bioData = els.find((el) => el.group === 'edges' && el.data?.id === 'bio-1')?.data
    expect(bioData?.label).toBe('')
    expect(bioData?.fullLabel).toBe('亲生')
    expect(bioData?.legendKey).toBe('builtin:biological')

    const customData = els.find((el) => el.group === 'edges' && el.data?.id === 'custom-1')?.data
    expect(customData?.label).toBe('师徒')
    expect(customData?.fullLabel).toBe('师徒')
    expect(customData?.legendKey).toBe('custom:rt-mentor')
    expect(relationLegendKey(graph.edges[1]!)).toBe('custom:rt-mentor')
  })

  it('builds theme-specific stylesheets for orthogonal (atelier/obsidian) and bezier (studio) routing', () => {
    const atelierSheet = buildFamilyGraphStylesheet({ theme: 'atelier', edgeRouting: 'auto' })
    const studioSheet = buildFamilyGraphStylesheet({ theme: 'studio', edgeRouting: 'auto' })
    const obsidianSheet = buildFamilyGraphStylesheet({ theme: 'obsidian', edgeRouting: 'auto' })

    expect(atelierSheet.find((r) => r.selector === 'edge')?.style).toMatchObject({
      'curve-style': 'round-taxi',
      'text-rotation': 'none',
    })
    expect(studioSheet.find((r) => r.selector === 'edge')?.style).toMatchObject({
      'curve-style': 'bezier',
      'text-rotation': 'none',
    })
    expect(obsidianSheet.find((r) => r.selector === 'node')?.style).toMatchObject({
      'background-color': '#182128',
      color: '#F0F4F2',
    })
    expect(obsidianSheet.find((r) => r.selector === 'edge[type = "custom"][colorToken = "amber"]')?.style).toMatchObject({
      'line-color': '#F5B05C',
    })
    expect(atelierSheet.find((r) => r.selector === 'edge.is-hovered')?.style).toMatchObject({
      label: 'data(fullLabel)',
    })
  })

  it('keeps avatars unscaled (background-fit: none) and wraps long CJK names so text never overlaps the badge', () => {
    for (const theme of ['atelier', 'studio', 'obsidian'] as const) {
      const sheet = buildFamilyGraphStylesheet({ theme, edgeRouting: 'auto' })
      const personStyle = sheet.find((r) => r.selector === 'node[isPerson = "yes"]')?.style as Record<string, unknown>
      expect(personStyle['background-fit']).toBe('none')
      expect(personStyle['background-width']).toBe('38px')
      expect(personStyle['background-height']).toBe('38px')
      const withAvatarStyle = sheet.find((r) => r.selector === 'node[isPerson = "yes"][hasAvatar = "yes"]')?.style as Record<string, unknown>
      expect(withAvatarStyle['text-margin-x']).toBe(25)
    }

    const wrapped = wrapCardText('康斯坦丁/卡特琳娜【黑幕】（罂粟）', 10.5, 2)
    expect(wrapped).toEqual(['康斯坦丁/卡特琳娜', '【黑幕】（罂粟）'])

    const graph = makeGraph(
      [
        makeNode('p1', 0, '康斯坦丁/卡特琳娜【黑幕】（罂粟）'),
        makeNode('p2', 0, '克里斯蒂安【疯王】（红龙）'),
      ],
      [],
    )
    const els = buildCytoscapeElements(
      graph,
      { avatars: true, dates: false, places: false, relationships: true },
      'tree',
      { theme: 'obsidian', edgeRouting: 'auto' },
    )
    const label1 = els.find((el) => el.group === 'nodes' && el.data?.id === 'p1')?.data?.label as string
    const label2 = els.find((el) => el.group === 'nodes' && el.data?.id === 'p2')?.data?.label as string
    expect(label1.split('\n')).toEqual(['康斯坦丁/卡特琳娜', '【黑幕】（罂粟）'])
    expect(label2.split('\n')).toEqual(['克里斯蒂安【疯王】', '（红龙）'])
  })

  it('anchors routed segments and curves to node-position so dynamic card height changes never skew edges', () => {
    for (const theme of ['atelier', 'studio', 'obsidian'] as const) {
      const sheet = buildFamilyGraphStylesheet({ theme, edgeRouting: 'auto' })
      const segStyle = sheet.find((r) => r.selector === 'edge[routeCurve = "round-segments"]')?.style as Record<string, unknown>
      const bezierStyle = sheet.find((r) => r.selector === 'edge[routeCurve = "unbundled-bezier"]')?.style as Record<string, unknown>
      expect(segStyle['edge-distances']).toBe('node-position')
      expect(bezierStyle['edge-distances']).toBe('node-position')
    }
  })
})
